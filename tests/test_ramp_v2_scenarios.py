"""ramp_merging 低/临界/高需求场景、开发预研与预注册 v2 校验测试（T-1142）。"""
from __future__ import annotations
import copy, hashlib, json, math, re, shutil, subprocess, sys, types
from pathlib import Path
from tempfile import TemporaryDirectory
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
from benchmarks.experiments import demand as dm  # noqa: E402
from benchmarks.experiments import profile as pf  # noqa: E402
__all__ = ["validate_v2"]
V1_PREREG = ROOT / "benchmarks/model_validation/ramp_cross_engine/preregistration.json"
V2_PREREG = ROOT / "benchmarks/model_validation/ramp_cross_engine/preregistration_v2.json"
PRE = ROOT / "benchmarks/model_validation/ramp_cross_engine/dev_prestudy_v2.json"
PLAN = ROOT / "benchmarks/model_validation/ramp_cross_engine/RAMP_CROSS_ENGINE_PLAN_V2.md"
# v1 预注册 committed blob 的规范 LF 字节哈希（对工作区 CRLF/LF 检出均敏感于内容）
V1_SHA256 = "1728f142b4a4dff1cb49e70c7ae21715330fe479dbceb4398ee4b3da5d9b262f"
V1_REL = "benchmarks/model_validation/ramp_cross_engine/preregistration.json"
CANONICAL = ROOT / "networks/ramp_merging_into_the_road_network.xml"
WINDOWS = [[2, 301], [302, 601], [602, 901], [902, 1201], [1202, 1501], [1502, 1801]]
ROLES = ("low", "critical", "high")
REQUIRED_V2 = ("schema_version", "id", "version", "status", "supersedes", "v1_file",
               "revision_log", "adr", "network", "timing", "demands", "scenario_selection",
               "demand_scaling", "arms", "runs", "metrics", "validity_gates", "decision_rules",
               "known_cross_engine_differences")
REQUIRED_DEMAND = ("id", "role", "pct", "volumes", "primary", "max_s", "max_ticks",
                   "end_policy", "wrapper_sha256", "sha256_decoded")
REQUIRED_SELECTION = ("prestudy_file", "fixed_grid_pcts", "rules", "result", "isolation")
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


def validate_v2(data: dict) -> None:
    """校验预注册 v2 的版本、修订日志、三场景、预研选择、门禁与判定必需扩展字段。"""
    if not isinstance(data, dict):
        raise ValueError("预注册 v2 必须为对象")
    for key in REQUIRED_V2:
        if key not in data:
            raise ValueError(f"预注册 v2 缺少必需字段 {key}")
    if data["schema_version"] != 2 or not _is_int(data["schema_version"]):
        raise ValueError("schema_version 必须为 2")
    if data["version"] != 2 or not _is_int(data["version"]):
        raise ValueError("version 必须为 2")
    if _text(data, "id", "v2") != "ramp-merging-cross-engine-v2":
        raise ValueError("id 必须为 ramp-merging-cross-engine-v2")
    if _text(data, "status", "v2") != "preregistered-not-run":
        raise ValueError("status 必须为 preregistered-not-run")
    if _text(data, "supersedes", "v2") != "ramp-merging-cross-engine-v1":
        raise ValueError("supersedes 必须为 ramp-merging-cross-engine-v1")
    _text(data, "v1_file", "v2")
    if _text(data, "adr", "v2") != "ADR-37":
        raise ValueError("adr 必须为 ADR-37")
    log = _need(data, "revision_log", "v2")
    if not isinstance(log, list) or not log:
        raise ValueError("revision_log 必须为非空列表")
    for idx, item in enumerate(log):
        for key in ("date", "source", "note"):
            _text(item, key, f"revision_log[{idx}]")
    timing = _need(data, "timing", "v2")
    if not isinstance(timing, dict) or not math.isclose(float(timing.get("max_sim_time_s", 0)), 180.1, abs_tol=1e-9):
        raise ValueError("timing.max_sim_time_s 必须冻结为 180.1")
    if timing.get("total_ticks") != 1801 or timing.get("windows_ticks") != WINDOWS:
        raise ValueError("timing.total_ticks/windows_ticks 必须与 v1 时序一致")
    demands = _need(data, "demands", "v2")
    network = _need(data, "network", "v2")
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
        for key in REQUIRED_DEMAND:
            if not isinstance(d, dict) or key not in d:
                raise ValueError(f"{label} 缺少必需字段 {key}")
        did, role = _text(d, "id", label), _text(d, "role", label)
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
        if not _is_num(d["max_s"]) or float(d["max_s"]) <= 0:
            raise ValueError(f"{label}.max_s 必须为正有限数值")
        if not _is_int(d["max_ticks"]) or d["max_ticks"] < 1:
            raise ValueError(f"{label}.max_ticks 必须为正整数")
        if not math.isclose(float(d["max_s"]), float(timing["max_sim_time_s"]), abs_tol=1e-9):
            raise ValueError(f"{label}.max_s 必须等于 timing.max_sim_time_s")
        if d["max_ticks"] != timing["total_ticks"]:
            raise ValueError(f"{label}.max_ticks 必须等于 timing.total_ticks")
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
            if not isinstance(_text(d, hkey, label), str) or not HEX64.match(d[hkey]):
                raise ValueError(f"{label}.{hkey} 必须为 64 位小写十六进制 SHA-256")
        (primary_ids if d["primary"] else aux_ids).append(did)
    if seen_roles != set(ROLES) or len(seen_roles) != 3:
        raise ValueError("demands 必须恰含 low/critical/high 三角色")
    sel = _need(data, "scenario_selection", "v2")
    for key in REQUIRED_SELECTION:
        if not isinstance(sel, dict) or key not in sel:
            raise ValueError(f"scenario_selection 缺少必需字段 {key}")
    _text(sel, "prestudy_file", "scenario_selection")
    grid = _need(sel, "fixed_grid_pcts", "scenario_selection")
    if not isinstance(grid, list) or not grid or not all(_is_int(p) and p >= 0 for p in grid):
        raise ValueError("scenario_selection.fixed_grid_pcts 必须为非空整数列表")
    if not isinstance(sel["rules"], dict) or not sel["rules"]:
        raise ValueError("scenario_selection.rules 必须为非空对象")
    for key in ("ledger_ok", "require_empty_conservation_ok", "eligible", "critical", "high",
                "low", "end_policy_assignment", "frozen_max_s", "frozen_max_ticks"):
        _need(sel["rules"], key, "scenario_selection.rules")
    result = _need(sel, "result", "scenario_selection")
    by_role = {d["role"]: d for d in demands}
    for role in ROLES:
        if not isinstance(result, dict) or result.get(f"{role}_pct") != by_role[role]["pct"]:
            raise ValueError(f"scenario_selection.result.{role}_pct 与 demands 不一致")
    iso = _need(sel, "isolation", "scenario_selection")
    if (not isinstance(iso, dict) or iso.get("formal_results_used") is not False
            or iso.get("java_results_read") is not False or iso.get("rust_only") is not True):
        raise ValueError("scenario_selection.isolation 必须为 Rust-only 且未读正式/Java 结果")
    scaling = _need(data, "demand_scaling", "v2")
    formula = _text(scaling, "formula", "demand_scaling")
    if "(volume * pct + 50) // 100" != formula:
        raise ValueError("demand_scaling.formula 必须为 (volume * pct + 50) // 100")
    arms = _need(data, "arms", "v2")
    if not isinstance(arms, list) or not arms:
        raise ValueError("arms 必须为非空列表")
    runs = _need(data, "runs", "v2")
    if not isinstance(runs, dict) or runs.get("cells") != len(arms) * len(demands):
        raise ValueError("runs.cells 必须等于 arms×demands")
    rust = _need(runs, "rust", "runs")
    repro = _need(rust, "reproducibility_check", "runs.rust")
    if repro.get("cell") != ["d_critical", "fixed-108"] or repro.get("seed") != "default":
        raise ValueError("runs.rust.reproducibility_check 必须锁定 d_critical × fixed-108 × default")
    java = _need(runs, "java", "runs")
    if not isinstance(java.get("repeat_labels"), list) or len(java["repeat_labels"]) != 9:
        raise ValueError("runs.java.repeat_labels 必须为 9 个重复标签")
    metrics = _need(data, "metrics", "v2")
    primary = _need(metrics, "primary", "metrics")
    definition = _text(primary, "definition", "metrics.primary")
    if "timeExitVehicleTravelTimeList" not in definition or "road3" not in definition:
        raise ValueError("主指标必须沿用四路 timeExitVehicleTravelTimeList 之和 ÷ road3 出口数")
    tiers = _need(metrics, "three_tier", "metrics")
    for key in ("primary", "proxy", "rust_only"):
        vals = _need(tiers, key, "metrics.three_tier")
        if not isinstance(vals, list) or not vals:
            raise ValueError(f"metrics.three_tier.{key} 必须为非空列表")
    if set(tiers["primary"]) & set(tiers["rust_only"]):
        raise ValueError("主判定与 Rust-only 诊断类别不得重叠")
    gates = _need(data, "validity_gates", "v2")
    if not isinstance(gates, list):
        raise ValueError("validity_gates 必须为列表")
    gate_map = {}
    for idx, gate in enumerate(gates):
        for key in ("id", "scope", "rule"):
            _text(gate, key, f"validity_gates[{idx}]")
        gate_map[gate["id"]] = gate["rule"]
    if not REQUIRED_GATES <= set(gate_map):
        raise ValueError("validity_gates 缺少 G1–G8 必需门禁")
    if "ledger" not in gate_map["G4_conservation_clearance"] or "end_policy" not in gate_map["G4_conservation_clearance"]:
        raise ValueError("G4 必须按 demand 的 end_policy 与未完成车账本校验")
    if "d_critical" not in gate_map["G7_rust_determinism"] or "fixed-108" not in gate_map["G7_rust_determinism"]:
        raise ValueError("G7 必须锁定 d_critical × fixed-108 复现单元")
    rules = _need(data, "decision_rules", "v2")
    if not isinstance(rules, dict) or rules.get("invalid_first") is not True:
        raise ValueError("decision_rules 必须 invalid_first=true")
    if rules.get("primary_demands") != primary_ids or rules.get("auxiliary_demands") != aux_ids:
        raise ValueError("decision_rules 的 primary/auxiliary 需求集合必须与 demands.primary 一致")
    _text(rules, "gate_scope_summary", "decision_rules")
    _text(rules, "runtime_immutability", "decision_rules")
    order = _need(rules, "overall_verdict_order", "decision_rules")
    if not isinstance(order, list) or len(order) != 5:
        raise ValueError("overall_verdict_order 必须含 5 个互斥判定分支")
    seen = [item.get("verdict") for item in order]
    if set(seen) != VERDICTS or len(set(seen)) != 5:
        raise ValueError("overall_verdict_order 必须穷尽 invalid/conflict/supported/partial/inconclusive")
    known = _need(data, "known_cross_engine_differences", "v2")
    if not isinstance(known, list) or not known:
        raise ValueError("known_cross_engine_differences 必须为非空列表")
    for idx, item in enumerate(known):
        for key in ("id", "detail", "pre_registered_handling"):
            _text(item, key, f"known_cross_engine_differences[{idx}]")


def _load(path: Path) -> dict:
    """读取 JSON 文件。"""
    return json.loads(path.read_text(encoding="utf-8"))


def _grid_by_pct(pre: dict) -> dict[int, dict]:
    return {int(g["pct"]): g for g in pre["grid"]}


def _cleared(g: dict) -> bool:
    return (g["status"] == "valid" and g["ledger_ok"] and g["require_empty_conservation_ok"]
            and g["remaining_end"] == 0)


def _recompute_selection(pre: dict) -> dict:
    """按 dev_prestudy_v2.json protocol.selection_rule 独立复算三角色 pct。"""
    grid = pre["grid"]
    ok = [g for g in grid if g["status"] == "valid" and g["ledger_ok"]]
    cleared = [g for g in ok if _cleared(g)]
    critical = max(cleared, key=lambda g: g["pct"])
    above = sorted((g for g in ok if g["pct"] > critical["pct"] and g["remaining_end"] > 0),
                   key=lambda g: g["pct"])
    high = above[0]
    threshold = 0.5 * critical["mean_vehicles"]
    cands = [g for g in cleared if g["pct"] < critical["pct"] and g["mean_vehicles"] <= threshold]
    if cands:
        low = max(cands, key=lambda g: g["pct"])
    else:
        lower = [g for g in cleared if g["pct"] < critical["pct"]]
        low = min(lower, key=lambda g: (abs(g["pct"] - 50), g["pct"]))
    return {"low": low["pct"], "critical": critical["pct"], "high": high["pct"],
            "threshold": threshold}


class TestV1Frozen(TestCase):
    def test_v1_preregistration_bytes_unchanged_from_baseline(self) -> None:
        raw = V1_PREREG.read_bytes()
        normalized = raw.replace(b"\r\n", b"\n")
        self.assertEqual(hashlib.sha256(normalized).hexdigest(), V1_SHA256)
        if shutil.which("git") and (ROOT / ".git").exists():
            proc = subprocess.run(["git", "show", f"HEAD:{V1_REL}"], cwd=str(ROOT),
                                  capture_output=True)
            self.assertEqual(proc.returncode, 0)
            self.assertEqual(normalized, proc.stdout)
        v1 = _load(V1_PREREG)
        self.assertEqual((v1["schema_version"], v1["id"]), (1, "ramp-merging-cross-engine-v1"))
        self.assertEqual([d["id"] for d in v1["demands"]], ["d100", "d75", "d125"])

    def test_v1_hash_not_tautological_tampered_copy_differs(self) -> None:
        raw = V1_PREREG.read_bytes()
        tampered = raw.replace(b'"d100"', b'"d999"', 1)
        self.assertNotEqual(tampered, raw)
        with TemporaryDirectory() as tmp:
            copy_path = Path(tmp) / "preregistration.json"
            copy_path.write_bytes(tampered)
            tampered_norm = copy_path.read_bytes().replace(b"\r\n", b"\n")
        self.assertNotEqual(hashlib.sha256(tampered_norm).hexdigest(), V1_SHA256)

    def test_v1_plan_and_default_profile_still_work(self) -> None:
        self.assertTrue((ROOT / "benchmarks/model_validation/RAMP_CROSS_ENGINE_PLAN.md").is_file())
        profile = pf.load_profile("ramp_merging", repo_root=ROOT, preregistration_path=V1_PREREG)
        self.assertEqual([d["id"] for d in profile.demands], ["d100", "d75", "d125"])


class TestV2Scenarios(TestCase):
    def test_v2_loads_validates_and_matches_profile_contract(self) -> None:
        data = _load(V2_PREREG)
        validate_v2(data)
        self.assertTrue((ROOT / data["v1_file"]).is_file())
        self.assertEqual((ROOT / data["v1_file"]).resolve(), V1_PREREG.resolve())
        profile = pf.profile_from_preregistration(data, repo_root=ROOT, verify_network=True)
        self.assertEqual((profile.network.network_id, profile.network.exit_road, profile.network.entry_roads),
                         ("ramp_merging", 3, (1, 4)))
        self.assertEqual((profile.timing.tick_s, profile.timing.max_sim_time_s, profile.timing.total_ticks,
                          profile.timing.preheat_s, tuple(profile.timing.windows_ticks)),
                         (0.1, 180.1, 1801, 0.0, tuple(tuple(w) for w in WINDOWS)))
        self.assertEqual([(a.id, a.limit_kmh, a.reference) for a in profile.arms],
                         [("fixed-108", 108.0, True), ("fixed-90", 90.0, False), ("fixed-60", 60.0, False)])
        self.assertEqual([d["id"] for d in profile.demands], ["d_low", "d_critical", "d_high"])
        self.assertEqual((profile.runs.rust_seeds, profile.runs.demand_seed, profile.runs.cells,
                          len(profile.runs.java_repeats)),
                         (("default", "7", "17"), "default", 9, 9))
        self.assertEqual(profile.runs.reproducibility["cell"], ["d_critical", "fixed-108"])
        self.assertEqual((profile.sample_dt, profile.stop_threshold_ms, profile.connector_filter),
                         (0.1, 0.1, "isTransfer == true"))
        v2_loaded = pf.load_profile("ramp_merging", repo_root=ROOT, preregistration_path=V2_PREREG)
        self.assertEqual([d["id"] for d in v2_loaded.demands], ["d_low", "d_critical", "d_high"])

    def test_demand_volumes_recomputed_from_pct_and_canonical(self) -> None:
        data = _load(V2_PREREG)
        decoded = dm.decode_network_bytes(CANONICAL.read_bytes())
        canonical = {1: 50, 4: 30}
        self.assertIn('roadNo="1"', decoded)
        for d in data["demands"]:
            with self.subTest(demand=d["id"]):
                expected = {str(road): (vol * d["pct"] + 50) // 100 for road, vol in canonical.items()}
                self.assertEqual(d["volumes"], expected)
                self.assertEqual({str(road): dm.scaled_volume(vol, d["pct"]) for road, vol in canonical.items()},
                                 expected)
        self.assertEqual({d["id"]: d["volumes"] for d in data["demands"]},
                         {"d_low": {"1": 63, "4": 38}, "d_critical": {"1": 100, "4": 60},
                          "d_high": {"1": 113, "4": 68}})

    def test_derived_variant_hashes_match_v2_demands(self) -> None:
        data = _load(V2_PREREG)
        profile = pf.profile_from_preregistration(data, repo_root=ROOT, verify_network=True)
        for d in data["demands"]:
            with self.subTest(demand=d["id"]):
                vols = {int(k): int(v) for k, v in d["volumes"].items()}
                v = dm.derive_variant_from_volumes(profile, demand_id=d["id"], pct=d["pct"],
                                                  volumes=vols, repo_root=ROOT)
                self.assertFalse(v.is_canonical)
                self.assertEqual((v.sha256_wrapper, v.sha256_decoded),
                                 (d["wrapper_sha256"], d["sha256_decoded"]))
                self.assertEqual(hashlib.sha256(v.wrapper_bytes).hexdigest(), d["wrapper_sha256"])
                self.assertEqual(v.volumes, vols)

    def test_end_policy_primary_and_frozen_timing_distribution(self) -> None:
        data = _load(V2_PREREG)
        demands = {d["role"]: d for d in data["demands"]}
        self.assertEqual((demands["low"]["end_policy"], demands["critical"]["end_policy"],
                          demands["high"]["end_policy"]),
                         ("require_empty", "require_empty", "truncate_with_open_ledger"))
        self.assertEqual((demands["low"]["primary"], demands["critical"]["primary"], demands["high"]["primary"]),
                         (True, True, False))
        truncating = [d["id"] for d in data["demands"] if d["end_policy"] == "truncate_with_open_ledger"]
        self.assertEqual(truncating, ["d_high"])
        for d in data["demands"]:
            self.assertEqual((d["max_s"], d["max_ticks"]), (180.1, 1801))

    def test_prestudy_selection_recomputed_matches_v2_and_self_consistent(self) -> None:
        pre, data = _load(PRE), _load(V2_PREREG)
        self.assertIs(pre["formal_results_used"], False)
        self.assertIs(pre["java_results_read"], False)
        self.assertIs(pre["selection"]["formal_results_used"], False)
        self.assertIs(pre["selection"]["java_results_read"], False)
        self.assertEqual(pre["status"], "complete")
        self.assertEqual([g["pct"] for g in pre["grid"]], pre["protocol"]["grid_pcts"])
        self.assertEqual(len(pre["grid"]), 11)
        self.assertIn(225, pre["protocol"]["grid_pcts"])
        recomputed = _recompute_selection(pre)
        selection = pre["selection"]
        self.assertEqual((selection["low"]["pct"], selection["critical"]["pct"], selection["high"]["pct"]),
                         (recomputed["low"], recomputed["critical"], recomputed["high"]))
        by_role = {d["role"]: d["pct"] for d in data["demands"]}
        self.assertEqual(by_role, {"low": recomputed["low"], "critical": recomputed["critical"],
                                   "high": recomputed["high"]})
        self.assertEqual(selection["threshold_mean_vehicles"], recomputed["threshold"])
        self.assertEqual(data["scenario_selection"]["result"],
                         {"low_pct": recomputed["low"], "critical_pct": recomputed["critical"],
                          "high_pct": recomputed["high"],
                          "low_remaining_end": 0, "critical_remaining_end": 0, "high_remaining_end": 2})
        grid = _grid_by_pct(pre)
        crit, high, low = grid[by_role["critical"]], grid[by_role["high"]], grid[by_role["low"]]
        self.assertEqual((crit["remaining_end"], high["remaining_end"], low["remaining_end"]), (0, 2, 0))
        self.assertTrue(crit["require_empty_conservation_ok"] and low["require_empty_conservation_ok"])
        self.assertTrue(high["ledger_ok"] and not high["require_empty_conservation_ok"])
        self.assertGreater(high["remaining_end"], 0)
        self.assertEqual(high["pct"], min(g["pct"] for g in pre["grid"]
                                          if g["pct"] > crit["pct"] and g["remaining_end"] > 0))
        self.assertEqual(crit["pct"], max(g["pct"] for g in pre["grid"] if _cleared(g)))

    def test_prestudy_grid_ledger_volumes_and_hashes_recomputable(self) -> None:
        pre, data = _load(PRE), _load(V2_PREREG)
        profile = pf.profile_from_preregistration(data, repo_root=ROOT, verify_network=True)
        for g in pre["grid"]:
            with self.subTest(pct=g["pct"]):
                expected_vols = {"1": (50 * g["pct"] + 50) // 100, "4": (30 * g["pct"] + 50) // 100}
                self.assertEqual(g["volumes"], expected_vols)
                v = dm.derive_variant_from_volumes(profile, demand_id=f"check_p{g['pct']}", pct=g["pct"],
                                                  volumes={1: expected_vols["1"], 4: expected_vols["4"]},
                                                  repo_root=ROOT)
                self.assertEqual((g["wrapper_sha256"], g["sha256_decoded"]),
                                 (v.sha256_wrapper, v.sha256_decoded))
                exports = g["exports_per_edge"]
                ledger_input = g["entered"] + g["present_start"]
                ledger_output = exports["3"] + g["remaining_end"]
                self.assertEqual(ledger_input, ledger_output)
                self.assertTrue(g["ledger_ok"])
                if g["remaining_end"] == 0:
                    self.assertEqual(exports["1"] + exports["4"], exports["2"])
                    self.assertEqual(exports["2"], exports["3"])
                    self.assertTrue(g["require_empty_conservation_ok"])
                if g["remaining_end"] > 0:
                    self.assertFalse(g["require_empty_conservation_ok"])
                    self.assertIsNotNone(g["last_exit_tick"])
                    self.assertLessEqual(g["last_exit_tick"], 1801)
                self.assertEqual(g["status"], "valid")

    def test_high_end_policy_consistent_with_prestudy_truncation(self) -> None:
        data = _load(V2_PREREG)
        high = next(d for d in data["demands"] if d["role"] == "high")
        pre_high = _grid_by_pct(_load(PRE))[high["pct"]]
        self.assertGreater(pre_high["remaining_end"], 0)
        self.assertEqual(high["end_policy"], "truncate_with_open_ledger")
        self.assertIs(high["primary"], False)
        self.assertEqual(high["prestudy"]["remaining_end"], pre_high["remaining_end"])
        self.assertEqual(high["prestudy"]["last_exit_tick"], pre_high["last_exit_tick"])
        self.assertAlmostEqual(high["prestudy"]["mean_vehicles"], pre_high["mean_vehicles"], places=12)

    def test_plan_v2_document_short_and_consistent(self) -> None:
        text = PLAN.read_text(encoding="utf-8")
        self.assertLessEqual(len(text.splitlines()), 80)
        for needle in ("ADR-37", "d_low", "d_critical", "d_high", "preregistration_v2.json",
                       "dev_prestudy_v2.json", "require_empty", "truncate_with_open_ledger",
                       "low=125", "critical=200", "high=225", "v1"):
            self.assertIn(needle, text)


class TestValidateV2Mutations(TestCase):
    def _fresh(self) -> dict:
        return copy.deepcopy(_load(V2_PREREG))

    def test_missing_required_fields_and_version_changes_rejected(self) -> None:
        validate_v2(self._fresh())
        for key in REQUIRED_V2:
            with self.subTest(missing=key):
                data = self._fresh(); data.pop(key)
                with self.assertRaises(ValueError): validate_v2(data)
        for key, value in (("schema_version", 1), ("version", 1), ("schema_version", True),
                           ("status", "running"), ("supersedes", "ramp-merging-cross-engine-v0"),
                           ("adr", "ADR-35"), ("id", "wrong"), ("v1_file", "")):
            with self.subTest(field=key, value=value):
                data = self._fresh(); data[key] = value
                with self.assertRaises(ValueError): validate_v2(data)
        for mutate in (lambda d: d.__setitem__("revision_log", []),
                       lambda d: d["revision_log"][0].pop("date"),
                       lambda d: d["revision_log"][0].__setitem__("source", "")):
            data = self._fresh(); mutate(data)
            with self.assertRaises(ValueError): validate_v2(data)

    def test_demand_and_selection_mutations_rejected(self) -> None:
        for key in REQUIRED_DEMAND:
            with self.subTest(demand_missing=key):
                data = self._fresh(); data["demands"][1].pop(key)
                with self.assertRaises(ValueError): validate_v2(data)
        mutations = [
            lambda d: d["demands"].pop(),
            lambda d: d["demands"][0].__setitem__("end_policy", "truncate_with_open_ledger"),
            lambda d: d["demands"][2].__setitem__("end_policy", "require_empty"),
            lambda d: d["demands"][2].__setitem__("primary", True),
            lambda d: d["demands"][0].__setitem__("primary", False),
            lambda d: d["demands"][0].__setitem__("max_s", 180.0),
            lambda d: d["demands"][0].__setitem__("max_ticks", 1800),
            lambda d: d["demands"][0]["volumes"].__setitem__("1", 64),
            lambda d: d["demands"][0].__setitem__("wrapper_sha256", "bad"),
            lambda d: d["demands"][1].__setitem__("pct", -1),
            lambda d: d["timing"].__setitem__("max_sim_time_s", 180.0),
            lambda d: d["timing"].__setitem__("windows_ticks", [[2, 301]]),
            lambda d: d.__setitem__("scenario_selection", {}),
            lambda d: d["scenario_selection"].pop("isolation"),
            lambda d: d["scenario_selection"]["isolation"].__setitem__("formal_results_used", True),
            lambda d: d["scenario_selection"]["isolation"].__setitem__("java_results_read", True),
            lambda d: d["scenario_selection"]["isolation"].__setitem__("rust_only", False),
            lambda d: d["scenario_selection"]["fixed_grid_pcts"].clear(),
            lambda d: d["scenario_selection"]["rules"].pop("ledger_ok"),
            lambda d: d["scenario_selection"]["result"].__setitem__("critical_pct", 199),
            lambda d: d["demand_scaling"].__setitem__("formula", "x"),
            lambda d: d["runs"].__setitem__("cells", 8),
            lambda d: d["runs"]["rust"]["reproducibility_check"].__setitem__("cell", ["d_low", "fixed-108"]),
            lambda d: d["runs"]["java"].__setitem__("repeat_labels", ["r1"]),
            lambda d: d["metrics"].pop("three_tier"),
            lambda d: d["metrics"]["primary"].__setitem__("definition", "x"),
            lambda d: d["metrics"]["three_tier"].__setitem__("primary", []),
        ]
        for idx, mutate in enumerate(mutations):
            with self.subTest(mutation=idx):
                data = self._fresh(); mutate(data)
                with self.assertRaises(ValueError): validate_v2(data)

    def test_gate_decision_and_known_difference_mutations_rejected(self) -> None:
        for gid in REQUIRED_GATES:
            with self.subTest(gate=gid):
                data = self._fresh()
                data["validity_gates"] = [g for g in data["validity_gates"] if g["id"] != gid]
                with self.assertRaises(ValueError): validate_v2(data)
        mutations = [
            lambda d: next(g for g in d["validity_gates"] if g["id"] == "G4_conservation_clearance")
            .__setitem__("rule", "remaining=0"),
            lambda d: next(g for g in d["validity_gates"] if g["id"] == "G7_rust_determinism")
            .__setitem__("rule", "default seed rerun"),
            lambda d: d["decision_rules"].__setitem__("invalid_first", False),
            lambda d: d["decision_rules"].__setitem__("primary_demands", ["d_low"]),
            lambda d: d["decision_rules"].__setitem__("auxiliary_demands", []),
            lambda d: d["decision_rules"].__setitem__("gate_scope_summary", ""),
            lambda d: d["decision_rules"].__setitem__("runtime_immutability", ""),
            lambda d: d["decision_rules"]["overall_verdict_order"].pop(),
            lambda d: d["decision_rules"]["overall_verdict_order"][4].__setitem__("verdict", "partial"),
            lambda d: d.__setitem__("known_cross_engine_differences", []),
            lambda d: d["known_cross_engine_differences"][0].pop("detail"),
        ]
        for idx, mutate in enumerate(mutations):
            with self.subTest(mutation=idx):
                data = self._fresh(); mutate(data)
                with self.assertRaises(ValueError): validate_v2(data)
