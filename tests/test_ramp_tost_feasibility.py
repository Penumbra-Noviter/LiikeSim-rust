"""Offline TOST feasibility audit tests (synthetic fixtures + optional local archive)."""
from __future__ import annotations

import csv
import math
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase, skipUnless

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))
if str(ROOT / "benchmarks/model_validation") not in sys.path:
    sys.path.insert(0, str(ROOT / "benchmarks/model_validation"))

from benchmarks.experiments.analysis import welch_ci  # noqa: E402
import ramp_tost_feasibility as audit  # noqa: E402

__all__ = []

FIELDS = (
    "run_id", "engine", "demand_id", "arm_id", "seed", "repeat", "rerun", "status",
    "primary_metric", "zone_mean_speed_ms", "direction", "ranking", "conservation_ok",
    "truncated", "remaining_end", "exits",
)


def _row(run_id: str, engine: str, demand: str, arm: str, primary: float,
         zone: float = 15.0, exits: float = 100.0, **extra: object) -> dict[str, object]:
    row: dict[str, object] = {
        "run_id": run_id, "engine": engine, "demand_id": demand, "arm_id": arm,
        "seed": "default" if engine == "rust" else "", "repeat": "" if engine == "rust" else "r1",
        "rerun": "False", "status": "valid", "primary_metric": primary,
        "zone_mean_speed_ms": zone, "direction": "direction_full_match",
        "ranking": "rank_full_match", "conservation_ok": "True",
        "truncated": "False", "remaining_end": "0", "exits": exits,
    }
    row.update(extra)
    return row


def _write_csv(path: Path, rows: list[dict[str, object]]) -> None:
    with path.open("w", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=FIELDS)
        writer.writeheader()
        writer.writerows(rows)


class WelchIntervalTest(TestCase):
    def test_welch_90_percent_interval_matches_exact_t_quantile(self) -> None:
        result = welch_ci([1, 2, 3, 4, 5], [11, 12, 13, 14, 15], 0.10)
        self.assertAlmostEqual(result["diff"], -10.0)
        self.assertAlmostEqual(result["se"], 1.0, places=12)
        self.assertAlmostEqual(result["df"], 8.0, places=12)
        self.assertAlmostEqual(result["t_critical"], 1.8595480375308968, places=10)
        self.assertAlmostEqual(result["ci_low"], -10.0 - 1.8595480375308968, places=10)
        self.assertAlmostEqual(result["ci_high"], -10.0 + 1.8595480375308968, places=10)
        default = welch_ci([1, 2, 3, 4, 5], [11, 12, 13, 14, 15], 0.05)
        self.assertAlmostEqual(default["t_critical"], 2.306004135, places=6)
        self.assertLess(result["ci_high"] - result["ci_low"], default["ci_high"] - default["ci_low"])

    def test_welch_rejects_bad_alpha_and_samples(self) -> None:
        for alpha in (0.0, 1.0, -0.1, math.nan, math.inf):
            with self.subTest(alpha=alpha):
                with self.assertRaises(ValueError):
                    welch_ci([1, 2], [3, 4], alpha)
        with self.assertRaises(ValueError):
            welch_ci([1], [3, 4], 0.10)


class TostVerdictTest(TestCase):
    def test_verdict_rules(self) -> None:
        self.assertEqual(audit.tost_verdict(0.1, 0.8, 0.5, 1.0), "equivalent")
        self.assertEqual(audit.tost_verdict(1.2, 2.0, 1.5, 1.0), "not_equivalent")
        self.assertEqual(audit.tost_verdict(-2.0, -1.2, -1.5, 1.0), "not_equivalent")
        self.assertEqual(audit.tost_verdict(0.2, 1.5, 0.5, 1.0), "insufficient_evidence")
        self.assertEqual(audit.tost_verdict(-1.5, -0.2, -0.5, 1.0), "insufficient_evidence")

    def test_verdict_requires_positive_bound(self) -> None:
        for delta in (0.0, -1.0, math.nan):
            with self.assertRaises(ValueError):
                audit.tost_verdict(-0.5, 0.5, 0.0, delta)


class RequiredNTest(TestCase):
    def test_zero_diff_matches_normal_power_formula(self) -> None:
        n = audit.required_n_per_arm(1.0, 0.0, 1.0, 1.0)
        self.assertEqual(n, 18)
        self.assertLess(audit._tost_power(1.0, 0.0, 1.0, 1.0, 17), 0.80)
        self.assertGreaterEqual(audit._tost_power(1.0, 0.0, 1.0, 1.0, 18), 0.80)

    def test_required_n_grows_with_smaller_bound_and_observed_diff(self) -> None:
        base = audit.required_n_per_arm(1.0, 0.0, 1.0, 1.0)
        wider = audit.required_n_per_arm(2.0, 0.0, 1.0, 1.0)
        shifted = audit.required_n_per_arm(1.0, 0.5, 1.0, 1.0)
        close = audit.required_n_per_arm(1.0, 0.9, 1.0, 1.0)
        self.assertIsNotNone(base)
        self.assertLess(wider, base)
        self.assertGreater(shifted, base)
        self.assertGreater(close, shifted)

    def test_required_n_none_when_observed_diff_reaches_bound(self) -> None:
        self.assertIsNone(audit.required_n_per_arm(1.0, 1.0, 1.0, 1.0))
        self.assertIsNone(audit.required_n_per_arm(1.0, -1.5, 1.0, 1.0))
        self.assertEqual(audit.required_n_per_arm(1.0, 0.5, 0.0, 0.0), 2)
        self.assertIsInstance(audit.required_n_per_arm(1.0, 0.0, 1e9, 1e9), int)

    def test_required_n_validates_inputs(self) -> None:
        for delta in (0.0, -1.0, math.nan):
            with self.assertRaises(ValueError):
                audit.required_n_per_arm(delta, 0.0, 1.0, 1.0)
        with self.assertRaises(ValueError):
            audit.required_n_per_arm(1.0, 0.0, -1.0, 1.0)
        with self.assertRaises(ValueError):
            audit.required_n_per_arm(1.0, math.inf, 1.0, 1.0)


class AuditSyntheticTest(TestCase):
    def _fixture(self) -> list[dict[str, object]]:
        rows = []
        for engine, values in (("rust", (10.0, 11.0)), ("java", (10.0, 10.0, 10.0))):
            for index, value in enumerate(values, 1):
                rows.append(_row(f"a-{engine}-{index}", engine, "d_low", "fixed-108", value))
        for engine, values in (("rust", (20.0, 21.0)), ("java", (10.0, 10.0, 10.0))):
            for index, value in enumerate(values, 1):
                rows.append(_row(f"b-{engine}-{index}", engine, "d_high", "fixed-60",
                                 value, zone=12.0, exits=50.0))
        rows.append(_row("rerun", "rust", "d_low", "fixed-108", 999.0, rerun="True"))
        rows.append(_row("trunc", "java", "d_high", "fixed-60", 10.0, zone=12.0, exits=50.0,
                         truncated="True", remaining_end=3))
        return rows

    def test_audit_excludes_rerun_and_reports_cells(self) -> None:
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "metrics_by_run.csv"
            _write_csv(path, self._fixture())
            result = audit.audit(path)
        self.assertEqual(result["data"]["rows_total"], 12)
        self.assertEqual(result["data"]["rows_used"], 11)
        self.assertEqual(result["data"]["rerun_excluded"], 1)
        self.assertEqual(result["data"]["conservation_ok"], 11)
        self.assertEqual(result["data"]["truncated_runs"][0]["run_id"], "trunc")
        self.assertEqual(result["data"]["cells"], 2)
        low, high = result["cells"]
        self.assertEqual((low["demand_id"], low["arm_id"]), ("d_low", "fixed-108"))
        self.assertAlmostEqual(low["diff"], 0.5)
        self.assertAlmostEqual(low["rel_pct"], 5.0)
        self.assertEqual(low["bounds"]["5"]["verdict"], "not_equivalent")
        self.assertEqual(high["bounds"]["10"]["verdict"], "not_equivalent")
        self.assertIsNone(high["bounds"]["10"]["required_n_observed_diff"])
        self.assertIn("zone_mean_speed_ms", high["secondary"])
        self.assertAlmostEqual(high["secondary"]["exits"]["diff"], 0.0)
        self.assertEqual(result["summary"]["2"]["not_equivalent"], 2)

    def test_audit_rejects_incomplete_or_unsafe_inputs(self) -> None:
        cases = {
            "conservation": lambda rows: rows[0].update(conservation_ok="False"),
            "duplicate": lambda rows: rows.append(dict(rows[0])),
            "single_rust": lambda rows: rows.remove(rows[0]),
            "non_valid": lambda rows: rows.append(
                _row("bad", "rust", "d_low", "fixed-108", 10.0, status="failed")),
            "bad_number": lambda rows: rows[0].update(primary_metric="nan"),
            "truncate_require_empty": lambda rows: rows[0].update(
                truncated="True", remaining_end="2"),
        }
        for name, mutate in cases.items():
            with self.subTest(name=name), TemporaryDirectory() as tmp:
                rows = self._fixture()
                mutate(rows)
                path = Path(tmp) / "metrics_by_run.csv"
                _write_csv(path, rows)
                with self.assertRaises(ValueError):
                    audit.audit(path)


REAL_CSV = ROOT / "runs/v040_formal_v4/metrics_by_run.csv"


@skipUnless(REAL_CSV.is_file(), "local v4 formal archive not present")
class AuditRealArchiveTest(TestCase):
    def test_v4_archive_summary_is_stable(self) -> None:
        result = audit.audit(REAL_CSV)
        self.assertEqual(result["data"]["rows_total"], 469)
        self.assertEqual(result["data"]["rows_used"], 468)
        self.assertEqual(result["data"]["rerun_excluded"], 1)
        self.assertEqual(result["data"]["cells"], 9)
        self.assertEqual(result["summary"]["2"]["not_equivalent"], 9)
        self.assertEqual(result["summary"]["5"],
                         {"equivalent": 0, "insufficient_evidence": 1,
                          "not_equivalent": 8, "required_n_unattainable_cells": 8})
        self.assertEqual(result["summary"]["10"],
                         {"equivalent": 1, "insufficient_evidence": 1,
                          "not_equivalent": 7, "required_n_unattainable_cells": 7})
        cell = next(c for c in result["cells"]
                    if c["demand_id"] == "d_low" and c["arm_id"] == "fixed-108")
        self.assertAlmostEqual(cell["rel_pct"], 3.48296, places=4)
        self.assertEqual(cell["bounds"]["10"]["verdict"], "equivalent")
