"""Unified trip-cost, congestion, conservation and paired-scenario statistics (T-979).

Statistics period is ``(preheat_s, max_s]``; preheat is excluded and the end is
a sampling truncation, never an absorbing state.  Vehicle conservation and
vehicle-seconds are checked from the per-vehicle ledger against the aggregate
observer.  Comparisons pair runs by ``(scenario_id, repeat)`` only, require the same
``(preheat_s, max_s]`` analysis period, and collapse repeats with the same
deterministic input.  Missing pairs, zero-exit trip-time samples, invalid runs,
mismatched periods and duplicate run keys are reported and excluded, never
replaced by available means.
"""
from __future__ import annotations

import argparse
import json
import math
import statistics
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "benchmarks/vsl"))
import repeat_stats as rs  # noqa: E402

__all__ = ["load_run", "summarize_run", "compare_runs", "main"]
TOL = 1e-6
METRICS = (
    "exits", "completed_in_period_mean_s", "completed_in_period_vehicle_seconds",
    "unfinished_count", "unfinished_in_period_mean_s", "unfinished_in_period_vehicle_seconds",
    "vehicle_seconds", "entry_waiting_vehicle_seconds", "entry_waiting_per_new_entry_s",
    "queue_mean_m", "queue_p95_m", "queue_max_m", "edge4_mean_travel_s",
    "mainline_exits", "ramp_exits", "mainline_new_entries", "ramp_new_entries",
    "mainline_unfinished_count", "ramp_unfinished_count",
    "mainline_completed_in_period_mean_s", "ramp_completed_in_period_mean_s",
    "mainline_unfinished_in_period_mean_s", "ramp_unfinished_in_period_mean_s",
)


def _jsonl(path: Path) -> list[dict]:
    return [json.loads(line) for line in
            path.read_text(encoding="utf-8-sig").splitlines() if line.strip()]


def load_run(path: str | Path) -> dict:
    root = Path(path).resolve()
    config = json.loads((root / "config.json").read_text(encoding="utf-8-sig"))
    observer = json.loads((root / "observer.json").read_text(encoding="utf-8-sig"))
    windows = _jsonl(root / "windows.jsonl")
    trips = _jsonl(root / "trips.jsonl")
    return {"root": str(root), "config": config, "observer": observer,
            "windows": windows, "trips": trips}


def _which(mapping: dict, key: str) -> None:
    mapping[key] = mapping.get(key, 0) + 1


def summarize_run(run: dict) -> dict:
    """Compute one run's unified-period summary and conservation verdict."""
    cfg, obs = run["config"], run["observer"]
    errors: list[str] = []
    dt = float(obs.get("dt_s", 0.1))
    preheat, max_s = float(cfg["preheat_s"]), float(cfg["max_s"])
    window_s = float(cfg["window_s"])
    preheat_tick, end_tick = round(preheat / dt), round(max_s / dt)
    expected_windows = round(max_s / window_s)
    windows = sorted(run["windows"], key=lambda w: float(w["start_s"]))
    if len(windows) != expected_windows:
        errors.append(f"window count {len(windows)} != {expected_windows}")
    for index, window in enumerate(windows):
        if abs(float(window["start_s"]) - index * window_s) > 1e-9 \
                or abs(float(window["end_s"]) - (index + 1) * window_s) > 1e-9:
            errors.append(f"window gap at index {index}")
            break
    control_windows = [w for w in windows if float(w["start_s"]) >= preheat - 1e-9]
    if not control_windows or abs(float(control_windows[0]["start_s"]) - preheat) > 1e-9:
        errors.append("control windows do not start at preheat")
    sum_vehicle_seconds = sum(float(w["vehicle_seconds"]) for w in control_windows)
    sum_pending_seconds = sum(float(w["pending_vehicle_seconds"]) for w in control_windows)
    if not math.isclose(sum_vehicle_seconds, float(obs["vehicle_seconds_control"]),
                        abs_tol=TOL, rel_tol=0):
        errors.append("window/observer vehicle_seconds mismatch")
    if not math.isclose(sum_pending_seconds, float(obs["pending_vehicle_seconds"]),
                        abs_tol=TOL, rel_tol=0):
        errors.append("window/observer pending_vehicle_seconds mismatch")
    origin_names = ("mainline", "ramp")
    by_origin = {name: {"new_entries": 0, "exits_in_period": 0,
                        "completed_in_period_count": 0, "completed_in_period_seconds": 0.0,
                        "unfinished_count": 0, "unfinished_in_period_seconds": 0.0,
                        "vehicle_seconds": 0.0} for name in origin_names}
    present_start = new_entries = exits_period = present_end = 0
    ledger_seconds = 0.0
    completed_seconds = 0.0
    unfinished_seconds = 0.0
    completed_count = 0
    unfinished_count = 0
    exit_edge4 = 0
    for trip in run["trips"]:
        entry_tick = int(trip["entry_tick"])
        completed = bool(trip["completed"])
        exit_tick = int(trip["exit_tick"]) if trip.get("exit_tick") is not None else None
        exit_exclusive = (exit_tick if exit_tick is not None else end_tick + 1)
        origin = str(trip.get("origin", "mainline"))
        if origin not in by_origin:
            errors.append(f"unknown origin {origin!r}")
            origin = "mainline"
        start_tick = max(entry_tick, preheat_tick + 1)
        end_presence = min(exit_exclusive - 1, end_tick)
        ticks = max(0, end_presence - start_tick + 1)
        seconds = ticks * dt
        ledger_seconds += seconds
        by_origin[origin]["vehicle_seconds"] += seconds
        if entry_tick <= preheat_tick < exit_exclusive:
            present_start += 1
        if preheat_tick < entry_tick <= end_tick:
            new_entries += 1
            by_origin[origin]["new_entries"] += 1
        if completed and preheat_tick < exit_tick <= end_tick:
            exits_period += 1
            by_origin[origin]["exits_in_period"] += 1
            if bool(trip.get("exited_throughput_edge")):
                exit_edge4 += 1
        if entry_tick <= end_tick < exit_exclusive:
            present_end += 1
            unfinished_count += 1
            unfinished_seconds += seconds
            by_origin[origin]["unfinished_count"] += 1
            by_origin[origin]["unfinished_in_period_seconds"] += seconds
        if completed and preheat_tick < exit_tick <= end_tick:
            completed_count += 1
            completed_seconds += seconds
            by_origin[origin]["completed_in_period_count"] += 1
            by_origin[origin]["completed_in_period_seconds"] += seconds
    if present_start + new_entries != exits_period + present_end:
        errors.append(f"vehicle conservation failed: {present_start}+{new_entries}"
                      f" != {exits_period}+{present_end}")
    if not math.isclose(ledger_seconds, sum_vehicle_seconds, abs_tol=TOL, rel_tol=0):
        errors.append(f"ledger vehicle_seconds {ledger_seconds} != window {sum_vehicle_seconds}")
    exits = sum(int(w["exits"]) for w in control_windows)
    edge4_s = sum(float(w["edge4_travel_time_sum_s"]) for w in control_windows)
    control_hours = (max_s - preheat) / 3600.0
    for bucket in by_origin.values():
        count = bucket["completed_in_period_count"]
        bucket["completed_in_period_mean_s"] = (
            bucket["completed_in_period_seconds"] / count if count else None)
        count = bucket["unfinished_count"]
        bucket["unfinished_in_period_mean_s"] = (
            bucket["unfinished_in_period_seconds"] / count if count else None)
    summary = {
        "root": run["root"], "scenario_id": cfg.get("scenario_id"),
        "repeat": int(cfg.get("repeat", 1)), "policy_id": cfg.get("policy_id"),
        "policy": cfg.get("policy"),
        "preheat_s": preheat, "max_s": max_s, "period_s": max_s - preheat,
        "period_rule": "(preheat_s, max_s]; preheat excluded; max_s is sampling truncation",
        "valid": not errors, "errors": errors,
        "exits": exits, "flow_vph": exits / control_hours if control_hours > 0 else None,
        "edge4_mean_travel_s": edge4_s / exits if exits else None,
        "queue_mean_m": obs.get("queue_mean_m"), "queue_p95_m": obs.get("queue_p95_m"),
        "queue_max_m": obs.get("queue_max_m"),
        "queue_mean_window_weighted_m": (
            sum(float(w["queue_mean_m"]) * (float(w["end_s"]) - float(w["start_s"]))
                for w in control_windows if w.get("queue_mean_m") is not None) /
            sum(float(w["end_s"]) - float(w["start_s"]) for w in control_windows
                if w.get("queue_mean_m") is not None)
            if any(w.get("queue_mean_m") is not None for w in control_windows) else None),
        "entry_waiting_vehicle_seconds": sum_pending_seconds,
        "entry_waiting_per_new_entry_s": (
            sum_pending_seconds / new_entries if new_entries else None),
        "pending_peak": obs.get("pending_peak"),
        "new_entries": new_entries, "present_at_start": present_start,
        "exits_in_period": exits_period, "present_at_end": present_end,
        "completed_in_period_count": completed_count,
        "completed_in_period_vehicle_seconds": completed_seconds,
        "completed_in_period_mean_s": completed_seconds / completed_count
        if completed_count else None,
        "completed_full_duration_mean_s": (
            statistics.fmean(float(t["duration_s"]) for t in run["trips"]
                             if bool(t["completed"])
                             and preheat_tick < int(t["exit_tick"]) <= end_tick)
            if completed_count else None),
        "unfinished_count": unfinished_count,
        "unfinished_in_period_vehicle_seconds": unfinished_seconds,
        "unfinished_in_period_mean_s": unfinished_seconds / unfinished_count
        if unfinished_count else None,
        "vehicle_seconds": sum_vehicle_seconds,
        "ledger_vehicle_seconds": ledger_seconds,
        "trips_exited_throughput_edge": exit_edge4,
        "edge_exit_difference": exit_edge4 - exits,
        "by_origin": by_origin,
        "mainline_exits": by_origin["mainline"]["exits_in_period"],
        "ramp_exits": by_origin["ramp"]["exits_in_period"],
        "mainline_new_entries": by_origin["mainline"]["new_entries"],
        "ramp_new_entries": by_origin["ramp"]["new_entries"],
        "mainline_unfinished_count": by_origin["mainline"]["unfinished_count"],
        "ramp_unfinished_count": by_origin["ramp"]["unfinished_count"],
        "mainline_completed_in_period_mean_s":
            by_origin["mainline"]["completed_in_period_mean_s"],
        "ramp_completed_in_period_mean_s": by_origin["ramp"]["completed_in_period_mean_s"],
        "mainline_unfinished_in_period_mean_s":
            by_origin["mainline"]["unfinished_in_period_mean_s"],
        "ramp_unfinished_in_period_mean_s": by_origin["ramp"]["unfinished_in_period_mean_s"],
        "zero_exit": completed_count == 0,
        "by_origin_metrics_valid": not errors,
    }
    return summary


def paired_stats(differences: list[float]) -> dict:
    n = len(differences)
    if n == 0:
        return {"n": 0, "mean": None, "sd": None, "low": None, "high": None,
                "note": "no valid matched pairs"}
    mean = statistics.fmean(differences)
    if n == 1:
        return {"n": 1, "mean": mean, "sd": None, "low": None, "high": None,
                "note": "one pair: no interval computed"}
    sd = statistics.stdev(differences)
    half = rs.t_critical(n - 1) * sd / math.sqrt(n)
    return {"n": n, "mean": mean, "sd": sd, "low": mean - half, "high": mean + half,
            "note": "paired 95% t interval"}


_DETERMINISTIC_CONFIG_KEYS = (
    "scenario_id", "scenario", "policy_id", "policy", "ls_seed", "demand_seed",
    "preheat_s", "max_s", "window_s", "throughput_edge", "net_sha256", "exe_sha256",
    "source_policy_log",
)


def _deterministic_input(run: dict) -> str:
    """Identity of all inputs that make a Rust replay deterministic (repeat label excluded)."""
    config = run.get("config", {})
    return json.dumps({key: config.get(key) for key in _DETERMINISTIC_CONFIG_KEYS},
                      sort_keys=True, ensure_ascii=False)


def compare_runs(runs: list[dict], target_policy: str, reference_policy: str) -> dict:
    """Pair by scenario/repeat; exclude duplicates, invalid and zero-exit pairs.

    Repeats with the same deterministic input (same scenario, policy, seeds and
    statistical window) are collapsed to the lowest repeat label: a deterministic
    replay with a new repeat number does not add an independent sample.
    """
    summaries = [summarize_run(run) for run in runs]
    signatures = [_deterministic_input(run) for run in runs]
    keys: dict[tuple, list[int]] = {}
    for index, summary in enumerate(summaries):
        key = (summary.get("scenario_id"), summary.get("policy_id"),
               summary.get("repeat"))
        keys.setdefault(key, []).append(index)
    duplicates = [{"scenario_id": key[0], "policy_id": key[1], "repeat": key[2],
                   "runs": [summaries[i]["root"] for i in indices]}
                  for key, indices in keys.items() if len(indices) > 1]
    duplicate_indices = {i for indices in keys.values() if len(indices) > 1
                         for i in indices}
    valid = {}
    valid_signatures = {}
    invalid = []
    for index, summary in enumerate(summaries):
        if index in duplicate_indices:
            continue
        if summary["scenario_id"] is None or not summary["valid"]:
            invalid.append({
                "root": summary.get("root"), "errors": summary["errors"],
                "scenario_id": summary["scenario_id"],
                "reason": "missing_scenario_id" if summary["scenario_id"] is None
                else "invalid_summary",
            })
            continue
        key = (summary["scenario_id"], summary["policy_id"], summary["repeat"])
        valid[key] = summary
        valid_signatures[key] = signatures[index]
    deterministic_groups: dict[tuple, list[tuple]] = {}
    for key, summary in valid.items():
        deterministic_key = (key[0], key[1], valid_signatures[key])
        deterministic_groups.setdefault(deterministic_key, []).append((key[2], summary))
    deterministic_duplicates = []
    for (scenario_id, policy_id, _signature), group in sorted(
            deterministic_groups.items(),
            key=lambda item: (str(item[0][0]), str(item[0][1]), item[0][2])):
        if len(group) < 2:
            continue
        group.sort(key=lambda item: item[0])
        kept_repeat = group[0][0]
        ignored = group[1:]
        deterministic_duplicates.append({
            "scenario_id": scenario_id, "policy_id": policy_id,
            "kept_repeat": kept_repeat,
            "ignored_repeats": [repeat for repeat, _ in ignored],
            "runs": [summary["root"] for _, summary in group],
            "reason": "same deterministic input; repeat label is not an independent sample",
        })
        for repeat, _ in ignored:
            valid.pop((scenario_id, policy_id, repeat), None)
    pairs, unpaired, period_mismatches = [], [], []
    scenario_repeats = {(s, r) for (s, p, r) in valid}
    for scenario_id, repeat in sorted(scenario_repeats, key=str):
        target = valid.get((scenario_id, target_policy, repeat))
        reference = valid.get((scenario_id, reference_policy, repeat))
        if target is None or reference is None:
            unpaired.append({"scenario_id": scenario_id, "repeat": repeat,
                             "missing": [p for p, v in ((target_policy, target),
                                                        (reference_policy, reference))
                                         if v is None]})
            continue
        if (abs(target["preheat_s"] - reference["preheat_s"]) > 1e-9
                or abs(target["max_s"] - reference["max_s"]) > 1e-9):
            mismatch = {
                "scenario_id": scenario_id, "repeat": repeat,
                "reason": "period_mismatch",
                "target_period": {"preheat_s": target["preheat_s"], "max_s": target["max_s"]},
                "reference_period": {"preheat_s": reference["preheat_s"],
                                     "max_s": reference["max_s"]},
            }
            period_mismatches.append(mismatch)
            unpaired.append({**mismatch, "missing": []})
            continue
        pairs.append((target, reference))
    comparisons = {}
    for metric in METRICS:
        differences, excluded = [], {}
        for target, reference in pairs:
            tv, rv = target.get(metric), reference.get(metric)
            if tv is None or rv is None:
                _which(excluded, "zero_exit_or_missing")
                continue
            differences.append(float(tv) - float(rv))
        result = paired_stats(differences)
        result["excluded_pairs"] = excluded
        comparisons[metric] = result
    return {
        "target_policy": target_policy, "reference_policy": reference_policy,
        "n_pairs": len(pairs), "pairs": [
            {"scenario_id": t["scenario_id"], "repeat": t["repeat"]} for t, _ in pairs],
        "unpaired": unpaired, "duplicates": duplicates,
        "deterministic_duplicates": deterministic_duplicates, "invalid": invalid,
        "period_mismatches": period_mismatches,
        "comparisons": comparisons, "runs": summaries,
        "note": "differences are target - reference; missing/zero-exit/duplicate/"
                "period-mismatch runs excluded; same-input repeats collapsed to one sample",
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    p_sum = sub.add_parser("summary")
    p_sum.add_argument("runs", nargs="+", type=Path)
    p_cmp = sub.add_parser("compare")
    p_cmp.add_argument("runs", nargs="+", type=Path)
    p_cmp.add_argument("--target-policy", required=True)
    p_cmp.add_argument("--reference-policy", required=True)
    p_cmp.add_argument("--out", type=Path, default=None)
    args = parser.parse_args(argv)
    try:
        loaded = [load_run(path) for path in args.runs]
        if args.command == "summary":
            payload = [summarize_run(run) for run in loaded]
        else:
            payload = compare_runs(loaded, args.target_policy, args.reference_policy)
        text = json.dumps(payload, ensure_ascii=False, indent=2)
        if getattr(args, "out", None) is not None:
            args.out.write_text(text + "\n", encoding="utf8")
        print(text, flush=True)
        if args.command == "summary":
            return 0 if all(item["valid"] for item in payload) else 1
        ok = (not payload["invalid"] and not payload["duplicates"]
              and not payload["unpaired"] and payload["n_pairs"] > 0)
        return 0 if ok else 1
    except Exception as exc:
        print(f"error: {exc}", file=sys.stderr, flush=True)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
