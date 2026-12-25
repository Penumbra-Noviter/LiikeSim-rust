"""T-998 wireless power-separation benchmark tooling."""
from __future__ import annotations

import base64
import contextlib
import inspect
import io
import json
import socket
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/wireless"))
import analysis
import experiment
import java_recorder
import variants

__all__ = []


def _base_xml() -> str:
    return ('<?xml version="1.0" encoding="UTF-8"?><root>'
            '<vehicleProperty id="3" loadOBU="true"><obu obuSequence="OBU1" txPower="23.0" sensitivityr="-92.0"/>'
            '<obu obuSequence="OBU2" txPower="23.0" sensitivityr="-92.0"/></vehicleProperty>'
            '<rsus><rsu rsuName="RSU_1" txPower="23.0" sensitivityr="-92.0" location="[10.0,20.0]"/></rsus></root>')


def _table(rate: float = 0.5) -> list[dict]:
    return [{"bin_start": 0.0, "bin_end": 10.0, "attempts": 10, "accepted": int(10 * rate),
             "accept_rate": rate, "mean_delay_us": 312.0}]


class TestVariants(TestCase):
    def test_generate_and_verify(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "base.xml").write_text(_base_xml(), encoding="utf-8")
            meta = variants.generate(root / "base.xml", root / "out", low_power="10.0", expected_obu=2, expected_rsu=1)
            base = (root / "out/base.xml").read_text(encoding="utf-8")
            obu = (root / "out/obu_tx10.xml").read_text(encoding="utf-8")
            rsu = (root / "out/rsu_tx10.xml").read_text(encoding="utf-8")
            self.assertEqual(base, _base_xml())
            self.assertEqual((obu.count('txPower="10.0"'), obu.count('txPower="23.0"')), (2, 1))
            self.assertEqual((rsu.count('txPower="10.0"'), rsu.count('txPower="23.0"')), (1, 2))
            variants.verify_only_power_changed(base, obu, "obu", 2)
            variants.verify_only_power_changed(base, rsu, "rsu", 1)
            for name in ("base", "obu_tx10", "rsu_tx10"):
                dec = (root / "out" / meta["variants"][name]["decoded"]).read_bytes()
                enc = (root / "out" / meta["variants"][name]["encoded"]).read_bytes()
                self.assertEqual(base64.b64decode(enc), dec)
                self.assertEqual(meta["variants"][name]["sha256"], variants._sha256(dec))
            self.assertEqual(meta["changed"], {"obu": 2, "rsu": 1})
            self.assertEqual(meta["variants"]["obu_tx10"]["power_changes"], 2)
            self.assertEqual(json.loads((root / "out/variants.json").read_text(encoding="utf-8")), meta)

    def test_verify_and_generate_failures(self) -> None:
        base = _base_xml()
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "base.xml").write_text(base, encoding="utf-8")
            for kw in ({"expected_obu": 3, "expected_rsu": 1}, {"base_power": "24.0", "expected_obu": 2, "expected_rsu": 1}):
                with self.assertRaises(ValueError):
                    variants.generate(root / "base.xml", root / "o", **kw)
            (root / "no_rsu.xml").write_text(base.replace(
                '<rsus><rsu rsuName="RSU_1" txPower="23.0" sensitivityr="-92.0" location="[10.0,20.0]"/></rsus>', ""), encoding="utf-8")
            with self.assertRaises(ValueError):
                variants.generate(root / "no_rsu.xml", root / "o2", expected_obu=2, expected_rsu=1)
            for variant in (base.replace('sensitivityr="-92.0"', 'sensitivityr="-91.0"', 1), base,
                            base.replace('txPower="23.0"', 'txPower="9.0"', 1),
                            base.replace(' txPower="23.0"', '', 1), base.replace('<obu', '<x<obu', 1)):
                with self.assertRaises(ValueError):
                    variants.verify_only_power_changed(base, variant, "obu", 2)


class TestAnalysis(TestCase):
    def test_bin_accumulator_zero_denominator_and_boundaries(self) -> None:
        acc = analysis.BinAccumulator(0.0, 0.0)
        for x, y in ((0.0, 0.0), (9.999, 0.0), (10.0, 0.0), (9.0, 9.0), (40.0, 0.0)):
            acc.add_attempt(x, y)
        acc.add_received(6.0, 0.0, 0.000312)
        acc.add_received(10.0, 0.0, 0.000400)
        acc.add_received(25.0, 0.0, 0.000200)
        rows = {r["bin_start"]: r for r in acc.rows()}
        self.assertEqual((rows[0.0]["attempts"], rows[0.0]["accepted"]), (2, 1))
        self.assertEqual(rows[0.0]["accept_rate"], 0.5)
        self.assertAlmostEqual(rows[0.0]["mean_delay_us"], 312.0)
        self.assertEqual((rows[10.0]["attempts"], rows[10.0]["accepted"]), (2, 1))
        self.assertEqual(rows[10.0]["bin_end"], 20.0)
        self.assertIsNone(rows[20.0]["accept_rate"])
        self.assertAlmostEqual(rows[20.0]["mean_delay_us"], 200.0)
        self.assertIsNone(rows[40.0]["mean_delay_us"])
        self.assertEqual(list(rows), sorted(rows))
        for bad in (float("nan"), float("inf"), float("-inf")):
            with self.assertRaises(ValueError):
                analysis.bin_of(bad, 0.0, 0.0, 0.0)
            with self.assertRaises(ValueError):
                acc.add_received(1.0, 1.0, bad)

    def test_parse_format_merge_compare(self) -> None:
        rows = _table(0.4) + [{"bin_start": 10.0, "bin_end": 20.0, "attempts": 0, "accepted": 0,
                               "accept_rate": None, "mean_delay_us": None}]
        text = analysis.format_probe_table(rows, mode="java", rsu="RSU_1", end_time=60.0, dt=0.1)
        parsed = analysis.parse_probe_table(text)
        self.assertAlmostEqual(parsed[0]["accept_rate"], 0.4)
        self.assertAlmostEqual(parsed[0]["mean_delay_us"], 312.0)
        self.assertIsNone(parsed[1]["accept_rate"])
        for bad in ("bin_start_m bin_end_m attempts accepted\n1 2 3 4",
                    "bin_start_m bin_end_m attempts accepted accept_rate mean_delay_us\nx 10 1 1 1.0 1.0",
                    "bin_start_m bin_end_m attempts accepted accept_rate mean_delay_us\n0 10 -1 1 1.0 1.0",
                    "bin_start_m bin_end_m attempts accepted accept_rate mean_delay_us\n10 10 1 1 1.0 1.0",
                    "bin_start_m bin_end_m attempts accepted accept_rate mean_delay_us\n0 10 1 1 na 1.0",
                    "bin_start_m bin_end_m attempts accepted accept_rate mean_delay_us\n0 10 0 0 1.0 na",
                    "bin_start_m bin_end_m attempts accepted accept_rate mean_delay_us\n0 10 1 1 1.0 na",
                    "bin_start_m bin_end_m attempts accepted accept_rate mean_delay_us\n0 10 1 1 1.0 1.0\n0 10 1 1 1.0 1.0"):
            with self.assertRaises(ValueError):
                analysis.parse_probe_table(bad)
        h = "bin_start_m bin_end_m attempts accepted accept_rate mean_delay_us\n"
        t1 = analysis.parse_probe_table(h + "0 10 4 2 0.500000 300.0\n10 20 2 1 0.500000 400.0\n")
        t2 = analysis.parse_probe_table(h + "0 10 6 1 0.166667 500.0\n20 30 0 0 na na\n")
        merged_list = analysis.merge_tables([t1, t2])
        merged = {r["bin_start"]: r for r in merged_list}
        self.assertEqual((merged[0.0]["attempts"], merged[0.0]["accepted"]), (10, 3))
        self.assertAlmostEqual(merged[0.0]["accept_rate"], 0.3)
        self.assertAlmostEqual(merged[0.0]["mean_delay_us"], (2 * 300.0 + 500.0) / 3)
        self.assertIsNone(merged[20.0]["accept_rate"])
        comp = {r["bin_start"]: r for r in analysis.compare_tables(t1, merged_list)}
        self.assertAlmostEqual(comp[0.0]["accept_rate_delta"], 0.3 - 0.5)
        self.assertIsNone(comp[20.0]["left_attempts"])
        self.assertTrue(analysis.tables_equal(t1, t1))
        self.assertFalse(analysis.tables_equal(t1, merged_list))
        with self.assertRaises(ValueError):
            analysis.BinAccumulator(float("nan"), 0.0)


class _FakeClient:
    def __init__(self, steps: list[dict]) -> None:
        self.steps, self.i, self.closed = steps, 0, False

    def call(self, fn: str, params: dict | None = None) -> str:
        if fn == "simulationStep":
            return "仿真步进成功"
        if fn == "getSimulationTime":
            return f"{self.steps[self.i]['t']:.4f}"
        raise AssertionError(fn)

    def call_json(self, fn: str, params: dict | None = None):
        if fn == "getAllVehiclesInfo":
            return self.steps[self.i]["vehicles"]
        if fn == "getRsuReceivedBsms":
            out = self.steps[self.i]["bsm"]
            self.i += 1
            return out
        raise AssertionError(fn)

    def close(self) -> None:
        self.closed = True


class TestJavaRecorder(TestCase):
    def _steps(self) -> list[dict]:
        return [
            {"t": 0.1, "vehicles": {"v1": {"xCoordinate": 10.0, "yCoordinate": 20.0, "vehicleType": "car"},
                                    "v2": {"xCoordinate": 11.0, "yCoordinate": 20.0, "vehicleType": "truck"}},
             "bsm": {"messages": [{"sequence": 1, "vehicleId": "v1", "generationTimeSeconds": 0.1,
                                   "receiveTimeSeconds": 0.100312, "x": 10.0, "y": 20.0}],
                     "nextSequence": 1, "firstAvailableSequence": 1, "truncated": False, "lastEventTimeSeconds": 0.2}},
            {"t": 0.2, "vehicles": {"v1": {"xCoordinate": 15.0, "yCoordinate": 20.0, "vehicleType": "car"}},
             "bsm": {"messages": [
                 {"sequence": 2, "vehicleId": "v1", "generationTimeSeconds": 0.2, "receiveTimeSeconds": 0.2004, "x": 15.0, "y": 20.0},
                 {"sequence": 3, "vehicleId": "v1", "generationTimeSeconds": 0.2, "receiveTimeSeconds": 0.31, "x": 30.0, "y": 20.0}],
                 "nextSequence": 3, "firstAvailableSequence": 1, "truncated": False, "lastEventTimeSeconds": 0.31}},
        ]

    def test_parse_net_info(self) -> None:
        with TemporaryDirectory() as tmp:
            p = Path(tmp) / "net.xml"
            p.write_text(('<root><vehicleProperty className="car" loadOBU="true"/>'
                          '<vehicleProperty className="truck" loadOBU="false"/>'
                          '<rsus><rsu rsuName="RSU_1" location="[10.0,20.0]"/></rsus></root>'), encoding="utf-8")
            self.assertEqual(java_recorder.parse_net_info(p),
                             {"rsu_id": "RSU_1", "rsu_x": 10.0, "rsu_y": 20.0, "obu_types": ["car"]})
            with self.assertRaises(ValueError):
                java_recorder.parse_net_info(p, "RSU_2")
            for bad in ("<root><rsus/></root>", '<root><rsus><rsu rsuName="R1" location="bad"/></rsus></root>',
                        '<root><rsus><rsu rsuName="R1" location="[bad,2]"/></rsus></root>',
                        '<root><rsus><rsu rsuName="R1" location="[1,2]"/><rsu rsuName="R2" location="[3,4]"/></rsus></root>'):
                p.write_text(bad, encoding="utf-8")
                with self.assertRaises(ValueError):
                    java_recorder.parse_net_info(p)

    def test_record_steps_rows_bins_and_failures(self) -> None:
        info = {"rsu_id": "RSU_1", "rsu_x": 10.0, "rsu_y": 20.0, "obu_types": ["car"]}
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            meta = java_recorder.record_steps(_FakeClient(self._steps()), out, info, end_time=0.2, step=0.1)
            self.assertEqual((meta["attempts"], meta["received"], meta["match_mismatch"]), (2, 3, 1))
            self.assertEqual((meta["skipped_non_obu"], meta["delay_over_0_1s"], meta["truncated_any"]), (1, 1, 0))
            self.assertEqual((meta["next_sequence"], meta["rsu_id"]), (3, "RSU_1"))
            self.assertNotIn("v2", (out / "attempts.csv").read_text(encoding="utf-8"))
            self.assertEqual(len((out / "received.csv").read_text(encoding="utf-8").splitlines()), 4)
            rows = {r["bin_start"]: r for r in analysis.parse_probe_table((out / "bins.txt").read_text(encoding="utf-8"))}
            self.assertEqual((rows[0.0]["attempts"], rows[0.0]["accepted"]), (2, 2))
            self.assertIsNone(rows[20.0]["accept_rate"])
            for kw in ({"end_time": 0.0, "step": 0.1}, {"end_time": 0.2, "step": 0.0},
                       {"end_time": 0.25, "step": 0.1}):
                with self.assertRaises(ValueError):
                    java_recorder.record_steps(_FakeClient([]), out, info, **kw)
            with self.assertRaises(ValueError):
                java_recorder.record_steps(_FakeClient([]), out, info, end_time=0.1, step=0.1, rsu_id="RSU_9")
            class Bad(_FakeClient):
                def __init__(self, mode):
                    super().__init__([{"t": 0.1, "vehicles": {}, "bsm": {}}])
                    self.mode = mode
                def call(self, fn, params=None):
                    if fn == "simulationStep":
                        return "失败" if self.mode == "step" else "仿真步进成功"
                    if fn == "getSimulationTime":
                        return "0.9" if self.mode == "time" else super().call(fn, params)
                    return super().call(fn, params)
                def call_json(self, fn, params=None):
                    if fn == "getAllVehiclesInfo" and self.mode == "vehicles":
                        return []
                    if fn == "getRsuReceivedBsms" and self.mode == "bsm":
                        return []
                    return super().call_json(fn, params)
            for mode in ("step", "time", "vehicles", "bsm"):
                with self.assertRaises(RuntimeError):
                    java_recorder.record_steps(Bad(mode), out, info, end_time=0.1, step=0.1)
            with self.assertRaises(RuntimeError):
                java_recorder.record_steps(_FakeClient([{"t": 0.1, "vehicles": {}, "bsm": {}}]),
                                           out, info, end_time=0.1, step=0.1)

    def test_record_steps_rejects_missing_messages_and_cursor_discontinuities(self) -> None:
        info = {"rsu_id": "RSU_1", "rsu_x": 10.0, "rsu_y": 20.0, "obu_types": ["car"]}

        def step(bsm, t=0.1):
            return _FakeClient([{
                "t": t,
                "vehicles": {"v1": {"xCoordinate": 10.0, "yCoordinate": 20.0, "vehicleType": "car"}},
                "bsm": bsm,
            }])

        msg = {"sequence": 1, "vehicleId": "v1", "generationTimeSeconds": 0.1,
               "receiveTimeSeconds": 0.1003, "x": 10.0, "y": 20.0}
        base = {"messages": [msg], "nextSequence": 1, "firstAvailableSequence": 1, "truncated": False}
        bad_responses = [
            {},
            {"nextSequence": 0, "firstAvailableSequence": 1, "truncated": False},
            {**base, "messages": "not-a-list"},
            {**base, "messages": [msg], "nextSequence": "1"},
            {**base, "messages": [msg], "firstAvailableSequence": None},
        ]
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            for index, bad in enumerate(bad_responses):
                with self.assertRaises(RuntimeError, msg=f"case {index}: {bad!r}"):
                    java_recorder.record_steps(step(bad), out / str(index), info, end_time=0.1, step=0.1)
            # 非截断响应跳过序列号（cursor=0，首条=2）必须拒绝。
            gap = {**base, "messages": [{**msg, "sequence": 2}], "nextSequence": 2}
            with self.assertRaises(RuntimeError):
                java_recorder.record_steps(step(gap), out / "gap", info, end_time=0.1, step=0.1)
            # firstAvailableSequence 不得回退。
            regress = [
                {"t": 0.1, "vehicles": {"v1": {"xCoordinate": 10.0, "yCoordinate": 20.0, "vehicleType": "car"}},
                 "bsm": {**base, "messages": [], "nextSequence": 0, "firstAvailableSequence": 2,
                         "truncated": True}},
                {"t": 0.2, "vehicles": {"v1": {"xCoordinate": 10.0, "yCoordinate": 20.0, "vehicleType": "car"}},
                 "bsm": {**base, "messages": [], "nextSequence": 0, "firstAvailableSequence": 1}},
            ]
            with self.assertRaises(RuntimeError):
                java_recorder.record_steps(_FakeClient(regress), out / "regress", info, end_time=0.2, step=0.1)
            # 一致的截断响应仍可记录并计数。
            truncated = step({**base, "messages": [{**msg, "sequence": 3}], "nextSequence": 3,
                              "firstAvailableSequence": 3, "truncated": True})
            meta = java_recorder.record_steps(truncated, out / "truncated", info, end_time=0.1, step=0.1)
            self.assertEqual((meta["truncated_any"], meta["next_sequence"], meta["received"]), (1, 3, 1))

    def test_real_probe_fixtures_parse_and_roundtrip(self) -> None:
        fixtures = Path(__file__).resolve().parents[1] / "benchmarks/wireless/fixtures"
        for mode in ("ideal", "phy", "phy_mac"):
            text = (fixtures / f"highM_30s_{mode}.txt").read_text(encoding="utf-8")
            rows = analysis.parse_probe_table(text)
            self.assertTrue(rows and sum(r["attempts"] for r in rows) > 0, mode)
            if mode == "phy_mac":
                stats = [ln for ln in text.splitlines() if ln.startswith("# stats ")]
                self.assertEqual(len(stats), 1, "phy_mac fixture must carry one # stats line")
                table_text = "\n".join(ln for ln in text.splitlines()
                                       if not ln.startswith("# stats ")) + "\n"
            else:
                table_text = text
            self.assertEqual(
                analysis.format_probe_table(rows, mode=mode, rsu="RSU_1", end_time=30, dt=0.1,
                                            bin_m=10),
                table_text,
                f"{mode} fixture must roundtrip through the canonical formatter",
            )

    def test_public_wireless_helpers_have_docstrings(self) -> None:
        for module in (analysis, variants, java_recorder, experiment):
            for name in module.__all__:
                obj = getattr(module, name)
                self.assertTrue(inspect.getdoc(obj), f"{module.__name__}.{name} missing docstring")
        for name, member in inspect.getmembers(analysis.BinAccumulator, inspect.isfunction):
            if not name.startswith("_"):
                self.assertTrue(inspect.getdoc(member), f"BinAccumulator.{name} missing docstring")

    def test_helpers(self) -> None:
        srv = socket.socket()
        srv.bind(("127.0.0.1", 0))
        srv.listen(1)
        port = srv.getsockname()[1]
        try:
            self.assertTrue(java_recorder.port_open(port))
        finally:
            srv.close()
        self.assertFalse(java_recorder.port_open(port))
        class P:
            pid = 7
            def __init__(self):
                self.terminated = False
            def poll(self):
                return None
            def terminate(self):
                self.terminated = True
            def kill(self):
                pass
            def wait(self, timeout=None):
                return 0
        proc = P()
        with patch.object(java_recorder.subprocess, "run") as run:
            java_recorder._kill(proc)
            if sys.platform == "win32":
                run.assert_called_once()
            else:
                self.assertTrue(proc.terminated)

    def test_record_run_and_main(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in ("net.b64", "decoded.xml", "java.exe", "jar.jar"):
                (root / name).write_bytes(b"x")
            class Proc:
                pid = 4321
                def poll(self):
                    return None
                def wait(self, timeout=None):
                    return 0
            client = _FakeClient(self._steps())
            orig_call = client.call
            def call(fn, params=None):
                return "开启仿真成功" if fn == "start" else orig_call(fn, params)
            client.call = call  # type: ignore[method-assign]
            calls = {"port": 0}
            def fake_port(port):
                calls["port"] += 1
                return calls["port"] == 2
            info = {"rsu_id": "RSU_1", "rsu_x": 10.0, "rsu_y": 20.0, "obu_types": ["car"]}
            with patch.object(java_recorder, "port_open", side_effect=fake_port), \
                    patch.object(java_recorder.subprocess, "Popen", return_value=Proc()), \
                    patch.object(java_recorder, "SocketSim", return_value=client), \
                    patch.object(java_recorder, "_kill") as kill, \
                    patch.object(java_recorder, "parse_net_info", return_value=info):
                meta = java_recorder.record_run(root / "net.b64", root / "decoded.xml", root / "out",
                                                end_time=0.2, step=0.1, java=root / "java.exe", jar=root / "jar.jar")
            self.assertEqual(meta["received"], 3)
            self.assertEqual(meta["jar_sha256"], java_recorder._sha256(root / "jar.jar"))
            self.assertTrue(client.closed)
            kill.assert_called_once()
            with self.assertRaises(FileNotFoundError):
                java_recorder.record_run(root / "missing", root / "decoded.xml", root / "out2",
                                         java=root / "java.exe", jar=root / "jar.jar")
            with patch.object(java_recorder, "port_open", return_value=True):
                with self.assertRaises(RuntimeError):
                    java_recorder.record_run(root / "net.b64", root / "decoded.xml", root / "out2",
                                             java=root / "java.exe", jar=root / "jar.jar")
            class NoStart:
                def call(self, fn, params=None):
                    return "开启仿真失败"
                def close(self):
                    pass
            def fake_port2(port):
                fake_port2.n += 1
                return fake_port2.n == 2
            fake_port2.n = 0
            with patch.object(java_recorder, "port_open", side_effect=fake_port2), \
                    patch.object(java_recorder.subprocess, "Popen", return_value=Proc()), \
                    patch.object(java_recorder, "SocketSim", return_value=NoStart()), \
                    patch.object(java_recorder, "_kill"), \
                    patch.object(java_recorder, "parse_net_info", return_value=info):
                with self.assertRaises(RuntimeError):
                    java_recorder.record_run(root / "net.b64", root / "decoded.xml", root / "out2",
                                             end_time=0.1, step=0.1, java=root / "java.exe", jar=root / "jar.jar")


class TestExperiment(TestCase):
    def test_run_probe(self) -> None:
        text = analysis.format_probe_table(_table(), mode="phy", rsu="RSU_1", end_time=1.0, dt=0.1)
        class Done:
            returncode, stdout, stderr = 0, text, ""
        with patch.object(experiment.subprocess, "run", return_value=Done()) as run:
            rows, wall, out = experiment.run_probe("exe", "net.xml", "phy", 1.0)
        self.assertEqual(rows[0]["accept_rate"], 0.5)
        self.assertEqual(out, text)
        env = run.call_args.kwargs["env"]
        self.assertEqual(env["LS_WIRELESS_MODE"], "phy")
        self.assertFalse(any(k.startswith("LS_") and k != "LS_WIRELESS_MODE" for k in env))
        class Fail:
            returncode, stdout, stderr = 2, "", "bad"
        with patch.object(experiment.subprocess, "run", return_value=Fail()):
            with self.assertRaises(RuntimeError):
                experiment.run_probe("exe", "net.xml", "phy", 1.0)

    def test_main_paths(self) -> None:
        names = ("base", "obu_tx10", "rsu_tx10")
        meta = {"variants": {n: {} for n in names}}
        def fake_probe(exe, xml, mode, end_time):
            return (_table(0.4 if mode == "ideal" and "obu_tx10" in str(xml) else 0.5), 0.01, "raw")
        def fake_record(net_enc, decoded, out_dir, **kw):
            out_dir.mkdir(parents=True, exist_ok=True)
            (out_dir / "bins.txt").write_text(analysis.format_probe_table(
                _table(0.3), mode="java", rsu="RSU_1", end_time=300.0, dt=0.1), encoding="utf-8")
            return {k: 1 for k in ("attempts", "received", "match_mismatch", "delay_over_0_1s", "truncated_any",
                                   "wall_clock_s", "first_available_sequence", "next_sequence",
                                   "net_encoded_sha256", "jar_sha256")}
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            exe = root / "probe.exe"
            exe.write_bytes(b"x")
            with patch.object(experiment.variants, "generate", return_value=meta), \
                    patch.object(experiment, "run_probe", return_value=(_table(0.5), 0.01, "raw")), \
                    contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(experiment.main(["--base", "b.xml", "--out-dir", str(root / "o1"),
                                                  "--probe-exe", str(exe), "--skip-java"]), 0)
                summary = json.loads((root / "o1/summary.json").read_text(encoding="utf-8"))
                self.assertTrue(summary["ideal_unchanged"])
                self.assertEqual(summary["java"], {})
            with patch.object(experiment.variants, "generate", return_value=meta), \
                    patch.object(experiment, "run_probe", side_effect=fake_probe), \
                    patch.object(java_recorder, "record_run", side_effect=fake_record) as rec, \
                    contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(experiment.main(["--base", "b.xml", "--out-dir", str(root / "o2"),
                                                  "--probe-exe", str(exe), "--end-time", "300", "--repeats", "2"]), 1)
            self.assertEqual(rec.call_count, 6)
            summary = json.loads((root / "o2/summary.json").read_text(encoding="utf-8"))
            self.assertFalse(summary["ideal_unchanged"])
            self.assertEqual(set(summary["comparisons_java_vs_rust_phy"]), set(names))
            self.assertAlmostEqual(summary["comparisons_java_vs_rust_phy"]["base"][0]["accept_rate_delta"], 0.2)
            for bad_args in (["--base", "b.xml", "--out-dir", str(root / "o3"), "--probe-exe", str(root / "no"), "--skip-java"],
                             ["--base", "b.xml", "--out-dir", str(root / "o4"), "--probe-exe", str(exe), "--skip-java", "--repeats", "0"]):
                with self.assertRaises((FileNotFoundError, ValueError)):
                    experiment.main(bad_args)
