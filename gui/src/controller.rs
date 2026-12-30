//! 仿真 worker 与 GUI 之间的只读控制契约。
//!
//! 核心约束（见 `.scratch/gui-g0-g1/SPEC.md` §1）：
//! - 仿真回合（内核 + 结果记账）归回合 owner `SimRound` 独占（`WorkerCore.round`）：
//!   GUI 不持有 `Simulator` 引用，也不加锁渲染；步进/记账、复位、替换内核、导出都经 owner；
//! - `seq` 由 worker 单独拥有（`view_frame(seq)` 的调用方自增语义落在 [`WorkerCore`]）；
//! - `Reset` 语义固定：`seq = 0`、`epoch += 1`、`playing = false`、静态视图重建并重发；
//!   旧 epoch 的延迟帧由消费者按 `epoch` 丢弃。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use liikesim_rs::network::{load_network, Network};
#[cfg(test)]
use liikesim_rs::result::ResultRecorder;
use liikesim_rs::sim::view::{FrameView, StaticView};
use liikesim_rs::sim::{SimConfig, Simulator};
use liikesim_rs::sim_round::SimRound;

use crate::control::{self, RuntimeOp};
use crate::timespace::TimeSpaceRecorder;

/// 速度倍率下限。
pub const MIN_SPEED: f64 = 0.25;
/// 速度倍率上限（原版最高 60 倍）。
pub const MAX_SPEED: f64 = 60.0;
/// 默认速度倍率（1x）。
pub const DEFAULT_SPEED: f64 = 1.0;
/// 高倍速下两次帧发布的最小间隔（秒，≈60 fps 上限）。
///
/// 帧发布与物理步进解耦：到点的物理步按 [`steps_due`] 批量推进，但最多每 16 ms 发一帧，
/// 避免 60x 时每 1.67 ms 往 GUI 通道塞一帧把渲染线程拖垮。
pub const MIN_FRAME_INTERVAL_SECS: f64 = 0.016;
/// 单次调度循环最多连续补跑的物理步数（落后时的追帧上限，防追帧螺旋）。
pub const MAX_STEPS_PER_TICK: usize = 64;

/// GUI 下发给 worker 的命令。
#[derive(Debug, Clone, PartialEq)]
pub enum SimCommand {
    /// 以当前速度倍率推进仿真。
    Play,
    /// 暂停（保留当前帧）。
    Pause,
    /// 推进一个物理步且不改变播放状态（暂停态单步后仍暂停）。
    Step,
    /// 复位：重置回合（内核与结果记账同清，经 `SimRound::reset`），seq 归零、epoch 加一、暂停。
    Reset,
    /// 设置速度倍率（自动 clamp 到 `[MIN_SPEED, MAX_SPEED]`）。
    SetSpeed(f64),
    /// 原子切换路网：加载成功才替换回合内核并清账（`SimRound::replace_sim`，沿用当前 dt 与
    /// 构造时的 `SimConfig`），`seq = 0`、`epoch += 1`、暂停、清 finished，重发
    /// `Static { origin: Load(request) }` + `Frame`；加载失败保持当前仿真与 epoch/seq 不变，
    /// 回 `LoadFailed { request, message }`（`request` 由调用方分配，用于把结果配对到该次请求）。
    LoadNetwork {
        /// 调用方分配的加载请求标识（只需在单个 `GuiApp` 生命周期内唯一）。
        request: u64,
        /// 待加载的路网文件路径。
        path: PathBuf,
    },
    /// 请求 worker 线程退出。
    Shutdown,
    /// 运行期控制操作（信号/车道/RSU/障碍物/行人）：由 worker 在独占的 `Simulator` 上执行，
    /// 回一条 `WorkerEvent::ControlResult`（成功附同 seq 刷新帧）。
    Control(RuntimeOp),
    /// 把当前结果记账导出到指定目录（经 `SimRound::export_results`，与 socket
    /// `showSimulationResult` 共用 `result_api` 的同一 handler），回一条 `WorkerEvent::ExportResult`；
    /// 不推进仿真、不改 seq。
    /// `epoch`/`seq` 是用户所见结果快照的标识：与 worker 当前不一致时拒绝导出（防混用时刻）。
    ExportResults {
        dir: PathBuf,
        epoch: u64,
        seq: u64,
    },
    /// 请求结果快照与六类图数据（只读；不推进仿真、不改 seq）。
    RefreshResults,
}

/// worker 向外发布的只读运行状态（随帧/状态事件携带）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkerState {
    /// 复位代数（每次 Reset 加一；旧 epoch 帧应被丢弃）。
    pub epoch: u64,
    /// 当前帧序号（worker 拥有；Reset 后归零）。
    pub seq: u64,
    /// 是否处于播放态（到达 end_time 或 Reset/Step 后为 false）。
    pub playing: bool,
    /// 当前速度倍率。
    pub speed: f64,
    /// 仿真时刻（秒，`Simulator::current_time()`）。
    pub sim_time: f64,
    /// 当前在网车辆数。
    pub vehicle_count: usize,
    /// 仿真步长（秒）。
    pub dt: f64,
    /// 路网结束时刻（秒；0 表示不自动暂停）。
    pub end_time: f64,
    /// 是否已到达 end_time（到达后不再推进，直到 Reset）。
    pub finished: bool,
}

/// 一帧只读视图 + 构建耗时 + worker 状态。
#[derive(Debug, Clone, PartialEq)]
pub struct FrameEnvelope {
    /// 复位代数（与 `state.epoch` 相同，单列方便消费者过滤）。
    pub epoch: u64,
    /// 只读帧视图（`view_frame(seq)` 的产物）。
    pub view: Arc<FrameView>,
    /// 构建该帧的 `view_frame` 耗时（微秒）。
    pub build_us: u64,
    /// 该帧对应的 worker 状态。
    pub state: WorkerState,
}

/// 静态视图的来源。
///
/// GUI 用它把「哪一次加载成功了」与「Reset / 启动重发的同一视图」分开：
/// `Static` 事件本身只带 epoch，而 `Reset` 与 `LoadNetwork` **都会**抬 epoch，
/// 只凭 epoch 无法确认是哪条命令的产物（连续加载 A→B 时 A 的 Static 会误确认 B）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaticOrigin {
    /// worker 启动时对 `--net` 的首次加载。
    Initial,
    /// `SimCommand::Reset` 后的重发（路网未换）。
    Reset,
    /// `SimCommand::LoadNetwork { request, .. }` 成功后的新视图。
    Load(u64),
}

/// worker 发往 GUI 的事件。
#[derive(Debug, Clone, PartialEq)]
pub enum WorkerEvent {
    /// 静态视图（初始加载、Reset 后重发，或一次成功的 LoadNetwork）。
    Static {
        /// 所属复位代数。
        epoch: u64,
        /// 只读静态视图。
        view: Arc<StaticView>,
        /// 本视图的来源（区分启动 / Reset / 某次加载请求）。
        origin: StaticOrigin,
    },
    /// 一帧运行期状态。
    Frame(FrameEnvelope),
    /// 状态变化（Play/Pause/Reset/SetSpeed/到达 end_time）。
    Status(WorkerState),
    /// 加载路网或运行期错误（GUI 显示，不退出）。
    Error(String),
    /// 一次 `LoadNetwork` 请求失败：携带原请求标识，调用方可只处理该次请求的错误
    /// （旧仿真是原样保留的）。
    LoadFailed {
        /// 失败的那次加载请求标识。
        request: u64,
        /// worker 侧加载错误文本。
        message: String,
    },
    /// 运行期控制结果：`ok` 为协议成功判据；成功时 `refresh` 为**同 epoch / 同 seq** 的
    /// 重投影帧（不推进仿真、不递增 seq），供暂停态立即显示控制效果；失败时为 `None`。
    ControlResult {
        /// 所属复位代数。
        epoch: u64,
        /// 当前帧序号（不因控制改变）。
        seq: u64,
        /// 执行的操作。
        op: RuntimeOp,
        /// 是否成功。
        ok: bool,
        /// 协议原文（成功串或失败串）。
        message: String,
        /// 成功时的同 seq 刷新帧。
        refresh: Option<FrameEnvelope>,
    },
    /// 结果导出结果：`message` 为底层协议文本（非过期时为主库 R1 成功串；过期快照为拒绝原因），
    /// `files` 只列本次写成的结果文件路径（回执写入顺序；目录为相对时保留相对），
    /// `failures` 为本次逐项写盘失败原因（socket 协议仍按 R1 回成功串）。GUI 展示状态由
    /// `ResultsPanel::set_export_result` 按成功/失败数派生。
    ExportResult {
        /// 所属复位代数。
        epoch: u64,
        /// 当前帧序号（不因导出改变）。
        seq: u64,
        /// 主库 `showSimulationResult` 返回文本（非过期时恒为 R1 成功串）或过期快照拒绝原因。
        message: String,
        /// 本次写成结果文件路径（按回执写入顺序：队列、轨迹）。
        files: Vec<String>,
        /// 本次写盘失败原因（空 = 全部成功）。
        failures: Vec<String>,
    },
    /// 结果快照（`WorkerEvent::ResultSnapshot` 承载 `crate::results::ResultSnapshot`）。
    ResultSnapshot(crate::results::ResultSnapshot),
}

/// 把速度倍率钳到合法范围；非有限值回落 `DEFAULT_SPEED`。
pub fn clamp_speed(speed: f64) -> f64 {
    if !speed.is_finite() {
        return DEFAULT_SPEED;
    }
    speed.clamp(MIN_SPEED, MAX_SPEED)
}

/// 是否到达路网结束时刻（`end_time <= 0` 表示不自动暂停）。
pub fn reached_end(sim_time: f64, end_time: f64) -> bool {
    end_time > 0.0 && sim_time >= end_time
}

/// 单步调度间隔（秒）：`dt / speed`（非法值由调用方保证已 clamp/validate）。
pub fn step_interval_secs(speed: f64, dt: f64) -> f64 {
    let speed = clamp_speed(speed);
    let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.1 };
    dt / speed
}

/// 单步调度间隔：`dt / speed`（非法值由调用方保证已 clamp/validate）。
pub fn interval_for(speed: f64, dt: f64) -> Duration {
    Duration::from_secs_f64(step_interval_secs(speed, dt))
}

/// 本次调度循环应补跑的物理步数：`floor(elapsed / interval) + 1`，clamp 到 `1..=max_steps`。
///
/// `elapsed` 是「当前时刻 − 原定下一步截止时刻」的落后时长（秒）；非法入参回落 1 步。
pub fn steps_due(elapsed_secs: f64, interval: f64, max_steps: usize) -> usize {
    if max_steps == 0
        || !elapsed_secs.is_finite()
        || elapsed_secs < 0.0
        || !interval.is_finite()
        || interval <= 0.0
    {
        return 1;
    }
    let due = (elapsed_secs / interval).floor() as usize + 1;
    due.clamp(1, max_steps)
}

/// 把一次真实写盘回执映射为 GUI 导出事件：`files` 只取回执（保持写入顺序），
/// `failures` 原样带出；协议层 `message` 仍为固定成功串（socket R1 语义）。
fn export_result_event(
    epoch: u64,
    seq: u64,
    receipt: liikesim_rs::result_api::ExportReceipt,
) -> WorkerEvent {
    let files = receipt
        .files
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    WorkerEvent::ExportResult {
        epoch,
        seq,
        message: liikesim_rs::result_api::SUCCESS_TEXT.to_string(),
        files,
        failures: receipt.failures,
    }
}

/// 纯逻辑 worker 核心：持有回合 owner（`SimRound`：内核 + 结果记账）与 seq/epoch/播放态。
///
/// 线程封装见 [`WorkerHandle::spawn`]；本结构可独立单测（不需要窗口或 socket）。
/// 回合不变量（每步恰记一次、复位/替换同清、导出只读）由 [`SimRound`] 持有，本结构只做
/// GUI 的 seq/epoch/playing/speed/finished 调度与帧构建。
pub struct WorkerCore {
    /// 仿真回合 owner：内核 + 结果记账观察者（与服务端 `ServerState` 共用同一 owner 类型）。
    round: SimRound,
    /// 构造时的配置（`LoadNetwork` 重建 `Simulator` 时沿用，保证环境变量口径一致）。
    cfg: SimConfig,
    /// 速度时空网格采样器（GUI 侧累计，不进入主库结果输出；`Reset` 清样本、`LoadNetwork` 重建）。
    space_time: TimeSpaceRecorder,
    /// 入口积压历史：整秒桶 → 该秒末待入车辆数（`Simulator::deferred_total`）。
    pending: BTreeMap<i64, u32>,
    seq: u64,
    epoch: u64,
    playing: bool,
    speed: f64,
    finished: bool,
}

impl WorkerCore {
    /// 生产构造：按进程环境读取 `SimConfig`（与主库 `Simulator::new` 同口径）。
    pub fn new(net: Network, dt: f64) -> Self {
        Self::new_with_config(net, dt, &SimConfig::from_env())
    }

    /// 显式配置构造（测试用，避免进程环境变量干扰）。
    pub fn new_with_config(net: Network, dt: f64, cfg: &SimConfig) -> Self {
        let space_time = TimeSpaceRecorder::from_network(&net);
        Self {
            round: SimRound::new(Simulator::new_with_config(net, dt, cfg)),
            cfg: cfg.clone(),
            space_time,
            pending: BTreeMap::new(),
            seq: 0,
            epoch: 0,
            playing: false,
            speed: DEFAULT_SPEED,
            finished: false,
        }
    }

    /// 当前复位代数。
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// 当前帧序号（worker 拥有；Reset 后归零）。
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// 是否处于播放态。
    pub fn playing(&self) -> bool {
        self.playing
    }

    /// 当前速度倍率。
    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// 当前物理步长（秒）。
    pub fn dt(&self) -> f64 {
        self.round.with_sim(|sim| sim.dt())
    }

    /// 当前状态快照。
    pub fn state(&self) -> WorkerState {
        let (sim_time, vehicle_count, dt, end_time) = self.round.with_sim(|sim| {
            (
                sim.current_time(),
                sim.vehicles().len(),
                sim.dt(),
                sim.net().end_time,
            )
        });
        WorkerState {
            epoch: self.epoch,
            seq: self.seq,
            playing: self.playing,
            speed: self.speed,
            sim_time,
            vehicle_count,
            dt,
            end_time,
            finished: self.finished,
        }
    }

    /// 静态视图（`Simulator::view_static()` 的只读投影）。
    pub fn static_view(&self) -> StaticView {
        self.round.with_sim(|sim| sim.view_static())
    }

    /// 构建当前 seq 对应的帧（不推进仿真、不改 seq；只读）。
    pub fn build_frame(&self) -> FrameEnvelope {
        let started = Instant::now();
        let view = self.round.with_sim(|sim| sim.view_frame(self.seq));
        let elapsed = started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
        FrameEnvelope {
            epoch: self.epoch,
            view: Arc::new(view),
            build_us: elapsed,
            state: self.state(),
        }
    }

    /// 设置播放态；`finished` 后 Play 不生效。
    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing && !self.finished;
    }

    /// 设置速度倍率并返回 clamp 后的值。
    pub fn set_speed(&mut self, speed: f64) -> f64 {
        self.speed = clamp_speed(speed);
        self.speed
    }

    /// 推进一个物理步；已 `finished` 返回 `None`。
    ///
    /// seq 由本函数递增，调用方不参与（`view_frame(seq)` 的 seq 唯一来源）。
    pub fn step_once(&mut self) -> Option<FrameEnvelope> {
        self.step_batch(1)
    }

    /// 连续推进 `steps` 个物理步（**不构建帧**）；到达 `end_time` 立即停止并置
    /// `finished`/暂停；返回实际推进的步数（已 `finished` 或 `steps == 0` 返回 0）。
    ///
    /// 每步经 [`SimRound::step_and_record`]（内核一步 + 恰好一次 `record_step`）+ `seq += 1`
    /// （seq 是物理步计数，不是帧计数）。
    pub fn advance_steps(&mut self, steps: usize) -> usize {
        if self.finished || steps == 0 {
            return 0;
        }
        let mut ran = 0usize;
        for _ in 0..steps {
            self.round.step_and_record();
            self.seq += 1;
            ran += 1;
            let space_time = &mut self.space_time;
            let pending = &mut self.pending;
            let ended = self.round.with_sim(|sim| {
                let time = sim.current_time();
                space_time.sample_step(sim);
                if time.is_finite() && time >= 0.0 {
                    pending.insert(time.floor() as i64, sim.deferred_total());
                }
                reached_end(time, sim.net().end_time)
            });
            if ended {
                self.finished = true;
                self.playing = false;
                break;
            }
        }
        ran
    }

    /// 连续推进 `steps` 个物理步并构建**一帧**；已 `finished` 或 `steps == 0` 返回 `None`。
    ///
    /// 高倍速调度用 [`Self::advance_steps`] 批量补步、只在帧节流放行时调用 [`Self::build_frame`]，
    /// 避免为被丢弃的显示帧白跑投影；本方法是「推进 + 构建」的便捷组合。
    pub fn step_batch(&mut self, steps: usize) -> Option<FrameEnvelope> {
        if self.advance_steps(steps) == 0 {
            return None;
        }
        Some(self.build_frame())
    }

    /// 原子切换路网：成功 = 用新路网重建 `Simulator`（沿用当前 dt 与构造时的 `SimConfig`）、
    /// `seq = 0`、`epoch += 1`、暂停、清 finished；失败 = 返回 `Err` 且**不改动任何状态**
    /// （epoch / seq / 当前仿真 / 播放态全部保持原位）。
    pub fn load_network(&mut self, path: &std::path::Path) -> Result<(StaticView, FrameEnvelope), String> {
        // 先在局部变量里完成解析与构造：任何一步失败都不触碰 self。
        let net = liikesim_rs::network::load_network(path)?;
        let space_time = TimeSpaceRecorder::from_network(&net);
        let dt = self.round.with_sim(|sim| sim.dt());
        let new_sim = Simulator::new_with_config(net, dt, &self.cfg);
        self.round.replace_sim(new_sim);
        self.space_time = space_time;
        self.pending.clear();
        self.seq = 0;
        self.epoch += 1;
        self.playing = false;
        self.finished = false;
        let static_view = self.round.with_sim(|sim| sim.view_static());
        let frame = self.build_frame();
        Ok((static_view, frame))
    }

    /// 在独占的 `Simulator` 上执行一条运行期控制操作，返回 `ControlResult` 事件。
    ///
    /// 语义：成功 = `ok=true` + 同 epoch/同 seq 的刷新帧（不推进时间、不递增 seq、不改
    /// `playing`/`finished`），并按 sim 信号指纹刷新 recorder 派生表（不记账）；失败 =
    /// `ok=false` + `refresh=None`，协议原文照抄、旧派生表保留。
    pub fn apply_control(&mut self, op: RuntimeOp) -> WorkerEvent {
        let outcome = self.round.with_sim(|sim| {
            let outcome = control::execute(sim, &op);
            if outcome.ok {
                self.round
                    .with_recorder(|rec| rec.refresh_static_tables(sim));
            }
            outcome
        });
        let refresh = if outcome.ok {
            Some(self.build_frame())
        } else {
            None
        };
        WorkerEvent::ControlResult {
            epoch: self.epoch,
            seq: self.seq,
            op,
            ok: outcome.ok,
            message: outcome.message,
            refresh,
        }
    }

    /// 复位：重置回合（`SimRound::reset` 同时清内核与记账）、`seq = 0`、`epoch += 1`、暂停、
    /// 清除 finished；返回新的静态视图与 seq=0 的帧（旧 epoch 帧由消费者按 epoch 丢弃）。
    pub fn reset(&mut self) -> (StaticView, FrameEnvelope) {
        self.round.reset();
        self.space_time.clear();
        self.pending.clear();
        self.seq = 0;
        self.epoch += 1;
        self.playing = false;
        self.finished = false;
        let static_view = self.round.with_sim(|sim| sim.view_static());
        let frame = self.build_frame();
        (static_view, frame)
    }

    /// 导出当前结果记账：经 `SimRound::export_results_with_receipt`（与 socket
    /// `showSimulationResult` 共用 `result_api` 落盘实现），回执只列本次真实写成的文件并附失败原因。
    ///
    /// 不推进仿真、不改 seq/epoch。socket 协议仍按 R1 在写盘失败时回成功串；
    /// 此处的 `message` 保留底层协议文本，`files`/`failures` 供 GUI 按回执如实展示本次写盘结果
    /// （`files` 按回执写入顺序，目录为相对时保留相对路径）。
    pub fn export_results(
        &mut self,
        dir: &Path,
        expected_epoch: u64,
        expected_seq: u64,
    ) -> WorkerEvent {
        if self.epoch != expected_epoch || self.seq != expected_seq {
            return WorkerEvent::ExportResult {
                epoch: self.epoch,
                seq: self.seq,
                message: format!(
                    "结果快照已过期（快照 epoch {} seq {}，当前 epoch {} seq {}），请刷新后再导出",
                    expected_epoch, expected_seq, self.epoch, self.seq
                ),
                files: Vec::new(),
                failures: Vec::new(),
            };
        }
        let receipt = self.round.export_results_with_receipt(dir);
        export_result_event(self.epoch, self.seq, receipt)
    }

    /// 构建结果快照（不推进仿真、不改 seq、不追加样本；读取前按信号指纹刷新派生表缓存）。
    ///
    /// 持 sim 守卫时嵌套取 recorder（锁序 sim → recorder，与 `SimRound` 的 I5 同序）。
    pub fn result_snapshot(&mut self) -> WorkerEvent {
        let space_time = self.space_time.snapshot();
        let pending_series: Vec<[f64; 2]> = self
            .pending
            .iter()
            .map(|(&sec, &pending)| [sec as f64, f64::from(pending)])
            .collect();
        let mut snapshot = self.round.with_sim(|sim| {
            self.round.with_recorder(|rec| {
                rec.refresh_static_tables(sim);
                crate::results::build_snapshot(
                    self.epoch,
                    self.seq,
                    sim,
                    rec.queue_rows(),
                    rec.trajectory_row_count(),
                    rec.stats(),
                )
            })
        });
        snapshot.space_time = space_time;
        snapshot.pending_series = pending_series;
        WorkerEvent::ResultSnapshot(snapshot)
    }

    /// 测试用：经作用域访问写回合内核（`with_sim`，独占访问；生产代码不暴露直借）。
    #[cfg(test)]
    pub(crate) fn with_sim_for_test<R>(&mut self, f: impl FnOnce(&mut Simulator) -> R) -> R {
        self.round.with_sim(f)
    }

    /// 测试用：经作用域访问读取记账器（验证复位清空与步进记账；生产代码不暴露直借）。
    #[cfg(test)]
    pub(crate) fn with_recorder_for_test<R>(&mut self, f: impl FnOnce(&mut ResultRecorder) -> R) -> R {
        self.round.with_recorder(f)
    }

    /// 测试用：NMV 运行时当前个体数（未绑定时 `None`；经回合 owner 的作用域访问读投影，
    /// 不暴露 `&NmvRuntime` 引用以防守卫逃逸）。
    #[cfg(test)]
    pub(crate) fn nmv_agent_count(&self) -> Option<usize> {
        self.round.with_sim(|sim| sim.nmv().map(|n| n.agent_count()))
    }
}

/// 把一条命令应用到核心并返回要发出的事件 + 是否请求退出。
///
/// 抽成纯函数便于单测 `Reset`/`Step`/`SetSpeed` 的事件序列与状态语义。
pub fn apply_command(core: &mut WorkerCore, cmd: SimCommand) -> (Vec<WorkerEvent>, bool) {
    match cmd {
        SimCommand::Play => {
            core.set_playing(true);
            (vec![WorkerEvent::Status(core.state())], false)
        }
        SimCommand::Pause => {
            core.set_playing(false);
            let state = core.state();
            // 帧节流下最近一帧可能被丢弃：Pause 补发当前 seq 的帧，保证显示与 Status.seq 一致。
            let frame = core.build_frame();
            (vec![WorkerEvent::Status(state), WorkerEvent::Frame(frame)], false)
        }
        SimCommand::Step => {
            // 单步不改变 playing：暂停态单步后仍暂停，播放态也保持播放。
            match core.step_once() {
                Some(frame) => (vec![WorkerEvent::Frame(frame)], false),
                None => (vec![WorkerEvent::Status(core.state())], false),
            }
        }
        SimCommand::Reset => {
            let (static_view, frame) = core.reset();
            let epoch = frame.epoch;
            (
                vec![
                    WorkerEvent::Static {
                        epoch,
                        view: Arc::new(static_view),
                        origin: StaticOrigin::Reset,
                    },
                    WorkerEvent::Frame(frame),
                ],
                false,
            )
        }
        SimCommand::SetSpeed(speed) => {
            core.set_speed(speed);
            (vec![WorkerEvent::Status(core.state())], false)
        }
        SimCommand::LoadNetwork { request, path } => match core.load_network(&path) {
            Ok((static_view, frame)) => {
                let epoch = frame.epoch;
                (
                    vec![
                        WorkerEvent::Static {
                            epoch,
                            view: Arc::new(static_view),
                            origin: StaticOrigin::Load(request),
                        },
                        WorkerEvent::Frame(frame),
                    ],
                    false,
                )
            }
            Err(message) => (vec![WorkerEvent::LoadFailed { request, message }], false),
        },
        SimCommand::Shutdown => (Vec::new(), true),
        SimCommand::Control(op) => (vec![core.apply_control(op)], false),
        SimCommand::ExportResults { dir, epoch, seq } => {
            (vec![core.export_results(&dir, epoch, seq)], false)
        }
        SimCommand::RefreshResults => (vec![core.result_snapshot()], false),
    }
}

/// GUI 持有的 worker 句柄（命令发送 + 事件接收 + Drop 时停止并 join）。
pub struct WorkerHandle {
    cmd_tx: Sender<SimCommand>,
    event_rx: Receiver<WorkerEvent>,
    join: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    /// 启动 worker 线程：加载路网，发送初始 `Static` 与 `Frame`（seq=0）。
    ///
    /// `notify` 在每次事件入队后调用（GUI 传 `egui::Context::request_repaint` 闭包）。
    pub fn spawn(net_path: PathBuf, dt: f64, notify: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let join = thread::Builder::new()
            .name("liikesim-gui-worker".to_string())
            .spawn(move || worker_main(net_path, dt, cmd_rx, event_tx, notify))
            .ok();
        Self {
            cmd_tx,
            event_rx,
            join,
        }
    }

    /// 发送命令；worker 已退出时返回 `false`。
    pub fn send(&self, cmd: SimCommand) -> bool {
        self.cmd_tx.send(cmd).is_ok()
    }

    /// 非阻塞取一个事件。
    pub fn try_recv(&self) -> Result<WorkerEvent, TryRecvError> {
        self.event_rx.try_recv()
    }

    /// 最多等待 `timeout` 取一个事件（测试与无窗口模式用）。
    pub fn recv_timeout(&self, timeout: Duration) -> Result<WorkerEvent, RecvTimeoutError> {
        self.event_rx.recv_timeout(timeout)
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(SimCommand::Shutdown);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

fn worker_main(
    net_path: PathBuf,
    dt: f64,
    cmd_rx: Receiver<SimCommand>,
    event_tx: Sender<WorkerEvent>,
    notify: Arc<dyn Fn() + Send + Sync>,
) {
    let net = match load_network(&net_path) {
        Ok(net) => net,
        Err(message) => {
            let _ = event_tx.send(WorkerEvent::Error(message));
            notify();
            return;
        }
    };
    let mut core = WorkerCore::new(net, dt);
    let emit = |event: WorkerEvent| -> bool {
        let ok = event_tx.send(event).is_ok();
        notify();
        ok
    };
    let epoch = core.epoch();
    if !emit(WorkerEvent::Static {
        epoch,
        view: Arc::new(core.static_view()),
        origin: StaticOrigin::Initial,
    }) {
        return;
    }
    if !emit(WorkerEvent::Frame(core.build_frame())) {
        return;
    }

    let mut next_step: Option<Instant> = None;
    let mut next_frame: Option<Instant> = None;
    loop {
        // 先排空全部待处理命令，保证 Pause/Reset 不会被上一帧拖住。
        let mut stop = false;
        loop {
            match cmd_rx.try_recv() {
                Ok(cmd) => {
                    let (events, shutdown) = apply_command(&mut core, cmd);
                    for event in events {
                        if !emit(event) {
                            return;
                        }
                    }
                    if shutdown {
                        stop = true;
                        break;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    stop = true;
                    break;
                }
            }
        }
        if stop {
            return;
        }

        if !core.playing() {
            next_step = None;
            next_frame = None;
        } else if next_step.is_none() {
            let now = Instant::now();
            next_step = Some(now);
            next_frame = Some(now);
        }

        let Some(step_deadline) = next_step else {
            // 暂停态：只等命令，不推进。
            match cmd_rx.recv() {
                Ok(cmd) => {
                    let (events, shutdown) = apply_command(&mut core, cmd);
                    for event in events {
                        if !emit(event) {
                            return;
                        }
                    }
                    if shutdown {
                        return;
                    }
                }
                Err(_) => return,
            }
            continue;
        };

        let now = Instant::now();
        if now >= step_deadline {
            // 按落后时长批量补步（上限 MAX_STEPS_PER_TICK，防追帧螺旋）。
            let step_interval = step_interval_secs(core.speed(), core.dt());
            let behind = now.saturating_duration_since(step_deadline).as_secs_f64();
            let steps = steps_due(behind, step_interval, MAX_STEPS_PER_TICK);
            let advance = steps as f64 * step_interval;
            // 只有「被上限截断」（补满 MAX_STEPS_PER_TICK 仍落后）才重置 deadline 丢弃积压；
            // 否则保留残差 `step_deadline + advance`，避免每次唤醒都丢掉余数导致 60x 欠速。
            next_step = Some(if steps == MAX_STEPS_PER_TICK && behind + step_interval > advance {
                now + Duration::from_secs_f64(step_interval)
            } else {
                step_deadline + Duration::from_secs_f64(advance)
            });
            let ran = core.advance_steps(steps);
            if ran > 0 {
                let still_playing = core.playing();
                let frame_due = next_frame.is_none_or(|t| now >= t);
                if frame_due || !still_playing {
                    let frame = core.build_frame();
                    if !emit(WorkerEvent::Frame(frame)) {
                        return;
                    }
                    next_frame = Some(
                        Instant::now() + Duration::from_secs_f64(MIN_FRAME_INTERVAL_SECS),
                    );
                }
                if !still_playing {
                    if !emit(WorkerEvent::Status(core.state())) {
                        return;
                    }
                    next_step = None;
                    next_frame = None;
                }
            } else {
                if !emit(WorkerEvent::Status(core.state())) {
                    return;
                }
                next_step = None;
                next_frame = None;
            }
            continue;
        }
        match cmd_rx.recv_timeout(step_deadline.saturating_duration_since(now)) {
            Ok(cmd) => {
                let (events, shutdown) = apply_command(&mut core, cmd);
                for event in events {
                    if !emit(event) {
                        return;
                    }
                }
                if shutdown {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
#[path = "controller/tests.rs"]
mod tests;