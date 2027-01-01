#!/usr/bin/env python
"""Cross-network / cross-scenario model validation (T-1007 / TD-286).

Runs the deterministic ``traj_diag`` trajectory exporter twice per scenario and reports:
reproducibility (same hash across repeats), topology/demand metadata, and the applicable
model-accuracy claim for each network.  Only ``highM`` has the seven trajectory acceptance
bands; other networks are validated for reproducibility and explicit analytical bounds, not
overclaimed as accuracy-validated.  The script writes nothing into ``runs/``.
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
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT / "tools") not in sys.path:
    sys.path.insert(0, str(ROOT / "tools"))
from _spawn import no_window  # noqa: E402

__all__ = [
    "SCENARIOS", "decode_network", "network_stats", "run_traj_diag", "trajectory_stats",
    "check_physical_invariants", "validate_scenario", "build_validation", "render_report", "main",
]

_HIGHM_PATH = ROOT / "runs" / "highM_decoded.xml"
_SCENARIOS = (
    {
        "id": "highM", "path": _HIGHM_PATH, "optional": True,
        "description": "highM ramp/merge reference network",
        "model_accuracy": "7 项轨迹验收带（6/7，见 PROJECT_REFERENCE §2.2）；G1 为 3700 s 指纹",
    },
    {
        "id": "m4_with_dcp", "path": ROOT / "tools/golden/m4_datacapture/m4_with_dcp.xml",
        "description": "highM + dataCapturePoints 黄金语料（测量变体）",
        "model_accuracy": "无 7 项带；M4 黄金语料独立对拍 + 可复现性",
    },
    {
        "id": "m4_with_dcp_sparse", "path": ROOT / "tools/golden/m4_datacapture/m4_with_dcp_sparse.xml",
        "description": "highM + 稀疏 dataCapturePoints（测量变体）",
        "model_accuracy": "无 7 项带；与 m4_with_dcp 的轨迹不变性 + 可复现性",
    },
    {
        "id": "synthetic_straight", "path": ROOT / "tools/golden/model_validation/straight_2lane.xml",
        "description": "合成直路 2 车道，20 m/s 车道限速，120 s 需求",
        "route_length_m": 500.0,
        "model_accuracy": "无 7 项带；独立几何/运动学边界（位置在路段内、车速有限非负、单车前进）+ 可复现性",
    },
    {
        "id": "synthetic_straight_seed7", "path": ROOT / "tools/golden/model_validation/straight_2lane.xml",
        "description": "同一合成直路，LS_DEMAND_SEED=7 需求场景",
        "route_length_m": 500.0, "env": {"LS_DEMAND_SEED": "7"},
        "model_accuracy": "无 7 项带；需求种子敏感性与可复现性",
    },
    {
        "id": "ramp_merging",
        "path": ROOT / "tools/golden/model_validation/ramp_merging_into_the_road_network.xml",
        "description": "匝道合流小规模路网：4 路段/11 车道/2 节点/1 RSU，100 s 需求",
        "model_accuracy": "无 7 项带；真实小规模合流拓扑可复现性",
    },
    {
        "id": "orig_two_lane_cross", "path": ROOT / "networks" / "orig_two_lane_cross.xml",
        "description": "原版示例：标准两车道十字路口（8 路段/16 车道/1 节点/8 信号相位）",
        "model_accuracy": "无 7 项带；原版示例资产装载与可复现性",
    },
    {
        "id": "orig_three_lane_cross", "path": ROOT / "networks" / "orig_three_lane_cross.xml",
        "description": "原版示例：标准三车道十字路口（8 路段/24 车道/1 节点/8 信号相位）",
        "model_accuracy": "无 7 项带；原版示例资产装载与可复现性",
    },
    {
        "id": "orig_three_lane_t", "path": ROOT / "networks" / "orig_three_lane_t.xml",
        "description": "原版示例：标准三车道 T 型路口（6 路段/18 车道/1 节点/6 信号相位）",
        "model_accuracy": "无 7 项带；原版示例资产装载与可复现性",
    },
    {
        "id": "orig_trunk_demo_a", "path": ROOT / "networks" / "orig_trunk_demo_a.xml",
        "description": "原版示例：示例干线一（16 路段/48 车道/2 节点/6 需求输入，含干线协调段）",
        "model_accuracy": "无 7 项带；原版示例资产装载与可复现性",
    },
    {
        "id": "orig_trunk_demo_b", "path": ROOT / "networks" / "orig_trunk_demo_b.xml",
        "description": "原版示例：示例干线二（12 路段/36 车道/2 节点/5 需求输入，原版新格式网）",
        "model_accuracy": "无 7 项带；原版示例资产装载与可复现性",
    },
)
SCENARIOS = tuple(_SCENARIOS)


def decode_network(path: str | Path) -> str:
    """Decode a base64-wrapped or plain XML road network and return UTF-8 XML text."""
    raw = Path(path).read_text(encoding="utf-8").strip()
    if raw.startswith("<"):
        return raw
    try:
        decoded = base64.b64decode(raw, validate=True).decode("utf-8")
    except Exception as exc:  # noqa: BLE001 - malformed fixture should fail with context
        raise ValueError(f"network is neither plain XML nor base64 XML: {path}") from exc
    if "<" not in decoded:
        raise ValueError(f"decoded network does not contain XML: {path}")
    return decoded


def network_stats(path_or_xml: str | Path) -> dict:
    """Count routes, lanes, nodes, signals, capture points, car inputs and RSUs."""
    text = decode_network(path_or_xml)
    root = ET.fromstring(text)
    return {
        "routes": sum(1 for _ in root.iter("route")),
        "lanes": sum(1 for _ in root.iter("lane")),
        "nodes": sum(1 for _ in root.iter("node")),
        "signals": sum(1 for _ in root.iter("signalTiming")),
        "capture_points": sum(1 for _ in root.iter("capturePoint")),
        "car_inputs": sum(1 for _ in root.iter("carInput")),
        "rsu": sum(1 for _ in root.iter("rsu")),
    }


def _clean_env(extra: dict[str, str] | None) -> dict[str, str]:
    env = {k: v for k, v in os.environ.items() if not k.startswith("LS_")}
    if extra:
        env.update(extra)
    return env


def _trajectory_rows(text: str) -> dict[str, list[tuple[float, float, float, float]]]:
    import csv
    import io

    buckets: dict[str, list[tuple[float, float, float, float]]] = {}
    reader = csv.DictReader(io.StringIO(text))
    for row in reader:
        if not any(row.values()):
            continue  # traj_diag writes a blank separator every 6000 steps
        try:
            buckets.setdefault(row["vehicle_id"], []).append(
                (float(row["sim_time"]), float(row["x"]), float(row["speed"]), float(row["pos"]))
            )
        except (KeyError, TypeError, ValueError) as exc:
            raise ValueError(f"malformed trajectory row: {row!r}") from exc
    return buckets


def trajectory_stats(text: str) -> dict:
    """Summarize a traj_diag CSV without importing project internals."""
    buckets = _trajectory_rows(text)
    rows = sum(len(v) for v in buckets.values())
    if not buckets:
        return {"rows": 0, "vehicles": 0, "first_vehicle": None, "max_speed": None,
                "min_speed": None, "min_x": None, "max_x": None, "monotonic_first": None,
                "first_duration_s": None}
    first_id = min(buckets, key=lambda vid: buckets[vid][0][0])
    first = sorted(buckets[first_id], key=lambda item: item[0])
    speeds = [item[2] for seq in buckets.values() for item in seq]
    xs = [item[1] for seq in buckets.values() for item in seq]
    monotonic = all(b[1] >= a[1] for a, b in zip(first, first[1:]))
    return {
        "rows": rows,
        "vehicles": len(buckets),
        "first_vehicle": first_id,
        "max_speed": max(speeds) if speeds else None,
        "min_speed": min(speeds) if speeds else None,
        "min_x": min(xs) if xs else None,
        "max_x": max(xs) if xs else None,
        "monotonic_first": monotonic,
        "first_duration_s": first[-1][0] - first[0][0] if len(first) > 1 else 0.0,
        "first_distance_m": first[-1][1] - first[0][1] if len(first) > 1 else 0.0,
    }


def run_traj_diag(exe: str | Path, net: str | Path, end_time: float,
                  env_extra: dict[str, str] | None = None) -> dict:
    """Run one trajectory export and return its SHA256, byte count and trajectory summary."""
    with tempfile.TemporaryDirectory(prefix="liikesim-model-validation-") as tmp:
        out = Path(tmp) / "traj.csv"
        cp = subprocess.run(
            [str(exe), str(net), str(end_time), str(out)],
            capture_output=True, text=True, timeout=600,
            env=_clean_env(env_extra), **no_window(),
        )
        if cp.returncode != 0:
            raise RuntimeError(f"traj_diag failed ({cp.returncode}): {cp.stderr[-500:]}")
        raw = out.read_bytes()
    text = raw.decode("utf-8")
    return {"sha256": hashlib.sha256(raw).hexdigest(), "bytes": len(raw),
            "stats": trajectory_stats(text)}


def check_physical_invariants(stats: dict, route_length_m: float) -> tuple[bool, str]:
    """Check implementation-independent geometric/kinematic bounds on a straight route."""
    if stats.get("rows", 0) == 0 or stats.get("vehicles", 0) == 0:
        return False, "empty trajectory"
    values = [stats.get(key) for key in
              ("max_speed", "min_speed", "min_x", "max_x", "first_duration_s", "first_distance_m")]
    if any(v is None or not math.isfinite(float(v)) for v in values):
        return False, f"non-finite metric in trajectory stats: {values}"
    max_speed, min_speed = stats["max_speed"], stats["min_speed"]
    if max_speed < 0.0 or min_speed < 0.0:
        return False, f"negative speed: {min_speed}..{max_speed}"
    if not stats.get("monotonic_first", False):
        return False, "first vehicle moved backwards"
    min_x, max_x = stats["min_x"], stats["max_x"]
    if min_x < -1e-6 or max_x > route_length_m + 1.0:
        return False, f"position outside route bounds: {min_x}..{max_x} > {route_length_m}"
    if stats["first_duration_s"] <= 0.0 or stats["first_distance_m"] <= 0.0:
        return False, "first vehicle did not advance over time"
    return True, f"位置在[0,{route_length_m:g}]内、车速有限非负、单车前进"


def validate_scenario(scenario: dict, exe: str | Path, end_time: float, repeats: int = 2,
                      runner=None) -> dict:
    """Run one scenario ``repeats`` times and return reproducibility + invariant evidence."""
    path = Path(scenario["path"])
    if not path.is_file():
        if scenario.get("optional"):
            return {"id": scenario["id"], "skipped": True, "reason": f"missing {path}"}
        raise FileNotFoundError(str(path))
    if repeats < 2:
        raise ValueError("repeats must be >= 2 for reproducibility checks")
    run = runner or run_traj_diag
    runs = []
    for _ in range(repeats):
        result = run(exe, path, end_time, scenario.get("env"))
        runs.append(result)
    hashes = [r["sha256"] for r in runs]
    stats = runs[0].get("stats", {})
    physical = None
    if "route_length_m" in scenario:
        physical = check_physical_invariants(stats, float(scenario["route_length_m"]))
    result = {
        "id": scenario["id"], "path": str(path.relative_to(ROOT)),
        "description": scenario["description"],
        "model_accuracy": scenario["model_accuracy"],
        "topology": network_stats(path), "end_time": end_time, "repeats": repeats,
        "hashes": hashes, "sha256": hashes[0], "bytes": runs[0].get("bytes"),
        "reproducible": len(set(hashes)) == 1, "stats": stats,
        "physical_check": None if physical is None else {"ok": physical[0], "detail": physical[1]},
    }
    return result


def build_validation(exe: str | Path, end_time: float = 60.0, repeats: int = 2,
                     scenario_ids: list[str] | None = None, runner=None) -> dict:
    """Run selected scenarios and cross-checks (capture invariance + seed sensitivity)."""
    selected = [s for s in SCENARIOS if scenario_ids is None or s["id"] in scenario_ids]
    if not selected:
        raise ValueError(f"no matching scenarios: {scenario_ids}")
    rows = [validate_scenario(s, exe, end_time, repeats, runner=runner) for s in selected]
    by_id = {r["id"]: r for r in rows if not r.get("skipped")}
    capture = None
    if "m4_with_dcp" in by_id and "m4_with_dcp_sparse" in by_id:
        capture = {
            "same_trajectory": by_id["m4_with_dcp"]["sha256"] == by_id["m4_with_dcp_sparse"]["sha256"],
            "left": by_id["m4_with_dcp"]["sha256"], "right": by_id["m4_with_dcp_sparse"]["sha256"],
        }
    demand = None
    if "synthetic_straight" in by_id and "synthetic_straight_seed7" in by_id:
        demand = {
            "different_trajectory": by_id["synthetic_straight"]["sha256"]
            != by_id["synthetic_straight_seed7"]["sha256"],
        }
    ok = all(r.get("skipped") or r["reproducible"] for r in rows)
    ok = ok and all(r.get("physical_check") is None or r["physical_check"]["ok"] for r in rows)
    if capture is not None:
        ok = ok and capture["same_trajectory"]
    if demand is not None:
        ok = ok and demand["different_trajectory"]
    return {"schema": 1, "end_time": end_time, "repeats": repeats, "scenarios": rows,
            "capture_point_invariance": capture, "demand_seed_sensitivity": demand, "ok": ok}


def render_report(result: dict, command: str = "") -> str:
    """Render a Markdown report from :func:`build_validation` output."""
    lines = [
        "# 跨路网 / 跨场景模型验证（T-1007 / TD-286）",
        "",
        f"生成命令：`{command or 'python tools/model_validation.py --write-report benchmarks/model_validation/REPORT.md'}`",
        f"配置：end_time={result['end_time']} s，每个场景重复 {result['repeats']} 次；只写临时 CSV，不写 `runs/`。",
        "",
        "## 逐场景结果",
        "",
        "| 场景 | 拓扑（路段/车道/节点/信号/采集点/需求/RSU） | SHA256 | 可复现 | 独立检查/适用范围 |",
        "|---|---|---|---|---|",
    ]
    for row in result["scenarios"]:
        if row.get("skipped"):
            lines.append(f"| {row['id']} | — | — | 跳过（{row['reason']}） | — |")
            continue
        t = row["topology"]
        topo = (f"{t['routes']}/{t['lanes']}/{t['nodes']}/{t['signals']}/"
                f"{t['capture_points']}/{t['car_inputs']}/{t['rsu']}")
        extra = ""
        if row.get("physical_check") is not None:
            extra = f"物理检查={'PASS' if row['physical_check']['ok'] else 'FAIL'}（{row['physical_check']['detail']}）；"
        lines.append(
            f"| {row['id']} | {topo} | `{row['sha256'][:16]}…` | "
            f"{'是' if row['reproducible'] else '否'} | {extra}{row['model_accuracy']} |"
        )
    lines += ["", "## 交叉结论", ""]
    cap = result.get("capture_point_invariance")
    if cap is not None:
        lines.append(
            f"- 采集点配置不变性（`m4_with_dcp` vs `m4_with_dcp_sparse`）："
            f"**{'一致' if cap['same_trajectory'] else '不一致'}**（both `{cap['left'][:16]}…`）。"
        )
    dem = result.get("demand_seed_sensitivity")
    if dem is not None:
        lines.append(
            f"- 需求种子敏感性（`synthetic_straight` vs `recorded LS_DEMAND_SEED=7`）："
            f"**{'不同轨迹' if dem['different_trajectory'] else '轨迹相同（需检查种子接线）'}**。"
        )
    lines += [
        "- **模型准确性**：只有 `highM` 有已建立的 7 项轨迹验收带（6/7，唯一未进带 `mean_vehicle_count`）；"
        "其他路网/场景**不声称**通过 7 项带，只报告可复现性与各自明示的独立检查（物理边界、采集点不变性、"
        "需求种子敏感性，以及 M1–M6 协议/命令黄金语料对拍）。",
        "- **独立对照边界**：M1–M6 黄金语料（`gate --full --only corpora`，7/7）覆盖其它拓扑与命令族的"
        "第三方响应契约；它们不等同于完整交通流准确性验收带。",
        "- 合成直路（`tools/golden/model_validation/straight_2lane.xml`）只含 1 条路段/2 车道/120 s 需求，"
        "其物理检查是位置在路段几何内、车速有限非负、单车前进的独立边界，不是完整口径验收；"
        "该合成场景不用于声称速度上限或完整交通流准确性。",
        "",
        "## 适用范围",
        "",
        "- `highM`：G1 指纹与 7 项带适用范围以 `PROJECT_REFERENCE.md` §2.2–2.3 为权威。",
        "- 其他拓扑/场景：可复现性已检查；**模型准确性未建立 7 项带**，用于回归/边界验证而非宣称等价原版。",
        "",
    ]
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    """CLI entry: run validation scenarios and optionally write the Markdown report."""
    ap = argparse.ArgumentParser(description="Cross-network/scenario model validation")
    ap.add_argument("--traj-exe", default=str(ROOT / "target" / "release" / "traj_diag.exe"))
    ap.add_argument("--end-time", type=float, default=60.0)
    ap.add_argument("--repeats", type=int, default=2)
    ap.add_argument("--scenarios", default="", help="comma-separated scenario ids")
    ap.add_argument("--json-out", default="")
    ap.add_argument("--write-report", default="")
    args = ap.parse_args(argv)
    if args.repeats < 2:
        raise ValueError("repeats must be >= 2")
    if not Path(args.traj_exe).is_file():
        print(f"traj_diag executable missing: {args.traj_exe}", file=sys.stderr)
        return 2
    ids = [s.strip() for s in args.scenarios.split(",") if s.strip()] or None
    result = build_validation(args.traj_exe, args.end_time, args.repeats, ids)
    command = "python tools/model_validation.py" + (
        f" --end-time {args.end_time:g} --write-report {args.write_report}" if args.write_report else "")
    report = render_report(result, command)
    if args.write_report:
        Path(args.write_report).write_text(report, encoding="utf-8")
    if args.json_out:
        Path(args.json_out).write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8")
    print(report)
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
