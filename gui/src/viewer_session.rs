//! 查看器 epoch 作用域状态单一 owner（[`ViewerSession`]）。
//!
//! 唯一 epoch 游标仍在 [`ViewState::epoch`]；事件日志、实时曲线历史、选中态、帧间平滑与
//! NMV 轨迹都不再各自持有 epoch 游标。epoch 前进（Reset / LoadNetwork）时由
//! [`ViewerSession::apply_event`] 在喂入新 epoch 的被接受帧**之前**统一复位全部派生状态，
//! 因此同一次事件序列里新 epoch 的轨迹/事件/曲线/插值都保留。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use liikesim_rs::sim::view::{FrameView, StaticView};

use crate::controller::{FrameEnvelope, StaticOrigin, WorkerEvent, WorkerState};
use crate::events::EventLog;
use crate::inspect::{Selection, Target};
use crate::interp::FrameInterpolator;
use crate::plot::SeriesHistory;

/// 每个 NMV 个体最多保留的轨迹点数。
pub const NMV_TRAIL_LEN: usize = 40;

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
    /// 最近一次被接受的 `Static` 的来源（取走即清空）。
    static_change: Option<StaticOrigin>,
}

impl ViewState {
    /// 应用一个 worker 事件；**被接受的帧**返回 `Some(FrameEnvelope)`（供事件日志 / 曲线 /
    /// 帧间平滑按接受序消费——高倍速下一轮 drain 可收到多帧，不能只看最后一个）。
    pub fn apply_event(&mut self, event: WorkerEvent) -> Option<FrameEnvelope> {
        match event {
            WorkerEvent::Static { epoch, view, origin } => {
                if epoch < self.epoch {
                    return None;
                }
                if epoch > self.epoch {
                    self.epoch = epoch;
                    self.last_seq = None;
                }
                self.static_view = Some(view);
                self.static_change = Some(origin);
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
            WorkerEvent::LoadFailed { message, .. } => {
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

    /// 取走「静态视图已更新」标记，返回该视图的来源；无更新返回 `None`。
    ///
    /// 调用方每接受一个 `Static` 就该取一次：同一轮 drain 可能有多条（连续加载），
    /// 用来源区分「哪次加载成功」而不是只看最后一条。
    pub fn take_static_change(&mut self) -> Option<StaticOrigin> {
        self.static_change.take()
    }
}

/// 查看器 epoch 作用域状态的单一 owner。
///
/// 拥有唯一 epoch 游标（[`ViewState::epoch`]）与全部 epoch 作用域派生状态：事件日志、
/// 实时曲线历史、选中态、帧间平滑与 NMV 轨迹。epoch 前进时先复位派生状态，再把新 epoch
/// 的被接受帧按 `events → history → trails → interp` 顺序喂入；旧 epoch 的迟到事件被
/// [`ViewState`] 丢弃，不会触发复位。
#[derive(Default)]
pub struct ViewerSession {
    view: ViewState,
    events: EventLog,
    history: SeriesHistory,
    selection: Selection,
    interp: FrameInterpolator,
    nmv_trails: HashMap<i32, Vec<[f64; 2]>>,
}

impl ViewerSession {
    /// 吸收一个 worker 事件。
    ///
    /// 事件先交给 [`ViewState::apply_event`]；若 epoch 前进则先复位全部派生状态
    /// （events / history / selection / interp / trails），再在事件是被接受帧时按
    /// `events → history → trails → interp` 顺序喂入。返回值语义同 [`ViewState::apply_event`]。
    pub fn apply_event(&mut self, event: WorkerEvent) -> Option<FrameEnvelope> {
        let before_epoch = self.view.epoch;
        let accepted = self.view.apply_event(event);
        if self.view.epoch > before_epoch {
            // 先复位再喂帧：同一次事件序列里新 epoch 的轨迹/事件/曲线/插值都保留。
            self.reset_epoch_scoped();
        }
        if let Some(frame) = accepted.as_ref() {
            self.events.push_frame(&frame.view);
            self.history.push_frame(&frame.view);
            self.push_trails(&frame.view);
            self.interp.on_frame(frame, Instant::now());
        }
        accepted
    }

    /// 当前 epoch（[`ViewState::epoch`] 的投影）。
    pub fn epoch(&self) -> u64 {
        self.view.epoch
    }

    /// 该 epoch 是否仍是当前 epoch（过时载荷守卫用）。
    pub fn accepts_epoch(&self, epoch: u64) -> bool {
        epoch == self.view.epoch
    }

    /// 当前只读视图。
    pub fn view(&self) -> &ViewState {
        &self.view
    }

    /// 取走「静态视图已更新」标记并返回来源（无更新返回 `None`）。
    pub fn take_static_change(&mut self) -> Option<StaticOrigin> {
        self.view.take_static_change()
    }

    /// 事件日志。
    pub fn events(&self) -> &EventLog {
        &self.events
    }

    /// 实时曲线历史。
    pub fn history(&self) -> &SeriesHistory {
        &self.history
    }

    /// 当前选中态。
    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// 设置选中目标（`None` = 取消选中）。
    pub fn select(&mut self, target: Option<Target>) {
        self.selection.select(target);
    }

    /// 帧间平滑器。
    pub fn interp(&self) -> &FrameInterpolator {
        &self.interp
    }

    /// NMV 最近位置轨迹（按个体 id）。
    pub fn nmv_trails(&self) -> &HashMap<i32, Vec<[f64; 2]>> {
        &self.nmv_trails
    }

    /// epoch 前进：清空全部 epoch 作用域派生状态。
    fn reset_epoch_scoped(&mut self) {
        self.events.clear();
        self.history.clear();
        self.selection.clear();
        self.interp.reset();
        self.nmv_trails.clear();
    }

    /// 追加一帧的 NMV 位置：跳过非有限坐标，每个体最多 [`NMV_TRAIL_LEN`] 点（去最旧）。
    fn push_trails(&mut self, frame: &FrameView) {
        for agent in &frame.nmv {
            if !(agent.x.is_finite() && agent.y.is_finite()) {
                continue;
            }
            let trail = self.nmv_trails.entry(agent.id).or_default();
            trail.push([agent.x, agent.y]);
            if trail.len() > NMV_TRAIL_LEN {
                trail.remove(0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use liikesim_rs::network::load_network;
    use liikesim_rs::sim::SimConfig;
    use liikesim_rs::sim::view::{
        FrameEvents, FrameView, NmvView, SignalStateView, VehicleFrame, VIEW_SCHEMA_VERSION,
    };

    use crate::control::RuntimeOp;
    use crate::controller::WorkerCore;
    use crate::events::EventKind;

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    const MINIMAL_XML: &str = r#"<root>
  <routes><route roadNo="1" laneNum="1" length="100.0" width="3.5" geom="[0,0,0;100,0,0]"/></routes>
  <lanes><lane roadsegId="1" laneNo="1" speed="30.0" width="3.5"/></lanes>
</root>"#;

    fn minimal_core() -> WorkerCore {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "liikesim_gui_viewer_session_{}_{}.xml",
            std::process::id(),
            id
        ));
        std::fs::write(&path, MINIMAL_XML).expect("写临时路网");
        let net = load_network(&path).expect("解析临时路网");
        let _ = std::fs::remove_file(&path);
        WorkerCore::new_with_config(net, 0.1, &SimConfig::default())
    }

    fn static_event(epoch: u64, core: &WorkerCore) -> WorkerEvent {
        WorkerEvent::Static {
            epoch,
            view: Arc::new(core.static_view()),
            origin: crate::controller::StaticOrigin::Reset,
        }
    }

    fn vehicle(id: &str, speed: f64) -> VehicleFrame {
        VehicleFrame {
            id: id.to_string(), x: 0.0, y: 0.0, heading: 0.0, speed, accel: 0.0,
            length: 4.0, width: 2.0, type_id: 1, edge: 1, lane: 1, pos: 0.0, conn: None,
        }
    }

    fn nmv(id: i32, x: f64, y: f64) -> NmvView {
        NmvView { id, x, y, angle: 0.0, speed: 1.0, type_id: 1, external_controlled: false }
    }

    fn frame(
        seq: u64,
        sim_time: f64,
        vehicles: Vec<VehicleFrame>,
        departed: &[&str],
        arrived: &[&str],
        nmv: Vec<NmvView>,
    ) -> FrameView {
        FrameView {
            schema_version: VIEW_SCHEMA_VERSION, seq, sim_time, vehicles,
            events: FrameEvents {
                departed: departed.iter().map(|s| s.to_string()).collect(),
                arrived: arrived.iter().map(|s| s.to_string()).collect(),
            },
            signals: Vec::<SignalStateView>::new(), lane_overlays: Vec::new(), rsu: None,
            obstacles: Vec::new(), people: Vec::new(), detectors: Vec::new(), nmv,
        }
    }

    fn envelope(epoch: u64, seq: u64, view: FrameView) -> FrameEnvelope {
        let state = WorkerState {
            epoch, seq, playing: true, speed: 1.0, sim_time: view.sim_time,
            vehicle_count: view.vehicles.len(), dt: 0.1, end_time: 100.0, finished: false,
        };
        FrameEnvelope { epoch, build_us: 0, state, view: Arc::new(view) }
    }

    fn frame_event(epoch: u64, seq: u64, view: FrameView) -> WorkerEvent {
        WorkerEvent::Frame(envelope(epoch, seq, view))
    }

    #[test]
    fn viewer_session_feeds_accepted_frames_in_acceptance_order() {
        let core = minimal_core();
        let mut session = ViewerSession::default();
        assert!(session.apply_event(static_event(0, &core)).is_none());
        assert!(session.take_static_change().is_some(), "Static 要求重适配相机");
        assert_eq!(session.epoch(), 0);

        let first = frame_event(0, 0, frame(
            0, 1.0, vec![vehicle("v1", 2.0), vehicle("v2", 4.0)], &["old1"], &["new1"],
            vec![nmv(1, 1.0, 1.0)],
        ));
        let accepted = session.apply_event(first).expect("首帧被接受");
        assert_eq!(accepted.state.seq, 0);
        let second = frame_event(0, 1, frame(
            1, 2.0, vec![vehicle("v1", 6.0)], &["old2"], &[], vec![nmv(1, 2.0, 3.0)],
        ));
        let accepted = session.apply_event(second).expect("第二帧被接受");
        assert_eq!(accepted.state.seq, 1);

        // events：按接受序累积，每帧先 departed 后 arrived。
        let events: Vec<_> = session.events().entries().cloned().collect();
        let got: Vec<_> = events
            .iter()
            .map(|e| (e.kind, e.vehicle_id.as_str(), e.seq))
            .collect();
        assert_eq!(got, [
            (EventKind::Departed, "old1", 0),
            (EventKind::Arrived, "new1", 0),
            (EventKind::Departed, "old2", 1),
        ]);

        // history：每接受帧一点（车辆数 + 有限速度均值）。
        let points: Vec<_> = session.history().points().cloned().collect();
        assert_eq!(points.len(), 2);
        assert_eq!((points[0].sim_time, points[0].vehicles), (1.0, 2));
        assert!((points[0].mean_speed - 3.0).abs() < 1e-12);
        assert_eq!((points[1].sim_time, points[1].vehicles), (2.0, 1));
        assert!((points[1].mean_speed - 6.0).abs() < 1e-12);

        // trails：按个体 id 追加。
        assert_eq!(
            session.nmv_trails().get(&1).map(Vec::as_slice),
            Some(&[[1.0, 1.0], [2.0, 3.0]][..])
        );

        // interp：两帧同 epoch 且 seq 递增 ⇒ 第二帧有前帧可外推。
        assert!(session.interp().has_previous());
        let later = Instant::now() + Duration::from_millis(50);
        let vehicles = session.interp().vehicles_at(later, true, Duration::from_millis(100));
        let vehicles = vehicles.expect("有当前帧");
        assert_eq!(vehicles.len(), 1);
        assert_eq!(vehicles[0].id, "v1");
        assert_eq!(session.view().last_seq, Some(1));
        assert_eq!(session.view().status.map(|s| s.seq), Some(1));
    }

    #[test]
    fn nmv_trails_skip_non_finite_and_cap_at_40() {
        let core = minimal_core();
        let mut session = ViewerSession::default();
        assert!(session.apply_event(static_event(0, &core)).is_none());
        for step in 0..45_u64 {
            let mut agents = vec![nmv(7, step as f64, 0.0)];
            if step == 10 {
                agents.push(nmv(8, f64::NAN, 1.0));
                agents.push(nmv(8, 1.0, f64::INFINITY));
            }
            let view = frame(step, step as f64 * 0.1, Vec::new(), &[], &[], agents);
            assert!(session.apply_event(frame_event(0, step, view)).is_some());
        }
        let trail = session.nmv_trails().get(&7).expect("id 7 轨迹");
        assert_eq!(trail.len(), NMV_TRAIL_LEN, "每 id 最多 40 点");
        assert_eq!(trail.first().copied(), Some([5.0, 0.0]), "丢最旧的 5 点");
        assert_eq!(trail.last().copied(), Some([44.0, 0.0]));
        assert!(!session.nmv_trails().contains_key(&8), "非有限坐标整点跳过");
    }

    #[test]
    fn epoch_bump_resets_every_session_derived_state() {
        let core = minimal_core();
        let mut session = ViewerSession::default();
        assert!(session.apply_event(static_event(0, &core)).is_none());
        assert!(session.take_static_change().is_some());
        let first = frame_event(0, 0, frame(
            0, 1.0, vec![vehicle("v1", 1.0)], &["gone"], &[], vec![nmv(3, 4.0, 5.0)],
        ));
        let second = frame_event(0, 1, frame(
            1, 2.0, vec![vehicle("v1", 1.0)], &[], &[], vec![nmv(3, 6.0, 7.0)],
        ));
        assert!(session.apply_event(first).is_some());
        assert!(session.apply_event(second).is_some());
        session.select(Some(Target::Vehicle("v1".to_string())));
        assert!(session.interp().has_previous());
        assert_eq!(session.events().len(), 1);
        assert_eq!(session.history().len(), 2);
        assert_eq!(session.nmv_trails().get(&3).map(Vec::len), Some(2));
        assert!(session.accepts_epoch(0));

        // 只到 Static（尚无帧）：epoch 前进即清空全部派生状态。
        assert!(session.apply_event(static_event(1, &core)).is_none());
        assert_eq!(session.epoch(), 1);
        assert!(session.take_static_change().is_some(), "新 epoch Static 要求重适配");
        assert!(!session.accepts_epoch(0) && session.accepts_epoch(1));
        assert!(session.events().is_empty());
        assert!(session.history().is_empty());
        assert_eq!(session.selection().target(), None);
        assert!(!session.interp().has_previous());
        let now = Instant::now();
        assert!(session.interp().vehicles_at(now, true, Duration::from_millis(100)).is_none());
        assert!(session.nmv_trails().is_empty());
        // 保留行为：Static-only 前进不改 ViewState.frame/status（只清派生状态）。
        assert!(session.view().frame.is_some());
        assert_eq!(session.view().status.map(|s| s.seq), Some(1));

        // 新 epoch 首帧：prev 为空，派生状态只含新帧。
        let fresh = frame_event(1, 0, frame(0, 0.0, Vec::new(), &[], &["fresh"], vec![]));
        assert!(session.apply_event(fresh).is_some());
        assert!(!session.interp().has_previous());
        assert_eq!(session.history().len(), 1);
        assert_eq!(session.events().len(), 1);
        assert_eq!(session.selection().target(), None);
    }

    #[test]
    fn epoch_bump_keeps_new_epoch_state_from_same_drain() {
        let core = minimal_core();
        let mut session = ViewerSession::default();
        assert!(session.apply_event(static_event(0, &core)).is_none());
        let old = frame_event(0, 0, frame(
            0, 1.0, vec![vehicle("v1", 1.0)], &["old-departed"], &["old-arrived"],
            vec![nmv(1, 10.0, 10.0)],
        ));
        assert!(session.apply_event(old).is_some());
        assert_eq!(session.events().len(), 2);
        assert_eq!(session.history().len(), 1);

        // 同一次事件序列（同 drain）：新 epoch 帧（先于 Static 到达也抬 epoch）。
        let new = frame_event(1, 0, frame(
            0, 0.0, vec![vehicle("v9", 3.0)], &[], &["new-arrived"], vec![nmv(1, 20.0, 20.0)],
        ));
        assert!(session.apply_event(new).is_some());
        assert_eq!(session.epoch(), 1);

        let events: Vec<_> = session.events().entries().cloned().collect();
        assert_eq!(events.len(), 1, "旧 epoch 事件不得残留");
        assert_eq!((events[0].vehicle_id.as_str(), events[0].kind), ("new-arrived", EventKind::Arrived));
        let points: Vec<_> = session.history().points().cloned().collect();
        assert_eq!(points.len(), 1, "旧 epoch 采样不得残留");
        assert_eq!((points[0].sim_time, points[0].vehicles), (0.0, 1));
        assert_eq!(
            session.nmv_trails().get(&1).map(Vec::as_slice),
            Some(&[[20.0, 20.0]][..]),
            "同 drain 新 epoch 轨迹保留且不含旧点"
        );
        assert!(!session.interp().has_previous(), "新 epoch 首帧不跨 epoch 外推");
        assert!(session.interp().vehicles_at(Instant::now(), true, Duration::from_millis(100)).is_some());

        // 新 epoch 的第二帧：prev 只来自新 epoch 首帧。
        let next = frame_event(1, 1, frame(
            1, 0.1, vec![vehicle("v9", 3.0)], &[], &[], vec![nmv(1, 21.0, 20.0)],
        ));
        assert!(session.apply_event(next).is_some());
        assert!(session.interp().has_previous());
        assert_eq!(
            session.nmv_trails().get(&1).map(Vec::as_slice),
            Some(&[[20.0, 20.0], [21.0, 20.0]][..])
        );
    }

    #[test]
    fn same_epoch_static_and_duplicate_frames_do_not_clear_derived_state() {
        let core = minimal_core();
        let mut session = ViewerSession::default();
        assert!(session.apply_event(static_event(0, &core)).is_none());
        assert!(session.take_static_change().is_some());
        let first = frame_event(0, 0, frame(
            0, 1.0, vec![vehicle("v1", 2.0)], &["a"], &["b"], vec![nmv(2, 1.0, 2.0)],
        ));
        assert!(session.apply_event(first).is_some());
        session.select(Some(Target::Road(1)));

        // 同 epoch 重复 Static：不清派生状态，但置静态更新标记。
        assert!(session.apply_event(static_event(0, &core)).is_none());
        assert!(session.take_static_change().is_some());
        assert_eq!(session.epoch(), 0);
        assert_eq!(session.events().len(), 2);
        assert_eq!(session.history().len(), 1);
        assert_eq!(session.nmv_trails().get(&2).map(Vec::len), Some(1));
        assert_eq!(session.selection().target(), Some(&Target::Road(1)));

        // 重复 / 倒退 seq 帧：丢弃，不改任何派生状态。
        let dup = frame_event(0, 0, frame(0, 9.0, Vec::new(), &["dup"], &[], vec![nmv(2, 9.0, 9.0)]));
        assert!(session.apply_event(dup).is_none());
        let back = frame_event(0, 0, frame(0, 8.0, Vec::new(), &["back"], &[], vec![nmv(2, 8.0, 8.0)]));
        assert!(session.apply_event(back).is_none());
        assert_eq!(session.events().len(), 2);
        assert_eq!(session.history().len(), 1);
        assert_eq!(session.nmv_trails().get(&2).map(Vec::len), Some(1));
        assert_eq!(session.view().status.map(|s| s.seq), Some(0));

        // seq 递增帧被接受并继续累积。
        let second = frame_event(0, 2, frame(2, 2.0, Vec::new(), &["c"], &[], vec![]));
        assert!(session.apply_event(second).is_some());
        let (events_len, history_len) = (session.events().len(), session.history().len());
        let trail_len = session.nmv_trails().get(&2).map(Vec::len);
        assert_eq!((events_len, history_len), (3, 2));

        // ControlResult 同 seq 刷新：只改 ViewState.frame/status，不进派生状态、不改 last_seq。
        let refresh = envelope(0, 2, frame(
            2, 42.0, vec![vehicle("v1", 5.0)], &["refresh"], &[], vec![nmv(2, 5.0, 5.0)],
        ));
        let accepted = session.apply_event(WorkerEvent::ControlResult {
            epoch: 0,
            seq: 2,
            op: RuntimeOp::SetPhase { node_id: 1, phase_no: 2 },
            ok: true,
            message: "设置信号灯相位成功".to_string(),
            refresh: Some(refresh),
        });
        assert!(accepted.is_none(), "刷新不是接受帧");
        assert_eq!(session.view().frame.as_ref().map(|f| f.view.sim_time), Some(42.0));
        assert_eq!(session.view().last_seq, Some(2), "seq 跟踪不变");
        assert_eq!(session.view().status.map(|s| s.seq), Some(2));
        assert_eq!(session.events().len(), events_len, "刷新不进事件日志");
        assert_eq!(session.history().len(), history_len, "刷新不进曲线");
        assert_eq!(session.nmv_trails().get(&2).map(Vec::len), trail_len);
    }

    #[test]
    fn stale_epoch_frame_and_status_are_dropped_without_resetting() {
        let core = minimal_core();
        let mut session = ViewerSession::default();
        assert!(session.apply_event(static_event(0, &core)).is_none());
        assert!(session.take_static_change().is_some());
        // epoch 跳号（0 → 3）：抬到 3 并复位。
        assert!(session.apply_event(static_event(3, &core)).is_none());
        assert_eq!(session.epoch(), 3);
        assert!(session.take_static_change().is_some());
        let current = frame_event(3, 0, frame(
            0, 1.0, vec![vehicle("v1", 1.0)], &["keep"], &[], vec![nmv(5, 1.0, 1.0)],
        ));
        assert!(session.apply_event(current).is_some());
        session.select(Some(Target::Vehicle("v1".to_string())));
        let events_len = session.events().len();
        let history_len = session.history().len();
        let trail_len = session.nmv_trails().get(&5).map(Vec::len);

        // 旧 epoch 帧（seq 很大）：丢弃且不触发复位。
        let stale = frame_event(2, 99, frame(99, 0.0, Vec::new(), &["stale"], &[], vec![nmv(5, 9.0, 9.0)]));
        assert!(session.apply_event(stale).is_none());
        // 落后 epoch 的 Static：丢弃，不置 static_changed。
        assert!(session.apply_event(static_event(2, &core)).is_none());
        assert!(session.take_static_change().is_none(), "落后 Static 被忽略");
        // 旧 epoch 的 Status：不改当前 status。
        let stale_status = WorkerState {
            epoch: 2, seq: 50, playing: false, speed: 1.0, sim_time: 5.0,
            vehicle_count: 0, dt: 0.1, end_time: 100.0, finished: true,
        };
        assert!(session.apply_event(WorkerEvent::Status(stale_status)).is_none());

        assert_eq!(session.epoch(), 3);
        assert_eq!(session.events().len(), events_len);
        assert_eq!(session.history().len(), history_len);
        assert_eq!(session.nmv_trails().get(&5).map(Vec::len), trail_len);
        assert_eq!(
            session.selection().target(),
            Some(&Target::Vehicle("v1".to_string())),
            "过时事件不误清选中"
        );
        assert_eq!(session.view().status.map(|s| s.seq), Some(0));
        assert!(!session.view().status.unwrap().finished);

        // 同 epoch 的新帧继续被接受。
        let next = frame_event(3, 1, frame(1, 2.0, Vec::new(), &["next"], &[], vec![]));
        assert!(session.apply_event(next).is_some());
        assert_eq!(session.history().len(), history_len + 1);
        assert_eq!(session.events().len(), events_len + 1);
    }
}
