"""Run or audit the preregistered highM pre-peak schedules."""

from __future__ import annotations

import argparse
import csv
import json
import math
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(HERE.parents[1]))
import run_contract as rc
import sweep
import trip_analysis as ta
import trip_runner as tr

__all__ = []
NET = ROOT / "networks/highM.xml"
EXE = (
    ROOT
    / "target/release/examples"
    / ("trip_observe.exe" if sys.platform == "win32" else "trip_observe")
)
START = {"early": 780, "lead": 840, "onset": 900}
ARMS = ("fixed108", "fixed90", *START)


def _schedule(arm):
    stops = [(180, 108)]
    if arm in START:
        t = START[arm]
        stops.extend([(t, 108), (t + 120, 90), (3600, 108)])
    else:
        stops.append((3600, int(arm.removeprefix("fixed"))))
    return [
        {"start_s": stops[i - 1][0] if i else 0, "end_s": end, "limit_kmh": speed}
        for i, (end, speed) in enumerate(stops)
    ]


def _cell(path, scene, arm, net, exe_hash, check):
    schedule = _schedule(arm)
    if not check:
        policy = (
            {"type": "open_loop", "start_s": START[arm], "duration_s": 120, "speed_kmh": 90}
            if arm in START
            else {"type": "fixed", "speed_kmh": schedule[-1]["limit_kmh"]}
        )
        tr.build_run(
            path,
            net_source=NET,
            scenario=scene,
            seeds={},
            policy=policy,
            policy_id=arm,
            schedule=schedule,
            preheat=180,
            max_s=3600,
            window_s=30,
            edge=4,
            exe=EXE,
        )
    run = ta.load_run(path)
    cfg, obs = run["config"], run["observer"]
    xml = path / f"sc{scene['id']}.xml"
    timing = {"preheat_s": 180, "max_s": 3600, "window_s": 30, "throughput_edge": 4}
    if (
        cfg["scenario"] != scene
        or cfg["policy_id"] != arm
        or cfg["ls_seed"] != scene["interaction_seed"]
        or cfg["demand_seed"] != scene["demand_seed"]
        or cfg["exe_sha256"] != exe_hash
        or cfg["net_sha256"] != rc.hash_file(xml)
        or xml.read_bytes() != net
        or any(cfg[k] != v or obs[k] != v for k, v in timing.items())
        or json.loads((path / "schedule.json").read_text()) != {"segments": schedule}
        or obs["active_segment"] != len(schedule) - 1
        or obs["control_ticks"] != 34200
    ):
        raise ValueError(f"input or schedule mismatch: {path}")
    summary = ta.summarize_run(run)
    windows = run["windows"]
    if (
        not summary["valid"]
        or summary["exits"] <= 0
        or summary["exits"] != summary["exits_in_period"]
        or any(
            w["start_s"] != i * 30 or not all(map(math.isfinite, w.values()))
            for i, w in enumerate(windows)
        )
    ):
        raise ValueError(f"invalid observation: {path} {summary['errors']}")
    return windows


def _ticks(windows, key):
    return sum(round(w[key] * 10) for w in windows)


def _cost(windows):
    return _ticks(windows, "vehicle_seconds") + _ticks(windows, "pending_vehicle_seconds")


def _compare(block, arm):
    ref, windows = block["fixed108"], block[arm]
    cost, baseline = _cost(windows[6:]), _cost(ref[6:])
    exits = sum(w["exits"] for w in windows[6:])
    ref_exits = sum(w["exits"] for w in ref[6:])
    if cost <= 0 or baseline <= 0:
        raise ValueError("nonpositive cost")
    row = {
        "arm": arm,
        "cost_s": cost / 10,
        "waiting_s": _ticks(windows[6:], "pending_vehicle_seconds") / 10,
        "exits": exits,
        "gain_pct": 100 * (baseline - cost) / baseline,
        "loss_pct": 100 * (ref_exits - exits) / ref_exits,
        "beats90": cost < _cost(block["fixed90"][6:]),
        "response": "",
        "during_delta_s": "",
        "after_delta_s": "",
        "vs_onset_s": "",
        "vs_onset_exits": "",
    }
    if arm in START:
        i = START[arm] // 30
        j = i + 4
        if windows[:i] != ref[:i]:
            raise ValueError(f"pre-intervention mismatch: {arm}")
        onset = block["onset"]
        row.update(
            response=_ticks(windows[i:j], "vehicle_seconds") > 0 and windows[i:j] != ref[i:j],
            during_delta_s=(_cost(windows[i:j]) - _cost(ref[i:j])) / 10,
            after_delta_s=(_cost(windows[j:]) - _cost(ref[j:])) / 10,
            vs_onset_s=(cost - _cost(onset[6:])) / 10,
            vs_onset_exits=exits - sum(w["exits"] for w in onset[6:]),
        )
    return row


def _verdict(rows):
    if any(r["loss_pct"] > 2 for r in rows):
        return "exit_guard"
    if not any(r["response"] for r in rows):
        return "no_response"
    if all(r["response"] and r["gain_pct"] > 1 and r["beats90"] for r in rows):
        return "candidate"
    if all(r["response"] and r["gain_pct"] <= 1 for r in rows):
        return "no_gain"
    return "inconclusive"


def _run(out: Path, check: bool) -> None:
    inputs = {
        p.name: rc.hash_file(p) for p in (HERE / "PREREGISTRATION.md", Path(__file__), NET, EXE)
    }
    manifest = out / "inputs.json"
    if not check:
        out.mkdir(parents=True, exist_ok=False)
        manifest.write_text(json.dumps(inputs, indent=2), encoding="utf8")
    if json.loads(manifest.read_text()) != inputs:
        raise ValueError("input fingerprint mismatch")
    results = []
    for level, pct in enumerate((75, 90, 125)):
        group = []
        net = sweep.demand_net(NET.read_bytes(), pct)
        for i, rep in enumerate("ABC", start=3 * level + 1):
            scene = {
                "id": f"d{pct}-{rep}",
                "split": "test",
                "mainline_pct": [pct] * 3,
                "ramp_pct": [pct] * 3,
                "demand_seed": str(61400 + i),
                "interaction_seed": str(71400 + i),
            }
            folder = out / scene["id"]
            block = {
                arm: _cell(folder / arm, scene, arm, net, inputs[EXE.name], check) for arm in ARMS
            }
            for arm in ARMS:
                group.append(
                    dict(
                        demand_pct=pct,
                        pair=rep,
                        demand_seed=scene["demand_seed"],
                        interaction_seed=scene["interaction_seed"],
                        **_compare(block, arm),
                        log_sha256=rc.hash_file(folder / arm / "windows.jsonl"),
                        verdict="",
                        earlier_wins="",
                    )
                )
        for arm in START:
            rows = [r for r in group if r["arm"] == arm]
            verdict = _verdict(rows)
            earlier = all(r["vs_onset_s"] < 0 and r["vs_onset_exits"] >= 0 for r in rows)
            for row in rows:
                row.update(verdict=verdict, earlier_wins=earlier if arm != "onset" else "")
            print(pct, arm, verdict, flush=True)
        results.extend(group)
    if len(results) != 45 or rc.hash_file(EXE) != inputs[EXE.name]:
        raise ValueError("incomplete matrix or executable changed")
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
    parser.add_argument(
        "--check", action="store_true", help="audit logs without running simulations"
    )
    args = parser.parse_args()
    _run(args.out, args.check)
