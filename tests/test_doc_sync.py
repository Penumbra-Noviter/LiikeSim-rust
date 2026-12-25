"""Regression tests for the two generated wiki indexes."""
from __future__ import annotations

from contextlib import redirect_stderr
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

from scripts import doc_sync
from scripts.doc_sync import DocSync

__all__ = []


class TestWiki(TestCase):
    """Exercise marker boundaries using a small repository."""

    def test_consistency_guards(self) -> None:
        """A disabled check must break the self-test, even when other checks still fail."""
        self.assertEqual(doc_sync.main(["--self-test"]), 0)
        for name in ("check_g1_consistency", "check_ls_consistency", "check_test_floor_consistency"):
            with self.subTest(name=name), patch.object(DocSync, name, return_value=([], "")):
                with redirect_stderr(StringIO()) as diagnostic:
                    self.assertEqual(doc_sync.main(["--self-test"]), 1)
                self.assertIn("[FAIL]", diagnostic.getvalue())

    def test_check_requires_self_test(self) -> None:
        """A self-test failure blocks an otherwise clean check."""
        with patch.object(doc_sync, "_self_test", return_value=1), patch.object(DocSync, "check", return_value=[]):
            self.assertEqual(doc_sync.main(["--check"]), 1)

    def test_grouped_locations(self) -> None:
        """Keep identically named functions in separate files and omit line numbers from the marker."""
        with TemporaryDirectory() as temp:
            root = Path(temp)
            src = root / "src"
            src.mkdir()
            sync = DocSync(root)
            self.assertIn("当前没有测试", sync.render("test_list"))
            sample = "#[test]\nfn same() {}\n"
            (src / "a.rs").write_text(sample + "#[test]\nasync fn other() {}", encoding="utf8")
            (src / "b.rs").write_text("\n" + sample, encoding="utf8")
            listing = sync.render("test_list")
            self.assertIn("行号不入持久清单", listing)
            self.assertIn("#### `src/a.rs`\n\n- `same`\n- `other`", listing)
            self.assertIn("#### `src/b.rs`\n\n- `same`", listing)
            self.assertIn("共 **3** 个测试", listing)
            self.assertNotIn("1 `same`", listing)
            self.assertNotIn("2 `same`", listing)
            # 注释/空行移动行号不应改变持久清单
            (src / "a.rs").write_text(
                "// shifted\n" + sample + "#[test]\nasync fn other() {}", encoding="utf8")
            self.assertEqual(sync.render("test_list"), listing)

    def test_test_list_marker_catches_name_changes(self) -> None:
        """Renaming/adding/removing tests changes the marker and is caught by check()."""
        with TemporaryDirectory() as temp:
            root = Path(temp)
            src = root / "src"
            src.mkdir()
            (root / "wiki").mkdir()
            marker = "<!-- doc_sync:begin {0} -->\n<!-- doc_sync:end -->\n"
            (root / "CODE_WIKI.md").write_text(
                "".join(marker.format(n) for n in ("src_size", "env_switch_count", "tools_count")),
                encoding="utf8")
            (root / "wiki/test-list.md").write_text(marker.format("test_list"), encoding="utf8")
            source = src / "a.rs"
            source.write_text("#[test]\nfn same() {}\n", encoding="utf8")
            sync = DocSync(root)
            sync.write()
            problems = sync.check()
            self.assertFalse(any(p.startswith("标记 `test_list` 漂移") for p in problems))
            for change, kind in (
                ("#[test]\nfn renamed() {}\n", "rename"),
                ("#[test]\nfn same() {}\n#[test]\nfn extra() {}\n", "add"),
                ("#[test]\nfn other() {}\n", "remove"),
            ):
                source.write_text(change, encoding="utf8")
                problems = sync.check()
                self.assertTrue(
                    any(p.startswith("标记 `test_list` 漂移") for p in problems),
                    f"{kind} change must drift the test_list marker: {problems}",
                )
                sync.write()
                self.assertFalse(
                    any(p.startswith("标记 `test_list` 漂移") for p in sync.check())
                )

    def test_tool_sources(self) -> None:
        """Count shared names once, ignore generated blocks and unrelated volumes."""
        with TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "wiki").mkdir()
            generated = "<!-- doc_sync:begin tools_count -->tools/fake.py<!-- doc_sync:end -->"
            (root / "CODE_WIKI.md").write_text("tools/a.py " + generated, encoding="utf8")
            volume = root / "wiki/tools.md"
            (root / "wiki/other.md").write_text("tools/other.py", encoding="utf8")
            sync = DocSync(root)
            self.assertIn("缺少文档 wiki/tools.md", sync.check_refs())
            volume.write_text(generated + " tools/a.py tools/b.ps1", encoding="utf8")
            self.assertEqual(sync.documented_tools(), {"a.py", "b.ps1"})
            self.assertNotIn("缺少文档 wiki/tools.md", sync.check_refs())
