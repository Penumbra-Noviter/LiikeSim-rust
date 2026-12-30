"""v5 signal-intersection evaluator with recovery window aligned to the first EW green phase."""
from __future__ import annotations

from typing import Any

from tools import signal_intersection_v4_validation as base

__all__ = ["NET_REL", "network_static_checks", "summarize_run", "evaluate"]

NET_REL = "networks/signalized_intersection_asymmetric.xml"


def network_static_checks(net_path):
    """Reuse the frozen topology and signal checks for the asymmetric demand network."""
    return base.network_static_checks(net_path)


def summarize_run(run: dict[str, Any]) -> dict[str, Any]:
    """Reuse v4 window aggregation and characteristic checks."""
    return base.summarize_run(run)


def evaluate(
    static: dict[str, Any], traj: dict[str, Any],
    rust_runs: dict[str, dict[str, Any]],
    java_runs: dict[str, dict[str, Any]] | None = None,
) -> dict[str, Any]:
    """Apply the frozen v4 behavior checks to the aligned recovery observation window."""
    return base.evaluate(static, traj, rust_runs, java_runs)
