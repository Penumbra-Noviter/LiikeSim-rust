"""Fail closed when an observer, a partial matrix or individual windows disagree."""
from __future__ import annotations

import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/vsl"))
import analyze

__all__ = []


def _manifest(root: Path, tasks: list[dict], expected: int | None = None) -> None:
    payload = {
        "schema_version": 1,
        "experiment_id": "exp-test",
        "engine": "rust",
        "profile": "formal",
        "expected": len(tasks) if expected is None else expected,
        "tasks": tasks,
    }
    (root / "manifest.json").write_text(json.dumps(payload), encoding="utf8")


def _task(demand: int, seed: str, speed: int, repeat: int = 1) -> dict:
    return {"task_id": f"rust_d{demand}_s{seed}_v{speed}_r{repeat}",
            "dir": f"d{demand}_s{seed}_v{speed}_r{repeat}",
            "demand_pct": demand, "seed": seed, "speed_kmh": speed, "repeat": repeat}


class TestAnalysis(TestCase):
    """Check cross-run joins, partial matrices and paired calculations."""

    def test_replay_and_export_full_panel(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            observer = root / "observer"
            observer.write_bytes(b"sample")
            tasks = [_task(100, seed, 108) for seed in ("7", "default", "17")]
            _manifest(root, tasks)
            for task in tasks:
                (root / task["dir"]).mkdir()
            args = ["analyze", tmp, "--replay"]
            with patch.object(analyze, "OBSERVER", observer), \
                    patch.object(analyze.subprocess, "run") as proc, patch.object(sys, "argv", args):
                proc.return_value.stdout = b"{}"
                self.assertEqual(analyze.main(), 0)
                self.assertEqual(proc.call_count, 3)
                self.assertEqual(len(list((root / "replay").glob("*.jsonl"))), 3)
                self.assertTrue((root / "replay/observer.sha256").is_file())
                seeds = {call.kwargs["env"].get("LS_SEED") for call in proc.call_args_list}
                self.assertEqual(seeds, {"7", "17", None})
                replay_logs = {p.name for p in (root / "replay").glob("*.jsonl")}
                self.assertEqual(replay_logs, {t["dir"] + ".jsonl" for t in tasks})
            rows = [dict(demand_pct=100, seed=t["seed"], speed_kmh=108, repeat=1, exits=40) for t in tasks]
            with patch.object(sys, "argv", ["analyze", tmp]), patch.object(analyze, "_row", side_effect=rows):
                self.assertEqual(analyze.main(), 0)
                html = (root / "dashboard.html").read_text(encoding="utf8")
                self.assertNotIn("__CASES__", html)
                self.assertNotIn("__HEADER__", html)
                self.assertIn("3 回合", html)
                self.assertIn("342 个控制窗口", html)
                self.assertEqual(len((root / "cases.csv").read_text(encoding="utf8").splitlines()), 4)
                self.assertIn("exits_delta", (root / "summary.csv").read_text(encoding="utf8"))
                analysis = json.loads((root / "analysis.json").read_text(encoding="utf8"))
                self.assertTrue(analysis["complete"])
                self.assertEqual(analysis["present"], 3)
                with self.assertRaises(FileExistsError):
                    analyze.main()

    def test_partial_matrix_lists_missing_and_never_fills_zero(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            tasks = [_task(100, "default", 108), _task(100, "default", 60),
                     _task(100, "default", 90)]
            _manifest(root, tasks, expected=3)
            for task in tasks[:2]:
                (root / task["dir"]).mkdir()
            rows = [
                dict(demand_pct=100, seed="default", speed_kmh=108, repeat=1, exits=40),
                dict(demand_pct=100, seed="default", speed_kmh=60, repeat=1, exits=30),
            ]
            with patch.object(sys, "argv", ["analyze", tmp]), patch.object(analyze, "_row", side_effect=rows):
                self.assertEqual(analyze.main(), 1)
            analysis = json.loads((root / "analysis.json").read_text(encoding="utf8"))
            self.assertFalse(analysis["complete"])
            self.assertEqual(analysis["expected"], 3)
            self.assertEqual(analysis["present"], 2)
            self.assertEqual(len(analysis["missing"]), 1)
            self.assertEqual(analysis["missing"], ["d100_sdefault_v90_r1"])
            html = (root / "dashboard.html").read_text(encoding="utf8")
            self.assertIn("缺项 1", html)
            self.assertNotIn("54 回合", html)
            self.assertEqual(len((root / "cases.csv").read_text(encoding="utf8").splitlines()), 3)

    def test_legacy_manifest_without_tasks_still_readable(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            cases = [(100, seed, 108) for seed in ("default", "7", "17")]
            (root / "manifest.json").write_text(
                json.dumps({"hashes": {}, "cases": [list(c) for c in cases]}), encoding="utf8"
            )
            for d, s, v in cases:
                (root / f"d{d}_s{s}_v{v}").mkdir()
            rows = [dict(demand_pct=100, seed=s, speed_kmh=108, exits=40) for _, s, _ in cases]
            with patch.object(analyze.sweep, "CASES", cases), \
                    patch.object(sys, "argv", ["analyze", tmp]), \
                    patch.object(analyze, "_row", side_effect=rows):
                self.assertEqual(analyze.main(), 0)
            html = (root / "dashboard.html").read_text(encoding="utf8")
            self.assertIn("3 回合", html)
            analysis = json.loads((root / "analysis.json").read_text(encoding="utf8"))
            self.assertTrue(analysis["complete"])

    def test_partial_with_different_baseline_seed_uses_available_mean(self) -> None:
        rows = [
            dict(demand_pct=75, seed="7", speed_kmh=108, repeat=1, exits=40),
            dict(demand_pct=75, seed="17", speed_kmh=60, repeat=1, exits=30),
        ]
        summary = analyze._summarize(rows)
        low = next(r for r in summary if r["speed_kmh"] == 60)
        self.assertEqual(low["exits_delta"], -10)
        self.assertFalse(low["baseline_missing"])
        self.assertEqual(low["n"], 1)

    def test_no_baseline_reports_missing_delta(self) -> None:
        rows = [dict(demand_pct=100, seed="default", speed_kmh=60, repeat=1, exits=30)]
        summary = analyze._summarize(rows)
        self.assertTrue(summary[0]["baseline_missing"])
        self.assertIsNone(summary[0]["exits_delta"])
        self.assertEqual(summary[0]["exits_higher"], 0)
        self.assertEqual(summary[0]["exits_lower"], 0)

    def test_demand_replay_and_mismatch(self) -> None:
        """A stale record or mixed manifest cannot silently join another scenario."""
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            task = dict(_task(100, "default", 90), demand_seed="17")
            _manifest(root, [task])
            with self.assertRaisesRegex(ValueError, "demand_seed"):
                analyze._tasks(root)
            (root / "replay").mkdir()
            with patch.object(analyze.subprocess, "run") as proc:
                proc.return_value.stdout = b"{}"
                analyze._replay(root, task)
                self.assertEqual(proc.call_args.kwargs["env"]["LS_DEMAND_SEED"], "17")
            folder = root / task["dir"]
            folder.mkdir()
            (folder / "case.json").write_text("{}", encoding="utf8")
            with self.assertRaisesRegex(ValueError, "wrong demand_seed"):
                analyze._row(root, task)
            record = dict(status="done", validation={"ok": True}, config={"demand_seed": "7"})
            (folder / "task.json").write_text(json.dumps(record), encoding="utf8")
            with self.assertRaisesRegex(ValueError, "wrong demand_seed"):
                analyze._row(root, task)

    def test_client_seed_is_checked_against_plan_record_and_client_config(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            task = dict(_task(100, "default", 108), client_seed=77)
            _manifest(root, [task])
            (root / "manifest.json").write_text(
                json.dumps({
                    "schema_version": 1, "experiment_id": "exp-test", "engine": "rust",
                    "profile": "formal", "expected": 1, "tasks": [task],
                    "plan": {"client_seed": 77},
                }), encoding="utf8")
            tasks, meta = analyze._tasks(root)
            self.assertEqual(tasks[0]["client_seed"], 77)
            self.assertEqual(meta["client_seed"], 77)
            stale = dict(task, client_seed=42)
            (root / "manifest.json").write_text(
                json.dumps({"tasks": [stale], "plan": {"client_seed": 77}}), encoding="utf8")
            with self.assertRaisesRegex(ValueError, "client_seed"):
                analyze._tasks(root)
            folder = root / task["dir"]
            folder.mkdir()
            record = dict(status="done", validation={"ok": True},
                          config={"demand_seed": "default", "client_seed": 42,
                                  "demand_pct": 100, "sim_seed": "default",
                                  "speed_kmh": 108, "repeat": 1})
            (folder / "task.json").write_text(json.dumps(record), encoding="utf8")
            with self.assertRaisesRegex(ValueError, "wrong client_seed"):
                analyze._row(root, tasks[0])

    def test_missing_replay_invalidates_row_and_is_not_complete(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            task = _task(100, "default", 108)
            _manifest(root, [task])
            folder = root / task["dir"]
            folder.mkdir()
            record = dict(status="done", validation={"ok": True},
                          config={"demand_seed": "default", "client_seed": 42,
                                  "demand_pct": 100, "sim_seed": "default",
                                  "speed_kmh": 108, "repeat": 1,
                                  "net_sha256": "x"})
            (folder / "task.json").write_text(json.dumps(record), encoding="utf8")
            (root / "d100.xml").write_bytes(b"net")
            record["config"]["net_sha256"] = analyze.rc.hash_file(root / "d100.xml")
            (folder / "task.json").write_text(json.dumps(record), encoding="utf8")
            (folder / "windows.jsonl").write_text("", encoding="utf8")
            ep = {"downstream_mean_travel_time_s": 1.0, "stop_event_count_sum": 0,
                  "merge_speed_ms": 1.0, "vsl_speed_ms": 1.0, "mean_reward": 0.0,
                  "congestion_penalty_sum": 0.0, "wall_seconds": 1.0}
            with patch.object(analyze.rc, "validate_run_folder", return_value=ep):
                with self.assertRaises(FileNotFoundError):
                    analyze._row(root, task)
            with patch.object(sys, "argv", ["analyze", tmp]), \
                    patch.object(analyze.rc, "validate_run_folder", return_value=ep):
                self.assertEqual(analyze.main(), 1)
            analysis = json.loads((root / "analysis.json").read_text(encoding="utf8"))
            self.assertFalse(analysis["complete"])
            self.assertEqual(len(analysis["invalid"]), 1)
            self.assertIn("jsonl", analysis["invalid"][0]["error"])

    def test_window_match(self) -> None:
        """Opposite errors cancel in totals but must fail per-window reconciliation."""
        obs = [dict(end=t, count=1, edge_s=12, trip_ticks=450, entered=1,
                    remaining=2, pending_sum=600, pending_peak=3, pending_end=2, lane_max_m=[5]*300)
               for t in range(210, 3601, 30)]
        client = [dict(window_end=x["end"], downstream_exit_count=1,
                       downstream_exit_travel_time_sum_s=12.0) for x in obs]
        measures = analyze._join(obs, client)
        self.assertEqual(measures["trip_s"], 45)
        self.assertEqual(measures["pending_mean"], 2)
        self.assertEqual(measures["queue_p95_m"], 5)
        with self.assertRaises(ValueError):
            analyze._join(obs[:-1], client)
        for k in ("count", "edge_s", "end"):
            with self.subTest(field=k):
                changed = [dict(x) for x in obs]
                changed[0][k] += 1
                changed[1][k] -= 1
                with self.assertRaises(ValueError):
                    analyze._join(changed, client)

    def test_pairs(self) -> None:
        """Use seed identities for paired wins and protect against repeated seeds."""
        rows = [dict(demand_pct=75, speed_kmh=v, seed=s, repeat=1, exits=n)
                for v, seeds, counts in [(108, ("default", "7", "17"), (4, 9, 20)),
                                         (90, ("17", "7", "default"), (15, 8, 4))]
                for s, n in zip(seeds, counts)]
        summary = analyze._summarize(rows)
        lower = next(r for r in summary if r["speed_kmh"] == 90)
        baseline = next(r for r in summary if r["speed_kmh"] == 108)
        self.assertEqual(lower["exits_delta"], -2)
        self.assertEqual(lower["exits_lower"], 2)
        self.assertEqual(lower["exits_higher"], 0)
        self.assertEqual(baseline["exits_delta"], 0)

    def test_replay_resume_skips_complete_and_backs_up_partial(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            observer = root / "observer"
            observer.write_bytes(b"sample")
            tasks = [_task(100, "default", 108), _task(100, "7", 108)]
            _manifest(root, tasks)
            for task in tasks:
                (root / task["dir"]).mkdir()
            replay = root / "replay"
            replay.mkdir()
            good = "\n".join(json.dumps({"end": i, "count": 0}) for i in range(114)) + "\n"
            (replay / (tasks[0]["dir"] + ".jsonl")).write_text(good, encoding="utf8")
            (replay / (tasks[1]["dir"] + ".jsonl")).write_text('{"end":0}\n', encoding="utf8")
            with patch.object(analyze, "OBSERVER", observer), \
                    patch.object(analyze.subprocess, "run") as proc, \
                    patch.object(sys, "argv", ["analyze", tmp, "--replay", "--resume"]):
                proc.return_value.stdout = b"{}"
                self.assertEqual(analyze.main(), 0)
                self.assertEqual(proc.call_count, 1)
                self.assertTrue((replay / (tasks[1]["dir"] + ".jsonl.incomplete-1")).is_file())
                self.assertTrue((replay / (tasks[1]["dir"] + ".jsonl")).is_file())

    def test_analysis_resume_backs_up_previous_outputs_and_skips_when_complete(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            tasks = [_task(100, "default", 108)]
            _manifest(root, tasks)
            (root / tasks[0]["dir"]).mkdir()
            (root / "analysis.json").write_text('{"complete":false}', encoding="utf8")
            (root / "cases.csv").write_text("old", encoding="utf8")
            (root / "summary.csv").write_text("old", encoding="utf8")
            (root / "dashboard.html").write_text("old", encoding="utf8")
            rows = [dict(demand_pct=100, seed="default", speed_kmh=108, repeat=1, exits=40)]
            with patch.object(sys, "argv", ["analyze", tmp, "--resume"]), \
                    patch.object(analyze, "_row", side_effect=rows):
                self.assertEqual(analyze.main(), 0)
            self.assertTrue((root / "previous-analysis-1" / "analysis.json").is_file())
            self.assertTrue((root / "previous-analysis-1" / "cases.csv").is_file())
            self.assertTrue(json.loads((root / "analysis.json").read_text(encoding="utf8"))["complete"])
            with patch.object(sys, "argv", ["analyze", tmp, "--resume"]), \
                    patch.object(analyze, "_row", side_effect=AssertionError("must skip")):
                self.assertEqual(analyze.main(), 0)
