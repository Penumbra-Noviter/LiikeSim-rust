"""Shared per-task experiment record (ADR-22).

One JSON record per experiment task.  The runner writes it atomically at every
state transition; the analyzer and the GUI read the same file.  ``config`` is
the planned configuration, ``effective`` is what actually took effect in the
run output.  A ``done`` record is only valid after validation passed.
"""
from __future__ import annotations

import json
import math
import os
import tempfile
from datetime import datetime
from pathlib import Path

__all__ = [
    "SCHEMA_VERSION",
    "STATUSES",
    "PROFILES",
    "FORMAL_TIMING",
    "ENGINES",
    "now_iso",
    "task_id_for",
    "profile_for",
    "new_task",
    "validate_task",
    "write_task_atomic",
    "read_task",
    "set_status",
    "summarize_effective",
]

SCHEMA_VERSION = 1
STATUSES = ("queued", "running", "validating", "done", "failed", "cancelled")
PROFILES = ("formal", "smoke")
ENGINES = ("rust", "java")
_DEFAULTS = json.loads(
    Path(__file__).with_name("plan_defaults.json").read_text(encoding="utf-8")
)
FORMAL_TIMING = {
    key: value for key, value in _DEFAULTS["timing"].items() if key != "fixed"
}
_CONFIG_KEYS = (
    "net",
    "net_sha256",
    "demand_pct",
    "speed_kmh",
    "client_seed",
    "sim_seed",
    "sim_seed_controlled",
    "repeat",
    "port",
    "time_step",
    "preheat",
    "ctr_period",
    "max_sim_time",
    "throughput_edge",
    "init_speed",
    "fixed_speed_limit",
    "client_mode",
)


def now_iso() -> str:
    """Local ISO-8601 timestamp with seconds precision."""
    return datetime.now().astimezone().isoformat(timespec="seconds")


def task_id_for(engine: str, demand: int, sim_seed: object, speed: int, repeat: int = 1) -> str:
    """Stable task identifier (engine + demand + simulation seed + speed + repeat)."""
    return f"{engine}_d{int(demand)}_s{sim_seed}_v{int(speed)}_r{int(repeat)}"


def profile_for(config: dict) -> str:
    """``formal`` only for the frozen standard timing; everything else is smoke."""
    for key, expected in FORMAL_TIMING.items():
        value = config.get(key)
        if isinstance(value, bool) or not isinstance(value, (int, float)):
            return "smoke"
        if not math.isclose(float(value), float(expected), rel_tol=0.0, abs_tol=1e-9):
            return "smoke"
    if config.get("client_mode") != "fixed":
        return "smoke"
    return "formal"


def new_task(
    experiment_id: str,
    engine: str,
    config: dict,
    build: dict,
    output_dir: str | Path,
    *,
    profile: str | None = None,
) -> dict:
    """Build a queued task record; raises ``ValueError`` when invalid."""
    if engine not in ENGINES:
        raise ValueError(f"unknown engine {engine!r}")
    record = {
        "schema_version": SCHEMA_VERSION,
        "experiment_id": str(experiment_id),
        "task_id": task_id_for(
            engine,
            config["demand_pct"],
            config["sim_seed"],
            config["speed_kmh"],
            config.get("repeat", 1),
        ),
        "engine": engine,
        "profile": profile if profile is not None else profile_for(config),
        "config": dict(config),
        "build": dict(build),
        "output_dir": str(Path(output_dir)),
        "status": "queued",
        "exit_code": None,
        "validation": {"ok": False, "errors": [], "checked_at": None},
        "effective": {},
        "error": None,
        "started_at": None,
        "ended_at": None,
        "wall_seconds": None,
    }
    problems = validate_task(record)
    if problems:
        raise ValueError("invalid task record: " + "; ".join(problems))
    return record


def _is_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _is_finite_number(value: object) -> bool:
    return (
        isinstance(value, (int, float))
        and not isinstance(value, bool)
        and math.isfinite(float(value))
    )


def validate_task(record: object) -> list[str]:
    """Return a list of schema / consistency problems (empty = valid)."""
    errors: list[str] = []
    if not isinstance(record, dict):
        return ["record must be a JSON object"]
    if record.get("schema_version") != SCHEMA_VERSION:
        errors.append(f"schema_version must be {SCHEMA_VERSION}")
    for key in ("experiment_id", "task_id"):
        value = record.get(key)
        if not isinstance(value, str) or not value.strip():
            errors.append(f"{key} must be a non-empty string")
    engine = record.get("engine")
    if engine not in ENGINES:
        errors.append(f"engine must be one of {ENGINES}")
    profile = record.get("profile")
    if profile not in PROFILES:
        errors.append(f"profile must be one of {PROFILES}")
    status = record.get("status")
    if status not in STATUSES:
        errors.append(f"status must be one of {STATUSES}")
    config = record.get("config")
    if not isinstance(config, dict):
        errors.append("config must be an object")
        config = {}
    else:
        for key in _CONFIG_KEYS:
            if key not in config:
                errors.append(f"config.{key} is required")
        if not isinstance(config.get("sim_seed_controlled"), bool):
            errors.append("config.sim_seed_controlled must be a bool")
        if engine == "java" and config.get("sim_seed_controlled") is not False:
            errors.append("java simulation seed must be declared uncontrollable")
        if engine == "java" and config.get("sim_seed") != "uncontrolled":
            errors.append("java sim_seed must be 'uncontrolled'")
        if config.get("sim_seed") == "uncontrolled" and config.get("sim_seed_controlled") is not False:
            errors.append("uncontrolled sim_seed requires sim_seed_controlled=false")
        for key in ("demand_pct", "speed_kmh", "client_seed", "repeat", "port", "throughput_edge"):
            if key in config and not _is_int(config[key]):
                errors.append(f"config.{key} must be an integer")
        for key in (
            "time_step",
            "preheat",
            "ctr_period",
            "max_sim_time",
            "init_speed",
            "fixed_speed_limit",
        ):
            if key in config and not _is_finite_number(config[key]):
                errors.append(f"config.{key} must be a finite number")
        if profile == "formal" and profile_for(config) != "formal":
            errors.append("profile formal requires the frozen standard timing and fixed mode")
        if profile == "smoke" and profile_for(config) == "formal":
            errors.append("standard timing must be recorded as formal, not smoke")
    if not isinstance(record.get("build"), dict):
        errors.append("build must be an object")
    output_dir = record.get("output_dir")
    if not isinstance(output_dir, str) or not output_dir.strip():
        errors.append("output_dir must be a non-empty string")
    exit_code = record.get("exit_code")
    if exit_code is not None and not _is_int(exit_code):
        errors.append("exit_code must be an integer or null")
    validation = record.get("validation")
    if not isinstance(validation, dict):
        errors.append("validation must be an object")
    else:
        if not isinstance(validation.get("ok"), bool):
            errors.append("validation.ok must be a bool")
        errors_list = validation.get("errors")
        if not isinstance(errors_list, list) or any(not isinstance(e, str) for e in errors_list):
            errors.append("validation.errors must be a list of strings")
        if validation.get("ok") and validation.get("errors"):
            errors.append("validation.ok=true requires an empty errors list")
    effective = record.get("effective")
    if not isinstance(effective, dict):
        errors.append("effective must be an object")
    error = record.get("error")
    if error is not None and not isinstance(error, str):
        errors.append("error must be a string or null")
    for key in ("started_at", "ended_at"):
        value = record.get(key)
        if value is not None and not isinstance(value, str):
            errors.append(f"{key} must be a string or null")
    wall = record.get("wall_seconds")
    if wall is not None and (not _is_finite_number(wall) or float(wall) < 0):
        errors.append("wall_seconds must be a non-negative finite number or null")
    if status == "done":
        if not isinstance(validation, dict) or validation.get("ok") is not True:
            errors.append("done requires validation.ok=true")
        if exit_code != 0:
            errors.append("done requires exit_code=0")
        if error is not None:
            errors.append("done requires error=null")
    return errors


def write_task_atomic(path: str | Path, record: dict) -> None:
    """Validate then replace ``path`` atomically; never leaves a half record."""
    problems = validate_task(record)
    if problems:
        raise ValueError("invalid task record: " + "; ".join(problems))
    target = Path(path)
    target.parent.mkdir(parents=True, exist_ok=True)
    text = json.dumps(record, ensure_ascii=False, indent=2, allow_nan=False) + "\n"
    fd, tmp_name = tempfile.mkstemp(prefix=".task.", suffix=".tmp", dir=str(target.parent))
    tmp = Path(tmp_name)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as handle:
            handle.write(text)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(tmp, target)
    except BaseException:
        try:
            tmp.unlink()
        except OSError:
            pass
        raise


def read_task(path: str | Path) -> dict:
    """Read and validate a task record."""
    record = json.loads(Path(path).read_text(encoding="utf-8-sig"))
    problems = validate_task(record)
    if problems:
        raise ValueError("invalid task record: " + "; ".join(problems))
    return record


def set_status(
    record: dict,
    status: str,
    *,
    exit_code: int | None = None,
    error: str | None = None,
    validation: dict | None = None,
    effective: dict | None = None,
    started_at: str | None = None,
    ended_at: str | None = None,
    wall_seconds: float | None = None,
) -> dict:
    """Apply a state transition in place and return the record."""
    record["status"] = status
    if exit_code is not None:
        record["exit_code"] = exit_code
    if error is not None:
        record["error"] = error
    if validation is not None:
        record["validation"] = validation
    if effective is not None:
        record["effective"] = effective
    if started_at is not None:
        record["started_at"] = started_at
    if ended_at is not None:
        record["ended_at"] = ended_at
    if wall_seconds is not None:
        record["wall_seconds"] = wall_seconds
    problems = validate_task(record)
    if problems:
        raise ValueError("invalid task record: " + "; ".join(problems))
    return record


def _finite(value: object) -> float:
    return float(value) if _is_finite_number(value) else 0.0


def summarize_effective(
    client_config: dict, windows: list[dict], *, sim_seed_controlled: bool
) -> dict:
    """Extract the values that actually took effect (planned vs effective).

    ``sim_seed_controlled`` comes from the task config (engine capability:
    Rust controls LS_SEED, Java declares uncontrolled). The training client's
    own ``simulator_seed_controlled`` key is hardcoded False and must not be
    used as the task's seed-control verdict.
    """
    if not windows:
        return {"windows": 0}
    actions = sorted({int(w.get("action", -1)) for w in windows})
    limits = sorted({_finite(w.get("speed_limit_kmh")) for w in windows})
    targets = sorted(
        {
            _finite((w.get("observation") or {}).get("lastTargetSpeedLimitKmh"))
            for w in windows
        }
    )
    broadcasts = sorted(
        {
            _finite((w.get("rsu_status") or {}).get("lastBroadcastSpeedLimitKmh"))
            for w in windows
        }
    )
    exits = sum(int(w.get("downstream_exit_count") or 0) for w in windows)
    return {
        "windows": len(windows),
        "window_start_first": _finite(windows[0].get("window_start")),
        "window_end_last": _finite(windows[-1].get("window_end")),
        "actions": actions,
        "speed_limits_kmh": limits,
        "target_speed_limits_kmh": targets,
        "broadcast_speed_limits_kmh": broadcasts,
        "downstream_exit_count": exits,
        "client_mode": client_config.get("mode"),
        "time_step": _finite(client_config.get("time_step")),
        "preheat": _finite(client_config.get("preheat")),
        "ctr_period": _finite(client_config.get("ctr_period")),
        "max_sim_time": _finite(client_config.get("max_sim_time")),
        "throughput_edge": client_config.get("throughput_edge"),
        "fixed_speed_limit": _finite(client_config.get("fixed_speed_limit")),
        "init_speed": _finite(client_config.get("init_speed")),
        "client_seed": client_config.get("seed"),
        "rsu_id": client_config.get("rsu_id"),
        "simulator_seed_controlled": bool(sim_seed_controlled),
    }
