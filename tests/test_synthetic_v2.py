"""signalized_intersection v2 preregistration and matrix-catalog tests."""
from __future__ import annotations

from unittest import TestCase

from benchmarks.model_validation.synthetic.v1 import check as v1_check
from benchmarks.model_validation.synthetic.v2 import check as v2_check


class TestSyntheticV2(TestCase):
    def test_v2_profile_is_independent_and_frozen(self) -> None:
        profile = v2_check.load_profile("signalized_intersection")
        self.assertNotEqual(v2_check.PROFILES["signalized_intersection"], v1_check.PROFILES["signalized_intersection"])
        self.assertEqual(profile["timing"]["duration_s"], 420)
        self.assertEqual(profile["runs"]["java_repeats"], ["r1", "r2", "r3", "r4", "r5"])
        self.assertEqual(profile["arms"]["control"]["events"][0]["tick"], 1000)
        self.assertEqual(profile["arms"]["control"]["events"][1]["tick"], 2000)

    def test_v2_decision_requires_all_five_java_repeats(self) -> None:
        profile = v2_check.load_profile("signalized_intersection")
        required = set(profile["acceptance"]["required_checks"]) | set(profile["acceptance"]["integrity_checks"]) | {"static"}
        records = {label: {key: True for key in required} for label in profile["runs"]["java_repeats"]}
        self.assertEqual(v2_check.decide("signalized_intersection", records), "supported")
        records.pop("r5")
        self.assertEqual(v2_check.decide("signalized_intersection", records), "invalid")
