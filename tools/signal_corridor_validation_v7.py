"""v7 signal-corridor sampler and cycle-level evaluator.

Keeps the v1 corridor network, demand, arms and control events unchanged while:
- observing phases for the full 360 s duration;
- recording per-cycle approach/eligible/late/unserved service classification;
- extending the recovery judgement to cycles 5-7 and including offset10 service.
"""
from __future__ import annotations

import json
import math
import os
import time
from collections import Counter
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any

from benchmarks.experiments.protocol import (
    ProtocolError, connect, get_all_vehicles, get_edge_ids, get_simulation_time, step,
)
from benchmarks.experiments.server import start_server, start_with_retry
from benchmarks.model_validation.synthetic.matrix import evidence as ev
from tools import signal_corridor_validation as base_corridor

__all__ = [
    "NET_REL", "build_corridor_cycles", "build_network_xml", "evaluate_matrix",
    "network_static_checks", "run_protocol_session", "summarize_run",
]

NET_REL = base_corridor.NET_REL

_DEFAULT_LINKS = {
    "1->2": {"approach_edge": 1, "node": 1, "phase": 1},
    "2->3": {"approach_edge": 2, "node": 2, "phase": 1},
    "4->5": {"approach_edge": 4, "node": 1, "phase": 2},
    "6->7": {"approach_edge": 6, "node": 2, "phase": 2},
}


def build_network_xml(*, downstream_offset: int = 0) -> str:
    """Delegate canonical corridor generation to the frozen v1 builder."""
    return base_corridor.build_network_xml(downstream_offset=downstream_offset)


def network_static_checks(path: Path) -> dict[str, Any]:
    """Delegate static corridor verification to the frozen v1 checker."""
    return base_corridor.network_static_checks(path)


def _parse_signal_observations(observations: Sequence[Mapping[str, Any]]) -> dict[int, dict[int, int]]:
    by_node: dict[int, dict[int, int]] = {}
    for obs in observations:
        if not isinstance(obs, Mapping):
            continue
        node, tick, phase = obs.get("traffic_light_id"), obs.get("tick"), obs.get("current_phase_id")
        if type(node) is int and type(tick) is int and type(phase) is int:
            by_node.setdefault(node, {})[tick] = phase
    return by_node


def _green_intervals(obs: Mapping[int, int]) -> list[dict[str, Any]]:
    """Group consecutively sampled ticks with the same phase into green intervals."""
    intervals: list[dict[str, Any]] = []
    prev_phase = prev_tick = None
    for tick in sorted(obs):
        phase = obs[tick]
        if prev_phase != phase:
            if prev_phase is not None:
                intervals[-1]["end_tick"] = prev_tick
            intervals.append({"phase": phase, "start_tick": tick, "end_tick": tick})
        else:
            intervals[-1]["end_tick"] = tick
        prev_phase, prev_tick = phase, tick
    return intervals


def build_corridor_cycles(
    profile: Mapping[str, Any], *, ledger: Mapping[str, Mapping[str, Any]],
    crossings: Mapping[str, Sequence[Sequence[int]]],
    signal_observations: Sequence[Mapping[str, Any]],
) -> dict[str, Any]:
    """Build cycle-level service tables from raw ledger/crossing/phase observations."""
    behavior = profile["acceptance"]["behavior"]
    links = behavior.get("link_service") or _DEFAULT_LINKS
    cycle_ticks = int(behavior.get("cycle_length_ticks", 400))
    cycle_count = int(behavior.get("cycle_count", 9))
    lag = int(behavior.get("connector_lag_ticks", 50))
    min_clear = {str(k): int(v) for k, v in (behavior.get("min_clear_ticks") or {}).items()}
    edges_by_link: dict[str, set[int]] = {
        link: {int(spec["approach_edge"])} for link, spec in links.items()
    }
    link_for_edge = {int(spec["approach_edge"]): link for link, spec in links.items()}
    obs_by_node = _parse_signal_observations(signal_observations)
    intervals_by_node: dict[int, list[dict[str, Any]]] = {
        node: _green_intervals(obs) for node, obs in obs_by_node.items()
    }

    # Precompute green intervals per link/cycle from actual observations, split at cycle boundaries.
    link_intervals: dict[str, list[dict[str, Any]]] = {link: [] for link in links}
    for link, spec in links.items():
        node, phase = int(spec["node"]), int(spec["phase"])
        for interval in intervals_by_node.get(node, ()):
            if int(interval["phase"]) != phase:
                continue
            start, end = int(interval["start_tick"]), int(interval["end_tick"])
            first_cycle = max(0, (start - 1) // cycle_ticks)
            last_cycle = min(cycle_count - 1, (end - 1) // cycle_ticks)
            for ci in range(first_cycle, last_cycle + 1):
                seg_start = max(start, ci * cycle_ticks + 1)
                seg_end = min(end, (ci + 1) * cycle_ticks)
                if seg_start <= seg_end:
                    link_intervals[link].append({
                        "cycle_index": ci, "green_start_tick": seg_start, "green_end_tick": seg_end,
                    })

    # Attribute each crossing to the latest serving green interval (or red-outside-lag).
    attributed: dict[str, list[dict[str, Any]]] = {link: [] for link in links}
    red_out: dict[tuple[int, str], list[dict[str, Any]]] = {}
    for vid, trace in crossings.items():
        for edge_pair in trace or ():
            a, b, tick = int(edge_pair[0]), int(edge_pair[1]), int(edge_pair[2])
            link = f"{a}->{b}"
            if link not in links:
                continue
            candidates = [
                it for it in link_intervals[link]
                if it["green_start_tick"] <= tick <= it["green_end_tick"] + lag
            ]
            if not candidates:
                ci = (tick - 1) // cycle_ticks
                if 0 <= ci < cycle_count:
                    red_out.setdefault((ci, link), []).append({"vid": vid, "tick": tick})
                continue
            chosen = max(candidates, key=lambda it: it["green_start_tick"])
            attributed[link].append({"vid": vid, "tick": tick, **chosen})

    cycles: list[dict[str, Any]] = []
    for ci in range(cycle_count):
        links_out: dict[str, Any] = {}
        for link, spec in links.items():
            edge = int(spec["approach_edge"])
            intervals = [it for it in link_intervals[link] if it["cycle_index"] == ci]
            interval_entries: list[dict[str, Any]] = []
            for it in intervals:
                start, end = int(it["green_start_tick"]), int(it["green_end_tick"])
                visits = {
                    vid: visit for vid, visit in (
                        (v, row.get("edge_visits", {}).get(str(edge)))
                        for v, row in ledger.items()
                    ) if isinstance(visit, Mapping)
                }
                waiting = sorted(
                    vid for vid, visit in visits.items()
                    if int(visit["first_tick"]) <= start <= int(visit["last_tick"])
                )
                arrived = sorted(
                    vid for vid, visit in visits.items()
                    if start < int(visit["first_tick"]) <= end
                )
                clear = int(min_clear.get(link, 50))
                late = sorted(
                    vid for vid in arrived
                    if int(visits[vid]["first_tick"]) > end - clear
                )
                late_set = set(late)
                eligible = sorted(set(waiting) | {vid for vid in arrived if vid not in late_set})
                assigned = sorted(
                    (c for c in attributed[link] if c["cycle_index"] == ci
                     and it["green_start_tick"] <= int(c["tick"]) <= it["green_end_tick"] + lag),
                    key=lambda c: (int(c["tick"]), str(c["vid"])),
                )
                assigned_vids = {str(c["vid"]) for c in assigned}
                unserved = sorted(vid for vid in eligible if vid not in assigned_vids)
                # Maximum simultaneous stopped vehicles on the approach edge.
                stopped_by_tick: Counter[int] = Counter()
                for visit in visits.values():
                    for stopped_tick in visit.get("stopped_ticks") or ():
                        if start <= int(stopped_tick) <= end:
                            stopped_by_tick[int(stopped_tick)] += 1
                qmax = max(stopped_by_tick.values(), default=0)
                if assigned:
                    status = "served"
                elif not waiting and not arrived:
                    status = "no_demand"
                elif not eligible:
                    status = "no_eligible_vehicle"
                else:
                    status = "vehicle_not_released"
                interval_entries.append({
                    "green_start_tick": start, "green_end_tick": end,
                    "green_assigned_crossings": assigned,
                    "waiting_at_green_start": waiting,
                    "arrived_during_green": arrived,
                    "late_arrivals": late,
                    "eligible_for_release": eligible,
                    "unserved_eligible": unserved,
                    "queue_max": qmax,
                    "status": status,
                })
            reds = red_out.get((ci, link), [])
            if not interval_entries:
                status = "observation_insufficient"
            else:
                statuses = {e["status"] for e in interval_entries}
                if "vehicle_not_released" in statuses:
                    status = "vehicle_not_released"
                elif "served" in statuses:
                    status = "served"
                elif "no_eligible_vehicle" in statuses:
                    status = "no_eligible_vehicle"
                else:
                    status = "no_demand"
            links_out[link] = {
                "intervals": interval_entries,
                "status": status,
                "green_assigned_crossings": [c for e in interval_entries
                                              for c in e["green_assigned_crossings"]],
                "eligible_for_release": sorted({vid for e in interval_entries
                                                for vid in e["eligible_for_release"]}),
                "unserved_eligible": sorted({vid for e in interval_entries
                                             for vid in e["unserved_eligible"]}),
                "red_crossings_outside_lag": reds,
            }
        same_cycle: list[dict[str, Any]] = []
        for vid, trace in crossings.items():
            path = [(int(a), int(b)) for a, b, _ in trace or ()]
            if path == [(1, 2), (2, 3)] and len(trace) == 2:
                start_tick, end_tick = int(trace[0][2]), int(trace[1][2])
                if ci * cycle_ticks + 50 < start_tick <= ci * cycle_ticks + 200:
                    same_cycle.append({"vid": vid, "start_tick": start_tick, "end_tick": end_tick})
        cycles.append({
            "cycle_index": ci,
            "start_tick": ci * cycle_ticks + 1,
            "end_tick": (ci + 1) * cycle_ticks,
            "links": links_out,
            "same_cycle_pairs": same_cycle,
        })

    phase_transitions: dict[str, list[dict[str, Any]]] = {}
    for node, obs in sorted(obs_by_node.items()):
        previous = None
        rows = []
        for tick in sorted(obs):
            phase = obs[tick]
            if phase != previous:
                rows.append({"tick": tick, "t": ev.tick_to_t(tick, 0.1), "phase": phase})
                previous = phase
        phase_transitions[str(node)] = rows
    return {
        "cycle_length_s": cycle_ticks * 0.1,
        "cycles": cycles,
        "phase_transitions": phase_transitions,
    }


def run_protocol_session(
    profile: Mapping[str, Any], spec: Mapping[str, Any], *, session_dir: Path, port: int,
    root: Path, exe: Path, jar: Path | None, java: Path | None,
    road_lengths: Mapping[int, float],
) -> dict[str, Any]:
    """Run one v7 corridor protocol session with extended observations."""
    engine, arm, timing = str(spec["engine"]), str(spec["arm"]), profile["timing"]
    tick_s, total_ticks, duration_s = float(timing["tick_s"]), int(timing["total_ticks"]), float(timing["duration_s"])
    tol = float(profile["sampling"]["time_tolerance_s"])
    behavior = profile["acceptance"]["behavior"]
    stop_eps = float(behavior.get("stopped_speed_eps", 0.5))
    exit_edges = {int(e) for e in profile["network"]["exits"]}
    single_bands = ev.single_window_defs(profile)
    events_by_tick: dict[int, list[dict[str, Any]]] = {}
    for item in profile["arms"][arm].get("events") or ():
        events_by_tick.setdefault(int(item["tick"]), []).append(dict(item))
    obs_by_tick: dict[int, list[int]] = {}
    for obs_tick, light_id in ev.expected_phase_obs(profile):
        obs_by_tick.setdefault(obs_tick, []).append(light_id)
    work_dir = session_dir / "work"
    work_dir.mkdir(parents=True, exist_ok=True)
    net_path, arm_net_hashes = ev.resolve_arm_network(profile, arm, work_dir, root)
    lengths = dict(road_lengths)
    errors: list[str] = []
    start_attempts = ticks_completed = entered = exited = 0
    start_replies: list[str] = []
    first_start_failure: str | None = None
    sentinel_ok = time_ok = time_monotonic = True
    prev_t = first_time_s = last_time_s = None
    max_time_error_s = 0.0
    set_limit_reply = ""
    ledger: dict[str, dict[str, Any]] = {}
    active_prev: set[str] = set()
    origin_c: Counter[int] = Counter()
    exit_c: Counter[int] = Counter()
    od_c: Counter[tuple[int, int]] = Counter()
    invalid_last: Counter[int] = Counter()
    lane_n: Counter[tuple[int, int]] = Counter()
    trans_n: Counter[tuple[int, int, int, int]] = Counter()
    last_nt: dict[str, tuple[int, int]] = {}
    crossings: dict[str, list[tuple[int, int, int]]] = {}
    signal_events: list[dict[str, Any]] = []
    signal_obs: list[dict[str, Any]] = []
    event_receipts: list[dict[str, Any]] = []
    b_lane = {n: Counter() for n, _, _ in single_bands}
    b_trans = {n: Counter() for n, _, _ in single_bands}
    b_stop = {n: Counter() for n, _, _ in single_bands}
    b_spd_s: dict[str, dict[int, float]] = {n: {} for n, _, _ in single_bands}
    b_spd_n: dict[str, dict[int, int]] = {n: {} for n, _, _ in single_bands}

    t0 = time.perf_counter()
    try:
        kwargs: dict[str, Any] = {
            "port": int(port), "cwd": work_dir, "log_path": session_dir / "server.log",
            "net_path": net_path, "time_step": tick_s,
        }
        kwargs.update({"exe": exe, "seed": spec.get("seed")} if engine == "rust"
                      else {"jar": jar, "java": java, "hidden_desktop": os.name == "nt"})
        with start_server(engine, **kwargs):
            sim = connect(int(port))
            try:
                meta = start_with_retry(sim, net_path, tick_s, retry=(engine == "java"))
                start_attempts, start_replies = int(meta["attempts"]), list(meta["replies"])
                first_start_failure = meta.get("first_failure")
                for tick in range(1, total_ticks + 1):
                    step(sim)
                    ticks_completed = tick
                    cur = get_simulation_time(sim)
                    first_time_s = cur if first_time_s is None else first_time_s
                    last_time_s = cur
                    max_time_error_s = max(max_time_error_s, abs(cur - tick * tick_s))
                    if abs(cur - tick * tick_s) > tol:
                        errors.append(f"tick {tick}: time={cur} expected={tick * tick_s}")
                        time_ok = False
                    if prev_t is not None and cur <= prev_t:
                        errors.append(f"tick {tick}: time not monotonic {cur} <= {prev_t}")
                        time_monotonic = time_ok = False
                    prev_t = cur
                    if not get_edge_ids(sim):
                        errors.append(f"tick {tick}: getEdgeIdList empty (scene reset)")
                        sentinel_ok = False
                    for item in events_by_tick.get(tick, ()):
                        cmd, params = str(item["command"]), dict(item["params"])
                        reply = sim.call(cmd, params)
                        ok = ev.reply_ok(cmd, reply)
                        if cmd != "setRsuSpeedLimit":
                            signal_events.append({
                                "t": ev.tick_to_t(tick, tick_s), "tick": tick,
                                "command": cmd, "params": params, "reply": reply,
                            })
                        event_receipts.append({
                            "tick": tick, "t": ev.tick_to_t(tick, tick_s), "command": cmd,
                            "params": params, "reply": reply, "ok": ok,
                        })
                        if not ok:
                            errors.append(f"tick {tick}: {cmd} failed: {reply!r}")
                    for light_id in obs_by_tick.get(tick, ()):
                        reply = sim.call("getSingleTrafficLightInfo", {
                            "trafficLightId": light_id, "attributes": ["currentPhaseId"],
                        })
                        phase = None
                        try:
                            parsed = json.loads(reply or "{}")
                        except ValueError:
                            parsed = None
                        if isinstance(parsed, dict) and parsed.get("currentPhaseId") is not None:
                            phase = int(parsed["currentPhaseId"])
                        signal_obs.append({
                            "t": ev.tick_to_t(tick, tick_s), "tick": tick,
                            "traffic_light_id": light_id, "reply": reply,
                            "current_phase_id": phase,
                        })
                    raw = get_all_vehicles(sim, ("edgeId", "laneId", "position", "speed", "isTransfer"))
                    active_now: set[str] = set()
                    for vid, attrs in raw.items():
                        edge, lane = int(attrs["edgeId"]), int(attrs["laneId"])
                        pos, speed = float(attrs["position"]), float(attrs["speed"])
                        transfer = str(attrs.get("isTransfer", "0")).strip().lower() in ("1", "true", "yes")
                        if not (math.isfinite(pos) and math.isfinite(speed)):
                            errors.append(f"tick {tick} vehicle {vid}: non-finite pos/speed")
                            continue
                        active_now.add(vid)
                        row = ledger.get(vid)
                        if row is None:
                            ledger[vid] = {
                                "first_edge": edge, "last_edge": edge,
                                "last_nontransfer_edge": None if transfer else edge,
                                "first_tick": tick, "last_tick": tick, "samples": 1,
                                "nontransfer_samples": 0 if transfer else 1,
                                "exited": False, "exit_tick": None, "edge_visits": {},
                            }
                            entered += 1
                            origin_c[edge] += 1
                        else:
                            if row["exited"]:
                                errors.append(f"tick {tick} vehicle {vid}: re-entered after exit")
                            row["last_edge"], row["last_tick"], row["samples"] = edge, tick, row["samples"] + 1
                            if not transfer:
                                row["last_nontransfer_edge"] = edge
                                row["nontransfer_samples"] += 1
                        if transfer:
                            continue
                        row = ledger[vid]
                        lane_n[(edge, lane)] += 1
                        ek = str(edge)
                        visits = row.setdefault("edge_visits", {})
                        visit = visits.get(ek)
                        stopped = speed < stop_eps
                        if visit is None:
                            visit = visits.setdefault(ek, {
                                "first_tick": tick, "last_tick": tick, "samples": 0,
                                "stopped_samples": 0, "stopped_ticks": [],
                            })
                        visit["last_tick"] = tick
                        visit["samples"] += 1
                        if stopped:
                            visit["stopped_samples"] += 1
                            visit["stopped_ticks"].append(tick)
                        prev_cell = last_nt.get(vid)
                        crossed = prev_cell is not None and prev_cell[0] != edge
                        if crossed:
                            trans_n[(prev_cell[0], prev_cell[1], edge, lane)] += 1
                            crossings.setdefault(vid, []).append((prev_cell[0], edge, tick))
                        last_nt[vid] = (edge, lane)
                        for bname, lo_t, hi_t in single_bands:
                            if lo_t <= tick <= hi_t:
                                b_lane[bname][(edge, lane)] += 1
                                b_spd_s[bname][edge] = b_spd_s[bname].get(edge, 0.0) + speed
                                b_spd_n[bname][edge] = b_spd_n[bname].get(edge, 0) + 1
                                if crossed:
                                    b_trans[bname][(prev_cell[0], prev_cell[1], edge, lane)] += 1
                                if stopped:
                                    b_stop[bname][edge] += 1
                    for vid in sorted(active_prev - active_now):
                        row = ledger[vid]
                        row["exited"], row["exit_tick"] = True, tick
                        exited += 1
                        last = int(row["last_edge"])
                        exit_c[last] += 1
                        od_c[(int(row["first_edge"]), last)] += 1
                        if last not in exit_edges:
                            invalid_last[last] += 1
                    active_prev = active_now
                if active_prev:
                    errors.append(f"present_end={len(active_prev)} (expected 0)")
            except (ProtocolError, OSError, ValueError) as exc:
                if hasattr(exc, "details") and isinstance(exc.details, Mapping):
                    start_attempts = max(start_attempts, int(exc.details.get("attempts") or 0))
                    if exc.details.get("replies"):
                        start_replies = list(exc.details["replies"])
                    first_start_failure = exc.details.get("first_failure")
                errors.append(f"{type(exc).__name__}: {exc}")
            finally:
                try:
                    sim.close()
                except OSError:
                    pass
    except Exception as exc:  # noqa: BLE001 - preserve failure evidence for sealed session
        errors.append(f"{type(exc).__name__}: {exc}")
    present_end = len(active_prev)
    crossings_json = {vid: [list(x) for x in trace] for vid, trace in sorted(crossings.items())}
    ledger_json = {vid: ledger[vid] for vid in sorted(ledger)}
    run_dict = {
        "id": f"{engine}-{arm}", "engine": engine, "arm": arm, "limit_kmh": None, "apply_t": None,
        "duration_s": duration_s, "entered": entered, "exited": exited, "present_end": present_end,
        "conservation_ok": entered == exited + present_end,
        "origins": {str(k): v for k, v in sorted(origin_c.items())},
        "exits": {str(k): v for k, v in sorted(exit_c.items())},
        "od": {f"{a}->{b}": v for (a, b), v in sorted(od_c.items())},
        "invalid_last_edges": {str(k): v for k, v in sorted(invalid_last.items())},
        "zone_window_mean_speed": None, "zone_window_samples": 0, "zone_edge_samples": {},
        "zone_window_over_limit_ratio": None, "zone_before_limit_mean_speed": None,
        "zone_before_limit_samples": 0, "set_limit_reply": set_limit_reply,
        "sentinel_ok": sentinel_ok, "time_checks_ok": time_ok, "errors": errors,
        "valid": (not errors) and sentinel_ok and time_ok and entered > 0,
        "lane_events": [], "signal_events": signal_events, "signal_observations": signal_obs,
        "crossings": crossings_json,
        "lane_samples": {f"{e}:{l}": n for (e, l), n in sorted(lane_n.items())},
        "edge_transitions": {
            f"{fe}:{fl}->{te}:{tl}": n for (fe, fl, te, tl), n in sorted(trans_n.items())
        },
        "window_stats": {
            n: {
                "lane_samples": {f"{e}:{l}": c for (e, l), c in sorted(b_lane[n].items())},
                "edge_mean_speed": {
                    str(e): round(b_spd_s[n][e] / b_spd_n[n][e], 4) if b_spd_n[n].get(e) else None
                    for e in sorted(b_spd_s[n])
                },
                "edge_transitions": {
                    f"{fe}:{fl}->{te}:{tl}": c for (fe, fl, te, tl), c in sorted(b_trans[n].items())
                },
                "edge_stopped_samples": {str(e): c for e, c in sorted(b_stop[n].items())},
            }
            for n, _, _ in single_bands
        },
        "wall_seconds": round(time.perf_counter() - t0, 3),
    }
    run_dict["corridor_cycles"] = build_corridor_cycles(
        profile, ledger=ledger_json, crossings=crossings_json, signal_observations=signal_obs)
    return {
        "start_attempts": start_attempts, "start_replies": start_replies,
        "first_start_failure": first_start_failure, "arm_network": arm_net_hashes,
        "tick_stats": {
            "total_ticks": total_ticks, "ticks_completed": ticks_completed,
            "first_time_s": first_time_s, "last_time_s": last_time_s,
            "time_monotonic": time_monotonic, "max_time_error_s": max_time_error_s,
        },
        "event_receipts": event_receipts, "vehicle_ledger": ledger_json, "run": run_dict,
    }


def summarize_run(run: dict[str, Any]) -> dict[str, Any]:
    """Legacy v1 summary for compatibility (keeps corridor_cycles in output)."""
    return base_corridor.summarize_run(run)


def _expected_phase(profile: Mapping[str, Any], arm: str, node: int, tick: int) -> int:
    behavior = profile["acceptance"]["behavior"]
    delay = behavior.get("downstream_delay_s") or {}
    downstream = int(behavior.get("downstream_node", max(int(n) for n in profile["network"]["signal_nodes"])))
    shift = 0
    if node == downstream:
        if arm == "offset10":
            shift = int(delay.get("offset10", 10))
        elif arm == "control":
            control_ticks = behavior.get("control_delay_ticks") or []
            if len(control_ticks) == 2 and int(control_ticks[0]) <= tick <= int(control_ticks[1]):
                shift = int(delay.get("control", 20))
    t = tick * 0.1
    return 1 + int((t - shift - 1) % 40) // 20


def _clock_matches(profile: Mapping[str, Any], run: Mapping[str, Any], arm: str) -> bool:
    timing = profile["timing"]
    obs_cfg = timing.get("phase_observations") or {}
    if not obs_cfg:
        return False
    nodes = sorted(int(n) for n in profile["network"].get("signal_nodes", []))
    ticks = list(range(int(obs_cfg["first_tick"]), int(obs_cfg["last_tick"]) + 1, int(obs_cfg["step_ticks"])))
    observations = run.get("signal_observations") or []
    if not isinstance(observations, list) or len(observations) != len(ticks) * len(nodes):
        return False
    actual: dict[tuple[int, int], tuple[int, int]] = {}
    for obs in observations:
        if not isinstance(obs, Mapping):
            return False
        node, tick, phase = obs.get("traffic_light_id"), obs.get("tick"), obs.get("current_phase_id")
        if type(node) is not int or type(tick) is not int or type(phase) is not int:
            return False
        actual[(tick, node)] = (tick, phase)
    for tick in ticks:
        for node in nodes:
            if actual.get((tick, node)) != (tick, _expected_phase(profile, arm, node, tick)):
                return False
    return True


def _recovery_phase_ok(profile: Mapping[str, Any], run: Mapping[str, Any], arm: str) -> bool:
    behavior = profile["acceptance"]["behavior"]
    lo_hi = behavior.get("recovery_horizon_ticks") or [2001, 3200]
    lo, hi = int(lo_hi[0]), int(lo_hi[1])
    observations = run.get("signal_observations") or []
    nodes = sorted(int(n) for n in profile["network"].get("signal_nodes", []))
    seen: set[tuple[int, int]] = set()
    for obs in observations:
        if not isinstance(obs, Mapping):
            return False
        tick, node, phase = obs.get("tick"), obs.get("traffic_light_id"), obs.get("current_phase_id")
        if type(tick) is not int or type(node) is not int or type(phase) is not int:
            return False
        if lo <= tick <= hi and node in nodes:
            if phase != _expected_phase(profile, arm, node, tick):
                return False
            seen.add((tick, node))
    expected = {
        (tick, node)
        for tick in range(((lo + 9) // 10) * 10, hi + 1, 10)
        for node in nodes
    }
    return expected <= seen


def _events_ok(profile: Mapping[str, Any], run: Mapping[str, Any], arm: str) -> bool:
    expected = list(profile["arms"][arm].get("events") or ())
    tick_s = float(profile["timing"]["tick_s"])
    wants = [
        {"t": ev.tick_to_t(int(item["tick"]), tick_s), "tick": int(item["tick"]),
         "command": item["command"], "params": dict(item["params"]), "reply": "设置信号灯相位成功"}
        for item in expected
    ]
    return run.get("signal_events") == wants


def _recovery_service_ok(profile: Mapping[str, Any], run: Mapping[str, Any]) -> bool:
    behavior = profile["acceptance"]["behavior"]
    cycles = run.get("corridor_cycles")
    if not isinstance(cycles, Mapping):
        return False
    cycle_map = {
        int(c.get("cycle_index")): c for c in cycles.get("cycles") or ()
        if isinstance(c, Mapping) and type(c.get("cycle_index")) is int
    }
    links = list(behavior.get("links") or _DEFAULT_LINKS)
    for ci in behavior.get("recovery_cycles") or [5, 6, 7]:
        cycle = cycle_map.get(int(ci))
        if not isinstance(cycle, Mapping):
            return False
        link_map = cycle.get("links")
        if not isinstance(link_map, Mapping):
            return False
        for link in links:
            entry = link_map.get(link)
            if not isinstance(entry, Mapping):
                return False
            if entry.get("status") in ("vehicle_not_released", "observation_insufficient"):
                return False
            if entry.get("red_crossings_outside_lag"):
                return False
    return True


def _demand_observed(profile: Mapping[str, Any], runs: Mapping[str, Mapping[str, Any]]) -> bool:
    behavior = profile["acceptance"]["behavior"]
    link = str(behavior.get("recovery_demand_link", "6->7"))
    for arm in ("baseline", "control", "offset10"):
        run = runs.get(arm) or {}
        cycles = run.get("corridor_cycles")
        if not isinstance(cycles, Mapping):
            continue
        cycle_map = {int(c.get("cycle_index")): c for c in cycles.get("cycles") or ()
                     if isinstance(c, Mapping)}
        for ci in behavior.get("recovery_cycles") or [5, 6, 7]:
            cycle = cycle_map.get(int(ci)) or {}
            entry = (cycle.get("links") or {}).get(link) or {}
            if entry.get("eligible_for_release"):
                return True
    return False


def _engine_checks(profile: Mapping[str, Any], engine: str, runs: Mapping[str, Mapping[str, Any]]) -> dict[str, bool]:
    arms = ("baseline", "control", "offset10")
    behavior = profile["acceptance"]["behavior"]
    checks: dict[str, bool] = {}
    complete = all(isinstance(runs.get(arm), Mapping) and runs[arm].get("engine") == engine for arm in arms)
    checks[f"{engine}_complete"] = bool(complete)
    summaries: dict[str, dict[str, Any]] = {}
    for arm in arms:
        raw = runs.get(arm)
        if not isinstance(raw, Mapping):
            continue
        try:
            summary = base_corridor.summarize_run(dict(raw))
        except (KeyError, TypeError, ValueError):
            summary = {}
        summaries[arm] = summary
        checks[f"{engine}_{arm}_routes"] = bool(summary.get("routes_ok"))
        checks[f"{engine}_{arm}_clock"] = _clock_matches(profile, raw, arm)
        checks[f"{engine}_{arm}_events"] = _events_ok(profile, raw, arm)
        if arm != "offset10":
            first = [True, arm == "baseline", False, arm == "control"]
            checks[f"{engine}_{arm}_progression"] = bool(
                summary.get("paired_seconds")
                and (summary.get("same_cycle", 0) > 0) == (arm == "control")
                and list(map(bool, summary.get("first_half") or [])) == first
                and list(map(bool, summary.get("second_half") or [])) == [not x for x in first]
            )
        checks[f"{engine}_{arm}_recovery_service"] = _recovery_service_ok(profile, raw)
        checks[f"{engine}_{arm}_recovery_phase"] = _recovery_phase_ok(profile, raw, arm)
    for arm in arms:
        for suffix in ("routes", "clock", "events", "recovery_service", "recovery_phase"):
            checks.setdefault(f"{engine}_{arm}_{suffix}", False)
        if arm != "offset10":
            checks.setdefault(f"{engine}_{arm}_progression", False)
    return checks


def _before_control(profile: Mapping[str, Any], run: Mapping[str, Any] | None) -> dict[str, list[Any]]:
    if not isinstance(run, Mapping):
        return {}
    cutoff = int(profile["acceptance"]["behavior"].get("rust_identical_crossings_through_tick", 800))
    return {vid: [c for c in trace if int(c[2]) <= cutoff]
            for vid, trace in (run.get("crossings") or {}).items()
            if trace and int(trace[0][2]) <= cutoff}


def evaluate_matrix(
    profile: Mapping[str, Any], static: Mapping[str, Any], traj: Mapping[str, Any],
    rust_raw: Mapping[str, Mapping[str, Any]],
    java_by_label: Mapping[str, Mapping[str, Mapping[str, Any]]] | None = None,
) -> dict[str, Any]:
    """Return smoke checks or per-repeat checks for v7 formal records."""
    rust_checks = {
        "static": bool(static.get("ok")),
        "rust_repro": bool(traj.get("ok")),
        **_engine_checks(profile, "rust", rust_raw),
    }
    rust_checks["rust_pre_unchanged"] = bool(
        rust_checks.get("rust_complete")
        and (_before_control(profile, rust_raw.get("baseline")) or {})
        == (_before_control(profile, rust_raw.get("control")) or {})
        and bool(_before_control(profile, rust_raw.get("baseline")))
    )
    if java_by_label is None:
        return {"checks": rust_checks}

    labels = [str(x) for x in profile["runs"]["java_repeats"]]
    threshold = int(profile["acceptance"]["behavior"].get("min_java_repeats_with_recovery_demand", 1))
    per_label_demand: dict[str, bool] = {}
    repeat_checks: dict[str, dict[str, bool]] = {}
    aggregate: dict[str, bool] = {}
    for label in labels:
        runs = (java_by_label or {}).get(label) or {}
        checks = _engine_checks(profile, "java", runs)
        per_label_demand[label] = _demand_observed(profile, runs)
        repeat_checks[label] = checks
        for key, value in checks.items():
            aggregate[key] = aggregate.get(key, True) and bool(value)
    demand_ok = sum(1 for v in per_label_demand.values() if v) >= threshold
    for label in labels:
        repeat_checks[label]["java_recovery_demand_observed"] = demand_ok
    aggregate["java_recovery_demand_observed"] = demand_ok
    return {
        "checks": {**rust_checks, **aggregate},
        "repeat_checks": repeat_checks,
        "diagnostics": {"java_recovery_demand_by_label": per_label_demand},
    }
