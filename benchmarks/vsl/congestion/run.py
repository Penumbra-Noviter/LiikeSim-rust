"""T-1168 paired highM pulse experiment and read-only replay."""
from __future__ import annotations

import argparse
import csv
import json
import math
import os
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(HERE.parent))
import run_contract as rc
import sweep

__all__ = []
TIMES = (360, 900, 1800, 3150)
LIMITS = (60, 90)
EXE = "vsl_congestion" + (".exe" if os.name == "nt" else "")
NET = ROOT / "networks/highM.xml"


def _plan(start, limit):
    if not start:
        return [{"start_s": 0, "end_s": 3600, "limit_kmh": 108}]
    return [
        {"start_s": 0, "end_s": start, "limit_kmh": 108},
        {"start_s": start, "end_s": start + 120, "limit_kmh": limit},
        {"start_s": start + 120, "end_s": 3600, "limit_kmh": 108},
    ]


def _validate(rows, start, limit, ref):
    if len(rows) != 120:
        raise ValueError("missing windows")
    exits = 0
    for i, r in enumerate(rows):
        t = (i + 1) * 30
        segment = 0 if not start or t <= start else 1 if t <= start + 120 else 2
        if any(type(x) not in (int, float) or not math.isfinite(x) or x < 0 for x in r.values()):
            raise ValueError(f"bad number at {t}")
        if (r["t"], r["segment"], r["limit"], r["broadcasts"]) != (
                t, segment, limit if segment == 1 else 108, 30):
            raise ValueError(f"schedule mismatch at {t}")
        if not 0 < r["merge"] <= r["zone"] <= r["vehicle_ticks"] or any(
                r[k] > r["zone"] for k in ("cap", "latched", "close", "over")):
            raise ValueError(f"bad sample count at {t}")
        exits += r["exits"]
        if r["entered"] != exits + r["remaining"]:
            raise ValueError(f"ledger mismatch at {t}")
        if ref is not None:
            b = ref[i]
            if t <= start and r != b:
                raise ValueError(f"history mismatch at {t}")
            if r["entered"] + r["pending"] != b["entered"] + b["pending"]:
                raise ValueError(f"arrival mismatch at {t}")


def _sum(rows, key):
    return sum(r[key] for r in rows)


def _speed(rows, zone="merge"):
    return _sum(rows, zone + "_sum") / _sum(rows, zone) / 1e6


def _pair(ref, arm, start, limit, block):
    i = start // 30
    pre, b, after = ref[i-4:i], ref[i:i+4], ref[i+4:i+8]
    a, post = arm[i:i+4], arm[i+4:i+8]
    before, during = _speed(pre), _speed(b)
    confirmed = {
        360: min(before, during) >= 17,
        900: before >= 17 and during < 14,
        1800: all(_speed([r]) < 14 for r in pre + b),
        3150: during - _speed(ref[60:64]) >= 3,
    }[start]

    def delta(key):
        return _sum(a + post, key) - _sum(b + after, key)

    d = 3.6 * (_speed(a, "zone") - _speed(b, "zone"))
    e = 3.6 * (_speed(post, "zone") - _speed(after, "zone"))
    row = dict(block=block, start=start, limit=limit, confirmed=confirmed,
               pre_ms=before, base_ms=during, merge_ms=_speed(a),
               base_zone_kmh=3.6 * _speed(b, "zone"), d=d, e=e, recovery=e-d,
               flow_delta=delta("flow"), base_exits=_sum(b+after, "exits"),
               exit_delta=delta("exits"), wait_delta_s=delta("waiting") / 10,
               cost_delta_s=(delta("waiting") + delta("vehicle_ticks")) / 10,
               pending_delta=post[-1]["pending"] - after[-1]["pending"])
    for prefix, rows in (("base_", b), ("", a)):
        row[prefix + "samples"] = _sum(rows, "zone")
        for key in ("cap", "latched", "over", "close"):
            row[prefix + key] = _sum(rows, key) / _sum(rows, "zone")
    return row


def _decision(rows):
    expected = {(b, t, v) for b in "ABC" for t in TIMES for v in LIMITS}
    if len(rows) != len(expected) or {(r["block"], r["start"], r["limit"]) for r in rows} != expected:
        raise ValueError("incomplete pairs")
    if not all(r["confirmed"] for r in rows if r["start"] in (360, 1800)) or any(
            r["d"] > -3 for r in rows if r["start"] == 360 and r["limit"] == 60):
        return "insufficient"
    groups = {v: [r for r in rows if r["start"] == 1800 and r["limit"] == v] for v in LIMITS}
    speed = [v for v, g in groups.items() if all(r["d"] <= -3 for r in g)]
    flow = [v for v, g in groups.items() if any(
        all(sign * r["exit_delta"] >= 5 for r in g) for sign in (1, -1))]
    return f"java_speed {speed}" if speed else f"java_flow {flow}" if flow else "defer_java"


def _matrix(out, check):
    raw = sweep.demand_net(NET.read_bytes(), 90)
    exe, net = out / EXE, out / "highM90.xml"
    if not check:
        out.mkdir(parents=True, exist_ok=False)
        shutil.copy(ROOT / "target/release/examples" / EXE, exe)
        net.write_bytes(raw)
    if net.read_bytes() != raw:
        raise ValueError("network mismatch")
    jobs = {}
    for n, block in enumerate("ABC", 1):
        for start, limit in [(0, 108)] + [(t, v) for t in TIMES for v in LIMITS]:
            jobs[f"{block}-{start}-{limit}"] = dict(
                schedule=_plan(start, limit), LS_DEMAND_SEED=str(61500+n), LS_SEED=str(71500+n))
    files = (HERE / "PREREGISTRATION.md", Path(__file__), NET, net, exe,
             ROOT / "examples/vsl_congestion.rs", ROOT / "examples/common/mod.rs",
             HERE.parent / "sweep.py", HERE.parent / "run_contract.py")

    def inputs():
        return {"hashes": {p.name: rc.hash_file(p) for p in files}, "jobs": jobs}

    manifest = out / "inputs.json"
    if not check:
        manifest.write_text(json.dumps(inputs(), indent=2), encoding="utf8")
    frozen = json.loads(manifest.read_text(encoding="utf8"))
    if frozen != inputs():
        raise ValueError("fingerprint mismatch")

    def cell(name):
        job = jobs[name]
        folder = out / name
        plan, log = folder / "schedule.json", folder / "windows.jsonl"
        if not check:
            folder.mkdir()
            plan.write_text(json.dumps(job["schedule"]), encoding="utf8")
            env = {k: v for k, v in os.environ.items() if not k.startswith("LS_")}
            env.update({k: job[k] for k in ("LS_SEED", "LS_DEMAND_SEED")})
            with log.open("xb") as stream:
                subprocess.run([exe, net, plan], env=env, check=True, stdout=stream, cwd=folder)
        if json.loads(plan.read_text(encoding="utf8")) != job["schedule"]:
            raise ValueError(f"wrong schedule {name}")
        print(name, flush=True)
        return [json.loads(s) for s in log.read_bytes().splitlines()], rc.hash_file(log)

    with ThreadPoolExecutor(max_workers=3) as pool:
        data = dict(zip(jobs, pool.map(cell, jobs), strict=True))
    rows = []
    for name, (logs, digest) in data.items():
        block, t, v = name.split("-")
        ref, base_hash = data[f"{block}-0-108"]
        _validate(logs, int(t), int(v), ref if int(t) else None)
        if int(t):
            row = _pair(ref, logs, int(t), int(v), block)
            rows.append(dict(row, baseline_sha256=base_hash, pulse_sha256=digest))
    if frozen != inputs():
        raise ValueError("inputs changed")
    verdict = _decision(rows)
    path = out / "results.csv"
    if check:
        with path.open(encoding="utf8", newline="") as stream:
            if list(csv.DictReader(stream)) != [{k: str(v) for k, v in r.items()} for r in rows]:
                raise ValueError("output mismatch")
    else:
        with path.open("x", encoding="utf8", newline="") as stream:
            writer = csv.DictWriter(stream, fieldnames=list(rows[0]))
            writer.writeheader()
            writer.writerows(rows)
    print(verdict)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    _matrix(args.out.resolve(), args.check)
