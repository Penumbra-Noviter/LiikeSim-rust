"""Contracts for the synthetic single signal intersection validation tool (0.7.0)."""
from __future__ import annotations

import base64
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import signal_intersection_validation as sv  # noqa: E402

__all__ = []


def _observations() -> list[dict]:
    return [
        {
            "t": float(t), "tick": t * 10, "traffic_light_id": 1,
            "reply": '{"currentPhaseId":%d}' % (1 if ((t - 1) // 20) % 2 == 0 else 2),
            "current_phase_id": 1 if ((t - 1) // 20) % 2 == 0 else 2,
        }
        for t in range(1, 101)
    ]


def _events() -> list[dict]:
    return [
        {"t": 60.0, "tick": 600, "command": "setPhaseState",
         "params": {"trafficLightId": 1, "phaseId": 1, "state": "RR"},
         "reply": "设置信号灯相位状态成功"},
        {"t": 150.0, "tick": 1500, "command": "setPhaseState",
         "params": {"trafficLightId": 1, "phaseId": 1, "state": "GR"},
         "reply": "设置信号灯相位状态成功"},
    ]


def _window_stats(control: bool) -> dict:
    return {
        "ew_red_ns_green": {
            "lane_samples": {"1:1": 200, "3:1": 120, "4:1": 150},
            "edge_transitions": {"3:1->4:1": 4},
            "edge_stopped_samples": {"1": 50},
            "edge_mean_speed": {"1": 8.0, "3": 25.0, "4": 28.0},
        },
        "pre_ew_green": {
            "lane_samples": {"1:1": 200, "2:1": 180, "3:1": 150},
            "edge_transitions": {"1:1->2:1": 5},
            "edge_stopped_samples": {"3": 60},
            "edge_mean_speed": {"1": 22.0, "2": 27.0, "3": 10.0},
        },
        "control_ew_red": (
            {
                "lane_samples": {"1:1": 400},
                "edge_transitions": {},
                "edge_stopped_samples": {"1": 300},
                "edge_mean_speed": {"1": 4.0},
            } if control else {
                "lane_samples": {"1:1": 100, "2:1": 180},
                "edge_transitions": {"1:1->2:1": 5},
                "edge_stopped_samples": {"3": 70},
                "edge_mean_speed": {"1": 14.0, "2": 27.0},
            }
        ),
        "control_ns_green": {
            "lane_samples": {"3:1": 150, "4:1": 200},
            "edge_transitions": {"3:1->4:1": 4},
            "edge_stopped_samples": {},
            "edge_mean_speed": {"3": 28.0, "4": 29.0},
        },
        "recovery_ew_green": {
            "lane_samples": {"1:1": 180, "2:1": 170},
            "edge_transitions": {"1:1->2:1": 6},
            "edge_stopped_samples": {"3": 40},
            "edge_mean_speed": {"1": 20.0, "2": 27.0},
        },
    }


def _run(engine: str, *, control: bool = False, entered: int = 60,
         exits: dict | None = None, od: dict | None = None, valid: bool = True,
         present_end: int = 0, invalid_last: dict | None = None,
         observations: list | None = None, events: list | None = None,
         window_stats: dict | None = None) -> dict:
    exited = entered - present_end
    raw = {
        "id": f"{engine}-{'control' if control else 'baseline'}", "engine": engine,
        "limit_kmh": None, "apply_t": 60.0, "duration_s": 300.0,
        "entered": entered, "exited": exited, "present_end": present_end,
        "conservation_ok": entered == exited + present_end,
        "origins": {"1": entered // 2, "3": entered - entered // 2},
        "exits": exits if exits is not None else {"2": exited // 2, "4": exited - exited // 2},
        "od": od if od is not None else {
            "1->2": exited // 2, "3->4": exited - exited // 2},
        "invalid_last_edges": invalid_last if invalid_last is not None else {},
        "lane_samples": {"1:1": 100, "2:1": 100, "3:1": 100, "4:1": 100},
        "edge_transitions": {"1:1->2:1": 10, "3:1->4:1": 10},
        "lane_events": [],
        "signal_events": events if events is not None else (_events() if control else []),
        "signal_observations": observations if observations is not None else _observations(),
        "window_stats": window_stats if window_stats is not None else _window_stats(control),
        "zone_window_mean_speed": None, "zone_window_samples": 0,
        "zone_window_over_limit_ratio": None, "zone_before_limit_mean_speed": None,
        "zone_before_limit_samples": 0, "set_limit_reply": "", "sentinel_ok": True,
        "time_checks_ok": True, "errors": [] if valid else ["boom"], "valid": valid,
        "wall_seconds": 0.01,
    }
    return sv.summarize_run(raw)


def _static() -> dict:
    return {
        "ok": True, "wrapper_sha256": "a" * 64, "decoded_sha256": "b" * 64,
        "wrapper_bytes": 10, "decoded_bytes": 9,
        "topology": {
            "routes": 4, "lanes": 4, "connectors": 2, "nodes": 1,
            "car_inputs": 2, "car_routes": 2, "static_routes": 2, "rsu": 1,
            "origins": [1, 3], "exits": [2, 4], "acceleration_lanes": [],
            "route_share": {"1": {"2": 100}, "3": {"4": 100}},
            "road_lanes": {"1": 1, "2": 1, "3": 1, "4": 1},
            "connector_pairs": [[1, 1, 2, 1], [3, 1, 4, 1]],
            "signal_nodes": [1],
            "signal_phases": [[1, 1, "GR", 2, 20, 0], [1, 2, "RG", 1, 20, 0]],
        },
        "checks": {"routes": True},
    }


class TestSignalIntersectionValidation(TestCase):
    def test_generated_network_matches_canonical_and_static_checks(self) -> None:
        xml = sv.build_network_xml()
        net_path = ROOT / sv.NET_REL
        self.assertEqual(sv.mv._decode_xml(net_path), xml, "canonical 路网须与生成器一致")
        self.assertEqual(net_path.read_bytes(), base64.b64encode(xml.encode("utf-8")))
        static = sv.network_static_checks(net_path)
        self.assertTrue(static["ok"], static["checks"])
        topo = static["topology"]
        self.assertEqual(topo["routes"], 4)
        self.assertEqual(topo["lanes"], 4)
        self.assertEqual(topo["connectors"], 2)
        self.assertEqual(topo["nodes"], 1)
        self.assertEqual(topo["car_inputs"], 2)
        self.assertEqual(topo["car_routes"], 2)
        self.assertEqual(topo["static_routes"], 2)
        self.assertEqual(topo["rsu"], 1)
        self.assertEqual(topo["origins"], [1, 3])
        self.assertEqual(topo["exits"], [2, 4])
        self.assertEqual(topo["acceleration_lanes"], [])
        self.assertEqual(topo["route_share"], {"1": {"2": 100}, "3": {"4": 100}})
        self.assertEqual(topo["road_lanes"], {"1": 1, "2": 1, "3": 1, "4": 1})
        self.assertEqual(topo["connector_pairs"], [[1, 1, 2, 1], [3, 1, 4, 1]])
        self.assertEqual(topo["signal_nodes"], [1])
        self.assertEqual(topo["signal_phases"], [
            [1, 1, "GR", 2, 20, 0], [1, 2, "RG", 1, 20, 0],
        ])

    def test_static_checks_reject_missing_phase_and_accept_plain_xml(self) -> None:
        xml = sv.build_network_xml()
        with TemporaryDirectory() as tmp:
            bad = Path(tmp) / "bad.xml"
            bad.write_text(xml.replace('phaseState="GR"', 'phaseState="GG"', 1),
                           encoding="utf-8")
            res = sv.network_static_checks(bad)
            self.assertFalse(res["ok"])
            self.assertFalse(res["checks"]["signal_phases"])
            self.assertTrue(res["checks"]["routes"])
            no_signal = Path(tmp) / "no_signal.xml"
            no_signal.write_text(xml.replace('tl="1"', 'tl="0"', 1), encoding="utf-8")
            res2 = sv.network_static_checks(no_signal)
            self.assertFalse(res2["checks"]["signal_nodes"])
            plain = Path(tmp) / "plain.xml"
            plain.write_text(xml, encoding="utf-8")
            self.assertTrue(sv.network_static_checks(plain)["ok"])

    def test_summarize_requires_two_origins_exits_od_phase_schedule_and_red_stop(self) -> None:
        ok = _run("rust")
        self.assertTrue(ok["characteristic_ok"])
        self.assertTrue(ok["phase_schedule_ok"])
        self.assertTrue(ok["red_stop_ok"])
        self.assertFalse(_run("rust", exits={"2": 60})["characteristic_ok"])
        self.assertFalse(_run("rust", od={})["characteristic_ok"])
        self.assertFalse(_run("rust", present_end=1)["characteristic_ok"])
        self.assertFalse(_run("rust", valid=False)["characteristic_ok"])
        self.assertFalse(_run("rust", invalid_last={"3": 1})["characteristic_ok"])
        # 相位轮转判据：缺观察、相位号错位、或只观察到单一相位都 FAIL
        self.assertFalse(_run("rust", observations=[])["phase_schedule_ok"])
        bad_phase = _observations()
        bad_phase[25]["current_phase_id"] = 1  # t=26 应为相位 2
        self.assertFalse(_run("rust", observations=bad_phase)["phase_schedule_ok"])
        single_phase = _observations()[:20]
        self.assertFalse(_run("rust", observations=single_phase)["phase_schedule_ok"])
        # 红停绿行判据：红灯方向出现穿越、或红灯进口无静止样本都 FAIL
        bad_red_cross = _window_stats(False)
        bad_red_cross["ew_red_ns_green"]["edge_transitions"] = {
            "1:1->2:1": 1, "3:1->4:1": 4}
        self.assertFalse(_run("rust", window_stats=bad_red_cross)["red_stop_ok"])
        bad_red_stop = _window_stats(False)
        bad_red_stop["pre_ew_green"]["edge_stopped_samples"] = {}
        self.assertFalse(_run("rust", window_stats=bad_red_stop)["red_stop_ok"])

    def test_evaluate_passes_both_engines_and_rejects_weak_response_or_events(self) -> None:
        rust = {"baseline": _run("rust"), "control": _run("rust", control=True)}
        java = {"baseline": _run("java"), "control": _run("java", control=True)}
        ev = sv.evaluate({"ok": True}, {"ok": True}, rust)
        self.assertTrue(ev["ok"], ev)
        s = ev["window_summary"]["rust"]
        self.assertEqual(s["baseline_control_window_ew_crossings"], 5)
        self.assertEqual(s["control_control_window_ew_crossings"], 0)
        self.assertEqual(s["control_recovery_window_ew_crossings"], 6)
        ev_java = sv.evaluate({"ok": True}, {"ok": True}, rust, java)
        self.assertTrue(ev_java["ok"], ev_java)
        self.assertIn("cross_engine_structure_ok", ev_java["checks"])
        # 空/缺臂输入不得恒真放行
        ev_empty = sv.evaluate({"ok": True}, {"ok": True}, {})
        self.assertFalse(ev_empty["ok"])
        self.assertFalse(ev_empty["checks"]["rust_baseline_characteristic"])
        ev_missing = sv.evaluate({"ok": True}, {"ok": True}, rust, {"baseline": _run("java")})
        self.assertFalse(ev_missing["ok"])
        self.assertFalse(ev_missing["checks"]["java_control_characteristic"])
        self.assertFalse(ev_missing["checks"]["java_control_events"])
        # 控制窗降幅不足 2 m/s ⇒ FAIL
        weak = _run("rust", control=True)
        weak["window_stats"]["control_ew_red"]["edge_mean_speed"]["1"] = 13.0
        ev_weak = sv.evaluate({"ok": True}, {"ok": True},
                              {"baseline": _run("rust"), "control": weak})
        self.assertFalse(ev_weak["checks"]["rust_control_ew_speed_drops"])
        # 控制窗仍有东西穿越 ⇒ FAIL
        leak = _run("rust", control=True)
        leak["window_stats"]["control_ew_red"]["edge_transitions"] = {"1:1->2:1": 1}
        ev_leak = sv.evaluate({"ok": True}, {"ok": True},
                              {"baseline": _run("rust"), "control": leak})
        self.assertFalse(ev_leak["checks"]["rust_control_ew_crossing_zero"])
        # 恢复窗无穿越 ⇒ FAIL
        stuck = _run("rust", control=True)
        stuck["window_stats"]["recovery_ew_green"]["edge_transitions"] = {}
        ev_stuck = sv.evaluate({"ok": True}, {"ok": True},
                               {"baseline": _run("rust"), "control": stuck})
        self.assertFalse(ev_stuck["checks"]["rust_recovery_ew_green"])
        # 事件缺失/顺序错/回复不符 ⇒ FAIL
        for bad_events in ([], _events()[:1], list(reversed(_events()))):
            bad = {"baseline": _run("rust"),
                   "control": _run("rust", control=True, events=bad_events)}
            self.assertFalse(sv.evaluate({"ok": True}, {"ok": True}, bad)[
                "checks"]["rust_control_events"])
        bad_ok = _events()
        bad_ok[0]["reply"] = "失败"
        bad = {"baseline": _run("rust"),
               "control": _run("rust", control=True, events=bad_ok)}
        self.assertFalse(sv.evaluate({"ok": True}, {"ok": True}, bad)[
            "checks"]["rust_control_events"])
        # 基线/控制臂控制前窗口必须一致（Rust 单因素：t=60 s 前同轨迹）
        changed = _run("rust", control=True)
        changed["window_stats"]["pre_ew_green"]["edge_mean_speed"]["1"] = 1.0
        mismatch = {"baseline": _run("rust"), "control": changed}
        self.assertFalse(sv.evaluate({"ok": True}, {"ok": True}, mismatch)[
            "checks"]["rust_pre_window_unchanged"])
        # Java 行为或响应不足 ⇒ FAIL，且 cross_engine 失败
        weak_java = _run("java", control=True)
        weak_java["window_stats"]["control_ew_red"]["edge_mean_speed"]["1"] = 13.0
        self.assertFalse(sv.evaluate({"ok": True}, {"ok": True}, rust, {
            "baseline": _run("java"), "control": weak_java})[
            "checks"]["java_control_ew_speed_drops"])
        bad_java = {"baseline": _run("java", valid=False),
                    "control": _run("java", control=True)}
        self.assertFalse(sv.evaluate({"ok": True}, {"ok": True}, rust, bad_java)[
            "checks"]["cross_engine_structure_ok"])

    def test_run_protocol_wires_signal_events_observations_and_windows(self) -> None:
        captured: list[dict] = []
        original = sv.mv.run_protocol

        def fake(*args, **kwargs):
            captured.append(kwargs)
            return {}

        sv.mv.run_protocol = fake
        try:
            sv.run_protocol("rust", Path("net.xml"), duration_s=300.0, control=True,
                            control_t=60.0, restore_t=150.0, work_dir=Path("w"), port=7000)
            sv.run_protocol("rust", Path("net.xml"), duration_s=300.0, control=False,
                            control_t=60.0, restore_t=150.0, work_dir=Path("w"), port=7000)
        finally:
            sv.mv.run_protocol = original
        self.assertEqual(len(captured), 2)
        control_events = captured[0]["signal_events"]
        self.assertEqual(len(control_events), 2)
        self.assertEqual(control_events[0], (60.0, "setPhaseState", {
            "trafficLightId": 1, "phaseId": 1, "state": "RR"}))
        self.assertEqual(control_events[1], (150.0, "setPhaseState", {
            "trafficLightId": 1, "phaseId": 1, "state": "GR"}))
        self.assertEqual(captured[1]["signal_events"], ())
        self.assertEqual(captured[0]["window_bands"], sv.WINDOW_BANDS)
        self.assertEqual(captured[0]["exit_edges"], (2, 4))
        self.assertEqual(captured[0]["zone_edges"], frozenset())
        self.assertEqual(captured[0]["run_label"], "control")
        self.assertEqual(captured[1]["run_label"], "baseline")
        observations = captured[0]["signal_observations"]
        self.assertEqual(len(observations), 100)
        self.assertEqual(observations[0], (1.0, 1))
        self.assertEqual(observations[-1], (100.0, 1))

    def test_render_report_marks_failures_and_java_skipped(self) -> None:
        static = _static()
        weak = _run("rust", control=True)
        weak["window_stats"]["control_ew_red"]["edge_mean_speed"]["1"] = 13.0
        rust = {"baseline": _run("rust"), "control": weak}
        ev = sv.evaluate(static, {"ok": True}, rust)
        report = sv.render_report({
            "command": "cmd", "duration_s": 300.0, "control_t": 60.0, "restore_t": 150.0,
            "static": static,
            "traj_repro": {"hashes": ["h", "h"], "bytes": [1, 1], "ok": True},
            "rust_runs": rust, "java_runs": {}, "evaluation": ev,
        })
        self.assertIn("FAIL", report)
        self.assertIn("单个信号交叉口", report)
        self.assertIn("未运行 `--with-java`", report)
        self.assertIn("rust_control_ew_speed_drops", report)
        self.assertIn("范围与边界", report)

    def test_render_report_with_java_includes_window_summary(self) -> None:
        static = _static()
        rust = {"baseline": _run("rust"), "control": _run("rust", control=True)}
        java = {"baseline": _run("java"), "control": _run("java", control=True)}
        ev = sv.evaluate(static, {"ok": True}, rust, java)
        self.assertTrue(ev["ok"], ev)
        report = sv.render_report({
            "command": "cmd", "duration_s": 300.0, "control_t": 60.0, "restore_t": 150.0,
            "static": static,
            "traj_repro": {"hashes": ["h", "h"], "bytes": [1, 1], "ok": True},
            "rust_runs": rust, "java_runs": java, "evaluation": ev,
        })
        self.assertIn("PASS", report)
        self.assertIn("跨引擎差异", report)
        self.assertIn("控制响应", report)
        self.assertIn("相位轮转", report)
        self.assertIn("java_control_ew_crossing_zero", report)
        self.assertIn("无 VSL 控制区", report)

    def test_public_helpers_have_docstrings(self) -> None:
        for name in sv.__all__:
            obj = getattr(sv, name)
            if callable(obj):
                self.assertTrue(obj.__doc__, name)
