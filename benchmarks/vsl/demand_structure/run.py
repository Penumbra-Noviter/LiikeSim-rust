"""0.5.0 phase-2 highM demand time-structure driver (dev and confirm stages).

Check mode never launches a simulation; it revalidates every frozen window log
and recomputes all summaries, paired differences and decisions.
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
ROOT = HERE.parents[2]
sys.path.insert(0, str(HERE))
import profiles as pf

__all__ = []
EXE = "vsl_demand" + (".exe" if os.name == "nt" else "")
NET = ROOT / "networks/highM.xml"
WINDOW_COUNT = 120
WINDOW_S = 30
PREHEAT_S = 180
HORIZON_S = 3600
GAIN_MIN_PCT = 1.0
EXIT_LOSS_MAX_PCT = 2.0
TAG = {"dev": "dev", "confirm": "s"}
SCALARS = (
    "t", "limit", "broadcasts", "zone", "zone_sum", "latched", "cap", "over",
    "close", "merge", "merge_sum", "flow", "exits", "entered", "remaining",
    "pending", "pending_peak", "pending_mean", "waiting", "vehicle_ticks",
    "queue_max_m", "queue_mean_m",
)
_T975 = {
    1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571, 6: 2.447, 7: 2.365,
    8: 2.306, 9: 2.262, 10: 2.228, 11: 2.201, 12: 2.179, 13: 2.160,
    14: 2.145, 15: 2.131, 16: 2.120, 17: 2.110, 18: 2.101, 19: 2.093,
    20: 2.086, 25: 2.060, 30: 2.042,
}


def _hash(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _jobs(stage):
    jobs = {}
    for i, demand, interaction in pf.SEEDS[stage]:
        tag = f"{TAG[stage]}{i}"
        for scenario in pf.SCENARIO_ORDER:
            for arm in pf.ARMS[scenario]:
                jobs[f"{tag}-{scenario}-{arm}"] = {
                    "seed": i, "scenario": scenario, "arm": arm,
                    "demand_seed": str(demand), "interaction_seed": str(interaction),
                    "plan": pf.arm_plan(scenario, arm),
                }
    return jobs


def _feedback_limits(ladder, initial_kmh, preheat_s, low_ms, high_ms, rows):
    """Replay the feedback rule from logged window merge speeds."""
    ladder = [float(value) for value in ladder]
    level = ladder.index(float(initial_kmh))
    limits = []
    for row in rows:
        limits.append(ladder[level])
        t = row["t"]
        if t >= preheat_s + WINDOW_S and t < HORIZON_S and row["merge"] > 0:
            mean = row["merge_sum"] / row["merge"] / 1e6
            if mean < low_ms:
                level = max(0, level - 1)
            elif mean > high_ms:
                level = min(len(ladder) - 1, level + 1)
    return limits


def _expected_limits(plan, rows):
    if plan["mode"] == "schedule":
        return pf.schedule_limits(plan)
    limits = _feedback_limits(
        plan["ladder_kmh"], plan["initial_kmh"], plan["preheat_s"],
        plan["low_ms"], plan["high_ms"], rows)
    if any(abs(row["limit"] - limit) > 1e-9 for row, limit in zip(rows, limits)):
        raise ValueError("feedback limit replay mismatch")
    return limits


def _validate(rows, plan, control=None, control_name=""):
    if len(rows) != WINDOW_COUNT:
        raise ValueError("missing windows")
    expected = _expected_limits(plan, rows)
    exits_cum = 0
    prev_entered = 0
    prev_road: dict[int, int] = {}
    pre_end = (plan["segments"][1]["start_s"] if plan["mode"] == "schedule"
               and len(plan["segments"]) > 1 else
               plan["preheat_s"] + WINDOW_S if plan["mode"] == "feedback" else 0)
    for i, r in enumerate(rows):
        t = (i + 1) * WINDOW_S
        if r.get("t") != t:
            raise ValueError(f"window time {t}")
        if r.get("broadcasts") != 30:
            raise ValueError(f"broadcast count at {t}")
        for key in SCALARS:
            value = r.get(key)
            if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
                raise ValueError(f"bad {key} at {t}")
        if abs(r["limit"] - expected[i]) > 1e-9:
            raise ValueError(f"limit replay mismatch at {t}")
        if plan["mode"] == "feedback":
            if t % WINDOW_S != 0 or r["limit"] not in plan["ladder_kmh"]:
                raise ValueError(f"feedback limit outside ladder at {t}")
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
        roads = r.get("entered_road")
        if not isinstance(roads, list) or [x.get("road") for x in roads] != list(pf.ROADS):
            raise ValueError(f"entered_road roads at {t}")
        road_total = 0
        for x in roads:
            value = x.get("entered")
            if type(value) not in (int, float) or value < 0 or value < prev_road.get(x["road"], 0):
                raise ValueError(f"entered_road at {t}")
            prev_road[x["road"]] = value
            road_total += value
        if road_total != r["entered"] or r["entered"] < prev_entered:
            raise ValueError(f"entered total at {t}")
        prev_entered = r["entered"]
        exits_cum += r["exits"]
        if r["entered"] != exits_cum + r["remaining"]:
            raise ValueError(f"ledger mismatch at {t}")
        if control is not None:
            b = control[i]
            if t <= pre_end and r != b:
                raise ValueError(f"pre-decision mismatch at {t} vs {control_name}")
            if r["entered"] + r["pending"] != b["entered"] + b["pending"]:
                raise ValueError(f"arrival mismatch at {t}")


def _speed(rows, field):
    count = sum(r[field] for r in rows)
    if count <= 0:
        raise ValueError(f"empty {field} sample")
    return sum(r[field + "_sum"] for r in rows) / count / 1e6


def _base(rows, start, end):
    sel = [r for r in rows if start < r["t"] <= end]
    if not sel:
        raise ValueError("empty window slice")
    traffic = sum(r["vehicle_ticks"] + r["waiting"] for r in sel)
    return {
        "window_s": [start, end],
        "cost_s": traffic / 10,
        "vehicle_s": sum(r["vehicle_ticks"] for r in sel) / 10,
        "waiting_s": sum(r["waiting"] for r in sel) / 10,
        "exits": sum(r["exits"] for r in sel),
        "flow": sum(r["flow"] for r in sel),
        "zone_speed_kmh": 3.6 * _speed(sel, "zone"),
        "merge_speed_ms": _speed(sel, "merge"),
        "queue_mean_m": sum(r["queue_mean_m"] for r in sel) / len(sel),
        "queue_max_m": max(r["queue_max_m"] for r in sel),
        "pending_mean": sum(r["pending_mean"] for r in sel) / len(sel),
        "pending_peak": max(r["pending_peak"] for r in sel),
        "pending_end": sel[-1]["pending"],
    }


def _summary(rows, scenario, arm):
    control = _base(rows, PREHEAT_S, HORIZON_S)
    full = _base(rows, 0, HORIZON_S)
    limits = sorted({r["limit"] for r in rows})
    traffic_windows = [r for r in rows
                       if r["t"] > PREHEAT_S and r["vehicle_ticks"] + r["waiting"] > 0]
    changed = [r for r in rows if abs(r["limit"] - 108.0) > 1e-9]
    plan = pf.arm_plan(scenario, arm)
    if plan["mode"] == "schedule" and scenario in pf.SCENARIOS:
        pulse = pf.SCENARIOS[scenario]["pulse_start_s"].get(arm)
        if pulse is not None:
            active = [r for r in rows if pulse < r["t"] <= pulse + 120
                      and r["vehicle_ticks"] + r["waiting"] > 0]
        else:
            active = []
    else:
        active = [r for r in rows if r["t"] > PREHEAT_S
                  and abs(r["limit"] - 108.0) > 1e-9
                  and r["vehicle_ticks"] + r["waiting"] > 0]
    roads = rows[-1]["entered_road"]
    return {
        "control": control, "full": full,
        "active_windows": len(active),
        "divergence_windows": len([r for r in changed if r["t"] > PREHEAT_S]),
        "limit_changes": sum(1 for a, b in zip(rows, rows[1:]) if a["limit"] != b["limit"]),
        "limits_used": limits,
        "window_pending_peak": max(r["pending_peak"] for r in rows),
        "actual_by_road": {str(x["road"]): x["entered"] for x in roads},
        "total_traffic_windows": len(traffic_windows),
    }


def _stats(values):
    n = len(values)
    mean = sum(values) / n
    if n == 1:
        return {"n": n, "mean": mean, "sd": 0.0, "ci95_low": mean, "ci95_high": mean}
    variance = sum((v - mean) ** 2 for v in values) / (n - 1)
    sd = math.sqrt(variance)
    if n - 1 in _T975:
        tcrit = _T975[n - 1]
    elif n - 1 <= 30:
        tcrit = 2.042
    else:
        tcrit = 1.96
    half = tcrit * sd / math.sqrt(n)
    return {"n": n, "mean": mean, "sd": sd,
            "ci95_low": mean - half, "ci95_high": mean + half}


def _first_time(rows, after_s, predicate):
    for r in rows:
        if r["t"] > after_s and predicate(r):
            return r["t"]
    return None


def _cycle_costs(rows):
    return {
        "cycle1": _base(rows, 0, 1200)["cost_s"],
        "cycle2": _base(rows, 1200, 2400)["cost_s"],
        "cycle3": _base(rows, 2400, 3600)["cost_s"],
    }


def _pair(scenario, arm, seed, control_rows, arm_rows, control_summary, arm_summary):
    cc, ac = control_summary["control"], arm_summary["control"]
    gain = 100.0 * (cc["cost_s"] - ac["cost_s"]) / cc["cost_s"]
    loss = 100.0 * (cc["exits"] - ac["exits"]) / cc["exits"] if cc["exits"] else 0.0
    pair = {
        "seed": seed, "scenario": scenario, "arm": arm,
        "control": cc, "arm_summary": ac,
        "cost_delta_s": ac["cost_s"] - cc["cost_s"],
        "gain_pct": gain, "exit_loss_pct": loss,
        "exits_delta": ac["exits"] - cc["exits"],
        "zone_speed_d_kmh": ac["zone_speed_kmh"] - cc["zone_speed_kmh"],
        "merge_speed_d_ms": ac["merge_speed_ms"] - cc["merge_speed_ms"],
        "pending_end_delta": ac["pending_end"] - cc["pending_end"],
        "active_windows": arm_summary["active_windows"],
    }
    if scenario == "rapid_fall":
        fall_s = 2100
        pair["recovery"] = {
            "fall_s": fall_s,
            "control_recovery_s": _first_time(
                control_rows, fall_s, lambda r: r["merge"] > 0
                and r["merge_sum"] / r["merge"] / 1e6 >= 17.0),
            "arm_recovery_s": _first_time(
                arm_rows, fall_s, lambda r: r["merge"] > 0
                and r["merge_sum"] / r["merge"] / 1e6 >= 17.0),
            "control_backlog_clear_s": _first_time(control_rows, fall_s,
                                                   lambda r: r["pending"] == 0),
            "arm_backlog_clear_s": _first_time(arm_rows, fall_s,
                                               lambda r: r["pending"] == 0),
            "control_pending_at_fall": next(r["pending"] for r in control_rows if r["t"] == 2100),
            "arm_pending_at_fall": next(r["pending"] for r in arm_rows if r["t"] == 2100),
        }
    if scenario == "multi_cycle":
        ctl_cycles, arm_cycles = _cycle_costs(control_rows), _cycle_costs(arm_rows)
        pair["cycles"] = {
            "control": ctl_cycles, "arm": arm_cycles,
            "won": sum(arm_cycles[k] < ctl_cycles[k] for k in ctl_cycles),
        }
    return pair


def _classify(pairs, arm):
    if any(p["active_windows"] == 0 for p in pairs):
        return "inactive"
    gains = _stats([p["gain_pct"] for p in pairs])
    losses = [p["exit_loss_pct"] for p in pairs]
    if any(loss > EXIT_LOSS_MAX_PCT + 1e-9 for loss in losses):
        return "exit_guard"
    if gains["mean"] <= GAIN_MIN_PCT:
        return "no_gain"
    if gains["ci95_low"] > GAIN_MIN_PCT:
        return "candidate"
    return "inconclusive"


def _analyze(stage, jobs, data):
    controls = {}
    pairs_by_scenario: dict[str, list[dict]] = {s: [] for s in pf.SCENARIO_ORDER}
    summaries = {}
    seeds = pf.SEEDS[stage]
    for i, demand, interaction in seeds:
        tag = f"{TAG[stage]}{i}"
        for scenario in pf.SCENARIO_ORDER:
            control_name = f"{tag}-{scenario}-fixed108"
            control_rows, _ = data[control_name]
            control_summary = _summary(control_rows, scenario, "fixed108")
            controls[f"{scenario}/{tag}"] = {
                "demand_seed": str(demand), "interaction_seed": str(interaction),
                "summary": control_summary,
            }
            summaries[f"{scenario}/{tag}/fixed108"] = control_summary
            for arm in pf.ARMS[scenario]:
                if arm == "fixed108":
                    continue
                name = f"{tag}-{scenario}-{arm}"
                arm_rows, _ = data[name]
                arm_summary = _summary(arm_rows, scenario, arm)
                summaries[f"{scenario}/{tag}/{arm}"] = arm_summary
                pairs_by_scenario[scenario].append(
                    _pair(scenario, arm, tag, control_rows, arm_rows,
                          control_summary, arm_summary))
    scenarios = {}
    for scenario in pf.SCENARIO_ORDER:
        pairs = pairs_by_scenario[scenario]
        arms = {}
        for arm in pf.ARMS[scenario]:
            if arm == "fixed108":
                continue
            group = [p for p in pairs if p["arm"] == arm]
            if len(group) != len(seeds):
                raise ValueError("incomplete pairs")
            arms[arm] = {
                "verdict": _classify(group, arm),
                "gain_pct": _stats([p["gain_pct"] for p in group]),
                "exit_loss_pct": _stats([p["exit_loss_pct"] for p in group]),
                "cost_delta_s": _stats([p["cost_delta_s"] for p in group]),
                "exits_delta": _stats([p["exits_delta"] for p in group]),
                "zone_speed_d_kmh": _stats([p["zone_speed_d_kmh"] for p in group]),
                "active_windows_total": sum(p["active_windows"] for p in group),
            }
        info = {"arms": arms, "pairs": pairs}
        if scenario == "ramp_pulse":
            early = {p["seed"]: p for p in pairs if p["arm"] == "pulse-early"}
            at_start = {p["seed"]: p for p in pairs if p["arm"] == "pulse-at"}
            diffs = [early[k]["arm_summary"]["cost_s"] - at_start[k]["arm_summary"]["cost_s"]
                     for k in early]
            stats = _stats(diffs)
            if stats["ci95_high"] < 0:
                verdict = "early_lower"
            elif stats["ci95_low"] > 0:
                verdict = "at_lower"
            else:
                verdict = "inconclusive"
            info["early_vs_at"] = {
                "verdict": verdict, "cost_delta_s": stats,
                "per_seed": {k: early[k]["arm_summary"]["cost_s"]
                             - at_start[k]["arm_summary"]["cost_s"] for k in early},
            }
        if scenario == "rapid_fall":
            recovery = {}
            for arm in pf.ARMS[scenario]:
                if arm in ("fixed108", "feedback", "pulse-1800"):
                    group = [p for p in pairs if p["arm"] == arm]
                    if not group:
                        continue
                    recovery[arm] = {
                        "recovery_s": [p["recovery"]["arm_recovery_s"] for p in group],
                        "backlog_clear_s": [p["recovery"]["arm_backlog_clear_s"] for p in group],
                        "pending_at_fall": [p["recovery"]["arm_pending_at_fall"] for p in group],
                    }
            info["recovery"] = recovery
        if scenario == "multi_cycle":
            cycles = {}
            for arm in pf.ARMS[scenario]:
                if arm == "fixed108":
                    continue
                group = [p for p in pairs if p["arm"] == arm]
                cycles[arm] = {
                    "won_by_seed": {p["seed"]: p["cycles"]["won"] for p in group},
                    "won_total": sum(p["cycles"]["won"] for p in group),
                    "all_cycles_won": all(p["cycles"]["won"] == 3 for p in group),
                }
            info["cycles"] = cycles
        scenarios[scenario] = info
    return {
        "stage": stage,
        "seeds": {TAG[stage] + str(i): {"demand": str(d), "interaction": str(s)}
                  for i, d, s in seeds},
        "profiles": {sid: pf.planned_arrivals(sid) for sid in pf.SCENARIO_ORDER},
        "pulse_start_s": {sid: pf.SCENARIOS[sid]["pulse_start_s"]
                          for sid in pf.SCENARIO_ORDER},
        "controls": controls,
        "cells": summaries,
        "scenarios": scenarios,
    }


def _matrix(out: Path, stage: str, check: bool):
    manifest = out / ("inputs.json" if stage == "confirm" else "dev_inputs.json")
    result_path = out / ("results.json" if stage == "confirm" else "dev_results.json")
    exe = out / EXE
    source = NET.read_bytes()
    nets = {sid: pf.build_net(source, sid) for sid in pf.SCENARIO_ORDER}
    if not check:
        out.mkdir(parents=True, exist_ok=False)
        for sid, raw in nets.items():
            (out / f"{sid}.xml").write_bytes(raw)
        shutil.copy(ROOT / "target/release/examples" / EXE, exe)
    for sid, raw in nets.items():
        if (out / f"{sid}.xml").read_bytes() != raw:
            raise ValueError(f"derived network mismatch: {sid}")
    files = [
        HERE / "PREREGISTRATION.md", Path(__file__), HERE / "profiles.py",
        ROOT / "examples/vsl_demand.rs", ROOT / "examples/common/mod.rs",
        NET, exe, *[out / f"{sid}.xml" for sid in pf.SCENARIO_ORDER],
    ]
    jobs = _jobs(stage)

    def inputs():
        return {"hashes": {p.name: _hash(p) for p in files}, "jobs": jobs}

    if not check:
        manifest.write_text(json.dumps(inputs(), indent=2), encoding="utf8")
    frozen = json.loads(manifest.read_text(encoding="utf8"))
    if frozen != inputs():
        raise ValueError("fingerprint mismatch")

    def cell(name):
        job = jobs[name]
        folder = out / name
        plan_path, log = folder / "plan.json", folder / "windows.jsonl"
        if not check:
            folder.mkdir()
            plan_path.write_text(json.dumps(job["plan"], separators=(",", ":")),
                                 encoding="utf8")
            env = {k: v for k, v in os.environ.items() if not k.startswith("LS_")}
            env.update({"LS_SEED": job["interaction_seed"],
                        "LS_DEMAND_SEED": job["demand_seed"]})
            with log.open("xb") as stream:
                subprocess.run(
                    [str(exe), str(out / f"{job['scenario']}.xml"), str(plan_path)],
                    env=env, check=True, stdout=stream, cwd=folder, timeout=600)
        if json.loads(plan_path.read_text(encoding="utf8")) != job["plan"]:
            raise ValueError(f"wrong plan {name}")
        print(name, flush=True)
        return [json.loads(line) for line in log.read_bytes().splitlines()], _hash(log)

    names = list(jobs)
    with ThreadPoolExecutor(max_workers=min(5, len(names))) as pool:
        data = dict(zip(names, pool.map(cell, names), strict=True))

    for name, job in jobs.items():
        rows, _ = data[name]
        control = None
        if job["arm"] != "fixed108":
            control_name = f"{TAG[stage]}{job['seed']}-{job['scenario']}-fixed108"
            control = data[control_name][0]
            if control is None:
                raise ValueError(f"missing control {control_name}")
        _validate(rows, job["plan"], control, f"{job['scenario']}/control")
    for i, _, _ in pf.SEEDS[stage]:
        tag = f"{TAG[stage]}{i}"
        for scenario in pf.SCENARIO_ORDER:
            arms = list(pf.ARMS[scenario])
            if "fixed108" not in arms:
                raise ValueError("missing fixed108 control arm")
    results = _analyze(stage, jobs, data)
    if frozen != inputs():
        raise ValueError("inputs changed")
    if check:
        if json.loads(result_path.read_text(encoding="utf8")) != results:
            raise ValueError("analysis mismatch")
    else:
        result_path.write_text(
            json.dumps(results, ensure_ascii=False, separators=(",", ":")), encoding="utf8")
    print(json.dumps({
        s: {a: v["verdict"] for a, v in info["arms"].items()}
        for s, info in results["scenarios"].items()
    }, ensure_ascii=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--stage", choices=("dev", "confirm"), default="confirm")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    _matrix(args.out.resolve(), args.stage, args.check)
