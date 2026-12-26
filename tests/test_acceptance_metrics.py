"""Regression tests for R5 acceptance verdicts and original-trajectory self-check."""
from __future__ import annotations

from contextlib import redirect_stdout
from io import StringIO
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))

import band_selfcheck
import r5_accept as ra

__all__ = []


def _healthy_metrics() -> dict:
    """Build a metric table with every official band satisfied."""
    st: dict = {"col": {}, "geo": {}}
    for name, (lo, hi, _unit) in ra.TARGETS.items():
        if name == "inject_edge1":
            st["inject_edge1"] = 0.726
        elif lo is not None and hi is not None:
            st["col"][name] = (lo + hi) / 2
        elif lo is not None:
            st["col"][name] = lo + 1.0
        else:
            st["col"][name] = hi - 1.0
    for name, mode in ra.METRIC_COHORT.items():
        st[mode][name] = st["col"][name]
    return st


class TestAcceptanceVerdicts(TestCase):
    """Invalid metrics must never be accepted as in-band."""

    def _run_selfcheck(self, st: dict) -> tuple[int, str]:
        with TemporaryDirectory() as tmp:
            orig = Path(tmp) / "orig.csv"
            orig.write_text("sim_time,vehicle_id,x,y\n", encoding="utf-8")
            with patch.object(band_selfcheck.ra, "metrics", return_value=st):
                out = StringIO()
                with redirect_stdout(out):
                    rc = band_selfcheck.main(["--orig", str(orig)])
                return rc, out.getvalue()

    def test_verdict_rejects_non_finite_and_missing(self) -> None:
        """NaN, +/-inf and missing values are failures; finite in-band values pass."""
        for bad in (None, float("nan"), float("inf"), float("-inf")):
            with self.subTest(value=bad):
                self.assertEqual(ra.verdict("merge_speed_ms", bad), "✗")
        self.assertEqual(ra.verdict("merge_speed_ms", 11.0), "✓")
        self.assertEqual(ra.verdict("merge_speed_ms", 1e9), "✗")

    def test_band_selfcheck_reports_each_invalid_metric_and_exits_nonzero(self) -> None:
        """Each invalid original metric gets a FAIL line and the gate exits nonzero."""
        st = _healthy_metrics()
        st["geo"]["merge_speed_ms"] = float("nan")
        st["geo"]["ramp_speed_ms"] = float("inf")
        del st["col"]["stop_events"]
        rc, out = self._run_selfcheck(st)
        self.assertEqual(rc, 1, out)
        for name in ("merge_speed_ms", "ramp_speed_ms", "stop_events"):
            self.assertIn(f"[FAIL] {name}", out)
        self.assertIn("缺值", out)

    def test_band_selfcheck_accepts_healthy_original(self) -> None:
        """A healthy original trajectory still passes unchanged."""
        rc, out = self._run_selfcheck(_healthy_metrics())
        self.assertEqual(rc, 0, out)
        self.assertNotIn("[FAIL]", out)
        self.assertIn("全部进带", out)
