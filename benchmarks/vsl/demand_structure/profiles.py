"""0.5.0 phase-2 highM demand time-structure profiles and derived networks.

Only the highM ``carInput`` time structure changes: each derived scenario
keeps the original per-entry total volume (mainline 2526, ramp 800) and the
same vehicle properties.  All network bytes are produced by rewriting the six
``<carInput>`` blocks in the decoded highM XML and re-wrapping base64.
"""
from __future__ import annotations

import base64
import re

__all__ = [
    "ROADS", "BASE_TOTALS", "END_TIME", "WINDOW_S", "HORIZON_S",
    "SCENARIO_ORDER", "SCENARIOS", "ARMS", "SEEDS",
    "profile_segments", "car_input_xml", "build_net",
    "planned_arrivals", "arm_plan", "schedule_limits",
]

ROADS = (1, 5)
BASE_TOTALS = {1: 2526, 5: 800}
END_TIME = 3610
WINDOW_S = 30
HORIZON_S = 3600
SCENARIO_ORDER = ("stagger", "ramp_pulse", "rapid_fall", "multi_cycle")
SEEDS = {
    "dev": [(i, 63000 + i, 73000 + i) for i in range(1, 4)],
    "confirm": [(i, 63100 + i, 73100 + i) for i in range(1, 6)],
}

# Profile tuples are (startTime, endTime, volume).  Every road profile covers
# 0..3610 contiguously and sums to the original per-entry volume.
PROFILES = {
    "stagger": {
        1: [(0, 900, 438), (900, 2700, 1650), (2700, 3610, 438)],
        5: [(0, 1200, 199), (1200, 3000, 500), (3000, 3610, 101)],
    },
    "ramp_pulse": {
        1: [(0, 900, 438), (900, 2700, 1650), (2700, 3610, 438)],
        5: [(0, 1500, 150), (1500, 2100, 500), (2100, 3610, 150)],
    },
    "rapid_fall": {
        1: [(0, 900, 438), (900, 2100, 1650), (2100, 3610, 438)],
        5: [(0, 900, 150), (900, 2100, 500), (2100, 3610, 150)],
    },
    "multi_cycle": {
        1: [(0, 600, 240), (600, 1200, 602), (1200, 1800, 240),
            (1800, 2400, 602), (2400, 3000, 240), (3000, 3610, 602)],
        5: [(0, 600, 78), (600, 1200, 189), (1200, 1800, 78),
            (1800, 2400, 188), (2400, 3000, 78), (3000, 3610, 189)],
    },
}

FEEDBACK_PLAN = {
    "mode": "feedback", "preheat_s": 180, "low_ms": 14, "high_ms": 17,
    "ladder_kmh": [60, 70, 80, 90, 100, 108], "initial_kmh": 108,
}


def _schedule(*segments: tuple[int, int, int]) -> dict:
    return {"mode": "schedule", "segments": [
        {"start_s": start, "end_s": end, "limit_kmh": limit}
        for start, end, limit in segments
    ]}


# First-round arms per roadmap phase 2: fixed 108, existing feedback rule and
# pre-timed short pulses (60 km/h for 120 s at frozen scenario-specific times).
ARMS = {
    "stagger": {
        "fixed108": _schedule((0, 3600, 108)),
        "feedback": FEEDBACK_PLAN,
        "pulse-1200": _schedule((0, 1200, 108), (1200, 1320, 60), (1320, 3600, 108)),
    },
    "ramp_pulse": {
        "fixed108": _schedule((0, 3600, 108)),
        "feedback": FEEDBACK_PLAN,
        "pulse-early": _schedule((0, 1320, 108), (1320, 1440, 60), (1440, 3600, 108)),
        "pulse-at": _schedule((0, 1500, 108), (1500, 1620, 60), (1620, 3600, 108)),
    },
    "rapid_fall": {
        "fixed108": _schedule((0, 3600, 108)),
        "feedback": FEEDBACK_PLAN,
        "pulse-1800": _schedule((0, 1800, 108), (1800, 1920, 60), (1920, 3600, 108)),
    },
    "multi_cycle": {
        "fixed108": _schedule((0, 3600, 108)),
        "feedback": FEEDBACK_PLAN,
        "pulse-900": _schedule((0, 900, 108), (900, 1020, 60), (1020, 3600, 108)),
    },
}

SCENARIOS = {
    sid: {
        "id": sid, "roads": PROFILES[sid], "arms": ARMS[sid],
        "pulse_start_s": {
            arm: next(seg["start_s"] for seg in plan["segments"]
                      if seg["limit_kmh"] != 108)
            for arm, plan in ARMS[sid].items()
            if plan["mode"] == "schedule"
            and any(seg["limit_kmh"] != 108 for seg in plan["segments"])
        },
    }
    for sid in SCENARIO_ORDER
}

_CAR_INPUT_RE = re.compile(rb"<carInput\b[^>]*>.*?</carInput>", re.S)


def profile_segments(scenario: str) -> dict[int, list[tuple[int, int, int]]]:
    """Return a validated deep copy of one scenario's road segments."""
    if scenario not in PROFILES:
        raise ValueError(f"unknown scenario: {scenario}")
    roads = {road: list(PROFILES[scenario][road]) for road in ROADS}
    for road, segments in roads.items():
        if not segments or segments[0][0] != 0 or segments[-1][1] != END_TIME:
            raise ValueError(f"{scenario} road {road} must cover 0..{END_TIME}")
        cursor = 0
        for start, end, volume in segments:
            if start != cursor or end <= start or volume <= 0:
                raise ValueError(f"{scenario} road {road} bad segment {start}-{end}")
            cursor = end
        if sum(volume for _, _, volume in segments) != BASE_TOTALS[road]:
            raise ValueError(f"{scenario} road {road} total volume changed")
    return roads


def _set_attr(opening: bytes, name: str, value: str) -> bytes:
    pattern = re.compile(rb'(\b' + name.encode() + rb'=")[^"]*(")')
    if len(pattern.findall(opening)) != 1:
        raise ValueError(f"carInput missing unique {name}")
    return pattern.sub(lambda m: m[1] + value.encode("utf-8") + m[2], opening, count=1)


def car_input_xml(source: bytes, scenario: str) -> bytes:
    """Decoded XML with the six highM carInput blocks replaced by the profile."""
    raw = bytes(source)
    xml = base64.b64decode(b"".join(raw.split()), validate=True)
    blocks = list(_CAR_INPUT_RE.finditer(xml))
    if len(blocks) != 6:
        raise ValueError(f"expected 6 highM carInput blocks, got {len(blocks)}")
    by_road: dict[int, list[tuple[bytes, bytes]]] = {road: [] for road in ROADS}
    for match in blocks:
        block = match.group(0)
        opening = block[: block.index(b">") + 1]
        road_match = re.search(rb'roadNo="(\d+)"', opening)
        if road_match is None:
            raise ValueError("carInput missing roadNo")
        road = int(road_match.group(1))
        if road not in by_road:
            raise ValueError(f"unexpected highM roadNo {road}")
        body = block[block.index(b">") + 1 : block.rindex(b"</carInput>")]
        by_road[road].append((opening, body))
    if any(len(entries) != 3 for entries in by_road.values()):
        raise ValueError("expected three original carInput blocks per highM road")
    # All blocks on one road share the same vehicle type except the OBU label.
    for road, entries in by_road.items():
        bodies = []
        for _, body in entries:
            normalized = re.sub(rb'obuSequence="[^"]+"', b'obuSequence="OBU"', body)
            normalized = re.sub(rb'\bbrand="[^"]+"', b'brand="OBU"', normalized)
            bodies.append(normalized)
        if len(set(bodies)) != 1:
            raise ValueError(f"road {road} vehicleProperties differ across periods")
    roads = profile_segments(scenario)
    pieces = []
    cino = 0
    for road in ROADS:
        template_opening, body = by_road[road][0]
        for start, end, volume in roads[road]:
            cino += 1
            opening = template_opening
            for name, value in (
                ("startTime", str(start)), ("endTime", str(end)),
                ("roadNo", str(road)), ("cino", str(cino)),
                ("ciName", f"车辆输入{cino}"), ("volume", str(volume)),
            ):
                opening = _set_attr(opening, name, value)
            pieces.append(opening + body + b"</carInput>")
    separator = xml[blocks[0].end() : blocks[1].start()]
    replacement = separator.join(pieces)
    changed = xml[: blocks[0].start()] + replacement + xml[blocks[-1].end() :]
    return changed


def build_net(source: bytes, scenario: str) -> bytes:
    """Return the base64-wrapped derived network bytes for one scenario."""
    return base64.b64encode(car_input_xml(source, scenario))


def planned_arrivals(scenario: str) -> dict:
    """Planned per-road segments and per-window expected arrivals.

    Bucket keys follow the simulator contract: a ``carInput(start,end,volume)``
    emits lambda = volume/(end-start+1) on seconds start+1..=end+1.  Values are
    deterministic means (the sampled counts depend on the demand seed).
    """
    roads = profile_segments(scenario)
    out = {"window_s": WINDOW_S, "horizon_s": HORIZON_S, "roads": {}}
    for road in ROADS:
        per_second: dict[int, float] = {}
        segments = []
        for start, end, volume in roads[road]:
            duration = end - start + 1
            lam = volume / duration
            segments.append({"start_s": start, "end_s": end, "volume": volume,
                             "duration_s": duration, "lambda_per_s": lam})
            for sec in range(start + 1, end + 2):
                if 1 <= sec <= HORIZON_S:
                    per_second[sec] = per_second.get(sec, 0.0) + lam
        windows = []
        for t in range(WINDOW_S, HORIZON_S + 1, WINDOW_S):
            windows.append(sum(per_second.get(sec, 0.0)
                               for sec in range(t - WINDOW_S + 1, t + 1)))
        out["roads"][str(road)] = {
            "segments": segments,
            "planned_total": sum(s["volume"] for s in segments),
            "planned_in_horizon": sum(per_second.values()),
            "window_planned": windows,
            "cumulative_planned": [sum(windows[: i + 1]) for i in range(len(windows))],
        }
    return out


def arm_plan(scenario: str, arm: str) -> dict:
    """Return the validated observer plan JSON for one scenario/arm."""
    if scenario not in ARMS or arm not in ARMS[scenario]:
        raise ValueError(f"unknown scenario/arm: {scenario}/{arm}")
    plan = ARMS[scenario][arm]
    if plan["mode"] == "schedule":
        segments = plan["segments"]
        if not segments or segments[0]["start_s"] != 0 or segments[-1]["end_s"] != HORIZON_S:
            raise ValueError("schedule must cover 0..3600")
        cursor = 0
        for segment in segments:
            if set(segment) != {"start_s", "end_s", "limit_kmh"}:
                raise ValueError("bad schedule segment keys")
            if segment["start_s"] != cursor or segment["end_s"] <= segment["start_s"]:
                raise ValueError("schedule segments must be contiguous")
            if segment["start_s"] % WINDOW_S or segment["end_s"] % WINDOW_S:
                raise ValueError("schedule boundaries must align to 30 s windows")
            if segment["limit_kmh"] < 0:
                raise ValueError("negative limit")
            cursor = segment["end_s"]
        return {"mode": "schedule",
                "segments": [dict(segment) for segment in segments]}
    if plan["mode"] == "feedback":
        if set(plan) != {"mode", "preheat_s", "low_ms", "high_ms", "ladder_kmh", "initial_kmh"}:
            raise ValueError("bad feedback plan keys")
        return {**plan, "ladder_kmh": list(plan["ladder_kmh"])}
    raise ValueError(f"unknown arm mode: {plan['mode']}")


def schedule_limits(plan: dict) -> list[float]:
    """Expected per-30-s-window limit for a schedule plan (120 windows)."""
    if plan["mode"] != "schedule":
        raise ValueError("not a schedule plan")
    limits = []
    for t in range(WINDOW_S, HORIZON_S + 1, WINDOW_S):
        for segment in plan["segments"]:
            if segment["start_s"] < t <= segment["end_s"]:
                limits.append(float(segment["limit_kmh"]))
                break
        else:
            raise ValueError(f"window {t} outside schedule")
    return limits
