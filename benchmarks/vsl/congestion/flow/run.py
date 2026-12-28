"""T-1169 staged socket comparison. Check mode never launches a server."""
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
import sweep
from benchmarks.experiments import protocol as api
from benchmarks.experiments import server
from benchmarks.experiments.analysis import welch_ci_95
from benchmarks.experiments.profile import file_sha256
from benchmarks.experiments.observer import _vehicle

__all__ = []
NET_HASH = "3e6da9eaec0b152d4329ac7c6128d259be1024cbc7130f989b55269168ee3fda"
JAVA = ROOT.parent / "jre/bin/java.exe"
JAR = ROOT.parent / "simapp-socket.jar"
RUST = ROOT / "target/release/liikesim-rs.exe"
ATTRS = ["edgeId", "laneId", "position", "speed", "isTransfer"]


def _read(path):
    return json.loads(path.read_text(encoding="utf8"))


def _save(path, obj):
    with path.open("x", encoding="utf8") as stream:
        json.dump(obj, stream, ensure_ascii=False, allow_nan=False, indent=2)


def _require(ok, reason):
    if not ok:
        raise ValueError(reason)


def _exits(first, last):
    for data in (first, last):
        _require(data and all(math.isfinite(float(t)) and float(t) >= 0
                 and isinstance(values, list) and all(math.isfinite(v) and v >= 0 for v in values)
                 for t, values in data.items()), "invalid buckets")
    for tick, values in first.items():
        _require(last.get(tick, [])[:len(values)] == values, "changed bucket")
    delta = sum(map(len, last.values())) - sum(map(len, first.values()))
    _require(delta > 0, "empty outlet")
    return delta


def _summary(data, pulse):
    _require(data["steps"] == 20400 and len(data["rsu"]) == 2040, "missing seconds")
    for i, (t, target, broadcast) in enumerate(data["rsu"], 1):
        expected = 60 if pulse and 1800 < i <= 1920 else 108
        _require(abs(t - i) <= 1e-5 and target == broadcast == expected, f"rsu/time at {i}")
    rows = data["merge"]
    _require(len(rows) == 2400, "missing observations")
    for i, (tick, n, speed) in enumerate(rows, 16801):
        _require(tick == i and type(n) is int and n >= 0 and math.isfinite(speed)
                 and speed >= 0 and (n or speed == 0), "bad measurement")
    windows = []
    for i in range(0, 2400, 300):
        chunk = rows[i:i+300]
        count = sum(r[1] for r in chunk)
        _require(count > 0, "empty window")
        windows.append(sum(r[2] for r in chunk) / count)
    return dict(ms=windows, exits=_exits(data["before"], data["after"]))


def _observe(sim, net, java, pulse, folder):
    retry = server.start_with_retry(sim, net, 0.1, retry=java, retry_delay_s=1.5)
    data = dict(start=retry, rsu=[], merge=[])
    cursor = 0
    for tick in range(1, 20401):
        if pulse and tick in (18001, 19201):
            api.set_rsu_speed_limit(sim, "RSU_1", 60 if tick == 18001 else 108)
        api.step(sim)
        _require(api.get_edge_ids(sim), f"reset {tick}")
        if tick == 1:
            api.set_rsu_speed_limit(sim, "RSU_1", 108)
        if tick % 10 == 0:
            t = api.get_simulation_time(sim)
            batch = sim.call_json("getRsuReceivedBsms", {
                "rsuId": "RSU_1", "afterSequence": cursor, "attributes": ["sequence", "vehicleId"]})
            cursor = int(batch["nextSequence"])
            _require(batch["hasTargetSpeedLimit"] and batch["hasBroadcast"], f"missing RSU {tick}")
            data["rsu"].append([t, float(batch["targetSpeedLimitKmh"]),
                                float(batch["lastBroadcastSpeedLimitKmh"])])
        if 16800 < tick <= 19200:
            cars = map(_vehicle, api.get_all_vehicles(sim, ATTRS).values())
            speeds = [v["speed"] for v in cars if v["edge"] == 3 and not v["is_transfer"]]
            _require(all(s >= 0 for s in speeds), "negative speed")
            data["merge"].append([tick, len(speeds), math.fsum(speeds)])
        if tick in (18000, 20400):
            data["before" if tick == 18000 else "after"] = api.get_edge_exit_lists(sim, [4])[4]
        if tick % 1000 == 0:
            print(folder.name, tick // 10, flush=True)
    data["steps"] = tick
    return data


def _one(out, job, check):
    name, java, pulse, i = job
    port = (7570 if java else 7580 + 3 * int(pulse)) + i
    net = out / "highM90.xml"
    engine = out / "jars" / f"simapp-socket-{port}.jar" if java else out / RUST.name
    identity = dict(name=name, port=port, sha256=file_sha256(engine), pulse=pulse, java=java)
    if not java:
        identity.update(seed=str(71500+i), demand=str(61500+i))
    for attempt in (1, 2):
        folder = out / f"{name}-{attempt}"
        path = folder / "data.json"
        seal = folder / "sha256.txt"
        if not folder.exists() and not check:
            folder.mkdir()
            now = time.monotonic()
            try:
                process = server.start_server("java" if java else "rust", port=port,
                    cwd=folder / "cwd", log_path=folder / "server.log", net_path=net,
                    exe=engine, java=JAVA, jar=engine, hidden_desktop=java)
                if not java:
                    process.env = server.rust_env(identity["seed"], identity["demand"])
                with process:
                    sim = api.connect(port)
                    try:
                        data = _observe(sim, net, java, pulse, folder)
                    finally:
                        sim.close()
                _summary(data, pulse)
                _save(path, dict(identity=identity, seconds=time.monotonic()-now, **data))
                seal.write_text(file_sha256(path), encoding="ascii")
            except Exception as exc:
                _save(folder / "failure.json", {"error": repr(exc), "details": getattr(exc, "details", None)})
                raise
        if not seal.exists() and attempt == 1 and folder.exists():
            continue
        _require(seal.read_text(encoding="ascii") == file_sha256(path), "damaged record")
        record = _read(path)
        _require(record["identity"] == identity, "run identity")
        result = dict(name=name, attempt=attempt, sha256=file_sha256(path), **_summary(record, pulse))
        if not java:
            prior = "ABC"[i-1] + ("-1800-60" if pulse else "-0-108")
            ledger = ROOT / "runs/congestion_v1_ledger" / prior / "windows.jsonl"
            old = list(map(json.loads, ledger.read_bytes().splitlines()))
            _require([w["end_s"] for w in old] == list(range(30,3601,30)), "ledger grid")
            _require(result["exits"] == sum(w["exits"] for w in old[60:68]), "Rust ledger mismatch")
        return result


def _state(rows, n):
    _require(len(rows) == 5, "incomplete group")
    return sum(max(r["ms"][:n]) < 14 for r in rows) >= 4


def _verdict(base, pulse):
    if not _state(base, 8) or not _state(pulse, 4):
        return {"decision": "not_comparable"}
    stats = welch_ci_95([r["exits"] for r in pulse], [r["exits"] for r in base])
    decision = "inconclusive"
    if stats["var_a"] + stats["var_b"] > 0:
        if stats["ci_high"] < 0:
            decision = "supported"
        elif stats["ci_low"] > 0:
            decision = "conflict"
    return dict(decision=decision, threshold=stats["diff"] <= -5, stats=stats)


def _matrix(out, check, resume):
    net = out / "highM90.xml"
    manifest = out / "inputs.json"
    if not check and not resume:
        out.mkdir(parents=True)
        net.write_bytes(sweep.demand_net((ROOT / "networks/highM.xml").read_bytes(), 90))
        shutil.copy(RUST, out / RUST.name)
        for port in range(7571,7576):
            server.ensure_port_variant(JAR, out / "jars", port)
    files = [net, out / RUST.name, JAR, JAVA, HERE / "PREREGISTRATION.md", Path(__file__),
             *[ROOT / "benchmarks/experiments" / f"{m}.py" for m in
               ("server","protocol","analysis","observer","hidden_desktop")],
             *[out / "jars" / f"simapp-socket-{p}.jar" for p in range(7571,7576)]]
    def hashes():
        return {p.name: file_sha256(p) for p in files}
    initial = hashes()
    _require(all(initial.values()) and initial[net.name] == NET_HASH, "assets")
    if not check and not resume:
        _save(manifest, initial)
    _require(initial == _read(manifest), "inputs changed")
    results = {}
    def stage(label, jobs):
        with ThreadPoolExecutor(max_workers=5) as pool:
            rows = list(pool.map(lambda job: _one(out, job, check), jobs))
        results[label] = rows
        _require(initial == hashes(), "input drift")
        print("complete", label, flush=True)
        return rows
    rust = stage("rust", [(f"rust-{v}-{i}", False, v == 60, i)
                          for v in (108,60) for i in range(1,4)])
    for a,b,d in zip(rust[:3],rust[3:],(-8,-7,-6),strict=True):
        _require(max(a["ms"]) < 14 and a["ms"][:4] == b["ms"][:4]
                 and b["exits"] - a["exits"] == d, "Rust reference")
    base = stage("baseline", [(f"java-108-{i}", True, False, i) for i in range(1,6)])
    if _state(base, 8):
        pulse = stage("pulse", [(f"java-60-{i}", True, True, i) for i in range(1,6)])
        results.update(_verdict(base, pulse))
    else:
        results.update(decision="not_comparable")
    path = out / "results.json"
    if check:
        _require(_read(path) == results, "analysis mismatch")
    else:
        _save(path, results)
    print(results["decision"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--resume", action="store_true")
    args = parser.parse_args()
    _matrix(args.out.resolve(), args.check, args.resume)
