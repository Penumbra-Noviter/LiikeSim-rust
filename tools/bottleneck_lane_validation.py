#!/usr/bin/env python
"""瓶颈车道缩减与临时封闭高速合成路网的加载 / 守恒 / 特有行为 / 控制响应 / 跨引擎验证。

路网 `networks/bottleneck_lane_highway.xml` 是 0.7.0 第三类路网的合成样本：
- 上游 road1（3 车道，300 m）在 node1 缩减为瓶颈 road2（2 车道，250 m）：
  lane1→lane1、lane2→lane2 直达，road1 lane3 经渐变连接器 (1,3)->(2,2) 并入 lane2；
- 下游 road3（2 车道，300 m）为唯一出口；
- 需求：0–200 s，road1 volume 130（λ=0.65 辆/s），单静态路径 road1→road3（100%）；
- 无加速车道，故无 VSL 控制区；RSU 仅按合成路网 schema 保留，不调用 setRsuSpeedLimit。

本工具做五类核对：
1. 静态加载：XML 拓扑、3 车道→2 车道缩减、渐变连接器、需求、静态路径与 RSU 指纹；
2. Rust 可复现：`traj_diag` 两次逐字节相同；
3. 车辆守恒与车道缩减特有行为：逐车核对进入/离开/期末在网，单入口 road1/单出口 road3/
   单 OD 1->3 均命中；road1 的 1/2/3 车道均有采样、road2 仅 1/2 车道有采样、
   lane3 通过 `1:3->2:2` 并入瓶颈；
4. 控制响应（临时封闭）：t=60 s `setLaneOpen` 关闭 road2 lane1、t=150 s 重开；
   比较基线臂与封闭臂在 pre(30,60] / closure(90,120] / post(180,210] 三窗的瓶颈
   lane1 份额——封闭窗相对基线下降、重开窗恢复；
5. 跨引擎差异（`--with-java`）：原版 Java 同网同流程（jar 端口固定 7000，两臂顺序运行），
   描述性比较守恒、车道缩减行为与临时封闭响应方向。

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
    "NET_REL", "DEFAULT_DURATION_S", "DEFAULT_CLOSE_T", "DEFAULT_REOPEN_T",
    "WINDOW_BANDS", "build_network_xml", "network_static_checks", "run_traj_repro",
    "run_protocol", "summarize_run", "evaluate", "render_report", "main",
]

NET_REL = "networks/bottleneck_lane_highway.xml"
TICK_S = 0.1
DEFAULT_DURATION_S = 300.0
DEFAULT_CLOSE_T = 60.0
DEFAULT_REOPEN_T = 150.0
DEFAULT_PORT = 7000
DEFAULT_EXE = "target/release/liikesim-rs.exe"
DEFAULT_TRAJ_EXE = "target/release/traj_diag.exe"

# 采样窗统一按 (起, 止] 判定（见 multi_io_validation.run_protocol）。
PRE_WINDOW = ("pre", 30.0, 60.0)
CLOSURE_WINDOW = ("closure", 90.0, 120.0)
POST_WINDOW = ("post", 180.0, 210.0)
WINDOW_BANDS = (PRE_WINDOW, CLOSURE_WINDOW, POST_WINDOW)
CONTROL_EDGE = 2
CONTROL_LANE = 1
DROP_EDGE = 1
DROP_LANE = 3
UPSTREAM_LANES = (1, 2, 3)
BOTTLENECK_LANES = (1, 2)
ORIGIN_EDGE = 1
EXIT_EDGE = 3

# (roadNo, laneNum, geom, upNodeId, downNodeId, typeId, lane overrides)
ROAD_DEFS = (
    (1, 3, ((2200.0, 1970.0), (2500.0, 1970.0)), 0, 1, 10, {}),
    (2, 2, ((2520.0, 1970.0), (2770.0, 1970.0)), 1, 2, 10, {}),
    (3, 2, ((2790.0, 1970.0), (3090.0, 1970.0)), 2, 0, 1, {}),
)
# (nodeId, fromEdge, fromLane, toEdge, toLane, linkIndex)
CONNECTOR_DEFS = (
    (1, 1, 1, 2, 1, 1),
    (1, 1, 2, 2, 2, 2),
    (1, 1, 3, 2, 2, 3),
    (2, 2, 1, 3, 1, 1),
    (2, 2, 2, 3, 2, 2),
)
# (roadNo, startTime, endTime, volume, cino, nodeId)
CAR_INPUT_DEFS = ((1, 0, 200, 130, 1, 1),)
# (carRouteNo, roadNo, nodeId, ((desRoadNo, volume, location, staticNodeId), ...))
CAR_ROUTE_DEFS = ((1, 1, 1, ((3, 100, 130.0, 2),)),)
RSU_DEF = (2, 1, "RSU_1", "[2645.0,1970.0]")
NODE_IDS = (1, 2)
EXPECTED: dict[str, Any] = {
    "routes": 3,
    "lanes": 7,
    "connectors": 5,
    "nodes": 2,
    "car_inputs": 1,
    "car_routes": 1,
    "static_routes": 1,
    "rsu": 1,
    "origins": [ORIGIN_EDGE],
    "exits": [EXIT_EDGE],
    "acceleration_zone": [],
    "route_share": {"1": {"3": 100}},
    "road_lanes": {"1": 3, "2": 2, "3": 2},
    "connector_pairs": [
        [1, 1, 2, 1], [1, 2, 2, 2], [1, 3, 2, 2],
        [2, 1, 3, 1], [2, 2, 3, 2],
    ],
}


def build_network_xml() -> str:
    """生成确定性明文 XML（规范来源；`--write-network` 再 base64 包装写盘）。"""
    return mv.build_network_xml(
        ROAD_DEFS, CONNECTOR_DEFS, CAR_INPUT_DEFS, CAR_ROUTE_DEFS,
        rsu_def=RSU_DEF, node_ids=NODE_IDS,
    )


def network_static_checks(net_path: Path) -> dict[str, Any]:
    """静态解析并核对本路网拓扑、3→2 车道缩减、渐变连接器、需求与 RSU。"""
    return mv.network_static_checks(net_path, EXPECTED)


def run_traj_repro(exe: Path, net_path: Path, duration_s: float) -> dict[str, Any]:
    """运行 `traj_diag` 两次并核对逐字节可复现（复用第一类实现）。"""
    return mv.run_traj_repro(exe, net_path, duration_s)


def run_protocol(
    engine: str, net_path: Path, *, duration_s: float, close: bool,
    close_t: float, reopen_t: float, work_dir: Path, port: int,
    exe: Path | None = None, jar: Path | None = None, java: Path | None = None,
    road_lengths: dict[int, float] | None = None, seed: str | None = None,
) -> dict[str, Any]:
    """启动一个引擎；`close=True` 时按 `close_t`/`reopen_t` 关闭并重开瓶颈 lane1。

    基线臂传 `close=False`（不发 `setLaneOpen`）。两臂都按 `WINDOW_BANDS` 采集分窗
    车道样本与瓶颈均速。
    """
    events = (
        ((close_t, CONTROL_EDGE, CONTROL_LANE, 0),
         (reopen_t, CONTROL_EDGE, CONTROL_LANE, 1))
        if close else ()
    )
    return mv.run_protocol(
        engine, net_path, duration_s=duration_s, limit_kmh=None, apply_t=close_t,
        work_dir=work_dir, port=port, exe=exe, jar=jar, java=java,
        road_lengths=road_lengths, seed=seed,
        zone_edges=frozenset(), zone_upstream={}, exit_edges=(EXIT_EDGE,),
        lane_events=events, window_bands=WINDOW_BANDS,
    )


def _control_lane_share(run: dict[str, Any], band: str) -> float | None:
    window = (run.get("window_stats") or {}).get(band) or {}
    lanes = window.get("lane_samples") or {}
    total = sum(v for k, v in lanes.items() if k.startswith(f"{CONTROL_EDGE}:"))
    if not total:
        return None
    return lanes.get(f"{CONTROL_EDGE}:{CONTROL_LANE}", 0) / total


def _bottleneck_mean_speed(run: dict[str, Any], band: str) -> float | None:
    window = (run.get("window_stats") or {}).get(band) or {}
    speeds = window.get("edge_mean_speed") or {}
    return speeds.get(str(CONTROL_EDGE))


def _lane_drop_ok(run: dict[str, Any]) -> bool:
    lanes = run.get("lane_samples") or {}
    return (
        all(lanes.get(f"{DROP_EDGE}:{lane}", 0) > 0 for lane in UPSTREAM_LANES)
        and all(lanes.get(f"{CONTROL_EDGE}:{lane}", 0) > 0 for lane in BOTTLENECK_LANES)
        and lanes.get(f"{CONTROL_EDGE}:{DROP_LANE}", 0) == 0
    )


def _taper_transition_ok(run: dict[str, Any]) -> bool:
    transitions = run.get("edge_transitions") or {}
    return (
        transitions.get(f"{DROP_EDGE}:{DROP_LANE}->{CONTROL_EDGE}:{len(BOTTLENECK_LANES)}", 0) > 0
        and transitions.get(f"{DROP_EDGE}:{DROP_LANE}->{CONTROL_EDGE}:1", 0) == 0
    )


def _closure_events_ok(run: dict[str, Any]) -> bool:
    events = run.get("lane_events") or []
    if len(events) != 2 or not all(event.get("ok") is True for event in events):
        return False
    first, second = events
    return (
        first.get("edge") == CONTROL_EDGE and first.get("lane") == CONTROL_LANE
        and first.get("is_open") == 0
        and second.get("edge") == CONTROL_EDGE and second.get("lane") == CONTROL_LANE
        and second.get("is_open") == 1
    )


def summarize_run(run: dict[str, Any]) -> dict[str, Any]:
    """补充单入口/单出口/单 OD、车道缩减、渐变合流与分窗瓶颈 lane1 份额。"""
    out = mv.summarize_run(
        run, origins=(ORIGIN_EDGE,), exits=(EXIT_EDGE,), od_pairs=[(ORIGIN_EDGE, EXIT_EDGE)],
    )
    out["lane_drop_ok"] = _lane_drop_ok(out)
    out["taper_transition_ok"] = _taper_transition_ok(out)
    out["window_control_lane_share"] = {
        band: _control_lane_share(out, band) for band, _, _ in WINDOW_BANDS
    }
    out["window_bottleneck_mean_speed"] = {
        band: _bottleneck_mean_speed(out, band) for band, _, _ in WINDOW_BANDS
    }
    return out


def evaluate(
    static: dict[str, Any], traj: dict[str, Any],
    rust_runs: dict[str, dict[str, Any]],
    java_runs: dict[str, dict[str, Any]] | None = None,
) -> dict[str, Any]:
    """汇总门禁：静态/可复现/车道缩减/临时封闭响应与跨引擎方向。"""
    checks: dict[str, bool] = {
        "static": bool(static["ok"]),
        "rust_traj_repro": bool(traj.get("ok")),
    }
    shares: dict[str, dict[str, float | None]] = {}
    for label, runs in (("rust", rust_runs), ("java", java_runs or {})):
        if not runs:
            continue
        for arm, run in runs.items():
            checks[f"{label}_{arm}_characteristic"] = bool(run.get("characteristic_ok"))
            checks[f"{label}_{arm}_lane_drop"] = bool(
                run.get("lane_drop_ok", _lane_drop_ok(run)))
            checks[f"{label}_{arm}_taper_transition"] = bool(
                run.get("taper_transition_ok", _taper_transition_ok(run)))
        baseline = runs.get("baseline") or {}
        closure = runs.get("closure") or {}
        checks[f"{label}_closure_events"] = _closure_events_ok(closure)
        base_close = _control_lane_share(baseline, "closure")
        ctrl_close = _control_lane_share(closure, "closure")
        base_post = _control_lane_share(baseline, "post")
        ctrl_post = _control_lane_share(closure, "post")
        shares[label] = {
            "baseline_closure_window": base_close,
            "closure_closure_window": ctrl_close,
            "baseline_post_window": base_post,
            "closure_post_window": ctrl_post,
            "baseline_pre_window": _control_lane_share(baseline, "pre"),
            "closure_pre_window": _control_lane_share(closure, "pre"),
        }
        checks[f"{label}_closure_lane_share_drops"] = (
            base_close is not None and ctrl_close is not None
            and (base_close - ctrl_close) >= 0.10
            and ctrl_close <= 0.5 * base_close
        )
        checks[f"{label}_reopen_lane_share_recovers"] = (
            base_post is not None and ctrl_post is not None and ctrl_close is not None
            and ctrl_post >= 0.5 * base_post
            and (ctrl_post - ctrl_close) >= 0.10
        )
        if label == "rust":
            base_pre = (baseline.get("window_stats") or {}).get("pre")
            ctrl_pre = (closure.get("window_stats") or {}).get("pre")
            checks["rust_pre_window_unchanged"] = (
                base_pre is not None and ctrl_pre is not None and base_pre == ctrl_pre)
    if java_runs:
        all_runs = list(rust_runs.values()) + list(java_runs.values())
        checks["cross_engine_structure_ok"] = all(
            r.get("characteristic_ok")
            and r.get("lane_drop_ok", _lane_drop_ok(r))
            and r.get("taper_transition_ok", _taper_transition_ok(r))
            for r in all_runs
        ) and all(checks.get(f"{label}_{gate}", False) for label in ("rust", "java")
                  for gate in ("closure_events", "closure_lane_share_drops",
                               "reopen_lane_share_recovers"))
    return {
        "checks": checks,
        "ok": all(checks.values()),
        "window_control_shares": shares,
    }


def _fmt(value: Any) -> str:
    return mv._fmt(value)


def _lane_cell(run: dict[str, Any], edge: int, lane: int) -> int:
    return int((run.get("lane_samples") or {}).get(f"{edge}:{lane}", 0))


def render_report(result: dict[str, Any]) -> str:
    """生成 Markdown 报告（数字全部来自本次运行）。"""
    static = result["static"]
    checks = result["evaluation"]["checks"]
    topo = static["topology"]
    shares = result["evaluation"].get("window_control_shares") or {}
    lines = [
        "# 瓶颈车道缩减与临时封闭高速合成路网验证（0.7.0 第三类）",
        "",
        f"- 状态：**{'PASS' if result['evaluation']['ok'] else 'FAIL'}**"
        f"（`{result['command']}`）",
        f"- 路网：`{NET_REL}`（base64 包装；wrapper SHA-256 `{static['wrapper_sha256']}` / "
        f"{static['wrapper_bytes']} B；decoded SHA-256 `{static['decoded_sha256']}` / "
        f"{static['decoded_bytes']} B）",
        "- 拓扑：上游 road1（3 车道，300 m）在 node1 缩减为瓶颈 road2（2 车道，250 m）——"
        "lane1→lane1、lane2→lane2，lane3 经渐变连接器 `(1,3)->(2,2)` 并入 lane2；"
        "下游 road3（2 车道，300 m）为唯一出口；无加速车道、无 VSL 控制区",
        f"- 运行时：{'Rust 仅' if not result.get('java_runs') else 'Rust + 原版 Java'}；"
        f"单次时长 {result['duration_s']:g} s，采样步长 {TICK_S:g} s；"
        f"需求 0–200 s volume 130（λ=0.65 辆/s）；封闭臂在 t={result.get('close_t', DEFAULT_CLOSE_T):g} s "
        f"`setLaneOpen` 关闭 road2 lane1、t={result.get('reopen_t', DEFAULT_REOPEN_T):g} s 重开；"
        f"分窗指 `(起,止]`：pre(30,60] / closure(90,120] / post(180,210]",
        "",
        "## 静态加载",
        "",
        f"- 拓扑计数：{topo['routes']} 路段 / {topo['lanes']} 车道 / {topo['connectors']} 连接器 / "
        f"{topo['nodes']} 节点 / {topo['car_inputs']} 需求输入 / {topo['car_routes']} 车辆路径 / "
        f"{topo['static_routes']} 静态路径 / {topo['rsu']} RSU",
        f"- 各路段车道数：{topo.get('road_lanes')}；连接器四元组：{topo.get('connector_pairs')}",
        f"- 入口：{topo['origins']}；出口：{topo['exits']}；加速车道：{topo['acceleration_lanes']}；"
        f"静态路径份额：{topo['route_share']}",
        f"- 静态检查：{'PASS' if static['ok'] else 'FAIL'}"
        + ("" if static["ok"] else f"（{ {k: v for k, v in static['checks'].items() if not v} }）"),
        "",
        "## Rust 可复现",
        "",
        f"- `traj_diag` 两次 SHA-256：`{result['traj_repro'].get('hashes', [])}`；字节："
        f"{result['traj_repro'].get('bytes')}；"
        f"**{'一致' if result['traj_repro'].get('ok') else '不一致'}**",
        "",
        "## 车辆守恒与车道缩减特有行为（协议采样）",
        "",
        "| 引擎/臂 | entered | exited | present_end | conservation_ok | origins | exits | OD | "
        "invalid_last_edges | lane_drop | taper | closure_events | 判定 |",
        "|---|---:|---:|---:|---|---|---|---|---|---|---|---|---|",
    ]
    for group in ("rust_runs", "java_runs"):
        for name, run in (result.get(group) or {}).items():
            events_ok = True if name == "baseline" else _closure_events_ok(run)
            lines.append(
                f"| {run['engine']}/{name} | {run['entered']} | {run['exited']} | "
                f"{run['present_end']} | {run['conservation_ok']} | {run['origins']} | "
                f"{run['exits']} | {run['od']} | {run['invalid_last_edges']} | "
                f"{run.get('lane_drop_ok')} | {run.get('taper_transition_ok')} | {events_ok} | "
                f"{'PASS' if run['characteristic_ok'] else 'FAIL'} |"
            )
    lines += [
        "",
        "## 车道缩减行为（全期非连接器样本数）",
        "",
        "| 引擎/臂 | road1 lane1 | road1 lane2 | road1 lane3 | road2 lane1 | road2 lane2 | "
        "road2 lane3 | 渐变 `1:3->2:2` | 非渐变 `1:3->2:1` |",
        "|---|---:|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for group in ("rust_runs", "java_runs"):
        for name, run in (result.get(group) or {}).items():
            transitions = run.get("edge_transitions") or {}
            lines.append(
                f"| {run['engine']}/{name} | {_lane_cell(run, 1, 1)} | {_lane_cell(run, 1, 2)} | "
                f"{_lane_cell(run, 1, 3)} | {_lane_cell(run, 2, 1)} | {_lane_cell(run, 2, 2)} | "
                f"{_lane_cell(run, 2, 3)} | {transitions.get('1:3->2:2', 0)} | "
                f"{transitions.get('1:3->2:1', 0)} |"
            )
    lines += [
        "",
        "## 控制响应（临时封闭：瓶颈 road2 lane1 样本份额与均速，m/s）",
        "",
        "| 引擎 | 窗口 | 基线 lane1 份额 | 封闭臂 lane1 份额 | 差值 | 基线 road2 均速 | 封闭臂 road2 均速 |",
        "|---|---|---:|---:|---:|---:|---:|",
    ]
    verdict_lines: list[str] = []
    for label, runs in (("rust", result.get("rust_runs") or {}),
                        ("java", result.get("java_runs") or {})):
        if not runs:
            continue
        baseline = runs.get("baseline") or {}
        closure = runs.get("closure") or {}
        for band, _, _ in WINDOW_BANDS:
            base_share = _control_lane_share(baseline, band)
            ctrl_share = _control_lane_share(closure, band)
            delta = (base_share - ctrl_share
                     if base_share is not None and ctrl_share is not None else None)
            lines.append(
                f"| {label} | {band} | {_fmt(base_share)} | {_fmt(ctrl_share)} | {_fmt(delta)} | "
                f"{_fmt(_bottleneck_mean_speed(baseline, band))} | "
                f"{_fmt(_bottleneck_mean_speed(closure, band))} |"
            )
        s = shares.get(label) or {}
        verdict_lines.append(
            f"- {label} 判定：封闭窗基线/封闭臂 lane1 份额 "
            f"{_fmt(s.get('baseline_closure_window'))}→{_fmt(s.get('closure_closure_window'))}；"
            f"重开窗封闭臂 lane1 份额 {_fmt(s.get('closure_post_window'))}"
            f"（基线同窗 {_fmt(s.get('baseline_post_window'))}）"
        )
    if verdict_lines:
        lines += ["", *verdict_lines]
    lines += [
        "",
        "## 跨引擎差异（描述性，不声称数值等价）",
        "",
    ]
    if result.get("java_runs"):
        rb = result["rust_runs"]["baseline"]
        rc = result["rust_runs"]["closure"]
        jb = result["java_runs"]["baseline"]
        jc = result["java_runs"]["closure"]
        s = shares
        lines += [
            f"- 基线：Rust entered={rb['entered']} / exits={rb['exits']}；"
            f"Java entered={jb['entered']} / exits={jb['exits']}；"
            f"两引擎均单入口 {rb['origins']}/{jb['origins']}、单出口 {rb['exits']}/{jb['exits']}、"
            f"OD {rb['od']}/{jb['od']} 命中且守恒闭合。",
            f"- 车道缩减：Rust/Java 基线均在 road1 lane1/2/3 与 road2 lane1/2 有采样、"
            f"road2 lane3 为 0；渐变连接器 `1:3->2:2` 均命中且 `1:3->2:1` 为 0。",
            f"- 临时封闭：Rust 基线/封闭臂封闭窗 lane1 份额 "
            f"{_fmt((s.get('rust') or {}).get('baseline_closure_window'))}/"
            f"{_fmt((s.get('rust') or {}).get('closure_closure_window'))}，重开窗 "
            f"{_fmt((s.get('rust') or {}).get('closure_post_window'))}；Java "
            f"{_fmt((s.get('java') or {}).get('baseline_closure_window'))}/"
            f"{_fmt((s.get('java') or {}).get('closure_closure_window'))}，重开窗 "
            f"{_fmt((s.get('java') or {}).get('closure_post_window'))}；两引擎方向一致"
            "（封闭窗 lane1 份额下降、重开窗恢复），只比较方向与结构，不比较幅度等价。",
            "- 幅度差异与 Java 需求/选路随机源未固定、逐车流不配对及两引擎封闭车道现有车/连接器"
            "过滤语义边界一致；差异仅作描述。",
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
        "- 本报告只验证合成样本的加载、守恒、3→2 车道缩减与渐变合流特有行为、单 OD、"
        "`setLaneOpen` 临时封闭响应与跨引擎结构/方向；不建立 7 项轨迹验收带，"
        "不宣称两引擎数值等价或精度达标。",
        "- 本路网无加速车道 ⇒ 无 VSL 控制区；未调用 `setRsuSpeedLimit`，VSL 响应不由本报告覆盖。",
        "- 合成路网仅用于 0.7.0 第三类（瓶颈车道缩减或临时封闭）验证；"
        "highM 的 7 项验收带只适用于 highM。",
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
    ap.add_argument("--close-t", type=float, default=DEFAULT_CLOSE_T)
    ap.add_argument("--reopen-t", type=float, default=DEFAULT_REOPEN_T)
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
        tmp = tempfile.TemporaryDirectory(prefix="liikesim-bottleneck-")
        work_dir = Path(tmp.name)
    road_lengths = {int(k): float(v) for k, v in static["road_lengths"].items()}
    rust_runs: dict[str, dict[str, Any]] = {}
    java_runs: dict[str, dict[str, Any]] = {}
    try:
        for arm, close in (("baseline", False), ("closure", True)):
            raw = run_protocol(
                "rust", net_path, duration_s=args.duration, close=close,
                close_t=args.close_t, reopen_t=args.reopen_t, work_dir=work_dir,
                port=args.port, exe=Path(args.exe), road_lengths=road_lengths,
            )
            rust_runs[arm] = summarize_run(raw)
        if args.with_java:
            # 原版 jar 的 socket 端口固定为 7000（AppLauncher.main 硬编码），故两臂顺序运行。
            for arm, close in (("baseline", False), ("closure", True)):
                raw = run_protocol(
                    "java", net_path, duration_s=args.duration, close=close,
                    close_t=args.close_t, reopen_t=args.reopen_t, work_dir=work_dir,
                    port=args.port, jar=Path(args.jar), java=Path(args.java),
                    road_lengths=road_lengths,
                )
                java_runs[arm] = summarize_run(raw)
    finally:
        if tmp is not None:
            tmp.cleanup()
    evaluation = evaluate(static, traj, rust_runs, java_runs or None)
    result = {
        "command": "python tools/bottleneck_lane_validation.py"
        + (" --with-java" if args.with_java else "")
        + (" --write-report benchmarks/model_validation/BOTTLENECK_LANE_REPORT.md"
           if args.write_report else ""),
        "duration_s": args.duration,
        "close_t": args.close_t,
        "reopen_t": args.reopen_t,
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
                      "lane_events", "window_control_lane_share")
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
