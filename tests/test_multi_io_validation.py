"""Contracts for the synthetic multi-entry/multi-exit highway validation tool (0.7.0)."""
from __future__ import annotations

import base64
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import multi_io_validation as mv  # noqa: E402

__all__ = []


def _run(engine: str, *, entered: int = 10, exits: dict | None = None,
         od: dict | None = None, zone: float = 15.0,
         valid: bool = True, present_end: int = 0,
         invalid_last: dict | None = None) -> dict:
    return mv.summarize_run({
        "id": f"{engine}-x", "engine": engine, "limit_kmh": None, "apply_t": None,
        "duration_s": 10.0,
        "entered": entered, "exited": entered - present_end, "present_end": present_end,
        "conservation_ok": entered == (entered - present_end) + present_end,
        "origins": {"1": entered - 2, "5": 2},
        "exits": exits if exits is not None else {"4": 5, "6": 5},
        "od": od if od is not None else {"1->4": 3, "1->6": 3, "5->4": 2, "5->6": 2},
        "invalid_last_edges": invalid_last if invalid_last is not None else {},
        "zone_window_mean_speed": zone, "zone_window_samples": 100,
        "zone_window_over_limit_ratio": 0.1, "zone_before_limit_mean_speed": 20.0,
        "zone_before_limit_samples": 100, "set_limit_reply": "", "sentinel_ok": True,
        "time_checks_ok": True, "errors": [] if valid else ["boom"], "valid": valid,
        "wall_seconds": 0.01,
    })


class TestMultiIoValidation(TestCase):
    def test_generated_network_matches_canonical_and_static_checks(self) -> None:
        xml = mv.build_network_xml()
        net_path = ROOT / mv.NET_REL
        self.assertEqual(mv._decode_xml(net_path), xml, "canonical 路网须与生成器一致")
        self.assertEqual(net_path.read_bytes(), base64.b64encode(xml.encode("utf-8")))
        static = mv.network_static_checks(net_path)
        self.assertTrue(static["ok"], static["checks"])
        topo = static["topology"]
        self.assertEqual(topo["routes"], 6)
        self.assertEqual(topo["lanes"], 12)
        self.assertEqual(topo["connectors"], 9)
        self.assertEqual(topo["nodes"], 3)
        self.assertEqual(topo["car_inputs"], 2)
        self.assertEqual(topo["static_routes"], 4)
        self.assertEqual(topo["origins"], [1, 5])
        self.assertEqual(topo["exits"], [4, 6])
        self.assertEqual(topo["acceleration_lanes"], [{"edge": 2, "lane": 3}])
        self.assertEqual(topo["route_share"], {"1": {"4": 70, "6": 30}, "5": {"4": 30, "6": 70}})

    def test_static_checks_reject_wrong_totals_and_plain_xml_is_accepted(self) -> None:
        xml = mv.build_network_xml()
        with TemporaryDirectory() as tmp:
            bad = Path(tmp) / "bad.xml"
            # 静态路径份额被改坏：70/30 -> 60/30（总份额不再等于 100）
            bad.write_text(xml.replace('desRoadNo="4" location="135.0" volume="70"',
                                       'desRoadNo="4" location="135.0" volume="60"', 1),
                           encoding="utf-8")
            res = mv.network_static_checks(bad)
            self.assertFalse(res["ok"])
            self.assertFalse(res["checks"]["route_share"])
            self.assertTrue(res["checks"]["routes"])
            plain = Path(tmp) / "plain.xml"
            plain.write_text(xml, encoding="utf-8")
            self.assertTrue(mv.network_static_checks(plain)["ok"])

    def test_in_zone_predicate_matches_vsl_zone_and_tails(self) -> None:
        lengths = {1: 230.0, 2: 200.0, 3: 320.0, 4: 270.0, 5: 154.99, 6: 278.07}
        self.assertTrue(mv._in_zone(2, 0.0, lengths))
        self.assertTrue(mv._in_zone(1, 130.0, lengths))
        self.assertFalse(mv._in_zone(1, 129.99, lengths))
        tail5 = lengths[5] - 100.0
        self.assertTrue(mv._in_zone(5, tail5, lengths))
        self.assertFalse(mv._in_zone(5, tail5 - 0.01, lengths))
        self.assertFalse(mv._in_zone(3, 319.0, lengths))

    def test_summarize_run_characteristic_requires_both_origins_exits_and_all_od(self) -> None:
        ok = _run("rust")
        self.assertTrue(ok["characteristic_ok"])
        self.assertEqual(ok["exit_share"], {"4": 0.5, "6": 0.5})
        self.assertFalse(_run("rust", exits={"4": 10}).get("characteristic_ok"))
        self.assertFalse(_run("rust", od={"1->4": 10, "1->6": 0, "5->4": 0, "5->6": 0})["characteristic_ok"])
        self.assertFalse(_run("rust", invalid_last={"3": 1})["characteristic_ok"])
        self.assertFalse(_run("rust", present_end=1)["characteristic_ok"])
        self.assertFalse(_run("rust", valid=False)["characteristic_ok"])
        # 守恒不闭合（exited 被篡改后重新汇总）
        broken = _run("rust")
        broken["exited"] += 1
        broken.pop("characteristic_ok")
        broken = mv.summarize_run(broken)
        self.assertFalse(broken["characteristic_ok"])

    def test_evaluate_fails_when_control_response_or_java_missing_or_weak(self) -> None:
        static = {"ok": True}
        traj = {"ok": True}
        rust = {"baseline": _run("rust", zone=15.0), "control": _run("rust", zone=12.0)}
        ev = mv.evaluate(static, traj, rust)
        self.assertTrue(ev["ok"], ev)
        self.assertAlmostEqual(ev["rust_control_zone_drop_ms"], 3.0)
        # 控制臂降幅不足 1 m/s ⇒ FAIL
        weak = {"baseline": _run("rust", zone=15.0), "control": _run("rust", zone=14.5)}
        self.assertFalse(mv.evaluate(static, traj, weak)["checks"]["rust_control_zone_speed_drops"])
        # 有 Java 时检查其行为与控制方向；降幅不足也必须 FAIL
        java_ok = {"baseline": _run("java", zone=16.0), "control": _run("java", zone=13.0)}
        ev2 = mv.evaluate(static, traj, rust, java_ok)
        self.assertTrue(ev2["ok"], ev2)
        self.assertAlmostEqual(ev2["java_control_zone_drop_ms"], 3.0)
        java_weak = {"baseline": _run("java", zone=16.0), "control": _run("java", zone=15.5)}
        self.assertFalse(mv.evaluate(static, traj, rust, java_weak)["checks"]["java_control_zone_speed_drops"])
        java_bad = {"baseline": _run("java", valid=False), "control": _run("java", zone=13.0)}
        self.assertFalse(mv.evaluate(static, traj, rust, java_bad)["ok"])

    def test_render_report_marks_failures_and_java_skipped(self) -> None:
        static = {"ok": True, "wrapper_sha256": "a" * 64, "decoded_sha256": "b" * 64,
                  "wrapper_bytes": 10, "decoded_bytes": 9,
                  "topology": {"routes": 6, "lanes": 12, "connectors": 9, "nodes": 3,
                               "car_inputs": 2, "static_routes": 4, "rsu": 1, "origins": [1, 5],
                               "exits": [4, 6], "acceleration_lanes": [{"edge": 2, "lane": 3}],
                               "route_share": {"1": {"4": 70, "6": 30}, "5": {"4": 30, "6": 70}}},
                  "checks": {"routes": True}}
        rust = {"baseline": _run("rust", zone=15.0), "control": _run("rust", zone=14.5)}
        ev = mv.evaluate(static, {"ok": True}, rust)
        report = mv.render_report({
            "command": "cmd", "duration_s": 380.0, "static": static,
            "traj_repro": {"hashes": ["h", "h"], "bytes": [1, 1], "ok": True},
            "rust_runs": rust, "java_runs": {}, "evaluation": ev,
        })
        self.assertIn("FAIL", report)
        self.assertIn("未运行 `--with-java`", report)
        self.assertIn("rust_control_zone_speed_drops", report)

    def test_public_helpers_have_docstrings(self) -> None:
        for name in mv.__all__:
            obj = getattr(mv, name)
            if callable(obj):
                self.assertTrue(obj.__doc__, name)
