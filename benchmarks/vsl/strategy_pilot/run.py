"""Run or recheck the preregistered two-network pilot from the repository root."""

from __future__ import annotations

import argparse
import csv
import hashlib
import json
import math
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path[:0] = [str(HERE.parent), str(ROOT)]
import control_policy as cp
import sweep

from benchmarks.experiments import derive_demand, load_profile
from benchmarks.experiments.profile import file_sha256

__all__ = []
EXE = (
    ROOT
    / "target/release/examples"
    / ("strategy_pilot.exe" if sys.platform == "win32" else "strategy_pilot")
)
ARMS = ("108", "90", "feedback")


def _inputs():
    high = (ROOT / "networks/highM.xml").read_bytes()
    ramp = load_profile(
        "ramp_merging",
        preregistration_path=Path(
            "benchmarks/model_validation/ramp_cross_engine/preregistration_v4.json"
        ),
    )
    for network in ("highM", "ramp_merging"):
        for level, pct in zip(("low", "critical", "high"), (75, 90, 125)):
            data = (
                sweep.demand_net(high, pct)
                if network == "highM"
                else derive_demand(ramp, "d_" + level).wrapper_bytes
            )
            for rep in ("A", "B"):
                yield network, level, rep, data


def _measure(rows, network, arm):
    start, count = (1800, 114) if network == "highM" else (1, 8)
    if [r["tick"] for r in rows] != [start + 300 * i for i in range(count + 1)]:
        raise ValueError("missing, duplicate or mistimed window")
    policy = (
        {"type": "feedback", "low_ms": 14, "high_ms": 17}
        if arm in ("feedback", "floor90")
        else {"type": "fixed", "speed_kmh": int(arm)}
    )
    current, merge, exited, active, changes = 108, None, 0, 0, 0
    clipped = 0
    for i, row in enumerate(rows):
        if any(
            type(v) not in (int, float) or not math.isfinite(v) or v < 0
            for k, v in row.items()
            if not (k == "merge_ms" and v is None)
        ):
            raise ValueError("invalid measurement")
        target = cp.decide(policy, {"mergeMeanSpeedMs": merge}, current)[1] if i else 108
        traffic = row["vehicle_ticks"] + row["waiting_ticks"] > 0
        if arm == "floor90" and target < 90:
            clipped += traffic
            target = 90
        exited += row["exits"]
        if row["kmh"] != target or exited + row["remaining"] != row["entered_total"]:
            raise ValueError("action or conservation mismatch")
        if i and target != 108 and traffic:
            active += 1
        changes += target != current
        current, merge = target, row["merge_ms"] if i else None

    def total(key):
        return sum(r[key] for r in rows[1:])

    vehicles, pending, exits = total("vehicle_ticks"), total("waiting_ticks"), total("exits")
    if not vehicles or not exits or not total("trip_ticks"):
        raise ValueError("empty traffic sample")
    return {
        "cost_s": (vehicles + pending) / 10,
        "exits": exits,
        "in_net": vehicles / (count * 300),
        "waiting": pending / (count * 300),
        "speed_ms": total("speed_sum_um_s") / (1e6 * vehicles),
        "trip_s": total("trip_ticks") / (10 * exits),
        "remaining": rows[-1]["remaining"],
        "pending": rows[-1]["pending"],
        "active_windows": active,
        "changes": changes,
        "clipped_windows": clipped,
    }


def _classify(pairs):
    if any(p["loss_pct"] > 2 for p in pairs):
        return "exit_guard"
    if not any(p["active_windows"] for p in pairs):
        return "inactive"
    if all(p["active_windows"] and p["gain_pct"] > 1 and p["beats90"] for p in pairs):
        return "candidate"
    if all(p["active_windows"] and p["gain_pct"] <= 1 for p in pairs):
        return "no_gain"
    return "inconclusive"


def _check_block(ref, low, fb, capped):
    diverged = False
    for window in zip(ref, low, fb, capped, strict=True):
        if len({r["entered_total"] + r["pending"] for r in window}) != 1:
            raise ValueError("unpaired arrivals")
        original, limited = window[2:]
        if not diverged and original != limited:
            if (original["kmh"], limited["kmh"]) != (80, 90):
                raise ValueError("unexpected first feedback divergence")
            diverged = True


def _mitigation(capped):
    if not any(r["clipped_windows"] for r in capped):
        return "not_triggered"
    if all(
        r["clipped_windows"] and r["gain_vs_feedback_pct"] > 0 and r["extra_exits"] >= 0
        for r in capped
    ):
        return "consistent"
    return "inconclusive"


def _run(out: Path, check: bool, floor90: bool = False):
    plan = (HERE / "floor90" if floor90 else HERE) / "PREREGISTRATION.md"
    arms = (*ARMS, "floor90") if floor90 else ARMS
    seed_offset = 100 if floor90 else 0
    nets = {}
    if not EXE.is_file():
        raise FileNotFoundError(EXE)
    manifest = {
        "plan": file_sha256(plan),
        "exe": file_sha256(EXE),
        "driver": file_sha256(Path(__file__)),
        "cells": {},
    }
    for i, (net, level, rep, data) in enumerate(_inputs(), 1):
        for arm in arms:
            name = f"{net}-{level}-{rep}-{arm}"
            nets[name] = data
            manifest["cells"][name] = {
                "network": net,
                "demand": level,
                "pair": rep,
                "arm": arm,
                "demand_seed": 61200 + seed_offset + i,
                "interaction_seed": 71200 + seed_offset + i,
                "sha256": hashlib.sha256(data).hexdigest(),
            }
    frozen = out / "inputs.json"
    if not check:
        out.mkdir(parents=True, exist_ok=False)
        frozen.write_text(json.dumps(manifest, indent=2), encoding="utf8")
    if json.loads(frozen.read_text(encoding="utf8")) != manifest:
        raise ValueError("input fingerprint mismatch")
    if len(manifest["cells"]) != 12 * len(arms):
        raise ValueError("unexpected matrix size")
    results = []
    block = []
    for name, meta in manifest["cells"].items():
        folder = out / name
        xml, log = folder / "net.xml", folder / "windows.jsonl"
        if not check:
            folder.mkdir()
            xml.write_bytes(nets[name])
            env = dict(
                sweep.clean_env(),
                LS_SEED=str(meta["interaction_seed"]),
                LS_DEMAND_SEED=str(meta["demand_seed"]),
            )
            with log.open("xb") as stream:
                subprocess.run(
                    [EXE, xml, meta["network"], meta["arm"]],
                    env=env,
                    stdout=stream,
                    check=True,
                    timeout=120,
                )
        if file_sha256(xml) != meta["sha256"]:
            raise ValueError(f"network mismatch: {name}")
        rows = [json.loads(line) for line in log.read_text(encoding="utf8").splitlines()]
        metrics = _measure(rows, meta["network"], meta["arm"])
        if floor90:
            block.append(rows)
            if len(block) == 4:
                _check_block(*block)
                block.clear()
        else:
            del metrics["clipped_windows"]  # Preserve the frozen three-arm CSV schema.
        results.append({**meta, **metrics, "log_sha256": file_sha256(log)})
    if file_sha256(EXE) != manifest["exe"]:
        raise ValueError("executable changed")
    size = len(arms)
    for offset in range(0, len(results), 2 * size):
        group = results[offset : offset + 2 * size]
        for pair in (group[:size], group[size:]):
            ref, low, fb = pair[:3]
            for r in pair:
                r["gain_pct"] = 100 * (ref["cost_s"] - r["cost_s"]) / ref["cost_s"]
                r["loss_pct"] = 100 * (ref["exits"] - r["exits"]) / ref["exits"]
                r["beats90"] = r["cost_s"] < low["cost_s"]
                if floor90:
                    r["gain_vs_feedback_pct"] = 100 * (fb["cost_s"] - r["cost_s"]) / fb["cost_s"]
                    r["extra_exits"] = r["exits"] - fb["exits"]
        verdicts = {"feedback_verdict": _classify(group[2::size])}
        if floor90:
            capped = group[3::size]
            verdicts.update(floor90_verdict=_classify(capped), mitigation=_mitigation(capped))
        for r in group:
            r.update(verdicts)
        print(group[0]["network"], group[0]["demand"], *verdicts.values())
    table = out / "results.csv"
    if check:
        with table.open(encoding="utf8", newline="") as f:
            if list(csv.DictReader(f)) != [{k: str(v) for k, v in r.items()} for r in results]:
                raise ValueError("summary mismatch")
    else:
        with table.open("x", encoding="utf8", newline="") as f:
            writer = csv.DictWriter(f, fieldnames=list(results[0]))
            writer.writeheader()
            writer.writerows(results)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--floor90", action="store_true", help="use the four-arm v3 plan and seeds")
    parser.add_argument(
        "--check", action="store_true", help="replay decisions and recompute CSV without simulation"
    )
    args = parser.parse_args()
    _run(args.out, args.check, args.floor90)
