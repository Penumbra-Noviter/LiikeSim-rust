from __future__ import annotations

import ast
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benchmarks" / "vsl"))
import cross_engine as xe
import sweep
from scripts.package_research import research_files

smoke = sweep.smoke


class ResearchKitTest(unittest.TestCase):
    def test_research_files_cover_highm_and_training_chain(self) -> None:
        files = research_files(ROOT)
        self.assertEqual(len(files), len(set(files)))
        required = {
            "benchmarks/vsl/sweep.py", "benchmarks/vsl/analyze.py",
            "benchmarks/vsl/preflight.py", "benchmarks/vsl/plan_contract.py",
            "benchmarks/vsl/run_contract.py", "benchmarks/vsl/task_executor.py",
            "benchmarks/vsl/task_record.py",
            "benchmarks/vsl/plan_defaults.json", "benchmarks/vsl/scenarios/catalog.json",
            "benchmarks/vsl/control_policy.py", "benchmarks/vsl/policy_runner.py",
            "benchmarks/vsl/cross_engine.py", "benchmarks/vsl/compare_engines.py",
            "benchmarks/experiments/cli.py", "benchmarks/experiments/formal.py",
            "benchmarks/experiments/hidden_desktop.py",
            "tools/e2e_restart_smoke.py", "tools/_proof_harness.py",
            "networks/highM.xml",
        }
        self.assertLessEqual(required, set(files))
        self.assertEqual([name for name in files if not (ROOT / name).is_file()], [])

    def test_packaged_relative_imports_resolve(self) -> None:
        files = set(research_files(ROOT))
        missing = []
        for name in sorted(files):
            path = ROOT / name
            if path.suffix != ".py":
                continue
            package = Path(name).parent.as_posix()
            tree = ast.parse(path.read_text(encoding="utf8"))
            for node in ast.walk(tree):
                if isinstance(node, ast.ImportFrom) and node.level == 1 and node.module:
                    target = f"{package}/{node.module.replace('.', '/')}.py"
                    if target not in files:
                        missing.append(target)
        self.assertEqual(missing, [])

    def test_runtime_defaults_use_canonical_network_and_env_override(self) -> None:
        self.assertEqual(smoke.DEFAULT_NET, ROOT / "networks" / "highM.xml")
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            first, second = base / "first.py", base / "second.py"
            second.write_text("x", encoding="utf8")
            self.assertEqual(smoke._resolve_default((base / "missing", second)), second)
            with patch.dict(os.environ, {"LIIKESIM_TEST_TRAINER": str(first)}):
                self.assertEqual(
                    smoke._resolve_default((base / "missing", second), "LIIKESIM_TEST_TRAINER"), first)

    def test_cross_engine_external_paths_prefer_sibling_then_env(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            kit = base / "kit"
            sibling = base / "jre" / "bin" / "java.exe"
            sibling.parent.mkdir(parents=True)
            sibling.write_bytes(b"j")
            with patch.object(xe, "ROOT", kit):
                self.assertEqual(
                    xe._resolve_external("LIIKESIM_TEST_UNSET", Path("jre/bin/java.exe"), Path("legacy")),
                    sibling)
            custom = base / "custom.exe"
            with patch.dict(os.environ, {"LIIKESIM_TEST_JAVA": str(custom)}):
                self.assertEqual(
                    xe._resolve_external("LIIKESIM_TEST_JAVA", Path("jre/bin/java.exe"), Path("legacy")),
                    custom)
