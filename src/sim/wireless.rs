//! 无线通信信道子系统（ADR-30；含 M2b 下行 VSL）：模式、独立随机流、事件时钟与
//! 单 RSU 上行 BSM / 下行 VSL 的 PHY 收包。
//!
//! **为什么是 `sim` 的后代模块**：与 [`super::vsl`] 同理——要读写仿真核私有状态
//! （`net` / `vehicles` / `time_step` / `dt`）并把接收到的 BSM 交付给 `VslControl` 的缓存；
//! 子模块可以不新开 `pub` 面。公开面只有 [`WirelessMode`]（给 `SimConfig` 的字段类型命名）。
//!
//! **默认路径零影响**：`WirelessMode::Ideal` 是默认；`emit_bsms` 的 Ideal 路径保持原实现
//! （圆内判定、`receive_time == generation_time`、生成序自增 `sequence`）逐字节不变（G1 兜底）。
//! `Phy` 模式只在 `LS_WIRELESS_MODE=phy` 时进入，按 Java 源码事实做单 RSU 上下行收包判决；
//! `PhyMac`（`LS_WIRELESS_MODE=phy_mac`，M3）的状态与事件时钟在同级子模块 `sim/wireless_mac.rs`
//! （`WirelessMacControl`），本模块只负责模式值解析与 `flush_wireless` 的步末分派：
//!
//! - 传播链（`PropagationManager.java:33-41` 默认构造）：`LogDistancePathLossModel(d0=1.0, n=3.0)`
//!   → `ShadowingModel(sigma=4.0)` → `NakagamiModel(m=2.0, omega=1.0)`（数值取自 JAR
//!   `BOOT-INF/classes/config.properties`）；
//! - 路径损耗 `LogDistancePathLossModel.java:26-29`：`PL_d0 = 20log10(d0)+20log10(f)-147.55`，
//!   `PL = PL_d0 + 10n·log10(d/d0)`；`f` 用 `PhyLayer.send` 构造 `Signal` 的实参 **2.4e9 Hz**
//!   （`PhyLayer.java:144`，channelId 仍写 `"5.9GHz"`，不改变该实参）；
//! - 阴影：`N(0, sigma)` dB，按无序节点对缓存；双方位置在 `1e-6` m 内相同才复用
//!   （`ShadowingModel.java:29-43,64-70`）。单 RSU 上行时节点对退化为「发送车 id」；
//! - Nakagami：`fading = Gamma(m, 1/m)`，`rx = 10log10(10^(p/10)·fading)`
//!   （`NakagamiModel.java:28-34`、`PropagationManager.java:81-83`）；
//! - 接收：`rx < sensitivity ⇒ 丢弃`（`PhyLayer.java:60-64`）；否则
//!   `SIR = rx − 10log10(noiseFloor_mW + Doppler噪声_mW) ` 且 `SIR ≥ minSIR` 才交付
//!   （`PhyLayer.java:70-88`；M2a 不含其它发射商重叠干扰）；Doppler 噪声见
//!   `PhyLayer.java:98-113`，上限 `noiseFloor_mW × 100`；
//! - 时延：传播 `d / 2.99792458e8`（`PropagationManager.java:85-87`）+
//!   发送 `(20 + 214)·8 / phyRate`（`MacLayer.java:334-338` 的 `(20 + payloadBytes)·8`；
//!   BSM `realPacketSize = 40+54+120 = 214`，`BSMMessage.java:100-102`；无 MAC 退避/竞争，属 M3）；
//! - 接收时刻 = 接收结束时刻 `onRxEnd`（`PhyLayer.java:70-88`），`RSUAppLayer` 以 `receiveTime`
//!   入账、并**在收到时**自增序号（`RSUAppLayer.java:61`）⇒ 本模块按到达序分配 `sequence`，
//!   不按生成序。
//! - **M2b 下行 VSL**：RSU 在整秒相位广播 `VSL_UPSTREAM:<limit>:800.0:1750.0`
//!   （`RSUAppLayer.java:122-131`），帧长 = `(20 + 54 + msg 字节数)·8`，到达时刻 =
//!   生成 + `d/c` + `帧长 / RSU.phyRate`；经同一传播/灵敏度/SIR 链（发送=RSU 电台、接收=OBU
//!   电台，Doppler 用 OBU 相对 RSU 径向速度）。到达事件由 `flush_wireless` 交给
//!   `deliver_vsl_downlink`（`OBUAppLayer.handleTextCommand` 的入区 apply / 区外 clear），
//!   逐车状态在 `VslControl.phy_vsl`，与 Ideal 的 `vsl_latched` 分开。
//!
//! **独立随机流**：`WirelessControl.rng` 只由 `LS_WIRELESS_SEED` 初始化（默认
//! [`DEFAULT_WIRELESS_SEED`]，与 `DEFAULT_SIM_SEED`/`OBSTACLE_RNG_SEED` 均不同），不消费
//! `self.rng`；因此改无线参数/种子不移动车流随机流，改车流种子不重塑信道抽样。与 Java
//! `ThreadLocalRandom`（不可控种子）只要求分布同构，不逐值对齐。
//!
//! **事件时钟（M1）**：`submit_uplink_bsm` / `submit_downlink_vsl` 只把到达事件压入 `pending` /
//! `pending_vsl`；每个交通步末尾由 `flush_wireless` 调用 [`WirelessControl::drain_due`] /
//! `drain_due_vsl` 推进到 `current_time + dt`，严格 `<`
//! 边界（同 `CommClock.runUntil`：`CommClock.java:24-31`）；同刻按 `(receive_time, 提交序)`
//! 排序，确定性不受 HashMap 迭代序影响。上行 BSM 的接收方是 RSU（停用即丢弃）；下行 VSL 的
//! 接收方是 OBU（车辆退出即丢弃，RSU 停用不撤回已在途消息，同 Java 只检查 receiver 的
//! `isAlive`）。发送前已移除的车自然不产生事件。

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use super::{Bsm, Simulator};
use crate::network::RadioConfig;

/// 无线信道默认随机种子：与 `DEFAULT_SIM_SEED`（车辆动力学）和 `OBSTACLE_RNG_SEED` 可辨识地不同。
pub const DEFAULT_WIRELESS_SEED: u64 = 0x57A7_1C0F_F00D_2026;

/// 光速（m/s，Java 源码同值 `2.99792458E8`）。
pub(super) const SPEED_OF_LIGHT_MPS: f64 = 2.997_924_58e8;
/// `PhyLayer.send` 构造 `Signal` 的载频实参（`PhyLayer.java:144` 的 `2400000000L`）。
pub(super) const CARRIER_FREQUENCY_HZ: f64 = 2.4e9;
/// `pathloss.d0` / `pathloss.n`（JAR `config.properties`）。
pub(super) const PATH_LOSS_D0: f64 = 1.0;
pub(super) const PATH_LOSS_EXPONENT: f64 = 3.0;
/// `ShadowingModel.sigma`。
pub(super) const SHADOWING_SIGMA_DB: f64 = 4.0;
/// `Nakagami.m` / `Nakagami.omega`。
pub(super) const NAKAGAMI_M: f64 = 2.0;
pub(super) const NAKAGAMI_OMEGA: f64 = 1.0;
/// `phy.DopplerNoiseSlope` / `phy.DopplerNoiseScale` / `phy.DopplerNoiseMaxFactor`。
pub(super) const DOPPLER_NOISE_SLOPE: f64 = 2.0;
pub(super) const DOPPLER_NOISE_SCALE: f64 = 0.02;
pub(super) const DOPPLER_NOISE_MAX_FACTOR: f64 = 100.0;
/// BSM 帧 bit 数：`MacLayer.estimateSize` = `(20 + payloadBytes) * 8`，
/// `payloadBytes = 214`（`BSMMessage.java:100-102` 的 `40 + 54 + 120`）。
pub(super) const BSM_FRAME_BITS: f64 = (20.0 + 214.0) * 8.0;

/// 下行 VSL 文本消息的固定前缀与区边界文本。
///
/// 源码：`RSUAppLayer.updateAndBroadcastVsl:122-131` 拼
/// `"VSL_UPSTREAM:" + target + ":" + getControlZoneStart() + ":" + getControlZoneEnd()`；
/// `LiikeSimVslZoneProvider` 的区边界来自 `VslConfig` 默认值 `800.0` / `1750.0`
/// （`DrivingClockVslZoneProvider.java:11-14`）。OBU 只解析 `parts[1]`，后两段只影响帧长。
const VSL_UPSTREAM_PREFIX: &str = "VSL_UPSTREAM:";
const VSL_ZONE_START_TEXT: &str = "800.0";
const VSL_ZONE_END_TEXT: &str = "1750.0";

/// 无线通信模型模式（`LS_WIRELESS_MODE`）。
///
/// - `Ideal`（默认 = 现行行为）：圆内直接收、`receive_time == generation_time`、生成序编号。
/// - `Phy`（M2a/M2b）：单 RSU 上下行 PHY 收包判决（`wireless.rs` 的 `WirelessControl`）。
/// - `PhyMac`（M3）：全节点共享信道 + 事件时钟 + MAC 状态机 + 应用交付
///   （`wireless_mac.rs` 的 `WirelessMacControl`）。`is_phy()` 仍只代表 `Phy`（不改变 M2 行为）。
///
/// 调研报告的 `statistical` / `full` 名称**未实现**；未知值按 `ideal` 处理（与数值开关
/// 坏输入回落默认同口径），`wireless_probe` 会打印生效模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WirelessMode {
    /// 现行行为：圆内直接收下、`receive_time == generation_time`、生成序编号。
    Ideal,
    /// 单 RSU 上下行 PHY 模型：上行 BSM + 下行 VSL 的传播/阴影/Nakagami/灵敏度/SIR + 到达事件时钟。
    Phy,
    /// M3 全节点共享信道 + 通信事件时钟（`phy_mac`）：OBU/RSU 全节点广播与 MAC/PHY 事件驱动。
    PhyMac,
}

impl WirelessMode {
    /// 解析环境变量值：`phy` / `phy_mac`（忽略大小写/首尾空白），其余（含 `None`）→ `Ideal`。
    pub fn parse(raw: Option<&str>) -> Self {
        match raw {
            Some(s) if s.trim().eq_ignore_ascii_case("phy") => Self::Phy,
            Some(s) if s.trim().eq_ignore_ascii_case("phy_mac") => Self::PhyMac,
            _ => Self::Ideal,
        }
    }

    /// 规范名（探针/诊断打印用）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ideal => "ideal",
            Self::Phy => "phy",
            Self::PhyMac => "phy_mac",
        }
    }
}

/// 一条已调度、尚未到达的下行 VSL 接收事件（RSU → 单车 OBU）。
pub(super) struct PendingVsl {
    /// 到达（接收结束）时刻。
    pub(super) arrive: f64,
    /// 同刻排序的提交序（与上行 BSM 共用）。
    pub(super) order: u64,
    /// 接收车 id（到达时须仍在网且装 OBU，否则丢弃）。
    pub(super) vehicle_id: String,
    /// 接收车实例代号（广播时快照；到达时须与当前同 id 车辆一致，隔离退网后重用 id）。
    pub(super) receiver_instance: u64,
    /// 广播的限速（km/h）；OBU `handleTextCommand` 解析 `parts[1]` 后的值。
    pub(super) limit_kmh: f64,
}

/// 一条已调度、尚未到达的 BSM 接收事件。
struct PendingBsm {
    /// 到达（接收结束）时刻。
    arrive: f64,
    /// 同刻排序的提交序（越小越先）。
    order: u64,
    /// 接收快照（`receive_time` 已写为 `arrive`、`sequence` 待交付时分配）。
    bsm: Bsm,
}

/// 阴影缓存键：`Single` = M2 单 RSU 上行（按车辆 id）；
/// `Pair` = M3 无序节点对（id 字典序）。类型化后不再用 `(id, "")` 魔数空槽兼作单键。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ShadowKey {
    /// M2 单 RSU 上行：仅发送车辆 id。
    Single(String),
    /// M3 节点对（`a <= b` 规范化为字典序）。
    Pair(String, String),
}

/// 阴影缓存条目（`ShadowingModel.ShadowingCacheEntry`；M2/M3 共用）。
struct ShadowEntry {
    sx: f64,
    sy: f64,
    rx: f64,
    ry: f64,
    shadow_db: f64,
}

/// 固定种子的 FNV-1a 哈希器（仅用于内部节点/阴影索引；不迭代输出，故对确定性无影响）。
pub(super) struct FnvHasher(u64);

impl Default for FnvHasher {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Hasher for FnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 ^= u64::from(byte);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

type FnvBuild = BuildHasherDefault<FnvHasher>;

/// 阴影缓存内部键：节点名先内化为整数 id，避免每次命中都分配两段字符串。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum ShadowKeyId {
    Single(u32),
    Pair(u32, u32),
}

/// 无线电阴影缓存（`ShadowingModel.doCalculate`）：键由调用方给出（M2 单 RSU 上行按车辆；
/// M3 按无序节点对），命中且双方位置在 `1e-6` 内复用，否则抽 `N(0, sigma)` 并覆盖。
#[derive(Default)]
pub(super) struct ShadowingCache {
    entries: HashMap<ShadowKeyId, ShadowEntry, FnvBuild>,
    ids: HashMap<String, u32, FnvBuild>,
    next_id: u32,
}

impl ShadowingCache {
    /// 无序节点对的规范键（字典序）。
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn pair_key(a: &str, b: &str) -> ShadowKey {
        if a <= b {
            ShadowKey::Pair(a.to_string(), b.to_string())
        } else {
            ShadowKey::Pair(b.to_string(), a.to_string())
        }
    }

    /// M2 单 RSU 上行的特化键：只按发送车 id。
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn single_key(id: &str) -> ShadowKey {
        ShadowKey::Single(id.to_string())
    }

    fn intern(&mut self, id: &str) -> u32 {
        let value = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.ids.insert(id.to_string(), value);
        value
    }

    fn sample_current(
        &mut self,
        key: ShadowKeyId,
        sender: (f64, f64),
        receiver: (f64, f64),
        rng: &mut u64,
    ) -> f64 {
        let (sx, sy) = sender;
        let (rx, ry) = receiver;
        if let Some(entry) = self.entries.get(&key)
            && close_enough(entry.sx, sx)
            && close_enough(entry.sy, sy)
            && close_enough(entry.rx, rx)
            && close_enough(entry.ry, ry)
        {
            return entry.shadow_db;
        }
        let shadow_db = wireless_gaussian(rng) * SHADOWING_SIGMA_DB;
        self.entries.insert(key, ShadowEntry { sx, sy, rx, ry, shadow_db });
        shadow_db
    }

    /// 无序节点对的阴影 dB：命中且位置未变不抽 RNG，否则抽 `N(0, sigma)` 覆盖。
    pub(super) fn shadow_db_pair(
        &mut self,
        a: &str,
        b: &str,
        sender: (f64, f64),
        receiver: (f64, f64),
        rng: &mut u64,
    ) -> f64 {
        let key = match (self.ids.get(a).copied(), self.ids.get(b).copied()) {
            (Some(x), Some(y)) => ShadowKeyId::Pair(x.min(y), x.max(y)),
            (a_id, b_id) => {
                let x = a_id.unwrap_or_else(|| self.intern(a));
                let y = b_id.unwrap_or_else(|| self.intern(b));
                ShadowKeyId::Pair(x.min(y), x.max(y))
            }
        };
        self.sample_current(key, sender, receiver, rng)
    }

    /// M2 单 RSU 上行的单节点阴影 dB。
    pub(super) fn shadow_db_single(
        &mut self,
        id: &str,
        sender: (f64, f64),
        receiver: (f64, f64),
        rng: &mut u64,
    ) -> f64 {
        let key = match self.ids.get(id).copied() {
            Some(x) => ShadowKeyId::Single(x),
            None => ShadowKeyId::Single(self.intern(id)),
        };
        self.sample_current(key, sender, receiver, rng)
    }

    /// 取缓存值或抽新阴影；`rng` 消费顺序与 M2/M3 原有实现一致（测试/兼容入口）。
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn shadow_db(
        &mut self,
        key: ShadowKey,
        sender: (f64, f64),
        receiver: (f64, f64),
        rng: &mut u64,
    ) -> f64 {
        match key {
            ShadowKey::Single(id) => self.shadow_db_single(&id, sender, receiver, rng),
            ShadowKey::Pair(a, b) => self.shadow_db_pair(&a, &b, sender, receiver, rng),
        }
    }
}

/// 无线通信子系统状态（`Simulator` 持有；`reset()` 重建 ⇒ 自动复位）。
pub(super) struct WirelessControl {
    mode: WirelessMode,
    /// 独立信道随机流（只被阴影/Nakagami 消费；不读 `Simulator.rng`）。
    rng: u64,
    pending: Vec<PendingBsm>,
    pending_vsl: Vec<PendingVsl>,
    next_order: u64,
    shadow_cache: ShadowingCache,
    /// 最近一次被派发到达事件的时刻（`CommClock.currentTime` 等价）；无事件时 0.0。
    last_event_time: f64,
}

impl WirelessControl {
    pub(super) fn new(mode: WirelessMode, seed: u64) -> Self {
        Self {
            mode,
            rng: seed,
            pending: Vec::new(),
            pending_vsl: Vec::new(),
            next_order: 0,
            shadow_cache: ShadowingCache::default(),
            last_event_time: 0.0,
        }
    }

    /// 最近一次通信事件时刻（`CommClock.getLastEventTime()` 等价）；无事件时为 0.0。
    pub(super) fn last_event_time(&self) -> f64 {
        self.last_event_time
    }

    /// 当前模式。
    pub(super) fn mode(&self) -> WirelessMode {
        self.mode
    }

    /// 是否处于 PHY 模式（步内热路径上的唯一开关判定）。
    pub(super) fn is_phy(&self) -> bool {
        self.mode == WirelessMode::Phy
    }

    /// `Gamma(shape, scale)` 抽样（照 `NakagamiModel.java:41-72` 的 `sampleGamma` 算法）。
    fn sample_gamma(&mut self, shape: f64, scale: f64) -> f64 {
        wireless_sample_gamma(&mut self.rng, shape, scale)
    }

    /// 阴影 dB：命中并位置相同（`1e-6` 容差，同 `ShadowingModel.java:64-70`）⇒ 复用；
    /// 否则抽 `N(0, 4)` 并写缓存。位置键取发送车自身坐标 + RSU 坐标（单 RSU 上行特化）。
    fn shadow_db(&mut self, vehicle_id: &str, pos: (f64, f64), rsu: (f64, f64)) -> f64 {
        self.shadow_cache.shadow_db_single(vehicle_id, pos, rsu, &mut self.rng)
    }

    /// 公共传播/收包判决链（上行 BSM 与下行 VSL 共用）：返回到达时刻；未通过门限返回 `None`。
    ///
    /// 消费顺序（固定、可复现）：路径损耗（确定性）→ 阴影（缓存未命中才抽）→ Nakagami（每次抽）。
    /// 判决与 Java 同序：`rx < sensitivity` 丢弃；`!(SIR >= minSIR)` 丢弃（NaN 按拒绝，同 `>=` 语义）。
    ///
    /// **求值时刻的已登记偏离（ADR-30 代价与边界）**：Java 在 `receiveStartTime` 求 `rxPower`/阴影、
    /// 在 `onRxEnd` 用活态速度求 Doppler；本实现统一在**生成时刻**用发送/接收快照求值以避免把事件与
    /// 可变车辆状态耦合。单步内位移 ≤3 m、时延 ≤0.31 ms，故漂移远小于阴影(σ=4 dB)/Nakagami 起伏，
    /// M2a/M2b 对拍只按分箱/分布比较、不逐包比较。
    #[allow(clippy::too_many_arguments)]
    fn link_arrival(
        &mut self,
        vehicle_id: &str,
        x: f64,
        y: f64,
        vx: f64,
        vy: f64,
        generation_time: f64,
        sender: &RadioConfig,
        receiver: &RadioConfig,
        rsu: (f64, f64),
        frame_bits: f64,
    ) -> Option<f64> {
        let d = (x - rsu.0).hypot(y - rsu.1);
        let path_loss = path_loss_db(d, CARRIER_FREQUENCY_HZ, PATH_LOSS_D0, PATH_LOSS_EXPONENT);
        let shadow = self.shadow_db(vehicle_id, (x, y), rsu);
        let gain = self.sample_gamma(NAKAGAMI_M, NAKAGAMI_OMEGA / NAKAGAMI_M);
        let fading_db = 10.0 * gain.log10();
        let rx_power = sender.tx_power_dbm - path_loss + shadow + fading_db;
        if rx_power < receiver.sensitivity_dbm {
            return None;
        }
        let radial = radial_speed_xy(x, y, vx, vy, rsu);
        let interference_mw = 10f64.powf(receiver.noise_floor_dbm / 10.0)
            + doppler_noise_mw(
                radial,
                CARRIER_FREQUENCY_HZ,
                receiver.noise_floor_dbm,
            );
        let interference_dbm = 10.0 * interference_mw.log10();
        let sir_db = rx_power - interference_dbm;
        if !(sir_db >= receiver.min_sir_db) {
            return None;
        }
        // 坏 phyRate（直接构造绕过 XML 过滤）：非有限或非正 ⇒ 发送时延变 +∞/负值/NaN，
        // 到达时刻永不交付/时间倒流/NaN；一律丢弃（评审 F1）。
        if !(sender.phy_rate_bps.is_finite() && sender.phy_rate_bps > 0.0) {
            return None;
        }
        let tx_delay = frame_bits / sender.phy_rate_bps;
        let arrive = generation_time + d / SPEED_OF_LIGHT_MPS + tx_delay;
        arrive.is_finite().then_some(arrive)
    }

    /// 提交一条上行 BSM：计算传播与收包判决，接受则把到达事件排入时钟。
    pub(super) fn submit_uplink_bsm(
        &mut self,
        mut bsm: Bsm,
        sender: &RadioConfig,
        receiver: &RadioConfig,
        rsu: (f64, f64),
    ) {
        let Some(arrive) = self.link_arrival(
            &bsm.vehicle_id, bsm.x, bsm.y, bsm.vx, bsm.vy, bsm.generation_time,
            sender, receiver, rsu, BSM_FRAME_BITS,
        ) else {
            return;
        };
        bsm.receive_time = arrive;
        let order = self.next_order;
        self.next_order += 1;
        self.pending.push(PendingBsm { arrive, order, bsm });
    }

    /// 提交一条下行 VSL 广播的接收事件（RSU → 指定 OBU）。
    ///
    /// 帧长按 Java `AppDataPayload(sender, String msg, time)` = `msg.getBytes().length + 54`
    /// 再加 `MacLayer.estimateSize` 的 20 字节 IP 头（共 +74 字节）折算。发射功率取 RSU
    /// `RadioConfig`，接收灵敏度/SIR/噪声取 OBU `RadioConfig`；因此只有 RSU `txPower` 改变
    /// 接受集合，OBU 的 `txPower` 不参与下行接收。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn submit_downlink_vsl(
        &mut self,
        vehicle_id: &str,
        receiver_instance: u64,
        x: f64,
        y: f64,
        vx: f64,
        vy: f64,
        generation_time: f64,
        limit_kmh: f64,
        sender: &RadioConfig,
        receiver: &RadioConfig,
        rsu: (f64, f64),
    ) {
        let Some(arrive) = self.link_arrival(
            vehicle_id, x, y, vx, vy, generation_time, sender, receiver, rsu,
            vsl_frame_bits(limit_kmh),
        ) else {
            return;
        };
        let order = self.next_order;
        self.next_order += 1;
        self.pending_vsl.push(PendingVsl {
            arrive,
            order,
            vehicle_id: vehicle_id.to_string(),
            receiver_instance,
            limit_kmh,
        });
    }

    /// 弹出全部 `arrive < end_time` 的 BSM 事件（严格 `<`，同 `CommClock.runUntil`），按
    /// `(arrive, order)` 升序交付。剩余事件保持待到达。
    pub(super) fn drain_due(&mut self, end_time: f64) -> Vec<Bsm> {
        if self.pending.is_empty() {
            return Vec::new();
        }
        self.pending.sort_by(|a, b| {
            a.arrive
                .total_cmp(&b.arrive)
                .then_with(|| a.order.cmp(&b.order))
        });
        let due = self.pending.partition_point(|p| p.arrive < end_time);
        if due == 0 {
            return Vec::new();
        }
        let last_arrive = self.pending[due - 1].arrive;
        self.last_event_time = self.last_event_time.max(last_arrive);
        self.pending.drain(..due).map(|p| p.bsm).collect()
    }

    /// 弹出全部到期的下行 VSL 事件（与 [`Self::drain_due`] 同一严格 `<` 与排序口径）。
    pub(super) fn drain_due_vsl(&mut self, end_time: f64) -> Vec<PendingVsl> {
        if self.pending_vsl.is_empty() {
            return Vec::new();
        }
        self.pending_vsl.sort_by(|a, b| {
            a.arrive
                .total_cmp(&b.arrive)
                .then_with(|| a.order.cmp(&b.order))
        });
        let due = self.pending_vsl.partition_point(|p| p.arrive < end_time);
        if due == 0 {
            return Vec::new();
        }
        let last_arrive = self.pending_vsl[due - 1].arrive;
        self.last_event_time = self.last_event_time.max(last_arrive);
        self.pending_vsl.drain(..due).collect()
    }

    #[cfg(test)]
    pub(super) fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// 测试观察：独立 RNG 当前状态（`wireless_mac` 测试核 `phy_mac` 不消费 M2 RNG）。
    #[cfg(test)]
    pub(super) fn rng_state(&self) -> u64 {
        self.rng
    }

    #[cfg(test)]
    pub(super) fn pending_vsl_len(&self) -> usize {
        self.pending_vsl.len()
    }
}

impl Simulator {
    /// 当前生效的无线通信模式（`LS_WIRELESS_MODE` 解析结果；探针/诊断打印用）。
    pub fn wireless_mode(&self) -> WirelessMode {
        self.wireless.mode()
    }

    /// 步末推进无线事件时钟：
    ///
    /// - `PhyMac`（M3）：同步全节点注册并按 `current_time() + dt` 推进
    ///   `wireless_mac` 的通信事件时钟（严格 `<`）；不走 M2 单 RSU 路径（避免双跑）。
    /// - `Phy`（M2）：只处理 `arrive < current_time + dt` 的到达事件。
    ///   - 上行 BSM：交付给 RSU 缓存（`sequence` 在交付时分配）；接收方 RSU 停用
    ///     （`net.rsu` 缺失或 `enabled == false`）时到达事件照常出队但丢弃
    ///     （同 Java `PhyLayer` 的 `receiver::isAlive`）。
    ///   - 下行 VSL：交给每辆仍在网且装 OBU 的接收车（`OBUAppLayer.handleTextCommand`）；
    ///     发送方 RSU 在调度后停用不撤回已在途事件（同 Java：发送事件调度时检查发送方，
    ///     接收事件只检查接收方存活）。
    /// - `Ideal`：空操作（默认路径逐字节不变）。
    pub(super) fn flush_wireless(&mut self) {
        if self.wireless_mac.is_active() {
            self.sync_wireless_mac_nodes();
            self.advance_wireless_mac_events();
            return;
        }
        if !self.wireless.is_phy() {
            return;
        }
        let deadline = self.current_time() + self.dt;
        let due_bsm = self.wireless.drain_due(deadline);
        let due_vsl = self.wireless.drain_due_vsl(deadline);
        if due_bsm.is_empty() && due_vsl.is_empty() {
            return;
        }
        if !due_bsm.is_empty() && matches!(&self.net.rsu, Some(r) if r.enabled) {
            for bsm in due_bsm {
                self.deliver_bsm(bsm);
            }
        }
        for event in due_vsl {
            self.deliver_vsl_downlink(event);
        }
    }
}

/// 位置比较容差（`ShadowingModel.closeEnough`：`abs(a-b) < 1e-6`）。
pub(super) fn close_enough(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-6
}

/// 独立无线随机流上的单位均匀数 `(0, 1]`（`1 - lcg`，避免 `ln(0)`）。
/// M2 的 `WirelessControl` 与 M3 的 `WirelessMacControl` 共用同一抽样原语（各自持独立 `state`）。
#[inline]
pub(super) fn wireless_unit(state: &mut u64) -> f64 {
    1.0 - super::lcg(state)
}

/// 独立无线随机流上的标准正态（Box-Muller，每次消费 2 个均匀数、不缓存）。
#[inline]
pub(super) fn wireless_gaussian(state: &mut u64) -> f64 {
    let u1 = wireless_unit(state);
    let u2 = super::lcg(state);
    (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
}

/// 独立无线随机流上的 `Gamma(shape, scale)`（照 `NakagamiModel.java:41-72` 的 `sampleGamma` 算法）。
#[inline]
pub(super) fn wireless_sample_gamma(state: &mut u64, shape: f64, scale: f64) -> f64 {
    if shape < 1.0 {
        let c = 1.0 / shape;
        let d = (1.0 - shape) * shape.powf(shape / (1.0 - shape));
        loop {
            let u = wireless_unit(state);
            let v = wireless_unit(state);
            let z = -u.ln();
            let e = -v.ln();
            if z + e >= d {
                return scale * z.powf(c);
            }
        }
    }
    let d = shape - 1.0 / 3.0;
    let c = 1.0 / (9.0 * d).sqrt();
    loop {
        let x = wireless_gaussian(state);
        let mut v = 1.0 + c * x;
        if v <= 0.0 {
            continue;
        }
        v = v * v * v;
        let u = wireless_unit(state);
        if u < 1.0 - 0.0331 * (x * x) * (x * x) {
            return scale * d * v;
        }
        if u.ln() < 0.5 * x * x + d * (1.0 - v + v.ln()) {
            return scale * d * v;
        }
    }
}

/// 下行 VSL 广播帧长（bit）：`"VSL_UPSTREAM:<limit>:800.0:1750.0"` 的 UTF-8 字节数
/// + 54 字节 MAC/网络头（`AppDataPayload(String,..)`）+ 20 字节 IP 头（`MacLayer.estimateSize`）。
pub(super) fn vsl_frame_bits(limit_kmh: f64) -> f64 {
    let limit = crate::java_number::double_text(limit_kmh);
    let msg_bytes = VSL_UPSTREAM_PREFIX.len()
        + limit.len()
        + 1
        + VSL_ZONE_START_TEXT.len()
        + 1
        + VSL_ZONE_END_TEXT.len();
    (20 + 54 + msg_bytes) as f64 * 8.0
}

/// 路径损耗（dB）：`PL_d0 + 10n·log10(d/d0)`；`d == 0` 时 `log10(0) = -inf`（与 Java 同：
/// 功率 `+inf` 过门限；不 panic、不伪造有限值）。
#[inline]
pub(super) fn path_loss_db(d: f64, freq_hz: f64, d0: f64, n: f64) -> f64 {
    let pl_d0 = 20.0 * d0.log10() + 20.0 * freq_hz.log10() - 147.55;
    pl_d0 + 10.0 * n * (d / d0).log10()
}

/// 接收方（RSU）相对发送车的径向速度（m/s，带符号）。
///
/// 照 `Node.relativeSpeedTo`（`Node.java:21-32`）在 `this = 接收方(RSU)`、`object = 发送车` 的
/// 展开：`dir = (receiver − sender)/d`、`relV = v_receiver − v_sender = −v_sender`（RSU 静止），
/// 点积 = `v_sender · (sender − receiver)/d`；`d < 1e-6` 返回 0。发送车速度向量取 BSM 的 `(vx, vy)`。
/// 正号 = 远离 RSU，负号 = 驶向 RSU。
#[cfg(test)]
fn radial_speed_mps(bsm: &Bsm, rsu: (f64, f64)) -> f64 {
    radial_speed_xy(bsm.x, bsm.y, bsm.vx, bsm.vy, rsu)
}

/// 车辆（接收方或发送方）相对静止 RSU 的径向速度：`v · (vehicle − rsu)/d`。
/// 上行时接收方=RSU、下行时接收方=车辆，`Node.relativeSpeedTo` 的展开同为该点积（差一个负号
/// 在 Doppler 取绝对值后等价）。
pub(super) fn radial_speed_xy(x: f64, y: f64, vx: f64, vy: f64, rsu: (f64, f64)) -> f64 {
    let d = (x - rsu.0).hypot(y - rsu.1);
    if d < 1.0e-6 {
        return 0.0;
    }
    (vx * (x - rsu.0) + vy * (y - rsu.1)) / d
}

/// Doppler 噪声（mW，已知噪声底 mW 版本）；照 `PhyLayer.estimateDopplerNoisePower`（`PhyLayer.java:98-113`）：
/// `|v_radial| < 1e-9 ⇒ 0`；`noise_dB = 2·log10(1 + 0.02·2·dopplerHz)`；上限 `noiseFloor_mW×100`。
#[inline]
pub(super) fn doppler_noise_mw_with_floor(
    radial_speed: f64,
    freq_hz: f64,
    floor_mw: f64,
) -> f64 {
    if radial_speed.abs() < 1.0e-9 {
        return 0.0;
    }
    let doppler_hz = (radial_speed.abs() / SPEED_OF_LIGHT_MPS) * freq_hz;
    let spread = 2.0 * doppler_hz;
    let noise_db = DOPPLER_NOISE_SLOPE * (1.0 + DOPPLER_NOISE_SCALE * spread).log10();
    let noise_mw = 10f64.powf(noise_db / 10.0);
    noise_mw.min(floor_mw * DOPPLER_NOISE_MAX_FACTOR)
}

/// Doppler 噪声（mW）；照 `PhyLayer.estimateDopplerNoisePower`（`PhyLayer.java:98-113`）：
/// `|v_radial| < 1e-9 ⇒ 0`；`noise_dB = 2·log10(1 + 0.02·2·dopplerHz)`；上限 `noiseFloor_mW×100`。
#[inline]
pub(super) fn doppler_noise_mw(radial_speed: f64, freq_hz: f64, noise_floor_dbm: f64) -> f64 {
    let floor_mw = 10f64.powf(noise_floor_dbm / 10.0);
    doppler_noise_mw_with_floor(radial_speed, freq_hz, floor_mw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::{Network, RadioConfig};
    use crate::sim::test_support::*;
    use crate::sim::{Landing, SimConfig, Simulator, VehicleParams};

    fn bsm(id: &str, x: f64, y: f64, speed: f64, t: f64) -> Bsm {
        // 朝 +x 行驶（heading 0 ⇒ vx = speed, vy = 0）
        Bsm {
            sequence: 0,
            vehicle_id: id.to_string(),
            generation_time: t,
            receive_time: t,
            x,
            y,
            speed_ms: speed,
            vx: speed,
            vy: 0.0,
            heading: 0.0,
            accel: 0.0,
        }
    }

    #[test]
    fn mode_parse_accepts_only_phy_and_defaults_to_ideal() {
        assert_eq!(WirelessMode::parse(None), WirelessMode::Ideal);
        assert_eq!(WirelessMode::parse(Some("")), WirelessMode::Ideal);
        assert_eq!(WirelessMode::parse(Some("ideal")), WirelessMode::Ideal);
        assert_eq!(WirelessMode::parse(Some("PHY")), WirelessMode::Phy);
        assert_eq!(WirelessMode::parse(Some(" phy ")), WirelessMode::Phy);
        assert_eq!(WirelessMode::parse(Some("statistical")), WirelessMode::Ideal);
        assert_eq!(WirelessMode::as_str(WirelessMode::Ideal), "ideal");
        assert_eq!(WirelessMode::as_str(WirelessMode::Phy), "phy");
    }

    #[test]
    fn mode_parse_accepts_phy_mac_without_changing_phy_and_ideal() {
        // M3（ADR-31）：`phy_mac` 大小写/首尾空白容忍 → `PhyMac`；`as_str` 规范名。
        assert_eq!(WirelessMode::parse(Some("phy_mac")), WirelessMode::PhyMac);
        assert_eq!(WirelessMode::parse(Some(" PHY_MAC ")), WirelessMode::PhyMac);
        assert_eq!(WirelessMode::parse(Some("Phy_Mac")), WirelessMode::PhyMac);
        assert_eq!(WirelessMode::as_str(WirelessMode::PhyMac), "phy_mac");
        // 未知值（含调研名 phymac/full/statistical 与空串/缺省）仍回落 Ideal；phy 不变。
        for unknown in ["phymac", "phy-mac", "full", "statistical", "", "  "] {
            assert_eq!(WirelessMode::parse(Some(unknown)), WirelessMode::Ideal, "未知值 {unknown:?}");
        }
        assert_eq!(WirelessMode::parse(None), WirelessMode::Ideal);
        assert_eq!(WirelessMode::parse(Some(" phy ")), WirelessMode::Phy);
        // `is_phy()` 只代表 Phy（M2 单 RSU）；PhyMac 不得落进 M2 路径。
        assert!(!WirelessControl::new(WirelessMode::PhyMac, 1).is_phy());
        assert!(WirelessControl::new(WirelessMode::Phy, 1).is_phy());
        // 配置路径：`LS_WIRELESS_MODE=" PHY_MAC "` → `PhyMac`（无新环境变量）。
        let cfg = SimConfig::from_lookup(|k| match k {
            "LS_WIRELESS_MODE" => Some(" PHY_MAC ".to_string()),
            _ => None,
        });
        assert_eq!(cfg.wireless_mode, WirelessMode::PhyMac);
    }

    #[test]
    fn path_loss_matches_java_formula_and_zero_distance_is_infinite_power() {
        // PL_d0 = 20*log10(1) + 20*log10(2.4e9) - 147.55 = 40.05422482...
        let d0 = path_loss_db(1.0, CARRIER_FREQUENCY_HZ, 1.0, 3.0);
        assert!((d0 - 40.054_224_8).abs() < 1e-6, "PL(1m) = {d0}");
        let d10 = path_loss_db(10.0, CARRIER_FREQUENCY_HZ, 1.0, 3.0);
        assert!((d10 - (d0 + 30.0)).abs() < 1e-9, "n=3、10 倍距离 = +30 dB，实得 {d10}");
        assert!(path_loss_db(0.0, CARRIER_FREQUENCY_HZ, 1.0, 3.0).is_infinite());
        assert!(path_loss_db(0.0, CARRIER_FREQUENCY_HZ, 1.0, 3.0).is_sign_negative());
    }

    #[test]
    fn doppler_noise_hits_the_java_cap_for_moving_vehicles() {
        // 任何移动车：2*log10(1+0.02*2*dopplerHz) > 0 ⇒ mW > 1 ⇒ 被 floor_mW*100 截到 -80 dBm。
        let mw = doppler_noise_mw(30.0, CARRIER_FREQUENCY_HZ, -100.0);
        let cap = 10f64.powf((-100.0 + 20.0) / 10.0);
        assert!((mw - cap).abs() < 1e-15, "moving vehicle noise = cap {cap:e}, got {mw:e}");
        // 静止车（|v_radial| < 1e-9）⇒ 0（只余 noiseFloor）。
        assert_eq!(doppler_noise_mw(0.0, CARRIER_FREQUENCY_HZ, -100.0), 0.0);
        assert_eq!(doppler_noise_mw(5e-10, CARRIER_FREQUENCY_HZ, -100.0), 0.0);
    }

    #[test]
    fn radial_speed_matches_java_receiver_relative_to_sender() {
        // 车在 RSU 东侧 10 m 处朝 +x（远离 RSU）行驶 ⇒ 径向速度 +speed（正 = 远离）。
        let rsu = (0.0, 0.0);
        let away = bsm("a", 10.0, 0.0, 20.0, 0.0);
        assert!((radial_speed_mps(&away, rsu) - 20.0).abs() < 1e-12);
        // 车在 RSU 东侧 10 m 处朝 −x（驶向 RSU）行驶 ⇒ −speed。
        let toward = Bsm { vx: -20.0, vy: 0.0, ..away };
        assert!((radial_speed_mps(&toward, rsu) - (-20.0)).abs() < 1e-12);
        // 与 RSU 重合（d < 1e-6）⇒ 0（Java Node.relativeSpeedTo 同）。
        let same = bsm("s", 0.0, 0.0, 20.0, 0.0);
        assert_eq!(radial_speed_mps(&same, rsu), 0.0);
        // 垂直方向（y=10, 朝 +x）⇒ 点积为 0。
        let perp = bsm("p", 0.0, 10.0, 20.0, 0.0);
        assert!(radial_speed_mps(&perp, rsu).abs() < 1e-12);
    }

    #[test]
    fn phy_accepts_high_power_and_drops_below_sensitivity() {
        let rsu = (0.0, 0.0);
        let receiver = RadioConfig::default();
        let strong = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        let weak = RadioConfig { tx_power_dbm: -100.0, ..RadioConfig::default() };
        for seed in [1u64, 7, 42, 99] {
            let mut accept = WirelessControl::new(WirelessMode::Phy, seed);
            accept.submit_uplink_bsm(bsm("a", 10.0, 0.0, 0.0, 0.5), &strong, &receiver, rsu);
            let got = accept.drain_due(1.0);
            assert_eq!(got.len(), 1, "seed {seed}：100 dBm 在 10 m 处必须接受");
            let mut drop = WirelessControl::new(WirelessMode::Phy, seed);
            drop.submit_uplink_bsm(bsm("a", 10.0, 0.0, 0.0, 0.5), &weak, &receiver, rsu);
            assert!(drop.drain_due(1.0).is_empty(), "seed {seed}：−100 dBm 必须低于灵敏度 -92 丢弃");
        }
    }

    #[test]
    fn sensitivity_and_sir_equality_boundaries_are_accepting() {
        // 门限语义：灵敏度 `rxPower < sensitivity` 才丢（PhyLayer.java:61）⇒ 相等必须收；
        // SIR `SIR_dB >= minSIR`（PhyLayer.java:80）⇒ 相等必须收。
        // 用同种子的探针实例先消费完全相同的阴影/Nakagami 抽样算出 rx，再把 rx/SIR 原值写回门限，
        // 从而让「相等」是逐位相等而不是统计近似。
        let rsu = (0.0, 0.0);
        let sender = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        let base = RadioConfig { sensitivity_dbm: -1000.0, ..RadioConfig::default() };
        let seed = 77;
        let probe_rx = {
            let mut p = WirelessControl::new(WirelessMode::Phy, seed);
            let d = 10.0;
            let pl = path_loss_db(d, CARRIER_FREQUENCY_HZ, PATH_LOSS_D0, PATH_LOSS_EXPONENT);
            let shadow = p.shadow_db("a", (10.0, 0.0), rsu);
            let gain = p.sample_gamma(NAKAGAMI_M, NAKAGAMI_OMEGA / NAKAGAMI_M);
            sender.tx_power_dbm - pl + shadow + 10.0 * gain.log10()
        };
        // 1) 灵敏度恰等于 rx：`rx < sensitivity` 为假 ⇒ 收。
        let eq_sens = RadioConfig { sensitivity_dbm: probe_rx, ..base };
        let mut w = WirelessControl::new(WirelessMode::Phy, seed);
        w.submit_uplink_bsm(bsm("a", 10.0, 0.0, 0.0, 0.0), &sender, &eq_sens, rsu);
        assert_eq!(w.drain_due(1.0).len(), 1, "rx == sensitivity 必须接收（`<` 才丢）");
        // 2) 灵敏度略高于 rx（+1 ULP）：`rx < sensitivity` 为真 ⇒ 丢。
        let above = f64::from_bits(probe_rx.to_bits() + 1);
        let above_sens = RadioConfig { sensitivity_dbm: above, ..base };
        let mut w = WirelessControl::new(WirelessMode::Phy, seed);
        w.submit_uplink_bsm(bsm("a", 10.0, 0.0, 0.0, 0.0), &sender, &above_sens, rsu);
        assert!(w.drain_due(1.0).is_empty(), "rx 低于 sensitivity 1 ULP 必须丢");

        // 3) SIR 恰等于 minSIR：`SIR >= minSIR` 为真 ⇒ 收；高于 1 ULP ⇒ 丢。
        // 移动车 ⇒ Doppler 噪声顶到 cap，干扰功率可解析：floor(1e-10 mW) + cap(1e-8 mW)。
        let moving = bsm("a", 10.0, 0.0, 20.0, 0.0);
        let radial = radial_speed_mps(&moving, rsu);
        let interference_mw = 10f64.powf(base.noise_floor_dbm / 10.0)
            + doppler_noise_mw(radial, CARRIER_FREQUENCY_HZ, base.noise_floor_dbm);
        let sir = probe_rx - 10.0 * interference_mw.log10();
        let eq_sir = RadioConfig { sensitivity_dbm: -1000.0, min_sir_db: sir, ..base };
        let mut w = WirelessControl::new(WirelessMode::Phy, seed);
        w.submit_uplink_bsm(moving.clone(), &sender, &eq_sir, rsu);
        assert_eq!(w.drain_due(1.0).len(), 1, "SIR == minSIR 必须接收（`>=`）");
        let above_sir = f64::from_bits(sir.to_bits() + 1);
        let strict_sir = RadioConfig { sensitivity_dbm: -1000.0, min_sir_db: above_sir, ..base };
        let mut w = WirelessControl::new(WirelessMode::Phy, seed);
        w.submit_uplink_bsm(moving, &sender, &strict_sir, rsu);
        assert!(w.drain_due(1.0).is_empty(), "SIR 低于 minSIR 1 ULP 必须丢");
    }

    #[test]
    fn arrival_time_equals_generation_plus_propagation_plus_frame_duration() {
        let rsu = (0.0, 0.0);
        let sender = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        let receiver = RadioConfig::default();
        let mut w = WirelessControl::new(WirelessMode::Phy, 11);
        let d = 10.0;
        w.submit_uplink_bsm(bsm("a", d, 0.0, 0.0, 0.5), &sender, &receiver, rsu);
        let got = w.drain_due(1.0);
        assert_eq!(got.len(), 1);
        let expected = 0.5 + d / SPEED_OF_LIGHT_MPS + BSM_FRAME_BITS / 6.0e6;
        assert_eq!(got[0].receive_time, expected, "到达时刻须逐位等于 gen + d/c + 帧时长");
        assert_eq!(got[0].generation_time, 0.5, "生成时刻不变");
        assert!(got[0].receive_time > got[0].generation_time);
    }

    #[test]
    fn drain_uses_strict_less_than_boundary() {
        let rsu = (0.0, 0.0);
        let sender = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        let receiver = RadioConfig::default();
        let d = 30.0;
        let expected = 0.2 + d / SPEED_OF_LIGHT_MPS + BSM_FRAME_BITS / 6.0e6;
        let mut w = WirelessControl::new(WirelessMode::Phy, 5);
        w.submit_uplink_bsm(bsm("a", d, 0.0, 0.0, 0.2), &sender, &receiver, rsu);
        assert!(w.drain_due(expected).is_empty(), "arrive == deadline 不得当步交付（严格 <）");
        assert_eq!(w.pending_len(), 1);
        let tiny = f64::from_bits(expected.to_bits() + 1);
        assert_eq!(w.drain_due(tiny).len(), 1, "deadline 略大于 arrive ⇒ 交付");
        assert_eq!(w.pending_len(), 0);
    }

    #[test]
    fn same_instant_delivery_keeps_submission_order_and_distance_orders_arrival() {
        let rsu = (0.0, 0.0);
        let sender = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        let receiver = RadioConfig::default();
        // 同距离、同代时刻 ⇒ arrive 逐位相同（接受分支 RNG 不影响 arrive）；按提交序交付。
        let mut w = WirelessControl::new(WirelessMode::Phy, 21);
        w.submit_uplink_bsm(bsm("a", 10.0, 0.0, 0.0, 0.0), &sender, &receiver, rsu);
        w.submit_uplink_bsm(bsm("b", 10.0, 0.0, 0.0, 0.0), &sender, &receiver, rsu);
        let got = w.drain_due(1.0);
        assert_eq!(
            got.iter().map(|b| b.vehicle_id.as_str()).collect::<Vec<_>>(),
            vec!["a", "b"],
            "同刻事件必须按提交序交付"
        );
        assert_eq!(got[0].receive_time, got[1].receive_time);
        // 远者先提交、近者后提交 ⇒ 近者先到（到达时间决定顺序，不是提交序）。
        let mut w = WirelessControl::new(WirelessMode::Phy, 21);
        w.submit_uplink_bsm(bsm("far", 20.0, 0.0, 0.0, 0.0), &sender, &receiver, rsu);
        w.submit_uplink_bsm(bsm("near", 1.0, 0.0, 0.0, 0.0), &sender, &receiver, rsu);
        let got = w.drain_due(1.0);
        assert_eq!(
            got.iter().map(|b| b.vehicle_id.as_str()).collect::<Vec<_>>(),
            vec!["near", "far"],
            "到达时刻按距离排序，近者先交付"
        );
        assert!(got[0].receive_time < got[1].receive_time);
    }

    #[test]
    fn shadow_cache_is_reused_only_while_positions_are_unchanged() {
        let rsu = (0.0, 0.0);
        let mut w = WirelessControl::new(WirelessMode::Phy, 33);
        let a = w.shadow_db("v", (10.0, 2.0), rsu);
        let b = w.shadow_db("v", (10.0, 2.0 + 5e-7), rsu);
        assert_eq!(a, b, "位置差 <1e-6 必须复用缓存阴影");
        let c = w.shadow_db("v", (10.0, 2.0 + 2e-6), rsu);
        assert_ne!(a, c, "位置差 ≥1e-6 必须重抽");
    }

    #[test]
    fn shared_shadowing_cache_is_order_independent_and_reuses_only_at_same_position() {
        let mut cache = ShadowingCache::default();
        let mut rng = 7u64;
        let first = cache.shadow_db(
            ShadowingCache::pair_key("b", "a"), (1.0, 2.0), (3.0, 4.0), &mut rng,
        );
        let same = cache.shadow_db(
            ShadowingCache::pair_key("a", "b"), (1.0, 2.0), (3.0, 4.0), &mut rng,
        );
        assert_eq!(first, same, "无序节点对的规范键必须命中同一缓存");
        let moved = cache.shadow_db(
            ShadowingCache::pair_key("a", "b"), (1.0, 2.0), (3.0, 4.0 + 2e-6), &mut rng,
        );
        assert_ne!(first, moved, "位置差 ≥1e-6 必须重抽");
    }

    #[test]
    fn shadow_keys_distinguish_single_and_pair_with_same_text() {
        // 单键（M2，按车辆）与对键（M3，节点对）即使文本相同也不得共享条目。
        assert_ne!(ShadowingCache::single_key("a"), ShadowingCache::pair_key("a", ""), "单键 ≠ 空槽对键");
        assert_ne!(ShadowingCache::single_key("a"), ShadowingCache::pair_key("", "a"), "单键 ≠ 交换序对键");
        let mut cache = ShadowingCache::default();
        let mut rng = 11u64;
        let single = cache.shadow_db(
            ShadowingCache::single_key("a"), (1.0, 2.0), (3.0, 4.0), &mut rng,
        );
        let rng_after_single = rng;
        let pair = cache.shadow_db(
            ShadowingCache::pair_key("a", ""), (1.0, 2.0), (3.0, 4.0), &mut rng,
        );
        assert_ne!(single, pair, "单键与对键不得命中同一条目");
        assert_ne!(rng, rng_after_single, "两个不同键必须各自抽样并消费 RNG");
    }

    #[test]
    fn independent_seed_stream_is_reproducible_and_excludes_sim_seed() {
        let mut a = WirelessControl::new(WirelessMode::Phy, DEFAULT_WIRELESS_SEED);
        let mut b = WirelessControl::new(WirelessMode::Phy, DEFAULT_WIRELESS_SEED);
        let mut c = WirelessControl::new(WirelessMode::Phy, DEFAULT_WIRELESS_SEED + 1);
        let ga: Vec<f64> = (0..4).map(|_| wireless_gaussian(&mut a.rng)).collect();
        let gb: Vec<f64> = (0..4).map(|_| wireless_gaussian(&mut b.rng)).collect();
        let gc: Vec<f64> = (0..4).map(|_| wireless_gaussian(&mut c.rng)).collect();
        assert_eq!(ga, gb, "同种子抽样序列必须逐位一致");
        assert_ne!(ga, gc, "不同种子必须给出不同序列");
        assert_ne!(DEFAULT_WIRELESS_SEED, crate::sim::DEFAULT_SIM_SEED);
    }

    #[test]
    fn gamma_fading_has_unit_mean_for_default_parameters() {
        // Gamma(m=2, scale=1/m=0.5) 均值 = shape*scale = 1 ⇒ E[gain] ≈ 1（大样本容差）。
        let mut w = WirelessControl::new(WirelessMode::Phy, 20261224);
        let n = 20_000u32;
        let sum: f64 = (0..n).map(|_| w.sample_gamma(NAKAGAMI_M, NAKAGAMI_OMEGA / NAKAGAMI_M)).sum();
        let mean = sum / f64::from(n);
        assert!((mean - 1.0).abs() < 0.05, "Nakagami m=2 的 Gamma 均值应 ≈1，实得 {mean}");
        assert!(mean > 0.0);
    }

    #[test]
    fn config_reads_wireless_mode_and_independent_seed_with_fallbacks() {
        let defaults = SimConfig::default();
        assert_eq!(defaults.wireless_mode, WirelessMode::Ideal);
        assert_eq!(defaults.wireless_seed, DEFAULT_WIRELESS_SEED);
        let cfg = SimConfig::from_lookup(|k| match k {
            "LS_WIRELESS_MODE" => Some("phy".to_string()),
            "LS_WIRELESS_SEED" => Some("0x10".to_string()),
            _ => None,
        });
        assert_eq!(cfg.wireless_mode, WirelessMode::Phy);
        assert_eq!(cfg.wireless_seed, 16);
        let bad = SimConfig::from_lookup(|k| match k {
            "LS_WIRELESS_MODE" => Some("statistical".to_string()),
            "LS_WIRELESS_SEED" => Some("not-a-number".to_string()),
            _ => None,
        });
        assert_eq!(bad.wireless_mode, WirelessMode::Ideal, "未知模式回落 ideal");
        assert_eq!(bad.wireless_seed, DEFAULT_WIRELESS_SEED, "坏种子回落默认");
    }

    /// 集成夹具：直线路 300 m + RSU(0,0) + 一辆位于 x=50 的车（默认参数/无线电可覆写）。
    fn sim_with_rsu(mode: WirelessMode, rsu_radio: RadioConfig, obu_radio: RadioConfig) -> Simulator {
        let mut net: Network = straight_net(1, 300.0, 1, 0.0);
        net.rsu = Some(crate::network::Rsu {
            name: "RSU_1".to_string(),
            rsu_no: 1,
            x: 0.0,
            y: 0.0,
            radius: 1000.0,
            road_no: 1,
            enabled: true,
            radio: rsu_radio,
        });
        let mut cfg = SimConfig::default();
        cfg.wireless_mode = mode;
        let mut sim = Simulator::new_with_config(net.clone(), 0.1, &cfg);
        let mut params = VehicleParams::from_type(&net.car_inputs[0].vehicle_types[0]);
        params.obu_radio = obu_radio;
        sim.insert_external_vehicle("v1", &params, Landing::on_road(1, 1, 50.0));
        sim
    }

    #[test]
    fn phy_mode_power_changes_uplink_reception_while_ideal_is_circle_based() {
        let strong = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        let weak = RadioConfig { tx_power_dbm: -100.0, ..RadioConfig::default() };
        let rx = RadioConfig::default();

        let mut ok = sim_with_rsu(WirelessMode::Phy, rx, strong);
        ok.step();
        assert_eq!(ok.vsl.bsms.len(), 1, "PHY 高功率应收到 1 条 BSM");
        let b = ok.vsl.bsms.front().expect("bsm");
        assert_eq!(b.sequence, 1, "交付时按到达序分配 sequence");
        assert!(b.receive_time > b.generation_time, "PHY 接收时刻晚于生成时刻（含帧时长）");
        let d = 50.0f64; // 车起步位置 50 m；第一步后略大于 50 m ⇒ 下界成立
        assert!(
            b.receive_time - b.generation_time > d / SPEED_OF_LIGHT_MPS + BSM_FRAME_BITS / 6.0e6,
            "时延须 > d/c + 帧时长（312 µs），实得 {}",
            b.receive_time - b.generation_time
        );
        assert_eq!(ok.last_bsm_sequence(), 1);

        let mut dropped = sim_with_rsu(WirelessMode::Phy, rx, weak);
        dropped.step();
        assert!(dropped.vsl.bsms.is_empty(), "PHY 低功率应被灵敏度/SIR 屏障拒绝");
        assert_eq!(dropped.last_bsm_sequence(), 0);

        // Ideal：同样低功率也收（只看圆内），且 receive_time == generation_time。
        let mut ideal = sim_with_rsu(WirelessMode::Ideal, rx, weak);
        ideal.step();
        assert_eq!(ideal.vsl.bsms.len(), 1, "Ideal 圆内无视功率");
        let bi = ideal.vsl.bsms.front().expect("bsm");
        assert_eq!(bi.receive_time, bi.generation_time);
        assert_eq!(bi.sequence, 1);
    }

    #[test]
    fn phy_mode_only_rsu_sensitivity_change_also_moves_reception_boundary() {
        let strong = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        // 10 m 处 rx ≈ 100 − 40.05 − 30·log10(10) + 噪声 ≈ 30 dBm；
        // RSU 灵敏度 +100 dB 会拒；−100 dB 会收 —— 同一 OBU 功率、只改 RSU 侧。
        let strict = RadioConfig { sensitivity_dbm: 100.0, ..RadioConfig::default() };
        let mut s = sim_with_rsu(WirelessMode::Phy, strict, strong);
        s.step();
        assert!(s.vsl.bsms.is_empty(), "RSU 灵敏度 100 dB ⇒ 30 dBm 的接收功率被拒");
        let permissive = RadioConfig { sensitivity_dbm: -100.0, ..RadioConfig::default() };
        let mut p = sim_with_rsu(WirelessMode::Phy, permissive, strong);
        p.step();
        assert_eq!(p.vsl.bsms.len(), 1, "RSU 灵敏度 -100 dB ⇒ 收下");
    }

    #[test]
    fn in_flight_event_survives_vehicle_exit_and_reset_clears_pending() {
        // dt 取 0.0001 s：帧时长 0.000312 s > dt ⇒ 第一步事件仍在途（pending），未交付。
        let net = {
            let mut net = straight_net(1, 300.0, 1, 0.0);
            net.rsu = Some(crate::network::Rsu {
                name: "RSU_1".to_string(),
                rsu_no: 1,
                x: 0.0,
                y: 0.0,
                radius: 1000.0,
                road_no: 1,
                enabled: true,
                radio: RadioConfig::default(),
            });
            net
        };
        let mut cfg = SimConfig::default();
        cfg.wireless_mode = WirelessMode::Phy;
        let mut sim = Simulator::new_with_config(net, 0.0001, &cfg);
        let mut params = VehicleParams::default();
        params.obu_radio = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        sim.insert_external_vehicle("v1", &params, Landing::on_road(1, 1, 50.0));
        sim.step();
        assert_eq!(sim.vsl.bsms.len(), 0, "帧时长 312 µs > dt 100 µs ⇒ 首步未到");
        assert_eq!(sim.wireless.pending_len(), 1, "事件在途");

        // 发送车退出（移除）不撤回在途事件。
        assert!(sim.remove_vehicle("v1"));
        // 事件在 t≈0.000412 s 到达：dt=0.0001 ⇒ 第 5 步内（deadline 0.0005）才严格越过。
        for _ in 0..4 {
            sim.step();
        }
        assert_eq!(sim.vsl.bsms.len(), 1, "已调度事件在发送车退出后仍应到达");
        assert_eq!(sim.vsl.bsms.front().expect("bsm").vehicle_id, "v1");

        // 重置：在途事件/缓存清空、随机流回到初值。
        sim.step();
        sim.reset();
        assert_eq!(sim.wireless.pending_len(), 0);
        assert_eq!(sim.wireless.rng, DEFAULT_WIRELESS_SEED);
        assert!(sim.vsl.bsms.is_empty());
        assert_eq!(sim.last_bsm_sequence(), 0);
        assert_eq!(sim.first_available_bsm_sequence(), 1);
    }

    #[test]
    fn wireless_seed_moves_channel_rng_but_not_traffic_trajectory() {
        // RNG 隔离（AC3）：同一 LS_SEED / 同一交通输入，只改 LS_WIRELESS_SEED ⇒
        // 车流轨迹逐位相同，而无线信道随机流状态不同（PHY 确实消费了独立流）。
        let mut cfg_a = SimConfig::default();
        cfg_a.wireless_mode = WirelessMode::Phy;
        cfg_a.wireless_seed = DEFAULT_WIRELESS_SEED;
        let mut cfg_b = SimConfig { wireless_seed: DEFAULT_WIRELESS_SEED + 1, ..cfg_a.clone() };
        let make_net = || {
            let mut net = straight_net(1, 300.0, 1, 0.0);
            net.rsu = Some(crate::network::Rsu {
                name: "RSU_1".to_string(),
                rsu_no: 1,
                x: 0.0,
                y: 0.0,
                radius: 1000.0,
                road_no: 1,
                enabled: true,
                radio: RadioConfig::default(),
            });
            net
        };
        let mut a = Simulator::new_with_config(make_net(), 0.1, &cfg_a);
        let mut b = Simulator::new_with_config(make_net(), 0.1, &cfg_b);
        // 起点：主 RNG 来自 LS_SEED 默认，无线 RNG 来自独立默认常量（互不相等）。
        assert_eq!(a.wireless.rng, DEFAULT_WIRELESS_SEED);
        assert_eq!(a.rng, crate::sim::DEFAULT_SIM_SEED);
        assert_ne!(DEFAULT_WIRELESS_SEED, crate::sim::DEFAULT_SIM_SEED);
        let mut params = VehicleParams::default();
        params.obu_radio = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        a.insert_external_vehicle("v1", &params, Landing::on_road(1, 1, 50.0));
        b.insert_external_vehicle("v1", &params, Landing::on_road(1, 1, 50.0));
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
        assert_eq!(traj(&a), traj(&b), "无线种子不得影响车流轨迹（RNG 隔离）");
        assert_ne!(a.wireless.rng, b.wireless.rng, "PHY 步内必须消费了独立无线 RNG");
        assert_ne!(a.wireless.rng, DEFAULT_WIRELESS_SEED, "无线 RNG 必须随抽样推进");
    }

    #[test]
    fn non_positive_or_non_finite_phy_rate_is_dropped_not_queued_forever() {
        // 评审 F1：直接构造（绕过 XML 回落）的坏 phyRate 不得入队成永不交付的 pending 事件。
        let rsu = (0.0, 0.0);
        let receiver = RadioConfig::default();
        for bad in [0.0, -6.0e6, f64::INFINITY, f64::NAN] {
            let sender = RadioConfig { tx_power_dbm: 100.0, phy_rate_bps: bad, ..RadioConfig::default() };
            let mut w = WirelessControl::new(WirelessMode::Phy, 5);
            w.submit_uplink_bsm(bsm("a", 10.0, 0.0, 0.0, 0.0), &sender, &receiver, rsu);
            assert_eq!(w.pending_len(), 0, "phyRate={bad} 不得入队");
            assert!(w.drain_due(f64::INFINITY).is_empty(), "phyRate={bad} 不得交付");
        }
    }

    #[test]
    fn disabled_rsu_drops_due_arrivals_instead_of_caching_them() {
        // 评审提示：接收方（RSU）不存活 ⇒ 到达事件出队但丢弃（同 Java receiver::isAlive 守卫）。
        let net = {
            let mut net = straight_net(1, 300.0, 1, 0.0);
            net.rsu = Some(crate::network::Rsu {
                name: "RSU_1".to_string(),
                rsu_no: 1,
                x: 0.0,
                y: 0.0,
                radius: 1000.0,
                road_no: 1,
                enabled: true,
                radio: RadioConfig::default(),
            });
            net
        };
        let mut cfg = SimConfig::default();
        cfg.wireless_mode = WirelessMode::Phy;
        let mut sim = Simulator::new_with_config(net, 0.0001, &cfg);
        let mut params = VehicleParams::default();
        params.obu_radio = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        sim.insert_external_vehicle("v1", &params, Landing::on_road(1, 1, 50.0));
        sim.step();
        assert_eq!(sim.wireless.pending_len(), 1, "前置：事件在途");
        sim.test_net_mut().rsu.as_mut().expect("rsu").enabled = false;
        for _ in 0..4 {
            sim.step();
        }
        assert_eq!(sim.wireless.pending_len(), 0, "到点事件必须出队");
        assert!(sim.vsl.bsms.is_empty(), "RSU 停用 ⇒ 到达事件不得入缓存");
        assert_eq!(sim.last_bsm_sequence(), 0);
    }

    #[test]
    fn load_obu_false_vehicles_do_not_transmit_in_phy_mode() {
        let mut net = straight_net(1, 300.0, 1, 0.0);
        net.rsu = Some(crate::network::Rsu {
            name: "RSU_1".to_string(),
            rsu_no: 1,
            x: 0.0,
            y: 0.0,
            radius: 1000.0,
            road_no: 1,
            enabled: true,
            radio: RadioConfig::default(),
        });
        let mut cfg = SimConfig::default();
        cfg.wireless_mode = WirelessMode::Phy;
        let mut sim = Simulator::new_with_config(net, 0.1, &cfg);
        let mut params = VehicleParams::default();
        params.load_obu = false;
        params.obu_radio = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        sim.insert_external_vehicle("no-obu", &params, Landing::on_road(1, 1, 50.0));
        sim.step();
        assert!(sim.vsl.bsms.is_empty(), "无 OBU 的车辆不发送 BSM");
        assert_eq!(sim.wireless.pending_len(), 0);
    }

    #[test]
    fn estimated_generation_order_does_not_leak_into_phy_sequence() {
        // 两条车：远车先在 fleet 顺序（id 字典序 a=远, b=近）；近车后提交但先到 ⇒ 近车 sequence 1。
        let mut net = straight_net(1, 300.0, 1, 0.0);
        net.rsu = Some(crate::network::Rsu {
            name: "RSU_1".to_string(),
            rsu_no: 1,
            x: 0.0,
            y: 0.0,
            radius: 1000.0,
            road_no: 1,
            enabled: true,
            radio: RadioConfig::default(),
        });
        let mut cfg = SimConfig::default();
        cfg.wireless_mode = WirelessMode::Phy;
        let mut sim = Simulator::new_with_config(net, 0.1, &cfg);
        let mut params = VehicleParams::default();
        params.obu_radio = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        sim.insert_external_vehicle("a_far", &params, Landing::on_road(1, 1, 200.0));
        sim.insert_external_vehicle("b_near", &params, Landing::on_road(1, 1, 5.0));
        sim.vehicles.get_mut("a_far").expect("far").speed = 0.0;
        sim.vehicles.get_mut("b_near").expect("near").speed = 0.0;
        sim.step();
        let ids: Vec<(&str, u64)> = sim
            .vsl
            .bsms
            .iter()
            .map(|b| (b.vehicle_id.as_str(), b.sequence))
            .collect();
        let near_seq = ids.iter().find(|(id, _)| *id == "b_near").expect("near bsm").1;
        let far_seq = ids.iter().find(|(id, _)| *id == "a_far").expect("far bsm").1;
        assert!(near_seq < far_seq, "近车先到 ⇒ 先分配 sequence（实得 near={near_seq} far={far_seq}）");
    }

    #[test]
    fn downlink_vsl_frame_bits_matches_java_string_lengths() {
        assert_eq!(crate::java_number::double_text(60.0), "60.0");
        assert_eq!(crate::java_number::double_text(33.33), "33.33");
        assert_eq!(crate::java_number::double_text(1.0e7), "1.0E7");
        assert_eq!(crate::java_number::double_text(1.0e-4), "1.0E-4");
        // 13 + "60.0"(4) + 1 + "800.0"(5) + 1 + "1750.0"(6) = 30 B；+54+20 = 104 B = 832 bit。
        assert_eq!(vsl_frame_bits(60.0), 832.0);
        assert_eq!(vsl_frame_bits(0.0), (20 + 54 + 29) as f64 * 8.0);
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(vsl_frame_bits(bad).is_finite(), "frame_bits 必有限");
        }
    }

    #[test]
    fn downlink_vsl_uses_rsu_tx_power_and_not_obu_tx_power() {
        let rsu = (0.0, 0.0);
        let strong = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        let weak = RadioConfig { tx_power_dbm: -100.0, ..RadioConfig::default() };
        let receiver = RadioConfig { sensitivity_dbm: -92.0, ..RadioConfig::default() };
        let mut ok = WirelessControl::new(WirelessMode::Phy, 9);
        ok.submit_downlink_vsl("a", 0, 10.0, 0.0, 0.0, 0.0, 1.0, 60.0, &strong, &receiver, rsu);
        assert_eq!(ok.pending_vsl_len(), 1, "强 RSU 应接受");
        let mut low = WirelessControl::new(WirelessMode::Phy, 9);
        low.submit_downlink_vsl("a", 0, 10.0, 0.0, 0.0, 0.0, 1.0, 60.0, &weak, &receiver, rsu);
        assert_eq!(low.pending_vsl_len(), 0, "弱 RSU 应低于灵敏度丢弃");
        // 接收方的 txPower 不参与判决（只作接收参数）；换 OBU txPower 结果不变。
        for obu_tx in [100.0, -100.0] {
            let rx = RadioConfig { tx_power_dbm: obu_tx, sensitivity_dbm: -92.0, ..RadioConfig::default() };
            let mut w = WirelessControl::new(WirelessMode::Phy, 9);
            w.submit_downlink_vsl("a", 0, 10.0, 0.0, 0.0, 0.0, 1.0, 60.0, &strong, &rx, rsu);
            assert_eq!(w.pending_vsl_len(), 1, "OBU txPower={obu_tx} 不应影响下行接收");
        }
        let insensitive = RadioConfig { sensitivity_dbm: 1000.0, ..receiver };
        let mut drop = WirelessControl::new(WirelessMode::Phy, 9);
        drop.submit_downlink_vsl("a", 0, 10.0, 0.0, 0.0, 0.0, 1.0, 60.0, &strong, &insensitive, rsu);
        assert_eq!(drop.pending_vsl_len(), 0, "接收灵敏度不足应丢弃");
    }

    #[test]
    fn downlink_vsl_arrival_formula_and_drain_order() {
        let rsu = (0.0, 0.0);
        let sender = RadioConfig { tx_power_dbm: 200.0, ..RadioConfig::default() };
        let receiver = RadioConfig { sensitivity_dbm: -1000.0, ..RadioConfig::default() };
        let mut w = WirelessControl::new(WirelessMode::Phy, 13);
        // 同距离、同生成时刻的两次提交按提交序返回；远车更晚到。
        w.submit_downlink_vsl("a", 0, 10.0, 0.0, 0.0, 0.0, 1.0, 60.0, &sender, &receiver, rsu);
        w.submit_downlink_vsl("a", 0, 10.0, 0.0, 0.0, 0.0, 1.0, 40.0, &sender, &receiver, rsu);
        w.submit_downlink_vsl("b", 0, 20.0, 0.0, 0.0, 0.0, 1.0, 60.0, &sender, &receiver, rsu);
        assert_eq!(w.pending_vsl_len(), 3);
        assert!(w.drain_due_vsl(1.0).is_empty(), "严格 <：到达前不出队");
        let due = w.drain_due_vsl(f64::INFINITY);
        assert_eq!(due.len(), 3);
        assert_eq!(due[0].vehicle_id, "a");
        assert_eq!(due[0].limit_kmh, 60.0);
        assert_eq!(due[1].limit_kmh, 40.0, "同到达时刻按提交序");
        assert_eq!(due[2].vehicle_id, "b");
        let expect = 1.0 + 10.0 / SPEED_OF_LIGHT_MPS + 832.0 / 6.0e6;
        assert!((due[0].arrive - expect).abs() < 1e-15, "到达时刻 = 生成 + d/c + 帧时长");
        assert!(due[2].arrive > due[0].arrive, "更远 ⇒ 传播/帧时延不更早");
        for bad_rate in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let bad = RadioConfig { tx_power_dbm: 200.0, phy_rate_bps: bad_rate, ..RadioConfig::default() };
            let mut d = WirelessControl::new(WirelessMode::Phy, 13);
            d.submit_downlink_vsl("a", 0, 10.0, 0.0, 0.0, 0.0, 1.0, 60.0, &bad, &receiver, rsu);
            assert_eq!(d.pending_vsl_len(), 0, "坏 phyRate={bad_rate} 不得入队");
        }
    }
}
