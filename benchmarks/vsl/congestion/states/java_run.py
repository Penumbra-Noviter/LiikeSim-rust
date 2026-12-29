"""Java 90% baseline-state verification and optional pulse follow-up (T-1184).

The Rust confirmatory decision selects the qualifying (state, limit) pairs.
Java always starts with five independent JVM baseline runs at 108 km/h to
verify the same state criteria; pulse groups run only when the baseline state
matches.  Check mode never launches a server.
"""
from __future__ import annotations

import argparse
import json
import math
import shutil
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path[:0] = [str(ROOT), str(HERE.parents[1])]
import run_contract as rc
from benchmarks.experiments import protocol as api, server
from benchmarks.experiments.analysis import welch_ci_95
from benchmarks.experiments.observer import _vehicle
from benchmarks.experiments.profile import file_sha256

__all__ = []
NET_HASH = "3e6da9eaec0b152d4329ac7c6128d259be1024cbc7130f989b55269168ee3fda"
DEMAND = 90
JAVA = ROOT.parent / "jre/bin/java.exe"
JAR = ROOT.parent / "simapp-socket.jar"
PORTS = range(7571, 7576)
ATTRS = ["edgeId", "laneId", "position", "speed", "isTransfer"]
STATES = {"formation": 1050, "dissipation": 3150}
PULSE = 120
END_TICKS = 36000
SAMPLE_RANGES = ((7801, 12000), (16801, 19200), (31501, 36000))
EXIT_MARKS = (10500, 11700, 12900, 31500, 32700, 33900, 36000)


def _read(path):
    return json.loads(Path(path).read_text(encoding="utf8"))


def _save(path, obj):
    with Path(path).open("x", encoding="utf8") as stream:
        json.dump(obj, stream, ensure_ascii=False, allow_nan=False, indent=1)


def _require(ok, reason):
    if not ok:
        raise ValueError(reason)


def _expected_limit(second, pulse):
    if pulse is not None and pulse["start_s"] < second <= pulse["start_s"] + PULSE:
        return pulse["limit"]
    return 108


def _observe(sim, net, pulse, zone_start):
    start = server.start_with_retry(sim, net, 0.1, retry=True, retry_delay_s=1.5)
    data = dict(start=start, rsu=[], windows=[], exit_marks={})
    cursor = 0
    buckets = {}
    last_exit = 0
    pulse_ticks = None
    if pulse is not None:
        pulse_ticks = (pulse["start_s"] * 10 + 1, (pulse["start_s"] + PULSE) * 10 + 1)
    marks = set(EXIT_MARKS)
    for tick in range(1, END_TICKS + 1):
        if pulse_ticks is not None and tick in pulse_ticks:
            api.set_rsu_speed_limit(sim, "RSU_1", pulse["limit"] if tick == pulse_ticks[0] else 108)
        api.step(sim)
        _require(api.get_edge_ids(sim), f"reset {tick}")
        if tick == 1:
            api.set_rsu_speed_limit(sim, "RSU_1", 108)
        if tick % 10 == 0:
            t = api.get_simulation_time(sim)
            _require(abs(t - tick / 10) <= 1e-5, f"time mismatch at {tick}")
            batch = sim.call_json("getRsuReceivedBsms", {
                "rsuId": "RSU_1", "afterSequence": cursor,
                "attributes": ["sequence", "vehicleId"]})
            cursor = int(batch["nextSequence"])
            _require(batch["hasTargetSpeedLimit"] and batch["hasBroadcast"],
                     f"missing RSU broadcast at {tick}")
            data["rsu"].append([t, float(batch["targetSpeedLimitKmh"]),
                                float(batch["lastBroadcastSpeedLimitKmh"])])
        if any(lo <= tick <= hi for lo, hi in SAMPLE_RANGES):
            end_tick = ((tick - 1) // 300 + 1) * 300
            bucket = buckets.setdefault(end_tick, {
                "merge": 0, "merge_sum": 0.0, "zone": 0, "zone_sum": 0.0, "lanes": {}})
            for raw in api.get_all_vehicles(sim, ATTRS).values():
                v = _vehicle(raw)
                if v["is_transfer"]:
                    continue
                if not (math.isfinite(v["speed"]) and v["speed"] >= 0):
                    raise ValueError(f"invalid speed at {tick}")
                edge, lane, pos = v["edge"], v["lane"], v["position"]
                if edge == 3:
                    bucket["merge"] += 1
                    bucket["merge_sum"] += v["speed"]
                    _bump(bucket["lanes"], f"{edge}:{lane}", v["speed"])
                if edge == 3 or (edge == 2 and pos >= zone_start):
                    bucket["zone"] += 1
                    bucket["zone_sum"] += v["speed"]
                    if edge == 2:
                        _bump(bucket["lanes"], f"{edge}:{lane}", v["speed"])
        if tick in marks:
            buckets_exit = api.get_edge_exit_lists(sim, [4])[4]
            total = sum(len(v) for v in buckets_exit.values())
            _require(total >= last_exit, f"exit ledger non-monotonic at {tick}")
            last_exit = total
            data["exit_marks"][str(tick)] = total
        if tick % 3000 == 0:
            print(f"tick {tick}", flush=True)
    data["steps"] = END_TICKS
    for end_tick in sorted(buckets):
        b = buckets[end_tick]
        data["windows"].append({
            "t": end_tick // 10, "merge": b["merge"], "merge_sum": b["merge_sum"],
            "zone": b["zone"], "zone_sum": b["zone_sum"], "lanes": b["lanes"],
        })
    return data


def _bump(lanes, key, speed):
    acc = lanes.setdefault(key, [0, 0.0])
    acc[0] += 1
    acc[1] += speed


def _window_map(rows):
    out = {}
    for row in rows:
        t = row["t"]
        if t in out:
            raise ValueError(f"duplicate window {t}")
        out[t] = row
    return out


def _speed(win, a, b, field):
    selected = [row for t, row in win.items() if a < t <= b]
    count = sum(row[field] for row in selected)
    _require(count > 0, f"empty {field} sample ({a},{b}]")
    return sum(row[field + "_sum"] for row in selected) / count


def _win_speed(row, field):
    _require(row[field] > 0, f"empty {field} window {row['t']}")
    return row[field + "_sum"] / row[field]


def _summary(data, pulse):
    _require(data["steps"] == END_TICKS and len(data["rsu"]) == 3600, "missing seconds")
    for i, (t, target, broadcast) in enumerate(data["rsu"], 1):
        expected = _expected_limit(i, pulse)
        _require(abs(t - i) <= 1e-5 and target == broadcast == expected, f"rsu {i}")
    expected_t = sorted(
        list(range(810, 1201, 30)) + list(range(1710, 1921, 30))
        + list(range(3180, 3601, 30)))
    _require([row["t"] for row in data["windows"]] == expected_t, "window grid")
    for row in data["windows"]:
        for key in ("merge", "zone", "merge_sum", "zone_sum"):
            _require(isinstance(row[key], (int, float)) and math.isfinite(row[key])
                     and row[key] >= 0, f"bad {key} at {row['t']}")
        _require(row["merge"] > 0 and row["zone"] > 0, f"empty sample at {row['t']}")
    marks = data["exit_marks"]
    _require(list(marks) == [str(x) for x in EXIT_MARKS], "exit marks")
    values = [marks[str(x)] for x in EXIT_MARKS]
    _require(all(a <= b for a, b in zip(values, values[1:])) and values[-1] > 0,
             "exit marks order")
    win = _window_map(data["windows"])
    pre = (780, 900)
    tail = (1080, 1200)
    first = next((t for t in sorted(win) if 900 < t <= 1200
                  and _win_speed(win[t], "merge") < 14), None)
    tail_windows = [_win_speed(win[t], "merge") for t in sorted(win) if 1080 < t <= 1200]
    sustained_windows = [_win_speed(win[t], "merge") for t in sorted(win)
                         if 1680 < t <= 1920]
    recovery_delta = _speed(win, 3150, 3270, "merge") - _speed(win, 1800, 1920, "merge")
    tail_speed = _speed(win, 3480, 3600, "merge")
    observations = {}
    for state, start in STATES.items():
        during = (start, start + PULSE)
        recovery = (start + PULSE, start + PULSE * 2)
        observations[state] = {
            "during_zone_kmh": 3.6 * _speed(win, *during, "zone"),
            "during_merge_kmh": 3.6 * _speed(win, *during, "merge"),
            "recovery_zone_kmh": 3.6 * _speed(win, *recovery, "zone"),
            "recovery_merge_kmh": 3.6 * _speed(win, *recovery, "merge"),
            "exits_during": marks[str((start + PULSE) * 10)] - marks[str(start * 10)],
            "exits_recovery": marks[str((start + PULSE * 2) * 10)] - marks[str((start + PULSE) * 10)],
            "exits_combined": marks[str((start + PULSE * 2) * 10)] - marks[str(start * 10)],
        }
    return {
        "states": {
            "free_flow": {"pre_ms": _speed(win, *pre, "merge"),
                          "confirmed": _speed(win, *pre, "merge") >= 17},
            "formation": {
                "pre_ms": _speed(win, *pre, "merge"), "first_below14_s": first,
                "tail_ms": _speed(win, *tail, "merge"), "tail_windows_ms": tail_windows,
                "confirmed": _speed(win, *pre, "merge") >= 17
                and all(x < 14 for x in tail_windows),
            },
            "sustained": {"windows_ms": sustained_windows,
                          "worst_window_ms": max(sustained_windows),
                          "confirmed": all(x < 14 for x in sustained_windows)},
            "dissipation": {
                "baseline_ms": _speed(win, 1800, 1920, "merge"),
                "recovery_ms": _speed(win, 3150, 3270, "merge"),
                "recovery_delta_ms": recovery_delta,
                "confirmed": recovery_delta >= 3,
                "tail_ms": tail_speed, "freeflow_returned": tail_speed >= 17,
            },
        },
        "observations": observations,
        "exits4_total": marks[str(END_TICKS)],
    }


def _jobs(followup):
    jobs = {}
    for i, port in enumerate(PORTS, 1):
        jobs[f"java-base-{i}"] = {"port": port, "pulse": None, "schedule": "baseline"}
    for item in followup:
        state, limit = item["state"], int(item["limit"])
        for i, port in enumerate(PORTS, 1):
            jobs[f"java-{state}-{limit}-{i}"] = {
                "port": port, "schedule": "pulse",
                "pulse": {"state": state, "start_s": STATES[state], "limit": limit},
            }
    return jobs


def _cell(out, name, job, net, jars, check):
    port = job["port"]
    jar = jars / f"simapp-socket-{port}.jar"
    identity = {"name": name, "port": port, "sha256": file_sha256(jar),
                "pulse": job["pulse"], "java": True}
    for attempt in (1, 2):
        folder = out / f"{name}-{attempt}"
        path, seal = folder / "data.json", folder / "sha256.txt"
        if not folder.exists() and not check:
            folder.mkdir(parents=True)
            started = time.monotonic()
            try:
                proc = server.start_server(
                    "java", port=port, cwd=folder / "cwd", log_path=folder / "server.log",
                    net_path=net, jar=jar, java=JAVA, hidden_desktop=True)
                with proc:
                    sim = api.connect(port)
                    try:
                        zone_start = _zone_start(net)
                        data = _observe(sim, net, job["pulse"], zone_start)
                    finally:
                        sim.close()
                summary = _summary(data, job["pulse"])
                _save(path, dict(identity=identity, seconds=time.monotonic() - started, **data))
                seal.write_text(file_sha256(path), encoding="ascii")
                print("done", name, flush=True)
            except Exception as exc:
                _save(folder / "failure.json",
                      {"error": repr(exc), "details": getattr(exc, "details", None)})
                print("failed", folder.name, repr(exc), flush=True)
                if attempt == 2:
                    raise
        if attempt == 1 and folder.exists() and not seal.exists():
            continue
        _require(seal.exists() and seal.read_text(encoding="ascii") == file_sha256(path),
                 f"damaged record {name}")
        record = _read(path)
        _require(record["identity"] == identity, f"run identity {name}")
        return name, attempt, {"identity": identity, "seconds": record["seconds"],
                               "start": record["start"], **_summary(record, job["pulse"])}
    raise ValueError(f"no record {name}")


_ZONE_CACHE = {}


def _zone_start(net):
    key = str(net)
    if key not in _ZONE_CACHE:
        raw = Path(net).read_bytes()
        if not raw.lstrip().startswith(b"<"):
            import base64
            raw = base64.b64decode(b"".join(raw.split()))
        import xml.etree.ElementTree as ET
        root = ET.fromstring(raw)
        length = None
        for route in root.findall("./routes/route"):
            if route.attrib.get("roadNo") == "2":
                length = float(route.attrib["length"])
        _require(length is not None, "missing road 2 length")
        _ZONE_CACHE[key] = max(0.0, length - 100.0)
    return _ZONE_CACHE[key]


def _matrix(out, check, resume=False):
    rust_results = _read(HERE / "results.json")
    followup = rust_results["decision"]["java_followup"]
    net = out / f"highM{DEMAND}.xml"
    jars = out / "jars"
    manifest = out / "inputs.json"
    if not check and not resume:
        out.mkdir(parents=True, exist_ok=False)
        net.write_bytes(_derived_net())
        jars.mkdir()
        for port in PORTS:
            cached = ROOT / f"runs/flow1169/jars/simapp-socket-{port}.jar"
            if cached.is_file():
                shutil.copy(cached, jars / cached.name)
            server.ensure_port_variant(JAR, jars, port)
    _require(net.is_file() and jars.is_dir(), "missing java assets")
    _require(file_sha256(net) == NET_HASH, "network mismatch")
    files = [
        HERE / "PREREGISTRATION.md", HERE / "results.json", HERE / "java_run.py",
        net, JAVA, JAR, *[jars / f"simapp-socket-{p}.jar" for p in PORTS],
    ]

    def inputs():
        return {"hashes": {p.name: file_sha256(p) for p in files},
                "followup": followup, "jobs": _jobs(followup)}

    if not check and not resume:
        manifest.write_text(json.dumps(inputs(), indent=1), encoding="utf8")
    frozen = _read(manifest)
    _require(frozen == inputs(), "inputs changed")
    jobs = frozen["jobs"]

    def run_group(names):
        with ThreadPoolExecutor(max_workers=5) as pool:
            rows = pool.map(lambda name: _cell(out, name, jobs[name], net, jars, check), names)
            return {name: {"attempt": attempt, **summary}
                    for name, attempt, summary in rows}

    baseline_names = sorted(n for n in jobs if jobs[n]["schedule"] == "baseline")
    base = run_group(baseline_names)
    counts = {state: sum(r["states"][state]["confirmed"] for r in base.values())
              for state in ("free_flow", "formation", "sustained", "dissipation")}
    required = sorted({item["state"] for item in followup})
    matches = counts["sustained"] >= 4 and all(counts[state] >= 4 for state in required)
    results = {"rust_followup": followup, "baseline": base, "counts": counts}
    if not matches:
        results["decision"] = "not_comparable"
        results["pulse"] = {}
    else:
        pulse_summary = {}
        for item in followup:
            state, limit = item["state"], int(item["limit"])
            names = sorted(n for n in jobs
                           if jobs[n]["schedule"] == "pulse"
                           and jobs[n]["pulse"]["state"] == state
                           and jobs[n]["pulse"]["limit"] == limit)
            group = run_group(names)
            comparisons = {}
            for metric in ("during_zone_kmh", "during_merge_kmh", "recovery_zone_kmh",
                           "recovery_merge_kmh", "exits_during", "exits_recovery",
                           "exits_combined"):
                a = [r["observations"][state][metric] for r in group.values()]
                b = [r["observations"][state][metric] for r in base.values()]
                comparisons[metric] = welch_ci_95(a, b)
            pulse_summary[f"{state}-{limit}"] = {"runs": group, "stats": comparisons}
        results["decision"] = "compared"
        results["pulse"] = pulse_summary
    if frozen != inputs():
        raise ValueError("inputs changed during run")
    path = out / "results.json"
    if check:
        _require(_read(path) == results, "analysis mismatch")
    else:
        with path.open("x", encoding="utf8") as stream:
            json.dump(results, stream, ensure_ascii=False, separators=(",", ":"))
    print(results["decision"], counts, flush=True)


def _derived_net():
    import sweep
    net = sweep.demand_net((ROOT / "networks/highM.xml").read_bytes(), DEMAND)
    _require(__import__("hashlib").sha256(net).hexdigest() == NET_HASH,
             "network derivation mismatch")
    return net


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--resume", action="store_true")
    args = parser.parse_args()
    _matrix(args.out.resolve(), args.check, args.resume)
