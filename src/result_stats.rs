//! 结果统计只读观察者：补 `VehicleStatistics` 的
//! 相位通行能力 / 相位延误 / 路口总延误 / `exitTime` / `delayIndex` / `stopTimeList`。
//!
//! 设计边界（与 `src/result.rs` 同源理由）：统计是**服务端/worker 持有的只读观察者**，
//! 每步由 `ResultRecorder::record_step` 调 [`observe`] 驱动；`src/sim.rs` 零改动
//! （G1 结构性护栏）。只读取 `Simulator::net()` / `vehicles()` / `protocol_signal_intersections()`
//! / `protocol_next_conn()`。
//!
//! # 源码依据（`F:\rs\decompiled\com\nj\simapp\`）
//!
//! | 事实 | 出处 |
//! |---|---|
//! | `saturationFlow = 3600 / 2.25 = 1600`；相位通行能力 = Σ(1600×车道利用系数)×相位时长/周期 | `simulation/car/statistics/VehicleStatistics.java:177,337-361` |
//! | 车道利用系数（合流链：长度分段基础系数 × 车道调整，夹到 `[0.5,1.0]`） | 同上 `:307-335` |
//! | 相位图筛选：`phaseName.contains("黄灯") \|\| duration != 3`；相位延误均值；路口总延误=相位均值和 | `simulation/result/SimResultUtilsV3.java:122-142,559-590` |
//! | 每步每车道 `edgeLaneDelayTimeList = Σ(pos/length × currentEdgeDelay)` | `VehicleStatistics.java:528-539` |
//! | 每步每相位延误：本车道 `nextConnection` 为 `Connection` 且该相位该 `linkIndex` 为绿 | 同上 `:550-575` |
//! | `currentEdgeDelay = currentEdgeTravelTime − currentEdgeTravelDistance/maxSpeed`；`maxSpeed=min(车型最高速, 本车道限速)` | `simulation/car/execute/UpdateVehicleLocation.java:82-84,268-270` |
//! | 进入 `Connection` 时 `delayList.add(currentEdgeDelay)` 并清零三个累计量 | 同上 `:223-228` |
//! | `speed<0.1` 且未 stop ⇒ 记 `stopTimeList[edge][lane].add(currentTime)`；`speed>0.1 && lastSpeed!=0` 解除 | 同上 `:70-79,256-265` |
//! | 经 `Connection` 进入下游边：`exitTime=currentTime`；`delayIndex=(t−edgeEntranceTime)/((roadLength+connLen)/minSpeed)`；`edgeEntranceTime[newEdge]=t` | 同上 `:139,152-162` |
//! | 周期桶 `[i, i+cycle)`，x 标签 `"{i+cycle}s"`；桶列表由 `i < time` 决定，末桶为完整周期（标签可大于 `time`），样本按完整桶区间归属不截断于 `time`；延误指数按桶求和 / 停车次数按桶计数 | `SimResultUtilsV3.java:734-859` |
//! | 两份周期 CSV 表头 `路段编号,车道编号,时间(s),延迟指数` / `路段编号,车道编号,时间(s),停车次数` | 同上 `:640,661` |
//!
//! # 确定化与步后观测口径（与源码逐动作模拟的已知边界）
//!
//! - 所有映射用 `BTreeMap`、车辆遍历按 id 排序（原版 `HashMap` 遍历序无契约）。
//! - 观察发生在**每步仿真之后**：相位切换（路段↔连接器）按步间快照检测；位移用
//!   `max(0, pos − prev_pos)`；首次见到的车把当前时刻记作其 `edgeEntranceTime[edge]`；
//!   stop/unstop 判定取步后 `speed` / `last_speed`。原版在 `updateVehicleLocation` 的同一步
//!   内可能完成「穿越 + 新边计数 + 再次停车」等多段动作，本实现按步粒度近似（不伪造）。
//! - 观察者不参与仿真计算，不影响任何轨迹字节（G1 逐字节护栏）。

use std::collections::{BTreeMap, BTreeSet};

use crate::java_number::float_text as java_float_text;
use crate::network::{ConnKind, Connector, Network};
use crate::signal::{Intersection, Light};
use crate::sim::{Conn, Simulator};

/// 饱和流率（veh/h）：`3600 / 2.25 = 1600`（`SimPropertyConst.saturatedThw = 2.25f`）。
pub const SATURATION_FLOW: f32 = 1600.0;
/// `-simdelay.csv` 表头（逐字，`SimResultUtilsV3.java:640`）。
pub const DELAY_HEADER: &str = "路段编号,车道编号,时间(s),延迟指数";
/// `-simStopTimes.csv` 表头（逐字，`SimResultUtilsV3.java:661`）。
pub const STOP_TIMES_HEADER: &str = "路段编号,车道编号,时间(s),停车次数";
/// 行尾（与 `result.rs` 的 `CRLF` 同口径：Windows `BufferedWriter.newLine()`）。
pub const CRLF: &str = "\r\n";

/// 单辆车在观察者内的历史状态（跨步）。
#[derive(Debug, Clone)]
struct VehicleTrack {
    edge: i32,
    lane: i32,
    pos: f64,
    on_road: bool,
    conn: Option<Conn>,
    conn_kind: Option<ConnKind>,
    conn_link: i32,
    conn_speed: f64,
    travel_time: f32,
    travel_dist: f32,
    current_delay: f32,
    delay_list: Vec<f32>,
    stopped: bool,
    /// 原版 `VehicleCountDto.edgeEntranceTime`（按边记录最近一次进入时刻）。
    edge_entry_time: BTreeMap<i32, f32>,
}

/// 静态表：路网 + 信号构型派生、与仿真步无关的部分；运行期信号构型变化时整体重建。
#[derive(Debug, Clone, Default)]
struct StaticTables {
    /// 构型指纹（`signals_fingerprint`）；运行期改时长/灯色后变化 ⇒ 触发重建。
    signature: u64,
    /// `(node, phase)` → 通行能力（veh/h，全部有相位表的节点全相位）。
    phase_capacity: BTreeMap<(i32, i32), f32>,
    /// `(node, phase)` → `linkIndex → 灯色`（相位静态灯色表）。
    phase_lights: BTreeMap<(i32, i32), BTreeMap<i32, Light>>,
    /// `node` → 相位号升序列表。
    phases_by_node: BTreeMap<i32, Vec<i32>>,
    /// `(node, phase)` → `(phaseName, duration)`。
    phase_meta: BTreeMap<(i32, i32), (String, i32)>,
    /// 路段 → 该路段所属信控路口的周期（秒）。
    signal_cycle: BTreeMap<i32, i32>,
    /// 原版初始化了 `exitTime`/`delayIndex` 键的 `(fromEdge, fromLane, linkIndex)` 集合。
    exit_keys: BTreeSet<(i32, i32, i32)>,
}

/// 相位通行能力行（供 GUI 图与测试读取）。
#[derive(Debug, Clone, PartialEq)]
pub struct PhaseCapacityRow {
    pub node: i32,
    pub phase: i32,
    pub name: String,
    pub duration: i32,
    pub capacity: f32,
    /// 原版相位通行能力图筛选：`name.contains("黄灯") || duration != 3`。
    pub chart_visible: bool,
}

/// 相位延误行（`intersectionPhaseDelayTimeList` 的均值）。
#[derive(Debug, Clone, PartialEq)]
pub struct PhaseDelayRow {
    pub node: i32,
    pub phase: i32,
    pub mean_delay: f32,
}

/// 一条「经连接器驶入下游」的退出记录（`exitTime` + `delayIndex` 合并投影）。
#[derive(Debug, Clone, PartialEq)]
pub struct ExitRecord {
    pub edge: i32,
    pub lane: i32,
    pub link_index: i32,
    pub vehicle_id: String,
    pub exit_time: f64,
    pub delay_index: f64,
}

/// 一条停车事件（`stopTimeList[edge][lane]` 的一个元素）。
#[derive(Debug, Clone, PartialEq)]
pub struct StopRecord {
    pub edge: i32,
    pub lane: i32,
    pub time: f32,
}

/// 一个周期桶的聚合值（`[start_time, end_time)`；x 标签为 `"{end_time}s"`）。
#[derive(Debug, Clone, PartialEq)]
pub struct CycleBucket {
    /// 桶左端点（秒，含）。
    pub start_time: i32,
    /// 桶右端点（秒，不含）；同时是原版 x 标签数字。
    pub end_time: i32,
    /// 桶内退出车辆 `delayIndex` 之和（原版按 f32 写出）。
    pub delay_index: f64,
    /// 桶内停车事件数。
    pub stop_count: usize,
}

/// 周期分析只读结果（[`ResultStats::cycle_analytics`] 一次产出；GUI 快照图与 CSV 共用）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CycleAnalytics {
    /// 查询时刻（通常为 `floor(sim_time)`）：只决定周期桶个数（桶起点 `i < time`），**不截断样本归属**。
    ///
    /// 末桶是完整周期 `[i, i+cycle)`、标签 `{i+cycle}s` 可大于 `time`；样本按完整桶区间
    /// `[start, end)` 聚合（原版 `SimResultUtilsV3.java:737-751,802-814`）。`time <= 0` 时为空。
    pub time: i32,
    /// 路段 → 信号周期（秒，仅 > 0）。
    pub cycles: BTreeMap<i32, i32>,
    /// `(edge, lane)` → 周期桶序列（按 `end_time` 升序；缺记录车道查询时补零桶）。
    pub lanes: BTreeMap<(i32, i32), Vec<CycleBucket>>,
}

impl CycleAnalytics {
    /// 周期桶边界：`[i, i+cycle)`，`i < time`；非法周期/时段返回空迭代器。
    ///
    /// 补零桶（[`Self::buckets`]）与真实指标桶（[`ResultStats::cycle_metrics`]）共用本函数，
    /// 改分桶规则只改这一处。
    fn cycle_bounds(cycle: i32, time: i32) -> impl Iterator<Item = (i32, i32)> {
        // 桶数用 i64 计算：`time + cycle - 1` 在 i32 下可被构造输入推到溢出
        // （`phaseDuration` 原样接受 i32::MAX），旧 `while i < time; i += cycle`
        // 在该量级只有 1 个桶且 i=0 时不溢出。
        let count = if cycle > 0 && time > 0 {
            let t = i64::from(time);
            let c = i64::from(cycle);
            ((t + c - 1) / c) as usize
        } else {
            0
        };
        (0..count).map(move |index| {
            let start = index as i64 * i64::from(cycle);
            (start as i32, (start + i64::from(cycle)) as i32)
        })
    }

    /// 某路段某车道的周期桶：非法选择 / 无信号周期 / 时段不足 ⇒ `None`；无记录车道补零桶。
    pub fn buckets(&self, edge: i32, lane: i32) -> Option<Vec<CycleBucket>> {
        if edge <= 0 || lane <= 0 {
            return None;
        }
        let cycle = *self.cycles.get(&edge)?;
        if cycle <= 0 || self.time <= 0 {
            return None;
        }
        if let Some(rows) = self.lanes.get(&(edge, lane)) {
            return Some(rows.clone());
        }
        Some(
            Self::cycle_bounds(cycle, self.time)
                .map(|(start_time, end_time)| CycleBucket {
                    start_time,
                    end_time,
                    delay_index: 0.0,
                    stop_count: 0,
                })
                .collect(),
        )
    }

    /// 两份周期 CSV 全文（表头逐字 + CRLF + `java_float_text`）；非法选择/无周期 ⇒ `None`。
    pub fn csv_texts(&self, edge: i32, lane: i32) -> Option<(String, String)> {
        let buckets = self.buckets(edge, lane)?;
        let delay_rows: Vec<(String, f64)> = buckets
            .iter()
            .map(|b| (format!("{}s", b.end_time), b.delay_index))
            .collect();
        let stop_rows: Vec<(String, f64)> = buckets
            .iter()
            .map(|b| (format!("{}s", b.end_time), b.stop_count as f64))
            .collect();
        Some((
            csv_text(DELAY_HEADER, edge, lane, &delay_rows),
            csv_text(STOP_TIMES_HEADER, edge, lane, &stop_rows),
        ))
    }
}

/// 结果统计容器（`ResultRecorder` 的一个字段；`clear()` 同步清空）。
#[derive(Debug, Clone, Default)]
pub struct ResultStats {
    tracks: BTreeMap<String, VehicleTrack>,
    /// `(edge, lane)` → 每步一个 `edgeLaneDelayTime` 样本（按步追加）。
    edge_lane_delay: BTreeMap<(i32, i32), Vec<f32>>,
    /// `(node, phase)` → 每步一个相位延误样本。
    phase_delay: BTreeMap<(i32, i32), Vec<f32>>,
    /// `(edge, lane)` → 停车事件时刻列表（追加序）。
    stop_times: BTreeMap<(i32, i32), Vec<f32>>,
    /// `(fromEdge, fromLane, linkIndex)` → `vehicleId → exitTime`。
    exit_time: BTreeMap<(i32, i32, i32), BTreeMap<String, f64>>,
    /// `(fromEdge, fromLane, linkIndex)` → `vehicleId → delayIndex`。
    delay_index: BTreeMap<(i32, i32, i32), BTreeMap<String, f64>>,
    tables: Option<StaticTables>,
    steps: u64,
}

impl ResultStats {
    /// 清空全部统计（与 `ResultRecorder::clear` 同步）。
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// 按当前信号构型刷新静态派生表（不追加统计样本、不推进 `steps`）。
    ///
    /// 仅当已有表且信号指纹变化时重建；首次观察前的建表仍由 [`observe`] 负责。
    /// 返回是否发生重建。
    pub(crate) fn refresh_static_tables(&mut self, sim: &Simulator) -> bool {
        sync_static_tables(self, sim, false)
    }

    /// 已观察的步数。
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// 是否有任意统计内容（轨迹/队列之外的独立表判据）。
    pub fn has_data(&self) -> bool {
        self.steps > 0
            || !self.tracks.is_empty()
            || !self.edge_lane_delay.is_empty()
            || !self.phase_delay.is_empty()
            || !self.stop_times.is_empty()
            || !self.exit_time.is_empty()
            || !self.delay_index.is_empty()
    }

    /// 每步每车道延误样本（`edgeLaneDelayTimeList`）。
    pub fn edge_lane_delay(&self) -> &BTreeMap<(i32, i32), Vec<f32>> {
        &self.edge_lane_delay
    }

    /// 每步每相位延误样本（`intersectionPhaseDelayTimeList`）。
    pub fn phase_delay_samples(&self) -> &BTreeMap<(i32, i32), Vec<f32>> {
        &self.phase_delay
    }

    /// `stopTimeList[edge][lane]` 原始列表。
    pub fn stop_times(&self) -> &BTreeMap<(i32, i32), Vec<f32>> {
        &self.stop_times
    }

    /// 相位通行能力行（按 `(node, phase)` 升序；含全部相位，`chart_visible` 为原版图筛选）。
    pub fn phase_capacity_rows(&self) -> Vec<PhaseCapacityRow> {
        let Some(tables) = &self.tables else {
            return Vec::new();
        };
        tables
            .phase_capacity
            .iter()
            .map(|(&(node, phase), &capacity)| {
                let (name, duration) = tables
                    .phase_meta
                    .get(&(node, phase))
                    .cloned()
                    .unwrap_or_default();
                let chart_visible = name.contains("黄灯") || duration != 3;
                PhaseCapacityRow {
                    node,
                    phase,
                    name,
                    duration,
                    capacity,
                    chart_visible,
                }
            })
            .collect()
    }

    /// 相位延误均值行（`intersectionPhaseDelayTimeList` 各相位求均值；空列表 = 0）。
    pub fn phase_delay_rows(&self) -> Vec<PhaseDelayRow> {
        self.phase_delay
            .iter()
            .map(|(&(node, phase), list)| PhaseDelayRow {
                node,
                phase,
                mean_delay: mean_f32(list),
            })
            .collect()
    }

    /// 路口总延误：对每个路口的相位均值求和（`showCycle2DelayPanel` 口径）。
    pub fn intersection_delay_rows(&self) -> Vec<(i32, f32)> {
        let mut totals: BTreeMap<i32, f32> = BTreeMap::new();
        for row in self.phase_delay_rows() {
            *totals.entry(row.node).or_insert(0.0) += row.mean_delay;
        }
        totals.into_iter().collect()
    }

    /// 全部退出记录（按 `(edge, lane, link_index, vehicle_id)` 升序）。
    pub fn exit_records(&self) -> Vec<ExitRecord> {
        let mut out = Vec::new();
        for (&(edge, lane, link_index), times) in &self.exit_time {
            for (vehicle_id, exit_time) in times {
                let delay_index = self
                    .delay_index
                    .get(&(edge, lane, link_index))
                    .and_then(|m| m.get(vehicle_id))
                    .copied()
                    .unwrap_or(0.0);
                out.push(ExitRecord {
                    edge,
                    lane,
                    link_index,
                    vehicle_id: vehicle_id.clone(),
                    exit_time: *exit_time,
                    delay_index,
                });
            }
        }
        out
    }

    /// 全部停车事件（按 `(edge, lane)` 升序、组内追加序）。
    pub fn stop_records(&self) -> Vec<StopRecord> {
        let mut out = Vec::new();
        for (&(edge, lane), times) in &self.stop_times {
            for &time in times {
                out.push(StopRecord { edge, lane, time });
            }
        }
        out
    }

    /// 某路段所属信控路口的周期（秒）；无信号 / 无周期 ⇒ `None`。
    pub fn signal_cycle(&self, edge: i32) -> Option<i32> {
        self.tables
            .as_ref()
            .and_then(|t| t.signal_cycle.get(&edge).copied())
    }

    /// 全部 `路段 → 周期` 表（按路段升序；GUI 快照用）。
    pub fn signal_cycles(&self) -> BTreeMap<i32, i32> {
        self.tables
            .as_ref()
            .map(|t| t.signal_cycle.clone())
            .unwrap_or_default()
    }

    /// 单车道周期桶（唯一分桶/聚合实现；所有公开周期接口都走这里）。
    fn cycle_metrics(&self, edge: i32, lane: i32, cycle: i32, time: i32) -> Vec<CycleBucket> {
        if cycle <= 0 || time <= 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (start_time, end_time) in CycleAnalytics::cycle_bounds(cycle, time) {
            let lo = f64::from(start_time);
            let hi = f64::from(end_time);
            let mut sum = 0.0f64;
            for (&(e, l, link_index), times) in &self.exit_time {
                if e != edge || l != lane {
                    continue;
                }
                for (vid, t) in times {
                    if *t < lo || *t >= hi {
                        continue;
                    }
                    if let Some(di) = self
                        .delay_index
                        .get(&(e, l, link_index))
                        .and_then(|m| m.get(vid))
                    {
                        sum += *di;
                    }
                }
            }
            let stop_count = self
                .stop_times
                .get(&(edge, lane))
                .map(|list| {
                    list.iter()
                        .filter(|t| {
                            let tf = f64::from(**t);
                            tf >= lo && tf < hi
                        })
                        .count()
                })
                .unwrap_or(0);
            // 原版 `Double di` 求和后 `Float.valueOf(di.floatValue())` 写入图与文件。
            out.push(CycleBucket {
                start_time,
                end_time,
                delay_index: f64::from(sum as f32),
                stop_count,
            });
        }
        out
    }

    /// 周期分析快照（按 `signal_cycles()` 的全部有效路段预聚合所有出现过的车道；
    /// 无记录车道在 [`CycleAnalytics::buckets`] 中补零桶）。
    ///
    /// 跨配时变更规则：运行期信号构型变化后，静态表按最新构型重建，周期桶/图表/CSV 用
    /// 最新周期对全部历史样本按完整周期桶 `[i, i+cycle)`（`i < time`）重新分桶（不保留旧周期边界；
    /// 末桶标签可大于 `time`，样本不按 `time` 截断）；原始 `exit_time` / `stop_times` 样本不改写。
    /// 未变路口周期不变，结果保持原值。
    pub fn cycle_analytics(&self, time: i32) -> CycleAnalytics {
        let time = time.max(0);
        let mut analytics = CycleAnalytics {
            time,
            ..Default::default()
        };
        if time <= 0 {
            return analytics;
        }
        for (edge, cycle) in self.signal_cycles() {
            if cycle <= 0 {
                continue;
            }
            analytics.cycles.insert(edge, cycle);
            let mut lane_set: BTreeSet<i32> = BTreeSet::new();
            for &(e, l, _) in self.exit_time.keys() {
                if e == edge {
                    lane_set.insert(l);
                }
            }
            for &(e, l) in self.stop_times.keys() {
                if e == edge {
                    lane_set.insert(l);
                }
            }
            for lane in lane_set {
                if lane <= 0 {
                    continue;
                }
                let buckets = self.cycle_metrics(edge, lane, cycle, time);
                if !buckets.is_empty() {
                    analytics.lanes.insert((edge, lane), buckets);
                }
            }
        }
        analytics
    }

    /// 周期-延误指数桶：`i = 0, cycle, 2·cycle, … < time`；桶 `[i, i+cycle)`（样本按完整桶区间归属，
    /// 不截断于 `time`）；返回 `(标签 "{i+cycle}s", 该车道该桶内退出车辆 delayIndex 之和)`。
    pub fn cycle_delay_index_rows(
        &self,
        edge: i32,
        lane: i32,
        cycle: i32,
        time: i32,
    ) -> Vec<(String, f64)> {
        self.cycle_metrics(edge, lane, cycle, time)
            .into_iter()
            .map(|b| (format!("{}s", b.end_time), b.delay_index))
            .collect()
    }

    /// 周期-停车次数桶：返回 `(标签 "{i+cycle}s", 该车道该桶内停车事件数)`；
    /// 桶列表由 `i < time` 决定，样本按完整桶区间 `[i, i+cycle)` 归属（不截断于 `time`）。
    pub fn cycle_stop_rows(
        &self,
        edge: i32,
        lane: i32,
        cycle: i32,
        time: i32,
    ) -> Vec<(String, f64)> {
        self.cycle_metrics(edge, lane, cycle, time)
            .into_iter()
            .map(|b| (format!("{}s", b.end_time), b.stop_count as f64))
            .collect()
    }

    /// `<millis>-simdelay.csv` 的全文（表头逐字 + CRLF + 桶行；值走 `java_float_text`）。
    pub fn delay_csv_text(&self, edge: i32, lane: i32, cycle: i32, time: i32) -> String {
        csv_text(
            DELAY_HEADER,
            edge,
            lane,
            &self.cycle_delay_index_rows(edge, lane, cycle, time),
        )
    }

    /// `<millis>-simStopTimes.csv` 的全文（表头逐字 + CRLF + 桶行）。
    pub fn stop_csv_text(&self, edge: i32, lane: i32, cycle: i32, time: i32) -> String {
        csv_text(
            STOP_TIMES_HEADER,
            edge,
            lane,
            &self.cycle_stop_rows(edge, lane, cycle, time),
        )
    }
}

fn csv_text(header: &str, edge: i32, lane: i32, rows: &[(String, f64)]) -> String {
    let mut out = String::new();
    out.push_str(header);
    out.push_str(CRLF);
    for (label, value) in rows {
        out.push_str(&format!(
            "{},{},{},{}{}",
            edge,
            lane,
            label,
            java_float_text(*value as f32),
            CRLF
        ));
    }
    out
}

fn mean_f32(list: &[f32]) -> f32 {
    if list.is_empty() {
        0.0
    } else {
        (list.iter().map(|x| f64::from(*x)).sum::<f64>() / list.len() as f64) as f32
    }
}

/// 运行期信号构型变化后重建静态派生表；`create_if_missing` 为真时首次观察也建表。
fn sync_static_tables(stats: &mut ResultStats, sim: &Simulator, create_if_missing: bool) -> bool {
    let signals = sim.protocol_signal_intersections();
    if stats.tables.as_ref().map(|t| t.signature) == Some(signals_fingerprint(signals)) {
        return false;
    }
    if stats.tables.is_none() && !create_if_missing {
        return false;
    }
    stats.tables = Some(StaticTables::build(sim.net(), signals));
    true
}

/// 每步观察入口：在 `ResultRecorder::record_step` 末尾调用（只读 `sim`）。
pub fn observe(stats: &mut ResultStats, sim: &Simulator) {
    sync_static_tables(stats, sim, true);
    let net = sim.net();
    let current_time = sim.current_time() as f32;
    let dt = sim.dt() as f32;
    stats.steps += 1;

    // 车辆按 id 排序遍历（确定化）。
    let mut ids: Vec<&String> = sim.vehicles().keys().collect();
    ids.sort();
    let mut next_conns: BTreeMap<String, (ConnKind, i32)> = BTreeMap::new();
    for id in &ids {
        let Some(v) = sim.protocol_vehicle(id) else {
            continue;
        };
        if let Some(c) = sim.protocol_next_conn(v) {
            next_conns.insert((*id).clone(), (c.kind, c.link_index));
        }
        let now_road = v.on_road_phase();
        let now_conn = v.conn;
        let tr = stats.tracks.entry((*id).clone()).or_insert_with(|| VehicleTrack {
            edge: v.edge,
            lane: v.lane,
            pos: v.pos,
            on_road: false,
            conn: None,
            conn_kind: None,
            conn_link: 0,
            conn_speed: 0.0,
            travel_time: 0.0,
            travel_dist: 0.0,
            current_delay: 0.0,
            delay_list: Vec::new(),
            stopped: false,
            edge_entry_time: BTreeMap::new(),
        });
        let was_on_road = tr.on_road;
        let prev_edge = tr.edge;
        let prev_lane = tr.lane;
        let prev_pos = tr.pos;
        let prev_conn = tr.conn;
        let prev_conn_kind = tr.conn_kind;
        let prev_conn_link = tr.conn_link;
        let prev_conn_speed = tr.conn_speed;

        if now_road {
            if !was_on_road {
                // 进入路段相位（首次见到 / 从连接器驶入 / 非法负里程回正）。
                if let Some(pc) = prev_conn {
                    if prev_conn_kind == Some(ConnKind::Connection) {
                        let key = (pc.from_edge, pc.from_lane, prev_conn_link);
                        if let Some(&t0) = tr.edge_entry_time.get(&pc.from_edge) {
                            let from_road_len = net
                                .roads
                                .get(&pc.from_edge)
                                .map(|r| r.length)
                                .unwrap_or(0.0);
                            let from_lane_speed = net
                                .roads
                                .get(&pc.from_edge)
                                .and_then(|r| r.lane(pc.from_lane))
                                .map(|l| l.speed)
                                .unwrap_or(0.0);
                            let length = from_road_len + pc.len;
                            let max_speed = v
                                .params
                                .max_speed
                                .min(prev_conn_speed)
                                .min(from_lane_speed);
                            if length > 0.0 && max_speed > 0.0 {
                                let exit_time = f64::from(current_time);
                                let delay_index = (f64::from(current_time)
                                    - f64::from(t0))
                                    / (length / max_speed);
                                // 原版 updateExitTime 只在预先建好的键上写入。
                                let initialized = stats
                                    .tables
                                    .as_ref()
                                    .is_some_and(|t| t.exit_keys.contains(&key));
                                if initialized {
                                    stats
                                        .exit_time
                                        .entry(key)
                                        .or_default()
                                        .insert((*id).clone(), exit_time);
                                    stats
                                        .delay_index
                                        .entry(key)
                                        .or_default()
                                        .insert((*id).clone(), delay_index);
                                }
                            }
                        }
                    }
                }
                tr.edge_entry_time.insert(v.edge, current_time);
                tr.conn = None;
                tr.conn_kind = None;
                tr.conn_link = 0;
                tr.conn_speed = 0.0;
                tr.on_road = true;
            } else if prev_edge == v.edge {
                // 本步仍在同一路段：累计通行时间/位移并刷新 currentEdgeDelay。
                let moved = (v.pos - prev_pos).max(0.0) as f32;
                tr.travel_time += dt;
                tr.travel_dist += moved;
                let lane_speed = net
                    .roads
                    .get(&v.edge)
                    .and_then(|r| r.lane(v.lane))
                    .map(|l| l.speed)
                    .unwrap_or_else(|| {
                        net.roads.get(&v.edge).map(|r| r.speed_limit).unwrap_or(0.0)
                    });
                let max_speed = v.params.max_speed.min(lane_speed) as f32;
                let delay = if max_speed > 0.0 {
                    tr.travel_time - tr.travel_dist / max_speed
                } else {
                    tr.travel_time
                };
                tr.current_delay = delay;
                // 停车判定（`UpdateVehicleLocation.java:70-79,256-265` 口径）：
                // 停驶与恢复移动都走 `halt` 的唯一实现（f32 收窄 + 严格比较）。
                // 不要在这里内联 `v.speed < 0.1`：那会在「收窄后恰为 0.1」的车速上与
                // `haltingNumber` / 排队口径分叉（本模块曾因此留下双口径）。
                if crate::halt::is_halted(v.speed) {
                    if !tr.stopped {
                        tr.stopped = true;
                        stats
                            .stop_times
                            .entry((v.edge, v.lane))
                            .or_default()
                            .push(current_time);
                    }
                } else if crate::halt::is_moving(v.speed) && tr.stopped && v.last_speed != 0.0 {
                    tr.stopped = false;
                }
            } else {
                // 未经连接器直接换边（理论上不可达；按新边重置累计量处理）。
                tr.travel_time = 0.0;
                tr.travel_dist = 0.0;
                tr.current_delay = 0.0;
                tr.edge_entry_time.insert(v.edge, current_time);
            }
            tr.edge = v.edge;
            tr.lane = v.lane;
            tr.pos = v.pos;
            tr.on_road = true;
            tr.conn = None;
            tr.conn_kind = None;
            tr.conn_link = 0;
            tr.conn_speed = 0.0;
        } else if let Some(c) = now_conn {
            if was_on_road || tr.conn.is_none() {
                let found = lookup_connector(net, &c);
                let kind = found.map(|x| x.kind);
                let link = found.map(|x| x.link_index).unwrap_or(0);
                let speed = found.map(|x| x.speed).unwrap_or(0.0);
                if was_on_road && kind == Some(ConnKind::Connection) {
                    // 离开路段进入 Connection：原版在此时把当前边延误收进 delayList 并清零。
                    tr.delay_list.push(tr.current_delay);
                    tr.travel_time = 0.0;
                    tr.travel_dist = 0.0;
                    tr.current_delay = 0.0;
                }
                tr.conn_kind = kind;
                tr.conn_link = link;
                tr.conn_speed = speed;
            }
            tr.edge = v.edge;
            tr.lane = v.lane;
            tr.pos = v.pos;
            tr.on_road = false;
            tr.conn = Some(c);
        } else {
            tr.edge = v.edge;
            tr.lane = v.lane;
            tr.pos = v.pos;
            tr.on_road = false;
            tr.conn = None;
        }
        let _ = prev_lane; // 本步仅作快照备份（lane 变化由 laneVehicleNum 在车道级汇总体现）
    }

    // 消失的车辆（到达/删除）移除跟踪。
    let present: BTreeSet<&str> = ids.iter().map(|s| s.as_str()).collect();
    stats
        .tracks
        .retain(|id, _| present.contains(id.as_str()));

    // 每步每车道延误（原始 `edgeLaneDelayTimeList`）：每条车道每步恒追加一行（无车为 0）。
    let mut edge_ids: Vec<i32> = net.roads.keys().copied().collect();
    edge_ids.sort_unstable();
    for edge in edge_ids {
        let Some(road) = net.roads.get(&edge) else {
            continue;
        };
        let mut lanes: Vec<i32> = road.lanes.iter().map(|l| l.no).collect();
        if lanes.is_empty() {
            lanes = road.lane_numbers.clone();
        }
        lanes.sort_unstable();
        lanes.dedup();
        for lane in lanes {
            let mut sum = 0.0f64;
            for tr in stats.tracks.values() {
                if tr.on_road && tr.edge == edge && tr.lane == lane && tr.pos >= 0.0 {
                    if road.length > 0.0 {
                        sum += tr.pos / road.length * f64::from(tr.current_delay);
                    }
                }
            }
            stats
                .edge_lane_delay
                .entry((edge, lane))
                .or_default()
                .push(sum as f32);
        }
    }

    // 每步每相位延误：遍历有相位表的节点（每相位恒追加一行，无车为 0）。
    let lane_nodes = lane_node_map(net);
    let mut phase_updates: Vec<((i32, i32), f32)> = Vec::new();
    if let Some(tables) = &stats.tables {
        for (&node, phases) in &tables.phases_by_node {
            let mut sums: BTreeMap<i32, f64> = phases.iter().map(|&p| (p, 0.0)).collect();
            for (id, tr) in &stats.tracks {
                if !tr.on_road || tr.pos < 0.0 {
                    continue;
                }
                if lane_nodes.get(&(tr.edge, tr.lane)).copied() != Some(node) {
                    continue;
                }
                let Some(&(kind, link)) = next_conns.get(id) else {
                    continue;
                };
                if kind != ConnKind::Connection {
                    continue;
                }
                let Some(road) = net.roads.get(&tr.edge) else {
                    continue;
                };
                if road.length <= 0.0 {
                    continue;
                }
                let contrib = tr.pos / road.length * f64::from(tr.current_delay);
                for &phase in phases {
                    if tables
                        .phase_lights
                        .get(&(node, phase))
                        .and_then(|m| m.get(&link))
                        == Some(&Light::Green)
                    {
                        if let Some(slot) = sums.get_mut(&phase) {
                            *slot += contrib;
                        }
                    }
                }
            }
            for (phase, sum) in sums {
                phase_updates.push(((node, phase), sum as f32));
            }
        }
    }
    for (key, sample) in phase_updates {
        stats.phase_delay.entry(key).or_default().push(sample);
    }
}

fn lookup_connector<'a>(net: &'a Network, c: &Conn) -> Option<&'a Connector> {
    let same = |x: &&Connector| {
        x.from_edge == c.from_edge
            && x.from_lane == c.from_lane
            && x.to_edge == c.to_edge
            && x.to_lane == c.to_lane
    };
    net.connectors
        .iter()
        .find(|x| same(x) && x.kind == ConnKind::Connection)
        .or_else(|| net.connectors.iter().find(same))
}

fn lane_node_map(net: &Network) -> BTreeMap<(i32, i32), i32> {
    let mut map = BTreeMap::new();
    for (&edge, road) in &net.roads {
        for lane in &road.lanes {
            map.insert((edge, lane.no), lane.node_id);
        }
    }
    map
}

fn fnv1a_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// 运行期信号构型指纹：覆盖 `StaticTables::build` 消费的全部可变量
/// （相位表/名称/状态/时长/灯色映射/周期），与地图拓扑无关。
fn signals_fingerprint(signals: &BTreeMap<i32, Intersection>) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for (&node, inter) in signals {
        hash = fnv1a_update(hash, &node.to_le_bytes());
        hash = fnv1a_update(hash, &inter.cycle_time().to_le_bytes());
        for phase in inter.phases_in_order() {
            hash = fnv1a_update(hash, &phase.no.to_le_bytes());
            hash = fnv1a_update(hash, &phase.duration.to_le_bytes());
            hash = fnv1a_update(hash, &phase.next.to_le_bytes());
            hash = fnv1a_update(hash, phase.name.as_bytes());
            hash = fnv1a_update(hash, &[0]);
            hash = fnv1a_update(hash, phase.state.as_bytes());
            hash = fnv1a_update(hash, &[0]);
            for (link, light) in inter.phase_lights(phase.no) {
                hash = fnv1a_update(hash, &link.to_le_bytes());
                hash = fnv1a_update(hash, &[light as u8]);
            }
        }
    }
    hash
}

impl StaticTables {
    fn build(net: &Network, signals: &BTreeMap<i32, Intersection>) -> Self {
        let mut t = StaticTables {
            signature: signals_fingerprint(signals),
            ..Default::default()
        };
        // exitTime/delayIndex 键：节点在信号表内且为 Connection 的连接器。
        for c in &net.connectors {
            if c.kind == ConnKind::Connection && signals.contains_key(&c.node_id) {
                t.exit_keys.insert((c.from_edge, c.from_lane, c.link_index));
            }
        }
        for (&node, inter) in signals {
            if !inter.has_phases() {
                continue;
            }
            let mut phases = Vec::new();
            let cycle = inter.cycle_time();
            for phase in inter.phases_in_order() {
                phases.push(phase.no);
                t.phase_meta
                    .insert((node, phase.no), (phase.name.clone(), phase.duration));
                let lights: BTreeMap<i32, Light> = inter.phase_lights(phase.no).collect();
                // 相位通行能力（原版 `calculateIntersectionPhaseCapacity`）。
                let mut cap_sum = 0.0f64;
                let mut seen_lanes: BTreeSet<(i32, i32)> = BTreeSet::new();
                for (&link, &light) in &lights {
                    if light != Light::Green {
                        continue;
                    }
                    for c in &net.connectors {
                        if c.kind != ConnKind::Connection
                            || c.node_id != node
                            || c.link_index != link
                        {
                            continue;
                        }
                        let lane_key = (c.from_edge, c.from_lane);
                        if !seen_lanes.insert(lane_key) {
                            continue;
                        }
                        cap_sum += f64::from(SATURATION_FLOW)
                            * f64::from(lane_utilization_factor(net, lane_key.0, lane_key.1));
                    }
                }
                let capacity = if cycle > 0 {
                    (cap_sum * f64::from(phase.duration) / f64::from(cycle)) as f32
                } else {
                    0.0
                };
                t.phase_capacity.insert((node, phase.no), capacity);
                t.phase_lights.insert((node, phase.no), lights);
            }
            t.phases_by_node.insert(node, phases);
        }
        // 路段 → 周期：由该路段出发的 Connection 连接器所属信号路口的 cycle_time。
        for &edge in net.roads.keys() {
            let mut cycle = 0;
            let mut seen_nodes = BTreeSet::new();
            for c in &net.connectors {
                if c.from_edge == edge && c.kind == ConnKind::Connection {
                    if let Some(inter) = signals.get(&c.node_id) {
                        if inter.has_phases() && seen_nodes.insert(c.node_id) {
                            cycle += inter.cycle_time();
                        }
                    }
                }
            }
            if cycle > 0 {
                t.signal_cycle.insert(edge, cycle);
            }
        }
        t
    }
}

/// 车道利用系数（逐字复刻 `VehicleStatistics.calculateLaneUtilizationFactor:307-335`）。
fn lane_utilization_factor(net: &Network, edge: i32, lane: i32) -> f32 {
    let to: Vec<&Connector> = net
        .connectors
        .iter()
        .filter(|c| c.from_edge == edge && c.from_lane == lane)
        .collect();
    if to.is_empty() || to[0].kind != ConnKind::Connection {
        return 1.0;
    }
    let mut from: Vec<&Connector> = net
        .connectors
        .iter()
        .filter(|c| c.to_edge == edge && c.to_lane == lane)
        .collect();
    if from.is_empty() || from.len() == 1 || from[0].kind == ConnKind::Connection {
        return 1.0;
    }
    let mut length = net.roads.get(&edge).map(|r| r.length).unwrap_or(0.0);
    while from.len() == 1 && from[0].kind != ConnKind::Connection {
        let c = from[0];
        let last_edge = c.from_edge;
        let last_lane = c.from_lane;
        let to_last: Vec<&Connector> = net
            .connectors
            .iter()
            .filter(|x| x.from_edge == last_edge && x.from_lane == last_lane)
            .collect();
        if to_last.len() == 1 {
            from = net
                .connectors
                .iter()
                .filter(|x| x.to_edge == last_edge && x.to_lane == last_lane)
                .collect();
            length += net.roads.get(&last_edge).map(|r| r.length).unwrap_or(0.0)
                + to_last[0].length;
            continue;
        }
        let lane_number = to_last.len() as f64;
        let base_factor = if length >= 150.0 {
            0.98
        } else if length >= 80.0 {
            0.85 + (length - 80.0) / 70.0 * 0.13
        } else if length >= 30.0 {
            0.7 + (length - 30.0) / 50.0 * 0.15000000000000002
        } else {
            0.5 + length / 30.0 * 0.2
        };
        let lane_adjust = (1.0 - (lane_number - 2.0) * 0.05).max(0.5);
        let factor = (base_factor * lane_adjust).clamp(0.5, 1.0);
        return factor as f32;
    }
    1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::{LaneInfo, Node, Road, SignalPhase, VehicleType};
    use crate::sim::{Landing, VehicleParams};

    fn lane(no: i32, node_id: i32) -> LaneInfo {
        LaneInfo {
            no,
            width: 3.5,
            speed: 30.0,
            acceleration: false,
            solid_left: Vec::new(),
            solid_right: Vec::new(),
            node_id,
        }
    }

    fn road(edge: i32, length: f64, lanes: Vec<LaneInfo>) -> Road {
        Road {
            edge,
            length,
            lane_num: lanes.len(),
            width: 3.5 * lanes.len() as f64,
            points: vec![(0.0, 0.0), (length, 0.0)],
            lane_widths: lanes.iter().map(|l| l.width).collect(),
            lane_numbers: lanes.iter().map(|l| l.no).collect(),
            lanes,
            speed_limit: 30.0,
            name: String::new(),
        }
    }

    fn signal_net() -> Network {
        let mut net = Network::default();
        net.roads.insert(1, road(1, 100.0, vec![lane(1, 7)]));
        net.roads.insert(2, road(2, 100.0, vec![lane(1, 0)]));
        net.edge_order = vec![1, 2];
        net.nodes.insert(7, Node { num: 7, tl: 1, node_type: "signal".into() });
        net.signal_phases = vec![
            SignalPhase {
                node_id: 7,
                phase_no: 1,
                phase_name: "东西直行".into(),
                phase_state: "G".into(),
                next_phase: 2,
                duration: 30,
                offset: 0,
            },
            SignalPhase {
                node_id: 7,
                phase_no: 2,
                phase_name: "东西黄灯".into(),
                phase_state: "y".into(),
                next_phase: 3,
                duration: 3,
                offset: 0,
            },
            SignalPhase {
                node_id: 7,
                phase_no: 3,
                phase_name: "全红".into(),
                phase_state: "r".into(),
                next_phase: 4,
                duration: 3,
                offset: 0,
            },
            SignalPhase {
                node_id: 7,
                phase_no: 4,
                phase_name: "短相位".into(),
                phase_state: "r".into(),
                next_phase: 1,
                duration: 5,
                offset: 0,
            },
        ];
        net.connectors = vec![Connector {
            from_edge: 1,
            from_lane: 1,
            to_edge: 2,
            to_lane: 1,
            node_id: 7,
            speed: 10.0,
            length: 10.0,
            link_index: 1,
            kind: ConnKind::Connection,
        }];
        net
    }

    fn params(max_speed: f64) -> VehicleParams {
        let mut p = VehicleParams::from_type(&VehicleType::default());
        p.max_speed = max_speed;
        p
    }

    #[test]
    fn phase_capacity_matches_saturation_flow_and_chart_filter() {
        let net = signal_net();
        let sim = Simulator::new(net, 0.1);
        let mut stats = ResultStats::default();
        observe(&mut stats, &sim);
        let rows = stats.phase_capacity_rows();
        // 周期 = 30 + 3 + 3 + 5 = 41 s；相位 1 绿 linkIndex 1，只有 (1,1) 一条车道（利用系数 1）。
        let p1 = rows.iter().find(|r| r.node == 7 && r.phase == 1).unwrap();
        assert_eq!(p1.name, "东西直行");
        assert_eq!(p1.duration, 30);
        let want = (1600.0 * 30.0 / 41.0) as f32;
        assert!((p1.capacity - want).abs() < 0.01, "相位1 通行能力 {}/{}", p1.capacity, want);
        assert!(p1.chart_visible, "duration != 3 必须进图");
        let p2 = rows.iter().find(|r| r.phase == 2).unwrap();
        assert_eq!(p2.capacity, 0.0, "黄灯相位没有绿灯连接");
        assert!(p2.chart_visible, "黄灯相位按原版必须进图");
        let p3 = rows.iter().find(|r| r.phase == 3).unwrap();
        assert!(!p3.chart_visible, "非黄灯且 duration==3 必须被图筛选剔除");
        let p4 = rows.iter().find(|r| r.phase == 4).unwrap();
        assert!(p4.chart_visible, "duration!=3 进图");
        assert_eq!(stats.signal_cycle(1), Some(41));
        assert_eq!(stats.signal_cycle(2), None);
    }

    #[test]
    fn lane_utilization_factor_replicates_unreachable_chain_source_fact() {
        // 源码事实（`VehicleStatistics.java:313`）：`fromConnections.size() == 1` 直接 return 1.0，
        // 而 `:317` 的 `while (fromConnections.size() == 1 && 非 Connection)` 只有从 size==1 才能进入
        // ⇒ 合流链分支在 Java 里**不可达**，系数恒 1.0。本实现保留逐字分支，测试锁住该返回。
        let mut net = Network::default();
        net.roads.insert(1, road(1, 50.0, vec![lane(1, 0)]));
        net.roads
            .insert(2, road(2, 100.0, vec![lane(1, 7), lane(2, 0), lane(3, 0)]));
        let rd = |to_lane: i32| Connector {
            from_edge: 1,
            from_lane: 1,
            to_edge: 2,
            to_lane,
            node_id: 0,
            speed: 10.0,
            length: 5.0,
            link_index: 0,
            kind: ConnKind::RdConnector,
        };
        net.connectors = vec![
            rd(1),
            rd(2),
            rd(3),
            Connector {
                from_edge: 2,
                from_lane: 1,
                to_edge: 3,
                to_lane: 1,
                node_id: 7,
                speed: 10.0,
                length: 5.0,
                link_index: 1,
                kind: ConnKind::Connection,
            },
        ];
        let factor = lane_utilization_factor(&net, 2, 1);
        assert_eq!(factor, 1.0, "size==1 提前返回 ⇒ 合流链系数不可达，恒 1.0");
    }

    #[test]
    fn stop_detection_uses_the_shared_f32_halt_predicate() {
        // 两个「收窄后恰为 0.1f32」的车速：结果统计必须与 `haltingNumber` / 排队同口径。
        let sliver_below = 0.099_999_999_9_f64; // f64 < 0.1，f32 == 0.1
        let sliver_above = 0.100_000_000_1_f64; // f64 > 0.1，f32 == 0.1
        assert_eq!(sliver_below as f32, 0.1_f32, "前提：收窄后恰为 0.1f32");
        assert_eq!(sliver_above as f32, 0.1_f32, "前提：收窄后恰为 0.1f32");
        assert!(sliver_below < 0.1_f64 && sliver_above > 0.1_f64, "前提：f64 口径分居两侧");

        let net = signal_net();
        let mut sim = Simulator::new(net, 0.1);
        sim.insert_external_vehicle("v", &params(20.0), Landing::on_road(1, 1, 10.0));
        let mut rec = crate::result::ResultRecorder::default();
        {
            let v = sim.test_vehicles_mut().get_mut("v").unwrap();
            v.speed = 2.0;
            v.last_speed = 2.0;
        }
        sim.set_test_time(1.0);
        rec.record_step(&sim);

        // 收窄后等于阈值 ⇒ 既不停驶也不算移动：不得记停车事件（内联 f64 `< 0.1` 会记）。
        {
            let v = sim.test_vehicles_mut().get_mut("v").unwrap();
            v.speed = sliver_below;
            v.last_speed = sliver_below;
        }
        sim.set_test_time(2.0);
        rec.record_step(&sim);
        assert!(
            rec.stats().stop_records().is_empty(),
            "收窄后恰为 0.1 不算停驶（结果统计须与 haltingNumber 同口径）"
        );

        // 真正停驶 ⇒ 记一次。
        {
            let v = sim.test_vehicles_mut().get_mut("v").unwrap();
            v.speed = 0.05;
            v.last_speed = 0.05;
        }
        sim.set_test_time(3.0);
        rec.record_step(&sim);
        assert_eq!(rec.stats().stop_records().len(), 1);

        // 收窄后等于阈值 ⇒ 也不算「恢复移动」：内联 f64 `> 0.1` 会错误结束停驶段，
        // 让随后真正的停车再记一次（总数变 2）。
        {
            let v = sim.test_vehicles_mut().get_mut("v").unwrap();
            v.speed = sliver_above;
            v.last_speed = sliver_above;
        }
        sim.set_test_time(4.0);
        rec.record_step(&sim);
        {
            let v = sim.test_vehicles_mut().get_mut("v").unwrap();
            v.speed = 0.05;
            v.last_speed = 0.05;
        }
        sim.set_test_time(5.0);
        rec.record_step(&sim);
        assert_eq!(
            rec.stats().stop_records().len(),
            1,
            "收窄后等于阈值不结束停驶段，后续低车速不重复记停车"
        );
    }

    #[test]
    fn stop_delay_and_exit_index_follow_step_semantics() {
        let net = signal_net();
        let mut sim = Simulator::new(net, 0.1);
        // 车从 edge1 pos 10 起步，类型最高速 20；每步手动摆位后只调 record_step 观察。
        sim.insert_external_vehicle("v", &params(20.0), Landing::on_road(1, 1, 10.0));
        let mut rec = crate::result::ResultRecorder::default();
        {
            let v = sim.test_vehicles_mut().get_mut("v").unwrap();
            v.speed = 0.0;
            v.last_speed = 0.0;
            v.route = vec![2];
        }
        sim.set_test_time(1.0);
        rec.record_step(&sim); // t=1.0：首次见到，在路段上；speed<0.1 且 same-edge? 首次不记 stop
        {
            let v = sim.test_vehicles_mut().get_mut("v").unwrap();
            v.speed = 2.0;
            v.pos = 10.2;
        }
        sim.set_test_time(2.0);
        rec.record_step(&sim); // 本步位移 0.2 m ⇒ delay = 0.1 − 0.2/20 = 0.09
        {
            let v = sim.test_vehicles_mut().get_mut("v").unwrap();
            v.speed = 0.05;
            v.pos = 10.2;
        }
        sim.set_test_time(3.0);
        rec.record_step(&sim); // 停住 ⇒ 记一次 stop
        {
            let v = sim.test_vehicles_mut().get_mut("v").unwrap();
            v.speed = 5.0;
            v.last_speed = 5.0;
            v.pos = 10.4;
        }
        sim.set_test_time(4.0);
        rec.record_step(&sim);
        // 进入连接器（Connection）
        {
            let v = sim.test_vehicles_mut().get_mut("v").unwrap();
            v.speed = 8.0;
            v.last_speed = 8.0;
            v.pos = -2.0;
            v.conn = Some(Conn {
                from_edge: 1,
                from_lane: 1,
                to_edge: 2,
                to_lane: 1,
                len: 10.0,
            });
            v.edge = 2;
            v.lane = 1;
            v.route.clear();
        }
        sim.set_test_time(5.0);
        rec.record_step(&sim);
        // 驶入下游 edge2
        {
            let v = sim.test_vehicles_mut().get_mut("v").unwrap();
            v.speed = 8.0;
            v.pos = 1.0;
            v.conn = None;
        }
        sim.set_test_time(6.0);
        rec.record_step(&sim);

        let stats = rec.stats();
        assert_eq!(stats.stop_records().len(), 1, "只应记一次停车事件");
        let stop = &stats.stop_records()[0];
        assert_eq!((stop.edge, stop.lane), (1, 1));
        assert_eq!(stop.time, 3.0);
        let exits = stats.exit_records();
        assert_eq!(exits.len(), 1);
        let ex = &exits[0];
        assert_eq!((ex.edge, ex.lane, ex.link_index), (1, 1, 1));
        assert_eq!(ex.vehicle_id, "v");
        assert_eq!(ex.exit_time, 6.0);
        // length = 100 + 10 = 110；maxSpeed = min(20, conn 10, lane 30) = 10；
        // delayIndex = (6 - 1) / (110/10) = 5/11。
        assert!((ex.delay_index - (5.0 / 11.0)).abs() < 1e-6, "delay_index={}", ex.delay_index);
        // 车道延误序列：edge1 lane1 每步都有样本；t=3 停住时 current_delay > prior。
        let delay_list = stats.edge_lane_delay().get(&(1, 1)).unwrap();
        assert_eq!(delay_list.len(), 6, "每步每车道恒追加一行");
        assert!((delay_list[2] - delay_list[1]).abs() > 0.0, "停住一步应使当前边延误变化");
        // 相位延误：相位 1 为绿，有车在 edge1（node 7）时应累计；相位 2/3/4 恒 0。
        let pd = stats.phase_delay_rows();
        let p1 = pd.iter().find(|r| r.node == 7 && r.phase == 1).unwrap();
        assert!(p1.mean_delay > 0.0, "绿灯相位应累计延误");
        let p2 = pd.iter().find(|r| r.node == 7 && r.phase == 2).unwrap();
        assert_eq!(p2.mean_delay, 0.0);
    }

    fn two_signal_net() -> Network {
        let mut net = signal_net();
        net.roads.insert(3, road(3, 100.0, vec![lane(1, 8)]));
        net.nodes.insert(8, Node { num: 8, tl: 1, node_type: "signal".into() });
        net.signal_phases.push(SignalPhase {
            node_id: 8,
            phase_no: 1,
            phase_name: "支路直行".into(),
            phase_state: "G".into(),
            next_phase: 2,
            duration: 20,
            offset: 0,
        });
        net.signal_phases.push(SignalPhase {
            node_id: 8,
            phase_no: 2,
            phase_name: "支路黄灯".into(),
            phase_state: "y".into(),
            next_phase: 1,
            duration: 3,
            offset: 0,
        });
        net.connectors.push(Connector {
            from_edge: 3,
            from_lane: 1,
            to_edge: 2,
            to_lane: 1,
            node_id: 8,
            speed: 10.0,
            length: 10.0,
            link_index: 1,
            kind: ConnKind::Connection,
        });
        net
    }

    /// 运行期改相位时长：统计立刻采用新周期（通行能力/周期桶/图表/CSV 同源），
    /// 历史样本按最新周期重新分桶（`i < time` 的完整周期桶；末桶标签可大于 `time`），原始样本不被改写。
    #[test]
    fn runtime_signal_duration_change_refreshes_capacity_cycles_and_rebuckets_history() {
        let net = signal_net();
        let mut sim = Simulator::new(net, 0.1);
        let mut stats = ResultStats::default();
        observe(&mut stats, &sim);
        assert_eq!(stats.signal_cycle(1), Some(41));

        stats.exit_time.insert(
            (1, 1, 1),
            BTreeMap::from([("a".into(), 10.0), ("b".into(), 45.0)]),
        );
        stats.delay_index.insert(
            (1, 1, 1),
            BTreeMap::from([("a".into(), 2.0), ("b".into(), 3.0)]),
        );
        stats.stop_times.insert((1, 1), vec![20.0]);

        assert!(sim.protocol_signal_apply_duration(7, 1, 40).is_ok());
        observe(&mut stats, &sim);
        assert_eq!(stats.signal_cycle(1), Some(51), "周期应为 40+3+3+5");
        let rows = stats.phase_capacity_rows();
        let p1 = rows.iter().find(|r| r.node == 7 && r.phase == 1).unwrap();
        assert_eq!(p1.duration, 40);
        let want = (1600.0 * 40.0 / 51.0) as f32;
        assert!((p1.capacity - want).abs() < 0.01, "{}", p1.capacity);

        let analytics = stats.cycle_analytics(100);
        assert_eq!(analytics.cycles.get(&1), Some(&51));
        let buckets = analytics.buckets(1, 1).unwrap();
        assert_eq!(buckets.len(), 2, "time=100 cycle=51 ⇒ [0,51) [51,102)");
        assert_eq!((buckets[0].start_time, buckets[0].end_time), (0, 51));
        assert_eq!(buckets[0].delay_index, 5.0, "历史 t=10 与 t=45 都按最新周期归桶");
        assert_eq!(buckets[0].stop_count, 1);
        assert_eq!(buckets[1].delay_index, 0.0);
        let (delay_csv, stop_csv) = analytics.csv_texts(1, 1).unwrap();
        assert_eq!(delay_csv, stats.delay_csv_text(1, 1, 51, 100));
        assert_eq!(stop_csv, stats.stop_csv_text(1, 1, 51, 100));
        assert_eq!(
            delay_csv,
            "路段编号,车道编号,时间(s),延迟指数\r\n1,1,51s,5.0\r\n1,1,102s,0.0\r\n"
        );
        assert_eq!(
            stop_csv,
            "路段编号,车道编号,时间(s),停车次数\r\n1,1,51s,1.0\r\n1,1,102s,0.0\r\n"
        );
    }

    /// 刷新契约：首次观察前不建表、指纹未变不重建、指纹变化后只重建派生表且不记账/不推进步数。
    #[test]
    fn refresh_static_tables_requires_existing_table_and_does_not_record() {
        let net = signal_net();
        let mut sim = Simulator::new(net, 0.1);
        let mut rec = crate::result::ResultRecorder::default();
        assert!(!rec.refresh_static_tables(&sim), "首次观察前不建表");
        assert!(rec.stats().phase_capacity_rows().is_empty());
        assert_eq!(rec.stats().steps(), 0);

        rec.record_step(&sim);
        let rows_before = (rec.trajectory_row_count(), rec.queue_row_count());
        let steps_before = rec.stats().steps();
        assert_eq!(steps_before, 1);
        assert_eq!(rec.stats().signal_cycle(1), Some(41));
        assert!(!rec.refresh_static_tables(&sim), "指纹未变不重建");

        assert!(sim.protocol_signal_apply_duration(7, 1, 40).is_ok());
        assert!(rec.refresh_static_tables(&sim), "信号指纹变化后重建");
        assert_eq!(rec.stats().signal_cycle(1), Some(51));
        let p1 = rec
            .stats()
            .phase_capacity_rows()
            .into_iter()
            .find(|r| r.node == 7 && r.phase == 1)
            .expect("相位 1 行");
        assert_eq!(p1.duration, 40);
        assert_eq!(rec.stats().steps(), steps_before, "刷新不推进观察步数");
        assert_eq!(
            (rec.trajectory_row_count(), rec.queue_row_count()),
            rows_before,
            "刷新不追加轨迹/队列样本"
        );
    }

    /// 运行期改相位灯色：该路口相位延误归属与通行能力立刻刷新；
    /// 未变路口保持原值；新样本按新灯色归属，旧样本不改写。
    #[test]
    fn runtime_signal_state_change_refreshes_light_attribution_and_keeps_other_node() {
        let net = two_signal_net();
        let mut sim = Simulator::new(net, 0.1);
        sim.insert_external_vehicle("a", &params(20.0), Landing::on_road(1, 1, 10.0));
        sim.insert_external_vehicle("b", &params(20.0), Landing::on_road(3, 1, 10.0));
        for id in ["a", "b"] {
            let v = sim.test_vehicles_mut().get_mut(id).unwrap();
            v.speed = 0.0;
            v.last_speed = 0.0;
            v.route = vec![2];
        }
        let mut rec = crate::result::ResultRecorder::default();
        for time in [1.0, 1.1] {
            sim.set_test_time(time);
            rec.record_step(&sim);
        }
        let before_other = rec
            .stats()
            .phase_capacity_rows()
            .into_iter()
            .find(|r| r.node == 8 && r.phase == 1)
            .unwrap();
        assert!(rec
            .stats()
            .phase_delay_rows()
            .iter()
            .any(|r| r.node == 7 && r.phase == 1 && r.mean_delay > 0.0));
        assert!(rec
            .stats()
            .phase_delay_rows()
            .iter()
            .any(|r| r.node == 8 && r.phase == 1 && r.mean_delay > 0.0));

        assert!(sim.protocol_signal_apply_state(7, 1, "R").is_ok());
        sim.set_test_time(1.2);
        rec.record_step(&sim);
        let rows = rec.stats().phase_capacity_rows();
        let p1 = rows.iter().find(|r| r.node == 7 && r.phase == 1).unwrap();
        assert_eq!(p1.capacity, 0.0, "红灯相位通行能力必须随运行期状态刷新");
        assert_eq!(
            rows.iter().find(|r| r.node == 8 && r.phase == 1).unwrap(),
            &before_other,
            "未变路口保持原值"
        );
        let node7 = rec.stats().phase_delay_samples().get(&(7, 1)).unwrap();
        assert_eq!(node7.len(), 3);
        assert_eq!(node7[2], 0.0, "灯色变更后新样本不得再归入红灯相位");
        let node8 = rec.stats().phase_delay_samples().get(&(8, 1)).unwrap();
        assert_eq!(node8.len(), 3);
        assert!(node8[2] > 0.0, "未变路口仍按绿灯累计");
    }

    #[test]
    fn cycle_bounds_are_the_single_bucket_boundary_rule() {
        let bounds: Vec<(i32, i32)> = CycleAnalytics::cycle_bounds(10, 25).collect();
        assert_eq!(
            bounds,
            vec![(0, 10), (10, 20), (20, 30)],
            "time=25 cycle=10 ⇒ 末桶完整且越过 time（与既有图表/CSV 口径一致）"
        );
        assert_eq!(CycleAnalytics::cycle_bounds(10, 20).count(), 2);
        assert_eq!(CycleAnalytics::cycle_bounds(0, 25).count(), 0);
        assert_eq!(CycleAnalytics::cycle_bounds(10, 0).count(), 0);
        // 构造输入边界：i32::MAX 周期不再让桶数计算溢出（旧实现在此量级 panic/回绕）。
        assert_eq!(
            CycleAnalytics::cycle_bounds(i32::MAX, 2).collect::<Vec<_>>(),
            vec![(0, i32::MAX)],
            "最大周期 + 极小 time 只产生一个完整桶"
        );
    }

    #[test]
    fn cycle_buckets_and_csv_texts_match_source_format() {
        let mut stats = ResultStats::default();
        stats
            .exit_time
            .insert((1, 2, 3), BTreeMap::from([("a".into(), 4.0), ("b".into(), 10.0)]));
        stats
            .delay_index
            .insert((1, 2, 3), BTreeMap::from([("a".into(), 1.5), ("b".into(), 2.25)]));
        stats.stop_times.insert((1, 2), vec![4.0, 10.0, 10.5]);
        stats.tables = Some(StaticTables {
            signal_cycle: BTreeMap::from([(1, 10)]),
            ..Default::default()
        });
        let rows = stats.cycle_delay_index_rows(1, 2, 10, 25);
        assert_eq!(rows.len(), 3, "time=25 cycle=10 ⇒ 桶 [0,10) [10,20) [20,30)");
        assert_eq!(rows[0], ("10s".into(), 1.5));
        assert_eq!(rows[1], ("20s".into(), 2.25));
        assert_eq!(rows[2], ("30s".into(), 0.0));
        let stops = stats.cycle_stop_rows(1, 2, 10, 25);
        assert_eq!(stops[0], ("10s".into(), 1.0));
        assert_eq!(stops[1], ("20s".into(), 2.0));
        assert_eq!(
            stats.delay_csv_text(1, 2, 10, 25),
            "路段编号,车道编号,时间(s),延迟指数\r\n1,2,10s,1.5\r\n1,2,20s,2.25\r\n1,2,30s,0.0\r\n"
        );
        assert_eq!(
            stats.stop_csv_text(1, 2, 10, 25),
            "路段编号,车道编号,时间(s),停车次数\r\n1,2,10s,1.0\r\n1,2,20s,2.0\r\n1,2,30s,0.0\r\n"
        );
        assert_eq!(
            stats.delay_csv_text(1, 2, 0, 25),
            "路段编号,车道编号,时间(s),延迟指数\r\n"
        );
        assert!(stats.cycle_stop_rows(1, 2, 10, 0).is_empty());

        // 新快照接口与旧显式接口必须逐项一致（唯一分桶/CSV 实现的双面绑定）。
        let analytics = stats.cycle_analytics(25);
        let buckets = analytics.buckets(1, 2).expect("有信号周期应有桶");
        assert_eq!(
            buckets,
            vec![
                CycleBucket { start_time: 0, end_time: 10, delay_index: 1.5, stop_count: 1 },
                CycleBucket { start_time: 10, end_time: 20, delay_index: 2.25, stop_count: 2 },
                CycleBucket { start_time: 20, end_time: 30, delay_index: 0.0, stop_count: 0 },
            ]
        );
        let (delay_csv, stop_csv) = analytics.csv_texts(1, 2).expect("应生成两份 CSV");
        assert_eq!(delay_csv, stats.delay_csv_text(1, 2, 10, 25));
        assert_eq!(stop_csv, stats.stop_csv_text(1, 2, 10, 25));
        // 无记录车道补零桶；非法选择 / 无信号周期 / 零时段均无桶。
        let zero = analytics.buckets(1, 99).expect("无记录车道补零桶");
        assert_eq!(zero.len(), 3);
        assert!(zero.iter().all(|b| b.delay_index == 0.0 && b.stop_count == 0));
        assert!(analytics.csv_texts(1, 0).is_none());
        assert!(analytics.csv_texts(9, 2).is_none());
        assert!(stats.cycle_analytics(0).buckets(1, 2).is_none());
        // f32 写出舍入：0.1 + 0.2 必须落成 f32 值而不是 f64 值。
        let mut rounded = ResultStats {
            tables: Some(StaticTables {
                signal_cycle: BTreeMap::from([(5, 10)]),
                ..Default::default()
            }),
            ..Default::default()
        };
        rounded.exit_time.insert(
            (5, 1, 1),
            BTreeMap::from([("a".into(), 1.0), ("b".into(), 2.0)]),
        );
        rounded.delay_index.insert(
            (5, 1, 1),
            BTreeMap::from([("a".into(), 0.1), ("b".into(), 0.2)]),
        );
        let rounded_buckets = rounded.cycle_analytics(25).buckets(5, 1).unwrap();
        assert_eq!(rounded_buckets[0].delay_index, f64::from((0.1f64 + 0.2f64) as f32));
    }

    /// 周期末桶边界（原版 `SimResultUtilsV3.java:737-751,802-814`）：`i < time` 决定桶列表，
    /// 末桶是完整周期 `[i, i+cycle)`（标签 `{i+cycle}s` 可大于 `time`）；样本按完整桶区间
    /// `[start, end)` 归属、**不截断于 `time`**（`time=25` 时 `25.0`/`25.5`/`29.9` 进末桶 `[20,30)`，
    /// `30.0` 被排除）。
    #[test]
    fn cycle_last_bucket_is_complete_and_samples_use_full_bucket_range() {
        let mut stats = ResultStats::default();
        stats.tables = Some(StaticTables {
            signal_cycle: BTreeMap::from([(1, 10)]),
            ..Default::default()
        });
        stats.exit_time.insert(
            (1, 1, 1),
            BTreeMap::from([
                ("t19_9".into(), 19.9),
                ("t24_9".into(), 24.9),
                ("t25_0".into(), 25.0),
                ("t29_9".into(), 29.9),
                ("t30_0".into(), 30.0),
            ]),
        );
        stats.delay_index.insert(
            (1, 1, 1),
            BTreeMap::from([
                ("t19_9".into(), 1.0),
                ("t24_9".into(), 2.0),
                ("t25_0".into(), 4.0),
                ("t29_9".into(), 8.0),
                ("t30_0".into(), 16.0),
            ]),
        );
        stats.stop_times.insert((1, 1), vec![19.9, 24.9, 25.0, 29.9]);

        let analytics = stats.cycle_analytics(25);
        let buckets = analytics.buckets(1, 1).expect("有周期");
        assert_eq!(
            buckets
                .iter()
                .map(|b| (b.start_time, b.end_time))
                .collect::<Vec<_>>(),
            vec![(0, 10), (10, 20), (20, 30)],
            "time=25 决定 3 个桶；末桶是完整周期 [20,30)，不由 time 截断"
        );
        assert_eq!(buckets[1].delay_index, 1.0, "[10,20) 只含 19.9");
        assert_eq!(
            buckets[2].delay_index, 14.0,
            "[20,30) 含 24.9/25.0/29.9（25.0 不截断、30.0 不含）"
        );
        assert_eq!(buckets[2].stop_count, 3);
        let (delay_csv, _stop_csv) = analytics.csv_texts(1, 1).expect("有周期");
        assert!(
            delay_csv.ends_with("1,1,30s,14.0\r\n"),
            "末桶标签必须为 30s：{delay_csv}"
        );
        assert_eq!(
            stats.cycle_delay_index_rows(1, 1, 10, 25),
            vec![
                ("10s".to_string(), 0.0),
                ("20s".to_string(), 1.0),
                ("30s".to_string(), 14.0)
            ]
        );

        // 另一侧边界：time=30 仍只到 [20,30)（30.0 不入任何桶）；time=31 才新增 [30,40) 收入 30.0。
        let at_30 = stats.cycle_analytics(30).buckets(1, 1).expect("有周期");
        assert_eq!(at_30.len(), 3, "i=30 不满足 i < time(30)");
        assert_eq!(at_30[2].delay_index, 14.0, "样本恰在 time=30 时仍被末桶排除");
        let at_31 = stats.cycle_analytics(31).buckets(1, 1).expect("有周期");
        assert_eq!(at_31.len(), 4);
        assert_eq!(
            (at_31[3].start_time, at_31[3].end_time),
            (30, 40),
            "time=31 追加完整桶 [30,40)"
        );
        assert_eq!(at_31[3].delay_index, 16.0, "30.0 样本进入 [30,40)");
    }

    #[test]
    fn clear_empties_every_stat_table() {
        let mut stats = ResultStats::default();
        stats.stop_times.insert((1, 1), vec![1.0]);
        stats.exit_time.insert((1, 1, 1), BTreeMap::from([("v".into(), 2.0)]));
        stats.steps = 3;
        assert!(stats.has_data());
        stats.clear();
        assert!(!stats.has_data());
        assert!(stats.stop_records().is_empty());
        assert!(stats.exit_records().is_empty());
        assert!(stats.phase_delay_rows().is_empty());
    }

    #[test]
    fn recorder_clear_resets_stats_and_step_records_them() {
        let net = signal_net();
        let mut sim = Simulator::new(net, 0.1);
        sim.insert_external_vehicle("v", &params(20.0), Landing::on_road(1, 1, 10.0));
        let mut rec = crate::result::ResultRecorder::default();
        rec.record_step(&sim);
        assert_eq!(rec.stats().steps(), 1);
        assert!(rec.stats().has_data());
        rec.clear();
        assert!(!rec.stats().has_data());
        rec.record_step(&sim);
        assert_eq!(rec.stats().steps(), 1);
    }
}