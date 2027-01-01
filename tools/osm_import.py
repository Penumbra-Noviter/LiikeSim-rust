#!/usr/bin/env python
"""OSM ``.osm`` 到本仓路网格式的窄转换器。

与 ``tools/sumo_net_import.py`` 的分工：那个前端吃 ``netconvert`` 的输出（边已在路口切好），
这个前端直接吃 OSM，因此自己做三件 netconvert 本来会做的事——

1. **在共享节点处打断 way**。真实互通立交的匝道常常接在主线 way 的中间节点上，而本格式的
   connector 只能接路段端点，不打断就生成不出连接器。
2. **补默认车道与限速**。``lanes`` 与 ``maxspeed`` 在真实数据里经常缺，按 ``DEFAULT_LANES`` /
   ``DEFAULT_KMH`` 补。
3. **生成 OD 路由**。本实现对不在主链上的路段按「连接器最小边号」前进
   （``src/sim/routing.rs`` ``route_for``），真实互通会走错岔；有 ``<carRoutes>`` 时才用
   ``route_between`` 的 BFS 最短路。见 ``DEV_LOG.md`` 的批次 371 记录。

双向：``oneway=yes`` 生成一条路段，``oneway=-1`` 生成一条反向路段，其余（含未标注，除
``IMPLIED_ONEWAY`` 里的类型）生成正反两条。同一条 way 的正反向在路口**不互连**，否则车会掉头。

信号：``highway=traffic_signals`` 节点按 OSM 惯例画在**进口道上**（路口前十几米，本转换器
只认距进口道下游端点 60 m 以内的信号），所以一个四岔口会有 4 个这样的节点。转换器取「沿
行进方向该路段的下游端点」作为被控路口，再由进向夹角把连接器分成两轴，配两相位（各 20 s）。
灯位号从 1 连续编到本路口连接器数，``phaseState`` 的字符位 = 灯位号 - 1（``src/sim/view.rs``）。
没有冲突 movement 的路口、以及斜交到配不出两个不冲突相位的路口都不配时（宁可不控，也不生成
会撞车的配时）。``--no-signals`` 关掉这一段。

刻意窄：不转行人/自行车、不做车道级的 ``lanes:forward``/``turn:lanes``，也不读 OSM 的
``traffic_signals`` 定时关系（OSM 不带配时，这里给的是等分两相位的默认值）。

用法::

    python tools/osm_import.py --osm area.osm --out my_net.xml \\
        [--max-entries 2] [--volume 600] [--highway motorway,motorway_link] \\
        [--no-signals] [--dcp] [--rsu] [--wrap]

``--dcp`` 给每条带需求的入口路段生成一个采集点，``--rsu`` 在第一条入口路段中点放一台
路侧单元——两者默认关闭，因为转换产物默认不带观测设施。
"""
from __future__ import annotations

import argparse
import base64
import math
import xml.etree.ElementTree as ET
from collections import defaultdict
from dataclasses import dataclass, replace
from pathlib import Path

from net_import_model import (
    CapturePoint, Connector, Demand, NetModel, Node, OdRoute, Road, Rsu, SignalPhase, fmt,
)

__all__ = ["DEFAULT_KMH", "DEFAULT_LANES", "Way", "convert", "load_osm", "project"]

#: 无 ``lanes`` tag 时按类型补的**双向合计**车道数；单向路段用全值，双向路段每向取一半。
DEFAULT_LANES: dict[str, int] = {
    "motorway": 3, "motorway_link": 1, "trunk": 3, "trunk_link": 1,
    "primary": 2, "primary_link": 1, "secondary": 2, "secondary_link": 1,
}

#: 无 ``maxspeed`` tag 时按类型补的限速（km/h）。
DEFAULT_KMH: dict[str, float] = {
    "motorway": 120, "motorway_link": 60, "trunk": 100, "trunk_link": 60,
    "primary": 60, "primary_link": 40, "secondary": 50, "secondary_link": 40,
}

#: OSM 惯例隐含单行的类型；显式 ``oneway=no`` 可以推翻。
IMPLIED_ONEWAY = frozenset({"motorway", "motorway_link"})

#: ``oneway`` 的同义写法（OSM 里 ``yes``/``1``/``true`` 等价、``-1``/``reverse`` 等价）。
_ONEWAY_FORWARD = frozenset({"yes", "1", "true"})
_ONEWAY_REVERSE = frozenset({"-1", "reverse"})

#: ``maxspeed`` 单位到 km/h 的换算；不在此表的单位一律回退类型默认值。
_SPEED_UNIT_FACTORS: dict[str, float] = {
    "": 1.0, "km/h": 1.0, "kmh": 1.0, "kph": 1.0, "mph": 1.609344,
}

#: 节点上表示「这里有车行信号灯」的 ``highway`` 值。``crossing`` 是行人过街，不在此列。
_SIGNAL_VALUES = frozenset({"traffic_signals"})

#: 两相位信号的时长（秒）。与仓内信号样本一致（各 20 s、offset 0）。
_PHASE_SECONDS = 20

#: 判定「同一轴向」的夹角余弦阈值 = cos(45°)：与参考轴夹角在 45° 内算同向。
_SAME_AXIS_COS = math.cos(math.radians(45.0))

#: 同一相位组内允许的最大夹角余弦 = cos(20°)。组间阈值宽（45°）是为了容忍斜交路口，
#: 组内必须紧（20°）：否则两个相距 40° 的进向会落进同一组、同时拿到绿灯。
_GROUP_COS = math.cos(math.radians(20.0))

#: 信号灯节点距进口道下游端点（= 它控制的路口）的最大距离（米）。超过它就不算这条进口道的
#: 信号——真实数据里长路段会沿途挂多个信号，不设上限会把它们全塌到段尾路口。
_SIGNAL_MAX_APPROACH_M = 60.0

#: 一条纬度对应的大致米数，用于局部等距圆柱投影。
_METERS_PER_DEGREE = 111320.0


@dataclass(frozen=True, slots=True)
class Way:
    """一条 OSM way 及其标签。"""

    way_id: str
    nds: tuple[str, ...]
    tags: dict[str, str]

    @property
    def highway(self) -> str:
        return self.tags.get("highway", "")

    def directions(self) -> tuple[tuple[bool, tuple[str, ...]], ...]:
        """返回 ``(是否反向, 节点序列)`` 列表，按本 way 的单行语义展开。

        OSM 里 ``yes``/``1``/``true`` 同义、``-1``/``reverse`` 同义；只认 ``yes`` 会把
        ``oneway=1`` 的路展开成正反两条，其中反向那条是幻影路段，还会在入口判定里拿到
        一条 ``<carInput>``。
        """
        oneway = (self.tags.get("oneway") or "").strip().lower()
        if oneway in _ONEWAY_FORWARD or (not oneway and self.highway in IMPLIED_ONEWAY):
            return ((False, self.nds),)
        if oneway in _ONEWAY_REVERSE:
            return ((True, tuple(reversed(self.nds))),)
        return ((False, self.nds), (True, tuple(reversed(self.nds))))


def load_osm(path: Path) -> tuple[dict[str, tuple[float, float]], list[Way], set[str]]:
    """读 ``.osm``，返回 ``节点 id → (lat, lon)``、way 列表（文档顺序）与信号灯节点 id 集合。"""
    root = ET.parse(path).getroot()
    nodes: dict[str, tuple[float, float]] = {}
    signals: set[str] = set()
    for node in root.findall("node"):
        node_id = node.get("id")
        nodes[node_id] = (float(node.get("lat")), float(node.get("lon")))
        tags = {tag.get("k"): tag.get("v") for tag in node.findall("tag")}
        if tags.get("highway") in _SIGNAL_VALUES:
            signals.add(node_id)
    ways = []
    for way in root.findall("way"):
        tags = {tag.get("k"): tag.get("v") for tag in way.findall("tag")}
        nds = tuple(nd.get("ref") for nd in way.findall("nd"))
        missing = [nd for nd in nds if nd not in nodes]
        if missing:
            raise ValueError(f"way {way.get('id')} 引用了 {len(missing)} 个未提供的节点：{missing[:3]}")
        if len(nds) >= 2:
            ways.append(Way(way_id=way.get("id"), nds=nds, tags=tags))
    return nodes, ways, signals


def project(nodes: dict[str, tuple[float, float]]) -> dict[str, tuple[float, float]]:
    """经纬度 → 米。以全部节点的质心为零点做局部等距圆柱，小区块内误差可忽略。"""
    if not nodes:
        raise ValueError("没有任何节点")
    lat0 = sum(lat for lat, _ in nodes.values()) / len(nodes)
    lon0 = sum(lon for _, lon in nodes.values()) / len(nodes)
    scale = math.cos(math.radians(lat0)) * _METERS_PER_DEGREE
    return {nid: ((lon - lon0) * scale, (lat - lat0) * _METERS_PER_DEGREE)
            for nid, (lat, lon) in nodes.items()}


def maxspeed_kmh(tags: dict[str, str], highway: str) -> float:
    """解析 ``maxspeed``，返回 km/h。

    认形如 ``50`` 与 ``50 mph`` 的写法；``none``/``walk``/非数字/未知单位一律回退类型
    默认值。**未知单位不猜**：``50 knots`` 回退默认而不是当 km/h，因为静默按错单位换算
    比用保守默认值更糟（mph 按 km/h 解会偏低 38%）。
    """
    raw = (tags.get("maxspeed") or "").strip().lower()
    if raw == "walk":
        return 5.0
    parts = raw.split()
    if not parts:
        return DEFAULT_KMH.get(highway, 60.0)
    try:
        value = float(parts[0])
    except ValueError:
        return DEFAULT_KMH.get(highway, 60.0)
    if value <= 0:
        return DEFAULT_KMH.get(highway, 60.0)
    factor = _SPEED_UNIT_FACTORS.get(parts[1] if len(parts) > 1 else "")
    if factor is None:
        return DEFAULT_KMH.get(highway, 60.0)
    return value * factor


def lanes_for(tags: dict[str, str], highway: str, *, bidirectional: bool) -> int:
    """每向车道数。双向时 ``lanes`` 是双向合计，取一半且至少 1。"""
    if "lanes" in tags:
        try:
            total = int(float(tags["lanes"].strip()))
        except ValueError:
            total = DEFAULT_LANES.get(highway, 1)
    else:
        total = DEFAULT_LANES.get(highway, 1)
    per_direction = max(1, total // 2) if bidirectional else max(1, total)
    return per_direction


def _split_at(nds: tuple[str, ...], cuts: set[str]) -> list[tuple[str, ...]]:
    """在切点处把节点序列断开；首末节点天然是端点，不算切点。"""
    pieces: list[tuple[str, ...]] = []
    current = [nds[0]]
    for nd in nds[1:]:
        current.append(nd)
        if nd in cuts and nd != nds[-1]:
            pieces.append(tuple(current))
            current = [nd]
        elif nd == nds[-1]:
            pieces.append(tuple(current))
    return [piece for piece in pieces if len(piece) >= 2]


def _polyline_length(points: list[tuple[float, float]]) -> float:
    return sum(math.dist(points[i], points[i + 1]) for i in range(len(points) - 1))


def _farthest(adjacency: dict[int, list[int]], start: int) -> int:
    """从 start 可达的最远路段（BFS 层数最大，同层取编号最小）。"""
    seen, frontier, best = {start}, [start], start
    while frontier:
        nxt = sorted({v for u in frontier for v in adjacency.get(u, [])} - seen)
        if not nxt:
            break
        seen.update(nxt)
        frontier, best = nxt, nxt[0]
    return best


def _heading(road: Road) -> tuple[float, float]:
    """路段行进方向的单位向量（up 端 → down 端）。"""
    (x0, y0, _), (x1, y1, _) = road.geom[0], road.geom[-1]
    dx, dy = x1 - x0, y1 - y0
    norm = math.hypot(dx, dy) or 1.0
    return dx / norm, dy / norm


def _split_by_axis(
    items: list[Connector], roads: dict[int, Road]
) -> tuple[list[Connector], list[Connector]] | None:
    """把同一路口的分组 movement 按进向夹角分成「主向 / 与之垂直」两组。

    参考轴取第一个 movement 的进向；反向进向（南北相对）与前向一样落在主向组，因为它们
    可以同时放行。夹角在 45° 内算同一轴向。

    **组内必须两两共线**（`_GROUP_COS` = 20°）：斜交路口（例如进向 0°/90°/130°）里「与之
    垂直」那一组可能装进两个相距 40° 的进向，同一相位同时放行就是放行冲突 movement。三枚
    落在同一 36° 锥里的进向也要判负——只比「各成员 vs 组首」会让锚点居中时两端相差 36°。
    这种情况返回 `None` ——宁可不控这个路口，也不生成会撞车的配时。
    """
    ref_x, ref_y = _heading(roads[items[0].from_road])
    same: list[Connector] = []
    cross: list[Connector] = []
    for item in items:
        dx, dy = _heading(roads[item.from_road])
        (same if abs(dx * ref_x + dy * ref_y) >= _SAME_AXIS_COS else cross).append(item)
    for group in (same, cross):
        headings = [_heading(roads[item.from_road]) for item in group]
        for i in range(len(headings)):
            for j in range(i + 1, len(headings)):
                dot = abs(headings[i][0] * headings[j][0] + headings[i][1] * headings[j][1])
                if dot < _GROUP_COS:
                    return None
    return same, cross


def _controlled_nodes(
    signal_ids: set[str],
    roads: list[Road],
    piece_nds: list[tuple[str, ...]],
) -> set[int]:
    """信号灯节点 → 它控制的路口节点号。

    OSM 惯例是把信号灯画在**进口道上**（路口前十几米），不是画在路口节点上，所以一个
    四岔口会有 4 个 ``traffic_signals`` 节点，分别落在 4 条进口道上。按行进方向取「这段
    路段的 down 端」就是它控制的那个路口。

    三条判据一起用，缺一条都会把信号配错路口：

    1. **距下游端点 ≤ ``_SIGNAL_MAX_APPROACH_M``**。没有它，一段长路会把沿途所有信号都塌到
       段尾那个路口（实测样本里一段 605 m 的 way 含 4 个信号、距段尾 213–605 m，结果给一个
       157 m 内没有信号的路口配了时，真正的四个信号路口全被丢掉）。
    2. **离下游端点比离上游端点近**（``to_end * 2 < 全长``）。双向路段上同一个信号节点在
       正反两个 piece 里各有一个 ``to_end``：只判距离上限时，块长 ≤ 120 m 会让两侧都进窗口，
       于是信号被同时算给前一个和后一个路口。真实进口道信号总在本段靠后的半幅。
    3. 每条 piece 只在命中时加一次它的 ``down_node``（集合去重）。
    """
    controlled: set[int] = set()
    for road, nds in zip(roads, piece_nds):
        points = road.geom
        total = sum(math.dist(points[i], points[i + 1]) for i in range(len(points) - 1))
        for index, nd in enumerate(nds):
            if nd not in signal_ids:
                continue
            to_end = sum(
                math.dist(points[i], points[i + 1]) for i in range(index, len(points) - 1))
            if to_end <= _SIGNAL_MAX_APPROACH_M and to_end * 2.0 < total:
                controlled.add(road.down_node)
    return controlled


def _signal_plan(
    controlled: set[int],
    roads: dict[int, Road],
    connectors: list[Connector],
) -> tuple[list[Connector], tuple[SignalPhase, ...], set[int]]:
    """给受控路口配两相位（各 20 s）并给连接器编灯位号。

    判据：一个节点至少要有两条进向、两条出向的连接器；`_split_by_axis` 能分出两个非空且
    组内两两共线的轴向组（斜交到分不出来的路口返回 `None`，整个路口不配时）——否则没有
    可安全门控的冲突 movement，不生成配时（宁可不控，也不生成会撞车或全红的相位）。
    ``phaseState`` 的字符位 = ``link_index - 1``（``src/sim/view.rs``），所以灯位号必须从 1
    连续编到本路口连接器数。
    """
    grouped: dict[int, list[Connector]] = defaultdict(list)
    for item in connectors:
        grouped[item.node].append(item)

    numbered: dict[tuple[int, int, int, int, int], int] = {}
    phases: list[SignalPhase] = []
    signal_nodes: set[int] = set()
    for number in sorted(controlled):
        items = grouped.get(number, [])
        if len({c.from_road for c in items}) < 2 or len({c.to_road for c in items}) < 2:
            continue
        same, cross = _split_by_axis(items, roads)
        if same is None or not same or not cross:
            continue
        order = sorted(same, key=lambda c: (c.from_road, c.from_lane, c.to_road, c.to_lane))
        order += sorted(cross, key=lambda c: (c.from_road, c.from_lane, c.to_road, c.to_lane))
        for index, item in enumerate(order, 1):
            numbered[(item.node, item.from_road, item.from_lane, item.to_road, item.to_lane)] = index
        phases.append(SignalPhase(node=number, phase_no=1, name="主向",
                                  state="G" * len(same) + "R" * len(cross),
                                  next_no=2, duration=_PHASE_SECONDS))
        phases.append(SignalPhase(node=number, phase_no=2, name="次向",
                                  state="R" * len(same) + "G" * len(cross),
                                  next_no=1, duration=_PHASE_SECONDS))
        signal_nodes.add(number)

    if not numbered:
        return connectors, (), set()
    updated = [
        replace(item, link_index=numbered.get(
            (item.node, item.from_road, item.from_lane, item.to_road, item.to_lane),
            item.link_index))
        for item in connectors
    ]
    return updated, tuple(phases), signal_nodes


def convert(osm_path: Path, *, max_entries: int = 2, volume: int = 600,
            start: float = 0.0, end: float = 3600.0,
            highway_types: tuple[str, ...] | None = None,
            signals: bool = True, dcp: bool = False, rsu: bool = False) -> NetModel:
    """读 ``.osm``，返回可直接渲染的路网模型。"""
    nodes, ways, signal_ids = load_osm(osm_path)
    allowed = tuple(highway_types) if highway_types else tuple(DEFAULT_LANES)
    unknown = sorted({way.highway for way in ways} - set(allowed))
    ways = [way for way in ways if way.highway in allowed]
    if not ways:
        raise ValueError(f"{osm_path} 里没有 {allowed} 类型的路段"
                         f"（发现未纳入的类型：{unknown[:5]}）")
    if unknown:
        print(f"[SKIP] 未纳入的 highway 类型 {unknown}（可用 --highway 扩展白名单）")

    xy = project(nodes)

    # 出现在两条以上 way 里的节点即 OSM 路口，必须成为本格式的 node。信号灯节点不在此列：
    # 它是进口道上的标记，所属路口的判据是「沿行进方向该路段的下游端点」（见 `_controlled_nodes`）。
    owners: dict[str, set[str]] = defaultdict(set)
    for way in ways:
        for nd in way.nds:
            owners[nd].add(way.way_id)
    cuts = {nd for nd, seen in owners.items() if len(seen) > 1}

    node_no: dict[str, int] = {}

    def node_id(nd: str) -> int:
        return node_no.setdefault(nd, len(node_no) + 1)

    roads: list[Road] = []
    piece_nds: list[tuple[str, ...]] = []  # 与 roads 同序：该路段覆盖的 OSM 节点（行进方向）
    meta: list[tuple[Way, bool]] = []  # 与 roads 同序，记录来源 way 与方向
    for way in ways:
        directions = way.directions()
        lanes = lanes_for(way.tags, way.highway, bidirectional=len(directions) > 1)
        speed = maxspeed_kmh(way.tags, way.highway) / 3.6
        for reversed_, nds in directions:
            for piece in _split_at(nds, cuts):
                points = [xy[nd] for nd in piece]
                roads.append(Road(
                    road_no=len(roads) + 1,
                    name=way.way_id if not reversed_ else f"{way.way_id}_rev",
                    length=_polyline_length(points),
                    up_node=node_id(piece[0]),
                    down_node=node_id(piece[-1]),
                    geom=tuple((x, y, 0.0) for x, y in points),
                    lane_speeds=(speed,) * lanes,
                ))
                meta.append((way, reversed_))
                piece_nds.append(piece)

    nodes_xml = tuple(
        Node(num=number, x=fmt(xy[nd][0]), y=fmt(xy[nd][1]))
        for nd, number in sorted(node_no.items(), key=lambda item: item[1]))

    ending: dict[int, list[int]] = defaultdict(list)
    starting: dict[int, list[int]] = defaultdict(list)
    for road in roads:
        ending[road.down_node].append(road.road_no)
        starting[road.up_node].append(road.road_no)

    by_no = {road.road_no: road for road in roads}
    source = {road.road_no: meta[i] for i, road in enumerate(roads)}
    connectors: list[Connector] = []
    for node, number in node_no.items():
        for src_no in ending.get(number, []):
            for dst_no in starting.get(number, []):
                src_way, src_rev = source[src_no]
                dst_way, dst_rev = source[dst_no]
                if src_way.way_id == dst_way.way_id and src_rev != dst_rev:
                    continue  # 同一条 way 的正反向不互连，否则车在这里掉头
                src, dst = by_no[src_no], by_no[dst_no]
                speed = min(src.lane_speeds[0], dst.lane_speeds[0])
                for lane in range(1, min(src.lane_count, dst.lane_count) + 1):
                    connectors.append(Connector(
                        node=number, from_road=src_no, from_lane=lane,
                        to_road=dst_no, to_lane=lane, speed=fmt(speed)))

    nodes_signal: set[int] = set()
    phases: tuple[SignalPhase, ...] = ()
    if signals:
        controlled = _controlled_nodes(signal_ids, roads, piece_nds)
        connectors, phases, nodes_signal = _signal_plan(controlled, by_no, connectors)
        if nodes_signal:
            nodes_xml = tuple(
                replace(node, tl=1, node_type="signal") if node.num in nodes_signal else node
                for node in nodes_xml)

    # 入口按**实际连接器表**判定：双向路段的正反向在路口不互连，若用「谁的 down 落在这个
    # 节点」判定，两个方向会互相构成入边，入口全被判掉、OD 路由为空。
    has_incoming = {item.to_road for item in connectors}
    entries = [road for road in roads if road.road_no not in has_incoming]
    if not entries:
        raise ValueError(
            f"{osm_path} 没有入口路段：每条路段都至少有一条入边，典型是纯环状路网"
            f"（或取数范围把整个网围成了闭环）。扩大 bbox、换个取数范围，"
            f"或在转换后手工补 <carInput>。")
    chosen = entries[:max_entries]
    demands = tuple(
        Demand(road=road.road_no, node=road.up_node, volume=volume, start=start, end=end)
        for road in chosen)

    adjacency: dict[int, list[int]] = defaultdict(list)
    for item in connectors:
        adjacency[item.from_road].append(item.to_road)
    od_routes = []
    for road in chosen:
        des = _farthest(adjacency, road.road_no)
        if des == road.road_no:
            continue  # 孤立路段，声明 OD 无意义
        des_road = by_no[des]
        od_routes.append(OdRoute(
            road=road.road_no,
            des_road=des,
            node=road.up_node,
            volume=100.0,
            start_location=min(9.0, road.length * 0.1),
            des_location=max(des_road.length - 9.0, des_road.length * 0.9),
        ))

    capture_points: tuple[CapturePoint, ...] = ()
    if dcp:
        capture_points = tuple(
            CapturePoint(road_no=road.road_no, lane_no=1, dc_no=index,
                         name=f"采集点{index}", location=min(50.0, road.length / 2),
                         node_id=road.up_node)
            for index, road in enumerate(chosen, 1))

    rsu_entry: Rsu | None = None
    if rsu and chosen:
        road = chosen[0]
        (x0, y0, _), (x1, y1, _) = road.geom[0], road.geom[-1]
        rsu_entry = Rsu(road_no=road.road_no, rsu_no=1, name="RSU_1",
                        x=(x0 + x1) / 2, y=(y0 + y1) / 2)

    print(f"[STATS] ways={len(ways)} cuts={len(cuts)} roads={len(roads)} "
          f"nodes={len(node_no)} connectors={len(connectors)} entries={len(entries)} "
          f"car_inputs={len(demands)} car_routes={len(od_routes)} "
          f"signals={len(nodes_signal)} capture_points={len(capture_points)} "
          f"rsu={0 if rsu_entry is None else 1}")
    return NetModel(roads=tuple(roads), nodes=nodes_xml, connectors=tuple(connectors),
                    demands=demands, od_routes=tuple(od_routes), signal_phases=phases,
                    capture_points=capture_points, rsu=rsu_entry)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--osm", type=Path, required=True, help="OSM .osm 文件")
    ap.add_argument("--out", type=Path, required=True, help="输出路网（本仓格式）")
    ap.add_argument("--max-entries", type=int, default=2,
                    help="最多给几条入口路段配需求（全部入口各配会需求爆炸）")
    ap.add_argument("--volume", type=int, default=600, help="每条入口 carInput 的时段总量")
    ap.add_argument("--start", type=float, default=0.0)
    ap.add_argument("--end", type=float, default=3600.0)
    ap.add_argument("--highway", default="",
                    help="纳入的 highway 类型，逗号分隔（默认用 DEFAULT_LANES 的键）")
    ap.add_argument("--no-signals", action="store_true",
                    help="不生成信号配时（默认给 highway=traffic_signals 节点配两相位）")
    ap.add_argument("--dcp", action="store_true",
                    help="给每条带需求的入口路段生成一个数据采集点")
    ap.add_argument("--rsu", action="store_true",
                    help="在第一条入口路段中点放一台路侧单元")
    ap.add_argument("--wrap", action="store_true", help="base64 包装输出（默认明文）")
    ap.add_argument("--force", action="store_true", help="覆盖已存在的输出文件")
    args = ap.parse_args(argv)
    if args.out.exists() and not args.force:
        ap.error(f"输出已存在，未覆盖：{args.out}（要覆盖请加 --force）")
    types = tuple(t.strip() for t in args.highway.split(",") if t.strip()) or None
    model = convert(args.osm, max_entries=args.max_entries, volume=args.volume,
                    start=args.start, end=args.end, highway_types=types,
                    signals=not args.no_signals, dcp=args.dcp, rsu=args.rsu)
    data = model.to_xml().encode("utf-8")
    if args.wrap:
        data = base64.b64encode(data)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_bytes(data)
    print(f"[OK] {args.out}：{len(data)} B（{'base64' if args.wrap else '明文'}）")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
