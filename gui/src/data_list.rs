//! 左下角数据列表（路网对象浏览器）：把 `StaticView` / `FrameView` 投影成只读表行，
//! 点击行经 `inspect::Target` 选中对象（联动右侧检查器）。
//!
//! 只读：不持有 `Simulator`、不改任何模型/仿真状态；空视图给空表。

use eframe::egui;

use liikesim_rs::sim::view::{FrameView, StaticView};

use crate::inspect::Target;

/// 底部面板页签。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    /// 事件日志（发车/到达）。
    #[default]
    Events,
    /// 路网对象数据列表。
    Objects,
}

/// 数据列表的一行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataRow {
    /// 分组标题（路段/车道/连接器/节点/信号/RSU/采集点/车辆）。
    pub section: &'static str,
    /// 行标识（编号 / 名称）。
    pub id: String,
    /// 行摘要文本。
    pub summary: String,
    /// 点击后选中的目标；`None` = 不可选（仅展示）。
    pub target: Option<Target>,
}

/// 把当前静态/帧视图投影成数据列表行（分组顺序固定：路段 → 车道 → 连接器 → 节点 → 信号 → RSU → 采集点 → 车辆）。
pub fn data_rows(static_view: Option<&StaticView>, frame: Option<&FrameView>) -> Vec<DataRow> {
    let mut rows = Vec::new();
    if let Some(view) = static_view {
        for road in &view.roads {
            rows.push(DataRow {
                section: "路段",
                id: road.edge.to_string(),
                summary: format!(
                    "{} 长{:.1}m 宽{:.1}m 限速{:.1}m/s 车道{}",
                    if road.name.is_empty() { "（无名）" } else { &road.name },
                    road.length,
                    road.width,
                    road.speed_limit,
                    road.lanes.len()
                ),
                target: Some(Target::Road(road.edge)),
            });
        }
        for road in &view.roads {
            for lane in &road.lanes {
                rows.push(DataRow {
                    section: "车道",
                    id: format!("{}/{}", road.edge, lane.no),
                    summary: format!(
                        "限速{:.1}m/s 宽{:.1}m{} 节点{}",
                        lane.speed,
                        lane.width,
                        if lane.acceleration { " 加速" } else { "" },
                        lane.node_id
                    ),
                    target: Some(Target::Road(road.edge)),
                });
            }
        }
        for connector in &view.connectors {
            rows.push(DataRow {
                section: "连接器",
                id: format!(
                    "{}-{}→{}-{}",
                    connector.from_edge,
                    connector.from_lane,
                    connector.to_edge,
                    connector.to_lane
                ),
                summary: format!(
                    "节点{} 灯位{} {} 长{:.1}m 限速{:.1}m/s",
                    connector.node_id,
                    connector.link_index,
                    connector.kind,
                    connector.length,
                    connector.speed
                ),
                target: None,
            });
        }
        for node in &view.nodes {
            let position = match node.position {
                Some(p) => format!("({:.1},{:.1})", p[0], p[1]),
                None => "无位置".to_string(),
            };
            let has_signal = view.signals.iter().any(|s| s.node_id == node.num);
            rows.push(DataRow {
                section: "节点",
                id: node.num.to_string(),
                summary: format!("tl={} 类型{} 位置{}", node.tl, node.node_type, position),
                target: has_signal.then_some(Target::Signal(node.num)),
            });
        }
        for signal in &view.signals {
            rows.push(DataRow {
                section: "信号",
                id: signal.node_id.to_string(),
                summary: format!(
                    "周期{}s 偏移{}s 相位{}",
                    signal.cycle_time,
                    signal.offset,
                    signal.phases.len()
                ),
                target: Some(Target::Signal(signal.node_id)),
            });
        }
        if let Some(rsu) = &view.rsu {
            rows.push(DataRow {
                section: "RSU",
                id: rsu.name.clone(),
                summary: format!(
                    "路段{} 半径{:.0}m {} VSL{}",
                    rsu.road_no,
                    rsu.radius,
                    if rsu.enabled { "启用" } else { "停用" },
                    if rsu.has_vsl_zone { "有" } else { "无" }
                ),
                target: Some(Target::Rsu),
            });
        }
        for capture in &view.capture_points {
            let (vehicle_num, average_speed) = frame
                .and_then(|f| f.detectors.iter().find(|d| d.id == capture.id))
                .map(|d| {
                    (
                        d.vehicle_num,
                        d.average_speed
                            .map(|v| format!("{v:.1}"))
                            .unwrap_or_else(|| "—".to_string()),
                    )
                })
                .unwrap_or((0, "—".to_string()));
            rows.push(DataRow {
                section: "采集点",
                id: capture.id.to_string(),
                summary: format!(
                    "{} 路段{}/车道{} 位置{:.1}m 当前{}辆 {}",
                    capture.name, capture.road_no, capture.lane_no, capture.location, vehicle_num, average_speed
                ),
                target: Some(Target::CapturePoint(capture.id)),
            });
        }
    }
    if let Some(frame) = frame {
        for vehicle in &frame.vehicles {
            rows.push(DataRow {
                section: "车辆",
                id: vehicle.id.clone(),
                summary: format!(
                    "路段{}/车道{} 速度{:.1}m/s 位置{:.1}m 长{:.1}m",
                    vehicle.edge, vehicle.lane, vehicle.speed, vehicle.pos, vehicle.length
                ),
                target: Some(Target::Vehicle(vehicle.id.clone())),
            });
        }
    }
    rows
}

/// 画数据列表：按 `section` 分组（标题带条数）；可选行用 `selectable_label`（当前选中高亮），
/// 不可选行用普通 `label`；返回本次点击的目标。
pub fn data_list_ui(
    ui: &mut egui::Ui,
    rows: &[DataRow],
    selected: Option<&Target>,
) -> Option<Target> {
    let mut clicked = None;
    egui::ScrollArea::vertical().show(ui, |ui| {
        if rows.is_empty() {
            ui.label("尚无路网数据");
            return;
        }
        let mut current: Option<&'static str> = None;
        for row in rows {
            if current != Some(row.section) {
                current = Some(row.section);
                let count = rows.iter().filter(|r| r.section == row.section).count();
                ui.add_space(2.0);
                ui.strong(format!("{}（{count}）", row.section));
            }
            let text = format!("{}  {}", row.id, row.summary);
            match &row.target {
                Some(target) => {
                    let is_selected = selected == Some(target);
                    if ui.selectable_label(is_selected, text).clicked() {
                        clicked = Some(target.clone());
                    }
                }
                None => {
                    ui.label(text);
                }
            }
        }
    });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};
    use liikesim_rs::sim::view::{
        Bounds, CapturePointView, DetectorView, FrameEvents, LaneView, NodeView, RoadView,
        RsuView, SignalNodeView, SignalPhaseView, StaticView, VehicleFrame, VIEW_SCHEMA_VERSION,
    };

    fn static_view() -> StaticView {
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
            roads: vec![RoadView {
                edge: 1,
                name: "R1".to_string(),
                length: 40.0,
                width: 4.0,
                speed_limit: 20.0,
                lanes: vec![LaneView {
                    no: 1,
                    width: 4.0,
                    speed: 20.0,
                    acceleration: false,
                    node_id: 0,
                    centerline: vec![[0.0, 0.0], [40.0, 0.0]],
                    left_edge: vec![],
                    right_edge: vec![],
                    solid_left: vec![],
                    solid_right: vec![],
                }],
            }],
            connectors: vec![],
            nodes: vec![
                NodeView {
                    num: 7,
                    tl: 1,
                    node_type: "signal".to_string(),
                    position: Some([5.0, 0.0]),
                },
                NodeView {
                    num: 9,
                    tl: 0,
                    node_type: "priority".to_string(),
                    position: None,
                },
            ],
            signals: vec![SignalNodeView {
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
            }],
            rsu: Some(RsuView {
                name: "RSU_1".to_string(),
                radius: 200.0,
                road_no: 1,
                enabled: true,
                has_vsl_zone: false,
                position: None,
            }),
            vehicle_types: vec![],
            capture_points: vec![CapturePointView {
                id: 9,
                name: "P9".to_string(),
                road_no: 1,
                lane_no: 1,
                location: 30.0,
            }],
        }
    }

    fn frame() -> FrameView {
        FrameView {
            schema_version: VIEW_SCHEMA_VERSION,
            seq: 0,
            sim_time: 0.0,
            vehicles: vec![VehicleFrame {
                id: "v1".to_string(),
                x: 0.0,
                y: 0.0,
                heading: 0.0,
                speed: 10.0,
                accel: 0.0,
                length: 4.0,
                width: 2.0,
                type_id: 1,
                edge: 1,
                lane: 1,
                pos: 12.0,
                conn: None,
            }],
            events: FrameEvents {
                departed: vec![],
                arrived: vec![],
            },
            signals: vec![],
            lane_overlays: vec![],
            rsu: None,
            obstacles: vec![],
            people: vec![],
            detectors: vec![DetectorView {
                id: 9,
                road_no: 1,
                lane_no: 1,
                vehicle_num: 3,
                average_speed: Some(8.5),
            }],
            nmv: vec![],
        }
    }

    #[test]
    fn data_rows_lists_objects_from_static_and_frame() {
        assert!(data_rows(None, None).is_empty());
        let view = static_view();
        let frame = frame();
        let rows = data_rows(Some(&view), Some(&frame));
        let sections: Vec<&str> = {
            let mut seen = Vec::new();
            for row in &rows {
                if seen.last() != Some(&row.section) {
                    seen.push(row.section);
                }
            }
            seen
        };
        assert_eq!(
            sections,
            vec!["路段", "车道", "节点", "信号", "RSU", "采集点", "车辆"],
            "分组顺序固定（无连接器时不出现连接器分组）"
        );
        // 路段行：target=Road(1)、摘要含长度/车道数。
        let road = rows.iter().find(|r| r.section == "路段").unwrap();
        assert_eq!(road.target, Some(Target::Road(1)));
        assert!(road.summary.contains("长40.0m") && road.summary.contains("车道1"), "{road:?}");
        // 车道行：target 也指向路段。
        let lane = rows.iter().find(|r| r.section == "车道").unwrap();
        assert_eq!(lane.id, "1/1");
        assert_eq!(lane.target, Some(Target::Road(1)));
        // 节点：有相位的节点 target=Signal(7)，无相位节点 target=None 且位置显示「无位置」。
        let node7 = rows.iter().find(|r| r.section == "节点" && r.id == "7").unwrap();
        assert_eq!(node7.target, Some(Target::Signal(7)));
        assert!(node7.summary.contains("(5.0,0.0)"), "{node7:?}");
        let node9 = rows.iter().find(|r| r.section == "节点" && r.id == "9").unwrap();
        assert_eq!(node9.target, None);
        assert!(node9.summary.contains("无位置"), "{node9:?}");
        // 信号 / RSU / 采集点 / 车辆。
        assert_eq!(
            rows.iter().find(|r| r.section == "信号").unwrap().target,
            Some(Target::Signal(7))
        );
        assert_eq!(
            rows.iter().find(|r| r.section == "RSU").unwrap().target,
            Some(Target::Rsu)
        );
        let capture = rows.iter().find(|r| r.section == "采集点").unwrap();
        assert_eq!(capture.target, Some(Target::CapturePoint(9)));
        assert!(
            capture.summary.contains("当前3辆 8.5"),
            "采集点摘要带当前秒检测器值: {capture:?}"
        );
        let vehicle = rows.iter().find(|r| r.section == "车辆").unwrap();
        assert_eq!(vehicle.id, "v1");
        assert_eq!(vehicle.target, Some(Target::Vehicle("v1".into())));
        // 无帧时采集点显示 0 辆 / —。
        let static_only = data_rows(Some(&view), None);
        let capture = static_only.iter().find(|r| r.section == "采集点").unwrap();
        assert!(capture.summary.contains("当前0辆 —"), "{capture:?}");
    }

    #[test]
    fn data_list_ui_click_returns_target_and_selection_paints_background() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let ctx = egui::Context::default();
        let view = static_view();
        let frame = frame();
        let rows = data_rows(Some(&view), Some(&frame));
        let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 400.0));
        let clicked: Rc<RefCell<Option<Target>>> = Rc::new(RefCell::new(None));
        let render = |raw: egui::RawInput, clicked: &Rc<RefCell<Option<Target>>>| {
            let _ = crate::run_ui_headless(&ctx, raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    if let Some(target) = data_list_ui(ui, &rows, None) {
                        *clicked.borrow_mut() = Some(target);
                    }
                });
            });
        };
        // 扫描 y 找到一行可选行，按下 + 释放模拟点击。
        let mut hit = None;
        'outer: for y in (8..380).step_by(4) {
            *clicked.borrow_mut() = None;
            let pos = pos2(40.0, y as f32);
            let mut raw = egui::RawInput::default();
            raw.screen_rect = Some(rect);
            raw.events = vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                },
            ];
            render(raw, &clicked);
            let mut raw = egui::RawInput::default();
            raw.screen_rect = Some(rect);
            raw.events = vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            }];
            render(raw, &clicked);
            if let Some(target) = clicked.borrow().clone() {
                hit = Some(target);
                break 'outer;
            }
        }
        assert!(hit.is_some(), "点击数据列表某行应返回其 target");
        // 选中行绘制选中背景：选中 Road(1) 比未选中多至少一个填充矩形。
        let count_fills = |selected: Option<Target>| -> usize {
            let mut raw = egui::RawInput::default();
            raw.screen_rect = Some(rect);
            let out = crate::run_ui_headless(&ctx, raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = data_list_ui(ui, &rows, selected.as_ref());
                });
            });
            fn count(shape: &egui::Shape, n: &mut usize) {
                match shape {
                    egui::Shape::Rect(r) if r.fill != egui::Color32::TRANSPARENT => *n += 1,
                    egui::Shape::Vec(v) => {
                        for s in v {
                            count(s, n);
                        }
                    }
                    _ => {}
                }
            }
            let mut n = 0;
            for clipped in &out.shapes {
                count(&clipped.shape, &mut n);
            }
            n
        };
        let unselected = count_fills(None);
        let selected = count_fills(Some(Target::Road(1)));
        assert!(
            selected > unselected,
            "选中行必须画出选中背景（is_selected 生效）：{selected} vs {unselected}"
        );
    }

    #[test]
    fn data_list_ui_renders_headlessly() {
        let ctx = egui::Context::default();
        let view = static_view();
        let frame = frame();
        let rows = data_rows(Some(&view), Some(&frame));
        let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 400.0));
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(rect);
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                assert_eq!(data_list_ui(ui, &rows, None), None, "无点击返回 None");
                let _ = data_list_ui(ui, &rows, Some(&Target::Road(1)));
                let _ = data_list_ui(ui, &[], None);
            });
        });
    }
}
