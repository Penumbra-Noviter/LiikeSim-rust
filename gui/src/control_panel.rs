//! 运行期控制面板状态 + 界面内浮窗（G2 / T-906A 骨架）。
//! - 面板默认关闭（顶栏「运行期控制」按钮切换），打开后不自动发命令。
//! - 点击按钮返回 [`RuntimeOp`]，结果经 [`ControlPanel::push_result`] 写日志（最新在前，
//!   上限 [`MAX_LOG_ENTRIES`] 条）；epoch 变化清空；本地校验失败写 `last_error`。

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
    // ---- 日志 ----
    /// 结果日志（最新在前）。
    pub log: VecDeque<ControlLogEntry>,
    /// 最近一次本地输入错误。
    pub last_error: Option<String>,
    /// 日志所属 epoch（`None` = 尚无日志）。
    log_epoch: Option<u64>,
}

impl Default for ControlPanel {
    fn default() -> Self {
        Self {
            visible: false,
            signal_node: 1,
            signal_phase: 1,
            signal_state: "GGG".to_string(),
            signal_duration: 20,
            log: VecDeque::new(),
            last_error: None,
            log_epoch: None,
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

    /// 记录一条 worker 回传的控制结果（最新在前，超限丢最旧）。
    ///
    /// 若结果来自新 epoch，先清空旧 epoch 日志。
    pub fn push_result(&mut self, epoch: u64, op: &RuntimeOp, ok: bool, message: impl Into<String>) {
        if self.log_epoch != Some(epoch) {
            self.log.clear();
            self.log_epoch = Some(epoch);
        }
        self.log.push_front(ControlLogEntry {
            epoch,
            ok,
            label: op.label(),
            message: message.into(),
        });
        self.log.truncate(MAX_LOG_ENTRIES);
    }

    /// 同步当前 epoch：与日志所属 epoch 不一致时清空日志（复位 / 切换路网）。
    pub fn sync_epoch(&mut self, epoch: u64) {
        if self.log_epoch != Some(epoch) {
            self.log.clear();
            self.log_epoch = None;
        }
    }
}

/// 画运行期控制浮窗；返回本帧用户触发的操作（`None` = 无动作 / 浮窗未打开）。
pub fn control_panel_ui(
    ui: &mut egui::Ui,
    panel: &mut ControlPanel,
    _info: &ControlContext<'_>,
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
    fn log_is_newest_first_capped_at_50_and_cleared_on_epoch_change() {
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

        // 同 epoch 同步不清空。
        panel.sync_epoch(0);
        assert_eq!(panel.log.len(), MAX_LOG_ENTRIES);

        // epoch 变化清空。
        panel.sync_epoch(1);
        assert!(panel.log.is_empty());

        // 新 epoch 的第一条结果：先清旧 epoch 残留。
        panel.push_result(0, &op, false, "旧");
        panel.push_result(0, &op, false, "旧2");
        panel.push_result(1, &op, true, "新");
        assert_eq!(panel.log.len(), 1);
        assert_eq!(panel.log[0].message, "新");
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
        let _ = ctx.run_ui(raw.clone(), |ui| {
            assert_eq!(control_panel_ui(ui, &mut closed, &info), None);
        });

        let mut open = ControlPanel::default();
        open.visible = true;
        open.last_error = Some("示例本地错误".to_string());
        let op = open.request_set_phase();
        open.push_result(0, &op, true, "设置信号灯相位成功");
        open.push_result(0, &op, false, "设置信号灯相位失败：交叉口99不存在");
        let _ = ctx.run_ui(raw, |ui| {
            assert_eq!(control_panel_ui(ui, &mut open, &info), None);
        });
        assert!(open.visible, "未点 × 时保持打开");
    }
}