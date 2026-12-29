"""只读校验 0.7.0 合成路网预注册。不会启动仿真、重写锚点或签发正式结论。"""
from __future__ import annotations

import argparse
import importlib
import json
import sys
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Any

_HERE = Path(__file__).resolve().parent
_ROOT = _HERE.parents[3]
if str(_ROOT) not in sys.path:
    sys.path.insert(0, str(_ROOT))

from benchmarks.experiments.demand import decode_network_bytes, encode_network_bytes, network_hashes, sha256_hex
from benchmarks.experiments.profile import canonical_sha256

__all__ = ["PROFILES", "load_profile", "decide", "main"]

# 每份预注册以文件外的 canonical JSON 摘要为准。变更设计须立新版。
PROFILES = {
    "multi_entry_exit_highway": "0ba6721f9a49a3dc72c850ee0c9e98a6289300652f61ab9e27cdace81b24c7f5",
    "consecutive_merge_diverge_highway": "e324e823e36be2a89f16118d968eff05c60c84b24b3fd4c64a1b24b448738354",
    "bottleneck_lane_highway": "9bfb4c347986b86d464c2d109c5dd132d9f29103f7965ce4078e5cb77f970ecd",
    "signalized_intersection": "5d7ae884431e20b242c6d2b2efaf9e1bd17fc8ce7f24388cab4e0afe80fbdf4d",
    "signal_corridor": "ff0177d8dfa44f37409472b8504696c6e751af3e94fd84f6fb3e3ceb94b8394c",
}


def _unique(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    data = dict(pairs)
    if len(data) != len(pairs):
        raise ValueError("JSON 存在重复键")
    return data


def load_profile(name: str, *, root: Path = _ROOT) -> dict[str, Any]:
    """核对独立锚点、采样代码、原网与偏移派生网。文件缺失或漂移时拒绝加载。"""
    if name not in PROFILES:
        raise ValueError(f"未注册的路网 {name}")
    path = root / _HERE.relative_to(_ROOT) / "profiles" / f"{name}.json"
    data = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=_unique)
    if canonical_sha256(data) != PROFILES[name]:
        raise ValueError(f"{name} 预注册摘要不一致")
    for rel, expected in data["source_sha256_lf"].items():
        if sha256_hex((root / rel).read_bytes().replace(b"\r\n", b"\n")) != expected:
            raise ValueError(f"采样或验收代码漂移 {rel}")
    net = data["network"]
    target = root / net["canonical_path"]
    hashes = network_hashes(target)
    if any(net[k] != value for k, value in hashes.items()):
        raise ValueError(f"{name} 路网指纹不一致")
    tool = importlib.import_module("tools." + Path(data["tool"]).stem)
    static = tool.network_static_checks(target)
    topology = static["topology"]
    if tool.NET_REL != net["canonical_path"] or not static["ok"]:
        raise ValueError(f"{name} 静态检查失败")
    for key in ("road_lanes", "nodes", "connectors", "origins", "exits", "signal_nodes", "signal_phases"):
        if key in net and net[key] != topology[key]:
            raise ValueError(f"{name} 拓扑不符 {key}")
    xml = decode_network_bytes(target.read_bytes())
    inputs = [{key: int(row.attrib[key]) for key in ("roadNo", "startTime", "endTime", "volume")}
              for row in ET.fromstring(xml).findall("./carInputs/carInput")]
    if inputs != net["demand_inputs"] or topology["route_share"] != net["route_share_pct"]:
        raise ValueError(f"{name} 需求或路径份额不符")
    if "offset10" in data["arms"]:
        variant = data["arms"]["offset10"]["network_override"]
        text = tool.build_network_xml(downstream_offset=variant["offset_s"])
        raw = encode_network_bytes(text)
        if (len(raw) != variant["bytes"] or sha256_hex(raw) != variant["sha256_wrapper"]
                or sha256_hex(text.encode()) != variant["sha256_decoded"]):
            raise ValueError("下游偏移派生网指纹不一致")
    return data


def decide(name: str, records: dict[str, dict[str, bool]]) -> str:
    """归并已复核的逐组门禁，不验证原始证据。缺项、无效记录或共用 Rust 结果漂移优先判 invalid。"""
    data = load_profile(name)
    criteria = data["acceptance"]
    labels = data["runs"]["java_repeats"]
    if not isinstance(records, dict) or set(records) != set(labels):
        return "invalid"
    integrity = set(criteria["integrity_checks"]) | {"static"}
    required = set(criteria["required_checks"]) | integrity
    integrity.update(k for k in required if k.endswith(("_complete", "_events", "_repro")))
    rust = {k for k in required if k.startswith("rust_")}
    passed = 0
    for row in records.values():
        if not isinstance(row, dict) or set(row) != required or any(type(v) is not bool for v in row.values()):
            return "invalid"
        if not all(row[k] for k in integrity):
            return "invalid"
        passed += all(row.values())
    if any(len({row[k] for row in records.values()}) != 1 for k in rust):
        return "invalid"
    policy = criteria["decision"]
    if passed == len(labels):
        return policy["all_pass"]
    return policy["mixed_java" if passed else "rust_fails_or_no_java_pass"]


def main(argv: list[str] | None = None) -> int:
    """校验一份或全部预注册，逐项报告错误，任一失败返回 1。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", required=True)
    parser.add_argument("--profile", choices=PROFILES)
    args = parser.parse_args(argv)
    failed = False
    for name in ([args.profile] if args.profile else PROFILES):
        try:
            profile = load_profile(name)
        except (ValueError, OSError) as exc:
            print(f"[FAIL] {name} {exc}", file=sys.stderr)
            failed = True
            continue
        print(f"[OK] {name} {profile['status']} {PROFILES[name]}")
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
