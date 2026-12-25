//! eframe 应用壳：播放控制 + 只读地图/车辆画布 + 状态栏。
//!
//! 应用层只持有 [`WorkerHandle`] 与只读视图（`Arc<StaticView>` / `FrameEnvelope`），
//! **没有任何 `Simulator` 引用或锁**；worker 线程独占仿真，通过 `std::sync::mpsc` 通信。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Sense,
};

use liikesim_rs::sim::view::StaticView;

use crate::camera::Camera;
use crate::control::RuntimeOp;
use crate::controller::{
    DEFAULT_SPEED, FrameEnvelope, SimCommand, WorkerEvent, WorkerHandle, WorkerState,
};
use crate::control_panel::{self, ControlContext, ControlPanel};
use crate::events::{self, EventLog};
use crate::experiment::ExperimentPanel;
use crate::fonts;
use crate::data_list::BottomTab;
use crate::inspect::{self, InspectorReport, Selection, Target};
use crate::interp::{self, FrameInterpolator};
use crate::net_picker::{self, NetworkPicker, PickerAction};
use crate::netfile::{self, CipherDialog};
use crate::prefs::Prefs;
use crate::plot::{self, SeriesHistory};
use crate::render::{self, DrawStats};
use crate::results_panel::{self, ResultsAction, ResultsPanel};
use crate::road_editor::{
    self, EditorCloseIntent, EditorCloseOutcome, RoadEditor, RoadEditorAction,
};
use crate::signals;
use crate::smoke::{SmokeConfig, SmokeTracker};

/// 可选的速度倍率按钮。
pub const SPEED_CHOICES: [f64; 9] = [0.5, 1.0, 2.0, 4.0, 8.0, 10.0, 20.0, 30.0, 60.0];

/// 只读视图缓冲与事件过滤（纯逻辑，可无窗口单测）。
///
/// 语义：
/// - `Static { epoch }`：仅接受 `epoch >= 当前 epoch`；新 epoch 清空 `last_seq` 并要求重适配相机。
/// - `Frame`：`epoch < 当前 epoch` 的延迟帧直接丢弃；同 epoch 只接受 `seq` 严格递增的帧；
///   `epoch > 当前 epoch`（先于 Static 到达）也接受并推进 epoch。
/// - `Status`：仅接受当前 epoch。
#[derive(Default)]
pub struct ViewState {
    /// 当前静态视图。
    pub static_view: Option<Arc<StaticView>>,
    /// 当前帧。
    pub frame: Option<FrameEnvelope>,
    /// 当前状态（来自帧或 Status 事件）。
    pub status: Option<WorkerState>,
    /// 错误信息（加载失败等）。
    pub error: Option<String>,
    /// 当前接受的复位代数。
    pub epoch: u64,
    /// 当前 epoch 最后接受的 seq。
    pub last_seq: Option<u64>,
    static_changed: bool,
}

impl ViewState {
    /// 应用一个 worker 事件；**被接受的帧**返回 `Some(FrameEnvelope)`（供事件日志 / 曲线 /
    /// 帧间平滑按接受序消费——高倍速下一轮 drain 可收到多帧，不能只看最后一个）。
    pub fn apply_event(&mut self, event: WorkerEvent) -> Option<FrameEnvelope> {
        match event {
            WorkerEvent::Static { epoch, view } => {
                if epoch < self.epoch {
                    return None;
                }
                if epoch > self.epoch {
                    self.epoch = epoch;
                    self.last_seq = None;
                }
                self.static_view = Some(view);
                self.static_changed = true;
                None
            }
            WorkerEvent::Frame(frame) => {
                if frame.epoch < self.epoch {
                    return None;
                }
                if frame.epoch > self.epoch {
                    self.epoch = frame.epoch;
                    self.last_seq = None;
                }
                if let Some(last) = self.last_seq {
                    if frame.state.seq <= last {
                        return None;
                    }
                }
                self.last_seq = Some(frame.state.seq);
                self.status = Some(frame.state);
                let accepted = frame.clone();
                self.frame = Some(frame);
                Some(accepted)
            }
            WorkerEvent::Status(state) => {
                if state.epoch == self.epoch {
                    self.status = Some(state);
                }
                None
            }
            WorkerEvent::Error(message) => {
                self.error = Some(message);
                None
            }
            WorkerEvent::ControlResult {
                epoch,
                seq,
                refresh,
                ..
            } => {
                // 控制结果不是「推进帧」：不计入事件日志/曲线/插值，只允许同 epoch、同 seq 的
                // 重投影刷新当前显示（暂停态控制后立即可见）；其他情况忽略。
                if let Some(frame) = refresh {
                    let same_epoch = epoch == self.epoch && frame.epoch == self.epoch;
                    let same_seq = self.last_seq.is_none_or(|last| last == seq)
                        && frame.state.seq == seq;
                    if same_epoch && same_seq {
                        self.status = Some(frame.state);
                        self.frame = Some(frame);
                    }
                }
                None
            }
            WorkerEvent::ExportResult { .. } => None,
            WorkerEvent::ResultSnapshot(_) => None,
        }
    }

    /// 取走「静态视图已更新、需要重新适配相机」标记。
    pub fn take_static_changed(&mut self) -> bool {
        let changed = self.static_changed;
        self.static_changed = false;
        changed
    }
}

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

/// 单次 `LoadNetwork` 的 UI 侧握手状态：发出请求时登记目标路径，新 `Static` 到达确认成功，
/// `Error` / 取消 / 复位负责清理。`GuiApp` 不直接改写待定路径。
#[derive(Debug, Default, PartialEq, Eq)]
struct LoadTransaction {
    pending: Option<PathBuf>,
}

impl LoadTransaction {
    /// 发起一次加载：登记等待 `Static` 确认的路径（覆盖尚未确认的旧请求）。
    fn begin(&mut self, path: PathBuf) {
        self.pending = Some(path);
    }

    /// 当前等待确认的路径（测试用）。
    #[cfg(test)]
    fn pending_path(&self) -> Option<&std::path::Path> {
        self.pending.as_deref()
    }

    /// 新 `Static` 到达：取走待确认路径；无待定请求时返回 `None`。
    fn confirm_on_static(&mut self) -> Option<PathBuf> {
        self.pending.take()
    }

    /// worker 报错：失败请求不再等待确认。
    fn fail(&mut self) {
        self.pending = None;
    }

    /// 用户取消/复位：放弃等待确认（不改变 worker 已收到的命令）。
    fn cancel(&mut self) {
        self.pending = None;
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
    view: ViewState,
    camera: Camera,
    /// 全图时跟随画布尺寸。用户平移、缩放或定位后保留其视角。
    auto_fit: bool,
    focus_pending: bool,
    fps: FpsCounter,
    draw_stats: DrawStats,
    /// 当前选中车辆（点击画布拾取；epoch 变化时清除）。
    /// 当前选中对象（`inspect::Target`；车辆高亮用 `selected()`）。
    selection: Selection,
    /// 叠加层开关（顶栏「图层/标注」；默认叠加层开、编号标注关、比例尺 50 m）。
    layers: render::LayerOptions,
    /// 最近一帧叠加层绘制计数（诊断用）。
    overlay_stats: render::OverlayStats,
    /// 正在拖拽的路段几何控制点下标（画布几何编辑模式）。
    geo_drag: Option<usize>,
    /// 正在拖拽的车辆路径标记（画布标记编辑模式）。
    car_route_drag: Option<road_editor::CarRouteMarkerRef>,
    /// 正在拖拽的节点（节点号, 上一次世界坐标）。
    node_drag: Option<(i32, [f64; 2])>,
    /// 节点框选拖拽起点/终点（屏幕坐标；Shift+拖拽）。
    node_box: Option<(egui::Pos2, egui::Pos2)>,
    /// 框选高亮的节点号（按升序；只读选择，不联动移动/删除）。
    node_box_selected: Vec<i32>,
    /// 当前节点拖拽是否批量移动 `node_box_selected` 中的全部节点。
    node_batch_drag: bool,
    /// NMV 最近位置轨迹（按 id，最多 `NMV_TRAIL_LEN` 点；epoch 变化清空）。
    nmv_trails: std::collections::HashMap<i32, Vec<[f64; 2]>>,
    /// 进出场事件日志（按接受帧累积；epoch 变化清空）。
    events: EventLog,
    /// 底部面板当前页签（事件 / 路网对象）。
    bottom_tab: BottomTab,
    /// 帧间平滑状态（最近两帧 + 到达时刻）。
    interp: FrameInterpolator,
    /// 实时曲线系列历史（按接受帧采样；epoch 变化清空）。
    history: SeriesHistory,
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
    /// 路网编辑面板（左侧停靠；路由/车道/NMV/车辆输入/采集点/信号配时 + 保存/另存为）。
    editor: RoadEditor,
    /// 加密/解密路网文件对话框状态。
    cipher: CipherDialog,
    /// 最近打开/最近编辑持久化快照（与当前列表不一致时防抖写盘）。
    prefs_saved: Prefs,
    /// 偏好列表首次发现变化的时间（用于防抖写盘）。
    prefs_dirty_since: Option<f64>,
    /// 偏好写盘失败等提示（不阻塞界面）。
    prefs_note: Option<String>,
    /// G0-3 可复现窗口冒烟跟踪器（`--smoke-seconds` 时启用）。
    smoke: Option<SmokeTracker>,
    /// 本次冒烟已接受的仿真帧数。
    smoke_accepted_frames: u64,
    /// 用户已确认退出（允许窗口关闭请求通过）。
    allow_close: bool,
}

/// 几何拖拽吸附容差（世界米）：屏幕 12 px 换算；相机 scale 非有限或 ≤0 时为 0（不吸附）。
pub fn geometry_snap_tolerance(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        12.0 / scale
    } else {
        0.0
    }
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
            view: ViewState::default(),
            camera: Camera::default(),
            auto_fit: true,
            focus_pending: false,
            fps: FpsCounter::default(),
            draw_stats: DrawStats::default(),
            selection: Selection::default(),
            layers: render::LayerOptions::default(),
            overlay_stats: render::OverlayStats::default(),
            geo_drag: None,
            car_route_drag: None,
            node_drag: None,
            node_box: None,
            node_box_selected: Vec::new(),
            node_batch_drag: false,
            nmv_trails: std::collections::HashMap::new(),
            events: EventLog::default(),
            bottom_tab: BottomTab::default(),
            interp: FrameInterpolator::default(),
            history: SeriesHistory::default(),
            net_path,
            picker,
            load_tx: LoadTransaction::default(),
            controls: ControlPanel::default(),
            results: ResultsPanel::default(),
            experiment: ExperimentPanel::default(),
            editor,
            cipher: CipherDialog::default(),
            prefs_saved: loaded_prefs,
            prefs_dirty_since: None,
            prefs_note: None,
            smoke: smoke.map(SmokeTracker::new),
            smoke_accepted_frames: 0,
            allow_close: false,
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
        self.selection.selected()
    }

    /// 当前只读视图（诊断用）。
    pub fn view_state(&self) -> &ViewState {
        &self.view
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
    fn request_load(&mut self, path: PathBuf) {
        self.load_tx.begin(path.clone());
        let _ = self.handle.send(SimCommand::LoadNetwork(path));
    }

    /// 文件选择器确认加载：清旧错误后发起加载。
    fn request_picker_load(&mut self, path: PathBuf) {
        self.picker.last_error = None;
        self.request_load(path);
    }

    /// 新 `Static` 到达时定案：若有待确认加载则切换当前路径并关闭选择器。
    fn complete_pending_load(&mut self) -> bool {
        let Some(path) = self.load_tx.confirm_on_static() else {
            return false;
        };
        self.net_path = path.clone();
        self.picker.record_loaded(&path);
        self.picker.last_error = None;
        self.picker.close();
        true
    }

    /// 加载失败：错误进选择器对话框，并取消待确认切换。
    fn fail_pending_load(&mut self, message: String) {
        self.load_tx.fail();
        self.picker.report_error(message);
    }

    /// 用户取消：只清理 UI 侧待确认状态（不向 worker 回滚已发出的命令）。
    fn abort_pending_load(&mut self) {
        self.load_tx.cancel();
    }

    /// 复位仿真：放弃待确认加载，再向 worker 发 `Reset`。
    fn reset_simulation(&mut self) {
        self.load_tx.cancel();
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
        if self.geo_drag.take().is_some() {
            self.editor.end_geometry_drag();
        }
        if self.car_route_drag.take().is_some() {
            self.editor.end_car_route_marker_drag();
        }
        if self.node_drag.take().is_some() {
            self.editor.end_node_drag();
        }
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
        let Some(&Target::Road(edge)) = self.selection.target() else { return };
        if self.editor.visible && self.editor.edits_net(&self.net_path) {
            self.editor.select_edge(edge);
        }
        if self.results.visible && self.results.cycle_road_no() != Some(edge) {
            self.results.cycle_road = edge.to_string();
            self.results.cycle_lane.clear();
        }
    }

    fn select_target(&mut self, target: Option<Target>, focus: bool) {
        self.selection.select(target);
        self.focus_pending = focus;
        self.link_selected_road();
    }

    fn anchor(&self, target: &Target) -> Option<[f64; 2]> {
        inspect::target_anchor(
            target,
            self.view.static_view.as_deref(),
            self.view.frame.as_ref().map(|f| f.view.as_ref()),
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
        let was_finished = self.view.status.is_some_and(|s| s.finished);
        let was_playing = self.view.status.is_some_and(|s| s.playing);
        let was_epoch = self.view.epoch;
        let mut accepted = Vec::new();
        while let Ok(event) = self.handle.try_recv() {
            match &event {
                WorkerEvent::Error(message) => {
                    // 加载失败（含 LoadNetwork 原子回滚）：错误进对话框，取消待确认的切换。
                    self.fail_pending_load(message.clone());
                }
                WorkerEvent::ControlResult {
                    epoch,
                    op,
                    ok,
                    message,
                    ..
                } => {
                    self.controls.push_result(*epoch, op, *ok, message.clone());
                }
                WorkerEvent::ResultSnapshot(snapshot) => {
                    self.results.push_snapshot(snapshot);
                }
                WorkerEvent::ExportResult {
                    epoch,
                    message,
                    files,
                    ..
                } => {
                    self.results.set_export_result(*epoch, message, files);
                }
                _ => {}
            }
            if let Some(frame) = self.view.apply_event(event) {
                accepted.push(frame);
            }
        }
        for frame in &accepted {
            self.events.push_frame(frame.epoch, &frame.view);
            self.history.push_frame(frame.epoch, &frame.view);
            for agent in &frame.view.nmv {
                if !(agent.x.is_finite() && agent.y.is_finite()) {
                    continue;
                }
                let trail = self.nmv_trails.entry(agent.id).or_default();
                trail.push([agent.x, agent.y]);
                if trail.len() > 40 {
                    trail.remove(0);
                }
            }
            self.interp.on_frame(frame, Instant::now());
        }
        if was_epoch != self.view.epoch {
            self.nmv_trails.clear();
        }
        self.smoke_accepted_frames = self
            .smoke_accepted_frames
            .saturating_add(accepted.len() as u64);
        self.events.sync_epoch(self.view.epoch);
        self.history.sync_epoch(self.view.epoch);
        self.controls.sync_epoch(self.view.epoch);
        self.results.sync_epoch(self.view.epoch);
        // Reset / 新 epoch：旧选中态属于旧仿真，清除。
        self.selection.sync_epoch(self.view.epoch);
        if self.selection.target().is_none() {
            self.focus_pending = false;
        }
        // 到达 end_time 或播放→暂停且结果面板打开：自动请求一次结果快照（不推进仿真/不改 seq）。
        let now_playing = self.view.status.is_some_and(|s| s.playing);
        if should_auto_refresh_results(
            was_finished,
            self.view.status.is_some_and(|s| s.finished),
            self.results.visible,
        ) || should_auto_refresh_on_pause(
            was_playing,
            now_playing,
            self.results.visible,
            was_epoch == self.view.epoch,
        ) {
            let _ = self.handle.send(SimCommand::RefreshResults);
        }
        if self.view.take_static_changed() {
            self.auto_fit = true;
            // 新 epoch 的 Static 到达 = LoadNetwork 成功：更新当前路径、记最近、关闭对话框。
            if self.complete_pending_load() {
                self.results.cycle_road.clear();
                self.results.cycle_lane.clear();
            }
        }
    }

    /// 无窗口跑一帧完整 UI：tick fps、吸收 worker 事件、然后布局全部面板（`--bench` 用）。
    pub fn bench_frame(&mut self, ui: &mut egui::Ui) {
        self.fps.tick();
        self.drain_events();
        self.ui_content(ui);
    }

    /// 当前选中对象的检查器报告（无选中或目标已不存在时为 `None`）。
    fn inspector_report(&self) -> Option<InspectorReport> {
        let target = self.selection.target()?;
        inspect::inspector_report(
            target,
            self.view.static_view.as_deref(),
            self.view.frame.as_ref().map(|f| f.view.as_ref()),
        )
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
            let playing = self.view.status.map(|s| s.playing).unwrap_or(false);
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
            let speed = self.view.status.map(|s| s.speed).unwrap_or(DEFAULT_SPEED);
            for choice in SPEED_CHOICES {
                let selected = (speed - choice).abs() < 1e-6;
                if ui.selectable_label(selected, format!("{choice}x")).clicked() {
                    let _ = self.handle.send(SimCommand::SetSpeed(choice));
                }
            }
            if let Some(state) = self.view.status {
                if state.finished {
                    ui.separator();
                    ui.label("已到达 end_time（复位后可继续）");
                }
            }
            if let Some(err) = &self.view.error {
                ui.separator();
                ui.colored_label(Color32::from_rgb(255, 110, 110), err);
            }
        });
    }

    fn status_ui(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let state = self.view.status;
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
            match &self.view.frame {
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
            let schema = self
                .view
                .static_view
                .as_ref()
                .map(|v| v.schema_version)
                .or_else(|| self.view.frame.as_ref().map(|f| f.view.schema_version));
            ui.label(match schema {
                Some(v) => format!("schema v{v}"),
                None => "schema —".to_string(),
            });
            ui.separator();
            ui.label(format!("epoch {}", self.view.epoch));
            if let Some(note) = &self.prefs_note {
                ui.separator();
                ui.colored_label(Color32::from_rgb(255, 160, 80), note);
            }
        });
    }

    /// 画布点击分支（与 egui `Response` 解耦，便于单测）：双击 = 适配视图 + 画布选线复位起点态；
    /// 右键 = 画布选线拾取。返回 `true` 表示本次点击已被处理（调用方不再做车辆选中）。
    fn canvas_click_action(
        &mut self,
        double_clicked: bool,
        secondary_clicked: bool,
        pointer: Option<egui::Pos2>,
        rect: egui::Rect,
    ) -> bool {
        if double_clicked {
            self.auto_fit = true;
            if self.editor.visible && self.editor.car_route_picking_enabled() {
                self.editor.reset_car_route_pick_start();
            }
            if let Some(static_view) = &self.view.static_view {
                self.camera.fit(&static_view.bounds, rect, 24.0);
            }
            true
        } else if secondary_clicked {
            if let Some(pointer) = pointer {
                self.canvas_car_route_click(pointer, rect);
            }
            true
        } else {
            false
        }
    }

    /// 画布右键：准入与优先级由 [`road_editor::RoadEditor::canvas_right_click`] 单点判定
    /// （TD-249），本函数只执行拾取与写入。
    ///
    /// 画布几何来自仿真视图 `view.static_view`，写入目标却是编辑器模型；两者必须是同一路网文件，
    /// 否则按同号路段写入会静默得到错误里程（F2/A1）——不同源时拒绝并提示。
    fn canvas_car_route_click(&mut self, pointer: egui::Pos2, rect: egui::Rect) {
        use road_editor::CanvasRightClick;
        let mode = self.editor.canvas_right_click();
        if mode == CanvasRightClick::None {
            return;
        }
        if !self.editor.edits_net(&self.net_path) {
            self.editor.error = Some(
                match mode {
                    CanvasRightClick::PickCarRoute => {
                        "编辑中的路网与当前查看路网不同，无法画布选线；请先保存/另存为并重新载入"
                    }
                    _ => "编辑中的路网与当前查看路网不同，无法画布交互；请先保存/另存为并重新载入",
                }
                .into(),
            );
            return;
        }
        match mode {
            CanvasRightClick::PickCarRoute => {
                let picked = self.view.static_view.as_ref().and_then(|view| {
                    road_editor::pick_road_location(&self.camera, rect, view, pointer, 12.0)
                });
                match picked {
                    Some((road_no, location)) => {
                        let _ = self.editor.canvas_pick_car_route(road_no, location);
                    }
                    None => self.editor.canvas_pick_miss(),
                }
            }
            CanvasRightClick::RemoveMarker | CanvasRightClick::RemoveMarkerThenAddRsu => {
                let picked = match (&self.view.static_view, self.editor.canvas_car_route_state()) {
                    (Some(view), Some(state)) => road_editor::pick_car_route_marker(
                        &self.camera, rect, view, &state, pointer, 12.0,
                    ),
                    _ => None,
                };
                if let Some(marker) = picked {
                    let _ = self.editor.remove_car_route_marker(marker);
                    return;
                }
                // 标记未命中：仅当编辑器判定「删除后仍要回落新增 RSU」时才写 RSU。
                if mode == CanvasRightClick::RemoveMarkerThenAddRsu {
                    self.canvas_add_rsu_at_pointer(pointer, rect);
                }
            }
            CanvasRightClick::AddRsu => self.canvas_add_rsu_at_pointer(pointer, rect),
            CanvasRightClick::None => {}
        }
    }

    /// 右键新增 RSU：命中路段（24 px 容差）时取该路段，否则回落首路段（由编辑器决定）。
    fn canvas_add_rsu_at_pointer(&mut self, pointer: egui::Pos2, rect: egui::Rect) {
        let road_no = self.view.static_view.as_ref().and_then(|view| {
            road_editor::pick_road_location(&self.camera, rect, view, pointer, 24.0)
                .map(|(road_no, _)| road_no)
        });
        let world = self.camera.screen_to_world(pointer, rect);
        let _ = self.editor.canvas_add_rsu_at(world[0], world[1], road_no);
    }

    fn canvas_ui(&mut self, ui: &mut egui::Ui) {
        let available = ui.available_size();
        let (response, painter) = ui.allocate_painter(available, Sense::click_and_drag());
        let rect = response.rect;
        painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(24, 26, 31));

        if self.auto_fit {
            if let Some(static_view) = &self.view.static_view {
                self.camera.fit(&static_view.bounds, rect, 24.0);
            }
        }

        let anchor = self.selection.target().and_then(|target| self.anchor(target));
        if std::mem::take(&mut self.focus_pending) {
            if let Some([x, y]) = anchor {
                self.auto_fit = false;
                self.camera.center_x = x;
                self.camera.center_y = y;
            }
        }
        if let Some(static_view) = &self.view.static_view {
            let stats = render::draw_static(&painter, &self.camera, rect, static_view);
            if let Some(Target::Road(edge)) = self.selection.target() {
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
            let frame_view = self.view.frame.as_ref().map(|f| f.view.as_ref());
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
                        &self.nmv_trails,
                    );
                }
            }
        }
        if let (Some(static_view), Some(frame)) = (&self.view.static_view, &self.view.frame) {
            let stats = render::draw_signals(&painter, &self.camera, rect, static_view, &frame.view);
            self.draw_stats.signals_drawn = stats.signals_drawn;
            self.draw_stats.signals_skipped = stats.signals_skipped;
        }
        if self.view.frame.is_some() {
            // 播放态用最近两帧位移外推做帧间平滑；暂停/跳号/首帧时回退当前帧原值。
            let playing = self.view.status.as_ref().is_some_and(|s| s.playing);
            let interval = self
                .view
                .status
                .as_ref()
                .map(|s| interp::frame_interval(s.speed, s.dt))
                .unwrap_or(Duration::from_millis(100));
            if let Some(vehicles) =
                self.interp.vehicles_at(Instant::now(), playing, interval)
            {
                let stats = render::draw_vehicle_list(
                    &painter,
                    &self.camera,
                    rect,
                    &vehicles,
                    self.selection.selected(),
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
        // 不把其他文件的草稿叠加到当前地图。
        let geo_drag_enabled = self.editor.visible
            && self.editor.edits_net(&self.net_path)
            && self.editor.geometry_edit_enabled();
        let geo_points = if geo_drag_enabled {
            self.editor.geometry_draft().map(|(_, pts)| pts)
        } else {
            None
        };
        if let Some(points) = &geo_points {
            let pointer = response.interact_pointer_pos();
            if response.drag_started() {
                if let Some(p) = pointer {
                    self.geo_drag = road_editor::pick_geometry_point(
                        &self.camera, rect, points, p, 12.0,
                    );
                    if self.geo_drag.is_some() {
                        self.editor.begin_geometry_drag();
                    }
                }
            }
            if response.dragged() {
                if let (Some(idx), Some(p)) = (self.geo_drag, pointer) {
                    let world = self.camera.screen_to_world(p, rect);
                    let tolerance = geometry_snap_tolerance(self.camera.scale);
                    let world =
                        self.editor
                            .snap_geometry_point(idx, world[0], world[1], tolerance);
                    let _ = self.editor.move_geometry_point(idx, world[0], world[1]);
                }
            }
            if response.drag_stopped() {
                if self.geo_drag.is_some() {
                    self.editor.end_geometry_drag();
                }
                self.geo_drag = None;
            }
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
                self.geo_drag,
            );
        } else {
            if self.geo_drag.is_some() {
                self.editor.end_geometry_drag();
            }
            self.geo_drag = None;
        }

        // 车辆路径标记拖拽：与几何控制点拖拽互斥，仅在路网同源且勾选「画布编辑标记」时生效。
        let marker_drag_enabled = self.editor.visible
            && self.editor.edits_net(&self.net_path)
            && self.editor.car_route_marker_edit_enabled();
        if marker_drag_enabled
            && marker_drag_allowed(
                self.car_route_drag.is_some(),
                self.editor.canvas_drag_active(),
            )
        {
            let pointer = response.interact_pointer_pos();
            if response.drag_started() {
                // 命中判定用「按下点」：`drag_started` 帧的指针已移动出拖拽阈值（≥ 6 px），
                // 用当前指针会因快速拖动而漏拾标记。
                let press = ui.input(|i| i.pointer.press_origin()).or(pointer);
                if let Some(p) = press {
                    let picked = match (&self.view.static_view, self.editor.canvas_car_route_state())
                    {
                        (Some(view), Some(state)) => road_editor::pick_car_route_marker(
                            &self.camera, rect, view, &state, p, 12.0,
                        ),
                        _ => None,
                    };
                    if let Some(marker) = picked {
                        self.car_route_drag = Some(marker);
                        self.editor.begin_car_route_marker_drag();
                    }
                }
            }
            if response.dragged() {
                if let (Some(marker), Some(p)) = (self.car_route_drag, pointer) {
                    let picked = self.view.static_view.as_ref().and_then(|view| {
                        road_editor::pick_road_location(&self.camera, rect, view, p, 24.0)
                    });
                    if let Some((road_no, location)) = picked {
                        // TD-245：上界取渲染/拾取同一份首车道中心线折线长。
                        if let Some(bound) = self
                            .view
                            .static_view
                            .as_ref()
                            .and_then(|view| road_editor::marker_bound(view, road_no))
                        {
                            let _ =
                                self.editor
                                    .move_car_route_marker(marker, road_no, location, bound);
                        }
                    }
                }
            }
            if response.drag_stopped() {
                if self.car_route_drag.is_some() {
                    self.editor.end_car_route_marker_drag();
                }
                self.car_route_drag = None;
            }
        } else if self.car_route_drag.is_some() {
            self.editor.end_car_route_marker_drag();
            self.car_route_drag = None;
        }

        // 节点框选（Shift+拖拽）：只读高亮，不移动/删除节点；与节点拖拽互斥。
        let node_box_enabled = self.editor.visible
            && self.editor.edits_net(&self.net_path)
            && self.editor.node_edit_enabled();
        if node_box_enabled && response.drag_started() && ui.input(|i| i.modifiers.shift) {
            let press = ui
                .input(|i| i.pointer.press_origin())
                .or(response.interact_pointer_pos());
            if let Some(p) = press {
                self.node_box = Some((p, p));
                self.node_box_selected.clear();
            }
        }
        if let Some((from, _)) = self.node_box {
            let pointer = response.interact_pointer_pos().unwrap_or(from);
            self.node_box = Some((from, pointer));
            if response.drag_stopped() {
                let nodes = self.editor.node_draft_positions();
                self.node_box_selected = road_editor::pick_nodes_in_rect(
                    &self.camera, rect, &nodes, from, pointer,
                );
                self.node_box = None;
            }
        } else if response.clicked() {
            self.node_box_selected.clear();
        }

        // 节点拖拽联动：与几何控制点/车辆路径标记拖拽互斥；仅路网同源且勾选「地图拖拽节点」时生效。
        let node_drag_enabled = self.editor.visible
            && self.editor.edits_net(&self.net_path)
            && self.editor.node_edit_enabled();
        if node_drag_enabled
            && !ui.input(|i| i.modifiers.shift)
            && marker_drag_allowed(self.node_drag.is_some(), self.editor.canvas_drag_active())
        {
            let pointer = response.interact_pointer_pos();
            if response.drag_started() {
                let press = ui.input(|i| i.pointer.press_origin()).or(pointer);
                if let Some(p) = press {
                    let positions = self.editor.node_draft_positions();
                    if let Some(num) = road_editor::pick_node(
                        &self.camera, rect, &positions, p, 12.0,
                    ) {
                        let press_world = self.camera.screen_to_world(p, rect);
                        self.node_drag = Some((num, press_world));
                        self.node_batch_drag = self.node_box_selected.contains(&num);
                        self.editor.begin_node_drag();
                    }
                }
            }
            if response.dragged() {
                if let (Some((num, last)), Some(p)) = (self.node_drag, pointer) {
                    let world = self.camera.screen_to_world(p, rect);
                    let (dx, dy) = (world[0] - last[0], world[1] - last[1]);
                    if dx != 0.0 || dy != 0.0 {
                        if self.node_batch_drag && !self.node_box_selected.is_empty() {
                            let targets: Vec<(i32, f64, f64)> = self
                                .node_box_selected
                                .iter()
                                .map(|&n| (n, dx, dy))
                                .collect();
                            let _ = self.editor.move_nodes_linked(&targets);
                        } else {
                            let _ = self.editor.move_node_linked(num, dx, dy);
                        }
                        self.node_drag = Some((num, world));
                    }
                }
            }
            if response.drag_stopped() {
                if self.node_drag.is_some() {
                    self.editor.end_node_drag();
                }
                self.node_drag = None;
                self.node_batch_drag = false;
            }
        } else if self.node_drag.is_some() {
            self.editor.end_node_drag();
            self.node_drag = None;
            self.node_batch_drag = false;
        }
        if self.editor.visible && self.editor.edits_net(&self.net_path) && self.editor.node_edit_enabled()
        {
            let node_positions = self.editor.node_draft_positions();
            road_editor::draw_node_overlay(
                &painter,
                &self.camera,
                rect,
                &node_positions,
                self.node_drag.map(|(num, _)| num),
            );
            for num in &self.node_box_selected {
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
            if let Some((a, b)) = self.node_box {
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

        if self.editor.visible && self.editor.edits_net(&self.net_path) {
            if let (Some(static_view), Some(state)) =
                (&self.view.static_view, self.editor.canvas_car_route_state())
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

        if let Some(err) = &self.view.error {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                err,
                FontId::proportional(16.0),
                Color32::from_rgb(255, 120, 120),
            );
        } else if self.view.static_view.is_none() {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "正在加载路网…",
                FontId::proportional(16.0),
                Color32::from_rgb(200, 204, 212),
            );
        }

        // TD-244：拖拽互斥改由编辑器单点判定（几何 / 车辆路径标记两套拖拽统一在 `DragSession`）。
        if response.dragged() && !self.editor.canvas_drag_active() {
            self.auto_fit = false;
            self.camera.pan_by_screen_delta(response.drag_delta());
        }
        if !self.canvas_click_action(
            response.double_clicked(),
            response.secondary_clicked(),
            response.interact_pointer_pos(),
            rect,
        ) && response.clicked()
        {
            if let Some(pointer) = response.interact_pointer_pos() {
                let picked = inspect::pick_for_map(
                    &self.camera,
                    rect,
                    self.view.static_view.as_deref(),
                    self.view.frame.as_ref().map(|f| f.view.as_ref()),
                    pointer,
                    self.workspace() != Workspace::Observe,
                );
                self.select_target(picked, false);
            }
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
            self.view.static_view.as_deref(),
            self.view.frame.as_ref().map(|f| f.view.as_ref()),
        );
        egui::ScrollArea::vertical().show(ui, |ui| {
            inspect::inspector_ui(ui, report.as_ref());
            ui.separator();
            signals::signals_ui(ui, &signal_rows);
            ui.separator();
            plot::plot_ui(ui, &self.history);
        });
    }

    fn events_panel_ui(&mut self, ui: &mut egui::Ui) {
        events::events_ui(ui, &self.events);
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
                            self.view.static_view.as_deref(),
                            self.view.frame.as_ref().map(|f| f.view.as_ref()),
                        );
                        let clicked = crate::data_list::data_list_ui(
                            ui,
                            &rows,
                            self.selection.target(),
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
                    let current_time = self.view.status.map(|s| s.sim_time).unwrap_or(0.0);
                    results_panel::results_panel_ui(
                        ui,
                        &mut self.results,
                        self.view.epoch,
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
                self.geo_drag = None;
                self.car_route_drag = None;
                self.node_drag = None;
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
        // 最近打开/最近编辑：列表变化后防抖写盘到应用配置目录。
        let now = ui.ctx().input(|i| i.time);
        self.persist_prefs_if_due(now);
        // ADR-19：编辑会话防抖写盘（面板隐藏也要调——会话变更不依赖面板可见）。
        self.editor.flush_persistence(now);
        // 运行期控制浮窗（同样浮在面板之上）。
        let info = ControlContext {
            static_view: self.view.static_view.as_deref(),
            frame: self.view.frame.as_ref().map(|f| f.view.as_ref()),
        };
        self.experiment.window_ui(ui.ctx());
        if let Some(op) = control_panel::control_panel_ui(ui, &mut self.controls, &info) {
            self.controls.last_error = None;
            let _ = self.handle.send(SimCommand::Control(op));
        }
        if let Some(outcome) = self.editor.close_modal_ui(ui.ctx()) {
            match outcome {
                EditorCloseOutcome::HidePanel { reload } => {
                    self.geo_drag = None;
                    self.car_route_drag = None;
                    self.node_drag = None;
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
            let sim_time = self
                .view
                .status
                .as_ref()
                .map(|status| status.sim_time)
                .unwrap_or(0.0);
            let vehicles = self
                .view
                .status
                .as_ref()
                .map(|status| status.vehicle_count)
                .unwrap_or(0);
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

/// 标记拖拽门（review-187 F4）：**续拖必须放行**——本标记的拖拽已经 active 时，
/// 不能再被「其它拖拽进行中」挡掉，否则首帧 `begin` 之后次帧就会走 else 提前 `end`
/// 并清掉 marker，长按拖动最多生效一帧。
///
/// 只有**新起**拖拽才要求没有其它拖拽在进行（几何拖拽互斥）。
fn marker_drag_allowed(marker_drag_active: bool, other_drag_active: bool) -> bool {
    marker_drag_active || !other_drag_active
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    use liikesim_rs::network::load_network;
    use liikesim_rs::sim::SimConfig;

    use crate::controller::{WorkerCore, apply_command};

    /// review-187 F4：续拖必须放行，新起拖拽才要求没有其它拖拽。
    #[test]
    fn marker_drag_gate_allows_continuation_but_blocks_new_drag_while_other_is_active() {
        // 本标记已 active（续拖）：其它拖拽标志即使为真也不得结束本拖拽。
        assert!(marker_drag_allowed(true, true));
        assert!(marker_drag_allowed(true, false));
        // 新起拖拽：没有其它拖拽才允许。
        assert!(marker_drag_allowed(false, false));
        assert!(!marker_drag_allowed(false, true));
    }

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
        });
        state.apply_event(WorkerEvent::Frame(core.build_frame()));
        assert!(state.take_static_changed());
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
        assert!(state.take_static_changed());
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
        });
        assert_eq!(state.epoch, 1);
        assert!(!state.take_static_changed());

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
        });
        state.apply_event(WorkerEvent::Frame(core.build_frame()));
        assert!(state.take_static_changed());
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
    fn load_transaction_state_machine_handles_confirm_fail_and_cancel() {
        let a = PathBuf::from("a.xml");
        let b = PathBuf::from("b.xml");
        let mut tx = LoadTransaction::default();
        assert_eq!(tx.pending_path(), None);
        assert_eq!(tx.confirm_on_static(), None);

        tx.begin(a.clone());
        assert_eq!(tx.pending_path(), Some(a.as_path()));
        tx.begin(b.clone());
        assert_eq!(tx.pending_path(), Some(b.as_path()), "新请求覆盖未确认旧请求");
        assert_eq!(tx.confirm_on_static(), Some(b));
        assert_eq!(tx.pending_path(), None);
        assert_eq!(tx.confirm_on_static(), None, "一次 Static 只确认一次");

        tx.begin(a.clone());
        tx.fail();
        assert_eq!(tx.pending_path(), None);
        tx.begin(a.clone());
        tx.cancel();
        assert_eq!(tx.pending_path(), None);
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
                a.view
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
                a.view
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
        assert_eq!(app.view.static_view.as_ref().unwrap().roads.len(), 2);
        assert!(app.picker.open, "失败后选择器保持打开展示错误");

        // 取消/复位只清理事务；Reset 仍向 worker 发命令并抬 epoch。
        app.load_tx.begin(path_a.clone());
        app.abort_pending_load();
        assert_eq!(app.load_tx.pending_path(), None);
        app.load_tx.begin(path_a.clone());
        let before_epoch = app.view.epoch;
        app.reset_simulation();
        assert_eq!(app.load_tx.pending_path(), None);
        assert!(
            wait_until(&mut app, Duration::from_secs(5), |a| {
                a.view.epoch > before_epoch
            }),
            "Reset 后 epoch 未前进"
        );
        assert_eq!(app.net_path(), path_b.as_path());
        assert_eq!(app.view.static_view.as_ref().unwrap().roads.len(), 2);
        let _ = std::fs::remove_file(path_a);
        let _ = std::fs::remove_file(path_b);
        let _ = std::fs::remove_file(bad);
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
                a.view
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
        app.canvas_car_route_click(center, rect);
        let state = app.editor.canvas_car_route_state().unwrap();
        assert_eq!(state.car_routes.len(), 1);
        assert_eq!(state.car_routes[0].road_no, 1);
        assert!((state.car_routes[0].location - 50.0).abs() < 1e-6);
        assert_eq!(state.active_parent, Some(1));

        // 再次右键：终点态给父追加静态路径。
        app.canvas_car_route_click(center, rect);
        let state = app.editor.canvas_car_route_state().unwrap();
        assert_eq!(state.static_routes[0].len(), 1);
        assert_eq!(state.static_routes[0][0].des_road_no, 1);
        assert!((state.static_routes[0][0].location - 50.0).abs() < 1e-6);

        // 右键空白：报未命中且不改模型。
        app.canvas_car_route_click(egui::Pos2::new(0.0, 0.0), rect);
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
        app.canvas_car_route_click(center, rect);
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
                a.view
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
        app.canvas_car_route_click(parent_screen, rect);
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
        app.canvas_car_route_click(empty_screen, rect);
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
        app.canvas_car_route_click(parent_screen, rect);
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
        app.canvas_car_route_click(parent_screen, rect);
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
                a.view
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
                a.view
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
        assert!(app.canvas_click_action(false, true, Some(rect.center()), rect));
        assert_eq!(
            app.editor.canvas_car_route_state().unwrap().car_routes.len(),
            1
        );
        assert!(app.editor.error.is_none());
        assert!(app.canvas_click_action(false, true, None, rect));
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
        assert!(app.canvas_click_action(true, false, None, rect));
        assert_eq!(
            app.editor.canvas_car_route_state().unwrap().active_parent,
            None
        );
        assert!(app.editor.car_route_picking_enabled());
        // 普通左键分支不由该 helper 处理（返回 false，交给车辆选中）。
        assert!(!app.canvas_click_action(false, false, Some(rect.center()), rect));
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
                a.view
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
        app.canvas_car_route_click(rect.center(), rect);
        assert!(app
            .editor
            .error
            .as_deref()
            .is_some_and(|err| err.contains("不同")));
        assert!(app
            .editor
            .canvas_car_route_state()
            .unwrap()
            .car_routes
            .is_empty());
        let _ = std::fs::remove_file(path_a);
        let _ = std::fs::remove_file(path_b);
    }

    #[test]
    fn geometry_snap_tolerance_uses_12px_and_rejects_bad_scale() {
        assert_eq!(geometry_snap_tolerance(10.0), 1.2);
        assert_eq!(geometry_snap_tolerance(0.5), 24.0);
        assert_eq!(geometry_snap_tolerance(0.0), 0.0);
        assert_eq!(geometry_snap_tolerance(-3.0), 0.0);
        assert_eq!(geometry_snap_tolerance(f64::NAN), 0.0);
        assert_eq!(geometry_snap_tolerance(f64::INFINITY), 0.0);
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
        assert!(wait_until(&mut app, Duration::from_secs(5), |a| a.view.static_view.is_some()));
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
        assert_eq!(app.selection.target(), Some(&Target::Road(1)));
        assert!((app.camera.center_x - 50.0).abs() < 0.01);
    }

    #[test]
    fn workspace_rejects_same_edge_in_another_draft() {
        let ctx = Context::default();
        let path = temp_network("workspace_a", TWO_ROAD_XML);
        let other = temp_network("workspace_b", TWO_ROAD_XML);
        let mut app = GuiApp::new_headless(&ctx, path, 0.1);
        assert!(wait_until(&mut app, Duration::from_secs(5), |a| a.view.static_view.is_some()));
        app.editor.open_path(&other).unwrap();
        app.editor.change_lane_num(1, 1).unwrap();
        app.switch_workspace(Workspace::Edit);
        app.select_target(Some(Target::Road(2)), false);
        assert_eq!(app.editor.selected_edge(), Some(1));
        app.locate_editor_road();
        assert_eq!(app.selection.target(), Some(&Target::Road(2)));
        assert!(app.editor.dirty() && app.editor.edits_net(&other));
        assert!(!app.editor.request_close(EditorCloseIntent::HidePanel));
    }

    #[test]
    fn workspace_links_roads_without_losing_drafts_or_moving_on_map_click() {
        let path = temp_network("layouts", TWO_ROAD_XML);
        let ctx = Context::default();
        let mut app = GuiApp::new_headless(&ctx, path.clone(), 0.1);
        assert!(wait_until(&mut app, Duration::from_secs(5), |a| a.view.static_view.is_some()));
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
        assert_eq!(app.selection.target(), Some(&Target::Road(2)));
        app.results.cycle_road = "1".into();
        assert!(app.locate_cycle_road());
        assert_eq!(app.selection.target(), Some(&Target::Road(1)));
        app.auto_fit = false;
        app.focus_pending = false;
        app.select_target(Some(Target::Road(2)), false);
        assert_eq!(app.results.cycle_road_no(), Some(2));
        assert!(!app.focus_pending);
        app.switch_workspace(Workspace::Edit);
        assert!(app.editor.undo());
        app.switch_workspace(Workspace::Observe);
        assert!(!app.results.visible && !app.editor.visible);
        assert_eq!(app.selection.target(), Some(&Target::Road(2)));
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
                .view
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
        let rows = crate::data_list::data_rows(app.view.static_view.as_deref(), None);
        assert!(
            rows.iter().any(|r| r.section == "路段" && r.target == Some(Target::Road(1))),
            "路网对象页签应列出路段行: {rows:?}"
        );
        // 点击结果写入选中态；None 不改选中。
        app.apply_data_list_click(Some(Target::Road(1)));
        assert_eq!(app.selection.target(), Some(&Target::Road(1)));
        app.apply_data_list_click(None);
        assert_eq!(
            app.selection.target(),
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
                .view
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
                .view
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
}
