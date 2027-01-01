#!/usr/bin/env python
"""路网导入的中间表示与渲染层。

SUMO ``net.xml`` 与 OSM ``.osm`` 两个前端各自产出 :class:`NetModel`，再由
:meth:`NetModel.to_xml` 写出本仓路网格式。格式字面量只在 ``to_xml`` 里出现一份，
改本格式只改这里。

两处刻意保留的透传：

- ``Node.x`` / ``Node.y`` 是**字符串**。两个前端的小数位不同，渲染层不改写，
  这样 ``net.xml`` 前端的输出与抽取前逐字节一致。
- ``Connector.speed`` 是**字符串**，理由同上（原实现写死 ``"30.0"``）。

``od_routes`` 为空时不输出 ``<carRoutes>`` 段；OSM 前端必须生成它，否则本实现
对不在主链上的路段按「连接器最小边号」前进（``src/sim/routing.rs`` ``route_for``），
真实互通立交会走错岔。
"""
from __future__ import annotations

from dataclasses import dataclass

__all__ = ["Connector", "Demand", "NetModel", "Node", "OdRoute", "Road", "fmt"]

Point = tuple[float, float, float]


def fmt(value: float) -> str:
    """本格式的数值写法，统一两位小数。"""
    return f"{value:.2f}"


@dataclass(frozen=True, slots=True)
class Road:
    """一条路段（本格式 ``<route>`` 与其车道 ``<lane>``）。"""

    road_no: int
    name: str
    length: float
    up_node: int
    down_node: int
    geom: tuple[Point, ...]
    lane_speeds: tuple[float, ...]

    @property
    def lane_count(self) -> int:
        return len(self.lane_speeds)

    def geom_text(self) -> str:
        return ";".join(f"{fmt(x)},{fmt(y)},{fmt(z)}" for x, y, z in self.geom)


@dataclass(frozen=True, slots=True)
class Node:
    """路口/端点。``x``/``y`` 是字符串，见模块说明。"""

    num: int
    x: str
    y: str


@dataclass(frozen=True, slots=True)
class Connector:
    """路段之间的连接器。``length`` 留 0，装载后置 pass 会按端点几何回填。"""

    node: int
    from_road: int
    from_lane: int
    to_road: int
    to_lane: int
    speed: str


@dataclass(frozen=True, slots=True)
class Demand:
    """一条 ``<carInput>``：某入口路段在时段内的需求总量。"""

    road: int
    node: int
    volume: int
    start: float
    end: float


@dataclass(frozen=True, slots=True)
class OdRoute:
    """起点路段 → 目的路段的静态车辆路径（``<carRoute>`` + ``<staticCarRoutes>``）。"""

    road: int
    des_road: int
    node: int
    volume: float
    start_location: float
    des_location: float


@dataclass(frozen=True, slots=True)
class NetModel:
    """本格式路网的完整内容，字段顺序即输出顺序。"""

    roads: tuple[Road, ...] = ()
    nodes: tuple[Node, ...] = ()
    connectors: tuple[Connector, ...] = ()
    demands: tuple[Demand, ...] = ()
    od_routes: tuple[OdRoute, ...] = ()

    def to_xml(self) -> str:
        routes: list[str] = []
        lanes: list[str] = []
        for road in self.roads:
            routes.append(
                f'    <route roadNo="{road.road_no}" capacity="0" name="{road.name}" desp="___" '
                f'laneNum="{road.lane_count}" length="{fmt(road.length)}" '
                f'width="{fmt(3.5 * road.lane_count)}" roadLevel="___" type="1" '
                f'upNodeId="{road.up_node}" downNodeId="{road.down_node}" typeId="1" '
                f'priority="0" geom="[{road.geom_text()}]" spreadType="right" endOffset="0.0" '
                f'distance="0.0" createTime="2024-01-01" updateTime="2024-01-01" '
                f'bikeLaneWidth="0.0" startHeight="0.0" endHeight="0.0"/>')
            for index, lane_speed in enumerate(road.lane_speeds, 1):
                lanes.append(
                    f'    <lane roadsegId="{road.road_no}" laneNo="{index}" '
                    f'adjacentNodeId="{road.up_node}" detectorId="0" direction="2" '
                    f'nodeId="{road.down_node}" inputLeftLine="" inputRightLine="" '
                    f'laFunction="直行" isLocateLamp="false" isMixedLane="false" '
                    f'isRightSpecial="false" acceleration="false" endOffset="0.0" '
                    f'speed="{fmt(lane_speed)}" width="3.5" leftRealLineLen="0.0" '
                    f'typeNo="0" duration="0"/>')

        nodes = [
            f'    <node num="{node.num}" directionNum="4" latitude="0.0" longitude="0.0" '
            f'keepClear="true" radius="0.0" tl="0" x="{node.x}" y="{node.y}" z="0.0" '
            f'createTime="0000-00-00" updateTime="0000-00-00" fringe="default" '
            f'rightOfWay="default" tlLayout="opposites" tlType="static" type="priority"/>'
            for node in self.nodes
        ]

        connectors = [
            f'    <connector nodeId="{item.node}" num="0" contpos="0.0" '
            f'fromEdge="{item.from_road}" fromLane="{item.from_lane}" indirect="false" '
            f'keepClear="false" length="0.0" isLeft="false" leftlength="0.0" pass="false" '
            f'speed="{item.speed}" toEdge="{item.to_road}" toLane="{item.to_lane}" '
            f'uncontrolled="false" visibility="0.0" linkIndex="0"/>'
            for item in self.connectors
        ]

        inputs = []
        for cino, demand in enumerate(self.demands, 1):
            inputs.append(
                f'    <carInput startTime="{fmt(demand.start)}" endTime="{fmt(demand.end)}" '
                f'roadNo="{demand.road}" cino="{cino}" ciName="车辆输入{cino}" '
                f'volume="{demand.volume}" nodeId="{demand.node}" bigCarRatio="0%" '
                f'midCarRatio="0%" smallCarRatio="100%"></carInput>')

        text = (
            '<?xml version="1.0" encoding="UTF-8"?>\n<root>\n'
            "  <routes>\n" + "\n".join(routes) + "\n  </routes>\n"
            "  <lanes>\n" + "\n".join(lanes) + "\n  </lanes>\n"
            "  <nodes>\n" + "\n".join(nodes) + "\n  </nodes>\n"
            "  <connectors>\n" + "\n".join(connectors) + "\n  </connectors>\n"
            "  <carInputs>\n" + "\n".join(inputs) + "\n  </carInputs>\n"
        )
        text += self._car_routes_xml()
        return text + "  <rsus></rsus>\n</root>\n"

    def _car_routes_xml(self) -> str:
        if not self.od_routes:
            return ""
        entries = []
        for number, route in enumerate(self.od_routes, 1):
            entries.append(
                f'    <carRoute carRouteNo="{number}" crName="车辆路径{number}" '
                f'roadNo="{route.road}" location="{fmt(route.start_location)}" '
                f'carClass="" allCarType="false" nodeId="{route.node}">\n'
                f'      <staticCarRoutes staticCarRouteNo="1" scrName="静态车辆路径{number}" '
                f'carRouteNo="{number}" desRoadNo="{route.des_road}" '
                f'location="{fmt(route.des_location)}" volume="{fmt(route.volume)}" '
                f'nodeId="{route.node}"/>\n    </carRoute>')
        return "  <carRoutes>\n" + "\n".join(entries) + "\n  </carRoutes>\n"
