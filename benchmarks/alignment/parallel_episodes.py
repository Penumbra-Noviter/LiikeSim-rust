"""Parallel episode training runner and throughput acceptance (T-1045).

The runner launches ``--episodes`` independent episodes with at most
``--parallel`` concurrent workers.  Every episode owns a fresh server, port,
result directory and trainer output; the unmodified trainer entry point is
used.  Results are aggregated into ``summary.json`` and ``episodes.csv``.
"""
from __future__ import annotations

import argparse
import csv
import json
import subprocess
import sys
from datetime import datetime
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
for _extra in (ROOT / "tools", ROOT / "benchmarks/alignment", ROOT / "benchmarks/vsl"):
    if str(_extra) not in sys.path:
        sys.path.insert(0, str(_extra))

import episode_runner as er  # noqa: E402
import e2e_restart_smoke as smoke  # noqa: E402
import run_contract as rc  # noqa: E402

__all__ = [
    "build_parser",
    "validate_args",
    "write_episode_table",
    "render_report",
    "run_runner",
    "main",
]

EPISODE_COLUMNS = [
    "index", "port", "ok", "episode_wall_seconds", "trainer_wall_seconds",
    "mean_reward", "stop_event_count_sum", "step_sum_s", "step_p50_ms",
    "server_peak_mb", "trainer_peak_mb", "error",
]


def build_parser() -> argparse.ArgumentParser:
    """CLI parser for the parallel episode runner."""
    parser = argparse.ArgumentParser(
        description="T-1045 并行 episode 训练 runner（多端口/多实例/聚合/失败清理/确定性）")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--episodes", type=int, default=4)
    parser.add_argument("--parallel", type=int, default=4)
    parser.add_argument("--port-base", type=int, default=7410)
    parser.add_argument("--mode", choices=("baseline", "fixed", "train"), default="baseline")
    parser.add_argument("--fixed-speed", type=float, default=108.0)
    parser.add_argument("--max-sim-time", type=float, default=3600.0)
    parser.add_argument("--preheat", type=float, default=180.0)
    parser.add_argument("--ctr-period", type=float, default=30.0)
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--timeout", type=float, default=600.0)
    parser.add_argument("--exe", type=Path, default=smoke.DEFAULT_EXE)
    parser.add_argument("--net", type=Path, default=smoke.DEFAULT_NET)
    parser.add_argument("--python", type=Path, default=smoke.DEFAULT_PYTHON)
    parser.add_argument("--trainer", type=Path, default=smoke.DEFAULT_TRAINER)
    parser.add_argument("--simulator-dir", type=Path, default=smoke.DEFAULT_SIMULATOR_DIR)
    parser.add_argument("--allow-nondeterministic", action="store_true",
                        help="allow differing episode results (for diagnostics only)")
    parser.add_argument("--report-md", type=Path, default=None)
    return parser


def validate_args(args: argparse.Namespace) -> None:
    """Reject impossible episode/worker/port combinations before spawning."""
    if args.episodes < 1:
        raise ValueError("episodes must be >= 1")
    if args.parallel < 1 or args.parallel > args.episodes:
        raise ValueError("parallel must be in 1..episodes")
    if args.port_base < 1 or args.port_base + args.episodes - 1 > 65535:
        raise ValueError("port range exceeds 1..65535")


def write_episode_table(summary: dict[str, Any], path: Path) -> None:
    """Write one aggregate CSV row per attempted episode."""
    with Path(path).open("w", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=EPISODE_COLUMNS)
        writer.writeheader()
        for item in summary.get("results", []):
            stats = item.get("step_stats") or {}
            memory = item.get("memory") or {}
            writer.writerow({
                "index": item.get("index"),
                "port": item.get("port"),
                "ok": item.get("ok"),
                "episode_wall_seconds": item.get("episode_wall_seconds"),
                "trainer_wall_seconds": item.get("trainer_wall_seconds"),
                "mean_reward": item.get("mean_reward"),
                "stop_event_count_sum": item.get("stop_event_count_sum"),
                "step_sum_s": stats.get("sum_wall_s"),
                "step_p50_ms": stats.get("median_ms"),
                "server_peak_mb": memory.get("server_peak_mb"),
                "trainer_peak_mb": memory.get("trainer_peak_mb"),
                "error": item.get("error", ""),
            })


def render_report(summary: dict[str, Any]) -> str:
    """Render the throughput acceptance summary as Markdown."""
    cfg = summary.get("config", {})
    lines = [
        "# 并行 episode 吞吐验收（T-1045，2026-12-25）",
        "",
        f"- 生成时间：{summary.get('created_at')}",
        f"- 提交：`{summary.get('git_head')}`",
        f"- 模式：`{cfg.get('mode')}`；episodes={cfg.get('episodes')}；parallel={cfg.get('parallel')}；"
        f"max_sim_time={cfg.get('max_sim_time')}；seed={cfg.get('seed')}",
        f"- 总墙钟：{summary.get('wall_seconds')} s；吞吐：{summary.get('episodes_per_hour')} episodes/hour；"
        f"完成/失败：{summary.get('completed')}/{summary.get('failed')}；"
        f"每回合确定：{summary.get('deterministic')}；结束后端口释放：{summary.get('ports_free_after')}",
        "",
        "## 每回合结果",
        "",
        "| index | port | ok | 回合墙钟 s | 单步合计 s | 单步 p50 ms | 服务端峰值 MB | 训练程序峰值 MB |",
        "|---:|---:|---|---:|---:|---:|---:|---:|",
    ]
    for item in summary.get("results", []):
        stats = item.get("step_stats") or {}
        memory = item.get("memory") or {}
        lines.append(
            f"| {item.get('index')} | {item.get('port')} | {item.get('ok')} | "
            f"{item.get('episode_wall_seconds', 'n/a')} | {stats.get('sum_wall_s', 'n/a')} | "
            f"{stats.get('median_ms', 'n/a')} | {memory.get('server_peak_mb', 'n/a')} | "
            f"{memory.get('trainer_peak_mb', 'n/a')} |"
        )
    lines += [
        "",
        "## 口径与边界",
        "",
        "- 每个 episode 使用独立端口、独立 `--output` 与独立服务端 `--result-dir`；结束后杀进程树并复核端口释放。",
        "- 吞吐分子只计完整 `ok` 回合（`failed`/中断回合不入吞吐样本，只计入失败数），墙钟为整批耗时。",
        "- 默认 `baseline` 是训练程序的无学习基线负载（用于吞吐/确定性验收）；`--mode train` 同样可运行，"
        "但训练方法收益归 T-1052，不由本 runner 证明。",
        "- 单回合确定性比较 `episodes.csv` 去掉 `episode`/`wall_seconds` 后的结果签名；"
        "N 路并行不保证线性加速，报告实测吞吐与墙钟，不预设倍数。",
        "- 原始 episode 目录在 `--out` 下，`summary.json`/`episodes.csv` 为聚合证据；原始目录不入库。",
    ]
    return "\n".join(lines) + "\n"


def run_runner(args: argparse.Namespace) -> dict[str, Any]:
    """Run the configured parallel batch and persist aggregate evidence."""
    validate_args(args)
    out = Path(args.out).resolve()
    if out.exists():
        raise FileExistsError(f"output directory already exists: {out}")
    paths = er.RunnerPaths(
        exe=Path(args.exe).resolve(), net=Path(args.net).resolve(),
        python=Path(args.python).resolve(), trainer=Path(args.trainer).resolve(),
        simulator_dir=Path(args.simulator_dir).resolve(), dt=0.1,
    )
    summary = er.run_parallel(
        episodes=args.episodes, parallel=args.parallel, out_root=out, paths=paths,
        port_base=args.port_base,
        spec_kwargs={
            "max_sim_time": args.max_sim_time, "preheat": args.preheat,
            "ctr_period": args.ctr_period, "seed": args.seed, "mode": args.mode,
            "fixed_speed_limit": args.fixed_speed, "timeout_s": args.timeout,
        },
    )
    summary.update({
        "ticket": "T-1045",
        "created_at": datetime.now().astimezone().isoformat(timespec="seconds"),
        "git_head": subprocess.check_output(
            ["git", "-C", str(ROOT), "rev-parse", "HEAD"], text=True).strip(),
        "out": str(out),
        "config": {
            "episodes": args.episodes, "parallel": args.parallel, "mode": args.mode,
            "max_sim_time": args.max_sim_time, "preheat": args.preheat,
            "ctr_period": args.ctr_period, "seed": args.seed, "port_base": args.port_base,
        },
        "ports_free_after": all(
            not rc.port_open(args.port_base + i) for i in range(args.episodes)),
    })
    out.mkdir(parents=True, exist_ok=True)
    (out / "summary.json").write_text(
        json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    write_episode_table(summary, out / "episodes.csv")
    if args.report_md:
        Path(args.report_md).write_text(render_report(summary), encoding="utf-8")
    return summary


def main(argv: list[str] | None = None) -> int:
    """CLI entry: 0 = all episodes ok/deterministic/ports free; 1 = run failure; 2 = usage."""
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        summary = run_runner(args)
    except Exception as exc:
        print(f"错误：{exc}", file=sys.stderr)
        return 2
    ok = (summary.get("ok") and summary.get("ports_free_after")
          and (summary.get("deterministic") or args.allow_nondeterministic))
    print(f"episodes={summary.get('episodes')} completed={summary.get('completed')} "
          f"failed={summary.get('failed')} wall={summary.get('wall_seconds')}s "
          f"throughput={summary.get('episodes_per_hour')} ep/h "
          f"deterministic={summary.get('deterministic')} ports_free={summary.get('ports_free_after')} "
          f"summary={Path(args.out).resolve() / 'summary.json'}")
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
