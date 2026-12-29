"""M5a/M5b/M5c wireless validation tooling tests (T-1177–T-1179)."""
from __future__ import annotations

import contextlib
import inspect
import io
import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / "benchmarks" / "wireless"), str(ROOT / "tools")]
import analysis  # noqa: E402
import m5_compare  # noqa: E402
import m5_perf  # noqa: E402
import m5_policy  # noqa: E402

__all__ = []


def _table(rate: float = 0.5, accepted: int = 5) -> list[dict]:
    return [{"bin_start": 0.0, "bin_end": 10.0, "attempts": 10, "accepted": accepted,
             "accept_rate": rate, "mean_delay_us": 300.0}]


def _window(action: int = 5, reward: float = 1.0, merge_speed: float = 15.0,
            missing_merge: bool = False, received: int = 10) -> dict:
    valid = {"vslDensityVehPerKmLane": True, "vslMeanSpeedMs": True,
             "rampDensityVehPerKmLane": True, "mergeDensityVehPerKmLane": True,
             "mergeMeanSpeedMs": not missing_merge, "downstreamMeanSpeedMs": True,
             "lastTargetSpeedLimitKmh": True}
    obs = {"vslDensityVehPerKmLane": 1.0, "vslMeanSpeedMs": 10.0,
           "rampDensityVehPerKmLane": 2.0, "mergeDensityVehPerKmLane": 3.0,
           "mergeMeanSpeedMs": None if missing_merge else merge_speed,
           "downstreamMeanSpeedMs": 12.0, "receivedBsmCount": received,
           "validBsmCount": received - 1, "staleBsmCount": 0, "expiredVehicleCount": 0}
    return {"event": "window", "action": action, "speed_limit_kmh": 108.0, "reward": reward,
            "observation": obs,
            "encoding": {"valid": valid, "clipped": {k: False for k in valid}},
            "window_start": 180.0, "window_end": 210.0, "downstream_exit_count": 1,
            "stop_event_count": 0}


class TestM5Perf(TestCase):
    def test_parse_stats_and_aggregate(self) -> None:
        text = "# mode=phy_mac rsu=RSU_1 end_time=1 dt=0.1 bin_m=10\n# stats enqueued=2 tx_started=1\n"
        self.assertEqual(m5_perf.parse_stats(text), {"enqueued": 2, "tx_started": 1})
        for bad in ("", "# stats enqueued=2 enqueued=3", "# stats enqueued=x", "# stats a=1\n# stats b=2"):
            with self.assertRaises(ValueError):
                m5_perf.parse_stats(bad)
        agg = m5_perf.aggregate_rows(_table(0.5, 5))
        self.assertEqual((agg["attempts"], agg["accepted"], agg["accept_rate"],
                          agg["mean_delay_us"]), (10, 5, 0.5, 300.0))
        empty = m5_perf.aggregate_rows([{"attempts": 0, "accepted": 0,
                                         "accept_rate": None, "mean_delay_us": None}])
        self.assertIsNone(empty["accept_rate"])
        self.assertIsNone(empty["mean_delay_us"])

    def test_durations_and_public_docstrings(self) -> None:
        self.assertEqual(m5_perf._parse_durations(["30,300", " 600 "]), [30.0, 300.0, 600.0])
        for bad in ("0", "-1", "nan", ""):
            with self.assertRaises(ValueError):
                m5_perf._parse_durations([bad])
        for module in (m5_perf, m5_compare, m5_policy):
            for name in module.__all__:
                self.assertTrue(inspect.getdoc(getattr(module, name)),
                                f"{module.__name__}.{name} missing docstring")


class TestM5Compare(TestCase):
    def test_java_record_and_skip_java_main(self) -> None:
        meta = {key: 1 for key in m5_compare._JAVA_META_KEYS}
        meta["irrelevant"] = "x"
        record = m5_compare.java_run_record(meta)
        self.assertEqual(set(record), set(m5_compare._JAVA_META_KEYS))
        names = ("base", "obu_tx10", "rsu_tx10")
        fake_meta = {"variants": {n: {} for n in names}}
        fake_meta["variants"]["base"] = {"decoded": "base.xml", "encoded": "base.b64"}
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "base.xml").write_text("<root/>", encoding="utf-8")
            probe = root / "probe.exe"
            probe.write_bytes(b"x")
            with patch.object(m5_compare.variants, "generate", return_value=fake_meta), \
                    patch.object(m5_compare.experiment, "run_probe",
                                 side_effect=lambda exe, xml, mode, end_time: (_table(0.5), 0.1, f"raw-{mode}")), \
                    contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(m5_compare.main(["--base", str(root / "base.xml"),
                                                  "--out-dir", str(root / "o"), "--probe-exe", str(probe),
                                                  "--modes", "ideal,phy_mac", "--skip-java"]), 0)
            summary = json.loads((root / "o" / "summary.json").read_text(encoding="utf-8"))
            self.assertEqual(summary["schema"], 1)
            self.assertEqual(set(summary["rust"]), {"ideal", "phy_mac"})
            self.assertEqual(summary["java"]["runs"], [])
            self.assertEqual(summary["comparisons_java_vs_rust"], {})
            self.assertTrue((root / "o" / "rust_ideal.txt").is_file())

    def test_rejects_bad_modes_and_repeats(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            with self.assertRaises(ValueError):
                m5_compare.main(["--base", str(root / "x.xml"), "--out-dir", str(root / "o"),
                                 "--modes", "ideal,ideal", "--skip-java"])
            with self.assertRaises(ValueError):
                m5_compare.main(["--base", str(root / "x.xml"), "--out-dir", str(root / "o"),
                                 "--repeats", "0", "--skip-java"])
            with self.assertRaises(ValueError):
                m5_compare.main(["--base", str(root / "x.xml"), "--out-dir", str(root / "o"),
                                 "--modes", "full", "--skip-java"])


class TestM5Policy(TestCase):
    def test_summarize_windows_and_compare(self) -> None:
        records = [{"event": "reset"}, _window(merge_speed=15.0, missing_merge=True),
                   _window(action=4, merge_speed=13.0, received=8)]
        summary = m5_policy.summarize_windows(records)
        self.assertEqual(summary["windows"], 2)
        self.assertEqual(summary["missing_by_field"]["mergeMeanSpeedMs"], 1)
        self.assertAlmostEqual(summary["missing_fraction"], 1 / 12)
        self.assertEqual(summary["actions"], [5, 4])
        self.assertEqual(summary["reward_sum"], 2.0)
        base = {"per_window": summary["per_window"], "reward_sum": summary["reward_sum"],
                "downstream_exit_count": summary["downstream_exit_count"],
                "received_bsm_sum": summary["received_bsm_sum"],
                "missing_fraction": summary["missing_fraction"],
                "missing_by_field": summary["missing_by_field"]}
        other_summary = m5_policy.summarize_windows(
            [{"event": "reset"}, _window(action=5, merge_speed=15.0),
             _window(action=5, merge_speed=12.0, received=6)])
        other = {"per_window": other_summary["per_window"],
                 "reward_sum": other_summary["reward_sum"],
                 "downstream_exit_count": other_summary["downstream_exit_count"],
                 "received_bsm_sum": other_summary["received_bsm_sum"],
                 "missing_fraction": other_summary["missing_fraction"],
                 "missing_by_field": other_summary["missing_by_field"]}
        cmp = m5_policy.compare_runs(base, other)
        self.assertTrue(cmp["window_count_match"])
        self.assertEqual(cmp["action_diff_windows"], 1)
        self.assertEqual(cmp["first_action_diff_window"], 1)
        self.assertEqual(cmp["received_bsm_sum_delta"], -2)
        self.assertAlmostEqual(cmp["field_diffs"]["mergeMeanSpeedMs"]["mean_abs_diff"], 1.0)

    def test_summarize_windows_rejects_bad_logs(self) -> None:
        with self.assertRaises(ValueError):
            m5_policy.summarize_windows([_window()])
        with self.assertRaises(ValueError):
            m5_policy.summarize_windows([{"event": "reset"}])
        bad = _window()
        bad["encoding"] = {"valid": {"only": True}, "clipped": {"only": False}}
        with self.assertRaises(ValueError):
            m5_policy.summarize_windows([{"event": "reset"}, _window(), bad])

    def test_policy_runner_command_and_requires_ideal(self) -> None:
        cmd = m5_policy.policy_runner_command(
            "runner.py", out_dir="o", net="net.xml", policy="feedback", mode="phy_mac",
            ls_seed="7", ls_demand_seed="7", client_seed=42, port=7311, exe="sim.exe")
        self.assertIn("--wireless-mode", cmd)
        self.assertEqual(cmd[cmd.index("--wireless-mode") + 1], "phy_mac")
        self.assertEqual(cmd[cmd.index("--policy") + 1], "feedback")
        with self.assertRaises(ValueError):
            m5_policy.policy_runner_command("r.py", out_dir="o", net="n", policy="bad",
                                            mode="ideal", ls_seed="1", ls_demand_seed="1",
                                            client_seed=1, port=1, exe="e")
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "net.xml").write_text("<root/>", encoding="utf-8")
            (root / "sim.exe").write_bytes(b"x")
            with self.assertRaises(ValueError):
                m5_policy.main(["--out-dir", str(root / "o"), "--net", str(root / "net.xml"),
                                "--exe", str(root / "sim.exe"), "--modes", "phy"])

    def test_policy_runner_has_wireless_mode_flag(self) -> None:
        sys.path.insert(0, str(ROOT / "benchmarks" / "vsl"))
        import policy_runner as pr  # noqa: E402
        parser_source = inspect.getsource(pr.main)
        self.assertIn("--wireless-mode", parser_source)
        self.assertIn("LS_WIRELESS_MODE", inspect.getsource(pr.run_network))


class TestAggregateRowHelper(TestCase):
    def test_analysis_aggregate_rows(self) -> None:
        rows = _table(0.5, 5)
        self.assertEqual(analysis.aggregate_rows(rows)["accepted"], 5)
