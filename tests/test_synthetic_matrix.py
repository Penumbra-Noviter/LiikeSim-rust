"""0.7.0 五类合成路网正式矩阵执行器契约与防篡改测试。"""
from __future__ import annotations

import json
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any
from unittest import TestCase

from benchmarks.model_validation.synthetic.matrix import evidence
from benchmarks.model_validation.synthetic.matrix import run as matrix
from benchmarks.model_validation.synthetic.v1 import check as v1_check

__all__ = []


def _fake_session_factory(*, java_drop_fail: set[str] | None = None,
                          mutate: Any = None) -> Any:
    """构造满足各 profile 协议载荷结构的假会话 runner（不启动任何进程）。"""
    fail_repeats = java_drop_fail or set()

    def _run(profile: dict[str, Any], spec: dict[str, Any], *, session_dir: Path, **_kw: Any) -> dict[str, Any]:
        pid = profile["id"]
        engine, arm, repeat = spec["engine"], spec["arm"], spec["repeat"]
        timing = profile["timing"]
        tick_s = float(timing["tick_s"])
        total_ticks = int(timing["total_ticks"])
        origins = [int(x) for x in profile["network"]["origins"]]
        exits = [int(x) for x in profile["network"]["exits"]]
        pairs = [(int(p.split("->")[0]), int(p.split("->")[1])) for p in profile["network"]["od_pairs"]]

        ledger: dict[str, dict[str, Any]] = {}
        origin_c: dict[str, int] = {str(o): 0 for o in origins}
        exit_c: dict[str, int] = {str(e): 0 for e in exits}
        od_c: dict[str, int] = {}
        for idx, (o, e) in enumerate(pairs, start=1):
            vid = f"v{idx}"
            ledger[vid] = {
                "first_edge": o, "last_edge": e, "last_nontransfer_edge": e,
                "first_tick": 1, "last_tick": 50, "samples": 50, "nontransfer_samples": 50,
                "exited": True, "exit_tick": 51,
            }
            origin_c[str(o)] += 1
            exit_c[str(e)] += 1
            od_c[f"{o}->{e}"] = 1

        events = list(profile["arms"][arm].get("events") or ())
        receipts = []
        lane_events = []
        signal_events = []
        set_limit_reply = ""
        for ev in events:
            cmd, params, tick = ev["command"], dict(ev["params"]), int(ev["tick"])
            reply, _exact = evidence.EVENT_OK_REPLIES[cmd]
            t = tick // 10 if tick % 10 == 0 else tick * tick_s
            receipts.append({"tick": tick, "t": t, "command": cmd, "params": params, "reply": reply, "ok": True})
            if cmd == "setRsuSpeedLimit":
                set_limit_reply = reply
            elif cmd == "setLaneOpen":
                lane_events.append({
                    "t": t, "tick": tick, "edge": params["edgeId"], "lane": params["laneId"],
                    "is_open": params["isOpen"], "reply": reply, "ok": True,
                })
            else:
                signal_events.append({"t": t, "tick": tick, "command": cmd, "params": params, "reply": reply})

        signal_obs = []
        if timing.get("phase_observations"):
            pobs = timing["phase_observations"]
            nodes = sorted(int(n) for n in profile["network"].get("signal_nodes", []))
            for tick in range(int(pobs["first_tick"]), int(pobs["last_tick"]) + 1, int(pobs["step_ticks"])):
                t = tick // 10
                for node in nodes:
                    shift = 0
                    if pid == "signal_corridor" and node == 2:
                        if arm == "control" and 80 < t <= 200:
                            shift = 20
                        elif arm == "offset10":
                            shift = 10
                    phase = 1 + ((t - shift - 1) % 40) // 20
                    signal_obs.append({
                        "t": t, "tick": tick, "traffic_light_id": node,
                        "reply": json.dumps({"currentPhaseId": phase}), "current_phase_id": phase,
                    })

        zone_speed = None
        zone_n = 0
        zone_edges: dict[str, int] = {}
        if profile.get("vsl_zone"):
            zone_edges = {str(r): 10 for r in profile["vsl_zone"]["whole_roads"]}
            zone_n = 10 * len(zone_edges)
            if arm == "baseline":
                zone_speed = 20.0
            elif engine == "java" and repeat in fail_repeats:
                zone_speed = 19.5
            else:
                zone_speed = 11.0

        window_stats: dict[str, dict[str, Any]] = {}
        lane_samples: dict[str, int] = {}
        edge_transitions: dict[str, int] = {}
        crossings: dict[str, list[list[int]]] = {}
        if pid == "bottleneck_lane_highway":
            lane_samples = {"1:1": 10, "1:2": 10, "1:3": 10, "2:1": 10, "2:2": 10}
            edge_transitions = {"1:3->2:2": 3}
            share_map = {"pre": (5, 5), "closure": (0, 10) if arm == "closure" else (5, 5), "post": (5, 5)}
            for wname, (l1, l2) in share_map.items():
                window_stats[wname] = {
                    "lane_samples": {"2:1": l1, "2:2": l2},
                    "edge_mean_speed": {"2": 15.0},
                    "edge_transitions": {}, "edge_stopped_samples": {},
                }
        elif pid == "signalized_intersection":
            window_stats = {
                "ew_red_ns_green": {"lane_samples": {}, "edge_mean_speed": {"1": 1.0},
                                    "edge_transitions": {"3:1->4:1": 2}, "edge_stopped_samples": {"1": 5}},
                "pre_ew_green": {"lane_samples": {}, "edge_mean_speed": {"3": 1.0},
                                 "edge_transitions": {"1:1->2:1": 2}, "edge_stopped_samples": {"3": 5}},
                "control_ew_red": {
                    "lane_samples": {}, "edge_mean_speed": {"1": 2.0 if arm == "control" else 15.0},
                    "edge_transitions": {"1:1->2:1": 0 if arm == "control" else 3},
                    "edge_stopped_samples": {"1": 20 if arm == "control" else 0},
                },
                "control_ns_green": {"lane_samples": {}, "edge_mean_speed": {},
                                     "edge_transitions": {"3:1->4:1": 2}, "edge_stopped_samples": {}},
                "recovery_ew_green": {"lane_samples": {"2:1": 5}, "edge_mean_speed": {},
                                      "edge_transitions": {"1:1->2:1": 2}, "edge_stopped_samples": {}},
            }
        elif pid == "signal_corridor":
            window_stats = {
                "recovery": {"lane_samples": {}, "edge_mean_speed": {}, "edge_transitions": {}, "edge_stopped_samples": {}},
                "paired_entry": {"lane_samples": {}, "edge_mean_speed": {}, "edge_transitions": {}, "edge_stopped_samples": {}},
            }
            if arm == "baseline":
                crossings = {
                    "v1": [[1, 2, 860], [2, 3, 900]],
                    "v2": [[4, 5, 1060]],
                    "v3": [[6, 7, 1060]],
                }
                crossings["v2"].append([4, 5, 2260])
                crossings["v3"].append([6, 7, 2260])
                ledger["v2"]["samples"] += 1
                ledger["v3"]["samples"] += 1
            elif arm == "control":
                crossings = {
                    "v1": [[1, 2, 860], [2, 3, 1060]],
                    "v2": [[4, 5, 1060]],
                    "v3": [[6, 7, 860]],
                }
                crossings["v2"].append([4, 5, 2260])
                crossings["v3"].append([6, 7, 2260])
            else:
                crossings = {"v1": [[1, 2, 860], [2, 3, 950]], "v2": [[4, 5, 1060]], "v3": [[6, 7, 960]]}
            if arm == "baseline":
                crossings["v1"] = [[1, 2, 460], [2, 3, 500], [1, 2, 860], [2, 3, 900], [1, 2, 1260], [2, 3, 1300]]
                crossings["v2"] = [[4, 5, 1060], [4, 5, 2260]]
                crossings["v3"] = [[6, 7, 1060], [6, 7, 2260]]
            elif arm == "control":
                crossings["v1"] = [[1, 2, 460], [2, 3, 500], [1, 2, 860], [2, 3, 1060], [1, 2, 1260], [2, 3, 1460]]
                crossings["v2"] = [[4, 5, 1060], [4, 5, 2260]]
                crossings["v3"] = [[6, 7, 860], [6, 7, 2260]]

        # 构造满足 signal_corridor 精确路径校验的账本：每条 crossing 的首尾与 OD 一致，且 start<=end
        if pid == "signal_corridor":
            for vid in ("v1", "v2", "v3"):
                last_t = max(c[2] for c in crossings[vid])
                ledger[vid]["last_tick"] = max(ledger[vid]["last_tick"], last_t)
                ledger[vid]["exit_tick"] = ledger[vid]["last_tick"] + 1
            if arm in ("baseline", "control"):
                crossings["v1"] = [[1, 2, 460], [2, 3, 500]] if arm == "baseline" else [[1, 2, 460], [2, 3, 500]]
                # 仅保留一次完整干线路径供 routes_ok 匹配（1->2, 2->3）；另加独立车辆覆盖窗口。
                ledger = {}
                origin_c = {"1": 0, "4": 0, "6": 0}
                exit_c = {"3": 0, "5": 0, "7": 0}
                od_c = {"1->3": 0, "4->5": 0, "6->7": 0}
                specs = (
                    ("p1", 1, 3, [[1, 2, 460], [2, 3, 500]]),
                    ("c1", 1, 3, [[1, 2, 860], [2, 3, 900 if arm == "baseline" else 1060]]),
                    ("b1", 4, 5, [[4, 5, 1060]]),
                    ("b2", 4, 5, [[4, 5, 2260]]),
                    ("s1", 6, 7, [[6, 7, 1060 if arm == "baseline" else 860]]),
                    ("s2", 6, 7, [[6, 7, 2260]]),
                )
                crossings = {}
                for vid, o, e, tr in specs:
                    crossings[vid] = tr
                    ledger[vid] = {
                        "first_edge": o, "last_edge": e, "last_nontransfer_edge": e,
                        "first_tick": 1, "last_tick": tr[-1][2], "samples": 10, "nontransfer_samples": 10,
                        "exited": True, "exit_tick": tr[-1][2] + 1,
                    }
                    origin_c[str(o)] += 1
                    exit_c[str(e)] += 1
                    od_c[f"{o}->{e}"] += 1
            else:
                crossings = {"c1": [[1, 2, 860], [2, 3, 950]], "b1": [[4, 5, 1060]], "s1": [[6, 7, 960]]}
                ledger = {
                    "c1": {"first_edge": 1, "last_edge": 3, "last_nontransfer_edge": 3, "first_tick": 1,
                           "last_tick": 950, "samples": 10, "nontransfer_samples": 10, "exited": True, "exit_tick": 951},
                    "b1": {"first_edge": 4, "last_edge": 5, "last_nontransfer_edge": 5, "first_tick": 1,
                           "last_tick": 1060, "samples": 10, "nontransfer_samples": 10, "exited": True, "exit_tick": 1061},
                    "s1": {"first_edge": 6, "last_edge": 7, "last_nontransfer_edge": 7, "first_tick": 1,
                           "last_tick": 960, "samples": 10, "nontransfer_samples": 10, "exited": True, "exit_tick": 961},
                }
                origin_c = {"1": 1, "4": 1, "6": 1}
                exit_c = {"3": 1, "5": 1, "7": 1}
                od_c = {"1->3": 1, "4->5": 1, "6->7": 1}

        entered = len(ledger)
        payload = {
            "start_attempts": 2 if engine == "java" else 1,
            "start_replies": (["开启仿真失败：null", "开启仿真成功"] if engine == "java" else ["开启仿真成功"]),
            "first_start_failure": "开启仿真失败：null" if engine == "java" else None,
            "arm_network": {"bytes": profile["network"]["bytes"]},
            "tick_stats": {
                "total_ticks": total_ticks, "ticks_completed": total_ticks,
                "first_time_s": tick_s, "last_time_s": float(timing["duration_s"]),
                "time_monotonic": True, "max_time_error_s": 0.0,
            },
            "event_receipts": receipts,
            "vehicle_ledger": ledger,
            "run": {
                "id": f"{engine}-{arm}", "engine": engine, "arm": arm,
                "limit_kmh": 40.0 if set_limit_reply else None,
                "apply_t": 60 if set_limit_reply else None,
                "duration_s": float(timing["duration_s"]),
                "entered": entered, "exited": entered, "present_end": 0, "conservation_ok": True,
                "origins": origin_c, "exits": exit_c, "od": od_c, "invalid_last_edges": {},
                "zone_window_mean_speed": zone_speed, "zone_window_samples": zone_n,
                "zone_edge_samples": zone_edges, "zone_window_over_limit_ratio": 0.0 if zone_n else None,
                "zone_before_limit_mean_speed": 20.0 if zone_n else None,
                "zone_before_limit_samples": 5 if zone_n else 0,
                "set_limit_reply": set_limit_reply, "sentinel_ok": True, "time_checks_ok": True,
                "errors": [], "valid": True, "lane_events": lane_events,
                "signal_events": signal_events, "signal_observations": signal_obs,
                **({"crossings": crossings} if pid == "signal_corridor" else {}),
                "lane_samples": lane_samples, "edge_transitions": edge_transitions,
                "window_stats": window_stats, "wall_seconds": 0.1,
            },
        }
        if mutate is not None:
            mutate(profile, spec, payload)
        return payload

    return _run


class TestSyntheticMatrix(TestCase):
    def _fake_bins(self, root: Path) -> tuple[Path, Path, Path, Path]:
        exe = root / "rs.exe"
        traj = root / "traj.exe"
        jar = root / "orig.jar"
        java = root / "java.exe"
        for p in (exe, traj, jar, java):
            p.write_bytes(b"stub")
        return exe, traj, jar, java

    def test_formal_requires_explicit_confirmation(self) -> None:
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "formal"
            rc = matrix.execute_matrix(mode="formal", out_dir=out, confirm_formal=False)
            self.assertEqual(rc, 2)
            self.assertFalse(out.exists())
            rc_port = matrix.execute_matrix(mode="formal", out_dir=out, confirm_formal=True, port=7050)
            self.assertEqual(rc_port, 2)
            self.assertFalse(out.exists())

    def test_smoke_all_five_profiles_and_verify(self) -> None:
        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            exe, traj, _, _ = self._fake_bins(base)
            out = base / "smoke"
            with unittest_patch_traj():
                rc = matrix.execute_matrix(
                    mode="smoke", out_dir=out, exe=exe, traj_exe=traj,
                    session_runner=_fake_session_factory(),
                )
            self.assertEqual(rc, 0)
            manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
            self.assertFalse(manifest["formal_matrix"])
            self.assertEqual(manifest["overall_verdict"], evidence.SMOKE_VERDICT)
            self.assertEqual(set(manifest["profiles"]), set(v1_check.PROFILES))
            inv = json.loads((out / "inventory.json").read_text(encoding="utf-8"))
            for name, item in inv["profiles"].items():
                self.assertEqual(item["formal_verdict"], evidence.SMOKE_VERDICT)
                self.assertTrue(all(item["integrity_checks"].values()), name)
                self.assertTrue(item["java_checks_not_run"], name)
                self.assertTrue(all(s["engine"] == "rust" for s in item["sessions"]))
            ok, detail = matrix.verify_matrix_dir(out)
            self.assertTrue(ok, detail)
            # 拒绝覆盖非空目录
            self.assertEqual(matrix.execute_matrix(mode="smoke", out_dir=out, exe=exe, traj_exe=traj,
                                                   session_runner=_fake_session_factory()), 2)
            # 篡改 manifest formal_matrix / all_ok / inventory formal_verdict 必须失败
            manifest_path = out / "manifest.json"
            raw_manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            for patch in ({"formal_matrix": True}, {"all_ok": False}, {"exit_code": 1},
                          {"profiles": raw_manifest["profiles"] + [raw_manifest["profiles"][0]]}):
                manifest_path.write_text(json.dumps({**raw_manifest, **patch}), encoding="utf-8")
                self.assertFalse(matrix.verify_matrix_dir(out)[0], patch)
            manifest_path.write_text(json.dumps(raw_manifest), encoding="utf-8")
            inv_path = out / "inventory.json"
            raw_inv = json.loads(inv_path.read_text(encoding="utf-8"))
            bad_inv = json.loads(json.dumps(raw_inv))
            bad_inv["profiles"]["multi_entry_exit_highway"]["formal_verdict"] = "supported"
            inv_path.write_text(json.dumps(bad_inv), encoding="utf-8")
            self.assertFalse(matrix.verify_matrix_dir(out)[0])
            inv_path.write_text(json.dumps(raw_inv), encoding="utf-8")
            # 多余会话目录必须使 session_matrix 变红
            extra_dir = out / "multi_entry_exit_highway" / "sessions" / "rust__extra__default"
            extra_dir.mkdir()
            ok_extra, detail_extra = matrix.verify_matrix_dir(out)
            self.assertFalse(ok_extra)
            self.assertFalse(detail_extra["integrity_match"])
            extra_dir.rmdir()
            # 篡改封签必须被离线复核捕获
            tampered = out / "multi_entry_exit_highway" / "sessions" / "rust__baseline__default" / "data.json"
            tampered.write_text(tampered.read_text(encoding="utf-8") + " ", encoding="utf-8")
            ok_after, detail_after = matrix.verify_matrix_dir(out)
            self.assertFalse(ok_after)
            self.assertEqual(detail_after["profile_verdicts"]["multi_entry_exit_highway"], evidence.SMOKE_VERDICT)
            self.assertFalse(detail_after["integrity_match"])

    def test_formal_verdicts_and_integrity_falsification(self) -> None:
        cases = (
            (set(), "supported"),
            ({"r2"}, "inconclusive"),
            ({"r1", "r2", "r3"}, "not_supported"),
        )
        for fail_set, expected in cases:
            with self.subTest(expected=expected), TemporaryDirectory() as tmp:
                base = Path(tmp)
                exe, traj, jar, java = self._fake_bins(base)
                out = base / "formal"
                with unittest_patch_traj():
                    rc = matrix.execute_matrix(
                        mode="formal", out_dir=out, profiles=["multi_entry_exit_highway"],
                        confirm_formal=True, exe=exe, traj_exe=traj, jar=jar, java=java,
                        session_runner=_fake_session_factory(java_drop_fail=fail_set),
                    )
                self.assertEqual(rc, 0)
                ok, detail = matrix.verify_matrix_dir(out)
                self.assertTrue(ok, detail)
                self.assertEqual(detail["overall_verdict"], expected)
                if expected == "inconclusive":
                    inv_i = json.loads((out / "inventory.json").read_text(encoding="utf-8"))
                    self.assertFalse(inv_i["profiles"]["multi_entry_exit_highway"]["checks"]["java_control_zone_speed_drops"])
                    self.assertIn("java_control_zone_speed_drops", (out / "REPORT.md").read_text(encoding="utf-8"))

        # signal_corridor formal supported（覆盖 offset10、crossings 与精确 signal_events）
        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            exe, traj, jar, java = self._fake_bins(base)
            out = base / "corridor"
            with unittest_patch_traj():
                self.assertEqual(matrix.execute_matrix(
                    mode="formal", out_dir=out, profiles=["signal_corridor"], confirm_formal=True,
                    exe=exe, traj_exe=traj, jar=jar, java=java, session_runner=_fake_session_factory(),
                ), 0)
            ok_c, detail_c = matrix.verify_matrix_dir(out)
            self.assertTrue(ok_c, detail_c)
            self.assertEqual(detail_c["overall_verdict"], "supported")

        # 篡改账本、未注册 OD、lane_events 不一致、事件回执、相位观察、负数误差与 JVM start 次数都必须判 invalid
        def _add_unreg_od(p: dict[str, Any], s: dict[str, Any], d: dict[str, Any]) -> None:
            d["vehicle_ledger"]["bad"] = {
                "first_edge": 1, "last_edge": 4, "last_nontransfer_edge": 4,
                "first_tick": 1, "last_tick": 10, "samples": 10, "nontransfer_samples": 10,
                "exited": True, "exit_tick": 11,
            }
            r = d["run"]
            r["entered"] += 1
            r["exited"] += 1
            r["origins"]["1"] += 1
            r["exits"]["4"] += 1
            r["od"]["1->4"] = r["od"].get("1->4", 0) + 1

        def _mismatch_lane_ev(p: dict[str, Any], s: dict[str, Any], d: dict[str, Any]) -> None:
            if d["run"]["lane_events"]:
                d["run"]["lane_events"][0]["tick"] += 1

        mutations = (
            ("multi_entry_exit_highway", lambda p, s, d: d["vehicle_ledger"].pop(next(iter(d["vehicle_ledger"])))),
            ("multi_entry_exit_highway", lambda p, s, d: d["event_receipts"].__setitem__(0, {**d["event_receipts"][0], "reply": "失败"})
             if d["event_receipts"] else None),
            ("signalized_intersection", lambda p, s, d: d["run"]["signal_observations"].pop()),
            ("multi_entry_exit_highway", lambda p, s, d: d.update({"start_attempts": 3, "start_replies": ["a", "b", "开启仿真成功"]}) if s["engine"] == "java" else None),
            ("multi_entry_exit_highway", lambda p, s, d: d.update({"start_attempts": 2, "start_replies": ["开启仿真成功", "开启仿真成功"]}) if s["engine"] == "java" else None),
            ("multi_entry_exit_highway", lambda p, s, d: d["tick_stats"].__setitem__("max_time_error_s", -1.0)),
            ("signalized_intersection", _add_unreg_od),
            ("bottleneck_lane_highway", _mismatch_lane_ev),
        )
        for idx, (profile_name, mut) in enumerate(mutations):
            with self.subTest(mutation=idx), TemporaryDirectory() as tmp:
                base = Path(tmp)
                exe, traj, jar, java = self._fake_bins(base)
                out = base / "bad"
                with unittest_patch_traj():
                    rc = matrix.execute_matrix(
                        mode="formal", out_dir=out, profiles=[profile_name],
                        confirm_formal=True, exe=exe, traj_exe=traj, jar=jar, java=java,
                        session_runner=_fake_session_factory(mutate=mut),
                    )
                self.assertEqual(rc, 1)
                manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
                self.assertEqual(manifest["overall_verdict"], "invalid")

    def test_traj_repro_and_post_run_drift_falsification(self) -> None:
        from unittest.mock import patch

        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            exe, traj, jar, java = self._fake_bins(base)
            out = base / "bad_traj"
            bad_repro = {"ok": True, "hashes": ["aa" * 32, "bb" * 32], "bytes": [100, 100]}
            with patch.object(matrix.mv, "run_traj_repro", return_value=bad_repro):
                rc = matrix.execute_matrix(mode="smoke", out_dir=out, profiles=["multi_entry_exit_highway"],
                                           exe=exe, traj_exe=traj, session_runner=_fake_session_factory())
            self.assertEqual(rc, 1)
            inv = json.loads((out / "inventory.json").read_text(encoding="utf-8"))
            self.assertFalse(inv["profiles"]["multi_entry_exit_highway"]["integrity_checks"]["session_matrix"])
            self.assertFalse(matrix.verify_matrix_dir(out)[0])
        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            exe, traj, jar, java = self._fake_bins(base)
            out = base / "drift"

            def _drift_bin(profile: dict[str, Any], spec: dict[str, Any], **kw: Any) -> dict[str, Any]:
                exe.write_bytes(b"stub-changed")
                return _fake_session_factory()(profile, spec, **kw)

            with unittest_patch_traj():
                rc = matrix.execute_matrix(mode="formal", out_dir=out, profiles=["multi_entry_exit_highway"],
                                           confirm_formal=True, exe=exe, traj_exe=traj, jar=jar, java=java,
                                           session_runner=_drift_bin)
            self.assertEqual(rc, 1)
            inv = json.loads((out / "inventory.json").read_text(encoding="utf-8"))
            item = inv["profiles"]["multi_entry_exit_highway"]
            self.assertEqual(item["formal_verdict"], "invalid")
            self.assertTrue(all(not r["input_fingerprints"] for r in item["repeat_checks"].values()))

    def test_resume_skips_sealed_and_never_reruns_failure(self) -> None:
        calls: list[str] = []

        def flaky(profile: dict[str, Any], spec: dict[str, Any], **kw: Any) -> dict[str, Any]:
            calls.append(spec["key"])
            if spec["arm"] == "control":
                raise RuntimeError("boom")
            return _fake_session_factory()(profile, spec, **kw)

        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            exe, traj, _, _ = self._fake_bins(base)
            out = base / "resume"
            with unittest_patch_traj():
                self.assertEqual(matrix.execute_matrix(
                    mode="smoke", out_dir=out, profiles=["multi_entry_exit_highway"],
                    exe=exe, traj_exe=traj, session_runner=flaky,
                ), 1)
                self.assertEqual(calls, ["rust__baseline__default", "rust__control__default"])
                calls.clear()
                self.assertEqual(matrix.execute_matrix(
                    mode="smoke", out_dir=out, profiles=["multi_entry_exit_highway"],
                    exe=exe, traj_exe=traj, resume=True, session_runner=flaky,
                ), 1)
                # 已密封通过的 baseline 与已失败的 control（reruns=0）都不应再调用 runner
                self.assertEqual(calls, [])

    def test_resume_rebuilds_missing_manifest_after_interruption(self) -> None:
        calls: list[str] = []

        def interrupted(profile: dict[str, Any], spec: dict[str, Any], **kw: Any) -> dict[str, Any]:
            calls.append(spec["key"])
            if spec["arm"] == "control":
                raise KeyboardInterrupt()
            return _fake_session_factory()(profile, spec, **kw)

        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            exe, traj, _, _ = self._fake_bins(base)
            out = base / "interrupted"
            with unittest_patch_traj():
                with self.assertRaises(KeyboardInterrupt):
                    matrix.execute_matrix(
                        mode="smoke", out_dir=out, profiles=["multi_entry_exit_highway"],
                        exe=exe, traj_exe=traj, session_runner=interrupted,
                    )
                self.assertTrue((out / "inputs.json").is_file())
                self.assertFalse((out / "manifest.json").exists())
                self.assertTrue((out / "multi_entry_exit_highway" / "sessions" /
                                 "rust__baseline__default" / "sha256.txt").is_file())

                resumed_calls: list[str] = []

                def resumed(profile: dict[str, Any], spec: dict[str, Any], **kw: Any) -> dict[str, Any]:
                    resumed_calls.append(spec["key"])
                    return _fake_session_factory()(profile, spec, **kw)

                self.assertEqual(matrix.execute_matrix(
                    mode="smoke", out_dir=out, profiles=["multi_entry_exit_highway"],
                    exe=exe, traj_exe=traj, resume=True, session_runner=resumed,
                ), 0)
                self.assertEqual(resumed_calls, ["rust__control__default"])
                manifest = json.loads((out / "manifest.json").read_text(encoding="utf-8"))
                self.assertEqual(manifest["mode"], "smoke")
                self.assertTrue(manifest["all_ok"])
                ok, detail = matrix.verify_matrix_dir(out)
                self.assertTrue(ok, detail)
                self.assertTrue((out / "multi_entry_exit_highway" / "rust__control__default.interrupted").is_dir())

    def test_resume_preserves_unsealed_trajectory_but_never_replaces_a_seal(self) -> None:
        with TemporaryDirectory() as tmp:
            cell = Path(tmp) / "traj_repro"
            cell.mkdir()
            data = cell / "data.json"
            data.write_bytes(b"partial")
            calls: list[Path] = []

            def run(directory: Path) -> dict[str, bool]:
                calls.append(directory)
                return {"ok": True}

            _, state = evidence.load_or_run_sealed(cell, {}, run, resume=False, verify_only=True)
            self.assertEqual(state, "damaged")
            self.assertEqual(data.read_bytes(), b"partial")
            self.assertEqual(calls, [])
            _, state = evidence.load_or_run_sealed(cell, {}, run, resume=True, verify_only=False)
            self.assertEqual(state, "ok")
            self.assertEqual((cell.with_name("traj_repro.interrupted") / "data.json").read_bytes(), b"partial")
            seal_path = cell / "sha256.txt"
            seal = seal_path.read_bytes()
            seal_path.write_bytes(b"\xff")
            _, state = evidence.load_or_run_sealed(cell, {}, run, resume=True, verify_only=False)
            self.assertEqual(state, "damaged")
            self.assertEqual(seal_path.read_bytes(), b"\xff")
            seal_path.write_bytes(seal)
            data.rename(cell / "missing-data")
            _, state = evidence.load_or_run_sealed(cell, {}, run, resume=True, verify_only=False)
            self.assertEqual(state, "damaged")
            self.assertEqual(calls, [cell])
            self.assertEqual(seal_path.read_bytes(), seal)

    def test_repeated_interruptions_preserve_attempts_and_reject_extra_sessions(self) -> None:
        key = "java__control__r3"
        calls: list[str] = []

        def run(profile: dict[str, Any], spec: dict[str, Any], **kw: Any) -> dict[str, Any]:
            calls.append(spec["key"])
            attempt = calls.count(key)
            if spec["key"] == key and attempt <= 2:
                (kw["session_dir"] / "server.log").write_text(str(attempt), encoding="utf-8")
                raise KeyboardInterrupt()
            return _fake_session_factory()(profile, spec, **kw)

        with TemporaryDirectory() as tmp, unittest_patch_traj():
            base = Path(tmp)
            exe, traj, jar, java = self._fake_bins(base)
            out = base / "formal"
            profile_dir = out / "multi_entry_exit_highway"
            sessions = profile_dir / "sessions"

            def execute(*, resume: bool) -> int:
                return matrix.execute_matrix(
                    mode="formal", out_dir=out, profiles=[profile_dir.name], confirm_formal=True,
                    exe=exe, traj_exe=traj, jar=jar, java=java, session_runner=run, resume=resume,
                )

            with self.assertRaises(KeyboardInterrupt):
                execute(resume=False)
            sealed = {p: p.read_bytes() for p in sessions.glob("*/sha256.txt")}
            self.assertEqual(len(sealed), 7)
            with self.assertRaises(KeyboardInterrupt):
                execute(resume=True)
            self.assertFalse((out / "manifest.json").exists())
            self.assertEqual(execute(resume=True), 0)
            self.assertEqual(calls[7:], [key, key, key])
            self.assertEqual({p: p.read_bytes() for p in sealed}, sealed)
            for suffix, expected in (("", "1"), ("-2", "2")):
                log = profile_dir / f"{key}.interrupted{suffix}" / "server.log"
                self.assertEqual(log.read_text(encoding="utf-8"), expected)
            ok, detail = matrix.verify_matrix_dir(out)
            self.assertTrue(ok, detail)
            self.assertEqual(detail["overall_verdict"], "supported")

            # 即使名称与备份相同，计划外的会话目录仍必须被拒绝。
            (sessions / f"{key}.interrupted").mkdir()
            ok, detail = matrix.verify_matrix_dir(out)
            self.assertFalse(ok)
            self.assertFalse(detail["integrity_match"])


    def test_verify_is_portable_across_archive_and_program_paths(self) -> None:
        import shutil

        with TemporaryDirectory() as tmp:
            base = Path(tmp)
            exe, traj, _, _ = self._fake_bins(base)
            out = base / "smoke"
            with unittest_patch_traj():
                self.assertEqual(matrix.execute_matrix(
                    mode="smoke", out_dir=out, exe=exe, traj_exe=traj,
                    session_runner=_fake_session_factory(),
                ), 0)
            moved = base / "moved_archive"
            shutil.copytree(out, moved)
            ok, detail = matrix.verify_matrix_dir(moved)
            self.assertTrue(ok, detail)
            self.assertTrue(detail["archive_only_ok"])
            self.assertEqual(detail["program_status"]["status"], "verified")

            relocated_dir = base / "relocated"
            relocated_dir.mkdir()
            moved_exe, moved_traj = relocated_dir / "rs.exe", relocated_dir / "traj.exe"
            shutil.copy2(exe, moved_exe)
            shutil.copy2(traj, moved_traj)
            exe.unlink()
            traj.unlink()
            ok_missing, missing = matrix.verify_matrix_dir(moved)
            self.assertFalse(ok_missing)
            self.assertTrue(missing["archive_only_ok"])
            self.assertFalse(missing["binary_ok"])
            self.assertEqual(missing["program_status"]["status"], "missing")
            self.assertEqual(set(missing["unverified"]), {"binaries.exe", "binaries.traj_exe"})
            ok_relocated, relocated = matrix.verify_matrix_dir(moved, exe=moved_exe, traj_exe=moved_traj)
            self.assertTrue(ok_relocated, relocated)
            self.assertEqual(relocated["program_status"]["status"], "relocated")
            self.assertTrue(relocated["inputs_ok"])

            replaced = relocated_dir / "replacement.exe"
            replaced.write_bytes(b"rebuilt-binary")
            ok_drift, drift = matrix.verify_matrix_dir(moved, exe=replaced, traj_exe=moved_traj)
            self.assertFalse(ok_drift)
            self.assertTrue(drift["archive_only_ok"])
            self.assertEqual(drift["program_status"]["status"], "drift")
            self.assertEqual(drift["unverified"], ["binaries.exe"])
            self.assertTrue(any("binaries.exe 漂移" in reason for reason in drift["drift_reasons"]))

            tampered = moved / "multi_entry_exit_highway" / "sessions" / "rust__baseline__default" / "data.json"
            tampered.write_text(tampered.read_text(encoding="utf-8") + " ", encoding="utf-8")
            ok_tampered, bad = matrix.verify_matrix_dir(moved, exe=moved_exe, traj_exe=moved_traj)
            self.assertFalse(ok_tampered)
            self.assertFalse(bad["archive_only_ok"])
            self.assertFalse(bad["integrity_match"])


def unittest_patch_traj() -> Any:
    """替换 traj_repro 为快速确定性桩，避免测试拉起真实 Rust 进程。"""
    from unittest.mock import patch

    def fake_repro(_exe: Path, _net: Path, _dur: float) -> dict[str, Any]:
        return {"ok": True, "hashes": ["ab" * 32, "ab" * 32], "bytes": [100, 100]}

    return patch.object(matrix.mv, "run_traj_repro", side_effect=fake_repro)
