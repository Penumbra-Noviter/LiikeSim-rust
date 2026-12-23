"""Regression tests for the two generated wiki indexes."""
from __future__ import annotations

from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

from scripts.doc_sync import DocSync

__all__ = []


class TestWiki(TestCase):
    """Exercise marker boundaries using a small repository."""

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
