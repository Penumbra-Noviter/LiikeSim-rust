"""SUMO net.xml 窄转换器的结构契约（T-1309）。"""
from __future__ import annotations

import base64
import sys
import xml.etree.ElementTree as ET
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import sumo_net_import as si

__all__ = []

FIXTURE = ROOT / "tools/golden/sumo/mini_network.net.xml"


def _stats(data: bytes) -> dict[str, int]:
    if not data.lstrip().startswith(b"<"):
        data = base64.b64decode(data.strip())
    root = ET.fromstring(data)
    return {
        "routes": len(root.findall(".//route")),
        "lanes": len(root.findall(".//lane")),
        "nodes": len(root.findall(".//node")),
        "connectors": len(root.findall(".//connector")),
        "car_inputs": len(root.findall(".//carInput")),
    }


class TestSumoImport(TestCase):
    def test_fixture_converts_to_expected_shape(self) -> None:
        data = si.convert(FIXTURE)
        self.assertEqual(
            _stats(data),
            {"routes": 2, "lanes": 3, "nodes": 3, "connectors": 2, "car_inputs": 1},
        )

    def test_internal_edges_are_skipped(self) -> None:
        xml = """<net>
          <edge id="a" from="n0" to="n1" numLanes="1" speed="30" length="50" shape="0,0 50,0">
            <lane id="a_0" index="0" speed="30" length="50" shape="0,0 50,0"/>
          </edge>
          <edge id=":n1_0" from="n1" to="n2" numLanes="1" speed="30" length="10" shape="50,0 60,0">
            <lane id=":n1_0_0" index="0" speed="30" length="10" shape="50,0 60,0"/>
          </edge>
          <edge id="b" from="n2" to="n3" numLanes="1" speed="30" length="50" shape="60,0 110,0">
            <lane id="b_0" index="0" speed="30" length="50" shape="60,0 110,0"/>
          </edge>
          <junction id="n0" x="0" y="0"/><junction id="n1" x="50" y="0"/>
          <junction id="n2" x="60" y="0"/><junction id="n3" x="110" y="0"/>
          <connection from="a" to="b" fromLane="0" toLane="0" dir="s"/>
        </net>"""
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "net.net.xml"
            path.write_text(xml, encoding="utf-8")
            stats = _stats(si.convert(path))
        self.assertEqual(stats["routes"], 2, "路口内部车道不应成为路段")
        self.assertEqual(stats["connectors"], 1)
        self.assertEqual(stats["car_inputs"], 1, "只有 a 是入口")

    def test_missing_shape_is_rejected(self) -> None:
        xml = """<net>
          <edge id="a" from="n0" to="n1" numLanes="1" speed="30" length="50">
            <lane id="a_0" index="0" speed="30" length="50"/>
          </edge>
          <junction id="n0" x="0" y="0"/><junction id="n1" x="50" y="0"/>
        </net>"""
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "net.net.xml"
            path.write_text(xml, encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "shape"):
                si.convert(path)

    def test_wrapped_output_round_trips(self) -> None:
        data = si.convert(FIXTURE, wrap=True)
        self.assertFalse(data.lstrip().startswith(b"<"), "base64 包装不应以 < 开头")
        decoded = base64.b64decode(data.strip()).decode("utf-8")
        self.assertIn("<route", decoded)
        self.assertEqual(_stats(data)["routes"], 2)

    def test_demand_is_rewritten_per_entry(self) -> None:
        data = si.convert(FIXTURE, volume=123, start=10.0, end=601.0)
        text = data.decode("utf-8")
        self.assertIn('volume="123"', text)
        self.assertIn('startTime="10.00"', text)
        self.assertIn('endTime="601.00"', text)
