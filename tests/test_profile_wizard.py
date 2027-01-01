"""profile 生成向导的校验与黄金回放（T-1308）。"""
from __future__ import annotations

import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(ROOT / "benchmarks" / "vsl"))
import plan_contract as pc
import profile_wizard as pw

__all__ = []

_MULTI_IO_ARGS = [
    "--net", "networks/multi_entry_exit_highway.xml",
    "--id", "multi_entry_exit",
    "--edges", "1", "2",
    "--mainline-lanes", "1", "2",
    "--target", "3",
    "--ramp-edge", "5",
    "--ramp-extension-edge", "2",
    "--ramp-extension-lane", "3",
    "--downstream-edge", "4",
    "--throughput-edge", "4",
    "--rsu-id", "RSU_1",
    "--topology", "1:mainline:2", "5:ramp:1", "2:mainline:3:accel=3",
    "3:merge:3", "4:downstream:2", "6:downstream:1",
]


class TestProfileWizard(TestCase):
    def test_generated_profile_matches_the_shipped_one_semantically(self) -> None:
        """既有 profile 当黄金样本：生成的字段与值与入库文件一致（排版可不同）。"""
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "multi_entry_exit.json"
            self.assertEqual(pw.main([*_MULTI_IO_ARGS, "--out", str(out)]), 0)
            generated = json.loads(out.read_text(encoding="utf-8"))
            shipped = json.loads(
                (ROOT / "benchmarks/vsl/networks/multi_entry_exit.json").read_text(encoding="utf-8")
            )
            self.assertEqual(generated, shipped)
            payload = pc.load_network_profile(out)
            self.assertEqual(payload["network_id"], "multi_entry_exit")

    def test_refresh_keeps_fingerprint_when_the_network_is_unchanged(self) -> None:
        source = ROOT / "benchmarks/vsl/networks/consecutive_merge_diverge.json"
        before = json.loads(source.read_text(encoding="utf-8"))
        refreshed = pw.refresh_profile(source)
        self.assertEqual(refreshed["bytes"], before["bytes"])
        self.assertEqual(refreshed["sha256_file"], before["sha256_file"])

    def test_check_accepts_shipped_profiles(self) -> None:
        for name in ("multi_entry_exit.json", "consecutive_merge_diverge.json"):
            self.assertEqual(pw.main(["--check", str(ROOT / "benchmarks/vsl/networks" / name)]), 0)

    def test_extension_lane_outside_mainline_lanes_is_rejected(self) -> None:
        """加速车道落在主线车道集合里会被装载期拒绝；生成向导必须同口径。"""
        bad = list(_MULTI_IO_ARGS)
        bad[bad.index("--ramp-extension-lane") + 1] = "1"  # 1 属于 mainline_lanes
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "bad.json"
            with self.assertRaises(ValueError):
                pw.main([*bad, "--out", str(out)])
            self.assertFalse(out.exists(), "校验失败不得写盘")

    def test_topology_must_cover_all_four_roles(self) -> None:
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "bad.json"
            with self.assertRaisesRegex(ValueError, "四类角色"):
                pw.main(["--net", "networks/multi_entry_exit_highway.xml", "--id", "x",
                         "--edges", "1", "--mainline-lanes", "1", "--target", "3",
                         "--ramp-edge", "5", "--ramp-extension-edge", "2",
                         "--ramp-extension-lane", "2", "--downstream-edge", "4",
                         "--topology", "1:mainline:2", "--out", str(out)])
