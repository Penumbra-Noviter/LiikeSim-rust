"""Short 108→60→108 VSL coverage probe for Java original and Rust.

Records, once per second, four layers:
1. target issued (`setRsuSpeedLimit`),
2. RSU broadcast (from `getRsuReceivedBsms` batch status),
3. vehicles actually in the VSL control zone (edge 3 whole + edge 2 tail 100 m),
4. actual vehicle speeds inside/outside the zone (by lane and vehicle type).

The probe is exploratory (one short run); it is not a formal comparison sample.
"""
from __future__ import annotations

import argparse
import base64
import csv
import json
import re
import sys
import time
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
import cross_engine as xe
from orig_socket_traj import SocketSim
from _proof_harness import clean_env
from _spawn import no_window

import e2e_restart_smoke as smoke
import run_contract as rc

__all__ = [
    "in_control_zone", "road_lengths", "sample_zone_stats", "summarize",
    "run_probe", "main",
]
RSU_ATTRIBUTES = ["sequence", "vehicleId", "generationTimeSeconds", "receiveTimeSeconds",
                  "x", "y", "speedMs"]
VEHICLE_ATTRIBUTES = ["edgeId", "laneId", "position", "speed", "isTransfer", "vehicleType"]


def road_lengths(net: Path) -> dict[int, float]:
    raw = Path(net).read_bytes().lstrip(b"\xef\xbb\xbf")
    if not raw.lstrip().startswith(b"<"):
        raw = base64.b64decode(b"".join(raw.split()))
    root = ET.fromstring(raw)
    out = {}
    for route in root.findall("./routes/route"):
        try:
            out[int(route.attrib["roadNo"])] = float(route.attrib["length"])
        except (KeyError, ValueError):
            continue
    return out


def in_control_zone(edge: int, position: float, road2_length: float) -> bool:
    """Original control zone: whole edge 3 + last 100 m of edge 2."""
    if edge == 3:
        return True
    if edge == 2:
        return position >= road2_length - 100.0 - 1e-9
    return False


def _p90(values: list[float]) -> float | None:
    if not values:
        return None
    ordered = sorted(values)
    return ordered[min(len(ordered) - 1, int(round(0.9 * (len(ordered) - 1))))]


def sample_zone_stats(
    vehicles: dict,
    road2_length: float,
    limit_kmh: float,
    prev_zone_ids: set[str] | None = None,
    pending_exit_ids: set[str] | None = None,
) -> dict:
    """Aggregate one vehicle snapshot (raw protocol dict).

    Optional ``prev_zone_ids`` / ``pending_exit_ids`` enable entry/exit tracking:
    a vehicle that was in the control zone but is now on a connector (not in the
    snapshot) stays pending; once it reappears outside the zone its post-exit
    speed is recorded.  This is how "clear on exit" is observed at 1 s resolution.
    """
    limit_ms = limit_kmh / 3.6
    zone: list[dict] = []
    outside_speeds: list[float] = []
    zone_ids: set[str] = set()
    speeds_by_id: dict[str, float] = {}
    for vehicle_id, vehicle in vehicles.items():
        if not isinstance(vehicle, dict) or vehicle.get("isTransfer"):
            continue
        try:
            edge = int(vehicle.get("edgeId", -1))
            pos = float(vehicle.get("position", 0.0))
            speed = float(vehicle.get("speed", 0.0))
        except (TypeError, ValueError):
            continue
        speeds_by_id[str(vehicle_id)] = speed
        if in_control_zone(edge, pos, road2_length):
            zone_ids.add(str(vehicle_id))
            zone.append({"speed": speed, "edge": edge, "lane": int(vehicle.get("laneId", 0)),
                         "type": str(vehicle.get("vehicleType", ""))})
        else:
            outside_speeds.append(speed)
    speeds = [v["speed"] for v in zone]
    lanes: dict[str, dict] = {}
    types: dict[str, dict] = {}
    for v in zone:
        for bucket, key in ((lanes, f"{v['edge']}:{v['lane']}"), (types, v["type"] or "unknown")):
            entry = bucket.setdefault(key, {"count": 0, "speed_sum": 0.0, "over_limit": 0})
            entry["count"] += 1
            entry["speed_sum"] += v["speed"]
            if v["speed"] > limit_ms + 0.5:
                entry["over_limit"] += 1
    for bucket in (lanes, types):
        for entry in bucket.values():
            entry["mean_ms"] = entry["speed_sum"] / entry["count"] if entry["count"] else None
    entered_speeds: list[float] = []
    exited_speeds: list[float] = []
    pending = set(pending_exit_ids or set())
    if prev_zone_ids is not None:
        entered_speeds = [speeds_by_id[i] for i in sorted(zone_ids - prev_zone_ids) if i in speeds_by_id]
        pending |= prev_zone_ids - zone_ids
        pending -= zone_ids
        exited_ids = sorted(pending & set(speeds_by_id))
        exited_speeds = [speeds_by_id[i] for i in exited_ids]
        pending -= set(exited_ids)
    return {
        "zone_count": len(zone),
        "zone_mean_ms": sum(speeds) / len(speeds) if speeds else None,
        "zone_p90_ms": _p90(speeds),
        "zone_max_ms": max(speeds) if speeds else None,
        "over_limit_count": sum(v["speed"] > limit_ms + 0.5 for v in zone),
        "over_limit_ratio": (sum(v["speed"] > limit_ms + 0.5 for v in zone) / len(zone)) if zone else None,
        "outside_count": len(outside_speeds),
        "outside_mean_ms": (sum(outside_speeds) / len(outside_speeds)) if outside_speeds else None,
        "zone_ids": sorted(zone_ids),
        "pending_exit_ids": sorted(pending),
        "entered_count": len(entered_speeds),
        "entered_mean_ms": (sum(entered_speeds) / len(entered_speeds)) if entered_speeds else None,
        "exited_count": len(exited_speeds),
        "exited_mean_ms": (sum(exited_speeds) / len(exited_speeds)) if exited_speeds else None,
        "lanes": lanes,
        "types": types,
    }


def summarize(series: list[dict], segments: list[dict]) -> dict:
    """Summarize four coverage layers from per-second samples."""
    summary = {"segments": []}
    for index, segment in enumerate(segments):
        start, end = segment["start_s"], segment["end_s"]
        limit = segment["limit_kmh"]
        rows = [r for r in series if start < r["t_s"] <= end]
        if not rows:
            summary["segments"].append({"index": index, "limit_kmh": limit, "samples": 0})
            continue
        target_hit = next((r for r in rows if r["target_kmh"] == limit), None)
        broadcast_hit = next(
            (r for r in rows if r["broadcast_kmh"] == limit and r["broadcast_time_s"] >= start - 1e-6),
            None,
        )
        zone_means = [r["zone_mean_ms"] for r in rows if r["zone_mean_ms"] is not None]
        over = [r["over_limit_ratio"] for r in rows if r["over_limit_ratio"] is not None]
        lanes: dict[str, dict] = {}
        types: dict[str, dict] = {}
        for r in rows:
            for key, entry in r["lanes"].items():
                acc = lanes.setdefault(key, {"count": 0, "speed_sum": 0.0, "over_limit": 0})
                acc["count"] += entry["count"]
                acc["speed_sum"] += entry["speed_sum"]
                acc["over_limit"] += entry["over_limit"]
            for key, entry in r["types"].items():
                acc = types.setdefault(key, {"count": 0, "speed_sum": 0.0, "over_limit": 0})
                acc["count"] += entry["count"]
                acc["speed_sum"] += entry["speed_sum"]
                acc["over_limit"] += entry["over_limit"]
        for bucket in (lanes, types):
            for entry in bucket.values():
                entry["mean_ms"] = entry["speed_sum"] / entry["count"] if entry["count"] else None
                entry["over_limit_ratio"] = (
                    entry["over_limit"] / entry["count"] if entry["count"] else None
                )
        summary["segments"].append({
            "index": index,
            "start_s": start,
            "end_s": end,
            "limit_kmh": limit,
            "samples": len(rows),
            "target_first_s": (target_hit or {}).get("t_s"),
            "target_delay_s": round(target_hit["t_s"] - start, 3) if target_hit else None,
            "broadcast_first_s": (broadcast_hit or {}).get("t_s"),
            "broadcast_delay_s": round(broadcast_hit["t_s"] - start, 3) if broadcast_hit else None,
            "zone_mean_ms": sum(zone_means) / len(zone_means) if zone_means else None,
            "zone_mean_kmh": (sum(zone_means) / len(zone_means)) * 3.6 if zone_means else None,
            "over_limit_ratio_mean": sum(over) / len(over) if over else None,
            "zone_samples_total": sum(r["zone_count"] for r in rows),
            "outside_samples_total": sum(r["outside_count"] for r in rows),
            "outside_mean_ms": (
                sum(r["outside_mean_ms"] for r in rows if r.get("outside_mean_ms") is not None)
                / max(1, sum(r.get("outside_mean_ms") is not None for r in rows))
                if any(r.get("outside_mean_ms") is not None for r in rows) else None
            ),
            "entered_samples_total": sum(r.get("entered_count", 0) for r in rows),
            "exited_samples_total": sum(r.get("exited_count", 0) for r in rows),
            "exited_mean_ms": (
                sum(r["exited_mean_ms"] for r in rows if r.get("exited_mean_ms") is not None)
                / max(1, sum(r.get("exited_mean_ms") is not None for r in rows))
                if any(r.get("exited_mean_ms") is not None for r in rows) else None
            ),
            "lanes": lanes,
            "types": types,
        })
    return summary


def _server_start(engine: str, net: Path, port: int, out: Path, args: argparse.Namespace):
    env = clean_env()
    env.update(OMP_NUM_THREADS="1", MKL_NUM_THREADS="1", PYTHONUTF8="1")
    if engine == "java":
        source = Path(args.jar)
        jar = xe.ensure_jar(source, out / "jars", port)
        cmd = [str(args.java), "-Dfile.encoding=UTF-8", "-Djava.awt.headless=false", "-jar", str(jar)]
        cwd = out
    else:
        cmd = [str(args.exe), "serve", "--net", str(net), "--port", str(port), "--dt", "0.1"]
        jar = None
        cwd = out
    log = (out / "server.log").open("wb")
    proc = __import__("subprocess").Popen(cmd, cwd=str(cwd), env=env, stdout=log,
                                         stderr=__import__("subprocess").STDOUT, **no_window())
    deadline = time.time() + 90
    while time.time() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"server exited {proc.returncode}")
        if rc.port_open(port):
            break
        time.sleep(0.25)
    else:
        rc.kill_tree(proc)
        raise RuntimeError(f"port {port} not ready")
    return proc, log, jar


def run_probe(engine: str, net: Path, out: Path, port: int, args: argparse.Namespace) -> dict:
    out = Path(out).resolve()
    net = Path(net).resolve()
    if out.exists():
        raise FileExistsError(f"probe output already exists: {out}")
    out.mkdir(parents=True)
    lengths = road_lengths(net)
    road2 = lengths.get(2, 112.54)
    segments = args.segments
    series: list[dict] = []
    proc = None
    log = None
    try:
        proc, log, jar = _server_start(engine, net, port, out, args)
        sim = SocketSim(port=port, timeout=120.0)
        started = False
        last_error = None
        for _ in range(3):
            try:
                reply = sim.call("start", {
                    "roadNetworkXmlFilePath": str(net),
                    "signalTimingXmlFilePath": "",
                    "timeStep": 0.1,
                })
                if "开启仿真成功" in reply:
                    started = True
                    break
                last_error = reply
            except Exception as exc:  # Java first-start can fail
                last_error = repr(exc)
                sim.close()
                time.sleep(0.5)
                sim = SocketSim(port=port, timeout=120.0)
        if not started:
            raise RuntimeError(f"start failed: {last_error}")

        def set_limit(kmh: float) -> None:
            reply = sim.call("setRsuSpeedLimit", {"rsuId": "RSU_1", "speedLimitKmh": kmh})
            if "设置RSU目标限速成功" not in reply:
                raise RuntimeError(f"setRsuSpeedLimit({kmh}) failed: {reply}")

        # The original RSU only becomes active after the first simulation step.
        sim.call("simulationStep")
        set_limit(108.0)
        cursor = 0
        prev_zone_ids: set[str] = set()
        pending_exit_ids: set[str] = set()
        total_steps = round(sum(s["end_s"] - s["start_s"] for s in segments) / 0.1)
        segment_index = 0
        for step in range(2, total_steps + 1):
            t = round(step * 0.1, 6)
            while segment_index < len(segments) and t > segments[segment_index]["end_s"] + 1e-9:
                segment_index += 1
            if segment_index >= len(segments):
                break
            segment = segments[segment_index]
            if abs(t - segment["start_s"] - 0.1) < 1e-6:
                set_limit(float(segment["limit_kmh"]))
            sim.call("simulationStep")
            if step % 10:
                continue
            limit = segment["limit_kmh"]
            batch = sim.call_json("getRsuReceivedBsms", {
                "rsuId": "RSU_1", "afterSequence": cursor, "attributes": RSU_ATTRIBUTES,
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
            vehicles = sim.call_json("getAllVehiclesInfo", {"attributes": VEHICLE_ATTRIBUTES})
            stats = sample_zone_stats(
                vehicles if isinstance(vehicles, dict) else {}, road2, limit,
                prev_zone_ids, pending_exit_ids,
            )
            prev_zone_ids = set(stats["zone_ids"])
            pending_exit_ids = set(stats["pending_exit_ids"])
            series.append({
                "t_s": t,
                "segment": segment_index,
                "speed_limit_kmh": limit,
                "target_kmh": float(target) if target is not None else None,
                "broadcast_kmh": float(broadcast) if broadcast is not None else None,
                "broadcast_time_s": float(broadcast_time) if broadcast_time is not None else None,
                **stats,
            })
        sim.close()
        result = {
            "schema_version": 1,
            "profile": "smoke",
            "engine": engine,
            "net": str(net),
            "net_sha256": rc.hash_file(net),
            "port": port,
            "jar": str(jar) if jar else None,
            "jar_sha256": rc.hash_file(jar) if jar else None,
            "exe_sha256": rc.hash_file(Path(args.exe)) if engine == "rust" else None,
            "road2_length_m": road2,
            "control_zone": "edge 3 whole + edge 2 last 100 m",
            "segments": segments,
            "series": series,
            "summary": summarize(series, segments),
            "completed_at": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        }
        (out / "coverage.json").write_text(
            json.dumps(result, ensure_ascii=False, indent=2), encoding="utf8")
        _write_csv(out / "coverage.csv", series)
        return result
    finally:
        if proc is not None:
            rc.kill_tree(proc)
        if log is not None:
            log.close()


def _write_csv(path: Path, series: list[dict]) -> None:
    if not series:
        return
    fields = [k for k in series[0] if k not in ("lanes", "types", "zone_ids", "pending_exit_ids")]
    with path.open("x", newline="", encoding="utf-8-sig") as handler:
        writer = csv.DictWriter(handler, fieldnames=fields, extrasaction="ignore")
        writer.writeheader()
        for row in series:
            writer.writerow({k: row.get(k) for k in fields})


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--engine", choices=("java", "rust"), required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--port", type=int, default=7000)
    p.add_argument("--net", type=Path, default=smoke.DEFAULT_NET)
    p.add_argument("--segment-s", type=int, default=120)
    p.add_argument("--jar", type=Path, default=xe.JAR)
    p.add_argument("--java", type=Path, default=xe.JAVA)
    p.add_argument("--exe", type=Path, default=smoke.DEFAULT_EXE)
    args = p.parse_args(argv)
    for name in ("net", "jar", "java", "exe"):
        setattr(args, name, getattr(args, name).resolve(strict=True))
    args.segments = [
        {"start_s": 0, "end_s": args.segment_s, "limit_kmh": 108},
        {"start_s": args.segment_s, "end_s": 2 * args.segment_s, "limit_kmh": 60},
        {"start_s": 2 * args.segment_s, "end_s": 3 * args.segment_s, "limit_kmh": 108},
    ]
    result = run_probe(args.engine, args.net, args.out, args.port, args)
    print(json.dumps(result["summary"], ensure_ascii=False, indent=2), flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
