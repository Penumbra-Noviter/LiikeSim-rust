//! M3 无线通信（`LS_WIRELESS_MODE=phy_mac`）底座：全节点注册、应用/MAC 定时与通信事件时钟
//! （T-1010 / 批次 229；ADR-31 拟定）。
//!
//! **源码锚（T-1010 范围）**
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
//! **接线状态**：T-1012 已接 MAC 状态机/握手，T-1013 已接应用交付/缓存/去重/统计（见 `app_tests` 与
//! `Simulator::phy_mac_stats`）；T-1010 的每拍请求观察队列已删除（TD-289 / T-1020；应用定时语义由
//! 每节点的 [`TimerRecord`] 保留，生产交付走 `app_actions` outbox）。
//! **默认路径零影响**：仅 `PhyMac` 激活（[`WirelessMacControl::is_active`]）；全部容器 `BTreeMap`/有序
//! `Vec`，不读 `HashMap` 迭代序；本模块 RNG 与 `Simulator.rng` / `WirelessControl.rng` 完全分离。

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use self::channel::{
    ActiveTx, AppContent, CHANNEL_ID, ChannelState, DIFS_SECS, DeliveredRx, FrameType, MacFrame,
    NodeState, ReceiverSelector, SIFS_SECS, SLOT_TIME_SECS,
};
use super::Bsm;
use super::wireless::{BSM_FRAME_BITS, WirelessMode, vsl_frame_bits};
use super::Simulator;

mod channel;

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
/// 结构上不存在「kind 与 payload 不匹配」的非法组合（TD-292b / T-1023）。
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

/// 已注册的无线节点（T-1010 定时/记录；T-1011 起带位置/无线电快照与 PHY 接收/发送/NAV 状态）。
pub(super) struct MacNode {
    /// 节点类别。
    pub(super) kind: NodeKind,
    /// 注册代次：同一 id 重新注册是新代次（旧代次在途事件按 alive 守卫丢弃）。
    generation: u64,
    /// 激活时刻（`syncFromDirector(currentTime)` 的 `currentTime`）；T-1010 消费者仅测试断言
    /// （首拍基准 / `current_time()` 口径），T-1011 起若需复算基线时刻即成为生产读面。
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
    /// 本节点成功交付给 MAC 的接收次数（T-1011 观察面；T-1013 起对外暴露）。
    pub(super) rx_delivered: u64,
    /// 最近一次成功交付的接收记录（T-1011 观察面；T-1012/T-1013 消费）。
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
#[derive(Debug, Clone)]
struct ScheduledEvent {
    node_id: String,
    generation: u64,
    event: Event,
}

/// 事件时钟时间键：`total_cmp` 总序（`NaN` 排最后、`-0.0 < +0.0`），可直接做 `BTreeMap` 键。
/// `PartialEq` 与 `Ord` 同用 `total_cmp`（TD-292a / T-1023）：`NaN == NaN`、`-0.0 != +0.0`。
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
    /// OBU 10 Hz 回调 `checkAndClearExpiredVsl`（由 `EventKind::ObuBsm` 触发）。
    CheckClearVsl { vehicle_id: String },
    /// RSU VSL 入队记账（`updateAndBroadcastVsl:128`：入队时刻回写 has_broadcast/last_kmh/last_time）。
    RsuBroadcast { time: f64, kmh: f64 },
}

/// 每步同步的车辆应用快照（OBU BSM 负载中不重复 `MacNode.state` 的坐标/速度分量：
/// `x/y/vx/vy` 直接取 `MacNode.state`，本结构只存应用层字段，TD-292c / T-1023）。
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
    events: BTreeMap<(EventTime, u64), ScheduledEvent>,
    next_order: u64,
    /// 当前注册节点（按 id 字典序）。
    nodes: BTreeMap<String, MacNode>,
    next_generation: u64,
    /// 累计已派发拍数（两流合计 / BSM 请求 / VSL 周期拍）与 alive 守卫丢弃数。
    mac_tick_events: u64,
    bsm_request_events: u64,
    vsl_tick_events: u64,
    dropped_events: u64,
    /// 测试观察：实际派发顺序 `(time, node_id, kind)`（仅测试构建记录）。
    #[cfg(test)]
    trace: Vec<(f64, String, EventKind)>,
    /// 共享信道状态（T-1011：活跃传输表、阴影缓存、失败原因计数）。
    channel: ChannelState,
    /// 应用层异步动作 outbox（T-1013；`Simulator::advance_wireless_mac_events` 在步末排空）。
    app_actions: Vec<AppAction>,
    /// 每步 OBU 应用快照（T-1013；`Simulator::sync_wireless_mac_nodes` 每步重建）。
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
            events: BTreeMap::new(),
            next_order: 0,
            nodes: BTreeMap::new(),
            next_generation: 0,
            mac_tick_events: 0,
            bsm_request_events: 0,
            vsl_tick_events: 0,
            dropped_events: 0,
            #[cfg(test)]
            trace: Vec::new(),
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
    fn schedule_periodic(&mut self, node_id: String, generation: u64, event: Event, start: f64, end_time: f64) {
        // 同 Java `if (startTime >= endTime) return;`（用 `!(start < end)` 让 NaN 也拒）。
        if !(start < end_time) {
            return;
        }
        let order = self.next_order;
        self.next_order += 1;
        self.events.insert((EventTime(start), order), ScheduledEvent { node_id, generation, event });
    }

    /// 照 `CommClock.scheduleAt` 排一条一次性事件（`CommClock.java:33-39`）：节点未注册则返回 `false`
    /// （不排程）；事件派发时仍按 alive 守卫（代次）检查。
    #[cfg_attr(not(test), allow(dead_code))]
    fn schedule_at(&mut self, node_id: &str, event: Event, time: f64) -> bool {
        let Some(generation) = self.nodes.get(node_id).map(|node| node.generation) else {
            return false;
        };
        let order = self.next_order;
        self.next_order += 1;
        self.events.insert(
            (EventTime(time), order),
            ScheduledEvent { node_id: node_id.to_string(), generation, event },
        );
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
        self.nodes.insert(node_id.clone(), node);
        match kind {
            NodeKind::Obu => {
                for stream in 0..2 {
                    let offset = self.next_tick_offset();
                    let event = Event::MacTick { stream };
                    self.schedule_periodic(node_id.clone(), generation, event, now + offset, end_time);
                }
                self.schedule_periodic(node_id, generation, Event::ObuBsm, now, end_time);
            }
            NodeKind::Rsu => {
                let offset = self.next_tick_offset();
                let event = Event::MacTick { stream: 0 };
                self.schedule_periodic(node_id.clone(), generation, event, now + offset, end_time);
                self.schedule_periodic(node_id.clone(), generation, Event::RsuVsl, now, end_time);
                let offset = self.next_tick_offset();
                let event = Event::MacTick { stream: 1 };
                self.schedule_periodic(node_id, generation, event, now + offset, end_time);
            }
        }
    }

    /// 同步节点集（`NodeV2XRegistry.syncFromDirector:26-70`）：`active` 是当前活跃节点（id + 类别，
    /// 按激活顺序给定）；不在其中的已注册节点注销。新节点以 `now` 激活、`end_time` 为周期流排程上界
    /// （`WirelessManager.SIM_END_TIME` = 路网 `end_time`，`Init.java:71` / `SimulationScene.java:240`）。
    pub(super) fn sync(&mut self, active: &[(String, NodeKind)], now: f64, end_time: f64) {
        // 1) 注销不在活跃集的节点（`NodeV2XRegistry.java:53-69`：`deactivate` 后移出 registry）。
        let active_ids: BTreeSet<&str> = active.iter().map(|(id, _)| id.as_str()).collect();
        self.nodes.retain(|id, _| active_ids.contains(id.as_str()));
        // 2) 新节点按 `active` 给定顺序激活（OBU 在前、RSU 落尾，见 `Simulator::sync_wireless_mac_nodes`）；
        //    同 id 类别变化 = 旧节点注销 + 新节点注册（代次递增，旧代次在途事件按 alive 守卫丢弃）。
        for (id, kind) in active {
            match self.nodes.get(id) {
                Some(existing) if existing.kind == *kind => continue,
                Some(_) => {
                    self.nodes.remove(id);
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
            let Some((&(event_time, _order), _)) = self.events.first_key_value() else {
                break;
            };
            // 严格 `<`（`CommClock.runUntil:25`）；等于 deadline 留待下一步；`NaN` 比较皆假 ⇒ 不派发。
            if !(event_time.0 < deadline) {
                break;
            }
            let ((time, _order), event) = self.events.pop_first().expect("checked non-empty");
            let time = time.0;
            // `CommClock.runUntil:28`：每个事件任务前执行 `ChannelManager.cleanupAll(currentTime)`
            // （淘汰 `endTime < now` 的活跃传输；`endTime` 是发送者发送结束时刻）。
            self.cleanup_channel(time);
            // alive 守卫：节点已注销或同 id 已重新注册为另一代次 ⇒ 丢弃本事件且不再续排。
            let alive = self
                .nodes
                .get(&event.node_id)
                .is_some_and(|node| node.generation == event.generation);
            if !alive {
                self.dropped_events += 1;
                continue;
            }
            let ScheduledEvent { node_id, generation, event } = event;
            let period = event.period_secs();
            let repeat_event = period.map(|_| event.clone());
            #[cfg(test)]
            self.trace.push((time, node_id.clone(), event.kind()));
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

impl WirelessMacControl {
    /// 独立均匀整数 `[0, bound)`（`ThreadLocalRandom.nextInt(bound)` 的确定性同分布替身）。
    fn next_int(&mut self, bound: u32) -> u32 {
        if bound <= 1 {
            return 0;
        }
        let u = self.next_unit();
        ((u * bound as f64).floor() as u32).min(bound - 1)
    }

    /// `MacLayer.enqueueDataFrame`（`MacLayer.java:41-47`）：分配节点序号、构造 DATA 帧并追加到队列。
    /// T-1012 由测试驱动；T-1013 应用层（BSM/VSL）接线后去掉过渡 `allow`。
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn enqueue_data_frame(
        &mut self,
        node_id: &str,
        receiver: ReceiverSelector,
        size_bits: u32,
    ) -> Option<u32> {
        self.enqueue_app_frame(node_id, receiver, size_bits, None)
    }

    /// `NetworkLayer.broadcastPacket → MacLayer.enqueueDataFrame`：分配节点序号、构造 DATA 帧、
    /// 附应用载荷并入队；`enqueued` 计数 +1。
    fn enqueue_app_frame(
        &mut self,
        node_id: &str,
        receiver: ReceiverSelector,
        size_bits: u32,
        payload: Option<AppContent>,
    ) -> Option<u32> {
        let node = self.nodes.get_mut(node_id)?;
        let seq = node.sequence_counter;
        node.sequence_counter = node.sequence_counter.wrapping_add(1);
        let mut frame = MacFrame::new(FrameType::Data, node_id, receiver, size_bits, seq);
        frame.payload = payload;
        node.pending_data.push_back(frame);
        self.channel.counters.enqueued += 1;
        Some(seq)
    }

    /// OBU 10 Hz 回调：先 `checkAndClearExpiredVsl`（出区且持限速时记一次清出动作），再
    /// `BSMMessage.sendBSMMessage` 入队广播帧（1872 bit = `BSM_FRAME_BITS`；负载字段取本步快照）。
    fn emit_obu_bsm(&mut self, node_id: &str, time: f64) {
        let Some(snap) = self.bsm_snapshots.get(node_id).cloned() else { return };
        let Some(state) = self.nodes.get(node_id).map(|node| node.state) else { return };
        if !snap.in_vsl_zone && snap.has_vsl_limit {
            self.app_actions.push(AppAction::CheckClearVsl { vehicle_id: node_id.to_string() });
        }
        let bsm = Bsm {
            sequence: 0,
            vehicle_id: node_id.to_string(),
            generation_time: time,
            receive_time: time,
            x: state.x,
            y: state.y,
            speed_ms: snap.speed_ms,
            vx: state.vx,
            vy: state.vy,
            heading: snap.heading,
            accel: snap.accel,
        };
        self.enqueue_app_frame(
            node_id,
            ReceiverSelector::Broadcast,
            BSM_FRAME_BITS as u32,
            Some(AppContent::Bsm(bsm)),
        );
    }

    /// RSU 1 Hz 回调（`RSUAppLayer.updateAndBroadcastVsl:122-131`）：目标限速存在且 VSL 有效区
    /// 非空才入队一帧广播（帧长 = `vsl_frame_bits(target)`）；同时记录入队记账动作。
    fn emit_rsu_vsl(&mut self, node_id: &str, time: f64) {
        if self.nodes.get(node_id).map(|n| n.kind) != Some(NodeKind::Rsu) {
            return;
        }
        let Some(target_kmh) = self.rsu_target_kmh else { return };
        if !self.rsu_vsl_zone_present {
            return;
        }
        let bits = vsl_frame_bits(target_kmh) as u32;
        if self
            .enqueue_app_frame(
                node_id,
                ReceiverSelector::Broadcast,
                bits,
                Some(AppContent::Vsl { limit_kmh: target_kmh }),
            )
            .is_some()
        {
            self.app_actions.push(AppAction::RsuBroadcast { time, kmh: target_kmh });
        }
    }

    /// `NetworkLayer.handleIncoming`（`NetworkLayer.java:82-106`）：`seenPackets` 以 `(src, seq)`
    /// 去重（`src` 不存在首见接收；已有且 `max >= seq` 丢弃）；通过后按节点类别交付应用层。
    fn network_handle_incoming(&mut self, node_id: &str, frame: &MacFrame, time: f64) {
        let Some(node) = self.nodes.get_mut(node_id) else { return };
        if node.seen_packets.get(&frame.sender_id).is_some_and(|&max| max >= frame.sequence) {
            return;
        }
        node.seen_packets.insert(frame.sender_id.clone(), frame.sequence);
        let kind = node.kind;
        let Some(payload) = frame.payload.clone() else { return };
        match (kind, payload) {
            (NodeKind::Rsu, AppContent::Bsm(mut bsm)) => {
                bsm.receive_time = time;
                self.channel.counters.rx_delivered_rsu_bsm += 1;
                self.app_actions.push(AppAction::DeliverBsm(bsm));
            }
            (NodeKind::Obu, AppContent::Vsl { limit_kmh }) => {
                self.channel.counters.rx_delivered_obu_vsl += 1;
                self.app_actions.push(AppAction::DeliverVsl {
                    vehicle_id: node_id.to_string(),
                    limit_kmh,
                });
            }
            _ => {}
        }
    }

    /// 信道忙导致的 DIFS/退避推迟：NAV 未到期计 `defer_nav`，其余（载波/收发）计 `defer_busy`。
    fn note_defer(&mut self, node_id: &str, time: f64) {
        let nav_until = self
            .nodes
            .get(node_id)
            .and_then(|n| n.nav_table.get(CHANNEL_ID).copied())
            .unwrap_or(0.0);
        if time < nav_until {
            self.channel.counters.defer_nav += 1;
        } else {
            self.channel.counters.defer_busy += 1;
        }
    }

    /// `MacLayer.createRtsFrame`（`MacLayer.java:49-54`）：160 bit、序号沿用 DATA 帧。
    fn create_rts_frame(owner_id: &str, data: &MacFrame) -> MacFrame {
        MacFrame::new(FrameType::Rts, owner_id, data.receiver.clone(), 160, data.sequence)
    }

    /// `MacLayer.tick`（`MacLayer.java:56-81`）：仅 `IDLE` 且队列非空时启动一次 DIFS/退避。
    pub(super) fn tick_mac(&mut self, node_id: &str, current_time: f64) {
        let Some(node) = self.nodes.get(node_id) else { return };
        if node.mac_state != MacState::Idle || node.pending_data.is_empty() {
            return;
        }
        let data = node.pending_data.front().cloned().expect("non-empty");
        let phy_rate = node.state.radio.phy_rate_bps;
        let is_unicast = matches!(data.receiver, ReceiverSelector::Unicast(_));
        if is_unicast && data.size_bits > RTS_CTS_THRESHOLD_BITS {
            let rts = Self::create_rts_frame(node_id, &data);
            let tx_time = rts.size_bits as f64 / phy_rate;
            let response_time = RESPONSE_FRAME_SIZE_BITS / phy_rate;
            let margin = MIN_TIMEOUT_GUARD_SECS.max(TIMEOUT_GUARD_FRACTION * tx_time);
            let timeout = tx_time + SIFS_SECS + response_time + margin;
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.data_frame_in_progress = Some(data);
                node.processing_frame = Some(ProcessingMacFrame::new(rts, timeout, 0.0, false, false));
            }
            self.schedule_backoff(node_id, current_time, true);
            return;
        }
        let tx_time = data.size_bits as f64 / phy_rate;
        let response_time = RESPONSE_FRAME_SIZE_BITS / phy_rate;
        let margin = MIN_TIMEOUT_GUARD_SECS.max(TIMEOUT_GUARD_FRACTION * tx_time);
        let timeout = tx_time + SIFS_SECS + response_time + margin;
        let is_broadcast = !is_unicast;
        if let Some(node) = self.nodes.get_mut(node_id) {
            let data_frame = node.pending_data.front().cloned().expect("non-empty");
            node.data_frame_in_progress = Some(data);
            node.processing_frame =
                Some(ProcessingMacFrame::new(data_frame, 0.0, timeout, is_broadcast, false));
        }
        self.schedule_backoff(node_id, current_time, true);
    }

    /// `MacLayer.scheduleBackoff`（`MacLayer.java:205-221`）：重试耗尽 ⇒ 按 sequence 丢帧并清引用
    /// （源码不重置 `macState`）；否则按 CW 公式抽退避计数并进入 DIFS 等待。
    fn schedule_backoff(&mut self, node_id: &str, start_time: f64, is_start: bool) {
        let Some((retry_count, limit, seq)) = self
            .nodes
            .get(node_id)
            .and_then(|n| n.processing_frame.as_ref())
            .map(|pf| (pf.retry_count, pf.retry_limit(), pf.frame.sequence))
        else {
            return;
        };
        if retry_count >= limit {
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.pending_data.retain(|f| f.sequence != seq);
                node.data_frame_in_progress = None;
                node.processing_frame = None;
            }
            self.channel.counters.mac_dropped_retry += 1;
            return;
        }
        let cw = if is_start {
            CW_MIN
        } else {
            let shift = retry_count.min(20);
            (((CW_MIN as u64 + 1) << shift).saturating_sub(1)).min(CW_MAX as u64) as u32
        };
        let counter = self.next_int(cw + 1);
        if let Some(node) = self.nodes.get_mut(node_id) {
            if let Some(pf) = node.processing_frame.as_mut() {
                pf.current_cw = cw;
            }
            node.mac_state = MacState::DifsWait;
        }
        self.wait_difs(node_id, start_time, counter, 0.0);
    }

    /// `MacLayer.waitDIFS`（`MacLayer.java:223-239`）：逐 slot 累计到 DIFS；信道忙则每 slot 重试且
    /// `slotTimesForDifs` 归零。
    fn wait_difs(
        &mut self,
        node_id: &str,
        current_time: f64,
        backoff_counter: u32,
        slot_times_for_difs: f64,
    ) {
        if self.is_channel_idle(node_id, current_time) {
            if slot_times_for_difs < DIFS_SECS - SLOT_TIME_SECS {
                let next = current_time + SLOT_TIME_SECS;
                let event = Event::MacDifs {
                    backoff_counter,
                    slot_times_for_difs: slot_times_for_difs + SLOT_TIME_SECS,
                };
                self.schedule_at(node_id, event, next);
            } else if slot_times_for_difs < DIFS_SECS {
                let next = current_time + DIFS_SECS - slot_times_for_difs;
                let event = Event::MacDifs {
                    backoff_counter,
                    slot_times_for_difs: slot_times_for_difs + SLOT_TIME_SECS,
                };
                self.schedule_at(node_id, event, next);
            } else {
                if let Some(node) = self.nodes.get_mut(node_id) {
                    node.mac_state = MacState::Backoff;
                }
                self.countdown_backoff(node_id, current_time, backoff_counter);
            }
        } else {
            self.note_defer(node_id, current_time);
            let next = current_time + SLOT_TIME_SECS;
            let event = Event::MacDifs { backoff_counter, slot_times_for_difs: 0.0 };
            self.schedule_at(node_id, event, next);
        }
    }

    /// `MacLayer.countdownBackoff`（`MacLayer.java:241-287`）：空闲才递减；计数为 0 时发帧，
    /// 广播立即出队并清引用，非广播安排超时任务；忙则回 `DIFS_WAIT` 保留计数。
    fn countdown_backoff(&mut self, node_id: &str, current_time: f64, backoff_counter: u32) {
        if self.is_channel_idle(node_id, current_time) {
            if backoff_counter > 0 {
                let next = current_time + SLOT_TIME_SECS;
                self.schedule_at(
                    node_id,
                    Event::MacBackoff { backoff_counter: backoff_counter - 1 },
                    next,
                );
            } else {
                let Some(pf) = self.nodes.get(node_id).and_then(|n| n.processing_frame.clone())
                else {
                    return;
                };
                if let Some(node) = self.nodes.get_mut(node_id) {
                    node.mac_state = MacState::Transmitting;
                }
                let sent = self.send_frame(node_id, current_time, pf.frame.clone());
                if !pf.is_data_broadcast {
                    if sent {
                        let timeout = current_time + pf.timeout_duration();
                        self.schedule_at(
                            node_id,
                            Event::MacTimeout { cts_path: false },
                            timeout,
                        );
                    }
                } else if let Some(node) = self.nodes.get_mut(node_id) {
                    if !node.pending_data.is_empty() {
                        node.pending_data.pop_front();
                    }
                    node.data_frame_in_progress = None;
                    node.processing_frame = None;
                }
            }
        } else {
            self.note_defer(node_id, current_time);
            let next = current_time + SLOT_TIME_SECS;
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.mac_state = MacState::DifsWait;
            }
            let event = Event::MacDifs { backoff_counter, slot_times_for_difs: 0.0 };
            self.schedule_at(node_id, event, next);
        }
    }

    /// `countdownBackoff` 续拍回调（`MacLayer.java:245-251`）：`processingFrame == null ⇒ IDLE`。
    fn mac_backoff_continue(&mut self, node_id: &str, time: f64, backoff_counter: u32) {
        let Some(node) = self.nodes.get(node_id) else { return };
        if node.processing_frame.is_none() {
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.mac_state = MacState::Idle;
            }
            return;
        }
        self.countdown_backoff(node_id, time, backoff_counter);
    }

    /// MAC 发送超时任务（`MacLayer.java:185-193` 的 CTS 路径 / `:262-273` 的 RTS、DATA 路径）。
    fn mac_on_timeout(&mut self, node_id: &str, time: f64, cts_path: bool) {
        let Some(node) = self.nodes.get(node_id) else { return };
        let has_pf = node.processing_frame.is_some();
        if cts_path {
            if !has_pf {
                if let Some(node) = self.nodes.get_mut(node_id) {
                    node.mac_state = MacState::Idle;
                }
                return;
            }
            if node.mac_state == MacState::WaitAck {
                let data = node.data_frame_in_progress.clone();
                if let (Some(data), Some(node)) = (data, self.nodes.get_mut(node_id)) {
                    if let Some(pf) = node.processing_frame.as_mut() {
                        pf.is_cts_received = false;
                        pf.frame = Self::create_rts_frame(node_id, &data);
                    }
                }
                self.schedule_backoff(node_id, time, false);
            }
            return;
        }
        let Some(pf) = node.processing_frame.as_ref() else { return };
        let frame_type = pf.frame.frame_type;
        let state = node.mac_state;
        let retry = (frame_type == FrameType::Rts && state == MacState::WaitCts)
            || (frame_type == FrameType::Data && state == MacState::WaitAck);
        if retry {
            if let Some(node) = self.nodes.get_mut(node_id) {
                if let Some(pf) = node.processing_frame.as_mut() {
                    pf.retry_count += 1;
                }
            }
            self.schedule_backoff(node_id, time, false);
        }
    }

    /// SIFS 到点发 ACK/CTS（`MacLayer.java:112-117,148-153`）：先置 `TRANSMITTING` 再 `phy.send`。
    fn mac_send_after_sifs(&mut self, node_id: &str, time: f64, frame: MacFrame) {
        if let Some(node) = self.nodes.get_mut(node_id) {
            node.mac_state = MacState::Transmitting;
        }
        self.send_frame(node_id, time, frame);
    }

    /// CTS 到达后 SIFS 到点发 DATA 并安排 ACK 超时（`MacLayer.java:175-194`）。
    fn mac_send_data_after_cts(&mut self, node_id: &str, time: f64) {
        if let Some(node) = self.nodes.get_mut(node_id) {
            node.mac_state = MacState::Transmitting;
        }
        let Some(pf) = self.nodes.get(node_id).and_then(|n| n.processing_frame.clone()) else {
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.mac_state = MacState::Idle;
            }
            return;
        };
        let timeout = time + pf.data_timeout_duration;
        if self.send_frame(node_id, time, pf.frame.clone()) {
            self.schedule_at(node_id, Event::MacTimeout { cts_path: true }, timeout);
        }
    }

    /// `MacLayer.isChannelIdle`（`MacLayer.java:328-332`）：物理载波空闲 + 不在收发 + `time >= navTable`。
    fn is_channel_idle(&mut self, node_id: &str, time: f64) -> bool {
        let Some(node) = self.nodes.get(node_id) else { return false };
        let receiving = node.receiving.is_some();
        let transmitting = node.is_transmitting;
        let nav = node.nav_table.get(CHANNEL_ID).copied().unwrap_or(0.0);
        let phy_idle = self.is_physical_carrier_idle_at(node_id, time) && !receiving && !transmitting;
        phy_idle && time >= nav
    }

    /// `MacLayer.onReceive`（`MacLayer.java:83-104`）：按帧类型分派。
    fn mac_on_receive(&mut self, node_id: &str, frame: &MacFrame, processing_time: f64) {
        match frame.frame_type {
            FrameType::Data => self.handle_data_frame(node_id, frame, processing_time),
            FrameType::Ack => self.handle_ack_frame(node_id, frame, processing_time),
            FrameType::Rts => self.handle_rts_frame(node_id, frame, processing_time),
            FrameType::Cts => self.handle_cts_frame(node_id, frame, processing_time),
        }
    }

    /// `MacLayer.handleDataFrame`（`:106-123`）：单播 DATA ⇒ `SIFS_WAIT` 并 SIFS 后回 ACK；
    /// 网络层交付在 T-1013 接入（本票只记 `channel::on_mac_receive` 的观察面）。
    fn handle_data_frame(&mut self, node_id: &str, frame: &MacFrame, processing_time: f64) {
        if !frame.receiver.receives(&frame.sender_id, node_id) {
            return;
        }
        if matches!(frame.receiver, ReceiverSelector::Unicast(_)) {
            // 源码 `new MacFrame(owner, Unicast(frame.getSender()), ACK, null, 160)` 未设 sequence
            // ⇒ ACK sequence = 0（`MacLayer.java:110`）；仅首帧（seq 0）能通过发送端 seq 匹配。
            let ack = MacFrame::new(
                FrameType::Ack,
                node_id,
                ReceiverSelector::Unicast(frame.sender_id.clone()),
                160,
                0,
            );
            let send_ack_time = processing_time + SIFS_SECS;
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.mac_state = MacState::SifsWait;
            }
            self.schedule_at(node_id, Event::MacSendAck { frame: ack }, send_ack_time);
        }
        // `MacLayer.handleDataFrame:119-121`：`frame.getPacket() != null ⇒ networkLayer.handleIncoming`。
        self.network_handle_incoming(node_id, frame, processing_time);
    }

    /// `MacLayer.handleAckFrame`（`:125-140`）。
    fn handle_ack_frame(&mut self, node_id: &str, frame: &MacFrame, processing_time: f64) {
        let Some(node) = self.nodes.get(node_id) else { return };
        let Some(data) = node.data_frame_in_progress.as_ref() else { return };
        if !(frame.receiver.receives(&frame.sender_id, node_id)
            && node.mac_state == MacState::WaitAck
            && data.sequence == frame.sequence)
        {
            return;
        }
        if node.processing_frame.is_none() {
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.mac_state = MacState::Idle;
            }
            return;
        }
        if let Some(node) = self.nodes.get_mut(node_id) {
            if !node.pending_data.is_empty() {
                node.pending_data.pop_front();
            }
            node.data_frame_in_progress = None;
            node.processing_frame = None;
            node.mac_state = MacState::Idle;
        }
        self.tick_mac(node_id, processing_time);
    }

    /// `MacLayer.handleRtsFrame`（`:142-155`）：IDLE 且是接收者 ⇒ `SIFS_WAIT` 并 SIFS 后回 CTS。
    fn handle_rts_frame(&mut self, node_id: &str, frame: &MacFrame, processing_time: f64) {
        let Some(node) = self.nodes.get(node_id) else { return };
        if !(frame.receiver.receives(&frame.sender_id, node_id) && node.mac_state == MacState::Idle) {
            return;
        }
        let cts = MacFrame::new(
            FrameType::Cts,
            node_id,
            ReceiverSelector::Unicast(frame.sender_id.clone()),
            160,
            frame.sequence,
        );
        let send_cts_time = processing_time + SIFS_SECS;
        if let Some(node) = self.nodes.get_mut(node_id) {
            node.mac_state = MacState::SifsWait;
        }
        self.schedule_at(node_id, Event::MacSendCts { frame: cts }, send_cts_time);
    }

    /// `MacLayer.handleCtsFrame`（`:157-196`）：切到 DATA、重置重试/CW、SIFS 后发 DATA 并安排 ACK 超时。
    fn handle_cts_frame(&mut self, node_id: &str, frame: &MacFrame, processing_time: f64) {
        let Some(node) = self.nodes.get(node_id) else { return };
        let Some(pf) = node.processing_frame.as_ref() else { return };
        if !(frame.sequence == pf.frame.sequence
            && frame.receiver.receives(&frame.sender_id, node_id)
            && node.mac_state == MacState::WaitCts)
        {
            return;
        }
        let Some(data) = node.data_frame_in_progress.clone() else {
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.mac_state = MacState::Idle;
            }
            return;
        };
        let phy_rate = node.state.radio.phy_rate_bps;
        let tx_time = data.size_bits as f64 / phy_rate;
        let response_time = RESPONSE_FRAME_SIZE_BITS / phy_rate;
        let margin = MIN_TIMEOUT_GUARD_SECS.max(TIMEOUT_GUARD_FRACTION * tx_time);
        let timeout = tx_time + SIFS_SECS + response_time + margin;
        let send_data_time = processing_time + SIFS_SECS;
        if let Some(node) = self.nodes.get_mut(node_id) {
            if let Some(pf) = node.processing_frame.as_mut() {
                pf.frame = data;
                if !pf.is_cts_received {
                    pf.is_cts_received = true;
                    pf.retry_count = 0;
                    pf.current_cw = CW_MIN;
                }
                pf.data_timeout_duration = timeout;
            }
            node.mac_state = MacState::SifsWait;
        }
        self.schedule_at(node_id, Event::MacSendData, send_data_time);
    }

    /// `MacLayer.phyChangeState`（`:289-326`）：由 `channel.rs::on_tx_end` 在发送结束时回调。
    fn mac_phy_change_state(&mut self, node_id: &str, frame: &MacFrame, current_time: f64) {
        if !self.nodes.contains_key(node_id) {
            return;
        }
        match frame.frame_type {
            FrameType::Rts => {
                if let Some(node) = self.nodes.get_mut(node_id) {
                    node.mac_state = MacState::WaitCts;
                }
            }
            FrameType::Data => {
                if !matches!(frame.receiver, ReceiverSelector::Unicast(_)) {
                    let should_pop = {
                        let node = &self.nodes[node_id];
                        node.data_frame_in_progress.is_some()
                            && node.pending_data.front().is_some_and(|front| {
                                node.data_frame_in_progress.as_ref().is_some_and(|d| front == d)
                            })
                    };
                    if let Some(node) = self.nodes.get_mut(node_id) {
                        node.mac_state = MacState::Idle;
                        if should_pop {
                            node.pending_data.pop_front();
                        }
                        node.data_frame_in_progress = None;
                        node.processing_frame = None;
                    }
                    self.tick_mac(node_id, current_time);
                } else if let Some(node) = self.nodes.get_mut(node_id) {
                    node.mac_state = MacState::WaitAck;
                }
            }
            FrameType::Ack | FrameType::Cts => {
                if let Some(node) = self.nodes.get_mut(node_id) {
                    node.mac_state = MacState::Idle;
                }
            }
        }
    }
}

impl Simulator {
    /// 每交通步同步无线节点集（`NodeV2XRegistry.syncFromDirector:26-70`）：
    /// 在网且 `params.load_obu` 的车辆（按 id 字典序）→ OBU 节点；启用的 RSU → RSU 节点
    /// （id = `RSU_<rsuNo>`，追加在 OBU 之后，与 Java 的 OBU 遍历 → RSU 遍历同序）。
    pub(super) fn sync_wireless_mac_nodes(&mut self) {
        let mut active: Vec<(String, NodeKind)> = self
            .vehicles
            .iter()
            .filter(|(_, v)| v.params.load_obu)
            .map(|(id, _)| (id.clone(), NodeKind::Obu))
            .collect();
        active.sort_by(|a, b| a.0.cmp(&b.0));
        if let Some(rsu) = self.net.rsu.as_ref().filter(|r| r.enabled) {
            active.push((format!("RSU_{}", rsu.rsu_no), NodeKind::Rsu));
        }
        // 位置/速度/无线电快照（T-1011）：OBU 取当前车辆样本（`x_y`/`heading_radian`/`speed`），
        // RSU 静止（vx = vy = 0，`Node.java:10-11` 默认 0）。节点先 sync（注销/新代次）再写状态。
        let mut states: Vec<(String, NodeState)> = Vec::with_capacity(active.len());
        for (id, kind) in &active {
            match kind {
                NodeKind::Obu => {
                    let Some(sample) = self.vehicle_sample(id) else { continue };
                    let (x, y) = sample.x_y();
                    let heading = sample.heading_radian();
                    let speed = sample.vehicle.speed;
                    states.push((
                        id.clone(),
                        NodeState {
                            x,
                            y,
                            vx: speed * heading.cos(),
                            vy: speed * heading.sin(),
                            radio: sample.vehicle.params.obu_radio,
                        },
                    ));
                }
                NodeKind::Rsu => {
                    let Some(rsu) = self.net.rsu.as_ref().filter(|r| r.enabled) else { continue };
                    states.push((
                        id.clone(),
                        NodeState {
                            x: rsu.x,
                            y: rsu.y,
                            vx: 0.0,
                            vy: 0.0,
                            radio: rsu.radio,
                        },
                    ));
                }
            }
        }
        let now = self.current_time();
        let end_time = self.net.end_time;
        self.wireless_mac.sync(&active, now, end_time);
        for (id, state) in states {
            self.wireless_mac.update_node_state(&id, state);
        }
        // T-1013：每步重建 OBU 应用快照（BSM 负载 / 区位置 / 限速状态）与 RSU 广播参数；
        // 车流观测在步初固定，步内事件循环只读快照。
        let mut snapshots: BTreeMap<String, BsmSnapshot> = BTreeMap::new();
        for (id, kind) in &active {
            if *kind != NodeKind::Obu {
                continue;
            }
            let (zone, has_limit) = match self.vehicles.get(id) {
                Some(v) => (
                    self.in_vsl_zone(v.edge, v.pos),
                    self.vsl.has_phy_vsl_limit(id),
                ),
                None => continue,
            };
            let Some(sample) = self.vehicle_sample(id) else { continue };
            let heading = sample.heading_radian();
            let speed = sample.vehicle.speed;
            snapshots.insert(
                id.clone(),
                BsmSnapshot {
                    speed_ms: speed,
                    heading,
                    accel: sample.vehicle.accel,
                    in_vsl_zone: zone,
                    has_vsl_limit: has_limit,
                },
            );
        }
        self.wireless_mac.bsm_snapshots = snapshots;
        self.wireless_mac.rsu_target_kmh = self.vsl.rsu_speed_limit_kmh;
        self.wireless_mac.rsu_vsl_zone_present = self.vsl.has_zone();
        // 车辆退出（离网或不再装 OBU）⇒ 丢弃逐车 VSL 状态；共享车型上限不主动 clear（原版 deactivate）。
        let vehicles = &self.vehicles;
        self.vsl.retain_phy_vsl(|id| vehicles.get(id).is_some_and(|v| v.params.load_obu));
    }

    /// 推进 `phy_mac` 事件时钟到本步 deadline（`current_time() + dt`，与 `flush_wireless` 同口径）。
    /// 事件循环产生的应用层动作在排空后按入队顺序执行（到达序 = 事件派发序）。
    pub(super) fn advance_wireless_mac_events(&mut self) {
        let deadline = self.current_time() + self.dt;
        let end_time = self.net.end_time;
        self.wireless_mac.advance_to(deadline, end_time);
        let actions = std::mem::take(&mut self.wireless_mac.app_actions);
        for action in actions {
            match action {
                AppAction::DeliverBsm(bsm) => self.deliver_bsm(bsm),
                AppAction::DeliverVsl { vehicle_id, limit_kmh } => {
                    self.deliver_vsl_message(&vehicle_id, limit_kmh);
                }
                AppAction::CheckClearVsl { vehicle_id } => {
                    self.check_and_clear_expired_vsl(&vehicle_id);
                }
                AppAction::RsuBroadcast { time, kmh } => {
                    self.vsl.record_broadcast(time, kmh);
                }
            }
        }
    }

    /// `phy_mac` 只读统计面（`None` = 非 `phy_mac` 模式；读取不改变任何输出）。
    pub fn phy_mac_stats(&self) -> Option<PhyMacStats> {
        self.wireless_mac.stats()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::{Network, RadioConfig};
    use crate::sim::test_support::*;
    use crate::sim::wireless::DEFAULT_WIRELESS_SEED;
    use crate::sim::{Landing, SimConfig, VehicleParams, DEFAULT_SIM_SEED};

    fn active(items: &[(&str, NodeKind)]) -> Vec<(String, NodeKind)> {
        items.iter().map(|(id, k)| (id.to_string(), *k)).collect()
    }

    fn control(seed: u64) -> WirelessMacControl {
        WirelessMacControl::new(WirelessMode::PhyMac, seed)
    }

    /// 直线路 300 m（λ=0 ⇒ 不自然投放，节点集静态可控）+ 可选 RSU + 外部摆车。
    fn mac_net(rsu: Option<(i32, bool)>) -> Network {
        let mut net = straight_net(1, 300.0, 1, 0.0);
        net.end_time = 60.0;
        net.rsu = rsu.map(|(rsu_no, enabled)| crate::network::Rsu {
            name: "RSU_X".to_string(),
            rsu_no,
            x: 0.0,
            y: 0.0,
            radius: 1000.0,
            road_no: 1,
            enabled,
            radio: RadioConfig::default(),
        });
        net
    }

    fn mac_sim(
        rsu: Option<(i32, bool)>,
        vehicles: &[(&str, bool)],
        wireless_seed: u64,
        traffic_seed: u64,
    ) -> Simulator {
        let mut cfg = SimConfig::default();
        cfg.wireless_mode = WirelessMode::PhyMac;
        cfg.wireless_seed = wireless_seed;
        cfg.seed = traffic_seed;
        let mut sim = Simulator::new_with_config(mac_net(rsu), 0.1, &cfg);
        for (id, load_obu) in vehicles {
            let mut params = VehicleParams::default();
            params.load_obu = *load_obu;
            params.obu_radio = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
            sim.insert_external_vehicle(id, &params, Landing::on_road(1, 1, 50.0));
        }
        sim
    }

    #[test]
    fn event_time_equality_matches_total_order() {
        // TD-292a / T-1023：EventTime 的 PartialEq 必须与手写 Ord（total_cmp）一致。
        assert_eq!(EventTime(f64::NAN), EventTime(f64::NAN), "NaN 按 total_cmp 自等");
        assert_ne!(EventTime(-0.0), EventTime(0.0), "total_cmp 区分 -0.0 与 +0.0");
        assert_eq!(EventTime(1.0).cmp(&EventTime(1.0)), Ordering::Equal);
        assert_eq!(EventTime(-0.0).cmp(&EventTime(0.0)), Ordering::Less);
        let mut times = [EventTime(0.0), EventTime(f64::NAN), EventTime(-0.0), EventTime(-1.0)];
        times.sort();
        assert_eq!(times[0], EventTime(-1.0));
        assert_eq!(times[1], EventTime(-0.0));
        assert_eq!(times[2], EventTime(0.0));
        assert_eq!(times[3], EventTime(f64::NAN));
    }

    #[test]
    fn advance_to_uses_strict_less_than_boundary() {
        let mut c = control(7);
        c.sync(&active(&[("v", NodeKind::Obu)]), 0.0, 100.0);
        // 首拍 BSM 在激活时刻 0.0；`event_time < deadline` 在 deadline=0.0 为假 ⇒ 不派发。
        c.advance_to(0.0, 100.0);
        assert_eq!(c.nodes["v"].bsm_requests.count, 0, "event_time == deadline 不得派发（严格 <）");
        assert!(c.trace.is_empty(), "deadline=0.0 不得派发任何事件");
        // deadline 略大于 0（最小正次正规数）：0.0 的 BSM 必须派发；macro tick 偏移 > 0 不派发。
        let tiny = f64::from_bits(1);
        c.advance_to(tiny, 100.0);
        let v = &c.nodes["v"];
        assert_eq!(v.bsm_requests.count, 1, "deadline 略大于 0 ⇒ 0.0 的 BSM 派发恰好一次");
        assert_eq!(v.bsm_requests.first_time, Some(0.0));
        assert_eq!(c.trace.len(), 1, "此时只有 0.0 的 BSM 满足严格 <（MAC 偏移 > tiny）");
        assert_eq!(c.trace[0].2, EventKind::ObuBsm);
    }

    #[test]
    fn same_instant_events_dispatch_in_insertion_order() {
        // 激活顺序即插入序（这里故意倒序传入 "b" → "a"）：同刻 0.0 的 BSM 拍按插入序派发。
        let mut c = control(11);
        c.sync(&active(&[("b", NodeKind::Obu), ("a", NodeKind::Obu)]), 0.0, 100.0);
        c.advance_to(0.0, 100.0);
        assert!(c.trace.is_empty());
        c.advance_to(0.01, 100.0);
        let same_instant_bsms: Vec<&str> = c
            .trace
            .iter()
            .filter(|(t, _, k)| *t == 0.0 && *k == EventKind::ObuBsm)
            .map(|(_, id, _)| id.as_str())
            .collect();
        assert_eq!(same_instant_bsms, vec!["b", "a"], "同刻事件按插入序派发（不是 id 序）");
        c.sync(&active(&[("b", NodeKind::Obu), ("a", NodeKind::Obu), ("c", NodeKind::Obu)]), 0.01, 100.0);
        let before = c.trace.len();
        c.advance_to(0.02, 100.0);
        let new_bsm: Vec<(&str, f64)> = c.trace[before..]
            .iter()
            .filter(|(_, _, k)| *k == EventKind::ObuBsm)
            .map(|(t, id, _)| (id.as_str(), *t))
            .collect();
        assert_eq!(new_bsm.len(), 1, "只有新节点 c 的 0.01 首拍");
        assert_eq!(new_bsm[0], ("c", 0.01));
    }

    #[test]
    fn application_and_mac_periodic_timers_match_java_schedule() {
        let mut c = control(DEFAULT_WIRELESS_SEED);
        c.sync(&active(&[("v", NodeKind::Obu)]), 0.3, 100.0);
        c.advance_to(0.65, 100.0);
        let v = &c.nodes["v"];
        // OBU 10 Hz：首拍 = 激活时刻 0.3 → 0.4 → 0.5 → 0.6；下一拍 0.7 未到。
        assert_eq!(v.bsm_requests.count, 4, "0.3 起每 0.1 s 一拍，<0.65 共 4 拍");
        assert_eq!(v.bsm_requests.first_time, Some(0.3), "首拍 = 激活时刻");
        assert!((v.bsm_requests.last_time.expect("last") - 0.6).abs() < 1e-12);
        assert_eq!(v.vsl_ticks.count, 0, "OBU 无 VSL 周期拍");
        let before = (v.bsm_requests.count, v.mac_ticks[0].count, v.mac_ticks[1].count);
        c.advance_to(0.65, 100.0);
        let v = &c.nodes["v"];
        assert_eq!(
            (v.bsm_requests.count, v.mac_ticks[0].count, v.mac_ticks[1].count),
            before,
            "同一 deadline 重复推进必须幂等"
        );

        // MAC tick：两条流、周期 0.01 s、首拍 ∈ [激活时刻, 激活时刻 + 0.005)。
        for stream in 0..2 {
            let r = &v.mac_ticks[stream];
            let first = r.first_time.expect("两条 MAC tick 流都必须有首拍");
            assert!(
                first >= 0.3 && first < 0.3 + MAC_TICK_OFFSET_SECS,
                "stream {stream} 首拍 {first} 须在 [0.3, 0.305)"
            );
            // 0.3 + off + k*0.01 < 0.65，off<0.005 ⇒ k ≤ 34 ⇒ 35 拍。
            assert_eq!(r.count, 35, "stream {stream}：0.01 s 周期，<0.65 共 35 拍");
            let expected_last = first + 34.0 * MAC_TICK_PERIOD_SECS;
            assert!(
                (r.last_time.expect("last") - expected_last).abs() < 1e-9,
                "stream {stream} 末拍 = 首拍 + 34×0.01（重复加法，实得 {:?}）",
                r.last_time
            );
        }
        assert_ne!(
            v.mac_ticks[0].first_time, v.mac_ticks[1].first_time,
            "两条流由独立无线 RNG 各抽一次偏移"
        );
    }

    #[test]
    fn rsu_vsl_periodic_ticks_continue_without_target_or_zone() {
        let mut c = control(DEFAULT_WIRELESS_SEED);
        c.sync(&active(&[("RSU_1", NodeKind::Rsu)]), 0.25, 100.0);
        c.advance_to(2.4, 100.0);
        let r = &c.nodes["RSU_1"];
        assert_eq!(r.vsl_ticks.count, 3, "0.25 / 1.25 / 2.25 共 3 拍");
        assert_eq!(r.vsl_ticks.first_time, Some(0.25), "首拍 = 激活时刻");
        assert!((r.vsl_ticks.last_time.expect("last") - 2.25).abs() < 1e-12);
        assert_eq!(r.bsm_requests.count, 0, "RSU 无 OBU 的 10 Hz BSM 拍");
        for stream in 0..2 {
            let t = r.mac_ticks[stream];
            assert!(t.count > 0, "RSU 也有两条 MAC tick 流（activate 被调两次）");
            let first = t.first_time.expect("first");
            assert!(first >= 0.25 && first < 0.25 + MAC_TICK_OFFSET_SECS);
        }
        assert_ne!(r.mac_ticks[0].first_time, r.mac_ticks[1].first_time);
        assert_eq!(c.vsl_tick_events, 3);
    }

    #[test]
    fn stepping_deadlines_matches_single_horizon_without_loss_or_duplicate() {
        let act = active(&[("v", NodeKind::Obu), ("RSU_2", NodeKind::Rsu)]);
        let mut single = control(99);
        single.sync(&act, 0.1, 60.0);
        single.advance_to(1.0, 60.0);
        let mut stepped = control(99);
        stepped.sync(&act, 0.1, 60.0);
        for k in 2..=10 {
            stepped.advance_to(k as f64 * 0.1, 60.0);
        }
        assert_eq!(stepped.trace, single.trace, "分步推进与单次推进的事件序列必须一致");
        assert_eq!(stepped.rng, single.rng);
        for id in ["v", "RSU_2"] {
            let (a, b) = (&stepped.nodes[id], &single.nodes[id]);
            assert_eq!(a.mac_ticks, b.mac_ticks, "{id} MAC tick 记录不一致");
            assert_eq!(a.bsm_requests, b.bsm_requests, "{id} BSM 拍记录不一致");
            assert_eq!(a.vsl_ticks, b.vsl_ticks, "{id} VSL 拍记录不一致");
        }
        assert_eq!(stepped.mac_tick_events, single.mac_tick_events);
        assert_eq!(stepped.bsm_request_events, single.bsm_request_events);
        assert_eq!(stepped.vsl_tick_events, single.vsl_tick_events);
    }

    #[test]
    fn independent_rng_seed_reproduces_sequence_and_moves_only_mac_offsets() {
        let act = active(&[("v", NodeKind::Obu), ("RSU_1", NodeKind::Rsu)]);
        let run = |seed: u64| {
            let mut c = control(seed);
            c.sync(&act, 0.0, 100.0);
            c.advance_to(0.3, 100.0);
            c
        };
        let x = run(DEFAULT_WIRELESS_SEED);
        let y = run(DEFAULT_WIRELESS_SEED);
        let z = run(DEFAULT_WIRELESS_SEED + 1);
        assert_eq!(x.trace, y.trace, "同种子重复构造必须逐位一致");
        assert_eq!(x.rng, y.rng);
        assert_ne!(x.rng, z.rng, "不同无线种子 ⇒ 不同 RNG 流");
        assert_ne!(x.rng, DEFAULT_WIRELESS_SEED, "抽样必须推进独立 RNG");
        for id in ["v", "RSU_1"] {
            assert_eq!(x.nodes[id].bsm_requests, z.nodes[id].bsm_requests);
            assert_eq!(x.nodes[id].vsl_ticks, z.nodes[id].vsl_ticks);
            assert_ne!(
                x.nodes[id].mac_ticks[0].first_time, z.nodes[id].mac_ticks[0].first_time,
                "{id} stream0 首拍应随无线种子变化"
            );
            assert_ne!(
                x.nodes[id].mac_ticks[1].first_time, z.nodes[id].mac_ticks[1].first_time,
                "{id} stream1 首拍应随无线种子变化"
            );
        }
    }

    #[test]
    fn periodic_streams_are_not_scheduled_when_start_reaches_end_time() {
        // `CommClock.schedulePeriodic:42-44`：`startTime >= endTime ⇒ return`。
        let mut c = control(5);
        c.sync(&active(&[("v", NodeKind::Obu)]), 10.0, 10.0);
        assert!(c.nodes.contains_key("v"), "节点照常注册");
        assert!(c.events.is_empty(), "now == end_time ⇒ 三条周期流都不排");
        c.advance_to(100.0, 10.0);
        assert!(c.trace.is_empty());
        assert_eq!(c.nodes["v"].bsm_requests.count, 0);

        // 临近 end_time：BSM 首拍 9.9999 仍排（<10），续拍 10.0999 >= 10 不排；
        // MAC 流仅当 now+offset < 10 才排。
        let mut c2 = control(5);
        c2.sync(&active(&[("v", NodeKind::Obu)]), 9.9999, 10.0);
        assert_eq!(c2.nodes["v"].bsm_requests.count, 0);
        c2.advance_to(100.0, 10.0);
        assert_eq!(c2.nodes["v"].bsm_requests.count, 1, "仅首拍 9.9999 一排；续拍越过 end_time");
        assert_eq!(c2.nodes["v"].bsm_requests.first_time, Some(9.9999));
        for stream in 0..2 {
            let r = c2.nodes["v"].mac_ticks[stream];
            if let Some(first) = r.first_time {
                assert!((9.9999..10.0).contains(&first), "排程首拍须 < end_time，实得 {first}");
                assert_eq!(r.count, 1, "续拍 first+0.01 >= 10 ⇒ 只一排");
            }
        }
    }

    #[test]
    fn removed_node_events_are_dropped_and_reregistration_is_a_new_generation() {
        let obu = active(&[("v", NodeKind::Obu)]);
        let mut c = control(3);
        c.sync(&obu, 0.0, 100.0);
        c.advance_to(0.05, 100.0);
        assert_eq!(c.nodes["v"].bsm_requests.count, 1, "前置：0.0 的 BSM 已派发");

        c.sync(&[], 0.05, 100.0);
        assert!(c.nodes.is_empty());
        let dropped_before = c.dropped_events;
        let trace_len = c.trace.len();
        c.advance_to(0.2, 100.0);
        assert!(c.dropped_events > dropped_before, "已排程事件必须被 alive 守卫丢弃");
        assert_eq!(c.trace.len(), trace_len, "死节点事件不得派发");

        c.sync(&obu, 0.2, 100.0);
        let before = c.trace.len();
        c.advance_to(0.45, 100.0);
        let node = &c.nodes["v"];
        assert_eq!(node.bsm_requests.first_time, Some(0.2), "新代次首拍 = 新激活时刻");
        assert_eq!(node.bsm_requests.count, 3, "只含新代次 0.2 / 0.3 / 0.4 三拍");
        let new_bsm_times: Vec<f64> = c.trace[before..]
            .iter()
            .filter(|(_, id, k)| id == "v" && *k == EventKind::ObuBsm)
            .map(|(t, _, _)| *t)
            .collect();
        assert_eq!(new_bsm_times.len(), 3);
        assert!(new_bsm_times.iter().all(|t| *t >= 0.2), "旧代次事件不得漏入：{new_bsm_times:?}");
    }

    #[test]
    fn phy_mac_registers_obu_vehicles_and_enabled_rsu_only() {
        let mut sim = mac_sim(
            Some((7, true)),
            &[("obu_b", true), ("obu_a", true), ("no_obu", false)],
            DEFAULT_WIRELESS_SEED,
            DEFAULT_SIM_SEED,
        );
        sim.step();
        let ids: Vec<&str> = sim.wireless_mac.nodes.keys().map(String::as_str).collect();
        assert_eq!(ids, vec!["RSU_7", "obu_a", "obu_b"], "OBU 车辆 + 启用 RSU；非 OBU 车不注册");
        assert_eq!(sim.wireless_mac.nodes["RSU_7"].kind, NodeKind::Rsu);
        assert_eq!(sim.wireless_mac.nodes["obu_a"].kind, NodeKind::Obu);
        let now = sim.current_time();
        for node in sim.wireless_mac.nodes.values() {
            assert!(
                (node.activate_time - now).abs() < 1e-12,
                "激活时刻 = current_time()（与 emit_bsms 的 now 同口径）"
            );
        }

        let mut disabled = mac_sim(
            Some((7, false)),
            &[("obu_a", true)],
            DEFAULT_WIRELESS_SEED,
            DEFAULT_SIM_SEED,
        );
        disabled.step();
        assert_eq!(
            disabled.wireless_mac.nodes.keys().cloned().collect::<Vec<_>>(),
            vec!["obu_a".to_string()],
            "RSU 停用不注册节点"
        );
        let mut no_rsu = mac_sim(None, &[("obu_a", true)], DEFAULT_WIRELESS_SEED, DEFAULT_SIM_SEED);
        no_rsu.step();
        assert_eq!(
            no_rsu.wireless_mac.nodes.keys().cloned().collect::<Vec<_>>(),
            vec!["obu_a".to_string()]
        );
    }

    #[test]
    fn first_step_timers_start_at_current_time_and_advance_to_current_plus_dt() {
        let mut sim = mac_sim(Some((1, true)), &[("v", true)], DEFAULT_WIRELESS_SEED, DEFAULT_SIM_SEED);
        sim.step();
        assert_eq!(sim.current_time(), 0.1);
        let now = sim.current_time();
        let v = &sim.wireless_mac.nodes["v"];
        let r = &sim.wireless_mac.nodes["RSU_1"];
        // deadline = current_time() + dt = 0.2：0.1 的首拍派发，0.2 的下一拍不满足严格 <。
        assert_eq!(v.bsm_requests.first_time, Some(now), "OBU 首拍 = 激活时刻");
        assert_eq!(v.bsm_requests.count, 1, "deadline=0.2 只派发 0.1 的首拍");
        assert_eq!(r.vsl_ticks.first_time, Some(now), "RSU 首拍 = 激活时刻");
        assert_eq!(r.vsl_ticks.count, 1);
        for stream in 0..2 {
            let t = &v.mac_ticks[stream];
            let first = t.first_time.expect("MAC tick 首拍");
            assert!(first >= now && first < now + MAC_TICK_OFFSET_SECS, "stream {stream} 首拍 {first}");
            // 0.1 + off + k*0.01 < 0.2（off<0.005）⇒ k=0..9 ⇒ 10 拍。
            assert_eq!(t.count, 10, "stream {stream}：deadline=0.2 共 10 拍");
        }
        assert_eq!(r.mac_ticks[0].count, 10);
        assert_eq!(r.mac_ticks[1].count, 10);

        // 第二步 deadline=0.3：再派发 0.2 的 BSM（0.30000000000000004 不满足 <0.3）。
        sim.step();
        let v = &sim.wireless_mac.nodes["v"];
        assert_eq!(v.bsm_requests.count, 2, "第二步派发 0.2 拍；下一拍浮点值 > 0.3 留待下一步");
        assert_eq!(sim.wireless_mac.bsm_request_events, 2);
        assert_eq!(sim.wireless_mac.vsl_tick_events, 1, "VSL 1 s 周期：0.1 之后下一拍 1.1 未到");
    }

    #[test]
    fn removed_vehicle_and_disabled_rsu_stop_new_events_and_drop_scheduled() {
        let mut sim = mac_sim(Some((1, true)), &[("v", true)], DEFAULT_WIRELESS_SEED, DEFAULT_SIM_SEED);
        sim.step();
        assert_eq!(sim.wireless_mac.bsm_request_events, 1);
        assert_eq!(sim.wireless_mac.vsl_tick_events, 1);
        let bsm_before = sim.wireless_mac.bsm_request_events;
        let vsl_before = sim.wireless_mac.vsl_tick_events;

        assert!(sim.remove_vehicle("v"));
        sim.step();
        sim.step();
        assert!(!sim.wireless_mac.nodes.contains_key("v"), "车辆移除 ⇒ 节点注销");
        assert_eq!(sim.wireless_mac.bsm_request_events, bsm_before, "移除后不得再产生 BSM 请求");
        assert!(sim.wireless_mac.dropped_events > 0, "已排程 MAC/BSM 事件按 alive 守卫丢弃");

        sim.test_net_mut().rsu.as_mut().expect("rsu").enabled = false;
        sim.step();
        sim.step();
        assert!(!sim.wireless_mac.nodes.contains_key("RSU_1"), "RSU 停用 ⇒ 节点注销");
        assert_eq!(sim.wireless_mac.vsl_tick_events, vsl_before, "RSU 停用后不得再产生 VSL 周期拍");
        assert!(sim.wireless_mac.nodes.is_empty());
    }

    #[test]
    fn reset_restores_initial_state_and_replay_matches_fresh_sim() {
        let run = |sim: &mut Simulator| {
            for _ in 0..3 {
                sim.step();
            }
        };
        let mut sim = mac_sim(Some((1, true)), &[("v", true)], DEFAULT_WIRELESS_SEED, DEFAULT_SIM_SEED);
        run(&mut sim);
        let trace1 = sim.wireless_mac.trace.clone();
        let rng1 = sim.wireless_mac.rng;
        let counts1 = (
            sim.wireless_mac.mac_tick_events,
            sim.wireless_mac.bsm_request_events,
            sim.wireless_mac.vsl_tick_events,
        );
        assert!(counts1.0 > 0 && counts1.1 > 0 && counts1.2 > 0);

        sim.reset();
        assert_eq!(sim.wireless_mode(), WirelessMode::PhyMac, "reset 保留 cfg 模式");
        assert!(sim.wireless_mac.nodes.is_empty(), "reset 清节点");
        assert!(sim.wireless_mac.events.is_empty(), "reset 清事件队列");
        assert_eq!(sim.wireless_mac.rng, DEFAULT_WIRELESS_SEED, "reset 复位独立 RNG");
        assert!(sim.wireless_mac.trace.is_empty());
        assert_eq!(
            (
                sim.wireless_mac.mac_tick_events,
                sim.wireless_mac.bsm_request_events,
                sim.wireless_mac.vsl_tick_events,
            ),
            (0, 0, 0)
        );

        sim.insert_external_vehicle("v", &VehicleParams::default(), Landing::on_road(1, 1, 50.0));
        run(&mut sim);
        assert_eq!(sim.wireless_mac.trace, trace1, "reset 后重放事件序列逐项一致");
        assert_eq!(sim.wireless_mac.rng, rng1);
        assert_eq!(
            (
                sim.wireless_mac.mac_tick_events,
                sim.wireless_mac.bsm_request_events,
                sim.wireless_mac.vsl_tick_events,
            ),
            counts1
        );
    }

    #[test]
    fn phy_mac_never_runs_ideal_circle_or_m2_single_rsu_paths() {
        let mut sim = mac_sim(Some((1, true)), &[("v", true)], DEFAULT_WIRELESS_SEED, DEFAULT_SIM_SEED);
        sim.set_rsu_speed_limit(60.0);
        for _ in 0..15 {
            sim.step();
        }
        // T-1013 起 BSM 只经 M3 事件时钟交付（非 Ideal 圆内直投）：无 VSL 区 ⇒ 不记账广播。
        assert!(!sim.vsl.bsms.is_empty(), "phy_mac BSM 由事件时钟交付入缓存");
        assert_eq!(sim.last_bsm_sequence() as usize, sim.vsl.bsms.len(), "序号按到达序分配");
        assert!(!sim.vsl.rsu_has_broadcast, "无 VSL 有效区 ⇒ M3 RSU 周期拍不入队/不记账");
        assert_eq!(sim.vsl.last_broadcast_time, 0.0);
        assert!(sim.vsl.vsl_latched.is_empty(), "update_vsl_switch 在 phy_mac 下必须早退");
        // M2 单 RSU 路径（wireless.rs）在 phy_mac 下不提交事件、不消费 RNG。
        assert_eq!(sim.wireless.pending_len(), 0);
        assert_eq!(sim.wireless.pending_vsl_len(), 0);
        assert_eq!(sim.wireless.rng_state(), DEFAULT_WIRELESS_SEED, "M2 无线 RNG 不得被 phy_mac 消费");
        assert!(!sim.wireless.is_phy(), "is_phy 只代表 Phy，不含 PhyMac");
        assert!(sim.wireless_mac.bsm_request_events > 0);
        assert!(sim.wireless_mac.vsl_tick_events > 0);
        assert!(sim.wireless_mac.mac_tick_events > 0);
    }

    #[test]
    fn phy_mac_wireless_seed_moves_wireless_timers_but_not_traffic() {
        let mut a = mac_sim(Some((1, true)), &[("v", true)], DEFAULT_WIRELESS_SEED, DEFAULT_SIM_SEED);
        let mut b = mac_sim(
            Some((1, true)),
            &[("v", true)],
            DEFAULT_WIRELESS_SEED + 1,
            DEFAULT_SIM_SEED,
        );
        // 前提（TD-291 / T-1022）：本场景无 VSL 有效区且无目标限速 ⇒ 无线种子只影响无线时序，
        // 不触发 apply/clear 改车流轨迹；下方只比较车流轨迹字段（edge/lane/pos/speed）。
        assert!(!a.vsl.has_zone() && a.vsl.rsu_speed_limit_kmh.is_none(), "本测试前提：VSL 不可送达");
        for _ in 0..10 {
            a.step();
            b.step();
        }
        let traj = |sim: &Simulator| -> Vec<(i32, i32, f64, f64)> {
            let mut rows: Vec<(String, i32, i32, f64, f64)> = sim
                .vehicles
                .iter()
                .map(|(id, v)| (id.clone(), v.edge, v.lane, v.pos, v.speed))
                .collect();
            rows.sort_by(|x, y| x.0.cmp(&y.0));
            rows.into_iter().map(|r| (r.1, r.2, r.3, r.4)).collect()
        };
        assert_eq!(traj(&a), traj(&b), "改无线种子不得移动车流轨迹");
        assert_eq!(a.rng, b.rng, "无线种子不得消费车流 RNG");
        assert_eq!(a.wireless.rng_state(), DEFAULT_WIRELESS_SEED, "M2 无线 RNG 不参与 phy_mac");
        assert_ne!(a.wireless_mac.rng, b.wireless_mac.rng, "不同无线种子 ⇒ 不同 M3 RNG 流");
        assert_ne!(
            a.wireless_mac.nodes["v"].mac_ticks[0].first_time,
            b.wireless_mac.nodes["v"].mac_ticks[0].first_time,
            "MAC tick 首拍偏移随无线种子变化"
        );
        assert_eq!(
            a.wireless_mac.nodes["v"].bsm_requests, b.wireless_mac.nodes["v"].bsm_requests,
            "应用定时不消费无线 RNG ⇒ 两种子下 BSM 拍记录一致"
        );

        let mut c = mac_sim(
            Some((1, true)),
            &[("v", true)],
            DEFAULT_WIRELESS_SEED,
            DEFAULT_SIM_SEED + 1,
        );
        for _ in 0..10 {
            c.step();
        }
        assert_eq!(c.wireless_mac.rng, a.wireless_mac.rng, "车流种子不得消费无线 RNG");
        assert_eq!(c.wireless_mac.trace, a.wireless_mac.trace, "车流种子不得改变无线事件序列");
    }

    #[test]
    fn empty_node_set_steps_are_harmless() {
        let mut sim = mac_sim(None, &[], DEFAULT_WIRELESS_SEED, DEFAULT_SIM_SEED);
        sim.step();
        sim.step();
        assert!(sim.wireless_mac.nodes.is_empty());
        assert!(sim.wireless_mac.events.is_empty());
        assert_eq!(sim.wireless_mac.mac_tick_events, 0);
        assert_eq!(sim.wireless_mac.bsm_request_events, 0);
        assert_eq!(sim.wireless_mac.vsl_tick_events, 0);
        assert_eq!(sim.wireless_mac.rng, DEFAULT_WIRELESS_SEED, "无节点 ⇒ 不消费无线 RNG");
    }

    #[test]
    fn production_source_has_no_unbounded_app_request_queue() {
        // TD-289 / T-1020：生产段不得保留每拍 push 的 app_requests Vec（T-1010 观察面，T-1013 起无消费者）。
        // 构造字符串避免本测试自己命中字面量。
        let forbidden_field = ["app_", "requests"].concat();
        let forbidden_enum = ["App", "Request"].concat();
        let src = include_str!("wireless_mac.rs");
        let prod = &src[..src.find("mod tests {").expect("tests module header")];
        assert!(!prod.contains(&forbidden_field), "生产段不得保留无界请求队列字段 {forbidden_field}");
        assert!(!prod.contains(&forbidden_enum), "生产段不得保留请求记录类型 {forbidden_enum}");
    }
}

#[cfg(test)]
mod mac_tests {
    use super::channel::NodeState;
    use super::*;
    use crate::network::RadioConfig;
    use crate::sim::wireless::{DEFAULT_WIRELESS_SEED, SPEED_OF_LIGHT_MPS, WirelessMode};

    fn advance_until(
        c: &mut WirelessMacControl,
        mut predicate: impl FnMut(&WirelessMacControl) -> bool,
    ) -> bool {
        for _ in 0..1000 {
            if predicate(c) {
                return true;
            }
            let Some(next) = c.events.first_key_value().map(|(&(t, _), _)| t.0) else {
                return predicate(c);
            };
            c.advance_to(next + 1e-12, 0.0);
        }
        false
    }

    #[test]
    fn data_retry_after_lost_ack_succeeds() {
        // 首次 DATA 的 ACK 因 A 暂时不可闻而丢失；超时重试后恢复 A 的接收，重试帧成功完成。
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, deaf_radio())),
                ("B", NodeKind::Obu, state(10.0, 0.0, strong_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 800);
        c.tick_mac("A", 0.0);
        let retry_waiting = advance_until(&mut c, |c| {
            c.nodes["A"].mac_state == MacState::DifsWait
                && c.nodes["A"]
                    .processing_frame
                    .as_ref()
                    .is_some_and(|pf| pf.retry_count == 1)
        });
        assert!(retry_waiting, "必须观察到首次 ACK 丢失后的重试等待态");
        assert_eq!(c.channel.counters.tx_started, 2, "首次 DATA + B 的 ACK 都已发送");
        c.update_node_state("A", state(0.0, 0.0, strong_radio()));
        c.advance_to(1.0, 0.0);
        let a = &c.nodes["A"];
        assert!(a.pending_data.is_empty(), "重试成功后队列清空");
        assert!(a.processing_frame.is_none(), "重试成功后无在途尝试");
        assert_eq!(a.mac_state, MacState::Idle, "ACK 到达后回到 IDLE");
        assert_eq!(
            a.last_delivery.as_ref().expect("ACK delivery").frame.frame_type,
            FrameType::Ack,
            "A 最终收到 ACK"
        );
        assert_eq!(c.channel.counters.mac_dropped_retry, 0, "不得重试耗尽");
        assert_eq!(c.channel.counters.tx_started, 4, "首次 DATA/ACK + 重试 DATA/ACK");
        assert_eq!(c.nodes["B"].rx_delivered, 2, "B 两次收到 DATA");
    }

    #[test]
    fn rts_retry_after_lost_cts_succeeds() {
        // >1500 bit 单播走 RTS/CTS；首次 RTS 因 B 暂时不可闻而没有 CTS，恢复后重试完成整条握手。
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, strong_radio())),
                ("B", NodeKind::Obu, state(10.0, 0.0, deaf_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 2000);
        c.tick_mac("A", 0.0);
        let retry_waiting = advance_until(&mut c, |c| {
            c.nodes["A"].mac_state == MacState::DifsWait
                && c.nodes["A"]
                    .processing_frame
                    .as_ref()
                    .is_some_and(|pf| pf.retry_count == 1)
        });
        assert!(retry_waiting, "必须观察到首次 RTS 超时后的重试等待态");
        assert_eq!(c.channel.counters.tx_started, 1, "只发出了首次 RTS（B 未收到 ⇒ 无 CTS）");
        c.update_node_state("B", state(10.0, 0.0, strong_radio()));
        c.advance_to(1.0, 0.0);
        let a = &c.nodes["A"];
        assert!(a.pending_data.is_empty(), "重试握手成功后队列清空");
        assert!(a.processing_frame.is_none());
        assert_eq!(a.mac_state, MacState::Idle);
        assert_eq!(
            a.last_delivery.as_ref().expect("ACK delivery").frame.frame_type,
            FrameType::Ack
        );
        assert_eq!(c.channel.counters.mac_dropped_retry, 0);
        assert_eq!(c.channel.counters.tx_started, 5, "两次 RTS + CTS + DATA + ACK");
        assert_eq!(c.nodes["B"].rx_delivered, 2, "B 收到重试 RTS 与 DATA");
    }


    fn strong_radio() -> RadioConfig {
        RadioConfig {
            tx_power_dbm: 100.0,
            sensitivity_dbm: -1000.0,
            min_sir_db: -1000.0,
            noise_floor_dbm: -100.0,
            phy_rate_bps: 6.0e6,
            interference_distance_m: 200.0,
        }
    }

    fn deaf_radio() -> RadioConfig {
        RadioConfig { tx_power_dbm: 100.0, sensitivity_dbm: 1000.0, ..strong_radio() }
    }

    fn state(x: f64, y: f64, radio: RadioConfig) -> NodeState {
        NodeState { x, y, vx: 0.0, vy: 0.0, radio }
    }

    fn control_with(nodes: &[(&str, NodeKind, NodeState)], seed: u64) -> WirelessMacControl {
        let mut c = WirelessMacControl::new(WirelessMode::PhyMac, seed);
        let active: Vec<(String, NodeKind)> =
            nodes.iter().map(|(id, kind, _)| (id.to_string(), *kind)).collect();
        c.sync(&active, 0.0, 0.0);
        for (id, _, st) in nodes {
            c.update_node_state(id, *st);
        }
        c
    }

    fn enqueue(c: &mut WirelessMacControl, sender: &str, receiver: ReceiverSelector, size_bits: u32) -> u32 {
        c.enqueue_data_frame(sender, receiver, size_bits).expect("registered node")
    }

    fn two_nodes() -> WirelessMacControl {
        control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, strong_radio())),
                ("B", NodeKind::Obu, state(10.0, 0.0, strong_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        )
    }

    fn trace_times(c: &WirelessMacControl, node: &str, kind: EventKind) -> Vec<f64> {
        c.trace.iter().filter(|(_, id, k)| id == node && *k == kind).map(|(t, _, _)| *t).collect()
    }

    #[test]
    fn enqueue_assigns_sequence_and_tick_is_noop_when_empty_or_busy() {
        let mut c = control_with(&[("A", NodeKind::Obu, state(0.0, 0.0, strong_radio()))], 7);
        c.tick_mac("A", 0.0);
        assert_eq!(c.nodes["A"].mac_state, MacState::Idle);
        assert!(c.events.is_empty());
        assert_eq!(enqueue(&mut c, "A", ReceiverSelector::Broadcast, 1872), 0);
        assert_eq!(enqueue(&mut c, "A", ReceiverSelector::Broadcast, 1872), 1);
        assert_eq!(c.nodes["A"].sequence_counter, 2);
        assert_eq!(c.nodes["A"].pending_data.len(), 2);
        let first = c.nodes["A"].pending_data.front().expect("queued");
        assert_eq!(first.frame_type, FrameType::Data);
        assert_eq!(first.sender_id, "A");
        assert_eq!(first.size_bits, 1872);
        let expected = 1872.0 / 6.0e6 + SIFS_SECS + 896.0 / 6.0e6;
        assert!((first.duration - expected).abs() < 1e-15, "帧 duration 固定 6e6 口径");
        c.tick_mac("A", 0.0);
        assert_eq!(c.nodes["A"].mac_state, MacState::DifsWait);
        let events_after_first = c.events.len();
        c.tick_mac("A", 0.0);
        assert_eq!(c.events.len(), events_after_first, "非 IDLE 时 tick 不得重启退避");
        assert_eq!(c.nodes["A"].processing_frame.as_ref().expect("pf").current_cw, CW_MIN);
    }

    #[test]
    fn broadcast_transmits_after_difs_plus_backoff_then_returns_idle() {
        let mut c = two_nodes();
        enqueue(&mut c, "A", ReceiverSelector::Broadcast, 1872);
        c.tick_mac("A", 0.0);
        let counter = c
            .events
            .values()
            .find_map(|e| match &e.event {
                Event::MacDifs { backoff_counter, .. } => Some(*backoff_counter),
                _ => None,
            })
            .expect("首个 MacDifs 事件带退避计数");
        c.advance_to(0.01, 0.0);
        let tx = trace_times(&c, "A", EventKind::TxStart);
        assert_eq!(tx.len(), 1, "一条广播只发一次");
        let expected_tx = DIFS_SECS + counter as f64 * SLOT_TIME_SECS;
        assert!((tx[0] - expected_tx).abs() < 1e-12, "发送时刻 = DIFS + counter*slot：{} vs {expected_tx}", tx[0]);
        let a = &c.nodes["A"];
        assert_eq!(a.mac_state, MacState::Idle);
        assert!(a.pending_data.is_empty());
        assert!(a.data_frame_in_progress.is_none());
        assert!(a.processing_frame.is_none());
        assert_eq!(c.channel.counters.tx_started, 1, "广播无 ACK ⇒ 只发 DATA");
        assert_eq!(c.nodes["B"].rx_delivered, 1);
        let d = c.nodes["B"].last_delivery.as_ref().expect("delivery");
        assert_eq!(d.frame.frame_type, FrameType::Data);
        assert_eq!(d.frame.receiver, ReceiverSelector::Broadcast);
        assert_eq!(d.frame.sequence, 0);
    }

    #[test]
    fn unicast_small_data_direct_and_ack_completes() {
        let mut c = two_nodes();
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 800);
        c.tick_mac("A", 0.0);
        c.advance_to(0.01, 0.0);
        assert_eq!(c.channel.counters.tx_started, 2, "≤1500 bit 单播：DATA + ACK，无 RTS/CTS");
        let a = &c.nodes["A"];
        assert_eq!(a.mac_state, MacState::Idle);
        assert!(a.pending_data.is_empty());
        assert!(a.data_frame_in_progress.is_none());
        assert!(a.processing_frame.is_none());
        assert_eq!(a.last_delivery.as_ref().expect("ACK").frame.frame_type, FrameType::Ack);
        assert_eq!(c.nodes["B"].last_delivery.as_ref().expect("DATA").frame.frame_type, FrameType::Data);
        assert_eq!(c.nodes["B"].mac_state, MacState::Idle);
    }

    #[test]
    fn unicast_large_data_uses_rts_cts_ack_handshake() {
        let mut c = two_nodes();
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 2000);
        c.tick_mac("A", 0.0);
        c.advance_to(0.01, 0.0);
        assert_eq!(c.channel.counters.tx_started, 4, ">1500 bit 单播：RTS + CTS + DATA + ACK");
        let a = &c.nodes["A"];
        assert_eq!(a.mac_state, MacState::Idle);
        assert!(a.pending_data.is_empty());
        assert!(a.data_frame_in_progress.is_none());
        assert!(a.processing_frame.is_none());
        assert_eq!(a.last_delivery.as_ref().expect("ACK").frame.frame_type, FrameType::Ack);
        assert_eq!(c.nodes["B"].last_delivery.as_ref().expect("DATA").frame.frame_type, FrameType::Data);
        assert_eq!(c.nodes["B"].mac_state, MacState::Idle);
        // A 收到 CTS 与 ACK 两帧；B 收到 RTS 与 DATA 两帧。
        assert_eq!(a.rx_delivered, 2);
        assert_eq!(c.nodes["B"].rx_delivered, 2);
    }

    #[test]
    fn rts_threshold_is_strictly_greater_than_1500_bits() {
        for (size_bits, expect_tx) in [(1500u32, 2u64), (1501u32, 4u64)] {
            let mut c = two_nodes();
            enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), size_bits);
            c.tick_mac("A", 0.0);
            c.advance_to(0.01, 0.0);
            assert_eq!(c.channel.counters.tx_started, expect_tx, "size_bits={size_bits}");
        }
    }

    #[test]
    fn nav_busy_delays_difs_and_backoff_starts_only_after_idle() {
        let mut c = control_with(&[("A", NodeKind::Obu, state(0.0, 0.0, strong_radio()))], 3);
        c.nodes.get_mut("A").unwrap().nav_table.insert(CHANNEL_ID.to_string(), 0.0005);
        assert!(!c.is_channel_idle("A", 0.0));
        assert!(c.is_channel_idle("A", 0.0005), "time >= nav 即空闲（>= 边界）");
        enqueue(&mut c, "A", ReceiverSelector::Broadcast, 1872);
        c.tick_mac("A", 0.0);
        let counter = c
            .events
            .values()
            .find_map(|e| match &e.event {
                Event::MacDifs { backoff_counter, .. } => Some(*backoff_counter),
                _ => None,
            })
            .expect("Difs");
        c.advance_to(0.01, 0.0);
        let tx = trace_times(&c, "A", EventKind::TxStart);
        assert_eq!(tx.len(), 1);
        let lower = 0.0005 + DIFS_SECS + counter as f64 * SLOT_TIME_SECS - 1e-12;
        assert!(tx[0] >= lower, "NAV 未到期不得发送：{} < {lower}", tx[0]);
        assert!(tx[0] <= lower + SLOT_TIME_SECS + 1e-12, "NAV 到期后应尽快启动 DIFS：{}", tx[0]);
    }

    #[test]
    fn retry_exhaustion_drops_unicast_data_after_four_attempts() {
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, strong_radio())),
                ("B", NodeKind::Obu, state(500.0, 0.0, deaf_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 800);
        c.tick_mac("A", 0.0);
        c.advance_to(1.0, 1.0);
        assert_eq!(c.channel.counters.tx_started, 4, "初始 + 3 次重试后耗尽（DATA 上限 4）");
        assert_eq!(c.channel.counters.mac_dropped_retry, 1);
        let a = &c.nodes["A"];
        assert!(a.pending_data.is_empty(), "按 sequence 从 pending 移除");
        assert!(a.data_frame_in_progress.is_none());
        assert!(a.processing_frame.is_none());
        // 源码 `scheduleBackoff` 耗尽分支不重置 macState（MacLayer.java:205-211）。
        assert_eq!(a.mac_state, MacState::WaitAck);
        assert_eq!(c.nodes["B"].rx_delivered, 0);
    }

    #[test]
    fn rts_timeout_retries_and_drops_at_data_limit_source_quirk() {
        // 源码 tick 恒传 needRtsCts=false ⇒ RTS 重试也按 DATA 上限 4（MacLayer.java:71,377-382）。
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, strong_radio())),
                ("B", NodeKind::Obu, state(500.0, 0.0, deaf_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 2000);
        c.tick_mac("A", 0.0);
        c.advance_to(1.0, 1.0);
        assert_eq!(c.channel.counters.tx_started, 4, "4 次 RTS 尝试后丢弃（DATA 上限 4，非 RTS 7）");
        assert_eq!(c.channel.counters.mac_dropped_retry, 1);
        let a = &c.nodes["A"];
        assert!(a.pending_data.is_empty());
        assert!(a.processing_frame.is_none());
        assert_eq!(a.mac_state, MacState::WaitCts, "源码耗尽分支不重置 macState");
    }

    #[test]
    fn ack_timeout_after_cts_switches_back_to_rts_without_retry_increment() {
        let mut c = two_nodes();
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 2000);
        c.tick_mac("A", 0.0);
        // 手工把 A 放到「CTS 已收到、DATA 已发、等 ACK」态（等价 MacLayer.java:175-194 之后）。
        let data = c.nodes["A"].data_frame_in_progress.clone().expect("data");
        {
            let a = c.nodes.get_mut("A").unwrap();
            a.mac_state = MacState::WaitAck;
            let pf = a.processing_frame.as_mut().expect("pf");
            pf.frame = data;
            pf.is_cts_received = true;
            pf.retry_count = 2;
        }
        c.mac_on_timeout("A", 0.001, true);
        let a = &c.nodes["A"];
        let pf = a.processing_frame.as_ref().expect("pf retained");
        assert_eq!(pf.frame.frame_type, FrameType::Rts, "ACK 超时切回 RTS（createRtsFrame）");
        assert_eq!(pf.retry_count, 2, "CTS 路径不增重试计数（源码 MacLayer.java:185-193）");
        assert!(!pf.is_cts_received);
        assert_eq!(a.mac_state, MacState::DifsWait, "scheduleBackoff 进入 DIFS_WAIT");
    }

    #[test]
    fn ack_is_scheduled_sifs_after_data_reception_end() {
        let mut c = two_nodes();
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 800);
        c.tick_mac("A", 0.0);
        c.advance_to(0.01, 0.0);
        let a_tx = trace_times(&c, "A", EventKind::TxStart)[0];
        let b_tx = trace_times(&c, "B", EventKind::TxStart)[0];
        let tx_time = 800.0 / 6.0e6;
        let prop = 10.0 / SPEED_OF_LIGHT_MPS;
        let expected_ack_tx = a_tx + tx_time + prop + SIFS_SECS;
        assert!(
            (b_tx - expected_ack_tx).abs() < 1e-12,
            "ACK 发送时刻 = DATA 接收结束 + SIFS：{b_tx} vs {expected_ack_tx}"
        );
    }

    #[test]
    fn broadcast_queue_chains_next_frame_after_first_tx_end() {
        let mut c = two_nodes();
        enqueue(&mut c, "A", ReceiverSelector::Broadcast, 1872);
        enqueue(&mut c, "A", ReceiverSelector::Broadcast, 1872);
        c.tick_mac("A", 0.0);
        c.advance_to(0.05, 0.0);
        assert_eq!(c.channel.counters.tx_started, 2, "两帧广播都发出（TxEnd 后 tick 续发）");
        let a = &c.nodes["A"];
        assert!(a.pending_data.is_empty());
        assert_eq!(a.mac_state, MacState::Idle);
        assert_eq!(c.nodes["B"].rx_delivered, 2);
        assert_eq!(c.nodes["B"].last_delivery.as_ref().expect("second").frame.sequence, 1);
    }

    #[test]
    fn second_unicast_frame_dropped_due_to_zero_ack_sequence_source_quirk() {
        // MacLayer.java:110 的 ACK 未设 sequence（恒 0）⇒ 仅 seq 0 的首帧能通过发送端 seq 匹配；
        // 第二帧 seq 1 的 ACK(seq 0) 被忽略 → 超时重试 4 次后丢弃（源码行为，M4 前须决策）。
        let mut c = two_nodes();
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 800);
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 800);
        c.tick_mac("A", 0.0);
        c.advance_to(1.0, 1.0);
        let a = &c.nodes["A"];
        assert!(a.pending_data.is_empty());
        assert!(a.processing_frame.is_none());
        assert_eq!(c.channel.counters.mac_dropped_retry, 1, "第二帧（seq 1）重试耗尽被丢弃");
        // 首帧 DATA + ACK = 2 次发送；第二帧 DATA 尝试 4 次（每次 B 都回 ACK seq 0）= 8 次 ⇒ 共 10 次。
        assert_eq!(c.channel.counters.tx_started, 10);
    }

    #[test]
    fn update_node_state_normalizes_bad_phy_rate_like_xml_fallback() {
        // TD-290 / T-1021：程序化构造绕过 XML 过滤的坏 phyRate 在 M3 节点状态入口回落默认 6e6；
        // 合法正有限值原样保留（与 RadioConfig::from_attrs 的坏值回落口径一致）。
        let default_rate = RadioConfig::default().phy_rate_bps;
        let mut c = control_with(
            &[("A", NodeKind::Obu, state(0.0, 0.0, RadioConfig { phy_rate_bps: 0.0, ..strong_radio() }))],
            7,
        );
        assert_eq!(c.nodes["A"].state.radio.phy_rate_bps, default_rate, "0.0 必须回落默认");
        for bad in [f64::NAN, -1.0, f64::INFINITY, f64::NEG_INFINITY] {
            c.update_node_state(
                "A",
                state(0.0, 0.0, RadioConfig { phy_rate_bps: bad, ..strong_radio() }),
            );
            assert_eq!(
                c.nodes["A"].state.radio.phy_rate_bps, default_rate,
                "坏 phyRate {bad} 必须回落默认"
            );
        }
        c.update_node_state(
            "A",
            state(0.0, 0.0, RadioConfig { phy_rate_bps: 5.0e6, ..strong_radio() }),
        );
        assert_eq!(c.nodes["A"].state.radio.phy_rate_bps, 5.0e6, "合法正值不得改写");
    }
}

#[cfg(test)]
mod app_tests {
    use super::*;
    use crate::network::{Network, RadioConfig};
    use crate::sim::test_support::*;
    use crate::sim::vsl::PhyVslState;
    use crate::sim::wireless::DEFAULT_WIRELESS_SEED;
    use crate::sim::{Landing, SimConfig, VehicleParams, DEFAULT_SIM_SEED};

    fn net_with_rsu() -> Network {
        let mut net = straight_net(1, 300.0, 1, 0.0);
        net.end_time = 60.0;
        net.rsu = Some(crate::network::Rsu {
            name: "RSU_X".to_string(),
            rsu_no: 1,
            x: 0.0,
            y: 0.0,
            radius: 1000.0,
            road_no: 1,
            enabled: true,
            radio: RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() },
        });
        net
    }

    fn sim_with(mode: WirelessMode, vehicles: &[(&str, bool)], seed: u64) -> Simulator {
        let mut cfg = SimConfig::default();
        cfg.wireless_mode = mode;
        cfg.wireless_seed = seed;
        cfg.seed = DEFAULT_SIM_SEED;
        let mut sim = Simulator::new_with_config(net_with_rsu(), 0.1, &cfg);
        for (id, load_obu) in vehicles {
            let mut params = VehicleParams::default();
            params.load_obu = *load_obu;
            params.obu_radio = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
            sim.insert_external_vehicle(id, &params, Landing::on_road(1, 1, 50.0));
        }
        sim
    }

    fn bsm_frame(sender: &str, seq: u32) -> MacFrame {
        let bsm = Bsm {
            sequence: 0,
            vehicle_id: sender.to_string(),
            generation_time: 1.0,
            receive_time: 1.0,
            x: 50.0,
            y: 0.0,
            speed_ms: 0.0,
            vx: 0.0,
            vy: 0.0,
            heading: 0.0,
            accel: 0.0,
        };
        let mut frame = MacFrame::new(FrameType::Data, sender, ReceiverSelector::Broadcast, 1872, seq);
        frame.payload = Some(AppContent::Bsm(bsm));
        frame
    }

    #[test]
    fn obu_bsm_ticks_reach_rsu_cache_in_arrival_order() {
        let mut sim = sim_with(WirelessMode::PhyMac, &[("v1", true)], DEFAULT_WIRELESS_SEED);
        let mut positions = Vec::new();
        for _ in 0..3 {
            sim.step();
            positions.push(sim.vehicle_sample("v1").expect("vehicle").x_y());
        }
        assert_eq!(sim.last_bsm_sequence(), 3, "3 个 0.1 s 拍各入缓存 1 条");
        assert_eq!(sim.first_available_bsm_sequence(), 1);
        let bsms = sim.bsms_after(0);
        assert_eq!(bsms.len(), 3);
        for (i, b) in bsms.iter().enumerate() {
            assert_eq!(b.sequence, i as u64 + 1, "按到达序自增序号");
            assert_eq!(b.vehicle_id, "v1");
            assert!((b.generation_time - 0.1 * (i as f64 + 1.0)).abs() < 1e-9, "生成时刻 = OBU 10 Hz 拍");
            assert!(b.receive_time > b.generation_time, "接收时刻晚于生成时刻（DIFS/退避 + 传输）");
            let (x, y) = positions[i];
            assert!((b.x - x).abs() < 1e-6 && (b.y - y).abs() < 1e-6, "BSM 坐标取本步车辆快照");
            assert!(b.speed_ms.is_finite() && b.heading.is_finite());
            // TD-292c：x/y/vx/vy 来自同一个 MacNode.state，速度和航向必须与快照一致。
            assert!((b.vx - b.speed_ms * b.heading.cos()).abs() < 1e-9, "BSM vx 与速度/航向一致");
            assert!((b.vy - b.speed_ms * b.heading.sin()).abs() < 1e-9, "BSM vy 与速度/航向一致");
        }
        let stats = sim.phy_mac_stats().expect("phy_mac");
        assert_eq!(stats.rx_delivered_rsu_bsm, 3);
        assert!(stats.enqueued >= 3);
        assert!(stats.tx_started >= 3);
        assert_eq!(stats.rx_delivered_obu_vsl, 0);
    }

    #[test]
    fn network_dedup_drops_repeated_source_sequence() {
        let mut sim = sim_with(WirelessMode::PhyMac, &[("v1", true)], DEFAULT_WIRELESS_SEED);
        sim.sync_wireless_mac_nodes();
        let frame = bsm_frame("v1", 5);
        sim.wireless_mac.handle_data_frame("RSU_1", &frame, 1.0);
        assert_eq!(sim.wireless_mac.app_actions.len(), 1, "首见 (src=seq=5) 接受");
        assert_eq!(sim.phy_mac_stats().expect("stats").rx_delivered_rsu_bsm, 1);
        sim.wireless_mac.handle_data_frame("RSU_1", &frame, 1.01);
        assert_eq!(sim.wireless_mac.app_actions.len(), 1, "重复 (src,seq) 必须被去重");
        assert_eq!(sim.phy_mac_stats().expect("stats").rx_delivered_rsu_bsm, 1);
        sim.wireless_mac.handle_data_frame("RSU_1", &bsm_frame("v1", 4), 1.02);
        assert_eq!(sim.wireless_mac.app_actions.len(), 1, "seq 不大于已见最大值也丢弃（>= 判据）");
        sim.wireless_mac.handle_data_frame("RSU_1", &bsm_frame("v1", 6), 1.03);
        assert_eq!(sim.wireless_mac.app_actions.len(), 2, "更大 seq 接受");
        assert_eq!(sim.phy_mac_stats().expect("stats").rx_delivered_rsu_bsm, 2);
        // 另一发送源独立计数（seenPackets 以 src 为键）。
        sim.wireless_mac.handle_data_frame("RSU_1", &bsm_frame("v2", 0), 1.04);
        assert_eq!(sim.wireless_mac.app_actions.len(), 3, "不同 src 的 seq=0 首见接受");
    }

    #[test]
    fn rsu_vsl_tick_enqueues_broadcast_with_m2b_frame_bits_and_accounts() {
        let mut sim = sim_with(WirelessMode::PhyMac, &[], DEFAULT_WIRELESS_SEED);
        sim.net.end_time = 0.0; // 不排周期事件，只测直接入队动作
        sim.vsl.vsl_zone_edges = vec![1];
        sim.sync_wireless_mac_nodes();
        // 无目标 ⇒ 不入队。
        sim.wireless_mac.emit_rsu_vsl("RSU_1", 0.5);
        assert!(sim.wireless_mac.nodes["RSU_1"].pending_data.is_empty());
        assert_eq!(sim.phy_mac_stats().expect("stats").enqueued, 0);
        // 有目标 + 有区 ⇒ 入队一帧 VSL 广播（帧长同 M2b `vsl_frame_bits`）。
        sim.vsl.rsu_speed_limit_kmh = Some(60.0);
        sim.sync_wireless_mac_nodes();
        sim.wireless_mac.emit_rsu_vsl("RSU_1", 0.5);
        let node = &sim.wireless_mac.nodes["RSU_1"];
        assert_eq!(node.pending_data.len(), 1);
        let frame = &node.pending_data[0];
        assert_eq!(frame.frame_type, FrameType::Data);
        assert_eq!(frame.receiver, ReceiverSelector::Broadcast);
        assert_eq!(frame.size_bits, vsl_frame_bits(60.0) as u32, "VSL 帧长 = (20+54+msgBytes)*8");
        assert!(matches!(frame.payload, Some(AppContent::Vsl { limit_kmh }) if limit_kmh == 60.0));
        assert_eq!(sim.phy_mac_stats().expect("stats").enqueued, 1);
        sim.advance_wireless_mac_events(); // 排空 outbox（无周期事件）
        assert!(sim.vsl.rsu_has_broadcast);
        assert_eq!(sim.vsl.rsu_last_broadcast_kmh, Some(60.0));
        assert_eq!(sim.vsl.last_broadcast_time, 0.5, "记账时刻 = 入队时刻");
        // 有目标但无 VSL 区 ⇒ 不入队（`isVslEnabled`/空区早退）。
        let mut sim2 = sim_with(WirelessMode::PhyMac, &[], DEFAULT_WIRELESS_SEED);
        sim2.net.end_time = 0.0;
        sim2.vsl.rsu_speed_limit_kmh = Some(60.0);
        sim2.sync_wireless_mac_nodes();
        sim2.wireless_mac.emit_rsu_vsl("RSU_1", 0.2);
        assert!(sim2.wireless_mac.nodes["RSU_1"].pending_data.is_empty());
        assert!(!sim2.vsl.rsu_has_broadcast);
    }

    #[test]
    fn obu_vsl_delivery_applies_in_zone_and_clears_on_expiry_tick() {
        let mut sim = sim_with(WirelessMode::PhyMac, &[("v1", true)], DEFAULT_WIRELESS_SEED);
        // 不排周期事件（避免 OBU BSM 与 RSU VSL 同拍碰撞），手动走 RSU 入队 → MAC 发送 → OBU 交付。
        sim.net.end_time = 0.0;
        let type_id = sim.vehicles["v1"].params.type_id;
        sim.vsl.vsl_zone_edges = vec![1];
        sim.vsl.type_base_max_speed.insert(type_id, 30.0);
        sim.vsl.rsu_speed_limit_kmh = Some(60.0);
        sim.sync_wireless_mac_nodes();
        sim.wireless_mac.emit_rsu_vsl("RSU_1", 0.1);
        sim.wireless_mac.tick_mac("RSU_1", 0.1);
        sim.wireless_mac.advance_to(0.2, 0.0);
        sim.advance_wireless_mac_events(); // 排空应用动作（含 RsuBroadcast 记账 + DeliverVsl）
        let st = sim.vsl.phy_vsl.get("v1").expect("VSL applied");
        assert_eq!(st.current_vsl_limit_kmh, Some(60.0));
        assert!(st.active_vsl_source);
        assert_eq!(sim.vsl.type_max_speed.get(&type_id), Some(&(60.0 / 3.6)));
        assert_eq!(sim.phy_mac_stats().expect("stats").rx_delivered_obu_vsl, 1);
        assert!(sim.vsl.rsu_has_broadcast);
        assert_eq!(sim.vsl.rsu_last_broadcast_kmh, Some(60.0));
        assert_eq!(sim.vsl.last_broadcast_time, 0.1, "入队时刻记账");
        // 出区（清空控制区）→ 下一次 OBU 10 Hz 回调（emit_obu_bsm）触发 checkAndClearExpiredVsl。
        sim.vsl.vsl_zone_edges.clear();
        sim.sync_wireless_mac_nodes();
        assert!(sim.wireless_mac.bsm_snapshots["v1"].has_vsl_limit, "前置：快照带限速状态");
        sim.wireless_mac.emit_obu_bsm("v1", 0.2);
        sim.advance_wireless_mac_events();
        assert!(sim.vsl.phy_vsl.get("v1").is_none(), "出区后 10 Hz 回调清出逐车 VSL 状态");
        assert_eq!(sim.vsl.type_max_speed.get(&type_id), Some(&30.0), "共享车型上限恢复 base");
        assert_eq!(sim.phy_mac_stats().expect("stats").rx_delivered_obu_vsl, 1, "清出不计新交付");
    }

    #[test]
    fn phy_mac_prunes_phy_vsl_when_vehicle_no_longer_has_obu() {
        let mut sim = sim_with(WirelessMode::PhyMac, &[("v1", true)], DEFAULT_WIRELESS_SEED);
        sim.vsl.phy_vsl.insert(
            "v1".to_string(),
            PhyVslState { current_vsl_limit_kmh: Some(60.0), active_vsl_source: true },
        );
        sim.vehicles.get_mut("v1").expect("vehicle").params.load_obu = false;
        sim.sync_wireless_mac_nodes();
        assert!(sim.vsl.phy_vsl.is_empty(), "M3 同步时离网/无 OBU 车必须清出逐车 VSL 状态");
    }

    #[test]
    fn stats_are_none_outside_phy_mac_and_zero_for_empty_phy_mac() {
        for mode in [WirelessMode::Ideal, WirelessMode::Phy] {
            let mut cfg = SimConfig::default();
            cfg.wireless_mode = mode;
            let sim = Simulator::new_with_config(net_with_rsu(), 0.1, &cfg);
            assert!(sim.phy_mac_stats().is_none(), "{mode:?} 不暴露 phy_mac 统计");
        }
        let sim = sim_with(WirelessMode::PhyMac, &[], DEFAULT_WIRELESS_SEED);
        let s = sim.phy_mac_stats().expect("phy_mac Some");
        assert_eq!(
            s,
            PhyMacStats {
                enqueued: 0,
                dropped_retry_exhausted: 0,
                tx_started: 0,
                rx_busy: 0,
                rx_below_sensitivity: 0,
                rx_sir_fail: 0,
                rx_delivered_rsu_bsm: 0,
                rx_delivered_obu_vsl: 0,
                nav_updates: 0,
                defer_nav: 0,
                defer_busy: 0,
            },
            "空 phy_mac 统计全零"
        );
    }

    #[test]
    fn phy_mac_seed_replays_identically_and_never_moves_trajectory() {
        let run = |seed: u64| {
            let mut sim = sim_with(WirelessMode::PhyMac, &[("v1", true)], seed);
            // 前提（TD-291 / T-1022）：无 VSL 有效区且无目标限速 ⇒ 无线种子只改无线时序；
            // 若 VSL 可送达，无线种子会经 apply/clear 改车辆行为，不能断言轨迹相同。
            assert!(
                !sim.vsl.has_zone() && sim.vsl.rsu_speed_limit_kmh.is_none(),
                "本测试前提：VSL 不可送达，仅比较车流轨迹字段"
            );
            for _ in 0..4 {
                sim.step();
            }
            let (x, y) = sim.vehicle_sample("v1").expect("vehicle").x_y();
            (sim.phy_mac_stats().expect("stats"), sim.last_bsm_sequence(), sim.wireless_mac.rng, x, y)
        };
        let a = run(DEFAULT_WIRELESS_SEED);
        let b = run(DEFAULT_WIRELESS_SEED);
        assert_eq!(a, b, "同种子重放：统计/BSM 序号/RNG/轨迹逐项一致");
        let c = run(DEFAULT_WIRELESS_SEED + 1);
        assert_ne!(a.2, c.2, "LS_WIRELESS_SEED 改变独立无线 RNG 流");
        assert_eq!((a.3, a.4), (c.3, c.4), "LS_WIRELESS_SEED 不改变车辆轨迹");
    }

    #[test]
    fn bad_phy_rate_programmatic_network_still_transmits_bsm() {
        // TD-290 / T-1021：坏 phyRate 经程序化构造的 Network 进入 M3 时不得让 MAC 卡在 Transmitting。
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let mut sim = sim_with(WirelessMode::PhyMac, &[("v1", true)], DEFAULT_WIRELESS_SEED);
            sim.vehicles.get_mut("v1").expect("vehicle").params.obu_radio.phy_rate_bps = bad;
            for _ in 0..5 {
                sim.step();
            }
            let node = &sim.wireless_mac.nodes["v1"];
            let stats = sim.phy_mac_stats().expect("phy_mac");
            assert_eq!(
                node.state.radio.phy_rate_bps,
                RadioConfig::default().phy_rate_bps,
                "坏 phyRate {bad} 必须在同步时回落默认"
            );
            assert!(stats.enqueued >= 1, "phyRate {bad}：BSM 必须入队");
            assert!(stats.tx_started >= 1, "phyRate {bad}：MAC 必须真正发送（不得静默卡死）");
            assert!(stats.rx_delivered_rsu_bsm >= 1, "phyRate {bad}：RSU 必须收到 BSM");
            assert_ne!(
                node.mac_state,
                MacState::Transmitting,
                "phyRate {bad}：节点不得永久卡在 Transmitting"
            );
        }
    }

    #[test]
    fn defer_nav_and_tx_counters_visible_through_stats_accessor() {
        let mut sim = sim_with(WirelessMode::PhyMac, &[("v1", true)], DEFAULT_WIRELESS_SEED);
        sim.net.end_time = 0.0; // 只测直入队 + 手动 tick，不排周期事件（无 OBU BSM 抢信道）
        sim.sync_wireless_mac_nodes();
        sim.wireless_mac
            .nodes
            .get_mut("v1")
            .unwrap()
            .nav_table
            .insert(CHANNEL_ID.to_string(), 0.0005);
        assert!(sim.wireless_mac.enqueue_data_frame("v1", ReceiverSelector::Broadcast, 1872).is_some());
        sim.wireless_mac.tick_mac("v1", 0.0);
        sim.wireless_mac.advance_to(0.01, 60.0);
        let s = sim.phy_mac_stats().expect("stats");
        assert!(s.defer_nav > 0, "NAV 未到期导致的 DIFS/退避推迟计入 defer_nav");
        assert_eq!(s.defer_busy, 0);
        assert_eq!(s.enqueued, 1);
        assert_eq!(s.tx_started, 1, "广播帧一次发送");
        assert_eq!(s.nav_updates, 1, "RSU_1 可达 ⇒ 写一次 NAV");
        assert_eq!(s.rx_delivered_rsu_bsm, 0, "测试直入队帧无载荷 ⇒ 不交付应用层");
    }
}
