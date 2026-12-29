//! G3 结果分析面板：快照摘要、六类图（`egui_plot`）、CSV/图表导出。
//!
//! 面板只持有 GUI 侧状态；刷新/导出按钮返回 [`ResultsAction`] 由 `GuiApp` 转成
//! `SimCommand::{RefreshResults,ExportResults}`。图表 PNG/SVG 由面板直接调用
//! [`crate::chart_export::write_chart`] 写入导出目录（不经过 worker）。

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Color32};
use egui_plot::{Line, Plot};

use crate::chart_export::{write_chart, ChartFormat};
use crate::results::{
    chart_data, chart_series_color, cycle_charts, cycle_csv_texts, ChartData, DetectorHistory,
    ResultSnapshot,
};

/// 面板按钮触发的 worker 动作。
#[derive(Debug, Clone, PartialEq)]
pub enum ResultsAction {
    /// 请求最新结果快照。
    Refresh,
    /// 导出 result_api 结果 CSV 到目录；`epoch`/`seq` 为快照标识（worker 校验不匹配则拒绝）。
    ExportResults { dir: PathBuf, epoch: u64, seq: u64 },
}

/// 快照是否已落后于当前视图（epoch 不同或仿真时刻不同）。
/// 容差 1e-6 s：暂停后同一 worker 状态应逐位相等；播放中推进 1 步即判过期。
pub fn snapshot_is_stale(
    snapshot: &ResultSnapshot,
    current_epoch: u64,
    current_sim_time: f64,
) -> bool {
    snapshot.epoch != current_epoch || (snapshot.sim_time - current_sim_time).abs() > 1e-6
}

/// 速度单位换算：m/s → km/h。
pub fn speed_kmh_from_ms(ms: f64) -> f64 {
    ms * 3.6
}

/// 速度单位换算：km/h → m/s。
pub fn speed_ms_from_kmh(kmh: f64) -> f64 {
    kmh / 3.6
}

/// 结果分析面板状态。
#[derive(Debug, Clone, PartialEq)]
pub struct ResultsPanel {
    /// 右侧停靠面板是否可见。
    pub visible: bool,
    /// 导出目录文本（默认 `C:\simfiles\`，可编辑）。
    pub export_dir: String,
    /// 最近一次快照。
    pub snapshot: Option<ResultSnapshot>,
    /// 检测器历史（按 epoch 隔离）。
    pub history: DetectorHistory,
    /// 最近一次 CSV 导出回执（epoch, 文本）。
    pub last_export: Option<(u64, String)>,
    /// 最近一次单图导出的回执文本。
    pub last_chart_export: Option<String>,
    /// 周期图选择：路段编号输入文本（空串 = 不显示周期图）。
    pub cycle_road: String,
    /// 周期图选择：车道编号输入文本。
    pub cycle_lane: String,
    /// 最近一次周期 CSV 导出回执。
    pub last_cycle_export: Option<String>,
}

impl Default for ResultsPanel {
    fn default() -> Self {
        Self {
            visible: false,
            export_dir: r"C:\simfiles\".to_string(),
            snapshot: None,
            history: DetectorHistory::default(),
            last_export: None,
            last_chart_export: None,
            cycle_road: String::new(),
            cycle_lane: String::new(),
            last_cycle_export: None,
        }
    }
}

impl ResultsPanel {
    /// 消费一份新快照（同时追加检测器历史）。
    pub fn push_snapshot(&mut self, snapshot: &ResultSnapshot) {
        self.history.push_snapshot(snapshot);
        self.snapshot = Some(snapshot.clone());
    }

    /// 记录 CSV 导出回执（`files` 只含本次写成的文件路径，原样展示；`failures` 为失败原因）。
    ///
    /// 非协议成功串（如过期快照拒绝）只显示原文；协议成功串按成功数与失败数显示
    /// 成功／部分成功／全部失败，并附本次文件/失败明细。
    pub fn set_export_result(
        &mut self,
        epoch: u64,
        message: &str,
        files: &[String],
        failures: &[String],
    ) {
        if message != liikesim_rs::result_api::SUCCESS_TEXT {
            self.last_export = Some((epoch, message.to_string()));
            return;
        }
        let status = match (files.is_empty(), failures.is_empty()) {
            (_, true) => "成功",
            (true, false) => "全部失败",
            (false, false) => "部分成功",
        };
        let mut parts = vec![status.to_string()];
        if files.is_empty() {
            parts.push("未新增文件".to_string());
        } else {
            parts.push(format!("新增 {} 个文件：{}", files.len(), files.join("，")));
        }
        if !failures.is_empty() {
            parts.push(format!("失败 {} 项：{}", failures.len(), failures.join("；")));
        }
        self.last_export = Some((epoch, parts.join(" · ")));
    }

    /// epoch 转换时清空 epoch 作用域状态：快照、检测器历史、CSV 导出回执、周期 CSV 导出回执。
    ///
    /// 导出目录、周期图路段/车道选择与图表导出回执不随 epoch 复位（由各自流程维护）。
    pub fn reset_for_epoch(&mut self) {
        self.snapshot = None;
        self.history.clear();
        self.last_export = None;
        self.last_cycle_export = None;
    }

    /// 周期图选择的路段编号（正整数；空/非法 ⇒ `None`）。
    pub fn cycle_road_no(&self) -> Option<i32> {
        parse_positive(&self.cycle_road)
    }

    /// 周期图选择的车道编号（正整数；空/非法 ⇒ `None`）。
    pub fn cycle_lane_no(&self) -> Option<i32> {
        parse_positive(&self.cycle_lane)
    }

    /// 当前导出目录（去首尾空白；空串回落到默认目录）。
    pub fn export_dir_path(&self) -> PathBuf {
        let trimmed = self.export_dir.trim();
        if trimmed.is_empty() {
            PathBuf::from(r"C:\simfiles\")
        } else {
            PathBuf::from(trimmed)
        }
    }
}

/// 渲染停靠结果面板；返回需要主程序执行的 worker 动作（未点按钮为 `None`）。
///
/// `result_current_epoch` / `result_current_sim_time` 是当前视图的 epoch 与仿真时刻，
/// 用于标注快照是否过期并阻止把过期快照导出成当前结果。
pub fn results_panel_ui(
    ui: &mut egui::Ui,
    panel: &mut ResultsPanel,
    result_current_epoch: u64,
    result_current_sim_time: f64,
) -> Option<ResultsAction> {
    let mut action = None;
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("结果分析");
        ui.label("速度图单位 m/s（1 m/s = 3.6 km/h）；RSU 限速用 km/h");
        ui.horizontal(|ui| {
            if ui.button("刷新").clicked() {
                action = Some(ResultsAction::Refresh);
            }
            ui.label("导出目录");
            ui.add(
                egui::TextEdit::singleline(&mut panel.export_dir)
                    .desired_width(180.0)
                    .hint_text(r"C:\simfiles\"),
            );
        });
        if let Some((_, text)) = &panel.last_export {
            ui.label(format!("CSV 导出：{text}"));
        }
        if let Some(text) = &panel.last_chart_export {
            ui.label(format!("图表导出：{text}"));
        }
        let Some(snapshot) = &panel.snapshot else {
            ui.label("尚无结果快照：点击「刷新」读取当前仿真结果。");
            return;
        };
        let stale = snapshot_is_stale(snapshot, result_current_epoch, result_current_sim_time);
        ui.horizontal(|ui| {
            ui.label(format!(
                "当前仿真 {:.2} s · epoch {}",
                result_current_sim_time, result_current_epoch
            ));
            if ui
                .add_enabled(!stale, egui::Button::new("导出 CSV"))
                .clicked()
            {
                action = Some(ResultsAction::ExportResults {
                    dir: panel.export_dir_path(),
                    epoch: snapshot.epoch,
                    seq: snapshot.seq,
                });
            }
        });
        if stale {
            ui.colored_label(
                Color32::from_rgb(255, 150, 60),
                format!(
                    "快照已过期：快照 epoch {} / {:.2} s，当前 epoch {} / {:.2} s。请先刷新，导出已禁用。",
                    snapshot.epoch,
                    snapshot.sim_time,
                    result_current_epoch,
                    result_current_sim_time
                ),
            );
        } else {
            ui.label(format!(
                "快照 epoch {} / {:.2} s 与当前仿真一致",
                snapshot.epoch, snapshot.sim_time
            ));
        }
        ui.separator();
        ui.label(format!(
            "时刻 {:.2} s · 车辆 {} · 排队 {} 行 · 轨迹 {} 行",
            snapshot.sim_time,
            snapshot.vehicle_count,
            snapshot.queue_rows,
            snapshot.trajectory_rows
        ));
        if let Some(detector) = snapshot.detectors.iter().find(|d| d.error.is_some()) {
            ui.colored_label(
                Color32::from_rgb(255, 120, 120),
                format!("断面 {} 查询异常：{}", detector.id, detector.error.as_deref().unwrap_or("")),
            );
        }
        crate::timespace::space_time_ui(ui, snapshot);
        ui.separator();
        let mut export_cycle_clicked = false;
        let edge_label = panel.cycle_road_no().map_or_else(|| "未选".to_string(), |edge| edge.to_string());
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("周期图 · 路段 {edge_label}"));
            ui.label("车道编号");
            ui.add(
                egui::TextEdit::singleline(&mut panel.cycle_lane)
                    .desired_width(48.0)
                    .hint_text("车道"),
            );
            export_cycle_clicked = ui
                .add_enabled(!stale, egui::Button::new("导出周期 CSV"))
                .clicked();
        });
        if export_cycle_clicked {
            let result = match (panel.cycle_road_no(), panel.cycle_lane_no()) {
                (Some(road), Some(lane)) => match cycle_csv_texts(snapshot, road, lane) {
                    Some((delay_csv, stop_csv)) => {
                        let dir = panel.export_dir_path();
                        write_cycle_csvs(&dir, &delay_csv, &stop_csv)
                            .map(|(a, b)| format!("已写入 {}，{}", a.display(), b.display()))
                            .unwrap_or_else(|e| format!("失败：{e}"))
                    }
                    None => "未生成：请确认该路段有信号周期且仿真时刻 ≥ 1 s".to_string(),
                },
                _ => "失败：请填写正整数的路段编号与车道编号".to_string(),
            };
            panel.last_cycle_export = Some(result);
        }
        if let Some(text) = &panel.last_cycle_export {
            ui.label(format!("周期 CSV 导出：{text}"));
        }
        ui.separator();

        let export_dir = panel.export_dir_path();
        let mut charts = chart_data(snapshot, &panel.history);
        if let (Some(road), Some(lane)) = (panel.cycle_road_no(), panel.cycle_lane_no()) {
            charts.extend(cycle_charts(snapshot, road, lane));
        }
        for (index, chart) in charts.iter().enumerate() {
            chart_ui(ui, index, chart);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!stale, egui::Button::new("导出 PNG"))
                    .clicked()
                {
                    let result = export_chart(&export_dir, index, chart, ChartFormat::Png);
                    panel.last_chart_export = Some(format_chart_result(result));
                }
                if ui
                    .add_enabled(!stale, egui::Button::new("导出 SVG"))
                    .clicked()
                {
                    let result = export_chart(&export_dir, index, chart, ChartFormat::Svg);
                    panel.last_chart_export = Some(format_chart_result(result));
                }
            });
            ui.separator();
        }
    });
    action
}

fn parse_positive(text: &str) -> Option<i32> {
    text.trim().parse::<i32>().ok().filter(|v| *v > 0)
}

/// 写两份周期 CSV（13 位毫秒戳前缀，文件名与原版同后缀）。
fn write_cycle_csvs(
    dir: &Path,
    delay_csv: &str,
    stop_csv: &str,
) -> Result<(PathBuf, PathBuf), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("创建导出目录失败 {}：{e}", dir.display()))?;
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| format!("系统时间异常：{e}"))?
        .as_millis();
    let delay_path = dir.join(format!("{ms}-simdelay.csv"));
    let stop_path = dir.join(format!("{ms}-simStopTimes.csv"));
    std::fs::write(&delay_path, delay_csv)
        .map_err(|e| format!("写 {} 失败：{e}", delay_path.display()))?;
    std::fs::write(&stop_path, stop_csv)
        .map_err(|e| format!("写 {} 失败：{e}", stop_path.display()))?;
    Ok((delay_path, stop_path))
}

fn format_chart_result(result: Result<PathBuf, String>) -> String {
    match result {
        Ok(path) => format!("已写入 {}", path.display()),
        Err(err) => format!("失败：{err}"),
    }
}

/// 单图导出到目录：文件名 `chart_{序号+1}_{标题}.{ext}`（标题里路径分隔符等替换为 `_`）。
pub fn export_chart(
    dir: &Path,
    index: usize,
    chart: &ChartData,
    format: ChartFormat,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("创建导出目录失败 {}：{e}", dir.display()))?;
    let stem = format!("chart_{:02}_{}", index + 1, sanitize_file_stem(&chart.title));
    let path = dir.join(format!("{stem}.{}", format.extension()));
    write_chart(&path, chart, format)
}

fn sanitize_file_stem(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    for ch in title.chars() {
        if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            out.push('_');
        } else if ch.is_whitespace() {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "chart".to_string()
    } else {
        trimmed.to_string()
    }
}

fn chart_ui(ui: &mut egui::Ui, index: usize, chart: &ChartData) {
    ui.label(format!(
        "{}. {}（{}）",
        index + 1,
        chart.title,
        chart.y_label
    ));
    if chart.series.iter().all(|s| s.points.is_empty()) {
        ui.label("暂无数据");
        return;
    }
    let mut lines: Vec<(String, Vec<[f64; 2]>, Color32)> = Vec::new();
    for (series_index, series) in chart.series.iter().enumerate() {
        let points: Vec<[f64; 2]> = series
            .points
            .iter()
            .copied()
            .filter(|p| p[0].is_finite() && p[1].is_finite())
            .collect();
        if points.is_empty() {
            continue;
        }
        let [r, g, b] = chart_series_color(series_index);
        lines.push((
            series.name.clone(),
            points,
            Color32::from_rgb(r, g, b),
        ));
    }
    Plot::new(format!("result_chart_{index}"))
        .height(150.0)
        .allow_zoom(false)
        .allow_drag(false)
        .allow_scroll(false)
        .legend(egui_plot::Legend::default())
        .show(ui, |plot_ui| {
            for (name, points, color) in lines {
                plot_ui.line(Line::new(name, points).color(color));
            }
        });
    ui.label(format!("x: {}", chart.x_label));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::results::{
        ChartSeries, DetectorSample, DetectorSnapshot, EdgeSeries, QueueSeries,
    };

    fn snapshot(epoch: u64) -> ResultSnapshot {
        ResultSnapshot {
            epoch,
            seq: 3,
            sim_time: 1.5,
            vehicle_count: 2,
            trajectory_rows: 15,
            queue_rows: 2,
            queue_series: vec![QueueSeries {
                edge: 1,
                lane: 1,
                points: vec![[1.0, 3.0]],
            }],
            edge_series: vec![EdgeSeries {
                edge: 1,
                speed: vec![[0.1, 8.0]],
                entrance: vec![[0.1, 1.0]],
                travel_time: vec![[0.1, 4.0]],
            }],
            detectors: vec![DetectorSnapshot {
                id: 5,
                road_no: 1,
                lane_no: 1,
                sample: Some(DetectorSample {
                    sim_time: 1.5,
                    count: 2,
                    avg_speed: Some(9.0),
                    interval: 1,
                }),
                error: None,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn results_panel_reset_for_epoch_clears_snapshot_history_export_and_cycle_receipt() {
        let mut panel = ResultsPanel::default();
        panel.push_snapshot(&snapshot(1));
        assert!(panel.snapshot.is_some());
        assert_eq!(panel.history.len_for(5), 1);
        panel.set_export_result(1, "显示仿真结果成功", &["a.csv".to_string()], &[]);
        assert!(panel.last_export.as_ref().unwrap().1.contains("新增 1 个文件"));
        panel.set_export_result(
            1,
            "显示仿真结果成功",
            &["b.csv".to_string()],
            &["写轨迹结果文件失败：磁盘满".to_string()],
        );
        let (_, text) = panel.last_export.as_ref().unwrap();
        assert!(text.contains("新增 1 个文件") && text.contains("失败 1 项"), "{text}");
        assert!(text.contains("写轨迹结果文件失败"), "{text}");
        panel.set_export_result(
            1,
            "显示仿真结果成功",
            &[],
            &["写队列结果文件失败：拒绝访问".to_string(), "写轨迹结果文件失败：拒绝访问".to_string()],
        );
        let (_, text) = panel.last_export.as_ref().unwrap();
        assert!(text.contains("未新增文件") && text.contains("失败 2 项"), "{text}");
        panel.last_cycle_export = Some("周期回执".to_string());
        panel.cycle_road = "12".to_string();
        panel.export_dir = "temp/out".to_string();
        panel.reset_for_epoch();
        assert!(panel.snapshot.is_none());
        assert!(panel.last_export.is_none());
        assert_eq!(panel.history.len_for(5), 0);
        assert!(panel.last_cycle_export.is_none(), "周期导出回执随 epoch 清空");
        assert_eq!(panel.cycle_road, "12", "周期图路段选择不因 epoch 复位");
        assert_eq!(panel.export_dir, "temp/out", "导出目录不因 epoch 复位");
    }

    #[test]
    fn export_result_status_reflects_receipt_and_stale_message_stays_separate() {
        let success = liikesim_rs::result_api::SUCCESS_TEXT;
        let mut panel = ResultsPanel::default();

        panel.set_export_result(1, success, &["a.csv".into(), "b.csv".into()], &[]);
        let text = &panel.last_export.as_ref().expect("回执").1;
        assert!(text.starts_with("成功 · 新增 2 个文件"), "{text}");
        assert!(!text.contains(success), "GUI 不直接复读协议成功串：{text}");

        panel.set_export_result(
            1,
            success,
            &["a.csv".into()],
            &["写轨迹结果文件失败：磁盘满".into()],
        );
        let text = &panel.last_export.as_ref().expect("回执").1;
        assert!(text.starts_with("部分成功 · 新增 1 个文件"), "{text}");
        assert!(text.contains("失败 1 项"), "{text}");
        assert!(!text.contains(success), "{text}");

        panel.set_export_result(
            1,
            success,
            &[],
            &[
                "结果目录不可用：bad".into(),
                "写轨迹结果文件失败：拒绝访问".into(),
            ],
        );
        let text = &panel.last_export.as_ref().expect("回执").1;
        assert!(text.starts_with("全部失败"), "{text}");
        assert!(text.contains("未新增文件") && text.contains("失败 2 项"), "{text}");
        assert!(!text.contains(success), "全败不得出现成功标题：{text}");

        let stale = "结果快照已过期（快照 epoch 1 seq 2，当前 epoch 1 seq 3），请刷新后再导出";
        panel.set_export_result(1, stale, &[], &[]);
        let text = &panel.last_export.as_ref().expect("回执").1;
        assert_eq!(text, stale, "过期快照只显示拒绝原因，不叠加成功/未新增文件");
    }

    #[test]
    fn export_dir_path_trims_and_falls_back_to_default() {
        let mut panel = ResultsPanel::default();
        assert_eq!(panel.export_dir_path(), PathBuf::from(r"C:\simfiles\"));
        panel.export_dir = "  temp/out  ".to_string();
        assert_eq!(panel.export_dir_path(), PathBuf::from("temp/out"));
    }

    #[test]
    fn export_chart_writes_sanitized_filename_for_both_formats() {
        let dir = std::env::temp_dir().join(format!(
            "liikesim-gui-results-panel-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let chart = ChartData {
            title: "断面 流量/测试".to_string(),
            x_label: "t".to_string(),
            y_label: "y".to_string(),
            series: vec![ChartSeries {
                name: "5号断面".to_string(),
                points: vec![[0.0, 1.0], [1.0, 2.0]],
            }],
        };
        let svg = export_chart(&dir, 0, &chart, ChartFormat::Svg).unwrap();
        let png = export_chart(&dir, 0, &chart, ChartFormat::Png).unwrap();
        assert_eq!(svg.file_name().unwrap(), "chart_01_断面_流量_测试.svg");
        assert_eq!(png.file_name().unwrap(), "chart_01_断面_流量_测试.png");
        assert!(svg.is_file() && png.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cycle_inputs_parse_positive_and_csv_writer_uses_millis_names() {
        let mut panel = ResultsPanel::default();
        assert_eq!(panel.cycle_road_no(), None);
        panel.cycle_road = " 12 ".into();
        panel.cycle_lane = "3".into();
        assert_eq!((panel.cycle_road_no(), panel.cycle_lane_no()), (Some(12), Some(3)));
        panel.cycle_lane = "0".into();
        assert_eq!(panel.cycle_lane_no(), None);
        let dir = std::env::temp_dir().join(format!(
            "liikesim-gui-cycle-csv-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let (a, b) = write_cycle_csvs(&dir, "D\r\n", "S\r\n").unwrap();
        let a_name = a.file_name().unwrap().to_string_lossy().to_string();
        let b_name = b.file_name().unwrap().to_string_lossy().to_string();
        let a_prefix = a_name.strip_suffix("-simdelay.csv").expect("后缀");
        let b_prefix = b_name.strip_suffix("-simStopTimes.csv").expect("后缀");
        assert_eq!(a_prefix.len(), 13, "13 位毫秒戳前缀：{a_name}");
        assert_eq!(b_prefix.len(), 13, "13 位毫秒戳前缀：{b_name}");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "D\r\n");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "S\r\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn panel_renders_headlessly_with_and_without_snapshot() {
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        let mut panel = ResultsPanel::default();
        panel.visible = true;
        let _ = crate::run_ui_headless(&ctx, raw.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let action = results_panel_ui(ui, &mut panel, 0, 0.0);
                assert!(action.is_none(), "无点击时不应有动作");
            });
        });
        let mut panel = ResultsPanel::default();
        panel.push_snapshot(&snapshot(1));
        let _ = crate::run_ui_headless(&ctx, raw.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = results_panel_ui(ui, &mut panel, 1, 1.5);
            });
        });
        assert_eq!(panel.history.len_for(5), 1);
        // 过期状态可无头渲染（区别于匹配状态，不改变面板历史）。
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = results_panel_ui(ui, &mut panel, 2, 9.0);
            });
        });
        assert_eq!(panel.history.len_for(5), 1);
    }

    #[test]
    fn snapshot_staleness_checks_epoch_and_time() {
        let snap = snapshot(1);
        assert!(!snapshot_is_stale(&snap, 1, snap.sim_time));
        assert!(snapshot_is_stale(&snap, 2, snap.sim_time));
        assert!(snapshot_is_stale(&snap, 1, snap.sim_time + 0.1));
        assert!(snapshot_is_stale(&snap, 1, snap.sim_time - 0.1));
    }

    #[test]
    fn speed_unit_conversions_roundtrip() {
        assert!((speed_kmh_from_ms(10.0) - 36.0).abs() < 1e-9);
        assert!((speed_ms_from_kmh(108.0) - 30.0).abs() < 1e-9);
        assert!((speed_kmh_from_ms(speed_ms_from_kmh(60.0)) - 60.0).abs() < 1e-9);
    }
}
