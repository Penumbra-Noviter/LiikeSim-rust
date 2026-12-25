"""Tests for the cross-engine adapter and per-window comparator."""
from __future__ import annotations

import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/vsl"))
import compare_engines as ce
import cross_engine as xe
import sweep

__all__ = []


def _plan(**overrides: object) -> dict:
    plan = {
        "schema_version": 1, "experiment_id": "cross-test", "template": "highM",
        "engine": "java", "demands": [100], "seeds": ["uncontrolled"],
        "speeds": [60, 108], "repeats": 2, "client_seed": 42,
        "timing": sweep._default_timing(),
    }
    plan.update(overrides)
    return plan


def _windows(speed: int, exits: int, reward: float, *, corrupt: str = "") -> list[dict]:
    rows = []
    for i in range(114):
        row = {
            "window_start": 180 + 30 * i, "window_end": 210 + 30 * i,
            "action": sorted(sweep.SPEEDS).index(speed), "speed_limit_kmh": speed,
            "sampled_sim_steps": 300, "downstream_exit_count": exits,
            "downstream_exit_travel_time_sum_s": exits * 5.0,
            "reward": reward, "traffic_reward": reward,
            "congestion_penalty": 0.0, "stop_penalty": 0.0, "stop_event_count": 0,
            "vsl_speed_ms": 20.0, "merge_speed_ms": 18.0, "ramp_speed_ms": 19.0,
            "vsl_vehicle_samples": 100.0, "merge_vehicle_samples": 120.0,
            "ramp_vehicle_samples": 50.0,
            "observation": {
                "lastTargetSpeedLimitKmh": speed, "receivedBsmCount": 10,
                "validBsmCount": 10, "staleBsmCount": 0, "expiredVehicleCount": 1,
                "unmatchedVehicleSamples": 0,
            },
            "rsu_status": {
                "targetSpeedLimitKmh": speed, "lastBroadcastSpeedLimitKmh": speed,
                "lastBroadcastTimeSeconds": 210 + 30 * i,
            },
        }
        if corrupt == "limit" and i == 5:
            row["speed_limit_kmh"] = 70
        rows.append(row)
    return rows


def _write_run(root: Path, speed: int, *, exits: int = 1, reward: float = 1.0,
               net: Path, corrupt: str = "", client_seed: int = 42) -> Path:
    folder = root / f"java_d100_suncontrolled_v{speed}_r1"
    run = folder / "main_out" / "20261224_000000_000000_fixed"
    run.mkdir(parents=True)
    config = {
        "mode": "fixed", "throughput_edge": 4, "time_step": 0.1, "preheat": 180,
        "ctr_period": 30, "max_sim_time": 3600, "fixed_speed_limit": speed,
        "init_speed": 108, "seed": client_seed, "rsu_id": "RSU_1", "net": str(net),
        "simulator_seed_controlled": False, "socket_port": 7000,
    }
    (run / "config.json").write_text(json.dumps(config), encoding="utf8")
    (run / "status.json").write_text(
        json.dumps({"status": "complete", "episodes": 1, "episodes_total": 1}), encoding="utf8")
    total_exits = exits * 114
    (run / "episodes.csv").write_text(
        "episode,windows,mean_reward,merge_speed_ms,stop_event_count_sum,"
        "downstream_exit_count,downstream_mean_travel_time_s,wall_seconds\n"
        f"1,114,{reward},18.0,0,{total_exits},5.0,10.0\n", encoding="utf8")
    steps = ["step,status,error,simulation_time_after_s"]
    steps.extend(f"{i},ok,,{i / 10:.1f}" for i in range(1, 36001))
    (run / "simulation_steps.csv").write_text("\n".join(steps) + "\n", encoding="utf8")
    rows = _windows(speed, exits, reward, corrupt=corrupt)
    (run / "windows.jsonl").write_text(
        json.dumps({"event": "reset", "episode": 1}) + "\n"
        + "\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf8")
    (folder / "launch.json").write_text(json.dumps({
        "task_id": f"java_d100_sdefault_v{speed}_r1", "speed_kmh": speed, "repeat": 1,
        "port": 7000, "jar": str(Path(__file__)), "started": "2026-12-24T00:00:00+08:00",
        "ended": "2026-12-24T00:10:00+08:00", "client_exit_code": 0,
    }), encoding="utf8")
    return folder


class TestCrossEngine(TestCase):
    def test_plan_enforces_java_uncontrolled_seed_and_ids(self) -> None:
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "plan.json"
            path.write_text(json.dumps(_plan()), encoding="utf8")
            plan = xe.load_plan(path)
            tasks = xe.plan_tasks(plan)
            self.assertEqual(len(tasks), 4)
            self.assertEqual(tasks[0]["task_id"], "java_d100_suncontrolled_v60_r1")
            self.assertEqual(tasks[-1]["task_id"], "java_d100_suncontrolled_v108_r2")
            for bad in (
                _plan(seeds=["default"]),
                _plan(engine="other"),
                _plan(demand_seed="7"),
                _plan(speeds=[61]),
                _plan(template="other"),
                _plan(repeats=0),
                _plan(timing={**sweep._default_timing(), "preheat": 60}),
                _plan(timing={**sweep._default_timing(), "fixed": False}),
            ):
                path.write_text(json.dumps(bad), encoding="utf8")
                with self.assertRaises(ValueError, msg=str(bad)):
                    xe.load_plan(path)

    def test_ensure_jar_uses_source_on_7000_and_builds_variant_elsewhere(self) -> None:
        source = Path("simapp-socket.jar")
        self.assertEqual(xe.ensure_jar(source, Path("unused"), 7000), source)
        with TemporaryDirectory() as tmp:
            called = {}

            def build(src: Path, dst: Path, port: int) -> None:
                called["build"] = (src, dst, port)
                dst.write_bytes(b"variant")

            def verify(src: Path, dst: Path, port: int) -> None:
                called.setdefault("verify", []).append(port)

            with patch.object(xe.make_port_variants, "build_variant", side_effect=build), \
                    patch.object(xe.make_port_variants, "verify", side_effect=verify):
                target = xe.ensure_jar(source, Path(tmp), 7010)
                self.assertEqual(target.name, "simapp-socket-7010.jar")
                self.assertEqual(called["build"][2], 7010)
                self.assertEqual(called["verify"], [7010])
                again = xe.ensure_jar(source, Path(tmp), 7010)
                self.assertEqual(again, target)
                self.assertEqual(len(called["verify"]), 2)

    def test_record_existing_writes_uncontrolled_java_task_and_load_windows(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            net = root / "net.xml"
            net.write_bytes(b"<net/>")
            folder = _write_run(root, 108, net=net)
            record = xe.record_existing(folder, "java", 100)
            self.assertEqual(record["task_id"], "java_d100_suncontrolled_v108_r1")
            self.assertEqual(record["status"], "done")
            self.assertEqual(record["config"]["sim_seed"], "uncontrolled")
            self.assertFalse(record["config"]["sim_seed_controlled"])
            self.assertTrue(record["effective"]["windows"] == 114)
            windows = ce.load_windows({"folder": folder, "record": record})
            self.assertEqual(len(windows), 114)
            self.assertEqual(windows[0]["speed_limit_kmh"], 108)
            self.assertEqual(windows[0]["target_kmh"], 108)
            self.assertEqual(windows[0]["broadcast_kmh"], 108)
            self.assertEqual(sum(w["exit_count"] for w in windows), 114)

            self.assertFalse(record["effective"]["simulator_seed_controlled"])

    def test_record_existing_tolerates_missing_local_trainer(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            net = root / "net.xml"
            net.write_bytes(b"<net/>")
            folder = _write_run(root, 108, net=net)
            with patch.object(xe.smoke, "DEFAULT_TRAINER", root / "missing_trainer.py"):
                record = xe.record_existing(folder, "java", 100)
            self.assertEqual(record["status"], "done")
            self.assertEqual(record["build"]["trainer_main_sha256"], "")

    def test_record_existing_rust_keeps_controlled_sim_seed_effective(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            net = root / "net.xml"
            net.write_bytes(b"<net/>")
            folder = _write_run(root, 108, net=net)
            record = xe.record_existing(folder, "rust", 100)
            self.assertTrue(record["config"]["sim_seed_controlled"])
            self.assertTrue(record["effective"]["simulator_seed_controlled"])
            windows = ce.load_windows({"folder": folder, "record": record})
            self.assertEqual(len(windows), 114)

    def test_nondefault_client_seed_is_validated_consistently(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            net = root / "net.xml"
            net.write_bytes(b"<net/>")
            folder = _write_run(root, 108, net=net, client_seed=77)
            record = xe.record_existing(folder, "java", 100)
            self.assertEqual(record["config"]["client_seed"], 77)
            self.assertEqual(record["status"], "done")
            windows = ce.load_windows({"folder": folder, "record": record})
            self.assertEqual(len(windows), 114)

    def test_run_task_validates_with_plan_client_seed(self) -> None:
        from argparse import Namespace
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            net = out / "net.xml"
            net.write_bytes(b"<net/>")
            (out / "d100.xml").write_bytes(b"<net/>")
            args = Namespace(exe=net, python=net, trainer=net, simulator_dir=out, net=net)
            task = {
                "index": 1, "task_id": "rust_d100_s7_v108_r1",
                "dir": "rust_d100_s7_v108_r1", "demand_pct": 100,
                "seed": "7", "speed_kmh": 108, "repeat": 1,
            }
            with patch.object(xe.rc, "port_open", return_value=False), \
                    patch.object(xe.rc, "wait_for_server", return_value=None), \
                    patch.object(xe.rc, "kill_tree"), \
                    patch.object(xe, "_git_head", return_value="test-head"), \
                    patch.object(xe.subprocess, "Popen") as server, \
                    patch.object(xe.subprocess, "run") as client, \
                    patch.object(xe.time, "sleep"), \
                    patch.object(xe.rc, "validate_run_folder",
                                 return_value={"downstream_exit_count": 9}) as validate, \
                    patch.object(xe.rc, "effective_summary", return_value=({}, {"windows": 114})):
                server.return_value.poll.return_value = None
                client.return_value.returncode = 0
                record = xe.run_task(out, task, "rust", 7100, args,
                                     experiment_id="exp", client_seed=77)
                self.assertEqual(validate.call_args.args, (out / task["dir"], 108, 77))
                self.assertEqual(record["status"], "done")
                self.assertEqual(record["config"]["client_seed"], 77)

    def test_record_existing_marks_invalid_run_failed(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            net = root / "net.xml"
            net.write_bytes(b"<net/>")
            folder = _write_run(root, 108, net=net, corrupt="limit")
            with self.assertRaises(ValueError):
                xe.record_existing(folder, "java", 100)
            record = json.loads((folder / "task.json").read_text(encoding="utf8"))
            self.assertEqual(record["status"], "failed")
            self.assertFalse(record["validation"]["ok"])

    def test_aligned_pairs_and_summary(self) -> None:
        java = [dict(engine="java", task_id="j1", demand_pct=100, speed_kmh=60, seed="uncontrolled",
                     repeat=1, window_index=i, window_start=180 + 30 * i, window_end=210 + 30 * i,
                     speed_limit_kmh=60.0, target_kmh=60.0, broadcast_kmh=60.0,
                     exit_count=10 + i, exit_travel_time_sum_s=50.0, reward=1.0,
                     traffic_reward=1.0, congestion_penalty=0.0, stop_penalty=0.0,
                     stop_event_count=0, vsl_speed_ms=10.0, merge_speed_ms=9.0) for i in range(114)]
        rust = [dict(engine="rust", task_id="r1", demand_pct=100, speed_kmh=60, seed="default",
                     repeat=1, window_index=i, window_start=180 + 30 * i, window_end=210 + 30 * i,
                     speed_limit_kmh=60.0, target_kmh=60.0, broadcast_kmh=60.0,
                     exit_count=12 + i, exit_travel_time_sum_s=60.0, reward=2.0,
                     traffic_reward=2.0, congestion_penalty=0.0, stop_penalty=0.0,
                     stop_event_count=0, vsl_speed_ms=11.0, merge_speed_ms=10.0) for i in range(114)]
        pairs = ce.aligned_pairs(java, rust)
        self.assertEqual(len(pairs), 114)
        self.assertEqual(pairs[0]["exits_delta_rust_minus_java"], 2)
        self.assertEqual(pairs[0]["reward_delta_rust_minus_java"], 1.0)
        self.assertEqual(pairs[1]["window_start"], 210)
        with self.assertRaises(ValueError):
            ce.aligned_pairs(java[:-1], rust)
        damaged = [dict(r) for r in rust]
        damaged[0]["window_end"] = 999
        with self.assertRaises(ValueError):
            ce.aligned_pairs(java, damaged)
        full = java + rust
        base = [dict(r, speed_kmh=108, exit_count=20, reward=0.0, window_start=180 + 30 * i,
                     window_end=210 + 30 * i, window_index=i) for i, r in enumerate(java)]
        rust_base = [dict(r, task_id="r108", speed_kmh=108, exit_count=20, reward=0.0) for r in rust]
        summary, meta = ce.summarize(full + base + rust_base)
        lower = next(s for s in summary if s["engine"] == "rust" and s["speed_kmh"] == 60)
        self.assertTrue(lower["baseline_108_present"])
        # Rust 60-speed exits are 12..125 per window (137*114/2); subtract 20*114 baseline.
        expected = sum(12 + i for i in range(114)) - 20 * 114
        self.assertAlmostEqual(lower["exits_delta_vs_108"], expected)
        self.assertIn("wall_seconds", meta["non_comparable_fields"])
        self.assertIn("seed", meta["non_comparable_fields"])

    def test_compare_refuses_nondefault_arrival_stream(self) -> None:
        """Keep Rust-only scenarios out of uncontrolled Java comparisons."""
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            folder = root / "task"
            folder.mkdir()
            (folder / "task.json").write_text("{}", encoding="utf8")
            record = dict(status="done", profile="formal", validation={"ok": True},
                          engine="rust", config={"demand_seed": "0"})
            with patch.object(ce.tr, "read_task", return_value=record):
                with self.assertRaisesRegex(ValueError, "default demand_seed"):
                    ce.scan_tasks(root)

    def test_compare_main_writes_files_and_flags_invalid(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp) / "tasks"
            root.mkdir()
            net = Path(tmp) / "net.xml"
            net.write_bytes(b"<net/>")
            folder = _write_run(root, 108, net=net)
            record = xe.record_existing(folder, "java", 100)
            self.assertEqual(record["status"], "done")
            out = Path(tmp) / "out"
            with patch.object(ce, "_csv", wraps=ce._csv):
                code = ce.main([str(root), "--out", str(out)])
            self.assertEqual(code, 0)
            for name in ("cross_windows.csv", "cross_pairs.csv", "cross_summary.csv", "compare.json"):
                self.assertTrue((out / name).is_file(), name)
            compare = json.loads((out / "compare.json").read_text(encoding="utf8"))
            self.assertEqual(compare["windows"], 114)
            self.assertEqual(compare["pairs"], 0)
            self.assertTrue(compare["non_comparable_fields"])
            # Corrupt one window -> invalid task and non-zero exit (valid task still written).
            log, = folder.rglob("windows.jsonl")
            lines = log.read_text(encoding="utf-8-sig").splitlines()
            row = json.loads(lines[6])
            row["speed_limit_kmh"] = 70
            lines[6] = json.dumps(row)
            log.write_text("\n".join(lines) + "\n", encoding="utf8")
            code = ce.main([str(root), "--out", str(Path(tmp) / "out2")])
            self.assertEqual(code, 1)
