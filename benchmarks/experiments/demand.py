"""需求变体与路网字节编解码工具（纯函数、仅标准库，不写死任何路网数值）。"""
from __future__ import annotations
import base64, binascii, hashlib, re
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import Any, TYPE_CHECKING
if TYPE_CHECKING:
    from .profile import ExperimentProfile, NetworkProfile
__all__ = [
    "DemandError", "DemandVariant", "decode_network_bytes", "derive_demand",
    "derive_variant_from_volumes", "encode_network_bytes", "network_hashes",
    "replace_car_input_volumes", "scaled_volume", "sha256_hex",
]
class DemandError(ValueError):
    """需求变体生成、字节解码或哈希校验失败。"""
_CAR_INPUT_RE = re.compile(rb"<carInput\b[^>]*>")
_ROAD_NO_RE = re.compile(rb'\broadNo="([^"]*)"')
_VOLUME_RE = re.compile(rb'\bvolume="([^"]*)"')
def sha256_hex(data: bytes) -> str:
    """返回字节串的小写十六进制 SHA-256 摘要。"""
    if not isinstance(data, (bytes, bytearray)):
        raise DemandError("sha256_hex 只接受 bytes")
    return hashlib.sha256(bytes(data)).hexdigest()
def decode_network_bytes(wrapper: bytes) -> str:
    """解码 canonical base64 包装（容忍留白/换行）或明文 XML，返回 UTF-8 XML 文本。

    明文 XML 以 `<` 开头；空输入、非法 base64、非 UTF-8 或非 XML 抛 DemandError。
    """
    if not isinstance(wrapper, (bytes, bytearray)):
        raise DemandError("网络字节必须是 bytes")
    raw = bytes(wrapper)
    if not raw:
        raise DemandError("网络字节为空")
    if raw.lstrip().startswith(b"<"):
        try:
            return raw.decode("utf-8")
        except UnicodeDecodeError as exc:
            raise DemandError("明文 XML 不是有效 UTF-8") from exc
    try:
        decoded = base64.b64decode(b"".join(raw.split()), validate=True)
    except (binascii.Error, ValueError) as exc:
        raise DemandError("网络字节不是明文 XML 或合法 base64") from exc
    try:
        text = decoded.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise DemandError("base64 解码结果不是有效 UTF-8 XML") from exc
    if not text.lstrip().startswith("<"):
        raise DemandError("base64 解码结果不是 XML")
    return text
def encode_network_bytes(xml_text: str) -> bytes:
    """把 UTF-8 XML 文本编码为无换行的 canonical 风格 base64 包装字节。"""
    if not isinstance(xml_text, str) or not xml_text:
        raise DemandError("xml_text 必须是非空字符串")
    return base64.b64encode(xml_text.encode("utf-8"))
def _non_negative_int(value: object, name: str) -> int:
    if isinstance(value, bool) or not isinstance(value, int) or value < 0:
        raise DemandError(f"{name} 必须是非负整数")
    return value
def _road_int(value: object) -> int:
    if isinstance(value, bool) or not (isinstance(value, int) or (isinstance(value, str) and value.isdigit())):
        raise DemandError("roadNo 必须是整数")
    return int(value)
def scaled_volume(volume: int, pct: int) -> int:
    """按预注册公式 `(volume * pct + 50) // 100` 缩放卷值（四舍五入到整数）。"""
    return (_non_negative_int(volume, "volume") * _non_negative_int(pct, "pct") + 50) // 100
def replace_car_input_volumes(xml_text: str, volumes: Mapping[int, int]) -> str:
    """只替换指定 roadNo 的 `<carInput>` volume 属性值，其余字节逐字不变（字节级替换）。

    目标 roadNo 找不到、重复命中、缺少 volume 属性或映射非法时抛 DemandError。
    """
    if not isinstance(xml_text, str):
        raise DemandError("xml_text 必须是字符串")
    if not isinstance(volumes, Mapping):
        raise DemandError("volumes 必须是映射")
    wanted: dict[int, int] = {}
    for raw_road, raw_vol in volumes.items():
        road_i = _road_int(raw_road)
        if road_i in wanted:
            raise DemandError(f"volumes 中 roadNo={road_i} 重复")
        wanted[road_i] = _non_negative_int(raw_vol, "volume")
    if not wanted:
        return xml_text
    counts = {road: 0 for road in wanted}
    def repl(match: re.Match[bytes]) -> bytes:
        tag = match.group(0)
        road_m = _ROAD_NO_RE.search(tag)
        if road_m is None:
            return tag
        road_text = road_m.group(1).decode("ascii", "replace")
        if not road_text.isdigit() or int(road_text) not in wanted:
            return tag
        road_i = int(road_text)
        vol_m = _VOLUME_RE.search(tag)
        if vol_m is None:
            raise DemandError(f"carInput roadNo={road_i} 缺少 volume 属性")
        counts[road_i] += 1
        return tag[:vol_m.start(1)] + str(wanted[road_i]).encode("ascii") + tag[vol_m.end(1):]
    raw = xml_text.encode("utf-8")
    changed = _CAR_INPUT_RE.sub(repl, raw)
    for road_i, count in counts.items():
        if count == 0:
            raise DemandError(f"找不到 carInput roadNo={road_i}")
        if count > 1:
            raise DemandError(f"carInput roadNo={road_i} 重复命中 {count} 次")
    return changed.decode("utf-8")
def _parse_car_input_volumes(xml_text: str) -> dict[int, int]:
    """读取 XML 中全部 carInput 的 roadNo→volume；重复 roadNo 抛 DemandError。"""
    out: dict[int, int] = {}
    for tag in _CAR_INPUT_RE.finditer(xml_text.encode("utf-8")):
        body = tag.group(0)
        road_m, vol_m = _ROAD_NO_RE.search(body), _VOLUME_RE.search(body)
        if road_m is None or vol_m is None:
            continue
        road_text = road_m.group(1).decode("ascii", "replace")
        vol_text = vol_m.group(1).decode("ascii", "replace")
        if not road_text.isdigit() or not vol_text.isdigit():
            continue
        road_i = int(road_text)
        if road_i in out:
            raise DemandError(f"canonical XML 中 carInput roadNo={road_i} 重复")
        out[road_i] = int(vol_text)
    return out
@dataclass(frozen=True)
class DemandVariant:
    """单次需求变体的字节与哈希记录（wrapper/decoded 双哈希）。"""
    demand_id: str; pct: int; volumes: dict[int, int]; wrapper_bytes: bytes
    sha256_wrapper: str; sha256_decoded: str; is_canonical: bool
def _repo_root(repo_root: Path | None) -> Path:
    return Path(repo_root) if repo_root is not None else Path(__file__).resolve().parents[2]
def _canonical_bytes(profile: ExperimentProfile, repo_root: Path | None) -> tuple[bytes, str, dict[int, int]]:
    """读取 canonical 网络并校验 bytes/双哈希，返回原始字节、解码 XML 与卷值。"""
    path = Path(profile.network.canonical_path)
    if not path.is_absolute():
        path = _repo_root(repo_root) / path
    try:
        raw = path.read_bytes()
    except OSError as exc:
        raise DemandError(f"无法读取 canonical 网络文件 {path}: {exc}") from exc
    if len(raw) != profile.network.bytes or sha256_hex(raw) != profile.network.sha256_wrapper:
        raise DemandError("canonical 网络 bytes 或 wrapper SHA-256 与 profile 不一致")
    try:
        decoded = decode_network_bytes(raw)
    except DemandError as exc:
        raise DemandError(f"canonical 网络文件解码失败: {exc}") from exc
    if sha256_hex(decoded.encode("utf-8")) != profile.network.sha256_decoded:
        raise DemandError("canonical 解码 XML SHA-256 与 profile 不一致")
    volumes = _parse_car_input_volumes(decoded)
    for road in profile.network.entry_roads:
        if road not in volumes:
            raise DemandError(f"canonical XML 缺少入口 carInput roadNo={road}")
    return raw, decoded, volumes
def _entry_for(profile: ExperimentProfile, demand_id: str) -> Mapping[str, Any] | None:
    """按 demand_id 查预注册需求条目；不存在返回 None（自定义预研 id 不校验）。"""
    return next((d for d in profile.demands if d.get("id") == demand_id), None)
def _check_recorded(record: Mapping[str, Any] | None, demand_id: str, wrapper: str, decoded: str) -> None:
    """若需求条目含记录哈希，则与实际派生结果核对（兼容 v2 与 v1/兼容键名）。"""
    if not record:
        return
    for keys, field, actual in (
        (("wrapper_sha256", "sha256_wrapper", "sha256_file"), "wrapper_sha256", wrapper),
        (("sha256_decoded", "sha256_decoded_xml"), "sha256_decoded", decoded),
    ):
        for key in keys:
            if key not in record:
                continue
            expected = record.get(key)
            if expected != actual:
                raise DemandError(
                    f"需求 {demand_id} 字段 {field}（{key}）哈希不一致: 期望 {expected}，实际 {actual}"
                )
def _validate_entry(
    profile: ExperimentProfile, record: Mapping[str, Any] | None,
    variant: DemandVariant, passed_pct: int, raw: bytes,
) -> None:
    """校验预注册条目记录的 volumes/哈希/original_wrapper_bytes 与派生结果一致。"""
    if not record:
        return
    demand_id = variant.demand_id
    roads = tuple(profile.network.entry_roads)
    if "volumes" in record:
        raw_vols = record.get("volumes")
        if not isinstance(raw_vols, Mapping):
            raise DemandError(f"需求 {demand_id} 字段 volumes 必须为映射")
        recorded: dict[int, int] = {}
        for raw_road, raw_vol in raw_vols.items():
            road_i = _road_int(raw_road)
            if road_i not in roads:
                raise DemandError(f"需求 {demand_id} 字段 volumes 含非入口 roadNo={road_i}")
            recorded[road_i] = _non_negative_int(raw_vol, "volume")
        for road, expected_vol in recorded.items():
            actual = variant.volumes.get(road)
            if actual != expected_vol:
                raise DemandError(
                    f"需求 {demand_id} 字段 volumes 不一致: 记录 road{road}={expected_vol}，实际 {actual}"
                )
        canonical = {item.road: item.volume for item in profile.network.demand_inputs}
        entry_pct = record.get("pct")
        if isinstance(entry_pct, int) and not isinstance(entry_pct, bool) and all(
            road in canonical for road in recorded
        ):
            for road, expected_vol in recorded.items():
                formula_vol = scaled_volume(canonical[road], entry_pct)
                if expected_vol != formula_vol:
                    raise DemandError(
                        f"需求 {demand_id} 字段 volumes 与条目 pct={entry_pct} 公式不一致: "
                        f"记录 road{road}={expected_vol}，公式={formula_vol}"
                    )
            if entry_pct != passed_pct:
                for road, expected_vol in recorded.items():
                    formula_vol = scaled_volume(canonical[road], passed_pct)
                    if variant.volumes.get(road) != formula_vol:
                        raise DemandError(
                            f"需求 {demand_id} 字段 pct/volumes 不一致: 传入 pct={passed_pct}，"
                            f"条目 pct={entry_pct}，公式 road{road}={formula_vol}，记录={expected_vol}"
                        )
    _check_recorded(record, demand_id, variant.sha256_wrapper, variant.sha256_decoded)
    if record.get("original_wrapper_bytes") is True:
        if not variant.is_canonical or variant.wrapper_bytes != raw:
            raise DemandError(
                f"需求 {demand_id} 字段 original_wrapper_bytes=true 但派生未返回 canonical 原始字节"
            )
def _finish_variant(
    profile: ExperimentProfile, demand_id: str, pct: int, volumes: dict[int, int],
    canon_volumes: dict[int, int], raw: bytes, decoded: str, *,
    force_original: bool, record: Mapping[str, Any] | None,
) -> DemandVariant:
    """按卷值返回 canonical 原始字节或派生重编码，并做变化范围与预注册条目校验。"""
    roads = tuple(profile.network.entry_roads)
    effective = {road: volumes[road] for road in roads}
    canonical_values = {road: canon_volumes[road] for road in roads}
    matches_canonical = effective == canonical_values
    if force_original and not matches_canonical:
        raise DemandError(f"需求 {demand_id} original_wrapper_bytes=true 但卷值不等于 canonical")
    if force_original or (pct == 100 and matches_canonical):
        wh, dh = sha256_hex(raw), sha256_hex(decoded.encode("utf-8"))
        variant = DemandVariant(demand_id, pct, effective, raw, wh, dh, True)
    else:
        derived_xml = replace_car_input_volumes(decoded, effective)
        if replace_car_input_volumes(derived_xml, canonical_values) != decoded:
            raise DemandError(f"需求 {demand_id} 派生 XML 除目标 volume 外发生额外变化")
        wrapper = encode_network_bytes(derived_xml)
        wh, dh = sha256_hex(wrapper), sha256_hex(derived_xml.encode("utf-8"))
        variant = DemandVariant(demand_id, pct, effective, wrapper, wh, dh, False)
    _validate_entry(profile, record, variant, pct, raw)
    return variant
def _overrides(raw_volumes: object, roads: tuple[int, ...], label: str) -> dict[int, int]:
    """读取显式卷值覆盖并为非法映射/非入口 road/负值抛 DemandError。"""
    if raw_volumes is None:
        return {}
    if not isinstance(raw_volumes, Mapping):
        raise DemandError(f"{label} 的 volumes 必须是映射")
    out: dict[int, int] = {}
    for raw_road, raw_vol in raw_volumes.items():
        road_i = _road_int(raw_road)
        if road_i not in roads:
            raise DemandError(f"{label} 指定了非入口 roadNo={road_i}")
        out[road_i] = _non_negative_int(raw_vol, "volume")
    return out
def derive_demand(profile: ExperimentProfile, demand_id: str, *, repo_root: Path | None = None) -> DemandVariant:
    """按 profile.demands 生成变体；缺省入口卷值按预注册公式从 canonical 缩放。

    原样标记或 100% 且卷值等于 canonical 时返回 canonical 原始字节；其余只改 volume 重编码。
    """
    record = _entry_for(profile, demand_id)
    if record is None: raise DemandError(f"profile.demands 中不存在 demand_id={demand_id!r}")
    pct = _non_negative_int(record.get("pct"), "pct")
    roads = tuple(profile.network.entry_roads)
    raw, decoded, canon_volumes = _canonical_bytes(profile, repo_root)
    overrides = _overrides(record.get("volumes"), roads, f"需求 {demand_id}")
    volumes = {road: scaled_volume(canon_volumes[road], pct) for road in roads}
    volumes.update(overrides)
    return _finish_variant(
        profile, demand_id, pct, volumes, canon_volumes, raw, decoded,
        force_original=bool(record.get("original_wrapper_bytes", False)), record=record,
    )
def derive_variant_from_volumes(
    profile: ExperimentProfile, *, demand_id: str, pct: int,
    volumes: Mapping[int, int], repo_root: Path | None = None,
) -> DemandVariant:
    """用显式卷值生成自定义需求变体；只覆盖入口 road，100% 且等于 canonical 时返回原字节。"""
    if not isinstance(demand_id, str) or not demand_id.strip():
        raise DemandError("demand_id 必须是非空字符串")
    pct_i = _non_negative_int(pct, "pct")
    if not isinstance(volumes, Mapping): raise DemandError("volumes 必须是映射")
    raw, decoded, canon_volumes = _canonical_bytes(profile, repo_root)
    roads = tuple(profile.network.entry_roads)
    overrides = _overrides(volumes, roads, "volumes")
    if not overrides: raise DemandError("volumes 不能为空")
    effective = {road: canon_volumes[road] for road in roads}
    effective.update(overrides)
    record = _entry_for(profile, demand_id)
    return _finish_variant(profile, demand_id, pct_i, effective, canon_volumes, raw, decoded,
                           force_original=False, record=record)
def network_hashes(profile_or_path: ExperimentProfile | NetworkProfile | str | Path) -> dict[str, Any]:
    """返回网络的 bytes、wrapper SHA-256 与解码 XML SHA-256；输入可为 profile 或路径。"""
    from .profile import ExperimentProfile, NetworkProfile
    if isinstance(profile_or_path, (ExperimentProfile, NetworkProfile)):
        net = profile_or_path.network if isinstance(profile_or_path, ExperimentProfile) else profile_or_path
        return {"bytes": net.bytes, "sha256_wrapper": net.sha256_wrapper, "sha256_decoded": net.sha256_decoded}
    if not isinstance(profile_or_path, (str, Path)):
        raise DemandError(f"network_hashes 不接受输入类型 {type(profile_or_path).__name__}")
    path = Path(profile_or_path)
    if not path.is_file():
        raise DemandError(f"网络文件不存在: {path}")
    try:
        raw = path.read_bytes()
    except OSError as exc:
        raise DemandError(f"无法读取网络文件 {path}: {exc}") from exc
    decoded = decode_network_bytes(raw)
    return {"bytes": len(raw), "sha256_wrapper": sha256_hex(raw), "sha256_decoded": sha256_hex(decoded.encode("utf-8"))}
