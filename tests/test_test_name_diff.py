"""T-1109 门禁测试名差异工具回归。"""
from __future__ import annotations

import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import test_name_diff as tnd  # noqa: E402

__all__ = []


def _write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


class TestNameDiff(TestCase):
    def _repo(self, tmp: str) -> Path:
        root = Path(tmp) / "repo"
        _write(
            root / "src" / "a.rs",
            "#[test]\nfn keep_me() {}\n\n"
            "#[cfg(windows)]\n#[test]\nfn win_only() {}\n",
        )
        _write(
            root / "gui" / "src" / "b.rs",
            "#[test]\nfn gui_keep() {}\n",
        )
        return root

    def test_scan_classifies_windows_only_and_roots(self) -> None:
        with TemporaryDirectory() as tmp:
            root = self._repo(tmp)
            tests = tnd.scan_tests(root)
            self.assertEqual(
                tests,
                [
                    ("gui/src/b.rs", "gui_keep", False),
                    ("src/a.rs", "keep_me", False),
                    ("src/a.rs", "win_only", True),
                ],
            )

    def test_baseline_roundtrip_and_missing_split(self) -> None:
        with TemporaryDirectory() as tmp:
            root = self._repo(tmp)
            baseline_path = root / "tools" / "test_name_baseline.json"
            tnd.write_baseline(tnd.scan_tests(root), baseline_path)
            loaded = tnd.load_baseline(baseline_path)
            self.assertEqual(loaded["windows_only"], {"src/a.rs": ["win_only"]})
            # 删除跨平台测试与 Windows 特有测试：必须分列报告。
            _write(root / "src" / "a.rs", "#[test]\nfn keep_me() {}\n")
            _write(root / "gui" / "src" / "b.rs", "#[test]\nfn gui_keep() {}\n")
            result = tnd.diff_names(
                tnd.scan_tests(root), loaded, {"renames": {}, "merged": {}}
            )
            self.assertEqual(result["missing_cross_platform"], [])
            self.assertEqual(result["missing_windows_only"], ["src/a.rs::win_only"])
            self.assertFalse(result["ok"])
            # 再删跨平台测试：两类都出现。
            _write(root / "gui" / "src" / "b.rs", "")
            result = tnd.diff_names(
                tnd.scan_tests(root), loaded, {"renames": {}, "merged": {}}
            )
            self.assertEqual(result["missing_cross_platform"], ["gui/src/b.rs::gui_keep"])
            self.assertEqual(result["missing_windows_only"], ["src/a.rs::win_only"])

    def test_rename_and_merge_exceptions_allow_explicit_changes(self) -> None:
        with TemporaryDirectory() as tmp:
            root = self._repo(tmp)
            baseline_path = root / "tools" / "test_name_baseline.json"
            tnd.write_baseline(tnd.scan_tests(root), baseline_path)
            baseline = tnd.load_baseline(baseline_path)
            _write(
                root / "src" / "a.rs",
                "#[test]\nfn renamed_me() {}\n",
            )
            _write(root / "gui" / "src" / "b.rs", "")
            current = tnd.scan_tests(root)
            exceptions = {
                "renames": {"src/a.rs::keep_me": "src/a.rs::renamed_me"},
                "merged": {
                    "src/a.rs::win_only": "并入 renamed_me（保留锁写失败断言）",
                    "gui/src/b.rs::gui_keep": "GUI 测试迁到 controller（示例）",
                },
            }
            result = tnd.diff_names(current, baseline, exceptions)
            self.assertTrue(result["ok"], result)
            self.assertEqual(len(result["explained"]), 3)
            self.assertIn("renamed_me", result["added"][0])

    def test_rename_target_missing_is_not_ok(self) -> None:
        with TemporaryDirectory() as tmp:
            root = self._repo(tmp)
            baseline_path = root / "tools" / "test_name_baseline.json"
            tnd.write_baseline(tnd.scan_tests(root), baseline_path)
            baseline = tnd.load_baseline(baseline_path)
            _write(root / "src" / "a.rs", "")
            result = tnd.diff_names(
                tnd.scan_tests(root),
                baseline,
                {"renames": {"src/a.rs::keep_me": "src/a.rs::ghost"}, "merged": {}},
            )
            self.assertFalse(result["ok"])
            self.assertEqual(
                result["unresolved_renames"],
                [{"kind": "rename_target_missing", "old": "src/a.rs::keep_me",
                  "target": "src/a.rs::ghost"}],
            )

    def test_cli_exit_codes_and_write_baseline(self) -> None:
        with TemporaryDirectory() as tmp:
            root = self._repo(tmp)
            args = ["--root", str(root)]
            self.assertEqual(tnd.main(args + ["--write-baseline"]), 0)
            self.assertEqual(tnd.main(args), 0)
            _write(root / "gui" / "src" / "b.rs", "")
            self.assertEqual(tnd.main(args), 1)
            exc_path = root / "tools" / "test_name_exceptions.json"
            exc_path.write_text(
                json.dumps({"renames": {}, "merged": {"gui/src/b.rs::gui_keep": "示例"}}),
                encoding="utf-8",
            )
            self.assertEqual(tnd.main(args), 0)
            # 基线损坏 ⇒ 无法判定 (2)，不是 PASS。
            (root / "tools" / "test_name_baseline.json").write_text("{bad", encoding="utf-8")
            self.assertEqual(tnd.main(args), 2)
            # 空仓库没有测试 ⇒ 无法判定 (2)，不是 PASS。
            empty = Path(tmp) / "empty"
            empty.mkdir()
            self.assertEqual(tnd.main(["--root", str(empty), "--write-baseline"]), 2)
