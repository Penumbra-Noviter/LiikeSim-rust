"""Scenario catalog, scenario plans and scenario-aware analysis contracts."""
from __future__ import annotations

import base64
import io
import json
import sys
import xml.etree.ElementTree as ET
from argparse import Namespace
from contextlib import redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benchmarks/vsl"))
import analyze
import compare_engines
import cross_engine
import scenario_library as sl
import sweep
import task_record as tr

__all__ = []
VOLUMES = (438, 1650, 438, 150, 500, 150)
CATALOG = ROOT / "benchmarks/vsl/scenarios/catalog.json"


def _fixture() -> bytes:
    tags = "".join(f'<carInput volume="{v}"/>' for v in VOLUMES)
    return base64.b64encode((tags + '<route volume="123"/>').encode())


def _decoded(data: bytes) -> str:
    return base64.b64decode(data).decode()


def _scenario(**overrides: object) -> dict:
    scene = {"id": "train-x", "split": "train", "mainline_pct": [75, 100, 125],
             "ramp_pct": [100, 100, 100], "demand_seed": "7", "interaction_seed": "7"}
    scene.update(overrides)
    return scene


def _scenario_plan(**overrides: object) -> dict:
    plan = {"schema_version": 1, "experiment_id": "exp-sc", "template": "highM",
            "engine": "rust", "scenario": _scenario(), "speeds": [108, 90],
            "repeats": 2, "client_seed": 42}
    plan.update(overrides)
    return plan


def _catalog(*scenarios: dict, **overrides: object) -> dict:
    payload = {"schema_version": 1, "network": "highM", "scenarios": list(scenarios)}
    payload.update(overrides)
    return payload


class TestScenarioCatalog(TestCase):
    """The catalog covers the axes, splits inputs and rejects duplicates."""

    def test_shipped_catalog_covers_axes_and_splits(self) -> None:
        catalog = sl.load_catalog(CATALOG)
        scenarios = catalog["scenarios"]
        self.assertEqual(catalog["network"], "highM")
        self.assertEqual({s["split"] for s in scenarios}, set(sl.SPLITS))
        self.assertGreaterEqual(sum(s["split"] == "train" for s in scenarios), 8)
        for key in ("mainline_pct", "ramp_pct"):
            self.assertGreaterEqual(len({tuple(s[key]) for s in scenarios}), 4)
            self.assertTrue(any(len(set(s[key])) > 1 for s in scenarios))
        for key in ("demand_seed", "interaction_seed"):
            self.assertGreaterEqual(len({s[key] for s in scenarios}), 2)
        signatures = [sl.scenario_signature(s) for s in scenarios]
        self.assertEqual(len(signatures), len(set(signatures)))
        self.assertEqual(len({s["id"] for s in scenarios}), len(scenarios))

    def test_duplicate_inputs_and_ids_are_detected(self) -> None:
        first = _scenario(id="a", split="train", mainline_pct=100)
        same = _scenario(id="b", split="test", mainline_pct=[100, 100, 100])
        with self.assertRaisesRegex(ValueError, "duplicate.*train/a.*test/b"):
            sl.validate_catalog(_catalog(first, same))
        with self.assertRaisesRegex(ValueError, "duplicate scenario id"):
            sl.validate_catalog(_catalog(_scenario(id="same", split="train"),
                                         _scenario(id="same", split="test", demand_seed="17")))
        with self.assertRaisesRegex(ValueError, "duplicate.*train/c.*train/d"):
            sl.validate_catalog(_catalog(_scenario(id="c"), _scenario(id="d")))
        base = _scenario()
        self.assertEqual(sl.scenario_signature(base),
                         sl.scenario_signature(_scenario(mainline_pct=[75, 100, 125])))
        for change in ({"ramp_pct": [100, 100, 125]}, {"demand_seed": "17"},
                       {"interaction_seed": "17"}):
            self.assertNotEqual(sl.scenario_signature(base),
                                sl.scenario_signature(_scenario(**change)))
        plain = _scenario(mainline_pct=100, ramp_pct=100, demand_seed="default",
                          interaction_seed="default")
        self.assertEqual(sl.scenario_signature(plain), (VOLUMES, "default", "default"))

    def test_catalog_rejects_bad_entries(self) -> None:
        bad = [
            _catalog(schema_version=2), _catalog(network="other"), _catalog(scenarios=[]),
            _catalog(extra=1), _catalog("not-an-object"),
            _catalog(_scenario(split="dev")), _catalog(_scenario(id="bad/id")),
            _catalog(_scenario(id="")), _catalog(_scenario(extra="x")),
            _catalog(_scenario(mainline_pct=True)), _catalog(_scenario(mainline_pct=0)),
            _catalog(_scenario(mainline_pct=-1)), _catalog(_scenario(mainline_pct=[100, 100])),
            _catalog(_scenario(mainline_pct=[100, 100, 0])),
            _catalog(_scenario(ramp_pct=[100, 100, True])),
            *[_catalog(_scenario(demand_seed=v)) for v in
              (True, None, 7, "-1", "00", "１", "18446744073709551616")],
            *[_catalog(_scenario(interaction_seed=v)) for v in
              (True, None, 7, "", "bad seed", "1 2", "00", "１", "18446744073709551616")],
            _catalog(_scenario(), scenarios={"id": "x"}),
        ]
        for item in bad:
            with self.subTest(item=item):
                with self.assertRaises(ValueError):
                    sl.validate_catalog(item)

    def test_build_plan_shares_scenario_for_different_policies(self) -> None:
        scene = next(s for s in sl.load_catalog(CATALOG)["scenarios"]
                     if s["split"] == "train")
        p108, p90 = sl.build_plan(scene, speeds=[108]), sl.build_plan(scene, speeds=[90],
                                                                     repeats=2)
        self.assertEqual(p108["scenario"], p90["scenario"])
        self.assertEqual(p108["experiment_id"], f"highM-{scene['id']}")
        with TemporaryDirectory() as tmp:
            paths = [Path(tmp) / "a.json", Path(tmp) / "b.json"]
            paths[0].write_text(json.dumps(p108), encoding="utf8")
            paths[1].write_text(json.dumps(p90), encoding="utf8")
            plans = [sweep.load_plan(path) for path in paths]
            self.assertEqual(plans[0]["scenario"], plans[1]["scenario"])
            for plan, speed in zip(plans, (108, 90)):
                tasks = sweep.plan_tasks(plan)
                self.assertEqual({t["scenario_id"] for t in tasks}, {scene["id"]})
                self.assertEqual({t["speed_kmh"] for t in tasks}, {speed})
        for kwargs in ({"speeds": []}, {"speeds": [61]}, {"speeds": [108], "repeats": 0}):
            with self.subTest(kwargs=kwargs):
                with self.assertRaises(ValueError):
                    sl.build_plan(scene, **kwargs)

    def test_write_plans_and_cli(self) -> None:
        catalog = sl.load_catalog(CATALOG)
        expected = [s for s in catalog["scenarios"] if s["split"] == "validation"]
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "plans"
            paths = sl.write_plans(catalog, "validation", [108, 90], out)
            self.assertEqual({p.name for p in paths}, {f"{s['id']}.json" for s in expected})
            for path in paths:
                self.assertEqual(sweep.load_plan(path)["scenario"]["split"], "validation")
            before = paths[0].read_bytes()
            with self.assertRaises(FileExistsError):
                sl.write_plans(catalog, "validation", [108], out)
            self.assertEqual(paths[0].read_bytes(), before)
            with self.assertRaises(ValueError):
                sl.write_plans(catalog, "dev", [108], Path(tmp) / "bad")
            with redirect_stdout(io.StringIO()) as text:
                self.assertEqual(sl.main(["validate", "--catalog", str(CATALOG)]), 0)
            self.assertIn("train", text.getvalue())
            with redirect_stdout(io.StringIO()) as text:
                self.assertEqual(sl.main(["list", "--catalog", str(CATALOG),
                                          "--split", "test"]), 0)
            test_scenes = [s for s in catalog["scenarios"] if s["split"] == "test"]
            for scene in test_scenes:
                self.assertIn(scene["id"], text.getvalue())
            plan_path = Path(tmp) / "plan.json"
            self.assertEqual(sl.main(["plan", test_scenes[0]["id"], "--speeds", "108,90",
                                      "--catalog", str(CATALOG), "--out", str(plan_path)]), 0)
            plan = sweep.load_plan(plan_path)
            self.assertEqual((plan["scenario"]["id"], plan["speeds"]),
                             (test_scenes[0]["id"], [108, 90]))
        with self.assertRaises(SystemExit):
            sl.main(["list", "--split", "dev"])


class TestScenarioPlan(TestCase):
    """Scenario plans validate, expand, write scenario XML and carry both seeds."""

    def test_uniform_demand_net_scales_each_carinput_and_preserves_total(self) -> None:
        xml = (
            '<root><carInput roadNo="1" startTime="0" endTime="10" volume="3"/>'
            '<carInput roadNo="1" startTime="11" endTime="20" volume="4"/>'
            '<carInput roadNo="7" startTime="0" endTime="20" volume="5"/></root>'
        ).encode()
        wrapped = base64.b64encode(xml)
        scaled = base64.b64decode(sweep.uniform_demand_net(wrapped, 125))
        self.assertIn(b'roadNo="1" startTime="0" endTime="10" volume="4"', scaled)
        self.assertIn(b'roadNo="1" startTime="11" endTime="20" volume="5"', scaled)
        self.assertIn(b'roadNo="7" startTime="0" endTime="20" volume="6"', scaled)
        self.assertEqual(sum(int(row.attrib["volume"]) for row in ET.fromstring(scaled)), 15)
        self.assertEqual(sweep.uniform_demand_net(xml, 100), xml)

    def test_uniform_demand_preserves_everything_except_real_input_volumes(self) -> None:
        xml = (
            b'\xef\xbb\xbf<root><!-- <carInput volume="9"/> -->\r\n'
            b'<![CDATA[<carInput volume="8"/>]]><route volume="10"/>'
            b'<carInput ciName="a > b" data-volume="3" volume = \'2\'>'
            b'<vehicleProperty volume="11"/></carInput>'
            b'<carInput volume="2" /><carInput volume="0"/></root>'
        )
        # At 75%, two inputs of 2 round to 2 each. Rounding the combined demand gives 3.
        self.assertEqual(sweep.uniform_demand_net(xml, 75), xml)
        up = xml.replace(b"'2'", b"'3'").replace(b'volume="2"', b'volume="3"')
        self.assertEqual(sweep.uniform_demand_net(xml, 125), up)
        wrapped = b"\n" + base64.encodebytes(xml[3:])
        self.assertEqual(sweep.uniform_demand_net(wrapped, 100), wrapped)
        self.assertEqual(base64.b64decode(sweep.uniform_demand_net(wrapped, 125)), up[3:])

    def test_uniform_demand_validates_even_at_100_percent(self) -> None:
        for bad in (
            b'<root><carInput volume="1.5"/></root>',
            b'<root><carInput volume="9007199254740992"/></root>',
            b'<!DOCTYPE root><root><carInput volume="4"/></root>',
            b'<root><carInput volume="1"/><carInput volume="-1"/></root>',
            b'<root><carInput/></root>',
            b'<root><carInput data-volume="1"/></root>',
            b'<root><carInput volume="1" volume="2"/></root>',
            b'<root><!-- <carInput volume="2"/> --></root>',
            b'<root><carInput volume="2"/>',
            b'<root/>',
        ):
            for pct in (100, 125):
                with self.subTest(bad=bad, pct=pct), self.assertRaises(ValueError):
                    sweep.uniform_demand_net(bad, pct)
        for pct in (True, 0, -1, 75.5):
            with self.subTest(pct=pct), self.assertRaises(ValueError):
                sweep.uniform_demand_net(b'<root><carInput volume="1"/></root>', pct)

    def test_scaled_net_and_scenario_net(self) -> None:
        data = _fixture()
        self.assertEqual(sweep.scaled_net(data, [100] * 6), data)
        scaled = _decoded(sweep.scaled_net(data, [75, 100, 125, 100, 75, 125]))
        for volume in (329, 1650, 548, 150, 375, 188):
            self.assertIn(f'<carInput volume="{volume}"/>', scaled)
        self.assertIn('<route volume="123"/>', scaled)
        self.assertEqual(sweep._net(data, 75), sweep.scaled_net(data, [75] * 6))
        scene = sweep.normalize_scenario(_scenario())
        self.assertEqual(sweep.scenario_net(data, scene),
                         sweep.scaled_net(data, [75, 100, 125, 100, 100, 100]))
        for pcts in ([100] * 5, [100] * 7, [100, 0, 100, 100, 100, 100],
                     [100, True, 100, 100, 100, 100], [100, -1, 100, 100, 100, 100]):
            with self.assertRaises(ValueError):
                sweep.scaled_net(data, list(pcts))
        with self.assertRaises(ValueError):
            sweep._net(data, 0)
        with self.assertRaises(ValueError):
            sweep.scaled_net(base64.b64encode(b'<carInput volume="999"/>'), [100] * 6)

    def test_scenario_plan_normalizes_and_expands(self) -> None:
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "plan.json"
            path.write_text(json.dumps(_scenario_plan()), encoding="utf8")
            plan = sweep.load_plan(path)
        self.assertEqual(plan["scenario"]["mainline_pct"], [75, 100, 125])
        for key in ("demands", "seeds", "demand_seed"):
            self.assertNotIn(key, plan)
        tasks = sweep.plan_tasks(plan)
        self.assertEqual(len(tasks), 4)
        self.assertEqual({t["speed_kmh"] for t in tasks}, {108, 90})
        self.assertEqual({t["repeat"] for t in tasks}, {1, 2})
        self.assertEqual(len({t["task_id"] for t in tasks}), len(tasks))
        self.assertEqual(len({t["dir"] for t in tasks}), len(tasks))
        for task in tasks:
            self.assertEqual((task["scenario_id"], task["split"], task["demand_seed"],
                              task["seed"], task["client_seed"], task["net_file"]),
                             ("train-x", "train", "7", "7", 42, "sctrain-x.xml"))
            self.assertEqual((task["mainline_pct"], task["ramp_pct"]),
                             ([75, 100, 125], [100, 100, 100]))
            self.assertTrue(task["dir"].startswith("sctrain-x_s7_v"))
            self.assertEqual(sweep.seed_env(task), {"LS_SEED": "7", "LS_DEMAND_SEED": "7"})
        scalar = _scenario_plan(scenario=_scenario(mainline_pct=100, ramp_pct=125,
                                                   demand_seed="default",
                                                   interaction_seed="default"),
                                speeds=[108], repeats=1)
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "plan.json"
            path.write_text(json.dumps(scalar), encoding="utf8")
            normalized = sweep.load_plan(path)
        self.assertEqual(normalized["scenario"]["mainline_pct"], [100, 100, 100])
        self.assertEqual(normalized["scenario"]["ramp_pct"], [125, 125, 125])
        task, = sweep.plan_tasks(normalized)
        self.assertEqual(sweep.seed_env(task), {})

    def test_scenario_plan_rejects_conflicts_and_bad_scenario(self) -> None:
        bad = [_scenario_plan(net_path="custom.xml"), _scenario_plan(demands=[100]),
               _scenario_plan(seeds=["default"]),
               _scenario_plan(demand_seed="7"), _scenario_plan(scenario=[]),
               _scenario_plan(scenario=_scenario(split="dev")),
               _scenario_plan(scenario=_scenario(id="bad/id")),
               _scenario_plan(scenario=_scenario(mainline_pct=True)),
               _scenario_plan(scenario=_scenario(mainline_pct=[100, 100])),
               _scenario_plan(scenario=_scenario(ramp_pct=[100, 100, 0])),
               _scenario_plan(scenario=_scenario(demand_seed="00")),
               _scenario_plan(scenario=_scenario(demand_seed=7)),
               _scenario_plan(scenario=_scenario(interaction_seed="bad seed")),
               _scenario_plan(scenario=_scenario(interaction_seed=None)),
               _scenario_plan(scenario=_scenario(extra="x"))]
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "plan.json"
            for item in bad:
                with self.subTest(item=item):
                    path.write_text(json.dumps(item), encoding="utf8")
                    with self.assertRaises(ValueError):
                        sweep.load_plan(path)

    def test_scenario_plan_main_writes_scenario_net_and_manifest(self) -> None:
        with TemporaryDirectory() as tmp:
            net = Path(tmp) / "data.xml"
            net.write_bytes(_fixture())
            plan_path = Path(tmp) / "plan.json"
            plan_path.write_text(json.dumps(_scenario_plan(repeats=1)), encoding="utf8")
            args = ["sweep", "--out", str(Path(tmp) / "out"), "--jobs", "2",
                    "--plan", str(plan_path)]
            for flag in ("--exe", "--python", "--trainer", "--net"):
                args.extend([flag, str(net)])
            args.extend(["--simulator-dir", str(net.parent)])
            with patch.object(sys, "argv", args), patch.object(sweep, "_run_task") as run:
                self.assertEqual(sweep.main(), 0)
            self.assertEqual(run.call_count, 2)
            out = Path(tmp) / "out"
            self.assertTrue((out / "sctrain-x.xml").is_file())
            self.assertFalse((out / "d100.xml").exists())
            decoded = _decoded((out / "sctrain-x.xml").read_bytes())
            for volume in (329, 1650, 548, 150, 500, 150):
                self.assertIn(f'<carInput volume="{volume}"/>', decoded)
            manifest = json.loads((out / "manifest.json").read_text(encoding="utf8"))
            self.assertEqual(manifest["expected"], 2)
            self.assertEqual(manifest["plan"]["scenario"]["id"], "train-x")
            self.assertEqual({(t["scenario_id"], t["split"], t["net_file"], t["demand_seed"])
                              for t in manifest["tasks"]},
                             {("train-x", "train", "sctrain-x.xml", "7")})

    def test_scenario_task_record_and_run_passes_both_seeds(self) -> None:
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            (out / "sctrain-x.xml").write_bytes(_fixture())
            plan_path = out / "plan.json"
            plan_path.write_text(json.dumps(_scenario_plan(speeds=[108], repeats=1)),
                                 encoding="utf8")
            task, = sweep.plan_tasks(sweep.load_plan(plan_path))
            config = sweep._task_record("exp-sc", task, out, 7100, None, {})["config"]
            self.assertEqual((config["scenario_id"], config["split"], config["mainline_pct"],
                              config["ramp_pct"], config["demand_seed"], config["sim_seed"],
                              config["client_seed"]),
                             ("train-x", "train", [75, 100, 125], [100, 100, 100], "7", "7", 42))
            args = Namespace(exe=out, python=out, trainer=out, simulator_dir=out)
            with patch.object(sweep.smoke, "_port_open", return_value=False), \
                    patch.object(sweep.smoke, "_wait_port", return_value=True), \
                    patch.object(sweep.smoke, "_kill_tree"), \
                    patch.object(sweep.subprocess, "Popen") as server, \
                    patch.object(sweep.subprocess, "run") as client, \
                    patch.object(sweep, "_validate", return_value={
                        "downstream_exit_count": 9, "mean_reward": 1}), \
                    patch.object(sweep, "_effective", return_value=({}, {"windows": 114})):
                server.return_value.poll.return_value = None
                client.return_value.returncode = 0
                sweep._run_task(out, task, 7100, args)
                self.assertEqual(server.call_args.kwargs["env"]["LS_SEED"], "7")
                self.assertEqual(server.call_args.kwargs["env"]["LS_DEMAND_SEED"], "7")
                self.assertNotIn("LS_SEED", client.call_args.kwargs["env"])
                cmd = client.call_args.args[0]
                self.assertEqual(cmd[cmd.index("--seed") + 1], "42")
                saved = json.loads((out / task["dir"] / "task.json").read_text(encoding="utf8"))
                self.assertEqual(saved["config"]["scenario_id"], "train-x")
                self.assertEqual(saved["config"]["split"], "train")
                self.assertEqual(saved["config"]["mainline_pct"], [75, 100, 125])
                meta = json.loads((out / task["dir"] / "case.json").read_text(encoding="utf8"))
                self.assertEqual((meta["scenario_id"], meta["split"], meta["demand_seed"],
                                  meta["mainline_pct"], meta["ramp_pct"]),
                                 ("train-x", "train", "7", [75, 100, 125], [100, 100, 100]))


class TestScenarioAnalysis(TestCase):
    """Analysis binds tasks to the scenario and uses scenario-specific net files."""

    @staticmethod
    def _plan(tmp: str) -> dict:
        path = Path(tmp) / "plan.json"
        path.write_text(json.dumps(_scenario_plan(speeds=[108, 90], repeats=1)),
                        encoding="utf8")
        return sweep.load_plan(path)

    @staticmethod
    def _manifest(root: Path, plan: dict, tasks: list[dict]) -> None:
        payload = {"schema_version": 1, "experiment_id": plan["experiment_id"],
                   "engine": "rust", "profile": "formal", "expected": len(tasks),
                   "tasks": tasks, "plan": plan}
        (root / "manifest.json").write_text(json.dumps(payload), encoding="utf8")

    def test_tasks_bind_to_scenario_and_reject_mismatch(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            plan = self._plan(tmp)
            tasks = sweep.plan_tasks(plan)
            self._manifest(root, plan, tasks)
            loaded, meta = analyze._tasks(root)
            self.assertEqual((meta["scenario"]["id"], meta["demand_seed"]), ("train-x", "7"))
            self.assertEqual([t["scenario_id"] for t in loaded], ["train-x", "train-x"])
            for key, value in (("scenario_id", "other"), ("split", "test"),
                               ("mainline_pct", [100, 100, 100]),
                               ("ramp_pct", [75, 100, 100]),
                               ("demand_seed", "17"), ("seed", "17")):
                with self.subTest(key=key):
                    self._manifest(root, plan, [dict(t, **{key: value}) for t in tasks])
                    with self.assertRaisesRegex(ValueError, "scenario|seed"):
                        analyze._tasks(root)

    def test_row_uses_scenario_net_and_checks_scenario_config(self) -> None:
        episode = {"downstream_mean_travel_time_s": 12.0, "stop_event_count_sum": 1,
                   "merge_speed_ms": 20.0, "vsl_speed_ms": 22.0, "mean_reward": -1.0,
                   "congestion_penalty_sum": 0.5, "wall_seconds": 2.0}
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            task = sweep.plan_tasks(self._plan(tmp))[0]
            root.joinpath(task["net_file"]).write_bytes(_fixture())
            folder = root / task["dir"]
            folder.mkdir()
            (folder / "windows.jsonl").write_text("", encoding="utf8")
            config = {"demand_pct": 100, "sim_seed": "7", "speed_kmh": 108, "repeat": 1,
                      "demand_seed": "7", "client_seed": 42,
                      "net_sha256": sweep.rc.hash_file(root / task["net_file"]),
                      "scenario_id": "train-x", "split": "train",
                      "mainline_pct": [75, 100, 125], "ramp_pct": [100, 100, 100]}

            def write(cfg: dict) -> None:
                record = {"status": "done", "validation": {"ok": True}, "config": cfg}
                (folder / "task.json").write_text(json.dumps(record), encoding="utf8")

            def row(cfg: dict) -> dict:
                write(cfg)
                with patch.object(analyze.rc, "validate_run_folder", return_value=episode), \
                        patch.object(analyze, "_jsonl", side_effect=[[], [{}]]), \
                        patch.object(analyze, "_join", return_value=dict(exits=1)):
                    return analyze._row(root, task)

            result = row(config)
            self.assertEqual((result["scenario_id"], result["split"], result["demand_seed"]),
                             ("train-x", "train", "7"))
            for key, value in (("scenario_id", "other"), ("split", "test"),
                               ("mainline_pct", [100, 100, 100]),
                               ("ramp_pct", [75, 100, 100])):
                with self.subTest(key=key):
                    with self.assertRaisesRegex(ValueError, "scenario"):
                        row(dict(config, **{key: value}))

    def test_replay_uses_scenario_net_and_both_seeds(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            task = sweep.plan_tasks(self._plan(tmp))[0]
            (root / task["net_file"]).write_bytes(_fixture())
            (root / "replay").mkdir()
            with patch.object(analyze.subprocess, "run") as proc:
                proc.return_value.stdout = b"{}"
                analyze._replay(root, task)
            self.assertEqual(proc.call_args.args[0][1], str(root / task["net_file"]))
            self.assertEqual(proc.call_args.kwargs["env"]["LS_SEED"], "7")
            self.assertEqual(proc.call_args.kwargs["env"]["LS_DEMAND_SEED"], "7")
            self.assertEqual((root / "replay" / (task["dir"] + ".jsonl")).read_bytes(), b"{}")

    def test_summarize_and_cross_engine_rejection(self) -> None:
        rows = [dict(demand_pct=100, speed_kmh=speed, seed="7", repeat=1,
                     scenario_id="train-x", split="train", exits=exits)
                for speed, exits in ((108, 10), (90, 8))]
        summary = analyze._summarize(rows)
        self.assertTrue(all((r["scenario_id"], r["split"]) == ("train-x", "train")
                            for r in summary))
        self.assertTrue(all(not any(k.startswith(("scenario_id_", "split_")) for k in r)
                            for r in summary))
        self.assertEqual(next(r for r in summary if r["speed_kmh"] == 90)["exits_delta"], -2)
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            path = root / "plan.json"
            path.write_text(json.dumps(_scenario_plan()), encoding="utf8")
            with self.assertRaisesRegex(ValueError, "scenario"):
                cross_engine.load_plan(path)
            for demands in ([100], [75, 125]):
                custom = dict(schema_version=1, experiment_id="custom", template="highM",
                              engine="rust", net_path="custom.xml", demands=demands,
                              seeds=["default"], speeds=[108])
                path.write_text(json.dumps(custom), encoding="utf8")
                with self.assertRaisesRegex(ValueError, "net_path"):
                    cross_engine.load_plan(path)
            config = {"net": "n.xml", "net_sha256": "x", "demand_pct": 100, "speed_kmh": 108,
                      "demand_seed": "7", "client_seed": 42, "sim_seed": "7",
                      "sim_seed_controlled": True, "repeat": 1, "port": 7100,
                      "time_step": 0.1, "preheat": 180, "ctr_period": 30,
                      "max_sim_time": 3600, "throughput_edge": 4, "init_speed": 108,
                      "fixed_speed_limit": 108, "client_mode": "fixed",
                      "scenario_id": "train-x", "split": "train",
                      "mainline_pct": [75, 100, 125], "ramp_pct": [100, 100, 100]}
            folder = root / "task"
            record = tr.new_task("exp-sc", "rust", config, {}, folder)
            tr.set_status(record, "done", exit_code=0,
                          validation={"ok": True, "errors": [], "checked_at": None})
            tr.write_task_atomic(folder / "task.json", record)
            with self.assertRaisesRegex(ValueError, "scenario"):
                compare_engines.scan_tasks(root)


class TestScenarioNonHighMNetwork(TestCase):
    """场景目录不再限定 highM：六条 carInput 的任意网都能承场景。"""

    SCENE = {
        "id": "t1", "split": "train", "mainline_pct": 100, "ramp_pct": 100,
        "demand_seed": "default", "interaction_seed": "default",
    }

    def test_catalog_carries_the_network_into_each_scenario(self) -> None:
        net = "networks/orig_trunk_demo_a.xml"
        catalog = sl.validate_catalog(
            {"schema_version": 1, "network": net,
             "scenarios": [dict(self.SCENE, network=net)]})
        self.assertEqual(catalog["network"], net)
        self.assertEqual(catalog["scenarios"][0]["network"], net)

    def test_scenario_scales_a_non_highm_network_by_its_own_baselines(self) -> None:
        net = "networks/orig_trunk_demo_a.xml"
        source = (ROOT / net).read_bytes()
        base = sweep.car_input_volumes(source)
        self.assertEqual(len(base), 6, "该示例网应有六条 carInput（两条入口 × 三时段）")
        scene = dict(self.SCENE, network=net)
        # 100% 逐条不变
        self.assertEqual(sweep.car_input_volumes(sweep.scenario_net(source, scene)), base)
        # 逐段百分比按 carInput 文档顺序生效
        scaled_scene = dict(scene, mainline_pct=[50, 100, 200])
        got = sweep.car_input_volumes(sweep.scenario_net(source, scaled_scene))
        expect = tuple((v * p + 50) // 100 for v, p in zip(base, [50, 100, 200, 100, 100, 100]))
        self.assertEqual(got, expect)

    def test_network_without_six_inputs_is_rejected_with_direction(self) -> None:
        net = "networks/multi_entry_exit_highway.xml"  # 两条 carInput
        scene = dict(self.SCENE, network=net)
        with self.assertRaisesRegex(ValueError, "6 条 carInput"):
            sweep.scenario_net((ROOT / net).read_bytes(), scene)
