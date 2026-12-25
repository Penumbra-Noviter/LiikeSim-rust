"""T-1052: independent multi-scenario evaluation of fixed vs feedback policies.

Runs existing `policy_runner.py` per catalog scenario; does not train DQN.
"""
from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path

__all__ = ["select_scenarios", "aggregate"]

ROOT = Path(__file__).resolve().parents[2]
RUNNER = Path(__file__).with_name("policy_runner.py")
CATALOG = Path(__file__).with_name("scenarios") / "catalog.json"


def select_scenarios(catalog: dict, split: str | None, ids: list[str] | None) -> list[dict]:
    scenes = list(catalog.get("scenarios", []))
    if ids:
        by_id = {scene["id"]: scene for scene in scenes}
        missing = [value for value in ids if value not in by_id]
        if missing:
            raise ValueError(f"unknown scenario ids: {', '.join(missing)}")
        scenes = [by_id[value] for value in ids]
    if split:
        scenes = [scene for scene in scenes if scene.get("split") == split]
    if not scenes:
        raise ValueError("no scenarios selected")
    return scenes


def aggregate(rows: list[dict]) -> dict:
    grouped: dict[str, list[dict]] = {}
    for row in rows:
        grouped.setdefault(row["policy"], []).append(row)
    out = {}
    for policy, items in sorted(grouped.items()):
        values = [float(item["mean_reward"]) for item in items if item.get("mean_reward") is not None]
        out[policy] = {
            "runs": len(items),
            "mean_reward": sum(values) / len(values) if values else None,
            "min_reward": min(values) if values else None,
            "max_reward": max(values) if values else None,
        }
    return out


def run_one(scenario: dict, policy: str, out: Path, port: int) -> dict:
    target = out / scenario["id"] / policy.replace(":", "-")
    cmd = [sys.executable, str(RUNNER), "--out", str(target), "--scenario", scenario["id"],
           "--port", str(port)]
    if policy == "fixed:108":
        cmd += ["--policy", "fixed", "--fixed-speed", "108"]
    elif policy == "feedback:14:17":
        cmd += ["--policy", "feedback", "--feedback-low", "14", "--feedback-high", "17"]
    else:
        raise ValueError(f"unsupported policy {policy}")
    proc = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
    summary_path = target / "summary.json"
    summary = json.loads(summary_path.read_text(encoding="utf-8")) if summary_path.is_file() else {}
    return {
        "scenario_id": scenario["id"],
        "split": scenario.get("split"),
        "policy": policy,
        "exit_code": proc.returncode,
        "mean_reward": summary.get("mean_reward"),
        "windows": summary.get("windows"),
        "speed_limits_kmh": summary.get("speed_limits_kmh"),
        "stderr": proc.stderr[-500:] if proc.returncode else "",
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--split", default="validation")
    parser.add_argument("--scenarios", default="", help="comma-separated ids (overrides split)")
    parser.add_argument("--policies", default="fixed:108,feedback:14:17")
    parser.add_argument("--port", type=int, default=7210)
    args = parser.parse_args(argv)
    out = args.out.resolve()
    if out.exists():
        print(f"error: output exists: {out}", file=sys.stderr)
        return 2
    catalog = json.loads(CATALOG.read_text(encoding="utf-8-sig"))
    ids = [value.strip() for value in args.scenarios.split(",") if value.strip()] or None
    try:
        scenes = select_scenarios(catalog, None if ids else args.split, ids)
        policies = [value.strip() for value in args.policies.split(",") if value.strip()]
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    out.mkdir(parents=True)
    rows = []
    for scene in scenes:
        for index, policy in enumerate(policies):
            rows.append(run_one(scene, policy, out, args.port + index))
    summary = {"split": args.split, "scenarios": [s["id"] for s in scenes],
               "rows": rows, "aggregate": aggregate(rows)}
    (out / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(summary["aggregate"], ensure_ascii=False), flush=True)
    return 0 if all(row["exit_code"] == 0 for row in rows) else 1


if __name__ == "__main__":
    raise SystemExit(main())
