//! M3 无线通信（`LS_WIRELESS_MODE=phy_mac`）底座：全节点注册、应用/MAC 定时与通信事件时钟
//! （见 ADR-31）。
//!
//! **源码锚**
//! - 节点注册：`NodeV2XRegistry.syncFromDirector:26-70`（在网且 `load_obu` 车辆 → OBU 节点，id = 车辆 id，
//!   `NodeOBU.java:19-30`；启用 RSU → `RSU_<rsuNo>`，`NodeRSU.java:37-53`；不在列表 → deactivate 移出）。
//! - 应用定时：OBU `startBSMBroadcast` 0.1 s 一拍、首拍 = 激活时刻（`OBUAppLayer.java:86-91`）；RSU
//!   `startVSLControl` 1.0 s 一拍（`VSL.controlPeriodSeconds=1.0`）、首拍 = 激活时刻（`RSUAppLayer.java:114-131`）；
//!   目标/区为空只让本拍不产生帧、不取消周期拍（`:123-125`）。
//! - MAC tick：每节点两条 0.01 s 流（`NodeV2XRegistry.java:35-36,47-51` 每节点 `activate` 两次），首拍 =
//!   激活时刻 + `Math.random()*0.005`（`NodeV2X.java:150-157`）；Rust 用本模块独立 RNG（初值
//!   `LS_WIRELESS_SEED`）在 `[0, 0.005)` 抽偏移。
//! - 事件时钟：`CommClock.runUntil:24-31` 严格 `<`（`deadline = current_time + dt`，与 `flush_wireless`
//!   同口径）；Java `PriorityQueue` 同刻无稳定序 ⇒ Rust 显式 `(event_time, 插入序)`。周期续排照
//!   `schedulePeriodic:41-52`：`time + interval` 重复加法；`start >= end_time` 不排（`:42-44`）。
//!
//! **接线状态**：MAC 状态机/握手与应用交付/缓存/去重/统计均已接入（见 `app_tests` 与
//! `Simulator::phy_mac_stats`）；每拍请求观察队列已删除（应用定时语义由
//! 每节点的 [`TimerRecord`] 保留，生产交付走 `app_actions` outbox）。
//! **默认路径零影响**：仅 `PhyMac` 激活（[`WirelessMacControl::is_active`]）；全部容器 `BTreeMap`/有序
//! `Vec`，不读 `HashMap` 迭代序；本模块 RNG 与 `Simulator.rng` / `WirelessControl.rng` 完全分离。

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, VecDeque};
use std::hash::BuildHasherDefault;
use std::sync::Arc;

use self::channel::{ActiveTx, ChannelState, DeliveredRx, FrameType, MacFrame, NodeState};
use super::Bsm;
use super::wireless::{FnvHasher, WirelessMode};

mod channel;
mod app;
mod mac;

type NodeMap = HashMap<Arc<str>, MacNode, BuildHasherDefault<FnvHasher>>;

/// `Phy80211p` 物理层/MAC 常量（`Phy80211p.java:13-59`、`ProtocolConfig.java:11`、`MacLayer.java:30-34`）。
const CW_MIN: u32 = 15;
const CW_MAX: u32 = 1023;
const RTS_CTS_THRESHOLD_BITS: u32 = 1500;
const RETRY_LIMIT_RTS: u32 = 7;
const RETRY_LIMIT_DATA: u32 = 4;
const RESPONSE_FRAME_SIZE_BITS: f64 = 112.0;
const MIN_TIMEOUT_GUARD_SECS: f64 = 2.0e-5;
const TIMEOUT_GUARD_FRACTION: f64 = 0.05;

/// MAC tick 周期（`NodeV2X.activate`: `schedulePeriodic(..., 0.01, ...)`）。
pub(super) const MAC_TICK_PERIOD_SECS: f64 = 0.01;
/// OBU BSM 广播周期（`OBUAppLayer.startBSMBroadcast`: `schedulePeriodic(..., 0.1, ...)`）。
pub(super) const OBU_BSM_PERIOD_SECS: f64 = 0.1;
/// RSU VSL 广播周期（`VSL.controlPeriodSeconds=1.0`，`RSUAppLayer.startVSLControl`）。
pub(super) const RSU_VSL_PERIOD_SECS: f64 = 1.0;
/// MAC tick 首拍随机偏移上限（`NodeV2X.activate:154` 的 `Math.random() * 0.005` ⇒ `[0, 0.005)`）。
pub(super) const MAC_TICK_OFFSET_SECS: f64 = 0.005;

/// 节点类别（`NodeOBU` / `NodeRSU`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NodeKind {
    /// `NodeOBU`：节点 id = 车辆 id（`NodeOBU.java:19-30`）。
    Obu,
    /// `NodeRSU`：节点 id = `RSU_<rsuNo>`（`NodeRSU.java:37-53`）。
    Rsu,
}

/// 事件（周期拍 + 一次性 PHY/MAC 收发事件）单枚举：每个变体自带全部载荷，
/// 结构上不存在「kind 与 payload 不匹配」的非法组合。
#[derive(Debug, Clone)]
enum Event {
    /// MAC tick 定时拍（`NodeV2X.activate` → `MacLayer.tick`）；`stream ∈ {0, 1}` 对应两次 `activate`。
    MacTick { stream: usize },
    /// OBU 10 Hz BSM 请求拍（`OBUAppLayer.startBSMBroadcast`：同拍先 `checkAndClearExpiredVsl` 再发 BSM）。
    ObuBsm,
    /// RSU 1 Hz VSL 广播周期拍（`RSUAppLayer.startVSLControl` → `updateAndBroadcastVsl`）。
    RsuVsl,
    /// `PhyLayer.broadcast/unicast` 的 `scheduleAt(time, alive, performSend*)`（`PhyLayer.java:156-166`）。
    TxStart { frame: MacFrame },
    /// `onRxStart` 事件（接收开始时刻；`PhyLayer.java:194,221`）；`receive_end` 为发送时算好的接收结束时刻。
    RxStart { tx: Arc<ActiveTx>, receive_end: f64 },
    /// `onRxEnd` 事件（接收结束时刻；`PhyLayer.java:67`）。
    RxEnd { tx: Arc<ActiveTx>, rx_power: f64 },
    /// 发送结束任务：清 `isTransmitting` + `phyChangeState`（`PhyLayer.java:189-193,211-215`）。
    TxEnd { frame: MacFrame },
    /// NAV 写入事件（`updateAllNAV` 在 `receiveTime` 调度；`PhyLayer.java:260-264`）：`navTable[channel] = max(old, until)`。
    NavUpdate { until: f64 },
    /// `waitDIFS` 续拍（`MacLayer.java:223-239`）。
    MacDifs { backoff_counter: u32, slot_times_for_difs: f64 },
    /// `countdownBackoff` 续拍（`MacLayer.java:241-251`）。
    MacBackoff { backoff_counter: u32 },
    /// MAC 发送超时（`MacLayer.java:262-273,185-193`）：`cts_path = true` 走 CTS 路径（切回 RTS 且不增重试计数），
    /// `false` 走 RTS/DATA 重试 +1 路径。
    MacTimeout { cts_path: bool },
    /// 收到单播 DATA 后 SIFS 到点发 ACK（`MacLayer.java:109-118`）。
    MacSendAck { frame: MacFrame },
    /// 收到 RTS 后 SIFS 到点发 CTS（`MacLayer.java:142-154`）。
    MacSendCts { frame: MacFrame },
    /// 收到 CTS 后 SIFS 到点发 DATA（`MacLayer.java:175-194`）。
    MacSendData,
}

impl Event {
    /// 周期（秒）；续排照 `CommClock.schedulePeriodic(startTime + interval)`。一次性事件返回 `None`。
    fn period_secs(&self) -> Option<f64> {
        match self {
            Event::MacTick { .. } => Some(MAC_TICK_PERIOD_SECS),
            Event::ObuBsm => Some(OBU_BSM_PERIOD_SECS),
            Event::RsuVsl => Some(RSU_VSL_PERIOD_SECS),
            Event::TxStart { .. }
            | Event::RxStart { .. }
            | Event::RxEnd { .. }
            | Event::TxEnd { .. }
            | Event::NavUpdate { .. }
            | Event::MacDifs { .. }
            | Event::MacBackoff { .. }
            | Event::MacTimeout { .. }
            | Event::MacSendAck { .. }
            | Event::MacSendCts { .. }
            | Event::MacSendData => None,
        }
    }

    /// 测试观察标签（`#[cfg(test)]` trace 过滤用；不参与派发）。
    #[cfg(test)]
    fn kind(&self) -> EventKind {
        match self {
            Event::MacTick { .. } => EventKind::MacTick,
            Event::ObuBsm => EventKind::ObuBsm,
            Event::RsuVsl => EventKind::RsuVsl,
            Event::TxStart { .. } => EventKind::TxStart,
            Event::RxStart { .. } => EventKind::RxStart,
            Event::RxEnd { .. } => EventKind::RxEnd,
            Event::TxEnd { .. } => EventKind::TxEnd,
            Event::NavUpdate { .. } => EventKind::NavUpdate,
            Event::MacDifs { .. } => EventKind::MacDifs,
            Event::MacBackoff { .. } => EventKind::MacBackoff,
            Event::MacTimeout { .. } => EventKind::MacTimeout,
            Event::MacSendAck { .. } => EventKind::MacSendAck,
            Event::MacSendCts { .. } => EventKind::MacSendCts,
            Event::MacSendData => EventKind::MacSendData,
        }
    }
}

/// 测试观察标签（仅 `#[cfg(test)]` 编译）：`Event::kind()` 的投影。
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EventKind {
    MacTick,
    ObuBsm,
    RsuVsl,
    TxStart,
    RxStart,
    RxEnd,
    TxEnd,
    NavUpdate,
    MacDifs,
    MacBackoff,
    MacTimeout,
    MacSendAck,
    MacSendCts,
    MacSendData,
}

/// `MacLayer.MacState`（`MacLayer.java:389-398`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MacState {
    Idle,
    DifsWait,
    Backoff,
    Transmitting,
    WaitCts,
    SifsWait,
    WaitAck,
}

/// `MacLayer.ProcessingMacFrame`（`MacLayer.java:350-387`）：本次尝试的帧、超时与退避/重试状态。
#[derive(Debug, Clone)]
pub(super) struct ProcessingMacFrame {
    /// 当前尝试帧（初始 RTS 或 DATA；CTS 到达后 `switch_frame` 成 DATA；ACK 超时切回 RTS）。
    frame: MacFrame,
    rts_timeout_duration: f64,
    data_timeout_duration: f64,
    retry_count: u32,
    current_cw: u32,
    is_cts_received: bool,
    is_data_broadcast: bool,
    /// `MacLayer.java:361` 传 false（`tick` 两分支均传 false）⇒ `retry_limit()` 实际恒为 DATA 上限 4。
    need_rts_cts: bool,
}

impl ProcessingMacFrame {
    fn new(
        frame: MacFrame,
        rts_timeout_duration: f64,
        data_timeout_duration: f64,
        is_data_broadcast: bool,
        need_rts_cts: bool,
    ) -> Self {
        Self {
            frame,
            rts_timeout_duration,
            data_timeout_duration,
            retry_count: 0,
            current_cw: CW_MIN,
            is_cts_received: false,
            is_data_broadcast,
            need_rts_cts,
        }
    }

    /// `getRetryCountLimit`（`MacLayer.java:377-382`）：`!needRtsCts || isCtsReceived ⇒ DATA 上限 4，
    /// 否则 RTS 上限 7`。源码 `tick` 恒传 `needRtsCts = false` ⇒ 实际恒取 DATA 上限（源码行为保留）。
    fn retry_limit(&self) -> u32 {
        if !self.need_rts_cts || self.is_cts_received {
            RETRY_LIMIT_DATA
        } else {
            RETRY_LIMIT_RTS
        }
    }

    /// `getTimeoutDuration`（`MacLayer.java:384-386`）。
    fn timeout_duration(&self) -> f64 {
        if self.frame.frame_type == FrameType::Rts {
            self.rts_timeout_duration
        } else {
            self.data_timeout_duration
        }
    }
}

/// 单一定时流的观察记录（每节点常驻计数；不随拍数增长）。
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(super) struct TimerRecord {
    /// 已派发拍数。
    pub(super) count: u64,
    /// 首拍时刻（`None` = 尚未派发）。
    pub(super) first_time: Option<f64>,
    /// 末拍时刻。
    pub(super) last_time: Option<f64>,
}

impl TimerRecord {
    /// 记一拍（仅由 alive 守卫通过的事件调用）。
    fn record(&mut self, time: f64) {
        if self.first_time.is_none() {
            self.first_time = Some(time);
        }
        self.last_time = Some(time);
        self.count += 1;
    }
}

/// 已注册的无线节点（定时/记录 + 位置/无线电快照与 PHY 接收/发送/NAV 状态）。
pub(super) struct MacNode {
    /// 节点类别。
    pub(super) kind: NodeKind,
    /// 注册代次：同一 id 重新注册是新代次（旧代次在途事件按 alive 守卫丢弃）。
    generation: u64,
    /// 激活时刻（`syncFromDirector(currentTime)` 的 `currentTime`）；当前消费者仅测试断言
    /// （首拍基准 / `current_time()` 口径）；若需复算基线时刻才成为生产读面。
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) activate_time: f64,
    /// 两条 MAC tick 定时流（`activate` 被调用两次，`NodeV2XRegistry.java:35-36,47-51`）。
    pub(super) mac_ticks: [TimerRecord; 2],
    /// OBU 10 Hz BSM 请求拍记录（RSU 恒 0）。
    pub(super) bsm_requests: TimerRecord,
    /// RSU 1 Hz VSL 广播周期拍记录（OBU 恒 0）。
    pub(super) vsl_ticks: TimerRecord,
    /// 位置/速度/无线电快照（每步由 `sync_wireless_mac_nodes` 更新；`computeRxPower` 读它）。
    pub(super) state: NodeState,
    /// 当前正在接收的传输 id（`PhyLayer.receivingSignals` 的单信道特化）；`None` = 空闲。
    pub(super) receiving: Option<u64>,
    /// 是否正在发送（`PhyLayer.isTransmitting` 的单信道特化）。
    pub(super) is_transmitting: bool,
    /// NAV 表：信道名 → 占用到时刻（`MacLayer.navTable`）。
    pub(super) nav_table: BTreeMap<String, f64>,
    /// 本节点成功交付给 MAC 的接收次数（观察面）。
    pub(super) rx_delivered: u64,
    /// 最近一次成功交付的接收记录（观察面；MAC 与应用交付消费）。
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) last_delivery: Option<DeliveredRx>,
    /// MAC 状态（`MacLayer.MacState`）。
    pub(super) mac_state: MacState,
    /// 待发帧队列（`MacLayer.pendingData`）。
    pub(super) pending_data: VecDeque<MacFrame>,
    /// 发送端帧序号计数（`MacLayer.sequenceCounter`；入队后自增）。
    pub(super) sequence_counter: u32,
    /// 当前正在发送的数据帧（`MacLayer.dataFrameInProgress`）。
    pub(super) data_frame_in_progress: Option<MacFrame>,
    /// 当前尝试的帧与退避/重试状态（`MacLayer.ProcessingMacFrame`）。
    pub(super) processing_frame: Option<ProcessingMacFrame>,
    /// 网络层去重表：`src → 已见最大 seq`（`NetworkLayer.seenPackets`，只对有数据的 DATA 帧更新）。
    pub(super) seen_packets: BTreeMap<String, u32>,
}

/// 一条已排程事件（节点、注册代次与单一 `Event` 载荷）。
/// 作为最小堆元素：按 `(time, 插入序)` 取最小（`Ord` 反转成 max-heap 语义）。
#[derive(Debug, Clone)]
struct ScheduledEvent {
    time: EventTime,
    order: u64,
    node_id: Arc<str>,
    generation: u64,
    event: Event,
}

impl PartialEq for ScheduledEvent {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for ScheduledEvent {}

impl PartialOrd for ScheduledEvent {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ScheduledEvent {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .time
            .cmp(&self.time)
            .then_with(|| other.order.cmp(&self.order))
    }
}

/// 事件时钟时间键：`total_cmp` 总序（`NaN` 排最后、`-0.0 < +0.0`），可直接做 `BTreeMap` 键。
/// `PartialEq` 与 `Ord` 同用 `total_cmp`：`NaN == NaN`、`-0.0 != +0.0`。
#[derive(Debug, Clone, Copy)]
struct EventTime(f64);

impl PartialEq for EventTime {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for EventTime {}

impl PartialOrd for EventTime {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for EventTime {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

/// 应用层异步动作（`WirelessMacControl` 事件循环不具备 `Simulator` 访问权 ⇒ 入 outbox，
/// 由 `Simulator::advance_wireless_mac_events` 在 `advance_to` 结束后按入队顺序执行）。
#[derive(Debug, Clone)]
enum AppAction {
    /// RSU 收到 BSM：`deliver_bsm`（按到达序自增序号并入缓存，`receive_time` 已在到达时刻写入）。
    DeliverBsm(Bsm),
    /// OBU 收到 VSL：`deliver_vsl_downlink`（入区 apply / 区外 clear 语义）。
    DeliverVsl { vehicle_id: String, limit_kmh: f64 },
    /// OBU 10 Hz 回调 `checkAndClearExpiredVsl`（由 `Event::ObuBsm` 触发）。
    CheckClearVsl { vehicle_id: String },
    /// RSU VSL 入队记账（`updateAndBroadcastVsl:128`：入队时刻回写 has_broadcast/last_kmh/last_time）。
    RsuBroadcast { time: f64, kmh: f64 },
}

/// 每步同步的车辆应用快照（OBU BSM 负载中不重复 `MacNode.state` 的坐标/速度分量：
/// `x/y/vx/vy` 直接取 `MacNode.state`，本结构只存应用层字段）。
#[derive(Debug, Clone)]
struct BsmSnapshot {
    speed_ms: f64,
    heading: f64,
    accel: f64,
    /// 车辆当前是否在 VSL 有效区（`Simulator::in_vsl_zone`）。
    in_vsl_zone: bool,
    /// 该车 OBU 当前是否持有限速状态（`phy_vsl.current_vsl_limit_kmh.is_some()`）。
    has_vsl_limit: bool,
}

/// `phy_mac` 只读统计面（`Simulator::phy_mac_stats` 返回值；非 `phy_mac` 模式返回 `None`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhyMacStats {
    /// 成功入队的数据帧数（应用层 BSM/VSL；测试直入队钩子同计）。
    pub enqueued: u64,
    /// 重试耗尽被丢弃的帧数（`MacLayer.scheduleBackoff`）。
    pub dropped_retry_exhausted: u64,
    /// PHY 开始发送次数（含 RTS/CTS/ACK 与重传）。
    pub tx_started: u64,
    /// `onRxStart` 因已在接收（同信道）失败次数。
    pub rx_busy: u64,
    /// `onRxStart` 因 `rxPower < sensitivity` 失败次数。
    pub rx_below_sensitivity: u64,
    /// `onRxEnd` 因 `SIR < minSIR` 失败次数。
    pub rx_sir_fail: u64,
    /// 交付给应用层并入 RSU 缓存的 BSM 条数（`NetworkLayer` 去重后）。
    pub rx_delivered_rsu_bsm: u64,
    /// 交付给 OBU 应用层的 VSL 消息条数（`NetworkLayer` 去重后）。
    pub rx_delivered_obu_vsl: u64,
    /// NAV 表成功写入次数（`updateAllNAV` 可达节点）。
    pub nav_updates: u64,
    /// DIFS/退避因 NAV 未到期而推迟的次数。
    pub defer_nav: u64,
    /// DIFS/退避因物理载波/收发占用而推迟的次数。
    pub defer_busy: u64,
}

impl WirelessMacControl {
    /// `phy_mac` 只读统计（非激活模式返回 `None`）。
    pub(super) fn stats(&self) -> Option<PhyMacStats> {
        if !self.is_active() {
            return None;
        }
        let c = &self.channel.counters;
        Some(PhyMacStats {
            enqueued: c.enqueued,
            dropped_retry_exhausted: c.mac_dropped_retry,
            tx_started: c.tx_started,
            rx_busy: c.rx_busy,
            rx_below_sensitivity: c.rx_below_sensitivity,
            rx_sir_fail: c.rx_sir_fail,
            rx_delivered_rsu_bsm: c.rx_delivered_rsu_bsm,
            rx_delivered_obu_vsl: c.rx_delivered_obu_vsl,
            nav_updates: c.nav_updates,
            defer_nav: c.defer_nav,
            defer_busy: c.defer_busy,
        })
    }
}

/// M3 无线通信状态（`Simulator` 持有；`reset()` 整机重建自动复位）。非 `PhyMac` 构造为空壳
/// （`mode` 记 `Ideal`/`Phy`，零节点、零事件、零 RNG 消费）。
pub(super) struct WirelessMacControl {
    mode: WirelessMode,
    /// 独立无线随机流（`LS_WIRELESS_SEED`）；不读 `Simulator.rng`，也不与 M2 的 `WirelessControl.rng` 共用。
    rng: u64,
    /// 事件队列：键 `(事件时刻, 插入序)`（确定性 tie）。
    events: BinaryHeap<ScheduledEvent>,
    next_order: u64,
    /// 当前注册节点（查询用快速哈希表；遍历顺序见 `node_order`，按 id 字典序）。
    nodes: NodeMap,
    /// 节点 id 的字典序排列（维持原 `BTreeMap` 迭代顺序：广播/NAV 顺序与 RNG 消费顺序依赖它）。
    node_order: Vec<Arc<str>>,
    next_generation: u64,
    /// 累计已派发拍数（两流合计 / BSM 请求 / VSL 周期拍）与 alive 守卫丢弃数。
    mac_tick_events: u64,
    bsm_request_events: u64,
    vsl_tick_events: u64,
    dropped_events: u64,
    /// 测试观察：实际派发顺序 `(time, node_id, kind)`（仅测试构建记录）。
    #[cfg(test)]
    trace: Vec<(f64, String, EventKind)>,
    /// 通信事件时钟当前时刻（`CommClock.currentTime`）：最近一次被派发事件的事件时刻；
    /// 无事件时保持 0.0，`reset()` 重建自动清零。与交通时钟独立。
    last_event_time: f64,
    /// 共享信道状态（活跃传输表、阴影缓存、失败原因计数）。
    channel: ChannelState,
    /// 应用层异步动作 outbox（`Simulator::advance_wireless_mac_events` 在步末排空）。
    app_actions: Vec<AppAction>,
    /// 每步 OBU 应用快照（`Simulator::sync_wireless_mac_nodes` 每步重建）。
    bsm_snapshots: BTreeMap<String, BsmSnapshot>,
    /// RSU 目标限速（`RSUAppLayer.targetSpeedLimitKmh`；`None` = 未提交）。
    rsu_target_kmh: Option<f64>,
    /// RSU 所在路网有 VSL 有效区（由 `VslControl::has_zone` 派生，M3 不再自行重算判据）。
    rsu_vsl_zone_present: bool,
}

impl WirelessMacControl {
    /// 构造空底座：`mode`/`seed` 来自 `SimConfig`（与 `WirelessControl::new` 同源）。
    pub(super) fn new(mode: WirelessMode, seed: u64) -> Self {
        Self {
            mode,
            rng: seed,
            events: BinaryHeap::new(),
            next_order: 0,
            nodes: NodeMap::default(),
            node_order: Vec::new(),
            next_generation: 0,
            mac_tick_events: 0,
            bsm_request_events: 0,
            vsl_tick_events: 0,
            dropped_events: 0,
            #[cfg(test)]
            trace: Vec::new(),
            last_event_time: 0.0,
            channel: ChannelState::default(),
            app_actions: Vec::new(),
            bsm_snapshots: BTreeMap::new(),
            rsu_target_kmh: None,
            rsu_vsl_zone_present: false,
        }
    }

    /// 是否处于 `phy_mac` 模式（步内热路径上的唯一开关判定；`Ideal`/`Phy` 恒 false）。
    pub(super) fn is_active(&self) -> bool {
        self.mode == WirelessMode::PhyMac
    }

    /// 最近一次通信事件时刻（`CommClock.getLastEventTime()` 等价）；无事件时为 0.0。
    pub(super) fn last_event_time(&self) -> f64 {
        self.last_event_time
    }

    /// 独立均匀数 `[0, 1)`（`super::lcg` 原始值；同 Java `Math.random()` 半开区间）。
    fn next_unit(&mut self) -> f64 {
        super::lcg(&mut self.rng)
    }

    /// MAC tick 首拍偏移 `[0, 0.005)`（`NodeV2X.java:154` 的 `Math.random() * 0.005`）。
    fn next_tick_offset(&mut self) -> f64 {
        self.next_unit() * MAC_TICK_OFFSET_SECS
    }

    /// 照 `CommClock.schedulePeriodic:41-52` 排一条周期事件：`start >= end_time` 不排（`:42-44`）；
    /// 触发后由 [`Self::advance_to`] 按 `time + period` 续排。
    fn schedule_periodic(&mut self, node_id: Arc<str>, generation: u64, event: Event, start: f64, end_time: f64) {
        // 同 Java `if (startTime >= endTime) return;`（用 `!(start < end)` 让 NaN 也拒）。
        if !(start < end_time) {
            return;
        }
        let order = self.next_order;
        self.next_order += 1;
        self.events.push(ScheduledEvent {
            time: EventTime(start),
            order,
            node_id,
            generation,
            event,
        });
    }

    /// 照 `CommClock.scheduleAt` 排一条一次性事件（`CommClock.java:33-39`）：节点未注册则返回 `false`
    /// （不排程）；事件派发时仍按 alive 守卫（代次）检查。
    #[cfg_attr(not(test), allow(dead_code))]
    fn schedule_at(&mut self, node_id: &str, event: Event, time: f64) -> bool {
        let Some((key, node)) = self.nodes.get_key_value(node_id) else {
            return false;
        };
        let key = Arc::clone(key);
        let generation = node.generation;
        let order = self.next_order;
        self.next_order += 1;
        self.events.push(ScheduledEvent {
            time: EventTime(time),
            order,
            node_id: key,
            generation,
            event,
        });
        true
    }

    /// 激活一个新节点并排程它的全部定时流（`NodeV2XRegistry.java:26-70`）：OBU 顺序 = `activate` →
    /// `activate` → `startBSMBroadcast`（`:35-37`）；RSU = `activate` → `startVSLControl` → `activate`
    /// （`:47-51`）。每次 `activate` 消费一次无线 RNG 抽偏移（`NodeV2X.java:154`）⇒ 每新节点 2 次抽样。
    fn activate(&mut self, kind: NodeKind, node_id: String, now: f64, end_time: f64) {
        let generation = self.next_generation;
        self.next_generation += 1;
        let node = MacNode {
            kind,
            generation,
            activate_time: now,
            mac_ticks: [TimerRecord::default(); 2],
            bsm_requests: TimerRecord::default(),
            vsl_ticks: TimerRecord::default(),
            state: NodeState::default(),
            receiving: None,
            is_transmitting: false,
            nav_table: BTreeMap::new(),
            rx_delivered: 0,
            last_delivery: None,
            mac_state: MacState::Idle,
            pending_data: VecDeque::new(),
            sequence_counter: 0,
            data_frame_in_progress: None,
            processing_frame: None,
            seen_packets: BTreeMap::new(),
        };
        let node_key: Arc<str> = Arc::from(node_id.as_str());
        self.nodes.insert(Arc::clone(&node_key), node);
        match self.node_order.binary_search(&node_key) {
            Ok(_) => {}
            Err(pos) => self.node_order.insert(pos, Arc::clone(&node_key)),
        }
        match kind {
            NodeKind::Obu => {
                for stream in 0..2 {
                    let offset = self.next_tick_offset();
                    let event = Event::MacTick { stream };
                    self.schedule_periodic(Arc::clone(&node_key), generation, event, now + offset, end_time);
                }
                self.schedule_periodic(node_key, generation, Event::ObuBsm, now, end_time);
            }
            NodeKind::Rsu => {
                let offset = self.next_tick_offset();
                let event = Event::MacTick { stream: 0 };
                self.schedule_periodic(Arc::clone(&node_key), generation, event, now + offset, end_time);
                self.schedule_periodic(Arc::clone(&node_key), generation, Event::RsuVsl, now, end_time);
                let offset = self.next_tick_offset();
                let event = Event::MacTick { stream: 1 };
                self.schedule_periodic(node_key, generation, event, now + offset, end_time);
            }
        }
    }

    /// 同步节点集（`NodeV2XRegistry.syncFromDirector:26-70`）：`active` 是当前活跃节点（id + 类别，
    /// 按激活顺序给定）；不在其中的已注册节点注销。新节点以 `now` 激活、`end_time` 为周期流排程上界
    /// （`WirelessManager.SIM_END_TIME` = 路网 `end_time`，`Init.java:71` / `SimulationScene.java:240`）。
    pub(super) fn sync(&mut self, active: &[(String, NodeKind)], now: f64, end_time: f64) {
        // 1) 注销不在活跃集的节点（`NodeV2XRegistry.java:53-69`：`deactivate` 后移出 registry）。
        let active_ids: BTreeSet<&str> = active.iter().map(|(id, _)| id.as_str()).collect();
        self.nodes.retain(|id, _| active_ids.contains(id.as_ref()));
        self.node_order.retain(|id| active_ids.contains(id.as_ref()));
        // 2) 新节点按 `active` 给定顺序激活（OBU 在前、RSU 落尾，见 `Simulator::sync_wireless_mac_nodes`）；
        //    同 id 类别变化 = 旧节点注销 + 新节点注册（代次递增，旧代次在途事件按 alive 守卫丢弃）。
        for (id, kind) in active {
            match self.nodes.get(id.as_str()) {
                Some(existing) if existing.kind == *kind => continue,
                Some(_) => {
                    self.nodes.remove(id.as_str());
                    self.node_order.retain(|key| key.as_ref() != id.as_str());
                }
                None => {}
            }
            self.activate(*kind, id.clone(), now, end_time);
        }
    }

    /// 推进事件时钟到 `deadline`：只处理 `event_time < deadline`（严格 `<`，同 `CommClock.runUntil:24-31`），
    /// 同刻按 `(event_time, 插入序)` 派发。alive 守卫（节点仍注册且代次相同）通过才记账/入队并续排
    /// `time + period`；失败则丢弃且不再续排（`CommClock.java:33-52`）。
    pub(super) fn advance_to(&mut self, deadline: f64, end_time: f64) {
        loop {
            let Some(top) = self.events.peek() else {
                break;
            };
            // 严格 `<`（`CommClock.runUntil:25`）；等于 deadline 留待下一步；`NaN` 比较皆假 ⇒ 不派发。
            if !(top.time.0 < deadline) {
                break;
            }
            let event = self.events.pop().expect("checked non-empty");
            let time = event.time.0;
            // `CommClock.runUntil:28`：先更新事件时钟，再 cleanup/task（alive 失败也更新）。
            self.last_event_time = time;
            // `CommClock.runUntil:28`：每个事件任务前执行 `ChannelManager.cleanupAll(currentTime)`
            // （淘汰 `endTime < now` 的活跃传输；`endTime` 是发送者发送结束时刻）。
            self.cleanup_channel(time);
            // alive 守卫：节点已注销或同 id 已重新注册为另一代次 ⇒ 丢弃本事件且不再续排。
            let alive = self
                .nodes
                .get(event.node_id.as_ref())
                .is_some_and(|node| node.generation == event.generation);
            if !alive {
                self.dropped_events += 1;
                continue;
            }
            let ScheduledEvent { node_id, generation, event, .. } = event;
            let period = event.period_secs();
            let repeat_event = period.map(|_| event.clone());
            #[cfg(test)]
            self.trace.push((time, node_id.to_string(), event.kind()));
            match event {
                Event::MacTick { stream } => {
                    if let Some(node) = self.nodes.get_mut(&node_id) {
                        node.mac_ticks[stream].record(time);
                    }
                    self.mac_tick_events += 1;
                    self.tick_mac(&node_id, time);
                }
                Event::ObuBsm => {
                    if let Some(node) = self.nodes.get_mut(&node_id) {
                        node.bsm_requests.record(time);
                    }
                    self.bsm_request_events += 1;
                    self.emit_obu_bsm(&node_id, time);
                }
                Event::RsuVsl => {
                    if let Some(node) = self.nodes.get_mut(&node_id) {
                        node.vsl_ticks.record(time);
                    }
                    self.vsl_tick_events += 1;
                    self.emit_rsu_vsl(&node_id, time);
                }
                Event::TxStart { frame } => self.perform_send_frame(&node_id, time, frame),
                Event::RxStart { tx, receive_end } => self.on_rx_start(&node_id, tx, receive_end),
                Event::RxEnd { tx, rx_power } => self.on_rx_end(&node_id, tx, rx_power, time),
                Event::TxEnd { frame } => self.on_tx_end(&node_id, &frame, time),
                Event::NavUpdate { until } => self.apply_nav(&node_id, until),
                Event::MacDifs { backoff_counter, slot_times_for_difs } => {
                    self.wait_difs(&node_id, time, backoff_counter, slot_times_for_difs);
                }
                Event::MacBackoff { backoff_counter } => {
                    self.mac_backoff_continue(&node_id, time, backoff_counter);
                }
                Event::MacTimeout { cts_path } => self.mac_on_timeout(&node_id, time, cts_path),
                Event::MacSendAck { frame } | Event::MacSendCts { frame } => {
                    self.mac_send_after_sifs(&node_id, time, frame);
                }
                Event::MacSendData => self.mac_send_data_after_cts(&node_id, time),
            }
            // 周期续排：`schedulePeriodic(startTime + interval)`（重复加法同 Java 式）；一次性事件不续排。
            if let (Some(period), Some(repeat_event)) = (period, repeat_event) {
                self.schedule_periodic(node_id, generation, repeat_event, time + period, end_time);
            }
        }
    }
}


#[cfg(test)]
mod tests;
#[cfg(test)]
mod mac_tests;
#[cfg(test)]
mod app_tests;
