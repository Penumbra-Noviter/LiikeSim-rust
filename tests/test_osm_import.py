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


#: 四岔口：南北、东西两条单向 primary 在 j 相交，四个进口道各有一个信号灯节点
#: （OSM 惯例把 ``traffic_signals`` 画在路口前，不是画在路口上）。
CROSS = """<?xml version="1.0" encoding="UTF-8"?>
<osm version="0.6">
  <node id="n" lat="40.0010" lon="116.0000"/>
  <node id="s" lat="39.9990" lon="116.0000"/>
  <node id="w" lat="40.0000" lon="115.9990"/>
  <node id="e" lat="40.0000" lon="116.0010"/>
  <node id="j" lat="40.0000" lon="116.0000"/>
  <node id="sn" lat="40.0006" lon="116.0000"><tag k="highway" v="traffic_signals"/></node>
  <node id="ss" lat="39.9994" lon="116.0000"><tag k="highway" v="traffic_signals"/></node>
  <node id="sw" lat="40.0000" lon="115.9994"><tag k="highway" v="traffic_signals"/></node>
  <way id="w_ns">
    <nd ref="n"/><nd ref="sn"/><nd ref="j"/><nd ref="ss"/><nd ref="s"/>
    <tag k="highway" v="primary"/>
    <tag k="oneway" v="yes"/>
  </way>
  <way id="w_ew">
    <nd ref="w"/><nd ref="sw"/><nd ref="j"/><nd ref="e"/>
    <tag k="highway" v="primary"/>
    <tag k="oneway" v="yes"/>
  </way>
</osm>
"""


class TestSignals(TestCase):
    """信号灯导入：进口道上的 ``traffic_signals`` → 路口两相位 + 灯位号。"""

    def test_signal_on_approach_controls_the_junction(self):
        model = _convert(CROSS)
        self.assertEqual(len(model.signal_phases), 2, "一个受控路口两个相位")
        self.assertEqual({p.node for p in model.signal_phases}, {model.signal_phases[0].node})
        self.assertEqual(model.signal_phases[0].state.__len__(),
                         model.signal_phases[1].state.__len__())

    def test_phases_are_complementary_and_closed(self):
        phases = _convert(CROSS).signal_phases
        first, second = phases
        self.assertEqual((first.phase_no, first.next_no), (1, 2))
        self.assertEqual((second.phase_no, second.next_no), (2, 1))
        self.assertEqual(set(first.state) | set(second.state), {"G", "R"})
        for a, b in zip(first.state, second.state):
            self.assertEqual({a, b}, {"G", "R"}, f"同一灯位两相位必须一绿一红：{a}{b}")

    def test_link_indices_are_dense_from_one(self):
        model = _convert(CROSS)
        indices = sorted(c.link_index for c in model.connectors if c.link_index > 0)
        self.assertEqual(indices, list(range(1, len(indices) + 1)),
                         "灯位号必须从 1 连续编到本路口连接器数")
        state_len = len(model.signal_phases[0].state)
        self.assertEqual(len(indices), state_len,
                         "相位串长度必须等于灯位数，否则尾部灯位取不到灯色")
        for phase in model.signal_phases:
            self.assertEqual(len(phase.state), state_len)

    def test_controlled_node_is_marked_as_signal(self):
        model = _convert(CROSS)
        sig = {p.node for p in model.signal_phases}
        marked = {n.num for n in model.nodes if n.tl == 1 and n.node_type == "signal"}
        self.assertEqual(marked, sig)

    def test_no_signals_switch(self):
        model = _convert(CROSS, signals=False)
        self.assertEqual(model.signal_phases, ())
        self.assertTrue(all(c.link_index == 0 for c in model.connectors))
        self.assertTrue(all(n.tl == 0 and n.node_type == "priority" for n in model.nodes))

    def test_signal_node_does_not_split_the_way(self):
        """信号灯节点只是进口道标记，不该把路段切碎（切碎会多出无意义的节点/连接器）。"""
        model = _convert(CROSS)
        self.assertEqual(len(model.roads), 4, "两条单向 way 各被路口切成两段")
        self.assertEqual(len(model.nodes), 5, "四端点加路口")

    def test_golden_signalized_junction(self):
        model = _convert_golden("urban_signalized_junction.osm", max_entries=2)
        self.assertEqual(len(model.roads), 16)
        self.assertEqual(len(model.connectors), 24)
        self.assertEqual(len(model.signal_phases), 2)
        node = model.signal_phases[0].node
        indices = [c.link_index for c in model.connectors if c.node == node and c.link_index > 0]
        self.assertEqual(sorted(indices), list(range(1, len(indices) + 1)))
        for phase in model.signal_phases:
            self.assertEqual(len(phase.state), len(indices))


class TestObservability(TestCase):
    """``--dcp`` / ``--rsu``：让导入网在 GUI 与统计里看得见观测点。"""

    def test_dcp_emits_one_point_per_demand_entry(self):
        model = _convert(CROSS, dcp=True)
        self.assertEqual(len(model.capture_points), len(model.demands))
        numbers = {c.road_no for c in model.capture_points}
        self.assertEqual(numbers, {d.road for d in model.demands})
        for index, point in enumerate(model.capture_points, 1):
            self.assertEqual(point.dc_no, index, "采集点号必须唯一且连续")
            self.assertEqual(point.lane_no, 1)
            self.assertGreater(point.location, 0.0)
        by_no = {r.road_no: r for r in model.roads}
        for point in model.capture_points:
            self.assertLessEqual(point.location, by_no[point.road_no].length)

    def test_dcp_off_by_default(self):
        self.assertEqual(_convert(CROSS).capture_points, ())

    def test_rsu_sits_on_first_entry_midpoint(self):
        model = _convert(CROSS, rsu=True)
        self.assertIsNotNone(model.rsu)
        first = model.demands[0].road
        self.assertEqual(model.rsu.road_no, first)
        road = next(r for r in model.roads if r.road_no == first)
        (x0, y0, _), (x1, y1, _) = road.geom[0], road.geom[-1]
        self.assertAlmostEqual(model.rsu.x, (x0 + x1) / 2, places=6)
        self.assertAlmostEqual(model.rsu.y, (y0 + y1) / 2, places=6)

    def test_rsu_off_by_default(self):
        self.assertIsNone(_convert(CROSS).rsu)

    def test_rendered_sections_only_appear_when_requested(self):
        plain = _convert(CROSS)
        text = plain.to_xml()
        self.assertIn("<rsus></rsus>", text)
        self.assertNotIn("<dataCapturePoints>", text)
        rich = _convert(CROSS, dcp=True, rsu=True).to_xml()
        self.assertIn("<dataCapturePoints>", rich)
        self.assertIn('rsuName="RSU_1"', rich)
