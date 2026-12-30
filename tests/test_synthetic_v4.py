"""signalized_intersection v4 preregistration and matrix-catalog tests."""
from __future__ import annotations

import xml.etree.ElementTree as ET
from pathlib import Path
from unittest import TestCase

from benchmarks.experiments.demand import decode_network_bytes
from benchmarks.model_validation.synthetic.v3 import check as v3_check
from benchmarks.model_validation.synthetic.v4 import check as v4_check


class TestSyntheticV4(TestCase):
    def test_v4_profile_is_independent_and_changes_only_demand_split(self) -> None:
        profile = v4_check.load_profile("signalized_intersection")
        v3 = v3_check.load_profile("signalized_intersection")
        self.assertNotEqual(v4_check.PROFILES["signalized_intersection"], v3_check.PROFILES["signalized_intersection"])
        for key in ("timing", "arms", "runs", "sampling", "acceptance"):
            self.assertEqual(profile[key], v3[key], key)
        self.assertEqual(profile["network"]["canonical_path"], "networks/signalized_intersection_asymmetric.xml")
        root = Path(__file__).resolve().parents[1]
        original = ET.fromstring(decode_network_bytes((root / v3["network"]["canonical_path"]).read_bytes()))
        actual = ET.fromstring(decode_network_bytes((root / profile["network"]["canonical_path"]).read_bytes()))
        inputs = original.findall("./carInputs/carInput")
        self.assertEqual([(row.get("roadNo"), row.get("volume")) for row in inputs], [("1", "45"), ("3", "45")])
        inputs[0].set("volume", "60")
        inputs[1].set("volume", "30")
        self.assertEqual(ET.tostring(actual), ET.tostring(original))

    def test_v4_decision_requires_all_five_java_repeats(self) -> None:
        profile = v4_check.load_profile("signalized_intersection")
        required = set(profile["acceptance"]["required_checks"]) | set(profile["acceptance"]["integrity_checks"])
        records = {label: {key: True for key in required} for label in profile["runs"]["java_repeats"]}
        self.assertEqual(v4_check.decide("signalized_intersection", records), "supported")
        records["r5"]["java_recovery_ew_green"] = False
        self.assertEqual(v4_check.decide("signalized_intersection", records), "inconclusive")
        records["r5"]["observation_coverage"] = False
        self.assertEqual(v4_check.decide("signalized_intersection", records), "invalid")
        records.pop("r5")
        self.assertEqual(v4_check.decide("signalized_intersection", records), "invalid")
