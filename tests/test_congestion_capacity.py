from __future__ import annotations

import unittest

from benchmarks.vsl.congestion.capacity import run


class CapacityTest(unittest.TestCase):
    def test_adjacent_minimax_and_disjoint_seeds(self):
        scan = list(run._plan("scan", run.GRID))
        for row in scan:
            row["worst"] = {100: 20, 110: 12, 120: 9, 130: 12, 140: 15}[row["pct"]]
        self.assertEqual(run._select(scan), [110, 120])
        scan[4]["worst"] = 16
        self.assertEqual(run._select(scan), [120, 130])
        jobs = scan + list(run._plan("confirm", [120, 130]))
        self.assertEqual(len(jobs), 40)
        for key in ("seed", "demand"):
            self.assertEqual(len({j[key] for j in jobs if key in j}), 25)

    def test_confirmation_requires_both_engines_and_levels(self):
        pair = [110, 120]
        rows = [dict(j, passed=j["rep"] > 1) for j in run._plan("confirm", pair)]
        self.assertEqual(run._decide(rows, pair)["restart_at_pct"], 110)
        rows[-1]["passed"] = False
        self.assertIsNone(run._decide(rows, pair)["restart_at_pct"])
        rows[-1]["rep"] = 1
        with self.assertRaises(ValueError):
            run._decide(rows, pair)

    def test_strict_speed_and_outlet_ledger(self):
        data = dict(steps=20400, initial=1, rsu=[[i, 108, 108] for i in range(1,2041)],
                    merge=[[i, 1, 14] for i in range(16801,19201)],
                    traffic=[[i, 1, int(i == 18001), int(i == 18001)] for i in range(18001,20401)])
        for suffix in ("", "_merge"):
            data["before"+suffix] = {"1": [1]}
            data["after"+suffix] = {"1": [1], "1801": [5]}
        self.assertFalse(run._summarize(data)["passed"])
        data["after"]["1801"].append(3)
        with self.assertRaisesRegex(ValueError, "outlet ledger"):
            run._summarize(data)
