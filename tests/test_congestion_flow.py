from __future__ import annotations

import unittest

from benchmarks.vsl.congestion.flow import run


class FlowTests(unittest.TestCase):
    def test_prefix_and_left_boundary(self):
        a = {"1800": [9]}
        self.assertEqual(run._exits(a, {"1800": [9], "2040": [4, 4]}), 2)
        with self.assertRaises(ValueError):
            run._exits(a, {"1800": [8], "2040": [4]})

    def test_state_and_direction(self):
        base = [dict(ms=[10]*8, exits=n) for n in range(200,205)]
        pulse = [dict(ms=[10]*4+[22]*4, exits=n) for n in range(190,195)]
        self.assertEqual(run._verdict(base, pulse)["decision"], "supported")
        self.assertEqual(run._verdict(base, base)["decision"], "inconclusive")
        base[0]["ms"][7] = 14
        self.assertTrue(run._state(base, 8))
        base[1]["ms"][4] = 14
        self.assertEqual(run._verdict(base, pulse)["decision"], "not_comparable")
        with self.assertRaises(ValueError):
            run._state(base[:4], 8)
