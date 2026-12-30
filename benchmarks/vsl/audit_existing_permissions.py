"""Read-only audit of archived VSL control-permission studies (TD-358).

Recomputes unified cost gain, paired 95% t intervals, exit loss, response
coverage and an exploratory decision-time separability check from committed
benchmark archives plus local raw window records under ``runs/``.  The script
never starts a simulation and never changes kernel, calibration, switches or
any other default path.
"""
from __future__ import annotations

import argparse
import csv
import json
import math
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))
from repeat_stats import t_critical

__all__ = ["audit", "main"]

GAIN_MIN_PCT = 1.0
EXIT_LOSS_MAX_PCT = 2.0


def _stats(values: list[float]) -> dict:
    vals = [float(v) for v in values]
    n = len(vals)
    if n == 0:
        raise ValueError("empty stats")
    mean = statistics.fmean(vals)
    if n == 1:
        return {"n": 1, "mean": mean, "sd": None,
                "ci95_low": None, "ci95_high": None, "min": mean, "max": mean}
    sd = statistics.stdev(vals)
    half = t_critical(n - 1) * sd / math.sqrt(n)
    return {"n": n, "mean": mean, "sd": sd,
            "ci95_low": mean - half, "ci95_high": mean + half,
            "min": min(vals), "max": max(vals)}


def _read_json(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def _read_jsonl(path: Path) -> list[dict]:
    with path.open(encoding="utf-8") as handle:
        return [json.loads(line) for line in handle if line.strip()]


def _read_csv(path: Path) -> list[dict]:
    with path.open(encoding="utf-8-sig", newline="") as handle:
        return list(csv.DictReader(handle))


def _window(rows: list[dict], lo: float, hi: float) -> dict:
    sel = [r for r in rows if lo < r["t"] <= hi]
    if not sel:
        raise ValueError(f"empty window ({lo}, {hi}]")
    return {
        "windows": len(sel),
        "traffic_windows": sum(
            1 for r in sel if r["vehicle_ticks"] + r["waiting"] > 0),
        "cost_s": sum(r["vehicle_ticks"] + r["waiting"] for r in sel) / 10.0,
        "exits": sum(int(r["exits"]) for r in sel),
    }


def _pair_metrics(control: dict, arm: dict) -> dict:
    gain = (100.0 * (control["cost_s"] - arm["cost_s"]) / control["cost_s"]
            if control["cost_s"] else None)
    loss = (100.0 * (control["exits"] - arm["exits"]) / control["exits"]
            if control["exits"] else None)
    return {
        "control_cost_s": control["cost_s"],
        "arm_cost_s": arm["cost_s"],
        "cost_delta_s": arm["cost_s"] - control["cost_s"],
        "gain_pct": gain,
        "control_exits": control["exits"],
        "arm_exits": arm["exits"],
        "exit_loss_pct": loss,
        "active_windows": arm["traffic_windows"],
        "windows": arm["windows"],
    }


def _group_record(*, study: str, group: str, arm: str, window: str,
                  pairs: list[dict], gain_key: str = "gain_pct",
                  response: dict | None = None, note: str = "") -> dict:
    gains = [p[gain_key] for p in pairs if p.get(gain_key) is not None]
    losses = [p["exit_loss_pct"] for p in pairs if p.get("exit_loss_pct") is not None]
    deltas = [p["cost_delta_s"] for p in pairs if p.get("cost_delta_s") is not None]
    g = _stats(gains)
    l = _stats(losses) if losses else {"n": 0}
    d = _stats(deltas) if deltas else {"n": 0}
    gain_ok = g["ci95_low"] is not None and g["ci95_low"] > GAIN_MIN_PCT
    exit_ok = bool(losses) and max(losses) <= EXIT_LOSS_MAX_PCT
    resp = response or {"observed": all(
        p.get("active_windows", 0) > 0 for p in pairs)}
    return {
        "study": study,
        "group": group,
        "arm": arm,
        "window": window,
        "n": len(pairs),
        "gain_pct": g,
        "exit_loss_pct": l,
        "cost_delta_s": d,
        "gain_ci_low_gt_1pct": gain_ok,
        "exit_loss_le_2pct": exit_ok,
        "response": resp,
        "response_observed": bool(resp.get("observed", False)),
        "positive_region": bool(gain_ok and exit_ok and resp.get("observed", False)),
        "pairs": pairs,
        "note": note,
    }


def _audit_states(runs: Path) -> dict:
    path = ROOT / "benchmarks/vsl/congestion/states/results.json"
    data = _read_json(path)
    run_dir = runs / "states_v1"
    available = (run_dir / "s1-control/windows.jsonl").exists()
    controls = {str(v["seed"]["interaction"]): (k, v)
                for k, v in data["controls"].items()}
    by_state: dict[tuple[str, int], list[dict]] = {}
    if available:
        cache: dict[Path, list[dict]] = {}

        def rows(rel: str) -> list[dict]:
            if rel not in cache:
                cache[rel] = _read_jsonl(run_dir / rel / "windows.jsonl")
            return cache[rel]

        for pair in data["pairs"]:
            idx, _ = controls[str(pair["seed"])]
            start = int(pair["start_s"])
            arm_rows = rows(f"s{idx}-{pair['state']}-{pair['limit']}")
            ctrl_rows = rows(f"s{idx}-control")
            windows = {
                "during": (start, start + 120),
                "recovery": (start + 120, start + 240),
                "combined": (start, start + 240),
                "full": (0, 3600),
            }
            metrics = {}
            for name, (lo, hi) in windows.items():
                metrics[name] = _pair_metrics(
                    _window(ctrl_rows, lo, hi), _window(arm_rows, lo, hi))
            # Cross-check raw recomputation against sealed result deltas.
            for name in ("during", "recovery", "combined", "full"):
                archived = pair[name]
                if abs(round(metrics[name]["cost_delta_s"], 1)
                       - round(float(archived["cost_s_d"]), 1)) > 1e-6:
                    raise ValueError(
                        f"states cost cross-check failed {pair['seed']} "
                        f"{pair['state']} {pair['limit']} {name}")
                if metrics[name]["arm_exits"] - metrics[name]["control_exits"] \
                        != int(archived["exits_d"]):
                    raise ValueError(
                        f"states exit cross-check failed {pair['seed']} "
                        f"{pair['state']} {pair['limit']} {name}")
            by_state.setdefault((pair["state"], int(pair["limit"])), []).append({
                "seed": str(pair["seed"]),
                "gain_pct": metrics["combined"]["gain_pct"],
                "exit_loss_pct": metrics["combined"]["exit_loss_pct"],
                "cost_delta_s": metrics["combined"]["cost_delta_s"],
                "full_gain_pct": metrics["full"]["gain_pct"],
                "full_exit_loss_pct": metrics["full"]["exit_loss_pct"],
                "during_gain_pct": metrics["during"]["gain_pct"],
                "during_exit_loss_pct": metrics["during"]["exit_loss_pct"],
                "speed_d_kmh": pair["during"]["zone_speed_d_kmh"],
                "active_windows": metrics["combined"]["active_windows"],
                "windows": metrics["combined"]["windows"],
            })
    groups = []
    if available:
        for (state, limit), pairs in sorted(by_state.items()):
            speed = _stats([p["speed_d_kmh"] for p in pairs])
            full_gains = _stats([p["full_gain_pct"] for p in pairs])
            full_losses = _stats([p["full_exit_loss_pct"] for p in pairs])
            rec = _group_record(
                study="congestion_states",
                group=f"{state}/{limit}",
                arm=f"pulse-{limit}",
                window="combined_240s",
                pairs=pairs,
                response={
                    "observed": all(p["active_windows"] > 0 for p in pairs),
                    "speed_d_kmh": speed,
                    "active_windows_min": min(p["active_windows"] for p in pairs),
                    "active_windows_max": max(p["active_windows"] for p in pairs),
                },
            )
            rec["full_gain_pct"] = full_gains
            rec["full_exit_loss_pct"] = full_losses
            rec["note"] = (
                "dominant window is (start, start+240]; full is (0,3600]; "
                "positive-region check uses the combined window")
            groups.append(rec)
    return {
        "study": "congestion_states",
        "source": str(path.relative_to(ROOT)).replace("\\", "/"),
        "raw_runs": "runs/states_v1" if available else None,
        "raw_note": None if available else "runs/states_v1 missing; skipped",
        "groups": groups,
    }


def _audit_demand(runs: Path) -> dict:
    path = ROOT / "benchmarks/vsl/demand_structure/results.json"
    data = _read_json(path)
    run_dir = runs / "demand_v1"
    raw_ok = (run_dir / "s1-stagger-fixed108/windows.jsonl").exists()
    cross_checked = 0
    groups = []
    for scenario, info in data["scenarios"].items():
        for arm, arm_stats in info["arms"].items():
            pairs = []
            for pair in info["pairs"]:
                if pair["arm"] != arm:
                    continue
                if raw_ok:
                    seed = pair["seed"]
                    ctrl_run = run_dir / f"{seed}-{scenario}-fixed108"
                    arm_run = run_dir / f"{seed}-{scenario}-{arm}"
                    if (ctrl_run / "windows.jsonl").exists() \
                            and (arm_run / "windows.jsonl").exists():
                        ctrl = _window(_read_jsonl(ctrl_run / "windows.jsonl"), 180, 3600)
                        armm = _window(_read_jsonl(arm_run / "windows.jsonl"), 180, 3600)
                        if abs(ctrl["cost_s"] - pair["control"]["cost_s"]) > 0.05 \
                                or abs(armm["cost_s"] - pair["arm_summary"]["cost_s"]) > 0.05 \
                                or ctrl["exits"] != pair["control"]["exits"] \
                                or armm["exits"] != pair["arm_summary"]["exits"]:
                            raise ValueError(
                                f"demand raw cross-check failed {scenario}/{arm}/{seed}")
                        cross_checked += 1
                entry = {
                    "seed": pair["seed"],
                    "gain_pct": pair["gain_pct"],
                    "exit_loss_pct": pair["exit_loss_pct"],
                    "cost_delta_s": pair["cost_delta_s"],
                    "active_windows": pair["active_windows"],
                    "speed_d_kmh": pair["zone_speed_d_kmh"],
                    "merge_speed_d_ms": pair["merge_speed_d_ms"],
                }
                if "cycles" in pair:
                    entry["cycles"] = pair["cycles"]
                pairs.append(entry)
            # Compare recomputed gain stats with archived stats.
            recomputed = _stats([p["gain_pct"] for p in pairs])
            if abs(recomputed["mean"] - arm_stats["gain_pct"]["mean"]) > 1e-6:
                raise ValueError(f"demand gain mismatch {scenario}/{arm}")
            active_total = sum(p["active_windows"] for p in pairs)
            resp = {
                "observed": all(p["active_windows"] > 0 for p in pairs),
                "active_windows_total": active_total,
                "active_windows_min": min(p["active_windows"] for p in pairs),
                "active_windows_max": max(p["active_windows"] for p in pairs),
                "speed_d_kmh": _stats([p["speed_d_kmh"] for p in pairs]),
            }
            rec = _group_record(
                study="demand_structure",
                group=scenario,
                arm=arm,
                window="control_180_3600",
                pairs=pairs,
                response=resp,
            )
            rec["archived_verdict"] = arm_stats["verdict"]
            rec["active_windows_total"] = active_total
            if scenario == "multi_cycle":
                cycle_gains = []
                won = 0
                for p in pairs:
                    for key in ("cycle1", "cycle2", "cycle3"):
                        c0 = p["cycles"]["control"][key]
                        a0 = p["cycles"]["arm"][key]
                        cycle_gains.append(100.0 * (c0 - a0) / c0)
                    won += int(p["cycles"]["won"])
                rec["cycles"] = {
                    "won": won,
                    "total": 3 * len(pairs),
                    "gain_pct": _stats(cycle_gains),
                }
            groups.append(rec)
    return {
        "study": "demand_structure",
        "source": str(path.relative_to(ROOT)).replace("\\", "/"),
        "raw_runs": "runs/demand_v1" if raw_ok else None,
        "raw_cross_checked_pairs": cross_checked,
        "groups": groups,
    }


def _audit_pilot_rows(rows: list[dict], *, study: str, key_fields: tuple[str, ...],
                      base_arm: str, arms: tuple[str, ...],
                      response_kind: str) -> list[dict]:
    by_key: dict[tuple[str, ...], dict[str, list[dict]]] = {}
    for row in rows:
        key = tuple(row[f] for f in key_fields)
        by_key.setdefault(key, {}).setdefault(row["arm"], []).append(row)
    groups = []
    for key, arm_map in sorted(by_key.items()):
        base_rows = {r["pair"]: r for r in arm_map.get(base_arm, [])}
        if not base_rows:
            continue
        if study in ("strategy_pilot_v2", "floor90"):
            network = key[key_fields.index("network")]
            window = "control_180_3600" if network == "highM" else "control_0.1_240.1"
            ref90_rows = {r["pair"]: r for r in arm_map.get("90", [])}
        else:
            window = "control_180_3600"
            ref90_rows = {r["pair"]: r for r in arm_map.get("fixed90", [])}
        for arm in arms:
            if arm == base_arm:
                continue
            arm_rows = {r["pair"]: r for r in arm_map.get(arm, [])}
            pairs = []
            for pair_id in sorted(set(base_rows) & set(arm_rows)):
                base, cur = base_rows[pair_id], arm_rows[pair_id]
                bc, ac = float(base["cost_s"]), float(cur["cost_s"])
                be, ae = int(float(base["exits"])), int(float(cur["exits"]))
                gain = 100.0 * (bc - ac) / bc
                loss = 100.0 * (be - ae) / be if be else None
                entry = {
                    "block": pair_id,
                    "gain_pct": gain,
                    "exit_loss_pct": loss,
                    "cost_delta_s": ac - bc,
                    "cost_s": ac,
                }
                if response_kind == "prepeak":
                    entry["response"] = cur.get("response", "") == "True"
                    entry["active_windows"] = 1 if entry["response"] else 0
                    entry["during_delta_s"] = float(cur.get("during_delta_s") or 0)
                else:
                    entry["active_windows"] = int(float(cur.get("active_windows") or 0))
                    entry["changes"] = int(float(cur.get("changes") or 0))
                    if "clipped_windows" in cur:
                        entry["clipped_windows"] = int(float(cur["clipped_windows"] or 0))
                pairs.append(entry)
            if not pairs:
                continue
            if response_kind == "prepeak":
                observed = all(p["response"] for p in pairs)
            else:
                observed = all(p["active_windows"] > 0 for p in pairs)
            resp = {
                "observed": observed,
                "active_windows_min": min(p["active_windows"] for p in pairs),
                "active_windows_max": max(p["active_windows"] for p in pairs),
            }
            rec = _group_record(
                study=study,
                group="/".join(key),
                arm=arm,
                window=window,
                pairs=pairs,
                response=resp,
            )
            rec["all_blocks_gain_gt_1pct"] = all(
                p["gain_pct"] > GAIN_MIN_PCT for p in pairs)
            rec["all_blocks_exit_le_2pct"] = all(
                (p["exit_loss_pct"] or 0) <= EXIT_LOSS_MAX_PCT for p in pairs)
            rec["all_blocks_beats_90"] = bool(ref90_rows) and all(
                p["block"] in ref90_rows
                and float(arm_rows[p["block"]]["cost_s"])
                < float(ref90_rows[p["block"]]["cost_s"])
                for p in pairs)
            groups.append(rec)
    return groups


def _audit_pilot(runs: Path) -> dict:
    root = ROOT / "benchmarks/vsl/strategy_pilot"
    v2_rows = _read_csv(root / "results.csv")
    floor_rows = _read_csv(root / "floor90/results.csv")
    prepeak_rows = _read_csv(root / "prepeak/results.csv")
    return {
        "strategy_pilot_v2": {
            "source": "benchmarks/vsl/strategy_pilot/results.csv",
            "groups": _audit_pilot_rows(
                v2_rows, study="strategy_pilot_v2",
                key_fields=("network", "demand"), base_arm="108",
                arms=("90", "feedback"), response_kind="pilot"),
        },
        "floor90": {
            "source": "benchmarks/vsl/strategy_pilot/floor90/results.csv",
            "groups": _audit_pilot_rows(
                floor_rows, study="floor90",
                key_fields=("network", "demand"), base_arm="108",
                arms=("90", "feedback", "floor90"), response_kind="pilot"),
        },
        "prepeak": {
            "source": "benchmarks/vsl/strategy_pilot/prepeak/results.csv",
            "groups": _audit_pilot_rows(
                prepeak_rows, study="prepeak",
                key_fields=("demand_pct",), base_arm="fixed108",
                arms=("fixed90", "early", "lead", "onset"),
                response_kind="prepeak"),
        },
    }


def _audit_congestion_v1(runs: Path) -> dict:
    path = ROOT / "benchmarks/vsl/congestion/results.csv"
    rows = _read_csv(path)
    run_dir = runs / "congestion_v1"
    available = (run_dir / "A-0-108/windows.jsonl").exists()
    if not available:
        return {"study": "congestion_v1", "source": str(path.relative_to(ROOT)),
                "raw_runs": None, "raw_note": "runs/congestion_v1 missing; skipped",
                "groups": []}
    cache: dict[Path, list[dict]] = {}

    def get(rel: str) -> list[dict]:
        p = run_dir / rel / "windows.jsonl"
        if p not in cache:
            cache[p] = _read_jsonl(p)
        return cache[p]

    by_group: dict[tuple[int, int], list[dict]] = {}
    for row in rows:
        start = int(row["start"])
        limit = int(row["limit"])
        block = row["block"]
        ctrl = _window(get(f"{block}-0-108"), start, start + 240)
        arm = _window(get(f"{block}-{start}-{limit}"), start, start + 240)
        metrics = _pair_metrics(ctrl, arm)
        if abs(round(metrics["cost_delta_s"], 1)
               - round(float(row["cost_delta_s"]), 1)) > 1e-6:
            raise ValueError(f"congestion_v1 cross-check failed {block} {start} {limit}")
        metrics.update({
            "block": block,
            "speed_d_kmh": float(row["d"]),
            "response": row.get("confirmed", ""),
        })
        by_group.setdefault((start, limit), []).append(metrics)
    groups = []
    for (start, limit), pairs in sorted(by_group.items()):
        speed = _stats([p["speed_d_kmh"] for p in pairs])
        groups.append(_group_record(
            study="congestion_v1",
            group=f"start_{start}/limit_{limit}",
            arm=f"pulse-{limit}",
            window="combined_240s",
            pairs=pairs,
            response={"observed": all(p["active_windows"] > 0 for p in pairs),
                      "speed_d_kmh": speed},
        ))
    return {
        "study": "congestion_v1",
        "source": str(path.relative_to(ROOT)),
        "raw_runs": "runs/congestion_v1",
        "groups": groups,
    }


def _score_predictions(rows: list[dict], labels: list[int],
                       preds: list[int]) -> dict:
    tp = sum(1 for y, p in zip(labels, preds) if y and p)
    fp = sum(1 for y, p in zip(labels, preds) if not y and p)
    tn = sum(1 for y, p in zip(labels, preds) if not y and not p)
    fn = sum(1 for y, p in zip(labels, preds) if y and not p)
    total = len(labels)
    return {
        "tp": tp, "fp": fp, "tn": tn, "fn": fn,
        "accuracy": (tp + tn) / total if total else None,
        "predicted_positive": tp + fp,
    }


def _loo_nearest_centroid(rows: list[dict], features: list[str],
                          labels: list[int]) -> list[int]:
    """Leave-one-out nearest-centroid on standardized features (exploratory)."""
    n = len(rows)
    matrix = [[float(r[f]) for f in features] for r in rows]
    preds = []
    for i in range(n):
        train = [j for j in range(n) if j != i]
        cols = []
        for k in range(len(features)):
            vals = [matrix[j][k] for j in train]
            mu = statistics.fmean(vals)
            sd = statistics.stdev(vals) if len(vals) > 1 else 0.0
            if sd > 1e-12:
                cols.append((k, mu, sd))
        if not cols:
            preds.append(0)
            continue
        pos = [j for j in train if labels[j] == 1]
        neg = [j for j in train if labels[j] == 0]
        if not pos:
            preds.append(0)
            continue
        if not neg:
            preds.append(1)
            continue
        def vector(j: int) -> list[float]:
            return [(matrix[j][k] - mu) / sd for k, mu, sd in cols]
        def centroid(indices: list[int]) -> list[float]:
            vecs = [vector(j) for j in indices]
            return [statistics.fmean(v[k] for v in vecs) for k in range(len(cols))]
        cp, cn = centroid(pos), centroid(neg)
        x = vector(i)
        dp = math.sqrt(sum((a - b) ** 2 for a, b in zip(x, cp)))
        dn = math.sqrt(sum((a - b) ** 2 for a, b in zip(x, cn)))
        preds.append(1 if dp < dn else 0)
    return preds


def _replay_gain(rows: list[dict], base_costs: dict, arm_costs: dict,
                 preds: list[int]) -> dict:
    """Replay a predicted trigger list against archived block costs."""
    base_total = 0.0
    chosen_total = 0.0
    for row, pred in zip(rows, preds):
        key = (row["demand_pct"], row["pair"])
        base_total += base_costs[key]
        chosen_total += (arm_costs[(row["demand_pct"], row["pair"], row["arm"])]
                         if pred else base_costs[key])
    return {
        "baseline_cost_s": base_total,
        "chosen_cost_s": chosen_total,
        "cost_delta_s": chosen_total - base_total,
        "gain_pct": 100.0 * (base_total - chosen_total) / base_total,
    }


def _exact_perm_accuracy(rows: list[dict], features: list[str],
                         labels: list[int], observed: float) -> dict:
    """Exact label-permutation distribution of LOO nearest-centroid accuracy."""
    from itertools import combinations
    n = len(rows)
    k = sum(labels)
    indices = list(range(n))
    accs = []
    for pos in combinations(indices, k):
        perm = [1 if i in pos else 0 for i in range(n)]
        preds = _loo_nearest_centroid(rows, features, perm)
        acc = sum(1 for y, p in zip(perm, preds) if y == p) / n
        accs.append(acc)
    hits = sum(1 for a in accs if a >= observed - 1e-12)
    return {"n_permutations": len(accs),
            "p_ge_observed": (hits + 1) / (len(accs) + 1),
            "max_accuracy": max(accs),
            "mean_accuracy": statistics.fmean(accs)}


def _audit_separability() -> dict:
    root = ROOT / "benchmarks/vsl/strategy_pilot/prepeak"
    pre_rows = _read_csv(root / "pre_state.csv")
    local_rows = _read_csv(root / "local_state.csv")
    results_rows = _read_csv(ROOT / "benchmarks/vsl/strategy_pilot/prepeak/results.csv")
    base_costs = {
        (r["demand_pct"], r["pair"]): float(r["cost_s"])
        for r in results_rows if r["arm"] == "fixed108"
    }
    arm_costs = {
        (r["demand_pct"], r["pair"], r["arm"]): float(r["cost_s"])
        for r in results_rows
    }
    out: dict = {"pre_state": {}, "local_state": {}}

    global_feats = {
        "120s": ["entered_120s", "exits_120s", "mean_vehicles_120s",
                 "waiting_vehicle_s_120s", "mean_queue_m_120s"],
        "60s": ["entered_60s", "exits_60s", "mean_vehicles_60s",
                "waiting_vehicle_s_60s", "mean_queue_m_60s"],
    }
    for arm in ("lead", "early", "onset"):
        rows = [r for r in pre_rows if r["arm"] == arm]
        rows.sort(key=lambda r: (int(r["demand_pct"]), r["pair"]))
        labels = [1 if float(r["gain_pct"]) > 0 else 0 for r in rows]
        entry = {"n": len(rows), "positives": sum(labels),
                 "majority_accuracy": max(sum(labels), len(rows) - sum(labels)) / len(rows)}
        for horizon in ("120s", "60s"):
            stored = [int(float(r[f"predicted_gain_{horizon}"])) for r in rows]
            own = _loo_nearest_centroid(rows, global_feats[horizon], labels)
            entry[horizon] = {
                "stored": _score_predictions(rows, labels, stored),
                "stored_replay": _replay_gain(rows, base_costs, arm_costs, stored),
                "recomputed": _score_predictions(rows, labels, own),
                "recomputed_matches_stored": own == stored,
            }
            if arm == "lead":
                entry[horizon]["exact_permutation"] = _exact_perm_accuracy(
                    rows, global_feats[horizon], labels,
                    entry[horizon]["recomputed"]["accuracy"])
        out["pre_state"][arm] = entry

    local_feats = ["merge_ms", "speed_sd_ms", "ramp_share_pct",
                   "lane1_occ_pct", "lane2_occ_pct", "lane3_occ_pct"]
    for arm in ("lead", "early", "onset"):
        for lookback in (120, 60):
            rows = [r for r in local_rows
                    if r["arm"] == arm and int(float(r["lookback_s"])) == lookback]
            rows.sort(key=lambda r: (int(r["demand_pct"]), r["pair"]))
            labels = [1 if float(r["gain_pct"]) > 0 else 0 for r in rows]
            # Join the matching global pre-period features for the combined model.
            pre_by_key = {
                (r["demand_pct"], r["pair"], r["arm"]): r for r in pre_rows}
            suffix = f"{lookback}s"
            combined_rows = []
            for r in rows:
                pre = pre_by_key[(r["demand_pct"], r["pair"], r["arm"])]
                merged = dict(r)
                for name in global_feats[suffix]:
                    merged[name] = pre[name]
                combined_rows.append(merged)
            local_preds = _loo_nearest_centroid(rows, local_feats, labels)
            combined_preds = _loo_nearest_centroid(
                combined_rows, local_feats + global_feats[suffix], labels)
            stored_local = [int(float(r["local_prediction"])) for r in rows]
            stored_combined = [int(float(r["combined_prediction"])) for r in rows]
            key = f"{arm}/{lookback}s"
            entry = {"n": len(rows), "positives": sum(labels),
                     "majority_accuracy": max(sum(labels), len(rows) - sum(labels)) / len(rows),
                     "local_stored": _score_predictions(rows, labels, stored_local),
                     "local_recomputed": _score_predictions(rows, labels, local_preds),
                     "local_matches_stored": local_preds == stored_local,
                     "combined_stored": _score_predictions(rows, labels, stored_combined),
                     "combined_recomputed": _score_predictions(rows, labels, combined_preds),
                     "combined_matches_stored": combined_preds == stored_combined}
            if arm == "lead":
                entry["combined_replay"] = _replay_gain(
                    rows, base_costs, arm_costs, combined_preds)
                entry["combined_exact_permutation"] = _exact_perm_accuracy(
                    combined_rows, local_feats + global_feats[suffix], labels,
                    entry["combined_recomputed"]["accuracy"])
            out["local_state"][key] = entry
    return out


def audit(runs: Path) -> dict:
    groups: list[dict] = []
    details: dict = {}
    for name, fn in (
        ("congestion_states", lambda: _audit_states(runs)),
        ("demand_structure", lambda: _audit_demand(runs)),
        ("strategy_pilot", lambda: _audit_pilot(runs)),
        ("congestion_v1", lambda: _audit_congestion_v1(runs)),
    ):
        details[name] = fn()
        if name == "strategy_pilot":
            for sub in ("strategy_pilot_v2", "floor90", "prepeak"):
                groups.extend(details[name][sub]["groups"])
        else:
            groups.extend(details[name]["groups"])
    separability = _audit_separability()
    positive = [g for g in groups if g["positive_region"]]
    gain_ok = [g for g in groups if g["gain_ci_low_gt_1pct"]]
    exit_ok = [g for g in groups if g["exit_loss_le_2pct"]]
    isolated = []
    for g in groups:
        for p in g["pairs"]:
            gain = p.get("gain_pct")
            loss = p.get("exit_loss_pct")
            if gain is not None and gain > GAIN_MIN_PCT \
                    and loss is not None and loss <= EXIT_LOSS_MAX_PCT:
                isolated.append({
                    "study": g["study"], "group": g["group"], "arm": g["arm"],
                    "block": p.get("block", p.get("seed")),
                    "gain_pct": gain, "exit_loss_pct": loss,
                })
    return {
        "metric": {
            "gain_pct": "100*(C_control-C_arm)/C_control; positive saves cost",
            "exit_loss_pct": "100*(E_control-E_arm)/E_control; positive loses exits",
            "cost": "in-network vehicle-seconds + entry waiting vehicle-seconds",
            "gain_min_pct": GAIN_MIN_PCT,
            "exit_loss_max_pct": EXIT_LOSS_MAX_PCT,
            "interval": "paired two-sided 95% t interval across seeded blocks",
        },
        "study_count": len(groups),
        "groups": groups,
        "details": details,
        "separability": separability,
        "summary": {
            "groups_total": len(groups),
            "groups_gain_ci_low_gt_1pct": len(gain_ok),
            "groups_exit_loss_le_2pct": len(exit_ok),
            "groups_response_observed": sum(1 for g in groups if g["response_observed"]),
            "positive_regions": len(positive),
            "isolated_positive_pairs": len(isolated),
        },
        "positive_regions": positive,
        "isolated_positive_pairs": isolated,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", default=str(ROOT / "runs"),
                        help="directory containing local raw window records")
    parser.add_argument("--out", default=None,
                        help="optional JSON output path")
    args = parser.parse_args()
    result = audit(Path(args.runs))
    text = json.dumps(result, ensure_ascii=False, indent=2)
    if args.out:
        Path(args.out).write_text(text + "\n", encoding="utf-8")
    else:
        print(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
