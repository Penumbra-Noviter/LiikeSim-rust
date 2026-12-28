from __future__ import annotations

import unittest

from benchmarks.vsl.congestion import run


class CongestionTest(unittest.TestCase):
    def test_no_pseudoreplication_or_mixed_signs(self):
        rows = [dict(start=t, limit=v, block=b, confirmed=True,
                     d=-3 if t == 360 else 0, exit_delta=5 if b != "C" else -5)
                for t in run.TIMES for v in run.LIMITS for b in "ABC"]
        self.assertEqual(run._decision(rows), "defer_java")
        group = [r for r in rows if r["start"] == 1800 and r["limit"] == 60]
        group[-1]["exit_delta"] = 5
        self.assertEqual(run._decision(rows), "java_flow [60]")
        for r in group:
            r["d"] = -3
        self.assertEqual(run._decision(rows), "java_speed [60]")
        group[-1]["confirmed"] = False
        self.assertEqual(run._decision(rows), "insufficient")
        with self.assertRaises(ValueError):
            run._decision(rows[:-1] + [rows[0]])

    def test_timing_and_pair_guards(self):
        base = [dict(t=t, limit=108, broadcasts=30, segment=0, merge=1, zone=2,
                     vehicle_ticks=300, cap=1, latched=2, close=0, over=0,
                     remaining=1, entered=1, exits=0, pending=0)
                for t in range(30, 3601, 30)]
        arm = [dict(r, limit=60 if 1800 < r["t"] <= 1920 else 108,
                    segment=int(r["t"] > 1800) + int(r["t"] > 1920)) for r in base]
        run._validate(arm, 1800, 60, base)
        for i, key, bad in [(0, "cap", 0), (60, "broadcasts", 29), (66, "pending", 1),
                            (64, "limit", 60), (85, "exits", 1), (75, "zone", float("nan"))]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                run._validate(arm[:i] + [dict(arm[i], **{key: bad})] + arm[i+1:], 1800, 60, base)
