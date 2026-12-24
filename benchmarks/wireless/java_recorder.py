"""Record Java BSM send attempts and RSU receptions for one variant (T-998)."""
from __future__ import annotations

import hashlib
import json
import math
import os
import socket
import subprocess
import sys
import time
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "benchmarks" / "wireless")]
from _spawn import no_window  # noqa: E402
from orig_socket_traj import SocketSim  # noqa: E402
import analysis  # noqa: E402

JAVA = Path(r"D:\Desktop\ai-course\jre\bin\java.exe")
JAR = Path(r"D:\Desktop\ai-course\simapp-socket.jar")
VEHICLE_ATTRS = ["xCoordinate", "yCoordinate", "vehicleType"]
BSM_ATTRS = ["sequence", "vehicleId", "generationTimeSeconds", "receiveTimeSeconds", "x", "y"]
__all__ = ["parse_net_info", "record_steps", "record_run"]


def _sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def port_open(port: int) -> bool:
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=0.5):
            return True
    except OSError:
        return False


def parse_net_info(decoded_net: str | Path, rsu_id: str | None = None) -> dict:
    """Parse the single RSU position and OBU-equipped vehicle types from decoded XML."""
    root = ET.parse(decoded_net).getroot()
    matches = []
    for elem in root.iter("rsu"):
        name = elem.get("rsuName") or ""
        loc = (elem.get("location") or "").strip()
        if (rsu_id is not None and name != rsu_id) or not (loc.startswith("[") and loc.endswith("]")):
            continue
        try:
            x_s, y_s = loc[1:-1].split(",")[:2]
            x, y = float(x_s), float(y_s)
        except ValueError:
            continue
        if math.isfinite(x) and math.isfinite(y):
            matches.append((name, x, y))
    if len(matches) != 1:
        raise ValueError(f"expected exactly one RSU matching {rsu_id!r}, got {len(matches)}")
    obu_types = sorted({vp.get("className", "") for vp in root.iter("vehicleProperty")
                        if (vp.get("loadOBU") or "").lower() == "true" and vp.get("className")})
    return {"rsu_id": matches[0][0], "rsu_x": matches[0][1], "rsu_y": matches[0][2], "obu_types": obu_types}


def _validate_bsm_response(data: object, *, step: int, cursor: int,
                           first_available: int | None) -> tuple[dict, int, int, bool]:
    """Validate one ``getRsuReceivedBsms`` response and its RSU-cache sequence continuity.

    Returns ``(response, messages, next_sequence, truncated)``. Missing keys (including an
    empty dict), wrong types and discontinuous/gapped sequences fail loudly instead of
    silently producing zero receptions. ``firstAvailableSequence`` is monotone within one
    recording run; restarting the simulation/cache mid-run is out of contract (``record_run``
    starts a fresh JVM per run).
    """
    if not isinstance(data, dict):
        raise RuntimeError(f"getRsuReceivedBsms returned non-dict at step {step}")
    if not isinstance(data.get("messages"), list):
        raise RuntimeError(f"getRsuReceivedBsms missing messages list at step {step}: {data!r}")
    for key in ("firstAvailableSequence", "nextSequence"):
        value = data.get(key)
        if isinstance(value, bool) or not isinstance(value, int) or value < 0:
            raise RuntimeError(f"getRsuReceivedBsms invalid {key} at step {step}: {value!r}")
    if not isinstance(data.get("truncated"), bool):
        raise RuntimeError(f"getRsuReceivedBsms invalid truncated flag at step {step}")
    first_seq, next_seq = data["firstAvailableSequence"], data["nextSequence"]
    if first_available is not None and first_seq < first_available:
        raise RuntimeError(
            f"getRsuReceivedBsms firstAvailableSequence regressed at step {step}: "
            f"{first_available} -> {first_seq}"
        )
    sequences = []
    for msg in data["messages"]:
        if not isinstance(msg, dict) or isinstance(msg.get("sequence"), bool) \
                or not isinstance(msg.get("sequence"), int):
            raise RuntimeError(f"getRsuReceivedBsms malformed message at step {step}: {msg!r}")
        sequences.append(msg["sequence"])
    if any(b <= a for a, b in zip(sequences, sequences[1:])):
        raise RuntimeError(f"getRsuReceivedBsms non-increasing sequences at step {step}: {sequences}")
    if sequences and sequences[0] <= cursor:
        raise RuntimeError(
            f"getRsuReceivedBsms sequence not after cursor at step {step}: "
            f"cursor={cursor} first={sequences[0]}"
        )
    truncated = data["truncated"]
    if not truncated and sequences and sequences[0] != cursor + 1:
        raise RuntimeError(
            f"getRsuReceivedBsms gap without truncation at step {step}: "
            f"cursor={cursor} first={sequences[0]}"
        )
    if truncated and sequences and sequences[0] < first_seq:
        raise RuntimeError(
            f"getRsuReceivedBsms truncated response starts before firstAvailableSequence at step {step}: "
            f"firstAvailable={first_seq} first_message={sequences[0]}"
        )
    expected_next = sequences[-1] if sequences else cursor
    if next_seq != expected_next:
        raise RuntimeError(
            f"getRsuReceivedBsms nextSequence mismatch at step {step}: "
            f"got {next_seq}, expected {expected_next}"
        )
    return data, data["messages"], next_seq, truncated


def record_steps(client, out_dir: str | Path, net_info: dict, *, end_time: float,
                 step: float, rsu_id: str | None = None) -> dict:
    """Record per-step vehicle positions and RSU BSM receptions, writing CSV/table/meta files.

    Requires a vehicle attempt; validates the Java response schema and sequence continuity
    (missing/empty responses, gaps and inconsistent cursors raise ``RuntimeError``).
    """
    if not (math.isfinite(end_time) and math.isfinite(step) and end_time > 0 and step > 0):
        raise ValueError(f"invalid end_time/step: {end_time!r}/{step!r}")
    out_dir = Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    rsu_id = rsu_id or net_info["rsu_id"]
    if rsu_id != net_info["rsu_id"]:
        raise ValueError(f"RSU id mismatch: {rsu_id!r} vs {net_info['rsu_id']!r}")
    rsu_x, rsu_y = float(net_info["rsu_x"]), float(net_info["rsu_y"])
    obu_types = set(net_info.get("obu_types") or [])
    n_steps = int(round(end_time / step))
    if abs(n_steps * step - end_time) > 1e-9:
        raise ValueError(f"end_time {end_time} is not a multiple of step {step}")
    acc = analysis.BinAccumulator(rsu_x, rsu_y)
    samples: dict[tuple[str, int], int] = {}
    prev_pos: dict[str, tuple[float, float]] = {}
    cursor = attempts_count = received_count = mismatches = skipped = stale = truncated = 0
    first_available = last_event_time = None
    with (out_dir / "attempts.csv").open("w", encoding="utf-8", newline="") as fa, \
            (out_dir / "received.csv").open("w", encoding="utf-8", newline="") as fr:
        fa.write("sim_time,vehicle_id,vehicle_type,x,y,distance_m,bin\n")
        fr.write("sequence,vehicle_id,generation_time,receive_time,delay_s,x,y,distance_m,bin,match_ok\n")
        for k in range(1, n_steps + 1):
            resp = client.call("simulationStep")
            if "成功" not in str(resp):
                raise RuntimeError(f"simulationStep failed at step {k}: {resp!r}")
            t = float(client.call("getSimulationTime"))
            if not math.isfinite(t) or abs(t - k * step) > 1e-3:
                raise RuntimeError(f"simulation time {t} != {k * step} at step {k}")
            vehicles = client.call_json("getAllVehiclesInfo", {"attributes": VEHICLE_ATTRS})
            if not isinstance(vehicles, dict):
                raise RuntimeError(f"getAllVehiclesInfo returned non-dict at step {k}")
            current_pos: dict[str, tuple[float, float]] = {}
            for vid in sorted(vehicles):
                v = vehicles[vid]
                vt = str(v.get("vehicleType") or "")
                if obu_types and vt not in obu_types:
                    skipped += 1
                    continue
                cur_xy = (float(v["xCoordinate"]), float(v["yCoordinate"]))
                current_pos[str(vid)] = cur_xy
                # Java 调度时刻有 float/double 漂移：约 84% 载荷是上一采样步位置；分母统一用该位置
                # （新入网车用当前步），与载荷位置逐条比对只作 match_mismatch 诊断。
                x, y = prev_pos.get(str(vid), cur_xy)
                dist, b = analysis.bin_of(x, y, rsu_x, rsu_y)
                acc.add_attempt(x, y)
                samples[(str(vid), round(t / step))] = b
                attempts_count += 1
                fa.write(f"{t},{vid},{vt},{x},{y},{dist},{b}\n")
            prev_pos = current_pos
            data = client.call_json("getRsuReceivedBsms", {
                "rsuId": rsu_id, "afterSequence": cursor, "attributes": BSM_ATTRS})
            data, messages, next_seq, is_truncated = _validate_bsm_response(
                data, step=k, cursor=cursor, first_available=first_available)
            for msg in messages:
                seq, vid = int(msg["sequence"]), str(msg["vehicleId"])
                gen, recv = float(msg["generationTimeSeconds"]), float(msg["receiveTimeSeconds"])
                x, y = float(msg["x"]), float(msg["y"])
                delay = recv - gen
                dist, b = analysis.bin_of(x, y, rsu_x, rsu_y)
                match_ok = samples.get((vid, round(gen / step))) == b
                mismatches += int(not match_ok)
                acc.add_received(x, y, delay)
                stale += int(delay > 0.1)
                received_count += 1
                fr.write(f"{seq},{vid},{gen},{recv},{delay},{x},{y},{dist},{b},{int(match_ok)}\n")
            cursor = next_seq
            truncated += int(is_truncated)
            first_available = data["firstAvailableSequence"]
            last_event_time = data.get("lastEventTimeSeconds", last_event_time)
    if attempts_count == 0:
        raise RuntimeError("no vehicle attempts recorded")
    rows = acc.rows()
    (out_dir / "bins.txt").write_text(analysis.format_probe_table(
        rows, mode="java", rsu=rsu_id, end_time=end_time, dt=step), encoding="utf-8")
    meta = {"engine": "java", "rsu_id": rsu_id, "rsu_x": rsu_x, "rsu_y": rsu_y,
            "obu_types": sorted(obu_types), "end_time": end_time, "step": step, "steps": n_steps,
            "attempts": attempts_count, "received": received_count, "skipped_non_obu": skipped,
            "match_mismatch": mismatches, "delay_over_0_1s": stale, "truncated_any": truncated,
            "first_available_sequence": first_available, "last_event_time_seconds": last_event_time,
            "next_sequence": cursor, "bins": rows}
    (out_dir / "meta.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf-8")
    return meta


def _wait_port(port: int, proc: subprocess.Popen, timeout: float) -> None:
    deadline = time.time() + timeout
    while time.time() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"java exited with {proc.returncode}")
        if port_open(port):
            return
        time.sleep(0.25)
    raise RuntimeError(f"port {port} not ready after {timeout}s")


def _kill(proc: subprocess.Popen) -> None:
    if proc.poll() is not None:
        return
    if os.name == "nt":
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(proc.pid)],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, **no_window())
    else:  # pragma: no cover - Windows host
        proc.terminate()
    try:
        proc.wait(timeout=10)
    except Exception:  # pragma: no cover - defensive
        proc.kill()


def record_run(net_encoded: str | Path, decoded_net: str | Path, out_dir: str | Path, *,
               end_time: float = 300.0, step: float = 0.1, port: int = 7000,
               rsu_id: str | None = None, java: str | Path = JAVA, jar: str | Path = JAR,
               timeout: float = 120.0) -> dict:
    """Start a fresh Java process, run ``record_steps`` and return/write run metadata."""
    net_encoded, decoded_net, out_dir = Path(net_encoded), Path(decoded_net), Path(out_dir)
    java, jar = Path(java), Path(jar)
    for p in (net_encoded, decoded_net, java, jar):
        if not p.is_file():
            raise FileNotFoundError(str(p))
    out_dir.mkdir(parents=True, exist_ok=True)
    if port_open(port):
        raise RuntimeError(f"port {port} already accepting connections")
    net_info = parse_net_info(decoded_net, rsu_id)
    started, proc, client = time.perf_counter(), None, None
    with (out_dir / "server.log").open("wb") as log:
        try:
            proc = subprocess.Popen(
                [str(java), "-Dfile.encoding=UTF-8", "-Djava.awt.headless=false", "-jar", str(jar)],
                cwd=out_dir, stdout=log, stderr=subprocess.STDOUT, **no_window())
            _wait_port(port, proc, 90.0)
            client = SocketSim(port=port, timeout=timeout)
            opened, last = False, ""
            for _ in range(3):
                last = client.call("start", {"roadNetworkXmlFilePath": str(net_encoded.resolve()),
                                             "signalTimingXmlFilePath": "", "timeStep": step})
                if "成功" in str(last):
                    opened = True
                    break
                time.sleep(0.2)
            if not opened:
                raise RuntimeError(f"java start failed: {last!r}")
            meta = record_steps(client, out_dir, net_info, end_time=end_time, step=step, rsu_id=rsu_id)
        finally:
            if client is not None:
                client.close()
            if proc is not None:
                _kill(proc)
                deadline = time.time() + 10.0
                while port_open(port) and time.time() < deadline:
                    time.sleep(0.1)
    meta.update({"wall_clock_s": time.perf_counter() - started, "net_encoded": str(net_encoded),
                 "net_encoded_sha256": _sha256(net_encoded), "decoded_net": str(decoded_net),
                 "decoded_net_sha256": _sha256(decoded_net), "java": str(java), "jar": str(jar),
                 "jar_sha256": _sha256(jar), "jar_bytes": jar.stat().st_size, "port": port})
    (out_dir / "meta.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf-8")
    return meta
