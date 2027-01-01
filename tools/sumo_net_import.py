#!/usr/bin/env python
"""SUMO ``net.xml`` 到本仓路网格式的窄转换器。

范围（刻意窄）：无信号配时、无行人、无路口内部车道，只覆盖「高速/干线」型拓扑——

- ``<edge>`` 转 ``<route>``，跳过 id 含 ``:`` 的 internal 边；
- ``<lane>`` 转 ``<lane>``（``roadsegId`` = 路段号，``laneNo`` = ``index`` + 1）；
- ``<junction>`` 转 ``<node>``（按出现顺序编号，SUMO 的字符串 id 不进本格式）；
- ``<connection>`` 转 ``<connector>``（长度留 0，本实现装载后置 pass 会按端点几何回填）；
- 没有 incoming connection 的 edge 视为入口，各生成一条 ``<carInput>``。

不生成的：``signalTiming``（SUMO 的 ``tlLogic`` 相位串与本格式两字状态未对齐，需人工补）、
``<carRoutes>``（本前端不做 OD 推断；OSM 前端 ``tools/osm_import.py`` 才生成）。
需要 RSU/VSL 时在转换后手工加 ``<rsu>``。

渲染层与 OSM 前端共用 ``tools/net_import_model.py``。

用法::

    python tools/sumo_net_import.py --net mini_network.net.xml --out my_net.xml \\
        [--volume 600] [--start 0] [--end 3600] [--wrap]
"""
from __future__ import annotations

import argparse
import base64
import xml.etree.ElementTree as ET
from pathlib import Path

from net_import_model import Connector, Demand, NetModel, Node, Road

__all__ = ["convert", "entry_edges", "parse_shape", "sumo_edges"]


def parse_shape(shape: str) -> list[tuple[float, float, float]]:
    """SUMO ``"x1,y1 x2,y2 …"`` → 本格式折线点（z 缺省 0，至少两点）。"""
    points: list[tuple[float, float, float]] = []
    for token in shape.split():
        parts = token.split(",")
        if len(parts) < 2:
            raise ValueError(f"shape 点格式错误：{token!r}")
        points.append((float(parts[0]), float(parts[1]), float(parts[2]) if len(parts) > 2 else 0.0))
    if len(points) < 2:
        raise ValueError(f"shape 至少需要两个点，实际 {len(points)}")
    return points


def sumo_edges(root: ET.Element) -> list[ET.Element]:
    """返回参与仿真的边（跳过节内部车道）。"""
    return [edge for edge in root.findall("edge") if ":" not in (edge.get("id") or "")]


def entry_edges(edges: list[ET.Element], connections: list[ET.Element]) -> list[ET.Element]:
    """没有 incoming connection 的边即入口。"""
    targets = {connection.get("to") for connection in connections}
    return [edge for edge in edges if edge.get("id") not in targets]


def convert(net_path: Path, *, volume: int = 600, start: float = 0.0, end: float = 3600.0,
            wrap: bool = False) -> bytes:
    """读 SUMO net.xml，返回本格式路网字节（默认明文，``wrap`` 时 base64 包装）。"""
    root = ET.fromstring(net_path.read_text(encoding="utf-8"))
    edges = sumo_edges(root)
    if not edges:
        raise ValueError(f"{net_path} 没有可用 edge")
    junctions = {junction.get("id"): junction for junction in root.findall("junction")}
    connections = root.findall("connection")

    node_no: dict[str, int] = {}
    for edge in edges:
        for key in ("from", "to"):
            name = edge.get(key)
            if name is None or name not in junctions:
                raise ValueError(f"edge {edge.get('id')} 的 {key}={name!r} 不是已知 junction")
            node_no.setdefault(name, len(node_no) + 1)
    edge_no = {edge.get("id"): index for index, edge in enumerate(edges, 1)}

    roads: list[Road] = []
    for edge in edges:
        edge_id = edge.get("id")
        lane_elements = edge.findall("lane")
        if not lane_elements:
            raise ValueError(f"edge {edge_id} 没有 lane 子元素")
        shape = edge.get("shape") or lane_elements[0].get("shape")
        if not shape:
            raise ValueError(f"edge {edge_id} 缺少 shape，无法生成几何")
        length = float(edge.get("length") or lane_elements[0].get("length") or 0.0)
        speed = float(edge.get("speed") or lane_elements[0].get("speed") or 30.0)
        ordered = sorted(lane_elements, key=lambda lane: int(lane.get("index") or 0))
        roads.append(Road(
            road_no=edge_no[edge_id],
            name=edge_id,
            length=length,
            up_node=node_no[edge.get("from")],
            down_node=node_no[edge.get("to")],
            geom=tuple(parse_shape(shape)),
            lane_speeds=tuple(float(lane.get("speed") or speed) for lane in ordered),
        ))

    nodes = tuple(
        Node(num=number, x=junctions[junction_id].get("x", "0.0"),
             y=junctions[junction_id].get("y", "0.0"))
        for junction_id, number in sorted(node_no.items(), key=lambda item: item[1]))

    connectors: list[Connector] = []
    for connection in connections:
        from_edge = connection.get("from")
        to_edge = connection.get("to")
        if from_edge not in edge_no or to_edge not in edge_no:
            continue  # internal 边或边界的连接，跳过
        junction_id = edges[edge_no[to_edge] - 1].get("from")
        connectors.append(Connector(
            node=node_no[junction_id],
            from_road=edge_no[from_edge],
            from_lane=int(connection.get("fromLane") or 0) + 1,
            to_road=edge_no[to_edge],
            to_lane=int(connection.get("toLane") or 0) + 1,
            speed="30.0",
        ))

    demands = tuple(
        Demand(road=edge_no[edge.get("id")], node=node_no[edge.get("from")],
               volume=volume, start=start, end=end)
        for edge in entry_edges(edges, connections))

    data = NetModel(roads=tuple(roads), nodes=nodes, connectors=tuple(connectors),
                    demands=demands).to_xml().encode("utf-8")
    return base64.b64encode(data) if wrap else data


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--net", type=Path, required=True, help="SUMO net.xml")
    ap.add_argument("--out", type=Path, required=True, help="输出路网（本仓格式）")
    ap.add_argument("--volume", type=int, default=600, help="每条入口 carInput 的时段总量")
    ap.add_argument("--start", type=float, default=0.0)
    ap.add_argument("--end", type=float, default=3600.0)
    ap.add_argument("--wrap", action="store_true", help="base64 包装输出（默认明文）")
    ap.add_argument("--force", action="store_true", help="覆盖已存在的输出文件")
    args = ap.parse_args(argv)
    if args.out.exists() and not args.force:
        ap.error(f"输出已存在，未覆盖：{args.out}（要覆盖请加 --force）")
    data = convert(args.net, volume=args.volume, start=args.start, end=args.end, wrap=args.wrap)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_bytes(data)
    print(f"[OK] {args.out}：{len(data)} B（{'base64' if args.wrap else '明文'}）")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
