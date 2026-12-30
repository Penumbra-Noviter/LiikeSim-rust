"""Offline TOST equivalence feasibility for the ramp_merging v4 development sample.

Reads the local ``runs/v040_formal_v4/metrics_by_run.csv`` archive and reports,
per demand/arm cell, the Rust-minus-Java difference, Welch 90%/95% intervals,
TOST verdicts at relative bounds, and equal per-arm sample sizes. Exploratory
and non-confirmatory; starts no simulation.
"""
from __future__ import annotations

import argparse
import csv
import hashlib
import io
import json
import math
import sys
from pathlib import Path
from statistics import NormalDist

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from benchmarks.experiments.analysis import welch_ci

__all__ = [
    "DEFAULT_CSV",
    "PREREG_PATH",
    "PRIMARY_METRIC",
    "BOUNDS_PCT",
    "TOST_ALPHA",
    "TARGET_POWER",
    "audit",
    "required_n_per_arm",
    "tost_verdict",
]

DEFAULT_CSV = ROOT / "runs/v040_formal_v4/metrics_by_run.csv"
PREREG_PATH = ROOT / "benchmarks/model_validation/ramp_cross_engine/preregistration_v4.json"
PRIMARY_METRIC = "mean_network_edge_travel_time_s"
SECONDARY_METRICS = ("zone_mean_speed_ms", "exits")
BOUNDS_PCT = (2.0, 5.0, 10.0)
TOST_ALPHA = 0.05
TARGET_POWER = 0.80
_Z_ONE_SIDED = NormalDist().inv_cdf(1.0 - TOST_ALPHA)
_NORMAL = NormalDist()


def _flag(value: str) -> bool:
    return str(value).strip().lower() == "true"


def _finite(value: float) -> bool:
    return math.isfinite(value)


def _number(row: dict[str, str], field: str) -> float:
    try:
        value = float(row[field])
    except (KeyError, TypeError, ValueError) as exc:
        raise ValueError(f"invalid numeric field {field!r} in run {row.get('run_id', '?')!r}") from exc
    if not _finite(value):
        raise ValueError(f"non-finite {field!r} in run {row.get('run_id', '?')!r}")
    return value


def _sample_sd(values: list[float]) -> float:
    mean = sum(values) / len(values)
    return math.sqrt(sum((value - mean) ** 2 for value in values) / (len(values) - 1))


def _tost_power(delta: float, diff: float, sd_rust: float, sd_java: float, n: int) -> float:
    variance = (sd_rust * sd_rust + sd_java * sd_java) / n
    if variance <= 0.0:
        return 1.0 if abs(diff) < delta else 0.0
    se = math.sqrt(variance)
    return (
        _NORMAL.cdf((delta - diff) / se - _Z_ONE_SIDED)
        + _NORMAL.cdf((delta + diff) / se - _Z_ONE_SIDED)
        - 1.0
    )


def required_n_per_arm(delta: float, diff: float, sd_rust: float, sd_java: float) -> int | None:
    """Equal per-arm n for target TOST power (normal approximation); None when |diff| >= delta."""
    if not _finite(delta) or delta <= 0.0:
        raise ValueError("delta must be positive and finite")
    if not all(_finite(value) for value in (diff, sd_rust, sd_java)):
        raise ValueError("diff and standard deviations must be finite")
    if sd_rust < 0.0 or sd_java < 0.0:
        raise ValueError("standard deviations must be non-negative")
    if abs(diff) >= delta:
        return None
    if _tost_power(delta, diff, sd_rust, sd_java, 2) >= TARGET_POWER:
        return 2
    lo, hi = 2, 4
    while _tost_power(delta, diff, sd_rust, sd_java, hi) < TARGET_POWER:
        lo, hi = hi, hi * 2
        if hi > 10**300:
            raise ValueError("required n exceeds the representable search range")
    while lo + 1 < hi:
        mid = (lo + hi) // 2
        if _tost_power(delta, diff, sd_rust, sd_java, mid) >= TARGET_POWER:
            hi = mid
        else:
            lo = mid
    return hi


def tost_verdict(ci_low: float, ci_high: float, diff: float, delta: float) -> str:
    """Classify a TOST result from the 90% CI, point estimate and absolute bound."""
    if not _finite(delta) or delta <= 0.0:
        raise ValueError("delta must be positive and finite")
    if ci_low > -delta and ci_high < delta:
        return "equivalent"
    if abs(diff) >= delta:
        return "not_equivalent"
    if ci_low >= delta or ci_high <= -delta:
        return "not_equivalent"
    return "insufficient_evidence"


def _descriptive(rust: list[float], java: list[float]) -> dict:
    ci90 = welch_ci(rust, java, alpha=0.10)
    mean_java = ci90["mean_b"]
    rel_pct = 100.0 * ci90["diff"] / mean_java if mean_java != 0.0 else None
    return {
        "rust_n": len(rust),
        "rust_mean": ci90["mean_a"],
        "rust_sd": _sample_sd(rust),
        "java_n": len(java),
        "java_mean": mean_java,
        "java_sd": _sample_sd(java),
        "diff": ci90["diff"],
        "rel_pct": rel_pct,
        "se": ci90["se"],
        "df": ci90["df"],
        "ci90_low": ci90["ci_low"],
        "ci90_high": ci90["ci_high"],
    }


def _load_end_policies(prereg_path: Path | None) -> dict[str, str]:
    if prereg_path is None:
        return {}
    path = Path(prereg_path)
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except OSError as exc:
        raise ValueError(f"cannot read preregistration {path}: {exc}") from exc
    demands = data.get("demands") if isinstance(data, dict) else None
    if not isinstance(demands, list):
        raise ValueError(f"preregistration {path} lacks a demands list")
    policies: dict[str, str] = {}
    for item in demands:
        if isinstance(item, dict) and isinstance(item.get("id"), str) and isinstance(item.get("end_policy"), str):
            policies[item["id"]] = item["end_policy"]
    if not policies:
        raise ValueError(f"preregistration {path} has no demand end_policy entries")
    return policies


def audit(csv_path: Path | str = DEFAULT_CSV, prereg_path: Path | str | None = PREREG_PATH) -> dict:
    """Compute the exploratory TOST feasibility summary from a v4-like metrics CSV."""
    path = Path(csv_path)
    raw = path.read_bytes()
    rows = list(csv.DictReader(io.StringIO(raw.decode("utf-8-sig"))))
    if not rows:
        raise ValueError("metrics CSV is empty")
    policies = _load_end_policies(Path(prereg_path) if prereg_path is not None else None)
    prereg_sha = hashlib.sha256(Path(prereg_path).read_bytes()).hexdigest() if prereg_path is not None else None

    seen_ids: set[str] = set()
    used: list[dict[str, str]] = []
    rerun_excluded = 0
    invalid_excluded = 0
    conservation_failures: list[str] = []
    truncated: list[dict] = []
    for row in rows:
        run_id = row.get("run_id", "")
        if not run_id:
            raise ValueError("row without run_id")
        if run_id in seen_ids:
            raise ValueError(f"duplicate run_id: {run_id}")
        seen_ids.add(run_id)
        if _flag(row.get("rerun", "False")):
            rerun_excluded += 1
            continue
        if row.get("status") != "valid":
            invalid_excluded += 1
            continue
        demand_id = row.get("demand_id", "")
        if policies and demand_id not in policies:
            raise ValueError(f"run {run_id} has demand_id {demand_id!r} absent from preregistration")
        if not _flag(row.get("conservation_ok", "False")):
            conservation_failures.append(run_id)
        if _flag(row.get("truncated", "False")) or _number(row, "remaining_end") > 0.0:
            if policies.get(demand_id) == "require_empty":
                raise ValueError(
                    f"run {run_id} is truncated or has remaining vehicles on require_empty demand {demand_id}"
                )
            truncated.append({
                "run_id": run_id,
                "demand_id": demand_id,
                "arm_id": row["arm_id"],
                "remaining_end": _number(row, "remaining_end"),
            })
        used.append(row)

    if invalid_excluded:
        raise ValueError(f"dataset contains {invalid_excluded} non-valid non-rerun rows")
    if conservation_failures:
        raise ValueError(f"conservation_ok is false for {len(conservation_failures)} runs")
    if not used:
        raise ValueError("no usable rows")

    groups: dict[tuple[str, str], dict[str, dict[str, list[float]]]] = {}
    order: list[tuple[str, str]] = []
    for row in used:
        key = (row["demand_id"], row["arm_id"])
        if key not in groups:
            groups[key] = {engine: {metric: [] for metric in ("primary",) + SECONDARY_METRICS}
                           for engine in ("rust", "java")}
            order.append(key)
        engine = row.get("engine")
        if engine not in ("rust", "java"):
            raise ValueError(f"unsupported engine {engine!r} in run {row['run_id']!r}")
        groups[key][engine]["primary"].append(_number(row, "primary_metric"))
        for metric in SECONDARY_METRICS:
            groups[key][engine][metric].append(_number(row, metric))

    cells: list[dict] = []
    for demand_id, arm_id in order:
        rust_primary = groups[(demand_id, arm_id)]["rust"]["primary"]
        java_primary = groups[(demand_id, arm_id)]["java"]["primary"]
        if len(rust_primary) < 2 or len(java_primary) < 2:
            raise ValueError(f"cell {demand_id}/{arm_id} needs at least two runs per engine")
        if sum(java_primary) / len(java_primary) <= 0.0:
            raise ValueError(f"cell {demand_id}/{arm_id} has non-positive Java primary mean")
        stats = _descriptive(rust_primary, java_primary)
        ci95 = welch_ci(rust_primary, java_primary, alpha=0.05)
        sd_rust, sd_java = stats["rust_sd"], stats["java_sd"]
        bounds: dict[str, dict] = {}
        for pct in BOUNDS_PCT:
            delta_abs = abs(stats["java_mean"]) * pct / 100.0
            bounds[f"{pct:g}"] = {
                "pct": pct,
                "delta_abs": delta_abs,
                "verdict": tost_verdict(stats["ci90_low"], stats["ci90_high"], stats["diff"], delta_abs),
                "required_n_zero_diff": required_n_per_arm(delta_abs, 0.0, sd_rust, sd_java),
                "required_n_observed_diff": required_n_per_arm(delta_abs, stats["diff"], sd_rust, sd_java),
            }
        secondary: dict[str, dict] = {}
        for metric in SECONDARY_METRICS:
            rust_values = groups[(demand_id, arm_id)]["rust"][metric]
            java_values = groups[(demand_id, arm_id)]["java"][metric]
            if len(rust_values) >= 2 and len(java_values) >= 2:
                secondary[metric] = _descriptive(rust_values, java_values)
        cells.append({
            "demand_id": demand_id,
            "arm_id": arm_id,
            "primary_metric": PRIMARY_METRIC,
            **stats,
            "ci95_low": ci95["ci_low"],
            "ci95_high": ci95["ci_high"],
            "bounds": bounds,
            "secondary": secondary,
        })

    summary: dict[str, dict] = {}
    for pct in BOUNDS_PCT:
        key = f"{pct:g}"
        counts = {"equivalent": 0, "insufficient_evidence": 0, "not_equivalent": 0}
        unattainable = 0
        for cell in cells:
            bound = cell["bounds"][key]
            counts[bound["verdict"]] += 1
            if bound["required_n_observed_diff"] is None:
                unattainable += 1
        summary[key] = {**counts, "required_n_unattainable_cells": unattainable}

    try:
        display_path = path.resolve().relative_to(ROOT).as_posix()
    except ValueError:
        display_path = str(path)
    try:
        prereg_display = Path(prereg_path).resolve().relative_to(ROOT).as_posix() if prereg_path is not None else None
    except ValueError:
        prereg_display = str(prereg_path) if prereg_path is not None else None
    return {
        "schema": "td356-tost-feasibility/v1",
        "scope": (
            "exploratory development-sample feasibility only; not a confirmatory "
            "equivalence test; no simulation, Java or training started"
        ),
        "data": {
            "csv": display_path,
            "sha256": hashlib.sha256(raw).hexdigest(),
            "preregistration": prereg_display,
            "preregistration_sha256": prereg_sha,
            "rows_total": len(rows),
            "rows_used": len(used),
            "rerun_excluded": rerun_excluded,
            "status_valid": True,
            "conservation_ok": len(used),
            "truncated_runs": truncated,
            "cells": len(cells),
        },
        "method": {
            "difference": "mean(rust) - mean(java); independent samples, no paired run ids",
            "ci": "Welch two-sided t interval; 90% CI (alpha=0.10) for TOST, 95% CI descriptive",
            "tost_one_sided_alpha": TOST_ALPHA,
            "bounds_pct": list(BOUNDS_PCT),
            "bounds_scale": "delta_abs = pct / 100 * |mean(java)|",
            "verdict_rule": (
                "equivalent if 90% CI inside [-delta_abs, +delta_abs]; "
                "not_equivalent if |diff| >= delta_abs or CI outside; else insufficient_evidence"
            ),
            "required_n": (
                "equal per-arm n, two independent groups, TOST one-sided alpha=0.05, "
                "normal approximation, target power=0.80; zero_diff uses diff=0, "
                "observed_diff uses the observed difference and is null when |diff| >= delta_abs"
            ),
        },
        "summary": summary,
        "cells": cells,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--csv", type=Path, default=DEFAULT_CSV)
    parser.add_argument("--out", type=Path, default=None)
    args = parser.parse_args()
    result = audit(args.csv)
    text = json.dumps(result, ensure_ascii=False, indent=2)
    if args.out is not None:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text + "\n", encoding="utf-8")
    else:
        print(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
