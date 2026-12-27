"""ramp_merging 预注册 v4（Java 独立重复 9→49）与样本量/λ 预研校验测试（T-1148）。"""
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
from benchmarks.experiments import profile as pf  # noqa: E402
__all__ = ["validate_v4"]
BASE = ROOT / "benchmarks/model_validation/ramp_cross_engine"
V2_PREREG = BASE / "preregistration_v2.json"
V3_PREREG = BASE / "preregistration_v3.json"
V4_PREREG = BASE / "preregistration_v4.json"
PRE_V4 = BASE / "dev_prestudy_v4.json"
PLAN_V4 = BASE / "RAMP_CROSS_ENGINE_PLAN_V4.md"
N_JAVA = 49
T = 240.1
TICKS = 2401
WINDOWS = [[2, 301], [302, 601], [602, 901], [902, 1201], [1202, 1501], [1502, 1801], [1802, 2101], [2102, 2401]]
V3_NORM_SHA256 = "0379e4bf40b669575e9c14ea3359ad3dd6fde514dce95874656731e11a5889b7"
V3_CANON_SHA256 = "7a7d564a25bf42fd645f6ff96b574fbe7693e89203f368fc3833af4cee2a77ba"
V4_NORM_SHA256 = "71405fb1b7ccd18d394257e5aea5627b7b1402ce37e4dc425934e2897aa7ba4e"
V4_CANON_SHA256 = "b6c318dfd8dee6ed5129a45619e5d2f450540b2138df1fc057526ba65b041c9e"
V4_REQUIRED = ("schema_version", "id", "version", "status", "supersedes", "v1_file", "v2_file", "v3_file",
               "plan_doc", "adr", "revision_log", "network", "timing", "timing_revision", "sampling_revision",
               "demands", "scenario_selection", "demand_scaling", "arms", "runs", "metrics",
               "validity_gates", "decision_rules", "known_cross_engine_differences")
REQUIRED_GATES = {f"G{i}_{s}" for i, s in (
    (1, "inputs"), (2, "completeness"), (3, "timing_reset"), (4, "conservation_clearance"),
    (5, "control_observable"), (6, "metrics_available"), (7, "rust_determinism"),
    (8, "preregistration_frozen"))}
VERDICTS = {"invalid", "conflict", "supported", "partial", "inconclusive"}
HEX64 = re.compile(r"^[0-9a-f]{64}$")


def _need(obj: object, key: str, label: str) -> object:
    if not isinstance(obj, dict):
        raise ValueError(f"{label} 必须为对象")
    if key not in obj:
        raise ValueError(f"{label} 缺少必需字段 {key}")
    return obj[key]


def _text(obj: dict, key: str, label: str) -> str:
    value = _need(obj, key, label)
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"{label}.{key} 必须为非空字符串")
    return value


def _is_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _norm_sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes().replace(b"\r\n", b"\n")).hexdigest()


def _canon_sha(data: object) -> str:
    return hashlib.sha256(json.dumps(data, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")).hexdigest()


def validate_v4(data: dict) -> None:
    """校验预注册 v4 的版本、采样量修订、冻结沿用项、门禁与判定必需字段。"""
    if not isinstance(data, dict):
        raise ValueError("预注册 v4 必须为对象")
    for key in V4_REQUIRED:
        if key not in data:
            raise ValueError(f"预注册 v4 缺少必需字段 {key}")
    if data["schema_version"] != 4 or not _is_int(data["schema_version"]):
        raise ValueError("schema_version 必须为 4")
    if data["version"] != 4 or not _is_int(data["version"]):
        raise ValueError("version 必须为 4")
    if _text(data, "id", "v4") != "ramp-merging-cross-engine-v4":
        raise ValueError("id 必须为 ramp-merging-cross-engine-v4")
    if _text(data, "status", "v4") != "preregistered-not-run":
        raise ValueError("status 必须为 preregistered-not-run")
    if _text(data, "supersedes", "v4") != "ramp-merging-cross-engine-v3":
        raise ValueError("supersedes 必须为 ramp-merging-cross-engine-v3")
    if (ROOT / _text(data, "v3_file", "v4")).resolve() != V3_PREREG.resolve():
        raise ValueError("v3_file 必须指向 preregistration_v3.json")
    if (ROOT / _text(data, "plan_doc", "v4")).resolve() != PLAN_V4.resolve():
        raise ValueError("plan_doc 必须指向 RAMP_CROSS_ENGINE_PLAN_V4.md")
    if _text(data, "adr", "v4") != "ADR-39":
        raise ValueError("adr 必须为 ADR-39")
    log = _need(data, "revision_log", "v4")
    if not isinstance(log, list) or not log:
        raise ValueError("revision_log 必须为非空列表")
    for idx, item in enumerate(log):
        for key in ("date", "source", "note"):
            _text(item, key, f"revision_log[{idx}]")
    if "ADR-39" not in log[-1]["source"]:
        raise ValueError("revision_log 最后一条必须记录 v4 / ADR-39 修订")
    timing = _need(data, "timing", "v4")
    if not isinstance(timing, dict) or not math.isclose(float(timing.get("max_sim_time_s", 0)), T, abs_tol=1e-9):
        raise ValueError("timing.max_sim_time_s 必须保持 240.1")
    if timing.get("total_ticks") != TICKS or timing.get("window_count") != 8 or timing.get("windows_ticks") != WINDOWS:
        raise ValueError("timing.total_ticks/window_count/windows_ticks 必须保持 2401/8 窗")
    demands = _need(data, "demands", "v4")
    if not isinstance(demands, list) or len(demands) != 3:
        raise ValueError("demands 必须为 3 个场景")
    for idx, d in enumerate(demands):
        if not isinstance(d, dict) or not math.isclose(float(d.get("max_s", 0)), T, abs_tol=1e-9) or d.get("max_ticks") != TICKS:
            raise ValueError(f"demands[{idx}] 必须保持 max_s=240.1 / max_ticks=2401")
    rev = _need(data, "sampling_revision", "v4")
    if not isinstance(rev, dict):
        raise ValueError("sampling_revision 必须为对象")
    if rev.get("from") != "ramp-merging-cross-engine-v3":
        raise ValueError("sampling_revision.from 必须为 v3")
    if rev.get("v3_formal_results_viewed") is not True or rev.get("demand_selection_reselected") is not False:
        raise ValueError("sampling_revision 必须声明已查看 v3 结果且不重选需求")
    for key in ("reason", "change_scope", "frozen_from_v3", "disclosure", "sample_size_summary", "lambda_alignment", "run_budget"):
        _text(rev, key, "sampling_revision")
    if "49" not in rev["change_scope"] or "468" not in rev["change_scope"]:
        raise ValueError("sampling_revision.change_scope 必须说明 49 重复与 468 计划运行")
    if (ROOT / _text(rev, "sample_size_prestudy_file", "sampling_revision")).resolve() != PRE_V4.resolve():
        raise ValueError("sampling_revision.sample_size_prestudy_file 必须指向 dev_prestudy_v4.json")
    runs = _need(data, "runs", "v4")
    if not isinstance(runs, dict) or runs.get("cells") != 9:
        raise ValueError("runs.cells 必须保持 9")
    java = _need(runs, "java", "runs")
    expected_labels = [f"r{i}" for i in range(1, N_JAVA + 1)]
    if java.get("repeat_labels") != expected_labels or java.get("n_per_cell") != N_JAVA:
        raise ValueError("runs.java 必须为 r1..r49 且 n_per_cell=49")
    if runs.get("total_planned_runs") != 27 + 3 * 3 * N_JAVA:
        raise ValueError("runs.total_planned_runs 必须为 468")
    if "Java 49" not in str(runs.get("failure_rerun_policy")) or "n=49" not in str(runs.get("failure_rerun_policy")):
        raise ValueError("failure_rerun_policy 必须同步 Java 49 与 n=49")
    rust = _need(runs, "rust", "runs")
    repro = _need(rust, "reproducibility_check", "runs.rust")
    if repro.get("cell") != ["d_critical", "fixed-108"] or repro.get("seed") != "default":
        raise ValueError("G7 复跑必须保持 d_critical × fixed-108 × default")
    gates = _need(data, "validity_gates", "v4")
    if not isinstance(gates, list):
        raise ValueError("validity_gates 必须为列表")
    gate_map = {}
    for idx, gate in enumerate(gates):
        for key in ("id", "scope", "rule"):
            _text(gate, key, f"validity_gates[{idx}]")
        gate_map[gate["id"]] = gate["rule"]
    if not REQUIRED_GATES <= set(gate_map):
        raise ValueError("validity_gates 缺少 G1–G8 必需门禁")
    if "Java 49" not in gate_map["G2_completeness"] or "r1..r49" not in gate_map["G2_completeness"]:
        raise ValueError("G2 必须冻结 Java 49 次（r1..r49）")
    if "2401" not in gate_map["G3_timing_reset"] or "2401" not in gate_map["G4_conservation_clearance"]:
        raise ValueError("G3/G4 必须保持 2401 ticks")
    if "preregistration_v4.json" not in gate_map["G8_preregistration_frozen"]:
        raise ValueError("G8 必须冻结 preregistration_v4.json")
    rules = _need(data, "decision_rules", "v4")
    if not isinstance(rules, dict) or rules.get("invalid_first") is not True:
        raise ValueError("decision_rules 必须 invalid_first=true")
    if "preregistration_v4.json" not in _text(rules, "runtime_immutability", "decision_rules"):
        raise ValueError("runtime_immutability 必须指向 preregistration_v4.json")
    order = _need(rules, "overall_verdict_order", "decision_rules")
    if not isinstance(order, list) or len(order) != 5 or {item.get("verdict") for item in order} != VERDICTS:
        raise ValueError("overall_verdict_order 必须穷尽五类判定")
    known = _need(data, "known_cross_engine_differences", "v4")
    if not isinstance(known, list) or "v3_108_90_unresolved" not in {item.get("id") for item in known if isinstance(item, dict)}:
        raise ValueError("known_cross_engine_differences 必须记录 v3 (108,90) unresolved 与 v4 处理")
    oos = _need(data, "out_of_scope", "v4")
    if not isinstance(oos, list) or not any("preregistration_v4.json after formal run" in str(x) for x in oos):
        raise ValueError("out_of_scope 必须包含 v4 运行时不可修改")
    if any("preregistration_v3.json after formal run" in str(x) for x in oos):
        raise ValueError("out_of_scope 不得残留 v3 运行时不可修改")


_ARM_SPEED = {"fixed-108": 20.0, "fixed-90": 15.0, "fixed-60": 10.0}
_ARM_BASE = {"fixed-108": 5.0, "fixed-90": 6.0, "fixed-60": 7.0}
_SEED_OFF = {"default": 0.0, "7": 0.1, "17": 0.2}
_V4_BASE = {"d_low": ({"1": 59, "2": 89, "3": 89, "4": 30}, 89, 0),
            "d_critical": ({"1": 94, "2": 152, "3": 152, "4": 58}, 152, 0),
            "d_high": ({"1": 105, "2": 169, "3": 167, "4": 64}, 169, 2)}


def _jitter(label: str) -> float:
    i = int(str(label)[1:])
    return ((i * 17) % 13 - 6) * 0.02


def _v4_result(did: str, arm_id: str, engine: str, label: str, over: dict | None = None) -> dict:
    counts, entered, remaining = _V4_BASE[did]
    if over:
        counts = over.get("counts", counts); entered = over.get("entered", entered); remaining = over.get("remaining", remaining)
    exits = counts.get("3", 0); present_start = over.get("present_start", 0) if over else 0
    present_end = over.get("present_end", remaining) if over else remaining
    base = _ARM_BASE[arm_id] + (_SEED_OFF.get(label, 0.0) if engine == "rust" else _jitter(label)); zone = _ARM_SPEED[arm_id]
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


def _v4_runs(profile: pf.ExperimentProfile, data: dict, overrides: dict | None = None) -> list[dict]:
    runs = []
    demands = {d["id"]: d for d in data["demands"]}
    for did, demand in demands.items():
        for arm in profile.arms:
            for seed in profile.runs.rust_seeds:
                runs.append({"cell": (did, arm.id), "engine": "rust", "seed": seed, "repeat": None, "status": "valid",
                             "run_id": f"rust-{did}-{arm.id}-{seed}", "engine_sha256": "e" * 64,
                             "net_wrapper_sha256": demand["wrapper_sha256"], "net_decoded_sha256": demand["sha256_decoded"],
                             "metrics_result": _v4_result(did, arm.id, "rust", seed, (overrides or {}).get(did))})
            for rep in profile.runs.java_repeats:
                runs.append({"cell": (did, arm.id), "engine": "java", "seed": None, "repeat": rep, "status": "valid",
                             "run_id": f"java-{did}-{arm.id}-{rep}", "engine_sha256": "f" * 64,
                             "net_wrapper_sha256": demand["wrapper_sha256"], "net_decoded_sha256": demand["sha256_decoded"],
                             "metrics_result": _v4_result(did, arm.id, "java", rep, (overrides or {}).get(did))})
    cell = profile.runs.reproducibility.get("cell", ["d_critical", "fixed-108"]); seed = profile.runs.reproducibility.get("seed", "default")
    did, arm_id = cell[0], cell[1]; demand = demands[did]
    runs.append({"cell": (did, arm_id), "engine": "rust", "seed": seed, "repeat": None, "status": "valid", "rerun": True,
                 "run_id": f"rust-{did}-{arm_id}-{seed}-repro", "engine_sha256": "e" * 64,
                 "net_wrapper_sha256": demand["wrapper_sha256"], "net_decoded_sha256": demand["sha256_decoded"],
                 "metrics_result": _v4_result(did, arm_id, "rust", seed, (overrides or {}).get(did))})
    return runs


def _profile_from_v4() -> pf.ExperimentProfile:
    return pf.profile_from_preregistration(json.loads(V4_PREREG.read_text(encoding="utf-8")), repo_root=ROOT)


class TestV4PreRegistration(TestCase):
    def test_v4_prereg_validates_and_is_frozen(self) -> None:
        data = json.loads(V4_PREREG.read_text(encoding="utf-8"))
        validate_v4(data)
        self.assertEqual(_norm_sha(V4_PREREG), V4_NORM_SHA256)
        self.assertEqual(_canon_sha(data), V4_CANON_SHA256)
        tampered = copy.deepcopy(data); tampered["runs"]["java"]["repeat_labels"] = tampered["runs"]["java"]["repeat_labels"][:9]
        self.assertNotEqual(_canon_sha(tampered), V4_CANON_SHA256)
        raw = V4_PREREG.read_bytes(); self.assertNotEqual(hashlib.sha256(raw.replace(b'"r49"', b'"r9"', 1)).hexdigest(), V4_NORM_SHA256)
        # v3 文件未被 v4 修订改动
        self.assertEqual(_norm_sha(V3_PREREG), V3_NORM_SHA256)
        self.assertEqual(_canon_sha(json.loads(V3_PREREG.read_text(encoding="utf-8"))), V3_CANON_SHA256)
        v3 = json.loads(V3_PREREG.read_text(encoding="utf-8"))
        for key in ("network", "timing", "demands", "demand_scaling", "arms", "metrics", "scenario_selection", "timing_revision"):
            self.assertEqual(v3[key], data[key], key)
        self.assertEqual({k: v for k, v in v3["decision_rules"].items() if k != "runtime_immutability"},
                         {k: v for k, v in data["decision_rules"].items() if k != "runtime_immutability"})
        profile = _profile_from_v4()
        self.assertEqual((profile.timing.max_sim_time_s, profile.timing.total_ticks, profile.timing.window_count), (T, TICKS, 8))
        self.assertEqual(profile.runs.java_repeats, tuple(f"r{i}" for i in range(1, N_JAVA + 1)))
        self.assertEqual((profile.runs.rust_seeds, profile.runs.cells), (("default", "7", "17"), 9))
        self.assertEqual((profile.runs.reproducibility["cell"], profile.runs.reproducibility["seed"]), (["d_critical", "fixed-108"], "default"))
        self.assertEqual(next(d for d in profile.demands if d["id"] == "d_low")["volumes"], {"1": 63, "4": 38})

    def test_plan_v4_document_short_and_consistent(self) -> None:
        self.assertTrue(PLAN_V4.is_file())
        text = PLAN_V4.read_text(encoding="utf-8")
        self.assertLessEqual(len(text.splitlines()), 80)
        for needle in ("ADR-39", "d_low", "d_critical", "d_high", "preregistration_v4.json", "preregistration_v3.json",
                       "RAMP_CROSS_ENGINE_PLAN_V3.md", "dev_prestudy_v4.json", "240.1", "2401", "49", "partial"):
            self.assertIn(needle, text)

    def test_prestudy_v4_sample_size_and_lambda(self) -> None:
        pre = json.loads(PRE_V4.read_text(encoding="utf-8"))
        self.assertEqual((pre["status"], pre["v3_formal_results_viewed"], pre["v3_results_used_for_design"]), ("complete", True, True))
        self.assertEqual(pre["selected_java_repeats"], N_JAVA)
        self.assertEqual(pre["protocol"]["candidate_n"], [36, 49, 64])
        analysis = pre["sample_size_analysis"]
        self.assertEqual(set(analysis), {"d_low", "d_critical", "d_high"})
        for did, row in analysis.items():
            with self.subTest(demand=did):
                d, sa, sb = row["diff_108_minus_90"], row["sd_fixed_108"], row["sd_fixed_90"]
                self.assertAlmostEqual(d, row["mean_fixed_108"] - row["mean_fixed_90"], places=5)
                for n in ("36", "49", "64"):
                    z = abs(d) / math.sqrt(sa * sa / int(n) + sb * sb / int(n))
                    self.assertAlmostEqual(row["predicted_abs_z"][n], z, places=2)
                self.assertGreater(row["predicted_abs_z"]["49"], 2.0)
        # 选择规则：49 使三需求均 >2.0；36 时 d_high 未达
        self.assertGreater(analysis["d_critical"]["predicted_abs_z"]["36"], 2.0)
        self.assertLess(analysis["d_high"]["predicted_abs_z"]["36"], 2.0)
        self.assertTrue(all(row["predicted_abs_z"]["49"] > 2.0 for row in analysis.values()))
        self.assertIn("49", pre["selected_reason"])
        lam = pre["lambda_alignment_prestudy"]
        self.assertEqual((lam["runs"], lam["identical"], lam["all_identical"]), (27, 27, True))
        self.assertIn("27/27", lam["conclusion"])


class TestV4Generalization(TestCase):
    def test_default_profile_is_v4_and_aliases_kept(self) -> None:
        self.assertEqual(cli.DEFAULT_PROFILE, "ramp_merging-v4")
        self.assertTrue(cli.PREREGISTRATION_REL.endswith("preregistration_v4.json"))
        for arg in ("ramp_merging-v4", "ramp_merging", "v4"):
            profile, data, path = cli._load_preregistration(arg, ROOT)
            self.assertEqual((path.resolve(), data["version"], profile.timing.max_sim_time_s, len(profile.runs.java_repeats)), (V4_PREREG.resolve(), 4, T, N_JAVA))
        for arg, expected, version, timing in (("v3", V3_PREREG, 3, T), ("v2", V2_PREREG, 2, 180.1)):
            profile, data, path = cli._load_preregistration(arg, ROOT)
            self.assertEqual((path.resolve(), data["version"], profile.timing.max_sim_time_s), (expected.resolve(), version, timing))
        tasks = cli.build_formal_tasks(_profile_from_v4())
        self.assertEqual(len(tasks), 469)
        self.assertEqual((sum(t["engine"] == "rust" and not t["rerun"] for t in tasks), sum(t["engine"] == "java" for t in tasks),
                          sum(bool(t["rerun"]) for t in tasks)), (27, 441, 1))
        self.assertEqual({t["repeat"] for t in tasks if t["engine"] == "java"}, {f"r{i}" for i in range(1, N_JAVA + 1)})
        self.assertEqual(next(t for t in tasks if t["rerun"])["task_id"], "rust__d_critical__fixed-108__seed-default__repro")

    def test_v4_synthetic_matrix_gates_and_tamper(self) -> None:
        data = json.loads(V4_PREREG.read_text(encoding="utf-8")); profile = _profile_from_v4(); fp = {"preregistration_sha256": _canon_sha(data)}
        runs = _v4_runs(profile, data)
        self.assertEqual(len(runs), 469)
        res = an.analyze_matrix(runs, profile, preregistration=data, fingerprints=fp)
        for gid in ("G1", "G2", "G3", "G4", "G5", "G6", "G7", "G8"):
            self.assertTrue(res["gates"]["gates"][gid]["ok"], f"{gid}: {res['gates']['gates'][gid]['failures']}")
        self.assertEqual(res["D_valid"], ["d_low", "d_critical", "d_high"]); self.assertEqual(res["verdict"]["verdict"], "supported")
        # 缺一个 Java 重复 ⇒ G2 失败
        missing = [r for r in runs if not (r["engine"] == "java" and r["repeat"] == "r49" and r["cell"] == ("d_low", "fixed-108"))]
        r2 = an.evaluate_gates(missing, profile, preregistration=data, fingerprints=fp)
        self.assertFalse(r2["gates"]["G2"]["ok"]); self.assertTrue(r2["overall_invalid"])
        # d_critical 期末未清空 ⇒ G4 失败且主需求 invalid
        blocked = _v4_runs(profile, data, {"d_critical": {"counts": {"1": 94, "2": 149, "3": 147, "4": 57}, "entered": 152, "remaining": 5}})
        r3 = an.evaluate_gates(blocked, profile, preregistration=data, fingerprints=fp)
        self.assertFalse(r3["gates"]["G4"]["ok"]); self.assertTrue(r3["overall_invalid"])
        # G8 篡改 v4 冻结字段即失败
        tampers = (lambda d: d["demands"][0].__setitem__("max_s", 180.1), lambda d: d["demands"][0].__setitem__("max_ticks", 1801),
                   lambda d: d["timing"].__setitem__("total_ticks", 1801), lambda d: d["demands"][0].__setitem__("pct", 126),
                   lambda d: d["demands"][0].__setitem__("end_policy", "truncate_with_open_ledger"),
                   lambda d: d["demands"][1].__setitem__("wrapper_sha256", "0" * 64),
                   lambda d: d["arms"][0].__setitem__("id", "renamed"),
                   lambda d: d["revision_log"][0].__setitem__("note", "tampered"))
        for idx, mut in enumerate(tampers):
            tampered = copy.deepcopy(data); mut(tampered)
            self.assertFalse(an.evaluate_gates(runs, profile, preregistration=tampered)["gates"]["G8"]["ok"], f"tamper-{idx}")

    def test_prereg_anchors_cover_v1_to_v4_and_reject_tampered_copy(self) -> None:
        from tempfile import TemporaryDirectory
        from benchmarks.experiments import preregistration as preg
        expected = {
            "ramp-merging-cross-engine-v1": "preregistration.json",
            "ramp-merging-cross-engine-v2": "preregistration_v2.json",
            "ramp-merging-cross-engine-v3": "preregistration_v3.json",
            "ramp-merging-cross-engine-v4": "preregistration_v4.json",
        }
        self.assertEqual(set(preg.PREREG_ANCHORS), set(expected))
        for prereg_id, filename in expected.items():
            data = json.loads((BASE / filename).read_text(encoding="utf-8"))
            preg.verify_prereg_anchor(data)
            self.assertEqual(pf.canonical_sha256(data), preg.PREREG_ANCHORS[prereg_id])
        tampered = json.loads(V4_PREREG.read_text(encoding="utf-8"))
        tampered["revision_log"][0]["note"] = "tampered"
        with self.assertRaises(pf.ProfileError):
            preg.verify_prereg_anchor(tampered)
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "preregistration_v4.json"
            path.write_text(json.dumps(tampered, ensure_ascii=False), encoding="utf-8")
            with self.assertRaises(pf.ProfileError):
                cli._load_preregistration(str(path), ROOT)
