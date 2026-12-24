"""Per-window comparison of Java-original and Rust fixed-speed tasks.

Reads task directories produced by ``cross_engine.py`` (``task.json`` + client
outputs), re-validates each task, and writes:

- ``cross_windows.csv``: one row per task-window (limit, target, broadcast,
  exits, edge-4 travel time, reward decomposition, region speeds);
- ``cross_pairs.csv``: Java / Rust windows aligned by ordinal and window index
  (seeds are NOT paired for Java; Java never claims a controllable seed);
- ``cross_summary.csv`` / ``compare.json``: engine-internal deltas vs 108,
  repeat spread, missing data, and the explicit comparable/non-comparable list.
"""
from __future__ import annotations

import argparse
import csv
import json
import statistics
import sys
from pathlib import Path

import run_contract as rc
import task_record as tr

__all__ = ["scan_tasks", "load_windows", "aligned_pairs", "summarize", "write_outputs", "main"]

COMPARABLE_FIELDS = [
    "window_start", "window_end", "action", "speed_limit_kmh",
    "target_kmh", "broadcast_kmh", "broadcast_time_s",
    "exit_count", "exit_travel_time_sum_s", "reward", "traffic_reward",
    "congestion_penalty", "stop_penalty", "stop_event_count",
    "vsl_speed_ms", "merge_speed_ms", "ramp_speed_ms",
    "vsl_vehicle_samples", "merge_vehicle_samples", "ramp_vehicle_samples",
    "received_bsm_count", "valid_bsm_count", "stale_bsm_count",
    "expired_vehicle_count", "unmatched_vehicle_samples",
]
NON_COMPARABLE_FIELDS = {
    "wall_seconds": "主机墙钟/性能字段，受共享主机并发影响，不是交通指标",
    "window_wall_seconds": "同上（每窗服务端/训练客户端耗时）",
    "simulation_step_wall_seconds": "同上（每步耗时）",
    "seed": "Java 仿真随机源不可控；Rust 为 LS_SEED。仅按序号对齐，不冒充同种子配对",
    "sim_seed_controlled": "Java=false（不可控声明），Rust=true（仅车辆交互）",
    "episode_status_meta": "训练客户端状态/绘图/墙钟元数据，与交通结果无关",
    "per_vehicle_trajectories": "两侧随机源不同，车辆身份不可对齐；本工具不比较",
}


def _f(value: object, default: float = 0.0) -> float:
    try:
        out = float(value)
    except (TypeError, ValueError):
        return default
    return out if out == out and abs(out) != float("inf") else default


def scan_tasks(root: Path) -> list[dict]:
    """Return validated, formal, done task records under ``root`` (one level)."""
    found = []
    for folder in sorted(Path(root).iterdir()):
        task_path = folder / "task.json"
        if not folder.is_dir() or not task_path.is_file():
            continue
        record = tr.read_task(task_path)
        if record["status"] != "done" or not record["validation"]["ok"]:
            continue
        if record.get("profile") != "formal":
            continue
        if record["config"].get("scenario_id") is not None:
            raise ValueError("cross-engine comparison does not accept scenario tasks")
        if record["config"].get("demand_seed", "default") != "default":
            raise ValueError("cross-engine comparison requires default demand_seed")
        found.append({"folder": folder, "record": record})
    return found


def _window_row(task: dict, w: dict, index: int) -> dict:
    rec = task["record"]
    obs = w.get("observation") or {}
    rsu = w.get("rsu_status") or obs.get("rsuStatus") or {}
    return {
        "engine": rec["engine"],
        "task_id": rec["task_id"],
        "demand_pct": rec["config"]["demand_pct"],
        "speed_kmh": rec["config"]["speed_kmh"],
        "seed": rec["config"]["sim_seed"],
        "repeat": rec["config"].get("repeat", 1),
        "window_index": index,
        "window_start": _f(w.get("window_start")),
        "window_end": _f(w.get("window_end")),
        "action": w.get("action"),
        "speed_limit_kmh": _f(w.get("speed_limit_kmh")),
        "target_kmh": _f(obs.get("lastTargetSpeedLimitKmh")),
        "broadcast_kmh": _f(rsu.get("lastBroadcastSpeedLimitKmh")),
        "broadcast_time_s": _f(rsu.get("lastBroadcastTimeSeconds")),
        "exit_count": int(w.get("downstream_exit_count") or 0),
        "exit_travel_time_sum_s": _f(w.get("downstream_exit_travel_time_sum_s")),
        "reward": _f(w.get("reward")),
        "traffic_reward": _f(w.get("traffic_reward")),
        "congestion_penalty": _f(w.get("congestion_penalty")),
        "stop_penalty": _f(w.get("stop_penalty")),
        "stop_event_count": int(w.get("stop_event_count") or 0),
        "vsl_speed_ms": _f(w.get("vsl_speed_ms")),
        "merge_speed_ms": _f(w.get("merge_speed_ms")),
        "ramp_speed_ms": _f(w.get("ramp_speed_ms")),
        "vsl_vehicle_samples": _f(w.get("vsl_vehicle_samples")),
        "merge_vehicle_samples": _f(w.get("merge_vehicle_samples")),
        "ramp_vehicle_samples": _f(w.get("ramp_vehicle_samples")),
        "received_bsm_count": int(obs.get("receivedBsmCount") or 0),
        "valid_bsm_count": int(obs.get("validBsmCount") or 0),
        "stale_bsm_count": int(obs.get("staleBsmCount") or 0),
        "expired_vehicle_count": int(obs.get("expiredVehicleCount") or 0),
        "unmatched_vehicle_samples": int(obs.get("unmatchedVehicleSamples") or 0),
    }


def load_windows(task: dict) -> list[dict]:
    """Validate the task again and return its 114 per-window rows."""
    folder = task["folder"]
    rec = task["record"]
    speed = rec["config"]["speed_kmh"]
    rc.validate_run_folder(folder, speed, rec["config"].get("client_seed", 42))
    log, = folder.rglob("windows.jsonl")
    records = [json.loads(line) for line in log.read_text(encoding="utf-8-sig").splitlines()]
    if len(records) != 115 or records[0].get("event") != "reset":
        raise ValueError(f"window count: {folder.name}")
    rows = [_window_row(task, w, i) for i, w in enumerate(records[1:])]
    for i, row in enumerate(rows):
        if row["window_start"] != 180 + 30 * i or row["window_end"] != 210 + 30 * i:
            raise ValueError(f"window times out of order: {folder.name} #{i}")
        if row["speed_limit_kmh"] != speed or row["target_kmh"] != speed:
            raise ValueError(f"limit not applied: {folder.name} #{i}")
        if not row["broadcast_kmh"]:
            raise ValueError(f"no broadcast: {folder.name} #{i}")
    return rows


def aligned_pairs(java_rows: list[dict], rust_rows: list[dict]) -> list[dict]:
    """Align two validated task window lists by window index (not by seed)."""
    if len(java_rows) != len(rust_rows) or len(java_rows) != 114:
        raise ValueError("window count mismatch")
    out = []
    for index, (j, r) in enumerate(zip(java_rows, rust_rows, strict=True)):
        if (j["window_start"], j["window_end"]) != (r["window_start"], r["window_end"]):
            raise ValueError(f"window alignment mismatch #{index}")
        out.append({
            "demand_pct": j["demand_pct"],
            "speed_kmh": j["speed_kmh"],
            "window_index": index,
            "window_start": j["window_start"],
            "window_end": j["window_end"],
            "java_task_id": j["task_id"],
            "rust_task_id": r["task_id"],
            "java_limit_kmh": j["speed_limit_kmh"],
            "rust_limit_kmh": r["speed_limit_kmh"],
            "java_target_kmh": j["target_kmh"],
            "rust_target_kmh": r["target_kmh"],
            "java_broadcast_kmh": j["broadcast_kmh"],
            "rust_broadcast_kmh": r["broadcast_kmh"],
            "java_exits": j["exit_count"],
            "rust_exits": r["exit_count"],
            "exits_delta_rust_minus_java": r["exit_count"] - j["exit_count"],
            "java_exit_travel_time_sum_s": j["exit_travel_time_sum_s"],
            "rust_exit_travel_time_sum_s": r["exit_travel_time_sum_s"],
            "java_reward": j["reward"],
            "rust_reward": r["reward"],
            "reward_delta_rust_minus_java": r["reward"] - j["reward"],
            "java_traffic_reward": j["traffic_reward"],
            "rust_traffic_reward": r["traffic_reward"],
            "java_congestion_penalty": j["congestion_penalty"],
            "rust_congestion_penalty": r["congestion_penalty"],
            "java_stop_penalty": j["stop_penalty"],
            "rust_stop_penalty": r["stop_penalty"],
            "java_stops": j["stop_event_count"],
            "rust_stops": r["stop_event_count"],
            "java_vsl_speed_ms": j["vsl_speed_ms"],
            "rust_vsl_speed_ms": r["vsl_speed_ms"],
            "java_merge_speed_ms": j["merge_speed_ms"],
            "rust_merge_speed_ms": r["merge_speed_ms"],
        })
    return out


def summarize(windows: list[dict]) -> tuple[list[dict], dict]:
    """Summarize per engine/demand/speed and relative to engine-internal 108."""
    groups: dict[tuple[str, int, int], list[dict]] = {}
    for row in windows:
        groups.setdefault((row["engine"], row["demand_pct"], row["speed_kmh"]), []).append(row)
    summary = []
    for (engine, demand, speed), rows in sorted(groups.items()):
        per_task: dict[str, dict] = {}
        for row in rows:
            entry = per_task.setdefault(row["task_id"], {
                "exits": 0.0, "reward": [], "stops": 0.0,
                "edge4_sum": 0.0, "edge4_exits": 0.0,
                "vsl_speed": [], "merge_speed": [],
            })
            entry["exits"] += row["exit_count"]
            entry["reward"].append(row["reward"])
            entry["stops"] += row["stop_event_count"]
            entry["edge4_sum"] += row["exit_travel_time_sum_s"]
            entry["edge4_exits"] += row["exit_count"]
            entry["vsl_speed"].append(row["vsl_speed_ms"])
            entry["merge_speed"].append(row["merge_speed_ms"])
        tasks = list(per_task.values())
        exits_vals = [t["exits"] for t in tasks]
        rewards = [statistics.fmean(t["reward"]) for t in tasks]
        stops = [t["stops"] for t in tasks]
        edge4 = [t["edge4_sum"] / t["edge4_exits"] for t in tasks if t["edge4_exits"] > 0]
        vsl = [statistics.fmean(t["vsl_speed"]) for t in tasks]
        merge = [statistics.fmean(t["merge_speed"]) for t in tasks]

        def mean(values: list[float]) -> float | None:
            return statistics.fmean(values) if values else None

        summary.append({
            "engine": engine, "demand_pct": demand, "speed_kmh": speed,
            "n": len(tasks),
            "exits_mean": mean(exits_vals), "exits_min": min(exits_vals),
            "exits_max": max(exits_vals),
            "reward_mean": mean(rewards), "reward_min": min(rewards), "reward_max": max(rewards),
            "stops_mean": mean(stops), "stops_min": min(stops), "stops_max": max(stops),
            "edge4_s_mean": mean(edge4),
            "vsl_speed_mean": mean(vsl), "merge_speed_mean": mean(merge),
        })
    baseline = {(s["engine"], s["demand_pct"]): s for s in summary if s["speed_kmh"] == 108}
    for row in summary:
        base = baseline.get((row["engine"], row["demand_pct"]))
        row["baseline_108_present"] = base is not None
        row["exits_delta_vs_108"] = (
            row["exits_mean"] - base["exits_mean"] if base else None
        )
        row["reward_delta_vs_108"] = (
            row["reward_mean"] - base["reward_mean"] if base else None
        )
        row["exits_repeat_spread"] = row["exits_max"] - row["exits_min"]
    meta = {
        "schema_version": 1,
        "comparable_fields": COMPARABLE_FIELDS,
        "non_comparable_fields": NON_COMPARABLE_FIELDS,
        "alignment": "pair rows by ordinal and window index only; Java simulation seed is uncontrolled",
        "notes": [
            "exit_count / exit_travel_time_sum_s are edge-4 control-window values from the same client command",
            "reward is the client-computed reward from traffic truth and stop events (same definition on both engines)",
            "wall/time fields and seed pairing are not comparable",
        ],
    }
    return summary, meta


def write_outputs(windows: list[dict], out_dir: Path) -> dict:
    out_dir.mkdir(parents=True, exist_ok=True)
    grouped: dict[tuple[int, int], dict[str, list[dict]]] = {}
    for row in windows:
        key = (row["demand_pct"], row["speed_kmh"])
        grouped.setdefault(key, {}).setdefault(row["task_id"], []).append(row)
    pairs: list[dict] = []
    for key in sorted(grouped):
        tasks = grouped[key]
        java_ids = sorted(tid for tid, rows in tasks.items() if rows[0]["engine"] == "java")
        rust_ids = sorted(tid for tid, rows in tasks.items() if rows[0]["engine"] == "rust")
        for index in range(min(len(java_ids), len(rust_ids))):
            jrows = sorted(tasks[java_ids[index]], key=lambda r: r["window_index"])
            rrows = sorted(tasks[rust_ids[index]], key=lambda r: r["window_index"])
            pairs.extend(aligned_pairs(jrows, rrows))
    summary, meta = summarize(windows)
    _csv(out_dir / "cross_windows.csv", windows)
    _csv(out_dir / "cross_pairs.csv", pairs)
    _csv(out_dir / "cross_summary.csv", summary)
    compare = dict(meta, windows=len(windows), pairs=len(pairs), summary=summary)
    (out_dir / "compare.json").write_text(
        json.dumps(compare, ensure_ascii=False, indent=2, allow_nan=False), encoding="utf8")
    return compare


def _csv(path: Path, rows: list[dict]) -> None:
    if not rows:
        path.write_text("", encoding="utf-8-sig")
        return
    fields: list[str] = []
    for row in rows:
        for key in row:
            if key not in fields:
                fields.append(key)
    with path.open("x", newline="", encoding="utf-8-sig") as handle:
        writer = csv.DictWriter(handle, fieldnames=fields, restval="")
        writer.writeheader()
        writer.writerows(rows)


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("roots", nargs="+", type=Path, help="directories containing task subdirectories")
    p.add_argument("--out", type=Path, default=None, help="output directory (default <root>/comparison)")
    args = p.parse_args(argv)
    roots = [root.resolve() for root in args.roots]
    tasks = [task for root in roots for task in scan_tasks(root)]
    windows: list[dict] = []
    invalid: list[dict] = []
    for task in tasks:
        try:
            windows.extend(load_windows(task))
        except Exception as exc:
            invalid.append({"task_id": task["record"]["task_id"], "error": str(exc)})
    for item in invalid:
        print("INVALID", item["task_id"], item["error"], file=sys.stderr)
    if args.out:
        out_dir = args.out.resolve()
    elif len(roots) == 1:
        out_dir = roots[0] / "comparison"
    else:
        p.error("--out is required when scanning multiple roots")
    if (out_dir / "compare.json").exists():
        raise FileExistsError(f"comparison output exists: {out_dir}")
    compare = write_outputs(windows, out_dir)
    print(f"{len(tasks)} tasks, {len(windows)} windows, {compare['pairs']} paired windows; "
          f"{len(invalid)} invalid", flush=True)
    return 1 if invalid else 0


if __name__ == "__main__":
    raise SystemExit(main())
