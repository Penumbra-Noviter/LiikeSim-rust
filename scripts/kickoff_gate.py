#!/usr/bin/env python3
"""Kickoff 流程门禁：没有活跃工单时拒绝提交代码改动（pre-commit，第四道）。

为什么存在（2026-12-31 批次 351 事故）：`project-kickoff` 的工序（先落盘候选与工单、
再实现、再独立复核）全部是散文，而 pre-commit 只强制文档/池的机械检查。结果是
「先实现 10 票、事后补票」照样一路绿——无摩擦的错误路径赢过有摩擦的正确路径。
本门禁把「先建票」变成机械可判：暂存区里只要有代码路径，`TO-TICKETS.md` 活跃表就
必须有一张 `🔄` 工单，否则拒绝提交。

判定（只读，无副作用）：
- 代码路径 = `src/`、`gui/src/`、`benchmarks/`、`tools/`、`scripts/`、`tests/`；
- 纯文档/归档路径（根 `*.md`、`wiki/`、`reference/`、`research/`、`devlog/`、`.scratch/`）
  一律放行——文档维护不因本门禁多一道手续；
- 活跃工单 = `## 活跃工单` 表里状态列含 `🔄` 的行（`⏸`/`📝` 不算）；
- 显式逃生口：环境变量 `LIIKESIM_KICKOFF_SKIP=1`（打印警告后放行；用于紧急修复，
  事后必须补票——跳过行为会留在提交输出里，可审计）。

用法：
    python scripts/kickoff_gate.py --check          # 读 git 暂存区（pre-commit 用）
    python scripts/kickoff_gate.py --self-test      # 正反例自检（不读仓库状态）
    python scripts/kickoff_gate.py --paths a.py b.rs  # 直接给路径（测试/手工排查）

退出码：0 = 放行；1 = 拒绝（打印原因与处置）；2 = 无法判定（git/文件不可用）。
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
from pathlib import Path

__all__ = [
    "ACTIVE_HEADING",
    "CODE_ROOTS",
    "DOC_ROOTS",
    "SKIP_ENV",
    "active_ticket_ids",
    "decide",
    "staged_paths",
]

#: 视为「代码」的暂存路径前缀（改动这些必须有活跃工单）。
CODE_ROOTS = ("src/", "gui/src/", "benchmarks/", "tools/", "scripts/", "tests/")

#: 纯文档/归档前缀：即使与代码同一次提交也可放行（不额外要求工单）。
DOC_ROOTS = ("wiki/", "reference/", "research/", "devlog/", ".scratch/")

#: 显式逃生口（紧急修复用；事后补票）。
SKIP_ENV = "LIIKESIM_KICKOFF_SKIP"

ACTIVE_HEADING = "## 活跃工单"

_TICKET_RE = re.compile(r"^\|\s*(T-\d+[A-Za-z0-9-]*)\s*\|")


def staged_paths(root: Path) -> list[str]:
    """返回暂存区文件路径（POSIX 分隔），git 不可用时抛 ``RuntimeError``。"""
    proc = subprocess.run(
        ["git", "diff", "--cached", "--name-only", "--diff-filter=ACMR"],
        cwd=root,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(proc.stderr.strip() or "git diff --cached 失败")
    return [line.strip().replace("\\", "/") for line in proc.stdout.splitlines() if line.strip()]


def active_ticket_ids(tickets_text: str) -> list[str]:
    """解析 `## 活跃工单` 表里状态列为 🔄 的工单号（按出现顺序）。"""
    ids: list[str] = []
    in_section = False
    for line in tickets_text.splitlines():
        if line.startswith("## "):
            in_section = line.strip() == ACTIVE_HEADING
            continue
        if not in_section:
            continue
        match = _TICKET_RE.match(line)
        if not match:
            continue
        cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
        # 列序：编号 | 标题 | 状态 | 来源 | 归属方向
        status = cells[2] if len(cells) > 2 else ""
        if "🔄" in status:
            ids.append(match.group(1))
    return ids


def decide(paths: list[str], tickets_text: str) -> tuple[bool, str]:
    """判定一次提交是否放行；返回 ``(ok, 说明)``。"""
    normalized = [p.replace("\\", "/") for p in paths]
    code = [p for p in normalized if p.startswith(CODE_ROOTS)]
    if not code:
        return True, "无代码路径改动"
    ids = active_ticket_ids(tickets_text)
    if ids:
        return True, f"活跃工单 {', '.join(ids)}"
    sample = "、".join(code[:5]) + ("…" if len(code) > 5 else "")
    return False, (
        f"改动含代码路径（{sample}）但 TO-TICKETS.md 的「{ACTIVE_HEADING}」表里没有 🔄 工单。\n"
        "  处置：先建票（或把已有票置为 🔄，标题/来源写本批 slug 与验收），再提交。\n"
        f"  紧急修复：{SKIP_ENV}=1 git commit …（会打印警告，事后必须补票）。"
    )


def _load_tickets(root: Path) -> str:
    return (root / "TO-TICKETS.md").read_text(encoding="utf-8")


def _run(paths: list[str], root: Path) -> int:
    if os.environ.get(SKIP_ENV) == "1":
        print(
            f"[kickoff-gate] 警告：{SKIP_ENV}=1 已显式跳过「先建票」检查。"
            "本次提交需在收尾时补票并说明原因。",
            file=sys.stderr,
        )
        return 0
    try:
        tickets = _load_tickets(root)
    except OSError as exc:
        print(f"[kickoff-gate] 无法读取 TO-TICKETS.md：{exc}", file=sys.stderr)
        return 2
    ok, detail = decide(paths, tickets)
    if ok:
        print(f"[kickoff-gate] OK：{detail}")
        return 0
    print(f"[kickoff-gate] 拒绝提交：{detail}", file=sys.stderr)
    return 1


def _self_test() -> int:
    """正反例自检：不依赖仓库状态。"""
    tickets_ok = (
        "## 活跃工单\n\n"
        "| 编号 | 标题 | 状态 | 来源 | 归属方向 |\n"
        "|---|---|---|---|---|\n"
        "| T-9000 | 示例 | 🔄 进行中 | 自检 | Rust |\n"
    )
    tickets_paused = (
        "## 活跃工单\n\n"
        "| 编号 | 标题 | 状态 | 来源 | 归属方向 |\n"
        "|---|---|---|---|---|\n"
        "| T-9001 | 暂停 | ⏸ 留作后续 | 自检 | Rust |\n"
        "| T-9002 | 录入 | 📝 已录入 | 自检 | Rust |\n"
    )
    cases = [
        (["src/network.rs"], tickets_ok, True, "有 🔄 工单 ⇒ 放行"),
        (["src/network.rs"], tickets_paused, False, "只有 ⏸/📝 ⇒ 拒绝"),
        (["README.md", "wiki/modules.md"], tickets_paused, True, "纯文档 ⇒ 放行"),
        (["gui/src/app.rs", "docs.md"], tickets_paused, False, "代码 + 文档混合 ⇒ 拒绝"),
    ]
    failed = 0
    for paths, tickets, want, label in cases:
        got, detail = decide(paths, tickets)
        status = "OK" if got == want else "FAIL"
        if got != want:
            failed += 1
        print(f"[self-test] {status} {label}：{detail}")
    assert active_ticket_ids(tickets_ok) == ["T-9000"]
    assert active_ticket_ids(tickets_paused) == []
    print(f"[self-test] {'全部通过' if not failed else f'{failed} 项失败'}")
    return 1 if failed else 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="读 git 暂存区判定（pre-commit）")
    parser.add_argument("--self-test", action="store_true", help="正反例自检")
    parser.add_argument("--paths", nargs="*", default=None, help="直接给路径判定（不做 git 查询）")
    parser.add_argument("--root", default=None, help="仓库根（默认当前目录）")
    args = parser.parse_args(argv)

    root = Path(args.root).resolve() if args.root else Path.cwd().resolve()

    if args.self_test:
        return _self_test()
    if args.paths is not None:
        return _run([p.replace("\\", "/") for p in args.paths], root)
    if not args.check:
        parser.error("需要 --check / --self-test / --paths 之一")
    try:
        paths = staged_paths(root)
    except RuntimeError as exc:
        print(f"[kickoff-gate] 无法读取暂存区：{exc}", file=sys.stderr)
        return 2
    return _run(paths, root)


if __name__ == "__main__":
    raise SystemExit(main())
