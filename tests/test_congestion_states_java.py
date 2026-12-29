from __future__ import annotations

import unittest

from benchmarks.vsl.congestion.states import java_run as jr


def _synthetic(pulse_limit=None):
    rows = []
    for t in sorted(list(range(810, 1201, 30)) + list(range(1710, 1921, 30))
                    + list(range(3180, 3601, 30))):
        if t <= 900:
            speed = 25.0
        elif t <= 1080:
            speed = 16.0
        elif t <= 1200:
            speed = 10.0
        elif t <= 1920:
            speed = 8.0
        elif 3150 < t <= 3270:
            speed = 12.0
        elif t > 3480:
            speed = 18.0
        else:
            speed = 8.0
        rows.append({"t": t, "merge": 10, "merge_sum": speed * 10,
                     "zone": 12, "zone_sum": speed * 12, "lanes": {}})
    rsu = []
    for i in range(1, 3601):
        limit = pulse_limit if pulse_limit and 3150 < i <= 3270 else 108
        rsu.append([float(i), float(limit), float(limit)])
    marks = {str(x): i for i, x in enumerate(jr.EXIT_MARKS)}
    return {"steps": 36000, "rsu": rsu, "windows": rows, "exit_marks": marks}


class JavaStatesTest(unittest.TestCase):
    def test_summary_and_pulse_schedule(self):
        data = _synthetic()
        s = jr._summary(data, None)
        self.assertTrue(s["states"]["free_flow"]["confirmed"])
        self.assertTrue(s["states"]["formation"]["confirmed"])
        self.assertTrue(s["states"]["sustained"]["confirmed"])
        self.assertTrue(s["states"]["dissipation"]["confirmed"])
        self.assertTrue(s["states"]["dissipation"]["freeflow_returned"])
        self.assertEqual(s["observations"]["dissipation"]["exits_combined"], 2)
        pulse = {"state": "dissipation", "start_s": 3150, "limit": 60}
        jr._summary(_synthetic(60), pulse)
        bad = _synthetic(60)
        bad["rsu"][3150][1] = 108
        with self.assertRaises(ValueError):
            jr._summary(bad, pulse)

    def test_expected_limit_and_jobs(self):
        pulse = {"start_s": 1050, "limit": 60}
        self.assertEqual(jr._expected_limit(1050, pulse), 108)
        self.assertEqual(jr._expected_limit(1051, pulse), 60)
        self.assertEqual(jr._expected_limit(1170, pulse), 60)
        self.assertEqual(jr._expected_limit(1171, pulse), 108)
        jobs = jr._jobs([{"state": "dissipation", "limit": 60}])
        self.assertEqual(len(jobs), 10)
        base = [jobs[f"java-base-{i}"] for i in range(1, 6)]
        self.assertEqual([x["port"] for x in base], list(range(7571, 7576)))
        self.assertTrue(all(x["pulse"] is None for x in base))
        self.assertIn("java-dissipation-60-5", jobs)


if __name__ == "__main__":
    unittest.main()
