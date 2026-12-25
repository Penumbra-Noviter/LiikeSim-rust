"""Parallel episode runner for alignment benchmarks (T-1043/T-1045).

Each episode gets its own server process, port, result root and trainer output
directory.  The runner reuses the existing trainer entry point and the shared
run-contract process/port helpers; it does not modify the trainer or protocol.
"""
from __future__ import annotations

import csv
import ctypes
import json
import math
import statistics
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Iterable

ROOT = Path(__file__).resolve().parents[2]
for _extra in (ROOT / "tools", ROOT / "benchmarks/vsl"):
    if str(_extra) not in sys.path:
        sys.path.insert(0, str(_extra))

from _proof_harness import clean_env  # noqa: E402
from _spawn import no_window  # noqa: E402
import e2e_restart_smoke as smoke  # noqa: E402
import run_contract as rc  # noqa: E402
from gui_smoke_check import sample_working_set_mb  # noqa: E402

if sys.platform == "win32":
    from ctypes import wintypes

    _TH32CS_SNAPPROCESS = 0x00000002
    _INVALID_HANDLE_VALUE = ctypes.c_void_p(-1).value

    class _PROCESSENTRY32(ctypes.Structure):
        _fields_ = [
            ("dwSize", wintypes.DWORD),
            ("cntUsage", wintypes.DWORD),
            ("th32ProcessID", wintypes.DWORD),
            ("th32DefaultHeapID", ctypes.c_void_p),
            ("th32ModuleID", wintypes.DWORD),
            ("cntThreads", wintypes.DWORD),
            ("th32ParentProcessID", wintypes.DWORD),
            ("pcPriClassBase", ctypes.c_long),
            ("dwFlags", wintypes.DWORD),
            ("szExeFile", ctypes.c_char * 260),
        ]

    _kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    _kernel32.CreateToolhelp32Snapshot.argtypes = [wintypes.DWORD, wintypes.DWORD]
    _kernel32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    _kernel32.Process32First.argtypes = [wintypes.HANDLE, ctypes.POINTER(_PROCESSENTRY32)]
    _kernel32.Process32First.restype = wintypes.BOOL
    _kernel32.Process32Next.argtypes = [wintypes.HANDLE, ctypes.POINTER(_PROCESSENTRY32)]
    _kernel32.Process32Next.restype = wintypes.BOOL
    _kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
    _kernel32.CloseHandle.restype = wintypes.BOOL


def process_tree_pids(root_pid: int) -> list[int]:
    """Return ``root_pid`` and all live descendants (Windows Toolhelp32)."""
    if sys.platform != "win32":
        return [root_pid]
    children: dict[int, list[int]] = {}
    snapshot = _kernel32.CreateToolhelp32Snapshot(_TH32CS_SNAPPROCESS, 0)
    if not snapshot or snapshot == _INVALID_HANDLE_VALUE:
        return [root_pid]
    try:
        entry = _PROCESSENTRY32()
        entry.dwSize = ctypes.sizeof(entry)
        ok = _kernel32.Process32First(snapshot, ctypes.byref(entry))
        while ok:
            children.setdefault(entry.th32ParentProcessID, []).append(entry.th32ProcessID)
            ok = _kernel32.Process32Next(snapshot, ctypes.byref(entry))
    finally:
        _kernel32.CloseHandle(snapshot)
    found: list[int] = []
    stack = [root_pid]
    while stack:
        pid = stack.pop()
        if pid in found:
            continue
        found.append(pid)
        stack.extend(children.get(pid, []))
    return found


def sample_process_tree_mb(root_pid: int) -> float | None:
    """Sum WorkingSet of ``root_pid`` and descendants (venv launchers spawn a child)."""
    values = [sample_working_set_mb(pid) for pid in process_tree_pids(root_pid)]
    values = [value for value in values if value is not None]
    return sum(values) if values else None

__all__ = [
    "RunnerPaths",
    "EpisodeSpec",
    "percentile",
    "episode_signature",
    "read_episode_metrics",
    "server_command",
    "trainer_command",
    "run_episode",
    "aggregate_results",
    "run_parallel",
]


@dataclass(frozen=True)
class RunnerPaths:
    """Inputs shared by every episode of a benchmark/runner invocation."""

    exe: Path
    net: Path
    python: Path
    trainer: Path
    simulator_dir: Path
    dt: float = 0.1


@dataclass(frozen=True)
class EpisodeSpec:
    """One isolated episode: unique port, output directory and fresh server."""

    index: int
    port: int
    out_dir: Path
    max_sim_time: float = 3600.0
    preheat: float = 180.0
    ctr_period: float = 30.0
    seed: int = 42
    mode: str = "baseline"
    fixed_speed_limit: float = 108.0
    timeout_s: float = 600.0
    sample_interval_s: float = 0.25
    expected_steps: int | None = None


def percentile(values: list[float], q: float) -> float | None:
    """Nearest-rank percentile on an unsorted list; None for empty input."""
    if not values:
        return None
    ordered = sorted(values)
    idx = int(round(q * (len(ordered) - 1)))
    return ordered[max(0, min(len(ordered) - 1, idx))]


def episode_signature(row: dict[str, Any]) -> dict[str, str]:
    """Episode result identity for determinism checks (timing fields ignored)."""
    ignored = {"wall_seconds", "episode"}
    return {k: str(v) for k, v in sorted(row.items()) if k not in ignored}


def server_command(spec: EpisodeSpec, paths: RunnerPaths) -> list[str]:
    """Command for a fresh, result-directory-isolated simulation server."""
    return [
        str(paths.exe), "serve", "--net", str(paths.net), "--dt", f"{paths.dt:g}",
        "--port", str(spec.port), "--result-dir", str(spec.out_dir / "simfiles"),
    ]


def trainer_command(spec: EpisodeSpec, paths: RunnerPaths) -> list[str]:
    """Command for one unmodified training-program episode."""
    cmd = [
        str(paths.python), "-u", str(paths.trainer),
        "--mode", spec.mode, "--net", str(paths.net),
        "--simulator_dir", str(paths.simulator_dir),
        "--socket_port", str(spec.port),
        "--max_sim_time", f"{spec.max_sim_time:g}",
        "--preheat", f"{spec.preheat:g}",
        "--ctr_period", f"{spec.ctr_period:g}",
        "--max_episode", "1",
        "--seed", str(spec.seed),
        "--output", str(spec.out_dir),
    ]
    if spec.mode == "fixed":
        cmd += ["--fixed_speed_limit", f"{spec.fixed_speed_limit:g}"]
    if spec.mode == "train":
        cmd += ["--device", "cpu"]
    return cmd


def _step_stats(rows: list[dict[str, str]]) -> dict[str, Any]:
    walls: list[float] = []
    bad_status = bad_error = 0
    for row in rows:
        try:
            walls.append(float(row["wall_seconds"]))
        except (KeyError, TypeError, ValueError):
            continue
        if row.get("status") != "ok":
            bad_status += 1
        if row.get("error"):
            bad_error += 1
    if not walls:
        return {"rows": len(rows), "status_not_ok": bad_status, "error_nonempty": bad_error,
                "sum_wall_s": 0.0, "mean_ms": None, "median_ms": None,
                "p95_ms": None, "p99_ms": None, "max_ms": None}
    ms = [w * 1000.0 for w in walls]
    return {
        "rows": len(rows),
        "status_not_ok": bad_status,
        "error_nonempty": bad_error,
        "sum_wall_s": round(sum(walls), 6),
        "mean_ms": round(statistics.mean(ms), 4),
        "median_ms": round(statistics.median(ms), 4),
        "p95_ms": round(percentile(ms, 0.95) or 0.0, 4),
        "p99_ms": round(percentile(ms, 0.99) or 0.0, 4),
        "max_ms": round(max(ms), 4),
    }


def read_episode_metrics(out_dir: Path, expected_steps: int | None = None) -> dict[str, Any]:
    """Read and validate one completed episode folder; raise on any violation."""
    out_dir = Path(out_dir)
    status_files = sorted(out_dir.rglob("status.json"))
    if len(status_files) != 1:
        raise ValueError(f"expected exactly one status.json under {out_dir}, got {len(status_files)}")
    status_path = status_files[0]
    run_dir = status_path.parent
    status = json.loads(status_path.read_text(encoding="utf-8-sig"))
    if status.get("status") != "complete" or status.get("episodes") != 1 or status.get("episodes_total") != 1:
        raise ValueError(f"incomplete episode status: {status!r}")
    episodes_path = run_dir / "episodes.csv"
    steps_path = run_dir / "simulation_steps.csv"
    with episodes_path.open("r", encoding="utf-8-sig", newline="") as handle:
        rows = list(csv.DictReader(handle))
    if len(rows) != 1:
        raise ValueError(f"expected one episode row, got {len(rows)}")
    row = rows[0]
    with steps_path.open("r", encoding="utf-8-sig", newline="") as handle:
        step_rows = list(csv.DictReader(handle))
    if expected_steps is not None and len(step_rows) != expected_steps:
        raise ValueError(f"expected {expected_steps} steps, got {len(step_rows)}")
    stats = _step_stats(step_rows)
    if stats["status_not_ok"] or stats["error_nonempty"]:
        raise ValueError(f"step failures: status_not_ok={stats['status_not_ok']} error={stats['error_nonempty']}")
    episode_wall = float(row.get("wall_seconds", "nan"))
    if not math.isfinite(episode_wall) or episode_wall < 0:
        raise ValueError(f"bad episode wall_seconds: {row.get('wall_seconds')!r}")
    return {
        "run_dir": str(run_dir),
        "status": status,
        "episode_row": row,
        "episode_signature": episode_signature(row),
        "episode_wall_seconds": round(episode_wall, 6),
        "mean_reward": float(row["mean_reward"]) if row.get("mean_reward") else None,
        "stop_event_count_sum": int(float(row["stop_event_count_sum"]))
        if row.get("stop_event_count_sum") else None,
        "downstream_exit_count": int(float(row["downstream_exit_count"]))
        if row.get("downstream_exit_count") else None,
        "step_stats": stats,
    }


class _MemoryMonitor(threading.Thread):
    """Sample server and trainer WorkingSet while one episode is running."""

    def __init__(self, server_pid: int, trainer_pid: int, interval_s: float) -> None:
        super().__init__(daemon=True)
        self.server_pid = server_pid
        self.trainer_pid = trainer_pid
        self.interval_s = max(0.05, interval_s)
        self._stop_event = threading.Event()
        self.samples: list[tuple[float | None, float | None]] = []

    def run(self) -> None:
        while not self._stop_event.wait(self.interval_s):
            self.samples.append((
                sample_process_tree_mb(self.server_pid),
                sample_process_tree_mb(self.trainer_pid),
            ))

    def stop(self) -> None:
        self._stop_event.set()

    def summary(self) -> dict[str, Any]:
        server = [s for s, _ in self.samples if s is not None]
        trainer = [t for _, t in self.samples if t is not None]
        combined = [sum(v for v in (s, t) if v is not None) for s, t in self.samples
                    if s is not None or t is not None]
        return {
            "available": bool(self.samples),
            "samples": len(self.samples),
            "server_peak_mb": round(max(server), 2) if server else None,
            "trainer_peak_mb": round(max(trainer), 2) if trainer else None,
            "combined_peak_mb": round(max(combined), 2) if combined else None,
        }


def run_episode(spec: EpisodeSpec, paths: RunnerPaths) -> dict[str, Any]:
    """Run one isolated episode; always stop its processes and free its port."""
    out_dir = Path(spec.out_dir).resolve()
    paths = RunnerPaths(
        exe=Path(paths.exe).resolve(), net=Path(paths.net).resolve(),
        python=Path(paths.python).resolve(), trainer=Path(paths.trainer).resolve(),
        simulator_dir=Path(paths.simulator_dir).resolve(), dt=paths.dt,
    )
    if out_dir.exists():
        raise FileExistsError(f"episode output already exists: {out_dir}")
    if rc.port_open(spec.port):
        raise RuntimeError(f"busy port {spec.port}")
    out_dir.mkdir(parents=True)
    env = clean_env()
    env.update(OMP_NUM_THREADS="1", MKL_NUM_THREADS="1", PYTHONUTF8="1")
    server_cmd = server_command(spec, paths)
    trainer_cmd = trainer_command(spec, paths)
    started = time.perf_counter()
    trainer_proc: subprocess.Popen[bytes] | None = None
    trainer_log = None
    monitor: _MemoryMonitor | None = None
    try:
        t_server = time.perf_counter()
        with rc.start_server(server_cmd, cwd=out_dir, env=env, port=spec.port,
                             timeout=15.0, log_path=out_dir / "server.log") as server:
            server_ready = time.perf_counter() - t_server
            trainer_log = (out_dir / "trainer.log").open("wb")
            trainer_proc = subprocess.Popen(
                trainer_cmd, cwd=paths.trainer.parent, env=env,
                stdout=trainer_log, stderr=subprocess.STDOUT, **no_window(),
            )
            monitor = _MemoryMonitor(server.proc.pid, trainer_proc.pid, spec.sample_interval_s)
            monitor.start()
            t_trainer = time.perf_counter()
            timed_out = False
            while trainer_proc.poll() is None:
                if time.perf_counter() - t_trainer > spec.timeout_s:
                    timed_out = True
                    rc.kill_tree(trainer_proc)
                    break
                time.sleep(0.1)
            trainer_exit = trainer_proc.wait(timeout=10)
            trainer_wall = time.perf_counter() - t_trainer
            monitor.stop()
            monitor.join(timeout=5)
            trainer_log.close()
            trainer_log = None
            if timed_out:
                raise TimeoutError(f"trainer timed out after {spec.timeout_s}s")
            if trainer_exit != 0:
                raise RuntimeError(f"trainer exited with {trainer_exit}; see {out_dir / 'trainer.log'}")
            expected = spec.expected_steps
            if expected is None:
                expected = int(round(spec.max_sim_time / paths.dt)) if paths.dt > 0 else None
            metrics = read_episode_metrics(out_dir, expected_steps=expected)
            total_wall = time.perf_counter() - started
            return {
                "ok": True,
                "index": spec.index,
                "port": spec.port,
                "out_dir": str(out_dir),
                "mode": spec.mode,
                "server_ready_seconds": round(server_ready, 4),
                "trainer_wall_seconds": round(trainer_wall, 6),
                "total_wall_seconds": round(total_wall, 6),
                "trainer_exit_code": trainer_exit,
                "memory": monitor.summary(),
                **metrics,
            }
    finally:
        if trainer_proc is not None and trainer_proc.poll() is None:
            rc.kill_tree(trainer_proc)
            try:
                trainer_proc.wait(timeout=10)
            except Exception:
                pass
        if monitor is not None:
            monitor.stop()
            monitor.join(timeout=5)
        if trainer_log is not None:
            trainer_log.close()


def aggregate_results(results: Iterable[dict[str, Any]], wall_seconds: float,
                      parallel: int | None = None) -> dict[str, Any]:
    """Aggregate per-episode results into throughput/determinism summary."""
    items = list(results)
    ok = [item for item in items if item.get("ok")]
    failed = [item for item in items if not item.get("ok")]
    signatures = [item.get("episode_signature") for item in ok
                  if isinstance(item.get("episode_signature"), dict)]
    deterministic = None
    if signatures:
        deterministic = all(sig == signatures[0] for sig in signatures[1:])
    server_peaks = [item.get("memory", {}).get("server_peak_mb") for item in ok]
    trainer_peaks = [item.get("memory", {}).get("trainer_peak_mb") for item in ok]
    combined_peaks = [item.get("memory", {}).get("combined_peak_mb") for item in ok]
    def _max(values: list[Any]) -> float | None:
        nums = [float(v) for v in values if isinstance(v, (int, float))]
        return round(max(nums), 2) if nums else None
    wall = max(0.0, float(wall_seconds))
    return {
        "ok": not failed and len(ok) == len(items) and bool(items),
        "episodes": len(items),
        "completed": len(ok),
        "failed": len(failed),
        "parallel": parallel if parallel is not None else len(items),
        "wall_seconds": round(wall, 6),
        "episodes_per_hour": round(len(ok) / wall * 3600.0, 3) if wall > 0 else None,
        "episodes_per_second": round(len(ok) / wall, 6) if wall > 0 else None,
        "deterministic": deterministic,
        "memory": {
            "server_peak_mb": _max(server_peaks),
            "trainer_peak_mb": _max(trainer_peaks),
            "combined_peak_mb": _max(combined_peaks),
        },
        "results": items,
    }


def run_parallel(*, episodes: int, parallel: int, out_root: Path, paths: RunnerPaths,
                 port_base: int, spec_kwargs: dict[str, Any] | None = None) -> dict[str, Any]:
    """Run ``episodes`` episodes with at most ``parallel`` concurrent workers."""
    if episodes < 1:
        raise ValueError("episodes must be >= 1")
    if parallel < 1 or parallel > episodes:
        raise ValueError("parallel must be in 1..episodes")
    if port_base < 1 or port_base + episodes - 1 > 65535:
        raise ValueError("port range exceeds 1..65535")
    out_root = Path(out_root).resolve()
    if out_root.exists():
        raise FileExistsError(f"benchmark output already exists: {out_root}")
    out_root.mkdir(parents=True)
    kwargs = dict(spec_kwargs or {})
    specs = [
        EpisodeSpec(index=index, port=port_base + index,
                    out_dir=out_root / f"episode-{index + 1:03d}", **kwargs)
        for index in range(episodes)
    ]

    def _run_one(spec: EpisodeSpec) -> dict[str, Any]:
        try:
            return run_episode(spec, paths)
        except BaseException as exc:  # keep sibling episodes alive and report the failure
            return {"ok": False, "index": spec.index, "port": spec.port,
                    "out_dir": str(spec.out_dir), "error": repr(exc)}

    started = time.perf_counter()
    with ThreadPoolExecutor(max_workers=parallel) as pool:
        results = list(pool.map(_run_one, specs))
    wall = time.perf_counter() - started
    summary = aggregate_results(results, wall, parallel=parallel)
    summary.update({"out_root": str(out_root), "port_base": port_base,
                    "mode": kwargs.get("mode", "baseline")})
    return summary
