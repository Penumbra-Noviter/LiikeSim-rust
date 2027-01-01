"""Shared run-evidence seam guards (TD-275)."""
from __future__ import annotations

import re
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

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

    def test_benchmark_runners_do_not_inline_server_popen(self) -> None:
        for name in ("sweep.py", "cross_engine.py", "policy_runner.py", "vsl_coverage.py"):
            text = (ROOT / "benchmarks/vsl" / name).read_text(encoding="utf-8")
            self.assertNotIn("Popen", text, name)
            self.assertNotIn('__import__("subprocess")', text, name)

    def test_start_server_rejects_busy_port_before_spawning(self) -> None:
        with TemporaryDirectory() as tmp, \
                patch.object(rc, "port_open", return_value=True), \
                patch.object(rc.subprocess, "Popen") as popen:
            with self.assertRaisesRegex(RuntimeError, "busy port"):
                rc.start_server(["server"], cwd=tmp, env={}, port=7100, timeout=1,
                                log_path=Path(tmp) / "server.log")
            popen.assert_not_called()

    def test_start_server_cleans_up_and_closes_log_on_readiness_failure(self) -> None:
        class _Proc:
            def __init__(self) -> None:
                self.waited = False
            def poll(self) -> None:
                return None
            def wait(self, timeout: float | None = None) -> int:
                self.waited = True
                return 0

        class _Log:
            def __init__(self) -> None:
                self.closed = False
            def close(self) -> None:
                self.closed = True

        proc = _Proc()
        log = _Log()
        with TemporaryDirectory() as tmp:
            log_path = Path(tmp) / "server.log"
            with patch.object(Path, "open", return_value=log), \
                    patch.object(rc, "port_open", return_value=False), \
                    patch.object(rc, "wait_for_server", side_effect=RuntimeError("not ready")), \
                    patch.object(rc, "kill_tree") as kill, \
                    patch.object(rc.subprocess, "Popen", return_value=proc):
                with self.assertRaisesRegex(RuntimeError, "not ready"):
                    rc.start_server(["server"], cwd=tmp, env={}, port=7100, timeout=1,
                                    log_path=log_path)
                kill.assert_called_once_with(proc)
                self.assertTrue(proc.waited)
                self.assertTrue(log.closed, "启动失败时必须关闭日志句柄")

    def test_start_server_starts_and_stops_as_a_context_manager(self) -> None:
        class _Proc:
            def poll(self) -> None:
                return None
            def wait(self, timeout: float | None = None) -> int:
                return 0

        proc = _Proc()
        with TemporaryDirectory() as tmp:
            with patch.object(rc, "port_open", return_value=False), \
                    patch.object(rc, "wait_for_server", return_value=None), \
                    patch.object(rc, "kill_tree") as kill, \
                    patch.object(rc, "wait_port", return_value=True), \
                    patch.object(rc.subprocess, "Popen", return_value=proc):
                with rc.start_server(["server"], cwd=tmp, env={}, port=7100, timeout=1,
                                     log_path=Path(tmp) / "server.log") as server:
                    self.assertIs(server.proc, proc)
                    self.assertFalse(server.log.closed)
                kill.assert_called_once_with(proc)
                self.assertTrue(server.log.closed)

    def test_server_process_exit_preserves_body_error_when_stop_fails(self) -> None:
        server = rc.ServerProcess(object(), object(), 7100)  # type: ignore[arg-type]

        def _fail(timeout: float = 10.0) -> None:
            raise RuntimeError("stop failed")

        server.stop = _fail  # type: ignore[method-assign]
        with self.assertLogs(rc.logger, level="WARNING") as captured:
            with self.assertRaisesRegex(ValueError, "body failed"):
                with server:
                    raise ValueError("body failed")
        self.assertTrue(
            any("failed to stop server after body error: stop failed" in line for line in captured.output),
            captured.output,
        )

    def test_server_process_exit_raises_stop_failure_when_body_is_clean(self) -> None:
        server = rc.ServerProcess(object(), object(), 7100)  # type: ignore[arg-type]

        def _fail(timeout: float = 10.0) -> None:
            raise RuntimeError("stop failed")

        server.stop = _fail  # type: ignore[method-assign]
        with self.assertRaisesRegex(RuntimeError, "stop failed"):
            with server:
                pass

    def test_running_server_wrapper_is_removed_and_runners_use_start_server(self) -> None:
        self.assertFalse(hasattr(rc, "running_server"), "重复生命周期包装必须删除")
        executor = (ROOT / "benchmarks/vsl" / "task_executor.py").read_text(encoding="utf-8")
        self.assertIn("rc.start_server", executor, "task_executor.py")
        for name in ("sweep.py", "cross_engine.py", "policy_runner.py", "vsl_coverage.py"):
            text = (ROOT / "benchmarks/vsl" / name).read_text(encoding="utf-8")
            self.assertNotIn("running_server", text, name)
            if name == "cross_engine.py":
                self.assertIn("te.execute_task", text, name)
            else:
                self.assertIn("rc.start_server", text, name)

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


class TestRequiredClientConfig(TestCase):
    """自选路网把 profile 时序传进校验层（T-1300）。"""

    def test_defaults_are_the_formal_highm_schedule(self) -> None:
        required = rc.required_client_config(108)
        self.assertEqual(required["throughput_edge"], 4)
        self.assertEqual(required["rsu_id"], "RSU_1")
        self.assertEqual(required["fixed_speed_limit"], 108)

    def test_profile_timing_and_rsu_override_highm_defaults(self) -> None:
        timing = dict(rc.pc.default_timing(), throughput_edge=6)
        required = rc.required_client_config(108, timing=timing, rsu_id="RSU_7")
        self.assertEqual(required["throughput_edge"], 6)
        self.assertEqual(required["rsu_id"], "RSU_7")
        self.assertEqual(required["time_step"], rc.pc.default_timing()["time_step"])

    def test_missing_timing_falls_back_without_mutating_defaults(self) -> None:
        required = rc.required_client_config(108, timing=None)
        self.assertEqual(required["throughput_edge"], rc.pc.default_timing()["throughput_edge"])


class TestExpectedRunShape(TestCase):
    """Step/window arithmetic follows the frozen timing instead of literals."""

    def test_highm_defaults_match_the_formal_timing(self) -> None:
        steps, windows, sampled, preheat, period = rc.expected_run_shape()
        self.assertEqual((steps, windows, sampled), (36000, 114, 300))
        self.assertEqual((preheat, period), (180.0, 30.0))

    def test_custom_timing_shifts_every_count(self) -> None:
        timing = {
            "time_step": 0.1, "preheat": 600, "ctr_period": 60,
            "max_sim_time": 3000, "throughput_edge": 6, "init_speed": 108,
        }
        steps, windows, sampled, preheat, period = rc.expected_run_shape(timing)
        self.assertEqual((steps, windows, sampled), (30000, 40, 600))
        self.assertEqual((preheat, period), (600.0, 60.0))
