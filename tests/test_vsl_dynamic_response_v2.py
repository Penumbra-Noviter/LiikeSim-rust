"""Tests for v2 Java repeat expansion and hidden-desktop Java launch support."""
from __future__ import annotations

import importlib.util
import os
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))
from benchmarks.experiments import hidden_desktop as hd
from benchmarks.experiments import server as sv

__all__ = []


def _load_v2():
    path = ROOT / "benchmarks/vsl/dynamic_response/v2/run.py"
    spec = importlib.util.spec_from_file_location("dynamic_response_v2_run", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class TestDynamicResponseV2(unittest.TestCase):
    def test_preregistration_repeats_tasks_and_unchanged_rules(self) -> None:
        mod = _load_v2()
        prereg = mod.load_preregistration()
        self.assertEqual(prereg["runs"]["java"]["repeats"],
                         [f"r{i}" for i in range(1, 10)])
        self.assertEqual(prereg["runs"]["rust"]["seeds"], ["default", "7", "17"])
        self.assertEqual(prereg["runs"]["expected_total_runs"], 24)
        tasks = mod.base.plan_tasks(prereg, 7310, 7000)
        self.assertEqual(len(tasks), 24)
        self.assertEqual(len({t["id"] for t in tasks}), 24)
        self.assertEqual(sum(t["engine"] == "java" for t in tasks), 18)
        self.assertEqual(sum(t["engine"] == "rust" for t in tasks), 6)
        arms = {a["id"]: a for a in prereg["arms"]}
        self.assertEqual([s["limit_kmh"] for s in arms["dyn"]["segments"]],
                         [108.0, 60.0, 108.0, 90.0, 108.0])
        self.assertEqual(prereg["launch"]["java"].count("hidden_desktop.py"), 1)
        v1 = mod.base.load_preregistration()
        self.assertEqual(prereg["decision"], v1["decision"])
        self.assertEqual(prereg["gates"][:1], v1["gates"][:1])
        self.assertEqual(prereg["network"], v1["network"])

    def test_input_fingerprints_include_launch_and_base_code(self) -> None:
        mod = _load_v2()
        with TemporaryDirectory() as tmp:
            d = Path(tmp)
            files = {}
            for name in ("net.xml", "exe", "jar", "java"):
                p = d / name
                p.write_bytes(b"x")
                files[name] = p
            inputs = mod.input_fingerprints(
                files["net.xml"], files["exe"], files["jar"], files["java"])
        self.assertIn("benchmarks/experiments/hidden_desktop.py", inputs["files"])
        self.assertIn("benchmarks/experiments/server.py", inputs["files"])
        self.assertIn("v1/run.py", inputs["files"])
        self.assertIn("v2/run.py", inputs["files"])
        self.assertEqual(inputs["jar"]["path"], str(files["jar"].resolve()))

    def test_start_server_hidden_desktop_flag_validation(self) -> None:
        with TemporaryDirectory() as tmp:
            d = Path(tmp)
            jar, java, cwd, log = d / "a.jar", d / "java.exe", d / "c", d / "s.log"
            for p in (jar, java):
                p.write_bytes(b"x")
            plain = sv.start_server("java", port=7071, cwd=cwd, log_path=log,
                                    jar=jar, java=java)
            self.assertFalse(plain.hidden_desktop)
            if os.name == "nt":
                hidden = sv.start_server("java", port=7071, cwd=cwd, log_path=log,
                                         jar=jar, java=java, hidden_desktop=True)
                self.assertTrue(hidden.hidden_desktop)
            else:
                with self.assertRaises(sv.ServerError):
                    sv.start_server("java", port=7071, cwd=cwd, log_path=log,
                                    jar=jar, java=java, hidden_desktop=True)
            exe, net = d / "e.exe", d / "n.xml"
            for p in (exe, net):
                p.write_bytes(b"x")
            with self.assertRaises(sv.ServerError):
                sv.start_server("rust", port=7072, cwd=cwd, log_path=log,
                                exe=exe, net_path=net, hidden_desktop=True)

    @unittest.skipUnless(os.name == "nt", "hidden desktop is Windows-only")
    def test_hidden_desktop_launch_runs_child_and_cleans_up(self) -> None:
        with TemporaryDirectory() as tmp:
            d = Path(tmp)
            log = d / "out.log"
            cmd = [os.environ.get("COMSPEC", "cmd.exe"), "/c", "echo hidden-ok"]
            proc = hd.launch_hidden_desktop(
                cmd, cwd=str(d), env={"SystemRoot": os.environ.get("SystemRoot", r"C:\Windows")},
                log_path=str(log))
            try:
                self.assertIn("LiikeSimHidden_", proc.desktop_name)
                self.assertEqual(proc.wait(timeout=10), 0)
                self.assertIsNotNone(proc.poll())
                self.assertIn("hidden-ok", log.read_text(encoding="utf-8", errors="replace"))
            finally:
                proc.cleanup()
                proc.cleanup()

    @unittest.skipIf(os.name == "nt", "non-Windows path")
    def test_hidden_desktop_rejects_non_windows(self) -> None:
        with self.assertRaises(OSError):
            hd.launch_hidden_desktop(["x"], cwd=".", env={}, log_path="x.log")
