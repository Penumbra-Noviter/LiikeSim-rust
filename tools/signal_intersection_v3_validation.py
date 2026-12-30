"""v3 signal-intersection evaluator for a higher symmetric demand."""
from __future__ import annotations

from collections import defaultdict
from typing import Any, Mapping

from tools import signal_intersection_v2_validation as base

__all__ = ["NET_REL", "network_static_checks", "summarize_run", "evaluate"]

NET_REL = "networks/signalized_intersection_high_demand.xml"
CONTROL_T = 100.0
RESTORE_T = 200.0


def network_static_checks(net_path):
    """Reuse topology checks while v3 owns a separate demand network."""
    return base.network_static_checks(net_path)


def _merge_windows(run: Mapping[str, Any], names: tuple[str, ...]) -> dict[str, Any]:
    source = run.get("window_stats") or {}
    lane_samples: dict[str, int] = defaultdict(int)
    edge_transitions: dict[str, int] = defaultdict(int)
    edge_stopped: dict[str, int] = defaultdict(int)
    speed_weight: dict[str, float] = defaultdict(float)
    speed_weight_n: dict[str, int] = defaultdict(int)
    for name in names:
        item = source.get(name) or {}
        for key, value in (item.get("lane_samples") or {}).items():
            lane_samples[str(key)] += int(value)
        for key, value in (item.get("edge_transitions") or {}).items():
            edge_transitions[str(key)] += int(value)
        for key, value in (item.get("edge_stopped_samples") or {}).items():
            edge_stopped[str(key)] += int(value)
        for key, value in (item.get("edge_mean_speed") or {}).items():
            if value is None:
                continue
            weight = sum(int(v) for k, v in (item.get("lane_samples") or {}).items()
                         if str(k).startswith(f"{key}:"))
            weight = max(weight, 1)
            speed_weight[str(key)] += float(value) * weight
            speed_weight_n[str(key)] += weight
    return {
        "lane_samples": dict(lane_samples),
        "edge_transitions": dict(edge_transitions),
        "edge_stopped_samples": dict(edge_stopped),
        "edge_mean_speed": {key: speed_weight[key] / speed_weight_n[key] for key in speed_weight},
    }


def _with_aliases(run: Mapping[str, Any]) -> dict[str, Any]:
    copied = dict(run)
    windows = dict(run.get("window_stats") or {})
    windows["ew_red_ns_green"] = _merge_windows(run, ("ew_red_ns_green_1", "ew_red_ns_green_2"))
    windows["pre_ew_green"] = _merge_windows(run, ("pre_ew_green_1", "pre_ew_green_2"))
    copied["window_stats"] = windows
    return copied


def summarize_run(run: dict[str, Any]) -> dict[str, Any]:
    """Summarize a run after aggregating the two pre-control observation windows."""
    return base.base.summarize_run(_with_aliases(run))


def evaluate(
    static: dict[str, Any], traj: dict[str, Any],
    rust_runs: dict[str, dict[str, Any]],
    java_runs: dict[str, dict[str, Any]] | None = None,
) -> dict[str, Any]:
    """Apply v2 behavior checks to the higher-demand network."""
    rust = {key: _with_aliases(value) for key, value in rust_runs.items()}
    java = {key: _with_aliases(value) for key, value in (java_runs or {}).items()} if java_runs else None
    return base.base.evaluate(static, traj, rust, java, control_t=CONTROL_T, restore_t=RESTORE_T)
