#!/usr/bin/env python
"""把原版 jar 内 ``BOOT-INF/classes/xml/`` 的示例路网转成当前格式并包装进 ``networks/``。

原版示例有两代几何格式：

- 新格式（``trunk-demo-1.xml``）：base64 包装，``geom="[x,y,z;x,y,z]"``，本实现直接可读。
- 旧格式（``typic2leansnode`` / ``typic3leansnode`` / ``typic3Tnode`` / ``trunkdemo``）：明文，
  ``geom="x1,y1,x2,y2"`` 扁平 2D。原版 ``Route.getHeightList``（``Route.java:1053-1065``）按
  ``;`` 分点、按 ``,`` 取 ``s[2]``，对这种值只剩一个点且越界；本实现 ``parse_geom`` 同样按 ``;``
  分段，只得一点后判「折线点数不足 2」丢弃路段。转换规则是把 4 个数字还原成两个 ``z=0`` 的 3D 点。

只处理 4 数字形态。出现其它数字个数的扁平 ``geom`` 时报错退出，避免在 6 数字（2×3D 还是 3×2D）
上发明语义。

用法::

    python tools/import_orig_examples.py --jar <simapp-1.0.2.jar>            # 干跑：只打印
    python tools/import_orig_examples.py --jar <simapp-1.0.2.jar> --write    # 写入 networks/
    python tools/import_orig_examples.py --check                             # 校验入库副本与重算一致

``--check`` 不需要 jar：它比对 ``networks/*.xml`` 的解码字节与转换规则重算结果，供回归使用。
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import re
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_OUT = ROOT / "networks"

#: jar 内文件名 -> (入库文件名, 中文说明)。``vr.xml`` 不是路网，跳过。
EXAMPLES: dict[str, tuple[str, str]] = {
    "typic2leansnode": ("orig_two_lane_cross", "标准两车道十字路口"),
    "typic3leansnode": ("orig_three_lane_cross", "标准三车道十字路口"),
    "typic3Tnode": ("orig_three_lane_t", "标准三车道 T 型路口"),
    "trunkdemo": ("orig_trunk_demo_a", "示例干线一"),
    "trunk-demo-1": ("orig_trunk_demo_b", "示例干线二"),
}

_FLAT_GEOM = re.compile(
    r'geom="(-?\d+(?:\.\d+)?),(-?\d+(?:\.\d+)?),(-?\d+(?:\.\d+)?),(-?\d+(?:\.\d+)?)"'
)


def decode_network(raw: bytes) -> bytes:
    """base64 包装返回解码字节；明文 XML 原样返回。"""
    text = raw.strip()
    if text.startswith(b"<"):
        return raw
    return base64.b64decode(text + b"=" * (-len(text) % 4))


def normalise_legacy_geom(xml: str) -> tuple[str, int]:
    """把旧格式 ``geom="x1,y1,x2,y2"`` 改成 ``geom="[x1,y1,0;x2,y2,0]"``，返回改写条数。"""
    count = 0

    def repl(match: re.Match[str]) -> str:
        nonlocal count
        count += 1
        x1, y1, x2, y2 = match.groups()
        return f'geom="[{x1},{y1},0;{x2},{y2},0]"'

    out = _FLAT_GEOM.sub(repl, xml)
    leftovers = [v for v in re.findall(r'geom="([^"]*)"', out) if not v.startswith("[")]
    if leftovers:
        raise ValueError(f"仍有未转换的扁平 geom（拒绝猜测点分组）: {leftovers[:2]}")
    return out, count


def stats(xml: str) -> dict[str, int]:
    def count(tag: str) -> int:
        return len(re.findall(rf"<{tag}\b", xml))

    return {
        "routes": count("route"),
        "lanes": count("lane"),
        "nodes": count("node"),
        "connectors": count("connector"),
        "car_inputs": count("carInput"),
        "signals": count("signalTiming"),
    }


def build(jar: Path) -> dict[str, bytes]:
    """返回 {入库文件名: base64 单行字节}。"""
    out: dict[str, bytes] = {}
    with zipfile.ZipFile(jar) as archive:
        for source, (target, _) in EXAMPLES.items():
            member = f"BOOT-INF/classes/xml/{source}.xml"
            try:
                raw = archive.read(member)
            except KeyError as exc:
                raise ValueError(f"jar 内缺少 {member}") from exc
            decoded = decode_network(raw)
            try:
                xml = decoded.decode("utf-8")
            except UnicodeDecodeError as exc:
                raise ValueError(f"{member} 不是 UTF-8") from exc
            xml, rewritten = normalise_legacy_geom(xml)
            print(
                f"  {source}: geom 改写 {rewritten} 条，{stats(xml)}",
                file=sys.stderr,
            )
            out[target] = base64.b64encode(xml.encode("utf-8"))
    return out


def write(out_dir: Path, payloads: dict[str, bytes]) -> None:
    for name, data in payloads.items():
        path = out_dir / f"{name}.xml"
        path.write_bytes(data)
        print(f"写入 {path.relative_to(ROOT)}  {len(data)} B  sha256={hashlib.sha256(data).hexdigest()}")


def check(out_dir: Path) -> int:
    """把入库文件解码后按同一规则重算，应逐字节一致（幂等）。"""
    failed = 0
    for _, (name, _) in EXAMPLES.items():
        path = out_dir / f"{name}.xml"
        if not path.is_file():
            print(f"[FAIL] 缺少 {path.relative_to(ROOT)}")
            failed += 1
            continue
        decoded = decode_network(path.read_bytes()).decode("utf-8")
        again, rewritten = normalise_legacy_geom(decoded)
        if again != decoded:
            print(f"[FAIL] {name}: 入库副本再转换仍有 {rewritten} 条旧 geom")
            failed += 1
        else:
            print(f"[OK]   {name}: 已是当前格式，{stats(decoded)}")
    return 0 if failed == 0 else 1


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--jar", type=Path, help="原版 simapp jar（含 BOOT-INF/classes/xml/）")
    ap.add_argument("--out", type=Path, default=DEFAULT_OUT, help=f"输出目录（默认 {DEFAULT_OUT}）")
    ap.add_argument("--write", action="store_true", help="写入输出目录（默认只打印）")
    ap.add_argument("--check", action="store_true", help="校验已入库副本（不需要 --jar）")
    args = ap.parse_args(argv)
    if args.check:
        return check(args.out)
    if not args.jar or not args.jar.is_file():
        ap.error("--jar 必填且必须是存在的文件（或用 --check 校验入库副本）")
    payloads = build(args.jar)
    if args.write:
        write(args.out, payloads)
    else:
        for name, data in payloads.items():
            print(f"{name}.xml  {len(data)} B  sha256={hashlib.sha256(data).hexdigest()}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
