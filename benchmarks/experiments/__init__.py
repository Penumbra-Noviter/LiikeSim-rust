"""V0.4.0 通用跨路网实验包：profile、需求变体、协议/服务生命周期与运行记录（仅标准库）。"""
from __future__ import annotations
from .analysis import analyze_matrix, classify_demand, compute_effect_table, evaluate_gates, java_effect_resolved, overall_verdict, pair_relation, rust_effect_resolved, welch_ci_95
from .metrics import compute_run_metrics, summarize_engine_samples
from .report import build_report, render_markdown, write_report
from .demand import (
    DemandError, DemandVariant, decode_network_bytes, derive_demand,
    derive_variant_from_volumes, encode_network_bytes, network_hashes,
    replace_car_input_volumes, scaled_volume, sha256_hex,
)
from .observer import (
    VEHICLE_ATTRIBUTES, RunRecord, load_run_record, observe_session,
    run_observation, write_run_record,
)
from .profile import (
    Arm, DemandInput, ExperimentProfile, METRIC_CATEGORIES, NetworkProfile,
    ProfileError, RunsSpec, TimingProfile, VslZone, load_profile,
    metric_contract, profile_from_preregistration,
)
from .protocol import (
    ProtocolError, SocketClosedError, connect, get_all_vehicles, get_edge_exit_lists,
    get_edge_ids, get_simulation_time, get_single_edge_info, is_start_success,
    set_rsu_speed_limit, start_simulation, step,
)
from .server import (
    PortBusyError, ServerError, ServerProcess, clean_env, ensure_port_variant,
    rust_env, start_server, start_with_retry,
)
__all__ = [
    "Arm", "DemandError", "DemandInput", "DemandVariant", "ExperimentProfile",
    "METRIC_CATEGORIES", "NetworkProfile", "PortBusyError", "ProfileError",
    "ProtocolError", "RunRecord", "RunsSpec", "ServerError", "ServerProcess",
    "SocketClosedError", "TimingProfile", "VEHICLE_ATTRIBUTES", "VslZone",
    "clean_env", "connect", "decode_network_bytes", "derive_demand",
    "derive_variant_from_volumes", "encode_network_bytes", "ensure_port_variant",
    "get_all_vehicles", "get_edge_exit_lists", "get_edge_ids", "get_simulation_time",
    "get_single_edge_info", "is_start_success", "load_profile", "load_run_record",
    "metric_contract", "network_hashes", "observe_session", "profile_from_preregistration",
    "replace_car_input_volumes", "run_observation", "rust_env", "scaled_volume",
    "set_rsu_speed_limit", "sha256_hex", "start_server", "start_simulation",
    "start_with_retry", "step", "analyze_matrix", "build_report", "classify_demand", "compute_effect_table", "compute_run_metrics", "evaluate_gates", "java_effect_resolved", "overall_verdict", "pair_relation", "render_markdown", "rust_effect_resolved", "summarize_engine_samples", "welch_ci_95", "write_report",
    "write_run_record", "build_formal_tasks", "main", "run_formal", "run_smoke",
]


def __getattr__(name: str) -> object:
    """按需导出 cli 公开符号（避免 python -m 执行子模块时触发 runpy 预导入警告）。"""
    if name in ("build_formal_tasks", "main", "run_formal", "run_smoke"):
        from . import cli
        return getattr(cli, name)
    raise AttributeError(name)
