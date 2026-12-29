"""Contracts for the synthetic consecutive merge/diverge highway validation tool (0.7.0)."""
from __future__ import annotations

import base64
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import consecutive_merge_diverge_validation as cv  # noqa: E402

__all__ = []


def _run(engine: str, *, entered: int = 18, exits: dict | None = None,
         od: dict | None = None, zone: float = 15.0,
         valid: bool = True, present_end: int = 0,
         invalid_last: dict | None = None,
         zone_edges_samples: dict | None = None) -> dict:
    return cv.summarize_run({
        "id": f"{engine}-x", "engine": engine, "limit_kmh": None, "apply_t": None,
        "duration_s": 10.0,
        "entered": entered, "exited": entered - present_end, "present_end": present_end,
        "conservation_ok": entered == (entered - present_end) + present_end,
        "origins": {"1": entered - 8, "7": 4, "8": 4},
        "exits": exits if exits is not None else {"6": 6, "9": 6, "10": 6},
        "od": od if od is not None else {
            "1->6": 2, "1->9": 2, "1->10": 2,
            "7->6": 2, "7->9": 2, "7->10": 2,
            "8->6": 2, "8->9": 2, "8->10": 2,
        },
        "invalid_last_edges": invalid_last if invalid_last is not None else {},
        "zone_window_mean_speed": zone, "zone_window_samples": 100,
        "zone_edge_samples": (zone_edges_samples if zone_edges_samples is not None
                              else {"1": 10, "2": 20, "3": 30, "7": 5, "8": 5}),
        "zone_window_over_limit_ratio": 0.1, "zone_before_limit_mean_speed": 20.0,
        "zone_before_limit_samples": 100, "set_limit_reply": "", "sentinel_ok": True,
        "time_checks_ok": True, "errors": [] if valid else ["boom"], "valid": valid,
        "wall_seconds": 0.01,
    })


def _static() -> dict:
    return {
        "ok": True, "wrapper_sha256": "a" * 64, "decoded_sha256": "b" * 64,
        "wrapper_bytes": 10, "decoded_bytes": 9,
        "topology": {
            "routes": 9, "lanes": 18, "connectors": 14, "nodes": 4,
            "car_inputs": 3, "car_routes": 3, "static_routes": 9, "rsu": 1,
            "origins": [1, 7, 8], "exits": [6, 9, 10],
            "acceleration_lanes": [{"edge": 2, "lane": 3}, {"edge": 3, "lane": 4}],
            "route_share": {
                "1": {"6": 50, "9": 25, "10": 25},
                "7": {"6": 30, "9": 35, "10": 35},
                "8": {"6": 40, "9": 30, "10": 30},
            },
        },
        "checks": {"routes": True},
    }


class TestConsecutiveMergeDivergeValidation(TestCase):
    def test_generated_network_matches_canonical_and_static_checks(self) -> None:
        xml = cv.build_network_xml()
        net_path = ROOT / cv.NET_REL
        self.assertEqual(cv.mv._decode_xml(net_path), xml, "canonical 路网须与生成器一致")
        self.assertEqual(net_path.read_bytes(), base64.b64encode(xml.encode("utf-8")))
        static = cv.network_static_checks(net_path)
        self.assertTrue(static["ok"], static["checks"])
        topo = static["topology"]
        self.assertEqual(topo["routes"], 9)
        self.assertEqual(topo["lanes"], 18)
        self.assertEqual(topo["connectors"], 14)
        self.assertEqual(topo["nodes"], 4)
        self.assertEqual(topo["car_inputs"], 3)
        self.assertEqual(topo["car_routes"], 3)
        self.assertEqual(topo["static_routes"], 9)
        self.assertEqual(topo["origins"], [1, 7, 8])
        self.assertEqual(topo["exits"], [6, 9, 10])
        self.assertEqual(topo["acceleration_lanes"], [{"edge": 2, "lane": 3}, {"edge": 3, "lane": 4}])
        self.assertEqual(topo["route_share"], {
            "1": {"6": 50, "9": 25, "10": 25},
            "7": {"6": 30, "9": 35, "10": 35},
            "8": {"6": 40, "9": 30, "10": 30},
        })

    def test_static_checks_reject_wrong_share_and_accept_plain_xml(self) -> None:
        xml = cv.build_network_xml()
        with TemporaryDirectory() as tmp:
            bad = Path(tmp) / "bad.xml"
            # road1 出口 6 份额被改坏：50/25/25 -> 40/25/25
            bad.write_text(xml.replace('desRoadNo="6" location="135.0" volume="50"',
                                       'desRoadNo="6" location="135.0" volume="40"', 1),
                           encoding="utf-8")
            res = cv.network_static_checks(bad)
            self.assertFalse(res["ok"])
            self.assertFalse(res["checks"]["route_share"])
            self.assertTrue(res["checks"]["routes"])
            plain = Path(tmp) / "plain.xml"
            plain.write_text(xml, encoding="utf-8")
            self.assertTrue(cv.network_static_checks(plain)["ok"])

    def test_zone_predicate_covers_both_merge_segments_and_upstream_tails(self) -> None:
        lengths = {1: 230.0, 2: 200.0, 3: 400.0, 5: 300.0, 6: 270.0,
                   7: 154.99, 8: 158.59, 9: 154.14, 10: 154.99}
        self.assertTrue(cv.mv.zone_contains(2, 0.0, lengths, cv.ZONE_EDGES, cv.ZONE_UPSTREAM))
        self.assertTrue(cv.mv.zone_contains(3, 399.0, lengths, cv.ZONE_EDGES, cv.ZONE_UPSTREAM))
        self.assertTrue(cv.mv.zone_contains(1, 130.0, lengths, cv.ZONE_EDGES, cv.ZONE_UPSTREAM))
        self.assertFalse(cv.mv.zone_contains(1, 129.99, lengths, cv.ZONE_EDGES, cv.ZONE_UPSTREAM))
        tail7 = lengths[7] - 100.0
        self.assertTrue(cv.mv.zone_contains(7, tail7, lengths, cv.ZONE_EDGES, cv.ZONE_UPSTREAM))
        self.assertFalse(cv.mv.zone_contains(7, tail7 - 0.01, lengths, cv.ZONE_EDGES, cv.ZONE_UPSTREAM))
        tail8 = lengths[8] - 100.0
        self.assertTrue(cv.mv.zone_contains(8, tail8, lengths, cv.ZONE_EDGES, cv.ZONE_UPSTREAM))
        self.assertFalse(cv.mv.zone_contains(8, tail8 - 0.01, lengths, cv.ZONE_EDGES, cv.ZONE_UPSTREAM))
        self.assertFalse(cv.mv.zone_contains(5, 299.0, lengths, cv.ZONE_EDGES, cv.ZONE_UPSTREAM))
        self.assertFalse(cv.mv.zone_contains(9, 154.0, lengths, cv.ZONE_EDGES, cv.ZONE_UPSTREAM))
        self.assertFalse(cv.mv.zone_contains(10, 154.0, lengths, cv.ZONE_EDGES, cv.ZONE_UPSTREAM))

    def test_summarize_requires_three_origins_three_exits_and_nine_od_pairs(self) -> None:
        ok = _run("rust")
        self.assertTrue(ok["characteristic_ok"])
        self.assertEqual(ok["exit_share"], {"6": 0.3333, "9": 0.3333, "10": 0.3333})
        self.assertFalse(_run("rust", exits={"6": 18})["characteristic_ok"])
        missing_od = {"1->6": 2, "1->9": 2, "1->10": 2, "7->6": 2, "7->9": 2,
                      "7->10": 2, "8->6": 2, "8->9": 0, "8->10": 2}
        self.assertFalse(_run("rust", od=missing_od)["characteristic_ok"])
        self.assertFalse(_run("rust", invalid_last={"3": 1})["characteristic_ok"])
        self.assertFalse(_run("rust", present_end=1)["characteristic_ok"])
        self.assertFalse(_run("rust", valid=False)["characteristic_ok"])
        broken = _run("rust")
        broken["exited"] += 1
        broken.pop("characteristic_ok")
        broken = cv.summarize_run(broken)
        self.assertFalse(broken["characteristic_ok"])

    def test_evaluate_checks_zone_spans_both_merge_segments_and_control_drop(self) -> None:
        static = {"ok": True}
        traj = {"ok": True}
        rust = {"baseline": _run("rust", zone=20.0), "control": _run("rust", zone=17.0)}
        ev = cv.evaluate(static, traj, rust)
        self.assertTrue(ev["ok"], ev)
        self.assertAlmostEqual(ev["rust_control_zone_drop_ms"], 3.0)
        self.assertTrue(ev["checks"]["rust_zone_spans_both_merge_segments"])
        # 控制窗只采到 road2、没有 road3 ⇒ 不含两个控制路段 ⇒ FAIL
        no_road3 = _run("rust", zone=17.0, zone_edges_samples={"1": 1, "2": 20, "7": 1, "8": 1})
        ev_missing = cv.evaluate(static, traj,
                                 {"baseline": _run("rust", zone=20.0), "control": no_road3})
        self.assertFalse(ev_missing["checks"]["rust_zone_spans_both_merge_segments"])
        self.assertFalse(ev_missing["ok"])
        # 降幅不足 1 m/s ⇒ FAIL
        weak = {"baseline": _run("rust", zone=20.0), "control": _run("rust", zone=19.5)}
        self.assertFalse(cv.evaluate(static, traj, weak)["checks"]["rust_control_zone_speed_drops"])
        # 有 Java 时检查其行为、控制路段覆盖与控制方向
        java_ok = {"baseline": _run("java", zone=22.0), "control": _run("java", zone=19.0)}
        ev2 = cv.evaluate(static, traj, rust, java_ok)
        self.assertTrue(ev2["ok"], ev2)
        self.assertAlmostEqual(ev2["java_control_zone_drop_ms"], 3.0)
        java_weak = {"baseline": _run("java", zone=22.0), "control": _run("java", zone=21.5)}
        self.assertFalse(cv.evaluate(static, traj, rust, java_weak)["checks"]["java_control_zone_speed_drops"])
        java_bad = {"baseline": _run("java", valid=False), "control": _run("java", zone=19.0)}
        self.assertFalse(cv.evaluate(static, traj, rust, java_bad)["ok"])

    def test_render_report_marks_failures_and_java_skipped(self) -> None:
        static = _static()
        rust = {"baseline": _run("rust", zone=20.0), "control": _run("rust", zone=19.5)}
        ev = cv.evaluate(static, {"ok": True}, rust)
        report = cv.render_report({
            "command": "cmd", "duration_s": 420.0, "static": static,
            "traj_repro": {"hashes": ["h", "h"], "bytes": [1, 1], "ok": True},
            "rust_runs": rust, "java_runs": {}, "evaluation": ev,
        })
        self.assertIn("FAIL", report)
        self.assertIn("连续合流与分流", report)
        self.assertIn("未运行 `--with-java`", report)
        self.assertIn("rust_control_zone_speed_drops", report)

    def test_render_report_with_java_includes_expected_exit_share(self) -> None:
        static = _static()
        rust = {"baseline": _run("rust", zone=20.0), "control": _run("rust", zone=17.0)}
        java = {"baseline": _run("java", zone=22.0), "control": _run("java", zone=19.0)}
        ev = cv.evaluate(static, {"ok": True}, rust, java)
        self.assertTrue(ev["ok"], ev)
        report = cv.render_report({
            "command": "cmd", "duration_s": 420.0, "static": static,
            "traj_repro": {"hashes": ["h", "h"], "bytes": [1, 1], "ok": True},
            "rust_runs": rust, "java_runs": java, "evaluation": ev,
        })
        self.assertIn("PASS", report)
        self.assertIn("跨引擎差异", report)
        self.assertIn("期望出口份额", report)
        self.assertIn("java_zone_spans_both_merge_segments", report)

    def test_public_helpers_have_docstrings(self) -> None:
        for name in cv.__all__:
            obj = getattr(cv, name)
            if callable(obj):
                self.assertTrue(obj.__doc__, name)
