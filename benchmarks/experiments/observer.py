"""直连协议观察器：start → 激活 → setRsuSpeedLimit → 0.1 s 采样 → 落盘；Rust/Java 共用。"""
from __future__ import annotations
import hashlib, json, math, time
from dataclasses import asdict, dataclass, field, fields
from pathlib import Path
from typing import Any, TYPE_CHECKING
from .protocol import (
    ProtocolError, connect, get_all_vehicles, get_edge_exit_lists, get_edge_ids,
    get_simulation_time, set_rsu_speed_limit, step,
)
from .server import ServerError, ensure_port_variant, start_server, start_with_retry
if TYPE_CHECKING:
    from .demand import DemandVariant
    from .profile import Arm, ExperimentProfile, TimingProfile
__all__ = ["RunRecord", "VEHICLE_ATTRIBUTES", "load_run_record", "observe_session",
           "run_observation", "write_run_record"]
VEHICLE_ATTRIBUTES = ("edgeId", "laneId", "speed", "position", "isTransfer")
TIME_TOLERANCE_S = 1e-5
@dataclass
class RunRecord:
    """单次运行记录（record.json + samples.jsonl 的等价内存形态）。"""
    run_id: str; engine: str; network_id: str = ""; demand_id: str = ""; arm_id: str = ""
    limit_kmh: float = 0.0; seed: str | None = None; repeat: str | None = None
    port: int = 0; status: str = "failed"; errors: list[str] = field(default_factory=list)
    start_retry: dict[str, Any] = field(default_factory=dict); set_limit_reply: str = ""
    limit_set_ok: bool = False; time_checks_ok: bool = False; sentinel_ok: bool = False
    reset_ticks: list[int] = field(default_factory=list)
    timing: dict[str, Any] = field(default_factory=dict)
    net_wrapper_sha256: str = ""; net_decoded_sha256: str = ""; engine_sha256: str = ""
    edge_exit_lists: dict[str, dict[str, list[float]]] = field(default_factory=dict)
    samples: list[dict[str, Any]] = field(default_factory=list); wall_seconds: float = 0.0
def _timing_dict(timing: "TimingProfile") -> dict[str, Any]:
    """把 TimingProfile 转成 timing 记录结构（windows_ticks 序列化为列表）。"""
    return {"tick_s": timing.tick_s, "activation_tick": timing.activation_tick,
            "control_start_s": timing.control_start_s, "total_ticks": timing.total_ticks,
            "observation_start_tick": timing.observation_start_tick,
            "observation_end_tick": timing.observation_end_tick,
            "windows_ticks": [[int(a), int(b)] for a, b in timing.windows_ticks]}
def _vehicle(attrs: dict[str, Any]) -> dict[str, Any]:
    """把协议车辆属性转成规范样本结构；缺字段/类型非法抛 ProtocolError。"""
    try:
        edge, lane = int(attrs["edgeId"]), int(attrs["laneId"])
        speed, position = float(attrs["speed"]), float(attrs["position"])
        raw_transfer = attrs["isTransfer"]
    except (KeyError, TypeError, ValueError) as exc:
        raise ProtocolError(f"车辆属性缺失或类型非法: {attrs!r}") from exc
    transfer = (raw_transfer.strip().lower() in ("1", "true", "yes")
                if isinstance(raw_transfer, str) else bool(raw_transfer))
    if not (math.isfinite(speed) and math.isfinite(position)):
        raise ProtocolError(f"车辆速度/位置非有限值: {attrs!r}")
    return {"edge": edge, "lane": lane, "speed": speed, "position": position, "is_transfer": transfer}
def _validate_time(tick: int, actual: float, prev: float | None, tick_s: float,
                   errors: list[str]) -> bool:
    """校验时间容差 1e-5 与严格单调递增；失败写入 errors 并返回 False。"""
    ok, expected = True, tick * tick_s
    if abs(actual - expected) > TIME_TOLERANCE_S:
        errors.append(f"tick {tick}: 时间偏差超 1e-5（实际 {actual} 期望 {expected}）"); ok = False
    if prev is not None and actual <= prev:
        errors.append(f"tick {tick}: 时间未严格递增（{actual} <= {prev}）"); ok = False
    return ok
def _file_sha256(path: Path) -> str:
    """读取完整文件并返回 SHA-256 十六进制摘要。"""
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()
def observe_session(sim: Any, profile: "ExperimentProfile", *, arm: "Arm", engine: str,
                    net_path: Path, demand_id: str, seed: str | None = None,
                    repeat: str | None = None, port: int, run_id: str,
                    engine_sha256: str = "", net_wrapper_sha256: str = "",
                    net_decoded_sha256: str = "") -> RunRecord:
    """在已连接的服务上执行完整观察并返回 RunRecord。

    流程：start（Java 首败重试一次）→ 激活 tick → setRsuSpeedLimit → 采样 tick 2..total_ticks
    → 查出口列表。任何协议异常/时间不匹配/哨兵重置记入 errors 并置 failed，尽力保留已采样本。
    """
    timing, t0 = profile.timing, time.perf_counter()
    record = RunRecord(run_id=run_id, engine=engine, network_id=profile.network.network_id,
                       demand_id=demand_id, arm_id=arm.id, limit_kmh=float(arm.limit_kmh),
                       seed=seed, repeat=repeat, port=int(port), timing=_timing_dict(timing),
                       engine_sha256=engine_sha256, net_wrapper_sha256=net_wrapper_sha256,
                       net_decoded_sha256=net_decoded_sha256,
                       start_retry={"attempts": 0, "first_failure": None, "replies": []})
    errors, tick_s = record.errors, timing.tick_s
    time_checks_ok = sentinel_ok = True
    prev: float | None = None
    def _tick(tick: int) -> float:
        """推进 1 步并做时间校验与哨兵检查；返回当前仿真时间。"""
        nonlocal time_checks_ok, sentinel_ok, prev
        step(sim)
        current = get_simulation_time(sim)
        if not _validate_time(tick, current, prev, tick_s, errors): time_checks_ok = False
        prev = current
        if not get_edge_ids(sim):
            sentinel_ok = False; record.reset_ticks.append(tick)
            errors.append(f"tick {tick}: 哨兵 getEdgeIdList 为空（整场景重置）")
        return current
    try:
        record.start_retry = start_with_retry(sim, net_path, tick_s, retry=(engine == "java"))
        for tick in range(1, timing.activation_tick + 1): _tick(tick)
        record.set_limit_reply = set_rsu_speed_limit(sim, profile.network.rsu_id, arm.limit_kmh)
        record.limit_set_ok = True
        for tick in range(timing.activation_tick + 1, timing.total_ticks + 1):
            current = _tick(tick)
            raw = get_all_vehicles(sim, VEHICLE_ATTRIBUTES)
            record.samples.append({"tick": tick, "t": current,
                                   "vehicles": {vid: _vehicle(a) for vid, a in raw.items()}})
        exits = get_edge_exit_lists(sim, profile.network.observe_edges)
        record.edge_exit_lists = {str(edge): buckets for edge, buckets in exits.items()}
        record.status = ("valid" if not errors and record.limit_set_ok
                         and time_checks_ok and sentinel_ok else "failed")
    except ProtocolError as exc:
        errors.append(f"{type(exc).__name__}: {exc}")
        details = getattr(exc, "details", None) or {}
        if details.get("reply") and not record.set_limit_reply:
            record.set_limit_reply = str(details["reply"])
        if details.get("attempts"):
            record.start_retry = {"attempts": details["attempts"],
                                  "first_failure": details.get("first_failure"),
                                  "replies": details.get("replies", [])}
        record.status = "failed"
    finally:
        record.time_checks_ok, record.sentinel_ok = time_checks_ok, sentinel_ok
        record.wall_seconds = time.perf_counter() - t0
    return record
def _check_out_dir(out_dir: Path, repo_root: Path | None) -> tuple[Path, Path]:
    """解析 out_dir/repo_root（缺省=包父级 parents[2]）并拒绝仓库根及其祖先目录。

    返回 `(out resolved, root resolved)`；out 等于仓库根或是其祖先（父目录及以上）时抛 ValueError。
    """
    out = Path(out_dir).resolve()
    root = (Path(repo_root) if repo_root is not None else Path(__file__).resolve().parents[2]).resolve()
    if out == root or out in root.parents:
        raise ValueError(f"out_dir 不得为仓库根或其祖先目录: {out}（repo_root={root}）")
    return out, root
def _run_id(engine: str, profile: "ExperimentProfile", variant: "DemandVariant",
            arm: "Arm", seed: str | None, repeat: str | None) -> str:
    """构造确定性 run_id：engine-network-demand-arm-seed[-repeat]。"""
    parts = [engine, profile.network.network_id, variant.demand_id, arm.id,
             f"seed-{seed if seed not in (None, '') else 'default'}"]
    if repeat is not None: parts.append(str(repeat))
    return "-".join(parts)
def run_observation(profile: "ExperimentProfile", *, engine: str, arm: "Arm",
                    demand_variant: "DemandVariant", out_dir: Path, seed: str | None = None,
                    repeat: str | None = None, port: int, exe: Path | None = None,
                    jar: Path | None = None, java: Path | None = None,
                    repo_root: Path | None = None,
                    variant_dir: Path | None = None) -> RunRecord:
    """在 out_dir 内完成一次真实运行并落盘记录；拒绝覆盖已有 record.json。

    写入 net.xml（两引擎相同输入字节）、server_cwd/、server.log；Java 经端口变体 jar。
    ``variant_dir`` 缺省为 ``out_dir/jars``（每 attempt 一份）；formal 传入共享目录时按端口复用同一变体。
    拒绝 out_dir 为仓库根或其祖先目录（抛 ValueError，且不创建任何文件/目录）；仓库内子目录允许。
    无论成功失败都写 record.json + samples.jsonl，服务进程由上下文管理器停净。
    """
    out, root = _check_out_dir(out_dir, repo_root)
    if (out / "record.json").exists():
        raise FileExistsError(f"record.json 已存在，拒绝覆盖: {out / 'record.json'}")
    if engine not in ("rust", "java"): raise ValueError(f"未知引擎 {engine!r}（仅支持 rust / java）")
    out.mkdir(parents=True, exist_ok=True)
    net_path = out / "net.xml"; net_path.write_bytes(demand_variant.wrapper_bytes)
    server_cwd = out / "server_cwd"; server_cwd.mkdir(exist_ok=True)
    log_path = out / "server.log"
    run_id = _run_id(engine, profile, demand_variant, arm, seed, repeat)
    engine_sha256, errors, record = "", [], None
    try:
        exe_p: Path | None = None; jar_p: Path | None = None; java_p: Path | None = None
        if engine == "rust":
            exe_p = Path(exe) if exe is not None else root / "target" / "release" / "liikesim-rs.exe"
            engine_sha256 = _file_sha256(exe_p)
        else:
            if jar is None or java is None: raise ServerError("Java 运行需要 jar 与 java")
            variant = ensure_port_variant(Path(jar), Path(variant_dir) if variant_dir is not None else out / "jars", int(port))
            jar_p, java_p = Path(variant["path"]), Path(java)
            engine_sha256 = str(variant["sha256"])
        with start_server(engine, port=int(port), cwd=server_cwd, log_path=log_path,
                          net_path=net_path, time_step=profile.timing.tick_s,
                          exe=exe_p, jar=jar_p, java=java_p, seed=seed):
            sim = connect(int(port))
            try:
                record = observe_session(
                    sim, profile, arm=arm, engine=engine, net_path=net_path,
                    demand_id=demand_variant.demand_id, seed=seed, repeat=repeat,
                    port=int(port), run_id=run_id, engine_sha256=engine_sha256,
                    net_wrapper_sha256=demand_variant.sha256_wrapper,
                    net_decoded_sha256=demand_variant.sha256_decoded)
            finally: sim.close()
    except Exception as exc:
        errors.append(f"{type(exc).__name__}: {exc}")
    if record is None:
        record = RunRecord(
            run_id=run_id, engine=engine, network_id=profile.network.network_id,
            demand_id=demand_variant.demand_id, arm_id=arm.id, limit_kmh=float(arm.limit_kmh),
            seed=seed, repeat=repeat, port=int(port), status="failed", errors=errors,
            timing=_timing_dict(profile.timing), engine_sha256=engine_sha256,
            net_wrapper_sha256=demand_variant.sha256_wrapper,
            net_decoded_sha256=demand_variant.sha256_decoded)
    elif errors:
        record.errors.extend(errors); record.status = "failed"
    write_run_record(record, out)
    return record
def write_run_record(record: RunRecord, out_dir: Path) -> None:
    """写入 record.json（除 samples，另含 sample_ticks）与 samples.jsonl（每题一行）。"""
    out = Path(out_dir); out.mkdir(parents=True, exist_ok=True)
    data = asdict(record); samples = data.pop("samples"); data["sample_ticks"] = len(samples)
    (out / "record.json").write_text(json.dumps(data, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    (out / "samples.jsonl").write_text(
        "".join(json.dumps(s, ensure_ascii=False, sort_keys=True) + "\n" for s in samples), encoding="utf-8")
def load_run_record(out_dir: Path) -> RunRecord:
    """读取 out_dir/record.json 与 samples.jsonl，返回往返等价的 RunRecord。"""
    out = Path(out_dir)
    data = json.loads((out / "record.json").read_text(encoding="utf-8")); data.pop("sample_ticks", None)
    unknown = set(data) - {item.name for item in fields(RunRecord)}
    if unknown: raise ValueError(f"record.json 含未知字段: {sorted(unknown)}")
    samples: list[dict[str, Any]] = []
    samples_path = out / "samples.jsonl"
    if samples_path.is_file():
        samples = [json.loads(line) for line in samples_path.read_text(encoding="utf-8").splitlines() if line.strip()]
    return RunRecord(**{**data, "samples": samples})
