"""OSM 窄转换器的结构契约（T-1311）。

合成样本锁行为（双向展开、way 打断、无掉头、默认值），真实样本锁规模
（``tools/golden/osm/`` 两份来自 OpenStreetMap 的取数，ODbL）。
"""
from __future__ import annotations

import contextlib
import io
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import osm_import as oi

__all__ = []

GOLDEN = ROOT / "tools/golden/osm"

#: 东西向双向 primary（4 车道，60 km/h）加一条从中间节点出发的单向匝道。
SYNTHETIC = """<?xml version="1.0" encoding="UTF-8"?>
<osm version="0.6">
  <node id="n1" lat="40.0000" lon="116.0000"/>
  <node id="n2" lat="40.0000" lon="116.0010"/>
  <node id="n3" lat="40.0000" lon="116.0020"/>
  <node id="n4" lat="40.0000" lon="116.0030"/>
  <node id="n5" lat="39.9990" lon="116.0020"/>
  <node id="p1" lat="39.9995" lon="116.0005"/>
  <node id="p2" lat="39.9995" lon="116.0015"/>
  <way id="w_main">
    <nd ref="n1"/><nd ref="n2"/><nd ref="n3"/><nd ref="n4"/>
    <tag k="highway" v="primary"/>
    <tag k="lanes" v="4"/>
    <tag k="maxspeed" v="60"/>
  </way>
  <way id="w_ramp">
    <nd ref="n3"/><nd ref="n5"/>
    <tag k="highway" v="motorway_link"/>
    <tag k="oneway" v="yes"/>
  </way>
  <way id="w_foot">
    <nd ref="p1"/><nd ref="p2"/>
    <tag k="highway" v="footway"/>
  </way>
</osm>
"""


def _convert(text: str, **kwargs):
    with TemporaryDirectory() as tmp:
        path = Path(tmp) / "probe.osm"
        path.write_text(text, encoding="utf-8")
        with contextlib.redirect_stdout(io.StringIO()):
            return oi.convert(path, **kwargs)


def _convert_golden(name: str, **kwargs):
    with contextlib.redirect_stdout(io.StringIO()):
        return oi.convert(GOLDEN / name, **kwargs)


class TestSyntheticBidirectional(TestCase):
    """一条双向主线加中途接入的单向匝道。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.model = _convert(SYNTHETIC)

    def test_bidirectional_way_expands_to_two_directions(self):
        main = [r for r in self.model.roads if r.name.startswith("w_main")]
        forward = [r for r in main if not r.name.endswith("_rev")]
        backward = [r for r in main if r.name.endswith("_rev")]
        self.assertEqual(len(forward), 2, "中间节点应把正向切成两段")
        self.assertEqual(len(backward), 2, "反向同样被切成两段")

    def test_backward_geometry_is_reversed(self):
        def points(reversed_: bool) -> list[tuple[float, float, float]]:
            segments = [r for r in self.model.roads
                        if r.name.startswith("w_main") and r.name.endswith("_rev") == reversed_]
            return [point for segment in segments for point in segment.geom]

        self.assertEqual(points(False), list(reversed(points(True))),
                         "反向路段拼接后应是正向的点序反转")

    def test_ramp_joins_mainline_at_mid_node(self):
        ramp = next(r for r in self.model.roads if r.name == "w_ramp")
        into_ramp = [c for c in self.model.connectors if c.to_road == ramp.road_no]
        self.assertTrue(into_ramp, "主线应在中间节点处接入匝道")
        by_no = {r.road_no: r for r in self.model.roads}
        self.assertTrue(all(by_no[c.from_road].name.startswith("w_main") for c in into_ramp),
                        "进匝道的连接器应来自主线")

    def test_no_u_turn_between_directions_of_same_way(self):
        for item in self.model.connectors:
            src = next(r for r in self.model.roads if r.road_no == item.from_road)
            dst = next(r for r in self.model.roads if r.road_no == item.to_road)
            same_way = src.name.removesuffix("_rev") == dst.name.removesuffix("_rev")
            opposite = src.name.endswith("_rev") != dst.name.endswith("_rev")
            self.assertFalse(same_way and opposite,
                             f"同一条 way 的正反向不得互连：{src.name} → {dst.name}")

    def test_defaults_fill_missing_lanes_and_maxspeed(self):
        ramp = next(r for r in self.model.roads if r.name == "w_ramp")
        self.assertEqual(ramp.lane_count, 1, "motorway_link 无 lanes 时补 1 条车道")
        self.assertAlmostEqual(ramp.lane_speeds[0], 60 / 3.6, places=4)
        main = next(r for r in self.model.roads if r.name == "w_main")
        self.assertEqual(main.lane_count, 2, "双向 4 车道每向取一半")

    def test_unknown_highway_type_is_dropped(self):
        names = {r.name for r in self.model.roads}
        self.assertNotIn("w_foot", names, "白名单外的 footway 不应进路网")

    def test_car_routes_declare_reachable_destination(self):
        self.assertTrue(self.model.od_routes, "入口应生成 OD 路由")
        numbers = {r.road_no for r in self.model.roads}
        for route in self.model.od_routes:
            self.assertIn(route.des_road, numbers)
            self.assertNotEqual(route.des_road, route.road)


class TestBoundaries(TestCase):
    """边界输入必须显式失败，不静默产出空路网。"""

    def test_missing_node_raises(self):
        broken = SYNTHETIC.replace('<node id="n4" lat="40.0000" lon="116.0030"/>', "")
        with self.assertRaises(ValueError):
            _convert(broken)

    def test_no_allowed_ways_raises(self):
        only_foot = SYNTHETIC.replace('v="primary"', 'v="footway"').replace(
            'v="motorway_link"', 'v="footway"')
        with self.assertRaises(ValueError):
            _convert(only_foot)


class TestGoldenSamples(TestCase):
    """两份真实 OSM 取数的规模契约（改动样本或转换规则都要同步这里）。"""

    def test_highway_interchange_converts(self):
        model = _convert_golden("highway_interchange.osm", max_entries=4, volume=300)
        self.assertEqual(len(model.roads), 12)
        self.assertEqual(len(model.connectors), 20)
        self.assertEqual(len(model.nodes), 14)
        self.assertEqual(len(model.demands), 4)
        self.assertEqual(len(model.od_routes), 4)

    def test_urban_bidirectional_expands(self):
        model = _convert_golden("urban_bidirectional.osm", max_entries=3, volume=200)
        self.assertEqual(len(model.roads), 23)
        self.assertTrue(any(r.name.endswith("_rev") for r in model.roads),
                        "城市样本含双向路段，应展开出反向路段")

    def test_every_road_has_usable_geometry(self):
        for name in ("highway_interchange.osm", "urban_bidirectional.osm"):
            model = _convert_golden(name, max_entries=2)
            for road in model.roads:
                self.assertGreaterEqual(len(road.geom), 2, f"{name} road {road.name}")
                self.assertGreater(road.length, 0.0, f"{name} road {road.name}")
                for x, y, z in road.geom:
                    self.assertTrue(all(abs(v) < 1e6 for v in (x, y)), f"{name} 坐标未投影")
                    self.assertEqual(z, 0.0)

    def test_golden_has_no_u_turns(self):
        for name in ("highway_interchange.osm", "urban_bidirectional.osm"):
            model = _convert_golden(name, max_entries=2)
            by_no = {r.road_no: r for r in model.roads}
            for item in model.connectors:
                src, dst = by_no[item.from_road], by_no[item.to_road]
                self.assertFalse(
                    src.name.removesuffix("_rev") == dst.name.removesuffix("_rev")
                    and src.name.endswith("_rev") != dst.name.endswith("_rev"),
                    f"{name}: {src.name} → {dst.name} 是掉头")


class TestReviewFixes(TestCase):
    """批次 371 独立复核（T-1312）暴露的四条静默失败。"""

    RING = """<?xml version="1.0" encoding="UTF-8"?>
<osm version="0.6">
  <node id="r1" lat="40.0000" lon="116.0000"/>
  <node id="r2" lat="40.0010" lon="116.0000"/>
  <node id="r3" lat="40.0010" lon="116.0010"/>
  <way id="w_ring">
    <nd ref="r1"/><nd ref="r2"/><nd ref="r3"/><nd ref="r1"/>
    <tag k="highway" v="primary"/>
  </way>
</osm>
"""

    def test_ring_without_source_raises(self):
        """每条路段都有入边时没有入口，必须显式失败而不是产出 0 需求的路网。"""
        with self.assertRaises(ValueError):
            _convert(self.RING)

    def test_maxspeed_mph_is_converted(self):
        text = SYNTHETIC.replace('<tag k="maxspeed" v="60"/>',
                                 '<tag k="maxspeed" v="50 mph"/>')
        main = next(r for r in _convert(text).roads if r.name == "w_main")
        self.assertAlmostEqual(main.lane_speeds[0], 50 * 1.609344 / 3.6, places=4)

    def test_maxspeed_unknown_unit_falls_back(self):
        text = SYNTHETIC.replace('<tag k="maxspeed" v="60"/>',
                                 '<tag k="maxspeed" v="50 knots"/>')
        main = next(r for r in _convert(text).roads if r.name == "w_main")
        self.assertAlmostEqual(main.lane_speeds[0], oi.DEFAULT_KMH["primary"] / 3.6, places=4)

    def test_oneway_aliases_stay_one_way(self):
        for alias in ("1", "true", "TRUE"):
            text = SYNTHETIC.replace('<tag k="oneway" v="yes"/>',
                                     f'<tag k="oneway" v="{alias}"/>')
            names = {r.name for r in _convert(text).roads}
            self.assertIn("w_ramp", names, f"oneway={alias} 应保留路段")
            self.assertNotIn("w_ramp_rev", names, f"oneway={alias} 不该产生幻影反向路段")

    def test_oneway_reverse_alias(self):
        text = SYNTHETIC.replace('<tag k="oneway" v="yes"/>',
                                 '<tag k="oneway" v="reverse"/>')
        names = {r.name for r in _convert(text).roads}
        self.assertIn("w_ramp_rev", names, "oneway=reverse 应产生反向路段")
        self.assertNotIn("w_ramp", names, "oneway=reverse 不应保留正向路段")
