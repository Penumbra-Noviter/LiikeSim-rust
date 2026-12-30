"""跨引擎指标分析：G1–G8 门禁、效应判定、需求分类、效应表与总体判定（纯函数）。"""

from __future__ import annotations
import json, math
from collections.abc import Mapping, Sequence
from typing import Any
from .metrics import compute_run_metrics
from .preregistration import verify_prereg_anchor
from .profile import (
    ExperimentProfile,
    ProfileError,
    canonical_sha256 as _canonical_sha256,
    demand_end_policy,
    metric_contract,
)

__all__ = [
    "analyze_matrix",
    "classify_demand",
    "compute_effect_table",
    "evaluate_gates",
    "java_effect_resolved",
    "overall_verdict",
    "pair_relation",
    "rust_effect_resolved",
    "welch_ci",
    "welch_ci_95",
]
_CONTRACT = metric_contract()
_PRIMARY_IDS = tuple(k for k, v in _CONTRACT.items() if v["category"] == "primary")
_SCOPES = {
    "G1": "global",
    "G2": "per_demand",
    "G3": "per_run",
    "G4": "per_run",
    "G5": "per_demand",
    "G6": "global",
    "G7": "global",
    "G8": "global",
}
_BOUNDARIES = [
    "supported 仅表示 D_valid 需求上三档固定限速的方向与排序在两引擎一致；不表示数值等价、精度达标或 7 项轨迹验收",
    "绝对误差（AE/Δ/相对 AE）只作描述性报告，不进入通过/不通过判定",
    "采样代理指标不参与裁决；Rust-only 诊断不进入跨引擎比较或差值表",
    "不因任何判定结果重调默认标定参数（调参须另立 ADR 并由用户授权）",
]


def _f(obj: Any, key: str, default: Any = None) -> Any:
    """读取 dict 键或对象属性，缺失返回 default。"""
    return obj.get(key, default) if isinstance(obj, Mapping) else getattr(obj, key, default)


def _finite(value: Any) -> bool:
    """非布尔有限数值判断。"""
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(float(value))


def _valid_hash(value: Any) -> bool:
    """64 位小写十六进制 SHA-256 判断。"""
    return isinstance(value, str) and len(value) == 64 and all(c in "0123456789abcdef" for c in value)


def _nonneg_int(value: Any) -> bool:
    """非布尔非负整数判断。"""
    return isinstance(value, int) and not isinstance(value, bool) and value >= 0


def _primary_demand_ids(profile: ExperimentProfile) -> list[str]:
    """主需求：v2 primary=True；否则 v1 original_wrapper_bytes=True；再否则首个需求。"""
    demands = list(profile.demands)
    explicit = [str(d.get("id")) for d in demands if d.get("primary") is True]
    if explicit:
        return explicit
    v1 = [str(d.get("id")) for d in demands if d.get("original_wrapper_bytes") is True]
    return v1 or ([str(demands[0].get("id"))] if demands else [])


def _is_rerun(run: Any) -> bool:
    """识别 G7 复跑：显式 rerun/is_rerun 布尔或 kind/phase/role/repeat 标记。"""
    for key in ("rerun", "is_rerun"):
        if isinstance(_f(run, key, None), bool):
            return bool(_f(run, key, False))
    for key in ("kind", "phase", "role", "repeat"):
        val = _f(run, key, None)
        if isinstance(val, str) and val.strip().lower() in ("rerun", "repro", "reproducibility", "g7", "extra"):
            return True
    return False


def _first(run: Any, rec: Any, key: str, default: Any = None) -> Any:
    """优先 run 顶层字段，其次 record 字段。"""
    val = _f(run, key, None)
    return val if val is not None else (_f(rec, key, default) if rec is not None else default)


def _normalize_runs(runs: Any, profile: ExperimentProfile) -> list[dict[str, Any]]:
    """把异构运行条目规范化为统一结构（必要时用 compute_run_metrics 补算指标）。"""
    demand_map = {str(d.get("id")): d for d in profile.demands}
    raw_list = list(runs) if isinstance(runs, (list, tuple)) else []
    out = []
    for idx, run in enumerate(raw_list):
        rec, cell = _f(run, "record", None), _f(run, "cell", None)
        did, aid = _f(run, "demand_id", None), _f(run, "arm_id", None)
        if isinstance(cell, (list, tuple)) and len(cell) == 2:
            did = cell[0] if did is None else did
            aid = cell[1] if aid is None else aid
        did = str((did if did is not None else _first(run, rec, "demand_id", "")) or "")
        aid = str((aid if aid is not None else _first(run, rec, "arm_id", "")) or "")
        engine = str(_first(run, rec, "engine", "") or "").strip().lower()
        seed_raw, repeat_raw = _first(run, rec, "seed", None), _first(run, rec, "repeat", None)
        seed = None if seed_raw is None else str(seed_raw)
        repeat = None if repeat_raw is None else str(repeat_raw)
        mr = _f(run, "metrics_result", None)
        metrics_result = dict(mr) if isinstance(mr, Mapping) else None
        if metrics_result is None and rec is not None:
            metrics_result = compute_run_metrics(rec, profile, demand_spec=demand_map.get(did))
        if metrics_result is None:
            raw_m = _f(run, "metrics", None)
            if isinstance(raw_m, Mapping) and "metrics" in raw_m and ("ledger" in raw_m or "gate_inputs" in raw_m):
                metrics_result = dict(raw_m)
            elif isinstance(raw_m, Mapping):
                metrics_result = {
                    "metrics": dict(raw_m),
                    "ledger": _f(run, "ledger", {}) or {},
                    "gate_inputs": _f(run, "gate_inputs", {}) or {},
                }
            elif _f(run, "samples", None) is not None or _f(run, "edge_exit_lists", None) is not None:
                metrics_result = compute_run_metrics(run, profile, demand_spec=demand_map.get(did))
        if metrics_result is None:
            metrics_result = {"metrics": {}, "ledger": {}, "gate_inputs": {}}
        m, led, gi_raw = metrics_result.get("metrics"), metrics_result.get("ledger"), metrics_result.get("gate_inputs")
        gi = dict(gi_raw) if isinstance(gi_raw, Mapping) else {}
        for key in (
            "limit_set_ok",
            "time_checks_ok",
            "sentinel_ok",
            "reset_ticks",
            "start_retry",
            "timing_ok",
            "timing_issues",
        ):
            val = _f(run, key, None)
            val = _f(rec, key, None) if val is None and rec is not None else val
            if val is not None:
                gi[key] = val
        status_raw = _f(run, "status", None)
        status_raw = _f(rec, "status", None) if status_raw is None and rec is not None else status_raw
        if status_raw is None:
            status_raw = gi.get("status")
        status = str(status_raw).strip().lower() if status_raw is not None else "failed"
        errors_raw = _f(run, "errors", None)
        errors_raw = _f(rec, "errors", []) if errors_raw is None and rec is not None else errors_raw
        errors = (
            list(errors_raw)
            if isinstance(errors_raw, (list, tuple))
            else ([] if errors_raw is None else [str(errors_raw)])
        )
        out.append(
            {
                "index": idx,
                "run_id": str(_first(run, rec, "run_id", "") or ""),
                "engine": engine,
                "demand_id": did,
                "arm_id": aid,
                "seed": seed,
                "repeat": repeat,
                "status": status,
                "errors": errors,
                "rerun": _is_rerun(run),
                "superseded": bool(_f(run, "superseded", False)),
                "engine_sha256": str(_first(run, rec, "engine_sha256", "") or ""),
                "net_wrapper_sha256": str(_first(run, rec, "net_wrapper_sha256", "") or ""),
                "net_decoded_sha256": str(_first(run, rec, "net_decoded_sha256", "") or ""),
                "metrics": m if isinstance(m, Mapping) else {},
                "ledger": led if isinstance(led, Mapping) else {},
                "gate_inputs": gi,
            }
        )
    return out


def _metric_entry(run: dict[str, Any], mid: str) -> Mapping[str, Any] | None:
    """读取某运行的指标条目。"""
    entry = run["metrics"].get(mid)
    return entry if isinstance(entry, Mapping) else None


def _metric_value(run: dict[str, Any], mid: str, allow_bool: bool = False) -> Any:
    """读取有限数值指标值（allow_bool 时 conservation 返回布尔）；非法/缺失返回 None。"""
    entry = _metric_entry(run, mid)
    if entry is None:
        return None
    value = entry.get("value")
    return value if allow_bool and isinstance(value, bool) else (float(value) if _finite(value) else None)


def _tag(run: dict[str, Any]) -> str:
    """运行可读标识。"""
    return f"{run['engine']}/{run['demand_id']}/{run['arm_id']}/{run['seed'] if run['engine'] == 'rust' else run['repeat'] or '-'}"


def _demand_expected_hashes(profile: ExperimentProfile) -> dict[str, tuple[Any, Any]]:
    """各 demand 预期 wrapper/decoded SHA-256：显式派生哈希优先；original_wrapper_bytes 或 pct==100 且无显式哈希用 canonical；无可判定期为 None。"""
    out: dict[str, tuple[Any, Any]] = {}
    for d in profile.demands:
        w = next((d[k] for k in ("wrapper_sha256", "sha256_wrapper") if k in d and d[k] is not None), None)
        dec = next((d[k] for k in ("sha256_decoded", "sha256_decoded_xml") if k in d and d[k] is not None), None)
        pct = d.get("pct")
        canonical = d.get("original_wrapper_bytes") is True or (
            isinstance(pct, int) and not isinstance(pct, bool) and pct == 100
        )
        if w is None and canonical:
            w = profile.network.sha256_wrapper
        if dec is None and canonical:
            dec = profile.network.sha256_decoded
        out[str(d.get("id"))] = (w, dec)
    return out


def _check_g1(runs: list[dict[str, Any]], profile: ExperimentProfile, fingerprints: Any, fail: Any) -> None:
    """G1 输入指纹：按每 demand 预注册预期哈希（显式派生优先；canonical 仅用于 original_wrapper_bytes/pct==100 无显式哈希）校验，并核对每需求跨运行/跨引擎字节一致、引擎指纹固定与可选 fingerprints。"""
    active = [r for r in runs if not r["superseded"]]
    if not active:
        fail(None, "G1 没有运行记录可校验输入指纹")
    expected_hashes = _demand_expected_hashes(profile)
    by_demand: dict[str, set[tuple[str, str]]] = {}
    by_engine: dict[str, set[str]] = {}
    for run in active:
        tag, did, w, d, eng_hash = (
            _tag(run),
            run["demand_id"],
            run["net_wrapper_sha256"],
            run["net_decoded_sha256"],
            run["engine_sha256"],
        )
        exp_w, exp_d = expected_hashes.get(did, (None, None))
        if not _valid_hash(w):
            fail(did, f"G1 [{tag}] wrapper SHA-256 缺失/非法: {w!r}")
        if not _valid_hash(d):
            fail(did, f"G1 [{tag}] decoded SHA-256 缺失/非法: {d!r}")
        if exp_w is not None:
            if not _valid_hash(exp_w):
                fail(did, f"G1 demand {did} 预期 wrapper SHA-256 非法: {exp_w!r}")
            elif w and w != exp_w:
                fail(did, f"G1 [{tag}] wrapper 与 demand 预期不一致: {w!r} != {exp_w!r}")
        if exp_d is not None:
            if not _valid_hash(exp_d):
                fail(did, f"G1 demand {did} 预期 decoded SHA-256 非法: {exp_d!r}")
            elif d and d != exp_d:
                fail(did, f"G1 [{tag}] decoded 与 demand 预期不一致: {d!r} != {exp_d!r}")
        by_demand.setdefault(did, set()).add((w, d))
        if not _valid_hash(eng_hash):
            fail(did, f"G1 [{tag}] engine SHA-256 缺失/非法: {eng_hash!r}")
        else:
            by_engine.setdefault(run["engine"], set()).add(eng_hash)
    for did, hashes in sorted(by_demand.items()):
        if len(hashes) > 1:
            fail(did, f"G1 demand {did} 输入字节哈希在运行间不一致: {sorted(hashes)}")
    for eng, hashes in sorted(by_engine.items()):
        if len(hashes) > 1:
            fail(None, f"G1 engine {eng} 指纹不一致: {sorted(hashes)}")
    if fingerprints is None:
        return
    if not isinstance(fingerprints, Mapping):
        fail(None, "G1 fingerprints 必须为对象")
        return
    for label, exp, actual_profile, key in (
        (
            "wrapper",
            fingerprints.get("sha256_wrapper", fingerprints.get("network_sha256_wrapper")),
            profile.network.sha256_wrapper,
            "net_wrapper_sha256",
        ),
        (
            "decoded",
            fingerprints.get("sha256_decoded", fingerprints.get("network_sha256_decoded")),
            profile.network.sha256_decoded,
            "net_decoded_sha256",
        ),
    ):
        if exp is None:
            continue
        if exp != actual_profile:
            fail(None, f"G1 fingerprints {label} 与 profile 不一致")
        for run in active:
            ew, ed = expected_hashes.get(run["demand_id"], (None, None))
            demand_exp = ew if key == "net_wrapper_sha256" else ed
            if demand_exp is not None and demand_exp == exp and run[key] != exp:
                fail(run["demand_id"], f"G1 [{_tag(run)}] {label} 与 fingerprints 不一致")
    for eng in ("rust", "java"):
        exp = fingerprints.get(eng)
        exp = exp.get("engine_sha256", exp.get("sha256")) if isinstance(exp, Mapping) else exp
        if exp is None:
            exp = fingerprints.get(f"{eng}_engine_sha256", fingerprints.get(f"{eng}_sha256"))
        if exp is None:
            continue
        if not _valid_hash(exp):
            fail(None, f"G1 fingerprints {eng} 非法: {exp!r}")
            continue
        observed = by_engine.get(eng, set())
        if observed and observed != {exp}:
            fail(None, f"G1 fingerprints {eng} 与运行指纹不一致: {sorted(observed)}")


def _check_g2(runs: list[dict[str, Any]], profile: ExperimentProfile, fail: Any) -> None:
    """G2 完备性：demand×arm 齐全、种子/重复各一次、无未注册臂、valid 无错、Java 重试限制。"""
    active = [r for r in runs if not r["superseded"] and not r["rerun"]]
    demand_ids = [str(d.get("id")) for d in profile.demands]
    arm_ids = [a.id for a in profile.arms]
    rust_seeds = [str(s) for s in profile.runs.rust_seeds]
    java_repeats = [str(r) for r in profile.runs.java_repeats]
    seen: set[tuple[str, str, str, str]] = set()
    observed: dict[tuple[str, str, str], set[str]] = {}
    for run in active:
        tag, did, aid, eng = _tag(run), run["demand_id"], run["arm_id"], run["engine"]
        if eng not in ("rust", "java"):
            fail(did, f"G2 [{tag}] 未知引擎: {eng!r}")
            continue
        if did not in demand_ids:
            fail(did, f"G2 [{tag}] 未预注册需求: {did!r}")
        if aid not in arm_ids:
            fail(did, f"G2 [{tag}] 未预注册臂: {aid!r}")
        label = run["seed"] if eng == "rust" else run["repeat"]
        if label is None:
            fail(did, f"G2 [{tag}] 缺少 {'seed' if eng == 'rust' else 'repeat'} 标签")
            continue
        if eng == "rust" and label not in rust_seeds:
            fail(did, f"G2 [{tag}] 未预注册 Rust 种子: {label!r}")
        if eng == "java" and label not in java_repeats:
            fail(did, f"G2 [{tag}] 未预注册 Java 重复标签: {label!r}")
        key = (eng, did, aid, label)
        if key in seen:
            fail(did, f"G2 [{tag}] 重复运行: {key}")
        seen.add(key)
        observed.setdefault((eng, did, aid), set()).add(label)
        if run["status"] != "valid":
            fail(did, f"G2 [{tag}] status={run['status']!r}（必须为 valid）")
        if run["errors"]:
            fail(did, f"G2 [{tag}] 记录含 errors: {run['errors']}")
        if eng == "java":
            retry = run["gate_inputs"].get("start_retry")
            attempts = retry.get("attempts") if isinstance(retry, Mapping) else None
            if not isinstance(attempts, int) or isinstance(attempts, bool) or not (0 <= attempts <= 2):
                fail(did, f"G2 [{tag}] start_retry.attempts 缺失/非法或超过 2: {attempts!r}")
            elif attempts == 2 and not retry.get("first_failure"):
                fail(did, f"G2 [{tag}] start_retry.attempts=2 但 first_failure 为空")
    for did in demand_ids:
        for aid in arm_ids:
            for seed in rust_seeds:
                if seed not in observed.get(("rust", did, aid), set()):
                    fail(did, f"G2 缺少 Rust 运行: {did}/{aid}/seed={seed}")
            for label in java_repeats:
                if label not in observed.get(("java", did, aid), set()):
                    fail(did, f"G2 缺少 Java 运行: {did}/{aid}/repeat={label}")


def _check_g3(runs: list[dict[str, Any]], fail: Any) -> None:
    """G3 时序与重置：timing 一致、time_checks_ok/sentinel_ok 为真、reset_ticks 为空。"""
    for run in runs:
        if run["superseded"]:
            continue
        gi, tag, did = run["gate_inputs"], _tag(run), run["demand_id"]
        if gi.get("timing_ok") is not True:
            fail(
                did,
                f"G3 [{tag}] 时序与 profile 不一致: {'; '.join(map(str, gi.get('timing_issues') or ['timing 未校验/缺失']))}",
            )
        if gi.get("time_checks_ok") is not True:
            fail(did, f"G3 [{tag}] time_checks_ok 非真")
        if gi.get("sentinel_ok") is not True:
            fail(did, f"G3 [{tag}] sentinel_ok 非真（getEdgeIdList 空 = 整场景重置）")
        resets = gi.get("reset_ticks")
        if not isinstance(resets, (list, tuple)) or len(resets) > 0:
            fail(did, f"G3 [{tag}] reset_ticks 非空/非法: {resets!r}")


def _check_g4(runs: list[dict[str, Any]], profile: ExperimentProfile, fail: Any) -> None:
    """G4 守恒/清空/截断：按 demand end_policy 校验账本闭合、四路出口恒等、窗口和、末次出口与时长。"""
    obs_end = int(profile.timing.observation_end_tick)
    observe_edges = tuple(int(e) for e in profile.network.observe_edges)
    entry_roads = tuple(int(e) for e in profile.network.entry_roads)
    exit_road = int(profile.network.exit_road)
    for run in runs:
        if run["superseded"]:
            continue
        did, tag, gi, led = run["demand_id"], _tag(run), run["gate_inputs"], run["ledger"]
        policy = demand_end_policy(profile, did)

        def g(key: str) -> Any:
            return gi[key] if key in gi and gi[key] is not None else led.get(key)

        if g("conservation_ok") is not True:
            fail(did, f"G4 [{tag}] 车辆守恒失败: {led.get('conservation_detail') or led.get('ledger_issues')}")
        vals = {k: g(k) for k in ("entered", "present_start", "exits", "present_end", "remaining_end")}
        bad = [k for k, v in vals.items() if not _nonneg_int(v)]
        if bad:
            fail(did, f"G4 [{tag}] 账本计数缺失/非有限非负整数: {bad}")
        else:
            left, right = vals["entered"] + vals["present_start"], vals["exits"] + vals["present_end"]
            if left != right:
                fail(did, f"G4 [{tag}] 账本未闭合: entered+present_start={left} != exits+present_end={right}")
            if vals["remaining_end"] != vals["present_end"]:
                fail(did, f"G4 [{tag}] remaining_end={vals['remaining_end']} != present_end={vals['present_end']}")
            if policy == "require_empty" and vals["remaining_end"] != 0:
                fail(did, f"G4 [{tag}] require_empty 但期末剩余车辆 {vals['remaining_end']} != 0")
            elif policy not in ("require_empty", "truncate_with_open_ledger"):
                fail(did, f"G4 [{tag}] 未知 end_policy: {policy!r}")
        counts = g("per_edge_exit_counts")
        if not isinstance(counts, Mapping):
            fail(did, f"G4 [{tag}] 缺少 per_edge_exit_counts")
        else:
            try:
                valid_counts = all(_nonneg_int(counts.get(str(e))) for e in observe_edges)
                entry_sum = sum(int(counts[str(e)]) for e in entry_roads)
                n_total = counts.get(str(exit_road))
            except (TypeError, ValueError):
                valid_counts, entry_sum, n_total = False, None, None
            if not valid_counts:
                fail(did, f"G4 [{tag}] 四路段出口计数缺失/非法: {counts}")
            elif policy == "require_empty":
                if not _nonneg_int(n_total) or n_total <= 0:
                    fail(did, f"G4 [{tag}] 出口数 N={n_total!r} 必须 > 0")
                if entry_sum != n_total:
                    fail(did, f"G4 [{tag}] 入口出口和 {entry_sum} != 出口路 {exit_road} 出口数 {n_total}")
                for edge in observe_edges:
                    if edge not in entry_roads and counts[str(edge)] != n_total:
                        fail(did, f"G4 [{tag}] 路段 {edge} 出口数 {counts[str(edge)]} != N={n_total}")
            elif policy == "truncate_with_open_ledger" and vals.get("remaining_end") == 0:
                intermediates = [e for e in observe_edges if e not in entry_roads and e != exit_road]
                if not intermediates:
                    fail(did, f"G4 [{tag}] truncate remaining_end=0 缺少可校验中间路段")
                for edge in intermediates:
                    if entry_sum != counts[str(edge)]:
                        fail(did, f"G4 [{tag}] 入口出口和 {entry_sum} != 路段 {edge} 出口数 {counts[str(edge)]}")
        per_window = g("per_window_exits")
        if (
            not isinstance(per_window, (list, tuple))
            or len(per_window) != len(profile.timing.windows_ticks)
            or any(not _nonneg_int(x) for x in per_window)
        ):
            fail(did, f"G4 [{tag}] per_window_exits 缺失/长度不符/非法: {per_window!r}")
        elif _nonneg_int(vals["exits"]) and sum(per_window) != vals["exits"]:
            fail(did, f"G4 [{tag}] 各窗出口和 {sum(per_window)} != 总出口 {vals['exits']}")
        last = g("last_exit_tick")
        if not _nonneg_int(last):
            fail(did, f"G4 [{tag}] last_exit_tick 缺失/非法: {last!r}")
        elif last > obs_end:
            fail(did, f"G4 [{tag}] last_exit_tick={last} > end_tick={obs_end}")
        if g("durations_finite_nonneg") is not True:
            fail(did, f"G4 [{tag}] 存在非有限/负值时长或出口列表不可读")
        if g("durations_positive") is not True:
            fail(did, f"G4 [{tag}] 时长必须 > 0")
        sums = g("per_edge_duration_sum_s")
        if not isinstance(sums, Mapping):
            fail(did, f"G4 [{tag}] 缺少 per_edge_duration_sum_s")
        else:
            for edge in observe_edges:
                val = sums.get(str(edge))
                if not _finite(val) or float(val) < 0:
                    fail(did, f"G4 [{tag}] 路段 {edge} 时长和非法: {val!r}")


def _zone_info(run: dict[str, Any]) -> tuple[float | None, int | None]:
    """读取控制区均速与样本数（优先 zone_mean_speed_ms，回退 time_weighted 分层）。"""
    entry = run["metrics"].get("zone_mean_speed_ms")
    if isinstance(entry, Mapping) and _finite(entry.get("value")) and _nonneg_int(entry.get("zone_samples")):
        return float(entry["value"]), entry["zone_samples"]
    tw = run["metrics"].get("time_weighted_mean_speed_ms")
    if (
        isinstance(tw, Mapping)
        and _finite(tw.get("by_zone"))
        and _nonneg_int(tw.get("by_zone_samples", tw.get("zone_samples")))
    ):
        return float(tw["by_zone"]), tw.get("by_zone_samples", tw.get("zone_samples"))
    return None, None


def _check_g5(runs: list[dict[str, Any]], profile: ExperimentProfile, fail: Any) -> None:
    """G5 控制可观测：setRsuSpeedLimit 全成功；每需求每引擎 zone(fixed-60) < zone(fixed-108) 严格。"""
    active = [r for r in runs if not r["superseded"]]
    for run in active:
        if run["gate_inputs"].get("limit_set_ok") is not True:
            fail(run["demand_id"], f"G5 [{_tag(run)}] setRsuSpeedLimit 未成功")
    arms = list(profile.arms)
    arm60 = next((a for a in arms if a.id == "fixed-60"), None) or next(
        (a for a in arms if abs(float(a.limit_kmh) - 60.0) < 1e-9), None
    )
    arm108 = next((a for a in arms if a.id == "fixed-108"), None) or next(
        (a for a in arms if abs(float(a.limit_kmh) - 108.0) < 1e-9), None
    )
    for demand in profile.demands:
        did = str(demand.get("id"))
        for eng in ("rust", "java"):
            means: dict[str, float | None] = {}
            arm_failed = False
            for arm, label in ((arm60, "fixed-60"), (arm108, "fixed-108")):
                if arm is None:
                    fail(did, f"G5 缺少 {label} 臂")
                    arm_failed = True
                    means[label] = None
                    continue
                group = [
                    r
                    for r in active
                    if not r["rerun"] and r["engine"] == eng and r["demand_id"] == did and r["arm_id"] == arm.id
                ]
                if not group:
                    fail(did, f"G5 [{eng}/{did}/{label}] 缺少运行，无法校验控制区均速")
                    arm_failed = True
                    means[label] = None
                    continue
                zone_means = []
                for run in group:
                    val, n = _zone_info(run)
                    if val is None or not n:
                        fail(did, f"G5 [{_tag(run)}] {label} 控制区样本数/均速不可用: n={n!r}, mean={val!r}")
                        arm_failed = True
                    else:
                        zone_means.append(val)
                means[label] = (sum(zone_means) / len(zone_means)) if zone_means else None
            if arm_failed or means["fixed-60"] is None or means["fixed-108"] is None:
                continue
            if not (means["fixed-60"] < means["fixed-108"]):
                fail(
                    did,
                    f"G5 [{eng}/{did}] 控制区均速 fixed-60={means['fixed-60']:.6g} 未严格小于 fixed-108={means['fixed-108']:.6g}",
                )


def _check_g6(runs: list[dict[str, Any]], profile: ExperimentProfile, fail: Any) -> None:
    """G6 指标可用（全局）：四路段出口列表结构可读、主/辅指标有限、不得静默替代主指标。"""
    active = [r for r in runs if not r["superseded"]]
    if not active:
        fail(None, "G6 没有运行记录可校验指标可用性")
        return
    observe_edges = tuple(int(e) for e in profile.network.observe_edges)
    for run in active:
        tag = _tag(run)
        counts = run["gate_inputs"].get("per_edge_exit_counts", run["ledger"].get("per_edge_exit_counts"))
        details = run["ledger"].get("per_edge_exit_details", run["gate_inputs"].get("per_edge_exit_details"))
        if not isinstance(counts, Mapping) or not isinstance(details, Mapping):
            fail(run["demand_id"], f"G6 [{tag}] 缺少四路段出口列表结构")
        else:
            for edge in observe_edges:
                key = str(edge)
                det = details.get(key)
                if (
                    not isinstance(det, Mapping)
                    or det.get("ok") is not True
                    or not _nonneg_int(counts.get(key))
                    or not _finite(det.get("duration_sum_s"))
                ):
                    fail(run["demand_id"], f"G6 [{tag}] 路段 {edge} timeExitVehicleTravelTimeList 不可读/结构非法")
        for mid in _PRIMARY_IDS:
            entry = _metric_entry(run, mid)
            if entry is None:
                fail(run["demand_id"], f"G6 [{tag}] 缺少主指标 {mid}（不得静默替代）")
                continue
            val = entry.get("value")
            if mid == "vehicle_conservation" and not isinstance(val, bool):
                fail(run["demand_id"], f"G6 [{tag}] 主指标 {mid} 非布尔: {val!r}")
            elif mid != "vehicle_conservation" and not _finite(val):
                fail(run["demand_id"], f"G6 [{tag}] 主指标 {mid} 缺失/非有限: {val!r}")
        zone = _metric_entry(run, "zone_mean_speed_ms")
        zval = zone.get("value") if zone is not None else None
        if not _finite(zval):
            fail(run["demand_id"], f"G6 [{tag}] 辅助指标 zone_mean_speed_ms 缺失/非有限: {zval!r}")


def _check_g7(runs: list[dict[str, Any]], profile: ExperimentProfile, fail: Any) -> None:
    """G7 Rust 确定性：预注册复现单元首跑与额外复跑逐位一致（零容差）；缺失复跑即失败。"""
    repro = profile.runs.reproducibility if isinstance(profile.runs.reproducibility, Mapping) else {}
    cell, seed = repro.get("cell"), repro.get("seed", "default")
    if not (isinstance(cell, (list, tuple)) and len(cell) == 2):
        prim = _primary_demand_ids(profile)
        did = prim[0] if prim else (str(profile.demands[0].get("id")) if profile.demands else "")
        cell = [did, next((a.id for a in profile.arms if a.reference), profile.arms[0].id if profile.arms else "")]
    did, aid, seed = str(cell[0]), str(cell[1]), str(seed)
    group = [
        r
        for r in runs
        if not r["superseded"]
        and r["engine"] == "rust"
        and r["demand_id"] == did
        and r["arm_id"] == aid
        and r["seed"] == seed
    ]
    initial, reruns = [r for r in group if not r["rerun"]], [r for r in group if r["rerun"]]
    if len(initial) != 1:
        fail(did, f"G7 复现单元 {did}×{aid} seed={seed} 首次运行应恰 1 次，实际 {len(initial)}")
        return
    if len(reruns) != 1:
        fail(did, f"G7 复现单元 {did}×{aid} seed={seed} 额外复跑应恰 1 次，实际 {len(reruns)}（缺失无法判定）")
        return
    first, again = initial[0], reruns[0]
    diffs: list[str] = []
    for mid in list(_PRIMARY_IDS) + ["zone_mean_speed_ms"]:
        va, vb = (
            _metric_value(first, mid, mid == "vehicle_conservation"),
            _metric_value(again, mid, mid == "vehicle_conservation"),
        )
        same = (
            (isinstance(va, bool) and isinstance(vb, bool) and va == vb)
            if isinstance(va, bool) or isinstance(vb, bool)
            else (va is not None and vb is not None and va == vb)
        )
        if not same:
            diffs.append(f"{mid}: {va!r} != {vb!r}")
    for key in ("exits", "present_end", "per_window_exits", "last_exit_tick"):
        va, vb = (
            first["ledger"].get(key, first["gate_inputs"].get(key)),
            again["ledger"].get(key, again["gate_inputs"].get(key)),
        )
        if va != vb:
            diffs.append(f"ledger.{key}: {va!r} != {vb!r}")
    if diffs:
        fail(did, f"G7 Rust 确定性失败 ({did}×{aid} seed={seed}): " + "; ".join(diffs))


def _check_g8(profile: ExperimentProfile, preregistration: Any, fingerprints: Any, fail: Any) -> None:
    """G8 预注册前置：校验冻结内容摘要及与 profile 一致性；篡改/不一致即失败。"""
    if preregistration is None:
        return
    fp = fingerprints if isinstance(fingerprints, Mapping) else {}
    expected = fp.get("preregistration_sha256")
    if expected is None and isinstance(fp.get("preregistration"), str):
        expected = fp.get("preregistration")
    if expected is None and isinstance(fp.get("preregistration"), Mapping):
        expected = fp["preregistration"].get("sha256")
    if expected is not None and not _valid_hash(expected):
        fail(None, f"G8 fingerprints preregistration_sha256 非法: {expected!r}")
    if isinstance(preregistration, str):
        if _valid_hash(preregistration):
            actual = preregistration
        else:
            try:
                parsed_prereg = json.loads(preregistration)
                actual = _canonical_sha256(parsed_prereg)
            except ValueError:
                fail(None, "G8 preregistration 字符串既非 SHA-256 也非合法 JSON")
                return
            if isinstance(parsed_prereg, Mapping):
                try:
                    verify_prereg_anchor(parsed_prereg)
                except ProfileError as exc:
                    fail(None, f"G8 {exc}")
    elif isinstance(preregistration, Mapping):
        actual = _canonical_sha256(preregistration)
        try:
            verify_prereg_anchor(preregistration)
        except ProfileError as exc:
            fail(None, f"G8 {exc}")
        net = preregistration.get("network")
        if isinstance(net, Mapping):
            for key, exp in (
                ("sha256_file", profile.network.sha256_wrapper),
                ("sha256_decoded_xml", profile.network.sha256_decoded),
            ):
                if key in net and net.get(key) != exp:
                    fail(None, f"G8 预注册 network.{key} 与 profile 不一致")
        for field, profile_ids in (
            ("arms", sorted(str(a.id) for a in profile.arms)),
            ("demands", sorted(str(d.get("id")) for d in profile.demands)),
        ):
            raw = preregistration.get(field)
            if isinstance(raw, list):
                ids = sorted(str(x.get("id")) for x in raw if isinstance(x, Mapping))
                if ids != profile_ids:
                    fail(None, f"G8 预注册 {field} 与 profile 不一致: {ids} != {profile_ids}")
        prereg_demands = preregistration.get("demands")
        profile_map = {str(d.get("id")): d for d in profile.demands}
        if isinstance(prereg_demands, list):
            for pd in prereg_demands:
                if not isinstance(pd, Mapping):
                    continue
                did = str(pd.get("id"))
                prof = profile_map.get(did)
                if prof is None:
                    continue
                for key in ("pct", "end_policy", "primary", "max_ticks"):
                    if key in pd and pd.get(key) != prof.get(key):
                        fail(
                            None,
                            f"G8 预注册 demand {did}.{key} 与 profile 不一致: {pd.get(key)!r} != {prof.get(key)!r}",
                        )
                for kind, keys in (
                    ("volumes", ("volumes",)),
                    ("wrapper", ("wrapper_sha256", "sha256_wrapper")),
                    ("decoded", ("sha256_decoded", "sha256_decoded_xml")),
                ):
                    pv = next((pd[k] for k in keys if k in pd and pd[k] is not None), None)
                    if pv is None:
                        continue
                    qv = next((prof[k] for k in keys if k in prof and prof[k] is not None), None)
                    if kind == "volumes":
                        norm_p = {str(k): v for k, v in pv.items()} if isinstance(pv, Mapping) else pv
                        norm_q = {str(k): v for k, v in qv.items()} if isinstance(qv, Mapping) else qv
                        if norm_p != norm_q:
                            fail(None, f"G8 预注册 demand {did}.volumes 与 profile 不一致: {pv!r} != {qv!r}")
                    elif qv != pv:
                        fail(None, f"G8 预注册 demand {did}.{kind} 哈希与 profile 不一致: {pv!r} != {qv!r}")
                if "max_s" in pd and (
                    not _finite(pd.get("max_s"))
                    or not _finite(prof.get("max_s"))
                    or abs(float(pd["max_s"]) - float(prof["max_s"])) > 1e-9
                ):
                    fail(
                        None,
                        f"G8 预注册 demand {did}.max_s 与 profile 不一致: {pd.get('max_s')!r} != {prof.get('max_s')!r}",
                    )
        timing = preregistration.get("timing")
        if isinstance(timing, Mapping):
            if "tick_s" in timing and (
                not _finite(timing.get("tick_s")) or abs(float(timing["tick_s"]) - float(profile.timing.tick_s)) > 1e-9
            ):
                fail(None, f"G8 预注册 timing.tick_s 与 profile 不一致: {timing.get('tick_s')!r}")
            if "total_ticks" in timing and timing.get("total_ticks") != profile.timing.total_ticks:
                fail(None, f"G8 预注册 timing.total_ticks 与 profile 不一致: {timing.get('total_ticks')!r}")
    else:
        fail(None, "G8 preregistration 类型非法（需对象/摘要字符串/null）")
        return
    if expected is not None and _valid_hash(expected) and expected != actual:
        fail(None, f"G8 预注册摘要不一致: 期望 {expected}，实际 {actual}")


def _evaluate_normalized(
    runs: list[dict[str, Any]], profile: ExperimentProfile, *, preregistration: Any = None, fingerprints: Any = None
) -> dict[str, Any]:
    """在规范化 runs 上执行 G1–G8，生成 gates/per_demand/D_valid/overall_invalid。"""
    demand_ids = [str(d.get("id")) for d in profile.demands]
    primary_ids = set(_primary_demand_ids(profile))
    reasons: dict[str, list[str]] = {d: [] for d in demand_ids}
    extra_global: list[str] = []
    gate_failures: dict[str, list[str]] = {gid: [] for gid in _SCOPES}
    current = {"gid": "G1"}

    def fail(did: Any, msg: str) -> None:
        """记录门禁失败：归属需求；未知需求/全局归 extra_global。"""
        gate_failures[current["gid"]].append(msg)
        if isinstance(did, str) and did in reasons:
            reasons[did].append(msg)
        else:
            extra_global.append(msg)

    for gid, fn in (
        ("G1", lambda: _check_g1(runs, profile, fingerprints, fail)),
        ("G2", lambda: _check_g2(runs, profile, fail)),
        ("G3", lambda: _check_g3(runs, fail)),
        ("G4", lambda: _check_g4(runs, profile, fail)),
        ("G5", lambda: _check_g5(runs, profile, fail)),
        ("G6", lambda: _check_g6(runs, profile, fail)),
        ("G7", lambda: _check_g7(runs, profile, fail)),
        ("G8", lambda: _check_g8(profile, preregistration, fingerprints, fail)),
    ):
        current["gid"] = gid
        fn()
    gates = {
        gid: {"ok": not gate_failures[gid], "failures": gate_failures[gid], "scope": _SCOPES[gid]} for gid in _SCOPES
    }
    per_demand = {
        did: {
            "valid": not reasons[did],
            "demand_invalid": bool(reasons[did]) and did not in primary_ids,
            "reasons": reasons[did],
        }
        for did in demand_ids
    }
    invalid_reasons: list[str] = []
    for gid in ("G1", "G6", "G7", "G8"):
        invalid_reasons.extend(gates[gid]["failures"])
    for did in primary_ids:
        if did in per_demand:
            invalid_reasons.extend(per_demand[did]["reasons"])
    invalid_reasons = list(dict.fromkeys(invalid_reasons + extra_global))
    return {
        "gates": gates,
        "per_demand": per_demand,
        "D_valid": [d for d in demand_ids if per_demand[d]["valid"]],
        "overall_invalid": bool(invalid_reasons),
        "invalid_reasons": invalid_reasons,
    }


def evaluate_gates(
    runs: Any, profile: ExperimentProfile, *, preregistration: Any = None, fingerprints: Any = None
) -> dict[str, Any]:
    """执行 G1–G8 门禁（v1 §5 + v2 扩展），返回 gates/per_demand/D_valid/overall_invalid。
    输入可为 RunRecord/dict 或含 metrics_result/metrics 的运行条目；缺失/重复/NaN/格式异常记失败不崩溃。; G1/G6/G7/G8 失败或主需求（v2 primary=True / v1 original_wrapper_bytes=True）任一失败 ⇒ overall_invalid；; 辅助需求失败 ⇒ demand_invalid 并从 D_valid 排除。
    """
    return _evaluate_normalized(
        _normalize_runs(runs, profile), profile, preregistration=preregistration, fingerprints=fingerprints
    )


def rust_effect_resolved(diffs: Sequence[float]) -> str:
    """Rust 配对差判定：diff=M(v1)-M(v2) 恰 3 种子且严格同号才 resolved，否则 undetermined。
    全 <0 ⇒ v1_faster；全 >0 ⇒ v2_faster；长度不足/含 0/非有限/混合符号 ⇒ undetermined。
    """
    try:
        items = list(diffs)
    except TypeError:
        return "undetermined"
    if len(items) != 3 or any(not _finite(x) for x in items):
        return "undetermined"
    return (
        "v1_faster"
        if all(float(x) < 0 for x in items)
        else "v2_faster"
        if all(float(x) > 0 for x in items)
        else "undetermined"
    )


def _betacf(a: float, b: float, x: float) -> float:
    """Lentz 连分式计算不完全 Beta 连分式。"""
    qab, qap, qam = a + b, a + 1.0, a - 1.0
    c = 1.0
    d = 1.0 - qab * x / qap
    d = 1.0 / (d if abs(d) >= 1e-300 else 1e-300)
    h = d
    for m in range(1, 201):
        m2 = 2 * m
        aa = m * (b - m) * x / ((qam + m2) * (a + m2))
        d = 1.0 + aa * d
        d = 1.0 / (d if abs(d) >= 1e-300 else 1e-300)
        c = 1.0 + aa / c
        c = c if abs(c) >= 1e-300 else 1e-300
        h *= d * c
        aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2))
        d = 1.0 + aa * d
        d = 1.0 / (d if abs(d) >= 1e-300 else 1e-300)
        c = 1.0 + aa / c
        c = c if abs(c) >= 1e-300 else 1e-300
        delta = d * c
        h *= delta
        if abs(delta - 1.0) < 3e-14:
            break
    return h


def _betainc(a: float, b: float, x: float) -> float:
    """正则化不完全 Beta 函数 I_x(a,b)。"""
    if x <= 0.0:
        return 0.0
    if x >= 1.0:
        return 1.0
    front = math.exp(a * math.log(x) + b * math.log1p(-x) - math.lgamma(a) - math.lgamma(b) + math.lgamma(a + b))
    return (
        (front * _betacf(a, b, x) / a) if x < (a + 1.0) / (a + b + 2.0) else (1.0 - front * _betacf(b, a, 1.0 - x) / b)
    )


def _t_critical(df: float, alpha: float = 0.05) -> float:
    """双侧 1-alpha Student t 临界值 t_{1-alpha/2,df}：解 I_{df/(df+t^2)}(df/2,1/2)=alpha（二分）。"""
    if not _finite(df) or float(df) <= 0:
        raise ValueError(f"自由度必须为正有限数: {df!r}")
    if not _finite(alpha) or not 0.0 < float(alpha) < 1.0:
        raise ValueError(f"alpha 必须在 (0,1) 内: {alpha!r}")

    def tail(t: float) -> float:
        return _betainc(df / 2.0, 0.5, df / (df + t * t))

    lo, hi = 0.0, 1.0
    while tail(hi) > alpha:
        hi *= 2.0
    for _ in range(100):
        mid = 0.5 * (lo + hi)
        if tail(mid) > alpha:
            lo = mid
        else:
            hi = mid
    return 0.5 * (lo + hi)


def _t_critical_95(df: float) -> float:
    """双侧 95% Student t 临界值 t_{0.975,df}：解 I_{df/(df+t^2)}(df/2,1/2)=0.05（二分）。"""
    return _t_critical(df, 0.05)


def _sample_list(values: Any, name: str) -> list[float]:
    """校验数值序列（n>=2 且全部有限），否则抛 ValueError。"""
    if isinstance(values, (str, bytes)):
        raise ValueError(f"{name} 必须是数值序列")
    try:
        items = list(values)
    except TypeError as exc:
        raise ValueError(f"{name} 必须是数值序列") from exc
    if len(items) < 2:
        raise ValueError(f"{name} 至少需要 2 个样本")
    if any(not _finite(x) for x in items):
        raise ValueError(f"{name} 含非有限值或非数值")
    return [float(x) for x in items]


def welch_ci(a: Sequence[float], b: Sequence[float], alpha: float = 0.05) -> dict[str, Any]:
    """双样本 Welch 双侧 (1-alpha) t 区间（diff=mean(a)-mean(b)，Welch–Satterthwaite 自由度）。
    se=sqrt(var_a/n_a+var_b/n_b)（ddof=1）；df=(var_a/n_a+var_b/n_b)^2 / [(var_a/n_a)^2/(n_a-1)+(var_b/n_b)^2/(n_b-1)]；; CI=diff±t_{1-alpha/2,df}*se；两组方差均 0 时 df=n_a+n_b-2、se=0、区间退化 [diff,diff]，一组方差 0 公式仍有限。; 非有限/非数值、n<2 或 alpha 不在 (0,1) 抛 ValueError。
    """
    if not _finite(alpha) or not 0.0 < float(alpha) < 1.0:
        raise ValueError(f"alpha 必须在 (0,1) 内: {alpha!r}")
    aa, bb = _sample_list(a, "a"), _sample_list(b, "b")
    na, nb = len(aa), len(bb)
    mean_a, mean_b = sum(aa) / na, sum(bb) / nb
    var_a = sum((x - mean_a) ** 2 for x in aa) / (na - 1)
    var_b = sum((x - mean_b) ** 2 for x in bb) / (nb - 1)
    se_a, se_b = var_a / na, var_b / nb
    se = math.sqrt(se_a + se_b)
    denom = (se_a**2) / (na - 1) + (se_b**2) / (nb - 1)
    df = ((se_a + se_b) ** 2) / denom if denom > 0 else float(na + nb - 2)
    t_critical = _t_critical(df, alpha)
    diff = mean_a - mean_b
    half = t_critical * se
    return {
        "ok": True,
        "mean_a": mean_a,
        "mean_b": mean_b,
        "diff": diff,
        "var_a": var_a,
        "var_b": var_b,
        "se": se,
        "df": df,
        "t_critical": t_critical,
        "ci_low": diff - half,
        "ci_high": diff + half,
    }


def welch_ci_95(a: Sequence[float], b: Sequence[float]) -> dict[str, Any]:
    """双样本 Welch 95% t 区间；参数与失败行为同 `welch_ci`。"""
    return welch_ci(a, b, 0.05)


def java_effect_resolved(a_runs: Sequence[float], b_runs: Sequence[float]) -> str:
    """Java 方向：Welch 95% 区间不含 0 才 resolved（<0 v1_faster，>0 v2_faster）；非有限/不足返回 undetermined。"""
    try:
        res = welch_ci_95(a_runs, b_runs)
    except (TypeError, ValueError):
        return "undetermined"
    return "v1_faster" if res["ci_high"] < 0 else "v2_faster" if res["ci_low"] > 0 else "undetermined"


def pair_relation(rust_res: str, java_res: str) -> str:
    """两引擎方向合成为 match / conflict / unresolved。"""
    resolved = ("v1_faster", "v2_faster")
    return (
        ("match" if rust_res == java_res else "conflict")
        if rust_res in resolved and java_res in resolved
        else "unresolved"
    )


def _relations_mapping(relations: Any) -> dict[Any, str]:
    """将 Mapping 或 (pair, relation) 序列规范化为 dict。"""
    if isinstance(relations, Mapping):
        return dict(relations)
    out: dict[Any, str] = {}
    if isinstance(relations, Sequence) and not isinstance(relations, (str, bytes)):
        for item in relations:
            if isinstance(item, (list, tuple)) and len(item) == 2:
                out[item[0]] = item[1]
    return out


def classify_demand(relations: Any, direction_pairs: Sequence[Any]) -> dict[str, str]:
    """按 v1 §6 互斥顺序产出 {"ranking": rank_*, "direction": direction_*}。
    ranking 用全部三对（conflict→full→partial→undetermined）；direction 只用 direction_pairs；缺失方向对按 unresolved。
    """
    rels = _relations_mapping(relations)
    values = [str(v) for v in rels.values()]
    ranking = (
        "rank_conflict"
        if any(v == "conflict" for v in values)
        else "rank_full_match"
        if len(rels) >= 3 and all(v == "match" for v in values)
        else "rank_partial_match"
        if any(v == "match" for v in values)
        else "rank_undetermined"
    )
    dir_values = [str(rels.get(pair, "unresolved")) for pair in direction_pairs]
    direction = (
        "direction_conflict"
        if any(v == "conflict" for v in dir_values)
        else "direction_full_match"
        if dir_values and all(v == "match" for v in dir_values)
        else "direction_partial_match"
        if any(v == "match" for v in dir_values)
        else "direction_undetermined"
    )
    return {"ranking": ranking, "direction": direction}


def overall_verdict(gates_result: Mapping[str, Any] | None, demand_classes: Mapping[str, Any] | None) -> dict[str, Any]:
    """按 v1 §6 顺序命中即停：invalid → conflict → supported → partial → inconclusive，仅作用于 D_valid。"""
    gates = gates_result if isinstance(gates_result, Mapping) else {}
    classes = demand_classes if isinstance(demand_classes, Mapping) else {}
    boundaries = list(_BOUNDARIES)
    per = gates.get("per_demand") if isinstance(gates.get("per_demand"), Mapping) else {}
    excluded = [str(did) for did, row in per.items() if isinstance(row, Mapping) and row.get("demand_invalid")]
    if excluded:
        boundaries.append(
            "被排除需求（demand_invalid，已从 D_valid 排除）: " + ", ".join(excluded) + "；判读时必须同时报告排除原因"
        )
    if gates.get("overall_invalid") is True or not gates:
        return {"verdict": "invalid", "boundaries": boundaries}
    d_valid = gates.get("D_valid")
    if not isinstance(d_valid, (list, tuple)) or not d_valid:
        return {"verdict": "inconclusive", "boundaries": boundaries}
    has_conflict = any_match = False
    all_full = True
    for did in d_valid:
        row = classes.get(str(did), {})
        row = row if isinstance(row, Mapping) else {}
        ranking, direction, raw_rels = row.get("ranking"), row.get("direction"), row.get("relations")
        if isinstance(raw_rels, Mapping):
            vals = list(raw_rels.values())
            has_conflict = has_conflict or any(str(v) == "conflict" for v in vals)
            any_match = any_match or any(str(v) == "match" for v in vals)
        if ranking == "rank_conflict" or direction == "direction_conflict":
            has_conflict = True
        if ranking in ("rank_partial_match", "rank_full_match") or direction in (
            "direction_partial_match",
            "direction_full_match",
        ):
            any_match = True
        if not (ranking == "rank_full_match" and direction == "direction_full_match"):
            all_full = False
    return {
        "verdict": "conflict"
        if has_conflict
        else "supported"
        if all_full
        else "partial"
        if any_match
        else "inconclusive",
        "boundaries": boundaries,
    }


def _summarize_values(values: Sequence[float]) -> dict[str, Any] | None:
    """全为有限数值时返回 n/mean/sd/min/max，否则 None（不静默用子集）。"""
    if not values or any(not _finite(v) for v in values):
        return None
    nums = [float(v) for v in values]
    n = len(nums)
    mean = sum(nums) / n
    return {
        "n": n,
        "mean": mean,
        "sd": math.sqrt(sum((x - mean) ** 2 for x in nums) / (n - 1)) if n >= 2 else None,
        "min": min(nums),
        "max": max(nums),
    }


def compute_effect_table(runs: Any, profile: ExperimentProfile) -> list[dict[str, Any]]:
    """每 (demand,arm) 主指标统计：rust mean/min/max、java mean/sd/95% t CI、AE、Δ=rust-java、relative_AE_pct。
    AE=|rust_mean-java_mean|、relative_AE_pct=100*AE/java_mean（仅 java_mean>0）只描述不进入判定；只统计非复跑; status=valid 运行，缺值/非有限使该侧统计 None。
    """
    norm = _normalize_runs(runs, profile)
    primary = "mean_network_edge_travel_time_s"
    table = []
    for demand in profile.demands:
        did = str(demand.get("id"))
        for arm in profile.arms:
            group = [
                r
                for r in norm
                if not r["superseded"]
                and not r["rerun"]
                and r["status"] == "valid"
                and r["demand_id"] == did
                and r["arm_id"] == arm.id
                and r["engine"] in ("rust", "java")
            ]
            rust_runs, java_runs = (
                [r for r in group if r["engine"] == "rust"],
                [r for r in group if r["engine"] == "java"],
            )
            rust_vals, java_vals = (
                [_metric_value(r, primary) for r in rust_runs],
                [_metric_value(r, primary) for r in java_runs],
            )
            rust_ok, java_ok = (
                bool(rust_runs) and all(v is not None for v in rust_vals),
                bool(java_runs) and all(v is not None for v in java_vals),
            )
            rs, js = (
                (_summarize_values(rust_vals) if rust_ok else None),
                (_summarize_values(java_vals) if java_ok else None),
            )
            rust_mean, java_mean, java_sd, java_df, java_ci_low, java_ci_high = (
                (rs["mean"] if rs else None),
                (js["mean"] if js else None),
                (js["sd"] if js else None),
                None,
                None,
                None,
            )
            if js and js["n"] >= 2 and java_sd is not None:
                java_df = js["n"] - 1
                try:
                    half = _t_critical_95(java_df) * java_sd / math.sqrt(js["n"])
                    java_ci_low, java_ci_high = java_mean - half, java_mean + half
                except (ValueError, ZeroDivisionError):
                    java_ci_low = java_ci_high = None
            both = rust_mean is not None and java_mean is not None
            ae = abs(rust_mean - java_mean) if both else None
            delta = (rust_mean - java_mean) if both else None
            rel = (100.0 * ae / java_mean) if ae is not None and java_mean is not None and java_mean > 0 else None
            table.append(
                {
                    "demand_id": did,
                    "arm_id": arm.id,
                    "arm_limit_kmh": float(arm.limit_kmh),
                    "metric": primary,
                    "rust_n": len(rust_runs),
                    "rust_mean": rust_mean,
                    "rust_min": rs["min"] if rs else None,
                    "rust_max": rs["max"] if rs else None,
                    "rust_values": rust_vals,
                    "rust_reason": None if rust_ok else "Rust 主指标缺失/非有限",
                    "java_n": len(java_runs),
                    "java_mean": java_mean,
                    "java_sd": java_sd,
                    "java_df": java_df,
                    "java_ci_low": java_ci_low,
                    "java_ci_high": java_ci_high,
                    "java_values": java_vals,
                    "java_reason": None if java_ok else "Java 主指标缺失/非有限",
                    "AE": ae,
                    "delta": delta,
                    "relative_AE_pct": rel,
                }
            )
    return table


def _cell_seed_values(norm: list[dict[str, Any]], did: str, aid: str, metric_id: str) -> dict[str, float | None]:
    """某单元某指标的 Rust 种子取值（非复跑 status=valid）。"""
    out = {}
    for run in norm:
        if (
            not run["superseded"]
            and not run["rerun"]
            and run["engine"] == "rust"
            and run["demand_id"] == did
            and run["arm_id"] == aid
            and run["status"] == "valid"
            and run["seed"] is not None
        ):
            out[str(run["seed"])] = _metric_value(run, metric_id)
    return out


def _cell_repeat_values(
    norm: list[dict[str, Any]], did: str, aid: str, metric_id: str, repeats: Sequence[str]
) -> tuple[list[float], list[str]]:
    """某单元某指标的 Java 重复样本（按 repeat_labels 完整收集）；返回 (样本, 缺失标签)。"""
    found = {}
    for run in norm:
        if (
            not run["superseded"]
            and not run["rerun"]
            and run["engine"] == "java"
            and run["demand_id"] == did
            and run["arm_id"] == aid
            and run["status"] == "valid"
            and run["repeat"] is not None
        ):
            found[str(run["repeat"])] = _metric_value(run, metric_id)
    values, missing = [], [str(label) for label in repeats if found.get(str(label)) is None]
    if not missing:
        values = [found[str(label)] for label in repeats]
    return values, missing


def analyze_matrix(
    runs: Any,
    profile: ExperimentProfile,
    *,
    preregistration: Any = None,
    fingerprints: Any = None,
    pairwise_metrics: Sequence[str] = ("mean_network_edge_travel_time_s", "zone_mean_speed_ms"),
) -> dict[str, Any]:
    """组合门禁、效应表、方向/排序判定与配对明细，输出可被 report 渲染的完整分析字典。
    Rust 3 种子按同种子配对；Java 9 重复为两组独立样本 Welch；跨引擎不配对。v2 primary 与 end_policy 缺省; 兼容 v1；demand_classes 与 verdict 仅由主指标驱动，次级指标（如 zone_mean_speed_ms）只描述。
    """
    norm = _normalize_runs(runs, profile)
    gates_result = _evaluate_normalized(norm, profile, preregistration=preregistration, fingerprints=fingerprints)
    demands, arms = list(profile.demands), list(profile.arms)
    primary = "mean_network_edge_travel_time_s"
    metric_list = list(dict.fromkeys((primary, *pairwise_metrics)))
    pair_defs = [(arms[i], arms[j]) for i in range(len(arms)) for j in range(i + 1, len(arms))]
    ref_arm = next((a for a in arms if a.reference), arms[0] if arms else None)
    direction_keys = [
        (a.limit_kmh, b.limit_kmh) for a, b in pair_defs if ref_arm is not None and a.id == ref_arm.id
    ] or [(a.limit_kmh, b.limit_kmh) for a, b in pair_defs[:2]]
    repeats, seeds = [str(x) for x in profile.runs.java_repeats], [str(x) for x in profile.runs.rust_seeds]
    pairs = {}
    primary_relations = {}
    for demand in demands:
        did = str(demand.get("id"))
        pairs[did] = {}
        for metric_id in metric_list:
            details, rel_map = [], {}
            for arm_a, arm_b in pair_defs:
                ra, rb = (
                    _cell_seed_values(norm, did, arm_a.id, metric_id),
                    _cell_seed_values(norm, did, arm_b.id, metric_id),
                )
                diffs = [
                    (ra[s] - rb[s]) if s in ra and s in rb and ra[s] is not None and rb[s] is not None else None
                    for s in seeds
                ]
                rust_effect = rust_effect_resolved(diffs)
                ja, miss_a = _cell_repeat_values(norm, did, arm_a.id, metric_id, repeats)
                jb, miss_b = _cell_repeat_values(norm, did, arm_b.id, metric_id, repeats)
                java_effect = java_effect_resolved(ja, jb) if not miss_a and not miss_b else "undetermined"
                try:
                    welch = welch_ci_95(ja, jb) if not miss_a and not miss_b else None
                except (TypeError, ValueError):
                    welch = None
                relation = pair_relation(rust_effect, java_effect)
                rel_map[(arm_a.limit_kmh, arm_b.limit_kmh)] = relation
                details.append(
                    {
                        "pair": [arm_a.limit_kmh, arm_b.limit_kmh],
                        "arm_a": arm_a.id,
                        "arm_b": arm_b.id,
                        "rust_diffs": diffs,
                        "rust_effect": rust_effect,
                        "java_effect": java_effect,
                        "java_welch": welch,
                        "java_values_a": ja,
                        "java_values_b": jb,
                        "java_missing_a": miss_a,
                        "java_missing_b": miss_b,
                        "relation": relation,
                        "in_verdict": metric_id == primary,
                    }
                )
            pairs[did][metric_id] = details
            if metric_id == primary:
                primary_relations[did] = rel_map
    demand_classes = {
        did: classify_demand(primary_relations.get(did, {}), direction_keys) for did in gates_result["D_valid"]
    }
    verdict = overall_verdict(gates_result, demand_classes)
    effect_table = compute_effect_table(runs, profile)

    def _summary(run: dict[str, Any]) -> dict[str, Any]:
        """失败/复跑摘要（JSON 友好）。"""
        return {
            "index": run["index"],
            "run_id": run["run_id"],
            "engine": run["engine"],
            "demand_id": run["demand_id"],
            "arm_id": run["arm_id"],
            "seed": run["seed"],
            "repeat": run["repeat"],
            "status": run["status"],
            "errors": list(run["errors"]),
            "rerun": run["rerun"],
            "superseded": run["superseded"],
        }

    failed = [_summary(r) for r in norm if not r["superseded"] and (r["status"] != "valid" or r["errors"])]
    reruns = [_summary(r) for r in norm if r["rerun"] or r["superseded"]]
    ledgers, run_rows = [], []
    for run in norm:
        if run["superseded"]:
            continue
        led, gi = run["ledger"], run["gate_inputs"]
        ledgers.append(
            {
                "index": run["index"],
                "run_id": run["run_id"],
                "engine": run["engine"],
                "demand_id": run["demand_id"],
                "arm_id": run["arm_id"],
                "seed": run["seed"],
                "repeat": run["repeat"],
                "rerun": run["rerun"],
                "entered": led.get("entered", gi.get("entered")),
                "present_start": led.get("present_start", gi.get("present_start")),
                "exits": led.get("exits", gi.get("exits")),
                "present_end": led.get("present_end", gi.get("present_end")),
                "remaining_end": led.get("remaining_end", gi.get("remaining_end")),
                "truncated": led.get("truncated", gi.get("truncated")),
                "conservation_ok": led.get("conservation_ok", gi.get("conservation_ok")),
                "per_window_exits": led.get("per_window_exits", gi.get("per_window_exits")),
                "last_exit_tick": led.get("last_exit_tick", gi.get("last_exit_tick")),
                "per_edge_exit_counts": led.get("per_edge_exit_counts", gi.get("per_edge_exit_counts")),
                "ledger_issues": list(led.get("ledger_issues", [])),
            }
        )
        run_rows.append(
            {
                "index": run["index"],
                "run_id": run["run_id"],
                "engine": run["engine"],
                "demand_id": run["demand_id"],
                "arm_id": run["arm_id"],
                "seed": run["seed"],
                "repeat": run["repeat"],
                "rerun": run["rerun"],
                "status": run["status"],
                "errors": list(run["errors"]),
                "primary_metric": _metric_value(run, primary),
                "zone_mean_speed_ms": _metric_value(run, "zone_mean_speed_ms"),
                "conservation_ok": led.get("conservation_ok", gi.get("conservation_ok")),
                "truncated": led.get("truncated", gi.get("truncated")),
                "remaining_end": led.get("remaining_end", gi.get("remaining_end")),
                "exits": led.get("exits", gi.get("exits")),
            }
        )
    engine_fps: dict[str, list[str]] = {}
    for run in norm:
        if not run["superseded"] and run["engine_sha256"]:
            bucket = engine_fps.setdefault(run["engine"], [])
            if run["engine_sha256"] not in bucket:
                bucket.append(run["engine_sha256"])
    for bucket in engine_fps.values():
        bucket.sort()
    primary_ids = set(_primary_demand_ids(profile))
    excluded = [
        {"demand_id": did, "primary": did in primary_ids, "reasons": list(row["reasons"])}
        for did, row in gates_result["per_demand"].items()
        if not row["valid"]
    ]
    return {
        "network_id": profile.network.network_id,
        "primary_metric": primary,
        "pairwise_metrics": metric_list,
        "gates": gates_result,
        "D_valid": list(gates_result["D_valid"]),
        "demand_classes": demand_classes,
        "pairs": pairs,
        "effect_table": effect_table,
        "verdict": verdict,
        "excluded_demands": excluded,
        "failed_runs": failed,
        "rerun_records": reruns,
        "ledgers": ledgers,
        "run_rows": run_rows,
        "engine_fingerprints": engine_fps,
    }
