"""Check the read-only existing-permissions audit calculations."""
from __future__ import annotations

import math
import sys
from pathlib import Path
from unittest import TestCase

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/vsl"))
import audit_existing_permissions as audit

__all__ = []


class TestExistingPermissionsAudit(TestCase):
    def test_stats_uses_paired_t_interval(self) -> None:
        stats = audit._stats([1.0, 2.0, 3.0, 4.0, 5.0])
        half = 2.776 * math.sqrt(2.5) / math.sqrt(5)
        self.assertEqual(stats["n"], 5)
        self.assertAlmostEqual(stats["mean"], 3.0)
        self.assertAlmostEqual(stats["ci95_low"], 3.0 - half)
        self.assertAlmostEqual(stats["ci95_high"], 3.0 + half)

    def test_pair_metric_signs(self) -> None:
        m = audit._pair_metrics(
            {"cost_s": 100.0, "exits": 100},
            {"cost_s": 90.0, "exits": 98, "traffic_windows": 4, "windows": 4})
        self.assertAlmostEqual(m["gain_pct"], 10.0)
        self.assertAlmostEqual(m["exit_loss_pct"], 2.0)
        self.assertEqual(m["active_windows"], 4)

    def test_positive_region_requires_gain_exit_and_response(self) -> None:
        pairs = [
            {"gain_pct": 3.0, "exit_loss_pct": 0.0, "cost_delta_s": -3.0, "active_windows": 4},
            {"gain_pct": 4.0, "exit_loss_pct": 1.0, "cost_delta_s": -4.0, "active_windows": 4},
            {"gain_pct": 5.0, "exit_loss_pct": 0.5, "cost_delta_s": -5.0, "active_windows": 4},
        ]
        rec = audit._group_record(study="test", group="g", arm="a", window="w", pairs=pairs)
        self.assertTrue(rec["positive_region"])
        self.assertTrue(rec["gain_ci_low_gt_1pct"])
        self.assertTrue(rec["exit_loss_le_2pct"])

        bad_exit = [dict(p) for p in pairs]
        bad_exit[0]["exit_loss_pct"] = 2.5
        rec = audit._group_record(study="test", group="g", arm="a", window="w",
                                  pairs=bad_exit)
        self.assertFalse(rec["positive_region"])
        self.assertFalse(rec["exit_loss_le_2pct"])

        bad_resp = [dict(p) for p in pairs]
        for p in bad_resp:
            p["active_windows"] = 0
        rec = audit._group_record(study="test", group="g", arm="a", window="w",
                                  pairs=bad_resp)
        self.assertFalse(rec["positive_region"])
        self.assertFalse(rec["response_observed"])

        bad_gain = [dict(p) for p in pairs]
        for p in bad_gain:
            p["gain_pct"] = 0.5
        rec = audit._group_record(study="test", group="g", arm="a", window="w",
                                  pairs=bad_gain)
        self.assertFalse(rec["positive_region"])

    def test_loo_nearest_centroid_separates_and_defaults_negative(self) -> None:
        rows = [{"x": 1.0}, {"x": 2.0}, {"x": 10.0}, {"x": 11.0}]
        self.assertEqual(
            audit._loo_nearest_centroid(rows, ["x"], [0, 0, 1, 1]),
            [0, 0, 1, 1])
        self.assertEqual(
            audit._loo_nearest_centroid(rows, ["x"], [0, 0, 0, 0]),
            [0, 0, 0, 0])

    def test_exact_permutation_count_and_replay_sign(self) -> None:
        rows = [{"x": 1.0}, {"x": 2.0}, {"x": 10.0}, {"x": 11.0}]
        perm = audit._exact_perm_accuracy(rows, ["x"], [0, 0, 1, 1], 1.0)
        self.assertEqual(perm["n_permutations"], 6)
        self.assertEqual(perm["max_accuracy"], 1.0)
        replay = audit._replay_gain(
            [{"demand_pct": "75", "pair": "A", "arm": "lead"}],
            {("75", "A"): 100.0}, {("75", "A", "lead"): 90.0}, [1])
        self.assertAlmostEqual(replay["cost_delta_s"], -10.0)
        self.assertAlmostEqual(replay["gain_pct"], 10.0)
