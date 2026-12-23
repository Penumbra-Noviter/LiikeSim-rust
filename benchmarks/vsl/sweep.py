"""Run the highM fixed-speed experiment with the unmodified training client."""
from __future__ import annotations

import argparse
import base64
import csv
import hashlib
import json
import math
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from itertools import product
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
import e2e_restart_smoke as smoke
from _proof_harness import clean_env
from _spawn import no_window

__all__ = ["main"]
SPEEDS = (108, 60, 70, 80, 90, 100)
CASES = tuple(product((100, 75, 125), ("default", "7", "17"), SPEEDS))
Case = tuple[int, str, int]


def _hash(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _net(source: bytes, demand: int) -> bytes:
    """Scale just the six highM entry volumes, preserving all other XML bytes."""
    raw = base64.b64decode(b"".join(source.split()), validate=True)
    volumes = []

    def replace(match: re.Match[bytes]) -> bytes:
        value = int(match[2])
        volumes.append(value)
        return match[1] + str((value * demand + 50) // 100).encode()

    changed = re.sub(rb'(<carInput\s[^>]*?\bvolume=")(\d+)(?=")', replace, raw)
    if volumes != [438, 1650, 438, 150, 500, 150]:
        raise ValueError(f"unexpected highM volumes {volumes}")
    return source if demand == 100 else base64.b64encode(changed)


def _validate(folder: Path, speed: int) -> dict:
    status, = folder.rglob("status.json")
    run = status.parent
    info = json.loads(status.read_text(encoding="utf-8-sig"))
    config = json.loads((run / "config.json").read_text(encoding="utf-8-sig"))
    required = dict(mode="fixed", throughput_edge=4, time_step=0.1, preheat=180,
                    ctr_period=30, max_sim_time=3600, fixed_speed_limit=speed,
                    init_speed=108, seed=42, rsu_id="RSU_1")
    if any(config.get(k) != v for k, v in required.items()):
        raise ValueError("wrong client configuration")
    if info["status"] != "complete" or info["episodes"] != 1 or info["episodes_total"] != 1:
        raise ValueError("incomplete")
    with (run / "episodes.csv").open(encoding="utf-8-sig") as f:
        row, = csv.DictReader(f)
    with (run / "simulation_steps.csv").open(encoding="utf-8-sig") as f:
        count = 0
        for count, step in enumerate(csv.DictReader(f), 1):
            if (step["status"] != "ok" or step["error"] or int(step["step"]) != count
                    or not math.isclose(float(step["simulation_time_after_s"]), count / 10, abs_tol=1e-5)):
                raise ValueError(f"bad step {count}")
    records = [json.loads(line) for line in (run / "windows.jsonl").read_text(encoding="utf-8-sig").splitlines()]
    if count != 36000 or len(records) != 115 or records[0].get("event") != "reset":
        raise ValueError("step/window count")
    exits = 0
    for i, w in enumerate(records[1:]):
        if (w["action"] != sorted(SPEEDS).index(speed) or w["speed_limit_kmh"] != speed or w["window_start"] != 180 + 30*i
                or w["window_end"] != 210 + 30*i or w["sampled_sim_steps"] != 300):
            raise ValueError(f"bad action/window {i}")
        exits += w["downstream_exit_count"]
    if exits <= 0 or exits != int(row["downstream_exit_count"]) or int(row["windows"]) != 114:
        raise ValueError("exit count or window total")
    for key in ("mean_reward", "merge_speed_ms", "stop_event_count_sum", "downstream_mean_travel_time_s"):
        if not math.isfinite(float(row[key])):
            raise ValueError(key)
    return row


def _run(out: Path, case: Case, port: int, args: argparse.Namespace) -> None:
    demand, seed, speed = case
    net = out / f"d{demand}.xml"
    folder = out / f"d{demand}_s{seed}_v{speed}"
    folder.mkdir()
    env = clean_env()
    env.update(OMP_NUM_THREADS="1", MKL_NUM_THREADS="1", PYTHONUTF8="1")
    server = [str(args.exe), "serve", "--net", str(net), "--port", str(port), "--dt", "0.1"]
    client = [str(args.python), "-u", str(args.trainer), "--mode", "fixed", "--net", str(net),
              "--simulator_dir", str(args.simulator_dir), "--socket_port", str(port),
              "--fixed_speed_limit", str(speed), "--throughput_edge", "4", "--device", "cpu",
              "--seed", "42", "--max_episode", "1", "--max_sim_time", "3600", "--preheat", "180",
              "--ctr_period", "30", "--init_speed", "108", "--output", str(folder)]
    meta = dict(case=case, server=server, client=client, net_sha256=_hash(net))
    (folder / "case.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf8")
    if smoke._port_open(port):
        raise RuntimeError(f"busy port {port}")
    server_env = env if seed == "default" else dict(env, LS_SEED=seed)
    with (folder / "server.log").open("wb") as log, (folder / "client.log").open("wb") as output:
        proc = subprocess.Popen(server, cwd=folder, stdout=log, stderr=subprocess.STDOUT,
                                env=server_env, **no_window())
        try:
            if not smoke._wait_port(port, True, 10) or proc.poll() is not None:
                raise RuntimeError("server startup")
            subprocess.run(client, cwd=args.trainer.parent, stdout=output, stderr=subprocess.STDOUT,
                           timeout=600, check=True, env=env, **no_window())
        finally:
            smoke._kill_tree(proc)
    if not smoke._wait_port(port, False, 10):
        raise RuntimeError(f"port {port} still open")
    row = _validate(folder, speed)
    print(folder.name, row["downstream_exit_count"], row["mean_reward"], flush=True)


def main() -> int:
    """Start an isolated matrix. Refuse to overwrite any previous output."""
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--jobs", type=int, default=3, choices=range(1, 13))
    p.add_argument("--port", type=int, default=7210)
    for name in ("exe", "python", "trainer", "simulator_dir", "net"):
        p.add_argument("--" + name.replace("_", "-"), type=Path, default=getattr(smoke, "DEFAULT_" + name.upper()))
    args = p.parse_args()
    out = args.out.resolve()
    paths = {}
    for name in ("exe", "python", "trainer", "simulator_dir", "net"):
        path = getattr(args, name).resolve(strict=True)
        setattr(args, name, path)
        if name != "simulator_dir":
            paths[name] = _hash(path)
    if not 1 <= args.port <= 65536 - args.jobs:
        p.error("port range exceeds 1..65535")
    source = args.net.read_bytes()
    nets = {d: _net(source, d) for d in (75, 100, 125)}
    out.mkdir(parents=True)
    (out / "manifest.json").write_text(json.dumps(dict(hashes=paths, cases=CASES), indent=2), encoding="utf8")
    for demand, data in nets.items():
        (out / f"d{demand}.xml").write_bytes(data)

    def worker(index: int) -> None:
        for case in CASES[index::args.jobs]:
            _run(out, case, args.port + index, args)

    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        list(pool.map(worker, range(args.jobs)))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
