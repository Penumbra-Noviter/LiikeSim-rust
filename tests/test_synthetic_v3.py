"""signalized_intersection v3 preregistration and matrix-catalog tests."""
from __future__ import annotations

from unittest import TestCase

from benchmarks.model_validation.synthetic.v2 import check as v2_check
from benchmarks.model_validation.synthetic.v3 import check as v3_check


class TestSyntheticV3(TestCase):
    def test_v3_profile_is_independent_and_changes_only_demand(self) -> None:
        profile = v3_check.load_profile("signalized_intersection")
        v2 = v2_check.load_profile("signalized_intersection")
        self.assertNotEqual(v3_check.PROFILES["signalized_intersection"], v2_check.PROFILES["signalized_intersection"])
        self.assertEqual(profile["timing"], v2["timing"])
        self.assertEqual(profile["arms"], v2["arms"])
        self.assertEqual(profile["network"]["canonical_path"], "networks/signalized_intersection_high_demand.xml")
        self.assertEqual([row["volume"] for row in profile["network"]["demand_inputs"]], [45, 45])

    def test_v3_decision_requires_all_five_java_repeats(self) -> None:
        profile = v3_check.load_profile("signalized_intersection")
        required = set(profile["acceptance"]["required_checks"]) | set(profile["acceptance"]["integrity_checks"]) | {"static"}
        records = {label: {key: True for key in required} for label in profile["runs"]["java_repeats"]}
        self.assertEqual(v3_check.decide("signalized_intersection", records), "supported")
        records.pop("r5")
        self.assertEqual(v3_check.decide("signalized_intersection", records), "invalid")
