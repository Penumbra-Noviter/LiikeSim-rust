"""formal 全矩阵执行器：任务规划、manifest 持久化、并发执行与断点续跑。"""
from __future__ import annotations

import queue
import sys
import threading
from collections.abc import Mapping, Sequence
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

from .analysis import analyze_matrix
from .demand import DemandError, DemandVariant
from .execution import (
    DEFAULT_PORT,
    MAX_JOBS,
    Runner,
    check_out,
    effective_status,
    entry_for_record,
    finalize_attempt,
    fingerprints,
    invalidated_analysis,
    make_inputs,
    make_task,
    now_utc,
    observer_run_id,
    read_attempt_record,
    record_matches,
    valid_hash,
    variant_for_demand,
    variant_meta,
    write_json,
)
from .observer import RunRecord, run_observation
from .preregistration import (
    DEFAULT_PROFILE,
    check_prereg_unchanged,
    resolve_prereg_snapshot,
)
from .profile import Arm, ExperimentProfile, ProfileError, canonical_sha256
from .report import write_report

__all__ = ["build_formal_tasks", "run_formal"]


def build_formal_tasks(profile: ExperimentProfile) -> list[dict[str, Any]]:
    """生成 formal 全矩阵任务：demands×arms×Rust 种子 + demands×arms×Java 重复标签 + 1 个 G7 复跑。"""
    tasks: list[dict[str, Any]] = []
    for demand in profile.demands:
        did = str(demand["id"])
        for arm in profile.arms:
            for seed in profile.runs.rust_seeds:
                tasks.append(
                    make_task(
                        f"rust__{did}__{arm.id}__seed-{seed}",
                        observer_run_id(profile, "rust", did, arm.id, seed=str(seed)),
                        "rust",
                        did,
                        arm.id,
                        seed=str(seed),
                    )
                )
            for repeat in profile.runs.java_repeats:
                tasks.append(
                    make_task(
                        f"java__{did}__{arm.id}__{repeat}",
                        observer_run_id(profile, "java", did, arm.id, repeat=str(repeat)),
                        "java",
                        did,
                        arm.id,
                        repeat=str(repeat),
                    )
                )
    repro = profile.runs.reproducibility if isinstance(profile.runs.reproducibility, Mapping) else {}
    cell, seed = repro.get("cell"), str(repro.get("seed", "default"))
    if isinstance(cell, (list, tuple)) and len(cell) == 2:
        did, aid = str(cell[0]), str(cell[1])
    else:
        primary = next((d for d in profile.demands if d.get("primary") is True), profile.demands[0])
        ref_arm = next((a for a in profile.arms if a.reference), profile.arms[0])
        did, aid = str(primary["id"]), ref_arm.id
    tasks.append(
        make_task(
            f"rust__{did}__{aid}__seed-{seed}__repro",
            observer_run_id(profile, "rust", did, aid, seed=seed, rerun=True),
            "rust",
            did,
            aid,
            seed=seed,
            rerun=True,
        )
    )
    return tasks


def _formal_task_entry(task: Mapping[str, Any]) -> dict[str, Any]:
    """formal 任务的公开字段副本（保留 attempts）。"""
    return {
        **{k: task.get(k) for k in ("task_id", "run_id", "engine", "demand_id", "arm_id", "seed", "repeat")},
        "rerun": bool(task.get("rerun")),
        "status": task.get("status", "pending"),
        "attempts": list(task.get("attempts", [])),
    }


def _restore_formal_tasks(
    fresh: list[dict[str, Any]], existing: Mapping[str, Any] | None
) -> list[dict[str, Any]] | None:
    """把既有 manifest 的 attempts 合并进新任务表；任务集合不一致返回 None。"""
    if existing is None:
        return fresh
    persisted = existing.get("tasks")
    if not isinstance(persisted, list):
        return None
    by_id = {str(t.get("task_id")): t for t in persisted if isinstance(t, Mapping)}
    if not set(by_id).issubset({t["task_id"] for t in fresh}):
        return None
    for task in fresh:
        old = by_id.get(task["task_id"])
        if old is not None:
            attempts = old.get("attempts")
            task["attempts"] = [dict(a) for a in attempts if isinstance(a, Mapping)] if isinstance(attempts, list) else []
            if isinstance(old.get("status"), str):
                task["status"] = old["status"]
    return fresh


def _validate_resume_formal(
    out: Path,
    tasks: list[dict[str, Any]],
    variants: Mapping[str, DemandVariant],
    inputs: Mapping[str, Any],
    existing: Mapping[str, Any] | None,
) -> set[str]:
    """校验既有 attempts 并返回可跳过的 task_id 集合（最近 attempt valid 且哈希一致）。"""
    skip: set[str] = set()
    if existing is None:
        return skip
    java_variants = existing.get("java_port_variants") if isinstance(existing.get("java_port_variants"), Mapping) else {}
    for task in tasks:
        attempts = task.get("attempts") or []
        if not attempts:
            task["status"] = "pending"
            continue
        record = read_attempt_record(out, attempts[-1])
        if record is None:
            task["status"] = "failed"
        elif record_matches(
            record,
            engine=task["engine"],
            variant=variant_meta(variants[task["demand_id"]]),
            inputs=inputs,
            java_port_variants=java_variants,
        ):
            task["status"] = "valid"
            attempts[-1]["status"] = "valid"
            skip.add(task["task_id"])
        else:
            task["status"] = "failed"
    # 预注册失败重跑规则：任一 run 失败的 cell 必须整单元重跑（Rust 3 种子 + Java 9 重复），
    # 不得只补失败那一次；旧 attempt 保留，新 attempt 成为最新有效样本。
    failed_cells = {(t["demand_id"], t["arm_id"]) for t in tasks if t.get("status") != "valid"}
    if failed_cells:
        skip = {
            t["task_id"]
            for t in tasks
            if t.get("status") == "valid" and (t["demand_id"], t["arm_id"]) not in failed_cells
        }
    return skip


def _run_formal_task(
    task: dict[str, Any],
    *,
    out: Path,
    profile: ExperimentProfile,
    runner_fn: Runner,
    variants: Mapping[str, DemandVariant],
    arms: Mapping[str, Arm],
    inputs: Mapping[str, Any],
    manifest: dict[str, Any],
    lock: threading.Lock,
    manifest_path: Path,
    exe: Path,
    jar: Path,
    java: Path,
    repo_root: Path,
    port: int,
) -> None:
    """执行单个 formal 任务：新 attempt 目录、捕获异常、落盘并更新 manifest。"""
    arm, variant = arms[task["arm_id"]], variants[task["demand_id"]]
    with lock:
        attempt_no = len(task["attempts"]) + 1
        attempt_dir = out / "runs" / task["task_id"] / f"attempt-{attempt_no}"
        while attempt_dir.exists():
            attempt_no += 1
            attempt_dir = out / "runs" / task["task_id"] / f"attempt-{attempt_no}"
        attempt_dir.mkdir(parents=True, exist_ok=False)
        attempt = {
            "attempt": attempt_no,
            "dir": attempt_dir.relative_to(out).as_posix(),
            "status": "running",
            "port": int(port),
            "run_id": task["run_id"],
        }
        task["attempts"].append(attempt)
        task["status"] = "running"
        write_json(manifest_path, manifest)
    produced: object = None
    error: str | None = None
    try:
        produced = runner_fn(
            profile=profile,
            engine=task["engine"],
            arm=arm,
            demand_variant=variant,
            out_dir=attempt_dir,
            seed=task.get("seed"),
            repeat=task.get("repeat"),
            port=int(port),
            exe=Path(exe),
            jar=Path(jar),
            java=Path(java),
            repo_root=Path(repo_root),
            variant_dir=out / "_jars",
        )
    except Exception as exc:  # noqa: BLE001 - 任何任务异常保留现场并继续其余任务
        error = f"{type(exc).__name__}: {exc}"
    record = finalize_attempt(
        attempt_dir,
        profile,
        run_id=task["run_id"],
        engine=task["engine"],
        demand_id=task["demand_id"],
        arm=arm,
        variant=variant,
        seed=task.get("seed"),
        repeat=task.get("repeat"),
        port=int(port),
        produced=produced,
        error=error,
    )
    status = effective_status(record)
    with lock:
        attempt.update(
            {
                "status": status,
                "run_id": record.run_id,
                "engine_sha256": record.engine_sha256,
                "net_wrapper_sha256": record.net_wrapper_sha256,
                "net_decoded_sha256": record.net_decoded_sha256,
                "errors": list(record.errors),
                "finished_at": now_utc(),
            }
        )
        task["status"] = status
        if task["engine"] == "java" and status == "valid" and valid_hash(record.engine_sha256):
            port_map = manifest.setdefault("java_port_variants", {})
            port_map[str(port)] = {
                "sha256": record.engine_sha256,
                "source_sha256": (inputs.get("jar") or {}).get("sha256"),
            }
        write_json(manifest_path, manifest)


def _formal_entries(
    out: Path, tasks: Sequence[Mapping[str, Any]], inputs: Mapping[str, Any]
) -> tuple[list[dict[str, Any]], list[RunRecord]]:
    """为每任务选取最新有效 attempt（否则最新 attempt）构造分析条目与重跑记录。"""
    entries: list[dict[str, Any]] = []
    records: list[RunRecord] = []
    rust_expected, java_expected = (inputs.get("exe") or {}).get("sha256"), (inputs.get("jar") or {}).get("sha256")
    for task in tasks:
        loaded = [(attempt, read_attempt_record(out, attempt)) for attempt in task.get("attempts", [])]
        valid = [(attempt, rec) for attempt, rec in loaded if rec is not None and effective_status(rec) == "valid"]
        chosen_attempt, chosen_record = valid[-1] if valid else (loaded[-1] if loaded else (None, None))
        if chosen_record is None:
            errors = list(chosen_attempt.get("errors") or []) if isinstance(chosen_attempt, Mapping) else []
            entry = entry_for_record(
                task,
                RunRecord(
                    run_id=task["run_id"],
                    engine=task["engine"],
                    demand_id=task["demand_id"],
                    arm_id=task["arm_id"],
                    status="failed",
                    errors=errors or ["缺少运行记录"],
                ),
                record_dir=None,
                status="failed",
            )
        else:
            entry = entry_for_record(
                task,
                chosen_record,
                record_dir=out / str(chosen_attempt.get("dir")),
                status=effective_status(chosen_record),
            )
            expected = rust_expected if task["engine"] == "rust" else java_expected
            if valid_hash(expected):
                entry["engine_sha256"] = expected
            records.append(chosen_record)
        entries.append(entry)
        for attempt, rec in loaded:
            if attempt is not chosen_attempt and rec is not None:
                entries.append(entry_for_record(task, rec, record_dir=out / str(attempt.get("dir")), superseded=True))
    return entries, records


def run_formal(
    *,
    out_dir: Path | str,
    profile: ExperimentProfile,
    preregistration: Mapping[str, Any],
    repo_root: Path,
    exe: Path,
    jar: Path,
    java: Path,
    port: int = DEFAULT_PORT,
    jobs: int = 1,
    confirm_formal: bool = False,
    resume: bool = False,
    runner: Runner | None = None,
    profile_name: str = DEFAULT_PROFILE,
    preregistration_path: Path | None = None,
) -> int:
    """formal 全矩阵入口：显式确认、输入指纹先落盘、拒绝覆盖、断点续跑、失败保留。

    返回 0（全部任务有效并完成分析）、1（存在失败/不完整）、2（用法/确认/覆盖拒绝）。
    """
    if not confirm_formal:
        print("[formal] 正式矩阵需显式 --confirm-formal（当前不应自动运行；须用户明确授权）", file=sys.stderr)
        return 2
    if not isinstance(jobs, int) or isinstance(jobs, bool) or not (1 <= jobs <= MAX_JOBS):
        print(f"[formal] --jobs 必须在 1..{MAX_JOBS} 之间: {jobs!r}", file=sys.stderr)
        return 2
    out = Path(out_dir)
    try:
        prereg_snapshot, prereg_source, prereg_disk_path = resolve_prereg_snapshot(
            preregistration, preregistration_path, repo_root
        )
    except ProfileError as exc:
        print(f"[formal] 预注册快照失败: {exc}", file=sys.stderr)
        return 2
    prereg_data = prereg_snapshot["data"]
    variants: dict[str, DemandVariant] = {}
    try:
        for demand_spec in profile.demands:
            variants[str(demand_spec["id"])] = variant_for_demand(profile, demand_spec, repo_root)
    except DemandError as exc:
        print(f"[formal] 需求变体派生失败: {exc}", file=sys.stderr)
        return 2
    inputs = make_inputs(
        profile,
        prereg_snapshot,
        prereg_disk_path,
        {did: variant_meta(v) for did, v in variants.items()},
        profile_name=profile_name,
        exe=Path(exe),
        jar=Path(jar),
        java=Path(java),
        repo_root=repo_root,
        preregistration_source=prereg_source,
    )
    manifest_path = out / "manifest.json"
    existing, rejection = check_out(out, manifest_path, resume=resume, expected_mode="formal", inputs=inputs)
    if rejection is not None:
        print("[formal] 输出目录已有产物 / 无同模式 manifest / 输入指纹不一致，拒绝覆盖", file=sys.stderr)
        return rejection
    tasks = _restore_formal_tasks(build_formal_tasks(profile), existing)
    if tasks is None:
        print("[formal] 既有 manifest 任务清单与当前 profile 不一致，拒绝续跑", file=sys.stderr)
        return 2
    out.mkdir(parents=True, exist_ok=True)
    arms = {a.id: a for a in profile.arms}
    skip = _validate_resume_formal(out, tasks, variants, inputs, existing)
    manifest: dict[str, Any] = {
        "schema_version": 1,
        "mode": "formal",
        "formal_matrix": True,
        "formal_status": "planned",
        "notice": "formal 全矩阵需 --confirm-formal；不进入 gate --full",
        "created_at": existing.get("created_at", now_utc()) if existing else now_utc(),
        "updated_at": now_utc(),
        "profile_name": profile_name,
        "inputs": inputs,
        "inputs_sha256": canonical_sha256(inputs),
        "profile_sha256": inputs["profile_sha256"],
        "preregistration_source": prereg_source,
        "preregistration_sha256": inputs["preregistration_sha256"],
        "preregistration_canonical_sha256": inputs["preregistration_canonical_sha256"],
        "preregistration_file_sha256": inputs["preregistration_file_sha256"],
        "network": inputs["network"],
        "exe": inputs["exe"],
        "jar": inputs["jar"],
        "java": inputs["java"],
        "variants": inputs["variants"],
        "tasks": tasks,
        "failed_tasks": [],
        "report": None,
        "exit_code": None,
    }
    if existing and isinstance(existing.get("java_port_variants"), Mapping):
        manifest["java_port_variants"] = dict(existing["java_port_variants"])
    write_json(manifest_path, manifest)
    pending = [t for t in tasks if t["task_id"] not in skip]
    execute = runner if runner is not None else run_observation
    lock = threading.Lock()
    if pending:
        slots: queue.Queue[int] = queue.Queue()
        for idx in range(jobs):
            slots.put(idx)

        def _worker(task: dict[str, Any]) -> None:
            """从槽位取独立端口运行任务，结束后归还。"""
            slot = slots.get()
            try:
                _run_formal_task(
                    task,
                    out=out,
                    profile=profile,
                    runner_fn=execute,
                    variants=variants,
                    arms=arms,
                    inputs=inputs,
                    manifest=manifest,
                    lock=lock,
                    manifest_path=manifest_path,
                    exe=Path(exe),
                    jar=Path(jar),
                    java=Path(java),
                    repo_root=Path(repo_root),
                    port=int(port) + slot,
                )
            finally:
                slots.put(slot)

        with ThreadPoolExecutor(max_workers=min(jobs, len(pending))) as pool:
            list(pool.map(_worker, pending))
    unchanged, unchanged_reason, prereg_after = check_prereg_unchanged(prereg_disk_path, prereg_snapshot)
    manifest["tasks"] = [_formal_task_entry(t) for t in tasks]
    manifest["formal_status"] = "running"
    write_json(manifest_path, manifest)
    entries, records = _formal_entries(out, tasks, inputs)
    fp = fingerprints(inputs, "formal")
    analysis = analyze_matrix(entries, profile, preregistration=prereg_data, fingerprints=fp)
    if not unchanged:
        analysis = invalidated_analysis(analysis, unchanged_reason)
    paths = write_report(
        out, analysis, profile, preregistration=prereg_data, run_records=records, fingerprint={**fp, "mode": "formal"}
    )
    all_valid = all(t.get("status") == "valid" for t in tasks) and unchanged
    failed_tasks = [
        {
            "task_id": t["task_id"],
            "status": t.get("status"),
            "errors": list(t["attempts"][-1].get("errors") if t.get("attempts") else ["未运行"]),
        }
        for t in tasks
        if t.get("status") != "valid"
    ]
    exit_code = 0 if all_valid else 1
    manifest.update(
        {
            "formal_status": "completed" if all_valid else "incomplete",
            "failed_tasks": failed_tasks,
            "preregistration_unchanged": unchanged,
            "preregistration_unchanged_reason": unchanged_reason,
            "preregistration_after": prereg_after,
            "report": paths,
            "verdict": analysis.get("verdict", {}).get("verdict"),
            "exit_code": exit_code,
            "updated_at": now_utc(),
        }
    )
    write_json(manifest_path, manifest)
    print(
        f"[formal] status={manifest['formal_status']} tasks={len(tasks)} skipped={len(skip)} "
        f"failed={len(failed_tasks)} verdict={manifest['verdict']} report={paths['md']}"
    )
    return exit_code
