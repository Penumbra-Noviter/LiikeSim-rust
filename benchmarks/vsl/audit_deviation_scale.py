"""Read-only deviation-scale vs archived strategy-effect pre-analysis (TD-357).

Reads local archived runs (``runs/vsl208``, ``runs/vsl209``, ``runs/b273`` and
``runs/strategy_identification_*``) and prints a small exploratory summary.
No simulation is started and no kernel/default path is touched.
"""
from __future__ import annotations

import argparse
import csv
import json
import statistics
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]

__all__ = ["audit", "main"]

# Documented current deviations from PROJECT_REFERENCE.md §2.1-§2.2.
_DEV_MEAN_VEHICLE_CURRENT = 44.603
_DEV_MEAN_VEHICLE_ORIGINAL = 48.653
_DEV_E2E_REWARD_CURRENT = -6.0457
_DEV_E2E_REWARD_ORIGINAL_RUNS = [-1.427, -2.151, -3.727, -4.156, -4.608]


def _read_csv(path: Path) -> list[dict]:
    with path.open(encoding="utf-8-sig", newline="") as handle:
        return list(csv.DictReader(handle))


def _mean(values: list[float]) -> float:
    return statistics.fmean(values) if values else float("nan")


def _sd(values: list[float]) -> float | None:
    return statistics.stdev(values) if len(values) > 1 else None


def _deviations() -> dict:
    original_reward = _mean(_DEV_E2E_REWARD_ORIGINAL_RUNS)
    return {
        "mean_vehicle_count": {
            "current": _DEV_MEAN_VEHICLE_CURRENT,
            "original": _DEV_MEAN_VEHICLE_ORIGINAL,
            "gap": _DEV_MEAN_VEHICLE_CURRENT - _DEV_MEAN_VEHICLE_ORIGINAL,
            "gap_pct_of_original": 100.0 * (
                _DEV_MEAN_VEHICLE_CURRENT - _DEV_MEAN_VEHICLE_ORIGINAL) / _DEV_MEAN_VEHICLE_ORIGINAL,
            "source": "PROJECT_REFERENCE.md §2.1-§2.2",
        },
        "e2e_mean_reward": {
            "current": _DEV_E2E_REWARD_CURRENT,
            "original_runs": _DEV_E2E_REWARD_ORIGINAL_RUNS,
            "original_mean": original_reward,
            "original_sd": _sd(_DEV_E2E_REWARD_ORIGINAL_RUNS),
            "gap": _DEV_E2E_REWARD_CURRENT - original_reward,
            "source": "PROJECT_REFERENCE.md §2.2 / §5.1",
        },
    }


def _fixed_speed_matrix(runs: Path) -> dict:
    path = runs / "vsl208/cases.csv"
    if not path.exists():
        return {"available": False, "path": str(path)}
    rows = _read_csv(path)
    by_demand: dict[str, dict[str, dict]] = {}
    for row in rows:
        by_demand.setdefault(row["demand_pct"], {}).setdefault(row["speed_kmh"], {})[
            row["seed"]] = row
    out: dict = {"available": True, "path": "runs/vsl208/cases.csv", "demands": {}}
    for demand, by_speed in sorted(by_demand.items(), key=lambda kv: int(kv[0])):
        entry = {"speeds": {}}
        for speed, by_seed in sorted(by_speed.items(), key=lambda kv: -int(kv[0])):
            rewards = [float(r["reward"]) for r in by_seed.values()]
            exits = [float(r["exits"]) for r in by_seed.values()]
            remaining = [float(r["remaining"]) for r in by_seed.values()]
            entry["speeds"][speed] = {
                "n": len(by_seed),
                "reward_mean": _mean(rewards),
                "reward_sd": _sd(rewards),
                "exits_mean": _mean(exits),
                "exits_sd": _sd(exits),
                "remaining_mean": _mean(remaining),
            }
        base = by_speed.get("108", {})
        for speed in ("90", "60"):
            arm = by_speed.get(speed, {})
            shared = sorted(set(base) & set(arm))
            if shared:
                reward_deltas = [float(arm[s]["reward"]) - float(base[s]["reward"])
                                 for s in shared]
                exit_deltas = [float(arm[s]["exits"]) - float(base[s]["exits"])
                               for s in shared]
                entry[f"delta_{speed}_vs_108"] = {
                    "shared_seeds": shared,
                    "reward_deltas": reward_deltas,
                    "exit_deltas": exit_deltas,
                    "reward_mean": _mean(reward_deltas),
                    "exits_mean": _mean(exit_deltas),
                }
        out["demands"][demand] = entry
    return out


def _cross_engine(runs: Path) -> dict:
    out: dict = {}
    for name, rel in (("n3", "vsl209/comparison_n3/cross_summary.csv"),
                      ("n9", "vsl209/comparison/cross_summary.csv")):
        path = runs / rel
        if not path.exists():
            continue
        rows = _read_csv(path)
        table: dict[str, dict[str, dict]] = {}
        for row in rows:
            table.setdefault(row["engine"], {})[row["speed_kmh"]] = {
                "n": int(float(row["n"])),
                "exits_mean": float(row["exits_mean"]),
                "reward_mean": float(row["reward_mean"]),
                "stops_mean": float(row["stops_mean"]),
                "reward_delta_vs_108": float(row["reward_delta_vs_108"]),
                "exits_delta_vs_108": float(row["exits_delta_vs_108"]),
            }
        gaps = {}
        for speed in ("60", "90", "108"):
            if "rust" in table and "java" in table \
                    and speed in table["rust"] and speed in table["java"]:
                gaps[speed] = {
                    "reward_rust_minus_java":
                        table["rust"][speed]["reward_mean"] - table["java"][speed]["reward_mean"],
                    "exits_rust_minus_java":
                        table["rust"][speed]["exits_mean"] - table["java"][speed]["exits_mean"],
                }
        out[name] = {
            "path": f"runs/{rel}",
            "engines": table,
            "cross_gap_rust_minus_java": gaps,
        }
    return out


def _b273(runs: Path) -> dict:
    base = runs / "b273/test"
    if not base.exists():
        return {"available": False}
    scenes = {}
    for scene in ("burst-a", "burst-b", "ramp-a", "ramp-b", "steady-a", "steady-b"):
        def obs(arm: str):
            p = base / f"test-{scene}-{arm}/observer.json"
            return json.loads(p.read_text(encoding="utf-8")) if p.exists() else None

        o_base, o_fb = obs("fixed108"), obs("feedback-14-17")
        if not o_base or not o_fb:
            continue
        c_base = o_base["vehicle_seconds_control"] + o_base["pending_vehicle_seconds"]
        c_fb = o_fb["vehicle_seconds_control"] + o_fb["pending_vehicle_seconds"]
        summary_path = base / f"test-{scene}-feedback-online/summary.json"
        summary = (json.loads(summary_path.read_text(encoding="utf-8"))
                   if summary_path.exists() else None)
        scenes[scene] = {
            "cost_fixed108": c_base,
            "cost_feedback": c_fb,
            "cost_change_pct": 100.0 * (c_fb - c_base) / c_base,
            "mean_in_net_delta": (
                o_fb["vehicle_seconds_control"] - o_base["vehicle_seconds_control"]) / 3420.0,
            "feedback_reward": summary["mean_reward"] if summary else None,
            "feedback_exits": summary["downstream_exit_count"] if summary else None,
        }
    return {"available": bool(scenes), "path": "runs/b273/test", "scenes": scenes}


def _strategy_identification(runs: Path) -> dict:
    path = runs / "strategy_identification_v1_1/metrics.out"
    if not path.exists():
        return {"available": False}
    raw = path.read_text(encoding="utf-8")
    entries, _ = json.JSONDecoder().raw_decode(raw)
    by_scene: dict[str, dict[str, dict]] = {}
    for entry in entries:
        by_scene.setdefault(entry["scene"], {})[entry["policy"]] = entry
    out: dict = {"available": True,
                 "path": "runs/strategy_identification_v1_1/metrics.out",
                 "scenes": {}}
    summary_root = runs / "strategy_identification_v1"
    for scene, arms in sorted(by_scene.items()):
        base = arms.get("fixed-108")
        if not base:
            continue
        scene_out: dict = {"fixed108": {
            "cost": base["cost"], "exits": base["exits"],
            "mean_in_net": base["vehicle_seconds"] / 3420.0,
        }}
        for arm in ("fixed-90", "feedback-14-17"):
            if arm not in arms:
                continue
            r = arms[arm]
            summary_path = summary_root / scene / f"{arm}-online/summary.json"
            base_summary_path = summary_root / scene / "fixed-108-online/summary.json"
            reward_change = None
            if summary_path.exists() and base_summary_path.exists():
                rw = json.loads(summary_path.read_text(encoding="utf-8"))["mean_reward"]
                bw = json.loads(base_summary_path.read_text(encoding="utf-8"))["mean_reward"]
                reward_change = rw - bw
            scene_out[arm] = {
                "cost": r["cost"],
                "cost_change_pct": 100.0 * (r["cost"] - base["cost"]) / base["cost"],
                "exits_change_pct": 100.0 * (r["exits"] - base["exits"]) / base["exits"],
                "mean_in_net_delta": (
                    r["vehicle_seconds"] - base["vehicle_seconds"]) / 3420.0,
                "reward_change_vs_fixed108": reward_change,
            }
        out["scenes"][scene] = scene_out
    return out


def audit(runs: Path) -> dict:
    return {
        "scope": (
            "exploratory read-only pre-analysis; uses local runs/ archives; "
            "no new simulation, no Java, no training"),
        "deviations": _deviations(),
        "fixed_speed_matrix": _fixed_speed_matrix(runs),
        "cross_engine": _cross_engine(runs),
        "b273_test": _b273(runs),
        "strategy_identification": _strategy_identification(runs),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", default=str(ROOT / "runs"))
    parser.add_argument("--out", default=None)
    args = parser.parse_args()
    result = audit(Path(args.runs))
    text = json.dumps(result, ensure_ascii=False, indent=2)
    if args.out:
        Path(args.out).write_text(text + "\n", encoding="utf-8")
    else:
        print(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
