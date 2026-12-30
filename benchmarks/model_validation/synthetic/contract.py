"""合成路网预注册的共享加载/校验内核（v1–v7 的 ``check.py`` 只留数据与判定）。

七份版本化 ``check.py`` 里「读 profile → 校验 canonical 摘要 → 校验冻结源码哈希 →
校验路网指纹 → 跑工具的静态检查 → 比对拓扑/需求/路径份额 → 校验 offset10 派生网」
逐字相同，此前各写一份；改一处校验（例如新增拓扑键）会静默漏检其余版本。
本模块是这段加载/校验的唯一实现，版本差异只通过参数（版本标签、profile 目录、
``PROFILES`` 摘要表）表达；每版的 ``decide`` 判定规则仍留在各自的 ``check.py``。

不启动仿真、不写锚点、不改预注册：只读。
"""

from __future__ import annotations

import importlib
import json
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Any, Mapping

from benchmarks.experiments.demand import (
    decode_network_bytes,
    encode_network_bytes,
    network_hashes,
    sha256_hex,
)
from benchmarks.experiments.profile import canonical_sha256

__all__ = ["TOPOLOGY_KEYS", "load_profile_contract", "load_unique_json"]

#: profile 的 ``network`` 里允许出现、且必须与工具静态检查一致的拓扑键。
TOPOLOGY_KEYS = (
    "road_lanes",
    "nodes",
    "connectors",
    "origins",
    "exits",
    "signal_nodes",
    "signal_phases",
)


def load_unique_json(path: Path) -> dict[str, Any]:
    """读取 JSON 并拒绝重复键（``dict`` 默认静默保留最后一条，预注册不允许）。"""
    def _unique(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
        data = dict(pairs)
        if len(data) != len(pairs):
            raise ValueError("JSON 存在重复键")
        return data

    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=_unique)


def load_profile_contract(
    version: str,
    name: str,
    *,
    profiles: Mapping[str, str],
    root: Path,
    profile_dir: Path,
) -> dict[str, Any]:
    """按版本加载并校验一份合成路网预注册；任一指纹/拓扑/需求不符都抛 ``ValueError``。

    ``version`` 只用于错误串（``v2`` 之类）；``profiles`` 是该版本登记的
    ``name → canonical JSON SHA-256`` 表；``profile_dir`` 是 profile JSON 所在目录。
    """
    if name not in profiles:
        raise ValueError(f"未注册的 {version} 路网 {name}")
    data = load_unique_json(profile_dir / f"{name}.json")
    if canonical_sha256(data) != profiles[name]:
        raise ValueError(f"{name} {version} 预注册摘要不一致")
    for rel, expected in data["source_sha256_lf"].items():
        actual = sha256_hex((root / rel).read_bytes().replace(b"\r\n", b"\n"))
        if actual != expected:
            raise ValueError(f"{version} 采样或验收代码漂移 {rel}")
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
    for key in TOPOLOGY_KEYS:
        if key in net and net[key] != topology[key]:
            raise ValueError(f"{name} 拓扑不符 {key}")
    xml = decode_network_bytes(target.read_bytes())
    inputs = [
        {key: int(row.attrib[key]) for key in ("roadNo", "startTime", "endTime", "volume")}
        for row in ET.fromstring(xml).findall("./carInputs/carInput")
    ]
    if inputs != net["demand_inputs"] or topology["route_share"] != net["route_share_pct"]:
        raise ValueError(f"{name} 需求或路径份额不符")
    if "offset10" in data["arms"]:
        variant = data["arms"]["offset10"]["network_override"]
        text = tool.build_network_xml(downstream_offset=int(variant["offset_s"]))
        raw = encode_network_bytes(text)
        if (
            len(raw) != variant["bytes"]
            or sha256_hex(raw) != variant["sha256_wrapper"]
            or sha256_hex(text.encode()) != variant["sha256_decoded"]
        ):
            raise ValueError("下游偏移派生网指纹不一致")
    return data
