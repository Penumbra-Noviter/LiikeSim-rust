#!/usr/bin/env python
"""路网口径 profile 生成向导：从命令行参数产出 ``benchmarks/vsl/networks/<id>.json``。

为什么需要它：profile 目前是手写 JSON，字段多（网指纹、四类拓扑角色、九项训练观测
参数、per-network 冻结时序），手写容易漏、漏了要到 ``load_network_profile`` 装载期才
报。本工具把校验前移到生成时，并在写盘前用同一装载函数自检一次。

用法（以 multi_entry_exit 为样本）::

    python tools/profile_wizard.py --net networks/multi_entry_exit_highway.xml \\
        --id multi_entry_exit --edges 1 2 --mainline-lanes 1 2 --target 3 \\
        --ramp-edge 5 --ramp-extension-edge 2 --ramp-extension-lane 3 \\
        --downstream-edge 4 --throughput-edge 4 --rsu-id RSU_1 \\
        --topology "1:mainline:2" "5:ramp:1" "2:mainline:3:accel=3" "3:merge:3" \\
                   "4:downstream:2" "6:downstream:1" \\
        --out benchmarks/vsl/networks/multi_entry_exit.json

``--refresh <profile>`` 重算既有 profile 的 ``bytes`` 与 ``sha256_file``（网改了要同步
指纹时用），其余字段原样保留。``--check`` 只校验既有 profile，不写盘。
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import json
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT / "benchmarks" / "vsl") not in sys.path:
    sys.path.insert(0, str(ROOT / "benchmarks" / "vsl"))
import plan_contract as pc  # noqa: E402

__all__ = ["PROFILE_ROLES", "decode_network", "network_facts", "build_profile",
           "refresh_profile", "write_profile"]

PROFILE_ROLES = ("mainline", "ramp", "merge", "downstream")


def decode_network(path: Path) -> str:
    """base64 包装返回解码 XML；明文原样返回。"""
    raw = path.read_bytes()
    text = raw.strip()
    if text.startswith(b"<"):
        return raw.decode("utf-8")
    return base64.b64decode(text + b"=" * (-len(text) % 4)).decode("utf-8")


def network_facts(path: Path) -> dict:
    """返回 ``{roads: {road: lanes}, rsu_ids: [...]}``，用于生成期校验。"""
    root = ET.fromstring(decode_network(path))
    roads: dict[int, int] = {}
    for route in root.iter("route"):
        road_no = route.get("roadNo")
        if road_no is None:
            continue
        roads[int(road_no)] = int(route.get("laneNum") or 0)
    rsu_ids = [rsu.get("rsuName") for rsu in root.iter("rsu") if rsu.get("rsuName")]
    return {"roads": roads, "rsu_ids": rsu_ids}


def parse_topology(specs: list[str]) -> list[dict]:
    """``road:role:lanes[:accel=N]`` 或 ``road:role:lanes[:accel]`` → topology 列表。"""
    rows: list[dict] = []
    for spec in specs:
        parts = spec.split(":")
        if len(parts) < 3:
            raise ValueError(f"topology 项须为 road:role:lanes[:accel]，实际 {spec!r}")
        road, role, lanes = int(parts[0]), parts[1], int(parts[2])
        if role not in PROFILE_ROLES:
            raise ValueError(f"未知角色 {role!r}，允许 {PROFILE_ROLES}")
        row: dict = {"road": road, "lanes": lanes, "role": role}
        if len(parts) >= 4:
            accel = parts[3]
            if accel.startswith("accel="):
                accel = accel[len("accel="):]
            row["acceleration_lane"] = int(accel)
        rows.append(row)
    return rows


def build_profile(args: argparse.Namespace) -> dict:
    """按 CLI 参数构造 profile dict（未写盘）。"""
    net = Path(args.net)
    if not net.is_file():
        raise ValueError(f"路网不存在：{net}")
    facts = network_facts(net)
    if not facts["roads"]:
        raise ValueError(f"路网没有任何 route：{net}")
    topology = parse_topology(args.topology) if args.topology else []
    if not topology:
        raise ValueError("--topology 必填（四类角色各至少一项）")
    roles = {row["role"] for row in topology}
    if roles != set(PROFILE_ROLES):
        raise ValueError(f"topology 必须覆盖四类角色，实际 {sorted(roles)}")
    for row in topology:
        if row["road"] not in facts["roads"]:
            raise ValueError(f"topology road {row['road']} 不在路网内：{sorted(facts['roads'])}")
        if not 1 <= row["lanes"] <= facts["roads"][row["road"]]:
            raise ValueError(
                f"road {row['road']} 声明 {row['lanes']} 车道，路网只有 "
                f"{facts['roads'][row['road']]}"
            )
        if "acceleration_lane" in row and not 1 <= row["acceleration_lane"] <= row["lanes"]:
            raise ValueError(
                f"road {row['road']} 的加速车道 {row['acceleration_lane']} 超出 1..{row['lanes']}"
            )
    if args.rsu_id and facts["rsu_ids"] and args.rsu_id not in facts["rsu_ids"]:
        raise ValueError(f"rsu_id {args.rsu_id!r} 不在路网内：{facts['rsu_ids']}")
    # 训练程序的区域校验只在它的 argparse 里做，profile 装载期不查；向导必须同口径前移。
    if args.ramp_extension_lane in args.mainline_lanes:
        raise ValueError(
            f"ramp_extension_lane {args.ramp_extension_lane} 不能落在 mainline_lanes "
            f"{args.mainline_lanes}（训练程序会拒绝该配置）"
        )
    if args.ramp_edge == args.downstream_edge:
        raise ValueError(
            f"ramp_edge 与 downstream_edge 不能相同（{args.ramp_edge}）"
        )
    if args.ramp_extension_edge not in args.edges:
        raise ValueError(
            f"ramp_extension_edge {args.ramp_extension_edge} 必须在 edges {args.edges} 内"
        )
    raw = net.read_bytes()
    timing = dict(pc.default_timing())
    if args.throughput_edge is not None:
        timing["throughput_edge"] = args.throughput_edge
    trainer = {
        "rsu_id": args.rsu_id,
        "edges": list(args.edges),
        "mainline_lanes": list(args.mainline_lanes),
        "target": list(args.target),
        "ramp_edge": args.ramp_edge,
        "ramp_extension_edge": args.ramp_extension_edge,
        "ramp_extension_lane": args.ramp_extension_lane,
        "downstream_edge": args.downstream_edge,
    }
    return {
        "schema_version": 1,
        "network_id": args.id,
        "canonical_path": net.as_posix(),
        "bytes": len(raw),
        "sha256_file": hashlib.sha256(raw).hexdigest(),
        "topology": topology,
        "trainer": trainer,
        "timing": timing,
    }


def write_profile(profile: dict, out: Path) -> None:
    """先写到临时文件用装载函数自检，再原子替换目标。"""
    text = json.dumps(profile, ensure_ascii=False, indent=2) + "\n"
    with tempfile.TemporaryDirectory(prefix="profile-wizard-") as tmp:
        probe = Path(tmp) / "profile.json"
        probe.write_text(text, encoding="utf-8")
        pc.load_network_profile(probe)  # 与运行时同一套校验，失败即抛
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(text, encoding="utf-8")


def refresh_profile(profile_path: Path) -> dict:
    """重算 ``bytes`` 与 ``sha256_file``，其余字段原样保留。"""
    data = json.loads(profile_path.read_text(encoding="utf-8"))
    net = ROOT / data["canonical_path"] if not Path(data["canonical_path"]).is_absolute() \
        else Path(data["canonical_path"])
    if not net.is_file():
        raise ValueError(f"profile 引用的路网不存在：{net}")
    raw = net.read_bytes()
    data["bytes"] = len(raw)
    data["sha256_file"] = hashlib.sha256(raw).hexdigest()
    return data


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--net", help="路网文件（base64 或明文）")
    ap.add_argument("--id", help="network_id")
    ap.add_argument("--edges", type=int, nargs="+", help="训练观测 edges（主线入口路段）")
    ap.add_argument("--mainline-lanes", type=int, nargs="+", dest="mainline_lanes")
    ap.add_argument("--target", type=int, nargs="+")
    ap.add_argument("--ramp-edge", type=int, dest="ramp_edge")
    ap.add_argument("--ramp-extension-edge", type=int, dest="ramp_extension_edge")
    ap.add_argument("--ramp-extension-lane", type=int, dest="ramp_extension_lane")
    ap.add_argument("--downstream-edge", type=int, dest="downstream_edge")
    ap.add_argument("--throughput-edge", type=int, dest="throughput_edge")
    ap.add_argument("--rsu-id", default="RSU_1", dest="rsu_id")
    ap.add_argument("--topology", nargs="+", default=[],
                    help='road:role:lanes[:accel=N]，例 "2:mainline:3:accel=3"')
    ap.add_argument("--out", type=Path, help="输出 profile 路径")
    ap.add_argument("--refresh", type=Path, help="重算既有 profile 的指纹后写回")
    ap.add_argument("--check", type=Path, help="只校验既有 profile（装载 + 指纹核对）")
    args = ap.parse_args(argv)

    if args.check:
        pc.load_network_profile(args.check)
        original = json.loads(args.check.read_text(encoding="utf-8"))
        current = refresh_profile(args.check)
        if (original["bytes"], original["sha256_file"]) != (
                current["bytes"], current["sha256_file"]):
            raise ValueError(f"{args.check} 的路网指纹已过期：{current['canonical_path']}")
        print(f"[OK] {args.check}：指纹与 {current['canonical_path']} 一致")
        return 0
    if args.refresh:
        data = refresh_profile(args.refresh)
        write_profile(data, args.refresh)
        print(f"[OK] 已刷新 {args.refresh}：bytes={data['bytes']} sha256={data['sha256_file'][:16]}…")
        return 0
    missing = [name for name in ("net", "id", "edges", "mainline_lanes", "target",
                                 "ramp_edge", "ramp_extension_edge", "ramp_extension_lane",
                                 "downstream_edge", "out")
               if getattr(args, name) in (None, [])]
    if missing:
        ap.error(f"生成模式缺少参数：{', '.join('--' + m.replace('_', '-') for m in missing)}")
    profile = build_profile(args)
    write_profile(profile, args.out)
    print(f"[OK] 写入 {args.out}：{profile['network_id']} "
          f"bytes={profile['bytes']} sha256={profile['sha256_file'][:16]}…")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
