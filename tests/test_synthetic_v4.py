"""signalized_intersection v4 preregistration and matrix-catalog tests."""
from __future__ import annotations

from unittest import TestCase

from benchmarks.model_validation.synthetic.v3 import check as v3_check
from benchmarks.model_validation.synthetic.v4 import check as v4_check


class TestSyntheticV4(TestCase):
    def test_v4_profile_is_independent_and_changes_only_demand_split(self) -> None:
        profile = v4_check.load_profile("signalized_intersection")
        v3 = v3_check.load_profile("signalized_intersection")
        self.assertNotEqual(v4_check.PROFILES["signalized_intersection"], v3_check.PROFILES["signalized_intersection"])
        self.assertEqual(profile["timing"], v3["timing"])
        self.assertEqual(profile["arms"], v3["arms"])
        self.assertEqual(profile["network"]["canonical_path"], "networks/signalized_intersection_asymmetric.xml")
        self.assertEqual([row["volume"] for row in profile["network"]["demand_inputs"]], [60, 30])

    def test_v4_decision_requires_all_five_java_repeats(self) -> None:
        profile = v4_check.load_profile("signalized_intersection")
        required = set(profile["acceptance"]["required_checks"]) | set(profile["acceptance"]["integrity_checks"]) | {"static"}
        records = {label: {key: True for key in required} for label in profile["runs"]["java_repeats"]}
        self.assertEqual(v4_check.decide("signalized_intersection", records), "supported")
        records.pop("r5")
        self.assertEqual(v4_check.decide("signalized_intersection", records), "invalid")
