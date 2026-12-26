"""Contracts for cross-network/scenario model validation (T-1007 / TD-286)."""
from __future__ import annotations

import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import model_validation as mv  # noqa: E402

__all__ = []


def _csv(rows: list[tuple]) -> str:
    lines = ["sim_time,vehicle_id,x,y,speed,lane,edge,pos"]
    for t, vid, x, y, speed in rows:
        lines.append(f"{t},{vid},{x},{y},{speed},1,1,{x}")
    return "\n".join(lines) + "\n"


class TestModelValidation(TestCase):
    def test_tracked_networks_decode_and_have_distinct_topology(self) -> None:
        synthetic = mv.network_stats(mv.ROOT / "tools/golden/model_validation/straight_2lane.xml")
        capture = mv.network_stats(mv.ROOT / "tools/golden/m4_datacapture/m4_with_dcp.xml")
        ramp = mv.network_stats(
            mv.ROOT / "tools/golden/model_validation/ramp_merging_into_the_road_network.xml")
        self.assertEqual((synthetic["routes"], synthetic["lanes"], synthetic["car_inputs"]), (1, 2, 1))
        self.assertEqual(
            (ramp["routes"], ramp["lanes"], ramp["nodes"], ramp["signals"],
             ramp["capture_points"], ramp["car_inputs"], ramp["rsu"]),
            (4, 11, 2, 4, 0, 2, 1))
        self.assertGreater(capture["routes"], synthetic["routes"])
        self.assertGreater(capture["lanes"], synthetic["lanes"])
        self.assertGreaterEqual(capture["capture_points"], 1)
        self.assertEqual(synthetic["capture_points"], 0)
        with TemporaryDirectory() as tmp:
            bad = Path(tmp) / "bad.xml"
            bad.write_text("not-base64-not-xml", encoding="utf-8")
            with self.assertRaises(ValueError):
                mv.decode_network(bad)

    def test_trajectory_stats_and_physical_invariants(self) -> None:
        text = _csv([(1.0, "v1", 1.0, 0.0, 10.0), (2.0, "v1", 11.0, 0.0, 10.0),
                     (1.0, "v2", 2.0, 0.0, 8.0)])
        stats = mv.trajectory_stats(text)
        self.assertEqual((stats["rows"], stats["vehicles"]), (3, 2))
        self.assertEqual(stats["max_speed"], 10.0)
        self.assertTrue(stats["monotonic_first"])
        self.assertEqual(stats["first_distance_m"], 10.0)
        ok, _ = mv.check_physical_invariants(stats, 500.0)
        self.assertTrue(ok)
        for bad in (
            {**stats, "max_speed": -1.0},
            {**stats, "max_speed": float("nan")},
            {**stats, "min_x": float("nan")},
            {**stats, "first_duration_s": float("nan")},
            {**stats, "monotonic_first": False},
            {**stats, "max_x": 600.0},
            {**stats, "rows": 0, "vehicles": 0},
        ):
            ok, _ = mv.check_physical_invariants(bad, 500.0)
            self.assertFalse(ok)
        # 空行（traj_diag 每 6000 步写一个分隔空行）忽略；非空畸形行必须 fail loud。
        self.assertEqual(mv.trajectory_stats(text + "\n\n")["rows"], 3)
        with self.assertRaises(ValueError):
            mv.trajectory_stats(text + "bad,row,without,columns\n")

    def test_validate_scenario_reproducibility_and_build_cross_checks(self) -> None:
        calls = []

        def fake_runner(exe, net, end_time, env):
            calls.append((Path(net).name, end_time, env))
            seed = (env or {}).get("LS_DEMAND_SEED", "default")
            speed = 10.0 if seed == "default" else 12.0
            return {"sha256": f"hash-{seed}", "bytes": 100,
                    "stats": {"rows": 2, "vehicles": 1, "max_speed": speed, "min_speed": speed,
                              "min_x": 0.0, "max_x": 10.0, "monotonic_first": True,
                              "first_duration_s": 1.0, "first_distance_m": 10.0}}

        scenario = next(s for s in mv.SCENARIOS if s["id"] == "synthetic_straight")
        result = mv.validate_scenario(scenario, "fake-exe", 10.0, repeats=2, runner=fake_runner)
        self.assertTrue(result["reproducible"])
        self.assertEqual(result["hashes"], ["hash-default", "hash-default"])
        self.assertTrue(result["physical_check"]["ok"])
        self.assertEqual([c[2] for c in calls], [None, None])

        result = mv.build_validation(
            "fake-exe", end_time=10.0, repeats=2,
            scenario_ids=["synthetic_straight", "synthetic_straight_seed7"], runner=fake_runner,
        )
        self.assertTrue(result["ok"])
        self.assertTrue(result["demand_seed_sensitivity"]["different_trajectory"])
        report = mv.render_report(result)
        self.assertIn("模型准确性", report)
        self.assertIn("synthetic_straight", report)

    def test_validate_scenario_detects_nondeterminism_and_optional_missing(self) -> None:
        scenario = next(s for s in mv.SCENARIOS if s["id"] == "synthetic_straight")
        seq = iter(["a", "b"])

        def runner(_exe, _net, _end_time, _env):
            return {"sha256": next(seq), "bytes": 1, "stats": {
                "rows": 1, "vehicles": 1, "max_speed": 1.0, "min_speed": 1.0,
                "min_x": 0.0, "max_x": 1.0, "monotonic_first": True,
                "first_duration_s": 1.0, "first_distance_m": 1.0}}

        result = mv.validate_scenario(scenario, "fake-exe", 10.0, runner=runner)
        self.assertFalse(result["reproducible"])
        missing = {"id": "missing", "path": Path("/definitely/missing.xml"), "optional": True}
        self.assertTrue(mv.validate_scenario(missing, "fake-exe", 1.0, runner=runner)["skipped"])
        report = mv.render_report({"end_time": 1.0, "repeats": 2, "scenarios": [{
            "id": "missing", "skipped": True, "reason": "missing fixture"}]})
        self.assertIn("跳过", report)

    def test_public_helpers_have_docstrings(self) -> None:
        for name in mv.__all__:
            obj = getattr(mv, name)
            if callable(obj):
                self.assertTrue(obj.__doc__, name)
