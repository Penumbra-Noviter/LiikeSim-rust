"""Contracts for per-vehicle VSL diagnostics and short-probe reconciliation."""
from __future__ import annotations

import copy
import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/vsl"))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import vsl_diagnostics as vd  # noqa: E402


def _vehicle(vehicle_id: str, *, edge: int, lane: int, pos: float, speed: float,
             in_zone: bool, latched: bool, type_id: int = 3,
             leader_gap: float | None = None, on_road: bool = True) -> dict:
    return {"id": vehicle_id, "edge": edge, "lane": lane, "position": pos,
            "speed_ms": speed, "type_id": type_id, "in_zone": in_zone,
            "latched": latched, "on_road_phase": on_road, "leader_gap_m": leader_gap,
            "type_cap_ms": 60.0 / 3.6 if latched else 33.33}


def _sample(t: float, segment: int, limit: float, broadcast_time: float | None,
            vehicles: list[dict]) -> dict:
    return {"type": "sample", "t_s": t, "segment": segment, "command_kmh": limit,
            "rsu": {"has_target": True, "target_kmh": limit,
                    "has_broadcast": broadcast_time is not None,
                    "last_broadcast_kmh": limit if broadcast_time is not None else 0.0,
                    "last_broadcast_time": broadcast_time if broadcast_time is not None else 0.0},
            "vehicles": vehicles}


def _meta(segments: list[dict] | None = None) -> dict:
    return {"type": "meta", "schema_version": 1, "dt_s": 0.1, "sample_dt_s": 1.0,
            "end_s": 20.0, "road2_length_m": 112.54,
            "segments": segments or [
                {"start_s": 0.0, "end_s": 10.0, "limit_kmh": 108.0},
                {"start_s": 10.0, "end_s": 20.0, "limit_kmh": 60.0},
            ]}


class TestVslDiagnostics(TestCase):
    def test_schedule_validation_is_contiguous_and_grid_checked(self) -> None:
        self.assertEqual(vd.validate_schedule(vd.DEFAULT_SCHEDULE)[1]["limit_kmh"], 60.0)
        self.assertEqual(len(vd.validate_schedule({"segments": vd.MULTI_SWITCH_SCHEDULE})), 5)
        bad = [
            [], {}, {"segments": []},
            [{"start_s": 0, "end_s": 10, "limit_kmh": 108},
             {"start_s": 11, "end_s": 20, "limit_kmh": 60}],
            [{"start_s": 0, "end_s": 10, "limit_kmh": True}],
            [{"start_s": 0, "end_s": 10, "limit_kmh": -1}],
            [{"start_s": 0.05, "end_s": 10, "limit_kmh": 60}],
            [{"start_s": 0, "end_s": 10, "limit_kmh": 60, "extra": 1}],
        ]
        for item in bad:
            with self.subTest(item=item), self.assertRaises(ValueError):
                vd.validate_schedule(item)

    def test_summary_tracks_layers_coverage_strata_and_missing(self) -> None:
        samples = []
        for t in range(1, 11):
            samples.append(_sample(t, 0, 108.0, 1.0, [
                _vehicle("a", edge=3, lane=1, pos=30.0, speed=15.0, in_zone=True, latched=True),
                _vehicle("b", edge=3, lane=1, pos=20.0, speed=12.0, in_zone=True, latched=True,
                         leader_gap=5.0),
                _vehicle("c", edge=2, lane=3, pos=105.0, speed=20.0, type_id=4,
                         in_zone=True, latched=False),
                _vehicle("d", edge=1, lane=1, pos=10.0, speed=25.0, in_zone=False, latched=False),
            ]))
        for t in range(11, 16):
            vehicles = [
                _vehicle("a", edge=3, lane=1, pos=30.0,
                         speed=15.0 if t == 11 else (18.0 if t == 12 else 22.0),
                         in_zone=t == 11, latched=t == 11),
                _vehicle("b", edge=3, lane=1, pos=20.0, speed=12.0 if t < 13 else 10.0,
                         in_zone=True, latched=True, leader_gap=5.0),
                _vehicle("e", edge=3, lane=2, pos=10.0, speed=14.0 if t < 13 else 10.0,
                         in_zone=True, latched=t >= 12),
            ]
            if t == 14:
                vehicles.append(_vehicle("f", edge=3, lane=2, pos=50.0, speed=16.0,
                                         in_zone=True, latched=True))
            if t == 15:
                vehicles.append(_vehicle("g", edge=3, lane=2, pos=40.0, speed=16.0,
                                         in_zone=True, latched=True))
            samples.append(_sample(t, 1, 60.0, 11.0, vehicles))
        summary = vd.summarize_trace(_meta(), samples)
        first, second = summary["segments"]
        self.assertEqual((first["command_first_s"], first["broadcast_time_s"],
                          first["broadcast_delay_from_command_s"]), (1.0, 1.0, 0.0))
        self.assertEqual(second["broadcast_time_s"], 11.0)
        self.assertEqual(first["apply_events"], 2)
        self.assertEqual((second["zone_vehicle_samples"], second["latched_zone_samples"]), (13, 12))
        self.assertAlmostEqual(second["latched_coverage_ratio"], 12 / 13)
        self.assertEqual(first["lane_strata"]["3:1"]["zone_samples"], 20)
        self.assertEqual(first["following_strata"]["following"]["zone_samples"], 10)
        self.assertEqual(first["following_strata"]["free"]["zone_samples"], 20)
        self.assertIn("4", first["type_strata"])
        self.assertEqual((second["apply_events"], second["clear_events"]), (3, 1))
        self.assertEqual(second["apply_delay_from_zone_entry_s"]["n"], 3)
        self.assertEqual(second["apply_delay_from_zone_entry_s"]["max"], 1.0)
        self.assertEqual(second["clear_type_cap_restored"], {"n": 1, "restored": 1})
        self.assertAlmostEqual(second["apply_speed_change_1s"]["mean"], -4.0)
        self.assertAlmostEqual(second["clear_speed_change_1s"]["mean"], 4.0)
        self.assertEqual(summary["coverage"]["unique_applied_vehicles"], 5)
        missing = summary["missing"]
        self.assertIn("unobservable", missing["obu_receive"])
        self.assertIn("c", missing["never_latched_in_zone"])
        self.assertIn("f", missing["disappeared_while_latched"])
        self.assertIn("g", missing["latched_at_trace_end"])
        self.assertEqual((summary["sample_resolution_s"],
                          summary["broadcast_time_resolution_s"]), (1.0, 1.0))

    def test_empty_zone_reports_null_ratios_without_zero_fill(self) -> None:
        samples = [_sample(1.0, 0, 108.0, 1.0, [
            _vehicle("d", edge=1, lane=1, pos=10.0, speed=25.0, in_zone=False, latched=False),
        ])]
        meta = _meta([{"start_s": 0.0, "end_s": 10.0, "limit_kmh": 108.0}])
        meta["end_s"] = 10.0
        cell = vd.summarize_trace(meta, samples)["segments"][0]
        self.assertEqual(cell["zone_vehicle_samples"], 0)
        self.assertIsNone(cell["latched_coverage_ratio"])
        self.assertIsNone(cell["zone_mean_speed_ms"])
        self.assertEqual(cell["apply_delay_from_zone_entry_s"], {"n": 0, "mean": None})

    def test_reconciliation_on_one_second_grid_and_mismatch_detection(self) -> None:
        samples = [
            _sample(float(t), 0, 108.0, 1.0, [
                _vehicle("a", edge=3, lane=1, pos=10.0 + t, speed=20.0,
                         in_zone=True, latched=t >= 2),
                _vehicle("b", edge=2, lane=3, pos=105.0, speed=25.0, type_id=4,
                         in_zone=True, latched=False),
            ]) for t in range(1, 11)
        ]
        meta = _meta([{"start_s": 0.0, "end_s": 10.0, "limit_kmh": 108.0}])
        meta["end_s"] = 10.0
        derived = vd.coverage_like_summary(meta, samples)
        self.assertEqual((derived["segments"][0]["samples"],
                          derived["segments"][0]["zone_samples_total"]), (10, 20))
        payload = {"summary": copy.deepcopy(derived)}
        self.assertTrue(vd.compare_with_coverage(meta, samples, payload)["ok"])
        payload["summary"]["segments"][0]["zone_mean_ms"] += 0.01
        result = vd.compare_with_coverage(meta, samples, payload)
        self.assertFalse(result["ok"])
        self.assertEqual(result["differences"][0]["field"], "zone_mean_ms")

    def test_trace_reader_rejects_bad_schema_and_non_monotonic_time(self) -> None:
        meta = _meta([{"start_s": 0.0, "end_s": 10.0, "limit_kmh": 108.0}])
        meta["end_s"] = 10.0
        samples = [_sample(float(t), 0, 108.0, 1.0, []) for t in range(1, 11)]
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "trace.jsonl"
            path.write_text(json.dumps(meta) + "\n" + "\n".join(
                json.dumps(s) for s in samples) + "\n", encoding="utf8")
            self.assertEqual(len(vd.read_trace(path)[1]), 10)
            path.write_text(json.dumps(meta) + "\n" + "\n".join(
                json.dumps(s) for s in samples + [samples[-1]]) + "\n", encoding="utf8")
            with self.assertRaises(ValueError):
                vd.read_trace(path)
            path.write_text(json.dumps(meta) + "\n" + json.dumps(samples[0]) + "\n",
                            encoding="utf8")
            with self.assertRaises(ValueError):
                vd.read_trace(path)
            bad = dict(meta, sample_dt_s=0.05)
            path.write_text(json.dumps(bad) + "\n" + "\n".join(
                json.dumps(s) for s in samples) + "\n", encoding="utf8")
            with self.assertRaises(ValueError):
                vd.read_trace(path)
