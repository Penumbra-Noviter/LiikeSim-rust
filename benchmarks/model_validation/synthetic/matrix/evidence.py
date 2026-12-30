"""五类合成路网矩阵的密封记录、输入指纹、完整性核验与清单渲染。

本模块不启动任何仿真进程；所有五项 ``integrity_checks`` 均由原始密封记录独立重算。
"""
from __future__ import annotations

import json
import subprocess
from collections import Counter
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path
from typing import Any

from benchmarks.experiments.demand import encode_network_bytes, network_hashes, sha256_hex
from benchmarks.experiments.execution import now_utc
from benchmarks.experiments.profile import canonical_sha256, file_sha256
from benchmarks.experiments.protocol import LIMIT_OK
from benchmarks.model_validation.synthetic.v1 import check as v1_check

__all__ = [
    "EVENT_OK_REPLIES",
    "INTEGRITY_KEYS",
    "MatrixError",
    "MODES",
    "SMOKE_VERDICT",
    "arm_network_spec",
    "binary_fingerprints",
    "build_session_plan",
    "check_event_receipts",
    "check_observation_coverage",
    "check_vehicle_ledger",
    "collect_inputs",
    "evaluate_integrity",
    "expected_phase_obs",
    "inputs_unchanged",
    "load_or_run_sealed",
    "load_tool",
    "overall_verdict",
    "profile_snapshot",
    "read_json",
    "render_markdown",
    "reply_ok",
    "resolve_arm_network",
    "session_identity",
    "summarize_profile_inventory",
    "tick_to_t",
    "vsl_apply_tick",
]

MODES = ("smoke", "formal")
SMOKE_VERDICT = "not-run-rust-smoke"
INTEGRITY_KEYS = (
    "input_fingerprints",
    "session_matrix",
    "observation_coverage",
    "event_receipts",
    "vehicle_ledger",
)
EVENT_OK_REPLIES: dict[str, tuple[str, bool]] = {
    "setRsuSpeedLimit": (LIMIT_OK, False),
    "setLaneOpen": ("设置车道开闭状态成功", False),
    "setPhaseState": ("设置信号灯相位状态成功", True),
    "setCurrentPhaseId": ("设置信号灯相位成功", True),
}


class MatrixError(ValueError):
    """输出目录冲突、密封损坏、身份漂移或模式用法非法。"""


def read_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def write_new_json(path: Path, payload: Mapping[str, Any]) -> None:
    with path.open("x", encoding="utf-8") as stream:
        json.dump(payload, stream, ensure_ascii=False, allow_nan=False, indent=2, sort_keys=True)
        stream.write("\n")


def load_tool(profile: Mapping[str, Any]) -> Any:
    import importlib

    return importlib.import_module("tools." + Path(str(profile["tool"])).stem)


def git_head(root: Path) -> str | None:
    try:
        cp = subprocess.run(["git", "rev-parse", "HEAD"], cwd=str(root), capture_output=True, text=True, timeout=10)
    except (OSError, subprocess.SubprocessError):
        return None
    return cp.stdout.strip() if cp.returncode == 0 and cp.stdout.strip() else None


def tick_to_t(tick: int, tick_s: float) -> int | float:
    if abs(tick_s - 0.1) < 1e-12 and tick % 10 == 0:
        return tick // 10
    return round(tick * tick_s, 6)


def expected_phase_obs(profile: Mapping[str, Any]) -> tuple[tuple[int, int], ...]:
    obs = profile["timing"].get("phase_observations")
    if not obs:
        return ()
    nodes = sorted(int(n) for n in profile["network"].get("signal_nodes", []))
    ticks = range(int(obs["first_tick"]), int(obs["last_tick"]) + 1, int(obs["step_ticks"]))
    return tuple((int(tick), node) for tick in ticks for node in nodes)


def vsl_apply_tick(profile: Mapping[str, Any]) -> int:
    for arm_spec in profile["arms"].values():
        for ev in arm_spec.get("events") or ():
            if ev.get("command") == "setRsuSpeedLimit":
                return int(ev["tick"])
    return 0


def single_window_defs(profile: Mapping[str, Any]) -> list[tuple[str, int, int]]:
    return [
        (name, int(bounds[0]), int(bounds[1]))
        for name, bounds in profile["timing"].get("windows_ticks", {}).items()
        if name != "zone" and isinstance(bounds, list) and len(bounds) == 2 and all(isinstance(x, int) for x in bounds)
    ]


def arm_network_spec(profile: Mapping[str, Any], arm: str) -> dict[str, Any]:
    variant = profile["arms"][arm].get("network_override")
    if not variant:
        net = profile["network"]
        return {k: net[k] for k in ("bytes", "sha256_wrapper", "sha256_decoded")} | {
            "path": net["canonical_path"], "derived_offset_s": None,
        }
    return {
        "path": f"<derived:{profile['id']}:{arm}:offset{variant['offset_s']}>",
        "bytes": variant["bytes"],
        "sha256_wrapper": variant["sha256_wrapper"],
        "sha256_decoded": variant["sha256_decoded"],
        "derived_offset_s": int(variant["offset_s"]),
    }


def resolve_arm_network(profile: Mapping[str, Any], arm: str, work_dir: Path, root: Path) -> tuple[Path, dict[str, Any]]:
    variant = profile["arms"][arm].get("network_override")
    if not variant:
        net_path = (root / profile["network"]["canonical_path"]).resolve()
        return net_path, network_hashes(net_path)
    text = load_tool(profile).build_network_xml(downstream_offset=int(variant["offset_s"]))
    raw = encode_network_bytes(text)
    hashes = {
        "bytes": len(raw), "decoded_bytes": len(text.encode("utf-8")),
        "sha256_wrapper": sha256_hex(raw), "sha256_decoded": sha256_hex(text.encode("utf-8")),
    }
    if any(hashes[k] != variant[k] for k in ("bytes", "sha256_wrapper", "sha256_decoded")):
        raise MatrixError(f"{profile['id']}/{arm} 派生路网指纹不一致")
    work_dir.mkdir(parents=True, exist_ok=True)
    target = (work_dir / f"{profile['id']}_{arm}_offset{variant['offset_s']}.xml").resolve()
    target.write_bytes(raw)
    return target, hashes


def binary_fingerprints(*, mode: str, exe: Path, traj_exe: Path,
                        jar: Path | None, java: Path | None) -> dict[str, dict[str, Any]]:
    items: list[tuple[str, Path | None]] = [("exe", exe), ("traj_exe", traj_exe)]
    if mode == "formal":
        items.extend([("jar", jar), ("java", java)])
    out: dict[str, dict[str, Any]] = {}
    for key, path in items:
        if path is None or not Path(path).is_file():
            raise MatrixError(f"缺少必需可执行/依赖文件 {key}: {path}")
        resolved = Path(path).resolve()
        out[key] = {"path": str(resolved), "bytes": resolved.stat().st_size, "sha256": file_sha256(resolved)}
    return out


def profile_snapshot(name: str, root: Path, *, catalog: Any = v1_check) -> dict[str, Any]:
    data = catalog.load_profile(name, root=root)
    profile_root = getattr(catalog, "PROFILE_ROOT", "benchmarks/model_validation/synthetic/v1/profiles")
    rel = f"{profile_root}/{name}.json"
    return {
        "id": name, "status": data["status"], "rel_path": rel,
        "external_anchor": catalog.PROFILES[name],
        "canonical_sha256": canonical_sha256(data),
        "file_sha256": file_sha256(root / rel),
        "network": {k: data["network"][k] for k in ("canonical_path", "bytes", "sha256_wrapper", "sha256_decoded")},
        "source_sha256_lf": dict(data["source_sha256_lf"]),
        "offset_variants": {
            arm: dict(spec["network_override"])
            for arm, spec in data["arms"].items() if spec.get("network_override")
        },
    }


def collect_inputs(profiles: Sequence[str], *, mode: str, root: Path, exe: Path, traj_exe: Path,
                   jar: Path | None, java: Path | None, catalog: Any = v1_check,
                   profile_version: str | None = None) -> tuple[dict[str, dict[str, Any]], dict[str, Any]]:
    loaded = {name: catalog.load_profile(name, root=root) for name in profiles}
    inputs = {
        "schema_version": 1, "mode": mode, "formal_matrix": mode == "formal",
        "git_head": git_head(root),
        "profiles": {name: profile_snapshot(name, root, catalog=catalog) for name in profiles},
        "binaries": binary_fingerprints(mode=mode, exe=exe, traj_exe=traj_exe, jar=jar, java=java),
        "demand_seed": "default", "rust_seed": "default", "reruns": 0,
    }
    if profile_version is not None:
        inputs["profile_version"] = profile_version
    return loaded, inputs


def inputs_unchanged(profiles: Sequence[str], expected_inputs: Mapping[str, Any], *, root: Path,
                     exe: Path, traj_exe: Path, jar: Path | None, java: Path | None,
                     catalog: Any = v1_check, profile_version: str | None = None) -> tuple[bool, list[str]]:
    try:
        _, current = collect_inputs(profiles, mode=str(expected_inputs["mode"]), root=root,
                                    exe=exe, traj_exe=traj_exe, jar=jar, java=java,
                                    catalog=catalog, profile_version=profile_version)
    except (MatrixError, ValueError, OSError) as exc:
        return False, [str(exc)]
    reasons = [f"{k} 漂移" for k in ("profiles", "binaries") if current[k] != expected_inputs.get(k)]
    return not reasons, reasons


def build_session_plan(profile: Mapping[str, Any], mode: str) -> list[dict[str, Any]]:
    """按 profile 与运行模式生成有序会话矩阵（不启动仿真）。"""
    if mode not in MODES:
        raise MatrixError(f"未知模式 {mode!r}")
    arms = list(profile["arms"])
    plan = [
        {"key": f"rust__{arm}__{seed}", "engine": "rust", "arm": arm, "seed": str(seed), "repeat": None}
        for seed in profile["runs"]["rust_seeds"] for arm in arms
    ]
    if mode == "formal":
        plan.extend(
            {"key": f"java__{arm}__{rep}", "engine": "java", "arm": arm, "seed": None, "repeat": str(rep)}
            for rep in profile["runs"]["java_repeats"] for arm in arms
        )
        expected = int(profile["runs"]["protocol_sessions"])
        if len(plan) != expected:
            raise MatrixError(f"{profile['id']} 会话数 {len(plan)} != profile.runs.protocol_sessions {expected}")
    return plan


def session_identity(profile_snap: Mapping[str, Any], spec: Mapping[str, Any],
                     binaries: Mapping[str, Any], profile: Mapping[str, Any]) -> dict[str, Any]:
    eng_key = "exe" if spec["engine"] == "rust" else "jar"
    return {
        "profile_id": profile["id"], "profile_canonical_sha256": profile_snap["canonical_sha256"],
        "session_key": spec["key"], "engine": spec["engine"], "arm": spec["arm"],
        "seed": spec["seed"], "repeat": spec["repeat"],
        "engine_sha256": binaries[eng_key]["sha256"],
        "network": arm_network_spec(profile, spec["arm"]),
        "demand_seed": "default", "rerun": False,
    }


def load_or_run_sealed(cell_dir: Path, identity: Mapping[str, Any], runner: Callable[[Path], Mapping[str, Any]],
                       *, resume: bool, verify_only: bool) -> tuple[dict[str, Any] | None, str]:
    """密封执行或复用单个单元；``reruns=0``，已落盘的 ``failure.json`` 永不静默重跑。"""
    data_path, seal_path, fail_path = cell_dir / "data.json", cell_dir / "sha256.txt", cell_dir / "failure.json"
    if cell_dir.exists():
        if not verify_only and not resume:
            raise MatrixError(f"单元目录已存在，拒绝覆盖: {cell_dir}")
        if fail_path.is_file():
            return None, "damaged" if seal_path.exists() else "failed"
        # 写封签是最后一步。已有封签却丢失数据属于损坏，不能当作中断重跑。
        if seal_path.exists():
            actual_sha = file_sha256(data_path)
            if not actual_sha or not seal_path.is_file() or actual_sha.encode("ascii") != seal_path.read_bytes().strip():
                return None, "damaged"
            record = read_json(data_path)
            return (record, "ok") if record.get("identity") == dict(identity) else (None, "identity_mismatch")
        if verify_only:
            return None, "damaged"
        # sessions/ 必须与计划精确匹配。会话和 traj_repro 的中断现场都放在 profile 根目录。
        parent = cell_dir.parent
        backup_root = parent.parent if parent.name == "sessions" else parent
        backup = backup_root / f"{cell_dir.name}.interrupted"
        suffix = 2
        while backup.exists():
            backup = backup_root / f"{cell_dir.name}.interrupted-{suffix}"
            suffix += 1
        cell_dir.rename(backup)
    if verify_only:
        return None, "missing"
    cell_dir.mkdir(parents=True, exist_ok=False)
    try:
        payload = dict(runner(cell_dir))
        if "identity" in payload:
            raise MatrixError("runner payload 不得覆盖 identity")
        record = {"identity": dict(identity), **payload}
        write_new_json(data_path, record)
        seal_path.write_text((file_sha256(data_path) or "") + "\n", encoding="ascii")
        return record, "ok"
    except Exception as exc:  # noqa: BLE001 - 保留失败现场，遵守 reruns=0
        write_new_json(fail_path, {"identity": dict(identity), "error": f"{type(exc).__name__}: {exc}",
                                   "at": now_utc()})
        return None, "failed"


def reply_ok(command: str, reply: str | None) -> bool:
    spec = EVENT_OK_REPLIES.get(command)
    if spec is None:
        return False
    expected, exact = spec
    text = reply or ""
    return text == expected if exact else expected in text


def check_vehicle_ledger(profile: Mapping[str, Any], rec: Mapping[str, Any]) -> bool:
    """由逐车账本独立重算 entered/exited/present_end/origins/exits/od 与边际守恒。"""
    ledger, run = rec.get("vehicle_ledger"), rec.get("run") or {}
    if not isinstance(ledger, Mapping) or not ledger:
        return False
    total_ticks = int(profile["timing"]["total_ticks"])
    reg_origins = {int(x) for x in profile["network"]["origins"]}
    reg_exits = {int(x) for x in profile["network"]["exits"]}
    reg_od = set(profile["network"]["od_pairs"])
    origins: Counter[int] = Counter()
    exits: Counter[int] = Counter()
    od: Counter[str] = Counter()
    exited_n = present_n = 0
    for row in ledger.values():
        if not isinstance(row, Mapping):
            return False
        fe, le = row.get("first_edge"), row.get("last_edge")
        ft, lt, samples = row.get("first_tick"), row.get("last_tick"), row.get("samples")
        exited, et = row.get("exited"), row.get("exit_tick")
        if (any(type(v) is not int for v in (fe, le, ft, lt, samples))
                or type(exited) is not bool or not (1 <= ft <= lt <= total_ticks) or samples < 1):
            return False
        origins[fe] += 1
        if exited:
            if type(et) is not int or not (lt < et <= total_ticks) or le not in reg_exits:
                return False
            exited_n += 1
            exits[le] += 1
            od[f"{fe}->{le}"] += 1
        elif et is not None:
            return False
        else:
            present_n += 1
    entered = len(ledger)
    if (entered != run.get("entered") or exited_n != run.get("exited")
            or present_n != run.get("present_end") or present_n != 0 or entered != exited_n):
        return False
    if (run.get("origins") != {str(k): v for k, v in sorted(origins.items())}
            or run.get("exits") != {str(k): v for k, v in sorted(exits.items())}
            or run.get("od") != {k: v for k, v in sorted(od.items())}
            or run.get("invalid_last_edges") != {}):
        return False
    if set(origins) != reg_origins or set(exits) != reg_exits or set(od) != reg_od:
        return False
    return (all(sum(od.get(f"{o}->{e}", 0) for e in reg_exits) == origins[o] for o in reg_origins)
            and all(sum(od.get(f"{o}->{e}", 0) for o in reg_origins) == exits[e] for e in reg_exits)
            and sum(od.values()) == entered)


def check_event_receipts(profile: Mapping[str, Any], arm: str, rec: Mapping[str, Any]) -> bool:
    """核对命令回执与 profile ``arms.<arm>.events`` 逐项一致且回复成功。"""
    expected = list(profile["arms"][arm].get("events") or ())
    receipts, run = rec.get("event_receipts"), rec.get("run") or {}
    if not isinstance(receipts, list) or len(receipts) != len(expected):
        return False
    tick_s = float(profile["timing"]["tick_s"])
    for want, got in zip(expected, receipts):
        if (not isinstance(got, Mapping) or got.get("tick") != want["tick"]
                or got.get("command") != want["command"] or got.get("params") != want["params"]
                or got.get("ok") is not True or not reply_ok(str(want["command"]), got.get("reply"))
                or abs(float(got.get("t", -1)) - int(want["tick"]) * tick_s) > 1e-6):
            return False
    cmds = {ev.get("command") for ev in expected}
    if ("setRsuSpeedLimit" not in cmds and run.get("set_limit_reply") != "") or (
        "setRsuSpeedLimit" in cmds and not reply_ok("setRsuSpeedLimit", run.get("set_limit_reply"))
    ):
        return False
    if "setLaneOpen" not in cmds and run.get("lane_events") != []:
        return False
    if "setLaneOpen" in cmds:
        want_lane = [
            {"t": g["t"], "tick": g["tick"], "edge": int(g["params"]["edgeId"]),
             "lane": int(g["params"]["laneId"]), "is_open": int(g["params"]["isOpen"]),
             "reply": g["reply"], "ok": True}
            for g in receipts if g["command"] == "setLaneOpen"
        ]
        if run.get("lane_events") != want_lane:
            return False
    sig_cmds = {"setPhaseState", "setCurrentPhaseId"}
    if not (sig_cmds & cmds) and run.get("signal_events") != []:
        return False
    if sig_cmds & cmds:
        want_sig = [
            {"t": g["t"], "tick": g["tick"], "command": g["command"], "params": g["params"], "reply": g["reply"]}
            for g in receipts if g["command"] in sig_cmds
        ]
        if run.get("signal_events") != want_sig:
            return False
    return True


def check_observation_coverage(profile: Mapping[str, Any], rec: Mapping[str, Any]) -> bool:
    """核对非空、哨兵、时间单调与误差、期末清空、VSL 覆盖、分窗完整及相位网格。"""
    run, ticks = rec.get("run") or {}, rec.get("tick_stats") or {}
    timing, tol = profile["timing"], float(profile["sampling"]["time_tolerance_s"])
    tick_s, total_ticks = float(timing["tick_s"]), int(timing["total_ticks"])
    if not (run.get("valid") is True and run.get("sentinel_ok") is True and run.get("time_checks_ok") is True
            and run.get("errors") == [] and run.get("entered", 0) > 0 and run.get("present_end") == 0):
        return False
    max_err = ticks.get("max_time_error_s")
    if (ticks.get("total_ticks") != total_ticks or ticks.get("ticks_completed") != total_ticks
            or ticks.get("time_monotonic") is not True
            or ticks.get("first_time_s") is None or abs(float(ticks["first_time_s"]) - tick_s) > tol
            or ticks.get("last_time_s") is None or abs(float(ticks["last_time_s"]) - float(timing["duration_s"])) > tol
            or type(max_err) not in (int, float) or not (0.0 <= float(max_err) <= tol)):
        return False
    zone = profile.get("vsl_zone")
    if zone:
        min_n = int(profile["acceptance"]["behavior"]["required_zone_samples_per_whole_road_per_arm"])
        edge_n = run.get("zone_edge_samples") or {}
        if int(run.get("zone_window_samples") or 0) <= 0 or any(
            int(edge_n.get(str(r), 0)) < min_n for r in zone["whole_roads"]
        ):
            return False
    ws = run.get("window_stats")
    if not isinstance(ws, Mapping) or any(not isinstance(ws.get(name), Mapping) for name, _, _ in single_window_defs(profile)):
        return False
    expected_obs = expected_phase_obs(profile)
    if expected_obs:
        got_obs = run.get("signal_observations")
        if not isinstance(got_obs, list) or len(got_obs) != len(expected_obs):
            return False
        seen: dict[tuple[int, int], Any] = {}
        for item in got_obs:
            if (not isinstance(item, Mapping) or type(item.get("tick")) is not int
                    or type(item.get("traffic_light_id")) is not int):
                return False
            seen[(item["tick"], item["traffic_light_id"])] = item.get("current_phase_id")
        if set(seen) != set(expected_obs) or any(type(v) is not int for v in seen.values()):
            return False
    if "ordered_paths" in profile["acceptance"]["behavior"]:
        if not isinstance(run.get("crossings"), Mapping) or not run["crossings"]:
            return False
    requirements = profile.get("observation_requirements")
    if isinstance(requirements, Mapping):
        wgs_names = requirements.get("window_group_stats")
        if wgs_names:
            wgs = run.get("window_group_stats")
            if not isinstance(wgs, Mapping):
                return False
            for name in wgs_names:
                group = wgs.get(str(name))
                if not isinstance(group, Mapping):
                    return False
                total = group.get("total_samples")
                if type(total) is not int or total <= 0:
                    return False
                for key in ("by_edge", "by_lane", "by_origin", "by_od"):
                    if not isinstance(group.get(key), Mapping) or not group[key]:
                        return False
                if group.get("mean_speed") is None or group.get("over_limit_ratio") is None:
                    return False
            ledger_extra = rec.get("vehicle_ledger") or {}
            for row in ledger_extra.values():
                if not isinstance(row, Mapping) or any(
                    key not in row for key in ("zone_first_tick", "zone_first_edge", "zone_samples", "stop_samples")
                ):
                    return False
        if requirements.get("corridor_cycles"):
            cycles = run.get("corridor_cycles")
            if not isinstance(cycles, Mapping):
                return False
            rows = cycles.get("cycles")
            expected = int(requirements.get("cycle_count", 9))
            if not isinstance(rows, list) or len(rows) != expected:
                return False
            links = requirements.get("links") or []
            for idx, cycle in enumerate(rows):
                if (not isinstance(cycle, Mapping) or cycle.get("cycle_index") != idx
                        or not isinstance(cycle.get("links"), Mapping)):
                    return False
                if links and any(not isinstance(cycle["links"].get(str(link)), Mapping) for link in links):
                    return False
            ledger_extra = rec.get("vehicle_ledger") or {}
            for row in ledger_extra.values():
                if not isinstance(row, Mapping) or not isinstance(row.get("edge_visits"), Mapping):
                    return False
    return True


def _is_hex64(value: Any) -> bool:
    return isinstance(value, str) and len(value) == 64 and all(c in "0123456789abcdef" for c in value)


def _traj_repro_ok(traj_record: Mapping[str, Any] | None, expected_n: int) -> bool:
    if not isinstance(traj_record, Mapping) or traj_record.get("ok") is not True:
        return False
    hashes, sizes = traj_record.get("hashes"), traj_record.get("bytes")
    if (not isinstance(hashes, list) or not isinstance(sizes, list)
            or len(hashes) != expected_n or len(sizes) != expected_n):
        return False
    return (all(_is_hex64(h.lower() if isinstance(h, str) else None) for h in hashes)
            and len({str(h).lower() for h in hashes}) == 1
            and all(type(s) is int and s > 0 for s in sizes) and len(set(sizes)) == 1)


def evaluate_integrity(
    profile: Mapping[str, Any], *, plan: Sequence[Mapping[str, Any]], session_states: Mapping[str, str],
    session_records: Mapping[str, Mapping[str, Any]], extra_sessions: Sequence[str],
    traj_state: str, traj_record: Mapping[str, Any] | None, inputs_ok: bool,
    repeat_filter: str | None = None,
) -> dict[str, bool]:
    """按五项 ``integrity_checks`` 从原始密封记录计算布尔门禁。"""
    scoped = [s for s in plan if repeat_filter is None or s["engine"] == "rust" or s["repeat"] == repeat_filter]
    max_java = int(profile["runs"]["java_start_attempts"])
    matrix_ok = (not extra_sessions and traj_state == "ok"
                 and _traj_repro_ok(traj_record, int(profile["runs"]["baseline_traj_repeats"])))
    if matrix_ok:
        for spec in scoped:
            rec = session_records.get(spec["key"])
            if session_states.get(spec["key"]) != "ok" or rec is None:
                matrix_ok = False
                break
            att, reps = rec.get("start_attempts"), rec.get("start_replies")
            cap = 1 if spec["engine"] == "rust" else max_java
            if (type(att) is not int or not (1 <= att <= cap) or not isinstance(reps, list)
                    or len(reps) != att or "开启仿真成功" not in str(reps[-1])
                    or (att == 2 and "开启仿真成功" in str(reps[0]))):
                matrix_ok = False
                break
    complete = len([s for s in scoped if s["key"] in session_records]) == len(scoped)
    return {
        "input_fingerprints": bool(inputs_ok),
        "session_matrix": bool(matrix_ok),
        "observation_coverage": complete and all(check_observation_coverage(profile, session_records[s["key"]]) for s in scoped),
        "event_receipts": complete and all(check_event_receipts(profile, s["arm"], session_records[s["key"]]) for s in scoped),
        "vehicle_ledger": complete and all(check_vehicle_ledger(profile, session_records[s["key"]]) for s in scoped),
    }


def overall_verdict(mode: str, results: Mapping[str, Mapping[str, Any]]) -> str:
    if mode == "smoke":
        return SMOKE_VERDICT
    verdicts = {str(r["formal_verdict"]) for r in results.values()}
    for priority in ("invalid", "not_supported", "inconclusive"):
        if priority in verdicts:
            return priority
    return "supported" if verdicts == {"supported"} else "invalid"


def summarize_profile_inventory(
    name: str, profile: Mapping[str, Any], plan: Sequence[Mapping[str, Any]],
    session_states: Mapping[str, str], session_records: Mapping[str, Mapping[str, Any]],
    traj_record: Mapping[str, Any] | None, integrity: Mapping[str, bool], checks: Mapping[str, bool],
    *, mode: str, verdict: str, repeat_verdict_inputs: Mapping[str, dict[str, bool]] | None = None,
    catalog: Any = v1_check,
) -> dict[str, Any]:
    required = list(profile["acceptance"]["required_checks"])
    sessions_out = []
    for spec in plan:
        rec = session_records.get(spec["key"])
        run = (rec or {}).get("run") or {}
        receipts = (rec or {}).get("event_receipts") or ()
        sessions_out.append({
            "key": spec["key"], "engine": spec["engine"], "arm": spec["arm"], "repeat": spec["repeat"],
            "state": session_states.get(spec["key"], "missing"), "start_attempts": (rec or {}).get("start_attempts"),
            "entered": run.get("entered"), "exited": run.get("exited"), "present_end": run.get("present_end"),
            "origins": run.get("origins"), "exits": run.get("exits"), "od": run.get("od"),
            "event_count": len(receipts), "events_ok": all(e.get("ok") is True for e in receipts),
            "signal_obs_count": len(run.get("signal_observations") or ()),
            "zone_window_samples": run.get("zone_window_samples"),
            "zone_window_mean_speed": run.get("zone_window_mean_speed"),
            "wall_seconds": run.get("wall_seconds"), "errors": run.get("errors"),
        })
    return {
        "id": name, "external_anchor": catalog.PROFILES[name],
        "network_sha256_wrapper": profile["network"]["sha256_wrapper"],
        "network_sha256_decoded": profile["network"]["sha256_decoded"],
        "traj_repro": {"ok": bool((traj_record or {}).get("ok")),
                       "hashes": (traj_record or {}).get("hashes", []),
                       "bytes": (traj_record or {}).get("bytes", [])},
        "sessions": sessions_out, "integrity_checks": dict(integrity), "checks": dict(checks),
        "java_checks_not_run": [k for k in required if k not in checks] if mode == "smoke" else [],
        "formal_verdict": verdict,
        "ok": (all(checks.values()) and all(integrity.values())) if mode == "smoke" else (verdict != "invalid"),
        **({"repeat_checks": dict(repeat_verdict_inputs)} if repeat_verdict_inputs is not None else {}),
    }


def render_markdown(manifest: Mapping[str, Any], inventory: Mapping[str, Any]) -> str:
    """生成紧凑 Markdown 结果清单（smoke 显式声明未启动 Java）。"""
    mode = str(manifest["mode"])
    profile_version = str(manifest.get("profile_version") or "v1")
    title = "0.7.0 五类合成路网 Rust-only smoke 结果清单" if mode == "smoke" else "0.7.0 五类合成路网正式矩阵结果"
    lines = [
        f"# {title}", "",
        f"- 模式：`{mode}`（`formal_matrix: {str(manifest['formal_matrix']).lower()}`）",
        f"- 基线 HEAD：`{manifest.get('git_head') or 'unknown'}`",
        f"- 预注册版本：`benchmarks/model_validation/synthetic/{profile_version}/`（v1 保持只读）",
        f"- 运行时间：{manifest['created_at']} → {manifest['updated_at']}",
        f"- 总结：{'PASS' if inventory['all_ok'] else 'FAIL'}；输入前后一致：`{manifest.get('inputs_unchanged')}`；"
        f"总体判定：`{manifest['overall_verdict']}`", "",
    ]
    if mode == "smoke":
        lines += [
            "> [!NOTE]",
            "> 本清单仅覆盖 **Rust-only smoke**（静态校验 + `traj_diag` 2× 复现 + 全部 Rust 臂协议会话）。",
            "> **未启动原版 Java**，未运行 `r1..r3` 重复，不签发 `supported`；正式矩阵须用户明确授权并传 `--mode formal --confirm-formal`。", "",
        ]
    lines += ["## 汇总", "", "| Profile | Anchor（前 12） | 会话 | 完整性 | 行为/静态 | 判定 |", "|---|---|---:|---|---|---|"]
    for name, item in inventory["profiles"].items():
        ic, ch = item["integrity_checks"], item["checks"]
        lines.append(f"| `{name}` | `{item['external_anchor'][:12]}` | {len(item['sessions'])} | "
                     f"{sum(ic.values())}/{len(ic)} | {sum(ch.values())}/{len(ch)} | `{item['formal_verdict']}` |")
    lines += ["", "## 会话矩阵与逐车账本摘要", "",
              "| Profile | 会话 | 状态 | start | 进入/驶出/期末 | OD | 事件 | 相位观察 | 墙钟 s |",
              "|---|---|---|---:|---:|---|---:|---:|---:|"]
    for name, item in inventory["profiles"].items():
        for s in item["sessions"]:
            od_str = ", ".join(f"{k}={v}" for k, v in (s.get("od") or {}).items()) or "—"
            lines.append(f"| `{name}` | `{s['key']}` | {s['state']} | {s.get('start_attempts') or '—'} | "
                         f"{s.get('entered')}/{s.get('exited')}/{s.get('present_end')} | {od_str} | "
                         f"{s['event_count']} ({'ok' if s['events_ok'] else 'fail'}) | "
                         f"{s['signal_obs_count']} | {s.get('wall_seconds') if s.get('wall_seconds') is not None else '—'} |")
    lines += ["", "## `traj_diag` 复现与二进制指纹", ""]
    lines.extend(f"- `{k}`：`{v['sha256']}` / {v['bytes']} B" for k, v in manifest["binaries"].items())
    for name, item in inventory["profiles"].items():
        tr = item["traj_repro"]
        h = tr["hashes"][0][:16] if tr["hashes"] else "missing"
        b = tr["bytes"][0] if tr["bytes"] else "—"
        lines.append(f"- `{name}` traj_diag：{'一致' if tr['ok'] else '不一致'}（`{h}…` / {b} B）")
    lines += ["", "## 失败或未运行项", ""]
    for name, item in inventory["profiles"].items():
        bad_ic = [k for k, v in item["integrity_checks"].items() if not v]
        bad_ch = [k for k, v in item["checks"].items() if not v]
        lines.append(f"- `{name}`：失败完整性={bad_ic or '无'}；失败检查={bad_ch or '无'}；"
                     f"未运行 Java/跨引擎检查={len(item.get('java_checks_not_run') or ())} 项")
    lines += ["", "## 范围与边界", "",
              "- 跨引擎判定只检查结构与控制响应方向，不声称数值等价或 highM 七项验收带。",
              "- highM G1 不在本矩阵运行范围；v1 profile 与采样/验收脚本保持只读未改。", ""]
    return "\n".join(lines)
