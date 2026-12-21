//! 点击选车与检查器模型（纯逻辑，可无窗口单测）。
//!
//! 拾取按**几何**：把指针的屏幕坐标反投影到世界坐标，算它到每辆车旋转矩形
//! （`x/y/heading/length/width`）的最近距离，取 ≤ 拾取半径（像素换算成米）的最近者。
//! 不做「屏幕中心点距离」的简化——放大后车长可达上百像素，点车头会被判成没点中。
//!
//! 检查器只读：不持有 `Simulator`，只从 `StaticView` / `FrameView` join（车型、连接器）。

use eframe::egui::{self, Pos2, Rect};

use liikesim_rs::sim::view::{
    ConnRef, ConnectorView, FrameView, StaticView, VehicleFrame, VehicleTypeView,
};

use crate::camera::Camera;

/// 拾取容差（屏幕像素）：指针到车辆矩形边界的距离不超过该值即算命中。
pub const PICK_RADIUS_PX: f64 = 14.0;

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

/// 选中态 + 所属 epoch：`sync_epoch` 在 epoch 变化（Reset / LoadNetwork）时清除选中。
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Selection {
    id: Option<String>,
    epoch: u64,
}

impl Selection {
    /// 当前选中车辆 id。
    pub fn selected(&self) -> Option<&str> {
        self.id.as_deref()
    }

    /// 设置选中（`None` = 取消选中）。
    pub fn select(&mut self, id: Option<String>) {
        self.id = id;
    }

    /// 与当前 epoch 对齐；epoch 变化即清除选中。
    pub fn sync_epoch(&mut self, epoch: u64) {
        if epoch != self.epoch {
            self.id = None;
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
pub struct InspectorReport {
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

fn find_vehicle<'a>(frame: &'a FrameView, id: &str) -> Option<&'a VehicleFrame> {
    frame.vehicles.iter().find(|v| v.id == id)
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

/// 由选中 id 生成检查器报告（`present == false` 时保留 `id`，供界面显示「不在当前帧」）。
pub fn inspector_report(
    selected_id: &str,
    static_view: Option<&StaticView>,
    frame: Option<&FrameView>,
) -> InspectorReport {
    let vehicle = frame.and_then(|f| find_vehicle(f, selected_id)).cloned();
    let type_class = vehicle.as_ref().and_then(|v| {
        static_view
            .and_then(|s| find_type(s, v.type_id))
            .map(|t| t.class_name.clone())
    });
    let connector = vehicle
        .as_ref()
        .and_then(|v| v.conn)
        .and_then(|c| {
            static_view.and_then(|s| find_connector(s, c)).map(|view| ConnectorInfo {
                node_id: view.node_id,
                link_index: view.link_index,
                kind: view.kind.clone(),
                length: view.length,
                speed: view.speed,
            })
        });
    InspectorReport {
        id: selected_id.to_string(),
        present: vehicle.is_some(),
        vehicle,
        type_class,
        connector,
    }
}

/// 画右侧检查器面板（无选中时给提示；选中但不在当前帧时给状态说明）。
pub fn inspector_ui(ui: &mut egui::Ui, report: Option<&InspectorReport>) {
    ui.heading("选车检查器");
    let Some(report) = report else {
        ui.label("点击地图上的车辆查看状态");
        return;
    };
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
            let row = |ui: &mut egui::Ui, key: &str, value: String| {
                ui.label(key);
                ui.label(value);
                ui.end_row();
            };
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

        let report = inspector_report("v1", Some(&static_view), Some(&frame));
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
        let missing = inspector_report("ghost", Some(&static_view), Some(&frame));
        assert!(!missing.present);
        assert_eq!(missing.id, "ghost");
        assert!(missing.vehicle.is_none());
        assert!(missing.type_class.is_none());
        assert!(missing.connector.is_none());

        // 帧未到。
        let no_frame = inspector_report("v1", Some(&static_view), None);
        assert!(!no_frame.present);

        // conn: None → 不 join 连接器信息。
        let mut alone = vehicle("v2", 0.0, 0.0);
        alone.conn = None;
        let alone_frame = frame_with(vec![alone]);
        let report = inspector_report("v2", Some(&static_view), Some(&alone_frame));
        assert!(report.present);
        assert!(report.connector.is_none());

        // 静态视图缺失时类型/连接器信息为 None，但车辆本体仍可显示。
        let report = inspector_report("v1", None, Some(&frame));
        assert!(report.present);
        assert!(report.type_class.is_none());
        assert!(report.connector.is_none());
    }

    #[test]
    fn selection_clears_only_when_epoch_changes() {
        let mut selection = Selection::default();
        selection.sync_epoch(0);
        selection.select(Some("v1".to_string()));
        selection.sync_epoch(0);
        assert_eq!(selection.selected(), Some("v1"), "同一 epoch 保留选中");
        selection.sync_epoch(1);
        assert_eq!(selection.selected(), None, "epoch 变化清除选中");
        selection.select(Some("v2".to_string()));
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
        let present = inspector_report("v1", Some(&static_view), Some(&frame));
        let absent = inspector_report("ghost", Some(&static_view), Some(&frame));
        let _ = crate::run_ui_headless(&ctx, eframe::egui::RawInput::default(), |ui| {
            inspector_ui(ui, None);
            inspector_ui(ui, Some(&absent));
            inspector_ui(ui, Some(&present));
            // 连接器 join 缺失的形态（只有 conn 身份）。
            let bare = inspector_report("v1", None, Some(&frame));
            inspector_ui(ui, Some(&bare));
        });
    }
}