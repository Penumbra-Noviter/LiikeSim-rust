//! 无线通信信道子系统（批次 224 / ADR-30）：模式、独立随机流、事件时钟与单 RSU 上行 PHY 收包。
//!
//! **为什么是 `sim` 的后代模块**：与 [`super::vsl`] 同理——要读写仿真核私有状态
//! （`net` / `vehicles` / `time_step` / `dt`）并把接收到的 BSM 交付给 `VslControl` 的缓存；
//! 子模块可以不新开 `pub` 面。公开面只有 [`WirelessMode`]（给 `SimConfig` 的字段类型命名）。
//!
//! **默认路径零影响**：`WirelessMode::Ideal` 是默认；`emit_bsms` 的 Ideal 路径保持原实现
//! （圆内判定、`receive_time == generation_time`、生成序自增 `sequence`）逐字节不变（G1 兜底）。
//! `Phy` 模式只在 `LS_WIRELESS_MODE=phy` 时进入，按 Java 源码事实做单 RSU 上行收包判决：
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
//!
//! **独立随机流**：`WirelessControl.rng` 只由 `LS_WIRELESS_SEED` 初始化（默认
//! [`DEFAULT_WIRELESS_SEED`]，与 `DEFAULT_SIM_SEED`/`OBSTACLE_RNG_SEED` 均不同），不消费
//! `self.rng`；因此改无线参数/种子不移动车流随机流，改车流种子不重塑信道抽样。与 Java
//! `ThreadLocalRandom`（不可控种子）只要求分布同构，不逐值对齐。
//!
//! **事件时钟（M1）**：`submit_uplink_bsm` 只把到达事件压入 `pending`；每个交通步末尾由
//! `flush_wireless` 调用 [`WirelessControl::drain_due`] 推进到 `current_time + dt`，严格 `<`
//! 边界（同 `CommClock.runUntil`：`CommClock.java:24-31`）；同刻按 `(receive_time, 提交序)`
//! 排序，确定性不受 HashMap 迭代序影响。发送车退出不撤回已在途事件（事件只检查接收方，
//! 同 `PhyLayer.java:216-222` 只对 receiver 做 `isAlive`）；发送前已移除的车自然不产生事件。

use std::collections::HashMap;

use super::{Bsm, Simulator};
use crate::network::RadioConfig;

/// 无线信道默认随机种子：与 `DEFAULT_SIM_SEED`（车辆动力学）和 `OBSTACLE_RNG_SEED` 可辨识地不同。
pub const DEFAULT_WIRELESS_SEED: u64 = 0x57A7_1C0F_F00D_2026;

/// 光速（m/s，Java 源码同值 `2.99792458E8`）。
const SPEED_OF_LIGHT_MPS: f64 = 2.997_924_58e8;
/// `PhyLayer.send` 构造 `Signal` 的载频实参（`PhyLayer.java:144` 的 `2400000000L`）。
const CARRIER_FREQUENCY_HZ: f64 = 2.4e9;
/// `pathloss.d0` / `pathloss.n`（JAR `config.properties`）。
const PATH_LOSS_D0: f64 = 1.0;
const PATH_LOSS_EXPONENT: f64 = 3.0;
/// `ShadowingModel.sigma`。
const SHADOWING_SIGMA_DB: f64 = 4.0;
/// `Nakagami.m` / `Nakagami.omega`。
const NAKAGAMI_M: f64 = 2.0;
const NAKAGAMI_OMEGA: f64 = 1.0;
/// `phy.DopplerNoiseSlope` / `phy.DopplerNoiseScale` / `phy.DopplerNoiseMaxFactor`。
const DOPPLER_NOISE_SLOPE: f64 = 2.0;
const DOPPLER_NOISE_SCALE: f64 = 0.02;
const DOPPLER_NOISE_MAX_FACTOR: f64 = 100.0;
/// BSM 帧 bit 数：`MacLayer.estimateSize` = `(20 + payloadBytes) * 8`，
/// `payloadBytes = 214`（`BSMMessage.java:100-102` 的 `40 + 54 + 120`）。
const BSM_FRAME_BITS: f64 = (20.0 + 214.0) * 8.0;

/// 无线通信模型模式（`LS_WIRELESS_MODE`）。
///
/// 目前只实现 `Ideal`（默认 = 现行行为）与 `Phy`（单 RSU 上行 PHY 收包判决，M2a）。
/// 调研报告的 `statistical` / `full` 名称**未实现**；未知值按 `ideal` 处理（与数值开关
/// 坏输入回落默认同口径），`wireless_probe` 会打印生效模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WirelessMode {
    /// 现行行为：圆内直接收下、`receive_time == generation_time`、生成序编号。
    Ideal,
    /// 单 RSU 上行 PHY 模型：传播/阴影/Nakagami/灵敏度/SIR + 到达事件时钟。
    Phy,
}

impl WirelessMode {
    /// 解析环境变量值：`phy`（忽略大小写/首尾空白）→ `Phy`，其余（含 `None`）→ `Ideal`。
    pub fn parse(raw: Option<&str>) -> Self {
        match raw {
            Some(s) if s.trim().eq_ignore_ascii_case("phy") => Self::Phy,
            _ => Self::Ideal,
        }
    }

    /// 规范名（探针/诊断打印用）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ideal => "ideal",
            Self::Phy => "phy",
        }
    }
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

/// 阴影缓存条目（单 RSU 上行的 `ShadowingModel.ShadowingCacheEntry`）。
struct ShadowEntry {
    sx: f64,
    sy: f64,
    rx: f64,
    ry: f64,
    shadow_db: f64,
}

/// 无线通信子系统状态（`Simulator` 持有；`reset()` 重建 ⇒ 自动复位）。
pub(super) struct WirelessControl {
    mode: WirelessMode,
    /// 独立信道随机流（只被阴影/Nakagami 消费；不读 `Simulator.rng`）。
    rng: u64,
    pending: Vec<PendingBsm>,
    next_order: u64,
    shadow_cache: HashMap<String, ShadowEntry>,
}

impl WirelessControl {
    pub(super) fn new(mode: WirelessMode, seed: u64) -> Self {
        Self {
            mode,
            rng: seed,
            pending: Vec::new(),
            next_order: 0,
            shadow_cache: HashMap::new(),
        }
    }

    /// 当前模式。
    pub(super) fn mode(&self) -> WirelessMode {
        self.mode
    }

    /// 是否处于 PHY 模式（步内热路径上的唯一开关判定）。
    pub(super) fn is_phy(&self) -> bool {
        self.mode == WirelessMode::Phy
    }

    /// 单位均匀数 `(0, 1]`：`1 - lcg`，避免 `ln(0)`（与 Java `nextDouble ∈ [0,1)` 的端点差异
    /// 只影响概率为 2^-31 的零点，使抽样恒有限）。
    fn unit(&mut self) -> f64 {
        1.0 - super::lcg(&mut self.rng)
    }

    /// 标准正态（Box-Muller；每次消费 2 个均匀数，不缓存备用值 ⇒ 流长固定）。
    /// 与 Java `ThreadLocalRandom.nextGaussian` 同分布，不逐值对齐（Java 种子不可控）。
    fn gaussian(&mut self) -> f64 {
        let u1 = self.unit();
        let u2 = super::lcg(&mut self.rng);
        (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
    }

    /// `Gamma(shape, scale)` 抽样（照 `NakagamiModel.java:41-72` 的 `sampleGamma` 算法）。
    fn sample_gamma(&mut self, shape: f64, scale: f64) -> f64 {
        if shape < 1.0 {
            let c = 1.0 / shape;
            let d = (1.0 - shape) * shape.powf(shape / (1.0 - shape));
            loop {
                let u = self.unit();
                let v = self.unit();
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
            let x = self.gaussian();
            let mut v = 1.0 + c * x;
            if v <= 0.0 {
                continue;
            }
            v = v * v * v;
            let u = self.unit();
            if u < 1.0 - 0.0331 * (x * x) * (x * x) {
                return scale * d * v;
            }
            if u.ln() < 0.5 * x * x + d * (1.0 - v + v.ln()) {
                return scale * d * v;
            }
        }
    }

    /// 阴影 dB：命中并位置相同（`1e-6` 容差，同 `ShadowingModel.java:64-70`）⇒ 复用；
    /// 否则抽 `N(0, 4)` 并写缓存。位置键取发送车自身坐标 + RSU 坐标（单 RSU 上行特化）。
    fn shadow_db(&mut self, vehicle_id: &str, pos: (f64, f64), rsu: (f64, f64)) -> f64 {
        let (sx, sy) = pos;
        let (rx, ry) = rsu;
        if let Some(entry) = self.shadow_cache.get(vehicle_id) {
            if close_enough(entry.sx, sx)
                && close_enough(entry.sy, sy)
                && close_enough(entry.rx, rx)
                && close_enough(entry.ry, ry)
            {
                return entry.shadow_db;
            }
        }
        let shadow_db = self.gaussian() * SHADOWING_SIGMA_DB;
        self.shadow_cache.insert(
            vehicle_id.to_string(),
            ShadowEntry { sx, sy, rx, ry, shadow_db },
        );
        shadow_db
    }

    /// 提交一条上行 BSM：计算传播与收包判决，接受则把到达事件排入时钟。
    ///
    /// 消费顺序（固定、可复现）：路径损耗（确定性）→ 阴影（缓存未命中才抽）→ Nakagami（每次抽）。
    /// 判决与 Java 同序：`rx < sensitivity` 丢弃；`!(SIR >= minSIR)` 丢弃（NaN 按拒绝，同 `>=` 语义）。
    ///
    /// **求值时刻的已登记偏离（ADR-30 代价与边界）**：Java 在 `receiveStartTime` 求 `rxPower`/阴影、
    /// 在 `onRxEnd` 用活态速度求 Doppler；本实现统一在**生成时刻**用 BSM 快照求值以避免把事件与
    /// 可变车辆状态耦合。单步内位移 ≤3 m、时延 ≤0.31 ms，故漂移远小于阴影(σ=4 dB)/Nakagami 起伏，
    /// M2a 对拍只按分箱/分布比较、不逐包比较。
    pub(super) fn submit_uplink_bsm(
        &mut self,
        mut bsm: Bsm,
        sender: &RadioConfig,
        receiver: &RadioConfig,
        rsu: (f64, f64),
    ) {
        let d = (bsm.x - rsu.0).hypot(bsm.y - rsu.1);
        let path_loss = path_loss_db(d, CARRIER_FREQUENCY_HZ, PATH_LOSS_D0, PATH_LOSS_EXPONENT);
        let shadow = self.shadow_db(&bsm.vehicle_id, (bsm.x, bsm.y), rsu);
        let gain = self.sample_gamma(NAKAGAMI_M, NAKAGAMI_OMEGA / NAKAGAMI_M);
        let fading_db = 10.0 * gain.log10();
        let rx_power = sender.tx_power_dbm - path_loss + shadow + fading_db;
        if rx_power < receiver.sensitivity_dbm {
            return;
        }
        let radial = radial_speed_mps(&bsm, rsu);
        let interference_mw = 10f64.powf(receiver.noise_floor_dbm / 10.0)
            + doppler_noise_mw(
                radial,
                CARRIER_FREQUENCY_HZ,
                receiver.noise_floor_dbm,
            );
        let interference_dbm = 10.0 * interference_mw.log10();
        let sir_db = rx_power - interference_dbm;
        if !(sir_db >= receiver.min_sir_db) {
            return;
        }
        // 坏 phyRate（直接构造绕过 XML 过滤）：非有限或非正 ⇒ 发送时延变 +∞/负值/NaN，
        // 到达时刻永不交付/时间倒流/NaN；一律丢弃（评审 F1）。
        if !(sender.phy_rate_bps.is_finite() && sender.phy_rate_bps > 0.0) {
            return;
        }
        let tx_delay = BSM_FRAME_BITS / sender.phy_rate_bps;
        let arrive = bsm.generation_time + d / SPEED_OF_LIGHT_MPS + tx_delay;
        if !arrive.is_finite() {
            return;
        }
        bsm.receive_time = arrive;
        let order = self.next_order;
        self.next_order += 1;
        self.pending.push(PendingBsm { arrive, order, bsm });
    }

    /// 弹出全部 `arrive < end_time` 的事件（严格 `<`，同 `CommClock.runUntil`），按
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
        self.pending.drain(..due).map(|p| p.bsm).collect()
    }

    #[cfg(test)]
    fn pending_len(&self) -> usize {
        self.pending.len()
    }
}

impl Simulator {
    /// 当前生效的无线通信模式（`LS_WIRELESS_MODE` 解析结果；探针/诊断打印用）。
    pub fn wireless_mode(&self) -> WirelessMode {
        self.wireless.mode()
    }

    /// 步末推进无线事件时钟：只处理 `arrive < current_time + dt` 的到达事件，
    /// 按到达序交给 `VslControl` 入账（`sequence` 在交付时分配）。
    ///
    /// 接收方存活守卫：RSU 停用（`net.rsu` 缺失或 `enabled == false`）时到达事件照常出队但丢弃
    /// （同 Java `PhyLayer` 的 `receiver::isAlive` 守卫：`NodeRSU.isAlive` 含 `status`）。
    pub(super) fn flush_wireless(&mut self) {
        if !self.wireless.is_phy() {
            return;
        }
        let deadline = self.current_time() + self.dt;
        let due = self.wireless.drain_due(deadline);
        if due.is_empty() {
            return;
        }
        if !matches!(&self.net.rsu, Some(r) if r.enabled) {
            return;
        }
        for bsm in due {
            self.deliver_bsm(bsm);
        }
    }
}

/// 位置比较容差（`ShadowingModel.closeEnough`：`abs(a-b) < 1e-6`）。
fn close_enough(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-6
}

/// 路径损耗（dB）：`PL_d0 + 10n·log10(d/d0)`；`d == 0` 时 `log10(0) = -inf`（与 Java 同：
/// 功率 `+inf` 过门限；不 panic、不伪造有限值）。
fn path_loss_db(d: f64, freq_hz: f64, d0: f64, n: f64) -> f64 {
    let pl_d0 = 20.0 * d0.log10() + 20.0 * freq_hz.log10() - 147.55;
    pl_d0 + 10.0 * n * (d / d0).log10()
}

/// 接收方（RSU）相对发送车的径向速度（m/s，带符号）。
///
/// 照 `Node.relativeSpeedTo`（`Node.java:21-32`）在 `this = 接收方(RSU)`、`object = 发送车` 的
/// 展开：`dir = (receiver − sender)/d`、`relV = v_receiver − v_sender = −v_sender`（RSU 静止），
/// 点积 = `v_sender · (sender − receiver)/d`；`d < 1e-6` 返回 0。发送车速度向量取 BSM 的 `(vx, vy)`。
/// 正号 = 远离 RSU，负号 = 驶向 RSU。
fn radial_speed_mps(bsm: &Bsm, rsu: (f64, f64)) -> f64 {
    let d = (bsm.x - rsu.0).hypot(bsm.y - rsu.1);
    if d < 1.0e-6 {
        return 0.0;
    }
    (bsm.vx * (bsm.x - rsu.0) + bsm.vy * (bsm.y - rsu.1)) / d
}

/// Doppler 噪声（mW）；照 `PhyLayer.estimateDopplerNoisePower`（`PhyLayer.java:98-113`）：
/// `|v_radial| < 1e-9 ⇒ 0`；`noise_dB = 2·log10(1 + 0.02·2·dopplerHz)`；上限 `noiseFloor_mW×100`。
fn doppler_noise_mw(radial_speed: f64, freq_hz: f64, noise_floor_dbm: f64) -> f64 {
    if radial_speed.abs() < 1.0e-9 {
        return 0.0;
    }
    let doppler_hz = (radial_speed.abs() / SPEED_OF_LIGHT_MPS) * freq_hz;
    let spread = 2.0 * doppler_hz;
    let noise_db = DOPPLER_NOISE_SLOPE * (1.0 + DOPPLER_NOISE_SCALE * spread).log10();
    let noise_mw = 10f64.powf(noise_db / 10.0);
    let floor_mw = 10f64.powf(noise_floor_dbm / 10.0);
    noise_mw.min(floor_mw * DOPPLER_NOISE_MAX_FACTOR)
}

