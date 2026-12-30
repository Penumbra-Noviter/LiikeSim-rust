"""跨引擎运行指标纯函数：主判定、采样代理与 Rust-only 诊断（仅标准库）。"""

from __future__ import annotations
import math
from collections.abc import Mapping, Sequence
from typing import Any, TypedDict
from .profile import ExperimentProfile, contract_formula, metric_contract

__all__ = [
    "GateInputsData",
    "LedgerData",
    "RunMetricsResult",
    "compute_run_metrics",
    "summarize_engine_samples",
]
_CONTRACT = metric_contract()
_RUST_ONLY = ("entry_wait_deferred", "internal_queue", "lc_start_counts", "vsl_latch")


class LedgerData(TypedDict):
    """单次运行的守恒账本（ledger/gate_inputs 的共同键集）。"""

    entered: int | None
    present_start: int | None
    exits: int | None
    exits_by_edge: dict[str, int | None]
    per_edge_exit_counts: dict[str, int | None]
    per_edge_exit_details: dict[str, dict[str, Any]]
    present_end: int | None
    remaining_end: int | None
    truncated: bool
    last_exit_tick: int | None
    per_window_exits: list[int] | None
    conservation_ok: bool
    conservation_detail: dict[str, Any]
    ledger_issues: list[str]
    exit_metric_ok: bool
    exit_metric_reason: str | None
    durations_finite_nonneg: bool
    durations_positive: bool
    duration_values_count: int
    duration_sum_s: float
    per_edge_duration_sum_s: dict[str, float | None]
    ticks_present: int
    ticks_expected: int
    complete: bool
    observation_duration_s: float


class GateInputsData(LedgerData):
    """门禁输入（ledger 键集 + 运行状态/时序/哨兵/限速标志）。"""

    status: str
    errors: list[str]
    limit_set_ok: bool
    time_checks_ok: bool
    sentinel_ok: bool
    reset_ticks: list[int]
    start_retry: dict[str, Any]
    timing_ok: bool
    timing_issues: list[str]


class RunMetricsResult(TypedDict):
    """compute_run_metrics 的返回契约（metrics/ledger/gate_inputs 三段）。"""

    run_id: str
    engine: str
    demand_id: str
    arm_id: str
    seed: str | None
    repeat: str | None
    demand_spec: dict[str, Any] | None
    metrics: dict[str, dict[str, Any]]
    ledger: LedgerData
    gate_inputs: GateInputsData


def _field(obj: Any, name: str, default: Any = None) -> Any:
    """读取 dict 键或对象属性，缺失返回 default。"""
    return obj.get(name, default) if isinstance(obj, Mapping) else getattr(obj, name, default)


def _finite(value: Any) -> bool:
    """非布尔有限数值判断。"""
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(float(value))


def _entry(mid: str, value: Any, status: str = "ok", reason: str | None = None, **extra: Any) -> dict[str, Any]:
    """按 metric_contract 构造指标条目（类别/公式/来源 + 可选原因与明细）。"""
    row = _CONTRACT[mid]
    out = {
        "id": mid,
        "category": row["category"],
        "value": value,
        "status": status,
        "formula": row["formula"],
        "source": row["source"],
    }
    if reason:
        out["reason"] = reason
    out.update(extra)
    return out


def _derived(
    base: str, mid: str, value: Any, status: str = "ok", reason: str | None = None,
    obs_end: int = 0, **extra: Any
) -> dict[str, Any]:
    """由契约指标分层导出的条目：类别/公式/来源取该派生指标自己的契约行（缺省沿用 base）。

    旧实现固定继承 base 的 `primary` 类别与 base 公式：运行记录里 `zone_mean_speed_ms`
    被标成 primary、公式还描述的是 0.1 s 全样本口径，而报告契约行同时把它标成 secondary——
    同一指标两份元数据。现在契约表是唯一来源。
    """
    own = _CONTRACT.get(mid)
    row = own or _CONTRACT[base]
    out = {
        "id": mid,
        "category": row["category"],
        "contract_id": row.get("derived_from", base),
        "value": value,
        "status": status,
        "formula": (
            contract_formula(row, obs_end)
            if own
            else f"由 {base} 分层导出：" + row["formula"]
        ),
        "source": row["source"],
    }
    if reason:
        out["reason"] = reason
    out.update(extra)
    return out


def summarize_engine_samples(values: Sequence[float]) -> dict[str, Any]:
    """引擎内样本统计：n、mean=Σx/n、sd=sqrt(Σ(x-mean)^2/(n-1))（ddof=1，n<2 为 None）、min/max。
    NaN/inf/非数值任一出现即 valid=False 且统计量全 None（不静默剔除）；n=0 时 valid=True 但均为 None。
    """
    try:
        items = list(values)
    except TypeError:
        return {"valid": False, "n": 0, "mean": None, "sd": None, "min": None, "max": None, "reason": "values 不是序列"}
    if any(not _finite(x) for x in items):
        return {
            "valid": False,
            "n": len(items),
            "mean": None,
            "sd": None,
            "min": None,
            "max": None,
            "reason": "样本含非有限值或非数值",
        }
    nums = [float(x) for x in items]
    n = len(nums)
    if n == 0:
        return {"valid": True, "n": 0, "mean": None, "sd": None, "min": None, "max": None}
    mean = sum(nums) / n
    sd = math.sqrt(sum((x - mean) ** 2 for x in nums) / (n - 1)) if n >= 2 else None
    return {"valid": True, "n": n, "mean": mean, "sd": sd, "min": min(nums), "max": max(nums)}


def _timing_issues(record_timing: Any, profile: ExperimentProfile) -> list[str]:
    """比对 record.timing 与 profile 的 tick_s/activation/total_ticks/observation/windows。"""
    if not isinstance(record_timing, Mapping):
        return ["record.timing 缺失或非对象"]
    t = profile.timing
    issues: list[str] = []
    for key, exp in (("tick_s", float(t.tick_s)), ("control_start_s", float(t.control_start_s))):
        val = record_timing.get(key)
        if not _finite(val) or abs(float(val) - exp) > 1e-9:
            issues.append(f"timing.{key} 实际 {val!r} 期望 {exp!r}")
    for key, exp in (
        ("activation_tick", int(t.activation_tick)),
        ("total_ticks", int(t.total_ticks)),
        ("observation_start_tick", int(t.observation_start_tick)),
        ("observation_end_tick", int(t.observation_end_tick)),
    ):
        val = record_timing.get(key)
        if isinstance(val, bool) or not isinstance(val, int) or val != exp:
            issues.append(f"timing.{key} 实际 {val!r} 期望 {exp!r}")
    raw = record_timing.get("windows_ticks")
    expected = [[int(a), int(b)] for a, b in t.windows_ticks]
    windows = None
    if isinstance(raw, (list, tuple)) and all(
        isinstance(w, (list, tuple)) and len(w) == 2 and all(isinstance(x, int) and not isinstance(x, bool) for x in w)
        for w in raw
    ):
        windows = [[int(w[0]), int(w[1])] for w in raw]
    if windows != expected:
        issues.append(f"timing.windows_ticks 实际 {raw!r} 期望 {expected!r}")
    return issues


def _is_transfer(vehicle: Mapping[str, Any]) -> bool:
    """读取连接器标记（兼容 is_transfer/isTransfer 与 0/1/true 字符串）。"""
    raw = vehicle.get("is_transfer", vehicle.get("isTransfer", False))
    return raw.strip().lower() in ("1", "true", "yes") if isinstance(raw, str) else bool(raw)


def _parse_exit_lists(
    exit_lists: Any, edges: Sequence[int], tick_s: float, obs_start: int, obs_end: int
) -> tuple[dict[str, dict[str, Any]], dict[str, list[int]], list[float]]:
    """解析每反射出口时间桶：tick=round(float(key)/tick_s)，仅保留观测期 [obs_start,obs_end]。
    键无法解析/非有限/负时间或 tick<0、值列表非法/非有限/负值 ⇒ 该路段 ok=False 且指标不可用; （不静默丢弃）；返回 (per_edge_details, per_edge_ticks, 观测期时长列表)。
    """
    details: dict[str, dict[str, Any]] = {}
    ticks: dict[str, list[int]] = {}
    durations: list[float] = []
    src = exit_lists if isinstance(exit_lists, Mapping) else {}
    for edge in edges:
        key = str(edge)
        raw = src.get(key, src.get(edge))
        detail: dict[str, Any] = {
            "ok": False,
            "reason": None,
            "exits": None,
            "duration_sum_s": None,
            "buckets_in_observation": None,
        }
        if not isinstance(raw, Mapping):
            detail["reason"] = f"路段 {edge} 缺少出口时间列表或结构非法"
            details[key] = detail
            ticks[key] = []
            continue
        bad = None
        count = 0
        total = 0.0
        nb = 0
        edge_ticks: list[int] = []
        for bucket, values in raw.items():
            try:
                t_sec = float(bucket)
            except (TypeError, ValueError):
                bad = f"路段 {edge} 时间桶键无法解析: {bucket!r}"
                break
            if not math.isfinite(t_sec) or t_sec < 0:
                bad = f"路段 {edge} 时间桶键非有限或为负: {bucket!r}"
                break
            tick = round(t_sec / tick_s)
            if tick < 0:
                bad = f"路段 {edge} 时间桶映射到负 tick: {bucket!r}"
                break
            if not isinstance(values, list) or any(not _finite(v) or float(v) < 0 for v in values):
                bad = f"路段 {edge} 时间桶 {bucket!r} 含非有限/负值/非列表时长"
                break
            if not (obs_start <= tick <= obs_end):
                continue
            nb += 1
            for value in values:
                num = float(value)
                total += num
                durations.append(num)
                edge_ticks.append(int(tick))
                count += 1
        if bad is not None:
            detail["reason"] = bad
            details[key] = detail
            ticks[key] = []
            continue
        detail.update({"ok": True, "exits": count, "duration_sum_s": total, "buckets_in_observation": nb})
        details[key] = detail
        ticks[key] = edge_ticks
    return details, ticks, durations


def compute_run_metrics(record: Any, profile: ExperimentProfile, *, demand_spec: dict | None = None) -> RunMetricsResult:
    """计算单次运行全部指标、守恒账本与门禁输入（纯函数，不读文件/不联网）。
    观测期 [observation_start_tick, observation_end_tick]；时间桶 tick=round(t/tick_s)；速度/车道/; 排队/换道统计排除 is_transfer=True 连接器样本；非有限速度/位置使指标 unavailable 不静默平均；; 分母为 0 返回 None。主指标 mean_network_edge_travel_time_s = observe_edges 观测期时长和 ÷; exit_road 出口数（缺路段/坏桶/出口数 0 ⇒ None）；mean_vehicles_in_network = 观测期每 tick 在网; 车辆数算术均值（=车秒/观测时长，缺 tick 时 unavailable 并记 ticks_present/ticks_expected）。; 守恒 entered+present_start == exits+present_end；缺车/多车/重现 ID/非有限或负值使守恒失败。采样代理：; queue_length = 观测样本逐 tick 非连接器 speed < profile.stop_threshold_ms 的停止样本数均值（逐边另报; mean/max；不读 Rust queue_stat）；stop_events = 每车相邻样本进入停止的事件数与停止样本时长合计；; sampled_lane_changes = 同车相邻样本同 edge 且 lane 不同计数（漏短时/连接器换道）；vsl_zone_impact =; 控制区样本数/均速/超限占比（speed > arm.limit_kmh/3.6）与区外样本/均速、按边分层；连接器样本均排除。
    `zone_mean_speed_ms` 按预注册 1.0 s 网格 ticks 11..observation_end_tick step 10（tick % 10 == 1；v2 为
    11..1801、v3 为 11..2401）计算控制区非连接器样本均速（与 v2/v3 冻结公式一致；dev_prestudy_v2 的 0.1s
    口径不同）；`time_weighted_mean_speed_ms` 仍为 0.1 s 全样本/车时分层的 network/by_zone/by_edge。仅当
    profile 观测期完全不覆盖 11..observation_end_tick 网格 tick 的短合成 fixture 时回退全观测样本以保持测试可用。
    """
    timing = profile.timing
    tick_s = float(timing.tick_s)
    obs_start, obs_end = int(timing.observation_start_tick), int(timing.observation_end_tick)
    engine = str(_field(record, "engine", "") or "")
    demand_id = str(_field(record, "demand_id", "") or "")
    arm_id = str(_field(record, "arm_id", "") or "")
    seed = _field(record, "seed")
    repeat = _field(record, "repeat")
    raw_samples = _field(record, "samples", []) or []
    issues: list[str] = []
    samples: list[dict[str, Any]] = []
    seen_ticks: set[int] = set()
    if not isinstance(raw_samples, list):
        issues.append("samples 不是列表")
        raw_samples = []
    for idx, item in enumerate(raw_samples):
        if not isinstance(item, Mapping):
            issues.append(f"样本 #{idx} 结构非法")
            continue
        tick = item.get("tick")
        if isinstance(tick, float) and math.isfinite(tick) and tick.is_integer():
            tick = int(tick)
        if isinstance(tick, bool) or not isinstance(tick, int):
            issues.append(f"样本 #{idx} tick 非法: {tick!r}")
            continue
        if not (obs_start <= tick <= obs_end):
            continue
        if tick in seen_ticks:
            issues.append(f"tick {tick} 重复样本")
            continue
        seen_ticks.add(tick)
        vehicles = item.get("vehicles")
        if not isinstance(vehicles, Mapping):
            issues.append(f"tick {tick} vehicles 非映射")
            continue
        samples.append({"tick": tick, "vehicles": vehicles})
    samples.sort(key=lambda s: s["tick"])
    sample_ticks = [s["tick"] for s in samples]
    ticks_present, ticks_expected = len(samples), obs_end - obs_start + 1
    complete = sample_ticks == list(range(obs_start, obs_end + 1))
    presences: list[set[str]] = []
    for sm in samples:
        ids: set[str] = set()
        for vid, vehicle in sm["vehicles"].items():
            if not isinstance(vid, str) or not isinstance(vehicle, Mapping):
                issues.append(f"tick {sm['tick']} 车辆条目非法: {vid!r}")
                continue
            ids.add(vid)
        presences.append(ids)
    ever: set[str] = set()
    prev_ids: set[str] = set()
    for tick, ids in zip(sample_ticks, presences):
        for vid in sorted(ids):
            if vid in ever and vid not in prev_ids:
                issues.append(f"tick {tick} 车辆 ID 重复出现（曾离网后重现）: {vid}")
        ever |= ids
        prev_ids = ids
    samples_exist = bool(samples)
    present_start = len(presences[0]) if samples_exist else None
    present_end = len(presences[-1]) if samples_exist else None
    entered = len(set().union(*presences) - presences[0]) if samples_exist else None
    ledger_ok = samples_exist and not issues
    truncated = bool(present_end and present_end > 0)
    observe_edges = tuple(int(e) for e in profile.network.observe_edges)
    exit_road = int(profile.network.exit_road)
    details, edge_ticks, all_durations = _parse_exit_lists(
        _field(record, "edge_exit_lists", {}) or {}, observe_edges, tick_s, obs_start, obs_end
    )
    per_edge_counts = {k: (d["exits"] if d["ok"] else None) for k, d in details.items()}
    per_edge_sums = {k: (d["duration_sum_s"] if d["ok"] else None) for k, d in details.items()}
    exit_detail = details.get(str(exit_road), {"ok": False, "reason": "缺少出口路段"})
    exit_ok = bool(exit_detail.get("ok"))
    exits = exit_detail.get("exits") if exit_ok else None
    exit_reason = None if exit_ok else str(exit_detail.get("reason"))
    exit_ticks = edge_ticks.get(str(exit_road), []) if exit_ok else []
    last_exit_tick = max(exit_ticks) if exit_ticks else None
    windows = [(int(a), int(b)) for a, b in timing.windows_ticks]
    per_window = [sum(1 for t in exit_ticks if a <= t <= b) for a, b in windows] if exit_ok else None
    edges_ok = all(d.get("ok") for d in details.values())
    durations = all_durations if edges_ok else []
    durations_finite = edges_ok and all(_finite(v) and float(v) >= 0 for v in durations)
    durations_positive = bool(durations) and all(float(v) > 0 for v in durations)
    if ledger_ok and exit_ok:
        sampled_entries = int(present_start) + int(entered)
        protocol_total = int(exits) + int(present_end)
        conservation_ok = sampled_entries == protocol_total
        conservation_detail = {
            "sampled_entries": sampled_entries,
            "protocol_total": protocol_total,
            "diff": protocol_total - sampled_entries,
            "reason": None,
        }
    else:
        conservation_ok = False
        reasons = (
            ([] if samples_exist else ["无观测样本"])
            + list(issues)
            + ([] if exit_ok else [exit_reason or "出口列表不可用"])
        )
        conservation_detail = {
            "sampled_entries": (int(present_start) + int(entered))
            if samples_exist and entered is not None and present_start is not None
            else None,
            "protocol_total": (int(exits) + int(present_end)) if exit_ok and present_end is not None else None,
            "diff": None,
            "reason": "; ".join(dict.fromkeys(reasons)),
        }
    timing_issues = _timing_issues(_field(record, "timing", {}) or {}, profile)
    per_sample: list[list[dict[str, Any]]] = []
    observed = 0
    invalid = 0
    for sm in samples:
        group: list[dict[str, Any]] = []
        for vid, vehicle in sm["vehicles"].items():
            if not isinstance(vid, str) or not isinstance(vehicle, Mapping) or _is_transfer(vehicle):
                continue
            edge, lane, speed, pos = (
                vehicle.get("edge"),
                vehicle.get("lane"),
                vehicle.get("speed"),
                vehicle.get("position"),
            )
            if (
                isinstance(edge, bool)
                or not isinstance(edge, int)
                or isinstance(lane, bool)
                or not isinstance(lane, int)
                or not _finite(speed)
                or not _finite(pos)
                or float(speed) < 0
                or float(pos) < 0
            ):
                invalid += 1
                continue
            observed += 1
            group.append(
                {
                    "vid": vid,
                    "tick": sm["tick"],
                    "edge": edge,
                    "lane": lane,
                    "speed": float(speed),
                    "position": float(pos),
                }
            )
        per_sample.append(group)
    invalid_stats = invalid > 0
    stats_ok = samples_exist and not invalid_stats and observed > 0
    stats_reason = (
        None
        if stats_ok
        else "无观测样本"
        if not samples_exist
        else "含非有限/负值车辆样本"
        if invalid_stats
        else "无有效非连接器车辆样本"
    )

    def _mean(items: list[dict[str, Any]]) -> float | None:
        """车时加权均速 sum(speed*dt)/sum(dt)，等 dt=tick_s。"""
        return None if not items else sum(i["speed"] * tick_s for i in items) / (len(items) * tick_s)

    all_obs = [v for g in per_sample for v in g]
    zone_items = [v for v in all_obs if profile.network.vsl_zone.in_zone(v["edge"], v["position"])]
    edge_items = {str(e): [v for v in all_obs if v["edge"] == e] for e in observe_edges}
    network_speed = _mean(all_obs) if stats_ok else None
    zone_speed = _mean(zone_items) if stats_ok else None
    edge_speeds = {k: (_mean(v) if stats_ok else None) for k, v in edge_items.items()}
    grid_ticks = set(range(11, obs_end + 1, 10))
    grid_applied = any(obs_start <= t <= obs_end for t in grid_ticks)
    zone_grid_items = [v for v in zone_items if v["tick"] in grid_ticks] if grid_applied else zone_items
    zone_grid_speed = _mean(zone_grid_items) if stats_ok else None
    m: dict[str, dict[str, Any]] = {}
    m["vehicle_injection_count"] = _entry(
        "vehicle_injection_count",
        entered,
        "ok" if samples_exist and not issues else "unavailable",
        None if samples_exist and not issues else ("无观测样本" if not samples_exist else "; ".join(issues)),
        present_start=present_start,
        entered=entered,
    )
    m["vehicle_exit_count"] = _entry(
        "vehicle_exit_count",
        exits,
        "ok" if exit_ok else "unavailable",
        exit_reason,
        exit_road=exit_road,
        last_exit_tick=last_exit_tick,
        per_window_exits=per_window,
    )
    m["vehicle_conservation"] = _entry(
        "vehicle_conservation",
        conservation_ok,
        "ok" if ledger_ok and exit_ok else "unavailable",
        conservation_detail["reason"],
        detail=conservation_detail,
    )
    counts = [len(ids) for ids in presences]
    mean_vehicles = (sum(counts) / ticks_expected) if complete and counts else None
    m["mean_vehicles_in_network"] = _entry(
        "mean_vehicles_in_network",
        mean_vehicles,
        "ok" if mean_vehicles is not None else "unavailable",
        None if mean_vehicles is not None else ("无观测样本" if not samples_exist else "观测样本不完整"),
        ticks_present=ticks_present,
        ticks_expected=ticks_expected,
        complete=complete,
        vehicle_seconds=sum(counts) * tick_s,
        observation_duration_s=ticks_expected * tick_s,
    )
    m["time_weighted_mean_speed_ms"] = _entry(
        "time_weighted_mean_speed_ms",
        network_speed,
        "ok" if network_speed is not None else "unavailable",
        stats_reason,
        network=network_speed,
        by_zone=zone_speed,
        by_edge=edge_speeds,
        by_zone_samples=len(zone_items) if stats_ok else 0,
        by_edge_samples={k: len(v) for k, v in edge_items.items()},
        samples=observed,
        invalid_samples=invalid,
    )
    m["zone_mean_speed_ms"] = _derived(
        "time_weighted_mean_speed_ms",
        "zone_mean_speed_ms",
        zone_grid_speed,
        "ok" if zone_grid_speed is not None else "unavailable",
        stats_reason or ("控制区 1.0 s 网格样本数为 0" if zone_grid_speed is None else None),
        obs_end=obs_end,
        zone_samples=len(zone_grid_items) if stats_ok else 0,
        grid_ticks=f"11..{obs_end} step 10",
        grid_applied=grid_applied,
        all_sample_zone_samples=len(zone_items) if stats_ok else 0,
        samples=observed,
    )
    if not edges_ok:
        travel, travel_reason = (
            None,
            "路段出口列表不可用: "
            + "; ".join(f"{k}: {d.get('reason')}" for k, d in details.items() if not d.get("ok")),
        )
    elif exits is None or exits <= 0:
        travel, travel_reason = None, "出口数为 0 或不可用"
    else:
        total = sum(float(d["duration_sum_s"]) for d in details.values() if d["ok"])
        travel, travel_reason = (total / exits, None) if _finite(total) else (None, "时长和非有限")
    m["mean_network_edge_travel_time_s"] = _entry(
        "mean_network_edge_travel_time_s",
        travel,
        "ok" if travel is not None else "unavailable",
        travel_reason,
        exit_count=exits,
        by_edge=per_edge_sums,
        by_edge_exits=per_edge_counts,
    )
    threshold = float(profile.stop_threshold_ms)
    proxy_bad = (not samples_exist) or invalid_stats
    proxy_reason = None if not proxy_bad else ("无观测样本" if not samples_exist else "含非有限/负值车辆样本")
    network_stopped = [sum(1 for v in g if v["speed"] < threshold) for g in per_sample]
    queue_val = (sum(network_stopped) / ticks_present) if not proxy_bad and ticks_present else None
    queue_edges = {}
    for e in observe_edges:
        c = [sum(1 for v in g if v["edge"] == e and v["speed"] < threshold) for g in per_sample]
        queue_edges[str(e)] = {
            "mean": None if proxy_bad or not c else sum(c) / ticks_present,
            "max": None if proxy_bad or not c else max(c),
            "samples": len(c),
        }
    m["queue_length"] = _entry(
        "queue_length",
        queue_val,
        "ok" if queue_val is not None else "unavailable",
        proxy_reason,
        threshold_ms=threshold,
        ticks_present=ticks_present,
        network_max=max(network_stopped) if network_stopped else 0,
        by_edge=queue_edges,
    )
    events = 0
    stop_duration = 0.0
    event_vehicles: set[str] = set()
    prev_states: dict[str, bool] = {}
    for g in per_sample:
        current = {v["vid"]: v["speed"] < threshold for v in g}
        for v in g:
            if current[v["vid"]]:
                stop_duration += tick_s
                if prev_states.get(v["vid"]) is not True:
                    events += 1
                    event_vehicles.add(v["vid"])
        prev_states = current
    m["stop_events"] = _entry(
        "stop_events",
        events if not proxy_bad else None,
        "ok" if not proxy_bad else "unavailable",
        proxy_reason,
        threshold_ms=threshold,
        total_stop_duration_s=stop_duration,
        stopped_samples=sum(network_stopped),
        vehicles_with_events=len(event_vehicles),
    )
    lane_changes = 0
    lane_pairs = 0
    prev_map: dict[str, tuple[int, int]] = {}
    for g in per_sample:
        current_map = {v["vid"]: (v["edge"], v["lane"]) for v in g}
        if not proxy_bad:
            for vid, (edge, lane) in current_map.items():
                prev = prev_map.get(vid)
                if prev is not None:
                    lane_pairs += 1
                    if prev[0] == edge and prev[1] != lane:
                        lane_changes += 1
        prev_map = current_map
    m["sampled_lane_changes"] = _entry(
        "sampled_lane_changes",
        lane_changes if not proxy_bad else None,
        "ok" if not proxy_bad else "unavailable",
        proxy_reason,
        observed_adjacent_pairs=lane_pairs,
        note="仅同车相邻采样同 edge 且 lane 不同；漏短时/连接器换道",
    )
    arm_limit = next((float(a.limit_kmh) for a in profile.arms if a.id == arm_id), None)
    vsl_value = None
    if samples_exist and not invalid_stats:
        zone_ids = {id(v) for v in zone_items}
        outside = [v for v in all_obs if id(v) not in zone_ids]
        limit_thr = arm_limit / 3.6 if arm_limit is not None and arm_limit > 0 else None
        over = sum(1 for v in zone_items if v["speed"] > limit_thr) if limit_thr is not None and zone_items else 0
        by_edge_zone = {}
        for e in observe_edges:
            items = edge_items[str(e)]
            inz = [v for v in items if profile.network.vsl_zone.in_zone(v["edge"], v["position"])]
            by_edge_zone[str(e)] = {
                "samples": len(items),
                "zone_samples": len(inz),
                "mean_speed_ms": _mean(items),
                "zone_mean_speed_ms": _mean(inz),
                "outside_samples": len(items) - len(inz),
            }
        vsl_value = {
            "zone_samples": len(zone_items),
            "zone_mean_speed_ms": _mean(zone_items),
            "over_limit_fraction": (over / len(zone_items)) if limit_thr is not None and zone_items else None,
            "zone_over_limit_count": over if limit_thr is not None else None,
            "limit_kmh": arm_limit,
            "outside_samples": len(outside),
            "outside_mean_speed_ms": _mean(outside),
            "by_edge": by_edge_zone,
        }
    m["vsl_zone_impact"] = _entry(
        "vsl_zone_impact",
        vsl_value,
        "ok" if vsl_value is not None else "unavailable",
        None if vsl_value is not None else proxy_reason,
        arm_id=arm_id,
        limit_kmh=arm_limit,
        note="控制区按 profile.network.vsl_zone 几何谓词；RSU 半径不是控制区",
    )
    for mid in _RUST_ONLY:
        m[mid] = _entry(mid, None, "not_applicable", "Rust-only 诊断，不进入跨引擎比较")
    ledger: LedgerData = {
        "entered": entered,
        "present_start": present_start,
        "exits": exits,
        "exits_by_edge": per_edge_counts,
        "per_edge_exit_counts": per_edge_counts,
        "per_edge_exit_details": details,
        "present_end": present_end,
        "remaining_end": present_end,
        "truncated": truncated,
        "last_exit_tick": last_exit_tick,
        "per_window_exits": per_window,
        "conservation_ok": conservation_ok,
        "conservation_detail": conservation_detail,
        "ledger_issues": list(issues),
        "exit_metric_ok": exit_ok,
        "exit_metric_reason": exit_reason,
        "durations_finite_nonneg": durations_finite,
        "durations_positive": durations_positive,
        "duration_values_count": len(durations),
        "duration_sum_s": sum(durations) if durations else 0.0,
        "per_edge_duration_sum_s": per_edge_sums,
        "ticks_present": ticks_present,
        "ticks_expected": ticks_expected,
        "complete": complete,
        "observation_duration_s": ticks_expected * tick_s,
    }
    gi: GateInputsData = dict(ledger)  # type: ignore[assignment] - 动态扩展键集，与 GateInputsData 对应
    gi.update(
        {
            "status": str(_field(record, "status", "failed") or "failed"),
            "errors": list(_field(record, "errors", []) or []),
            "limit_set_ok": bool(_field(record, "limit_set_ok", False)),
            "time_checks_ok": bool(_field(record, "time_checks_ok", False)),
            "sentinel_ok": bool(_field(record, "sentinel_ok", False)),
            "reset_ticks": list(_field(record, "reset_ticks", []) or []),
            "start_retry": dict(_field(record, "start_retry", {}) or {})
            if isinstance(_field(record, "start_retry", {}), Mapping)
            else {},
            "timing_ok": not timing_issues,
            "timing_issues": timing_issues,
        }
    )
    return {
        "run_id": str(_field(record, "run_id", "") or ""),
        "engine": engine,
        "demand_id": demand_id,
        "arm_id": arm_id,
        "seed": seed,
        "repeat": repeat,
        "demand_spec": dict(demand_spec) if isinstance(demand_spec, Mapping) else None,
        "metrics": m,
        "ledger": ledger,
        "gate_inputs": gi,
    }
