"""Run the same fixed-speed task on the Java original or the Rust engine.

Each task is a fresh server process in its own working directory and writes the
shared ``task.json`` (ADR-22).  Java runs use a port-matched jar variant; the
original simulation seed is declared uncontrolled and repeats are independent.
"""
from __future__ import annotations

import argparse
import json
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from itertools import product
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
import e2e_restart_smoke as smoke
import make_port_variants
from _proof_harness import clean_env
from _spawn import no_window

import sweep
import task_record as tr

__all__ = ["load_plan", "plan_tasks", "run_task", "record_existing", "ensure_jar", "main"]
PLAN_SCHEMA_VERSION = 1
JAVA = Path(r"D:\Desktop\ai-course\jre\bin\java.exe")
JAR = Path(r"D:\Desktop\ai-course\simapp-socket.jar")
DEFAULT_TIMEOUT = {"java": 5400, "rust": 600}
CREATE_NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def _is_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def load_plan(path: Path) -> dict:
    """Read a cross-engine plan (same fields as sweep + engine java/rust)."""
    plan = json.loads(Path(path).read_text(encoding="utf-8-sig"))
    if not isinstance(plan, dict) or plan.get("schema_version") != PLAN_SCHEMA_VERSION:
        raise ValueError("plan schema_version must be 1")
    if plan.get("template") != "highM":
        raise ValueError("only the highM template is supported")
    if "scenario" in plan:
        raise ValueError("use sweep.py for highM scenario library plans")
    if plan.get("demand_seed", "default") != "default":
        raise ValueError("use sweep.py for Rust demand_seed scenarios")
    engine = plan.get("engine")
    if engine not in ("java", "rust"):
        raise ValueError("plan.engine must be java or rust")
    if not isinstance(plan.get("experiment_id"), str) or not plan["experiment_id"].strip():
        raise ValueError("plan.experiment_id must be a non-empty string")
    demands = plan.get("demands")
    if not isinstance(demands, list) or not demands or any(
        not _is_int(v) or v <= 0 for v in demands
    ) or len(set(demands)) != len(demands):
        raise ValueError("plan.demands must be a non-empty list of unique positive integers")
    seeds = plan.get("seeds")
    if engine == "java":
        if seeds != ["uncontrolled"]:
            raise ValueError("java plan seeds must be ['uncontrolled']")
    elif not isinstance(seeds, list) or not seeds or any(
        not isinstance(s, str) or (s != "default" and not s.isdigit()) for s in seeds
    ) or len(set(seeds)) != len(seeds):
        raise ValueError("rust plan seeds must be unique 'default' or digit strings")
    speeds = plan.get("speeds")
    if not isinstance(speeds, list) or not speeds or any(
        not _is_int(v) or v not in sweep.SPEEDS for v in speeds
    ) or len(set(speeds)) != len(speeds):
        raise ValueError(f"plan.speeds must be a non-empty subset of {sweep.SPEEDS}")
    repeats = plan.get("repeats", 1)
    if not _is_int(repeats) or not 1 <= repeats <= 20:
        raise ValueError("plan.repeats must be an integer in 1..20")
    client_seed = plan.get("client_seed", 42)
    if not _is_int(client_seed) or client_seed < 0:
        raise ValueError("plan.client_seed must be a non-negative integer")
    timing = plan.get("timing", sweep._default_timing())
    for key, expected in sweep._default_timing().items():
        if key == "fixed":
            if timing.get(key) is not True:
                raise ValueError("plan.timing.fixed must be true")
        elif isinstance(expected, float):
            value = timing.get(key)
            if isinstance(value, bool) or not isinstance(value, (int, float)) \
                    or abs(float(value) - expected) > 1e-9:
                raise ValueError(f"plan.timing.{key} is fixed at {expected}; timing is read-only")
        elif timing.get(key) != expected:
            raise ValueError(f"plan.timing.{key} is fixed at {expected}; timing is read-only")
    return {
        "schema_version": PLAN_SCHEMA_VERSION, "experiment_id": plan["experiment_id"].strip(),
        "template": "highM", "engine": engine, "demands": list(demands), "seeds": list(seeds),
        "speeds": list(speeds), "repeats": repeats, "client_seed": client_seed,
        "timing": sweep._default_timing(),
    }


def plan_tasks(plan: dict) -> list[dict]:
    tasks = []
    index = 0
    for demand, seed, speed, repeat in product(
        plan["demands"], plan["seeds"], plan["speeds"], range(1, plan["repeats"] + 1)
    ):
        index += 1
        task_id = tr.task_id_for(plan["engine"], demand, seed, speed, repeat)
        tasks.append({
            "index": index, "task_id": task_id, "dir": task_id,
            "demand_pct": demand, "seed": seed, "speed_kmh": speed, "repeat": repeat,
        })
    return tasks


def _hash(path: Path) -> str:
    return sweep._hash(path)


def _git_head() -> str:
    try:
        return subprocess.check_output(
            ["git", "-C", str(ROOT), "rev-parse", "HEAD"], text=True
        ).strip()
    except Exception as exc:  # pragma: no cover
        return f"unavailable: {exc}"


def ensure_jar(source: Path, out_dir: Path, port: int) -> Path:
    """Return a port-matched variant of the original jar (cached under out_dir)."""
    if port == 7000:
        return source
    out_dir.mkdir(parents=True, exist_ok=True)
    target = out_dir / f"simapp-socket-{port}.jar"
    if target.is_file():
        try:
            make_port_variants.verify(source, target, port)
            return target
        except Exception:
            pass
    make_port_variants.build_variant(source, target, port)
    make_port_variants.verify(source, target, port)
    return target


def _wait_port(port: int, proc: subprocess.Popen[bytes], timeout: float) -> None:
    deadline = time.time() + timeout
    while time.time() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"server exited with {proc.returncode}")
        if smoke._port_open(port):
            return
        time.sleep(0.25)
    raise RuntimeError(f"port {port} not ready after {timeout}s")


def _kill(proc: subprocess.Popen[bytes]) -> None:
    smoke._kill_tree(proc)


def _build_record_config(task: dict, out: Path, port: int, args: argparse.Namespace,
                         engine: str, client_seed: int, *, net: Path | None = None) -> dict:
    net = net if net is not None else out / f"d{task['demand_pct']}.xml"
    return dict(
        net=str(net), net_sha256=_hash(net),
        demand_pct=task["demand_pct"], speed_kmh=task["speed_kmh"],
        client_seed=client_seed,
        sim_seed=task["seed"],
        sim_seed_controlled=(engine != "java"),
        repeat=task.get("repeat", 1), port=port,
        time_step=0.1, preheat=180, ctr_period=30, max_sim_time=3600,
        throughput_edge=4, init_speed=108, fixed_speed_limit=task["speed_kmh"],
        client_mode="fixed",
    )


def _build_info(engine: str, args: argparse.Namespace, jar: Path | None) -> dict:
    if engine == "java":
        source = Path(getattr(args, "jar", JAR))
        return {
            "git_head": _git_head(),
            "engine_path": str(jar),
            "engine_sha256": _hash(jar),
            "engine_bytes": jar.stat().st_size,
            "source_jar_path": str(source),
            "source_jar_sha256": _hash(source) if source.is_file() else "",
            "java_path": str(getattr(args, "java", JAVA)),
            "trainer_main_sha256": _hash(Path(args.trainer)),
        }
    exe = Path(args.exe)
    return {
        "git_head": _git_head(),
        "engine_path": str(exe),
        "engine_sha256": _hash(exe),
        "engine_bytes": exe.stat().st_size,
        "python_path": str(args.python),
        "trainer_main_sha256": _hash(Path(args.trainer)),
    }


def run_task(
    out: Path,
    task: dict,
    engine: str,
    port: int,
    args: argparse.Namespace,
    *,
    experiment_id: str = "cross",
    client_seed: int = 42,
    threshold: float = 0.0,
) -> dict:
    """Run one fresh task and persist queued→running→validating→done/failed."""
    folder = out / task["dir"]
    folder.mkdir(parents=True, exist_ok=False)
    net = out / f"d{task['demand_pct']}.xml"
    request = args.request if hasattr(args, "request") else None
    if request is not None:
        request("running", task, folder, 0, None)
    java_jar = None
    if engine == "java":
        source = Path(getattr(args, "jar", JAR))
        java_jar = source if getattr(args, "use_exact_jar", False) else ensure_jar(
            source, out / "_jars", port
        )
    config = _build_record_config(task, out, port, args, engine, client_seed)
    record = tr.new_task(experiment_id, engine, config, _build_info(engine, args, java_jar), folder)
    record["task_id"] = task["task_id"]
    record["environment"] = {
        "wall_clock_comparable": False,
        "note": "shared host; this task may run concurrently with other simulations/tests",
    }
    task_path = folder / "task.json"

    def publish(status: str, **kwargs: object) -> None:
        tr.write_task_atomic(task_path, tr.set_status(record, status, **kwargs))
        if request is not None:
            request(status, task, folder, record.get("exit_code"), kwargs.get("error"))

    publish("queued")
    publish("running", started_at=tr.now_iso())
    env = clean_env()
    env.update(OMP_NUM_THREADS="1", MKL_NUM_THREADS="1", PYTHONUTF8="1")
    started = time.perf_counter()
    client_rc: int | None = None
    server: subprocess.Popen[bytes] | None = None
    try:
        if smoke._port_open(port):
            raise RuntimeError(f"busy port {port}")
        if engine == "java":
            jar = java_jar
            server_cmd = [str(getattr(args, "java", JAVA)),
                          "-Dfile.encoding=UTF-8", "-Djava.awt.headless=false",
                          "-jar", str(jar)]
            server_env = env
            client = [str(args.python), "-u", str(args.trainer), "--mode", "fixed",
                      "--net", str(net), "--simulator_dir", str(jar.parent),
                      "--simulator_jar", str(jar), "--socket_port", str(port),
                      "--fixed_speed_limit", str(task["speed_kmh"]), "--throughput_edge", "4",
                      "--device", "cpu", "--seed", str(client_seed), "--max_episode", "1",
                      "--max_sim_time", "3600", "--preheat", "180", "--ctr_period", "30",
                      "--init_speed", "108", "--output", str(folder)]
        else:
            server_cmd = [str(args.exe), "serve", "--net", str(net), "--port", str(port), "--dt", "0.1"]
            server_env = env if task["seed"] == "default" else dict(env, LS_SEED=task["seed"])
            client = [str(args.python), "-u", str(args.trainer), "--mode", "fixed",
                      "--net", str(net), "--simulator_dir", str(args.simulator_dir),
                      "--socket_port", str(port), "--fixed_speed_limit", str(task["speed_kmh"]),
                      "--throughput_edge", "4", "--device", "cpu", "--seed", str(client_seed),
                      "--max_episode", "1", "--max_sim_time", "3600", "--preheat", "180",
                      "--ctr_period", "30", "--init_speed", "108", "--output", str(folder)]
            if task["seed"] != "default":
                client_env = env
            else:
                client_env = env
        meta = dict(case=[task["demand_pct"], task["seed"], task["speed_kmh"]],
                    repeat=task.get("repeat", 1), task_id=task["task_id"], engine=engine,
                    server=server_cmd, client=client, net_sha256=_hash(net))
        (folder / "case.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf8")
        with (folder / "server.log").open("wb") as slog, (folder / "client.log").open("wb") as clog:
            server = subprocess.Popen(server_cmd, cwd=folder, env=server_env,
                                      stdout=slog, stderr=subprocess.STDOUT, **no_window())
            _wait_port(port, server, 90 if engine == "java" else 15)
            time.sleep(0.8 if engine == "java" else 0.2)
            done = subprocess.run(client, cwd=Path(args.trainer).parent, env=env, stdout=clog,
                                  stderr=subprocess.STDOUT, timeout=DEFAULT_TIMEOUT[engine], **no_window())
            client_rc = done.returncode
        if server is not None:
            _kill(server)
            try:
                server.wait(timeout=10)
            except Exception:
                pass
            server = None
        if not smoke._wait_port(port, False, 30):
            raise RuntimeError(f"port {port} still open")
        publish("validating")
        try:
            sweep._validate(folder, task["speed_kmh"], client_seed)
        except Exception as exc:
            validation = {"ok": False, "errors": [str(exc)], "checked_at": tr.now_iso()}
            publish("failed", exit_code=client_rc, error=f"validation: {exc}",
                    validation=validation, ended_at=tr.now_iso(),
                    wall_seconds=time.perf_counter() - started)
            raise
        _, effective = sweep._effective(
            folder, sim_seed_controlled=config["sim_seed_controlled"]
        )
        publish("done", exit_code=client_rc or 0,
                validation={"ok": True, "errors": [], "checked_at": tr.now_iso()},
                effective=effective, ended_at=tr.now_iso(),
                wall_seconds=time.perf_counter() - started)
        return record
    except BaseException as exc:
        if record["status"] not in ("failed", "cancelled"):
            publish("failed", exit_code=client_rc, error=repr(exc), ended_at=tr.now_iso(),
                    validation={"ok": False, "errors": [repr(exc)], "checked_at": tr.now_iso()},
                    wall_seconds=time.perf_counter() - started)
        raise
    finally:
        if server is not None:
            _kill(server)
            try:
                server.wait(timeout=10)
            except Exception:
                pass


def record_existing(folder: Path, engine: str, demand: int, *, port: int | None = None) -> dict:
    """Adopt a completed run directory (e.g. a scratch-launched Java run)."""
    folder = Path(folder)
    launch_path = folder / "launch.json"
    launch = json.loads(launch_path.read_text(encoding="utf8")) if launch_path.is_file() else {}
    configs = list(folder.rglob("config.json"))
    if not configs:
        raise FileNotFoundError(f"no config.json under {folder}")
    config_path = configs[0]
    client_config = json.loads(config_path.read_text(encoding="utf-8-sig"))
    speed = int(client_config["fixed_speed_limit"])
    repeat = int(launch.get("repeat", 1))
    if engine == "java":
        seed, controlled = "uncontrolled", False
    else:
        seed = launch.get("seed", "default")
        controlled = True
    net = Path(client_config.get("net", smoke.DEFAULT_NET))
    net_sha = _hash(net) if net.is_file() else ""
    task = {
        "task_id": tr.task_id_for(engine, demand, seed, speed, repeat),
        "dir": folder.name, "demand_pct": demand, "seed": seed,
        "speed_kmh": speed, "repeat": repeat,
    }
    jar = Path(launch.get("jar", JAR))
    build = {
        "git_head": _git_head(),
        "engine_path": str(jar if engine == "java" else smoke.DEFAULT_EXE),
        "engine_sha256": _hash(jar) if jar.is_file() else "",
        "source_jar_path": str(JAR),
        "source_jar_sha256": _hash(JAR) if JAR.is_file() else "",
        "trainer_main_sha256": _hash(Path(smoke.DEFAULT_TRAINER)),
    }
    cfg = _build_record_config(task, folder.parent, launch.get("port", client_config.get("socket_port", 7000)),
                               argparse.Namespace(), engine, int(client_config.get("seed", 42)), net=net)
    cfg["net_sha256"] = net_sha or cfg["net_sha256"]
    record = tr.new_task("cross-engine", engine, cfg, build, folder)
    record["task_id"] = task["task_id"]
    record["environment"] = {
        "wall_clock_comparable": False,
        "note": "adopted completed run; wall clock may be affected by concurrent experiments on this host",
    }
    task_path = folder / "task.json"
    if task_path.exists():
        task_path.unlink()
    tr.write_task_atomic(task_path, tr.set_status(record, "running", started_at=launch.get("started")))
    try:
        sweep._validate(folder, speed, cfg["client_seed"])
        _, effective = sweep._effective(
            folder, sim_seed_controlled=cfg["sim_seed_controlled"]
        )
        rc = launch.get("client_exit_code")
        if rc is None:
            rows = list(folder.rglob("episodes.csv"))
            rc = 0 if rows else None
        tr.write_task_atomic(task_path, tr.set_status(
            record, "done", exit_code=int(rc or 0),
            validation={"ok": True, "errors": [], "checked_at": tr.now_iso()},
            effective=effective, ended_at=launch.get("ended"), wall_seconds=None))
    except Exception as exc:
        tr.write_task_atomic(task_path, tr.set_status(
            record, "failed", exit_code=launch.get("client_exit_code"), error=repr(exc),
            validation={"ok": False, "errors": [repr(exc)], "checked_at": tr.now_iso()},
            ended_at=launch.get("ended")))
        raise
    return record


def _matrix(args: argparse.Namespace) -> int:
    plan = load_plan(args.plan)
    out = args.out.resolve()
    tasks = plan_tasks(plan)
    out.mkdir(parents=True)
    source = args.net.read_bytes()
    paths = {"net": _hash(args.net), "trainer": _hash(args.trainer)}
    if plan["engine"] == "rust":
        paths["exe"] = _hash(args.exe)
    else:
        paths["jar"] = _hash(args.jar)
    (out / "manifest.json").write_text(json.dumps(dict(
        schema_version=1, experiment_id=plan["experiment_id"], engine=plan["engine"],
        profile="formal", plan=plan, hashes=paths,
        tasks=[{**t, "engine": plan["engine"], "profile": "formal"} for t in tasks],
        expected=len(tasks),
    ), ensure_ascii=False, indent=2), encoding="utf8")
    for demand in plan["demands"]:
        (out / f"d{demand}.xml").write_bytes(sweep._net(source, demand))
    if plan["engine"] == "java":
        for worker in range(args.jobs):
            ensure_jar(args.jar, out / "_jars", args.port + worker)
    lock = threading.Lock()
    errors: list[str] = []

    def worker(index: int) -> None:
        for task in tasks[index::args.jobs]:
            try:
                run_task(out, task, plan["engine"], args.port + index, args,
                         experiment_id=plan["experiment_id"], client_seed=plan["client_seed"])
            except BaseException as exc:
                with lock:
                    errors.append(f"{task['task_id']}: {exc}")

    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        list(pool.map(worker, range(args.jobs)))
    for message in errors:
        print("FAILED", message, file=sys.stderr, flush=True)
    return 1 if errors else 0


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="command", required=True)
    m = sub.add_parser("matrix")
    m.add_argument("--plan", type=Path, required=True)
    m.add_argument("--out", type=Path, required=True)
    m.add_argument("--jobs", type=int, default=1, choices=range(1, 10))
    m.add_argument("--port", type=int, default=7000)
    m.add_argument("--engine", default=None, help="must match plan.engine (validated)")
    m.add_argument("--exe", type=Path, default=smoke.DEFAULT_EXE)
    m.add_argument("--java", type=Path, default=JAVA)
    m.add_argument("--jar", type=Path, default=JAR)
    m.add_argument("--python", type=Path, default=smoke.DEFAULT_PYTHON)
    m.add_argument("--trainer", type=Path, default=smoke.DEFAULT_TRAINER)
    m.add_argument("--simulator-dir", type=Path, default=smoke.DEFAULT_SIMULATOR_DIR)
    m.add_argument("--net", type=Path, default=smoke.DEFAULT_NET)
    r = sub.add_parser("record")
    r.add_argument("--root", type=Path, required=True)
    r.add_argument("--engine", choices=("java", "rust"), default="java")
    r.add_argument("--demand", type=int, default=100)
    args = p.parse_args(argv)
    for name in ("exe", "python", "trainer", "simulator_dir", "net", "java", "jar"):
        if hasattr(args, name):
            setattr(args, name, getattr(args, name).resolve(strict=True))
    if args.command == "record":
        count = 0
        for folder in sorted(args.root.iterdir()):
            if not folder.is_dir():
                continue
            candidate = (
                (folder / "launch.json").is_file()
                or (folder / "task.json").is_file()
                or ((folder / "main_out").is_dir() and any(folder.rglob("config.json")))
            )
            if not candidate:
                continue
            try:
                record = record_existing(folder, args.engine, args.demand)
                print(record["task_id"], record["status"], flush=True)
                count += 1
            except Exception as exc:
                print("FAILED", folder.name, exc, file=sys.stderr, flush=True)
        return 0 if count else 1
    plan = load_plan(args.plan)
    if args.engine is not None and args.engine != plan["engine"]:
        p.error("--engine must match plan.engine")
    return _matrix(args)


if __name__ == "__main__":
    raise SystemExit(main())
