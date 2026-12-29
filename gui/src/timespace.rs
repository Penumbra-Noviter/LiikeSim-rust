//! 0.6.0 时空分析：速度时空图、排队演化与入口积压对照。
//!
//! - 速度时空网格由 GUI worker 在每步推进后从 `Simulator::vehicles()` 采样：只统计
//!   路段相位（`conn.is_none()`、`0 <= pos <= length`）的车辆，按（边、空间格、时间格）
//!   累计均速与样本数。采样只存在于 GUI 侧，不进入主库结果记录器、协议输出或 G1。
//! - 入口积压由 worker 记录整秒桶内最后一步的 `Simulator::deferred_total()`（待入车辆数）。
//! - 面板显示：速度时空热图（x=时间，y=路段按主链顺序堆叠并按长度分格，颜色=均速）、
//!   排队演化（各路段跨车道最大排队长度）、入口积压曲线。

use std::collections::BTreeMap;

use eframe::egui::{self, Align2, Color32, ColorImage, FontId, Rect, Sense, Stroke, TextureOptions, pos2, vec2};
use egui_plot::{Legend, Line, Plot};

use liikesim_rs::network::Network;
use liikesim_rs::sim::Simulator;

use crate::results::{QueueSeries, ResultSnapshot};

/// 速度时空图的时间格宽度（秒）。
pub const SPACE_TIME_BIN_S: f64 = 10.0;
/// 速度时空图的基础空间格宽度（米；每条路段至少 1 格）。
pub const SPACE_TIME_CELL_M: f64 = 20.0;
/// 无车辆样本格的颜色（与速度色标区分）。
pub const NO_DATA_RGB: [u8; 3] = [46, 49, 58];

/// 一张速度时空网格（`ResultSnapshot` 携带；worker 步进累计）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TimeSpaceGrid {
    /// 时间格宽度（秒）。
    pub time_bin_s: f64,
    /// 空间格宽度（米）。
    pub space_bin_m: f64,
    /// 路段定义（按主链 `edge_order` 在前、其余按路段号升序）。
    pub edges: Vec<TimeSpaceEdge>,
}

/// 单条路段在时空网格中的行带定义与样本。
#[derive(Debug, Clone, PartialEq)]
pub struct TimeSpaceEdge {
    /// 路段编号。
    pub edge: i32,
    /// 路段长度（米；用于标签与空间分格）。
    pub length: f64,
    /// 空间格数（≥ 1）。
    pub bins: usize,
    /// 非空样本格（按 `(time_bin, space_bin)` 升序）。
    pub cells: Vec<TimeSpaceCell>,
}

/// 一个（时间格, 空间格）的均速样本。
#[derive(Debug, Clone, PartialEq)]
pub struct TimeSpaceCell {
    /// 时间格序号（`floor(sim_time / time_bin_s)`）。
    pub time_bin: i64,
    /// 空间格序号（`0` = 路段起点侧）。
    pub space_bin: usize,
    /// 格内车辆样本平均速度（m/s）。
    pub mean_speed: f64,
    /// 格内车辆样本数。
    pub sample_count: u32,
}

impl TimeSpaceGrid {
    /// 全部路段的空间格行数之和（空网格为 0）。
    pub fn row_count(&self) -> usize {
        self.edges.iter().map(|edge| edge.bins).sum()
    }

    /// 全部样本格的最大时间格（无样本 `None`）。
    pub fn max_time_bin(&self) -> Option<i64> {
        self.edges
            .iter()
            .flat_map(|edge| edge.cells.iter())
            .map(|cell| cell.time_bin)
            .max()
    }

    /// 全部样本格的最大均速（无样本 `None`）。
    pub fn max_speed(&self) -> Option<f64> {
        self.edges
            .iter()
            .flat_map(|edge| edge.cells.iter())
            .map(|cell| cell.mean_speed)
            .filter(|speed| speed.is_finite())
            .reduce(f64::max)
    }

    /// 色标上限：按最大均速向上取到 5 m/s 整数倍（至少 5；无样本 30）。
    pub fn ceiling_ms(&self) -> f64 {
        match self.max_speed() {
            Some(speed) => ((speed / 5.0).ceil() * 5.0).max(5.0),
            None => 30.0,
        }
    }

    /// 图像列数：至少覆盖当前仿真时刻与已有样本的最大时间格。
    pub fn time_columns(&self, sim_time: f64) -> usize {
        let from_time = if self.time_bin_s > 0.0 && sim_time.is_finite() && sim_time >= 0.0 {
            (sim_time / self.time_bin_s).floor() as i64
        } else {
            -1
        };
        let end = self.max_time_bin().unwrap_or(-1).max(from_time);
        if end < 0 { 1 } else { (end + 1) as usize }
    }

    /// 生成速度时空图 RGBA 图像：行优先，顶行 = 第一条路段起点侧，逐行向下。
    pub fn speed_image(&self, columns: usize) -> ColorImage {
        let columns = columns.max(1);
        let height = self.row_count();
        if height == 0 {
            return ColorImage::new([0, 0], Vec::new());
        }
        let ceiling = self.ceiling_ms();
        let empty = Color32::from_rgb(NO_DATA_RGB[0], NO_DATA_RGB[1], NO_DATA_RGB[2]);
        let mut pixels = vec![empty; columns * height];
        let mut row_offset = 0usize;
        for edge in &self.edges {
            for cell in &edge.cells {
                if cell.time_bin < 0 || cell.space_bin >= edge.bins {
                    continue;
                }
                let col = cell.time_bin as usize;
                if col >= columns {
                    continue;
                }
                let rgb = speed_color_rgb(cell.mean_speed, ceiling);
                let row = row_offset + cell.space_bin;
                pixels[row * columns + col] = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            }
            row_offset += edge.bins;
        }
        ColorImage::new([columns, height], pixels)
    }
}

/// 速度 → 颜色：0 m/s 红、半程黄、上限绿；超界夹紧。
pub fn speed_color_rgb(speed_ms: f64, ceiling_ms: f64) -> [u8; 3] {
    let ceiling = if ceiling_ms.is_finite() && ceiling_ms > 0.0 {
        ceiling_ms
    } else {
        30.0
    };
    let t = if speed_ms.is_finite() {
        (speed_ms / ceiling).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let red = [220u8, 50, 40];
    let yellow = [245u8, 200, 60];
    let green = [40u8, 160, 80];
    let lerp = |a: [u8; 3], b: [u8; 3], u: f64| -> [u8; 3] {
        [
            (f64::from(a[0]) + (f64::from(b[0]) - f64::from(a[0])) * u).round() as u8,
            (f64::from(a[1]) + (f64::from(b[1]) - f64::from(a[1])) * u).round() as u8,
            (f64::from(a[2]) + (f64::from(b[2]) - f64::from(a[2])) * u).round() as u8,
        ]
    };
    if t < 0.5 {
        lerp(red, yellow, t * 2.0)
    } else {
        lerp(yellow, green, (t - 0.5) * 2.0)
    }
}

#[derive(Debug, Clone, Copy)]
struct EdgeSpec {
    edge: i32,
    length: f64,
    bins: usize,
}

/// 时空网格采样器：按网络初始化路段行带，逐物理步累计样本。
///
/// `clear()` 清空累计样本但保留网络行带（`Reset` 复用同一路网）；`LoadNetwork` 重建本对象。
#[derive(Debug, Clone)]
pub struct TimeSpaceRecorder {
    time_bin_s: f64,
    space_bin_m: f64,
    edges: Vec<EdgeSpec>,
    lookup: BTreeMap<i32, (f64, usize)>,
    cells: BTreeMap<(i32, i64, usize), (f64, u32)>,
}

impl TimeSpaceRecorder {
    /// 按网络构造：路段顺序 = `edge_order`（去重且存在的）在前，其余路段号升序在后。
    pub fn from_network(net: &Network) -> Self {
        Self::from_network_with(net, SPACE_TIME_BIN_S, SPACE_TIME_CELL_M)
    }

    /// 显式格宽构造（单测可指定小格）。
    pub fn from_network_with(net: &Network, time_bin_s: f64, space_bin_m: f64) -> Self {
        let time_bin_s = if time_bin_s.is_finite() && time_bin_s > 0.0 {
            time_bin_s
        } else {
            SPACE_TIME_BIN_S
        };
        let space_bin_m = if space_bin_m.is_finite() && space_bin_m > 0.0 {
            space_bin_m
        } else {
            SPACE_TIME_CELL_M
        };
        let mut ordered: Vec<i32> = Vec::new();
        for &edge in &net.edge_order {
            if net.roads.contains_key(&edge) && !ordered.contains(&edge) {
                ordered.push(edge);
            }
        }
        let mut rest: Vec<i32> = net
            .roads
            .keys()
            .copied()
            .filter(|edge| !ordered.contains(edge))
            .collect();
        rest.sort_unstable();
        ordered.extend(rest);

        let mut edges = Vec::with_capacity(ordered.len());
        let mut lookup = BTreeMap::new();
        for edge in ordered {
            let raw_length = net.roads.get(&edge).map_or(0.0, |road| road.length);
            let length = if raw_length.is_finite() && raw_length > 0.0 {
                raw_length
            } else {
                0.0
            };
            let bins = if length > 0.0 {
                ((length / space_bin_m).ceil() as usize).max(1)
            } else {
                1
            };
            edges.push(EdgeSpec { edge, length, bins });
            lookup.insert(edge, (length, bins));
        }
        Self {
            time_bin_s,
            space_bin_m,
            edges,
            lookup,
            cells: BTreeMap::new(),
        }
    }

    /// 清空累计样本（保留网络行带定义）。
    pub fn clear(&mut self) {
        self.cells.clear();
    }

    /// 记录一步：遍历在路段相位、位置与速度有效的车辆，按（边、时间格、空间格）累加。
    pub fn record_step(&mut self, sim: &Simulator) {
        let time = sim.current_time();
        if !time.is_finite() || time < 0.0 {
            return;
        }
        let time_bin = (time / self.time_bin_s).floor() as i64;
        let mut vehicles: Vec<_> = sim.vehicles().values().collect();
        vehicles.sort_by(|a, b| a.id.cmp(&b.id));
        for vehicle in vehicles {
            if vehicle.conn.is_some() {
                continue;
            }
            let Some(&(length, bins)) = self.lookup.get(&vehicle.edge) else {
                continue;
            };
            if length <= 0.0
                || !vehicle.pos.is_finite()
                || vehicle.pos < 0.0
                || !vehicle.speed.is_finite()
                || vehicle.speed < 0.0
            {
                continue;
            }
            let ratio = (vehicle.pos / length).clamp(0.0, 1.0);
            let space_bin = ((ratio * bins as f64).floor() as usize).min(bins - 1);
            let entry = self
                .cells
                .entry((vehicle.edge, time_bin, space_bin))
                .or_insert((0.0, 0));
            entry.0 += vehicle.speed;
            entry.1 = entry.1.saturating_add(1);
        }
    }

    /// 导出当前累计快照（按路段与 `(time_bin, space_bin)` 排序）。
    pub fn snapshot(&self) -> TimeSpaceGrid {
        let edges = self
            .edges
            .iter()
            .map(|spec| {
                let cells = self
                    .cells
                    .range((spec.edge, i64::MIN, 0)..=(spec.edge, i64::MAX, usize::MAX))
                    .map(|(&(_edge, time_bin, space_bin), &(sum, count))| TimeSpaceCell {
                        time_bin,
                        space_bin,
                        mean_speed: if count > 0 {
                            sum / f64::from(count)
                        } else {
                            0.0
                        },
                        sample_count: count,
                    })
                    .collect();
                TimeSpaceEdge {
                    edge: spec.edge,
                    length: spec.length,
                    bins: spec.bins,
                    cells,
                }
            })
            .collect();
        TimeSpaceGrid {
            time_bin_s: self.time_bin_s,
            space_bin_m: self.space_bin_m,
            edges,
        }
    }
}

/// 各路段跨车道最大排队长度序列（按 `edge_order` 排序；同一时刻取最大）。
pub fn queue_edge_max_series(
    queue_series: &[QueueSeries],
    edge_order: &[i32],
) -> Vec<(i32, Vec<[f64; 2]>)> {
    let mut per_edge: BTreeMap<i32, Vec<[f64; 2]>> = BTreeMap::new();
    for series in queue_series {
        let points = per_edge.entry(series.edge).or_default();
        for point in &series.points {
            if point[0].is_finite() && point[1].is_finite() {
                points.push(*point);
            }
        }
    }
    let mut edges: Vec<i32> = per_edge.keys().copied().collect();
    edges.sort_by_key(|edge| {
        (
            edge_order.iter().position(|candidate| candidate == edge).unwrap_or(usize::MAX),
            *edge,
        )
    });
    edges
        .into_iter()
        .filter_map(|edge| {
            let mut points = per_edge.remove(&edge)?;
            points.sort_by(|a, b| a[0].total_cmp(&b[0]));
            let mut merged: Vec<[f64; 2]> = Vec::with_capacity(points.len());
            for point in points {
                if let Some(last) = merged.last_mut()
                    && (last[0] - point[0]).abs() <= 1e-9
                {
                    last[1] = last[1].max(point[1]);
                    continue;
                }
                merged.push(point);
            }
            Some((edge, merged))
        })
        .collect()
}

/// 结果面板「时空分析」区块：速度时空热图 + 排队演化 + 入口积压。
pub fn space_time_ui(ui: &mut egui::Ui, snapshot: &ResultSnapshot) {
    ui.separator();
    ui.strong("时空分析");
    draw_speed_heatmap(ui, snapshot);
    draw_queue_evolution(ui, snapshot);
    draw_pending_backlog(ui, snapshot);
}

fn draw_speed_heatmap(ui: &mut egui::Ui, snapshot: &ResultSnapshot) {
    let grid = &snapshot.space_time;
    let time_bin_s = if grid.time_bin_s > 0.0 {
        grid.time_bin_s
    } else {
        SPACE_TIME_BIN_S
    };
    let space_bin_m = if grid.space_bin_m > 0.0 {
        grid.space_bin_m
    } else {
        SPACE_TIME_CELL_M
    };
    ui.label(format!(
        "速度时空图（x=时间，窗 {time_bin_s:.0} s；y=路段按主链顺序堆叠，空间格 {space_bin_m:.0} m；颜色=车辆均速）"
    ));
    let total_rows = grid.row_count();
    let has_cells = grid.edges.iter().any(|edge| !edge.cells.is_empty());
    if total_rows == 0 || !has_cells {
        ui.label("暂无车辆速度样本（推进仿真并刷新后显示）");
        return;
    }
    let columns = grid.time_columns(snapshot.sim_time);
    let image = grid.speed_image(columns);
    let texture = ui.ctx().load_texture_cached(
        "space_time_heatmap",
        egui::Id::unique(("space_time_heatmap", snapshot.epoch, snapshot.seq)),
        image,
        TextureOptions::NEAREST,
    );
    let ceiling = grid.ceiling_ms();
    let legend_height = 18.0;
    let height = ((total_rows as f32 * 7.0).clamp(120.0, 420.0) + legend_height).max(140.0);
    let width = ui.available_width().max(200.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let plot_rect = Rect::from_min_max(
        pos2(rect.left() + 92.0, rect.top() + 2.0),
        pos2(rect.right() - 6.0, rect.bottom() - 16.0 - legend_height),
    );
    if plot_rect.width() <= 1.0 || plot_rect.height() <= 1.0 {
        return;
    }
    let painter = ui.painter_at(rect);
    let text_color = ui.visuals().text_color();
    let font = FontId::proportional(11.0);
    painter.image(
        texture.id(),
        plot_rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    let mut y = plot_rect.top();
    let last_edge = grid.edges.len().saturating_sub(1);
    for (index, edge) in grid.edges.iter().enumerate() {
        let band_height = plot_rect.height() * edge.bins as f32 / total_rows as f32;
        painter.text(
            pos2(plot_rect.left() - 4.0, y + band_height / 2.0),
            Align2::RIGHT_CENTER,
            format!("路段{} {:.0}m", edge.edge, edge.length),
            font.clone(),
            text_color,
        );
        y += band_height;
        if index < last_edge {
            painter.line_segment(
                [pos2(plot_rect.left(), y), pos2(plot_rect.right(), y)],
                Stroke::new(1.0, Color32::from_gray(90)),
            );
        }
    }
    painter.text(
        pos2(plot_rect.left(), plot_rect.bottom() + 2.0),
        Align2::LEFT_TOP,
        "0 s",
        font.clone(),
        text_color,
    );
    painter.text(
        pos2(plot_rect.right(), plot_rect.bottom() + 2.0),
        Align2::RIGHT_TOP,
        format!("{:.0} s", columns as f64 * time_bin_s),
        font.clone(),
        text_color,
    );
    let legend_y = rect.bottom() - legend_height + 2.0;
    let swatch = |color: Color32, label: &str, x: f32| -> f32 {
        painter.rect_filled(
            Rect::from_min_size(pos2(x, legend_y + 3.0), vec2(10.0, 10.0)),
            1.0,
            color,
        );
        let used = painter.text(
            pos2(x + 13.0, legend_y + 8.0),
            Align2::LEFT_CENTER,
            label,
            font.clone(),
            text_color,
        );
        used.right() + 10.0
    };
    let mut x = plot_rect.left();
    x = swatch(Color32::from_rgb(220, 50, 40), "0 m/s", x);
    x = swatch(Color32::from_rgb(245, 200, 60), "中段", x);
    let high = speed_color_rgb(ceiling, ceiling);
    x = swatch(Color32::from_rgb(high[0], high[1], high[2]), &format!("{ceiling:.0} m/s"), x);
    let _ = swatch(
        Color32::from_rgb(NO_DATA_RGB[0], NO_DATA_RGB[1], NO_DATA_RGB[2]),
        "无样本",
        x,
    );
}

fn draw_queue_evolution(ui: &mut egui::Ui, snapshot: &ResultSnapshot) {
    let edge_order: Vec<i32> = snapshot.space_time.edges.iter().map(|edge| edge.edge).collect();
    let series = queue_edge_max_series(&snapshot.queue_series, &edge_order);
    ui.label("排队演化（x=时间；各路段跨车道最大排队长度，m）");
    if series.is_empty() {
        ui.label("暂无排队样本（该路网可能没有信控车道）");
        return;
    }
    let end_x = snapshot.sim_time.max(1.0);
    Plot::new("space_time_queue_plot")
        .height(110.0)
        .allow_zoom(false)
        .allow_drag(false)
        .allow_scroll(false)
        .legend(Legend::default())
        .include_x(0.0)
        .include_x(end_x)
        .show(ui, |plot_ui| {
            for (index, (edge, points)) in series.iter().enumerate() {
                let [r, g, b] = crate::results::chart_series_color(index);
                plot_ui.line(
                    Line::new(format!("{edge}号路段"), points.clone())
                        .color(Color32::from_rgb(r, g, b)),
                );
            }
        });
}

fn draw_pending_backlog(ui: &mut egui::Ui, snapshot: &ResultSnapshot) {
    ui.label("入口积压（x=时间；按秒桶记录的待入车辆数）");
    if snapshot.pending_series.is_empty() {
        ui.label("暂无入口积压样本（推进仿真并刷新后显示）");
        return;
    }
    if let Some(last) = snapshot.pending_series.last() {
        ui.label(format!("最新待入：{:.0} 辆（{:.0} s）", last[1], last[0]));
    }
    let end_x = snapshot.sim_time.max(1.0);
    Plot::new("space_time_pending_plot")
        .height(90.0)
        .allow_zoom(false)
        .allow_drag(false)
        .allow_scroll(false)
        .include_x(0.0)
        .include_x(end_x)
        .show(ui, |plot_ui| {
            plot_ui.line(
                Line::new("入口待入", snapshot.pending_series.clone())
                    .color(Color32::from_rgb(214, 39, 40)),
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::HashMap;

    use liikesim_rs::network::{LaneInfo, Road};
    use liikesim_rs::sim::{Landing, VehicleParams};

    fn road(edge: i32, length: f64) -> Road {
        Road {
            edge,
            length,
            lane_num: 1,
            width: 3.5,
            points: vec![(0.0, 0.0), (length, 0.0)],
            lane_widths: vec![3.5],
            lane_numbers: vec![1],
            lanes: vec![LaneInfo {
                no: 1,
                width: 3.5,
                speed: 30.0,
                acceleration: false,
                solid_left: Vec::new(),
                solid_right: Vec::new(),
                node_id: 0,
            }],
            speed_limit: 30.0,
            name: String::new(),
        }
    }

    fn test_network() -> Network {
        let mut net = Network::default();
        net.roads = HashMap::from([(1, road(1, 100.0)), (2, road(2, 40.0))]);
        net.edge_order = vec![2];
        net
    }

    #[test]
    fn speed_color_maps_red_yellow_green_and_clamps() {
        assert_eq!(speed_color_rgb(0.0, 30.0), [220, 50, 40]);
        assert_eq!(speed_color_rgb(15.0, 30.0), [245, 200, 60]);
        assert_eq!(speed_color_rgb(30.0, 30.0), [40, 160, 80]);
        assert_eq!(speed_color_rgb(60.0, 30.0), [40, 160, 80]);
        assert_eq!(speed_color_rgb(f64::NAN, 30.0), [220, 50, 40]);
        assert_eq!(speed_color_rgb(0.0, 0.0), speed_color_rgb(0.0, 30.0));
    }

    #[test]
    fn recorder_orders_edges_chain_first_and_bins_by_length() {
        let net = test_network();
        let recorder = TimeSpaceRecorder::from_network(&net);
        let grid = recorder.snapshot();
        assert_eq!(grid.edges.len(), 2);
        assert_eq!(grid.edges[0].edge, 2, "主链 edge_order 在前");
        assert_eq!(grid.edges[1].edge, 1, "其余路段按编号升序");
        assert_eq!(grid.edges[0].bins, 2, "40 m / 20 m = 2 格");
        assert_eq!(grid.edges[1].bins, 5, "100 m / 20 m = 5 格");
        assert_eq!(grid.row_count(), 7);
    }

    #[test]
    fn recorder_aggregates_by_time_edge_space_bin_and_skips_connectors() {
        let net = test_network();
        let mut recorder = TimeSpaceRecorder::from_network_with(&net, 1.0, 25.0);
        let scene_net = net.clone();
        let mut sim = Simulator::new(scene_net, 0.1);
        let fast = VehicleParams { norm_speed: 10.0, ..Default::default() };
        let slow = VehicleParams { norm_speed: 2.0, ..Default::default() };
        sim.insert_external_vehicle("slow", &slow, Landing::on_road(1, 1, 50.0));
        sim.insert_external_vehicle("fast", &fast, Landing::on_road(1, 1, 5.0));
        sim.insert_external_vehicle("ramp", &VehicleParams { norm_speed: 6.0, ..Default::default() }, Landing::on_road(2, 1, 39.0));
        recorder.record_step(&sim);
        let grid = recorder.snapshot();
        let edge1 = grid.edges.iter().find(|edge| edge.edge == 1).expect("路段 1");
        assert_eq!(edge1.bins, 4);
        assert_eq!(edge1.cells.len(), 2);
        let bin0 = edge1.cells.iter().find(|cell| cell.space_bin == 0).unwrap();
        assert_eq!((bin0.time_bin, bin0.sample_count), (0, 1));
        assert!((bin0.mean_speed - 10.0).abs() < 1e-9, "fast 在 5 m → 0 格：{}", bin0.mean_speed);
        let bin2 = edge1.cells.iter().find(|cell| cell.space_bin == 2).unwrap();
        assert!((bin2.mean_speed - 2.0).abs() < 1e-9, "slow 在 50 m → 2 格：{}", bin2.mean_speed);
        let edge2 = grid.edges.iter().find(|edge| edge.edge == 2).unwrap();
        assert_eq!(edge2.bins, 2);
        assert_eq!(edge2.cells.len(), 1);
        assert_eq!(edge2.cells[0].space_bin, 1, "39 m / 25 m → 末格");
        assert!((edge2.cells[0].mean_speed - 6.0).abs() < 1e-9);

        // 同一格内两辆车：均速 = 算术平均、样本数累加；清空后同一步重采。
        sim.insert_external_vehicle("fast2", &fast, Landing::on_road(1, 1, 8.0));
        recorder.clear();
        recorder.record_step(&sim);
        let grid = recorder.snapshot();
        let edge1 = grid.edges.iter().find(|edge| edge.edge == 1).expect("路段 1");
        let bin0 = edge1.cells.iter().find(|cell| cell.space_bin == 0).unwrap();
        assert_eq!(bin0.sample_count, 2);
        assert!((bin0.mean_speed - 10.0).abs() < 1e-9, "两车同速：{}", bin0.mean_speed);
    }

    #[test]
    fn recorder_clear_keeps_layout_and_grid_image_uses_no_data_background() {
        let net = test_network();
        let mut recorder = TimeSpaceRecorder::from_network_with(&net, 10.0, 50.0);
        recorder.clear();
        let grid = recorder.snapshot();
        assert_eq!(grid.edges.len(), 2, "clear 保留行带定义");
        assert!(grid.edges.iter().all(|edge| edge.cells.is_empty()));

        let grid = TimeSpaceGrid {
            time_bin_s: 10.0,
            space_bin_m: 20.0,
            edges: vec![
                TimeSpaceEdge {
                    edge: 1,
                    length: 60.0,
                    bins: 3,
                    cells: vec![
                        TimeSpaceCell { time_bin: 0, space_bin: 0, mean_speed: 0.0, sample_count: 1 },
                        TimeSpaceCell { time_bin: 1, space_bin: 2, mean_speed: 30.0, sample_count: 2 },
                    ],
                },
                TimeSpaceEdge {
                    edge: 2,
                    length: 20.0,
                    bins: 1,
                    cells: vec![TimeSpaceCell { time_bin: 0, space_bin: 0, mean_speed: 15.0, sample_count: 1 }],
                },
            ],
        };
        assert_eq!(grid.ceiling_ms(), 30.0);
        assert_eq!(grid.time_columns(25.0), 3);
        let image = grid.speed_image(3);
        assert_eq!(image.resolution(), [3, 4]);
        let pixels = image.pixels();
        assert_eq!(pixels[0], Color32::from_rgb(220, 50, 40), "路段1 格0 时间0 = 0 m/s 红");
        assert_eq!(
            pixels[2 * 3 + 1],
            Color32::from_rgb(40, 160, 80),
            "路段1 格2 时间1 = 30 m/s 绿"
        );
        assert_eq!(
            pixels[3 * 3 + 0],
            Color32::from_rgb(245, 200, 60),
            "路段2 首行时间0 = 15 m/s 黄"
        );
        assert_eq!(
            pixels[0 * 3 + 2],
            Color32::from_rgb(NO_DATA_RGB[0], NO_DATA_RGB[1], NO_DATA_RGB[2])
        );
    }

    #[test]
    fn queue_edge_max_merges_lanes_by_max_and_orders_by_edge_order() {
        let series = vec![
            QueueSeries { edge: 1, lane: 1, points: vec![[1.0, 3.0], [2.0, 7.0]] },
            QueueSeries { edge: 1, lane: 2, points: vec![[1.0, 5.0], [2.0, 4.0]] },
            QueueSeries { edge: 2, lane: 1, points: vec![[1.0, 2.0]] },
        ];
        let merged = queue_edge_max_series(&series, &[2, 1]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].0, 2, "edge_order 优先");
        assert_eq!(merged[0].1, vec![[1.0, 2.0]]);
        assert_eq!(merged[1].0, 1);
        assert_eq!(merged[1].1, vec![[1.0, 5.0], [2.0, 7.0]]);
    }

    #[test]
    fn space_time_ui_renders_headlessly_with_grid_queue_and_pending() {
        let snapshot = ResultSnapshot {
            epoch: 1,
            seq: 4,
            sim_time: 25.0,
            space_time: TimeSpaceGrid {
                time_bin_s: 10.0,
                space_bin_m: 20.0,
                edges: vec![TimeSpaceEdge {
                    edge: 1,
                    length: 50.0,
                    bins: 3,
                    cells: vec![TimeSpaceCell {
                        time_bin: 1,
                        space_bin: 1,
                        mean_speed: 12.0,
                        sample_count: 3,
                    }],
                }],
            },
            queue_series: vec![QueueSeries {
                edge: 1,
                lane: 1,
                points: vec![[0.0, 0.0], [10.0, 4.0]],
            }],
            pending_series: vec![[0.0, 0.0], [1.0, 5.0], [2.0, 3.0]],
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0))),
            ..Default::default()
        };
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                space_time_ui(ui, &snapshot);
            });
        });
    }

    #[test]
    fn space_time_ui_handles_empty_snapshot_without_panicking() {
        let snapshot = ResultSnapshot {
            epoch: 1,
            seq: 0,
            sim_time: 0.0,
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))),
            ..Default::default()
        };
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                space_time_ui(ui, &snapshot);
            });
        });
    }

}
