"""Shared fixed/feedback control policies and decision replay (T-978)."""
from __future__ import annotations

import math

__all__ = ["SPEED_LADDER", "normalize_policy", "action_for", "decide",
           "replay_decisions"]
SPEED_LADDER = (60.0, 70.0, 80.0, 90.0, 100.0, 108.0)


def _finite(value: object, name: str) -> float:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValueError(f"{name} must be a number")
    result = float(value)
    if not math.isfinite(result):
        raise ValueError(f"{name} must be finite")
    return result


def normalize_policy(spec: object) -> dict:
    """Validate a policy dict; only fixed and feedback rules are supported."""
    if not isinstance(spec, dict):
        raise ValueError("policy must be an object")
    kind = spec.get("type")
    if kind == "fixed":
        if set(spec) != {"type", "speed_kmh"}:
            raise ValueError("fixed policy requires exactly type and speed_kmh")
        speed = _finite(spec["speed_kmh"], "speed_kmh")
        if speed not in SPEED_LADDER:
            raise ValueError(f"speed_kmh must be one of {SPEED_LADDER}")
        return {"type": "fixed", "speed_kmh": speed}
    if kind == "feedback":
        if set(spec) != {"type", "low_ms", "high_ms"}:
            raise ValueError("feedback policy requires exactly type, low_ms, high_ms")
        low = _finite(spec["low_ms"], "low_ms")
        high = _finite(spec["high_ms"], "high_ms")
        if low <= 0 or high <= low:
            raise ValueError("feedback policy requires 0 < low_ms < high_ms")
        return {"type": "feedback", "low_ms": low, "high_ms": high}
    raise ValueError("policy.type must be fixed or feedback")


def action_for(speed_kmh: float) -> int:
    """Map a ladder speed to the trainer action index."""
    speed = _finite(speed_kmh, "speed_kmh")
    if speed not in SPEED_LADDER:
        raise ValueError(f"speed_kmh must be one of {SPEED_LADDER}")
    return SPEED_LADDER.index(speed)


def _step(current_kmh: float, delta: int) -> float:
    index = SPEED_LADDER.index(float(current_kmh))
    return SPEED_LADDER[max(0, min(len(SPEED_LADDER) - 1, index + delta))]


def decide(policy: dict, observation: object, current_kmh: float) -> tuple[int, float]:
    """Return (action index, next commanded km/h) for one window decision."""
    policy = normalize_policy(policy)
    current = _finite(current_kmh, "current_kmh")
    if current not in SPEED_LADDER:
        raise ValueError(f"current_kmh must be one of {SPEED_LADDER}")
    if policy["type"] == "fixed":
        next_kmh = policy["speed_kmh"]
    else:
        obs = observation if isinstance(observation, dict) else {}
        merge = obs.get("mergeMeanSpeedMs")
        if merge is None or isinstance(merge, bool) or not isinstance(merge, (int, float)) \
                or not math.isfinite(float(merge)):
            next_kmh = current
        elif float(merge) < policy["low_ms"]:
            next_kmh = _step(current, -1)
        elif float(merge) > policy["high_ms"]:
            next_kmh = _step(current, +1)
        else:
            next_kmh = current
    return action_for(next_kmh), next_kmh


def replay_decisions(windows: list[dict], reset_observation: object, policy: dict,
                     *, initial_kmh: float = 108.0) -> dict:
    """Replay the action sequence from logged observations; fail on mismatch."""
    policy = normalize_policy(policy)
    current = _finite(initial_kmh, "initial_kmh")
    observation = reset_observation
    expected: list[int] = []
    for index, record in enumerate(windows):
        action, current = decide(policy, observation, current)
        expected.append(action)
        observation = record.get("observation")
    actual = []
    for record in windows:
        try:
            actual.append(int(record.get("action", -1)))
        except (TypeError, ValueError):
            actual.append(-1)
    mismatches = [
        {"window": index, "expected": expected[index], "logged": actual[index]}
        for index in range(len(windows)) if expected[index] != actual[index]
    ]
    return {"ok": not mismatches and len(windows) > 0, "policy": policy,
            "windows": len(windows), "actions": expected, "mismatches": mismatches}
