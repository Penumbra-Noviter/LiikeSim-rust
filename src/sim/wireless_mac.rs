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
//! **本票不做（后续票）**：MAC 状态机/握手（T-1012）、应用交付/缓存/去重/统计（T-1013/T-1014）；
//! T-1010 定时拍只入每节点记录与 `app_requests` 队列；T-1011（`channel` 子模块）接入共享信道/
//! 全节点广播/接收判决/重叠干扰/NAV/物理载波侦听，`on_mac_receive` 先只记录（MAC 在 T-1012 接入）。
//! **默认路径零影响**：仅 `PhyMac` 激活（[`WirelessMacControl::is_active`]）；全部容器 `BTreeMap`/有序
//! `Vec`，不读 `HashMap` 迭代序；本模块 RNG 与 `Simulator.rng` / `WirelessControl.rng` 完全分离。

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use self::channel::{ActiveTx, ChannelState, DeliveredRx, MacFrame, NodeState};
use super::wireless::WirelessMode;
use super::Simulator;

mod channel;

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

/// 事件种类（周期拍 + 一次性 PHY/MAC 收发事件）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EventKind {
    /// MAC tick 定时拍（`NodeV2X.activate` → `MacLayer.tick`）；`stream ∈ {0, 1}` 对应两次 `activate`。
    MacTick { stream: usize },
    /// OBU 10 Hz BSM 请求拍（`OBUAppLayer.startBSMBroadcast`：同拍先 `checkAndClearExpiredVsl` 再发 BSM）。
    ObuBsm,
    /// RSU 1 Hz VSL 广播周期拍（`RSUAppLayer.startVSLControl` → `updateAndBroadcastVsl`）。
    RsuVsl,
    /// `PhyLayer.broadcast/unicast` 的 `scheduleAt(time, alive, performSend*)`（`PhyLayer.java:156-166`）。
    /// T-1011A 的 PHY 发送入口 `send_frame` 在 T-1012 由 MAC 队列接线前只有测试调用
    /// （`channel` 模块整体 `#![allow(dead_code)]`，T-1012 接线后移除）。
    #[cfg_attr(not(test), allow(dead_code))]
    TxStart,
    /// `onRxStart` 事件（接收开始时刻；`PhyLayer.java:194,221`）。
    RxStart,
    /// `onRxEnd` 事件（接收结束时刻；`PhyLayer.java:67`）。
    RxEnd,
    /// 发送结束任务：清 `isTransmitting` + `phyChangeState`（`PhyLayer.java:189-193,211-215`）。
    TxEnd,
    /// NAV 写入事件（`updateAllNAV` 在 `receiveTime` 调度；`PhyLayer.java:260-264`）。
    NavUpdate,
}

impl EventKind {
    /// 周期（秒）；续排照 `CommClock.schedulePeriodic(startTime + interval)`。一次性事件返回 `None`。
    fn period_secs(self) -> Option<f64> {
        match self {
            EventKind::MacTick { .. } => Some(MAC_TICK_PERIOD_SECS),
            EventKind::ObuBsm => Some(OBU_BSM_PERIOD_SECS),
            EventKind::RsuVsl => Some(RSU_VSL_PERIOD_SECS),
            EventKind::TxStart
            | EventKind::RxStart
            | EventKind::RxEnd
            | EventKind::TxEnd
            | EventKind::NavUpdate => None,
        }
    }
}

/// 一次性事件的附加载荷（周期拍为 `None`；PHY 事件携带帧/传输/接收功率/NAV 时刻）。
#[derive(Debug, Clone)]
enum EventPayload {
    /// 无载荷（周期拍）。
    None,
    /// `TxStart` 或 `TxEnd` 携带的帧。
    Frame { frame: MacFrame },
    /// `RxStart`（`rx_power` 未算、`receive_end` 为发送时算好的接收结束时刻）或 `RxEnd`（带 `rx_power`）。
    Rx { tx: Arc<ActiveTx>, rx_power: f64, receive_end: f64 },
    /// `NavUpdate`：`navTable[channel] = max(old, until)`。
    Nav { until: f64 },
}

/// 应用层定时拍产生的请求（T-1010 只入每节点队列记录；T-1012/T-1013 接线后由 MAC/交付消费）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum AppRequest {
    /// OBU 10 Hz 拍：`checkAndClearExpiredVsl` + `BSMMessage.sendBSMMessage`（`OBUAppLayer.java:86-91`）。
    Bsm { time: f64 },
    /// RSU 1 Hz 拍：`updateAndBroadcastVsl`（目标/控制区为空时本拍不产生帧；`RSUAppLayer.java:122-131`）。
    VslBroadcast { time: f64 },
}

/// 单一定时流的观察记录（T-1010 观察面；T-1012 起由 MAC 队列/真实交付取代）。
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
    /// 应用请求队列（T-1010 只入队记录；T-1012/T-1013 接线后由 MAC/交付消费）。
    pub(super) app_requests: Vec<AppRequest>,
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
}

/// 一条已排程事件的载荷。
#[derive(Debug, Clone)]
struct ScheduledEvent {
    node_id: String,
    generation: u64,
    kind: EventKind,
    payload: EventPayload,
}

/// 事件时钟时间键：`total_cmp` 总序（`NaN` 排最后、`-0.0 < +0.0`），可直接做 `BTreeMap` 键。
#[derive(Debug, Clone, Copy, PartialEq)]
struct EventTime(f64);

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
    fn schedule_periodic(&mut self, node_id: String, generation: u64, kind: EventKind, start: f64, end_time: f64) {
        // 同 Java `if (startTime >= endTime) return;`（用 `!(start < end)` 让 NaN 也拒）。
        if !(start < end_time) {
            return;
        }
        let order = self.next_order;
        self.next_order += 1;
        self.events.insert(
            (EventTime(start), order),
            ScheduledEvent { node_id, generation, kind, payload: EventPayload::None },
        );
    }

    /// 照 `CommClock.scheduleAt` 排一条一次性事件（`CommClock.java:33-39`）：节点未注册则返回 `false`
    /// （不排程）；事件派发时仍按 alive 守卫（代次）检查。
    #[cfg_attr(not(test), allow(dead_code))]
    fn schedule_at(&mut self, node_id: &str, kind: EventKind, payload: EventPayload, time: f64) -> bool {
        let Some(generation) = self.nodes.get(node_id).map(|node| node.generation) else {
            return false;
        };
        let order = self.next_order;
        self.next_order += 1;
        self.events.insert(
            (EventTime(time), order),
            ScheduledEvent { node_id: node_id.to_string(), generation, kind, payload },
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
            app_requests: Vec::new(),
            state: NodeState::default(),
            receiving: None,
            is_transmitting: false,
            nav_table: BTreeMap::new(),
            rx_delivered: 0,
            last_delivery: None,
        };
        self.nodes.insert(node_id.clone(), node);
        match kind {
            NodeKind::Obu => {
                for stream in 0..2 {
                    let offset = self.next_tick_offset();
                    let kind = EventKind::MacTick { stream };
                    self.schedule_periodic(node_id.clone(), generation, kind, now + offset, end_time);
                }
                self.schedule_periodic(node_id, generation, EventKind::ObuBsm, now, end_time);
            }
            NodeKind::Rsu => {
                let offset = self.next_tick_offset();
                let kind = EventKind::MacTick { stream: 0 };
                self.schedule_periodic(node_id.clone(), generation, kind, now + offset, end_time);
                self.schedule_periodic(node_id.clone(), generation, EventKind::RsuVsl, now, end_time);
                let offset = self.next_tick_offset();
                let kind = EventKind::MacTick { stream: 1 };
                self.schedule_periodic(node_id, generation, kind, now + offset, end_time);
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
            #[cfg(test)]
            self.trace.push((time, event.node_id.clone(), event.kind));
            let ScheduledEvent { node_id, generation, kind, payload } = event;
            match kind {
                EventKind::MacTick { stream } => {
                    if let Some(node) = self.nodes.get_mut(&node_id) {
                        node.mac_ticks[stream].record(time);
                        self.mac_tick_events += 1;
                    }
                }
                EventKind::ObuBsm => {
                    if let Some(node) = self.nodes.get_mut(&node_id) {
                        node.bsm_requests.record(time);
                        node.app_requests.push(AppRequest::Bsm { time });
                        self.bsm_request_events += 1;
                    }
                }
                EventKind::RsuVsl => {
                    if let Some(node) = self.nodes.get_mut(&node_id) {
                        node.vsl_ticks.record(time);
                        node.app_requests.push(AppRequest::VslBroadcast { time });
                        self.vsl_tick_events += 1;
                    }
                }
                EventKind::TxStart => {
                    if let EventPayload::Frame { frame, .. } = payload {
                        self.perform_send_frame(&node_id, time, frame);
                    }
                }
                EventKind::RxStart => {
                    if let EventPayload::Rx { tx, receive_end, .. } = payload {
                        self.on_rx_start(&node_id, tx, receive_end);
                    }
                }
                EventKind::RxEnd => {
                    if let EventPayload::Rx { tx, rx_power, .. } = payload {
                        self.on_rx_end(&node_id, tx, rx_power, time);
                    }
                }
                EventKind::TxEnd => {
                    if let EventPayload::Frame { frame, .. } = payload {
                        self.on_tx_end(&node_id, &frame, time);
                    }
                }
                EventKind::NavUpdate => {
                    if let EventPayload::Nav { until } = payload {
                        self.apply_nav(&node_id, until);
                    }
                }
            }
            // 周期续排：`schedulePeriodic(startTime + interval)`（重复加法同 Java 式）；一次性事件不续排。
            if let Some(period) = kind.period_secs() {
                self.schedule_periodic(node_id, generation, kind, time + period, end_time);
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
    }

    /// 推进 `phy_mac` 事件时钟到本步 deadline（`current_time() + dt`，与 `flush_wireless` 同口径）。
    pub(super) fn advance_wireless_mac_events(&mut self) {
        let deadline = self.current_time() + self.dt;
        let end_time = self.net.end_time;
        self.wireless_mac.advance_to(deadline, end_time);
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
        assert_eq!(
            v.app_requests
                .iter()
                .filter(|a| matches!(a, AppRequest::Bsm { .. }))
                .count(),
            4,
            "每拍入应用请求队列"
        );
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
        let vsl_requests: Vec<f64> = r
            .app_requests
            .iter()
            .filter_map(|a| match a {
                AppRequest::VslBroadcast { time } => Some(*time),
                _ => None,
            })
            .collect();
        assert_eq!(vsl_requests.len(), 3);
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
            assert_eq!(a.app_requests, b.app_requests, "{id} 应用请求队列不一致");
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
        // Ideal 圆内 BSM 缓存 / 生成序序号 / VSL latch 均不得被 phy_mac 走到。
        assert!(sim.vsl.bsms.is_empty(), "phy_mac 不得走 Ideal 圆内 BSM 缓存");
        assert_eq!(sim.last_bsm_sequence(), 0);
        assert!(!sim.vsl.rsu_has_broadcast, "phy_mac 不得走 Ideal 1 Hz VSL 记账");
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
}
