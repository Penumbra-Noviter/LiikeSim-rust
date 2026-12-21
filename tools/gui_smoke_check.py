#!/usr/bin/env python3
"""GUI 窗口冒烟自动检查器（批次 158 / T-914B / TD-228, TD-229）。

启动 `liikesim-gui --smoke-seconds ...`，解析 `[smoke]` 摘要行，并在 Windows 下用
psapi 的 `GetProcessMemoryInfo` 周期采样 WorkingSet。判定：
  - 进程 exit 0 且输出 `[smoke]` 行；
  - frames / accepted_frames / sim_time > 0，avg_fps >= --min-fps；
  - Windows 下峰值 WorkingSet <= --max-working-set-mb，波动（peak - min）<= --max-growth-mb；
    内存样本跳过启动预热（--warmup-seconds，默认 2 s）后判定，避免把首次分配窗口/字体纹理算作增长。
非 Windows 或采样全失败时内存检查显式记为 skipped（不伪造通过数）。

`--archive <zip>`（批次 163 / T-919A）：把 GUI 发布包解压到临时干净目录（拒绝路径穿越条目），
定位包内 `liikesim-gui.exe` 与 `sample/*.xml` 后以解压目录为 CWD 跑同一条窗口冒烟判定。

只使用 Python 标准库；`--self-check` 用合成数据自检解析、判定与归档路径解析逻辑，不启动 GUI。
"""

from __future__ import annotations

import argparse
import ctypes
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import zipfile
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from _spawn import no_window


SMOKE_PREFIX = "[smoke]"
SMOKE_RE = re.compile(r"\[smoke\]\s*(.*)")
KV_RE = re.compile(r"([A-Za-z_][A-Za-z0-9_]*)=([^\s]+)")
INT_KEYS = ("frames", "accepted_frames", "vehicles")
FLOAT_KEYS = ("seconds", "avg_fps", "sim_time", "speed")
REQUIRED_KEYS = INT_KEYS + FLOAT_KEYS


def parse_smoke_line(line: str) -> dict[str, Any] | None:
    """解析 `[smoke] seconds=... frames=...` 行；不是冒烟行返回 None。"""
    m = SMOKE_RE.search(line)
    if not m:
        return None
    out: dict[str, Any] = {}
    for key, raw in KV_RE.findall(m.group(1)):
        if key in INT_KEYS:
            try:
                out[key] = int(raw)
            except ValueError:
                return None
        elif key in FLOAT_KEYS:
            try:
                out[key] = float(raw.rstrip("x"))
            except ValueError:
                return None
        else:
            out[key] = raw
    return out if out else None


def _check(checks: list[dict[str, Any]], name: str, ok: bool, actual: Any, expected: str) -> None:
    checks.append({"name": name, "ok": bool(ok), "actual": actual, "expected": expected})


def evaluate(
    exit_code: int,
    stdout_lines: list[str],
    memory_samples_mb: list[float],
    *,
    min_fps: float = 5.0,
    max_working_set_mb: float = 600.0,
    max_growth_mb: float = 80.0,
    memory_available: bool = True,
) -> dict[str, Any]:
    """纯判定逻辑（不触碰进程/系统），便于 `--self-check` 与单元测试。"""
    checks: list[dict[str, Any]] = []
    smoke = None
    smoke_line = ""
    for line in stdout_lines:
        parsed = parse_smoke_line(line)
        if parsed is not None:
            smoke = parsed
            smoke_line = line.strip()

    _check(checks, "exit_code", exit_code == 0, exit_code, "== 0")
    _check(checks, "smoke_line", smoke is not None, smoke_line or None, "存在 [smoke] 行")
    if smoke is not None:
        missing = [k for k in REQUIRED_KEYS if k not in smoke]
        _check(checks, "smoke_fields", not missing, missing or "all", "包含全部冒烟字段")
        if not missing:
            _check(checks, "frames_positive", smoke["frames"] > 0, smoke["frames"], "> 0")
            _check(
                checks,
                "accepted_frames_positive",
                smoke["accepted_frames"] > 0,
                smoke["accepted_frames"],
                "> 0",
            )
            _check(checks, "sim_time_positive", smoke["sim_time"] > 0, smoke["sim_time"], "> 0")
            _check(
                checks,
                "avg_fps",
                smoke["avg_fps"] >= min_fps,
                smoke["avg_fps"],
                f">= {min_fps:g}",
            )
    else:
        for name in ("smoke_fields", "frames_positive", "accepted_frames_positive", "sim_time_positive", "avg_fps"):
            _check(checks, name, False, None, "存在 [smoke] 行后判定")

    memory_summary: dict[str, Any] = {
        "available": memory_available,
        "samples": len(memory_samples_mb),
        "skipped": False,
    }
    if not memory_available or not memory_samples_mb:
        memory_summary["skipped"] = True
        memory_summary["reason"] = "non-Windows 或未采到 WorkingSet 样本"
    else:
        peak = max(memory_samples_mb)
        low = min(memory_samples_mb)
        growth = peak - low
        memory_summary.update(
            {
                "first_mb": round(memory_samples_mb[0], 2),
                "min_mb": round(low, 2),
                "peak_mb": round(peak, 2),
                "growth_mb": round(growth, 2),
            }
        )
        _check(
            checks,
            "working_set_peak",
            peak <= max_working_set_mb,
            round(peak, 2),
            f"<= {max_working_set_mb:g} MB",
        )
        _check(
            checks,
            "working_set_growth",
            growth <= max_growth_mb,
            round(growth, 2),
            f"<= {max_growth_mb:g} MB",
        )

    return {
        "ok": all(c["ok"] for c in checks),
        "checks": checks,
        "smoke": smoke,
        "smoke_line": smoke_line,
        "memory": memory_summary,
    }


# ---- Windows WorkingSet 采样（ctypes，无第三方依赖） ----

if sys.platform == "win32":
    from ctypes import wintypes

    PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
    PROCESS_VM_READ = 0x0010

    class _PROCESS_MEMORY_COUNTERS(ctypes.Structure):
        _fields_ = [
            ("cb", wintypes.DWORD),
            ("PageFaultCount", wintypes.DWORD),
            ("PeakWorkingSetSize", ctypes.c_size_t),
            ("WorkingSetSize", ctypes.c_size_t),
            ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
            ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
            ("PagefileUsage", ctypes.c_size_t),
            ("PeakPagefileUsage", ctypes.c_size_t),
        ]

    _psapi = ctypes.WinDLL("psapi")
    _kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    _psapi.GetProcessMemoryInfo.argtypes = [
        wintypes.HANDLE,
        ctypes.POINTER(_PROCESS_MEMORY_COUNTERS),
        wintypes.DWORD,
    ]
    _psapi.GetProcessMemoryInfo.restype = wintypes.BOOL
    _kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    _kernel32.OpenProcess.restype = wintypes.HANDLE
    _kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
    _kernel32.CloseHandle.restype = wintypes.BOOL


def sample_working_set_mb(pid: int) -> float | None:
    """返回进程 WorkingSet 的 MB 值；非 Windows 或失败返回 None。"""
    if sys.platform != "win32":
        return None
    handle = _kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, False, pid)
    if not handle:
        return None
    try:
        counters = _PROCESS_MEMORY_COUNTERS()
        counters.cb = ctypes.sizeof(counters)
        ok = _psapi.GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.cb)
        if not ok:
            return None
        return counters.WorkingSetSize / (1024.0 * 1024.0)
    finally:
        _kernel32.CloseHandle(handle)


def _kill_tree(proc: subprocess.Popen[str]) -> None:
    if sys.platform == "win32":
        subprocess.run(
            ["taskkill", "/F", "/T", "/PID", str(proc.pid)],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=False,
            **no_window(),
        )
    else:
        proc.kill()


def safe_extract_zip(archive: Path, dest: Path) -> str | None:
    """把发布包 zip 安全解压到 dest；拒绝路径穿越/绝对路径/坏 zip。成功返回 None，否则错误串。"""
    try:
        with zipfile.ZipFile(archive) as zf:
            infos = zf.infolist()
            root = dest.resolve()
            for info in infos:
                name = info.filename.replace("\\", "/")
                parts = [p for p in name.split("/") if p]
                if (
                    not parts
                    or name.startswith("/")
                    or ":" in parts[0]
                    or any(p == ".." for p in parts)
                ):
                    return f"归档条目路径不安全: {info.filename!r}"
                target = (root / name).resolve()
                if target != root and not target.is_relative_to(root):
                    return f"归档条目越出解压目录: {info.filename!r}"
            zf.extractall(root)
    except (zipfile.BadZipFile, OSError) as exc:
        return f"归档无法解压: {exc}"
    return None


def resolve_archive_targets(root: Path, net: Path | None = None) -> tuple[Path, Path]:
    """定位解压后的 GUI 可执行文件与样例路网；缺失/多个候选均报 ValueError。"""
    exes = sorted(p for p in root.rglob("liikesim-gui.exe") if p.is_file())
    if len(exes) != 1:
        raise ValueError(f"归档内应恰有一个 liikesim-gui.exe，实际 {len(exes)} 个")
    if net is not None:
        return exes[0], net
    samples = sorted(
        p for p in root.rglob("*.xml") if p.is_file() and p.parent.name == "sample"
    )
    if len(samples) != 1:
        raise ValueError(f"归档内应恰有一个 sample/*.xml 样例路网，实际 {len(samples)} 个")
    return exes[0], samples[0]


def run_gui(
    exe: Path,
    net: Path,
    *,
    seconds: float,
    speed: float,
    dt: float | None,
    min_fps: float,
    max_working_set_mb: float,
    max_growth_mb: float,
    sample_ms: int,
    warmup_seconds: float,
    timeout_s: float,
    echo: bool,
    cwd: Path | None = None,
) -> dict[str, Any]:
    cmd = [str(exe), "--net", str(net), "--smoke-seconds", f"{seconds:g}", "--smoke-speed", f"{speed:g}"]
    if dt is not None:
        cmd += ["--dt", f"{dt:g}"]
    lines: list[str] = []
    started = time.monotonic()
    proc = subprocess.Popen(
        cmd,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
        bufsize=1,
        cwd=str(cwd) if cwd is not None else None,
        **no_window(),
    )

    def _reader() -> None:
        assert proc.stdout is not None
        for line in proc.stdout:
            lines.append(line.rstrip("\r\n"))
            if echo:
                print(line, end="")

    reader = threading.Thread(target=_reader, daemon=True)
    reader.start()

    samples: list[tuple[float, float]] = []
    timed_out = False
    while proc.poll() is None:
        now = time.monotonic()
        if now - started > timeout_s:
            timed_out = True
            _kill_tree(proc)
            break
        mb = sample_working_set_mb(proc.pid)
        if mb is not None:
            samples.append((now - started, mb))
        time.sleep(max(sample_ms, 10) / 1000.0)
    try:
        exit_code = proc.wait(timeout=10)
    except subprocess.TimeoutExpired:
        _kill_tree(proc)
        exit_code = proc.wait()
    reader.join(timeout=5)
    elapsed_s = time.monotonic() - started

    # 去掉进程启动/窗口初始化阶段（egui 字体纹理与首帧分配）后，剩下的样本才用于内存判定。
    steady = [mb for (t, mb) in samples if t >= warmup_seconds]
    if not steady:
        steady = [mb for (_, mb) in samples]
    memory_available = sys.platform == "win32" and bool(steady)
    result = evaluate(
        exit_code,
        lines,
        steady,
        min_fps=min_fps,
        max_working_set_mb=max_working_set_mb,
        max_growth_mb=max_growth_mb,
        memory_available=memory_available,
    )
    result.update(
        {
            "command": cmd,
            "exit_code": exit_code,
            "elapsed_s": round(elapsed_s, 2),
            "timed_out": timed_out,
            "platform": sys.platform,
            "memory_warmup_s": warmup_seconds,
            "memory_samples_total": len(samples),
        }
    )
    if timed_out:
        result["ok"] = False
        result["checks"].append(
            {"name": "timeout", "ok": False, "actual": round(elapsed_s, 2), "expected": f"<= {timeout_s:g} s"}
        )
    return result


def print_human(result: dict[str, Any]) -> None:
    print("== GUI 窗口冒烟检查 ==")
    if result.get("archive"):
        print("archive:", result["archive"])
        print("extracted_exe:", result.get("extracted_exe"))
        print("extracted_net:", result.get("extracted_net"))
    if result.get("command"):
        print("command:", " ".join(result["command"]))
    print(
        f"exit_code={result['exit_code']} elapsed_s={result['elapsed_s']} "
        f"timed_out={result['timed_out']} platform={result['platform']}"
    )
    if result.get("smoke_line"):
        print("smoke_line:", result["smoke_line"])
    mem = result["memory"]
    if mem.get("skipped"):
        print(f"memory: skipped ({mem.get('reason')})")
    else:
        print(
            f"working_set_mb: first={mem['first_mb']} min={mem['min_mb']} "
            f"peak={mem['peak_mb']} growth={mem['growth_mb']} samples={mem['samples']}"
        )
    for c in result["checks"]:
        mark = "PASS" if c["ok"] else "FAIL"
        print(f"[{mark}] {c['name']}: {c['actual']}（期望 {c['expected']}）")
    print("== 结论：" + ("PASS ==" if result["ok"] else "FAIL =="))


def self_check() -> int:
    good_line = (
        "[smoke] seconds=8.02 frames=519 avg_fps=64.7 accepted_frames=259 "
        "sim_time=25.8 vehicles=13 speed=4.00x"
    )
    parsed = parse_smoke_line(good_line)
    checks: list[tuple[str, bool]] = []
    checks.append(("parse_keys", parsed is not None and parsed["frames"] == 519 and parsed["speed"] == 4.0))
    checks.append(("parse_int_float", parsed is not None and isinstance(parsed["vehicles"], int)))

    ok = evaluate(0, ["liikesim-gui 0.1.0：打开路网", good_line], [110.0, 111.2, 111.6])
    checks.append(("good_passes", ok["ok"]))

    bad_exit = evaluate(1, [good_line], [110.0])
    checks.append(("bad_exit_fails", not bad_exit["ok"]))

    no_smoke = evaluate(0, ["no summary here"], [110.0])
    checks.append(("missing_smoke_fails", not no_smoke["ok"]))

    low_fps_line = good_line.replace("avg_fps=64.7", "avg_fps=0.5")
    low_fps = evaluate(0, [low_fps_line], [110.0], min_fps=5.0)
    checks.append(("low_fps_fails", not low_fps["ok"]))

    too_big = evaluate(0, [good_line], [100.0, 700.0], max_working_set_mb=600.0)
    checks.append(("memory_peak_fails", not too_big["ok"]))

    grow = evaluate(0, [good_line], [100.0, 250.0], max_working_set_mb=600.0, max_growth_mb=80.0)
    checks.append(("memory_growth_fails", not grow["ok"]))

    skipped = evaluate(0, [good_line], [], memory_available=False)
    checks.append(("memory_skip_still_passes_other_checks", skipped["ok"] and skipped["memory"]["skipped"]))

    bad_parse = parse_smoke_line("[smoke] frames=abc")
    checks.append(("bad_int_rejected", bad_parse is None))

    with tempfile.TemporaryDirectory(prefix="gui-smoke-selfcheck-") as tmp:
        tmp_path = Path(tmp)
        good_zip = tmp_path / "good.zip"
        with zipfile.ZipFile(good_zip, "w") as zf:
            zf.writestr("pkg/liikesim-gui.exe", b"MZ")
            zf.writestr("pkg/sample/net.xml", b"<root/>")
        good_dir = tmp_path / "good"
        good_dir.mkdir()
        extracted = safe_extract_zip(good_zip, good_dir)
        checks.append(("archive_extract_ok", extracted is None))
        try:
            exe, net = resolve_archive_targets(good_dir)
            checks.append(
                (
                    "archive_targets_resolved",
                    exe.name == "liikesim-gui.exe" and net.name == "net.xml" and net.parent.name == "sample",
                )
            )
        except ValueError:
            checks.append(("archive_targets_resolved", False))

        traversal_zip = tmp_path / "traversal.zip"
        with zipfile.ZipFile(traversal_zip, "w") as zf:
            zf.writestr("../escape.txt", "x")
        traversal_dir = tmp_path / "traversal"
        traversal_dir.mkdir()
        checks.append(("archive_traversal_rejected", safe_extract_zip(traversal_zip, traversal_dir) is not None))

        abs_zip = tmp_path / "absolute.zip"
        with zipfile.ZipFile(abs_zip, "w") as zf:
            zf.writestr("/abs.txt", "x")
        abs_dir = tmp_path / "absolute"
        abs_dir.mkdir()
        checks.append(("archive_absolute_rejected", safe_extract_zip(abs_zip, abs_dir) is not None))

        drive_zip = tmp_path / "drive.zip"
        with zipfile.ZipFile(drive_zip, "w") as zf:
            zf.writestr("C:/abs.txt", "x")
        drive_dir = tmp_path / "drive"
        drive_dir.mkdir()
        checks.append(("archive_drive_rejected", safe_extract_zip(drive_zip, drive_dir) is not None))

        bad_zip = tmp_path / "bad.zip"
        bad_zip.write_bytes(b"not a zip archive")
        bad_dir = tmp_path / "bad"
        bad_dir.mkdir()
        checks.append(("archive_bad_zip_rejected", safe_extract_zip(bad_zip, bad_dir) is not None))

        missing_zip = tmp_path / "missing.zip"
        with zipfile.ZipFile(missing_zip, "w") as zf:
            zf.writestr("pkg/sample/net.xml", b"<root/>")
        missing_dir = tmp_path / "missing"
        missing_dir.mkdir()
        missing_err = safe_extract_zip(missing_zip, missing_dir)
        missing_rejected = False
        if missing_err is None:
            try:
                resolve_archive_targets(missing_dir)
            except ValueError:
                missing_rejected = True
        checks.append(("archive_missing_exe_rejected", missing_rejected))

    passed = sum(1 for _, ok_ in checks if ok_)
    for name, ok_ in checks:
        print(f"[{'OK' if ok_ else 'FAIL'}] {name}")
    print(f"gui_smoke_check self-check: {passed}/{len(checks)}")
    return 0 if passed == len(checks) else 1


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="GUI 窗口冒烟自动检查（[smoke] + WorkingSet）")
    ap.add_argument("--exe", type=Path, help="liikesim-gui 可执行文件路径")
    ap.add_argument("--net", type=Path, help="路网 XML 路径（--archive 时可选：覆盖包内样例）")
    ap.add_argument(
        "--archive",
        type=Path,
        help="GUI 发布包 zip：解压到临时干净目录后定位包内 exe 与 sample/*.xml 跑窗口冒烟",
    )
    ap.add_argument("--seconds", type=float, default=8.0, help="冒烟秒数（默认 8）")
    ap.add_argument("--speed", type=float, default=4.0, help="冒烟速度倍率（默认 4）")
    ap.add_argument("--dt", type=float, default=None, help="可选仿真步长")
    ap.add_argument("--min-fps", type=float, default=5.0, help="avg_fps 下限（默认 5）")
    ap.add_argument("--max-working-set-mb", type=float, default=600.0, help="峰值 WorkingSet 上限（默认 600 MB）")
    ap.add_argument("--max-growth-mb", type=float, default=80.0, help="WorkingSet 波动上限（默认 80 MB）")
    ap.add_argument("--sample-ms", type=int, default=200, help="内存采样间隔毫秒（默认 200）")
    ap.add_argument("--warmup-seconds", type=float, default=2.0, help="内存判定跳过的启动预热秒数（默认 2）")
    ap.add_argument("--timeout", type=float, default=None, help="总超时秒数（默认 seconds+60）")
    ap.add_argument("--json", action="store_true", help="只输出 JSON 结果")
    ap.add_argument("--verbose", action="store_true", help="实时回显 GUI 输出")
    ap.add_argument("--self-check", action="store_true", help="只跑纯逻辑自检，不启动 GUI")
    args = ap.parse_args(argv)

    if args.self_check:
        return self_check()
    if args.archive:
        if args.exe:
            ap.error("--archive 与 --exe 不能同时使用（包内 exe 自动定位）")
        if not args.archive.is_file():
            print(f"错误：找不到发布包 {args.archive}", file=sys.stderr)
            return 2
    else:
        if not args.exe or not args.net:
            ap.error("--exe 与 --net 必填（或使用 --archive / --self-check）")
        if not args.exe.is_file():
            print(f"错误：找不到可执行文件 {args.exe}", file=sys.stderr)
            return 2
        if not args.net.is_file():
            print(f"错误：找不到路网文件 {args.net}", file=sys.stderr)
            return 2
    if args.net is not None and not args.net.is_file():
        print(f"错误：找不到路网文件 {args.net}", file=sys.stderr)
        return 2
    if not (args.seconds > 0 and args.speed > 0 and args.min_fps >= 0):
        ap.error("--seconds/--speed 须 > 0，--min-fps 须 >= 0")
    timeout_s = args.timeout if args.timeout is not None else args.seconds + 60.0
    if args.archive:
        with tempfile.TemporaryDirectory(prefix="liikesim-gui-archive-") as tmp:
            root = Path(tmp) / "unpacked"
            root.mkdir()
            extract_err = safe_extract_zip(args.archive, root)
            if extract_err is not None:
                print(f"错误：{extract_err}", file=sys.stderr)
                return 2
            try:
                override_net = args.net.resolve() if args.net is not None else None
                exe, net = resolve_archive_targets(root, override_net)
            except ValueError as exc:
                print(f"错误：{exc}", file=sys.stderr)
                return 2
            result = run_gui(
                exe,
                net,
                seconds=args.seconds,
                speed=args.speed,
                dt=args.dt,
                min_fps=args.min_fps,
                max_working_set_mb=args.max_working_set_mb,
                max_growth_mb=args.max_growth_mb,
                sample_ms=args.sample_ms,
                warmup_seconds=args.warmup_seconds,
                timeout_s=timeout_s,
                echo=(args.verbose and not args.json),
                cwd=exe.parent,
            )
            result.update(
                {
                    "archive": str(args.archive),
                    "extracted_exe": str(exe),
                    "extracted_net": str(net),
                }
            )
    else:
        result = run_gui(
            args.exe,
            args.net,
            seconds=args.seconds,
            speed=args.speed,
            dt=args.dt,
            min_fps=args.min_fps,
            max_working_set_mb=args.max_working_set_mb,
            max_growth_mb=args.max_growth_mb,
            sample_ms=args.sample_ms,
            warmup_seconds=args.warmup_seconds,
            timeout_s=timeout_s,
            echo=(args.verbose and not args.json),
        )
    if args.json:
        print(json.dumps(result, ensure_ascii=False, indent=2))
    else:
        print_human(result)
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())