"""v6 multi-entry highway profile, group evaluator and decision tests."""
from __future__ import annotations

from pathlib import Path
from unittest import TestCase

from benchmarks.model_validation.synthetic.matrix import run as matrix
from benchmarks.model_validation.synthetic.v6 import check as v6_check
from tools import multi_io_validation_v6 as v6

_REPO = Path(__file__).resolve().parents[1]
_LABELS = ["r1", "r2", "r3", "r4", "r5"]


def _raw(*, pre: float = 20.0, zone: float = 15.0, over: float = 0.4,
         lanes: dict | None = None, ods: dict | None = None) -> dict:
    lane_map = lanes or {"1:1": {"samples": 100, "sample_share": 1.0, "mean_speed": zone}}
    od_map = ods or {"1->4": {"samples": 100, "sample_share": 1.0, "mean_speed": zone}}

    def window(mean: float, ratio: float, lane=lanes, od=ods) -> dict:
        return {
            "total_samples": 100, "mean_speed": mean, "over_limit_ratio": ratio,
            "by_lane": lane or lane_map, "by_od": od or od_map,
            "by_edge": {"1": {"samples": 100, "sample_share": 1.0, "mean_speed": mean}},
            "by_origin": {"1": {"samples": 100, "sample_share": 1.0, "mean_speed": mean}},
        }

    return {
        "valid": True, "conservation_ok": True, "entered": 4, "exited": 4, "present_end": 0,
        "origins": {"1": 2, "5": 2}, "exits": {"4": 2, "6": 2},
        "od": {"1->4": 1, "1->6": 1, "5->4": 1, "5->6": 1}, "invalid_last_edges": {},
        "window_group_stats": {
            "pre": window(pre, min(1.0, over + 0.1)),
            "zone": window(zone, over, lane=lanes, od=ods),
        },
    }


class TestSyntheticV6(TestCase):
    def test_group_repeat_checks_include_shared_rust_and_static_checks(self) -> None:
        merged = matrix._assemble_group_repeat_checks(
            {"static": True, "rust_control_zone_speed_drops": True, "java_group_direction": False},
            {"r1": {"java_group_direction": True}},
            ["r1", "r2"],
        )
        self.assertEqual(merged["r1"], {
            "static": True, "rust_control_zone_speed_drops": True, "java_group_direction": True,
        })
        self.assertEqual(merged["r2"], {
            "static": True, "rust_control_zone_speed_drops": True, "java_group_direction": False,
        })

    def test_profile_and_frozen_hashes(self) -> None:
        profile = v6_check.load_profile("multi_entry_exit_highway")
        self.assertEqual(profile["status"], "preregistered-not-run")
        self.assertEqual(profile["timing"]["windows_ticks"], {"pre": [300, 599], "zone": [900, 1200]})
        self.assertEqual(profile["runs"]["java_repeats"], _LABELS)
        self.assertEqual(profile["runs"]["protocol_sessions"], 12)
        self.assertEqual(profile["acceptance"]["behavior"]["reference_limit_kmh"], 40.0)
        self.assertTrue((_REPO / profile["tool"]).is_file())
        self.assertIn("tools/multi_io_validation.py", profile["source_sha256_lf"])
        self.assertIn("tools/multi_io_validation_v6.py", profile["source_sha256_lf"])

    def test_group_evaluation_requires_all_checks_and_composition_stability(self) -> None:
        profile = v6_check.load_profile("multi_entry_exit_highway")
        rust = {"baseline": _raw(pre=22, zone=20, over=0.8), "control": _raw(pre=20, zone=15, over=0.4)}
        java = {label: {"baseline": _raw(pre=22, zone=20, over=0.8),
                        "control": _raw(pre=20, zone=15, over=0.4)} for label in _LABELS}
        result = v6.evaluate_matrix(profile, {"ok": True}, {"ok": True}, rust, java)
        self.assertTrue(all(result["checks"].values()), result["checks"])
        for label in _LABELS:
            self.assertTrue(all(result["repeat_checks"][label].values()), label)

        # Same raw zone mean, but control samples concentrate on the faster lane ⇒ composition fails.
        base_lanes = {"1:1": {"samples": 90, "sample_share": 0.9, "mean_speed": 20},
                      "1:2": {"samples": 10, "sample_share": 0.1, "mean_speed": 20}}
        ctrl_lanes = {"1:1": {"samples": 10, "sample_share": 0.1, "mean_speed": 25},
                      "1:2": {"samples": 90, "sample_share": 0.9, "mean_speed": 13.8889}}
        base_ods = {"1->4": {"samples": 50, "sample_share": 0.5, "mean_speed": 20},
                    "1->6": {"samples": 50, "sample_share": 0.5, "mean_speed": 20}}
        ctrl_ods = {"1->4": {"samples": 50, "sample_share": 0.5, "mean_speed": 15},
                    "1->6": {"samples": 50, "sample_share": 0.5, "mean_speed": 15}}
        java_comp = {
            label: {
                "baseline": _raw(pre=22, zone=20, over=0.8, lanes=base_lanes, ods=base_ods),
                "control": _raw(pre=20, zone=15, over=0.4, lanes=ctrl_lanes, ods=ctrl_ods),
            } for label in _LABELS
        }
        comp = v6.evaluate_matrix(profile, {"ok": True}, {"ok": True}, rust, java_comp)
        self.assertFalse(comp["checks"]["java_composition_robust"])
        self.assertFalse(comp["checks"]["java_group_direction"] is False)

        # Baseline over-limit ratio is computed with the same reference threshold.
        weak_over = {
            label: {
                "baseline": _raw(pre=22, zone=20, over=0.45),
                "control": _raw(pre=20, zone=15, over=0.4),
            } for label in _LABELS
        }
        over_result = v6.evaluate_matrix(profile, {"ok": True}, {"ok": True}, rust, weak_over)
        self.assertFalse(over_result["checks"]["java_over_limit_response"])

    def test_decide_invalid_not_supported_and_inconclusive(self) -> None:
        profile = v6_check.load_profile("multi_entry_exit_highway")
        keys = set(profile["acceptance"]["required_checks"]) | set(profile["acceptance"]["integrity_checks"])
        records = {label: {key: True for key in keys} for label in _LABELS}
        self.assertEqual(v6_check.decide("multi_entry_exit_highway", records), "supported")
        records["r3"]["java_group_direction"] = False
        self.assertEqual(v6_check.decide("multi_entry_exit_highway", records), "inconclusive")
        records["r3"]["java_group_direction"] = True
        records["r3"]["java_control_response"] = False
        self.assertEqual(v6_check.decide("multi_entry_exit_highway", records), "not_supported")
        records["r3"]["java_control_response"] = True
        records["r3"]["observation_coverage"] = False
        self.assertEqual(v6_check.decide("multi_entry_exit_highway", records), "invalid")
        records["r3"]["observation_coverage"] = True
        records.pop("r5")
        self.assertEqual(v6_check.decide("multi_entry_exit_highway", records), "invalid")
