"""只读校验 0.7.0 合成路网预注册。不会启动仿真、重写锚点或签发正式结论。"""
from __future__ import annotations

import argparse
import sys
from pathlib import Path
from typing import Any

_HERE = Path(__file__).resolve().parent
_ROOT = _HERE.parents[3]
if str(_ROOT) not in sys.path:
    sys.path.insert(0, str(_ROOT))

from benchmarks.model_validation.synthetic.contract import load_profile_contract


__all__ = ["PROFILES", "load_profile", "decide", "main"]

# 每份预注册以文件外的 canonical JSON 摘要为准。变更设计须立新版。
PROFILES = {
    "multi_entry_exit_highway": "0ba6721f9a49a3dc72c850ee0c9e98a6289300652f61ab9e27cdace81b24c7f5",
    "consecutive_merge_diverge_highway": "e324e823e36be2a89f16118d968eff05c60c84b24b3fd4c64a1b24b448738354",
    "bottleneck_lane_highway": "9bfb4c347986b86d464c2d109c5dd132d9f29103f7965ce4078e5cb77f970ecd",
    "signalized_intersection": "5d7ae884431e20b242c6d2b2efaf9e1bd17fc8ce7f24388cab4e0afe80fbdf4d",
    "signal_corridor": "ff0177d8dfa44f37409472b8504696c6e751af3e94fd84f6fb3e3ceb94b8394c",
}

def load_profile(name: str, *, root: Path = _ROOT) -> dict[str, Any]:
    """核对本版 profile、冻结源码、canonical 网络与（若声明）offset10 派生网。"""
    return load_profile_contract(
        "v1", name, profiles=PROFILES, root=root,
        profile_dir=root / _HERE.relative_to(_ROOT) / "profiles",
    )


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
