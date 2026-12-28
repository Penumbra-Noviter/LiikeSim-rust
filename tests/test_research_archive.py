from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from benchmarks.experiments import research


class ResearchArchiveTest(unittest.TestCase):
    def test_snapshot_is_independent_and_exclusive(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "engine"
            out = Path(tmp) / "archive"
            source.write_bytes(b"old")
            copy = research._snapshot(source, out)
            source.write_bytes(b"new")
            with self.assertRaises(FileExistsError):
                research._snapshot(source, out)
            self.assertEqual(copy.read_bytes(), b"old")

    def test_missing_input_never_creates_archive(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "archive"
            with self.assertRaises(FileNotFoundError):
                research._snapshot(Path(tmp) / "missing", out)
            self.assertFalse(out.exists())
