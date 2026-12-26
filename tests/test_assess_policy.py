"""End-to-end offline assessment with synthetic observer directories only."""
from __future__ import annotations

import hashlib
import io
import json
import sys
from contextlib import redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/vsl"))
import assess_policy as ap
import scenario_library as sl

__all__ = []


def _write(path: Path, value: object) -> None:
    path.write_text(json.dumps(value), encoding="utf8")


def _matrix(root: Path, winner90: bool = False) -> list[Path]:
    scenes = sl.load_catalog(ap.CATALOG)["scenarios"]
    paths = []
    for s in scenes:
        test = s["split"] == "test"
        arms = [108] + ([90] if not test or winner90 else []) + ([None] if test else [])
        for speed in arms:
            policy = ({"type": "fixed", "speed_kmh": speed} if speed else
                      {"type": "feedback", "low_ms": 14, "high_ms": 17})
            name = f"fixed-{speed}" if speed else "feedback-14-17"
            path = root / (s["id"] + name)
            paths.append(path)
            path.mkdir()
            net = path / f"sc{s['id']}.xml"
            net.write_bytes(s["id"].encode())
            timing = dict(preheat_s=180, max_s=3600, window_s=30, throughput_edge=4)
            _write(path / "config.json", dict(
                schema_version=1, scenario=s, scenario_id=s["id"], policy=policy, policy_id=name,
                ls_seed=s["interaction_seed"], demand_seed=s["demand_seed"], repeat=1,
                exe_sha256="a"*64, net_sha256=hashlib.sha256(net.read_bytes()).hexdigest(),
                source_policy_log=None if speed else "source/windows.jsonl", **timing))
            cuts = [0,180,3600] if speed else [0, *range(180,3601,30)]
            _write(path / "schedule.json", {"segments": [
                dict(start_s=a, end_s=b, limit_kmh=(speed if a and speed else 108))
                for a,b in zip(cuts,cuts[1:])]})
            _cost(path, 98 if not speed else 99 if speed == 90 and winner90 else 100)
    return paths


def _cost(path: Path, total: float, exits: int = 100) -> None:
    pending = total - 10
    _write(path / "observer.json", dict(dt_s=0.1, control_ticks=34200,
        queue_mean_m=0, queue_p95_m=0, queue_max_m=0,
        preheat_s=180, max_s=3600, window_s=30, throughput_edge=4,
        vehicle_seconds_control=10, pending_vehicle_seconds=pending))
    windows = [dict(start_s=i, end_s=i+30, vehicle_seconds=10 if i == 180 else 0,
                    entered=100 if i == 180 else 0, remaining=0,
                    queue_mean_m=0, queue_p95_m=0, queue_max_m=0,
                    pending_vehicle_seconds=pending if i == 180 else 0,
                    exits=exits if i == 180 else 0, edge4_travel_time_sum_s=0)
               for i in range(0,3600,30)]
    trips = [dict(vehicle_id=str(j), entry_tick=1801, exit_tick=1802, completed=True,
                  duration_s=0.1, exited_throughput_edge=j < exits) for j in range(100)]
    for key, data in (("windows", windows), ("trips", trips)):
        (path / f"{key}.jsonl").write_text("\n".join(map(json.dumps,data)), encoding="utf8")


class AssessmentTests(TestCase):
    def setUp(self) -> None:
        """Prepare complete pairs with a validation tie."""
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.paths = _matrix(Path(temp.name))

    def _run(self, paths: list[Path], expected: str) -> dict:
        stream = io.StringIO()
        with redirect_stdout(stream):
            code = ap.main(list(map(str, paths)))
        result = json.loads(stream.getvalue())
        self.assertEqual(result["verdict"], expected, result["reason"])
        self.assertEqual(code, 2 if expected == "invalid" else 0)
        return result

    def test_selection_and_total_cost(self) -> None:
        """The frozen reference survives a tie or a lower-cost validation winner."""
        result = self._run(self.paths[::-1], "benefit")
        self.assertEqual(result["validation_winner"], "fixed-108")
        self.assertEqual(result["primary"]["low"], 2)
        self.assertEqual(result["primary"]["n"], 6)
        with TemporaryDirectory() as temp:
            result = self._run(_matrix(Path(temp), True), "benefit")
        self.assertEqual(result["validation_winner"], "fixed-90")
        self.assertAlmostEqual(result["secondary"]["mean"], 100/99)
        self.assertEqual(result["primary"]["mean"], 2)

    def test_cutoffs(self) -> None:
        """Check strict cost, inclusive exit guard and a straddling interval."""
        arms = self.paths[7::2]
        _cost(arms[0], 98, 98)
        self._run(self.paths, "benefit")
        _cost(arms[0], 98, 97)
        self._run(self.paths, "no_engineering_benefit")
        self._run(self.paths[:-1], "invalid")
        _cost(arms[0], 110)
        self._run(self.paths, "inconclusive")
        for arm in arms:
            _cost(arm, 99)
        self._run(self.paths, "no_engineering_benefit")
        with patch.object(ap.ta, "paired_stats", return_value={"low": None, "high": None}):
            self._run(self.paths, "inconclusive")

    def test_invalid_pairing(self) -> None:
        """Reject missing arms, repeated runs and metadata that only looks matched."""
        self._run(self.paths + self.paths[:1], "invalid")
        self._run(self.paths[1:], "invalid")
        config = self.paths[1] / "config.json"
        data = json.loads(config.read_text(encoding="utf8"))
        for key, bad in dict(scenario_id="dev", scenario={}, ls_seed="1", demand_seed="1",
                             max_s=360, policy={}, policy_id="forged", exe_sha256="f"*64,
                             repeat=True, net_sha256="a").items():
            with self.subTest(key=key):
                _write(config, dict(data, **{key:bad}))
                self._run(self.paths, "invalid")

    def test_bad_accounting(self) -> None:
        """Never silently coerce booleans, NaNs, bad ledgers or forged schedules."""
        folder = self.paths[0]
        obs = folder / "observer.json"
        valid = json.loads(obs.read_text(encoding="utf8"))
        for value in (True, float("nan"), -1, 91):
            _write(obs, dict(valid, pending_vehicle_seconds=value))
            self._run(self.paths, "invalid")
        _cost(folder,100,0)
        self._run(self.paths, "invalid")
        _cost(folder,100)
        _write(folder / "schedule.json", {"segments":[]})
        self._run(self.paths, "invalid")
        with patch.object(ap, "CATALOG", obs):
            self._run(self.paths, "invalid")

    def test_local_artifacts(self) -> None:
        """Reject an inconsistent network, exit count, or impossible action jump."""
        first = self.paths[0]
        xml = next(first.glob("*.xml"))
        original = xml.read_bytes()
        xml.write_bytes(b"wrong network")
        self._run(self.paths, "invalid")
        xml.write_bytes(original)
        feedback = self.paths[7]
        windows = feedback / "windows.jsonl"
        lines = windows.read_text(encoding="utf8").splitlines()
        lines[6] = json.dumps(dict(json.loads(lines[6]), exits=97))
        windows.write_text("\n".join(lines), encoding="utf8")
        self._run(self.paths, "invalid")
        lines[6] = json.dumps(dict(json.loads(lines[6]), exits=100, start_s=181))
        windows.write_text("\n".join(lines), encoding="utf8")
        self._run(self.paths, "invalid")
        _cost(feedback, 98)
        schedule = feedback / "schedule.json"
        segments = json.loads(schedule.read_text(encoding="utf8"))
        segments["segments"][1]["limit_kmh"] = 60
        _write(schedule, segments)
        self._run(self.paths, "invalid")

    def test_lower_bound_equal_to_cutoff(self) -> None:
        """Only a strictly positive margin above the registered line is enough."""
        with patch.object(ap.ta, "paired_stats", return_value={"low": 1, "high": 2}):
            self._run(self.paths, "inconclusive")

    def test_window_ledger_and_finite_numbers(self) -> None:
        """Even compensating errors or corruption outside the cost columns invalidate a run."""
        run = ap.ta.load_run(self.paths[0])
        for row, key, value in [
            (run["windows"][-1], "remaining", 999999),
            (run["windows"][6], "edge4_travel_time_sum_s", float("nan")),
            (run["observer"], "queue_mean_m", -1),
            (run["windows"][0], "queue_p95_m", -1),
            (run["windows"][6], "entered", 99),
            (run["trips"][1], "vehicle_id", "0"),
            (run["trips"][0], "duration_s", float("inf")),
            (run["trips"][0], "last_speed_ms", float("nan")),
        ]:
            with self.subTest(key=key), patch.dict(row, {key: value}), self.assertRaises(ValueError):
                ap._metrics(run)
        for key in ("exits", "vehicle_seconds"):
            a, b = run["windows"][6:8]
            with patch.dict(a, {key: a[key]-1}), patch.dict(b, {key: 1}), self.assertRaises(ValueError):
                ap._metrics(run)

    def test_exact_boundary_and_unfinished_trip(self) -> None:
        """A final-tick entry is visible, a final-tick departure is absent."""
        run = ap.ta.load_run(self.paths[0])
        run["trips"].extend([
            dict(vehicle_id="end", entry_tick=35999, exit_tick=36000, completed=True,
                 duration_s=0.1, exited_throughput_edge=True),
            dict(vehicle_id="stay", entry_tick=35700, exit_tick=None, completed=False,
                 duration_s=None, exited_throughput_edge=False)])
        run["windows"][-2].update(entered=1, remaining=1, vehicle_seconds=0.1)
        run["windows"][-1].update(entered=1, remaining=1, vehicle_seconds=30.1, exits=1)
        run["observer"]["vehicle_seconds_control"] = 40.2
        self.assertEqual(ap._metrics(run)["exits"], 101)
        for bad in ({"exited_throughput_edge": True}, {"duration_s": 0.0}):
            with patch.dict(run["trips"][-1], bad), self.assertRaises(ValueError):
                ap._metrics(run)
