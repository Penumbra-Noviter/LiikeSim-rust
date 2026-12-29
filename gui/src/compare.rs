//! 0.6.0 实验平台·对比分析与报告：多策略、多种子逐场配对差值与置信区间。
//!
//! 读取 highM 实验输出目录（`attempt-*/data` 或 data 目录）中的 `cases.csv` +
//! `manifest.json` + `analysis.json`：按场景（`scenario_id`，缺省 `demand_pct`）与种子/重复
//! 配对，计算目标限速策略相对参考策略的逐场配对差值、均值与双侧 95% t 置信区间；同时核对
//! 分析完成度/缺项/无效项/窗口数与输入指纹。导出 `comparison.json` 与 `comparison.md`
//! （含输入指纹、指标口径、复核对结果与配对统计）。只读输入、只写用户指定的导出目录。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32};
use serde_json::{Value, json};

/// 已知指标口径（与 `benchmarks/vsl/README.md` / `analyze.py` 的 rows 字段对齐）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetricDef {
    pub id: &'static str,
    pub label: &'static str,
    pub direction: &'static str,
    pub definition: &'static str,
}

pub const METRICS: [MetricDef; 8] = [
    MetricDef {
        id: "exits",
        label: "出口数",
        direction: "越高越好（描述性）",
        definition: "控制期路段 4 下游出口数（重放观察器 count 之和）",
    },
    MetricDef {
        id: "trip_s",
        label: "平均行程时间",
        direction: "越低越好（描述性）",
        definition: "每车平均行程时间（秒，重放观察器 trip_ticks 换算）",
    },
    MetricDef {
        id: "edge4_s",
        label: "路段4平均行程时间",
        direction: "越低越好（描述性）",
        definition: "下游路段 4 出口车辆平均行程时间（秒，运行摘要 downstream_mean_travel_time_s）",
    },
    MetricDef {
        id: "reward",
        label: "平均奖励",
        direction: "越高越好（描述性）",
        definition: "训练客户端 mean_reward（窗口平均奖励）",
    },
    MetricDef {
        id: "stops",
        label: "停车事件数",
        direction: "越低越好（描述性）",
        definition: "窗口停车事件累计（stop_event_count_sum）",
    },
    MetricDef {
        id: "merge_ms",
        label: "合流区均速",
        direction: "越高越好（描述性）",
        definition: "合流区平均速度（m/s，merge_speed_ms）",
    },
    MetricDef {
        id: "queue_max_m",
        label: "最大排队长度均值",
        direction: "越低越好（描述性）",
        definition: "重放观察器窗口最大车道排队长度的均值（米）",
    },
    MetricDef {
        id: "congestion",
        label: "拥堵罚值",
        direction: "越低越好（描述性）",
        definition: "客户端拥堵罚值累计（congestion_penalty_sum）",
    },
];

fn metric_definition(id: &str) -> MetricDef {
    METRICS
        .iter()
        .copied()
        .find(|row| row.id == id)
        .unwrap_or(MetricDef {
            id: "other",
            label: "其他数值列",
            direction: "描述性",
            definition: "cases.csv 数值列（未在已知口径表内）",
        })
}

/// 单条实验 case（配对单位）。
#[derive(Debug, Clone, PartialEq)]
pub struct CaseRow {
    pub scenario: String,
    pub seed: String,
    pub repeat: String,
    pub strategy: String,
    pub metrics: BTreeMap<String, f64>,
}

impl CaseRow {
    fn pair_key(&self) -> (String, String, String) {
        (self.scenario.clone(), self.seed.clone(), self.repeat.clone())
    }
}

/// 已读取的一组实验输出（cases.csv + manifest/analysis 原始 JSON）。
#[derive(Debug, Clone)]
pub struct ExperimentData {
    pub source_dir: PathBuf,
    pub cases_path: PathBuf,
    pub columns: Vec<String>,
    pub rows: Vec<CaseRow>,
    pub manifest: Option<Value>,
    pub analysis: Option<Value>,
}

/// 复核对检查项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationCheck {
    pub name: &'static str,
    pub passed: bool,
    pub detail: String,
}

/// 配对差值统计（均值、双侧 95% t 区间）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiffStats {
    pub n: usize,
    pub target_mean: Option<f64>,
    pub reference_mean: Option<f64>,
    pub mean_diff: Option<f64>,
    pub ci_low: Option<f64>,
    pub ci_high: Option<f64>,
}

/// 单个场景的配对结果。
#[derive(Debug, Clone, PartialEq)]
pub struct ScenarioDiff {
    pub scenario: String,
    pub stats: DiffStats,
}

/// 一个目标策略相对参考策略的逐场与总体配对结果。
#[derive(Debug, Clone, PartialEq)]
pub struct StrategyComparison {
    pub strategy: String,
    pub scenarios: Vec<ScenarioDiff>,
    pub overall: DiffStats,
}

/// 解析一行 CSV（支持双引号转义；不含换行字段）。
pub fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars().peekable();
    let mut quoted = false;
    while let Some(ch) = chars.next() {
        match ch {
            '"' if quoted && chars.peek() == Some(&'"') => {
                current.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => {
                fields.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    fields.push(current);
    fields
}

fn parse_csv_text(text: &str) -> Result<(Vec<String>, Vec<BTreeMap<String, String>>), String> {
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let header_line = lines.next().ok_or_else(|| "cases.csv 为空".to_string())?;
    let headers: Vec<String> = parse_csv_line(header_line)
        .into_iter()
        .map(|name| name.trim().to_string())
        .collect();
    if headers.is_empty() || headers.iter().all(String::is_empty) {
        return Err("cases.csv 缺少表头".to_string());
    }
    let mut rows = Vec::new();
    for (index, line) in lines.enumerate() {
        let fields = parse_csv_line(line);
        if fields.len() != headers.len() {
            return Err(format!(
                "cases.csv 第 {} 行列数 {} 与表头列数 {} 不一致",
                index + 2,
                fields.len(),
                headers.len()
            ));
        }
        let mut map = BTreeMap::new();
        for (name, value) in headers.iter().zip(fields) {
            map.insert(name.clone(), value);
        }
        rows.push(map);
    }
    Ok((headers, rows))
}

fn numeric(value: &str) -> Option<f64> {
    let text = value.trim();
    if text.is_empty() {
        return None;
    }
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn resolve_data_dir(input: &Path) -> Result<PathBuf, String> {
    if input.join("cases.csv").is_file() {
        return Ok(input.to_path_buf());
    }
    let data = input.join("data");
    if data.join("cases.csv").is_file() {
        return Ok(data);
    }
    Err(format!(
        "{} 缺少 cases.csv（请选择实验 attempt 根或 data 目录）",
        input.display()
    ))
}

/// 读取并校验实验输出目录（`manifest.json`/`analysis.json` 缺失时保留为 `None` 并在复核中判失败）。
pub fn load_experiment(input: &Path) -> Result<ExperimentData, String> {
    let source_dir = resolve_data_dir(input)?;
    let cases_path = source_dir.join("cases.csv");
    let text = fs::read_to_string(&cases_path)
        .map_err(|error| format!("读取 {} 失败：{error}", cases_path.display()))?;
    let (columns, raw_rows) = parse_csv_text(&text)?;
    let mut rows = Vec::with_capacity(raw_rows.len());
    for (index, raw) in raw_rows.into_iter().enumerate() {
        let get = |key: &str| raw.get(key).map(String::as_str).unwrap_or("").trim().to_string();
        let strategy = get("speed_kmh");
        if strategy.is_empty() {
            return Err(format!("cases.csv 第 {} 行缺少 speed_kmh", index + 2));
        }
        let scenario_id = get("scenario_id");
        let scenario = if scenario_id.is_empty() {
            let demand = get("demand_pct");
            if demand.is_empty() {
                return Err(format!(
                    "cases.csv 第 {} 行既无 scenario_id 也无 demand_pct",
                    index + 2
                ));
            }
            format!("需求 {demand}%")
        } else {
            scenario_id
        };
        let seed = get("seed");
        let mut repeat = get("repeat");
        if repeat.is_empty() {
            repeat = "1".to_string();
        }
        let mut metrics = BTreeMap::new();
        for column in &columns {
            if let Some(value) = raw.get(column).and_then(|v| numeric(v)) {
                metrics.insert(column.clone(), value);
            }
        }
        rows.push(CaseRow {
            scenario,
            seed,
            repeat,
            strategy,
            metrics,
        });
    }
    let manifest = fs::read_to_string(source_dir.join("manifest.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let analysis = fs::read_to_string(source_dir.join("analysis.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    Ok(ExperimentData {
        source_dir,
        cases_path,
        columns,
        rows,
        manifest,
        analysis,
    })
}

/// 可选指标（按 `METRICS` 固定顺序，附加未登记的数值列）。
pub fn available_metrics(data: &ExperimentData) -> Vec<String> {
    let mut present: BTreeSet<String> = BTreeSet::new();
    for row in &data.rows {
        for key in row.metrics.keys() {
            if !matches!(
                key.as_str(),
                "demand_pct" | "speed_kmh" | "repeat" | "exit_count" | "wall_s"
            ) {
                present.insert(key.clone());
            }
        }
    }
    let mut out = Vec::new();
    for def in METRICS {
        if present.remove(def.id) {
            out.push(def.id.to_string());
        }
    }
    out.extend(present);
    out
}

/// 可选策略（按数值排序，非数值按字符串排序后置）。
pub fn strategies(data: &ExperimentData) -> Vec<String> {
    let mut unique: BTreeSet<String> = BTreeSet::new();
    for row in &data.rows {
        unique.insert(row.strategy.clone());
    }
    let mut values: Vec<String> = unique.into_iter().collect();
    values.sort_by(|a, b| match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(x), Ok(y)) => x.total_cmp(&y),
        (Ok(_), Err(_)) => std::cmp::Ordering::Less,
        (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
        (Err(_), Err(_)) => a.cmp(b),
    });
    values
}

fn sample_mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        None
    } else {
        Some(values.iter().sum::<f64>() / values.len() as f64)
    }
}

fn t_critical_95(df: f64) -> f64 {
    const TABLE: [(f64, f64); 15] = [
        (1.0, 12.706),
        (2.0, 4.303),
        (3.0, 3.182),
        (4.0, 2.776),
        (5.0, 2.571),
        (6.0, 2.447),
        (7.0, 2.365),
        (8.0, 2.306),
        (9.0, 2.262),
        (10.0, 2.228),
        (12.0, 2.179),
        (15.0, 2.131),
        (20.0, 2.086),
        (30.0, 2.042),
        (120.0, 1.980),
    ];
    if !df.is_finite() || df <= 1.0 {
        return TABLE[0].1;
    }
    if df >= 120.0 {
        return 1.960;
    }
    for pair in TABLE.windows(2) {
        let (low, high) = (pair[0], pair[1]);
        if df >= low.0 && df <= high.0 {
            let frac = (df - low.0) / (high.0 - low.0);
            return low.1 + frac * (high.1 - low.1);
        }
    }
    1.960
}

fn paired_stats(diffs: &[f64], targets: &[f64], references: &[f64]) -> DiffStats {
    let n = diffs.len();
    let target_mean = sample_mean(targets);
    let reference_mean = sample_mean(references);
    if n == 0 {
        return DiffStats {
            n: 0,
            target_mean,
            reference_mean,
            mean_diff: None,
            ci_low: None,
            ci_high: None,
        };
    }
    let mean = diffs.iter().sum::<f64>() / n as f64;
    if n < 2 {
        return DiffStats {
            n,
            target_mean,
            reference_mean,
            mean_diff: Some(mean),
            ci_low: None,
            ci_high: None,
        };
    }
    let variance = diffs
        .iter()
        .map(|value| (value - mean).powi(2))
        .sum::<f64>()
        / (n - 1) as f64;
    let se = (variance / n as f64).sqrt();
    if !se.is_finite() {
        return DiffStats {
            n,
            target_mean,
            reference_mean,
            mean_diff: Some(mean),
            ci_low: None,
            ci_high: None,
        };
    }
    let critical = t_critical_95((n - 1) as f64);
    let half = critical * se;
    DiffStats {
        n,
        target_mean,
        reference_mean,
        mean_diff: Some(mean),
        ci_low: Some(mean - half),
        ci_high: Some(mean + half),
    }
}

/// 计算目标策略相对参考策略的逐场与总体配对结果（按场景/种子/重复配对）。
pub fn compute_comparisons(
    data: &ExperimentData,
    metric: &str,
    reference: &str,
) -> Vec<StrategyComparison> {
    let mut reference_rows: BTreeMap<(String, String, String), f64> = BTreeMap::new();
    for row in &data.rows {
        if row.strategy == reference {
            if let Some(value) = row.metrics.get(metric) {
                reference_rows.insert(row.pair_key(), *value);
            }
        }
    }
    let targets: Vec<String> = strategies(data)
        .into_iter()
        .filter(|strategy| strategy != reference)
        .collect();
    let mut out = Vec::new();
    for strategy in targets {
        let mut by_scenario: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
        let mut all_diffs = Vec::new();
        let mut all_targets = Vec::new();
        let mut all_references = Vec::new();
        for row in &data.rows {
            if row.strategy != strategy {
                continue;
            }
            let Some(target_value) = row.metrics.get(metric) else {
                continue;
            };
            let Some(reference_value) = reference_rows.get(&row.pair_key()) else {
                continue;
            };
            by_scenario
                .entry(row.scenario.clone())
                .or_default()
                .push((*target_value, *reference_value));
            all_diffs.push(*target_value - *reference_value);
            all_targets.push(*target_value);
            all_references.push(*reference_value);
        }
        let scenarios = by_scenario
            .into_iter()
            .map(|(scenario, pairs)| {
                let diffs: Vec<f64> = pairs.iter().map(|(t, r)| t - r).collect();
                let targets: Vec<f64> = pairs.iter().map(|(t, _)| *t).collect();
                let references: Vec<f64> = pairs.iter().map(|(_, r)| *r).collect();
                ScenarioDiff {
                    scenario,
                    stats: paired_stats(&diffs, &targets, &references),
                }
            })
            .collect();
        out.push(StrategyComparison {
            strategy,
            scenarios,
            overall: paired_stats(&all_diffs, &all_targets, &all_references),
        });
    }
    out
}

/// 复核结果：分析完成度、缺项/无效项、窗口数、cases 行数与指纹存在性。
pub fn verification_checks(data: &ExperimentData) -> Vec<VerificationCheck> {
    let analysis = data.analysis.as_ref();
    let complete = analysis
        .and_then(|value| value.get("complete"))
        .and_then(Value::as_bool);
    let expected = analysis
        .and_then(|value| value.get("expected"))
        .and_then(Value::as_u64);
    let present = analysis
        .and_then(|value| value.get("present"))
        .and_then(Value::as_u64);
    let missing = analysis
        .and_then(|value| value.get("missing"))
        .and_then(Value::as_array)
        .map(Vec::len);
    let invalid = analysis
        .and_then(|value| value.get("invalid"))
        .and_then(Value::as_array)
        .map(Vec::len);
    let windows = analysis
        .and_then(|value| value.get("windows_matched"))
        .and_then(Value::as_u64);
    let hashes = data
        .manifest
        .as_ref()
        .and_then(|value| value.get("hashes"))
        .and_then(Value::as_object)
        .map(|map| !map.is_empty())
        .unwrap_or(false);
    let mut checks = Vec::new();
    checks.push(VerificationCheck {
        name: "analysis.json 完成状态",
        passed: complete == Some(true),
        detail: match analysis {
            None => "缺少 analysis.json".to_string(),
            Some(_) => match complete {
                Some(value) => format!("complete={value}"),
                None => "analysis.json 缺少 complete 布尔字段".to_string(),
            },
        },
    });
    checks.push(VerificationCheck {
        name: "缺项清单",
        passed: missing == Some(0),
        detail: match missing {
            Some(count) => format!("missing={count}"),
            None => "analysis.json 缺少 missing 列表".to_string(),
        },
    });
    checks.push(VerificationCheck {
        name: "无效项清单",
        passed: invalid == Some(0),
        detail: match invalid {
            Some(count) => format!("invalid={count}"),
            None => "analysis.json 缺少 invalid 列表".to_string(),
        },
    });
    let row_count_ok = present
        .map(|present| present as usize == data.rows.len())
        .unwrap_or(false);
    checks.push(VerificationCheck {
        name: "cases.csv 行数与 present 一致",
        passed: row_count_ok,
        detail: format!("cases={} present={}", data.rows.len(), opt_u64_label(present)),
    });
    let windows_ok = match (present, windows) {
        (Some(present), Some(windows)) => windows == present * 114,
        _ => false,
    };
    checks.push(VerificationCheck {
        name: "逐窗匹配数",
        passed: windows_ok,
        detail: format!(
            "windows_matched={} expected={}",
            opt_u64_label(windows),
            opt_u64_label(present.map(|p| p * 114))
        ),
    });
    let expected_ok = match (expected, present) {
        (Some(expected), Some(present)) => expected == present,
        _ => false,
    };
    checks.push(VerificationCheck {
        name: "expected 与 present 一致",
        passed: expected_ok,
        detail: format!(
            "expected={} present={}",
            opt_u64_label(expected),
            opt_u64_label(present)
        ),
    });
    checks.push(VerificationCheck {
        name: "manifest 输入指纹",
        passed: hashes,
        detail: if hashes {
            "manifest.hashes 非空".to_string()
        } else {
            "缺少 manifest.hashes".to_string()
        },
    });
    checks
}

fn verdict_text(stats: &DiffStats) -> String {
    match (stats.ci_low, stats.ci_high) {
        (Some(low), Some(_)) if low > 0.0 => "95% CI 排除 0（目标高于参考）".to_string(),
        (Some(_), Some(high)) if high < 0.0 => "95% CI 排除 0（目标低于参考）".to_string(),
        (Some(_), Some(_)) => "95% CI 包含 0（不判定差异）".to_string(),
        _ => "配对样本不足（n<2，不计算区间）".to_string(),
    }
}

fn format_opt(value: Option<f64>, digits: usize) -> String {
    value
        .map(|v| format!("{v:.digits$}"))
        .unwrap_or_else(|| "—".to_string())
}

/// 复核详情里的整数展示：缺失时写 `—`，不把 Rust `Option` 调试串暴露到界面。
fn opt_u64_label(value: Option<u64>) -> String {
    value
        .map(|v| v.to_string())
        .unwrap_or_else(|| "—".to_string())
}

/// 组装导出 JSON（输入指纹、指标口径、复核结果、配对统计）。
pub fn build_report(
    data: &ExperimentData,
    metric: &str,
    reference: &str,
) -> Value {
    let def = metric_definition(metric);
    let comparisons = compute_comparisons(data, metric, reference);
    let verification: Vec<Value> = verification_checks(data)
        .into_iter()
        .map(|check| json!({"name": check.name, "passed": check.passed, "detail": check.detail}))
        .collect();
    let fingerprints = json!({
        "source_dir": data.source_dir.display().to_string(),
        "cases_csv_rows": data.rows.len(),
        "cases_csv_columns": data.columns,
        "manifest": data.manifest,
        "analysis": data.analysis,
    });
    let strategies_json: Vec<Value> = comparisons
        .iter()
        .map(|comparison| {
            json!({
                "strategy": comparison.strategy,
                "overall": diff_json(&comparison.overall),
                "scenarios": comparison.scenarios.iter().map(|row| json!({
                    "scenario": row.scenario,
                    "n": row.stats.n,
                    "target_mean": row.stats.target_mean,
                    "reference_mean": row.stats.reference_mean,
                    "mean_diff": row.stats.mean_diff,
                    "ci_low": row.stats.ci_low,
                    "ci_high": row.stats.ci_high,
                    "verdict": verdict_text(&row.stats),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "schema_version": 1,
        "generator": "liikesim-gui compare",
        "input_fingerprints": fingerprints,
        "metric": {
            "id": def.id,
            "requested_id": metric,
            "label": def.label,
            "direction": def.direction,
            "definition": def.definition,
        },
        "reference_strategy": reference,
        "strategies": strategies_json,
        "verification": verification,
    })
}

fn diff_json(stats: &DiffStats) -> Value {
    json!({
        "n": stats.n,
        "target_mean": stats.target_mean,
        "reference_mean": stats.reference_mean,
        "mean_diff": stats.mean_diff,
        "ci_low": stats.ci_low,
        "ci_high": stats.ci_high,
        "verdict": verdict_text(stats),
    })
}

/// 渲染 Markdown 报告（与 JSON 同源）。
pub fn render_report_markdown(report: &Value) -> String {
    let metric = &report["metric"];
    let fingerprints = &report["input_fingerprints"];
    let mut out = String::new();
    out.push_str("# 实验对比分析报告\n\n");
    out.push_str(&format!(
        "- 指标：`{}`（{}）\n- 口径：{}\n- 参考策略：`{}`\n- 来源：`{}`\n",
        metric["id"].as_str().unwrap_or(""),
        metric["direction"].as_str().unwrap_or(""),
        metric["definition"].as_str().unwrap_or(""),
        report["reference_strategy"].as_str().unwrap_or(""),
        fingerprints["source_dir"].as_str().unwrap_or("")
    ));
    out.push_str("\n## 复核结果\n\n| 检查 | 结果 | 详情 |\n|---|---|---|\n");
    for check in report["verification"].as_array().into_iter().flatten() {
        out.push_str(&format!(
            "| {} | {} | {} |\n",
            check["name"].as_str().unwrap_or(""),
            if check["passed"].as_bool() == Some(true) { "PASS" } else { "FAIL" },
            check["detail"].as_str().unwrap_or("")
        ));
    }
    out.push_str("\n## 输入指纹与归档元数据\n\n```json\n");
    out.push_str(&serde_json::to_string_pretty(fingerprints).unwrap_or_default());
    out.push_str("\n```\n");
    out.push_str("\n## 逐场配对差值与 95% 置信区间\n\n");
    for comparison in report["strategies"].as_array().into_iter().flatten() {
        let strategy = comparison["strategy"].as_str().unwrap_or("");
        out.push_str(&format!("### 目标策略 `{strategy}` 相对参考\n\n"));
        out.push_str(&format!(
            "总体：n={}，目标均值 {}，参考均值 {}，配对均值差 {}，95% CI [{}, {}] — {}\n\n",
            comparison["overall"]["n"].as_u64().unwrap_or(0),
            format_opt(comparison["overall"]["target_mean"].as_f64(), 4),
            format_opt(comparison["overall"]["reference_mean"].as_f64(), 4),
            format_opt(comparison["overall"]["mean_diff"].as_f64(), 4),
            format_opt(comparison["overall"]["ci_low"].as_f64(), 4),
            format_opt(comparison["overall"]["ci_high"].as_f64(), 4),
            comparison["overall"]["verdict"].as_str().unwrap_or("")
        ));
        out.push_str("| 场景 | 配对数 | 目标均值 | 参考均值 | 配对均值差 | 95% CI 下界 | 95% CI 上界 | 判定 |\n|---|---:|---:|---:|---:|---:|---:|---|\n");
        for row in comparison["scenarios"].as_array().into_iter().flatten() {
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} | {} | {} |\n",
                row["scenario"].as_str().unwrap_or(""),
                row["n"].as_u64().unwrap_or(0),
                format_opt(row["target_mean"].as_f64(), 4),
                format_opt(row["reference_mean"].as_f64(), 4),
                format_opt(row["mean_diff"].as_f64(), 4),
                format_opt(row["ci_low"].as_f64(), 4),
                format_opt(row["ci_high"].as_f64(), 4),
                row["verdict"].as_str().unwrap_or("")
            ));
        }
        out.push('\n');
    }
    out
}

/// 导出 `comparison.json` 与 `comparison.md` 到指定目录。
pub fn write_report(dir: &Path, report: &Value) -> Result<(PathBuf, PathBuf), String> {
    fs::create_dir_all(dir).map_err(|error| format!("创建报告目录 {} 失败：{error}", dir.display()))?;
    let json_path = dir.join("comparison.json");
    let md_path = dir.join("comparison.md");
    let json_text = serde_json::to_string_pretty(report)
        .map_err(|error| format!("序列化对比报告失败：{error}"))?;
    fs::write(&json_path, format!("{json_text}\n"))
        .map_err(|error| format!("写入 {} 失败：{error}", json_path.display()))?;
    fs::write(&md_path, render_report_markdown(report))
        .map_err(|error| format!("写入 {} 失败：{error}", md_path.display()))?;
    Ok((json_path, md_path))
}

/// 对比分析与报告浮窗状态。
#[derive(Debug, Clone)]
pub struct ComparePanel {
    pub visible: bool,
    pub path: String,
    pub export_dir: String,
    /// 上次加载时自动填入的导出目录；仅当用户未改过它时才随新实验切换。
    default_export_dir: Option<String>,
    data: Option<ExperimentData>,
    metric: String,
    reference: String,
    error: Option<String>,
    message: Option<String>,
}

impl Default for ComparePanel {
    fn default() -> Self {
        Self {
            visible: false,
            path: String::new(),
            export_dir: String::new(),
            default_export_dir: None,
            data: None,
            metric: "exits".to_string(),
            reference: "108".to_string(),
            error: None,
            message: None,
        }
    }
}

impl ComparePanel {
    /// 载入实验输出目录并选择默认参考/指标（优先 108 km/h 与 exits）。
    pub fn load_path(&mut self, path: &Path) -> bool {
        self.path = path.display().to_string();
        match load_experiment(path) {
            Ok(data) => {
                let all_strategies = strategies(&data);
                if !all_strategies.iter().any(|value| value == &self.reference) {
                    self.reference = all_strategies
                        .iter()
                        .find(|value| value.parse::<f64>().ok() == Some(108.0))
                        .cloned()
                        .or_else(|| all_strategies.first().cloned())
                        .unwrap_or_default();
                }
                let metrics = available_metrics(&data);
                if !metrics.iter().any(|value| value == &self.metric) {
                    self.metric = metrics
                        .iter()
                        .find(|value| value.as_str() == "exits")
                        .cloned()
                        .or_else(|| metrics.first().cloned())
                        .unwrap_or_default();
                }
                let default_export = data.source_dir.join("comparison-report").display().to_string();
                let export_is_auto = self.export_dir.trim().is_empty()
                    || self.default_export_dir.as_deref() == Some(self.export_dir.trim());
                if export_is_auto {
                    self.export_dir = default_export.clone();
                }
                self.default_export_dir = Some(default_export);
                self.data = Some(data);
                self.error = None;
                self.message = None;
                true
            }
            Err(error) => {
                self.data = None;
                self.error = Some(error);
                self.message = None;
                false
            }
        }
    }

    pub fn export(&mut self) -> bool {
        let Some(data) = self.data.as_ref() else {
            self.error = Some("尚未加载实验输出目录".to_string());
            return false;
        };
        let export = self.export_dir.trim();
        if export.is_empty() {
            self.error = Some("请填写报告导出目录".to_string());
            return false;
        }
        let report = build_report(data, &self.metric, &self.reference);
        match write_report(Path::new(export), &report) {
            Ok((json, md)) => {
                self.error = None;
                self.message = Some(format!(
                    "已导出：{} 和 {}",
                    json.display(),
                    md.display()
                ));
                true
            }
            Err(error) => {
                self.error = Some(error);
                self.message = None;
                false
            }
        }
    }

    pub fn window_ui(&mut self, ctx: &egui::Context) {
        if !self.visible {
            return;
        }
        let mut open = self.visible;
        egui::Window::new("对比分析与报告")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([1080.0, 760.0])
            .show(ctx, |ui| self.ui(ui));
        self.visible = open;
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        let mut load_clicked = false;
        let mut export_clicked = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("实验输出目录");
            ui.add(
                egui::TextEdit::singleline(&mut self.path)
                    .desired_width(340.0)
                    .hint_text("含 cases.csv/manifest.json/analysis.json 的 data 或 attempt 目录"),
            );
            if ui.button("加载").clicked() {
                load_clicked = true;
            }
            ui.label("导出目录");
            ui.add(
                egui::TextEdit::singleline(&mut self.export_dir)
                    .desired_width(260.0)
                    .hint_text("comparison.json / comparison.md"),
            );
            if ui.button("导出报告").clicked() {
                export_clicked = true;
            }
        });
        if load_clicked {
            let path = PathBuf::from(self.path.trim());
            self.load_path(&path);
        }
        if export_clicked {
            self.export();
        }
        if let Some(error) = &self.error {
            ui.colored_label(Color32::from_rgb(255, 110, 110), error);
        }
        if let Some(message) = &self.message {
            ui.colored_label(Color32::from_rgb(130, 210, 140), message);
        }
        let Some(data) = self.data.as_ref() else {
            ui.label("请选择 highM 实验输出目录（attempt-*/data 或 data 目录，需含 cases.csv）。");
            return;
        };
        ui.separator();
        let experiment_id = data
            .manifest
            .as_ref()
            .and_then(|value| value.get("experiment_id"))
            .and_then(Value::as_str)
            .unwrap_or("—");
        ui.label(format!(
            "实验 {} · cases {} 行 · 列 {} · 来源 {}",
            experiment_id,
            data.rows.len(),
            data.columns.len(),
            data.source_dir.display()
        ));
        let checks = verification_checks(data);
        ui.horizontal_wrapped(|ui| {
            ui.strong("复核结果");
            for check in &checks {
                let color = if check.passed {
                    Color32::from_rgb(130, 210, 140)
                } else {
                    Color32::from_rgb(255, 110, 110)
                };
                ui.colored_label(
                    color,
                    format!(
                        "{} {}（{}）",
                        if check.passed { "通过" } else { "未通过" },
                        check.name,
                        check.detail
                    ),
                );
            }
        });
        let metrics = available_metrics(data);
        let all_strategies = strategies(data);
        ui.horizontal_wrapped(|ui| {
            ui.label("指标");
            let metric_def = metric_definition(&self.metric);
            egui::ComboBox::from_id_salt("compare_metric")
                .selected_text(format!("{}（{}）", metric_def.label, self.metric))
                .show_ui(ui, |ui| {
                    for metric in &metrics {
                        let def = metric_definition(metric);
                        ui.selectable_value(
                            &mut self.metric,
                            metric.clone(),
                            format!("{}（{}）", def.label, metric),
                        );
                    }
                });
            ui.small(format!(
                "{}；{}",
                metric_def.direction, metric_def.definition
            ));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("参考策略");
            egui::ComboBox::from_id_salt("compare_reference")
                .selected_text(self.reference.clone())
                .show_ui(ui, |ui| {
                    for strategy in &all_strategies {
                        ui.selectable_value(&mut self.reference, strategy.clone(), strategy);
                    }
                });
            ui.small("按场景/种子/重复配对；95% t 区间仅作描述性核对，不替代预注册判定");
        });
        ui.separator();
        let comparisons = compute_comparisons(data, &self.metric, &self.reference);
        if comparisons.is_empty() {
            ui.label("没有可比较的其他策略（或参考策略无匹配行）。");
            return;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for comparison in &comparisons {
                ui.strong(format!(
                    "目标 {} · 总体 n={} · 均值差 {} · 95% CI [{}, {}] · {}",
                    comparison.strategy,
                    comparison.overall.n,
                    format_opt(comparison.overall.mean_diff, 4),
                    format_opt(comparison.overall.ci_low, 4),
                    format_opt(comparison.overall.ci_high, 4),
                    verdict_text(&comparison.overall)
                ));
                egui::Grid::new(format!("compare_grid_{}", comparison.strategy))
                    .num_columns(8)
                    .striped(true)
                    .show(ui, |ui| {
                        for header in [
                            "场景", "配对", "目标均值", "参考均值", "均值差", "CI 下界", "CI 上界", "判定",
                        ] {
                            ui.strong(header);
                        }
                        ui.end_row();
                        for row in &comparison.scenarios {
                            ui.label(&row.scenario);
                            ui.label(row.stats.n.to_string());
                            ui.label(format_opt(row.stats.target_mean, 4));
                            ui.label(format_opt(row.stats.reference_mean, 4));
                            ui.label(format_opt(row.stats.mean_diff, 4));
                            ui.label(format_opt(row.stats.ci_low, 4));
                            ui.label(format_opt(row.stats.ci_high, 4));
                            ui.label(verdict_text(&row.stats));
                            ui.end_row();
                        }
                    });
                ui.separator();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use eframe::egui::vec2;

    use super::*;

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    fn temp_experiment(tag: &str) -> PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "liikesim_gui_compare_{}_{}_{}",
            std::process::id(),
            tag,
            id
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_fixture(dir: &Path) {
        let manifest = json!({
            "schema_version": 1,
            "experiment_id": "exp-compare",
            "expected": 4,
            "hashes": {"exe": "abc123", "net": "def456"},
            "plan": {"demands": [100], "speeds": [60, 108]}
        });
        let analysis = json!({
            "schema_version": 1,
            "experiment_id": "exp-compare",
            "expected": 4,
            "present": 4,
            "missing": [],
            "invalid": [],
            "complete": true,
            "windows_matched": 456
        });
        fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
        fs::write(dir.join("analysis.json"), analysis.to_string()).unwrap();
        let csv = "\u{feff}scenario_id,split,demand_pct,seed,repeat,speed_kmh,exits,trip_s,edge4_s,reward\n\
                   s1,test,100,default,1,108,100,50.0,12.0,-5.0\n\
                   s1,test,100,default,1,60,90,60.0,14.0,-7.0\n\
                   s2,test,100,7,1,108,80,55.0,13.0,-6.0\n\
                   s2,test,100,7,1,60,70,65.0,15.0,-8.0\n";
        fs::write(dir.join("cases.csv"), csv).unwrap();
    }

    #[test]
    fn csv_parser_handles_bom_quotes_and_column_mismatch() {
        let (headers, rows) =
            parse_csv_text("\u{feff}a,b,\"c,d\"\n1,\"x\"\"y\",3\n").expect("解析成功");
        assert_eq!(headers, vec!["a", "b", "c,d"]);
        assert_eq!(rows[0]["b"], "x\"y");
        assert_eq!(rows[0]["c,d"], "3");
        assert!(parse_csv_text("a,b\n1\n").is_err());
        assert!(parse_csv_text("").is_err());
    }

    #[test]
    fn paired_differences_and_ci_use_matched_scenario_seed_rows() {
        let rows = vec![
            ("s1", "default", "108", 100.0),
            ("s1", "default", "60", 90.0),
            ("s2", "default", "108", 80.0),
            ("s2", "default", "60", 70.0),
        ];
        let mut case_rows = Vec::new();
        for (scenario, seed, strategy, exits) in rows {
            let mut metrics = BTreeMap::new();
            metrics.insert("exits".to_string(), exits);
            case_rows.push(CaseRow {
                scenario: scenario.to_string(),
                seed: seed.to_string(),
                repeat: "1".into(),
                strategy: strategy.to_string(),
                metrics,
            });
        }
        let data = ExperimentData {
            source_dir: PathBuf::from("."),
            cases_path: PathBuf::from("cases.csv"),
            columns: vec!["exits".into()],
            rows: case_rows,
            manifest: None,
            analysis: None,
        };
        let comparisons = compute_comparisons(&data, "exits", "108");
        assert_eq!(comparisons.len(), 1);
        let comparison = &comparisons[0];
        assert_eq!(comparison.strategy, "60");
        assert_eq!(comparison.scenarios.len(), 2);
        assert_eq!(comparison.scenarios[0].stats.mean_diff, Some(-10.0));
        assert_eq!(comparison.scenarios[1].stats.mean_diff, Some(-10.0));
        assert_eq!(comparison.overall.n, 2);
        assert_eq!(comparison.overall.mean_diff, Some(-10.0));
        assert_eq!(comparison.overall.ci_low, Some(-10.0), "零方差配对区间退化为点");
        assert_eq!(comparison.overall.ci_high, Some(-10.0));
    }

    #[test]
    fn five_low_noise_pairs_produce_interval_excluding_zero() {
        let mut case_rows = Vec::new();
        let diffs = [-10.0, -11.0, -9.0, -10.0, -10.0];
        for (index, diff) in diffs.into_iter().enumerate() {
            for (strategy, value) in [("108", 100.0), ("90", 100.0 + diff)] {
                let mut metrics = BTreeMap::new();
                metrics.insert("exits".to_string(), value);
                case_rows.push(CaseRow {
                    scenario: format!("s{index}"),
                    seed: "default".into(),
                    repeat: "1".into(),
                    strategy: strategy.into(),
                    metrics,
                });
            }
        }
        let data = ExperimentData {
            source_dir: PathBuf::from("."),
            cases_path: PathBuf::from("cases.csv"),
            columns: vec!["exits".into()],
            rows: case_rows,
            manifest: None,
            analysis: None,
        };
        let result = &compute_comparisons(&data, "exits", "108")[0];
        assert_eq!(result.overall.n, 5);
        let low = result.overall.ci_low.unwrap();
        let high = result.overall.ci_high.unwrap();
        assert!(low < -10.0 && high > -10.0 && high < 0.0, "低噪声 3+ 配对区间应排除 0: {low}..{high}");
    }

    #[test]
    fn report_export_contains_fingerprints_metric_definition_and_verification() {
        let dir = temp_experiment("export");
        write_fixture(&dir);
        let data = load_experiment(&dir).expect("加载 fixture");
        let report = build_report(&data, "exits", "108");
        assert_eq!(report["metric"]["id"], "exits");
        assert_eq!(report["input_fingerprints"]["manifest"]["hashes"]["exe"], "abc123");
        assert_eq!(report["strategies"][0]["strategy"], "60");
        assert_eq!(report["strategies"][0]["overall"]["mean_diff"], -10.0);
        let export = dir.join("report");
        let (json_path, md_path) = write_report(&export, &report).expect("导出成功");
        let saved: Value = serde_json::from_str(&fs::read_to_string(&json_path).unwrap()).unwrap();
        assert_eq!(saved["reference_strategy"], "108");
        assert!(saved["verification"].as_array().unwrap().iter().all(|c| c["passed"] == true));
        let md = fs::read_to_string(&md_path).unwrap();
        assert!(md.contains("输入指纹") || md.contains("manifest") || md.contains("abc123"));
        assert!(md.contains("95%") && md.contains("s1") && md.contains("出口数"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn panel_loads_and_renders_headlessly() {
        let dir = temp_experiment("ui");
        write_fixture(&dir);
        let mut panel = ComparePanel::default();
        assert!(panel.load_path(&dir));
        assert_eq!(panel.reference, "108");
        assert_eq!(panel.metric, "exits");
        panel.visible = true;
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 900.0))),
            ..Default::default()
        };
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| panel.window_ui(ui.ctx()));
        });
        assert!(panel.export());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_attempt_data_loads_and_exports_when_present() {
        // `cargo test --manifest-path gui/Cargo.toml` 的 CWD 是 `gui/`，真实归档按 manifest 目录定位。
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("gui crate 位于仓库根下")
            .join("runs/vsl211/t975-default/attempt-1");
        if !root.join("data").join("cases.csv").is_file() {
            return;
        }
        let mut panel = ComparePanel::default();
        assert!(panel.load_path(&root), "{:?}", panel.error);
        let export = temp_experiment("real-export");
        panel.export_dir = export.display().to_string();
        assert!(panel.export());
        let md = fs::read_to_string(export.join("comparison.md")).unwrap();
        assert!(md.contains("95%") && md.contains("manifest"));
        let _ = fs::remove_dir_all(&export);
    }

    #[test]
    fn export_dir_follows_new_experiment_until_user_customizes_it() {
        let dir_a = temp_experiment("follow-a");
        let dir_b = temp_experiment("follow-b");
        write_fixture(&dir_a);
        write_fixture(&dir_b);
        let mut panel = ComparePanel::default();
        assert!(panel.load_path(&dir_a));
        let default_a = dir_a.join("comparison-report").display().to_string();
        assert_eq!(panel.export_dir, default_a);
        assert!(panel.load_path(&dir_b));
        let default_b = dir_b.join("comparison-report").display().to_string();
        assert_eq!(panel.export_dir, default_b, "未自定义时切换到新实验应跟随默认导出目录");
        panel.export_dir = "custom-out".into();
        assert!(panel.load_path(&dir_a));
        assert_eq!(panel.export_dir, "custom-out", "用户自定义导出目录不被加载覆盖");
        let _ = fs::remove_dir_all(&dir_a);
        let _ = fs::remove_dir_all(&dir_b);
    }

    #[test]
    fn real_multi_strategy_attempt_pairs_and_checks_cleanly_when_present() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("gui crate 位于仓库根下")
            .join("runs/vsl210/ds17");
        if !root.join("cases.csv").is_file() {
            return;
        }
        let data = load_experiment(&root).expect("加载真实多策略实验输出");
        assert_eq!(data.rows.len(), 4);
        let checks = verification_checks(&data);
        assert!(checks.iter().all(|check| check.passed), "{checks:?}");
        assert!(
            checks.iter().all(|check| !check.detail.contains("Some(")),
            "复核详情不得暴露 Rust Option 调试串：{checks:?}"
        );
        let comparisons = compute_comparisons(&data, "exits", "108");
        assert_eq!(comparisons.len(), 1);
        let comparison = &comparisons[0];
        assert_eq!(comparison.strategy, "90");
        assert_eq!(comparison.overall.n, 2);
        assert_eq!(comparison.overall.mean_diff, Some(-51.0));
    }
}
