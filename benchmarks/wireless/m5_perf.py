"""M5c wireless performance baseline for ``ideal``/``phy``/``phy_mac`` (T-1179).

Runs ``wireless_probe`` in a fresh process per (mode, duration) on one network,
recording wall clock, sampled peak process memory, table aggregates and the
``phy_mac`` ``# stats`` counters.  Read-only characterization: it does not
change defaults, switches or fixtures.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "benchmarks" / "wireless")]
from _proof_harness import clean_env  # noqa: E402
from _spawn import no_window  # noqa: E402
import analysis  # noqa: E402

aggregate_rows = analysis.aggregate_rows
DEFAULT_PROBE = ROOT / "target" / "release" / "examples" / (
    "wireless_probe.exe" if os.name == "nt" else "wireless_probe")
__all__ = ["PERF_SCHEMA", "aggregate_rows", "parse_stats", "probe_sha256", "run_case", "main"]
PERF_SCHEMA = 1
MODES = ("ideal", "phy", "phy_mac")
DURATIONS = (30.0, 300.0, 600.0, 3600.0)
POLL_SECONDS = 0.05


def probe_sha256(path: str | Path) -> str:
    """Return the SHA-256 hex digest of ``path``."""
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def parse_stats(text: str) -> dict[str, int]:
    """Parse the single ``# stats key=value ...`` line emitted by ``phy_mac``."""
    lines = [line for line in text.splitlines() if line.startswith("# stats ")]
    if not lines:
        raise ValueError("missing # stats line")
    if len(lines) != 1:
        raise ValueError("expected exactly one # stats line")
    stats: dict[str, int] = {}
    for token in lines[0][len("# stats "):].split():
        if "=" not in token:
            raise ValueError(f"malformed stats token: {token!r}")
        key, value = token.split("=", 1)
        if not key or key in stats:
            raise ValueError(f"duplicate or empty stats key: {key!r}")
        try:
            stats[key] = int(value)
        except ValueError as exc:
            raise ValueError(f"non-integer stats value for {key!r}: {value!r}") from exc
    if not stats:
        raise ValueError("empty # stats line")
    return stats


def _peak_memory(pid: int, current: int) -> int:
    """Read a process's peak working set (or RSS) in bytes; 0 when unavailable."""
    try:
        import psutil  # type: ignore
        info = psutil.Process(pid).memory_info()
        peak = getattr(info, "peak_wset", None)
        return max(current, int(peak if peak is not None else info.rss))
    except Exception:
        return current


def run_case(probe_exe: str | Path, xml: str | Path, mode: str, end_time: float,
             *, timeout: float = 3600.0) -> dict:
    """Run one fresh ``wireless_probe`` process and return its measured record."""
    if mode not in MODES:
        raise ValueError(f"unsupported mode: {mode!r}")
    if not (isinstance(end_time, (int, float)) and end_time > 0):
        raise ValueError(f"invalid end_time: {end_time!r}")
    env = clean_env()
    env["LS_WIRELESS_MODE"] = mode
    cmd = [str(probe_exe), str(xml), f"{float(end_time):g}"]
    started = time.perf_counter()
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            text=True, env=env, **no_window())
    peak = 0
    timed_out = False
    while proc.poll() is None:
        peak = _peak_memory(proc.pid, peak)
        if time.perf_counter() - started > timeout:
            timed_out = True
            proc.kill()
            break
        time.sleep(POLL_SECONDS)
    stdout, stderr = proc.communicate()
    wall = time.perf_counter() - started
    if timed_out:
        raise TimeoutError(f"wireless_probe timed out after {timeout}s: {cmd}")
    if proc.returncode != 0:
        raise RuntimeError(f"wireless_probe failed ({proc.returncode}): {stderr[-500:]}")
    rows = analysis.parse_probe_table(stdout)
    record = {
        "mode": mode,
        "end_time_s": float(end_time),
        "wall_clock_s": wall,
        "peak_memory_bytes": peak,
        "bins": len(rows),
        **aggregate_rows(rows),
    }
    record["stats"] = parse_stats(stdout) if mode == "phy_mac" else None
    return record


def _parse_durations(values: list[str]) -> list[float]:
    out: list[float] = []
    for raw in values:
        for part in raw.split(","):
            part = part.strip()
            if not part:
                continue
            value = float(part)
            if not (value > 0 and value == value):
                raise ValueError(f"invalid duration: {part!r}")
            out.append(value)
    if not out:
        raise ValueError("at least one duration is required")
    return out


def main(argv: list[str] | None = None) -> int:
    """CLI entry point; writes ``summary.json`` and prints a compact JSON summary."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True, help="decoded network XML")
    parser.add_argument("--out-dir", required=True)
    parser.add_argument("--probe-exe", default=str(DEFAULT_PROBE))
    parser.add_argument("--modes", default=",".join(MODES))
    parser.add_argument("--durations", nargs="+", default=[",".join(f"{v:g}" for v in DURATIONS)])
    parser.add_argument("--timeout", type=float, default=3600.0)
    args = parser.parse_args(argv)
    out = Path(args.out_dir)
    out.mkdir(parents=True, exist_ok=False)
    probe = Path(args.probe_exe)
    base = Path(args.base)
    if not probe.is_file():
        raise FileNotFoundError(f"probe executable missing: {probe}")
    if not base.is_file():
        raise FileNotFoundError(f"network XML missing: {base}")
    modes = [m.strip() for m in args.modes.split(",") if m.strip()]
    for mode in modes:
        if mode not in MODES:
            raise ValueError(f"unsupported mode: {mode!r}")
    durations = _parse_durations(args.durations)
    summary = {
        "schema": PERF_SCHEMA,
        "parameters": {
            "net": str(base.resolve()),
            "net_sha256": probe_sha256(base),
            "probe_exe": str(probe.resolve()),
            "probe_sha256": probe_sha256(probe),
            "modes": modes,
            "durations_s": durations,
            "platform": platform.platform(),
            "python": platform.python_version(),
            "poll_seconds": POLL_SECONDS,
        },
        "cases": [],
    }
    for mode in modes:
        for end_time in durations:
            case = run_case(probe, base, mode, end_time, timeout=args.timeout)
            summary["cases"].append(case)
            (out / "summary.json").write_text(
                json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
            print(json.dumps(case, ensure_ascii=False), flush=True)
    print(json.dumps({"written": str(out / "summary.json"), "cases": len(summary["cases"])}),
          flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
