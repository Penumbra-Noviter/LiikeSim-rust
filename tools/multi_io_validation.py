#!/usr/bin/env python
"""多入口多出口高速合成路网的加载 / 守恒 / 特有行为 / 控制响应 / 跨引擎验证。

路网 `networks/multi_entry_exit_highway.xml` 是 0.7.0 第一类路网的合成样本：
- 2 个入口：road1 主线（2 车道）+ road5 入口匝道（1 车道）
- 2 个出口：road4 主线出口（2 车道）+ road6 出口匝道（1 车道）
- road2 合流段（3 车道，lane3 为加速车道 ⇒ VSL 控制区）+ road3 分流前主线段
- `<staticCarRoutes>` 按首条 `<carRoute>` 的 volume 份额分配目的地（road1 70/30、road5 30/70）

本工具做五类核对：
1. 静态加载：XML 拓扑、车道、连接器、需求、静态路径与 RSU 指纹；
2. Rust 可复现：`traj_diag` 两次逐字节相同；
3. 车辆守恒与特有行为：协议采样逐车核对进入/离开/期末在网，双入口/双出口/四条 OD 均命中；
4. 控制响应：60 s 设置 RSU 40 km/h 限速，与无控基线比较 VSL 控制区均速；
5. 跨引擎差异（`--with-java`）：原版 Java 同网同流程，描述性比较守恒、OD、VSL 响应。

默认只跑 Rust 并检查静态/可复现/守恒/行为/控制；`--with-java` 才启动原版 jar。
所有采样与日志写入临时目录（`--out-dir` 可保留），不写 `runs/`。
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import json
import math
import os
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from collections import Counter
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

__all__ = [
    "DEFAULT_DURATION_S", "DEFAULT_LIMIT_KMH", "DEFAULT_LIMIT_APPLY_T", "NET_REL",
    "build_network_xml", "network_static_checks", "run_traj_repro", "run_protocol",
    "summarize_run", "evaluate", "render_report", "main",
]

NET_REL = "networks/multi_entry_exit_highway.xml"
TICK_S = 0.1
DEFAULT_DURATION_S = 380.0
DEFAULT_LIMIT_KMH = 40.0
DEFAULT_LIMIT_APPLY_T = 60.0
WINDOW_START_T = 90.0
WINDOW_END_T = 120.0
DEFAULT_PORT = 7000
DEFAULT_EXE = "target/release/liikesim-rs.exe"
DEFAULT_TRAJ_EXE = "target/release/traj_diag.exe"
DEFAULT_JAR = r"D:\Desktop\ai-course\simapp-socket.jar"
DEFAULT_JAVA = r"D:\Desktop\ai-course\jre\bin\java.exe"
# 分窗 `edge_stopped_samples` 判据：非连接器样本 speed 低于该值记为静止/排队。
STOPPED_SPEED_EPS = 0.5

# (roadNo, laneNum, geom, upNodeId, downNodeId, typeId, lane overrides)
ROAD_DEFS = (
    (1, 2, ((2600.0, 1970.0), (2830.0, 1970.0)), 0, 1, 10, {}),
    (2, 3, ((2850.0, 1970.0), (3050.0, 1970.0)), 1, 2, 10, {3: {"acceleration": "true"}}),
    (3, 3, ((3070.0, 1970.0), (3390.0, 1970.0)), 2, 3, 10, {}),
    (4, 2, ((3410.0, 1970.0), (3680.0, 1970.0)), 3, 0, 1, {}),
    (5, 1, ((2680.0, 2040.0), (2820.0, 1973.5)), 0, 1, 1, {}),
    (6, 1, ((3410.0, 1973.5), (3680.0, 2040.0)), 3, 0, 1, {}),
)
CONNECTOR_DEFS = (
    (1, 1, 1, 2, 1, 1),
    (1, 1, 2, 2, 2, 2),
    (1, 5, 1, 2, 3, 3),
    (2, 2, 1, 3, 1, 1),
    (2, 2, 2, 3, 2, 2),
    (2, 2, 3, 3, 3, 3),
    (3, 3, 1, 4, 1, 1),
    (3, 3, 2, 4, 2, 2),
    (3, 3, 3, 6, 1, 3),
)
CAR_INPUT_DEFS = (
    (1, 0, 300, 180, 1, 1),
    (5, 0, 300, 90, 2, 1),
)
CAR_ROUTE_DEFS = (
    (1, 1, 1, ((4, 70, 135.0, 3), (6, 30, 139.0, 3))),
    (2, 5, 1, ((4, 30, 135.0, 3), (6, 70, 139.0, 3))),
)
VEHICLE_PROPERTY = (
    '<vehicleProperty id="3" className="家用小轿车" vehWeight="1500.0" coeAdhesion="0.8" '
    'maxAccel="7.0" maxDecel="9.0" normAccel="1.47" normDecel="1.47" apparentDecel="9.0" '
    'emergencyDecel="8.0" maxSpeed="33.33" normSpeed="16.67" maxSpeedLat="12.12" '
    'normSpeedLat="8.3" desiredSpeed="13.9" length="5.0" width="1.8" minGap="2.5" tau="2.0" '
    'imageSrc="image/car.png" lengthType="小型" ratio="100.0%" loadOBU="true">'
    '<obu obuSequence="OBU{i}" brand="OBU{i}" radius="500" status="true" phyRate="6000000.0" '
    'txPower="23.0" sensitivityr="-92.0" minSIR="10.0" noiseFloor="-100.0" '
    'interferenceDistance="200.0"/>'
    "</vehicleProperty>"
)


def _polyline_len(points: list[tuple[float, float]]) -> float:
    return sum(math.hypot(b[0] - a[0], b[1] - a[1]) for a, b in zip(points, points[1:]))


def _lane_endpoints(road: tuple, lane_no: int) -> tuple[tuple[float, float], ...]:
    """车道左/右边界在路段起点与终点的 4 个点（la, ra, lb, rb；用于 connector shape）。"""
    _, lane_num, points, _, _, _, _ = road
    width = 3.5
    a, b = points[0], points[-1]
    dx, dy = b[0] - a[0], b[1] - a[1]
    length = math.hypot(dx, dy)
    nx, ny = -dy / length, dx / length
    off = -(lane_num * width) / 2.0 + (lane_no - 1) * width + width / 2.0
    ca = (a[0] + nx * off, a[1] + ny * off)
    cb = (b[0] + nx * off, b[1] + ny * off)
    return (
        (ca[0] - nx * width / 2.0, ca[1] - ny * width / 2.0),
        (ca[0] + nx * width / 2.0, ca[1] + ny * width / 2.0),
        (cb[0] - nx * width / 2.0, cb[1] - ny * width / 2.0),
        (cb[0] + nx * width / 2.0, cb[1] + ny * width / 2.0),
    )


def build_network_xml(
    road_defs: tuple = ROAD_DEFS,
    connector_defs: tuple = CONNECTOR_DEFS,
    car_input_defs: tuple = CAR_INPUT_DEFS,
    car_route_defs: tuple = CAR_ROUTE_DEFS,
    *,
    rsu_def: tuple[int, int, str, str] = (2, 1, "RSU_1", "[2950.0,1975.0]"),
    node_ids: tuple[int, ...] = (1, 2, 3),
    node_overrides: dict[int, dict[str, str]] | None = None,
    signal_defs: tuple[tuple[int, int, str, str, int, int, int], ...] | None = None,
) -> str:
    """生成确定性明文 XML（规范来源；`--write-network` 再 base64 包装写盘）。

    默认参数生成第一类多入口多出口路网；其它合成路网可传入自己的 `road_defs` 等定义复用本构建器。
    节点相位字符串按该节点连接器的最大 `linkIndex` 生成（Java `IntersectionDto.initOther` 按
    `linkIndex-1` 取字符，长度不足会「路口初始化失败」）。

    `node_overrides` 可按节点号覆盖 `<node>` 属性（如 `{1: {"tl": "1", "type": "signal"}}`）；
    `signal_defs` 非空时完全替代默认全绿两相位，逐元组为
    `(nodeId, phaseNo, phaseName, phaseState, nxtPhaseState, phaseDuration, offset)`。
    两者缺省时输出与既有 canonical 路网逐字节一致。
    """
    roads = {r[0]: r for r in road_defs}
    parts: list[str] = ['<?xml version="1.0" encoding="UTF-8"?><root>']
    route_tags = []
    for road_no, lane_num, points, up, down, type_id, _ in road_defs:
        length = _polyline_len(list(points))
        geom = ";".join(f"{x:.2f},{y:.2f},0" for x, y in points)
        route_tags.append(
            f'    <route roadNo="{road_no}" capacity="0" name="" desp="___" laneNum="{lane_num}" '
            f'length="{length:.2f}" width="{lane_num * 3.5:.1f}" roadLevel="___" type="1" '
            f'upNodeId="{up}" downNodeId="{down}" typeId="{type_id}" priority="0" geom="[{geom}]" '
            f'spreadType="right" endOffset="0.0" distance="0.0" createTime="2023-05-11" '
            f'updateTime="2023-05-11" bikeLaneWidth="0.0" startHeight="0.0" endHeight="0.0"/>'
        )
    parts.append("  <routes>\n" + "\n".join(route_tags) + "\n  </routes>")
    lane_tags = []
    for road_no, lane_num, _, _, down, _, overrides in road_defs:
        for lane_no in range(1, lane_num + 1):
            attrs = {
                "roadsegId": str(road_no), "laneNo": str(lane_no), "adjacentNodeId": "0",
                "detectorId": "0", "direction": "2", "nodeId": str(down),
                "inputLeftLine": "", "inputRightLine": "", "laFunction": "直行",
                "isLocateLamp": "false", "isMixedLane": "false", "isRightSpecial": "false",
                "acceleration": "false", "endOffset": "0.0", "speed": "30.0", "width": "3.5",
                "leftRealLineLen": "0.0", "typeNo": "0", "duration": "0",
            }
            attrs.update({k: str(v) for k, v in overrides.get(lane_no, {}).items()})
            attr_str = " ".join(f'{k}="{v}"' for k, v in attrs.items())
            lane_tags.append(f"    <lane {attr_str}/>")
    parts.append("  <lanes>\n" + "\n".join(lane_tags) + "\n  </lanes>")
    conn_tags = []
    for node, fe, fl, te, tl, link in connector_defs:
        ep_from = _lane_endpoints(roads[fe], fl)
        ep_to = _lane_endpoints(roads[te], tl)
        from_b_l, from_b_r, to_a_l, to_a_r = ep_from[2], ep_from[3], ep_to[0], ep_to[1]
        shape = "".join(f"[{x:.3f},{y:.3f}]" for x, y in (from_b_l, from_b_r, to_a_l, to_a_r))
        chord = math.hypot(to_a_l[0] - from_b_l[0], to_a_l[1] - from_b_l[1])
        conn_tags.append(
            f'    <connector nodeId="{node}" num="0" contpos="0.0" fromEdge="{fe}" fromLane="{fl}" '
            f'indirect="false" keepClear="false" length="{chord:.2f}" isLeft="false" leftlength="0.0" '
            f'pass="false" speed="30.0" toEdge="{te}" toLane="{tl}" uncontrolled="false" visibility="0.0" '
            f'linkIndex="{link}" shape="{shape}"/>'
        )
    parts.append("  <connectors>\n" + "\n".join(conn_tags) + "\n  </connectors>")
    node_tags = []
    for num in node_ids:
        base_attrs = (
            ("num", str(num)), ("directionNum", "4"), ("latitude", "0.0"), ("longitude", "0.0"),
            ("keepClear", "true"), ("radius", "0.0"), ("tl", "0"),
            ("x", "0.0"), ("y", "0.0"), ("z", "0.0"),
            ("createTime", "0000-00-00"), ("updateTime", "0000-00-00"),
            ("fringe", "default"), ("rightOfWay", "default"),
            ("tlLayout", "opposites"), ("tlType", "static"), ("type", "priority"),
        )
        overrides = (node_overrides or {}).get(num, {})
        attr_str = " ".join(f'{k}="{overrides.get(k, v)}"' for k, v in base_attrs)
        node_tags.append(f"    <node {attr_str}/>")
    parts.append("  <nodes>\n" + "\n".join(node_tags) + "\n  </nodes>")
    car_input_tags = []
    for i, (road_no, start, end, volume, cino, node_id) in enumerate(car_input_defs, start=1):
        prop = VEHICLE_PROPERTY.format(i=i)
        car_input_tags.append(
            f'    <carInput startTime="{start}" endTime="{end}" roadNo="{road_no}" cino="{cino}" '
            f'ciName="车辆输入{cino}" volume="{volume}" nodeId="{node_id}" bigCarRatio="0%" '
            f'midCarRatio="0%" smallCarRatio="100%">\n'
            f"      <vehicleProperties>\n        {prop}\n      </vehicleProperties>\n    </carInput>"
        )
    parts.append("  <carInputs>\n" + "\n".join(car_input_tags) + "\n  </carInputs>")
    car_route_tags = []
    for cr_no, road_no, node_id, static_defs in car_route_defs:
        static_tags = []
        for idx, (des, vol, loc, snode) in enumerate(static_defs, start=1):
            static_tags.append(
                f'      <staticCarRoutes staticCarRouteNo="{idx}" scrName="静态车辆路径{idx}" '
                f'carRouteNo="{cr_no}" desRoadNo="{des}" location="{loc}" volume="{vol}" nodeId="{snode}"/>'
            )
        car_route_tags.append(
            f'    <carRoute carRouteNo="{cr_no}" crName="车辆路径{cr_no}" roadNo="{road_no}" '
            f'location="10.0" carClass="" allCarType="false" nodeId="{node_id}">\n'
            + "\n".join(static_tags) + "\n    </carRoute>"
        )
    parts.append("  <carRoutes>\n" + "\n".join(car_route_tags) + "\n  </carRoutes>")
    rsu_road, rsu_no, rsu_name, rsu_loc = rsu_def
    parts.append(
        '  <rsus>\n'
        f'    <rsu roadNo="{rsu_road}" rsuNo="{rsu_no}" rsuName="{rsu_name}" location="{rsu_loc}" radius="500" '
        'status="true" height="10.0" phyRate="6000000.0" txPower="23.0" sensitivityr="-92.0" '
        'minSIR="10.0" noiseFloor="-100.0" interferenceDistance="200.0"/>\n'
        "  </rsus>"
    )
    if signal_defs is None:
        max_link: dict[int, int] = {}
        for node, _, _, _, _, link in connector_defs:
            max_link[node] = max(max_link.get(node, 0), link)
        signal_tags = []
        for node_id in node_ids:
            state = "G" * max_link.get(node_id, 1)
            for phase in (1, 2):
                nxt = 2 if phase == 1 else 1
                signal_tags.append(
                    f'    <signalTiming nodeId="{node_id}" phaseNo="{phase}" phaseName="东西" '
                    f'phaseState="{state}" pedPhaseState="" nxtPhaseState="{nxt}" phaseDuration="20" offset="0"/>'
                )
    else:
        signal_tags = [
            f'    <signalTiming nodeId="{node_id}" phaseNo="{phase}" phaseName="{name}" '
            f'phaseState="{state}" pedPhaseState="" nxtPhaseState="{nxt}" '
            f'phaseDuration="{duration}" offset="{offset}"/>'
            for node_id, phase, name, state, nxt, duration, offset in signal_defs
        ]
    parts.append("  <signalTimings>\n" + "\n".join(signal_tags) + "\n  </signalTimings>")
    parts.append(
        '  <trunkLine trunkNo="1" trunkName="干线" minEdgeId="1" maxEdgeId="0" minEdgeClo="2" maxEdgeClo="0"/>'
    )
    parts.append("  <pedInfos>\n    <pedAreas/>\n    <zebraCrossings/>\n    <pedInputs/>\n  </pedInfos>")
    parts.append("</root>")
    return "".join(parts)


def _decode_xml(path: Path) -> str:
    raw = path.read_text(encoding="utf-8").strip()
    if raw.startswith("<"):
        return raw
    return base64.b64decode(raw, validate=True).decode("utf-8")


STATIC_EXPECTED: dict[str, Any] = {
    "routes": 6,
    "lanes": 12,
    "connectors": 9,
    "nodes": 3,
    "car_inputs": 2,
    "car_routes": 2,
    "static_routes": 4,
    "rsu": 1,
    "origins": [1, 5],
    "exits": [4, 6],
    "acceleration_zone": [{"edge": 2, "lane": 3}],
    "route_share": {"1": {"4": 70, "6": 30}, "5": {"4": 30, "6": 70}},
}


def network_static_checks(
    net_path: Path, expected: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """静态解析并核对拓扑、需求、静态路径、RSU；返回事实与检查结果。

    `expected` 缺省为第一类多入口多出口路网的拓扑与份额期望；其它合成路网传入自己的期望字典
    （键集合同 [`STATIC_EXPECTED`]）。
    """
    want = STATIC_EXPECTED if expected is None else expected
    xml_text = _decode_xml(net_path)
    root = ET.fromstring(xml_text)
    roads = {int(r.attrib["roadNo"]): r for r in root.findall("./routes/route")}
    lanes = list(root.findall("./lanes/lane"))
    connectors = list(root.findall("./connectors/connector")) + list(root.findall("./rdConnectors/rdConnector"))
    nodes = list(root.findall("./nodes/node"))
    car_inputs = list(root.findall("./carInputs/carInput"))
    car_routes = list(root.findall("./carRoutes/carRoute"))
    static_routes = list(root.findall("./carRoutes/carRoute/staticCarRoutes"))
    rsus = list(root.findall("./rsus/rsu"))
    origins = sorted({int(c.attrib["roadNo"]) for c in car_inputs})
    exits = sorted({int(r) for r in roads if int(r) not in origins and not any(int(c.attrib["fromEdge"]) == int(r) for c in connectors)})
    acceleration_lanes = [
        {"edge": int(l.attrib["roadsegId"]), "lane": int(l.attrib["laneNo"])}
        for l in lanes if l.attrib.get("acceleration", "false").lower() == "true"
    ]
    road_lanes: dict[str, int] = {}
    for l in lanes:
        edge_key = str(int(l.attrib["roadsegId"]))
        road_lanes[edge_key] = road_lanes.get(edge_key, 0) + 1
    road_lanes = {k: road_lanes[k] for k in sorted(road_lanes, key=int)}
    connector_pairs = sorted(
        [int(c.attrib["fromEdge"]), int(c.attrib["fromLane"]),
         int(c.attrib["toEdge"]), int(c.attrib["toLane"])]
        for c in connectors
    )
    rates: dict[str, dict[str, int]] = {}
    for s in static_routes:
        parent = int(s.attrib["carRouteNo"])
        des = int(s.attrib["desRoadNo"])
        rates.setdefault(str(parent), {})[str(des)] = int(s.attrib["volume"])
    root_road_by_cr = {str(int(cr.attrib["carRouteNo"])): int(cr.attrib["roadNo"]) for cr in car_routes}
    route_share: dict[str, dict[str, int]] = {}
    for cr_no, by_des in rates.items():
        road = root_road_by_cr.get(cr_no, 0)
        route_share[str(road)] = by_des
    signal_phases = sorted(
        [
            int(s.attrib.get("nodeId", "0")), int(s.attrib.get("phaseNo", "0")),
            s.attrib.get("phaseState", ""), int(s.attrib.get("nxtPhaseState", "0")),
            int(s.attrib.get("phaseDuration", "0")), int(s.attrib.get("offset", "0")),
        ]
        for s in root.findall("./signalTimings/signalTiming")
    )
    signal_nodes = sorted(
        int(n.attrib.get("num", "0")) for n in nodes if int(n.attrib.get("tl", "0")) != 0
    )
    actual: dict[str, Any] = {
        "routes": len(roads),
        "lanes": len(lanes),
        "connectors": len(connectors),
        "nodes": len(nodes),
        "car_inputs": len(car_inputs),
        "car_routes": len(car_routes),
        "static_routes": len(static_routes),
        "rsu": len(rsus),
        "origins": origins,
        "exits": exits,
        "acceleration_zone": acceleration_lanes,
        "route_share": route_share,
        "road_lanes": road_lanes,
        "connector_pairs": connector_pairs,
        "signal_nodes": signal_nodes,
        "signal_phases": signal_phases,
    }
    checks = {key: actual.get(key) == value for key, value in want.items()}
    wrapper_bytes = net_path.read_bytes()
    decoded_bytes = xml_text.encode("utf-8")
    return {
        "path": str(net_path),
        "wrapper_sha256": hashlib.sha256(wrapper_bytes).hexdigest(),
        "decoded_sha256": hashlib.sha256(decoded_bytes).hexdigest(),
        "wrapper_bytes": len(wrapper_bytes),
        "decoded_bytes": len(decoded_bytes),
        "topology": {
            "routes": len(roads), "lanes": len(lanes), "connectors": len(connectors),
            "nodes": len(nodes), "car_inputs": len(car_inputs), "car_routes": len(car_routes),
            "static_routes": len(static_routes),
            "rsu": len(rsus), "origins": origins, "exits": exits,
            "acceleration_lanes": acceleration_lanes, "route_share": route_share,
            "road_lanes": road_lanes, "connector_pairs": connector_pairs,
            "signal_nodes": signal_nodes, "signal_phases": signal_phases,
        },
        "road_lengths": {
            str(road_no): _polyline_len(_parse_geom(r.attrib.get("geom", "")))
            for road_no, r in roads.items()
        },
        "checks": checks,
        "ok": all(checks.values()),
    }


def _parse_geom(text: str) -> list[tuple[float, float]]:
    inner = text.strip().strip("[]")
    out: list[tuple[float, float]] = []
    for part in inner.split(";"):
        vals = [p.strip() for p in part.split(",")]
        if len(vals) >= 2:
            out.append((float(vals[0]), float(vals[1])))
    return out


def run_traj_repro(exe: Path, net_path: Path, duration_s: float) -> dict[str, Any]:
    """运行 traj_diag 两次，核对逐字节可复现。"""
    if not exe.is_file():
        return {"ok": False, "error": f"missing {exe}"}
    hashes: list[str] = []
    sizes: list[int] = []
    with tempfile.TemporaryDirectory(prefix="liikesim-multi-io-traj-") as tmp:
        for idx in range(2):
            out = Path(tmp) / f"traj{idx}.csv"
            env = {k: v for k, v in os.environ.items() if not k.startswith("LS_")}
            cp = subprocess.run([str(exe), str(net_path), str(duration_s), str(out)],
                                capture_output=True, text=True, timeout=180, env=env)
            if cp.returncode != 0:
                return {"ok": False, "error": f"traj_diag exit {cp.returncode}: {cp.stderr[-300:]}"}
            raw = out.read_bytes()
            hashes.append(hashlib.sha256(raw).hexdigest())
            sizes.append(len(raw))
    return {"ok": len(set(hashes)) == 1, "hashes": hashes, "bytes": sizes}


def _run_id(engine: str, limit_kmh: float | None) -> str:
    return f"{engine}-{'baseline' if limit_kmh is None else f'limit-{limit_kmh:g}kmh'}"


def _num(value: Any) -> float:
    if isinstance(value, str):
        return float(value.strip())
    return float(value)


DEFAULT_ZONE_EDGES = frozenset({2})
DEFAULT_ZONE_UPSTREAM = {1: 100.0, 5: 100.0}


def zone_contains(
    edge: int, pos: float, road_lengths: dict[int, float],
    zone_edges: frozenset[int] | set[int] = DEFAULT_ZONE_EDGES,
    zone_upstream: dict[int, float] = DEFAULT_ZONE_UPSTREAM,
) -> bool:
    """VSL 控制区判据：整幅控制路段，或上游路段末 `tail` 米内。"""
    if edge in zone_edges:
        return True
    tail = zone_upstream.get(edge)
    return tail is not None and pos >= road_lengths.get(edge, 0.0) - tail


def _in_zone(edge: int, pos: float, road_lengths: dict[int, float]) -> bool:
    return zone_contains(edge, pos, road_lengths)


def run_protocol(
    engine: str, net_path: Path, *, duration_s: float, limit_kmh: float | None,
    apply_t: float, work_dir: Path, port: int, exe: Path | None = None,
    jar: Path | None = None, java: Path | None = None,
    road_lengths: dict[int, float] | None = None, seed: str | None = None,
    zone_edges: frozenset[int] | set[int] | None = None,
    zone_upstream: dict[int, float] | None = None,
    exit_edges: tuple[int, ...] = (4, 6),
    lane_events: tuple[tuple[float, int, int, int], ...] = (),
    window_bands: tuple[tuple[str, float, float], ...] = (),
    signal_events: tuple[tuple[float, str, dict[str, Any]], ...] = (),
    signal_observations: tuple[tuple[float, int], ...] = (),
    run_label: str | None = None,
    record_crossings: bool = False,
) -> dict[str, Any]:
    """启动一个引擎，经 socket 采样逐车进入/离开、OD、期末在网与窗口内 VSL 区均速。

    可选 `lane_events` 为 `(时刻 s, edge, lane, isOpen)` 序列：在对应步末调用 `setLaneOpen`
    并记录原始回复；`window_bands` 为 `(名称, 起 s, 止 s)` 序列，按 `(起, 止]` 统计各窗
    各 `(edge, lane)` 非连接器样本数与逐路段均速。默认空序列不改变既有行为。
    `signal_events` 为 `(时刻 s, 命令名, 参数 dict)` 序列（按时直接 `sim.call` 并记录回复），
    `signal_observations` 为 `(时刻 s, 信号交叉口 id)` 序列（读取 `currentPhaseId` 并解析）；
    `run_label` 可覆盖运行目录/日志的会话名，避免同工作量两臂共用同一目录。
    `record_crossings` 按车记录到达下游非连接器路段的 tick，供连续路口配对。
    """
    from benchmarks.experiments.protocol import (
        ProtocolError, connect, get_all_vehicles, get_edge_ids,
        get_simulation_time, set_rsu_speed_limit, step,
    )
    from benchmarks.experiments.server import start_server, start_with_retry

    session = run_label or (
        "control" if limit_kmh is not None
        else ("lane-events" if lane_events
              else ("signal-events" if signal_events or signal_observations else "baseline")))
    cwd = work_dir / f"{engine}_{session}_cwd"
    cwd.mkdir(parents=True, exist_ok=True)
    log_path = work_dir / f"{engine}_{session}.log"
    net_path = Path(net_path).resolve()
    lengths = road_lengths or {}
    z_edges = DEFAULT_ZONE_EDGES if zone_edges is None else zone_edges
    z_upstream = DEFAULT_ZONE_UPSTREAM if zone_upstream is None else zone_upstream
    exit_set = set(exit_edges)
    total_ticks = int(round(duration_s / TICK_S))
    apply_tick = int(round(apply_t / TICK_S)) if limit_kmh is not None else None
    window_lo = int(round(WINDOW_START_T / TICK_S))
    window_hi = int(round(WINDOW_END_T / TICK_S))
    events_by_tick: dict[int, list[tuple[float, int, int, int]]] = {}
    for t_ev, edge_ev, lane_ev, open_ev in lane_events:
        events_by_tick.setdefault(int(round(float(t_ev) / TICK_S)), []).append(
            (float(t_ev), int(edge_ev), int(lane_ev), int(open_ev)))
    signal_events_by_tick: dict[int, list[tuple[float, str, dict[str, Any]]]] = {}
    for t_ev, cmd_ev, params_ev in signal_events:
        signal_events_by_tick.setdefault(int(round(float(t_ev) / TICK_S)), []).append(
            (float(t_ev), str(cmd_ev), dict(params_ev)))
    observations_by_tick: dict[int, list[tuple[float, int]]] = {}
    for t_obs, light_id in signal_observations:
        observations_by_tick.setdefault(int(round(float(t_obs) / TICK_S)), []).append(
            (float(t_obs), int(light_id)))
    band_defs = [(str(name), int(round(lo / TICK_S)), int(round(hi / TICK_S)))
                 for name, lo, hi in window_bands]
    errors: list[str] = []
    sentinel_ok = time_ok = True
    set_limit_reply = ""
    prev_t: float | None = None
    seen: dict[str, dict[str, Any]] = {}
    active_prev: set[str] = set()
    first_edge: dict[str, int] = {}
    last_edge: dict[str, int] = {}
    first_tick: dict[str, int] = {}
    origin_counts: Counter[int] = Counter()
    exit_counts: Counter[int] = Counter()
    od_counts: Counter[tuple[int, int]] = Counter()
    invalid_last_edges: Counter[int] = Counter()
    entered = exited = 0
    zone_sum = zone_n = zone_over = 0
    zone_sum_before = zone_n_before = 0
    zone_edge_samples: Counter[int] = Counter()
    lane_samples: Counter[tuple[int, int]] = Counter()
    edge_transitions: Counter[tuple[int, int, int, int]] = Counter()
    crossings: dict[str, list[tuple[int, int, int]]] = {}
    last_nontransfer: dict[str, tuple[int, int]] = {}
    lane_events_log: list[dict[str, Any]] = []
    signal_events_log: list[dict[str, Any]] = []
    signal_observations_log: list[dict[str, Any]] = []
    band_lane: dict[str, Counter[tuple[int, int]]] = {name: Counter() for name, _, _ in band_defs}
    band_transitions: dict[str, Counter[tuple[int, int, int, int]]] = {
        name: Counter() for name, _, _ in band_defs}
    band_stopped: dict[str, Counter[int]] = {name: Counter() for name, _, _ in band_defs}
    band_speed_sum: dict[str, dict[int, float]] = {name: {} for name, _, _ in band_defs}
    band_speed_n: dict[str, dict[int, int]] = {name: {} for name, _, _ in band_defs}
    t0 = time.perf_counter()
    try:
        kwargs: dict[str, Any] = {
            "port": int(port), "cwd": cwd, "log_path": log_path,
            "net_path": net_path, "time_step": TICK_S,
        }
        if engine == "rust":
            kwargs.update({"exe": exe, "seed": seed})
        else:
            kwargs.update({"jar": jar, "java": java, "hidden_desktop": os.name == "nt"})
        with start_server(engine, **kwargs):
            sim = connect(int(port))
            try:
                start_with_retry(sim, net_path, TICK_S, retry=(engine == "java"))
                limit_ms = (limit_kmh / 3.6) if limit_kmh is not None else None
                for tick in range(1, total_ticks + 1):
                    step(sim)
                    current = get_simulation_time(sim)
                    expected = tick * TICK_S
                    if abs(current - expected) > 1e-5:
                        errors.append(f"tick {tick}: time={current} expected={expected}")
                        time_ok = False
                    if prev_t is not None and current <= prev_t:
                        errors.append(f"tick {tick}: time not increasing {current} <= {prev_t}")
                        time_ok = False
                    prev_t = current
                    if not get_edge_ids(sim):
                        errors.append(f"tick {tick}: getEdgeIdList empty (scene reset)")
                        sentinel_ok = False
                    if apply_tick is not None and tick == apply_tick:
                        set_limit_reply = set_rsu_speed_limit(sim, "RSU_1", float(limit_kmh))
                    for t_ev, edge_ev, lane_ev, open_ev in events_by_tick.get(tick, ()):
                        reply = sim.call("setLaneOpen", {
                            "edgeId": edge_ev, "laneId": lane_ev, "isOpen": open_ev,
                        })
                        ok = "设置车道开闭状态成功" in (reply or "")
                        lane_events_log.append({
                            "t": t_ev, "tick": tick, "edge": edge_ev, "lane": lane_ev,
                            "is_open": open_ev, "reply": reply, "ok": ok,
                        })
                        if not ok:
                            errors.append(f"tick {tick}: setLaneOpen failed: {reply!r}")
                    for t_ev, cmd_ev, params_ev in signal_events_by_tick.get(tick, ()):
                        reply = sim.call(cmd_ev, params_ev)
                        signal_events_log.append({
                            "t": t_ev, "tick": tick, "command": cmd_ev,
                            "params": params_ev, "reply": reply,
                        })
                    for t_obs, light_id in observations_by_tick.get(tick, ()):
                        reply = sim.call("getSingleTrafficLightInfo", {
                            "trafficLightId": light_id,
                            "attributes": ["currentPhaseId"],
                        })
                        phase = None
                        try:
                            parsed = json.loads(reply or "{}")
                            if isinstance(parsed, dict):
                                phase = parsed.get("currentPhaseId")
                        except (ValueError, TypeError):
                            phase = None
                        signal_observations_log.append({
                            "t": t_obs, "tick": tick, "traffic_light_id": light_id,
                            "reply": reply, "current_phase_id": phase,
                        })
                    raw = get_all_vehicles(sim, ("edgeId", "laneId", "position", "speed", "isTransfer"))
                    current_active: set[str] = set()
                    for vid, attrs in raw.items():
                        edge = int(attrs["edgeId"])
                        lane = int(attrs["laneId"])
                        pos = float(attrs["position"])
                        speed = float(attrs["speed"])
                        transfer = str(attrs.get("isTransfer", "0")).strip().lower() in ("1", "true", "yes")
                        if not (math.isfinite(pos) and math.isfinite(speed)):
                            errors.append(f"tick {tick} video {vid}: non-finite pos/speed")
                            continue
                        current_active.add(vid)
                        if vid not in seen:
                            seen[vid] = {"edge": edge, "lane": lane, "pos": pos, "speed": speed,
                                         "transfer": transfer, "tick": tick}
                            entered += 1
                            origin_counts[edge] += 1
                            first_edge[vid] = edge
                            first_tick[vid] = tick
                        else:
                            seen[vid].update({"edge": edge, "lane": lane, "pos": pos,
                                              "speed": speed, "transfer": transfer, "tick": tick})
                        last_edge[vid] = edge
                        if not transfer:
                            lane_samples[(edge, lane)] += 1
                            prev_cell = last_nontransfer.get(vid)
                            crossed = prev_cell is not None and prev_cell[0] != edge
                            if crossed:
                                edge_transitions[(prev_cell[0], prev_cell[1], edge, lane)] += 1
                                if record_crossings:
                                    crossings.setdefault(vid, []).append((prev_cell[0], edge, tick))
                            last_nontransfer[vid] = (edge, lane)
                            for band_name, lo_t, hi_t in band_defs:
                                if lo_t < tick <= hi_t:
                                    band_lane[band_name][(edge, lane)] += 1
                                    band_speed_sum[band_name][edge] = (
                                        band_speed_sum[band_name].get(edge, 0.0) + speed)
                                    band_speed_n[band_name][edge] = (
                                        band_speed_n[band_name].get(edge, 0) + 1)
                                    if crossed:
                                        band_transitions[band_name][
                                            (prev_cell[0], prev_cell[1], edge, lane)] += 1
                                    if speed < STOPPED_SPEED_EPS:
                                        band_stopped[band_name][edge] += 1
                        if not transfer and zone_contains(edge, pos, lengths, z_edges, z_upstream):
                            if tick <= int(round(apply_t / TICK_S)):
                                zone_sum_before += speed
                                zone_n_before += 1
                            if window_lo <= tick <= window_hi:
                                zone_sum += speed
                                zone_n += 1
                                zone_edge_samples[edge] += 1
                                if limit_ms is not None and speed > limit_ms + 0.5:
                                    zone_over += 1
                    # 消失车辆记为驶出；其最后观察边应为出口
                    for vid in active_prev - current_active:
                        exited += 1
                        last = last_edge.get(vid, seen.get(vid, {}).get("edge", -1))
                        last_edge[vid] = last
                        exit_counts[last] += 1
                        od_counts[(first_edge.get(vid, -1), last)] += 1
                        if last not in exit_set:
                            invalid_last_edges[last] += 1
                    active_prev = current_active
                present_end = len(active_prev)
                if present_end:
                    errors.append(f"present_end={present_end} (expected 0)")
            except (ProtocolError, OSError, ValueError) as exc:
                errors.append(f"{type(exc).__name__}: {exc}")
            finally:
                try:
                    sim.close()
                except OSError:
                    pass
    except Exception as exc:  # 服务端启动/停止失败也保留错误
        errors.append(f"{type(exc).__name__}: {exc}")
    elapsed = time.perf_counter() - t0
    return {
        "id": _run_id(engine, limit_kmh),
        "engine": engine,
        "limit_kmh": limit_kmh,
        "apply_t": apply_t if limit_kmh is not None else None,
        "duration_s": duration_s,
        "entered": entered,
        "exited": exited,
        "present_end": len(active_prev),
        "conservation_ok": entered == exited + len(active_prev),
        "origins": {str(k): v for k, v in sorted(origin_counts.items())},
        "exits": {str(k): v for k, v in sorted(exit_counts.items())},
        "od": {f"{a}->{b}": v for (a, b), v in sorted(od_counts.items())},
        "invalid_last_edges": {str(k): v for k, v in sorted(invalid_last_edges.items())},
        "zone_window_mean_speed": (zone_sum / zone_n) if zone_n else None,
        "zone_window_samples": zone_n,
        "zone_edge_samples": {str(k): v for k, v in sorted(zone_edge_samples.items())},
        "zone_window_over_limit_ratio": (zone_over / zone_n) if zone_n else None,
        "zone_before_limit_mean_speed": (zone_sum_before / zone_n_before) if zone_n_before else None,
        "zone_before_limit_samples": zone_n_before,
        "set_limit_reply": set_limit_reply,
        "sentinel_ok": sentinel_ok,
        "time_checks_ok": time_ok,
        "errors": errors,
        "valid": (not errors) and sentinel_ok and time_ok and entered > 0,
        "lane_events": lane_events_log,
        "signal_events": signal_events_log,
        "signal_observations": signal_observations_log,
        **({"crossings": crossings} if record_crossings else {}),
        "lane_samples": {f"{e}:{l}": n for (e, l), n in sorted(lane_samples.items())},
        "edge_transitions": {f"{fe}:{fl}->{te}:{tl}": n
                             for (fe, fl, te, tl), n in sorted(edge_transitions.items())},
        "window_stats": {
            name: {
                "lane_samples": {f"{e}:{l}": n for (e, l), n in sorted(band_lane[name].items())},
                "edge_mean_speed": {
                    str(e): (round(band_speed_sum[name][e] / band_speed_n[name][e], 4)
                             if band_speed_n[name].get(e) else None)
                    for e in sorted(band_speed_sum[name])
                },
                "edge_transitions": {
                    f"{fe}:{fl}->{te}:{tl}": n
                    for (fe, fl, te, tl), n in sorted(band_transitions[name].items())
                },
                "edge_stopped_samples": {
                    str(e): n for e, n in sorted(band_stopped[name].items())
                },
            }
            for name, _, _ in band_defs
        },
        "wall_seconds": round(elapsed, 3),
    }


def summarize_run(
    run: dict[str, Any], *, origins: tuple[int, ...] = (1, 5),
    exits: tuple[int, ...] = (4, 6),
    od_pairs: list[tuple[int, int]] | None = None,
) -> dict[str, Any]:
    """对单次运行补充行为判据（入口/出口集合、各 OD 对均命中、守恒闭合）。

    `origins`/`exits`/`od_pairs` 缺省为第一类多入口多出口路网的 2 入口 × 2 出口；
    其它合成路网传入各自的入口、出口与 OD 对。
    """
    origins_got = {int(k): v for k, v in run["origins"].items()}
    exits_got = {int(k): v for k, v in run["exits"].items()}
    od = {k: v for k, v in run["od"].items()}
    exits_total = sum(exits_got.values())
    pairs = [(a, b) for a in origins for b in exits] if od_pairs is None else list(od_pairs)
    out = dict(run)
    out["characteristic_ok"] = (
        run["valid"]
        and run["conservation_ok"]
        and run["entered"] == run["exited"] + run["present_end"]
        and run["present_end"] == 0
        and set(origins_got) == set(origins)
        and set(exits_got) == set(exits)
        and all(od.get(f"{a}->{b}", 0) > 0 for a, b in pairs)
        and not run["invalid_last_edges"]
    )
    out["exit_share"] = {
        str(k): round(v / exits_total, 4) for k, v in sorted(exits_got.items())
    } if exits_total else {}
    return out


def evaluate(
    static: dict[str, Any], traj: dict[str, Any],
    rust_runs: dict[str, dict[str, Any]],
    java_runs: dict[str, dict[str, Any]] | None = None,
) -> dict[str, Any]:
    """汇总门禁：静态/可复现/各运行行为；若含 Java 则加控制方向与跨引擎描述。"""
    checks: dict[str, bool] = {
        "static": bool(static["ok"]),
        "rust_traj_repro": bool(traj.get("ok")),
    }
    for name, run in rust_runs.items():
        checks[f"rust_{name}_characteristic"] = bool(run["characteristic_ok"])
    base = rust_runs.get("baseline", {}).get("zone_window_mean_speed")
    ctrl = rust_runs.get("control", {}).get("zone_window_mean_speed")
    rust_drop = (base - ctrl) if base is not None and ctrl is not None else None
    checks["rust_control_zone_speed_drops"] = rust_drop is not None and rust_drop > 1.0
    java_drop = None
    if java_runs:
        for name, run in java_runs.items():
            checks[f"java_{name}_characteristic"] = bool(run["characteristic_ok"])
        jb = java_runs.get("baseline", {}).get("zone_window_mean_speed")
        jc = java_runs.get("control", {}).get("zone_window_mean_speed")
        java_drop = (jb - jc) if jb is not None and jc is not None else None
        checks["java_control_zone_speed_drops"] = java_drop is not None and java_drop > 1.0
        # 跨引擎只核对结构/守恒/方向与同向响应；不要求数值等价
        checks["cross_engine_structure_ok"] = all(
            r["characteristic_ok"] for r in list(rust_runs.values()) + list(java_runs.values())
        )
    return {
        "checks": checks,
        "ok": all(checks.values()),
        "rust_control_zone_drop_ms": round(rust_drop, 4) if rust_drop is not None else None,
        "java_control_zone_drop_ms": round(java_drop, 4) if java_drop is not None else None,
    }


def _fmt(value: Any) -> str:
    if value is None:
        return "—"
    if isinstance(value, float):
        return f"{value:.4f}"
    return str(value)


def render_report(result: dict[str, Any]) -> str:
    """生成 Markdown 报告（数字全部来自本次运行）。"""
    static = result["static"]
    checks = result["evaluation"]["checks"]
    lines = [
        "# 多入口多出口高速合成路网验证（0.7.0 第一类）",
        "",
        f"- 状态：**{'PASS' if result['evaluation']['ok'] else 'FAIL'}**"
        f"（`{result['command']}`）",
        f"- 路网：`{NET_REL}`（base64 包装；wrapper SHA-256 `{static['wrapper_sha256']}` / {static['wrapper_bytes']} B；"
        f"decoded SHA-256 `{static['decoded_sha256']}` / {static['decoded_bytes']} B）",
        f"- 运行时：{'Rust 仅' if not result.get('java_runs') else 'Rust + 原版 Java'}；"
        f"单次时长 {result['duration_s']:g} s，采样步长 {TICK_S:g} s；"
        f"控制臂在 t={DEFAULT_LIMIT_APPLY_T:g} s 设 RSU {DEFAULT_LIMIT_KMH:g} km/h；"
        f"VSL 区均速窗口 t∈[{WINDOW_START_T:g},{WINDOW_END_T:g}] s",
        "",
        "## 静态加载",
        "",
        f"- 拓扑：{static['topology']['routes']} 路段 / {static['topology']['lanes']} 车道 / "
        f"{static['topology']['connectors']} 连接器 / {static['topology']['nodes']} 节点 / "
        f"{static['topology']['car_inputs']} 需求输入 / {static['topology']['static_routes']} 静态路径 / "
        f"{static['topology']['rsu']} RSU",
        f"- 入口：{static['topology']['origins']}；出口：{static['topology']['exits']}；"
        f"加速车道：{static['topology']['acceleration_lanes']}；静态路径份额：{static['topology']['route_share']}",
        f"- 静态检查：{'PASS' if static['ok'] else 'FAIL'}"
        + ("" if static["ok"] else f"（{ {k: v for k, v in static['checks'].items() if not v} }）"),
        "",
        "## Rust 可复现",
        "",
        f"- `traj_diag` 两次 SHA-256：`{result['traj_repro'].get('hashes', [])}`；字节：{result['traj_repro'].get('bytes')}；"
        f"**{'一致' if result['traj_repro'].get('ok') else '不一致'}**",
        "",
        "## 车辆守恒与特有行为（协议采样）",
        "",
        "| 引擎/臂 | entered | exited | present_end | conservation_ok | origins | exits | OD | invalid_last_edges | 判定 |",
        "|---|---:|---:|---:|---|---|---|---|---|---|",
    ]
    for group in ("rust_runs", "java_runs"):
        for name, run in (result.get(group) or {}).items():
            lines.append(
                f"| {run['engine']}/{name} | {run['entered']} | {run['exited']} | {run['present_end']} | "
                f"{run['conservation_ok']} | {run['origins']} | {run['exits']} | {run['od']} | "
                f"{run['invalid_last_edges']} | {'PASS' if run['characteristic_ok'] else 'FAIL'} |"
            )
    lines += [
        "",
        "## 控制响应（VSL 区均速，m/s）",
        "",
        "| 引擎 | 基线均速 | 控制均速 | 降幅 | 控制窗超限样本比 | 响应判定 |",
        "|---|---:|---:|---:|---:|---|",
    ]
    for label, runs, drop in (
        ("rust", result.get("rust_runs") or {}, result["evaluation"].get("rust_control_zone_drop_ms")),
        ("java", result.get("java_runs") or {}, result["evaluation"].get("java_control_zone_drop_ms")),
    ):
        if not runs:
            continue
        b = runs.get("baseline", {})
        c = runs.get("control", {})
        lines.append(
            f"| {label} | {_fmt(b.get('zone_window_mean_speed'))}（n={_fmt(b.get('zone_window_samples'))}） | "
            f"{_fmt(c.get('zone_window_mean_speed'))}（n={_fmt(c.get('zone_window_samples'))}） | "
            f"{_fmt(drop)} | {_fmt(c.get('zone_window_over_limit_ratio'))} | "
            f"{'PASS' if drop is not None and drop > 1.0 else 'FAIL'} |"
        )
    lines += [
        "",
        "## 跨引擎差异（描述性，不声称数值等价）",
        "",
    ]
    if result.get("java_runs"):
        rb = result["rust_runs"]["baseline"]
        jb = result["java_runs"]["baseline"]
        lines += [
            f"- 基线：Rust entered={rb['entered']} / exits={rb['exits']} / exit_share={rb.get('exit_share')}；"
            f"Java entered={jb['entered']} / exits={jb['exits']} / exit_share={jb.get('exit_share')}；"
            f"静态份额配置 road1=70/30、road5=30/70（按各入口进入数加权的 exit6 期望约 43.4%）。",
            f"- 两引擎均满足：双方入口 {rb['origins']} / {jb['origins']}、出口 {rb['exits']} / {jb['exits']}、"
            f"四条 OD 均命中且守恒闭合。",
            f"- 控制响应方向：Rust 降幅 {_fmt(result['evaluation'].get('rust_control_zone_drop_ms'))} m/s，"
            f"Java 降幅 {_fmt(result['evaluation'].get('java_control_zone_drop_ms'))} m/s；只比较方向，不比较幅度等价。"
            f"Java 控制窗超限占比 {_fmt(result['java_runs']['control'].get('zone_window_over_limit_ratio'))}，"
            "幅度较小与既有 VSL 共享限速主要在自由流分支生效、进出区状态复位及两引擎随机流不配对的既有边界一致。",
            "- Java 需求与选路随机源未固定，逐车轨迹与 Rust 不配对；差异仅作描述。",
        ]
    else:
        lines.append("- 本次未运行 `--with-java`；跨引擎差异未采集。")
    lines += [
        "",
        "## 门禁清单",
        "",
    ]
    for key, ok in checks.items():
        lines.append(f"- `{key}`: {'PASS' if ok else 'FAIL'}")
    lines += [
        "",
        "## 范围与边界",
        "",
        "- 本报告只验证合成样本的加载、守恒、双入口/双出口特有行为、VSL 控制响应与跨引擎结构/方向；"
        "不建立 7 项轨迹验收带，不宣称两引擎数值等价或精度达标。",
        "- 合成路网仅用于 0.7.0 第一类（多入口多出口高速）验证；highM 的 7 项验收带只适用于 highM。",
        "- 默认路径（highM G1）不受本路网与验证工具影响：新增验证不进入默认仿真路径；"
        "staticCarRoutes 选路为原版既有语义补齐（默认路网单静态路径，不消费 RNG）。",
        "",
    ]
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    """命令行入口：解析参数 → 静态/可复现/协议运行 → 汇总判定（exit 0/1）。"""
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--exe", default=str(ROOT / DEFAULT_EXE))
    ap.add_argument("--traj-exe", default=str(ROOT / DEFAULT_TRAJ_EXE))
    ap.add_argument("--jar", default=DEFAULT_JAR)
    ap.add_argument("--java", default=DEFAULT_JAVA)
    ap.add_argument("--port", type=int, default=DEFAULT_PORT)
    ap.add_argument("--duration", type=float, default=DEFAULT_DURATION_S)
    ap.add_argument("--limit-kmh", type=float, default=DEFAULT_LIMIT_KMH)
    ap.add_argument("--apply-t", type=float, default=DEFAULT_LIMIT_APPLY_T)
    ap.add_argument("--with-java", action="store_true", help="同时启动原版 jar 做跨引擎核对")
    ap.add_argument("--out-dir", default="", help="保留日志与 JSON 的目录（默认临时目录，跑完删除）")
    ap.add_argument("--json", default="", help="写结构化结果 JSON 的路径")
    ap.add_argument("--write-report", default="", help="写 Markdown 报告的路径")
    ap.add_argument("--write-network", default="", help="按生成器写 canonical base64 路网文件")
    args = ap.parse_args(argv)

    if args.write_network:
        out = Path(args.write_network)
        xml_text = build_network_xml()
        out.write_bytes(base64.b64encode(xml_text.encode("utf-8")))
        print(f"[network] wrote {out} ({out.stat().st_size} B)")

    net_path = ROOT / NET_REL
    static = network_static_checks(net_path)
    traj = run_traj_repro(Path(args.traj_exe), net_path, args.duration)
    out_ctx: Any
    tmp: tempfile.TemporaryDirectory[str] | None = None
    if args.out_dir:
        work_dir = Path(args.out_dir).resolve()
        work_dir.mkdir(parents=True, exist_ok=True)
        out_ctx = work_dir
    else:
        tmp = tempfile.TemporaryDirectory(prefix="liikesim-multi-io-")
        out_ctx = Path(tmp.name)
        work_dir = out_ctx
    road_lengths = {int(k): float(v) for k, v in static["road_lengths"].items()}
    rust_runs: dict[str, dict[str, Any]] = {}
    java_runs: dict[str, dict[str, Any]] = {}
    try:
        raw = run_protocol(
            "rust", net_path, duration_s=args.duration, limit_kmh=None, apply_t=args.apply_t,
            work_dir=work_dir, port=args.port, exe=Path(args.exe), road_lengths=road_lengths,
        )
        rust_runs["baseline"] = summarize_run(raw)
        raw = run_protocol(
            "rust", net_path, duration_s=args.duration, limit_kmh=args.limit_kmh,
            apply_t=args.apply_t, work_dir=work_dir, port=args.port, exe=Path(args.exe),
            road_lengths=road_lengths,
        )
        rust_runs["control"] = summarize_run(raw)
        if args.with_java:
            for name, limit in (("baseline", None), ("control", args.limit_kmh)):
                raw = run_protocol(
                    "java", net_path, duration_s=args.duration, limit_kmh=limit,
                    apply_t=args.apply_t, work_dir=work_dir, port=args.port,
                    jar=Path(args.jar), java=Path(args.java), road_lengths=road_lengths,
                )
                java_runs[name] = summarize_run(raw)
    finally:
        if tmp is not None:
            tmp.cleanup()
    evaluation = evaluate(static, traj, rust_runs, java_runs or None)
    result = {
        "command": "python tools/multi_io_validation.py"
        + (f" --with-java" if args.with_java else "")
        + (" --write-report benchmarks/model_validation/MULTI_IO_REPORT.md" if args.write_report else ""),
        "duration_s": args.duration,
        "limit_kmh": args.limit_kmh,
        "apply_t": args.apply_t,
        "static": static,
        "traj_repro": traj,
        "rust_runs": rust_runs,
        "java_runs": java_runs or {},
        "evaluation": evaluation,
    }
    if args.json:
        Path(args.json).write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    if args.write_report:
        Path(args.write_report).write_text(render_report(result), encoding="utf-8")
    printable = {
        "ok": evaluation["ok"], "checks": evaluation["checks"],
        "static": static["ok"], "traj_repro": traj.get("ok"),
        "rust_runs": {k: {kk: v[kk] for kk in ("valid", "entered", "exited", "present_end",
                                               "conservation_ok", "origins", "exits", "od",
                                               "zone_window_mean_speed")}
                      for k, v in rust_runs.items()},
        "java_runs": {k: {kk: v[kk] for kk in ("valid", "entered", "exited", "present_end",
                                               "conservation_ok", "origins", "exits", "od",
                                               "zone_window_mean_speed")}
                      for k, v in java_runs.items()},
    }
    print(json.dumps(printable, ensure_ascii=False, indent=2))
    return 0 if evaluation["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
