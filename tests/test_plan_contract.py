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
