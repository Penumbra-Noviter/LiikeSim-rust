//! 实验任务面板：配置 highM 固定限速实验、在后台启动训练脚本并显示进度。
//!
//! 配置只读时序与 `benchmarks/vsl/sweep.py` 的校验/重放口径一致（0.1 s / 180 s /
//! 30 s / 3600 s / 出口 4 / 初速 108）。执行分三段：`sweep.py --plan` 产出逐任务
//! `task.json` 与 `progress.jsonl`；`analyze.py --replay` 逐任务回放观察器输出；
//! 随后 `analyze.py` 做逐窗校验并写 `analysis.json` 与 `dashboard.html`。只有三段
//! 都成功且 `analysis.json.complete=true` 才进入 `Done`——GUI 不把退出码 0 当作
//! 「已验证」。计划与日志留在 `attempt-N` 根，sweep 数据写在未创建的
//! `attempt-N/data` 子目录（sweep 拒绝覆盖已有输出，也拒绝创建已存在目录）。
//! 取消只杀本任务启动的进程树；重试写新的 `attempt-N` 目录。

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::{Value, json};

mod research;

const PLAN_DEFAULTS_JSON: &str = include_str!("../../benchmarks/vsl/plan_defaults.json");

/// 整数下/上界（`plan_defaults.json` 的 `{min, max}`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct IntBound {
    min: i64,
    max: i64,
}

/// 冻结时序（`plan_defaults.json` 的 `timing`；与 `plan_contract.validate_timing` 同源）。
#[derive(Debug, Clone, Copy, PartialEq)]
struct TimingDefaults {
    time_step: f64,
    preheat: i64,
    ctr_period: i64,
    max_sim_time: i64,
    throughput_edge: i64,
    init_speed: i64,
    fixed: bool,
}

impl TimingDefaults {
    fn parse(value: &Value) -> Result<Self, String> {
        const FIELDS: [&str; 7] = [
            "time_step",
            "preheat",
            "ctr_period",
            "max_sim_time",
            "throughput_edge",
            "init_speed",
            "fixed",
        ];
        let obj = value.as_object().ok_or_else(|| "plan_defaults.timing 必须是对象".to_string())?;
        if obj.len() != FIELDS.len() {
            return Err(format!("plan_defaults.timing 必须恰含字段 {FIELDS:?}"));
        }
        let field = |name: &str| {
            obj.get(name)
                .ok_or_else(|| format!("缺少字段 plan_defaults.timing.{name}"))
        };
        let time_step = field("time_step")?
            .as_f64()
            .ok_or_else(|| "plan_defaults.timing.time_step 必须是数字".to_string())?;
        if !time_step.is_finite() || time_step <= 0.0 {
            return Err(format!("plan_defaults.timing.time_step 必须为正有限数（实际 {time_step}）"));
        }
        let int = |name: &str| -> Result<i64, String> {
            field(name)?
                .as_i64()
                .ok_or_else(|| format!("plan_defaults.timing.{name} 必须是整数"))
        };
        let preheat = int("preheat")?;
        let ctr_period = int("ctr_period")?;
        let max_sim_time = int("max_sim_time")?;
        let throughput_edge = int("throughput_edge")?;
        let init_speed = int("init_speed")?;
        if preheat < 0 || ctr_period <= 0 || max_sim_time <= 0 || throughput_edge <= 0 || init_speed <= 0 {
            return Err(
                "plan_defaults.timing 必须满足 preheat>=0、ctr_period/max_sim_time/throughput_edge/init_speed>0"
                    .to_string(),
            );
        }
        let fixed = field("fixed")?
            .as_bool()
            .ok_or_else(|| "plan_defaults.timing.fixed 必须是布尔值".to_string())?;
        if !fixed {
            return Err("plan_defaults.timing.fixed 必须为 true（冻结时序）".to_string());
        }
        Ok(Self { time_step, preheat, ctr_period, max_sim_time, throughput_edge, init_speed, fixed })
    }

    fn to_json(self) -> Value {
        json!({
            "time_step": self.time_step,
            "preheat": self.preheat,
            "ctr_period": self.ctr_period,
            "max_sim_time": self.max_sim_time,
            "throughput_edge": self.throughput_edge,
            "init_speed": self.init_speed,
            "fixed": self.fixed,
        })
    }
}

/// 一次解析 + 校验后的 `plan_defaults.json`（GUI 侧唯一默认值/边界 owner，TD-301 / T-1027）。
#[derive(Debug, Clone, PartialEq)]
struct PlanDefaults {
    schema_version: i64,
    template: String,
    engine: String,
    speeds: Vec<i32>,
    demands: Vec<i32>,
    seeds: Vec<String>,
    repeats: IntBound,
    client_seed: IntBound,
    jobs: IntBound,
    port_min: i64,
    timing: TimingDefaults,
}

impl PlanDefaults {
    fn parse(text: &str) -> Result<Self, String> {
        let root: Value =
            serde_json::from_str(text).map_err(|err| format!("JSON 解析失败：{err}"))?;
        let obj = root.as_object().ok_or_else(|| "根必须是 JSON 对象".to_string())?;
        let field = |name: &str| {
            obj.get(name).ok_or_else(|| format!("缺少字段 plan_defaults.{name}"))
        };
        let int = |name: &str| -> Result<i64, String> {
            field(name)?
                .as_i64()
                .ok_or_else(|| format!("plan_defaults.{name} 必须是整数"))
        };
        let string = |name: &str| -> Result<String, String> {
            let value = field(name)?
                .as_str()
                .ok_or_else(|| format!("plan_defaults.{name} 必须是字符串"))?;
            if value.trim().is_empty() {
                return Err(format!("plan_defaults.{name} 不能为空"));
            }
            Ok(value.to_string())
        };
        let string_list = |name: &str| -> Result<Vec<String>, String> {
            let arr = field(name)?
                .as_array()
                .ok_or_else(|| format!("plan_defaults.{name} 必须是数组"))?;
            if arr.is_empty() {
                return Err(format!("plan_defaults.{name} 不能为空"));
            }
            let mut out = Vec::with_capacity(arr.len());
            for (index, value) in arr.iter().enumerate() {
                let text = value
                    .as_str()
                    .ok_or_else(|| format!("plan_defaults.{name}[{index}] 必须是字符串"))?;
                if text.trim().is_empty() {
                    return Err(format!("plan_defaults.{name}[{index}] 不能为空"));
                }
                out.push(text.to_string());
            }
            let mut sorted = out.clone();
            sorted.sort();
            sorted.dedup();
            if sorted.len() != out.len() {
                return Err(format!("plan_defaults.{name} 不得有重复项"));
            }
            Ok(out)
        };
        let int_list = |name: &str| -> Result<Vec<i32>, String> {
            let arr = field(name)?
                .as_array()
                .ok_or_else(|| format!("plan_defaults.{name} 必须是数组"))?;
            if arr.is_empty() {
                return Err(format!("plan_defaults.{name} 不能为空"));
            }
            let mut out = Vec::with_capacity(arr.len());
            for (index, value) in arr.iter().enumerate() {
                let number = value
                    .as_i64()
                    .ok_or_else(|| format!("plan_defaults.{name}[{index}] 必须是整数"))?;
                let number = i32::try_from(number)
                    .map_err(|_| format!("plan_defaults.{name}[{index}] 超出 i32 范围：{number}"))?;
                out.push(number);
            }
            let mut sorted = out.clone();
            sorted.sort_unstable();
            sorted.dedup();
            if sorted.len() != out.len() {
                return Err(format!("plan_defaults.{name} 不得有重复项"));
            }
            Ok(out)
        };
        let bound = |name: &str| -> Result<IntBound, String> {
            let value = field(name)?;
            let map = value
                .as_object()
                .ok_or_else(|| format!("plan_defaults.{name} 必须是 {{min, max}} 对象"))?;
            let min = map
                .get("min")
                .and_then(Value::as_i64)
                .ok_or_else(|| format!("plan_defaults.{name}.min 必须是整数"))?;
            let max = map
                .get("max")
                .and_then(Value::as_i64)
                .ok_or_else(|| format!("plan_defaults.{name}.max 必须是整数"))?;
            if min > max {
                return Err(format!("plan_defaults.{name}.min 不能大于 max（{min} > {max}）"));
            }
            Ok(IntBound { min, max })
        };

        let schema_version = int("schema_version")?;
        if schema_version != 1 {
            return Err(format!("plan_defaults.schema_version 必须为 1（实际 {schema_version}）"));
        }
        let template = string("template")?;
        let engine = string("engine")?;
        let engines = string_list("engines")?;
        if !engines.iter().any(|candidate| candidate == &engine) {
            return Err(format!("plan_defaults.engine {engine:?} 必须出现在 engines 中"));
        }
        let mut speeds = int_list("speeds")?;
        speeds.sort_unstable();
        let demands = int_list("demands")?;
        let seeds = string_list("seeds")?;
        let repeats = bound("repeats")?;
        let client_seed = bound("client_seed")?;
        let jobs = bound("jobs")?;
        let port_min = int("port_min")?;
        if !(1..=65535).contains(&port_min) {
            return Err(format!("plan_defaults.port_min 必须在 1..=65535（实际 {port_min}）"));
        }
        let timing = TimingDefaults::parse(field("timing")?)?;
        Ok(Self {
            schema_version,
            template,
            engine,
            speeds,
            demands,
            seeds,
            repeats,
            client_seed,
            jobs,
            port_min,
            timing,
        })
    }
}

/// 场景目录的唯一读取入口（`scenario` 模块拥有严格校验与内嵌回落）。
fn experiment_catalog() -> Result<crate::scenario::ScenarioCatalog, String> {
    crate::scenario::load_catalog_or_embedded()
}

/// 按 id 查已校验场景；空 id 返回 `Ok(None)`（demands 模式）。
fn find_scenario(id: &str) -> Result<Option<crate::scenario::ScenarioRow>, String> {
    let id = id.trim();
    if id.is_empty() {
        return Ok(None);
    }
    Ok(experiment_catalog()?.scenarios.into_iter().find(|scene| scene.id == id))
}

/// 相对路径按 `base_dir` 解析为绝对路径；空串返回 `None`。
///
/// 计划里的 `net_path` 与 `network` 都写这份绝对路径：子进程切 cwd 后仍读取 GUI
/// 校验过的同一份字节。
fn resolve_rel(raw: &str, base_dir: &Path) -> Option<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let path = Path::new(raw);
    Some(if path.is_absolute() {
        path.to_path_buf()
    } else {
        base_dir.join(path)
    })
}

fn plan_defaults() -> &'static PlanDefaults {
    static DEFAULTS: OnceLock<Result<PlanDefaults, String>> = OnceLock::new();
    match DEFAULTS.get_or_init(|| PlanDefaults::parse(PLAN_DEFAULTS_JSON)) {
        Ok(defaults) => defaults,
        Err(err) => panic!("benchmarks/vsl/plan_defaults.json 非法：{err}"),
    }
}

/// 与实验计划共用的需求档位，按表单顺序显示。
pub(crate) fn demand_percentages() -> &'static [i32] {
    &plan_defaults().demands
}

fn timing_label() -> String {
    let timing = &plan_defaults().timing;
    format!(
        "预热 {} s · 步长 {} s · 控制周期 {} s · 总时长 {} s · 统计出口 路段 {} · 初速 {} km/h",
        timing.preheat,
        timing.time_step,
        timing.ctr_period,
        timing.max_sim_time,
        timing.throughput_edge,
        timing.init_speed,
    )
}

/// 实验配置（GUI 表单 → plan.json）。
#[derive(Debug, Clone, PartialEq)]
pub struct ExperimentConfig {
    pub demands: Vec<i32>,
    pub speeds: Vec<i32>,
    pub seeds: Vec<String>,
    pub python_seed: i64,
    pub demand_seed: String,
    pub repeats: u32,
    pub output_dir: String,
    pub jobs: u32,
    pub port: u16,
    /// 留空使用 highM，否则以文件中的各条 carInput 为基准。
    pub net_path: String,
    /// 路网口径 profile（`benchmarks/vsl/networks/<id>.json`）；空 = 不用。
    ///
    /// 非空时计划写 `network` 键，由 `plan_contract` 注入 `net_path` 与训练观测参数；
    /// 与 `net_path`、场景模式互斥（`plan_contract` 同约束，GUI 侧提前拒绝）。
    pub network_profile: String,
    /// 多场景 id（`benchmarks/vsl/scenarios/catalog.json`）；空 = 既有 demands 模式。
    pub scenario_id: String,
}

impl Default for ExperimentConfig {
    fn default() -> Self {
        let defaults = plan_defaults();
        Self {
            demands: defaults.demands.clone(),
            speeds: defaults.speeds.clone(),
            seeds: defaults.seeds.clone(),
            python_seed: 42,
            demand_seed: "default".to_string(),
            repeats: 1,
            output_dir: "runs/vsl-gui".to_string(),
            jobs: 1,
            port: 7210,
            net_path: String::new(),
            network_profile: String::new(),
            scenario_id: String::new(),
        }
    }
}

/// 场景模式下被 catalog 接管的表单控件可用性（禁用但保留原值；计划不读取这些字段）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ModeControls {
    demands: bool,
    seeds: bool,
    demand_seed: bool,
    current_map: bool,
}

impl ExperimentConfig {
    /// 是否处于多场景模式（`scenario_id` 非空）。
    pub fn scenario_mode(&self) -> bool {
        !self.scenario_id.trim().is_empty()
    }

    /// 场景模式下需求倍率、交互种子与当前地图不进入计划，对应控件禁用。
    fn mode_controls(&self) -> ModeControls {
        let demands_mode = !self.scenario_mode();
        ModeControls {
            demands: demands_mode,
            seeds: demands_mode,
            demand_seed: demands_mode,
            current_map: demands_mode,
        }
    }

    /// 切换场景选择：进入场景模式时清空当前地图，避免互斥校验把已禁用控件锁死。
    pub fn switch_scenario(&mut self, id: String) {
        let entering_scenario = !id.trim().is_empty() && self.scenario_id.trim().is_empty();
        self.scenario_id = id;
        if entering_scenario {
            self.net_path.clear();
            self.network_profile.clear();
        }
    }

    /// 预计任务数：场景模式 = 限速 × 重复；否则需求 × 限速 × 种子 × 重复。
    pub fn task_count(&self) -> usize {
        if self.scenario_mode() {
            return self.speeds.len() * self.repeats.max(1) as usize;
        }
        self.demands.len() * self.speeds.len() * self.seeds.len() * self.repeats.max(1) as usize
    }

    /// 当前地图路径以 `base_dir`（GUI 进程当前目录）为基准解析为绝对路径；空串返回 `None`。
    /// 计划里写统一写这份绝对路径，子进程切 cwd 后仍读取 GUI 校验的同一份字节。
    fn net_path_in(&self, base_dir: &Path) -> Option<PathBuf> {
        resolve_rel(&self.net_path, base_dir)
    }

    /// 路网口径 profile 路径按 `base_dir` 解析为绝对路径；空串返回 `None`。
    fn network_profile_in(&self, base_dir: &Path) -> Option<PathBuf> {
        resolve_rel(&self.network_profile, base_dir)
    }

    /// 本地校验；输出中文错误串。相对路网路径按当前工作目录解析。
    pub fn validate(&self) -> Result<(), String> {
        let base_dir = std::env::current_dir()
            .map_err(|err| format!("无法确定当前工作目录：{err}"))?;
        self.validate_in(&base_dir)
    }

    /// [`Self::validate`] 的实现：相对路网路径以 `base_dir` 为基准解析与校验。
    fn validate_in(&self, base_dir: &Path) -> Result<(), String> {
        let defaults = plan_defaults();
        let scenario_mode = self.scenario_mode();
        let raw_net_path = self.net_path.trim();
        if scenario_mode && !raw_net_path.is_empty() {
            return Err("多场景模式与当前地图 net_path 不能同时设置".into());
        }
        let raw_profile = self.network_profile.trim();
        if scenario_mode && !raw_profile.is_empty() {
            return Err("多场景模式与路网口径 profile 不能同时设置".into());
        }
        if !raw_net_path.is_empty() && !raw_profile.is_empty() {
            return Err("当前地图 net_path 与路网口径 profile 不能同时设置".into());
        }
        if let Some(path) = self.network_profile_in(base_dir) {
            if !path.is_file() {
                return Err(format!("路网口径 profile 不存在：{raw_profile}"));
            }
        }
        if scenario_mode {
            match find_scenario(&self.scenario_id) {
                Ok(Some(_)) => {}
                Ok(None) => return Err(format!("未知场景 id：{}", self.scenario_id)),
                Err(err) => return Err(format!("场景目录不可用：{err}")),
            }
        }
        if let Some(path) = self.net_path_in(base_dir) {
            if !path.is_file() {
                return Err(format!("当前地图不存在：{raw_net_path}"));
            }
        }
        if !scenario_mode && self.demands.is_empty() {
            return Err("至少选择一个需求倍率".into());
        }
        if self.demands.iter().any(|d| !defaults.demands.contains(d)) {
            return Err(format!(
                "需求倍率只能是 {}",
                defaults.demands.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(" / ")
            ));
        }
        if self.speeds.is_empty() {
            return Err("至少选择一个限速档位".into());
        }
        if self.speeds.iter().any(|v| !defaults.speeds.contains(v)) {
            return Err(format!(
                "限速档位只能是 {} km/h",
                defaults.speeds.iter().map(|v| v.to_string()).collect::<Vec<_>>().join("/")
            ));
        }
        if !scenario_mode {
            if self.seeds.is_empty() {
                return Err("至少选择一个交互种子".into());
            }
            if self.seeds.iter().any(|s| !defaults.seeds.contains(s)) {
                return Err(format!("交互种子只能是 {}", defaults.seeds.join(" / ")));
            }
        }
        for (label, list) in [("需求", &self.demands), ("限速", &self.speeds)] {
            let mut seen = std::collections::BTreeSet::new();
            if list.iter().any(|v| !seen.insert(*v)) {
                return Err(format!("{label}存在重复选择"));
            }
        }
        let IntBound { min: repeat_min, max: repeat_max } = defaults.repeats;
        if (self.repeats as i64) < repeat_min || (self.repeats as i64) > repeat_max {
            return Err(format!("重复数须在 {repeat_min}..{repeat_max}"));
        }
        let IntBound { min: seed_min, max: seed_max } = defaults.client_seed;
        if self.python_seed < seed_min || self.python_seed > seed_max {
            return Err(format!("Python 种子须在 {seed_min}..={seed_max}"));
        }
        let IntBound { min: jobs_min, max: jobs_max } = defaults.jobs;
        if (self.jobs as i64) < jobs_min || (self.jobs as i64) > jobs_max {
            return Err(format!("并发上限须在 {jobs_min}..{jobs_max}"));
        }
        let port_min = defaults.port_min;
        if (self.port as i64) < port_min {
            return Err(format!("端口须 ≥ {port_min}"));
        }
        if self.output_dir.trim().is_empty() {
            return Err("输出目录不能为空".into());
        }
        if !scenario_mode && !crate::scenario::valid_seed(&self.demand_seed) {
            return Err(
                "需求种子须为 default 或无前导零的十进制 u64（0..=18446744073709551615）".into(),
            );
        }
        Ok(())
    }

    /// 与 `benchmarks/vsl/sweep.py::load_plan` 同字段的计划 JSON。
    ///
    /// 场景目录不可用（磁盘文件非法）时返回错误，不静默退化为 demands 模式。
    pub fn plan_json(&self, experiment_id: &str) -> Result<Value, String> {
        let base_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        self.plan_json_in(experiment_id, &base_dir)
    }

    /// [`Self::plan_json`] 的实现：`net_path` 写成绝对路径，与 GUI 校验对象一致。
    fn plan_json_in(&self, experiment_id: &str, base_dir: &Path) -> Result<Value, String> {
        let defaults = plan_defaults();
        let mut plan = json!({
            "schema_version": defaults.schema_version,
            "experiment_id": experiment_id,
            "template": defaults.template,
            "engine": defaults.engine,
            "speeds": self.speeds,
            "repeats": self.repeats,
            "client_seed": self.python_seed,
            "timing": defaults.timing.to_json(),
        });
        if let Some(scenario) = find_scenario(&self.scenario_id)? {
            plan["scenario"] = scenario.to_json();
        } else {
            plan["demands"] = json!(self.demands);
            plan["seeds"] = json!(self.seeds);
            plan["demand_seed"] = json!(self.demand_seed);
            if let Some(path) = self.network_profile_in(base_dir) {
                plan["network"] = json!(path.to_string_lossy());
            } else if let Some(path) = self.net_path_in(base_dir) {
                plan["net_path"] = json!(path.to_string_lossy());
            }
        }
        Ok(plan)
    }
}

/// 任务队列状态（与 task.json 的队列语义对齐）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExperimentState {
    Idle,
    Queued,
    Running,
    Replaying,
    Validating,
    Done,
    Failed,
    Cancelled,
    Paused,
}

impl ExperimentState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "空闲",
            Self::Queued => "排队",
            Self::Running => "运行",
            Self::Replaying => "回放",
            Self::Validating => "校验",
            Self::Done => "完成",
            Self::Failed => "失败",
            Self::Cancelled => "已取消",
            Self::Paused => "已暂停",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled | Self::Paused)
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Running | Self::Replaying | Self::Validating
        )
    }
}

/// 从 `progress.jsonl` 汇总的进度。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExperimentProgress {
    pub total: usize,
    pub done: usize,
    pub failed: usize,
    pub current: String,
    pub detail: String,
}

/// 后台线程发给 GUI 的事件；`attempt` 用于丢弃过期事件。
#[derive(Debug, Clone, PartialEq)]
pub struct ExperimentEvent {
    pub attempt: u64,
    pub state: ExperimentState,
    pub progress: ExperimentProgress,
    pub detail: String,
}

/// 可测试的启动描述：程序 + 参数 + 工作目录 + 计划 JSON。
#[derive(Debug, Clone, PartialEq)]
pub struct ExperimentLaunch {
    pub attempt: u64,
    pub attempt_dir: PathBuf,
    pub data_dir: PathBuf,
    pub plan_json: String,
    /// 断点续跑：不重建 attempt 目录，向三阶段传 `--resume`。
    pub resume: bool,
    pub sweep_program: String,
    pub sweep_args: Vec<String>,
    pub replay_program: String,
    pub replay_args: Vec<String>,
    pub analyze_program: String,
    pub analyze_args: Vec<String>,
    pub sweep_env: Vec<(String, String)>,
    pub replay_env: Vec<(String, String)>,
    pub analyze_env: Vec<(String, String)>,
    pub cwd: PathBuf,
    pub fallback_total: usize,
}

/// 端口是否已被占用（连接探测；启动前用于拒绝接入旧服务）。
pub fn port_in_use(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok()
}

fn runtime_root(exe: &Path) -> PathBuf {
    let dir = exe.parent().unwrap_or(exe);
    if dir.join("benchmarks/experiments/research.py").is_file() {
        return dir.to_owned();
    }
    // Only walk up from a Cargo build layout, never search the launch CWD.
    for ancestor in dir.ancestors() {
        if ancestor.ends_with("gui/target") {
            if let Some(root) = ancestor.parent().and_then(Path::parent) {
                return root.to_owned();
            }
        }
    }
    dir.to_owned()
}

pub(crate) fn repo_root() -> PathBuf {
    std::env::var_os("LIIKESIM_EXPERIMENT_ROOT")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| runtime_root(&std::env::current_exe().expect("GUI executable path")))
}

fn preflight(root: &Path, python: &str) -> Result<(), String> {
    let mut cmd = Command::new(python);
    hide_window(&mut cmd);
    let output = cmd.current_dir(root).args(["-B", "-X", "utf8", "benchmarks/vsl/preflight.py"])
        .output().map_err(|e| format!("无法启动 Python ({python})，请检查 LIIKESIM_GUI_PYTHON 和实验目录。{e}"))?;
    if !output.status.success() {
        return Err(format!("highM 依赖检查失败 {}", String::from_utf8_lossy(&output.stderr)));
    }
    Ok(())
}

/// Resolve the configured output base (absolute as-is, relative to repo root).
fn output_base(config: &ExperimentConfig) -> PathBuf {
    if Path::new(&config.output_dir).is_absolute() {
        PathBuf::from(&config.output_dir)
    } else {
        repo_root().join(&config.output_dir)
    }
}

/// Next attempt number: one past the largest existing `attempt-<n>` entry under
/// the output base (any entry type), never reusing the in-memory `hint`.
/// `prepare` still refuses an existing directory if another process races us.
fn next_attempt_number(base: &Path, hint: u64) -> u64 {
    let mut next = hint.saturating_add(1);
    let Ok(entries) = fs::read_dir(base) else {
        return next;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Some(number) = name
            .strip_prefix("attempt-")
            .and_then(|digits| digits.parse::<u64>().ok())
        else {
            continue;
        };
        next = next.max(number.saturating_add(1));
    }
    next
}

/// 生产启动描述：写计划后依次调用 `sweep.py --plan`、`analyze.py --replay` 与 `analyze.py`。
pub fn build_launch(config: &ExperimentConfig, attempt: u64) -> Result<ExperimentLaunch, String> {
    config.validate()?;
    let root = repo_root();
    let sweep_script = root.join("benchmarks/vsl/sweep.py");
    let analyze_script = root.join("benchmarks/vsl/analyze.py");
    if !sweep_script.is_file() || !analyze_script.is_file() {
        return Err(format!(
            "缺少 highM 实验脚本，请使用完整研究包或设置 LIIKESIM_EXPERIMENT_ROOT。缺少 {} / {}",
            sweep_script.display(),
            analyze_script.display()
        ));
    }
    let attempt_dir = output_base(config).join(format!("attempt-{attempt}"));
    let data_dir = attempt_dir.join("data");
    let plan_path = attempt_dir.join("plan.json");
    let python = std::env::var("LIIKESIM_GUI_PYTHON").unwrap_or_else(|_| "python".to_string());
    let plan_json = config.plan_json(&format!("gui-attempt-{attempt}"))?.to_string();
    Ok(ExperimentLaunch {
        attempt,
        attempt_dir: attempt_dir.clone(),
        data_dir: data_dir.clone(),
        plan_json,
        resume: false,
        sweep_program: python.clone(),
        sweep_args: vec![
            "-u".into(),
            sweep_script.display().to_string(),
            "--out".into(),
            data_dir.display().to_string(),
            "--plan".into(),
            plan_path.display().to_string(),
            "--jobs".into(),
            config.jobs.to_string(),
            "--port".into(),
            config.port.to_string(),
        ],
        replay_program: python.clone(),
        replay_args: vec![
            "-u".into(),
            analyze_script.display().to_string(),
            data_dir.display().to_string(),
            "--replay".into(),
        ],
        analyze_program: python,
        analyze_args: vec![
            "-u".into(),
            analyze_script.display().to_string(),
            data_dir.display().to_string(),
        ],
        sweep_env: Vec::new(),
        replay_env: Vec::new(),
        analyze_env: Vec::new(),
        cwd: root,
        fallback_total: config.task_count(),
    })
}

/// 在既有 attempt 上构造断点续跑启动描述：计划必须与 attempt/plan.json 一致，
/// 三阶段追加 `--resume`（sweep 复用已完成任务，analyze 复用完整回放/跳过完成分析）。
pub fn build_resume_launch(
    config: &ExperimentConfig,
    attempt: u64,
) -> Result<ExperimentLaunch, String> {
    let mut launch = build_launch(config, attempt)?;
    let plan_path = launch.attempt_dir.join("plan.json");
    let existing_text = fs::read_to_string(&plan_path)
        .map_err(|err| format!("读取既有计划 {} 失败：{err}", plan_path.display()))?;
    let existing: Value = serde_json::from_str(&existing_text)
        .map_err(|err| format!("既有计划 {} 不是合法 JSON：{err}", plan_path.display()))?;
    let expected = config.plan_json(&format!("gui-attempt-{attempt}"))?;
    if !plan_matches(&existing, &expected) {
        return Err("继续实验的当前配置与既有 attempt 计划不一致，拒绝混跑（请恢复原配置或新启动）"
            .to_string());
    }
    launch.plan_json = existing_text;
    launch.sweep_args.push("--resume".to_string());
    launch.replay_args.push("--resume".to_string());
    launch.analyze_args.push("--resume".to_string());
    launch.resume = true;
    Ok(launch)
}

/// 既有计划与当前计划是否语义一致。
///
/// 旧 GUI 把场景目录的**原始行**直接嵌入 `plan["scenario"]`；若该行是读侧宽容形态
/// （标量百分比、缺省种子键），与当前 `ScenarioRow::to_json()` 的规范形态不同但语义相同。
/// 续跑比较前把 `existing.scenario` 按同一行解析器规范化，避免把「形状差异」误判成
/// 「配置不一致」。非场景字段仍逐值严格比较。
fn plan_matches(existing: &Value, expected: &Value) -> bool {
    if existing == expected {
        return true;
    }
    let Some(scene) = existing.get("scenario") else {
        return false;
    };
    let Ok(row) = crate::scenario::normalize_scenario_row(scene) else {
        return false;
    };
    let mut normalized = existing.clone();
    if let Some(object) = normalized.as_object_mut() {
        object.insert("scenario".to_string(), row.to_json());
    }
    normalized == *expected
}

#[derive(Debug, Clone, Copy)]
enum RunnerCommand {
    Cancel,
    Pause,
}

struct RunnerHandle {
    cmd_tx: Sender<RunnerCommand>,
    event_rx: Receiver<ExperimentEvent>,
    join: Option<JoinHandle<()>>,
}

impl RunnerHandle {
    fn spawn(
        launch: ExperimentLaunch,
        notify: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, String> {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let join = thread::Builder::new()
            .name("liikesim-experiment".to_string())
            .spawn(move || runner_main(launch, event_tx, cmd_rx, notify))
            .map_err(|err| format!("创建实验后台线程失败：{err}"))?;
        Ok(Self { cmd_tx, event_rx, join: Some(join) })
    }

    fn cancel(&self) {
        let _ = self.cmd_tx.send(RunnerCommand::Cancel);
    }

    fn pause(&self) {
        let _ = self.cmd_tx.send(RunnerCommand::Pause);
    }

    fn try_recv(&self) -> Result<ExperimentEvent, TryRecvError> {
        self.event_rx.try_recv()
    }
}

impl Drop for RunnerHandle {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(RunnerCommand::Cancel);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn send_event(
    tx: &Sender<ExperimentEvent>,
    attempt: u64,
    state: ExperimentState,
    progress: ExperimentProgress,
    detail: impl Into<String>,
    notify: &Option<Arc<dyn Fn() + Send + Sync>>,
) {
    let _ = tx.send(ExperimentEvent {
        attempt,
        state,
        progress,
        detail: detail.into(),
    });
    if let Some(notify) = notify {
        notify();
    }
}

fn hide_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

fn kill_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = child.kill();
    }
    let _ = child.wait();
}

fn prepare(launch: &ExperimentLaunch) -> Result<(), String> {
    if launch.resume {
        if !launch.attempt_dir.is_dir() {
            return Err(format!(
                "断点续跑缺少 attempt 目录：{}",
                launch.attempt_dir.display()
            ));
        }
        if !launch.attempt_dir.join("plan.json").is_file() {
            return Err(format!(
                "断点续跑缺少既有计划：{}",
                launch.attempt_dir.join("plan.json").display()
            ));
        }
        if !launch.data_dir.is_dir() {
            return Err(format!(
                "断点续跑缺少数据目录（无法定位已完成任务）：{}",
                launch.data_dir.display()
            ));
        }
        if !launch.data_dir.join("manifest.json").is_file() {
            return Err(format!(
                "断点续跑缺少 manifest.json（无法核对已完成任务）：{}",
                launch.data_dir.join("manifest.json").display()
            ));
        }
        return Ok(());
    }
    if launch.attempt_dir.exists() {
        return Err(format!(
            "attempt 目录已存在，拒绝覆盖：{}",
            launch.attempt_dir.display()
        ));
    }
    if launch.data_dir.exists() {
        return Err(format!(
            "数据目录已存在，拒绝覆盖：{}",
            launch.data_dir.display()
        ));
    }
    if let Some(parent) = launch.attempt_dir.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("创建输出目录失败 {}：{err}", parent.display()))?;
    }
    fs::create_dir(&launch.attempt_dir)
        .map_err(|err| format!("创建 attempt 目录失败 {}：{err}", launch.attempt_dir.display()))?;
    fs::write(launch.attempt_dir.join("plan.json"), &launch.plan_json)
        .map_err(|err| format!("写 plan.json 失败：{err}"))?;
    Ok(())
}

fn read_progress(data_dir: &Path, fallback_total: usize) -> ExperimentProgress {
    scan_progress(data_dir, fallback_total).progress
}

/// 一次 `progress.jsonl` 解析的全部产物（任务状态 + 最近一次 run 事件）。
///
/// 历史状态推断（[`summarize_attempt`]）与运行期进度（[`read_progress`]）此前各自把
/// 同一份 `progress.jsonl` 解析一遍、过滤规则还不一致；本结构是唯一读取口，
/// 新增/改名一个事件或状态只需改这里。
struct ProgressScan {
    progress: ExperimentProgress,
    /// 每个任务最近一次状态（按首次出现顺序）。
    task_statuses: Vec<(String, String)>,
    /// 最近一次 `event=run` 的 `(status, detail)`。
    last_run: Option<(String, String)>,
}

fn scan_progress(data_dir: &Path, fallback_total: usize) -> ProgressScan {
    let mut progress = ExperimentProgress {
        total: fallback_total,
        ..ExperimentProgress::default()
    };
    let mut scan = ProgressScan {
        progress: ExperimentProgress::default(),
        task_statuses: Vec::new(),
        last_run: None,
    };
    if let Ok(text) = fs::read_to_string(data_dir.join("manifest.json")) {
        if let Ok(manifest) = serde_json::from_str::<Value>(&text) {
            if let Some(expected) = manifest.get("expected").and_then(Value::as_u64) {
                progress.total = expected as usize;
            }
        }
    }
    let Ok(text) = fs::read_to_string(data_dir.join("progress.jsonl")) else {
        scan.progress = progress;
        return scan;
    };
    let mut statuses: HashMap<String, String> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let kind = event.get("event").and_then(Value::as_str).unwrap_or("");
        let detail = event
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if kind == "task" {
            let task_id = event
                .get("task_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let status = event
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if !task_id.is_empty() {
                if !statuses.contains_key(&task_id) {
                    order.push(task_id.clone());
                }
                statuses.insert(task_id, status);
            }
            if !detail.is_empty() {
                progress.detail = detail;
            }
        } else if kind == "run" {
            progress.detail = detail.clone();
            let status = event
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            scan.last_run = Some((status, detail));
        }
    }
    progress.done = statuses.values().filter(|s| s.as_str() == "done").count();
    progress.failed = statuses
        .values()
        .filter(|s| s.as_str() == "failed" || s.as_str() == "cancelled")
        .count();
    if let Some(last) = order.last() {
        let status = statuses.get(last).map(String::as_str).unwrap_or("");
        progress.current = format!("{last}（{status}）");
    }
    scan.task_statuses = order
        .into_iter()
        .map(|task_id| {
            let status = statuses.get(&task_id).cloned().unwrap_or_default();
            (task_id, status)
        })
        .collect();
    scan.progress = progress;
    scan
}

enum PhaseOutcome {
    Exited(i32),
    Cancelled,
    Paused,
    SpawnFailed(String),
}

fn refresh_progress(
    launch: &ExperimentLaunch,
    state: ExperimentState,
    attempt: u64,
    tx: &Sender<ExperimentEvent>,
    notify: &Option<Arc<dyn Fn() + Send + Sync>>,
    last: &mut Option<ExperimentProgress>,
    detail: &str,
) {
    let progress = read_progress(&launch.data_dir, launch.fallback_total);
    if last.as_ref() != Some(&progress) {
        *last = Some(progress.clone());
        send_event(tx, attempt, state, progress, detail, notify);
    }
}

fn run_phase(
    program: &str,
    args: &[String],
    env: &[(String, String)],
    cwd: &Path,
    attempt_dir: &Path,
    attempt: u64,
    state: ExperimentState,
    tx: &Sender<ExperimentEvent>,
    rx: &Receiver<RunnerCommand>,
    notify: &Option<Arc<dyn Fn() + Send + Sync>>,
    launch: &ExperimentLaunch,
) -> PhaseOutcome {
    let log_path = attempt_dir.join("run.log");
    let Ok(log) = OpenOptions::new().create(true).append(true).open(&log_path) else {
        return PhaseOutcome::SpawnFailed(format!("无法打开日志 {}", log_path.display()));
    };
    let Ok(log_err) = log.try_clone() else {
        return PhaseOutcome::SpawnFailed("无法复制日志句柄".into());
    };
    let mut cmd = Command::new(program);
    cmd.args(args)
        .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err));
    hide_window(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => return PhaseOutcome::SpawnFailed(format!("启动 {} 失败：{err}", program)),
    };
    let mut last: Option<ExperimentProgress> = None;
    let mut last_progress_at = Instant::now();
    refresh_progress(launch, state, attempt, tx, notify, &mut last, "已启动");
    loop {
        match rx.try_recv() {
            Ok(RunnerCommand::Cancel) => {
                kill_tree(&mut child);
                return PhaseOutcome::Cancelled;
            }
            Ok(RunnerCommand::Pause) => {
                kill_tree(&mut child);
                return PhaseOutcome::Paused;
            }
            Err(TryRecvError::Disconnected) => {
                kill_tree(&mut child);
                return PhaseOutcome::Cancelled;
            }
            Err(TryRecvError::Empty) => {}
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                refresh_progress(launch, state, attempt, tx, notify, &mut last, "阶段结束");
                return PhaseOutcome::Exited(status.code().unwrap_or(-1));
            }
            Ok(None) => {}
            Err(err) => {
                kill_tree(&mut child);
                return PhaseOutcome::SpawnFailed(format!("等待进程失败：{err}"));
            }
        }
        if last_progress_at.elapsed() >= Duration::from_millis(150) {
            refresh_progress(launch, state, attempt, tx, notify, &mut last, "运行中");
            last_progress_at = Instant::now();
        }
        thread::sleep(Duration::from_millis(40));
    }
}

/// True only when `analysis.json` exists, parses, and records `"complete": true`.
fn analysis_complete(data_dir: &Path) -> bool {
    let Ok(text) = fs::read_to_string(data_dir.join("analysis.json")) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    value.get("complete").and_then(Value::as_bool) == Some(true)
}

fn runner_main(
    launch: ExperimentLaunch,
    tx: Sender<ExperimentEvent>,
    rx: Receiver<RunnerCommand>,
    notify: Option<Arc<dyn Fn() + Send + Sync>>,
) {
    let attempt = launch.attempt;
    send_event(
        &tx,
        attempt,
        ExperimentState::Queued,
        ExperimentProgress { total: launch.fallback_total, ..ExperimentProgress::default() },
        "已排队",
        &notify,
    );
    if let Err(err) = prepare(&launch) {
        send_event(&tx, attempt, ExperimentState::Failed,
                   read_progress(&launch.data_dir, launch.fallback_total), err, &notify);
        return;
    }
    let phases: [(&str, &[String], &[(String, String)], ExperimentState, &str, &str); 3] = [
        (
            launch.sweep_program.as_str(),
            launch.sweep_args.as_slice(),
            launch.sweep_env.as_slice(),
            ExperimentState::Running,
            "启动 sweep",
            "sweep",
        ),
        (
            launch.replay_program.as_str(),
            launch.replay_args.as_slice(),
            launch.replay_env.as_slice(),
            ExperimentState::Replaying,
            "回放观察器（逐窗）",
            "replay",
        ),
        (
            launch.analyze_program.as_str(),
            launch.analyze_args.as_slice(),
            launch.analyze_env.as_slice(),
            ExperimentState::Validating,
            "逐窗校验与汇总",
            "analyze",
        ),
    ];
    for (program, args, env, state, start_detail, label) in phases {
        send_event(
            &tx,
            attempt,
            state,
            read_progress(&launch.data_dir, launch.fallback_total),
            start_detail,
            &notify,
        );
        match run_phase(
            program,
            args,
            env,
            &launch.cwd,
            &launch.attempt_dir,
            attempt,
            state,
            &tx,
            &rx,
            &notify,
            &launch,
        ) {
            PhaseOutcome::Cancelled => {
                send_event(&tx, attempt, ExperimentState::Cancelled,
                           read_progress(&launch.data_dir, launch.fallback_total), "已取消", &notify);
                return;
            }
            PhaseOutcome::Paused => {
                send_event(&tx, attempt, ExperimentState::Paused,
                           read_progress(&launch.data_dir, launch.fallback_total),
                           "已暂停（保留当前 attempt 与已完成任务，可继续）", &notify);
                return;
            }
            PhaseOutcome::SpawnFailed(err) => {
                send_event(&tx, attempt, ExperimentState::Failed,
                           read_progress(&launch.data_dir, launch.fallback_total), err, &notify);
                return;
            }
            PhaseOutcome::Exited(code) if code != 0 => {
                send_event(&tx, attempt, ExperimentState::Failed,
                           read_progress(&launch.data_dir, launch.fallback_total),
                           format!("{label} 退出码 {code}"), &notify);
                return;
            }
            PhaseOutcome::Exited(_) => {}
        }
    }
    let dashboard = launch.data_dir.join("dashboard.html").is_file();
    let analysis = analysis_complete(&launch.data_dir);
    if dashboard && analysis {
        send_event(&tx, attempt, ExperimentState::Done,
                   read_progress(&launch.data_dir, launch.fallback_total),
                   "校验通过", &notify);
    } else if !dashboard {
        send_event(&tx, attempt, ExperimentState::Failed,
                   read_progress(&launch.data_dir, launch.fallback_total),
                   "缺少分析产物（analysis.json / dashboard.html），不判成功", &notify);
    } else {
        send_event(&tx, attempt, ExperimentState::Failed,
                   read_progress(&launch.data_dir, launch.fallback_total),
                   "analysis.json 未通过校验（complete 不为 true），不判成功", &notify);
    }
}

/// 一个历史 attempt 的只读摘要（历史列表、失败原因与断点续跑用）。
#[derive(Debug, Clone, PartialEq)]
pub struct AttemptSummary {
    pub attempt: u64,
    pub path: PathBuf,
    pub state: ExperimentState,
    pub progress: ExperimentProgress,
    pub detail: String,
    pub failure: Option<String>,
}

fn pause_marker(attempt_dir: &Path) -> PathBuf {
    attempt_dir.join("paused.marker")
}

/// 「用户取消」终态标记（与 `paused.marker` 同构）：`cancel()` 写入，续跑/重试启动时清除。
///
/// 为什么需要落盘：运行期取消只停 runner，`progress.jsonl` 的最后一个事件可能仍是
/// `running`；不落标记的话，历史重扫只能把它推断成「运行中」——live 状态与历史列表
/// 会对同一 attempt 给出相反结论。
fn cancel_marker(attempt_dir: &Path) -> PathBuf {
    attempt_dir.join("cancelled.marker")
}

fn failed_task_error(data_dir: &Path) -> Option<String> {
    let entries = fs::read_dir(data_dir).ok()?;
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for folder in paths {
        let task_path = folder.join("task.json");
        let Ok(text) = fs::read_to_string(&task_path) else {
            continue;
        };
        let Ok(record) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let status = record.get("status").and_then(Value::as_str).unwrap_or("");
        let validation_ok = record
            .get("validation")
            .and_then(|value| value.get("ok"))
            .and_then(Value::as_bool);
        // 运行期任务初始 `validation.ok=false` 是正常状态，只有终止状态下的未通过才算失败。
        let active = matches!(status, "queued" | "running" | "validating");
        if !(status == "failed" || status == "cancelled" || (validation_ok == Some(false) && !active))
        {
            continue;
        }
        let Some(name) = folder.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let error = record
            .get("error")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty());
        if let Some(error) = error {
            return Some(format!("{name}: {error}"));
        }
        let errors = record
            .get("validation")
            .and_then(|value| value.get("errors"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("; ")
            })
            .unwrap_or_default();
        return Some(if errors.is_empty() {
            format!("{name}: 任务状态 {status}")
        } else {
            format!("{name}: {errors}")
        });
    }
    None
}

fn summarize_attempt(attempt: u64, path: PathBuf) -> AttemptSummary {
    let data_dir = path.join("data");
    let scan = scan_progress(&data_dir, 0);
    let progress = scan.progress.clone();
    let last_run = scan.last_run.clone();
    let task_statuses = scan.task_statuses;
    let dashboard = data_dir.join("dashboard.html").is_file();
    let complete = analysis_complete(&data_dir);
    if complete && dashboard {
        return AttemptSummary {
            attempt,
            path,
            state: ExperimentState::Done,
            detail: format!("{} 个任务完成，分析校验通过", progress.done),
            progress,
            failure: None,
        };
    }
    // 取消优先于暂停：`cancel()`/`pause()` 都不改 live 状态，两按钮存在一个 40 ms 的
    // 同时可点窗口（runner 每 40 ms 才消费命令），可能同时落两个标记。取消是更终态的动作，
    // 历史必须以它为准，否则 live「已取消」而历史「已暂停」——本票要消除的正是这种相反结论。
    if cancel_marker(&path).is_file() {
        return AttemptSummary {
            attempt,
            path,
            state: ExperimentState::Cancelled,
            detail: "已取消（保留现场；可继续或重试）".to_string(),
            progress,
            failure: None,
        };
    }
    if pause_marker(&path).is_file() {
        return AttemptSummary {
            attempt,
            path,
            state: ExperimentState::Paused,
            detail: "已暂停（保留当前 attempt 与已完成任务，可继续）".to_string(),
            progress,
            failure: None,
        };
    }
    let last_run = last_run.as_ref();
    let last_run_status = last_run
        .map(|(status, _)| status.as_str())
        .unwrap_or("");
    let task_error = failed_task_error(&data_dir);
    let running_task = task_statuses
        .iter()
        .any(|(_, status)| matches!(status.as_str(), "running" | "validating"));
    let queued_task = task_statuses.iter().any(|(_, status)| status == "queued");
    if last_run_status != "failed" && (last_run_status == "running" || running_task || queued_task) {
        let state = if running_task {
            ExperimentState::Running
        } else if queued_task {
            ExperimentState::Queued
        } else {
            ExperimentState::Running
        };
        let detail = task_error.clone().unwrap_or_else(|| match state {
            ExperimentState::Running => "任务运行中".to_string(),
            _ => "排队等待".to_string(),
        });
        return AttemptSummary {
            attempt,
            path,
            state,
            detail,
            progress,
            failure: task_error,
        };
    }
    // sweep 已完成而分析产物尚未生成：回放/逐窗校验阶段（分析失败会写出 analysis.json）。
    if last_run_status == "completed"
        && data_dir.join("manifest.json").is_file()
        && !data_dir.join("analysis.json").is_file()
        && !dashboard
    {
        let state = if data_dir.join("replay").is_dir() {
            ExperimentState::Validating
        } else {
            ExperimentState::Replaying
        };
        let detail = match state {
            ExperimentState::Replaying => "回放观察器阶段，尚未生成分析产物",
            _ => "逐窗校验阶段，尚未生成分析产物",
        }
        .to_string();
        return AttemptSummary {
            attempt,
            path,
            state,
            detail,
            progress,
            failure: None,
        };
    }
    let log_tail = read_log_tail(&path.join("run.log"), 4);
    let failure = task_error
        .or_else(|| {
            last_run
                .filter(|(status, _)| status == "failed")
                .map(|(_, detail)| detail.clone())
                .filter(|detail| !detail.is_empty())
        })
        .or_else(|| {
            if progress.detail.is_empty() {
                None
            } else {
                Some(progress.detail.clone())
            }
        })
        .or_else(|| if log_tail.is_empty() { None } else { Some(log_tail.join(" | ")) })
        .or_else(|| {
            if data_dir.join("manifest.json").is_file() {
                Some("缺少完整分析产物（可能被暂停/取消或中途失败）".to_string())
            } else if path.join("plan.json").is_file() {
                Some("仅有计划，尚未运行或已取消".to_string())
            } else {
                Some("attempt 目录不完整".to_string())
            }
        });
    AttemptSummary {
        attempt,
        path,
        state: ExperimentState::Failed,
        detail: failure.clone().unwrap_or_default(),
        progress,
        failure,
    }
}

/// 扫描输出目录下全部 `attempt-N`（按 N 升序），只读不修改历史产物。
pub fn scan_attempts(base: &Path) -> Vec<AttemptSummary> {
    let Ok(entries) = fs::read_dir(base) else {
        return Vec::new();
    };
    let mut found: Vec<(u64, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_dir() {
                return None;
            }
            let name = path.file_name()?.to_str()?;
            let number = name.strip_prefix("attempt-")?.parse::<u64>().ok()?;
            Some((number, path))
        })
        .collect();
    found.sort_by_key(|(number, _)| *number);
    found
        .into_iter()
        .map(|(number, path)| summarize_attempt(number, path))
        .collect()
}

/// 实验任务面板状态（配置、进度、日志尾巴与后台句柄）。
pub struct ExperimentPanel {
    research: research::Panel,
    pub visible: bool,
    pub config: ExperimentConfig,
    pub state: ExperimentState,
    pub attempt: u64,
    attempt_dir: Option<PathBuf>,
    pub progress: ExperimentProgress,
    pub detail: String,
    pub last_error: Option<String>,
    pub log_tail: Vec<String>,
    runner: Option<RunnerHandle>,
    next_attempt: u64,
    history: Vec<AttemptSummary>,
    history_refreshed: Option<Instant>,
    /// 测试注入：下一次 `start_launch` 模拟线程创建失败（真实失败路径由 `RunnerHandle::spawn` 返回）。
    #[cfg(test)]
    spawn_failure: Option<String>,
}

impl Default for ExperimentPanel {
    fn default() -> Self {
        Self {
            research: research::Panel::default(),
            visible: false,
            config: ExperimentConfig::default(),
            state: ExperimentState::Idle,
            attempt: 0,
            attempt_dir: None,
            progress: ExperimentProgress::default(),
            detail: String::new(),
            last_error: None,
            log_tail: Vec::new(),
            runner: None,
            next_attempt: 0,
            history: Vec::new(),
            history_refreshed: None,
            #[cfg(test)]
            spawn_failure: None,
        }
    }
}

impl ExperimentPanel {
    /// 启动新实验（新 attempt 目录，不覆盖历史）。
    pub fn start(&mut self, ctx: Option<&egui::Context>) -> Result<(), String> {
        if self.state.is_active() {
            return Err("已有实验在运行，请先取消或等待完成".into());
        }
        self.config.validate()?;
        if port_in_use(self.config.port) {
            return Err(format!("端口 {} 已被占用，拒绝启动（不连接旧服务）", self.config.port));
        }
        let attempt = self.planned_attempt();
        let launch = build_launch(&self.config, attempt)?;
        preflight(&launch.cwd, &launch.sweep_program)?;
        self.start_launch(launch, ctx)
    }

    /// Scan existing `attempt-*` entries so an app restart never reuses a
    /// historic attempt number (old attempts remain untouched).
    fn planned_attempt(&self) -> u64 {
        next_attempt_number(&output_base(&self.config), self.next_attempt)
    }

    pub fn start_launch(
        &mut self,
        launch: ExperimentLaunch,
        ctx: Option<&egui::Context>,
    ) -> Result<(), String> {
        if self.state.is_active() {
            return Err("已有实验在运行，请先取消或等待完成".into());
        }
        let attempt = launch.attempt;
        self.attempt = attempt;
        self.next_attempt = self.next_attempt.max(attempt);
        self.attempt_dir = Some(launch.attempt_dir.clone());
        self.progress = ExperimentProgress { total: launch.fallback_total, ..ExperimentProgress::default() };
        self.detail.clear();
        self.log_tail.clear();
        self.last_error = None;
        let _ = fs::remove_file(pause_marker(&launch.attempt_dir));
        let _ = fs::remove_file(cancel_marker(&launch.attempt_dir));
        let notify: Option<Arc<dyn Fn() + Send + Sync>> = ctx.map(|ctx| {
            let ctx = ctx.clone();
            Arc::new(move || ctx.request_repaint()) as Arc<dyn Fn() + Send + Sync>
        });
        #[cfg(test)]
        if let Some(reason) = self.spawn_failure.take() {
            return self.fail_start(reason);
        }
        let runner = match RunnerHandle::spawn(launch, notify) {
            Ok(runner) => runner,
            Err(err) => return self.fail_start(err),
        };
        self.state = ExperimentState::Queued;
        self.runner = Some(runner);
        Ok(())
    }

    /// 启动失败统一收口：进入可重试的终态并保留诊断信息，不留下永久 Queued。
    fn fail_start(&mut self, err: String) -> Result<(), String> {
        self.state = ExperimentState::Failed;
        self.detail = format!("实验启动失败：{err}");
        self.last_error = Some(err.clone());
        self.runner = None;
        Err(err)
    }

    pub fn retry(&mut self, ctx: Option<&egui::Context>) -> Result<(), String> {
        if self.state.is_active() {
            return Err("运行中不能重试，请先取消".into());
        }
        self.start(ctx)
    }

    pub fn cancel(&mut self) {
        // 先落终态标记：runner 被杀后 `progress.jsonl` 可能停在 running，
        // 历史重扫只有靠标记才能与 live 状态一致（重试/续跑启动时清除）。
        if let Some(dir) = &self.attempt_dir {
            let _ = fs::write(cancel_marker(dir), "用户取消\n");
        }
        if let Some(runner) = &self.runner {
            runner.cancel();
        }
    }

    /// 暂停当前阶段：杀进程树但保留 attempt、已完成任务和计划，可随后调用 [`Self::resume`]。
    pub fn pause(&mut self) {
        if let Some(dir) = &self.attempt_dir {
            let _ = fs::write(pause_marker(dir), "用户暂停\n");
        }
        if let Some(runner) = &self.runner {
            runner.pause();
            self.detail = "正在暂停（等待当前阶段退出，保留 attempt 与已完成任务）".to_string();
        }
    }

    /// 是否可对当前 attempt 断点续跑（暂停或失败且已有 plan/data+manifest）。
    pub fn can_resume(&self) -> bool {
        if self.state.is_active() || matches!(self.state, ExperimentState::Idle | ExperimentState::Done) {
            return false;
        }
        self.attempt_dir.as_ref().is_some_and(|dir| {
            dir.join("plan.json").is_file()
                && dir.join("data").join("manifest.json").is_file()
        })
    }

    /// 断点续跑当前 attempt：复用已完成任务、保留旧尝试与失败现场，三阶段传 `--resume`。
    pub fn resume(&mut self, ctx: Option<&egui::Context>) -> Result<(), String> {
        if self.state.is_active() {
            return Err("运行中不能继续，请先暂停或等待结束".into());
        }
        if matches!(self.state, ExperimentState::Idle | ExperimentState::Done) {
            return Err("当前没有可继续的未完成 attempt".into());
        }
        let dir = self
            .attempt_dir
            .clone()
            .ok_or_else(|| "没有可继续的 attempt 目录".to_string())?;
        let attempt = dir
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix("attempt-"))
            .and_then(|digits| digits.parse::<u64>().ok())
            .ok_or_else(|| format!("attempt 目录命名非法：{}", dir.display()))?;
        let launch = build_resume_launch(&self.config, attempt)?;
        self.start_launch(launch, ctx)
    }

    /// 重新扫描历史 attempt 列表（只读输出目录）。
    pub fn refresh_history(&mut self) {
        self.history = scan_attempts(&output_base(&self.config));
        self.history_refreshed = Some(Instant::now());
    }

    pub fn history(&self) -> &[AttemptSummary] {
        &self.history
    }

    /// 消费后台事件；旧 attempt 的事件直接丢弃。
    pub fn apply_event(&mut self, event: ExperimentEvent) -> bool {
        if event.attempt != self.attempt {
            return false;
        }
        self.state = event.state;
        self.progress = event.progress;
        if !event.detail.is_empty() {
            self.detail = event.detail;
        }
        true
    }

    pub fn poll(&mut self) {
        let mut events = Vec::new();
        let mut disconnected = false;
        if let Some(runner) = &self.runner {
            loop {
                match runner.try_recv() {
                    Ok(event) => events.push(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        let mut terminal = false;
        for event in events {
            if self.apply_event(event) && self.state.is_terminal() {
                terminal = true;
            }
        }
        if terminal {
            self.runner = None;
        } else if disconnected && !self.state.is_terminal() {
            let message =
                "实验后台线程事件通道在终态前断开（线程可能异常退出），未收到终态事件".to_string();
            self.state = ExperimentState::Failed;
            self.detail = message.clone();
            self.last_error = Some(message);
            self.runner = None;
        }
        if let Some(dir) = &self.attempt_dir {
            self.log_tail = read_log_tail(&dir.join("run.log"), 12);
        }
    }

    /// 仅当 `Done` 且分析产物存在时返回可打开的结果页。
    pub fn result_path(&self) -> Option<PathBuf> {
        if self.state != ExperimentState::Done {
            return None;
        }
        let path = self.attempt_dir.as_ref()?.join("data").join("dashboard.html");
        path.is_file().then_some(path)
    }

    pub fn attempt_dir(&self) -> Option<&Path> {
        self.attempt_dir.as_deref()
    }

    /// 用系统默认程序打开结果页（仅限结果存在时）。
    pub fn open_result(&self) -> Result<PathBuf, String> {
        let path = self.result_path().ok_or_else(|| "尚无通过校验的结果可打开".to_string())?;
        #[cfg(windows)]
        {
            Command::new("cmd")
                .args(["/C", "start", ""])
                .arg(&path)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|err| format!("打开结果失败：{err}"))?;
        }
        #[cfg(not(windows))]
        {
            Command::new("xdg-open")
                .arg(&path)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|err| format!("打开结果失败：{err}"))?;
        }
        Ok(path)
    }

    pub fn window_ui(&mut self, ctx: &egui::Context) -> bool {
        if !self.visible {
            return false;
        }
        if self
            .history_refreshed
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(1))
        {
            self.refresh_history();
        }
        let mut open = self.visible;
        let mut network_demand_requested = false;
        let mut start_requested = false;
        let mut cancel_requested = false;
        let mut pause_requested = false;
        let mut resume_requested = false;
        let mut retry_requested = false;
        let mut open_requested = false;
        let mut refresh_history_requested = false;
        let defaults = plan_defaults();
        let IntBound { min: seed_min, max: seed_max } = defaults.client_seed;
        let IntBound { min: repeat_min, max: repeat_max } = defaults.repeats;
        let IntBound { min: jobs_min, max: jobs_max } = defaults.jobs;
        let port_min = defaults.port_min;
        let scenario_mode = self.config.scenario_mode();
        let controls = self.config.mode_controls();
        egui::Window::new("实验任务")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(560.0)
            .show(ctx, |ui| {
                if self.research.show(ui, self.state.is_active()) {
                    return;
                }
                ui.label("模板：highM / 当前地图（net_path）；场景来自 scenarios/catalog.json");
                ui.horizontal(|ui| {
                    ui.label("场景");
                    let selected = if self.config.scenario_id.trim().is_empty() {
                        "无（demands 模式）".to_string()
                    } else {
                        self.config.scenario_id.clone()
                    };
                    let mut chosen = self.config.scenario_id.clone();
                    egui::ComboBox::from_id_salt("experiment_scenario")
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut chosen, String::new(), "无（demands 模式）");
                            match experiment_catalog() {
                                Ok(catalog) => {
                                    for scene in &catalog.scenarios {
                                        ui.selectable_value(
                                            &mut chosen,
                                            scene.id.clone(),
                                            &scene.id,
                                        );
                                    }
                                }
                                Err(err) => {
                                    ui.colored_label(
                                        egui::Color32::from_rgb(255, 110, 110),
                                        format!("场景目录不可用：{err}"),
                                    );
                                }
                            }
                        });
                    if chosen != self.config.scenario_id {
                        self.config.switch_scenario(chosen);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("当前地图");
                    ui.add_enabled_ui(controls.current_map, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.config.net_path)
                                .desired_width(420.0)
                                .hint_text("空 = 既有 highM；当前地图按每条 carInput 统一缩放"),
                        );
                    });
                });
                if scenario_mode {
                    ui.colored_label(
                        egui::Color32::from_rgb(255, 200, 90),
                        "场景模式：需求倍率、交互种子与当前地图已禁用；需求与种子由 catalog 场景决定（进入场景模式已自动清空当前地图）",
                    );
                } else {
                    ui.horizontal(|ui| {
                        ui.label("口径 profile");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.config.network_profile)
                                .desired_width(420.0)
                                .hint_text(
                                    "空 = 不用；例 benchmarks/vsl/networks/multi_entry_exit.json",
                                ),
                        );
                    });
                    if !self.config.network_profile.trim().is_empty() {
                        ui.small(
                            "profile 注入 net_path 与训练观测参数；不能与当前地图或场景同时设置。",
                        );
                    }
                    if ui.button("打开任意路网需求编辑").clicked() {
                        network_demand_requested = true;
                    }
                    ui.small("多场景模式与当前地图不能同时设置。当前地图以文件中的整数流量为基准，逐条四舍五入。");
                    if !self.config.net_path.trim().is_empty() {
                        ui.small("固定限速回放仍要求 RSU_1、可统计排队的车道和路段 4 单出口。");
                    }
                }
                ui.separator();
                ui.add_enabled_ui(controls.demands, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("需求倍率");
                        for value in &defaults.demands {
                            let selected = self.config.demands.contains(value);
                            if ui.selectable_label(selected, format!("{value}%")).clicked() {
                                toggle_i32(&mut self.config.demands, *value);
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("限速档位");
                    for value in &defaults.speeds {
                        let selected = self.config.speeds.contains(value);
                        if ui.selectable_label(selected, format!("{value} km/h")).clicked() {
                            toggle_i32(&mut self.config.speeds, *value);
                        }
                    }
                });
                ui.add_enabled_ui(controls.seeds, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("交互种子");
                        for value in &defaults.seeds {
                            let selected = self.config.seeds.iter().any(|s| s == value);
                            if ui.selectable_label(selected, value.as_str()).clicked() {
                                toggle_seed(&mut self.config.seeds, value);
                            }
                        }
                    });
                });
                egui::Grid::new("experiment_config_grid")
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.label("Python 种子");
                        ui.add(egui::DragValue::new(&mut self.config.python_seed).range(seed_min..=seed_max));
                        ui.end_row();
                        ui.label("需求种子");
                        ui.add_enabled(
                            controls.demand_seed,
                            egui::TextEdit::singleline(&mut self.config.demand_seed)
                                .desired_width(200.0),
                        );
                        ui.end_row();
                        ui.label("重复数");
                        ui.add(egui::DragValue::new(&mut self.config.repeats).range(repeat_min as u32..=repeat_max as u32));
                        ui.end_row();
                        ui.label("并发上限");
                        ui.add(egui::DragValue::new(&mut self.config.jobs).range(jobs_min as u32..=jobs_max as u32));
                        ui.end_row();
                        ui.label("端口");
                        ui.add(egui::DragValue::new(&mut self.config.port).range(port_min as u16..=65535));
                        ui.end_row();
                        ui.label("输出目录");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.config.output_dir)
                                .desired_width(360.0),
                        );
                        ui.end_row();
                    });
                ui.label(format!("任务数预览：{}", self.config.task_count()));
                ui.label(format!("只读时序（执行与校验一致）：{}", timing_label()));
                ui.label("说明：sweep.py 的逐窗校验与 vsl_observe 重放只支持该标准时序，故此处不可改。");
                ui.label("说明：需求种子 default 或十进制 u64（如 0 与 default 不同）；交互种子与 Python 种子分别独立。");
                ui.label("流程：sweep → analyze --replay → analyze；计划与日志在 attempt 根，数据在 data/ 子目录。");
                ui.label("预计产物：每个任务 task.json + 日志；汇总 cases.csv / summary.csv / analysis.json / dashboard.html");
                ui.separator();
                ui.horizontal(|ui| {
                    let active = self.state.is_active();
                    if ui.add_enabled(!active, egui::Button::new("启动")).clicked() {
                        start_requested = true;
                    }
                    if ui.add_enabled(active, egui::Button::new("暂停")).clicked() {
                        pause_requested = true;
                    }
                    if ui.add_enabled(active, egui::Button::new("取消")).clicked() {
                        cancel_requested = true;
                    }
                    if ui
                        .add_enabled(self.can_resume(), egui::Button::new("继续当前 attempt"))
                        .clicked()
                    {
                        resume_requested = true;
                    }
                    let can_retry = !active && self.state != ExperimentState::Idle;
                    if ui.add_enabled(can_retry, egui::Button::new("重试（新 attempt）")).clicked() {
                        retry_requested = true;
                    }
                    if ui
                        .add_enabled(self.result_path().is_some(), egui::Button::new("打开结果"))
                        .clicked()
                    {
                        open_requested = true;
                    }
                });
                ui.small("暂停保留当前 attempt 与已完成任务；继续当前 attempt 复用已完成任务并重跑未完成任务；重试总是新建 attempt");
                ui.separator();
                ui.label(format!(
                    "状态：{} · attempt {} · 进度 {}/{}（失败 {}）",
                    self.state.label(),
                    self.attempt,
                    self.progress.done,
                    self.progress.total,
                    self.progress.failed
                ));
                if let Some(dir) = &self.attempt_dir {
                    ui.label(format!("输出：{}", dir.display()));
                }
                if !self.progress.current.is_empty() {
                    ui.label(format!("当前：{}", self.progress.current));
                }
                if !self.detail.is_empty() {
                    ui.label(format!("详情：{}", self.detail));
                }
                if let Some(err) = &self.last_error {
                    ui.colored_label(egui::Color32::from_rgb(255, 110, 110), err);
                }
                if !self.log_tail.is_empty() {
                    ui.separator();
                    ui.label("运行日志（末尾）");
                    egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                        for line in &self.log_tail {
                            ui.monospace(line);
                        }
                    });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("历史尝试（保留原尝试与失败原因）");
                    if ui.button("刷新历史").clicked() {
                        refresh_history_requested = true;
                    }
                    ui.small(format!("{} 个", self.history.len()));
                });
                if self.history.is_empty() {
                    ui.small("暂无历史 attempt");
                } else {
                    egui::ScrollArea::vertical().max_height(170.0).show(ui, |ui| {
                        for item in &self.history {
                            let color = match item.state {
                                ExperimentState::Done => egui::Color32::from_rgb(130, 210, 140),
                                ExperimentState::Paused => egui::Color32::from_rgb(255, 200, 90),
                                ExperimentState::Failed => egui::Color32::from_rgb(255, 110, 110),
                                _ => egui::Color32::from_gray(180),
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.colored_label(
                                    color,
                                    format!("attempt {} · {}", item.attempt, item.state.label()),
                                );
                                ui.label(format!(
                                    "进度 {}/{}（失败 {}）",
                                    item.progress.done, item.progress.total, item.progress.failed
                                ));
                            });
                            if let Some(failure) = &item.failure {
                                ui.small(format!("失败/详情：{failure}"));
                            }
                            ui.small(format!("路径：{}", item.path.display()));
                        }
                    });
                }
            });
        self.visible = open;
        if start_requested {
            if let Err(err) = self.start(Some(ctx)) {
                self.last_error = Some(err);
            }
        }
        if pause_requested {
            self.pause();
        }
        if cancel_requested {
            self.cancel();
        }
        if resume_requested {
            if let Err(err) = self.resume(Some(ctx)) {
                self.last_error = Some(err);
            }
        }
        if retry_requested {
            if let Err(err) = self.retry(Some(ctx)) {
                self.last_error = Some(err);
            }
        }
        if open_requested {
            if let Err(err) = self.open_result() {
                self.last_error = Some(err);
            }
        }
        if refresh_history_requested {
            self.refresh_history();
        }
        network_demand_requested
    }

    /// 将保存的任意路网需求派生副本接入当前需求模式计划。
    pub fn attach_network_path(&mut self, path: PathBuf) {
        if self.config.scenario_mode() {
            return;
        }
        self.config.net_path = path.display().to_string();
        self.last_error = None;
        self.detail = format!("已将 {} 设为需求基准，保留已选倍率", path.display());
    }
}

fn toggle_i32(list: &mut Vec<i32>, value: i32) {
    if let Some(pos) = list.iter().position(|v| *v == value) {
        list.remove(pos);
    } else {
        list.push(value);
        list.sort_unstable();
    }
}

fn toggle_seed(list: &mut Vec<String>, value: &str) {
    if let Some(pos) = list.iter().position(|v| v == value) {
        list.remove(pos);
    } else {
        list.push(value.to_string());
        let seed_order = &plan_defaults().seeds;
        let order = |seed: &str| {
            seed_order.iter().position(|candidate| candidate.as_str() == seed).unwrap_or(99)
        };
        list.sort_by_key(|s| order(s));
    }
}

fn read_log_tail(path: &Path, max_lines: usize) -> Vec<String> {
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return Vec::new(),
    };
    let mut buf = Vec::new();
    // 日志可能很大：只读末尾 16 KiB。
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    if len > 16 * 1024 {
        use std::io::Seek;
        if file.seek(std::io::SeekFrom::End(-(16 * 1024) as i64)).is_ok() {
            let _ = file.read_to_end(&mut buf);
        }
    } else {
        let _ = file.read_to_end(&mut buf);
    }
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| line.trim_end().to_string())
        .filter(|line| !line.is_empty())
        .collect();
    if lines.len() > max_lines {
        lines = lines.split_off(lines.len() - max_lines);
    }
    lines
}

#[cfg(test)]
mod tests;
