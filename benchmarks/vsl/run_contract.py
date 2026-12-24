"""Shared run evidence, process/port and task-record helpers for VSL runners (TD-275).

This is the public seam between the experiment runners, their record files and
the local server processes.  It owns: file/git hashes, the one run-folder
validator and effective summary, seed environment mapping, atomic task status
publication, and the port/process lifecycle wrappers.
"""
from __future__ import annotations

import csv
import hashlib
import json
import math
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT / "tools") not in sys.path:
    sys.path.insert(0, str(ROOT / "tools"))

import e2e_restart_smoke as smoke
import plan_contract as pc
import task_record as tr

__all__ = [
    "hash_file",
    "git_head",
    "seed_env",
    "validate_run_folder",
    "effective_summary",
    "write_task_status",
    "port_open",
    "wait_port",
    "kill_tree",
    "wait_for_server",
]


def hash_file(path: str | Path) -> str:
    """SHA-256 hex digest of a file."""
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def git_head(root: Path = ROOT) -> str:
    """Current git HEAD (diagnostic only; unavailable on a clean checkout)."""
    try:
        return subprocess.check_output(
            ["git", "-C", str(root), "rev-parse", "HEAD"], text=True
        ).strip()
    except Exception as exc:  # pragma: no cover - diagnostic only
        return f"unavailable: {exc}"


def seed_env(task: dict) -> dict[str, str]:
    """Return explicit Rust seed overrides for both the server and observer."""
    return {key: value for key, value in (
        ("LS_SEED", task["seed"]), ("LS_DEMAND_SEED", task.get("demand_seed", "default"))
    ) if value != "default"}


def validate_run_folder(folder: Path, speed: int, expected_client_seed: int = 42) -> dict:
    """Validate one completed highM run folder and return its episode row."""
    folder = Path(folder)
    status, = folder.rglob("status.json")
    run = status.parent
    info = json.loads(status.read_text(encoding="utf-8-sig"))
    config = json.loads((run / "config.json").read_text(encoding="utf-8-sig"))
    timing = pc.default_timing()
    required = dict(mode="fixed", throughput_edge=timing["throughput_edge"],
                    time_step=timing["time_step"], preheat=timing["preheat"],
                    ctr_period=timing["ctr_period"], max_sim_time=timing["max_sim_time"],
                    fixed_speed_limit=speed, init_speed=timing["init_speed"],
                    seed=expected_client_seed, rsu_id="RSU_1")
    if any(config.get(k) != v for k, v in required.items()):
        raise ValueError("wrong client configuration")
    if info["status"] != "complete" or info["episodes"] != 1 or info["episodes_total"] != 1:
        raise ValueError("incomplete")
    with (run / "episodes.csv").open(encoding="utf-8-sig") as f:
        row, = csv.DictReader(f)
    steps = 0
    with (run / "simulation_steps.csv").open(encoding="utf-8-sig") as f:
        for steps, step in enumerate(csv.DictReader(f), 1):
            if (step["status"] != "ok" or step["error"] or int(step["step"]) != steps
                    or not math.isclose(float(step["simulation_time_after_s"]), steps / 10, abs_tol=1e-5)):
                raise ValueError(f"bad step {steps}")
    records = [json.loads(line) for line in (run / "windows.jsonl").read_text(encoding="utf-8-sig").splitlines()]
    if steps != 36000 or len(records) != 115 or records[0].get("event") != "reset":
        raise ValueError("step/window count")
    exits = 0
    for i, w in enumerate(records[1:]):
        if (w["action"] != sorted(pc.SPEEDS).index(speed) or w["speed_limit_kmh"] != speed
                or w["window_start"] != 180 + 30 * i
                or w["window_end"] != 210 + 30 * i or w["sampled_sim_steps"] != 300):
            raise ValueError(f"bad action/window {i}")
        target = (w.get("observation") or {}).get("lastTargetSpeedLimitKmh")
        rsu = w.get("rsu_status") or w.get("observation", {}).get("rsuStatus") or {}
        if target != speed or rsu.get("targetSpeedLimitKmh") != speed:
            raise ValueError(f"target limit mismatch at window {i}")
        exits += w["downstream_exit_count"]
    if exits <= 0 or exits != int(row["downstream_exit_count"]) or int(row["windows"]) != 114:
        raise ValueError("exit count or window total")
    for key in ("mean_reward", "merge_speed_ms", "stop_event_count_sum", "downstream_mean_travel_time_s"):
        if not math.isfinite(float(row[key])):
            raise ValueError(key)
    return row


def effective_summary(folder: Path, *, sim_seed_controlled: bool) -> tuple[dict, dict]:
    """Return (client config, effective summary) for a completed run folder."""
    folder = Path(folder)
    status, = folder.rglob("status.json")
    run = status.parent
    config = json.loads((run / "config.json").read_text(encoding="utf-8-sig"))
    records = [json.loads(line) for line in (run / "windows.jsonl").read_text(encoding="utf-8-sig").splitlines()]
    return config, tr.summarize_effective(
        config, records[1:], sim_seed_controlled=sim_seed_controlled
    )


def write_task_status(task_path: str | Path, record: dict, status: str, **kwargs: object) -> dict:
    """Apply a task-record transition and publish it atomically."""
    updated = tr.set_status(record, status, **kwargs)
    tr.write_task_atomic(task_path, updated)
    return updated


def port_open(port: int) -> bool:
    """Whether 127.0.0.1:port currently accepts a TCP connection."""
    return smoke.port_open(port)


def wait_port(port: int, want_open: bool, timeout: float) -> bool:
    """Wait until the port reaches the requested open/closed state."""
    return smoke.wait_port(port, want_open, timeout)


def kill_tree(proc: subprocess.Popen) -> None:
    """Terminate a runner child and its process tree."""
    smoke.kill_tree(proc)


def wait_for_server(port: int, proc: subprocess.Popen, timeout: float) -> None:
    """Wait until the spawned server accepts connections; fail if it exits."""
    deadline = time.time() + timeout
    while time.time() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"server exited with {proc.returncode}")
        if port_open(port):
            return
        time.sleep(0.25)
    raise RuntimeError(f"port {port} not ready after {timeout}s")
