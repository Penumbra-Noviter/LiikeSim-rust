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
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::{Value, json};

pub const DEMANDS: [i32; 3] = [75, 100, 125];
pub const SPEEDS: [i32; 6] = [60, 70, 80, 90, 100, 108];
pub const SEEDS: [&str; 3] = ["default", "7", "17"];
pub const TIMING_LABEL: &str =
    "预热 180 s · 步长 0.1 s · 控制周期 30 s · 总时长 3600 s · 统计出口 路段 4 · 初速 108 km/h";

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
}

impl Default for ExperimentConfig {
    fn default() -> Self {
        Self {
            demands: DEMANDS.to_vec(),
            speeds: SPEEDS.to_vec(),
            seeds: SEEDS.iter().map(|s| s.to_string()).collect(),
            python_seed: 42,
            demand_seed: "default".to_string(),
            repeats: 1,
            output_dir: "runs/vsl-gui".to_string(),
            jobs: 1,
            port: 7210,
        }
    }
}

impl ExperimentConfig {
    /// 预计任务数 = 需求 × 限速 × 种子 × 重复。
    pub fn task_count(&self) -> usize {
        self.demands.len() * self.speeds.len() * self.seeds.len() * self.repeats.max(1) as usize
    }

    /// 本地校验；输出中文错误串，不触碰文件系统。
    pub fn validate(&self) -> Result<(), String> {
        if self.demands.is_empty() {
            return Err("至少选择一个需求倍率".into());
        }
        if self.demands.iter().any(|d| !DEMANDS.contains(d)) {
            return Err("需求倍率只能是 75 / 100 / 125".into());
        }
        if self.speeds.is_empty() {
            return Err("至少选择一个限速档位".into());
        }
        if self.speeds.iter().any(|v| !SPEEDS.contains(v)) {
            return Err("限速档位只能是 60/70/80/90/100/108 km/h".into());
        }
        if self.seeds.is_empty() {
            return Err("至少选择一个交互种子".into());
        }
        if self.seeds.iter().any(|s| !SEEDS.contains(&s.as_str())) {
            return Err("交互种子只能是 default / 7 / 17".into());
        }
        for (label, list) in [("需求", &self.demands), ("限速", &self.speeds)] {
            let mut seen = std::collections::BTreeSet::new();
            if list.iter().any(|v| !seen.insert(*v)) {
                return Err(format!("{label}存在重复选择"));
            }
        }
        if self.repeats == 0 || self.repeats > 20 {
            return Err("重复数须在 1..20".into());
        }
        if self.python_seed < 0 || self.python_seed > u32::MAX as i64 {
            return Err("Python 种子须在 0..=4294967295".into());
        }
        if self.jobs == 0 || self.jobs > 12 {
            return Err("并发上限须在 1..12".into());
        }
        if self.port < 1024 {
            return Err("端口须 ≥ 1024".into());
        }
        if self.output_dir.trim().is_empty() {
            return Err("输出目录不能为空".into());
        }
        if !valid_demand_seed(&self.demand_seed) {
            return Err(
                "需求种子须为 default 或无前导零的十进制 u64（0..=18446744073709551615）".into(),
            );
        }
        Ok(())
    }

    /// 与 `benchmarks/vsl/sweep.py::load_plan` 同字段的计划 JSON。
    pub fn plan_json(&self, experiment_id: &str) -> Value {
        json!({
            "schema_version": 1,
            "experiment_id": experiment_id,
            "template": "highM",
            "engine": "rust",
            "demands": self.demands,
            "seeds": self.seeds,
            "speeds": self.speeds,
            "repeats": self.repeats,
            "client_seed": self.python_seed,
            "demand_seed": self.demand_seed,
            "timing": {
                "time_step": 0.1,
                "preheat": 180,
                "ctr_period": 30,
                "max_sim_time": 3600,
                "throughput_edge": 4,
                "init_speed": 108,
                "fixed": true
            }
        })
    }
}

/// ADR-23：需求种子只接受 `"default"` 或规范十进制 u64 字符串（保留 `"0"` 与 default 的区别）。
pub fn valid_demand_seed(value: &str) -> bool {
    if value == "default" || value == "0" {
        return true;
    }
    if value.is_empty() || value.len() > 20 || value.starts_with('0') {
        return false;
    }
    value.bytes().all(|b| b.is_ascii_digit()) && value.parse::<u64>().is_ok()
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
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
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

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 生产启动描述：写计划后依次调用 `sweep.py --plan`、`analyze.py --replay` 与 `analyze.py`。
pub fn build_launch(config: &ExperimentConfig, attempt: u64) -> Result<ExperimentLaunch, String> {
    config.validate()?;
    let root = repo_root();
    let sweep_script = root.join("benchmarks/vsl/sweep.py");
    let analyze_script = root.join("benchmarks/vsl/analyze.py");
    if !sweep_script.is_file() || !analyze_script.is_file() {
        return Err(format!(
            "找不到实验脚本：{} / {}（需在仓库工作区内运行 GUI）",
            sweep_script.display(),
            analyze_script.display()
        ));
    }
    let base = if Path::new(&config.output_dir).is_absolute() {
        PathBuf::from(&config.output_dir)
    } else {
        root.join(&config.output_dir)
    };
    let attempt_dir = base.join(format!("attempt-{attempt}"));
    let data_dir = attempt_dir.join("data");
    let plan_path = attempt_dir.join("plan.json");
    let python = std::env::var("LIIKESIM_GUI_PYTHON").unwrap_or_else(|_| "python".to_string());
    let plan_json = config.plan_json(&format!("gui-attempt-{attempt}")).to_string();
    Ok(ExperimentLaunch {
        attempt,
        attempt_dir: attempt_dir.clone(),
        data_dir: data_dir.clone(),
        plan_json,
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

#[derive(Debug, Clone, Copy)]
enum RunnerCommand {
    Cancel,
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
    ) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let join = thread::Builder::new()
            .name("liikesim-experiment".to_string())
            .spawn(move || runner_main(launch, event_tx, cmd_rx, notify))
            .ok();
        Self { cmd_tx, event_rx, join }
    }

    fn cancel(&self) {
        let _ = self.cmd_tx.send(RunnerCommand::Cancel);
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
    let mut progress = ExperimentProgress {
        total: fallback_total,
        ..ExperimentProgress::default()
    };
    if let Ok(text) = fs::read_to_string(data_dir.join("manifest.json")) {
        if let Ok(manifest) = serde_json::from_str::<Value>(&text) {
            if let Some(expected) = manifest.get("expected").and_then(Value::as_u64) {
                progress.total = expected as usize;
            }
        }
    }
    let Ok(text) = fs::read_to_string(data_dir.join("progress.jsonl")) else {
        return progress;
    };
    let mut statuses: HashMap<String, String> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let kind = event.get("event").and_then(Value::as_str).unwrap_or("");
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
            if let Some(detail) = event.get("detail").and_then(Value::as_str) {
                if !detail.is_empty() {
                    progress.detail = detail.to_string();
                }
            }
        } else if kind == "run" {
            if let Some(detail) = event.get("detail").and_then(Value::as_str) {
                progress.detail = detail.to_string();
            }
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
    progress
}

enum PhaseOutcome {
    Exited(i32),
    Cancelled,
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
    send_event(
        &tx,
        attempt,
        ExperimentState::Running,
        ExperimentProgress { total: launch.fallback_total, ..ExperimentProgress::default() },
        "启动 sweep",
        &notify,
    );
    match run_phase(
        &launch.sweep_program,
        &launch.sweep_args,
        &launch.sweep_env,
        &launch.cwd,
        &launch.attempt_dir,
        attempt,
        ExperimentState::Running,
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
        PhaseOutcome::SpawnFailed(err) => {
            send_event(&tx, attempt, ExperimentState::Failed,
                       read_progress(&launch.data_dir, launch.fallback_total), err, &notify);
            return;
        }
        PhaseOutcome::Exited(code) if code != 0 => {
            send_event(&tx, attempt, ExperimentState::Failed,
                       read_progress(&launch.data_dir, launch.fallback_total),
                       format!("sweep 退出码 {code}"), &notify);
            return;
        }
        PhaseOutcome::Exited(_) => {}
    }
    send_event(
        &tx,
        attempt,
        ExperimentState::Replaying,
        read_progress(&launch.data_dir, launch.fallback_total),
        "回放观察器（逐窗）",
        &notify,
    );
    match run_phase(
        &launch.replay_program,
        &launch.replay_args,
        &launch.replay_env,
        &launch.cwd,
        &launch.attempt_dir,
        attempt,
        ExperimentState::Replaying,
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
        PhaseOutcome::SpawnFailed(err) => {
            send_event(&tx, attempt, ExperimentState::Failed,
                       read_progress(&launch.data_dir, launch.fallback_total), err, &notify);
            return;
        }
        PhaseOutcome::Exited(code) if code != 0 => {
            send_event(&tx, attempt, ExperimentState::Failed,
                       read_progress(&launch.data_dir, launch.fallback_total),
                       format!("replay 退出码 {code}"), &notify);
            return;
        }
        PhaseOutcome::Exited(_) => {}
    }
    send_event(
        &tx,
        attempt,
        ExperimentState::Validating,
        read_progress(&launch.data_dir, launch.fallback_total),
        "逐窗校验与汇总",
        &notify,
    );
    match run_phase(
        &launch.analyze_program,
        &launch.analyze_args,
        &launch.analyze_env,
        &launch.cwd,
        &launch.attempt_dir,
        attempt,
        ExperimentState::Validating,
        &tx,
        &rx,
        &notify,
        &launch,
    ) {
        PhaseOutcome::Cancelled => {
            send_event(&tx, attempt, ExperimentState::Cancelled,
                       read_progress(&launch.data_dir, launch.fallback_total), "已取消", &notify);
        }
        PhaseOutcome::SpawnFailed(err) => {
            send_event(&tx, attempt, ExperimentState::Failed,
                       read_progress(&launch.data_dir, launch.fallback_total), err, &notify);
        }
        PhaseOutcome::Exited(code) if code != 0 => {
            send_event(&tx, attempt, ExperimentState::Failed,
                       read_progress(&launch.data_dir, launch.fallback_total),
                       format!("analyze 退出码 {code}"), &notify);
        }
        PhaseOutcome::Exited(_) => {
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
    }
}

/// 实验任务面板状态（配置、进度、日志尾巴与后台句柄）。
pub struct ExperimentPanel {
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
}

impl Default for ExperimentPanel {
    fn default() -> Self {
        Self {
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
        let attempt = self.next_attempt + 1;
        let launch = build_launch(&self.config, attempt)?;
        self.start_launch(launch, ctx)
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
        self.state = ExperimentState::Queued;
        let notify: Option<Arc<dyn Fn() + Send + Sync>> = ctx.map(|ctx| {
            let ctx = ctx.clone();
            Arc::new(move || ctx.request_repaint()) as Arc<dyn Fn() + Send + Sync>
        });
        self.runner = Some(RunnerHandle::spawn(launch, notify));
        Ok(())
    }

    pub fn retry(&mut self, ctx: Option<&egui::Context>) -> Result<(), String> {
        if self.state.is_active() {
            return Err("运行中不能重试，请先取消".into());
        }
        self.start(ctx)
    }

    pub fn cancel(&mut self) {
        if let Some(runner) = &self.runner {
            runner.cancel();
        }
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
        if let Some(runner) = &self.runner {
            while let Ok(event) = runner.try_recv() {
                events.push(event);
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

    pub fn window_ui(&mut self, ctx: &egui::Context) {
        if !self.visible {
            return;
        }
        let mut open = self.visible;
        let mut start_requested = false;
        let mut cancel_requested = false;
        let mut retry_requested = false;
        let mut open_requested = false;
        egui::Window::new("实验任务")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.label("模板：highM 合流路网（固定）");
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("需求倍率");
                    for value in DEMANDS {
                        let selected = self.config.demands.contains(&value);
                        if ui.selectable_label(selected, format!("{value}%")).clicked() {
                            toggle_i32(&mut self.config.demands, value);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("限速档位");
                    for value in SPEEDS {
                        let selected = self.config.speeds.contains(&value);
                        if ui.selectable_label(selected, format!("{value} km/h")).clicked() {
                            toggle_i32(&mut self.config.speeds, value);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("交互种子");
                    for value in SEEDS {
                        let selected = self.config.seeds.iter().any(|s| s == value);
                        if ui.selectable_label(selected, value).clicked() {
                            toggle_seed(&mut self.config.seeds, value);
                        }
                    }
                });
                egui::Grid::new("experiment_config_grid")
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.label("Python 种子");
                        ui.add(egui::DragValue::new(&mut self.config.python_seed).range(0..=u32::MAX));
                        ui.end_row();
                        ui.label("需求种子");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.config.demand_seed)
                                .desired_width(200.0),
                        );
                        ui.end_row();
                        ui.label("重复数");
                        ui.add(egui::DragValue::new(&mut self.config.repeats).range(1..=20));
                        ui.end_row();
                        ui.label("并发上限");
                        ui.add(egui::DragValue::new(&mut self.config.jobs).range(1..=12));
                        ui.end_row();
                        ui.label("端口");
                        ui.add(egui::DragValue::new(&mut self.config.port).range(1024..=65535));
                        ui.end_row();
                        ui.label("输出目录");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.config.output_dir)
                                .desired_width(360.0),
                        );
                        ui.end_row();
                    });
                ui.label(format!("任务数预览：{}", self.config.task_count()));
                ui.label(format!("只读时序（执行与校验一致）：{TIMING_LABEL}"));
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
                    if ui.add_enabled(active, egui::Button::new("取消")).clicked() {
                        cancel_requested = true;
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
            });
        self.visible = open;
        if start_requested {
            if let Err(err) = self.start(Some(ctx)) {
                self.last_error = Some(err);
            }
        }
        if cancel_requested {
            self.cancel();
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
        let order = |seed: &str| SEEDS.iter().position(|s| *s == seed).unwrap_or(99);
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
