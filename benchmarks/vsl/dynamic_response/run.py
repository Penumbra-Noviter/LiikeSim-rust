"""Preregistered highM dynamic VSL response cross-engine matrix (Java vs Rust).

Both engines receive the same canonical highM bytes and the same time-varying
``setRsuSpeedLimit`` sequence over a direct socket driver, with 1 s samples
over 600 s.  ``--check`` recomputes gates, CSV tables and the verdict from the
stored samples without rerunning simulations.
"""
from __future__ import annotations

import argparse
import csv
import hashlib
import json
import math
import os
import statistics
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
for entry in (ROOT, ROOT / "benchmarks/vsl", ROOT / "tools"):
    if str(entry) not in sys.path:
        sys.path.insert(0, str(entry))

import run_contract as rc
import schedule_contract as sc
import vsl_coverage as vc
from benchmarks.experiments.protocol import (
    connect,
    get_all_vehicles,
    get_edge_exit_lists,
    get_edge_ids,
    get_simulation_time,
    set_rsu_speed_limit,
    step,
)
from benchmarks.experiments.server import ensure_port_variant, start_server, start_with_retry

__all__ = [
    "arm_window_limit", "audit_run", "classify_verdict", "compute_effects",
    "input_fingerprints", "load_preregistration", "main", "observe",
    "plan_tasks", "summarize_windows", "window_metrics",
]

DEFAULT_EXE = ROOT / "target/release/liikesim-rs.exe"
DEFAULT_NET = ROOT / "networks/highM.xml"
DEFAULT_JAR = Path(os.environ.get("LIIKESIM_JAR") or r"D:\Desktop\ai-course\simapp-socket.jar")
DEFAULT_JAVA = Path(os.environ.get("LIIKESIM_JAVA") or r"D:\Desktop\ai-course\jre\bin\java.exe")
RSU_ID = "RSU_1"
TOL = 1e-5
WINDOW_SAMPLES = 120
RESULT_FIELDS = [
    "engine", "arm", "rep", "seed", "window", "window_start_s", "window_end_s",
    "limit_kmh", "zone_samples", "zone_mean_kmh", "zone_p90_kmh", "zone_max_kmh",
    "over_limit_ratio", "target_delay_s", "broadcast_delay_s",
    "target_all_match", "broadcast_all_match", "lanes_covered", "vehicle_types",
]
SUMMARY_FIELDS = [
    "engine", "arm", "window", "limit_kmh", "n", "zone_mean_kmh_mean",
    "zone_mean_kmh_min", "zone_mean_kmh_max", "zone_mean_kmh_sd",
    "over_limit_ratio_mean", "zone_samples_total", "target_delay_max_s",
    "broadcast_delay_max_s",
]
EFFECT_FIELDS = [
    "engine", "d60_kmh", "d90_kmh", "r60_kmh", "r90_kmh", "drop60", "drop90",
    "recovery60", "recovery90", "order", "all_pass",
]


def _hash(path: Path) -> str:
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def load_preregistration() -> dict:
    """Load and validate the frozen machine preregistration."""
    data = json.loads((HERE / "preregistration.json").read_text(encoding="utf-8"))
    for arm in data["arms"]:
        arm["segments"] = sc.validate_schedule(arm["segments"])
    return data


def _windows(prereg: dict) -> list[tuple[str, float, float]]:
    return [(str(w["id"]), float(w["start_s"]), float(w["end_s"]))
            for w in prereg["analysis_windows"]]


def arm_window_limit(arm: dict, start_s: float, end_s: float) -> float:
    """Return the unique scheduled limit covering an analysis window."""
    limits = set()
    for seg in arm["segments"]:
        if seg["end_s"] <= start_s + 1e-9 or seg["start_s"] >= end_s - 1e-9:
            continue
        if seg["start_s"] > start_s + 1e-9 or seg["end_s"] < end_s - 1e-9:
            raise ValueError(f"window ({start_s},{end_s}] crosses a schedule boundary")
        limits.add(float(seg["limit_kmh"]))
    if len(limits) != 1:
        raise ValueError(f"window ({start_s},{end_s}] has no unique limit: {sorted(limits)}")
    return limits.pop()


def input_fingerprints(net: Path, exe: Path, jar: Path, java: Path) -> dict:
    """Fingerprint frozen files and runtime binaries used by the matrix."""
    return {
        "files": {
            "PREREGISTRATION.md": _hash(HERE / "PREREGISTRATION.md"),
            "preregistration.json": _hash(HERE / "preregistration.json"),
            "run.py": _hash(Path(__file__)),
        },
        "net": {"path": str(net), "sha256": _hash(net)},
        "exe": {"path": str(exe), "sha256": _hash(exe)},
        "jar": {"path": str(jar), "sha256": _hash(jar)},
        "java": {"path": str(java), "sha256": _hash(java)},
    }


def plan_tasks(prereg: dict, rust_port_base: int, java_port: int) -> list[dict]:
    """Expand the preregistered 2 arms x (3 Java + 3 Rust) matrix."""
    tasks: list[dict] = []
    for arm in prereg["arms"]:
        for rep in prereg["runs"]["java"]["repeats"]:
            tasks.append({"id": f"java_{arm['id']}_{rep}", "engine": "java",
                          "arm": arm["id"], "rep": rep, "seed": "uncontrolled",
                          "port": java_port})
    seeds = prereg["runs"]["rust"]["seeds"]
    for i, arm in enumerate(prereg["arms"]):
        for j, seed in enumerate(seeds):
            rep = "default" if seed == "default" else str(seed)
            tasks.append({"id": f"rust_{arm['id']}_{rep}", "engine": "rust",
                          "arm": arm["id"], "rep": rep, "seed": seed,
                          "port": rust_port_base + i * len(seeds) + j})
    return tasks


def _segment_index(segments: list[dict], t: float) -> int:
    for i, seg in enumerate(segments):
        if seg["start_s"] < t <= seg["end_s"] + 1e-9:
            return i
    return len(segments) - 1


def observe(sim, net_path: Path, segments: list[dict], road2: float,
            engine: str, timing: dict) -> dict:
    """Drive one preregistered schedule and return samples plus gate flags."""
    tick = float(timing["tick_s"])
    total_ticks = int(timing["total_ticks"])
    errors: list[str] = []
    start_retry = start_with_retry(sim, net_path, tick,
                                   retry=(engine == "java"), retry_delay_s=1.5)
    step(sim)
    t_first = get_simulation_time(sim)
    if abs(t_first - tick) > TOL:
        errors.append(f"activation time {t_first} != {tick}")
    limit_calls = []
    first_limit = float(segments[0]["limit_kmh"])
    set_rsu_speed_limit(sim, RSU_ID, first_limit)
    limit_calls.append({"tick": 1, "t_s": tick, "limit_kmh": first_limit, "ok": True})
    switches = {round(seg["start_s"] / tick) + 1: float(seg["limit_kmh"])
                for seg in segments[1:]}
    stride = round(1.0 / tick)
    cursor = 0
    prev_t: float | None = None
    prev_zone_ids: set[str] = set()
    pending: set[str] = set()
    samples: list[dict] = []
    time_checks_ok = sentinel_ok = True
    for k in range(2, total_ticks + 1):
        if k in switches:
            limit = switches[k]
            set_rsu_speed_limit(sim, RSU_ID, limit)
            limit_calls.append({"tick": k - 1, "t_s": round((k - 1) * tick, 6),
                                "limit_kmh": limit, "ok": True})
        step(sim)
        if k % stride:
            continue
        t = get_simulation_time(sim)
        expected = round(k * tick, 6)
        if abs(t - expected) > TOL:
            errors.append(f"tick {k}: time {t} != {expected}")
            time_checks_ok = False
        if prev_t is not None and t <= prev_t:
            errors.append(f"tick {k}: time not increasing {t} <= {prev_t}")
            time_checks_ok = False
        prev_t = t
        if not get_edge_ids(sim):
            sentinel_ok = False
            errors.append(f"tick {k}: getEdgeIdList empty (scene reset)")
            break
        batch = sim.call_json("getRsuReceivedBsms", {
            "rsuId": RSU_ID, "afterSequence": cursor,
            "attributes": list(vc.RSU_ATTRIBUTES),
        })
        target = broadcast = broadcast_time = None
        if isinstance(batch, dict):
            try:
                cursor = int(batch.get("nextSequence", cursor))
            except (TypeError, ValueError):
                pass
            if batch.get("hasTargetSpeedLimit"):
                target = batch.get("targetSpeedLimitKmh")
            if batch.get("hasBroadcast"):
                broadcast = batch.get("lastBroadcastSpeedLimitKmh")
                broadcast_time = batch.get("lastBroadcastTimeSeconds")
        vehicles = get_all_vehicles(sim, vc.VEHICLE_ATTRIBUTES)
        seg_idx = _segment_index(segments, t)
        limit = float(segments[seg_idx]["limit_kmh"])
        stats = vc.sample_zone_stats(vehicles, road2, limit, prev_zone_ids, pending)
        prev_zone_ids = set(stats["zone_ids"])
        pending = set(stats["pending_exit_ids"])
        samples.append({
            "t_s": t, "segment": seg_idx, "speed_limit_kmh": limit,
            "target_kmh": float(target) if target is not None else None,
            "broadcast_kmh": float(broadcast) if broadcast is not None else None,
            "broadcast_time_s": float(broadcast_time) if broadcast_time is not None else None,
            **stats,
        })
    exit_summary = None
    try:
        buckets = get_edge_exit_lists(sim, (4,)).get(4, {})
        values = [float(x) for series in buckets.values() for x in series]
        exit_summary = {"edge": 4, "exit_count": len(values),
                        "travel_time_sum_s": sum(values)}
    except Exception as exc:
        errors.append(f"edge exit query: {exc!r}")
    return {
        "samples": samples, "errors": errors, "start_retry": start_retry,
        "limit_calls": limit_calls, "time_checks_ok": time_checks_ok,
        "sentinel_ok": sentinel_ok, "limit_set_ok": True,
        "exit_summary": exit_summary,
    }


def _run_one(out: Path, task: dict, prereg: dict, args: argparse.Namespace,
             net: Path, exe: Path, java_jar: dict) -> dict:
    folder = out / "runs" / task["id"]
    folder.mkdir(parents=True, exist_ok=False)
    arm = next(a for a in prereg["arms"] if a["id"] == task["arm"])
    timing = prereg["timing"]
    road2 = vc.road_lengths(net).get(2)
    if road2 is None:
        raise ValueError("road length for edge 2 missing")
    started = time.perf_counter()
    engine_sha = java_jar["sha256"] if task["engine"] == "java" else _hash(exe)
    record: dict = {
        "run_id": task["id"], "engine": task["engine"], "arm": task["arm"],
        "rep": task["rep"], "seed": task["seed"], "port": task["port"],
        "net_sha256": _hash(net), "schedule": arm["segments"],
        "engine_sha256": engine_sha,
        "engine_path": java_jar["path"] if task["engine"] == "java" else str(exe),
        "status": "failed", "errors": [],
    }
    if task["engine"] == "java":
        record["jar_sha256"] = java_jar["sha256"]
        record["source_jar_sha256"] = java_jar["source_sha256"]
        record["java_sha256"] = _hash(Path(args.java))
    else:
        record["exe_sha256"] = engine_sha
    server_cwd = folder / "server_cwd"
    server_cwd.mkdir()
    try:
        common = {"port": task["port"], "cwd": server_cwd,
                  "log_path": folder / "server.log", "net_path": net,
                  "time_step": timing["tick_s"]}
        if task["engine"] == "rust":
            server_kwargs = {"engine": "rust", "exe": exe,
                             "seed": task["seed"], **common}
        else:
            server_kwargs = {"engine": "java", "jar": Path(java_jar["path"]),
                             "java": Path(args.java), **common}
        with start_server(**server_kwargs):
            sim = connect(task["port"])
            try:
                observed = observe(sim, net, arm["segments"], road2,
                                   task["engine"], timing)
            finally:
                sim.close()
        samples = observed.pop("samples")
        record.update(observed)
        record["status"] = "valid" if (
            not record["errors"] and record["time_checks_ok"]
            and record["sentinel_ok"] and record["limit_set_ok"]
        ) else "failed"
        samples_path = folder / "samples.jsonl"
        samples_path.write_text(
            "".join(json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n"
                    for row in samples),
            encoding="utf-8",
        )
        record["samples_sha256"] = _hash(samples_path)
        record["sample_count"] = len(samples)
    except BaseException as exc:
        record["errors"] = list(record.get("errors", [])) + [
            f"{type(exc).__name__}: {exc}"
        ]
        record["status"] = "failed"
    finally:
        record["wall_seconds"] = round(time.perf_counter() - started, 3)
        record["completed_at"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
        (folder / "run.json").write_text(
            json.dumps(record, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    if record["status"] != "valid":
        raise RuntimeError(f"{task['id']} failed: {record['errors']}")
    return record


def _finite(value: object) -> bool:
    return (isinstance(value, (int, float)) and not isinstance(value, bool)
            and math.isfinite(float(value)))


def _eq(value: object, target: float) -> bool:
    return value is not None and abs(float(value) - float(target)) <= 1e-6


def window_metrics(samples: list[dict], start_s: float, end_s: float,
                   limit_kmh: float) -> dict:
    """Compute one analysis-window summary under the frozen observation rules."""
    rows = [r for r in samples
            if start_s + 1e-9 < float(r["t_s"]) <= end_s + 1e-9]
    errors = []
    if len(rows) != WINDOW_SAMPLES:
        errors.append(f"rows {len(rows)} != {WINDOW_SAMPLES}")
    zone_rows = [r for r in rows if int(r.get("zone_count", 0)) > 0]
    for r in zone_rows:
        if not (_finite(r.get("zone_mean_ms")) and _finite(r.get("zone_max_ms"))):
            errors.append(f"non-finite zone speed at t={r.get('t_s')}")
    zone_samples = sum(int(r.get("zone_count", 0)) for r in rows)
    means = [float(r["zone_mean_ms"]) for r in zone_rows if _finite(r.get("zone_mean_ms"))]
    over = [float(r["over_limit_ratio"]) for r in zone_rows
            if _finite(r.get("over_limit_ratio"))]
    p90 = [float(r["zone_p90_ms"]) for r in zone_rows if _finite(r.get("zone_p90_ms"))]
    maxima = [float(r["zone_max_ms"]) for r in zone_rows if _finite(r.get("zone_max_ms"))]
    target_hit = next((r for r in rows if _eq(r.get("target_kmh"), limit_kmh)), None)
    broadcast_hit = next((r for r in rows if _eq(r.get("broadcast_kmh"), limit_kmh)
                          and r.get("broadcast_time_s") is not None
                          and float(r["broadcast_time_s"]) >= start_s - 1e-6), None)
    lanes: set[str] = set()
    types: set[str] = set()
    for r in rows:
        lanes.update((r.get("lanes") or {}).keys())
        types.update((r.get("types") or {}).keys())
    return {
        "rows": len(rows),
        "zone_samples": zone_samples,
        "zone_mean_kmh": statistics.fmean(means) * 3.6 if means else None,
        "zone_p90_kmh": statistics.fmean(p90) * 3.6 if p90 else None,
        "zone_max_kmh": max(maxima) * 3.6 if maxima else None,
        "over_limit_ratio": statistics.fmean(over) if over else None,
        "target_delay_s": float(target_hit["t_s"]) - start_s if target_hit else None,
        "broadcast_delay_s": float(broadcast_hit["t_s"]) - start_s if broadcast_hit else None,
        "target_all_match": bool(rows) and all(
            _eq(r.get("target_kmh"), limit_kmh) for r in rows),
        "broadcast_all_match": bool(rows) and all(
            _eq(r.get("broadcast_kmh"), limit_kmh) for r in rows),
        "lanes_covered": ",".join(sorted(lanes)),
        "vehicle_types": ",".join(sorted(types)),
        "window_errors": errors,
    }


def audit_run(run_dir: Path, task: dict, prereg: dict, inputs: dict,
              windows: list[tuple[str, float, float]]) -> tuple[list[str], list[dict]]:
    """Validate one stored run against preregistered gates; return errors and rows."""
    errors: list[str] = []
    run_path = run_dir / "run.json"
    if not run_path.is_file():
        return [f"{task['id']}: missing run.json"], []
    run = json.loads(run_path.read_text(encoding="utf-8"))
    if (run.get("engine"), run.get("arm"), run.get("rep")) != (
            task["engine"], task["arm"], task["rep"]):
        errors.append(f"{task['id']}: run identity mismatch")
    if run.get("status") != "valid":
        errors.append(f"{task['id']}: status={run.get('status')} errors={run.get('errors')}")
    if run.get("errors"):
        errors.append(f"{task['id']}: run errors {run['errors']}")
    if run.get("net_sha256") != prereg["network"]["sha256_wrapper"]:
        errors.append(f"{task['id']}: network sha mismatch")
    expected_engine = inputs["exe"]["sha256"] if task["engine"] == "rust" else None
    if task["engine"] == "rust" and run.get("engine_sha256") != expected_engine:
        errors.append(f"{task['id']}: exe sha mismatch")
    if task["engine"] == "java" and run.get("source_jar_sha256") != inputs["jar"]["sha256"]:
        errors.append(f"{task['id']}: source jar sha mismatch")
    for flag in ("time_checks_ok", "sentinel_ok", "limit_set_ok"):
        if not run.get(flag):
            errors.append(f"{task['id']}: {flag} false")
    samples_path = run_dir / "samples.jsonl"
    if not samples_path.is_file():
        errors.append(f"{task['id']}: missing samples.jsonl")
        return errors, []
    if run.get("samples_sha256") != _hash(samples_path):
        errors.append(f"{task['id']}: samples hash mismatch")
    samples = [json.loads(line) for line in
               samples_path.read_text(encoding="utf-8").splitlines() if line.strip()]
    expected_n = int(prereg["timing"]["samples_per_run"])
    if len(samples) != expected_n:
        errors.append(f"{task['id']}: sample count {len(samples)} != {expected_n}")
    for index, row in enumerate(samples, 1):
        if abs(float(row["t_s"]) - float(index)) > TOL:
            errors.append(f"{task['id']}: sample {index} time {row['t_s']}")
            break
        if index > 1 and float(row["t_s"]) <= float(samples[index - 2]["t_s"]):
            errors.append(f"{task['id']}: sample time not increasing")
            break
    arm = next(a for a in prereg["arms"] if a["id"] == task["arm"])
    result_rows = []
    for wid, start_s, end_s in windows:
        limit = arm_window_limit(arm, start_s, end_s)
        metrics = window_metrics(samples, start_s, end_s, limit)
        for message in metrics.pop("window_errors"):
            errors.append(f"{task['id']} {wid}: {message}")
        if not metrics["target_all_match"]:
            errors.append(f"{task['id']} {wid}: target not always {limit}")
        if not metrics["broadcast_all_match"]:
            errors.append(f"{task['id']} {wid}: broadcast not always {limit}")
        for label, delay in (("target", metrics["target_delay_s"]),
                             ("broadcast", metrics["broadcast_delay_s"])):
            if delay is None or delay > 1.0 + TOL:
                errors.append(f"{task['id']} {wid}: {label} delay {delay}")
        if metrics["zone_samples"] <= 0 or metrics["zone_mean_kmh"] is None:
            errors.append(f"{task['id']} {wid}: no zone samples/mean")
        result_rows.append({
            "engine": task["engine"], "arm": task["arm"], "rep": task["rep"],
            "seed": task["seed"], "window": wid, "window_start_s": start_s,
            "window_end_s": end_s, "limit_kmh": limit, **metrics,
        })
    return errors, result_rows


def summarize_windows(result_rows: list[dict]) -> list[dict]:
    """Group per-run window rows by engine/arm/window (n=3 each)."""
    groups: dict[tuple[str, str, str], list[dict]] = {}
    for row in result_rows:
        groups.setdefault((row["engine"], row["arm"], row["window"]), []).append(row)
    summary = []
    for (engine, arm, wid), rows in sorted(groups.items()):
        values = [float(r["zone_mean_kmh"]) for r in rows
                  if r["zone_mean_kmh"] is not None]
        over = [float(r["over_limit_ratio"]) for r in rows
                if r["over_limit_ratio"] is not None]
        delays = [float(r["target_delay_s"]) for r in rows
                  if r["target_delay_s"] is not None]
        bdelays = [float(r["broadcast_delay_s"]) for r in rows
                   if r["broadcast_delay_s"] is not None]
        summary.append({
            "engine": engine, "arm": arm, "window": wid,
            "limit_kmh": rows[0]["limit_kmh"], "n": len(rows),
            "zone_mean_kmh_mean": statistics.fmean(values) if values else None,
            "zone_mean_kmh_min": min(values) if values else None,
            "zone_mean_kmh_max": max(values) if values else None,
            "zone_mean_kmh_sd": statistics.stdev(values) if len(values) >= 2 else None,
            "over_limit_ratio_mean": statistics.fmean(over) if over else None,
            "zone_samples_total": sum(int(r["zone_samples"]) for r in rows),
            "target_delay_max_s": max(delays) if delays else None,
            "broadcast_delay_max_s": max(bdelays) if bdelays else None,
        })
    return summary


def compute_effects(result_rows: list[dict]) -> list[dict]:
    """Compute preregistered D60/D90/R60/R90 and engine criteria per engine."""
    engines = sorted({row["engine"] for row in result_rows})
    grouped: dict[tuple[str, str, str], list[float]] = {}
    by_rep: dict[tuple[str, str, str, str], float] = {}
    for row in result_rows:
        if row["zone_mean_kmh"] is None:
            continue
        value = float(row["zone_mean_kmh"])
        grouped.setdefault((row["engine"], row["arm"], row["window"]), []).append(value)
        by_rep[(row["engine"], row["arm"], row["rep"], row["window"])] = value
    effects = []
    for engine in engines:
        def mean_of(arm: str, wid: str) -> float | None:
            values = grouped.get((engine, arm, wid), [])
            return statistics.fmean(values) if values else None

        reps = sorted({row["rep"] for row in result_rows if row["engine"] == engine})
        def rep_delta(wa: str, wb: str) -> float | None:
            diffs = []
            for rep in reps:
                if (engine, "dyn", rep, wa) in by_rep and (engine, "dyn", rep, wb) in by_rep:
                    diffs.append(by_rep[(engine, "dyn", rep, wa)]
                                 - by_rep[(engine, "dyn", rep, wb)])
            return statistics.fmean(diffs) if len(diffs) == len(reps) and diffs else None

        values = {
            "d60": _sub(mean_of("dyn", "w1"), mean_of("fixed108", "w1")),
            "d90": _sub(mean_of("dyn", "w3"), mean_of("fixed108", "w3")),
            "r60": rep_delta("w2", "w1"),
            "r90": rep_delta("w4", "w3"),
        }
        complete = all(v is not None for v in values.values())
        criteria = {
            "drop60": complete and values["d60"] < 0,
            "drop90": complete and values["d90"] < 0,
            "recovery60": complete and values["r60"] > 0,
            "recovery90": complete and values["r90"] > 0,
            "order": complete and values["d60"] < values["d90"] < 0,
        }
        effects.append({
            "engine": engine,
            "d60_kmh": values["d60"], "d90_kmh": values["d90"],
            "r60_kmh": values["r60"], "r90_kmh": values["r90"],
            **criteria, "all_pass": all(criteria.values()),
        })
    return effects


def _sub(a: float | None, b: float | None) -> float | None:
    return a - b if a is not None and b is not None else None


def classify_verdict(effects: list[dict], errors_by_run: dict[str, list[str]]) -> tuple[str, list[str], dict]:
    """Apply the preregistered invalid/conflict/supported/partial rules."""
    gates_ok = not errors_by_run and len(effects) == 2
    conflicts: list[str] = []
    if gates_ok:
        by_engine = {row["engine"]: row for row in effects}
        for label, key in (("D60", "d60_kmh"), ("D90", "d90_kmh"),
                           ("R60", "r60_kmh"), ("R90", "r90_kmh")):
            java = by_engine.get("java", {}).get(key)
            rust = by_engine.get("rust", {}).get(key)
            if java is None or rust is None:
                continue
            if (java < 0 < rust) or (rust < 0 < java):
                conflicts.append(label)
    if not gates_ok:
        verdict = "invalid"
    elif conflicts:
        verdict = "conflict"
    elif all(row["all_pass"] for row in effects):
        verdict = "supported"
    else:
        verdict = "partial"
    criteria = {row["engine"]: {k: row[k] for k in (
        "drop60", "drop90", "recovery60", "recovery90", "order", "all_pass")}
        for row in effects}
    return verdict, conflicts, criteria


def _csv_value(value: object) -> str:
    if value is None:
        return ""
    if isinstance(value, bool):
        return "True" if value else "False"
    return str(value)


def _write_csv(path: Path, fields: list[str], rows: list[dict]) -> None:
    with path.open("x", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=fields, extrasaction="ignore")
        writer.writeheader()
        for row in rows:
            writer.writerow({key: _csv_value(row.get(key)) for key in fields})


def _check_csv(path: Path, rows: list[dict]) -> None:
    with path.open(encoding="utf-8", newline="") as handle:
        stored = [{k: v for k, v in row.items()} for row in csv.DictReader(handle)]
    expected = [{k: _csv_value(row.get(k)) for k in stored[0].keys()} for row in rows] if stored else []
    if stored != expected:
        raise ValueError(f"CSV mismatch: {path}")


def _analyze(out: Path, prereg: dict, inputs: dict, tasks: list[dict],
             windows: list[tuple[str, float, float]]) -> tuple[list[dict], list[dict], list[dict], dict]:
    errors_by_run: dict[str, list[str]] = {}
    result_rows: list[dict] = []
    for task in tasks:
        errors, rows = audit_run(out / "runs" / task["id"], task, prereg, inputs, windows)
        if errors:
            errors_by_run[task["id"]] = errors
        result_rows.extend(rows)
    summary_rows = summarize_windows(result_rows)
    effect_rows = compute_effects(result_rows)
    verdict, conflicts, criteria = classify_verdict(effect_rows, errors_by_run)
    verdict_doc = {
        "schema_version": 1,
        "id": prereg["id"],
        "verdict": verdict,
        "gates_ok": not errors_by_run,
        "errors_by_run": errors_by_run,
        "conflict_effects": conflicts,
        "engine_criteria": criteria,
        "effects": effect_rows,
    }
    return result_rows, summary_rows, effect_rows, verdict_doc


def _write_analysis(out: Path, result_rows: list[dict], summary_rows: list[dict],
                    effect_rows: list[dict], verdict_doc: dict) -> None:
    _write_csv(out / "results.csv", RESULT_FIELDS, result_rows)
    _write_csv(out / "summary.csv", SUMMARY_FIELDS, summary_rows)
    _write_csv(out / "effects.csv", EFFECT_FIELDS, effect_rows)
    (out / "verdict.json").write_text(
        json.dumps(verdict_doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def _check_analysis(out: Path, result_rows: list[dict], summary_rows: list[dict],
                    effect_rows: list[dict], verdict_doc: dict) -> None:
    _check_csv(out / "results.csv", result_rows)
    _check_csv(out / "summary.csv", summary_rows)
    _check_csv(out / "effects.csv", effect_rows)
    stored = json.loads((out / "verdict.json").read_text(encoding="utf-8"))
    if stored != verdict_doc:
        raise ValueError("verdict.json mismatch")
    if verdict_doc["verdict"] == "invalid":
        raise ValueError(f"matrix invalid: {verdict_doc['errors_by_run']}")


def _run_matrix(out: Path, prereg: dict, inputs: dict, tasks: list[dict],
                args: argparse.Namespace) -> None:
    java_jar = ensure_port_variant(Path(args.jar), out / "_jars", args.java_port)
    java_jar["source_sha256"] = _hash(Path(args.jar))
    errors: list[str] = []
    lock = threading.Lock()

    def worker(task: dict) -> None:
        try:
            record = _run_one(out, task, prereg, args, Path(args.net),
                              Path(args.exe), java_jar)
            with lock:
                print("DONE", task["id"], record["wall_seconds"], flush=True)
        except BaseException as exc:
            with lock:
                errors.append(f"{task['id']}: {exc}")
                print("FAILED", task["id"], exc, flush=True)

    rust_tasks = [t for t in tasks if t["engine"] == "rust"]
    java_tasks = [t for t in tasks if t["engine"] == "java"]
    with ThreadPoolExecutor(max_workers=max(1, min(args.jobs, len(rust_tasks)))) as pool:
        list(pool.map(worker, rust_tasks))
    for task in java_tasks:
        worker(task)
    if errors:
        raise RuntimeError("; ".join(errors))


def _check_matrix(out: Path, prereg: dict, inputs: dict, tasks: list[dict],
                  windows: list[tuple[str, float, float]]) -> None:
    recorded = json.loads((out / "inputs.json").read_text(encoding="utf-8"))
    if recorded != inputs:
        raise ValueError("inputs.json fingerprint mismatch")
    result_rows, summary_rows, effect_rows, verdict_doc = _analyze(
        out, prereg, inputs, tasks, windows)
    _check_analysis(out, result_rows, summary_rows, effect_rows, verdict_doc)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--jobs", type=int, default=3)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--net", type=Path, default=DEFAULT_NET)
    parser.add_argument("--exe", type=Path, default=DEFAULT_EXE)
    parser.add_argument("--jar", type=Path, default=DEFAULT_JAR)
    parser.add_argument("--java", type=Path, default=DEFAULT_JAVA)
    parser.add_argument("--rust-port-base", type=int, default=7310)
    parser.add_argument("--java-port", type=int, default=7000)
    args = parser.parse_args(argv)
    for name in ("net", "exe", "jar", "java"):
        setattr(args, name, getattr(args, name).resolve(strict=True))
    out = args.out.resolve()
    prereg = load_preregistration()
    if _hash(args.net) != prereg["network"]["sha256_wrapper"]:
        raise ValueError("network wrapper sha256 does not match preregistration")
    inputs = input_fingerprints(args.net, args.exe, args.jar, args.java)
    tasks = plan_tasks(prereg, args.rust_port_base, args.java_port)
    if len(tasks) != int(prereg["runs"]["expected_total_runs"]):
        raise ValueError("task count does not match preregistration")
    windows = _windows(prereg)
    if args.check:
        _check_matrix(out, prereg, inputs, tasks, windows)
        print("CHECK OK", flush=True)
        return 0
    if out.exists():
        raise FileExistsError(f"output directory already exists: {out}")
    out.mkdir(parents=True)
    (out / "inputs.json").write_text(
        json.dumps(inputs, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    _run_matrix(out, prereg, inputs, tasks, args)
    result_rows, summary_rows, effect_rows, verdict_doc = _analyze(
        out, prereg, inputs, tasks, windows)
    _write_analysis(out, result_rows, summary_rows, effect_rows, verdict_doc)
    print(json.dumps({"verdict": verdict_doc["verdict"],
                      "criteria": verdict_doc["engine_criteria"]},
                     ensure_ascii=False), flush=True)
    return 0 if verdict_doc["verdict"] != "invalid" else 1


if __name__ == "__main__":
    raise SystemExit(main())
