"""跨引擎实验报告：JSON/Markdown/CSV 渲染与落盘（纯函数 + 文件写入，仅标准库）。"""

from __future__ import annotations
import csv, json, math, time
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any
from .profile import (
    ExperimentProfile,
    canonical_sha256 as _canonical_sha256,
    metric_contract,
    profile_payload as _profile_payload,
)

__all__ = ["build_report", "render_markdown", "write_report"]


def _json_safe(value: Any) -> Any:
    """递归转换为可 json.dumps(allow_nan=False) 的结构：NaN/inf→None，tuple/set→list。"""
    if value is None or isinstance(value, (str, bool, int)):
        return value
    if isinstance(value, float):
        return value if math.isfinite(value) else None
    if isinstance(value, Mapping):
        return {str(k): _json_safe(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [_json_safe(v) for v in value]
    if isinstance(value, (set, frozenset)):
        return sorted((_json_safe(v) for v in value), key=str)
    return str(value)


def _contract_rows(profile: ExperimentProfile) -> list[dict[str, Any]]:
    """返回指标契约行（含派生 zone_mean_speed_ms，归 secondary/不可比），带类别/公式/是否进入裁决。"""
    rows = [
        {
            "id": mid,
            "category": row["category"],
            "direction": row["direction"],
            "formula": row["formula"],
            "source": row["source"],
            "in_verdict": bool(row.get("in_verdict")),
            "derived_from": None,
        }
        for mid, row in metric_contract().items()
    ]
    if not any(r["id"] == "zone_mean_speed_ms" for r in rows):
        obs_end = int(profile.timing.observation_end_tick)
        base = next((r for r in rows if r["id"] == "time_weighted_mean_speed_ms"), None)
        rows.append(
            {
                "id": "zone_mean_speed_ms",
                "category": "secondary",
                "direction": "higher",
                "formula": f"预注册 1.0 s 网格 ticks 11..{obs_end} step 10 的控制区非连接器样本均速 Σspeed/Σcounts（zone 谓词按 profile.network.vsl_zone）；与 dev_prestudy_v2.json 的 0.1 s 口径不同；不进入裁决",
                "source": base["source"] if base else "protocol",
                "in_verdict": False,
                "derived_from": "time_weighted_mean_speed_ms",
            }
        )
    return rows


def _build_fingerprint(
    analysis: Mapping[str, Any], profile: ExperimentProfile, preregistration: Any, fingerprint: Any
) -> tuple[dict[str, Any], str | None]:
    """组合实验指纹（profile/预注册/网络/引擎哈希）并返回 (fingerprint, prereg_sha)。"""
    fp = dict(fingerprint) if isinstance(fingerprint, Mapping) else {}
    prereg_sha = None
    if isinstance(preregistration, str) and preregistration:
        prereg_sha = preregistration
    elif preregistration is not None:
        prereg_sha = _canonical_sha256(preregistration)
    fp.update(
        {
            "profile_sha256": _canonical_sha256(_profile_payload(profile)),
            "network_sha256_wrapper": profile.network.sha256_wrapper,
            "network_sha256_decoded": profile.network.sha256_decoded,
            "network_bytes": profile.network.bytes,
            "engine_sha256": _json_safe(analysis.get("engine_fingerprints", {})),
        }
    )
    if prereg_sha is not None:
        fp["preregistration_sha256"] = prereg_sha
    fp.pop("experiment_fingerprint_sha256", None)
    fp["experiment_fingerprint_sha256"] = _canonical_sha256(fp)
    return _json_safe(fp), prereg_sha


def build_report(
    analysis: Any,
    profile: ExperimentProfile,
    *,
    preregistration: Any = None,
    run_records: Any = None,
    fingerprint: Any = None,
) -> dict[str, Any]:
    """把 analyze_matrix 结果整理为稳定可 JSON 序列化的报告字典。
    含实验指纹与生成时间、总体判定与边界声明、被排除需求、门禁、D_valid、每需求 direction/ranking、; pairs 明细、cell 效应表（AE/Δ/相对 AE 与原始样本统计）、可比/不可比字段分级清单（主判定 vs 采样; 代理 vs Rust-only，带公式/来源）、失败/重跑记录、账本/截断信息与声明。
    """
    a = analysis if isinstance(analysis, Mapping) else {}
    fp, prereg_sha = _build_fingerprint(a, profile, preregistration, fingerprint)
    rows = _contract_rows(profile)
    grouped = {cat: [r for r in rows if r["category"] == cat] for cat in ("primary", "proxy", "rust_only", "secondary")}
    verdict = (
        a.get("verdict")
        if isinstance(a.get("verdict"), Mapping)
        else {"verdict": "invalid", "boundaries": ["缺少判定结果（analysis 为空或非法）"]}
    )
    report = {
        "generated_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "experiment": {
            "network_id": profile.network.network_id,
            "profile_sha256": fp.get("profile_sha256"),
            "preregistration_sha256": prereg_sha,
            "network": {
                "sha256_wrapper": profile.network.sha256_wrapper,
                "sha256_decoded": profile.network.sha256_decoded,
                "bytes": profile.network.bytes,
            },
            "engine_fingerprints": _json_safe(a.get("engine_fingerprints", {})),
            "fingerprint": fp,
        },
        "verdict": verdict,
        "excluded_demands": _json_safe(a.get("excluded_demands", [])),
        "D_valid": _json_safe(a.get("D_valid", [])),
        "gates": _json_safe(a.get("gates", {})),
        "demand_classes": _json_safe(a.get("demand_classes", {})),
        "pairs": _json_safe(a.get("pairs", {})),
        "effect_table": _json_safe(a.get("effect_table", [])),
        "fields": _json_safe(grouped),
        "comparable_fields": [r["id"] for r in grouped["primary"]],
        "incomparable_fields": [r["id"] for r in grouped["proxy"] + grouped["rust_only"] + grouped["secondary"]],
        "derived_fields": [r["id"] for r in grouped["secondary"]],
        "failed_runs": _json_safe(a.get("failed_runs", [])),
        "rerun_records": _json_safe(a.get("rerun_records", [])),
        "ledgers": _json_safe(a.get("ledgers", [])),
        "runs": _json_safe(a.get("run_rows", [])),
        "run_records_count": len(run_records)
        if isinstance(run_records, Sequence) and not isinstance(run_records, (str, bytes))
        else None,
        "statements": [
            "绝对误差（AE/Δ/相对 AE）只作描述性报告，不进入通过/不通过判定",
            "采样代理指标只报告、不参与裁决；Rust-only 诊断不进入跨引擎比较",
            "supported 仅表示 D_valid 需求上三档固定限速的方向与排序一致，不表示数值等价或 7 项轨迹验收",
            "被排除需求已从 D_valid 排除，原因是需求级门禁失败",
        ],
    }
    return _json_safe(report)


def _fmt(value: Any) -> str:
    """Markdown 单元：缺失/NaN 显示 unavailable；布尔 true/false；浮点 6 位有效数字。"""
    if value is None:
        return "unavailable"
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, float):
        return f"{value:.6g}" if math.isfinite(value) else "unavailable"
    if isinstance(value, (list, dict)):
        return json.dumps(_json_safe(value), ensure_ascii=False, sort_keys=True)
    return str(value).replace("|", "\\|").replace("\n", " ")


def _table(headers: Sequence[str], rows: Sequence[Sequence[Any]]) -> str:
    """生成稳定 Markdown 表格；空行集合写一行 unavailable。"""
    lines = ["| " + " | ".join(str(h) for h in headers) + " |", "|" + "|".join("---" for _ in headers) + "|"]
    for row in rows if rows else [["unavailable"] * len(headers)]:
        lines.append("| " + " | ".join(_fmt(c) for c in row) + " |")
    return "\n".join(lines)


def render_markdown(report: dict[str, Any]) -> str:
    """把 build_report 报告字典渲染为稳定可读 Markdown（缺数据显式 unavailable）。"""
    rep = report if isinstance(report, dict) else {}
    exp = rep.get("experiment") if isinstance(rep.get("experiment"), dict) else {}
    fp = exp.get("fingerprint") if isinstance(exp.get("fingerprint"), dict) else {}
    verdict = rep.get("verdict") if isinstance(rep.get("verdict"), dict) else {}
    out = []
    out += [
        f"# 跨引擎验证报告（{_fmt(exp.get('network_id'))}）",
        f"- 生成时间: {_fmt(rep.get('generated_at'))}",
        f"- 实验指纹 SHA-256: `{_fmt(fp.get('experiment_fingerprint_sha256'))}`",
        f"- profile SHA-256: `{_fmt(fp.get('profile_sha256'))}`",
        f"- 预注册 SHA-256: `{_fmt(fp.get('preregistration_sha256'))}`",
        f"- 网络 wrapper SHA-256: `{_fmt(fp.get('network_sha256_wrapper'))}`",
        f"- 网络 decoded SHA-256: `{_fmt(fp.get('network_sha256_decoded'))}`",
    ]
    engines = fp.get("engine_sha256") if isinstance(fp.get("engine_sha256"), dict) else {}
    out += [f"- 引擎指纹 {e}: `{_fmt(engines.get(e))}`" for e in ("rust", "java")]
    out += ["", "## 总体判定", f"**verdict: {_fmt(verdict.get('verdict'))}**", "边界声明:"] + [
        f"- {b}" for b in (verdict.get("boundaries") or [])
    ]
    out += ["", "## 被排除需求（显著标注）"]
    excluded = rep.get("excluded_demands") or []
    if excluded:
        for row in excluded:
            reasons = "; ".join(str(x) for x in row.get("reasons", [])) if isinstance(row, dict) else str(row)
            out.append(
                f"- **排除 {_fmt(row.get('demand_id') if isinstance(row, dict) else 'unknown')}**（primary={_fmt(row.get('primary') if isinstance(row, dict) else None)}）: {_fmt(reasons)}"
            )
    else:
        out.append("- 无（D_valid 覆盖全部需求）")
    out += [f"- D_valid: {_fmt(rep.get('D_valid'))}", "", "## 门禁结果（G1–G8）"]
    gates = rep.get("gates") if isinstance(rep.get("gates"), dict) else {}
    gate_block = gates.get("gates") if isinstance(gates.get("gates"), dict) else gates
    gate_rows = []
    if isinstance(gate_block, dict):
        for gid in sorted(gate_block):
            row = gate_block[gid]
            if isinstance(row, dict):
                gate_rows.append(
                    [gid, row.get("ok"), row.get("scope"), "; ".join(str(x) for x in row.get("failures", [])) or "无"]
                )
    out += [_table(["gate", "ok", "scope", "failures"], gate_rows)]
    if isinstance(gates, dict) and "overall_invalid" in gates:
        out += [
            f"- overall_invalid: {_fmt(gates.get('overall_invalid'))}",
            f"- invalid_reasons: {_fmt(gates.get('invalid_reasons') or [])}",
        ]
    out += ["", "## 需求级方向/排序分类"]
    classes = rep.get("demand_classes") if isinstance(rep.get("demand_classes"), dict) else {}
    out += [
        _table(
            ["demand", "direction", "ranking"],
            [[did, (cls or {}).get("direction"), (cls or {}).get("ranking")] for did, cls in classes.items()],
        ),
        "",
        "## 两两方向/排序 pairs 明细（主指标进入裁决；次级指标仅描述）",
    ]
    pairs = rep.get("pairs") if isinstance(rep.get("pairs"), dict) else {}
    pair_rows = []
    if isinstance(pairs, dict):
        for did, metric_map in pairs.items():
            if not isinstance(metric_map, dict):
                continue
            for metric_id, items in metric_map.items():
                for item in items or []:
                    if not isinstance(item, dict):
                        continue
                    welch = item.get("java_welch") if isinstance(item.get("java_welch"), dict) else {}
                    ci = f"[{_fmt(welch.get('ci_low'))}, {_fmt(welch.get('ci_high'))}]" if welch else "unavailable"
                    pair_rows.append(
                        [
                            did,
                            metric_id,
                            _fmt(item.get("pair")),
                            item.get("rust_effect"),
                            item.get("java_effect"),
                            item.get("relation"),
                            item.get("in_verdict"),
                            _fmt(item.get("rust_diffs")),
                            ci,
                        ]
                    )
    out += [
        _table(
            [
                "demand",
                "metric",
                "pair",
                "rust_effect",
                "java_effect",
                "relation",
                "in_verdict",
                "rust_diffs",
                "java_CI95",
            ],
            pair_rows,
        ),
        "",
        "## 单元绝对误差与原始样本统计（AE/Δ 只作描述，不进入判定）",
    ]
    effect_rows = []
    for row in rep.get("effect_table") or []:
        if not isinstance(row, dict):
            continue
        ci = (
            f"[{_fmt(row.get('java_ci_low'))}, {_fmt(row.get('java_ci_high'))}]"
            if row.get("java_ci_low") is not None
            else "unavailable"
        )
        effect_rows.append(
            [
                row.get("demand_id"),
                row.get("arm_id"),
                row.get("arm_limit_kmh"),
                row.get("rust_n"),
                row.get("rust_mean"),
                row.get("rust_min"),
                row.get("rust_max"),
                row.get("java_n"),
                row.get("java_mean"),
                row.get("java_sd"),
                ci,
                row.get("AE"),
                row.get("delta"),
                row.get("relative_AE_pct"),
            ]
        )
    out += [
        _table(
            [
                "demand",
                "arm",
                "limit_kmh",
                "rust_n",
                "rust_mean",
                "rust_min",
                "rust_max",
                "java_n",
                "java_mean",
                "java_sd",
                "java_95%_CI",
                "AE",
                "delta",
                "relative_AE_pct",
            ],
            effect_rows,
        ),
        "",
        "## 可比/不可比字段清单（主判定 vs 采样代理 vs Rust-only vs 派生/secondary）",
    ]
    fields = rep.get("fields") if isinstance(rep.get("fields"), dict) else {}
    for cat, label in (
        ("primary", "主判定（可比，进入裁决）"),
        ("proxy", "采样代理（只报告，不参与裁决）"),
        ("rust_only", "Rust-only 诊断（不可比，不进入跨引擎差值表）"),
        ("secondary", "派生/次要指标（不可比，不进入裁决；v2 secondary）"),
    ):
        rows_cat = [
            [r.get("id"), r.get("category"), r.get("in_verdict"), r.get("formula"), r.get("source")]
            for r in (fields.get(cat, []) or [])
            if isinstance(r, dict)
        ]
        out += [f"### {label}", _table(["id", "category", "in_verdict", "formula", "source"], rows_cat), ""]
    out += [
        "## 失败与重跑记录",
        "失败运行:",
        _table(
            ["run_id", "engine", "demand", "arm", "seed", "repeat", "status", "errors"],
            [
                [
                    r.get("run_id"),
                    r.get("engine"),
                    r.get("demand_id"),
                    r.get("arm_id"),
                    r.get("seed"),
                    r.get("repeat"),
                    r.get("status"),
                    r.get("errors"),
                ]
                for r in (rep.get("failed_runs") or [])
                if isinstance(r, dict)
            ],
        ),
        "重跑/复现记录:",
        _table(
            ["run_id", "engine", "demand", "arm", "seed", "repeat", "rerun", "superseded", "status"],
            [
                [
                    r.get("run_id"),
                    r.get("engine"),
                    r.get("demand_id"),
                    r.get("arm_id"),
                    r.get("seed"),
                    r.get("repeat"),
                    r.get("rerun"),
                    r.get("superseded"),
                    r.get("status"),
                ]
                for r in (rep.get("rerun_records") or [])
                if isinstance(r, dict)
            ],
        ),
        "",
        "## 账本与截断信息",
    ]
    ledger_rows = [
        [
            r.get("engine"),
            r.get("demand_id"),
            r.get("arm_id"),
            r.get("seed") or r.get("repeat"),
            r.get("entered"),
            r.get("present_start"),
            r.get("exits"),
            r.get("present_end"),
            r.get("remaining_end"),
            r.get("truncated"),
            r.get("conservation_ok"),
            r.get("last_exit_tick"),
            _fmt(r.get("per_window_exits")),
        ]
        for r in (rep.get("ledgers") or [])
        if isinstance(r, dict)
    ]
    out += (
        [
            _table(
                [
                    "engine",
                    "demand",
                    "arm",
                    "seed/repeat",
                    "entered",
                    "present_start",
                    "exits",
                    "present_end",
                    "remaining_end",
                    "truncated",
                    "conservation_ok",
                    "last_exit_tick",
                    "per_window_exits",
                ],
                ledger_rows,
            ),
            "",
            "## 声明",
        ]
        + [f"- {item}" for item in (rep.get("statements") or [])]
        + [""]
    )
    return "\n".join(out)


def _csv_rows(report: dict[str, Any]) -> tuple[list[str], list[list[Any]]]:
    """提取 CSV 表头与每有效 run 一行（status=valid）。"""
    headers = [
        "run_id",
        "engine",
        "demand_id",
        "arm_id",
        "seed",
        "repeat",
        "rerun",
        "status",
        "primary_metric",
        "zone_mean_speed_ms",
        "direction",
        "ranking",
        "conservation_ok",
        "truncated",
        "remaining_end",
        "exits",
    ]
    classes = report.get("demand_classes") if isinstance(report.get("demand_classes"), dict) else {}
    rows = []
    for row in report.get("runs") or []:
        if not isinstance(row, dict) or row.get("status") != "valid":
            continue
        did = row.get("demand_id")
        cls = classes.get(did) if isinstance(classes, dict) else None
        cls = cls if isinstance(cls, dict) else {}
        rows.append(
            [
                row.get("run_id"),
                row.get("engine"),
                did,
                row.get("arm_id"),
                row.get("seed"),
                row.get("repeat"),
                row.get("rerun"),
                row.get("status"),
                row.get("primary_metric"),
                row.get("zone_mean_speed_ms"),
                cls.get("direction", "unavailable"),
                cls.get("ranking", "unavailable"),
                row.get("conservation_ok"),
                row.get("truncated"),
                row.get("remaining_end"),
                row.get("exits"),
            ]
        )
    return headers, rows


def write_report(
    out_dir: str | Path,
    analysis: Any,
    profile: ExperimentProfile,
    *,
    preregistration: Any = None,
    run_records: Any = None,
    fingerprint: Any = None,
    write_csv: bool = True,
) -> dict[str, Any]:
    """生成并写入 report.json、report.md 与可选 metrics_by_run.csv，返回落盘路径字典。"""
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    report = build_report(
        analysis, profile, preregistration=preregistration, run_records=run_records, fingerprint=fingerprint
    )
    json_path, md_path = out / "report.json", out / "report.md"
    json_path.write_text(json.dumps(report, ensure_ascii=False, indent=2, allow_nan=False) + "\n", encoding="utf-8")
    md_path.write_text(render_markdown(report), encoding="utf-8")
    csv_path = None
    if write_csv:
        csv_path = out / "metrics_by_run.csv"
        headers, rows = _csv_rows(report)
        with csv_path.open("w", encoding="utf-8", newline="") as handle:
            writer = csv.writer(handle)
            writer.writerow(headers)
            writer.writerows(rows)
    return {
        "out_dir": str(out.resolve()),
        "json": str(json_path.resolve()),
        "md": str(md_path.resolve()),
        "csv": str(csv_path.resolve()) if csv_path else None,
    }
