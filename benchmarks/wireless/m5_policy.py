"""M5b observation/policy/reward comparison across wireless modes (T-1178).

Runs ``benchmarks/vsl/policy_runner.py`` cells (mode x policy) through the
training program's ``LiikesimEnv`` on the canonical highM network, then reports
per-mode observation missingness, policy action divergence and closed-loop
reward summaries against the ``ideal`` reference.  All comparisons are
descriptive; no threshold or parameter tuning is applied.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "benchmarks" / "wireless")]
from _proof_harness import clean_env  # noqa: E402

__all__ = ["M5_POLICY_SCHEMA", "DEFAULT_NET", "OBSERVATION_COMPARE_FIELDS",
           "compare_runs", "policy_runner_command", "summarize_windows", "main"]
M5_POLICY_SCHEMA = 1
DEFAULT_NET = ROOT / "networks" / "highM.xml"
DEFAULT_POLICY_RUNNER = ROOT / "benchmarks" / "vsl" / "policy_runner.py"
MODES = ("ideal", "phy", "phy_mac")
POLICIES = ("fixed", "feedback")
OBSERVATION_COMPARE_FIELDS = (
    "vslDensityVehPerKmLane", "vslMeanSpeedMs", "rampDensityVehPerKmLane",
    "mergeDensityVehPerKmLane", "mergeMeanSpeedMs", "downstreamMeanSpeedMs",
    "receivedBsmCount", "validBsmCount", "staleBsmCount", "expiredVehicleCount",
)


def _sha256(path: str | Path) -> str:
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def _load_records(path: str | Path) -> list[dict]:
    return [json.loads(line) for line in
            Path(path).read_text(encoding="utf-8-sig").splitlines() if line.strip()]


def summarize_windows(records: list[dict]) -> dict:
    """Summarize one policy-run window log (reset + window records)."""
    resets = [r for r in records if r.get("event") == "reset"]
    windows = [r for r in records if r.get("event") == "window"]
    if len(resets) != 1:
        raise ValueError(f"expected exactly one reset record, got {len(resets)}")
    if not windows:
        raise ValueError("window log has no window records")
    state_fields = list((windows[0].get("encoding") or {}).get("valid", {}).keys())
    if not state_fields or any(set((w.get("encoding") or {}).get("valid", {})) != set(state_fields)
                               for w in windows):
        raise ValueError("window encoding.valid fields missing or inconsistent")
    nullable = [f for f in state_fields if f != "lastTargetSpeedLimitKmh"]
    missing_by_field = {f: sum(not bool(w["encoding"]["valid"][f]) for w in windows)
                        for f in nullable}
    missing_total = sum(missing_by_field.values())
    missing_fraction = (missing_total / (len(windows) * len(nullable))) if nullable else None
    clipped_total = sum(bool(w["encoding"]["clipped"].get(f))
                        for w in windows for f in state_fields)
    clip_fraction = clipped_total / (len(windows) * len(state_fields))
    rewards = [float(w["reward"]) for w in windows if w.get("reward") is not None]
    per_window = []
    for w in windows:
        obs = w.get("observation") or {}
        per_window.append({
            "window_start": w.get("window_start"),
            "window_end": w.get("window_end"),
            "action": w.get("action"),
            "speed_limit_kmh": w.get("speed_limit_kmh"),
            "reward": w.get("reward"),
            **{field: obs.get(field) for field in OBSERVATION_COMPARE_FIELDS},
        })
    return {
        "windows": len(windows),
        "state_fields": state_fields,
        "nullable_fields": nullable,
        "actions": [w.get("action") for w in windows],
        "speed_limits_kmh": [w.get("speed_limit_kmh") for w in windows],
        "action_counts": {str(a): sum(1 for w in windows if w.get("action") == a)
                          for a in sorted({w.get("action") for w in windows}, key=str)},
        "reward_sum": sum(rewards) if rewards else None,
        "reward_mean": (sum(rewards) / len(rewards)) if rewards else None,
        "downstream_exit_count": sum(int(w.get("downstream_exit_count") or 0) for w in windows),
        "stop_event_count_sum": sum(int(w.get("stop_event_count") or 0) for w in windows),
        "missing_by_field": missing_by_field,
        "missing_fraction": missing_fraction,
        "clip_fraction": clip_fraction,
        "received_bsm_sum": sum(int((w.get("observation") or {}).get("receivedBsmCount") or 0)
                                for w in windows),
        "valid_bsm_sum": sum(int((w.get("observation") or {}).get("validBsmCount") or 0)
                             for w in windows),
        "per_window": per_window,
    }


def compare_runs(base: dict, other: dict) -> dict:
    """Describe signed differences of one run summary against the ``base`` summary."""
    left, right = base.get("per_window") or [], other.get("per_window") or []
    count = min(len(left), len(right))
    action_diffs = [i for i in range(count) if left[i].get("action") != right[i].get("action")]
    limit_diffs = [i for i in range(count)
                   if left[i].get("speed_limit_kmh") != right[i].get("speed_limit_kmh")]
    field_diffs: dict[str, dict] = {}
    for field in OBSERVATION_COMPARE_FIELDS:
        diffs = []
        for i in range(count):
            a, b = left[i].get(field), right[i].get(field)
            if isinstance(a, (int, float)) and isinstance(b, (int, float)):
                diffs.append(abs(float(a) - float(b)))
        field_diffs[field] = {
            "pairs": len(diffs),
            "mean_abs_diff": (sum(diffs) / len(diffs)) if diffs else None,
            "max_abs_diff": max(diffs) if diffs else None,
        }
    reward_base, reward_other = base.get("reward_sum"), other.get("reward_sum")
    return {
        "window_count": [len(left), len(right)],
        "window_count_match": len(left) == len(right),
        "action_diff_windows": len(action_diffs),
        "first_action_diff_window": action_diffs[0] if action_diffs else None,
        "speed_limit_diff_windows": len(limit_diffs),
        "first_speed_limit_diff_window": limit_diffs[0] if limit_diffs else None,
        "reward_sum_delta": (reward_other - reward_base)
        if reward_base is not None and reward_other is not None else None,
        "downstream_exit_count_delta": other["downstream_exit_count"] - base["downstream_exit_count"],
        "received_bsm_sum_delta": other["received_bsm_sum"] - base["received_bsm_sum"],
        "missing_fraction_delta": (other["missing_fraction"] - base["missing_fraction"])
        if other.get("missing_fraction") is not None and base.get("missing_fraction") is not None else None,
        "missing_by_field_delta": {f: other["missing_by_field"][f] - base["missing_by_field"][f]
                                   for f in base["missing_by_field"]},
        "field_diffs": field_diffs,
    }


def policy_runner_command(policy_runner: str | Path, *, out_dir: str | Path, net: str | Path,
                          policy: str, mode: str, ls_seed: str, ls_demand_seed: str,
                          client_seed: int, port: int, exe: str | Path,
                          trainer_dir: str | Path | None = None,
                          simulator_dir: str | Path | None = None) -> list[str]:
    """Build the subprocess argument list for one ``policy_runner.py`` cell."""
    if policy not in POLICIES:
        raise ValueError(f"unsupported policy: {policy!r}")
    if mode not in MODES:
        raise ValueError(f"unsupported mode: {mode!r}")
    cmd = [sys.executable, str(policy_runner), "--out", str(out_dir), "--net", str(net),
           "--policy", policy, "--wireless-mode", mode, "--ls-seed", ls_seed,
           "--ls-demand-seed", ls_demand_seed, "--client-seed", str(client_seed),
           "--port", str(port), "--exe", str(exe)]
    if trainer_dir is not None:
        cmd += ["--trainer-dir", str(trainer_dir)]
    if simulator_dir is not None:
        cmd += ["--simulator-dir", str(simulator_dir)]
    return cmd


def main(argv: list[str] | None = None) -> int:
    """CLI entry point; runs cells and writes ``summary.json``."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out-dir", required=True)
    parser.add_argument("--net", type=Path, default=DEFAULT_NET)
    parser.add_argument("--exe", type=Path,
                        default=ROOT / "target" / "release" / "liikesim-rs.exe")
    parser.add_argument("--policy-runner", type=Path, default=DEFAULT_POLICY_RUNNER)
    parser.add_argument("--modes", default=",".join(MODES))
    parser.add_argument("--policies", default=",".join(POLICIES))
    parser.add_argument("--ls-seed", default="7")
    parser.add_argument("--ls-demand-seed", default="7")
    parser.add_argument("--client-seed", type=int, default=42)
    parser.add_argument("--port-base", type=int, default=7310)
    parser.add_argument("--trainer-dir", type=Path, default=None)
    parser.add_argument("--simulator-dir", type=Path, default=None)
    args = parser.parse_args(argv)
    out = Path(args.out_dir)
    out.mkdir(parents=True, exist_ok=False)
    modes = [m.strip() for m in args.modes.split(",") if m.strip()]
    policies = [p.strip() for p in args.policies.split(",") if p.strip()]
    for mode in modes:
        if mode not in MODES:
            raise ValueError(f"unsupported mode: {mode!r}")
    for policy in policies:
        if policy not in POLICIES:
            raise ValueError(f"unsupported policy: {policy!r}")
    if "ideal" not in modes:
        raise ValueError("modes must include ideal as the comparison reference")
    summary = {
        "schema": M5_POLICY_SCHEMA,
        "parameters": {
            "net": str(args.net.resolve()),
            "net_sha256": _sha256(args.net),
            "exe": str(args.exe.resolve()),
            "exe_sha256": _sha256(args.exe),
            "modes": modes,
            "policies": policies,
            "ls_seed": args.ls_seed,
            "ls_demand_seed": args.ls_demand_seed,
            "client_seed": args.client_seed,
        },
        "cells": {},
    }
    port = args.port_base
    for policy in policies:
        for mode in modes:
            name = f"{policy}_{mode}"
            run_dir = out / name
            cmd = policy_runner_command(
                args.policy_runner, out_dir=run_dir, net=args.net, policy=policy, mode=mode,
                ls_seed=args.ls_seed, ls_demand_seed=args.ls_demand_seed,
                client_seed=args.client_seed, port=port, exe=args.exe,
                trainer_dir=args.trainer_dir, simulator_dir=args.simulator_dir)
            completed = subprocess.run(cmd, capture_output=True, text=True, env=clean_env())
            (out / f"{name}.log").write_text(
                f"command={cmd!r}\nreturncode={completed.returncode}\n"
                f"stdout:\n{completed.stdout}\nstderr:\n{completed.stderr}\n", encoding="utf-8")
            if completed.returncode != 0:
                raise RuntimeError(f"policy_runner failed for {name}: {completed.stderr[-500:]}")
            config = json.loads((run_dir / "config.json").read_text(encoding="utf-8"))
            if config.get("wireless_mode") != mode:
                raise RuntimeError(f"wireless_mode mismatch in {name}: {config.get('wireless_mode')!r}")
            cell_summary = summarize_windows(_load_records(run_dir / "windows.jsonl"))
            summary["cells"].setdefault(policy, {})[mode] = cell_summary
            reference = summary["cells"][policy].get("ideal")
            summary["cells"][policy][mode]["compare_to_ideal"] = (
                compare_runs(reference, cell_summary) if reference is not None else None)
            (out / "summary.json").write_text(
                json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
            port += 1
    print(json.dumps({"written": str(out / "summary.json"),
                      "cells": [f"{p}_{m}" for p in policies for m in modes]},
                     ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
