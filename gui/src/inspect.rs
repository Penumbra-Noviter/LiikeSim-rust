//! 点击拾取与检查器模型（纯逻辑，可无窗口单测）。
//!
//! 拾取按**几何**：把指针的屏幕坐标反投影到世界坐标，算它到各对象的距离，取拾取容差内最近者：
//! 车辆（旋转矩形）→ 信号灯节点（`NodeView.position`）→ 采集点（`capture_point_world`）→
//! 路段（车道中心线，容差含半车道宽）→ RSU（覆盖圆内，`rsu_anchor_world` 近似圆心）。
//! 不做「屏幕中心点距离」的简化——放大后车长可达上百像素，点车头会被判成没点中。
//!
//! 检查器只读：不持有 `Simulator`，只从 `StaticView` / `FrameView` join（车型、连接器、相位、检测器值）。

use eframe::egui::{self, Pos2, Rect};

use liikesim_rs::sim::view::{
    ConnRef, ConnectorView, FrameView, StaticView, VehicleFrame, VehicleTypeView,
};

use crate::camera::Camera;
use crate::render::{capture_point_world, rsu_anchor_world};

/// 拾取容差（屏幕像素）：指针到对象边界的距离不超过该值即算命中。
pub const PICK_RADIUS_PX: f64 = 14.0;

/// 点击拾取的目标对象（检查器显示对象）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// 车辆（id）。
    Vehicle(String),
    /// 非机动车（NMV id）。
    Nmv(i32),
    /// 路段（`edge`）。
    Road(i32),
    /// 信控节点（`node_id`）。
    Signal(i32),
    /// 主 RSU。
    Rsu,
    /// 数据采集点（`dcNo`）。
    CapturePoint(i32),
}

/// 点到折线（线段集合）的最小距离（世界坐标，米）；折线不足两点或含非有限坐标 ⇒ `None`。
pub fn distance_to_polyline(points: &[[f64; 2]], world: [f64; 2]) -> Option<f64> {
    if points.len() < 2
        || !world[0].is_finite()
        || !world[1].is_finite()
        || points
            .iter()
            .any(|p| !p[0].is_finite() || !p[1].is_finite())
    {
        return None;
    }
    let mut best = f64::INFINITY;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0.0 {
            (((world[0] - a[0]) * dx + (world[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (px, py) = (a[0] + dx * t, a[1] + dy * t);
        let d = ((world[0] - px).powi(2) + (world[1] - py).powi(2)).sqrt();
        if d < best {
            best = d;
        }
    }
    best.is_finite().then_some(best)
}

/// 指针到车辆旋转矩形的最小距离（世界坐标，米）；矩形内为 `0`。
///
/// 车辆字段或指针坐标非有限、车长/车宽非正时返回 `None`（调用方跳过该车）。
pub fn distance_to_vehicle(vehicle: &VehicleFrame, world: [f64; 2]) -> Option<f64> {
    let values = [
        vehicle.x,
        vehicle.y,
        vehicle.heading,
        vehicle.length,
        vehicle.width,
        world[0],
        world[1],
    ];
    if !values.iter().all(|v| v.is_finite()) || vehicle.length <= 0.0 || vehicle.width <= 0.0 {
        return None;
    }
    let (sin_h, cos_h) = vehicle.heading.sin_cos();
    let dx = world[0] - vehicle.x;
    let dy = world[1] - vehicle.y;
    // 世界 → 车体局部坐标（沿车头为 +x，左侧为 +y）。
    let local_x = dx * cos_h + dy * sin_h;
    let local_y = -dx * sin_h + dy * cos_h;
    let outside_x = (local_x.abs() - vehicle.length * 0.5).max(0.0);
    let outside_y = (local_y.abs() - vehicle.width * 0.5).max(0.0);
    Some((outside_x * outside_x + outside_y * outside_y).sqrt())
}

/// 在屏幕坐标 `pointer` 处拾取车辆，返回被选中车辆的 `id`。
///
/// 判据：指针世界坐标到车辆旋转矩形距离 ≤ `PICK_RADIUS_PX / cam.effective_scale()`
/// 的车辆中取最近者；平距取 `id` 字典序小者（`vehicles` 按 id 升序，只在严格更近时替换）。
/// 空帧、非有限指针或相机比例非法时返回 `None`。
pub fn pick_vehicle(cam: &Camera, rect: Rect, frame: &FrameView, pointer: Pos2) -> Option<String> {
    if !pointer.x.is_finite() || !pointer.y.is_finite() {
        return None;
    }
    let scale = cam.effective_scale();
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let world = cam.screen_to_world(pointer, rect);
    if !world[0].is_finite() || !world[1].is_finite() {
        return None;
    }
    let tolerance = PICK_RADIUS_PX / scale;
    let mut best: Option<(f64, &str)> = None;
    for vehicle in &frame.vehicles {
        let Some(distance) = distance_to_vehicle(vehicle, world) else {
            continue;
        };
        if distance > tolerance {
            continue;
        }
        match best {
            Some((best_dist, _)) if distance >= best_dist => {}
            _ => best = Some((distance, vehicle.id.as_str())),
        }
    }
    best.map(|(_, id)| id.to_string())
}

/// 在屏幕坐标 `pointer` 处按优先级拾取对象：车辆 → 信号灯节点 → 采集点 → 路段 → RSU。
///
/// 车辆/信号/采集点取容差内最近者（平距取 id/编号小者）；路段容差含半车道宽（点在车道上即命中）；
/// RSU 仅在圆内且前面都没命中时选中。指针/相机/世界坐标非有限 ⇒ `None`。
pub fn pick_target(
    cam: &Camera,
    rect: Rect,
    static_view: Option<&StaticView>,
    frame: Option<&FrameView>,
    pointer: Pos2,
) -> Option<Target> {
    pick_for_map(cam, rect, static_view, frame, pointer, false)
}

/// 编辑和分析只拾取路段，避免车流和采集点遮住目标。观察沿用完整拾取优先级。
pub(crate) fn pick_for_map(
    cam: &Camera,
    rect: Rect,
    static_view: Option<&StaticView>,
    frame: Option<&FrameView>,
    pointer: Pos2,
    roads_only: bool,
) -> Option<Target> {
    if !pointer.x.is_finite() || !pointer.y.is_finite() {
        return None;
    }
    let scale = cam.effective_scale();
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let world = cam.screen_to_world(pointer, rect);
    if !world[0].is_finite() || !world[1].is_finite() {
        return None;
    }
    let tolerance = PICK_RADIUS_PX / scale;
    if roads_only {
        return pick_road(static_view?, world, tolerance);
    }
    if let Some(frame) = frame {
        if let Some(id) = pick_vehicle(cam, rect, frame, pointer) {
            return Some(Target::Vehicle(id));
        }
        if let Some(id) = pick_nmv(cam, rect, frame, pointer, tolerance) {
            return Some(Target::Nmv(id));
        }
    }
    let Some(view) = static_view else {
        return None;
    };
    // 信号灯节点：位置取 NodeView.position（批次 171 / ADR-18）。
    let mut best_signal: Option<(f64, i32)> = None;
    for signal in &view.signals {
        let Some(node) = view.nodes.iter().find(|n| n.num == signal.node_id) else {
            continue;
        };
        let Some(position) = node.position else { continue };
        if !position[0].is_finite() || !position[1].is_finite() {
            continue;
        }
        let distance = ((world[0] - position[0]).powi(2) + (world[1] - position[1]).powi(2)).sqrt();
        if distance > tolerance {
            continue;
        }
        match best_signal {
            Some((best_dist, best_id)) if (distance, signal.node_id) >= (best_dist, best_id) => {}
            _ => best_signal = Some((distance, signal.node_id)),
        }
    }
    if let Some((_, node_id)) = best_signal {
        return Some(Target::Signal(node_id));
    }
    // 采集点：与 render::draw_capture_points 共用 capture_point_world（优先于路段，便于点中标记）。
    let mut best_capture: Option<(f64, i32)> = None;
    for capture in &view.capture_points {
        let Some(position) = capture_point_world(view, capture) else {
            continue;
        };
        if !position[0].is_finite() || !position[1].is_finite() {
            continue;
        }
        let distance = ((world[0] - position[0]).powi(2) + (world[1] - position[1]).powi(2)).sqrt();
        if distance > tolerance {
            continue;
        }
        match best_capture {
            Some((best_dist, best_id)) if (distance, capture.id) >= (best_dist, best_id) => {}
            _ => best_capture = Some((distance, capture.id)),
        }
    }
    if let Some((_, id)) = best_capture {
        return Some(Target::CapturePoint(id));
    }
    if let Some(road) = pick_road(view, world, tolerance) {
        return Some(road);
    }
    // RSU：覆盖圆内（圆心为近似锚点）。
    let rsu = view.rsu.as_ref()?;
    let anchor = rsu_anchor_world(view)?;
    let distance = ((world[0] - anchor[0]).powi(2) + (world[1] - anchor[1]).powi(2)).sqrt();
    (distance <= rsu.radius).then_some(Target::Rsu)
}

fn pick_nmv(cam: &Camera, rect: Rect, frame: &FrameView, pointer: Pos2, tolerance: f64) -> Option<i32> {
    let mut best: Option<(f64, i32)> = None;
    for agent in &frame.nmv {
        if !(agent.x.is_finite() && agent.y.is_finite()) {
            continue;
        }
        let screen = cam.world_to_screen([agent.x, agent.y], rect);
        let distance = screen.distance(pointer) as f64;
        if distance > tolerance * cam.effective_scale() {
            continue;
        }
        if best.is_none_or(|(best_d, best_id)| (distance, agent.id) < (best_d, best_id)) {
            best = Some((distance, agent.id));
        }
    }
    best.map(|(_, id)| id)
}

fn pick_road(view: &StaticView, world: [f64; 2], tolerance: f64) -> Option<Target> {
    // 路段：到任一车道中心线距离 ≤ 半车道宽 + 容差；平距取路段号小者（roads 按 edge 升序）。
    let mut best_road: Option<(f64, i32)> = None;
    for road in &view.roads {
        for lane in &road.lanes {
            let Some(distance) = distance_to_polyline(&lane.centerline, world) else {
                continue;
            };
            let half_width = if lane.width.is_finite() && lane.width > 0.0 {
                lane.width * 0.5
            } else {
                0.0
            };
            let reach = half_width + tolerance;
            if distance > reach {
                continue;
            }
            match best_road {
                Some((best_dist, best_edge)) if (distance, road.edge) >= (best_dist, best_edge) => {
                }
                _ => best_road = Some((distance, road.edge)),
            }
        }
    }
    best_road.map(|(_, edge)| Target::Road(edge))
}

/// 选中态 + 所属 epoch：`sync_epoch` 在 epoch 变化（Reset / LoadNetwork）时清除选中。
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Selection {
    target: Option<Target>,
    epoch: u64,
}

impl Selection {
    /// 当前选中车辆 id（非车辆目标返回 `None`；绘制高亮/诊断沿用车辆口径）。
    pub fn selected(&self) -> Option<&str> {
        match self.target.as_ref() {
            Some(Target::Vehicle(id)) => Some(id.as_str()),
            _ => None,
        }
    }

    /// 当前选中目标（任意类型）。
    pub fn target(&self) -> Option<&Target> {
        self.target.as_ref()
    }

    /// 设置选中（`None` = 取消选中）。
    pub fn select(&mut self, target: Option<Target>) {
        self.target = target;
    }

    /// 与当前 epoch 对齐；epoch 变化即清除选中。
    pub fn sync_epoch(&mut self, epoch: u64) {
        if epoch != self.epoch {
            self.target = None;
            self.epoch = epoch;
        }
    }
}

/// 连接器信息（由 `VehicleFrame.conn` 的四元组 join `StaticView.connectors` 得到）。
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectorInfo {
    /// 所属信控节点编号（`0` = 无）。
    pub node_id: i32,
    /// 信号灯位号（1 基；`0` = 无灯位）。
    pub link_index: i32,
    /// 连接器类别（`"connection"` / `"rdConnector"`）。
    pub kind: String,
    /// 连接器长度（米）。
    pub length: f64,
    /// 连接器限速（m/s）。
    pub speed: f64,
}

/// 选中车辆的检查器报告。
#[derive(Debug, Clone, PartialEq)]
pub struct VehicleReport {
    /// 选中车辆 id。
    pub id: String,
    /// 该 id 是否存在于**当前帧**（`false` = 已离网或帧未到）。
    pub present: bool,
    /// 当前帧里的车辆快照（`present == false` 时为 `None`）。
    pub vehicle: Option<VehicleFrame>,
    /// 车型类名（`StaticView.vehicle_types` 按 `type_id` join）。
    pub type_class: Option<String>,
    /// 连接器信息（`conn: Some` 时 join `StaticView.connectors`）。
    pub connector: Option<ConnectorInfo>,
}

/// 一条车道的检查器摘要。
#[derive(Debug, Clone, PartialEq)]
pub struct LaneSummary {
    /// 车道号。
    pub no: i32,
    /// 车道宽（米）。
    pub width: f64,
    /// 自由流限速（m/s）。
    pub speed: f64,
    /// 是否加速车道。
    pub acceleration: bool,
    /// 所属信控节点编号（`0` = 无）。
    pub node_id: i32,
    /// 车道中心线长度（米）。
    pub length: f64,
}

/// 选中路段的检查器报告。
#[derive(Debug, Clone, PartialEq)]
pub struct RoadReport {
    /// 路段编号。
    pub edge: i32,
    /// 路线名。
    pub name: String,
    /// 几何长（米）。
    pub length: f64,
    /// 总宽（米）。
    pub width: f64,
    /// 自由流速度（m/s）。
    pub speed_limit: f64,
    /// 各车道摘要（按 `no` 升序）。
    pub lanes: Vec<LaneSummary>,
}

/// 一个相位的静态摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhaseSummary {
    /// 相位号。
    pub phase_no: i32,
    /// 相位名。
    pub phase_name: String,
    /// 相位状态串（如 `"GGG"`）。
    pub phase_state: String,
    /// 下一相位号。
    pub next_phase: i32,
    /// 相位时长（秒）。
    pub duration: i32,
}

/// 信控节点的运行期状态摘要（帧未到 ⇒ `None`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignalRuntime {
    /// 当前相位号（`0` = 无）。
    pub phase: i32,
    /// 当前相位时长（秒）。
    pub phase_duration: i32,
    /// 当前相位的下一相位号。
    pub next_phase: i32,
    /// 相位环总时长（秒）。
    pub cycle_time: i32,
    /// 各灯位 `(link_index, 灯色)`。
    pub lights: Vec<(i32, String)>,
}

/// 选中信号灯节点的检查器报告。
#[derive(Debug, Clone, PartialEq)]
pub struct SignalReport {
    /// 节点编号。
    pub node_id: i32,
    /// 静态相位环总时长（秒）。
    pub cycle_time: i32,
    /// 相位偏移（秒）。
    pub offset: i32,
    /// 各相位（按 `phase_no` 升序）。
    pub phases: Vec<PhaseSummary>,
    /// 运行期状态（帧侧有该节点时）。
    pub runtime: Option<SignalRuntime>,
}

/// 选中 NMV 的检查器报告。
#[derive(Debug, Clone, PartialEq)]
pub struct NmvReport {
    /// NMV 个体 id。
    pub id: i32,
    /// 类型 id（1=Young / 2=Middle / 3=Old）。
    pub type_id: i32,
    /// 位置。
    pub x: f64,
    /// 位置。
    pub y: f64,
    /// 朝向（度）。
    pub angle: f64,
    /// 速度（m/s）。
    pub speed: f64,
    /// 是否外部控制。
    pub external_controlled: bool,
}

/// 主 RSU 的检查器报告。
#[derive(Debug, Clone, PartialEq)]
pub struct RsuReport {
    /// RSU 名。
    pub name: String,
    /// 覆盖半径（米）。
    pub radius: f64,
    /// 所属路段编号。
    pub road_no: i32,
    /// 是否启用。
    pub enabled: bool,
    /// 本路网是否有 VSL 控制区。
    pub has_vsl_zone: bool,
}

/// 选中采集点的检查器报告。
#[derive(Debug, Clone, PartialEq)]
pub struct CapturePointReport {
    /// 采集点编号。
    pub id: i32,
    /// 采集点名。
    pub name: String,
    /// 所属路段编号。
    pub road_no: i32,
    /// 所属车道号。
    pub lane_no: i32,
    /// 纵向位置（米）。
    pub location: f64,
    /// 当前秒车辆数（帧侧无该检测器 ⇒ `None`）。
    pub vehicle_num: Option<i32>,
    /// 当前秒平均速度（m/s；无样本或帧侧无该检测器 ⇒ `None`）。
    pub average_speed: Option<f64>,
}

/// 检查器报告（按目标类型分派）。
#[derive(Debug, Clone, PartialEq)]
pub enum InspectorReport {
    /// 车辆。
    Vehicle(VehicleReport),
    /// 非机动车。
    Nmv(NmvReport),
    /// 路段。
    Road(RoadReport),
    /// 信号灯节点。
    Signal(SignalReport),
    /// 主 RSU。
    Rsu(RsuReport),
    /// 数据采集点。
    CapturePoint(CapturePointReport),
}

fn find_vehicle<'a>(frame: &'a FrameView, id: &str) -> Option<&'a VehicleFrame> {
    frame.vehicles.iter().find(|v| v.id == id)
}

/// 地图定位与高亮共用世界坐标。路段取第一条可用中心线的弧长中点。
pub(crate) fn target_anchor(
    target: &Target,
    view: Option<&StaticView>,
    frame: Option<&FrameView>,
) -> Option<[f64; 2]> {
    let point = match target {
        Target::Vehicle(id) => {
            let v = find_vehicle(frame?, id)?;
            [v.x, v.y]
        }
        Target::Nmv(id) => {
            let agent = frame?.nmv.iter().find(|a| a.id == *id)?;
            [agent.x, agent.y]
        }
        Target::Road(edge) => view?.roads.iter().find(|r| r.edge == *edge)?
            .lanes.iter().find_map(|lane| line_midpoint(&lane.centerline))?,
        Target::Signal(id) => view?.nodes.iter().find(|n| n.num == *id)?.position?,
        Target::CapturePoint(id) => {
            let view = view?;
            capture_point_world(view, view.capture_points.iter().find(|p| p.id == *id)?)?
        }
        Target::Rsu => rsu_anchor_world(view?)?,
    };
    point.iter().all(|x| x.is_finite()).then_some(point)
}

fn line_midpoint(points: &[[f64; 2]]) -> Option<[f64; 2]> {
    let length = crate::render::polyline_length(points);
    if length > 0.0 && length.is_finite() {
        crate::render::polyline_point_at(points, length * 0.5)
    } else {
        None
    }
}

fn find_type<'a>(static_view: &'a StaticView, type_id: i32) -> Option<&'a VehicleTypeView> {
    static_view.vehicle_types.iter().find(|t| t.id == type_id)
}

fn find_connector<'a>(static_view: &'a StaticView, conn: ConnRef) -> Option<&'a ConnectorView> {
    static_view.connectors.iter().find(|c| {
        c.from_edge == conn.from_edge
            && c.from_lane == conn.from_lane
            && c.to_edge == conn.to_edge
            && c.to_lane == conn.to_lane
    })
}

/// 由选中目标生成检查器报告；非车辆目标在静态视图/帧里找不到时返回 `None`。
///
/// 车辆：`present == false` 时仍返回报告（保留 `id`，供界面显示「不在当前帧」）。
pub fn inspector_report(
    target: &Target,
    static_view: Option<&StaticView>,
    frame: Option<&FrameView>,
) -> Option<InspectorReport> {
    match target {
        Target::Vehicle(id) => {
            let vehicle = frame.and_then(|f| find_vehicle(f, id)).cloned();
            let type_class = vehicle.as_ref().and_then(|v| {
                static_view
                    .and_then(|s| find_type(s, v.type_id))
                    .map(|t| t.class_name.clone())
            });
            let connector = vehicle
                .as_ref()
                .and_then(|v| v.conn)
                .and_then(|c| {
                    static_view
                        .and_then(|s| find_connector(s, c))
                        .map(|view| ConnectorInfo {
                            node_id: view.node_id,
                            link_index: view.link_index,
                            kind: view.kind.clone(),
                            length: view.length,
                            speed: view.speed,
                        })
                });
            Some(InspectorReport::Vehicle(VehicleReport {
                id: id.clone(),
                present: vehicle.is_some(),
                vehicle,
                type_class,
                connector,
            }))
        }
        Target::Nmv(id) => {
            let agent = frame?.nmv.iter().find(|a| a.id == *id)?;
            Some(InspectorReport::Nmv(NmvReport {
                id: agent.id,
                type_id: agent.type_id,
                x: agent.x,
                y: agent.y,
                angle: agent.angle,
                speed: agent.speed,
                external_controlled: agent.external_controlled,
            }))
        }
        Target::Road(edge) => {
            let road = static_view?.roads.iter().find(|r| r.edge == *edge)?;
            Some(InspectorReport::Road(RoadReport {
                edge: road.edge,
                name: road.name.clone(),
                length: road.length,
                width: road.width,
                speed_limit: road.speed_limit,
                lanes: road
                    .lanes
                    .iter()
                    .map(|lane| LaneSummary {
                        no: lane.no,
                        width: lane.width,
                        speed: lane.speed,
                        acceleration: lane.acceleration,
                        node_id: lane.node_id,
                        length: crate::render::polyline_length(&lane.centerline),
                    })
                    .collect(),
            }))
        }
        Target::Signal(node_id) => {
            let signal = static_view?
                .signals
                .iter()
                .find(|s| s.node_id == *node_id)?;
            let runtime = frame
                .and_then(|f| f.signals.iter().find(|s| s.node_id == *node_id))
                .map(|state| SignalRuntime {
                    phase: state.phase,
                    phase_duration: state.phase_duration,
                    next_phase: state.next_phase,
                    cycle_time: state.cycle_time,
                    lights: state
                        .lights
                        .iter()
                        .map(|light| (light.link_index, light.light.clone()))
                        .collect(),
                });
            Some(InspectorReport::Signal(SignalReport {
                node_id: signal.node_id,
                cycle_time: signal.cycle_time,
                offset: signal.offset,
                phases: signal
                    .phases
                    .iter()
                    .map(|phase| PhaseSummary {
                        phase_no: phase.phase_no,
                        phase_name: phase.phase_name.clone(),
                        phase_state: phase.phase_state.clone(),
                        next_phase: phase.next_phase,
                        duration: phase.duration,
                    })
                    .collect(),
                runtime,
            }))
        }
        Target::Rsu => {
            let rsu = static_view?.rsu.as_ref()?;
            Some(InspectorReport::Rsu(RsuReport {
                name: rsu.name.clone(),
                radius: rsu.radius,
                road_no: rsu.road_no,
                enabled: rsu.enabled,
                has_vsl_zone: rsu.has_vsl_zone,
            }))
        }
        Target::CapturePoint(id) => {
            let capture = static_view?
                .capture_points
                .iter()
                .find(|c| c.id == *id)?;
            let detector = frame.and_then(|f| f.detectors.iter().find(|d| d.id == *id));
            Some(InspectorReport::CapturePoint(CapturePointReport {
                id: capture.id,
                name: capture.name.clone(),
                road_no: capture.road_no,
                lane_no: capture.lane_no,
                location: capture.location,
                vehicle_num: detector.map(|d| d.vehicle_num),
                average_speed: detector.and_then(|d| d.average_speed),
            }))
        }
    }
}

/// 画右侧检查器面板（无选中时给提示；选中但不在当前帧时给状态说明）。
pub fn inspector_ui(ui: &mut egui::Ui, report: Option<&InspectorReport>) {
    ui.heading("对象检查器");
    let Some(report) = report else {
        ui.label("点击地图上的车辆 / NMV / 路段 / 信号灯 / 采集点 / RSU 查看状态");
        return;
    };
    let row = |ui: &mut egui::Ui, key: &str, value: String| {
        ui.label(key);
        ui.label(value);
        ui.end_row();
    };
    match report {
        InspectorReport::Vehicle(report) => {
            if !report.present {
                ui.label(format!("选中: {}", report.id));
                ui.colored_label(
                    egui::Color32::from_rgb(230, 190, 100),
                    "不在当前帧（已离网或尚未到达）",
                );
                return;
            }
            let Some(v) = &report.vehicle else {
                return;
            };
            egui::Grid::new("inspector_grid")
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    row(ui, "类型", "车辆".to_string());
                    row(ui, "id", v.id.clone());
                    row(
                        ui,
                        "车型",
                        match &report.type_class {
                            Some(class) => format!("{class} (#{})", v.type_id),
                            None => format!("#{}", v.type_id),
                        },
                    );
                    row(ui, "位置 (x, y)", format!("({:.2}, {:.2}) m", v.x, v.y));
                    row(ui, "航向", format!("{:.1}°", v.heading.to_degrees()));
                    row(ui, "速度", format!("{:.2} m/s", v.speed));
                    row(ui, "加速度", format!("{:.2} m/s²", v.accel));
                    row(ui, "车长 / 车宽", format!("{:.2} / {:.2} m", v.length, v.width));
                    row(ui, "路段 / 车道", format!("{} / {}", v.edge, v.lane));
                    row(ui, "里程 pos", format!("{:.2} m", v.pos));
                    row(
                        ui,
                        "连接器 conn",
                        match v.conn {
                            None => "无（在路段车道上）".to_string(),
                            Some(c) => format!(
                                "{} - {} → {} - {}",
                                c.from_edge, c.from_lane, c.to_edge, c.to_lane
                            ),
                        },
                    );
                    if let Some(c) = &report.connector {
                        row(
                            ui,
                            "连接器信息",
                            format!(
                                "节点 {} 灯位 {} {} 长 {:.2} m 限速 {:.2} m/s",
                                c.node_id, c.link_index, c.kind, c.length, c.speed
                            ),
                        );
                    }
                });
        }
        InspectorReport::Nmv(report) => {
            egui::Grid::new("inspector_grid").num_columns(2).striped(true).show(ui, |ui| {
                row(ui, "类型", "非机动车（NMV）".to_string());
                row(ui, "id", report.id.to_string());
                row(ui, "类型 id", report.type_id.to_string());
                row(ui, "位置 (x, y)", format!("({:.2}, {:.2}) m", report.x, report.y));
                row(ui, "朝向", format!("{:.1}°", report.angle));
                row(ui, "速度", format!("{:.2} m/s", report.speed));
                row(ui, "外部控制", if report.external_controlled { "是" } else { "否" }.to_string());
            });
        }
        InspectorReport::Road(report) => {
            egui::Grid::new("inspector_grid").num_columns(2).striped(true).show(ui, |ui| {
                row(ui, "类型", "路段".to_string());
                row(ui, "路段号", report.edge.to_string());
                row(ui, "名称", report.name.clone());
                row(ui, "几何长 / 总宽", format!("{:.2} / {:.2} m", report.length, report.width));
                row(ui, "自由流速度", format!("{:.2} m/s", report.speed_limit));
                row(ui, "车道数", report.lanes.len().to_string());
                for lane in &report.lanes {
                    row(
                        ui,
                        &format!("车道 {}", lane.no),
                        format!(
                            "宽 {:.2} m 限速 {:.2} m/s 长 {:.2} m{} 节点 {}",
                            lane.width,
                            lane.speed,
                            lane.length,
                            if lane.acceleration { " 加速" } else { "" },
                            lane.node_id
                        ),
                    );
                }
            });
        }
        InspectorReport::Signal(report) => {
            egui::Grid::new("inspector_grid").num_columns(2).striped(true).show(ui, |ui| {
                row(ui, "类型", "信号灯节点".to_string());
                row(ui, "节点", report.node_id.to_string());
                row(
                    ui,
                    "静态周期 / 偏移",
                    format!("{} s / {} s", report.cycle_time, report.offset),
                );
                row(ui, "相位数", report.phases.len().to_string());
                for phase in &report.phases {
                    row(
                        ui,
                        &format!("相位 {}", phase.phase_no),
                        format!(
                            "{} 状态 {} → 下一相位 {} 时长 {} s",
                            phase.phase_name, phase.phase_state, phase.next_phase, phase.duration
                        ),
                    );
                }
                match &report.runtime {
                    None => row(ui, "运行期", "帧未到".to_string()),
                    Some(runtime) => {
                        row(
                            ui,
                            "当前相位",
                            format!(
                                "{}（时长 {} s → 下一 {} / 周期 {} s）",
                                runtime.phase,
                                runtime.phase_duration,
                                runtime.next_phase,
                                runtime.cycle_time
                            ),
                        );
                        let lights = runtime
                            .lights
                            .iter()
                            .map(|(index, light)| format!("{index}:{light}"))
                            .collect::<Vec<_>>()
                            .join(" ");
                        row(ui, "灯位", if lights.is_empty() { "无".into() } else { lights });
                    }
                }
            });
        }
        InspectorReport::Rsu(report) => {
            egui::Grid::new("inspector_grid").num_columns(2).striped(true).show(ui, |ui| {
                row(ui, "类型", "RSU".to_string());
                row(ui, "名称", report.name.clone());
                row(ui, "覆盖半径", format!("{:.1} m", report.radius));
                row(ui, "所属路段", report.road_no.to_string());
                row(ui, "启用", if report.enabled { "是" } else { "否" }.to_string());
                row(
                    ui,
                    "VSL 控制区",
                    if report.has_vsl_zone { "有" } else { "无" }.to_string(),
                );
            });
        }
        InspectorReport::CapturePoint(report) => {
            egui::Grid::new("inspector_grid").num_columns(2).striped(true).show(ui, |ui| {
                row(ui, "类型", "数据采集点".to_string());
                row(ui, "编号", report.id.to_string());
                row(ui, "名称", report.name.clone());
                row(ui, "路段 / 车道", format!("{} / {}", report.road_no, report.lane_no));
                row(ui, "位置", format!("{:.2} m", report.location));
                row(
                    ui,
                    "当前秒车辆数",
                    match report.vehicle_num {
                        Some(num) => num.to_string(),
                        None => "帧未到 / 无该检测器".to_string(),
                    },
                );
                row(
                    ui,
                    "当前秒平均速度",
                    match report.average_speed {
                        Some(speed) => format!("{speed:.2} m/s"),
                        None => "—".to_string(),
                    },
                );
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};
    use liikesim_rs::sim::view::{
        Bounds, ConnectorView, FrameEvents, FrameView, SignalStateView, StaticView,
        VehicleTypeView, VIEW_SCHEMA_VERSION,
    };

    fn rect() -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))
    }

    fn vehicle(id: &str, x: f64, y: f64) -> VehicleFrame {
        VehicleFrame {
            id: id.to_string(),
            x,
            y,
            heading: 0.0,
            speed: 0.0,
            accel: 0.0,
            length: 4.0,
            width: 2.0,
            type_id: 1,
            edge: 1,
            lane: 1,
            pos: 0.0,
            conn: None,
        }
    }

    fn frame_with(vehicles: Vec<VehicleFrame>) -> FrameView {
        FrameView {
            schema_version: VIEW_SCHEMA_VERSION,
            seq: 0,
            sim_time: 0.0,
            vehicles,
            events: FrameEvents {
                departed: Vec::new(),
                arrived: Vec::new(),
            },
            signals: Vec::<SignalStateView>::new(),
            lane_overlays: Vec::new(),
            rsu: None,
            obstacles: Vec::new(),
            people: Vec::new(),
            detectors: Vec::new(),
            nmv: Vec::new(),
        }
    }

    fn static_with() -> StaticView {
        StaticView {
            schema_version: VIEW_SCHEMA_VERSION,
            dt: 0.1,
            end_time: 0.0,
            bounds: Bounds {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 100.0,
                max_y: 100.0,
            },
            roads: Vec::new(),
            connectors: vec![ConnectorView {
                from_edge: 1,
                from_lane: 2,
                to_edge: 3,
                to_lane: 4,
                node_id: 7,
                speed: 8.0,
                length: 12.5,
                link_index: 3,
                kind: "connection".to_string(),
                path: Vec::new(),
                control: None,
            }],
            nodes: Vec::new(),
            signals: Vec::new(),
            rsu: None,
            vehicle_types: vec![VehicleTypeView {
                id: 1,
                class_name: "Car".to_string(),
                max_speed: 30.0,
                length: 4.0,
                width: 2.0,
            }],
            capture_points: Vec::new(),
        }
    }

    /// 相机：屏幕中心 (400, 300) 对齐世界 (5, 0)，10 px/米。
    fn camera() -> Camera {
        Camera {
            center_x: 5.0,
            center_y: 0.0,
            scale: 10.0,
        }
    }

    #[test]
    fn distance_to_vehicle_is_zero_inside_and_grows_outside() {
        let v = vehicle("a", 0.0, 0.0);
        assert_eq!(distance_to_vehicle(&v, [0.0, 0.0]), Some(0.0));
        assert_eq!(distance_to_vehicle(&v, [1.5, 0.8]), Some(0.0));
        assert_eq!(distance_to_vehicle(&v, [2.0, 1.0]), Some(0.0));
        let d = distance_to_vehicle(&v, [3.0, 0.0]).expect("外部点");
        assert!((d - 1.0).abs() < 1e-12);
        let d = distance_to_vehicle(&v, [2.0, 2.0]).expect("角外点");
        assert!((d - 1.0).abs() < 1e-12);
        // heading=π/2：车长沿 y，点 (0, 3) 到矩形边界 1 m，点 (3, 0) 沿宽方向出界 2 m。
        let mut turned = vehicle("t", 0.0, 0.0);
        turned.heading = std::f64::consts::FRAC_PI_2;
        let d = distance_to_vehicle(&turned, [0.0, 3.0]).expect("车头方向");
        assert!((d - 1.0).abs() < 1e-12);
        let d = distance_to_vehicle(&turned, [3.0, 0.0]).expect("侧向");
        assert!((d - 2.0).abs() < 1e-12);
    }

    #[test]
    fn distance_to_vehicle_rejects_non_finite_and_degenerate() {
        let mut v = vehicle("a", 0.0, 0.0);
        assert_eq!(distance_to_vehicle(&v, [f64::NAN, 0.0]), None);
        v.x = f64::NAN;
        assert_eq!(distance_to_vehicle(&v, [0.0, 0.0]), None);
        let mut v = vehicle("a", 0.0, 0.0);
        v.length = 0.0;
        assert_eq!(distance_to_vehicle(&v, [0.0, 0.0]), None);
        let mut v = vehicle("a", 0.0, 0.0);
        v.width = -1.0;
        assert_eq!(distance_to_vehicle(&v, [0.0, 0.0]), None);
    }

    #[test]
    fn pick_vehicle_prefers_nearest_within_tolerance_and_skips_invalid() {
        let cam = camera();
        let frame = frame_with(vec![vehicle("a", 0.0, 0.0), vehicle("b", 10.0, 0.0)]);
        // 指针在 a 的车体上。
        assert_eq!(
            pick_vehicle(&cam, rect(), &frame, pos2(350.0, 300.0)).as_deref(),
            Some("a")
        );
        // 指针在 b 车头前 3 m 处（容差 14 px / 10 px·m⁻¹ = 1.4 m；b 中心世界 (10,0)，指针世界 (13,0)
        // → 到 b 前保险杠距离 1.0 m ≤ 1.4 m）。
        assert_eq!(
            pick_vehicle(&cam, rect(), &frame, pos2(480.0, 300.0)).as_deref(),
            Some("b")
        );
        // 指针世界 (14.5, 0) → 到 b 距离 2.5 m > 1.4 m → 未命中。
        assert_eq!(pick_vehicle(&cam, rect(), &frame, pos2(495.0, 300.0)), None);
        // 空帧与 NaN 指针。
        assert_eq!(pick_vehicle(&cam, rect(), &frame_with(Vec::new()), pos2(350.0, 300.0)), None);
        assert_eq!(
            pick_vehicle(&cam, rect(), &frame, pos2(f32::NAN, 300.0)),
            None
        );
        // 平距取 id 字典序小者（同位置两车，迭代序 a→b，仅严格更近才替换）。
        let tied = frame_with(vec![vehicle("a", 0.0, 0.0), vehicle("b", 0.0, 0.0)]);
        assert_eq!(
            pick_vehicle(&cam, rect(), &tied, pos2(350.0, 300.0)).as_deref(),
            Some("a")
        );
        // 非有限车辆被跳过，仍能选中另一辆。
        let mut bad = vehicle("0bad", 0.0, 0.0);
        bad.x = f64::INFINITY;
        let mixed = frame_with(vec![bad, vehicle("b", 10.0, 0.0)]);
        assert_eq!(
            pick_vehicle(&cam, rect(), &mixed, pos2(350.0, 300.0)),
            None,
            "坏车不参与，附近无好车"
        );
        assert_eq!(
            pick_vehicle(&cam, rect(), &mixed, pos2(400.0, 300.0)),
            None,
            "屏幕中心是世界 (5,0)，两车矩形（a 到 2、b 从 8 起）都够不着"
        );
        assert_eq!(
            pick_vehicle(&cam, rect(), &mixed, pos2(450.0, 300.0)).as_deref(),
            Some("b")
        );
    }

    fn static_objects() -> StaticView {
        use liikesim_rs::sim::view::{
            CapturePointView, LaneView, NodeView, RoadView, RsuView, SignalNodeView,
            SignalPhaseView,
        };
        let lane = LaneView {
            no: 1,
            width: 4.0,
            speed: 20.0,
            acceleration: false,
            node_id: 0,
            centerline: vec![[0.0, 0.0], [40.0, 0.0]],
            left_edge: vec![[0.0, 2.0], [40.0, 2.0]],
            right_edge: vec![[0.0, -2.0], [40.0, -2.0]],
            solid_left: Vec::new(),
            solid_right: Vec::new(),
        };
        let mut view = static_with();
        view.roads = vec![RoadView {
            edge: 1,
            name: "R1".to_string(),
            length: 40.0,
            width: 4.0,
            speed_limit: 20.0,
            lanes: vec![lane],
        }];
        view.nodes = vec![NodeView {
            num: 7,
            tl: 1,
            node_type: "signal".to_string(),
            position: Some([50.0, 0.0]),
        }];
        view.signals = vec![SignalNodeView {
            node_id: 7,
            cycle_time: 40,
            offset: 0,
            phases: vec![SignalPhaseView {
                phase_no: 1,
                phase_name: "东西".to_string(),
                phase_state: "GGG".to_string(),
                next_phase: 2,
                duration: 20,
            }],
        }];
        view.rsu = Some(RsuView {
            name: "RSU_1".to_string(),
            radius: 20.0,
            road_no: 1,
            enabled: true,
            has_vsl_zone: false,
            position: None,
        });
        view.capture_points = vec![CapturePointView {
            id: 9,
            name: "P9".to_string(),
            road_no: 1,
            lane_no: 1,
            location: 30.0,
        }];
        view
    }

    #[test]
    fn inspector_report_joins_type_and_connector_and_handles_absence() {
        let static_view = static_with();
        let mut v = vehicle("v1", 1.0, 2.0);
        v.conn = Some(ConnRef {
            from_edge: 1,
            from_lane: 2,
            to_edge: 3,
            to_lane: 4,
        });
        v.pos = -3.0;
        let frame = frame_with(vec![v]);

        let report = inspector_report(&Target::Vehicle("v1".into()), Some(&static_view), Some(&frame))
            .expect("车辆报告");
        let InspectorReport::Vehicle(report) = report else {
            panic!("应为车辆报告");
        };
        assert!(report.present);
        assert_eq!(report.type_class.as_deref(), Some("Car"));
        let conn = report.connector.expect("conn join 成功");
        assert_eq!(conn.node_id, 7);
        assert_eq!(conn.link_index, 3);
        assert_eq!(conn.kind, "connection");
        assert!((conn.length - 12.5).abs() < 1e-12);
        assert!((conn.speed - 8.0).abs() < 1e-12);
        assert_eq!(report.vehicle.expect("车辆快照").id, "v1");

        // 不在当前帧：保留 id，动态字段为空。
        let missing =
            inspector_report(&Target::Vehicle("ghost".into()), Some(&static_view), Some(&frame))
                .expect("车辆报告");
        let InspectorReport::Vehicle(missing) = missing else {
            panic!("应为车辆报告");
        };
        assert!(!missing.present);
        assert_eq!(missing.id, "ghost");
        assert!(missing.vehicle.is_none());
        assert!(missing.type_class.is_none());
        assert!(missing.connector.is_none());

        // 帧未到。
        let no_frame = inspector_report(&Target::Vehicle("v1".into()), Some(&static_view), None)
            .expect("车辆报告");
        let InspectorReport::Vehicle(no_frame) = no_frame else {
            panic!("应为车辆报告");
        };
        assert!(!no_frame.present);

        // conn: None → 不 join 连接器信息。
        let mut alone = vehicle("v2", 0.0, 0.0);
        alone.conn = None;
        let alone_frame = frame_with(vec![alone]);
        let report =
            inspector_report(&Target::Vehicle("v2".into()), Some(&static_view), Some(&alone_frame))
                .expect("车辆报告");
        let InspectorReport::Vehicle(report) = report else {
            panic!("应为车辆报告");
        };
        assert!(report.present);
        assert!(report.connector.is_none());

        // 静态视图缺失时类型/连接器信息为 None，但车辆本体仍可显示。
        let report =
            inspector_report(&Target::Vehicle("v1".into()), None, Some(&frame)).expect("车辆报告");
        let InspectorReport::Vehicle(report) = report else {
            panic!("应为车辆报告");
        };
        assert!(report.present);
        assert!(report.type_class.is_none());
        assert!(report.connector.is_none());
    }

    #[test]
    fn distance_to_polyline_measures_segments_and_rejects_degenerate() {
        let line = [[0.0, 0.0], [40.0, 0.0]];
        assert_eq!(distance_to_polyline(&line, [5.0, 3.0]), Some(3.0), "垂距");
        assert_eq!(distance_to_polyline(&line, [0.0, 0.0]), Some(0.0), "端点上");
        assert_eq!(
            distance_to_polyline(&line, [50.0, 0.0]),
            Some(10.0),
            "超出末端的投影 clamp 到端点"
        );
        assert_eq!(
            distance_to_polyline(&line, [-5.0, 0.0]),
            Some(5.0),
            "超出起点的投影 clamp 到端点"
        );
        // 折线拐角：点到两段中最近段。
        let bend = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
        assert_eq!(distance_to_polyline(&bend, [12.0, 2.0]), Some(2.0));
        // 退化/非有限 ⇒ None。
        assert_eq!(distance_to_polyline(&[], [0.0, 0.0]), None);
        assert_eq!(distance_to_polyline(&[[0.0, 0.0]], [0.0, 0.0]), None);
        assert_eq!(
            distance_to_polyline(&[[0.0, 0.0], [f64::NAN, 0.0]], [0.0, 0.0]),
            None
        );
        assert_eq!(distance_to_polyline(&line, [f64::NAN, 0.0]), None);
    }

    #[test]
    fn pick_target_prefers_vehicle_signal_road_capture_and_rsu() {
        let cam = camera(); // 屏幕中心 (400,300) = 世界 (5,0)，10 px/米
        let view = static_objects();
        let frame = frame_with(vec![vehicle("a", 0.0, 0.0)]);
        // 车辆优先：点在世界 (0,0)（车辆中心）。
        assert_eq!(
            pick_for_map(&cam, rect(), Some(&view), Some(&frame), pos2(350.0, 300.0), true),
            Some(Target::Road(1)),
            "编辑/分析可选中车辆下面的路段"
        );
        assert_eq!(
            pick_target(&cam, rect(), Some(&view), Some(&frame), pos2(350.0, 300.0)),
            Some(Target::Vehicle("a".into()))
        );
        // 信号灯节点：把节点放到世界 (5,0)（屏幕中心）验证节点优先于路段。
        let mut signal_view = view.clone();
        signal_view.nodes[0].position = Some([5.0, 0.0]);
        let no_vehicle = frame_with(Vec::new());
        assert_eq!(
            pick_target(&cam, rect(), Some(&signal_view), Some(&no_vehicle), pos2(400.0, 300.0)),
            Some(Target::Signal(7)),
            "节点位置命中（信号优先于路段）"
        );
        // 信号节点移远（世界 (90,0)），用于路段/采集点/RSU 拾取。
        let mut road_view = view.clone();
        road_view.nodes[0].position = Some([90.0, 0.0]);
        // 车道外但 RSU 圆内：世界 (20, 10) → 屏幕 (550, 200)。到中心线 10 m > 半宽 2 + 容差 1.4；
        // 采集点 (30,0) 距 14.1 m；信号 (90,0) 远；RSU 圆心 = 车道中点 (20,0)、半径 20 ⇒ RSU。
        assert_eq!(
            pick_target(&cam, rect(), Some(&road_view), Some(&no_vehicle), pos2(550.0, 200.0)),
            Some(Target::Rsu),
            "车道外但 RSU 圆内 ⇒ RSU"
        );
        // 采集点：世界 (30,0) → 屏幕 (650,300)；采集点优先于路段，便于点中标记。
        assert_eq!(
            pick_target(&cam, rect(), Some(&road_view), Some(&no_vehicle), pos2(650.0, 300.0)),
            Some(Target::CapturePoint(9)),
            "采集点标记优先于路段"
        );
        // 路段：世界 (5,0) → 屏幕 (400,300)；无采集点/信号/RSU 干扰 ⇒ 路段。
        let mut road_only = road_view.clone();
        road_only.capture_points.clear();
        road_only.rsu = None;
        assert_eq!(
            pick_target(&cam, rect(), Some(&road_only), Some(&no_vehicle), pos2(400.0, 300.0)),
            Some(Target::Road(1)),
            "世界 (5,0) 在路段中心线上"
        );
        // 路段容差含半车道宽：世界 (5, 3.0) → 屏幕 (400, 270)，到中心线 3.0 m ≤ 半宽 2 + 容差 1.4
        // 且 > 纯容差 1.4 ⇒ 仍命中路段（去掉半宽会变 None）；世界 (5, 3.5) → 屏幕 (400, 265) ⇒ 不命中。
        assert_eq!(
            pick_target(&cam, rect(), Some(&road_only), Some(&no_vehicle), pos2(400.0, 270.0)),
            Some(Target::Road(1)),
            "半车道宽计入容差"
        );
        assert_eq!(
            pick_target(&cam, rect(), Some(&road_only), Some(&no_vehicle), pos2(400.0, 265.0)),
            None,
            "超出半宽 + 容差"
        );
        // RSU 半径判定：世界 (45, 0) → 屏幕 (800, 300)；距锚点 (20,0) 25 m > 半径 20，距路段端点 5 m > 3.4
        // ⇒ None（把半径判定删掉会误选 RSU）。
        assert_eq!(
            pick_target(&cam, rect(), Some(&road_view), Some(&no_vehicle), pos2(800.0, 300.0)),
            None,
            "RSU 圆外不命中"
        );
        // 平距 tie：同位置两个采集点（9 与 8）取 id 小者 8。
        let mut tied_capture = road_view.clone();
        tied_capture.capture_points.push(liikesim_rs::sim::view::CapturePointView {
            id: 8,
            name: "P8".to_string(),
            road_no: 1,
            lane_no: 1,
            location: 30.0,
        });
        assert_eq!(
            pick_target(&cam, rect(), Some(&tied_capture), Some(&no_vehicle), pos2(650.0, 300.0)),
            Some(Target::CapturePoint(8)),
            "同位置采集点取编号小者"
        );
        // 把车道移开，单独验证采集点命中：车道在 y=50，采集点在 y=0（其位置由车道几何决定，
        // 因此改为车道 y=0、点选在采集点处且把路段几何移出容差不可行）——改用无路段的视图：
        let mut capture_only = view.clone();
        capture_only.roads.clear();
        capture_only.rsu = None;
        capture_only.signals.clear();
        // 无路段时 capture_point_world 无法定位（依赖路段车道）⇒ 采集点不命中。
        assert_eq!(
            pick_target(&cam, rect(), Some(&capture_only), Some(&no_vehicle), pos2(650.0, 300.0)),
            None
        );
        // 指针/相机非有限 ⇒ None。
        assert_eq!(
            pick_target(&cam, rect(), Some(&view), Some(&frame), pos2(f32::NAN, 300.0)),
            None
        );
        // 无静态视图且无车辆 ⇒ None。
        assert_eq!(
            pick_target(&cam, rect(), None, Some(&no_vehicle), pos2(400.0, 300.0)),
            None
        );
    }

    #[test]
    fn inspector_report_for_road_signal_rsu_and_capture_point() {
        use liikesim_rs::sim::view::{DetectorView, LinkLightView};
        let view = static_objects();
        // 路段
        let report = inspector_report(&Target::Road(1), Some(&view), None).expect("路段报告");
        let InspectorReport::Road(road) = report else {
            panic!("应为路段报告");
        };
        assert_eq!(road.edge, 1);
        assert_eq!(road.name, "R1");
        assert_eq!(road.lanes.len(), 1);
        assert_eq!(road.lanes[0].no, 1);
        assert!((road.lanes[0].length - 40.0).abs() < 1e-9);
        assert!((road.lanes[0].width - 4.0).abs() < 1e-12);
        // 不存在的路段 ⇒ None
        assert!(inspector_report(&Target::Road(99), Some(&view), None).is_none());

        // 信号灯节点（带运行期灯色）
        let mut frame = frame_with(Vec::new());
        frame.signals = vec![SignalStateView {
            node_id: 7,
            phase: 1,
            phase_duration: 20,
            next_phase: 2,
            cycle_time: 40,
            lights: vec![LinkLightView {
                link_index: 1,
                light: "green".to_string(),
            }],
        }];
        let report = inspector_report(&Target::Signal(7), Some(&view), Some(&frame)).expect("信号报告");
        let InspectorReport::Signal(signal) = report else {
            panic!("应为信号报告");
        };
        assert_eq!(signal.node_id, 7);
        assert_eq!(signal.cycle_time, 40);
        assert_eq!(signal.phases.len(), 1);
        assert_eq!(signal.phases[0].phase_state, "GGG");
        let runtime = signal.runtime.expect("运行期状态");
        assert_eq!(runtime.phase, 1);
        assert_eq!(runtime.lights, vec![(1, "green".to_string())]);
        // 帧未到 ⇒ runtime None
        let report = inspector_report(&Target::Signal(7), Some(&view), None).expect("信号报告");
        let InspectorReport::Signal(signal) = report else {
            panic!("应为信号报告");
        };
        assert!(signal.runtime.is_none());
        // 不存在的信号节点 ⇒ None
        assert!(inspector_report(&Target::Signal(99), Some(&view), Some(&frame)).is_none());

        // RSU
        let report = inspector_report(&Target::Rsu, Some(&view), None).expect("RSU 报告");
        let InspectorReport::Rsu(rsu) = report else {
            panic!("应为 RSU 报告");
        };
        assert_eq!(rsu.name, "RSU_1");
        assert_eq!(rsu.radius, 20.0);
        assert_eq!(rsu.road_no, 1);
        assert!(rsu.enabled);

        // 采集点（带当前秒检测器值）
        frame.detectors = vec![DetectorView {
            id: 9,
            road_no: 1,
            lane_no: 1,
            vehicle_num: 3,
            average_speed: Some(8.5),
        }];
        let report = inspector_report(&Target::CapturePoint(9), Some(&view), Some(&frame))
            .expect("采集点报告");
        let InspectorReport::CapturePoint(capture) = report else {
            panic!("应为采集点报告");
        };
        assert_eq!(capture.id, 9);
        assert_eq!(capture.name, "P9");
        assert_eq!((capture.road_no, capture.lane_no), (1, 1));
        assert_eq!(capture.vehicle_num, Some(3));
        assert_eq!(capture.average_speed, Some(8.5));
        // 帧侧无该检测器 / 帧未到 ⇒ None
        let no_detector = frame_with(Vec::new());
        let report = inspector_report(&Target::CapturePoint(9), Some(&view), Some(&no_detector))
            .expect("采集点报告");
        let InspectorReport::CapturePoint(capture) = report else {
            panic!("应为采集点报告");
        };
        assert!(capture.vehicle_num.is_none());
        assert!(capture.average_speed.is_none());
        let report = inspector_report(&Target::CapturePoint(9), Some(&view), None).expect("采集点报告");
        let InspectorReport::CapturePoint(capture) = report else {
            panic!("应为采集点报告");
        };
        assert!(capture.vehicle_num.is_none());
        // 不存在的采集点 ⇒ None
        assert!(inspector_report(&Target::CapturePoint(99), Some(&view), None).is_none());
    }

    #[test]
    fn target_anchors_follow_view_geometry_and_reject_missing_objects() {
        let view = static_objects();
        let frame = frame_with(vec![vehicle("v", 12.0, 7.0)]);
        let anchor = |t| target_anchor(&t, Some(&view), Some(&frame));
        assert_eq!(anchor(Target::Vehicle("v".into())), Some([12.0, 7.0]));
        assert_eq!(anchor(Target::Vehicle("gone".into())), None);
        assert_eq!(anchor(Target::Road(99)), None);
        assert_eq!(anchor(Target::Signal(99)), None);
        assert_eq!(anchor(Target::CapturePoint(99)), None);
        assert_eq!(anchor(Target::Rsu), rsu_anchor_world(&view));
        for t in [Target::Road(1), Target::CapturePoint(9), Target::Signal(7)] {
            assert!(anchor(t).is_some());
        }
        let bad = frame_with(vec![vehicle("v", f64::NAN, 7.0)]);
        assert_eq!(target_anchor(&Target::Vehicle("v".into()), None, Some(&bad)), None);
    }

    #[test]
    fn selection_clears_only_when_epoch_changes() {
        let mut selection = Selection::default();
        selection.sync_epoch(0);
        selection.select(Some(Target::Vehicle("v1".to_string())));
        selection.sync_epoch(0);
        assert_eq!(selection.selected(), Some("v1"), "同一 epoch 保留选中");
        assert_eq!(
            selection.target(),
            Some(&Target::Vehicle("v1".to_string())),
            "目标类型保留"
        );
        // 非车辆目标：selected() 返回 None，target() 保留。
        selection.select(Some(Target::Road(1)));
        assert_eq!(selection.selected(), None, "selected() 只返回车辆 id");
        assert_eq!(selection.target(), Some(&Target::Road(1)));
        selection.sync_epoch(1);
        assert_eq!(selection.target(), None, "epoch 变化清除选中");
        selection.select(Some(Target::Vehicle("v2".to_string())));
        selection.select(None);
        assert_eq!(selection.selected(), None);
    }

    #[test]
    fn inspector_ui_renders_all_states_headlessly() {
        let ctx = eframe::egui::Context::default();
        let static_view = static_with();
        let mut v = vehicle("v1", 1.0, 2.0);
        v.conn = Some(ConnRef {
            from_edge: 1,
            from_lane: 2,
            to_edge: 3,
            to_lane: 4,
        });
        let frame = frame_with(vec![v]);
        let present =
            inspector_report(&Target::Vehicle("v1".into()), Some(&static_view), Some(&frame))
                .expect("车辆报告");
        let absent =
            inspector_report(&Target::Vehicle("ghost".into()), Some(&static_view), Some(&frame))
                .expect("车辆报告");
        let objects = static_objects();
        let road = inspector_report(&Target::Road(1), Some(&objects), None).expect("路段报告");
        let signal = inspector_report(&Target::Signal(7), Some(&objects), None).expect("信号报告");
        let rsu = inspector_report(&Target::Rsu, Some(&objects), None).expect("RSU 报告");
        let capture =
            inspector_report(&Target::CapturePoint(9), Some(&objects), None).expect("采集点报告");
        // 带运行期灯色与当前秒检测器值的信号/采集点报告（覆盖 UI 的 Some 分支）。
        let mut live_frame = frame_with(Vec::new());
        live_frame.signals = vec![SignalStateView {
            node_id: 7,
            phase: 1,
            phase_duration: 20,
            next_phase: 2,
            cycle_time: 40,
            lights: vec![liikesim_rs::sim::view::LinkLightView {
                link_index: 1,
                light: "green".to_string(),
            }],
        }];
        live_frame.detectors = vec![liikesim_rs::sim::view::DetectorView {
            id: 9,
            road_no: 1,
            lane_no: 1,
            vehicle_num: 3,
            average_speed: Some(8.5),
        }];
        let live_signal = inspector_report(&Target::Signal(7), Some(&objects), Some(&live_frame))
            .expect("信号报告");
        let live_capture =
            inspector_report(&Target::CapturePoint(9), Some(&objects), Some(&live_frame))
                .expect("采集点报告");
        let _ = crate::run_ui_headless(&ctx, eframe::egui::RawInput::default(), |ui| {
            inspector_ui(ui, None);
            inspector_ui(ui, Some(&absent));
            inspector_ui(ui, Some(&present));
            // 连接器 join 缺失的形态（只有 conn 身份）。
            let bare = inspector_report(&Target::Vehicle("v1".into()), None, Some(&frame))
                .expect("车辆报告");
            inspector_ui(ui, Some(&bare));
            inspector_ui(ui, Some(&road));
            inspector_ui(ui, Some(&signal));
            inspector_ui(ui, Some(&rsu));
            inspector_ui(ui, Some(&capture));
            inspector_ui(ui, Some(&live_signal));
            inspector_ui(ui, Some(&live_capture));
        });
    }
}
