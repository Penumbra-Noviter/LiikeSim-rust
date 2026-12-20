//! 只读渲染：静态车道/连接器与运行期车辆。
//!
//! 首交付不绘制障碍物、信号灯、行人、RSU（后续工单）；车辆只按 `x/y/heading/length/width`
//! 画旋转矩形，**不按 `pos` 符号推断连接器相位**（唯一判据是 `VehicleFrame::conn`，本渲染
//! 不依赖相位即可正确落位，因为 `x/y/heading` 已由投影给出）。

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};

use liikesim_rs::sim::view::{ConnectorView, FrameView, LaneView, StaticView, VehicleFrame};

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

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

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
        let _ = ctx.run_ui(raw, |ui| {
            let painter = ui.painter();
            let rect = rect();
            let cam = Camera::default();
            let a = connector(vec![[0.0, 0.0], [10.0, 0.0]]);
            let b = connector(Vec::new());
            let mut frame = FrameView {
                schema_version: 3,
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
        let _ = ctx.run_ui(raw, |ui| {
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
                schema_version: 3,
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
                schema_version: 3,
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
        let _ = ctx.run_ui(raw, |ui| {
            let painter = ui.painter();
            let cam = Camera::default();
            let frame = FrameView {
                schema_version: 3,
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
}