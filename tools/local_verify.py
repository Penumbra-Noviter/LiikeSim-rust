#!/usr/bin/env python
"""本地验证入口（T-1109）：一次调用根 crate 与 GUI crate 两套 Cargo 测试命令。

CI 已有 `gui` job（windows-latest，debug + release），本地此前只能分别手敲两套命令。
本入口把两套命令收在一起：默认跑根 crate release 测试 + GUI release 测试；
`--gui-debug` 追加 GUI debug 测试（CI 同款）；`--no-root` / `--no-gui` 可单独跑一侧；
`--list` 只打印将执行的命令（不运行）。
"""
from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

from _spawn import no_window

__all__ = ["ROOT", "build_commands", "run_commands", "main"]

ROOT = Path(__file__).resolve().parent.parent


def build_commands(
    root: Path,
    *,
    include_root: bool = True,
    include_gui: bool = True,
    gui_debug: bool = False,
) -> list[list[str]]:
    """组装本地验证命令：根 crate release 测试 + GUI release（可选 debug）测试。"""
    commands: list[list[str]] = []
    if include_root:
        commands.append(["cargo", "test", "--release", "--locked"])
    if include_gui:
        manifest = str((root / "gui" / "Cargo.toml").resolve())
        commands.append(
            ["cargo", "test", "--manifest-path", manifest, "--release", "--locked"]
        )
        if gui_debug:
            commands.append(["cargo", "test", "--manifest-path", manifest, "--locked"])
    return commands


def _run_one(command: list[str], root: Path) -> int:
    """执行一条 Cargo 命令并返回退出码（无窗启动）。"""
    return subprocess.run(command, cwd=root, **no_window()).returncode


def run_commands(
    commands: list[list[str]],
    root: Path,
    *,
    runner=None,
) -> list[tuple[list[str], int]]:
    """顺序执行命令并返回 `[(command, returncode)]`；`runner` 可注入测试替身。"""
    results: list[tuple[list[str], int]] = []
    for command in commands:
        print(f"[run] {' '.join(command)}", flush=True)
        code = _run_one(command, root) if runner is None else runner(command, root)
        print(f"[exit] {code}", flush=True)
        results.append((command, code))
    return results


def main(argv: list[str] | None = None) -> int:
    """CLI 入口；返回 0 = 全部命令 exit 0，1 = 有命令失败，2 = 参数错误。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT, help="仓库根")
    parser.add_argument("--no-root", action="store_true", help="跳过根 crate 测试")
    parser.add_argument("--no-gui", action="store_true", help="跳过 GUI crate 测试")
    parser.add_argument("--gui-debug", action="store_true", help="追加 GUI debug 测试")
    parser.add_argument("--list", action="store_true", help="只打印将执行的命令")
    args = parser.parse_args(argv)
    if args.no_root and args.no_gui:
        print("错误：--no-root 与 --no-gui 不能同时给", file=sys.stderr)
        return 2
    root = args.root.resolve()
    commands = build_commands(
        root,
        include_root=not args.no_root,
        include_gui=not args.no_gui,
        gui_debug=args.gui_debug,
    )
    if args.list:
        for command in commands:
            print(" ".join(command))
        return 0
    results = run_commands(commands, root)
    failed = [command for command, code in results if code != 0]
    if failed:
        print(
            f"本地验证失败：{len(failed)}/{len(results)} 条命令 exit≠0",
            file=sys.stderr,
        )
        return 1
    print(f"本地验证通过：{len(results)} 条命令全部 exit 0")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
