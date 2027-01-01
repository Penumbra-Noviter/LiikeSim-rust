"""Run fixed-speed experiments on highM or a plan-supplied network.

Without ``--plan`` the default 54-case matrix keeps the original directory
layout.  With ``--plan`` only the selected tasks run, every task carries a
``task.json`` (ADR-22) and structured progress events go to ``progress.jsonl``.
"""
from __future__ import annotations

import argparse
import base64
import codecs
import json
import re
import subprocess
import sys
import threading
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime
from itertools import product
from pathlib import Path
from xml.parsers import expat

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "tools"))
import e2e_restart_smoke as smoke
from _proof_harness import clean_env
from _spawn import no_window

import plan_contract as pc
import run_contract as rc
import task_record as tr
from benchmarks.experiments.demand import decode_network_bytes, scaled_volume, sha256_hex

__all__ = ["main", "SPEEDS", "CASES", "load_plan", "plan_tasks", "seed_env", "scenario_seed",
           "client_seed", "scaled_net", "uniform_demand_net", "scenario_net", "demand_net", "normalize_scenario",
           "scenario_volumes", "HIGHM_VOLUMES", "SCENARIO_SPLITS"]
SPEEDS = pc.SPEEDS
CASES = tuple(product((100, 75, 125), ("default", "7", "17"), SPEEDS))
Case = tuple[int, str, int]
PLAN_SCHEMA_VERSION = pc.PLAN_SCHEMA_VERSION
TEMPLATE = pc.TEMPLATE
#: highM 六条 carInput 的基准容量，顺序 = 主线路段 1 的三个时段 + 匝道 5 的三个时段。
HIGHM_VOLUMES = pc.HIGHM_VOLUMES
SCENARIO_SPLITS = pc.SCENARIO_SPLITS
SCENARIO_ID_RE = pc.SCENARIO_ID_RE

_PROGRESS_LOCK = threading.Lock()


def _hash(path: Path) -> str:
    return rc.hash_file(path)


def _git_head() -> str:
    return rc.git_head(ROOT)


_CAR_INPUT_VOLUME = rb'(<carInput\s[^>]*?\bvolume=")(\d+)(?=")'


def car_input_volumes(source: bytes) -> tuple[int, ...]:
    """Return every ``carInput.volume`` in document order (plain or base64 input)."""
    source = bytes(source)
    raw = (
        source
        if source.lstrip().startswith(b"<")
        else base64.b64decode(b"".join(source.split()), validate=True)
    )
    return tuple(int(match[2]) for match in re.finditer(_CAR_INPUT_VOLUME, raw))


def scaled_net(
    source: bytes, pcts: list[int] | tuple[int, ...], volumes: object = None
) -> bytes:
    """Scale the network's ``carInput`` volumes by period-specific percentages.

    ``pcts`` order is mainline periods 0/1/2 then ramp periods 0/1/2 (six values).
    ``volumes`` is the expected baseline in the same order and defaults to the highM
    volumes, so existing callers keep their contract. Each volume uses the existing
    half-up integer rounding ``(volume * pct + 50) // 100``; all-100 returns the
    original source bytes unchanged.
    """
    if not isinstance(pcts, (list, tuple)) or len(pcts) != len(HIGHM_VOLUMES):
        raise ValueError(f"pcts must be {len(HIGHM_VOLUMES)} positive integers")
    if any(not _is_int(v) or v <= 0 for v in pcts):
        raise ValueError("pcts must be positive integers")
    expected = HIGHM_VOLUMES if volumes is None else tuple(volumes)
    if len(expected) != len(pcts):
        raise ValueError(
            f"场景模式要求路网恰有 {len(pcts)} 条 carInput（两条入口 × 三个时段），"
            f"实际 {len(expected)} 条；请改用 net_path 加需求倍率"
        )
    source = bytes(source)
    raw = base64.b64decode(b"".join(source.split()), validate=True)
    found = [int(match[2]) for match in re.finditer(_CAR_INPUT_VOLUME, raw)]
    if tuple(found) != expected:
        raise ValueError(
            f"unexpected carInput volumes {found}（期望 {list(expected)}）"
        )
    if all(pct == 100 for pct in pcts):
        return source
    factors = iter(pcts)

    def replace(match: re.Match[bytes]) -> bytes:
        value = int(match[2])
        pct = next(factors)
        return match[1] + str((value * pct + 50) // 100).encode()

    changed = re.sub(_CAR_INPUT_VOLUME, replace, raw)
    return base64.b64encode(changed)


def _net(source: bytes, demand: int) -> bytes:
    """Scale all six highM entry volumes by one uniform percentage."""
    if not _is_int(demand) or demand <= 0:
        raise ValueError("demand must be a positive integer")
    return scaled_net(source, [demand] * len(HIGHM_VOLUMES))


_ATTRIBUTE = re.compile(rb"""\s+([^\s=/>]+)\s*=\s*(["'])(.*?)\2""", re.DOTALL)
_MAX_EXACT = (1 << 53) - 1  # Rust stores carInput volumes as f64.


def uniform_demand_net(source: bytes, demand: int) -> bytes:
    """Validate all inputs and replace only their volume digits, preserving 100% verbatim."""
    if not _is_int(demand) or demand <= 0:
        raise ValueError("demand must be a positive integer")
    raw = source.removeprefix(codecs.BOM_UTF8)
    wrapped = not raw.lstrip().startswith(b"<")
    xml = decode_network_bytes(raw).encode("utf-8")
    parser = expat.ParserCreate("utf-8")
    changed = bytearray()
    cursor = 0

    def reject_doctype(*_: object) -> None:
        raise ValueError("当前地图不支持 XML DOCTYPE")

    def visit(name: str, attrs: dict[str, str]) -> None:
        nonlocal cursor
        if name != "carInput":
            return
        # Expat locates real elements. Walk quoted attributes to preserve every other byte.
        offset = parser.CurrentByteIndex + len(b"<carInput")
        while attr := _ATTRIBUTE.match(xml, offset):
            if attr[1] == b"volume":
                if not attr[3].isdigit():
                    break
                base = int(attr[3])
                scaled = scaled_volume(base, demand)
                if max(base, scaled) > _MAX_EXACT:
                    raise ValueError("carInput.volume 超出精确整数范围")
                changed.extend(xml[cursor:attr.start(3)])
                changed.extend(str(scaled).encode("ascii"))
                cursor = attr.end(3)
                return
            offset = attr.end()
        raise ValueError(f"carInput cino={attrs.get('cino', '?')} 的 volume 须为非负整数")

    parser.StartDoctypeDeclHandler = reject_doctype
    parser.StartElementHandler = visit
    try:
        parser.Parse(xml, True)
    except expat.ExpatError as exc:
        raise ValueError(f"当前地图 XML 无效：{exc}") from exc
    if not cursor:
        raise ValueError("当前地图缺少 carInput")
    if demand == 100:
        return source
    changed.extend(xml[cursor:])
    bom = codecs.BOM_UTF8 if source.startswith(codecs.BOM_UTF8) else b""
    return bom + (base64.b64encode(changed) if wrapped else bytes(changed))


def demand_net(source: bytes, demand: int) -> bytes:
    """Public adapter for runners that scale one uniform demand percentage."""
    return _net(source, demand)


def normalize_scenario(value: object) -> dict:
    """Compatibility adapter to the single plan contract owner."""
    return pc.normalize_scenario(value)


def scenario_volumes(scenario: dict, volumes: object = None) -> tuple[int, ...]:
    """Compatibility adapter to the single plan contract owner."""
    return pc.scenario_volumes(scenario, volumes)


def scenario_net(source: bytes, scenario: dict) -> bytes:
    """Return the scenario-specific network bytes.

    The pct contract is fixed at two entries by three periods, so any network with
    exactly six ``carInput`` values can carry a scenario. Baselines are read from
    ``source`` itself, which lets a catalog point at a non-highM network through
    ``plan.scenario.network``.
    """
    scene = normalize_scenario(scenario)
    return scaled_net(
        source,
        scene["mainline_pct"] + scene["ramp_pct"],
        volumes=car_input_volumes(source),
    )


# ---------------------------------------------------------------------------
# Plan (GUI / CLI shared input)
# ---------------------------------------------------------------------------


def _is_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _default_timing() -> dict:
    """Compatibility adapter to the single plan contract owner."""
    return pc.default_timing()


def client_seed(plan: dict) -> int:
    """Compatibility adapter to the single plan contract owner."""
    return pc.client_seed(plan)


def _demand_seed_value(value: object, name: str) -> str:
    """Compatibility adapter to the single plan contract owner."""
    return pc.demand_seed_value(value, name)


def scenario_seed(plan: dict) -> str:
    """Compatibility adapter to the single plan contract owner."""
    return pc.scenario_seed(plan)


def load_plan(path: Path) -> dict:
    """Read and validate a Rust sweep plan through the plan contract owner."""
    plan = pc.load_plan(path)
    if plan["engine"] != "rust":
        raise ValueError("sweep.py only runs the rust engine; use cross_engine.py for Java")
    return plan


def seed_env(task: dict) -> dict[str, str]:
    """Compatibility adapter to the shared run contract."""
    return rc.seed_env(task)


def plan_tasks(plan: dict) -> list[dict]:
    """Expand a sweep plan into its legacy directory layout."""
    tasks = pc.plan_tasks(plan, dir_style="sweep")
    if plan.get("net_path"):
        # Keep the original filename for resumable single-demand attempts.
        for task in tasks:
            task["net_file"] = (
                "current.xml" if plan["demands"] == [100] else f"d{task['demand_pct']}.xml"
            )
    return tasks


def task_profile(task: dict) -> dict | None:
    """按任务携带的 profile 路径加载路网口径；没有则走 highM 冻结默认。"""
    name = task.get("network")
    return pc.load_network_profile(pc.repo_root() / name) if name else None


# ---------------------------------------------------------------------------
# Validation and effective values
# ---------------------------------------------------------------------------


def _validate(folder: Path, speed: int, expected_client_seed: int = 42,
              *, timing: dict | None = None, rsu_id: str = "RSU_1") -> dict:
    """Compatibility adapter to the shared run contract."""
    return rc.validate_run_folder(folder, speed, expected_client_seed,
                                  timing=timing, rsu_id=rsu_id)


def _effective(folder: Path, *, sim_seed_controlled: bool) -> tuple[dict, dict]:
    """Compatibility adapter to the shared run contract."""
    return rc.effective_summary(folder, sim_seed_controlled=sim_seed_controlled)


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
    net = out / task.get("net_file", f"d{task['demand_pct']}.xml")
    profile = task_profile(task)
    timing = profile["timing"] if profile else pc.default_timing()
    config = dict(
        net=str(net), net_sha256=_hash(net),
        demand_pct=task["demand_pct"], speed_kmh=task["speed_kmh"],
        demand_seed=task.get("demand_seed", "default"),
        client_seed=task.get("client_seed", 42), sim_seed=task["seed"], sim_seed_controlled=True,
        repeat=task.get("repeat", 1), port=port,
        time_step=timing["time_step"], preheat=timing["preheat"],
        ctr_period=timing["ctr_period"], max_sim_time=timing["max_sim_time"],
        throughput_edge=timing["throughput_edge"], init_speed=timing["init_speed"],
        fixed_speed_limit=task["speed_kmh"], client_mode="fixed",
    )
    if "scenario_id" in task:
        config.update(
            scenario_id=task["scenario_id"], split=task["split"],
            mainline_pct=list(task["mainline_pct"]), ramp_pct=list(task["ramp_pct"]),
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
    net = out / task.get("net_file", f"d{demand}.xml")
    folder = out / task["dir"]
    folder.mkdir(exist_ok=True)
    record = _task_record(experiment_id, task, out, port, args, build if build is not None else {})
    task_path = folder / "task.json"

    def publish(status: str, **kwargs: object) -> None:
        rc.write_task_status(task_path, record, status, **kwargs)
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
        profile = task_profile(task)
        timing = profile["timing"] if profile else pc.default_timing()
        server = [str(args.exe), "serve", "--net", str(net), "--port", str(port),
                  "--dt", str(timing["time_step"])]
        client = [str(args.python), "-u", str(args.trainer), "--mode", "fixed", "--net", str(net),
                  *pc.timing_cli_args(timing), "--simulator_dir", str(args.simulator_dir),
                  "--socket_port", str(port), "--fixed_speed_limit", str(speed),
                  "--device", "cpu", "--seed", str(record["config"]["client_seed"]),
                  "--max_episode", "1", "--output", str(folder)]
        if profile is not None:
            client += pc.trainer_cli_args(profile)
        meta = dict(
            demand_seed=record["config"]["demand_seed"],
            client_seed=record["config"]["client_seed"],
            case=[demand, seed, speed], repeat=repeat, task_id=task["task_id"],
            server=server, client=client, net_sha256=_hash(net),
        )
        if "scenario_id" in task:
            meta.update(
                scenario_id=task["scenario_id"], split=task["split"],
                mainline_pct=list(task["mainline_pct"]), ramp_pct=list(task["ramp_pct"]),
            )
        (folder / "case.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf8")
        server_env = dict(env, **seed_env(task))
        with (folder / "client.log").open("wb") as output:
            with rc.start_server(server, cwd=folder, env=server_env, port=port, timeout=10,
                                   log_path=folder / "server.log"):
                done = subprocess.run(client, cwd=args.trainer.parent, stdout=output,
                                      stderr=subprocess.STDOUT, timeout=600, check=True, env=env, **no_window())
                client_rc = done.returncode
        publish("validating")
        try:
            row = _validate(folder, speed, record["config"]["client_seed"],
                            timing=timing, rsu_id=(profile or {}).get("rsu_id", "RSU_1"))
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


def _task_is_done(out: Path, task: dict) -> bool:
    """Whether a task already has a validated done task.json under ``out``."""
    path = out / task["dir"] / "task.json"
    try:
        record = json.loads(path.read_text(encoding="utf8"))
    except (OSError, ValueError):
        return False
    validation = record.get("validation")
    return (record.get("status") == "done"
            and (not isinstance(validation, dict) or validation.get("ok") is True))


def _backup_incomplete_dir(out: Path, name: str) -> Path:
    """Move an incomplete task directory aside so the original attempt is preserved."""
    for index in range(1, 10_000):
        candidate = out / f"{name}.incomplete-{index}"
        if not candidate.exists():
            (out / name).rename(candidate)
            return candidate
    raise FileExistsError(f"无法为未完成任务目录找到备份名: {name}")


def main() -> int:
    """Start an isolated matrix; with --resume continue an existing attempt.

    Without ``--resume`` an existing output directory is refused.  With
    ``--resume`` the existing manifest/plan/network bytes must match; validated
    done tasks are reused, incomplete task directories are moved aside as
    ``*.incomplete-N`` (never overwritten) and only the remaining tasks run.
    """
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out", type=Path, required=True)
    jobs_low, jobs_high = pc.integer_bounds("jobs")
    p.add_argument("--jobs", type=int, default=3, choices=range(jobs_low, jobs_high + 1))
    p.add_argument("--port", type=int, default=7210)
    p.add_argument("--plan", type=Path, default=None,
                   help="JSON plan selecting a subset of tasks (ADR-22)")
    p.add_argument("--resume", action="store_true",
                   help="断点续跑已有 attempt/data：复用已完成 task.json，重跑未完成任务")
    for name in ("exe", "python", "trainer", "simulator_dir", "net"):
        p.add_argument("--" + name.replace("_", "-"), type=Path, default=getattr(smoke, "DEFAULT_" + name.upper()))
    args = p.parse_args()
    out = args.out.resolve()
    paths = {}
    for name in ("exe", "python", "trainer", "simulator_dir"):
        path = getattr(args, name).resolve(strict=True)
        setattr(args, name, path)
        if name != "simulator_dir":
            paths[name] = _hash(path)
    if not 1 <= args.port <= 65536 - args.jobs:
        p.error("port range exceeds 1..65535")

    plan = load_plan(args.plan) if args.plan is not None else None
    tasks: list[dict] = []
    scenario = None
    if plan is not None:
        tasks = plan_tasks(plan)
        experiment_id = plan["experiment_id"]
        scenario = plan.get("scenario")
        demands = plan["demands"] if scenario is None else None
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

    plan_net = plan.get("net_path") if plan is not None else None
    # 场景可自带网：`plan.scenario.network` 是本仓相对路径（catalog 的 network 字段）。
    # 场景模式与 net_path 互斥，所以这里二者不会同时出现。
    scenario_net_path = None
    if plan_net is None and scenario is not None and scenario.get("network"):
        name = scenario["network"]
        # 纯标识符沿用旧口径映射到 networks/<id>.xml；否则按仓库相对路径解析。
        scenario_net_path = ROOT / name if "/" in name else ROOT / "networks" / f"{name}.xml"
    source = Path(plan_net or scenario_net_path or args.net).resolve(strict=True).read_bytes()
    paths["net"] = sha256_hex(source)
    if plan_net:
        files = {task["demand_pct"]: task["net_file"] for task in tasks}
        nets = {name: uniform_demand_net(source, pct) for pct, name in files.items()}
    elif scenario is not None:
        nets = {f"sc{scenario['id']}.xml": scenario_net(source, scenario)}
    else:
        nets = {f"d{d}.xml": _net(source, d) for d in demands}
    for task in tasks:
        task.setdefault("demand_seed", "default")
        task.setdefault("client_seed", 42)
    manifest_tasks = []
    for task in tasks:
        item = {k: task.get(k) for k in (
            "index", "task_id", "dir", "demand_pct", "seed", "speed_kmh", "repeat",
            "demand_seed", "client_seed",
        )}
        for key in ("scenario_id", "split", "mainline_pct", "ramp_pct", "net_file"):
            if key in task:
                item[key] = task[key]
        manifest_tasks.append(item)
    manifest = dict(
        schema_version=1, experiment_id=experiment_id, template=TEMPLATE,
        engine="rust", profile="formal", hashes=paths,
        cases=[c for c, _ in cases],
        tasks=manifest_tasks,
        expected=len(tasks), plan=plan,
    )
    if args.resume:
        if not out.is_dir():
            raise ValueError(f"--resume 需要已存在的输出目录: {out}")
        manifest_path = out / "manifest.json"
        if not manifest_path.is_file():
            raise ValueError(f"--resume 缺少既有 manifest.json: {manifest_path}")
        existing = json.loads(manifest_path.read_text(encoding="utf8"))
        if existing.get("plan") != plan or existing.get("tasks") != manifest_tasks:
            raise ValueError("--resume 的既有 manifest 与当前计划/任务不一致，拒绝混跑")
        if existing.get("hashes") != paths:
            # Old current.xml manifests hashed --net. Require the archived input as proof.
            current = out / "current.xml"
            if not (plan_net and demands == [100] and current.is_file()
                    and current.read_bytes() == source and args.net.is_file()
                    and existing.get("hashes") == dict(paths, net=_hash(args.net))):
                raise ValueError("--resume 的既有输入指纹与当前可执行/训练/路网文件不一致")
        for name, data in nets.items():
            path = out / name
            if path.is_file():
                if path.read_bytes() != data:
                    raise ValueError(f"--resume 的既有网络文件不一致: {name}")
            else:
                path.write_bytes(data)
        manifest = existing
    else:
        out.mkdir(parents=True)
        (out / "manifest.json").write_text(
            json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf8")
        for name, data in nets.items():
            (out / name).write_bytes(data)

    pending: list[dict] = []
    skipped_done = 0
    if args.resume:
        for task in tasks:
            if _task_is_done(out, task):
                skipped_done += 1
                continue
            folder = out / task["dir"]
            if folder.exists():
                _backup_incomplete_dir(out, task["dir"])
            pending.append(task)
    else:
        pending = list(tasks)
    _emit(out, dict(event="run", status="running", total=len(tasks),
                    present=skipped_done, missing=len(pending)))

    build = _build_info(args)
    errors: list[str] = []
    lock = threading.Lock()

    if pending:
        jobs_eff = min(args.jobs, len(pending))
        def worker(slot: int) -> None:
            for task in pending[slot::jobs_eff]:
                try:
                    _run_task(out, task, args.port + slot, args, experiment_id=experiment_id,
                              build=build, total=len(tasks))
                except BaseException as exc:
                    with lock:
                        errors.append(f"{task['task_id']}: {exc}")

        with ThreadPoolExecutor(max_workers=jobs_eff) as pool:
            list(pool.map(worker, range(jobs_eff)))

    done = sum(1 for t in tasks if _task_is_done(out, t))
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
