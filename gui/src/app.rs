//! eframe 应用壳：播放控制 + 只读地图/车辆画布 + 状态栏。
//!
//! 应用层只持有 [`WorkerHandle`] 与只读视图（`Arc<StaticView>` / `FrameEnvelope`），
//! **没有任何 `Simulator` 引用或锁**；worker 线程独占仿真，通过 `std::sync::mpsc` 通信。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Sense,
};

use crate::camera::Camera;
use crate::canvas_interaction::{CanvasFrame, CanvasInput, CanvasInteraction, CanvasReset};
use crate::compare::ComparePanel;
use crate::control::RuntimeOp;
use crate::controller::{SimCommand, StaticOrigin, WorkerEvent, WorkerHandle, DEFAULT_SPEED};
use crate::control_panel::{self, ControlContext, ControlPanel};
use crate::events;
use crate::experiment::ExperimentPanel;
use crate::fonts;
use crate::data_list::BottomTab;
use crate::help::{self, HelpDocument};
use crate::inspect::{self, InspectorReport, Target};
use crate::interp;
use crate::net_picker::{self, NetworkPicker, PickerAction};
use crate::netfile::{self, CipherDialog};
use crate::prefs::Prefs;
use crate::plot;
use crate::render::{self, DrawStats};
use crate::replay::ReplayPanel;
use crate::results_panel::{self, ResultsAction, ResultsPanel};
use crate::scenario::{NetworkDemandPanel, ScenarioPanel};
use crate::road_editor::{
    self, EditorCloseIntent, EditorCloseOutcome, RoadEditor, RoadEditorAction,
};
use crate::signals;
use crate::smoke::{SmokeConfig, SmokeTracker};

pub use crate::viewer_session::ViewState;
use crate::viewer_session::ViewerSession;

/// 可选的速度倍率按钮。
pub const SPEED_CHOICES: [f64; 9] = [0.5, 1.0, 2.0, 4.0, 8.0, 10.0, 20.0, 30.0, 60.0];

/// 平滑帧率计数（基于 `update` 调用间隔）。
#[derive(Default)]
pub struct FpsCounter {
    last: Option<Instant>,
    /// 当前平滑帧率（0 表示尚未测到）。
    pub fps: f32,
}

impl FpsCounter {
    /// 记录一次 UI 帧并更新平滑帧率。
    pub fn tick(&mut self) {
        let now = Instant::now();
        if let Some(last) = self.last {
            let dt = now.duration_since(last).as_secs_f32();
            if dt > 1e-4 && dt.is_finite() {
                let instant = 1.0 / dt;
                self.fps = if self.fps <= 0.0 {
                    instant
                } else {
                    self.fps * 0.9 + instant * 0.1
                };
            }
        }
        self.last = Some(now);
    }
}

/// 中文字体的实际来源（诊断 / 测试用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontSource {
    /// 随二进制嵌入的 OFL 子集字体（默认）。
    Embedded,
    /// 系统字体目录回退（嵌入字体不可用时）。
    System,
    /// 都不可用（仅 egui 默认字体，中文会显示为缺字框）。
    None,
}

/// 安装中文字体：优先嵌入字体，失败回退系统字体目录。
pub fn install_fonts(ctx: &Context) -> FontSource {
    if fonts::install_embedded_cjk_font(ctx) {
        FontSource::Embedded
    } else if install_system_cjk_font(ctx) {
        FontSource::System
    } else {
        FontSource::None
    }
}

/// 尝试从系统字体目录加载一款含中文的字体作为回退（失败则仍用 egui 默认字体）。
///
/// 自 T-905F 起这是**回退路径**：默认使用随二进制嵌入的 OFL 子集字体（`crate::fonts`）。
/// 返回是否安装成功。
pub fn install_system_cjk_font(ctx: &Context) -> bool {
    let candidates = [
        "C:/Windows/Fonts/simhei.ttf",
        "C:/Windows/Fonts/Deng.ttf",
        "C:/Windows/Fonts/msyh.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/System/Library/Fonts/PingFang.ttc",
    ];
    let Some(bytes) = candidates
        .iter()
        .find_map(|path| std::fs::read(path).ok())
    else {
        return false;
    };
    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert("system_cjk".to_owned(), Arc::new(FontData::from_owned(bytes)));
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push("system_cjk".to_owned());
    }
    ctx.set_fonts(fonts);
    true
}

/// 一次已发出、尚未收到终态（`Static` 或 `LoadFailed`）的 `LoadNetwork`。
#[derive(Debug, Clone, PartialEq, Eq)]
struct IssuedLoad {
    /// 发起时登记的目标路径。
    path: PathBuf,
    /// 用户是否已关闭对话框/取消等待（只影响错误是否再报告，不影响已发出的命令）。
    dismissed: bool,
}

/// `LoadNetwork` 的 UI 侧握手状态：每次请求分配唯一标识，worker 在
/// `WorkerEvent::Static { origin: Load(id) }` / `LoadFailed { request: id }` 里回带该标识，
/// 因此一次 `Static` 只能确认**它自己那次**加载（`Reset` 的 Static 不会被误认成加载成功，
/// 连续加载 A→B 时 A 的结果也不会确认 B）。
#[derive(Debug, Default, PartialEq, Eq)]
struct LoadTransaction {
    next_request: u64,
    /// 已发出、尚未收到终态的请求（按 id 升序；worker 串行处理，终态也按此序到达）。
    issued: BTreeMap<u64, IssuedLoad>,
}

impl LoadTransaction {
    /// 发起一次加载：分配请求标识并登记路径。
    fn begin(&mut self, path: PathBuf) -> u64 {
        let request = self.next_request;
        self.next_request += 1;
        self.issued.insert(request, IssuedLoad { path, dismissed: false });
        request
    }

    /// 加载成功的终态：取走该请求并返回目标路径（无论用户是否已取消等待——worker 确实换了网）。
    fn confirm(&mut self, request: u64) -> Option<PathBuf> {
        self.issued.remove(&request).map(|load| load.path)
    }

    /// 加载失败的终态：取走该请求；返回 `(路径, 是否已取消等待)`。
    fn fail(&mut self, request: u64) -> Option<(PathBuf, bool)> {
        self.issued
            .remove(&request)
            .map(|load| (load.path, load.dismissed))
    }

    /// 用户关闭对话框/取消等待：只把该请求标成「不再报告错误」。
    ///
    /// **不回滚已发出的命令**：命令可能已在 worker 侧生效，UI 会在其 `Static` 到达时如实
    /// 更新当前路网（避免出现「视图已是新路网、`net_path` 仍是旧路网」的脱节）。
    fn dismiss(&mut self, request: Option<u64>) {
        if let Some(request) = request {
            if let Some(load) = self.issued.get_mut(&request) {
                load.dismissed = true;
            }
        }
    }

    /// 最近一次未终结请求的标识（取消/关闭对话框时用）。
    fn latest(&self) -> Option<u64> {
        self.issued.keys().next_back().copied()
    }

    /// 当前等待终态的路径（测试用）。
    #[cfg(test)]
    fn pending_path(&self) -> Option<&std::path::Path> {
        self.issued.values().next_back().map(|load| load.path.as_path())
    }

    /// 当前仍等待终态的请求数（测试用）。
    #[cfg(test)]
    fn pending_len(&self) -> usize {
        self.issued.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Workspace {
    Observe,
    Edit,
    Analyze,
}

/// GUI 应用。
pub struct GuiApp {
    handle: WorkerHandle,
    /// 查看器 epoch 作用域状态单一 owner（只读视图 + 选中态 + 事件/曲线/轨迹/帧间平滑）。
    session: ViewerSession,
    camera: Camera,
    /// 全图时跟随画布尺寸。用户平移、缩放或定位后保留其视角。
    auto_fit: bool,
    focus_pending: bool,
    fps: FpsCounter,
    draw_stats: DrawStats,
    /// 叠加层开关（顶栏「图层/标注」；默认叠加层开、编号标注关、比例尺 50 m）。
    layers: render::LayerOptions,
    /// 最近一帧叠加层绘制计数（诊断用）。
    overlay_stats: render::OverlayStats,
    /// 画布指针交互控制器（工具状态、拖拽生命周期、框选、准入与复位）。
    canvas: CanvasInteraction,
    /// 底部面板当前页签（事件 / 路网对象）。
    bottom_tab: BottomTab,
    /// 当前路网文件路径（初始来自 `--net`，成功切换后更新）。
    net_path: PathBuf,
    /// 路网文件选择器状态（界面内对话框）。
    picker: NetworkPicker,
    /// 已发出 `LoadNetwork`、等待新 epoch 的 `Static` 确认成功的加载事务。
    load_tx: LoadTransaction,
    /// 运行期控制面板（浮窗开关 + 输入 + 结果日志）。
    controls: ControlPanel,
    /// 结果分析面板（右侧停靠；快照、六类图与导出）。
    results: ResultsPanel,
    /// 实验任务面板（浮窗；配置、后台队列、进度与结果打开）。
    experiment: ExperimentPanel,
    /// 双实验同步回放浮窗（两组运行目录的逐车时间轴对照）。
    replay: ReplayPanel,
    /// 场景管理浮窗（highM 主线/匝道需求曲线编辑与流量核对）。
    scenarios: ScenarioPanel,
    /// 合成/任意路网需求浮窗（按实际 carInput 分段读写派生副本）。
    network_demand: NetworkDemandPanel,
    /// 对比分析与报告浮窗（多策略多种子配对差值与置信区间）。
    compare: ComparePanel,
    /// 路网编辑面板（左侧停靠；路由/车道/NMV/车辆输入/采集点/信号配时 + 保存/另存为）。
    editor: RoadEditor,
    /// 加密/解密路网文件对话框状态。
    cipher: CipherDialog,
    /// 新建空白路网对话框状态。
    new_network: crate::net_checkup::NewNetworkDialog,
    /// 最近打开/最近编辑持久化快照（与当前列表不一致时防抖写盘）。
    prefs_saved: Prefs,
    /// 偏好列表首次发现变化的时间（用于防抖写盘）。
    prefs_dirty_since: Option<f64>,
    /// 偏好写盘失败等提示（不阻塞界面）。
    prefs_note: Option<String>,
    /// 帮助菜单的提示（文档缺失或打开失败；不阻塞界面）。
    help_note: Option<String>,
    /// G0-3 可复现窗口冒烟跟踪器（`--smoke-seconds` 时启用）。
    smoke: Option<SmokeTracker>,
    /// 本次冒烟已接受的仿真帧数。
    smoke_accepted_frames: u64,
    /// 用户已确认退出（允许窗口关闭请求通过）。
    allow_close: bool,
    /// 测试注入的 drain 事件队列：`Some` 时 `drain_events` 从该队列取事件（走同一 drain 路径）。
    #[cfg(test)]
    injected_events: Option<std::collections::VecDeque<WorkerEvent>>,
}

/// 是否在本次事件吸收后自动请求结果快照：状态由「未结束」变为「已到达 end_time」且结果面板可见。
///
/// 纯函数便于单测；`RefreshResults` 不推进仿真、不改 seq/epoch（worker 既有语义）。
pub fn should_auto_refresh_results(
    was_finished: bool,
    now_finished: bool,
    results_visible: bool,
) -> bool {
    !was_finished && now_finished && results_visible
}

/// 播放→暂停（同 epoch）时若结果面板可见也自动刷新，避免面板停在旧时刻。
pub fn should_auto_refresh_on_pause(
    was_playing: bool,
    now_playing: bool,
    results_visible: bool,
    same_epoch: bool,
) -> bool {
    was_playing && !now_playing && results_visible && same_epoch
}

/// 把会改动面板状态的 worker 事件路由到控制面板 / 结果面板。
///
/// 过时 epoch 的 `ControlResult` / `ResultSnapshot` / `ExportResult` 直接丢弃（不触碰面板），
/// 同 epoch 载荷原样转发；其余事件（Error / Static / Frame / Status）不在此处理。
/// `accepts_epoch` 是当前 epoch 守卫（生产传 `session.accepts_epoch`，保持 epoch 判定单源）。
fn route_event_to_panels(
    event: &WorkerEvent,
    accepts_epoch: impl Fn(u64) -> bool,
    controls: &mut ControlPanel,
    results: &mut ResultsPanel,
) {
    match event {
        WorkerEvent::ControlResult { epoch, op, ok, message, .. } if accepts_epoch(*epoch) => {
            controls.push_result(*epoch, op, *ok, message.clone());
        }
        WorkerEvent::ResultSnapshot(snapshot) if accepts_epoch(snapshot.epoch) => {
            results.push_snapshot(snapshot);
        }
        WorkerEvent::ExportResult { epoch, message, files, failures, .. } if accepts_epoch(*epoch) => {
            results.set_export_result(*epoch, message, files, failures);
        }
        _ => {}
    }
}

impl GuiApp {
    /// 创建应用并启动 worker（`notify` 会把 `ctx.request_repaint` 交给 worker）。
    pub fn new(cc: &eframe::CreationContext<'_>, net_path: PathBuf, dt: f64) -> Self {
        Self::new_with_smoke(cc, net_path, dt, None)
    }

    /// 创建应用；`smoke` 存在时自动设置速度并播放，到时长后打印摘要并关闭窗口。
    pub fn new_with_smoke(
        cc: &eframe::CreationContext<'_>,
        net_path: PathBuf,
        dt: f64,
        smoke: Option<SmokeConfig>,
    ) -> Self {
        install_fonts(&cc.egui_ctx);
        Self::new_with_ctx(cc.egui_ctx.clone(), net_path, dt, smoke)
    }

    /// 无窗口基准用构造器（`--bench` 的 egui 布局段）：不创建 eframe 窗口/帧，只装字体并启动 worker。
    pub fn new_headless(ctx: &Context, net_path: PathBuf, dt: f64) -> Self {
        install_fonts(ctx);
        Self::new_with_ctx(ctx.clone(), net_path, dt, None)
    }

    fn new_with_ctx(ctx: Context, net_path: PathBuf, dt: f64, smoke: Option<SmokeConfig>) -> Self {
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || ctx.request_repaint());
        let handle = WorkerHandle::spawn(net_path.clone(), dt, notify);
        if let Some(cfg) = smoke {
            let _ = handle.send(SimCommand::SetSpeed(cfg.speed));
            let _ = handle.send(SimCommand::Play);
        }
        let loaded_prefs = Prefs::load();
        let mut picker = NetworkPicker::default();
        picker.recent = loaded_prefs.recent_networks.clone();
        let mut editor = RoadEditor::default();
        editor.seed_recent(&loaded_prefs.recent_editor);
        // ADR-19：启动时自动恢复上次编辑会话；丢弃原因记到 `editor.error`，不阻塞启动。
        match editor.restore_default() {
            crate::road_editor::RestoreOutcome::Restored { .. } => {}
            crate::road_editor::RestoreOutcome::Discarded(reason) => {
                editor.error = Some(format!("上次编辑会话已丢弃：{reason}"));
            }
            crate::road_editor::RestoreOutcome::None => {}
        }
        Self {
            handle,
            session: ViewerSession::default(),
            camera: Camera::default(),
            auto_fit: true,
            focus_pending: false,
            fps: FpsCounter::default(),
            draw_stats: DrawStats::default(),
            layers: render::LayerOptions::default(),
            overlay_stats: render::OverlayStats::default(),
            canvas: CanvasInteraction::default(),
            bottom_tab: BottomTab::default(),
            net_path,
            picker,
            load_tx: LoadTransaction::default(),
            controls: ControlPanel::default(),
            results: ResultsPanel::default(),
            experiment: ExperimentPanel::default(),
            replay: ReplayPanel::default(),
            scenarios: ScenarioPanel::default(),
            network_demand: NetworkDemandPanel::default(),
            compare: ComparePanel::default(),
            editor,
            cipher: CipherDialog::default(),
            new_network: crate::net_checkup::NewNetworkDialog::default(),
            prefs_saved: loaded_prefs,
            prefs_dirty_since: None,
            prefs_note: None,
            help_note: None,
            smoke: smoke.map(SmokeTracker::new),
            smoke_accepted_frames: 0,
            allow_close: false,
            #[cfg(test)]
            injected_events: None,
        }
    }

    /// 当前偏好（最近打开/最近编辑），已按上限与去重规范化。
    fn current_prefs(&self) -> Prefs {
        Prefs {
            recent_networks: self.picker.recent.clone(),
            recent_editor: self.editor.recent_files().to_vec(),
        }
        .normalized()
    }

    /// 防抖保存最近文件偏好：列表变化后静置约 0.8 s 再写盘一次；写盘失败只记提示。
    fn persist_prefs_if_due(&mut self, now: f64) {
        let current = self.current_prefs();
        if current == self.prefs_saved {
            self.prefs_dirty_since = None;
            return;
        }
        let since = *self.prefs_dirty_since.get_or_insert(now);
        if now - since < 0.8 {
            return;
        }
        match current.save() {
            Ok(()) => {
                self.prefs_saved = current;
                self.prefs_note = None;
            }
            Err(err) => {
                self.prefs_saved = current;
                self.prefs_note = Some(format!("最近文件保存失败：{err}"));
            }
        }
        self.prefs_dirty_since = None;
    }

    /// 当前路网路径（诊断用）。
    pub fn net_path(&self) -> &std::path::Path {
        &self.net_path
    }

    /// 当前选中的车辆 id（诊断用）。
    pub fn selected(&self) -> Option<&str> {
        self.session.selection().selected()
    }

    /// 当前只读视图（诊断用）。
    pub fn view_state(&self) -> &ViewState {
        self.session.view()
    }

    /// 最近一帧的绘制计数（诊断用）。
    pub fn draw_stats(&self) -> DrawStats {
        self.draw_stats
    }

    /// 最近一帧叠加层绘制计数（诊断用）。
    pub fn overlay_stats(&self) -> render::OverlayStats {
        self.overlay_stats
    }

    /// 发起一次路网加载请求并登记事务（外部统一入口：编辑器/关闭保存/picker 都走这里）。
    fn request_load(&mut self, path: PathBuf) -> u64 {
        let request = self.load_tx.begin(path.clone());
        if !self.handle.send(SimCommand::LoadNetwork { request, path }) {
            // worker 已退出：没有终态会回来，立刻收敛这次请求。
            let _ = self.load_tx.fail(request);
        }
        request
    }

    /// 文件选择器确认加载：清旧错误后发起加载。
    fn request_picker_load(&mut self, path: PathBuf) -> u64 {
        self.picker.last_error = None;
        self.request_load(path)
    }

    /// 收到某次加载成功的 `Static`：切换当前路径、记最近、关闭选择器。
    ///
    /// `request` 来自 `StaticOrigin::Load(id)`，所以 `Reset` 的 Static 与别的请求的 Static
    /// 都不会命中这里。
    fn complete_load(&mut self, request: u64) -> bool {
        let Some(path) = self.load_tx.confirm(request) else {
            return false;
        };
        self.net_path = path.clone();
        self.picker.record_loaded(&path);
        self.picker.last_error = None;
        self.picker.close();
        true
    }

    /// 某次加载失败：错误进选择器对话框（用户已取消等待时不打扰），并取走该请求。
    fn fail_load(&mut self, request: u64, message: String) {
        let Some((_path, dismissed)) = self.load_tx.fail(request) else {
            return;
        };
        if !dismissed {
            self.picker.report_error(message);
        }
    }

    /// 用户取消/关闭对话框：只标记该请求不再报告错误；已发出的命令不回滚，
    /// 其 `Static` 仍会如实更新当前路网。
    fn abort_pending_load(&mut self) {
        let latest = self.load_tx.latest();
        self.load_tx.dismiss(latest);
    }

    /// 复位仿真：向 worker 发 `Reset`（已发出的加载请求仍是 worker 队列里的真实命令，
    /// 其结果照常按 id 结算，不因复位丢失）。
    fn reset_simulation(&mut self) {
        let _ = self.handle.send(SimCommand::Reset);
    }

    fn workspace(&self) -> Workspace {
        if self.editor.visible {
            Workspace::Edit
        } else if self.results.visible {
            Workspace::Analyze
        } else {
            Workspace::Observe
        }
    }

    fn switch_workspace(&mut self, next: Workspace) {
        if self.workspace() == next {
            return;
        }
        self.canvas
            .reset(CanvasReset::WorkspaceSwitch, &mut self.editor);
        self.results.visible = next == Workspace::Analyze;
        self.editor.visible = next == Workspace::Edit;
        if self.editor.visible && !self.editor.edits_net(&self.net_path) {
            if self.editor.dirty() {
                self.editor.error = Some("编辑草稿属于其他路网，地图联动已停用".into());
            } else if let Err(error) = self.editor.open_path(&self.net_path) {
                self.editor.error = Some(error);
            }
        }
        if self.results.visible {
            let _ = self.handle.send(SimCommand::RefreshResults);
        }
        self.link_selected_road();
    }

    fn link_selected_road(&mut self) {
        let Some(&Target::Road(edge)) = self.session.selection().target() else { return };
        if self.editor.visible && self.editor.edits_net(&self.net_path) {
            self.editor.select_edge(edge);
        }
        if self.results.visible && self.results.cycle_road_no() != Some(edge) {
            self.results.cycle_road = edge.to_string();
            self.results.cycle_lane.clear();
        }
    }

    fn select_target(&mut self, target: Option<Target>, focus: bool) {
        self.session.select(target);
        self.focus_pending = focus;
        self.link_selected_road();
    }

    fn anchor(&self, target: &Target) -> Option<[f64; 2]> {
        inspect::target_anchor(
            target,
            self.session.view().static_view.as_deref(),
            self.session.view().frame.as_ref().map(|f| f.view.as_ref()),
        )
    }

    fn locate_editor_road(&mut self) {
        if self.editor.edits_net(&self.net_path) {
            if let Some(edge) = self.editor.selected_edge() {
                let target = Target::Road(edge);
                if self.anchor(&target).is_some() {
                    self.select_target(Some(target), true);
                }
            }
        }
    }

    fn locate_cycle_road(&mut self) -> bool {
        let Some(edge) = self.results.cycle_road_no() else { return false };
        let target = Target::Road(edge);
        if self.anchor(&target).is_none() {
            return false;
        }
        self.select_target(Some(target), true);
        true
    }

    /// 数据列表点击结果写入选中态（`None` = 无点击，不改选中）。
    fn apply_data_list_click(&mut self, clicked: Option<Target>) {
        if let Some(target) = clicked {
            self.select_target(Some(target), true);
        }
    }

    fn drain_events(&mut self) {
        self.experiment.poll();
        let was_finished = self.session.view().status.is_some_and(|s| s.finished);
        let was_playing = self.session.view().status.is_some_and(|s| s.playing);
        let was_epoch = self.session.epoch();
        let mut accepted_count = 0_u64;
        while let Some(event) = self.next_worker_event() {
            match &event {
                // worker 启动期错误（初始路网加载失败/线程异常）没有加载请求可配对。
                WorkerEvent::Error(message) => self.picker.report_error(message.clone()),
                // 某次加载失败：只结算该请求（旧仿真原样保留）。
                WorkerEvent::LoadFailed { request, message } => {
                    self.fail_load(*request, message.clone())
                }
                _ => {}
            }
            // 过时 epoch 面板载荷在进入面板前丢弃；epoch 前进就地复位面板与画布，
            // 同一次 drain 后续的新 epoch 载荷不被旧状态污染、也不会被末尾误清。
            route_event_to_panels(
                &event,
                |epoch| self.session.accepts_epoch(epoch),
                &mut self.controls,
                &mut self.results,
            );
            let before_epoch = self.session.epoch();
            if self.session.apply_event(event).is_some() {
                accepted_count += 1;
            }
            if self.session.epoch() != before_epoch {
                self.reset_after_epoch_change();
            }
            // 每条被接受的 Static 立即结算（同一轮 drain 可能有多条：连续加载）。
            if let Some(origin) = self.session.take_static_change() {
                self.auto_fit = true;
                if let StaticOrigin::Load(request) = origin {
                    if self.complete_load(request) {
                        self.results.cycle_road.clear();
                        self.results.cycle_lane.clear();
                    }
                }
            }
        }
        self.smoke_accepted_frames = self
            .smoke_accepted_frames
            .saturating_add(accepted_count);
        if self.session.selection().target().is_none() {
            self.focus_pending = false;
        }
        // 到达 end_time 或播放→暂停且结果面板打开：自动请求一次结果快照（不推进仿真/不改 seq）。
        let now_playing = self.session.view().status.is_some_and(|s| s.playing);
        if should_auto_refresh_results(
            was_finished,
            self.session.view().status.is_some_and(|s| s.finished),
            self.results.visible,
        ) || should_auto_refresh_on_pause(
            was_playing,
            now_playing,
            self.results.visible,
            was_epoch == self.session.epoch(),
        ) {
            let _ = self.handle.send(SimCommand::RefreshResults);
        }
    }

    /// epoch 前进时唯一的跨组件复位点：清面板 epoch 作用域状态并复位画布选择/拖拽。
    fn reset_after_epoch_change(&mut self) {
        self.controls.reset_for_epoch();
        self.results.reset_for_epoch();
        // Reset / 新路网：清画布框选选择与进行中的框/批标志，并闭合活跃拖拽。
        self.canvas.reset(CanvasReset::EpochChange, &mut self.editor);
    }

    /// 取下一个待吸收的 worker 事件；测试注入队列存在时由队列接管事件源。
    fn next_worker_event(&mut self) -> Option<WorkerEvent> {
        #[cfg(test)]
        if let Some(queue) = &mut self.injected_events {
            return queue.pop_front();
        }
        self.handle.try_recv().ok()
    }

    /// 无窗口跑一帧完整 UI：tick fps、吸收 worker 事件、然后布局全部面板（`--bench` 用）。
    pub fn bench_frame(&mut self, ui: &mut egui::Ui) {
        self.fps.tick();
        self.drain_events();
        self.ui_content(ui);
    }

    /// 当前选中对象的检查器报告（无选中或目标已不存在时为 `None`）。
    fn inspector_report(&self) -> Option<InspectorReport> {
        let target = self.session.selection().target()?;
        inspect::inspector_report(
            target,
            self.session.view().static_view.as_deref(),
            self.session.view().frame.as_ref().map(|f| f.view.as_ref()),
        )
    }

    fn open_help_document(&mut self, document: HelpDocument) {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(std::path::Path::to_path_buf));
        let repo_root = crate::experiment::repo_root();
        self.help_note = match help::resolve(document, exe_dir.as_deref(), &repo_root) {
            Ok(path) => help::open_with_system(&path).err(),
            Err(message) => Some(message),
        };
    }

    fn controls_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                (Workspace::Observe, "观察"),
                (Workspace::Edit, if self.editor.dirty() { "编辑 ●" } else { "编辑" }),
                (Workspace::Analyze, "分析"),
            ] {
                if ui.selectable_label(self.workspace() == mode, label).clicked() {
                    self.switch_workspace(mode);
                }
            }
            ui.separator();
            let playing = self.session.view().status.map(|s| s.playing).unwrap_or(false);
            let label = if playing { "暂停" } else { "播放" };
            if ui.button(label).clicked() {
                let cmd = if playing {
                    SimCommand::Pause
                } else {
                    SimCommand::Play
                };
                let _ = self.handle.send(cmd);
            }
            if ui.button("单步").clicked() {
                let _ = self.handle.send(SimCommand::Step);
            }
            if ui.button("复位").clicked() {
                self.reset_simulation();
            }
            ui.separator();
            if ui.button("打开路网…").clicked() {
                self.picker.open_with_current(&self.net_path);
            }
            ui.menu_button("文件工具", |ui| {
                if ui.button("新建空白路网…").clicked() {
                    self.new_network.open = true;
                    ui.close();
                }
                if ui.button("加密/解密…").clicked() {
                    self.cipher.open_with_current(&self.net_path);
                    ui.close();
                }
            });
            ui.menu_button("历史记录", |ui| {
                if ui.button("清空记录").clicked() {
                    self.editor.clear_history();
                    ui.close();
                }
                ui.separator();
                if self.editor.history().is_empty() {
                    ui.label("暂无记录");
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(240.0)
                        .show(ui, |ui| {
                            for entry in self.editor.history() {
                                ui.label(entry);
                            }
                        });
                }
            });
            if ui.button("运行期控制").clicked() {
                self.controls.visible = !self.controls.visible;
            }
            if ui.button("实验任务").clicked() {
                self.experiment.visible = !self.experiment.visible;
            }
            if ui.button("场景管理").clicked() {
                self.scenarios.visible = !self.scenarios.visible;
            }
            if ui.button("合成路网需求").clicked() {
                self.network_demand.visible = !self.network_demand.visible;
            }
            if ui.button("双实验回放").clicked() {
                self.replay.visible = !self.replay.visible;
            }
            if ui.button("对比报告").clicked() {
                self.compare.visible = !self.compare.visible;
            }
            ui.menu_button("帮助", |ui| {
                for document in [HelpDocument::Manual, HelpDocument::Usage] {
                    if ui.button(document.label()).clicked() {
                        self.open_help_document(document);
                        ui.close();
                    }
                }
            });
            ui.separator();
            ui.menu_button("图层/标注", |ui| {
                ui.checkbox(&mut self.layers.lane_overlays, "车道覆盖层（封闭/限行/限速）");
                ui.checkbox(&mut self.layers.obstacles, "障碍物（落石）");
                ui.checkbox(&mut self.layers.people, "行人");
                ui.checkbox(&mut self.layers.nmv, "非机动车（NMV）");
                ui.checkbox(&mut self.layers.rsu, "RSU 覆盖圆");
                ui.checkbox(&mut self.layers.capture_points, "数据采集点");
                ui.separator();
                ui.checkbox(&mut self.layers.route_numbers, "显示路段编号");
                ui.checkbox(&mut self.layers.connector_numbers, "显示连接器灯位号");
                ui.checkbox(&mut self.layers.node_numbers, "显示路口编号");
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("比例尺");
                    let current = self.layers.scale_m;
                    if ui.selectable_label(current.is_none(), "关").clicked() {
                        self.layers.scale_m = None;
                    }
                    for m in [10.0, 20.0, 50.0, 100.0] {
                        let selected = current.is_some_and(|v| (v - m).abs() < 1e-9);
                        if ui.selectable_label(selected, format!("{m:.0} m")).clicked() {
                            self.layers.scale_m = Some(m);
                        }
                    }
                });
            });
            ui.separator();
            ui.label("速度");
            let state = self.session.view().status;
            let speed = state.map(|s| s.speed).unwrap_or(DEFAULT_SPEED);
            for choice in SPEED_CHOICES {
                let selected = (speed - choice).abs() < 1e-6;
                if ui.selectable_label(selected, format!("{choice}x")).clicked() {
                    let _ = self.handle.send(SimCommand::SetSpeed(choice));
                }
            }
            if let Some(state) = self.session.view().status {
                if state.finished {
                    ui.separator();
                    ui.label("已到达 end_time（复位后可继续）");
                }
            }
            if let Some(err) = &self.session.view().error {
                ui.separator();
                ui.colored_label(Color32::from_rgb(255, 110, 110), err);
            }
        });
    }

    fn status_ui(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let state = self.session.view().status;
            let sim_time = state.map(|s| s.sim_time).unwrap_or(0.0);
            let end_time = state.map(|s| s.end_time).unwrap_or(0.0);
            if end_time > 0.0 {
                ui.label(format!("时间 {sim_time:.2} / {end_time:.2} s"));
            } else {
                ui.label(format!("时间 {sim_time:.2} s"));
            }
            ui.separator();
            ui.label(format!("seq {}", state.map(|s| s.seq).unwrap_or(0)));
            ui.separator();
            ui.label(format!(
                "车辆 {}",
                state.map(|s| s.vehicle_count).unwrap_or(0)
            ));
            ui.separator();
            match &self.session.view().frame {
                Some(frame) => ui.label(format!(
                    "view_frame {:.3} ms ({} µs)",
                    frame.build_us as f64 / 1000.0,
                    frame.build_us
                )),
                None => ui.label("view_frame —"),
            };
            ui.separator();
            ui.label(format!("FPS {:.1}", self.fps.fps));
            ui.separator();
            let static_view = self.session.view().static_view.as_ref();
            let frame = self.session.view().frame.as_ref();
            let schema = static_view
                .map(|v| v.schema_version)
                .or_else(|| frame.map(|f| f.view.schema_version));
            ui.label(match schema {
                Some(v) => format!("schema v{v}"),
                None => "schema —".to_string(),
            });
            ui.separator();
            ui.label(format!("epoch {}", self.session.epoch()));
            if let Some(note) = &self.prefs_note {
                ui.separator();
                ui.colored_label(Color32::from_rgb(255, 160, 80), note);
            }
            if let Some(note) = &self.help_note {
                ui.separator();
                ui.colored_label(Color32::from_rgb(255, 160, 80), note);
            }
        });
    }

    fn canvas_ui(&mut self, ui: &mut egui::Ui) {
        let available = ui.available_size();
        let (response, painter) = ui.allocate_painter(available, Sense::click_and_drag());
        let rect = response.rect;
        painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(24, 26, 31));

        if self.auto_fit {
            if let Some(static_view) = &self.session.view().static_view {
                self.camera.fit(&static_view.bounds, rect, 24.0);
            }
        }

        let target = self.session.selection().target();
        let anchor = target.and_then(|target| self.anchor(target));
        if std::mem::take(&mut self.focus_pending) {
            if let Some([x, y]) = anchor {
                self.auto_fit = false;
                self.camera.center_x = x;
                self.camera.center_y = y;
            }
        }
        if let Some(static_view) = &self.session.view().static_view {
            let stats = render::draw_static(&painter, &self.camera, rect, static_view);
            if let Some(Target::Road(edge)) = self.session.selection().target() {
                if let Some(road) = static_view.roads.iter().find(|road| road.edge == *edge) {
                    for lane in &road.lanes {
                        for pair in lane.centerline.windows(2) {
                            let a = self.camera.world_to_screen(pair[0], rect);
                            let b = self.camera.world_to_screen(pair[1], rect);
                            if a.is_finite() && b.is_finite() {
                                painter.line_segment([a, b], (3.0, Color32::from_rgb(60, 215, 230)));
                            }
                        }
                    }
                }
            }
            self.draw_stats.lanes_filled = stats.lanes_filled;
            self.draw_stats.lane_edges = stats.lane_edges;
            self.draw_stats.connectors_drawn = stats.connectors_drawn;
            self.draw_stats.connectors_skipped = stats.connectors_skipped;
            // 叠加层（覆盖层/采集点/RSU/障碍物/行人/标注/比例尺）画在路网之上、车辆与信号之下。
            let frame_view = self.session.view().frame.as_ref().map(|f| f.view.as_ref());
            self.overlay_stats = render::draw_overlays(
                &painter,
                &self.camera,
                rect,
                static_view,
                frame_view,
                &self.layers,
            );
            if self.layers.nmv {
                if let Some(frame) = frame_view {
                    render::draw_nmv_trails(
                        &painter,
                        &self.camera,
                        rect,
                        frame,
                        self.session.nmv_trails(),
                    );
                }
            }
        }
        if let (Some(static_view), Some(frame)) = (
            &self.session.view().static_view,
            &self.session.view().frame,
        ) {
            let stats = render::draw_signals(&painter, &self.camera, rect, static_view, &frame.view);
            self.draw_stats.signals_drawn = stats.signals_drawn;
            self.draw_stats.signals_skipped = stats.signals_skipped;
        }
        if self.session.view().frame.is_some() {
            // 播放态用最近两帧位移外推做帧间平滑；暂停/跳号/首帧时回退当前帧原值。
            let status = self.session.view().status;
            let playing = status.as_ref().is_some_and(|s| s.playing);
            let interval = status
                .as_ref()
                .map(|s| interp::frame_interval(s.speed, s.dt))
                .unwrap_or(Duration::from_millis(100));
            let vehicles = self.session.interp().vehicles_at(Instant::now(), playing, interval);
            if let Some(vehicles) = vehicles {
                let stats = render::draw_vehicle_list(
                    &painter,
                    &self.camera,
                    rect,
                    &vehicles,
                    self.session.selection().selected(),
                );
                self.draw_stats.vehicles_drawn = stats.vehicles_drawn;
                self.draw_stats.vehicles_skipped = stats.vehicles_skipped;
                self.draw_stats.vehicles_selected =
                    stats.vehicles_selected;
            }
        }

        if let Some(point) = anchor {
            let center = self.camera.world_to_screen(point, rect);
            if rect.contains(center) {
                painter.circle_stroke(center, 10.0, (2.0, Color32::from_rgb(255, 205, 78)));
            }
        }
        // 画布交互：app 只翻译 egui 输入并执行控制器回报的动作，工具状态机在 CanvasInteraction。
        let input = CanvasInput {
            pointer: response.interact_pointer_pos(),
            press_origin: ui.input(|i| i.pointer.press_origin()),
            drag_started: response.drag_started(),
            dragged: response.dragged(),
            drag_stopped: response.drag_stopped(),
            clicked: response.clicked(),
            double_clicked: response.double_clicked(),
            secondary_clicked: response.secondary_clicked(),
            shift: ui.input(|i| i.modifiers.shift),
        };
        let frame = CanvasFrame {
            rect,
            camera: &self.camera,
            static_view: self.session.view().static_view.as_deref(),
            net_path: &self.net_path,
        };
        let outcome = self.canvas.handle(&input, &frame, &mut self.editor);
        if outcome.fit_view {
            self.auto_fit = true;
            if let Some(static_view) = &self.session.view().static_view {
                self.camera.fit(&static_view.bounds, rect, 24.0);
            }
        }
        if let Some(pointer) = outcome.select_at {
            let picked = inspect::pick_for_map(
                &self.camera,
                rect,
                self.session.view().static_view.as_deref(),
                self.session.view().frame.as_ref().map(|f| f.view.as_ref()),
                pointer,
                self.workspace() != Workspace::Observe,
            );
            self.select_target(picked, false);
        }
        let paint = self.canvas.paint_state();
        // 不把其他文件的草稿叠加到当前地图；叠加层门控由控制器按同源/可见/开关一次算好。
        if paint.geometry_overlay {
            let latest = self
                .editor
                .geometry_draft()
                .map(|(_, pts)| pts)
                .unwrap_or_default();
            road_editor::draw_geometry_overlay(
                &painter,
                &self.camera,
                rect,
                &latest,
                paint.geometry_point,
            );
        }
        if paint.node_overlay {
            let node_positions = self.editor.node_draft_positions();
            road_editor::draw_node_overlay(
                &painter,
                &self.camera,
                rect,
                &node_positions,
                paint.node,
            );
            for num in paint.selected_nodes {
                if let Some((_, position)) = node_positions.iter().find(|(n, _)| n == num) {
                    let screen = self.camera.world_to_screen(*position, rect);
                    if screen.x.is_finite() && screen.y.is_finite() {
                        painter.circle_stroke(
                            screen,
                            10.0,
                            egui::Stroke::new(2.0, Color32::from_rgb(255, 220, 90)),
                        );
                    }
                }
            }
            if let Some((a, b)) = paint.node_box {
                let stroke = egui::Stroke::new(1.5, Color32::from_rgb(255, 220, 90));
                let tl = egui::pos2(a.x.min(b.x), a.y.min(b.y));
                let br = egui::pos2(a.x.max(b.x), a.y.max(b.y));
                let tr = egui::pos2(br.x, tl.y);
                let bl = egui::pos2(tl.x, br.y);
                painter.line_segment([tl, tr], stroke);
                painter.line_segment([tr, br], stroke);
                painter.line_segment([br, bl], stroke);
                painter.line_segment([bl, tl], stroke);
            }
        }

        if paint.editor_overlay {
            if let (Some(static_view), Some(state)) =
                (&self.session.view().static_view, self.editor.canvas_car_route_state())
            {
                let _ = road_editor::draw_car_route_overlay(
                    &painter,
                    &self.camera,
                    rect,
                    static_view,
                    &state,
                );
            }
        }

        if let Some(err) = &self.session.view().error {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                err,
                FontId::proportional(16.0),
                Color32::from_rgb(255, 120, 120),
            );
        } else if self.session.view().static_view.is_none() {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "正在加载路网…",
                FontId::proportional(16.0),
                Color32::from_rgb(200, 204, 212),
            );
        }

        // 任意活跃拖拽（含框选）期间不平移相机；结束后恢复平移。
        if input.dragged && !paint.drag_active {
            self.auto_fit = false;
            self.camera.pan_by_screen_delta(response.drag_delta());
        }
        if let Some(hover) = response.hover_pos() {
            let scroll = ui.ctx().input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.0 {
                self.auto_fit = false;
                let factor = (scroll as f64 * 0.0015).exp();
                self.camera.zoom_at(hover, rect, factor);
            }
        }
    }

    fn inspector_panel_ui(&mut self, ui: &mut egui::Ui) {
        let report = self.inspector_report();
        let signal_rows = signals::build_signal_rows(
            self.session.view().static_view.as_deref(),
            self.session.view().frame.as_ref().map(|f| f.view.as_ref()),
        );
        egui::ScrollArea::vertical().show(ui, |ui| {
            inspect::inspector_ui(ui, report.as_ref());
            ui.separator();
            signals::signals_ui(ui, &signal_rows);
            ui.separator();
            plot::plot_ui(ui, self.session.history());
        });
    }

    fn events_panel_ui(&mut self, ui: &mut egui::Ui) {
        events::events_ui(ui, self.session.events());
    }
}

impl eframe::App for GuiApp {
    fn logic(&mut self, _ctx: &Context, _frame: &mut eframe::Frame) {
        self.fps.tick();
        self.drain_events();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.ui_content(ui);
    }
}

impl GuiApp {
    /// 应用根界面（eframe `App::ui` 与无窗口 `bench_frame` 共用同一份布局代码）。
    fn ui_content(&mut self, ui: &mut egui::Ui) {
        // 窗口退出请求先经过编辑器脏状态检查（关闭确认由 RoadEditor 统一管理）。
        if !self.allow_close && ui.ctx().input(|i| i.viewport().close_requested()) {
            if self.editor.request_close(EditorCloseIntent::ExitApp) {
                // 允许关闭：强制冲刷待写的编辑会话（失败只记 error，不阻止退出）。
                self.editor.flush_persistence_now();
            } else {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        egui::Panel::top("controls").show(ui, |ui| self.controls_ui(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_ui(ui));
        egui::Panel::bottom("events")
            .resizable(true)
            .default_size(110.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(self.bottom_tab == BottomTab::Events, "事件")
                        .clicked()
                    {
                        self.bottom_tab = BottomTab::Events;
                    }
                    if ui
                        .selectable_label(self.bottom_tab == BottomTab::Objects, "路网对象")
                        .clicked()
                    {
                        self.bottom_tab = BottomTab::Objects;
                    }
                });
                ui.separator();
                match self.bottom_tab {
                    BottomTab::Events => self.events_panel_ui(ui),
                    BottomTab::Objects => {
                        let rows = crate::data_list::data_rows(
                            self.session.view().static_view.as_deref(),
                            self.session.view().frame.as_ref().map(|f| f.view.as_ref()),
                        );
                        let clicked = crate::data_list::data_list_ui(
                            ui,
                            &rows,
                            self.session.selection().target(),
                        );
                        self.apply_data_list_click(clicked);
                    }
                }
            });
        let max_side = (ui.available_width() * 0.55).max(100.0);
        let before = self.editor.selected_edge();
        let layout = self.workspace();
        let editor_action = if layout == Workspace::Edit {
            egui::Panel::left("road_editor")
                .resizable(true)
                .default_size(620.0)
                .max_size(max_side)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("关闭编辑").clicked()
                            && self.editor.request_close(EditorCloseIntent::HidePanel)
                        {
                            self.switch_workspace(Workspace::Observe);
                        }
                        if !self.editor.edits_net(&self.net_path) {
                            ui.colored_label(Color32::YELLOW, "路网不同，地图联动已停用");
                        } else if ui.button("定位编辑路段").clicked() {
                            self.locate_editor_road();
                        }
                    });
                    egui::ScrollArea::both().show(ui, |ui| self.editor.ui(ui)).inner
                })
                .inner
        } else {
            None
        };
        if self.editor.visible && before != self.editor.selected_edge() {
            self.locate_editor_road();
        }
        let results_action = if self.results.visible {
            egui::Panel::right("results")
                .resizable(true)
                .default_size(440.0)
                .max_size(max_side)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("周期图路段");
                        ui.add(egui::TextEdit::singleline(&mut self.results.cycle_road)
                            .desired_width(56.0).hint_text("编号"));
                        let road = self.results.cycle_road_no().map(Target::Road);
                        let valid = road.as_ref().and_then(|t| self.anchor(t)).is_some();
                        if ui.add_enabled(valid, egui::Button::new("地图定位")).clicked() {
                            self.locate_cycle_road();
                        }
                        if !valid {
                            ui.small("点选地图路段或输入有效编号");
                        }
                    });
                    let current_time = self.session.view().status.map(|s| s.sim_time).unwrap_or(0.0);
                    results_panel::results_panel_ui(
                        ui,
                        &mut self.results,
                        self.session.epoch(),
                        current_time,
                    )
                })
                .inner
        } else {
            None
        };
        if layout == Workspace::Observe {
            egui::Panel::right("inspector")
                .resizable(true)
                .default_size(320.0)
                .max_size(max_side)
                .show(ui, |ui| self.inspector_panel_ui(ui));
        }
        match editor_action {
            Some(RoadEditorAction::Reload(path)) => {
                self.canvas.reset(CanvasReset::Reload, &mut self.editor);
                self.request_load(path);
            }
            Some(RoadEditorAction::SetLaneEmergency {
                edge,
                lane,
                emergency,
            }) => {
                let _ = self
                    .handle
                    .send(SimCommand::Control(RuntimeOp::SetLaneEmergency {
                        edge,
                        lane,
                        emergency,
                    }));
            }
            Some(RoadEditorAction::SyncLaneEmergency(states)) => {
                for (edge, lane, emergency) in states {
                    let _ = self.handle.send(SimCommand::Control(
                        RuntimeOp::SetLaneEmergency {
                            edge,
                            lane,
                            emergency,
                        },
                    ));
                }
            }
            None => {}
        }
        match results_action {
            Some(ResultsAction::Refresh) => {
                let _ = self.handle.send(SimCommand::RefreshResults);
            }
            Some(ResultsAction::ExportResults { dir, epoch, seq }) => {
                let _ = self.handle.send(SimCommand::ExportResults { dir, epoch, seq });
            }
            None => {}
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.canvas_ui(ui));
        // 模态对话框画在所有面板之后（浮在上层）。
        match net_picker::network_picker_ui(ui, &mut self.picker) {
            Some(PickerAction::Load(path)) => {
                self.request_picker_load(path);
            }
            Some(PickerAction::Cancel) => {
                self.abort_pending_load();
                self.picker.close();
            }
            None => {}
        }
        // 加密/解密路网文件对话框（浮在上层）。
        netfile::cipher_dialog_ui(ui.ctx(), &mut self.cipher);
        // 新建空白路网对话框（写盘后立即体检；创建成功即切到新路网）。
        crate::net_checkup::new_network_dialog_ui(ui.ctx(), &mut self.new_network);
        if let Some(path) = self.new_network.created.take() {
            self.request_picker_load(path);
        }
        // 最近打开/最近编辑：列表变化后防抖写盘到应用配置目录。
        let now = ui.ctx().input(|i| i.time);
        self.persist_prefs_if_due(now);
        // ADR-19：编辑会话防抖写盘（面板隐藏也要调——会话变更不依赖面板可见）。
        self.editor.flush_persistence(now);
        // 运行期控制浮窗（同样浮在面板之上）。
        let info = ControlContext {
            static_view: self.session.view().static_view.as_deref(),
            frame: self.session.view().frame.as_ref().map(|f| f.view.as_ref()),
        };
        if self.experiment.window_ui(ui.ctx()) {
            self.network_demand.open_for_experiment();
        }
        self.scenarios.window_ui(ui.ctx());
        self.network_demand.window_ui(ui.ctx());
        if let Some(path) = self.network_demand.take_experiment_path() {
            self.experiment.attach_network_path(path);
        }
        self.replay.window_ui(ui.ctx());
        self.compare.window_ui(ui.ctx());
        if let Some(op) = control_panel::control_panel_ui(ui, &mut self.controls, &info) {
            self.controls.last_error = None;
            let _ = self.handle.send(SimCommand::Control(op));
        }
        if let Some(outcome) = self.editor.close_modal_ui(ui.ctx()) {
            match outcome {
                EditorCloseOutcome::HidePanel { reload } => {
                    self.canvas.reset(CanvasReset::Close, &mut self.editor);
                    if let Some(path) = reload {
                        self.request_load(path);
                    }
                    self.switch_workspace(Workspace::Observe);
                }
                EditorCloseOutcome::ExitApp => {
                    // 脏关闭确认走完后同样强制冲刷一次（失败只记 error，不阻止退出）。
                    self.editor.flush_persistence_now();
                    self.allow_close = true;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        if let Some(smoke) = &mut self.smoke {
            let status = self.session.view().status;
            let sim_time = status.as_ref().map(|s| s.sim_time).unwrap_or(0.0);
            let vehicles = status.as_ref().map(|s| s.vehicle_count).unwrap_or(0);
            if smoke.record(
                smoke.elapsed_secs(),
                self.smoke_accepted_frames,
                sim_time,
                vehicles,
            ) {
                println!("{}", smoke.summary());
            }
            if smoke.finished() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

/// 启动 eframe 窗口（阻塞直到窗口关闭）。
pub fn run_native(net_path: PathBuf, dt: f64) -> Result<(), String> {
    run_native_with_smoke(net_path, dt, None)
}

/// 启动 eframe 窗口；可选窗口冒烟配置（用于 T-909 G0-3 决策门复验）。
pub fn run_native_with_smoke(
    net_path: PathBuf,
    dt: f64,
    smoke: Option<SmokeConfig>,
) -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_title("LiikeSim-rs GUI"),
        ..Default::default()
    };
    eframe::run_native(
        "LiikeSim-rs GUI",
        options,
        Box::new(move |cc| Ok(Box::new(GuiApp::new_with_smoke(cc, net_path, dt, smoke)))),
    )
    .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    use liikesim_rs::network::load_network;
    use liikesim_rs::sim::SimConfig;
    use liikesim_rs::sim::view::{
        FrameEvents, FrameView, NmvView, SignalStateView, VehicleFrame, VIEW_SCHEMA_VERSION,
    };

    use crate::canvas_interaction::CanvasOutcome;
    use crate::controller::{FrameEnvelope, WorkerCore, WorkerState, apply_command};
    use crate::results::{DetectorSample, DetectorSnapshot, ResultSnapshot};

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    const MINIMAL_XML: &str = r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" length="100.0" width="3.5" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="30.0" width="3.5"/>
  </lanes>
</root>"#;

    fn minimal_core() -> WorkerCore {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "liikesim_gui_app_test_{}_{}.xml",
            std::process::id(),
            id
        ));
        std::fs::write(&path, MINIMAL_XML).expect("写临时路网");
        let net = load_network(&path).expect("解析临时路网");
        let _ = std::fs::remove_file(&path);
        WorkerCore::new_with_config(net, 0.1, &SimConfig::default())
    }

    fn feed(core: &mut WorkerCore, state: &mut ViewState, cmd: SimCommand) {
        let (events, _) = apply_command(core, cmd);
        for event in events {
            state.apply_event(event);
        }
    }

    #[test]
    fn view_state_drops_stale_epoch_frames_and_duplicate_seqs() {
        let mut core = minimal_core();
        let mut state = ViewState::default();
        state.apply_event(WorkerEvent::Static {
            epoch: core.epoch(),
            view: Arc::new(core.static_view()),
            origin: StaticOrigin::Initial,
        });
        state.apply_event(WorkerEvent::Frame(core.build_frame()));
        assert!(state.take_static_change().is_some());
        assert_eq!(state.epoch, 0);
        assert_eq!(state.status.unwrap().seq, 0);

        feed(&mut core, &mut state, SimCommand::Step);
        assert_eq!(state.status.unwrap().seq, 1);
        // 重复/倒退 seq 被丢弃。
        let duplicate = core.build_frame();
        state.apply_event(WorkerEvent::Frame(duplicate));
        assert_eq!(state.status.unwrap().seq, 1);

        // Reset：Static(epoch=1) 后 Frame(seq=0) 被接受，并触发重新 fit。
        feed(&mut core, &mut state, SimCommand::Reset);
        assert!(state.take_static_change().is_some());
        assert_eq!(state.epoch, 1);
        assert_eq!(state.status.unwrap().seq, 0);
        assert!(!state.status.unwrap().playing);

        // 旧 epoch 的延迟帧与静态视图都不覆盖新 epoch。
        let mut stale = core.build_frame();
        stale.epoch = 0;
        stale.state.epoch = 0;
        stale.state.seq = 99;
        state.apply_event(WorkerEvent::Frame(stale));
        assert_eq!(state.epoch, 1);
        assert_eq!(state.status.unwrap().seq, 0);
        let stale_static = core.static_view();
        state.apply_event(WorkerEvent::Static {
            epoch: 0,
            view: Arc::new(stale_static),
            origin: StaticOrigin::Reset,
        });
        assert_eq!(state.epoch, 1);
        assert!(state.take_static_change().is_none());

        feed(&mut core, &mut state, SimCommand::Step);
        assert_eq!(state.epoch, 1);
        assert_eq!(state.status.unwrap().seq, 1);
    }

    #[test]
    fn install_fonts_prefers_embedded_font() {
        let ctx = Context::default();
        assert_eq!(install_fonts(&ctx), FontSource::Embedded);
    }

    #[test]
    fn apply_event_returns_only_accepted_frames() {
        let mut core = minimal_core();
        let mut state = ViewState::default();
        // Static 不是帧。
        assert!(state
            .apply_event(WorkerEvent::Static {
                epoch: core.epoch(),
                view: Arc::new(core.static_view()),
                origin: StaticOrigin::Initial,
            })
            .is_none());
        // 首帧 seq=0 被接受并返回。
        let accepted = state
            .apply_event(WorkerEvent::Frame(core.build_frame()))
            .expect("首帧被接受");
        assert_eq!(accepted.state.seq, 0);
        // 重复 seq 被丢弃。
        assert!(state
            .apply_event(WorkerEvent::Frame(core.build_frame()))
            .is_none());
        // Step 产生的帧（seq=1）被接受并返回。
        let (step_events, _) = apply_command(&mut core, SimCommand::Step);
        let accepted: Vec<_> = step_events
            .into_iter()
            .filter_map(|event| state.apply_event(event))
            .collect();
        assert_eq!(accepted.len(), 1);
        assert_eq!(accepted[0].state.seq, 1);
        // 倒退 seq 被丢弃。
        let mut stale = core.build_frame();
        stale.state.seq = 0;
        assert!(state.apply_event(WorkerEvent::Frame(stale)).is_none());
        // Reset 事件序列：Static（抬 epoch，不是帧）→ Frame(seq=0, epoch=1)。
        let (reset_events, _) = apply_command(&mut core, SimCommand::Reset);
        let mut reset_iter = reset_events.into_iter();
        let static_event = reset_iter.next().expect("Reset 先发 Static");
        assert!(state.apply_event(static_event).is_none());
        // Static 已把 epoch 抬到 1：旧 epoch 帧被丢弃。
        let mut old = core.build_frame();
        old.epoch = 0;
        old.state.epoch = 0;
        old.state.seq = 99;
        assert!(state.apply_event(WorkerEvent::Frame(old)).is_none());
        let frame_event = reset_iter.next().expect("Reset 再发 Frame");
        let accepted = state
            .apply_event(frame_event)
            .expect("新 epoch 帧被接受");
        assert_eq!(accepted.epoch, 1);
        assert_eq!(accepted.state.seq, 0);
        // Status / Error 不是帧。
        assert!(state
            .apply_event(WorkerEvent::Error("x".to_string()))
            .is_none());
    }

    #[test]
    fn view_state_records_error_and_ignores_old_epoch_status() {
        let mut state = ViewState::default();
        state.epoch = 2;
        let old = WorkerState {
            epoch: 1,
            seq: 5,
            playing: true,
            speed: 1.0,
            sim_time: 0.5,
            vehicle_count: 0,
            dt: 0.1,
            end_time: 0.0,
            finished: false,
        };
        state.apply_event(WorkerEvent::Status(old));
        assert!(state.status.is_none());
        state.apply_event(WorkerEvent::Error("读取路网失败".to_string()));
        assert_eq!(state.error.as_deref(), Some("读取路网失败"));
    }

    #[test]
    fn frame_epoch_larger_than_current_is_accepted_and_resets_seq_tracking() {
        let core = minimal_core();
        let mut state = ViewState::default();
        let mut frame = core.build_frame();
        frame.state.seq = 7;
        state.epoch = 0;
        state.last_seq = Some(7);
        frame.epoch = 3;
        frame.state.epoch = 3;
        frame.state.seq = 0;
        let mut view = (*frame.view).clone();
        view.seq = 0;
        frame.view = Arc::new(view);
        state.apply_event(WorkerEvent::Frame(frame));
        assert_eq!(state.epoch, 3);
        assert_eq!(state.status.unwrap().seq, 0);
    }

    #[test]
    fn control_result_refreshes_same_seq_in_place_and_ignores_stale_epoch() {
        let core = minimal_core();
        let mut state = ViewState::default();
        state.apply_event(WorkerEvent::Static {
            epoch: 0,
            view: Arc::new(core.static_view()),
            origin: StaticOrigin::Initial,
        });
        state.apply_event(WorkerEvent::Frame(core.build_frame()));
        assert!(state.take_static_change().is_some());
        assert_eq!(state.last_seq, Some(0));

        let mut refresh = core.build_frame();
        let mut view = (*refresh.view).clone();
        view.sim_time = 42.0;
        refresh.view = Arc::new(view);
        let event = WorkerEvent::ControlResult {
            epoch: 0,
            seq: 0,
            op: crate::control::RuntimeOp::SetPhase {
                node_id: 1,
                phase_no: 2,
            },
            ok: true,
            message: "设置信号灯相位成功".to_string(),
            refresh: Some(refresh),
        };
        // ControlResult 不是接受帧：不返回 Some，不改 last_seq。
        assert!(state.apply_event(event).is_none());
        assert_eq!(state.last_seq, Some(0), "seq 跟踪不变");
        let shown = state.frame.as_ref().expect("刷新后仍有帧");
        assert_eq!(shown.view.sim_time, 42.0, "同 seq 重投影替换显示帧");
        assert_eq!(state.status.unwrap().seq, 0);

        // 旧 epoch 的 refresh 不得覆盖当前帧。
        state.epoch = 1;
        state.last_seq = Some(0);
        let mut stale = core.build_frame();
        let mut view = (*stale.view).clone();
        view.sim_time = 99.0;
        stale.view = Arc::new(view);
        let stale_event = WorkerEvent::ControlResult {
            epoch: 0,
            seq: 0,
            op: crate::control::RuntimeOp::SetPhase {
                node_id: 1,
                phase_no: 1,
            },
            ok: true,
            message: "设置信号灯相位成功".to_string(),
            refresh: Some(stale),
        };
        assert!(state.apply_event(stale_event).is_none());
        assert_eq!(
            state.frame.as_ref().unwrap().view.sim_time,
            42.0,
            "旧 epoch refresh 被忽略"
        );

        // seq 与 last_seq 不匹配的 refresh 也被忽略。
        let mut wrong_seq = core.build_frame();
        wrong_seq.state.seq = 5;
        let mut view = (*wrong_seq.view).clone();
        view.sim_time = 7.0;
        wrong_seq.view = Arc::new(view);
        let wrong_event = WorkerEvent::ControlResult {
            epoch: 1,
            seq: 0,
            op: crate::control::RuntimeOp::SetPhase {
                node_id: 1,
                phase_no: 1,
            },
            ok: true,
            message: "设置信号灯相位成功".to_string(),
            refresh: Some(wrong_seq),
        };
        assert!(state.apply_event(wrong_event).is_none());
        assert_eq!(
            state.frame.as_ref().unwrap().view.sim_time,
            42.0,
            "seq 不匹配 refresh 被忽略"
        );
    }

    const TWO_ROAD_XML: &str = r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" length="100.0" width="3.5" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" laneNum="1" length="100.0" width="3.5" geom="[100,0,0;200,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="30.0" width="3.5"/>
    <lane roadsegId="2" laneNo="1" speed="30.0" width="3.5"/>
  </lanes>
</root>"#;

    fn temp_network(tag: &str, xml: &str) -> PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "liikesim_gui_load_tx_{tag}_{}_{}.xml",
            std::process::id(),
            id
        ));
        std::fs::write(&path, xml).expect("写临时路网");
        path
    }

    fn wait_until(
        app: &mut GuiApp,
        timeout: Duration,
        mut done: impl FnMut(&GuiApp) -> bool,
    ) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            app.drain_events();
            if done(app) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn load_transaction_matches_terminal_events_by_request_identity() {
        let a = PathBuf::from("a.xml");
        let b = PathBuf::from("b.xml");
        let mut tx = LoadTransaction::default();
        assert_eq!(tx.pending_path(), None);
        assert_eq!(tx.confirm(0), None);

        let ra = tx.begin(a.clone());
        let rb = tx.begin(b.clone());
        assert_eq!(tx.pending_path(), Some(b.as_path()));
        assert_eq!(tx.pending_len(), 2, "连续加载各自登记，不互相覆盖");
        // A 的终态只确认 A（旧实现会让任意 Static 确认 B）。
        assert_eq!(tx.confirm(ra), Some(a));
        assert_eq!(tx.pending_len(), 1);
        assert_eq!(tx.confirm(ra), None, "一次 Static 只确认一次");
        assert_eq!(tx.confirm(rb), Some(b.clone()));
        assert_eq!(tx.pending_len(), 0);

        let ra = tx.begin(PathBuf::from("a.xml"));
        assert_eq!(tx.fail(ra), Some((PathBuf::from("a.xml"), false)));
        assert_eq!(tx.fail(ra), None, "同一请求只结算一次");

        // 取消等待只标记「不再报告错误」，请求仍等待终态（其 Static 仍会如实切换）。
        let rb = tx.begin(b.clone());
        tx.dismiss(Some(rb));
        assert_eq!(tx.pending_len(), 1);
        assert_eq!(tx.fail(rb), Some((b, true)));
        assert_eq!(tx.latest(), None);
    }

    #[test]
    fn app_load_transaction_settles_only_the_matching_static() {
        let path_a = temp_network("id_a", MINIMAL_XML);
        let path_b = temp_network("id_b", TWO_ROAD_XML);
        let ctx = Context::default();
        let mut app = GuiApp::new_headless(&ctx, path_a.clone(), 0.1);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| a
                .session
                .view()
                .static_view
                .is_some()),
            "初始路网加载超时"
        );
        let view = app.session.view().static_view.clone().expect("静态视图");
        let epoch = app.session.epoch();

        // Reset 的 Static 不确认任何加载请求。
        let ra = app.load_tx.begin(path_b.clone());
        app.injected_events = Some(
            vec![WorkerEvent::Static {
                epoch,
                view: view.clone(),
                origin: StaticOrigin::Reset,
            }]
            .into(),
        );
        app.drain_events();
        assert_eq!(app.net_path(), path_a.as_path(), "Reset 不改变当前路网");
        assert_eq!(app.load_tx.pending_len(), 1);

        // A 的 Static 只确认 A；B 的终态随后单独到达。
        let rb = app.load_tx.begin(path_a.clone());
        app.injected_events = Some(
            vec![
                WorkerEvent::Static {
                    epoch,
                    view: view.clone(),
                    origin: StaticOrigin::Load(ra),
                },
                WorkerEvent::Static {
                    epoch,
                    view: view.clone(),
                    origin: StaticOrigin::Load(rb),
                },
            ]
            .into(),
        );
        app.drain_events();
        assert_eq!(app.net_path(), path_a.as_path());
        assert_eq!(app.load_tx.pending_len(), 0, "两条 Static 各结算自己的请求");

        // 取消等待后加载仍会生效（不回滚已发出的命令），但错误不再弹到对话框。
        let rc = app.load_tx.begin(path_b.clone());
        app.abort_pending_load();
        app.injected_events = Some(
            vec![
                WorkerEvent::Static {
                    epoch,
                    view: view.clone(),
                    origin: StaticOrigin::Load(rc),
                },
                WorkerEvent::LoadFailed {
                    request: rc,
                    message: "迟到的失败".to_string(),
                },
            ]
            .into(),
        );
        app.drain_events();
        assert_eq!(app.net_path(), path_b.as_path(), "取消等待不回滚已生效的加载");
        assert_eq!(app.load_tx.pending_len(), 0);
        assert!(app.picker.last_error.is_none(), "已取消的请求不报告错误");

        // 未取消的失败进入对话框并结算该请求。
        let rd = app.load_tx.begin(path_a.clone());
        app.injected_events = Some(
            vec![WorkerEvent::LoadFailed {
                request: rd,
                message: "读取路网失败".to_string(),
            }]
            .into(),
        );
        app.drain_events();
        assert_eq!(app.picker.last_error.as_deref(), Some("读取路网失败"));
        assert_eq!(app.load_tx.pending_len(), 0);
    }

    #[test]
    fn app_load_transaction_confirms_on_static_and_recovers_on_error() {
        let path_a = temp_network("a", MINIMAL_XML);
        let path_b = temp_network("b", TWO_ROAD_XML);
        let bad = temp_network("bad", "<root><broken");
        let ctx = Context::default();
        let mut app = GuiApp::new_headless(&ctx, path_a.clone(), 0.1);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| {
                a.session
                    .view()
                    .static_view
                    .as_ref()
                    .is_some_and(|v| v.roads.len() == 1)
            }),
            "初始路网加载超时"
        );
        assert_eq!(app.load_tx.pending_path(), None, "初始加载不走切换事务");
        assert_eq!(app.net_path(), path_a.as_path());

        // 成功切换：发出请求后待定；新 Static 到达即确认路径、记最近并关闭 picker。
        app.picker.open = true;
        app.picker.last_error = Some("旧错误".into());
        app.request_load(path_b.clone());
        assert_eq!(app.load_tx.pending_path(), Some(path_b.as_path()));
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| {
                a.session
                    .view()
                    .static_view
                    .as_ref()
                    .is_some_and(|v| v.roads.len() == 2)
                    && a.load_tx.pending_path().is_none()
            }),
            "切换到两路段路网超时"
        );
        assert_eq!(app.net_path(), path_b.as_path());
        assert!(!app.picker.open);
        assert_eq!(app.picker.last_error, None);
        assert_eq!(app.picker.recent.first(), Some(&path_b.display().to_string()));

        // 加载失败：取消待确认事务、错误进 picker，当前路径与静态视图保持不变。
        app.picker.open = true;
        app.request_load(bad.clone());
        assert_eq!(app.load_tx.pending_path(), Some(bad.as_path()));
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| {
                a.load_tx.pending_path().is_none() && a.picker.last_error.is_some()
            }),
            "加载失败事件超时"
        );
        assert_eq!(app.net_path(), path_b.as_path());
        assert_eq!(app.session.view().static_view.as_ref().unwrap().roads.len(), 2);
        assert!(app.picker.open, "失败后选择器保持打开展示错误");

        // 取消等待只标记「不再报告错误」；请求仍等待自己的终态（不回滚已发出的命令）。
        let cancelled = app.load_tx.begin(path_a.clone());
        app.abort_pending_load();
        assert_eq!(app.load_tx.pending_len(), 1, "取消等待不丢弃已发出的命令");
        let _ = app.load_tx.fail(cancelled);

        // Reset 不结算任何加载请求（它自己的 Static 带 `origin: Reset`），仍抬 epoch。
        let pending = app.load_tx.begin(path_a.clone());
        let before_epoch = app.session.epoch();
        app.reset_simulation();
        assert_eq!(app.load_tx.pending_len(), 1, "Reset 不吞掉未终结的加载请求");
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| {
                a.session.epoch() > before_epoch
            }),
            "Reset 后 epoch 未前进"
        );
        assert_eq!(app.net_path(), path_b.as_path());
        assert_eq!(app.session.view().static_view.as_ref().unwrap().roads.len(), 2);
        assert_eq!(app.load_tx.pending_path(), Some(path_a.as_path()));
        let _ = app.load_tx.fail(pending);
        let _ = std::fs::remove_file(path_a);
        let _ = std::fs::remove_file(path_b);
        let _ = std::fs::remove_file(bad);
    }

    /// 把一帧画布输入交给 `GuiApp` 持有的控制器（右键/双击分支测试用；不经 egui 事件层）。
    fn drive_canvas(app: &mut GuiApp, input: CanvasInput, rect: egui::Rect) -> CanvasOutcome {
        let frame = CanvasFrame {
            rect,
            camera: &app.camera,
            static_view: app.session.view().static_view.as_deref(),
            net_path: &app.net_path,
        };
        app.canvas.handle(&input, &frame, &mut app.editor)
    }

    fn secondary(pos: Option<egui::Pos2>) -> CanvasInput {
        CanvasInput { pointer: pos, secondary_clicked: true, ..Default::default() }
    }

    const CANVAS_APP_XML: &str = r#"<root><routes>
      <route roadNo="1" laneNum="1" length="100.0" width="10.0" typeId="10" upNodeId="0" downNodeId="11" geom="[0,0,0;100,0,0]"/>
      <route roadNo="2" laneNum="1" length="100.0" width="10.0" typeId="10" upNodeId="11" downNodeId="22" geom="[100,0,0;200,0,0]"/>
    </routes><lanes>
      <lane roadsegId="1" laneNo="1" nodeId="11" speed="30.0" width="10.0"/>
      <lane roadsegId="2" laneNo="1" nodeId="22" speed="30.0" width="10.0"/>
    </lanes></root>"#;

    #[test]
    fn canvas_right_click_creates_car_route_and_static_in_editor() {
        let path = temp_network("car_route_canvas", CANVAS_APP_XML);
        let ctx = Context::default();
        let mut app = GuiApp::new_headless(&ctx, path.clone(), 0.1);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| {
                a.session
                    .view()
                    .static_view
                    .as_ref()
                    .is_some_and(|v| v.roads.len() == 2)
            }),
            "画布选线测试路网加载超时"
        );
        app.editor.visible = true;
        app.editor.open_path(&path).unwrap();
        app.editor.set_car_route_picking(true);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0));
        app.camera = Camera {
            center_x: 50.0,
            center_y: 0.0,
            scale: 2.0,
        };
        let center = rect.center();

        // 右键路段中心：起点态创建父（世界 50 m，路段 1）。
        let out = drive_canvas(&mut app, secondary(Some(center)), rect);
        assert_eq!(out.select_at, None, "右键应被消费");
        let state = app.editor.canvas_car_route_state().unwrap();
        assert_eq!(state.car_routes.len(), 1);
        assert_eq!(state.car_routes[0].road_no, 1);
        assert!((state.car_routes[0].location - 50.0).abs() < 1e-6);
        assert_eq!(state.active_parent, Some(1));

        // 再次右键：终点态给父追加静态路径。
        drive_canvas(&mut app, secondary(Some(center)), rect);
        let state = app.editor.canvas_car_route_state().unwrap();
        assert_eq!(state.static_routes[0].len(), 1);
        assert_eq!(state.static_routes[0][0].des_road_no, 1);
        assert!((state.static_routes[0][0].location - 50.0).abs() < 1e-6);

        // 右键空白：报未命中且不改模型。
        drive_canvas(&mut app, secondary(Some(egui::Pos2::ZERO)), rect);
        assert!(app
            .editor
            .error
            .as_deref()
            .is_some_and(|err| err.contains("未命中路段")));
        assert_eq!(
            app.editor
                .canvas_car_route_state()
                .unwrap()
                .static_routes[0]
                .len(),
            1
        );

        // 关闭画布选线后右键不再创建。
        app.editor.set_car_route_picking(false);
        drive_canvas(&mut app, secondary(Some(center)), rect);
        assert_eq!(
            app.editor
                .canvas_car_route_state()
                .unwrap()
                .car_routes
                .len(),
            1
        );
        assert_eq!(
            app.editor
                .canvas_car_route_state()
                .unwrap()
                .static_routes[0]
                .len(),
            1
        );
        let _ = std::fs::remove_file(path);
    }

    const CANVAS_MARKER_XML: &str = r#"<root><routes>
      <route roadNo="1" laneNum="1" length="100.0" width="10.0" typeId="10" upNodeId="0" downNodeId="11" geom="[0,0,0;100,0,0]"/>
      <route roadNo="2" laneNum="1" length="100.0" width="10.0" typeId="10" upNodeId="11" downNodeId="22" geom="[100,0,0;200,0,0]"/>
    </routes><lanes>
      <lane roadsegId="1" laneNo="1" nodeId="11" speed="30.0" width="10.0"/>
      <lane roadsegId="2" laneNo="1" nodeId="22" speed="30.0" width="10.0"/>
    </lanes><carRoutes>
      <carRoute carRouteNo="7" crName="路径7" roadNo="1" location="50" carClass="" allCarType="false" nodeId="0"/>
    </carRoutes></root>"#;

    #[test]
    fn canvas_right_click_adds_rsu_and_deletes_marker_when_toggles_on() {
        let path = temp_network("canvas_marker_toggles", CANVAS_MARKER_XML);
        let ctx = Context::default();
        let mut app = GuiApp::new_headless(&ctx, path.clone(), 0.1);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| {
                a.session
                    .view()
                    .static_view
                    .as_ref()
                    .is_some_and(|v| v.roads.len() == 2)
            }),
            "画布交互测试路网加载超时"
        );
        app.editor.visible = true;
        app.editor.open_path(&path).unwrap();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0));
        // 相机：世界 (50,0) → 屏幕 (100,100)（父标记所在），世界 (25,0) → 屏幕 (50,100)。
        app.camera = Camera {
            center_x: 100.0,
            center_y: 0.0,
            scale: 2.0,
        };
        let parent_screen = app.camera.world_to_screen([50.0, 0.0], rect);
        let empty_screen = app.camera.world_to_screen([25.0, 0.0], rect);
        // 两个开关默认关闭：右键不改模型、不报错。
        assert!(!app.editor.car_route_marker_edit_enabled());
        assert!(!app.editor.canvas_rsu_add_enabled());
        drive_canvas(&mut app, secondary(Some(parent_screen)), rect);
        assert_eq!(
            app.editor.canvas_car_route_state().unwrap().car_routes.len(),
            1
        );
        assert!(!app
            .editor
            .diff_lines()
            .iter()
            .any(|line| line.contains("RSU 新增")));
        assert!(app.editor.error.is_none());
        // 只开「画布右键新增 RSU」：空白/路段右键新增 RSU，标记处也不删除。
        app.editor.set_canvas_rsu_add(true);
        drive_canvas(&mut app, secondary(Some(empty_screen)), rect);
        assert!(
            app.editor
                .diff_lines()
                .iter()
                .any(|line| line.contains("RSU 新增")),
            "应新增 RSU: {:?}",
            app.editor.diff_lines()
        );
        assert_eq!(
            app.editor.canvas_car_route_state().unwrap().car_routes.len(),
            1,
            "未开标记编辑不应删标记"
        );
        assert!(app.editor.error.is_none(), "{:?}", app.editor.error);
        // 只开「画布编辑标记」：标记上右键删除整条车辆路径；撤销可恢复。
        app.editor.set_canvas_rsu_add(false);
        app.editor.set_car_route_marker_edit(true);
        drive_canvas(&mut app, secondary(Some(parent_screen)), rect);
        assert!(
            app.editor
                .canvas_car_route_state()
                .unwrap()
                .car_routes
                .is_empty(),
            "标记上右键应删除父路径: {:?}",
            app.editor.error
        );
        assert!(app.editor.error.is_none(), "{:?}", app.editor.error);
        assert!(app.editor.undo(), "删除应可撤销");
        assert_eq!(
            app.editor.canvas_car_route_state().unwrap().car_routes.len(),
            1
        );
        // 画布选线开启时右键优先选线（新建一条父路径，而不是删除已有标记）。
        app.editor.set_car_route_picking(true);
        drive_canvas(&mut app, secondary(Some(parent_screen)), rect);
        assert_eq!(
            app.editor.canvas_car_route_state().unwrap().car_routes.len(),
            2,
            "画布选线优先：应新建父路径而非删除"
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn canvas_drag_moves_car_route_marker_and_suppresses_pan() {
        let path = temp_network("canvas_marker_drag", CANVAS_MARKER_XML);
        let ctx = Context::default();
        let mut app = GuiApp::new_headless(&ctx, path.clone(), 0.1);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| {
                a.session
                    .view()
                    .static_view
                    .as_ref()
                    .is_some_and(|v| v.roads.len() == 2)
            }),
            "拖拽测试路网加载超时"
        );
        app.editor.visible = true;
        app.editor.open_path(&path).unwrap();
        app.editor.set_car_route_marker_edit(true);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0));
        let raw = |events: Vec<egui::Event>, time: f64| egui::RawInput {
            screen_rect: Some(screen),
            time: Some(time),
            events,
            ..Default::default()
        };
        // 先布局一帧：egui 需要 widget rect 才能在后续帧命中指针。
        let _ = crate::run_ui_headless(&ctx, raw(Vec::new(), 0.0), |ui| app.canvas_ui(ui));
        app.auto_fit = false;
        app.camera = Camera {
            center_x: 100.0,
            center_y: 0.0,
            scale: 2.0,
        };
        let from = app.camera.world_to_screen([50.0, 0.0], screen);
        let to = app.camera.world_to_screen([70.0, 0.0], screen);
        // 按下 → 按住拖动 → 松开，三步各一帧。
        let _ = crate::run_ui_headless(
            &ctx,
            raw(
                vec![
                    egui::Event::PointerMoved(from),
                    egui::Event::PointerButton {
                        pos: from,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::default(),
                    },
                ],
                0.01,
            ),
            |ui| app.canvas_ui(ui),
        );
        let _ = crate::run_ui_headless(&ctx, raw(vec![egui::Event::PointerMoved(to)], 0.02), |ui| {
            app.canvas_ui(ui)
        });
        let _ = crate::run_ui_headless(
            &ctx,
            raw(
                vec![
                    egui::Event::PointerMoved(to),
                    egui::Event::PointerButton {
                        pos: to,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::default(),
                    },
                ],
                0.03,
            ),
            |ui| app.canvas_ui(ui),
        );
        let state = app.editor.canvas_car_route_state().unwrap();
        assert_eq!(state.car_routes.len(), 1);
        assert_eq!(state.car_routes[0].road_no, 1);
        assert!(
            (state.car_routes[0].location - 70.0).abs() < 1.0,
            "标记应被拖到里程 ~70，实际 {}（错误 {:?}）",
            state.car_routes[0].location,
            app.editor.error
        );
        // 拖拽标记期间不平移相机。
        assert_eq!(app.camera.center_x, 100.0, "拖标记不应平移相机");
        assert_eq!(app.camera.center_y, 0.0, "拖标记不应平移相机");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn canvas_click_branch_handles_secondary_and_double_click() {
        let path = temp_network("canvas_branch", CANVAS_APP_XML);
        let ctx = Context::default();
        let mut app = GuiApp::new_headless(&ctx, path.clone(), 0.1);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| {
                a.session
                    .view()
                    .static_view
                    .as_ref()
                    .is_some_and(|v| v.roads.len() == 2)
            }),
            "画布分支测试路网加载超时"
        );
        app.editor.visible = true;
        app.editor.open_path(&path).unwrap();
        app.editor.set_car_route_picking(true);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0));
        app.camera = Camera {
            center_x: 50.0,
            center_y: 0.0,
            scale: 2.0,
        };
        // 右键分支：有指针 → 拾取；无指针 → 忽略（不报误导弹错）。
        let out = drive_canvas(&mut app, secondary(Some(rect.center())), rect);
        assert_eq!(out.select_at, None, "右键应被消费");
        assert_eq!(
            app.editor.canvas_car_route_state().unwrap().car_routes.len(),
            1
        );
        assert!(app.editor.error.is_none());
        let out = drive_canvas(&mut app, secondary(None), rect);
        assert_eq!(out.select_at, None, "无指针右键仍被消费");
        assert!(app.editor.error.is_none());
        assert_eq!(
            app.editor.canvas_car_route_state().unwrap().car_routes.len(),
            1
        );
        // 双击分支：适配视图 + 复位起点态（活动父清空，仍保持画布选线开启）。
        assert_eq!(
            app.editor.canvas_car_route_state().unwrap().active_parent,
            Some(1)
        );
        let dbl = CanvasInput { double_clicked: true, ..Default::default() };
        let out = drive_canvas(&mut app, dbl, rect);
        assert!(out.fit_view, "双击应请求适配视图");
        assert_eq!(out.select_at, None);
        assert_eq!(
            app.editor.canvas_car_route_state().unwrap().active_parent,
            None
        );
        assert!(app.editor.car_route_picking_enabled());
        // 普通左键分支交回 viewer 拾取（select_at = 当前指针）。
        let click = CanvasInput { pointer: Some(rect.center()), clicked: true, ..Default::default() };
        let out = drive_canvas(&mut app, click, rect);
        assert!(!out.fit_view);
        assert_eq!(out.select_at, Some(rect.center()));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn canvas_right_click_rejects_when_editor_file_differs_from_view() {
        let path_a = temp_network("canvas_src_a", CANVAS_APP_XML);
        let path_b = temp_network("canvas_src_b", CANVAS_APP_XML);
        let ctx = Context::default();
        let mut app = GuiApp::new_headless(&ctx, path_a.clone(), 0.1);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| {
                a.session
                    .view()
                    .static_view
                    .as_ref()
                    .is_some_and(|v| v.roads.len() == 2)
            }),
            "画布选线异源测试路网加载超时"
        );
        app.editor.visible = true;
        app.editor.open_path(&path_b).unwrap();
        app.editor.set_car_route_picking(true);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0));
        app.camera = Camera {
            center_x: 50.0,
            center_y: 0.0,
            scale: 2.0,
        };
        drive_canvas(&mut app, secondary(Some(rect.center())), rect);
        assert_eq!(
            app.editor.error.as_deref(),
            Some("编辑中的路网与当前查看路网不同，无法画布选线；请先保存/另存为并重新载入")
        );
        assert!(app
            .editor
            .canvas_car_route_state()
            .unwrap()
            .car_routes
            .is_empty());
        let _ = std::fs::remove_file(path_a);
        let _ = std::fs::remove_file(path_b);
    }

    const CANVAS_NODES_XML: &str = r#"<root><routes>
      <route roadNo="1" laneNum="1" length="100.0" width="10.0" typeId="10" upNodeId="1" downNodeId="2" geom="[0,0,0;100,0,0]"/>
    </routes><lanes><lane roadsegId="1" laneNo="1" nodeId="2" speed="30.0" width="10.0"/></lanes>
    <nodes><node num="1" x="0" y="0" z="3"/><node num="2" x="100" y="0" z="4"/></nodes></root>"#;

    #[test]
    fn app_reset_epoch_clears_canvas_node_selection() {
        let path = temp_network("canvas_epoch_selection", CANVAS_NODES_XML);
        let ctx = Context::default();
        let mut app = GuiApp::new_headless(&ctx, path.clone(), 0.1);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| a
                .session
                .view()
                .static_view
                .is_some()),
            "节点路网加载超时"
        );
        app.editor.visible = true;
        app.editor.open_path(&path).unwrap();
        app.editor.set_node_edit_for_test(true);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0));
        app.camera = Camera {
            center_x: 50.0,
            center_y: 0.0,
            scale: 2.0,
        };
        let a = egui::pos2(60.0, 40.0);
        let b = egui::pos2(340.0, 160.0);
        let shift_box = |pointer, kind: &str| match kind {
            "start" => CanvasInput {
                pointer: Some(pointer),
                press_origin: Some(pointer),
                drag_started: true,
                shift: true,
                ..Default::default()
            },
            "drag" => CanvasInput { pointer: Some(pointer), dragged: true, shift: true, ..Default::default() },
            _ => CanvasInput { pointer: Some(pointer), drag_stopped: true, shift: true, ..Default::default() },
        };
        drive_canvas(&mut app, shift_box(a, "start"), rect);
        drive_canvas(&mut app, shift_box(b, "drag"), rect);
        drive_canvas(&mut app, shift_box(b, "stop"), rect);
        assert_eq!(app.canvas.paint_state().selected_nodes, [1, 2], "先框选节点 1、2");
        let before = app.session.epoch();
        app.reset_simulation();
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| a.session.epoch() > before),
            "Reset 后 epoch 未前进"
        );
        assert!(
            app.canvas.paint_state().selected_nodes.is_empty(),
            "epoch 前进应清空已提交的节点框选选择"
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn canvas_box_select_suppresses_pan() {
        let path = temp_network("canvas_box_pan", CANVAS_APP_XML);
        let ctx = Context::default();
        let mut app = GuiApp::new_headless(&ctx, path.clone(), 0.1);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| a
                .session
                .view()
                .static_view
                .as_ref()
                .is_some_and(|v| v.roads.len() == 2)),
            "框选平移测试路网加载超时"
        );
        app.editor.visible = true;
        app.editor.open_path(&path).unwrap();
        app.editor.set_node_edit_for_test(true);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0));
        let shift = egui::Modifiers { shift: true, ..Default::default() };
        let raw = |events: Vec<egui::Event>, time: f64| egui::RawInput {
            screen_rect: Some(screen),
            time: Some(time),
            events: std::iter::once(egui::Event::ModifiersChanged(shift))
                .chain(events)
                .collect(),
            ..Default::default()
        };
        let _ = crate::run_ui_headless(&ctx, raw(Vec::new(), 0.0), |ui| app.canvas_ui(ui));
        app.auto_fit = false;
        app.camera = Camera { center_x: 100.0, center_y: 0.0, scale: 2.0 };
        let from = egui::pos2(50.0, 40.0);
        let to = egui::pos2(150.0, 160.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: shift,
        };
        let _ = crate::run_ui_headless(
            &ctx,
            raw(vec![egui::Event::PointerMoved(from), button(from, true)], 0.01),
            |ui| app.canvas_ui(ui),
        );
        let _ = crate::run_ui_headless(
            &ctx,
            raw(vec![egui::Event::PointerMoved(to)], 0.02),
            |ui| app.canvas_ui(ui),
        );
        let _ = crate::run_ui_headless(
            &ctx,
            raw(vec![egui::Event::PointerMoved(to), button(to, false)], 0.03),
            |ui| app.canvas_ui(ui),
        );
        assert_eq!(app.camera.center_x, 100.0, "框选拖拽不应平移相机");
        assert_eq!(app.camera.center_y, 0.0, "框选拖拽不应平移相机");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn auto_refresh_requires_finished_transition_and_visible_results() {
        assert!(should_auto_refresh_results(false, true, true));
        assert!(!should_auto_refresh_results(false, true, false));
        assert!(
            !should_auto_refresh_results(true, true, true),
            "已结束后再收到帧不重复刷新"
        );
        assert!(!should_auto_refresh_results(false, false, true));
        assert!(!should_auto_refresh_results(true, false, true), "Reset 不触发刷新");
        assert!(should_auto_refresh_on_pause(true, false, true, true));
        assert!(!should_auto_refresh_on_pause(true, false, false, true));
        assert!(!should_auto_refresh_on_pause(false, false, true, true));
        assert!(!should_auto_refresh_on_pause(true, false, true, false), "换 epoch 不刷新");
    }

    #[test]
    fn workspace_narrow_window_reserves_map_and_refits_until_user_locates() {
        let ctx = Context::default();
        let path = temp_network("workspace_size", TWO_ROAD_XML);
        let mut app = GuiApp::new_headless(&ctx, path, 0.1);
        app.editor = RoadEditor::default();
        assert!(wait_until(&mut app, Duration::from_secs(5), |a| a.session.view().static_view.is_some()));
        let draw = |app: &mut GuiApp, width| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 650.0))),
                ..Default::default()
            };
            let output = crate::run_ui_headless(&ctx, raw, |ui| app.bench_frame(ui));
            let map = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == Color32::from_rgb(24, 26, 31) => Some(r.rect),
                _ => None,
            }).expect("地图背景");
            assert!(map.width() >= width * 0.40 && map.height() >= 220.0, "{map:?}");
            map
        };
        draw(&mut app, 1280.0);
        for mode in [Workspace::Edit, Workspace::Analyze, Workspace::Observe] {
            app.switch_workspace(mode);
            let map = draw(&mut app, 800.0);
            for x in [0.0, 200.0] {
                assert!(map.contains(app.camera.world_to_screen([x, 0.0], map)), "{mode:?}");
            }
        }
        app.apply_data_list_click(Some(Target::Road(2)));
        draw(&mut app, 800.0);
        assert!((app.camera.center_x - 150.0).abs() < 0.01);
        app.camera.center_x = 123.0;
        app.switch_workspace(Workspace::Edit);
        draw(&mut app, 1280.0);
        assert_eq!(app.camera.center_x, 123.0);
        app.editor.select_edge(1);
        app.locate_editor_road();
        draw(&mut app, 1280.0);
        assert_eq!(app.session.selection().target(), Some(&Target::Road(1)));
        assert!((app.camera.center_x - 50.0).abs() < 0.01);
    }

    #[test]
    fn workspace_rejects_same_edge_in_another_draft() {
        let ctx = Context::default();
        let path = temp_network("workspace_a", TWO_ROAD_XML);
        let other = temp_network("workspace_b", TWO_ROAD_XML);
        let mut app = GuiApp::new_headless(&ctx, path, 0.1);
        assert!(wait_until(&mut app, Duration::from_secs(5), |a| a.session.view().static_view.is_some()));
        app.editor.open_path(&other).unwrap();
        app.editor.change_lane_num(1, 1).unwrap();
        app.switch_workspace(Workspace::Edit);
        app.select_target(Some(Target::Road(2)), false);
        assert_eq!(app.editor.selected_edge(), Some(1));
        app.locate_editor_road();
        assert_eq!(app.session.selection().target(), Some(&Target::Road(2)));
        assert!(app.editor.dirty() && app.editor.edits_net(&other));
        assert!(!app.editor.request_close(EditorCloseIntent::HidePanel));
    }

    #[test]
    fn workspace_links_roads_without_losing_drafts_or_moving_on_map_click() {
        let path = temp_network("layouts", TWO_ROAD_XML);
        let ctx = Context::default();
        let mut app = GuiApp::new_headless(&ctx, path.clone(), 0.1);
        assert!(wait_until(&mut app, Duration::from_secs(5), |a| a.session.view().static_view.is_some()));
        app.editor = RoadEditor::default();
        assert_eq!(app.workspace(), Workspace::Observe);
        app.apply_data_list_click(Some(Target::Road(2)));
        app.switch_workspace(Workspace::Edit);
        assert_eq!(app.editor.selected_edge(), Some(2));
        assert!(app.editor.visible && !app.results.visible);
        app.editor.change_lane_num(2, 1).unwrap();
        assert!(app.editor.dirty());
        app.switch_workspace(Workspace::Analyze);
        assert!(!app.editor.visible && app.results.visible);
        assert_eq!(app.results.cycle_road_no(), Some(2));
        assert!(app.editor.dirty() && app.editor.can_undo());
        app.results.cycle_road = "999".into();
        assert!(!app.locate_cycle_road());
        assert_eq!(app.session.selection().target(), Some(&Target::Road(2)));
        app.results.cycle_road = "1".into();
        assert!(app.locate_cycle_road());
        assert_eq!(app.session.selection().target(), Some(&Target::Road(1)));
        app.auto_fit = false;
        app.focus_pending = false;
        app.select_target(Some(Target::Road(2)), false);
        assert_eq!(app.results.cycle_road_no(), Some(2));
        assert!(!app.focus_pending);
        app.switch_workspace(Workspace::Edit);
        assert!(app.editor.undo());
        app.switch_workspace(Workspace::Observe);
        assert!(!app.results.visible && !app.editor.visible);
        assert_eq!(app.session.selection().target(), Some(&Target::Road(2)));
    }

    #[test]
    fn bottom_tabs_default_events_and_objects_tab_selects_from_data_list() {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "liikesim_gui_data_list_{}_{}.xml",
            std::process::id(),
            id
        ));
        std::fs::write(&path, MINIMAL_XML).expect("写临时路网");
        let ctx = eframe::egui::Context::default();
        let mut app = GuiApp::new_headless(&ctx, path.clone(), 0.1);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| a
                .session
                .view()
                .static_view
                .is_some()),
            "初始路网加载超时"
        );
        assert_eq!(app.bottom_tab, BottomTab::Events, "底部页签默认事件");
        // 两个页签都能 headless 渲染（事件 / 路网对象）。
        let _ = crate::run_ui_headless(&ctx, eframe::egui::RawInput::default(), |ui| {
            app.bench_frame(ui);
        });
        app.bottom_tab = BottomTab::Objects;
        let _ = crate::run_ui_headless(&ctx, eframe::egui::RawInput::default(), |ui| {
            app.bench_frame(ui);
        });
        let rows = crate::data_list::data_rows(app.session.view().static_view.as_deref(), None);
        assert!(
            rows.iter().any(|r| r.section == "路段" && r.target == Some(Target::Road(1))),
            "路网对象页签应列出路段行: {rows:?}"
        );
        // 点击结果写入选中态；None 不改选中。
        app.apply_data_list_click(Some(Target::Road(1)));
        assert_eq!(app.session.selection().target(), Some(&Target::Road(1)));
        app.apply_data_list_click(None);
        assert_eq!(
            app.session.selection().target(),
            Some(&Target::Road(1)),
            "None 点击不改选中"
        );
        drop(app);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn results_auto_refresh_on_panel_open_and_on_end_time() {
        // 极小 end_time 路网（carInput endTime=0.1 ⇒ 1 步到达结束）。
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "liikesim_gui_auto_refresh_{}_{}.xml",
            std::process::id(),
            id
        ));
        let xml = r#"<root>
  <routes><route roadNo="1" laneNum="1" length="100.0" width="3.5" geom="[0,0,0;100,0,0]"/></routes>
  <lanes><lane laneNo="1" roadsegId="1" speed="30.0" width="3.5"/></lanes>
  <carInputs><carInput cino="1" ciName="c" roadNo="1" nodeId="1" startTime="0" endTime="0.1" volume="1" bigCarRatio="0%" midCarRatio="0%" smallCarRatio="100%"/></carInputs>
</root>"#;
        std::fs::write(&path, xml).expect("写临时路网");
        let ctx = eframe::egui::Context::default();
        let mut app = GuiApp::new_headless(&ctx, path.clone(), 0.1);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| a
                .session
                .view()
                .static_view
                .is_some()),
            "初始路网加载超时"
        );
        assert!(!app.results.visible);
        // 进入分析时发 RefreshResults ⇒ 快照到达（删除该 send 会超时失败）。
        app.switch_workspace(Workspace::Analyze);
        assert!(app.results.visible);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| a
                .results
                .snapshot
                .is_some()),
            "打开面板应自动请求结果快照"
        );
        // 播放到 end_time：drain_events 检测未结束→已结束且面板可见 ⇒ 自动刷新（删除该 send 会超时失败）。
        app.results.snapshot = None;
        let _ = app.handle.send(SimCommand::Play);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| a
                .session
                .view()
                .status
                .is_some_and(|s| s.finished)),
            "未到达 end_time"
        );
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| a
                .results
                .snapshot
                .is_some()),
            "到达 end_time 应自动刷新结果"
        );
        // 关闭面板不再发刷新：清空快照后短等不应再有新快照。
        app.switch_workspace(Workspace::Observe);
        assert!(!app.results.visible);
        app.results.snapshot = None;
        let deadline = Instant::now() + Duration::from_millis(200);
        while Instant::now() < deadline {
            app.drain_events();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(app.results.snapshot.is_none(), "关闭面板不触发刷新");
        drop(app);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn cycle_export_receipt_persists_until_epoch_change() {
        let path = temp_network("cycle_receipt", MINIMAL_XML);
        let ctx = Context::default();
        let mut app = GuiApp::new_headless(&ctx, path.clone(), 0.1);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| a
                .session
                .view()
                .static_view
                .is_some()),
            "初始路网加载超时"
        );
        let epoch = app.session.epoch();
        app.results.last_cycle_export = Some("周期 CSV 回执".to_string());
        // 同 epoch 下连续 drain：回执保留（旧实现每 drain 都清一次，回执只活一帧）。
        for _ in 0..5 {
            app.drain_events();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            app.results.last_cycle_export.as_deref(),
            Some("周期 CSV 回执"),
            "同 epoch 连续 drain 不得清掉周期导出回执"
        );
        // epoch 前进（Reset）才清。
        app.reset_simulation();
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| a.session.epoch() > epoch),
            "Reset 后 epoch 未前进"
        );
        assert!(app.results.last_cycle_export.is_none(), "epoch 转换清周期导出回执");
        drop(app);
        let _ = std::fs::remove_file(&path);
    }

    fn snapshot(epoch: u64, sim_time: f64) -> ResultSnapshot {
        ResultSnapshot {
            epoch,
            seq: 1,
            sim_time,
            detectors: vec![DetectorSnapshot {
                id: 5,
                road_no: 1,
                lane_no: 1,
                sample: Some(DetectorSample {
                    sim_time,
                    count: 1,
                    avg_speed: Some(5.0),
                    interval: 1,
                }),
                error: None,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn stale_epoch_panel_payloads_are_dropped_without_touching_current_state() {
        let mut controls = ControlPanel::default();
        let mut results = ResultsPanel::default();
        let op = controls.request_set_phase();
        // 当前 epoch = 2 已有日志 / 快照 / 检测器历史 / CSV 回执 / 周期回执。
        controls.push_result(2, &op, true, "当前日志");
        results.push_snapshot(&snapshot(2, 1.0));
        results.set_export_result(2, "当前导出", &["a.csv".to_string()], &[]);
        results.last_cycle_export = Some("当前周期回执".to_string());

        let stale_control = WorkerEvent::ControlResult {
            epoch: 1,
            seq: 1,
            op: op.clone(),
            ok: false,
            message: "过时控制结果".to_string(),
            refresh: None,
        };
        let stale_export = WorkerEvent::ExportResult {
            epoch: 1,
            seq: 1,
            message: "过时导出".to_string(),
            files: vec!["b.csv".to_string()],
            failures: vec!["过时失败".to_string()],
        };
        for event in [
            stale_control,
            WorkerEvent::ResultSnapshot(snapshot(1, 9.0)),
            stale_export,
        ] {
            route_event_to_panels(&event, |epoch| epoch == 2, &mut controls, &mut results);
        }

        // 当前 epoch 的面板状态原样保留。
        assert_eq!(controls.log.len(), 1);
        assert_eq!(controls.log[0].message, "当前日志");
        assert_eq!(controls.log[0].epoch, 2);
        let snap = results.snapshot.as_ref().expect("当前快照保留");
        assert_eq!((snap.epoch, snap.sim_time), (2, 1.0));
        assert_eq!(results.history.len_for(5), 1, "旧快照不误清检测器历史");
        assert_eq!(results.history.samples(5)[0].sim_time, 1.0);
        let (epoch, text) = results.last_export.as_ref().expect("当前 CSV 回执保留");
        assert_eq!(*epoch, 2);
        assert!(text.contains("当前导出"), "{text}");
        assert_eq!(results.last_cycle_export.as_deref(), Some("当前周期回执"));
    }

    #[test]
    fn same_epoch_panel_payloads_are_forwarded() {
        let mut controls = ControlPanel::default();
        let mut results = ResultsPanel::default();
        let op = controls.request_set_phase();
        let control = WorkerEvent::ControlResult {
            epoch: 3,
            seq: 7,
            op: op.clone(),
            ok: true,
            message: "设置信号灯相位成功".to_string(),
            refresh: None,
        };
        route_event_to_panels(&control, |epoch| epoch == 3, &mut controls, &mut results);
        assert_eq!(controls.log.len(), 1);
        assert_eq!(controls.log[0].message, "设置信号灯相位成功");
        assert_eq!(controls.log[0].epoch, 3, "ControlLogEntry.epoch 记录载荷 epoch");
        assert_eq!(controls.log[0].label, op.label());
        assert!(controls.log[0].ok);

        let snap_event = WorkerEvent::ResultSnapshot(snapshot(3, 2.5));
        route_event_to_panels(&snap_event, |epoch| epoch == 3, &mut controls, &mut results);
        let snap = results.snapshot.as_ref().expect("同 epoch 快照写入");
        assert_eq!((snap.epoch, snap.sim_time), (3, 2.5));
        assert_eq!(results.history.len_for(5), 1);

        let export = WorkerEvent::ExportResult {
            epoch: 3,
            seq: 7,
            message: "显示仿真结果成功".to_string(),
            files: vec!["x.csv".to_string()],
            failures: vec!["写轨迹结果文件失败：模拟".to_string()],
        };
        route_event_to_panels(&export, |epoch| epoch == 3, &mut controls, &mut results);
        let (epoch, text) = results.last_export.as_ref().expect("同 epoch 导出回执写入");
        assert_eq!(*epoch, 3);
        assert!(text.contains("新增 1 个文件"), "{text}");
        assert!(text.contains("失败 1 项") && text.contains("写轨迹结果文件失败"), "{text}");

        // 不相关事件不触碰面板。
        let error = WorkerEvent::Error("x".to_string());
        route_event_to_panels(&error, |epoch| epoch == 3, &mut controls, &mut results);
        assert_eq!(controls.log.len(), 1);
        assert_eq!(results.history.len_for(5), 1);
    }

    fn fake_frame(
        epoch: u64,
        seq: u64,
        sim_time: f64,
        departed: &str,
        nmv: Vec<NmvView>,
    ) -> FrameEnvelope {
        let view = FrameView {
            schema_version: VIEW_SCHEMA_VERSION,
            seq,
            sim_time,
            vehicles: vec![VehicleFrame {
                id: "fake-veh".to_string(),
                x: 1.0,
                y: 2.0,
                heading: 0.0,
                speed: 3.0,
                accel: 0.0,
                length: 4.0,
                width: 2.0,
                type_id: 1,
                edge: 1,
                lane: 1,
                pos: 0.0,
                conn: None,
            }],
            events: FrameEvents {
                departed: if departed.is_empty() {
                    Vec::new()
                } else {
                    vec![departed.to_string()]
                },
                arrived: Vec::new(),
            },
            signals: Vec::<SignalStateView>::new(),
            lane_overlays: Vec::new(),
            rsu: None,
            obstacles: Vec::new(),
            people: Vec::new(),
            detectors: Vec::new(),
            nmv,
        };
        FrameEnvelope {
            epoch,
            build_us: 0,
            state: WorkerState {
                epoch,
                seq,
                playing: false,
                speed: 1.0,
                sim_time,
                vehicle_count: 1,
                dt: 0.1,
                end_time: 100.0,
                finished: false,
            },
            view: Arc::new(view),
        }
    }

    #[test]
    fn app_epoch_bump_clears_every_derived_state() {
        let path = temp_network("epoch_clear", MINIMAL_XML);
        let ctx = Context::default();
        let mut app = GuiApp::new_headless(&ctx, path.clone(), 0.1);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| a
                .session
                .view()
                .static_view
                .is_some()),
            "初始路网加载超时"
        );
        let epoch = app.session.epoch();
        let next_seq = app.session.view().last_seq.map_or(0, |s| s + 1);
        let fake = fake_frame(
            epoch,
            next_seq,
            7.0,
            "fake-departed",
            vec![NmvView {
                id: 9,
                x: 1.0,
                y: 2.0,
                angle: 0.0,
                speed: 1.0,
                type_id: 1,
                external_controlled: false,
            }],
        );
        assert!(
            app.session.apply_event(WorkerEvent::Frame(fake)).is_some(),
            "伪造帧应被接受"
        );
        app.select_target(Some(Target::Road(1)), false);
        let op = app.controls.request_set_phase();
        app.controls.push_result(epoch, &op, true, "旧 epoch 日志");
        app.results.push_snapshot(&snapshot(epoch, 1.0));
        app.results.set_export_result(epoch, "旧 epoch 导出", &["a.csv".to_string()], &[]);
        app.results.last_cycle_export = Some("旧周期回执".to_string());
        // 预置非空自检。
        assert!(!app.session.events().is_empty());
        assert!(app
            .session
            .history()
            .points()
            .any(|p| (p.sim_time - 7.0).abs() < 1e-9));
        assert_eq!(app.session.nmv_trails().len(), 1);
        assert!(app.session.selection().target().is_some());
        assert_eq!(app.controls.log.len(), 1);
        assert!(app.results.snapshot.is_some());
        assert_eq!(app.results.history.len_for(5), 1);
        assert!(app.results.last_export.is_some());
        assert!(app.results.last_cycle_export.is_some());

        app.reset_simulation();
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| {
                a.session.epoch() > epoch && !a.session.history().is_empty()
            }),
            "Reset 后 epoch 未前进或新 epoch 帧未到"
        );
        assert_eq!(app.session.epoch(), epoch + 1);
        assert!(app.controls.log.is_empty(), "控制日志清空");
        assert!(app.results.snapshot.is_none(), "结果快照清空");
        assert_eq!(app.results.history.len_for(5), 0, "检测器历史清空");
        assert!(app.results.last_export.is_none(), "CSV 导出回执清空");
        assert!(app.results.last_cycle_export.is_none(), "周期导出回执清空");
        assert!(app.session.selection().target().is_none(), "选中态清空");
        assert!(app.session.events().is_empty(), "事件日志无旧 epoch 残留");
        let points: Vec<_> = app.session.history().points().cloned().collect();
        assert_eq!(points.len(), 1, "曲线只剩新 epoch 帧");
        assert_eq!(points[0].sim_time, 0.0, "旧伪造帧 (7.0) 不残留");
        assert!(app.session.nmv_trails().is_empty(), "NMV 轨迹清空");
        assert!(!app.session.interp().has_previous(), "插值器复位无前帧");
        assert!(app.session.view().static_view.is_some(), "静态视图仍可用");
        drop(app);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn drain_events_resets_in_place_between_epoch_bump_and_payload() {
        let path = temp_network("drain_order", MINIMAL_XML);
        let ctx = Context::default();
        let mut app = GuiApp::new_headless(&ctx, path.clone(), 0.1);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| a
                .session
                .view()
                .static_view
                .is_some()),
            "初始路网加载超时"
        );
        let static_view = app
            .session
            .view()
            .static_view
            .clone()
            .expect("静态视图已到达");
        let op = app.controls.request_set_phase();
        let epoch = app.session.epoch();

        // (1) 同一 drain：Static(新 epoch) 紧跟同 epoch 的 ControlResult。
        // 复位须发生在两条事件之间且 drain 末尾不再清：旧日志清掉、新日志保留。
        app.controls.push_result(epoch, &op, true, "旧日志");
        app.injected_events = Some(
            vec![
                WorkerEvent::Static {
                    epoch: epoch + 1,
                    view: static_view.clone(),
                    origin: StaticOrigin::Reset,
                },
                WorkerEvent::ControlResult {
                    epoch: epoch + 1,
                    seq: 0,
                    op: op.clone(),
                    ok: true,
                    message: "新日志".to_string(),
                    refresh: None,
                },
            ]
            .into(),
        );
        app.drain_events();
        assert_eq!(app.session.epoch(), epoch + 1);
        let messages: Vec<_> = app
            .controls
            .log
            .iter()
            .map(|entry| entry.message.as_str())
            .collect();
        assert_eq!(messages, ["新日志"], "新 epoch 载荷存活且旧日志已清");
        assert_eq!(app.controls.log[0].epoch, epoch + 1);

        // (2) 同一 drain：ControlResult(当前 epoch) 紧跟 Static(新 epoch)。
        // 该载荷到达时属于当前 epoch，但随后 epoch 前进 ⇒ 就地复位把它清掉、不残留。
        let current = app.session.epoch();
        app.controls.push_result(current, &op, true, "本 epoch 日志");
        app.injected_events = Some(
            vec![
                WorkerEvent::ControlResult {
                    epoch: current,
                    seq: 0,
                    op: op.clone(),
                    ok: true,
                    message: "将被清掉的日志".to_string(),
                    refresh: None,
                },
                WorkerEvent::Static {
                    epoch: current + 1,
                    view: static_view.clone(),
                    origin: StaticOrigin::Reset,
                },
            ]
            .into(),
        );
        app.drain_events();
        assert_eq!(app.session.epoch(), current + 1);
        assert!(
            app.controls.log.is_empty(),
            "同 drain 后续 epoch 前进清掉先前载荷"
        );

        // (3) 同一 drain：Static(新 epoch) 后跟旧 epoch 的 ControlResult。
        // 载荷在 epoch 前进后到达 ⇒ 守卫（`session.accepts_epoch`）直接丢弃、不触碰面板。
        let current = app.session.epoch();
        app.injected_events = Some(
            vec![
                WorkerEvent::Static {
                    epoch: current + 1,
                    view: static_view,
                    origin: StaticOrigin::Reset,
                },
                WorkerEvent::ControlResult {
                    epoch: current,
                    seq: 0,
                    op: op.clone(),
                    ok: true,
                    message: "过时日志".to_string(),
                    refresh: None,
                },
            ]
            .into(),
        );
        app.drain_events();
        assert_eq!(app.session.epoch(), current + 1);
        assert!(
            app.controls.log.is_empty(),
            "过时 epoch 载荷在 epoch 前进后到达应被守卫丢弃"
        );
        drop(app);
        let _ = std::fs::remove_file(&path);
    }
}
