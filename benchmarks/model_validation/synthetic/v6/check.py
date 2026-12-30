"""Read-only validator and decision rules for synthetic v6 (multi-entry highway)."""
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


__all__ = ["PROFILE_ROOT", "PROFILES", "load_profile", "decide", "main"]

PROFILE_ROOT = "benchmarks/model_validation/synthetic/v6/profiles"
PROFILES = {"multi_entry_exit_highway": "6b1ccc9d8cf7d3f3d559b9bf4309da1dcfe6d9b601110ae3e56989109ad14cd3"}

def load_profile(name: str, *, root: Path = _ROOT) -> dict[str, Any]:
    """核对本版 profile、冻结源码、canonical 网络与（若声明）offset10 派生网。"""
    return load_profile_contract(
        "v6", name, profiles=PROFILES, root=root, profile_dir=root / PROFILE_ROOT
    )


def decide(name: str, records: dict[str, dict[str, bool]]) -> str:
    """归并 v6 逐重复与组级门禁；invalid 优先，组级部分失败归 inconclusive。"""
    data = load_profile(name)
    criteria = data["acceptance"]
    labels = data["runs"]["java_repeats"]
    if not isinstance(records, dict) or set(records) != set(labels):
        return "invalid"
    integrity = set(criteria["integrity_checks"]) | {"static"}
    required = set(criteria["required_checks"]) | set(criteria["integrity_checks"])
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
    if any(not row.get("java_control_response") for row in records.values()):
        return "not_supported"
    passed = sum(all(row.values()) for row in records.values())
    if passed == len(labels):
        return "supported"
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
