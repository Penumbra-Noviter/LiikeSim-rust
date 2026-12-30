"""0.5.0 phase-3 candidate-2 segment-differentiated speed-limit driver.

Runs the open-loop mechanisms (shared RSU vs per-edge lane speed limits via
the existing ``setLaneSpeedLimit`` protocol) under the same 108/60/108 plan, or
revalidates frozen window logs in ``--check`` mode without starting a simulation.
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
sys.path.insert(0, str(ROOT / "benchmarks/vsl/demand_structure"))
import profiles as base_profiles

__all__ = []

EXE = "vsl_segment_matrix" + (".exe" if os.name == "nt" else "")
NET = ROOT / "networks/highM.xml"
WINDOW_COUNT = 120
WINDOW_S = 30
PREHEAT_S = 180
HORIZON_S = 3600
PULSE_LENGTH_S = 120
GAIN_MIN_PCT = 1.0
EXIT_LOSS_MAX_PCT = 2.0
SCENARIO_ORDER = base_profiles.SCENARIO_ORDER
PULSE_START_S = {
    "stagger": 1200,
    "ramp_pulse": 1500,
    "rapid_fall": 1800,
    "multi_cycle": 900,
}
ARMS = ("fixed108", "shared_vsl", "segment_vsl")
MECHANISMS = {"fixed108": "shared", "shared_vsl": "shared", "segment_vsl": "segment"}
TARGETS = ((2, 1), (2, 2), (2, 3))
TARGETS_ARG = ",".join(f"{edge}:{lane}" for edge, lane in TARGETS)
SEEDS = {
    "dev": [(i, 65000 + i, 75000 + i) for i in range(1, 4)],
    "confirm": [(i, 65100 + i, 75100 + i) for i in range(1, 6)],
}
TAG = {"dev": "dev", "confirm": "s"}
SCALARS = (
    "t", "limit", "broadcasts", "segment_writes", "zone", "zone_sum",
    "latched", "cap", "over", "close", "target", "target_sum", "target_cap",
    "target_over", "merge", "merge_sum", "flow", "exits", "entered",
    "remaining", "pending", "pending_peak", "pending_mean", "waiting",
    "vehicle_ticks", "queue_max_m", "queue_mean_m",
)
TRAFFIC_FIELDS = (
    "zone", "zone_sum", "merge", "merge_sum", "flow", "exits", "entered",
    "entered_road", "remaining", "pending", "pending_peak", "pending_mean",
    "waiting", "vehicle_ticks", "queue_max_m", "queue_mean_m",
)
_T975 = {
    1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571, 6: 2.447, 7: 2.365,
    8: 2.306, 9: 2.262, 10: 2.228, 11: 2.201, 12: 2.179, 13: 2.160,
    14: 2.145, 15: 2.131, 16: 2.120, 17: 2.110, 18: 2.101, 19: 2.093,
    20: 2.086, 25: 2.060, 30: 2.042,
}


def _hash(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def plan_for(scenario: str, arm: str) -> dict:
    if arm == "fixed108":
        segments = [(0, HORIZON_S, 108.0)]
    else:
        start = PULSE_START_S[scenario]
        end = start + PULSE_LENGTH_S
        segments = [(0, start, 108.0), (start, end, 60.0), (end, HORIZON_S, 108.0)]
    return {"segments": [
        {"start_s": float(a), "end_s": float(b), "limit_kmh": float(c)}
        for a, b, c in segments
    ]}


def _expected_window_limit(plan: dict, t: float) -> float:
    limit = plan["segments"][0]["limit_kmh"]
    for segment in plan["segments"]:
        if segment["start_s"] < t:
            limit = segment["limit_kmh"]
    return limit


def _jobs(stage: str) -> dict:
    jobs = {}
    for i, demand, interaction in SEEDS[stage]:
        tag = f"{TAG[stage]}{i}"
        for scenario in SCENARIO_ORDER:
            for arm in ARMS:
                key = f"{tag}-{scenario}-{arm}"
                jobs[key] = {
                    "seed": tag,
                    "scenario": scenario,
                    "arm": arm,
                    "mechanism": MECHANISMS[arm],
                    "targets": TARGETS_ARG,
                    "demand_seed": str(demand),
                    "interaction_seed": str(interaction),
                    "pulse_start_s": PULSE_START_S[scenario],
                    "pulse_end_s": PULSE_START_S[scenario] + PULSE_LENGTH_S,
                    "plan": plan_for(scenario, arm),
                }
    return jobs


def _validate(rows, job, control=None, control_name=""):
    if len(rows) != WINDOW_COUNT:
        raise ValueError("missing windows")
    plan = job["plan"]
    mechanism = job["mechanism"]
    target_count = len(job["targets"].split(","))
    expected_writes = 0 if mechanism == "shared" else target_count * len(plan["segments"])
    exits_cum = 0
    prev_entered = 0
    prev_road: dict[int, dict] = {}
    writes_total = 0
    for i, row in enumerate(rows):
        t = (i + 1) * WINDOW_S
        if row.get("t") != t:
            raise ValueError(f"window time {t}")
        if row.get("mechanism") != mechanism:
            raise ValueError(f"mechanism mismatch at {t}")
        for key in SCALARS:
            value = row.get(key)
            if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
                raise ValueError(f"bad {key} at {t}")
        if row.get("limit") != _expected_window_limit(plan, t):
            raise ValueError(f"limit replay mismatch at {t}")
        expected_broadcasts = 30 if mechanism == "shared" else 0
        if row.get("broadcasts") != expected_broadcasts:
            raise ValueError(f"broadcast count at {t}")
        if row.get("rsu_target") is not (mechanism == "shared"):
            raise ValueError(f"rsu target flag at {t}")
        writes_total += row["segment_writes"]
        base_flag = row.get("shared_caps_base")
        if type(base_flag) is not bool:
            raise ValueError(f"shared_caps_base type at {t}")
        if mechanism == "segment" and not base_flag:
            raise ValueError(f"segment arm changed shared type caps at {t}")
        if not 0 < row["merge"] <= row["zone"] <= row["vehicle_ticks"]:
            raise ValueError(f"bad zone/merge counts at {t}")
        if any(row[k] > row["zone"] for k in ("latched", "cap", "over", "close")):
            raise ValueError(f"bad zone flag count at {t}")
        if row["target"] > row["vehicle_ticks"] or any(
                row[k] > row["target"] for k in ("target_cap", "target_over")):
            raise ValueError(f"bad target counts at {t}")
        lanes = row.get("lanes")
        if not isinstance(lanes, list) or not lanes:
            raise ValueError(f"missing lanes at {t}")
        keys = [(x.get("edge"), x.get("lane")) for x in lanes]
        if keys != sorted(keys) or len(keys) != len(set(keys)):
            raise ValueError(f"lane order at {t}")
        totals = {key: 0 for key in ("count", "sum", "latched", "cap", "over", "close")}
        for lane in lanes:
            if not isinstance(lane.get("edge"), int) or not isinstance(lane.get("lane"), int):
                raise ValueError(f"bad lane id at {t}")
            for key in totals:
                value = lane.get(key)
                if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
                    raise ValueError(f"bad lane {key} at {t}")
                totals[key] += value
            if any(lane[k] > lane["count"] for k in ("latched", "cap", "over", "close")):
                raise ValueError(f"bad lane flags at {t}")
        if (totals["count"], totals["latched"], totals["cap"], totals["over"],
                totals["close"]) != (
                row["zone"], row["latched"], row["cap"], row["over"], row["close"]):
            raise ValueError(f"lane aggregate mismatch at {t}")
        if totals["sum"] != row["zone_sum"]:
            raise ValueError(f"lane speed sum mismatch at {t}")
        roads = row.get("entered_road")
        if not isinstance(roads, list) or [x.get("road") for x in roads] != list(base_profiles.ROADS):
            raise ValueError(f"entered_road roads at {t}")
        road_total = 0
        for entry in roads:
            value = entry.get("entered")
            if type(value) not in (int, float) or value < 0 or value < prev_road.get(entry["road"], 0):
                raise ValueError(f"entered_road at {t}")
            prev_road[entry["road"]] = value
            road_total += value
        if road_total != row["entered"] or row["entered"] < prev_entered:
            raise ValueError(f"entered total at {t}")
        prev_entered = row["entered"]
        exits_cum += row["exits"]
        if row["entered"] != exits_cum + row["remaining"]:
            raise ValueError(f"ledger mismatch at {t}")
        if control is not None:
            base = control[i]
            if t <= job["pulse_start_s"]:
                if job["arm"] == "shared_vsl" and row != base:
                    raise ValueError(f"pre-pulse shared row mismatch at {t}")
                for field in TRAFFIC_FIELDS:
                    if row.get(field) != base.get(field):
                        raise ValueError(f"pre-pulse traffic mismatch {field} at {t}")
            if row["entered"] + row["pending"] != base["entered"] + base["pending"]:
                raise ValueError(f"arrival mismatch at {t} vs {control_name}")
    if writes_total != expected_writes:
        raise ValueError(f"segment write count {writes_total}, expected {expected_writes}")
    if mechanism == "shared" and all(row["shared_caps_base"] for row in rows):
        raise ValueError("shared arm never changed shared type cap")


def _stats(values):
    n = len(values)
    mean = sum(values) / n
    if n == 1:
        return {"n": n, "mean": mean, "sd": 0.0, "ci95_low": mean, "ci95_high": mean}
    variance = sum((value - mean) ** 2 for value in values) / (n - 1)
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


def _speed_kmh(rows, field_prefix):
    count = sum(row[field_prefix] for row in rows)
    if count <= 0:
        raise ValueError(f"empty {field_prefix} sample")
    total = sum(row[field_prefix + "_sum"] for row in rows)
    return 3.6 * total / count / 1e6


def _summary(rows, job):
    control = [row for row in rows if PREHEAT_S < row["t"] <= HORIZON_S]
    if not control:
        raise ValueError("empty control slice")
    pulse = [row for row in rows if row["limit"] != 108.0]
    zone = sum(row["zone"] for row in control)
    target = sum(row["target"] for row in control)
    pulse_zone = sum(row["zone"] for row in pulse)
    pulse_cap = sum(row["cap"] for row in pulse)
    pulse_target = sum(row["target"] for row in pulse)
    pulse_target_cap = sum(row["target_cap"] for row in pulse)
    return {
        "window_s": [PREHEAT_S, HORIZON_S],
        "cost_s": sum(row["vehicle_ticks"] + row["waiting"] for row in control) / 10.0,
        "vehicle_s": sum(row["vehicle_ticks"] for row in control) / 10.0,
        "waiting_s": sum(row["waiting"] for row in control) / 10.0,
        "exits": sum(row["exits"] for row in control),
        "flow": sum(row["flow"] for row in control),
        "zone_speed_kmh": _speed_kmh(control, "zone"),
        "effective_fraction": sum(row["cap"] for row in control) / zone if zone else 0.0,
        "latched_fraction": sum(row["latched"] for row in control) / zone if zone else 0.0,
        "over_limit_fraction": sum(row["over"] for row in control) / zone if zone else 0.0,
        "target_speed_kmh": _speed_kmh(control, "target"),
        "target_effective_fraction": (
            sum(row["target_cap"] for row in control) / target if target else 0.0
        ),
        "target_over_limit_fraction": (
            sum(row["target_over"] for row in control) / target if target else 0.0
        ),
        "pulse_windows": len(pulse),
        "pulse_zone_samples": pulse_zone,
        "pulse_cap_samples": pulse_cap,
        "pulse_effective_fraction": pulse_cap / pulse_zone if pulse_zone else 0.0,
        "pulse_over_limit_fraction":
            sum(row["over"] for row in pulse) / pulse_zone if pulse_zone else 0.0,
        "pulse_zone_speed_kmh": _speed_kmh(pulse, "zone") if pulse else None,
        "pulse_target_samples": pulse_target,
        "pulse_target_cap_samples": pulse_target_cap,
        "pulse_target_effective_fraction":
            pulse_target_cap / pulse_target if pulse_target else 0.0,
        "pulse_target_over_limit_fraction":
            sum(row["target_over"] for row in pulse) / pulse_target if pulse_target else 0.0,
        "pulse_target_speed_kmh": _speed_kmh(pulse, "target") if pulse else None,
        "pulse_limit": pulse[0]["limit"] if pulse else None,
    }


def _classify(summary):
    gain = summary["gain_pct"]
    losses = [pair["exit_loss_pct"] for pair in summary["pairs"]]
    if not all(pair["response_observed"] for pair in summary["pairs"]):
        return "inactive"
    if any(loss > EXIT_LOSS_MAX_PCT + 1e-9 for loss in losses):
        return "exit_guard"
    if gain["mean"] <= GAIN_MIN_PCT:
        return "no_gain"
    if gain["ci95_low"] > GAIN_MIN_PCT:
        return "candidate"
    return "inconclusive"


def _mechanism_verdict(ci95_low, ci95_high):
    if ci95_high < 0:
        return "segment_better"
    if ci95_low > 0:
        return "shared_better"
    return "inconclusive"


def _arm_summary(pairs):
    gains = [p["gain_pct"] for p in pairs]
    losses = [p["exit_loss_pct"] for p in pairs]
    deltas = [p["cost_delta_s"] for p in pairs]
    speed = [p["zone_speed_d_kmh"] for p in pairs]
    eff = [p["effective_fraction_delta"] for p in pairs]
    pulse_eff = [p["pulse_effective_fraction"] for p in pairs]
    target_eff = [p["target_effective_fraction_delta"] for p in pairs]
    summary = {
        "pairs": pairs,
        "gain_pct": _stats(gains),
        "exit_loss_pct": _stats(losses),
        "cost_delta_s": _stats(deltas),
        "zone_speed_d_kmh": _stats(speed),
        "effective_fraction_delta": _stats(eff),
        "pulse_effective_fraction": _stats(pulse_eff),
        "target_effective_fraction_delta": _stats(target_eff),
    }
    summary["verdict"] = _classify(summary)
    return summary


def _analyze(stage, jobs, data):
    cells = {}
    pairs_by_scenario = {scenario: {"shared_vsl": [], "segment_vsl": []}
                         for scenario in SCENARIO_ORDER}
    for name, job in jobs.items():
        rows, _ = data[name]
        cells[name] = _summary(rows, job)
    for i, _, _ in SEEDS[stage]:
        tag = f"{TAG[stage]}{i}"
        for scenario in SCENARIO_ORDER:
            fixed_name = f"{tag}-{scenario}-fixed108"
            fixed_rows, _ = data[fixed_name]
            fixed = cells[fixed_name]
            for arm in ("shared_vsl", "segment_vsl"):
                name = f"{tag}-{scenario}-{arm}"
                rows, _ = data[name]
                summary = cells[name]
                base_cost = fixed["cost_s"]
                arm_cost = summary["cost_s"]
                base_exits = fixed["exits"]
                arm_exits = summary["exits"]
                pair = {
                    "seed": tag, "scenario": scenario, "arm": arm,
                    "control": fixed, "arm_summary": summary,
                    "cost_delta_s": arm_cost - base_cost,
                    "gain_pct": 100.0 * (base_cost - arm_cost) / base_cost,
                    "exit_loss_pct": 100.0 * (base_exits - arm_exits) / base_exits,
                    "exits_delta": arm_exits - base_exits,
                    "cost_delta_pct": 100.0 * (arm_cost - base_cost) / base_cost,
                    "zone_speed_d_kmh": summary["zone_speed_kmh"] - fixed["zone_speed_kmh"],
                    "effective_fraction_delta":
                        summary["effective_fraction"] - fixed["effective_fraction"],
                    "pulse_effective_fraction": summary["pulse_effective_fraction"],
                    "target_speed_d_kmh":
                        summary["target_speed_kmh"] - fixed["target_speed_kmh"],
                    "target_effective_fraction_delta":
                        summary["target_effective_fraction"]
                        - fixed["target_effective_fraction"],
                    "pulse_target_samples": summary["pulse_target_samples"],
                    "pulse_target_cap_samples": summary["pulse_target_cap_samples"],
                    "pulse_target_effective_fraction":
                        summary["pulse_target_effective_fraction"],
                    "response_observed":
                        summary["pulse_target_samples"] > 0
                        and summary["pulse_target_cap_samples"] > 0,
                }
                pairs_by_scenario[scenario][arm].append(pair)
    scenarios = {}
    for scenario in SCENARIO_ORDER:
        arms = {}
        for arm in ("shared_vsl", "segment_vsl"):
            groups = pairs_by_scenario[scenario][arm]
            if len(groups) != len(SEEDS[stage]):
                raise ValueError("incomplete pairs")
            arms[arm] = _arm_summary(groups)
        segment_pairs = []
        for index in range(len(SEEDS[stage])):
            tag = f"{TAG[stage]}{index + 1}"
            shared = arms["shared_vsl"]["pairs"][index]
            segment = arms["segment_vsl"]["pairs"][index]
            shared_cost = shared["arm_summary"]["cost_s"]
            segment_cost = segment["arm_summary"]["cost_s"]
            shared_exits = shared["arm_summary"]["exits"]
            segment_exits = segment["arm_summary"]["exits"]
            segment_pairs.append({
                "seed": tag, "scenario": scenario,
                "cost_delta_s": segment_cost - shared_cost,
                "gain_vs_shared_pct": 100.0 * (shared_cost - segment_cost) / shared_cost,
                "exit_loss_vs_shared_pct": 100.0 * (shared_exits - segment_exits) / shared_exits,
                "exits_delta": segment_exits - shared_exits,
                "zone_speed_d_kmh":
                    segment["arm_summary"]["zone_speed_kmh"]
                    - shared["arm_summary"]["zone_speed_kmh"],
                "effective_fraction_delta":
                    segment["arm_summary"]["effective_fraction"]
                    - shared["arm_summary"]["effective_fraction"],
                "target_speed_d_kmh":
                    segment["arm_summary"]["target_speed_kmh"]
                    - shared["arm_summary"]["target_speed_kmh"],
                "target_effective_fraction_delta":
                    segment["arm_summary"]["target_effective_fraction"]
                    - shared["arm_summary"]["target_effective_fraction"],
                "pulse_target_effective_fraction_delta":
                    segment["arm_summary"]["pulse_target_effective_fraction"]
                    - shared["arm_summary"]["pulse_target_effective_fraction"],
                "segment_pulse_target_effective_fraction":
                    segment["arm_summary"]["pulse_target_effective_fraction"],
                "shared_pulse_target_effective_fraction":
                    shared["arm_summary"]["pulse_target_effective_fraction"],
            })
        mechanism_stats = {
            "cost_delta_s": _stats([p["cost_delta_s"] for p in segment_pairs]),
            "gain_vs_shared_pct": _stats([p["gain_vs_shared_pct"] for p in segment_pairs]),
            "exit_loss_vs_shared_pct":
                _stats([p["exit_loss_vs_shared_pct"] for p in segment_pairs]),
            "zone_speed_d_kmh": _stats([p["zone_speed_d_kmh"] for p in segment_pairs]),
            "effective_fraction_delta":
                _stats([p["effective_fraction_delta"] for p in segment_pairs]),
            "target_speed_d_kmh": _stats([p["target_speed_d_kmh"] for p in segment_pairs]),
            "target_effective_fraction_delta":
                _stats([p["target_effective_fraction_delta"] for p in segment_pairs]),
            "pulse_target_effective_fraction_delta":
                _stats([p["pulse_target_effective_fraction_delta"] for p in segment_pairs]),
        }
        lo = mechanism_stats["cost_delta_s"]["ci95_low"]
        hi = mechanism_stats["cost_delta_s"]["ci95_high"]
        mechanism_stats["verdict"] = _mechanism_verdict(lo, hi)
        scenarios[scenario] = {
            "pulse_start_s": PULSE_START_S[scenario],
            "pulse_end_s": PULSE_START_S[scenario] + PULSE_LENGTH_S,
            "arms": arms,
            "mechanism": {"pairs": segment_pairs, **mechanism_stats},
        }
    segment_verdicts = [scenarios[s]["arms"]["segment_vsl"]["verdict"]
                        for s in SCENARIO_ORDER]
    mechanism_verdicts = [scenarios[s]["mechanism"]["verdict"] for s in SCENARIO_ORDER]
    usable = all(verdict == "candidate" for verdict in segment_verdicts)
    increment = all(verdict == "segment_better" for verdict in mechanism_verdicts)
    if usable and increment:
        overall = "supported"
    elif all(verdict in ("no_gain", "exit_guard", "inactive")
             for verdict in segment_verdicts):
        overall = "no_engineering_benefit"
    else:
        overall = "inconclusive"
    return {
        "stage": stage,
        "seeds": {TAG[stage] + str(i): {"demand": str(d), "interaction": str(s)}
                  for i, d, s in SEEDS[stage]},
        "pulses": {s: {"start_s": PULSE_START_S[s], "length_s": PULSE_LENGTH_S,
                       "limit_kmh": 60.0} for s in SCENARIO_ORDER},
        "targets": [f"{edge}:{lane}" for edge, lane in TARGETS],
        "cells": cells,
        "scenarios": scenarios,
        "overall": {
            "verdict": overall,
            "usable_benefit_all_scenarios": usable,
            "mechanism_increment_all_scenarios": increment,
            "segment_verdicts": dict(zip(SCENARIO_ORDER, segment_verdicts)),
            "mechanism_verdicts": dict(zip(SCENARIO_ORDER, mechanism_verdicts)),
        },
    }


def _matrix(out: Path, stage: str, check: bool):
    manifest = out / ("inputs.json" if stage == "confirm" else "dev_inputs.json")
    result_path = out / ("results.json" if stage == "confirm" else "dev_results.json")
    exe = out / EXE
    source = NET.read_bytes()
    nets = {sid: base_profiles.build_net(source, sid) for sid in SCENARIO_ORDER}
    if not check:
        out.mkdir(parents=True, exist_ok=False)
        for sid, raw in nets.items():
            (out / f"{sid}.xml").write_bytes(raw)
        shutil.copy(ROOT / "target/release/examples" / EXE, exe)
    for sid, raw in nets.items():
        if (out / f"{sid}.xml").read_bytes() != raw:
            raise ValueError(f"derived network mismatch: {sid}")
    files = [
        HERE / "PREREGISTRATION.md", Path(__file__),
        ROOT / "benchmarks/vsl/demand_structure/profiles.py",
        ROOT / "examples/vsl_segment_matrix.rs", ROOT / "examples/common/mod.rs",
        NET, exe, *[out / f"{sid}.xml" for sid in SCENARIO_ORDER],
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
                    [str(exe), str(out / f"{job['scenario']}.xml"), str(plan_path),
                     job["mechanism"], job["targets"]],
                    env=env, check=True, stdout=stream, cwd=folder, timeout=900)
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
        control_name = ""
        if job["arm"] != "fixed108":
            control_name = f"{job['seed']}-{job['scenario']}-fixed108"
            control = data[control_name][0]
        _validate(rows, job, control, control_name)
    results = _analyze(stage, jobs, data)
    if frozen != inputs():
        raise ValueError("inputs changed")
    if check:
        if json.loads(result_path.read_text(encoding="utf8")) != results:
            raise ValueError("analysis mismatch")
    else:
        result_path.write_text(
            json.dumps(results, ensure_ascii=False, separators=(",", ":")),
            encoding="utf8")
    print(json.dumps({
        "stage": stage,
        "overall": results["overall"],
        "arms": {s: {a: v["verdict"] for a, v in info["arms"].items()}
                 for s, info in results["scenarios"].items()},
        "mechanism": {s: info["mechanism"]["verdict"]
                      for s, info in results["scenarios"].items()},
    }, ensure_ascii=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--stage", choices=("dev", "confirm"), default="dev")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    _matrix(args.out.resolve(), args.stage, args.check)
