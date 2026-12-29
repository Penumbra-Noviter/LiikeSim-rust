//! M3 PHY 共享信道（ADR-31）：活跃传输表、全节点广播、接收开始/结束
//! 判决、重叠干扰 SIR、NAV、物理载波侦听与 `MacFrame.setDuration`。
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
//!   （`endTime` 是**发送者**发送结束时刻）；`CommClock.runUntil`（`CommClock.java:24-31`）在任务前 cleanup；
//! - `PhyLayer.updateAllNAV`（`:257-275`）：仅 `computeRxPower >= sensitivity`（`isTxReachable`）的节点在
//!   `sendTime + d/c` 写 `navTable[channel] = max(old, receiveTime + frame.duration)`；
//! - `PhyLayer.isPhysicalCarrierIdleAt` / `computeNoisePower`（`:119-140`）：`noiseFloor_mW` + 干扰距离内
//!   （严格 `<`）且时刻 `[time, time+prop]` 被覆盖的活跃传输的 `computeRxPower`（发送者**当前** txPower）
//!   之和 `< energyDetectionThreshold_dBm`；**LiikeSim 6 参构造的 `energyDetectionThreshold_dBm = 0.0`**
//!   （`PhyLayer.java:45-53` 未赋值该字段；`OBU.java:24` / `RSU.java:33` 走 6 参构造；`config.properties:21`
//!   的 `-85` 只在无参构造被读到）——按源码保留，见 [`ENERGY_DETECTION_THRESHOLD_DBM`] 与测试；
//! - `MacFrame.setDuration`（`MacFrame.java:37-57`）：固定 **6e6 bps**（与节点实际 phyRate 无关）：
//!   DATA/Beacon = `size/6e6 + SIFS + 896/6e6`；RTS = `2*160/6e6 + 3*SIFS + 2*896/6e6`（`this.sizeBits`
//!   两次 + CTS/ACK 各 896；`MacFrame.java:41` 为 3 个 SIFS）；CTS = `2*160/6e6 + 2*SIFS + 896/6e6`；ACK = 0。
//!   `Phy80211p.java:13-36`：SIFS=3.2e-5、slot=1.3e-5、DIFS=5.8e-5、ACK/CTS 896 bit。
//!
//! **接线状态**：已接 MAC 状态机与应用交付；模块级 `allow(dead_code)` 已删除。
//!
//! **确定性约定**：节点遍历用 `BTreeMap`（id 字典序），活跃传输按 `tx_id` 插入序（单调递增）；
//! 随机流只用 `WirelessMacControl.rng`（`LS_WIRELESS_SEED` 独立流），与车流 RNG / M2 RNG 隔离。
//! Java `ThreadLocalRandom` 未播种 ⇒ 同分布复刻，不逐值对齐；`CommClock` 同刻事件无稳定序 ⇒ 本实现显式
//! `(event_time, 插入序)`（见 `wireless_mac.rs`）。

use std::collections::BTreeMap;
use std::sync::Arc;

use super::super::wireless::{
    CARRIER_FREQUENCY_HZ, NAKAGAMI_M, NAKAGAMI_OMEGA, PATH_LOSS_D0, PATH_LOSS_EXPONENT,
    SPEED_OF_LIGHT_MPS, ShadowingCache, doppler_noise_mw_with_floor, wireless_sample_gamma,
};
use super::{Event, EventTime, ScheduledEvent, WirelessMacControl};
use crate::network::RadioConfig;
use crate::sim::Bsm;

/// 唯一信道名（`ProtocolConfig.channelId = "5.9GHz"`，`ProtocolConfig.java:12`；载频实参仍是 2.4 GHz）。
pub(super) const CHANNEL_ID: &str = "5.9GHz";
/// `PhyLayer` 能量检测门限：LiikeSim 的 OBU/RSU 6 参构造（`NodeV2X.java:59-67`）未赋值该字段 ⇒ Java
/// `double` 默认 `0.0` dBm（`config.properties:21` 的 `-85` 只在无参 `PhyLayer(node)` 被读取）。
pub(super) const ENERGY_DETECTION_THRESHOLD_DBM: f64 = 0.0;
/// `Phy80211p.slotTime`（`Phy80211p.java:19-21`）。
pub(super) const SLOT_TIME_SECS: f64 = 1.3e-5;
/// `Phy80211p.sifsTime`（`Phy80211p.java:13-16`）。
pub(super) const SIFS_SECS: f64 = 3.2e-5;
/// `Phy80211p.difsTime = sifs + 2*slot`（`Phy80211p.java:23-26`）。
pub(super) const DIFS_SECS: f64 = SIFS_SECS + 2.0 * SLOT_TIME_SECS;
/// `MacFrame.setDuration` 固定用 6e6 bps（`MacFrame.java:37-57`，与节点实际 `phyRate` 无关）。
pub(super) const FIXED_PHY_RATE_BPS: f64 = 6_000_000.0;
/// `Phy80211p.getAckSizeBits()`（`Phy80211p.java:28-31`）。
pub(super) const ACK_BITS: f64 = 896.0;
/// `Phy80211p.getCtsSizeBits()`（`Phy80211p.java:33-36`）。
pub(super) const CTS_BITS: f64 = 896.0;

/// 噪声底 dBm → mW（`dBmToMilliWatt`）：节点同步时算一次。
#[inline]
pub(super) fn noise_floor_mw(noise_floor_dbm: f64) -> f64 {
    10f64.powf(noise_floor_dbm / 10.0)
}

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
    /// `radio.noise_floor_dbm` 折算的 mW（与 `10f64.powf(noise_floor_dbm/10.0)` 同值，只算一次）。
    pub(super) noise_floor_mw: f64,
}

impl Default for NodeState {
    fn default() -> Self {
        let radio = RadioConfig::default();
        Self {
            x: 0.0,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
            radio,
            noise_floor_mw: noise_floor_mw(radio.noise_floor_dbm),
        }
    }
}

/// `ReceiverSelector` 的子集：广播（除发送者外全部当前节点）或单播（指定节点）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::sim) enum ReceiverSelector {
    /// `BroadcastSelector(sender)`：接收者 = 除 `sender` 外全部节点（`ReceiverSelector.java:93-105`）。
    Broadcast,
    /// `UnicastSelector(target)`：接收者 = 指定节点（`ReceiverSelector.java:107-123`）。
    Unicast(String),
}

impl ReceiverSelector {
    /// `isReceiver(node)`（`ReceiverSelector.java:101-118`）。
    pub(super) fn receives(&self, sender_id: &str, node_id: &str) -> bool {
        match self {
            Self::Broadcast => node_id != sender_id,
            Self::Unicast(target) => target == node_id,
        }
    }
}

/// `MacFrame.FrameType`（`MacFrame.java:95-102`）；DATA 之外的 RTS/CTS/ACK 供 MAC 状态机使用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FrameType {
    /// 数据帧（BSM / VSL 广播或单播）。
    Data,
    /// RTS 握手帧（160 bit）。
    Rts,
    /// CTS 握手帧（160 bit）。
    Cts,
    /// ACK 帧（160 bit，`MacFrame.setDuration` 下 duration = 0）。
    Ack,
}

/// 应用层载荷（`AppDataPayload` / `BSMMessage` / VSL 文本的 M3 建模；文本长度只在帧长体现）。
#[derive(Debug, Clone)]
pub(super) enum AppContent {
    /// OBU 广播的 BSM（接收时在 RSU 侧写 `receive_time` 并入缓存）。
    Bsm(Bsm),
    /// RSU 广播的 VSL 限速（接收时在 OBU 侧走 `deliver_vsl_downlink` 语义）。
    Vsl { limit_kmh: f64 },
}

/// MAC 帧（`MacFrame.java:11-104` 的最小承载 + M3 应用载荷）。
#[derive(Debug, Clone)]
pub(in crate::sim) struct MacFrame {
    /// 帧类型（MAC 状态机消费）。
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) frame_type: FrameType,
    /// 发送者 id。
    pub(super) sender_id: String,
    /// 接收者选择器。
    pub(super) receiver: ReceiverSelector,
    /// 帧大小（bit；`MacLayer.estimateSize = (20 + payloadBytes)*8` 或控制帧 160）。
    pub(super) size_bits: u32,
    /// 发送端序号（兼作网络层 `(src, seq)` 去重键；单入队路径下两者同序同值）。
    pub(super) sequence: u32,
    /// `MacFrame.setDuration`（固定 6e6 bps 口径）算出的 NAV 占用时长（秒）。
    pub(super) duration: f64,
    /// 应用层载荷（数据帧 BSM/VSL；控制帧与测试直入队帧为 `None`）。
    /// 共享 `Arc`：事件/在途传输/接收记录只克隆指针，避免每次调度深拷贝 BSM。
    pub(super) payload: Option<Arc<AppContent>>,
}

/// 身份比较只比协议字段（类型/发送者/接收者/长度/序号）；`duration` 由前五项派生，
/// `payload` 不参与「队首是否 == 在途帧」判断。
impl PartialEq for MacFrame {
    fn eq(&self, other: &Self) -> bool {
        self.frame_type == other.frame_type
            && self.sender_id == other.sender_id
            && self.receiver == other.receiver
            && self.size_bits == other.size_bits
            && self.sequence == other.sequence
    }
}

impl MacFrame {
    /// 构造一帧并照 `MacFrame.setDuration`（固定 6e6 bps）计算 `duration`：
    /// DATA/Beacon = `size/6e6+SIFS+896/6e6`；RTS = `2*size/6e6+3*SIFS+2*896/6e6`（`size` 为帧自身
    /// 160 bit；`MacFrame.java:41` 的 `txTime+SIFS+CTS+SIFS+txTime+SIFS+ACK`）；CTS =
    /// `2*size/6e6+2*SIFS+896/6e6`；ACK = 0。
    pub(super) fn new(
        frame_type: FrameType,
        sender_id: &str,
        receiver: ReceiverSelector,
        size_bits: u32,
        sequence: u32,
    ) -> Self {
        let tx_time = |bits: f64| bits / FIXED_PHY_RATE_BPS;
        let bits = size_bits as f64;
        let duration = match frame_type {
            FrameType::Data => tx_time(bits) + SIFS_SECS + tx_time(ACK_BITS),
            FrameType::Rts => {
                tx_time(bits) + SIFS_SECS + tx_time(CTS_BITS) + SIFS_SECS + tx_time(bits)
                    + SIFS_SECS + tx_time(ACK_BITS)
            }
            FrameType::Cts => tx_time(bits) + SIFS_SECS + tx_time(bits) + SIFS_SECS + tx_time(ACK_BITS),
            FrameType::Ack => 0.0,
        };
        Self {
            frame_type,
            sender_id: sender_id.to_string(),
            receiver,
            size_bits,
            sequence,
            duration,
            payload: None,
        }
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

/// PHY/信道失败与成功计数（经公开读面暴露）。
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
    /// NAV 表成功写入次数（每通过 alive 守卫的 NavUpdate 一次）。
    pub(super) nav_updates: u64,
    /// 重试耗尽被丢弃的帧数（`MacLayer.scheduleBackoff:206-210`）。
    pub(super) mac_dropped_retry: u64,
    /// 成功入队的数据帧数（应用层 BSM/VSL + 测试入队钩子）。
    pub(super) enqueued: u64,
    /// RSU 收到并交付给应用层的 BSM 条数（`NetworkLayer.handleIncoming → RSUAppLayer`）。
    pub(super) rx_delivered_rsu_bsm: u64,
    /// OBU 收到并交付给应用层的 VSL 消息条数（`NetPacket` 去重后）。
    pub(super) rx_delivered_obu_vsl: u64,
    /// DIFS/退避因 NAV 未到期而推迟的次数。
    pub(super) defer_nav: u64,
    /// DIFS/退避因物理载波/收发占用而推迟的次数。
    pub(super) defer_busy: u64,
}

impl PhyMacCounters {
    /// 接收计数守恒（测试/诊断）：成功 + busy + 灵敏度不足 + SIR 不足。
    #[cfg(test)]
    fn total_receptions(&self) -> u64 {
        self.rx_delivered + self.rx_busy + self.rx_below_sensitivity + self.rx_sir_fail
    }
}

/// 共享信道状态（`Simulator.wireless_mac.channel`；非 `PhyMac` 恒空）。
pub(super) struct ChannelState {
    /// 活跃传输：`tx_id → ActiveTx`（BTreeMap 按 id 升序 = 加入顺序，确定性）。
    pub(super) active: BTreeMap<u64, Arc<ActiveTx>>,
    /// 下一个传输 id。
    pub(super) next_tx_id: u64,
    /// 阴影缓存：无序节点对（字典序）→ 条目（与 M2 共用 `ShadowingCache`）。
    shadow_cache: ShadowingCache,
    /// 失败原因 / 成功 / 发送计数。
    pub(super) counters: PhyMacCounters,
    /// 活跃传输中最小的 `end_time`；`INFINITY` = 空。用于跳过无到期传输的 cleanup 扫描。
    active_min_end: f64,
}

impl Default for ChannelState {
    fn default() -> Self {
        Self {
            active: BTreeMap::new(),
            next_tx_id: 0,
            shadow_cache: ShadowingCache::default(),
            counters: PhyMacCounters::default(),
            active_min_end: f64::INFINITY,
        }
    }
}

/// 一条成功交付给 MAC 的接收记录（观察面；应用交付消费）。
#[derive(Debug, Clone)]
#[cfg_attr(not(test), allow(dead_code))]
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

/// `node_state_or` 的拆分借用版本（不借整个 `WirelessMacControl`）。
fn node_state_or_split(nodes: &super::NodeMap, id: &str, fallback: NodeState) -> NodeState {
    nodes.get(id).map(|n| n.state).unwrap_or(fallback)
}

/// `path_loss_db` 的热路径同式版本：`PL(d0)` 的常量部分只算一次，其余逐位同表达式。
#[inline]
fn path_loss_fast(d: f64) -> f64 {
    use std::sync::OnceLock;
    static PL_D0_DB: OnceLock<f64> = OnceLock::new();
    let pl_d0 = *PL_D0_DB.get_or_init(|| {
        20.0 * PATH_LOSS_D0.log10() + 20.0 * CARRIER_FREQUENCY_HZ.log10() - 147.55
    });
    pl_d0 + 10.0 * PATH_LOSS_EXPONENT * (d / PATH_LOSS_D0).log10()
}

/// 传播/收包判决链（`PropagationManager.computeRxPower`）：LogDistance → Shadowing → Nakagami。
/// 调用方传入已取到的收发状态，避免在噪声/干扰扫描的每对节点上重复查表。
/// 消费顺序固定：路径损耗（确定性）→ 阴影（缓存未命中才抽）→ Nakagami（每次抽）。
#[allow(clippy::too_many_arguments)]
fn rx_power_from_states(
    sender: NodeState,
    receiver: NodeState,
    sender_id: &str,
    receiver_id: &str,
    tx_power_dbm: f64,
    rng: &mut u64,
    shadow_cache: &mut ShadowingCache,
) -> f64 {
    let d = distance(sender, receiver);
    let path_loss = path_loss_fast(d);
    let shadow = shadow_cache.shadow_db_pair(
        sender_id, receiver_id, (sender.x, sender.y), (receiver.x, receiver.y), rng,
    );
    let gain = wireless_sample_gamma(rng, NAKAGAMI_M, NAKAGAMI_OMEGA / NAKAGAMI_M);
    let fading_db = 10.0 * gain.log10();
    tx_power_dbm - path_loss + shadow + fading_db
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
    ///
    /// 坏 `phy_rate_bps`（非有限或非正，程序化构造 `Network` 可绕过 XML 过滤）按
    /// `RadioConfig::from_attrs` 同口径回落默认 6e6：否则 `tick_mac` 算出
    /// inf/NaN 超时并进入 `Transmitting`，而 `perform_send_frame` 对坏值早退 ⇒ 节点永久卡死。
    pub(super) fn update_node_state(&mut self, id: &str, mut state: NodeState) {
        if let Some(node) = self.nodes.get_mut(id) {
            if !(state.radio.phy_rate_bps.is_finite() && state.radio.phy_rate_bps > 0.0) {
                state.radio.phy_rate_bps = RadioConfig::default().phy_rate_bps;
            }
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
        self.schedule_at(sender_id, Event::TxStart { frame }, send_time)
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
        if send_end_time < self.channel.active_min_end {
            self.channel.active_min_end = send_end_time;
        }
        self.channel.counters.tx_started += 1;
        // `updateAllNAV(tx, sendTime)` 在 `isTransmitting` 置位之前（PhyLayer.java:209）。
        self.update_all_nav(&tx, send_time);
        if let Some(node) = self.nodes.get_mut(sender_id) {
            node.is_transmitting = true;
        }
        self.schedule_at(sender_id, Event::TxEnd { frame: frame.clone() }, send_end_time);
        // 接收者：广播 = 除发送者外全部当前节点；单播 = 目标节点，不在注册表则不发（`PhyLayer.java:169-171`）。
        {
            let WirelessMacControl { nodes, node_order, events, next_order, .. } = self;
            match &frame.receiver {
                ReceiverSelector::Broadcast => {
                    for recv_id in node_order.iter() {
                        if recv_id.as_ref() == sender_id {
                            continue;
                        }
                        let Some(node) = nodes.get(recv_id) else { continue };
                        let recv_state = node.state;
                        let generation = node.generation;
                        let prop_delay = distance(sender_state, recv_state) / SPEED_OF_LIGHT_MPS;
                        let receive_start = send_time + prop_delay;
                        let receive_end = receive_start + transmission_delay;
                        let order = *next_order;
                        *next_order += 1;
                        events.push(ScheduledEvent {
                            time: EventTime(receive_start),
                            order,
                            node_id: Arc::clone(recv_id),
                            generation,
                            event: Event::RxStart { tx: Arc::clone(&tx), receive_end },
                        });
                    }
                }
                ReceiverSelector::Unicast(target) => {
                    if let Some((key, node)) = nodes.get_key_value(target.as_str()) {
                        let recv_state = node.state;
                        let generation = node.generation;
                        let prop_delay = distance(sender_state, recv_state) / SPEED_OF_LIGHT_MPS;
                        let receive_start = send_time + prop_delay;
                        let receive_end = receive_start + transmission_delay;
                        let order = *next_order;
                        *next_order += 1;
                        events.push(ScheduledEvent {
                            time: EventTime(receive_start),
                            order,
                            node_id: Arc::clone(key),
                            generation,
                            event: Event::RxStart { tx: Arc::clone(&tx), receive_end },
                        });
                    }
                }
            }
        }
    }

    /// `PhyLayer.updateAllNAV`（`:257-275`）：仅 `isTxReachable`（`computeRxPower >= sensitivity`）的
    /// 节点在 `sendTime + propDelay` 写 `navTable[channel] = max(old, receiveTime + frame.duration)`。
    fn update_all_nav(&mut self, tx: &Arc<ActiveTx>, send_time: f64) {
        let sender_state = self.node_state_or(&tx.sender_id, tx.sender_state);
        let WirelessMacControl { nodes, node_order, rng, channel, events, next_order, .. } = self;
        let ChannelState { shadow_cache, .. } = channel;
        for id in node_order.iter() {
            if id.as_ref() == tx.sender_id {
                continue;
            }
            let Some(node) = nodes.get(id) else { continue };
            let state = node.state;
            let generation = node.generation;
            let rx_power = rx_power_from_states(
                sender_state, state, tx.sender_id.as_str(), id.as_ref(),
                tx.tx_power_snapshot, rng, shadow_cache,
            );
            if !(rx_power >= state.radio.sensitivity_dbm) {
                continue;
            }
            let receive_time = send_time + distance(sender_state, state) / SPEED_OF_LIGHT_MPS;
            let until = receive_time + tx.frame.duration;
            let order = *next_order;
            *next_order += 1;
            events.push(ScheduledEvent {
                time: EventTime(receive_time),
                order,
                node_id: Arc::clone(id),
                generation,
                event: Event::NavUpdate { until },
            });
        }
    }

    /// 阴影 dB（`ShadowingModel.doCalculate`，`:29-43`）：无序节点对 key，`samePosition` = 双方坐标
    /// 各差 `<1e-6` 才复用；否则抽 `N(0, sigma)` 并覆盖缓存。
    #[cfg_attr(not(test), allow(dead_code))]
    fn shadow_db(
        &mut self,
        sender_id: &str,
        receiver_id: &str,
        sender: NodeState,
        receiver: NodeState,
    ) -> f64 {
        self.channel.shadow_cache.shadow_db_pair(
            sender_id, receiver_id, (sender.x, sender.y), (receiver.x, receiver.y), &mut self.rng,
        )
    }

    /// `PhyLayer.onRxStart`（`:55-68`）：在 `receive_start` 事件（事件时刻）执行。
    pub(super) fn on_rx_start(&mut self, receiver_id: &str, tx: Arc<ActiveTx>, receive_end: f64) {
        let Some((receiver_key, generation, receiving, state)) = self
            .nodes
            .get_key_value(receiver_id)
            .map(|(key, n)| (Arc::clone(key), n.generation, n.receiving, n.state))
        else {
            return;
        };
        if receiving.is_some() {
            self.channel.counters.rx_busy += 1;
            return;
        }
        let rx_power = {
            let WirelessMacControl { nodes, rng, channel, .. } = self;
            let sender = node_state_or_split(nodes, tx.sender_id.as_str(), tx.sender_state);
            rx_power_from_states(
                sender, state, tx.sender_id.as_str(), receiver_id, tx.tx_power_snapshot,
                rng, &mut channel.shadow_cache,
            )
        };
        if rx_power < state.radio.sensitivity_dbm {
            self.channel.counters.rx_below_sensitivity += 1;
            return;
        }
        if let Some(node) = self.nodes.get_mut(receiver_id) {
            node.receiving = Some(tx.id);
        }
        let order = self.next_order;
        self.next_order += 1;
        self.events.push(ScheduledEvent {
            time: EventTime(receive_end),
            order,
            node_id: receiver_key,
            generation,
            event: Event::RxEnd { tx, rx_power },
        });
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
        let mut interference_mw = receiver.noise_floor_mw;
        {
            let WirelessMacControl { nodes, rng, channel, .. } = self;
            let ChannelState { active, shadow_cache, .. } = channel;
            for other in active.values() {
                if other.id == tx.id || other.channel != tx.channel {
                    continue;
                }
                let other_sender = node_state_or_split(nodes, other.sender_id.as_str(), other.sender_state);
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
                let other_rx = rx_power_from_states(
                    other_sender, receiver, other.sender_id.as_str(), receiver_id,
                    other.tx_power_snapshot, rng, shadow_cache,
                );
                interference_mw += 10f64.powf(other_rx / 10.0);
            }
        }
        let radial = relative_speed_to(receiver, sender_state);
        interference_mw += doppler_noise_mw_with_floor(
            radial, CARRIER_FREQUENCY_HZ, receiver.noise_floor_mw,
        );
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
    /// processingTime)`）。记录交付并转交 MAC 状态机。
    fn on_mac_receive(&mut self, receiver_id: &str, frame: MacFrame, rx_power: f64, time: f64) {
        self.channel.counters.rx_delivered += 1;
        if let Some(node) = self.nodes.get_mut(receiver_id) {
            node.rx_delivered += 1;
            node.last_delivery = Some(DeliveredRx { frame: frame.clone(), rx_power, time });
        }
        self.mac_on_receive(receiver_id, &frame, time);
    }

    /// 发送结束任务（`PhyLayer.performSend*.scheduleAt(sendEndTime, ...)`，`:189-193,211-215`）：
    /// 清 `isTransmitting` 并回调 `MacLayer.phyChangeState(frame, sendEndTime)`。
    pub(super) fn on_tx_end(&mut self, sender_id: &str, frame: &MacFrame, time: f64) {
        if let Some(node) = self.nodes.get_mut(sender_id) {
            node.is_transmitting = false;
        }
        self.on_phy_change_state(sender_id, frame, time);
    }

    /// `MacLayer.phyChangeState` 回调（`MacLayer.java:289-326`）：发送结束时由 `on_tx_end` 调用。
    fn on_phy_change_state(&mut self, sender_id: &str, frame: &MacFrame, time: f64) {
        self.mac_phy_change_state(sender_id, frame, time);
    }

    /// 写入 NAV 表（`PhyLayer.updateAllNAV` 的任务体，`:262-263`）：`max(old, until)`。
    pub(super) fn apply_nav(&mut self, node_id: &str, until: f64) {
        if let Some(node) = self.nodes.get_mut(node_id) {
            let entry = node.nav_table.entry(CHANNEL_ID.to_string()).or_insert(0.0);
            if until > *entry {
                *entry = until;
            }
            self.channel.counters.nav_updates += 1;
        }
    }

    /// `Channel.cleanup`（`Channel.java:29-31`）：移除 `end_time < now` 的活跃传输。
    pub(super) fn cleanup_channel(&mut self, now: f64) {
        if !(self.channel.active_min_end < now) {
            return;
        }
        self.channel.active.retain(|_, tx| !(tx.end_time < now));
        self.channel.active_min_end = self
            .channel
            .active
            .values()
            .map(|tx| tx.end_time)
            .fold(f64::INFINITY, f64::min);
    }

    /// `PhyLayer.computeNoisePower`（`:133-140`）：`noiseFloor_mW` + 干扰距离内（严格 `<`，`:47`）且
    /// 时刻 `[time, time+prop]` 被覆盖的活跃传输的 `computeRxPower`（发送者**当前** txPower）之和，返回 dBm。
    #[cfg_attr(not(test), allow(dead_code))]
    fn compute_noise_power(&mut self, receiver_id: &str, time: f64) -> f64 {
        let Some(receiver) = self.nodes.get(receiver_id).map(|n| n.state) else {
            return f64::NAN;
        };
        self.compute_noise_power_state(receiver_id, receiver, time)
    }

    /// 噪声功率（调用方已取得接收节点状态，避免在逐 slot 载波侦听中重复查表）。
    fn compute_noise_power_state(&mut self, receiver_id: &str, receiver: NodeState, time: f64) -> f64 {
        let radio = receiver.radio;
        let mut result_mw = receiver.noise_floor_mw;
        {
            let WirelessMacControl { nodes, rng, channel, .. } = self;
            let ChannelState { active, shadow_cache, .. } = channel;
            for other in active.values() {
                if other.channel != CHANNEL_ID {
                    continue;
                }
                let sender_node = nodes.get(other.sender_id.as_str());
                let sender = sender_node.map(|n| n.state).unwrap_or(other.sender_state);
                let dist = distance(sender, receiver);
                if !(dist < radio.interference_distance_m) {
                    continue;
                }
                let prop_delay = dist / SPEED_OF_LIGHT_MPS;
                if !(other.start_time + prop_delay <= time && other.end_time >= time + prop_delay) {
                    continue;
                }
                let current_tx_power = sender_node
                    .map(|n| n.state.radio.tx_power_dbm)
                    .unwrap_or(other.tx_power_snapshot);
                let other_rx = rx_power_from_states(
                    sender, receiver, other.sender_id.as_str(), receiver_id,
                    current_tx_power, rng, shadow_cache,
                );
                result_mw += 10f64.powf(other_rx / 10.0);
            }
        }
        10.0 * result_mw.log10()
    }

    /// `PhyLayer.isPhysicalCarrierIdleAt`（`:119-121`）：`computeNoisePower(...) < energyDetectionThreshold`。
    /// 门限按 LiikeSim 实际构造取 [`ENERGY_DETECTION_THRESHOLD_DBM`]（0.0 dBm，非 config 的 -85）。
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn is_physical_carrier_idle_at(&mut self, receiver_id: &str, time: f64) -> bool {
        self.compute_noise_power(receiver_id, time) < ENERGY_DETECTION_THRESHOLD_DBM
    }

    /// 已持有接收节点状态时的物理载波侦听（与 `is_physical_carrier_idle_at` 同判据）。
    pub(super) fn is_physical_carrier_idle_state(
        &mut self,
        receiver_id: &str,
        receiver: NodeState,
        time: f64,
    ) -> bool {
        self.compute_noise_power_state(receiver_id, receiver, time)
            < ENERGY_DETECTION_THRESHOLD_DBM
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
        NodeState { x, y, vx: 0.0, vy: 0.0, radio, noise_floor_mw: noise_floor_mw(radio.noise_floor_dbm) }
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
        MacFrame::new(FrameType::Data, sender, ReceiverSelector::Broadcast, 1872, seq)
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

    #[test]
    fn nav_is_written_only_for_tx_reachable_nodes() {
        // 可达：R（灵敏度 -1000）；不可达：U（灵敏度 +1000）；发送者 A 自身不写 NAV。
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, deaf_radio())),
                ("R", NodeKind::Rsu, state(30.0, 0.0, strong_radio())),
                ("U", NodeKind::Obu, state(40.0, 0.0, deaf_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        assert!(c.send_frame("A", 0.0, bsm_frame("A", 1)));
        // 推进到发送开始之后、发送结束之前（0.0001 s）：NAV 事件在 receiveTime = d/c ≈ 1e-7 s 派发。
        c.advance_to(0.0001, 0.0);
        assert_eq!(c.channel.counters.nav_updates, 1, "只有 R 可达 ⇒ 只写 1 次 NAV");
        let until_r = *c.nodes["R"].nav_table.get(CHANNEL_ID).expect("R 应有 NAV");
        let expected_until = 30.0 / SPEED_OF_LIGHT_MPS + bsm_frame("A", 1).duration;
        assert!(
            (until_r - expected_until).abs() < 1e-12,
            "NAV until 须 = receiveTime + frame.duration，实得 {until_r} 期望 {expected_until}"
        );
        assert!(c.nodes["U"].nav_table.get(CHANNEL_ID).is_none(), "不可达节点不得写 NAV（isTxReachable 门）");
        assert!(c.nodes["A"].nav_table.get(CHANNEL_ID).is_none(), "发送者自身不写 NAV");
    }

    #[test]
    fn physical_carrier_sense_uses_energy_detection_threshold_zero() {
        // A 强功率发送中（t=0 开始，帧 312us）：R 处 computeNoisePower ≈ rxPower > 0 dBm ⇒ 不空闲；
        // A 的功率 -100 dBm ⇒ noise ≈ -100 dBm < 0 ⇒ 空闲。
        let mut hi = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, deaf_radio())),
                ("R", NodeKind::Rsu, state(30.0, 0.0, strong_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        assert!(hi.send_frame("A", 0.0, bsm_frame("A", 1)));
        hi.advance_to(0.0001, 0.0);
        assert_eq!(hi.active_len(), 1, "0.0001 s 时帧仍在发送（end≈0.000312）");
        let noise_hi = hi.compute_noise_power("R", 0.0001);
        assert!(noise_hi > ENERGY_DETECTION_THRESHOLD_DBM, "强发送必须高于 0 dBm 门限，实得 {noise_hi}");
        assert!(!hi.is_physical_carrier_idle_at("R", 0.0001));
        assert_eq!(ENERGY_DETECTION_THRESHOLD_DBM, 0.0, "LiikeSim 6 参构造未赋值 ⇒ 0.0（非 config -85）");

        let mut low = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, RadioConfig { tx_power_dbm: -100.0, ..deaf_radio() })),
                ("R", NodeKind::Rsu, state(30.0, 0.0, strong_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        assert!(low.send_frame("A", 0.0, bsm_frame("A", 1)));
        low.advance_to(0.0001, 0.0);
        let noise_low = low.compute_noise_power("R", 0.0001);
        assert!(noise_low < ENERGY_DETECTION_THRESHOLD_DBM, "弱发送噪声 ≈ -100 dBm < 0，实得 {noise_low}");
        assert!(low.is_physical_carrier_idle_at("R", 0.0001));
    }

    #[test]
    fn shadow_cache_reuses_until_positions_move() {
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, strong_radio())),
                ("B", NodeKind::Obu, state(10.0, 0.0, strong_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        let a = state(0.0, 0.0, strong_radio());
        let b = state(10.0, 0.0, strong_radio());
        let s1 = c.shadow_db("A", "B", a, b);
        let rng_after_1 = c.rng;
        let s2 = c.shadow_db("A", "B", a, b);
        assert_eq!(s1, s2, "位置不变 ⇒ 复用同一阴影值");
        assert_eq!(c.rng, rng_after_1, "缓存命中不得消费 RNG");
        let s3 = c.shadow_db("B", "A", a, b);
        assert_eq!(s1, s3, "无序节点对 key：A→B 与 B→A 共用缓存");
        let moved = state(10.0 + 2e-6, 0.0, strong_radio());
        let s4 = c.shadow_db("A", "B", a, moved);
        assert_ne!(s1, s4, "位置差 >= 1e-6 必须重抽");
        assert_ne!(c.rng, rng_after_1, "重抽必须消费 RNG");
    }

    #[test]
    fn deterministic_replay_and_seed_isolation_for_channel() {
        let run = |seed: u64| {
            let mut c = control_with(
                &[
                    ("A", NodeKind::Obu, state(0.0, 0.0, deaf_radio())),
                    ("B", NodeKind::Obu, state(30.0, 0.0, strong_radio())),
                    ("R", NodeKind::Rsu, state(30.0, 0.0, strong_radio())),
                ],
                seed,
            );
            assert!(c.send_frame("A", 0.0, bsm_frame("A", 1)));
            c.advance_to(0.01, 0.0);
            (c.channel.counters, c.rng, c.nodes["B"].last_delivery.as_ref().map(|d| d.rx_power))
        };
        let x = run(DEFAULT_WIRELESS_SEED);
        let y = run(DEFAULT_WIRELESS_SEED);
        let z = run(DEFAULT_WIRELESS_SEED + 1);
        assert_eq!(x, y, "同种子重放逐项一致");
        assert_ne!(x.1, z.1, "不同无线种子必须给出不同 RNG 流");
    }

    #[test]
    fn unicast_only_schedules_target_and_missing_target_is_not_sent() {
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, deaf_radio())),
                ("B", NodeKind::Obu, state(30.0, 0.0, strong_radio())),
                ("C", NodeKind::Obu, state(5.0, 0.0, strong_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        let frame = MacFrame::new(FrameType::Data, "A", ReceiverSelector::Unicast("B".to_string()), 1000, 9);
        assert!(c.send_frame("A", 0.0, frame));
        c.advance_to(0.01, 0.0);
        assert_eq!(c.nodes["B"].rx_delivered, 1, "单播只给目标 B");
        assert_eq!(c.nodes["C"].rx_delivered, 0, "C 不在单播接收者内");
        // 目标是未注册 id：performSendUnicast 直接 return（不 panic、无人接收）。
        let mut c = control_with(&[("A", NodeKind::Obu, state(0.0, 0.0, deaf_radio()))], 1);
        let frame = MacFrame::new(FrameType::Data, "A", ReceiverSelector::Unicast("ghost".to_string()), 1000, 9);
        assert!(c.send_frame("A", 0.0, frame));
        c.advance_to(0.01, 0.0);
        assert_eq!(c.nodes["A"].rx_delivered, 0);
        assert_eq!(c.channel.counters.tx_started, 1);
    }

    #[test]
    fn frame_duration_matches_fixed_six_mbps_java_formula() {
        let data = MacFrame::new(FrameType::Data, "A", ReceiverSelector::Broadcast, 1872, 0);
        let expect_data = 1872.0 / 6.0e6 + 3.2e-5 + 896.0 / 6.0e6;
        assert!((data.duration - expect_data).abs() < 1e-15, "DATA duration 逐式：{} vs {expect_data}", data.duration);
        let ack = MacFrame::new(FrameType::Ack, "A", ReceiverSelector::Broadcast, 160, 0);
        assert_eq!(ack.duration, 0.0, "ACK duration = 0（MacFrame.java:53-55）");
        let rts = MacFrame::new(FrameType::Rts, "A", ReceiverSelector::Broadcast, 160, 0);
        // MacFrame.java:41：txTime + SIFS + CTS(896) + SIFS + txTime + SIFS + ACK(896) ⇒ 3 个 SIFS。
        let expect_rts = 2.0 * 160.0 / 6.0e6 + 3.0 * 3.2e-5 + 2.0 * 896.0 / 6.0e6;
        assert!((rts.duration - expect_rts).abs() < 1e-15, "RTS duration 两次 this.sizeBits（160）+ 3 SIFS");
        let cts = MacFrame::new(FrameType::Cts, "A", ReceiverSelector::Broadcast, 160, 0);
        let expect_cts = 2.0 * 160.0 / 6.0e6 + 2.0 * 3.2e-5 + 896.0 / 6.0e6;
        assert!((cts.duration - expect_cts).abs() < 1e-15, "CTS duration 同 RTS 少一段");
    }
}
