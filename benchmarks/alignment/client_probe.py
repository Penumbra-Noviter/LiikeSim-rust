"""T-1046 spike: minimal Python socket client protocol-floor probe.

It performs the same request shape as the unmodified trainer's baseline loop
(one ``simulationStep`` per 0.1 s; every 1 s one ``getSimulationTime``, one
``getRsuReceivedBsms`` and one ``getAllVehiclesInfo``) but with no trainer
collector/reward/numpy work.  The gap to the real episode is the client-side
logic cost; the gap to ``traj_diag`` is protocol/server overhead.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import sys
import time
from datetime import datetime
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
for _extra in (ROOT / "tools", ROOT / "benchmarks/vsl"):
    if str(_extra) not in sys.path:
        sys.path.insert(0, str(_extra))

from _proof_harness import ProtoSocket, clean_env  # noqa: E402
import e2e_restart_smoke as smoke  # noqa: E402
import run_contract as rc  # noqa: E402

__all__ = ["request_plan", "summarize_step_times", "run_probe", "main"]

BSM_ATTRS = ["sequence", "vehicleId", "generationTimeSeconds", "receiveTimeSeconds",
             "x", "y", "speedMs"]
TRAFFIC_ATTRS = ["edgeId", "laneId", "isTransfer", "xCoordinate", "yCoordinate",
                 "speed", "position"]


def request_plan(max_sim_time: float, dt: float, sample_interval: float) -> tuple[int, int]:
    """Return ``(steps, sample_every)`` for the fixed baseline loop."""
    if not (math.isfinite(max_sim_time) and max_sim_time > 0):
        raise ValueError("max_sim_time must be finite and > 0")
    if not (math.isfinite(dt) and dt > 0):
        raise ValueError("dt must be finite and > 0")
    if not (math.isfinite(sample_interval) and sample_interval > 0):
        raise ValueError("sample_interval must be finite and > 0")
    steps = int(round(max_sim_time / dt))
    sample_every = int(round(sample_interval / dt))
    if steps < 1 or sample_every < 1:
        raise ValueError("request plan must contain at least one step/sample")
    return steps, sample_every


def summarize_step_times(times: list[float]) -> dict[str, Any]:
    """Summarize per-step request wall seconds (milliseconds in output)."""
    if not times:
        return {"count": 0, "sum_s": 0.0, "p50_ms": None, "p95_ms": None, "max_ms": None}
    ms = sorted(t * 1000.0 for t in times)
    def rank(q: float) -> float:
        return ms[min(len(ms) - 1, max(0, round(q * (len(ms) - 1))))]
    return {"count": len(ms), "sum_s": round(sum(times), 6),
            "p50_ms": round(rank(0.50), 4), "p95_ms": round(rank(0.95), 4),
            "max_ms": round(ms[-1], 4)}


def run_probe(args: argparse.Namespace) -> dict[str, Any]:
    """Run one minimal protocol-floor episode and persist its summary."""
    out = Path(args.out).resolve()
    if out.exists():
        raise FileExistsError(f"output directory already exists: {out}")
    out.mkdir(parents=True)
    steps, sample_every = request_plan(args.max_sim_time, args.dt, args.sample_interval)
    if rc.port_open(args.port):
        raise RuntimeError(f"busy port {args.port}")
    env = clean_env()
    env.update(OMP_NUM_THREADS="1", MKL_NUM_THREADS="1", PYTHONUTF8="1")
    server_cmd = [str(Path(args.exe).resolve()), "serve", "--net", str(Path(args.net).resolve()),
                  "--dt", f"{args.dt:g}", "--port", str(args.port),
                  "--result-dir", str(out / "simfiles")]
    started = time.perf_counter()
    step_times: list[float] = []
    phase_times = {"start": 0.0, "simulationStep": 0.0, "getSimulationTime": 0.0,
                   "getRsuReceivedBsms": 0.0, "getAllVehiclesInfo": 0.0}
    requests = {name: 0 for name in phase_times}
    bsm_messages = 0
    vehicle_rows = 0
    with rc.start_server(server_cmd, cwd=out, env=env, port=args.port,
                         timeout=15.0, log_path=out / "server.log") as _server:
        sock = ProtoSocket(port=args.port, timeout=60.0)
        try:
            t0 = time.perf_counter()
            response = sock.call("start", {
                "roadNetworkXmlFilePath": str(Path(args.net).resolve()),
                "signalTimingXmlFilePath": "",
                "timeStep": args.dt,
            })
            phase_times["start"] += time.perf_counter() - t0
            requests["start"] += 1
            if "开启仿真成功" not in response:
                raise RuntimeError(f"start failed: {response[:200]}")
            cursor = 0
            for index in range(1, steps + 1):
                t0 = time.perf_counter()
                response = sock.call("simulationStep", {})
                elapsed = time.perf_counter() - t0
                phase_times["simulationStep"] += elapsed
                step_times.append(elapsed)
                requests["simulationStep"] += 1
                if "仿真步进成功" not in response:
                    raise RuntimeError(f"simulationStep failed at {index}: {response[:200]}")
                if index % sample_every == 0:
                    t0 = time.perf_counter()
                    time_text = sock.call("getSimulationTime", {})
                    phase_times["getSimulationTime"] += time.perf_counter() - t0
                    requests["getSimulationTime"] += 1
                    float(time_text)
                    t0 = time.perf_counter()
                    bsm_text = sock.call("getRsuReceivedBsms", {
                        "rsuId": "RSU_1", "afterSequence": cursor, "attributes": BSM_ATTRS,
                    })
                    phase_times["getRsuReceivedBsms"] += time.perf_counter() - t0
                    requests["getRsuReceivedBsms"] += 1
                    bsm = json.loads(bsm_text)
                    bsm_messages += len(bsm.get("messages", []))
                    cursor = int(bsm.get("nextSequence", cursor))
                    t0 = time.perf_counter()
                    traffic_text = sock.call("getAllVehiclesInfo", {"attributes": TRAFFIC_ATTRS})
                    phase_times["getAllVehiclesInfo"] += time.perf_counter() - t0
                    requests["getAllVehiclesInfo"] += 1
                    vehicles = json.loads(traffic_text)
                    vehicle_rows += len(vehicles) if isinstance(vehicles, dict) else 0
        finally:
            sock.close()
    wall = time.perf_counter() - started
    summary = {
        "ticket": "T-1046",
        "created_at": datetime.now().astimezone().isoformat(timespec="seconds"),
        "out": str(out),
        "config": {"max_sim_time": args.max_sim_time, "dt": args.dt,
                   "sample_interval": args.sample_interval, "port": args.port},
        "steps": steps, "sample_every": sample_every,
        "wall_seconds": round(wall, 6),
        "episodes_per_hour": round(3600.0 / wall, 3) if wall > 0 else None,
        "phase_times": {k: round(v, 6) for k, v in phase_times.items()},
        "requests": requests,
        "step_stats": summarize_step_times(step_times),
        "bsm_messages": bsm_messages,
        "vehicle_rows": vehicle_rows,
        "binary_sha256": hashlib.sha256(Path(args.exe).read_bytes()).hexdigest()
        if Path(args.exe).is_file() else None,
    }
    (out / "summary.json").write_text(
        json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return summary


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="T-1046 最小协议客户端探针")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--exe", type=Path, default=smoke.DEFAULT_EXE)
    parser.add_argument("--net", type=Path, default=smoke.DEFAULT_NET)
    parser.add_argument("--max-sim-time", type=float, default=3600.0)
    parser.add_argument("--dt", type=float, default=0.1)
    parser.add_argument("--sample-interval", type=float, default=1.0)
    parser.add_argument("--port", type=int, default=7500)
    args = parser.parse_args(argv)
    try:
        summary = run_probe(args)
    except Exception as exc:
        print(f"错误：{exc}", file=sys.stderr)
        return 2
    print(f"steps={summary['steps']} wall={summary['wall_seconds']}s "
          f"episodes/hour={summary['episodes_per_hour']} requests={summary['requests']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
