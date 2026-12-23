"""逐字段对拍回归。可由 pytest 或标准库 unittest 执行。"""
from __future__ import annotations

import io
import sys
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import MagicMock, patch

__all__ = []

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import m1_parity_diff as m1
import orig_cmd_probe as probe


class TestParity(unittest.TestCase):
    """覆盖真实落位差、冻结失效和字段缺失。"""

    def test_landing_and_freeze(self) -> None:
        """落位允许 XY 回投舍入，步进后仍须冻结。"""
        for landed, end, want in [
            (34.5382, 34.5382, True), (34.5382, 34.5383, False),
            (34.6, 34.6, False), (34.6, 34.5381, False),
            (None, None, False), (34.5381, None, False),
        ]:
            with self.subTest(landed=landed, end=end):
                ctx = MagicMock()
                ctx.await_pick.return_value = (None, {})
                ctx.await_pick_many.return_value = (["a", "b"], {})
                ctx.snap.side_effect = [
                    {"a": {"position": 1}, "b": {"position": p}}
                    for p in (34.5381, landed, end)
                ]
                probe._phase_move(ctx)
                calls = ctx.cmd_file.return_value.check.call_args_list
                results = {c.args[0]: c.args[2] for c in calls}
                self.assertIs(results["frozen_0"], True)
                self.assertIs(results["frozen_1"], want)

    def test_missing_field_with_unchanged_total(self) -> None:
        """只缺一侧时并集仍为 177，不能只校验行数。"""
        golden = Path(probe.__file__).resolve().parents[1] / probe.DEFAULT_OUT
        with TemporaryDirectory() as tmp, redirect_stdout(io.StringIO()):
            for change in ("none", "missing", "skip", "wrong_count"):
                with self.subTest(change=change):
                    original = m1._load_docs(str(golden))
                    ours = m1._load_docs(str(golden))
                    checks = ours["moveMultipleVehicles"]["checks"]
                    if change == "missing":
                        del checks["frozen_1"]
                    elif change == "skip":
                        checks["frozen_1"]["kind"] = "skip"
                    count = "176" if change == "wrong_count" else "177"
                    with patch.object(m1, "_load_docs", side_effect=[original, ours]):
                        rc = m1.main(["--ours-dir", tmp, "--expect-checks", count,
                                      "--log", str(Path(tmp) / "diff.log")])
                    self.assertEqual(rc, 0 if change == "none" else 1)
