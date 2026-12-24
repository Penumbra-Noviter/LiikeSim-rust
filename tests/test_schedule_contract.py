"""Shared schedule contract and producer-side fail-fast checks (TD-276)."""
from __future__ import annotations

import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benchmarks/vsl"))
import schedule_contract as sc
import trip_runner as tr
import vsl_diagnostics as vd

__all__ = []


class TestScheduleContract(TestCase):
    def test_schedule_rejects_grid_negative_limit_and_extra_keys(self) -> None:
        bad = [
            [{"start_s": 0.0, "end_s": 0.25, "limit_kmh": 108.0}],
            [{"start_s": 0.0, "end_s": 12.0, "limit_kmh": -1.0}],
            [{"start_s": 0.0, "end_s": 12.0, "limit_kmh": 108.0, "extra": 1}],
            [{"start_s": 0.0, "end_s": 12.0, "limit_kmh": 108.0},
             {"start_s": 12.5, "end_s": 24.0, "limit_kmh": 60.0}],
            {"segments": [{"start_s": 0.0, "end_s": 12.0, "limit_kmh": 108.0}], "oops": 1},
        ]
        for raw in bad:
            with self.subTest(raw=raw):
                with self.assertRaises(ValueError):
                    sc.validate_schedule(raw)
                with self.assertRaises(ValueError):
                    vd.validate_schedule(raw)
        good = sc.validate_schedule({"segments": [
            {"start_s": 0.0, "end_s": 10.0, "limit_kmh": 108.0},
            {"start_s": 10.0, "end_s": 20.0, "limit_kmh": 60.0},
        ]})
        self.assertEqual([s["limit_kmh"] for s in good], [108.0, 60.0])
        self.assertEqual(
            sc.validate_schedule([{"start_s": 0.0, "end_s": 12.0, "limit_kmh": 108.0}]),
            [{"start_s": 0.0, "end_s": 12.0, "limit_kmh": 108.0}],
        )

    def test_policy_log_producer_rejects_rules_rust_would_reject(self) -> None:
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "windows.jsonl"
            rows = [
                {"event": "window", "window_start": 180.05, "window_end": 210.05,
                 "speed_limit_kmh": 108.0},
            ]
            path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf8")
            with self.assertRaises(ValueError):
                sc.schedule_from_policy_log(path)
            with self.assertRaises(ValueError):
                tr.schedule_from_policy_log(path)
            rows[0].update(window_start=180.0, window_end=210.0, speed_limit_kmh=-5.0)
            path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf8")
            with self.assertRaises(ValueError):
                sc.schedule_from_policy_log(path)

    def test_build_run_validates_schedule_before_creating_output(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            out = root / "run"
            invalid = [
                {"start_s": 0.0, "end_s": 180.0, "limit_kmh": 108.0},
                {"start_s": 180.0, "end_s": 180.05, "limit_kmh": 108.0},
            ]
            with self.assertRaises(ValueError):
                tr.build_run(
                    out, net_source=root / "missing.xml", scenario=None,
                    seeds={"ls_seed": "default", "demand_seed": "default"},
                    policy={"type": "fixed", "speed_kmh": 108.0}, policy_id="fixed-108",
                    schedule=invalid, preheat=180.0, max_s=180.05, window_s=30.0,
                    edge=4, exe=root / "missing.exe",
                )
            self.assertFalse(out.exists())
            with self.assertRaises(ValueError):
                tr.build_run(
                    out, net_source=root / "missing.xml", scenario=None,
                    seeds={"ls_seed": "default", "demand_seed": "default"},
                    policy={"type": "fixed", "speed_kmh": 108.0}, policy_id="fixed-108",
                    schedule=[{"start_s": 0.0, "end_s": 180.0, "limit_kmh": 108.0}],
                    preheat=180.0, max_s=3600.0, window_s=30.0, edge=4,
                    exe=root / "missing.exe",
                )
            self.assertFalse(out.exists())
