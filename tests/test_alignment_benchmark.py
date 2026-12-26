"""T-1043 alignment baseline harness guards."""
from __future__ import annotations

import json
import os
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benchmarks/alignment"))
import benchmark  # noqa: E402
import episode_runner as er  # noqa: E402

__all__ = []


class TestAlignmentBenchmark(TestCase):
    def test_percentile_nearest_rank(self) -> None:
        values = [float(i) for i in range(1, 101)]
        self.assertEqual(er.percentile(values, 0.50), 51.0)
        self.assertEqual(er.percentile(values, 0.95), 95.0)
        self.assertEqual(er.percentile(values, 0.99), 99.0)
        self.assertIsNone(er.percentile([], 0.5))

    def test_process_tree_contains_self(self) -> None:
        self.assertIn(os.getpid(), er.process_tree_pids(os.getpid()))

    def test_episode_signature_ignores_timing_and_episode_number(self) -> None:
        a = {"episode": "1", "wall_seconds": "40.1", "mean_reward": "-6.0457", "stop_event_count_sum": "387"}
        b = {"episode": "2", "wall_seconds": "41.2", "mean_reward": "-6.0457", "stop_event_count_sum": "387"}
        self.assertEqual(er.episode_signature(a), er.episode_signature(b))
        b["mean_reward"] = "-6.0"
        self.assertNotEqual(er.episode_signature(a), er.episode_signature(b))

    def test_read_episode_metrics_validates_and_computes(self) -> None:
        with TemporaryDirectory() as tmp:
            run = Path(tmp) / "run"
            run.mkdir()
            (run / "status.json").write_text(
                json.dumps({"status": "complete", "episodes": 1, "episodes_total": 1}), encoding="utf-8")
            (run / "episodes.csv").write_text(
                "episode,wall_seconds,mean_reward,stop_event_count_sum,downstream_exit_count\n"
                "1,40.5,-6.0457,387,100\n", encoding="utf-8")
            (run / "simulation_steps.csv").write_text(
                "wall_seconds,status,error\n0.1,ok,\n0.3,ok,\n0.2,ok,\n", encoding="utf-8")
            metrics = er.read_episode_metrics(run, expected_steps=3)
            self.assertEqual(metrics["episode_wall_seconds"], 40.5)
            self.assertEqual(metrics["step_stats"]["rows"], 3)
            self.assertAlmostEqual(metrics["step_stats"]["sum_wall_s"], 0.6, places=6)
            self.assertAlmostEqual(metrics["step_stats"]["median_ms"], 200.0, places=3)
            self.assertEqual(metrics["stop_event_count_sum"], 387)
            (run / "status.json").write_text(json.dumps({"status": "failed"}), encoding="utf-8")
            with self.assertRaises(ValueError):
                er.read_episode_metrics(run, expected_steps=3)

    def test_aggregate_results_throughput_and_determinism(self) -> None:
        base = {"ok": True, "episode_signature": {"mean_reward": "-6.0457"},
                "memory": {"server_peak_mb": 10.0, "trainer_peak_mb": 20.0, "combined_peak_mb": 30.0}}
        other = dict(base)
        summary = er.aggregate_results([base, other], wall_seconds=10.0, parallel=2)
        self.assertTrue(summary["ok"])
        self.assertTrue(summary["deterministic"])
        self.assertEqual(summary["completed"], 2)
        self.assertAlmostEqual(summary["episodes_per_hour"], 720.0, places=2)
        different = dict(base, episode_signature={"mean_reward": "-5.9"})
        self.assertFalse(er.aggregate_results([base, different], 10.0)["deterministic"])
        failed = er.aggregate_results([base, {"ok": False, "error": "boom"}], 10.0)
        self.assertFalse(failed["ok"])
        self.assertEqual(failed["completed"], 1)
        self.assertEqual(failed["failed"], 1)
        # 中断/失败回合不是吞吐样本：分子只含 ok 回合（1 回合 / 10 s × 3600 = 360 ep/h）。
        self.assertAlmostEqual(failed["episodes_per_hour"], 360.0, places=2)

    def test_commands_isolate_port_output_and_result_dir(self) -> None:
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "episode-001"
            spec = er.EpisodeSpec(index=0, port=7310, out_dir=out)
            paths = er.RunnerPaths(exe=Path("server.exe"), net=Path("net.xml"),
                                   python=Path("python.exe"), trainer=Path("main.py"),
                                   simulator_dir=Path("sim"))
            server = er.server_command(spec, paths)
            trainer = er.trainer_command(spec, paths)
            self.assertEqual(server[server.index("--port") + 1], "7310")
            self.assertEqual(server[server.index("--result-dir") + 1], str(out / "simfiles"))
            self.assertEqual(trainer[trainer.index("--socket_port") + 1], "7310")
            self.assertEqual(trainer[trainer.index("--output") + 1], str(out))
            self.assertEqual(trainer[trainer.index("--mode") + 1], "baseline")

    def test_run_parallel_rejects_existing_root_and_bad_ranges(self) -> None:
        paths = er.RunnerPaths(exe=Path("x"), net=Path("x"), python=Path("x"),
                               trainer=Path("x"), simulator_dir=Path("x"))
        with TemporaryDirectory() as tmp:
            root = Path(tmp) / "out"
            root.mkdir()
            with self.assertRaises(FileExistsError):
                er.run_parallel(episodes=1, parallel=1, out_root=root, paths=paths, port_base=7310)
        with TemporaryDirectory() as tmp:
            with self.assertRaises(ValueError):
                er.run_parallel(episodes=2, parallel=3, out_root=Path(tmp) / "out",
                                paths=paths, port_base=7310)
            with self.assertRaises(ValueError):
                er.run_parallel(episodes=1, parallel=1, out_root=Path(tmp) / "out",
                                paths=paths, port_base=65536)

    def test_parse_gui_bench(self) -> None:
        text = (
            "steps=120\n"
            "view_frame_us p50=1.25 p95=2.50 p99=3.00 max=4.00 mean=1.50\n"
            "vehicle_count min=1 max=9 mean=5.00\n"
            "total_wall_ms=12.30 steps_per_sec=9756.1\n"
            "ui_egui_us p50=10.00 p95=20.00 p99=30.00 max=40.00 mean=12.00 frames=60\n"
        )
        parsed = benchmark.parse_gui_bench(text)
        self.assertTrue(parsed["available"])
        self.assertEqual(parsed["ui_egui_us"]["p95"], 20.0)
        self.assertEqual(parsed["view_frame_us"]["p50"], 1.25)
        self.assertEqual(parsed["steps_per_sec"], 9756.1)
        self.assertFalse(benchmark.parse_gui_bench("nothing")["available"])

    def test_render_report_has_required_sections(self) -> None:
        summary = {
            "created_at": "2026-12-25T00:00:00+08:00", "git_head": "abc", "exe_sha256": "def",
            "net": "net.xml", "single": {}, "parallel": {},
            "gui": {"skipped": True}, "config": {"port_base": 7310},
        }
        text = benchmark.render_report(summary)
        for section in ("## 单回合与单步", "## N 路并行吞吐", "## GUI 帧率 / 内存", "## 能力矩阵复核"):
            self.assertIn(section, text)
