//! 只读渲染：静态车道/连接器与运行期车辆。
//!
//! 首交付不绘制障碍物、信号灯、行人、RSU（后续工单）；车辆只按 `x/y/heading/length/width`
//! 画旋转矩形，**不按 `pos` 符号推断连接器相位**（唯一判据是 `VehicleFrame::conn`，本渲染
//! 不依赖相位即可正确落位，因为 `x/y/heading` 已由投影给出）。

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};

use liikesim_rs::sim::view::{
    ConnectorView, FrameView, LaneView, NmvView, StaticView, VehicleFrame,
};

use crate::camera::Camera;

const LANE_FILL: Color32 = Color32::from_rgb(48, 52, 61);
const LANE_EDGE: Color32 = Color32::from_rgb(150, 156, 168);
const CONNECTOR_COLOR: Color32 = Color32::from_rgb(110, 132, 170);
const VEHICLE_FILL: Color32 = Color32::from_rgb(84, 170, 255);
const VEHICLE_STROKE: Color32 = Color32::from_rgb(16, 24, 36);
const VEHICLE_SELECTED_FILL: Color32 = Color32::from_rgb(255, 190, 70);
const VEHICLE_SELECTED_STROKE: Color32 = Color32::from_rgb(255, 255, 255);

/// 一次静态/车辆绘制实际提交的图元计数（用于测试与诊断）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DrawStats {
    /// 已绘制车道多边形数。
    pub lanes_filled: usize,
    /// 已绘制车道边界折线数。
    pub lane_edges: usize,
    /// 已绘制连接器折线数。
    pub connectors_drawn: usize,
    /// 因 `path.len() < 2` 或非有限坐标跳过的连接器数。
    pub connectors_skipped: usize,
    /// 已绘制车辆数。
    pub vehicles_drawn: usize,
    /// 因非有限/退化尺寸跳过的车辆数。
    pub vehicles_skipped: usize,
    /// 高亮绘制的选中车辆数（0 或 1；选中 id 不在当前帧时为 0）。
    pub vehicles_selected: usize,
    /// 已绘制的信号灯位圆点数。
    pub signals_drawn: usize,
    /// 因无对应灯位 / 非有限坐标跳过的信控连接器数。
    pub signals_skipped: usize,
}

fn finite_point(p: [f64; 2]) -> bool {
    p[0].is_finite() && p[1].is_finite()
}

fn project(cam: &Camera, rect: Rect, points: &[[f64; 2]]) -> Option<Vec<Pos2>> {
    if points.is_empty() || !points.iter().all(|p| finite_point(*p)) {
        return None;
    }
    Some(points.iter().map(|p| cam.world_to_screen(*p, rect)).collect())
}

/// 车道填充多边形：左边界正向 + 右边界反向；顶点不足或含非有限值时返回 `None`。
pub fn lane_polygon_points(
    cam: &Camera,
    rect: Rect,
    lane: &LaneView,
) -> Option<Vec<Pos2>> {
    if lane.left_edge.len() < 2 || lane.right_edge.len() < 2 {
        return None;
    }
    let mut points = Vec::with_capacity(lane.left_edge.len() + lane.right_edge.len());
    points.extend_from_slice(&lane.left_edge);
    points.extend(lane.right_edge.iter().rev().copied());
    let screen = project(cam, rect, &points)?;
    if screen.len() < 3 { None } else { Some(screen) }
}

/// 连接器显示折线；空 `path`（退化）返回 `None`（调用方跳过，不画假直线）。
pub fn connector_screen_points(
    cam: &Camera,
    rect: Rect,
    connector: &ConnectorView,
) -> Option<Vec<Pos2>> {
    if connector.path.len() < 2 {
        return None;
    }
    project(cam, rect, &connector.path)
}

/// 车辆旋转矩形的四个世界坐标角点（顺序：左前、右前、右后、左后）。
///
/// `heading` 为 `atan2(dy, dx)` 口径；长度沿车头方向、宽度沿法向。尺寸非正或非有限时返回 `None`。
pub fn vehicle_corners(vehicle: &VehicleFrame) -> Option<[[f64; 2]; 4]> {
    let values = [
        vehicle.x,
        vehicle.y,
        vehicle.heading,
        vehicle.length,
        vehicle.width,
    ];
    if !values.iter().all(|v| v.is_finite()) || vehicle.length <= 0.0 || vehicle.width <= 0.0 {
        return None;
    }
    let half_l = vehicle.length * 0.5;
    let half_w = vehicle.width * 0.5;
    let (sin_h, cos_h) = vehicle.heading.sin_cos();
    // 车头方向（forward）与左侧法向（left）。
    let fx = cos_h * half_l;
    let fy = sin_h * half_l;
    let lx = -sin_h * half_w;
    let ly = cos_h * half_w;
    let (x, y) = (vehicle.x, vehicle.y);
    Some([
        [x + fx + lx, y + fy + ly],
        [x + fx - lx, y + fy - ly],
        [x - fx - lx, y - fy - ly],
        [x - fx + lx, y - fy + ly],
    ])
}

/// 绘制静态视图（车道填充与边界、连接器折线）。不绘制节点/信号/RSU/障碍物/行人。
pub fn draw_static(
    painter: &Painter,
    cam: &Camera,
    rect: Rect,
    view: &StaticView,
) -> DrawStats {
    let mut stats = DrawStats::default();
    let edge_stroke = Stroke::new(1.0, LANE_EDGE);
    for road in &view.roads {
        for lane in &road.lanes {
            if let Some(points) = lane_polygon_points(cam, rect, lane) {
                painter.add(Shape::convex_polygon(points, LANE_FILL, Stroke::NONE));
                stats.lanes_filled += 1;
            }
            for edge in [&lane.left_edge, &lane.right_edge] {
                if let Some(points) = project(cam, rect, edge) {
                    if points.len() >= 2 {
                        painter.add(Shape::line(points, edge_stroke));
                        stats.lane_edges += 1;
                    }
                }
            }
        }
    }
    for connector in &view.connectors {
        match connector_screen_points(cam, rect, connector) {
            Some(points) => {
                painter.add(Shape::line(points, Stroke::new(1.2, CONNECTOR_COLOR)));
                stats.connectors_drawn += 1;
            }
            None => stats.connectors_skipped += 1,
        }
    }
    stats
}

/// 取帧侧某 `(node_id, link_index)` 的灯色串；找不到返回 `None`。
fn signal_light_for<'a>(frame: &'a FrameView, node_id: i32, link_index: i32) -> Option<&'a str> {
    frame
        .signals
        .iter()
        .find(|s| s.node_id == node_id)?
        .lights
        .iter()
        .find(|l| l.link_index == link_index)
        .map(|l| l.light.as_str())
}

/// 在信控连接器末端（`path.last()`）画灯位圆点（颜色取帧侧同 `(node_id, link_index)` 灯色）。
///
/// 只处理 `node_id > 0 && link_index > 0 && path.len() >= 2` 的连接器；帧侧找不到对应灯位
/// （无相位节点的 `lights` 为空）或末端坐标非有限时跳过并计入 `signals_skipped`，不画假灯。
pub fn draw_signals(
    painter: &Painter,
    cam: &Camera,
    rect: Rect,
    static_view: &StaticView,
    frame: &FrameView,
) -> DrawStats {
    let mut stats = DrawStats::default();
    for connector in &static_view.connectors {
        if connector.node_id <= 0 || connector.link_index <= 0 || connector.path.len() < 2 {
            continue;
        }
        let Some(light) = signal_light_for(frame, connector.node_id, connector.link_index) else {
            stats.signals_skipped += 1;
            continue;
        };
        let end = connector.path[connector.path.len() - 1];
        if !finite_point(end) {
            stats.signals_skipped += 1;
            continue;
        }
        let screen = cam.world_to_screen(end, rect);
        if !screen.x.is_finite() || !screen.y.is_finite() {
            stats.signals_skipped += 1;
            continue;
        }
        let color = crate::signals::light_color(light);
        painter.circle_filled(screen, 4.5, color);
        painter.circle_stroke(screen, 4.5, Stroke::new(1.0, VEHICLE_STROKE));
        stats.signals_drawn += 1;
    }
    stats
}

/// 绘制运行期车辆（只读），不区分选中态。返回绘制/跳过计数。
pub fn draw_vehicles(
    painter: &Painter,
    cam: &Camera,
    rect: Rect,
    view: &FrameView,
) -> DrawStats {
    draw_vehicles_selected(painter, cam, rect, view, None)
}

/// 绘制运行期车辆（只读），`selected` 命中的车辆用高亮填充/描边。
pub fn draw_vehicles_selected(
    painter: &Painter,
    cam: &Camera,
    rect: Rect,
    view: &FrameView,
    selected: Option<&str>,
) -> DrawStats {
    draw_vehicle_list(painter, cam, rect, &view.vehicles, selected)
}

/// 绘制一份车辆列表（当前帧原值或帧间平滑后的列表），`selected` 命中的车辆高亮。
pub fn draw_vehicle_list(
    painter: &Painter,
    cam: &Camera,
    rect: Rect,
    vehicles: &[VehicleFrame],
    selected: Option<&str>,
) -> DrawStats {
    let mut stats = DrawStats::default();
    for vehicle in vehicles {
        let Some(corners) = vehicle_corners(vehicle) else {
            stats.vehicles_skipped += 1;
            continue;
        };
        let Some(points) = project(cam, rect, &corners) else {
            stats.vehicles_skipped += 1;
            continue;
        };
        let is_selected = selected.is_some_and(|id| id == vehicle.id);
        if is_selected {
            stats.vehicles_selected += 1;
        }
        let (fill, stroke) = if is_selected {
            (VEHICLE_SELECTED_FILL, Stroke::new(2.2, VEHICLE_SELECTED_STROKE))
        } else {
            (VEHICLE_FILL, Stroke::new(1.0, VEHICLE_STROKE))
        };
        painter.add(Shape::convex_polygon(points, fill, stroke));
        stats.vehicles_drawn += 1;
    }
    stats
}

// ---------------------------------------------------------------------------
// 叠加层（P0 画布补全）：运行期覆盖层 / 障碍物 / 行人 / RSU / 采集点 / 标注
// ---------------------------------------------------------------------------

/// 画布叠加层开关（顶栏「图层/标注」菜单驱动；默认叠加层开、编号标注关）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayerOptions {
    /// 车道运行期覆盖层着色（封闭/限行/限速）。
    pub lane_overlays: bool,
    /// 障碍物（落石多边形）。
    pub obstacles: bool,
    /// 行人。
    pub people: bool,
    /// 非机动车（NMV）个体。
    pub nmv: bool,
    /// RSU 覆盖圆。
    pub rsu: bool,
    /// 数据采集点标记。
    pub capture_points: bool,
    /// 路段编号标注。
    pub route_numbers: bool,
    /// 连接器灯位号标注。
    pub connector_numbers: bool,
    /// 路口（节点）编号标注。
    pub node_numbers: bool,
    /// 比例尺长度（米）；`None` 不画。
    pub scale_m: Option<f64>,
}

impl Default for LayerOptions {
    fn default() -> Self {
        Self {
            lane_overlays: true,
            obstacles: true,
            people: true,
            nmv: true,
            rsu: true,
            capture_points: true,
            route_numbers: false,
            connector_numbers: false,
            node_numbers: false,
            scale_m: Some(50.0),
        }
    }
}

/// 一次叠加层绘制实际提交的图元计数（供诊断/测试）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OverlayStats {
    /// 已着色的车道覆盖层数。
    pub overlays_drawn: usize,
    /// 覆盖层引用的路段/车道在当前静态视图里找不到（跳过）。
    pub overlays_skipped: usize,
    /// 已绘制障碍物数。
    pub obstacles_drawn: usize,
    /// 坐标非有限/退化被跳过的障碍物数。
    pub obstacles_skipped: usize,
    /// 已绘制行人数。
    pub people_drawn: usize,
    /// 坐标非有限被跳过的行人数。
    pub people_skipped: usize,
    /// 已绘制非机动车（NMV）个体数。
    pub nmv_drawn: usize,
    /// 坐标或角度非有限被跳过的非机动车数。
    pub nmv_skipped: usize,
    /// 是否绘制了 RSU（0/1）。
    pub rsu_drawn: usize,
    /// RSU 存在但缺路段几何/半径非法（跳过）。
    pub rsu_skipped: usize,
    /// 已绘制采集点数。
    pub capture_points_drawn: usize,
    /// 缺路段/车道几何或位置非法的采集点数。
    pub capture_points_skipped: usize,
    /// 已绘制采集点实时值标签数（当前秒车辆数/平均速度）。
    pub detector_values_drawn: usize,
    /// 缺采集点几何/位置非法/帧侧无对应检测器的采集点数。
    pub detector_values_skipped: usize,
    /// 已绘制的路段编号标注数。
    pub route_labels: usize,
    /// 已绘制的连接器灯位号标注数。
    pub connector_labels: usize,
    /// 已绘制的路口（节点）编号标注数。
    pub node_labels: usize,
    /// 是否绘制了比例尺。
    pub scale_drawn: bool,
}

const OVERLAY_CLOSED: Color32 = Color32::from_rgba_premultiplied(110, 24, 24, 220);
const OVERLAY_SPEED: Color32 = Color32::from_rgba_premultiplied(96, 76, 20, 200);
const OVERLAY_BANNED: Color32 = Color32::from_rgba_premultiplied(72, 40, 104, 210);
const OBSTACLE_FILL: Color32 = Color32::from_rgba_premultiplied(150, 70, 20, 200);
const OBSTACLE_STROKE: Color32 = Color32::from_rgb(255, 168, 96);
const PERSON_COLOR: Color32 = Color32::from_rgb(80, 230, 200);
const NMV_COLOR: Color32 = Color32::from_rgb(190, 130, 255);
/// NMV 朝向短线在世界坐标中的长度（米）。
const NMV_DIRECTION_LEN: f64 = 2.0;
const RSU_COLOR: Color32 = Color32::from_rgb(120, 200, 255);
const CAPTURE_COLOR: Color32 = Color32::from_rgb(255, 230, 90);
const DETECTOR_VALUE_COLOR: Color32 = Color32::from_rgb(255, 240, 150);
const NODE_COLOR: Color32 = Color32::from_rgb(255, 80, 80);
const LABEL_COLOR: Color32 = Color32::from_rgb(210, 214, 224);

/// 沿折线按弧长取点（`dist <= 0` 取首点，超过总长取末点）；空/非有限返回 `None`。
pub fn polyline_point_at(points: &[[f64; 2]], dist: f64) -> Option<[f64; 2]> {
    if points.is_empty() || !dist.is_finite() {
        return None;
    }
    if !points.iter().all(|p| finite_point(*p)) {
        return None;
    }
    if points.len() == 1 {
        return Some(points[0]);
    }
    let mut remaining = dist.max(0.0);
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let seg = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        if seg <= 0.0 {
            continue;
        }
        if remaining <= seg {
            let t = remaining / seg;
            return Some([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
        remaining -= seg;
    }
    Some(points[points.len() - 1])
}

/// 折线总长（米）；非有限/单点时返回 0。
pub fn polyline_length(points: &[[f64; 2]]) -> f64 {
    points
        .windows(2)
        .map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            if !finite_point(a) || !finite_point(b) {
                0.0
            } else {
                ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
            }
        })
        .sum()
}

fn find_lane<'a>(view: &'a StaticView, edge: i32, lane_no: i32) -> Option<&'a LaneView> {
    view.roads
        .iter()
        .find(|road| road.edge == edge)?
        .lanes
        .iter()
        .find(|lane| lane.no == lane_no)
}

/// 画布上的采集点世界坐标（沿所属车道中心线按 `location` 弧长取点）；缺几何返回 `None`。
pub fn capture_point_world(view: &StaticView, capture: &liikesim_rs::sim::view::CapturePointView) -> Option<[f64; 2]> {
    let lane = find_lane(view, capture.road_no, capture.lane_no)?;
    polyline_point_at(&lane.centerline, capture.location)
}

/// 车道覆盖层着色：按 `(edge, lane)` 找到车道多边形并半透明填色。
/// 优先级：封闭（红）> 限行（紫）> 限速（琥珀）。
pub fn draw_lane_overlays(
    painter: &Painter,
    cam: &Camera,
    rect: Rect,
    view: &StaticView,
    frame: &FrameView,
) -> (usize, usize) {
    let (mut drawn, mut skipped) = (0usize, 0usize);
    for overlay in &frame.lane_overlays {
        let Some(lane) = find_lane(view, overlay.edge, overlay.lane) else {
            skipped += 1;
            continue;
        };
        let Some(points) = lane_polygon_points(cam, rect, lane) else {
            skipped += 1;
            continue;
        };
        let fill = if overlay.open == Some(false) {
            Some(OVERLAY_CLOSED)
        } else if overlay.banned_types.as_ref().is_some_and(|types| !types.is_empty()) {
            Some(OVERLAY_BANNED)
        } else if overlay.speed_limit.is_some() {
            Some(OVERLAY_SPEED)
        } else {
            None
        };
        let Some(fill) = fill else { continue };
        painter.add(Shape::convex_polygon(points, fill, Stroke::NONE));
        drawn += 1;
    }
    (drawn, skipped)
}

/// 障碍物（落石）：优先画轮廓多边形，轮廓不足 3 点退回中心圆点。
pub fn draw_obstacles(painter: &Painter, cam: &Camera, rect: Rect, frame: &FrameView) -> (usize, usize) {
    let (mut drawn, mut skipped) = (0usize, 0usize);
    for obstacle in &frame.obstacles {
        if obstacle.points.len() >= 3 {
            if let Some(points) = project(cam, rect, &obstacle.points) {
                painter.add(Shape::convex_polygon(
                    points,
                    OBSTACLE_FILL,
                    Stroke::new(1.4, OBSTACLE_STROKE),
                ));
                drawn += 1;
                continue;
            }
        }
        if finite_point(obstacle.center) {
            let screen = cam.world_to_screen(obstacle.center, rect);
            if screen.x.is_finite() && screen.y.is_finite() {
                painter.circle_filled(screen, 6.0, OBSTACLE_FILL);
                painter.circle_stroke(screen, 6.0, Stroke::new(1.2, OBSTACLE_STROKE));
                drawn += 1;
                continue;
            }
        }
        skipped += 1;
    }
    (drawn, skipped)
}

/// 行人：圆点 + 朝向速度短线（`vx/vy` 非零时）。
pub fn draw_people(painter: &Painter, cam: &Camera, rect: Rect, frame: &FrameView) -> (usize, usize) {
    let (mut drawn, mut skipped) = (0usize, 0usize);
    for person in &frame.people {
        if !(person.x.is_finite() && person.y.is_finite()) {
            skipped += 1;
            continue;
        }
        let screen = cam.world_to_screen([person.x, person.y], rect);
        if !(screen.x.is_finite() && screen.y.is_finite()) {
            skipped += 1;
            continue;
        }
        painter.circle_filled(screen, 4.5, PERSON_COLOR);
        painter.circle_stroke(screen, 4.5, Stroke::new(1.0, VEHICLE_STROKE));
        if person.vx.is_finite() && person.vy.is_finite() && (person.vx != 0.0 || person.vy != 0.0) {
            let tip = cam.world_to_screen([person.x + person.vx * 1.0, person.y + person.vy * 1.0], rect);
            if tip.x.is_finite() && tip.y.is_finite() && (tip.x - screen.x).abs() + (tip.y - screen.y).abs() > 0.5 {
                painter.line_segment([screen, tip], Stroke::new(1.2, PERSON_COLOR));
            }
        }
        drawn += 1;
    }
    (drawn, skipped)
}

/// NMV 朝向短线的世界坐标端点：`angle` 是**度**口径（内核/socket 同口径），长度 [`NMV_DIRECTION_LEN`] 米。
///
/// 拆成纯函数是为了让「度→弧度」换算可失败：只断言绘制计数无法区分度/弧度（45° 与 45 rad
/// 的屏幕偏移都 > 0.5 px，走同一分支）。
pub fn nmv_tip_world(agent: &NmvView) -> [f64; 2] {
    let rad = agent.angle.to_radians();
    [
        agent.x + rad.cos() * NMV_DIRECTION_LEN,
        agent.y + rad.sin() * NMV_DIRECTION_LEN,
    ]
}

/// 非机动车（NMV）：圆点 + 朝向短线（`angle` 为**度**口径，取速度方向）；外部控制个体加外圈。
///
/// 非有限 `x` / `y` / `angle` 或屏幕坐标非有限的个体跳过并计 skipped（不画假点）。
/// NMV 按类型着色：1=Young 绿、2=Middle 橙、3=Old 蓝，未知类型灰。
pub fn nmv_color(type_id: i32) -> Color32 {
    match type_id {
        1 => Color32::from_rgb(120, 220, 140),
        2 => Color32::from_rgb(255, 190, 90),
        3 => Color32::from_rgb(130, 170, 255),
        _ => NMV_COLOR,
    }
}

pub fn draw_nmv(painter: &Painter, cam: &Camera, rect: Rect, frame: &FrameView) -> (usize, usize) {
    let (mut drawn, mut skipped) = (0usize, 0usize);
    for agent in &frame.nmv {
        if !(agent.x.is_finite() && agent.y.is_finite() && agent.angle.is_finite()) {
            skipped += 1;
            continue;
        }
        let screen = cam.world_to_screen([agent.x, agent.y], rect);
        if !(screen.x.is_finite() && screen.y.is_finite()) {
            skipped += 1;
            continue;
        }
        let color = nmv_color(agent.type_id);
        painter.circle_filled(screen, 4.0, color);
        painter.circle_stroke(screen, 4.0, Stroke::new(1.0, VEHICLE_STROKE));
        if agent.external_controlled {
            painter.circle_stroke(screen, 6.5, Stroke::new(1.2, color));
        }
        // `angle` 是度口径；朝向短线端点由纯函数换算。
        let tip = cam.world_to_screen(nmv_tip_world(agent), rect);
        if tip.x.is_finite()
            && tip.y.is_finite()
            && (tip.x - screen.x).abs() + (tip.y - screen.y).abs() > 0.5
        {
            painter.line_segment([screen, tip], Stroke::new(1.2, color));
        }
        drawn += 1;
    }
    (drawn, skipped)
}

/// NMV 轨迹：按 id 画最近若干历史位置折线，颜色取当前帧类型。
pub fn draw_nmv_trails(
    painter: &Painter,
    cam: &Camera,
    rect: Rect,
    frame: &FrameView,
    trails: &std::collections::HashMap<i32, Vec<[f64; 2]>>,
) {
    for agent in &frame.nmv {
        let Some(points) = trails.get(&agent.id) else {
            continue;
        };
        if points.len() < 2 {
            continue;
        }
        let color = nmv_color(agent.type_id);
        for pair in points.windows(2) {
            if !(pair[0][0].is_finite()
                && pair[0][1].is_finite()
                && pair[1][0].is_finite()
                && pair[1][1].is_finite())
            {
                continue;
            }
            let a = cam.world_to_screen(pair[0], rect);
            let b = cam.world_to_screen(pair[1], rect);
            if a.is_finite() && b.is_finite() {
                painter.line_segment([a, b], Stroke::new(1.2, color));
            }
        }
    }
}

/// RSU 覆盖圆：以所属路段首条车道中心线中点为圆心、`radius` 按相机比例换算像素半径。
/// RSU 覆盖圆圆心（世界坐标）：原版不落盘精确坐标，本实现沿用「所属路段首条车道中点」近似。
///
/// 绘制（`draw_rsu`）与点击拾取（`inspect::pick_target`）共用本函数，避免两处近似漂移。
pub fn rsu_anchor_world(view: &StaticView) -> Option<[f64; 2]> {
    let rsu = view.rsu.as_ref()?;
    if !rsu.radius.is_finite() || rsu.radius <= 0.0 {
        return None;
    }
    if let Some(position) = rsu.position {
        if position[0].is_finite() && position[1].is_finite() {
            return Some(position);
        }
    }
    let road = view.roads.iter().find(|road| road.edge == rsu.road_no)?;
    let lane = road.lanes.first()?;
    let half = polyline_length(&lane.centerline) * 0.5;
    let anchor = polyline_point_at(&lane.centerline, half)?;
    (anchor[0].is_finite() && anchor[1].is_finite()).then_some(anchor)
}

pub fn draw_rsu(painter: &Painter, cam: &Camera, rect: Rect, view: &StaticView) -> (usize, usize) {
    let Some(rsu) = &view.rsu else {
        return (0, 0);
    };
    if !rsu.radius.is_finite() || rsu.radius <= 0.0 {
        return (0, 1);
    }
    let Some(anchor_world) = rsu_anchor_world(view) else {
        return (0, 1);
    };
    let center = cam.world_to_screen(anchor_world, rect);
    let radius_px = (rsu.radius * cam.effective_scale()) as f32;
    if !(center.x.is_finite() && center.y.is_finite() && radius_px.is_finite() && radius_px > 0.0) {
        return (0, 1);
    }
    painter.circle_stroke(center, radius_px, Stroke::new(1.5, RSU_COLOR));
    painter.circle_filled(center, 4.5, RSU_COLOR);
    painter.text(
        center + eframe::egui::vec2(6.0, -6.0),
        eframe::egui::Align2::LEFT_BOTTOM,
        &rsu.name,
        eframe::egui::FontId::proportional(11.0),
        RSU_COLOR,
    );
    (1, 0)
}

/// 数据采集点：在所属车道中心线的 `location` 处画菱形（旋转方块）标记。
pub fn draw_capture_points(painter: &Painter, cam: &Camera, rect: Rect, view: &StaticView) -> (usize, usize) {
    let (mut drawn, mut skipped) = (0usize, 0usize);
    for capture in &view.capture_points {
        let Some(world) = capture_point_world(view, capture) else {
            skipped += 1;
            continue;
        };
        let screen = cam.world_to_screen(world, rect);
        if !(screen.x.is_finite() && screen.y.is_finite()) {
            skipped += 1;
            continue;
        }
        let r = 4.5_f32;
        let diamond = vec![
            screen + eframe::egui::vec2(0.0, -r * 1.4),
            screen + eframe::egui::vec2(r, 0.0),
            screen + eframe::egui::vec2(0.0, r * 1.4),
            screen + eframe::egui::vec2(-r, 0.0),
        ];
        painter.add(Shape::convex_polygon(
            diamond,
            CAPTURE_COLOR,
            Stroke::new(1.0, VEHICLE_STROKE),
        ));
        painter.text(
            screen + eframe::egui::vec2(7.0, 0.0),
            eframe::egui::Align2::LEFT_CENTER,
            format!("{}", capture.id),
            eframe::egui::FontId::proportional(11.0),
            CAPTURE_COLOR,
        );
        drawn += 1;
    }
    (drawn, skipped)
}

/// 采集点实时值（当前秒车辆数 / 平均速度）：在采集点菱形下方显示 `"{n}辆 {v:.1}m/s"` 或 `"{n}辆 —"`。
///
/// 位置复用 `capture_point_world`；按 `id` 匹配 `frame.detectors`；缺几何/非有限坐标/帧侧无该检测器
/// 计入 skipped（不画假标签）。`average_speed` 为 `None` 或非有限时显示 `—`。
pub fn draw_detector_values(
    painter: &Painter,
    cam: &Camera,
    rect: Rect,
    view: &StaticView,
    frame: &FrameView,
) -> (usize, usize) {
    let (mut drawn, mut skipped) = (0usize, 0usize);
    for capture in &view.capture_points {
        let Some(detector) = frame.detectors.iter().find(|d| d.id == capture.id) else {
            skipped += 1;
            continue;
        };
        let Some(world) = capture_point_world(view, capture) else {
            skipped += 1;
            continue;
        };
        let screen = cam.world_to_screen(world, rect);
        if !(screen.x.is_finite() && screen.y.is_finite()) {
            skipped += 1;
            continue;
        }
        let text = match detector.average_speed {
            Some(avg) if avg.is_finite() => format!("{}辆 {avg:.1}m/s", detector.vehicle_num),
            _ => format!("{}辆 —", detector.vehicle_num),
        };
        painter.text(
            screen + eframe::egui::vec2(7.0, 12.0),
            eframe::egui::Align2::LEFT_CENTER,
            text,
            eframe::egui::FontId::proportional(11.0),
            DETECTOR_VALUE_COLOR,
        );
        drawn += 1;
    }
    (drawn, skipped)
}

/// 标注：路段编号（车道中心线中点）与连接器灯位号（连接器末端旁）。
/// 标注：路段编号（车道中心线中点）、连接器灯位号（连接器末端旁）与路口编号（`NodeView.position`）。
///
/// 返回 `(route_labels, connector_labels, node_labels)`；路口无位置（`position = None`）或非有限时跳过。
pub fn draw_labels(
    painter: &Painter,
    cam: &Camera,
    rect: Rect,
    view: &StaticView,
    options: &LayerOptions,
) -> (usize, usize, usize) {
    let (mut route_labels, mut connector_labels, mut node_labels) = (0usize, 0usize, 0usize);
    let font = eframe::egui::FontId::proportional(11.0);
    if options.route_numbers {
        for road in &view.roads {
            let Some(lane) = road.lanes.first() else { continue };
            let mid = polyline_length(&lane.centerline) * 0.5;
            let Some(world) = polyline_point_at(&lane.centerline, mid) else { continue };
            let screen = cam.world_to_screen(world, rect);
            if !(screen.x.is_finite() && screen.y.is_finite()) {
                continue;
            }
            painter.text(
                screen,
                eframe::egui::Align2::CENTER_CENTER,
                format!("{}", road.edge),
                font.clone(),
                LABEL_COLOR,
            );
            route_labels += 1;
        }
    }
    if options.connector_numbers {
        for connector in &view.connectors {
            if connector.link_index <= 0 || connector.path.len() < 2 {
                continue;
            }
            let Some(end) = connector.path.last().copied() else { continue };
            if !finite_point(end) {
                continue;
            }
            let screen = cam.world_to_screen(end, rect);
            if !(screen.x.is_finite() && screen.y.is_finite()) {
                continue;
            }
            painter.text(
                screen + eframe::egui::vec2(7.0, -7.0),
                eframe::egui::Align2::LEFT_BOTTOM,
                format!("{}", connector.link_index),
                font.clone(),
                CONNECTOR_COLOR,
            );
            connector_labels += 1;
        }
    }
    if options.node_numbers {
        for node in &view.nodes {
            let Some(position) = node.position else { continue };
            if !finite_point(position) {
                continue;
            }
            let screen = cam.world_to_screen(position, rect);
            if !(screen.x.is_finite() && screen.y.is_finite()) {
                continue;
            }
            painter.text(
                screen,
                eframe::egui::Align2::CENTER_CENTER,
                format!("{}", node.num),
                font.clone(),
                NODE_COLOR,
            );
            node_labels += 1;
        }
    }
    (route_labels, connector_labels, node_labels)
}

/// 比例尺：左下角画 `scale_m` 米长的标尺（屏幕像素 = 米 × 缩放）。
/// 长度超过画布宽度 60% 时返回 `false`（不画，避免退化成一条横贯的线）。
pub fn draw_scale_bar(painter: &Painter, cam: &Camera, rect: Rect, scale_m: f64) -> bool {
    if !scale_m.is_finite() || scale_m <= 0.0 {
        return false;
    }
    let length_px = (scale_m * cam.effective_scale()) as f32;
    if !length_px.is_finite() || length_px < 8.0 || length_px > rect.width() * 0.6 {
        return false;
    }
    let x0 = rect.left() + 16.0;
    let y = rect.bottom() - 18.0;
    let a = eframe::egui::pos2(x0, y);
    let b = eframe::egui::pos2(x0 + length_px, y);
    let stroke = Stroke::new(1.6, LABEL_COLOR);
    painter.line_segment([a, b], stroke);
    painter.line_segment([a, a + eframe::egui::vec2(0.0, -4.0)], stroke);
    painter.line_segment([b, b + eframe::egui::vec2(0.0, -4.0)], stroke);
    painter.text(
        a + eframe::egui::vec2(0.0, -6.0),
        eframe::egui::Align2::LEFT_BOTTOM,
        format!("{scale_m:.0} m"),
        eframe::egui::FontId::proportional(11.0),
        LABEL_COLOR,
    );
    true
}

/// 一次性绘制全部叠加层与标注（按图层顺序：覆盖层 → 采集点/RSU → 障碍物/行人/NMV → 采集点实时值 → 标注（路段/连接器/路口） → 比例尺）。
pub fn draw_overlays(
    painter: &Painter,
    cam: &Camera,
    rect: Rect,
    view: &StaticView,
    frame: Option<&FrameView>,
    options: &LayerOptions,
) -> OverlayStats {
    let mut stats = OverlayStats::default();
    if let Some(frame) = frame {
        if options.lane_overlays {
            let (drawn, skipped) = draw_lane_overlays(painter, cam, rect, view, frame);
            stats.overlays_drawn = drawn;
            stats.overlays_skipped = skipped;
        }
    }
    if options.capture_points {
        let (drawn, skipped) = draw_capture_points(painter, cam, rect, view);
        stats.capture_points_drawn = drawn;
        stats.capture_points_skipped = skipped;
    }
    if options.rsu {
        let (drawn, skipped) = draw_rsu(painter, cam, rect, view);
        stats.rsu_drawn = drawn;
        stats.rsu_skipped = skipped;
    }
    if let Some(frame) = frame {
        if options.obstacles {
            let (drawn, skipped) = draw_obstacles(painter, cam, rect, frame);
            stats.obstacles_drawn = drawn;
            stats.obstacles_skipped = skipped;
        }
        if options.people {
            let (drawn, skipped) = draw_people(painter, cam, rect, frame);
            stats.people_drawn = drawn;
            stats.people_skipped = skipped;
        }
        if options.nmv {
            let (drawn, skipped) = draw_nmv(painter, cam, rect, frame);
            stats.nmv_drawn = drawn;
            stats.nmv_skipped = skipped;
        }
        if options.capture_points {
            let (drawn, skipped) = draw_detector_values(painter, cam, rect, view, frame);
            stats.detector_values_drawn = drawn;
            stats.detector_values_skipped = skipped;
        }
    }
    let (route_labels, connector_labels, node_labels) = draw_labels(painter, cam, rect, view, options);
    stats.route_labels = route_labels;
    stats.connector_labels = connector_labels;
    stats.node_labels = node_labels;
    if let Some(scale_m) = options.scale_m {
        stats.scale_drawn = draw_scale_bar(painter, cam, rect, scale_m);
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};
    use liikesim_rs::sim::view::VIEW_SCHEMA_VERSION;

    fn rect() -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))
    }

    fn vehicle(heading: f64) -> VehicleFrame {
        VehicleFrame {
            id: "v1".to_string(),
            x: 10.0,
            y: 20.0,
            heading,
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

    fn connector(path: Vec<[f64; 2]>) -> ConnectorView {
        ConnectorView {
            from_edge: 1,
            from_lane: 1,
            to_edge: 2,
            to_lane: 1,
            node_id: 0,
            speed: 10.0,
            length: 5.0,
            link_index: 0,
            kind: "connection".to_string(),
            path,
            control: None,
        }
    }

    #[test]
    fn vehicle_corners_follow_heading_and_dimensions() {
        let corners = vehicle_corners(&vehicle(0.0)).expect("有效车辆");
        // heading=0：车头朝 +x，长度沿 x、宽度沿 y。
        let xs: Vec<f64> = corners.iter().map(|p| p[0]).collect();
        let ys: Vec<f64> = corners.iter().map(|p| p[1]).collect();
        let min_x = xs.iter().cloned().fold(f64::INFINITY, f64::min);
        let max_x = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let min_y = ys.iter().cloned().fold(f64::INFINITY, f64::min);
        let max_y = ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        assert!((max_x - min_x - 4.0).abs() < 1e-9);
        assert!((max_y - min_y - 2.0).abs() < 1e-9);
        assert!(((min_x + max_x) * 0.5 - 10.0).abs() < 1e-9);
        assert!(((min_y + max_y) * 0.5 - 20.0).abs() < 1e-9);

        // heading=π/2：车头朝 +y，长度与宽度互换投影范围。
        let corners = vehicle_corners(&vehicle(std::f64::consts::FRAC_PI_2)).expect("有效车辆");
        let xs: Vec<f64> = corners.iter().map(|p| p[0]).collect();
        let ys: Vec<f64> = corners.iter().map(|p| p[1]).collect();
        let min_x = xs.iter().cloned().fold(f64::INFINITY, f64::min);
        let max_x = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let min_y = ys.iter().cloned().fold(f64::INFINITY, f64::min);
        let max_y = ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        assert!((max_x - min_x - 2.0).abs() < 1e-9);
        assert!((max_y - min_y - 4.0).abs() < 1e-9);
    }

    #[test]
    fn vehicle_corners_reject_non_finite_or_degenerate() {
        let mut v = vehicle(0.0);
        v.x = f64::NAN;
        assert!(vehicle_corners(&v).is_none());
        let mut v = vehicle(0.0);
        v.length = 0.0;
        assert!(vehicle_corners(&v).is_none());
        let mut v = vehicle(0.0);
        v.width = -1.0;
        assert!(vehicle_corners(&v).is_none());
        let mut v = vehicle(f64::INFINITY);
        v.heading = f64::INFINITY;
        assert!(vehicle_corners(&v).is_none());
    }

    #[test]
    fn connector_with_empty_path_is_skipped() {
        let cam = Camera::default();
        assert!(connector_screen_points(&cam, rect(), &connector(Vec::new())).is_none());
        assert!(connector_screen_points(&cam, rect(), &connector(vec![[0.0, 0.0]])).is_none());
        let pts =
            connector_screen_points(&cam, rect(), &connector(vec![[0.0, 0.0], [10.0, 0.0]]))
                .expect("两顶点连接器应可绘制");
        assert_eq!(pts.len(), 2);
        assert!(connector_screen_points(
            &cam,
            rect(),
            &connector(vec![[0.0, 0.0], [f64::NAN, 0.0]])
        )
        .is_none());
    }

    #[test]
    fn lane_polygon_requires_both_edges() {
        let cam = Camera::default();
        let mut lane = LaneView {
            no: 1,
            width: 3.5,
            speed: 30.0,
            acceleration: false,
            node_id: 0,
            centerline: vec![[0.0, 0.0], [100.0, 0.0]],
            left_edge: vec![[0.0, 1.75], [100.0, 1.75]],
            right_edge: vec![[0.0, -1.75], [100.0, -1.75]],
            solid_left: Vec::new(),
            solid_right: Vec::new(),
        };
        assert!(lane_polygon_points(&cam, rect(), &lane).is_some());
        lane.right_edge.clear();
        assert!(lane_polygon_points(&cam, rect(), &lane).is_none());
    }

    #[test]
    fn draw_static_counts_connectors_and_vehicles_headlessly() {
        // egui 可在无窗口环境运行：用默认 Context 跑一帧拿到 Painter，验证计数与不 panic。
        let ctx = eframe::egui::Context::default();
        let raw = eframe::egui::RawInput::default();
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            let painter = ui.painter();
            let rect = rect();
            let cam = Camera::default();
            let a = connector(vec![[0.0, 0.0], [10.0, 0.0]]);
            let b = connector(Vec::new());
            let mut frame = FrameView {
                schema_version: VIEW_SCHEMA_VERSION,
                seq: 0,
                sim_time: 0.0,
                vehicles: vec![vehicle(0.0), {
                    let mut bad = vehicle(0.0);
                    bad.x = f64::NAN;
                    bad
                }],
                events: liikesim_rs::sim::view::FrameEvents {
                    departed: Vec::new(),
                    arrived: Vec::new(),
                },
                signals: Vec::new(),
                lane_overlays: Vec::new(),
                rsu: None,
                obstacles: Vec::new(),
                people: Vec::new(),
                detectors: Vec::new(),
                nmv: Vec::new(),
            };
            let vstats = draw_vehicles(painter, &cam, rect, &frame);
            assert_eq!(vstats.vehicles_drawn, 1);
            assert_eq!(vstats.vehicles_skipped, 1);
            assert_eq!(vstats.vehicles_selected, 0);
            frame.vehicles.clear();
            let _ = draw_vehicles(painter, &cam, rect, &frame);
            let _ = (&a, &b);
        });
    }

    #[test]
    fn draw_signals_marks_only_matched_link_lights_at_connector_endpoints() {
        use liikesim_rs::sim::view::{LinkLightView, SignalStateView};
        let ctx = eframe::egui::Context::default();
        let raw = eframe::egui::RawInput::default();
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            let painter = ui.painter();
            let cam = Camera::default();
            let mk_conn = |from_lane: i32, node_id: i32, link_index: i32, path: Vec<[f64; 2]>| {
                let mut c = connector(path);
                c.from_lane = from_lane;
                c.node_id = node_id;
                c.link_index = link_index;
                c
            };
            let static_view = StaticView {
                schema_version: VIEW_SCHEMA_VERSION,
                dt: 0.1,
                end_time: 0.0,
                bounds: liikesim_rs::sim::view::Bounds {
                    min_x: 0.0,
                    min_y: 0.0,
                    max_x: 20.0,
                    max_y: 20.0,
                },
                roads: Vec::new(),
                connectors: vec![
                    // 命中：节点 1 灯位 1 有绿灯。
                    mk_conn(1, 1, 1, vec![[0.0, 0.0], [10.0, 0.0]]),
                    // 节点 1 灯位 2 在帧侧不存在（lights 只有 1）→ 跳过。
                    mk_conn(2, 1, 2, vec![[0.0, 5.0], [10.0, 5.0]]),
                    // 节点 2 无相位（lights 空）→ 跳过。
                    mk_conn(3, 2, 1, vec![[0.0, 9.0], [10.0, 9.0]]),
                    // 非信控节点 / 无灯位 → 不参与计数。
                    mk_conn(4, 0, 0, vec![[0.0, 12.0], [10.0, 12.0]]),
                    // path 不足两顶点（退化）→ 不参与计数。
                    mk_conn(5, 1, 1, Vec::new()),
                    // 末端坐标非有限 → 跳过。
                    mk_conn(6, 1, 1, vec![[0.0, 15.0], [f64::NAN, 15.0]]),
                ],
                nodes: Vec::new(),
                signals: Vec::new(),
                rsu: None,
                vehicle_types: Vec::new(),
                capture_points: Vec::new(),
            };
            let frame = FrameView {
                schema_version: VIEW_SCHEMA_VERSION,
                seq: 0,
                sim_time: 0.0,
                vehicles: Vec::new(),
                events: liikesim_rs::sim::view::FrameEvents {
                    departed: Vec::new(),
                    arrived: Vec::new(),
                },
                signals: vec![
                    SignalStateView {
                        node_id: 1,
                        phase: 3,
                        phase_duration: 20,
                        next_phase: 1,
                        cycle_time: 50,
                        lights: vec![LinkLightView {
                            link_index: 1,
                            light: "green".to_string(),
                        }],
                    },
                    SignalStateView {
                        node_id: 2,
                        phase: 0,
                        phase_duration: 0,
                        next_phase: 0,
                        cycle_time: 0,
                        lights: Vec::new(),
                    },
                ],
                lane_overlays: Vec::new(),
                rsu: None,
                obstacles: Vec::new(),
                people: Vec::new(),
                detectors: Vec::new(),
                nmv: Vec::new(),
            };
            let stats = draw_signals(painter, &cam, rect(), &static_view, &frame);
            assert_eq!(stats.signals_drawn, 1, "只有节点 1 灯位 1 命中");
            assert_eq!(stats.signals_skipped, 3, "缺灯位 1 + 无相位 1 + 非有限末端 1");
        });
    }

    #[test]
    fn draw_vehicles_highlights_only_the_selected_id() {
        let ctx = eframe::egui::Context::default();
        let raw = eframe::egui::RawInput::default();
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            let painter = ui.painter();
            let cam = Camera::default();
            let frame = FrameView {
                schema_version: VIEW_SCHEMA_VERSION,
                seq: 0,
                sim_time: 0.0,
                vehicles: vec![vehicle(0.0), {
                    let mut v = vehicle(0.0);
                    v.id = "v2".to_string();
                    v.x = 30.0;
                    v
                }],
                events: liikesim_rs::sim::view::FrameEvents {
                    departed: Vec::new(),
                    arrived: Vec::new(),
                },
                signals: Vec::new(),
                lane_overlays: Vec::new(),
                rsu: None,
                obstacles: Vec::new(),
                people: Vec::new(),
                detectors: Vec::new(),
                nmv: Vec::new(),
            };
            let stats = draw_vehicles_selected(painter, &cam, rect(), &frame, Some("v1"));
            assert_eq!(stats.vehicles_drawn, 2);
            assert_eq!(stats.vehicles_selected, 1);
            let stats = draw_vehicles_selected(painter, &cam, rect(), &frame, Some("ghost"));
            assert_eq!(stats.vehicles_drawn, 2);
            assert_eq!(stats.vehicles_selected, 0);
            let stats = draw_vehicles_selected(painter, &cam, rect(), &frame, None);
            assert_eq!(stats.vehicles_selected, 0);
        });
    }

    fn overlay_static() -> StaticView {
        use liikesim_rs::sim::view::{
            CapturePointView, LaneView, RoadView, RsuView, StaticView,
        };
        let lane = LaneView {
            no: 1,
            width: 3.5,
            speed: 30.0,
            acceleration: false,
            node_id: 0,
            centerline: vec![[0.0, 0.0], [100.0, 0.0]],
            left_edge: vec![[0.0, 1.75], [100.0, 1.75]],
            right_edge: vec![[0.0, -1.75], [100.0, -1.75]],
            solid_left: Vec::new(),
            solid_right: Vec::new(),
        };
        StaticView {
            schema_version: VIEW_SCHEMA_VERSION,
            dt: 0.1,
            end_time: 0.0,
            bounds: liikesim_rs::sim::view::Bounds {
                min_x: 0.0,
                min_y: -50.0,
                max_x: 100.0,
                max_y: 50.0,
            },
            roads: vec![RoadView {
                edge: 1,
                name: "R1".to_string(),
                length: 100.0,
                width: 3.5,
                speed_limit: 30.0,
                lanes: vec![lane],
            }],
            connectors: vec![{
                let mut c = connector(vec![[0.0, 0.0], [10.0, 0.0]]);
                c.node_id = 1;
                c.link_index = 2;
                c
            }],
            nodes: Vec::new(),
            signals: Vec::new(),
            rsu: Some(RsuView {
                name: "RSU_1".to_string(),
                radius: 20.0,
                road_no: 1,
                enabled: true,
                has_vsl_zone: false,
                position: None,
            }),
            vehicle_types: Vec::new(),
            capture_points: vec![CapturePointView {
                id: 7,
                name: "P7".to_string(),
                road_no: 1,
                lane_no: 1,
                location: 50.0,
            }],
        }
    }

    #[test]
    fn polyline_point_at_interpolates_edges_and_rejects_bad_input() {
        let line = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]];
        let p = polyline_point_at(&line, 150.0).expect("折线内点");
        assert!((p[0] - 100.0).abs() < 1e-9 && (p[1] - 50.0).abs() < 1e-9, "{p:?}");
        assert_eq!(polyline_point_at(&line, -5.0), Some([0.0, 0.0]));
        assert_eq!(polyline_point_at(&line, 999.0), Some([100.0, 100.0]));
        assert!(polyline_point_at(&[], 1.0).is_none());
        assert!(polyline_point_at(&line, f64::NAN).is_none());
        assert!(polyline_point_at(&[[0.0, 0.0], [f64::NAN, 1.0]], 1.0).is_none());
        assert_eq!(polyline_length(&line), 200.0);
    }

    #[test]
    fn draw_overlays_counts_points_obstacles_people_rsu_labels_and_scale() {
        use liikesim_rs::sim::view::{
            FrameEvents, FrameView, LaneOverlayView, ObstacleView, PersonView,
        };
        let ctx = eframe::egui::Context::default();
        let raw = eframe::egui::RawInput::default();
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            let painter = ui.painter();
            let mut cam = Camera::default();
            let view = overlay_static();
            cam.fit(&view.bounds, rect(), 10.0);
            let frame = FrameView {
                schema_version: VIEW_SCHEMA_VERSION,
                seq: 0,
                sim_time: 0.0,
                vehicles: Vec::new(),
                events: FrameEvents { departed: Vec::new(), arrived: Vec::new() },
                signals: Vec::new(),
                lane_overlays: vec![
                    LaneOverlayView {
                        edge: 1,
                        lane: 1,
                        speed_limit: None,
                        open: Some(false),
                        banned_types: None,
                    },
                    // 不存在的车道 → skipped。
                    LaneOverlayView {
                        edge: 9,
                        lane: 1,
                        speed_limit: Some(10.0),
                        open: None,
                        banned_types: None,
                    },
                ],
                rsu: None,
                obstacles: vec![
                    ObstacleView {
                        id: "rock".to_string(),
                        obstacle_type: "落石".to_string(),
                        center: [30.0, 0.0],
                        points: vec![[29.0, 0.0], [31.0, 0.0], [30.0, 1.5]],
                    },
                    ObstacleView {
                        id: "bad".to_string(),
                        obstacle_type: "落石".to_string(),
                        center: [f64::NAN, 0.0],
                        points: Vec::new(),
                    },
                ],
                people: vec![
                    PersonView { id: 1, x: 20.0, y: 5.0, speed: 1.0, vx: 1.0, vy: 0.0 },
                    PersonView { id: 2, x: f64::INFINITY, y: 0.0, speed: 0.0, vx: 0.0, vy: 0.0 },
                ],
                detectors: Vec::new(),
                nmv: Vec::new(),
            };
            let options = LayerOptions {
                route_numbers: true,
                connector_numbers: true,
                scale_m: Some(20.0),
                ..LayerOptions::default()
            };
            let stats = draw_overlays(painter, &cam, rect(), &view, Some(&frame), &options);
            assert_eq!(stats.overlays_drawn, 1);
            assert_eq!(stats.overlays_skipped, 1);
            assert_eq!(stats.capture_points_drawn, 1);
            assert_eq!(stats.capture_points_skipped, 0);
            assert_eq!(stats.rsu_drawn, 1);
            assert_eq!(stats.obstacles_drawn, 1);
            assert_eq!(stats.obstacles_skipped, 1);
            assert_eq!(stats.people_drawn, 1);
            assert_eq!(stats.people_skipped, 1);
            assert_eq!(stats.route_labels, 1);
            assert_eq!(stats.connector_labels, 1);
            assert!(stats.scale_drawn, "20 m 比例尺在默认缩放下应绘制");

            // 全部关闭时不提交任何图元。
            let off = LayerOptions {
                lane_overlays: false,
                obstacles: false,
                people: false,
                nmv: false,
                rsu: false,
                capture_points: false,
                route_numbers: false,
                connector_numbers: false,
                node_numbers: false,
                scale_m: None,
            };
            let stats = draw_overlays(painter, &cam, rect(), &view, Some(&frame), &off);
            assert_eq!(stats, OverlayStats::default());
            // 无帧时静态侧（采集点/RSU/标注/比例尺）仍绘制，帧侧计数为 0。
            let stats = draw_overlays(painter, &cam, rect(), &view, None, &LayerOptions::default());
            assert_eq!(stats.capture_points_drawn, 1);
            assert_eq!(stats.rsu_drawn, 1);
            assert_eq!(stats.obstacles_drawn, 0);
            assert_eq!(stats.overlays_drawn, 0);
            assert!(stats.scale_drawn);
        });
    }

    #[test]
    fn nmv_tip_world_converts_degrees_to_radians() {
        let mk = |angle: f64| NmvView {
            id: 1,
            x: 10.0,
            y: 20.0,
            angle,
            speed: 0.0,
            type_id: 1,
            external_controlled: false,
        };
        let p0 = nmv_tip_world(&mk(0.0));
        assert!(
            (p0[0] - 12.0).abs() < 1e-9 && (p0[1] - 20.0).abs() < 1e-9,
            "0° → +x 2 m，实得 {p0:?}"
        );
        let p90 = nmv_tip_world(&mk(90.0));
        assert!(
            (p90[0] - 10.0).abs() < 1e-9 && (p90[1] - 22.0).abs() < 1e-9,
            "90° → +y 2 m（若把度当弧度 90 rad ≈ 0.894 rad 会偏），实得 {p90:?}"
        );
        let p180 = nmv_tip_world(&mk(180.0));
        assert!(
            (p180[0] - 8.0).abs() < 1e-9 && (p180[1] - 20.0).abs() < 1e-9,
            "180° → -x 2 m，实得 {p180:?}"
        );
    }

    #[test]
    fn draw_nmv_draws_finite_agents_and_skips_non_finite() {
        use liikesim_rs::sim::view::{FrameEvents, FrameView, NmvView};
        let ctx = eframe::egui::Context::default();
        let raw = eframe::egui::RawInput::default();
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            let painter = ui.painter();
            let mut cam = Camera::default();
            let view = overlay_static();
            cam.fit(&view.bounds, rect(), 10.0);
            let mk = |agents: Vec<NmvView>| FrameView {
                schema_version: VIEW_SCHEMA_VERSION,
                seq: 0,
                sim_time: 0.0,
                vehicles: Vec::new(),
                events: FrameEvents { departed: Vec::new(), arrived: Vec::new() },
                signals: Vec::new(),
                lane_overlays: Vec::new(),
                rsu: None,
                obstacles: Vec::new(),
                people: Vec::new(),
                detectors: Vec::new(),
                nmv: agents,
            };
            let frame = mk(vec![
                NmvView {
                    id: 1,
                    x: 10.0,
                    y: 20.0,
                    angle: 45.0,
                    speed: 2.0,
                    type_id: 1,
                    external_controlled: false,
                },
                NmvView {
                    id: 2,
                    x: 30.0,
                    y: 20.0,
                    angle: 0.0,
                    speed: 2.0,
                    type_id: 2,
                    external_controlled: true,
                },
                NmvView {
                    id: 3,
                    x: f64::NAN,
                    y: 0.0,
                    angle: 0.0,
                    speed: 0.0,
                    type_id: 3,
                    external_controlled: false,
                },
                NmvView {
                    id: 4,
                    x: 10.0,
                    y: 10.0,
                    angle: f64::INFINITY,
                    speed: 0.0,
                    type_id: 1,
                    external_controlled: false,
                },
            ]);
            assert_eq!(
                draw_nmv(painter, &cam, rect(), &frame),
                (2, 2),
                "两个有效个体绘制；NaN 坐标与无穷角度各计一个 skipped"
            );
            assert_eq!(
                draw_nmv(painter, &cam, rect(), &mk(Vec::new())),
                (0, 0),
                "空列表不绘制也不跳过"
            );

            // 图层开关：默认开；关闭后不绘制 NMV（计数归零）。
            assert!(LayerOptions::default().nmv, "NMV 图层默认开启");
            let stats =
                draw_overlays(painter, &cam, rect(), &view, Some(&frame), &LayerOptions::default());
            assert_eq!((stats.nmv_drawn, stats.nmv_skipped), (2, 2));
            let off = LayerOptions {
                nmv: false,
                ..LayerOptions::default()
            };
            let stats = draw_overlays(painter, &cam, rect(), &view, Some(&frame), &off);
            assert_eq!((stats.nmv_drawn, stats.nmv_skipped), (0, 0));
        });
    }

    #[test]
    fn draw_labels_draws_node_numbers_and_skips_missing_or_non_finite() {
        use liikesim_rs::sim::view::NodeView;
        let ctx = eframe::egui::Context::default();
        let raw = eframe::egui::RawInput::default();
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            let painter = ui.painter();
            let mut cam = Camera::default();
            let mut view = overlay_static();
            view.nodes = vec![
                NodeView {
                    num: 1,
                    tl: 0,
                    node_type: "priority".into(),
                    position: Some([10.0, 0.0]),
                },
                NodeView {
                    num: 2,
                    tl: 1,
                    node_type: "priority".into(),
                    position: None,
                },
                NodeView {
                    num: 3,
                    tl: 0,
                    node_type: "priority".into(),
                    position: Some([f64::NAN, 0.0]),
                },
            ];
            cam.fit(&view.bounds, rect(), 10.0);
            let on = LayerOptions {
                node_numbers: true,
                ..LayerOptions::default()
            };
            let stats = draw_overlays(painter, &cam, rect(), &view, None, &on);
            assert_eq!(stats.node_labels, 1, "只有节点 1 有有限位置并绘制");
            // 直接调 draw_labels 验证三元组计数与开关。
            let (routes, connectors, nodes) = draw_labels(painter, &cam, rect(), &view, &on);
            assert_eq!((routes, connectors, nodes), (0, 0, 1));
            let off = LayerOptions {
                node_numbers: false,
                ..LayerOptions::default()
            };
            let stats = draw_overlays(painter, &cam, rect(), &view, None, &off);
            assert_eq!(stats.node_labels, 0, "开关关闭不画");
        });
    }

    #[test]
    fn draw_detector_values_renders_labels_and_respects_capture_layer() {
        use liikesim_rs::sim::view::{DetectorView, FrameEvents, FrameView};
        fn texts_of(shape: &eframe::egui::Shape, out: &mut Vec<String>) {
            match shape {
                eframe::egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                eframe::egui::Shape::Vec(v) => {
                    for s in v {
                        texts_of(s, out);
                    }
                }
                _ => {}
            }
        }
        let mk = |detectors: Vec<DetectorView>| FrameView {
            schema_version: VIEW_SCHEMA_VERSION,
            seq: 0,
            sim_time: 0.0,
            vehicles: Vec::new(),
            events: FrameEvents { departed: Vec::new(), arrived: Vec::new() },
            signals: Vec::new(),
            lane_overlays: Vec::new(),
            rsu: None,
            obstacles: Vec::new(),
            people: Vec::new(),
            detectors,
            nmv: Vec::new(),
        };
        let det = |id: i32, vehicle_num: i32, average_speed: Option<f64>| DetectorView {
            id,
            road_no: 1,
            lane_no: 1,
            vehicle_num,
            average_speed,
        };
        let ctx = eframe::egui::Context::default();
        let run = |frame: FrameView, options: LayerOptions| -> (OverlayStats, Vec<String>) {
            let mut raw = eframe::egui::RawInput::default();
            raw.screen_rect = Some(rect());
            let view = overlay_static();
            let mut cam = Camera::default();
            cam.fit(&view.bounds, rect(), 10.0);
            let mut stats = OverlayStats::default();
            let out = crate::run_ui_headless(&ctx, raw, |ui| {
                let painter = ui.painter();
                stats = draw_overlays(painter, &cam, rect(), &view, Some(&frame), &options);
            });
            let mut texts = Vec::new();
            for clipped in &out.shapes {
                texts_of(&clipped.shape, &mut texts);
            }
            (stats, texts)
        };
        // 命中：静态采集点 7 ↔ 帧侧检测器 7（多出的 99 不参与），标签文本逐字断言。
        let frame = mk(vec![det(7, 3, Some(8.26)), det(99, 1, None)]);
        let (stats, texts) = run(frame.clone(), LayerOptions::default());
        assert_eq!(
            (stats.detector_values_drawn, stats.detector_values_skipped),
            (1, 0)
        );
        assert!(
            texts.iter().any(|t| t == "3辆 8.3m/s"),
            "标签应为 `3辆 8.3m/s`，实得 {texts:?}"
        );
        // 均速 None → `—`（不是 -1.0 哨兵）。
        let none_frame = mk(vec![det(7, 4, None)]);
        let (_, texts) = run(none_frame, LayerOptions::default());
        assert!(texts.iter().any(|t| t == "4辆 —"), "实得 {texts:?}");
        assert!(
            !texts.iter().any(|t| t.contains("-1.0")),
            "不得用 -1.0 哨兵，实得 {texts:?}"
        );
        // id 不匹配（帧侧 8 ≠ 静态 7）→ skipped 且不画标签（钉住按 id 匹配而非取首个）。
        let mismatch = mk(vec![det(8, 9, Some(1.0))]);
        let (stats, texts) = run(mismatch, LayerOptions::default());
        assert_eq!(
            (stats.detector_values_drawn, stats.detector_values_skipped),
            (0, 1)
        );
        assert!(!texts.iter().any(|t| t.contains("9辆")), "实得 {texts:?}");
        // 关闭 capture_points 图层：计数归零且不画标签。
        let off = LayerOptions {
            capture_points: false,
            ..LayerOptions::default()
        };
        let (stats, texts) = run(frame, off);
        assert_eq!(
            (stats.detector_values_drawn, stats.detector_values_skipped),
            (0, 0)
        );
        assert!(!texts.iter().any(|t| t.contains("辆")), "实得 {texts:?}");
    }

    #[test]
    fn nmv_colors_distinguish_types_and_fall_back() {
        assert_ne!(nmv_color(1), nmv_color(2));
        assert_ne!(nmv_color(2), nmv_color(3));
        assert_eq!(nmv_color(99), NMV_COLOR);
    }
}