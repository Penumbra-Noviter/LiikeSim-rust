//! 事件面板模型：累积 `FrameEvents.departed / arrived`（纯逻辑，可无窗口单测）。
//!
//! 消费方按**被接受帧**（`ViewState::apply_event` 返回 `Some` 的那些）顺序调用
//! [`EventLog::push_frame`]；高倍速下一轮 drain 可收到多帧，不得只看最后一帧。
//! 保留最近 [`MAX_EVENT_ENTRIES`] 条（环形，超出丢最旧）；epoch 变化（Reset /
//! LoadNetwork）清空——旧仿真的进出场事件不属于新仿真。

use std::collections::VecDeque;

use eframe::egui::{self, Color32};

use liikesim_rs::sim::view::FrameView;

/// 事件日志最多保留条数。
pub const MAX_EVENT_ENTRIES: usize = 200;

/// 事件类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    /// 离网（`FrameEvents.departed`）。
    Departed,
    /// 到网（`FrameEvents.arrived`）。
    Arrived,
}

/// 一条进出场事件。
#[derive(Debug, Clone, PartialEq)]
pub struct EventEntry {
    /// 事件所属帧的仿真时间（秒）。
    pub sim_time: f64,
    /// 事件所属帧的 seq。
    pub seq: u64,
    /// 类别。
    pub kind: EventKind,
    /// 车辆 id。
    pub vehicle_id: String,
}

/// 事件日志（按 epoch 隔离的环形缓冲）。
#[derive(Debug, Default, Clone, PartialEq)]
pub struct EventLog {
    entries: VecDeque<EventEntry>,
    epoch: u64,
}

impl EventLog {
    /// 消费一帧**被接受**的帧：先 `departed` 后 `arrived`（各按 `FrameEvents` 原序），
    /// 超出 [`MAX_EVENT_ENTRIES`] 丢最旧；`epoch` 与上次不同 → 先清空。
    pub fn push_frame(&mut self, epoch: u64, frame: &FrameView) {
        if epoch != self.epoch {
            self.entries.clear();
            self.epoch = epoch;
        }
        for vehicle_id in &frame.events.departed {
            self.entries.push_back(EventEntry {
                sim_time: frame.sim_time,
                seq: frame.seq,
                kind: EventKind::Departed,
                vehicle_id: vehicle_id.clone(),
            });
        }
        for vehicle_id in &frame.events.arrived {
            self.entries.push_back(EventEntry {
                sim_time: frame.sim_time,
                seq: frame.seq,
                kind: EventKind::Arrived,
                vehicle_id: vehicle_id.clone(),
            });
        }
        while self.entries.len() > MAX_EVENT_ENTRIES {
            self.entries.pop_front();
        }
    }

    /// 与当前视图 epoch 对齐：epoch 变化即清空（覆盖「只收到 Static、尚无帧」的复位态）。
    pub fn sync_epoch(&mut self, epoch: u64) {
        if epoch != self.epoch {
            self.entries.clear();
            self.epoch = epoch;
        }
    }

    /// 按时间先后（旧 → 新）迭代全部保留条目。
    pub fn entries(&self) -> impl Iterator<Item = &EventEntry> {
        self.entries.iter()
    }

    /// 当前保留条数。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 最新在前的最近 `limit` 条。
    pub fn recent(&self, limit: usize) -> Vec<&EventEntry> {
        self.entries.iter().rev().take(limit).collect()
    }

    /// 当前日志所属 epoch。
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
}

/// 画事件面板（最新在上；空日志给占位文案）。
pub fn events_ui(ui: &mut egui::Ui, log: &EventLog) {
    ui.heading("事件");
    if log.is_empty() {
        ui.label("暂无进出场事件");
        return;
    }
    ui.label(format!(
        "共 {} 条（最多保留 {} 条）",
        log.len(),
        MAX_EVENT_ENTRIES
    ));
    egui::ScrollArea::vertical()
        .id_salt("events_scroll")
        .max_height(180.0)
        .show(ui, |ui| {
            for entry in log.recent(MAX_EVENT_ENTRIES) {
                let (tag, color) = match entry.kind {
                    EventKind::Departed => ("离网", Color32::from_rgb(255, 170, 96)),
                    EventKind::Arrived => ("到网", Color32::from_rgb(110, 220, 140)),
                };
                ui.horizontal(|ui| {
                    ui.monospace(format!("{:>8.2}s", entry.sim_time));
                    ui.colored_label(color, tag);
                    ui.label(&entry.vehicle_id);
                });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use liikesim_rs::sim::view::{FrameEvents, FrameView, VIEW_SCHEMA_VERSION};

    fn frame(seq: u64, sim_time: f64, departed: &[&str], arrived: &[&str]) -> FrameView {
        FrameView {
            schema_version: VIEW_SCHEMA_VERSION,
            seq,
            sim_time,
            vehicles: Vec::new(),
            events: FrameEvents {
                departed: departed.iter().map(|s| s.to_string()).collect(),
                arrived: arrived.iter().map(|s| s.to_string()).collect(),
            },
            signals: Vec::new(),
            lane_overlays: Vec::new(),
            rsu: None,
            obstacles: Vec::new(),
            people: Vec::new(),
            detectors: Vec::new(),
            nmv: Vec::new(),
        }
    }

    #[test]
    fn push_frame_accumulates_departed_then_arrived_in_order() {
        let mut log = EventLog::default();
        log.push_frame(1, &frame(7, 12.5, &["v2", "v3"], &["v9"]));
        log.push_frame(1, &frame(8, 13.0, &[], &["v10"]));
        let all: Vec<_> = log.entries().cloned().collect();
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].kind, EventKind::Departed);
        assert_eq!(all[0].vehicle_id, "v2");
        assert_eq!(all[1].vehicle_id, "v3");
        assert_eq!(all[2].kind, EventKind::Arrived);
        assert_eq!(all[2].vehicle_id, "v9");
        assert_eq!(all[3].vehicle_id, "v10");
        assert_eq!(all[0].sim_time, 12.5);
        assert_eq!(all[0].seq, 7);
        assert_eq!(all[3].sim_time, 13.0);
        assert_eq!(all[3].seq, 8);
    }

    #[test]
    fn log_is_capped_and_drops_the_oldest_entries() {
        let mut log = EventLog::default();
        let first: Vec<String> = (0..150).map(|i| format!("a{i}")).collect();
        let first_refs: Vec<&str> = first.iter().map(|s| s.as_str()).collect();
        log.push_frame(1, &frame(1, 1.0, &first_refs, &[]));
        assert_eq!(log.len(), 150);
        let second: Vec<String> = (0..100).map(|i| format!("b{i}")).collect();
        let second_refs: Vec<&str> = second.iter().map(|s| s.as_str()).collect();
        log.push_frame(1, &frame(2, 2.0, &second_refs, &[]));
        assert_eq!(log.len(), MAX_EVENT_ENTRIES);
        assert_eq!(
            log.entries().next().map(|e| e.vehicle_id.as_str()),
            Some("a50"),
            "丢掉了最旧的 50 条"
        );
        assert_eq!(
            log.entries().last().map(|e| e.vehicle_id.as_str()),
            Some("b99")
        );
    }

    #[test]
    fn epoch_change_clears_entries_and_sync_epoch_covers_static_only_reset() {
        let mut log = EventLog::default();
        log.push_frame(2, &frame(1, 1.0, &["v1"], &[]));
        assert_eq!(log.len(), 1);
        log.push_frame(3, &frame(0, 0.0, &[], &["v7"]));
        let all: Vec<_> = log.entries().cloned().collect();
        assert_eq!(all.len(), 1, "新 epoch 只保留新帧事件");
        assert_eq!(all[0].vehicle_id, "v7");
        assert_eq!(all[0].kind, EventKind::Arrived);
        assert_eq!(log.epoch(), 3);

        log.sync_epoch(3);
        assert_eq!(log.len(), 1, "同 epoch 不清");
        log.sync_epoch(4);
        assert!(log.is_empty(), "只收到 Static 的复位也要清空");
        assert_eq!(log.epoch(), 4);
    }

    #[test]
    fn recent_returns_newest_first_and_respects_limit() {
        let mut log = EventLog::default();
        log.push_frame(1, &frame(1, 1.0, &["v1", "v2", "v3"], &[]));
        let recent = log.recent(2);
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].vehicle_id, "v3");
        assert_eq!(recent[1].vehicle_id, "v2");
        assert_eq!(log.recent(0).len(), 0);
        assert_eq!(log.recent(99).len(), 3);
        assert!(EventLog::default().is_empty());
    }

    #[test]
    fn events_ui_renders_empty_and_full_logs_headlessly() {
        let ctx = eframe::egui::Context::default();
        let mut log = EventLog::default();
        let ids: Vec<String> = (0..250).map(|i| format!("veh-{i}")).collect();
        let id_refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
        log.push_frame(1, &frame(5, 9.5, &id_refs[..200], &id_refs[200..]));
        let _ = crate::run_ui_headless(&ctx, eframe::egui::RawInput::default(), |ui| {
            events_ui(ui, &EventLog::default());
            events_ui(ui, &log);
        });
        assert_eq!(log.len(), MAX_EVENT_ENTRIES);
    }
}