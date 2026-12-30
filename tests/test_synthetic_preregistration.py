"""合成路网预注册冻结和判定契约。"""
from __future__ import annotations

import json
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

from benchmarks.model_validation.synthetic.v1 import check

__all__ = []

_NAMES = {
    "multi_entry_exit_highway": (3800, 4, 2),
    "consecutive_merge_diverge_highway": (4200, 9, 2),
    "bottleneck_lane_highway": (3000, 1, 2),
    "signalized_intersection": (3000, 2, 2),
    "signal_corridor": (3600, 3, 3),
}


class TestSyntheticRegistration(TestCase):
    def test_every_version_delegates_profile_loading_to_the_shared_contract(self) -> None:
        """七版 check.py 只留数据与判定：加载/校验必须委托 `synthetic/contract.py`。

        守卫目的：任一新版（或回改旧版）把 canonical/源码哈希/路网/拓扑校验内联回来，
        其余版本就会静默漏检同一处——这是该共享模块存在的唯一理由。可失败性：把任一版的
        `load_profile` 改回内联实现 ⇒ 检索命中内联标记 ⇒ 红。
        """
        repo = Path(__file__).resolve().parents[1]
        for version in ("v1", "v2", "v3", "v4", "v5", "v6", "v7"):
            with self.subTest(version=version):
                source = (
                    repo / "benchmarks/model_validation/synthetic" / version / "check.py"
                ).read_text(encoding="utf-8")
                self.assertIn("load_profile_contract(", source)
                for inline in ("network_hashes(", "canonical_sha256(", "source_sha256_lf"):
                    self.assertNotIn(inline, source, f"{version} 又内联了加载/校验：{inline}")

    def test_cli_checks_only_requested_profile(self) -> None:
        with redirect_stdout(StringIO()) as output:
            self.assertEqual(check.main(["--check", "--profile", "signal_corridor"]), 0)
        self.assertEqual(len(output.getvalue().splitlines()), 1)
        self.assertIn("signal_corridor preregistered-not-run", output.getvalue())
        with self.assertRaises(ValueError):
            check.load_profile("highM")

    def test_network_source_and_criterion_drift_are_rejected(self) -> None:
        name = "multi_entry_exit_highway"
        data = check.load_profile(name)
        repo = Path(__file__).resolve().parents[1]
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            for rel in [*data["source_sha256_lf"], data["network"]["canonical_path"]]:
                (root / rel).parent.mkdir(parents=True, exist_ok=True)
                (root / rel).write_bytes((repo / rel).read_bytes())
            path = root / "benchmarks/model_validation/synthetic/v1/profiles" / f"{name}.json"
            path.parent.mkdir(parents=True)
            path.write_text(json.dumps(data, sort_keys=True), encoding="utf-8")
            self.assertEqual(check.load_profile(name, root=root), data)
            with (root / data["network"]["canonical_path"]).open("ab") as stream:
                stream.write(b"\n")
            with self.assertRaisesRegex(ValueError, "路网指纹"):
                check.load_profile(name, root=root)
            with (root / data["tool"]).open("ab") as stream:
                stream.write(b"\n")
            with self.assertRaisesRegex(ValueError, "代码漂移"):
                check.load_profile(name, root=root)
            data["acceptance"]["behavior"]["zone_speed_drop_ms"]["op"] = ">="
            path.write_text(json.dumps(data), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "预注册摘要"):
                check.load_profile(name, root=root)
            path.write_text('{"id":"a","id":"b"}', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "重复键"):
                check.load_profile(name, root=root)

    def test_five_independent_networks(self) -> None:
        self.assertEqual(set(check.PROFILES), set(_NAMES))
        for name, (ticks, pairs, arms) in _NAMES.items():
            with self.subTest(name=name):
                profile = check.load_profile(name)
                self.assertEqual(profile["status"], "preregistered-not-run")
                self.assertEqual(profile["network"]["canonical_path"], f"networks/{name}.xml")
                self.assertEqual(profile["timing"]["total_ticks"], ticks)
                self.assertEqual(len(profile["network"]["od_pairs"]), pairs)
                self.assertEqual(len(profile["arms"]), arms)
                self.assertEqual(profile["runs"]["protocol_sessions"], 4 * arms)

    def test_decision_requires_complete_boolean_checks_for_each_repeat(self) -> None:
        for name in _NAMES:
            profile = check.load_profile(name)
            keys = profile["acceptance"]["required_checks"] + profile["acceptance"]["integrity_checks"]
            records = {label: dict.fromkeys(keys, True) for label in ("r1", "r2", "r3")}
            self.assertEqual(check.decide(name, records), "supported")
            records["r1"]["vehicle_ledger"] = False
            self.assertEqual(check.decide(name, records), "invalid")
            records["r1"]["vehicle_ledger"] = True
            rust_gate = next(key for key in keys if key.endswith(("_characteristic", "_routes")))
            records["r1"][rust_gate] = False
            self.assertEqual(check.decide(name, records), "invalid")
            records["r1"][rust_gate] = True
            java_gate = next(key for key in keys if key.startswith("java_") and not key.endswith("_complete"))
            records["r1"][java_gate] = False
            self.assertEqual(check.decide(name, records), "inconclusive")
            for row in records.values():
                row[java_gate] = False
            self.assertEqual(check.decide(name, records), "not_supported")
            records["r2"]["static"] = False
            self.assertEqual(check.decide(name, records), "invalid")
            records["r2"]["static"] = 1
            self.assertEqual(check.decide(name, records), "invalid")
            del records["r2"]["static"]
            self.assertEqual(check.decide(name, records), "invalid")
            del records["r2"]
            self.assertEqual(check.decide(name, records), "invalid")
