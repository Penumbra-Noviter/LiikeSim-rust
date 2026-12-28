"""V0.4.0 实验一条命令入口测试（T-1144）：离线默认全跑，live 用 LIIKESIM_LIVE_SMOKE=1 守卫。"""
from __future__ import annotations
import copy, csv, hashlib, io, json, os, socket, subprocess, sys, types
from contextlib import redirect_stderr, redirect_stdout
from dataclasses import replace
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase, skipUnless
from unittest.mock import patch
ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path: sys.path.insert(0, str(ROOT))
_BENCH = str(ROOT / "benchmarks"); _pkg = sys.modules.get("benchmarks")
if _pkg is None: _pkg = types.ModuleType("benchmarks"); _pkg.__path__ = [_BENCH]; sys.modules["benchmarks"] = _pkg
elif _BENCH not in list(getattr(_pkg, "__path__", [])): _pkg.__path__ = [_BENCH, *getattr(_pkg, "__path__", [])]
from benchmarks.experiments import cli, demand as dm, execution as ex, metrics as mt, observer as ob, profile as pf  # noqa: E402
__all__ = []
V2_PATH = ROOT / "benchmarks/model_validation/ramp_cross_engine/preregistration_v2.json"
V3_PATH = ROOT / "benchmarks/model_validation/ramp_cross_engine/preregistration_v3.json"
V4_PATH = ROOT / "benchmarks/model_validation/ramp_cross_engine/preregistration_v4.json"
V1_PATH = ROOT / "benchmarks/model_validation/ramp_cross_engine/preregistration.json"
CANONICAL = ROOT / "networks/ramp_merging_into_the_road_network.xml"
_LIVE = os.environ.get("LIIKESIM_LIVE_SMOKE") == "1"
_ARM_SPEED = {"fixed-108": 20.0, "fixed-90": 15.0, "fixed-60": 10.0}
_ARM_BASE = {"fixed-108": 5.0, "fixed-90": 6.0, "fixed-60": 7.0}
_SEED_OFF = {"default": 0.0, "7": 0.1, "17": 0.2}
_JITTER = (-0.2, -0.15, -0.1, -0.05, 0.0, 0.05, 0.1, 0.15, 0.2)
def _sha_file(path: object) -> str: return hashlib.sha256(Path(path).read_bytes()).hexdigest()
def _normalized_file_sha(path: Path) -> str: return hashlib.sha256(path.read_bytes().replace(b"\r\n", b"\n")).hexdigest()
def _canonical_sha(value: object) -> str: return hashlib.sha256(json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
def _timing(profile: pf.ExperimentProfile) -> dict:
    t = profile.timing
    return {"tick_s": t.tick_s, "activation_tick": t.activation_tick, "control_start_s": t.control_start_s, "total_ticks": t.total_ticks,
            "observation_start_tick": t.observation_start_tick, "observation_end_tick": t.observation_end_tick, "windows_ticks": [list(w) for w in t.windows_ticks]}
def _tiny_data() -> dict:
    data = copy.deepcopy(json.loads(V2_PATH.read_text(encoding="utf-8"))); data["id"] = "tiny-cli-test-v2"
    raw = CANONICAL.read_bytes(); wrap_sha = dm.sha256_hex(raw); dec_sha = dm.sha256_hex(dm.decode_network_bytes(raw).encode("utf-8"))
    data["timing"].update({"total_ticks": 7, "max_sim_time_s": 0.7, "window_s": 0.2, "window_count": 3, "windows_ticks": [[2, 3], [4, 5], [6, 7]],
                           "windows_s": [[0.1, 0.3], [0.3, 0.5], [0.5, 0.7]],
                           "observation_period": {"start_exclusive_s": 0.1, "end_inclusive_s": 0.7, "start_tick": 2, "end_tick": 7}, "required_empty_at_end_tick": 7})
    for d in data["demands"]:
        d.update({"pct": 100, "volumes": {"1": 50, "4": 30}, "wrapper_sha256": wrap_sha, "sha256_decoded": dec_sha, "original_wrapper_bytes": False})
    return data
def _tiny_file(td: Path) -> Path:
    path = td / "tiny_prereg.json"; path.write_text(json.dumps(_tiny_data(), ensure_ascii=False), encoding="utf-8"); return path
def _profile(data: dict) -> pf.ExperimentProfile: return pf.profile_from_preregistration(data, repo_root=ROOT)
def _dummy(td: Path, name: str = "dummy_exe.bin", content: bytes = b"exe") -> Path:
    path = td / name; path.write_bytes(content); return path
def _record(profile: pf.ExperimentProfile, variant: dm.DemandVariant, arm: pf.Arm, engine: str, *, seed: str | None = None,
            repeat: str | None = None, port: int = 7200, exe_sha: str = "", jar_sha: str = "", minimal: bool = False,
            status: str = "valid", error: str | None = None) -> ob.RunRecord:
    """合成记录：tiny profile 走完整守恒样本；minimal 仅用于默认 profile 快速路径。"""
    if engine == "rust": offset = _SEED_OFF.get(str(seed if seed is not None else "default"), 0.0)
    else:
        digits = str(repeat or "r1")[1:]; offset = _JITTER[(int(digits) - 1) % len(_JITTER)] if digits.isdigit() else 0.0
    base, zone = _ARM_BASE[arm.id] + offset, _ARM_SPEED[arm.id]; samples, exits = [], {}
    if not minimal:
        tick_s = profile.timing.tick_s
        for tick in range(profile.timing.observation_start_tick, profile.timing.observation_end_tick + 1):
            vehicles = {}
            if tick == 3: vehicles["v1"] = {"edge": 1, "lane": 1, "speed": zone, "position": 60.0, "is_transfer": False}
            elif tick == 4: vehicles["v1"] = {"edge": 2, "lane": 1, "speed": zone, "position": 10.0, "is_transfer": False}
            samples.append({"tick": tick, "t": round(tick * tick_s, 4), "vehicles": vehicles})
        tk = lambda tick: f"{tick * tick_s:.4f}"
        exits = {"1": {tk(3): [0.2 * base]}, "4": {}, "2": {tk(4): [0.3 * base]}, "3": {tk(5): [0.5 * base]}}
    return ob.RunRecord(run_id=cli._observer_run_id(profile, engine, variant.demand_id, arm.id, seed=seed, repeat=repeat),
                        engine=engine, network_id=profile.network.network_id, demand_id=variant.demand_id, arm_id=arm.id,
                        limit_kmh=float(arm.limit_kmh), seed=seed, repeat=repeat, port=port, status=status,
                        errors=[error or "合成失败"] if status != "valid" else [], start_retry={"attempts": 1, "first_failure": None, "replies": ["开启仿真成功"]},
                        set_limit_reply="设置RSU目标限速成功", limit_set_ok=True, time_checks_ok=True, sentinel_ok=True, reset_ticks=[],
                        timing=_timing(profile), net_wrapper_sha256=variant.sha256_wrapper, net_decoded_sha256=variant.sha256_decoded,
                        engine_sha256=(exe_sha if engine == "rust" else jar_sha), edge_exit_lists=exits, samples=samples)
def _fake_runner(*, calls: list | None = None, write: bool = False, minimal: bool = False, fail_key: set | None = None,
                 raise_key: tuple | None = None, none_key: tuple | None = None, status: str = "valid",
                 corrupt_file: bool = False, corrupt_key: tuple | None = None):
    def runner(**kw: object) -> object:
        profile, variant, arm, engine = kw["profile"], kw["demand_variant"], kw["arm"], kw["engine"]
        seed, repeat, port = kw.get("seed"), kw.get("repeat"), int(kw["port"]); key = (engine, variant.demand_id, arm.id, seed, repeat)
        if calls is not None: calls.append({"engine": engine, "demand_id": variant.demand_id, "arm_id": arm.id, "seed": seed, "repeat": repeat, "port": port, "variant_dir": str(kw.get("variant_dir"))})
        if raise_key is not None and key == raise_key: raise RuntimeError("模拟 runner 异常")
        if none_key is not None and key == none_key: return None
        exe_path, jar_path = Path(kw["exe"]), kw.get("jar")
        exe_sha = _sha_file(exe_path) if exe_path.is_file() else ""
        jar_sha = _sha_file(jar_path) if jar_path is not None and Path(jar_path).is_file() else ""
        effective = "failed" if fail_key is not None and key in fail_key else status
        record = _record(profile, variant, arm, engine, seed=seed, repeat=repeat, port=port, exe_sha=exe_sha, jar_sha=jar_sha,
                         minimal=minimal, status=effective, error="模拟任务失败" if effective != "valid" else None)
        if write: ob.write_run_record(record, Path(kw["out_dir"]))
        if corrupt_file or (corrupt_key is not None and key == corrupt_key):
            out_dir = Path(kw["out_dir"]); out_dir.mkdir(parents=True, exist_ok=True)
            (out_dir / "record.json").write_text("{bad", encoding="utf-8")
        return record
    return runner
def _run(argv: list[str]) -> int:
    with redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()): return cli.main(argv)
def _snapshot(root: Path) -> dict[str, bytes]:
    return {p.relative_to(root).as_posix(): p.read_bytes() for p in sorted(root.rglob("*")) if p.is_file()}

class TestBuildTasks(TestCase):
    def test_v2_v1_and_fallback(self) -> None:
        v2, v1 = json.loads(V2_PATH.read_text(encoding="utf-8")), json.loads(V1_PATH.read_text(encoding="utf-8"))
        tasks = cli.build_formal_tasks(_profile(v2))
        self.assertEqual(len(tasks), 27 + 81 + 1); self.assertEqual(len({t["task_id"] for t in tasks}), 109)
        reruns = [t for t in tasks if t["rerun"]]; self.assertEqual(len(reruns), 1)
        self.assertEqual((reruns[0]["demand_id"], reruns[0]["arm_id"], reruns[0]["seed"]), ("d_critical", "fixed-108", "default"))
        self.assertTrue(reruns[0]["task_id"].endswith("__repro") and reruns[0]["run_id"].endswith("-repro"))
        self.assertEqual({(t["demand_id"], t["arm_id"]) for t in tasks}, {(d["id"], a["id"]) for d in v2["demands"] for a in v2["arms"]})
        self.assertEqual({t["repeat"] for t in tasks if t["engine"] == "java"}, {f"r{i}" for i in range(1, 10)})
        v1_tasks = cli.build_formal_tasks(_profile(v1)); self.assertEqual(len(v1_tasks), 109)
        v1_rerun = next(t for t in v1_tasks if t["rerun"]); self.assertEqual((v1_rerun["demand_id"], v1_rerun["arm_id"], v1_rerun["seed"]), ("d100", "fixed-108", "default"))
        profile = _profile(v2); fallback = replace(profile, runs=replace(profile.runs, reproducibility={}))
        fb_rerun = next(t for t in cli.build_formal_tasks(fallback) if t["rerun"])
        self.assertEqual((fb_rerun["demand_id"], fb_rerun["arm_id"], fb_rerun["seed"]), ("d_low", "fixed-108", "default"))

class TestCliArgs(TestCase):
    def test_default_jar_java_env_overrides(self) -> None:
        # Windows 恢复进程环境会丢掉空字符串的 Git 配置值，只替换 Python 映射。
        with patch.object(os, "environ", {"LIIKESIM_JAR": "X/jar.jar", "LIIKESIM_JAVA": "Y/java"}):
            self.assertEqual((ex.default_jar_path(), ex.default_java_path()), ("X/jar.jar", "Y/java"))
        with TemporaryDirectory() as tmp:
            home = Path(tmp); bindir = home / "bin"; bindir.mkdir(); java = bindir / "java.exe"; java.write_bytes(b"x")
            env = {k: v for k, v in os.environ.items() if k not in ("LIIKESIM_JAVA", "LIIKESIM_JAR")}
            env["JAVA_HOME"] = str(home)
            with patch.object(os, "environ", env):
                self.assertEqual(ex.default_java_path(), str(java))
                parsed = cli._build_parser().parse_args(["smoke", "--out", "out"])
                self.assertEqual(parsed.java, str(java))

    def test_help_errors_and_out_checks(self) -> None:
        with TemporaryDirectory() as td_raw:
            td = Path(td_raw); tiny = _tiny_file(td); exe = _dummy(td); jar = _dummy(td, "dummy.jar", b"jar")
            self.assertEqual(_run(["--help"]), 0); self.assertEqual(_run(["smoke", "--help"]), 0)
            self.assertEqual(_run(["unknown"]), 2); self.assertEqual(_run(["smoke"]), 2)
            self.assertEqual(_run(["smoke", "--out", str(td / "o"), "--profile", str(td / "missing.json")]), 2)
            bad_json = td / "bad.json"; bad_json.write_text("{bad", encoding="utf-8")
            self.assertEqual(_run(["smoke", "--out", str(td / "o"), "--profile", str(bad_json)]), 2)
            self.assertEqual(_run(["smoke", "--out", str(td / "o"), "--profile", str(tiny), "--port", "0"]), 2)
            self.assertEqual(_run(["formal", "--out", str(td / "o"), "--profile", str(tiny), "--confirm-formal", "--jobs", "9"]), 2)
            self.assertFalse((td / "o").exists())
            self.assertEqual(_run(["smoke", "--out", str(td / "o"), "--profile", str(tiny), "--demand", "nope", "--exe", str(exe), "--jar", str(jar)]), 2)
            self.assertFalse((td / "o").exists())
            out_file = td / "afile"; out_file.write_text("x", encoding="utf-8")
            self.assertEqual(_run(["smoke", "--out", str(out_file), "--profile", str(tiny), "--exe", str(exe), "--jar", str(jar)]), 2)
            self.assertEqual(out_file.read_text(encoding="utf-8"), "x")
            self.assertEqual(_run(["smoke", "--out", str(td / "fresh"), "--profile", str(tiny), "--resume", "--exe", str(exe), "--jar", str(jar)]), 2)
            self.assertFalse((td / "fresh").exists())
            self.assertEqual(_run(["formal", "--out", str(td / "fresh2"), "--profile", str(tiny), "--confirm-formal", "--resume"]), 2)
            self.assertFalse((td / "fresh2").exists())
            junk = td / "junk"; junk.mkdir(); junk_file = junk / "x.txt"; junk_file.write_text("junk", encoding="utf-8")
            self.assertEqual(_run(["smoke", "--out", str(junk), "--profile", str(tiny), "--resume", "--exe", str(exe), "--jar", str(jar)]), 2)
            self.assertEqual(junk_file.read_text(encoding="utf-8"), "junk")
            bad_manifest = td / "badman"; bad_manifest.mkdir(); (bad_manifest / "manifest.json").write_text("{bad", encoding="utf-8")
            self.assertEqual(_run(["smoke", "--out", str(bad_manifest), "--profile", str(tiny), "--resume", "--exe", str(exe), "--jar", str(jar)]), 2)
            wrong_mode = td / "wrongmode"; wrong_mode.mkdir(); (wrong_mode / "manifest.json").write_text(json.dumps({"mode": "formal"}), encoding="utf-8")
            self.assertEqual(_run(["smoke", "--out", str(wrong_mode), "--profile", str(tiny), "--resume", "--exe", str(exe), "--jar", str(jar)]), 2)
    def test_formal_confirm_required_direct(self) -> None:
        with TemporaryDirectory() as td_raw:
            td = Path(td_raw); out = td / "formal_out"; data = _tiny_data()
            with redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
                code = cli.run_formal(out_dir=out, profile=_profile(data), preregistration=data, repo_root=ROOT,
                                      exe=_dummy(td), jar=_dummy(td, "j.jar", b"j"), java=_dummy(td, "java.exe", b"java"), confirm_formal=False)
            self.assertEqual(code, 2); self.assertFalse(out.exists())
    def test_mode_alias_and_help(self) -> None:
        with TemporaryDirectory() as td_raw:
            td = Path(td_raw); tiny = _tiny_file(td); exe = _dummy(td); jar = _dummy(td, "d.jar", b"jar")
            buf = io.StringIO()
            with redirect_stdout(buf): self.assertEqual(cli.main(["--help"]), 0)
            self.assertIn("--mode", buf.getvalue())
            outputs = {}
            for label, prefix in (("positional", ["smoke"]), ("mode_space", ["--mode", "smoke"]), ("mode_eq", ["--mode=smoke"])):
                out = td / f"out_{label}"; outputs[label] = out
                with patch.object(cli, "run_observation", _fake_runner()):
                    self.assertEqual(_run(prefix + ["--out", str(out), "--profile", str(tiny), "--exe", str(exe), "--jar", str(jar)]), 0, label)
                manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
                self.assertEqual((manifest["mode"], manifest["formal_matrix"], manifest["exit_code"]), ("smoke", False, 0))
                self.assertTrue((out / "report.md").is_file())
            bad_out = td / "bad_mode"
            self.assertEqual(_run(["--mode", "bogus", "--out", str(bad_out), "--profile", str(tiny)]), 2); self.assertFalse(bad_out.exists())
            formal_out = td / "formal_no_confirm"
            self.assertEqual(_run(["--mode", "formal", "--out", str(formal_out), "--profile", str(tiny), "--exe", str(exe), "--jar", str(jar)]), 2)
            self.assertFalse(formal_out.exists())
            formal_ok = td / "formal_mode_ok"
            with patch.object(cli, "run_observation", _fake_runner(write=True)):
                self.assertEqual(_run(["--mode", "formal", "--out", str(formal_ok), "--profile", str(tiny), "--exe", str(exe),
                                       "--jar", str(jar), "--confirm-formal"]), 0)
            self.assertEqual(json.loads((formal_ok / "manifest.json").read_text(encoding="utf-8"))["formal_status"], "completed")

class TestSmoke(TestCase):
    def _args(self, out: Path, tiny: Path, exe: Path, jar: Path, *extra: str) -> list[str]:
        return ["smoke", "--out", str(out), "--profile", str(tiny), "--exe", str(exe), "--jar", str(jar), *extra]
    def test_success_overwrite_resume_skip_and_mismatch(self) -> None:
        with TemporaryDirectory() as td_raw:
            td = Path(td_raw); tiny = _tiny_file(td); exe = _dummy(td); jar = _dummy(td, "d.jar", b"jar"); out = td / "smoke_out"; calls: list = []
            with patch.object(cli, "run_observation", _fake_runner(calls=calls)): self.assertEqual(_run(self._args(out, tiny, exe, jar)), 0)
            self.assertEqual(len(calls), 1)
            manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8")); data = _tiny_data(); profile = _profile(data)
            variant = dm.derive_variant_from_volumes(profile, demand_id="d_low", pct=100, volumes={"1": 50, "4": 30}, repo_root=ROOT)
            self.assertEqual((manifest["mode"], manifest["formal_matrix"], manifest["exit_code"]), ("smoke", False, 0))
            self.assertEqual(manifest["tasks"][0]["status"], "valid")
            self.assertEqual(manifest["inputs"]["profile_sha256"], _canonical_sha(cli._profile_payload(profile)))
            self.assertEqual(manifest["inputs"]["preregistration_sha256"], _canonical_sha(data))
            self.assertEqual(manifest["preregistration_file_sha256"], _normalized_file_sha(tiny))
            self.assertEqual(manifest["preregistration_canonical_sha256"], _canonical_sha(data))
            self.assertIs(manifest["preregistration_unchanged"], True)
            self.assertEqual(manifest["inputs"]["preregistration_file_sha256"], _normalized_file_sha(tiny))
            self.assertEqual(manifest["exe"]["sha256"], _sha_file(exe))
            self.assertEqual(manifest["network"]["sha256_wrapper"], profile.network.sha256_wrapper)
            self.assertEqual(manifest["network"]["sha256_decoded"], profile.network.sha256_decoded)
            self.assertEqual(manifest["variants"]["d_low"]["sha256_wrapper"], variant.sha256_wrapper)
            self.assertEqual(manifest["variants"]["d_low"]["sha256_decoded"], variant.sha256_decoded)
            for name in ("manifest.json", "SMOKE_NOTICE.md", "report.md", "report.json", "metrics_by_run.csv"): self.assertTrue((out / name).is_file(), name)
            self.assertIn("非正式", (out / "SMOKE_NOTICE.md").read_text(encoding="utf-8"))
            report = json.loads((out / "report.json").read_text(encoding="utf-8"))
            self.assertEqual(report["experiment"]["fingerprint"]["mode"], "smoke"); self.assertIs(report["experiment"]["fingerprint"]["formal_matrix"], False)
            self.assertEqual(report["verdict"]["verdict"], "invalid")
            self.assertTrue((out / "runs" / manifest["tasks"][0]["run_id"] / "record.json").is_file())
            before = _snapshot(out)
            with patch.object(cli, "run_observation", _fake_runner(calls=calls)): self.assertEqual(_run(self._args(out, tiny, exe, jar)), 2)
            self.assertEqual(_snapshot(out), before); self.assertEqual(len(calls), 1)
            with patch.object(cli, "run_observation", _fake_runner(calls=calls)): self.assertEqual(_run(self._args(out, tiny, exe, jar, "--resume")), 0)
            self.assertEqual(len(calls), 1)
            resumed = json.loads((out / "manifest.json").read_text(encoding="utf-8")); self.assertTrue(resumed["skipped_valid_run"] and resumed["resumed"])
            before2 = _snapshot(out)
            with patch.object(cli, "run_observation", _fake_runner(calls=calls)): self.assertEqual(_run(self._args(out, tiny, exe, jar, "--resume", "--seed", "7")), 2)
            self.assertEqual(_snapshot(out), before2); self.assertEqual(len(calls), 1)
    def test_default_profile_and_overrides(self) -> None:
        with TemporaryDirectory() as td_raw:
            td = Path(td_raw); exe = _dummy(td); jar = _dummy(td, "d.jar", b"jar"); calls: list = []
            with patch.object(cli, "run_observation", _fake_runner(calls=calls, minimal=True)):
                self.assertEqual(_run(["smoke", "--out", str(td / "default_out"), "--exe", str(exe), "--jar", str(jar)]), 0)
            self.assertEqual((calls[0]["demand_id"], calls[0]["arm_id"], calls[0]["seed"]), ("d_low", "fixed-108", "default"))
            tiny = _tiny_file(td); calls.clear()
            with patch.object(cli, "run_observation", _fake_runner(calls=calls)):
                self.assertEqual(_run(self._args(td / "override_out", tiny, exe, jar, "--demand", "d_critical", "--arm", "fixed-90", "--seed", "7")), 0)
            self.assertEqual((calls[0]["demand_id"], calls[0]["arm_id"], calls[0]["seed"]), ("d_critical", "fixed-90", "7"))
            self.assertIn("d_critical", json.loads((td / "override_out" / "manifest.json").read_text(encoding="utf-8"))["variants"])
    def test_failure_exception_nonrecord_and_resume_rerun(self) -> None:
        with TemporaryDirectory() as td_raw:
            td = Path(td_raw); tiny = _tiny_file(td); exe = _dummy(td); jar = _dummy(td, "d.jar", b"jar"); out = td / "failed_out"; calls: list = []
            with patch.object(cli, "run_observation", _fake_runner(calls=calls, status="failed")): self.assertEqual(_run(self._args(out, tiny, exe, jar)), 1)
            manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
            self.assertEqual((manifest["exit_code"], manifest["tasks"][0]["status"]), (1, "failed")); self.assertTrue((out / "report.md").is_file())
            report = json.loads((out / "report.json").read_text(encoding="utf-8"))
            self.assertTrue(report["failed_runs"]); self.assertIn("模拟任务失败", json.dumps(report["failed_runs"], ensure_ascii=False))
            old_record = out / manifest["tasks"][0]["attempts"][0]["dir"] / "record.json"; old_bytes = old_record.read_bytes()
            with patch.object(cli, "run_observation", _fake_runner(calls=calls)): self.assertEqual(_run(self._args(out, tiny, exe, jar, "--resume")), 0)
            self.assertEqual(len(calls), 2); self.assertEqual(old_record.read_bytes(), old_bytes)
            rerun = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
            self.assertEqual(len(rerun["tasks"][0]["attempts"]), 2); self.assertEqual(rerun["tasks"][0]["status"], "valid")
            self.assertTrue(rerun["tasks"][0]["attempts"][1]["dir"].endswith("attempt-2"))
            key = ("rust", "d_low", "fixed-108", "default", None)
            for label, runner, needle in (("exc", _fake_runner(raise_key=key), "模拟 runner 异常"), ("nonrec", _fake_runner(none_key=key), "非 RunRecord")):
                out2 = td / f"bad_{label}"
                with patch.object(cli, "run_observation", runner): self.assertEqual(_run(self._args(out2, tiny, exe, jar)), 1)
                m2 = json.loads((out2 / "manifest.json").read_text(encoding="utf-8")); self.assertEqual(m2["tasks"][0]["status"], "failed")
                rec = json.loads((out2 / m2["tasks"][0]["attempts"][0]["dir"] / "record.json").read_text(encoding="utf-8"))
                self.assertEqual(rec["status"], "failed"); self.assertIn(needle, json.dumps(rec["errors"], ensure_ascii=False))
                self.assertTrue((out2 / "report.json").is_file())
    def test_corrupt_record_failure_and_resume(self) -> None:
        with TemporaryDirectory() as td_raw:
            td = Path(td_raw); tiny = _tiny_file(td); exe = _dummy(td); jar = _dummy(td, "d.jar", b"jar"); out = td / "corrupt_smoke"; calls: list = []
            with patch.object(cli, "run_observation", _fake_runner(calls=calls, corrupt_file=True)):
                self.assertEqual(_run(self._args(out, tiny, exe, jar)), 1)
            self.assertEqual(len(calls), 1)
            manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
            self.assertEqual((manifest["exit_code"], manifest["tasks"][0]["status"]), (1, "failed"))
            self.assertIn("record.json 无法读取", json.dumps(manifest["tasks"][0]["attempts"][0]["errors"], ensure_ascii=False))
            for name in ("SMOKE_NOTICE.md", "report.md", "report.json", "metrics_by_run.csv"): self.assertTrue((out / name).is_file(), name)
            report = json.loads((out / "report.json").read_text(encoding="utf-8"))
            self.assertTrue(report["failed_runs"]); self.assertIn("record.json 无法读取", json.dumps(report["failed_runs"], ensure_ascii=False))
            corrupt_dir = out / manifest["tasks"][0]["attempts"][0]["dir"]
            self.assertEqual((corrupt_dir / "record.json").read_bytes(), b"{bad")
            with patch.object(cli, "run_observation", _fake_runner(calls=calls)):
                self.assertEqual(_run(self._args(out, tiny, exe, jar, "--resume")), 0)
            self.assertEqual(len(calls), 2); self.assertEqual((corrupt_dir / "record.json").read_bytes(), b"{bad")
            resumed = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
            self.assertEqual((resumed["exit_code"], resumed["tasks"][0]["status"]), (0, "valid"))
            self.assertEqual(len(resumed["tasks"][0]["attempts"]), 2)
            self.assertEqual(resumed["tasks"][0]["attempts"][1]["dir"], f"runs/{manifest['tasks'][0]['run_id']}-attempt-2")
            self.assertTrue((out / resumed["tasks"][0]["attempts"][1]["dir"] / "record.json").is_file())
    def test_direct_api_mapping_preregistration(self) -> None:
        with TemporaryDirectory() as td_raw:
            td = Path(td_raw); exe = _dummy(td); data = _tiny_data(); out = td / "direct_mapping"; calls: list = []
            with patch.object(cli, "run_observation", _fake_runner(calls=calls)):
                code = cli.run_smoke(out_dir=out, profile=_profile(data), preregistration=data, repo_root=ROOT, exe=exe)
            self.assertEqual(code, 0); self.assertEqual(len(calls), 1)
            manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
            self.assertEqual(manifest["preregistration_source"], "mapping")
            self.assertIsNone(manifest["preregistration_file_sha256"])
            self.assertEqual(manifest["preregistration_canonical_sha256"], _canonical_sha(data))
            self.assertEqual(manifest["inputs"]["preregistration_sha256"], _canonical_sha(data))
            self.assertIs(manifest["preregistration_unchanged"], True)
            self.assertIsNone(manifest["inputs"]["preregistration_path"])
            report = json.loads((out / "report.json").read_text(encoding="utf-8"))
            self.assertTrue(report["gates"]["gates"]["G8"]["ok"], report["gates"]["gates"]["G8"])
    def test_preregistration_mutation_and_reread_failure(self) -> None:
        with TemporaryDirectory() as td_raw:
            td = Path(td_raw); tiny = _tiny_file(td); exe = _dummy(td); jar = _dummy(td, "d.jar", b"jar"); base = _fake_runner(); done = {"v": False}
            def mutating(**kw):
                if not done["v"]:
                    payload = json.loads(tiny.read_text(encoding="utf-8")); payload["mutated"] = True
                    tiny.write_text(json.dumps(payload, ensure_ascii=False), encoding="utf-8"); done["v"] = True
                return base(**kw)
            out = td / "mut_out"
            with patch.object(cli, "run_observation", mutating):
                self.assertEqual(_run(self._args(out, tiny, exe, jar)), 1)
            manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
            self.assertIs(manifest["preregistration_unchanged"], False)
            self.assertTrue(manifest["preregistration_unchanged_reason"])
            self.assertEqual((manifest["status"], manifest["exit_code"]), ("failed", 1))
            self.assertTrue((out / "report.md").is_file() and (out / "report.json").is_file())
            self.assertNotEqual(manifest["preregistration_file_sha256"], manifest["preregistration_after"]["file_sha256"])
            report = json.loads((out / "report.json").read_text(encoding="utf-8"))
            self.assertEqual(report["verdict"]["verdict"], "invalid")
            self.assertTrue(any("运行期预注册" in b for b in report["verdict"]["boundaries"]))
            md = (out / "report.md").read_text(encoding="utf-8")
            self.assertIn("verdict: invalid", md); self.assertIn("运行期预注册", md)
            tiny2 = td / "tiny_delete.json"; tiny2.write_text(json.dumps(_tiny_data(), ensure_ascii=False), encoding="utf-8"); out2 = td / "del_out"
            def deleting(**kw):
                if tiny2.exists(): tiny2.unlink()
                return base(**kw)
            with patch.object(cli, "run_observation", deleting):
                self.assertEqual(_run(self._args(out2, tiny2, exe, jar)), 1)
            m2 = json.loads((out2 / "manifest.json").read_text(encoding="utf-8"))
            self.assertIs(m2["preregistration_unchanged"], False)
            self.assertIn("无法读取预注册快照", m2["preregistration_unchanged_reason"])
            self.assertTrue((out2 / "report.json").is_file())

class TestFormal(TestCase):
    def _args(self, out: Path, tiny: Path, exe: Path, jar: Path, *extra: str) -> list[str]:
        return ["formal", "--out", str(out), "--profile", str(tiny), "--exe", str(exe), "--jar", str(jar), *extra]
    def test_full_matrix_inputs_report_and_verdict(self) -> None:
        with TemporaryDirectory() as td_raw:
            td = Path(td_raw); tiny = _tiny_file(td); exe = _dummy(td); jar = _dummy(td, "d.jar", b"jar"); java = _dummy(td, "java.exe", b"java")
            out = td / "formal_out"; calls: list = []
            with patch.object(cli, "run_observation", _fake_runner(calls=calls, write=True)):
                self.assertEqual(_run(self._args(out, tiny, exe, jar, "--confirm-formal", "--jobs", "2", "--java", str(java))), 0)
            self.assertEqual(len(calls), 109); self.assertLessEqual({c["port"] for c in calls}, {7200, 7201})
            self.assertTrue(all(c["variant_dir"] == str(out / "_jars") for c in calls))
            manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8")); data = _tiny_data(); profile = _profile(data)
            self.assertEqual((manifest["mode"], manifest["formal_matrix"], manifest["formal_status"], manifest["exit_code"]), ("formal", True, "completed", 0))
            self.assertEqual(manifest["inputs"]["profile_sha256"], _canonical_sha(cli._profile_payload(profile)))
            self.assertEqual(manifest["inputs"]["preregistration_sha256"], _canonical_sha(data))
            self.assertEqual(manifest["preregistration_file_sha256"], _normalized_file_sha(tiny))
            self.assertEqual(manifest["preregistration_canonical_sha256"], _canonical_sha(data))
            self.assertIs(manifest["preregistration_unchanged"], True)
            self.assertEqual(manifest["network"]["sha256_wrapper"], profile.network.sha256_wrapper)
            self.assertEqual(manifest["network"]["sha256_decoded"], profile.network.sha256_decoded)
            self.assertEqual(manifest["exe"]["sha256"], _sha_file(exe)); self.assertEqual(manifest["jar"]["sha256"], _sha_file(jar))
            for demand in data["demands"]:
                variant = dm.derive_variant_from_volumes(profile, demand_id=demand["id"], pct=demand["pct"], volumes=demand["volumes"], repo_root=ROOT)
                self.assertEqual(manifest["variants"][demand["id"]]["sha256_wrapper"], variant.sha256_wrapper)
                self.assertEqual(manifest["variants"][demand["id"]]["sha256_decoded"], variant.sha256_decoded)
            self.assertEqual(len(manifest["tasks"]), 109); self.assertEqual(len({t["task_id"] for t in manifest["tasks"]}), 109)
            for task in manifest["tasks"]:
                self.assertEqual(len(task["attempts"]), 1); attempt_dir = out / task["attempts"][0]["dir"]
                self.assertTrue((attempt_dir / "record.json").is_file() and (attempt_dir / "samples.jsonl").is_file())
            repro = next(t for t in manifest["tasks"] if t["rerun"])
            self.assertTrue(repro["task_id"].endswith("__repro") and repro["run_id"].endswith("-repro"))
            for name in ("report.md", "report.json", "metrics_by_run.csv"): self.assertTrue((out / name).is_file(), name)
            report = json.loads((out / "report.json").read_text(encoding="utf-8"))
            self.assertTrue(report["comparable_fields"] and report["incomparable_fields"]); self.assertIn("verdict", report)
            self.assertEqual(report["experiment"]["fingerprint"]["profile_sha256"], manifest["inputs"]["profile_sha256"])
            self.assertTrue(all(report["gates"]["gates"][g]["ok"] for g in ("G1", "G2", "G3", "G4", "G5", "G6", "G7", "G8")), report["gates"]["gates"])
            self.assertEqual(report["verdict"]["verdict"], "supported")
            with (out / "metrics_by_run.csv").open(encoding="utf-8", newline="") as handle: rows = list(csv.reader(handle))
            self.assertEqual(len(rows) - 1, 109)
            self.assertFalse((ROOT / "communication_log").exists()); self.assertFalse((ROOT / "conf").exists())
    def test_partial_failure_overwrite_resume_and_mismatch(self) -> None:
        with TemporaryDirectory() as td_raw:
            td = Path(td_raw); tiny = _tiny_file(td); exe = _dummy(td); jar = _dummy(td, "d.jar", b"jar"); out = td / "resume_out"; calls: list = []
            runner = _fake_runner(calls=calls, fail_key={("rust", "d_low", "fixed-60", "17", None)},
                                  raise_key=("java", "d_high", "fixed-90", None, "r9"), none_key=("rust", "d_critical", "fixed-90", "7", None))
            with patch.object(cli, "run_observation", runner): self.assertEqual(_run(self._args(out, tiny, exe, jar, "--confirm-formal")), 1)
            self.assertEqual(len(calls), 109)
            manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
            self.assertEqual((manifest["formal_status"], manifest["exit_code"], len(manifest["failed_tasks"])), ("incomplete", 1, 3))
            self.assertEqual(len(json.loads((out / "report.json").read_text(encoding="utf-8"))["failed_runs"]), 3)
            failed_tasks = [t for t in manifest["tasks"] if t["status"] != "valid"]
            originals = {t["task_id"]: (out / t["attempts"][0]["dir"] / "record.json").read_bytes() for t in failed_tasks}
            before = _snapshot(out); calls.clear()
            with patch.object(cli, "run_observation", _fake_runner(calls=calls)):
                self.assertEqual(_run(self._args(out, tiny, exe, jar, "--confirm-formal")), 2)
            self.assertEqual(_snapshot(out), before); self.assertEqual(calls, [])
            with patch.object(cli, "run_observation", _fake_runner(calls=calls)):
                self.assertEqual(_run(self._args(out, tiny, exe, jar, "--confirm-formal", "--resume")), 0)
            failed_cells = {(t["demand_id"], t["arm_id"]) for t in failed_tasks}
            self.assertEqual(len(failed_cells), 3)
            self.assertEqual(len(calls), 12 * len(failed_cells))  # 整单元重跑：每 cell 3 Rust + 9 Java
            manifest2 = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
            self.assertEqual((manifest2["formal_status"], manifest2["exit_code"], manifest2["failed_tasks"]), ("completed", 0, []))
            for task in manifest2["tasks"]:
                in_failed_cell = (task["demand_id"], task["arm_id"]) in failed_cells
                self.assertEqual(len(task["attempts"]), 2 if in_failed_cell else 1)
                self.assertEqual(task["status"], "valid")
                if task["task_id"] in originals:
                    self.assertEqual((out / task["attempts"][0]["dir"] / "record.json").read_bytes(), originals[task["task_id"]])
                    self.assertEqual(task["attempts"][1]["dir"], f"runs/{task['task_id']}/attempt-2")
                    self.assertTrue((out / task["attempts"][1]["dir"] / "record.json").is_file())
            report2 = json.loads((out / "report.json").read_text(encoding="utf-8"))
            self.assertEqual(report2["failed_runs"], []); self.assertGreaterEqual(len(report2["rerun_records"]), 3)
            calls.clear()
            with patch.object(cli, "run_observation", _fake_runner(calls=calls)):
                self.assertEqual(_run(self._args(out, tiny, exe, jar, "--confirm-formal", "--resume")), 0)
            self.assertEqual(calls, [])
            before2 = _snapshot(out); other_exe = _dummy(td, "other_exe.bin", b"other")
            with patch.object(cli, "run_observation", _fake_runner(calls=calls)):
                self.assertEqual(_run(self._args(out, tiny, other_exe, jar, "--confirm-formal", "--resume")), 2)
            self.assertEqual(_snapshot(out), before2)
            wrong_mode = td / "formal_wrong"; wrong_mode.mkdir(); (wrong_mode / "manifest.json").write_text(json.dumps({"mode": "smoke"}), encoding="utf-8")
            self.assertEqual(_run(self._args(wrong_mode, tiny, exe, jar, "--confirm-formal", "--resume")), 2); self.assertFalse((wrong_mode / "runs").exists())
            unsupported = td / "tasks_mismatch"; unsupported.mkdir()
            bad_manifest = dict(manifest2); bad_manifest["tasks"] = [{"task_id": "bogus__task", "attempts": []}]
            (unsupported / "manifest.json").write_text(json.dumps(bad_manifest), encoding="utf-8")
            self.assertEqual(_run(self._args(unsupported, tiny, exe, jar, "--confirm-formal", "--resume")), 2)
            self.assertEqual(json.loads((unsupported / "manifest.json").read_text(encoding="utf-8"))["tasks"][0]["task_id"], "bogus__task")
    def test_corrupt_attempt_and_resume(self) -> None:
        with TemporaryDirectory() as td_raw:
            td = Path(td_raw); tiny = _tiny_file(td); exe = _dummy(td); jar = _dummy(td, "d.jar", b"jar"); out = td / "corrupt_formal"; calls: list = []
            bad_key = ("rust", "d_low", "fixed-108", "default", None)
            with patch.object(cli, "run_observation", _fake_runner(calls=calls, corrupt_key=bad_key)):
                self.assertEqual(_run(self._args(out, tiny, exe, jar, "--confirm-formal")), 1)
            self.assertEqual(len(calls), 109)
            manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
            bad_task = next(t for t in manifest["tasks"] if (t["engine"], t["demand_id"], t["arm_id"], t["seed"], t["repeat"]) == bad_key)
            self.assertEqual((manifest["formal_status"], manifest["exit_code"], bad_task["status"]), ("incomplete", 1, "failed"))
            self.assertIn("record.json 无法读取", json.dumps(bad_task["attempts"][0]["errors"], ensure_ascii=False))
            self.assertEqual(len(manifest["failed_tasks"]), 1)
            report = json.loads((out / "report.json").read_text(encoding="utf-8"))
            self.assertTrue(any("record.json 无法读取" in json.dumps(r, ensure_ascii=False) for r in report["failed_runs"]))
            bad_dir = out / bad_task["attempts"][0]["dir"]; self.assertEqual((bad_dir / "record.json").read_bytes(), b"{bad")
            calls.clear()
            with patch.object(cli, "run_observation", _fake_runner(calls=calls)):
                self.assertEqual(_run(self._args(out, tiny, exe, jar, "--confirm-formal", "--resume")), 0)
            self.assertEqual(len(calls), 12); self.assertEqual((bad_dir / "record.json").read_bytes(), b"{bad")
            resumed = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
            bad_task2 = next(t for t in resumed["tasks"] if t["task_id"] == bad_task["task_id"])
            self.assertEqual((resumed["formal_status"], resumed["exit_code"], bad_task2["status"]), ("completed", 0, "valid"))
            self.assertEqual(len(bad_task2["attempts"]), 2)
            self.assertEqual(bad_task2["attempts"][0]["dir"], bad_task["attempts"][0]["dir"])
            self.assertTrue((out / bad_task2["attempts"][1]["dir"] / "record.json").is_file())
            for task in resumed["tasks"]:
                in_failed_cell = (task["demand_id"], task["arm_id"]) == (bad_task["demand_id"], bad_task["arm_id"])
                self.assertEqual(len(task["attempts"]), 2 if in_failed_cell else 1)
    def test_formal_preregistration_mutation_detected(self) -> None:
        with TemporaryDirectory() as td_raw:
            td = Path(td_raw); tiny = _tiny_file(td); exe = _dummy(td); jar = _dummy(td, "d.jar", b"jar"); base = _fake_runner(); done = {"v": False}
            def mutating(**kw):
                if not done["v"]:
                    payload = json.loads(tiny.read_text(encoding="utf-8")); payload["mutated"] = True
                    tiny.write_text(json.dumps(payload, ensure_ascii=False), encoding="utf-8"); done["v"] = True
                return base(**kw)
            out = td / "formal_mut"
            with patch.object(cli, "run_observation", mutating):
                self.assertEqual(_run(self._args(out, tiny, exe, jar, "--confirm-formal")), 1)
            manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
            self.assertEqual((manifest["formal_status"], manifest["exit_code"], manifest["preregistration_unchanged"]), ("incomplete", 1, False))
            self.assertTrue(manifest["preregistration_unchanged_reason"])
            self.assertTrue(all(t["status"] == "valid" for t in manifest["tasks"]))
            report = json.loads((out / "report.json").read_text(encoding="utf-8"))
            self.assertEqual(report["verdict"]["verdict"], "invalid")
            self.assertTrue(any("运行期预注册" in b for b in report["verdict"]["boundaries"]))
            md = (out / "report.md").read_text(encoding="utf-8")
            self.assertIn("verdict: invalid", md); self.assertIn("运行期预注册", md)

class TestLiveSmoke(TestCase):
    @skipUnless(_LIVE, "需要 LIIKESIM_LIVE_SMOKE=1 与真实 Rust 二进制")
    def test_live_smoke_end_to_end(self) -> None:
        with TemporaryDirectory() as td_raw:
            out = Path(td_raw) / "live_out"; cmd = [sys.executable, "-m", "benchmarks.experiments.cli", "smoke", "--out", str(out)]
            exe = ROOT / "target/release/liikesim-rs.exe"
            if not exe.is_file():
                alt = ROOT.parents[1] / "target/release/liikesim-rs.exe"
                if alt.is_file(): cmd += ["--exe", str(alt)]
            proc = subprocess.run(cmd, cwd=str(ROOT), capture_output=True, text=True, timeout=300)
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
            self.assertEqual((manifest["mode"], manifest["formal_matrix"], manifest["exit_code"]), ("smoke", False, 0))
            for name in ("report.md", "report.json", "metrics_by_run.csv"): self.assertTrue((out / name).is_file(), name)
            task = manifest["tasks"][0]; self.assertEqual(task["status"], "valid")
            rec = ob.load_run_record(out / task["attempts"][0]["dir"]); self.assertEqual(rec.status, "valid")
            profile = pf.profile_from_preregistration(json.loads(V4_PATH.read_text(encoding="utf-8")), repo_root=ROOT)
            spec = next(d for d in profile.demands if d["id"] == "d_low"); led = mt.compute_run_metrics(rec, profile, demand_spec=spec)["ledger"]
            self.assertGreater(led["per_edge_exit_counts"]["3"], 0); self.assertEqual(led["remaining_end"], 0)
            self.assertEqual(led["entered"] + led["present_start"], led["exits"] + led["present_end"])
            with socket.socket() as sock:
                sock.settimeout(0.3); self.assertNotEqual(sock.connect_ex(("127.0.0.1", 7200)), 0)
            self.assertFalse((ROOT / "communication_log").exists()); self.assertFalse((ROOT / "conf").exists())
