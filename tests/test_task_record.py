"""Tests for the shared task record (ADR-22)."""
from __future__ import annotations

import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/vsl"))
import task_record as tr

__all__ = []


def _config(**overrides: object) -> dict:
    config = {
        "net": "highM.xml",
        "net_sha256": "abc",
        "demand_pct": 100,
        "speed_kmh": 108,
        "client_seed": 42,
        "sim_seed": "default",
        "sim_seed_controlled": True,
        "repeat": 1,
        "port": 7210,
        "time_step": 0.1,
        "preheat": 180,
        "ctr_period": 30,
        "max_sim_time": 3600,
        "throughput_edge": 4,
        "init_speed": 108,
        "fixed_speed_limit": 108,
        "client_mode": "fixed",
    }
    config.update(overrides)
    return config


class TestTaskRecord(TestCase):
    """Schema, state consistency and atomic persistence."""

    def test_new_task_is_queued_and_ids_are_stable(self) -> None:
        record = tr.new_task("exp-1", "rust", _config(), {"exe_sha256": "e"}, "runs/x")
        self.assertEqual(record["status"], "queued")
        self.assertEqual(record["profile"], "formal")
        self.assertEqual(record["task_id"], "rust_d100_sdefault_v108_r1")
        self.assertEqual(
            tr.task_id_for("java", 100, "uncontrolled", 60, 3),
            "java_d100_suncontrolled_v60_r3",
        )
        self.assertEqual(tr.validate_task(record), [])

    def test_formal_profile_requires_frozen_timing(self) -> None:
        record = tr.new_task(
            "exp", "rust", _config(max_sim_time=240, preheat=60), {}, "out"
        )
        self.assertEqual(record["profile"], "smoke")
        bad = tr.new_task("exp", "rust", _config(), {}, "out", profile="formal")
        bad["config"]["preheat"] = 60
        self.assertIn("profile formal requires", " ".join(tr.validate_task(bad)))
        standard = tr.new_task("exp", "rust", _config(), {}, "out")
        self.assertIn(
            "standard timing must be recorded as formal",
            " ".join(tr.validate_task({**standard, "profile": "smoke"})),
        )

    def test_java_seed_is_uncontrollable_and_never_fake_paired(self) -> None:
        config = _config(sim_seed="uncontrolled", sim_seed_controlled=False)
        record = tr.new_task("exp", "java", config, {}, "out")
        self.assertEqual(record["task_id"], "java_d100_suncontrolled_v108_r1")
        wrong = dict(record, config={**config, "sim_seed_controlled": True})
        self.assertTrue(any("java simulation seed" in e for e in tr.validate_task(wrong)))
        wrong2 = dict(record, config={**config, "sim_seed": "default"})
        self.assertTrue(any("java sim_seed" in e for e in tr.validate_task(wrong2)))

    def test_done_requires_passed_validation_and_zero_exit(self) -> None:
        record = tr.new_task("exp", "rust", _config(), {}, "out")
        with self.assertRaises(ValueError):
            tr.set_status(record, "done", exit_code=0)
        tr.set_status(
            record,
            "done",
            exit_code=0,
            validation={"ok": True, "errors": [], "checked_at": tr.now_iso()},
        )
        self.assertEqual(record["status"], "done")
        bad = dict(record, validation={"ok": False, "errors": ["missing window"]})
        self.assertTrue(tr.validate_task(bad))
        self.assertTrue(tr.validate_task(dict(record, exit_code=1)))

    def test_atomic_write_and_read_roundtrip(self) -> None:
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "task.json"
            record = tr.new_task("exp", "rust", _config(), {"exe_sha256": "e"}, tmp)
            tr.write_task_atomic(path, record)
            self.assertEqual(tr.read_task(path), record)
            self.assertEqual([p.name for p in Path(tmp).iterdir()], ["task.json"])

    def test_failed_replace_keeps_old_file_and_cleans_temp(self) -> None:
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "task.json"
            record = tr.new_task("exp", "rust", _config(), {}, tmp)
            tr.write_task_atomic(path, record)
            updated = dict(record, status="running")
            with patch.object(tr.os, "replace", side_effect=OSError("disk")):
                with self.assertRaises(OSError):
                    tr.write_task_atomic(path, updated)
            self.assertEqual(tr.read_task(path), record)
            self.assertEqual([p.name for p in Path(tmp).iterdir()], ["task.json"])

    def test_validate_reports_missing_and_bad_fields_without_crashing(self) -> None:
        self.assertTrue(tr.validate_task([]))
        record = tr.new_task("exp", "rust", _config(), {}, "out")
        for key in ("experiment_id", "task_id", "engine", "profile", "status", "config", "build"):
            mutated = dict(record)
            mutated.pop(key)
            self.assertTrue(tr.validate_task(mutated), key)
        mutated = dict(record, exit_code="0", wall_seconds=float("nan"))
        errors = " ".join(tr.validate_task(mutated))
        self.assertIn("exit_code", errors)
        self.assertIn("wall_seconds", errors)
        mutated = dict(record, config={**_config(), "port": True})
        self.assertIn("port", " ".join(tr.validate_task(mutated)))

    def test_summarize_effective_reads_actual_window_values(self) -> None:
        config = {
            "mode": "fixed", "time_step": 0.1, "preheat": 180, "ctr_period": 30,
            "max_sim_time": 3600, "throughput_edge": 4, "fixed_speed_limit": 60,
            "init_speed": 108, "seed": 42, "rsu_id": "RSU_1",
            "simulator_seed_controlled": False,
        }
        windows = [
            {
                "window_start": 180.0, "window_end": 210.0, "action": 0,
                "speed_limit_kmh": 60, "downstream_exit_count": 12,
                "observation": {"lastTargetSpeedLimitKmh": 60},
                "rsu_status": {"lastBroadcastSpeedLimitKmh": 60},
            },
            {
                "window_start": 210.0, "window_end": 240.0, "action": 0,
                "speed_limit_kmh": 60, "downstream_exit_count": 13,
                "observation": {"lastTargetSpeedLimitKmh": 60},
                "rsu_status": {"lastBroadcastSpeedLimitKmh": 60},
            },
        ]
        effective = tr.summarize_effective(config, windows, sim_seed_controlled=False)
        self.assertEqual(effective["windows"], 2)
        self.assertEqual(effective["window_start_first"], 180.0)
        self.assertEqual(effective["window_end_last"], 240.0)
        self.assertEqual(effective["downstream_exit_count"], 25)
        self.assertEqual(effective["speed_limits_kmh"], [60.0])
        self.assertEqual(effective["target_speed_limits_kmh"], [60.0])
        self.assertEqual(effective["broadcast_speed_limits_kmh"], [60.0])
        self.assertFalse(effective["simulator_seed_controlled"])
        rust = tr.summarize_effective(config, windows, sim_seed_controlled=True)
        self.assertTrue(rust["simulator_seed_controlled"])
        self.assertEqual(tr.summarize_effective(config, [], sim_seed_controlled=False), {"windows": 0})
