#!/usr/bin/env python
"""验证两个信号路口之间的车辆通行和下游相位协调。"""
from __future__ import annotations

import argparse
import base64
import json
import statistics
import sys
import tempfile
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import multi_io_validation as mv  # noqa: E402

__all__ = [
    "NET_REL", "build_network_xml", "network_static_checks", "clock_matches", "run_engine",
    "summarize_run", "evaluate", "render_report", "main",
]

NET_REL = "networks/signal_corridor.xml"
_ROADS = (
    (1, 1, ((2500, 1970), (2770, 1970)), 0, 1, 10, {}),
    (2, 1, ((2830, 1970), (3250, 1970)), 1, 2, 10, {}),
    (3, 1, ((3310, 1970), (3580, 1970)), 2, 0, 1, {}),
    (4, 1, ((2800, 1690), (2800, 1940)), 0, 1, 10, {}),
    (5, 1, ((2800, 2000), (2800, 2250)), 1, 0, 1, {}),
    (6, 1, ((3280, 1690), (3280, 1940)), 0, 2, 10, {}),
    (7, 1, ((3280, 2000), (3280, 2250)), 2, 0, 1, {}),
)
_OD = [(1, 3), (4, 5), (6, 7)]


def build_network_xml(*, downstream_offset: int = 0) -> str:
    """生成同周期走廊，仅偏移对照样本改变节点 2 的 XML offset。"""
    return mv.build_network_xml(
        _ROADS,
        ((1, 1, 1, 2, 1, 1), (1, 4, 1, 5, 1, 2),
         (2, 2, 1, 3, 1, 1), (2, 6, 1, 7, 1, 2)),
        ((1, 0, 240, 40, 1, 1), (4, 0, 240, 40, 2, 1), (6, 0, 240, 40, 3, 2)),
        ((1, 1, 1, ((3, 100, 130.0, 2),)),
         (2, 4, 1, ((5, 100, 130.0, 1),)),
         (3, 6, 2, ((7, 100, 130.0, 2),))),
        rsu_def=(2, 1, "RSU_1", "[3040.0,1970.0]"), node_ids=(1, 2),
        node_overrides={n: {"tl": "1", "type": "signal"} for n in (1, 2)},
        signal_defs=tuple(
            (n, phase, name, state, 3 - phase, 20, downstream_offset if n == 2 else 0)
            for n in (1, 2) for phase, name, state in ((1, "东西", "GR"), (2, "南北", "RG"))
        ),
    )


def network_static_checks(path: Path) -> dict[str, Any]:
    """核查拓扑和信号配时，同时防止连接器灯位或需求等细节偏离生成器。"""
    result = mv.network_static_checks(path, {
        "routes": 7, "lanes": 7, "connectors": 4, "nodes": 2, "rsu": 1,
        "car_inputs": 3, "car_routes": 3, "static_routes": 3, "acceleration_zone": [],
        "origins": [1, 4, 6], "exits": [3, 5, 7],
        "route_share": {"1": {"3": 100}, "4": {"5": 100}, "6": {"7": 100}},
        "connector_pairs": [[1, 1, 2, 1], [2, 1, 3, 1], [4, 1, 5, 1], [6, 1, 7, 1]],
        "signal_nodes": [1, 2],
        "signal_phases": [[1, 1, "GR", 2, 20, 0], [1, 2, "RG", 1, 20, 0],
                          [2, 1, "GR", 2, 20, 0], [2, 2, "RG", 1, 20, 0]],
    })
    result["checks"]["canonical"] = path.read_bytes() == base64.b64encode(build_network_xml().encode())
    result["ok"] = all(result["checks"].values())
    return result


_SAMPLES = tuple((t, n) for t in range(1, 241) for n in (1, 2))


def clock_matches(samples: list[dict[str, Any]], arm: str) -> bool:
    """每个节点每秒须有且仅有一条读数，换相发生在第 21 拍。"""
    if len(samples) != len(_SAMPLES):
        return False
    actual = {(s["t"], s["traffic_light_id"]): (s["tick"], s["current_phase_id"]) for s in samples}
    for t, node in _SAMPLES:
        shift = 0
        if node == 2:
            if arm == "control" and 80 < t <= 200:
                shift = 20
            elif arm == "offset10":
                shift = 10
        phase = 1 + ((t - shift - 1) % 40) // 20
        if actual.get((t, node)) != (10 * t, phase):
            return False
    return True


_EVENTS = (
    (80, "setCurrentPhaseId", {"trafficLightId": 2, "phaseId": 2}),
    (200, "setCurrentPhaseId", {"trafficLightId": 2, "phaseId": 1}),
)


def run_engine(
    engine: str, net: Path, work: Path, *, exe: Path = ROOT / mv.DEFAULT_EXE,
    java: Path = Path(mv.DEFAULT_JAVA), jar: Path = Path(mv.DEFAULT_JAR),
) -> dict[str, Any]:
    """依次启动三个独立进程，日志和偏移对照网写到工作目录，协议错误保留在结果中。"""
    probe = work / "corridor_offset10.xml"
    probe.write_bytes(base64.b64encode(build_network_xml(downstream_offset=10).encode()))
    runs = {}
    for arm in ("baseline", "control", "offset10"):
        runs[arm] = mv.run_protocol(
            engine, probe if arm == "offset10" else net, duration_s=360, limit_kmh=None,
            apply_t=80, work_dir=work, port=7000, exe=exe, jar=jar, java=java,
            zone_edges=frozenset(), zone_upstream={}, exit_edges=(3, 5, 7),
            signal_events=_EVENTS if arm == "control" else (), signal_observations=_SAMPLES,
            record_crossings=True, run_label=arm,
        )
    return runs


_LINKS = ((1, 2), (2, 3), (4, 5), (6, 7))


def summarize_run(run: dict[str, Any]) -> dict[str, Any]:
    """逐车匹配完整路径，按两次进入下游路段的时间差统计干线通行耗时。"""
    out = mv.summarize_run(run, origins=(1, 4, 6), exits=(3, 5, 7), od_pairs=_OD)
    paths = {_LINKS[:2]: "1->3", (_LINKS[2],): "4->5", (_LINKS[3],): "6->7"}
    counts = dict.fromkeys(paths.values(), 0)
    ordered = True
    paired = []
    same_cycle = 0
    for trace in run["crossings"].values():
        path = tuple((a, b) for a, b, _ in trace)
        if path not in paths:
            ordered = False
            continue
        counts[paths[path]] += 1
        if len(trace) == 2:
            start, end = trace[0][2], trace[1][2]
            if end <= start:
                ordered = False
            elif 800 < start <= 2000:
                paired.append((end - start) / 10)
                # 合计穿越数不能区分本周期放行与下周期才驶出的车。
                cycle = (start - 1) // 400 * 400
                if 50 < start - cycle <= 200 and 250 < end - cycle <= 400:
                    same_cycle += 1
    out["routes_ok"] = (
        out["characteristic_ok"] and ordered and counts == run["od"]
        and sum(counts.values()) == run["entered"]
        and all(run["origins"][str(a)] == run["exits"][str(b)] == counts[f"{a}->{b}"]
                for a, b in _OD)
    )
    out["paired_seconds"] = paired
    out["same_cycle"] = same_cycle
    # 每个数列的顺序固定为上游干线、下游干线、上游支路、下游支路。
    # 两引擎的连接器归属不同。取驶离连接器后的首个非连接器样本，略去换相后 5 s。
    for label, starts in (
        ("first_half", (80, 120, 160)), ("second_half", (100, 140, 180)),
        ("recovery", (220,)),
    ):
        out[label] = [
            sum(1 for trace in run["crossings"].values() for a, b, tick in trace
                if (a, b) == link and any((s + 5) * 10 < tick <= (s + 20) * 10 for s in starts))
            for link in _LINKS
        ]
    return out


def _before_control(run: dict[str, Any]) -> dict[str, list[Any]]:
    return {vid: [c for c in trace if c[2] <= 800]
            for vid, trace in run["crossings"].items() if trace and trace[0][2] <= 800}


def evaluate(
    static: dict[str, Any], traj: dict[str, Any], rust_runs: dict[str, Any],
    java_runs: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """从原始协议记录判定放行方向，单独核对非零偏移已知差异。"""
    checks = {"static": static["ok"], "rust_repro": traj["ok"]}
    summaries = {}
    for engine, runs in (("rust", rust_runs), ("java", java_runs)):
        if engine == "java" and runs is None:
            continue
        arms = ("baseline", "control", "offset10")
        complete = all(runs and runs.get(a, {}).get("engine") == engine for a in arms)
        checks[f"{engine}_complete"] = complete
        if not complete:
            continue
        summaries[engine] = {}
        for arm in arms:
            run = summarize_run(runs[arm])
            summaries[engine][arm] = run
            key = f"{engine}_{arm}"
            checks[f"{key}_routes"] = run["routes_ok"]
            clock = "baseline" if arm == "offset10" and engine == "rust" else arm
            checks[f"{key}_clock"] = clock_matches(run["signal_observations"], clock)
            expected_events = _EVENTS if arm == "control" else ()
            checks[f"{key}_events"] = run["signal_events"] == [
                {"t": t, "tick": t * 10, "command": cmd, "params": params, "reply": "设置信号灯相位成功"}
                for t, cmd, params in expected_events
            ]
            if arm == "offset10":
                continue
            first = [True, arm == "baseline", False, arm == "control"]
            checks[f"{key}_progression"] = (
                bool(run["paired_seconds"])
                and (run["same_cycle"] > 0) == (arm == "control")
                and list(map(bool, run["first_half"])) == first
                and list(map(bool, run["second_half"])) == [not x for x in first]
            )
            checks[f"{key}_recovery"] = list(map(bool, run["recovery"])) == [False, False, True, True]
        if engine == "rust":
            pre = _before_control(runs["baseline"])
            checks["rust_pre_unchanged"] = bool(pre) and pre == _before_control(runs["control"])
    return {"checks": checks, "ok": all(checks.values()), "runs": summaries}


def _clock_changes(run: dict[str, Any], node: int) -> str:
    changes = []
    previous = None
    for obs in run["signal_observations"]:
        phase = obs["current_phase_id"]
        if obs["traffic_light_id"] == node and phase != previous:
            changes.append(f"{obs['t']:g}→{phase}")
            previous = phase
    return " ".join(changes) or "缺失"


def render_report(static: dict[str, Any], traj: dict[str, Any], verdict: dict[str, Any]) -> str:
    """给出实测换相、穿越、配对耗时及每项判定，区分 Java 未运行与失败。"""
    runs = verdict["runs"]
    java = "java_complete" in verdict["checks"]
    lines = [
        "# 双信号路口走廊验证（0.7.0 第五类）", "",
        f"**{'PASS' if verdict['ok'] else 'FAIL'}** · "
        f"{'Rust 与原版 Java' if java else '仅 Rust，未运行 Java'}。"
        "本次分别检验协议协调与 XML 偏移。偏移对照按各引擎的已知行为判定。", "",
        f"`python tools/signal_corridor_validation.py{' --with-java' if java else ''} "
        "--write-report benchmarks/model_validation/SIGNAL_CORRIDOR_REPORT.md`", "",
        f"路网 `{NET_REL}`，base64 包装 {static['wrapper_bytes']} B，SHA-256 "
        f"`{static['wrapper_sha256']}`。解码 {static['decoded_bytes']} B，SHA-256 "
        f"`{static['decoded_sha256']}`。", "",
        "干线 1→2→3 串联两个路口，中段 420 m。两条支路分别为 4→5 和 6→7。"
        "7 段各一条车道，3 个入口在 0–240 s 各设 volume 40，各有一条 100% 静态路径。"
        "每组独立运行 360 s，步长 0.1 s。两节点按 GR、RG 两相位交替，每相位 20 s。", "",
        "## 车辆守恒与逐车配对", "",
        "| 引擎 | 组别 | 进入 / 驶出 / 期末 | 1→3 / 4→5 / 6→7 | 干线配对数 | 同周期接续 | 中位耗时 (s) |",
        "|---|---|---:|---:|---:|---:|---:|",
    ]
    for engine, arms in runs.items():
        for arm, r in arms.items():
            od = " / ".join(str(r["od"].get(k, 0)) for k in ("1->3", "4->5", "6->7"))
            times = r["paired_seconds"]
            median = f"{statistics.median(times):.2f}" if times else "—"
            lines.append(f"| {engine} | {arm} | {r['entered']} / {r['exited']} / {r['present_end']} "
                         f"| {od} | {len(times)} | {r['same_cycle']} | {median} |")
    lines += [
        "", "全程按车辆 ID 核对三种路径及先后顺序。耗时只取 (80,200] s 进入路段 2 的车辆，"
        "从首个路段 2 非连接器样本计到同车首个路段 3 非连接器样本，允许跨过恢复时刻。", "",
        "## 下游相位协调", "",
        "baseline 两灯同步。control 在 80 s 步末调用 `setCurrentPhaseId(2, 2)`，"
        "将下游支路绿灯从相位起点重新计时。下游干线绿灯随之滞后 20 s。"
        "200 s 步末调用 `setCurrentPhaseId(2, 1)` 恢复同步。上游不发命令。", "",
        "| 引擎 | 组别 | 前半周期 | 后半周期 | 恢复窗 |", "|---|---|---|---|---|",
    ]
    for engine, arms in runs.items():
        for arm in ("baseline", "control"):
            r = arms[arm]
            lines.append(f"| {engine} | {arm} | {r['first_half']} | {r['second_half']} | {r['recovery']} |")
    lines += [
        "", "每列依次统计上游干线、下游干线、上游支路、下游支路的穿越车次。"
        "取驶离连接器后的首个非连接器样本。以 80、120、160 s 为周期起点，"
        "分别合计相对时间 (5,20] 和 (25,40] s，避开换相时仍在连接器上的车辆。"
        "控制组下游两方向的通行窗口应互换，上游保持原方向。恢复窗 (225,240] s 应仅两条支路通行。", "",
        "同周期接续要求同一辆车在前窗通过上游、在同一周期的后窗通过下游。"
        "基线应为零，协议控制组应有实际接续。偏移对照只描述该数值。", "",
        "## 两节点相位与偏移对照", "",
        "逐秒读取 1–240 s 的 currentPhaseId，表中为起始秒→相位。offset10 只将下游两条 "
        "signalTiming 的 offset 改为 10 s，无协议写入。", "",
        "| 引擎 | 组别 | 上游 | 下游 |", "|---|---|---|---|",
    ]
    for engine, arms in runs.items():
        for arm, r in arms.items():
            lines.append(f"| {engine} | {arm} | {_clock_changes(r, 1)} | {_clock_changes(r, 2)} |")
    if java and verdict["ok"]:
        lines += ["", "两引擎的协议控制均改变下游放行窗口并恢复同步。XML 偏移的效果不同，"
                  "Java 下游从相位 2 开始，在第 11 秒进入相位 1。Rust 仍与上游同步。"]
    lines += [
        "", "## 复现与判定", "",
        f"Rust 基线两次 traj_diag 的 SHA-256 与字节数为 `{traj.get('hashes', [])}`、"
        f"`{traj.get('bytes', [])}`。{traj.get('error', '')}", "",
    ]
    lines.extend(f"- `{key}` {'PASS' if ok else 'FAIL'}" for key, ok in verdict["checks"].items())
    lines += ["", "样本只含直行，无 VSL 控制区。Java 需求随机，两组车辆不配对。"
              "耗时仅描述本次样本，不据此推断效率增益或数值等价。highM 验收带不适用于本路网。", ""]
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    """单独导出路网，或验证仓库样本并按需写报告与 JSON。验收失败返回 1。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write-network", type=Path, help="仅写 base64 路网并退出")
    parser.add_argument("--with-java", action="store_true", help="追加原版 Java 三组核对")
    parser.add_argument("--exe", type=Path, default=ROOT / mv.DEFAULT_EXE)
    parser.add_argument("--traj-exe", type=Path, default=ROOT / mv.DEFAULT_TRAJ_EXE)
    parser.add_argument("--java", type=Path, default=Path(mv.DEFAULT_JAVA))
    parser.add_argument("--jar", type=Path, default=Path(mv.DEFAULT_JAR))
    parser.add_argument("--write-report", type=Path)
    parser.add_argument("--json", type=Path)
    args = parser.parse_args(argv)
    if args.write_network:
        if args.with_java or args.write_report or args.json:
            parser.error("--write-network 只导出路网，请另行运行验证")
        args.write_network.write_bytes(base64.b64encode(build_network_xml().encode()))
        return 0

    net = ROOT / NET_REL
    static = network_static_checks(net)
    traj = mv.run_traj_repro(args.traj_exe.resolve(), net, 360)
    with tempfile.TemporaryDirectory(prefix="liikesim-corridor-") as tmp:
        work = Path(tmp)
        rust = run_engine("rust", net, work, exe=args.exe.resolve())
        java = run_engine("java", net, work, java=args.java.resolve(),
                          jar=args.jar.resolve()) if args.with_java else None
    verdict = evaluate(static, traj, rust, java)
    if args.json:
        data = {"static": static, "traj_repro": traj, **verdict}
        args.json.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    if args.write_report:
        args.write_report.write_text(render_report(static, traj, verdict), encoding="utf-8")
    for engine, arms in verdict["runs"].items():
        for arm, run in arms.items():
            if run["errors"]:
                print(engine, arm, run["errors"][:3], file=sys.stderr)
    print(json.dumps(verdict["checks"], indent=2))
    return 0 if verdict["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
