//! 信号灯与相位时钟面板模型（纯逻辑，可无窗口单测）。
//!
//! # 必须容忍静态/帧信号节点集不对称
//!
//! 两层投影的节点集**本来就不等**（见 `FrameView::signals` 文档）：
//! - `StaticView.signals` 只列**有相位**的节点（`&Network` 上的纯函数产物）；
//! - `FrameView.signals` 列**全部 `num > 0`** 的节点——无相位节点也在内，其
//!   `phase / phase_duration / next_phase / cycle_time` 全为 `0`、`lights` 为空。
//!
//! 面板取两者并集（按 `node_id` 升序）：帧侧独有节点显示「无相位环」而不丢弃；
//! 静态侧独有节点（帧未到 / 运行期不提供）显示静态相位个数与静态周期并注明「等待帧数据」。
//! 相位名一律按运行期 `phase` 号去静态 `phases` 里查，**查不到就是查不到**（不回落首个相位）。

use eframe::egui::{self, Color32};

use liikesim_rs::signal::Light;
use liikesim_rs::sim::view::{FrameView, StaticView};

/// 红灯色。
pub const LIGHT_RED: Color32 = Color32::from_rgb(255, 82, 82);
/// 黄灯色。
pub const LIGHT_YELLOW: Color32 = Color32::from_rgb(255, 196, 0);
/// 绿灯色。
pub const LIGHT_GREEN: Color32 = Color32::from_rgb(76, 217, 100);
/// 未知灯色 / 占位色。
pub const LIGHT_UNKNOWN: Color32 = Color32::from_rgb(140, 146, 156);

/// 灯色串 → 颜色：经 `Light::from_display_name` 消费 `Light` 类型（显示名唯一 owner 在
/// `src/signal.rs`），未知串回退 [`LIGHT_UNKNOWN`]。
pub fn light_color(light: &str) -> Color32 {
    match Light::from_display_name(light) {
        Some(Light::Red) => LIGHT_RED,
        Some(Light::Yellow) => LIGHT_YELLOW,
        Some(Light::Green) => LIGHT_GREEN,
        None => LIGHT_UNKNOWN,
    }
}

/// 面板里的一行（一个信控节点）。
#[derive(Debug, Clone, PartialEq)]
pub struct SignalRow {
    /// 节点编号。
    pub node_id: i32,
    /// 静态侧是否有该节点（只列有相位节点）。
    pub has_static: bool,
    /// 帧侧是否有该节点（列全部 `num > 0` 节点）。
    pub has_frame: bool,
    /// 运行期当前相位（`0` = 无相位 / 无帧）。
    pub phase: i32,
    /// 当前相位名（按 `phase` 号查静态 `phases`；查不到为 `None`）。
    pub phase_name: Option<String>,
    /// 运行期当前相位时长（秒）。
    pub phase_duration: i32,
    /// 运行期下一相位号。
    pub next_phase: i32,
    /// 运行期相位环总时长（秒；ADR-15 的 `cycle_time`，可被 `setSignalDuration` 改写）。
    pub cycle_time: i32,
    /// 静态构型里的周期（秒；`&Network` 纯函数产物）。
    pub static_cycle_time: Option<i32>,
    /// 运行期周期与静态周期是否不一致（两边都有且 `cycle_time != static.cycle_time`）。
    pub cycle_diverged: bool,
    /// 静态相位个数。
    pub static_phase_count: usize,
    /// 各灯位当前灯色 `(link_index, light)`，按 `link_index` 升序。
    pub lights: Vec<(i32, String)>,
}

/// 构建信号面板行：静态 + 帧的信号节点**并集**，按 `node_id` 升序。
///
/// 两层都可缺（`None`）；空输入返回空表。
pub fn build_signal_rows(
    static_view: Option<&StaticView>,
    frame: Option<&FrameView>,
) -> Vec<SignalRow> {
    let mut ids: std::collections::BTreeSet<i32> = std::collections::BTreeSet::new();
    if let Some(static_view) = static_view {
        ids.extend(static_view.signals.iter().map(|node| node.node_id));
    }
    if let Some(frame) = frame {
        ids.extend(frame.signals.iter().map(|node| node.node_id));
    }
    ids.into_iter()
        .map(|node_id| {
            let static_node =
                static_view.and_then(|s| s.signals.iter().find(|n| n.node_id == node_id));
            let frame_node = frame.and_then(|f| f.signals.iter().find(|n| n.node_id == node_id));
            let phase = frame_node.map(|n| n.phase).unwrap_or(0);
            let phase_name = if phase != 0 {
                static_node
                    .and_then(|s| s.phases.iter().find(|p| p.phase_no == phase))
                    .map(|p| p.phase_name.clone())
            } else {
                None
            };
            let cycle_time = frame_node.map(|n| n.cycle_time).unwrap_or(0);
            let static_cycle_time = static_node.map(|s| s.cycle_time);
            let mut lights: Vec<(i32, String)> = frame_node
                .map(|n| {
                    n.lights
                        .iter()
                        .map(|l| (l.link_index, l.light.clone()))
                        .collect()
                })
                .unwrap_or_default();
            lights.sort_by_key(|(link_index, _)| *link_index);
            SignalRow {
                node_id,
                has_static: static_node.is_some(),
                has_frame: frame_node.is_some(),
                phase,
                phase_name,
                phase_duration: frame_node.map(|n| n.phase_duration).unwrap_or(0),
                next_phase: frame_node.map(|n| n.next_phase).unwrap_or(0),
                cycle_time,
                static_cycle_time,
                cycle_diverged: frame_node.is_some()
                    && static_node.is_some()
                    && cycle_time != static_cycle_time.unwrap_or(0),
                static_phase_count: static_node.map(|s| s.phases.len()).unwrap_or(0),
                lights,
            }
        })
        .collect()
}

/// 画信号灯与相位时钟面板（空表给占位文案；所有不对称形态都按行渲染）。
pub fn signals_ui(ui: &mut egui::Ui, rows: &[SignalRow]) {
    ui.heading("信号灯 / 相位时钟");
    if rows.is_empty() {
        ui.label("无信控节点");
        return;
    }
    for row in rows {
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong(format!("节点 {}", row.node_id));
            if !row.has_static {
                ui.colored_label(
                    egui::Color32::from_rgb(230, 190, 100),
                    "静态侧无此节点",
                );
            }
            if !row.has_frame {
                ui.colored_label(egui::Color32::from_rgb(230, 190, 100), "尚无帧数据");
            }
        });
        if !row.has_frame {
            ui.label(format!(
                "静态相位 {} 个 · 周期 {} s（等待帧数据）",
                row.static_phase_count,
                row.static_cycle_time.unwrap_or(0)
            ));
            continue;
        }
        if row.phase == 0 {
            ui.label("无相位环（phase = 0）");
            continue;
        }
        let name = row
            .phase_name
            .as_deref()
            .map(|name| format!("（{name}）"))
            .unwrap_or_default();
        ui.label(format!(
            "相位 {}{} · 时长 {} s → 下一相位 {} · 周期 {} s",
            row.phase, name, row.phase_duration, row.next_phase, row.cycle_time
        ));
        if row.cycle_diverged {
            ui.colored_label(
                egui::Color32::from_rgb(230, 190, 100),
                format!(
                    "运行期周期与静态不同（静态 {} s，可能被 setSignalDuration 改写）",
                    row.static_cycle_time.unwrap_or(0)
                ),
            );
        }
        ui.horizontal_wrapped(|ui| {
            if row.lights.is_empty() {
                ui.label("（无灯位）");
            }
            for (link_index, light) in &row.lights {
                ui.colored_label(light_color(light), "●");
                ui.label(format!("{link_index}:{light}"));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2, Rect};
    use liikesim_rs::sim::view::{
        FrameEvents, FrameView, LinkLightView, SignalNodeView, SignalPhaseView, SignalStateView,
        StaticView, VIEW_SCHEMA_VERSION,
    };

    fn phase(no: i32, name: &str, duration: i32) -> SignalPhaseView {
        SignalPhaseView {
            phase_no: no,
            phase_name: name.to_string(),
            phase_state: "g".to_string(),
            next_phase: no + 1,
            duration,
        }
    }

    fn static_view(signals: Vec<SignalNodeView>) -> StaticView {
        StaticView {
            schema_version: VIEW_SCHEMA_VERSION,
            dt: 0.1,
            end_time: 0.0,
            bounds: liikesim_rs::sim::view::Bounds {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 0.0,
                max_y: 0.0,
            },
            roads: Vec::new(),
            connectors: Vec::new(),
            nodes: Vec::new(),
            signals,
            rsu: None,
            vehicle_types: Vec::new(),
            capture_points: Vec::new(),
        }
    }

    fn frame(signals: Vec<SignalStateView>) -> FrameView {
        FrameView {
            schema_version: VIEW_SCHEMA_VERSION,
            seq: 0,
            sim_time: 0.0,
            vehicles: Vec::new(),
            events: FrameEvents {
                departed: Vec::new(),
                arrived: Vec::new(),
            },
            signals,
            lane_overlays: Vec::new(),
            rsu: None,
            obstacles: Vec::new(),
            people: Vec::new(),
            detectors: Vec::new(),
            nmv: Vec::new(),
        }
    }

    fn state(node_id: i32, phase: i32, cycle: i32, lights: Vec<(i32, &str)>) -> SignalStateView {
        SignalStateView {
            node_id,
            phase,
            phase_duration: if phase == 0 { 0 } else { 12 },
            next_phase: if phase == 0 { 0 } else { 1 },
            cycle_time: cycle,
            lights: lights
                .into_iter()
                .map(|(link_index, light)| LinkLightView {
                    link_index,
                    light: light.to_string(),
                })
                .collect(),
        }
    }

    #[test]
    fn build_signal_rows_is_a_union_that_tolerates_asymmetric_node_sets() {
        let stat = static_view(vec![
            SignalNodeView {
                node_id: 1,
                cycle_time: 30,
                offset: 0,
                phases: vec![phase(1, "南北直行", 20), phase(2, "东西直行", 10)],
            },
            // 静态侧独有（帧里没有）的节点 3。
            SignalNodeView {
                node_id: 3,
                cycle_time: 45,
                offset: 0,
                phases: vec![phase(1, "相位A", 45)],
            },
        ]);
        let frm = frame(vec![
            state(1, 2, 30, vec![(2, "red"), (1, "green")]),
            // 帧侧独有（静态侧只列有相位节点 ⇒ 静态没有 node 2）。
            state(2, 0, 0, Vec::new()),
        ]);
        let rows = build_signal_rows(Some(&stat), Some(&frm));
        assert_eq!(
            rows.iter().map(|r| r.node_id).collect::<Vec<_>>(),
            vec![1, 2, 3],
            "并集按 node_id 升序"
        );

        let n1 = &rows[0];
        assert!(n1.has_static && n1.has_frame);
        assert_eq!(n1.phase, 2);
        assert_eq!(n1.phase_name.as_deref(), Some("东西直行"));
        assert_eq!(n1.phase_duration, 12);
        assert_eq!(n1.next_phase, 1);
        assert_eq!(n1.cycle_time, 30);
        assert_eq!(n1.static_cycle_time, Some(30));
        assert!(!n1.cycle_diverged);
        assert_eq!(
            n1.lights,
            vec![(1, "green".to_string()), (2, "red".to_string())],
            "灯位按 link_index 升序"
        );

        let n2 = &rows[1];
        assert!(!n2.has_static && n2.has_frame, "帧侧独有节点不得被丢弃");
        assert_eq!(n2.phase, 0);
        assert!(n2.phase_name.is_none());
        assert!(n2.lights.is_empty());

        let n3 = &rows[2];
        assert!(n3.has_static && !n3.has_frame);
        assert_eq!(n3.static_phase_count, 1);
        assert_eq!(n3.static_cycle_time, Some(45));
        assert_eq!(n3.cycle_time, 0);
        assert!(!n3.cycle_diverged);

        // 缺省输入与空表。
        assert!(build_signal_rows(None, None).is_empty());
        assert_eq!(build_signal_rows(Some(&stat), None).len(), 2);
        assert_eq!(build_signal_rows(None, Some(&frm)).len(), 2);
    }

    #[test]
    fn phase_name_lookup_never_falls_back_to_the_first_phase() {
        let stat = static_view(vec![SignalNodeView {
            node_id: 5,
            cycle_time: 50,
            offset: 0,
            phases: vec![phase(1, "A", 20), phase(2, "B", 30)],
        }]);
        let frm = frame(vec![state(5, 9, 50, Vec::new())]);
        let rows = build_signal_rows(Some(&stat), Some(&frm));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].phase, 9);
        assert_eq!(rows[0].phase_name, None, "相位号 9 不存在 ⇒ None，不是首个相位");
    }

    #[test]
    fn runtime_cycle_divergence_is_flagged_only_when_both_sides_exist() {
        let stat = static_view(vec![SignalNodeView {
            node_id: 1,
            cycle_time: 50,
            offset: 0,
            phases: vec![phase(1, "A", 50)],
        }]);
        // setSignalDuration 把运行期周期改到 80：静态侧看不到改写。
        let frm = frame(vec![state(1, 1, 80, Vec::new())]);
        let rows = build_signal_rows(Some(&stat), Some(&frm));
        assert_eq!(rows[0].cycle_time, 80);
        assert_eq!(rows[0].static_cycle_time, Some(50));
        assert!(rows[0].cycle_diverged);

        let same = frame(vec![state(1, 1, 50, Vec::new())]);
        assert!(!build_signal_rows(Some(&stat), Some(&same))[0].cycle_diverged);
        // 只有帧侧（无静态节点）不算分歧。
        let only_frame = build_signal_rows(None, Some(&frm));
        assert!(!only_frame[0].cycle_diverged);
    }

    #[test]
    fn light_color_maps_known_colors_and_falls_back() {
        assert_eq!(light_color("red"), LIGHT_RED);
        assert_eq!(light_color("yellow"), LIGHT_YELLOW);
        assert_eq!(light_color("green"), LIGHT_GREEN);
        assert_eq!(light_color("RED"), LIGHT_UNKNOWN);
        assert_eq!(light_color(""), LIGHT_UNKNOWN);
        assert_ne!(LIGHT_RED, LIGHT_GREEN);
        assert_ne!(LIGHT_YELLOW, LIGHT_GREEN);
    }

    /// 灯色映射经 `Light::from_display_name` 单一 owner：改 `display_name` 时颜色跟随，
    /// 不再有第二套字面量表。
    #[test]
    fn light_color_follows_light_display_names() {
        for (light, expected) in [
            (Light::Red, LIGHT_RED),
            (Light::Yellow, LIGHT_YELLOW),
            (Light::Green, LIGHT_GREEN),
        ] {
            assert_eq!(
                light_color(light.display_name()),
                expected,
                "{} 必须映射到既有调色板",
                light.display_name()
            );
        }
        assert_eq!(light_color("amber"), LIGHT_UNKNOWN);
    }

    #[test]
    fn signals_ui_renders_all_states_headlessly() {
        let ctx = eframe::egui::Context::default();
        let stat = static_view(vec![SignalNodeView {
            node_id: 1,
            cycle_time: 50,
            offset: 0,
            phases: vec![phase(1, "A", 50)],
        }]);
        let frm = frame(vec![
            state(1, 1, 80, vec![(1, "green"), (2, "weiß")]),
            state(2, 0, 0, Vec::new()),
        ]);
        let rows = build_signal_rows(Some(&stat), Some(&frm));
        let only_static = build_signal_rows(Some(&stat), None);
        let _ = crate::run_ui_headless(&ctx, eframe::egui::RawInput::default(), |ui| {
            signals_ui(ui, &[]);
            signals_ui(ui, &rows);
            signals_ui(ui, &only_static);
        });
        let _ = (pos2(0.0, 0.0), vec2(1.0, 1.0), Rect::NOTHING);
    }
}