"""直连协议观察器、服务端生命周期与运行记录测试（T-1141）。"""
from __future__ import annotations
import hashlib, json, os, socket, sys, zipfile
from contextlib import nullcontext
from dataclasses import replace
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase, skipUnless
from unittest.mock import patch
ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path: sys.path.insert(0, str(ROOT))
from benchmarks.experiments import demand as dm  # noqa: E402
from benchmarks.experiments import observer as ob  # noqa: E402
from benchmarks.experiments import profile as pf  # noqa: E402
from benchmarks.experiments import protocol as pr  # noqa: E402
from benchmarks.experiments import server as sv  # noqa: E402
__all__ = []
_LIVE = os.environ.get("LIIKESIM_LIVE_SMOKE") == "1"
_V1_PREREG = ROOT / "benchmarks/model_validation/ramp_cross_engine/preregistration.json"
_PROFILE: pf.ExperimentProfile | None = None
def _profile() -> pf.ExperimentProfile:
    """加载 ramp profile 并把 total_ticks 缩到 6，供离线快速测试。"""
    global _PROFILE
    if _PROFILE is None: _PROFILE = pf.load_profile("ramp_merging", repo_root=ROOT, preregistration_path=_V1_PREREG)
    return replace(_PROFILE, timing=replace(_PROFILE.timing, total_ticks=6))
def _sha(path: Path) -> str: return hashlib.sha256(path.read_bytes()).hexdigest()
def _free_port() -> int:
    with socket.socket() as sock: sock.bind(("127.0.0.1", 0)); return int(sock.getsockname()[1])
def _port_open(port: int) -> bool:
    """短超时端口探测：Windows 上对关闭端口 connect 会重试约 0.5 s，测试注入它免得空等。"""
    with socket.socket() as sock: sock.settimeout(0.05); return sock.connect_ex(("127.0.0.1", port)) == 0
def _fake_jar(path: Path, entry: bytes | None = None) -> Path:
    """最小可校验 zip：含 AppLauncher 入口与唯一 sipush 7000 字节（entry=False 则缺失入口）。"""
    with zipfile.ZipFile(path, "w") as zf:
        zf.writestr("other.txt", b"x")
        if entry is not False: zf.writestr(sv.make_port_variants.ENTRY, bytes([0x11, 0x1B, 0x58, 0x00]))
    return path
class _Stub:
    """按命令返回固定回复或抛异常的协议桩。"""
    def __init__(self, replies: dict[str, object]) -> None: self.replies, self.calls = replies, []
    def call(self, function: str, params: dict | None = None) -> str:
        self.calls.append((function, params or {})); value = self.replies.get(function, "")
        if isinstance(value, Exception): raise value
        return value  # type: ignore[return-value]
class FakeSim:
    """可编程协议伪对象：step 计数驱动时间/哨兵/车辆，可注入失败。"""
    def __init__(self, *, start_replies=None, limit_reply="设置RSU目标限速成功", sentinel_fn=None,
                 time_fn=None, vehicles=None, exits=None, fail_on=None):
        self.start_replies = list(start_replies or ["开启仿真成功"])
        self.limit_reply, self.sentinel_fn, self.time_fn = limit_reply, sentinel_fn, time_fn
        self.vehicles, self.fail_on = vehicles, fail_on
        self.exits = exits if exits is not None else {1: {"0.1": [1.5]}, 2: {"1.0": [2, 3]}, 3: {}, 4: {}}
        self.calls, self.step_count, self.closed = [], 0, False
    def close(self) -> None: self.closed = True
    def call(self, function: str, params: dict | None = None) -> str:
        params = params or {}; self.calls.append((function, params))
        if self.fail_on == function: raise ConnectionError("模拟连接断开")
        if function == "start":
            value = self.start_replies.pop(0) if len(self.start_replies) > 1 else self.start_replies[0]
            if isinstance(value, Exception): raise value
            return value
        if function == "simulationStep": self.step_count += 1; return "仿真步进成功"
        if function == "getSimulationTime":
            return self.time_fn(self.step_count) if self.time_fn else f"{self.step_count * 0.1:.4f}"
        if function == "setRsuSpeedLimit": return self.limit_reply
        if function == "getEdgeIdList": return self.sentinel_fn(self.step_count) if self.sentinel_fn else "[1, 2, 3, 4]"
        if function == "getAllVehiclesInfo":
            data = self.vehicles(self.step_count) if callable(self.vehicles) else (self.vehicles or {})
            return json.dumps(data)
        if function == "getSingleEdgeInfo":
            return json.dumps({"timeExitVehicleTravelTimeList": self.exits.get(int(params["edgeId"]), {})})
        raise AssertionError(f"未处理命令 {function}")
class TestProtocol(TestCase):
    def test_start_step_time_limit_parse_and_exit_lists(self) -> None:
        sim = FakeSim(vehicles={"v1": {"edgeId": "2", "laneId": 1, "speed": 10, "position": 5.5, "isTransfer": 0}})
        net = Path("net.xml"); reply = pr.start_simulation(sim, net, 0.1)
        self.assertTrue(pr.is_start_success(reply)); self.assertFalse(pr.is_start_success("开启仿真失败：null"))
        self.assertEqual(sim.calls[0], ("start", {"roadNetworkXmlFilePath": str(net), "signalTimingXmlFilePath": "", "timeStep": 0.1}))
        pr.step(sim); self.assertEqual(sim.step_count, 1); self.assertAlmostEqual(pr.get_simulation_time(sim), 0.1)
        self.assertEqual(pr.set_rsu_speed_limit(sim, "RSU_1", 108.0), "设置RSU目标限速成功")
        self.assertEqual(sim.calls[-1][1], {"rsuId": "RSU_1", "speedLimitKmh": 108.0})
        self.assertEqual(pr.get_edge_ids(sim), (1, 2, 3, 4))
        self.assertEqual(pr.get_all_vehicles(sim, ["edgeId"])["v1"]["edgeId"], "2")
        self.assertEqual(pr.get_single_edge_info(sim, 1, ["timeExitVehicleTravelTimeList"]), {"timeExitVehicleTravelTimeList": {"0.1": [1.5]}})
        self.assertEqual(pr.get_edge_exit_lists(sim, (1, 2)), {1: {"0.1": [1.5]}, 2: {"1.0": [2.0, 3.0]}})
    def test_parse_errors_branches(self) -> None:
        stub = _Stub
        cases = [
            (lambda: pr.step(stub({"simulationStep": "仿真步进失败"})), "simulationStep"),
            (lambda: pr.get_simulation_time(stub({"getSimulationTime": "abc"})), "无法解析"),
            (lambda: pr.get_simulation_time(stub({"getSimulationTime": "nan"})), "非有限"),
            (lambda: pr.set_rsu_speed_limit(stub({"setRsuSpeedLimit": "失败"}), "RSU_1", 60), "setRsuSpeedLimit"),
            (lambda: pr.get_edge_ids(stub({"getEdgeIdList": "bad"})), "无法解析"),
            (lambda: pr.get_edge_ids(stub({"getEdgeIdList": '[1, "a"]'})), "结构非法"),
            (lambda: pr.get_edge_ids(stub({"getEdgeIdList": '{"a": 1}'})), "结构非法"),
            (lambda: pr.get_all_vehicles(stub({"getAllVehiclesInfo": "[]"}), ["edgeId"]), "非对象"),
            (lambda: pr.get_all_vehicles(stub({"getAllVehiclesInfo": "bad"}), ["edgeId"]), "非 JSON"),
            (lambda: pr.get_all_vehicles(stub({"getAllVehiclesInfo": '{"v": 1}'}), ["edgeId"]), "车辆值非对象"),
            (lambda: pr.get_single_edge_info(stub({"getSingleEdgeInfo": "[]"}), 1, []), "非对象")]
        for fn, needle in cases:
            with self.subTest(needle=needle), self.assertRaises(pr.ProtocolError) as ctx: fn()
            self.assertIn(needle, str(ctx.exception))
        self.assertEqual(pr.get_edge_ids(stub({"getEdgeIdList": "[]"})), ())
        bad_exits = [{"timeExitVehicleTravelTimeList": []}, {"timeExitVehicleTravelTimeList": {"1": "x"}},
                     {"timeExitVehicleTravelTimeList": {"1": [True]}}, {"timeExitVehicleTravelTimeList": {"1": ["x"]}},
                     {"timeExitVehicleTravelTimeList": {"1": [float("inf")]}}]
        for payload in bad_exits:
            with self.subTest(payload=payload), self.assertRaises(pr.ProtocolError):
                pr.get_edge_exit_lists(stub({"getSingleEdgeInfo": json.dumps(payload)}), (1,))
        with self.assertRaises(pr.ProtocolError): pr.get_edge_exit_lists(stub({"getSingleEdgeInfo": "{}"}), (1,))
    def test_socket_errors_wrapped_as_socket_closed(self) -> None:
        for fn in (lambda: pr.get_simulation_time(_Stub({"getSimulationTime": ConnectionError("断了")})),
                   lambda: pr.get_edge_ids(_Stub({"getEdgeIdList": OSError("坏了")}))):
            with self.assertRaises(pr.SocketClosedError) as ctx: fn()
            self.assertTrue("断了" in str(ctx.exception) or "坏了" in str(ctx.exception))
        with patch.object(pr, "SocketSim", side_effect=OSError("连不上")):
            with self.assertRaises(pr.SocketClosedError) as ctx: pr.connect(7001)
            self.assertIn("连不上", str(ctx.exception))
        sentinel = object()
        with patch.object(pr, "SocketSim", return_value=sentinel) as ctor:
            self.assertIs(pr.connect(7002, host="h", timeout=5.0), sentinel)
        ctor.assert_called_once_with(host="h", port=7002, timeout=5.0)
class TestServerHelpers(TestCase):
    def test_clean_env_and_rust_env_allowlist(self) -> None:
        with patch.object(os, "environ", {"LS_SEED": "9", "LS_FOO": "x", "KEEP": "1"}):
            self.assertEqual(sv.clean_env(), {"KEEP": "1"})
            self.assertEqual(sv.clean_env({"A": "b"}), {"KEEP": "1", "A": "b"})
            for seed in (None, "", "default"):
                env = sv.rust_env(seed)
                self.assertEqual(env, {"KEEP": "1", "LS_DEMAND_SEED": "default"}); self.assertNotIn("LS_SEED", env)
            self.assertEqual(sv.rust_env("7"), {"KEEP": "1", "LS_DEMAND_SEED": "default", "LS_SEED": "7"})
            env = sv.rust_env("17", demand_seed="ds")
            self.assertEqual(env, {"KEEP": "1", "LS_DEMAND_SEED": "ds", "LS_SEED": "17"})
            self.assertEqual({k for k in env if k.startswith("LS_")}, {"LS_DEMAND_SEED", "LS_SEED"})
    def test_ensure_port_variant_original_variant_reuse_and_errors(self) -> None:
        with TemporaryDirectory() as tmp:
            d = Path(tmp); src = _fake_jar(d / "src.jar"); src_sha = _sha(src)
            same = sv.ensure_port_variant(src, d / "jars", 7000)
            self.assertEqual((same["path"], same["port"], same["sha256"], same["source_sha256"], same["is_variant"]),
                             (str(src), 7000, src_sha, src_sha, False))
            self.assertEqual(_sha(src), src_sha); self.assertFalse((d / "jars").exists())
            first = sv.ensure_port_variant(src, d / "jars", 7071); dst = Path(first["path"])
            self.assertEqual((dst.name, first["is_variant"], first["port"], first["source_sha256"]),
                             ("simapp-socket-7071.jar", True, 7071, src_sha))
            self.assertEqual(first["sha256"], _sha(dst)); self.assertNotEqual(first["sha256"], src_sha)
            sv.make_port_variants.verify(src, dst, 7071)
            self.assertEqual(sv.ensure_port_variant(src, d / "jars", 7071)["sha256"], first["sha256"])
            with self.assertRaises(sv.ServerError): sv.ensure_port_variant(d / "missing.jar", d / "jars", 7072)
            with self.assertRaises(sv.ServerError):
                sv.ensure_port_variant(_fake_jar(d / "bad.jar", entry=False), d / "jars2", 7073)
    def test_start_server_commands_env_and_validation(self) -> None:
        with TemporaryDirectory() as tmp:
            d = Path(tmp); exe, net, jar, java = d / "liikesim-rs.exe", d / "net.xml", d / "a.jar", d / "java.exe"
            for p in (exe, net, jar, java): p.write_bytes(b"x")
            cwd, log = d / "cwd", d / "logs" / "server.log"
            r = sv.start_server("rust", port=7001, cwd=cwd, log_path=log, net_path=net, time_step=0.1, exe=exe, seed="7")
            self.assertEqual((r.engine, r.port, r.cwd, r.log_path, r.proc), ("rust", 7001, cwd, log, None))
            self.assertEqual(r.cmd, [str(exe), "serve", "--net", str(net), "--port", "7001", "--dt", "0.1"])
            self.assertEqual((r.env["LS_SEED"], r.env["LS_DEMAND_SEED"], r.ready_timeout_s, r.settle_s),
                             ("7", "default", sv.RUST_READY_TIMEOUT_S, sv.RUST_SETTLE_S))
            j = sv.start_server("java", port=7071, cwd=cwd, log_path=log, jar=jar, java=java)
            self.assertEqual(j.cmd, [str(java), "-Dfile.encoding=UTF-8", "-Djava.awt.headless=false", "-jar", str(jar)])
            self.assertEqual((j.engine, j.ready_timeout_s, j.settle_s), ("java", sv.JAVA_READY_TIMEOUT_S, sv.JAVA_SETTLE_S))
            self.assertTrue(all(not k.startswith("LS_") for k in j.env))
            for engine, kw in [("other", {"cwd": d / "c"}), ("rust", {"cwd": d / "c", "exe": exe}),
                               ("rust", {"cwd": d / "c", "exe": exe, "net_path": d / "no.xml"}),
                               ("rust", {"cwd": d / "c", "exe": d / "no.exe", "net_path": net}),
                               ("java", {"cwd": d / "c", "jar": jar}),
                               ("java", {"cwd": d / "c", "jar": d / "no.jar", "java": java}),
                               ("rust", {"cwd": ROOT, "exe": exe, "net_path": net})]:
                with self.subTest(engine=engine, kw=kw), self.assertRaises(sv.ServerError):
                    sv.start_server(engine, port=7100, log_path=log, **kw)
    def test_start_with_retry_paths(self) -> None:
        self.assertEqual(sv.start_with_retry(FakeSim(), "n.xml", 0.1, retry=False),
                         {"attempts": 1, "first_failure": None, "replies": ["开启仿真成功"]})
        sim = FakeSim(start_replies=["开启仿真失败：null"])
        with self.assertRaises(pr.ProtocolError) as ctx: sv.start_with_retry(sim, "n.xml", 0.1, retry=False)
        self.assertEqual((ctx.exception.details["attempts"], sum(1 for c in sim.calls if c[0] == "start")), (1, 1))
        sim = FakeSim(start_replies=["开启仿真失败：null", "开启仿真成功"])
        info = sv.start_with_retry(sim, "n.xml", 0.1, retry=True, retry_delay_s=0)
        self.assertEqual((info["attempts"], info["first_failure"], len(info["replies"])), (2, "开启仿真失败：null", 2))
        self.assertEqual(sum(1 for c in sim.calls if c[0] == "start"), 2)
        with self.assertRaises(pr.ProtocolError) as ctx:
            sv.start_with_retry(FakeSim(start_replies=["失败甲", "失败乙"]), "n.xml", 0.1, retry=True, retry_delay_s=0)
        self.assertTrue("失败甲" in str(ctx.exception) and "失败乙" in str(ctx.exception))
        self.assertEqual(ctx.exception.details, {"attempts": 2, "first_failure": "失败甲", "replies": ["失败甲", "失败乙"]})
        with self.assertRaises(pr.SocketClosedError) as ctx:
            sv.start_with_retry(FakeSim(start_replies=["失败甲", ConnectionError("断线")]), "n.xml", 0.1, retry=True, retry_delay_s=0)
        self.assertEqual(ctx.exception.details["attempts"], 2); self.assertIn("断线", str(ctx.exception))
        with self.assertRaises(pr.SocketClosedError) as ctx:
            sv.start_with_retry(FakeSim(start_replies=[ConnectionError("首断")]), "n.xml", 0.1, retry=True, retry_delay_s=0)
        self.assertEqual(ctx.exception.details["attempts"], 1)
    def test_server_process_exit_propagates_stop_failure(self) -> None:
        class _DummyProc:
            pid, returncode = 1, None
            def poll(self): return None
        def fake_stop(self):
            self.port_released, self.stop_error = False, "模拟停服失败"
            if self._log_fh is not None: self._log_fh.close(); self._log_fh = None
        with TemporaryDirectory() as tmp:
            d = Path(tmp)
            for with_exc in (True, False):
                states = iter([False, True, True])
                with patch.object(sv.subprocess, "Popen", lambda *a, **k: _DummyProc()), \
                        patch.object(sv, "_port_open", lambda port: next(states, True)), \
                        patch.object(sv.ServerProcess, "_stop", fake_stop):
                    srv = sv.ServerProcess(engine="test", port=7000, cwd=d / "c", log_path=d / "s.log",
                                           cmd=["x"], env={}, ready_timeout_s=1.0, settle_s=0.0)
                    with self.assertRaises(sv.ServerError) as ctx:
                        with srv:
                            if with_exc: raise RuntimeError("boom")
                    self.assertIn("模拟停服失败", str(ctx.exception))
                    if with_exc: self.assertIsInstance(ctx.exception.__cause__, RuntimeError)
                    else: self.assertIsNone(ctx.exception.__cause__)
    @patch.object(sv, "_port_open", _port_open)
    def test_real_port_probe_detects_listening_and_closed_ports(self) -> None:
        """生产 `sv._port_open` 必须识别真实监听/关闭端口（其余离线用例注入短超时探针）。"""
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0)); listener.listen()
            port = listener.getsockname()[1]
            self.assertTrue(sv._port_open(port), "生产 _port_open 必须识别真实监听端口")
        self.assertFalse(sv._port_open(port), "listener 关闭后生产 _port_open 必须判关闭")
    @patch.object(sv, "_port_open", _port_open)
    def test_server_process_lifecycle_busy_early_exit_and_timeout(self) -> None:
        with TemporaryDirectory() as tmp:
            d = Path(tmp); port = _free_port()
            code = ("import socket,time;s=socket.socket();s.setsockopt(socket.SOL_SOCKET,"
                    f"socket.SO_REUSEADDR,1);s.bind(('127.0.0.1',{port}));s.listen();time.sleep(30)")
            srv = sv.ServerProcess(engine="test", port=port, cwd=d / "cwd", log_path=d / "s.log",
                                   cmd=[sys.executable, "-c", code], env=sv.clean_env(), ready_timeout_s=5.0, settle_s=0.05)
            with srv:
                self.assertTrue(srv.is_running()); self.assertTrue(_port_open(port))
            self.assertFalse(srv.is_running()); self.assertTrue(srv.port_released)
            self.assertFalse(_port_open(port)); self.assertTrue((d / "s.log").is_file())
            for cmd, timeout in (([sys.executable, "-c", "pass"], 5.0),
                                 ([sys.executable, "-c", "import time;time.sleep(5)"], 0.25)):
                p = _free_port()
                proc = sv.ServerProcess(engine="test", port=p, cwd=d / "c", log_path=d / "e.log", cmd=cmd,
                                        env=sv.clean_env(), ready_timeout_s=timeout, settle_s=0.05)
                with self.assertRaises(sv.ServerError): proc.__enter__()
                self.assertFalse(proc.is_running()); self.assertFalse(_port_open(p))
            exe, net = d / "exe", d / "net.xml"; exe.write_bytes(b"x"); net.write_bytes(b"x")
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0)); sock.listen(); busy_port = sock.getsockname()[1]
                with self.assertRaises(sv.PortBusyError):
                    with sv.start_server("rust", port=busy_port, cwd=d / "c", log_path=d / "b.log", exe=exe, net_path=net):
                        self.fail("不应启动")
class TestObserver(TestCase):
    def _base(self): profile = _profile(); return profile, profile.arms[0]
    def test_normal_flow_samples_fields_and_calls(self) -> None:
        profile, arm = self._base()
        vehicles = lambda k: {} if k == 6 else {"v1": {"edgeId": 2, "laneId": 1, "speed": 12.5, "position": 3.0, "isTransfer": "true"}}
        sim = FakeSim(vehicles=vehicles)
        rec = ob.observe_session(sim, profile, arm=arm, engine="rust", net_path=Path("net.xml"), demand_id="d100",
                                 seed="default", repeat="r1", port=7000, run_id="run-1", engine_sha256="e" * 64,
                                 net_wrapper_sha256="w" * 64, net_decoded_sha256="d" * 64)
        self.assertEqual((rec.status, rec.limit_set_ok, rec.time_checks_ok, rec.sentinel_ok), ("valid", True, True, True))
        self.assertEqual((rec.run_id, rec.engine, rec.network_id, rec.demand_id, rec.arm_id, rec.limit_kmh,
                          rec.seed, rec.repeat, rec.port),
                         ("run-1", "rust", "ramp_merging", "d100", "fixed-108", 108.0, "default", "r1", 7000))
        self.assertEqual((rec.start_retry["attempts"], rec.errors, rec.reset_ticks), (1, [], []))
        self.assertEqual(rec.set_limit_reply, "设置RSU目标限速成功")
        self.assertEqual([s["tick"] for s in rec.samples], [2, 3, 4, 5, 6])
        self.assertEqual(rec.samples[0]["vehicles"]["v1"], {"edge": 2, "lane": 1, "speed": 12.5, "position": 3.0, "is_transfer": True})
        self.assertEqual((rec.samples[0]["t"], rec.samples[-1]["vehicles"]), (0.2, {}))
        self.assertEqual(rec.edge_exit_lists, {"1": {"0.1": [1.5]}, "2": {"1.0": [2.0, 3.0]}, "3": {}, "4": {}})
        self.assertEqual(rec.timing["windows_ticks"][0], [2, 301])
        self.assertEqual((rec.engine_sha256, rec.net_wrapper_sha256, rec.net_decoded_sha256), ("e" * 64, "w" * 64, "d" * 64))
        self.assertGreaterEqual(rec.wall_seconds, 0.0)
        cmds = [c[0] for c in sim.calls]; self.assertEqual(cmds[0], "start")
        self.assertLess(cmds.index("setRsuSpeedLimit"), cmds.index("getAllVehiclesInfo"))
        self.assertEqual([c[1] for c in sim.calls if c[0] == "getAllVehiclesInfo"][0], {"attributes": list(ob.VEHICLE_ATTRIBUTES)})
        self.assertEqual([c[1]["edgeId"] for c in sim.calls if c[0] == "getSingleEdgeInfo"], [1, 2, 3, 4])
        self.assertEqual([c[1] for c in sim.calls if c[0] == "setRsuSpeedLimit"][0], {"rsuId": "RSU_1", "speedLimitKmh": 108.0})
    def test_failure_paths_mark_failed_and_preserve_context(self) -> None:
        profile, arm = self._base()
        base = {"arm": arm, "net_path": Path("net.xml"), "demand_id": "d100", "port": 7000, "run_id": "r", "retry_delay_s": 0}
        def run(sim, engine="rust"): return ob.observe_session(sim, profile, engine=engine, **base)
        rec = run(FakeSim(limit_reply="设置RSU目标限速失败"))
        self.assertEqual((rec.status, rec.limit_set_ok, rec.samples), ("failed", False, []))
        self.assertIn("设置RSU目标限速失败", rec.set_limit_reply); self.assertTrue(any("setRsuSpeedLimit" in e for e in rec.errors))
        rec = run(FakeSim(start_replies=["开启仿真失败：null", "开启仿真成功"]), "java")
        self.assertEqual((rec.status, rec.start_retry["attempts"], rec.start_retry["first_failure"], len(rec.start_retry["replies"])),
                         ("valid", 2, "开启仿真失败：null", 2))
        rec = run(FakeSim(start_replies=["开启仿真失败：null"]))
        self.assertEqual((rec.status, rec.start_retry["attempts"]), ("failed", 1))
        self.assertTrue(any("开启仿真失败" in e for e in rec.errors))
        rec = run(FakeSim(start_replies=["失败甲", "失败乙"]), "java")
        self.assertEqual((rec.status, rec.start_retry["attempts"], rec.start_retry["first_failure"]), ("failed", 2, "失败甲"))
        self.assertTrue(any("失败乙" in e for e in rec.errors))
        rec = run(FakeSim(start_replies=["失败甲", ConnectionError("断线")]), "java")
        self.assertEqual((rec.status, rec.start_retry["attempts"]), ("failed", 2))
        self.assertTrue(any("SocketClosedError" in e and "断线" in e for e in rec.errors))
        rec = run(FakeSim(time_fn=lambda k: f"{k * 0.1 + 0.05:.4f}"))
        self.assertEqual((rec.status, rec.time_checks_ok, rec.sentinel_ok), ("failed", False, True))
        self.assertTrue(any("时间偏差" in e for e in rec.errors))
        self.assertEqual(run(FakeSim(time_fn=lambda k: f"{k * 0.1 + 0.001:.4f}")).time_checks_ok, False)
        self.assertEqual(run(FakeSim(time_fn=lambda k: f"{k * 0.1 + 0.000005:.6f}")).status, "valid")
        rec = run(FakeSim(time_fn=lambda k: f"{(k if k < 3 else 2) * 0.1:.4f}"))
        self.assertEqual((rec.status, rec.time_checks_ok), ("failed", False))
        self.assertTrue(any("未严格递增" in e for e in rec.errors))
        rec = run(FakeSim(sentinel_fn=lambda k: "[]" if k == 3 else "[1, 2, 3, 4]"))
        self.assertEqual((rec.status, rec.sentinel_ok, rec.reset_ticks), ("failed", False, [3]))
        self.assertTrue(any("哨兵" in e for e in rec.errors))
        rec = run(FakeSim(fail_on="getAllVehiclesInfo"))
        self.assertEqual(rec.status, "failed")
        self.assertTrue(any("SocketClosedError" in e and "模拟连接断开" in e for e in rec.errors))
        self.assertEqual((run(FakeSim(vehicles={"v1": {"edgeId": 1}})).errors[0].find("车辆属性") >= 0), True)
    def test_retry_delay_default_follows_server_and_override_is_forwarded(self) -> None:
        profile, arm = self._base()
        seen = []
        real = sv.start_with_retry
        def spy(sim, net, ts, *, retry, **kw):
            seen.append((retry, kw))
            return real(sim, net, ts, retry=retry, **kw)
        base = {"arm": arm, "net_path": Path("net.xml"), "demand_id": "d100", "port": 7000, "run_id": "r"}
        with patch.object(ob, "start_with_retry", spy):
            ob.observe_session(FakeSim(), profile, engine="java", **base)
            ob.observe_session(FakeSim(), profile, engine="java", retry_delay_s=0, **base)
        self.assertEqual(seen, [(True, {}), (True, {"retry_delay_s": 0.0})])
    def test_write_and_load_roundtrip_and_errors(self) -> None:
        profile, arm = self._base()
        rec = ob.observe_session(FakeSim(vehicles=lambda k: {} if k == 6 else {
            "v1": {"edgeId": 1, "laneId": 2, "speed": 5.5, "position": 1.25, "isTransfer": 0}}),
            profile, arm=arm, engine="rust", net_path=Path("n.xml"), demand_id="d100", port=7001, run_id="rt", engine_sha256="x" * 64)
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "run"; ob.write_run_record(rec, out)
            raw = json.loads((out / "record.json").read_text(encoding="utf-8"))
            self.assertNotIn("samples", raw); self.assertEqual(raw["sample_ticks"], len(rec.samples))
            self.assertEqual(len((out / "samples.jsonl").read_text(encoding="utf-8").splitlines()), len(rec.samples))
            self.assertEqual(ob.load_run_record(out), rec)
            (out / "record.json").write_text(json.dumps(dict(raw, extra_field=1)), encoding="utf-8")
            with self.assertRaises(ValueError): ob.load_run_record(out)
    def test_out_dir_guard_rejects_repo_root_and_ancestors(self) -> None:
        profile, arm = self._base(); variant = dm.derive_demand(profile, "d100", repo_root=ROOT)
        guarded = [ROOT / "net.xml", ROOT / "server_cwd", ROOT / "record.json"]
        before = [p.exists() for p in guarded]
        with self.assertRaises(ValueError):
            ob.run_observation(profile, engine="rust", arm=arm, demand_variant=variant,
                               out_dir=ROOT, port=7000, exe=Path("x"), repo_root=ROOT)
        self.assertEqual([p.exists() for p in guarded], before)
        with TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"; root.mkdir()
            for bad_dir in (root, root.parent, Path(tmp)):
                with self.subTest(bad_dir=bad_dir), self.assertRaises(ValueError):
                    ob._check_out_dir(bad_dir, root)
            self.assertEqual(ob._check_out_dir(root / "runs" / "x", root)[0], (root / "runs" / "x").resolve())
            self.assertEqual(ob._check_out_dir(Path(tmp) / "system-out", root)[0], (Path(tmp) / "system-out").resolve())
            self.assertEqual(ob._check_out_dir(ROOT / "runs" / "x", None)[1], ROOT.resolve())
    def test_run_observation_rejects_overwrite_and_bad_engine(self) -> None:
        profile, arm = self._base(); variant = dm.derive_demand(profile, "d100", repo_root=ROOT)
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "existing"; out.mkdir(); (out / "record.json").write_text("{}", encoding="utf-8")
            with self.assertRaises(FileExistsError):
                ob.run_observation(profile, engine="rust", arm=arm, demand_variant=variant, out_dir=out, port=7000, exe=Path("missing.exe"))
            with self.assertRaises(ValueError):
                ob.run_observation(profile, engine="other", arm=arm, demand_variant=variant, out_dir=Path(tmp) / "new", port=7000)
    @patch.object(sv, "_port_open", _port_open)
    def test_run_observation_failure_preserves_record(self) -> None:
        profile, arm = self._base(); variant = dm.derive_demand(profile, "d100", repo_root=ROOT)
        with TemporaryDirectory() as tmp:
            d = Path(tmp)
            rec = ob.run_observation(profile, engine="rust", arm=arm, demand_variant=variant, out_dir=d / "a", port=_free_port(), exe=d / "missing.exe")
            self.assertEqual(rec.status, "failed"); self.assertTrue(any("FileNotFoundError" in e for e in rec.errors))
            self.assertEqual(ob.load_run_record(d / "a").status, "failed")
            self.assertEqual((d / "a" / "net.xml").read_bytes(), variant.wrapper_bytes); self.assertTrue((d / "a" / "server_cwd").is_dir())
            rec = ob.run_observation(profile, engine="java", arm=arm, demand_variant=variant, out_dir=d / "b", port=7071)
            self.assertEqual(rec.status, "failed"); self.assertTrue(any("ServerError" in e for e in rec.errors))
            self.assertTrue((d / "b" / "record.json").is_file())
            rec = ob.run_observation(profile, engine="rust", arm=arm, demand_variant=variant, out_dir=d / "c", port=_free_port(), exe=Path(sys.executable))
            self.assertEqual(rec.status, "failed"); self.assertTrue(any("ServerError" in e for e in rec.errors))
            self.assertEqual(ob.load_run_record(d / "c"), rec); self.assertTrue((d / "c" / "server.log").is_file())
    def test_run_observation_success_rust_and_java_with_mocked_server(self) -> None:
        profile, arm = self._base(); variant = dm.derive_demand(profile, "d100", repo_root=ROOT)
        with TemporaryDirectory() as tmp:
            d = Path(tmp); exe = d / "exe"; exe.write_bytes(b"binary")
            with patch.object(ob, "start_server", lambda *a, **k: nullcontext()), patch.object(ob, "connect", lambda port: FakeSim()):
                rec = ob.run_observation(profile, engine="rust", arm=arm, demand_variant=variant, out_dir=d / "rust", port=7000, exe=exe, seed="7")
                self.assertEqual((rec.status, rec.engine_sha256, rec.start_retry["attempts"]), ("valid", _sha(exe), 1))
                self.assertEqual(ob.load_run_record(d / "rust"), rec)
                jar = _fake_jar(d / "src.jar"); java = d / "java.exe"; java.write_bytes(b"j")
                rec = ob.run_observation(profile, engine="java", arm=arm, demand_variant=variant, out_dir=d / "java", port=7071, jar=jar, java=java, repeat="r1")
                self.assertEqual((rec.status, rec.engine_sha256), ("valid", _sha(d / "java" / "jars" / "simapp-socket-7071.jar")))
                self.assertTrue(rec.run_id.endswith("-r1"))
@skipUnless(_LIVE, "需 LIIKESIM_LIVE_SMOKE=1 且本机外部 jar/exe 就绪")
class TestLiveSmoke(TestCase):
    def _assert_conservation(self, rec: ob.RunRecord, expected_exits: int | None = None) -> None:
        exits = {int(e): sum(len(v) for v in buckets.values()) for e, buckets in rec.edge_exit_lists.items()}
        self.assertEqual(exits[1] + exits[4], exits[2]); self.assertEqual(exits[2], exits[3]); self.assertGreater(exits[3], 0)
        if expected_exits is not None: self.assertEqual(exits[3], expected_exits)
        self.assertEqual(len(rec.samples), 1800); self.assertEqual((rec.samples[-1]["tick"], rec.samples[-1]["vehicles"]), (1801, {}))
        self.assertTrue(all(s["tick"] == i for i, s in enumerate(rec.samples, start=2))); self.assertEqual(rec.errors, [])
    def _assert_repo_root_clean(self) -> None:
        for name in ("communication_log", "conf"): self.assertFalse((ROOT / name).exists(), f"仓库根出现 {name}/")
    def test_rust_smoke_d100_fixed_108(self) -> None:
        profile = pf.load_profile("ramp_merging", repo_root=ROOT, preregistration_path=_V1_PREREG); variant = dm.derive_demand(profile, "d100", repo_root=ROOT)
        arm = next(a for a in profile.arms if a.id == "fixed-108")
        exe = Path(r"D:\Desktop\ai-course\liikesim-rs\target\release\liikesim-rs.exe")
        self._assert_repo_root_clean()
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "rust_d100_108"
            rec = ob.run_observation(profile, engine="rust", arm=arm, demand_variant=variant, out_dir=out, seed="default", port=7065, exe=exe, repo_root=ROOT)
            print(f"[live-rust] status={rec.status} samples={len(rec.samples)} exits={ {e: sum(len(v) for v in b.values()) for e, b in rec.edge_exit_lists.items()} } wall={rec.wall_seconds:.2f}s errors={rec.errors}")
            self.assertEqual(rec.status, "valid"); self.assertTrue(rec.limit_set_ok and rec.time_checks_ok and rec.sentinel_ok)
            self.assertEqual((rec.start_retry["attempts"], rec.engine_sha256), (1, _sha(exe)))
            self._assert_conservation(rec, expected_exits=69); self.assertEqual(ob.load_run_record(out), rec)
        self.assertFalse(_port_open(7065)); self._assert_repo_root_clean()
    def test_java_smoke_d100_fixed_108(self) -> None:
        profile = pf.load_profile("ramp_merging", repo_root=ROOT, preregistration_path=_V1_PREREG); variant = dm.derive_demand(profile, "d100", repo_root=ROOT)
        arm = next(a for a in profile.arms if a.id == "fixed-108")
        jar, java = Path(r"D:\Desktop\ai-course\simapp-socket.jar"), Path(r"D:\Desktop\ai-course\jre\bin\java.exe")
        self._assert_repo_root_clean()
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "java_d100_108"
            rec = ob.run_observation(profile, engine="java", arm=arm, demand_variant=variant, out_dir=out, repeat="r1", port=7071, jar=jar, java=java, repo_root=ROOT)
            print(f"[live-java] status={rec.status} samples={len(rec.samples)} attempts={rec.start_retry} exits={ {e: sum(len(v) for v in b.values()) for e, b in rec.edge_exit_lists.items()} } wall={rec.wall_seconds:.2f}s errors={rec.errors}")
            self.assertEqual(rec.status, "valid"); self.assertIn(rec.start_retry["attempts"], (1, 2))
            if rec.start_retry["attempts"] == 2: self.assertTrue(rec.start_retry["first_failure"])
            self._assert_conservation(rec)
            variant_jar = out / "jars" / "simapp-socket-7071.jar"
            sv.make_port_variants.verify(jar, variant_jar, 7071)
            self.assertEqual(rec.engine_sha256, _sha(variant_jar)); self.assertEqual(ob.load_run_record(out), rec)
        self.assertFalse(_port_open(7071)); self._assert_repo_root_clean()
