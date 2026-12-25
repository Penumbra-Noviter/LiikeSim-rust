"""T-1045 parallel episode runner guards."""
from __future__ import annotations

import csv
import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benchmarks/alignment"))
sys.path.insert(0, str(ROOT / "benchmarks/vsl"))
import episode_runner as er  # noqa: E402
import parallel_episodes as pe  # noqa: E402

__all__ = []


def _summary(*, deterministic: bool = True, ok: bool = True) -> dict:
    return {
        "ok": ok, "episodes": 2, "completed": 2 if ok else 1, "failed": 0 if ok else 1,
        "parallel": 2, "wall_seconds": 10.0, "episodes_per_hour": 720.0,
        "deterministic": deterministic,
        "memory": {"server_peak_mb": 140.0, "trainer_peak_mb": 330.0},
        "results": [
            {"ok": True, "index": 0, "port": 7500, "episode_wall_seconds": 9.0,
             "trainer_wall_seconds": 9.5, "mean_reward": -6.0457, "stop_event_count_sum": 387,
             "step_stats": {"sum_wall_s": 8.0, "median_ms": 0.2},
             "memory": {"server_peak_mb": 140.0, "trainer_peak_mb": 330.0}},
            {"ok": ok, "index": 1, "port": 7501, "episode_wall_seconds": 9.1,
             "trainer_wall_seconds": 9.6, "mean_reward": -6.0457, "stop_event_count_sum": 387,
             "step_stats": {"sum_wall_s": 8.1, "median_ms": 0.21},
             "memory": {"server_peak_mb": 141.0, "trainer_peak_mb": 331.0},
             "error": "" if ok else "boom"},
        ],
    }


class TestParallelEpisodes(TestCase):
    def test_validate_args_rejects_bad_ranges(self) -> None:
        parser = pe.build_parser()
        args = parser.parse_args(["--out", "x", "--episodes", "2", "--parallel", "3"])
        with self.assertRaises(ValueError):
            pe.validate_args(args)
        args = parser.parse_args(["--out", "x", "--episodes", "1", "--parallel", "1",
                                  "--port-base", "65536"])
        with self.assertRaises(ValueError):
            pe.validate_args(args)

    def test_write_episode_table(self) -> None:
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "episodes.csv"
            pe.write_episode_table(_summary(), path)
            with path.open("r", encoding="utf-8", newline="") as handle:
                rows = list(csv.DictReader(handle))
            self.assertEqual(len(rows), 2)
            self.assertEqual(rows[0]["index"], "0")
            self.assertEqual(rows[0]["server_peak_mb"], "140.0")
            self.assertEqual(rows[1]["step_p50_ms"], "0.21")

    def test_render_report_contains_required_sections(self) -> None:
        summary = _summary()
        summary.update({"ticket": "T-1045", "created_at": "2026-12-25T00:00:00+08:00",
                        "git_head": "abc", "out": "x", "ports_free_after": True,
                        "config": {"mode": "baseline", "episodes": 2, "parallel": 2,
                                   "max_sim_time": 3600, "seed": 42}})
        text = pe.render_report(summary)
        self.assertIn("## 每回合结果", text)
        self.assertIn("## 口径与边界", text)
        self.assertIn("结束后端口释放", text)

    def test_main_success_writes_aggregate_evidence(self) -> None:
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "out"
            with patch.object(pe.er, "run_parallel", return_value=_summary()), \
                    patch.object(pe.rc, "port_open", return_value=False):
                rc = pe.main(["--out", str(out), "--episodes", "2", "--parallel", "2",
                              "--port-base", "7500"])
            self.assertEqual(rc, 0)
            summary = json.loads((out / "summary.json").read_text(encoding="utf-8"))
            self.assertEqual(summary["ticket"], "T-1045")
            self.assertTrue(summary["ports_free_after"])
            self.assertTrue((out / "episodes.csv").is_file())

    def test_main_nondeterministic_needs_explicit_override(self) -> None:
        with TemporaryDirectory() as tmp:
            with patch.object(pe.er, "run_parallel", return_value=_summary(deterministic=False)), \
                    patch.object(pe.rc, "port_open", return_value=False):
                rc = pe.main(["--out", str(Path(tmp) / "a"), "--episodes", "2", "--parallel", "2"])
            self.assertEqual(rc, 1)
            with patch.object(pe.er, "run_parallel", return_value=_summary(deterministic=False)), \
                    patch.object(pe.rc, "port_open", return_value=False):
                rc = pe.main(["--out", str(Path(tmp) / "b"), "--episodes", "2", "--parallel", "2",
                              "--allow-nondeterministic"])
            self.assertEqual(rc, 0)

    def test_main_returns_2_on_validation_error(self) -> None:
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "out"
            rc = pe.main(["--out", str(out), "--episodes", "2", "--parallel", "3"])
            self.assertEqual(rc, 2)
            self.assertFalse(out.exists())

    def test_run_parallel_keeps_sibling_failures_and_reports_them(self) -> None:
        paths = er.RunnerPaths(exe=Path("x"), net=Path("x"), python=Path("x"),
                               trainer=Path("x"), simulator_dir=Path("x"))
        with TemporaryDirectory() as tmp, \
                patch.object(er, "run_episode", side_effect=RuntimeError("boom")):
            summary = er.run_parallel(episodes=2, parallel=2, out_root=Path(tmp) / "out",
                                      paths=paths, port_base=7510)
        self.assertFalse(summary["ok"])
        self.assertEqual(summary["failed"], 2)
        self.assertTrue(all("boom" in item.get("error", "") for item in summary["results"]))
