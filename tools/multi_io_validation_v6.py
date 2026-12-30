"""v6 multi-entry/multi-exit highway sampler and group-level evaluator.

Keeps the v1 network, demand, arms and VSL zone unchanged, while adding:
- per-window group statistics inside the VSL zone (edge, lane, origin, OD);
- reference-threshold over-limit ratios for every arm (including baseline);
- group-level Java evaluation over independent JVM repeats.

The module reuses read-only helpers from the frozen v1 tool and never modifies it.
"""
from __future__ import annotations

import itertools
import math
import os
import statistics
import time
from collections import Counter
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any

from benchmarks.experiments.protocol import (
    ProtocolError, connect, get_all_vehicles, get_edge_ids, get_simulation_time,
    set_rsu_speed_limit, step,
)
from benchmarks.experiments.server import start_server, start_with_retry
from benchmarks.model_validation.synthetic.matrix import evidence as ev
from benchmarks.model_validation.synthetic.matrix.evidence import MatrixError
from tools import multi_io_validation as base

__all__ = [
    "NET_REL", "build_network_xml", "evaluate_matrix", "network_static_checks",
    "run_protocol_session", "summarize_run",
]

NET_REL = base.NET_REL

_ARM_EVENT_OK = {
    "setRsuSpeedLimit": "设置RSU目标限速成功",
}


def build_network_xml() -> str:
    """Delegate canonical network generation to the frozen v1 builder."""
    return base.build_network_xml()


def network_static_checks(path: Path) -> dict[str, Any]:
    """Delegate static network verification to the frozen v1 checker."""
    return base.network_static_checks(path)


def _bucket() -> dict[str, Any]:
    return {"n": 0, "sum": 0.0, "over": 0, "stopped": 0}


def _add_sample(bucket: dict[str, Any], speed: float, over: bool, stopped: bool) -> None:
    bucket["n"] += 1
    bucket["sum"] += speed
    if over:
        bucket["over"] += 1
    if stopped:
        bucket["stopped"] += 1


def _bucket_out(bucket: Mapping[str, Any], total: int, *, queue_max: int = 0) -> dict[str, Any]:
    n = int(bucket["n"])
    return {
        "samples": n,
        "sample_share": (n / total) if total else None,
        "mean_speed": (bucket["sum"] / n) if n else None,
        "over_limit_ratio": (bucket["over"] / n) if n else None,
        "stopped_samples": int(bucket["stopped"]),
        "stopped_share": (bucket["stopped"] / n) if n else None,
        "queue_max": int(queue_max),
    }


def _window_stat_block(
    total: int, total_sum: float, total_over: int, total_stopped: int,
    by_edge: Mapping[int, Mapping[str, Any]], by_lane: Mapping[tuple[int, int], Mapping[str, Any]],
    by_vid: Mapping[str, tuple[int, float, int, int]],
    vid_origin: Mapping[str, int], vid_od: Mapping[str, str],
    ledger: Mapping[str, Mapping[str, Any]], window: tuple[int, int],
    queue_max_edge: Mapping[int, int], queue_max_lane: Mapping[tuple[int, int], int],
) -> dict[str, Any]:
    def _group(predicate: Any, vid_filter: Any = None) -> dict[str, Any]:
        n = 0
        s = 0.0
        over = stopped = 0
        arrived = zone_arrived = 0
        for vid, (vn, vsum, vover, vstop) in by_vid.items():
            if vid_filter is not None and vid_filter(vid):
                continue
            if predicate is not None and not predicate(vid):
                continue
            n += vn
            s += vsum
            over += vover
            stopped += vstop
        for vid, row in ledger.items():
            if vid_filter is not None and vid_filter(vid):
                continue
            if predicate is not None and not predicate(vid):
                continue
            if window[0] <= int(row["first_tick"]) <= window[1]:
                arrived += 1
            zt = row.get("zone_first_tick")
            if zt is not None and window[0] <= int(zt) <= window[1]:
                zone_arrived += 1
        return {
            "samples": n,
            "sample_share": (n / total) if total else None,
            "mean_speed": (s / n) if n else None,
            "over_limit_ratio": (over / n) if n else None,
            "stopped_samples": stopped,
            "stopped_share": (stopped / n) if n else None,
            "arrived_in_window": arrived,
            "zone_arrived_in_window": zone_arrived,
        }

    origins = sorted({vid_origin[v] for v in vid_origin})
    ods = sorted({vid_od[v] for v in vid_od})
    return {
        "total_samples": total,
        "mean_speed": (total_sum / total) if total else None,
        "over_limit_ratio": (total_over / total) if total else None,
        "stopped_samples": total_stopped,
        "stopped_share": (total_stopped / total) if total else None,
        "by_edge": {
            str(edge): _bucket_out(bucket, total, queue_max=queue_max_edge.get(edge, 0))
            for edge, bucket in sorted(by_edge.items())
        },
        "by_lane": {
            f"{edge}:{lane}": _bucket_out(bucket, total, queue_max=queue_max_lane.get((edge, lane), 0))
            for (edge, lane), bucket in sorted(by_lane.items())
        },
        "by_origin": {
            str(origin): _group(lambda vid, o=origin: vid_origin.get(vid) == o)
            for origin in origins
        },
        "by_od": {
            od: _group(lambda vid, key=od: vid_od.get(vid) == key)
            for od in ods
        },
    }


def run_protocol_session(
    profile: Mapping[str, Any], spec: Mapping[str, Any], *, session_dir: Path, port: int,
    root: Path, exe: Path, jar: Path | None, java: Path | None,
    road_lengths: Mapping[int, float],
) -> dict[str, Any]:
    """Run one v6 protocol session and record zone group statistics."""
    engine, arm, timing = str(spec["engine"]), str(spec["arm"]), profile["timing"]
    tick_s, total_ticks, duration_s = float(timing["tick_s"]), int(timing["total_ticks"]), float(timing["duration_s"])
    tol = float(profile["sampling"]["time_tolerance_s"])
    behavior = profile["acceptance"]["behavior"]
    ref_ms = float(behavior["reference_limit_kmh"]) / 3.6
    margin = float(behavior.get("over_limit_margin_ms", 0.5))
    stop_eps = float(behavior.get("stopped_speed_eps", 0.5))
    exit_edges = {int(e) for e in profile["network"]["exits"]}
    zone = profile.get("vsl_zone") or {}
    zone_edges = frozenset(int(e) for e in zone.get("whole_roads", []))
    zone_upstream = {int(k): float(v) for k, v in (zone.get("upstream_tail_m") or {}).items()}
    lengths = dict(road_lengths)
    windows = {
        str(name): (int(bounds[0]), int(bounds[1]))
        for name, bounds in timing.get("windows_ticks", {}).items()
        if isinstance(bounds, list) and len(bounds) == 2 and all(isinstance(x, int) for x in bounds)
    }
    zone_win = windows.get("zone")
    single_bands = ev.single_window_defs(profile)

    events_by_tick: dict[int, list[dict[str, Any]]] = {}
    limit_kmh: float | None = None
    for item in profile["arms"][arm].get("events") or ():
        events_by_tick.setdefault(int(item["tick"]), []).append(dict(item))
        if item.get("command") == "setRsuSpeedLimit":
            limit_kmh = float(item["params"]["speedLimitKmh"])
    apply_tick = min(events_by_tick) if limit_kmh is not None and events_by_tick else 0

    work_dir = session_dir / "work"
    work_dir.mkdir(parents=True, exist_ok=True)
    net_path, arm_net_hashes = ev.resolve_arm_network(profile, arm, work_dir, root)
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
    zone_sum = zone_n = zone_over = 0
    zone_edge_n: Counter[int] = Counter()
    lane_n: Counter[tuple[int, int]] = Counter()
    trans_n: Counter[tuple[int, int, int, int]] = Counter()
    last_nt: dict[str, tuple[int, int]] = {}
    event_receipts: list[dict[str, Any]] = []
    b_lane = {n: Counter() for n, _, _ in single_bands}
    b_spd_s: dict[str, dict[int, float]] = {n: {} for n, _, _ in single_bands}
    b_spd_n: dict[str, dict[int, int]] = {n: {} for n, _, _ in single_bands}
    b_stop: dict[str, Counter[int]] = {n: Counter() for n, _, _ in single_bands}

    win_stats: dict[str, dict[str, Any]] = {}
    for name, bounds in windows.items():
        win_stats[name] = {
            "bounds": bounds, "total": 0, "sum": 0.0, "over": 0, "stopped": 0,
            "by_edge": {}, "by_lane": {}, "by_vid": {},
            "q_edge": {}, "q_lane": {},
        }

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
                        if cmd == "setRsuSpeedLimit":
                            try:
                                reply = set_rsu_speed_limit(sim, str(params["rsuId"]), float(params["speedLimitKmh"]))
                            except ProtocolError as exc:
                                reply = str(exc.details.get("reply") or exc)
                            set_limit_reply = reply
                        else:
                            reply = sim.call(cmd, params)
                        ok = ev.reply_ok(cmd, reply)
                        event_receipts.append({
                            "tick": tick, "t": ev.tick_to_t(tick, tick_s), "command": cmd,
                            "params": params, "reply": reply, "ok": ok,
                        })
                        if not ok:
                            errors.append(f"tick {tick}: {cmd} failed: {reply!r}")
                    raw = get_all_vehicles(sim, ("edgeId", "laneId", "position", "speed", "isTransfer"))
                    active_now: set[str] = set()
                    tick_stop_edge: Counter[int] = Counter()
                    tick_stop_lane: Counter[tuple[int, int]] = Counter()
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
                                "first_edge": edge, "last_edge": edge, "first_tick": tick,
                                "last_tick": tick, "samples": 1,
                                "nontransfer_samples": 0 if transfer else 1,
                                "last_nontransfer_edge": None if transfer else edge,
                                "exited": False, "exit_tick": None,
                                "zone_first_tick": None, "zone_last_tick": None,
                                "zone_samples": 0, "zone_first_edge": None, "zone_first_lane": None,
                                "stop_samples": 0,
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
                        prev_cell = last_nt.get(vid)
                        crossed = prev_cell is not None and prev_cell[0] != edge
                        if crossed:
                            trans_n[(prev_cell[0], prev_cell[1], edge, lane)] += 1
                        last_nt[vid] = (edge, lane)
                        in_zone = base.zone_contains(edge, pos, lengths, zone_edges, zone_upstream)
                        stopped = speed < stop_eps
                        over_ref = speed > ref_ms + margin
                        if stopped:
                            row["stop_samples"] += 1
                        if in_zone:
                            if row["zone_first_tick"] is None:
                                row["zone_first_tick"] = tick
                                row["zone_first_edge"] = edge
                                row["zone_first_lane"] = lane
                            row["zone_last_tick"] = tick
                            row["zone_samples"] += 1
                            if zone_win is not None and zone_win[0] <= tick <= zone_win[1]:
                                zone_sum += speed
                                zone_n += 1
                                zone_edge_n[edge] += 1
                                if over_ref:
                                    zone_over += 1
                            if stopped:
                                tick_stop_edge[edge] += 1
                                tick_stop_lane[(edge, lane)] += 1
                            for wname, bounds in windows.items():
                                if bounds[0] <= tick <= bounds[1]:
                                    acc = win_stats[wname]
                                    acc["total"] += 1
                                    acc["sum"] += speed
                                    if over_ref:
                                        acc["over"] += 1
                                    if stopped:
                                        acc["stopped"] += 1
                                    for key, store in ((edge, "by_edge"), ((edge, lane), "by_lane")):
                                        bucket = acc[store].setdefault(key, _bucket())
                                        _add_sample(bucket, speed, over_ref, stopped)
                                    v = acc["by_vid"].setdefault(vid, (0, 0.0, 0, 0))
                                    acc["by_vid"][vid] = (
                                        v[0] + 1, v[1] + speed, v[2] + int(over_ref), v[3] + int(stopped),
                                    )
                        for bname, lo_t, hi_t in single_bands:
                            if lo_t <= tick <= hi_t:
                                b_lane[bname][(edge, lane)] += 1
                                b_spd_s[bname][edge] = b_spd_s[bname].get(edge, 0.0) + speed
                                b_spd_n[bname][edge] = b_spd_n[bname].get(edge, 0) + 1
                                if stopped:
                                    b_stop[bname][edge] += 1
                    for wname, acc in win_stats.items():
                        if acc["bounds"][0] <= tick <= acc["bounds"][1]:
                            for edge, count in tick_stop_edge.items():
                                acc["q_edge"][edge] = max(acc["q_edge"].get(edge, 0), count)
                            for lane, count in tick_stop_lane.items():
                                acc["q_lane"][lane] = max(acc["q_lane"].get(lane, 0), count)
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

    vid_origin = {vid: int(row["first_edge"]) for vid, row in ledger.items()}
    vid_od = {vid: f"{int(row['first_edge'])}->{int(row['last_edge'])}" for vid, row in ledger.items()}
    window_group_stats = {
        name: _window_stat_block(
            acc["total"], acc["sum"], acc["over"], acc["stopped"],
            acc["by_edge"], acc["by_lane"], acc["by_vid"],
            vid_origin, vid_od, ledger, acc["bounds"],
            acc["q_edge"], acc["q_lane"],
        )
        for name, acc in sorted(win_stats.items())
    }
    zone_arrival_series = {
        "zone_first_ticks_by_vid": {
            vid: row["zone_first_tick"] for vid, row in sorted(ledger.items())
            if row.get("zone_first_tick") is not None
        },
        "entry_ticks_by_vid": {vid: int(row["first_tick"]) for vid, row in sorted(ledger.items())},
    }
    return {
        "start_attempts": start_attempts, "start_replies": start_replies,
        "first_start_failure": first_start_failure, "arm_network": arm_net_hashes,
        "tick_stats": {
            "total_ticks": total_ticks, "ticks_completed": ticks_completed,
            "first_time_s": first_time_s, "last_time_s": last_time_s,
            "time_monotonic": time_monotonic, "max_time_error_s": max_time_error_s,
        },
        "event_receipts": event_receipts,
        "vehicle_ledger": {vid: ledger[vid] for vid in sorted(ledger)},
        "run": {
            "id": f"{engine}-{arm}", "engine": engine, "arm": arm, "limit_kmh": limit_kmh,
            "apply_t": ev.tick_to_t(apply_tick, tick_s) if limit_kmh is not None else None,
            "duration_s": duration_s, "entered": entered, "exited": exited, "present_end": present_end,
            "conservation_ok": entered == exited + present_end,
            "origins": {str(k): v for k, v in sorted(origin_c.items())},
            "exits": {str(k): v for k, v in sorted(exit_c.items())},
            "od": {f"{a}->{b}": v for (a, b), v in sorted(od_c.items())},
            "invalid_last_edges": {str(k): v for k, v in sorted(invalid_last.items())},
            "zone_window_mean_speed": (zone_sum / zone_n) if zone_n else None,
            "zone_window_samples": zone_n,
            "zone_edge_samples": {str(k): v for k, v in sorted(zone_edge_n.items())},
            "zone_window_over_limit_ratio": (zone_over / zone_n) if zone_n else None,
            "zone_before_limit_mean_speed": (
                window_group_stats.get("pre", {}).get("mean_speed")
            ),
            "zone_before_limit_samples": window_group_stats.get("pre", {}).get("total_samples", 0),
            "reference_limit_kmh": float(behavior["reference_limit_kmh"]),
            "window_group_stats": window_group_stats,
            "zone_arrival_series": zone_arrival_series,
            "set_limit_reply": set_limit_reply, "sentinel_ok": sentinel_ok, "time_checks_ok": time_ok,
            "errors": errors, "valid": (not errors) and sentinel_ok and time_ok and entered > 0,
            "lane_events": [], "signal_events": [], "signal_observations": [],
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
                    "edge_transitions": {},
                    "edge_stopped_samples": {str(e): c for e, c in sorted(b_stop[n].items())},
                }
                for n, _, _ in single_bands
            },
            "wall_seconds": round(time.perf_counter() - t0, 3),
        },
    }


def _zone_metrics(run: Mapping[str, Any], *, zone: str = "zone", pre: str = "pre") -> dict[str, Any] | None:
    wgs = run.get("window_group_stats")
    if not isinstance(wgs, Mapping):
        return None
    z = wgs.get(zone)
    p = wgs.get(pre)
    if not isinstance(z, Mapping) or not isinstance(p, Mapping):
        return None
    zmean, pmean = z.get("mean_speed"), p.get("mean_speed")
    z_over, p_over = z.get("over_limit_ratio"), p.get("over_limit_ratio")
    if any(v is None for v in (zmean, pmean, z_over, p_over)):
        return None
    return {
        "pre_mean": float(pmean), "zone_mean": float(zmean),
        "response_drop": float(pmean) - float(zmean),
        "over_limit_ratio": float(z_over),
        "pre_samples": int(p.get("total_samples") or 0),
        "zone_samples": int(z.get("total_samples") or 0),
        "by_lane": z.get("by_lane") if isinstance(z.get("by_lane"), Mapping) else {},
        "by_od": z.get("by_od") if isinstance(z.get("by_od"), Mapping) else {},
    }


def _summarize_for_characteristic(run: Mapping[str, Any], profile: Mapping[str, Any],
                                  *, reuse: Mapping[str, Any] | None = None) -> dict[str, Any]:
    net = profile["network"]
    if reuse is not None:
        return dict(reuse)
    origins = tuple(int(x) for x in net["origins"])
    exits = tuple(int(x) for x in net["exits"])
    pairs = [(int(p.split("->")[0]), int(p.split("->")[1])) for p in net["od_pairs"]]
    return base.summarize_run(dict(run), origins=origins, exits=exits, od_pairs=pairs)


def summarize_run(run: dict[str, Any], *, profile: Mapping[str, Any] | None = None) -> dict[str, Any]:
    """Legacy-compatible summary plus v6 zone metrics."""
    out = _summarize_for_characteristic(run, profile) if profile is not None else dict(run)
    out["zone_metrics_v6"] = _zone_metrics(run)
    return out


def _median(values: Sequence[float]) -> float | None:
    return statistics.median(values) if values else None


def _permutation_p(baseline: Sequence[float], control: Sequence[float]) -> float | None:
    if not baseline or not control:
        return None
    pooled = list(baseline) + list(control)
    n_b = len(baseline)
    observed = sum(baseline) / n_b - sum(control) / len(control)
    total = extreme = 0
    for combo in itertools.combinations(range(len(pooled)), n_b):
        total += 1
        chosen = [pooled[i] for i in combo]
        rest = [pooled[i] for i in range(len(pooled)) if i not in combo]
        diff = sum(chosen) / n_b - sum(rest) / len(rest)
        if diff >= observed - 1e-12:
            extreme += 1
    return extreme / total if total else None


def _standardized_mean(control_lane: Mapping[str, Any], baseline_lane: Mapping[str, Any],
                       key: str) -> float | None:
    """Standardize control mean to baseline stratum shares; missing control stratum fails."""
    weights: dict[str, float] = {}
    for name, row in baseline_lane.items():
        if not isinstance(row, Mapping):
            continue
        share = row.get("sample_share")
        if isinstance(share, (int, float)) and share > 0:
            weights[str(name)] = float(share)
    total_w = sum(weights.values())
    if total_w <= 0:
        return None
    weighted = 0.0
    used = 0.0
    for name, weight in weights.items():
        row = control_lane.get(name)
        mean = row.get("mean_speed") if isinstance(row, Mapping) else None
        if not isinstance(mean, (int, float)) or not math.isfinite(float(mean)):
            return None
        weighted += weight * float(mean)
        used += weight
    return weighted / used if used > 0 else None


def _baseline_lane_shares(metrics_list: Sequence[Mapping[str, Any]]) -> dict[str, dict[str, float]]:
    counts: dict[str, float] = {}
    totals: dict[str, float] = {}
    for m in metrics_list:
        for name, row in (m.get("by_lane") or {}).items():
            if isinstance(row, Mapping):
                samples = int(row.get("samples") or 0)
                counts[name] = counts.get(name, 0.0) + samples
                totals[name] = totals.get(name, 0.0) + samples
    total = sum(counts.values())
    if total <= 0:
        return {}
    return {name: {"sample_share": n / total} for name, n in counts.items()}


def _baseline_od_shares(metrics_list: Sequence[Mapping[str, Any]]) -> dict[str, dict[str, float]]:
    counts: dict[str, float] = {}
    for m in metrics_list:
        for name, row in (m.get("by_od") or {}).items():
            if isinstance(row, Mapping):
                counts[name] = counts.get(name, 0.0) + int(row.get("samples") or 0)
    total = sum(counts.values())
    if total <= 0:
        return {}
    return {name: {"sample_share": n / total} for name, n in counts.items()}


def evaluate_matrix(
    profile: Mapping[str, Any], static: Mapping[str, Any], traj: Mapping[str, Any],
    rust_raw: Mapping[str, Mapping[str, Any]],
    java_by_label: Mapping[str, Mapping[str, Mapping[str, Any]]] | None = None,
) -> dict[str, Any]:
    """Return smoke checks or per-repeat checks for v6 formal records."""
    behavior = profile["acceptance"]["behavior"]
    effect = float(behavior.get("effect_ms", 1.0))
    alpha = float(behavior.get("permutation_alpha", 0.05))
    min_over_diff = float(behavior.get("over_limit_ratio_min_diff", 0.05))
    origins = tuple(int(x) for x in profile["network"]["origins"])
    exits = tuple(int(x) for x in profile["network"]["exits"])
    pairs = [(int(p.split("->")[0]), int(p.split("->")[1])) for p in profile["network"]["od_pairs"]]

    rust_sum: dict[str, dict[str, Any]] = {}
    for arm, raw in rust_raw.items():
        rust_sum[arm] = base.summarize_run(dict(raw), origins=origins, exits=exits, od_pairs=pairs)
    rust_metrics = {arm: _zone_metrics(rust_raw[arm]) for arm in rust_raw}
    rust_checks: dict[str, bool] = {
        "static": bool(static.get("ok")),
        "rust_traj_repro": bool(traj.get("ok")),
    }
    for arm in profile["arms"]:
        rust_checks[f"rust_{arm}_characteristic"] = bool(rust_sum.get(arm, {}).get("characteristic_ok"))
    rb, rc = rust_metrics.get("baseline"), rust_metrics.get("control")
    rust_checks["rust_control_zone_speed_drops"] = bool(
        rb and rc and rb["zone_mean"] - rc["zone_mean"] > effect
    )
    if java_by_label is None:
        return {"checks": rust_checks}

    labels = [str(x) for x in profile["runs"]["java_repeats"]]
    repeat_checks: dict[str, dict[str, bool]] = {}
    java_base_metrics: list[dict[str, Any]] = []
    java_ctrl_metrics: list[dict[str, Any]] = []
    per_label_base: dict[str, dict[str, Any] | None] = {}
    per_label_ctrl: dict[str, dict[str, Any] | None] = {}
    per_label_characteristic: dict[str, dict[str, bool]] = {}
    for label in labels:
        runs = (java_by_label or {}).get(label) or {}
        b_raw, c_raw = runs.get("baseline"), runs.get("control")
        b_sum = base.summarize_run(dict(b_raw), origins=origins, exits=exits, od_pairs=pairs) if b_raw else {}
        c_sum = base.summarize_run(dict(c_raw), origins=origins, exits=exits, od_pairs=pairs) if c_raw else {}
        per_label_characteristic[label] = {
            "java_baseline_characteristic": bool(b_sum.get("characteristic_ok")),
            "java_control_characteristic": bool(c_sum.get("characteristic_ok")),
        }
        per_label_base[label] = _zone_metrics(b_raw) if b_raw else None
        per_label_ctrl[label] = _zone_metrics(c_raw) if c_raw else None
        if per_label_base[label] is not None:
            java_base_metrics.append(per_label_base[label])
        if per_label_ctrl[label] is not None:
            java_ctrl_metrics.append(per_label_ctrl[label])
        repeat_checks[label] = dict(per_label_characteristic[label])

    base_means = [m["zone_mean"] for m in java_base_metrics]
    ctrl_means = [m["zone_mean"] for m in java_ctrl_metrics]
    base_pre = [m["pre_mean"] for m in java_base_metrics]
    ctrl_pre = [m["pre_mean"] for m in java_ctrl_metrics]
    base_over = [m["over_limit_ratio"] for m in java_base_metrics]
    ctrl_over = [m["over_limit_ratio"] for m in java_ctrl_metrics]
    ctrl_drops = [m["response_drop"] for m in java_ctrl_metrics]
    complete_groups = (len(java_base_metrics) == len(labels) and len(java_ctrl_metrics) == len(labels))
    group_median_diff = (_median(base_means) - _median(ctrl_means)) if complete_groups else None
    p_value = _permutation_p(base_means, ctrl_means) if complete_groups else None
    group_checks = {
        "java_group_direction": bool(group_median_diff is not None and group_median_diff > effect),
        "java_group_separation": bool(p_value is not None and p_value <= alpha),
        "java_within_control_drop": bool(
            complete_groups and all(drop > effect for drop in ctrl_drops)
        ),
        "java_control_response": bool(
            complete_groups
            and not (all(drop <= 0 for drop in ctrl_drops) or (_median(ctrl_means) or 0) >= (_median(base_means) or 0))
        ),
    }
    base_lane_shares = _baseline_lane_shares(java_base_metrics)
    base_od_shares = _baseline_od_shares(java_base_metrics)
    lane_std: list[float] = []
    od_std: list[float] = []
    for ctrl_m in java_ctrl_metrics:
        lane_val = _standardized_mean(ctrl_m["by_lane"], base_lane_shares, "lane")
        od_val = _standardized_mean(ctrl_m["by_od"], base_od_shares, "od")
        if lane_val is not None:
            lane_std.append(lane_val)
        if od_val is not None:
            od_std.append(od_val)
    composition_ok = bool(
        complete_groups and len(lane_std) == len(labels) and len(od_std) == len(labels)
        and _median(base_means) is not None
        and _median(base_means) > _median(lane_std)
        and _median(base_means) > _median(od_std)
    )
    over_ok = bool(
        complete_groups
        and _median(ctrl_over) is not None and _median(base_over) is not None
        and _median(ctrl_over) < _median(base_over)
        and (_median(base_over) - _median(ctrl_over)) >= min_over_diff
    )
    group_checks["java_composition_robust"] = composition_ok
    group_checks["java_over_limit_response"] = over_ok
    for label in labels:
        repeat_checks[label].update(group_checks)
    return {
        "checks": {**rust_checks, **group_checks},
        "repeat_checks": repeat_checks,
        "diagnostics": {
            "java_median_baseline_zone_mean": _median(base_means),
            "java_median_control_zone_mean": _median(ctrl_means),
            "java_permutation_p": p_value,
            "java_control_response_drops": ctrl_drops,
            "java_composition_lane_std": lane_std,
            "java_composition_od_std": od_std,
        },
    }
