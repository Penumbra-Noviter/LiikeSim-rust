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
import logging
import math
import subprocess
import sys
import time
from pathlib import Path
from typing import BinaryIO

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT / "tools") not in sys.path:
    sys.path.insert(0, str(ROOT / "tools"))

import e2e_restart_smoke as smoke
from _spawn import no_window
import plan_contract as pc
import task_record as tr

logger = logging.getLogger(__name__)

__all__ = [
    "hash_file",
    "git_head",
    "seed_env",
    "required_client_config",
    "expected_run_shape",
    "validate_run_folder",
    "effective_summary",
    "write_task_status",
    "port_open",
    "wait_port",
    "kill_tree",
    "wait_for_server",
    "ServerProcess",
    "start_server",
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


def required_client_config(
    speed: int, expected_client_seed: int = 42,
    *, timing: dict | None = None, rsu_id: str = "RSU_1",
) -> dict:
    """客户端 config.json 必须匹配的字段；timing 与 rsu_id 由调用方按路网给出。"""
    timing = pc.default_timing() if timing is None else timing
    return dict(mode="fixed", throughput_edge=timing["throughput_edge"],
                time_step=timing["time_step"], preheat=timing["preheat"],
                ctr_period=timing["ctr_period"], max_sim_time=timing["max_sim_time"],
                fixed_speed_limit=speed, init_speed=timing["init_speed"],
                seed=expected_client_seed, rsu_id=rsu_id)


def expected_run_shape(timing: dict | None = None) -> tuple[int, int, int, float, float]:
    """Return ``(steps, windows, sampled_steps, preheat_s, period_s)`` for one frozen timing.

    Single source for the step/window arithmetic that used to be the literals 36000,
    114, 300, 180 and 30. Callers pass a per-network timing; ``None`` means the highM
    formal timing.
    """
    timing = pc.default_timing() if timing is None else timing
    step_s = float(timing["time_step"])
    preheat_s = float(timing["preheat"])
    period_s = float(timing["ctr_period"])
    horizon_s = float(timing["max_sim_time"])
    steps = int(round(horizon_s / step_s))
    windows = int(round((horizon_s - preheat_s) / period_s))
    sampled = int(round(period_s / step_s))
    return steps, windows, sampled, preheat_s, period_s


def validate_run_folder(
    folder: Path, speed: int, expected_client_seed: int = 42,
    *, timing: dict | None = None, rsu_id: str = "RSU_1",
) -> dict:
    """Validate one completed run folder and return its episode row.

    ``timing`` 与 ``rsu_id`` 默认取正式时序与 highM 的 RSU；自选路网必须传入
    profile 的冻结时序，否则吞吐出口不同的路网会被误判成配置错误。
    """
    folder = Path(folder)
    status, = folder.rglob("status.json")
    run = status.parent
    timing = pc.default_timing() if timing is None else timing
    expected_steps, expected_windows, sampled_steps, preheat_s, period_s = expected_run_shape(timing)
    info = json.loads(status.read_text(encoding="utf-8-sig"))
    config = json.loads((run / "config.json").read_text(encoding="utf-8-sig"))
    required = required_client_config(speed, expected_client_seed,
                                      timing=timing, rsu_id=rsu_id)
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
    if steps != expected_steps or len(records) != expected_windows + 1 or records[0].get("event") != "reset":
        raise ValueError("step/window count")
    exits = 0
    for i, w in enumerate(records[1:]):
        window_start = preheat_s + period_s * i
        window_end = window_start + period_s
        if (w["action"] != sorted(pc.SPEEDS).index(speed) or w["speed_limit_kmh"] != speed
                or w["window_start"] != window_start
                or w["window_end"] != window_end or w["sampled_sim_steps"] != sampled_steps):
            raise ValueError(f"bad action/window {i}")
        target = (w.get("observation") or {}).get("lastTargetSpeedLimitKmh")
        rsu = w.get("rsu_status") or w.get("observation", {}).get("rsuStatus") or {}
        if target != speed or rsu.get("targetSpeedLimitKmh") != speed:
            raise ValueError(f"target limit mismatch at window {i}")
        exits += w["downstream_exit_count"]
    if exits <= 0 or exits != int(row["downstream_exit_count"]) or int(row["windows"]) != expected_windows:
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
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"server exited with {proc.returncode}")
        remaining = max(0.0, deadline - time.monotonic())
        if wait_port(port, True, min(0.25, remaining)):
            return
    raise RuntimeError(f"port {port} not ready after {timeout}s")


class ServerProcess:
    """A started local server process and its log handle."""

    def __init__(self, proc: subprocess.Popen[bytes], log: BinaryIO, port: int) -> None:
        self.proc = proc
        self.log = log
        self.port = port
        self._stopped = False

    def stop(self, timeout: float = 10.0) -> None:
        """Kill the process tree, close its log, and wait for the port to close."""
        if self._stopped:
            return
        self._stopped = True
        kill_tree(self.proc)
        try:
            self.proc.wait(timeout=timeout)
        except Exception as exc:
            logger.warning("server process did not reap cleanly: %s", exc)
        try:
            self.log.close()
        except Exception as exc:
            logger.warning("failed to close server log: %s", exc)
        if not wait_port(self.port, False, timeout):
            raise RuntimeError(f"port {self.port} still open")

    def __enter__(self) -> "ServerProcess":
        return self

    def __exit__(self, exc_type: object, exc: object, tb: object) -> bool:
        try:
            self.stop()
        except Exception as exc:
            if exc_type is None:
                raise
            logger.warning("failed to stop server after body error: %s", exc)
        return False


def start_server(
    command: list[str],
    *,
    cwd: str | Path,
    env: dict[str, str],
    port: int,
    timeout: float,
    log_path: str | Path,
    settle_secs: float = 0.0,
) -> ServerProcess:
    """Start one server, wait for readiness, and clean up on startup failure."""
    if port_open(port):
        raise RuntimeError(f"busy port {port}")
    log = Path(log_path).open("wb")
    proc: subprocess.Popen[bytes] | None = None
    try:
        proc = subprocess.Popen(
            command, cwd=cwd, env=env, stdout=log, stderr=subprocess.STDOUT, **no_window()
        )
        wait_for_server(port, proc, timeout)
        if settle_secs > 0:
            time.sleep(settle_secs)
    except BaseException:
        if proc is not None:
            kill_tree(proc)
            try:
                proc.wait(timeout=10)
            except Exception as exc:
                logger.warning("server process did not reap after startup failure: %s", exc)
        try:
            log.close()
        except Exception as exc:
            logger.warning("failed to close server log after startup failure: %s", exc)
        raise
    return ServerProcess(proc, log, port)
