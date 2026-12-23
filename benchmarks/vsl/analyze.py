"""Replay fixed schedules and cross-check all exit windows before aggregating."""
from __future__ import annotations

import argparse
import csv
import json
import math
import statistics
import subprocess
from concurrent.futures import ThreadPoolExecutor
from itertools import groupby
from pathlib import Path

import sweep
from _proof_harness import clean_env
from _spawn import no_window

__all__ = ["main"]
OBSERVER = sweep.ROOT / "target/release/examples/vsl_observe.exe"


def _key(case: sweep.Case) -> str:
    d, s, v = case
    return f"d{d}_s{s}_v{v}"


def _replay(root: Path, case: sweep.Case) -> None:
    demand, seed, speed = case
    net = root / f"d{demand}.xml"
    env = clean_env()
    if seed != "default":
        env["LS_SEED"] = seed
    result = subprocess.run([str(OBSERVER), str(net), str(speed)], check=True, env=env,
                            stdout=subprocess.PIPE, timeout=300, **no_window())
    with (root / "replay" / (_key(case) + ".jsonl")).open("xb") as f:
        f.write(result.stdout)
    print(_key(case), flush=True)


def _jsonl(path: Path) -> list[dict]:
    return [json.loads(line) for line in path.read_text(encoding="utf-8-sig").splitlines()]


def _join(obs: list[dict], windows: list[dict]) -> dict:
    """Match every 30 s interval, not just the final count."""
    if len(obs) != 114 or len(windows) != 114:
        raise ValueError("incomplete replay")
    queue = []
    for x, w in zip(obs, windows, strict=True):
        if (x["end"] != w["window_end"] or x["count"] != w["downstream_exit_count"]
                or len(x["lane_max_m"]) != 300 or not math.isclose(
                    x["edge_s"], w["downstream_exit_travel_time_sum_s"], abs_tol=0.001, rel_tol=0)):
            raise ValueError(f"replay mismatch at {w['window_end']}")
        queue.extend(x["lane_max_m"])
    count = sum(x["count"] for x in obs)
    return dict(exits=count, flow_vph=count / .95,
                trip_s=sum(x["trip_ticks"] for x in obs) / (10 * count),
                queue_mean_m=statistics.fmean(queue),
                queue_p95_m=sorted(queue)[math.ceil(.95 * len(queue)) - 1],
                queue_max_m=max(queue), pending_mean=sum(x["pending_sum"] for x in obs) / len(queue),
                pending_peak=max(x["pending_peak"] for x in obs), pending_end=obs[-1]["pending_end"],
                entered=sum(x["entered"] for x in obs), remaining=obs[-1]["remaining"])


def _row(root: Path, case: sweep.Case) -> dict:
    demand, seed, speed = case
    folder = root / _key(case)
    meta = json.loads((folder / "case.json").read_text(encoding="utf8"))
    if tuple(meta["case"]) != case or meta["net_sha256"] != sweep._hash(root / f"d{demand}.xml"):
        raise ValueError(f"wrong input: {folder}")
    ep = sweep._validate(folder, speed)
    log, = folder.rglob("windows.jsonl")
    measures = _join(_jsonl(root / "replay" / (folder.name + ".jsonl")), _jsonl(log)[1:])
    return dict(demand_pct=demand, speed_kmh=speed, seed=seed, **measures,
                edge4_s=float(ep["downstream_mean_travel_time_s"]),
                stops=int(ep["stop_event_count_sum"]), merge_ms=float(ep["merge_speed_ms"]),
                vsl_ms=float(ep["vsl_speed_ms"]), reward=float(ep["mean_reward"]),
                congestion=float(ep["congestion_penalty_sum"]), wall_s=float(ep["wall_seconds"]))


def _csv(path: Path, rows: list[dict]) -> None:
    with path.open("x", newline="", encoding="utf-8-sig") as file:
        writer = csv.DictWriter(file, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)


def _summarize(rows: list[dict]) -> list[dict]:
    baseline = {(r["demand_pct"], r["seed"]): r for r in rows if r["speed_kmh"] == 108}
    metrics = [k for k in rows[0] if k not in ("demand_pct", "speed_kmh", "seed", "wall_s")]

    def pair(row: dict) -> tuple[int, int]:
        return row["demand_pct"], row["speed_kmh"]

    results = []
    for (d, v), group in groupby(sorted(rows, key=pair), key=pair):
        cases = list(group)
        if sorted(r["seed"] for r in cases) != ["17", "7", "default"]:
            raise ValueError("seed panel incomplete")
        result = dict(demand_pct=d, speed_kmh=v)
        for k in metrics:
            values = [r[k] for r in cases]
            diffs = [r[k] - baseline[d, r["seed"]][k] for r in cases]
            result[k] = statistics.fmean(values)
            result[k + "_min"] = min(values)
            result[k + "_max"] = max(values)
            result[k + "_delta"] = statistics.fmean(diffs)
            result[k + "_higher"] = sum(x > 0 for x in diffs)
            result[k + "_lower"] = sum(x < 0 for x in diffs)
        results.append(result)
    return results


def main() -> None:
    """Run replay once, or verify the full matrix and export the dashboard and CSVs."""
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--replay", action="store_true")
    args = p.parse_args()
    root = args.root.resolve()
    if args.replay:
        directory = root / "replay"
        directory.mkdir()
        with ThreadPoolExecutor(max_workers=2) as pool:
            list(pool.map(lambda case: _replay(root, case), sweep.CASES))
        (directory / "observer.sha256").write_text(sweep._hash(OBSERVER), encoding="ascii")
    else:
        rows = [_row(root, case) for case in sweep.CASES]
        summary = _summarize(rows)
        template = Path(__file__).with_name("dashboard.html").read_text(encoding="utf8")
        if template.count("__CASES__") != 1:
            raise ValueError("dashboard data slot")
        dashboard = template.replace("__CASES__", json.dumps(rows, allow_nan=False))
        outputs = ["cases.csv", "summary.csv", "dashboard.html"]
        if any((root / name).exists() for name in outputs):
            raise FileExistsError("analysis output already exists")
        _csv(root / "cases.csv", rows)
        _csv(root / "summary.csv", summary)
        with (root / "dashboard.html").open("x", encoding="utf8") as f:
            f.write(dashboard)
        print(f"{len(rows)} cases, {len(rows)*114} windows matched")


if __name__ == "__main__":
    main()
