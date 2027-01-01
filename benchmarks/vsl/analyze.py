"""Replay fixed schedules and cross-check all exit windows before aggregating.

Supports the legacy full 54-case matrix (task list derived from ``sweep.CASES``)
and new plan runs (``manifest.json`` has a ``tasks`` list).  Partial matrices are
explicit: ``analysis.json`` records expected/present/missing/invalid and the
dashboard header is derived from what was actually verified.
"""
from __future__ import annotations

import argparse
import csv
import json
import math
import statistics
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import plan_contract as pc
import run_contract as rc
import sweep
from _proof_harness import clean_env
from _spawn import no_window

__all__ = ["main"]
OBSERVER = rc.ROOT / "target/release/examples/vsl_observe.exe"


def _jsonl(path: Path) -> list[dict]:
    return [json.loads(line) for line in path.read_text(encoding="utf-8-sig").splitlines()]


def _tasks(root: Path) -> tuple[list[dict], dict]:
    manifest = json.loads((root / "manifest.json").read_text(encoding="utf-8-sig"))
    plan = manifest.get("plan") or {}
    meta = dict(
        engine=manifest.get("engine", "rust"),
        profile=manifest.get("profile", "formal"),
        expected=int(manifest.get("expected", 0)),
        experiment_id=manifest.get("experiment_id", root.name),
    )
    scene = None
    if isinstance(plan, dict) and "scenario" in plan:
        scene = pc.normalize_scenario(plan["scenario"])
        meta["scenario"] = scene
    scenario = scene["demand_seed"] if scene is not None else pc.scenario_seed(plan)
    meta["demand_seed"] = scenario
    expected_client_seed = pc.client_seed(plan)
    meta["client_seed"] = expected_client_seed
    if isinstance(manifest.get("tasks"), list):
        tasks = []
        for item in manifest["tasks"]:
            task = dict(item)
            if task.get("demand_seed", "default") != scenario:
                raise ValueError("demand_seed differs from plan")
            if task.get("client_seed", 42) != expected_client_seed:
                raise ValueError("client_seed differs from plan")
            if scene is not None:
                if task.get("scenario_id") != scene["id"]:
                    raise ValueError("scenario_id differs from plan")
                if task.get("split") != scene["split"]:
                    raise ValueError("scenario split differs from plan")
                if task.get("mainline_pct") != scene["mainline_pct"]:
                    raise ValueError("scenario mainline_pct differs from plan")
                if task.get("ramp_pct") != scene["ramp_pct"]:
                    raise ValueError("scenario ramp_pct differs from plan")
                if task.get("seed") != scene["interaction_seed"]:
                    raise ValueError("scenario interaction seed differs from plan")
            task["client_seed"] = expected_client_seed
            task.setdefault("engine", meta["engine"])
            task.setdefault("profile", meta["profile"])
            tasks.append(task)
        meta["expected"] = max(meta["expected"], len(tasks))
        return tasks, meta
    if scene is not None:
        raise ValueError("scenario manifest requires a tasks list")
    # Legacy layout (batch 208 and earlier): no task list, old directory keys.
    tasks = []
    for index, (demand, seed, speed) in enumerate(sweep.CASES, 1):
        tasks.append({
            "index": index,
            "task_id": f"rust_d{demand}_s{seed}_v{speed}_r1",
            "dir": f"d{demand}_s{seed}_v{speed}",
            "demand_pct": demand,
            "seed": seed,
            "speed_kmh": speed,
            "repeat": 1,
            "engine": "rust",
            "profile": "formal",
        })
    meta["expected"] = max(meta["expected"], len(tasks))
    return tasks, meta


def _plan_frozen(root: Path) -> tuple[dict, str]:
    """读取运行台账冻结的时序与 RSU 编号。

    时序取 `plan.timing`，RSU 取 `plan.network` 指向的路网口径 profile（缺省 RSU_1）。
    二者都由计划固化，不由观察器默认值决定。
    """
    manifest_path = root / "manifest.json"
    plan = {}
    if manifest_path.is_file():
        plan = json.loads(manifest_path.read_text(encoding="utf-8-sig")).get("plan") or {}
    timing = plan.get("timing") or pc.default_timing()
    rsu_id = "RSU_1"
    name = plan.get("network")
    if name:
        path = Path(name)
        if not path.is_absolute():
            path = pc.repo_root() / path
        rsu_id = pc.load_network_profile(path)["rsu_id"]
    return timing, rsu_id


def _expected_windows(root: Path) -> int:
    timing, _ = _plan_frozen(root)
    return int(round((float(timing["max_sim_time"]) - float(timing["preheat"]))
                     / float(timing["ctr_period"])))


def _replay(root: Path, task: dict) -> None:
    if task.get("engine", "rust") != "rust" or task.get("profile", "formal") != "formal":
        raise ValueError(f"observer only supports formal rust tasks: {task['dir']}")
    demand, speed = task["demand_pct"], task["speed_kmh"]
    net = root / task.get("net_file", f"d{demand}.xml")
    timing, rsu_id = _plan_frozen(root)
    step = float(timing["time_step"])
    # 观察器按 tick 计窗口；把冻结时序换算成 tick 后显式传入，避免默认值漂移。
    warm = int(round(float(timing["preheat"]) / step))
    period = int(round(float(timing["ctr_period"]) / step))
    ticks = int(round(float(timing["max_sim_time"]) / step))
    exit_edge = int(timing["throughput_edge"])
    env = dict(clean_env(), **rc.seed_env(task))
    result = subprocess.run(
        [str(OBSERVER), str(net), str(speed),
         "--rsu-id", rsu_id, "--exit-edge", str(exit_edge),
         "--warm", str(warm), "--period", str(period), "--ticks", str(ticks)],
        check=True, env=env, stdout=subprocess.PIPE, timeout=300, **no_window(),
    )
    with (root / "replay" / (task["dir"] + ".jsonl")).open("xb") as f:
        f.write(result.stdout)
    print(task["dir"], flush=True)


def _valid_replay(path: Path, windows: int) -> bool:
    """A completed observer output has exactly ``windows`` parsed window objects."""
    try:
        rows = [json.loads(line) for line in path.read_text(encoding="utf8").splitlines()
                if line.strip()]
    except (OSError, ValueError):
        return False
    return (len(rows) == windows
            and all(isinstance(row, dict) and "end" in row and "count" in row for row in rows))


def _backup_path(path: Path, suffix: str) -> Path:
    """Rename an incomplete derived file aside instead of deleting it."""
    for index in range(1, 10_000):
        candidate = path.with_name(f"{path.name}.{suffix}-{index}")
        if not candidate.exists():
            path.rename(candidate)
            return candidate
    raise FileExistsError(f"无法为 {path} 找到备份名")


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


def _row(root: Path, task: dict) -> dict:
    demand, seed, speed = task["demand_pct"], task["seed"], task["speed_kmh"]
    repeat = task.get("repeat", 1)
    net = root / task.get("net_file", f"d{demand}.xml")
    folder = root / task["dir"]
    expected_client_seed = task.get("client_seed", 42)

    def check_scenario(meta: dict) -> None:
        if task.get("scenario_id") is None:
            return
        if (meta.get("scenario_id") != task["scenario_id"]
                or meta.get("split") != task["split"]
                or meta.get("mainline_pct") != task["mainline_pct"]
                or meta.get("ramp_pct") != task["ramp_pct"]):
            raise ValueError(f"wrong scenario: {folder}")

    if (folder / "task.json").is_file():
        meta = json.loads((folder / "task.json").read_text(encoding="utf8"))
        if meta.get("status") != "done" or not meta.get("validation", {}).get("ok"):
            raise ValueError(f"task not validated: {folder.name}")
        cfg = meta["config"]
        if cfg.get("demand_seed", "default") != task.get("demand_seed", "default"):
            raise ValueError(f"wrong demand_seed: {folder}")
        if cfg.get("client_seed", 42) != expected_client_seed:
            raise ValueError(f"wrong client_seed: {folder}")
        check_scenario(cfg)
        if (cfg.get("demand_pct"), cfg.get("sim_seed"), cfg.get("speed_kmh"),
                cfg.get("repeat", 1)) != (demand, seed, speed, repeat):
            raise ValueError(f"wrong input: {folder}")
        if cfg.get("net_sha256") != rc.hash_file(net):
            raise ValueError(f"wrong net hash: {folder}")
    else:
        meta = json.loads((folder / "case.json").read_text(encoding="utf8"))
        if meta.get("demand_seed", "default") != task.get("demand_seed", "default"):
            raise ValueError(f"wrong demand_seed: {folder}")
        if meta.get("client_seed", 42) != expected_client_seed:
            raise ValueError(f"wrong client_seed: {folder}")
        check_scenario(meta)
        if tuple(meta["case"]) != (demand, seed, speed) or meta["net_sha256"] != rc.hash_file(net):
            raise ValueError(f"wrong input: {folder}")
    ep = rc.validate_run_folder(folder, speed, expected_client_seed)
    log, = folder.rglob("windows.jsonl")
    measures = _join(_jsonl(root / "replay" / (folder.name + ".jsonl")), _jsonl(log)[1:])
    row = dict(demand_pct=demand, speed_kmh=speed, seed=seed, repeat=repeat,
               demand_seed=task.get("demand_seed", "default"), **measures,
               edge4_s=float(ep["downstream_mean_travel_time_s"]),
               stops=int(ep["stop_event_count_sum"]), merge_ms=float(ep["merge_speed_ms"]),
               vsl_ms=float(ep["vsl_speed_ms"]), reward=float(ep["mean_reward"]),
               congestion=float(ep["congestion_penalty_sum"]), wall_s=float(ep["wall_seconds"]))
    if task.get("scenario_id") is not None:
        row["scenario_id"] = task["scenario_id"]
        row["split"] = task["split"]
    return row


def _csv(path: Path, rows: list[dict]) -> None:
    fieldnames: list[str] = []
    for row in rows:
        for key in row:
            if key not in fieldnames:
                fieldnames.append(key)
    with path.open("x", newline="", encoding="utf-8-sig") as file:
        writer = csv.DictWriter(file, fieldnames=fieldnames, restval="")
        writer.writeheader()
        writer.writerows(rows)


def _summarize(rows: list[dict]) -> list[dict]:
    if not rows:
        return []
    metrics = [k for k in rows[0]
               if k not in ("demand_pct", "speed_kmh", "seed", "demand_seed",
                            "scenario_id", "split", "wall_s", "repeat")]
    baseline_rows = [r for r in rows if r["speed_kmh"] == 108]
    by_key = {(r["demand_pct"], r["seed"], r.get("repeat", 1)): r for r in baseline_rows}
    baseline_groups: dict[int, list[dict]] = {}
    for b in baseline_rows:
        baseline_groups.setdefault(b["demand_pct"], []).append(b)

    groups: dict[tuple[int, int], list[dict]] = {}
    for row in rows:
        groups.setdefault((row["demand_pct"], row["speed_kmh"]), []).append(row)

    results = []
    for (demand, speed), cases in sorted(groups.items()):
        bases = baseline_groups.get(demand, [])
        baseline_missing = not bases
        result: dict = dict(demand_pct=demand, speed_kmh=speed, n=len(cases),
                            baseline_missing=baseline_missing)
        if "scenario_id" in cases[0]:
            result["scenario_id"] = cases[0]["scenario_id"]
            result["split"] = cases[0].get("split")
        for k in metrics:
            values = [r[k] for r in cases]
            result[k] = statistics.fmean(values)
            result[k + "_min"] = min(values)
            result[k + "_max"] = max(values)
            diffs = []
            for r in cases:
                base = by_key.get((demand, r["seed"], r.get("repeat", 1)))
                if base is None:
                    candidates = [b for b in bases if b["seed"] == r["seed"]]
                    if len(candidates) == 1:
                        base = candidates[0]
                    elif bases:
                        base = {"__mean__": statistics.fmean(b[k] for b in bases)}
                if base is None:
                    continue
                diffs.append(r[k] - (base[k] if k in base else base["__mean__"]))
            result[k + "_delta"] = statistics.fmean(diffs) if diffs else None
            result[k + "_higher"] = sum(x > 0 for x in diffs)
            result[k + "_lower"] = sum(x < 0 for x in diffs)
        results.append(result)
    return results


def _header(meta: dict, present: int, missing: int, invalid: int) -> str:
    engine = {"rust": "Rust 仿真", "java": "Java 原版"}.get(meta.get("engine"), str(meta.get("engine")))
    parts = [
        "highM 合流路网",
        f"需求种子 {meta.get('demand_seed', 'default')}",
        f"{present} 回合",
        f"{present * 114:,} 个控制窗口",
        engine,
    ]
    if meta.get("scenario"):
        parts.insert(1, f"场景 {meta['scenario']['id']}（{meta['scenario']['split']}）")
    if meta.get("profile", "formal") != "formal":
        parts.append("smoke")
    if missing or invalid:
        parts.append(f"缺项 {missing} / 校验失败 {invalid}")
    return " · ".join(parts)


def main() -> int:
    """Run replay once, or verify tasks and export the dashboard and CSVs."""
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--replay", action="store_true")
    p.add_argument("--resume", action="store_true",
                   help="断点续跑：复用完整回放文件，保留并重写不完整/分析产物")
    args = p.parse_args()
    root = args.root.resolve()
    tasks, meta = _tasks(root)
    if args.replay:
        directory = root / "replay"
        if args.resume:
            directory.mkdir(exist_ok=True)
        else:
            directory.mkdir()
        selected = [
            t for t in tasks
            if (root / t["dir"]).is_dir()
            and t.get("engine", "rust") == "rust"
            and t.get("profile", "formal") == "formal"
        ]
        pending = []
        skipped_replay = 0
        for task in selected:
            target = directory / (task["dir"] + ".jsonl")
            if args.resume and target.exists():
                if _valid_replay(target, _expected_windows(root)):
                    skipped_replay += 1
                    continue
                _backup_path(target, "incomplete")
            pending.append(task)
        if pending:
            with ThreadPoolExecutor(max_workers=min(2, max(1, len(pending)))) as pool:
                list(pool.map(lambda task: _replay(root, task), pending))
        (directory / "observer.sha256").write_text(rc.hash_file(OBSERVER), encoding="ascii")
        print(f"{len(pending)} tasks replayed; {skipped_replay} resumed; "
              f"{len(tasks) - len(selected)} skipped", flush=True)
        return 0

    rows: list[dict] = []
    missing: list[str] = []
    invalid: list[dict] = []
    for task in tasks:
        folder = root / task["dir"]
        if not folder.is_dir():
            missing.append(task["dir"])
            continue
        try:
            rows.append(_row(root, task))
        except Exception as exc:
            invalid.append({"dir": task["dir"], "error": str(exc)})
    complete = not missing and not invalid and len(rows) == meta["expected"]
    analysis = {
        "schema_version": 1,
        "experiment_id": meta["experiment_id"],
        "demand_seed": meta["demand_seed"],
        "engine": meta.get("engine", "rust"),
        "profile": meta.get("profile", "formal"),
        "expected": meta["expected"],
        "present": len(rows),
        "missing": missing,
        "invalid": invalid,
        "complete": complete,
        "windows_matched": len(rows) * 114,
    }
    if "scenario" in meta:
        analysis["scenario"] = meta["scenario"]
    outputs = ["cases.csv", "summary.csv", "dashboard.html", "analysis.json"]
    if args.resume:
        if (root / "analysis.json").is_file():
            try:
                previous = json.loads((root / "analysis.json").read_text(encoding="utf8"))
            except (OSError, ValueError):
                previous = {}
            if previous.get("complete") is True and all((root / name).is_file() for name in outputs):
                print("analysis already complete; resume skipped", flush=True)
                return 0
        existing = [name for name in outputs if (root / name).exists()]
        if existing:
            for index in range(1, 10_000):
                backup = root / f"previous-analysis-{index}"
                if not backup.exists():
                    backup.mkdir()
                    for name in existing:
                        (root / name).rename(backup / name)
                    break
            else:
                raise FileExistsError("no free previous-analysis backup directory")
    elif any((root / name).exists() for name in outputs):
        raise FileExistsError("analysis output already exists")
    with (root / "analysis.json").open("x", encoding="utf8") as f:
        json.dump(analysis, f, ensure_ascii=False, indent=2)
    if not rows:
        print("no valid rows", flush=True)
        return 1
    summary = _summarize(rows)
    for item in summary:
        item["demand_seed"] = meta["demand_seed"]
    template = Path(__file__).with_name("dashboard.html").read_text(encoding="utf8")
    if template.count("__CASES__") != 1 or template.count("__HEADER__") != 1:
        raise ValueError("dashboard data slots")
    dashboard = template.replace(
        "__CASES__", json.dumps(rows, allow_nan=False)
    ).replace("__HEADER__", _header(meta, len(rows), len(missing), len(invalid)))
    _csv(root / "cases.csv", rows)
    _csv(root / "summary.csv", summary)
    with (root / "dashboard.html").open("x", encoding="utf8") as f:
        f.write(dashboard)
    print(f"{len(rows)}/{meta['expected']} cases, {len(rows)*114} windows matched; "
          f"missing={len(missing)} invalid={len(invalid)}", flush=True)
    return 0 if complete else 1


if __name__ == "__main__":
    raise SystemExit(main())
