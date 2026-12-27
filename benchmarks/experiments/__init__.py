"""V0.4.0 通用跨路网实验包：profile 契约、指标契约与需求变体（仅标准库）。"""
from __future__ import annotations
from .demand import (
    DemandError, DemandVariant, decode_network_bytes, derive_demand,
    derive_variant_from_volumes, encode_network_bytes, network_hashes,
    replace_car_input_volumes, scaled_volume, sha256_hex,
)
from .profile import (
    Arm, DemandInput, ExperimentProfile, METRIC_CATEGORIES, NetworkProfile,
    ProfileError, RunsSpec, TimingProfile, VslZone, load_profile,
    metric_contract, profile_from_preregistration,
)
__all__ = [
    "Arm", "DemandError", "DemandInput", "DemandVariant", "ExperimentProfile",
    "METRIC_CATEGORIES", "NetworkProfile", "ProfileError", "RunsSpec", "TimingProfile",
    "VslZone", "decode_network_bytes", "derive_demand", "derive_variant_from_volumes",
    "encode_network_bytes", "load_profile", "metric_contract", "network_hashes",
    "profile_from_preregistration", "replace_car_input_volumes", "scaled_volume", "sha256_hex",
]
