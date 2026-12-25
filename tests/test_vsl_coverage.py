"""Tests for the short VSL ablation-signal coverage probe."""
from __future__ import annotations

import base64
import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/vsl"))
import vsl_coverage as vc

__all__ = []


class TestVslCoverage(TestCase):
    def test_server_start_uses_shared_lifecycle_and_formal_timing(self) -> None:
        from argparse import Namespace

        class _CM:
            def __init__(self, value: object) -> None:
                self.value = value
                self.entered = 0
                self.exited = 0

            def __enter__(self) -> object:
                self.entered += 1
                return self.value

            def __exit__(self, *exc: object) -> bool:
                self.exited += 1
                return False

        sentinel = object()
        cm = _CM(sentinel)
        with TemporaryDirectory() as tmp, patch.object(vc.rc, "start_server", return_value=cm) as start:
            out = Path(tmp)
            with vc._server_start(
                "rust", out / "net.xml", 7100, out, Namespace(exe=out / "exe")
            ) as (server, jar):
                self.assertIs(server, sentinel)
                self.assertIsNone(jar)
                self.assertEqual(cm.entered, 1)
                self.assertEqual(cm.exited, 0)
            self.assertEqual(cm.exited, 1)
            cmd = start.call_args.args[0]
            self.assertEqual(cmd[cmd.index("--dt") + 1],
                             str(vc.pc.default_timing()["time_step"]))
            self.assertEqual(start.call_args.kwargs["port"], 7100)
            self.assertEqual(Path(start.call_args.kwargs["log_path"]), out / "server.log")
            self.assertEqual(Path(start.call_args.kwargs["cwd"]), out)

    def test_server_start_propagates_body_error_after_exiting_lifecycle(self) -> None:
        from argparse import Namespace

        class _CM:
            def __init__(self) -> None:
                self.exited = 0

            def __enter__(self) -> object:
                return object()

            def __exit__(self, *exc: object) -> bool:
                self.exited += 1
                return False

        cm = _CM()
        with TemporaryDirectory() as tmp, patch.object(vc.rc, "start_server", return_value=cm):
            out = Path(tmp)
            with self.assertRaisesRegex(RuntimeError, "body boom"):
                with vc._server_start(
                    "rust", out / "net.xml", 7100, out, Namespace(exe=out / "exe")
                ):
                    raise RuntimeError("body boom")
            self.assertEqual(cm.exited, 1)

    def test_road_lengths_reads_base64_and_plain_xml(self) -> None:
        xml = b'<root><routes><route roadNo="2" length="112.54"/><route roadNo="3" length="112.34"/></routes></root>'
        with TemporaryDirectory() as tmp:
            plain = Path(tmp) / "plain.xml"
            plain.write_bytes(xml)
            self.assertEqual(vc.road_lengths(plain), {2: 112.54, 3: 112.34})
            wrapped = Path(tmp) / "wrapped.xml"
            wrapped.write_bytes(base64.b64encode(xml))
            self.assertEqual(vc.road_lengths(wrapped), {2: 112.54, 3: 112.34})

    def test_control_zone_is_edge3_whole_plus_edge2_tail_100m(self) -> None:
        self.assertTrue(vc.in_control_zone(3, 0.0, 112.54))
        self.assertTrue(vc.in_control_zone(3, 112.0, 112.54))
        self.assertTrue(vc.in_control_zone(2, 12.54, 112.54))
        self.assertFalse(vc.in_control_zone(2, 12.53, 112.54))
        self.assertFalse(vc.in_control_zone(1, 10.0, 112.54))
        self.assertFalse(vc.in_control_zone(4, 10.0, 112.54))

    def test_snapshot_stats_cover_lanes_types_and_outside(self) -> None:
        vehicles = {
            "a": {"edgeId": 3, "laneId": 1, "position": 10.0, "speed": 10.0,
                  "isTransfer": False, "vehicleType": "car"},
            "b": {"edgeId": 3, "laneId": 1, "position": 50.0, "speed": 20.0,
                  "isTransfer": False, "vehicleType": "car"},
            "c": {"edgeId": 2, "laneId": 3, "position": 100.0, "speed": 12.0,
                  "isTransfer": False, "vehicleType": "truck"},
            "d": {"edgeId": 2, "laneId": 1, "position": 5.0, "speed": 30.0,
                  "isTransfer": False, "vehicleType": "car"},
            "e": {"edgeId": 3, "laneId": 2, "position": 10.0, "speed": 99.0,
                  "isTransfer": True, "vehicleType": "car"},
        }
        stats = vc.sample_zone_stats(vehicles, 112.54, 60.0)  # 60 km/h = 16.67 m/s
        self.assertEqual(stats["zone_count"], 3)
        self.assertEqual(stats["outside_count"], 1)
        self.assertAlmostEqual(stats["zone_mean_ms"], 14.0)
        self.assertEqual(stats["over_limit_count"], 1)
        self.assertAlmostEqual(stats["over_limit_ratio"], 1 / 3)
        self.assertEqual(stats["lanes"]["3:1"]["count"], 2)
        self.assertEqual(stats["lanes"]["2:3"]["count"], 1)
        self.assertEqual(stats["types"]["car"]["count"], 2)
        self.assertEqual(stats["types"]["truck"]["count"], 1)

    def test_entry_exit_tracking_uses_previous_zone_ids(self) -> None:
        first = {
            "a": {"edgeId": 3, "laneId": 1, "position": 10.0, "speed": 20.0,
                  "isTransfer": False, "vehicleType": "car"},
            "b": {"edgeId": 1, "laneId": 1, "position": 10.0, "speed": 30.0,
                  "isTransfer": False, "vehicleType": "car"},
        }
        stats = vc.sample_zone_stats(first, 112.54, 108.0, set())
        self.assertEqual(stats["zone_ids"], ["a"])
        self.assertEqual(stats["entered_count"], 1)
        self.assertEqual(stats["exited_count"], 0)
        self.assertAlmostEqual(stats["outside_mean_ms"], 30.0)
        second = {
            "a": {"edgeId": 1, "laneId": 1, "position": 20.0, "speed": 25.0,
                  "isTransfer": False, "vehicleType": "car"},
            "c": {"edgeId": 3, "laneId": 2, "position": 30.0, "speed": 15.0,
                  "isTransfer": False, "vehicleType": "car"},
        }
        stats = vc.sample_zone_stats(second, 112.54, 60.0, {"a", "gone"})
        self.assertEqual(stats["zone_ids"], ["c"])
        self.assertEqual(stats["exited_count"], 1)
        self.assertAlmostEqual(stats["exited_mean_ms"], 25.0)
        self.assertEqual(stats["entered_count"], 1)
        self.assertAlmostEqual(stats["entered_mean_ms"], 15.0)
        self.assertAlmostEqual(stats["outside_mean_ms"], 25.0)
        # Zone -> connector (absent) -> outside: keep pending until reappearing.
        connector = {
            "a": {"edgeId": 3, "laneId": 1, "position": 10.0, "speed": 20.0,
                  "isTransfer": False, "vehicleType": "car"},
        }
        stats = vc.sample_zone_stats(connector, 112.54, 60.0, set(), set())
        self.assertEqual(stats["pending_exit_ids"], [])
        pending = set(stats["zone_ids"])
        absent = {"x": {"edgeId": 4, "laneId": 1, "position": 10.0, "speed": 25.0,
                        "isTransfer": False, "vehicleType": "car"}}
        stats = vc.sample_zone_stats(absent, 112.54, 60.0, pending, set())
        self.assertEqual(stats["exited_count"], 0, "连接器相不立即计出区")
        self.assertEqual(stats["pending_exit_ids"], ["a"])
        after = {"a": {"edgeId": 4, "laneId": 1, "position": 10.0, "speed": 26.0,
                       "isTransfer": False, "vehicleType": "car"}}
        stats = vc.sample_zone_stats(after, 112.54, 60.0, set(), {"a"})
        self.assertEqual(stats["exited_count"], 1)
        self.assertAlmostEqual(stats["exited_mean_ms"], 26.0)
        self.assertEqual(stats["pending_exit_ids"], [])

    def test_summarize_reports_target_broadcast_latency_and_missing_layers(self) -> None:
        segments = [
            {"start_s": 0, "end_s": 120, "limit_kmh": 108},
            {"start_s": 120, "end_s": 240, "limit_kmh": 60},
        ]
        series = [
            {"t_s": 1.0, "segment": 0, "speed_limit_kmh": 108, "target_kmh": 108.0,
             "broadcast_kmh": 108.0, "broadcast_time_s": 1.0,
             "zone_count": 2, "zone_mean_ms": 20.0, "over_limit_ratio": 1.0,
             "outside_count": 1, "lanes": {"3:1": {"count": 2, "speed_sum": 40.0, "over_limit": 2}},
             "types": {"car": {"count": 2, "speed_sum": 40.0, "over_limit": 2}}},
            {"t_s": 121.0, "segment": 1, "speed_limit_kmh": 60, "target_kmh": 60.0,
             "broadcast_kmh": 60.0, "broadcast_time_s": 121.0,
             "zone_count": 1, "zone_mean_ms": 15.0, "over_limit_ratio": 0.0,
             "outside_count": 0, "lanes": {"2:3": {"count": 1, "speed_sum": 15.0, "over_limit": 0}},
             "types": {"car": {"count": 1, "speed_sum": 15.0, "over_limit": 0}}},
            {"t_s": 122.0, "segment": 1, "speed_limit_kmh": 60, "target_kmh": None,
             "broadcast_kmh": None, "broadcast_time_s": None,
             "zone_count": 0, "zone_mean_ms": None, "over_limit_ratio": None,
             "outside_count": 0, "lanes": {}, "types": {}},
        ]
        result = vc.summarize(series, segments)
        first, second = result["segments"]
        self.assertEqual(first["target_delay_s"], 1.0)
        self.assertEqual(first["broadcast_delay_s"], 1.0)
        self.assertEqual(second["target_delay_s"], 1.0)
        self.assertEqual(second["broadcast_delay_s"], 1.0)
        self.assertAlmostEqual(first["zone_mean_ms"], 20.0)
        self.assertAlmostEqual(second["zone_mean_ms"], 15.0)
        self.assertAlmostEqual(first["over_limit_ratio_mean"], 1.0)
        # Missing target/broadcast rows remain visible as goods not delivered.
        empty = vc.summarize(series[2:], [segments[1]])
        self.assertIsNone(empty["segments"][0]["target_delay_s"])
        self.assertIsNone(empty["segments"][0]["broadcast_delay_s"])
        self.assertEqual(empty["segments"][0]["samples"], 1)
