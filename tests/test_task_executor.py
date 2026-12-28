from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benchmarks/vsl"))
import task_executor as te
import task_record as tr


def _config(port: int = 7100) -> dict:
    return {
        "net": "net.xml", "net_sha256": "x", "demand_pct": 100, "speed_kmh": 108,
        "client_seed": 77, "sim_seed": "7", "sim_seed_controlled": True,
        "repeat": 1, "port": port, "time_step": 0.1, "preheat": 180,
        "ctr_period": 30, "max_sim_time": 3600, "throughput_edge": 4,
        "init_speed": 108, "fixed_speed_limit": 108, "client_mode": "fixed",
    }


def _launch(folder: Path, *, server_env: dict | None = None) -> te.TaskLaunch:
    return te.TaskLaunch(
        server=["server"], client=["client"], server_env=server_env or {},
        client_cwd=folder, server_timeout=15, client_timeout=600,
        settle_secs=0.2, case={"task_id": "task", "case": [100, "7", 108]},
    )


class FakeServer:
    def __init__(self, captured: dict) -> None:
        self.captured = captured

    def __enter__(self) -> "FakeServer":
        return self

    def __exit__(self, *args: object) -> bool:
        return False


class TaskExecutorTest(unittest.TestCase):
    def _record(self, folder: Path) -> tuple[dict, dict, Path]:
        task = {
            "task_id": "rust_d100_s7_v108_r1", "dir": folder.name,
            "demand_pct": 100, "seed": "7", "speed_kmh": 108, "repeat": 1,
        }
        record = tr.new_task("exp", "rust", _config(), {}, folder)
        record["task_id"] = task["task_id"]
        return task, record, folder / "task.json"

    def test_success_runs_lifecycle_and_records_result(self) -> None:
        with TemporaryDirectory() as tmp:
            folder = Path(tmp) / "task"
            folder.mkdir()
            task, record, task_path = self._record(folder)
            events: list[tuple] = []
            server_call: dict = {}

            def start_server(server, **kwargs):
                server_call.update(server=server, **kwargs)
                return FakeServer(server_call)

            with patch.object(te.rc, "start_server", side_effect=start_server), \
                    patch.object(te.subprocess, "run") as client, \
                    patch.object(te, "clean_env", return_value={"PATH": "p"}), \
                    patch.object(te.rc, "validate_run_folder",
                                 return_value={"downstream_exit_count": 9}) as validate, \
                    patch.object(te.rc, "effective_summary",
                                 return_value=({}, {"windows": 114})):
                client.return_value.returncode = 0
                result = te.execute_task(
                    folder, task, record, task_path,
                    _launch(folder, server_env={"LS_SEED": "7"}),
                    request=lambda *args: events.append(args),
                )
            self.assertIs(result, record)
            self.assertEqual([e[0] for e in events], ["queued", "running", "validating", "done"])
            self.assertEqual(record["status"], "done")
            self.assertEqual(record["config"]["client_seed"], 77)
            self.assertEqual(record["effective"], {"windows": 114})
            saved = json.loads(task_path.read_text(encoding="utf8"))
            self.assertEqual(saved["status"], "done")
            self.assertEqual(json.loads((folder / "case.json").read_text(encoding="utf8")),
                             {"task_id": "task", "case": [100, "7", 108]})
            self.assertEqual(server_call["server"], ["server"])
            self.assertEqual(server_call["cwd"], folder)
            self.assertEqual(server_call["env"]["LS_SEED"], "7")
            self.assertEqual(server_call["env"]["OMP_NUM_THREADS"], "1")
            self.assertEqual(server_call["timeout"], 15)
            self.assertEqual(server_call["settle_secs"], 0.2)
            self.assertEqual(validate.call_args.args, (folder, 108, 77))
            self.assertEqual(client.call_args.kwargs["env"]["PATH"], "p")
            self.assertNotIn("LS_SEED", client.call_args.kwargs["env"])
            self.assertEqual(client.call_args.kwargs["timeout"], 600)

    def test_validation_failure_leaves_failed_record_and_reraises(self) -> None:
        with TemporaryDirectory() as tmp:
            folder = Path(tmp) / "task"
            folder.mkdir()
            task, record, task_path = self._record(folder)
            with patch.object(te.rc, "start_server", return_value=FakeServer({})), \
                    patch.object(te.subprocess, "run") as client, \
                    patch.object(te, "clean_env", return_value={}), \
                    patch.object(te.rc, "validate_run_folder",
                                 side_effect=ValueError("bad result")):
                client.return_value.returncode = 0
                with self.assertRaisesRegex(ValueError, "bad result"):
                    te.execute_task(folder, task, record, task_path, _launch(folder))
            saved = json.loads(task_path.read_text(encoding="utf8"))
            self.assertEqual(saved["status"], "failed")
            self.assertIn("validation: bad result", saved["error"])
            self.assertFalse(saved["validation"]["ok"])
            self.assertIsNotNone(saved["ended_at"])
            self.assertIsNotNone(saved["wall_seconds"])

    def test_client_error_marks_failed_and_propagates(self) -> None:
        with TemporaryDirectory() as tmp:
            folder = Path(tmp) / "task"
            folder.mkdir()
            task, record, task_path = self._record(folder)
            with patch.object(te.rc, "start_server", return_value=FakeServer({})), \
                    patch.object(te.subprocess, "run", side_effect=TimeoutError("slow")), \
                    patch.object(te, "clean_env", return_value={}):
                with self.assertRaises(TimeoutError):
                    te.execute_task(folder, task, record, task_path, _launch(folder))
            saved = json.loads(task_path.read_text(encoding="utf8"))
            self.assertEqual(saved["status"], "failed")
            self.assertIn("TimeoutError", saved["error"])
            self.assertFalse(saved["validation"]["ok"])


if __name__ == "__main__":
    unittest.main()
