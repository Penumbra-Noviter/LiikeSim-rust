"""Offline regression tests for the fixed-speed matrix and plan mode."""
from __future__ import annotations

import base64
import hashlib
import json
import sys
import xml.etree.ElementTree as ET
from argparse import Namespace
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/vsl"))
import sweep

__all__ = []


def _fixture() -> bytes:
    tags = ''.join(f'<carInput volume="{v}"/>' for v in (438, 1650, 438, 150, 500, 150))
    return base64.b64encode((tags + '<route volume="123"/>').encode())


def _plan(**overrides: object) -> dict:
    plan = {
        "schema_version": 1,
        "experiment_id": "exp-test",
        "template": "highM",
        "engine": "rust",
        "demands": [100],
        "seeds": ["default"],
        "speeds": [108],
        "repeats": 1,
        "client_seed": 42,
        "timing": {
            "time_step": 0.1, "preheat": 180, "ctr_period": 30,
            "max_sim_time": 3600, "throughput_edge": 4,
            "init_speed": 108, "fixed": True,
        },
    }
    plan.update(overrides)
    return plan


class TestSweep(TestCase):
    """Protect the demand, launch, plan and measurement contracts."""

    def test_net(self) -> None:
        """Scaling preserves all non-input volumes and cannot silently skip a source."""
        data = _fixture()
        self.assertEqual(sweep._net(data, 100), data)
        scaled = base64.b64decode(sweep._net(data, 75))
        self.assertEqual(scaled.count(b'volume="329"'), 2)
        self.assertIn(b'<route volume="123"/>', scaled)
        self.assertIn(b'volume="2063"', base64.b64decode(sweep._net(data, 125)))
        with self.assertRaises(ValueError):
            sweep._net(base64.b64encode(b"<root/>"), 100)

    def test_matrix_defaults_to_54_without_plan(self) -> None:
        """The legacy CLI still schedules all 54 cases and protects existing output."""
        with TemporaryDirectory() as tmp:
            net = Path(tmp) / "data.xml"
            net.write_bytes(_fixture())
            args = ["sweep", "--out", str(Path(tmp) / "out"), "--jobs", "4", "--simulator-dir", tmp]
            for flag in ("--exe", "--python", "--trainer", "--net"):
                args.extend([flag, str(net)])
            with patch.object(sys, "argv", args), patch.object(sweep, "_run_task") as run:
                self.assertEqual(sweep.main(), 0)
                self.assertEqual(run.call_count, 54)
                self.assertEqual({c.args[1]["dir"] for c in run.call_args_list},
                                 {f"d{d}_s{s}_v{v}" for d, s, v in sweep.CASES})
                self.assertEqual({c.args[2] for c in run.call_args_list}, set(range(7210, 7214)))
                manifest = json.loads((Path(tmp) / "out" / "manifest.json").read_text(encoding="utf8"))
                self.assertEqual(manifest["expected"], 54)
                self.assertEqual(len(manifest["tasks"]), 54)
                with self.assertRaises(FileExistsError):
                    sweep.main()

    def test_plan_runs_only_selected_tasks_with_repeats(self) -> None:
        with TemporaryDirectory() as tmp:
            net = Path(tmp) / "data.xml"
            net.write_bytes(_fixture())
            plan = _plan(demands=[75, 100], seeds=["default", "7"], speeds=[60, 108], repeats=2)
            plan_path = Path(tmp) / "plan.json"
            plan_path.write_text(json.dumps(plan), encoding="utf8")
            args = ["sweep", "--out", str(Path(tmp) / "out"), "--jobs", "2", "--plan", str(plan_path)]
            for flag in ("--exe", "--python", "--trainer", "--net"):
                args.extend([flag, str(net)])
            args.extend(["--simulator-dir", str(net.parent)])
            with patch.object(sys, "argv", args), patch.object(sweep, "_run_task") as run:
                self.assertEqual(sweep.main(), 0)
                self.assertEqual(run.call_count, 16)
                dirs = {c.args[1]["dir"] for c in run.call_args_list}
                self.assertIn("d75_s7_v60_r2", dirs)
                self.assertNotIn("d125_s7_v60_r1", dirs)
                manifest = json.loads((Path(tmp) / "out" / "manifest.json").read_text(encoding="utf8"))
                self.assertEqual(manifest["expected"], 16)
                self.assertEqual(len(manifest["plan"]["demands"]), 3 - 1)
                self.assertTrue((Path(tmp) / "out" / "progress.jsonl").is_file())
                self.assertEqual({t["client_seed"] for t in manifest["tasks"]}, {42})

    def test_plan_absolute_net_path_copies_same_bytes_as_gui_validated(self) -> None:
        """Absolute plan.net_path is read independently of cwd and copied verbatim."""
        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            gui_dir = base / "gui"
            other_dir = base / "repo"
            gui_dir.mkdir()
            other_dir.mkdir()
            gui_net = gui_dir / "same.xml"
            gui_net.write_bytes((sweep.ROOT / "networks/multi_entry_exit_highway.xml").read_bytes())
            other_net = other_dir / "same.xml"
            other_net.write_bytes(base64.b64encode(b'<root><route volume="999"/></root>'))
            plan = _plan(net_path=str(gui_net.resolve()))
            plan_path = base / "plan.json"
            plan_path.write_text(json.dumps(plan), encoding="utf8")
            out = base / "out"
            args = ["sweep", "--out", str(out), "--jobs", "1", "--plan", str(plan_path)]
            for flag in ("--exe", "--python", "--trainer", "--net"):
                args.extend([flag, str(other_net)])
            args.extend(["--simulator-dir", str(base)])
            with patch.object(sys, "argv", args), patch.object(sweep, "_run_task") as run:
                self.assertEqual(sweep.main(), 0)
                self.assertEqual(run.call_count, 1)
            self.assertEqual((out / "current.xml").read_bytes(), gui_net.read_bytes())
            self.assertNotEqual((out / "current.xml").read_bytes(), other_net.read_bytes())
            manifest = json.loads((out / "manifest.json").read_text(encoding="utf8"))
            self.assertEqual(manifest["plan"]["net_path"], str(gui_net.resolve()))
            self.assertEqual(manifest["hashes"]["net"], hashlib.sha256(gui_net.read_bytes()).hexdigest())
            self.assertEqual(manifest["tasks"][0]["net_file"], "current.xml")

            # Earlier current.xml runs hashed --net instead of the selected file.
            manifest["hashes"]["net"] = hashlib.sha256(other_net.read_bytes()).hexdigest()
            (out / "manifest.json").write_text(json.dumps(manifest), encoding="utf8")
            with patch.object(sys, "argv", args + ["--resume"]), patch.object(sweep, "_run_task"):
                self.assertEqual(sweep.main(), 0)
                gui_net.write_bytes(gui_net.read_bytes() + b"\n")
                with self.assertRaisesRegex(ValueError, "指纹"):
                    sweep.main()

    def test_current_map_tasks_use_their_own_scaled_network(self) -> None:
        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            net = base / "多入口.xml"
            source = (sweep.ROOT / "networks/multi_entry_exit_highway.xml").read_bytes()
            net.write_bytes(source)
            plan_path = base / "plan.json"
            plan = _plan(net_path=str(net), demands=[125, 75, 100], seeds=["7", "17"])
            plan_path.write_text(json.dumps(plan), encoding="utf8")
            out = base / "out"
            args = ["sweep", "--out", str(out), "--plan", str(plan_path),
                    "--net", str(base / "unused.xml"), "--simulator-dir", tmp]
            for flag in ("--exe", "--python", "--trainer"):
                args.extend([flag, sys.executable])
            with patch.object(sys, "argv", args), patch.object(sweep, "_run_task") as run:
                self.assertEqual(sweep.main(), 0)
            manifest = json.loads((out / "manifest.json").read_text(encoding="utf8"))
            self.assertEqual(manifest["expected"], 6)
            expected = {75: ([135, 68], 203), 100: ([180, 90], 270), 125: ([225, 113], 338)}
            self.assertEqual((out / "d100.xml").read_bytes(), source)
            self.assertEqual(net.read_bytes(), source)
            self.assertEqual({t["demand_pct"] for t in manifest["tasks"]}, set(expected))
            self.assertCountEqual([call.args[1] for call in run.call_args_list], manifest["tasks"])
            for task in manifest["tasks"]:
                pct = task["demand_pct"]
                self.assertEqual(task["net_file"], f"d{pct}.xml")
                data = (out / task["net_file"]).read_bytes()
                rows = list(ET.fromstring(base64.b64decode(data)).iter("carInput"))
                self.assertEqual([row.attrib["roadNo"] for row in rows], ["1", "5"])
                volumes = [int(row.attrib["volume"]) for row in rows]
                self.assertEqual((volumes, sum(volumes)), expected[pct])

            with patch.object(sys, "argv", args + ["--resume"]), patch.object(sweep, "_run_task") as run:
                (out / "d75.xml").write_bytes(source)
                with self.assertRaisesRegex(ValueError, "d75.xml"):
                    sweep.main()
                net.write_bytes(source + b"\n")
                with self.assertRaisesRegex(ValueError, "指纹"):
                    sweep.main()
                run.assert_not_called()

    def test_attempt_root_plan_with_fresh_data_subdir(self) -> None:
        """GUI keeps plan.json in the attempt root and gives sweep an uncreated data/ dir."""
        with TemporaryDirectory() as tmp:
            attempt = Path(tmp) / "attempt-1"
            attempt.mkdir()
            net = Path(tmp) / "data.xml"
            net.write_bytes(_fixture())
            plan = _plan()
            plan_path = attempt / "plan.json"
            plan_path.write_text(json.dumps(plan), encoding="utf8")
            out = attempt / "data"
            args = ["sweep", "--out", str(out), "--jobs", "1", "--plan", str(plan_path)]
            for flag in ("--exe", "--python", "--trainer", "--net"):
                args.extend([flag, str(net)])
            args.extend(["--simulator-dir", str(net.parent)])
            with patch.object(sys, "argv", args), patch.object(sweep, "_run_task") as run:
                self.assertEqual(sweep.main(), 0)
                self.assertEqual(run.call_count, 1)
                self.assertFalse(run.call_args.args[1]["dir"].startswith("data"))
            self.assertTrue(plan_path.is_file())
            self.assertTrue((out / "manifest.json").is_file())
            self.assertFalse((attempt / "manifest.json").exists())

    def test_plan_client_seed_reaches_client_and_records(self) -> None:
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            (out / "d100.xml").write_bytes(_fixture())
            plan_path = out / "plan.json"
            plan_path.write_text(json.dumps(_plan(
                seeds=["7"], client_seed=77, demand_seed="0",
            )), encoding="utf8")
            task, = sweep.plan_tasks(sweep.load_plan(plan_path))
            self.assertEqual(task["client_seed"], 77)
            args = Namespace(exe=out, python=out, trainer=out, simulator_dir=out)
            with patch.object(sweep.smoke, "_port_open", return_value=False), \
                    patch.object(sweep.smoke, "_wait_port", return_value=True), \
                    patch.object(sweep.smoke, "_kill_tree"), \
                    patch.object(sweep.subprocess, "Popen") as server, \
                    patch.object(sweep.subprocess, "run") as client, \
                    patch.object(sweep, "_validate", return_value={
                        "downstream_exit_count": 9, "mean_reward": 1,
                    }), \
                    patch.object(sweep, "_effective", return_value=({}, {"windows": 114})):
                server.return_value.poll.return_value = None
                client.return_value.returncode = 0
                sweep._run_task(out, task, 7100, args)
                cmd = client.call_args.args[0]
                timing = sweep.pc.default_timing()
                self.assertEqual(cmd[cmd.index("--seed") + 1], "77")
                self.assertEqual(cmd[cmd.index("--time_step") + 1], str(timing["time_step"]))
                self.assertEqual(cmd[cmd.index("--max_sim_time") + 1], str(timing["max_sim_time"]))
                self.assertEqual(server.call_args.args[0][server.call_args.args[0].index("--dt") + 1],
                                 str(timing["time_step"]))
                self.assertEqual(server.call_args.kwargs["env"]["LS_SEED"], "7")
                self.assertEqual(server.call_args.kwargs["env"]["LS_DEMAND_SEED"], "0")
                self.assertNotIn("LS_SEED", client.call_args.kwargs["env"])
                self.assertNotIn("LS_DEMAND_SEED", client.call_args.kwargs["env"])
                record = json.loads((out / task["dir"] / "task.json").read_text(encoding="utf8"))
                self.assertEqual(record["config"]["client_seed"], 77)
                self.assertEqual(record["config"]["demand_seed"], "0")
                meta = json.loads((out / task["dir"] / "case.json").read_text(encoding="utf8"))
                self.assertEqual(meta["client_seed"], 77)

    def test_scenario_catalog(self) -> None:
        """Each demand stream gets unique tasks and a fixed interaction seed."""
        identities = set()
        for seed in ("7", "17"):
            plan = sweep.load_plan(Path(sweep.__file__).parent / "scenarios" / f"highM-{seed}.json")
            tasks = sweep.plan_tasks(plan)
            self.assertEqual([(t["speed_kmh"], t["repeat"]) for t in tasks],
                             [(90, 1), (90, 2), (108, 1), (108, 2)])
            for task in tasks:
                self.assertEqual(sweep.seed_env(task), {"LS_DEMAND_SEED": seed})
                self.assertTrue(task["dir"].endswith("_ds" + seed))
                identities.add(task["task_id"])
        self.assertEqual(len(identities), 8)
        self.assertEqual(sweep.seed_env({"seed": "default"}), {})
        for value in ("0", "18446744073709551615"):
            self.assertEqual(sweep.scenario_seed({"demand_seed": value}), value)

    def test_plan_rejects_bad_inputs(self) -> None:
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "plan.json"
            bad = [
                _plan(engine="java"),
                _plan(experiment_id=""),
                _plan(template="other"),
                _plan(demands=[]),
                _plan(demands=[100, 100]),
                  _plan(net_path="custom.xml", demands=[101]),
                _plan(seeds=["bad seed"]),
                _plan(seeds=["default", "default"]),
                _plan(speeds=[61]),
                *[_plan(demand_seed=v) for v in (True, None, 7, "-1", "00", "１", "18446744073709551616")],
                _plan(repeats=0),
                _plan(repeats=21),
                _plan(client_seed=-1),
                _plan(timing={"time_step": 0.1, "preheat": 60, "ctr_period": 30,
                              "max_sim_time": 3600, "throughput_edge": 4,
                              "init_speed": 108, "fixed": True}),
                _plan(timing={**_plan()["timing"], "fixed": False}),
            ]
            for item in bad:
                path.write_text(json.dumps(item), encoding="utf8")
                with self.assertRaises(ValueError, msg=str(item)):
                    sweep.load_plan(path)

    def test_launch_seeds_server_releases_and_records_task(self) -> None:
        """Seed only the isolated server, release on failure, reject busy ports."""
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            (out / "d100.xml").write_bytes(_fixture())
            args = Namespace(exe=out, python=out, trainer=out, simulator_dir=out)
            with patch.object(sweep.smoke, "_port_open", return_value=False) as busy, \
                    patch.object(sweep.smoke, "_wait_port", return_value=True), \
                    patch.object(sweep.smoke, "_kill_tree") as stop, \
                    patch.object(sweep.subprocess, "Popen") as server, \
                    patch.object(sweep.subprocess, "run") as client, \
                    patch.object(sweep, "_validate", return_value={"downstream_exit_count": 9, "mean_reward": 1}), \
                    patch.object(sweep, "_effective", return_value=({"mode": "fixed"}, {"windows": 114})):
                server.return_value.poll.return_value = None
                client.return_value.returncode = 0
                sweep._run(out, (100, "7", 60), 7100, args)
                self.assertEqual(server.call_args.kwargs["env"]["LS_SEED"], "7")
                self.assertNotIn("LS_SEED", client.call_args.kwargs["env"])
                cmd = client.call_args.args[0]
                self.assertEqual(cmd[cmd.index("--fixed_speed_limit") + 1], "60")
                folder = out / "d100_s7_v60"
                record = json.loads((folder / "task.json").read_text(encoding="utf8"))
                self.assertEqual(record["status"], "done")
                self.assertEqual(record["config"]["sim_seed"], "7")
                self.assertEqual(record["effective"]["windows"], 114)
                self.assertIn("task", (out / "progress.jsonl").read_text(encoding="utf8"))
                task, = sweep.plan_tasks(_plan(seeds=["7"], demand_seed="0"))
                sweep._run_task(out, task, 7100, args)
                self.assertEqual(server.call_args.kwargs["env"]["LS_DEMAND_SEED"], "0")
                self.assertEqual(server.call_args.kwargs["env"]["LS_SEED"], "7")
                self.assertNotIn("LS_DEMAND_SEED", client.call_args.kwargs["env"])
                record = json.loads((out / task["dir"] / "task.json").read_text(encoding="utf8"))
                self.assertEqual(record["config"]["demand_seed"], "0")
                self.assertEqual(record["task_id"], task["task_id"])
                client.side_effect = TimeoutError
                with self.assertRaises(TimeoutError):
                    sweep._run(out, (100, "default", 80), 7100, args)
                self.assertNotIn("LS_SEED", server.call_args.kwargs["env"])
                self.assertEqual(stop.call_count, 3)
                failed = json.loads((out / "d100_sdefault_v80" / "task.json").read_text(encoding="utf8"))
                self.assertEqual(failed["status"], "failed")
                self.assertIn("TimeoutError", failed["error"])
                busy.return_value = True
                with self.assertRaisesRegex(RuntimeError, "busy port"):
                    sweep._run(out, (100, "17", 90), 7100, args)
                self.assertEqual(server.call_count, 3)

    def test_invalid_steps(self) -> None:
        """Reject truncated, non-finite or misconfigured runs before aggregation."""
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            status = root / "status.json"
            status.write_text('{"status":"complete","episodes":1,"episodes_total":1}', encoding="utf8")
            config = dict(mode="fixed", throughput_edge=4, time_step=0.1, preheat=180, ctr_period=30,
                          max_sim_time=3600, fixed_speed_limit=108, init_speed=108, seed=42, rsu_id="RSU_1")
            (root / "config.json").write_text(json.dumps(config), encoding="utf8")
            (root / "episodes.csv").write_text("episode\n1\n", encoding="utf8")
            (root / "windows.jsonl").write_text("", encoding="utf8")
            for value, expected in (("nan", "bad step"), ("0.1", "step/window")):
                (root / "simulation_steps.csv").write_text(
                    f"step,status,error,simulation_time_after_s\n1,ok,,{value}\n", encoding="utf8")
                with self.assertRaisesRegex(ValueError, expected):
                    sweep._validate(root, 108)
            with self.assertRaisesRegex(ValueError, "configuration"):
                sweep._validate(root, 60)
            config["seed"] = 77
            (root / "config.json").write_text(json.dumps(config), encoding="utf8")
            (root / "simulation_steps.csv").write_text(
                "step,status,error,simulation_time_after_s\n1,ok,,nan\n", encoding="utf8")
            with self.assertRaisesRegex(ValueError, "configuration"):
                sweep._validate(root, 108)
            with self.assertRaisesRegex(ValueError, "bad step"):
                sweep._validate(root, 108, 77)
            config["seed"] = 42
            (root / "config.json").write_text(json.dumps(config), encoding="utf8")
            status.write_text('{"status":"failed"}', encoding="utf8")
            with self.assertRaisesRegex(ValueError, "incomplete"):
                sweep._validate(root, 108)

    def test_resume_skips_done_tasks_and_preserves_incomplete_dirs(self) -> None:
        """--resume reuses validated done tasks, backs up incomplete task dirs and reruns only pending."""
        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            net = base / "data.xml"
            net.write_bytes(_fixture())
            plan = _plan(demands=[100], seeds=["default"], speeds=[60, 108])
            plan_path = base / "plan.json"
            plan_path.write_text(json.dumps(plan), encoding="utf8")
            out = base / "out"
            args = ["sweep", "--out", str(out), "--jobs", "1", "--plan", str(plan_path)]
            for flag in ("--exe", "--python", "--trainer", "--net"):
                args.extend([flag, str(net)])
            args.extend(["--simulator-dir", str(base)])

            def first_run(_out, task, *_args, **_kwargs):
                folder = _out / task["dir"]
                folder.mkdir(parents=True, exist_ok=True)
                if task["speed_kmh"] == 60:
                    (folder / "task.json").write_text(
                        json.dumps({"status": "done", "validation": {"ok": True}}), encoding="utf8")
                else:
                    (folder / "partial.txt").write_text("old attempt", encoding="utf8")
                    (folder / "task.json").write_text(
                        json.dumps({"status": "failed", "validation": {"ok": False}}), encoding="utf8")

            with patch.object(sys, "argv", args), patch.object(sweep, "_run_task", side_effect=first_run):
                self.assertEqual(sweep.main(), 0)
            manifest_before = (out / "manifest.json").read_text(encoding="utf8")
            second_dir = out / "d100_sdefault_v108_r1"
            incomplete = out / "d100_sdefault_v108_r1.incomplete-1"
            self.assertTrue((second_dir / "partial.txt").is_file())

            resumed_calls = []

            def second_run(_out, task, *_args, **_kwargs):
                resumed_calls.append(task["dir"])
                folder = _out / task["dir"]
                folder.mkdir(parents=True, exist_ok=True)
                (folder / "task.json").write_text(
                    json.dumps({"status": "done", "validation": {"ok": True}}), encoding="utf8")

            with patch.object(sys, "argv", args + ["--resume"]), \
                    patch.object(sweep, "_run_task", side_effect=second_run):
                self.assertEqual(sweep.main(), 0)
            self.assertEqual(resumed_calls, ["d100_sdefault_v108_r1"])
            self.assertTrue((incomplete / "partial.txt").is_file(), "旧未完成目录必须保留")
            self.assertFalse((second_dir / "partial.txt").exists(), "原目录应重新开始")
            self.assertEqual((out / "manifest.json").read_text(encoding="utf8"), manifest_before)
            self.assertEqual(sweep._task_is_done(out, {"dir": "d100_sdefault_v60_r1"}), True)
            self.assertEqual(sweep._task_is_done(out, {"dir": "d100_sdefault_v108_r1"}), True)

            changed = _plan(demands=[75, 100], seeds=["default"], speeds=[60, 108])
            plan_path.write_text(json.dumps(changed), encoding="utf8")
            args2 = ["sweep", "--out", str(out), "--jobs", "1", "--plan", str(plan_path)]
            for flag in ("--exe", "--python", "--trainer", "--net"):
                args2.extend([flag, str(net)])
            args2.extend(["--simulator-dir", str(base), "--resume"])
            with patch.object(sys, "argv", args2), patch.object(sweep, "_run_task") as run:
                with self.assertRaisesRegex(ValueError, "不一致"):
                    sweep.main()
                self.assertEqual(run.call_count, 0)
