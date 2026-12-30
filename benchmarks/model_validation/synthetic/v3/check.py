"""只读校验 signalized_intersection v3 预注册。"""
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

PROFILE_ROOT = "benchmarks/model_validation/synthetic/v3/profiles"
PROFILES = {"signalized_intersection": "8a50fd719d66607238b84320e22ebf1637942ad6bcddcc962f98eee27b610523"}

def load_profile(name: str, *, root: Path = _ROOT) -> dict[str, Any]:
    """核对本版 profile、冻结源码、canonical 网络与（若声明）offset10 派生网。"""
    return load_profile_contract(
        "v3", name, profiles=PROFILES, root=root, profile_dir=root / PROFILE_ROOT
    )


def decide(name: str, records: dict[str, dict[str, bool]]) -> str:
    """归并 v3 逐组门禁，沿用 v2 的 invalid 优先与混合判定语义。"""
    data = load_profile(name)
    criteria = data["acceptance"]
    labels = data["runs"]["java_repeats"]
    if not isinstance(records, dict) or set(records) != set(labels):
        return "invalid"
    integrity = set(criteria["integrity_checks"]) | {"static"}
    required = set(criteria["required_checks"]) | integrity
    integrity.update(k for k in required if k.endswith(("_complete", "_events", "_repro")))
    rust = {key for key in required if key.startswith("rust_")}
    passed = 0
    for row in records.values():
        if not isinstance(row, dict) or set(row) != required or any(type(value) is not bool for value in row.values()):
            return "invalid"
        if not all(row[key] for key in integrity):
            return "invalid"
        passed += all(row.values())
    if any(len({row[key] for row in records.values()}) != 1 for key in rust):
        return "invalid"
    policy = criteria["decision"]
    if passed == len(labels):
        return policy["all_pass"]
    return policy["mixed_java" if passed else "rust_fails_or_no_java_pass"]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", required=True)
    args = parser.parse_args(argv)
    try:
        profile = load_profile("signalized_intersection")
    except (ValueError, OSError) as exc:
        print(f"[FAIL] signalized_intersection {exc}", file=sys.stderr)
        return 1
    print(f"[OK] signalized_intersection {profile['status']} {PROFILES['signalized_intersection']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
