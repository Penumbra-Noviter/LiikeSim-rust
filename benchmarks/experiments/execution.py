"""实验执行共用契约：输入指纹、运行条目、attempt 落盘与输出目录守卫（纯函数 + 文件写入）。"""
from __future__ import annotations

import json
import os
import time
from collections.abc import Callable, Mapping
from pathlib import Path
from typing import Any

from .demand import DemandVariant, derive_demand, derive_variant_from_volumes
from .observer import RunRecord, load_run_record, write_run_record
from .profile import (
    Arm,
    ExperimentProfile,
    canonical_sha256,
    file_sha256,
    profile_payload,
    timing_payload,
)

__all__ = [
    "DEFAULT_EXE",
    "DEFAULT_JAR",
    "DEFAULT_JAVA",
    "DEFAULT_PORT",
    "MAX_JOBS",
    "SMOKE_ARM",
    "SMOKE_DEMAND",
    "SMOKE_SEED",
    "Runner",
    "check_out",
    "default_jar_path",
    "default_java_path",
    "jar_path",
    "java_path",
    "effective_status",
    "entry_for_record",
    "failure_record",
    "finalize_attempt",
    "fingerprints",
    "invalidated_analysis",
    "make_inputs",
    "make_task",
    "now_utc",
    "observer_run_id",
    "read_attempt_record",
    "record_matches",
    "valid_hash",
    "variant_for_demand",
    "variant_meta",
    "write_json",
]

DEFAULT_EXE = "target/release/liikesim-rs.exe"
DEFAULT_JAR = "D:\\Desktop\\ai-course\\simapp-socket.jar"
DEFAULT_JAVA = "D:\\Desktop\\ai-course\\jre\\bin\\java.exe"
DEFAULT_PORT, MAX_JOBS = 7200, 5
SMOKE_DEMAND, SMOKE_ARM, SMOKE_SEED = "d_low", "fixed-108", "default"

Runner = Callable[..., RunRecord]


def _runtime_root(root: Path | str | None) -> Path:
    return Path(root) if root is not None else Path(__file__).resolve().parents[2]


def java_path(env: Mapping[str, str] | None = None, root: Path | str | None = None) -> str:
    """Java 可执行文件路径的唯一解析（调用时读 env，不缓存模块级结果）。

    优先级：`LIIKESIM_JAVA` → `JAVA_HOME/bin/java(.exe)`（存在才算）→
    `<root>.parent/jre/bin/java.exe`（研究包同级布局）→ 本机默认。
    `root` 缺省为仓库根（`__file__` 上两级）。
    """
    env = os.environ if env is None else env
    override = env.get("LIIKESIM_JAVA")
    if override:
        return override
    java_home = env.get("JAVA_HOME")
    if java_home:
        for name in ("java.exe", "java"):
            candidate = Path(java_home) / "bin" / name
            if candidate.is_file():
                return str(candidate)
    sibling = _runtime_root(root).parent / "jre" / "bin" / "java.exe"
    if sibling.exists():
        return str(sibling)
    return DEFAULT_JAVA


def jar_path(env: Mapping[str, str] | None = None, root: Path | str | None = None) -> str:
    """原版 jar 路径的唯一解析：`LIIKESIM_JAR` → `<root>.parent/simapp-socket.jar` → 本机默认。"""
    env = os.environ if env is None else env
    override = env.get("LIIKESIM_JAR")
    if override:
        return override
    sibling = _runtime_root(root).parent / "simapp-socket.jar"
    if sibling.exists():
        return str(sibling)
    return DEFAULT_JAR


def default_jar_path() -> str:
    """原版 jar 默认路径（兼容入口，委托 [`jar_path`]）。"""
    return jar_path()


def default_java_path() -> str:
    """java 默认路径（兼容入口，委托 [`java_path`]）。"""
    return java_path()


def valid_hash(value: Any) -> bool:
    """判断是否为 64 位小写十六进制 SHA-256。"""
    return isinstance(value, str) and len(value) == 64 and all(c in "0123456789abcdef" for c in value)


def now_utc() -> str:
    """UTC ISO 秒级时间戳。"""
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())


def write_json(path: Path, data: Mapping[str, Any]) -> None:
    """临时文件 + 原子替换写 JSON（失败不破坏既有 manifest）。"""
    tmp = path.with_name(path.name + ".tmp")
    text = json.dumps(data, ensure_ascii=False, indent=2, sort_keys=True, allow_nan=False) + "\n"
    tmp.write_text(text, encoding="utf-8")
    tmp.replace(path)


def invalidated_analysis(analysis: Mapping[str, Any], reason: str | None) -> dict[str, Any]:
    """运行期预注册变化时覆盖 analysis.verdict 为 invalid，保留原 boundaries 并追加说明。"""
    updated = dict(analysis)
    verdict = analysis.get("verdict") if isinstance(analysis.get("verdict"), Mapping) else {}
    boundaries = list(verdict.get("boundaries") or [])
    boundaries.append("运行期预注册文件发生变化（G8 不变性失败），本次结果无效" + (f": {reason}" if reason else ""))
    updated["verdict"] = {**dict(verdict), "verdict": "invalid", "boundaries": boundaries}
    return updated


def variant_for_demand(profile: ExperimentProfile, demand_spec: Mapping[str, Any], repo_root: Path) -> DemandVariant:
    """按 demand 规格派生需求变体；优先 derive_variant_from_volumes，缺 volumes 时回退 derive_demand。"""
    did = str(demand_spec["id"])
    volumes = demand_spec.get("volumes")
    if isinstance(volumes, Mapping) and volumes:
        return derive_variant_from_volumes(
            profile, demand_id=did, pct=int(demand_spec.get("pct", 100)), volumes=dict(volumes), repo_root=repo_root
        )
    return derive_demand(profile, did, repo_root=repo_root)


def variant_meta(variant: DemandVariant) -> dict[str, Any]:
    """变体哈希与卷值（可 JSON 序列化）。"""
    return {
        "pct": variant.pct,
        "volumes": {str(k): int(v) for k, v in sorted(variant.volumes.items())},
        "sha256_wrapper": variant.sha256_wrapper,
        "sha256_decoded": variant.sha256_decoded,
        "is_canonical": variant.is_canonical,
    }


def make_inputs(
    profile: ExperimentProfile,
    prereg_snapshot: Mapping[str, Any],
    prereg_path: Path | None,
    variants: Mapping[str, Mapping[str, Any]],
    *,
    profile_name: str,
    exe: Path,
    jar: Path | None,
    java: Path | None,
    repo_root: Path,
    preregistration_source: str = "disk",
    extra: Mapping[str, Any] | None = None,
) -> dict[str, Any]:
    """构造可比较的输入指纹块（profile/prereg 快照/network/引擎/变体哈希）。"""
    if prereg_path is not None:
        try:
            prereg_rel: str | None = prereg_path.resolve().relative_to(repo_root.resolve()).as_posix()
        except ValueError:
            prereg_rel = str(prereg_path)
    else:
        prereg_rel = None
    inputs: dict[str, Any] = {
        "profile_name": profile_name,
        "profile_sha256": canonical_sha256(profile_payload(profile)),
        "preregistration_path": prereg_rel,
        "preregistration_source": preregistration_source,
        "preregistration_sha256": prereg_snapshot["canonical_sha256"],
        "preregistration_canonical_sha256": prereg_snapshot["canonical_sha256"],
        "preregistration_file_sha256": prereg_snapshot["file_sha256"],
        "network": {
            "canonical_path": profile.network.canonical_path,
            "bytes": profile.network.bytes,
            "sha256_wrapper": profile.network.sha256_wrapper,
            "sha256_decoded": profile.network.sha256_decoded,
        },
        "exe": {"path": str(exe), "sha256": file_sha256(exe)},
        "jar": {"path": str(jar) if jar is not None else None, "sha256": file_sha256(jar) if jar is not None else None},
        "java": {"path": str(java) if java is not None else None},
        "variants": {str(k): dict(v) for k, v in variants.items()},
    }
    if extra:
        inputs.update({str(k): v for k, v in extra.items()})
    return inputs


def observer_run_id(
    profile: ExperimentProfile,
    engine: str,
    demand_id: str,
    arm_id: str,
    *,
    seed: str | None = None,
    repeat: str | None = None,
    rerun: bool = False,
) -> str:
    """与观察器一致的确定性 run_id；G7 复跑追加 -repro 后缀。"""
    parts = [engine, profile.network.network_id, demand_id, arm_id, f"seed-{seed if seed not in (None, '') else 'default'}"]
    if repeat is not None:
        parts.append(str(repeat))
    base = "-".join(parts)
    return f"{base}-repro" if rerun else base


def make_task(
    task_id: str,
    run_id: str,
    engine: str,
    demand_id: str,
    arm_id: str,
    *,
    seed: str | None = None,
    repeat: str | None = None,
    rerun: bool = False,
) -> dict[str, Any]:
    """构造形式统一的任务条目。"""
    return {
        "task_id": task_id,
        "run_id": run_id,
        "engine": engine,
        "demand_id": demand_id,
        "arm_id": arm_id,
        "seed": seed,
        "repeat": repeat,
        "rerun": rerun,
        "status": "pending",
        "attempts": [],
    }


def effective_status(record: RunRecord) -> str:
    """记录有效状态：status=valid 且无 errors 才是 valid。"""
    return "valid" if record.status == "valid" and not record.errors else "failed"


def failure_record(
    profile: ExperimentProfile,
    *,
    run_id: str,
    engine: str,
    demand_id: str,
    arm: Arm,
    variant: DemandVariant,
    seed: str | None,
    repeat: str | None,
    port: int,
    error: str,
    engine_sha256: str = "",
) -> RunRecord:
    """runner 抛异常或返回非法对象时合成失败记录（保留现场并落盘）。"""
    return RunRecord(
        run_id=run_id,
        engine=engine,
        network_id=profile.network.network_id,
        demand_id=demand_id,
        arm_id=arm.id,
        limit_kmh=float(arm.limit_kmh),
        seed=seed,
        repeat=repeat,
        port=int(port),
        status="failed",
        errors=[error],
        timing=timing_payload(profile.timing),
        engine_sha256=engine_sha256,
        net_wrapper_sha256=variant.sha256_wrapper,
        net_decoded_sha256=variant.sha256_decoded,
    )


def finalize_attempt(
    attempt_dir: Path,
    profile: ExperimentProfile,
    *,
    run_id: str,
    engine: str,
    demand_id: str,
    arm: Arm,
    variant: DemandVariant,
    seed: str | None,
    repeat: str | None,
    port: int,
    produced: object,
    error: str | None,
) -> RunRecord:
    """收尾 attempt 记录：已有 record.json 安全读取（损坏视为失败且不覆盖），否则写入 produced/失败记录。"""

    def _fail(message: str) -> RunRecord:
        """构造失败记录（不抛出异常）。"""
        return failure_record(
            profile,
            run_id=run_id,
            engine=engine,
            demand_id=demand_id,
            arm=arm,
            variant=variant,
            seed=seed,
            repeat=repeat,
            port=port,
            error=message,
        )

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


def record_matches(
    record: RunRecord,
    *,
    engine: str,
    variant: Mapping[str, Any],
    inputs: Mapping[str, Any],
    java_port_variants: Mapping[str, Any] | None = None,
) -> bool:
    """续跑复用判据：status=valid 且 net/engine 哈希与 manifest 输入指纹一致。"""
    if effective_status(record) != "valid":
        return False
    if (
        record.net_wrapper_sha256 != variant.get("sha256_wrapper")
        or record.net_decoded_sha256 != variant.get("sha256_decoded")
    ):
        return False
    if engine == "rust":
        expected = (inputs.get("exe") or {}).get("sha256")
        return record.engine_sha256 == expected if expected else valid_hash(record.engine_sha256)
    expected_jar = (inputs.get("jar") or {}).get("sha256")
    if expected_jar and record.engine_sha256 == expected_jar:
        return True
    if not expected_jar and valid_hash(record.engine_sha256):
        return True
    recorded = (java_port_variants or {}).get(str(record.port))
    return isinstance(recorded, Mapping) and record.engine_sha256 == recorded.get("sha256")


def entry_for_record(
    task: Mapping[str, Any],
    record: RunRecord,
    *,
    record_dir: Path | None = None,
    superseded: bool = False,
    status: str | None = None,
) -> dict[str, Any]:
    """构造 analyze_matrix 运行条目；record_dir 为 None 时只有指标占位（缺记录）。"""
    entry: dict[str, Any] = {
        "run_id": task["run_id"],
        "engine": task["engine"],
        "demand_id": task["demand_id"],
        "arm_id": task["arm_id"],
        "seed": task.get("seed"),
        "repeat": task.get("repeat"),
        "rerun": bool(task.get("rerun")),
        "status": status if status is not None else effective_status(record),
        "errors": list(record.errors),
        "superseded": superseded,
    }
    if record_dir is not None:
        entry["record"] = record
    else:
        entry["metrics_result"] = {"metrics": {}, "ledger": {}, "gate_inputs": {}}
    return entry


def read_attempt_record(out: Path, attempt: Mapping[str, Any]) -> RunRecord | None:
    """读取 attempt 目录的 record.json；缺失/损坏返回 None。"""
    rel = attempt.get("dir")
    if not isinstance(rel, str) or not (out / rel / "record.json").is_file():
        return None
    try:
        return load_run_record(out / rel)
    except (OSError, ValueError, TypeError):
        return None


def fingerprints(inputs: Mapping[str, Any], mode: str) -> dict[str, Any]:
    """构造传给 analysis/report 的指纹（含 mode、网络、exe/jar 与变体哈希）。"""
    fp: dict[str, Any] = {
        "mode": mode,
        "formal_matrix": mode == "formal",
        "preregistration_sha256": inputs["preregistration_sha256"],
        "preregistration_canonical_sha256": inputs.get("preregistration_canonical_sha256"),
        "preregistration_file_sha256": inputs.get("preregistration_file_sha256"),
        "sha256_wrapper": inputs["network"]["sha256_wrapper"],
        "sha256_decoded": inputs["network"]["sha256_decoded"],
        "variants": inputs.get("variants"),
    }
    for key, name in (("exe", "rust"), ("jar", "java")):
        sha = (inputs.get(key) or {}).get("sha256")
        if valid_hash(sha):
            fp[name] = sha
    return fp


def check_out(
    out: Path,
    manifest_path: Path,
    *,
    resume: bool,
    expected_mode: str,
    inputs: Mapping[str, Any],
) -> tuple[dict[str, Any] | None, int | None]:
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
    if existing.get("inputs_sha256") != canonical_sha256(inputs) or existing.get("inputs") != dict(inputs):
        return None, 2
    return dict(existing), None
