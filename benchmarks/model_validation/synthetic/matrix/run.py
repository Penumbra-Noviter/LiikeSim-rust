"""0.7.0 五类合成路网正式矩阵执行器 CLI（保持 v1 预注册只读）。

三种模式：``--mode smoke``（仅 Rust，绝不启动 Java）、``--mode formal --confirm-formal``
（Rust + Java 正式矩阵，需显式授权）、``--verify <dir>``（纯离线复核封签与判定）。
"""
from __future__ import annotations

import argparse
import json
import math
import os
import sys
import time
from collections import Counter
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path
from typing import Any

_HERE = Path(__file__).resolve().parent
_ROOT = _HERE.parents[3]
if str(_ROOT) not in sys.path:
    sys.path.insert(0, str(_ROOT))

from benchmarks.experiments.execution import (  # noqa: E402
    DEFAULT_EXE, default_jar_path, default_java_path, now_utc, write_json,
)
from benchmarks.experiments.profile import canonical_sha256, file_sha256  # noqa: E402
from benchmarks.experiments.protocol import (  # noqa: E402
    ProtocolError, connect, get_all_vehicles, get_edge_ids, get_simulation_time, set_rsu_speed_limit, step,
)
from benchmarks.experiments.sealed_matrix import freeze_json  # noqa: E402
from benchmarks.experiments.server import start_server, start_with_retry  # noqa: E402
from benchmarks.model_validation.synthetic.matrix import evidence as ev  # noqa: E402
from benchmarks.model_validation.synthetic.v1 import check as v1_check  # noqa: E402
from benchmarks.model_validation.synthetic.v2 import check as v2_check  # noqa: E402
from benchmarks.model_validation.synthetic.v3 import check as v3_check  # noqa: E402
from benchmarks.model_validation.synthetic.v4 import check as v4_check  # noqa: E402
from benchmarks.model_validation.synthetic.v5 import check as v5_check  # noqa: E402
from benchmarks.model_validation.synthetic.v6 import check as v6_check  # noqa: E402
from benchmarks.model_validation.synthetic.v7 import check as v7_check  # noqa: E402
from tools import multi_io_validation as mv  # noqa: E402

__all__ = ["DEFAULT_PORT", "DEFAULT_TRAJ_EXE", "execute_matrix", "main", "run_protocol_session", "verify_matrix_dir"]

DEFAULT_TRAJ_EXE = "target/release/traj_diag.exe"
DEFAULT_PORT = 7000
CATALOGS = {
    "v1": v1_check, "v2": v2_check, "v3": v3_check, "v4": v4_check,
    "v5": v5_check, "v6": v6_check, "v7": v7_check,
}


def _apply_tick_events(
    sim: Any, events: Sequence[Mapping[str, Any]], tick: int, tick_s: float,
    lane_events: list[dict[str, Any]], signal_events: list[dict[str, Any]],
    event_receipts: list[dict[str, Any]], errors: list[str],
) -> str:
    set_limit_reply = ""
    for item in events:
        cmd, params = str(item["command"]), dict(item["params"])
        if cmd == "setRsuSpeedLimit":
            try:
                reply = set_rsu_speed_limit(sim, str(params["rsuId"]), float(params["speedLimitKmh"]))
            except ProtocolError as exc:
                reply = str(exc.details.get("reply") or exc)
            set_limit_reply = reply
        else:
            reply = sim.call(cmd, params)
            if cmd == "setLaneOpen":
                lane_events.append({
                    "t": ev.tick_to_t(tick, tick_s), "tick": tick, "edge": int(params["edgeId"]),
                    "lane": int(params["laneId"]), "is_open": int(params["isOpen"]),
                    "reply": reply, "ok": ev.reply_ok(cmd, reply),
                })
            else:
                signal_events.append({
                    "t": ev.tick_to_t(tick, tick_s), "tick": tick, "command": cmd, "params": params, "reply": reply,
                })
        ok = ev.reply_ok(cmd, reply)
        event_receipts.append({"tick": tick, "t": ev.tick_to_t(tick, tick_s), "command": cmd,
                               "params": params, "reply": reply, "ok": ok})
        if not ok:
            errors.append(f"tick {tick}: {cmd} failed: {reply!r}")
    return set_limit_reply


def _observe_signals(sim: Any, light_ids: Sequence[int], tick: int, tick_s: float,
                     out: list[dict[str, Any]]) -> None:
    for light_id in light_ids:
        reply = sim.call("getSingleTrafficLightInfo", {"trafficLightId": light_id, "attributes": ["currentPhaseId"]})
        phase = None
        try:
            parsed = json.loads(reply or "{}")
            if isinstance(parsed, dict) and parsed.get("currentPhaseId") is not None:
                phase = int(parsed["currentPhaseId"])
        except (ValueError, TypeError):
            phase = None
        out.append({"t": ev.tick_to_t(tick, tick_s), "tick": tick, "traffic_light_id": light_id,
                    "reply": reply, "current_phase_id": phase})


def run_protocol_session(
    profile: Mapping[str, Any], spec: Mapping[str, Any], *, session_dir: Path, port: int,
    root: Path, exe: Path, jar: Path | None, java: Path | None, road_lengths: Mapping[int, float],
) -> dict[str, Any]:
    """启动单引擎执行一次协议会话，采集回执、相位观察、穿越记录与逐车账本。"""
    engine, arm, timing = str(spec["engine"]), str(spec["arm"]), profile["timing"]
    tick_s, total_ticks, duration_s = float(timing["tick_s"]), int(timing["total_ticks"]), float(timing["duration_s"])
    tol = float(profile["sampling"]["time_tolerance_s"])
    exit_edges = {int(e) for e in profile["network"]["exits"]}
    zone = profile.get("vsl_zone")
    zone_edges = frozenset(int(e) for e in zone["whole_roads"]) if zone else frozenset()
    zone_upstream = {int(k): float(v) for k, v in zone["upstream_tail_m"].items()} if zone else {}
    zone_win = tuple(timing["windows_ticks"]["zone"]) if zone and "zone" in timing["windows_ticks"] else None
    apply_tick = ev.vsl_apply_tick(profile)
    lengths = dict(road_lengths)
    single_bands = ev.single_window_defs(profile)
    record_crossings = "ordered_paths" in profile["acceptance"]["behavior"]

    events_by_tick: dict[int, list[dict[str, Any]]] = {}
    limit_kmh: float | None = None
    for item in profile["arms"][arm].get("events") or ():
        events_by_tick.setdefault(int(item["tick"]), []).append(dict(item))
        if item.get("command") == "setRsuSpeedLimit":
            limit_kmh = float(item["params"]["speedLimitKmh"])
    limit_ms = (limit_kmh / 3.6) if limit_kmh is not None else None
    obs_by_tick: dict[int, list[int]] = {}
    for obs_tick, light_id in ev.expected_phase_obs(profile):
        obs_by_tick.setdefault(obs_tick, []).append(light_id)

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
    zone_sum = zone_n = zone_over = zone_sum_before = zone_n_before = 0
    zone_edge_n: Counter[int] = Counter()
    lane_n: Counter[tuple[int, int]] = Counter()
    trans_n: Counter[tuple[int, int, int, int]] = Counter()
    crossings: dict[str, list[tuple[int, int, int]]] = {}
    last_nt: dict[str, tuple[int, int]] = {}
    lane_events: list[dict[str, Any]] = []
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
        kwargs: dict[str, Any] = {"port": int(port), "cwd": work_dir, "log_path": session_dir / "server.log",
                                  "net_path": net_path, "time_step": tick_s}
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
                    if tick in events_by_tick:
                        rsu_reply = _apply_tick_events(sim, events_by_tick[tick], tick, tick_s,
                                                       lane_events, signal_events, event_receipts, errors)
                        set_limit_reply = rsu_reply or set_limit_reply
                    if tick in obs_by_tick:
                        _observe_signals(sim, obs_by_tick[tick], tick, tick_s, signal_obs)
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
                            ledger[vid] = {"first_edge": edge, "last_edge": edge,
                                           "last_nontransfer_edge": None if transfer else edge,
                                           "first_tick": tick, "last_tick": tick, "samples": 1,
                                           "nontransfer_samples": 0 if transfer else 1,
                                           "exited": False, "exit_tick": None}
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
                        lane_n[(edge, lane)] += 1
                        prev_cell = last_nt.get(vid)
                        crossed = prev_cell is not None and prev_cell[0] != edge
                        if crossed:
                            trans_n[(prev_cell[0], prev_cell[1], edge, lane)] += 1
                            if record_crossings:
                                crossings.setdefault(vid, []).append((prev_cell[0], edge, tick))
                        last_nt[vid] = (edge, lane)
                        for bname, lo_t, hi_t in single_bands:
                            if lo_t <= tick <= hi_t:
                                b_lane[bname][(edge, lane)] += 1
                                b_spd_s[bname][edge] = b_spd_s[bname].get(edge, 0.0) + speed
                                b_spd_n[bname][edge] = b_spd_n[bname].get(edge, 0) + 1
                                if crossed:
                                    b_trans[bname][(prev_cell[0], prev_cell[1], edge, lane)] += 1
                                if speed < mv.STOPPED_SPEED_EPS:
                                    b_stop[bname][edge] += 1
                        if zone_win is not None and mv.zone_contains(edge, pos, lengths, zone_edges, zone_upstream):
                            if tick <= apply_tick:
                                zone_sum_before += speed
                                zone_n_before += 1
                            if zone_win[0] <= tick <= zone_win[1]:
                                zone_sum += speed
                                zone_n += 1
                                zone_edge_n[edge] += 1
                                if limit_ms is not None and speed > limit_ms + 0.5:
                                    zone_over += 1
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
    except Exception as exc:  # noqa: BLE001 - 保留失败现场供 session_matrix 判定
        errors.append(f"{type(exc).__name__}: {exc}")
    present_end = len(active_prev)
    return {
        "start_attempts": start_attempts, "start_replies": start_replies,
        "first_start_failure": first_start_failure, "arm_network": arm_net_hashes,
        "tick_stats": {"total_ticks": total_ticks, "ticks_completed": ticks_completed,
                       "first_time_s": first_time_s, "last_time_s": last_time_s,
                       "time_monotonic": time_monotonic, "max_time_error_s": max_time_error_s},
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
            "zone_before_limit_mean_speed": (zone_sum_before / zone_n_before) if zone_n_before else None,
            "zone_before_limit_samples": zone_n_before,
            "set_limit_reply": set_limit_reply, "sentinel_ok": sentinel_ok, "time_checks_ok": time_ok,
            "errors": errors, "valid": (not errors) and sentinel_ok and time_ok and entered > 0,
            "lane_events": lane_events, "signal_events": signal_events, "signal_observations": signal_obs,
            **({"crossings": {k: [list(x) for x in v] for k, v in sorted(crossings.items())}}
               if record_crossings else {}),
            "lane_samples": {f"{e}:{l}": n for (e, l), n in sorted(lane_n.items())},
            "edge_transitions": {f"{fe}:{fl}->{te}:{tl}": n for (fe, fl, te, tl), n in sorted(trans_n.items())},
            "window_stats": {
                n: {"lane_samples": {f"{e}:{l}": c for (e, l), c in sorted(b_lane[n].items())},
                    "edge_mean_speed": {str(e): round(b_spd_s[n][e] / b_spd_n[n][e], 4)
                                        if b_spd_n[n].get(e) else None for e in sorted(b_spd_s[n])},
                    "edge_transitions": {f"{fe}:{fl}->{te}:{tl}": c
                                         for (fe, fl, te, tl), c in sorted(b_trans[n].items())},
                    "edge_stopped_samples": {str(e): c for e, c in sorted(b_stop[n].items())}}
                for n, _, _ in single_bands
            },
            "wall_seconds": round(time.perf_counter() - t0, 3),
        },
    }


def _assemble_group_repeat_checks(
    shared_checks: Mapping[str, Any] | None, label_checks: Mapping[str, Any] | None,
    labels: Sequence[str],
) -> dict[str, dict[str, bool]]:
    """Merge tool-level checks (static/rust) into every Java repeat record."""
    shared = dict(shared_checks or {})
    per_label = label_checks or {}
    return {
        str(label): {**shared, **dict(per_label.get(label) or {})}
        for label in labels
    }


def _evaluate_tool(name: str, profile: Mapping[str, Any], static: dict[str, Any], traj: dict[str, Any],
                   rust_raw: Mapping[str, dict[str, Any]], java_raw: Mapping[str, dict[str, Any]] | None) -> dict[str, bool]:
    tool = ev.load_tool(profile)
    if hasattr(tool, "evaluate_matrix"):
        return dict(tool.evaluate_matrix(profile, static, traj, dict(rust_raw), None).get("checks", {}))
    if name == "signal_corridor":
        return dict(tool.evaluate(static, traj, dict(rust_raw), dict(java_raw) if java_raw is not None else None)["checks"])
    rust_sum = {arm: tool.summarize_run(raw) for arm, raw in rust_raw.items()}
    java_sum = {arm: tool.summarize_run(raw) for arm, raw in java_raw.items()} if java_raw is not None else None
    return dict(tool.evaluate(static, traj, rust_sum, java_sum)["checks"])


def _process_profiles(
    profiles: Sequence[str], loaded: Mapping[str, dict[str, Any]], inputs: Mapping[str, Any], out: Path, *,
    mode: str, root: Path, exe: Path, traj_exe: Path, jar: Path | None, java: Path | None, port: int,
    resume: bool, verify_only: bool, inputs_ok: bool, session_runner: Callable[..., Mapping[str, Any]] | None,
    catalog: Any,
) -> dict[str, Any]:
    results: dict[str, Any] = {}
    for name in profiles:
        profile, snap = loaded[name], inputs["profiles"][name]
        tool = ev.load_tool(profile)
        run_session = session_runner if session_runner is not None else getattr(
            tool, "run_protocol_session", run_protocol_session)
        net_path = (root / profile["network"]["canonical_path"]).resolve()
        static = tool.network_static_checks(net_path)
        road_lengths = {int(k): float(v) for k, v in static["road_lengths"].items()}
        pdir = out / name
        traj_id = {"profile_id": name, "profile_canonical_sha256": snap["canonical_sha256"],
                   "traj_exe_sha256": inputs["binaries"]["traj_exe"]["sha256"],
                   "network_sha256_wrapper": profile["network"]["sha256_wrapper"],
                   "duration_s": float(profile["timing"]["duration_s"])}
        traj_rec, traj_state = ev.load_or_run_sealed(
            pdir / "traj_repro", traj_id,
            lambda _d, _te=traj_exe, _np=net_path, _dur=float(profile["timing"]["duration_s"]): mv.run_traj_repro(_te, _np, _dur),
            resume=resume, verify_only=verify_only,
        )
        plan = ev.build_session_plan(profile, mode)
        expected_keys = {s["key"] for s in plan}
        sessions_root = pdir / "sessions"
        extra = (sorted(d.name for d in sessions_root.iterdir() if d.is_dir() and d.name not in expected_keys)
                 if sessions_root.is_dir() else [])
        states: dict[str, str] = {}
        records: dict[str, dict[str, Any]] = {}
        for spec in plan:
            ident = ev.session_identity(snap, spec, inputs["binaries"], profile)
            rec, st = ev.load_or_run_sealed(
                sessions_root / spec["key"], ident,
                lambda sdir, _p=profile, _s=spec, _rl=road_lengths: run_session(
                    _p, _s, session_dir=sdir, port=port, root=root, exe=exe, jar=jar, java=java, road_lengths=_rl
                ),
                resume=resume, verify_only=verify_only,
            )
            states[spec["key"]] = st
            if rec is not None:
                records[spec["key"]] = rec
        rust_raw = {s["arm"]: records[s["key"]]["run"] for s in plan if s["engine"] == "rust" and s["key"] in records}
        traj_eval = traj_rec if traj_rec is not None else {"ok": False}
        if mode == "smoke":
            ic = ev.evaluate_integrity(profile, plan=plan, session_states=states, session_records=records,
                                       extra_sessions=extra, traj_state=traj_state, traj_record=traj_rec, inputs_ok=inputs_ok)
            ch = _evaluate_tool(name, profile, static, traj_eval, rust_raw, None)
            results[name] = ev.summarize_profile_inventory(name, profile, plan, states, records, traj_rec, ic, ch,
                                                           mode=mode, verdict=ev.SMOKE_VERDICT, catalog=catalog)
        else:
            overall_ic = ev.evaluate_integrity(profile, plan=plan, session_states=states, session_records=records,
                                               extra_sessions=extra, traj_state=traj_state, traj_record=traj_rec,
                                               inputs_ok=inputs_ok)
            repeat_records: dict[str, dict[str, bool]] = {}
            all_ch: dict[str, bool] = {}
            if hasattr(tool, "evaluate_matrix"):
                java_by_label = {
                    label: {s["arm"]: records[s["key"]]["run"] for s in plan
                            if s["engine"] == "java" and s["repeat"] == label and s["key"] in records}
                    for label in profile["runs"]["java_repeats"]
                }
                try:
                    matrix_result = tool.evaluate_matrix(profile, static, traj_eval, rust_raw, java_by_label)
                except (KeyError, TypeError, ValueError):
                    matrix_result = {}
                merged = _assemble_group_repeat_checks(
                    matrix_result.get("checks"), matrix_result.get("repeat_checks"),
                    profile["runs"]["java_repeats"],
                )
                for label in profile["runs"]["java_repeats"]:
                    ic_r = ev.evaluate_integrity(profile, plan=plan, session_states=states, session_records=records,
                                                 extra_sessions=extra, traj_state=traj_state, traj_record=traj_rec,
                                                 inputs_ok=inputs_ok, repeat_filter=label)
                    ch_r = merged[label]
                    repeat_records[label] = {**ch_r, **ic_r}
                    for k, v in ch_r.items():
                        all_ch[k] = all_ch.get(k, True) and bool(v)
            else:
                for label in profile["runs"]["java_repeats"]:
                    ic_r = ev.evaluate_integrity(profile, plan=plan, session_states=states, session_records=records,
                                                 extra_sessions=extra, traj_state=traj_state, traj_record=traj_rec,
                                                 inputs_ok=inputs_ok, repeat_filter=label)
                    java_raw = {s["arm"]: records[s["key"]]["run"] for s in plan
                                if s["engine"] == "java" and s["repeat"] == label and s["key"] in records}
                    ch_r = _evaluate_tool(name, profile, static, traj_eval, rust_raw,
                                          java_raw if len(java_raw) == len(profile["arms"]) else None)
                    repeat_records[label] = {**ch_r, **ic_r}
                    for k, v in ch_r.items():
                        all_ch[k] = all_ch.get(k, True) and bool(v)
            verdict = catalog.decide(name, repeat_records)
            results[name] = ev.summarize_profile_inventory(name, profile, plan, states, records, traj_rec,
                                                           overall_ic, all_ch, mode=mode, verdict=verdict,
                                                           repeat_verdict_inputs=repeat_records, catalog=catalog)
    return results


def execute_matrix(
    *, mode: str, out_dir: Path, profiles: Sequence[str] | None = None, confirm_formal: bool = False,
    resume: bool = False, port: int = DEFAULT_PORT, root: Path = _ROOT, exe: Path | None = None,
    traj_exe: Path | None = None, jar: Path | None = None, java: Path | None = None,
    session_runner: Callable[..., Mapping[str, Any]] | None = None, profile_version: str = "v1",
) -> int:
    """运行 Rust-only smoke 或显式授权的 formal 全矩阵，落盘密封记录与清单。"""
    if mode not in ev.MODES:
        print(f"[matrix] 未知模式: {mode!r}", file=sys.stderr)
        return 2
    if mode == "formal" and not confirm_formal:
        print("[matrix] formal 全矩阵需显式 --confirm-formal（须用户明确授权，绝不自动启动 Java）", file=sys.stderr)
        return 2
    if mode == "formal" and int(port) != DEFAULT_PORT:
        print(f"[matrix] formal 原版 Java jar 固定端口 {DEFAULT_PORT}，拒绝 --port {port}", file=sys.stderr)
        return 2
    catalog = CATALOGS.get(profile_version)
    if catalog is None:
        print(f"[matrix] 未知预注册版本: {profile_version!r}", file=sys.stderr)
        return 2
    selected = list(profiles) if profiles else list(catalog.PROFILES)
    if any(n not in catalog.PROFILES for n in selected) or len(set(selected)) != len(selected):
        print(f"[matrix] 非法或重复 profile 列表: {selected}", file=sys.stderr)
        return 2
    exe_p = Path(exe) if exe is not None else root / DEFAULT_EXE
    traj_p = Path(traj_exe) if traj_exe is not None else root / DEFAULT_TRAJ_EXE
    jar_p = Path(jar) if jar is not None else (Path(default_jar_path()) if mode == "formal" else None)
    java_p = Path(java) if java is not None else (Path(default_java_path()) if mode == "formal" else None)
    out = Path(out_dir)
    try:
        version_token = None if profile_version == "v1" else profile_version
        loaded, inputs = ev.collect_inputs(selected, mode=mode, root=root, exe=exe_p, traj_exe=traj_p,
                                           jar=jar_p, java=java_p, catalog=catalog,
                                           profile_version=version_token)
        manifest_path, inputs_path = out / "manifest.json", out / "inputs.json"
        if resume:
            if not inputs_path.is_file():
                raise ev.MatrixError("--resume 需要既有 inputs.json")
            freeze_json(inputs_path, inputs, check=True)
            if manifest_path.is_file():
                prev = ev.read_json(manifest_path)
                if prev.get("mode") != mode or prev.get("profiles") != selected:
                    raise ev.MatrixError("--resume 模式或 profile 列表与既有 manifest 不一致")
                created_at = prev.get("created_at", now_utc())
            else:
                # 中断可能发生在最终清单写入前；inputs.json 与密封单元足以恢复。
                created_at = now_utc()
        else:
            if out.exists() and any(out.iterdir()):
                raise ev.MatrixError(f"输出目录非空，拒绝覆盖（如需续跑请传 --resume）: {out}")
            out.mkdir(parents=True, exist_ok=True)
            freeze_json(inputs_path, inputs, check=False)
            created_at = now_utc()
    except (ev.MatrixError, ValueError, OSError) as exc:
        print(f"[matrix] 预检失败: {exc}", file=sys.stderr)
        return 2
    results = _process_profiles(selected, loaded, inputs, out, mode=mode, root=root, exe=exe_p, traj_exe=traj_p,
                                jar=jar_p, java=java_p, port=port, resume=resume, verify_only=False,
                                inputs_ok=True, session_runner=session_runner, catalog=catalog)
    unchanged, reasons = ev.inputs_unchanged(selected, inputs, root=root, exe=exe_p, traj_exe=traj_p,
                                             jar=jar_p, java=java_p, catalog=catalog,
                                             profile_version=version_token)
    if not unchanged:
        for item in results.values():
            item["integrity_checks"]["input_fingerprints"] = False
            item["ok"] = False
            if mode == "formal":
                item["formal_verdict"] = "invalid"
                for rep_checks in (item.get("repeat_checks") or {}).values():
                    rep_checks["input_fingerprints"] = False
    overall = ev.overall_verdict(mode, results)
    all_ok = unchanged and all(item["ok"] for item in results.values())
    inventory = {"schema_version": 1, "mode": mode, "all_ok": all_ok, "profiles": results}
    manifest = {
        "schema_version": 1, "mode": mode, "formal_matrix": mode == "formal",
        "created_at": created_at, "updated_at": now_utc(), "git_head": inputs["git_head"],
        "profiles": selected, "inputs_sha256": canonical_sha256(inputs),
        "inputs_unchanged": unchanged, "inputs_drift_reasons": reasons, "binaries": inputs["binaries"],
        "overall_verdict": overall, "all_ok": all_ok,
        "profile_verdicts": {n: r["formal_verdict"] for n, r in results.items()},
        "exit_code": 0 if all_ok else 1,
    }
    if profile_version != "v1":
        manifest["profile_version"] = profile_version
    write_json(out / "inventory.json", inventory)
    write_json(manifest_path, manifest)
    (out / "REPORT.md").write_text(ev.render_markdown(manifest, inventory), encoding="utf-8")
    print(json.dumps({"mode": mode, "all_ok": all_ok, "overall_verdict": overall, "inputs_unchanged": unchanged,
                      "profile_verdicts": manifest["profile_verdicts"]}, ensure_ascii=False, indent=2))
    return 0 if all_ok else 1


def _verify_binaries(
    recorded: Mapping[str, Any], overrides: Mapping[str, Path | None],
) -> tuple[dict[str, Any], list[str]]:
    """比对归档记录的程序指纹与当前可执行文件；不改写归档、不执行程序。"""
    groups: dict[str, list[str]] = {"verified": [], "relocated": [], "missing": [], "drift": []}
    reasons: list[str] = []
    details: dict[str, Any] = {}
    for key in sorted(recorded):
        rec = recorded[key]
        if not isinstance(rec, Mapping) or not isinstance(rec.get("path"), str) or not rec["path"]:
            groups["missing"].append(key)
            reasons.append(f"binaries.{key} 记录非法")
            continue
        override = overrides.get(key)
        path = Path(override) if override is not None else Path(rec["path"])
        label = str(path)
        if not path.is_file():
            groups["missing"].append(key)
            reasons.append(f"binaries.{key} 缺失: {label}")
            details[key] = {"recorded_path": rec["path"], "checked_path": label, "status": "missing"}
            continue
        actual_sha = file_sha256(path)
        actual_bytes = path.stat().st_size
        same_bytes = actual_sha is not None and actual_sha == rec.get("sha256") and actual_bytes == rec.get("bytes")
        same_path = (os.path.normcase(os.path.abspath(str(path)))
                     == os.path.normcase(os.path.abspath(rec["path"])))
        status = ("verified" if same_path else "relocated") if same_bytes else "drift"
        groups[status].append(key)
        details[key] = {
            "recorded_path": rec["path"], "checked_path": label, "status": status,
            "recorded_sha256": rec.get("sha256"), "actual_sha256": actual_sha,
            "recorded_bytes": rec.get("bytes"), "actual_bytes": actual_bytes,
        }
        if status == "drift":
            reasons.append(f"binaries.{key} 漂移: 当前 {actual_sha}/{actual_bytes} B 与记录不一致")
    if groups["missing"] or groups["drift"]:
        status = "+".join(name for name in ("missing", "drift") if groups[name])
    elif groups["relocated"]:
        status = "relocated"
    else:
        status = "verified"
    summary = {"status": status, **groups, "details": details}
    return summary, reasons


def verify_matrix_dir(
    out_dir: Path, *, root: Path = _ROOT, exe: Path | None = None,
    traj_exe: Path | None = None, jar: Path | None = None, java: Path | None = None,
) -> tuple[bool, dict[str, Any]]:
    """离线校验密封目录的指纹、封签、五项完整性与重算判定；绝不启动仿真。

    ``archive_only_ok`` 只依赖归档内容（封签、会话矩阵、完整性、判定与清单）；
    所有已记录程序必须存在且字节/摘要一致（可用 ``--exe`` 等指向同字节新路径），
    ``ok`` 才为真。程序缺失或漂移会列入 ``program_status`` 与 ``unverified``。
    """
    out = Path(out_dir)
    mp, ip, vp = out / "manifest.json", out / "inputs.json", out / "inventory.json"
    if not (mp.is_file() and ip.is_file() and vp.is_file()):
        return False, {"error": "缺少 manifest.json / inputs.json / inventory.json"}
    try:
        manifest, inputs, saved_inv = ev.read_json(mp), ev.read_json(ip), ev.read_json(vp)
    except (OSError, ValueError, TypeError) as exc:
        return False, {"error": f"清单 JSON 读取失败: {exc}"}
    if not all(isinstance(x, Mapping) for x in (manifest, inputs, saved_inv)):
        return False, {"error": "manifest / inputs / inventory 必须为 JSON 对象"}
    if canonical_sha256(inputs) != manifest.get("inputs_sha256"):
        return False, {"error": "inputs_sha256 与 manifest 不一致"}
    mode, profiles = manifest.get("mode"), manifest.get("profiles")
    profile_version = str(manifest.get("profile_version") or inputs.get("profile_version") or "v1")
    catalog = CATALOGS.get(profile_version)
    if (catalog is None or mode not in ev.MODES or not isinstance(profiles, list) or not profiles
            or len(set(profiles)) != len(profiles) or any(n not in catalog.PROFILES for n in profiles)):
        return False, {"error": f"非法 mode 或 profiles: {mode!r} / {profiles!r}"}
    if (inputs.get("mode") != mode or saved_inv.get("mode") != mode
            or manifest.get("formal_matrix") is not (mode == "formal")
            or inputs.get("formal_matrix") is not (mode == "formal") or inputs.get("reruns") != 0):
        return False, {"error": "manifest / inputs / inventory 模式或 reruns 字段不一致"}
    if profile_version != "v1" and inputs.get("profile_version") != profile_version:
        return False, {"error": "manifest / inputs 预注册版本不一致"}
    loaded: dict[str, dict[str, Any]] = {}
    for name in profiles:
        try:
            loaded[name] = catalog.load_profile(name, root=root)
        except (ValueError, OSError) as exc:
            return False, {"error": f"{name} 预注册校验失败: {exc}"}
    try:
        current_profiles = {name: ev.profile_snapshot(name, root, catalog=catalog) for name in profiles}
    except (OSError, ValueError) as exc:
        return False, {"error": f"预注册快照重算失败: {exc}"}
    profiles_ok = isinstance(inputs.get("profiles"), Mapping) and current_profiles == inputs["profiles"]
    reasons = [] if profiles_ok else ["profiles 漂移"]
    recorded_bins = inputs.get("binaries") if isinstance(inputs.get("binaries"), Mapping) else {}
    overrides = {"exe": exe, "traj_exe": traj_exe, "jar": jar, "java": java}
    program_status, binary_reasons = _verify_binaries(recorded_bins, overrides)
    reasons.extend(binary_reasons)
    binary_ok = not program_status["missing"] and not program_status["drift"]
    inputs_ok = profiles_ok and binary_ok
    recorded = {key: Path(str((recorded_bins.get(key) or {}).get("path") or "")) for key in ("exe", "traj_exe")}
    jar_p = Path(overrides["jar"]) if jar is not None else Path(str((recorded_bins.get("jar") or {}).get("path") or ""))
    java_p = Path(overrides["java"]) if java is not None else Path(str((recorded_bins.get("java") or {}).get("path") or ""))
    exe_p = Path(overrides["exe"]) if exe is not None else recorded["exe"]
    traj_p = Path(overrides["traj_exe"]) if traj_exe is not None else recorded["traj_exe"]
    try:
        recomputed = _process_profiles(profiles, loaded, inputs, out, mode=mode, root=root, exe=exe_p,
                                       traj_exe=traj_p, jar=jar_p, java=java_p, port=DEFAULT_PORT,
                                       resume=False, verify_only=True, inputs_ok=profiles_ok,
                                       session_runner=None, catalog=catalog)
    except (OSError, ValueError, TypeError, KeyError) as exc:
        return False, {"error": f"密封记录重算失败: {exc}"}
    overall = ev.overall_verdict(mode, recomputed)
    saved_profiles = saved_inv.get("profiles") if isinstance(saved_inv.get("profiles"), Mapping) else {}
    verdicts_match = {n: r["formal_verdict"] for n, r in recomputed.items()} == manifest.get("profile_verdicts")
    integrity_match = {n: r["integrity_checks"] for n, r in recomputed.items()} == {
        n: (saved_profiles.get(n) or {}).get("integrity_checks") for n in profiles
    }
    inv_match = set(saved_profiles) == set(profiles) and all(
        (saved_profiles[n].get("checks") == recomputed[n]["checks"]
         and saved_profiles[n].get("formal_verdict") == recomputed[n]["formal_verdict"]
         and saved_profiles[n].get("ok") is recomputed[n]["ok"]
         and (mode != "formal" or saved_profiles[n].get("repeat_checks") == recomputed[n].get("repeat_checks")))
        for n in profiles if isinstance(saved_profiles.get(n), Mapping)
    )
    archive_all_ok = profiles_ok and all(r["ok"] for r in recomputed.values())
    meta_match = (manifest.get("all_ok") is archive_all_ok and saved_inv.get("all_ok") is archive_all_ok
                  and manifest.get("exit_code") == (0 if archive_all_ok else 1)
                  and manifest.get("inputs_unchanged") is True
                  and overall == manifest.get("overall_verdict"))
    archive_only_ok = verdicts_match and integrity_match and inv_match and meta_match
    ok = archive_only_ok and binary_ok and archive_all_ok
    unverified = [f"binaries.{key}" for key in program_status["missing"] + program_status["drift"]]
    return ok, {
        "ok": ok, "mode": mode, "inputs_ok": inputs_ok, "profiles_ok": profiles_ok,
        "archive_only_ok": archive_only_ok, "matrix_all_ok": archive_all_ok, "binary_ok": binary_ok,
        "program_status": program_status, "unverified": unverified,
        "drift_reasons": reasons, "verdicts_match": verdicts_match,
        "integrity_match": integrity_match, "inventory_match": inv_match,
        "meta_match": meta_match, "overall_verdict": overall,
        "profile_verdicts": {n: r["formal_verdict"] for n, r in recomputed.items()},
        "profile_version": profile_version,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mode", choices=ev.MODES)
    parser.add_argument("--out", type=Path, help="输出目录（smoke/formal）")
    parser.add_argument("--verify", type=Path, help="离线校验已有输出目录（不启动仿真）")
    parser.add_argument("--version", choices=sorted(CATALOGS), default="v1", help="预注册版本，默认 v1")
    parser.add_argument("--profile", action="append", dest="profiles")
    parser.add_argument("--confirm-formal", action="store_true", help="显式确认运行 Java 正式矩阵")
    parser.add_argument("--resume", action="store_true", help="跳过已密封通过的单元（不重跑失败单元）")
    parser.add_argument("--port", type=int, default=DEFAULT_PORT)
    parser.add_argument("--exe", type=Path)
    parser.add_argument("--traj-exe", type=Path)
    parser.add_argument("--jar", type=Path)
    parser.add_argument("--java", type=Path)
    args = parser.parse_args(argv)
    if args.verify:
        if args.mode or args.out:
            parser.error("--verify 不能与 --mode / --out 同时使用")
        ok, detail = verify_matrix_dir(args.verify, exe=args.exe, traj_exe=args.traj_exe,
                                       jar=args.jar, java=args.java)
        print(json.dumps(detail, ensure_ascii=False, indent=2))
        return 0 if ok else 1
    if not args.mode or not args.out:
        parser.error("须提供 --mode 与 --out，或使用 --verify <dir>")
    return execute_matrix(mode=args.mode, out_dir=args.out, profiles=args.profiles,
                          confirm_formal=args.confirm_formal, resume=args.resume, port=args.port,
                          exe=args.exe, traj_exe=args.traj_exe, jar=args.jar, java=args.java,
                          profile_version=args.version)


if __name__ == "__main__":
    raise SystemExit(main())
