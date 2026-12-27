"""smoke 快速单单元运行入口：预注册快照、单 Rust 单元运行、分析与报告落盘。"""
from __future__ import annotations

import sys
from collections.abc import Mapping
from pathlib import Path
from typing import Any

from .analysis import analyze_matrix
from .demand import DemandError
from .execution import (
    DEFAULT_PORT,
    SMOKE_ARM,
    SMOKE_DEMAND,
    SMOKE_SEED,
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
    variant_for_demand,
    variant_meta,
    write_json,
)
from .observer import RunRecord, run_observation
from .preregistration import DEFAULT_PROFILE, check_prereg_unchanged, resolve_prereg_snapshot
from .profile import ExperimentProfile, ProfileError, canonical_sha256
from .report import write_report

__all__ = ["run_smoke"]


def _smoke_notice() -> str:
    """smoke 报告诚实性提示正文。"""
    return (
        "# 重要提示：smoke 快速验证（非正式矩阵）\n\n- `mode`: `smoke`；`formal_matrix`: `false`。\n"
        "- 本目录是快速运行态验证（单个 Rust 单元），**不是**预注册 formal 全矩阵判定。\n"
        "- 单 run 不满足完整矩阵的 G2/G7，`report.md` 中的 `verdict` 预期为 `invalid`；不能据此声称数值等价或 7 项轨迹验收。\n"
        "- 正式矩阵（108 单元 + G7 复跑）须使用 `formal --confirm-formal` 并由用户明确授权。\n"
    )


def run_smoke(
    *,
    out_dir: Path | str,
    profile: ExperimentProfile,
    preregistration: Mapping[str, Any],
    repo_root: Path,
    exe: Path,
    port: int = DEFAULT_PORT,
    demand_id: str = SMOKE_DEMAND,
    arm_id: str = SMOKE_ARM,
    seed: str = SMOKE_SEED,
    resume: bool = False,
    runner: Runner | None = None,
    profile_name: str = DEFAULT_PROFILE,
    preregistration_path: Path | None = None,
) -> int:
    """smoke 一条命令：加载预注册 profile（默认 v4）→ 单 Rust 单元运行 → 分析/报告/manifest。

    返回 0（运行 valid 且报告落盘）、1（运行失败，记录/报告保留）、2（用法或拒绝覆盖/输入不一致）。
    """
    out = Path(out_dir)
    demand_spec = next((d for d in profile.demands if str(d.get("id")) == demand_id), None)
    arm = next((a for a in profile.arms if a.id == arm_id), None)
    if demand_spec is None or arm is None:
        print(f"[smoke] 未知需求或臂: demand={demand_id!r} arm={arm_id!r}", file=sys.stderr)
        return 2
    try:
        prereg_snapshot, prereg_source, prereg_disk_path = resolve_prereg_snapshot(
            preregistration, preregistration_path, repo_root
        )
        variant = variant_for_demand(profile, demand_spec, repo_root)
    except (ProfileError, DemandError) as exc:
        print(f"[smoke] 预注册快照或需求变体派生失败: {exc}", file=sys.stderr)
        return 2
    prereg_data = prereg_snapshot["data"]
    variant_rec = variant_meta(variant)
    inputs = make_inputs(
        profile,
        prereg_snapshot,
        prereg_disk_path,
        {demand_id: variant_rec},
        profile_name=profile_name,
        exe=Path(exe),
        jar=None,
        java=None,
        repo_root=repo_root,
        preregistration_source=prereg_source,
        extra={"demand_id": demand_id, "arm_id": arm_id, "seed": seed},
    )
    manifest_path = out / "manifest.json"
    existing, rejection = check_out(out, manifest_path, resume=resume, expected_mode="smoke", inputs=inputs)
    if rejection is not None:
        print("[smoke] 输出目录已存在非空产物 / 无同模式 manifest / 输入指纹不一致，拒绝覆盖", file=sys.stderr)
        return rejection
    run_id = observer_run_id(profile, "rust", demand_id, arm_id, seed=seed)
    task = make_task(f"smoke__{demand_id}__{arm_id}__seed-{seed}", run_id, "rust", demand_id, arm_id, seed=seed)
    previous_task = next((t for t in (existing or {}).get("tasks", []) if t.get("task_id") == task["task_id"]), None)
    if isinstance(previous_task, Mapping) and isinstance(previous_task.get("attempts"), list):
        task["attempts"] = [dict(a) for a in previous_task["attempts"] if isinstance(a, Mapping)]
    record: RunRecord | None = None
    skipped = False
    if resume and task["attempts"]:
        latest = task["attempts"][-1]
        loaded = read_attempt_record(out, latest)
        if loaded is not None and record_matches(loaded, engine="rust", variant=variant_rec, inputs=inputs):
            record, skipped = loaded, True
            task["status"] = "valid"
            latest["status"] = "valid"
    if record is None:
        attempt_no = len(task["attempts"]) + 1
        attempt_dir = out / "runs" / run_id if attempt_no == 1 else out / "runs" / f"{run_id}-attempt-{attempt_no}"
        while attempt_dir.exists():
            attempt_no += 1
            attempt_dir = out / "runs" / f"{run_id}-attempt-{attempt_no}"
        attempt_dir.mkdir(parents=True, exist_ok=False)
        execute = runner if runner is not None else run_observation
        produced: object = None
        error: str | None = None
        try:
            produced = execute(
                profile=profile,
                engine="rust",
                arm=arm,
                demand_variant=variant,
                out_dir=attempt_dir,
                seed=seed,
                repeat=None,
                port=int(port),
                exe=Path(exe),
                jar=None,
                java=None,
                repo_root=Path(repo_root),
            )
        except Exception as exc:  # noqa: BLE001 - runner 任意异常必须保留失败现场
            error = f"{type(exc).__name__}: {exc}"
        record = finalize_attempt(
            attempt_dir,
            profile,
            run_id=run_id,
            engine="rust",
            demand_id=demand_id,
            arm=arm,
            variant=variant,
            seed=seed,
            repeat=None,
            port=int(port),
            produced=produced,
            error=error,
        )
        status = effective_status(record)
        task["attempts"].append(
            {
                "attempt": attempt_no,
                "dir": attempt_dir.relative_to(out).as_posix(),
                "status": status,
                "port": int(port),
                "run_id": record.run_id,
                "engine_sha256": record.engine_sha256,
                "net_wrapper_sha256": record.net_wrapper_sha256,
                "net_decoded_sha256": record.net_decoded_sha256,
                "errors": list(record.errors),
            }
        )
        task["status"] = status
    status = task["status"]
    unchanged, unchanged_reason, prereg_after = check_prereg_unchanged(prereg_disk_path, prereg_snapshot)
    (out / "SMOKE_NOTICE.md").write_text(_smoke_notice(), encoding="utf-8")
    entry = entry_for_record(task, record, record_dir=out / task["attempts"][-1]["dir"])
    fp = fingerprints(inputs, "smoke")
    analysis = analyze_matrix([entry], profile, preregistration=prereg_data, fingerprints=fp)
    if not unchanged:
        analysis = invalidated_analysis(analysis, unchanged_reason)
    paths = write_report(
        out, analysis, profile, preregistration=prereg_data, run_records=[record], fingerprint={**fp, "mode": "smoke"}
    )
    exit_code = 0 if status == "valid" and unchanged else 1
    manifest = {
        "schema_version": 1,
        "mode": "smoke",
        "formal_matrix": False,
        "notice": "smoke 是快速运行态验证，不是正式矩阵判定；verdict 预期 invalid",
        "status": "valid" if exit_code == 0 else "failed",
        "updated_at": now_utc(),
        "profile_name": profile_name,
        "inputs": inputs,
        "inputs_sha256": canonical_sha256(inputs),
        "profile_sha256": inputs["profile_sha256"],
        "preregistration_sha256": inputs["preregistration_sha256"],
        "preregistration_source": prereg_source,
        "preregistration_canonical_sha256": inputs["preregistration_canonical_sha256"],
        "preregistration_file_sha256": inputs["preregistration_file_sha256"],
        "preregistration_unchanged": unchanged,
        "preregistration_unchanged_reason": unchanged_reason,
        "preregistration_after": prereg_after,
        "network": inputs["network"],
        "exe": inputs["exe"],
        "variants": inputs["variants"],
        "tasks": [task],
        "report": paths,
        "verdict": analysis.get("verdict", {}).get("verdict"),
        "resumed": bool(resume),
        "skipped_valid_run": skipped,
        "exit_code": exit_code,
    }
    write_json(manifest_path, manifest)
    print(
        f"[smoke] {'skipped valid run' if skipped else 'run finished'}: "
        f"status={manifest['status']} verdict={manifest['verdict']} report={paths['md']}"
    )
    return exit_code
