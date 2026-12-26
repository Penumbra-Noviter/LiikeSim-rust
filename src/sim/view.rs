//! 视图快照投影（只读）：把内核状态投影成**与 UI 无关、可序列化**的 DTO。
//!
//! 目的：让 GUI（独立进程，`Penumbra-Noviter/LiikeSim-rust` 已取消「不做 GUI」的定位）
//! 不必自己重算几何、不必读内核私有字段，只需消费一层稳定的数据契约。调研依据与
//! 接口取舍见 `research/view-snapshot-interface-2026-12.md`（外部生态对标：CARLA
//! `WorldSnapshot`、SUMO TraCI 订阅式每步整帧）。
//!
//! # 为什么是 `sim` 的后代模块
//!
//! 投影要读的是「加载后不变的静态构型」，其中一部分只存在于内核私有字段里
//! （`signals` / `detector` / `obstacles` / `people` / `lanes`）。作为 `sim` 的**后代模块**
//! （与 `vsl` / `observer` / `protocol` 同构），本模块可直接读父模块私有字段，而**不必**
//! 把 `Simulator` 的字段扩成 `pub`（25 个字段已全部收私）。
//! 反过来说：本模块不得成为「再开一条直读字段的通道」——除本文件与 `sim` 本体，
//! 外部仍只能经 `Simulator` 的方法读状态。
//!
//! # 只读契约（**G1 结构性护栏**）
//!
//! 全部构建函数取 `&self`（或 `&Network`），**不调 RNG、不写任何状态、不触发 `step()`**。
//! 默认路径（`traj_diag` / `proto_smoke` / 语料）从不调用本模块 ⇒ 轨迹逐字节不变，
//! 由 `tools/gate.py --full` 的 `g1` 段做物理判据（不是「差不多」）。
//! 「抓帧不改变仿真」另有**行为证据**：`src/sim/view.rs` 的
//! `view_frame_is_read_only_against_a_parallel_simulator`（同 seed 双 `Simulator`，
//! 一方每步抓帧、一方不抓，100 步后逐字段全等）。
//!
//! # 两种消费姿势，同一份 DTO
//!
//! - **同进程**：直接读结构体（本模块的 DTO 全部 `pub` 字段，无访问器开销）。
//! - **跨进程 / Web**：`serde_json` 序列化同一份结构（`serde` / `serde_json` 已是现有依赖，
//!   本模块**零新增 Cargo 依赖**）。
//!
//! **不把 JSON 当内部唯一表示**：原型实测默认路网一帧紧凑 JSON 约 8.9 KB（53–59 辆车），
//! 10 Hz 约 89 KB/s —— 同进程消费没有理由付这份编解码开销。
//!
//! # 时钟由消费者驱动
//!
//! 本模块**不持有**帧计数器：`view_frame(&self, seq: u64)` 的 `seq` 由调用方自增。
//! 理由与 `CONSENSUS.md` 一致 —— 内核不该为「观察者节拍」新增状态（那会让 `reset()`
//! 多一个必须记得清理的字段，而 `reset()` 的历史教训正是「靠人肉登记清理项会漏」）。

use serde::{Deserialize, Serialize};

use super::Conn;
use crate::geom::{connector_curve, lane_centerline, lane_edge_polyline, LaneSide};
use crate::network::{ConnKind, Network};

/// 视图 DTO 的 **schema 版本**。
///
/// 消费者拿到的每一份 `StaticView` / `FrameView` 都带这个数字。**不兼容的字段增删
/// 必须抬版本号**（消费者按它拒绝不认识的帧，而不是静默按旧语义解释新字段 ——
/// `deny_unknown_fields` 只在「新消费者读旧帧」方向有效，反向靠本字段）。
///
/// 语义：同一个数字 = 同一份字段集合与语义；数字变大 = 消费者必须升级。
///
/// 历史：`1` = 初版；`2` = ADR-13 —— `VehicleFrame` 删除派生布尔
/// `on_connector`、改为结构化身份 `conn: Option<ConnRef>`（字段集不兼容变更）；
/// `3` = ADR-15 —— `SignalStateView` 补运行期相位时钟字段
/// `phase_duration` / `next_phase` / `cycle_time`（字段集不兼容变更）；
/// `4` = ADR-16 —— `FrameView` 补 `nmv: Vec<NmvView>`（字段集不兼容变更）；
/// `5` = ADR-17 —— `DetectorView` 补当前秒 `vehicle_num` / `average_speed`（字段集不兼容变更）；
/// `6` = ADR-18 —— `NodeView` 补 `position: Option<[f64; 2]>`（字段集不兼容变更）；
/// `7` = ADR-33 —— `RsuView` 补 `position: Option<[f64; 2]>`（RSU 精确坐标）。
pub const VIEW_SCHEMA_VERSION: u32 = 7;

/// 反序列化侧拒绝不认识的 schema 版本（挂在两个顶层 DTO 的 `schema_version` 上）。
///
/// 序列化契约要求「版本不符**或**出现未知字段 ⇒ 报错」。`deny_unknown_fields` 只兑现了
/// 后半条，前半条必须由本函数兑现：`deny_unknown_fields` 挡「多字段」、serde 的类型检查挡
/// 「少字段」，**两者都挡不住「字段集合不变但语义变了」**（例如 `pos` 的口径改了）——
/// 那种升级只能靠版本号，而版本号若不校验，消费者就会静默按旧语义解释新帧。
fn expect_view_schema_version<'de, D>(de: D) -> Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error as _;
    let v = u32::deserialize(de)?;
    if v != VIEW_SCHEMA_VERSION {
        return Err(D::Error::custom(format!(
            "不支持的视图 schema 版本 {v}（本实现只认 {VIEW_SCHEMA_VERSION}）"
        )));
    }
    Ok(v)
}

// ---------------------------------------------------------------------------
// 路网骨架
// ---------------------------------------------------------------------------

/// 路网外包框（米，世界坐标）。
///
/// 取自**全部车道左右边界顶点**（并显式含中心线）的极值 —— 不是路段折线顶点：
/// 横向偏移可能把最外侧车道推到路段中心线之外，按折线算会裁掉最外侧车道的一部分。
/// 同理也**不能只收中心线**：3 车道 × 3.5 m 时中心线 `y ∈ {-3.5, 0, 3.5}` 而边界达
/// `±5.25`，只框中心线会让最外侧车道的**外边界**越框 1.75 m。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bounds {
    /// 最小 x。
    pub min_x: f64,
    /// 最小 y。
    pub min_y: f64,
    /// 最大 x。
    pub max_x: f64,
    /// 最大 y。
    pub max_y: f64,
}

/// 一条车道的静态几何与属性。
///
/// 三组折线的语义必须分清（画错了车会「贴边」或「穿墙」）：
/// - `centerline`：车道**中心**折线的顶点序列（`pointsMid` 口径，与内核
///   `connector_endpoint_len` 取端点的方式同源）；
/// - `left_edge` / `right_edge`：中心线沿各顶点法向偏移**半宽**得到的边界折线。
///
/// 顶点口径（不是按里程插值）是刻意的：`connector_endpoint_len` 取连接器端点用的就是
/// 顶点，投影若改用插值点，连接器与车道的接缝处会有亚毫米级错位。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaneView {
    /// 车道号（1 = 最左，号增则右移）。
    pub no: i32,
    /// 车道宽（米）。
    pub width: f64,
    /// 车道自由流限速（m/s，XML `<lane speed>`；**不含**运行期覆盖值 ——
    /// 覆盖值在 `FrameView.lane_overlays`）。
    pub speed: f64,
    /// 是否加速车道（`acceleration="true"`；LC2013 会强制换出，也是 VSL 控制区的判据）。
    pub acceleration: bool,
    /// 所属信控节点编号（`0` = 无节点）。
    pub node_id: i32,
    /// 车道中心折线顶点序列。
    pub centerline: Vec<[f64; 2]>,
    /// 左边界折线顶点序列（车道号减小侧）。
    pub left_edge: Vec<[f64; 2]>,
    /// 右边界折线顶点序列（车道号增大侧）。
    pub right_edge: Vec<[f64; 2]>,
    /// 左侧实线禁换区间 `[start, end)`（米，沿车道里程）。
    pub solid_left: Vec<(f64, f64)>,
    /// 右侧实线禁换区间 `[start, end)`（米）。
    pub solid_right: Vec<(f64, f64)>,
}

/// 一条路段的静态视图。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoadView {
    /// 路段编号（XML `edge`）。
    pub edge: i32,
    /// 路线名（XML `<route name="...">`；缺属性 ⇒ 空串）。
    pub name: String,
    /// 路段几何长（米）。**注意**：这是几何折线长，不是 XML 的 `length` 属性
    /// （两者已同口径，但取几何值仍是本实现的唯一来源）。
    pub length: f64,
    /// 路段总宽（米）。
    pub width: f64,
    /// 自由流速度（m/s，从车道 speed 取）。
    pub speed_limit: f64,
    /// 各车道，按 `no` 升序。
    pub lanes: Vec<LaneView>,
}

/// 一条连接器的静态视图。
///
/// **非退化时**（`geom::connector_curve` 返回 `Some`）`path` 的端点与内核**逐位一致**：
/// `path[0] == lane_point_at(from, from.length)`、`path[last] == lane_point_at(to, 0.0)`
/// （`connector_curve` 与 `connector_endpoint_len` 共用同一套端点算术）。消费者据此在连接器相位
/// （车辆 [`VehicleFrame::conn`] 为 `Some`，其 `pos ∈ [-length, 0.0]`）插值时，接缝处不会跳变。
///
/// **退化时**（`connector_curve` 返回 `None`：零长弦使 `seg_normal` 返回 `None`——与
/// `geom::connector_endpoint_len` 共用的退化判据——、引用的边/车道不存在、几何不足两顶点、
/// 坐标非有限）：整条连接器**不带折线** —— `path` 为空、`control` 为 `None`（投影侧
/// `connector_curve(..).unwrap_or_default()`，不是画一条假直线），其余字段（编号/节点/限速/
/// 长度/灯位/类别）照常带出。此时上面的端点等式**不成立**（没有 `path[0]`）——
/// 消费 `path` 前须先判 `path.is_empty()`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectorView {
    /// 上游路段编号。
    pub from_edge: i32,
    /// 上游车道号。
    pub from_lane: i32,
    /// 下游路段编号。
    pub to_edge: i32,
    /// 下游车道号。
    pub to_lane: i32,
    /// 所属信控节点编号（`0` = 无）。
    pub node_id: i32,
    /// 连接器限速（m/s）。
    pub speed: f64,
    /// 连接器长度（米；原版运行时现算，口径见 `geom::connector_endpoint_len`）。
    pub length: f64,
    /// 信号灯位号（XML `linkIndex`，1 基；`0` = 无灯位）。
    pub link_index: i32,
    /// 连接器类别：`"connection"`（交叉口内部，参与信号判定）或
    /// `"rdConnector"`（路段间衔接，**不参与**信号判定）。
    ///
    /// 用字符串而非枚举：DTO 要能被不依赖本 crate 的消费者反序列化。
    pub kind: String,
    /// 显示折线：`< 10°` 为两个端点（直线），其余为二次 Bezier 的 11 个采样点。
    /// **退化时为空表**（见结构体文档的「退化时」）。
    pub path: Vec<[f64; 2]>,
    /// 二次 Bezier 控制点；`< 10°` 的直线连接器为 `None`；退化时（`path` 为空）同样为 `None`。
    pub control: Option<[f64; 2]>,
}

/// 一个路网节点（交叉口）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeView {
    /// 节点编号。
    pub num: i32,
    /// 信号节点号（`0` = 非信控）。
    pub tl: i32,
    /// 节点类型（XML `nodeType` 原样）。
    pub node_type: String,
    /// 节点位置（世界坐标 x/y，米）；按原版 `NodeUI.showNo` 口径由相邻路段端点平均得到。
    ///
    /// 口径（ADR-18）：`ConnKind::RdConnector` 的 `from_edge` 不参与其 down 端、
    /// `to_edge` 不参与其 up 端（原版 `r2downnode`/`r2upnode`）；其余路段：`downNodeId == num`
    /// 取折线末点，否则 `upNodeId == num` 取折线首点；无命中或平均非有限 ⇒ `None`
    /// （**不**回落到 XML `<node x/y>`，原版同样不用它）。核心未解析 `rampConnector`，
    /// 故 ramp 排除集缺失（边界见 DEV_LOG）。
    pub position: Option<[f64; 2]>,
}

// ---------------------------------------------------------------------------
// 静态状态表（加载后不变）
// ---------------------------------------------------------------------------

/// 一个相位的静态构型（**不含**「当前是不是这个相位」——那是 `FrameView` 的事）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignalPhaseView {
    /// 相位号。
    pub phase_no: i32,
    /// 相位名（XML `phaseName`）。
    pub phase_name: String,
    /// 逐字符灯色串（XML `phaseState`；字符位 = `link_index - 1`）。
    pub phase_state: String,
    /// 下一个相位号。
    pub next_phase: i32,
    /// 相位时长（秒）。
    pub duration: i32,
}

/// 一个信控节点的静态相位构型。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignalNodeView {
    /// 节点编号。
    pub node_id: i32,
    /// 环总时长（秒）—— **取自路网 XML 的相位构型**，即 `reset()` 之后、任何运行期命令之前
    /// 内核 `Intersection::cycle_time()` 的值。
    ///
    /// 它与内核**不是恒等式**：`setSignalDuration`（协议层 `protocol_signal_apply_duration`）
    /// 会改写内核的 `cycle_time` / 相位 `duration`，而本结构是 `&Network` 上的纯函数产物，
    /// 看不到那次改写。需要「此刻」的相位时钟请看 [`FrameView::signals`] 的 `phase` /
    /// `phase_duration` / `next_phase` / `cycle_time`（运行期值，ADR-15）。
    pub cycle_time: i32,
    /// 相位偏移（秒，XML `offset`；本实现只存不用于对齐）。
    pub offset: i32,
    /// 各相位，按 `phase_no` 升序。
    pub phases: Vec<SignalPhaseView>,
}

/// 主 RSU 的静态属性（训练只用一个 RSU，故不是列表）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RsuView {
    /// RSU 名（XML `rsuName`）。
    pub name: String,
    /// 覆盖半径（米）。
    pub radius: f64,
    /// 所在路段编号。
    pub road_no: i32,
    /// 是否启用。
    pub enabled: bool,
    /// 本路网**有没有 VSL 控制区**（判据 = 是否存在加速车道；
    /// 与内核 `Simulator::has_vsl_zone()` 共用唯一 owner `sim::vsl::has_vsl_zone`）。
    pub has_vsl_zone: bool,
    /// XML `location` 的精确 `[x, y]`（非有限/缺失时为 `None`；ADR-33）。
    pub position: Option<[f64; 2]>,
}

/// 一个车型的静态参数。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VehicleTypeView {
    /// 车型 id。
    pub id: i32,
    /// 车型类名（`class_name`）。
    pub class_name: String,
    /// 最高速度（m/s）。
    pub max_speed: f64,
    /// 车长（米）。
    pub length: f64,
    /// 车宽（米）。
    pub width: f64,
}

/// 一个采集点（断面检测器）的静态定义。
///
/// **不含统计状态**（逐秒车数/均速）——那是运行期数据，且默认路网没有采集点。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapturePointView {
    /// 采集点编号（XML `dcNo`）。
    pub id: i32,
    /// 采集点名（XML `dcName`）。
    pub name: String,
    /// 所属路段编号。
    pub road_no: i32,
    /// 所属车道号。
    pub lane_no: i32,
    /// 纵向位置（米，沿车道里程）。
    pub location: f64,
}

/// 静态视图：路网骨架 + 「加载后不变」的状态表。
///
/// 消费者在**加载/重置后抓一次**即可长期缓存（`reset()` 不改变它，因为 `reset()` 走
/// `new_with_config` 重建同一个路网）。运行期会变的东西一律在 `FrameView`。
///
/// **「加载后不变」指路网 XML 不变**，不等于「内核状态永不改变」：`setSignalDuration` 这类
/// 运行期命令会改写内核的相位时长（见 [`SignalNodeView::cycle_time`] 的说明）。这类改动
/// **不**回写本结构 —— 它是 `&Network` 上的纯函数产物（[`StaticView::from_network`]），
/// 看不到内核。缓存本结构的消费者若要反映运行期信号改写，需自行重抓或改看 `FrameView`。
///
/// # 排序契约（结构性保证，不是「碰巧」）
///
/// 所有集合都按稳定键升序：`roads` 按 `edge`、`lanes` 按 `no`、`connectors` 按
/// `(from_edge, from_lane, to_edge, to_lane)`、`nodes` 按 `num`、`signals` 按 `node_id`、
/// 各节点的 `phases` 按 `phase_no`、`vehicle_types` 按 `id`、`capture_points` 按 `id`。
/// 底层 `HashMap` 的迭代序**不进**任何输出顺序 —— 消费者可以逐帧 diff 而不必先排序。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticView {
    /// schema 版本（= [`VIEW_SCHEMA_VERSION`]）；反序列化时不符即报错。
    #[serde(deserialize_with = "expect_view_schema_version")]
    pub schema_version: u32,
    /// 物理步长（秒）。
    pub dt: f64,
    /// 仿真结束时刻（秒，XML `endTime`）。
    pub end_time: f64,
    /// 路网外包框。
    ///
    /// **退化时**（路网无任何可用顶点，如空路网）为全 0 框
    /// `Bounds { min_x: 0.0, min_y: 0.0, max_x: 0.0, max_y: 0.0 }` —— **不表示有效范围**
    /// （不是「原点处有一个点」），消费者不要据此定视口。
    pub bounds: Bounds,
    /// 各路段，按 `edge` 升序。
    pub roads: Vec<RoadView>,
    /// 各连接器，按 `(from_edge, from_lane, to_edge, to_lane)` 升序。
    pub connectors: Vec<ConnectorView>,
    /// 各节点，按 `num` 升序。
    pub nodes: Vec<NodeView>,
    /// 各信控节点，按 `node_id` 升序。**只列有相位的节点**（无相位 = 无灯，列出来只是噪声）。
    pub signals: Vec<SignalNodeView>,
    /// 主 RSU；路网没有 RSU 时为 `None`。
    pub rsu: Option<RsuView>,
    /// 各车型，按 `id` 升序去重。
    pub vehicle_types: Vec<VehicleTypeView>,
    /// 各采集点，按 `id` 升序。
    pub capture_points: Vec<CapturePointView>,
}

impl StaticView {
    /// 从路网构建静态视图（**纯函数**：只取 `&Network`，不碰任何运行期状态）。
    ///
    /// `dt` 由调用方传入而不是从 `Network` 推 —— 步长是**仿真配置**不是路网属性
    /// （`Simulator::dt()` 才是权威来源）。
    ///
    /// 相位环总长（`cycle_time`）由 [`crate::signal::IntersectionTable::build`] 现算：
    /// XML 没直接给环总长，而该建表函数是**公开的纯函数**、不打印也不改任何全局状态
    /// （它把降级原因收进自己的 `warnings` 字段，由协议层决定怎么报）。
    pub fn from_network(net: &Network, dt: f64) -> StaticView {
        StaticView {
            schema_version: VIEW_SCHEMA_VERSION,
            dt,
            end_time: net.end_time,
            bounds: bounds_of(net),
            roads: road_views(net),
            connectors: connector_views(net),
            nodes: node_views(net),
            signals: signal_views(net),
            rsu: rsu_view(net),
            vehicle_types: vehicle_type_views(net),
            capture_points: capture_point_views(net),
        }
    }
}

/// 把一个点并入外包框累加器（`None` ⇒ 用它初始化）。
///
/// **非有限点**（`NaN` / `±inf`）静默忽略：不参与外包框，也不触发累加器初始化
/// （宁可框住其余有限顶点，也不让一个 NaN/∞ 污染整框）。
///
/// 写成自由函数而不是闭包：闭包会长期可变借用累加器，后面 `acc.is_none()` 的只读
/// 判断就与之冲突（E0502）。
fn push_point(acc: &mut Option<Bounds>, x: f64, y: f64) {
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    match acc.as_mut() {
        None => {
            *acc = Some(Bounds {
                min_x: x,
                min_y: y,
                max_x: x,
                max_y: y,
            })
        }
        Some(b) => {
            b.min_x = b.min_x.min(x);
            b.min_y = b.min_y.min(y);
            b.max_x = b.max_x.max(x);
            b.max_y = b.max_y.max(y);
        }
    }
}

/// 全部车道**边界**顶点的极值 —— 也就是整张路网的可视外接框。
///
/// **必须收 `left_edge` / `right_edge` 而不只是 `centerline`**：车道边界沿法向偏出半宽
/// （3 车道 × 3.5 m 时中心线 `y ∈ {-3.5, 0, 3.5}`、边界 `±5.25`），只框中心线会让最外侧
/// 车道的**外边界**越框 1.75 m —— 消费者拿本框定视口就会把那条边裁掉，正是本 DTO 要避免的失效。
///
/// 路网无车道（退化输入）时退化为路段折线顶点；**再无顶点**（空路网、路段折线为空或顶点
/// 全非有限）⇒ 全 0 框 `Bounds { min_x: 0.0, min_y: 0.0, max_x: 0.0, max_y: 0.0 }`（见
/// [`StaticView::bounds`] 的退化说明 —— 不表示有效范围）。
fn bounds_of(net: &Network) -> Bounds {
    let mut acc: Option<Bounds> = None;
    let mut edges: Vec<i32> = net.roads.keys().copied().collect();
    edges.sort_unstable();
    for edge in &edges {
        let Some(road) = net.roads.get(edge) else { continue };
        for lane in lane_numbers(road) {
            for side in [LaneSide::Left, LaneSide::Right] {
                for p in lane_edge_polyline(road, lane, side) {
                    push_point(&mut acc, p[0], p[1]);
                }
            }
            // 边界已含中心线的包络（`|offset| = 半宽`），但显式再收一遍中心线，
            // 保证「零车道宽」的退化路上（边界与中心线重合）也不依赖该推理。
            for p in lane_centerline(road, lane) {
                push_point(&mut acc, p[0], p[1]);
            }
        }
    }
    if acc.is_none() {
        // 退化：没有任何可用车道（无车道宽表 / 空折线）⇒ 退回路段折线顶点。
        for edge in &edges {
            let Some(road) = net.roads.get(edge) else { continue };
            for p in &road.points {
                push_point(&mut acc, p.0, p.1);
            }
        }
    }
    acc.unwrap_or(Bounds {
        min_x: 0.0,
        min_y: 0.0,
        max_x: 0.0,
        max_y: 0.0,
    })
}

/// 路段的车道号列表（升序）。`road.lanes` 已按 `no` 升序，但仍显式排序 ——
/// 排序契约不该依赖解析层的附带性质。
fn lane_numbers(road: &crate::network::Road) -> Vec<i32> {
    let mut nums: Vec<i32> = road.lanes.iter().map(|l| l.no).collect();
    nums.sort_unstable();
    nums
}

fn road_views(net: &Network) -> Vec<RoadView> {
    let mut edges: Vec<i32> = net.roads.keys().copied().collect();
    edges.sort_unstable();
    edges
        .into_iter()
        .filter_map(|edge| net.roads.get(&edge))
        .map(|road| RoadView {
            edge: road.edge,
            name: road.name.clone(),
            length: road.length,
            width: road.width,
            speed_limit: road.speed_limit,
            lanes: lane_numbers(road)
                .into_iter()
                .filter_map(|no| road.lanes.iter().find(|l| l.no == no))
                .map(|lane| LaneView {
                    no: lane.no,
                    width: lane.width,
                    speed: lane.speed,
                    acceleration: lane.acceleration,
                    node_id: lane.node_id,
                    centerline: lane_centerline(road, lane.no),
                    left_edge: lane_edge_polyline(road, lane.no, LaneSide::Left),
                    right_edge: lane_edge_polyline(road, lane.no, LaneSide::Right),
                    solid_left: lane.solid_left.clone(),
                    solid_right: lane.solid_right.clone(),
                })
                .collect(),
        })
        .collect()
}

fn connector_views(net: &Network) -> Vec<ConnectorView> {
    let mut conns: Vec<&crate::network::Connector> = net.connectors.iter().collect();
    conns.sort_by_key(|c| (c.from_edge, c.from_lane, c.to_edge, c.to_lane));
    conns
        .into_iter()
        .map(|c| {
            let (path, control) = connector_curve(net, c).unwrap_or_default();
            ConnectorView {
                from_edge: c.from_edge,
                from_lane: c.from_lane,
                to_edge: c.to_edge,
                to_lane: c.to_lane,
                node_id: c.node_id,
                speed: c.speed,
                length: c.length,
                link_index: c.link_index,
                kind: match c.kind {
                    ConnKind::Connection => "connection",
                    ConnKind::RdConnector => "rdConnector",
                }
                .to_string(),
                path,
                control,
            }
        })
        .collect()
}

fn node_views(net: &Network) -> Vec<NodeView> {
    // 原版 NodeUI.showNo（`NodeUI.java:43-119`）：rdConnector/rampConnector 引用的路段端点
    // 不参与节点中心平均。核心只解析 connector/rdConnector（无 rampConnector）⇒ 排除集只来自
    // RdConnector，且**逐条复刻原版的三分支守卫**（重叠 rdConnector 时不是无条件并集）。
    let (r2upnode, r2downnode) = rd_endpoint_exclusions(net);
    let mut nums: Vec<i32> = net.nodes.keys().copied().collect();
    nums.sort_unstable();
    nums.into_iter()
        .filter_map(|num| net.nodes.get(&num))
        .map(|n| NodeView {
            num: n.num,
            tl: n.tl,
            node_type: n.node_type.clone(),
            position: node_position(net, n.num, &r2upnode, &r2downnode),
        })
        .collect()
}

/// 原版 `NodeUI.showNo` 的 rdConnector 端点排除集（`NodeUI.java:49-67`）：
/// `r2upnode`（endRoute 集合）与 `r2downnode`（startRoute 集合）。
///
/// 逐条复刻原版守卫：首条（两端都未出现）加入两端；否则 `start` 已在 `r2downnode` 且 `end`
/// 未在 `r2upnode` 时补 `end`；`!r2upnode.contains(end) || r2downnode.contains(start)` 则跳过；
/// 否则补 `start`。遍历顺序 = `Network.connectors` 的 XML 文档顺序。
fn rd_endpoint_exclusions(
    net: &Network,
) -> (std::collections::HashSet<i32>, std::collections::HashSet<i32>) {
    let mut r2upnode = std::collections::HashSet::new();
    let mut r2downnode = std::collections::HashSet::new();
    for connector in &net.connectors {
        if connector.kind != ConnKind::RdConnector {
            continue;
        }
        let start = connector.from_edge;
        let end = connector.to_edge;
        if !(r2upnode.contains(&start)
            || r2downnode.contains(&start)
            || r2upnode.contains(&end)
            || r2downnode.contains(&end))
        {
            r2upnode.insert(end);
            r2downnode.insert(start);
            continue;
        }
        if r2downnode.contains(&start) && !r2upnode.contains(&end) {
            r2upnode.insert(end);
        }
        if !r2upnode.contains(&end) || r2downnode.contains(&start) {
            continue;
        }
        r2downnode.insert(start);
    }
    (r2upnode, r2downnode)
}

/// 按原版 `NodeUI.showNo` 口径求节点位置：相邻路段端点平均（rdConnector 端点路段排除）。
///
/// 按 `edge` 升序累加（HashMap 迭代序不得泄漏进浮点结果）；无命中/非有限 ⇒ `None`。
fn node_position(
    net: &Network,
    num: i32,
    r2upnode: &std::collections::HashSet<i32>,
    r2downnode: &std::collections::HashSet<i32>,
) -> Option<[f64; 2]> {
    let mut edges: Vec<i32> = net.roads.keys().copied().collect();
    edges.sort_unstable();
    let (mut sx, mut sy, mut count) = (0.0f64, 0.0f64, 0usize);
    for edge in edges {
        let Some(road) = net.roads.get(&edge) else { continue };
        let Some(&(up, down)) = net.road_nodes.get(&edge) else { continue };
        let (Some(&first), Some(&last)) = (road.points.first(), road.points.last()) else {
            continue;
        };
        if down == num && !r2downnode.contains(&edge) {
            sx += last.0;
            sy += last.1;
            count += 1;
            continue;
        }
        if up == num && !r2upnode.contains(&edge) {
            sx += first.0;
            sy += first.1;
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    let n = count as f64;
    let position = [sx / n, sy / n];
    if position[0].is_finite() && position[1].is_finite() {
        Some(position)
    } else {
        None
    }
}

fn signal_views(net: &Network) -> Vec<SignalNodeView> {
    let table = crate::signal::IntersectionTable::build(net);
    table
        .intersections()
        .iter()
        .filter(|(_, inter)| inter.has_phases())
        .map(|(node_id, inter)| SignalNodeView {
            node_id: *node_id,
            cycle_time: inter.cycle_time(),
            offset: inter.offset(),
            phases: inter
                .phases_in_order()
                .map(|p| SignalPhaseView {
                    phase_no: p.no,
                    phase_name: p.name.clone(),
                    phase_state: p.state.clone(),
                    next_phase: p.next,
                    duration: p.duration,
                })
                .collect(),
        })
        .collect()
}

fn rsu_view(net: &Network) -> Option<RsuView> {
    let rsu = net.rsu.as_ref()?;
    Some(RsuView {
        name: rsu.name.clone(),
        radius: rsu.radius,
        road_no: rsu.road_no,
        enabled: rsu.enabled,
        has_vsl_zone: crate::sim::vsl::has_vsl_zone(net),
        position: (rsu.x.is_finite() && rsu.y.is_finite()).then_some([rsu.x, rsu.y]),
    })
}

fn vehicle_type_views(net: &Network) -> Vec<VehicleTypeView> {
    let mut out: Vec<VehicleTypeView> = Vec::new();
    for input in &net.car_inputs {
        for t in &input.vehicle_types {
            if out.iter().any(|v| v.id == t.id) {
                continue;
            }
            out.push(VehicleTypeView {
                id: t.id,
                class_name: t.class_name.clone(),
                max_speed: t.max_speed,
                length: t.length,
                width: t.width,
            });
        }
    }
    out.sort_by_key(|v| v.id);
    out
}

fn capture_point_views(net: &Network) -> Vec<CapturePointView> {
    let mut points: Vec<&crate::network::CapturePointSpec> = net.capture_points.iter().collect();
    points.sort_by_key(|p| p.dc_no);
    points
        .into_iter()
        .map(|p| CapturePointView {
            id: p.dc_no,
            name: p.dc_name.clone(),
            road_no: p.road_no,
            lane_no: p.lane_no,
            location: p.location,
        })
        .collect()
}

impl super::Simulator {
    /// 静态视图（`&self`）：路网骨架 + 静态状态表。
    ///
    /// 每次调用都重新构建（纯函数、无缓存）：默认路网 5 路段 × 3 车道量级，实测耗时可忽略；
    /// 加缓存的代价是「`reset()` 必须记得失效」这一类会漏的登记项，不值得。
    /// 需要长期缓存的消费者在**自己那边**缓存。
    pub fn view_static(&self) -> StaticView {
        StaticView::from_network(&self.net, self.dt)
    }
}

// ---------------------------------------------------------------------------
// 每步一帧
// ---------------------------------------------------------------------------

/// 车辆当前所处的**连接器身份**（内核 [`Conn`] 的投影）。
///
/// 四元组与 [`ConnectorView`] **同键**：用它 join `StaticView.connectors` 就能拿到
/// `path` / `length` / `node_id` / `link_index` / `kind`。该四元组在 G1 路网 **9/9 唯一**；
/// 注意 `(to_edge, to_lane)` 本身**多对一**（`3-2→4-2` 与 `3-3→4-2` 并存），不能单独当键。
///
/// **不带 `len`**：长度经 join 到 [`ConnectorView::length`] 可取，带上就是第二个长度事实。
///
/// 为什么是嵌套结构而不是四个扁平 `Option`：扁平四字段允许「半有半无」的非法状态
/// （`from_edge = Some` 而 `from_lane = None`），嵌套让该状态不可表达（ADR-13）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnRef {
    /// 上游路段编号。
    pub from_edge: i32,
    /// 上游车道号。
    pub from_lane: i32,
    /// 下游路段编号。
    pub to_edge: i32,
    /// 下游车道号。
    pub to_lane: i32,
}

impl From<Conn> for ConnRef {
    /// 内核连接器相位 → 投影身份。**`len` 有意不投影**：长度经 join
    /// `ConnectorView::length` 取，带上就是第二个长度事实（ADR-13）。
    fn from(c: Conn) -> Self {
        Self { from_edge: c.from_edge, from_lane: c.from_lane, to_edge: c.to_edge, to_lane: c.to_lane }
    }
}

/// 一辆车在一帧里的状态。
///
/// `x` / `y` / `heading` 与内核观察者 seam（`sim::observer::VehicleSample`）**同一实现**：
/// 投影不再重算几何，避免「画出来的位置 ≠ 车所在的位置」。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VehicleFrame {
    /// 车辆 id（`vehicles` 表的键，字典序升序排列）。
    pub id: String,
    /// 车辆中心 x（世界坐标，米）。
    pub x: f64,
    /// 车辆中心 y（世界坐标，米）。
    pub y: f64,
    /// 车头方向角（弧度，`atan2(Δy, Δx)` 口径）。
    pub heading: f64,
    /// 当前速度（m/s）。
    pub speed: f64,
    /// 当前加速度（m/s²）。
    pub accel: f64,
    /// 车长（米）。
    pub length: f64,
    /// 车宽（米）。
    pub width: f64,
    /// 车型 id。
    pub type_id: i32,
    /// 当前所在路段编号（连接器相位时是**下游**路段）。
    pub edge: i32,
    /// 当前所在车道号（连接器相位时是**下游**车道）。
    pub lane: i32,
    /// 车道里程（米）。
    ///
    /// **连接器相位时**（[`Self::conn`] 为 `Some`）该值是**负的**（`pos = progress - conn.length`；
    /// 上界是 `0.0`、不是严格负 —— 端点重合时恰为 `0.0`）。画图须经 [`ConnRef`] 的四个键
    /// join `StaticView.connectors` 取 `path`，**不要**按 `(edge, lane)` 猜连接器。
    ///
    /// **`conn: None` 且 `pos < 0`** 不是连接器相位，而是**未校验投放**的退化落位
    /// （`addVehicle` 的 `position` 不校验范围，原版同）：该车在路段车道上，几何由
    /// `Vehicle::x_y` 向后外推；统计口径按 `Vehicle::on_road_phase()` 把它剔除。
    pub pos: f64,
    /// 车辆当前所处的**连接器身份**（`None` = 在路段车道上）。
    ///
    /// **这是「在不在连接器相位」的唯一答案**：消费者问 `conn.is_some()`，不要再看 [`Self::pos`]
    /// 的符号 —— 内核把该编码的读出点收在 `Vehicle::on_road_phase()` 一处，投影不重推
    /// （旧实现写 `pos < 0.0` 派生出 `on_connector` 布尔，在 `conn: None && pos < 0` 与
    /// `conn: Some && pos == 0.0` 两种可达状态上都给了相反答案，见 ADR-13）。
    pub conn: Option<ConnRef>,
}

/// 本步的进出场事件（**本步增量**，不是累计）。
///
/// 取自内核既有的 `departed_tick` / `arrived_tick` 两张本步增量表 —— 投影不自己算
/// 「相邻两帧 id 集合差分」：那需要跨帧状态，而内核已经维护了权威增量。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameEvents {
    /// 本步驶入路网的车辆 id（投放顺序）。
    pub departed: Vec<String>,
    /// 本步驶出路网的车辆 id（到达顺序）。
    pub arrived: Vec<String>,
}

/// 一个灯位的当前灯色。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkLightView {
    /// 灯位号（XML `linkIndex`，1 基）。
    pub link_index: i32,
    /// 灯色：`"red"` / `"yellow"` / `"green"`。
    ///
    /// 用字符串而非本 crate 的 `Light` 枚举：DTO 要能被不依赖本 crate 的消费者反序列化。
    pub light: String,
}

/// 一个信控节点的**当前**灯色与**运行期**相位时钟（静态构型在 `StaticView.signals`）。
///
/// `phase_duration` / `next_phase` / `cycle_time` 是内核此刻的值（`setPhaseDuration` 改写后
/// 立刻反映），与 `StaticView.signals[].cycle_time`（`&Network` 纯函数产物）**可以不同**
/// —— 这正是加这三个字段的原因（ADR-15）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignalStateView {
    /// 节点编号。
    pub node_id: i32,
    /// 当前相位号（`0` = 无相位）。
    pub phase: i32,
    /// 当前相位时长（秒），取自内核 `Intersection::phase(phase).duration` 的**运行期值**；
    /// `phase == 0`（无相位环 / 无此相位）时填 `0`。
    pub phase_duration: i32,
    /// 当前相位的下一相位号（`phase(phase).next`）；无相位时填 `0`。
    pub next_phase: i32,
    /// 相位环总时长（秒），取自内核 `Intersection::cycle_time()` 的**运行期值**——
    /// 可与 `StaticView.signals[].cycle_time` 不同（后者看不到 `setPhaseDuration` 的改写）。
    pub cycle_time: i32,
    /// 各灯位当前灯色，按 `link_index` 升序。
    pub lights: Vec<LinkLightView>,
}

/// 一条车道的运行期覆盖层（**只输出被写过的项**）。
///
/// 三个字段都是 `Option`：`None` = 该字段从没被写过（用 XML 默认值），
/// `Some(v)` = 被命令层写成 `v`。**不要把 `None` 填成默认值** —— 那会让消费者
/// 分不清「用户显式设成默认值」与「没设过」。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaneOverlayView {
    /// 路段编号。
    pub edge: i32,
    /// 车道号。
    pub lane: i32,
    /// 限速覆盖值（m/s）。
    pub speed_limit: Option<f64>,
    /// 开闭覆盖值。
    pub open: Option<bool>,
    /// 限行车型 id 覆盖值。
    pub banned_types: Option<Vec<i32>>,
}

/// RSU / VSL 的运行期状态（静态属性在 `StaticView.rsu`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RsuStateView {
    /// 是否已提交目标限速（`0 km/h` 也是合法目标）。
    pub has_target: bool,
    /// 目标限速（km/h）。
    pub target_kmh: f64,
    /// 是否已至少广播过一次。
    pub has_broadcast: bool,
    /// 上次广播的限速值（km/h）。
    pub last_broadcast_kmh: f64,
    /// 上次广播的仿真时刻（秒）。
    pub last_broadcast_time: f64,
}

/// 一个障碍物（落石）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObstacleView {
    /// 障碍物 id。
    pub id: String,
    /// 障碍物类型（`obstacle_type`）。
    pub obstacle_type: String,
    /// 中心坐标 `[x, y]`。
    pub center: [f64; 2],
    /// 轮廓顶点序列。
    pub points: Vec<[f64; 2]>,
}

/// 一个行人（socket 外部注入）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersonView {
    /// 行人 id。
    pub id: i32,
    /// 位置 x。
    pub x: f64,
    /// 位置 y。
    pub y: f64,
    /// 速度幅值（m/s）。
    pub speed: f64,
    /// 速度 x 分量。
    pub vx: f64,
    /// 速度 y 分量。
    pub vy: f64,
}

/// 一个非机动车（NMV）智能体在某帧的状态（内核 `NmvAgent` 的只读投影）。
///
/// 来源：`NmvRuntime::agents()`（复刻的 `nmvsim` 运行时；ADR-16 上屏）。
/// `angle` 沿用内核 / socket `angle` 的**度**口径（速度方向 `atan2(vy, vx)`；零速度时为 0），
/// 不是弧度 —— 消费者画朝向时须自行换算。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NmvView {
    /// 个体 id（运行时内唯一；本列表按 `id` 升序）。
    pub id: i32,
    /// 位置 x（世界坐标，米）。
    pub x: f64,
    /// 位置 y（世界坐标，米）。
    pub y: f64,
    /// 朝向角（**度**，取速度方向；零速度时 0）。
    pub angle: f64,
    /// 速度幅值（m/s）。
    pub speed: f64,
    /// 非机动车类型 id（内核 `non_motor_type_id`：1=Young / 2=Middle / 3=Old）。
    pub type_id: i32,
    /// 是否外部控制（`addNonMotorXY` 注入的个体不随路径推进）。
    pub external_controlled: bool,
}

/// 一个采集点在某帧的身份与**当前秒**统计值（历史逐秒表不进本帧，结果面板走 socket/结果快照）。
///
/// `vehicle_num` / `average_speed` 取自内核 `CapturePoint::num_at(sec)` / `avg_at(sec)`，
/// `sec = self.time.round() as i32`——与采样侧 `sample_capture_points` 写桶的 `sec` 同源。
/// **不是** socket `getSingleDataCaptureInfo` 的
/// `interval` 窗口聚合口径（后者是 `Σ(avg×num)/Σnum` 的按车数加权、空窗口回 `-1.0`）；
/// 需要窗口聚合请走 `detector_api`。`average_speed` 为 `None` = 该秒无均速样本。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DetectorView {
    /// 采集点编号。
    pub id: i32,
    /// 所属路段编号。
    pub road_no: i32,
    /// 所属车道号。
    pub lane_no: i32,
    /// 当前秒（`Simulator::time.round()`）该采集点记录到的车辆数（未记录 = 0）。
    pub vehicle_num: i32,
    /// 当前秒的平均速度（m/s）；该秒无样本为 `None`。
    pub average_speed: Option<f64>,
}

/// 帧视图：每步一帧的**全部运行期状态**。
///
/// # 全部动态段每帧填充，不设开关
///
/// 默认路网（`highM`）下 `lane_overlays` / `obstacles` / `people` / `detectors` / `nmv` 恒空、
/// `signals` 两个节点 ⇒ 成本可忽略。**加开关的代价是默认路径出现两套语义**
/// （「字段为空」到底表示「没有」还是「没采集」），而 `Option`/空 `Vec` 的二义性
/// 正是本项目历史上吃过亏的那类歧义（见 `AGENTS.md` §3.1 的开关纪律）。
///
/// # 排序契约
///
/// `vehicles` 按 `id` 字典序、`signals` 按 `node_id`、各节点 `lights` 按 `link_index`、
/// `lane_overlays` 按 `(edge, lane)`、`people` / `detectors` / `nmv` 按 `id` —— 以上全部升序。
/// **例外**：`obstacles` 按**追加顺序**（每块落石的 `id` 恒为 `ROCK_ID`，同 `id` 多块并存
/// ⇒ 不能按 `id` 去重或当唯一键；见字段文档与 ADR-14）。除 `obstacles` 外可逐帧逐元素 diff。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameView {
    /// schema 版本（= [`VIEW_SCHEMA_VERSION`]）；反序列化时不符即报错。
    #[serde(deserialize_with = "expect_view_schema_version")]
    pub schema_version: u32,
    /// 调用方自增的帧序号（本模块不持有计数器）。
    pub seq: u64,
    /// 仿真时刻（秒）= `Simulator::current_time()`（`time + timeStep` 口径）。
    pub sim_time: f64,
    /// 在网车辆，按 `id` 字典序升序。
    pub vehicles: Vec<VehicleFrame>,
    /// 本步进出场事件。
    pub events: FrameEvents,
    /// 各信控节点当前灯色，按 `node_id` 升序。
    ///
    /// **与 [`StaticView::signals`] 的节点集不同**：这里列**全部**信控节点
    /// （`IntersectionTable::build` 对每个 `num > 0` 的节点都插一条，哪怕它没有任何
    /// `<signalPhases>`），而静态侧只列有相位的节点。两者按 `node_id` 关联时，帧侧可能
    /// 多出静态侧没有的节点 —— 这些节点的 `phase` / `phase_duration` / `next_phase` /
    /// `cycle_time` 均为 `0`、`lights` 为空，语义就是
    /// 「这个节点没有相位环」（见 [`SignalStateView::phase`]）。
    ///
    /// 不在这里过滤空相位，是因为「无相位」本身是运行期可观测状态，而过滤会让两层的
    /// 节点数在路网换入换出时悄悄变化。
    pub signals: Vec<SignalStateView>,
    /// 车道运行期覆盖层（只含被写过的项），按 `(edge, lane)` 升序。
    pub lane_overlays: Vec<LaneOverlayView>,
    /// RSU / VSL 运行期状态；路网无 RSU 时为 `None`。
    pub rsu: Option<RsuStateView>,
    /// 障碍物（落石），按**追加顺序**（**不是**按 `id` 升序：每块落石的 `id` 恒为
    /// `crate::obstacle::ROCK_ID`，同 `id` 多块并存 ⇒ `id` 不是键，**不能**用它去重或当 join key）。
    ///
    /// 这是内核 `ObstacleTable` 的**列表面**（`iter`），不是它的「按 `id` 取值的视图」面（`view`）。
    /// 为什么选列表面、与 `people` / `detectors`（按 `id` 升序）的差异为何合理，见 ADR-14。
    pub obstacles: Vec<ObstacleView>,
    /// 行人，按 `id` 升序。
    pub people: Vec<PersonView>,
    /// 采集点身份与当前秒统计值，按 `id` 升序。
    pub detectors: Vec<DetectorView>,
    /// 非机动车（NMV）个体，按 `id` 升序（ADR-16，schema 4）。
    ///
    /// 路网无 NMV 输入（运行时未绑定）或无在网个体时为空表（语义 =「本帧没有 NMV 个体」，
    /// 不是「没采集」）。与 socket `getNonMotorIdList` 的插入顺序不同：视图契约按 `id` 升序
    /// 以便逐帧逐元素 diff。
    pub nmv: Vec<NmvView>,
}

impl super::Simulator {
    /// 帧视图（`&self`）：每步一帧的完整运行期状态。
    ///
    /// `seq` 由调用方自增（内核不持有观察者节拍）。**只读**：不调 RNG、不写状态。
    ///
    /// 车辆走 [`Self::vehicle_samples`]（公开、按 id 字典序排序的观察者 seam），
    /// 不直读 `self.vehicles`：`traj_diag` 等既有观察者用的是同一条 seam，
    /// 投影若另开一份排序/几何实现，两边的「同一帧」就会悄悄分叉。
    pub fn view_frame(&self, seq: u64) -> FrameView {
        FrameView {
            schema_version: VIEW_SCHEMA_VERSION,
            seq,
            sim_time: self.current_time(),
            vehicles: self
                .vehicle_samples()
                .into_iter()
                .map(|s| {
                    let (x, y) = s.x_y();
                    let v = s.vehicle;
                    VehicleFrame {
                        id: s.id.to_string(),
                        x,
                        y,
                        heading: s.heading_radian(),
                        speed: v.speed,
                        accel: v.accel,
                        length: v.params.length,
                        width: v.params.width,
                        type_id: v.params.type_id,
                        edge: v.edge,
                        lane: v.lane,
                        pos: v.pos,
                        conn: v.conn.map(ConnRef::from),
                    }
                })
                .collect(),
            events: FrameEvents {
                departed: self.departed_tick.clone(),
                arrived: self.arrived_tick.clone(),
            },
            signals: self.signal_state_views(),
            lane_overlays: self
                .lanes
                .iter()
                .map(|((edge, lane), st)| LaneOverlayView {
                    edge: *edge,
                    lane: *lane,
                    speed_limit: st.speed_limit,
                    open: st.open,
                    banned_types: st.banned_types.clone(),
                })
                .collect(),
            rsu: self.rsu_state_view(),
            // 列表面（追加序、同 id 多块并存），不是「按 id 视图」——见字段文档与 ADR-14。
            obstacles: self
                .obstacles
                .iter()
                .map(|o| ObstacleView {
                    id: o.id().to_string(),
                    obstacle_type: o.obstacle_type().to_string(),
                    center: o.center(),
                    points: o.points().to_vec(),
                })
                .collect(),
            people: self.person_views(),
            detectors: {
                // 当前整秒与采样侧 `sample_capture_points` 的 `sec = self.time.round() as i32` 同源。
                let sec = self.time.round() as i32;
                self.detector
                    .id_list()
                    .into_iter()
                    .filter_map(|id| {
                        self.detector.point(id).map(|p| DetectorView {
                            id,
                            road_no: p.road_no(),
                            lane_no: p.lane_no(),
                            vehicle_num: p.num_at(sec),
                            average_speed: p.avg_at(sec),
                        })
                    })
                    .collect()
            },
            // NMV：只读投影 `NmvRuntime::agents()`，按 id 升序（与 socket id 列表的插入序不同）。
            // 运行时未绑定或没有在网个体 ⇒ 空表。投影不调 RNG、不 step。
            nmv: {
                let mut agents: Vec<&crate::nmv_runtime::NmvAgent> = self
                    .nmv
                    .as_ref()
                    .map(|rt| rt.agents().collect())
                    .unwrap_or_default();
                agents.sort_by_key(|a| a.id);
                agents
                    .into_iter()
                    .map(|a| NmvView {
                        id: a.id,
                        x: a.x,
                        y: a.y,
                        angle: a.angle,
                        speed: a.speed,
                        type_id: a.non_motor_type_id,
                        external_controlled: a.external_controlled,
                    })
                    .collect()
            },
        }
    }

    /// 各信控节点的当前灯色与运行期相位时钟（节点按 `node_id` 升序、灯位按 `link_index` 升序）。
    fn signal_state_views(&self) -> Vec<SignalStateView> {
        self.signals
            .intersections()
            .iter()
            .map(|(node_id, inter)| {
                let now = inter.now_phase();
                let cur = inter.phase(now);
                SignalStateView {
                    node_id: *node_id,
                    phase: now,
                    phase_duration: cur.map(|p| p.duration).unwrap_or(0),
                    next_phase: cur.map(|p| p.next).unwrap_or(0),
                    cycle_time: inter.cycle_time(),
                    lights: inter
                        .now_lights()
                        .map(|(link_index, light)| LinkLightView {
                            link_index,
                            light: light.display_name().to_string(),
                        })
                        .collect(),
                }
            })
            .collect()
    }

    /// RSU / VSL 运行期状态；无 RSU ⇒ `None`。
    fn rsu_state_view(&self) -> Option<RsuStateView> {
        self.net.rsu.as_ref()?;
        let s = self.rsu_status();
        Some(RsuStateView {
            has_target: s.has_target,
            target_kmh: s.target_kmh,
            has_broadcast: s.has_broadcast,
            last_broadcast_kmh: s.last_broadcast_kmh,
            last_broadcast_time: s.last_broadcast_time,
        })
    }

    /// 行人视图（按 `id` 升序；重复 id 只取首个，与 `PeopleTable::get` 同口径）。
    fn person_views(&self) -> Vec<PersonView> {
        let mut ids = self.people.ids();
        ids.sort_unstable();
        ids.dedup();
        ids.into_iter()
            .filter_map(|id| self.people.get(id))
            .map(|p| PersonView {
                id: p.id,
                x: p.x,
                y: p.y,
                speed: p.speed,
                vx: p.vx,
                vy: p.vy,
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// 测试
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    include!("view/tests.rs");

    /// 帧视图 `LinkLightView.light` 的字符串逐字等于 `Light::display_name`（三色全覆）。
    #[test]
    fn view_light_names_come_from_display_name() {
        use crate::signal::Light;

        let mut net = highm_topology_net(true);
        for p in &mut net.signal_phases {
            if p.phase_no == 1 {
                // 灯位 1/2/3 = 1 基字符位：G→green、Y→yellow、R→red（覆盖全部三色）
                p.phase_state = "GYR".to_string();
            }
        }
        let sim = Simulator::new(net, 0.1);
        let frame = sim.view_frame(1);
        let node = frame
            .signals
            .iter()
            .find(|s| s.node_id == 1)
            .expect("节点 1 有信控");
        assert_eq!(
            node.lights
                .iter()
                .map(|l| (l.link_index, l.light.as_str()))
                .collect::<Vec<_>>(),
            vec![(1, "green"), (2, "yellow"), (3, "red")],
            "灯色字符串逐字来自 display_name（按 link_index 升序）"
        );
        for signal in &frame.signals {
            let inter = sim
                .test_signals()
                .intersection(signal.node_id)
                .expect("节点在信号表");
            for l in &signal.lights {
                let light = inter.light_at(l.link_index).expect("灯位有映射");
                assert_eq!(l.light, light.display_name(), "与 Light::display_name 一致");
            }
        }
        for light in [Light::Red, Light::Yellow, Light::Green] {
            assert!(
                frame
                    .signals
                    .iter()
                    .flat_map(|s| &s.lights)
                    .any(|l| l.light == light.display_name()),
                "帧里必须出现 {:?} 的显示名，防止只覆盖单一颜色",
                light
            );
        }
    }
}
