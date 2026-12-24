"""Single schedule contract for VSL producers and observers (TD-276).

A schedule is a contiguous list of ``{start_s, end_s, limit_kmh}`` segments on
the 0.1 s grid, starting at 0.  Producers validate it before writing a run;
Python and Rust readers keep their own independent check of the same schema.
"""
from __future__ import annotations

import json
import math
from pathlib import Path

__all__ = ["DT", "validate_schedule", "schedule_from_policy_log"]
DT = 0.1


def _number(value: object, name: str) -> float:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValueError(f"{name} must be a number")
    result = float(value)
    if not math.isfinite(result):
        raise ValueError(f"{name} must be finite")
    return result


def validate_schedule(raw: object) -> list[dict]:
    """Validate and normalize a contiguous 0.1 s schedule of RSU limit segments."""
    items = raw.get("segments") if isinstance(raw, dict) else raw
    if isinstance(raw, dict) and set(raw) - {"segments", "schema_version", "sample_dt"}:
        raise ValueError("schedule object has unknown keys")
    if not isinstance(items, list) or not items:
        raise ValueError("schedule must be a non-empty list of segments")
    result = []
    expected = 0.0
    for index, item in enumerate(items):
        if not isinstance(item, dict) or set(item) != {"start_s", "end_s", "limit_kmh"}:
            raise ValueError(f"segment {index} must have exactly start_s, end_s, limit_kmh")
        start = _number(item["start_s"], f"segment {index} start_s")
        end = _number(item["end_s"], f"segment {index} end_s")
        limit = _number(item["limit_kmh"], f"segment {index} limit_kmh")
        if end <= start or limit < 0:
            raise ValueError(f"segment {index} must have end > start and limit >= 0")
        for name, value in (("start_s", start), ("end_s", end)):
            ticks = round(value / DT)
            if abs(ticks * DT - value) > 1e-9:
                raise ValueError(f"segment {index} {name} must be a multiple of 0.1s")
        if abs(start - expected) > 1e-9:
            raise ValueError(f"segments must be contiguous from 0 (expected {expected}, got {start})")
        result.append({"start_s": start, "end_s": end, "limit_kmh": limit})
        expected = end
    return result


def schedule_from_policy_log(path: str | Path, preheat: float = 180.0) -> tuple[list[dict], dict]:
    """Translate window records from a T-978 policy log into a validated schedule."""
    records = [
        json.loads(line) for line in
        Path(path).read_text(encoding="utf-8-sig").splitlines() if line.strip()
    ]
    windows = sorted(
        [r for r in records if r.get("event") == "window"],
        key=lambda r: float(r["window_start"]),
    )
    if not windows:
        raise ValueError("policy log has no window records")
    segments = [{"start_s": 0.0, "end_s": float(preheat), "limit_kmh": 108.0}]
    for window in windows:
        try:
            start = _number(window["window_start"], "window_start")
            end = _number(window["window_end"], "window_end")
            limit = _number(window["speed_limit_kmh"], "speed_limit_kmh")
        except KeyError as exc:
            raise ValueError(f"policy log window missing {exc.args[0]}") from exc
        if abs(start - segments[-1]["end_s"]) > 1e-9:
            raise ValueError(f"non-contiguous window at {start}")
        segments.append({"start_s": start, "end_s": end, "limit_kmh": limit})
    schedule = validate_schedule(segments)
    return schedule, {"preheat_s": float(preheat), "max_s": schedule[-1]["end_s"]}
