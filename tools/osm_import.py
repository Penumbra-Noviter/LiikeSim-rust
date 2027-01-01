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

刻意窄：不转信号配时、不转行人/自行车、不做车道级的 ``lanes:forward``/``turn:lanes``。

用法::

    python tools/osm_import.py --osm area.osm --out my_net.xml \\
        [--max-entries 2] [--volume 600] [--highway motorway,motorway_link] [--wrap]
"""
from __future__ import annotations

import argparse
import base64
import math
import xml.etree.ElementTree as ET
from collections import defaultdict
from dataclasses import dataclass
from pathlib import Path

from net_import_model import Connector, Demand, NetModel, Node, OdRoute, Road, fmt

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


def load_osm(path: Path) -> tuple[dict[str, tuple[float, float]], list[Way]]:
    """读 ``.osm``，返回 ``节点 id → (lat, lon)`` 与 way 列表（保持文档顺序）。"""
    root = ET.parse(path).getroot()
    nodes = {node.get("id"): (float(node.get("lat")), float(node.get("lon")))
             for node in root.findall("node")}
    ways = []
    for way in root.findall("way"):
        tags = {tag.get("k"): tag.get("v") for tag in way.findall("tag")}
        nds = tuple(nd.get("ref") for nd in way.findall("nd"))
        missing = [nd for nd in nds if nd not in nodes]
        if missing:
            raise ValueError(f"way {way.get('id')} 引用了 {len(missing)} 个未提供的节点：{missing[:3]}")
        if len(nds) >= 2:
            ways.append(Way(way_id=way.get("id"), nds=nds, tags=tags))
    return nodes, ways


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


def convert(osm_path: Path, *, max_entries: int = 2, volume: int = 600,
            start: float = 0.0, end: float = 3600.0,
            highway_types: tuple[str, ...] | None = None) -> NetModel:
    """读 ``.osm``，返回可直接渲染的路网模型。"""
    nodes, ways = load_osm(osm_path)
    allowed = tuple(highway_types) if highway_types else tuple(DEFAULT_LANES)
    unknown = sorted({way.highway for way in ways} - set(allowed))
    ways = [way for way in ways if way.highway in allowed]
    if not ways:
        raise ValueError(f"{osm_path} 里没有 {allowed} 类型的路段"
                         f"（发现未纳入的类型：{unknown[:5]}）")
    if unknown:
        print(f"[SKIP] 未纳入的 highway 类型 {unknown}（可用 --highway 扩展白名单）")

    xy = project(nodes)

    # 出现在两条以上 way 里的节点即 OSM 路口，必须成为本格式的 node。
    owners: dict[str, set[str]] = defaultdict(set)
    for way in ways:
        for nd in way.nds:
            owners[nd].add(way.way_id)
    cuts = {nd for nd, seen in owners.items() if len(seen) > 1}

    node_no: dict[str, int] = {}

    def node_id(nd: str) -> int:
        return node_no.setdefault(nd, len(node_no) + 1)

    roads: list[Road] = []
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

    print(f"[STATS] ways={len(ways)} cuts={len(cuts)} roads={len(roads)} "
          f"nodes={len(node_no)} connectors={len(connectors)} entries={len(entries)} "
          f"car_inputs={len(demands)} car_routes={len(od_routes)}")
    return NetModel(roads=tuple(roads), nodes=nodes_xml, connectors=tuple(connectors),
                    demands=demands, od_routes=tuple(od_routes))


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
    ap.add_argument("--wrap", action="store_true", help="base64 包装输出（默认明文）")
    ap.add_argument("--force", action="store_true", help="覆盖已存在的输出文件")
    args = ap.parse_args(argv)
    if args.out.exists() and not args.force:
        ap.error(f"输出已存在，未覆盖：{args.out}（要覆盖请加 --force）")
    types = tuple(t.strip() for t in args.highway.split(",") if t.strip()) or None
    model = convert(args.osm, max_entries=args.max_entries, volume=args.volume,
                    start=args.start, end=args.end, highway_types=types)
    data = model.to_xml().encode("utf-8")
    if args.wrap:
        data = base64.b64encode(data)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_bytes(data)
    print(f"[OK] {args.out}：{len(data)} B（{'base64' if args.wrap else '明文'}）")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
