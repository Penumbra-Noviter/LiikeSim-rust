"""Per-vehicle VSL diagnostics (T-977) built on ``examples/vsl_trace.rs``.

The analyzer distinguishes observed layers (RSU target, RSU broadcast, kernel
apply latch, speed and exit recovery) from unobservable ones (no per-OBU
downlink receipt event exists in the protocol).  Coverage is reported against
the vehicle-sample denominator, and per-vehicle state is stratified by lane,
vehicle type and following state.  Auxiliary over-limit ratios are reported
only as speed context, never as a receive/apply rate.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import statistics
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(ROOT / "benchmarks/vsl"))
from _proof_harness import clean_env  # noqa: E402

import vsl_coverage as vc  # noqa: E402

__all__ = [
    "DEFAULT_EXE",
    "DEFAULT_SCHEDULE",
    "MULTI_SWITCH_SCHEDULE",
    "validate_schedule",
    "read_trace",
    "summarize_trace",
    "coverage_like_summary",
    "compare_with_coverage",
    "run_trace",
    "main",
]
DEFAULT_EXE = ROOT / "target/release/examples/vsl_trace.exe"
DEFAULT_SCHEDULE = [
    {"start_s": 0.0, "end_s": 120.0, "limit_kmh": 108.0},
    {"start_s": 120.0, "end_s": 240.0, "limit_kmh": 60.0},
    {"start_s": 240.0, "end_s": 360.0, "limit_kmh": 108.0},
]
MULTI_SWITCH_SCHEDULE = [
    {"start_s": 0.0, "end_s": 120.0, "limit_kmh": 108.0},
    {"start_s": 120.0, "end_s": 240.0, "limit_kmh": 60.0},
    {"start_s": 240.0, "end_s": 360.0, "limit_kmh": 108.0},
    {"start_s": 360.0, "end_s": 480.0, "limit_kmh": 90.0},
    {"start_s": 480.0, "end_s": 600.0, "limit_kmh": 108.0},
]


def _number(value: object, name: str) -> float:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValueError(f"{name} must be a number")
    result = float(value)
    if not math.isfinite(result):
        raise ValueError(f"{name} must be finite")
    return result


def validate_schedule(raw: object) -> list[dict]:
    """Validate a contiguous 0.1s-grid schedule of RSU limit segments."""
    items = raw.get("segments") if isinstance(raw, dict) else raw
    if isinstance(raw, dict) and set(raw) - {"segments", "schema_version", "sample_dt"}:
        raise ValueError("schedule object has unknown keys")
    if not isinstance(items, list) or not items:
        raise ValueError("schedule must be a non-empty list of segments")
    result = []
    expected = 0.0
    for index, item in enumerate(items):
        if not isinstance(item, dict) or set(item) != {"start_s", "end_s", "limit_kmh"}:
            raise ValueError(f"segment {index} must have exactly start_s, end_s, limit_kmh")
        start = _number(item["start_s"], f"segment {index} start_s")
        end = _number(item["end_s"], f"segment {index} end_s")
        limit = _number(item["limit_kmh"], f"segment {index} limit_kmh")
        if end <= start or limit < 0:
            raise ValueError(f"segment {index} must have end > start and limit >= 0")
        for name, value in (("start_s", start), ("end_s", end)):
            ticks = round(value / 0.1)
            if abs(ticks * 0.1 - value) > 1e-9:
                raise ValueError(f"segment {index} {name} must be a multiple of 0.1s")
        if abs(start - expected) > 1e-9:
            raise ValueError(f"segments must be contiguous from 0 (expected {expected}, got {start})")
        result.append({"start_s": start, "end_s": end, "limit_kmh": limit})
        expected = end
    return result


def read_trace(path: str | Path) -> tuple[dict, list[dict]]:
    """Read and validate a ``vsl_trace`` JSONL file."""
    lines = Path(path).read_text(encoding="utf-8").splitlines()
    if not lines:
        raise ValueError("trace is empty")
    meta = json.loads(lines[0])
    if meta.get("type") != "meta" or meta.get("schema_version") != 1:
        raise ValueError("trace meta missing or unsupported")
    segments = validate_schedule(meta.get("segments"))
    sample_dt = _number(meta.get("sample_dt_s"), "meta.sample_dt_s")
    dt = _number(meta.get("dt_s"), "meta.dt_s")
    if dt <= 0 or sample_dt < dt or abs(sample_dt / dt - round(sample_dt / dt)) > 1e-9:
        raise ValueError("meta sample_dt_s must be a multiple of dt_s")
    samples = []
    last_t = 0.0
    for line_no, line in enumerate(lines[1:], 2):
        if not line.strip():
            continue
        row = json.loads(line)
        if row.get("type") != "sample":
            raise ValueError(f"line {line_no}: expected sample")
        t = _number(row.get("t_s"), f"line {line_no} t_s")
        if t <= last_t:
            raise ValueError(f"line {line_no}: sample times must increase")
        last_t = t
        samples.append(row)
    if not samples:
        raise ValueError("trace has no samples")
    if abs(segments[-1]["end_s"] / sample_dt - round(segments[-1]["end_s"] / sample_dt)) > 1e-9:
        raise ValueError("sample_dt must divide schedule end")
    expected_t = sample_dt
    for sample in samples:
        if abs(float(sample["t_s"]) - expected_t) > 1e-6:
            raise ValueError(f"missing/non-grid sample at {sample['t_s']} (expected {expected_t})")
        expected_t += sample_dt
    if abs(samples[-1]["t_s"] - segments[-1]["end_s"]) > 1e-6:
        raise ValueError("trace does not reach schedule end")
    meta["segments"] = segments
    return meta, samples


def _segment_of(t: float, segments: list[dict]) -> int | None:
    for index, segment in enumerate(segments):
        if segment["start_s"] < t <= segment["end_s"] + 1e-9:
            return index
    return None


def _stats(values: list[float]) -> dict:
    if not values:
        return {"n": 0, "mean": None}
    return {"n": len(values), "mean": statistics.fmean(values), "min": min(values),
            "max": max(values), "p90": sorted(values)[math.ceil(0.9 * len(values)) - 1]}


def _strata(edge: int, lane: int, type_id: object, following: bool) -> tuple:
    return (("lane_strata", f"{edge}:{lane}"), ("type_strata", str(type_id)),
            ("following_strata", "following" if following else "free"))


def _bump(cell: dict, keys: tuple, field: str) -> None:
    for key, bucket in keys:
        cell[key].setdefault(bucket, {"zone_samples": 0, "latched_zone_samples": 0,
                                      "apply_events": 0, "clear_events": 0})[field] += 1


def _timeline_events(meta: dict, samples: list[dict]) -> tuple[list[dict], list[dict], dict]:
    segments = meta["segments"]
    sample_dt = float(meta["sample_dt_s"])
    by_id: dict[str, list[dict]] = {}
    for sample in samples:
        t = float(sample["t_s"])
        for vehicle in sample.get("vehicles", []):
            record = dict(vehicle)
            record["t_s"] = t
            record["segment"] = _segment_of(t, segments)
            by_id.setdefault(str(vehicle["id"]), []).append(record)
    applies: list[dict] = []
    clears: list[dict] = []
    missing = {"disappeared_while_latched": [], "latched_at_end": [],
               "never_latched_in_zone": []}
    trace_end_t = max(float(s["t_s"]) for s in samples)
    for vehicle_id, rows in by_id.items():
        prev_latched = False
        zone_entry_t: float | None = None
        ever_latched = False
        for index, row in enumerate(rows):
            t = float(row["t_s"])
            in_zone = bool(row["in_zone"])
            latched = bool(row["latched"])
            if in_zone:
                if zone_entry_t is None:
                    zone_entry_t = t
            else:
                zone_entry_t = None
            if latched and not prev_latched:
                ever_latched = True
                applies.append({
                    "vehicle_id": vehicle_id, "t_s": t, "segment": row["segment"],
                    "edge": row["edge"], "lane": row["lane"], "type_id": row["type_id"],
                    "following": row.get("leader_gap_m") is not None,
                    "leader_gap_m": row.get("leader_gap_m"), "speed_ms": row.get("speed_ms"),
                    "type_cap_ms": row.get("type_cap_ms"), "in_zone": in_zone,
                    "delay_from_zone_entry_s": (
                        round(t - zone_entry_t, 6) if zone_entry_t is not None else None),
                })
            if prev_latched and not latched:
                future = [r for r in rows[index + 1:] if float(r["t_s"]) >= t + 1.0 - 1e-9]
                after = future[0] if future else None
                clears.append({
                    "vehicle_id": vehicle_id, "t_s": t, "segment": row["segment"],
                    "edge": row["edge"], "lane": row["lane"], "type_id": row["type_id"],
                    "following": row.get("leader_gap_m") is not None,
                    "speed_ms": row.get("speed_ms"), "type_cap_ms": row.get("type_cap_ms"),
                    "in_zone_after": bool(row["in_zone"]),
                    "speed_after_1s": after.get("speed_ms") if after else None,
                    "type_cap_after_1s": after.get("type_cap_ms") if after else None,
                })
            prev_latched = latched
            if index + 1 < len(rows) and float(rows[index + 1]["t_s"]) - t > sample_dt * 1.5:
                if latched:
                    missing["disappeared_while_latched"].append(vehicle_id)
                prev_latched = bool(rows[index + 1]["latched"])
                zone_entry_t = None
            if index + 1 == len(rows):
                if latched:
                    (missing["disappeared_while_latched"] if t < trace_end_t - 1e-9
                     else missing["latched_at_end"]).append(vehicle_id)
                if not ever_latched and any(bool(r["in_zone"]) for r in rows):
                    missing["never_latched_in_zone"].append(vehicle_id)
    for event in applies:
        later = [r for r in by_id[event["vehicle_id"]]
                 if float(r["t_s"]) >= float(event["t_s"]) + 1.0 - 1e-9]
        after = later[0] if later else None
        event["speed_after_1s"] = after.get("speed_ms") if after else None
        if after is not None and event["speed_ms"] is not None and after.get("speed_ms") is not None:
            event["speed_change_1s"] = float(after["speed_ms"]) - float(event["speed_ms"])
        else:
            event["speed_change_1s"] = None
    for event in clears:
        event["speed_change_1s"] = (
            float(event["speed_after_1s"]) - float(event["speed_ms"])
            if event["speed_ms"] is not None and event["speed_after_1s"] is not None else None)
    return applies, clears, missing


def summarize_trace(meta: dict, samples: list[dict]) -> dict:
    """Summarize observed layers, coverage, strata, responses and missing data."""
    segments = meta["segments"]
    sample_dt = float(meta["sample_dt_s"])
    applies, clears, missing = _timeline_events(meta, samples)
    segment_cells: list[dict] = []
    for index, segment in enumerate(segments):
        limit = float(segment["limit_kmh"])
        rows = [s for s in samples if _segment_of(float(s["t_s"]), segments) == index]
        command_first = next(
            (float(s["t_s"]) for s in rows
             if abs(float(s.get("command_kmh", -1)) - limit) <= 1e-9), None
        )
        target_first = next(
            (float(s["t_s"]) for s in rows
             if (s.get("rsu") or {}).get("has_target")
             and abs(float((s.get("rsu") or {}).get("target_kmh", -1)) - limit) <= 1e-9), None
        )
        broadcasts = [
            s for s in rows
            if (s.get("rsu") or {}).get("has_broadcast")
            and abs(float((s.get("rsu") or {}).get("last_broadcast_kmh", -1)) - limit) <= 1e-9
            and command_first is not None
            and float((s.get("rsu") or {}).get("last_broadcast_time", -1))
            >= command_first - sample_dt - 1e-9
        ]
        broadcast_hit = broadcasts[0] if broadcasts else None
        broadcast_time = (
            float((broadcast_hit.get("rsu") or {}).get("last_broadcast_time"))
            if broadcast_hit else None
        )
        target_delay = (round(target_first - command_first, 6)
                        if target_first is not None and command_first is not None else None)
        broadcast_delay = (round(broadcast_time - command_first, 6)
                           if broadcast_time is not None and command_first is not None else None)
        broadcast_from_start = (round(broadcast_time - segment["start_s"], 6)
                                if broadcast_time is not None else None)
        segment_cells.append({
            "index": index, "start_s": segment["start_s"], "end_s": segment["end_s"],
            "limit_kmh": limit, "samples": len(rows),
            "command_first_s": command_first, "target_first_s": target_first,
            "target_delay_from_command_s": target_delay,
            "broadcast_first_observed_s": float(broadcast_hit["t_s"]) if broadcast_hit else None,
            "broadcast_time_s": broadcast_time,
            "broadcast_delay_from_command_s": broadcast_delay,
            "broadcast_delay_from_segment_start_s": broadcast_from_start,
            "zone_vehicle_samples": 0, "latched_zone_samples": 0,
            "road_phase_zone_samples": 0, "connector_phase_zone_samples": 0,
            "zone_speed_sum": 0.0, "latched_zone_speed_sum": 0.0,
            "latched_zone_over_limit": 0,
            "lane_strata": {}, "type_strata": {}, "following_strata": {},
        })
    for sample in samples:
        t = float(sample["t_s"])
        segment_index = _segment_of(t, segments)
        if segment_index is None:
            continue
        limit_ms = float(segments[segment_index]["limit_kmh"]) / 3.6
        cell = segment_cells[segment_index]
        for vehicle in sample.get("vehicles", []):
            if bool(vehicle["in_zone"]):
                cell["zone_vehicle_samples"] += 1
                if vehicle.get("speed_ms") is not None:
                    cell["zone_speed_sum"] += float(vehicle["speed_ms"])
                if bool(vehicle["latched"]):
                    cell["latched_zone_samples"] += 1
                    if vehicle.get("speed_ms") is not None:
                        speed = float(vehicle["speed_ms"])
                        cell["latched_zone_speed_sum"] += speed
                        if speed > limit_ms + 0.5:
                            cell["latched_zone_over_limit"] += 1
                cell["road_phase_zone_samples" if bool(vehicle["on_road_phase"])
                     else "connector_phase_zone_samples"] += 1
                keys = _strata(vehicle["edge"], vehicle["lane"], vehicle["type_id"],
                               vehicle.get("leader_gap_m") is not None)
                _bump(cell, keys, "zone_samples")
                if bool(vehicle["latched"]):
                    _bump(cell, keys, "latched_zone_samples")
    for event in applies:
        if event.get("segment") is not None:
            _bump(segment_cells[event["segment"]],
                  _strata(event["edge"], event["lane"], event["type_id"], event["following"]),
                  "apply_events")
    for event in clears:
        if event.get("segment") is not None:
            _bump(segment_cells[event["segment"]],
                  _strata(event["edge"], event["lane"], event["type_id"], event["following"]),
                  "clear_events")
    for cell in segment_cells:
        zone = cell["zone_vehicle_samples"]
        latched = cell["latched_zone_samples"]
        cell["zone_mean_speed_ms"] = (
            cell["zone_speed_sum"] / zone if zone else None
        )
        cell["latched_zone_mean_speed_ms"] = (
            cell["latched_zone_speed_sum"] / latched if latched else None
        )
        cell["latched_coverage_ratio"] = (latched / zone) if zone else None
        cell["latched_over_limit_sample_ratio_aux"] = (
            cell["latched_zone_over_limit"] / latched if latched else None
        )
        for bucket in (cell["lane_strata"], cell["type_strata"], cell["following_strata"]):
            for entry in bucket.values():
                entry["latched_coverage_ratio"] = (
                    entry["latched_zone_samples"] / entry["zone_samples"]
                    if entry["zone_samples"] else None
                )
        for key in ("zone_speed_sum", "latched_zone_speed_sum", "latched_zone_over_limit"):
            del cell[key]
    apply_by_segment = {i: [e for e in applies if e["segment"] == i] for i in range(len(segments))}
    clear_by_segment = {i: [e for e in clears if e["segment"] == i] for i in range(len(segments))}
    base_caps: dict[str, float] = {}
    for sample in samples:
        for row in sample.get("vehicles", []):
            if row.get("type_cap_ms") is not None:
                key = str(row["type_id"])
                base_caps[key] = max(base_caps.get(key, -math.inf), float(row["type_cap_ms"]))
    for index, cell in enumerate(segment_cells):
        applied, cleared = apply_by_segment[index], clear_by_segment[index]
        cell["apply_events"], cell["clear_events"] = len(applied), len(cleared)
        cell["apply_delay_from_zone_entry_s"] = _stats([
            float(e["delay_from_zone_entry_s"]) for e in applied
            if e.get("delay_from_zone_entry_s") is not None])
        cell["apply_speed_change_1s"] = _stats([
            float(e["speed_change_1s"]) for e in applied if e.get("speed_change_1s") is not None])
        cell["clear_speed_change_1s"] = _stats([
            float(e["speed_change_1s"]) for e in cleared if e.get("speed_change_1s") is not None])
        for event in cleared:
            cap = event.get("type_cap_after_1s")
            if cap is not None:
                event["type_cap_restored"] = (
                    cap >= base_caps.get(str(event["type_id"]), -math.inf) - 1e-9)
        restored = [e for e in cleared if e.get("type_cap_restored") is not None]
        cell["clear_type_cap_restored"] = {
            "n": len(restored), "restored": sum(bool(e["type_cap_restored"]) for e in restored)}
    observed = {str(v["id"]) for s in samples for v in s.get("vehicles", [])}
    return {
        "schema_version": 1, "profile": "diagnostic", "sample_resolution_s": sample_dt,
        "broadcast_time_resolution_s": 1.0, "segments": segment_cells,
        "coverage": {
            "zone_vehicle_samples": sum(c["zone_vehicle_samples"] for c in segment_cells),
            "latched_zone_samples": sum(c["latched_zone_samples"] for c in segment_cells),
            "apply_events": len(applies), "clear_events": len(clears),
            "unique_vehicles_observed": len(observed),
            "unique_applied_vehicles": len({e["vehicle_id"] for e in applies}),
            "unique_zone_vehicles": len({
                str(v["id"]) for s in samples for v in s.get("vehicles", [])
                if bool(v["in_zone"])}),
        },
        "missing": {
            "obu_receive": "unobservable: protocol exposes RSU broadcast status only",
            "disappeared_while_latched": sorted(set(missing["disappeared_while_latched"])),
            "latched_at_trace_end": sorted(set(missing["latched_at_end"])),
            "never_latched_in_zone": sorted(set(missing["never_latched_in_zone"])),
        },
        "reconciliation": {
            "road2_length_m": meta.get("road2_length_m"),
            "note": "use compare_with_coverage() at the 1 s grid of the existing short probe",
        },
        "applies": applies, "clears": clears,
    }


def coverage_like_summary(meta: dict, samples: list[dict]) -> dict:
    """Re-aggregate trace samples on the existing probe's 1 s grid."""
    segments = meta["segments"]
    road2 = meta.get("road2_length_m")
    if road2 is None:
        raise ValueError("trace meta has no road2_length_m")
    first_second = {round(float(s["t_s"]), 6): s for s in samples
                    if abs(float(s["t_s"]) - round(float(s["t_s"]))) <= 1e-9}
    rows = []
    prev_zone_ids: set[str] = set()
    pending_exit_ids: set[str] = set()
    for index, segment in enumerate(segments):
        limit = float(segment["limit_kmh"])
        t = math.ceil(segment["start_s"] + 1e-9)
        while t <= segment["end_s"] + 1e-9:
            sample = first_second.get(round(float(t), 6))
            if sample is None:
                raise ValueError(f"missing 1 s sample at t={t}")
            vehicles = {str(v["id"]): {
                "edgeId": v["edge"], "laneId": v["lane"], "position": v["position"],
                "speed": v["speed_ms"], "isTransfer": not bool(v["on_road_phase"]),
                "vehicleType": str(v["type_id"])} for v in sample.get("vehicles", [])}
            stats = vc.sample_zone_stats(vehicles, float(road2), limit,
                                         prev_zone_ids, pending_exit_ids)
            prev_zone_ids = set(stats["zone_ids"])
            pending_exit_ids = set(stats["pending_exit_ids"])
            rsu = sample.get("rsu") or {}
            rows.append({
                "t_s": float(t), "segment": index, "speed_limit_kmh": limit,
                "target_kmh": float(rsu["target_kmh"]) if rsu.get("has_target") else None,
                "broadcast_kmh": (float(rsu["last_broadcast_kmh"])
                                  if rsu.get("has_broadcast") else None),
                "broadcast_time_s": (float(rsu["last_broadcast_time"])
                                     if rsu.get("has_broadcast") else None),
                **stats,
            })
            t += 1
    return vc.summarize(rows, segments)


def compare_with_coverage(meta: dict, samples: list[dict],
                          coverage_payload: dict) -> dict:
    """Compare trace-derived 1 s aggregation with an existing coverage.json."""
    target = coverage_payload.get("summary") if isinstance(coverage_payload, dict) else None
    if not isinstance(target, dict) or "segments" not in target:
        raise ValueError("coverage payload has no summary.segments")
    derived = coverage_like_summary(meta, samples)
    return _diff_summaries(derived, target)


def _diff_summaries(left: dict, right: dict) -> dict:
    fields = ("samples", "target_first_s", "target_delay_s", "broadcast_first_s",
              "broadcast_delay_s", "zone_mean_ms", "over_limit_ratio_mean",
              "zone_samples_total", "outside_samples_total", "entered_samples_total",
              "exited_samples_total", "outside_mean_ms", "exited_mean_ms")
    differences = []
    max_abs = 0.0
    for index, (a, b) in enumerate(zip(left["segments"], right["segments"], strict=True)):
        for field in fields:
            va, vb = a.get(field), b.get(field)
            if va is None or vb is None:
                if va != vb:
                    differences.append({"segment": index, "field": field, "trace": va, "probe": vb})
                continue
            diff = abs(float(va) - float(vb))
            max_abs = max(max_abs, diff)
            if diff > 1e-4:
                differences.append({"segment": index, "field": field, "trace": va,
                                    "probe": vb, "abs_diff": diff})
    return {"ok": not differences, "max_abs_diff": max_abs, "tolerance": 1e-4,
            "differences": differences}


def run_trace(net: str | Path, schedule: object, out: str | Path, *,
              exe: str | Path = DEFAULT_EXE, sample_dt: float = 0.1,
              env_extra: dict[str, str] | None = None) -> dict:
    """Run ``vsl_trace`` into a new directory and return its summary."""
    net = Path(net).resolve(strict=True)
    exe = Path(exe).resolve(strict=True)
    if not 0.1 <= sample_dt <= 1.0:
        raise ValueError("sample-dt must be in [0.1, 1.0] for the 1 s response horizon")
    if not math.isfinite(sample_dt) or abs(sample_dt / 0.1 - round(sample_dt / 0.1)) > 1e-9:
        raise ValueError("sample-dt must be a multiple of 0.1s")
    out = Path(out).resolve()
    if out.exists():
        raise FileExistsError(f"diagnostic output already exists: {out}")
    segments = validate_schedule(schedule)
    out.mkdir(parents=True)
    schedule_path = out / "schedule.json"
    schedule_path.write_text(json.dumps({"segments": segments}, indent=2), encoding="utf-8")
    env = clean_env()
    if env_extra:
        env.update({str(k): str(v) for k, v in env_extra.items()})
    trace_path = out / "trace.jsonl"
    subprocess.run(
        [str(exe), str(net), str(schedule_path), str(trace_path),
         "--sample-dt", str(sample_dt)],
        check=True, env=env,
    )
    meta, samples = read_trace(trace_path)
    summary = summarize_trace(meta, samples)
    run = {"schema_version": 1, "net": str(net),
           "net_sha256": hashlib.sha256(net.read_bytes()).hexdigest(),
           "exe": str(exe), "exe_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
           "trace": str(trace_path), "trace_bytes": trace_path.stat().st_size,
           "summary": summary}
    (out / "diagnostics.json").write_text(
        json.dumps(run, ensure_ascii=False, indent=2), encoding="utf-8")
    return {"meta": meta, "samples": samples, "summary": summary, "run": run}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--net", type=Path, default=vc.xe.smoke.DEFAULT_NET)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--exe", type=Path, default=DEFAULT_EXE)
    parser.add_argument("--schedule", type=Path, default=None,
                        help="JSON schedule; default 108->60->108 at 120 s each")
    parser.add_argument("--multi-switch", action="store_true",
                        help="use the 108->60->108->90->108 schedule (120 s each)")
    parser.add_argument("--sample-dt", type=float, default=0.1)
    parser.add_argument("--coverage-reference", type=Path, default=None,
                        help="existing vsl_coverage coverage.json for 1 s reconciliation")
    parser.add_argument("--ls-seed", default=None)
    parser.add_argument("--ls-demand-seed", default=None)
    args = parser.parse_args(argv)
    schedule = (json.loads(args.schedule.read_text(encoding="utf-8-sig"))
                if args.schedule is not None
                else (MULTI_SWITCH_SCHEDULE if args.multi_switch else DEFAULT_SCHEDULE))
    env_extra = {key: value for key, value in (
        ("LS_SEED", args.ls_seed), ("LS_DEMAND_SEED", args.ls_demand_seed))
        if value is not None}
    result = run_trace(args.net, schedule, args.out, exe=args.exe,
                       sample_dt=args.sample_dt, env_extra=env_extra)
    payload = {"coverage": result["summary"]["coverage"],
               "segments": result["summary"]["segments"],
               "missing": result["summary"]["missing"]}
    if args.coverage_reference is not None:
        reference = json.loads(args.coverage_reference.read_text(encoding="utf-8-sig"))
        payload["reconciliation"] = compare_with_coverage(
            result["meta"], result["samples"], reference)
        (args.out / "reconciliation.json").write_text(
            json.dumps(payload["reconciliation"], ensure_ascii=False, indent=2),
            encoding="utf-8")
    print(json.dumps(payload, ensure_ascii=False, indent=2), flush=True)
    if args.coverage_reference is not None and not payload["reconciliation"]["ok"]:
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
