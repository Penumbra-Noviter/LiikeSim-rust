"""ramp_merging 预注册 v3（观测窗延长至 240.1 s）、可行性预研与通用化校验测试（T-1146）。"""
from __future__ import annotations
import copy, hashlib, json, math, re, sys, types
from pathlib import Path
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))
# 本机 site-packages 存在空的 benchmarks 常规包会遮蔽仓库命名空间包，显式挂接仓库路径。
_BENCH = str(ROOT / "benchmarks")
_pkg = sys.modules.get("benchmarks")
if _pkg is None:
    _pkg = types.ModuleType("benchmarks"); _pkg.__path__ = [_BENCH]
    sys.modules["benchmarks"] = _pkg
elif _BENCH not in list(getattr(_pkg, "__path__", [])):
    _pkg.__path__ = [_BENCH, *getattr(_pkg, "__path__", [])]
from benchmarks.experiments import analysis as an  # noqa: E402
from benchmarks.experiments import cli  # noqa: E402
from benchmarks.experiments import demand as dm  # noqa: E402
from benchmarks.experiments import metrics as mt  # noqa: E402
from benchmarks.experiments import profile as pf  # noqa: E402
from benchmarks.experiments import report as rp  # noqa: E402
__all__ = ["validate_v3"]
BASE = ROOT / "benchmarks/model_validation/ramp_cross_engine"
V1_PREREG = BASE / "preregistration.json"
V2_PREREG = BASE / "preregistration_v2.json"
V3_PREREG = BASE / "preregistration_v3.json"
PRE_V3 = BASE / "dev_prestudy_v3.json"
PLAN_V3 = BASE / "RAMP_CROSS_ENGINE_PLAN_V3.md"
CANONICAL = ROOT / "networks/ramp_merging_into_the_road_network.xml"
T = 240.1
TICKS = 2401
WINDOWS = [[2, 301], [302, 601], [602, 901], [902, 1201], [1202, 1501], [1502, 1801], [1802, 2101], [2102, 2401]]
ROLES = ("low", "critical", "high")
# 冻结文件内容哈希（规范化 LF 文本），防止后续误改已预注册内容
V2_NORM_SHA256 = "eab4031c2bff3d1824692e8c03885266095d1cf9414a7201c8f248be23477693"
V3_NORM_SHA256 = "0379e4bf40b669575e9c14ea3359ad3dd6fde514dce95874656731e11a5889b7"
V3_CANON_SHA256 = "7a7d564a25bf42fd645f6ff96b574fbe7693e89203f368fc3833af4cee2a77ba"
V3_REQUIRED = ("schema_version", "id", "version", "status", "supersedes", "v1_file", "v2_file",
               "plan_doc", "adr", "revision_log", "network", "timing", "timing_revision", "demands",
               "scenario_selection", "demand_scaling", "arms", "runs", "metrics", "validity_gates",
               "decision_rules", "known_cross_engine_differences")
REQUIRED_GATES = {f"G{i}_{s}" for i, s in (
    (1, "inputs"), (2, "completeness"), (3, "timing_reset"), (4, "conservation_clearance"),
    (5, "control_observable"), (6, "metrics_available"), (7, "rust_determinism"),
    (8, "preregistration_frozen"))}
VERDICTS = {"invalid", "conflict", "supported", "partial", "inconclusive"}
HEX64 = re.compile(r"^[0-9a-f]{64}$")


def _need(obj: object, key: str, label: str) -> object:
    """取对象字段；缺失或非映射抛 ValueError。"""
    if not isinstance(obj, dict):
        raise ValueError(f"{label} 必须为对象")
    if key not in obj:
        raise ValueError(f"{label} 缺少必需字段 {key}")
    return obj[key]


def _text(obj: dict, key: str, label: str) -> str:
    """取非空字符串字段。"""
    value = _need(obj, key, label)
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"{label}.{key} 必须为非空字符串")
    return value


def _is_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _is_num(value: object) -> bool:
    return (not isinstance(value, bool) and isinstance(value, (int, float))
            and math.isfinite(float(value)))


def _norm_sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes().replace(b"\r\n", b"\n")).hexdigest()


def _canon_sha(data: object) -> str:
    return hashlib.sha256(json.dumps(data, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")).hexdigest()


def validate_v3(data: dict) -> None:
    """校验预注册 v3 的版本、时序修订、冻结沿用项、门禁与判定必需字段。"""
    if not isinstance(data, dict):
        raise ValueError("预注册 v3 必须为对象")
    for key in V3_REQUIRED:
        if key not in data:
            raise ValueError(f"预注册 v3 缺少必需字段 {key}")
    if data["schema_version"] != 3 or not _is_int(data["schema_version"]):
        raise ValueError("schema_version 必须为 3")
    if data["version"] != 3 or not _is_int(data["version"]):
        raise ValueError("version 必须为 3")
    if _text(data, "id", "v3") != "ramp-merging-cross-engine-v3":
        raise ValueError("id 必须为 ramp-merging-cross-engine-v3")
    if _text(data, "status", "v3") != "preregistered-not-run":
        raise ValueError("status 必须为 preregistered-not-run")
    if _text(data, "supersedes", "v3") != "ramp-merging-cross-engine-v2":
        raise ValueError("supersedes 必须为 ramp-merging-cross-engine-v2")
    if (ROOT / _text(data, "v2_file", "v3")).resolve() != V2_PREREG.resolve():
        raise ValueError("v2_file 必须指向 preregistration_v2.json")
    if (ROOT / _text(data, "plan_doc", "v3")).resolve() != PLAN_V3.resolve():
        raise ValueError("plan_doc 必须指向 RAMP_CROSS_ENGINE_PLAN_V3.md")
    if _text(data, "adr", "v3") != "ADR-38":
        raise ValueError("adr 必须为 ADR-38")
    log = _need(data, "revision_log", "v3")
    if not isinstance(log, list) or not log:
        raise ValueError("revision_log 必须为非空列表")
    for idx, item in enumerate(log):
        for key in ("date", "source", "note"):
            _text(item, key, f"revision_log[{idx}]")
    if "ADR-38" not in log[-1]["source"]:
        raise ValueError("revision_log 最后一条必须记录 v3 / ADR-38 修订")
    timing = _need(data, "timing", "v3")
    if not isinstance(timing, dict):
        raise ValueError("timing 必须为对象")
    if not math.isclose(float(timing.get("max_sim_time_s", 0)), T, abs_tol=1e-9):
        raise ValueError("timing.max_sim_time_s 必须冻结为 240.1")
    if timing.get("total_ticks") != TICKS or timing.get("window_count") != len(WINDOWS) or timing.get("windows_ticks") != WINDOWS:
        raise ValueError("timing.total_ticks/window_count/windows_ticks 必须为 2401/8/8 窗")
    if timing.get("required_empty_at_end_tick") != TICKS:
        raise ValueError("timing.required_empty_at_end_tick 必须为 2401")
    obs = _need(timing, "observation_period", "timing")
    if not isinstance(obs, dict) or obs.get("end_tick") != TICKS or obs.get("start_tick") != 2:
        raise ValueError("timing.observation_period 必须为 tick 2..2401")
    ws = _need(timing, "windows_s", "timing")
    if not isinstance(ws, list) or len(ws) != len(WINDOWS) or not math.isclose(float(ws[-1][1]), T, abs_tol=1e-9):
        raise ValueError("timing.windows_s 必须为 8 个 30 s 窗并覆盖到 240.1 s")
    rev = _need(data, "timing_revision", "v3")
    if not isinstance(rev, dict):
        raise ValueError("timing_revision 必须为对象")
    if rev.get("from") != "ramp-merging-cross-engine-v2":
        raise ValueError("timing_revision.from 必须为 v2")
    if rev.get("demand_selection_reselected") is not False or rev.get("v2_formal_results_viewed") is not True:
        raise ValueError("timing_revision 必须声明不重选需求且已查看 v2 正式结果")
    for key in ("reason", "change_scope", "frozen_from_v2", "disclosure", "prestudy_summary", "window_rationale"):
        _text(rev, key, "timing_revision")
    if "240.1" not in rev["change_scope"]:
        raise ValueError("timing_revision.change_scope 必须说明 240.1 s 变更")
    if (ROOT / _text(rev, "prestudy_file", "timing_revision")).resolve() != PRE_V3.resolve():
        raise ValueError("timing_revision.prestudy_file 必须指向 dev_prestudy_v3.json")
    demands = _need(data, "demands", "v3")
    network = _need(data, "network", "v3")
    inputs = _need(network, "demand_inputs", "network")
    if not isinstance(inputs, list) or not inputs:
        raise ValueError("network.demand_inputs 必须为非空列表")
    canon = {str(item.get("road")): item.get("volume") for item in inputs if isinstance(item, dict)}
    if not canon or any(not _is_int(v) or v < 0 for v in canon.values()):
        raise ValueError("network.demand_inputs 卷值非法")
    if not isinstance(demands, list) or len(demands) != 3:
        raise ValueError("demands 必须为 3 个场景")
    seen_roles, primary_ids, aux_ids = set(), [], []
    for idx, d in enumerate(demands):
        label = f"demands[{idx}]"
        for key in ("id", "role", "pct", "volumes", "primary", "max_s", "max_ticks", "end_policy", "wrapper_sha256", "sha256_decoded"):
            if not isinstance(d, dict) or key not in d:
                raise ValueError(f"{label} 缺少必需字段 {key}")
        role = _text(d, "role", label)
        if role not in ROLES or role in seen_roles:
            raise ValueError(f"{label} role 非法或重复: {role!r}")
        seen_roles.add(role)
        if not _is_int(d["pct"]) or d["pct"] < 0:
            raise ValueError(f"{label}.pct 必须为非负整数")
        vols = _need(d, "volumes", label)
        if not isinstance(vols, dict) or not vols:
            raise ValueError(f"{label}.volumes 必须为非空映射")
        for key, value in vols.items():
            if str(key) not in ("1", "4") or not _is_int(value) or value < 0:
                raise ValueError(f"{label}.volumes 非法项 {key!r}={value!r}")
        expected = {road: (vol * d["pct"] + 50) // 100 for road, vol in canon.items()}
        if vols != expected:
            raise ValueError(f"{label}.volumes 与公式 (volume*pct+50)//100 不一致: {vols} != {expected}")
        if not isinstance(d["primary"], bool):
            raise ValueError(f"{label}.primary 必须为布尔值")
        if not _is_num(d["max_s"]) or not math.isclose(float(d["max_s"]), T, abs_tol=1e-9):
            raise ValueError(f"{label}.max_s 必须冻结为 240.1")
        if d["max_ticks"] != TICKS:
            raise ValueError(f"{label}.max_ticks 必须为 2401")
        policy = _text(d, "end_policy", label)
        if policy not in ("require_empty", "truncate_with_open_ledger"):
            raise ValueError(f"{label}.end_policy 非法: {policy!r}")
        if policy == "truncate_with_open_ledger" and (role != "high" or d["primary"] is not False):
            raise ValueError("仅非主判定的 high 需求允许 truncate_with_open_ledger")
        if role in ("low", "critical") and (policy != "require_empty" or d["primary"] is not True):
            raise ValueError(f"{role} 必须为 primary=true 且 require_empty")
        if role == "high" and (policy != "truncate_with_open_ledger" or d["primary"] is not False):
            raise ValueError("high 必须为 primary=false 且 truncate_with_open_ledger")
        for hkey in ("wrapper_sha256", "sha256_decoded"):
            if not HEX64.match(_text(d, hkey, label)):
                raise ValueError(f"{label}.{hkey} 必须为 64 位小写十六进制 SHA-256")
        (primary_ids if d["primary"] else aux_ids).append(d["id"])
    if seen_roles != set(ROLES) or len(seen_roles) != 3:
        raise ValueError("demands 必须恰含 low/critical/high 三角色")
    sel = _need(data, "scenario_selection", "v3")
    if not isinstance(sel, dict) or "historical_note" not in sel or not isinstance(sel.get("result"), dict):
        raise ValueError("scenario_selection 必须保留历史选择记录并带 historical_note")
    by_role = {d["role"]: d for d in demands}
    for role in ROLES:
        if sel["result"].get(f"{role}_pct") != by_role[role]["pct"]:
            raise ValueError(f"scenario_selection.result.{role}_pct 与 demands 不一致")
    if sel.get("isolation", {}).get("formal_results_used") is not False:
        raise ValueError("scenario_selection.isolation 应记录 v2 选择时的隔离声明")
    scaling = _need(data, "demand_scaling", "v3")
    if _text(scaling, "formula", "demand_scaling") != "(volume * pct + 50) // 100":
        raise ValueError("demand_scaling.formula 必须为 (volume * pct + 50) // 100")
    arms = _need(data, "arms", "v3")
    if not isinstance(arms, list) or len(arms) != 3:
        raise ValueError("arms 必须为三臂")
    runs = _need(data, "runs", "v3")
    if not isinstance(runs, dict) or runs.get("cells") != len(arms) * len(demands):
        raise ValueError("runs.cells 必须等于 arms×demands")
    rust = _need(runs, "rust", "runs")
    if rust.get("seeds") != ["default", "7", "17"]:
        raise ValueError("runs.rust.seeds 必须为 default/7/17")
    repro = _need(rust, "reproducibility_check", "runs.rust")
    if repro.get("cell") != ["d_critical", "fixed-108"] or repro.get("seed") != "default":
        raise ValueError("runs.rust.reproducibility_check 必须锁定 d_critical × fixed-108 × default")
    java = _need(runs, "java", "runs")
    if not isinstance(java.get("repeat_labels"), list) or len(java["repeat_labels"]) != 9:
        raise ValueError("runs.java.repeat_labels 必须为 9 个重复标签")
    metrics = _need(data, "metrics", "v3")
    primary = _need(metrics, "primary", "metrics")
    definition = _text(primary, "definition", "metrics.primary")
    if "timeExitVehicleTravelTimeList" not in definition or "road3" not in definition:
        raise ValueError("主指标必须沿用四路 timeExitVehicleTravelTimeList 之和 ÷ road3 出口数")
    zone = next((item for item in metrics.get("secondary") or [] if item.get("id") == "zone_mean_speed_ms"), None)
    if not isinstance(zone, dict) or zone.get("sampling", {}).get("ticks") != "11..2401 step 10" or "k=1..240" not in zone.get("definition", ""):
        raise ValueError("zone_mean_speed_ms 1.0 s 网格必须随观测期末延到 11..2401 step 10 / k=1..240")
    tiers = _need(metrics, "three_tier", "metrics")
    for key in ("primary", "proxy", "rust_only"):
        vals = _need(tiers, key, "metrics.three_tier")
        if not isinstance(vals, list) or not vals:
            raise ValueError(f"metrics.three_tier.{key} 必须为非空列表")
    if set(tiers["primary"]) & set(tiers["rust_only"]):
        raise ValueError("主判定与 Rust-only 诊断类别不得重叠")
    gates = _need(data, "validity_gates", "v3")
    if not isinstance(gates, list):
        raise ValueError("validity_gates 必须为列表")
    gate_map = {}
    for idx, gate in enumerate(gates):
        for key in ("id", "scope", "rule"):
            _text(gate, key, f"validity_gates[{idx}]")
        gate_map[gate["id"]] = gate["rule"]
    if not REQUIRED_GATES <= set(gate_map):
        raise ValueError("validity_gates 缺少 G1–G8 必需门禁")
    if "2401" not in gate_map["G3_timing_reset"] or "8 window" not in gate_map["G3_timing_reset"]:
        raise ValueError("G3 必须冻结 2401 ticks / 8 窗")
    if "2401" not in gate_map["G4_conservation_clearance"] or "end_policy" not in gate_map["G4_conservation_clearance"]:
        raise ValueError("G4 必须按 demand 的 end_policy 校验并允许 last exit tick <= 2401")
    if "preregistration_v3.json" not in gate_map["G8_preregistration_frozen"]:
        raise ValueError("G8 必须冻结 preregistration_v3.json")
    rules = _need(data, "decision_rules", "v3")
    if not isinstance(rules, dict) or rules.get("invalid_first") is not True:
        raise ValueError("decision_rules 必须 invalid_first=true")
    if rules.get("primary_demands") != primary_ids or rules.get("auxiliary_demands") != aux_ids:
        raise ValueError("decision_rules 的 primary/auxiliary 需求集合必须与 demands.primary 一致")
    if "preregistration_v3.json" not in _text(rules, "runtime_immutability", "decision_rules"):
        raise ValueError("runtime_immutability 必须指向 preregistration_v3.json")
    order = _need(rules, "overall_verdict_order", "decision_rules")
    if not isinstance(order, list) or len(order) != 5 or {item.get("verdict") for item in order} != VERDICTS:
        raise ValueError("overall_verdict_order 必须穷尽 invalid/conflict/supported/partial/inconclusive")
    known = _need(data, "known_cross_engine_differences", "v3")
    if not isinstance(known, list) or not known:
        raise ValueError("known_cross_engine_differences 必须为非空列表")
    for idx, item in enumerate(known):
        for key in ("id", "detail", "pre_registered_handling"):
            _text(item, key, f"known_cross_engine_differences[{idx}]")
    if "v2_d_critical_fixed60_g4" not in {item["id"] for item in known}:
        raise ValueError("known_cross_engine_differences 必须记录 v2 d_critical×fixed-60 G4 失败与 v3 处理")
    oos = _need(data, "out_of_scope", "v3")
    if not isinstance(oos, list) or any("preregistration_v2.json after formal run" in str(x) for x in oos):
        raise ValueError("out_of_scope 必须指向 v3 运行时不可修改而非 v2")
    se = _need(data, "small_example", "v3")
    if not any("2401" in str(x) and "240.1" in str(x) for x in (se.get("acceptance") or [])):
        raise ValueError("small_example 验收项必须同步到 tick 2401 / 240.1 s")


def _profile_from_v3() -> pf.ExperimentProfile:
    return pf.profile_from_preregistration(json.loads(V3_PREREG.read_text(encoding="utf-8")), repo_root=ROOT)


_ARM_SPEED = {"fixed-108": 20.0, "fixed-90": 15.0, "fixed-60": 10.0}
_ARM_BASE = {"fixed-108": 5.0, "fixed-90": 6.0, "fixed-60": 7.0}
_SEED_OFF = {"default": 0.0, "7": 0.1, "17": 0.2}
_JITTER = (-0.2, -0.15, -0.1, -0.05, 0.0, 0.05, 0.1, 0.15, 0.2)
_V3_BASE = {"d_low": ({"1": 59, "2": 89, "3": 89, "4": 30}, 89, 0),
            "d_critical": ({"1": 94, "2": 152, "3": 152, "4": 58}, 152, 0),
            "d_high": ({"1": 105, "2": 169, "3": 167, "4": 64}, 169, 2)}


def _v3_result(did: str, arm_id: str, engine: str, label: str, over: dict | None = None) -> dict:
    counts, entered, remaining = _V3_BASE[did]
    if over:
        counts = over.get("counts", counts); entered = over.get("entered", entered); remaining = over.get("remaining", remaining)
    exits = counts.get("3", 0); present_start = over.get("present_start", 0) if over else 0
    present_end = over.get("present_end", remaining) if over else remaining
    base = _ARM_BASE[arm_id] + (_SEED_OFF.get(label, 0.0) if engine == "rust" else _JITTER[int(label[1:]) - 1]); zone = _ARM_SPEED[arm_id]
    conservation = (entered + present_start == exits + present_end) and present_end == remaining
    details = {str(e): {"ok": True, "duration_sum_s": float(counts.get(str(e), 0) + 1)} for e in (1, 2, 3, 4)}
    sums = {str(e): float(counts.get(str(e), 0) + 1) for e in (1, 2, 3, 4)}
    ledger = {"entered": entered, "present_start": present_start, "exits": exits, "present_end": present_end,
              "remaining_end": remaining, "conservation_ok": conservation,
              "per_edge_exit_counts": {str(e): counts.get(str(e), 0) for e in (1, 2, 3, 4)},
              "per_edge_exit_details": details, "per_window_exits": [0, 0, 0, 0, 0, 0, 0, exits],
              "last_exit_tick": {"d_low": 1154, "d_critical": 1898, "d_high": 2009}[did],
              "durations_finite_nonneg": True, "durations_positive": True, "per_edge_duration_sum_s": sums,
              "ledger_issues": [], "truncated": remaining > 0, "complete": True,
              "ticks_present": 2400, "ticks_expected": 2400, "conservation_detail": {"reason": None}}
    gi = {**ledger, "timing_ok": True, "timing_issues": [], "time_checks_ok": True, "sentinel_ok": True,
          "reset_ticks": [], "limit_set_ok": True,
          "start_retry": {"attempts": 1, "first_failure": None, "replies": ["开启仿真成功"]}}
    def ent(mid: str, val: object, **extra: object) -> dict:
        return {"id": mid, "category": "primary", "value": val, "status": "ok", **extra}
    metrics = {"vehicle_injection_count": ent("vehicle_injection_count", entered),
               "vehicle_exit_count": ent("vehicle_exit_count", exits),
               "vehicle_conservation": ent("vehicle_conservation", True),
               "mean_vehicles_in_network": ent("mean_vehicles_in_network", 1.0),
               "time_weighted_mean_speed_ms": ent("time_weighted_mean_speed_ms", zone, by_zone=zone, by_zone_samples=2),
               "mean_network_edge_travel_time_s": ent("mean_network_edge_travel_time_s", base),
               "zone_mean_speed_ms": ent("zone_mean_speed_ms", zone, zone_samples=2)}
    return {"metrics": metrics, "ledger": ledger, "gate_inputs": gi}


def _v3_runs(profile: pf.ExperimentProfile, data: dict, overrides: dict | None = None) -> list[dict]:
    runs = []
    demands = {d["id"]: d for d in data["demands"]}
    for did, demand in demands.items():
        for arm in profile.arms:
            for seed in profile.runs.rust_seeds:
                runs.append({"cell": (did, arm.id), "engine": "rust", "seed": seed, "repeat": None, "status": "valid",
                             "run_id": f"rust-{did}-{arm.id}-{seed}", "engine_sha256": "e" * 64,
                             "net_wrapper_sha256": demand["wrapper_sha256"], "net_decoded_sha256": demand["sha256_decoded"],
                             "metrics_result": _v3_result(did, arm.id, "rust", seed, (overrides or {}).get(did))})
            for rep in profile.runs.java_repeats:
                runs.append({"cell": (did, arm.id), "engine": "java", "seed": None, "repeat": rep, "status": "valid",
                             "run_id": f"java-{did}-{arm.id}-{rep}", "engine_sha256": "f" * 64,
                             "net_wrapper_sha256": demand["wrapper_sha256"], "net_decoded_sha256": demand["sha256_decoded"],
                             "metrics_result": _v3_result(did, arm.id, "java", rep, (overrides or {}).get(did))})
    cell = profile.runs.reproducibility.get("cell", ["d_critical", "fixed-108"]); seed = profile.runs.reproducibility.get("seed", "default")
    did, arm_id = cell[0], cell[1]; demand = demands[did]
    runs.append({"cell": (did, arm_id), "engine": "rust", "seed": seed, "repeat": None, "status": "valid", "rerun": True,
                 "run_id": f"rust-{did}-{arm_id}-{seed}-repro", "engine_sha256": "e" * 64,
                 "net_wrapper_sha256": demand["wrapper_sha256"], "net_decoded_sha256": demand["sha256_decoded"],
                 "metrics_result": _v3_result(did, arm_id, "rust", seed, (overrides or {}).get(did))})
    return runs


class TestV3PreRegistration(TestCase):
    def test_v3_prereg_validates_and_is_frozen(self) -> None:
        data = json.loads(V3_PREREG.read_text(encoding="utf-8"))
        validate_v3(data)
        self.assertEqual(_norm_sha(V3_PREREG), V3_NORM_SHA256)
        self.assertEqual(_canon_sha(data), V3_CANON_SHA256)
        # 冻结哈希非恒真：改一个字段哈希即变化
        tampered = copy.deepcopy(data); tampered["timing"]["max_sim_time_s"] = 180.1
        self.assertNotEqual(_canon_sha(tampered), V3_CANON_SHA256)
        raw = V3_PREREG.read_bytes(); self.assertNotEqual(hashlib.sha256(raw.replace(b"240.1", b"180.1", 1)).hexdigest(), V3_NORM_SHA256)
        # v2 文件未被 v3 修订改动
        self.assertEqual(_norm_sha(V2_PREREG), V2_NORM_SHA256)
        v2 = json.loads(V2_PREREG.read_text(encoding="utf-8"))
        self.assertEqual((v2["timing"]["max_sim_time_s"], v2["timing"]["total_ticks"], v2["timing"]["window_count"]), (180.1, 1801, 6))
        # v3 与 v2 的需求除 max_s/max_ticks 外完全一致（不重选、不调参）
        for d2, d3 in zip(v2["demands"], data["demands"]):
            a = {k: v for k, v in d2.items() if k not in ("max_s", "max_ticks")}
            b = {k: v for k, v in d3.items() if k not in ("max_s", "max_ticks")}
            self.assertEqual(a, b, d2["id"])
            self.assertEqual((d3["max_s"], d3["max_ticks"]), (T, TICKS))
        profile = _profile_from_v3()
        self.assertEqual((profile.timing.max_sim_time_s, profile.timing.total_ticks, profile.timing.window_count), (T, TICKS, 8))
        self.assertEqual(tuple(tuple(w) for w in profile.timing.windows_ticks), tuple(tuple(w) for w in WINDOWS))
        self.assertEqual([(a.id, a.limit_kmh, a.reference) for a in profile.arms],
                         [("fixed-108", 108.0, True), ("fixed-90", 90.0, False), ("fixed-60", 60.0, False)])
        self.assertEqual([(d["id"], d["pct"], d["max_s"], d["max_ticks"], d["end_policy"], d["primary"]) for d in profile.demands], [
            ("d_low", 125, T, TICKS, "require_empty", True),
            ("d_critical", 200, T, TICKS, "require_empty", True),
            ("d_high", 225, T, TICKS, "truncate_with_open_ledger", False)])
        self.assertEqual((profile.runs.rust_seeds, profile.runs.java_repeats, profile.runs.cells),
                         (("default", "7", "17"), tuple(f"r{i}" for i in range(1, 10)), 9))
        self.assertEqual((profile.runs.reproducibility["cell"], profile.runs.reproducibility["seed"]), (["d_critical", "fixed-108"], "default"))

    def test_plan_v3_document_short_and_consistent(self) -> None:
        self.assertTrue(PLAN_V3.is_file())
        text = PLAN_V3.read_text(encoding="utf-8")
        self.assertLessEqual(len(text.splitlines()), 80)
        for needle in ("ADR-38", "d_low", "d_critical", "d_high", "preregistration_v3.json", "preregistration_v2.json",
                       "RAMP_CROSS_ENGINE_PLAN_V2.md", "dev_prestudy_v3.json", "240.1", "2401", "invalid"):
            self.assertIn(needle, text)

    def test_prestudy_v3_cells_recomputable(self) -> None:
        pre = json.loads(PRE_V3.read_text(encoding="utf-8"))
        self.assertEqual((pre["status"], pre["formal_results_used_for_demand_selection"]), ("complete", False))
        self.assertIs(pre["formal_results_viewed"], True)
        protocol = pre["protocol"]
        self.assertEqual(protocol["exe_sha256"], "b2bb4f7095ee25775a2414d589aa2e9111a0089f1df32ffcc966e8246bb89cbd")
        self.assertEqual((protocol["timing"]["max_sim_time_s"], protocol["timing"]["total_ticks"]), (T, TICKS))
        self.assertEqual(protocol["timing"]["windows_ticks"], WINDOWS)
        self.assertEqual(protocol["demands_frozen"], {"d_low": 125, "d_critical": 200, "d_high": 225})
        data = json.loads(V3_PREREG.read_text(encoding="utf-8")); demand_map = {d["id"]: d for d in data["demands"]}
        profile = _profile_from_v3(); derived = {}
        for did, d in demand_map.items():
            v = dm.derive_variant_from_volumes(profile, demand_id=did, pct=d["pct"], volumes=dict(d["volumes"]), repo_root=ROOT)
            derived[did] = (v.sha256_wrapper, v.sha256_decoded)
            self.assertEqual(derived[did], (d["wrapper_sha256"], d["sha256_decoded"]))
        expected = {(did, aid, "default") for did in demand_map for aid in ("fixed-108", "fixed-90", "fixed-60")}
        expected |= {("d_critical", "fixed-60", "7"), ("d_critical", "fixed-60", "17")}
        cells = pre["cells"]
        self.assertEqual({(c["demand_id"], c["arm_id"], c["seed"]) for c in cells}, expected)
        self.assertEqual(len(cells), 11)
        for c in cells:
            with self.subTest(cell=(c["demand_id"], c["arm_id"], c["seed"])):
                self.assertEqual((c["status"], c["errors"]), ("valid", []))
                self.assertTrue(c["ledger_ok"] and c["require_empty_conservation_ok"])
                self.assertEqual(c["remaining_end"], 0)
                ex = c["exports_per_edge"]
                self.assertEqual(c["entered"] + c["present_start"], ex["3"] + c["remaining_end"])
                self.assertEqual(ex["1"] + ex["4"], ex["2"]); self.assertEqual(ex["2"], ex["3"]); self.assertGreater(ex["3"], 0)
                self.assertTrue(isinstance(c["last_exit_tick"], int) and 1 <= c["last_exit_tick"] <= TICKS)
                self.assertEqual((c["wrapper_sha256"], c["sha256_decoded"]), derived[c["demand_id"]])
                self.assertEqual(c["exe_sha256"], protocol["exe_sha256"])
                for key in ("record_sha256", "samples_sha256"):
                    self.assertTrue(HEX64.match(c[key]), key)
                self.assertTrue(_is_num(c["mean_vehicles"]) and c["mean_vehicles"] >= 0)
        summary = pre["summary"]
        self.assertEqual((summary["cells_total"], summary["all_valid"], summary["all_ledger_ok"],
                          summary["all_require_empty_ok"], summary["all_remaining_end_zero"]), (11, True, True, True, True))
        ticks = {c["seed"]: c["last_exit_tick"] for c in cells if c["demand_id"] == "d_critical" and c["arm_id"] == "fixed-60"}
        self.assertEqual(ticks, {"default": 1891, "7": 1886, "17": 1898})
        self.assertEqual(summary["critical_fixed60_last_exit_ticks"], ticks)
        self.assertEqual(summary["max_last_exit_tick"], 2009)
        self.assertEqual(summary["max_last_exit_tick_cell"], {"demand_id": "d_high", "arm_id": "fixed-60", "seed": "default"})
        self.assertEqual(summary["max_last_exit_tick"], max(c["last_exit_tick"] for c in cells))
        self.assertEqual(summary["margin_to_end_ticks"], TICKS - summary["max_last_exit_tick"])


class TestV3Generalization(TestCase):
    def test_default_profile_is_v3_and_v2_alias_kept(self) -> None:
        self.assertEqual(cli.DEFAULT_PROFILE, "ramp_merging-v3")
        self.assertTrue(cli.PREREGISTRATION_REL.endswith("preregistration_v3.json"))
        for arg in ("ramp_merging-v3", "ramp_merging", "v3"):
            profile, data, path = cli._load_preregistration(arg, ROOT)
            self.assertEqual((path.resolve(), data["version"], profile.timing.max_sim_time_s), (V3_PREREG.resolve(), 3, T))
        profile2, data2, path2 = cli._load_preregistration("v2", ROOT)
        self.assertEqual((path2.resolve(), data2["version"], profile2.timing.max_sim_time_s), (V2_PREREG.resolve(), 2, 180.1))
        tasks = cli.build_formal_tasks(_profile_from_v3())
        self.assertEqual(len(tasks), 109)
        self.assertEqual((sum(t["engine"] == "rust" and not t["rerun"] for t in tasks), sum(t["engine"] == "java" for t in tasks),
                          sum(bool(t["rerun"]) for t in tasks)), (27, 81, 1))
        self.assertEqual(next(t for t in tasks if t["rerun"])["task_id"], "rust__d_critical__fixed-108__seed-default__repro")

    def test_zone_grid_generalized_to_observation_end(self) -> None:
        profile = _profile_from_v3()
        t = profile.timing
        timing = {"tick_s": t.tick_s, "activation_tick": t.activation_tick, "control_start_s": t.control_start_s,
                  "total_ticks": t.total_ticks, "observation_start_tick": t.observation_start_tick,
                  "observation_end_tick": t.observation_end_tick, "windows_ticks": [list(w) for w in t.windows_ticks]}
        samples = [{"tick": tick, "t": round(tick * 0.1, 4), "vehicles": {"z": {"edge": 1, "lane": 1, "speed": speed, "position": 60.0, "is_transfer": False}}}
                   for tick, speed in ((11, 10.0), (12, 100.0), (21, 20.0), (2401, 30.0))]
        rec = {"run_id": "v3-zone", "engine": "rust", "demand_id": "d_low", "arm_id": "fixed-108", "seed": "default",
               "status": "valid", "errors": [], "timing": timing, "samples": samples,
               "edge_exit_lists": {str(e): {} for e in (1, 2, 3, 4)}}
        zone = mt.compute_run_metrics(rec, profile)["metrics"]["zone_mean_speed_ms"]
        self.assertTrue(zone["grid_applied"]); self.assertEqual(zone["grid_ticks"], "11..2401 step 10")
        self.assertEqual(zone["zone_samples"], 3); self.assertAlmostEqual(zone["value"], 20.0); self.assertEqual(zone["all_sample_zone_samples"], 4)
        # v2 冻结 profile 仍用 11..1801
        profile2 = pf.profile_from_preregistration(json.loads(V2_PREREG.read_text(encoding="utf-8")), repo_root=ROOT)
        self.assertEqual(mt.compute_run_metrics(rec, profile2)["metrics"]["zone_mean_speed_ms"]["grid_ticks"], "11..1801 step 10")
        # 报告公式串随 profile 观测期末变化
        sec3 = rp.build_report({}, profile)["fields"]["secondary"][0]; self.assertIn("11..2401 step 10", sec3["formula"]); self.assertIn("1.0 s 网格", sec3["formula"])
        sec2 = rp.build_report({}, profile2)["fields"]["secondary"][0]; self.assertIn("11..1801 step 10", sec2["formula"])

    def test_v3_synthetic_matrix_gates_and_tamper(self) -> None:
        data = json.loads(V3_PREREG.read_text(encoding="utf-8")); profile = _profile_from_v3(); fp = {"preregistration_sha256": _canon_sha(data)}
        runs = _v3_runs(profile, data)
        res = an.analyze_matrix(runs, profile, preregistration=data, fingerprints=fp)
        for gid in ("G1", "G2", "G3", "G4", "G5", "G6", "G7", "G8"):
            self.assertTrue(res["gates"]["gates"][gid]["ok"], f"{gid}: {res['gates']['gates'][gid]['failures']}")
        self.assertEqual(res["D_valid"], ["d_low", "d_critical", "d_high"]); self.assertEqual(res["excluded_demands"], [])
        self.assertEqual(res["verdict"]["verdict"], "supported")
        # d_critical 在 fixed-60 期末未清空 ⇒ G4 失败且主需求 invalid
        blocked = _v3_runs(profile, data, {"d_critical": {"counts": {"1": 94, "2": 149, "3": 147, "4": 57}, "entered": 152, "remaining": 5}})
        r2 = an.evaluate_gates(blocked, profile, preregistration=data, fingerprints=fp)
        self.assertFalse(r2["gates"]["G4"]["ok"]); self.assertTrue(r2["overall_invalid"]); self.assertFalse(r2["per_demand"]["d_critical"]["valid"])
        self.assertNotIn("d_critical", r2["D_valid"])
        # d_high 截断且账本闭合仍通过 G4
        trunc = _v3_runs(profile, data, {"d_high": {"counts": {"1": 105, "2": 169, "3": 167, "4": 64}, "entered": 169, "remaining": 2}})
        self.assertTrue(an.evaluate_gates(trunc, profile, preregistration=data, fingerprints=fp)["gates"]["G4"]["ok"])
        # G8 篡改 v3 冻结字段即失败
        tampers = (lambda d: d["demands"][0].__setitem__("max_s", 180.1), lambda d: d["demands"][0].__setitem__("max_ticks", 1801),
                   lambda d: d["timing"].__setitem__("total_ticks", 1801), lambda d: d["demands"][0].__setitem__("pct", 126),
                   lambda d: d["demands"][0].__setitem__("end_policy", "truncate_with_open_ledger"),
                   lambda d: d["demands"][1].__setitem__("wrapper_sha256", "0" * 64))
        for idx, mut in enumerate(tampers):
            tampered = copy.deepcopy(data); mut(tampered)
            self.assertFalse(an.evaluate_gates(runs, profile, preregistration=tampered)["gates"]["G8"]["ok"], f"tamper-{idx}")
