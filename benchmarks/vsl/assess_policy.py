"""Assess the preregistered highM experiment from local trip-run directories."""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import re
import statistics
from pathlib import Path

import control_policy as cp
import scenario_library as sl
import schedule_contract as sc
import trip_analysis as ta

__all__ = ["main"]
BASE = Path(__file__).resolve().parent
PLAN = BASE / "preregistration.json"
CATALOG = BASE / "scenarios/preregistered.json"
# Compare parsed objects so a CRLF checkout does not invalidate registration.
_FROZEN = {
    "plan": "46e27c084d2bb5044a02a575cbb995f57f41c364dfc38499b2d8ca4fff8cc89c",
    "catalog": "9614f6e5d355b654b0c133f97d4d2d46669e77fb69b61fe5d8e36a770dad1163",
}


def _read(path: Path) -> dict:
    data = json.loads(path.read_text(encoding="utf-8-sig"))
    _finite_tree(data)
    return data


def _require(ok: bool, message: str) -> None:
    if not ok:
        raise ValueError(message)


def _check_numbers(row: dict, *keys: str) -> None:
    for key in keys:
        value = row[key]
        _require(type(value) in (float, int) and math.isfinite(value) and value >= 0,
                 f"invalid nonnegative quantity: {key}")


def _finite_tree(value: object) -> None:
    if isinstance(value, float):
        _require(math.isfinite(value), "non-finite JSON number")
    elif isinstance(value, (dict, list)):
        for item in value.values() if isinstance(value, dict) else value:
            _finite_tree(item)


def _schedule(folder: Path, cfg: dict) -> float:
    # Never dereference a path supplied by an untrusted config.
    segments = sc.validate_schedule(_read(folder / "schedule.json"))
    pre, end, window = cfg["preheat_s"], cfg["max_s"], cfg["window_s"]
    speeds = [s["limit_kmh"] for s in segments]
    _require(speeds[0] == 108 and segments[0]["end_s"] == pre
             and segments[-1]["end_s"] == end, "wrong schedule period")
    if cfg["policy"]["type"] == "fixed":
        _require(speeds[1:] == [cfg["policy"]["speed_kmh"]], "wrong fixed schedule")
    else:
        source = cfg["source_policy_log"]
        _require(isinstance(source, str) and bool(source.strip()), "missing feedback source")
        for prev, seg in zip(speeds, segments[1:]):
            change = cp.action_for(seg["limit_kmh"]) - cp.action_for(prev)
            _require(seg["end_s"] - seg["start_s"] == window and abs(change) <= 1,
                     "invalid feedback step")
    return sum(abs(a - b) for a, b in zip(speeds, speeds[1:]))


def _check_ledger(run: dict) -> None:
    cfg = run["config"]
    width = round(cfg["window_s"] / sc.DT)
    last = round(cfg["max_s"] / sc.DT)
    windows = sorted(run["windows"], key=lambda row: row["start_s"])
    _require(len(windows) == last // width, "wrong window count")
    counts = [dict(entered=0, remaining=0, exits=0, ticks=0) for _ in windows]
    seen = set()
    for trip in run["trips"]:
        vehicle = trip["vehicle_id"]
        _require(isinstance(vehicle, str) and bool(vehicle) and vehicle not in seen,
                 "missing or duplicate vehicle ID")
        seen.add(vehicle)
        _require(type(trip["entry_tick"]) is int and 1 <= trip["entry_tick"] <= last
                 and type(trip["completed"]) is bool
                 and type(trip["exited_throughput_edge"]) is bool
                 and (type(trip["exit_tick"]) is int and trip["entry_tick"] < trip["exit_tick"] <= last
                      if trip["completed"]
                      else trip["exit_tick"] is None and trip["duration_s"] is None
                      and not trip["exited_throughput_edge"]), "invalid trip record")
        # Presence is [entry, exit), but reporting windows are (start, end].
        entry, departure = trip["entry_tick"], trip["exit_tick"] or last + 1
        first = (entry - 1) // width
        counts[first]["entered"] += 1
        if trip["completed"]:
            _check_numbers(trip, "duration_s")
            if trip["exited_throughput_edge"]:
                counts[(departure - 1) // width]["exits"] += 1
        for i in range(first, (departure - 2) // width + 1):
            end = (i + 1) * width
            counts[i]["ticks"] += min(end + 1, departure) - max(i * width + 1, entry)
            counts[i]["remaining"] += end < departure
    for i, (row, expected) in enumerate(zip(windows, counts)):
        _check_numbers(row, "vehicle_seconds", "pending_vehicle_seconds", "start_s", "end_s",
                       "edge4_travel_time_sum_s", "queue_mean_m", "queue_max_m", "queue_p95_m")
        for key in ("entered", "remaining", "exits"):
            _require(type(row[key]) is int and row[key] == expected[key],
                     f"window {i}: {key} differs from ledger")
        _require(abs(row["vehicle_seconds"] - expected["ticks"] * sc.DT) <= 1e-6,
                 f"window {i}: vehicle seconds differ from ledger")


def _metrics(run: dict) -> dict:
    _finite_tree(run)
    cfg, obs = run["config"], run["observer"]
    _require(all(obs[k] == cfg[k] for k in ("preheat_s", "max_s", "window_s", "throughput_edge"))
             and obs["dt_s"] == sc.DT
             and obs["control_ticks"] == round((cfg["max_s"] - cfg["preheat_s"]) / sc.DT),
             "observer timing mismatch")
    _check_numbers(obs, "vehicle_seconds_control", "pending_vehicle_seconds",
                   "queue_mean_m", "queue_max_m", "queue_p95_m")
    _check_ledger(run)
    summary = ta.summarize_run(run)
    _require(summary["valid"], str(summary["errors"]))
    cost = summary["vehicle_seconds"] + summary["entry_waiting_vehicle_seconds"]
    _require(math.isfinite(cost) and cost > 0 and summary["exits"] > 0
             and not summary["zero_exit"], "nonpositive cost or exits")
    return {"cost": cost, "exits": summary["exits"], "queue_mean_m": summary["queue_mean_m"],
            "limit_variation_kmh": _schedule(Path(run["root"]), cfg),
            "conserved": summary["valid"], "edge_exit_difference": summary["edge_exit_difference"]}


def _verdict(stats: dict, loss: float, plan: dict) -> tuple[str, str]:
    if loss > plan["max_exit_loss_pct"]:
        return "no_engineering_benefit", "exit loss above guard"
    if stats["low"] is None or stats["high"] is None:
        return "inconclusive", "no interval"
    if stats["low"] > plan["min_gain_pct"]:
        return "benefit", "lower bound above minimum gain"
    if stats["high"] <= plan["min_gain_pct"]:
        return "no_engineering_benefit", "upper bound at or below minimum gain"
    return "inconclusive", "interval straddles minimum gain"


def _assess(paths: list[Path], plan: dict, scenes: list[dict]) -> dict:
    fixed = {f"fixed-{v}": {"type": "fixed", "speed_kmh": v} for v in plan["fixed_kmh"]}
    reference = f"fixed-{plan['reference_kmh']}"
    fb = plan["feedback"]
    target = f"feedback-{fb['low_ms']}-{fb['high_ms']}"
    policies = {**fixed, target: fb}
    by_id = {s["id"]: s for s in scenes}
    rows = {sid: {} for sid in by_id}
    networks = {}
    builds = set()
    for path in paths:
        run = ta.load_run(path)
        cfg = run["config"]
        sid, arm = cfg["scenario_id"], cfg["policy_id"]
        _require(sid in by_id, f"unregistered scenario: {sid}")
        scene = by_id[sid]
        _require(cfg["scenario"] == scene and cfg["ls_seed"] == scene["interaction_seed"]
                 and cfg["demand_seed"] == scene["demand_seed"], f"{sid}: input mismatch")
        _require(type(cfg["schema_version"]) is int and cfg["schema_version"] == 1
                 and type(cfg["repeat"]) is int and cfg["repeat"] == 1
                 and all(cfg[k] == v for k, v in plan["timing"].items()), f"{sid}: bad timing/repeat")
        _require(arm in policies and cp.normalize_policy(cfg["policy"]) == policies[arm],
                 f"{sid}: policy mismatch")
        _require(arm not in rows[sid], f"{sid}: duplicate {arm}")
        net_hash = hashlib.sha256((path / f"sc{sid}.xml").read_bytes()).hexdigest()
        _require(networks.setdefault(sid, net_hash) == net_hash == cfg["net_sha256"],
                 f"{sid}: network fingerprint mismatch")
        builds.add(cfg["exe_sha256"])
        _require(len(builds) == 1 and bool(re.fullmatch("[a-f0-9]{64}", cfg["exe_sha256"])),
                 f"{sid}: build fingerprint mismatch")
        rows[sid][arm] = _metrics(run)

    validation = [s["id"] for s in scenes if s["split"] == "validation"]
    test = [s["id"] for s in scenes if s["split"] == "test"]
    for sid in validation:
        _require(rows[sid].keys() == fixed.keys(), f"{sid}: incomplete or extra validation arms")
    means = {a: statistics.fmean(rows[s][a]["cost"] for s in validation) for a in fixed}
    winner = min(fixed, key=lambda a: (means[a], a != reference))
    pairs = {}
    for sid in test:
        arms = rows[sid]
        _require(arms.keys() == {winner, reference, target}, f"{sid}: incomplete or extra test arms")
        changes = {}
        for name, base in (("primary", reference), ("secondary", winner)):
            cost = arms[base]["cost"]
            changes[name] = 100 * (cost - arms[target]["cost"]) / cost
        exits = arms[reference]["exits"]
        changes["exit_loss_pct"] = 100 * (exits - arms[target]["exits"]) / exits
        pairs[sid] = changes
    primary = ta.paired_stats([p["primary"] for p in pairs.values()])
    secondary = ta.paired_stats([p["secondary"] for p in pairs.values()])
    verdict, reason = _verdict(primary, max(p["exit_loss_pct"] for p in pairs.values()), plan)
    return dict(verdict=verdict, reason=reason, validation_winner=winner, validation_means=means,
                primary=primary, secondary=secondary, comparisons_pct=pairs, runs=rows,
                net_sha256=networks, exe_sha256=builds.pop(),
                trust_boundary="Executable hashes and feedback sources are declared, not independently verified.")


def main(argv: list[str] | None = None) -> int:
    """Print one JSON assessment. Invalid inputs return exit code 2."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", type=Path, nargs="+")
    args = parser.parse_args(argv)
    fingerprints = {}
    try:
        registration = {"plan": _read(PLAN), "catalog": _read(CATALOG)}
        for key, value in registration.items():
            fingerprints[key] = hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()
        _require(fingerprints == _FROZEN, "registration changed")
        scenes = sl.validate_catalog(registration["catalog"])["scenarios"]
        report = _assess(args.runs, registration["plan"], scenes)
        print(json.dumps(dict(report, registration_sha256=fingerprints), allow_nan=False))
        return 0
    except (OSError, ValueError, KeyError, TypeError, AttributeError, ArithmeticError, RecursionError) as exc:
        print(json.dumps(dict(verdict="invalid", reason=str(exc), registration_sha256=fingerprints)))
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
