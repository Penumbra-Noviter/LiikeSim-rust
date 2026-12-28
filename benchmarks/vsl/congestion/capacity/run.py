"""Staged constant-108 baseline scan. One independent process per observation."""
from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor
import math
from pathlib import Path
import shutil
import sys
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT))
from benchmarks.vsl.congestion.flow import run as flow
from benchmarks.experiments import protocol as api, server
from benchmarks.experiments.observer import _vehicle
from benchmarks.experiments.profile import file_sha256
from benchmarks.vsl.congestion.flow.run import _read, _require, _save

__all__ = []
GRID = (100, 110, 120, 130, 140)
PORTS = range(7571, 7576)


def _plan(phase, levels):
    for pct in levels:
        for engine in ("java", "rust"):
            count = 5 if phase == "confirm" else (1 if engine == "java" else 3)
            for rep in range(1, count + 1):
                i = (100 if phase == "confirm" else 0) + 10 * GRID.index(pct) + rep
                job = dict(phase=phase, pct=pct, engine=engine, rep=rep)
                if engine == "rust":
                    job.update(demand=str(61600 + i), seed=str(71600 + i))
                yield job


def _collect(sim, net, java, name):
    retry = server.start_with_retry(sim, net, 0.1, retry=java)
    data = dict(start=retry, rsu=[], merge=[], traffic=[])
    cursor = 0
    previous = set()
    for tick in range(1, 20401):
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
        if tick > 16800:
            cars = api.get_all_vehicles(sim, flow.ATTRS)
            if tick <= 19200:
                speeds = [v["speed"] for v in map(_vehicle, cars.values())
                          if v["edge"] == 3 and not v["is_transfer"]]
                _require(all(v >= 0 for v in speeds), "negative speed")
                data["merge"].append([tick, len(speeds), math.fsum(speeds)])
            if tick >= 18000:
                current = set(cars)
                if tick == 18000:
                    data["initial"] = len(current)
                else:
                    data["traffic"].append([tick, len(current), len(current-previous), len(previous-current)])
                previous = current
        if tick in (18000, 20400):
            buckets = api.get_edge_exit_lists(sim, [3, 4])
            key = "before" if tick == 18000 else "after"
            data[key], data[key + "_merge"] = buckets[4], buckets[3]
        if tick % 2000 == 0:
            print(name, tick // 10, flush=True)
    data["steps"] = tick
    return data


def _summarize(data):
    summary = flow._summary(data, False)
    rows = data["traffic"]
    _require(len(rows) == 2400, "traffic grid")
    initial = data["initial"]
    _require(type(initial) is int and initial >= 0, "initial population")
    previous = initial
    entered = exited = total = 0
    for i, (tick, n, new, gone) in enumerate(rows, 18001):
        _require(tick == i and all(type(x) is int and x >= 0 for x in (n, new, gone))
                 and gone <= previous and previous + new == n + gone, f"population at {i}")
        entered += new
        exited += gone
        total += n
        previous = n
    _require(exited == summary["exits"] and initial + entered == previous + exited, "outlet ledger")
    return dict(**summary, worst=max(summary["ms"]), passed=max(summary["ms"]) < 14,
                initial=initial, final=previous, entered=entered, in_net=total / len(rows),
                merge_flow=flow._exits(data["before_merge"], data["after_merge"]))


def _name(job):
    return "{phase}-{pct}-{engine}-{rep}".format(**job)


def _cell(out, job, port, check, assets):
    java = job["engine"] == "java"
    name = _name(job)
    net = out / f"highM{job['pct']}.xml"
    engine = out / "jars" / f"simapp-socket-{port}.jar" if java else out / flow.RUST.name
    identity = dict(job=job, port=port, net=assets[net.name], engine=assets[engine.name])
    for attempt in (1, 2):
        folder = out / f"{name}-{attempt}"
        path, seal = folder / "data.json", folder / "sha256.txt"
        if not check and not folder.exists():
            folder.mkdir()
            started = time.monotonic()
            try:
                proc = server.start_server(job["engine"], port=port, cwd=folder / "cwd",
                    log_path=folder / "server.log", net_path=net, exe=engine,
                    jar=engine, java=flow.JAVA, hidden_desktop=java)
                if not java:
                    proc.env = server.rust_env(job["seed"], job["demand"])
                with proc:
                    sim = api.connect(port)
                    try:
                        data = _collect(sim, net, java, name)
                    finally:
                        sim.close()
                _save(path, dict(identity=identity, seconds=time.monotonic()-started, **data))
                _summarize(data)
                seal.write_text(file_sha256(path), encoding="ascii")
            except Exception as exc:
                _save(folder / "failure.json", {"error": repr(exc), "details": getattr(exc, "details", None)})
                print("failed", folder.name, repr(exc), flush=True)
                if attempt == 2:
                    raise
        if attempt == 1 and folder.exists() and not seal.exists():
            continue
        digest = file_sha256(path)
        _require(digest and digest == seal.read_text(encoding="ascii"), f"damaged {name}")
        record = _read(path)
        _require(record["identity"] == identity, f"wrong inputs {name}")
        return dict(**job, attempt=attempt, sha256=digest, **_summarize(record))


def _select(rows):
    worst = {p: max(r["worst"] for r in rows if r["pct"] == p) for p in GRID}
    return list(min(zip(GRID, GRID[1:]), key=lambda pair: max(worst[p] for p in pair)))


def _decide(rows, pair):
    counts = {}
    for pct in pair:
        for engine in ("java", "rust"):
            subset = [r for r in rows if r["pct"] == pct and r["engine"] == engine]
            _require(sorted(r["rep"] for r in subset) == [1,2,3,4,5]
                     and all(r["phase"] == "confirm" for r in subset), "invalid confirmation")
            counts[f"{pct}-{engine}"] = sum(r["passed"] for r in subset)
    return dict(counts=counts, restart_at_pct=pair[0] if min(counts.values()) >= 4 else None)


def _stage(out, phase, levels, check, assets):
    jobs = list(_plan(phase, levels))
    def lane(index, engine):
        group = [job for job in jobs if job["engine"] == engine]
        port = PORTS[index] + (10 if engine == "rust" else 0)
        return [_cell(out, job, port, check, assets) for job in group[index::5]]
    with ThreadPoolExecutor(max_workers=10) as executor:
        tasks = [executor.submit(lane, i, engine) for engine in ("java", "rust") for i in range(5)]
        rows = [r for task in tasks for r in task.result()]
    _require(sorted(map(_name, rows)) == sorted(map(_name, jobs)), "missing or duplicate cells")
    return sorted(rows, key=_name)


def _matrix(out, check, resume):
    def freeze(name, obj):
        path = out / name
        if not check and not path.exists():
            _save(path, obj)
        _require(_read(path) == obj, f"{name} mismatch")

    source = ROOT / "networks/highM.xml"
    if not check and not resume:
        out.mkdir(parents=True)
        shutil.copy(flow.RUST, out / flow.RUST.name)
        for port in PORTS:
            cached = ROOT / f"runs/flow1169/jars/simapp-socket-{port}.jar"
            if cached.is_file():
                (out / "jars").mkdir(exist_ok=True)
                shutil.copy(cached, out / "jars" / cached.name)
            server.ensure_port_variant(flow.JAR, out / "jars", port)
        for pct in GRID:
            (out / f"highM{pct}.xml").write_bytes(flow.sweep.demand_net(source.read_bytes(), pct))
    paths = [source, flow.JAR, flow.JAVA, out / flow.RUST.name, HERE / "PREREGISTRATION.md",
             Path(__file__), Path(flow.sweep.__file__),
             *[out / f"highM{p}.xml" for p in GRID],
             *[out / "jars" / f"simapp-socket-{p}.jar" for p in PORTS],
             *[ROOT / "benchmarks/experiments" / f"{m}.py"
               for m in ("server", "protocol", "observer", "hidden_desktop")]]
    def hashes():
        return dict(flow_driver=file_sha256(Path(flow.__file__)),
                    **{p.name: file_sha256(p) for p in paths})
    assets = hashes()
    _require(all(assets.values()), "missing inputs")
    if check or resume:
        _require(_read(out / "inputs.json") == assets, "input drift")
    freeze("inputs.json", assets)
    scan = _stage(out, "scan", GRID, check, assets)
    pair = _select(scan)
    _require(assets == hashes(), "scan input drift")
    freeze("selection.json", dict(scan=scan, pair=pair))
    print("selection", pair, flush=True)
    confirm = _stage(out, "confirm", pair, check, assets)
    decision = _decide(confirm, pair)
    _require(assets == hashes(), "confirmation input drift")
    freeze("results.json", dict(confirm=confirm, pair=pair, **decision))
    print(decision)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--resume", action="store_true")
    args = parser.parse_args()
    _matrix(args.out.resolve(), args.check, args.resume)
