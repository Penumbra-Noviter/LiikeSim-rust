//! G3 结果数据适配：把主库公开的只读统计整理成面板快照与六类图数据。
//!
//! 口径矩阵见 `research/gui-g3-results-matrix.md`：
//! - 队列系列：解析 `ResultRecorder::queue_csv_text()`（与 `showSimulationResult` 同源）；
//! - 路段速度/投放数/行程时间：读 `Simulator::edge_time_stats` 的 10 Hz 时间桶；
//! - 断面流量/速度：调 `detector_api::dispatch("getSingleDataCaptureInfo", …)`（1 s 窗口），
//!   不在 GUI 侧重算窗口聚合。
//!
//! 主库的相位通行能力/延误、exitTime/delayIndex、stopTimeList 由
//! `result_stats::ResultStats` 只读观察者提供（批次 157 / TD-230），GUI 只做展示与桶聚合。

use std::collections::BTreeMap;

use liikesim_rs::detector_api;
use liikesim_rs::java_number::float_text as java_float_text;
use liikesim_rs::result::QUEUE_HEADER;
use liikesim_rs::result_stats::{
    ExitRecord, PhaseCapacityRow, PhaseDelayRow, ResultStats, StopRecord, CRLF, DELAY_HEADER,
    STOP_TIMES_HEADER,
};
use liikesim_rs::sim::Simulator;
use serde_json::{json, Value};

/// 检测器 1 s 窗口样本（从主库协议响应解出）。
#[derive(Debug, Clone, PartialEq)]
pub struct DetectorSample {
    /// 查询时刻（秒）。
    pub sim_time: f64,
    /// 窗口内车数（`vehicleNumber`）。
    pub count: i32,
    /// 窗口按车数加权均速（`vehicleAverageSpeed`）；`-1` 表示窗口无车 ⇒ `None`。
    pub avg_speed: Option<f64>,
    /// 查询窗口长度（秒，当前固定 1）。
    pub interval: i32,
}

/// 单个采集点的当前快照。
#[derive(Debug, Clone, PartialEq)]
pub struct DetectorSnapshot {
    /// 采集点编号（XML `dcNo`）。
    pub id: i32,
    /// 所属路段。
    pub road_no: i32,
    /// 所属车道。
    pub lane_no: i32,
    /// 本次查询得到的样本；仿真时刻不足 1 s 时为 `None`。
    pub sample: Option<DetectorSample>,
    /// 协议返回非 JSON 错误文本时的原文。
    pub error: Option<String>,
}

/// 一条「路段-车道」的排队长度序列。
#[derive(Debug, Clone, PartialEq)]
pub struct QueueSeries {
    /// 路段编号。
    pub edge: i32,
    /// 车道编号。
    pub lane: i32,
    /// `[仿真时刻, 排队长度]`，按时刻升序。
    pub points: Vec<[f64; 2]>,
}

/// 单个路段的三类历史序列（时间桶 → 值）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EdgeSeries {
    /// 路段编号。
    pub edge: i32,
    /// `[时间桶/10 s, 平均速度 m/s]`。
    pub speed: Vec<[f64; 2]>,
    /// `[时间桶/10 s, 投放车辆数]`。
    pub entrance: Vec<[f64; 2]>,
    /// `[时间桶/10 s, 驶离车辆平均通行时间 s]`。
    pub travel_time: Vec<[f64; 2]>,
}

/// 一次 `RefreshResults` 的结果快照（epoch/seq 与请求时 worker 状态一致）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ResultSnapshot {
    /// 复位代数。
    pub epoch: u64,
    /// 当前帧序号。
    pub seq: u64,
    /// 仿真时刻（秒）。
    pub sim_time: f64,
    /// 当前在网车辆数。
    pub vehicle_count: usize,
    /// 已记账轨迹行数。
    pub trajectory_rows: usize,
    /// 已记账队列行数。
    pub queue_rows: usize,
    /// 按 (edge, lane) 分组的排队序列。
    pub queue_series: Vec<QueueSeries>,
    /// 按路段升序的历史序列。
    pub edge_series: Vec<EdgeSeries>,
    /// 按采集点编号升序的断面快照。
    pub detectors: Vec<DetectorSnapshot>,
    /// 相位通行能力（主库 `ResultStats::phase_capacity_rows`，含 `chart_visible` 筛选位）。
    pub phase_capacity: Vec<PhaseCapacityRow>,
    /// 相位延误均值（主库 `ResultStats::phase_delay_rows`）。
    pub phase_delays: Vec<PhaseDelayRow>,
    /// 路口总延误（节点 → 相位均值之和）。
    pub intersection_delays: Vec<(i32, f32)>,
    /// 退出记录（`exitTime` + `delayIndex`，供周期图与 CSV）。
    pub exit_records: Vec<ExitRecord>,
    /// 停车事件（`stopTimeList`，供周期图与 CSV）。
    pub stop_records: Vec<StopRecord>,
    /// 路段 → 信号周期（秒）。
    pub signal_cycles: BTreeMap<i32, i32>,
}

/// 一条图表曲线。
#[derive(Debug, Clone, PartialEq)]
pub struct ChartSeries {
    /// 图例名。
    pub name: String,
    /// 数据点 `[x, y]`。
    pub points: Vec<[f64; 2]>,
}

/// 六类图的统一数据结构（面板绘图与 SVG/PNG 导出共用）。
#[derive(Debug, Clone, PartialEq)]
pub struct ChartData {
    /// 标题。
    pub title: String,
    /// x 轴标签。
    pub x_label: String,
    /// y 轴标签。
    pub y_label: String,
    /// 曲线列表（可为空，表示暂无数据）。
    pub series: Vec<ChartSeries>,
}

/// 九类全局图的固定标题（面板与导出共用；顺序即面板顺序）。
pub const CHART_TITLES: [&str; 9] = [
    "排队长度统计",
    "路段平均速度统计",
    "路段投放车辆数统计",
    "路段平均行程时间统计",
    "断面流量统计",
    "断面平均速度统计",
    "通行能力统计",
    "相位延误统计",
    "路口总延误时间统计",
];

/// 三类周期图标题（面板输入路段/车道号且该路段有信号周期时追加在全局图后）。
pub const CYCLE_CHART_TITLES: [&str; 3] = [
    "周期-最大排队长度统计",
    "周期-延误指数统计",
    "周期-停车次数统计",
];

/// 检测器历史（GUI 每次 `RefreshResults` 追加一点；epoch 变化清空）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DetectorHistory {
    epoch: u64,
    samples: BTreeMap<i32, Vec<DetectorSample>>,
}

impl DetectorHistory {
    /// 与当前 epoch 对齐：变化即清空历史。
    pub fn sync_epoch(&mut self, epoch: u64) {
        if epoch != self.epoch {
            self.samples.clear();
            self.epoch = epoch;
        }
    }

    /// 消费一个快照；同采集点同/旧时刻不重复追加（防止重发同一帧产生重复点）。
    pub fn push_snapshot(&mut self, snapshot: &ResultSnapshot) {
        self.sync_epoch(snapshot.epoch);
        for detector in &snapshot.detectors {
            let Some(sample) = &detector.sample else {
                continue;
            };
            let list = self.samples.entry(detector.id).or_default();
            if list
                .last()
                .map_or(true, |last| sample.sim_time > last.sim_time)
            {
                list.push(sample.clone());
            }
        }
    }

    /// 某采集点的历史样本（无则空切片）。
    pub fn samples(&self, id: i32) -> &[DetectorSample] {
        self.samples.get(&id).map_or(&[], Vec::as_slice)
    }

    /// 当前 epoch。
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// 某采集点已记录点数。
    pub fn len_for(&self, id: i32) -> usize {
        self.samples.get(&id).map_or(0, Vec::len)
    }
}

/// 从 worker 状态与主库公开面构建快照。
///
/// `queue_csv` 是 `ResultRecorder::queue_csv_text()` 的全文；`queue_rows` / `trajectory_rows`
/// 是记账器计数（面板摘要显示）。`sim` 只读（查询检测器需要 `&mut`，但协议命令只读不推进）。
pub fn build_snapshot(
    epoch: u64,
    seq: u64,
    sim: &mut Simulator,
    queue_csv: &str,
    queue_rows: usize,
    trajectory_rows: usize,
    stats: &ResultStats,
) -> ResultSnapshot {
    let sim_time = sim.current_time();
    let vehicle_count = sim.vehicles().len();
    let queue_series = parse_queue_csv(queue_csv);
    let mut edges: Vec<i32> = sim.net().roads.keys().copied().collect();
    edges.sort_unstable();
    let edge_series = edges
        .into_iter()
        .map(|edge| {
            let mut series = EdgeSeries {
                edge,
                ..EdgeSeries::default()
            };
            if let Some(stats) = sim.edge_time_stats(edge) {
                series.speed = stats
                    .speed_accel
                    .iter()
                    .map(|(&bucket, &(speed, _accel))| [bucket_time(bucket), speed])
                    .collect();
                series.entrance = stats
                    .entrance_count
                    .iter()
                    .map(|(&bucket, &count)| [bucket_time(bucket), f64::from(count)])
                    .collect();
                series.travel_time = stats
                    .exit_travel
                    .iter()
                    .filter_map(|(&bucket, list)| {
                        (!list.is_empty()).then(|| {
                            let sum: f64 = list.iter().sum();
                            [bucket_time(bucket), sum / list.len() as f64]
                        })
                    })
                    .collect();
            }
            series
        })
        .collect();

    let mut specs: Vec<(i32, i32, i32)> = sim
        .net()
        .capture_points
        .iter()
        .map(|p| (p.dc_no, p.road_no, p.lane_no))
        .collect();
    specs.sort_unstable();
    let time_sec = sim_time.round() as i32;
    let detectors = specs
        .into_iter()
        .map(|(id, road_no, lane_no)| query_detector(sim, id, road_no, lane_no, sim_time, time_sec))
        .collect();

    ResultSnapshot {
        epoch,
        seq,
        sim_time,
        vehicle_count,
        trajectory_rows,
        queue_rows,
        queue_series,
        edge_series,
        detectors,
        phase_capacity: stats.phase_capacity_rows(),
        phase_delays: stats.phase_delay_rows(),
        intersection_delays: stats.intersection_delay_rows(),
        exit_records: stats.exit_records(),
        stop_records: stats.stop_records(),
        signal_cycles: stats.signal_cycles(),
    }
}

fn bucket_time(bucket: i64) -> f64 {
    bucket as f64 / 10.0
}

/// 解析队列 CSV 全文为按 `(edge, lane)` 升序的序列（跳过表头与空行）。
fn parse_queue_csv(csv: &str) -> Vec<QueueSeries> {
    let mut grouped: BTreeMap<(i32, i32), Vec<[f64; 2]>> = BTreeMap::new();
    for line in csv.lines().skip(1) {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line == QUEUE_HEADER {
            continue;
        }
        let fields: Vec<&str> = line.split(',').collect();
        if fields.len() != 4 {
            continue;
        }
        let (Ok(time), Ok(edge), Ok(lane), Ok(queue)) = (
            fields[0].parse::<f64>(),
            fields[1].parse::<i32>(),
            fields[2].parse::<i32>(),
            fields[3].parse::<f64>(),
        ) else {
            continue;
        };
        if !time.is_finite() || !queue.is_finite() {
            continue;
        }
        grouped
            .entry((edge, lane))
            .or_default()
            .push([time, queue]);
    }
    grouped
        .into_iter()
        .map(|((edge, lane), points)| QueueSeries {
            edge,
            lane,
            points,
        })
        .collect()
}

fn query_detector(
    sim: &mut Simulator,
    id: i32,
    road_no: i32,
    lane_no: i32,
    sim_time: f64,
    time_sec: i32,
) -> DetectorSnapshot {
    // 协议层 `check_interval` 用 `protocol_time().round()`；仿真未满 1 s 时
    // `interval=1` 可能因四舍五入被误判为可用或落入未统计窗口 ⇒ GUI 侧显式用
    // `sim_time >= 1.0` 作门。
    if sim_time < 1.0 || time_sec < 1 {
        return DetectorSnapshot {
            id,
            road_no,
            lane_no,
            sample: None,
            error: None,
        };
    }
    const INTERVAL: i32 = 1;
    let params = json!({
        "dataCaptureId": id,
        "interval": INTERVAL,
        "attributes": ["edgeId", "laneId", "vehicleNumber", "vehicleAverageSpeed"],
    });
    let Some(text) = detector_api::dispatch("getSingleDataCaptureInfo", &params, sim) else {
        return DetectorSnapshot {
            id,
            road_no,
            lane_no,
            sample: None,
            error: Some("请求失败：未实现 getSingleDataCaptureInfo".to_string()),
        };
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(value) => {
            let count = value
                .get("vehicleNumber")
                .and_then(Value::as_i64)
                .unwrap_or(0) as i32;
            let avg_speed = value
                .get("vehicleAverageSpeed")
                .and_then(Value::as_f64)
                .filter(|avg| *avg >= 0.0);
            DetectorSnapshot {
                id,
                road_no: value
                    .get("edgeId")
                    .and_then(Value::as_i64)
                    .map_or(road_no, |v| v as i32),
                lane_no: value
                    .get("laneId")
                    .and_then(Value::as_i64)
                    .map_or(lane_no, |v| v as i32),
                sample: Some(DetectorSample {
                    sim_time,
                    count,
                    avg_speed,
                    interval: INTERVAL,
                }),
                error: None,
            }
        }
        Err(_) => DetectorSnapshot {
            id,
            road_no,
            lane_no,
            sample: None,
            error: Some(text),
        },
    }
}

/// 把快照 + 检测器历史整理成六类图（顺序固定同 [`CHART_TITLES`]）。
pub fn chart_data(snapshot: &ResultSnapshot, history: &DetectorHistory) -> Vec<ChartData> {
    let queue = ChartData {
        title: CHART_TITLES[0].to_string(),
        x_label: "时间 (s)".to_string(),
        y_label: "排队长度 (m)".to_string(),
        series: snapshot
            .queue_series
            .iter()
            .map(|s| ChartSeries {
                name: format!("{}号路段{}号车道", s.edge, s.lane),
                points: s.points.clone(),
            })
            .collect(),
    };
    let edge_chart = |title: &str, y_label: &str, pick: fn(&EdgeSeries) -> &Vec<[f64; 2]>| ChartData {
        title: title.to_string(),
        x_label: "时间 (s)".to_string(),
        y_label: y_label.to_string(),
        series: snapshot
            .edge_series
            .iter()
            .map(|edge| ChartSeries {
                name: format!("{}号路段", edge.edge),
                points: pick(edge).clone(),
            })
            .filter(|series| !series.points.is_empty())
            .collect(),
    };
    let flow = ChartData {
        title: CHART_TITLES[4].to_string(),
        x_label: "时间 (s)".to_string(),
        y_label: "流量 (veh/h)".to_string(),
        series: snapshot
            .detectors
            .iter()
            .map(|detector| {
                let points = history
                    .samples(detector.id)
                    .iter()
                    .filter(|sample| sample.interval > 0)
                    .map(|sample| {
                        [
                            sample.sim_time,
                            f64::from(sample.count) * 3600.0 / f64::from(sample.interval),
                        ]
                    })
                    .collect();
                ChartSeries {
                    name: format!("{}号断面", detector.id),
                    points,
                }
            })
            .filter(|series| !series.points.is_empty())
            .collect(),
    };
    let speed = ChartData {
        title: CHART_TITLES[5].to_string(),
        x_label: "时间 (s)".to_string(),
        y_label: "平均速度 (m/s)".to_string(),
        series: snapshot
            .detectors
            .iter()
            .map(|detector| {
                let points = history
                    .samples(detector.id)
                    .iter()
                    .filter_map(|sample| {
                        sample
                            .avg_speed
                            .map(|avg| [sample.sim_time, avg])
                    })
                    .collect();
                ChartSeries {
                    name: format!("{}号断面", detector.id),
                    points,
                }
            })
            .filter(|series| !series.points.is_empty())
            .collect(),
    };
    let phase_capacity = ChartData {
        title: CHART_TITLES[6].to_string(),
        x_label: "相位号".to_string(),
        y_label: "通行能力 (veh/h)".to_string(),
        series: group_by_node(
            snapshot
                .phase_capacity
                .iter()
                .filter(|row| row.chart_visible)
                .map(|row| (row.node, f64::from(row.phase), f64::from(row.capacity))),
        ),
    };
    let phase_delay = ChartData {
        title: CHART_TITLES[7].to_string(),
        x_label: "相位号".to_string(),
        y_label: "平均延误 (s)".to_string(),
        series: group_by_node(
            snapshot
                .phase_delays
                .iter()
                .map(|row| (row.node, f64::from(row.phase), f64::from(row.mean_delay))),
        ),
    };
    let intersection_delay = ChartData {
        title: CHART_TITLES[8].to_string(),
        x_label: "路口编号".to_string(),
        y_label: "总延误 (s)".to_string(),
        series: vec![ChartSeries {
            name: "路口总延误".to_string(),
            points: snapshot
                .intersection_delays
                .iter()
                .map(|&(node, total)| [f64::from(node), f64::from(total)])
                .collect(),
        }],
    };
    vec![
        queue,
        edge_chart(CHART_TITLES[1], "平均速度 (m/s)", |e| &e.speed),
        edge_chart(CHART_TITLES[2], "投放车辆数", |e| &e.entrance),
        edge_chart(CHART_TITLES[3], "平均行程时间 (s)", |e| &e.travel_time),
        flow,
        speed,
        phase_capacity,
        phase_delay,
        intersection_delay,
    ]
}

fn group_by_node<I: Iterator<Item = (i32, f64, f64)>>(items: I) -> Vec<ChartSeries> {
    let mut grouped: BTreeMap<i32, Vec<[f64; 2]>> = BTreeMap::new();
    for (node, x, y) in items {
        grouped.entry(node).or_default().push([x, y]);
    }
    grouped
        .into_iter()
        .map(|(node, points)| ChartSeries {
            name: format!("{node}号路口"),
            points,
        })
        .collect()
}

/// 周期参数门：`road > 0` 且该路段有信号周期，`time = floor(sim_time) > 0`。
fn cycle_time(snapshot: &ResultSnapshot, road: i32) -> Option<(i32, i32)> {
    if road <= 0 {
        return None;
    }
    let cycle = *snapshot.signal_cycles.get(&road)?;
    let time = snapshot.sim_time.floor() as i32;
    (cycle > 0 && time > 0).then_some((cycle, time))
}

fn cycle_buckets(cycle: i32, time: i32) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < time {
        out.push((i, i + cycle));
        i += cycle;
    }
    out
}

/// 三类周期图（原版 `showAll` 门 `roadNo > 0 && laneNo > 0`）：无有效选择/信号周期 ⇒ 空。
pub fn cycle_charts(snapshot: &ResultSnapshot, road: i32, lane: i32) -> Vec<ChartData> {
    if road <= 0 || lane <= 0 {
        return Vec::new();
    }
    let Some((cycle, time)) = cycle_time(snapshot, road) else {
        return Vec::new();
    };
    let buckets = cycle_buckets(cycle, time);
    let name = format!("{road}号路段{lane}号车道");
    let queue = ChartData {
        title: CYCLE_CHART_TITLES[0].to_string(),
        x_label: "周期末时刻 (s)".to_string(),
        y_label: "最大排队长度 (m)".to_string(),
        series: vec![ChartSeries {
            name: name.clone(),
            points: buckets
                .iter()
                .map(|&(lo, hi)| {
                    let mut max_q = 0.0f64;
                    if let Some(series) = snapshot
                        .queue_series
                        .iter()
                        .find(|s| s.edge == road && s.lane == lane)
                    {
                        for point in &series.points {
                            if point[0] >= f64::from(lo)
                                && point[0] < f64::from(hi)
                                && point[1] > max_q
                            {
                                max_q = point[1];
                            }
                        }
                    }
                    [f64::from(hi), max_q]
                })
                .collect(),
        }],
    };
    let delay = ChartData {
        title: CYCLE_CHART_TITLES[1].to_string(),
        x_label: "周期末时刻 (s)".to_string(),
        y_label: "延误指数".to_string(),
        series: vec![ChartSeries {
            name: name.clone(),
            points: buckets
                .iter()
                .map(|&(lo, hi)| {
                    let mut sum = 0.0f64;
                    for record in &snapshot.exit_records {
                        if record.edge == road
                            && record.lane == lane
                            && record.exit_time >= f64::from(lo)
                            && record.exit_time < f64::from(hi)
                        {
                            sum += record.delay_index;
                        }
                    }
                    [f64::from(hi), f64::from(sum as f32)]
                })
                .collect(),
        }],
    };
    let stops = ChartData {
        title: CYCLE_CHART_TITLES[2].to_string(),
        x_label: "周期末时刻 (s)".to_string(),
        y_label: "停车次数".to_string(),
        series: vec![ChartSeries {
            name,
            points: buckets
                .iter()
                .map(|&(lo, hi)| {
                    let count = snapshot
                        .stop_records
                        .iter()
                        .filter(|record| {
                            record.edge == road
                                && record.lane == lane
                                && f64::from(record.time) >= f64::from(lo)
                                && f64::from(record.time) < f64::from(hi)
                        })
                        .count();
                    [f64::from(hi), count as f64]
                })
                .collect(),
        }],
    };
    vec![queue, delay, stops]
}

/// 两份周期 CSV 文本（表头逐字 + CRLF；值走 `java_float_text`），供面板「导出周期 CSV」使用。
/// 无效选择/无信号周期/时刻不足 1 s ⇒ `None`。
pub fn cycle_csv_texts(
    snapshot: &ResultSnapshot,
    road: i32,
    lane: i32,
) -> Option<(String, String)> {
    if road <= 0 || lane <= 0 {
        return None;
    }
    let (cycle, time) = cycle_time(snapshot, road)?;
    let buckets = cycle_buckets(cycle, time);
    let mut delay_csv = String::from(DELAY_HEADER);
    delay_csv.push_str(CRLF);
    let mut stop_csv = String::from(STOP_TIMES_HEADER);
    stop_csv.push_str(CRLF);
    for (lo, hi) in buckets {
        let mut delay_sum = 0.0f64;
        for record in &snapshot.exit_records {
            if record.edge == road
                && record.lane == lane
                && record.exit_time >= f64::from(lo)
                && record.exit_time < f64::from(hi)
            {
                delay_sum += record.delay_index;
            }
        }
        let stop_count = snapshot
            .stop_records
            .iter()
            .filter(|record| {
                record.edge == road
                    && record.lane == lane
                    && f64::from(record.time) >= f64::from(lo)
                    && f64::from(record.time) < f64::from(hi)
            })
            .count();
        let label = format!("{hi}s");
        delay_csv.push_str(&format!(
            "{},{},{},{}{}",
            road,
            lane,
            label,
            java_float_text(delay_sum as f32),
            CRLF
        ));
        stop_csv.push_str(&format!(
            "{},{},{},{}{}",
            road,
            lane,
            label,
            java_float_text(stop_count as f32),
            CRLF
        ));
    }
    Some((delay_csv, stop_csv))
}

#[cfg(test)]
mod tests {
    use super::*;
    use liikesim_rs::network::{
        CapturePointSpec, LaneInfo, Network, Road,
    };
    use liikesim_rs::result::{ResultRecorder, CRLF};
    use liikesim_rs::sim::{Landing, Simulator, VehicleParams};

    fn net_with_everything() -> Network {
        let mut net = Network::default();
        net.roads.insert(
            1,
            Road {
                edge: 1,
                length: 100.0,
                lane_num: 1,
                width: 3.5,
                points: vec![(0.0, 0.0), (100.0, 0.0)],
                lane_widths: vec![3.5],
                lane_numbers: vec![1],
                lanes: vec![LaneInfo {
                    no: 1,
                    width: 3.5,
                    speed: 30.0,
                    acceleration: false,
                    solid_left: Vec::new(),
                    solid_right: Vec::new(),
                    node_id: 7,
                }],
                speed_limit: 30.0,
                name: String::new(),
            },
        );
        net.edge_order = vec![1];
        net.capture_points = vec![CapturePointSpec {
            dc_no: 5,
            dc_name: "断面5".into(),
            location: 50.0,
            node_id: 0,
            road_no: 1,
            lane_no: 1,
        }];
        net
    }

    #[test]
    fn parse_queue_csv_groups_by_edge_lane_in_order() {
        let csv = format!(
            "{QUEUE_HEADER}{CRLF}1.0,2,1,3.0{CRLF}1.0,1,2,4.5{CRLF}2.0,2,1,0.0{CRLF}"
        );
        let series = parse_queue_csv(&csv);
        assert_eq!(series.len(), 2);
        assert_eq!((series[0].edge, series[0].lane), (1, 2));
        assert_eq!(series[0].points, vec![[1.0, 4.5]]);
        assert_eq!((series[1].edge, series[1].lane), (2, 1));
        assert_eq!(series[1].points, vec![[1.0, 3.0], [2.0, 0.0]]);
    }

    #[test]
    fn snapshot_reads_edge_history_and_skips_detector_before_one_second() {
        let mut sim = Simulator::new(net_with_everything(), 0.1);
        sim.insert_external_vehicle(
            "v1",
            &VehicleParams::default(),
            Landing::on_road(1, 1, 40.0),
        );
        for _ in 0..5 {
            sim.step();
        }
        let mut recorder = ResultRecorder::default();
        recorder.record_step(&sim);
        let snap = build_snapshot(
            3,
            9,
            &mut sim,
            &recorder.queue_csv_text(),
            recorder.queue_row_count(),
            recorder.trajectory_row_count(),
            recorder.stats(),
        );
        assert_eq!((snap.epoch, snap.seq), (3, 9));
        assert_eq!(snap.vehicle_count, 1);
        assert_eq!(snap.trajectory_rows, 1);
        assert_eq!(snap.queue_rows, 1);
        assert_eq!(snap.queue_series.len(), 1);
        assert_eq!(snap.edge_series.len(), 1);
        assert!(!snap.edge_series[0].speed.is_empty(), "每步写 speed_accel");
        assert_eq!(snap.detectors.len(), 1);
        assert!(snap.detectors[0].sample.is_none(), "t=0.5 < 1s 不查询");
        assert!(snap.detectors[0].error.is_none());
    }

    #[test]
    fn detector_query_after_one_second_returns_window_count_and_average() {
        let mut sim = Simulator::new(net_with_everything(), 0.1);
        // 先空跑到 t=1.0，再在采集点前 1 cm 放车，下一步（t=1.1，秒桶=1）跨点。
        for _ in 0..10 {
            sim.step();
        }
        sim.insert_external_vehicle(
            "v1",
            &VehicleParams::default(),
            Landing::on_road(1, 1, 49.99),
        );
        sim.step();
        let recorder = ResultRecorder::default();
        let snap = build_snapshot(
            0,
            11,
            &mut sim,
            &recorder.queue_csv_text(),
            0,
            0,
            recorder.stats(),
        );
        let detector = &snap.detectors[0];
        assert_eq!(
            (detector.id, detector.road_no, detector.lane_no),
            (5, 1, 1)
        );
        let sample = detector.sample.as_ref().expect("t>=1 应查询成功");
        assert_eq!(sample.interval, 1);
        assert!(
            (sample.sim_time - 1.1).abs() < 1e-9,
            "sim_time 应为步后时间 1.1：{}",
            sample.sim_time
        );
        assert!(sample.count >= 1, "车辆跨过采集点应被记一次：{sample:?}");
        assert!(sample.avg_speed.is_some());
        assert!(detector.error.is_none());
    }

    #[test]
    fn detector_history_dedupes_same_time_and_clears_on_epoch() {
        let mut history = DetectorHistory::default();
        let mut snapshot = ResultSnapshot {
            epoch: 1,
            seq: 1,
            sim_time: 1.0,
            vehicle_count: 0,
            trajectory_rows: 0,
            queue_rows: 0,
            queue_series: Vec::new(),
            edge_series: Vec::new(),
            detectors: vec![DetectorSnapshot {
                id: 5,
                road_no: 1,
                lane_no: 1,
                sample: Some(DetectorSample {
                    sim_time: 1.0,
                    count: 2,
                    avg_speed: Some(10.0),
                    interval: 1,
                }),
                error: None,
            }],
            ..Default::default()
        };
        history.push_snapshot(&snapshot);
        history.push_snapshot(&snapshot);
        assert_eq!(history.len_for(5), 1);
        snapshot.epoch = 2;
        history.push_snapshot(&snapshot);
        assert_eq!(history.epoch(), 2);
        assert_eq!(history.len_for(5), 1, "新 epoch 清空后重建");
    }

    #[test]
    fn chart_data_always_returns_nine_charts_with_expected_titles() {
        let snapshot = ResultSnapshot {
            epoch: 1,
            seq: 1,
            sim_time: 1.0,
            vehicle_count: 0,
            trajectory_rows: 0,
            queue_rows: 0,
            queue_series: vec![QueueSeries {
                edge: 1,
                lane: 2,
                points: vec![[1.0, 3.0]],
            }],
            edge_series: vec![EdgeSeries {
                edge: 1,
                speed: vec![[0.1, 8.0]],
                entrance: vec![[0.1, 2.0]],
                travel_time: vec![[0.1, 4.0]],
            }],
            detectors: vec![DetectorSnapshot {
                id: 5,
                road_no: 1,
                lane_no: 1,
                sample: Some(DetectorSample {
                    sim_time: 1.0,
                    count: 3,
                    avg_speed: Some(12.0),
                    interval: 1,
                }),
                error: None,
            }],
            ..Default::default()
        };
        let mut history = DetectorHistory::default();
        history.push_snapshot(&snapshot);
        let charts = chart_data(&snapshot, &history);
        assert_eq!(charts.len(), 9);
        let titles: Vec<&str> = charts.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, CHART_TITLES.to_vec());
        assert_eq!(charts[0].series[0].name, "1号路段2号车道");
        assert_eq!(charts[1].series[0].points, vec![[0.1, 8.0]]);
        assert_eq!(charts[2].series[0].points, vec![[0.1, 2.0]]);
        assert_eq!(charts[3].series[0].points, vec![[0.1, 4.0]]);
        assert_eq!(charts[4].series[0].points, vec![[1.0, 10800.0]]);
        assert_eq!(charts[5].series[0].points, vec![[1.0, 12.0]]);
    }

    #[test]
    fn phase_cycle_charts_and_csv_follow_snapshot_stats() {
        let snapshot = ResultSnapshot {
            sim_time: 25.0,
            phase_capacity: vec![
                PhaseCapacityRow {
                    node: 7,
                    phase: 1,
                    name: "东西直行".into(),
                    duration: 30,
                    capacity: 1600.0 * 30.0 / 41.0,
                    chart_visible: true,
                },
                PhaseCapacityRow {
                    node: 7,
                    phase: 3,
                    name: "全红".into(),
                    duration: 3,
                    capacity: 100.0,
                    chart_visible: false,
                },
            ],
            phase_delays: vec![
                PhaseDelayRow { node: 7, phase: 1, mean_delay: 1.5 },
                PhaseDelayRow { node: 7, phase: 2, mean_delay: 0.5 },
            ],
            intersection_delays: vec![(7, 2.0)],
            queue_series: vec![QueueSeries {
                edge: 1,
                lane: 2,
                points: vec![[1.0, 3.0], [12.0, 5.0], [21.0, 2.0]],
            }],
            exit_records: vec![
                ExitRecord {
                    edge: 1,
                    lane: 2,
                    link_index: 1,
                    vehicle_id: "a".into(),
                    exit_time: 4.0,
                    delay_index: 1.5,
                },
                ExitRecord {
                    edge: 1,
                    lane: 2,
                    link_index: 1,
                    vehicle_id: "b".into(),
                    exit_time: 10.0,
                    delay_index: 2.25,
                },
                ExitRecord {
                    edge: 2,
                    lane: 1,
                    link_index: 1,
                    vehicle_id: "c".into(),
                    exit_time: 4.0,
                    delay_index: 9.0,
                },
            ],
            stop_records: vec![
                StopRecord { edge: 1, lane: 2, time: 4.0 },
                StopRecord { edge: 1, lane: 2, time: 10.0 },
                StopRecord { edge: 1, lane: 2, time: 10.5 },
            ],
            signal_cycles: BTreeMap::from([(1, 10)]),
            ..Default::default()
        };
        let history = DetectorHistory::default();
        let charts = chart_data(&snapshot, &history);
        // 图 7：通行能力只收 chart_visible（相位 3 被剔除），按路口成系列。
        assert_eq!(charts[6].title, "通行能力统计");
        assert_eq!(charts[6].series.len(), 1);
        assert_eq!(charts[6].series[0].name, "7号路口");
        assert_eq!(charts[6].series[0].points.len(), 1);
        assert_eq!(charts[6].series[0].points[0][0], 1.0);
        // 图 8：相位延误按相位号。
        assert_eq!(charts[7].series[0].points, vec![[1.0, 1.5], [2.0, 0.5]]);
        // 图 9：路口总延误按路口编号。
        assert_eq!(charts[8].series[0].points, vec![[7.0, 2.0]]);

        let cycle = cycle_charts(&snapshot, 1, 2);
        assert_eq!(cycle.len(), 3);
        let titles: Vec<&str> = cycle.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, CYCLE_CHART_TITLES.to_vec());
        assert_eq!(
            cycle[0].series[0].points,
            vec![[10.0, 3.0], [20.0, 5.0], [30.0, 2.0]]
        );
        assert_eq!(
            cycle[1].series[0].points,
            vec![[10.0, 1.5], [20.0, 2.25], [30.0, 0.0]]
        );
        assert_eq!(
            cycle[2].series[0].points,
            vec![[10.0, 1.0], [20.0, 2.0], [30.0, 0.0]]
        );
        assert!(cycle_charts(&snapshot, 0, 2).is_empty(), "路段号 0 不生成周期图");
        assert!(cycle_charts(&snapshot, 1, 0).is_empty(), "车道号 0 不生成周期图");
        assert!(cycle_charts(&snapshot, 9, 1).is_empty(), "无信号周期的路段不生成周期图");

        let (delay_csv, stop_csv) = cycle_csv_texts(&snapshot, 1, 2).expect("应生成两份 CSV");
        assert_eq!(
            delay_csv,
            "路段编号,车道编号,时间(s),延迟指数\r\n1,2,10s,1.5\r\n1,2,20s,2.25\r\n1,2,30s,0.0\r\n"
        );
        assert_eq!(
            stop_csv,
            "路段编号,车道编号,时间(s),停车次数\r\n1,2,10s,1.0\r\n1,2,20s,2.0\r\n1,2,30s,0.0\r\n"
        );
        assert!(cycle_csv_texts(&snapshot, 1, 0).is_none());
    }
}