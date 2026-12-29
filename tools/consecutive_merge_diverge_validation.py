#!/usr/bin/env python
"""连续合流与分流高速合成路网的加载 / 守恒 / 特有行为 / 控制响应 / 跨引擎验证。

路网 `networks/consecutive_merge_diverge_highway.xml` 是 0.7.0 第二类路网的合成样本：
- 3 个入口：road1 主线（2 车道）、road7 入口匝道 A、road8 入口匝道 B
- 连续合流：node1 处 road7 并入 road2（road2 lane3 为加速车道）；
  node2 处 road8 并入 road3（road3 lane4 为加速车道）
- 连续分流：node3 处 road9 出口匝道从 road3 分出（lane4）；
  node4 处 road10 出口匝道从 road5 分出（lane3）
- 3 个出口：road6 主线出口（2 车道）、road9 出口匝道 A、road10 出口匝道 B
- `<staticCarRoutes>` 按首条 `<carRoute>` 的 volume 份额分配目的地
  （road1 50/25/25、road7 30/35/35、road8 40/30/30，对应出口 6/9/10）
- 需求：0–300 s，road1 volume 200、road7/road8 volume 95（λ≈0.67/0.32/0.32 辆/s）
- VSL 控制区 = 带加速车道的 road2、road3 全段 + 上游 road1/road7/road8 末 100 m

本工具复用 `multi_io_validation` 的静态/协议/跨引擎实现，做五类核对：
1. 静态加载：XML 拓扑、车道、连接器、需求、静态路径与 RSU 指纹；
2. Rust 可复现：`traj_diag` 两次逐字节相同；
3. 车辆守恒与特有行为：逐车核对进入/离开/期末在网，3 入口/3 出口/9 条 OD 均命中，
   且控制窗内两个控制路段（road2、road3）都有采样；
4. 控制响应：60 s 设置 RSU 40 km/h 限速，与无控基线比较 VSL 控制区均速；
5. 跨引擎差异（`--with-java`）：原版 Java 同网同流程（jar 端口固定 7000，两臂顺序运行），
   描述性比较守恒、OD、VSL 响应。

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
    "NET_REL", "DEFAULT_DURATION_S", "DEFAULT_LIMIT_KMH", "DEFAULT_LIMIT_APPLY_T",
    "build_network_xml", "network_static_checks", "run_traj_repro", "run_protocol",
    "summarize_run", "evaluate", "render_report", "main",
]

NET_REL = "networks/consecutive_merge_diverge_highway.xml"
TICK_S = 0.1
DEFAULT_DURATION_S = 420.0
DEFAULT_LIMIT_KMH = 40.0
DEFAULT_LIMIT_APPLY_T = 60.0
WINDOW_START_T = 90.0
WINDOW_END_T = 120.0
DEFAULT_PORT = 7000
DEFAULT_EXE = "target/release/liikesim-rs.exe"
DEFAULT_TRAJ_EXE = "target/release/traj_diag.exe"

# (roadNo, laneNum, geom, upNodeId, downNodeId, typeId, lane overrides)
ROAD_DEFS = (
    (1, 2, ((2600.0, 1970.0), (2830.0, 1970.0)), 0, 1, 10, {}),
    (2, 3, ((2850.0, 1970.0), (3050.0, 1970.0)), 1, 2, 10, {3: {"acceleration": "true"}}),
    (3, 4, ((3070.0, 1970.0), (3470.0, 1970.0)), 2, 3, 10, {4: {"acceleration": "true"}}),
    (5, 3, ((3490.0, 1970.0), (3790.0, 1970.0)), 3, 4, 10, {}),
    (6, 2, ((3810.0, 1970.0), (4080.0, 1970.0)), 4, 0, 1, {}),
    (7, 1, ((2680.0, 2040.0), (2820.0, 1973.5)), 0, 1, 1, {}),
    (8, 1, ((2920.0, 2050.0), (3060.0, 1975.5)), 0, 2, 1, {}),
    (9, 1, ((3490.0, 1975.5), (3630.0, 2040.0)), 3, 0, 1, {}),
    (10, 1, ((3810.0, 1973.5), (3950.0, 2040.0)), 4, 0, 1, {}),
)
# (nodeId, fromEdge, fromLane, toEdge, toLane, linkIndex)
CONNECTOR_DEFS = (
    (1, 1, 1, 2, 1, 1),
    (1, 1, 2, 2, 2, 2),
    (1, 7, 1, 2, 3, 3),
    (2, 2, 1, 3, 1, 1),
    (2, 2, 2, 3, 2, 2),
    (2, 2, 3, 3, 3, 3),
    (2, 8, 1, 3, 4, 4),
    (3, 3, 1, 5, 1, 1),
    (3, 3, 2, 5, 2, 2),
    (3, 3, 3, 5, 3, 3),
    (3, 3, 4, 9, 1, 4),
    (4, 5, 1, 6, 1, 1),
    (4, 5, 2, 6, 2, 2),
    (4, 5, 3, 10, 1, 3),
)
# (roadNo, startTime, endTime, volume, cino, nodeId)
CAR_INPUT_DEFS = (
    (1, 0, 300, 200, 1, 1),
    (7, 0, 300, 95, 2, 1),
    (8, 0, 300, 95, 3, 2),
)
# (carRouteNo, roadNo, nodeId, ((desRoadNo, volume, location, staticNodeId), ...))
CAR_ROUTE_DEFS = (
    (1, 1, 1, ((6, 50, 135.0, 4), (9, 25, 139.0, 3), (10, 25, 145.0, 4))),
    (2, 7, 1, ((6, 30, 135.0, 4), (9, 35, 139.0, 3), (10, 35, 145.0, 4))),
    (3, 8, 2, ((6, 40, 135.0, 4), (9, 30, 139.0, 3), (10, 30, 145.0, 4))),
)
RSU_DEF = (3, 1, "RSU_1", "[3270.0,1975.0]")
NODE_IDS = (1, 2, 3, 4)
ORIGINS = (1, 7, 8)
EXITS = (6, 9, 10)
ZONE_EDGES = frozenset({2, 3})
ZONE_UPSTREAM = {1: 100.0, 7: 100.0, 8: 100.0}
EXPECTED: dict[str, Any] = {
    "routes": 9,
    "lanes": 18,
    "connectors": 14,
    "nodes": 4,
    "car_inputs": 3,
    "car_routes": 3,
    "static_routes": 9,
    "rsu": 1,
    "origins": [1, 7, 8],
    "exits": [6, 9, 10],
    "acceleration_zone": [{"edge": 2, "lane": 3}, {"edge": 3, "lane": 4}],
    "route_share": {
        "1": {"6": 50, "9": 25, "10": 25},
        "7": {"6": 30, "9": 35, "10": 35},
        "8": {"6": 40, "9": 30, "10": 30},
    },
}


def build_network_xml() -> str:
    """生成确定性明文 XML（规范来源；`--write-network` 再 base64 包装写盘）。"""
    return mv.build_network_xml(
        ROAD_DEFS, CONNECTOR_DEFS, CAR_INPUT_DEFS, CAR_ROUTE_DEFS,
        rsu_def=RSU_DEF, node_ids=NODE_IDS,
    )


def network_static_checks(net_path: Path) -> dict[str, Any]:
    """静态解析并核对本路网拓扑、需求、静态路径、RSU；返回事实与检查结果。"""
    return mv.network_static_checks(net_path, EXPECTED)


def run_traj_repro(exe: Path, net_path: Path, duration_s: float) -> dict[str, Any]:
    """运行 `traj_diag` 两次并核对逐字节可复现（复用第一类实现）。"""
    return mv.run_traj_repro(exe, net_path, duration_s)


def run_protocol(
    engine: str, net_path: Path, *, duration_s: float, limit_kmh: float | None,
    apply_t: float, work_dir: Path, port: int, exe: Path | None = None,
    jar: Path | None = None, java: Path | None = None,
    road_lengths: dict[int, float] | None = None, seed: str | None = None,
) -> dict[str, Any]:
    """启动一个引擎，经 socket 采样本路网的进入/离开/OD/期末在网与 VSL 区均速。"""
    return mv.run_protocol(
        engine, net_path, duration_s=duration_s, limit_kmh=limit_kmh, apply_t=apply_t,
        work_dir=work_dir, port=port, exe=exe, jar=jar, java=java,
        road_lengths=road_lengths, seed=seed,
        zone_edges=ZONE_EDGES, zone_upstream=ZONE_UPSTREAM, exit_edges=EXITS,
    )


def summarize_run(run: dict[str, Any]) -> dict[str, Any]:
    """补充行为判据（3 入口、3 出口、9 条 OD、守恒闭合、控制路段覆盖面）。"""
    return mv.summarize_run(run, origins=ORIGINS, exits=EXITS,
                            od_pairs=[(a, b) for a in ORIGINS for b in EXITS])


def _zone_spans_both(run: dict[str, Any]) -> bool:
    samples = run.get("zone_edge_samples") or {}
    return all(samples.get(str(edge), 0) > 0 for edge in sorted(ZONE_EDGES))


def evaluate(
    static: dict[str, Any], traj: dict[str, Any],
    rust_runs: dict[str, dict[str, Any]],
    java_runs: dict[str, dict[str, Any]] | None = None,
) -> dict[str, Any]:
    """汇总门禁：复用第一类判定并增加「两个控制路段均有采样」检查。"""
    ev = mv.evaluate(static, traj, rust_runs, java_runs)
    checks = dict(ev["checks"])
    for label, runs in (("rust", rust_runs), ("java", java_runs or {})):
        if runs:
            checks[f"{label}_zone_spans_both_merge_segments"] = all(
                _zone_spans_both(run) for run in runs.values()
            )
    return {"checks": checks, "ok": all(checks.values()),
            "rust_control_zone_drop_ms": ev.get("rust_control_zone_drop_ms"),
            "java_control_zone_drop_ms": ev.get("java_control_zone_drop_ms")}


def _fmt(value: Any) -> str:
    return mv._fmt(value)


def _expected_exit_share(static: dict[str, Any], origins: dict[str, int]) -> dict[str, float]:
    shares = static["topology"]["route_share"]
    total = sum(origins.values())
    if not total:
        return {}
    acc = {edge: 0.0 for edge in EXITS}
    for road, count in origins.items():
        for des, volume in shares.get(str(road), {}).items():
            acc[int(des)] += count * volume / 100.0
    return {str(edge): round(value / total, 4) for edge, value in sorted(acc.items())}


def render_report(result: dict[str, Any]) -> str:
    """生成 Markdown 报告（数字全部来自本次运行）。"""
    static = result["static"]
    checks = result["evaluation"]["checks"]
    topo = static["topology"]
    lines = [
        "# 连续合流与分流高速合成路网验证（0.7.0 第二类）",
        "",
        f"- 状态：**{'PASS' if result['evaluation']['ok'] else 'FAIL'}**"
        f"（`{result['command']}`）",
        f"- 路网：`{NET_REL}`（base64 包装；wrapper SHA-256 `{static['wrapper_sha256']}` / {static['wrapper_bytes']} B；"
        f"decoded SHA-256 `{static['decoded_sha256']}` / {static['decoded_bytes']} B）",
        f"- 拓扑：连续合流（node1 road7→road2 lane3 加速车道；node2 road8→road3 lane4 加速车道）"
        f"与连续分流（node3 road9 从 road3 lane4 分出；node4 road10 从 road5 lane3 分出）",
        f"- 运行时：{'Rust 仅' if not result.get('java_runs') else 'Rust + 原版 Java'}；"
        f"单次时长 {result['duration_s']:g} s，采样步长 {TICK_S:g} s；"
        f"控制臂在 t={result.get('apply_t', DEFAULT_LIMIT_APPLY_T):g} s 设 RSU "
        f"{result.get('limit_kmh', DEFAULT_LIMIT_KMH):g} km/h；"
        f"VSL 区均速窗口 t∈[{WINDOW_START_T:g},{WINDOW_END_T:g}] s；"
        f"VSL 区 = road2、road3 全段 + road1/road7/road8 末 100 m",
        "",
        "## 静态加载",
        "",
        f"- 拓扑计数：{topo['routes']} 路段 / {topo['lanes']} 车道 / {topo['connectors']} 连接器 / "
        f"{topo['nodes']} 节点 / {topo['car_inputs']} 需求输入 / {topo['car_routes']} 车辆路径 / "
        f"{topo['static_routes']} 静态路径 / {topo['rsu']} RSU",
        f"- 入口：{topo['origins']}；出口：{topo['exits']}；加速车道：{topo['acceleration_lanes']}；"
        f"静态路径份额：{topo['route_share']}",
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
        "| 引擎 | 基线均速 | 控制均速 | 降幅 | 控制窗超限样本比 | 控制路段采样 | 响应判定 |",
        "|---|---:|---:|---:|---:|---|---|",
    ]
    for label, runs, drop in (
        ("rust", result.get("rust_runs") or {}, result["evaluation"].get("rust_control_zone_drop_ms")),
        ("java", result.get("java_runs") or {}, result["evaluation"].get("java_control_zone_drop_ms")),
    ):
        if not runs:
            continue
        b = runs.get("baseline", {})
        c = runs.get("control", {})
        spans = all(_zone_spans_both(run) for run in runs.values())
        lines.append(
            f"| {label} | {_fmt(b.get('zone_window_mean_speed'))}（n={_fmt(b.get('zone_window_samples'))}） | "
            f"{_fmt(c.get('zone_window_mean_speed'))}（n={_fmt(c.get('zone_window_samples'))}） | "
            f"{_fmt(drop)} | {_fmt(c.get('zone_window_over_limit_ratio'))} | "
            f"{'road2+road3' if spans else '不足'} | "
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
        expected = _expected_exit_share(static, {int(k): v for k, v in rb["origins"].items()})
        lines += [
            f"- 基线：Rust entered={rb['entered']} / exits={rb['exits']} / exit_share={rb.get('exit_share')}；"
            f"Java entered={jb['entered']} / exits={jb['exits']} / exit_share={jb.get('exit_share')}；"
            f"静态份额 road1=50/25/25、road7=30/35/35、road8=40/30/30（出口 6/9/10），"
            f"按 Rust 各入口进入数加权的期望出口份额 {expected}。",
            f"- 两引擎均满足：入口 {rb['origins']} / {jb['origins']}、出口 {rb['exits']} / {jb['exits']}、"
            "九条 OD 均命中且守恒闭合。",
            f"- 控制响应方向：Rust 降幅 {_fmt(result['evaluation'].get('rust_control_zone_drop_ms'))} m/s，"
            f"Java 降幅 {_fmt(result['evaluation'].get('java_control_zone_drop_ms'))} m/s；只比较方向，不比较幅度等价。"
            f"Java 控制窗超限占比 {_fmt(result['java_runs']['control'].get('zone_window_over_limit_ratio'))}，"
            "幅度差异与既有 VSL 共享限速主要在自由流分支生效、进出区状态复位及两引擎随机流不配对的边界一致。",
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
        "- 本报告只验证合成样本的加载、守恒、3 入口/3 出口与连续合流/分流特有行为、"
        "九条 OD、VSL 控制响应与跨引擎结构/方向；不建立 7 项轨迹验收带，不宣称两引擎数值等价或精度达标。",
        "- 合成路网仅用于 0.7.0 第二类（连续合流与分流）验证；highM 的 7 项验收带只适用于 highM。",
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
        tmp = tempfile.TemporaryDirectory(prefix="liikesim-consecutive-")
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
            # 原版 jar 的 socket 端口固定为 7000（AppLauncher.main 硬编码），故两臂顺序运行。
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
        "command": "python tools/consecutive_merge_diverge_validation.py"
        + (" --with-java" if args.with_java else "")
        + (" --write-report benchmarks/model_validation/CONSECUTIVE_MERGE_DIVERGE_REPORT.md"
           if args.write_report else ""),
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
                                               "zone_window_mean_speed", "zone_edge_samples")}
                      for k, v in rust_runs.items()},
        "java_runs": {k: {kk: v[kk] for kk in ("valid", "entered", "exited", "present_end",
                                               "conservation_ok", "origins", "exits", "od",
                                               "zone_window_mean_speed", "zone_edge_samples")}
                      for k, v in java_runs.items()},
    }
    print(json.dumps(printable, ensure_ascii=False, indent=2))
    return 0 if evaluation["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
