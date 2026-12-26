"""Check the frozen VSL design without executing a single scenario."""
from __future__ import annotations

import json
import sys
from collections import Counter
from pathlib import Path
from unittest import TestCase

VSL = Path(__file__).resolve().parents[1] / "benchmarks/vsl"
sys.path.insert(0, str(VSL))
import control_policy as cp
import scenario_library as sl

__all__ = []


class PreregistrationTests(TestCase):
    def test_inputs_are_novel_even_before_combining_seeds(self) -> None:
        """Different names and seeds cannot disguise a recycled demand profile."""
        data = sl.load_catalog(VSL / "scenarios/preregistered.json")
        old = sl.load_catalog()["scenarios"]
        seen = {sl.scenario_signature(s)[0] for s in old}
        used = {seed for s in old for seed in sl.scenario_signature(s)[1:]}
        counts = Counter()
        for scene in data["scenarios"]:
            signature, demand, interaction = sl.scenario_signature(scene)
            self.assertNotIn(signature, seen)
            seen.add(signature)
            for seed in (demand, interaction):
                self.assertNotIn(seed, used)
                used.add(seed)
            main, ramp = scene["mainline_pct"], scene["ramp_pct"]
            if len(set(main)) == len(set(ramp)) == 1:
                group = "steady"
            elif len(set(ramp)) == 1 and main[1] > max(main[0], main[2]):
                group = "burst"
            else:
                self.assertEqual(len(set(main)), 1)
                self.assertGreater(ramp[1], max(ramp[0], ramp[2]))
                group = "ramp"
            counts[scene["split"], group] += 1
        self.assertEqual(counts, {(split, group): n for split, n in
                                  (("validation", 1), ("test", 2))
                                  for group in ("steady", "burst", "ramp")})
        leaked = dict(data["scenarios"][0], id="copy", split="test")
        with self.assertRaisesRegex(ValueError, "duplicate scenario input"):
            sl.validate_catalog(dict(data, scenarios=data["scenarios"] + [leaked]))

    def test_controls_and_thresholds_are_frozen(self) -> None:
        """Lock the registered control arms, time base and engineering margins."""
        plan = json.loads((VSL / "preregistration.json").read_text(encoding="utf8"))
        self.assertEqual(plan["fixed_kmh"], [90, 108])
        self.assertEqual(plan["reference_kmh"], 108)
        self.assertEqual(plan["timing"], {"preheat_s": 180, "max_s": 3600,
                                          "window_s": 30, "throughput_edge": 4})
        self.assertEqual(plan["min_gain_pct"], 1.0)
        self.assertEqual(plan["max_exit_loss_pct"], 2.0)
        feedback = cp.normalize_policy(plan["feedback"])
        self.assertEqual(feedback, {"type": "feedback", "low_ms": 14, "high_ms": 17})
        with self.assertRaises(ValueError):
            cp.normalize_policy(dict(feedback, high_ms=14))
        for speed in plan["fixed_kmh"]:
            cp.normalize_policy({"type": "fixed", "speed_kmh": speed})
        self.assertEqual([cp.decide(feedback, {"mergeMeanSpeedMs": x}, 90)[1]
                          for x in (13, 14, 17, 18)], [80, 90, 90, 100])
