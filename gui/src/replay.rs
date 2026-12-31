//! 0.6.0 实验平台·双实验同步回放。
//!
//! 读取两个单次运行归档目录（`record.json` + `samples.jsonl` + `net.xml`），校验两实验
//! 路网结构一致且采样间隔相同；按共享仿真时间轴并排绘制两侧地图，支持在时间轴上拖选时段、
//! 播放/暂停、单步与跳转，并在时间轴与地图上标注缺帧。缺少 `samples.jsonl` 时仍可载入
//! 元数据并明确提示可用分析范围，但不提供逐车播放。highM 批量实验的逐窗归档
//! （`cases.csv`/`windows.jsonl`/`analysis.json`，无逐车位置）会被识别并提示仅可作逐窗指标
//! 分析；复跑或重采集记录以 `origin` 标明来源，不冒充原始记录。
//!
//! 纯读取与显示：不改主库、不写盘、不推进仿真，也不进入 G1。
//! 归档样本只有协议口径的 `edge/lane/position/is_transfer`：路段相位沿 `StaticView` 车道
//! 中心线插值；连接器相位按上游 `(edge, lane)` 与进度沿连接器折线插值（协议样本不含
//! `toEdge`，同一上游车道多出口时按 `StaticView` 排序取首个可覆盖进度的连接器）。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};
use serde_json::Value;

use liikesim_rs::network::load_network;
use liikesim_rs::sim::VehicleParams;
use liikesim_rs::sim::view::{ConnectorView, LaneView, StaticView, VehicleFrame};

use crate::camera::Camera;
use crate::render;

/// 样本时间与 `tick × tick_s` 的校验容差（与观察器 `TIME_TOLERANCE_S` 同口径）。
pub const REPLAY_TIME_TOLERANCE_S: f64 = 1e-5;
/// 可选的回放倍速。
pub const REPLAY_SPEEDS: [f64; 4] = [1.0, 2.0, 5.0, 10.0];

/// 回放侧别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    A,
    B,
}

impl Side {
    pub fn label(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
        }
    }
}

/// 单次运行归档的元数据（`record.json` 的只读摘要）。
///
/// `seed` 与 `repeat` 分列：Rust 运行按种子标识（`repeat` 常缺省为 `—`），Java 运行
/// 种子不受控（`seed` 为 `—`）而按独立重复 `r1..` 标识；跨引擎对照可据这两项核对重复。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayRunMeta {
    pub run_id: String,
    pub engine: String,
    pub network_id: String,
    pub demand_id: String,
    pub arm_id: String,
    pub seed: String,
    pub repeat: String,
    pub limit_kmh: Option<String>,
    pub status: String,
    /// 记录来源标注：原始记录或复跑/重采集（含来源标识），不掩盖复跑数据。
    pub origin: String,
}

/// 一帧回放数据：已经还原为世界坐标的车辆。
#[derive(Debug, Clone)]
pub struct ReplayFrame {
    pub tick: i64,
    pub t: f64,
    pub vehicles: Vec<VehicleFrame>,
    /// 样本存在但无法在路网几何上落位的车辆数。
    pub unplaced: usize,
}

/// 单次运行归档的逐帧数据与时间范围。
#[derive(Debug, Clone)]
pub struct ReplayRun {
    pub dir: PathBuf,
    pub meta: ReplayRunMeta,
    pub tick_s: f64,
    pub expected_start_tick: i64,
    pub expected_end_tick: i64,
    pub frames: BTreeMap<i64, ReplayFrame>,
    pub trajectory_available: bool,
    pub trajectory_note: Option<String>,
    pub static_view: Arc<StaticView>,
}

impl ReplayRun {
    /// `[start, end]` 中未出现在 `samples.jsonl` 的 tick。无逐车轨迹时返回空表。
    pub fn missing_ticks(&self, start: i64, end: i64) -> Vec<i64> {
        if !self.trajectory_available || end < start {
            return Vec::new();
        }
        (start..=end)
            .filter(|tick| !self.frames.contains_key(tick))
            .collect()
    }

    /// 区间内已观测帧的最大在网车辆数（时间轴纵轴归一化用）。
    pub fn max_vehicle_count(&self, start: i64, end: i64) -> usize {
        if end < start {
            return 0;
        }
        self.frames
            .range(start..=end)
            .map(|(_, frame)| frame.vehicles.len())
            .max()
            .unwrap_or(0)
    }
}

/// 两个已校验为同路网、同采样间隔的实验运行。
#[derive(Debug, Clone)]
pub struct ReplayPair {
    pub a: ReplayRun,
    pub b: ReplayRun,
    pub range_start: i64,
    pub range_end: i64,
    pub static_view: Arc<StaticView>,
}

impl ReplayPair {
    pub fn run(&self, side: Side) -> &ReplayRun {
        match side {
            Side::A => &self.a,
            Side::B => &self.b,
        }
    }

    pub fn frame(&self, side: Side, tick: i64) -> Option<&ReplayFrame> {
        self.run(side).frames.get(&tick)
    }

    pub fn missing_ticks(&self, side: Side, start: i64, end: i64) -> Vec<i64> {
        self.run(side).missing_ticks(start, end)
    }

    pub fn trajectory_ready(&self) -> bool {
        self.a.trajectory_available && self.b.trajectory_available
    }

    pub fn tick_s(&self) -> f64 {
        self.a.tick_s
    }
}

fn json_i64(value: &Value) -> Option<i64> {
    if let Some(v) = value.as_i64() {
        return Some(v);
    }
    let f = value.as_f64()?;
    (f.is_finite() && f.fract() == 0.0).then_some(f as i64)
}

fn boolish(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(v) => Some(*v),
        Value::Number(n) => n.as_i64().map(|v| v != 0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" => Some(true),
            "0" | "false" | "no" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn scalar_label(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => "—".to_string(),
    }
}

fn text_field(record: &Value, key: &str) -> String {
    record
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("—")
        .to_string()
}

/// 在 `root` 下最多 `depth` 层内是否出现任一标记文件。
///
/// 批量归档的布局不统一：`runs/b272` 是 `<root>/<case>/windows.jsonl`，`runs/b273` 是
/// `<root>/<group>/<case>/windows.jsonl`。只探一层会把后者误判成「缺少 record.json」。
fn has_marker_within(root: &Path, markers: &[&str], depth: usize) -> bool {
    if depth == 0 {
        return false;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if markers
            .iter()
            .any(|marker| path.file_name().is_some_and(|name| name == *marker))
        {
            return true;
        }
        if path.is_dir() && has_marker_within(&path, markers, depth - 1) {
            return true;
        }
    }
    false
}

/// 汇总型归档（无逐车位置）的检测与可用分析范围提示。
fn summary_scope_hint(direct: &Path) -> Option<String> {
    let data = direct.join("data");
    let roots = [direct.to_path_buf(), data];
    const MARKERS: [&str; 4] = ["cases.csv", "analysis.json", "progress.jsonl", "windows.jsonl"];
    let has_batch = roots.iter().any(|root| {
        root.join("replay").is_dir()
            || MARKERS.iter().any(|marker| root.join(marker).is_file())
            || has_marker_within(root, &MARKERS, 3)
    });
    let has_task = direct.join("task.json").is_file() || direct.join("case.json").is_file();
    if !has_batch && !has_task {
        return None;
    }
    let detail = if has_batch {
        "仅含逐窗/汇总统计（cases.csv、windows.jsonl 或 replay 摘要）"
    } else {
        "任务目录仅含 task.json/case.json 与日志"
    };
    Some(format!(
        "{detail}，缺少逐车 samples.jsonl 与 record.json：可用分析范围为逐窗指标、任务配置与原始文本日志，不支持逐车回放；如需逐车回放，须按 task.json 配置另行复跑并归档 record.json + net.xml + samples.jsonl（复跑记录会标明来源，不冒充原始记录）"
    ))
}

/// 解析用户给的目录：单次运行目录直接使用；归档根若仅含一个运行则自动下钻。
fn resolve_run_dir(input: &Path) -> Result<PathBuf, String> {
    let direct = if input.is_file()
        && input.file_name().and_then(|name| name.to_str()) == Some("record.json")
    {
        input.parent().unwrap_or(input).to_path_buf()
    } else {
        input.to_path_buf()
    };
    if direct.join("record.json").is_file() {
        return Ok(direct);
    }
    let runs = direct.join("data").join("runs");
    if runs.is_dir() {
        let mut dirs: Vec<PathBuf> = fs::read_dir(&runs)
            .map_err(|e| format!("读取 {} 失败：{e}", runs.display()))?
            .filter_map(|entry| entry.ok().map(|item| item.path()))
            .filter(|path| path.join("record.json").is_file())
            .collect();
        dirs.sort();
        if dirs.len() == 1 {
            return Ok(dirs.remove(0));
        }
        if dirs.len() > 1 {
            return Err(format!(
                "{} 含 {} 个运行目录，请直接选择其中一个单次运行目录",
                direct.display(),
                dirs.len()
            ));
        }
    }
    if let Some(hint) = summary_scope_hint(&direct) {
        return Err(format!("{}：{}", direct.display(), hint));
    }
    Err(format!(
        "{} 缺少 record.json（请选择单次运行目录，或只含一个运行的归档根）",
        direct.display()
    ))
}

struct GeometryIndex<'a> {
    lanes: BTreeMap<(i32, i32), &'a LaneView>,
    connectors: Vec<&'a ConnectorView>,
}

impl<'a> GeometryIndex<'a> {
    fn new(view: &'a StaticView) -> Self {
        let mut lanes = BTreeMap::new();
        for road in &view.roads {
            for lane in &road.lanes {
                lanes.insert((road.edge, lane.no), lane);
            }
        }
        let mut connectors: Vec<&ConnectorView> = view.connectors.iter().collect();
        connectors.sort_by_key(|connector| {
            (
                connector.from_edge,
                connector.from_lane,
                connector.to_edge,
                connector.to_lane,
            )
        });
        Self { lanes, connectors }
    }
}

/// 折线总长（米）；不足两点或任一段含非有限坐标 ⇒ `None`。
fn polyline_length(points: &[[f64; 2]]) -> Option<f64> {
    crate::geom::length_strict(points)
}

fn point_on_polyline(points: &[[f64; 2]], dist: f64) -> Option<(f64, f64, f64)> {
    // 归档样本可能带非有限里程：旧行为按 0 处理（取首点），保持不回退为「整车不画」。
    let dist = if dist.is_finite() { dist } else { 0.0 };
    let (point, direction) = crate::geom::point_at(points, dist)?;
    Some((
        point[0],
        point[1],
        direction[1].atan2(direction[0]),
    ))
}

fn project_sample(
    index: &GeometryIndex<'_>,
    edge: i32,
    lane: i32,
    pos: f64,
    is_transfer: bool,
) -> Option<(f64, f64, f64)> {
    if is_transfer {
        let candidates: Vec<&ConnectorView> = index
            .connectors
            .iter()
            .copied()
            .filter(|connector| {
                connector.from_edge == edge
                    && connector.from_lane == lane
                    && connector.path.len() >= 2
            })
            .collect();
        let connector = candidates
            .iter()
            .copied()
            .find(|connector| pos <= connector.length + 0.05)
            .or_else(|| candidates.first().copied())?;
        let total = polyline_length(&connector.path)?;
        let frac = if connector.length > 0.0 {
            (pos / connector.length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        point_on_polyline(&connector.path, frac * total)
    } else {
        let lane_view = index.lanes.get(&(edge, lane))?;
        point_on_polyline(&lane_view.centerline, pos)
    }
}

fn parse_vehicle(
    index: &GeometryIndex<'_>,
    id: String,
    raw: &Value,
    context: &str,
    length: f64,
    width: f64,
) -> Result<Option<VehicleFrame>, String> {
    let object = raw
        .as_object()
        .ok_or_else(|| format!("{context} 车辆 {id} 不是对象"))?;
    let edge_raw = object
        .get("edge")
        .ok_or_else(|| format!("{context} 车辆 {id} 缺少 edge"))?;
    let edge = json_i64(edge_raw).and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| format!("{context} 车辆 {id} 的 edge 非法"))?;
    let lane_raw = object
        .get("lane")
        .ok_or_else(|| format!("{context} 车辆 {id} 缺少 lane"))?;
    let lane = json_i64(lane_raw).and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| format!("{context} 车辆 {id} 的 lane 非法"))?;
    let speed = object
        .get("speed")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("{context} 车辆 {id} 的 speed 非有限或缺失"))?;
    let position = object
        .get("position")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("{context} 车辆 {id} 的 position 非有限或缺失"))?;
    let is_transfer = object
        .get("is_transfer")
        .and_then(boolish)
        .ok_or_else(|| format!("{context} 车辆 {id} 的 is_transfer 非法或缺失"))?;
    Ok(project_sample(index, edge, lane, position, is_transfer).map(|(x, y, heading)| {
        VehicleFrame {
            id,
            x,
            y,
            heading,
            speed,
            accel: 0.0,
            length,
            width,
            type_id: 0,
            edge,
            lane,
            pos: position,
            conn: None,
        }
    }))
}

/// 复跑/重采集来源标注：读取 record 显式字段、相邻 task.json 或 `-repro` 命名，不冒充原始记录。
fn record_origin(dir: &Path, record: &Value, run_id: &str) -> String {
    let mut rerun = record.get("rerun").and_then(boolish)
        .or_else(|| record.get("is_rerun").and_then(boolish))
        .unwrap_or(false)
        || run_id.ends_with("-repro");
    let mut source = record
        .get("source")
        .or_else(|| record.get("origin"))
        .or_else(|| record.get("source_policy_log"))
        .and_then(Value::as_str)
        .map(str::to_string);
    if let Ok(text) = fs::read_to_string(dir.join("task.json")) {
        if let Ok(task) = serde_json::from_str::<Value>(&text) {
            if task.get("rerun").and_then(boolish) == Some(true)
                || task.get("is_rerun").and_then(boolish) == Some(true)
            {
                rerun = true;
                if source.is_none() {
                    source = task
                        .get("task_id")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
            }
        }
    }
    match (rerun, source) {
        (true, Some(source)) => format!("复跑/重采集（来源：{source}）"),
        (true, None) => "复跑/重采集（非原始记录）".to_string(),
        (false, Some(source)) => format!("原始记录（来源：{source}）"),
        (false, None) => "原始记录".to_string(),
    }
}

/// 读取一个单次运行归档目录（或只含一个运行的归档根）。
pub fn load_replay_run(input: &Path) -> Result<ReplayRun, String> {
    let dir = resolve_run_dir(input)?;
    let record_path = dir.join("record.json");
    let record_bytes = fs::read(&record_path)
        .map_err(|e| format!("读取 {} 失败：{e}", record_path.display()))?;
    let record: Value = serde_json::from_slice(&record_bytes)
        .map_err(|e| format!("{} 解析失败：{e}", record_path.display()))?;
    let run_id = record
        .get("run_id")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{} 缺少字符串字段 run_id", record_path.display()))?
        .to_string();
    let tick_s = record
        .pointer("/timing/tick_s")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or_else(|| format!("{} 缺少有效的 timing.tick_s", record_path.display()))?;
    let origin = record_origin(&dir, &record, &run_id);
    let meta = ReplayRunMeta {
        run_id,
        engine: text_field(&record, "engine"),
        network_id: text_field(&record, "network_id"),
        demand_id: text_field(&record, "demand_id"),
        arm_id: text_field(&record, "arm_id"),
        seed: scalar_label(record.get("seed")),
        repeat: text_field(&record, "repeat"),
        limit_kmh: record
            .get("limit_kmh")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .map(|v| format!("{v:.0} km/h")),
        status: text_field(&record, "status"),
        origin,
    };

    let net_path = dir.join("net.xml");
    if !net_path.is_file() {
        return Err(format!(
            "{} 缺少 net.xml（无法核对路网与还原车辆坐标）",
            dir.display()
        ));
    }
    let net = load_network(&net_path)
        .map_err(|e| format!("{} 路网读取失败：{e}", net_path.display()))?;
    let static_view = Arc::new(StaticView::from_network(&net, tick_s));
    let index = GeometryIndex::new(&static_view);
    let params = VehicleParams::default();
    let (length, width) = (params.length, params.width);

    let declared_start = record
        .pointer("/timing/observation_start_tick")
        .and_then(json_i64);
    let declared_end = record
        .pointer("/timing/observation_end_tick")
        .and_then(json_i64);

    let samples_path = dir.join("samples.jsonl");
    let mut frames = BTreeMap::new();
    let mut trajectory_available = false;
    let mut trajectory_note = None;
    if !samples_path.is_file() {
        trajectory_note = Some(
            "缺少 samples.jsonl：归档不含逐车轨迹，仅能核对元数据（可用分析范围：运行/策略/需求/路网/采样间隔）。"
                .to_string(),
        );
    } else {
        let text = fs::read_to_string(&samples_path)
            .map_err(|e| format!("读取 {} 失败：{e}", samples_path.display()))?;
        if text.trim().is_empty() {
            trajectory_note = Some(
                "samples.jsonl 为空：无逐车轨迹，仅能核对元数据（可用分析范围：运行/策略/需求/路网/采样间隔）。"
                    .to_string(),
            );
        } else {
            let mut previous_tick: Option<i64> = None;
            for (line_index, raw_line) in text.lines().enumerate() {
                let line = raw_line.trim();
                if line.is_empty() {
                    continue;
                }
                let line_no = line_index + 1;
                let value: Value = serde_json::from_str(line)
                    .map_err(|e| format!("samples.jsonl 第 {line_no} 行 JSON 解析失败：{e}"))?;
                let object = value
                    .as_object()
                    .ok_or_else(|| format!("samples.jsonl 第 {line_no} 行不是对象"))?;
                let tick = object
                    .get("tick")
                    .and_then(json_i64)
                    .ok_or_else(|| format!("samples.jsonl 第 {line_no} 行缺少整数 tick"))?;
                if tick < 0 {
                    return Err(format!("samples.jsonl 第 {line_no} 行 tick 为负数：{tick}"));
                }
                let t = object
                    .get("t")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| format!("samples.jsonl 第 {line_no} 行缺少有限 t"))?;
                let expected_t = tick as f64 * tick_s;
                if (t - expected_t).abs() > REPLAY_TIME_TOLERANCE_S {
                    return Err(format!(
                        "samples.jsonl 第 {line_no} 行时间 {t} 与 tick {tick}×{tick_s} 不一致（容差 {REPLAY_TIME_TOLERANCE_S}）"
                    ));
                }
                if let Some(previous) = previous_tick {
                    if tick <= previous {
                        return Err(format!(
                            "samples.jsonl 第 {line_no} 行 tick {tick} 未严格递增（上一条 {previous}）"
                        ));
                    }
                }
                previous_tick = Some(tick);
                if let (Some(start), Some(end)) = (declared_start, declared_end) {
                    if tick < start || tick > end {
                        return Err(format!(
                            "samples.jsonl 第 {line_no} 行 tick {tick} 超出 record.timing 观测范围 {start}..={end}"
                        ));
                    }
                }
                let vehicles_object = object
                    .get("vehicles")
                    .and_then(Value::as_object)
                    .ok_or_else(|| format!("samples.jsonl 第 {line_no} 行缺少 vehicles 对象"))?;
                let mut ids: Vec<&String> = vehicles_object.keys().collect();
                ids.sort_unstable();
                let mut vehicles = Vec::with_capacity(ids.len());
                let mut unplaced = 0usize;
                for id in ids {
                    let raw = vehicles_object
                        .get(id)
                        .ok_or_else(|| format!("samples.jsonl 第 {line_no} 行车辆 {id} 读取失败"))?;
                    let context = format!("samples.jsonl 第 {line_no} 行");
                    match parse_vehicle(&index, id.clone(), raw, &context, length, width)? {
                        Some(vehicle) => vehicles.push(vehicle),
                        None => unplaced += 1,
                    }
                }
                frames.insert(
                    tick,
                    ReplayFrame {
                        tick,
                        t,
                        vehicles,
                        unplaced,
                    },
                );
            }
            if frames.is_empty() {
                trajectory_note = Some(
                    "samples.jsonl 没有有效样本行：无逐车轨迹，仅能核对元数据（可用分析范围：运行/策略/需求/路网/采样间隔）。"
                        .to_string(),
                );
            } else {
                trajectory_available = true;
            }
        }
    }

    let (expected_start_tick, expected_end_tick) = match (declared_start, declared_end) {
        (Some(start), Some(end)) if end >= start => (start, end),
        _ => match (
            frames.keys().next().copied(),
            frames.keys().next_back().copied(),
        ) {
            (Some(start), Some(end)) => (start, end),
            _ => (0, 0),
        },
    };
    Ok(ReplayRun {
        dir,
        meta,
        tick_s,
        expected_start_tick,
        expected_end_tick,
        frames,
        trajectory_available,
        trajectory_note,
        static_view,
    })
}

/// 载入并校验两个实验运行：路网结构必须一致、采样间隔必须一致。
pub fn load_replay_pair(a_input: &Path, b_input: &Path) -> Result<ReplayPair, String> {
    let a = load_replay_run(a_input)?;
    let b = load_replay_run(b_input)?;
    if (a.tick_s - b.tick_s).abs() > 1e-9 {
        return Err(format!(
            "拒绝：两实验采样间隔不一致（A={} s，B={} s）",
            a.tick_s, b.tick_s
        ));
    }
    if a.static_view != b.static_view {
        return Err(
            "拒绝：两实验路网不匹配（net.xml 解码后的路段/车道/连接器/节点/信号/采集点不一致）"
                .to_string(),
        );
    }
    let range_start = a.expected_start_tick.max(b.expected_start_tick);
    let range_end = a.expected_end_tick.min(b.expected_end_tick);
    if range_start > range_end {
        return Err(format!(
            "拒绝：两实验没有共同的可回放时间范围（A {}..={}，B {}..={}）",
            a.expected_start_tick, a.expected_end_tick, b.expected_start_tick, b.expected_end_tick
        ));
    }
    let static_view = Arc::clone(&a.static_view);
    Ok(ReplayPair {
        a,
        b,
        range_start,
        range_end,
        static_view,
    })
}

fn timeline_plot_rect(rect: Rect) -> Rect {
    Rect::from_min_max(
        pos2(rect.left() + 46.0, rect.top() + 4.0),
        pos2(rect.right() - 6.0, rect.bottom() - 20.0),
    )
}

fn tick_from_x(x: f32, rect: Rect, start: i64, end: i64) -> i64 {
    if end <= start || rect.width() <= 0.0 {
        return start;
    }
    let span = (end - start) as f32;
    let t = ((x - rect.left()) / rect.width()).clamp(0.0, 1.0);
    start + (t * span).round() as i64
}

fn x_from_tick(tick: i64, rect: Rect, start: i64, end: i64) -> f32 {
    if end <= start {
        return rect.left();
    }
    let frac = (tick - start) as f32 / (end - start) as f32;
    rect.left() + rect.width() * frac.clamp(0.0, 1.0)
}

#[derive(Debug, Clone)]
struct ReplaySession {
    pair: ReplayPair,
    range_start: i64,
    range_end: i64,
    playhead: i64,
    playing: bool,
    speed: f64,
    accum: f64,
    last_clock: Option<f64>,
    drag_anchor: Option<i64>,
    /// 最近一次「上一/下一缺帧」跳转的用户提示；普通播放/跳转会清空。
    notice: Option<String>,
}

impl ReplaySession {
    fn new(pair: ReplayPair) -> Self {
        let start = pair.range_start;
        let end = pair.range_end;
        Self {
            pair,
            range_start: start,
            range_end: end,
            playhead: start,
            playing: false,
            speed: 1.0,
            accum: 0.0,
            last_clock: None,
            drag_anchor: None,
            notice: None,
        }
    }

    fn set_range(&mut self, start: i64, end: i64) {
        let mut lo = start
            .min(end)
            .clamp(self.pair.range_start, self.pair.range_end);
        let mut hi = start
            .max(end)
            .clamp(self.pair.range_start, self.pair.range_end);
        // 零宽选区会让播放、单步与缺帧跳转全部无事可做、且选区高亮是 0 像素，用户看不出
        // 已经塌缩。这里扩到相邻一个 tick；共同范围本身只有一个 tick 时保持原样，
        // 由 `toggle_play` 与时间轴文案说明。
        if hi == lo && self.pair.range_end > self.pair.range_start {
            if hi < self.pair.range_end {
                hi += 1;
            } else {
                lo -= 1;
            }
        }
        self.range_start = lo;
        self.range_end = hi;
        self.playhead = self.playhead.clamp(lo, hi);
        self.accum = 0.0;
        self.notice = None;
    }

    fn seek(&mut self, tick: i64) {
        self.playhead = tick.clamp(self.range_start, self.range_end);
        self.accum = 0.0;
        self.notice = None;
    }

    /// 跳到选区内的下一/上一缺帧（任一侧缺帧的 tick）；到达边界且无缺帧返回 None。
    fn seek_missing(&mut self, forward: bool) -> Option<i64> {
        if !self.pair.trajectory_ready() || self.range_end <= self.range_start {
            return None;
        }
        let pair = &self.pair;
        let is_missing =
            |tick: i64| pair.frame(Side::A, tick).is_none() || pair.frame(Side::B, tick).is_none();
        let found = if forward {
            if self.playhead >= self.range_end {
                None
            } else {
                ((self.playhead + 1)..=self.range_end).find(|&tick| is_missing(tick))
            }
        } else if self.playhead <= self.range_start {
            None
        } else {
            (self.range_start..self.playhead)
                .rev()
                .find(|&tick| is_missing(tick))
        };
        if let Some(tick) = found {
            self.seek(tick);
        }
        found
    }

    fn step(&mut self, delta: i64) {
        self.seek(self.playhead.saturating_add(delta));
    }

    fn toggle_play(&mut self) {
        if self.playing {
            self.playing = false;
            self.accum = 0.0;
            self.last_clock = None;
            return;
        }
        if !self.pair.trajectory_ready() {
            self.notice = Some("缺少逐车轨迹，无法播放".to_string());
            return;
        }
        if self.range_end <= self.range_start {
            self.notice = Some("共同范围只有一个时刻，无法播放".to_string());
            return;
        }
        if self.playhead >= self.range_end {
            self.playhead = self.range_start;
        }
        self.playing = true;
        self.accum = 0.0;
        self.last_clock = None;
        self.notice = None;
    }

    fn advance(&mut self, real_dt: f64) -> bool {
        if !self.playing || !real_dt.is_finite() || real_dt <= 0.0 {
            return false;
        }
        let tick_s = self.pair.tick_s();
        self.accum += real_dt * self.speed.clamp(0.25, 60.0);
        let steps = (self.accum / tick_s).floor() as i64;
        if steps <= 0 {
            return false;
        }
        self.accum -= steps as f64 * tick_s;
        let next = self.playhead.saturating_add(steps).min(self.range_end);
        let changed = next != self.playhead;
        self.playhead = next;
        if self.playhead >= self.range_end {
            self.playing = false;
            self.accum = 0.0;
            self.last_clock = None;
        }
        changed || !self.playing
    }

    fn tick_clock(&mut self, now: f64) {
        if !self.playing {
            self.last_clock = None;
            return;
        }
        if let Some(last) = self.last_clock {
            let dt = (now - last).clamp(0.0, 0.5);
            self.advance(dt);
        }
        self.last_clock = Some(now);
    }
}

/// 双实验同步回放面板状态（顶栏「双实验回放」浮窗）。
#[derive(Debug, Clone)]
pub struct ReplayPanel {
    pub visible: bool,
    pub path_a: String,
    pub path_b: String,
    error: Option<String>,
    session: Option<ReplaySession>,
}

impl Default for ReplayPanel {
    fn default() -> Self {
        Self {
            visible: false,
            path_a: String::new(),
            path_b: String::new(),
            error: None,
            session: None,
        }
    }
}

impl ReplayPanel {
    /// 用当前输入框路径重新加载；成功返回 true。
    pub fn load_from_paths(&mut self) -> bool {
        let a = self.path_a.trim();
        let b = self.path_b.trim();
        if a.is_empty() || b.is_empty() {
            self.error = Some("请填写两个实验运行目录".to_string());
            self.session = None;
            return false;
        }
        match load_replay_pair(Path::new(a), Path::new(b)) {
            Ok(pair) => {
                self.error = None;
                self.session = Some(ReplaySession::new(pair));
                true
            }
            Err(error) => {
                self.error = Some(error);
                self.session = None;
                false
            }
        }
    }

    /// 直接按路径加载（界面按钮与测试共用）。
    pub fn load_paths(&mut self, a: &Path, b: &Path) -> bool {
        self.path_a = a.display().to_string();
        self.path_b = b.display().to_string();
        self.load_from_paths()
    }

    /// 浮窗渲染入口；由 `GuiApp::ui_content` 每帧调用。
    pub fn window_ui(&mut self, ctx: &egui::Context) {
        if !self.visible {
            return;
        }
        let mut open = self.visible;
        egui::Window::new("双实验同步回放")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([1120.0, 760.0])
            .show(ctx, |ui| self.ui(ui));
        self.visible = open;
        if self.session.as_ref().is_some_and(|session| session.playing) {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        ui.label("选择两个单次运行目录（每个目录含 record.json、samples.jsonl、net.xml；也可填只含一个运行的归档根）");
        let mut load_clicked = false;
        ui.horizontal(|ui| {
            ui.label("实验 A");
            ui.add(
                egui::TextEdit::singleline(&mut self.path_a)
                    .desired_width(360.0)
                    .hint_text("运行目录路径"),
            );
            ui.label("实验 B");
            ui.add(
                egui::TextEdit::singleline(&mut self.path_b)
                    .desired_width(360.0)
                    .hint_text("运行目录路径"),
            );
            if ui.button("加载并比对").clicked() {
                load_clicked = true;
            }
        });
        if load_clicked {
            self.load_from_paths();
        }
        if let Some(error) = &self.error {
            ui.colored_label(Color32::from_rgb(255, 110, 110), error);
        }
        let Some(session) = self.session.as_mut() else {
            ui.label("未加载实验：请填写两个运行目录后点击「加载并比对」。路网不一致或采样间隔不同会被拒绝。");
            return;
        };
        metadata_ui(ui, session);
        if !session.pair.trajectory_ready() {
            ui.separator();
            ui.colored_label(
                Color32::from_rgb(255, 170, 80),
                "至少一侧缺少逐车轨迹：不提供逐车回放；可用分析范围为元数据、路网一致性、采样间隔与共同时间范围。",
            );
            return;
        }
        ui.separator();
        let now = ui.input(|input| input.time);
        session.tick_clock(now);
        controls_ui(ui, session);
        if let Some(notice) = &session.notice {
            ui.small(notice);
        }
        timeline_ui(ui, session);
        ui.separator();
        ui.columns(2, |columns| {
            draw_side(&mut columns[0], session, Side::A);
            draw_side(&mut columns[1], session, Side::B);
        });
    }
}

fn metadata_ui(ui: &mut egui::Ui, session: &ReplaySession) {
    let pair = &session.pair;
    let tick_s = pair.tick_s();
    ui.label(format!(
        "路网一致 · 采样间隔 {tick_s:.1} s · 共同范围 tick {}..={}（{:.1}–{:.1} s）",
        pair.range_start,
        pair.range_end,
        pair.range_start as f64 * tick_s,
        pair.range_end as f64 * tick_s
    ));
    for side in [Side::A, Side::B] {
        let run = pair.run(side);
        ui.label(format!(
            "实验 {}：{} · 引擎 {} · 需求 {} · 策略 {} · 限速 {} · 种子 {} · 重复 {} · 状态 {} · {}",
            side.label(),
            run.meta.run_id,
            run.meta.engine,
            run.meta.demand_id,
            run.meta.arm_id,
            run.meta.limit_kmh.as_deref().unwrap_or("—"),
            run.meta.seed,
            run.meta.repeat,
            run.meta.status,
            run.meta.origin
        ));
        if let Some(note) = &run.trajectory_note {
            ui.colored_label(Color32::from_rgb(255, 170, 80), note);
        }
    }
    if pair.trajectory_ready() {
        let missing_a = pair.missing_ticks(Side::A, pair.range_start, pair.range_end);
        let missing_b = pair.missing_ticks(Side::B, pair.range_start, pair.range_end);
        ui.label(format!(
            "共同范围缺帧：A {} 帧{}；B {} 帧{}",
            missing_a.len(),
            ticks_preview(&missing_a),
            missing_b.len(),
            ticks_preview(&missing_b)
        ));
    }
}

fn ticks_preview(ticks: &[i64]) -> String {
    if ticks.is_empty() {
        return String::new();
    }
    let shown: Vec<String> = ticks.iter().take(8).map(i64::to_string).collect();
    if ticks.len() > 8 {
        format!("（tick {} … 共 {}）", shown.join(","), ticks.len())
    } else {
        format!("（tick {}）", shown.join(","))
    }
}

fn controls_ui(ui: &mut egui::Ui, session: &mut ReplaySession) {
    let tick_s = session.pair.tick_s();
    let mut previous_missing = false;
    let mut next_missing = false;
    ui.horizontal_wrapped(|ui| {
        let play_label = if session.playing { "暂停" } else { "播放" };
        if ui.button(play_label).clicked() {
            session.toggle_play();
        }
        if ui.button("跳到时段起点").clicked() {
            session.seek(session.range_start);
        }
        if ui.button("跳到时段终点").clicked() {
            session.seek(session.range_end);
        }
        if ui.button("上一帧").clicked() {
            session.step(-1);
        }
        if ui.button("下一帧").clicked() {
            session.step(1);
        }
        if ui
            .add_enabled(session.pair.trajectory_ready(), egui::Button::new("上一缺帧"))
            .clicked()
        {
            previous_missing = true;
        }
        if ui
            .add_enabled(session.pair.trajectory_ready(), egui::Button::new("下一缺帧"))
            .clicked()
        {
            next_missing = true;
        }
        ui.separator();
        ui.label("倍速");
        for speed in REPLAY_SPEEDS {
            if ui
                .selectable_label((session.speed - speed).abs() < 1e-9, format!("{speed:.0}x"))
                .clicked()
            {
                session.speed = speed;
            }
        }
    });
    if previous_missing {
        session.notice = Some(match session.seek_missing(false) {
            Some(tick) => format!("已跳到上一缺帧 tick {tick}"),
            None => "选区起点到当前 tick 之间没有缺帧".to_string(),
        });
    }
    if next_missing {
        session.notice = Some(match session.seek_missing(true) {
            Some(tick) => format!("已跳到下一缺帧 tick {tick}"),
            None => "当前 tick 到选区终点之间没有缺帧".to_string(),
        });
    }
    let tick = session.playhead;
    let missing: Vec<&str> = [Side::A, Side::B]
        .into_iter()
        .filter(|side| session.pair.frame(*side, tick).is_none())
        .map(Side::label)
        .collect();
    let missing_text = if missing.is_empty() {
        String::new()
    } else {
        format!(" · 当前缺帧：{}", missing.join("/"))
    };
    ui.label(format!(
        "当前 tick {tick}（{:.1} s） · 选区 tick {}..={}（{:.1}–{:.1} s）{}",
        tick as f64 * tick_s,
        session.range_start,
        session.range_end,
        session.range_start as f64 * tick_s,
        session.range_end as f64 * tick_s,
        missing_text
    ));
}

/// 共同范围的时间轴提示。`end == start` 是「只有一个共同时刻」，不是「没有共同范围」：
/// 载入时已拒绝 `range_start > range_end`，所以两者必须分开说，否则元数据的
/// 「共同范围 tick N..=N」会与时间轴的「无共同时间范围」自相矛盾。
fn timeline_caption(start: i64, end: i64) -> Option<&'static str> {
    if end < start {
        Some("无共同时间范围")
    } else if end == start {
        Some("共同范围仅一个时刻")
    } else {
        None
    }
}

fn paint_timeline(painter: &egui::Painter, rect: Rect, session: &ReplaySession) {
    painter.rect_filled(rect, 4.0, Color32::from_rgb(24, 26, 31));
    let plot = timeline_plot_rect(rect);
    if plot.width() <= 1.0 || plot.height() <= 1.0 {
        return;
    }
    painter.rect_filled(plot, 2.0, Color32::from_rgb(32, 35, 42));
    let start = session.pair.range_start;
    let end = session.pair.range_end;
    if let Some(caption) = timeline_caption(start, end) {
        if end == start {
            painter.line_segment(
                [
                    egui::Pos2::new(plot.center().x, plot.top() + 2.0),
                    egui::Pos2::new(plot.center().x, plot.bottom() - 2.0),
                ],
                egui::Stroke::new(2.0, Color32::from_gray(150)),
            );
        }
        painter.text(
            plot.center(),
            Align2::CENTER_CENTER,
            caption,
            FontId::proportional(12.0),
            Color32::from_gray(190),
        );
        return;
    }
    let x0 = x_from_tick(session.range_start, plot, start, end);
    let x1 = x_from_tick(session.range_end, plot, start, end);
    painter.rect_filled(
        Rect::from_x_y_ranges(x0..=x1, plot.top()..=plot.bottom()),
        0.0,
        Color32::from_rgba_unmultiplied(70, 120, 210, 50),
    );
    let max_count = session
        .pair
        .a
        .max_vehicle_count(start, end)
        .max(session.pair.b.max_vehicle_count(start, end))
        .max(1) as f32;
    for (side, color) in [
        (Side::A, Color32::from_rgb(84, 170, 255)),
        (Side::B, Color32::from_rgb(255, 150, 70)),
    ] {
        let run = session.pair.run(side);
        let mut segment: Vec<Pos2> = Vec::new();
        for tick in start..=end {
            match run.frames.get(&tick) {
                Some(frame) => {
                    let x = x_from_tick(tick, plot, start, end);
                    let y = plot.bottom()
                        - (frame.vehicles.len() as f32 / max_count) * plot.height();
                    segment.push(pos2(x, y));
                }
                None => {
                    if segment.len() >= 2 {
                        painter.add(Shape::line(
                            std::mem::take(&mut segment),
                            Stroke::new(1.5, color),
                        ));
                    } else {
                        segment.clear();
                    }
                }
            }
        }
        if segment.len() >= 2 {
            painter.add(Shape::line(segment, Stroke::new(1.5, color)));
        }
    }
    let missing_color = Color32::from_rgb(235, 85, 75);
    for (side, y_top) in [(Side::A, plot.top() + 2.0), (Side::B, plot.top() + 7.0)] {
        for tick in session.pair.run(side).missing_ticks(start, end) {
            let x = x_from_tick(tick, plot, start, end);
            painter.line_segment(
                [pos2(x, plot.top()), pos2(x, plot.bottom())],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(235, 85, 75, 70)),
            );
            painter.line_segment(
                [pos2(x, y_top), pos2(x, y_top + 3.0)],
                Stroke::new(1.5, missing_color),
            );
        }
    }
    let px = x_from_tick(session.playhead, plot, start, end);
    painter.line_segment(
        [pos2(px, plot.top()), pos2(px, plot.bottom())],
        Stroke::new(2.0, Color32::from_rgb(255, 220, 90)),
    );
    let font = FontId::proportional(11.0);
    let text_color = Color32::from_gray(190);
    painter.text(
        pos2(plot.left(), rect.bottom() - 2.0),
        Align2::LEFT_BOTTOM,
        format!("{:.1} s", start as f64 * session.pair.tick_s()),
        font.clone(),
        text_color,
    );
    painter.text(
        pos2(plot.right(), rect.bottom() - 2.0),
        Align2::RIGHT_BOTTOM,
        format!("{:.1} s", end as f64 * session.pair.tick_s()),
        font.clone(),
        text_color,
    );
    painter.text(
        pos2(rect.left() + 4.0, plot.top() + 2.0),
        Align2::LEFT_TOP,
        "拖选时段 · 单击跳转",
        font.clone(),
        text_color,
    );
    painter.text(
        pos2(plot.right() - 2.0, plot.top() + 2.0),
        Align2::RIGHT_TOP,
        "A 蓝 / B 橙 / 红线=缺帧",
        font,
        text_color,
    );
}

fn timeline_ui(ui: &mut egui::Ui, session: &mut ReplaySession) {
    let desired = vec2(ui.available_width().max(240.0), 118.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click_and_drag());
    let plot = timeline_plot_rect(rect);
    paint_timeline(&ui.painter_at(rect), rect, session);
    let full_start = session.pair.range_start;
    let full_end = session.pair.range_end;
    if response.drag_started() {
        if let Some(pos) = response.interact_pointer_pos() {
            session.drag_anchor = Some(tick_from_x(pos.x, plot, full_start, full_end));
        }
    }
    if response.dragged() {
        if let (Some(pos), Some(anchor)) = (response.interact_pointer_pos(), session.drag_anchor) {
            let current = tick_from_x(pos.x, plot, full_start, full_end);
            session.set_range(anchor, current);
        }
    }
    if response.drag_stopped() {
        session.drag_anchor = None;
    }
    if response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let tick = tick_from_x(pos.x, plot, full_start, full_end);
            session.seek(tick);
        }
    }
}

fn draw_side(ui: &mut egui::Ui, session: &ReplaySession, side: Side) {
    let run = session.pair.run(side);
    ui.strong(format!(
        "实验 {} · 需求 {} · 策略 {}",
        side.label(),
        run.meta.demand_id,
        run.meta.arm_id
    ));
    ui.label(format!(
        "{} · 引擎 {} · 限速 {} · 种子 {} · {}",
        run.meta.run_id,
        run.meta.engine,
        run.meta.limit_kmh.as_deref().unwrap_or("—"),
        run.meta.seed,
        run.meta.origin
    ));
    let tick = session.playhead;
    let t = tick as f64 * run.tick_s;
    let frame = session.pair.frame(side, tick);
    let status = if !run.trajectory_available {
        "无逐车轨迹".to_string()
    } else if frame.is_none() {
        format!("缺帧：tick {tick}（{t:.1} s）")
    } else {
        let frame = frame.expect("checked");
        format!(
            "tick {tick} · {t:.1} s · 在网 {} 辆{}",
            frame.vehicles.len(),
            if frame.unplaced > 0 {
                format!("（{} 辆无法落位）", frame.unplaced)
            } else {
                String::new()
            }
        )
    };
    ui.label(status);
    let map_width = ui.available_width().max(120.0);
    let (rect, _) = ui.allocate_exact_size(vec2(map_width, 300.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, Color32::from_rgb(18, 20, 24));
    let mut camera = Camera::default();
    camera.fit(&session.pair.static_view.bounds, rect, 12.0);
    render::draw_static(&painter, &camera, rect, &session.pair.static_view);
    match frame {
        Some(frame) => {
            render::draw_vehicle_list(&painter, &camera, rect, &frame.vehicles, None);
            if frame.unplaced > 0 {
                painter.text(
                    pos2(rect.left() + 6.0, rect.bottom() - 6.0),
                    Align2::LEFT_BOTTOM,
                    format!("{} 辆无法落位", frame.unplaced),
                    FontId::proportional(12.0),
                    Color32::from_rgb(255, 170, 80),
                );
            }
        }
        None => {
            let message = if run.trajectory_available {
                format!("缺帧：tick {tick}（{t:.1} s）")
            } else {
                "缺少逐车轨迹（仅元数据）".to_string()
            };
            painter.text(
                Rect::from_center_size(rect.center(), rect.size()).center(),
                Align2::CENTER_CENTER,
                message,
                FontId::proportional(16.0),
                Color32::from_rgb(255, 150, 70),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    const TWO_ROAD_XML: &str = r#"<root>
  <routes>
    <route roadNo="1" laneNum="2" length="100.0" width="7.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" laneNum="1" length="50.0" width="3.5" geom="[100,0,0;100,50,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="30.0" width="3.5"/>
    <lane roadsegId="1" laneNo="2" speed="30.0" width="3.5"/>
    <lane roadsegId="2" laneNo="1" speed="30.0" width="3.5"/>
  </lanes>
  <nodes>
    <node num="1" x="0.0" y="0.0" z="0.0"/>
    <node num="2" x="100.0" y="0.0" z="0.0"/>
  </nodes>
  <connectors>
    <connector nodeId="2" fromEdge="1" fromLane="1" toEdge="2" toLane="1" linkIndex="0" speed="10.0" length="5.0" shape="[100,0;100,5]"/>
  </connectors>
</root>"#;

    const ALT_XML: &str = r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" length="120.0" width="3.5" geom="[0,0,0;120,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="30.0" width="3.5"/>
  </lanes>
</root>"#;

    struct TempRun {
        dir: PathBuf,
    }

    impl Drop for TempRun {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn temp_run(tag: &str, xml: &str, record: &Value, samples: Option<&str>) -> TempRun {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "liikesim_gui_replay_{}_{}_{}",
            std::process::id(),
            tag,
            id
        ));
        fs::create_dir_all(&dir).expect("创建临时回放目录");
        fs::write(dir.join("net.xml"), xml).expect("写 net.xml");
        fs::write(dir.join("record.json"), record.to_string()).expect("写 record.json");
        if let Some(text) = samples {
            fs::write(dir.join("samples.jsonl"), text).expect("写 samples.jsonl");
        }
        TempRun { dir }
    }

    fn record(arm: &str, tick_s: f64, start: i64, end: i64) -> Value {
        serde_json::json!({
            "run_id": format!("run-{arm}"),
            "engine": "rust",
            "network_id": "fixture",
            "demand_id": "d_low",
            "arm_id": arm,
            "seed": "default",
            "limit_kmh": 108.0,
            "status": "valid",
            "timing": {
                "tick_s": tick_s,
                "observation_start_tick": start,
                "observation_end_tick": end
            }
        })
    }

    fn sample_dt(tick: i64, tick_s: f64, vehicles: Value) -> String {
        serde_json::json!({"tick": tick, "t": tick as f64 * tick_s, "vehicles": vehicles})
            .to_string()
    }

    fn sample(tick: i64, vehicles: Value) -> String {
        sample_dt(tick, 0.1, vehicles)
    }

    #[test]
    fn point_on_polyline_interpolates_position_and_heading() {
        let line = [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0]];
        let (x, y, heading) = point_on_polyline(&line, 50.0).unwrap();
        assert!((x - 50.0).abs() < 1e-9 && y.abs() < 1e-9 && heading.abs() < 1e-9);
        let (x, y, heading) = point_on_polyline(&line, 120.0).unwrap();
        assert!((x - 100.0).abs() < 1e-9 && (y - 20.0).abs() < 1e-9);
        assert!((heading - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        let (x, y, _) = point_on_polyline(&line, 999.0).unwrap();
        assert!((x - 100.0).abs() < 1e-9 && (y - 50.0).abs() < 1e-9, "超界夹到末端");
    }

    #[test]
    fn load_pair_projects_samples_and_reports_missing_ticks() {
        let samples_a = [
            sample(
                2,
                serde_json::json!({
                    "v1": {"edge": 1, "lane": 1, "speed": 10.0, "position": 25.0, "is_transfer": false},
                    "v2": {"edge": 1, "lane": 1, "speed": 8.0, "position": 0.875, "is_transfer": true}
                }),
            ),
            sample(3, serde_json::json!({})),
            sample(5, serde_json::json!({})),
        ]
        .join("\n");
        let samples_b = [2, 3, 4, 5]
            .into_iter()
            .map(|tick| sample(tick, serde_json::json!({})))
            .collect::<Vec<_>>()
            .join("\n");
        let a = temp_run("a", TWO_ROAD_XML, &record("fixed-108", 0.1, 2, 5), Some(&samples_a));
        let b = temp_run("b", TWO_ROAD_XML, &record("dynamic", 0.1, 2, 5), Some(&samples_b));
        let pair = load_replay_pair(&a.dir, &b.dir).expect("同路网载入成功");
        assert_eq!((pair.range_start, pair.range_end), (2, 5));
        assert!(pair.trajectory_ready());
        assert_eq!(pair.missing_ticks(Side::A, 2, 5), vec![4]);
        assert!(pair.missing_ticks(Side::B, 2, 5).is_empty());
        let frame = pair.frame(Side::A, 2).expect("tick 2 存在");
        assert_eq!(frame.vehicles.len(), 2);
        assert_eq!(frame.unplaced, 0);
        let road_vehicle = frame.vehicles.iter().find(|v| v.id == "v1").unwrap();
        assert!((road_vehicle.x - 25.0).abs() < 1e-6);
        assert!(road_vehicle.y.abs() > 0.5 && road_vehicle.y.abs() < 2.5, "双车道路段的车道横向偏移：{}", road_vehicle.y);
        assert!(road_vehicle.heading.abs() < 1e-6);
        let connector_vehicle = frame.vehicles.iter().find(|v| v.id == "v2").unwrap();
        assert!(connector_vehicle.x.is_finite() && connector_vehicle.y.is_finite());
        assert!((connector_vehicle.x - 100.0).abs() < 1.0);
        assert!(connector_vehicle.y.abs() > 0.2, "连接器进度应落在端点之间的路径上：{:?}", connector_vehicle);
    }

    #[test]
    fn load_pair_rejects_network_and_interval_mismatch() {
        let samples = sample(2, serde_json::json!({}));
        let a = temp_run("net-a", TWO_ROAD_XML, &record("fixed-108", 0.1, 2, 4), Some(&samples));
        let b = temp_run("net-b", ALT_XML, &record("dynamic", 0.1, 2, 4), Some(&samples));
        let error = load_replay_pair(&a.dir, &b.dir).unwrap_err();
        assert!(error.contains("路网不匹配"), "{error}");

        let c = temp_run("step-c", TWO_ROAD_XML, &record("fixed-108", 0.1, 2, 4), Some(&samples));
        let samples_d = sample_dt(2, 0.2, serde_json::json!({}));
        let d_record = record("dynamic", 0.2, 2, 4);
        let d = temp_run("step-d", TWO_ROAD_XML, &d_record, Some(&samples_d));
        let error = load_replay_pair(&c.dir, &d.dir).unwrap_err();
        assert!(error.contains("采样间隔不一致"), "{error}");
    }

    #[test]
    fn missing_trajectory_still_exposes_metadata_scope() {
        let a = temp_run("meta-a", TWO_ROAD_XML, &record("fixed-108", 0.1, 2, 4), None);
        let b = temp_run(
            "meta-b",
            TWO_ROAD_XML,
            &record("dynamic", 0.1, 2, 4),
            Some(&sample(2, serde_json::json!({}))),
        );
        let pair = load_replay_pair(&a.dir, &b.dir).expect("缺轨迹仍可核对元数据与路网");
        assert!(!pair.trajectory_ready());
        assert!(!pair.a.trajectory_available);
        assert!(pair.a.trajectory_note.as_deref().unwrap_or("").contains("缺少 samples.jsonl"));
        assert_eq!(pair.a.meta.arm_id, "fixed-108");
        assert_eq!(pair.range_start, 2);
    }

    #[test]
    fn malformed_samples_are_rejected_with_line_context() {
        let a = temp_run(
            "bad-a",
            TWO_ROAD_XML,
            &record("fixed-108", 0.1, 2, 4),
            Some("{\"tick\":2,\"t\":9.9,\"vehicles\":{}}"),
        );
        let error = load_replay_run(&a.dir).unwrap_err();
        assert!(error.contains("第 1 行") && error.contains("时间"), "{error}");
    }

    /// 零宽选区不得静默失效：拖成一个 tick 时扩到相邻 tick，播放才有意义。
    /// 共同范围本身只有一个 tick 时无法扩，必须给出提示而不是「点了没反应」。
    ///
    /// 可失败性：删掉 `set_range` 的扩展分支 ⇒ 第一次断言得到 (4,4) ⇒ 红；
    /// 把 `toggle_play` 恢复成静默 `return` ⇒ `notice` 为 None ⇒ 红。
    #[test]
    fn degenerate_selection_expands_and_single_tick_play_reports_notice() {
        let samples = (2..=20)
            .map(|tick| sample(tick, serde_json::json!({})))
            .collect::<Vec<_>>()
            .join("\n");
        let a = temp_run("degenerate-a", TWO_ROAD_XML, &record("fixed-108", 0.1, 2, 20), Some(&samples));
        let b = temp_run("degenerate-b", TWO_ROAD_XML, &record("dynamic", 0.1, 2, 20), Some(&samples));
        let pair = load_replay_pair(&a.dir, &b.dir).unwrap();
        let mut session = ReplaySession::new(pair);
        session.set_range(4, 4);
        assert_eq!(
            (session.range_start, session.range_end),
            (4, 5),
            "零宽选区应扩到一个相邻 tick"
        );
        session.set_range(20, 20);
        assert_eq!(
            (session.range_start, session.range_end),
            (19, 20),
            "选区在终点时向前扩"
        );
        session.toggle_play();
        assert!(session.playing, "扩展后的选区可以播放");

        // 两侧共同范围只有一个 tick：载入允许，但播放必须给提示。
        let a = temp_run("single-a", TWO_ROAD_XML, &record("fixed-108", 0.1, 2, 4), Some(&sample(4, serde_json::json!({}))));
        let b = temp_run("single-b", TWO_ROAD_XML, &record("dynamic", 0.1, 4, 6), Some(&sample(4, serde_json::json!({}))));
        let pair = load_replay_pair(&a.dir, &b.dir).expect("单 tick 共同范围仍可载入");
        assert_eq!((pair.range_start, pair.range_end), (4, 4));
        let mut session = ReplaySession::new(pair);
        session.toggle_play();
        assert!(!session.playing, "单个时刻不能播放");
        assert!(
            session.notice.as_deref().unwrap_or_default().contains("只有一个时刻"),
            "应提示无法播放：{:?}",
            session.notice
        );
    }

    #[test]
    fn timeline_caption_separates_single_tick_from_no_common_range() {
        assert_eq!(timeline_caption(4, 4), Some("共同范围仅一个时刻"));
        assert_eq!(timeline_caption(6, 5), Some("无共同时间范围"));
        assert_eq!(timeline_caption(4, 5), None);
    }

    /// 批量归档的 `windows.jsonl` 可能嵌在 `<group>/<case>/` 两层下（本机 `runs/b273` 即此）。
    /// 只探一层会把「逐窗汇总归档」误报成「缺少 record.json」，把用户引去查缺文件。
    ///
    /// 可失败性：把探测深度改回 1 层（只探 `root/*`）⇒ 该用例拿到「缺少 record.json」⇒ 红。
    #[test]
    fn nested_window_archives_report_summary_scope_instead_of_missing_record() {
        let dir = std::env::temp_dir().join(format!(
            "liikesim_replay_nested_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("test/case-1")).unwrap();
        fs::write(dir.join("test/case-1/windows.jsonl"), "{}").unwrap();
        let error = resolve_run_dir(&dir).unwrap_err();
        assert!(error.contains("逐窗"), "应说明可用范围：{error}");
        assert!(
            !error.contains("缺少 record.json"),
            "不得把汇总归档报成缺文件：{error}"
        );
        // 一层布局仍然照旧识别。
        let shallow = dir.join("shallow");
        fs::create_dir_all(shallow.join("case-1")).unwrap();
        fs::write(shallow.join("case-1/windows.jsonl"), "{}").unwrap();
        assert!(resolve_run_dir(&shallow).unwrap_err().contains("逐窗"));
        let _ = fs::remove_dir_all(&dir);
    }

    /// 真实 `runs/b273` 就是 `<root>/<group>/<case>/windows.jsonl` 的两层布局。
    /// 本地无 `runs/` 时跳过。
    #[test]
    fn real_nested_batch_root_reports_summary_scope_when_present() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("gui crate 位于仓库根下")
            .join("runs/b273");
        if !root.join("test").is_dir() {
            return;
        }
        let error = resolve_run_dir(&root).unwrap_err();
        assert!(error.contains("逐窗"), "b273 应报逐窗汇总范围：{error}");
    }

    #[test]
    fn playback_selection_clamps_and_stops_at_range_end() {
        let samples = (2..=20)
            .map(|tick| sample(tick, serde_json::json!({})))
            .collect::<Vec<_>>()
            .join("\n");
        let a = temp_run("play-a", TWO_ROAD_XML, &record("fixed-108", 0.1, 2, 20), Some(&samples));
        let b = temp_run("play-b", TWO_ROAD_XML, &record("dynamic", 0.1, 2, 20), Some(&samples));
        let pair = load_replay_pair(&a.dir, &b.dir).unwrap();
        let mut session = ReplaySession::new(pair);
        session.set_range(5, 10);
        assert_eq!((session.range_start, session.range_end), (5, 10));
        assert_eq!(session.playhead, 5, "选区变化后播放头夹入选区");
        session.seek(999);
        assert_eq!(session.playhead, 10);
        session.toggle_play();
        assert!(session.playing);
        assert_eq!(session.playhead, 5, "从终点按播放会回到选区起点");
        assert!(session.advance(0.1), "0.1 s 推进 1 tick");
        assert_eq!(session.playhead, 6);
        assert!(session.advance(0.5), "冲过终点后停在终点");
        assert_eq!(session.playhead, 10, "选区终点停止");
        assert!(!session.playing);
    }

    #[test]
    fn timeline_mapping_roundtrips_tick_and_x() {
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(200.0, 100.0));
        assert_eq!(tick_from_x(0.0, rect, 10, 30), 10);
        assert_eq!(tick_from_x(200.0, rect, 10, 30), 30);
        assert_eq!(tick_from_x(100.0, rect, 10, 30), 20);
        assert!((x_from_tick(20, rect, 10, 30) - 100.0).abs() < 1e-6);
        assert_eq!(tick_from_x(-50.0, rect, 10, 30), 10);
        assert_eq!(tick_from_x(999.0, rect, 10, 30), 30);
    }

    /// 仓库根目录；`cargo test --manifest-path gui/Cargo.toml` 的测试 CWD 是 `gui/`，
    /// 真实归档必须基于 manifest 目录解析，否则测试会因相对路径找不到而静默跳过。
    fn repo_runs() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("gui crate 位于仓库根下")
            .join("runs")
    }

    #[test]
    fn summary_only_highm_archive_reports_scope_instead_of_record_missing() {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "liikesim_gui_replay_summary_{}_{}",
            std::process::id(),
            id
        ));
        fs::create_dir_all(dir.join("data")).expect("创建汇总归档目录");
        fs::write(dir.join("data").join("cases.csv"), "scenario_id,speed_kmh\n").unwrap();
        fs::write(dir.join("data").join("analysis.json"), "{}").unwrap();
        let error = load_replay_run(&dir).unwrap_err();
        assert!(error.contains("逐窗"), "{error}");
        assert!(error.contains("可用分析范围"), "{error}");
        assert!(error.contains("不支持逐车回放"), "{error}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rerun_records_are_labeled_and_do_not_impersonate_original_archives() {
        let mut rerun = record("fixed-108", 0.1, 2, 4);
        rerun["rerun"] = serde_json::json!(true);
        rerun["source"] = serde_json::json!("manual-rerun");
        let a = temp_run("rerun", TWO_ROAD_XML, &rerun, None);
        let loaded = load_replay_run(&a.dir).expect("复跑记录可加载");
        assert!(loaded.meta.origin.contains("复跑"), "{}", loaded.meta.origin);
        assert!(loaded.meta.origin.contains("manual-rerun"), "{}", loaded.meta.origin);
        let mut repro = record("dynamic", 0.1, 2, 4);
        repro["run_id"] = serde_json::json!("run-dynamic-repro");
        let b = temp_run("repro", TWO_ROAD_XML, &repro, None);
        let loaded_b = load_replay_run(&b.dir).expect("repro 命名记录可加载");
        assert!(loaded_b.meta.origin.contains("复跑"), "{}", loaded_b.meta.origin);
        let c = temp_run("orig", TWO_ROAD_XML, &record("fixed-108", 0.1, 2, 4), None);
        assert_eq!(load_replay_run(&c.dir).unwrap().meta.origin, "原始记录");
    }

    #[test]
    fn real_highm_batch_archive_reports_summary_only_scope_when_present() {
        let attempt = repo_runs().join("vsl211/t975-default/attempt-1");
        if !attempt.join("data").join("cases.csv").is_file() {
            return;
        }
        let error = load_replay_run(&attempt).unwrap_err();
        assert!(error.contains("逐窗") && error.contains("不支持逐车回放"), "{error}");
    }

    #[test]
    fn real_research_archives_load_when_present() {
        let runs = repo_runs();
        let root_a = runs.join("research1164");
        let root_b = runs.join("research1166v3");
        if !root_a.join("data").join("runs").is_dir() || !root_b.join("data").join("runs").is_dir() {
            return;
        }
        let pair = load_replay_pair(&root_a, &root_b).expect("真实研究归档应可双实验回放");
        assert!(pair.trajectory_ready());
        assert_eq!(pair.a.meta.origin, "原始记录");
        assert_eq!(pair.tick_s(), 0.1);
        assert_eq!((pair.range_start, pair.range_end), (2, 2401));
        assert!(pair.missing_ticks(Side::A, pair.range_start, pair.range_end).is_empty());
        let mut session = ReplaySession::new(pair);
        session.seek(500);
        assert_eq!(session.playhead, 500);
        assert_eq!(session.seek_missing(true), None, "真实归档无缺帧");
        let frame = session.pair.frame(Side::A, 300).expect("真实归档含 tick 300");
        assert!(!frame.vehicles.is_empty(), "真实归档样本非空");
        assert!(frame.vehicles.iter().all(|v| v.x.is_finite() && v.y.is_finite()));
    }

    #[test]
    fn cross_engine_java_and_rust_formal_archives_pair_when_present() {
        let runs = repo_runs();
        let java = runs.join("v040_formal/runs/java__d_critical__fixed-108__r1/attempt-1");
        let rust = runs.join(
            "v040_formal/runs/rust__d_critical__fixed-108__seed-default/attempt-1",
        );
        if !java.join("record.json").is_file() || !rust.join("record.json").is_file() {
            return;
        }
        let pair = load_replay_pair(&java, &rust).expect("Java/Rust 同路网正式归档应可配对回放");
        assert!(pair.trajectory_ready());
        assert_eq!(pair.tick_s(), 0.1);
        assert_eq!((pair.range_start, pair.range_end), (2, 1801));
        assert_eq!(pair.a.meta.engine, "java");
        assert_eq!(pair.b.meta.engine, "rust");
        assert_eq!(pair.a.meta.demand_id, "d_critical");
        assert_eq!(pair.b.meta.demand_id, "d_critical");
        assert_eq!(pair.a.meta.arm_id, "fixed-108");
        assert_eq!(pair.b.meta.arm_id, "fixed-108");
        assert_eq!(pair.a.meta.repeat, "r1", "Java 运行按重复标识");
        assert_eq!(pair.b.meta.repeat, "—", "Rust 运行按种子标识，repeat 缺省为 —");
        assert!(pair.missing_ticks(Side::A, pair.range_start, pair.range_end).is_empty());
        assert!(pair.missing_ticks(Side::B, pair.range_start, pair.range_end).is_empty());
        for side in [Side::A, Side::B] {
            let run = pair.run(side);
            let mut total = 0usize;
            let mut unplaced = 0usize;
            for frame in run.frames.values() {
                total += frame.vehicles.len();
                unplaced += frame.unplaced;
                assert!(
                    frame.vehicles.iter().all(|v| v.x.is_finite() && v.y.is_finite()),
                    "{:?} tick {} 存在非有限坐标",
                    side,
                    frame.tick
                );
            }
            assert!(total > 0, "{:?} 应含逐车样本", side);
            assert_eq!(unplaced, 0, "{:?} 全部样本应能投影到路网几何", side);
        }
    }

    #[test]
    fn missing_frame_jumps_step_through_either_side() {
        let samples_a = [2, 3, 5, 6, 7]
            .into_iter()
            .map(|tick| sample(tick, serde_json::json!({})))
            .collect::<Vec<_>>()
            .join("\n");
        let samples_b = [2, 3, 4, 5, 7]
            .into_iter()
            .map(|tick| sample(tick, serde_json::json!({})))
            .collect::<Vec<_>>()
            .join("\n");
        let a = temp_run("miss-a", TWO_ROAD_XML, &record("fixed-108", 0.1, 2, 7), Some(&samples_a));
        let b = temp_run("miss-b", TWO_ROAD_XML, &record("dynamic", 0.1, 2, 7), Some(&samples_b));
        let pair = load_replay_pair(&a.dir, &b.dir).unwrap();
        let mut session = ReplaySession::new(pair);
        assert_eq!(session.seek_missing(true), Some(4), "A 缺 tick 4");
        assert_eq!(session.playhead, 4);
        assert_eq!(session.seek_missing(true), Some(6), "B 缺 tick 6");
        assert_eq!(session.playhead, 6);
        assert_eq!(session.seek_missing(true), None, "到终点后无更多缺帧");
        assert_eq!(session.playhead, 6);
        assert_eq!(session.seek_missing(false), Some(4), "向前回到 tick 4");
        assert_eq!(session.playhead, 4);
        assert_eq!(session.seek_missing(false), None, "起点之前无缺帧");
        session.seek(7);
        assert_eq!(session.seek_missing(false), Some(6));
    }

    #[test]
    fn replay_window_renders_headlessly_for_pair_and_metadata_only() {
        let samples = (2..=6)
            .map(|tick| {
                sample(
                    tick,
                    serde_json::json!({
                        "v1": {"edge": 1, "lane": 1, "speed": 10.0, "position": 20.0, "is_transfer": false}
                    }),
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let a = temp_run("ui-a", TWO_ROAD_XML, &record("fixed-108", 0.1, 2, 6), Some(&samples));
        let b = temp_run("ui-b", TWO_ROAD_XML, &record("dynamic", 0.1, 2, 6), Some(&samples));
        let mut panel = ReplayPanel::default();
        assert!(panel.load_paths(&a.dir, &b.dir));
        panel.visible = true;
        assert!(panel.session.is_some());
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 900.0))),
            ..Default::default()
        };
        let _ = crate::run_ui_headless(&ctx, raw.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| panel.window_ui(ui.ctx()));
        });
        if let Some(session) = panel.session.as_mut() {
            session.toggle_play();
            assert!(session.advance(0.3));
        }
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| panel.window_ui(ui.ctx()));
        });

        let missing = temp_run("ui-meta", TWO_ROAD_XML, &record("fixed-108", 0.1, 2, 6), None);
        let mut metadata_only = ReplayPanel::default();
        assert!(metadata_only.load_paths(&missing.dir, &b.dir));
        metadata_only.visible = true;
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 900.0))),
            ..Default::default()
        };
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| metadata_only.window_ui(ui.ctx()));
        });
    }
}
