//! 运行期控制面板状态 + 界面内浮窗（G2 / T-906A 骨架）。
//! - 面板默认关闭（顶栏「运行期控制」按钮切换），打开后不自动发命令。
//! - 点击按钮返回 [`RuntimeOp`]，结果经 [`ControlPanel::push_result`] 写日志（最新在前，
//!   上限 [`MAX_LOG_ENTRIES`] 条；载荷 `epoch` 只记为条目元数据，不自行清空）；
//!   epoch 转换由 epoch 唯一 owner 调 [`ControlPanel::reset_for_epoch`] 清日志；本地校验失败写 `last_error`。

use std::collections::VecDeque;

use eframe::egui;

use liikesim_rs::sim::view::{FrameView, StaticView};

use crate::control::RuntimeOp;

/// 结果日志上限（最新在前，超出丢最旧）。
pub const MAX_LOG_ENTRIES: usize = 50;

/// 一条控制结果日志。
#[derive(Debug, Clone, PartialEq)]
pub struct ControlLogEntry {
    /// 所属复位代数。
    pub epoch: u64,
    /// 是否成功。
    pub ok: bool,
    /// 操作可读描述（[`RuntimeOp::label`]）。
    pub label: String,
    /// 协议原文（成功串或失败串）。
    pub message: String,
}

/// 面板渲染所需的只读视图上下文（后续票逐类接入）。
pub struct ControlContext<'a> {
    /// 静态视图。
    pub static_view: Option<&'a StaticView>,
    /// 当前帧视图。
    pub frame: Option<&'a FrameView>,
}

/// 运行期控制面板状态。
#[derive(Debug, Clone, PartialEq)]
pub struct ControlPanel {
    /// 浮窗是否可见。
    pub visible: bool,
    // ---- 信号 ----
    /// 交叉口节点号。
    pub signal_node: i32,
    /// 相位号。
    pub signal_phase: i32,
    /// 灯色串（G/R/Y）。
    pub signal_state: String,
    /// 相位时长（秒）。
    pub signal_duration: i32,
    // ---- 车道 ----
    /// 路段号。
    pub lane_edge: i32,
    /// 车道号。
    pub lane_lane: i32,
    /// 限速值（m/s）。
    pub lane_speed: f64,
    /// 限行车型文本（逗号分隔，空 = 不限行）。
    pub lane_banned: String,
    // ---- RSU ----
    /// RSU 名称。
    pub rsu_id: String,
    /// 目标限速（km/h）。
    pub rsu_kmh: f64,
    // ---- 障碍物 ----
    /// 障碍物类型（默认落石）。
    pub obs_kind: String,
    /// 尺寸。
    pub obs_size: f64,
    /// 中心 x。
    pub obs_x: f64,
    /// 中心 y。
    pub obs_y: f64,
    // ---- 行人 ----
    /// 行人 id。
    pub person_id: i32,
    /// x 坐标。
    pub person_x: f64,
    /// y 坐标。
    pub person_y: f64,
    /// 朝向角（度；主库 `push_move` 按 `angle / 180 * PI` 换算）。
    pub person_angle: f64,
    // ---- 日志 ----
    /// 结果日志（最新在前）。
    pub log: VecDeque<ControlLogEntry>,
    /// 最近一次本地输入错误。
    pub last_error: Option<String>,
}

impl Default for ControlPanel {
    fn default() -> Self {
        Self {
            visible: false,
            signal_node: 1,
            signal_phase: 1,
            signal_state: "GGG".to_string(),
            signal_duration: 20,
            lane_edge: 1,
            lane_lane: 1,
            lane_speed: 20.0,
            lane_banned: String::new(),
            rsu_id: "RSU_1".to_string(),
            rsu_kmh: 60.0,
            obs_kind: "落石".to_string(),
            obs_size: 5.0,
            obs_x: 0.0,
            obs_y: 0.0,
            person_id: 1,
            person_x: 0.0,
            person_y: 0.0,
            person_angle: 0.0,
            log: VecDeque::new(),
            last_error: None,
        }
    }
}

impl ControlPanel {
    /// 构造「切换当前相位」操作。
    pub fn request_set_phase(&self) -> RuntimeOp {
        RuntimeOp::SetPhase {
            node_id: self.signal_node,
            phase_no: self.signal_phase,
        }
    }

    /// 构造「设置相位状态」操作。
    pub fn request_set_phase_state(&self) -> RuntimeOp {
        RuntimeOp::SetPhaseState {
            node_id: self.signal_node,
            phase_no: self.signal_phase,
            state: self.signal_state.trim().to_string(),
        }
    }

    /// 构造「设置相位时长」操作。
    pub fn request_set_phase_duration(&self) -> RuntimeOp {
        RuntimeOp::SetPhaseDuration {
            node_id: self.signal_node,
            phase_no: self.signal_phase,
            duration: self.signal_duration,
        }
    }

    /// 构造车道开闭操作（`open=true` 开放 / `false` 关闭）。
    pub fn request_set_lane_open(&self, open: bool) -> RuntimeOp {
        RuntimeOp::SetLaneOpen {
            edge: self.lane_edge,
            lane: self.lane_lane,
            open,
        }
    }

    /// 构造车道限速操作。
    pub fn request_set_lane_speed_limit(&self) -> RuntimeOp {
        RuntimeOp::SetLaneSpeedLimit {
            edge: self.lane_edge,
            lane: self.lane_lane,
            limit: self.lane_speed,
        }
    }

    /// 解析并构造车道限行操作；非法文本写 `last_error` 并返回 `Err`（不发送命令）。
    pub fn request_set_lane_restriction(&mut self) -> Result<RuntimeOp, String> {
        match parse_banned_types(&self.lane_banned) {
            Ok(types) => {
                self.last_error = None;
                Ok(RuntimeOp::SetLaneVehicleTypeRestriction {
                    edge: self.lane_edge,
                    lane: self.lane_lane,
                    types,
                })
            }
            Err(message) => {
                self.last_error = Some(message.clone());
                Err(message)
            }
        }
    }

    /// 构造 RSU 目标限速操作。
    pub fn request_set_rsu_speed_limit(&self) -> RuntimeOp {
        RuntimeOp::SetRsuSpeedLimit {
            rsu_id: self.rsu_id.trim().to_string(),
            kmh: self.rsu_kmh,
        }
    }

    /// 输入框为空且静态视图带 RSU 名称时预填 `rsu_id`（不覆盖用户已有输入）。
    pub fn sync_rsu_default(&mut self, static_view: Option<&StaticView>) {
        if !self.rsu_id.trim().is_empty() {
            return;
        }
        if let Some(rsu) = static_view.and_then(|v| v.rsu.as_ref()) {
            self.rsu_id = rsu.name.clone();
        }
    }

    /// 构造添加障碍物操作。
    pub fn request_add_obstacle(&self) -> RuntimeOp {
        RuntimeOp::AddObstacle {
            kind: self.obs_kind.trim().to_string(),
            size: self.obs_size,
            x: self.obs_x,
            y: self.obs_y,
        }
    }

    /// 构造添加行人操作。
    pub fn request_add_person(&self) -> RuntimeOp {
        RuntimeOp::AddPerson {
            id: self.person_id,
            x: self.person_x,
            y: self.person_y,
        }
    }

    /// 构造移动行人操作。
    pub fn request_move_person(&self) -> RuntimeOp {
        RuntimeOp::MovePerson {
            id: self.person_id,
            x: self.person_x,
            y: self.person_y,
            angle: self.person_angle,
        }
    }

    /// 构造移除行人操作。
    pub fn request_remove_person(&self) -> RuntimeOp {
        RuntimeOp::RemovePerson { id: self.person_id }
    }

    /// 记录一条 worker 回传的控制结果（最新在前，超限丢最旧）。
    ///
    /// `epoch` 只作为 [`ControlLogEntry::epoch`] 元数据记录，不触发清空；epoch 转换由
    /// epoch 唯一 owner 调 [`ControlPanel::reset_for_epoch`] 处理。
    pub fn push_result(&mut self, epoch: u64, op: &RuntimeOp, ok: bool, message: impl Into<String>) {
        self.log.push_front(ControlLogEntry {
            epoch,
            ok,
            label: op.label(),
            message: message.into(),
        });
        self.log.truncate(MAX_LOG_ENTRIES);
    }

    /// epoch 转换时清空结果日志；可见性与表单输入（`signal_node` 等）保持不变。
    pub fn reset_for_epoch(&mut self) {
        self.log.clear();
    }
}

/// 解析限行车型文本：中英文逗号分隔的整数（空白容忍；空串 = 空列表）。
pub fn parse_banned_types(text: &str) -> Result<Vec<i32>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let mut types = Vec::new();
    for part in trimmed.split([',', '，']) {
        let item = part.trim();
        if item.is_empty() {
            return Err(format!("限行车型列表有空项: {text}"));
        }
        let value: i32 = item
            .parse()
            .map_err(|_| format!("限行车型不是整数: {item}"))?;
        types.push(value);
    }
    Ok(types)
}

/// 当前帧障碍物列表的展示行（保持追加顺序与同 id 多块，不去重）。
pub fn obstacle_rows(frame: Option<&FrameView>) -> Vec<String> {
    frame
        .map(|f| {
            f.obstacles
                .iter()
                .map(|o| {
                    format!(
                        "{} {} @ ({:.1}, {:.1})",
                        o.id, o.obstacle_type, o.center[0], o.center[1]
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 当前帧行人列表的展示行（按帧内顺序）。
pub fn person_rows(frame: Option<&FrameView>) -> Vec<String> {
    frame
        .map(|f| {
            f.people
                .iter()
                .map(|p| format!("id {} @ ({:.1}, {:.1}) v={:.2}", p.id, p.x, p.y, p.speed))
                .collect()
        })
        .unwrap_or_default()
}

/// 画运行期控制浮窗；返回本帧用户触发的操作（`None` = 无动作 / 浮窗未打开）。
pub fn control_panel_ui(
    ui: &mut egui::Ui,
    panel: &mut ControlPanel,
    info: &ControlContext<'_>,
) -> Option<RuntimeOp> {
    if !panel.visible {
        return None;
    }
    let mut requested = None;
    let mut open = panel.visible;
    let ctx = ui.ctx().clone();
    egui::Window::new("运行期控制")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(430.0)
        .show(&ctx, |ui| {
            ui.strong("信号");
            egui::Grid::new("control_signal_grid")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label("节点 id");
                    ui.add(egui::DragValue::new(&mut panel.signal_node));
                    ui.end_row();
                    ui.label("相位号");
                    ui.add(egui::DragValue::new(&mut panel.signal_phase));
                    ui.end_row();
                    ui.label("灯色串");
                    ui.add(egui::TextEdit::singleline(&mut panel.signal_state).desired_width(120.0));
                    ui.end_row();
                    ui.label("相位时长（秒）");
                    ui.add(egui::DragValue::new(&mut panel.signal_duration));
                    ui.end_row();
                });
            ui.horizontal(|ui| {
                if ui.button("切换当前相位").clicked() {
                    requested = Some(panel.request_set_phase());
                }
                if ui.button("设置相位状态").clicked() {
                    requested = Some(panel.request_set_phase_state());
                }
                if ui.button("设置相位时长").clicked() {
                    requested = Some(panel.request_set_phase_duration());
                }
            });
            ui.separator();
            ui.strong("车道");
            egui::Grid::new("control_lane_grid")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label("路段 id");
                    ui.add(egui::DragValue::new(&mut panel.lane_edge));
                    ui.end_row();
                    ui.label("车道号");
                    ui.add(egui::DragValue::new(&mut panel.lane_lane));
                    ui.end_row();
                    ui.label("限速（m/s）");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut panel.lane_speed).speed(0.5));
                        ui.label(format!(
                            "≈ {:.1} km/h",
                            crate::results_panel::speed_kmh_from_ms(panel.lane_speed)
                        ));
                    });
                    ui.end_row();
                    ui.label("限行车型（逗号分隔）");
                    ui.add(
                        egui::TextEdit::singleline(&mut panel.lane_banned).desired_width(140.0),
                    );
                    ui.end_row();
                });
            ui.horizontal(|ui| {
                if ui.button("开放车道").clicked() {
                    panel.last_error = None;
                    requested = Some(panel.request_set_lane_open(true));
                }
                if ui.button("关闭车道").clicked() {
                    panel.last_error = None;
                    requested = Some(panel.request_set_lane_open(false));
                }
                if ui.button("设置限速").clicked() {
                    panel.last_error = None;
                    requested = Some(panel.request_set_lane_speed_limit());
                }
                if ui.button("设置限行").clicked() {
                    if let Ok(op) = panel.request_set_lane_restriction() {
                        requested = Some(op);
                    }
                }
            });
            ui.separator();
            ui.strong("RSU");
            panel.sync_rsu_default(info.static_view);
            match info.static_view.and_then(|v| v.rsu.as_ref()) {
                Some(rsu) => {
                    ui.label(format!(
                        "静态：{}（启用: {}，VSL 控制区: {}）",
                        rsu.name,
                        if rsu.enabled { "是" } else { "否" },
                        if rsu.has_vsl_zone { "有" } else { "无" }
                    ));
                }
                None => {
                    ui.label("静态：当前路网无 RSU");
                }
            }
            match info.frame.and_then(|f| f.rsu.as_ref()) {
                Some(state) => {
                    ui.label(format!(
                        "运行期：目标 {} / 广播 {}",
                        if state.has_target {
                            format!(
                                "{:.1} km/h（{:.1} m/s）",
                                state.target_kmh,
                                crate::results_panel::speed_ms_from_kmh(state.target_kmh)
                            )
                        } else {
                            "未设置".to_string()
                        },
                        if state.has_broadcast {
                            format!(
                                "{} km/h（{:.1} m/s）@ {:.1}s",
                                state.last_broadcast_kmh,
                                crate::results_panel::speed_ms_from_kmh(state.last_broadcast_kmh as f64),
                                state.last_broadcast_time
                            )
                        } else {
                            "未广播".to_string()
                        }
                    ));
                }
                None => {
                    ui.label("运行期：暂无 RSU 状态");
                }
            }
            egui::Grid::new("control_rsu_grid")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label("RSU 名称");
                    ui.add(egui::TextEdit::singleline(&mut panel.rsu_id).desired_width(140.0));
                    ui.end_row();
                    ui.label("目标限速（km/h）");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut panel.rsu_kmh).speed(1.0));
                        ui.label(format!(
                            "≈ {:.1} m/s",
                            crate::results_panel::speed_ms_from_kmh(panel.rsu_kmh)
                        ));
                    });
                    ui.end_row();
                });
            if ui.button("设置RSU限速").clicked() {
                panel.last_error = None;
                requested = Some(panel.request_set_rsu_speed_limit());
            }
            ui.separator();
            ui.strong("障碍物");
            egui::Grid::new("control_obstacle_grid")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label("类型");
                    ui.add(egui::TextEdit::singleline(&mut panel.obs_kind).desired_width(100.0));
                    ui.end_row();
                    ui.label("尺寸");
                    ui.add(egui::DragValue::new(&mut panel.obs_size).speed(0.5));
                    ui.end_row();
                    ui.label("中心 x");
                    ui.add(egui::DragValue::new(&mut panel.obs_x).speed(1.0));
                    ui.end_row();
                    ui.label("中心 y");
                    ui.add(egui::DragValue::new(&mut panel.obs_y).speed(1.0));
                    ui.end_row();
                });
            if ui.button("添加障碍物").clicked() {
                panel.last_error = None;
                requested = Some(panel.request_add_obstacle());
            }
            let rows = obstacle_rows(info.frame);
            ui.label(format!("当前障碍物（{}）", rows.len()));
            for row in &rows {
                ui.label(row);
            }
            ui.separator();
            ui.strong("行人");
            ui.label("提示：添加 / 移动 / 移除为待落地命令，推进一个仿真步（单步或播放）后生效");
            egui::Grid::new("control_person_grid")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label("行人 id");
                    ui.add(egui::DragValue::new(&mut panel.person_id));
                    ui.end_row();
                    ui.label("x");
                    ui.add(egui::DragValue::new(&mut panel.person_x).speed(1.0));
                    ui.end_row();
                    ui.label("y");
                    ui.add(egui::DragValue::new(&mut panel.person_y).speed(1.0));
                    ui.end_row();
                    ui.label("角度（度）");
                    ui.add(egui::DragValue::new(&mut panel.person_angle).speed(1.0));
                    ui.end_row();
                });
            ui.horizontal(|ui| {
                if ui.button("添加行人").clicked() {
                    panel.last_error = None;
                    requested = Some(panel.request_add_person());
                }
                if ui.button("移动行人").clicked() {
                    panel.last_error = None;
                    requested = Some(panel.request_move_person());
                }
                if ui.button("移除行人").clicked() {
                    panel.last_error = None;
                    requested = Some(panel.request_remove_person());
                }
            });
            let people_rows = person_rows(info.frame);
            ui.label(format!("当前行人（{}）", people_rows.len()));
            for row in &people_rows {
                ui.label(row);
            }
            if let Some(err) = &panel.last_error {
                ui.colored_label(egui::Color32::from_rgb(255, 130, 120), err);
            }
            ui.separator();
            ui.strong(format!("结果日志（{}）", panel.log.len()));
            if panel.log.is_empty() {
                ui.label("暂无控制结果");
            } else {
                egui::ScrollArea::vertical()
                    .max_height(160.0)
                    .show(ui, |ui| {
                        for entry in &panel.log {
                            let color = if entry.ok {
                                egui::Color32::from_rgb(120, 220, 140)
                            } else {
                                egui::Color32::from_rgb(255, 130, 120)
                            };
                            ui.colored_label(
                                color,
                                format!(
                                    "[epoch {}] {} → {}",
                                    entry.epoch, entry.label, entry.message
                                ),
                            );
                        }
                    });
            }
        });
    panel.visible = open;
    requested
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Pos2, RawInput, Rect, vec2};

    #[test]
    fn default_panel_is_closed_with_signal_defaults() {
        let panel = ControlPanel::default();
        assert!(!panel.visible);
        assert_eq!(panel.signal_node, 1);
        assert_eq!(panel.signal_phase, 1);
        assert_eq!(panel.signal_state, "GGG");
        assert_eq!(panel.signal_duration, 20);
        assert!(panel.log.is_empty());
    }

    #[test]
    fn signal_request_builders_trim_state_and_carry_fields() {
        let mut panel = ControlPanel::default();
        panel.signal_node = 2;
        panel.signal_phase = 1;
        panel.signal_state = "  RRR ".to_string();
        panel.signal_duration = 35;
        assert_eq!(
            panel.request_set_phase(),
            RuntimeOp::SetPhase {
                node_id: 2,
                phase_no: 1
            }
        );
        assert_eq!(
            panel.request_set_phase_state(),
            RuntimeOp::SetPhaseState {
                node_id: 2,
                phase_no: 1,
                state: "RRR".to_string()
            }
        );
        assert_eq!(
            panel.request_set_phase_duration(),
            RuntimeOp::SetPhaseDuration {
                node_id: 2,
                phase_no: 1,
                duration: 35
            }
        );
    }

    #[test]
    fn control_panel_log_newest_first_capped_and_reset_for_epoch_clears() {
        let mut panel = ControlPanel::default();
        let op = panel.request_set_phase();
        for i in 0..60 {
            panel.push_result(0, &op, true, format!("结果{i}"));
        }
        assert_eq!(panel.log.len(), MAX_LOG_ENTRIES);
        assert_eq!(panel.log[0].message, "结果59", "最新在前");
        assert_eq!(panel.log[49].message, "结果10", "最旧的 0..=9 被挤出");
        assert_eq!(panel.log[0].epoch, 0);
        assert_eq!(panel.log[0].label, op.label());

        // push_result 不再因 epoch 变化自清：epoch 只是条目元数据。
        panel.push_result(1, &op, false, "新 epoch 条目");
        assert_eq!(panel.log.len(), MAX_LOG_ENTRIES, "只按上限截断，不因 epoch 变化清空");
        assert_eq!(panel.log[0].message, "新 epoch 条目");
        assert_eq!(panel.log[0].epoch, 1);
        assert_eq!(panel.log[1].message, "结果59", "旧 epoch 条目不被 push_result 清除");

        // reset_for_epoch：只清日志，不动表单输入与可见性。
        panel.visible = true;
        panel.signal_node = 9;
        panel.signal_phase = 3;
        panel.lane_edge = 4;
        panel.reset_for_epoch();
        assert!(panel.log.is_empty());
        assert_eq!(
            (panel.signal_node, panel.signal_phase, panel.lane_edge),
            (9, 3, 4),
            "表单输入保留"
        );
        assert!(panel.visible, "可见性保留");
    }

    #[test]
    fn control_panel_ui_closed_returns_none_and_open_renders_headlessly() {
        let ctx = eframe::egui::Context::default();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            ..Default::default()
        };
        let info = ControlContext {
            static_view: None,
            frame: None,
        };
        let mut closed = ControlPanel::default();
        let _ = crate::run_ui_headless(&ctx, raw.clone(), |ui| {
            assert_eq!(control_panel_ui(ui, &mut closed, &info), None);
        });

        let mut open = ControlPanel::default();
        open.visible = true;
        open.last_error = Some("示例本地错误".to_string());
        let op = open.request_set_phase();
        open.push_result(0, &op, true, "设置信号灯相位成功");
        open.push_result(0, &op, false, "设置信号灯相位失败：交叉口99不存在");
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            assert_eq!(control_panel_ui(ui, &mut open, &info), None);
        });
        assert!(open.visible, "未点 × 时保持打开");
    }

    #[test]
    fn parse_banned_types_tolerates_whitespace_and_rejects_bad_items() {
        assert_eq!(parse_banned_types(""), Ok(Vec::new()), "空串 = 不限行");
        assert_eq!(parse_banned_types("  "), Ok(Vec::new()));
        assert_eq!(parse_banned_types(" 1, 2 ，3 "), Ok(vec![1, 2, 3]));
        assert!(parse_banned_types("1,,2").is_err(), "空项拒绝");
        assert!(parse_banned_types("1,a").is_err(), "非整数拒绝");
    }

    #[test]
    fn lane_request_builders_and_restriction_error_keeps_last_error() {
        let mut panel = ControlPanel::default();
        panel.lane_edge = 3;
        panel.lane_lane = 2;
        panel.lane_speed = 12.5;
        assert_eq!(
            panel.request_set_lane_open(false),
            RuntimeOp::SetLaneOpen {
                edge: 3,
                lane: 2,
                open: false
            }
        );
        assert_eq!(
            panel.request_set_lane_speed_limit(),
            RuntimeOp::SetLaneSpeedLimit {
                edge: 3,
                lane: 2,
                limit: 12.5
            }
        );

        panel.lane_banned = "1,x".to_string();
        assert!(panel.request_set_lane_restriction().is_err());
        assert!(panel.last_error.as_deref().is_some_and(|e| e.contains("不是整数")));

        panel.lane_banned = " 1, 4 ".to_string();
        assert_eq!(
            panel.request_set_lane_restriction(),
            Ok(RuntimeOp::SetLaneVehicleTypeRestriction {
                edge: 3,
                lane: 2,
                types: vec![1, 4]
            })
        );
        assert!(panel.last_error.is_none(), "成功解析清错误");
    }

    #[test]
    fn lane_section_renders_headlessly() {
        let ctx = eframe::egui::Context::default();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            ..Default::default()
        };
        let info = ControlContext {
            static_view: None,
            frame: None,
        };
        let mut panel = ControlPanel::default();
        panel.visible = true;
        panel.lane_banned = "1,2".to_string();
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            assert_eq!(control_panel_ui(ui, &mut panel, &info), None);
        });
    }

    #[test]
    fn rsu_request_builder_and_default_prefill() {
        let mut panel = ControlPanel::default();
        panel.rsu_id = "  RSU_7 ".to_string();
        panel.rsu_kmh = 42.0;
        assert_eq!(
            panel.request_set_rsu_speed_limit(),
            RuntimeOp::SetRsuSpeedLimit {
                rsu_id: "RSU_7".to_string(),
                kmh: 42.0
            }
        );

        let sim = liikesim_rs::sim::Simulator::new(crate::control::test_support::rsu_net(true), 0.1);
        let static_view = sim.view_static();
        let rsu = static_view.rsu.as_ref().expect("静态 RSU");
        assert_eq!(rsu.name, "RSU_1");
        assert!(rsu.has_vsl_zone);
        // 用户已有输入：不覆盖。
        panel.sync_rsu_default(Some(&static_view));
        assert_eq!(panel.rsu_id, "  RSU_7 ");
        // 空输入：预填静态 RSU 名称。
        panel.rsu_id.clear();
        panel.sync_rsu_default(Some(&static_view));
        assert_eq!(panel.rsu_id, "RSU_1");
        // 无静态视图：不动。
        panel.rsu_id.clear();
        panel.sync_rsu_default(None);
        assert!(panel.rsu_id.is_empty());
    }

    #[test]
    fn rsu_section_renders_with_static_and_frame_headlessly() {
        let ctx = eframe::egui::Context::default();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            ..Default::default()
        };
        let sim = liikesim_rs::sim::Simulator::new(crate::control::test_support::rsu_net(true), 0.1);
        let static_view = sim.view_static();
        let frame = sim.view_frame(0);
        let info = ControlContext {
            static_view: Some(&static_view),
            frame: Some(&frame),
        };
        let mut panel = ControlPanel::default();
        panel.visible = true;
        panel.rsu_id.clear();
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            assert_eq!(control_panel_ui(ui, &mut panel, &info), None);
        });
        assert_eq!(panel.rsu_id, "RSU_1", "渲染时完成空值预填");
    }

    #[test]
    fn obstacle_request_builder_and_rows_keep_append_order() {
        let mut panel = ControlPanel::default();
        assert_eq!(panel.obs_kind, "落石");
        panel.obs_kind = " 落石 ".to_string();
        panel.obs_size = 4.0;
        panel.obs_x = 10.0;
        panel.obs_y = 20.0;
        assert_eq!(
            panel.request_add_obstacle(),
            RuntimeOp::AddObstacle {
                kind: "落石".to_string(),
                size: 4.0,
                x: 10.0,
                y: 20.0
            }
        );

        let mut sim = liikesim_rs::sim::Simulator::new(liikesim_rs::network::Network::default(), 0.1);
        let op = crate::control::RuntimeOp::AddObstacle {
            kind: "落石".to_string(),
            size: 5.0,
            x: 100.0,
            y: 200.0,
        };
        assert!(crate::control::execute(&mut sim, &op).ok);
        let op2 = crate::control::RuntimeOp::AddObstacle {
            kind: "落石".to_string(),
            size: 3.0,
            x: 10.0,
            y: 20.0,
        };
        assert!(crate::control::execute(&mut sim, &op2).ok);
        let frame = sim.view_frame(0);
        let rows = obstacle_rows(Some(&frame));
        assert_eq!(rows.len(), 2, "同 id 多块不去重");
        assert!(rows[0].contains("Rock_0") && rows[0].contains("(100.0, 200.0)"));
        assert!(rows[1].contains("(10.0, 20.0)"), "保持追加顺序");
        assert!(obstacle_rows(None).is_empty());
    }

    #[test]
    fn person_request_builders_and_rows_follow_pending_semantics() {
        let mut panel = ControlPanel::default();
        panel.person_id = 7;
        panel.person_x = 10.0;
        panel.person_y = 20.0;
        panel.person_angle = 0.25;
        assert_eq!(
            panel.request_add_person(),
            RuntimeOp::AddPerson {
                id: 7,
                x: 10.0,
                y: 20.0
            }
        );
        assert_eq!(
            panel.request_move_person(),
            RuntimeOp::MovePerson {
                id: 7,
                x: 10.0,
                y: 20.0,
                angle: 0.25
            }
        );
        assert_eq!(
            panel.request_remove_person(),
            RuntimeOp::RemovePerson { id: 7 }
        );

        let mut sim = liikesim_rs::sim::Simulator::new(liikesim_rs::network::Network::default(), 0.1);
        let op = panel.request_add_person();
        assert!(crate::control::execute(&mut sim, &op).ok);
        let before = sim.view_frame(0);
        assert!(person_rows(Some(&before)).is_empty(), "未 step 不可见");
        sim.step();
        let after = sim.view_frame(1);
        let rows = person_rows(Some(&after));
        assert_eq!(rows.len(), 1);
        assert!(rows[0].contains("id 7") && rows[0].contains("(10.0, 20.0)"));
        assert!(person_rows(None).is_empty());
    }

    #[test]
    fn people_section_renders_headlessly() {
        let ctx = eframe::egui::Context::default();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            ..Default::default()
        };
        let mut sim = liikesim_rs::sim::Simulator::new(liikesim_rs::network::Network::default(), 0.1);
        let op = RuntimeOp::AddPerson {
            id: 3,
            x: 5.0,
            y: 6.0,
        };
        assert!(crate::control::execute(&mut sim, &op).ok);
        sim.step();
        let frame = sim.view_frame(1);
        let info = ControlContext {
            static_view: None,
            frame: Some(&frame),
        };
        let mut panel = ControlPanel::default();
        panel.visible = true;
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            assert_eq!(control_panel_ui(ui, &mut panel, &info), None);
        });
    }
}
