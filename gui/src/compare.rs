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

pub const METRICS: [MetricDef; 11] = [
    MetricDef {
        id: "exits",
        label: "出口数",
        direction: "越高越好（描述性）",
        definition: "控制期路段 4 下游出口数（重放观察器 count 之和；研究包为单次运行出口数，辆）",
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
    MetricDef {
        id: "primary_metric",
        label: "研究包主指标",
        direction: "按预注册方向",
        definition: "研究包 metrics_by_run.csv 的 primary_metric（通常为控制区均速，m/s）",
    },
    MetricDef {
        id: "zone_mean_speed_ms",
        label: "控制区均速",
        direction: "按预注册方向",
        definition: "控制区平均速度（m/s，研究包 report.json 口径）",
    },
    MetricDef {
        id: "remaining_end",
        label: "期末剩余辆",
        direction: "越低越好（描述性）",
        definition: "期末尚未完成行程辆数（研究包 remaining_end，辆）",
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
            definition: "归档数值列（未在已知口径表内）",
        })
}

/// 入口可识别的三类归档。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    /// highM 批量实验 `cases.csv`（多策略配对统计）。
    HighM,
    /// 研究包 `metrics_by_run.csv`（单次运行/跨引擎描述性指标）。
    ResearchKit,
    /// 合成矩阵 `manifest.json` + `inventory.json`（正式判定清单）。
    SyntheticMatrix,
}

impl ArchiveFormat {
    pub fn key(self) -> &'static str {
        match self {
            Self::HighM => "highm_cases",
            Self::ResearchKit => "research_metrics_by_run",
            Self::SyntheticMatrix => "synthetic_matrix_verdicts",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::HighM => "highM 实验 cases.csv",
            Self::ResearchKit => "研究包 metrics_by_run.csv",
            Self::SyntheticMatrix => "合成矩阵判定清单",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::HighM => "按场景/种子/重复配对，输出目标相对参考的逐场回顾与 95% t 区间（描述性）",
            Self::ResearchKit => {
                "研究包单次运行指标的描述性配对；正式判定与门禁以归档 report.json / report.md 为准"
            }
            Self::SyntheticMatrix => {
                "只读展示正式判定与逐项检查；不做配对统计，详见归档 REPORT.md / inventory.json"
            }
        }
    }

    /// 该归档是否以「逐场配对差值」为唯一产物。合成矩阵只展示判定清单，没有配对行，
    /// 不能套用「零配对即拒绝导出」的判据。
    pub fn expects_pairing(self) -> bool {
        !matches!(self, Self::SyntheticMatrix)
    }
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

/// 已读取的一组实验输出（按格式解析出的统一行表与原始 JSON）。
#[derive(Debug, Clone)]
pub struct ExperimentData {
    pub source_dir: PathBuf,
    pub cases_path: PathBuf,
    pub format: ArchiveFormat,
    pub columns: Vec<String>,
    pub rows: Vec<CaseRow>,
    pub manifest: Option<Value>,
    pub analysis: Option<Value>,
    pub format_checks: Vec<VerificationCheck>,
    /// 研究包 `rerun=True` 的复现行数：正式矩阵用它重跑同一单元，归档自身的分析会把它们
    /// 排除在单元计数之外。配对时同步排除，否则「同一 (场景, 种子, 重复, 策略) 出现两行」
    /// 会让整份归档判成配对键重复。
    pub excluded_reruns: usize,
    /// 归档自带的正式判定（研究包 `report.json` / 合成矩阵 `manifest.json`）。
    ///
    /// 面板的「复核结果」只查文件一致性与配对可用性，不重算正式判定；把归档自己的 verdict
    /// 单独显示出来，避免「5 项全绿」被读成「仿真结论有效」。
    pub archive_verdict: Option<ArchiveVerdict>,
    /// 解析时实际读到的那份归档文件字节的 SHA-256（研究包/highM 是表文件，合成矩阵是
    /// `manifest.json`）。在加载时取、导出时不再读盘：否则归档被外部追加后，报告会把
    /// 「加载时的行」与「导出时的字节」拼在同一份指纹里。
    pub table_sha256: Option<String>,
}

/// 归档自带的正式判定与需求排除集。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveVerdict {
    /// 正式判定串（`invalid` / `partial` / `supported` / …），原样取自归档。
    pub verdict: String,
    /// 合成矩阵 `manifest.json` 的 `all_ok`。
    pub all_ok: Option<bool>,
    /// 合成矩阵 `manifest.json` 的 `exit_code`。
    pub exit_code: Option<i64>,
    /// 正式有效需求（研究包 `report.json` 的 `D_valid`）。
    pub valid_demands: Vec<String>,
    /// 正式排除需求（研究包 `report.json` 的 `excluded_demands`）。
    pub excluded_demands: Vec<String>,
    /// 判定来源文件名，界面上要说清「这是归档说的，不是本面板算的」。
    pub source: &'static str,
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

fn resolve_archive(input: &Path) -> Result<(PathBuf, ArchiveFormat, PathBuf), String> {
    let roots = [input.to_path_buf(), input.join("data")];
    for base in &roots {
        if base.join("cases.csv").is_file() {
            return Ok((base.clone(), ArchiveFormat::HighM, base.join("cases.csv")));
        }
    }
    for base in &roots {
        if base.join("metrics_by_run.csv").is_file() {
            return Ok((base.clone(), ArchiveFormat::ResearchKit, base.join("metrics_by_run.csv")));
        }
    }
    for base in &roots {
        if base.join("manifest.json").is_file() && base.join("inventory.json").is_file() {
            return Ok((base.clone(), ArchiveFormat::SyntheticMatrix, base.join("manifest.json")));
        }
    }
    Err(format!(
        "{} 无法识别为 highM 实验（cases.csv）、研究包（metrics_by_run.csv）或合成矩阵（manifest.json + inventory.json）",
        input.display()
    ))
}

fn read_optional_json(path: &Path) -> Option<Value> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
}

/// CSV 布尔列的宽松真值判定：研究包用 `True`，历史归档里也见过 `1`/`yes`。
fn truthy_flag(value: &str) -> bool {
    matches!(value.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "y")
}

/// 研究包 `report.json` 的正式判定与需求排除集；没有 `verdict.verdict` 时视为无判定。
fn research_archive_verdict(report: &Value) -> Option<ArchiveVerdict> {
    let verdict = report
        .get("verdict")
        .and_then(|value| value.get("verdict"))
        .and_then(Value::as_str)?
        .to_string();
    let strings = |key: &str| -> Vec<String> {
        report
            .get(key)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let excluded_demands = report
        .get("excluded_demands")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("demand_id").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Some(ArchiveVerdict {
        verdict,
        all_ok: None,
        exit_code: None,
        valid_demands: strings("D_valid"),
        excluded_demands,
        source: "report.json",
    })
}

/// 合成矩阵 `manifest.json` 的正式判定；没有 `overall_verdict` 时视为无判定。
fn synthetic_archive_verdict(manifest: &Value) -> Option<ArchiveVerdict> {
    let verdict = manifest
        .get("overall_verdict")
        .and_then(Value::as_str)?
        .to_string();
    Some(ArchiveVerdict {
        verdict,
        all_ok: manifest.get("all_ok").and_then(Value::as_bool),
        exit_code: manifest.get("exit_code").and_then(Value::as_i64),
        valid_demands: Vec::new(),
        excluded_demands: Vec::new(),
        source: "manifest.json",
    })
}

/// 归档正式判定的展示文案。面板只转述归档自己的结论，并在末尾点明不重算。
fn archive_verdict_text(verdict: &ArchiveVerdict) -> String {
    let mut text = format!("归档正式判定：{}（{}）", verdict.verdict, verdict.source);
    if let Some(all_ok) = verdict.all_ok {
        text.push_str(&format!(" · all_ok={all_ok}"));
    }
    if let Some(code) = verdict.exit_code {
        text.push_str(&format!(" · exit_code={code}"));
    }
    if verdict.source == "report.json" {
        let demands = |items: &[String]| {
            if items.is_empty() {
                "无".to_string()
            } else {
                items.join("/")
            }
        };
        text.push_str(&format!(" · 有效需求 {}", demands(&verdict.valid_demands)));
        if !verdict.excluded_demands.is_empty() {
            text.push_str(&format!(" · 正式排除 {}", verdict.excluded_demands.join("/")));
        }
    }
    text.push_str(" · 本面板不重算正式判定");
    text
}

/// 归档判定 → 颜色。词表取自生产端而不是猜：研究包 `analysis.py` 出
/// `invalid`/`conflict`/`supported`/`partial`/`inconclusive`，合成矩阵 `evidence.py` 出
/// `invalid`/`not_supported`/`inconclusive`/`supported`（smoke 另有 `not-run-rust-smoke`）。
/// `conflict`（两引擎结论互相矛盾）与 `not_supported` 必须与 `invalid` 同级显红：
/// 把它们落进绿色就等于把 T-1278 要消除的误读换了个颜色重现。
fn verdict_color(verdict: &str) -> Color32 {
    let lower = verdict.to_ascii_lowercase();
    let any = |keys: &[&str]| keys.iter().any(|key| lower.contains(key));
    if any(&["invalid", "conflict", "not_supported", "fail"]) {
        Color32::from_rgb(255, 110, 110)
    } else if any(&["partial", "inconclusive", "not_comparable", "not-run", "smoke"]) {
        Color32::from_rgb(255, 200, 90)
    } else if any(&["supported", "ok"]) {
        Color32::from_rgb(130, 210, 140)
    } else {
        // 词表外的判定按「未识别」处理，不用成功绿兜底。
        Color32::from_rgb(255, 200, 90)
    }
}

/// 合成矩阵 Profile 判定列的颜色，与上方「归档正式判定」共用同一套词表。
/// 缺字段的 `—` 不是判定，返回 `None` 让调用方保持默认文本色，
/// 不落进 `verdict_color` 的词表外兜底（黄色）。
fn profile_verdict_color(verdict: &str) -> Option<Color32> {
    (verdict != "—").then(|| verdict_color(verdict))
}

fn checks_from(items: Vec<(&'static str, bool, String)>) -> Vec<VerificationCheck> {
    items
        .into_iter()
        .map(|(name, passed, detail)| VerificationCheck {
            name,
            passed,
            detail,
        })
        .collect()
}

fn load_research_data(
    base: &Path,
    table_path: &Path,
) -> Result<ExperimentData, String> {
    let bytes = fs::read(table_path)
        .map_err(|error| format!("读取 {} 失败：{error}", table_path.display()))?;
    // 在解析的同一份字节上取指纹：导出时再从磁盘读会把「加载时的数据」与「导出时的字节」
    // 拼进同一份报告（归档可能已被外部追加），指纹就绑错了版本。
    let table_sha256 = Some(crate::scenario::sha256_hex(&bytes));
    let text = String::from_utf8(bytes)
        .map_err(|error| format!("读取 {} 失败：{error}", table_path.display()))?;
    let (columns, raw_rows) = parse_csv_text(&text)?;
    let required = [
        "run_id",
        "engine",
        "demand_id",
        "arm_id",
        "seed",
        "repeat",
        "status",
        "primary_metric",
    ];
    let missing_columns: Vec<&str> = required
        .iter()
        .copied()
        .filter(|key| !columns.iter().any(|column| column == key))
        .collect();
    if !missing_columns.is_empty() {
        return Err(format!(
            "metrics_by_run.csv 缺少必需列：{}",
            missing_columns.join(", ")
        ));
    }
    let mut rows = Vec::with_capacity(raw_rows.len());
    let mut statuses = Vec::with_capacity(raw_rows.len());
    let mut keys: BTreeMap<(String, String, String, String), usize> = BTreeMap::new();
    let mut excluded_reruns = 0usize;
    for (index, raw) in raw_rows.iter().enumerate() {
        let get = |key: &str| {
            raw.get(key)
                .map(String::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        if truthy_flag(&get("rerun")) {
            excluded_reruns += 1;
            continue;
        }
        let scenario = get("demand_id");
        if scenario.is_empty() {
            return Err(format!(
                "metrics_by_run.csv 第 {} 行缺少 demand_id",
                index + 2
            ));
        }
        let strategy = get("arm_id");
        if strategy.is_empty() {
            return Err(format!(
                "metrics_by_run.csv 第 {} 行缺少 arm_id",
                index + 2
            ));
        }
        let seed = if get("seed").is_empty() {
            "default".to_string()
        } else {
            get("seed")
        };
        let repeat = if get("repeat").is_empty() {
            "1".to_string()
        } else {
            get("repeat")
        };
        statuses.push(get("status"));
        *keys
            .entry((scenario.clone(), seed.clone(), repeat.clone(), strategy.clone()))
            .or_insert(0) += 1;
        let mut metrics = BTreeMap::new();
        for column in &columns {
            if matches!(
                column.as_str(),
                "run_id"
                    | "engine"
                    | "demand_id"
                    | "arm_id"
                    | "seed"
                    | "repeat"
                    | "rerun"
                    | "status"
                    | "direction"
                    | "ranking"
                    | "conservation_ok"
                    | "truncated"
            ) {
                continue;
            }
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
    let manifest = read_optional_json(&base.join("manifest.json"));
    let analysis = read_optional_json(&base.join("report.json"));
    let archive_verdict = analysis.as_ref().and_then(research_archive_verdict);
    let duplicates = keys.values().filter(|count| **count > 1).count();
    let valid_count = statuses.iter().filter(|value| value.as_str() == "valid").count();
    let format_checks = checks_from(vec![
        (
            "manifest.json 存在",
            manifest.is_some(),
            if manifest.is_some() {
                "manifest.json 可读".to_string()
            } else {
                "缺少或无法解析 manifest.json".to_string()
            },
        ),
        (
            "report.json 存在",
            analysis.is_some(),
            if analysis.is_some() {
                "report.json 可读（正式判定请以此为准）".to_string()
            } else {
                "缺少或无法解析 report.json".to_string()
            },
        ),
        (
            "非复跑行状态全部 valid",
            !statuses.is_empty() && valid_count == statuses.len(),
            format!(
                "valid={valid_count}/{}（已排除 {excluded_reruns} 条复跑行）",
                statuses.len()
            ),
        ),
        (
            "配对键唯一",
            !keys.is_empty() && duplicates == 0,
            if rows.is_empty() && excluded_reruns > 0 {
                format!(
                    "rows=0（{excluded_reruns} 条复跑行已排除，无首次运行可配对）reruns_excluded={excluded_reruns}"
                )
            } else if rows.is_empty() {
                format!("rows=0（归档只有表头）reruns_excluded={excluded_reruns}")
            } else {
                format!(
                    "duplicate={duplicates} rows={} reruns_excluded={excluded_reruns}",
                    rows.len()
                )
            },
        ),
        (
            "口径",
            true,
            "metrics_by_run.csv 提供描述性指标；单位见指标栏，正式判定见 report.json/report.md".to_string(),
        ),
    ]);
    Ok(ExperimentData {
        source_dir: base.to_path_buf(),
        cases_path: table_path.to_path_buf(),
        format: ArchiveFormat::ResearchKit,
        columns,
        rows,
        manifest,
        analysis,
        format_checks,
        excluded_reruns,
        archive_verdict,
        table_sha256,
    })
}

fn load_synthetic_data(base: &Path) -> Result<ExperimentData, String> {
    let manifest_path = base.join("manifest.json");
    let inventory_path = base.join("inventory.json");
    let manifest = read_optional_json(&manifest_path);
    let analysis = read_optional_json(&inventory_path);
    let archive_verdict = manifest.as_ref().and_then(synthetic_archive_verdict);
    let table_sha256 = fs::read(&manifest_path)
        .ok()
        .map(|bytes| crate::scenario::sha256_hex(&bytes));
    let report_exists = base.join("REPORT.md").is_file();
    let mut verdicts_match = false;
    let mut verdict_detail = "缺少 manifest.json 或 inventory.json".to_string();
    if let (Some(manifest_value), Some(inventory_value)) = (manifest.as_ref(), analysis.as_ref()) {
        let manifest_verdicts = manifest_value
            .get("profile_verdicts")
            .and_then(Value::as_object);
        let inventory_verdicts: BTreeMap<String, String> = inventory_value
            .get("profiles")
            .and_then(Value::as_object)
            .map(|profiles| {
                profiles
                    .iter()
                    .filter_map(|(name, item)| {
                        item.get("formal_verdict")
                            .and_then(Value::as_str)
                            .map(|verdict| (name.clone(), verdict.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(manifest_verdicts) = manifest_verdicts {
            verdicts_match = manifest_verdicts.len() == inventory_verdicts.len()
                && manifest_verdicts.iter().all(|(name, verdict)| {
                    verdict.as_str() == inventory_verdicts.get(name).map(String::as_str)
                });
            verdict_detail = format!(
                "profiles manifest={} inventory={} match={verdicts_match}",
                manifest_verdicts.len(),
                inventory_verdicts.len()
            );
        }
    }
    let format_checks = checks_from(vec![
        (
            "manifest.json 存在",
            manifest.is_some(),
            if manifest.is_some() {
                "manifest.json 可读".to_string()
            } else {
                "缺少或无法解析 manifest.json".to_string()
            },
        ),
        (
            "inventory.json 存在",
            analysis.is_some(),
            if analysis.is_some() {
                "inventory.json 可读".to_string()
            } else {
                "缺少或无法解析 inventory.json".to_string()
            },
        ),
        (
            "判定清单一致",
            verdicts_match,
            verdict_detail,
        ),
        (
            "REPORT.md 存在",
            report_exists,
            if report_exists {
                "可查看 REPORT.md 获取完整判定与复现命令".to_string()
            } else {
                "缺少 REPORT.md".to_string()
            },
        ),
        (
            "口径",
            true,
            "合成矩阵判定清单为正式判定；本面板不重算配对差值，不替代预注册记录".to_string(),
        ),
    ]);
    Ok(ExperimentData {
        source_dir: base.to_path_buf(),
        cases_path: manifest_path,
        format: ArchiveFormat::SyntheticMatrix,
        columns: Vec::new(),
        rows: Vec::new(),
        manifest,
        analysis,
        format_checks,
        excluded_reruns: 0,
        archive_verdict,
        table_sha256,
    })
}

/// 读取并校验实验输出目录（按归档格式解析；未知格式拒绝）。
pub fn load_experiment(input: &Path) -> Result<ExperimentData, String> {
    let (source_dir, format, table_path) = resolve_archive(input)?;
    match format {
        ArchiveFormat::ResearchKit => return load_research_data(&source_dir, &table_path),
        ArchiveFormat::SyntheticMatrix => return load_synthetic_data(&source_dir),
        ArchiveFormat::HighM => {}
    }
    let bytes = fs::read(&table_path)
        .map_err(|error| format!("读取 {} 失败：{error}", table_path.display()))?;
    let table_sha256 = Some(crate::scenario::sha256_hex(&bytes));
    let text = String::from_utf8(bytes)
        .map_err(|error| format!("读取 {} 失败：{error}", table_path.display()))?;
    let (columns, raw_rows) = parse_csv_text(&text)?;
    let mut rows = Vec::with_capacity(raw_rows.len());
    for (index, raw) in raw_rows.iter().enumerate() {
        let get = |key: &str| {
            raw.get(key)
                .map(String::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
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
    let manifest = read_optional_json(&source_dir.join("manifest.json"));
    let analysis = read_optional_json(&source_dir.join("analysis.json"));
    Ok(ExperimentData {
        source_dir,
        cases_path: table_path,
        format: ArchiveFormat::HighM,
        columns,
        rows,
        manifest,
        analysis,
        format_checks: Vec::new(),
        excluded_reruns: 0,
        // highM 的 `cases.csv` / `analysis.json` 不带正式判定串，面板不臆造一个。
        archive_verdict: None,
        table_sha256,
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
    crate::stats::t_critical_95(df)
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

/// 每个 (策略, 场景, 种子, 重复) 只能出现一行；重复记录拒绝参与配对统计。
/// 配对键诊断。零行与同键多行都会关闭配对统计，但成因不同：只按 `false` 出「配对键重复」
/// 会把「归档只有表头」误报成重复写入（真窗口走查 W4）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PairingHealth {
    Unique,
    Duplicate,
    NoRows,
}

fn pairing_health(data: &ExperimentData) -> PairingHealth {
    if data.rows.is_empty() {
        return PairingHealth::NoRows;
    }
    let mut seen: BTreeSet<(String, String, String, String)> = BTreeSet::new();
    for row in &data.rows {
        let (scenario, seed, repeat) = row.pair_key();
        if !seen.insert((row.strategy.clone(), scenario, seed, repeat)) {
            return PairingHealth::Duplicate;
        }
    }
    PairingHealth::Unique
}

fn pairing_keys_unique(data: &ExperimentData) -> bool {
    pairing_health(data) == PairingHealth::Unique
}

/// 零配对成因的单一措辞来源：面板红字与导出拒绝理由都取这里，避免同一句文案分叉
/// （走查 W4 之前面板、导出、复核行各写一份，改一处漏两处）。
///
/// `excluded_reruns` 只影响 `NoRows`：研究包先丢 `rerun=True` 行，剩下的行数为零可能是
/// 「只有表头」，也可能是「数据行全是复跑行」，不能一律说成文件被截断。
fn pairing_blocked_reason(health: PairingHealth, excluded_reruns: usize) -> String {
    match health {
        PairingHealth::Duplicate => {
            "配对键重复：同一（场景, 种子, 重复, 策略）出现多行，已停止全部配对统计。请先排除重复行（同臂多引擎或重复写入）或换归档。"
                .to_string()
        }
        PairingHealth::NoRows if excluded_reruns > 0 => format!(
            "归档没有可配对的记录：已排除 {excluded_reruns} 条 rerun=True 复跑行，没有剩余首次运行可参与配对。"
        ),
        PairingHealth::NoRows => {
            "归档没有可配对的记录：CSV 只有表头（0 数据行），先确认归档里的 cases.csv / metrics_by_run.csv 是否被截断。"
                .to_string()
        }
        PairingHealth::Unique => {
            "没有可比较的配对结果：参考策略在该指标上没有可配对行，换参考策略或换指标。".to_string()
        }
    }
}

/// 面板零配对分支要显示的提示：`None` 表示键唯一、只是没有可比较的策略，走普通文案。
/// 抽成纯函数是为了让「零行/重复键/无匹配」三条分支都能被断言，不必渲染 egui。
fn panel_blocked_notice(data: &ExperimentData) -> Option<String> {
    match pairing_health(data) {
        PairingHealth::Unique => None,
        health => Some(pairing_blocked_reason(health, data.excluded_reruns)),
    }
}

/// 计算目标策略相对参考策略的逐场与总体配对结果（按场景/种子/重复配对）。
pub fn compute_comparisons(
    data: &ExperimentData,
    metric: &str,
    reference: &str,
) -> Vec<StrategyComparison> {
    if !pairing_keys_unique(data) {
        return Vec::new();
    }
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
    if data.format != ArchiveFormat::HighM {
        return data.format_checks.clone();
    }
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
    checks.push(VerificationCheck {
        name: "配对键唯一",
        passed: pairing_keys_unique(data),
        detail: format!("rows={} 配对键=策略/场景/种子/重复", data.rows.len()),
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
        "cases_csv": data.cases_path.display().to_string(),
        // 报告必须能绑定到具体归档字节：只写路径与行数时，改一次 CSV 再导出，
        // 两份报告的指纹没有差别。哈希取自加载时解析的那份字节，不在导出时重读。
        "cases_csv_sha256": data.table_sha256,
        "archive_format": data.format.key(),
        "archive_format_label": data.format.label(),
        "cases_csv_rows": data.rows.len() + data.excluded_reruns,
        "pairing_rows": data.rows.len(),
        "cases_csv_columns": data.columns,
        "excluded_reruns": data.excluded_reruns,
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
    let archive_verdict = data.archive_verdict.as_ref().map(|verdict| {
        json!({
            "verdict": verdict.verdict,
            "source": verdict.source,
            "all_ok": verdict.all_ok,
            "exit_code": verdict.exit_code,
            "valid_demands": verdict.valid_demands,
            "excluded_demands": verdict.excluded_demands,
            "recomputed_by_panel": false,
        })
    });
    json!({
        "schema_version": 1,
        "generator": "liikesim-gui compare",
        "archive_format": data.format.key(),
        "archive_format_label": data.format.label(),
        "archive_verdict": archive_verdict,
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
        "- 归档格式：{}（`{}`）\n- 指标：`{}`（{}）\n- 口径：{}\n- 参考策略：`{}`\n- 来源：`{}`\n",
        report["archive_format_label"].as_str().unwrap_or(""),
        report["archive_format"].as_str().unwrap_or(""),
        metric["id"].as_str().unwrap_or(""),
        metric["direction"].as_str().unwrap_or(""),
        metric["definition"].as_str().unwrap_or(""),
        report["reference_strategy"].as_str().unwrap_or(""),
        fingerprints["source_dir"].as_str().unwrap_or("")
    ));
    out.push_str("\n## 复核结果\n\n");
    // 面板的检查只查文件一致性；归档自己的正式判定单列，避免「全 PASS」被读成结论有效。
    if let Some(verdict) = report["archive_verdict"].as_object() {
        out.push_str(&format!(
            "归档正式判定：**{}**（{}，由归档给出，本报告不重算）\n\n",
            verdict["verdict"].as_str().unwrap_or("—"),
            verdict["source"].as_str().unwrap_or("—")
        ));
        if let Some(demands) = verdict["excluded_demands"].as_array() {
            if !demands.is_empty() {
                let names: Vec<&str> = demands.iter().filter_map(Value::as_str).collect();
                out.push_str(&format!("正式排除需求：{}\n\n", names.join(" / ")));
            }
        }
    }
    out.push_str("| 检查 | 结果 | 详情 |\n|---|---|---|\n");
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
        // 导出空 `strategies` 却显示「已导出」会被读成对比成立。两类情形必须拦住：
        // 配对键重复（整份归档不可比），以及「有多个策略却一条配对都算不出」（参考策略在该
        // 指标上没有行，`paired_stats` 只会得到 n=0 的空条目）。只有单臂归档不在此列：
        // 它本来就没有可对比对象，导出的是输入指纹记录而非对比结论。
        if data.format.expects_pairing() {
            let strategies: BTreeSet<&str> =
                data.rows.iter().map(|row| row.strategy.as_str()).collect();
            let empty_pairs = || {
                let comparisons = compute_comparisons(data, &self.metric, &self.reference);
                comparisons.is_empty() || comparisons.iter().all(|c| c.overall.n == 0)
            };
            let health = pairing_health(data);
            let blocked = health != PairingHealth::Unique
                || (strategies.len() >= 2 && empty_pairs());
            if blocked {
                self.error = Some(format!(
                    "{} 本次未导出",
                    pairing_blocked_reason(health, data.excluded_reruns)
                ));
                self.message = None;
                return false;
            }
        }
        let report = build_report(data, &self.metric, &self.reference);
        let has_pairs = data.format.expects_pairing()
            && !compute_comparisons(data, &self.metric, &self.reference).is_empty();
        match write_report(Path::new(export), &report) {
            Ok((json, md)) => {
                self.error = None;
                self.message = Some(if has_pairs {
                    format!("已导出：{} 和 {}", json.display(), md.display())
                } else {
                    format!(
                        "已导出输入指纹与指标口径：{} 和 {}（无配对结果：归档只有单一策略）",
                        json.display(),
                        md.display()
                    )
                });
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
                    .hint_text("cases.csv / metrics_by_run.csv / 合成矩阵清单目录"),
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
            ui.label("支持三类归档：highM 实验（cases.csv）、研究包（metrics_by_run.csv）、合成矩阵（manifest.json + inventory.json）。");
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
            "格式：{} · {} · 行 {} · 列 {} · 来源 {}",
            data.format.label(),
            data.format.description(),
            data.rows.len(),
            data.columns.len(),
            data.source_dir.display()
        ));
        ui.small(format!("实验 {} · {}", experiment_id, data.cases_path.display()));
        if data.excluded_reruns > 0 {
            ui.small(format!(
                "已排除 {} 条 rerun=True 复跑记录（配对统计不再计入）",
                data.excluded_reruns
            ));
        }
        if let Some(verdict) = &data.archive_verdict {
            ui.colored_label(verdict_color(&verdict.verdict), archive_verdict_text(verdict));
        }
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
        if data.format == ArchiveFormat::SyntheticMatrix {
            ui.label("合成矩阵判定清单（只读）：正式判定与逐项检查如下，不在此面板重算配对差值。");
            if let Some(profiles) = data
                .analysis
                .as_ref()
                .and_then(|value| value.get("profiles"))
                .and_then(Value::as_object)
            {
                egui::Grid::new("compare_matrix_verdicts")
                    .num_columns(4)
                    .striped(true)
                    .show(ui, |ui| {
                        for header in ["Profile", "判定", "检查通过", "完整性通过"] {
                            ui.strong(header);
                        }
                        ui.end_row();
                        for (name, item) in profiles {
                            let verdict = item
                                .get("formal_verdict")
                                .and_then(Value::as_str)
                                .unwrap_or("—");
                            let summarize = |field: &str| {
                                item.get(field)
                                    .and_then(Value::as_object)
                                    .map(|map| {
                                        let passed = map
                                            .values()
                                            .filter(|value| value.as_bool() == Some(true))
                                            .count();
                                        format!("{passed}/{}", map.len())
                                    })
                                    .unwrap_or_else(|| "—".to_string())
                            };
                            ui.label(name);
                            match profile_verdict_color(verdict) {
                                Some(color) => {
                                    ui.colored_label(color, verdict);
                                }
                                None => {
                                    ui.label(verdict);
                                }
                            }
                            ui.label(summarize("checks"));
                            ui.label(summarize("integrity_checks"));
                            ui.end_row();
                        }
                    });
            }
            ui.label("详见归档 REPORT.md 或 inventory.json 的逐项检查与复现命令。");
            return;
        }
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
            match panel_blocked_notice(data) {
                Some(text) => {
                    ui.colored_label(Color32::from_rgb(255, 110, 110), text);
                }
                None => {
                    ui.label("没有可比较的其他策略（或参考策略无匹配行）。");
                }
            }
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
            format: ArchiveFormat::HighM,
            columns: vec!["exits".into()],
            rows: case_rows,
            manifest: None,
            analysis: None,
            format_checks: Vec::new(),
            excluded_reruns: 0,
            archive_verdict: None,
            table_sha256: None,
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
            format: ArchiveFormat::HighM,
            columns: vec!["exits".into()],
            rows: case_rows,
            manifest: None,
            analysis: None,
            format_checks: Vec::new(),
            excluded_reruns: 0,
            archive_verdict: None,
            table_sha256: None,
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
        // 指纹必须绑定到被对比文件的字节，而不只是路径与行数。
        let expected = crate::scenario::sha256_hex(&fs::read(dir.join("cases.csv")).unwrap());
        assert_eq!(report["input_fingerprints"]["cases_csv_sha256"], expected);
        assert_eq!(expected.len(), 64);
        // 改一次 CSV 再导出，指纹必须变。
        let patched = fs::read_to_string(dir.join("cases.csv")).unwrap() + "s3,test,100,default,1,108,1,1.0,1.0,0.0\n";
        fs::write(dir.join("cases.csv"), patched).unwrap();
        // 未重新加载时，指纹必须仍是加载时那份字节的——否则报告会把「加载时的行」与
        // 「导出时的字节」拼在同一份指纹里。
        let stale = build_report(&data, "exits", "108");
        assert_eq!(
            stale["input_fingerprints"]["cases_csv_sha256"],
            report["input_fingerprints"]["cases_csv_sha256"],
            "指纹绑定解析时的字节，不在导出时重读磁盘"
        );
        let reloaded = load_experiment(&dir).expect("重新加载");
        let changed = build_report(&reloaded, "exits", "108");
        assert_ne!(
            changed["input_fingerprints"]["cases_csv_sha256"],
            report["input_fingerprints"]["cases_csv_sha256"],
            "内容变化后指纹必须不同"
        );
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

    /// 研究包 `rerun=True` 的复现行必须排除在配对之外：正式矩阵用它重跑同一单元，
    /// 若计入就与首次运行同键，整份归档会被判成配对键重复（v4 正式矩阵即此情形）。
    ///
    /// 判据可失败性：删掉 `truthy_flag` 分支 ⇒ `excluded_reruns` 为 0、`rows` 为 3、
    /// `pairing_keys_unique` 为 false ⇒ 三条断言同时红。
    #[test]
    fn research_rerun_rows_are_excluded_from_pairing() {
        let dir = temp_experiment("rerun");
        write_research_fixture(&dir, true);
        let data = load_experiment(&dir).expect("加载研究包");
        assert_eq!(data.format, ArchiveFormat::ResearchKit);
        assert_eq!(data.excluded_reruns, 1);
        assert_eq!(data.rows.len(), 2, "复跑行不应进入配对行表");
        assert!(pairing_keys_unique(&data), "排除复跑行后配对键唯一");
        let comparisons = compute_comparisons(&data, "zone_mean_speed_ms", "fixed-108");
        assert_eq!(comparisons.len(), 1);
        assert_eq!(comparisons[0].overall.n, 1);
        assert_eq!(comparisons[0].overall.mean_diff, Some(-5.0));
        let _ = fs::remove_dir_all(&dir);
    }

    /// 逐场配对格式在零配对时拒绝导出：否则会写出空 `strategies` 的报告并显示「已导出」。
    /// 真实 v4 正式矩阵归档：修复前因 1 条 `-repro` 复跑行导致配对键重复，整份归档零结果。
    /// 本地无 `runs/` 时跳过（worktree / CI 无本地产物）。
    #[test]
    fn real_formal_matrix_archive_pairs_after_rerun_exclusion_when_present() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("gui crate 位于仓库根下")
            .join("runs/v040_formal_v4");
        if !root.join("metrics_by_run.csv").is_file() {
            return;
        }
        let data = load_experiment(&root).expect("识别研究包归档");
        assert_eq!(data.format, ArchiveFormat::ResearchKit);
        assert_eq!(data.excluded_reruns, 1, "v4 正式矩阵恰有 1 条 G7 复跑行");
        assert!(pairing_keys_unique(&data), "排除复跑行后配对键唯一");
        let comparisons = compute_comparisons(&data, "zone_mean_speed_ms", "fixed-108");
        assert!(!comparisons.is_empty(), "正式归档应能算出各档限速的配对差");
    }

    #[test]
    fn pairing_health_separates_empty_archive_from_duplicate_keys() {
        let row = |strategy: &str| {
            let mut metrics = BTreeMap::new();
            metrics.insert("exits".to_string(), 100.0);
            CaseRow {
                scenario: "s1".into(),
                seed: "default".into(),
                repeat: "1".into(),
                strategy: strategy.into(),
                metrics,
            }
        };
        let make = |rows: Vec<CaseRow>| ExperimentData {
            source_dir: PathBuf::from("."),
            cases_path: PathBuf::from("cases.csv"),
            format: ArchiveFormat::HighM,
            columns: vec!["exits".into()],
            rows,
            manifest: None,
            analysis: None,
            format_checks: Vec::new(),
            excluded_reruns: 0,
            archive_verdict: None,
            table_sha256: None,
        };

        assert_eq!(pairing_health(&make(Vec::new())), PairingHealth::NoRows);
        assert_eq!(
            pairing_health(&make(vec![row("108"), row("60")])),
            PairingHealth::Unique
        );
        assert_eq!(
            pairing_health(&make(vec![row("60"), row("60")])),
            PairingHealth::Duplicate
        );
        // 三种成因各走各的措辞，面板分支（None = 普通文案）也必须能被断言。
        let empty = make(Vec::new());
        assert_eq!(
            panel_blocked_notice(&empty),
            Some(pairing_blocked_reason(PairingHealth::NoRows, 0))
        );
        assert!(panel_blocked_notice(&empty).unwrap().contains("只有表头"));
        assert!(!panel_blocked_notice(&empty).unwrap().contains("配对键重复"));
        let dup = make(vec![row("60"), row("60")]);
        assert!(panel_blocked_notice(&dup).unwrap().contains("配对键重复"));
        let unique = make(vec![row("108"), row("60")]);
        assert_eq!(
            panel_blocked_notice(&unique),
            None,
            "键唯一时面板不报阻断，改走「没有可比较的其他策略」"
        );
        // 全复跑归档（rows 为 0 但排除过 rerun 行）不能说成「CSV 只有表头」。
        let mut rerun_only = make(Vec::new());
        rerun_only.excluded_reruns = 3;
        let text = panel_blocked_notice(&rerun_only).unwrap();
        assert!(text.contains("3 条 rerun=True"), "{text}");
        assert!(!text.contains("只有表头"), "{text}");
    }

    #[test]
    fn header_only_and_rerun_only_research_archives_get_distinct_notices() {
        // W4 的真实复现路径：研究包 `metrics_by_run.csv` 只有表头（不是 cases.csv）。
        let header_only = temp_experiment("research-header-only");
        fs::create_dir_all(header_only.join("data")).unwrap();
        fs::write(
            header_only.join("data/metrics_by_run.csv"),
            "run_id,engine,demand_id,arm_id,seed,repeat,rerun,status,primary_metric,zone_mean_speed_ms\n",
        )
        .unwrap();
        let data = load_experiment(&header_only).expect("识别只有表头的研究包");
        assert_eq!(data.format, ArchiveFormat::ResearchKit);
        assert!(!pairing_keys_unique(&data));
        let notice = panel_blocked_notice(&data).expect("零行归档必须报阻断");
        assert!(notice.contains("只有表头"), "{notice}");
        assert!(!notice.contains("配对键重复"), "{notice}");
        // 复核结果那一行也要跟着改口径，不能继续打印 `duplicate=0 rows=0`。
        let checks = verification_checks(&data);
        let pairing_check = checks
            .iter()
            .find(|check| check.name == "配对键唯一")
            .expect("复核结果应含配对键行");
        assert!(!pairing_check.passed);
        assert!(
            pairing_check.detail.contains("只有表头"),
            "零行归档的复核详情应点明表头：{}",
            pairing_check.detail
        );
        let mut panel = ComparePanel::default();
        assert!(panel.load_path(&header_only));
        panel.export_dir = header_only.join("report").display().to_string();
        assert!(!panel.export());
        let error = panel.error.clone().unwrap_or_default();
        assert!(error.contains("只有表头"), "{error}");
        let _ = fs::remove_dir_all(&header_only);

        // 数据行全是 rerun=True：排除后行数为 0，但成因是复跑行而不是文件被截断。
        let rerun_only = temp_experiment("research-rerun-only");
        fs::create_dir_all(rerun_only.join("data")).unwrap();
        fs::write(
            rerun_only.join("data/metrics_by_run.csv"),
            "run_id,engine,demand_id,arm_id,seed,repeat,rerun,status,primary_metric,zone_mean_speed_ms\n\
             rust-a-repro,rust,d_low,fixed-108,default,,True,valid,25.0,25.0\n\
             rust-b-repro,rust,d_low,fixed-90,default,,True,valid,20.0,20.0\n",
        )
        .unwrap();
        let data = load_experiment(&rerun_only).expect("识别全复跑研究包");
        assert_eq!(data.excluded_reruns, 2);
        assert!(data.rows.is_empty());
        let notice = panel_blocked_notice(&data).expect("全复跑归档必须报阻断");
        assert!(notice.contains("2 条 rerun=True"), "{notice}");
        assert!(!notice.contains("只有表头"), "{notice}");
        // 复核结果行同样不能把「全是复跑行」说成表头。
        let checks = verification_checks(&data);
        let pairing_check = checks
            .iter()
            .find(|check| check.name == "配对键唯一")
            .expect("复核结果应含配对键行");
        assert!(
            pairing_check.detail.contains("复跑行已排除")
                && !pairing_check.detail.contains("只有表头"),
            "全复跑归档的复核详情应点明复跑行：{}",
            pairing_check.detail
        );
        let _ = fs::remove_dir_all(&rerun_only);
    }

    #[test]
    fn export_refuses_empty_pairing_but_allows_verdict_only_archives() {
        // 只有表头的空归档：0 配对行，同样不得导出。
        let empty = temp_experiment("empty");
        fs::write(
            empty.join("cases.csv"),
            "scenario_id,split,demand_pct,seed,repeat,speed_kmh,exits\n",
        )
        .unwrap();
        let mut panel = ComparePanel::default();
        assert!(panel.load_path(&empty));
        panel.export_dir = empty.join("report").display().to_string();
        assert!(!panel.export(), "只有表头的归档不得导出");
        // 零行与重复键的成因不同，提示必须分开（走查 W4：曾把只有表头的归档报成「配对键重复」）。
        let empty_error = panel.error.clone().unwrap_or_default();
        assert!(
            empty_error.contains("只有表头") && !empty_error.contains("配对键重复"),
            "空归档的拒绝原因应指向 0 数据行：{empty_error}"
        );
        let _ = fs::remove_dir_all(&empty);

        let dir = temp_experiment("empty-pairing");
        let csv = "scenario_id,split,demand_pct,seed,repeat,speed_kmh,exits\n\
                   s1,test,100,default,1,108,100\n\
                   s1,test,100,default,1,60,90\n\
                   s1,test,100,default,1,60,91\n";
        fs::write(dir.join("cases.csv"), csv).unwrap();
        let mut panel = ComparePanel::default();
        assert!(panel.load_path(&dir));
        panel.export_dir = dir.join("report").display().to_string();
        assert!(!panel.export(), "配对键重复时不得导出");
        let error = panel.error.clone().unwrap_or_default();
        assert!(
            error.contains("配对键重复") && !error.contains("只有表头"),
            "错误串应指向重复键而非零数据行：{error}"
        );

        // 多臂但参考侧没有可配对行：每条配对都是 n=0，同样不得导出。
        let mismatched = temp_experiment("cross-scenario");
        let sparse = "scenario_id,split,demand_pct,seed,repeat,speed_kmh,exits\n\
                      s1,test,100,default,1,108,100\n\
                      s2,test,100,default,1,60,90\n";
        fs::write(mismatched.join("cases.csv"), sparse).unwrap();
        let mut panel = ComparePanel::default();
        assert!(panel.load_path(&mismatched));
        panel.export_dir = mismatched.join("report").display().to_string();
        assert!(!panel.export(), "配对全部 n=0 时不得导出");
        // 键唯一但零配对的成因不是「配对键重复」，同屏复核行也写着配对键唯一通过。
        let error = panel.error.clone().unwrap_or_default();
        assert!(
            error.contains("参考策略") && !error.contains("配对键重复"),
            "零配对应指向参考策略而不是重复键：{error}"
        );
        let _ = fs::remove_dir_all(&mismatched);

        let verdict_only = ExperimentData {
            source_dir: dir.clone(),
            cases_path: dir.join("manifest.json"),
            format: ArchiveFormat::SyntheticMatrix,
            columns: Vec::new(),
            rows: Vec::new(),
            manifest: None,
            analysis: None,
            format_checks: Vec::new(),
            excluded_reruns: 0,
            archive_verdict: None,
            table_sha256: None,
        };
        let mut panel = ComparePanel::default();
        panel.data = Some(verdict_only);
        panel.export_dir = dir.join("verdict").display().to_string();
        assert!(panel.export(), "只展示判定清单的归档没有配对行，仍可导出");
        let _ = fs::remove_dir_all(&dir);
    }

    fn write_research_fixture(dir: &Path, with_rerun: bool) {
        fs::create_dir_all(dir.join("data")).unwrap();
        let mut csv = String::from(
            "run_id,engine,demand_id,arm_id,seed,repeat,rerun,status,primary_metric,zone_mean_speed_ms\n",
        );
        csv.push_str("rust-a,rust,d_low,fixed-108,default,,False,valid,25.0,25.0\n");
        csv.push_str("rust-b,rust,d_low,fixed-90,default,,False,valid,20.0,20.0\n");
        if with_rerun {
            csv.push_str("rust-a-repro,rust,d_low,fixed-108,default,,True,valid,25.0,25.0\n");
        }
        fs::write(dir.join("data").join("metrics_by_run.csv"), csv).unwrap();
        fs::write(
            dir.join("data/manifest.json"),
            json!({"experiment_id": "exp-fixture"}).to_string(),
        )
        .unwrap();
        fs::write(
            dir.join("data/report.json"),
            json!({
                "verdict": {"verdict": "invalid", "boundaries": []},
                "D_valid": ["d_low", "d_high"],
                "excluded_demands": [{"demand_id": "d_critical", "primary": true, "reasons": []}]
            })
            .to_string(),
        )
        .unwrap();
    }

    /// 归档自己的正式判定必须显示出来并写进报告：面板的五项检查只查文件一致性，
    /// 全绿不代表归档判定有效（`runs/research1164` 与 `runs/synthetic_v1_formal` 都是 invalid）。
    ///
    /// 可失败性：把 `research_archive_verdict` 改成恒 `None` ⇒ `archive_verdict` 为 None ⇒ 红。
    /// 颜色必须按生产端词表分级：`conflict`（两引擎结论矛盾）与 `not_supported` 不能是成功绿，
    /// 否则 T-1278 想消除的误读只是换了个颜色。词表来源：`analysis.py` 与 `evidence.py`。
    ///
    /// 可失败性：把 `conflict` 从红名单移出 ⇒ 断言红（它不含 `invalid`/`fail`）。
    #[test]
    fn verdict_color_follows_upstream_verdict_vocabulary() {
        let red = Color32::from_rgb(255, 110, 110);
        let yellow = Color32::from_rgb(255, 200, 90);
        let green = Color32::from_rgb(130, 210, 140);
        for verdict in ["invalid", "conflict", "not_supported", "failed"] {
            assert_eq!(verdict_color(verdict), red, "{verdict} 应显红");
        }
        for verdict in ["partial", "inconclusive", "not_comparable", "not-run-rust-smoke"] {
            assert_eq!(verdict_color(verdict), yellow, "{verdict} 应显黄");
        }
        for verdict in ["supported", "ok"] {
            assert_eq!(verdict_color(verdict), green, "{verdict} 应显绿");
        }
        assert_eq!(verdict_color("unknown-word"), yellow, "词表外不用成功绿兜底");
    }

    /// 合成矩阵 Profile 表的判定列必须与上方「归档正式判定」同一套颜色：
    /// 同一份归档两处判定不同色，读者会以为表内判定不是正式口径（走查 W6）。
    ///
    /// 可失败性：让 `—` 也进 `verdict_color` ⇒ 落进词表外黄色 ⇒ `None` 断言红；
    /// 判定列退回裸 `label` 属渲染行为，靠真窗口走查核对。
    #[test]
    fn profile_verdict_color_matches_archive_palette_and_keeps_placeholder_plain() {
        let red = Color32::from_rgb(255, 110, 110);
        let yellow = Color32::from_rgb(255, 200, 90);
        let green = Color32::from_rgb(130, 210, 140);
        assert_eq!(profile_verdict_color("supported"), Some(green));
        assert_eq!(profile_verdict_color("inconclusive"), Some(yellow));
        assert_eq!(profile_verdict_color("invalid"), Some(red));
        assert_eq!(profile_verdict_color("not_supported"), Some(red));
        assert_eq!(profile_verdict_color("—"), None, "缺字段保持默认文本色");
    }

    #[test]
    fn archive_verdict_is_surfaced_and_exported() {
        let dir = temp_experiment("verdict");
        write_research_fixture(&dir, false);
        let data = load_experiment(&dir).expect("加载研究包");
        let verdict = data.archive_verdict.as_ref().expect("应解析 report.json 判定");
        assert_eq!(verdict.verdict, "invalid");
        assert_eq!(verdict.source, "report.json");
        assert_eq!(verdict.valid_demands, vec!["d_low", "d_high"]);
        assert_eq!(verdict.excluded_demands, vec!["d_critical"]);
        let report = build_report(&data, "zone_mean_speed_ms", "fixed-108");
        assert_eq!(report["archive_verdict"]["verdict"], "invalid");
        assert_eq!(report["archive_verdict"]["excluded_demands"][0], "d_critical");
        assert_eq!(report["archive_verdict"]["recomputed_by_panel"], false);
        let markdown = render_report_markdown(&report);
        assert!(
            markdown.contains("归档正式判定：**invalid**"),
            "Markdown 报告也要单列归档判定：{markdown}"
        );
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

    #[test]
    fn duplicate_pairing_keys_refuse_comparison_and_fail_verification() {
        let dir = temp_experiment("duplicate");
        write_fixture(&dir);
        let csv_path = dir.join("cases.csv");
        let original = fs::read_to_string(&csv_path).unwrap();
        fs::write(&csv_path, format!("{original}s1,test,100,default,1,60,89,61.0,14.0,-7.0\n"))
            .unwrap();
        let data = load_experiment(&dir).expect("加载重复配对 fixture");
        let checks = verification_checks(&data);
        assert!(
            checks.iter().any(|check| check.name == "配对键唯一" && !check.passed),
            "{checks:?}"
        );
        assert!(compute_comparisons(&data, "exits", "108").is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn research_kit_and_synthetic_archives_are_recognized_when_present() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("gui crate 位于仓库根下");
        let research = root.join("runs/research1164");
        if research.join("data/metrics_by_run.csv").is_file() {
            let data = load_experiment(&research).expect("识别研究包归档");
            assert_eq!(data.format, ArchiveFormat::ResearchKit);
            assert!(available_metrics(&data).iter().any(|m| m == "primary_metric"));
            let checks = verification_checks(&data);
            assert!(checks.iter().all(|check| check.passed), "{checks:?}");
            // 这份归档自己的正式判定是 invalid：面板全绿只代表文件一致，不代表判定有效。
            assert_eq!(
                data.archive_verdict.as_ref().map(|v| v.verdict.as_str()),
                Some("invalid"),
                "研究包的 report.json 判定必须被读出来"
            );
            let report = build_report(&data, "primary_metric", "fixed-108");
            assert_eq!(report["archive_format"], "research_metrics_by_run");
            assert!(report["input_fingerprints"]["cases_csv"]
                .as_str()
                .unwrap()
                .contains("metrics_by_run.csv"));
            let mut panel = ComparePanel::default();
            assert!(panel.load_path(&research));
            assert_eq!(panel.reference, "fixed-108");
            panel.visible = true;
            let ctx = egui::Context::default();
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 900.0))),
                ..Default::default()
            };
            let _ = crate::run_ui_headless(&ctx, raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| panel.window_ui(ui.ctx()));
            });
        }
        let synthetic = root.join("runs/synthetic_v1_formal");
        if synthetic.join("manifest.json").is_file() && synthetic.join("inventory.json").is_file() {
            let data = load_experiment(&synthetic).expect("识别合成矩阵清单");
            assert_eq!(data.format, ArchiveFormat::SyntheticMatrix);
            assert!(data.rows.is_empty());
            let checks = verification_checks(&data);
            assert!(checks.iter().all(|check| check.passed), "{checks:?}");
            // 该归档 manifest 的 overall_verdict=invalid / all_ok=false / exit_code=1。
            let verdict = data.archive_verdict.as_ref().expect("应读 manifest 判定");
            assert_eq!(verdict.verdict, "invalid");
            assert_eq!(verdict.all_ok, Some(false));
            assert_eq!(verdict.exit_code, Some(1));
            let report = build_report(&data, "exits", "108");
            assert_eq!(report["archive_format"], "synthetic_matrix_verdicts");
            let mut panel = ComparePanel::default();
            assert!(panel.load_path(&synthetic));
            panel.visible = true;
            let ctx = egui::Context::default();
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 900.0))),
                ..Default::default()
            };
            let _ = crate::run_ui_headless(&ctx, raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| panel.window_ui(ui.ctx()));
            });
        }
    }
}
