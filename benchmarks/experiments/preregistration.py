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
    "PREREG_ANCHORS",
    "PREREGISTRATION_REL",
    "PREREGISTRATION_V2_REL",
    "PREREGISTRATION_V3_REL",
    "check_prereg_unchanged",
    "load_preregistration",
    "prereg_snapshot",
    "resolve_prereg_snapshot",
    "verify_prereg_anchor",
]

DEFAULT_PROFILE = "ramp_merging-v4"
PREREGISTRATION_REL = "benchmarks/model_validation/ramp_cross_engine/preregistration_v4.json"
PREREGISTRATION_V3_REL = "benchmarks/model_validation/ramp_cross_engine/preregistration_v3.json"
PREREGISTRATION_V2_REL = "benchmarks/model_validation/ramp_cross_engine/preregistration_v2.json"

#: 外部冻结锚点（canonical JSON SHA-256）：独立于预注册文件与运行期指纹。
#: 只对已登记的预注册 id 生效；未登记的自定义/合成预注册按原有内容哈希规则校验。
PREREG_ANCHORS: dict[str, str] = {
    "ramp-merging-cross-engine-v1": "a4e1bb38aea79aadf9bee2d3570d20a2bdb29ed39c58e5bf5b50b747f334f4bd",
    "ramp-merging-cross-engine-v2": "3d202404b2cd5e8f97af74287a8a1c20b02471ae5df791d390fd04e5508a329a",
    "ramp-merging-cross-engine-v3": "7a7d564a25bf42fd645f6ff96b574fbe7693e89203f368fc3833af4cee2a77ba",
    "ramp-merging-cross-engine-v4": "b6c318dfd8dee6ed5129a45619e5d2f450540b2138df1fc057526ba65b041c9e",
}


def verify_prereg_anchor(data: Mapping[str, Any]) -> None:
    """校验已登记预注册 id 的 canonical SHA-256 与外部冻结锚点一致；未登记 id 跳过。"""
    prereg_id = str(data.get("id") or "")
    expected = PREREG_ANCHORS.get(prereg_id)
    if expected is None:
        return
    actual = canonical_sha256(dict(data))
    if actual != expected:
        raise ProfileError(f"预注册 {prereg_id} canonical SHA-256 与冻结锚点不一致: 实际 {actual}，锚点 {expected}")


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
    verify_prereg_anchor(data)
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
    verify_prereg_anchor(snapshot)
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
        verify_prereg_anchor(data)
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
