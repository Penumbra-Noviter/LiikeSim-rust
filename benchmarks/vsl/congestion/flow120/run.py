"""T-1171 staged 120% demand socket comparison. Check mode never launches a server."""
from __future__ import annotations

import argparse
import shutil
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path[:0] = [str(ROOT), str(HERE.parents[1])]
from benchmarks.experiments import protocol as api
from benchmarks.experiments import server
from benchmarks.experiments.profile import file_sha256
from benchmarks.vsl.congestion.flow import run as flow

__all__ = []
NET_HASH = "cb71c31f48e8187840a5f5e05b0ec4100efcdbfa2ec22640c45bc9d50408ec4f"
DEMAND = 120
JAVA, JAR, RUST = flow.JAVA, flow.JAR, flow.RUST
PORTS = range(7571, 7576)


def _rust_jobs():
    return [(f"rust-{v}-{i}", False, v == 60, i)
            for v in (108, 60) for i in range(1, 6)]


def _java_jobs(pulse):
    return [(f"java-{'60' if pulse else '108'}-{i}", True, pulse, i)
            for i in range(1, 6)]


def _port(job):
    _, java, pulse, i = job
    return (7570 if java else 7580 + 5 * int(pulse)) + i


def _check_rust(rust):
    base, pulse = rust[:5], rust[5:]
    flow._require(len(base) == len(pulse) == 5, "incomplete group")
    for a, b in zip(base, pulse, strict=True):
        flow._require(max(a["ms"]) < 14 and max(b["ms"][:4]) < 14
                      and a["ms"][:4] == b["ms"][:4], "Rust reference")


def _one(out, job, check):
    name, java, pulse, i = job
    port = _port(job)
    net = out / "highM120.xml"
    engine = out / "jars" / f"simapp-socket-{port}.jar" if java else out / RUST.name
    identity = dict(name=name, port=port, sha256=file_sha256(engine), pulse=pulse, java=java)
    if not java:
        identity.update(seed=str(71800 + i), demand=str(61800 + i))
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
                        data = flow._observe(sim, net, java, pulse, folder)
                    finally:
                        sim.close()
                flow._summary(data, pulse)
                flow._save(path, dict(identity=identity, seconds=time.monotonic()-now, **data))
                seal.write_text(file_sha256(path), encoding="ascii")
            except Exception as exc:
                flow._save(folder / "failure.json", {"error": repr(exc), "details": getattr(exc, "details", None)})
                print("failed", folder.name, repr(exc), flush=True)
                if attempt == 2:
                    raise
        if attempt == 1 and folder.exists() and not seal.exists():
            continue
        flow._require(seal.read_text(encoding="ascii") == file_sha256(path), "damaged record")
        record = flow._read(path)
        flow._require(record["identity"] == identity, "run identity")
        return dict(name=name, attempt=attempt, sha256=file_sha256(path), **flow._summary(record, pulse))


def _matrix(out, check, resume):
    net = out / "highM120.xml"
    manifest = out / "inputs.json"
    if not check and not resume:
        out.mkdir(parents=True)
        net.write_bytes(flow.sweep.demand_net((ROOT / "networks/highM.xml").read_bytes(), DEMAND))
        shutil.copy(RUST, out / RUST.name)
        for port in PORTS:
            cached = ROOT / f"runs/flow1169/jars/simapp-socket-{port}.jar"
            if cached.is_file():
                (out / "jars").mkdir(exist_ok=True)
                shutil.copy(cached, out / "jars" / cached.name)
            server.ensure_port_variant(JAR, out / "jars", port)
    files = [net, out / RUST.name, JAR, JAVA, HERE / "PREREGISTRATION.md", Path(__file__),
             Path(flow.sweep.__file__),
             *[ROOT / "benchmarks/experiments" / f"{m}.py" for m in
               ("server", "protocol", "analysis", "observer", "hidden_desktop")],
             *[out / "jars" / f"simapp-socket-{p}.jar" for p in PORTS]]
    def hashes():
        return dict(flow_driver=file_sha256(Path(flow.__file__)),
                    **{p.name: file_sha256(p) for p in files})
    initial = hashes()
    flow._require(all(initial.values()) and initial[net.name] == NET_HASH, "assets")
    if not check and not resume:
        flow._save(manifest, initial)
    flow._require(initial == flow._read(manifest), "inputs changed")
    results = {}
    def stage(label, jobs):
        with ThreadPoolExecutor(max_workers=5) as pool:
            rows = list(pool.map(lambda job: _one(out, job, check), jobs))
        results[label] = rows
        flow._require(initial == hashes(), "input drift")
        print("complete", label, flush=True)
        return rows
    rust = stage("rust", _rust_jobs())
    _check_rust(rust)
    base = stage("baseline", _java_jobs(False))
    if flow._state(base, 8):
        pulse = stage("pulse", _java_jobs(True))
        results.update(flow._verdict(base, pulse))
    else:
        results.update(decision="not_comparable")
    path = out / "results.json"
    if check:
        flow._require(flow._read(path) == results, "analysis mismatch")
    else:
        flow._save(path, results)
    print(results["decision"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--resume", action="store_true")
    args = parser.parse_args()
    _matrix(args.out.resolve(), args.check, args.resume)
