"""通用实验 profile、指标契约与需求变体契约测试（T-1140）。"""
from __future__ import annotations
import base64, json, sys, types
from dataclasses import replace
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch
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
__all__ = []
PREREG = ROOT / "benchmarks/model_validation/ramp_cross_engine/preregistration.json"
V2_PREREG = ROOT / "benchmarks/model_validation/ramp_cross_engine/preregistration_v2.json"
CANONICAL = ROOT / "networks/ramp_merging_into_the_road_network.xml"
WINDOWS = ((2, 301), (302, 601), (602, 901), (902, 1201), (1202, 1501), (1502, 1801))
def _prereg() -> dict:
    return json.loads(PREREG.read_text(encoding="utf-8"))
def _with_demands(profile: pf.ExperimentProfile, *demands: dict) -> pf.ExperimentProfile:
    return replace(profile, demands=tuple(demands))
def _with_canonical(profile: pf.ExperimentProfile, path: Path) -> pf.ExperimentProfile:
    raw = path.read_bytes(); decoded = dm.decode_network_bytes(raw)
    net = replace(profile.network, canonical_path=str(path), bytes=len(raw),
                  sha256_wrapper=dm.sha256_hex(raw),
                  sha256_decoded=dm.sha256_hex(decoded.encode("utf-8")), entry_roads=(1, 4))
    return replace(profile, network=net)
class TestLoadProfile(TestCase):
    def test_load_ramp_merging_matches_v1_preregistration(self) -> None:
        raw = _prereg(); p = pf.load_profile("ramp_merging", preregistration_path=PREREG)
        self.assertEqual(
            (p.network.network_id, p.network.canonical_path, p.network.bytes,
             p.network.sha256_wrapper, p.network.sha256_decoded, p.network.entry_roads,
             p.network.exit_road, p.network.observe_edges, p.network.rsu_id,
             p.network.rsu_radius_m, p.network.vsl_zone.whole_roads, p.network.vsl_zone.upstream),
            ("ramp_merging", raw["network"]["canonical_path"], raw["network"]["bytes"],
             raw["network"]["sha256_file"], raw["network"]["sha256_decoded_xml"], (1, 4),
             3, (1, 2, 3, 4), "RSU_1", 500.0, (2,), ((1, 50.64), (4, 50.38))),
        )
        self.assertEqual(
            [(d.road, d.start_s, d.end_s, d.volume, d.target_road) for d in p.network.demand_inputs],
            [(1, 0, 100, 50, 3), (4, 0, 100, 30, 3)],
        )
        t = p.timing
        self.assertEqual(
            (t.tick_s, t.activation_tick, t.control_start_s, t.max_sim_time_s, t.total_ticks,
             t.preheat_s, t.window_s, t.window_count, t.observation_start_tick,
             t.observation_end_tick, t.windows_ticks),
            (0.1, 1, 0.1, 180.1, 1801, 0.0, 30.0, 6, 2, 1801, WINDOWS),
        )
        self.assertEqual(
            [(a.id, a.limit_kmh, a.reference) for a in p.arms],
            [("fixed-108", 108.0, True), ("fixed-90", 90.0, False), ("fixed-60", 60.0, False)],
        )
        self.assertEqual([d["id"] for d in p.demands], ["d100", "d75", "d125"])
        self.assertEqual((p.runs.rust_seeds, p.runs.demand_seed, p.runs.java_repeats, p.runs.cells),
                         (("default", "7", "17"), "default", tuple(f"r{i}" for i in range(1, 10)), 9))
        self.assertIn("cell", p.runs.reproducibility)
        self.assertEqual((p.sample_dt, p.stop_threshold_ms, p.connector_filter,
                          p.demand_scaling_formula, p.censoring),
                         (0.1, 0.1, "isTransfer == true", raw["demand_scaling"]["formula"], None))
    def test_load_profile_rejects_highm_unknown_and_io_errors(self) -> None:
        for bad_id, needle in (("highM", "不迁移"), ("HIGHM", "不迁移"), ("other", "schema")):
            with self.subTest(bad_id=bad_id), self.assertRaises(pf.ProfileError) as ctx:
                pf.load_profile(bad_id)
            self.assertIn(needle, str(ctx.exception))
        for bad_id in ("", "   ", 123):
            with self.subTest(bad_id=bad_id), self.assertRaises(pf.ProfileError):
                pf.load_profile(bad_id)  # type: ignore[arg-type]
        with TemporaryDirectory() as tmp:
            directory = Path(tmp); copy_path = directory / "prereg.json"
            copy_path.write_text(json.dumps(_prereg()), encoding="utf-8")
            self.assertEqual(pf.load_profile("ramp_merging", repo_root=ROOT,
                                             preregistration_path=copy_path).runs.cells, 9)
            for path in (directory / "missing.json", directory / "bad.json"):
                if path.name == "bad.json":
                    path.write_text("{not json", encoding="utf-8")
                with self.assertRaises(pf.ProfileError):
                    pf.load_profile("ramp_merging", repo_root=ROOT, preregistration_path=path)
    def test_load_profile_rejects_tampered_registered_preregistration(self) -> None:
        """`load_profile` 与 `--profile` 入口同一完整性口径：已登记 id 必须对得上冻结锚点。

        可失败性：去掉 `verify_prereg_anchor` 调用 ⇒ 篡改文件被 schema 正常接受 ⇒ 红。
        """
        data = _prereg()
        self.assertEqual(data["id"], "ramp-merging-cross-engine-v1")
        data["demands"][0]["id"] = "tampered"
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "prereg.json"
            path.write_text(json.dumps(data), encoding="utf-8")
            with self.assertRaisesRegex(pf.ProfileError, "冻结锚点"):
                pf.load_profile("ramp_merging", repo_root=ROOT, preregistration_path=path)
        # 未登记 id 的自定义预注册仍按原有内容哈希规则校验（不误伤）。
        custom = _prereg()
        custom["id"] = "custom-unregistered"
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "prereg.json"
            path.write_text(json.dumps(custom), encoding="utf-8")
            self.assertEqual(
                pf.load_profile("ramp_merging", repo_root=ROOT, preregistration_path=path).runs.cells, 9
            )

    def test_profile_from_prereg_fallbacks_and_observation_overrides(self) -> None:
        data = _prereg()
        self.assertEqual(pf.profile_from_preregistration(data, repo_root=ROOT).network.network_id, data["id"])
        data["network"]["bytes"] = 1
        self.assertEqual(pf.profile_from_preregistration(
            data, repo_root=ROOT, verify_network=False).network.bytes, 1)
        with self.assertRaises(pf.ProfileError):
            pf.profile_from_preregistration(_prereg(), repo_root=ROOT, network_id="")
        with self.assertRaises(pf.ProfileError):
            pf.profile_from_preregistration([], repo_root=ROOT)  # type: ignore[arg-type]
        data = _prereg()
        data["observation"] = {"sample_dt": 0.1, "stop_threshold_ms": 0.2}
        data["metrics"].pop("secondary"); data["censoring"] = {"policy": "truncate"}
        p = pf.profile_from_preregistration(data, repo_root=ROOT)
        self.assertEqual((p.sample_dt, p.stop_threshold_ms, p.connector_filter, p.censoring),
                         (0.1, 0.2, "isTransfer == true", {"policy": "truncate"}))
        data = _prereg(); data.pop("metrics"); data["sample_dt"] = 0.1; data["stop_threshold_ms"] = 0.5
        p2 = pf.profile_from_preregistration(data, repo_root=ROOT)
        self.assertEqual((p2.sample_dt, p2.stop_threshold_ms, p2.connector_filter),
                         (0.1, 0.5, "isTransfer == true"))
        for bad_dt in (0.05, 0.2):
            with self.subTest(sample_dt=bad_dt):
                bad = _prereg(); bad["sample_dt"] = bad_dt
                with self.assertRaises(pf.ProfileError) as ctx:
                    pf.profile_from_preregistration(bad, repo_root=ROOT)
                self.assertIn("sample_dt", str(ctx.exception))
    def test_load_profile_defaults_to_current_v4(self) -> None:
        default = pf.load_profile("ramp_merging")
        self.assertEqual((default.timing.max_sim_time_s, default.timing.total_ticks),
                         (240.1, 2401))
        self.assertEqual([d["id"] for d in default.demands], ["d_low", "d_critical", "d_high"])
        self.assertEqual(default.runs.java_repeats, tuple(f"r{i}" for i in range(1, 50)))
class TestValidation(TestCase):
    def _bad(self, cases: list[tuple[str, object]]) -> None:
        for needle, mutate in cases:
            with self.subTest(needle=needle):
                data = _prereg(); mutate(data)  # type: ignore[operator]
                with self.assertRaises(pf.ProfileError) as ctx:
                    pf.profile_from_preregistration(data, repo_root=ROOT)
                self.assertIn(needle, str(ctx.exception))
    def test_missing_required_dimensions(self) -> None:
        self._bad([
            ("network", lambda d: d.pop("network")),
            ("demand_inputs", lambda d: d["network"].pop("demand_inputs")),
            ("exit_road", lambda d: d["network"].pop("exit_road")),
            ("vsl_zone", lambda d: d["network"].pop("vsl_zone")),
            ("timing", lambda d: d.pop("timing")),
            ("arms", lambda d: d.pop("arms")),
            ("demands", lambda d: d.pop("demands")),
            ("runs", lambda d: d.pop("runs")),
            ("topology", lambda d: d["network"].pop("topology")),
            ("sha256_file", lambda d: d["network"].pop("sha256_file")),
            ("sha256_decoded_xml", lambda d: d["network"].pop("sha256_decoded_xml")),
            ("canonical_path", lambda d: d["network"].pop("canonical_path")),
            ("network.bytes", lambda d: d["network"].pop("bytes")),
            ("network.rsu", lambda d: d["network"].pop("rsu")),
            ("demand_scaling", lambda d: d.pop("demand_scaling")),
        ])
    def test_invalid_network_fields(self) -> None:
        self._bad([
            ("network", lambda d: d.__setitem__("network", [])),
            ("bytes", lambda d: d["network"].__setitem__("bytes", 0)),
            ("sha256_file", lambda d: d["network"].__setitem__("sha256_file", "xyz")),
            ("topology", lambda d: d["network"].__setitem__("topology", "bad")),
            ("routes", lambda d: d["network"]["topology"].__setitem__("routes", [])),
            ("routes[0]", lambda d: d["network"]["topology"]["routes"].__setitem__(0, "bad")),
            ("重复", lambda d: d["network"]["topology"]["routes"].append(
                dict(d["network"]["topology"]["routes"][0]))),
            ("demand_inputs", lambda d: d["network"].__setitem__("demand_inputs", [])),
            ("demand_inputs[0].road", lambda d: d["network"]["demand_inputs"][0].pop("road")),
            ("demand_inputs[0].volume", lambda d: d["network"]["demand_inputs"][0].__setitem__("volume", -1)),
            ("不在", lambda d: d["network"]["demand_inputs"][0].__setitem__("target_road", 9)),
            ("不在", lambda d: d["network"].__setitem__("exit_road", 9)),
            ("同时是入口", lambda d: d["network"].__setitem__("exit_road", 4)),
            ("rsu", lambda d: d["network"].__setitem__("rsu", "bad")),
            ("vsl_zone", lambda d: d["network"].__setitem__("vsl_zone", "bad")),
            ("vsl_zone", lambda d: d["network"]["vsl_zone"].pop("whole_roads")),
            ("控制区不能为空", lambda d: d["network"]["vsl_zone"].update(whole_roads=[], upstream=[])),
        ])
    def test_invalid_timing(self) -> None:
        self._bad([
            ("timing", lambda d: d.__setitem__("timing", [])),
            ("observation_period", lambda d: d["timing"].pop("observation_period")),
            ("end_tick", lambda d: d["timing"]["observation_period"].pop("end_tick")),
            ("windows_ticks", lambda d: d["timing"].__setitem__("windows_ticks", [])),
            ("起点大于终点", lambda d: d["timing"]["windows_ticks"].__setitem__(0, [301, 2])),
            ("不一致", lambda d: d["timing"].__setitem__("total_ticks", 1800)),
            ("activation_tick", lambda d: d["timing"].__setitem__("control_start_s", 0.2)),
            ("不能大于", lambda d: d["timing"]["observation_period"].update(start_tick=1801, end_tick=2)),
            ("超过", lambda d: d["timing"]["observation_period"].__setitem__("end_tick", 1802)),
            ("window_count", lambda d: d["timing"].__setitem__("window_count", 5)),
            ("起止", lambda d: d["timing"]["observation_period"].__setitem__("start_tick", 3)),
            ("起止", lambda d: d["timing"]["windows_ticks"].__setitem__(5, [1502, 1800])),
            ("不连续", lambda d: d["timing"]["windows_ticks"].__setitem__(1, [303, 602])),
            ("长度", lambda d: d["timing"]["windows_ticks"].__setitem__(0, [2, 300])),
        ])
    def test_invalid_arms_demands_runs_and_extras(self) -> None:
        self._bad([
            ("arms", lambda d: d.__setitem__("arms", [])),
            ("arms[0]", lambda d: d["arms"].__setitem__(0, "bad")),
            ("重复", lambda d: d["arms"].append(dict(d["arms"][0]))),
            ("limit_kmh", lambda d: d["arms"][0].__setitem__("limit_kmh", 0)),
            ("demands", lambda d: d.__setitem__("demands", [])),
            ("demands[0]", lambda d: d["demands"].__setitem__(0, "bad")),
            ("缺少 pct", lambda d: d["demands"][0].pop("pct")),
            ("pct", lambda d: d["demands"][0].__setitem__("pct", -1)),
            ("volumes", lambda d: d["demands"][0].__setitem__("volumes", [])),
            ("key", lambda d: d["demands"][0].__setitem__("volumes", {"x": 1})),
            ("非入口", lambda d: d["demands"][0].__setitem__("volumes", {"9": 1})),
            ("非负", lambda d: d["demands"][0].__setitem__("volumes", {"1": True})),
            ("runs", lambda d: d.__setitem__("runs", [])),
            ("runs.rust", lambda d: d["runs"].__setitem__("rust", [])),
            ("重复", lambda d: d["runs"]["rust"].__setitem__("seeds", ["a", "a"])),
            ("reproducibility_check", lambda d: d["runs"]["rust"].pop("reproducibility_check")),
            ("runs.java", lambda d: d["runs"].__setitem__("java", [])),
            ("runs.cells", lambda d: d["runs"].__setitem__("cells", 0)),
            ("不一致", lambda d: d["runs"].__setitem__("cells", 8)),
            ("demand_scaling", lambda d: d.__setitem__("demand_scaling", [])),
            ("demand_scaling.formula", lambda d: d["demand_scaling"].__setitem__("formula", "")),
            ("sample_dt", lambda d: d.__setitem__("sample_dt", 0)),
            ("stop_threshold_ms", lambda d: d.__setitem__("stop_threshold_ms", -1)),
            ("censoring", lambda d: d.__setitem__("censoring", "bad")),
        ])
    def test_network_fingerprint_mismatch(self) -> None:
        self._bad([
            ("不存在", lambda d: d["network"].__setitem__("canonical_path", "networks/missing.xml")),
            ("字节数不一致", lambda d: d["network"].__setitem__("bytes", 1)),
            ("wrapper SHA-256 不一致", lambda d: d["network"].__setitem__("sha256_file", "0" * 64)),
            ("解码 XML SHA-256 不一致", lambda d: d["network"].__setitem__("sha256_decoded_xml", "0" * 64)),
        ])
        with TemporaryDirectory() as tmp:
            bad = Path(tmp) / "bad.bin"; bad.write_bytes(b"!!!!")
            data = _prereg(); data["network"].update(
                canonical_path=str(bad), bytes=4, sha256_file=dm.sha256_hex(b"!!!!"),
                sha256_decoded_xml="0" * 64)
            with self.assertRaises(pf.ProfileError) as ctx:
                pf.profile_from_preregistration(data, repo_root=ROOT)
            self.assertIn("解码失败", str(ctx.exception))
class TestZoneMetricsAndDemand(TestCase):
    def test_vsl_zone_boundaries(self) -> None:
        zone = pf.load_profile("ramp_merging", preregistration_path=PREREG).network.vsl_zone
        for pos in (0.0, 50.0, 100.24, -1.0):
            self.assertTrue(zone.in_zone(2, pos))
        self.assertTrue(zone.in_zone(1, 50.64)); self.assertTrue(zone.in_zone(1, 150.64))
        self.assertFalse(zone.in_zone(1, 50.63)); self.assertTrue(zone.in_zone(4, 50.38))
        self.assertFalse(zone.in_zone(4, 50.37)); self.assertFalse(zone.in_zone(3, 100.0))
    def test_metric_contract_invariants_and_deep_copy(self) -> None:
        contract = pf.metric_contract()
        for mid, item in contract.items():
            self.assertEqual(item["id"], mid)
            self.assertIn(item["category"], pf.METRIC_CATEGORIES)
            self.assertIn(item["direction"], ("lower", "higher", None))
            self.assertTrue(isinstance(item["formula"], str) and item["formula"].strip())
            self.assertIn(item["source"], ("protocol", "rust_internal"))
            self.assertEqual(item["in_verdict"], item["category"] == "primary")
            if item["category"] in ("proxy", "rust_only"): self.assertFalse(item["in_verdict"])
            if item["category"] == "rust_only": self.assertEqual(item["source"], "rust_internal")
        groups = {cat: {k for k, v in contract.items() if v["category"] == cat}
                  for cat in pf.METRIC_CATEGORIES}
        self.assertTrue({"vehicle_injection_count", "vehicle_exit_count", "vehicle_conservation",
                         "mean_vehicles_in_network", "time_weighted_mean_speed_ms",
                         "mean_network_edge_travel_time_s"} <= groups["primary"])
        self.assertTrue({"queue_length", "stop_events", "sampled_lane_changes", "vsl_zone_impact"}
                        <= groups["proxy"])
        self.assertTrue({"entry_wait_deferred", "internal_queue", "lc_start_counts", "vsl_latch"}
                        <= groups["rust_only"])
        contract["queue_length"]["formula"] = "mutated"
        self.assertNotEqual(pf.metric_contract()["queue_length"]["formula"], "mutated")
    def test_derived_metric_row_is_secondary_with_whitelisted_template(self) -> None:
        contract = pf.metric_contract()
        row = contract["zone_mean_speed_ms"]
        self.assertEqual(row["category"], "secondary")
        self.assertFalse(row["in_verdict"])
        self.assertIn(row["derived_from"], contract)
        self.assertIn("11..1234 step 10", pf.contract_formula(row, 1234))
        import re as _re
        self.assertEqual(_re.findall(r"\{([^{}]*)\}", row["formula"]), ["obs_end"], "派生公式只允许 {obs_end} 占位")
        # 非派生行原样返回，不做 format（防止未来公式里的字面花括号被误渲染）。
        plain = contract["queue_length"]
        self.assertEqual(pf.contract_formula(plain, 1234), plain["formula"])

    def test_decode_encode_and_scaled_volume(self) -> None:
        raw = CANONICAL.read_bytes(); decoded = dm.decode_network_bytes(raw)
        self.assertTrue(decoded.startswith("<?xml")); self.assertEqual(dm.encode_network_bytes(decoded), raw)
        wrapped = b"\n".join(raw[i:i + 40] for i in range(0, len(raw), 40)) + b"\r\n "
        self.assertEqual(dm.decode_network_bytes(wrapped), decoded)
        self.assertEqual(dm.decode_network_bytes(decoded.encode("utf-8")), decoded)
        self.assertEqual(dm.sha256_hex(bytearray(b"abc")), dm.sha256_hex(b"abc"))
        for bad in (b"", b"not base64!!", base64.b64encode(b"\xff\xfe"),
                    base64.b64encode(b"hello"), b"<\xff", 123):
            with self.subTest(bad=bad), self.assertRaises(dm.DemandError):
                dm.decode_network_bytes(bad)  # type: ignore[arg-type]
        for bad in ("", None, b"x"):
            with self.subTest(encode=bad), self.assertRaises(dm.DemandError):
                dm.encode_network_bytes(bad)  # type: ignore[arg-type]
        with self.assertRaises(dm.DemandError): dm.sha256_hex("abc")  # type: ignore[arg-type]
        self.assertEqual([dm.scaled_volume(*pair) for pair in ((50, 75), (30, 75), (50, 125), (30, 125),
                                                               (1, 50), (0, 150))],
                         [38, 23, 63, 38, 1, 0])
        for volume, pct in ((-1, 100), (50, -1), (1.5, 100), (50, True)):
            with self.subTest(volume=volume, pct=pct), self.assertRaises(dm.DemandError):
                dm.scaled_volume(volume, pct)  # type: ignore[arg-type]
    def test_replace_car_input_volumes_and_errors(self) -> None:
        decoded = dm.decode_network_bytes(CANONICAL.read_bytes())
        self.assertEqual(dm.replace_car_input_volumes(decoded, {}), decoded)
        changed = dm.replace_car_input_volumes(decoded, {1: 38, 4: 23})
        self.assertIn('volume="38"', changed); self.assertIn('volume="23"', changed)
        self.assertEqual(dm.replace_car_input_volumes(changed, {1: 50, 4: 30}), decoded)
        self.assertEqual(dm.replace_car_input_volumes(decoded, {"1": 50, 4: 30}), decoded)
        xml = '<root><carInputs><carInput roadNo="1" volume="50"/></carInputs></root>'
        self.assertEqual(dm.replace_car_input_volumes(xml, {1: 7}),
                         '<root><carInputs><carInput roadNo="1" volume="7"/></carInputs></root>')
        errors = [
            (decoded, {99: 1}), ('<carInput roadNo="1" volume="1"/><carInput roadNo="1" volume="2"/>', {1: 5}),
            ('<carInput roadNo="1"/>', {1: 5}),
            ('<carInput roadNo="x" volume="5"/><carInput volume="5"/>', {1: 7}),
            (decoded, {"1": 50, 1: 51}), (decoded, {True: 5}), (decoded, {"x": 5}),
            (decoded, {1: -1}), (decoded, {1: True}), (decoded, [("1", 5)]), (123, {1: 5}),
        ]
        for xml_text, vols in errors:
            with self.subTest(xml=xml_text, vols=vols), self.assertRaises(dm.DemandError):
                dm.replace_car_input_volumes(xml_text, vols)  # type: ignore[arg-type]
    def test_derive_demand_variants_and_errors(self) -> None:
        profile = pf.load_profile("ramp_merging", preregistration_path=PREREG); raw = CANONICAL.read_bytes()
        decoded = dm.decode_network_bytes(raw)
        d100 = dm.derive_demand(profile, "d100")
        self.assertEqual((d100.wrapper_bytes, d100.is_canonical, d100.volumes,
                          d100.sha256_wrapper, d100.sha256_decoded),
                         (raw, True, {1: 50, 4: 30}, profile.network.sha256_wrapper,
                          profile.network.sha256_decoded))
        for demand_id, pct, expected in (("d75", 75, {1: 38, 4: 23}), ("d125", 125, {1: 63, 4: 38})):
            with self.subTest(demand=demand_id):
                v = dm.derive_demand(profile, demand_id)
                vxml = dm.decode_network_bytes(v.wrapper_bytes)
                self.assertEqual((v.pct, v.volumes, v.is_canonical), (pct, expected, False))
                self.assertEqual(vxml, dm.replace_car_input_volumes(decoded, expected))
                self.assertEqual(dm.replace_car_input_volumes(vxml, {1: 50, 4: 30}), decoded)
                self.assertEqual((v.sha256_wrapper, v.sha256_decoded),
                                 (dm.sha256_hex(v.wrapper_bytes), dm.sha256_hex(vxml.encode("utf-8"))))
        canonical = dm.derive_variant_from_volumes(profile, demand_id="c100", pct=100, volumes={1: 50, 4: 30})
        subset = dm.derive_variant_from_volumes(profile, demand_id="sub", pct=100, volumes={1: 50})
        custom = dm.derive_variant_from_volumes(profile, demand_id="c80", pct=80, volumes={"1": 40, 4: 24})
        self.assertTrue(canonical.is_canonical and subset.is_canonical)
        self.assertEqual((canonical.wrapper_bytes, custom.volumes), (raw, {1: 40, 4: 24}))
        half = dm.derive_demand(_with_demands(profile, {"id": "half", "pct": 50}), "half")
        orig = _with_demands(profile, {"id": "orig", "pct": 100, "volumes": {"1": 50, "4": 30},
                                       "original_wrapper_bytes": True})
        self.assertEqual((half.volumes, dm.derive_demand(orig, "orig").wrapper_bytes),
                         ({1: 25, 4: 15}, raw))
        bad_calls = [
            lambda: dm.derive_demand(profile, "missing"),
            lambda: dm.derive_demand(_with_demands(profile, {"id": "x", "pct": -1}), "x"),
            lambda: dm.derive_demand(_with_demands(profile, {"id": "x", "pct": 100, "volumes": []}), "x"),
            lambda: dm.derive_demand(_with_demands(profile, {"id": "x", "pct": 100, "volumes": {"9": 1}}), "x"),
            lambda: dm.derive_demand(_with_demands(profile, {"id": "x", "pct": 100, "volumes": {"1": -1}}), "x"),
            lambda: dm.derive_demand(_with_demands(profile, {
                "id": "x", "pct": 100, "volumes": {"1": 60}, "original_wrapper_bytes": True}), "x"),
            lambda: dm.derive_variant_from_volumes(profile, demand_id="", pct=100, volumes={1: 1}),
            lambda: dm.derive_variant_from_volumes(profile, demand_id="x", pct=100, volumes=[]),
            lambda: dm.derive_variant_from_volumes(profile, demand_id="x", pct=100, volumes={}),
            lambda: dm.derive_variant_from_volumes(profile, demand_id="x", pct=100, volumes={9: 1}),
        ]
        for call in bad_calls:
            with self.assertRaises(dm.DemandError): call()
    def test_derive_hashes_and_canonical_failures(self) -> None:
        profile = pf.load_profile("ramp_merging", preregistration_path=PREREG); variant = dm.derive_demand(profile, "d75")
        good = {"id": "d75", "pct": 75, "volumes": {"1": 38, "4": 23}}
        self.assertEqual(dm.derive_demand(_with_demands(profile, good), "d75").volumes, variant.volumes)
        for bad in (dict(good, sha256_wrapper="0" * 64),
                    dict(good, sha256_wrapper=variant.sha256_wrapper, sha256_decoded="0" * 64)):
            with self.assertRaises(dm.DemandError):
                dm.derive_demand(_with_demands(profile, bad), "d75")
        for net in (replace(profile.network, canonical_path="/nonexistent/net.xml"),
                    replace(profile.network, bytes=1),
                    replace(profile.network, sha256_decoded="0" * 64),
                    replace(profile.network, entry_roads=(1, 9))):
            with self.assertRaises(dm.DemandError):
                dm.derive_variant_from_volumes(replace(profile, network=net),
                                               demand_id="x", pct=100, volumes={1: 50})
        with patch.object(dm, "replace_car_input_volumes", side_effect=["x", "changed"]):
            with self.assertRaises(dm.DemandError): dm.derive_demand(profile, "d75")
        with TemporaryDirectory() as tmp:
            bad = Path(tmp) / "bad.bin"; bad.write_bytes(b"!!!!")
            bad_profile = replace(profile, network=replace(
                profile.network, canonical_path=str(bad), bytes=4,
                sha256_wrapper=dm.sha256_hex(b"!!!!"), sha256_decoded="0" * 64))
            with self.assertRaises(dm.DemandError): dm.derive_demand(bad_profile, "d100")
            dup = Path(tmp) / "dup.xml"
            dup.write_text('<root><carInput roadNo="1" volume="50"/><carInput roadNo="1" volume="60"/>'
                           '<carInput roadNo="4" volume="30"/><carInput roadNo="x" volume="1"/>'
                           '<carInput roadNo="2"/></root>', encoding="utf-8")
            with self.assertRaises(dm.DemandError):
                dm.derive_variant_from_volumes(_with_canonical(profile, dup),
                                               demand_id="x", pct=100, volumes={1: 50})
            simple = Path(tmp) / "simple.xml"
            simple.write_text('<root><carInput roadNo="1" volume="50"/><carInput roadNo="4" volume="30"/>'
                              '<carInput roadNo="x" volume="1"/><carInput roadNo="2"/></root>', encoding="utf-8")
            derived = dm.derive_variant_from_volumes(_with_canonical(profile, simple),
                                                     demand_id="s", pct=80, volumes={1: 40})
            self.assertEqual(derived.volumes, {1: 40, 4: 30})
    def test_network_hashes(self) -> None:
        profile = pf.load_profile("ramp_merging", preregistration_path=PREREG)
        expected = {"bytes": profile.network.bytes, "sha256_wrapper": profile.network.sha256_wrapper,
                    "sha256_decoded": profile.network.sha256_decoded}
        self.assertEqual(dm.network_hashes(CANONICAL), expected)
        self.assertEqual(dm.network_hashes(str(CANONICAL)), expected)
        self.assertEqual(dm.network_hashes(profile), expected)
        self.assertEqual(dm.network_hashes(profile.network), expected)
        for bad in (ROOT / "networks/missing.xml", 123):
            with self.subTest(bad=bad), self.assertRaises(dm.DemandError):
                dm.network_hashes(bad)  # type: ignore[arg-type]
        with TemporaryDirectory() as tmp:
            bad_file = Path(tmp) / "bad.bin"; bad_file.write_bytes(b"!!!!")
            with self.assertRaises(dm.DemandError): dm.network_hashes(bad_file)
class TestV2PreRegValidation(TestCase):
    def test_v2_derivation_matches_recorded_hashes_and_custom_id_stays_open(self) -> None:
        profile = pf.load_profile("ramp_merging", repo_root=ROOT, preregistration_path=V2_PREREG)
        data = json.loads(V2_PREREG.read_text(encoding="utf-8"))
        for demand in data["demands"]:
            with self.subTest(demand=demand["id"]):
                volumes = {int(k): int(v) for k, v in demand["volumes"].items()}
                derived = dm.derive_demand(profile, demand["id"])
                self.assertEqual((derived.pct, derived.volumes, derived.is_canonical),
                                 (demand["pct"], volumes, False))
                self.assertEqual((derived.sha256_wrapper, derived.sha256_decoded),
                                 (demand["wrapper_sha256"], demand["sha256_decoded"]))
                explicit = dm.derive_variant_from_volumes(
                    profile, demand_id=demand["id"], pct=demand["pct"], volumes=volumes
                )
                self.assertEqual((explicit.sha256_wrapper, explicit.sha256_decoded),
                                 (demand["wrapper_sha256"], demand["sha256_decoded"]))
        custom = dm.derive_variant_from_volumes(
            profile, demand_id="prestudy_p25", pct=25, volumes={1: 13, 4: 8}
        )
        self.assertEqual((custom.demand_id, custom.pct, custom.volumes, custom.is_canonical),
                         ("prestudy_p25", 25, {1: 13, 4: 8}, False))
    def _profile_with(self, mutate: object) -> pf.ExperimentProfile:
        data = json.loads(V2_PREREG.read_text(encoding="utf-8"))
        mutate(data)  # type: ignore[operator]
        return pf.profile_from_preregistration(data, repo_root=ROOT)
    def test_tampered_v2_entry_rejected_by_both_apis(self) -> None:
        original = json.loads(V2_PREREG.read_text(encoding="utf-8"))["demands"][0]
        cases = [
            ("wrapper_sha256", lambda d: d["demands"][0].__setitem__("wrapper_sha256", "0" * 64), "0" * 64),
            ("sha256_decoded", lambda d: d["demands"][0].__setitem__("sha256_decoded", "0" * 64), "0" * 64),
            ("volumes", lambda d: d["demands"][0].__setitem__("volumes", {"1": 63, "4": 39}), "volumes"),
        ]
        volumes = {int(k): int(v) for k, v in original["volumes"].items()}
        for field, mutate, needle in cases:
            with self.subTest(field=field):
                profile = self._profile_with(mutate)
                with self.assertRaises(dm.DemandError) as ctx:
                    dm.derive_demand(profile, "d_low")
                message = str(ctx.exception)
                self.assertIn("d_low", message)
                self.assertIn(field, message)
                if field != "volumes":
                    self.assertIn(needle, message)
                    self.assertIn(original[field], message)
                with self.assertRaises(dm.DemandError) as ctx2:
                    dm.derive_variant_from_volumes(
                        profile, demand_id="d_low", pct=original["pct"], volumes=volumes
                    )
                self.assertIn("d_low", str(ctx2.exception))
                self.assertIn(field, str(ctx2.exception))
    def test_pct_conflict_formula_volumes_and_original_bytes(self) -> None:
        profile = self._profile_with(lambda d: None)
        for volumes in ({1: 63, 4: 38}, {1: 50, 4: 30}):
            with self.subTest(volumes=volumes), self.assertRaises(dm.DemandError) as ctx:
                dm.derive_variant_from_volumes(
                    profile, demand_id="d_low", pct=100, volumes=volumes
                )
            self.assertIn("d_low", str(ctx.exception))
            self.assertIn("volumes", str(ctx.exception))
        v1 = pf.load_profile("ramp_merging", preregistration_path=PREREG)
        for demand_id in ("d100", "d75", "d125"):
            with self.subTest(demand=demand_id):
                variant = dm.derive_demand(v1, demand_id)
                self.assertEqual(variant.demand_id, demand_id)
                recomputed = dm.derive_variant_from_volumes(
                    v1, demand_id=demand_id, pct=variant.pct, volumes=variant.volumes
                )
                self.assertEqual(recomputed.wrapper_bytes, variant.wrapper_bytes)
                self.assertEqual(recomputed.is_canonical, variant.is_canonical)
        self.assertTrue(dm.derive_demand(v1, "d100").is_canonical)
        variant = dm.derive_demand(v1, "d75")
        alias_record = {"id": "d75", "pct": 75, "volumes": {1: 38, 4: 23},
                        "sha256_wrapper": variant.sha256_wrapper,
                        "sha256_decoded_xml": variant.sha256_decoded}
        self.assertEqual(dm.derive_demand(_with_demands(v1, alias_record), "d75").wrapper_bytes,
                         variant.wrapper_bytes)
        bad_alias = dict(alias_record, sha256_wrapper="0" * 64)
        with self.assertRaises(dm.DemandError) as ctx:
            dm.derive_demand(_with_demands(v1, bad_alias), "d75")
        self.assertIn("d75", str(ctx.exception))
        self.assertIn("sha256_wrapper", str(ctx.exception))
        original_profile = _with_demands(v1, {"id": "d100", "pct": 100, "volumes": {1: 50, 4: 30},
                                              "original_wrapper_bytes": True})
        self.assertTrue(dm.derive_variant_from_volumes(
            original_profile, demand_id="d100", pct=100, volumes={1: 50, 4: 30}
        ).is_canonical)
        bad_original = _with_demands(v1, {"id": "orig_only", "pct": 100,
                                          "original_wrapper_bytes": True})
        with self.assertRaises(dm.DemandError) as ctx:
            dm.derive_variant_from_volumes(
                bad_original, demand_id="orig_only", pct=75, volumes={1: 50, 4: 30}
            )
        self.assertIn("orig_only", str(ctx.exception))
        self.assertIn("original_wrapper_bytes", str(ctx.exception))
