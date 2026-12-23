"""Offline regression tests for the fixed-speed matrix."""
from __future__ import annotations

import base64
import json
import sys
from argparse import Namespace
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/vsl"))
import sweep

__all__ = []


def _fixture() -> bytes:
    tags = ''.join(f'<carInput volume="{v}"/>' for v in (438, 1650, 438, 150, 500, 150))
    return base64.b64encode((tags + '<route volume="123"/>').encode())


class TestSweep(TestCase):
    """Protect the demand, launch and measurement contracts."""

    def test_net(self) -> None:
        """Scaling preserves all non-input volumes and cannot silently skip a source."""
        data = _fixture()
        self.assertEqual(sweep._net(data, 100), data)
        scaled = base64.b64decode(sweep._net(data, 75))
        self.assertEqual(scaled.count(b'volume="329"'), 2)
        self.assertIn(b'<route volume="123"/>', scaled)
        self.assertIn(b'volume="2063"', base64.b64decode(sweep._net(data, 125)))
        with self.assertRaises(ValueError):
            sweep._net(base64.b64encode(b"<root/>"), 100)

    def test_matrix(self) -> None:
        """All combinations are scheduled once. An existing output root is protected."""
        with TemporaryDirectory() as tmp:
            net = Path(tmp) / "data.xml"
            net.write_bytes(_fixture())
            args = ["sweep", "--out", str(Path(tmp) / "out"), "--jobs", "4", "--simulator-dir", tmp]
            for flag in ("--exe", "--python", "--trainer", "--net"):
                args.extend([flag, str(net)])
            with patch.object(sys, "argv", args), patch.object(sweep, "_run") as run:
                self.assertEqual(sweep.main(), 0)
                self.assertEqual(run.call_count, 54)
                self.assertEqual({c.args[1] for c in run.call_args_list}, set(sweep.CASES))
                self.assertEqual({c.args[2] for c in run.call_args_list}, set(range(7210, 7214)))
                with self.assertRaises(FileExistsError):
                    sweep.main()

    def test_launch(self) -> None:
        """Seed the isolated server only, release it on failure and reject busy ports."""
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            (out / "d100.xml").write_bytes(_fixture())
            args = Namespace(exe=out, python=out, trainer=out, simulator_dir=out)
            with patch.object(sweep.smoke, "_port_open", return_value=False) as busy, \
                    patch.object(sweep.smoke, "_wait_port", return_value=True), \
                    patch.object(sweep.smoke, "_kill_tree") as stop, \
                    patch.object(sweep.subprocess, "Popen") as server, \
                    patch.object(sweep.subprocess, "run") as client, \
                    patch.object(sweep, "_validate", return_value={"downstream_exit_count": 9, "mean_reward": 1}):
                server.return_value.poll.return_value = None
                sweep._run(out, (100, "7", 60), 7100, args)
                self.assertEqual(server.call_args.kwargs["env"]["LS_SEED"], "7")
                self.assertNotIn("LS_SEED", client.call_args.kwargs["env"])
                cmd = client.call_args.args[0]
                self.assertEqual(cmd[cmd.index("--fixed_speed_limit") + 1], "60")
                client.side_effect = TimeoutError
                with self.assertRaises(TimeoutError):
                    sweep._run(out, (100, "default", 80), 7100, args)
                self.assertNotIn("LS_SEED", server.call_args.kwargs["env"])
                self.assertEqual(stop.call_count, 2)
                busy.return_value = True
                with self.assertRaisesRegex(RuntimeError, "busy port"):
                    sweep._run(out, (100, "17", 90), 7100, args)
                self.assertEqual(server.call_count, 2)

    def test_invalid_steps(self) -> None:
        """Reject truncated, non-finite or misconfigured runs before aggregation."""
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            status = root / "status.json"
            status.write_text('{"status":"complete","episodes":1,"episodes_total":1}', encoding="utf8")
            config = dict(mode="fixed", throughput_edge=4, time_step=0.1, preheat=180, ctr_period=30,
                          max_sim_time=3600, fixed_speed_limit=108, init_speed=108, seed=42, rsu_id="RSU_1")
            (root / "config.json").write_text(json.dumps(config), encoding="utf8")
            (root / "episodes.csv").write_text("episode\n1\n", encoding="utf8")
            (root / "windows.jsonl").write_text("", encoding="utf8")
            for value, expected in (("nan", "bad step"), ("0.1", "step/window")):
                (root / "simulation_steps.csv").write_text(
                    f"step,status,error,simulation_time_after_s\n1,ok,,{value}\n", encoding="utf8")
                with self.assertRaisesRegex(ValueError, expected):
                    sweep._validate(root, 108)
            with self.assertRaisesRegex(ValueError, "configuration"):
                sweep._validate(root, 60)
            status.write_text('{"status":"failed"}', encoding="utf8")
            with self.assertRaisesRegex(ValueError, "incomplete"):
                sweep._validate(root, 108)
