"""Contracts for the segment-differentiated speed-limit confirmation-matrix driver."""
from __future__ import annotations

import importlib.util
import math
from pathlib import Path
from unittest import TestCase

_PATH = Path(__file__).resolve().parents[1] / "benchmarks/vsl/segment_vsl/run.py"
_SPEC = importlib.util.spec_from_file_location("segment_vsl_run", _PATH)
run = importlib.util.module_from_spec(_SPEC)
assert _SPEC.loader is not None
_SPEC.loader.exec_module(run)

__all__ = []


def _summary_stub(gains, losses, responses):
    return {
        "gain_pct": {"mean": sum(gains) / len(gains), "ci95_low": gains[0], "ci95_high": gains[-1]},
        "pairs": [
            {"exit_loss_pct": loss, "response_observed": response}
            for loss, response in zip(losses, responses)
        ],
    }


class TestSegmentMatrix(TestCase):
    def test_plan_pulse_boundaries(self) -> None:
        shared = run.plan_for("stagger", "shared_vsl")
        segment = run.plan_for("stagger", "segment_vsl")
        self.assertEqual(shared, segment)
        self.assertEqual([(s["start_s"], s["end_s"], s["limit_kmh"])
                          for s in segment["segments"]],
                         [(0.0, 1200.0, 108.0), (1200.0, 1320.0, 60.0),
                          (1320.0, 3600.0, 108.0)])
        self.assertEqual(run._expected_window_limit(segment, 1200), 108.0)
        self.assertEqual(run._expected_window_limit(segment, 1230), 60.0)
        self.assertEqual(run._expected_window_limit(segment, 1320), 60.0)
        self.assertEqual(run._expected_window_limit(segment, 1350), 108.0)
        self.assertTrue(all(s["limit_kmh"] == 108.0
                            for s in run.plan_for("stagger", "fixed108")["segments"]))

    def test_targets_and_jobs(self) -> None:
        self.assertEqual(run.TARGETS_ARG, "2:1,2:2,2:3")
        self.assertEqual(len(run._jobs("dev")), 3 * 4 * 3)
        self.assertEqual(len(run._jobs("confirm")), 5 * 4 * 3)
        self.assertTrue(all(job["targets"] == "2:1,2:2,2:3"
                            for job in run._jobs("dev").values()))
        self.assertEqual(run.MECHANISMS["segment_vsl"], "segment")
        self.assertEqual(run.MECHANISMS["fixed108"], "shared")

    def test_stats_uses_t_interval(self) -> None:
        stats = run._stats([1.0, 2.0, 3.0, 4.0, 5.0])
        half = 2.776 * math.sqrt(2.5) / math.sqrt(5)
        self.assertAlmostEqual(stats["mean"], 3.0)
        self.assertAlmostEqual(stats["ci95_low"], 3.0 - half)
        self.assertAlmostEqual(stats["ci95_high"], 3.0 + half)

    def test_classify_order(self) -> None:
        self.assertEqual(run._classify(_summary_stub([-2.0, -1.0], [0.0, 0.0], [True, False])),
                         "inactive")
        self.assertEqual(run._classify(_summary_stub([-2.0, -1.0], [0.0, 2.1], [True, True])),
                         "exit_guard")
        self.assertEqual(run._classify(_summary_stub([0.5, 1.0], [0.0, 0.0], [True, True])),
                         "no_gain")
        self.assertEqual(run._classify(_summary_stub([1.2, 2.0], [0.0, 0.0], [True, True])),
                         "candidate")
        self.assertEqual(run._classify(_summary_stub([0.9, 2.0], [0.0, 0.0], [True, True])),
                         "inconclusive")

    def test_mechanism_verdict(self) -> None:
        self.assertEqual(run._mechanism_verdict(-10.0, -1.0), "segment_better")
        self.assertEqual(run._mechanism_verdict(1.0, 10.0), "shared_better")
        self.assertEqual(run._mechanism_verdict(-1.0, 1.0), "inconclusive")
        self.assertEqual(run._mechanism_verdict(-1.0, 0.0), "inconclusive")

    def test_summary_control_and_pulse_windows(self) -> None:
        rows = []
        for index in range(120):
            t = (index + 1) * 30
            pulse = 1200 < t <= 1320
            rows.append({
                "t": t,
                "limit": 60.0 if pulse else 108.0,
                "zone": 10, "zone_sum": 100_000_000,
                "latched": 5, "cap": 4, "over": 1,
                "target": 8, "target_sum": 80_000_000,
                "target_cap": 6, "target_over": 2,
                "flow": 1, "exits": 2, "vehicle_ticks": 100, "waiting": 50,
            })
        job = {"plan": run.plan_for("stagger", "segment_vsl")}
        summary = run._summary(rows, job)
        self.assertEqual(summary["exits"], 2 * 114)
        self.assertAlmostEqual(summary["cost_s"], 114 * 150 / 10.0)
        self.assertAlmostEqual(summary["effective_fraction"], 0.4)
        self.assertAlmostEqual(summary["over_limit_fraction"], 0.1)
        self.assertAlmostEqual(summary["target_effective_fraction"], 0.75)
        self.assertEqual(summary["pulse_windows"], 4)
        self.assertEqual(summary["pulse_zone_samples"], 40)
        self.assertAlmostEqual(summary["pulse_effective_fraction"], 0.4)
        self.assertEqual(summary["pulse_target_samples"], 32)
        self.assertAlmostEqual(summary["pulse_target_effective_fraction"], 0.75)
        self.assertAlmostEqual(summary["zone_speed_kmh"], 3.6 * 10_000_000 / 1e6)
        self.assertAlmostEqual(summary["target_speed_kmh"], 3.6 * 10_000_000 / 1e6)
