"""Run the highM fixed-speed experiment with the unmodified training client.

Without ``--plan`` the default 54-case matrix keeps the original directory
layout.  With ``--plan`` only the selected tasks run, every task carries a
``task.json`` (ADR-22) and structured progress events go to ``progress.jsonl``.
"""
from __future__ import annotations

import argparse
import base64
import csv
import hashlib
import json
import math
import re
import subprocess
import sys
import threading
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime
from itertools import product
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
import e2e_restart_smoke as smoke
from _proof_harness import clean_env
from _spawn import no_window

import task_record as tr

__all__ = ["main", "SPEEDS", "CASES", "load_plan", "plan_tasks", "seed_env", "scenario_seed",
           "client_seed"]
SPEEDS = (108, 60, 70, 80, 90, 100)
CASES = tuple(product((100, 75, 125), ("default", "7", "17"), SPEEDS))
Case = tuple[int, str, int]
PLAN_SCHEMA_VERSION = 1
TEMPLATE = "highM"

_PROGRESS_LOCK = threading.Lock()


def _hash(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _git_head() -> str:
    try:
        return subprocess.check_output(
            ["git", "-C", str(ROOT), "rev-parse", "HEAD"], text=True
        ).strip()
    except Exception as exc:  # pragma: no cover - diagnostic only
        return f"unavailable: {exc}"


def _net(source: bytes, demand: int) -> bytes:
    """Scale just the six highM entry volumes, preserving all other XML bytes."""
    raw = base64.b64decode(b"".join(source.split()), validate=True)
    volumes = []

    def replace(match: re.Match[bytes]) -> bytes:
        value = int(match[2])
        volumes.append(value)
        return match[1] + str((value * demand + 50) // 100).encode()

    changed = re.sub(rb'(<carInput\s[^>]*?\bvolume=")(\d+)(?=")', replace, raw)
    if volumes != [438, 1650, 438, 150, 500, 150]:
        raise ValueError(f"unexpected highM volumes {volumes}")
    return source if demand == 100 else base64.b64encode(changed)


# ---------------------------------------------------------------------------
# Plan (GUI / CLI shared input)
# ---------------------------------------------------------------------------


def _is_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _default_timing() -> dict:
    return dict(
        time_step=0.1, preheat=180, ctr_period=30, max_sim_time=3600,
        throughput_edge=4, init_speed=108, fixed=True,
    )


def client_seed(plan: dict) -> int:
    """Return the training-client PRNG seed from a plan (default 42)."""
    value = plan.get("client_seed", 42)
    if not _is_int(value) or value < 0:
        raise ValueError("plan.client_seed must be a non-negative integer")
    return value


def scenario_seed(plan: dict) -> str:
    """Validate a scenario identifier before launch or manifest replay."""
    demand_seed = plan.get("demand_seed", "default")
    if demand_seed != "default" and not (
        isinstance(demand_seed, str)
        and re.fullmatch(r"0|[1-9][0-9]{0,19}", demand_seed)
        and int(demand_seed) < 2**64
    ):
        raise ValueError("plan.demand_seed must be 'default' or a canonical decimal u64 string")
    return demand_seed


def load_plan(path: Path) -> dict:
    """Read and validate a plan; timing is frozen to the standard schedule."""
    plan = json.loads(Path(path).read_text(encoding="utf-8-sig"))
    if not isinstance(plan, dict):
        raise ValueError("plan must be a JSON object")
    if plan.get("schema_version") != PLAN_SCHEMA_VERSION:
        raise ValueError(f"plan schema_version must be {PLAN_SCHEMA_VERSION}")
    experiment_id = plan.get("experiment_id")
    if not isinstance(experiment_id, str) or not experiment_id.strip():
        raise ValueError("plan.experiment_id must be a non-empty string")
    if plan.get("template") != TEMPLATE:
        raise ValueError(f"only the {TEMPLATE} template is supported")
    if plan.get("engine") != "rust":
        raise ValueError("sweep.py only runs the rust engine; use cross_engine.py for Java")
    demands = plan.get("demands")
    if not isinstance(demands, list) or not demands or any(
        not _is_int(v) or v <= 0 for v in demands
    ):
        raise ValueError("plan.demands must be a non-empty list of positive integers")
    if len(set(demands)) != len(demands):
        raise ValueError("plan.demands must not repeat")
    seeds = plan.get("seeds")
    if not isinstance(seeds, list) or not seeds:
        raise ValueError("plan.seeds must be a non-empty list")
    for seed in seeds:
        if not isinstance(seed, str) or not seed:
            raise ValueError("plan.seeds entries must be non-empty strings")
        if seed != "default" and not seed.isdigit():
            raise ValueError(f"plan.seeds entry must be 'default' or digits: {seed!r}")
    if len(set(seeds)) != len(seeds):
        raise ValueError("plan.seeds must not repeat")
    speeds = plan.get("speeds")
    if not isinstance(speeds, list) or not speeds or any(
        not _is_int(v) or v not in SPEEDS for v in speeds
    ):
        raise ValueError(f"plan.speeds must be a non-empty subset of {SPEEDS}")
    if len(set(speeds)) != len(speeds):
        raise ValueError("plan.speeds must not repeat")
    repeats = plan.get("repeats", 1)
    if not _is_int(repeats) or not 1 <= repeats <= 20:
        raise ValueError("plan.repeats must be an integer in 1..20")
    client_seed = plan.get("client_seed", 42)
    if not _is_int(client_seed) or client_seed < 0:
        raise ValueError("plan.client_seed must be a non-negative integer")
    timing = plan.get("timing", _default_timing())
    if not isinstance(timing, dict):
        raise ValueError("plan.timing must be an object")
    expected = _default_timing()
    if set(timing) != set(expected):
        raise ValueError(f"plan.timing keys must be exactly {sorted(expected)}")
    for key, value in expected.items():
        if key == "fixed":
            if timing[key] is not value:
                raise ValueError("plan.timing.fixed must be true")
        elif isinstance(value, float):
            if isinstance(timing[key], bool) or not isinstance(timing[key], (int, float)) \
                    or not math.isclose(float(timing[key]), value, abs_tol=1e-9):
                raise ValueError(f"plan.timing.{key} is fixed at {value}; timing is read-only")
        elif timing[key] != value:
            raise ValueError(f"plan.timing.{key} is fixed at {value}; timing is read-only")
    demand_seed = scenario_seed(plan)
    normalized = {
        "demand_seed": demand_seed,
        "schema_version": PLAN_SCHEMA_VERSION,
        "experiment_id": experiment_id.strip(),
        "template": TEMPLATE,
        "engine": "rust",
        "demands": list(demands),
        "seeds": list(seeds),
        "speeds": list(speeds),
        "repeats": repeats,
        "client_seed": client_seed,
        "timing": _default_timing(),
    }
    return normalized


def seed_env(task: dict) -> dict[str, str]:
    """Return explicit Rust seed overrides for both the server and observer."""
    return {key: value for key, value in (
        ("LS_SEED", task["seed"]), ("LS_DEMAND_SEED", task.get("demand_seed", "default"))
    ) if value != "default"}


def plan_tasks(plan: dict) -> list[dict]:
    """Expand a normalized plan into task descriptors (stable order)."""
    tasks = []
    index = 0
    for demand, seed, speed, repeat in product(
        plan["demands"], plan["seeds"], plan["speeds"], range(1, plan["repeats"] + 1)
    ):
        index += 1
        task_id = tr.task_id_for("rust", demand, seed, speed, repeat)
        scenario = plan.get("demand_seed", "default")
        suffix = "" if scenario == "default" else f"_ds{scenario}"
        tasks.append({
            "index": index,
            "demand_seed": scenario,
            "client_seed": client_seed(plan),
            "task_id": task_id + suffix,
            "dir": f"d{demand}_s{seed}_v{speed}_r{repeat}{suffix}",
            "demand_pct": demand,
            "seed": seed,
            "speed_kmh": speed,
            "repeat": repeat,
        })
    return tasks


# ---------------------------------------------------------------------------
# Validation and effective values
# ---------------------------------------------------------------------------


def _validate(folder: Path, speed: int, expected_client_seed: int = 42) -> dict:
    status, = folder.rglob("status.json")
    run = status.parent
    info = json.loads(status.read_text(encoding="utf-8-sig"))
    config = json.loads((run / "config.json").read_text(encoding="utf-8-sig"))
    required = dict(mode="fixed", throughput_edge=4, time_step=0.1, preheat=180,
                    ctr_period=30, max_sim_time=3600, fixed_speed_limit=speed,
                    init_speed=108, seed=expected_client_seed, rsu_id="RSU_1")
    if any(config.get(k) != v for k, v in required.items()):
        raise ValueError("wrong client configuration")
    if info["status"] != "complete" or info["episodes"] != 1 or info["episodes_total"] != 1:
        raise ValueError("incomplete")
    with (run / "episodes.csv").open(encoding="utf-8-sig") as f:
        row, = csv.DictReader(f)
    steps = 0
    with (run / "simulation_steps.csv").open(encoding="utf-8-sig") as f:
        for steps, step in enumerate(csv.DictReader(f), 1):
            if (step["status"] != "ok" or step["error"] or int(step["step"]) != steps
                    or not math.isclose(float(step["simulation_time_after_s"]), steps / 10, abs_tol=1e-5)):
                raise ValueError(f"bad step {steps}")
    records = [json.loads(line) for line in (run / "windows.jsonl").read_text(encoding="utf-8-sig").splitlines()]
    if steps != 36000 or len(records) != 115 or records[0].get("event") != "reset":
        raise ValueError("step/window count")
    exits = 0
    for i, w in enumerate(records[1:]):
        if (w["action"] != sorted(SPEEDS).index(speed) or w["speed_limit_kmh"] != speed or w["window_start"] != 180 + 30*i
                or w["window_end"] != 210 + 30*i or w["sampled_sim_steps"] != 300):
            raise ValueError(f"bad action/window {i}")
        target = (w.get("observation") or {}).get("lastTargetSpeedLimitKmh")
        rsu = w.get("rsu_status") or w.get("observation", {}).get("rsuStatus") or {}
        if target != speed or rsu.get("targetSpeedLimitKmh") != speed:
            raise ValueError(f"target limit mismatch at window {i}")
        exits += w["downstream_exit_count"]
    if exits <= 0 or exits != int(row["downstream_exit_count"]) or int(row["windows"]) != 114:
        raise ValueError("exit count or window total")
    for key in ("mean_reward", "merge_speed_ms", "stop_event_count_sum", "downstream_mean_travel_time_s"):
        if not math.isfinite(float(row[key])):
            raise ValueError(key)
    return row


def _effective(folder: Path, *, sim_seed_controlled: bool) -> tuple[dict, dict]:
    """Return (client config, effective summary) for a completed run folder."""
    status, = folder.rglob("status.json")
    run = status.parent
    config = json.loads((run / "config.json").read_text(encoding="utf-8-sig"))
    records = [json.loads(line) for line in (run / "windows.jsonl").read_text(encoding="utf-8-sig").splitlines()]
    return config, tr.summarize_effective(
        config, records[1:], sim_seed_controlled=sim_seed_controlled
    )


# ---------------------------------------------------------------------------
# Progress events and task execution
# ---------------------------------------------------------------------------


def _emit(root: Path, event: dict) -> None:
    payload = dict(at=datetime.now().astimezone().isoformat(timespec="milliseconds"), **event)
    line = json.dumps(payload, ensure_ascii=False, allow_nan=False)
    with _PROGRESS_LOCK:
        with (root / "progress.jsonl").open("a", encoding="utf8") as handle:
            handle.write(line + "\n")


def _build_info(args: argparse.Namespace) -> dict:
    return {
        "git_head": _git_head(),
        "engine_path": str(args.exe),
        "engine_sha256": _hash(args.exe),
        "engine_bytes": args.exe.stat().st_size,
        "python_path": str(args.python),
        "trainer_main_sha256": _hash(args.trainer),
        "simulator_dir": str(args.simulator_dir),
    }


def _task_record(
    experiment_id: str,
    task: dict,
    out: Path,
    port: int,
    args: argparse.Namespace,
    build: dict,
) -> dict:
    net = out / f"d{task['demand_pct']}.xml"
    config = dict(
        net=str(net), net_sha256=_hash(net),
        demand_pct=task["demand_pct"], speed_kmh=task["speed_kmh"],
        demand_seed=task.get("demand_seed", "default"),
        client_seed=task.get("client_seed", 42), sim_seed=task["seed"], sim_seed_controlled=True,
        repeat=task.get("repeat", 1), port=port,
        time_step=0.1, preheat=180, ctr_period=30, max_sim_time=3600,
        throughput_edge=4, init_speed=108, fixed_speed_limit=task["speed_kmh"],
        client_mode="fixed",
    )
    record = tr.new_task(experiment_id, "rust", config, build, out / task["dir"])
    record["task_id"] = task["task_id"]
    return record


def _run_task(
    out: Path,
    task: dict,
    port: int,
    args: argparse.Namespace,
    *,
    experiment_id: str = "sweep",
    build: dict | None = None,
    total: int = 0,
) -> None:
    """Run, validate and persist one task record (raises on failure)."""
    demand, seed, speed = task["demand_pct"], task["seed"], task["speed_kmh"]
    repeat = task.get("repeat", 1)
    net = out / f"d{demand}.xml"
    folder = out / task["dir"]
    folder.mkdir(exist_ok=True)
    record = _task_record(experiment_id, task, out, port, args, build if build is not None else {})
    task_path = folder / "task.json"

    def publish(status: str, **kwargs: object) -> None:
        tr.write_task_atomic(task_path, tr.set_status(record, status, **kwargs))
        _emit(out, dict(
            event="task", task_id=task["task_id"], status=status,
            index=task.get("index", 0), total=total, detail=kwargs.get("error") or "",
            exit_code=record.get("exit_code"),
        ))

    publish("queued")
    publish("running", started_at=tr.now_iso())
    client_rc: int | None = None
    try:
        env = clean_env()
        env.update(OMP_NUM_THREADS="1", MKL_NUM_THREADS="1", PYTHONUTF8="1")
        server = [str(args.exe), "serve", "--net", str(net), "--port", str(port), "--dt", "0.1"]
        client = [str(args.python), "-u", str(args.trainer), "--mode", "fixed", "--net", str(net),
                  "--simulator_dir", str(args.simulator_dir), "--socket_port", str(port),
                  "--fixed_speed_limit", str(speed), "--throughput_edge", "4", "--device", "cpu",
                  "--seed", str(record["config"]["client_seed"]), "--max_episode", "1",
                  "--max_sim_time", "3600", "--preheat", "180",
                  "--ctr_period", "30", "--init_speed", "108", "--output", str(folder)]
        meta = dict(
            demand_seed=record["config"]["demand_seed"],
            client_seed=record["config"]["client_seed"],
            case=[demand, seed, speed], repeat=repeat, task_id=task["task_id"],
            server=server, client=client, net_sha256=_hash(net),
        )
        (folder / "case.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf8")
        if smoke._port_open(port):
            raise RuntimeError(f"busy port {port}")
        server_env = dict(env, **seed_env(task))
        with (folder / "server.log").open("wb") as log, (folder / "client.log").open("wb") as output:
            proc = subprocess.Popen(server, cwd=folder, stdout=log, stderr=subprocess.STDOUT,
                                    env=server_env, **no_window())
            try:
                if not smoke._wait_port(port, True, 10) or proc.poll() is not None:
                    raise RuntimeError("server startup")
                done = subprocess.run(client, cwd=args.trainer.parent, stdout=output,
                                      stderr=subprocess.STDOUT, timeout=600, check=True, env=env, **no_window())
                client_rc = done.returncode
            finally:
                smoke._kill_tree(proc)
        if not smoke._wait_port(port, False, 10):
            raise RuntimeError(f"port {port} still open")
        publish("validating")
        try:
            row = _validate(folder, speed, record["config"]["client_seed"])
        except Exception as exc:
            validation = {"ok": False, "errors": [str(exc)], "checked_at": tr.now_iso()}
            publish("failed", exit_code=client_rc, error=f"validation: {exc}", validation=validation,
                    ended_at=tr.now_iso())
            raise
        config, effective = _effective(
            folder, sim_seed_controlled=record["config"]["sim_seed_controlled"]
        )
        validation = {"ok": True, "errors": [], "checked_at": tr.now_iso()}
        publish("done", exit_code=client_rc or 0, validation=validation, effective=effective,
                ended_at=tr.now_iso())
        print(folder.name, row["downstream_exit_count"], row["mean_reward"], flush=True)
    except BaseException as exc:
        if record["status"] not in ("failed", "cancelled"):
            publish("failed", exit_code=client_rc, error=repr(exc), ended_at=tr.now_iso(),
                    validation={"ok": False, "errors": [repr(exc)], "checked_at": tr.now_iso()})
        raise


def _run(out: Path, case: Case, port: int, args: argparse.Namespace) -> None:
    """Legacy 3-tuple wrapper kept for existing callers/tests."""
    demand, seed, speed = case
    task = {
        "index": 0, "task_id": tr.task_id_for("rust", demand, seed, speed, 1),
        "dir": f"d{demand}_s{seed}_v{speed}", "demand_pct": demand,
        "seed": seed, "speed_kmh": speed, "repeat": 1,
    }
    _run_task(out, task, port, args)


# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------


def main() -> int:
    """Start an isolated matrix. Refuse to overwrite any previous output."""
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--jobs", type=int, default=3, choices=range(1, 13))
    p.add_argument("--port", type=int, default=7210)
    p.add_argument("--plan", type=Path, default=None,
                   help="JSON plan selecting a subset of tasks (ADR-22)")
    for name in ("exe", "python", "trainer", "simulator_dir", "net"):
        p.add_argument("--" + name.replace("_", "-"), type=Path, default=getattr(smoke, "DEFAULT_" + name.upper()))
    args = p.parse_args()
    out = args.out.resolve()
    paths = {}
    for name in ("exe", "python", "trainer", "simulator_dir", "net"):
        path = getattr(args, name).resolve(strict=True)
        setattr(args, name, path)
        if name != "simulator_dir":
            paths[name] = _hash(path)
    if not 1 <= args.port <= 65536 - args.jobs:
        p.error("port range exceeds 1..65535")

    plan = load_plan(args.plan) if args.plan is not None else None
    tasks: list[dict] = []
    if plan is not None:
        tasks = plan_tasks(plan)
        experiment_id = plan["experiment_id"]
        demands = plan["demands"]
    else:
        experiment_id = "sweep-default"
        demands = [75, 100, 125]
        for index, (demand, seed, speed) in enumerate(CASES, 1):
            tasks.append({
                "index": index, "task_id": tr.task_id_for("rust", demand, seed, speed, 1),
                "dir": f"d{demand}_s{seed}_v{speed}", "demand_pct": demand,
                "seed": seed, "speed_kmh": speed, "repeat": 1,
            })
    cases = [((t["demand_pct"], t["seed"], t["speed_kmh"]), t) for t in tasks]

    source = args.net.read_bytes()
    nets = {d: _net(source, d) for d in demands}
    out.mkdir(parents=True)
    for task in tasks:
        task.setdefault("demand_seed", "default")
        task.setdefault("client_seed", 42)
    manifest = dict(
        schema_version=1, experiment_id=experiment_id, template=TEMPLATE,
        engine="rust", profile="formal", hashes=paths,
        cases=[c for c, _ in cases],
        tasks=[{k: t.get(k) for k in ("index", "task_id", "dir", "demand_pct", "seed", "speed_kmh", "repeat", "demand_seed", "client_seed")}
               for t in tasks],
        expected=len(tasks), plan=plan,
    )
    (out / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf8")
    for demand, data in nets.items():
        (out / f"d{demand}.xml").write_bytes(data)
    _emit(out, dict(event="run", status="running", total=len(tasks), present=0, missing=0))

    build = _build_info(args)
    errors: list[str] = []
    lock = threading.Lock()

    def worker(index: int) -> None:
        for task in tasks[index::args.jobs]:
            try:
                _run_task(out, task, args.port + index, args, experiment_id=experiment_id,
                          build=build, total=len(tasks))
            except BaseException as exc:
                with lock:
                    errors.append(f"{task['task_id']}: {exc}")

    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        list(pool.map(worker, range(args.jobs)))

    done = sum(
        1 for t in tasks
        if (out / t["dir"] / "task.json").is_file()
        and json.loads((out / t["dir"] / "task.json").read_text(encoding="utf8")).get("status") == "done"
    )
    if errors:
        _emit(out, dict(event="run", status="failed", total=len(tasks), present=done,
                        missing=len(tasks) - done, detail="; ".join(errors)))
        for message in errors:
            print("FAILED", message, file=sys.stderr, flush=True)
        return 1
    _emit(out, dict(event="run", status="completed", total=len(tasks), present=done, missing=0))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
