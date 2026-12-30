"""Contracts for the ramp flow-control confirmation-matrix driver."""
from __future__ import annotations

import importlib.util
import math
from pathlib import Path
from unittest import TestCase

_PATH = Path(__file__).resolve().parents[1] / "benchmarks/vsl/ramp_control/run.py"
_SPEC = importlib.util.spec_from_file_location("ramp_control_run", _PATH)
run = importlib.util.module_from_spec(_SPEC)
assert _SPEC.loader is not None
_SPEC.loader.exec_module(run)

__all__ = []


def _summary_stub(gains, losses, responses):
    return {
        "gain_pct": {"mean": sum(gains) / len(gains), "ci95_low": gains[0], "ci95_high": gains[-1]},
        "pairs": [
            {"exit_loss_pct": loss, "response_observed": response}
            for loss, response in zip(losses, responses)
        ],
    }


class TestRampControlMatrix(TestCase):
    def test_shared_plan_boundaries(self) -> None:
        shared = run.plan_for("stagger", "shared_vsl")
        self.assertEqual([(s["start_s"], s["end_s"], s["limit_kmh"])
                          for s in shared["segments"]],
                         [(0.0, 1200.0, 108.0), (1200.0, 1320.0, 60.0),
                          (1320.0, 3600.0, 108.0)])
        self.assertEqual(run._expected_window_limit(shared, 1200), 108.0)
        self.assertEqual(run._expected_window_limit(shared, 1230), 60.0)
        self.assertEqual(run._expected_window_limit(shared, 1320), 60.0)
        self.assertEqual(run._expected_window_limit(shared, 1350), 108.0)
        self.assertTrue(all(s["limit_kmh"] == 108.0
                            for s in run.plan_for("stagger", "fixed108")["segments"]))

    def test_gate_plan_covers_horizon_with_four_cycles(self) -> None:
        for scenario in run.SCENARIO_ORDER:
            start = run.PULSE_START_S[scenario]
            plan = run.plan_for(scenario, "ramp_gate")
            segments = plan["segments"]
            self.assertEqual(len(segments), 2 * run.GATE_CYCLES + 1)
            self.assertEqual(segments[0]["start_s"], 0.0)
            self.assertEqual(segments[0]["end_s"], float(start))
            self.assertTrue(segments[0]["is_open"])
            self.assertEqual(segments[-1]["end_s"], 3600.0)
            self.assertTrue(segments[-1]["is_open"])
            cursor = 0.0
            closed_total = 0.0
            for segment in segments:
                self.assertEqual(set(segment), {"start_s", "end_s", "is_open"})
                self.assertEqual(segment["start_s"], cursor)
                self.assertLess(segment["start_s"], segment["end_s"])
                if not segment["is_open"]:
                    closed_total += segment["end_s"] - segment["start_s"]
                cursor = segment["end_s"]
            self.assertEqual(closed_total, 108.0)
            writes, closed, end_open = run._gate_replay(plan)
            self.assertEqual(sum(writes), len(segments))
            self.assertEqual(sum(closed), run.GATE_CLOSED_S * run.GATE_CYCLES * 10)
            self.assertTrue(all(end_open))
            pulse_indexes = [
                t // run.WINDOW_S - 1
                for t in range(run.WINDOW_S, run.HORIZON_S + 1, run.WINDOW_S)
                if start < t <= start + run.PULSE_LENGTH_S
            ]
            self.assertEqual(len(pulse_indexes), 4)
            self.assertTrue(all(closed[i] == run.GATE_CLOSED_S * 10 for i in pulse_indexes))
            self.assertTrue(all(closed[i] == 0 for i in range(120)
                                if i not in pulse_indexes))
            self.assertEqual(writes[0], 1)
            for index in pulse_indexes:
                self.assertEqual(writes[index], 2)

    def test_targets_and_jobs(self) -> None:
        self.assertEqual(run.VSL_TARGETS, "2:1,2:2,2:3")
        self.assertEqual(run.RAMP_TARGET, "5:1")
        self.assertEqual(len(run._jobs("dev")), 3 * 4 * 3)
        self.assertEqual(len(run._jobs("confirm")), 5 * 4 * 3)
        jobs = run._jobs("dev")
        for job in jobs.values():
            if job["arm"] == "ramp_gate":
                self.assertEqual(job["mechanism"], "gate")
                self.assertEqual(job["targets"], "5:1")
            else:
                self.assertEqual(job["mechanism"], "shared")
                self.assertEqual(job["targets"], "2:1,2:2,2:3")
        self.assertEqual(jobs["dev1-stagger-ramp_gate"]["demand_seed"], "66001")
        self.assertEqual(jobs["dev1-stagger-ramp_gate"]["interaction_seed"], "76001")

    def test_stats_uses_t_interval(self) -> None:
        stats = run._stats([1.0, 2.0, 3.0, 4.0, 5.0])
        half = 2.776 * math.sqrt(2.5) / math.sqrt(5)
        self.assertAlmostEqual(stats["mean"], 3.0)
        self.assertAlmostEqual(stats["ci95_low"], 3.0 - half)
        self.assertAlmostEqual(stats["ci95_high"], 3.0 + half)

    def test_classify_order(self) -> None:
        self.assertEqual(run._classify(_summary_stub([-2.0, -1.0], [0.0, 0.0], [True, False])),
                         "inactive")
        self.assertEqual(run._classify(_summary_stub([-2.0, -1.0], [0.0, 2.1], [True, True])),
                         "exit_guard")
        self.assertEqual(run._classify(_summary_stub([0.5, 1.0], [0.0, 0.0], [True, True])),
                         "no_gain")
        self.assertEqual(run._classify(_summary_stub([1.2, 2.0], [0.0, 0.0], [True, True])),
                         "candidate")
        self.assertEqual(run._classify(_summary_stub([0.9, 2.0], [0.0, 0.0], [True, True])),
                         "inconclusive")

    def test_mechanism_verdict(self) -> None:
        self.assertEqual(run._mechanism_verdict(-10.0, -1.0), "ramp_better")
        self.assertEqual(run._mechanism_verdict(1.0, 10.0), "shared_better")
        self.assertEqual(run._mechanism_verdict(-1.0, 1.0), "inconclusive")
        self.assertEqual(run._mechanism_verdict(-1.0, 0.0), "inconclusive")

    def test_summary_gate_and_ramp_fields(self) -> None:
        rows = []
        ramp_blocked = 0.0
        ramp_entered = 0.0
        for index in range(120):
            t = (index + 1) * 30
            pulse = 1200 < t <= 1320
            ramp_blocked += 4.0 if pulse else 0.0
            ramp_entered += 1.0
            rows.append({
                "t": t,
                "limit": 108.0,
                "zone": 10, "zone_sum": 100_000_000,
                "latched": 0, "cap": 10, "over": 0,
                "target": 8, "target_sum": 80_000_000,
                "target_cap": 8, "target_over": 0,
                "merge": 5, "merge_sum": 50_000_000,
                "flow": 2, "exits": 2, "vehicle_ticks": 100, "waiting": 50,
                "gate_writes": 2 if pulse else 0,
                "gate_closed_ticks": 270 if pulse else 0,
                "gate_open": True,
                "pending": 10, "pending_peak": 12,
                "entered_road": [
                    {"road": 1, "entered": 100.0 + index, "blocked": 0.0},
                    {"road": 5, "entered": ramp_entered, "blocked": ramp_blocked},
                ],
            })
        job = {"pulse_start_s": 1200, "pulse_end_s": 1320}
        summary = run._summary(rows, job)
        self.assertEqual(summary["exits"], 2 * 114)
        self.assertAlmostEqual(summary["cost_s"], 114 * 150 / 10.0)
        self.assertEqual(summary["pulse_windows"], 4)
        self.assertEqual(summary["pulse_gate_closed_ticks"], 4 * 270)
        self.assertEqual(summary["pulse_gate_writes"], 8)
        self.assertEqual(summary["gate_writes_total"], 8)
        self.assertEqual(summary["control_gate_closed_ticks"], 4 * 270)
        self.assertTrue(summary["gate_open_at_end"])
        self.assertEqual(summary["pulse_ramp_entered"], 4.0)
        self.assertEqual(summary["pulse_ramp_blocked"], 16.0)
        self.assertEqual(summary["ramp_waiting_s"], 16.0)
        self.assertEqual(summary["ramp_entered_end"], 120.0)
        self.assertAlmostEqual(summary["zone_speed_kmh"], 3.6 * 10_000_000 / 1e6)
        self.assertAlmostEqual(summary["pulse_zone_speed_kmh"], 3.6 * 10_000_000 / 1e6)
