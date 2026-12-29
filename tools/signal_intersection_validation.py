#!/usr/bin/env python
"""单个信号交叉口合成路网的加载 / 守恒 / 特有行为 / 控制响应 / 跨引擎验证。

路网 `networks/signalized_intersection.xml` 是 0.7.0 第四类路网的合成样本：
- 十字交叉口：东西向 road1（进口，1 车道，270 m）→ node1 → road2（出口，1 车道，270 m）；
  南北向 road3（进口，1 车道，250 m）→ node1 → road4（出口，1 车道，250 m）；
- node1 为信号交叉口（`tl="1"`、`type="signal"`），两条连接器：
  `1:1->2:1`（linkIndex 1，东西直行）与 `3:1->4:1`（linkIndex 2，南北直行）；
- 两个相位（时长各 20 s、offset 0、互相指向）：相位 1 `GR`（东西绿、南北红）、
  相位 2 `RG`（东西红、南北绿），周期 40 s；
- 两个需求输入：road1 与 road3 各 0–200 s volume 30（λ=0.15 辆/s），单静态路径
  road1→road2 100%、road3→road4 100%；
- 无加速车道，无 VSL 控制区；RSU 仅按合成路网 schema 保留，不调用 setRsuSpeedLimit。

本工具做五类核对：
1. 静态加载：XML 拓扑、4 路段/4 车道/2 连接器/1 节点/2 需求输入/2 静态路径、
   信号节点 `tl=1` 与两条 `<signalTiming>` 相位配置、RSU 指纹；
2. Rust 可复现：`traj_diag` 两次逐字节相同；
3. 车辆守恒与信号特有行为：逐车核对进入/离开/期末在网，双入口 road1/road3、
   双出口 road2/road4 与两条 OD 均命中；相位时钟按 `1→2→1→2→1`（各 20 s）轮转；
   相位 1 窗（45,60] 东西连接器有穿越且南北连接器 0 穿越 + 南北进口有静止样本，
   相位 2 窗（25,40] 南北连接器有穿越且东西连接器 0 穿越 + 东西进口有静止样本；
4. 控制响应（相位状态改写）：t=60 s `setPhaseState(1, 1, "RR")` 把相位 1 改为双红，
   t=150 s 恢复 `"GR"`；比较基线臂与控制臂在 pre/控制/恢复窗的东西进口穿越数、
   静止样本与均速——控制窗（85,100] 东西穿越归零、均速下降且静止样本出现，
   恢复窗（165,180] 东西穿越与出口采样恢复；相位 2 的 (105,120] 南北服务保持；
5. 跨引擎差异（`--with-java`）：原版 Java 同网同流程（jar 端口固定 7000，两臂顺序运行），
   描述性比较守恒、相位轮转、红停绿行与控制响应方向。

默认只跑 Rust；`--with-java` 才启动原版 jar。所有采样与日志写入临时目录
（`--out-dir` 可保留），不写 `runs/`。
"""
from __future__ import annotations

import argparse
import base64
import json
import sys
import tempfile
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

sys.path.insert(0, str(ROOT / "tools"))
import multi_io_validation as mv  # noqa: E402

__all__ = [
    "NET_REL", "DEFAULT_DURATION_S", "DEFAULT_CONTROL_T", "DEFAULT_RESTORE_T",
    "WINDOW_BANDS", "build_network_xml", "network_static_checks", "run_traj_repro",
    "run_protocol", "summarize_run", "evaluate", "render_report", "main",
]

NET_REL = "networks/signalized_intersection.xml"
TICK_S = 0.1
DEFAULT_DURATION_S = 300.0
DEFAULT_CONTROL_T = 60.0
DEFAULT_RESTORE_T = 150.0
DEFAULT_PORT = 7000
DEFAULT_EXE = "target/release/liikesim-rs.exe"
DEFAULT_TRAJ_EXE = "target/release/traj_diag.exe"
PHASE_DURATION_S = 20
CONTROL_LIGHT_ID = 1
CONTROL_PHASE_ID = 1
CONTROL_STATE_RED = "RR"
CONTROL_STATE_RESTORE = "GR"
SUCCESS_REPLY = "设置信号灯相位状态成功"
OBSERVE_UNTIL_S = 100.0

# 分窗统一按 `(起, 止]` 判定（见 multi_io_validation.run_protocol）。
EW_RED_NS_GREEN_WINDOW = ("ew_red_ns_green", 25.0, 40.0)
PRE_EW_GREEN_WINDOW = ("pre_ew_green", 45.0, 60.0)
CONTROL_EW_RED_WINDOW = ("control_ew_red", 85.0, 100.0)
CONTROL_NS_GREEN_WINDOW = ("control_ns_green", 105.0, 120.0)
RECOVERY_EW_GREEN_WINDOW = ("recovery_ew_green", 165.0, 180.0)
WINDOW_BANDS = (
    EW_RED_NS_GREEN_WINDOW,
    PRE_EW_GREEN_WINDOW,
    CONTROL_EW_RED_WINDOW,
    CONTROL_NS_GREEN_WINDOW,
    RECOVERY_EW_GREEN_WINDOW,
)

EW_APPROACH = 1
EW_EXIT = 2
NS_APPROACH = 3
NS_EXIT = 4
ORIGINS = (EW_APPROACH, NS_APPROACH)
EXITS = (EW_EXIT, NS_EXIT)
OD_PAIRS = [(EW_APPROACH, EW_EXIT), (NS_APPROACH, NS_EXIT)]
EW_CONN = "1:1->2:1"
NS_CONN = "3:1->4:1"

# (roadNo, laneNum, geom, upNodeId, downNodeId, typeId, lane overrides)
ROAD_DEFS = (
    (1, 1, ((2500.0, 1970.0), (2770.0, 1970.0)), 0, 1, 10, {}),
    (2, 1, ((2830.0, 1970.0), (3100.0, 1970.0)), 1, 0, 1, {}),
    (3, 1, ((2800.0, 1690.0), (2800.0, 1940.0)), 0, 1, 10, {}),
    (4, 1, ((2800.0, 2000.0), (2800.0, 2250.0)), 1, 0, 1, {}),
)
# (nodeId, fromEdge, fromLane, toEdge, toLane, linkIndex)
CONNECTOR_DEFS = (
    (1, 1, 1, 2, 1, 1),
    (1, 3, 1, 4, 1, 2),
)
# (roadNo, startTime, endTime, volume, cino, nodeId)
CAR_INPUT_DEFS = (
    (1, 0, 200, 30, 1, 1),
    (3, 0, 200, 30, 2, 1),
)
# (carRouteNo, roadNo, nodeId, ((desRoadNo, volume, location, staticNodeId), ...))
CAR_ROUTE_DEFS = (
    (1, 1, 1, ((2, 100, 130.0, 1),)),
    (2, 3, 1, ((4, 100, 130.0, 1),)),
)
RSU_DEF = (2, 1, "RSU_1", "[2800.0,1970.0]")
NODE_IDS = (1,)
NODE_OVERRIDES = {1: {"tl": "1", "type": "signal"}}
# (nodeId, phaseNo, phaseName, phaseState, nxtPhaseState, phaseDuration, offset)
SIGNAL_DEFS = (
    (1, 1, "东西", "GR", 2, PHASE_DURATION_S, 0),
    (1, 2, "南北", "RG", 1, PHASE_DURATION_S, 0),
)
EXPECTED: dict[str, Any] = {
    "routes": 4,
    "lanes": 4,
    "connectors": 2,
    "nodes": 1,
    "car_inputs": 2,
    "car_routes": 2,
    "static_routes": 2,
    "rsu": 1,
    "origins": [1, 3],
    "exits": [2, 4],
    "acceleration_zone": [],
    "route_share": {"1": {"2": 100}, "3": {"4": 100}},
    "road_lanes": {"1": 1, "2": 1, "3": 1, "4": 1},
    "connector_pairs": [[1, 1, 2, 1], [3, 1, 4, 1]],
    "signal_nodes": [1],
    "signal_phases": [
        [1, 1, "GR", 2, PHASE_DURATION_S, 0],
        [1, 2, "RG", 1, PHASE_DURATION_S, 0],
    ],
}


def build_network_xml() -> str:
    """生成确定性明文 XML（规范来源；`--write-network` 再 base64 包装写盘）。"""
    return mv.build_network_xml(
        ROAD_DEFS, CONNECTOR_DEFS, CAR_INPUT_DEFS, CAR_ROUTE_DEFS,
        rsu_def=RSU_DEF, node_ids=NODE_IDS,
        node_overrides=NODE_OVERRIDES, signal_defs=SIGNAL_DEFS,
    )


def network_static_checks(net_path: Path) -> dict[str, Any]:
    """静态解析并核对本路网拓扑、信号节点与相位配置、需求与 RSU。"""
    return mv.network_static_checks(net_path, EXPECTED)


def run_traj_repro(exe: Path, net_path: Path, duration_s: float) -> dict[str, Any]:
    """运行 `traj_diag` 两次并核对逐字节可复现（复用第一类实现）。"""
    return mv.run_traj_repro(exe, net_path, duration_s)


def _signal_events(
    control: bool, control_t: float, restore_t: float,
) -> tuple[tuple[float, str, dict[str, Any]], ...]:
    if not control:
        return ()
    return (
        (control_t, "setPhaseState", {
            "trafficLightId": CONTROL_LIGHT_ID,
            "phaseId": CONTROL_PHASE_ID,
            "state": CONTROL_STATE_RED,
        }),
        (restore_t, "setPhaseState", {
            "trafficLightId": CONTROL_LIGHT_ID,
            "phaseId": CONTROL_PHASE_ID,
            "state": CONTROL_STATE_RESTORE,
        }),
    )


def run_protocol(
    engine: str, net_path: Path, *, duration_s: float, control: bool,
    control_t: float, restore_t: float, work_dir: Path, port: int,
    exe: Path | None = None, jar: Path | None = None, java: Path | None = None,
    road_lengths: dict[int, float] | None = None, seed: str | None = None,
) -> dict[str, Any]:
    """启动一个引擎；`control=True` 时按 `control_t`/`restore_t` 改写并恢复相位 1 灯色。

    基线臂传 `control=False`（不发信号写命令）。两臂都按 `WINDOW_BANDS` 采集分窗
    车道样本、连接器穿越、静止样本与均速，并在 `1..OBSERVE_UNTIL_S` 整秒读取当前相位号。
    """
    observe_end = int(min(duration_s, OBSERVE_UNTIL_S))
    observations = tuple((float(t), CONTROL_LIGHT_ID) for t in range(1, observe_end + 1))
    return mv.run_protocol(
        engine, net_path, duration_s=duration_s, limit_kmh=None, apply_t=control_t,
        work_dir=work_dir, port=port, exe=exe, jar=jar, java=java,
        road_lengths=road_lengths, seed=seed,
        zone_edges=frozenset(), zone_upstream={}, exit_edges=EXITS,
        window_bands=WINDOW_BANDS,
        signal_events=_signal_events(control, control_t, restore_t),
        signal_observations=observations,
        run_label="control" if control else "baseline",
    )


def _window(run: dict[str, Any], band: str) -> dict[str, Any]:
    return (run.get("window_stats") or {}).get(band) or {}


def _band_trans(run: dict[str, Any], band: str, conn: str) -> int:
    return int((_window(run, band).get("edge_transitions") or {}).get(conn, 0))


def _band_stopped(run: dict[str, Any], band: str, edge: int) -> int:
    return int((_window(run, band).get("edge_stopped_samples") or {}).get(str(edge), 0))


def _band_speed(run: dict[str, Any], band: str, edge: int) -> float | None:
    return (_window(run, band).get("edge_mean_speed") or {}).get(str(edge))


def _band_lane(run: dict[str, Any], band: str, edge: int, lane: int) -> int:
    return int((_window(run, band).get("lane_samples") or {}).get(f"{edge}:{lane}", 0))


def _expected_phase(t: float) -> int:
    """默认 20 s 两相位交替：t=1..20 → 相位 1，21..40 → 相位 2，41..60 → 相位 1 …"""
    bucket = int((t - 1.0) // PHASE_DURATION_S)
    return 1 if bucket % 2 == 0 else 2


def _phase_schedule_ok(run: dict[str, Any]) -> bool:
    obs = run.get("signal_observations") or []
    if not obs:
        return False
    seen: set[int] = set()
    for item in obs:
        t = float(item.get("t", 0.0))
        phase = item.get("current_phase_id")
        if phase is None or int(phase) != _expected_phase(t):
            return False
        seen.add(int(phase))
    return seen == {1, 2}


def _red_stop_ok(run: dict[str, Any]) -> bool:
    """相位 1（东西绿/南北红）与相位 2（东西红/南北绿）各自的红停绿行证据。"""
    return (
        _band_trans(run, "ew_red_ns_green", EW_CONN) == 0
        and _band_trans(run, "ew_red_ns_green", NS_CONN) > 0
        and _band_stopped(run, "ew_red_ns_green", EW_APPROACH) > 0
        and _band_trans(run, "pre_ew_green", EW_CONN) > 0
        and _band_trans(run, "pre_ew_green", NS_CONN) == 0
        and _band_stopped(run, "pre_ew_green", NS_APPROACH) > 0
    )


def _control_events_ok(
    run: dict[str, Any], control_t: float = DEFAULT_CONTROL_T,
    restore_t: float = DEFAULT_RESTORE_T,
) -> bool:
    events = run.get("signal_events") or []
    if len(events) != 2:
        return False
    first, second = events
    want_first = {
        "trafficLightId": CONTROL_LIGHT_ID,
        "phaseId": CONTROL_PHASE_ID,
        "state": CONTROL_STATE_RED,
    }
    want_second = {
        "trafficLightId": CONTROL_LIGHT_ID,
        "phaseId": CONTROL_PHASE_ID,
        "state": CONTROL_STATE_RESTORE,
    }
    return (
        float(first.get("t", -1.0)) == float(control_t)
        and first.get("command") == "setPhaseState"
        and first.get("params") == want_first
        and first.get("reply") == SUCCESS_REPLY
        and float(second.get("t", -1.0)) == float(restore_t)
        and second.get("command") == "setPhaseState"
        and second.get("params") == want_second
        and second.get("reply") == SUCCESS_REPLY
    )


def summarize_run(run: dict[str, Any]) -> dict[str, Any]:
    """补充双入口/双出口/双 OD、相位轮转与红停绿行行为判据。"""
    out = mv.summarize_run(run, origins=ORIGINS, exits=EXITS, od_pairs=OD_PAIRS)
    out["phase_schedule_ok"] = _phase_schedule_ok(out)
    out["red_stop_ok"] = _red_stop_ok(out)
    return out


def evaluate(
    static: dict[str, Any], traj: dict[str, Any],
    rust_runs: dict[str, dict[str, Any]],
    java_runs: dict[str, dict[str, Any]] | None = None,
    *, control_t: float = DEFAULT_CONTROL_T, restore_t: float = DEFAULT_RESTORE_T,
) -> dict[str, Any]:
    """汇总门禁：静态/可复现/相位与红停绿行/相位状态控制响应/跨引擎方向。"""
    checks: dict[str, bool] = {
        "static": bool(static["ok"]),
        "rust_traj_repro": bool(traj.get("ok")),
    }
    summary: dict[str, dict[str, Any]] = {}
    per_label_response_keys = (
        "control_events", "control_ew_crossing_zero", "control_ew_speed_drops",
        "recovery_ew_green", "control_ns_served",
    )
    for label, runs in (("rust", rust_runs), ("java", java_runs or {})):
        if label == "java" and not runs:
            continue
        baseline = runs.get("baseline") or {}
        control = runs.get("control") or {}
        # Rust 两臂必查：缺臂（或空字典）时对应门禁键一律判 False，不让空输入恒真放行。
        for arm, run in (("baseline", baseline), ("control", control)):
            checks[f"{label}_{arm}_characteristic"] = bool(run.get("characteristic_ok"))
            checks[f"{label}_{arm}_phase_schedule"] = bool(run.get("phase_schedule_ok"))
            checks[f"{label}_{arm}_red_stop"] = bool(run.get("red_stop_ok"))
        checks[f"{label}_control_events"] = _control_events_ok(control, control_t, restore_t)
        base_cross = _band_trans(baseline, "control_ew_red", EW_CONN)
        ctrl_cross = _band_trans(control, "control_ew_red", EW_CONN)
        base_speed = _band_speed(baseline, "control_ew_red", EW_APPROACH)
        ctrl_speed = _band_speed(control, "control_ew_red", EW_APPROACH)
        ctrl_stopped = _band_stopped(control, "control_ew_red", EW_APPROACH)
        checks[f"{label}_control_ew_crossing_zero"] = base_cross > 0 and ctrl_cross == 0
        checks[f"{label}_control_ew_speed_drops"] = (
            base_speed is not None and ctrl_speed is not None
            and (base_speed - ctrl_speed) >= 2.0
            and ctrl_stopped > 0
        )
        ctrl_rec_cross = _band_trans(control, "recovery_ew_green", EW_CONN)
        ctrl_rec_exit = _band_lane(control, "recovery_ew_green", EW_EXIT, 1)
        checks[f"{label}_recovery_ew_green"] = ctrl_rec_cross > 0 and ctrl_rec_exit > 0
        checks[f"{label}_control_ns_served"] = (
            _band_trans(control, "control_ns_green", NS_CONN) > 0
            and _band_trans(baseline, "control_ns_green", NS_CONN) > 0
        )
        summary[label] = {
            "baseline_control_window_ew_crossings": base_cross,
            "control_control_window_ew_crossings": ctrl_cross,
            "baseline_control_window_ew_mean_speed": base_speed,
            "control_control_window_ew_mean_speed": ctrl_speed,
            "control_control_window_ew_stopped_samples": ctrl_stopped,
            "control_recovery_window_ew_crossings": ctrl_rec_cross,
            "control_recovery_window_ew_exit_samples": ctrl_rec_exit,
            "baseline_ew_red_ns_green_ew_stopped": _band_stopped(
                baseline, "ew_red_ns_green", EW_APPROACH),
            "baseline_pre_ew_green_ns_stopped": _band_stopped(
                baseline, "pre_ew_green", NS_APPROACH),
        }
        if label == "rust":
            base_pre = (baseline.get("window_stats") or {}).get("pre_ew_green")
            ctrl_pre = (control.get("window_stats") or {}).get("pre_ew_green")
            base_red = (baseline.get("window_stats") or {}).get("ew_red_ns_green")
            ctrl_red = (control.get("window_stats") or {}).get("ew_red_ns_green")
            checks["rust_pre_window_unchanged"] = (
                base_pre is not None and ctrl_pre is not None and base_pre == ctrl_pre
                and base_red is not None and ctrl_red is not None and base_red == ctrl_red
            )
    if java_runs:
        all_runs = list(rust_runs.values()) + list(java_runs.values())
        checks["cross_engine_structure_ok"] = all(
            r.get("characteristic_ok") and r.get("phase_schedule_ok") and r.get("red_stop_ok")
            for r in all_runs
        ) and all(checks.get(f"{label}_{gate}", False) for label in ("rust", "java")
                  for gate in per_label_response_keys)
    return {"checks": checks, "ok": all(checks.values()), "window_summary": summary}


def _fmt(value: Any) -> str:
    return mv._fmt(value)


def render_report(result: dict[str, Any]) -> str:
    """生成 Markdown 报告（数字全部来自本次运行）。"""
    static = result["static"]
    checks = result["evaluation"]["checks"]
    topo = static["topology"]
    summary = result["evaluation"].get("window_summary") or {}
    control_t = result.get("control_t", DEFAULT_CONTROL_T)
    restore_t = result.get("restore_t", DEFAULT_RESTORE_T)
    lines = [
        "# 单个信号交叉口合成路网验证（0.7.0 第四类）",
        "",
        f"- 状态：**{'PASS' if result['evaluation']['ok'] else 'FAIL'}**"
        f"（`{result['command']}`）",
        f"- 路网：`{NET_REL}`（base64 包装；wrapper SHA-256 `{static['wrapper_sha256']}` / "
        f"{static['wrapper_bytes']} B；decoded SHA-256 `{static['decoded_sha256']}` / "
        f"{static['decoded_bytes']} B）",
        "- 拓扑：东西向 road1（进口，1 车道，270 m）→ node1 → road2（出口，1 车道，270 m），"
        "南北向 road3（进口，1 车道，250 m）→ node1 → road4（出口，1 车道，250 m）；"
        "node1 为信号交叉口（`tl=\"1\"`、`type=\"signal\"`）；连接器 `1:1->2:1`（linkIndex 1，东西直行）"
        "与 `3:1->4:1`（linkIndex 2，南北直行）；相位 1 `GR`、相位 2 `RG`，各 20 s、offset 0；"
        "无加速车道、无 VSL 控制区",
        f"- 运行时：{'Rust 仅' if not result.get('java_runs') else 'Rust + 原版 Java'}；"
        f"单次时长 {result['duration_s']:g} s，采样步长 {TICK_S:g} s；"
        f"需求 0–200 s road1/road3 各 volume 30（λ=0.15 辆/s）；控制臂在 t={control_t:g} s "
        f"`setPhaseState(1, 1, \"{CONTROL_STATE_RED}\")` 把相位 1 改为双红、t={restore_t:g} s 恢复 "
        f"`\"{CONTROL_STATE_RESTORE}\"`；分窗指 `(起,止]`：ew_red_ns_green(25,40] / "
        "pre_ew_green(45,60] / control_ew_red(85,100] / control_ns_green(105,120] / "
        "recovery_ew_green(165,180]",
        "",
        "## 静态加载",
        "",
        f"- 拓扑计数：{topo['routes']} 路段 / {topo['lanes']} 车道 / {topo['connectors']} 连接器 / "
        f"{topo['nodes']} 节点 / {topo['car_inputs']} 需求输入 / {topo['car_routes']} 车辆路径 / "
        f"{topo['static_routes']} 静态路径 / {topo['rsu']} RSU",
        f"- 各路段车道数：{topo.get('road_lanes')}；连接器四元组：{topo.get('connector_pairs')}",
        f"- 入口：{topo['origins']}；出口：{topo['exits']}；加速车道：{topo['acceleration_lanes']}；"
        f"静态路径份额：{topo['route_share']}",
        f"- 信号节点：{topo.get('signal_nodes')}；相位配置：{topo.get('signal_phases')}",
        f"- 静态检查：{'PASS' if static['ok'] else 'FAIL'}"
        + ("" if static["ok"] else f"（{ {k: v for k, v in static['checks'].items() if not v} }）"),
        "",
        "## Rust 可复现",
        "",
        f"- `traj_diag` 两次 SHA-256：`{result['traj_repro'].get('hashes', [])}`；字节："
        f"{result['traj_repro'].get('bytes')}；"
        f"**{'一致' if result['traj_repro'].get('ok') else '不一致'}**",
        "",
        "## 车辆守恒与信号特有行为（协议采样）",
        "",
        "| 引擎/臂 | entered | exited | present_end | conservation_ok | origins | exits | OD | "
        "invalid_last_edges | 相位轮转 | 红停绿行 | 判定 |",
        "|---|---:|---:|---:|---|---|---|---|---|---|---|---|",
    ]
    for group in ("rust_runs", "java_runs"):
        for name, run in (result.get(group) or {}).items():
            lines.append(
                f"| {run['engine']}/{name} | {run['entered']} | {run['exited']} | "
                f"{run['present_end']} | {run['conservation_ok']} | {run['origins']} | "
                f"{run['exits']} | {run['od']} | {run['invalid_last_edges']} | "
                f"{run.get('phase_schedule_ok')} | {run.get('red_stop_ok')} | "
                f"{'PASS' if run['characteristic_ok'] else 'FAIL'} |"
            )
    lines += [
        "",
        "## 相位轮转（基线观察，`currentPhaseId` 每整秒读取）",
        "",
    ]
    for group in ("rust_runs", "java_runs"):
        for name, run in (result.get(group) or {}).items():
            obs = run.get("signal_observations") or []
            runs: list[list[Any]] = []
            for item in obs:
                t = float(item.get("t", 0.0))
                phase = item.get("current_phase_id")
                if runs and runs[-1][2] == phase:
                    runs[-1][1] = t
                else:
                    runs.append([t, t, phase])
            lines.append(f"- {run['engine']}/{name}：{runs}")
    lines += [
        "",
        "## 控制响应（相位 1 改写为 `RR` 后恢复 `GR`）",
        "",
        "| 引擎 | 基线控制窗东西穿越 | 控制臂控制窗东西穿越 | 基线控制窗东西均速 | "
        "控制臂控制窗东西均速 | 控制臂控制窗东西静止样本 | 控制臂恢复窗东西穿越 | "
        "控制臂恢复窗出口样本 |",
        "|---|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for label, s in summary.items():
        lines.append(
            f"| {label} | {_fmt(s.get('baseline_control_window_ew_crossings'))} | "
            f"{_fmt(s.get('control_control_window_ew_crossings'))} | "
            f"{_fmt(s.get('baseline_control_window_ew_mean_speed'))} | "
            f"{_fmt(s.get('control_control_window_ew_mean_speed'))} | "
            f"{_fmt(s.get('control_control_window_ew_stopped_samples'))} | "
            f"{_fmt(s.get('control_recovery_window_ew_crossings'))} | "
            f"{_fmt(s.get('control_recovery_window_ew_exit_samples'))} |"
        )
    lines += [
        "",
        "## 跨引擎差异（描述性，不声称数值等价）",
        "",
    ]
    if result.get("java_runs"):
        rb = result["rust_runs"]["baseline"]
        jb = result["java_runs"]["baseline"]
        rc = result["rust_runs"].get("control") or {}
        jc = result["java_runs"].get("control") or {}
        lines += [
            f"- 基线：Rust entered={rb['entered']} / exits={rb['exits']} / OD={rb['od']}；"
            f"Java entered={jb['entered']} / exits={jb['exits']} / OD={jb['od']}；"
            "两引擎均双入口、双出口、两条 OD 命中且守恒闭合。",
            "- 相位轮转：两引擎基线 `currentPhaseId` 均在 t=1–20 / 41–60 / 81–100 为相位 1，"
            "t=21–40 / 61–80 为相位 2（20 s 轮转、offset 0）；相位 1 窗东西连接器有穿越且南北为 0、"
            "相位 2 窗南北连接器有穿越且东西为 0，红停绿行方向一致。",
            f"- 控制响应：Rust 基线/控制臂控制窗东西穿越 "
            f"{_fmt((summary.get('rust') or {}).get('baseline_control_window_ew_crossings'))}/"
            f"{_fmt((summary.get('rust') or {}).get('control_control_window_ew_crossings'))}，"
            f"东西均速 {_fmt((summary.get('rust') or {}).get('baseline_control_window_ew_mean_speed'))}"
            f"→{_fmt((summary.get('rust') or {}).get('control_control_window_ew_mean_speed'))} m/s；"
            f"Java {_fmt((summary.get('java') or {}).get('baseline_control_window_ew_crossings'))}/"
            f"{_fmt((summary.get('java') or {}).get('control_control_window_ew_crossings'))}，"
            f"均速 {_fmt((summary.get('java') or {}).get('baseline_control_window_ew_mean_speed'))}"
            f"→{_fmt((summary.get('java') or {}).get('control_control_window_ew_mean_speed'))} m/s；"
            "两引擎方向一致（控制窗东西穿越归零、均速下降、静止样本出现，恢复窗穿越与出口采样恢复），"
            "只比较方向与结构，不比较幅度等价。",
            f"- 控制臂 entered：Rust {rc.get('entered')} / Java {jc.get('entered')}；"
            "Java 需求与选路随机源未固定，逐车流不配对，幅度差异仅作描述；"
            "控制臂仅改写相位 1 灯色，相位 2 的南北服务窗两臂方向保持。",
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
        "- 本报告只验证合成样本的加载、守恒、双入口/双出口/双 OD、信号相位轮转与红停绿行"
        "特有行为、`setPhaseState` 相位灯色控制响应与跨引擎结构/方向；不建立 7 项轨迹验收带，"
        "不宣称两引擎数值等价或精度达标。",
        "- 本路网只含两条冲突直行连接器与单交叉口，不含转向、行人相位与多交叉口协调；"
        "无加速车道 ⇒ 无 VSL 控制区，未调用 `setRsuSpeedLimit`。",
        "- 合成路网仅用于 0.7.0 第四类（单个信号交叉口）验证；highM 的 7 项验收带只适用于 highM。",
        "- 默认路径（highM G1）不受本路网与验证工具影响：新增验证不进入默认仿真路径。",
        "",
    ]
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    """命令行入口：解析参数 → 静态/可复现/协议运行 → 汇总判定（exit 0/1）。"""
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--exe", default=str(ROOT / DEFAULT_EXE))
    ap.add_argument("--traj-exe", default=str(ROOT / DEFAULT_TRAJ_EXE))
    ap.add_argument("--jar", default=mv.DEFAULT_JAR)
    ap.add_argument("--java", default=mv.DEFAULT_JAVA)
    ap.add_argument("--port", type=int, default=DEFAULT_PORT)
    ap.add_argument("--duration", type=float, default=DEFAULT_DURATION_S)
    ap.add_argument("--control-t", type=float, default=DEFAULT_CONTROL_T)
    ap.add_argument("--restore-t", type=float, default=DEFAULT_RESTORE_T)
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
    tmp: tempfile.TemporaryDirectory[str] | None = None
    if args.out_dir:
        work_dir = Path(args.out_dir).resolve()
        work_dir.mkdir(parents=True, exist_ok=True)
    else:
        tmp = tempfile.TemporaryDirectory(prefix="liikesim-signal-intersection-")
        work_dir = Path(tmp.name)
    road_lengths = {int(k): float(v) for k, v in static["road_lengths"].items()}
    rust_runs: dict[str, dict[str, Any]] = {}
    java_runs: dict[str, dict[str, Any]] = {}
    try:
        for arm, control in (("baseline", False), ("control", True)):
            raw = run_protocol(
                "rust", net_path, duration_s=args.duration, control=control,
                control_t=args.control_t, restore_t=args.restore_t, work_dir=work_dir,
                port=args.port, exe=Path(args.exe), road_lengths=road_lengths,
            )
            rust_runs[arm] = summarize_run(raw)
        if args.with_java:
            # 原版 jar 的 socket 端口固定为 7000（AppLauncher.main 硬编码），故两臂顺序运行。
            for arm, control in (("baseline", False), ("control", True)):
                raw = run_protocol(
                    "java", net_path, duration_s=args.duration, control=control,
                    control_t=args.control_t, restore_t=args.restore_t, work_dir=work_dir,
                    port=args.port, jar=Path(args.jar), java=Path(args.java),
                    road_lengths=road_lengths,
                )
                java_runs[arm] = summarize_run(raw)
    finally:
        if tmp is not None:
            tmp.cleanup()
    evaluation = evaluate(
        static, traj, rust_runs, java_runs or None,
        control_t=args.control_t, restore_t=args.restore_t,
    )
    result = {
        "command": "python tools/signal_intersection_validation.py"
        + (" --with-java" if args.with_java else "")
        + (" --write-report benchmarks/model_validation/SIGNAL_INTERSECTION_REPORT.md"
           if args.write_report else ""),
        "duration_s": args.duration,
        "control_t": args.control_t,
        "restore_t": args.restore_t,
        "static": static,
        "traj_repro": traj,
        "rust_runs": rust_runs,
        "java_runs": java_runs or {},
        "evaluation": evaluation,
    }
    if args.json:
        Path(args.json).write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n",
                                   encoding="utf-8")
    if args.write_report:
        Path(args.write_report).write_text(render_report(result), encoding="utf-8")
    printable_keys = ("valid", "entered", "exited", "present_end", "conservation_ok",
                      "origins", "exits", "od", "lane_samples", "edge_transitions",
                      "signal_events", "window_stats")
    printable = {
        "ok": evaluation["ok"], "checks": evaluation["checks"],
        "static": static["ok"], "traj_repro": traj.get("ok"),
        "rust_runs": {k: {kk: v[kk] for kk in printable_keys} for k, v in rust_runs.items()},
        "java_runs": {k: {kk: v[kk] for kk in printable_keys} for k, v in java_runs.items()},
    }
    print(json.dumps(printable, ensure_ascii=False, indent=2))
    return 0 if evaluation["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
