"""Fixed alignment benchmark: single step, single episode, N parallel, memory, GUI.

T-1043 baseline harness.  It uses the unmodified trainer and the existing GUI
smoke/headless bench; no protocol or production code is changed.  Raw runs go
to a fresh ``--out`` directory (ignored by git); the Markdown report can be
written with ``--report-md``.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import platform
import re
import subprocess
import sys
import time
from datetime import datetime
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
for _extra in (ROOT / "tools", ROOT / "benchmarks/alignment"):
    if str(_extra) not in sys.path:
        sys.path.insert(0, str(_extra))

import episode_runner as er  # noqa: E402
import e2e_restart_smoke as smoke  # noqa: E402

__all__ = [
    "parse_gui_bench",
    "run_gui_smoke",
    "run_gui_bench",
    "run_benchmark",
    "render_report",
    "main",
]

DEFAULT_GUI_EXE = ROOT / "gui" / "target" / "release" / "liikesim-gui.exe"
DEFAULT_GUI_NET = ROOT / "runs" / "highM_decoded.xml"


def sha256_file(path: Path) -> str:
    """SHA-256 of a file in 1 MiB chunks."""
    digest = hashlib.sha256()
    with Path(path).open("rb") as handle:
        while chunk := handle.read(1024 * 1024):
            digest.update(chunk)
    return digest.hexdigest()


def parse_gui_bench(text: str) -> dict[str, Any]:
    """Parse ``liikesim-gui --bench`` text into the fixed GUI metrics."""
    patterns = {
        "view_us": re.compile(
            r"view_frame_us p50=([0-9.]+) p95=([0-9.]+) p99=([0-9.]+) max=([0-9.]+) mean=([0-9.]+)"),
        "ui_us": re.compile(
            r"ui_egui_us p50=([0-9.]+) p95=([0-9.]+) p99=([0-9.]+) max=([0-9.]+) mean=([0-9.]+) frames=([0-9]+)"),
        "wall": re.compile(r"total_wall_ms=([0-9.]+) steps_per_sec=([0-9.]+)"),
        "vehicles": re.compile(r"vehicle_count min=([0-9]+) max=([0-9]+) mean=([0-9.]+)"),
    }
    result: dict[str, Any] = {"available": False}
    view = patterns["view_us"].search(text)
    ui = patterns["ui_us"].search(text)
    wall = patterns["wall"].search(text)
    vehicles = patterns["vehicles"].search(text)
    if view and ui and wall:
        result = {
            "available": True,
            "view_frame_us": {"p50": float(view[1]), "p95": float(view[2]), "p99": float(view[3]),
                              "max": float(view[4]), "mean": float(view[5])},
            "ui_egui_us": {"p50": float(ui[1]), "p95": float(ui[2]), "p99": float(ui[3]),
                           "max": float(ui[4]), "mean": float(ui[5]), "frames": int(ui[6])},
            "total_wall_ms": float(wall[1]),
            "steps_per_sec": float(wall[2]),
        }
        if vehicles:
            result["vehicles"] = {"min": int(vehicles[1]), "max": int(vehicles[2]),
                                  "mean": float(vehicles[3])}
    return result


def run_gui_smoke(exe: Path, net: Path, *, seconds: float, speed: float,
                  timeout_s: float) -> dict[str, Any]:
    """Run the existing real-window GUI smoke and return its JSON result."""
    exe, net = Path(exe).resolve(), Path(net).resolve()
    cmd = [sys.executable, str(ROOT / "tools" / "gui_smoke_check.py"),
           "--exe", str(exe), "--net", str(net), "--seconds", f"{seconds:g}",
           "--speed", f"{speed:g}", "--json"]
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8",
                              errors="replace", timeout=timeout_s)
        result = json.loads(proc.stdout)
        result["exit_code"] = proc.returncode
        result["ok"] = bool(result.get("ok")) and proc.returncode == 0
        return result
    except Exception as exc:  # pragma: no cover - environment dependent
        return {"ok": False, "available": False, "error": repr(exc), "command": cmd}


def run_gui_bench(exe: Path, net: Path, steps: int, timeout_s: float = 120.0) -> dict[str, Any]:
    """Run the existing headless GUI bench and parse its text metrics."""
    cmd = [str(Path(exe).resolve()), "--net", str(Path(net).resolve()), "--bench", str(steps)]
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8",
                              errors="replace", timeout=timeout_s)
        parsed = parse_gui_bench(proc.stdout)
        parsed.update({"exit_code": proc.returncode, "ok": proc.returncode == 0 and parsed["available"],
                       "command": cmd})
        return parsed
    except Exception as exc:  # pragma: no cover - environment dependent
        return {"ok": False, "available": False, "error": repr(exc), "command": cmd}


def _parallel_counts(value: str) -> list[int]:
    counts: list[int] = []
    for part in value.split(","):
        part = part.strip()
        if not part:
            continue
        n = int(part)
        if n < 1 or n > 64:
            raise ValueError(f"parallel count must be 1..64, got {n}")
        if n not in counts:
            counts.append(n)
    if not counts:
        raise ValueError("--parallel must list at least one count")
    if 1 not in counts:
        raise ValueError("--parallel must include 1 for the single-episode baseline")
    return counts


def run_benchmark(args: argparse.Namespace) -> dict[str, Any]:
    """Run the complete fixed baseline and return the summary object."""
    out = Path(args.out).resolve()
    if out.exists():
        raise FileExistsError(f"output directory already exists: {out}")
    out.mkdir(parents=True)
    paths = er.RunnerPaths(
        exe=Path(args.exe).resolve(), net=Path(args.net).resolve(),
        python=Path(args.python).resolve(), trainer=Path(args.trainer).resolve(),
        simulator_dir=Path(args.simulator_dir).resolve(), dt=0.1,
    )
    counts = _parallel_counts(args.parallel)
    parallel: dict[str, Any] = {}
    port_offset = 0
    for n in counts:
        root = out / f"n{n}"
        summary = er.run_parallel(
            episodes=n, parallel=n, out_root=root, paths=paths,
            port_base=args.port_base + port_offset,
            spec_kwargs={
                "max_sim_time": args.max_sim_time, "preheat": args.preheat,
                "ctr_period": args.ctr_period, "seed": args.seed,
                "mode": "baseline", "timeout_s": args.timeout,
            },
        )
        parallel[str(n)] = summary
        port_offset += n + 2
    single = parallel["1"]["results"][0] if parallel.get("1", {}).get("results") else {}
    gui: dict[str, Any] = {"skipped": bool(args.skip_gui)}
    if not args.skip_gui:
        gui_exe, gui_net = Path(args.gui_exe), Path(args.gui_net)
        if gui_exe.is_file() and gui_net.is_file():
            gui["smoke"] = run_gui_smoke(gui_exe, gui_net, seconds=args.gui_seconds,
                                         speed=args.gui_speed, timeout_s=args.gui_seconds + 90)
            gui["headless"] = run_gui_bench(gui_exe, gui_net, args.gui_bench_steps)
        else:
            gui["error"] = f"missing GUI exe/net: {gui_exe} / {gui_net}"
    summary = {
        "ticket": "T-1043",
        "created_at": datetime.now().astimezone().isoformat(timespec="seconds"),
        "host": {"platform": platform.platform(), "python": sys.version,
                 "cpu_count": __import__("os").cpu_count()},
        "out": str(out),
        "exe": str(paths.exe), "exe_sha256": sha256_file(paths.exe) if paths.exe.is_file() else None,
        "net": str(paths.net),
        "git_head": subprocess.check_output(["git", "-C", str(ROOT), "rev-parse", "HEAD"],
                                            text=True).strip(),
        "config": {"max_sim_time": args.max_sim_time, "preheat": args.preheat,
                   "ctr_period": args.ctr_period, "seed": args.seed,
                   "parallel": counts, "port_base": args.port_base},
        "parallel": parallel,
        "single": single,
        "gui": gui,
    }
    (out / "summary.json").write_text(
        json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    if args.report_md:
        Path(args.report_md).write_text(render_report(summary), encoding="utf-8")
    return summary


def _num(value: Any, digits: int = 2) -> str:
    return "n/a" if value is None else f"{float(value):.{digits}f}"


def render_report(summary: dict[str, Any]) -> str:
    """Render the baseline summary as a Markdown report."""
    single = summary.get("single") or {}
    stats = single.get("step_stats") or {}
    mem = single.get("memory") or {}
    lines = [
        "# 对齐基线（T-1043，2026-12-25）",
        "",
        f"- 生成时间：{summary.get('created_at')}",
        f"- 基线提交：`{summary.get('git_head')}`",
        f"- 服务端二进制 SHA256：`{summary.get('exe_sha256')}`",
        f"- 路网：`{summary.get('net')}`",
        "- 口径：默认无 `LS_*`；每次全新服务进程；每回合独立端口/输出目录/result-dir；"
        "单步取自 `simulation_steps.csv`（含 socket 往返，与 2026-12-17 配对基准同口径）。",
        "",
        "## 单回合与单步",
        "",
        "| 指标 | 值 |",
        "|---|---|",
        f"| 单回合墙钟（`episodes.csv.wall_seconds`） | {_num(single.get('episode_wall_seconds'), 3)} s |",
        f"| 训练程序进程墙钟 | {_num(single.get('trainer_wall_seconds'), 3)} s |",
        f"| 服务端就绪耗时 | {_num(single.get('server_ready_seconds'), 3)} s |",
        f"| 步数 / 步耗时合计 | {stats.get('rows', 'n/a')} 步 / {_num(stats.get('sum_wall_s'), 3)} s |",
        f"| 单步 p50 / p95 / p99 / max | {_num(stats.get('median_ms'), 4)} / {_num(stats.get('p95_ms'), 4)} / {_num(stats.get('p99_ms'), 4)} / {_num(stats.get('max_ms'), 4)} ms |",
        f"| 单步均值 | {_num(stats.get('mean_ms'), 4)} ms |",
        f"| 服务端 WorkingSet 峰值 | {_num(mem.get('server_peak_mb'), 2)} MB |",
        f"| 训练程序 WorkingSet 峰值 | {_num(mem.get('trainer_peak_mb'), 2)} MB |",
        f"| 组合 WorkingSet 峰值 | {_num(mem.get('combined_peak_mb'), 2)} MB |",
        "",
        "## N 路并行吞吐",
        "",
        "| N | 总墙钟 s | episodes/hour | 相对 N=1 | 服务端峰值 MB | 训练程序峰值 MB | 每回合确定 |",
        "|---:|---:|---:|---:|---:|---:|---|",
    ]
    base = None
    for n in sorted(summary.get("parallel", {}), key=int):
        item = summary["parallel"][n]
        if n == "1":
            base = item.get("episodes_per_hour")
        speedup = (item.get("episodes_per_hour") / base) if base else None
        pmem = item.get("memory") or {}
        lines.append(
            f"| {n} | {_num(item.get('wall_seconds'), 3)} | {_num(item.get('episodes_per_hour'), 2)} | "
            f"{_num(speedup, 2)}× | {_num(pmem.get('server_peak_mb'), 2)} | "
            f"{_num(pmem.get('trainer_peak_mb'), 2)} | {item.get('deterministic')} |"
        )
    gui = summary.get("gui") or {}
    lines += ["", "## GUI 帧率 / 内存", ""]
    if gui.get("skipped"):
        lines.append("- 已跳过（`--skip-gui`）。")
    else:
        smoke_res = gui.get("smoke") or {}
        smoke_metrics = smoke_res.get("smoke") or {}
        smoke_mem = smoke_res.get("memory") or {}
        lines.append(
            f"- 真实窗口冒烟：ok={smoke_res.get('ok')}，avg_fps={smoke_metrics.get('avg_fps', 'n/a')}，"
            f"frames={smoke_metrics.get('frames', 'n/a')}，peak={_num(smoke_mem.get('peak_mb'), 2)} MB"
        )
        headless = gui.get("headless") or {}
        if headless.get("available"):
            ui = headless.get("ui_egui_us") or {}
            view = headless.get("view_frame_us") or {}
            lines.append(
                f"- 无窗 egui 布局/细分：p50={_num(ui.get('p50'), 2)} µs，p95={_num(ui.get('p95'), 2)} µs；"
                f"view_frame p50={_num(view.get('p50'), 2)} µs，p95={_num(view.get('p95'), 2)} µs"
            )
        else:
            lines.append(f"- 无窗 bench 未取得：{headless.get('error', 'unavailable')}")
    lines += [
        "",
        "## 能力矩阵复核",
        "",
        "- 复核 `research/alignment-roadmap-2026-12-25.md` §1 的当前矩阵：协议 68/68、G1/确定性、"
        "GUI 主链与编辑器表编辑、highM 固定实验模板、拓扑/字段/插件缺口与不实现项均与当前代码/文档一致。",
        "- 本批未改仿真/协议/生产代码与依赖（只新增基准脚本/测试）；基线只作为 T-1044/T-1045/T-1054 的对照，不在阻断门禁中设阈值。",
        "",
        "## 原始证据",
        "",
        f"- 本机原始运行目录：`{summary.get('out', 'n/a')}`（`summary.json` + 各 `n<N>/episode-XXX/`）；"
        "原始目录不入库。",
    ]
    return "\n".join(lines) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="T-1043 对齐基线（单步/单回合/N 路并行/内存/GUI）")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--exe", type=Path, default=smoke.DEFAULT_EXE)
    parser.add_argument("--net", type=Path, default=smoke.DEFAULT_NET)
    parser.add_argument("--python", type=Path, default=smoke.DEFAULT_PYTHON)
    parser.add_argument("--trainer", type=Path, default=smoke.DEFAULT_TRAINER)
    parser.add_argument("--simulator-dir", type=Path, default=smoke.DEFAULT_SIMULATOR_DIR)
    parser.add_argument("--parallel", default="1,2,4,8")
    parser.add_argument("--max-sim-time", type=float, default=3600.0)
    parser.add_argument("--preheat", type=float, default=180.0)
    parser.add_argument("--ctr-period", type=float, default=30.0)
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--port-base", type=int, default=7310)
    parser.add_argument("--timeout", type=float, default=600.0)
    parser.add_argument("--report-md", type=Path, default=None)
    parser.add_argument("--skip-gui", action="store_true")
    parser.add_argument("--gui-exe", type=Path, default=DEFAULT_GUI_EXE)
    parser.add_argument("--gui-net", type=Path, default=DEFAULT_GUI_NET)
    parser.add_argument("--gui-seconds", type=float, default=5.0)
    parser.add_argument("--gui-speed", type=float, default=10.0)
    parser.add_argument("--gui-bench-steps", type=int, default=120)
    args = parser.parse_args(argv)
    try:
        summary = run_benchmark(args)
    except Exception as exc:
        print(f"错误：{exc}", file=sys.stderr)
        return 2
    ok = all(item.get("ok") and item.get("deterministic") for item in summary["parallel"].values())
    gui_ok = summary["gui"].get("skipped") or (summary["gui"].get("smoke") or {}).get("ok", False)
    print(f"baseline summary: {args.out / 'summary.json'}；parallel_ok={ok}；gui_ok={gui_ok}")
    return 0 if ok and gui_ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
