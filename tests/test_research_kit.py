from __future__ import annotations

import ast
import json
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
from scripts.package_research import research_files, research_sources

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
            "networks/ramp_merging_into_the_road_network.xml",
            "networks/multi_entry_exit_highway.xml",
            "networks/consecutive_merge_diverge_highway.xml",
            "networks/bottleneck_lane_highway.xml",
            "networks/signalized_intersection.xml",
            "networks/signalized_intersection_high_demand.xml",
            "networks/signalized_intersection_asymmetric.xml",
            "networks/signal_corridor.xml",
            "networks/orig_two_lane_cross.xml",
            "networks/orig_three_lane_cross.xml",
            "networks/orig_three_lane_t.xml",
            "networks/orig_trunk_demo_a.xml",
            "networks/orig_trunk_demo_b.xml",
            "tools/import_orig_examples.py",
            "tools/net_import_model.py",
            "tools/osm_import.py",
            "tools/sumo_net_import.py",
            "wiki/gui-guide.md",
            "wiki/liikesim-architecture.svg",
            "benchmarks/vsl/networks/multi_entry_exit.json",
            "benchmarks/vsl/networks/consecutive_merge_diverge.json",
            "tools/multi_io_validation.py", "tools/multi_io_validation_v6.py",
            "tools/consecutive_merge_diverge_validation.py",
            "tools/bottleneck_lane_validation.py", "tools/signal_intersection_validation.py",
            "tools/signal_intersection_v2_validation.py", "tools/signal_intersection_v3_validation.py",
            "tools/signal_intersection_v4_validation.py", "tools/signal_intersection_v5_validation.py",
            "tools/signal_corridor_validation.py", "tools/signal_corridor_validation_v7.py",
            "benchmarks/model_validation/synthetic/v1/check.py",
            "benchmarks/model_validation/synthetic/v1/profiles/signal_corridor.json",
            "benchmarks/model_validation/synthetic/v5/check.py",
            "benchmarks/model_validation/synthetic/v5/profiles/signalized_intersection.json",
            "benchmarks/model_validation/synthetic/v6/check.py",
            "benchmarks/model_validation/synthetic/v6/profiles/multi_entry_exit_highway.json",
            "benchmarks/model_validation/synthetic/v7/check.py",
            "benchmarks/model_validation/synthetic/v7/profiles/signal_corridor.json",
            "benchmarks/model_validation/synthetic/matrix/evidence.py",
            "benchmarks/model_validation/synthetic/matrix/run.py",
            "benchmarks/experiments/sealed_matrix.py",
        }
        self.assertLessEqual(required, set(files))
        self.assertEqual([name for name in files if not (ROOT / name).is_file()], [])

    def test_every_network_profile_ships_with_its_canonical_net(self) -> None:
        """路网口径 profile 与它绑定的 canonical 路网必须同包，否则包内 `plan.network` 装载即拒。"""
        files = set(research_files(ROOT))
        profiles = sorted((ROOT / "benchmarks/vsl/networks").glob("*.json"))
        self.assertGreaterEqual(len(profiles), 2, "至少应有两条路网口径 profile")
        for path in profiles:
            rel = path.relative_to(ROOT).as_posix()
            self.assertIn(rel, files, f"研究包缺 profile {rel}")
            data = json.loads(path.read_text(encoding="utf-8"))
            canonical = data.get("canonical_path")
            self.assertIsInstance(canonical, str, f"{rel} 缺 canonical_path")
            self.assertIn(canonical, files, f"研究包缺 {rel} 引用的路网 {canonical}")

    def test_kit_sources_match_the_repository_byte_for_byte(self) -> None:
        sources = research_sources(ROOT)
        self.assertEqual(sources["后来者指南.md"], (ROOT / "HANDOFF.md").read_bytes())
        self.assertEqual(sources["使用说明.md"], (ROOT / "scripts" / "research_usage.md").read_bytes())
        for name in research_files(ROOT):
            self.assertEqual(sources[name], (ROOT / name).read_bytes())

    def test_packaged_synthetic_files_run_standalone(self) -> None:
        import shutil
        import subprocess

        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            for name in research_files(ROOT):
                target = base / name
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(ROOT / name, target)
            env = {key: value for key, value in os.environ.items() if not key.startswith("LS_")}
            env.pop("PYTHONPATH", None)
            for version in ("v1", "v5", "v6", "v7"):
                proc = subprocess.run(
                    [sys.executable, "-m",
                     f"benchmarks.model_validation.synthetic.{version}.check", "--check"],
                    cwd=base, env=env, capture_output=True, text=True, check=False,
                )
                self.assertEqual(proc.returncode, 0, proc.stderr)
                self.assertIn("[OK]", proc.stdout)
            out = base / "generated.xml"
            proc = subprocess.run(
                [sys.executable, "-c",
                 "from pathlib import Path; from tools import multi_io_validation as m; "
                 "s = m.network_static_checks(Path('networks/multi_entry_exit_highway.xml')); "
                 "assert s['ok'], s['checks']; "
                 "Path('generated.xml').write_bytes(__import__('base64').b64encode(m.build_network_xml().encode('utf-8')))"],
                cwd=base, env=env, capture_output=True, text=True, check=False,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertEqual(
                out.read_bytes(), (ROOT / "networks" / "multi_entry_exit_highway.xml").read_bytes())

    def test_preflight_reports_missing_dependencies_with_configuration_hints(self) -> None:
        import preflight
        from types import SimpleNamespace

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            defaults = SimpleNamespace(
                DEFAULT_EXE=root / "missing-rs.exe",
                DEFAULT_NET=root / "missing-highM.xml",
                DEFAULT_TRAINER=root / "missing-main.py",
                DEFAULT_PYTHON=root / "missing-python.exe",
                DEFAULT_SIMULATOR_DIR=root / "missing-sim",
            )
            highm, optional = preflight.dependency_report(
                "highm", defaults=defaults, root=root,
                env={"LIIKESIM_JAVA": str(root / "missing-java.exe"),
                     "LIIKESIM_JAR": str(root / "missing.jar")},
            )
            joined = "\n".join(highm)
            self.assertIn("LIIKESIM_TRAINER", joined)
            self.assertIn("LIIKESIM_TRAINER_PYTHON", joined)
            self.assertIn("LIIKESIM_SIMULATOR_DIR", joined)
            self.assertIn("观察器", joined)
            self.assertNotIn("LIIKESIM_JAVA", joined, "highM Rust 功能不因缺 JRE/JAR 阻断")
            self.assertTrue(any("LIIKESIM_JAVA" in line and "LIIKESIM_JAR" in line for line in optional))
            cross, _ = preflight.dependency_report(
                "cross-engine", defaults=defaults, root=root,
                env={"LIIKESIM_JAVA": str(root / "missing-java.exe"),
                     "LIIKESIM_JAR": str(root / "missing.jar")},
            )
            cross_joined = "\n".join(cross)
            self.assertIn("Java 运行时", cross_joined)
            self.assertIn("原版仿真 JAR", cross_joined)
            self.assertIn("LIIKESIM_JAVA", cross_joined)
            self.assertIn("LIIKESIM_JAR", cross_joined)
            ramp, _ = preflight.dependency_report("ramp", defaults=defaults, root=root)
            ramp_joined = "\n".join(ramp)
            self.assertIn("Rust 服务", ramp_joined)
            self.assertIn("ramp_merging", ramp_joined)
            self.assertNotIn("训练程序", ramp_joined)
            self.assertNotIn("Java 运行时", ramp_joined)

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

    def test_packaged_tools_ship_their_sibling_imports(self) -> None:
        """包内 `tools/*.py` 以同目录模块名直接 import 的依赖必须同包，否则脚本一导入就失败。"""
        files = set(research_files(ROOT))
        siblings = {path.stem for path in (ROOT / "tools").glob("*.py")}
        missing = []
        for name in sorted(files):
            path = ROOT / name
            if path.suffix != ".py" or Path(name).parent != Path("tools"):
                continue
            tree = ast.parse(path.read_text(encoding="utf8"))
            imported = set()
            for node in ast.walk(tree):
                if isinstance(node, ast.ImportFrom) and node.level == 0 and node.module in siblings:
                    imported.add(node.module)
                elif isinstance(node, ast.Import):
                    imported.update(alias.name for alias in node.names if alias.name in siblings)
            for module in sorted(imported):
                target = f"tools/{module}.py"
                if target not in files:
                    missing.append(f"{name} -> {target}")
        self.assertEqual(missing, [])

    def test_packaged_gui_manual_references_only_packaged_files(self) -> None:
        """手册与配图、架构图必须同包：包内 Markdown 的本地图片链接逐条可解析。"""
        import re

        files = set(research_files(ROOT))
        manual = (ROOT / "wiki" / "gui-guide.md").read_text(encoding="utf8")
        links = re.findall(r"!\[[^\]]*\]\(([^)]+)\)", manual)
        self.assertGreaterEqual(len(links), 13, links)
        missing = [link for link in links if f"wiki/{link}" not in files]
        self.assertEqual(missing, [])

    def test_java_and_jar_paths_share_one_resolver_across_modules(self) -> None:
        """`execution` 是 Java/JAR 解析的唯一 owner；preflight 与 cross_engine 只引用它。"""
        from benchmarks.experiments import execution as ex
        import preflight as pf

        self.assertIs(xe.java_path, ex.java_path)
        self.assertIs(pf.java_path, ex.java_path)
        self.assertIs(xe.jar_path, ex.jar_path)
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            kit = base / "kit"
            sibling = base / "jre" / "bin" / "java.exe"
            sibling.parent.mkdir(parents=True)
            sibling.write_bytes(b"j")
            # 研究包同级布局。
            self.assertEqual(Path(ex.java_path({}, kit)), sibling)
            # 环境变量优先于同级布局。
            custom = base / "custom.exe"
            self.assertEqual(Path(ex.java_path({"LIIKESIM_JAVA": str(custom)}, kit)), custom)
            # JAVA_HOME 优先于同级布局（旧 preflight 不认 JAVA_HOME，与 cli.py 给出不同 JVM）。
            home = base / "home"
            (home / "bin").mkdir(parents=True)
            (home / "bin" / "java.exe").write_bytes(b"h")
            self.assertEqual(Path(ex.java_path({"JAVA_HOME": str(home)}, kit)), home / "bin" / "java.exe")
            jar_sibling = base / "simapp-socket.jar"
            jar_sibling.write_bytes(b"jar")
            self.assertEqual(Path(ex.jar_path({}, kit)), jar_sibling)

    def test_preflight_java_check_uses_the_shared_resolver(self) -> None:
        """preflight 的 Java 判据与正式运行同一解析：只设 JAVA_HOME 时不得再报缺失。"""
        import types

        from benchmarks.experiments import execution as ex
        import preflight as pf

        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            root = base / "kit"
            root.mkdir()
            home = base / "home"
            (home / "bin").mkdir(parents=True)
            (home / "bin" / "java.exe").write_bytes(b"j")
            jar = base / "simapp-socket.jar"
            jar.write_bytes(b"jar")
            env = {"JAVA_HOME": str(home), "LIIKESIM_JAR": str(jar)}
            defaults = types.SimpleNamespace(
                DEFAULT_EXE=str(base / "missing.exe"),
                DEFAULT_NET=str(base / "missing.xml"),
                DEFAULT_TRAINER=str(base / "missing.py"),
                DEFAULT_PYTHON=str(base / "missing-python.exe"),
                DEFAULT_SIMULATOR_DIR=str(base / "missing-sim"),
            )
            missing, _optional = pf.dependency_report(
                "cross-engine", defaults=defaults, root=root, env=env
            )
            self.assertFalse(any("Java 运行时" in item for item in missing), missing)
            self.assertFalse(any("原版仿真 JAR" in item for item in missing), missing)
            self.assertEqual(Path(ex.java_path(env, root)), home / "bin" / "java.exe")

    def test_resolvers_name_the_sibling_layout_when_nothing_exists(self) -> None:
        import types

        from benchmarks.experiments import execution as ex
        import preflight as pf

        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            kit = base / "kit"
            kit.mkdir()
            java = base / "jre" / "bin" / "java.exe"
            jar = base / "simapp-socket.jar"
            self.assertEqual(Path(ex.java_path({}, kit)), java)
            self.assertEqual(Path(ex.jar_path({}, kit)), jar)
            defaults = types.SimpleNamespace(
                DEFAULT_EXE=str(base / "missing.exe"),
                DEFAULT_NET=str(base / "missing.xml"),
                DEFAULT_TRAINER=str(base / "missing.py"),
                DEFAULT_PYTHON=str(base / "missing-python.exe"),
                DEFAULT_SIMULATOR_DIR=str(base / "missing-sim"),
            )
            missing, _optional = pf.dependency_report("cross-engine", defaults=defaults, root=kit, env={})
            self.assertTrue(any(str(java) in item for item in missing), missing)
            self.assertTrue(any(str(jar) in item for item in missing), missing)

    def test_runtime_defaults_follow_sibling_layout_and_env_overrides(self) -> None:
        """训练侧默认值只认仓库上一级的同级布局与环境变量，不认任何固定课程目录。"""
        source = (ROOT / "tools" / "e2e_restart_smoke.py").read_text(encoding="utf8")
        variables = ("LIIKESIM_TRAINER", "LIIKESIM_TRAINER_PYTHON", "LIIKESIM_SIMULATOR_DIR")
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            repo = base / "repo"

            def defaults(overrides: dict[str, str]) -> tuple[Path, Path, Path]:
                namespace: dict[str, object] = {
                    "__file__": str(repo / "tools" / "e2e_restart_smoke.py"),
                    "__name__": "e2e_restart_smoke_layout",
                }
                with patch.dict(os.environ, {name: "" for name in variables} | overrides):
                    exec(compile(source, str(namespace["__file__"]), "exec"), namespace)
                self.assertEqual(namespace["DEFAULT_NET"], repo / "networks" / "highM.xml")
                return (namespace["DEFAULT_TRAINER"], namespace["DEFAULT_PYTHON"],
                        namespace["DEFAULT_SIMULATOR_DIR"])

            self.assertEqual(defaults({}), (base / smoke._TRAINING_DIR / "main.py",
                                           base / "venv38" / "Scripts" / "python.exe", base))
            custom = (base / "a" / "main.py", base / "b" / "python.exe", base / "c")
            self.assertEqual(defaults(dict(zip(variables, (str(path) for path in custom)))), custom)

    def test_preflight_prints_one_summary_line_when_required_dependencies_exist(self) -> None:
        import contextlib
        import io
        import types

        import preflight as pf

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "networks").mkdir()
            (root / "networks" / "ramp_merging_into_the_road_network.xml").write_bytes(b"x")
            exe = root / "liikesim-rs.exe"
            exe.write_bytes(b"x")
            defaults = types.SimpleNamespace(DEFAULT_EXE=str(exe))
            out = io.StringIO()
            with (
                patch.object(pf.sweep, "ROOT", root),
                patch.object(pf.sweep, "smoke", defaults),
                contextlib.redirect_stdout(out),
                contextlib.redirect_stderr(io.StringIO()),
            ):
                code = pf.main(["--feature", "ramp"])
            self.assertEqual(code, 0)
            self.assertEqual(out.getvalue().splitlines(), ["依赖齐全（--feature ramp）"])

    def test_preflight_keeps_stdout_empty_when_something_is_missing(self) -> None:
        import contextlib
        import io
        import types

        import preflight as pf

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "networks").mkdir()
            (root / "networks" / "ramp_merging_into_the_road_network.xml").write_bytes(b"x")
            missing = types.SimpleNamespace(DEFAULT_EXE=str(root / "missing.exe"))
            out, err = io.StringIO(), io.StringIO()
            with (
                patch.object(pf.sweep, "ROOT", root),
                patch.object(pf.sweep, "smoke", missing),
                contextlib.redirect_stdout(out),
                contextlib.redirect_stderr(err),
            ):
                code = pf.main(["--feature", "ramp"])
            self.assertEqual(code, 1)
            self.assertEqual(out.getvalue(), "")
            self.assertIn("Rust 服务", err.getvalue())
