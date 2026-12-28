"""Tests for the preregistered highM dynamic VSL cross-engine response matrix."""
from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benchmarks/vsl/dynamic_response"))
import run as dr

__all__ = []


def _rows_for_arm(arm: str) -> list[dict]:
    limits = {"fixed108": [108] * 5,
              "dyn": [108, 60, 108, 90, 108]}[arm]
    rows = []
    for index in range(5):
        start = 120.0 * index
        for offset in range(120):
            t = start + offset + 1
            rows.append({
                "t_s": float(t), "segment": index, "speed_limit_kmh": limits[index],
                "target_kmh": float(limits[index]), "broadcast_kmh": float(limits[index]),
                "broadcast_time_s": float(t) + 0.1,
                "zone_count": 2, "zone_mean_ms": 25.0, "zone_p90_ms": 28.0,
                "zone_max_ms": 30.0, "over_limit_count": 0, "over_limit_ratio": 0.0,
                "lanes": {"3:1": {"count": 1, "speed_sum": 25.0, "over_limit": 0},
                          "2:2": {"count": 1, "speed_sum": 25.0, "over_limit": 0}},
                "types": {"家用小轿车": {"count": 2, "speed_sum": 50.0, "over_limit": 0}},
                "zone_ids": [], "pending_exit_ids": [],
            })
    return rows


def _result_rows(engine: str, values: dict[str, list[float]]) -> list[dict]:
    rows = []
    for rep in ("r1", "r2", "r3"):
        for wid in ("w0", "w1", "w2", "w3", "w4"):
            rows.append({
                "engine": engine, "arm": "fixed108", "rep": rep, "seed": rep,
                "window": wid, "limit_kmh": 108.0, "zone_samples": 10,
                "zone_mean_kmh": 100.0, "zone_p90_kmh": 105.0, "zone_max_kmh": 108.0,
                "over_limit_ratio": 0.1, "target_delay_s": 1.0, "broadcast_delay_s": 1.0,
                "target_all_match": True, "broadcast_all_match": True,
                "lanes_covered": "3:1", "vehicle_types": "家用小轿车",
            })
    for rep in ("r1", "r2", "r3"):
        for i, wid in enumerate(("w0", "w1", "w2", "w3", "w4")):
            rows.append({
                "engine": engine, "arm": "dyn", "rep": rep, "seed": rep,
                "window": wid, "limit_kmh": [108, 60, 108, 90, 108][i],
                "zone_samples": 10, "zone_mean_kmh": values[wid],
                "zone_p90_kmh": 105.0, "zone_max_kmh": 108.0,
                "over_limit_ratio": 0.1, "target_delay_s": 1.0, "broadcast_delay_s": 1.0,
                "target_all_match": True, "broadcast_all_match": True,
                "lanes_covered": "3:1", "vehicle_types": "家用小轿车",
            })
    return rows


class TestDynamicResponse(unittest.TestCase):
    def test_preregistration_schedule_and_tasks(self) -> None:
        prereg = dr.load_preregistration()
        arms = {a["id"]: a for a in prereg["arms"]}
        self.assertEqual([s["limit_kmh"] for s in arms["dyn"]["segments"]],
                         [108.0, 60.0, 108.0, 90.0, 108.0])
        windows = dr._windows(prereg)
        self.assertEqual(len(windows), 5)
        self.assertEqual([dr.arm_window_limit(arms["dyn"], s, e) for _, s, e in windows],
                         [108.0, 60.0, 108.0, 90.0, 108.0])
        self.assertEqual([dr.arm_window_limit(arms["fixed108"], s, e) for _, s, e in windows],
                         [108.0] * 5)
        tasks = dr.plan_tasks(prereg, 7310, 7000)
        self.assertEqual(len(tasks), prereg["runs"]["expected_total_runs"])
        self.assertEqual(len({t["id"] for t in tasks}), len(tasks))
        self.assertEqual(len({t["port"] for t in tasks if t["engine"] == "rust"}), 6)
        self.assertEqual(dr._hash(ROOT / "networks/highM.xml"),
                         prereg["network"]["sha256_wrapper"])

    def test_window_metrics_follow_frozen_definitions(self) -> None:
        rows = [dict(r) for r in _rows_for_arm("dyn") if 120 < r["t_s"] <= 240]
        metrics = dr.window_metrics(rows, 120.0, 240.0, 60.0)
        self.assertEqual(metrics["rows"], 120)
        self.assertEqual(metrics["zone_samples"], 240)
        self.assertAlmostEqual(metrics["zone_mean_kmh"], 25.0 * 3.6)
        self.assertAlmostEqual(metrics["over_limit_ratio"], 0.0)
        self.assertEqual(metrics["target_delay_s"], 1.0)
        self.assertEqual(metrics["broadcast_delay_s"], 1.0)
        self.assertTrue(metrics["target_all_match"])
        self.assertEqual(metrics["lanes_covered"], "2:2,3:1")
        self.assertEqual(metrics["vehicle_types"], "家用小轿车")
        broken = rows[:-1]
        self.assertTrue(dr.window_metrics(broken, 120.0, 240.0, 60.0)["window_errors"])
        rows[0]["target_kmh"] = 108.0
        metrics = dr.window_metrics(rows, 120.0, 240.0, 60.0)
        self.assertFalse(metrics["target_all_match"])

    def test_effects_supported_partial_conflict_invalid(self) -> None:
        java = {"w0": 100.0, "w1": 80.0, "w2": 97.0, "w3": 90.0, "w4": 99.0}
        rust = {"w0": 98.0, "w1": 78.0, "w2": 95.0, "w3": 88.0, "w4": 97.0}
        rows = _result_rows("java", java) + _result_rows("rust", rust)
        effects = dr.compute_effects(rows)
        by_engine = {e["engine"]: e for e in effects}
        self.assertAlmostEqual(by_engine["java"]["d60_kmh"], -20.0)
        self.assertAlmostEqual(by_engine["java"]["d90_kmh"], -10.0)
        self.assertAlmostEqual(by_engine["java"]["r60_kmh"], 17.0)
        self.assertAlmostEqual(by_engine["java"]["r90_kmh"], 9.0)
        self.assertTrue(all(e["all_pass"] for e in effects))
        verdict, conflicts, _ = dr.classify_verdict(effects, {})
        self.assertEqual((verdict, conflicts), ("supported", []))

        flat = {"w0": 100.0, "w1": 99.0, "w2": 100.0, "w3": 95.0, "w4": 96.0}
        partial_rows = _result_rows("java", java) + _result_rows("rust", flat)
        effects = dr.compute_effects(partial_rows)
        verdict, conflicts, _ = dr.classify_verdict(effects, {})
        self.assertEqual(verdict, "partial")
        self.assertEqual(conflicts, [])

        flipped = {"w0": 98.0, "w1": 104.0, "w2": 95.0, "w3": 88.0, "w4": 97.0}
        conflict_rows = _result_rows("java", java) + _result_rows("rust", flipped)
        effects = dr.compute_effects(conflict_rows)
        verdict, conflicts, _ = dr.classify_verdict(effects, {"x": ["boom"]})
        self.assertEqual(verdict, "invalid")
        verdict, conflicts, _ = dr.classify_verdict(effects, {})
        self.assertEqual(verdict, "conflict")
        self.assertIn("D60", conflicts)
        self.assertIn("R60", conflicts)

    def test_audit_run_gates(self) -> None:
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            run_dir = out / "runs" / "rust_dyn_default"
            run_dir.mkdir(parents=True)
            samples = _rows_for_arm("dyn")
            samples_path = run_dir / "samples.jsonl"
            samples_path.write_text(
                "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in samples),
                encoding="utf-8")
            prereg = dr.load_preregistration()
            inputs = {"exe": {"sha256": "e" * 64}, "jar": {"sha256": "j" * 64}}
            run = {
                "engine": "rust", "arm": "dyn", "rep": "default",
                "seed": "default", "status": "valid", "errors": [],
                "net_sha256": prereg["network"]["sha256_wrapper"],
                "engine_sha256": "e" * 64, "samples_sha256": dr._hash(samples_path),
                "time_checks_ok": True, "sentinel_ok": True, "limit_set_ok": True,
            }
            (run_dir / "run.json").write_text(json.dumps(run), encoding="utf-8")
            task = {"id": "rust_dyn_default", "engine": "rust", "arm": "dyn",
                    "rep": "default", "seed": "default"}
            errors, rows = dr.audit_run(run_dir, task, prereg, inputs,
                                        dr._windows(prereg))
            self.assertEqual(errors, [])
            self.assertEqual(len(rows), 5)
            samples[150]["target_kmh"] = 108.0
            samples_path.write_text(
                "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in samples),
                encoding="utf-8")
            run["samples_sha256"] = dr._hash(samples_path)
            (run_dir / "run.json").write_text(json.dumps(run), encoding="utf-8")
            errors, _ = dr.audit_run(run_dir, task, prereg, inputs,
                                     dr._windows(prereg))
            self.assertTrue(any("target" in message for message in errors))
            samples = _rows_for_arm("dyn")
            for row in samples:
                if 120 < row["t_s"] <= 240:
                    row["zone_count"] = 0
                    row["zone_mean_ms"] = None
            samples_path.write_text(
                "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in samples),
                encoding="utf-8")
            run["samples_sha256"] = dr._hash(samples_path)
            (run_dir / "run.json").write_text(json.dumps(run), encoding="utf-8")
            errors, _ = dr.audit_run(run_dir, task, prereg, inputs,
                                     dr._windows(prereg))
            self.assertTrue(any("w1" in message and "zone" in message for message in errors))
