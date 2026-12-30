"""通用实验 profile schema、校验与加载，以及三级指标契约（纯函数、仅标准库）。"""
from __future__ import annotations
import copy, hashlib, json, math, re
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import Any
from .demand import DemandError, decode_network_bytes, sha256_hex
__all__ = [
    "Arm", "DemandInput", "ExperimentProfile", "METRIC_CATEGORIES", "NetworkProfile",
    "ProfileError", "RunsSpec", "TimingProfile", "VslZone", "canonical_sha256",
    "contract_formula", "demand_end_policy", "file_sha256", "load_profile", "metric_contract",
    "profile_from_preregistration", "profile_payload", "timing_payload",
]
METRIC_CATEGORIES = ("primary", "proxy", "rust_only", "secondary")
_HEX64 = re.compile(r"^[0-9a-f]{64}$")
_DEFAULT_STOP_THRESHOLD_MS = 0.1
_DEFAULT_CONNECTOR_FILTER = "isTransfer == true"
class ProfileError(ValueError):
    """实验 profile 缺失必需维度、字段非法或网络指纹不一致。"""
def _metric(mid: str, category: str, direction: str | None, formula: str, source: str) -> dict[str, Any]:
    """构造一条指标契约记录；in_verdict 仅主判定为 True。"""
    return {"id": mid, "category": category, "direction": direction, "formula": formula,
            "source": source, "in_verdict": category == "primary"}
def _derived_metric(mid: str, base: str, formula: str) -> dict[str, Any]:
    """构造一条派生/次要指标（`secondary`，不进入裁决，声明它由哪条契约指标导出）。"""
    return {"id": mid, "category": "secondary", "direction": "higher", "formula": formula,
            "source": "protocol", "in_verdict": False, "derived_from": base}
def metric_contract() -> dict[str, dict[str, Any]]:
    """返回指标契约深拷贝：覆盖主判定 / 采样代理 / Rust-only 诊断 / 派生次要（含公式与来源）。"""
    rows = [
        _metric("vehicle_injection_count", "primary", None, "观测期注入车辆唯一 ID 计数（0.1 s getAllVehiclesInfo 采样去重）", "protocol"),
        _metric("vehicle_exit_count", "primary", None, "观测期出口路段离网车数（timeExitVehicleTravelTimeList 记录数）", "protocol"),
        _metric("vehicle_conservation", "primary", None, "entered + present_start == exits + present_end（同一采样账本）", "protocol"),
        _metric("mean_vehicles_in_network", "primary", None, "vehicle_seconds / observation_duration_s（0.1 s 采样在网车辆计数积分）", "protocol"),
        _metric("time_weighted_mean_speed_ms", "primary", "higher", "sum(speed(v,t)*dt) / sum(dt)（非连接器样本，全网/控制区/路段分层）", "protocol"),
        _metric("mean_network_edge_travel_time_s", "primary", "lower", "observe_edges 的 timeExitVehicleTravelTimeList 时长和 / exit_road 出口数", "protocol"),
        _metric("queue_length", "proxy", "lower", "同一采样算法从 getAllVehiclesInfo 计算：停止车辆样本/位置排序，阈值冻结在 profile", "protocol"),
        _metric("stop_events", "proxy", "lower", "0.1 s 采样 speed < profile.stop_threshold_ms 的进入/持续停车事件计数", "protocol"),
        _metric("sampled_lane_changes", "proxy", None, "同 edge 相邻采样 laneId 变化的车辆计数（漏短时/连接器换道）", "protocol"),
        _metric("vsl_zone_impact", "proxy", None, "setRsuSpeedLimit 成功 + 几何控制区样本数/均速/超限占比；RSU 半径不是控制区", "protocol"),
        _metric("entry_wait_deferred", "rust_only", "lower", "deferred_total / 入口等待时间（Java 无 deferred 读面）", "rust_internal"),
        _metric("internal_queue", "rust_only", "lower", "Rust SimStats 内部 queue_stat（不跨引擎）", "rust_internal"),
        _metric("lc_start_counts", "rust_only", None, "Rust SimStats lc_start_* 换道开始计数（不等于采样换道）", "rust_internal"),
        _metric("vsl_latch", "rust_only", None, "Rust vsl_trace latched 状态与 apply/clear 诊断（Java 无对应读面）", "rust_internal"),
        _derived_metric(
            "zone_mean_speed_ms",
            "time_weighted_mean_speed_ms",
            "预注册 1.0 s 网格 ticks 11..{obs_end} step 10 的控制区非连接器样本均速 Σspeed/Σcounts"
            "（zone 谓词按 profile.network.vsl_zone）；与 dev_prestudy_v2.json 的 0.1 s 口径不同；不进入裁决",
        ),
    ]
    contract = {row["id"]: row for row in rows}
    if len(contract) != len(rows): raise ValueError("metric_contract 存在重复 id")
    return copy.deepcopy(contract)
def contract_formula(row: Mapping[str, Any], obs_end: int) -> str:
    """渲染一条契约公式：派生行替换 `{obs_end}`，其余原样返回。

    派生行的公式是模板（观测末 tick 随 profile 变化），代入只允许走这里——运行记录
    (`metrics._derived`) 与报告 (`report._contract_rows`) 调用同一函数，禁止各自 `.format`。
    """
    formula = str(row["formula"])
    return formula.format(obs_end=obs_end) if row.get("derived_from") else formula
@dataclass(frozen=True)
class DemandInput:
    """一条 carInput 需求定义的规范化视图。"""
    road: int; start_s: int; end_s: int; volume: int; target_road: int
@dataclass(frozen=True)
class VslZone:
    """VSL 几何控制区：整段路段 + 上游尾段（pos >= from_pos_m 为闭区间）。"""
    whole_roads: tuple[int, ...]
    upstream: tuple[tuple[int, float], ...]
    def in_zone(self, edge: int, pos: float) -> bool:
        """判断样本是否在控制区；连接器需调用方先按 isTransfer 排除（ADR-35）。"""
        if edge in self.whole_roads: return True
        return any(edge == road and pos >= from_pos for road, from_pos in self.upstream)
@dataclass(frozen=True)
class TimingProfile:
    """时序与观测窗口契约（窗口边界以整数 tick 表示，含首尾）。"""
    tick_s: float; activation_tick: int; control_start_s: float; max_sim_time_s: float
    total_ticks: int; preheat_s: float; window_s: float; window_count: int
    observation_start_tick: int; observation_end_tick: int
    windows_ticks: tuple[tuple[int, int], ...]
@dataclass(frozen=True)
class NetworkProfile:
    """单张路网的静态画像（canonical 指纹、拓扑、入口/出口、RSU 与控制区）。"""
    network_id: str; canonical_path: str; bytes: int
    sha256_wrapper: str; sha256_decoded: str
    entry_roads: tuple[int, ...]; exit_road: int; observe_edges: tuple[int, ...]
    demand_inputs: tuple[DemandInput, ...]
    rsu_id: str; rsu_radius_m: float; vsl_zone: VslZone
@dataclass(frozen=True)
class Arm:
    """一个固定限速对照臂。"""
    id: str; limit_kmh: float; reference: bool
@dataclass(frozen=True)
class RunsSpec:
    """运行矩阵的种子、重复与可选复现检查定义。"""
    rust_seeds: tuple[str, ...]; demand_seed: str; java_repeats: tuple[str, ...]
    cells: int; reproducibility: dict[str, Any]
@dataclass(frozen=True)
class ExperimentProfile:
    """单张路网的完整实验配置（网络/时序/臂/需求/运行/采样）。"""
    network: NetworkProfile; timing: TimingProfile; arms: tuple[Arm, ...]
    demands: tuple[dict[str, Any], ...]; runs: RunsSpec
    sample_dt: float; stop_threshold_ms: float; connector_filter: str
    demand_scaling_formula: str; censoring: dict[str, Any] | None
def _map(value: object, name: str) -> Mapping[str, Any]:
    if not isinstance(value, Mapping): raise ProfileError(f"{name} 必须为对象")
    return value
def _need(obj: Mapping[str, Any], key: str, label: str) -> Any:
    if key not in obj: raise ProfileError(f"缺少必需维度/字段 {label}")
    return obj[key]
def _int(value: object, name: str, minimum: int | None = None) -> int:
    if isinstance(value, bool) or not isinstance(value, int): raise ProfileError(f"{name} 必须为整数")
    if minimum is not None and value < minimum: raise ProfileError(f"{name} 必须 >= {minimum}")
    return value
def _num(value: object, name: str, minimum: float | None = None, positive: bool = False) -> float:
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(float(value)):
        raise ProfileError(f"{name} 必须为有限数值")
    number = float(value)
    if positive and number <= 0: raise ProfileError(f"{name} 必须 > 0")
    if minimum is not None and number < minimum: raise ProfileError(f"{name} 必须 >= {minimum}")
    return number
def _str(value: object, name: str) -> str:
    if not isinstance(value, str) or not value.strip(): raise ProfileError(f"{name} 必须为非空字符串")
    return value
def _hash(value: object, name: str) -> str:
    text = _str(value, name)
    if not _HEX64.match(text): raise ProfileError(f"{name} 必须为 64 位小写十六进制 SHA-256")
    return text
def _parse_network(data: Mapping[str, Any], network_id: str | None) -> NetworkProfile:
    """校验 network 维度并构建 NetworkProfile；缺失维度在消息中指出字段名。"""
    net = _map(_need(data, "network", "network"), "network")
    path = _str(_need(net, "canonical_path", "network.canonical_path"), "network.canonical_path")
    nbytes = _int(_need(net, "bytes", "network.bytes（wrapper 字节数）"), "network.bytes", 1)
    sha_w = _hash(_need(net, "sha256_file", "network.sha256_file"), "network.sha256_file")
    sha_d = _hash(_need(net, "sha256_decoded_xml", "network.sha256_decoded_xml"), "network.sha256_decoded_xml")
    topo = _map(_need(net, "topology", "network.topology"), "network.topology")
    routes = _need(topo, "routes", "network.topology.routes")
    if not isinstance(routes, list) or not routes: raise ProfileError("network.topology.routes 必须为非空列表")
    route_roads: list[int] = []
    for idx, route in enumerate(routes):
        prefix = f"network.topology.routes[{idx}]"
        rt = _map(route, prefix)
        road_i = _int(_need(rt, "road", f"{prefix}.road"), f"{prefix}.road", 0)
        _int(_need(rt, "lanes", f"{prefix}.lanes"), f"{prefix}.lanes", 1)
        _num(_need(rt, "length_m", f"{prefix}.length_m"), f"{prefix}.length_m", positive=True)
        if road_i in route_roads: raise ProfileError(f"{prefix} road={road_i} 重复")
        route_roads.append(road_i)
    raw_inputs = _need(net, "demand_inputs", "network.demand_inputs（入口 road 与 volume）")
    if not isinstance(raw_inputs, list) or not raw_inputs: raise ProfileError("network.demand_inputs（入口）必须为非空列表")
    demand_inputs: list[DemandInput] = []
    entry_roads: list[int] = []
    for idx, item in enumerate(raw_inputs):
        prefix = f"network.demand_inputs[{idx}]"
        row = _map(item, prefix)
        road = _int(_need(row, "road", f"{prefix}.road"), f"{prefix}.road", 0)
        start_s = _int(_need(row, "start_s", f"{prefix}.start_s"), f"{prefix}.start_s", 0)
        end_s = _int(_need(row, "end_s", f"{prefix}.end_s"), f"{prefix}.end_s", 0)
        volume = _int(_need(row, "volume", f"{prefix}.volume"), f"{prefix}.volume", 0)
        target = _int(_need(row, "target_road", f"{prefix}.target_road"), f"{prefix}.target_road", 0)
        if end_s < start_s: raise ProfileError(f"{prefix} end_s 不能小于 start_s")
        if road in entry_roads: raise ProfileError(f"{prefix} road={road} 重复")
        if road not in route_roads: raise ProfileError(f"{prefix} road={road} 不在 topology routes 中")
        if target not in route_roads: raise ProfileError(f"{prefix} target_road={target} 不在 topology routes 中")
        entry_roads.append(road)
        demand_inputs.append(DemandInput(road, start_s, end_s, volume, target))
    exit_road = _int(_need(net, "exit_road", "network.exit_road（出口路段）"), "network.exit_road", 0)
    if exit_road not in route_roads: raise ProfileError(f"network.exit_road={exit_road} 不在 topology routes 中")
    if exit_road in entry_roads: raise ProfileError(f"network.exit_road={exit_road} 不能同时是入口路段")
    observe_edges = tuple(sorted(route_roads))
    rsu = _map(_need(net, "rsu", "network.rsu（rsu_id / radius_m）"), "network.rsu")
    rsu_id = _str(_need(rsu, "id", "network.rsu.id"), "network.rsu.id")
    radius = _num(_need(rsu, "radius_m", "network.rsu.radius_m"), "network.rsu.radius_m", positive=True)
    zone_raw = _map(_need(net, "vsl_zone", "network.vsl_zone（控制区）"), "network.vsl_zone")
    whole_raw = _need(zone_raw, "whole_roads", "network.vsl_zone.whole_roads（控制区）")
    upstream_raw = _need(zone_raw, "upstream", "network.vsl_zone.upstream（控制区）")
    if not isinstance(whole_raw, list) or not isinstance(upstream_raw, list): raise ProfileError("network.vsl_zone whole_roads/upstream 必须为列表")
    whole_roads = tuple(_int(r, "network.vsl_zone.whole_roads[]", 0) for r in whole_raw)
    upstream: list[tuple[int, float]] = []
    for idx, item in enumerate(upstream_raw):
        prefix = f"network.vsl_zone.upstream[{idx}]"
        row = _map(item, prefix)
        road = _int(_need(row, "road", f"{prefix}.road"), f"{prefix}.road", 0)
        from_pos = _num(_need(row, "from_pos_m", f"{prefix}.from_pos_m"), f"{prefix}.from_pos_m", 0.0)
        upstream.append((road, from_pos))
    if not whole_roads and not upstream: raise ProfileError("network.vsl_zone 控制区不能为空")
    raw_id = network_id if network_id is not None else net.get("network_id", data.get("id"))
    return NetworkProfile(_str(raw_id, "network_id"), path, nbytes, sha_w, sha_d,
                          tuple(entry_roads), exit_road, observe_edges, tuple(demand_inputs),
                          rsu_id, radius, VslZone(whole_roads, tuple(upstream)))
def _parse_timing(raw: object) -> TimingProfile:
    """校验 timing 维度及窗口/tick 自洽性。"""
    if raw is None: raise ProfileError("缺少时序维度 timing（时序/观测窗）")
    t = _map(raw, "timing")
    tick_s = _num(_need(t, "tick_s", "timing.tick_s"), "timing.tick_s", positive=True)
    activation = _int(_need(t, "activation_tick", "timing.activation_tick"), "timing.activation_tick", 0)
    control = _num(_need(t, "control_start_s", "timing.control_start_s"), "timing.control_start_s", 0.0)
    max_s = _num(_need(t, "max_sim_time_s", "timing.max_sim_time_s"), "timing.max_sim_time_s", positive=True)
    total = _int(_need(t, "total_ticks", "timing.total_ticks"), "timing.total_ticks", 1)
    preheat = _num(_need(t, "preheat_s", "timing.preheat_s"), "timing.preheat_s", 0.0)
    window_s = _num(_need(t, "window_s", "timing.window_s"), "timing.window_s", positive=True)
    count = _int(_need(t, "window_count", "timing.window_count"), "timing.window_count", 1)
    obs = _map(_need(t, "observation_period", "timing.observation_period"), "timing.observation_period")
    start_t = _int(_need(obs, "start_tick", "timing.observation_period.start_tick"),
                   "timing.observation_period.start_tick", 1)
    end_t = _int(_need(obs, "end_tick", "timing.observation_period.end_tick"),
                 "timing.observation_period.end_tick", 1)
    raw_windows = _need(t, "windows_ticks", "timing.windows_ticks")
    if not isinstance(raw_windows, list) or not raw_windows: raise ProfileError("timing.windows_ticks 必须为非空列表")
    windows: list[tuple[int, int]] = []
    for idx, item in enumerate(raw_windows):
        if not isinstance(item, (list, tuple)) or len(item) != 2: raise ProfileError(f"timing.windows_ticks[{idx}] 必须为 [start,end]")
        w0 = _int(item[0], f"timing.windows_ticks[{idx}][0]", 1)
        w1 = _int(item[1], f"timing.windows_ticks[{idx}][1]", 1)
        if w0 > w1: raise ProfileError(f"timing.windows_ticks[{idx}] 起点大于终点")
        windows.append((w0, w1))
    if total != round(max_s / tick_s): raise ProfileError(f"timing.total_ticks={total} 与 round(max_sim_time_s/tick_s) 不一致")
    if not math.isclose(control, activation * tick_s, rel_tol=0.0, abs_tol=1e-9): raise ProfileError("timing.control_start_s 与 activation_tick * tick_s 不一致")
    if start_t > end_t: raise ProfileError("timing.observation_period.start_tick 不能大于 end_tick")
    if end_t > total: raise ProfileError("timing.observation_period.end_tick 超过 total_ticks")
    if len(windows) != count: raise ProfileError(f"timing.window_count={count} 与 windows_ticks 数量 {len(windows)} 不一致")
    if windows[0][0] != start_t or windows[-1][1] != end_t: raise ProfileError("timing.windows_ticks 未覆盖 observation_period 起止 tick")
    span = round(window_s / tick_s)
    for idx, (w0, w1) in enumerate(windows):
        if w1 - w0 + 1 != span: raise ProfileError(f"timing.windows_ticks[{idx}] 长度与 window_s/tick_s={span} 不一致")
        if idx and w0 != windows[idx - 1][1] + 1: raise ProfileError(f"timing.windows_ticks[{idx}] 与前一窗不连续")
    return TimingProfile(tick_s, activation, control, max_s, total, preheat, window_s,
                         count, start_t, end_t, tuple(windows))
def _parse_arms(raw: object) -> tuple[Arm, ...]:
    """校验 arms 列表与唯一 id。"""
    if raw is None: raise ProfileError("缺少实验臂维度 arms")
    if not isinstance(raw, list) or not raw: raise ProfileError("arms 必须为非空列表")
    arms: list[Arm] = []
    seen: set[str] = set()
    for idx, item in enumerate(raw):
        row = _map(item, f"arms[{idx}]")
        arm_id = _str(_need(row, "id", f"arms[{idx}].id"), f"arms[{idx}].id")
        if arm_id in seen: raise ProfileError(f"arms id 重复: {arm_id}")
        seen.add(arm_id)
        limit = _num(_need(row, "limit_kmh", f"arms[{idx}].limit_kmh"), f"arms[{idx}].limit_kmh", positive=True)
        reference = row.get("reference")
        if not isinstance(reference, bool): raise ProfileError(f"arms[{idx}].reference 必须为布尔值")
        arms.append(Arm(arm_id, limit, reference))
    return tuple(arms)
def _parse_demands(raw: object, entry_roads: tuple[int, ...]) -> tuple[dict[str, Any], ...]:
    """校验需求场景列表；保留原始字典副本并校验 pct 与 volumes 目标 road。"""
    if raw is None: raise ProfileError("缺少需求场景维度 demands")
    if not isinstance(raw, list) or not raw: raise ProfileError("demands 必须为非空列表")
    demands: list[dict[str, Any]] = []
    seen: set[str] = set()
    for idx, item in enumerate(raw):
        row = _map(item, f"demands[{idx}]")
        did = _str(_need(row, "id", f"demands[{idx}].id"), f"demands[{idx}].id")
        if did in seen: raise ProfileError(f"demands id 重复: {did}")
        seen.add(did)
        if "pct" not in row: raise ProfileError(f"demands[{idx}] 缺少 pct")
        _int(row["pct"], f"demands[{idx}].pct", 0)
        if "volumes" in row:
            if not isinstance(row["volumes"], Mapping):
                raise ProfileError(f"demands[{idx}].volumes 必须为映射")
            for key, value in row["volumes"].items():
                if isinstance(key, bool) or not (isinstance(key, int) or (isinstance(key, str) and key.isdigit())):
                    raise ProfileError(f"demands[{idx}].volumes key 必须为 road 整数")
                if int(key) not in entry_roads:
                    raise ProfileError(f"demands[{idx}].volumes 包含非入口 road={int(key)}")
                if isinstance(value, bool) or not isinstance(value, int) or value < 0:
                    raise ProfileError(f"demands[{idx}].volumes[{key!r}] 必须为非负整数")
        demands.append(copy.deepcopy(dict(row)))
    return tuple(demands)
def _parse_runs(raw: object, *, arm_count: int, demand_count: int) -> RunsSpec:
    """校验 runs 维度（种子、重复标签、cells 与可复现检查）。"""
    if raw is None: raise ProfileError("缺少运行维度 runs（种子/重复/cells）")
    runs = _map(raw, "runs")
    rust = _map(_need(runs, "rust", "runs.rust"), "runs.rust")
    seeds_raw = _need(rust, "seeds", "runs.rust.seeds")
    if not isinstance(seeds_raw, list) or not seeds_raw: raise ProfileError("runs.rust.seeds 必须为非空列表")
    seeds = tuple(_str(s, "runs.rust.seeds[]") for s in seeds_raw)
    if len(set(seeds)) != len(seeds): raise ProfileError("runs.rust.seeds 不能重复")
    demand_seed = _str(_need(rust, "demand_seed", "runs.rust.demand_seed"), "runs.rust.demand_seed")
    repro = _map(_need(rust, "reproducibility_check", "runs.rust.reproducibility_check"),
                 "runs.rust.reproducibility_check")
    java = _map(_need(runs, "java", "runs.java"), "runs.java")
    labels_raw = _need(java, "repeat_labels", "runs.java.repeat_labels")
    if not isinstance(labels_raw, list) or not labels_raw: raise ProfileError("runs.java.repeat_labels 必须为非空列表")
    labels = tuple(_str(s, "runs.java.repeat_labels[]") for s in labels_raw)
    if len(set(labels)) != len(labels): raise ProfileError("runs.java.repeat_labels 不能重复")
    cells = _int(_need(runs, "cells", "runs.cells"), "runs.cells", 1)
    if cells != arm_count * demand_count: raise ProfileError(f"runs.cells={cells} 与 arms×demands={arm_count * demand_count} 不一致")
    return RunsSpec(seeds, demand_seed, labels, cells, copy.deepcopy(dict(repro)))
def _observation_extras(
    data: Mapping[str, Any], timing: TimingProfile
) -> tuple[float, float, str, dict[str, Any] | None]:
    """读取采样/停车阈值/连接器过滤/删失配置；缺省值来自通用口径而非 ramp 数字。"""
    obs = data.get("observation")
    obs_map = obs if isinstance(obs, Mapping) else {}
    sample_raw = obs_map.get("sample_dt", data.get("sample_dt"))
    sample_dt = _num(timing.tick_s if sample_raw is None else sample_raw, "sample_dt", positive=True)
    if not math.isclose(sample_dt, timing.tick_s, rel_tol=0.0, abs_tol=1e-9):
        raise ProfileError(
            f"sample_dt={sample_dt} 必须等于 timing.tick_s={timing.tick_s}："
            "观察器与指标契约按每个仿真 tick 采样，不支持独立采样间隔"
        )
    stop_raw = obs_map.get("stop_threshold_ms", data.get("stop_threshold_ms"))
    stop = _num(_DEFAULT_STOP_THRESHOLD_MS if stop_raw is None else stop_raw, "stop_threshold_ms", 0.0)
    connector = _DEFAULT_CONNECTOR_FILTER
    metrics = data.get("metrics")
    if isinstance(metrics, Mapping) and isinstance(metrics.get("secondary"), list):
        for item in metrics["secondary"]:
            if isinstance(item, Mapping) and isinstance(item.get("sampling"), Mapping):
                value = item["sampling"].get("exclude_connectors")
                if isinstance(value, str) and value.strip():
                    connector = value
                    break
    censoring = data.get("censoring")
    if censoring is None: censoring = data.get("censoring_policy")
    if censoring is not None and not isinstance(censoring, Mapping): raise ProfileError("censoring 必须为对象或 null")
    return sample_dt, stop, connector, None if censoring is None else copy.deepcopy(dict(censoring))
def canonical_sha256(value: Any) -> str:
    """canonical JSON（sort_keys、无空白）的 SHA-256（实验跨模块共享口径）。"""
    encoded = json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def file_sha256(path: Path | str | None) -> str | None:
    """文件存在时流式返回小写十六进制 SHA-256，缺失返回 None（离线 runner 允许缺 exe/jar）。"""
    if path is None or not Path(path).is_file():
        return None
    digest = hashlib.sha256()
    with Path(path).open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def timing_payload(timing: TimingProfile) -> dict[str, Any]:
    """把 TimingProfile 转为记录/指纹共用的 timing 字典。"""
    return {
        "tick_s": timing.tick_s,
        "activation_tick": timing.activation_tick,
        "control_start_s": timing.control_start_s,
        "total_ticks": timing.total_ticks,
        "observation_start_tick": timing.observation_start_tick,
        "observation_end_tick": timing.observation_end_tick,
        "windows_ticks": [[int(a), int(b)] for a, b in timing.windows_ticks],
    }


def profile_payload(profile: ExperimentProfile) -> dict[str, Any]:
    """提取用于 profile 指纹的规范化字段（profile 唯一 owner）。"""
    return {
        "network": {
            "network_id": profile.network.network_id,
            "sha256_wrapper": profile.network.sha256_wrapper,
            "sha256_decoded": profile.network.sha256_decoded,
            "bytes": profile.network.bytes,
        },
        "timing": timing_payload(profile.timing),
        "arms": [{"id": a.id, "limit_kmh": a.limit_kmh, "reference": a.reference} for a in profile.arms],
        "demands": [dict(d) for d in profile.demands],
        "runs": {
            "rust_seeds": list(profile.runs.rust_seeds),
            "java_repeats": list(profile.runs.java_repeats),
            "cells": profile.runs.cells,
            "reproducibility": profile.runs.reproducibility,
        },
        "sample_dt": profile.sample_dt,
        "stop_threshold_ms": profile.stop_threshold_ms,
    }


def demand_end_policy(profile: ExperimentProfile, demand_id: str) -> str:
    """解析需求 end_policy：demand.end_policy > censoring.end_policy > 默认 require_empty。"""
    demand = next((d for d in profile.demands if str(d.get("id")) == demand_id), None)
    censoring = profile.censoring if isinstance(profile.censoring, Mapping) else {}
    policy = (demand or {}).get("end_policy") or censoring.get("end_policy") or "require_empty"
    return str(policy)


def _repo_root(repo_root: Path | None) -> Path:
    return Path(repo_root) if repo_root is not None else Path(__file__).resolve().parents[2]
def _verify_network(network: NetworkProfile, repo_root: Path | None) -> None:
    """校验 canonical 文件存在、wrapper 字节数/SHA-256 与解码 XML SHA-256。"""
    path = Path(network.canonical_path)
    if not path.is_absolute(): path = _repo_root(repo_root) / path
    if not path.is_file(): raise ProfileError(f"canonical 网络文件不存在: {path}")
    try:
        raw = path.read_bytes()
    except OSError as exc:
        raise ProfileError(f"无法读取 canonical 网络文件 {path}: {exc}") from exc
    if len(raw) != network.bytes: raise ProfileError(f"网络文件字节数不一致: 实际 {len(raw)}，预注册 {network.bytes}")
    if sha256_hex(raw) != network.sha256_wrapper: raise ProfileError(f"网络 wrapper SHA-256 不一致: 预注册 {network.sha256_wrapper}")
    try:
        decoded = decode_network_bytes(raw)
    except DemandError as exc:
        raise ProfileError(f"canonical 网络文件解码失败: {exc}") from exc
    if sha256_hex(decoded.encode("utf-8")) != network.sha256_decoded: raise ProfileError(f"网络解码 XML SHA-256 不一致: 预注册 {network.sha256_decoded}")
def profile_from_preregistration(
    data: dict, *, repo_root: Path | None = None, verify_network: bool = True,
    network_id: str | None = None,
) -> ExperimentProfile:
    """从预注册 JSON 校验并构建 profile；缺失入口/出口/控制区/时序/arms/demands/runs/哈希/拓扑抛 ProfileError。

    verify_network 为真时校验 canonical 文件存在、bytes、wrapper 与解码 XML SHA-256。
    """
    if not isinstance(data, Mapping): raise ProfileError("预注册数据必须为对象")
    network = _parse_network(data, network_id)
    timing = _parse_timing(data.get("timing"))
    arms = _parse_arms(data.get("arms"))
    demands = _parse_demands(data.get("demands"), network.entry_roads)
    runs = _parse_runs(data.get("runs"), arm_count=len(arms), demand_count=len(demands))
    scaling = _map(_need(data, "demand_scaling", "demand_scaling.formula"), "demand_scaling")
    formula = _str(_need(scaling, "formula", "demand_scaling.formula"), "demand_scaling.formula")
    sample_dt, stop, connector, censoring = _observation_extras(data, timing)
    if verify_network: _verify_network(network, repo_root)
    return ExperimentProfile(network, timing, arms, demands, runs, sample_dt, stop,
                             connector, formula, censoring)
def load_profile(
    network_id: str, *, repo_root: Path | None = None,
    preregistration_path: Path | None = None,
) -> ExperimentProfile:
    """按 network_id 加载预注册 profile（默认当前 v4；历史冻结版本用显式 preregistration_path）。

    仅 ramp_merging；highM 旧链不迁移，未知路网须先扩 schema。

    与 `--profile` 入口（`preregistration.load_preregistration`）同一条完整性口径：
    已登记预注册 id 先比对**外部冻结锚点**，篡改的文件在这条路径上同样被拒绝；
    默认路径也取自 `preregistration.PREREGISTRATION_REL`，不另写一份。
    """
    if not isinstance(network_id, str) or not network_id.strip():
        raise ProfileError("network_id 必须为非空字符串")
    if network_id != "ramp_merging":
        if network_id.lower() == "highm":
            raise ProfileError("highM 旧链（benchmarks/vsl）保持冻结，不迁移到新 profile；仅支持 ramp_merging")
        raise ProfileError(f"未知路网 {network_id!r}：须先扩展 profile schema 并登记预注册（当前仅支持"
                           " ramp_merging；highM 旧链不迁移到新 profile）")
    # 延迟导入：preregistration 在模块级依赖本模块（循环），调用期两边都已加载。
    from benchmarks.experiments.preregistration import PREREGISTRATION_REL, verify_prereg_anchor

    root = _repo_root(repo_root)
    path = Path(preregistration_path) if preregistration_path is not None else root / PREREGISTRATION_REL
    if not path.is_absolute(): path = root / path
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise ProfileError(f"无法读取预注册 JSON {path}: {exc}") from exc
    if not isinstance(data, dict):
        raise ProfileError("预注册 JSON 必须为对象")
    verify_prereg_anchor(data)
    return profile_from_preregistration(data, repo_root=root, verify_network=True, network_id=network_id)
