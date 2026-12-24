"""Shared run-evidence seam guards (TD-275)."""
from __future__ import annotations

import re
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benchmarks/vsl"))
import run_contract as rc
import task_record as tr

__all__ = []


class TestRunContract(TestCase):
    def test_benchmark_modules_do_not_reach_private_helpers_across_modules(self) -> None:
        pattern = re.compile(r"\b(?:sweep|xe|cross_engine|smoke|repeat_stats|rs)\._[A-Za-z0-9_]+")
        offenders = []
        for path in sorted((ROOT / "benchmarks/vsl").glob("*.py")):
            for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
                if pattern.search(line):
                    offenders.append(f"{path.name}:{number}: {line.strip()}")
        self.assertEqual(offenders, [])

    def test_write_task_status_publishes_transitions_atomically(self) -> None:
        config = {
            "net": "net.xml", "net_sha256": "x", "demand_pct": 100, "speed_kmh": 108,
            "client_seed": 42, "sim_seed": "default", "sim_seed_controlled": True,
            "repeat": 1, "port": 7100, "time_step": 0.1, "preheat": 180, "ctr_period": 30,
            "max_sim_time": 3600, "throughput_edge": 4, "init_speed": 108,
            "fixed_speed_limit": 108, "client_mode": "fixed",
        }
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "task.json"
            record = tr.new_task("exp", "rust", config, {}, tmp)
            rc.write_task_status(path, record, "running", started_at=tr.now_iso())
            self.assertEqual(tr.read_task(path)["status"], "running")
            done = rc.write_task_status(
                path, record, "done", exit_code=0,
                validation={"ok": True, "errors": [], "checked_at": tr.now_iso()},
                effective={"windows": 114}, ended_at=tr.now_iso(),
            )
            self.assertIs(done, record)
            saved = tr.read_task(path)
            self.assertEqual(saved["status"], "done")
            self.assertTrue(saved["validation"]["ok"])
            self.assertEqual(saved["effective"], {"windows": 114})
