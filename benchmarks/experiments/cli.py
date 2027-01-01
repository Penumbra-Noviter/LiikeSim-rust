"""V0.4.0 跨路网实验唯一命令入口：参数解析与 smoke/formal 模式分派（仅标准库）。"""
from __future__ import annotations

import argparse
import sys
from collections.abc import Sequence
from pathlib import Path

from .demand import DemandError
from .execution import (
    DEFAULT_EXE,
    DEFAULT_PORT,
    MAX_JOBS,
    SMOKE_ARM,
    SMOKE_DEMAND,
    SMOKE_SEED,
    default_jar_path,
    default_java_path,
    observer_run_id as _observer_run_id,
)
from .formal import build_formal_tasks, run_formal as _run_formal
from .observer import run_observation
from .preregistration import (
    DEFAULT_PROFILE,
    PREREGISTRATION_REL,
    PREREGISTRATION_V2_REL,
    PREREGISTRATION_V3_REL,
    check_prereg_unchanged as _check_prereg_unchanged,
    load_preregistration as _load_preregistration,
    prereg_snapshot as _prereg_snapshot,
    resolve_prereg_snapshot as _resolve_prereg_snapshot,
)
from .profile import ProfileError, profile_payload as _profile_payload
from .smoke import run_smoke as _run_smoke

__all__ = ["DEFAULT_PROFILE", "PREREGISTRATION_REL", "build_formal_tasks", "main", "run_formal", "run_smoke"]


def run_smoke(*args: object, **kwargs: object) -> int:
    """smoke 入口（默认 runner 取本模块 run_observation，便于测试替换）。"""
    if kwargs.get("runner") is None:
        kwargs["runner"] = run_observation
    return _run_smoke(*args, **kwargs)


def run_formal(*args: object, **kwargs: object) -> int:
    """formal 入口（默认 runner 取本模块 run_observation，便于测试替换）。"""
    if kwargs.get("runner") is None:
        kwargs["runner"] = run_observation
    return _run_formal(*args, **kwargs)


def _repo_root() -> Path:
    """默认仓库根：本文件上两级目录。"""
    return Path(__file__).resolve().parents[2]


def _normalize_argv(argv: list[str]) -> list[str]:
    """把首参 --mode smoke|formal（或 --mode=...）映射为等价位置子命令。"""
    if not argv:
        return argv
    if argv[0] == "--mode" and len(argv) >= 2:
        return [argv[1], *argv[2:]]
    if argv[0].startswith("--mode="):
        return [argv[0].split("=", 1)[1], *argv[1:]]
    return argv


def _build_parser() -> argparse.ArgumentParser:
    """构造 smoke/formal 子命令解析器（同时登记 --mode 兼容入口）。"""
    parser = argparse.ArgumentParser(
        prog="python -m benchmarks.experiments.cli",
        description="V0.4.0 跨路网实验唯一命令入口（smoke 快速验证 / formal 全矩阵，formal 不进 gate --full）",
    )
    parser.add_argument("--mode", choices=("smoke", "formal"), help="与位置子命令等价的模式入口（smoke/formal，置于参数开头）")
    sub = parser.add_subparsers(dest="command", required=True)
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--out", required=True, help="输出根目录（不得默认仓库根或 runs/）")
    common.add_argument("--profile", default=DEFAULT_PROFILE, help=f"预注册 profile（默认 {DEFAULT_PROFILE}）")
    common.add_argument("--exe", default=DEFAULT_EXE, help="Rust 可执行文件（相对仓库根）")
    common.add_argument(
        "--jar", default=default_jar_path(),
        help="原版 jar 路径（默认 LIIKESIM_JAR，其次上一级目录的 simapp-socket.jar；formal/Java 用）",
    )
    common.add_argument(
        "--java", default=default_java_path(),
        help="java 可执行文件路径（默认 LIIKESIM_JAVA、JAVA_HOME/bin，其次上一级目录的 jre/bin/java.exe）",
    )
    common.add_argument("--port", type=int, default=DEFAULT_PORT, help=f"基础端口（默认 {DEFAULT_PORT}）")
    common.add_argument("--jobs", type=int, default=1, help=f"formal 并行 worker 数（1..{MAX_JOBS}）")
    common.add_argument("--resume", action="store_true", help="断点续跑（需同模式 manifest）")
    smoke = sub.add_parser("smoke", parents=[common], help="快速单 Rust 单元运行并产出可复现报告")
    smoke.add_argument("--demand", default=SMOKE_DEMAND, help=f"需求 id（默认 {SMOKE_DEMAND}）")
    smoke.add_argument("--arm", default=SMOKE_ARM, help=f"限速臂 id（默认 {SMOKE_ARM}）")
    smoke.add_argument("--seed", default=SMOKE_SEED, help=f"Rust 种子（默认 {SMOKE_SEED}）")
    formal = sub.add_parser("formal", parents=[common], help="formal 全矩阵规划/执行（须 --confirm-formal）")
    formal.add_argument("--confirm-formal", action="store_true", help="显式确认运行正式矩阵（须用户明确授权）")
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    """CLI 主入口；返回退出码 0/1/2（不直接退出，便于测试与复用）。"""
    parser = _build_parser()
    raw_argv = list(argv) if argv is not None else sys.argv[1:]
    try:
        args = parser.parse_args(_normalize_argv(raw_argv))
    except SystemExit as exc:
        return exc.code if isinstance(exc.code, int) else (0 if exc.code is None else 1)
    if args.port <= 0:
        print(f"[cli] --port 必须为正整数: {args.port!r}", file=sys.stderr)
        return 2
    repo_root = _repo_root()
    try:
        profile, data, prereg_path = _load_preregistration(args.profile, repo_root)
    except (ProfileError, DemandError, OSError, ValueError) as exc:
        print(f"[cli] 加载 profile 失败: {exc}", file=sys.stderr)
        return 2
    resolve = lambda value: Path(value) if Path(value).is_absolute() else repo_root / Path(value)  # noqa: E731
    try:
        if args.command == "smoke":
            return run_smoke(
                out_dir=Path(args.out),
                profile=profile,
                preregistration=data,
                repo_root=repo_root,
                exe=resolve(args.exe),
                port=args.port,
                demand_id=args.demand,
                arm_id=args.arm,
                seed=args.seed,
                resume=args.resume,
                profile_name=args.profile,
                preregistration_path=prereg_path,
            )
        return run_formal(
            out_dir=Path(args.out),
            profile=profile,
            preregistration=data,
            repo_root=repo_root,
            exe=resolve(args.exe),
            jar=resolve(args.jar),
            java=resolve(args.java),
            port=args.port,
            jobs=args.jobs,
            confirm_formal=args.confirm_formal,
            resume=args.resume,
            profile_name=args.profile,
            preregistration_path=prereg_path,
        )
    except (ProfileError, DemandError) as exc:
        print(f"[cli] 输入/参数错误: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
