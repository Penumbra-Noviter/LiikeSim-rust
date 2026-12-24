//! M3 PHY 共享信道（T-1011A / 批次 229；ADR-31 拟定）：活跃传输表、全节点广播、接收开始/结束
//! 判决与重叠干扰 SIR。
//!
//! **源码锚**（`F:\rs\decompiled\com\nj\simapp\simulation\wireless\`）：
//! - `PhyLayer.send` / `performSendBroadcast`（`PhyLayer.java:142-223`）：发送广播把活跃传输加进
//!   共享 `Channel`，对除发送者外**当前全部节点**按 `receiveStart = sendTime + d/c` 调度接收开始，
//!   `receiveEnd = receiveStart + sizeBits/sender.phyRate`；发送结束任务清 `isTransmitting` 并回调
//!   `MacLayer.phyChangeState`；
//! - `PhyLayer.onRxStart`（`:55-68`）：同信道已在接收 ⇒ `rx_busy`；`rx < sensitivity`（严格 `<`）⇒
//!   `below_sensitivity`；否则占接收槽并调度 `onRxEnd(tx, endTime, rxPower)`（`rxPower` 在接收开始时算）；
//! - `PhyLayer.onRxEnd`（`:70-88`）：干扰 = `noiseFloor_mW` + 与目标**发送窗口**重叠的活跃传输功率
//!   （`Channel.getOverlappingTransmissionsAtReceiver`，`Channel.java:53-66`）+ Doppler 噪声
//!   （`estimateDopplerNoisePower`，`:98-113`）；`SIR = rxPower - interference_dBm`，`SIR >= minSIR`
//!   才交付（相等接收，NaN 拒绝）；
//! - `Channel.cleanup`（`Channel.java:29-31`）：每个事件派发前移除 `endTime < now` 的活跃传输
//!   （`endTime` 是**发送者**发送结束时刻）；
//! - `CommClock.runUntil`（`CommClock.java:24-31`）：`cleanupAll(currentTime)` 在每个事件任务前执行。
//!
//! **T-1011B 补**：NAV 可达性写入、物理载波侦听（`energyDetectionThreshold_dBm=0.0`，LiikeSim 6 参构造
//! 未赋值）、`MacFrame.setDuration` 固定 6e6 口径、阴影缓存/确定性/单播测试。**T-1012** 接 MAC 状态机
//! （届时删除模块级 `allow(dead_code)`）。
//!
//! **确定性约定**：节点遍历用 `BTreeMap`（id 字典序），活跃传输按 `tx_id` 插入序（单调递增）；
//! 随机流只用 `WirelessMacControl.rng`（`LS_WIRELESS_SEED` 独立流），与车流 RNG / M2 RNG 隔离。
//! Java `ThreadLocalRandom` 未播种 ⇒ 同分布复刻，不逐值对齐；`CommClock` 同刻事件无稳定序 ⇒ 本实现显式
//! `(event_time, 插入序)`（见 `wireless_mac.rs`）。

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::Arc;

use super::super::wireless::{
    CARRIER_FREQUENCY_HZ, NAKAGAMI_M, NAKAGAMI_OMEGA, PATH_LOSS_D0, PATH_LOSS_EXPONENT,
    SHADOWING_SIGMA_DB, SPEED_OF_LIGHT_MPS, close_enough, doppler_noise_mw, path_loss_db,
    wireless_gaussian, wireless_sample_gamma,
};
use super::{EventKind, EventPayload, EventTime, ScheduledEvent, WirelessMacControl};
use crate::network::RadioConfig;

/// 唯一信道名（`ProtocolConfig.channelId = "5.9GHz"`，`ProtocolConfig.java:12`；载频实参仍是 2.4 GHz）。
pub(super) const CHANNEL_ID: &str = "5.9GHz";

/// 节点无线电/位置快照（每交通步同步一次；Java `computeRxPower` 读 `Node.getX/getY/getVx/getVy`
/// 与 `PhyLayer` 的无线电参数）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::sim) struct NodeState {
    /// 节点 x 坐标（m）。
    pub(super) x: f64,
    /// 节点 y 坐标（m）。
    pub(super) y: f64,
    /// 速度 x 分量（m/s）。
    pub(super) vx: f64,
    /// 速度 y 分量（m/s）。
    pub(super) vy: f64,
    /// 本节点无线电配置（OBU：`VehicleType.obu_radio`；RSU：`Rsu.radio`）。
    pub(super) radio: RadioConfig,
}

impl Default for NodeState {
    fn default() -> Self {
        Self { x: 0.0, y: 0.0, vx: 0.0, vy: 0.0, radio: RadioConfig::default() }
    }
}

/// `ReceiverSelector` 的子集：广播（除发送者外全部当前节点）或单播（指定节点）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ReceiverSelector {
    /// `BroadcastSelector(sender)`：接收者 = 除 `sender` 外全部节点（`ReceiverSelector.java:93-105`）。
    Broadcast,
    /// `UnicastSelector(target)`：接收者 = 指定节点（`ReceiverSelector.java:107-123`）。
    Unicast(String),
}

/// MAC 帧（`MacFrame.java:11-104` 的最小承载；`frame_type`/`duration`/承载在 T-1011B/T-1013 补）。
#[derive(Debug, Clone)]
pub(super) struct MacFrame {
    /// 发送者 id。
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) sender_id: String,
    /// 接收者选择器。
    pub(super) receiver: ReceiverSelector,
    /// 帧大小（bit；`MacLayer.estimateSize = (20 + payloadBytes)*8` 或控制帧 160）。
    pub(super) size_bits: u32,
    /// 发送端序号。
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) sequence: u32,
}

impl MacFrame {
    /// 构造一帧（`frame.duration`/`frame_type` 由 T-1011B 的 `setDuration` 口径补入）。
    pub(super) fn new(
        sender_id: &str,
        receiver: ReceiverSelector,
        size_bits: u32,
        sequence: u32,
    ) -> Self {
        Self { sender_id: sender_id.to_string(), receiver, size_bits, sequence }
    }
}

/// 一条共享信道上的活跃传输（`Channel.ActiveTransmission`，`Channel.java:86-108`）。
#[derive(Debug, Clone)]
pub(super) struct ActiveTx {
    /// 单调递增传输 id（确定性遍历顺序 = 加入通道顺序）。
    pub(super) id: u64,
    /// 信道名（恒 [`CHANNEL_ID`]）。
    pub(super) channel: String,
    /// 发送者节点 id。
    pub(super) sender_id: String,
    /// 发送时的发射功率快照（`txPowerSnapshot`；`onRxEnd` 的干扰项用它，不是 sender 当前功率）。
    pub(super) tx_power_snapshot: f64,
    /// 传输的 MAC 帧。
    pub(super) frame: MacFrame,
    /// 帧 bit 数（`frame.size_bits as f64`）。
    pub(super) frame_bits: f64,
    /// 发送开始时刻（`PhyLayer.send` 的 `sendTime`）。
    pub(super) start_time: f64,
    /// 发送结束时刻（`sendTime + sizeBits / sender.phyRate`）；`cleanup` 按它淘汰。
    pub(super) end_time: f64,
    /// 发送者状态快照（发送者退出注册表后仍按最后状态参与已调度传输的距离/功率计算）。
    pub(super) sender_state: NodeState,
}

/// 阴影缓存条目（无序节点对；同 `ShadowingModel.ShadowingCacheEntry`，`ShadowingModel.java:29-70`）。
struct ShadowEntry {
    sx: f64,
    sy: f64,
    rx: f64,
    ry: f64,
    shadow_db: f64,
}

/// PHY/信道失败与成功计数（T-1013 起经公开读面暴露）。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct PhyMacCounters {
    /// 已开始发送（`performSend*` 执行）次数。
    pub(super) tx_started: u64,
    /// `onRxStart` 因同信道已在接收而失败（"Busy on channel"）。
    pub(super) rx_busy: u64,
    /// `onRxStart` 因 `rxPower < sensitivity` 失败。
    pub(super) rx_below_sensitivity: u64,
    /// `onRxEnd` 因 `SIR < minSIR` 失败（"Too much interference"）。
    pub(super) rx_sir_fail: u64,
    /// `onRxEnd` 通过并交付给 MAC 的次数。
    pub(super) rx_delivered: u64,
}

impl PhyMacCounters {
    /// 接收计数守恒（测试/诊断）：成功 + busy + 灵敏度不足 + SIR 不足。
    #[cfg(test)]
    fn total_receptions(&self) -> u64 {
        self.rx_delivered + self.rx_busy + self.rx_below_sensitivity + self.rx_sir_fail
    }
}

/// 共享信道状态（`Simulator.wireless_mac.channel`；非 `PhyMac` 恒空）。
#[derive(Default)]
pub(super) struct ChannelState {
    /// 活跃传输：`tx_id → ActiveTx`（BTreeMap 按 id 升序 = 加入顺序，确定性）。
    pub(super) active: BTreeMap<u64, Arc<ActiveTx>>,
    /// 下一个传输 id。
    pub(super) next_tx_id: u64,
    /// 阴影缓存：无序节点对 `(id1, id2)`（字典序）→ 条目。
    shadow_cache: BTreeMap<(String, String), ShadowEntry>,
    /// 失败原因 / 成功 / 发送计数。
    pub(super) counters: PhyMacCounters,
}

/// 一条成功交付给 MAC 的接收记录（T-1011 观察面；T-1012 MAC / T-1013 应用消费）。
#[derive(Debug, Clone)]
pub(in crate::sim) struct DeliveredRx {
    /// 收到的帧。
    pub(super) frame: MacFrame,
    /// 接收开始时刻算出的接收功率（dBm，`onRxEnd` 用它算 SIR）。
    pub(super) rx_power: f64,
    /// 接收结束时刻（`onRxEnd` 的 `processingTime`）。
    pub(super) time: f64,
}

/// 节点间距离（`Node.distanceTo`，`Node.java:17-19`）。
fn distance(a: NodeState, b: NodeState) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// `PhyLayer.estimateDopplerNoisePower` 的径向速度：`this.ownerNode.relativeSpeedTo(tx.sender)`
/// （`Node.java:21-32`：`dir = (receiver - sender)/d`，`relV = v_receiver - v_sender`，点积）。
fn relative_speed_to(receiver: NodeState, sender: NodeState) -> f64 {
    let d = distance(receiver, sender);
    if d < 1.0e-6 {
        return 0.0;
    }
    let dir_x = (receiver.x - sender.x) / d;
    let dir_y = (receiver.y - sender.y) / d;
    (receiver.vx - sender.vx) * dir_x + (receiver.vy - sender.vy) * dir_y
}

impl WirelessMacControl {
    /// 更新一个已注册节点的位置/速度/无线电快照（`Simulator::sync_wireless_mac_nodes` 每步调用）。
    pub(super) fn update_node_state(&mut self, id: &str, state: NodeState) {
        if let Some(node) = self.nodes.get_mut(id) {
            node.state = state;
        }
    }

    /// 发送者状态：节点已退出注册表时回落到发送时快照（Java 仍持 `tx.sender` 引用）。
    fn node_state_or(&self, id: &str, fallback: NodeState) -> NodeState {
        self.nodes.get(id).map(|n| n.state).unwrap_or(fallback)
    }

    /// 广播/单播发送入口（**只调度 `TxStart` 事件**；`PhyLayer.send → broadcast/unicast` 的
    /// `scheduleAt(time, owner::isAlive, performSend*)` 语义见 `PhyLayer.java:142-166`）。
    /// 返回 `false` = 发送者未注册，未排程。
    pub(super) fn send_frame(&mut self, sender_id: &str, send_time: f64, frame: MacFrame) -> bool {
        self.schedule_at(sender_id, EventKind::TxStart, EventPayload::Frame { frame }, send_time)
    }

    /// `performSendBroadcast` / `performSendUnicast`（`PhyLayer.java:168-223`）。
    pub(super) fn perform_send_frame(&mut self, sender_id: &str, send_time: f64, frame: MacFrame) {
        let Some(sender_state) = self.nodes.get(sender_id).map(|n| n.state) else { return };
        if !(sender_state.radio.phy_rate_bps.is_finite() && sender_state.radio.phy_rate_bps > 0.0) {
            return;
        }
        let frame_bits = frame.size_bits as f64;
        let transmission_delay = frame_bits / sender_state.radio.phy_rate_bps;
        let send_end_time = send_time + transmission_delay;
        let tx_id = self.channel.next_tx_id;
        self.channel.next_tx_id += 1;
        let tx = Arc::new(ActiveTx {
            id: tx_id,
            channel: CHANNEL_ID.to_string(),
            sender_id: sender_id.to_string(),
            tx_power_snapshot: sender_state.radio.tx_power_dbm,
            frame: frame.clone(),
            frame_bits,
            start_time: send_time,
            end_time: send_end_time,
            sender_state,
        });
        self.channel.active.insert(tx_id, Arc::clone(&tx));
        self.channel.counters.tx_started += 1;
        if let Some(node) = self.nodes.get_mut(sender_id) {
            node.is_transmitting = true;
        }
        self.schedule_at(sender_id, EventKind::TxEnd, EventPayload::Frame { frame: frame.clone() }, send_end_time);
        // 接收者：广播 = 除发送者外全部当前节点；单播 = 目标节点，不在注册表则不发（`PhyLayer.java:169-171`）。
        let receivers: Vec<String> = match &frame.receiver {
            ReceiverSelector::Broadcast => self
                .nodes
                .keys()
                .filter(|id| id.as_str() != sender_id)
                .cloned()
                .collect(),
            ReceiverSelector::Unicast(target) => {
                if self.nodes.contains_key(target) { vec![target.clone()] } else { Vec::new() }
            }
        };
        for recv_id in receivers {
            let Some(recv_state) = self.nodes.get(&recv_id).map(|n| n.state) else { continue };
            let prop_delay = distance(sender_state, recv_state) / SPEED_OF_LIGHT_MPS;
            let receive_start = send_time + prop_delay;
            let receive_end = receive_start + transmission_delay;
            self.schedule_at(
                &recv_id,
                EventKind::RxStart,
                EventPayload::Rx { tx: Arc::clone(&tx), rx_power: 0.0, receive_end },
                receive_start,
            );
        }
    }

    /// 传播/收包判决链（`PropagationManager.computeRxPower`）：LogDistance → Shadowing → Nakagami。
    /// 消费顺序固定：路径损耗（确定性）→ 阴影（缓存未命中才抽）→ Nakagami（每次抽）。
    /// 接收者不在注册表 ⇒ 返回 `-inf`（永不通过门限）。
    fn compute_rx_power(&mut self, tx_power_dbm: f64, tx: &ActiveTx, receiver_id: &str) -> f64 {
        let Some(receiver) = self.nodes.get(receiver_id).map(|n| n.state) else {
            return f64::NEG_INFINITY;
        };
        let sender = self.node_state_or(&tx.sender_id, tx.sender_state);
        let d = distance(sender, receiver);
        let path_loss = path_loss_db(d, CARRIER_FREQUENCY_HZ, PATH_LOSS_D0, PATH_LOSS_EXPONENT);
        let shadow = self.shadow_db(&tx.sender_id, receiver_id, sender, receiver);
        let gain = wireless_sample_gamma(&mut self.rng, NAKAGAMI_M, NAKAGAMI_OMEGA / NAKAGAMI_M);
        let fading_db = 10.0 * gain.log10();
        tx_power_dbm - path_loss + shadow + fading_db
    }

    /// 阴影 dB（`ShadowingModel.doCalculate`，`:29-43`）：无序节点对 key，`samePosition` = 双方坐标
    /// 各差 `<1e-6` 才复用；否则抽 `N(0, sigma)` 并覆盖缓存。
    fn shadow_db(
        &mut self,
        sender_id: &str,
        receiver_id: &str,
        sender: NodeState,
        receiver: NodeState,
    ) -> f64 {
        let (id1, id2) = if sender_id <= receiver_id {
            (sender_id, receiver_id)
        } else {
            (receiver_id, sender_id)
        };
        let key = (id1.to_string(), id2.to_string());
        if let Some(entry) = self.channel.shadow_cache.get(&key)
            && close_enough(entry.sx, sender.x)
            && close_enough(entry.sy, sender.y)
            && close_enough(entry.rx, receiver.x)
            && close_enough(entry.ry, receiver.y)
        {
            return entry.shadow_db;
        }
        let shadow_db = wireless_gaussian(&mut self.rng) * SHADOWING_SIGMA_DB;
        self.channel.shadow_cache.insert(
            key,
            ShadowEntry { sx: sender.x, sy: sender.y, rx: receiver.x, ry: receiver.y, shadow_db },
        );
        shadow_db
    }

    /// `PhyLayer.onRxStart`（`:55-68`）：在 `receive_start` 事件（事件时刻）执行。
    pub(super) fn on_rx_start(&mut self, receiver_id: &str, tx: Arc<ActiveTx>, receive_end: f64) {
        let Some((generation, receiving, state)) = self
            .nodes
            .get(receiver_id)
            .map(|n| (n.generation, n.receiving, n.state))
        else {
            return;
        };
        if receiving.is_some() {
            self.channel.counters.rx_busy += 1;
            return;
        }
        let rx_power = self.compute_rx_power(tx.tx_power_snapshot, &tx, receiver_id);
        if rx_power < state.radio.sensitivity_dbm {
            self.channel.counters.rx_below_sensitivity += 1;
            return;
        }
        if let Some(node) = self.nodes.get_mut(receiver_id) {
            node.receiving = Some(tx.id);
        }
        let order = self.next_order;
        self.next_order += 1;
        self.events.insert(
            (EventTime(receive_end), order),
            ScheduledEvent {
                node_id: receiver_id.to_string(),
                generation,
                kind: EventKind::RxEnd,
                payload: EventPayload::Rx { tx, rx_power, receive_end },
            },
        );
    }

    /// `PhyLayer.onRxEnd`（`:70-88`）：干扰 = `noiseFloor_mW` + 重叠且 `dist <= interferenceRange` 的
    /// 活跃传输功率（`Channel.getOverlappingTransmissionsAtReceiver`，`:53-66`）+ Doppler 噪声；
    /// `SIR >= minSIR` 才交付（相等接收，NaN 拒绝）。
    pub(super) fn on_rx_end(
        &mut self,
        receiver_id: &str,
        tx: Arc<ActiveTx>,
        rx_power: f64,
        end_time: f64,
    ) {
        let Some(receiver) = self.nodes.get(receiver_id).map(|n| n.state) else { return };
        let sender_state = self.node_state_or(&tx.sender_id, tx.sender_state);
        let radio = receiver.radio;
        let mut interference_mw = 10f64.powf(radio.noise_floor_dbm / 10.0);
        let active: Vec<Arc<ActiveTx>> = self.channel.active.values().cloned().collect();
        for other in active {
            if other.id == tx.id || other.channel != tx.channel {
                continue;
            }
            let other_sender = self.node_state_or(&other.sender_id, other.sender_state);
            let other_dist = distance(other_sender, receiver);
            let prop_delay = other_dist / SPEED_OF_LIGHT_MPS;
            // `Channel.java:59`：transmissionDelay 用**接收者**的 phyRate。
            let transmission_delay = other.frame_bits / radio.phy_rate_bps;
            let receive_start = other.start_time + prop_delay;
            let receive_end = receive_start + transmission_delay;
            // 与目标**发送窗口** `[tx.start_time, tx.end_time]` 闭区间重叠。
            if !(receive_start <= tx.end_time && tx.start_time <= receive_end) {
                continue;
            }
            // `PhyLayer.java:74`：`other.sender.distanceTo(owner) > interferenceRange` 才跳过（相等仍计）。
            if other_dist > radio.interference_distance_m {
                continue;
            }
            let other_rx = self.compute_rx_power(other.tx_power_snapshot, &other, receiver_id);
            interference_mw += 10f64.powf(other_rx / 10.0);
        }
        let radial = relative_speed_to(receiver, sender_state);
        interference_mw += doppler_noise_mw(radial, CARRIER_FREQUENCY_HZ, radio.noise_floor_dbm);
        let interference_dbm = 10.0 * interference_mw.log10();
        let sir_db = rx_power - interference_dbm;
        if sir_db >= radio.min_sir_db {
            self.on_mac_receive(receiver_id, tx.frame.clone(), rx_power, end_time);
        } else {
            self.channel.counters.rx_sir_fail += 1;
        }
        if let Some(node) = self.nodes.get_mut(receiver_id)
            && node.receiving == Some(tx.id)
        {
            node.receiving = None;
        }
    }

    /// 成功接收的 MAC 交付入口（`PhyLayer.onRxEnd → ownerNode.getMacLayer().onReceive(frame, rssi,
    /// processingTime)`）。T-1011A 只记录（MAC 状态机在 T-1012、应用交付在 T-1013 接入）。
    fn on_mac_receive(&mut self, receiver_id: &str, frame: MacFrame, rx_power: f64, time: f64) {
        self.channel.counters.rx_delivered += 1;
        if let Some(node) = self.nodes.get_mut(receiver_id) {
            node.rx_delivered += 1;
            node.last_delivery = Some(DeliveredRx { frame, rx_power, time });
        }
    }

    /// 发送结束任务（`PhyLayer.performSend*.scheduleAt(sendEndTime, ...)`，`:189-193,211-215`）：
    /// 清 `isTransmitting` 并回调 `MacLayer.phyChangeState(frame, sendEndTime)`（T-1012 接入状态机）。
    pub(super) fn on_tx_end(&mut self, sender_id: &str, frame: &MacFrame, time: f64) {
        if let Some(node) = self.nodes.get_mut(sender_id) {
            node.is_transmitting = false;
        }
        self.on_phy_change_state(sender_id, frame, time);
    }

    /// `MacLayer.phyChangeState` 回调（`MacLayer.java:289-326`）；T-1012 在此实现 MAC 状态转移。
    fn on_phy_change_state(&mut self, _sender_id: &str, _frame: &MacFrame, _time: f64) {}

    /// `Channel.cleanup`（`Channel.java:29-31`）：移除 `end_time < now` 的活跃传输。
    pub(super) fn cleanup_channel(&mut self, now: f64) {
        self.channel.active.retain(|_, tx| !(tx.end_time < now));
    }

    /// 测试/诊断：当前活跃传输条数。
    #[cfg(test)]
    fn active_len(&self) -> usize {
        self.channel.active.len()
    }
}

#[cfg(test)]
mod tests {
    use super::super::NodeKind;
    use super::*;
    use crate::sim::wireless::DEFAULT_WIRELESS_SEED;
    use crate::sim::wireless::WirelessMode;

    /// 可控无线电：强发射、极高灵敏度/极低 SIR 门限（只测几何/重叠路径时用）。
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

    /// 永不接收的发射者（只当干扰源/发送者）：灵敏度 +1000 dBm 高于任何 rx。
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
        // now >= end_time ⇒ 不排周期定时器（纯 PHY 构造测试只用显式 send_frame）。
        c.sync(&active, 0.0, 0.0);
        for (id, _, st) in nodes {
            c.update_node_state(id, *st);
        }
        c
    }

    fn bsm_frame(sender: &str, seq: u32) -> MacFrame {
        MacFrame::new(sender, ReceiverSelector::Broadcast, 1872, seq)
    }

    #[test]
    fn broadcast_reaches_all_other_nodes_and_sender_ends_transmitting() {
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, deaf_radio())),
                ("B", NodeKind::Obu, state(30.0, 0.0, strong_radio())),
                ("RSU_1", NodeKind::Rsu, state(10.0, 0.0, strong_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        assert!(c.send_frame("A", 0.0, bsm_frame("A", 7)));
        c.advance_to(0.01, 0.0);
        assert_eq!(c.channel.counters.tx_started, 1);
        assert_eq!(c.channel.counters.rx_delivered, 2, "B 与 RSU_1 各收到 1 条，A 不收自己的帧");
        for id in ["B", "RSU_1"] {
            let node = &c.nodes[id];
            assert_eq!(node.rx_delivered, 1, "{id} 收到 1 条");
            let d = node.last_delivery.as_ref().expect("delivery");
            assert_eq!(d.frame.sender_id, "A");
            assert_eq!(d.frame.sequence, 7);
            assert!(d.time > 0.0, "接收结束时刻应 > 0");
            assert!(d.rx_power.is_finite());
            assert!(!node.is_transmitting);
            assert_eq!(node.receiving, None, "接收槽必须释放");
        }
        assert_eq!(c.nodes["A"].rx_delivered, 0, "发送者不得接收自己的广播");
        assert!(c.nodes["A"].last_delivery.is_none());
        assert!(!c.nodes["A"].is_transmitting, "发送结束后清 isTransmitting");
        assert_eq!(c.active_len(), 0, "RxEnd 事件前 cleanup 已按 end_time 淘汰");
        assert_eq!(c.channel.counters.total_receptions(), 2, "接收计数守恒：成功 2 + 其余失败 0");
    }

    #[test]
    fn on_rx_start_rx_busy_when_already_receiving() {
        // A 与 B 同刻等距广播（同刻 TxStart，按插入序）：R 先收 A 的 RxStart，再收 B 的 RxStart ⇒ rx_busy。
        // 同时发送的两帧 send end 相同；RxEnd 前 cleanup 按 `end_time < now` 淘汰（prop > 0），
        // 干扰表为空 ⇒ A 的 SIR 仍通过（Java cleanup 先于任务：Channel.java:29-31 + CommClock.java:28）。
        // 位置对称（A/B 与 R 等距；A-B 相距 20 m 且灵敏度 +1000 拒收，避免零距离 +inf-inf NaN 夹具）。
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 10.0, deaf_radio())),
                ("B", NodeKind::Obu, state(0.0, -10.0, deaf_radio())),
                ("R", NodeKind::Rsu, state(30.0, 0.0, strong_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        assert!(c.send_frame("A", 0.0, bsm_frame("A", 1)));
        assert!(c.send_frame("B", 0.0, bsm_frame("B", 2)));
        c.advance_to(0.01, 0.0);
        assert_eq!(c.channel.counters.rx_delivered, 1, "R 只收到先到的 A 帧");
        assert_eq!(c.channel.counters.rx_busy, 1, "B 的 RxStart 落在 R 接收 A 期间 ⇒ busy");
        assert_eq!(c.channel.counters.rx_sir_fail, 0, "同时发送且同 send end 的 B 在 RxEnd 前已被清理");
        assert_eq!(c.channel.counters.rx_below_sensitivity, 2, "A/B 互收因灵敏度 +1000 被拒");
        assert_eq!(c.nodes["R"].last_delivery.as_ref().expect("delivery").frame.sequence, 1);
    }

    #[test]
    fn delayed_overlapping_transmission_raises_interference_and_fails_sir() {
        // A 在 t=0 广播；B 在 t=100us 开始（落在 A 的 312us 发送窗口内）。R 先收 A，B 的 RxStart 为 busy；
        // A 的 RxEnd 时 B 仍活跃（end = 100us + 312us > A 的 receiveEnd ≈ 312us）⇒ B 计入干扰；
        // 等距强干扰使 SIR ≈ 0 dB < default minSIR 10 ⇒ sir_too_low，A 不交付。
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, deaf_radio())),
                ("B", NodeKind::Obu, state(30.0, 0.0, deaf_radio())),
                ("R", NodeKind::Rsu, state(30.0, 30.0, strong_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        let mut rx_radio = strong_radio();
        rx_radio.min_sir_db = 10.0;
        c.update_node_state("R", state(30.0, 30.0, rx_radio));
        assert!(c.send_frame("A", 0.0, bsm_frame("A", 1)));
        assert!(c.send_frame("B", 0.0001, bsm_frame("B", 2)));
        c.advance_to(0.01, 0.0);
        assert_eq!(c.channel.counters.rx_busy, 1, "B 的 RxStart 在 R 接收 A 时到达");
        assert_eq!(c.channel.counters.rx_delivered, 0, "干扰使 A 的 SIR 不达标");
        assert_eq!(c.channel.counters.rx_sir_fail, 1);
        assert!(c.nodes["R"].last_delivery.is_none());

        // 对照：只发 A（无 B 干扰）⇒ 同参数同位置应交付。
        let mut solo = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, deaf_radio())),
                ("R", NodeKind::Rsu, state(30.0, 30.0, rx_radio)),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        assert!(solo.send_frame("A", 0.0, bsm_frame("A", 1)));
        solo.advance_to(0.01, 0.0);
        assert_eq!(solo.channel.counters.rx_delivered, 1, "无干扰时 A 必须交付");
        assert_eq!(solo.channel.counters.rx_sir_fail, 0);
    }

    #[test]
    fn interference_outside_range_is_not_counted() {
        // B 离 R 80 m，R 的 interferenceDistance = 50 m（严格 > 才跳过 ⇒ 80 > 50 跳过其干扰）；
        // A 仅 50 dBm（30 m 处 rx ≈ -34 dBm），B 100 dBm（80 m 处 rx ≈ +3 dBm）：若误计 B 的干扰，
        // SIR ≈ -37 dB < 10 ⇒ A 会被拒；正确跳过 ⇒ A 交付。
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, RadioConfig { tx_power_dbm: 50.0, ..deaf_radio() })),
                ("B", NodeKind::Obu, state(110.0, 0.0, deaf_radio())),
                ("R", NodeKind::Rsu, state(30.0, 0.0, strong_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        let mut radio = strong_radio();
        radio.min_sir_db = 10.0;
        radio.interference_distance_m = 50.0;
        c.update_node_state("R", state(30.0, 0.0, radio));
        assert!(c.send_frame("A", 0.0, bsm_frame("A", 1)));
        assert!(c.send_frame("B", 0.0001, bsm_frame("B", 2)));
        c.advance_to(0.01, 0.0);
        assert_eq!(c.nodes["R"].rx_delivered, 1, "干扰距离外的 B 不得压低 A 的 SIR");
        assert_eq!(c.channel.counters.rx_delivered, 1);
        assert_eq!(c.channel.counters.rx_sir_fail, 0);
    }

    #[test]
    fn sensitivity_and_sir_equality_boundaries_are_accepting() {
        // 先用同种子探针跑一遍完整发送序列，读出 onRxStart 算出的 rxPower；再以同一序列 + 相等门限重放：
        // rx == sensitivity 必须接收（`<` 才丢）；SIR == minSIR 必须接收（`>=`）。
        let mk = |sens: f64, min_sir: f64| {
            let mut c = control_with(
                &[
                    ("A", NodeKind::Obu, state(0.0, 0.0, deaf_radio())),
                    ("R", NodeKind::Rsu, state(30.0, 0.0, RadioConfig { sensitivity_dbm: sens, min_sir_db: min_sir, ..strong_radio() })),
                ],
                DEFAULT_WIRELESS_SEED,
            );
            assert!(c.send_frame("A", 0.0, bsm_frame("A", 1)));
            c.advance_to(0.01, 0.0);
            c
        };
        let probe = mk(-1000.0, -1000.0);
        let rx = probe.nodes["R"].last_delivery.as_ref().expect("probe delivery").rx_power;
        // 1) 灵敏度边界：rx 恰等于 sensitivity 必须接收。
        let eq = mk(rx, -1000.0);
        assert_eq!(eq.nodes["R"].rx_delivered, 1, "rx == sensitivity 必须接收（< 才丢）");
        // 2) 高 1 ULP ⇒ `<` 成立，丢弃（below_sensitivity）。
        let above = f64::from_bits(rx.to_bits() + 1);
        let strict = mk(above, -1000.0);
        assert_eq!(strict.nodes["R"].rx_delivered, 0, "rx 低于 sensitivity 1 ULP 必须丢");
        assert_eq!(strict.channel.counters.rx_below_sensitivity, 1);

        // 3) SIR 边界：单发（静止车 Doppler = 0）干扰只有 noiseFloor。
        let noise_floor_dbm = strong_radio().noise_floor_dbm;
        let sir = rx - noise_floor_dbm;
        let eq_sir = mk(-1000.0, sir);
        assert_eq!(eq_sir.nodes["R"].rx_delivered, 1, "SIR == minSIR 必须接收（>=）");
        let above_sir = f64::from_bits(sir.to_bits() + 1);
        let strict_sir = mk(-1000.0, above_sir);
        assert_eq!(strict_sir.nodes["R"].rx_delivered, 0, "SIR 低于 minSIR 1 ULP 必须丢");
        assert_eq!(strict_sir.channel.counters.rx_sir_fail, 1);
    }
}
