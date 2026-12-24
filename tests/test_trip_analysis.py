"""Unified-period accounting, conservation and paired comparison contracts (T-979)."""
from __future__ import annotations

import json
import math
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/vsl"))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import trip_analysis as ta  # noqa: E402
import trip_runner as tr  # noqa: E402


def _trip(vid: str, origin: str, entry: int, exit_tick: int | None, *, edge4: bool = True) -> dict:
    return {"vehicle_id": vid, "origin": origin, "entry_tick": entry,
            "entry_t_s": entry * 0.1, "exit_tick": exit_tick,
            "exit_t_s": exit_tick * 0.1 if exit_tick is not None else None,
            "completed": exit_tick is not None,
            "duration_s": (exit_tick - entry) * 0.1 if exit_tick is not None else None,
            "last_edge": 4 if edge4 and exit_tick is not None else 3,
            "last_lane": 1, "last_speed_ms": 1.0,
            "exited_throughput_edge": bool(edge4 and exit_tick is not None)}


def _windows(*, vehicle=(12.5, 12.5), pending=(6.0, 4.0), exits=(1, 2),
             edge_s=(10.0, 20.0), queue=(1.5, 2.5)) -> list[dict]:
    rows = []
    for index in range(4):
        control = index >= 2
        k = index - 2
        rows.append({
            "start_s": index * 5.0, "end_s": (index + 1) * 5.0,
            "exits": exits[k] if control else 0,
            "edge4_travel_time_sum_s": edge_s[k] if control else 0.0,
            "entered": 1 if control else 0, "remaining": 1 if control else 0,
            "vehicle_seconds": vehicle[k] if control else 0.0,
            "pending_vehicle_seconds": pending[k] if control else 0.0,
            "pending_peak": 5 if control else 0,
            "queue_mean_m": queue[k] if control else None,
            "queue_p95_m": 1.0 if control else None,
            "queue_max_m": 2.0 if control else None,
        })
    return rows


def _run(*, policy_id: str = "fixed-108", scenario: str = "s1", repeat: int = 1,
         trips: list[dict] | None = None, windows: list[dict] | None = None,
         observer: dict | None = None) -> dict:
    trips = trips if trips is not None else [
        _trip("a", "mainline", 1, 151), _trip("b", "ramp", 1, None),
        _trip("c", "mainline", 120, 170), _trip("d", "mainline", 50, 90),
        _trip("e", "ramp", 150, 200),
    ]
    windows = windows if windows is not None else _windows()
    observer = observer if observer is not None else {
        "schema_version": 1, "dt_s": 0.1, "preheat_s": 10.0, "max_s": 20.0,
        "window_s": 5.0, "throughput_edge": 4,
        "vehicle_seconds_control": sum(w["vehicle_seconds"] for w in windows[2:]),
        "pending_vehicle_seconds": sum(w["pending_vehicle_seconds"] for w in windows[2:]),
        "pending_peak": 5, "queue_mean_m": 2.0, "queue_p95_m": 3.0, "queue_max_m": 4.0,
    }
    return {"root": f"{scenario}/{policy_id}/{repeat}", "config": {
                "scenario_id": scenario, "policy_id": policy_id, "repeat": repeat,
                "policy": {"type": "fixed", "speed_kmh": 108.0},
                "preheat_s": 10.0, "max_s": 20.0, "window_s": 5.0, "throughput_edge": 4},
            "observer": observer, "windows": windows, "trips": trips}


class TestTripAnalysis(TestCase):
    def test_unified_period_origin_and_conservation(self) -> None:
        summary = ta.summarize_run(_run())
        self.assertTrue(summary["valid"], summary["errors"])
        self.assertEqual((summary["present_at_start"], summary["new_entries"],
                          summary["exits_in_period"], summary["present_at_end"]), (2, 2, 3, 1))
        self.assertEqual(summary["exits"], 3)
        self.assertAlmostEqual(summary["vehicle_seconds"], 25.0)
        self.assertAlmostEqual(summary["ledger_vehicle_seconds"], 25.0)
        self.assertEqual(summary["completed_in_period_count"], 3)
        self.assertAlmostEqual(summary["completed_in_period_mean_s"], 5.0)
        self.assertAlmostEqual(summary["completed_full_duration_mean_s"], 25.0 / 3)
        self.assertEqual(summary["unfinished_count"], 1)
        self.assertAlmostEqual(summary["unfinished_in_period_mean_s"], 10.0)
        self.assertAlmostEqual(summary["entry_waiting_vehicle_seconds"], 10.0)
        self.assertAlmostEqual(summary["entry_waiting_per_new_entry_s"], 5.0)
        self.assertAlmostEqual(summary["edge4_mean_travel_s"], 10.0)
        self.assertEqual((summary["mainline_exits"], summary["ramp_exits"]), (2, 1))
        self.assertEqual((summary["mainline_new_entries"], summary["ramp_new_entries"]), (1, 1))
        self.assertEqual((summary["mainline_unfinished_count"],
                          summary["ramp_unfinished_count"]), (0, 1))
        self.assertAlmostEqual(summary["ramp_completed_in_period_mean_s"], 5.0)
        self.assertAlmostEqual(summary["mainline_completed_in_period_mean_s"], 5.0)
        self.assertEqual(summary["edge_exit_difference"], 0)
        self.assertAlmostEqual(summary["queue_mean_m"], 2.0)
        self.assertAlmostEqual(summary["queue_mean_window_weighted_m"], 2.0)

    def test_conservation_or_window_mismatch_marks_invalid(self) -> None:
        run = _run()
        run["trips"][2]["entry_tick"] = 250
        summary = ta.summarize_run(run)
        self.assertFalse(summary["valid"])
        self.assertTrue(any("conservation" in error for error in summary["errors"]))
        run = _run()
        run["observer"]["vehicle_seconds_control"] += 1.0
        self.assertFalse(ta.summarize_run(run)["valid"])

    def test_pairs_interval_duplicates_missing_and_zero_exit(self) -> None:
        ref1, target1 = _run(scenario="s1"), _run(policy_id="feedback-14-17", scenario="s1")
        ref2, target2 = _run(scenario="s2"), _run(policy_id="feedback-14-17", scenario="s2")
        target1["observer"]["queue_mean_m"] = 3.0
        target2["observer"]["queue_mean_m"] = 4.0
        result = ta.compare_runs([ref1, target1, ref2, target2],
                                 "feedback-14-17", "fixed-108")
        queue = result["comparisons"]["queue_mean_m"]
        self.assertEqual((result["n_pairs"], queue["n"]), (2, 2))
        self.assertAlmostEqual(queue["mean"], 1.5)
        self.assertLess(queue["low"], queue["mean"])
        self.assertGreater(queue["high"], queue["mean"])
        self.assertEqual(result["duplicates"], [])
        duplicate = ta.compare_runs([ref1, ref1, target1], "feedback-14-17", "fixed-108")
        self.assertEqual(len(duplicate["duplicates"]), 1)
        self.assertEqual(duplicate["n_pairs"], 0)
        self.assertEqual(duplicate["unpaired"][0]["missing"], ["fixed-108"])
        missing = ta.compare_runs([target1], "feedback-14-17", "fixed-108")
        self.assertEqual(missing["n_pairs"], 0)
        self.assertIsNone(missing["comparisons"]["exits"]["mean"])
        self.assertEqual(missing["unpaired"][0]["missing"], ["fixed-108"])

    def test_deterministic_repeats_do_not_increase_independent_samples(self) -> None:
        target_policy = "feedback-14-17"
        ref1, ref2 = _run(scenario="s1", repeat=1), _run(scenario="s1", repeat=2)
        tar1 = _run(policy_id=target_policy, scenario="s1", repeat=1)
        tar2 = _run(policy_id=target_policy, scenario="s1", repeat=2)
        result = ta.compare_runs([ref1, ref2, tar1, tar2], target_policy, "fixed-108")
        self.assertEqual(result["n_pairs"], 1, "same-input repeats collapse to one pair")
        metric = result["comparisons"]["vehicle_seconds"]
        self.assertEqual(metric["n"], 1)
        self.assertIsNone(metric["low"], "n=1 has no interval")
        self.assertIsNone(metric["high"])
        self.assertEqual(len(result["deterministic_duplicates"]), 2)
        self.assertEqual({item["kept_repeat"] for item in result["deterministic_duplicates"]}, {1})
        # Different seeds are genuinely independent runs even with different repeat labels.
        ref2["config"]["ls_seed"] = "2"
        tar2["config"]["ls_seed"] = "2"
        distinct = ta.compare_runs([ref1, ref2, tar1, tar2], target_policy, "fixed-108")
        self.assertEqual(distinct["n_pairs"], 2)
        self.assertEqual(distinct["deterministic_duplicates"], [])
        self.assertEqual(distinct["comparisons"]["vehicle_seconds"]["n"], 2)
        self.assertIsNotNone(distinct["comparisons"]["vehicle_seconds"]["low"])

    def test_mismatched_analysis_periods_are_rejected(self) -> None:
        ref = _run()
        target = _run(policy_id="feedback-14-17")
        target["windows"].append({
            "start_s": 20.0, "end_s": 25.0, "exits": 0, "edge4_travel_time_sum_s": 0.0,
            "entered": 0, "remaining": 0, "vehicle_seconds": 5.0,
            "pending_vehicle_seconds": 0.0, "pending_peak": 0,
            "queue_mean_m": None, "queue_p95_m": None, "queue_max_m": None,
        })
        target["config"]["max_s"] = 25.0
        target["observer"]["max_s"] = 25.0
        target["observer"]["vehicle_seconds_control"] += 5.0
        self.assertTrue(ta.summarize_run(target)["valid"], ta.summarize_run(target)["errors"])
        result = ta.compare_runs([ref, target], "feedback-14-17", "fixed-108")
        self.assertEqual(result["n_pairs"], 0, "period mismatch must not pair")
        self.assertEqual(result["comparisons"]["exits"]["n"], 0)
        self.assertEqual(result["comparisons"]["exits"]["mean"], None)
        self.assertEqual(len(result["period_mismatches"]), 1)
        self.assertEqual(result["period_mismatches"][0]["reason"], "period_mismatch")
        self.assertEqual(result["unpaired"][0]["reason"], "period_mismatch")
        self.assertEqual(result["unpaired"][0]["missing"], [])
        self.assertEqual(result["unpaired"][0]["target_period"]["max_s"], 25.0)
        self.assertEqual(result["unpaired"][0]["reference_period"]["max_s"], 20.0)

    def test_zero_exit_does_not_fabricate_trip_time(self) -> None:
        trips = [_trip("u", "mainline", 1, None)]
        windows = _windows(vehicle=(5.0, 5.0), pending=(0.0, 0.0), exits=(0, 0),
                           edge_s=(0.0, 0.0), queue=(1.0, 1.0))
        observer = _run(trips=trips, windows=windows)["observer"]
        observer.update(vehicle_seconds_control=10.0, pending_vehicle_seconds=0.0,
                        pending_peak=0, queue_mean_m=1.0, queue_p95_m=1.0, queue_max_m=1.0)
        zero = _run(trips=trips, windows=windows, observer=observer)
        self.assertTrue(ta.summarize_run(zero)["valid"])
        self.assertTrue(ta.summarize_run(zero)["zero_exit"])
        self.assertIsNone(ta.summarize_run(zero)["completed_in_period_mean_s"])
        target = _run(policy_id="feedback-14-17", trips=trips, windows=windows,
                      observer=dict(observer))
        result = ta.compare_runs([_run(trips=trips, windows=windows, observer=dict(observer)),
                                  target], "feedback-14-17", "fixed-108")
        metric = result["comparisons"]["completed_in_period_mean_s"]
        self.assertEqual((metric["n"], metric["mean"], metric["low"], metric["high"]),
                         (0, None, None, None))
        self.assertEqual(metric["excluded_pairs"], {"zero_exit_or_missing": 1})
        self.assertEqual(result["comparisons"]["exits"]["n"], 1)

    def test_schedule_from_policy_log_and_gap_rejection(self) -> None:
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "windows.jsonl"
            rows = [{"event": "reset"}, {"event": "window", "window_start": 180.0,
                    "window_end": 210.0, "speed_limit_kmh": 108.0},
                    {"event": "window", "window_start": 210.0,
                     "window_end": 240.0, "speed_limit_kmh": 60.0}]
            path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf8")
            schedule, timing = tr.schedule_from_policy_log(path)
            self.assertEqual([s["limit_kmh"] for s in schedule], [108.0, 108.0, 60.0])
            self.assertEqual(timing["max_s"], 240.0)
            rows[-1]["window_start"] = 215.0
            path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf8")
            with self.assertRaises(ValueError):
                tr.schedule_from_policy_log(path)
