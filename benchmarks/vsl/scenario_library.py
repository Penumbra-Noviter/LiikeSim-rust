"""highM demand scenario catalog and reproducible plan builder (T-976 / ADR-25).

A scenario combines mainline/ramp demand percentages for each of the three
highM time slices with independent demand and interaction seeds.  Scenarios
are policy-independent; the catalog owns train/validation/test splits and
rejects duplicate effective inputs (rounded volumes + both seeds).
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import plan_contract as pc

__all__ = ["SPLITS", "DEFAULT_CATALOG", "load_catalog", "validate_catalog",
           "scenario_signature", "build_plan", "write_plans", "main"]
SPLITS = pc.SCENARIO_SPLITS
DEFAULT_CATALOG = Path(__file__).with_name("scenarios") / "catalog.json"


def validate_catalog(payload: object) -> dict:
    """Validate catalog schema, ids and effective-input uniqueness.

    ``network`` 是本仓相对路径（如 ``networks/highM.xml``）或纯标识符；不再限定
    highM。场景只会写在 ``network`` 指定的网上，``network`` 同时进入场景对象，
    使 ``plan.scenario.network`` 可被 ``sweep.py`` 解析。
    """
    if not isinstance(payload, dict):
        raise ValueError("catalog must be a JSON object")
    unknown = sorted(set(payload) - {"schema_version", "network", "scenarios"})
    if unknown:
        raise ValueError(f"catalog has unknown keys: {', '.join(unknown)}")
    if payload.get("schema_version") != 1:
        raise ValueError("catalog schema_version must be 1")
    network = payload.get("network")
    if not isinstance(network, str) or not network.strip():
        raise ValueError("catalog network must be a non-empty string")
    network = network.strip()
    if network.startswith(("/", "\\")) or ".." in network.split("/"):
        raise ValueError("catalog network 须为仓库相对路径且不得含 ..")
    raw = payload.get("scenarios")
    if not isinstance(raw, list) or not raw:
        raise ValueError("catalog scenarios must be a non-empty list")
    seen_ids: dict[str, dict] = {}
    seen_inputs: dict[tuple, tuple[str, str]] = {}
    scenarios: list[dict] = []
    for item in raw:
        if isinstance(item, dict) and "network" not in item:
            item = {**item, "network": network}
        scene = pc.normalize_scenario(item)
        if scene["network"] != network:
            raise ValueError(
                f"scenario {scene['id']} 的 network 与 catalog 不一致："
                f"{scene['network']} != {network}"
            )
        scene_id = scene["id"]
        if scene_id in seen_ids:
            raise ValueError(f"duplicate scenario id: {scene_id}")
        signature = (network, scenario_signature(scene))
        if signature in seen_inputs:
            prev_id, prev_split = seen_inputs[signature]
            raise ValueError(f"duplicate scenario input: {prev_split}/{prev_id} vs "
                             f"{scene['split']}/{scene_id}")
        seen_ids[scene_id] = scene
        seen_inputs[signature] = (scene_id, scene["split"])
        scenarios.append(scene)
    return {"schema_version": 1, "network": network, "scenarios": scenarios}


def load_catalog(path: str | Path = DEFAULT_CATALOG) -> dict:
    """Read and validate a scenario catalog file."""
    return validate_catalog(json.loads(Path(path).read_text(encoding="utf-8-sig")))


def scenario_signature(scenario: dict) -> tuple[tuple[int, ...], str, str]:
    """Return (effective carInput volumes, demand seed, interaction seed).

    Volume-based and highM-scoped: it answers "do these two scenarios ask the same
    demand of the same shape". Catalogs additionally key deduplication by network, so
    two different networks may legitimately share one signature.
    """
    scene = pc.normalize_scenario(scenario)
    return (pc.scenario_volumes(scene), scene["demand_seed"], scene["interaction_seed"])


def build_plan(scenario: dict, *, speeds: list[int], repeats: int = 1,
               client_seed: int = 42, experiment_id: str | None = None) -> dict:
    """Build a sweep plan for one scenario under one fixed-speed policy."""
    scene = pc.normalize_scenario(scenario)
    if not isinstance(speeds, (list, tuple)) or not speeds or any(
        not isinstance(v, int) or isinstance(v, bool) or v not in pc.SPEEDS for v in speeds
    ) or len(set(speeds)) != len(speeds):
        raise ValueError(f"speeds must be a non-empty unique subset of {pc.SPEEDS}")
    repeats_low, repeats_high = pc.integer_bounds("repeats")
    if (
        not isinstance(repeats, int)
        or isinstance(repeats, bool)
        or not repeats_low <= repeats <= repeats_high
    ):
        raise ValueError(f"repeats must be an integer in {repeats_low}..{repeats_high}")
    seed_low, seed_high = pc.integer_bounds("client_seed")
    if (
        not isinstance(client_seed, int)
        or isinstance(client_seed, bool)
        or not seed_low <= client_seed <= seed_high
    ):
        raise ValueError(f"client_seed must be an integer in {seed_low}..{seed_high}")
    return {
        "schema_version": pc.PLAN_SCHEMA_VERSION,
        "experiment_id": experiment_id or f"highM-{scene['id']}",
        "template": pc.TEMPLATE, "engine": "rust", "scenario": scene,
        "speeds": list(speeds), "repeats": repeats, "client_seed": client_seed,
        "timing": pc.default_timing(),
    }


def write_plans(catalog: dict, split: str, speeds: list[int], out_dir: str | Path, *,
                repeats: int = 1, client_seed: int = 42) -> list[Path]:
    """Write one plan per scenario in ``split``; never overwrite existing files."""
    catalog = validate_catalog(catalog)
    if split not in SPLITS:
        raise ValueError(f"split must be one of {SPLITS}")
    scenes = [s for s in catalog["scenarios"] if s["split"] == split]
    if not scenes:
        raise ValueError(f"no scenarios in split {split}")
    plans = [(s["id"], build_plan(s, speeds=speeds, repeats=repeats,
                                  client_seed=client_seed)) for s in scenes]
    target = Path(out_dir)
    target.mkdir(parents=True, exist_ok=True)
    paths = [target / f"{scene_id}.json" for scene_id, _ in plans]
    for path in paths:
        if path.exists():
            raise FileExistsError(f"refusing to overwrite plan: {path}")
    written = []
    for path, (_, plan) in zip(paths, plans):
        with path.open("x", encoding="utf8") as handle:
            json.dump(plan, handle, ensure_ascii=False, indent=2)
            handle.write("\n")
        written.append(path)
    return written


def _parse_speeds(raw: str) -> list[int]:
    try:
        return [int(part.strip()) for part in raw.split(",")]
    except ValueError as exc:
        raise ValueError(f"invalid speeds: {raw!r}") from exc


def _list_rows(scenarios: list[dict]) -> str:
    lines = ["id\tsplit\tmainline_pct\tramp_pct\tdemand_seed\tinteraction_seed\tvolumes"]
    for s in scenarios:
        volumes, demand_seed, interaction_seed = scenario_signature(s)
        lines.append("\t".join([s["id"], s["split"], ",".join(map(str, s["mainline_pct"])),
                                ",".join(map(str, s["ramp_pct"])), demand_seed,
                                interaction_seed, ",".join(map(str, volumes))]))
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    """Validate a catalog, list scenarios, or materialize reproducible plans."""
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    for name, help_text in (("validate", "validate catalog and split uniqueness"),
                            ("list", "print the rerunnable scenario list")):
        p = sub.add_parser(name, help=help_text)
        p.add_argument("--catalog", type=Path, default=DEFAULT_CATALOG)
        if name == "list":
            p.add_argument("--split", choices=SPLITS)
    p_plan = sub.add_parser("plan", help="write one scenario plan for a policy (speeds)")
    p_plan.add_argument("scenario_id")
    p_plan.add_argument("--catalog", type=Path, default=DEFAULT_CATALOG)
    p_plan.add_argument("--speeds", required=True, help="comma-separated subset of speeds")
    p_plan.add_argument("--repeats", type=int, default=1)
    p_plan.add_argument("--client-seed", type=int, default=42)
    p_plan.add_argument("--out", type=Path, required=True)
    p_plans = sub.add_parser("plans", help="write plans for every scenario in a split")
    p_plans.add_argument("--catalog", type=Path, default=DEFAULT_CATALOG)
    p_plans.add_argument("--split", choices=SPLITS, required=True)
    p_plans.add_argument("--speeds", required=True, help="comma-separated subset of speeds")
    p_plans.add_argument("--repeats", type=int, default=1)
    p_plans.add_argument("--client-seed", type=int, default=42)
    p_plans.add_argument("--out-dir", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        catalog = load_catalog(args.catalog)
        if args.command == "validate":
            counts = {split: sum(s["split"] == split for s in catalog["scenarios"])
                      for split in SPLITS}
            print("catalog ok: " + " ".join(f"{k}={counts[k]}" for k in SPLITS))
            return 0
        if args.command == "list":
            scenes = [s for s in catalog["scenarios"]
                      if args.split is None or s["split"] == args.split]
            print(_list_rows(scenes))
            return 0
        speeds = _parse_speeds(args.speeds)
        if args.command == "plan":
            matches = [s for s in catalog["scenarios"] if s["id"] == args.scenario_id]
            if not matches:
                raise ValueError(f"unknown scenario id: {args.scenario_id}")
            plan = build_plan(matches[0], speeds=speeds, repeats=args.repeats,
                              client_seed=args.client_seed)
            if args.out.exists():
                raise FileExistsError(f"refusing to overwrite plan: {args.out}")
            args.out.parent.mkdir(parents=True, exist_ok=True)
            with args.out.open("x", encoding="utf8") as handle:
                json.dump(plan, handle, ensure_ascii=False, indent=2)
                handle.write("\n")
            print(args.out)
            return 0
        paths = write_plans(catalog, args.split, speeds, args.out_dir,
                            repeats=args.repeats, client_seed=args.client_seed)
        print(f"{len(paths)} plans written to {args.out_dir}")
        return 0
    except (ValueError, FileExistsError, OSError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
