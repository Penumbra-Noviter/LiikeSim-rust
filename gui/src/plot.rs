//! 实时曲线：系列历史 + `egui_plot` 面板。
//!
//! # 评估结论（T-905E）
//!
//! `egui_plot = "=0.39.0"` 的依赖声明是 `egui ^0.38`（crates.io 依赖查询实测），与本 crate 的
//! `eframe 0.38.1`（egui 0.38.1）兼容 → **吸收**；依赖变化仅落在 `gui/Cargo.toml` +
//! `gui/Cargo.lock`，主库 `Cargo.toml` / `Cargo.lock` 零改动。备选的「自绘 sparkline」要自己
//! 处理坐标轴/刻度/裁剪，收益不抵维护成本，不采用。
//!
//! 曲线数据来自**被接受的帧**（`ViewState::apply_event` 返回的 `Some`），按接受序采样：
//! `(sim_time, vehicles.len(), mean_speed)`——`mean_speed` 只平均有限速度（空车/全非有限 → 0）；
//! 上限 [`MAX_SERIES_POINTS`] 点（环形，超出丢最旧）；epoch 变化（Reset / LoadNetwork）清空。

use std::collections::VecDeque;

use eframe::egui::{self, Color32};
use egui_plot::{Line, Plot};

use liikesim_rs::sim::view::FrameView;

/// 系列历史最多保留点数（60 s @ 每帧 0.1 s = 600 点）。
pub const MAX_SERIES_POINTS: usize = 600;

/// 一个采样点。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeriesPoint {
    /// 帧的仿真时间（秒）。
    pub sim_time: f64,
    /// 当前帧车辆数。
    pub vehicles: usize,
    /// 当前帧平均速度（m/s，只平均有限速度；无车 → 0）。
    pub mean_speed: f64,
}

/// 曲线历史（按 epoch 隔离的环形缓冲）。
#[derive(Debug, Default, Clone, PartialEq)]
pub struct SeriesHistory {
    points: VecDeque<SeriesPoint>,
    epoch: u64,
}

impl SeriesHistory {
    /// 消费一帧**被接受**的帧；epoch 与上次不同 → 先清空；超出上限丢最旧。
    pub fn push_frame(&mut self, epoch: u64, frame: &FrameView) {
        if epoch != self.epoch {
            self.points.clear();
            self.epoch = epoch;
        }
        let vehicles = frame.vehicles.len();
        let mut sum = 0.0_f64;
        let mut count = 0_usize;
        for vehicle in &frame.vehicles {
            if vehicle.speed.is_finite() {
                sum += vehicle.speed;
                count += 1;
            }
        }
        let mean_speed = if count == 0 { 0.0 } else { sum / count as f64 };
        self.points.push_back(SeriesPoint {
            sim_time: frame.sim_time,
            vehicles,
            mean_speed,
        });
        while self.points.len() > MAX_SERIES_POINTS {
            self.points.pop_front();
        }
    }

    /// 与当前视图 epoch 对齐：epoch 变化即清空（覆盖「只收到 Static、尚无帧」的复位态）。
    pub fn sync_epoch(&mut self, epoch: u64) {
        if epoch != self.epoch {
            self.points.clear();
            self.epoch = epoch;
        }
    }

    /// 按时间先后（旧 → 新）迭代采样点。
    pub fn points(&self) -> impl Iterator<Item = &SeriesPoint> {
        self.points.iter()
    }

    /// 当前保留点数。
    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// 当前历史所属 epoch。
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
}

/// 画实时曲线面板：车辆数 + 平均速度两条随时间曲线（无数据给占位文案）。
///
/// 非有限 `sim_time`（或速度）的采样点不送入绘图（避免 egui_plot 坐标轴被 NaN 污染）。
pub fn plot_ui(ui: &mut egui::Ui, history: &SeriesHistory) {
    ui.heading("实时曲线");
    if history.is_empty() {
        ui.label("暂无数据");
        return;
    }
    let vehicle_points: Vec<[f64; 2]> = history
        .points()
        .filter(|p| p.sim_time.is_finite())
        .map(|p| [p.sim_time, p.vehicles as f64])
        .collect();
    let speed_points: Vec<[f64; 2]> = history
        .points()
        .filter(|p| p.sim_time.is_finite() && p.mean_speed.is_finite())
        .map(|p| [p.sim_time, p.mean_speed])
        .collect();

    ui.label("车辆数");
    Plot::new("vehicles_plot")
        .height(90.0)
        .allow_zoom(false)
        .allow_drag(false)
        .allow_scroll(false)
        .show(ui, |plot_ui| {
            if !vehicle_points.is_empty() {
                plot_ui.line(
                    Line::new("车辆数", vehicle_points.clone())
                        .color(Color32::from_rgb(110, 190, 255)),
                );
            }
        });
    ui.label("平均速度 (m/s)");
    Plot::new("speed_plot")
        .height(90.0)
        .allow_zoom(false)
        .allow_drag(false)
        .allow_scroll(false)
        .show(ui, |plot_ui| {
            if !speed_points.is_empty() {
                plot_ui.line(
                    Line::new("平均速度", speed_points.clone())
                        .color(Color32::from_rgb(120, 220, 150)),
                );
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use liikesim_rs::sim::view::{
        FrameEvents, FrameView, SignalStateView, VehicleFrame, VIEW_SCHEMA_VERSION,
    };

    fn vehicle(id: &str, speed: f64) -> VehicleFrame {
        VehicleFrame {
            id: id.to_string(),
            x: 0.0,
            y: 0.0,
            heading: 0.0,
            speed,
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

    fn frame(sim_time: f64, vehicles: Vec<VehicleFrame>) -> FrameView {
        FrameView {
            schema_version: VIEW_SCHEMA_VERSION,
            seq: 0,
            sim_time,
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

    #[test]
    fn series_history_samples_each_frame_and_averages_only_finite_speeds() {
        let mut history = SeriesHistory::default();
        history.push_frame(
            1,
            &frame(
                1.2,
                vec![
                    vehicle("a", 2.0),
                    vehicle("b", 4.0),
                    vehicle("c", f64::NAN),
                    vehicle("d", f64::INFINITY),
                ],
            ),
        );
        history.push_frame(1, &frame(1.3, Vec::new()));
        let points: Vec<_> = history.points().cloned().collect();
        assert_eq!(points.len(), 2);
        assert_eq!(points[0].sim_time, 1.2);
        assert_eq!(points[0].vehicles, 4, "车辆数含非有限速度的车");
        assert!((points[0].mean_speed - 3.0).abs() < 1e-12, "只平均有限速度 (2+4)/2");
        assert_eq!(points[1].vehicles, 0);
        assert_eq!(points[1].mean_speed, 0.0, "空车 → 0 不是 NaN");
    }

    #[test]
    fn series_history_is_capped_and_cleared_on_epoch_change() {
        let mut history = SeriesHistory::default();
        for i in 0..650 {
            history.push_frame(1, &frame(i as f64 * 0.1, vec![vehicle("a", 1.0)]));
        }
        assert_eq!(history.len(), MAX_SERIES_POINTS);
        let first = history.points().next().map(|p| p.sim_time).expect("首个保留点");
        assert!((first - 5.0).abs() < 1e-9, "丢掉了最旧的 50 个点（index 50 → t=5.0）");
        let last = history.points().last().map(|p| p.sim_time).expect("最后一点");
        assert!((last - 64.9).abs() < 1e-9);
        // 新 epoch 帧清空，只留新点。
        history.push_frame(2, &frame(0.0, Vec::new()));
        assert_eq!(history.len(), 1);
        assert_eq!(history.epoch(), 2);
        // sync_epoch：同 epoch 不清、变化清（只收到 Static 的复位态）。
        history.sync_epoch(2);
        assert_eq!(history.len(), 1);
        history.sync_epoch(3);
        assert!(history.is_empty());
        assert_eq!(history.epoch(), 3);
    }

    #[test]
    fn plot_ui_renders_placeholder_and_data_headlessly() {
        let ctx = eframe::egui::Context::default();
        let mut history = SeriesHistory::default();
        for i in 0..5 {
            history.push_frame(1, &frame(i as f64 * 0.1, vec![vehicle("a", 2.0)]));
        }
        // 非有限 sim_time 的采样点：历史保留，但不送入绘图。
        history.push_frame(1, &frame(f64::NAN, vec![vehicle("a", 1.0)]));
        let raw = eframe::egui::RawInput {
            screen_rect: Some(eframe::egui::Rect::from_min_size(
                eframe::egui::pos2(0.0, 0.0),
                eframe::egui::vec2(1200.0, 800.0),
            )),
            ..Default::default()
        };
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            plot_ui(ui, &SeriesHistory::default());
            plot_ui(ui, &history);
        });
        assert_eq!(history.len(), 6);
    }
}