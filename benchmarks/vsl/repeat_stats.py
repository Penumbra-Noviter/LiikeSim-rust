"""Repeat-level statistics for cross-engine fixed-speed runs.

Reads ``cross_windows.csv`` (or an equivalent row list) and summarizes one
engine/demand/speed panel.  The pre-registered decision uses control-period
edge-4 exits per run; a Welch 95% interval and a deterministic two-sided
permutation test describe whether a mean difference exceeds repeat variation.
"""
from __future__ import annotations

import argparse
import csv
import json
import math
import random
import statistics
from pathlib import Path

__all__ = [
    "group_runs", "describe", "welch_ci", "permutation_test",
    "t_critical", "compare_speeds", "main",
]
# Two-sided 95% Student-t critical values (used only for the Welch interval).
_T975 = {
    1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571, 6: 2.447, 7: 2.365,
    8: 2.306, 9: 2.262, 10: 2.228, 11: 2.201, 12: 2.179, 13: 2.160,
    14: 2.145, 15: 2.131, 16: 2.120, 17: 2.110, 18: 2.101, 19: 2.093,
    20: 2.086, 25: 2.060, 30: 2.042, 40: 2.021, 60: 2.000, 120: 1.980,
}


def t_critical(df: float) -> float:
    if not math.isfinite(df) or df <= 1:
        return _T975[1]
    if df >= 120:
        return 1.960
    keys = sorted(_T975)
    for low, high in zip(keys, keys[1:]):
        if low <= df <= high:
            frac = (df - low) / (high - low)
            return _T975[low] + frac * (_T975[high] - _T975[low])
    return _T975[keys[-1]]


def describe(values: list[float]) -> dict:
    """Mean / sample sd / min / max / sorted raw values."""
    if not values:
        raise ValueError("no values")
    return {
        "n": len(values),
        "mean": statistics.fmean(values),
        "sd": statistics.stdev(values) if len(values) > 1 else 0.0,
        "min": min(values),
        "max": max(values),
        "spread": max(values) - min(values),
        "values": list(values),
    }


def welch_ci(a: list[float], b: list[float], alpha: float = 0.05) -> dict:
    """Welch t interval for mean(a) - mean(b); alpha is two-sided."""
    if len(a) < 2 or len(b) < 2:
        raise ValueError("Welch interval needs at least two values per group")
    diff = statistics.fmean(a) - statistics.fmean(b)
    v1 = statistics.variance(a)
    v2 = statistics.variance(b)
    se = math.sqrt(v1 / len(a) + v2 / len(b))
    if se == 0:
        return {"diff": diff, "se": 0.0, "df": float("inf"), "t_critical": t_critical(float("inf")),
                "alpha": alpha, "low": diff, "high": diff}
    df = (v1 / len(a) + v2 / len(b)) ** 2 / (
        (v1 / len(a)) ** 2 / (len(a) - 1) + (v2 / len(b)) ** 2 / (len(b) - 1)
    )
    # Scale the 95% table by the requested alpha (only 0.05 is intended).
    if abs(alpha - 0.05) > 1e-12:
        raise ValueError("only alpha=0.05 is tabulated")
    t = t_critical(df)
    return {"diff": diff, "se": se, "df": df, "t_critical": t,
            "alpha": alpha, "low": diff - t * se, "high": diff + t * se}


def permutation_test(a: list[float], b: list[float], *, seed: int = 20261224,
                     resamples: int = 20000) -> dict:
    """Two-sided permutation test for a mean difference (deterministic seed)."""
    if len(a) < 2 or len(b) < 2 or resamples < 1:
        raise ValueError("permutation test needs two values per group and resamples >= 1")
    observed = abs(statistics.fmean(a) - statistics.fmean(b))
    pooled = list(a) + list(b)
    n_a = len(a)
    rng = random.Random(seed)
    hits = 0
    for _ in range(resamples):
        rng.shuffle(pooled)
        diff = abs(statistics.fmean(pooled[:n_a]) - statistics.fmean(pooled[n_a:]))
        if diff >= observed - 1e-12:
            hits += 1
    return {
        "observed_abs_diff": observed,
        "resamples": resamples,
        "seed": seed,
        "p_two_sided": (hits + 1) / (resamples + 1),
    }


def group_runs(rows: list[dict], *, engine: str, demand: int) -> dict[int, list[dict]]:
    """Group rows by speed and task_id; sum exits/stops and mean reward."""
    grouped: dict[int, dict[str, dict]] = {}
    for row in rows:
        if str(row.get("engine", "")) != engine:
            continue
        if int(float(row.get("demand_pct", -1))) != int(demand):
            continue
        speed = int(float(row["speed_kmh"]))
        task_id = str(row["task_id"])
        entry = grouped.setdefault(speed, {}).setdefault(
            task_id, {"task_id": task_id, "exits": 0.0, "reward": [], "stops": 0.0}
        )
        entry["exits"] += float(row.get("exit_count", 0.0))
        entry["stops"] += float(row.get("stop_event_count", 0.0))
        entry["reward"].append(float(row.get("reward", 0.0)))
    result: dict[int, list[dict]] = {}
    for speed, tasks in sorted(grouped.items()):
        result[speed] = [
            {"task_id": task["task_id"], "exits": task["exits"],
             "reward": statistics.fmean(task["reward"]) if task["reward"] else 0.0,
             "stops": task["stops"]}
            for task in tasks.values()
        ]
    return result


def compare_speeds(by_speed: dict[int, list[dict]], target: int, reference: int,
                   *, seed: int = 20261224, resamples: int = 20000) -> dict:
    if target not in by_speed or reference not in by_speed:
        raise ValueError("target or reference speed missing")
    target_exits = [t["exits"] for t in by_speed[target]]
    reference_exits = [t["exits"] for t in by_speed[reference]]
    return {
        "target_speed_kmh": target,
        "reference_speed_kmh": reference,
        "target": {**describe(target_exits),
                   "reward_mean": statistics.fmean(t["reward"] for t in by_speed[target]),
                   "stops_mean": statistics.fmean(t["stops"] for t in by_speed[target])},
        "reference": {**describe(reference_exits),
                      "reward_mean": statistics.fmean(t["reward"] for t in by_speed[reference]),
                      "stops_mean": statistics.fmean(t["stops"] for t in by_speed[reference])},
        "welch": welch_ci(target_exits, reference_exits),
        "permutation": permutation_test(target_exits, reference_exits, seed=seed, resamples=resamples),
        "decision": (
            "cannot distinguish (95% CI includes 0)"
            if welch_ci(target_exits, reference_exits)["low"] <= 0 <= welch_ci(target_exits, reference_exits)["high"]
            else "CI excludes 0"
        ),
    }


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("csv", type=Path, help="cross_windows.csv from compare_engines.py")
    p.add_argument("--engine", default="java")
    p.add_argument("--demand", type=int, default=100)
    p.add_argument("--target", type=int, default=90)
    p.add_argument("--reference", type=int, default=108)
    p.add_argument("--seed", type=int, default=20261224)
    p.add_argument("--resamples", type=int, default=20000)
    p.add_argument("--out", type=Path, default=None)
    args = p.parse_args(argv)
    with args.csv.open(encoding="utf-8-sig") as handle:
        rows = list(csv.DictReader(handle))
    by_speed = group_runs(rows, engine=args.engine, demand=args.demand)
    summary = {str(speed): describe([t["exits"] for t in tasks]) for speed, tasks in by_speed.items()}
    comparison = compare_speeds(by_speed, args.target, args.reference,
                                seed=args.seed, resamples=args.resamples)
    payload = {"engine": args.engine, "demand_pct": args.demand,
               "speeds": summary, "comparison": comparison}
    text = json.dumps(payload, ensure_ascii=False, indent=2)
    if args.out:
        args.out.write_text(text + "\n", encoding="utf8")
    print(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
