from __future__ import annotations

import hashlib
import unittest

from benchmarks.vsl.congestion.states import run


def _state_rows(speed, pending=None):
    rows = []
    for i in range(120):
        t = (i + 1) * 30
        s = speed(t)
        rows.append({"t": t, "merge": 10, "merge_sum": round(s * 1e6) * 10,
                     "pending": pending(t) if pending else 0})
    return rows


def _full_rows(plan, start=0, limit=108):
    rows = []
    for i in range(120):
        t = (i + 1) * 30
        segment = run._segment_of(t, plan)
        rows.append({
            "t": t, "segment": segment, "limit": plan[segment]["limit_kmh"],
            "broadcasts": 30, "zone": 20, "zone_sum": 200_000_000,
            "latched": 18, "cap": 15, "over": 2, "close": 1,
            "merge": 10, "merge_sum": 100_000_000,
            "lanes": [
                {"edge": 2, "lane": 1, "count": 10, "sum": 100_000_000,
                 "latched": 9, "cap": 7, "over": 1, "close": 0},
                {"edge": 3, "lane": 1, "count": 10, "sum": 100_000_000,
                 "latched": 9, "cap": 8, "over": 1, "close": 1},
            ],
            "flow": 5, "exits": 0, "entered": 0, "remaining": 0, "pending": 0,
            "pending_peak": 0, "pending_mean": 0, "waiting": 0, "vehicle_ticks": 300,
            "queue_max_m": 1.0, "queue_mean_m": 0.5,
        })
    for i, row in enumerate(rows):
        row["exits"] = 1 if i == 61 else 0
        row["entered"] = 1 if i >= 61 else 0
        row["remaining"] = 0
    return rows


class StatesTest(unittest.TestCase):
    def test_derived_network_hash(self):
        net = run.sweep.demand_net((run.ROOT / "networks/highM.xml").read_bytes(), run.DEMAND)
        self.assertEqual(hashlib.sha256(net).hexdigest(), run.NET_HASH)

    def test_state_criteria(self):
        def speed(t):
            if t <= 900:
                return 25.0
            if t <= 1080:
                return 16.0
            if t <= 1200:
                return 10.0
            if t <= 1920:
                return 8.0
            if 3150 < t <= 3270:
                return 12.0
            if t > 3480:
                return 18.0
            return 8.0
        rows = _state_rows(speed, lambda t: 5 if t == 2700 else 0)
        s = run._state_summary(rows)
        self.assertTrue(s["free_flow"]["confirmed"])
        self.assertTrue(s["formation"]["confirmed"])
        self.assertEqual(s["formation"]["first_below14_s"], 1110)
        self.assertTrue(s["sustained"]["confirmed"])
        self.assertTrue(s["dissipation"]["confirmed"])
        self.assertTrue(s["dissipation"]["freeflow_returned"])
        self.assertTrue(s["dissipation"]["backlog_cleared"])
        self.assertEqual(s["dissipation"]["backlog_clear_s"], 2730)
        rows[39]["merge_sum"] = round(14.5 * 1e6) * 10
        self.assertFalse(run._state_summary(rows)["formation"]["confirmed"])
        rows = _state_rows(speed, lambda t: 1 if t == 3600 else 0)
        for index in (105, 106, 107):
            rows[index]["merge_sum"] = round(10.0 * 1e6) * 10
        s = run._state_summary(rows)
        self.assertFalse(s["dissipation"]["confirmed"])
        self.assertFalse(s["dissipation"]["backlog_cleared"])

    def test_validation_guards(self):
        control = run._plan(None, 108)
        rows = _full_rows(control)
        run._validate(rows, control)
        for i, key, bad in [(0, "cap", 21), (60, "broadcasts", 29), (60, "exits", 2),
                            (64, "limit", 60), (75, "zone", float("nan")),
                            (0, "lanes", [])]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                bad_row = dict(rows[i], **{key: bad})
                run._validate(rows[:i] + [bad_row] + rows[i+1:], control)
        pulse = run._plan("formation", 60)
        arm = _full_rows(pulse)
        run._validate(arm, pulse, rows, 1050)
        for index, key, bad in [(36, "limit", 108), (45, "pending", 1), (20, "waiting", 1)]:
            with self.subTest(pulse_key=key), self.assertRaises(ValueError):
                bad_row = dict(arm[index], **{key: bad})
                run._validate(arm[:index] + [bad_row] + arm[index+1:], pulse, rows, 1050)

    def test_decision_thresholds(self):
        controls = {str(i): {"states": {
            "formation": {"confirmed": True}, "dissipation": {"confirmed": i <= 4}}}
            for i in range(1, 6)}
        pairs = []
        for i in range(1, 6):
            for state in ("formation", "dissipation"):
                for limit in (60, 90):
                    pairs.append({"seed": str(i), "state": state, "limit": limit,
                                  "during": {"zone_speed_d_kmh": -3.5 if (limit == 60 and state == "formation") else -1.0},
                                  "combined": {"exits_d": -1}})
        d = run._decision(controls, pairs, 5)
        self.assertTrue(d["states"]["formation"]["stable"])
        self.assertTrue(d["states"]["dissipation"]["stable"])
        self.assertEqual(d["java_followup"], [{"state": "formation", "limit": 60}])
        pairs[0]["during"]["zone_speed_d_kmh"] = -2.0
        self.assertEqual(run._decision(controls, pairs, 5)["java_followup"], [])
        controls["4"]["states"]["formation"]["confirmed"] = False
        controls["5"]["states"]["formation"]["confirmed"] = False
        controls["4"]["states"]["dissipation"]["confirmed"] = False
        d = run._decision(controls, pairs, 5)
        self.assertFalse(d["states"]["formation"]["stable"])
        self.assertFalse(d["states"]["dissipation"]["stable"])


if __name__ == "__main__":
    unittest.main()
