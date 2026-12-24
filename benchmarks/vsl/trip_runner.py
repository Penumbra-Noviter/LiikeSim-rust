"""Build a T-979 trip-observer run from fixed or logged policy actions."""
from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(ROOT / "benchmarks/vsl"))
import plan_contract as pc  # noqa: E402
import run_contract as rc  # noqa: E402
import sweep  # noqa: E402
import control_policy as cp  # noqa: E402
from _proof_harness import clean_env  # noqa: E402
import e2e_restart_smoke as smoke  # noqa: E402

__all__ = ["DEFAULT_EXE", "schedule_from_policy_log", "build_run", "main"]
DEFAULT_EXE = ROOT / "target/release/examples/trip_observe.exe"
DEFAULT_CATALOG = Path(__file__).with_name("scenarios") / "catalog.json"


def _policy_id(policy: dict) -> str:
    if policy["type"] == "fixed":
        return f"fixed-{int(policy['speed_kmh'])}"
    return f"feedback-{policy['low_ms']:g}-{policy['high_ms']:g}"


def schedule_from_policy_log(path: str | Path, preheat: float = 180.0) -> tuple[list[dict], dict]:
    records = [json.loads(line) for line in
               Path(path).read_text(encoding="utf-8-sig").splitlines() if line.strip()]
    windows = sorted([r for r in records if r.get("event") == "window"],
                     key=lambda r: float(r["window_start"]))
    if not windows:
        raise ValueError("policy log has no window records")
    segments = [{"start_s": 0.0, "end_s": preheat, "limit_kmh": 108.0}]
    for window in windows:
        start, end = float(window["window_start"]), float(window["window_end"])
        if abs(start - segments[-1]["end_s"]) > 1e-9:
            raise ValueError(f"non-contiguous window at {start}")
        segments.append({"start_s": start, "end_s": end,
                         "limit_kmh": float(window["speed_limit_kmh"])})
    return segments, {"preheat_s": preheat, "max_s": segments[-1]["end_s"]}


def build_run(out: Path, *, net_source: Path, scenario: dict | None, seeds: dict,
              policy: dict, policy_id: str, schedule: list[dict], preheat: float,
              max_s: float, window_s: float, edge: int, exe: Path, repeat: int = 1,
              source_policy_log: str | None = None) -> Path:
    if out.exists():
        raise FileExistsError(f"refusing to overwrite run: {out}")
    source = Path(net_source).resolve(strict=True).read_bytes()
    if scenario is not None:
        scene = pc.normalize_scenario(scenario)
        net_name = f"sc{scene['id']}.xml"
        net_bytes = sweep.scenario_net(source, scene)
        scenario_id = scene["id"]
        seeds = {"ls_seed": scene["interaction_seed"], "demand_seed": scene["demand_seed"]}
    else:
        scene = None
        net_name = "net.xml"
        net_bytes = source
        scenario_id = None
    out.mkdir(parents=True, exist_ok=False)
    net_path = out / net_name
    net_path.write_bytes(net_bytes)
    schedule_path = out / "schedule.json"
    schedule_path.write_text(json.dumps({"segments": schedule}, indent=2) + "\n", encoding="utf8")
    config = {
        "schema_version": 1, "scenario_id": scenario_id, "scenario": scene,
        "policy_id": policy_id, "policy": policy, "repeat": repeat,
        "ls_seed": seeds["ls_seed"], "demand_seed": seeds["demand_seed"],
        "preheat_s": preheat, "max_s": max_s, "window_s": window_s,
        "throughput_edge": edge, "net": str(net_path),
        "net_sha256": hashlib.sha256(net_bytes).hexdigest(),
        "exe": str(exe), "exe_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
        "source_policy_log": source_policy_log,
    }
    (out / "config.json").write_text(json.dumps(config, ensure_ascii=False, indent=2) + "\n",
                                     encoding="utf8")
    env = clean_env()
    env.update(rc.seed_env({"seed": seeds["ls_seed"], "demand_seed": seeds["demand_seed"]}))
    subprocess.run([str(exe), str(net_path), str(schedule_path), str(out),
                    "--preheat", str(preheat), "--max-s", str(max_s),
                    "--window", str(window_s), "--throughput-edge", str(edge)],
                   check=True, env=env)
    return out


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--net", type=Path, default=None)
    parser.add_argument("--catalog", type=Path, default=DEFAULT_CATALOG)
    parser.add_argument("--scenario", default=None)
    parser.add_argument("--fixed-speed", type=float, default=108.0)
    parser.add_argument("--from-policy-log", type=Path, default=None)
    parser.add_argument("--policy-id", default=None)
    parser.add_argument("--repeat", type=int, default=1)
    parser.add_argument("--ls-seed", default=None)
    parser.add_argument("--ls-demand-seed", default=None)
    parser.add_argument("--preheat", type=float, default=180.0)
    parser.add_argument("--max-s", type=float, default=None)
    parser.add_argument("--window", type=float, default=30.0)
    parser.add_argument("--throughput-edge", type=int, default=4)
    parser.add_argument("--exe", type=Path, default=DEFAULT_EXE)
    args = parser.parse_args(argv)
    try:
        exe = args.exe.resolve(strict=True)
        if args.from_policy_log is not None:
            log_dir = args.from_policy_log.resolve(strict=True).parent
            policy_file = log_dir / "policy.json"
            config_file = log_dir / "config.json"
            if not policy_file.is_file():
                raise ValueError("policy log directory needs policy.json")
            policy = cp.normalize_policy(json.loads(policy_file.read_text(encoding="utf-8")))
            source_config = (json.loads(config_file.read_text(encoding="utf-8-sig"))
                             if config_file.is_file() else {})
            scenario = source_config.get("scenario")
            if scenario is not None and isinstance(scenario, dict):
                catalog = json.loads(Path(args.catalog).read_text(encoding="utf-8-sig"))
                matches = [s for s in catalog.get("scenarios", [])
                           if s.get("id") == scenario.get("id")]
                scenario = matches[0] if len(matches) == 1 else scenario
            seeds = {"ls_seed": source_config.get("ls_seed", "default"),
                     "demand_seed": source_config.get("demand_seed", "default")}
            if args.ls_seed is not None:
                seeds["ls_seed"] = args.ls_seed
            if args.ls_demand_seed is not None:
                seeds["demand_seed"] = args.ls_demand_seed
            schedule, timing = schedule_from_policy_log(args.from_policy_log, args.preheat)
            max_s = timing["max_s"] if args.max_s is None else args.max_s
            policy_id = args.policy_id or _policy_id(policy)
            repeat = int(source_config.get("repeat", args.repeat))
            if args.net is not None:
                net_source = args.net
            elif scenario is None and source_config.get("net"):
                net_source = Path(source_config["net"])
            else:
                net_source = smoke.DEFAULT_NET
        else:
            scenario = None
            if args.scenario:
                catalog = json.loads(Path(args.catalog).read_text(encoding="utf-8-sig"))
                matches = [s for s in catalog.get("scenarios", [])
                           if s.get("id") == args.scenario]
                if len(matches) != 1:
                    raise ValueError(f"unknown scenario: {args.scenario}")
                scenario = matches[0]
            policy = cp.normalize_policy({"type": "fixed",
                                          "speed_kmh": float(args.fixed_speed)})
            policy_id = args.policy_id or _policy_id(policy)
            net_source = args.net if args.net is not None else smoke.DEFAULT_NET
            seeds = {"ls_seed": args.ls_seed if args.ls_seed is not None else "default",
                     "demand_seed": args.ls_demand_seed if args.ls_demand_seed is not None else "default"}
            max_s = 3600.0 if args.max_s is None else args.max_s
            schedule = [
                {"start_s": 0.0, "end_s": args.preheat, "limit_kmh": 108.0},
                {"start_s": args.preheat, "end_s": max_s, "limit_kmh": policy["speed_kmh"]},
            ]
        out = build_run(args.out.resolve(), net_source=net_source, scenario=scenario,
                        seeds=seeds, policy=policy, policy_id=policy_id,
                        schedule=schedule, preheat=args.preheat, max_s=max_s,
                        window_s=args.window, edge=args.throughput_edge, exe=exe,
                        repeat=args.repeat,
                        source_policy_log=str(args.from_policy_log.resolve())
                        if args.from_policy_log is not None else None)
        print(out, flush=True)
        return 0
    except Exception as exc:
        print(f"error: {exc}", file=sys.stderr, flush=True)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
