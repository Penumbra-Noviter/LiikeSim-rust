"""Tests for repeat-level uncertainty on Java/Rust exit counts."""
from __future__ import annotations

import json
import math
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/vsl"))
import repeat_stats as rs

__all__ = []


def _rows(speed: int, values: list[int], engine: str = "java", demand: int = 100) -> list[dict]:
    rows = []
    for task, exits in enumerate(values):
        for window in range(114):
            per = exits // 114 + (1 if window < exits % 114 else 0)
            rows.append({
                "engine": engine, "demand_pct": str(demand), "speed_kmh": str(speed),
                "task_id": f"{engine}_{speed}_{task}", "exit_count": str(per),
                "reward": "1.5" if speed == 90 else "1.0",
                "stop_event_count": "0",
            })
    return rows


class TestRepeatStats(TestCase):
    def test_group_runs_sums_exits_and_means_reward(self) -> None:
        rows = _rows(90, [3147, 3115, 3158]) + _rows(108, [3166, 3007, 3199])
        grouped = rs.group_runs(rows, engine="java", demand=100)
        self.assertEqual(len(grouped[90]), 3)
        self.assertEqual(sorted(t["exits"] for t in grouped[90]), [3115.0, 3147.0, 3158.0])
        self.assertEqual(grouped[90][0]["reward"], 1.5)
        self.assertEqual(sorted(t["exits"] for t in grouped[108]), [3007.0, 3166.0, 3199.0])
        # Other engine / demand rows are ignored.
        self.assertEqual(rs.group_runs(_rows(90, [1], engine="rust"), engine="java", demand=100), {})
        self.assertEqual(rs.group_runs(_rows(90, [1], demand=125), engine="java", demand=100), {})

    def test_describe_uses_sample_sd_and_range(self) -> None:
        result = rs.describe([10.0, 20.0, 30.0])
        self.assertEqual(result["n"], 3)
        self.assertEqual(result["mean"], 20.0)
        self.assertAlmostEqual(result["sd"], math.sqrt(100.0))
        self.assertEqual((result["min"], result["max"], result["spread"]), (10.0, 30.0, 20.0))
        with self.assertRaises(ValueError):
            rs.describe([])

    def test_welch_ci_reflects_overlap_and_separation(self) -> None:
        clear = rs.welch_ci([10.0, 11.0, 12.0], [20.0, 21.0, 22.0])
        self.assertLess(clear["diff"], 0)
        self.assertLess(clear["high"], 0)
        self.assertGreater(clear["df"], 0)
        self.assertGreater(clear["t_critical"], 1.96)
        overlap = rs.welch_ci([3007.0, 3166.0, 3199.0], [3115.0, 3147.0, 3158.0])
        self.assertLessEqual(overlap["low"], 0)
        self.assertGreaterEqual(overlap["high"], 0)
        # Zero variance inside both groups: degenerate zero-width interval.
        same = rs.welch_ci([5.0, 5.0], [5.0, 5.0])
        self.assertEqual((same["low"], same["high"], same["se"]), (0.0, 0.0, 0.0))
        with self.assertRaises(ValueError):
            rs.welch_ci([1.0], [2.0, 3.0])
        with self.assertRaises(ValueError):
            rs.welch_ci([1.0, 2.0], [2.0, 3.0], alpha=0.10)

    def test_permutation_is_deterministic_and_bounded(self) -> None:
        a = [2749.0, 2757.0, 2770.0]
        b = [2884.0, 2891.0, 2885.0]
        first = rs.permutation_test(a, b, seed=7, resamples=500)
        second = rs.permutation_test(a, b, seed=7, resamples=500)
        self.assertEqual(first, second)
        # 3 vs 3 fully separated: two-sided permutation minimum is 2/C(6,3) = 0.1.
        self.assertLessEqual(first["p_two_sided"], 0.1)
        self.assertGreaterEqual(first["p_two_sided"], 1 / 501)
        noisy = rs.permutation_test([1.0, 10.0, 20.0], [5.0, 8.0, 25.0], seed=7, resamples=300)
        self.assertGreater(noisy["p_two_sided"], 0.05)
        with self.assertRaises(ValueError):
            rs.permutation_test([1.0], [2.0], resamples=10)
        with self.assertRaises(ValueError):
            rs.permutation_test([1.0, 2.0], [2.0, 3.0], resamples=0)

    def test_compare_speeds_decision(self) -> None:
        by_speed = {90: rs.group_runs(_rows(90, [100, 101, 102]), engine="java", demand=100)[90],
                    108: rs.group_runs(_rows(108, [80, 81, 82]), engine="java", demand=100)[108]}
        result = rs.compare_speeds(by_speed, 90, 108, seed=1, resamples=200)
        self.assertLessEqual(result["permutation"]["p_two_sided"], 0.1)
        self.assertEqual(result["decision"], "CI excludes 0")
        overlap = {90: by_speed[90], 108: by_speed[90]}
        result = rs.compare_speeds(overlap, 90, 108, seed=1, resamples=200)
        self.assertIn("cannot distinguish", result["decision"])
        with self.assertRaises(ValueError):
            rs.compare_speeds(by_speed, 60, 108)

    def test_cli_writes_json(self) -> None:
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "cross_windows.csv"
            import csv
            rows = _rows(90, [100, 101, 102]) + _rows(108, [80, 81, 82])
            with path.open("w", newline="", encoding="utf-8") as handle:
                writer = csv.DictWriter(handle, fieldnames=list(rows[0]))
                writer.writeheader()
                writer.writerows(rows)
            out = Path(tmp) / "stats.json"
            self.assertEqual(rs.main([str(path), "--out", str(out), "--resamples", "200"]), 0)
            payload = json.loads(out.read_text(encoding="utf8"))
            self.assertEqual(payload["engine"], "java")
            self.assertEqual(payload["speeds"]["90"]["n"], 3)
            self.assertEqual(payload["comparison"]["decision"], "CI excludes 0")
