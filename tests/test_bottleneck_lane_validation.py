"""Contracts for the synthetic bottleneck lane-reduction/closure validation tool (0.7.0)."""
from __future__ import annotations

import base64
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import bottleneck_lane_validation as bv  # noqa: E402

__all__ = []


def _events() -> list[dict]:
    return [
        {"t": 60.0, "tick": 600, "edge": 2, "lane": 1, "is_open": 0,
         "reply": "设置车道开闭状态成功", "ok": True},
        {"t": 150.0, "tick": 1500, "edge": 2, "lane": 1, "is_open": 1,
         "reply": "设置车道开闭状态成功", "ok": True},
    ]


def _window_stats(shares: dict[str, float | None]) -> dict:
    out = {}
    for band in ("pre", "closure", "post"):
        share = shares[band]
        if share is None:
            lanes = {}
        else:
            lane1 = round(share * 1000)
            lanes = {"1:1": 10, "1:2": 20, "1:3": 30}
            if band in ("pre",):
                lanes.update({"1:1": 10, "1:2": 20, "1:3": 30})
            lanes["2:1"] = lane1
            lanes["2:2"] = 1000 - lane1
        out[band] = {
            "lane_samples": lanes,
            "edge_mean_speed": {"2": round(18.0 - (0.5 if band == "closure" else 0.0), 4)},
        }
    return out


def _run(engine: str, *, close: bool = False, entered: int = 130,
         exits: dict | None = None, od: dict | None = None, valid: bool = True,
         present_end: int = 0, invalid_last: dict | None = None,
         lane_samples: dict | None = None, transitions: dict | None = None,
         events: list | None = None, shares: dict | None = None,
         window_stats: dict | None = None) -> dict:
    exited = entered - present_end
    raw = {
        "id": f"{engine}-{'closure' if close else 'baseline'}", "engine": engine,
        "limit_kmh": None, "apply_t": None, "duration_s": 300.0,
        "entered": entered, "exited": exited, "present_end": present_end,
        "conservation_ok": entered == exited + present_end,
        "origins": {"1": entered},
        "exits": {"3": exited} if exits is None else exits,
        "od": {"1->3": exited} if od is None else od,
        "invalid_last_edges": invalid_last if invalid_last is not None else {},
        "lane_samples": lane_samples if lane_samples is not None else {
            "1:1": 100, "1:2": 100, "1:3": 100, "2:1": 100, "2:2": 100,
            "3:1": 50, "3:2": 50,
        },
        "edge_transitions": transitions if transitions is not None else {
            "1:1->2:1": 10, "1:2->2:2": 10, "1:3->2:2": 10,
            "2:1->3:1": 5, "2:2->3:2": 5,
        },
        "lane_events": events if events is not None else (_events() if close else []),
        "window_stats": window_stats if window_stats is not None else _window_stats(
            shares if shares is not None else {
                "pre": 0.29,
                "closure": 0.05 if close else 0.27,
                "post": 0.38 if close else 0.31,
            }
        ),
        "zone_window_mean_speed": None, "zone_window_samples": 0,
        "zone_window_over_limit_ratio": None, "zone_before_limit_mean_speed": None,
        "zone_before_limit_samples": 0, "set_limit_reply": "", "sentinel_ok": True,
        "time_checks_ok": True, "errors": [] if valid else ["boom"], "valid": valid,
        "wall_seconds": 0.01,
    }
    return bv.summarize_run(raw)


def _static() -> dict:
    return {
        "ok": True, "wrapper_sha256": "a" * 64, "decoded_sha256": "b" * 64,
        "wrapper_bytes": 10, "decoded_bytes": 9,
        "topology": {
            "routes": 3, "lanes": 7, "connectors": 5, "nodes": 2,
            "car_inputs": 1, "car_routes": 1, "static_routes": 1, "rsu": 1,
            "origins": [1], "exits": [3], "acceleration_lanes": [],
            "route_share": {"1": {"3": 100}},
            "road_lanes": {"1": 3, "2": 2, "3": 2},
            "connector_pairs": [[1, 1, 2, 1], [1, 2, 2, 2], [1, 3, 2, 2],
                                [2, 1, 3, 1], [2, 2, 3, 2]],
        },
        "checks": {"routes": True},
    }


class TestBottleneckLaneValidation(TestCase):
    def test_generated_network_matches_canonical_and_static_checks(self) -> None:
        xml = bv.build_network_xml()
        net_path = ROOT / bv.NET_REL
        self.assertEqual(bv.mv._decode_xml(net_path), xml, "canonical 路网须与生成器一致")
        self.assertEqual(net_path.read_bytes(), base64.b64encode(xml.encode("utf-8")))
        static = bv.network_static_checks(net_path)
        self.assertTrue(static["ok"], static["checks"])
        topo = static["topology"]
        self.assertEqual(topo["routes"], 3)
        self.assertEqual(topo["lanes"], 7)
        self.assertEqual(topo["connectors"], 5)
        self.assertEqual(topo["nodes"], 2)
        self.assertEqual(topo["car_inputs"], 1)
        self.assertEqual(topo["car_routes"], 1)
        self.assertEqual(topo["static_routes"], 1)
        self.assertEqual(topo["origins"], [1])
        self.assertEqual(topo["exits"], [3])
        self.assertEqual(topo["acceleration_lanes"], [])
        self.assertEqual(topo["route_share"], {"1": {"3": 100}})
        self.assertEqual(topo["road_lanes"], {"1": 3, "2": 2, "3": 2})
        self.assertEqual(topo["connector_pairs"], [
            [1, 1, 2, 1], [1, 2, 2, 2], [1, 3, 2, 2],
            [2, 1, 3, 1], [2, 2, 3, 2],
        ])

    def test_static_checks_reject_missing_taper_and_accept_plain_xml(self) -> None:
        xml = bv.build_network_xml()
        with TemporaryDirectory() as tmp:
            bad = Path(tmp) / "bad.xml"
            lines = [line for line in xml.splitlines()
                     if not (line.strip().startswith("<connector ")
                             and 'fromEdge="1"' in line and 'fromLane="3"' in line)]
            self.assertNotEqual(len(lines), len(xml.splitlines()))
            bad.write_text("\n".join(lines), encoding="utf-8")
            res = bv.network_static_checks(bad)
            self.assertFalse(res["ok"])
            self.assertFalse(res["checks"]["connectors"])
            self.assertFalse(res["checks"]["connector_pairs"])
            self.assertTrue(res["checks"]["routes"])
            plain = Path(tmp) / "plain.xml"
            plain.write_text(xml, encoding="utf-8")
            self.assertTrue(bv.network_static_checks(plain)["ok"])

    def test_summarize_requires_single_od_lane_drop_and_taper_mapping(self) -> None:
        ok = _run("rust")
        self.assertTrue(ok["characteristic_ok"])
        self.assertTrue(ok["lane_drop_ok"])
        self.assertTrue(ok["taper_transition_ok"])
        self.assertEqual(ok["exit_share"], {"3": 1.0})
        self.assertAlmostEqual(ok["window_control_lane_share"]["closure"], 0.27)
        # 上游 3 车道、瓶颈 2 车道：少一条上游车道或瓶颈多出 lane3 都判失败
        no_upstream3 = _run("rust", lane_samples={"1:1": 1, "1:2": 1, "2:1": 1, "2:2": 1})
        self.assertFalse(no_upstream3["lane_drop_ok"])
        has_bottleneck3 = _run("rust", lane_samples={
            "1:1": 1, "1:2": 1, "1:3": 1, "2:1": 1, "2:2": 1, "2:3": 1})
        self.assertFalse(has_bottleneck3["lane_drop_ok"])
        # 渐变连接器：lane3 只能并入 lane2，不能直达 lane1
        no_taper = _run("rust", transitions={"1:3->2:1": 1})
        self.assertFalse(no_taper["taper_transition_ok"])
        wrong_taper = _run("rust", transitions={"1:3->2:2": 1, "1:3->2:1": 1})
        self.assertFalse(wrong_taper["taper_transition_ok"])
        # 单 OD/守恒/有效性
        self.assertFalse(_run("rust", exits={"1": 130})["characteristic_ok"])
        self.assertFalse(_run("rust", od={})["characteristic_ok"])
        self.assertFalse(_run("rust", present_end=1)["characteristic_ok"])
        self.assertFalse(_run("rust", valid=False)["characteristic_ok"])
        self.assertFalse(_run("rust", invalid_last={"2": 1})["characteristic_ok"])

    def test_evaluate_passes_both_engines_and_rejects_weak_response_or_recovery(self) -> None:
        rust = {"baseline": _run("rust"), "closure": _run("rust", close=True)}
        java = {"baseline": _run("java"), "closure": _run("java", close=True)}
        ev = bv.evaluate({"ok": True}, {"ok": True}, rust)
        self.assertTrue(ev["ok"], ev)
        self.assertAlmostEqual(ev["window_control_shares"]["rust"]["baseline_closure_window"], 0.27)
        self.assertAlmostEqual(ev["window_control_shares"]["rust"]["closure_closure_window"], 0.05)
        ev_java = bv.evaluate({"ok": True}, {"ok": True}, rust, java)
        self.assertTrue(ev_java["ok"], ev_java)
        self.assertIn("cross_engine_structure_ok", ev_java["checks"])
        # 封闭窗份额下降不足（仅 −0.02）⇒ FAIL
        weak_drop = {"baseline": _run("rust"),
                     "closure": _run("rust", close=True, shares={
                         "pre": 0.29, "closure": 0.25, "post": 0.38})}
        self.assertFalse(bv.evaluate({"ok": True}, {"ok": True}, weak_drop)[
            "checks"]["rust_closure_lane_share_drops"])
        # 重开窗恢复不足（0.14 < 0.5×0.31）⇒ FAIL
        weak_recovery = {"baseline": _run("rust"),
                         "closure": _run("rust", close=True, shares={
                             "pre": 0.29, "closure": 0.05, "post": 0.14})}
        self.assertFalse(bv.evaluate({"ok": True}, {"ok": True}, weak_recovery)[
            "checks"]["rust_reopen_lane_share_recovers"])
        # 基线/封闭臂 pre 窗必须一致（Rust 单因素：封闭前同轨迹）
        changed_pre = _run("rust", window_stats={
            "pre": _window_stats({"pre": 0.29, "closure": 0.27, "post": 0.31})["pre"],
            "closure": _window_stats({"pre": 0.29, "closure": 0.05, "post": 0.38})["closure"],
            "post": _window_stats({"pre": 0.29, "closure": 0.05, "post": 0.38})["post"],
        })
        changed_pre["window_stats"]["pre"]["lane_samples"]["1:1"] = 999
        mismatch = {"baseline": _run("rust"), "closure": changed_pre}
        self.assertFalse(bv.evaluate({"ok": True}, {"ok": True}, mismatch)[
            "checks"]["rust_pre_window_unchanged"])
        # 事件缺失/顺序错/失败均 FAIL
        for bad_events in ([], _events()[:1], list(reversed(_events()))):
            bad = {"baseline": _run("rust"),
                   "closure": _run("rust", close=True, events=bad_events)}
            self.assertFalse(bv.evaluate({"ok": True}, {"ok": True}, bad)[
                "checks"]["rust_closure_events"])
        bad_ok = _events()
        bad_ok[0]["ok"] = False
        bad = {"baseline": _run("rust"),
               "closure": _run("rust", close=True, events=bad_ok)}
        self.assertFalse(bv.evaluate({"ok": True}, {"ok": True}, bad)[
            "checks"]["rust_closure_events"])
        # Java 行为或响应不足 ⇒ FAIL，且 cross_engine 失败
        weak_java = {"baseline": _run("java"),
                     "closure": _run("java", close=True, shares={
                         "pre": 0.29, "closure": 0.25, "post": 0.38})}
        self.assertFalse(bv.evaluate({"ok": True}, {"ok": True}, rust, weak_java)[
            "checks"]["java_closure_lane_share_drops"])
        bad_java = {"baseline": _run("java", valid=False),
                    "closure": _run("java", close=True)}
        self.assertFalse(bv.evaluate({"ok": True}, {"ok": True}, rust, bad_java)[
            "checks"]["cross_engine_structure_ok"])

    def test_run_protocol_wires_lane_events_and_windows(self) -> None:
        captured: list[dict] = []
        original = bv.mv.run_protocol

        def fake(*args, **kwargs):
            captured.append(kwargs)
            return {}

        bv.mv.run_protocol = fake
        try:
            bv.run_protocol("rust", Path("net.xml"), duration_s=300.0, close=True,
                            close_t=60.0, reopen_t=150.0, work_dir=Path("w"), port=7000)
            bv.run_protocol("rust", Path("net.xml"), duration_s=300.0, close=False,
                            close_t=60.0, reopen_t=150.0, work_dir=Path("w"), port=7000)
        finally:
            bv.mv.run_protocol = original
        self.assertEqual(len(captured), 2)
        self.assertEqual(captured[0]["lane_events"], ((60.0, 2, 1, 0), (150.0, 2, 1, 1)))
        self.assertEqual(captured[0]["window_bands"], bv.WINDOW_BANDS)
        self.assertEqual(captured[0]["exit_edges"], (3,))
        self.assertEqual(captured[0]["zone_edges"], frozenset())
        self.assertEqual(captured[1]["lane_events"], ())

    def test_render_report_marks_failures_and_java_skipped(self) -> None:
        static = _static()
        rust = {"baseline": _run("rust"),
                "closure": _run("rust", close=True, shares={
                    "pre": 0.29, "closure": 0.25, "post": 0.38})}
        ev = bv.evaluate(static, {"ok": True}, rust)
        report = bv.render_report({
            "command": "cmd", "duration_s": 300.0, "close_t": 60.0, "reopen_t": 150.0,
            "static": static,
            "traj_repro": {"hashes": ["h", "h"], "bytes": [1, 1], "ok": True},
            "rust_runs": rust, "java_runs": {}, "evaluation": ev,
        })
        self.assertIn("FAIL", report)
        self.assertIn("瓶颈车道缩减与临时封闭", report)
        self.assertIn("未运行 `--with-java`", report)
        self.assertIn("rust_closure_lane_share_drops", report)
        self.assertIn("范围与边界", report)

    def test_render_report_with_java_includes_window_shares(self) -> None:
        static = _static()
        rust = {"baseline": _run("rust"), "closure": _run("rust", close=True)}
        java = {"baseline": _run("java"), "closure": _run("java", close=True)}
        ev = bv.evaluate(static, {"ok": True}, rust, java)
        self.assertTrue(ev["ok"], ev)
        report = bv.render_report({
            "command": "cmd", "duration_s": 300.0, "close_t": 60.0, "reopen_t": 150.0,
            "static": static,
            "traj_repro": {"hashes": ["h", "h"], "bytes": [1, 1], "ok": True},
            "rust_runs": rust, "java_runs": java, "evaluation": ev,
        })
        self.assertIn("PASS", report)
        self.assertIn("跨引擎差异", report)
        self.assertIn("控制响应", report)
        self.assertIn("渐变", report)
        self.assertIn("java_closure_lane_share_drops", report)
        self.assertIn("无 VSL 控制区", report)

    def test_public_helpers_have_docstrings(self) -> None:
        for name in bv.__all__:
            obj = getattr(bv, name)
            if callable(obj):
                self.assertTrue(obj.__doc__, name)
