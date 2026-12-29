from __future__ import annotations

import base64
import hashlib
import re
import unittest

from benchmarks.vsl.demand_structure import profiles as pf
from benchmarks.vsl.demand_structure import run


def _rows(plan):
    rows = []
    limits = (pf.schedule_limits(plan) if plan["mode"] == "schedule" else [108.0] * 120)
    for i, limit in enumerate(limits):
        t = (i + 1) * 30
        rows.append({
            "t": t, "limit": limit, "broadcasts": 30,
            "zone": 10, "zone_sum": 100_000_000, "latched": 0, "cap": 0, "over": 0, "close": 0,
            "merge": 5, "merge_sum": 100_000_000,
            "lanes": [{"edge": 3, "lane": 1, "count": 10, "sum": 100_000_000,
                       "latched": 0, "cap": 0, "over": 0, "close": 0}],
            "flow": 1, "exits": 0, "entered": 0, "remaining": 0, "pending": 0,
            "pending_peak": 0, "pending_mean": 0, "waiting": 0, "vehicle_ticks": 300,
            "queue_max_m": 1.0, "queue_mean_m": 0.5,
            "entered_road": [{"road": 1, "entered": 0}, {"road": 5, "entered": 0}],
        })
    return rows


class ProfilesTest(unittest.TestCase):
    def test_profiles_preserve_totals_and_cover_range(self):
        for scenario in pf.SCENARIO_ORDER:
            roads = pf.profile_segments(scenario)
            for road, segments in roads.items():
                self.assertEqual(segments[0][0], 0)
                self.assertEqual(segments[-1][1], pf.END_TIME)
                self.assertEqual(sum(v for _, _, v in segments), pf.BASE_TOTALS[road])
                for (s1, e1, _), (s2, _, _) in zip(segments, segments[1:]):
                    self.assertEqual(e1, s2)

    def test_derived_net_blocks_and_properties(self):
        source = (run.ROOT / "networks/highM.xml").read_bytes()
        hashes = set()
        original_blocks = re.findall(rb"<carInput\b[^>]*>.*?</carInput>",
                                     base64.b64decode(b"".join(source.split())), re.S)
        self.assertEqual(len(original_blocks), 6)
        for scenario in pf.SCENARIO_ORDER:
            raw = pf.build_net(source, scenario)
            hashes.add(hashlib.sha256(raw).hexdigest())
            xml = base64.b64decode(b"".join(raw.split()))
            blocks = re.findall(rb"<carInput\b[^>]*>.*?</carInput>", xml, re.S)
            roads = pf.profile_segments(scenario)
            self.assertEqual(len(blocks), sum(len(v) for v in roads.values()))
            volumes = [int(re.search(rb'volume="(\d+)"', b).group(1)) for b in blocks]
            expected = [v for road in pf.ROADS for _, _, v in roads[road]]
            self.assertEqual(volumes, expected)
            cino = [int(re.search(rb'cino="(\d+)"', b).group(1)) for b in blocks]
            self.assertEqual(len(cino), len(set(cino)))
            self.assertEqual(pf.build_net(source, scenario), raw)
        self.assertEqual(len(hashes), len(pf.SCENARIO_ORDER))
        self.assertNotIn(hashlib.sha256(source).hexdigest(), hashes)

    def test_planned_arrivals(self):
        for scenario in pf.SCENARIO_ORDER:
            plan = pf.planned_arrivals(scenario)
            for road in pf.ROADS:
                info = plan["roads"][str(road)]
                self.assertEqual(info["planned_total"], pf.BASE_TOTALS[road])
                self.assertEqual(len(info["window_planned"]), 120)
                self.assertAlmostEqual(sum(info["window_planned"]),
                                       info["planned_in_horizon"], places=9)
                self.assertAlmostEqual(info["cumulative_planned"][-1],
                                       info["planned_in_horizon"], places=9)
                self.assertEqual(info["cumulative_planned"],
                                 sorted(info["cumulative_planned"]))

    def test_arm_plans_and_limits(self):
        fixed = pf.arm_plan("stagger", "fixed108")
        self.assertEqual(pf.schedule_limits(fixed), [108.0] * 120)
        pulse = pf.arm_plan("stagger", "pulse-1200")
        limits = pf.schedule_limits(pulse)
        self.assertEqual(limits[39], 108.0)
        self.assertEqual(limits[40:44], [60.0] * 4)
        self.assertEqual(limits[44], 108.0)
        self.assertEqual(pf.SCENARIOS["stagger"]["pulse_start_s"],
                         {"pulse-1200": 1200})
        self.assertEqual(pf.SCENARIOS["ramp_pulse"]["pulse_start_s"],
                         {"pulse-early": 1320, "pulse-at": 1500})
        with self.assertRaises(ValueError):
            pf.arm_plan("missing", "fixed108")
        bad = {"mode": "schedule", "segments": [{"start_s": 0, "end_s": 1200, "limit_kmh": 108}]}
        with self.assertRaises(ValueError):
            pf.schedule_limits(bad)


class ValidateTest(unittest.TestCase):
    def test_schedule_validation_guards(self):
        control_plan = pf.arm_plan("stagger", "fixed108")
        control = _rows(control_plan)
        run._validate(control, control_plan)
        for index, key, bad in [(0, "cap", 11), (60, "broadcasts", 29), (60, "limit", 60),
                                (75, "zone", float("nan")), (0, "lanes", [])]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                row = dict(control[index], **{key: bad})
                run._validate(control[:index] + [row] + control[index + 1:], control_plan)
        bad = dict(control[3], remaining=1)
        with self.assertRaises(ValueError):
            run._validate(control[:3] + [bad] + control[4:], control_plan)
        bad = dict(control[3], entered=1, entered_road=[
            {"road": 1, "entered": 1}, {"road": 5, "entered": 0}])
        with self.assertRaises(ValueError):
            run._validate(control[:3] + [bad] + control[4:], control_plan)
        pulse_plan = pf.arm_plan("stagger", "pulse-1200")
        arm = _rows(pulse_plan)
        run._validate(arm, pulse_plan, control)
        for index, key, bad in [(40, "limit", 108), (41, "pending", 1),
                                (39, "waiting", 1), (40, "entered", 1)]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                row = dict(arm[index], **{key: bad})
                run._validate(arm[:index] + [row] + arm[index + 1:], pulse_plan, control)
        for key, value in [("entered_road", [{"road": 1, "entered": 0}]),
                           ("entered_road", [{"road": 1, "entered": 0},
                                             {"road": 5, "entered": 1}])]:
            row = dict(arm[0], **{key: value})
            with self.subTest(key=key), self.assertRaises(ValueError):
                run._validate([row] + arm[1:], pulse_plan, control)

    def test_feedback_replay(self):
        plan = pf.arm_plan("stagger", "feedback")
        rows = _rows(plan)
        for row in rows:
            row["merge_sum"] = 50_000_000  # 10 m/s every window
        expected = run._feedback_limits(plan["ladder_kmh"], plan["initial_kmh"],
                                        plan["preheat_s"], plan["low_ms"],
                                        plan["high_ms"], rows)
        self.assertEqual(expected[:7], [108.0] * 7)
        self.assertEqual(expected[7], 100.0)
        self.assertEqual(expected[8], 90.0)
        self.assertEqual(expected[-1], 60.0)
        for row, limit in zip(rows, expected):
            row["limit"] = limit
        run._validate(rows, plan)
        broken = list(rows)
        bad = dict(broken[7], limit=108.0)
        broken[7] = bad
        with self.assertRaises(ValueError):
            run._validate(broken, plan)
        rows[7]["merge_sum"] = 100_000_000  # 20 m/s steps back up after the drop
        expected = run._feedback_limits(plan["ladder_kmh"], plan["initial_kmh"],
                                        plan["preheat_s"], plan["low_ms"],
                                        plan["high_ms"], rows)
        self.assertEqual(expected[:7], [108.0] * 7)
        self.assertEqual(expected[7], 100.0)
        self.assertEqual(expected[8], 108.0)
        self.assertEqual(expected[9], 100.0)

    def test_feedback_predecision_against_control(self):
        control_plan = pf.arm_plan("stagger", "fixed108")
        feedback_plan = pf.arm_plan("stagger", "feedback")
        control = _rows(control_plan)
        rows = _rows(feedback_plan)
        for row in rows:
            row["merge_sum"] = 50_000_000
        limits = run._feedback_limits(
            feedback_plan["ladder_kmh"], feedback_plan["initial_kmh"],
            feedback_plan["preheat_s"], feedback_plan["low_ms"],
            feedback_plan["high_ms"], rows)
        for row, limit in zip(rows, limits):
            row["limit"] = limit
        for row in control:
            row["merge_sum"] = 50_000_000
        run._validate(rows, feedback_plan, control)
        changed = dict(rows[5], waiting=1)
        rows[5] = changed
        with self.assertRaises(ValueError):
            run._validate(rows, feedback_plan, control)


class AnalysisTest(unittest.TestCase):
    def test_stats_and_classification(self):
        stats = run._stats([1.0, 2.0, 3.0, 4.0, 5.0])
        self.assertAlmostEqual(stats["mean"], 3.0)
        self.assertAlmostEqual(stats["sd"], 2.5 ** 0.5)
        self.assertAlmostEqual(stats["ci95_low"], 3.0 - 2.776 * 2.5 ** 0.5 / 5 ** 0.5)
        self.assertEqual(run._stats([2.0])["ci95_high"], 2.0)
        pairs = [{"gain_pct": 2.0, "exit_loss_pct": 0.5, "active_windows": 4}
                 for _ in range(5)]
        self.assertEqual(run._classify(pairs, "pulse"), "candidate")
        pairs[0]["exit_loss_pct"] = 2.5
        self.assertEqual(run._classify(pairs, "pulse"), "exit_guard")
        pairs[0]["exit_loss_pct"] = 0.5
        for pair in pairs:
            pair["gain_pct"] = 0.5
        self.assertEqual(run._classify(pairs, "pulse"), "no_gain")
        for pair, gain in zip(pairs, [4.0, 4.0, 0.0, 0.0, 0.0]):
            pair["gain_pct"] = gain
        self.assertEqual(run._classify(pairs, "pulse"), "inconclusive")
        for pair in pairs:
            pair["gain_pct"] = 2.0
            pair["active_windows"] = 0
        self.assertEqual(run._classify(pairs, "feedback"), "inactive")

    def test_summary_and_cycle_helpers(self):
        plan = pf.arm_plan("rapid_fall", "fixed108")
        rows = _rows(plan)
        summary = run._summary(rows, "rapid_fall", "fixed108")
        self.assertEqual(summary["control"]["cost_s"], 3420.0)
        self.assertEqual(summary["active_windows"], 0)
        cycles = run._cycle_costs(rows)
        self.assertEqual(cycles, {"cycle1": 1200.0, "cycle2": 1200.0, "cycle3": 1200.0})
        self.assertEqual(run._first_time(rows, 2100, lambda r: r["t"] >= 2160), 2160)
        self.assertIsNone(run._first_time(rows, 2100, lambda r: r["pending"] == 1))


if __name__ == "__main__":
    unittest.main()
