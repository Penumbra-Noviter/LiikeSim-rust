"""双路口走廊的路网与协调控制验收。"""
from __future__ import annotations

import base64
import json
import sys
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import signal_corridor_validation as cv  # noqa: E402

__all__ = []


class CorridorTests(TestCase):
    def test_two_signals_share_one_through_route(self) -> None:
        raw = base64.b64encode(cv.build_network_xml().encode())
        self.assertEqual(raw, (ROOT / cv.NET_REL).read_bytes())
        result = cv.network_static_checks(ROOT / cv.NET_REL)
        self.assertTrue(result["ok"], result["checks"])
        topo = result["topology"]
        self.assertEqual(topo["signal_nodes"], [1, 2])
        self.assertEqual(topo["route_share"], {"1": {"3": 100}, "4": {"5": 100}, "6": {"7": 100}})
        self.assertEqual(topo["connector_pairs"], [
            [1, 1, 2, 1], [2, 1, 3, 1], [4, 1, 5, 1], [6, 1, 7, 1],
        ])

    def test_network_export_is_standalone(self) -> None:
        with TemporaryDirectory() as tmp:
            net = Path(tmp) / "generated.xml"
            self.assertEqual(cv.main(["--write-network", str(net)]), 0)
            self.assertEqual(net.read_bytes(), (ROOT / cv.NET_REL).read_bytes())

    def test_missing_executables_fail_with_diagnostics(self) -> None:
        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()), redirect_stderr(StringIO()):
            missing = str(Path(tmp) / "absent.exe")
            report = Path(tmp) / "failed.md"
            data = Path(tmp) / "failed.json"
            status = cv.main(["--exe", missing, "--traj-exe", missing, "--with-java",
                              "--java", missing, "--jar", missing,
                              "--write-report", str(report), "--json", str(data)])
            self.assertEqual(status, 1)
            self.assertIn("**FAIL**", report.read_text(encoding="utf-8"))
            result = json.loads(data.read_text(encoding="utf-8"))
            for engine in ("rust", "java"):
                self.assertTrue(result["runs"][engine]["baseline"]["errors"])
                self.assertFalse(result["checks"][f"{engine}_control_routes"])

    def test_downstream_clock_shifts_then_returns_to_sync(self) -> None:
        samples = [
            {"t": t, "tick": t * 10, "traffic_light_id": n, "current_phase_id": phase}
            for n, changes in (
                (1, [(1, 20, 1), (21, 40, 2), (41, 60, 1), (61, 80, 2),
                     (81, 100, 1), (101, 120, 2), (121, 140, 1), (141, 160, 2),
                     (161, 180, 1), (181, 200, 2), (201, 220, 1), (221, 240, 2)]),
                (2, [(1, 20, 1), (21, 40, 2), (41, 60, 1), (61, 100, 2),
                     (101, 120, 1), (121, 140, 2), (141, 160, 1), (161, 180, 2),
                     (181, 220, 1), (221, 240, 2)]),
            ) for start, end, phase in changes for t in range(start, end + 1)
        ]
        self.assertTrue(cv.clock_matches(samples, "control"))
        self.assertFalse(cv.clock_matches(samples, "baseline"))
        self.assertFalse(cv.clock_matches(samples[:-1], "control"))
        self.assertFalse(cv.clock_matches(samples + samples[:1], "control"))
        samples[80]["current_phase_id"] = 2
        self.assertFalse(cv.clock_matches(samples, "control"))

    def test_reject_rewired_signal_and_nonzero_canonical_offset(self) -> None:
        with TemporaryDirectory() as tmp:
            net = Path(tmp) / "changed.xml"
            for xml in (cv.build_network_xml().replace('linkIndex="2"', 'linkIndex="1"', 1),
                        cv.build_network_xml(downstream_offset=10)):
                net.write_bytes(base64.b64encode(xml.encode()))
                self.assertFalse(cv.network_static_checks(net)["ok"])

    def test_pairing_requires_same_vehicle_and_time_order(self) -> None:
        traces = {"a": [[1, 2, 900], [2, 3, 1100]], "b": [[4, 5, 1110]], "c": [[6, 7, 920]]}
        run = {
            "engine": "rust", "valid": True, "conservation_ok": True, "crossings": traces,
            "entered": 3, "exited": 3, "present_end": 0, "invalid_last_edges": {},
            "origins": {"1": 1, "4": 1, "6": 1}, "exits": {"3": 1, "5": 1, "7": 1},
            "od": {"1->3": 1, "4->5": 1, "6->7": 1},
        }
        summary = cv.summarize_run(run)
        self.assertTrue(summary["routes_ok"])
        self.assertEqual(summary["paired_seconds"], [20.0])
        self.assertEqual(summary["first_half"], [1, 0, 0, 1])
        self.assertEqual(summary["second_half"], [0, 1, 1, 0])
        self.assertEqual(summary["same_cycle"], 1)
        traces["a"][1][2] = 1500
        self.assertEqual(cv.summarize_run(run)["same_cycle"], 0)
        traces["a"][1][2] = 899
        self.assertFalse(cv.summarize_run(run)["routes_ok"])
        traces["d"] = [traces["a"].pop()]
        self.assertFalse(cv.summarize_run(run)["routes_ok"])

    def test_empty_runs_cannot_pass(self) -> None:
        for rust, java in (({}, None), ({"baseline": {}}, {})):
            verdict = cv.evaluate({"ok": True}, {"ok": True}, rust, java)
            self.assertFalse(verdict["ok"])
            self.assertFalse(verdict["checks"]["rust_complete"])
            if java is not None:
                self.assertFalse(verdict["checks"]["java_complete"])

    def test_direction_commands_and_offset_alignment_in_both_engines(self) -> None:
        rust = {arm: _run("rust", arm) for arm in ("baseline", "control", "offset10")}
        java = {arm: _run("java", arm) for arm in rust}

        def verdict() -> dict:
            return cv.evaluate({"ok": True}, {"ok": True}, rust, java)

        result = verdict()
        self.assertTrue(result["ok"], result["checks"])
        # 汇总窗穿越次数完全相同，但车到下个周期才过第二个路口。
        rust["control"]["crossings"]["a"][1][2] = 1500
        self.assertFalse(verdict()["checks"]["rust_control_progression"])
        java["offset10"]["signal_observations"] = java["baseline"]["signal_observations"]
        self.assertFalse(verdict()["checks"]["java_offset10_clock"])
        rust["offset10"]["signal_observations"] = rust["baseline"]["signal_observations"]
        self.assertFalse(verdict()["checks"]["rust_offset10_clock"])
        rust["control"]["signal_events"][0]["params"]["trafficLightId"] = 1
        self.assertFalse(verdict()["checks"]["rust_control_events"])
        java["control"]["crossings"]["a"][1][2] = 990
        self.assertFalse(verdict()["checks"]["java_control_progression"])
        java["control"]["crossings"]["e"][0][2] = 2150
        self.assertFalse(verdict()["checks"]["java_control_recovery"])
        rust["control"]["crossings"]["f"][0][2] += 1
        self.assertFalse(verdict()["checks"]["rust_pre_unchanged"])

    def test_report_distinguishes_failure_and_unmeasured_java(self) -> None:
        rust = {arm: _run("rust", arm) for arm in ("baseline", "control", "offset10")}
        rust["control"]["signal_events"].pop()
        static = cv.network_static_checks(ROOT / cv.NET_REL)
        traj = {"ok": False, "error": "missing traj_diag"}
        report = cv.render_report(static, traj, cv.evaluate(static, traj, rust))
        self.assertIn("**FAIL**", report)
        self.assertIn("rust_control_events", report)
        self.assertIn("missing traj_diag", report)
        self.assertIn("未运行 Java", report)


def _run(engine: str, arm: str) -> dict:
    control = arm == "control"
    down = 1100 if control else 990
    side = 920 if control else 1100
    observations = []
    for t in range(1, 241):
        up = 1 if (t - 1) % 40 < 20 else 2
        phase = 3 - up if control and 80 < t <= 200 else up
        if arm == "offset10":
            phase = 1 if 11 <= (t - 1) % 40 + 1 <= 30 else 2
        for n, p in ((1, up), (2, phase)):
            observations.append({"t": t, "tick": t * 10, "traffic_light_id": n, "current_phase_id": p})
    return {
        "engine": engine, "valid": True, "conservation_ok": True,
        "crossings": {
            "a": [[1, 2, 900], [2, 3, down]], "b": [[4, 5, 1110]], "c": [[6, 7, side]],
            "d": [[4, 5, 2300]], "e": [[6, 7, 2310]], "f": [[4, 5, 350]],
        },
        "entered": 6, "exited": 6, "present_end": 0, "invalid_last_edges": {},
        "origins": {"1": 1, "4": 3, "6": 2}, "exits": {"3": 1, "5": 3, "7": 2},
        "od": {"1->3": 1, "4->5": 3, "6->7": 2},
        "signal_events": [
            {"t": t, "tick": t * 10, "command": "setCurrentPhaseId",
             "params": {"trafficLightId": 2, "phaseId": p}, "reply": "设置信号灯相位成功"}
            for t, p in ((80, 2), (200, 1))
        ] if control else [],
        "signal_observations": observations,
    }
