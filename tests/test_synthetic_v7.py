"""v7 signal-corridor profile, cycle classification and decision tests."""
from __future__ import annotations

from pathlib import Path
from unittest import TestCase

from benchmarks.model_validation.synthetic.v7 import check as v7_check
from tools import signal_corridor_validation_v7 as v7

_REPO = Path(__file__).resolve().parents[1]
_LABELS = ["r1", "r2", "r3", "r4", "r5"]


def _observations(profile: dict, arm: str, lo: int = 10, hi: int = 3600, step: int = 10) -> list[dict]:
    nodes = sorted(int(n) for n in profile["network"]["signal_nodes"])
    return [
        {"t": tick * 0.1, "tick": tick, "traffic_light_id": node,
         "current_phase_id": v7._expected_phase(profile, arm, node, tick)}
        for tick in range(lo, hi + 1, step) for node in nodes
    ]


def _ledger(edge: int, first: int, last: int, *, stopped: list[int] | None = None) -> dict:
    stopped = stopped or []
    return {"edge_visits": {str(edge): {
        "first_tick": first, "last_tick": last, "samples": last - first + 1,
        "stopped_samples": len(stopped), "stopped_ticks": list(stopped),
    }}}


class TestSyntheticV7(TestCase):
    def test_profile_and_frozen_hashes(self) -> None:
        profile = v7_check.load_profile("signal_corridor")
        self.assertEqual(profile["status"], "preregistered-not-run")
        self.assertEqual(profile["timing"]["phase_observations"],
                         {"first_tick": 10, "last_tick": 3600, "step_ticks": 10})
        self.assertEqual(profile["runs"]["java_repeats"], _LABELS)
        self.assertEqual(profile["runs"]["protocol_sessions"], 18)
        self.assertEqual(profile["acceptance"]["behavior"]["recovery_cycles"], [5, 6, 7])
        self.assertEqual(profile["acceptance"]["behavior"]["min_java_repeats_with_recovery_demand"], 1)
        self.assertTrue((_REPO / profile["tool"]).is_file())
        self.assertIn("tools/signal_corridor_validation.py", profile["source_sha256_lf"])
        self.assertIn("tools/signal_corridor_validation_v7.py", profile["source_sha256_lf"])

    def test_old_recovery_window_zero_is_served_in_cycle_table(self) -> None:
        profile = v7_check.load_profile("signal_corridor")
        ledger = {"6_213_1": _ledger(6, 2130, 2239), "6_238_1": _ledger(6, 2380, 2651)}
        crossings = {"6_213_1": [[6, 7, 2240]], "6_238_1": [[6, 7, 2652]]}
        cycles = v7.build_corridor_cycles(
            profile, ledger=ledger, crossings=crossings,
            signal_observations=_observations(profile, "baseline"))
        old_window = [c for c in crossings["6_213_1"] + crossings["6_238_1"]
                      if 2251 <= c[2] <= 2400]
        self.assertEqual(old_window, [])
        c5 = cycles["cycles"][5]["links"]["6->7"]
        c6 = cycles["cycles"][6]["links"]["6->7"]
        self.assertEqual(c5["status"], "served")
        self.assertIn("6_213_1", c5["eligible_for_release"])
        self.assertEqual([c["tick"] for c in c5["green_assigned_crossings"]], [2240])
        self.assertEqual(c6["status"], "served")
        self.assertIn("6_238_1", c6["eligible_for_release"])

    def test_cycle_statuses_distinguish_no_demand_late_and_not_released(self) -> None:
        profile = v7_check.load_profile("signal_corridor")
        obs = _observations(profile, "baseline")
        empty = v7.build_corridor_cycles(profile, ledger={}, crossings={}, signal_observations=obs)
        self.assertEqual(empty["cycles"][5]["links"]["6->7"]["status"], "no_demand")
        # Arrived 2 s before the green ends (clearance assumes 5 s) -> late, not "not released".
        late_ledger = {"late": _ledger(6, 2780, 2799)}
        late = v7.build_corridor_cycles(
            profile, ledger=late_ledger, crossings={}, signal_observations=obs)
        self.assertEqual(late["cycles"][6]["links"]["6->7"]["status"], "no_eligible_vehicle")
        # Eligible vehicle present throughout the green but never crossed.
        stuck = v7.build_corridor_cycles(
            profile, ledger={"stuck": _ledger(6, 2610, 2799)}, crossings={}, signal_observations=obs)
        self.assertEqual(stuck["cycles"][6]["links"]["6->7"]["status"], "vehicle_not_released")
        # Crossing outside every green interval plus lag is recorded as red.
        red = v7.build_corridor_cycles(
            profile, ledger={}, crossings={"x": [[6, 7, 1700]]}, signal_observations=obs)
        self.assertEqual(red["cycles"][4]["links"]["6->7"]["red_crossings_outside_lag"][0]["vid"], "x")

    def test_recovery_service_passes_r2_and_fails_stuck_cycle(self) -> None:
        profile = v7_check.load_profile("signal_corridor")
        obs = _observations(profile, "baseline")
        ok_cycles = v7.build_corridor_cycles(
            profile, ledger={"6_213_1": _ledger(6, 2130, 2239), "6_238_1": _ledger(6, 2380, 2651)},
            crossings={"6_213_1": [[6, 7, 2240]], "6_238_1": [[6, 7, 2652]]},
            signal_observations=obs)
        self.assertTrue(v7._recovery_service_ok(profile, {"corridor_cycles": ok_cycles}))
        bad_cycles = v7.build_corridor_cycles(
            profile, ledger={"stuck": _ledger(6, 2610, 2799)}, crossings={}, signal_observations=obs)
        self.assertFalse(v7._recovery_service_ok(profile, {"corridor_cycles": bad_cycles}))

    def test_clock_matches_full_duration_and_detects_recovery_drift(self) -> None:
        profile = v7_check.load_profile("signal_corridor")
        for arm in ("baseline", "control", "offset10"):
            obs = _observations(profile, arm)
            self.assertTrue(v7._clock_matches(profile, {"signal_observations": obs}, arm), arm)
            self.assertTrue(v7._recovery_phase_ok(profile, {"signal_observations": obs}, arm), arm)
        control = _observations(profile, "control")
        late_drift = [dict(x) for x in control]
        for row in late_drift:
            if row["traffic_light_id"] == 2 and row["tick"] >= 2410:
                row["current_phase_id"] = 3 - row["current_phase_id"]
        self.assertFalse(v7._clock_matches(profile, {"signal_observations": late_drift}, "control"))
        self.assertFalse(v7._recovery_phase_ok(profile, {"signal_observations": late_drift}, "control"))

    def test_decide_supported_inconclusive_not_supported_invalid(self) -> None:
        profile = v7_check.load_profile("signal_corridor")
        keys = set(profile["acceptance"]["required_checks"]) | set(profile["acceptance"]["integrity_checks"])
        records = {label: {key: True for key in keys} for label in _LABELS}
        self.assertEqual(v7_check.decide("signal_corridor", records), "supported")
        for row in records.values():
            row["java_recovery_demand_observed"] = False
        self.assertEqual(v7_check.decide("signal_corridor", records), "inconclusive")
        for row in records.values():
            row["java_recovery_demand_observed"] = True
        records["r3"]["java_control_recovery_service"] = False
        self.assertEqual(v7_check.decide("signal_corridor", records), "inconclusive")
        for row in records.values():
            row["java_control_recovery_service"] = False
        self.assertEqual(v7_check.decide("signal_corridor", records), "not_supported")
        for row in records.values():
            row["java_control_recovery_service"] = True
        records["r3"]["observation_coverage"] = False
        self.assertEqual(v7_check.decide("signal_corridor", records), "invalid")
        records["r3"]["observation_coverage"] = True
        records.pop("r5")
        self.assertEqual(v7_check.decide("signal_corridor", records), "invalid")
