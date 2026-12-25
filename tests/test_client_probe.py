"""T-1046 client protocol-floor probe guards."""
from __future__ import annotations

import sys
from pathlib import Path
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benchmarks/alignment"))
import client_probe as cp  # noqa: E402

__all__ = []


class TestClientProbe(TestCase):
    def test_request_plan_matches_baseline_loop(self) -> None:
        self.assertEqual(cp.request_plan(3600.0, 0.1, 1.0), (36000, 10))
        self.assertEqual(cp.request_plan(60.0, 0.2, 2.0), (300, 10))

    def test_request_plan_rejects_non_positive_or_non_finite(self) -> None:
        for values in ((0.0, 0.1, 1.0), (60.0, 0.0, 1.0), (60.0, 0.1, 0.0),
                       (float("nan"), 0.1, 1.0), (60.0, 0.1, float("inf"))):
            with self.assertRaises(ValueError):
                cp.request_plan(*values)

    def test_summarize_step_times(self) -> None:
        summary = cp.summarize_step_times([0.001, 0.003, 0.002, 0.004])
        self.assertEqual(summary["count"], 4)
        self.assertAlmostEqual(summary["sum_s"], 0.010, places=6)
        self.assertAlmostEqual(summary["p50_ms"], 3.0, places=3)
        self.assertAlmostEqual(summary["max_ms"], 4.0, places=3)
        self.assertEqual(cp.summarize_step_times([])["count"], 0)
