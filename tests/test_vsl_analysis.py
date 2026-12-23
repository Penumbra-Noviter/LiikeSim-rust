"""Fail closed when an observer and a socket run do not agree."""
from __future__ import annotations

import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/vsl"))
import analyze

__all__ = []


class TestAnalysis(TestCase):
    """Check cross-run joins and paired calculations."""

    def test_replay_and_export(self) -> None:
        """Test the real CLI wiring with a small three-seed panel and a stub observer."""
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            observer = root / "observer"
            observer.write_bytes(b"sample")
            cases = [(100, seed, 108) for seed in ("7", "default", "17")]
            args = ["analyze", tmp]
            with patch.object(analyze.sweep, "CASES", cases), patch.object(analyze, "OBSERVER", observer), \
                    patch.object(analyze.subprocess, "run") as proc, patch.object(sys, "argv", args + ["--replay"]):
                proc.return_value.stdout = b"{}"
                analyze.main()
                self.assertEqual(proc.call_count, 3)
                self.assertEqual(len(list((root / "replay").glob("*.jsonl"))), 3)
                self.assertTrue((root / "replay/observer.sha256").is_file())
                seeds = {call.kwargs["env"].get("LS_SEED") for call in proc.call_args_list}
                self.assertEqual(seeds, {"7", "17", None})
            rows = [dict(demand_pct=d, seed=s, speed_kmh=v, exits=40) for d, s, v in cases]
            with patch.object(analyze.sweep, "CASES", cases), patch.object(sys, "argv", args), \
                    patch.object(analyze, "_row", side_effect=rows * 2):
                analyze.main()
                self.assertNotIn("__CASES__", (root / "dashboard.html").read_text(encoding="utf8"))
                self.assertEqual(len((root / "cases.csv").read_text(encoding="utf8").splitlines()), 4)
                self.assertIn("exits_delta", (root / "summary.csv").read_text(encoding="utf8"))
                with self.assertRaises(FileExistsError):
                    analyze.main()

    def test_window_match(self) -> None:
        """Opposite errors cancel in totals but must fail per-window reconciliation."""
        obs = [dict(end=t, count=1, edge_s=12, trip_ticks=450, entered=1,
                    remaining=2, pending_sum=600, pending_peak=3, pending_end=2,
                    lane_max_m=[5]*300) for t in range(210, 3601, 30)]
        client = [dict(window_end=x["end"], downstream_exit_count=1,
                       downstream_exit_travel_time_sum_s=12.0) for x in obs]
        measures = analyze._join(obs, client)
        self.assertEqual(measures["trip_s"], 45)
        self.assertEqual(measures["pending_mean"], 2)
        self.assertEqual(measures["queue_p95_m"], 5)
        with self.assertRaises(ValueError):
            analyze._join(obs[:-1], client)
        for k in ("count", "edge_s", "end"):
            with self.subTest(field=k):
                changed = [dict(x) for x in obs]
                changed[0][k] += 1
                changed[1][k] -= 1
                with self.assertRaises(ValueError):
                    analyze._join(changed, client)

    def test_pairs(self) -> None:
        """Use seed identities for paired wins and protect against repeated seeds."""
        rows = [dict(demand_pct=75, speed_kmh=v, seed=s, exits=n)
                for v, seeds, counts in [(108, ("default", "7", "17"), (4, 9, 20)),
                                         (90, ("17", "7", "default"), (15, 8, 4))]
                for s, n in zip(seeds, counts)]
        lower, baseline = analyze._summarize(rows)
        self.assertEqual(lower["exits_delta"], -2)
        self.assertEqual(lower["exits_lower"], 2)
        self.assertEqual(lower["exits_higher"], 0)
        self.assertEqual(baseline["exits_delta"], 0)
        with self.assertRaises(ValueError):
            analyze._summarize(rows[:-1] + [rows[-2]])
