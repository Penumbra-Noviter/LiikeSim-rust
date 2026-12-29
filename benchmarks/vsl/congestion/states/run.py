"""0.5.0 phase-1 four-state highM VSL driver (development and confirmatory stages).

Check mode never launches a simulation; it replays validation and analysis from
the frozen records and compares every summary with ``results*.json``.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(HERE.parents[1]))
import run_contract as rc
import sweep

__all__ = []
EXE = "vsl_states" + (".exe" if os.name == "nt" else "")
NET = ROOT / "networks/highM.xml"
DEMAND = 90
NET_HASH = "3e6da9eaec0b152d4329ac7c6128d259be1024cbc7130f989b55269168ee3fda"
SEEDS = {
    "dev": [(i, 61900 + i, 71900 + i) for i in range(1, 4)],
    "confirm": [(i, 62000 + i, 72000 + i) for i in range(1, 6)],
}
TAGS = {"dev": "dev", "confirm": "s"}
STATES = {"formation": 1050, "dissipation": 3150}
LIMITS = (60, 90)
PULSE = 120
SCALARS = (
    "t", "limit", "segment", "broadcasts", "zone", "zone_sum", "latched", "cap",
    "over", "close", "merge", "merge_sum", "flow", "exits", "entered", "remaining",
    "pending", "pending_peak", "pending_mean", "waiting", "vehicle_ticks",
    "queue_max_m", "queue_mean_m",
)


def _plan(state, limit):
    if state is None:
        return [{"start_s": 0, "end_s": 3600, "limit_kmh": 108}]
    start = STATES[state]
    return [
        {"start_s": 0, "end_s": start, "limit_kmh": 108},
        {"start_s": start, "end_s": start + PULSE, "limit_kmh": limit},
        {"start_s": start + PULSE, "end_s": 3600, "limit_kmh": 108},
    ]


def _jobs(stage):
    jobs = {}
    for i, demand, seed in SEEDS[stage]:
        tag = f"{TAGS[stage]}{i}"
        jobs[f"{tag}-control"] = {
            "schedule": _plan(None, 108), "LS_DEMAND_SEED": str(demand), "LS_SEED": str(seed)}
        if stage == "confirm":
            for state in STATES:
                for limit in LIMITS:
                    jobs[f"{tag}-{state}-{limit}"] = {
                        "schedule": _plan(state, limit),
                        "LS_DEMAND_SEED": str(demand), "LS_SEED": str(seed)}
    return jobs


def _segment_of(t, plan):
    for index, segment in enumerate(plan):
        if segment["start_s"] < t <= segment["end_s"]:
            return index
    raise ValueError(f"window {t} outside schedule")


def _validate(rows, plan, ref=None, start=0):
    if len(rows) != 120:
        raise ValueError("missing windows")
    exits = 0
    for i, r in enumerate(rows):
        t = (i + 1) * 30
        if r.get("t") != t:
            raise ValueError(f"window time {t}")
        segment = _segment_of(t, plan)
        limit = plan[segment]["limit_kmh"]
        if (r.get("segment"), r.get("limit"), r.get("broadcasts")) != (segment, limit, 30):
            raise ValueError(f"schedule mismatch at {t}")
        for key in SCALARS:
            value = r.get(key)
            if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
                raise ValueError(f"bad {key} at {t}")
        if not 0 < r["merge"] <= r["zone"] <= r["vehicle_ticks"]:
            raise ValueError(f"bad zone/merge counts at {t}")
        if any(r[k] > r["zone"] for k in ("latched", "cap", "over", "close")):
            raise ValueError(f"bad zone flag count at {t}")
        lanes = r.get("lanes")
        if not isinstance(lanes, list) or not lanes:
            raise ValueError(f"missing lanes at {t}")
        keys = [(x.get("edge"), x.get("lane")) for x in lanes]
        if keys != sorted(keys) or len(keys) != len(set(keys)):
            raise ValueError(f"lane order at {t}")
        totals = {key: 0 for key in ("count", "sum", "latched", "cap", "over", "close")}
        for x in lanes:
            if not isinstance(x.get("edge"), int) or not isinstance(x.get("lane"), int):
                raise ValueError(f"bad lane id at {t}")
            for key in totals:
                value = x.get(key)
                if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
                    raise ValueError(f"bad lane {key} at {t}")
                totals[key] += value
            if any(x[k] > x["count"] for k in ("latched", "cap", "over", "close")):
                raise ValueError(f"bad lane flags at {t}")
        if (totals["count"], totals["latched"], totals["cap"], totals["over"], totals["close"]) != (
                r["zone"], r["latched"], r["cap"], r["over"], r["close"]):
            raise ValueError(f"lane aggregate mismatch at {t}")
        if totals["sum"] != r["zone_sum"]:
            raise ValueError(f"lane speed sum mismatch at {t}")
        exits += r["exits"]
        if r["entered"] != exits + r["remaining"]:
            raise ValueError(f"ledger mismatch at {t}")
        if ref is not None:
            b = ref[i]
            if t <= start and r != b:
                raise ValueError(f"pre-intervention mismatch at {t}")
            if r["entered"] + r["pending"] != b["entered"] + b["pending"]:
                raise ValueError(f"arrival mismatch at {t}")


def _rows(rows, start, end):
    return [r for r in rows if start < r["t"] <= end]


def _speed(rows, field="merge"):
    count = sum(r[field] for r in rows)
    if count <= 0:
        raise ValueError(f"empty {field} sample")
    return sum(r[field + "_sum"] for r in rows) / count / 1e6


def _window_speed(r):
    if r["merge"] <= 0:
        raise ValueError(f"empty merge window {r['t']}")
    return r["merge_sum"] / r["merge"] / 1e6


def _state_summary(rows):
    pre = _rows(rows, 780, 900)
    tail = _rows(rows, 1080, 1200)
    sustained = _rows(rows, 1680, 1920)
    recovery = _rows(rows, 3150, 3270)
    baseline = _rows(rows, 1800, 1920)
    end = _rows(rows, 3480, 3600)
    first = next((r["t"] for r in _rows(rows, 900, 1200) if _window_speed(r) < 14), None)
    clear = next((r["t"] for r in rows if r["t"] > 2700 and r["pending"] == 0), None)
    recovery_delta = _speed(recovery) - _speed(baseline)
    tail_speed = _speed(end)
    pending_end = rows[-1]["pending"]
    return {
        "free_flow": {"pre_ms": _speed(pre), "confirmed": _speed(pre) >= 17},
        "formation": {
            "pre_ms": _speed(pre), "first_below14_s": first,
            "tail_ms": _speed(tail), "tail_windows_ms": [_window_speed(r) for r in tail],
            "confirmed": _speed(pre) >= 17 and all(_window_speed(r) < 14 for r in tail),
        },
        "sustained": {
            "windows_ms": [_window_speed(r) for r in sustained],
            "worst_window_ms": max(_window_speed(r) for r in sustained),
            "confirmed": all(_window_speed(r) < 14 for r in sustained),
        },
        "dissipation": {
            "baseline_ms": _speed(baseline), "recovery_ms": _speed(recovery),
            "recovery_delta_ms": recovery_delta, "confirmed": recovery_delta >= 3,
            "tail_ms": tail_speed, "freeflow_returned": tail_speed >= 17,
            "pending_2700": next(r["pending"] for r in rows if r["t"] == 2700),
            "pending_end": pending_end, "backlog_cleared": pending_end == 0,
            "backlog_clear_s": clear,
        },
    }


def _lanes(rows):
    out = {}
    for r in rows:
        for x in r["lanes"]:
            key = (x["edge"], x["lane"])
            acc = out.setdefault(key, {k: 0 for k in ("count", "sum", "latched", "cap", "over", "close")})
            for k in acc:
                acc[k] += x[k]
    return [
        {"edge": edge, "lane": lane, **acc}
        for (edge, lane), acc in sorted(out.items())
    ]


def _base(rows, start, end):
    sel = _rows(rows, start, end)
    return {
        "window_s": [start, end],
        "zone_speed_kmh": 3.6 * _speed(sel, "zone"),
        "merge_speed_ms": _speed(sel, "merge"),
        "flow": sum(r["flow"] for r in sel),
        "exits": sum(r["exits"] for r in sel),
        "queue_mean_m": sum(r["queue_mean_m"] for r in sel) / len(sel),
        "queue_max_m": max(r["queue_max_m"] for r in sel),
        "pending_mean": sum(r["pending_mean"] for r in sel) / len(sel),
        "pending_peak": max(r["pending_peak"] for r in sel),
        "pending_end": sel[-1]["pending"],
        "vehicle_s": sum(r["vehicle_ticks"] for r in sel) / 10,
        "waiting_s": sum(r["waiting"] for r in sel) / 10,
        "cost_s": (sum(r["vehicle_ticks"] for r in sel) + sum(r["waiting"] for r in sel)) / 10,
        "latched_ratio": sum(r["latched"] for r in sel) / sum(r["zone"] for r in sel),
        "cap_ratio": sum(r["cap"] for r in sel) / sum(r["zone"] for r in sel),
        "over_ratio": sum(r["over"] for r in sel) / sum(r["zone"] for r in sel),
        "lanes": _lanes(sel),
    }


def _baselines(rows):
    return {
        "free_flow": _base(rows, 780, 900),
        "formation": _base(rows, 900, 1200),
        "formation_tail": _base(rows, 1080, 1200),
        "sustained": _base(rows, 1680, 1920),
        "dissipation": _base(rows, 2700, 3600),
    }


def _delta(ref, arm):
    return {
        "zone_speed_d_kmh": 3.6 * (_speed(arm, "zone") - _speed(ref, "zone")),
        "merge_speed_d_kmh": 3.6 * (_speed(arm, "merge") - _speed(ref, "merge")),
        "flow_d": sum(r["flow"] for r in arm) - sum(r["flow"] for r in ref),
        "exits_d": sum(r["exits"] for r in arm) - sum(r["exits"] for r in ref),
        "waiting_s_d": (sum(r["waiting"] for r in arm) - sum(r["waiting"] for r in ref)) / 10,
        "vehicle_s_d": (sum(r["vehicle_ticks"] for r in arm) - sum(r["vehicle_ticks"] for r in ref)) / 10,
        "cost_s_d": (
            sum(r["vehicle_ticks"] + r["waiting"] for r in arm)
            - sum(r["vehicle_ticks"] + r["waiting"] for r in ref)
        ) / 10,
        "queue_mean_m_d": sum(r["queue_mean_m"] for r in arm) / len(arm)
        - sum(r["queue_mean_m"] for r in ref) / len(ref),
        "pending_mean_d": sum(r["pending_mean"] for r in arm) / len(arm)
        - sum(r["pending_mean"] for r in ref) / len(ref),
    }


def _lane_delta(ref, arm):
    base = {(x["edge"], x["lane"]): x for x in _lanes(ref)}
    rows = []
    for x in _lanes(arm):
        key = (x["edge"], x["lane"])
        b = base.get(key)
        if b is None or x["count"] <= 0 or b["count"] <= 0:
            raise ValueError(f"missing lane baseline {key}")
        rows.append({
            "edge": key[0], "lane": key[1],
            "base_count": b["count"], "arm_count": x["count"],
            "speed_d_kmh": 3.6 * (x["sum"] / x["count"] / 1e6 - b["sum"] / b["count"] / 1e6),
        })
    return rows


def _pair(ref, arm, seed, state, limit):
    start = STATES[state]
    during = [_rows(ref, start, start + PULSE), _rows(arm, start, start + PULSE)]
    recovery = [_rows(ref, start + PULSE, start + PULSE * 2),
                _rows(arm, start + PULSE, start + PULSE * 2)]
    combined = [_rows(ref, start, start + PULSE * 2), _rows(arm, start, start + PULSE * 2)]
    return {
        "seed": seed, "state": state, "limit": limit, "start_s": start,
        "control_state": _state_summary(ref)[state],
        "during": _delta(*during),
        "recovery": _delta(*recovery),
        "combined": _delta(*combined),
        "full": _delta(ref, arm),
        "lanes_during": _lane_delta(*during),
    }


def _decision(controls, pairs, n):
    states = {}
    for state in STATES:
        confirmed = sum(c["states"][state]["confirmed"] for c in controls.values())
        stable = confirmed >= n - 1 and len(controls) == n
        arms = {}
        for limit in LIMITS:
            g = [p for p in pairs if p["state"] == state and p["limit"] == limit]
            if len(g) != n:
                raise ValueError("incomplete pairs")
            speed = all(p["during"]["zone_speed_d_kmh"] <= -3 for p in g)
            exits = [p["combined"]["exits_d"] for p in g]
            flow = all(x <= -5 for x in exits) or all(x >= 5 for x in exits)
            arms[str(limit)] = {
                "speed_consistent": speed, "flow_consistent": flow,
                "discriminative": stable and (speed or flow),
            }
        states[state] = {"control_confirmed": confirmed, "stable": stable, "arms": arms}
    followup = [
        {"state": state, "limit": int(limit)}
        for state, info in states.items() if info["stable"]
        for limit, arm in info["arms"].items() if arm["discriminative"]
    ]
    return {"sample_size": n, "states": states, "java_followup": followup}


def _matrix(out, stage, check):
    manifest = out / ("inputs.json" if stage == "confirm" else "dev_inputs.json")
    result_path = out / ("results.json" if stage == "confirm" else "dev_results.json")
    net = out / f"highM{DEMAND}.xml"
    exe = out / EXE
    if not check:
        out.mkdir(parents=True, exist_ok=False)
        raw = sweep.demand_net(NET.read_bytes(), DEMAND)
        if hashlib.sha256(raw).hexdigest() != NET_HASH:
            raise ValueError("network derivation mismatch")
        shutil.copy(ROOT / "target/release/examples" / EXE, exe)
        net.write_bytes(raw)
    if rc.hash_file(net) != NET_HASH:
        raise ValueError("network hash mismatch")
    if not check and net.read_bytes() != sweep.demand_net(NET.read_bytes(), DEMAND):
        raise ValueError("network bytes mismatch")
    files = [
        HERE / "PREREGISTRATION.md", Path(__file__), ROOT / "examples/vsl_states.rs",
        ROOT / "examples/common/mod.rs", HERE.parents[1] / "sweep.py",
        HERE.parents[1] / "run_contract.py", NET, net, exe,
    ]
    jobs = _jobs(stage)

    def inputs():
        return {"hashes": {p.name: rc.hash_file(p) for p in files}, "jobs": jobs}

    if not check:
        manifest.write_text(json.dumps(inputs(), indent=2), encoding="utf8")
    frozen = json.loads(manifest.read_text(encoding="utf8"))
    if frozen != inputs():
        raise ValueError("fingerprint mismatch")

    def cell(name):
        job = jobs[name]
        folder = out / name
        schedule_path, log = folder / "schedule.json", folder / "windows.jsonl"
        if not check:
            folder.mkdir()
            schedule_path.write_text(json.dumps(job["schedule"]), encoding="utf8")
            env = {k: v for k, v in os.environ.items() if not k.startswith("LS_")}
            env.update({k: job[k] for k in ("LS_SEED", "LS_DEMAND_SEED")})
            with log.open("xb") as stream:
                subprocess.run([str(exe), str(net), str(schedule_path)], env=env,
                               check=True, stdout=stream, cwd=folder, timeout=600)
        saved = json.loads(schedule_path.read_text(encoding="utf8"))
        if saved != job["schedule"]:
            raise ValueError(f"wrong schedule {name}")
        print(name, flush=True)
        return [json.loads(s) for s in log.read_bytes().splitlines()], rc.hash_file(log)

    stage_names = list(jobs)
    with ThreadPoolExecutor(max_workers=min(5, len(stage_names))) as pool:
        data = dict(zip(stage_names, pool.map(cell, stage_names), strict=True))

    if stage == "dev":
        controls = {}
        for i, demand, seed in SEEDS["dev"]:
            name = f"{TAGS[stage]}{i}-control"
            logs, digest = data[name]
            _validate(logs, jobs[name]["schedule"])
            controls[str(i)] = {
                "seed": {"demand": str(demand), "interaction": str(seed)},
                "sha256": digest, "states": _state_summary(logs), "baselines": _baselines(logs),
            }
        results = {"stage": "dev", "controls": controls}
    else:
        controls, pairs = {}, []
        for i, demand, seed in SEEDS["confirm"]:
            tag = f"{TAGS[stage]}{i}"
            ref = data[f"{tag}-control"][0]
            _validate(ref, jobs[f"{tag}-control"]["schedule"])
            controls[str(i)] = {
                "seed": {"demand": str(demand), "interaction": str(seed)},
                "sha256": data[f"{tag}-control"][1],
                "states": _state_summary(ref), "baselines": _baselines(ref),
            }
            for state in STATES:
                for limit in LIMITS:
                    name = f"{tag}-{state}-{limit}"
                    logs, digest = data[name]
                    _validate(logs, jobs[name]["schedule"], ref, STATES[state])
                    pairs.append(dict(
                        _pair(ref, logs, str(seed), state, limit),
                        sha256=digest, baseline_sha256=data[f"{tag}-control"][1],
                    ))
        results = {
            "stage": "confirm", "controls": controls, "pairs": pairs,
            "decision": _decision(controls, pairs, len(SEEDS["confirm"])),
        }
    if frozen != inputs():
        raise ValueError("inputs changed")
    if check:
        if json.loads(result_path.read_text(encoding="utf8")) != results:
            raise ValueError("analysis mismatch")
    else:
        result_path.write_text(
            json.dumps(results, ensure_ascii=False, separators=(",", ":")), encoding="utf8")
    if stage == "confirm":
        print(json.dumps(results["decision"], ensure_ascii=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--stage", choices=("dev", "confirm"), default="confirm")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    _matrix(args.out.resolve(), args.stage, args.check)
