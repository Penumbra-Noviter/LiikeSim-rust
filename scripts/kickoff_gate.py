#!/usr/bin/env python3
"""Kickoff 流程门禁：没有活跃工单时拒绝提交代码改动（pre-commit，第四道）。

为什么存在（2026-12-31 批次 351 事故）：`project-kickoff` 的工序（先落盘候选与工单、
再实现、再独立复核）全部是散文，而 pre-commit 只强制文档/池的机械检查。结果是
「先实现 10 票、事后补票」照样一路绿——无摩擦的错误路径赢过有摩擦的正确路径。
本门禁把「先建票」变成机械可判：暂存区里只要有代码路径，`TO-TICKETS.md` 活跃表就
必须有一张 `🔄` 工单，否则拒绝提交。

**第二道（2027-01-01 批次 372 复盘追加）**：光有票仍看不出「谁实现的」。批次 372 六票全部
由主会话包干、只派了一个复核子代理，而所有机械门禁全绿——同一个失效模式换了一层。
所以只要存在**活跃批次的清单**（`.scratch/*/batch.md` 里 `## 工单` 提到的票当前仍是 `🔄`），
清单还必须满足：

- 有 `## 分派` 段，且 `## 工单` 里每张票都有一行 `- <票号> → 执行者: <agentType>`；
- `执行者: 主会话` 必须带 `# 理由: <非空>`（主会话实现属例外，要写明为什么）；
- `## 候选→票` 里每条 `拒绝：` 都要有 `裁决: <非空>`（拒绝候选属范围变更，须用户裁决）。

判定（只读，无副作用）：
- 代码路径 = `src/`、`gui/src/`、`benchmarks/`、`tools/`、`scripts/`、`tests/`；
- 纯文档/归档路径（根 `*.md`、`wiki/`、`reference/`、`research/`、`devlog/`、`.scratch/`）
  一律放行——文档维护不因本门禁多一道手续；
- 活跃工单 = `## 活跃工单` 表里状态列含 `🔄` 的行（`⏸`/`📝` 不算）；
- 活跃批次清单 = `.scratch/` 下 mtime 最新的 `batch.md`（可用 `LIIKESIM_KICKOFF_BATCH` 指定）；
- 显式逃生口：环境变量 `LIIKESIM_KICKOFF_SKIP=1`（打印警告后放行；用于紧急修复，
  事后必须补票——跳过行为会留在提交输出里，可审计）。

已知边界：没有批次清单的代码提交只受第一道约束（活跃工单），本门禁查不出「谁实现」。
清单本身是数据、可被伪造；它的价值是让默认路径正确、让例外必须写成文字。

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
    "BATCH_ENV",
    "CODE_ROOTS",
    "DOC_ROOTS",
    "SKIP_ENV",
    "active_ticket_ids",
    "decide",
    "dispatch_problems",
    "find_manifest",
    "parse_manifest",
    "staged_paths",
]

#: 视为「代码」的暂存路径前缀（改动这些必须有活跃工单）。
CODE_ROOTS = ("src/", "gui/src/", "benchmarks/", "tools/", "scripts/", "tests/")

#: 纯文档/归档前缀：即使与代码同一次提交也可放行（不额外要求工单）。
DOC_ROOTS = ("wiki/", "reference/", "research/", "devlog/", ".scratch/")

#: 显式逃生口（紧急修复用；事后补票）。
SKIP_ENV = "LIIKESIM_KICKOFF_SKIP"

#: 指定批次清单（缺省取 `.scratch/` 下 mtime 最新的 `batch.md`）。
BATCH_ENV = "LIIKESIM_KICKOFF_BATCH"

ACTIVE_HEADING = "## 活跃工单"

_TICKET_RE = re.compile(r"^\|\s*(T-\d+[A-Za-z0-9-]*)\s*\|")
_TICKET_ITEM_RE = re.compile(r"^-\s*(T-\d+[A-Za-z0-9-]*)\s*[：:]")
_DISPATCH_RE = re.compile(r"^-\s*(T-\d+[A-Za-z0-9-]*)\s*→\s*执行者:\s*(.+?)\s*$")
_MAIN_SESSION = "主会话"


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


def parse_manifest(text: str) -> tuple[list[str], dict[str, str], list[str]]:
    """解析批次清单：`## 工单` 的票号、`## 分派` 的执行者、`## 候选→票` 的拒绝行。"""
    tickets: list[str] = []
    dispatch: dict[str, str] = {}
    rejects: list[str] = []
    section = ""
    for line in text.splitlines():
        if line.startswith("## "):
            section = line.strip()[3:].strip()
            continue
        if section == "工单":
            item = _TICKET_ITEM_RE.match(line)
            if item:
                tickets.append(item.group(1))
        elif section == "分派":
            entry = _DISPATCH_RE.match(line)
            if entry:
                dispatch[entry.group(1)] = entry.group(2)
        elif section == "候选→票" and "拒绝：" in line:
            rejects.append(line.strip())
    return tickets, dispatch, rejects


def dispatch_problems(manifest_text: str) -> list[str]:
    """批次清单里「谁执行 / 拒绝谁裁决」的问题清单（空 = 合规）。"""
    tickets, dispatch, rejects = parse_manifest(manifest_text)
    problems: list[str] = []
    if "## 分派" not in manifest_text:
        problems.append(
            "清单缺「## 分派」段：实现、建票、复核、收尾各自要写执行者（主会话只做编排）")
    for ticket in tickets:
        who = dispatch.get(ticket)
        if who is None:
            problems.append(f"{ticket} 在「## 分派」里没有 `- {ticket} → 执行者: <agentType>` 行")
            continue
        if who.startswith(_MAIN_SESSION):
            if "# 理由:" not in who:
                problems.append(f"{ticket} 由主会话执行但没写 `# 理由:`（主会话实现属例外，要写明）")
            elif not who.split("# 理由:", 1)[1].strip():
                problems.append(f"{ticket} 的 `# 理由:` 为空")
    for line in rejects:
        if "裁决:" not in line or not line.split("裁决:", 1)[1].strip():
            head = line.split("拒绝：", 1)[0].strip().rstrip("→").strip()
            problems.append(
                f"候选拒绝行缺 `裁决:`：`{head} → 拒绝：…`（拒绝候选属范围变更，须用户裁决并留原话摘要）")
    return problems


def find_manifest(root: Path) -> Path | None:
    """当前批次清单：`LIIKESIM_KICKOFF_BATCH` 指定，或 `.scratch/*/batch.md` 里最新的那份。"""
    override = os.environ.get(BATCH_ENV)
    if override:
        path = Path(override)
        if not path.is_absolute():
            path = root / path
        return path if path.is_file() else None
    scratch = root / ".scratch"
    if not scratch.is_dir():
        return None
    candidates = sorted(
        (p for p in scratch.glob("*/batch.md") if p.is_file()),
        key=lambda p: p.stat().st_mtime,
        reverse=True,
    )
    return candidates[0] if candidates else None


def decide(
    paths: list[str], tickets_text: str, manifest_text: str | None = None
) -> tuple[bool, str]:
    """判定一次提交是否放行；返回 ``(ok, 说明)``。"""
    normalized = [p.replace("\\", "/") for p in paths]
    code = [p for p in normalized if p.startswith(CODE_ROOTS)]
    if not code:
        return True, "无代码路径改动"
    ids = active_ticket_ids(tickets_text)
    if not ids:
        sample = "、".join(code[:5]) + ("…" if len(code) > 5 else "")
        return False, (
            f"改动含代码路径（{sample}）但 TO-TICKETS.md 的「{ACTIVE_HEADING}」表里没有 🔄 工单。\n"
            "  处置：先建票（或把已有票置为 🔄，标题/来源写本批 slug 与验收），再提交。\n"
            f"  紧急修复：{SKIP_ENV}=1 git commit …（会打印警告，事后必须补票）。"
        )
    if manifest_text is not None:
        manifest_tickets = parse_manifest(manifest_text)[0]
        if any(ticket in ids for ticket in manifest_tickets):
            problems = dispatch_problems(manifest_text)
            if problems:
                lines = "\n".join(f"  - {problem}" for problem in problems)
                return False, (
                    f"批次清单的「分派 / 裁决」不完整：\n{lines}\n"
                    "  处置：给清单补 `## 分派`（每票一行 `- <票号> → 执行者: <agentType>`，"
                    "主会话执行要带 `# 理由:`），并给每条拒绝候选补 `裁决:`。\n"
                    "  为什么：批次 372 六票全由主会话包干、只派了一个复核子代理，"
                    f"当时所有机械门禁全绿。紧急修复：{SKIP_ENV}=1 git commit …"
                )
    return True, f"活跃工单 {', '.join(ids)}"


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
    manifest_text = None
    manifest = find_manifest(root)
    if manifest is not None:
        try:
            manifest_text = manifest.read_text(encoding="utf-8")
        except OSError as exc:
            print(f"[kickoff-gate] 无法读取批次清单 {manifest}：{exc}", file=sys.stderr)
            return 2
    ok, detail = decide(paths, tickets, manifest_text)
    if ok:
        suffix = f"（批次清单 {manifest.relative_to(root)}）" if manifest is not None else ""
        print(f"[kickoff-gate] OK：{detail}{suffix}")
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

    manifest_head = (
        "## 基线\n\n- `abc1234`\n\n## 候选→票\n\n- C1 → T-9000\n- C2 → 拒绝：本轮不做；裁决: 2027-01-01 用户确认\n\n"
        "## 工单\n\n- T-9000：示例验收\n\n## 分派\n\n"
    )
    manifest_ok = manifest_head + "- T-9000 → 执行者: poteto-agent\n"
    manifest_no_section = manifest_head.replace("## 分派\n\n", "") + "- T-9000 → 执行者: poteto-agent\n"
    manifest_no_ticket = manifest_head
    manifest_main_no_reason = manifest_head + "- T-9000 → 执行者: 主会话\n"
    manifest_main_reason = manifest_head + "- T-9000 → 执行者: 主会话 # 理由: 单行文档顺手改\n"
    manifest_no_verdict = (
        "## 候选→票\n\n- C1 → T-9000\n- C2 → 拒绝：本轮不做\n\n"
        "## 工单\n\n- T-9000：示例验收\n\n## 分派\n\n- T-9000 → 执行者: poteto-agent\n"
    )
    manifest_cases = [
        (manifest_ok, True, "分派齐全 ⇒ 放行"),
        (manifest_no_section, False, "缺「## 分派」段 ⇒ 拒绝"),
        (manifest_no_ticket, False, "票没有执行者行 ⇒ 拒绝"),
        (manifest_main_no_reason, False, "主会话执行没写理由 ⇒ 拒绝"),
        (manifest_main_reason, True, "主会话执行写了理由 ⇒ 放行"),
        (manifest_no_verdict, False, "候选拒绝没有裁决 ⇒ 拒绝"),
    ]
    for manifest, want, label in manifest_cases:
        got, detail = decide(["src/network.rs"], tickets_ok, manifest)
        status = "OK" if got == want else "FAIL"
        if got != want:
            failed += 1
        print(f"[self-test] {status} {label}：{detail.splitlines()[0]}")
    # 清单里的票都不在活跃表 ⇒ 不追加约束（批次已归档）
    got, _ = decide(["src/network.rs"], tickets_ok, manifest_no_section.replace("T-9000", "T-90001"))
    if not got:
        failed += 1
        print("[self-test] FAIL 已归档批次的清单不该约束新提交")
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
