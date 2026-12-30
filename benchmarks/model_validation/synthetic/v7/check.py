"""Read-only validator and decision rules for synthetic v7 (signal corridor)."""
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

__all__ = ["PROFILE_ROOT", "PROFILES", "load_profile", "decide", "main"]

PROFILE_ROOT = "benchmarks/model_validation/synthetic/v7/profiles"
PROFILES = {"signal_corridor": "fecedb1081e9534432a2c3b9bf338abf6f9473617bab1a1244c4036872c5efc4"}


def _unique(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    data = dict(pairs)
    if len(data) != len(pairs):
        raise ValueError("JSON 存在重复键")
    return data


def load_profile(name: str, *, root: Path = _ROOT) -> dict[str, Any]:
    """核对 v7 profile、冻结源码、canonical 网络和派生偏移网络。"""
    if name not in PROFILES:
        raise ValueError(f"未注册的 v7 路网 {name}")
    path = root / PROFILE_ROOT / f"{name}.json"
    data = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=_unique)
    if canonical_sha256(data) != PROFILES[name]:
        raise ValueError(f"{name} v7 预注册摘要不一致")
    for rel, expected in data["source_sha256_lf"].items():
        if sha256_hex((root / rel).read_bytes().replace(b"\r\n", b"\n")) != expected:
            raise ValueError(f"v7 采样或验收代码漂移 {rel}")
    net = data["network"]
    target = root / net["canonical_path"]
    hashes = network_hashes(target)
    if any(net[key] != value for key, value in hashes.items()):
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
        text = tool.build_network_xml(downstream_offset=int(variant["offset_s"]))
        raw = encode_network_bytes(text)
        if (len(raw) != variant["bytes"] or sha256_hex(raw) != variant["sha256_wrapper"]
                or sha256_hex(text.encode()) != variant["sha256_decoded"]):
            raise ValueError("下游偏移派生网指纹不一致")
    return data


def decide(name: str, records: dict[str, dict[str, bool]]) -> str:
    """归并 v7 逐重复与组级门禁；恢复需求不足或部分失败归 inconclusive。"""
    data = load_profile(name)
    criteria = data["acceptance"]
    labels = data["runs"]["java_repeats"]
    if not isinstance(records, dict) or set(records) != set(labels):
        return "invalid"
    required = set(criteria["required_checks"]) | set(criteria["integrity_checks"])
    integrity = set(criteria["integrity_checks"]) | {"static"}
    integrity.update(k for k in required if k.endswith(("_complete", "_events", "_repro")))
    for row in records.values():
        if not isinstance(row, dict) or set(row) != required or any(type(v) is not bool for v in row.values()):
            return "invalid"
        if not all(row[k] for k in integrity):
            return "invalid"
    rust = {k for k in required if k.startswith("rust_")}
    if any(len({row[k] for row in records.values()}) != 1 for k in rust):
        return "invalid"
    if any(not row[k] for row in records.values() for k in rust):
        return "not_supported"
    hard = required - {"java_recovery_demand_observed"}
    hard_passed = sum(all(row[k] for k in hard) for row in records.values())
    demand_ok = all(row.get("java_recovery_demand_observed") for row in records.values())
    if hard_passed == len(labels) and demand_ok:
        return "supported"
    if hard_passed == 0:
        return "not_supported"
    return "inconclusive"


def main(argv: list[str] | None = None) -> int:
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
