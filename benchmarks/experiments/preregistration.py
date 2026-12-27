"""预注册文件定位、加载与运行前后快照（profile schema 见 profile.py）。"""
from __future__ import annotations

import hashlib
import json
from collections.abc import Mapping
from pathlib import Path
from typing import Any

from .profile import ExperimentProfile, ProfileError, canonical_sha256, profile_from_preregistration

__all__ = [
    "DEFAULT_PROFILE",
    "PREREGISTRATION_REL",
    "PREREGISTRATION_V2_REL",
    "PREREGISTRATION_V3_REL",
    "check_prereg_unchanged",
    "load_preregistration",
    "prereg_snapshot",
    "resolve_prereg_snapshot",
]

DEFAULT_PROFILE = "ramp_merging-v4"
PREREGISTRATION_REL = "benchmarks/model_validation/ramp_cross_engine/preregistration_v4.json"
PREREGISTRATION_V3_REL = "benchmarks/model_validation/ramp_cross_engine/preregistration_v3.json"
PREREGISTRATION_V2_REL = "benchmarks/model_validation/ramp_cross_engine/preregistration_v2.json"


def load_preregistration(profile_arg: str, repo_root: Path) -> tuple[ExperimentProfile, dict[str, Any], Path]:
    """按 --profile 加载预注册（默认 v4；v3/v2 别名指向冻结文件）并返回 (profile, 原始数据, 预注册路径)。"""
    if profile_arg in (DEFAULT_PROFILE, "ramp_merging", "v4"):
        path = repo_root / PREREGISTRATION_REL
    elif profile_arg == "v3":
        path = repo_root / PREREGISTRATION_V3_REL
    elif profile_arg == "v2":
        path = repo_root / PREREGISTRATION_V2_REL
    else:
        candidate = Path(profile_arg)
        path = candidate if candidate.is_absolute() else repo_root / candidate
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise ProfileError(f"无法读取预注册 JSON {path}: {exc}") from exc
    if not isinstance(data, Mapping):
        raise ProfileError("预注册 JSON 必须为对象")
    return profile_from_preregistration(dict(data), repo_root=repo_root), dict(data), path


def prereg_snapshot(path: Path) -> dict[str, Any]:
    """运行前从磁盘读取预注册文件：规范化 CRLF 的原始字节哈希 + canonical JSON 哈希。"""
    try:
        raw = Path(path).read_bytes()
        data = json.loads(raw.decode("utf-8"))
    except (OSError, ValueError) as exc:
        raise ProfileError(f"无法读取预注册快照 {path}: {exc}") from exc
    if not isinstance(data, Mapping):
        raise ProfileError("预注册 JSON 必须为对象")
    snapshot = dict(data)
    return {
        "data": snapshot,
        "file_sha256": hashlib.sha256(raw.replace(b"\r\n", b"\n")).hexdigest(),
        "canonical_sha256": canonical_sha256(snapshot),
    }


def resolve_prereg_snapshot(
    preregistration: Any, prereg_path: Path | None, repo_root: Path
) -> tuple[dict[str, Any], str, Path | None]:
    """解析运行前预注册快照：显式 path 用磁盘；仅 Mapping 用内存 dict；否则默认 v4 文件。"""
    if prereg_path is not None:
        path = Path(prereg_path)
        return prereg_snapshot(path), "disk", path
    if isinstance(preregistration, Mapping):
        data = dict(preregistration)
        return {"data": data, "file_sha256": None, "canonical_sha256": canonical_sha256(data)}, "mapping", None
    path = repo_root / PREREGISTRATION_REL
    return prereg_snapshot(path), "disk", path


def check_prereg_unchanged(path: Path | None, before: Mapping[str, Any]) -> tuple[bool, str | None, dict[str, Any]]:
    """运行后重读预注册并比较哈希；变化或读取失败返回 (False, 原因, 重读元数据)；mapping 来源视为未变。"""
    if path is None:
        return True, None, {}
    try:
        after = prereg_snapshot(path)
    except ProfileError as exc:
        return False, str(exc), {}
    reasons = []
    if after["file_sha256"] != before["file_sha256"]:
        reasons.append("file_sha256 变化")
    if after["canonical_sha256"] != before["canonical_sha256"]:
        reasons.append("canonical_sha256 变化")
    after_meta = {"file_sha256": after["file_sha256"], "canonical_sha256": after["canonical_sha256"]}
    return (False, "; ".join(reasons), after_meta) if reasons else (True, None, after_meta)
