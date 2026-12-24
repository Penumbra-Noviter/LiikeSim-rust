"""Unified fixed/feedback control runner with per-window logging (T-978).

Reuses the existing trainer ``LiikesimEnv`` for reset, clock, observation,
reward and window schema so a fixed 108 run reproduces the old baseline.  The
policy layer only chooses the action for each control window; feedback uses
the post-window BSM observation (merge mean speed) with a fixed hysteresis band
and ladder-step action.  ``--replay-log`` re-checks every logged decision.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(ROOT / "benchmarks/vsl"))
import control_policy as cp  # noqa: E402
import plan_contract as pc  # noqa: E402
import sweep  # noqa: E402
from _proof_harness import clean_env  # noqa: E402
from _spawn import no_window  # noqa: E402
import e2e_restart_smoke as smoke  # noqa: E402

__all__ = ["DEFAULT_TIMING", "policy_from_args", "run_episode", "compare_records",
           "replay_log", "main"]
DEFAULT_TIMING = {
    key: pc.default_timing()[key] for key in ("max_sim_time", "preheat", "ctr_period")
}
IGNORE_KEYS = {"window_wall_seconds", "simulation_step_wall_seconds", "wall_seconds"}
DEFAULT_EXE = smoke.DEFAULT_EXE
DEFAULT_NET = smoke.DEFAULT_NET
DEFAULT_TRAINER_DIR = smoke.DEFAULT_TRAINER.parent
DEFAULT_SIMULATOR_DIR = smoke.DEFAULT_SIMULATOR_DIR
DEFAULT_CATALOG = Path(__file__).with_name("scenarios") / "catalog.json"


def policy_from_args(args: argparse.Namespace) -> dict:
    if args.policy == "fixed":
        return cp.normalize_policy({"type": "fixed", "speed_kmh": args.fixed_speed})
    return cp.normalize_policy({"type": "feedback", "low_ms": args.feedback_low,
                                "high_ms": args.feedback_high})


def _json_line(handle, record: dict) -> None:
    handle.write(json.dumps(record, ensure_ascii=False, allow_nan=False) + "\n")
    handle.flush()


def run_episode(env, policy: dict, *, episode: int = 1, log_handle=None) -> dict:
    """Run one episode via the existing Env; return reset+windows+summary."""
    policy = cp.normalize_policy(policy)
    state = env.reset()
    reset = {"event": "reset", "episode": episode,
             "state": state.tolist(), "observation": env.last_observation}
    if log_handle is not None:
        _json_line(log_handle, reset)
    current = 108.0
    windows = []
    done = False
    decision = 0
    while not done:
        action, current = cp.decide(policy, env.last_observation, current)
        next_state, reward, done, info = env.step(action)
        decision += 1
        info.update(event="window", episode=episode, decision=decision,
                    state=state.tolist(), next_state=next_state.tolist(),
                    loss=None, epsilon=0.0)
        windows.append(info)
        if log_handle is not None:
            _json_line(log_handle, info)
        state = next_state
    return {"reset": reset, "windows": windows, "summary": summarize(windows)}


def summarize(windows: list[dict]) -> dict:
    if not windows:
        return {"windows": 0}
    def total(key: str) -> float | None:
        values = [w.get(key) for w in windows if w.get(key) is not None]
        return float(sum(values)) if values else None
    exits = total("downstream_exit_count")
    return {
        "windows": len(windows),
        "actions": sorted({int(w["action"]) for w in windows}),
        "speed_limits_kmh": sorted({float(w["speed_limit_kmh"]) for w in windows}),
        "downstream_exit_count": int(exits) if exits is not None else None,
        "mean_reward": sum(float(w["reward"]) for w in windows) / len(windows),
        "stop_event_count_sum": int(total("stop_event_count") or 0),
        "congestion_penalty_sum": float(total("congestion_penalty") or 0.0),
        "target_speed_limits_kmh": sorted({
            float((w.get("observation") or {}).get("lastTargetSpeedLimitKmh"))
            for w in windows
            if (w.get("observation") or {}).get("lastTargetSpeedLimitKmh") is not None}),
    }


def _comparable(value: object) -> object:
    if isinstance(value, dict):
        return {k: _comparable(v) for k, v in value.items() if k not in IGNORE_KEYS}
    if isinstance(value, list):
        return [_comparable(v) for v in value]
    if isinstance(value, float):
        return round(value, 9)
    return value


def compare_records(left: list[dict], right: list[dict]) -> dict:
    """Compare two window streams ignoring wall-clock fields."""
    problems = []
    if len(left) != len(right):
        problems.append({"length": [len(left), len(right)]})
    for index, (a, b) in enumerate(zip(left, right)):
        aa, bb = _comparable(a), _comparable(b)
        if aa != bb:
            keys = sorted(set(aa) | set(bb)) if isinstance(aa, dict) else []
            diff = [k for k in keys if (aa.get(k) if isinstance(aa, dict) else None)
                    != (bb.get(k) if isinstance(bb, dict) else None)] or ["value"]
            problems.append({"window": index, "keys": diff})
            if len(problems) >= 5:
                break
    return {"ok": not problems, "windows": len(left), "problems": problems}


def replay_log(path: str | Path, policy: dict, initial_kmh: float = 108.0) -> dict:
    records = [json.loads(line) for line in Path(path).read_text(encoding="utf-8-sig").splitlines()
               if line.strip()]
    resets = [r for r in records if r.get("event") == "reset"]
    windows = [r for r in records if r.get("event") == "window"]
    if len(resets) != 1:
        raise ValueError("log must contain exactly one reset record")
    return cp.replay_decisions(windows, resets[0].get("observation"), policy,
                               initial_kmh=initial_kmh)


def _resolve_input(args: argparse.Namespace) -> dict:
    net_path = Path(args.net).resolve(strict=True)
    source = net_path.read_bytes()
    if args.scenario:
        catalog = json.loads(Path(args.catalog).read_text(encoding="utf-8-sig"))
        scenes = [s for s in catalog.get("scenarios", []) if s.get("id") == args.scenario]
        if len(scenes) != 1:
            raise ValueError(f"unknown scenario: {args.scenario}")
        scene = pc.normalize_scenario(scenes[0])
        net_bytes = sweep.scenario_net(source, scene)
        name = f"sc{scene['id']}.xml"
        ls_seed, demand_seed = scene["interaction_seed"], scene["demand_seed"]
    else:
        scene = None
        net_bytes = source
        name = "net.xml"
        ls_seed = pc.demand_seed_value(
            args.ls_seed if args.ls_seed is not None else "default", "ls_seed")
        demand_seed = pc.demand_seed_value(
            args.ls_demand_seed if args.ls_demand_seed is not None else "default",
            "ls_demand_seed")
    return {"net": net_path, "net_bytes": net_bytes, "net_name": name,
            "scenario": scene, "ls_seed": ls_seed, "demand_seed": demand_seed}


def _trainer_env(net_path: Path, port: int, out: Path, args: argparse.Namespace):
    trainer_dir = Path(args.trainer_dir).resolve(strict=True)
    if str(trainer_dir) not in sys.path:
        sys.path.insert(0, str(trainer_dir))
    from common.arguments import get_common_args
    from env.LiikesimEnv import LiikeSimEnv
    argv = [
        "--mode", "fixed", "--net", str(net_path), "--socket_port", str(port),
        "--socket_timeout", "100", "--time_step", "0.1", "--sample_interval", "1",
        "--ctr_period", "30", "--max_sim_time", "3600", "--preheat", "180",
        "--init_speed", "108", "--fixed_speed_limit", "108",
        "--throughput_edge", "4", "--device", "cpu", "--seed", str(args.client_seed),
        "--simulator_dir", str(Path(args.simulator_dir).resolve(strict=True)),
        "--output", str(out), "--max_episode", "1",
    ]
    env_args = get_common_args(argv)
    return LiikeSimEnv(env_args, step_timing_path=out / "simulation_steps.csv")


def run_network(args: argparse.Namespace, policy: dict, out: Path) -> dict:
    resolved = _resolve_input(args)
    out.mkdir(parents=True, exist_ok=False)
    net_path = out / resolved["net_name"]
    net_path.write_bytes(resolved["net_bytes"])
    policy = cp.normalize_policy(policy)
    policy_path = out / "policy.json"
    policy_path.write_text(json.dumps(policy, ensure_ascii=False, indent=2) + "\n",
                           encoding="utf8")
    seeds = sweep.seed_env({"seed": resolved["ls_seed"],
                            "demand_seed": resolved["demand_seed"]})
    env = clean_env()
    server = [str(Path(args.exe).resolve(strict=True)), "serve", "--net", str(net_path),
              "--port", str(args.port), "--dt", "0.1"]
    log = (out / "server.log").open("wb")
    proc = None
    windows_handle = (out / "windows.jsonl").open("w", encoding="utf8")
    env_obj = None
    try:
        proc = __import__("subprocess").Popen(
            server, cwd=out, stdout=log, stderr=__import__("subprocess").STDOUT,
            env=dict(env, **seeds), **no_window())
        if not smoke._wait_port(args.port, True, 10) or proc.poll() is not None:
            raise RuntimeError("server startup failed")
        env_obj = _trainer_env(net_path, args.port, out, args)
        result = run_episode(env_obj, policy, log_handle=windows_handle)
        result["summary"]["policy"] = policy
        (out / "summary.json").write_text(
            json.dumps(result["summary"], ensure_ascii=False, indent=2) + "\n", encoding="utf8")
        (out / "status.json").write_text(
            json.dumps({"status": "complete", "episodes": 1, "windows": len(result["windows"])},
                       indent=2) + "\n", encoding="utf8")
        config = {
            "schema_version": 1, "policy": policy, "scenario": resolved["scenario"],
            "net": str(net_path), "net_sha256": hashlib.sha256(net_path.read_bytes()).hexdigest(),
            "client_seed": args.client_seed, "ls_seed": resolved["ls_seed"],
            "demand_seed": resolved["demand_seed"], "port": args.port,
            "timing": DEFAULT_TIMING,
            "build": {"exe": str(Path(args.exe).resolve()),
                      "exe_sha256": hashlib.sha256(Path(args.exe).read_bytes()).hexdigest()},
        }
        (out / "config.json").write_text(
            json.dumps(config, ensure_ascii=False, indent=2) + "\n", encoding="utf8")
        return result
    finally:
        windows_handle.close()
        if env_obj is not None:
            env_obj.close()
        if proc is not None:
            smoke._kill_tree(proc)
        log.close()
        smoke._wait_port(args.port, False, 10)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=None)
    parser.add_argument("--policy", choices=("fixed", "feedback"), default="fixed")
    parser.add_argument("--fixed-speed", type=float, default=108.0)
    parser.add_argument("--feedback-low", type=float, default=14.0)
    parser.add_argument("--feedback-high", type=float, default=17.0)
    parser.add_argument("--scenario", default=None)
    parser.add_argument("--catalog", type=Path, default=DEFAULT_CATALOG)
    parser.add_argument("--net", type=Path, default=DEFAULT_NET)
    parser.add_argument("--exe", type=Path, default=DEFAULT_EXE)
    parser.add_argument("--port", type=int, default=7210)
    parser.add_argument("--trainer-dir", type=Path, default=DEFAULT_TRAINER_DIR)
    parser.add_argument("--simulator-dir", type=Path, default=DEFAULT_SIMULATOR_DIR)
    parser.add_argument("--client-seed", type=int, default=42)
    parser.add_argument("--ls-seed", default=None)
    parser.add_argument("--ls-demand-seed", default=None)
    parser.add_argument("--replay-log", type=Path, default=None)
    parser.add_argument("--compare-log", type=Path, default=None)
    args = parser.parse_args(argv)
    try:
        policy = policy_from_args(args)
        if args.replay_log is not None:
            result = replay_log(args.replay_log, policy)
            text = json.dumps(result, ensure_ascii=False, indent=2)
            if args.out is not None:
                args.out.write_text(text + "\n", encoding="utf8")
            print(text, flush=True)
            return 0 if result["ok"] else 1
        if args.out is None:
            raise ValueError("--out is required for a run")
        if not 1 <= args.port <= 65535:
            raise ValueError("port must be in 1..65535")
        result = run_network(args, policy, args.out.resolve())
        baseline = None
        if args.compare_log is not None:
            old = [json.loads(line) for line in
                   Path(args.compare_log).read_text(encoding="utf-8-sig").splitlines()
                   if line.strip()]
            new = [json.loads(line) for line in
                   (args.out / "windows.jsonl").read_text(encoding="utf-8").splitlines()
                   if line.strip()]
            baseline = compare_records(new, old)
            (args.out / "baseline_compare.json").write_text(
                json.dumps(baseline, ensure_ascii=False, indent=2) + "\n", encoding="utf8")
        print(json.dumps({"summary": result["summary"], "baseline_compare": baseline},
                         ensure_ascii=False), flush=True)
        return 0 if baseline is None or baseline["ok"] else 1
    except Exception as exc:
        print(f"error: {exc}", file=sys.stderr, flush=True)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
