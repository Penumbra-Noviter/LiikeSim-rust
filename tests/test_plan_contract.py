"""Shared plan schema, formal timing and seed grammar (TD-273)."""
from __future__ import annotations

import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/vsl"))
import cross_engine as xe
import plan_contract as pc
import sweep
import task_record as tr

__all__ = []


def _gui_plan() -> dict:
    """The user-selected fields emitted by gui/src/experiment.rs::plan_json."""
    return {
        "schema_version": 1,
        "experiment_id": "gui-attempt-3",
        "template": "highM",
        "engine": "rust",
        "demands": [75, 100, 125],
        "seeds": ["default", "7", "17"],
        "speeds": [60, 70, 80, 90, 100, 108],
        "repeats": 1,
        "client_seed": 42,
        "demand_seed": "default",
    }


class TestPlanContract(TestCase):
    def test_shared_plan_defaults_json_is_the_owner(self) -> None:
        defaults = json.loads(
            (Path(__file__).resolve().parents[1] / "benchmarks/vsl/plan_defaults.json")
            .read_text(encoding="utf-8")
        )
        self.assertEqual(pc.PLAN_SCHEMA_VERSION, defaults["schema_version"])
        self.assertEqual(pc.TEMPLATE, defaults["template"])
        self.assertEqual(tuple(pc.SPEEDS), tuple(defaults["speeds"]))
        self.assertEqual(pc.default_timing(), defaults["timing"])
        self.assertEqual(
            tr.FORMAL_TIMING,
            {key: value for key, value in defaults["timing"].items() if key != "fixed"},
        )

    def test_gui_plan_shape_and_single_formal_timing(self) -> None:
        timing = pc.default_timing()
        self.assertEqual(
            timing,
            {
                "time_step": 0.1,
                "preheat": 180,
                "ctr_period": 30,
                "max_sim_time": 3600,
                "throughput_edge": 4,
                "init_speed": 108,
                "fixed": True,
            },
        )
        for key, expected in tr.FORMAL_TIMING.items():
            self.assertLessEqual(abs(float(timing[key]) - float(expected)), 1e-9)
        self.assertEqual(sweep._default_timing(), timing)
        plan = pc.normalize_plan(_gui_plan())
        self.assertEqual(plan["experiment_id"], "gui-attempt-3")
        self.assertEqual(plan["demands"], [75, 100, 125])
        self.assertEqual(plan["seeds"], ["default", "7", "17"])
        self.assertEqual(plan["timing"], timing)
        self.assertEqual(len(pc.plan_tasks(plan)), 54)

    def test_seed_grammar_is_canonical_in_both_loaders(self) -> None:
        base = _gui_plan()
        for bad in ("²", "007", "00", "１", "-1", "+1", "18446744073709551616"):
            with self.subTest(seed=bad), TemporaryDirectory() as tmp:
                path = Path(tmp) / "plan.json"
                path.write_text(json.dumps(dict(base, seeds=[bad])), encoding="utf8")
                with self.assertRaises(ValueError):
                    sweep.load_plan(path)
                with self.assertRaises(ValueError):
                    xe.load_plan(path)
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "plan.json"
            path.write_text(json.dumps(dict(base, seeds=["0", "18446744073709551615"])),
                            encoding="utf8")
            self.assertEqual(sweep.load_plan(path)["seeds"], ["0", "18446744073709551615"])

    def test_timing_validation_is_identical_for_both_runners(self) -> None:
        base = _gui_plan()
        timing = pc.default_timing()
        for timing in (
            "bad",
            {**timing, "extra": 1},
            {**timing, "preheat": 60},
            {**timing, "fixed": False},
        ):
            with self.subTest(timing=timing), TemporaryDirectory() as tmp:
                path = Path(tmp) / "plan.json"
                path.write_text(json.dumps(dict(base, timing=timing)), encoding="utf8")
                for loader in (sweep.load_plan, xe.load_plan):
                    with self.assertRaises(ValueError):
                        loader(path)

    def test_cross_engine_rejects_scenario_and_demand_seed_via_adapter(self) -> None:
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "plan.json"
            path.write_text(json.dumps({
                "schema_version": 1, "experiment_id": "exp", "template": "highM",
                "engine": "rust", "demands": [100], "seeds": ["default"],
                "speeds": [108], "demand_seed": "7",
            }), encoding="utf8")
            with self.assertRaisesRegex(ValueError, "demand_seed"):
                xe.load_plan(path)
            self.assertEqual(sweep.load_plan(path)["demand_seed"], "7")

    def test_task_expansion_has_one_owner_and_runner_dirs_are_adapters(self) -> None:
        plan = pc.normalize_plan(_gui_plan())
        sweep_tasks = sweep.plan_tasks(plan)
        cross_tasks = xe.plan_tasks(plan)
        self.assertEqual(
            [(t["task_id"], t["demand_pct"], t["seed"], t["speed_kmh"], t["repeat"])
             for t in sweep_tasks],
            [(t["task_id"], t["demand_pct"], t["seed"], t["speed_kmh"], t["repeat"])
             for t in cross_tasks],
        )
        self.assertTrue(all(t["dir"].startswith("d") for t in sweep_tasks))
        self.assertTrue(all(t["dir"] == t["task_id"] for t in cross_tasks))
        self.assertEqual(pc.plan_tasks(plan, dir_style="sweep"), sweep_tasks)
        self.assertEqual(pc.plan_tasks(plan, dir_style="task_id"), cross_tasks)

    def test_java_plan_requires_uncontrolled_seed(self) -> None:
        base = dict(_gui_plan(), engine="java", seeds=["uncontrolled"])
        self.assertEqual(pc.normalize_plan(base)["seeds"], ["uncontrolled"])
        with self.assertRaisesRegex(ValueError, "uncontrolled"):
            pc.normalize_plan(dict(base, seeds=["default"]))
        with self.assertRaisesRegex(ValueError, "rust engine"):
            pc.normalize_plan({
                "schema_version": 1, "experiment_id": "exp", "template": "highM",
                "engine": "java", "scenario": {
                    "id": "train-x", "split": "train", "mainline_pct": 100,
                    "ramp_pct": 100,
                }, "speeds": [108],
            })


class TestNetworkProfile(TestCase):
    """自选路网口径 profile：指纹绑定、拓扑角色与训练观测参数（T-1299）。"""

    PROFILE = "benchmarks/vsl/networks/multi_entry_exit.json"

    def _profile(self) -> dict:
        return pc.load_network_profile(pc.repo_root() / self.PROFILE)

    def _variant(self, **changes: object) -> Path:
        data = json.loads((pc.repo_root() / self.PROFILE).read_text(encoding="utf-8"))
        trainer = dict(data["trainer"])
        for key, value in changes.items():
            if key == "timing":
                data["timing"] = value
            elif key == "topology":
                data["topology"] = value
            else:
                trainer[key] = value
        data["trainer"] = trainer
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        path = Path(tmp.name) / "profile.json"
        path.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
        return path

    def test_profile_binds_fingerprint_and_exposes_trainer_args(self) -> None:
        profile = self._profile()
        self.assertEqual(profile["network_id"], "multi_entry_exit")
        self.assertEqual(profile["canonical_path"], "networks/multi_entry_exit_highway.xml")
        self.assertEqual(profile["edges"], [1, 2])
        self.assertEqual(profile["timing"]["throughput_edge"], 4)
        args = pc.trainer_cli_args(profile)
        self.assertEqual(args[args.index("--edges"):args.index("--edges") + 3], ["--edges", "1", "2"])
        self.assertIn("--ramp_extension_lane", args)

    def test_profile_rejects_unknown_road_and_lane(self) -> None:
        with self.assertRaisesRegex(ValueError, "unknown roads"):
            pc.load_network_profile(self._variant(edges=[99]))
        with self.assertRaisesRegex(ValueError, "ramp_extension_lane"):
            pc.load_network_profile(self._variant(ramp_extension_lane=9))
        with self.assertRaisesRegex(ValueError, "mainline_lanes"):
            pc.load_network_profile(self._variant(mainline_lanes=[1, 2, 3, 4]))

    def test_profile_rejects_wrong_fingerprint(self) -> None:
        data = json.loads((pc.repo_root() / self.PROFILE).read_text(encoding="utf-8"))
        data["sha256_file"] = "0" * 64
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        path = Path(tmp.name) / "profile.json"
        path.write_text(json.dumps(data), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "sha256_file"):
            pc.load_network_profile(path)

    def test_plan_with_network_uses_profile_timing(self) -> None:
        plan = pc.normalize_plan({
            "schema_version": 1, "experiment_id": "net-profile", "template": "highM",
            "engine": "rust", "demands": [100], "seeds": ["default"], "demand_seed": "7",
            "speeds": [108], "network": self.PROFILE,
        })
        self.assertEqual(plan["network"], self.PROFILE)
        self.assertEqual(plan["timing"]["throughput_edge"], 4)
        self.assertTrue(plan["net_path"].endswith("multi_entry_exit_highway.xml"))
        tasks = pc.plan_tasks(plan, dir_style="sweep")
        self.assertEqual([t["network"] for t in tasks], [self.PROFILE])
        # 归一化结果再归一化必须幂等，否则 sweep 的第二次 load_plan 会炸。
        self.assertEqual(pc.normalize_plan(plan), plan)

    def test_plan_rejects_conflicting_net_path(self) -> None:
        with self.assertRaisesRegex(ValueError, "must not both be set"):
            pc.normalize_plan({
                "schema_version": 1, "experiment_id": "net-conflict", "template": "highM",
                "engine": "rust", "demands": [100], "seeds": ["default"], "demand_seed": "7",
                "speeds": [108], "network": self.PROFILE,
                "net_path": str(pc.repo_root() / "networks" / "highM.xml"),
            })

    def test_every_shipped_profile_loads(self) -> None:
        """networks/ 下每个 profile 都必须能装载；坏 profile 不允许入库。"""
        profiles = sorted((pc.repo_root() / "benchmarks/vsl/networks").glob("*.json"))
        self.assertTrue(profiles)
        for path in profiles:
            with self.subTest(profile=path.name):
                self.assertTrue(pc.load_network_profile(path)["network_id"])

    def test_highm_plan_keeps_frozen_timing_without_network(self) -> None:
        plan = pc.normalize_plan({
            "schema_version": 1, "experiment_id": "highm-default", "template": "highM",
            "engine": "rust", "demands": [100], "seeds": ["default"], "demand_seed": "7",
            "speeds": [108],
        })
        self.assertNotIn("network", plan)
        self.assertNotIn("net_path", plan)
        self.assertEqual(plan["timing"], pc.default_timing())
