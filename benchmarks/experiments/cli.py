"""V0.4.0 跨路网实验唯一命令入口：smoke 快速验证与 formal 全矩阵规划/续跑（仅标准库）。"""
from __future__ import annotations
import argparse, hashlib, json, queue, sys, threading, time
from collections.abc import Callable, Mapping, Sequence
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any
from .analysis import analyze_matrix
from .demand import DemandError, DemandVariant, derive_demand, derive_variant_from_volumes
from .observer import RunRecord, load_run_record, run_observation, write_run_record
from .profile import Arm, ExperimentProfile, ProfileError, profile_from_preregistration
from .report import write_report
__all__ = ["DEFAULT_PROFILE", "PREREGISTRATION_REL", "build_formal_tasks", "main", "run_formal", "run_smoke"]
DEFAULT_PROFILE = "ramp_merging-v4"
PREREGISTRATION_REL = "benchmarks/model_validation/ramp_cross_engine/preregistration_v4.json"
PREREGISTRATION_V3_REL = "benchmarks/model_validation/ramp_cross_engine/preregistration_v3.json"
PREREGISTRATION_V2_REL = "benchmarks/model_validation/ramp_cross_engine/preregistration_v2.json"
DEFAULT_EXE = "target/release/liikesim-rs.exe"
DEFAULT_JAR = "D:\\Desktop\\ai-course\\simapp-socket.jar"
DEFAULT_JAVA = "D:\\Desktop\\ai-course\\jre\\bin\\java.exe"
DEFAULT_PORT, MAX_JOBS = 7200, 5
SMOKE_DEMAND, SMOKE_ARM, SMOKE_SEED = "d_low", "fixed-108", "default"
Runner = Callable[..., RunRecord]

def _repo_root() -> Path:
    """默认仓库根：本文件上两级目录。"""
    return Path(__file__).resolve().parents[2]
def _canonical_sha256(value: Any) -> str:
    """canonical JSON（sort_keys、无空白）的 SHA-256。"""
    return hashlib.sha256(json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")).hexdigest()
def _file_sha256(path: Path | None) -> str | None:
    """文件存在时流式返回 SHA-256，否则 None（离线 patch runner 允许缺 exe/jar）。"""
    if path is None or not Path(path).is_file():
        return None
    digest = hashlib.sha256()
    with Path(path).open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()
def _valid_hash(value: Any) -> bool:
    """判断是否为 64 位小写十六进制 SHA-256。"""
    return isinstance(value, str) and len(value) == 64 and all(c in "0123456789abcdef" for c in value)
def _now() -> str:
    """UTC ISO 秒级时间戳。"""
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
def _profile_payload(profile: ExperimentProfile) -> dict[str, Any]:
    """用于 profile 指纹的规范化字段（与 report._profile_payload 同口径）。"""
    t = profile.timing
    return {"network": {"network_id": profile.network.network_id, "sha256_wrapper": profile.network.sha256_wrapper, "sha256_decoded": profile.network.sha256_decoded, "bytes": profile.network.bytes},
            "timing": {"tick_s": t.tick_s, "activation_tick": t.activation_tick, "control_start_s": t.control_start_s, "total_ticks": t.total_ticks, "observation_start_tick": t.observation_start_tick, "observation_end_tick": t.observation_end_tick, "windows_ticks": [[int(a), int(b)] for a, b in t.windows_ticks]},
            "arms": [{"id": a.id, "limit_kmh": a.limit_kmh, "reference": a.reference} for a in profile.arms],
            "demands": [dict(d) for d in profile.demands],
            "runs": {"rust_seeds": list(profile.runs.rust_seeds), "java_repeats": list(profile.runs.java_repeats), "cells": profile.runs.cells, "reproducibility": profile.runs.reproducibility},
            "sample_dt": profile.sample_dt, "stop_threshold_ms": profile.stop_threshold_ms}
def _timing_dict(profile: ExperimentProfile) -> dict[str, Any]:
    """把 profile.timing 转成记录用 timing 字典。"""
    t = profile.timing
    return {"tick_s": t.tick_s, "activation_tick": t.activation_tick, "control_start_s": t.control_start_s, "total_ticks": t.total_ticks, "observation_start_tick": t.observation_start_tick, "observation_end_tick": t.observation_end_tick, "windows_ticks": [[int(a), int(b)] for a, b in t.windows_ticks]}
def _write_json(path: Path, data: Mapping[str, Any]) -> None:
    """临时文件 + 原子替换写 JSON（失败不破坏既有 manifest）。"""
    tmp = path.with_name(path.name + ".tmp"); tmp.write_text(json.dumps(data, ensure_ascii=False, indent=2, sort_keys=True, allow_nan=False) + "\n", encoding="utf-8"); tmp.replace(path)
def _load_preregistration(profile_arg: str, repo_root: Path) -> tuple[ExperimentProfile, dict[str, Any], Path]:
    """按 --profile 加载预注册（默认 v4；v3/v2 别名指向冻结文件）并返回 (profile, 原始数据, 预注册路径)。"""
    if profile_arg in (DEFAULT_PROFILE, "ramp_merging", "v4"):
        path = repo_root / PREREGISTRATION_REL
    elif profile_arg == "v3":
        path = repo_root / PREREGISTRATION_V3_REL
    elif profile_arg == "v2":
        path = repo_root / PREREGISTRATION_V2_REL
    else:
        candidate = Path(profile_arg); path = candidate if candidate.is_absolute() else repo_root / candidate
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise ProfileError(f"无法读取预注册 JSON {path}: {exc}") from exc
    if not isinstance(data, Mapping): raise ProfileError("预注册 JSON 必须为对象")
    return profile_from_preregistration(dict(data), repo_root=repo_root), dict(data), path
def _prereg_snapshot(path: Path) -> dict[str, Any]:
    """运行前从磁盘读取预注册文件：规范化 CRLF 的原始字节哈希 + canonical JSON 哈希。"""
    try:
        raw = Path(path).read_bytes()
        data = json.loads(raw.decode("utf-8"))
    except (OSError, ValueError) as exc:
        raise ProfileError(f"无法读取预注册快照 {path}: {exc}") from exc
    if not isinstance(data, Mapping): raise ProfileError("预注册 JSON 必须为对象")
    snapshot = dict(data)
    return {"data": snapshot, "file_sha256": hashlib.sha256(raw.replace(b"\r\n", b"\n")).hexdigest(),
            "canonical_sha256": _canonical_sha256(snapshot)}
def _resolve_prereg_snapshot(preregistration: Any, prereg_path: Path | None, repo_root: Path) -> tuple[dict[str, Any], str, Path | None]:
    """解析运行前预注册快照：显式 path 用磁盘；仅 Mapping 用内存 dict；否则默认 v4 文件。"""
    if prereg_path is not None:
        path = Path(prereg_path)
        return _prereg_snapshot(path), "disk", path
    if isinstance(preregistration, Mapping):
        data = dict(preregistration)
        return {"data": data, "file_sha256": None, "canonical_sha256": _canonical_sha256(data)}, "mapping", None
    path = repo_root / PREREGISTRATION_REL
    return _prereg_snapshot(path), "disk", path
def _check_prereg_unchanged(path: Path | None, before: Mapping[str, Any]) -> tuple[bool, str | None, dict[str, Any]]:
    """运行后重读预注册并比较哈希；变化或读取失败返回 (False, 原因, 重读元数据)；mapping 来源视为未变。"""
    if path is None:
        return True, None, {}
    try:
        after = _prereg_snapshot(path)
    except ProfileError as exc:
        return False, str(exc), {}
    reasons = []
    if after["file_sha256"] != before["file_sha256"]: reasons.append("file_sha256 变化")
    if after["canonical_sha256"] != before["canonical_sha256"]: reasons.append("canonical_sha256 变化")
    after_meta = {"file_sha256": after["file_sha256"], "canonical_sha256": after["canonical_sha256"]}
    return (False, "; ".join(reasons), after_meta) if reasons else (True, None, after_meta)
def _invalidated_analysis(analysis: Mapping[str, Any], reason: str | None) -> dict[str, Any]:
    """运行期预注册变化时覆盖 analysis.verdict 为 invalid，保留原 boundaries 并追加说明。"""
    updated = dict(analysis)
    verdict = analysis.get("verdict") if isinstance(analysis.get("verdict"), Mapping) else {}
    boundaries = list(verdict.get("boundaries") or [])
    boundaries.append("运行期预注册文件发生变化（G8 不变性失败），本次结果无效" + (f": {reason}" if reason else ""))
    updated["verdict"] = {**dict(verdict), "verdict": "invalid", "boundaries": boundaries}
    return updated
def _variant_for_demand(profile: ExperimentProfile, demand_spec: Mapping[str, Any], repo_root: Path) -> DemandVariant:
    """按 demand 规格派生需求变体；优先 derive_variant_from_volumes，缺 volumes 时回退 derive_demand。"""
    did = str(demand_spec["id"]); volumes = demand_spec.get("volumes")
    if isinstance(volumes, Mapping) and volumes:
        return derive_variant_from_volumes(profile, demand_id=did, pct=int(demand_spec.get("pct", 100)), volumes=dict(volumes), repo_root=repo_root)
    return derive_demand(profile, did, repo_root=repo_root)
def _variant_meta(variant: DemandVariant) -> dict[str, Any]:
    """变体哈希与卷值（可 JSON 序列化）。"""
    return {"pct": variant.pct, "volumes": {str(k): int(v) for k, v in sorted(variant.volumes.items())}, "sha256_wrapper": variant.sha256_wrapper, "sha256_decoded": variant.sha256_decoded, "is_canonical": variant.is_canonical}
def _make_inputs(profile: ExperimentProfile, prereg_snapshot: Mapping[str, Any], prereg_path: Path | None,
                 variants: Mapping[str, Mapping[str, Any]], *, profile_name: str, exe: Path,
                 jar: Path | None, java: Path | None, repo_root: Path, preregistration_source: str = "disk",
                 extra: Mapping[str, Any] | None = None) -> dict[str, Any]:
    """构造可比较的输入指纹块（profile/prereg 快照/network/引擎/变体哈希）。"""
    if prereg_path is not None:
        try:
            prereg_rel: str | None = prereg_path.resolve().relative_to(repo_root.resolve()).as_posix()
        except ValueError:
            prereg_rel = str(prereg_path)
    else:
        prereg_rel = None
    inputs: dict[str, Any] = {
        "profile_name": profile_name, "profile_sha256": _canonical_sha256(_profile_payload(profile)),
        "preregistration_path": prereg_rel, "preregistration_source": preregistration_source,
        "preregistration_sha256": prereg_snapshot["canonical_sha256"],
        "preregistration_canonical_sha256": prereg_snapshot["canonical_sha256"], "preregistration_file_sha256": prereg_snapshot["file_sha256"],
        "network": {"canonical_path": profile.network.canonical_path, "bytes": profile.network.bytes, "sha256_wrapper": profile.network.sha256_wrapper, "sha256_decoded": profile.network.sha256_decoded},
        "exe": {"path": str(exe), "sha256": _file_sha256(exe)}, "jar": {"path": str(jar) if jar is not None else None, "sha256": _file_sha256(jar) if jar is not None else None},
        "java": {"path": str(java) if java is not None else None}, "variants": {str(k): dict(v) for k, v in variants.items()},
    }
    if extra: inputs.update({str(k): v for k, v in extra.items()})
    return inputs
def _observer_run_id(profile: ExperimentProfile, engine: str, demand_id: str, arm_id: str, *,
                     seed: str | None = None, repeat: str | None = None, rerun: bool = False) -> str:
    """与观察器一致的确定性 run_id；G7 复跑追加 -repro 后缀。"""
    parts = [engine, profile.network.network_id, demand_id, arm_id, f"seed-{seed if seed not in (None, '') else 'default'}"]
    if repeat is not None: parts.append(str(repeat))
    base = "-".join(parts)
    return f"{base}-repro" if rerun else base
def _task(task_id: str, run_id: str, engine: str, demand_id: str, arm_id: str, *,
          seed: str | None = None, repeat: str | None = None, rerun: bool = False) -> dict[str, Any]:
    """构造形式统一的任务条目。"""
    return {"task_id": task_id, "run_id": run_id, "engine": engine, "demand_id": demand_id, "arm_id": arm_id,
            "seed": seed, "repeat": repeat, "rerun": rerun, "status": "pending", "attempts": []}
def build_formal_tasks(profile: ExperimentProfile) -> list[dict[str, Any]]:
    """生成 formal 全矩阵任务：demands×arms×Rust 种子 + demands×arms×Java 重复标签 + 1 个 G7 复跑。"""
    tasks: list[dict[str, Any]] = []
    for demand in profile.demands:
        did = str(demand["id"])
        for arm in profile.arms:
            for seed in profile.runs.rust_seeds:
                tasks.append(_task(f"rust__{did}__{arm.id}__seed-{seed}",
                                   _observer_run_id(profile, "rust", did, arm.id, seed=str(seed)), "rust", did, arm.id, seed=str(seed)))
            for repeat in profile.runs.java_repeats:
                tasks.append(_task(f"java__{did}__{arm.id}__{repeat}",
                                   _observer_run_id(profile, "java", did, arm.id, repeat=str(repeat)), "java", did, arm.id, repeat=str(repeat)))
    repro = profile.runs.reproducibility if isinstance(profile.runs.reproducibility, Mapping) else {}
    cell, seed = repro.get("cell"), str(repro.get("seed", "default"))
    if isinstance(cell, (list, tuple)) and len(cell) == 2:
        did, aid = str(cell[0]), str(cell[1])
    else:
        primary = next((d for d in profile.demands if d.get("primary") is True), profile.demands[0])
        ref_arm = next((a for a in profile.arms if a.reference), profile.arms[0])
        did, aid = str(primary["id"]), ref_arm.id
    tasks.append(_task(f"rust__{did}__{aid}__seed-{seed}__repro",
                       _observer_run_id(profile, "rust", did, aid, seed=seed, rerun=True), "rust", did, aid, seed=seed, rerun=True))
    return tasks
def _effective_status(record: RunRecord) -> str:
    """记录有效状态：status=valid 且无 errors 才是 valid。"""
    return "valid" if record.status == "valid" and not record.errors else "failed"
def _failure_record(profile: ExperimentProfile, *, run_id: str, engine: str, demand_id: str, arm: Arm,
                    variant: DemandVariant, seed: str | None, repeat: str | None, port: int, error: str,
                    engine_sha256: str = "") -> RunRecord:
    """runner 抛异常或返回非法对象时合成失败记录（保留现场并落盘）。"""
    return RunRecord(run_id=run_id, engine=engine, network_id=profile.network.network_id, demand_id=demand_id, arm_id=arm.id, limit_kmh=float(arm.limit_kmh),
                     seed=seed, repeat=repeat, port=int(port), status="failed", errors=[error], timing=_timing_dict(profile), engine_sha256=engine_sha256,
                     net_wrapper_sha256=variant.sha256_wrapper, net_decoded_sha256=variant.sha256_decoded)
def _finalize_attempt(attempt_dir: Path, profile: ExperimentProfile, *, run_id: str, engine: str, demand_id: str,
                      arm: Arm, variant: DemandVariant, seed: str | None, repeat: str | None, port: int,
                      produced: object, error: str | None) -> RunRecord:
    """收尾 attempt 记录：已有 record.json 安全读取（损坏视为失败且不覆盖），否则写入 produced/失败记录。"""
    def _fail(message: str) -> RunRecord:
        """构造失败记录（不抛出异常）。"""
        return _failure_record(profile, run_id=run_id, engine=engine, demand_id=demand_id, arm=arm, variant=variant,
                               seed=seed, repeat=repeat, port=port, error=message)
    if (attempt_dir / "record.json").is_file():
        try:
            return load_run_record(attempt_dir)
        except (OSError, ValueError, TypeError, KeyError) as exc:
            corrupt = f"record.json 无法读取: {type(exc).__name__}: {exc}"
            return _fail(corrupt if error is None else f"{error}; {corrupt}")
    if error is None and isinstance(produced, RunRecord):
        record = produced
    else:
        record = _fail(error if error is not None else f"runner 返回非 RunRecord: {type(produced).__name__}")
    write_run_record(record, attempt_dir)
    return record
def _record_matches(record: RunRecord, *, engine: str, variant: Mapping[str, Any], inputs: Mapping[str, Any],
                    java_port_variants: Mapping[str, Any] | None = None) -> bool:
    """续跑复用判据：status=valid 且 net/engine 哈希与 manifest 输入指纹一致。"""
    if _effective_status(record) != "valid":
        return False
    if record.net_wrapper_sha256 != variant.get("sha256_wrapper") or record.net_decoded_sha256 != variant.get("sha256_decoded"):
        return False
    if engine == "rust":
        expected = (inputs.get("exe") or {}).get("sha256")
        return record.engine_sha256 == expected if expected else _valid_hash(record.engine_sha256)
    expected_jar = (inputs.get("jar") or {}).get("sha256")
    if expected_jar and record.engine_sha256 == expected_jar:
        return True
    if not expected_jar and _valid_hash(record.engine_sha256):
        return True
    recorded = (java_port_variants or {}).get(str(record.port))
    return isinstance(recorded, Mapping) and record.engine_sha256 == recorded.get("sha256")
def _entry_for_record(task: Mapping[str, Any], record: RunRecord, *, record_dir: Path | None = None,
                      superseded: bool = False, status: str | None = None) -> dict[str, Any]:
    """构造 analyze_matrix 运行条目；record_dir 为 None 时只有指标占位（缺记录）。"""
    entry: dict[str, Any] = {"run_id": task["run_id"], "engine": task["engine"], "demand_id": task["demand_id"], "arm_id": task["arm_id"],
                             "seed": task.get("seed"), "repeat": task.get("repeat"), "rerun": bool(task.get("rerun")),
                             "status": status if status is not None else _effective_status(record), "errors": list(record.errors), "superseded": superseded}
    if record_dir is not None:
        entry["record"] = record
    else:
        entry["metrics_result"] = {"metrics": {}, "ledger": {}, "gate_inputs": {}}
    return entry
def _read_attempt_record(out: Path, attempt: Mapping[str, Any]) -> RunRecord | None:
    """读取 attempt 目录的 record.json；缺失/损坏返回 None。"""
    rel = attempt.get("dir")
    if not isinstance(rel, str) or not (out / rel / "record.json").is_file():
        return None
    try:
        return load_run_record(out / rel)
    except (OSError, ValueError, TypeError):
        return None
def _smoke_notice() -> str:
    """smoke 报告诚实性提示正文。"""
    return ("# 重要提示：smoke 快速验证（非正式矩阵）\n\n- `mode`: `smoke`；`formal_matrix`: `false`。\n"
            "- 本目录是快速运行态验证（单个 Rust 单元），**不是**预注册 formal 全矩阵判定。\n- 单 run 不满足完整矩阵的 G2/G7，`report.md` 中的 `verdict` 预期为 `invalid`；不能据此声称数值等价或 7 项轨迹验收。\n- 正式矩阵（108 单元 + G7 复跑）须使用 `formal --confirm-formal` 并由用户明确授权。\n")
def _fingerprints(inputs: Mapping[str, Any], mode: str) -> dict[str, Any]:
    """构造传给 analysis/report 的指纹（含 mode、网络、exe/jar 与变体哈希）。"""
    fp: dict[str, Any] = {"mode": mode, "formal_matrix": mode == "formal", "preregistration_sha256": inputs["preregistration_sha256"],
                          "preregistration_canonical_sha256": inputs.get("preregistration_canonical_sha256"),
                          "preregistration_file_sha256": inputs.get("preregistration_file_sha256"),
                          "sha256_wrapper": inputs["network"]["sha256_wrapper"], "sha256_decoded": inputs["network"]["sha256_decoded"], "variants": inputs.get("variants")}
    for key, name in (("exe", "rust"), ("jar", "java")):
        sha = (inputs.get(key) or {}).get("sha256")
        if _valid_hash(sha):
            fp[name] = sha
    return fp
def _check_out(out: Path, manifest_path: Path, *, resume: bool, expected_mode: str,
               inputs: Mapping[str, Any]) -> tuple[dict[str, Any] | None, int | None]:
    """检查输出目录与续跑条件；返回 (既有 manifest 或 None, 拒绝时退出码或 None)。"""
    if out.exists() and not out.is_dir():
        return None, 2
    entries = list(out.iterdir()) if out.is_dir() else []
    if not entries:
        return (None, 2) if resume else (None, None)
    if not resume or not manifest_path.is_file():
        return None, 2
    try:
        existing = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None, 2
    if not isinstance(existing, Mapping) or existing.get("mode") != expected_mode:
        return None, 2
    if existing.get("inputs_sha256") != _canonical_sha256(inputs) or existing.get("inputs") != dict(inputs):
        return None, 2
    return dict(existing), None
def run_smoke(*, out_dir: Path | str, profile: ExperimentProfile, preregistration: Mapping[str, Any],
              repo_root: Path, exe: Path, port: int = DEFAULT_PORT, demand_id: str = SMOKE_DEMAND,
              arm_id: str = SMOKE_ARM, seed: str = SMOKE_SEED, resume: bool = False,
              runner: Runner | None = None, profile_name: str = DEFAULT_PROFILE,
              preregistration_path: Path | None = None) -> int:
    """smoke 一条命令：加载预注册 profile（默认 v3）→ 单 Rust 单元运行 → 分析/报告/manifest。

    返回 0（运行 valid 且报告落盘）、1（运行失败，记录/报告保留）、2（用法或拒绝覆盖/输入不一致）。
    """
    out = Path(out_dir)
    demand_spec = next((d for d in profile.demands if str(d.get("id")) == demand_id), None)
    arm = next((a for a in profile.arms if a.id == arm_id), None)
    if demand_spec is None or arm is None:
        print(f"[smoke] 未知需求或臂: demand={demand_id!r} arm={arm_id!r}", file=sys.stderr)
        return 2
    try:
        prereg_snapshot, prereg_source, prereg_disk_path = _resolve_prereg_snapshot(preregistration, preregistration_path, repo_root)
        variant = _variant_for_demand(profile, demand_spec, repo_root)
    except (ProfileError, DemandError) as exc:
        print(f"[smoke] 预注册快照或需求变体派生失败: {exc}", file=sys.stderr)
        return 2
    prereg_data = prereg_snapshot["data"]
    variant_rec = _variant_meta(variant)
    inputs = _make_inputs(profile, prereg_snapshot, prereg_disk_path, {demand_id: variant_rec}, profile_name=profile_name,
                          exe=Path(exe), jar=None, java=None, repo_root=repo_root, preregistration_source=prereg_source,
                          extra={"demand_id": demand_id, "arm_id": arm_id, "seed": seed})
    manifest_path = out / "manifest.json"
    existing, rejection = _check_out(out, manifest_path, resume=resume, expected_mode="smoke", inputs=inputs)
    if rejection is not None:
        print("[smoke] 输出目录已存在非空产物 / 无同模式 manifest / 输入指纹不一致，拒绝覆盖", file=sys.stderr)
        return rejection
    run_id = _observer_run_id(profile, "rust", demand_id, arm_id, seed=seed)
    task = _task(f"smoke__{demand_id}__{arm_id}__seed-{seed}", run_id, "rust", demand_id, arm_id, seed=seed)
    previous_task = next((t for t in (existing or {}).get("tasks", []) if t.get("task_id") == task["task_id"]), None)
    if isinstance(previous_task, Mapping) and isinstance(previous_task.get("attempts"), list):
        task["attempts"] = [dict(a) for a in previous_task["attempts"] if isinstance(a, Mapping)]
    record: RunRecord | None = None
    skipped = False
    if resume and task["attempts"]:
        latest = task["attempts"][-1]
        loaded = _read_attempt_record(out, latest)
        if loaded is not None and _record_matches(loaded, engine="rust", variant=variant_rec, inputs=inputs):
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
            produced = execute(profile=profile, engine="rust", arm=arm, demand_variant=variant, out_dir=attempt_dir,
                               seed=seed, repeat=None, port=int(port), exe=Path(exe), jar=None, java=None,
                               repo_root=Path(repo_root))
        except Exception as exc:  # noqa: BLE001 - runner 任意异常必须保留失败现场
            error = f"{type(exc).__name__}: {exc}"
        record = _finalize_attempt(attempt_dir, profile, run_id=run_id, engine="rust", demand_id=demand_id, arm=arm,
                                   variant=variant, seed=seed, repeat=None, port=int(port), produced=produced, error=error)
        status = _effective_status(record)
        task["attempts"].append({"attempt": attempt_no, "dir": attempt_dir.relative_to(out).as_posix(), "status": status,
                                 "port": int(port), "run_id": record.run_id, "engine_sha256": record.engine_sha256,
                                 "net_wrapper_sha256": record.net_wrapper_sha256, "net_decoded_sha256": record.net_decoded_sha256,
                                 "errors": list(record.errors)})
        task["status"] = status
    status = task["status"]
    unchanged, unchanged_reason, prereg_after = _check_prereg_unchanged(prereg_disk_path, prereg_snapshot)
    (out / "SMOKE_NOTICE.md").write_text(_smoke_notice(), encoding="utf-8")
    entry = _entry_for_record(task, record, record_dir=out / task["attempts"][-1]["dir"])
    fp = _fingerprints(inputs, "smoke")
    analysis = analyze_matrix([entry], profile, preregistration=prereg_data, fingerprints=fp)
    if not unchanged: analysis = _invalidated_analysis(analysis, unchanged_reason)
    paths = write_report(out, analysis, profile, preregistration=prereg_data, run_records=[record], fingerprint={**fp, "mode": "smoke"})
    exit_code = 0 if status == "valid" and unchanged else 1
    manifest = {"schema_version": 1, "mode": "smoke", "formal_matrix": False, "notice": "smoke 是快速运行态验证，不是正式矩阵判定；verdict 预期 invalid",
                "status": "valid" if exit_code == 0 else "failed", "updated_at": _now(), "profile_name": profile_name, "inputs": inputs,
                "inputs_sha256": _canonical_sha256(inputs), "profile_sha256": inputs["profile_sha256"], "preregistration_sha256": inputs["preregistration_sha256"],
                "preregistration_source": prereg_source, "preregistration_canonical_sha256": inputs["preregistration_canonical_sha256"],
                "preregistration_file_sha256": inputs["preregistration_file_sha256"],
                "preregistration_unchanged": unchanged, "preregistration_unchanged_reason": unchanged_reason, "preregistration_after": prereg_after,
                "network": inputs["network"], "exe": inputs["exe"], "variants": inputs["variants"], "tasks": [task], "report": paths,
                "verdict": analysis.get("verdict", {}).get("verdict"), "resumed": bool(resume), "skipped_valid_run": skipped, "exit_code": exit_code}
    _write_json(manifest_path, manifest)
    print(f"[smoke] {'skipped valid run' if skipped else 'run finished'}: status={manifest['status']} verdict={manifest['verdict']} report={paths['md']}")
    return exit_code
def _formal_task_entry(task: Mapping[str, Any]) -> dict[str, Any]:
    """formal 任务的公开字段副本（保留 attempts）。"""
    return {**{k: task.get(k) for k in ("task_id", "run_id", "engine", "demand_id", "arm_id", "seed", "repeat")}, "rerun": bool(task.get("rerun")), "status": task.get("status", "pending"), "attempts": list(task.get("attempts", []))}
def _restore_formal_tasks(fresh: list[dict[str, Any]], existing: Mapping[str, Any] | None) -> list[dict[str, Any]] | None:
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
def _validate_resume_formal(out: Path, tasks: list[dict[str, Any]], variants: Mapping[str, DemandVariant],
                            inputs: Mapping[str, Any], existing: Mapping[str, Any] | None) -> set[str]:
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
        record = _read_attempt_record(out, attempts[-1])
        if record is None:
            task["status"] = "failed"
        elif _record_matches(record, engine=task["engine"], variant=_variant_meta(variants[task["demand_id"]]),
                             inputs=inputs, java_port_variants=java_variants):
            task["status"] = "valid"
            attempts[-1]["status"] = "valid"
            skip.add(task["task_id"])
        else:
            task["status"] = "failed"
    # 预注册失败重跑规则：任一 run 失败的 cell 必须整单元重跑（Rust 3 种子 + Java 9 重复），
    # 不得只补失败那一次；旧 attempt 保留，新 attempt 成为最新有效样本。
    failed_cells = {(t["demand_id"], t["arm_id"]) for t in tasks if t.get("status") != "valid"}
    if failed_cells:
        skip = {t["task_id"] for t in tasks if t.get("status") == "valid" and (t["demand_id"], t["arm_id"]) not in failed_cells}
    return skip
def _run_formal_task(task: dict[str, Any], *, out: Path, profile: ExperimentProfile, runner_fn: Runner,
                     variants: Mapping[str, DemandVariant], arms: Mapping[str, Arm], inputs: Mapping[str, Any],
                     manifest: dict[str, Any], lock: threading.Lock, manifest_path: Path, exe: Path,
                     jar: Path, java: Path, repo_root: Path, port: int) -> None:
    """执行单个 formal 任务：新 attempt 目录、捕获异常、落盘并更新 manifest。"""
    arm, variant = arms[task["arm_id"]], variants[task["demand_id"]]
    with lock:
        attempt_no = len(task["attempts"]) + 1
        attempt_dir = out / "runs" / task["task_id"] / f"attempt-{attempt_no}"
        while attempt_dir.exists():
            attempt_no += 1
            attempt_dir = out / "runs" / task["task_id"] / f"attempt-{attempt_no}"
        attempt_dir.mkdir(parents=True, exist_ok=False)
        attempt = {"attempt": attempt_no, "dir": attempt_dir.relative_to(out).as_posix(), "status": "running",
                   "port": int(port), "run_id": task["run_id"]}
        task["attempts"].append(attempt)
        task["status"] = "running"
        _write_json(manifest_path, manifest)
    produced: object = None
    error: str | None = None
    try:
        produced = runner_fn(profile=profile, engine=task["engine"], arm=arm, demand_variant=variant, out_dir=attempt_dir,
                             seed=task.get("seed"), repeat=task.get("repeat"), port=int(port), exe=Path(exe),
                             jar=Path(jar), java=Path(java), repo_root=Path(repo_root),
                             variant_dir=out / "_jars")
    except Exception as exc:  # noqa: BLE001 - 任何任务异常保留现场并继续其余任务
        error = f"{type(exc).__name__}: {exc}"
    record = _finalize_attempt(attempt_dir, profile, run_id=task["run_id"], engine=task["engine"], demand_id=task["demand_id"],
                               arm=arm, variant=variant, seed=task.get("seed"), repeat=task.get("repeat"), port=int(port),
                               produced=produced, error=error)
    status = _effective_status(record)
    with lock:
        attempt.update({"status": status, "run_id": record.run_id, "engine_sha256": record.engine_sha256,
                        "net_wrapper_sha256": record.net_wrapper_sha256, "net_decoded_sha256": record.net_decoded_sha256,
                        "errors": list(record.errors), "finished_at": _now()})
        task["status"] = status
        if task["engine"] == "java" and status == "valid" and _valid_hash(record.engine_sha256):
            port_map = manifest.setdefault("java_port_variants", {})
            port_map[str(port)] = {"sha256": record.engine_sha256, "source_sha256": (inputs.get("jar") or {}).get("sha256")}
        _write_json(manifest_path, manifest)
def _formal_entries(out: Path, tasks: Sequence[Mapping[str, Any]], inputs: Mapping[str, Any]) -> tuple[list[dict[str, Any]], list[RunRecord]]:
    """为每任务选取最新有效 attempt（否则最新 attempt）构造分析条目与重跑记录。"""
    entries: list[dict[str, Any]] = []
    records: list[RunRecord] = []
    rust_expected, java_expected = (inputs.get("exe") or {}).get("sha256"), (inputs.get("jar") or {}).get("sha256")
    for task in tasks:
        loaded = [(attempt, _read_attempt_record(out, attempt)) for attempt in task.get("attempts", [])]
        valid = [(attempt, rec) for attempt, rec in loaded if rec is not None and _effective_status(rec) == "valid"]
        chosen_attempt, chosen_record = valid[-1] if valid else (loaded[-1] if loaded else (None, None))
        if chosen_record is None:
            errors = list(chosen_attempt.get("errors") or []) if isinstance(chosen_attempt, Mapping) else []
            entry = _entry_for_record(task, RunRecord(run_id=task["run_id"], engine=task["engine"], demand_id=task["demand_id"],
                                                      arm_id=task["arm_id"], status="failed", errors=errors or ["缺少运行记录"]),
                                      record_dir=None, status="failed")
        else:
            entry = _entry_for_record(task, chosen_record, record_dir=out / str(chosen_attempt.get("dir")),
                                      status=_effective_status(chosen_record))
            expected = rust_expected if task["engine"] == "rust" else java_expected
            if _valid_hash(expected):
                entry["engine_sha256"] = expected
            records.append(chosen_record)
        entries.append(entry)
        for attempt, rec in loaded:
            if attempt is not chosen_attempt and rec is not None:
                entries.append(_entry_for_record(task, rec, record_dir=out / str(attempt.get("dir")), superseded=True))
    return entries, records
def run_formal(*, out_dir: Path | str, profile: ExperimentProfile, preregistration: Mapping[str, Any],
               repo_root: Path, exe: Path, jar: Path, java: Path, port: int = DEFAULT_PORT, jobs: int = 1,
               confirm_formal: bool = False, resume: bool = False, runner: Runner | None = None,
               profile_name: str = DEFAULT_PROFILE, preregistration_path: Path | None = None) -> int:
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
        prereg_snapshot, prereg_source, prereg_disk_path = _resolve_prereg_snapshot(preregistration, preregistration_path, repo_root)
    except ProfileError as exc:
        print(f"[formal] 预注册快照失败: {exc}", file=sys.stderr)
        return 2
    prereg_data = prereg_snapshot["data"]
    variants: dict[str, DemandVariant] = {}
    try:
        for demand_spec in profile.demands:
            variants[str(demand_spec["id"])] = _variant_for_demand(profile, demand_spec, repo_root)
    except DemandError as exc:
        print(f"[formal] 需求变体派生失败: {exc}", file=sys.stderr)
        return 2
    inputs = _make_inputs(profile, prereg_snapshot, prereg_disk_path, {did: _variant_meta(v) for did, v in variants.items()},
                          profile_name=profile_name, exe=Path(exe), jar=Path(jar), java=Path(java), repo_root=repo_root,
                          preregistration_source=prereg_source)
    manifest_path = out / "manifest.json"
    existing, rejection = _check_out(out, manifest_path, resume=resume, expected_mode="formal", inputs=inputs)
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
        "schema_version": 1, "mode": "formal", "formal_matrix": True, "formal_status": "planned",
        "notice": "formal 全矩阵需 --confirm-formal；不进入 gate --full",
        "created_at": existing.get("created_at", _now()) if existing else _now(), "updated_at": _now(),
        "profile_name": profile_name, "inputs": inputs, "inputs_sha256": _canonical_sha256(inputs),
        "profile_sha256": inputs["profile_sha256"], "preregistration_source": prereg_source,
        "preregistration_sha256": inputs["preregistration_sha256"],
        "preregistration_canonical_sha256": inputs["preregistration_canonical_sha256"], "preregistration_file_sha256": inputs["preregistration_file_sha256"],
        "network": inputs["network"], "exe": inputs["exe"], "jar": inputs["jar"], "java": inputs["java"],
        "variants": inputs["variants"], "tasks": tasks, "failed_tasks": [], "report": None, "exit_code": None,
    }
    if existing and isinstance(existing.get("java_port_variants"), Mapping):
        manifest["java_port_variants"] = dict(existing["java_port_variants"])
    _write_json(manifest_path, manifest)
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
                _run_formal_task(task, out=out, profile=profile, runner_fn=execute, variants=variants, arms=arms,
                                 inputs=inputs, manifest=manifest, lock=lock, manifest_path=manifest_path,
                                 exe=Path(exe), jar=Path(jar), java=Path(java), repo_root=Path(repo_root), port=int(port) + slot)
            finally:
                slots.put(slot)
        with ThreadPoolExecutor(max_workers=min(jobs, len(pending))) as pool:
            list(pool.map(_worker, pending))
    unchanged, unchanged_reason, prereg_after = _check_prereg_unchanged(prereg_disk_path, prereg_snapshot)
    manifest["tasks"] = [_formal_task_entry(t) for t in tasks]
    manifest["formal_status"] = "running"
    _write_json(manifest_path, manifest)
    entries, records = _formal_entries(out, tasks, inputs)
    fp = _fingerprints(inputs, "formal")
    analysis = analyze_matrix(entries, profile, preregistration=prereg_data, fingerprints=fp)
    if not unchanged: analysis = _invalidated_analysis(analysis, unchanged_reason)
    paths = write_report(out, analysis, profile, preregistration=prereg_data, run_records=records,
                         fingerprint={**fp, "mode": "formal"})
    all_valid = all(t.get("status") == "valid" for t in tasks) and unchanged
    failed_tasks = [{"task_id": t["task_id"], "status": t.get("status"),
                     "errors": list(t["attempts"][-1].get("errors") if t.get("attempts") else ["未运行"])}
                    for t in tasks if t.get("status") != "valid"]
    exit_code = 0 if all_valid else 1
    manifest.update({"formal_status": "completed" if all_valid else "incomplete", "failed_tasks": failed_tasks,
                     "preregistration_unchanged": unchanged, "preregistration_unchanged_reason": unchanged_reason,
                     "preregistration_after": prereg_after, "report": paths,
                     "verdict": analysis.get("verdict", {}).get("verdict"), "exit_code": exit_code, "updated_at": _now()})
    _write_json(manifest_path, manifest)
    print(f"[formal] status={manifest['formal_status']} tasks={len(tasks)} skipped={len(skip)} failed={len(failed_tasks)} verdict={manifest['verdict']} report={paths['md']}")
    return exit_code
def _normalize_argv(argv: list[str]) -> list[str]:
    """把首参 --mode smoke|formal（或 --mode=...）映射为等价位置子命令。"""
    if not argv:
        return argv
    if argv[0] == "--mode" and len(argv) >= 2:
        return [argv[1], *argv[2:]]
    if argv[0].startswith("--mode="):
        return [argv[0].split("=", 1)[1], *argv[1:]]
    return argv
def _build_parser() -> argparse.ArgumentParser:
    """构造 smoke/formal 子命令解析器（同时登记 --mode 兼容入口）。"""
    parser = argparse.ArgumentParser(prog="python -m benchmarks.experiments.cli",
                                     description="V0.4.0 跨路网实验唯一命令入口（smoke 快速验证 / formal 全矩阵，formal 不进 gate --full）")
    parser.add_argument("--mode", choices=("smoke", "formal"), help="与位置子命令等价的模式入口（smoke/formal，置于参数开头）")
    sub = parser.add_subparsers(dest="command", required=True)
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--out", required=True, help="输出根目录（不得默认仓库根或 runs/）")
    common.add_argument("--profile", default=DEFAULT_PROFILE, help=f"预注册 profile（默认 {DEFAULT_PROFILE}）")
    common.add_argument("--exe", default=DEFAULT_EXE, help="Rust 可执行文件（相对仓库根）")
    common.add_argument("--jar", default=DEFAULT_JAR, help="原版 jar 路径（formal/Java 用）")
    common.add_argument("--java", default=DEFAULT_JAVA, help="java 可执行文件路径")
    common.add_argument("--port", type=int, default=DEFAULT_PORT, help=f"基础端口（默认 {DEFAULT_PORT}）")
    common.add_argument("--jobs", type=int, default=1, help=f"formal 并行 worker 数（1..{MAX_JOBS}）")
    common.add_argument("--resume", action="store_true", help="断点续跑（需同模式 manifest）")
    smoke = sub.add_parser("smoke", parents=[common], help="快速单 Rust 单元运行并产出可复现报告")
    smoke.add_argument("--demand", default=SMOKE_DEMAND, help=f"需求 id（默认 {SMOKE_DEMAND}）")
    smoke.add_argument("--arm", default=SMOKE_ARM, help=f"限速臂 id（默认 {SMOKE_ARM}）")
    smoke.add_argument("--seed", default=SMOKE_SEED, help=f"Rust 种子（默认 {SMOKE_SEED}）")
    formal = sub.add_parser("formal", parents=[common], help="formal 全矩阵规划/执行（须 --confirm-formal）")
    formal.add_argument("--confirm-formal", action="store_true", help="显式确认运行正式矩阵（须用户明确授权）")
    return parser
def main(argv: Sequence[str] | None = None) -> int:
    """CLI 主入口；返回退出码 0/1/2（不直接退出，便于测试与复用）。"""
    parser = _build_parser()
    raw_argv = list(argv) if argv is not None else sys.argv[1:]
    try:
        args = parser.parse_args(_normalize_argv(raw_argv))
    except SystemExit as exc:
        return exc.code if isinstance(exc.code, int) else (0 if exc.code is None else 1)
    if args.port <= 0:
        print(f"[cli] --port 必须为正整数: {args.port!r}", file=sys.stderr)
        return 2
    repo_root = _repo_root()
    try:
        profile, data, prereg_path = _load_preregistration(args.profile, repo_root)
    except (ProfileError, DemandError, OSError, ValueError) as exc:
        print(f"[cli] 加载 profile 失败: {exc}", file=sys.stderr)
        return 2
    resolve = lambda value: Path(value) if Path(value).is_absolute() else repo_root / Path(value)  # noqa: E731
    try:
        if args.command == "smoke":
            return run_smoke(out_dir=Path(args.out), profile=profile, preregistration=data, repo_root=repo_root, exe=resolve(args.exe), port=args.port,
                             demand_id=args.demand, arm_id=args.arm, seed=args.seed, resume=args.resume, profile_name=args.profile, preregistration_path=prereg_path)
        return run_formal(out_dir=Path(args.out), profile=profile, preregistration=data, repo_root=repo_root, exe=resolve(args.exe), jar=resolve(args.jar),
                          java=resolve(args.java), port=args.port, jobs=args.jobs, confirm_formal=args.confirm_formal, resume=args.resume,
                          profile_name=args.profile, preregistration_path=prereg_path)
    except (ProfileError, DemandError) as exc:
        print(f"[cli] 输入/参数错误: {exc}", file=sys.stderr)
        return 2

if __name__ == "__main__":
    raise SystemExit(main())
