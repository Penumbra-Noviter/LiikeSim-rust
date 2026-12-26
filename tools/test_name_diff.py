#!/usr/bin/env python
"""门禁测试清单差异提示：对比当前源码测试名与基线，报告未申报的缺失项。

口径（P1-2 复核 E/F 后续，T-1109）：
- 扫描范围 = `src/**/*.rs` 与 `gui/src/**/*.rs` 中的 `#[test] fn <name>`（按「相对路径::函数名」标识）；
- 基线 = `tools/test_name_baseline.json`（`--write-baseline` 生成，一行一个源文件）；
- 缺失项分两类报告：**跨平台**与 **Windows 特有**（测试属性块含 `#[cfg(windows)]`，独立计数）；
- 允许显式合并/改名：`tools/test_name_exceptions.json` 的
  `renames: {"old": "new"}`（目标必须仍在当前源码里）与 `merged: {"old": "理由"}`；
- 跨平台最低数兜底仍由 `tools/gate.py` 的 `TEST_MIN_LIB/MAIN` 承担（本工具不改地板）。

退出码：0 = 无未申报缺失（改名/合并已解释）；1 = 有未申报缺失或改名目标不存在；
2 = 无法判定（基线/例外文件缺失或损坏、当前源码零测试）。

用法：
    python tools/test_name_diff.py                 # 检查
    python tools/test_name_diff.py --write-baseline  # 重建基线（只在显式决定重锚时用）
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path
from typing import Any

__all__ = [
    "BASELINE_DEFAULT",
    "EXCEPTIONS_DEFAULT",
    "ROOT",
    "TEST_ROOTS",
    "diff_names",
    "load_baseline",
    "load_exceptions",
    "main",
    "render_report",
    "scan_tests",
    "write_baseline",
]

ROOT = Path(__file__).resolve().parent.parent
BASELINE_DEFAULT = ROOT / "tools" / "test_name_baseline.json"
EXCEPTIONS_DEFAULT = ROOT / "tools" / "test_name_exceptions.json"
TEST_ROOTS = ("src", "gui/src")
TEST_DEF = re.compile(
    r"(?P<attrs>(?:^[ \t]*#\[[^\n]*\][ \t]*\r?\n)*)"
    r"^[ \t]*#\[test\][ \t]*\r?\n[ \t]*(?:async\s+)?fn\s+(?P<name>\w+)",
    re.M,
)
WINDOWS_ATTR = re.compile(r"#\[cfg\([^]]*\bwindows\b[^]]*\)\]")
BASELINE_NOTE = (
    "T-1109 门禁测试名基线：由 `python tools/test_name_diff.py --write-baseline` 生成；"
    "删除/改名/合并须在 `tools/test_name_exceptions.json` 显式申报（含理由）。"
)


def scan_tests(root: Path, roots: tuple[str, ...] = TEST_ROOTS) -> list[tuple[str, str, bool]]:
    """返回 `[(相对路径, 测试函数名, 是否 Windows 特有)]`，按路径与函数名排序。"""
    out: list[tuple[str, str, bool]] = []
    for base in roots:
        directory = root / base
        if not directory.is_dir():
            continue
        for path in sorted(directory.rglob("*.rs")):
            text = path.read_text(encoding="utf-8")
            rel = path.relative_to(root).as_posix()
            for match in TEST_DEF.finditer(text):
                attrs = match.group("attrs") or ""
                out.append((rel, match.group("name"), bool(WINDOWS_ATTR.search(attrs))))
    out.sort(key=lambda item: (item[0], item[1]))
    return out


def write_baseline(tests: list[tuple[str, str, bool]], path: Path) -> None:
    """把测试名写成一行一个源文件的基线 JSON（`files` + `windows_only` 两个映射）。"""
    files: dict[str, list[str]] = {}
    windows: dict[str, list[str]] = {}
    for rel, name, is_windows in tests:
        files.setdefault(rel, []).append(name)
        if is_windows:
            windows.setdefault(rel, []).append(name)
    lines = [
        "{",
        '  "schema": 1,',
        f'  "note": {json.dumps(BASELINE_NOTE, ensure_ascii=False)},',
        '  "files": {',
    ]
    entries = sorted(files.items())
    for index, (rel, names) in enumerate(entries):
        comma = "," if index < len(entries) - 1 else ""
        lines.append(
            f'    {json.dumps(rel, ensure_ascii=False)}: '
            f'{json.dumps(sorted(names), ensure_ascii=False)}{comma}'
        )
    lines.append("  },")
    lines.append('  "windows_only": {')
    wentries = sorted(windows.items())
    for index, (rel, names) in enumerate(wentries):
        comma = "," if index < len(wentries) - 1 else ""
        lines.append(
            f'    {json.dumps(rel, ensure_ascii=False)}: '
            f'{json.dumps(sorted(names), ensure_ascii=False)}{comma}'
        )
    lines.append("  }")
    lines.append("}")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def load_baseline(path: Path) -> dict[str, Any]:
    """读基线 JSON；结构不合法或不存在时抛 `ValueError`（调用方折成 exit 2）。"""
    if not path.is_file():
        raise ValueError(f"基线文件不存在：{path}")
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise ValueError(f"基线文件无法解析：{path}：{exc}") from exc
    files = data.get("files")
    if not isinstance(files, dict) or not files:
        raise ValueError(f"基线缺少非空 files 映射：{path}")
    windows = data.get("windows_only", {})
    if not isinstance(windows, dict):
        raise ValueError(f"基线 windows_only 必须是映射：{path}")
    for rel, names in files.items():
        if not isinstance(rel, str) or not isinstance(names, list) \
                or not all(isinstance(name, str) for name in names):
            raise ValueError(f"基线 files[{rel!r}] 必须是字符串列表：{path}")
    for rel, names in windows.items():
        if not isinstance(rel, str) or not isinstance(names, list) \
                or not all(isinstance(name, str) for name in names):
            raise ValueError(f"基线 windows_only[{rel!r}] 必须是字符串列表：{path}")
    return {"files": files, "windows_only": windows}


def load_exceptions(path: Path) -> dict[str, Any]:
    """读改名/合并申报；文件缺失视为空申报，结构不合法抛 `ValueError`。"""
    if not path.exists():
        return {"renames": {}, "merged": {}}
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise ValueError(f"例外文件无法解析：{path}：{exc}") from exc
    renames = data.get("renames", {})
    merged = data.get("merged", {})
    if not isinstance(renames, dict) or not isinstance(merged, dict):
        raise ValueError(f"例外文件 renames/merged 必须是映射：{path}")
    for key, value in renames.items():
        if not isinstance(key, str) or not isinstance(value, str):
            raise ValueError(f"renames[{key!r}] 必须是「旧键 -> 新键」字符串映射：{path}")
    for key, value in merged.items():
        if not isinstance(key, str) or not isinstance(value, str) or not value.strip():
            raise ValueError(f"merged[{key!r}] 必须带非空合并/删除理由：{path}")
    return {"renames": renames, "merged": merged}


def diff_names(
    current: list[tuple[str, str, bool]],
    baseline: dict[str, Any],
    exceptions: dict[str, Any],
) -> dict[str, Any]:
    """比较当前测试名与基线，返回缺失/已解释/新增/计数明细。"""
    current_keys = {f"{rel}::{name}" for rel, name, _win in current}
    current_windows = {f"{rel}::{name}" for rel, name, win in current if win}
    base_files: dict[str, list[str]] = baseline["files"]
    base_win_files: dict[str, list[str]] = baseline.get("windows_only", {})
    baseline_keys = {f"{rel}::{name}" for rel, names in base_files.items() for name in names}
    baseline_windows = {
        f"{rel}::{name}" for rel, names in base_win_files.items() for name in names
    }
    renames: dict[str, str] = exceptions.get("renames", {})
    merged: dict[str, str] = exceptions.get("merged", {})
    missing: list[dict[str, str]] = []
    explained: list[dict[str, str]] = []
    unresolved: list[dict[str, str]] = []
    for key in sorted(baseline_keys - current_keys):
        if key in renames:
            target = renames[key]
            if target in current_keys:
                explained.append({"kind": "renamed", "old": key, "new": target})
            else:
                unresolved.append({"kind": "rename_target_missing", "old": key, "target": target})
            continue
        if key in merged:
            explained.append({"kind": "merged", "old": key, "reason": merged[key]})
            continue
        kind = "windows_only" if key in baseline_windows else "cross_platform"
        missing.append({"kind": kind, "name": key})
    return {
        "baseline_total": len(baseline_keys),
        "baseline_cross_platform": len(baseline_keys - baseline_windows),
        "baseline_windows_only": len(baseline_windows),
        "current_total": len(current_keys),
        "current_cross_platform": len(current_keys - current_windows),
        "current_windows_only": len(current_windows),
        "added": sorted(current_keys - baseline_keys),
        "missing_cross_platform": [m["name"] for m in missing if m["kind"] == "cross_platform"],
        "missing_windows_only": [m["name"] for m in missing if m["kind"] == "windows_only"],
        "unresolved_renames": unresolved,
        "explained": explained,
        "ok": not missing and not unresolved,
    }


def render_report(result: dict[str, Any], baseline_path: Path, exceptions_path: Path) -> str:
    """把差异结果渲染成人类可读报告（缺失项逐名列出）。"""
    lines = [
        f"测试名基线差异（基线 {baseline_path.name}；例外 {exceptions_path.name}）：",
        f"- 基线 {result['baseline_total']} 个"
        f"（跨平台 {result['baseline_cross_platform']} + Windows 特有 {result['baseline_windows_only']}）；"
        f"当前 {result['current_total']} 个"
        f"（跨平台 {result['current_cross_platform']} + Windows 特有 {result['current_windows_only']}）；"
        f"新增 {len(result['added'])} 个",
    ]
    explained = result["explained"]
    renames = sum(1 for item in explained if item["kind"] == "renamed")
    merges = sum(1 for item in explained if item["kind"] == "merged")
    cross_missing = result["missing_cross_platform"]
    win_missing = result["missing_windows_only"]
    unresolved = result["unresolved_renames"]
    lines.append(
        f"- 未申报缺失 {len(cross_missing) + len(win_missing)} 个"
        f"（跨平台 {len(cross_missing)} / Windows 特有 {len(win_missing)}）；"
        f"已申报：改名 {renames} / 合并 {merges}；改名目标缺失 {len(unresolved)}"
    )
    if cross_missing:
        lines.append("- 跨平台缺失：")
        for name in cross_missing:
            lines.append(f"  - {name}")
    if win_missing:
        lines.append("- Windows 特有缺失：")
        for name in win_missing:
            lines.append(f"  - {name}")
    if unresolved:
        lines.append("- 改名申报失效（目标不在当前源码）：")
        for item in unresolved:
            lines.append(f"  - {item['old']} -> {item['target']}")
    if result["ok"]:
        lines.append("结果：OK（相对基线无未申报缺失测试名）")
    else:
        lines.append(
            "结果：FAIL —— 未申报缺失需恢复测试，或在 tools/test_name_exceptions.json 显式申报"
            "（renames 旧键->新键 / merged 旧键->理由）。"
        )
    return "\n".join(lines) + "\n"


def main(argv: list[str] | None = None) -> int:
    """CLI 入口；退出码 0/1/2 见模块 docstring。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT, help="仓库根（默认本脚本上一级）")
    parser.add_argument("--baseline", type=Path, default=None, help="基线 JSON 路径")
    parser.add_argument("--exceptions", type=Path, default=None, help="例外申报 JSON 路径")
    parser.add_argument("--write-baseline", action="store_true",
                        help="按当前源码重建基线（显式重锚时使用）")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    baseline_path = args.baseline or (root / "tools" / "test_name_baseline.json")
    exceptions_path = args.exceptions or (root / "tools" / "test_name_exceptions.json")
    try:
        current = scan_tests(root)
    except OSError as exc:
        print(f"无法判定：扫描源码失败：{exc}", file=sys.stderr)
        return 2
    if not current:
        print("无法判定：当前源码没有找到任何 #[test] 测试", file=sys.stderr)
        return 2
    if args.write_baseline:
        try:
            write_baseline(current, baseline_path)
        except OSError as exc:
            print(f"无法判定：写基线失败：{exc}", file=sys.stderr)
            return 2
        print(f"已写入测试名基线：{baseline_path}（{len(current)} 个测试）")
        return 0
    try:
        baseline = load_baseline(baseline_path)
        exceptions = load_exceptions(exceptions_path)
    except ValueError as exc:
        print(f"无法判定：{exc}", file=sys.stderr)
        return 2
    result = diff_names(current, baseline, exceptions)
    print(render_report(result, baseline_path, exceptions_path), end="")
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
