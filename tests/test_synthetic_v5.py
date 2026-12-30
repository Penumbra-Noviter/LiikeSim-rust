"""signalized_intersection v5 preregistration and recovery-window tests."""
from __future__ import annotations

from pathlib import Path
from unittest import TestCase

from benchmarks.model_validation.synthetic.v4 import check as v4_check
from benchmarks.model_validation.synthetic.v5 import check as v5_check
from tools import signal_intersection_validation as base

_REPO = Path(__file__).resolve().parents[1]


class TestSyntheticV5(TestCase):
    def test_v5_profile_only_realigns_recovery_window(self) -> None:
        profile = v5_check.load_profile("signalized_intersection")
        v4 = v4_check.load_profile("signalized_intersection")
        self.assertNotEqual(v5_check.PROFILES["signalized_intersection"], v4_check.PROFILES["signalized_intersection"])
        for key in ("network", "arms", "runs", "sampling", "acceptance"):
            self.assertEqual(profile[key], v4[key], key)
        self.assertEqual(
            profile["timing"]["windows_ticks"]["recovery_ew_green"], [2051, 2200]
        )
        for name, bounds in v4["timing"]["windows_ticks"].items():
            if name != "recovery_ew_green":
                self.assertEqual(profile["timing"]["windows_ticks"][name], bounds, name)
        for key in set(v4["timing"]) - {"windows_ticks"}:
            self.assertEqual(profile["timing"][key], v4["timing"][key], key)
        tick_s = profile["timing"]["tick_s"]
        for tick in (2051, 2200):
            self.assertEqual(base._expected_phase(tick * tick_s), 1, tick)

    def test_v5_fingerprints_cover_reused_evaluator_chain(self) -> None:
        profile = v5_check.load_profile("signalized_intersection")
        required = {
            "tools/signal_intersection_v5_validation.py",
            "tools/signal_intersection_v4_validation.py",
            "tools/signal_intersection_v3_validation.py",
            "tools/signal_intersection_v2_validation.py",
            "tools/signal_intersection_validation.py",
            "tools/multi_io_validation.py",
            "tools/orig_socket_traj.py",
            "tools/_spawn.py",
            "benchmarks/experiments/protocol.py",
            "benchmarks/experiments/server.py",
            "benchmarks/experiments/hidden_desktop.py",
        }
        self.assertTrue(required <= set(profile["source_sha256_lf"]))
        self.assertEqual(profile["tool"], "tools/signal_intersection_v5_validation.py")

    def test_v5_decision_requires_all_five_java_repeats(self) -> None:
        profile = v5_check.load_profile("signalized_intersection")
        required = set(profile["acceptance"]["required_checks"]) | set(profile["acceptance"]["integrity_checks"])
        records = {label: {key: True for key in required} for label in profile["runs"]["java_repeats"]}
        self.assertEqual(v5_check.decide("signalized_intersection", records), "supported")
        records["r5"]["java_recovery_ew_green"] = False
        self.assertEqual(v5_check.decide("signalized_intersection", records), "inconclusive")
        records["r5"]["observation_coverage"] = False
        self.assertEqual(v5_check.decide("signalized_intersection", records), "invalid")
        records.pop("r5")
        self.assertEqual(v5_check.decide("signalized_intersection", records), "invalid")

    def test_v5_profile_requires_aligned_window_in_acceptance_contract(self) -> None:
        profile = v5_check.load_profile("signalized_intersection")
        recovery = profile["acceptance"]["behavior"]["recovery_ew_green"]
        self.assertEqual(recovery["positive_control"], "1:1->2:1")
        self.assertEqual(recovery["positive_exit_lane"], "2:1")
        self.assertIn("rust_recovery_ew_green", profile["acceptance"]["required_checks"])
        self.assertIn("java_recovery_ew_green", profile["acceptance"]["required_checks"])
        self.assertTrue((_REPO / profile["network"]["canonical_path"]).is_file())
