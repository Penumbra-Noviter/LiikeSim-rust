"""Preregistered highM dynamic VSL response matrix v2 (Java n=9 per arm).

Reuses the frozen v1 pure metrics/gates/verdict and the shared socket driver;
Java runs launch on an isolated hidden Windows desktop to avoid foreground
windows. Only the Java repeat count and launch desktop differ from v1.
"""
from __future__ import annotations

import argparse
import json
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASE_DIR = HERE.parent
ROOT = HERE.parents[3]
for entry in (BASE_DIR, ROOT, ROOT / "benchmarks/vsl", ROOT / "tools"):
    if str(entry) not in sys.path:
        sys.path.insert(0, str(entry))

import run as base
from benchmarks.experiments.protocol import connect
from benchmarks.experiments.server import ensure_port_variant, start_server

__all__ = [
    "_run_one", "input_fingerprints", "load_preregistration", "main",
    "run_matrix",
]


def _hash(path: Path) -> str:
    return base._hash(path)


def load_preregistration() -> dict:
    """Load and validate the frozen v2 machine preregistration."""
    data = json.loads((HERE / "preregistration.json").read_text(encoding="utf-8"))
    for arm in data["arms"]:
        arm["segments"] = base.sc.validate_schedule(arm["segments"])
    return data


def input_fingerprints(net: Path, exe: Path, jar: Path, java: Path) -> dict:
    """Fingerprint every frozen file and executable used by the v2 matrix."""
    return {
        "files": {
            "v2/PREREGISTRATION.md": _hash(HERE / "PREREGISTRATION.md"),
            "v2/preregistration.json": _hash(HERE / "preregistration.json"),
            "v2/run.py": _hash(Path(__file__)),
            "v1/run.py": _hash(BASE_DIR / "run.py"),
            "benchmarks/vsl/vsl_coverage.py": _hash(ROOT / "benchmarks/vsl/vsl_coverage.py"),
            "benchmarks/vsl/schedule_contract.py": _hash(ROOT / "benchmarks/vsl/schedule_contract.py"),
            "benchmarks/vsl/run_contract.py": _hash(ROOT / "benchmarks/vsl/run_contract.py"),
            "benchmarks/experiments/server.py": _hash(ROOT / "benchmarks/experiments/server.py"),
            "benchmarks/experiments/hidden_desktop.py": _hash(ROOT / "benchmarks/experiments/hidden_desktop.py"),
            "benchmarks/experiments/protocol.py": _hash(ROOT / "benchmarks/experiments/protocol.py"),
        },
        "net": {"path": str(net), "sha256": _hash(net)},
        "exe": {"path": str(exe), "sha256": _hash(exe)},
        "jar": {"path": str(jar), "sha256": _hash(jar)},
        "java": {"path": str(java), "sha256": _hash(java)},
    }


def _run_one(out: Path, task: dict, prereg: dict, args: argparse.Namespace,
             net: Path, exe: Path, java_jar: dict) -> dict:
    folder = out / "runs" / task["id"]
    folder.mkdir(parents=True, exist_ok=False)
    arm = next(a for a in prereg["arms"] if a["id"] == task["arm"])
    timing = prereg["timing"]
    road2 = base.vc.road_lengths(net).get(2)
    if road2 is None:
        raise ValueError("road length for edge 2 missing")
    started = time.perf_counter()
    engine_sha = java_jar["sha256"] if task["engine"] == "java" else _hash(exe)
    record: dict = {
        "run_id": task["id"], "engine": task["engine"], "arm": task["arm"],
        "rep": task["rep"], "seed": task["seed"], "port": task["port"],
        "net_sha256": _hash(net), "schedule": arm["segments"],
        "engine_sha256": engine_sha,
        "engine_path": java_jar["path"] if task["engine"] == "java" else str(exe),
        "launch": "hidden_desktop" if task["engine"] == "java" else "subprocess",
        "status": "failed", "errors": [],
    }
    if task["engine"] == "java":
        record["jar_sha256"] = java_jar["sha256"]
        record["source_jar_sha256"] = java_jar["source_sha256"]
        record["java_sha256"] = _hash(Path(args.java))
    else:
        record["exe_sha256"] = engine_sha
    server_cwd = folder / "server_cwd"
    server_cwd.mkdir()
    try:
        common = {"port": task["port"], "cwd": server_cwd,
                  "log_path": folder / "server.log", "net_path": net,
                  "time_step": timing["tick_s"]}
        if task["engine"] == "rust":
            server_kwargs = {"engine": "rust", "exe": exe,
                             "seed": task["seed"], **common}
        else:
            server_kwargs = {"engine": "java", "jar": Path(java_jar["path"]),
                             "java": Path(args.java), "hidden_desktop": True, **common}
        with start_server(**server_kwargs):
            sim = connect(task["port"])
            try:
                observed = base.observe(sim, net, arm["segments"], road2,
                                        task["engine"], timing)
            finally:
                sim.close()
        samples = observed.pop("samples")
        record.update(observed)
        record["status"] = "valid" if (
            not record["errors"] and record["time_checks_ok"]
            and record["sentinel_ok"] and record["limit_set_ok"]
        ) else "failed"
        samples_path = folder / "samples.jsonl"
        samples_path.write_text(
            "".join(json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n"
                    for row in samples),
            encoding="utf-8",
        )
        record["samples_sha256"] = _hash(samples_path)
        record["sample_count"] = len(samples)
    except BaseException as exc:
        record["errors"] = list(record.get("errors", [])) + [
            f"{type(exc).__name__}: {exc}"
        ]
        record["status"] = "failed"
    finally:
        record["wall_seconds"] = round(time.perf_counter() - started, 3)
        record["completed_at"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
        (folder / "run.json").write_text(
            json.dumps(record, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    if record["status"] != "valid":
        raise RuntimeError(f"{task['id']} failed: {record['errors']}")
    return record


def run_matrix(out: Path, prereg: dict, inputs: dict, tasks: list[dict],
               args: argparse.Namespace) -> None:
    """Run Rust tasks in parallel and Java tasks sequentially (hidden desktop)."""
    java_jar = ensure_port_variant(Path(args.jar), out / "_jars", args.java_port)
    java_jar["source_sha256"] = _hash(Path(args.jar))
    errors: list[str] = []
    lock = threading.Lock()

    def worker(task: dict) -> None:
        try:
            record = _run_one(out, task, prereg, args, Path(args.net),
                              Path(args.exe), java_jar)
            with lock:
                print("DONE", task["id"], record["wall_seconds"], flush=True)
        except BaseException as exc:
            with lock:
                errors.append(f"{task['id']}: {exc}")
                print("FAILED", task["id"], exc, flush=True)

    rust_tasks = [t for t in tasks if t["engine"] == "rust"]
    java_tasks = [t for t in tasks if t["engine"] == "java"]
    with ThreadPoolExecutor(max_workers=max(1, min(args.jobs, len(rust_tasks)))) as pool:
        list(pool.map(worker, rust_tasks))
    for task in java_tasks:
        worker(task)
    if errors:
        raise RuntimeError("; ".join(errors))


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--jobs", type=int, default=3)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--net", type=Path, default=base.DEFAULT_NET)
    parser.add_argument("--exe", type=Path, default=base.DEFAULT_EXE)
    parser.add_argument("--jar", type=Path, default=base.DEFAULT_JAR)
    parser.add_argument("--java", type=Path, default=base.DEFAULT_JAVA)
    parser.add_argument("--rust-port-base", type=int, default=7310)
    parser.add_argument("--java-port", type=int, default=7000)
    args = parser.parse_args(argv)
    for name in ("net", "exe", "jar", "java"):
        setattr(args, name, getattr(args, name).resolve(strict=True))
    out = args.out.resolve()
    prereg = load_preregistration()
    if _hash(args.net) != prereg["network"]["sha256_wrapper"]:
        raise ValueError("network wrapper sha256 does not match preregistration")
    inputs = input_fingerprints(args.net, args.exe, args.jar, args.java)
    tasks = base.plan_tasks(prereg, args.rust_port_base, args.java_port)
    if len(tasks) != int(prereg["runs"]["expected_total_runs"]):
        raise ValueError("task count does not match preregistration")
    windows = base._windows(prereg)
    if args.check:
        base._check_matrix(out, prereg, inputs, tasks, windows)
        print("CHECK OK", flush=True)
        return 0
    if out.exists():
        raise FileExistsError(f"output directory already exists: {out}")
    out.mkdir(parents=True)
    (out / "inputs.json").write_text(
        json.dumps(inputs, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    run_matrix(out, prereg, inputs, tasks, args)
    result_rows, summary_rows, effect_rows, verdict_doc = base._analyze(
        out, prereg, inputs, tasks, windows)
    base._write_analysis(out, result_rows, summary_rows, effect_rows, verdict_doc)
    print(json.dumps({"verdict": verdict_doc["verdict"],
                      "criteria": verdict_doc["engine_criteria"]},
                     ensure_ascii=False), flush=True)
    return 0 if verdict_doc["verdict"] != "invalid" else 1


if __name__ == "__main__":
    raise SystemExit(main())
