//! RSU / VSL / BSM 子系统（仿真核 `sim` 的**后代模块**）：RSU 目标限速的提交与广播记账、
//! VSL 控制区的推导、车型共享限速表的「进区 apply / 出区 clear」开关、
//! BSM 的产生 / 游标读取 / 缓存淘汰。
//!
//! **为什么是子模块 + 子结构**：12 个状态字段原本平铺在仿真核字段表里，其中「共享车型限速表」
//! 被物理链高频读取（[`Simulator::lane_speed_cap`]），却与 VSL 广播状态、BSM 缓冲区挤在一起；
//! 协议层为读几个字段只能伸手改仿真核字段。现在字段收进 [`VslControl`]，仿真核持有
//! `pub(crate) vsl: VslControl`，外部模块一律经 `pub(crate)` 访问器或方法读写。
//!
//! 选子模块而非平铺 `pub mod`：仿真核 `Simulator` 的其余状态字段是私有的，外部模块读不到；
//! 但子模块是 `sim` 的**后代模块**，可直接访问父模块私有字段（`net` / `lanes` / `vehicles` /
//! `whole_second_tick` / `dt` / `current_time()` 均经父模块私有可见性访问）。
//! 因此本文件的方法**调用点一个都没改名**，改动面最小（方法数
//! **以本文件 `impl Simulator` 为准**，不在此写死）。
//!
//! **归属与等价**：内容由本文件持有（原在 `src/sim.rs`），行为等价 ——
//! 没有改任何算术表达式、项序、调用次序、阈值，也没有改注释里的数字与口径。
//! 判据不是人工比对，而是 `traj_diag` 默认路径的 G1 逐字节相同（`tools/gate.py` 的 `g1` 段）。
//! 与 `src/sim.rs` 相比的**唯一**非文本差异是字段访问路径：`self.<字段>` → `self.vsl.<字段>`。
//!
//! **可见性**：`VslControl` 的字段是 `pub(super)`（只有父模块 `sim` 及其后代 —— 即仿真核本体与
//! 它的 `mod tests` —— 读得到）；协议层（`legacy_api` / `server`）读不到字段，只能走
//! [`Simulator::rsu_status`] / [`Simulator::bsms_after`] / [`Simulator::has_vsl_zone`] 等方法，
//! 或本文件末尾的两条 `pub(crate)` 访问器。唯一新增的公开名字是 [`RsuStatus`]（
//! `rsu_status` 返回类型，见下），字段面仍全部是 `pub(super)`。
//!
//! **状态自持**：`VslControl` 状态的**构造**（[`VslControl::default`]）
//! 与 BSM 的**读面**（[`Simulator::last_bsm_sequence`] / [`Simulator::first_available_bsm_sequence`]，
//! 与写面 `emit_bsms` / `trim_bsms` 相邻）都已内聚在本文件；`src/sim.rs` 只剩「持有 `pub(crate) vsl`
//! 字段 + `new_with_config` 里 `VslControl::default()` + 调 `build_vsl_zone()` 重建派生字段」。
//! 新增字段时，编译器会在 `Default` 的结构体字面量处点名；`Simulator::reset()` 为重建式
//! （`*self = Self::new_with_config(..)`）⇒ 自动复用同一默认值，新字段自动纳入复位，
//! 不再靠人肉记得清（派生 4 字段仍由 `build_vsl_zone()` 重建）。

use std::collections::{HashMap, VecDeque};

use super::wireless::PendingVsl;
use super::{Bsm, Simulator, VehicleParams};
use crate::network::Network;

/// PHY 模式下逐车 VSL 接收状态（原版 `OBUAppLayer.currentVslLimit / activeVslSource`）。
///
/// 单 RSU 下 `active_vsl_source` 在状态存在时恒 true（与 Java 字段对齐；多 RSU 未建模）。
/// 与 Ideal 的 `vsl_latched` **分开维护**：Ideal 用「整秒 apply / 每步 clear」的区近似；
/// PHY 只在真正收到下行消息时更新 `current_vsl_limit_kmh`，10 Hz 步首按当前区位置清出
/// （`OBUAppLayer.checkAndClearExpiredVsl:62-73`）。单 RSU 下 `active_vsl_source` 等价于
/// 「activeVslSource == RSU」。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct PhyVslState {
    pub(super) current_vsl_limit_kmh: Option<f64>,
    pub(super) active_vsl_source: bool,
}

/// RSU / VSL / BSM 三个互锁子系统的状态（仿真核经 `pub(crate) vsl` 持有）。
///
/// 字段可见性一律 `pub(super)`：仿真核本体与 `sim::tests` 直接读，协议层读不到。
pub(crate) struct VslControl {
    /// VSL 目标限速（km/h）。`None` = 从未提交；`Some(0.0)` 是**合法目标**
    /// （原版 `RSUAppLayer.java:104-112` 允许 0，`setTargetSpeedLimitKmh` 只拒负数/非有限）。
    pub(super) rsu_speed_limit_kmh: Option<f64>,
    /// 是否已至少广播过一次（原版 `lastBroadcastSpeedLimitKmh != null`）。
    pub(super) rsu_has_broadcast: bool,
    /// 上一次广播的限速值（原版 `lastBroadcastSpeedLimitKmh`，`updateAndBroadcastVsl:128` 写）。
    pub(super) rsu_last_broadcast_kmh: Option<f64>,
    /// 上一次广播的仿真时刻。
    pub(super) last_broadcast_time: f64,
    /// RSU 收到的 BSM 缓存（10 Hz 每步一条，超出 [`BSM_CAP`] 淘汰最旧）。
    ///
    /// `VecDeque` 而非 `Vec`：缓存稳定在 10 万条时每步淘汰 `drop` 条，`Vec::drain(..drop)`
    /// 要搬移剩余 ~10 万条（实测占 `traj_diag` 总耗时约 74%），`VecDeque::drain` 是 O(drop)。
    pub(super) bsms: VecDeque<Bsm>,
    /// 已发出的最后一条 BSM 序号（原版 `lastSequence`）。
    pub(super) next_bsm_seq: u64,
    /// 仍可读取的最早 BSM 序号（更早的已被缓存淘汰，对应原版 truncated 语义）
    pub(super) bsm_first_seq: u64,
    /// VSL 控制区：含加速车道的路段
    pub(super) vsl_zone_edges: Vec<i32>,
    /// VSL 控制区：上游路段及其「末尾多少米算区内」
    pub(super) vsl_upstream: Vec<(i32, f64)>,
    /// 按车型共享的速度上限（对应 VehicleType.maxSpeed，VSL 的写入目标）
    pub(super) type_max_speed: HashMap<i32, f64>,
    /// 车型的原始上限（XML maxSpeed，clear 时恢复）
    pub(super) type_base_max_speed: HashMap<i32, f64>,
    /// 每辆车是否已 latch 住 VSL 限速（Ideal 的「进区 apply / 出区 clear」共享开关）。
    pub(super) vsl_latched: HashMap<String, bool>,
    /// PHY 模式逐车 OBU VSL 接收状态（与 `vsl_latched` 分开；Ideal 下恒空）。
    pub(super) phy_vsl: HashMap<String, PhyVslState>,
    /// 研究专用逐车 VSL 请求（km/h）。只由 typed seam 写入，默认为空。
    pub(super) research_vehicle_vsl_targets: HashMap<String, f64>,
    /// 研究专用逐车 VSL 当前生效值（m/s）。只在 Ideal 模式、控制区内生效。
    pub(super) research_vehicle_vsl_active: HashMap<String, f64>,
    /// ADR-43 开发对照只跳过出区时的车型表恢复，逐车 latch 照常清除。
    sticky_shared_vsl: bool,
    /// ADR-43 对照：共享车型上限只在控制区内被读取，区外车辆回退车型基础上限。
    research_zone_bounded_shared_vsl: bool,
}

/// 构造默认状态：**唯一的构造入口** —— `Simulator::new_with_config` 走 `Default::default()`，
/// 本文件之外不再有 `VslControl` 构造字面量。新增字段时只需改这里。
///
/// 取值**逐项**等于 `src/sim.rs` 原有的构造字面量，
/// 每个字段的语义锚点见 [`VslControl`] 的字段注释。特别注意两处**非零**默认：
/// `bsm_first_seq = 1`（空缓存时仍可读取的最早序号 = `lastSequence + 1`）、
/// `last_broadcast_time = 0.0`（未广播过 ⇒ 时刻未推进）。
impl Default for VslControl {
    fn default() -> Self {
        Self {
            rsu_speed_limit_kmh: None,
            rsu_has_broadcast: false,
            rsu_last_broadcast_kmh: None,
            last_broadcast_time: 0.0,
            bsms: VecDeque::new(),
            next_bsm_seq: 0,
            bsm_first_seq: 1,
            vsl_zone_edges: Vec::new(),
            vsl_upstream: Vec::new(),
            type_max_speed: HashMap::new(),
            type_base_max_speed: HashMap::new(),
            vsl_latched: HashMap::new(),
            phy_vsl: HashMap::new(),
            research_vehicle_vsl_targets: HashMap::new(),
            research_vehicle_vsl_active: HashMap::new(),
            sticky_shared_vsl: false,
            research_zone_bounded_shared_vsl: false,
        }
    }
}

impl VslControl {
    /// 派生 VSL 控制区是否存在（全库唯一判据的派生读面；`build_vsl_zone` 写入
    /// `vsl_zone_edges`，`vsl_upstream` 仅在 `to_edge ∈ zone_edges` 时产生 ⇒ 只看前者）。
    pub(super) fn has_zone(&self) -> bool {
        !self.vsl_zone_edges.is_empty()
    }

    /// 记录一次 RSU 广播（`updateAndBroadcastVsl:122-131` 的唯一记账入口）。
    pub(super) fn record_broadcast(&mut self, time: f64, kmh: f64) {
        self.rsu_has_broadcast = true;
        self.rsu_last_broadcast_kmh = Some(kmh);
        self.last_broadcast_time = time;
    }

    /// 该车 OBU 是否持有限速（`phy_vsl` 的只读语义入口）。
    pub(super) fn has_phy_vsl_limit(&self, vehicle_id: &str) -> bool {
        self.phy_vsl
            .get(vehicle_id)
            .is_some_and(|s| s.current_vsl_limit_kmh.is_some())
    }

    /// 只保留满足 `keep` 的逐车 `phy_vsl` 状态（M2/M3 共用的清理入口）。
    pub(super) fn retain_phy_vsl(&mut self, keep: impl Fn(&str) -> bool) {
        self.phy_vsl.retain(|id, _| keep(id));
    }
}

/// RSU 目标限速与广播记账的**读面快照**（[`Simulator::rsu_status`] 的返回值）。
///
/// **为什么是具名结构体而不是 5 元组**：元组的第 0 位 `has_target` 与第 2 位
/// `has_broadcast` **都是 `bool`**，位置解构写反时类型检查照样通过 ⇒ 协议层的
/// `hasBroadcast` 会被静默错标。具名字段让编译器不再对这种交换保持沉默。
///
/// 源码锚点：目标限速见 `RSUAppLayer.java:104-112`（只写 `targetSpeedLimitKmh`）；
/// 广播记账见 `updateAndBroadcastVsl:122-131`（`:128` 写 `lastBroadcastSpeedLimitKmh`）。
pub struct RsuStatus {
    /// 是否已提交目标限速（原版 `targetSpeedLimitKmh != null`，`RSUAppLayer.java:104-112`）。
    ///
    /// 用 `Option::is_some` 判定 —— `0 km/h` 是**合法目标**，不能拿 `> 0.0` 当「未提交」。
    pub has_target: bool,
    /// 目标限速（km/h）；未提交时取 `0.0`（原版 `targetSpeedLimitKmh`，`RSUAppLayer.java:104-112`）。
    pub target_kmh: f64,
    /// 是否已至少广播过一次（原版 `lastBroadcastSpeedLimitKmh != null`，
    /// `updateAndBroadcastVsl:122-131`）。
    pub has_broadcast: bool,
    /// 上一次广播的限速值（km/h）；未广播过时取 `0.0`（原版 `lastBroadcastSpeedLimitKmh`，
    /// `updateAndBroadcastVsl:128`）。
    pub last_broadcast_kmh: f64,
    /// 上一次广播的仿真时刻（s）；未广播过时取 `0.0`（原版 `lastBroadcastTimeSeconds`，
    /// `updateAndBroadcastVsl:122-131`）。
    pub last_broadcast_time: f64,
}

/// BSM 缓存上限（原版 RSU 缓存 100000 条，docs/06）
const BSM_CAP: usize = 100_000;

/// VSL 控制区路段表（原版：带**加速车道**的路段整幅受控），按 `edge` 升序去重。
///
/// **全库唯一判据**：`build_vsl_zone`（运行期派生）与只读投影
/// （`sim::view::StaticView.rsu.has_vsl_zone`）都调本函数，判据只在这里维护一处 ——
/// 否则「投影说这个网没有 VSL 区、内核说车辆正在受控」这类分叉无从发现。
///
/// 返回 `Vec<i32>` 而非借用切片：调用方一个要存进状态、一个要直接比空，owned 更省事
/// （路网路段数是个位到百位量级，不是热路径）。
pub(crate) fn vsl_zone_edges(net: &Network) -> Vec<i32> {
    let mut zone_edges: Vec<i32> = Vec::new();
    for road in net.roads.values() {
        if road.lanes.iter().any(|l| l.acceleration) {
            zone_edges.push(road.edge);
        }
    }
    zone_edges.sort_unstable();
    zone_edges
}

/// 是否有 VSL 控制区 —— 判据唯一 owner（内核 `Simulator::has_vsl_zone` 与只读投影
/// `sim::view::rsu_view` 共用）。
///
/// 判据 = 存在带加速车道的路段（[`vsl_zone_edges`] 非空）。`build_vsl_zone` 只在
/// `to_edge ∈ zone_edges` 且 `from_edge > 0` 的 connector 上写 `vsl_upstream`
/// ⇒ `vsl_upstream` 非空 ⇒ `zone_edges` 非空，故内核旧判据里的
/// `|| !vsl_upstream.is_empty()` 恒冗余、已删（不再读 `self.vsl` 派生缓存）。
pub(crate) fn has_vsl_zone(net: &Network) -> bool {
    !vsl_zone_edges(net).is_empty()
}

/// `setRsuSpeedLimit` 的族内失败前缀（`legacy_api` 的失败串与 GUI 适配器共用同一份文本）。
pub const RSU_SET_SPEED_FAIL_PREFIX: &str = "设置RSU目标限速失败：";

/// `setRsuSpeedLimit` 的协议成功串（唯一文本 owner；协议适配器渲染它，工具不解析它）。
pub const RSU_SET_SPEED_OK: &str = "设置RSU目标限速成功";

/// 提交 RSU 目标限速失败的结构化原因（顺序与协议规则同源）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RsuSetSpeedLimitError {
    /// 参数缺失、非有限或负数。
    InvalidLimit,
    /// RSU 不存在或未启用。
    RsuUnavailable { rsu_id: String },
    /// RSU 所在路网没有 VSL 控制区。
    NoVslZone { rsu_id: String },
}

/// 研究专用逐车 VSL seam 的结构化错误。
///
/// 该接口不接入既有 socket 协议，也不读取环境变量。它只接受 Rust `ideal` 模式，
/// 供开发样本和获批后的预注册驱动使用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResearchVehicleVslError {
    /// 限速值不是有限非负数。
    InvalidLimit,
    /// 目标车辆不存在。清除请求（`None`）对已不存在的车辆保持幂等。
    VehicleUnavailable { vehicle_id: String },
    /// 路网没有 VSL 控制区。
    NoVslZone,
    /// 研究接口只允许在 Rust `ideal` 模式使用。
    UnsupportedWirelessMode { mode: super::WirelessMode },
}

impl RsuSetSpeedLimitError {
    /// 协议失败串中前缀之后的原因文本。
    pub fn reason(&self) -> String {
        match self {
            Self::InvalidLimit => "speedLimitKmh must be finite and non-negative".to_string(),
            Self::RsuUnavailable { rsu_id } => {
                format!("RSU does not exist or is inactive: {rsu_id}")
            }
            Self::NoVslZone { rsu_id } => {
                format!("RSU has no VSL control zone: {rsu_id}")
            }
        }
    }

    /// 协议完整失败串（含族前缀）；供协议 adapter 与独立工具统一渲染。
    pub fn render(&self) -> String {
        format!("{RSU_SET_SPEED_FAIL_PREFIX}{}", self.reason())
    }
}

/// `setRsuSpeedLimit` 的**结构化**校验 + 提交 seam。
///
/// 校验顺序固定：参数缺失 / 非有限 / 负数 → RSU 存在且启用 → 有 VSL 控制区 → 提交目标。
/// 调用方按 `Ok(())` / `Err(reason)` 判断，不再解析显示串。
pub fn try_rsu_set_speed_limit(
    sim: &mut Simulator,
    rsu_id: &str,
    kmh: Option<f64>,
) -> Result<(), RsuSetSpeedLimitError> {
    let Some(kmh) = kmh else {
        return Err(RsuSetSpeedLimitError::InvalidLimit);
    };
    if !kmh.is_finite() || kmh < 0.0 {
        return Err(RsuSetSpeedLimitError::InvalidLimit);
    }
    if !sim.protocol_rsu_active(rsu_id) {
        return Err(RsuSetSpeedLimitError::RsuUnavailable { rsu_id: rsu_id.to_string() });
    }
    if !sim.has_vsl_zone() {
        return Err(RsuSetSpeedLimitError::NoVslZone { rsu_id: rsu_id.to_string() });
    }
    sim.set_rsu_speed_limit(kmh);
    Ok(())
}

/// `setRsuSpeedLimit` 的协议文本 adapter：校验与文案仍只在上面的 seam。
pub fn rsu_set_speed_limit(sim: &mut Simulator, rsu_id: &str, kmh: Option<f64>) -> String {
    match try_rsu_set_speed_limit(sim, rsu_id, kmh) {
        Ok(()) => RSU_SET_SPEED_OK.to_string(),
        Err(error) => error.render(),
    }
}

/// 单车的只读 VSL 诊断快照（不改变任何仿真状态）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VslVehicleState {
    /// 是否位于 VSL 控制区（与内核 `in_vsl_zone` 同一判据）。
    pub in_control_zone: bool,
    /// 当前是否持有限速（诊断按模式读表：Ideal 读 apply/clear latch；Phy/PhyMac 读
    /// `phy_vsl` 已收到并保持的下行限速值）。不证明 RSU 缓存里有 BSM 证据，也不区分交付与生效。
    pub latched: bool,
    /// 是否处于路段相位（`pos >= 0`）。
    pub on_road_phase: bool,
    /// 同 `(edge, lane, pos, id)` 顺序的最近前车间距（米）；无前车为 `None`。
    pub leader_gap_m: Option<f64>,
}

impl Simulator {
    /// 推导 VSL 控制区（原版：加速车道所在路段整幅 + 上游 100 m 延伸）。
    pub(super) fn build_vsl_zone(&mut self) {
        let zone_edges = vsl_zone_edges(&self.net);
        let mut upstream: Vec<(i32, f64)> = Vec::new();
        for from in self.net.connectors.iter() {
            if zone_edges.contains(&from.to_edge) && from.from_edge > 0 {
                let len = self.net.roads.get(&from.from_edge).map(|r| r.length).unwrap_or(0.0);
                let tail = 100.0_f64.min(len);
                if !upstream.iter().any(|&(e, _)| e == from.from_edge) {
                    upstream.push((from.from_edge, tail));
                }
            }
        }
        upstream.sort_by_key(|&(e, _)| e);
        self.vsl.vsl_zone_edges = zone_edges;
        self.vsl.vsl_upstream = upstream;
        self.vsl.type_max_speed.clear();
        self.vsl.type_base_max_speed.clear();
        for inp in &self.net.car_inputs {
            for t in &inp.vehicle_types {
                self.vsl.type_max_speed.insert(t.id, t.max_speed);
                self.vsl.type_base_max_speed.insert(t.id, t.max_speed);
            }
        }
    }

    /// 车道限速上限（`CalculateSpeed`：目标速度 = min(车道限速, 车型 maxSpeed)）。
    ///
    /// **限速的读取面**：车道限速是**可变**的，必须走覆盖层
    /// [`LaneOverlay::speed_limit`]，XML 的 `lane.speed` 只作默认值。
    ///
    /// 源码依据：`CalculateSpeed.java:79`
    /// `double speedLimit = currentLane.getLane().getSpeed().floatValue();`
    /// 读的是**可变字段**（`entity/Lane.java:27 private Float speed`），
    /// 而协议侧 `ChangeEdgeState.java:31` 的 `lane.getLane().setSpeed(maxSpeed)`
    /// 写的正是同一字段 ⇒ 原版「写」与「动力学读」同源。
    ///
    /// **修前缺陷**：本函数曾只读 `net.roads[..].lanes[..].speed`（XML 静态值），
    /// 从不查覆盖层 ⇒ `setLaneSpeedLimit` 写进去的值对车辆速度**零影响**
    /// （M3 期末实测：写 `2.0` 后 180 个速度样本均值逐位不变、180/180 超限）。
    ///
    /// **默认路径零成本**：`LaneOverlay::speed_limit` 自带 `is_empty()` 快路径
    /// （`lane_state.rs:82-84`），空表直接返回 `default` ⇒ 不做 map 查找。
    /// 这是 G1 逐字节不变的前提。
    ///
    /// **VSL 语义（实测 + 源码核实）**：限速写的是**按车型共享**的
    /// `VehicleType.maxSpeed`（`VehicleInterface.changeVehicleSpeedLimit`），只有
    /// `freeSpeed` 的 `min(车道限速, maxSpeed)` 用到它；跟驰分支的上限走
    /// `maxSpeedCopy`（构造时定值，VSL 不改）。且写入是「进区 apply / 出区 clear」的
    /// 共享开关，多车来回切 → 原版实测 40 km/h 限速下区内仍有 80% 样本超过 11.1 m/s。
    ///
    /// **M1：删掉末尾的 `.min(params.max_speed)`**（共识 §4.2）。原版
    /// `setSingleVehicleMaxSpeed` 写的就是这个共享值且**允许调高**，多一道
    /// `min(XML 常量)` 会让「调高限速」失效。默认构建下 `type_cap` 与
    /// `params.max_speed` 同源（都来自 XML 的 `maxSpeed`）⇒ 该 `.min` 是恒等，
    /// 删除由轨迹 hash（G1）+ 单测 `lane_speed_cap_follows_shared_type_cap` 双背书。
    pub(super) fn lane_speed_cap(&self, edge: i32, lane: i32, params: &VehicleParams) -> f64 {
        let type_cap = self.vsl.type_max_speed.get(&params.type_id).copied().unwrap_or(params.max_speed);
        self.lane_speed_cap_with_type_cap(edge, lane, type_cap)
    }

    fn lane_speed_cap_with_type_cap(&self, edge: i32, lane: i32, type_cap: f64) -> f64 {
        let default = self.net.roads.get(&edge)
            .and_then(|r| r.lane(lane))
            .map(|l| l.speed)
            .unwrap_or(30.0);
        // 覆盖层优先，XML 仅作默认值
        let lane_speed = self.lanes.speed_limit(edge, lane, default);
        lane_speed.min(type_cap)
    }

    /// 车辆当前位置的有效上限。默认路径直接走 [`Self::lane_speed_cap`]；
    /// 研究用控制区限定共享上限开启时，区外车辆回退到车型基础上限。
    pub(super) fn vehicle_lane_speed_cap(
        &self,
        edge: i32,
        pos: f64,
        lane: i32,
        params: &VehicleParams,
    ) -> f64 {
        if self.vsl.research_zone_bounded_shared_vsl && !self.in_vsl_zone(edge, pos) {
            let type_cap = self
                .vsl
                .type_base_max_speed
                .get(&params.type_id)
                .copied()
                .unwrap_or(params.max_speed);
            return self.lane_speed_cap_with_type_cap(edge, lane, type_cap);
        }
        self.lane_speed_cap(edge, lane, params)
    }

    /// 研究专用逐车 VSL 当前生效上限（m/s）。空表快路径保持默认速度链的额外查找为零。
    pub(super) fn research_vehicle_vsl_limit_ms(&self, id: &str) -> Option<f64> {
        if self.vsl.research_vehicle_vsl_active.is_empty() {
            return None;
        }
        self.vsl.research_vehicle_vsl_active.get(id).copied()
    }

    /// VSL 控制区：加速车道所在路段整幅 + 上游 100 m 延伸
    /// （`VehicleInterface.getMergeAreas` + `createUpstreamExtension(..., 100.0)`）。
    pub(super) fn in_vsl_zone(&self, edge: i32, pos: f64) -> bool {
        if self.vsl.vsl_zone_edges.contains(&edge) {
            return true;
        }
        if let Some(&(_, tail)) = self.vsl.vsl_upstream.iter().find(|&&(e, _)| e == edge) {
            let len = self.net.roads.get(&edge).map(|r| r.length).unwrap_or(0.0);
            return pos >= len - tail;
        }
        false
    }

    /// 复刻 VSL 的「进区 apply / 出区 clear」共享开关。
    ///
    /// 时序依据：RSU 每秒广播一次（`VSL.controlPeriodSeconds=1.0`，apply 只在收到广播时发生），
    /// 而 `OBUAppLayer.checkAndClearExpiredVsl` 挂在 10 Hz 的 BSM 定时器上（clear 机会是
    /// apply 的 10 倍）。这个不对称正是原版「限速只有约 20% 时间真正生效」的原因。
    pub(super) fn update_vsl_switch(&mut self) {
        if self.wireless.is_phy() || self.wireless_mac.is_active() {
            return; // PHY 走逐车收包/10 Hz 清出（见 `update_vsl_phy`）；PhyMac 走 M3 事件驱动
        }
        self.update_research_vehicle_vsl();
        // `None` = 从未提交目标（原版 `targetSpeedLimitKmh == null`）；`Some(0.0)` 是**合法目标**。
        let Some(target_kmh) = self.vsl.rsu_speed_limit_kmh else {
            return;
        };
        let limit_ms = target_kmh / 3.6;
        // 只借 keys 做字典序遍历，不每步克隆全部 id String；
        // 真正需要落表 `vsl_latched` 的 id 才在 insert 时克隆。
        let mut ids: Vec<&str> = self.vehicles.keys().map(String::as_str).collect();
        ids.sort_unstable();
        // clear：每步（10 Hz）检查已在区外的车
        let mut clears: Vec<i32> = Vec::new();
        for id in &ids {
            let Some(v) = self.vehicles.get(*id) else { continue };
            if self.vsl.vsl_latched.get(*id).copied().unwrap_or(false) && !self.in_vsl_zone(v.edge, v.pos) {
                if !self.vsl.sticky_shared_vsl {
                    clears.push(v.params.type_id);
                }
                self.vsl.vsl_latched.insert((*id).to_string(), false);
            }
        }
        for t in clears {
            if let Some(base) = self.vsl.type_base_max_speed.get(&t) {
                self.vsl.type_max_speed.insert(t, *base);
            }
        }
        // apply：整秒（1 Hz）检查刚进入区的车
        if !self.whole_second_tick {
            return;
        }
        let mut applies: Vec<i32> = Vec::new();
        for id in &ids {
            let Some(v) = self.vehicles.get(*id) else { continue };
            if !self.vsl.vsl_latched.get(*id).copied().unwrap_or(false) && self.in_vsl_zone(v.edge, v.pos) {
                applies.push(v.params.type_id);
                self.vsl.vsl_latched.insert((*id).to_string(), true);
            }
        }
        for t in applies {
            self.vsl.type_max_speed.insert(t, limit_ms);
        }
        // 广播记账：原版 `updateAndBroadcastVsl:122-131` **只在 1 s 广播相位**
        // 写 `lastBroadcastSpeedLimitKmh/lastBroadcastTimeSeconds`；提交本身不置位
        // ⇒ 训练侧「RSU 已广播本次限速 / 广播时间已推进」的自检有真实观测意义。
        let now = self.current_time();
        self.vsl.record_broadcast(now, target_kmh);
    }

    /// 研究专用逐车 VSL 的 Ideal 更新。请求按秒网格生效，离开控制区按步清除。
    fn update_research_vehicle_vsl(&mut self) {
        if self.wireless_mode() != super::WirelessMode::Ideal {
            return;
        }
        self.vsl
            .research_vehicle_vsl_targets
            .retain(|id, _| self.vehicles.contains_key(id));
        self.vsl
            .research_vehicle_vsl_active
            .retain(|id, _| self.vehicles.contains_key(id));

        let mut active_ids: Vec<String> = self
            .vsl
            .research_vehicle_vsl_active
            .keys()
            .cloned()
            .collect();
        active_ids.sort_unstable();
        for id in active_ids {
            let in_zone = self
                .vehicles
                .get(&id)
                .is_some_and(|v| self.in_vsl_zone(v.edge, v.pos));
            if !in_zone {
                self.vsl.research_vehicle_vsl_active.remove(&id);
            }
        }

        if !self.whole_second_tick {
            return;
        }
        let mut target_ids: Vec<String> = self
            .vsl
            .research_vehicle_vsl_targets
            .keys()
            .cloned()
            .collect();
        target_ids.sort_unstable();
        for id in target_ids {
            let Some(target_kmh) = self.vsl.research_vehicle_vsl_targets.get(&id).copied() else {
                continue;
            };
            let in_zone = self
                .vehicles
                .get(&id)
                .is_some_and(|v| self.in_vsl_zone(v.edge, v.pos));
            if in_zone {
                self.vsl
                    .research_vehicle_vsl_active
                    .insert(id, target_kmh / 3.6);
            } else {
                self.vsl.research_vehicle_vsl_active.remove(&id);
            }
        }
    }

    /// PHY：应用一条 VSL 限速到逐车 OBU 状态，并写共享车型上限（原版
    /// `LiikeSimVslSpeedLimitApplier.apply → VehicleInterface.changeVehicleSpeedLimit`）。
    fn vsl_phy_apply(&mut self, vehicle_id: &str, type_id: i32, limit_kmh: f64) {
        self.vsl.phy_vsl.insert(
            vehicle_id.to_string(),
            PhyVslState { current_vsl_limit_kmh: Some(limit_kmh), active_vsl_source: true },
        );
        self.vsl.type_max_speed.insert(type_id, limit_kmh / 3.6);
    }

    /// PHY：清出逐车 OBU 状态，并恢复共享车型原始上限（原版
    /// `LiikeSimVslSpeedLimitApplier.clear → changeVehicleSpeedLimit(null)`）。
    fn vsl_phy_clear(&mut self, vehicle_id: &str, type_id: i32) {
        self.vsl.phy_vsl.remove(vehicle_id);
        if let Some(base) = self.vsl.type_base_max_speed.get(&type_id) {
            self.vsl.type_max_speed.insert(type_id, *base);
        }
    }

    /// PHY 的 VSL 主步：10 Hz 清出（`checkAndClearExpiredVsl`）+ 1 Hz RSU 下行广播调度。
    ///
    /// 调用点：`emit_bsms` 在车辆移动后、上行 BSM 之前调用（每步一次）。下行到达事件由
    /// `flush_wireless` 在步末交付；`deliver_vsl_downlink` 执行 `handleTextCommand` 的
    /// 入区 apply / 区外 clear 语义。广播相位沿用本实现整秒格点（与 Ideal 的 1 Hz 记账同相）。
    pub(super) fn update_vsl_phy(&mut self, ids: &[String]) {
        if self.wireless_mac.is_active() {
            return; // `phy_mac`（M3）不走 M2 单 RSU 下行 VSL 调度（由 RSU 1 Hz 事件接 M3 交付）
        }
        // 10 Hz：已激活 VSL 的车若已离开控制区则清出（不受 RSU 是否启用影响）。
        let mut clears: Vec<(String, i32)> = Vec::new();
        for id in ids {
            let Some(v) = self.vehicles.get(id) else { continue };
            if !v.params.load_obu {
                continue;
            }
            let Some(st) = self.vsl.phy_vsl.get(id) else { continue };
            if st.current_vsl_limit_kmh.is_some()
                && st.active_vsl_source
                && !self.in_vsl_zone(v.edge, v.pos)
            {
                clears.push((id.clone(), v.params.type_id));
            }
        }
        for (id, type_id) in clears {
            self.vsl_phy_clear(&id, type_id);
        }
        // 车辆退出：丢弃过期逐车状态；共享车型上限按原版 deactivate 不主动清（保持现状）。
        let vehicles = &self.vehicles;
        self.vsl.retain_phy_vsl(|id| vehicles.contains_key(id));
        // 1 Hz：RSU 广播相位（整秒）。RSU 停用 ⇔ NodeRSU.isAlive false，不广播也不记账。
        if !self.whole_second_tick {
            return;
        }
        let Some(target_kmh) = self.vsl.rsu_speed_limit_kmh else {
            return;
        };
        // 原版 updateAndBroadcastVsl:123：`!zoneProvider.isVslEnabled()` 直接返回
        // （无加速车道 ⇒ 无 VSL 控制区）。空区判定用 build_vsl_zone 的派生表，测试手工声明区同样生效。
        if !self.vsl.has_zone() {
            return;
        }
        let rsu = match &self.net.rsu {
            Some(r) if r.enabled => r.clone(),
            _ => return,
        };
        let now = self.current_time();
        self.vsl.record_broadcast(now, target_kmh);
        for id in ids {
            let Some(sample) = self.vehicle_sample(id) else { continue };
            let veh = sample.vehicle;
            let params = veh.params;
            if !params.load_obu {
                continue;
            }
            let (x, y) = sample.x_y();
            let heading = sample.heading_radian();
            let (speed, _) = (veh.speed, veh.accel);
            self.wireless.submit_downlink_vsl(
                id,
                veh.instance_id,
                x,
                y,
                speed * heading.cos(),
                speed * heading.sin(),
                now,
                target_kmh,
                &rsu.radio,
                &params.obu_radio,
                (rsu.x, rsu.y),
            );
        }
    }

    /// 交付一条到达的下行 VSL 消息（`OBUAppLayer.handleTextCommand`：
    /// 收到且在区内 ⇒ 值变化才 apply；否则若当前来源是本 RSU ⇒ clear）。
    ///
    /// `active_vsl_source` 在单 RSU 下恒为 true（与 Java `activeVslSource` 字段对齐，
    /// 多 RSU 时再泛化）；保留 `!active` 分支作为未来多来源语义的显式落点，
    /// 当前状态存在即来源活跃（不改变单 RSU 行为）。
    /// 到达时重查车辆存在/OBU 与当前区位置（接收方存活守卫；发送方 RSU 停用不撤回在途）。
    pub(super) fn deliver_vsl_downlink(&mut self, event: PendingVsl) {
        let current_instance = self.vehicles.get(&event.vehicle_id).map(|v| v.instance_id);
        if current_instance != Some(event.receiver_instance) {
            return;
        }
        self.deliver_vsl_message(&event.vehicle_id, event.limit_kmh);
    }

    /// `phy_mac`（M3）到达的 VSL 消息交付：与 M2 `deliver_vsl_downlink` 同一实现体
    /// （`handleTextCommand` 的入区 apply / 区外 clear 语义），不经过 M2 的 `PendingVsl` 调度结构。
    pub(super) fn deliver_vsl_message(&mut self, vehicle_id: &str, limit_kmh: f64) {
        let id = vehicle_id;
        let Some(v) = self.vehicles.get(id) else { return };
        if !v.params.load_obu {
            return;
        }
        let (edge, pos, type_id) = (v.edge, v.pos, v.params.type_id);
        let in_zone = self.in_vsl_zone(edge, pos);
        let (current, active) = self
            .vsl
            .phy_vsl
            .get(id)
            .map(|s| (s.current_vsl_limit_kmh, s.active_vsl_source))
            .unwrap_or((None, false));
        if in_zone {
            let changed = current.map_or(true, |cur| cur != limit_kmh);
            if changed {
                self.vsl_phy_apply(id, type_id, limit_kmh);
            } else if !active {
                self.vsl.phy_vsl.insert(
                    id.to_string(),
                    PhyVslState {
                        current_vsl_limit_kmh: current,
                        active_vsl_source: true,
                    },
                );
            }
        } else if active && current.is_some() {
            self.vsl_phy_clear(id, type_id);
        }
    }

    /// OBU 10 Hz 回调 `checkAndClearExpiredVsl`（`OBUAppLayer.java:62-73`）：持有效限速、来源活跃且
    /// 车辆已出 VSL 区 ⇒ 清出逐车状态并恢复共享车型上限；车辆已离网只丢逐车状态（不主动 clear 类型上限）。
    pub(super) fn check_and_clear_expired_vsl(&mut self, vehicle_id: &str) {
        let Some(v) = self.vehicles.get(vehicle_id) else {
            self.vsl.phy_vsl.remove(vehicle_id);
            return;
        };
        if !v.params.load_obu {
            return;
        }
        let (edge, pos, type_id) = (v.edge, v.pos, v.params.type_id);
        if self.in_vsl_zone(edge, pos) {
            return;
        }
        let Some(st) = self.vsl.phy_vsl.get(vehicle_id) else { return };
        if st.current_vsl_limit_kmh.is_some() && st.active_vsl_source {
            self.vsl_phy_clear(vehicle_id, type_id);
        }
    }

    /// BSM 发射：Ideal = RSU 圆内每步一条（docs/06：BSM 10 Hz，迟到 >0.1 s 丢弃；headless 不模拟丢包）；
    /// PHY = 有 OBU 的在网车全部广播，经 `wireless` 单 RSU 上行传播/收包判决后由到达事件交付
    /// （ADR-30；默认 Ideal 逐字节不变）。
    ///
    /// 入参 `ids` = 本步 `update_vehicles` 产出的有序车队快照（同一步显式传值，
    /// **不读 `self.step_ids` 字段**）。
    pub(super) fn emit_bsms(&mut self, ids: &[String]) {
        if self.wireless_mac.is_active() {
            // `phy_mac`（M3）：BSM 由事件时钟的 OBU 10 Hz 定时拍驱动（应用请求入队），
            // 不走 Ideal 圆内路径也不走 M2 单 RSU 路径（避免双跑，见 `wireless_mac.rs`）。
            return;
        }
        if self.wireless.is_phy() {
            self.update_vsl_phy(ids);
        }
        let (rsu_x, rsu_y, rsu_radius, rsu_radio) = match self.net.rsu.as_ref() {
            Some(r) if r.enabled => (r.x, r.y, r.radius, r.radio),
            _ => return,
        };
        let now = self.current_time();
        let phy = self.wireless.is_phy();
        for id in ids {
            let Some(sample) = self.vehicle_sample(id) else { continue };
            let (x, y) = sample.x_y();
            let veh = sample.vehicle;
            let (speed, accel) = (veh.speed, veh.accel);
            if phy {
                // PHY（M2a）：在网且装 OBU 的每车每步广播一条；收包判决与到达时延见 wireless.rs。
                // `sequence` 留到到达交付时按到达序分配（与 RSUAppLayer.lastSequence 同口径）。
                let params = veh.params;
                if !params.load_obu {
                    continue;
                }
                // 航向 = 本车所在路段折线的纵向角（`geom::segment_longitudinal_radian`）。
                // 这在单段直线上与真实位移方向一致；多段折线在段交界处是**段角**而非位移角
                // （原版 `VehicleDto.setCurrentPoint` 用相邻帧坐标差 ⇒ 位移角）。
                // 本路网 5 条路全为单段直线 ⇒ 两口径不可判别（U1）；连接器内没有形状点，
                // 按首段方向兜底（U2）。见 `geom.rs::segment_longitudinal_radian` 的 U1/U2 注记。
                let heading = sample.heading_radian();
                self.wireless.submit_uplink_bsm(
                    Bsm {
                        sequence: 0,
                        vehicle_id: id.clone(),
                        generation_time: now,
                        receive_time: now,
                        x,
                        y,
                        speed_ms: speed,
                        vx: speed * heading.cos(),
                        vy: speed * heading.sin(),
                        heading,
                        accel,
                    },
                    &params.obu_radio,
                    &rsu_radio,
                    (rsu_x, rsu_y),
                );
                continue;
            }
            // Ideal（原实现逐行保留）：圆内直接入缓存，生成 = 接收时刻，按生成序自增序号。
            let dx = x - rsu_x;
            let dy = y - rsu_y;
            if dx * dx + dy * dy <= rsu_radius * rsu_radius {
                // 航向 = 本车所在路段折线的纵向角（`geom::segment_longitudinal_radian`）。
                // 这在单段直线上与真实位移方向一致；多段折线在段交界处是**段角**而非位移角
                // （原版 `VehicleDto.setCurrentPoint` 用相邻帧坐标差 ⇒ 位移角）。
                // 本路网 5 条路全为单段直线 ⇒ 两口径不可判别（U1）；连接器内没有形状点，
                // 按首段方向兜底（U2）。见 `geom.rs::segment_longitudinal_radian` 的 U1/U2 注记。
                let heading = sample.heading_radian();
                self.vsl.next_bsm_seq += 1;
                self.vsl.bsms.push_back(Bsm {
                    sequence: self.vsl.next_bsm_seq,
                    vehicle_id: id.clone(),
                    generation_time: now,
                    receive_time: now,
                    x,
                    y,
                    speed_ms: speed,
                    vx: speed * heading.cos(),
                    vy: speed * heading.sin(),
                    heading,
                    accel,
                });
            }
        }
        if !phy {
            self.trim_bsms();
        }
    }

    /// 交付一条已到达的 BSM（PHY 模式由 `wireless` 到达事件调用）：按到达序分配 `sequence`、
    /// 入缓存并维持容量淘汰（与 Ideal 的 `next_bsm_seq`/`trim_bsms` 同口径）。
    pub(super) fn deliver_bsm(&mut self, mut bsm: Bsm) {
        self.vsl.next_bsm_seq += 1;
        bsm.sequence = self.vsl.next_bsm_seq;
        self.vsl.bsms.push_back(bsm);
        self.trim_bsms();
    }

    pub fn bsms_after(&self, after: u64) -> Vec<&Bsm> {
        self.vsl.bsms.iter().filter(|b| b.sequence > after).collect()
    }

    /// 已发出的最后一条 BSM 序号（原版 `lastSequence`）；用于 `getRsuReceivedBsms` 的游标校验。
    ///
    /// 读面与写面（[`Self::emit_bsms`] 自增、[`Self::trim_bsms`] 淘汰后改 `bsm_first_seq`）
    /// 同在本文件。
    pub fn last_bsm_sequence(&self) -> u64 {
        self.vsl.next_bsm_seq
    }

    /// 仍可读取的最早 BSM 序号（原版 `firstAvailableSequence`；空缓存时 = `lastSequence + 1`）。
    pub fn first_available_bsm_sequence(&self) -> u64 {
        self.vsl.bsm_first_seq
    }

    /// 按上限淘汰最旧的 BSM（原版 RSU 缓存 100000 条，docs/06）。
    fn trim_bsms(&mut self) {
        if self.vsl.bsms.len() <= BSM_CAP {
            return;
        }
        let drop = self.vsl.bsms.len() - BSM_CAP;
        self.vsl.bsms.drain(..drop);
        if let Some(first) = self.vsl.bsms.front() {
            self.vsl.bsm_first_seq = first.sequence;
        }
    }

    /// 提交 VSL 目标限速（**只记目标，不记账广播**——原版 `RSUAppLayer.java:104-112` 只写
    /// `targetSpeedLimitKmh`，广播记账发生在 1 s 相位的 `updateAndBroadcastVsl:122-131`）。
    pub fn set_rsu_speed_limit(&mut self, kmh: f64) {
        self.vsl.rsu_speed_limit_kmh = Some(kmh);
    }

    /// 是否有 VSL 控制区（原版 `zoneProvider.isVslEnabled()`）：无区时 `setRsuSpeedLimit` 必须失败。
    ///
    /// 与只读投影 [`crate::sim::view::StaticView`] 的 `rsu.has_vsl_zone` 共用同一纯函数
    /// [`has_vsl_zone`]（判据唯一 owner）；不读 `self.vsl` 派生缓存。
    pub fn has_vsl_zone(&self) -> bool {
        crate::sim::vsl::has_vsl_zone(&self.net)
    }

    /// 单车的只读 VSL 诊断快照（不改变任何仿真状态）。
    ///
    /// 返回命名字段 [`VslVehicleState`]：进区判据直接调用内核唯一 `in_vsl_zone`；
    /// 前车按 **(edge, lane, pos, id)** 物理车辆顺序取最近一辆。
    /// **Ideal**：`latched` 与 [`Self::update_vsl_switch`] 的 `vsl_latched` 同一字段；
    /// **Phy / PhyMac**：`latched` 取 `phy_vsl` 的 `current_vsl_limit_kmh.is_some()`（已收到并保持
    /// 下行限速值）。该标记不代表 RSU 缓存里有对应 BSM 证据。查不到车辆返回 `None`。
    pub fn vsl_vehicle_state(&self, id: &str) -> Option<VslVehicleState> {
        self.vsl_vehicle_states()
            .into_iter()
            .find(|(vehicle_id, _)| vehicle_id == id)
            .map(|(_, state)| state)
    }

    /// 设置或清除研究专用的逐车 VSL 临时上限。
    ///
    /// `Some(kmh)` 写入目标请求，车辆在控制区内的下一次整秒更新时获得该上限。
    /// `None` 清除请求和当前生效值。该 seam 只接受 Rust `ideal`，不接入 socket 协议，
    /// 也不修改按车型共享的 `type_max_speed`。车辆离开控制区后，当前值在下一步清除，
    /// 车辆重新进入后按下一次整秒更新重新应用。
    pub fn try_set_research_vehicle_vsl_limit(
        &mut self,
        vehicle_id: &str,
        limit_kmh: Option<f64>,
    ) -> Result<(), ResearchVehicleVslError> {
        if self.wireless_mode() != super::WirelessMode::Ideal {
            return Err(ResearchVehicleVslError::UnsupportedWirelessMode {
                mode: self.wireless_mode(),
            });
        }
        if let Some(limit_kmh) = limit_kmh {
            if !limit_kmh.is_finite() || limit_kmh < 0.0 {
                return Err(ResearchVehicleVslError::InvalidLimit);
            }
            if !self.vehicles.contains_key(vehicle_id) {
                return Err(ResearchVehicleVslError::VehicleUnavailable {
                    vehicle_id: vehicle_id.to_string(),
                });
            }
            if !self.has_vsl_zone() {
                return Err(ResearchVehicleVslError::NoVslZone);
            }
            self.vsl
                .research_vehicle_vsl_targets
                .insert(vehicle_id.to_string(), limit_kmh);
            return Ok(());
        }
        self.vsl.research_vehicle_vsl_targets.remove(vehicle_id);
        self.vsl.research_vehicle_vsl_active.remove(vehicle_id);
        Ok(())
    }

    /// 读取研究专用逐车 VSL 当前生效上限（km/h）。请求尚未在整秒相位应用时返回 `None`。
    pub fn research_vehicle_vsl_limit(&self, vehicle_id: &str) -> Option<f64> {
        self.vsl
            .research_vehicle_vsl_active
            .get(vehicle_id)
            .map(|limit_ms| limit_ms * 3.6)
    }

    /// 仅供 Ideal 开发对照。到 reset 为止，出区不恢复车型表。
    /// 启用本身不写限速，首次应用及后续写入仍由原 RSU 整秒进区逻辑决定。
    pub fn enable_research_sticky_shared_vsl(&mut self) -> Result<(), ResearchVehicleVslError> {
        if self.wireless_mode() != super::WirelessMode::Ideal {
            return Err(ResearchVehicleVslError::UnsupportedWirelessMode {
                mode: self.wireless_mode(),
            });
        }
        if !self.has_vsl_zone() {
            return Err(ResearchVehicleVslError::NoVslZone);
        }
        self.vsl.sticky_shared_vsl = true;
        Ok(())
    }

    /// 仅供 Ideal 开发对照。共享车型表的写入、恢复与整秒应用时机不变，
    /// 只在速度计算时让控制区外车辆回退到车型基础上限。到 reset 为止。
    pub fn enable_research_zone_bounded_shared_vsl(
        &mut self,
    ) -> Result<(), ResearchVehicleVslError> {
        if self.wireless_mode() != super::WirelessMode::Ideal {
            return Err(ResearchVehicleVslError::UnsupportedWirelessMode {
                mode: self.wireless_mode(),
            });
        }
        if !self.has_vsl_zone() {
            return Err(ResearchVehicleVslError::NoVslZone);
        }
        self.vsl.research_zone_bounded_shared_vsl = true;
        Ok(())
    }

    /// 全部在网车辆的只读 VSL 诊断快照（按车辆 id 升序返回）。
    ///
    /// 一次按 `(edge, lane, pos, id)` 排序即可为每条车道的每辆车找到最近前车；
    /// 与逐车调用 [`Self::vsl_vehicle_state`] 语义相同，但避免每次采样 O(n²)。
    /// 返回的 `leader_gap_m` 是该顺序下前方最近物理车辆的车间距。
    pub fn vsl_vehicle_states(&self) -> Vec<(String, VslVehicleState)> {
        let mut ordered: Vec<&super::Vehicle> = self.vehicles.values().collect();
        ordered.sort_by(|a, b| {
            a.edge
                .cmp(&b.edge)
                .then(a.lane.cmp(&b.lane))
                .then(a.pos.total_cmp(&b.pos))
                .then(a.id.as_str().cmp(b.id.as_str()))
        });
        let mut rows = Vec::with_capacity(ordered.len());
        for (index, vehicle) in ordered.iter().enumerate() {
            let leader_gap_m = ordered
                .get(index + 1)
                .filter(|next| next.edge == vehicle.edge && next.lane == vehicle.lane)
                .map(|next| {
                    (next.pos - vehicle.pos)
                        - 0.5 * (vehicle.params.length + next.params.length)
                });
            rows.push((
                vehicle.id.clone(),
                VslVehicleState {
                    in_control_zone: self.in_vsl_zone(vehicle.edge, vehicle.pos),
                    latched: match self.wireless_mode() {
                        super::WirelessMode::Phy | super::WirelessMode::PhyMac => {
                            self.vsl.has_phy_vsl_limit(vehicle.id.as_str())
                        }
                        super::WirelessMode::Ideal => {
                            self.vsl
                                .vsl_latched
                                .get(vehicle.id.as_str())
                                .copied()
                                .unwrap_or(false)
                                || self
                                    .vsl
                                    .research_vehicle_vsl_active
                                    .contains_key(vehicle.id.as_str())
                        }
                    },
                    on_road_phase: vehicle.on_road_phase(),
                    leader_gap_m,
                },
            ));
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows
    }

    /// 读 RSU 状态快照（[`RsuStatus`]）：目标是否已提交 / 目标值 / 是否已广播 /
    /// 上次广播值 / 上次广播时刻。
    ///
    /// `has_target` 用 `Option::is_some`（原版 `targetSpeedLimitKmh != null`）——`0 km/h` 是
    /// **合法目标**，不能像旧实现那样用 `> 0.0` 当「未提交」。
    pub fn rsu_status(&self) -> RsuStatus {
        RsuStatus {
            has_target: self.vsl.rsu_speed_limit_kmh.is_some(),
            target_kmh: self.vsl.rsu_speed_limit_kmh.unwrap_or(0.0),
            has_broadcast: self.vsl.rsu_has_broadcast,
            last_broadcast_kmh: self.vsl.rsu_last_broadcast_kmh.unwrap_or(0.0),
            last_broadcast_time: self.vsl.last_broadcast_time,
        }
    }

    /// 按车型共享的速度上限（**`maxSpeed` 属性的唯一读取口**）。
    ///
    /// 源码依据 `VehicleType.getMaxSpeed`：原版 `VehicleValueRetrieval` 的 `maxSpeed` 分支读的是
    /// **共享可变**的 `VehicleType.maxSpeed`（VSL 与 `setSingleVehicleMaxSpeed` 写同一张表），
    /// 不是逐车副本。表里没有该车型时返回 `None`，调用方回落到车型 XML 常量。
    pub fn type_max_speed(&self, type_id: i32) -> Option<f64> {
        self.vsl.type_max_speed.get(&type_id).copied()
    }

    /// 写按车型共享的速度上限（`setSingleVehicleMaxSpeed` / `setMultipleVehiclesMaxSpeed`
    /// 的**唯一写入口**，对应原版 `VehicleType.setMaxSpeed`）。**不返回旧值**：生产两处调用
    /// 均丢弃返回值，需要旧值时用 [`Self::type_max_speed`] 先读。
    ///
    /// 副作用与原版一致：该车型**所有**车一起变；下一次 VSL「出区 clear」会用
    /// `type_base_max_speed` 覆盖回 XML 原值。只做表读写，不改动力学路径。
    pub fn set_type_max_speed(&mut self, type_id: i32, v: f64) {
        self.vsl.type_max_speed.insert(type_id, v);
    }
    /// 测试夹具：把 `messages` 整体灌成 BSM 缓存，并由缓冲区**派生**两个游标
    ///
    ///
    /// - 非空：`next_bsm_seq`（已发出的最后一条序号）= 尾条序号，
    ///   `bsm_first_seq`（仍可读的最早序号）= 首条序号 ⇒ 生产不变量
    ///   `bsm_first_seq == bsms[0].sequence` 由本方法维护，夹具不再手写。
    /// - 空：`next_bsm_seq = 0`、`bsm_first_seq = 1`（= `lastSequence + 1`，与 `Default` 一致）。
    ///
    /// 生产路径不写本缓冲区：BSM 只由 [`Simulator::emit_bsms`] 追加、[`Simulator::trim_bsms`]
    /// 淘汰。`pub(crate)` 且 `#[cfg(test)]`：协议层生产代码没有灌缓存的入口。
    #[cfg(test)]
    pub(crate) fn seed_bsms(&mut self, messages: impl IntoIterator<Item = Bsm>) {
        self.vsl.bsms = messages.into_iter().collect();
        self.vsl.next_bsm_seq = self.vsl.bsms.back().map(|b| b.sequence).unwrap_or(0);
        self.vsl.bsm_first_seq = self
            .vsl
            .bsms
            .front()
            .map(|b| b.sequence)
            .unwrap_or(self.vsl.next_bsm_seq + 1);
    }

    /// 直接设定 BSM 游标对 `(lastSequence, firstAvailableSequence)`（**仅协议层淘汰模拟用**）。
    ///
    /// 唯一的调用点是 `src/server.rs::bsm_attribute_validation_and_empty_buffer_fields`：
    /// 空缓存上造 `firstAvailableSequence = 5 / lastSequence = 10` 的**不可达**观测态来判别
    /// `truncated` 口径（无需真灌满 10 万条）。其余夹具请用 [`Simulator::seed_bsms`] 让游标
    /// 从缓冲区派生。
    /// 语义与两个字段同义：`next_bsm_seq` = 已发出的最后一条序号、`bsm_first_seq` = 仍可读的最早序号。
    #[cfg(test)]
    pub(crate) fn set_bsm_seq_cursor(&mut self, next_seq: u64, first_seq: u64) {
        self.vsl.next_bsm_seq = next_seq;
        self.vsl.bsm_first_seq = first_seq;
    }
}

/// 验证用测试：`trim_bsms` 的**超容淘汰路径** + `build_vsl_zone` 的
/// **上游 100 m 截断**。
///
/// 不写「恰满边界」的夹具：`bsms.len() == BSM_CAP` 时把 `<=` 改成 `<` 是**等价变异**
/// （生产不变量 `bsms` 非空 ⇒ `bsm_first_seq == bsms[0].sequence` 成立时，变异写回的正是原值），
/// 只有用 [`Simulator::set_bsm_seq_cursor`] 造不一致游标的**不可达**状态才能杀它 ——
/// 那就把不可达状态固化成了契约（`SPEC.md` §3 已定前提 8）。
#[cfg(test)]
mod tests {
    use super::{
        rsu_set_speed_limit, try_rsu_set_speed_limit, PhyVslState, ResearchVehicleVslError,
        RsuSetSpeedLimitError, Simulator, VslControl, BSM_CAP, RSU_SET_SPEED_FAIL_PREFIX,
        RSU_SET_SPEED_OK,
    };
    use crate::network::{
        CarInput, ConnKind, Connector, LaneInfo, Network, RadioConfig, Road, Rsu, VehicleType,
    };
    use crate::sim::{Bsm, Landing, SimConfig, VehicleParams, WirelessMode};
    use crate::sim::test_support::put_car;

    fn bsm(sequence: u64) -> Bsm {
        Bsm {
            sequence,
            vehicle_id: String::new(),
            generation_time: 0.0,
            receive_time: 0.0,
            x: 0.0,
            y: 0.0,
            speed_ms: 0.0,
            vx: 0.0,
            vy: 0.0,
            heading: 0.0,
            accel: 0.0,
        }
    }

    #[test]
    fn vsl_control_semantic_entries_own_zone_broadcast_and_phy_cleanup() {
        let mut c = VslControl::default();
        assert!(!c.has_zone(), "默认无控制区");
        c.vsl_zone_edges.push(1);
        assert!(c.has_zone(), "派生区表非空即存在控制区");

        c.record_broadcast(2.5, 60.0);
        assert!(c.rsu_has_broadcast);
        assert_eq!(c.rsu_last_broadcast_kmh, Some(60.0));
        assert_eq!(c.last_broadcast_time, 2.5);

        c.phy_vsl.insert(
            "a".to_string(),
            PhyVslState { current_vsl_limit_kmh: Some(60.0), active_vsl_source: true },
        );
        c.phy_vsl.insert("b".to_string(), PhyVslState::default());
        assert!(c.has_phy_vsl_limit("a"));
        assert!(!c.has_phy_vsl_limit("b"));
        c.retain_phy_vsl(|id| id == "a");
        assert!(c.phy_vsl.contains_key("a"));
        assert!(!c.phy_vsl.contains_key("b"));
    }

    /// 合成路：沿 +x 的直线段（`points` 长 = `len`，几何长口径同值），车道 `1..=lanes`、
    /// `node_id = 0`。
    fn road(edge: i32, len: f64, lanes: usize) -> Road {
        let lane_numbers: Vec<i32> = (1..=lanes as i32).collect();
        let lane_infos: Vec<LaneInfo> = lane_numbers
            .iter()
            .map(|&no| LaneInfo {
                no,
                width: 3.5,
                speed: 30.0,
                acceleration: false,
                solid_left: Vec::new(),
                solid_right: Vec::new(),
                node_id: 0,
            })
            .collect();
        Road {
            edge,
            length: len,
            lane_num: lanes,
            width: 3.5 * lanes as f64,
            points: vec![(0.0, 0.0), (len, 0.0)],
            lane_widths: vec![3.5; lanes],
            lane_numbers,
            lanes: lane_infos,
            speed_limit: 30.0,
            name: String::new(),
        }
    }

    /// 与 `src/sim.rs` 的 `straight_road_t102` 同形：`lanes` 条 3.5 m 车道、`lanes` 表留空
    /// （`lane_speed_cap` 走「车道限速缺省 30」分支）—— 4 条 VSL
    /// 契约测试的夹具，保持与原夹具逐字段一致。
    fn straight_road(edge: i32, len: f64, lanes: usize) -> Road {
        Road {
            edge,
            length: len,
            lane_num: lanes,
            width: 3.5 * lanes as f64,
            points: vec![(0.0, 0.0), (len, 0.0)],
            lane_widths: vec![3.5; lanes],
            lane_numbers: (1..=lanes as i32).collect(),
            lanes: Vec::new(),
            speed_limit: 30.0,
            name: String::new(),
        }
    }

    /// 合成路网：一条直线路 + 一条投放需求源（同 `sim.rs::straight_net` 夹具）。
    fn straight_net(edge: i32, len: f64, lanes: usize, volume: f64) -> Network {
        let mut net = Network::default();
        net.roads.insert(edge, straight_road(edge, len, lanes));
        net.car_inputs.push(CarInput {
            road_no: edge,
            start_time: 0.0,
            end_time: 10.0,
            volume,
            cino: 0,
            vehicle_types: vec![VehicleType::default()],
        });
        net.end_time = 10.0;
        net.edge_order = vec![edge];
        net
    }

    /// 合成网：路段 1（长 300 m）→ 连接器 → 路段 2（车道 2 是加速车道 ⇒
    /// 路段 2 进 `vsl_zone_edges`，其上游路段 1 进 `vsl_upstream`）。
    ///
    /// `car_inputs` 只带一条 `volume = 0` 的源：让 `type_max_speed` 表里有默认车型
    /// （id 3、`max_speed = 33.33`），同时不投放任何自然车。
    fn vsl_upstream_net() -> Network {
        vsl_upstream_net_with_len(300.0)
    }

    /// 同 [`vsl_upstream_net`]，上游路段 1 的长度可调（短路段判别 `min(100, len)` 的下界）。
    fn vsl_upstream_net_with_len(upstream_len: f64) -> Network {
        let mut net = Network::default();
        net.roads.insert(1, road(1, upstream_len, 2));
        let mut r2 = road(2, 200.0, 2);
        r2.lanes[1].acceleration = true;
        net.roads.insert(2, r2);
        net.connectors.push(Connector {
            from_edge: 1,
            from_lane: 1,
            to_edge: 2,
            to_lane: 1,
            node_id: 1,
            speed: 20.0,
            length: 10.0,
            link_index: 0,
            kind: ConnKind::Connection,
        });
        net.edge_order = vec![1, 2];
        net.car_inputs.push(CarInput {
            road_no: 1,
            start_time: 0.0,
            end_time: 10.0,
            volume: 0.0,
            cino: 0,
            vehicle_types: vec![VehicleType::default()],
        });
        net
    }

    /// **超一条（`len == BSM_CAP + 1`）⇒ 淘汰最旧一条、游标推进到新的 `bsms[0]`**。
    ///
    /// 这是 `trim_bsms` 淘汰路径唯一的边界样本（既有测试**零覆盖**该路径）。
    /// 夹具只经测试专用 [`Simulator::seed_bsms`] 灌缓冲（`1..=CAP+1`）：游标由缓冲区派生
    /// （`first = bsms[0].sequence = 1`），生产不变量由 `seed_bsms` 维护。
    ///
    /// 可失败性：`drop = CAP - len` ⇒ usize 下溢 panic（实测：编译不报、运行 panic ⇒ 红）；
    /// 漏写 `bsm_first_seq` ⇒ 游标停在 1 ⇒ 红。
    #[test]
    fn trim_bsms_drops_oldest_when_over_capacity() {
        let mut sim = Simulator::new(Network::default(), 0.1);
        sim.seed_bsms((1..=BSM_CAP as u64 + 1).map(bsm));
        sim.trim_bsms();
        let buf = sim.bsms_after(0);
        assert_eq!(buf.len(), BSM_CAP, "超一条 ⇒ 恰好淘汰一条");
        assert_eq!(buf.first().map(|b| b.sequence), Some(2), "淘汰的是最旧的 1 号");
        assert_eq!(sim.first_available_bsm_sequence(), 2, "游标推进到新的最早序号");
    }

    /// `setRsuSpeedLimit` seam 唯一拥有校验顺序与四条文案，且成功时提交目标。
    ///
    /// 可失败性：把 seam 里的活跃判定删掉 ⇒ 第一条断言红；把 VSL 判定删掉 ⇒ 第三条红。
    #[test]
    fn rsu_set_speed_limit_seam_owns_validation_and_texts() {
        let prefix = RSU_SET_SPEED_FAIL_PREFIX;
        // 无 RSU ⇒ 活跃失败。
        let mut sim = Simulator::new(Network::default(), 0.1);
        assert_eq!(
            rsu_set_speed_limit(&mut sim, "RSU_1", Some(30.0)),
            format!("{prefix}RSU does not exist or is inactive: RSU_1")
        );
        // 参数缺失 / 非有限 / 负数 ⇒ 同一条文案（优先于 RSU 判定）。
        for kmh in [None, Some(f64::NAN), Some(f64::INFINITY), Some(-1.0)] {
            assert_eq!(
                rsu_set_speed_limit(&mut sim, "RSU_1", kmh),
                format!("{prefix}speedLimitKmh must be finite and non-negative")
            );
        }
        // 有 RSU 但无加速车道（无 VSL 控制区）⇒ VSL 失败。
        let mut plain = Simulator::new(straight_net(1, 100.0, 1, 0.0), 0.1);
        plain.net.rsu = Some(rsu());
        assert_eq!(
            rsu_set_speed_limit(&mut plain, "RSU_1", Some(30.0)),
            format!("{prefix}RSU has no VSL control zone: RSU_1")
        );
        // 有 RSU + 加速车道 ⇒ 成功串且提交目标（只记目标，不置广播记账）。
        let mut net = vsl_upstream_net();
        net.rsu = Some(rsu());
        let mut ok = Simulator::new(net, 0.1);
        assert_eq!(
            rsu_set_speed_limit(&mut ok, "RSU_1", Some(60.0)),
            RSU_SET_SPEED_OK
        );
        assert_eq!(
            try_rsu_set_speed_limit(&mut ok, "RSU_1", Some(60.0)),
            Ok(())
        );
        let status = ok.rsu_status();
        assert!(status.has_target, "成功提交后应记目标");
        assert_eq!(status.target_kmh, 60.0);
        assert!(!status.has_broadcast, "提交本身不置广播记账");
        assert_eq!(
            try_rsu_set_speed_limit(&mut sim, "RSU_1", None),
            Err(RsuSetSpeedLimitError::InvalidLimit)
        );
        assert_eq!(
            try_rsu_set_speed_limit(&mut plain, "RSU_1", Some(30.0)),
            Err(RsuSetSpeedLimitError::NoVslZone { rsu_id: "RSU_1".into() })
        );
        let unavailable = try_rsu_set_speed_limit(&mut sim, "missing", Some(30.0))
            .expect_err("missing RSU must be typed as unavailable");
        assert_eq!(
            unavailable,
            RsuSetSpeedLimitError::RsuUnavailable { rsu_id: "missing".into() }
        );
        assert_eq!(
            unavailable.render(),
            format!("{prefix}RSU does not exist or is inactive: missing")
        );
    }

    /// seam 测试用 RSU（`RSU_1` 启用）。
    fn rsu() -> Rsu {
        Rsu {
            name: "RSU_1".to_string(),
            rsu_no: 1,
            x: 0.0,
            y: 0.0,
            radius: 1000.0,
            road_no: 1,
            enabled: true,
            radio: crate::network::RadioConfig::default(),
        }
    }

    /// `build_vsl_zone` 的上游延伸是 `tail = 100.0.min(路段长)`（源码语义
    /// `createUpstreamExtension(..., 100.0)`）。
    ///
    /// 夹具：上游路段 1 长 300 m > 100 ⇒ 期望 `vsl_upstream == [(1, 100.0)]`；
    /// 活输出判别：车停在路段 1 的 `pos = 150`（距末端 150 m > 100 ⇒ **区外**）且提交了
    /// 60 km/h 的 RSU 目标，跑满 1 s 后 `type_max_speed` 仍须是默认上限 `33.33`。
    ///
    /// 可失败性（实测）：`min` → `max` ⇒ `tail = 300.0` ⇒ `vsl_upstream == [(1, 300.0)]`
    /// （第一条断言红）且 `pos = 150` 被判进区 ⇒ `type_max_speed` 掉到 `60/3.6 = 16.666…`
    /// （第二条断言红）。
    #[test]
    fn build_vsl_zone_tail_is_capped_at_100m() {
        let type_id = VehicleType::default().id;
        let mut sim = Simulator::new(vsl_upstream_net(), 0.1);
        assert_eq!(sim.vsl.vsl_zone_edges, vec![2], "路段 2 有加速车道 ⇒ 是控制区");
        assert_eq!(
            sim.vsl.vsl_upstream,
            vec![(1, 100.0)],
            "上游延伸 = min(100, 路段 1 长 300) = 100.0（max 口径会给 300.0）"
        );
        sim.set_rsu_speed_limit(60.0);
        sim.insert_external_vehicle("far", &VehicleParams::default(), Landing::on_road(1, 1, 150.0));
        // 冻结速度：1 s 相位（10 步）里不得前驶 50 m 以上跨进区内，判别点只落在 tail 上。
        sim.vehicles.get_mut("far").expect("刚插入的车必须在网").speed = 0.0;
        for _ in 0..10 {
            sim.step();
        }
        assert_eq!(
            sim.type_max_speed(type_id),
            Some(33.33),
            "区外车不得被限速（max 口径下 pos=150 已在『区内』⇒ 16.666…）"
        );
    }

    /// **下界（期末四轴 Falsify 补）**：短上游路段（`len = 50 < 100`）⇒ `tail = min(100, 50) = 50`。
    ///
    /// 判别点：把 `min` 丢掉（`tail = 100.0` 常量）时既有 3 条 vsl 测试**全绿**（夹具固定
    /// len=300 只锁上限侧）；本用例断言 `vsl_upstream == [(1, 50.0)]` 并锁连接器相位车的
    /// 区界：`in_vsl_zone(1, -25.0)` 在 tail=50 时 `50-50=0 > -25` ⇒ **区外**；变异 tail=100
    /// 时 `50-100=-50 <= -25` ⇒ 误判**区内**（连接器内车会被 latch 上 VSL 限速）。
    #[test]
    fn build_vsl_zone_tail_is_clamped_to_a_short_upstream_road() {
        let sim = Simulator::new(vsl_upstream_net_with_len(50.0), 0.1);
        assert_eq!(sim.vsl.vsl_upstream, vec![(1, 50.0)], "上游延伸 = min(100, 路段 1 长 50) = 50.0");
        assert!(sim.in_vsl_zone(1, 0.0), "路段 1 起点距末端 50 m = tail ⇒ 区内（含边界）");
        assert!(!sim.in_vsl_zone(1, -25.0), "连接器相位车（距末端 75 m > 50）⇒ 区外；tail=100 常量会误判区内");
    }

    /// 逐车 VSL 诊断读面只读；前车间距按 `(edge,lane,pos,id)` 取最近前车，
    /// 且 latch 状态与 `update_vsl_switch` 同源。
    #[test]
    fn vsl_vehicle_state_reports_zone_latch_and_leader_gap() {
        let mut sim = Simulator::new(vsl_upstream_net(), 0.1);
        let params = VehicleParams::default();
        sim.insert_external_vehicle("lead", &params, Landing::on_road(1, 1, 250.0));
        sim.insert_external_vehicle("follow", &params, Landing::on_road(1, 1, 240.0));
        let state = sim.vsl_vehicle_state("follow").expect("inserted vehicle");
        assert!(state.in_control_zone, "路段 1 末尾 100 m 内的车在控制区");
        assert!(!state.latched, "尚未跑整秒相位前未 latch");
        assert!(state.on_road_phase, "路段相位车");
        assert_eq!(state.leader_gap_m, Some(10.0 - params.length), "前车中心距 10 m 减车长");
        assert!(sim.vsl_vehicle_state("missing").is_none(), "缺失车辆返回 None");
        let snapshot = sim.vsl_vehicle_states();
        assert_eq!(snapshot.len(), 2);
        assert_eq!(snapshot[1].0, "lead");
        assert_eq!(snapshot[1].1.leader_gap_m, None);
        assert_eq!(snapshot[0].0, "follow");
        assert_eq!(snapshot[0].1, state, "批量快照与逐车读取同义");
        sim.set_rsu_speed_limit(60.0);
        for _ in 0..10 {
            sim.step();
        }
        let state = sim.vsl_vehicle_state("follow").expect("still present");
        assert!(state.latched, "整秒相位内进区的车被 latch");
    }

    #[test]
    fn research_vehicle_vsl_is_isolated_and_clears_on_zone_exit() {
        let mut sim = Simulator::new(vsl_upstream_net(), 0.1);
        let params = VehicleParams::default();
        sim.insert_external_vehicle("target", &params, Landing::on_road(1, 1, 250.0));
        sim.insert_external_vehicle("other", &params, Landing::on_road(1, 2, 250.0));
        sim.vehicles.get_mut("target").expect("target").speed = 20.0;
        sim.vehicles.get_mut("other").expect("other").speed = 20.0;
        assert_eq!(
            sim.try_set_research_vehicle_vsl_limit("target", Some(60.0)),
            Ok(())
        );
        assert_eq!(sim.type_max_speed(params.type_id), Some(params.max_speed));
        assert_eq!(sim.research_vehicle_vsl_limit("target"), None);

        for _ in 0..10 {
            sim.step();
        }
        assert!((sim.research_vehicle_vsl_limit("target").expect("active limit") - 60.0).abs() < 1e-9);
        assert_eq!(sim.research_vehicle_vsl_limit("other"), None);
        assert_eq!(sim.type_max_speed(params.type_id), Some(params.max_speed));
        assert!(
            sim.vehicles["target"].speed < sim.vehicles["other"].speed,
            "target speed={} other speed={}",
            sim.vehicles["target"].speed,
            sim.vehicles["other"].speed
        );
        assert!(sim.vsl_vehicle_state("target").expect("target state").latched);
        assert!(!sim.vsl_vehicle_state("other").expect("other state").latched);

        sim.test_vehicles_mut().get_mut("target").expect("target").pos = 100.0;
        sim.step();
        assert_eq!(sim.research_vehicle_vsl_limit("target"), None);
        assert_eq!(sim.type_max_speed(params.type_id), Some(params.max_speed));

        assert_eq!(sim.try_set_research_vehicle_vsl_limit("target", None), Ok(()));
        assert_eq!(sim.vsl.research_vehicle_vsl_targets.len(), 0);
        assert_eq!(sim.vsl.research_vehicle_vsl_active.len(), 0);
    }

    #[test]
    fn research_vehicle_vsl_seam_rejects_invalid_scope_and_mode() {
        let mut plain = Simulator::new(straight_net(1, 100.0, 1, 0.0), 0.1);
        let params = VehicleParams::default();
        put_car(&mut plain, "v1", 1, 1, 20.0);
        assert_eq!(
            plain.try_set_research_vehicle_vsl_limit("v1", Some(f64::NAN)),
            Err(ResearchVehicleVslError::InvalidLimit)
        );
        assert_eq!(
            plain.try_set_research_vehicle_vsl_limit("v1", Some(60.0)),
            Err(ResearchVehicleVslError::NoVslZone)
        );
        assert_eq!(
            plain.try_set_research_vehicle_vsl_limit("missing", Some(60.0)),
            Err(ResearchVehicleVslError::VehicleUnavailable { vehicle_id: "missing".into() })
        );

        let mut cfg = SimConfig::default();
        cfg.wireless_mode = WirelessMode::Phy;
        let mut phy = Simulator::new_with_config(vsl_upstream_net(), 0.1, &cfg);
        phy.insert_external_vehicle("v1", &params, Landing::on_road(1, 1, 250.0));
        assert_eq!(
            phy.try_set_research_vehicle_vsl_limit("v1", Some(60.0)),
            Err(ResearchVehicleVslError::UnsupportedWirelessMode { mode: WirelessMode::Phy })
        );
        assert_eq!(phy.research_vehicle_vsl_limit("v1"), None);
    }

    #[test]
    fn research_sticky_shared_vsl_waits_for_apply_and_leaves_other_types_alone() {
        let mut net = vsl_upstream_net();
        let mut other = net.car_inputs[0].vehicle_types[0].clone();
        other.id = 99;
        net.car_inputs[0].vehicle_types.push(other);
        let mut sim = Simulator::new_with_config(net, 0.1, &SimConfig::default());
        let params = VehicleParams::default();
        sim.set_type_max_speed(99, 12.0);
        sim.set_rsu_speed_limit(60.0);
        sim.enable_research_sticky_shared_vsl().unwrap();
        run_steps(&mut sim, 10);
        assert_eq!(sim.type_max_speed(params.type_id), Some(params.max_speed));
        sim.insert_external_vehicle("v", &params, Landing::on_road(1, 1, 230.0));
        run_steps(&mut sim, 9);
        assert_eq!(sim.type_max_speed(params.type_id), Some(params.max_speed));
        sim.step();
        assert_eq!(sim.type_max_speed(params.type_id), Some(60.0 / 3.6));
        assert_eq!(sim.type_max_speed(99), Some(12.0));
    }

    #[test]
    fn research_sticky_shared_vsl_keeps_shared_cap_after_zone_exit() {
        let params = VehicleParams::default();
        let mut sim = Simulator::new(vsl_upstream_net(), 0.1);
        sim.set_rsu_speed_limit(60.0);
        sim.insert_external_vehicle("v1", &params, Landing::on_road(1, 1, 250.0));
        for _ in 0..10 {
            sim.step();
        }
        assert_eq!(sim.type_max_speed(params.type_id), Some(60.0 / 3.6));

        sim.test_vehicles_mut().get_mut("v1").expect("v1").pos = 100.0;
        sim.step();
        assert_eq!(sim.type_max_speed(params.type_id), Some(params.max_speed));

        sim.enable_research_sticky_shared_vsl().unwrap();
        sim.test_vehicles_mut().get_mut("v1").expect("v1").pos = 250.0;
        for _ in 0..10 {
            sim.step();
        }
        sim.test_vehicles_mut().get_mut("v1").expect("v1").pos = 100.0;
        sim.step();
        assert_eq!(sim.type_max_speed(params.type_id), Some(60.0 / 3.6));

        assert!(!sim.vsl_vehicle_state("v1").unwrap().latched);
        sim.reset();
        assert!(!sim.vsl.sticky_shared_vsl);
        assert_eq!(sim.type_max_speed(params.type_id), Some(params.max_speed));
    }

    #[test]
    fn research_sticky_shared_vsl_rejects_radio_and_missing_zone() {
        for mode in [WirelessMode::Phy, WirelessMode::PhyMac] {
            let cfg = SimConfig { wireless_mode: mode, ..SimConfig::default() };
            let mut sim = Simulator::new_with_config(vsl_upstream_net(), 0.1, &cfg);
            assert_eq!(sim.enable_research_sticky_shared_vsl(),
                Err(ResearchVehicleVslError::UnsupportedWirelessMode { mode }));
            assert!(!sim.vsl.sticky_shared_vsl);
        }
        let mut sim = Simulator::new_with_config(Network::default(), 0.1, &SimConfig::default());
        assert_eq!(sim.enable_research_sticky_shared_vsl(), Err(ResearchVehicleVslError::NoVslZone));
    }

    #[test]
    fn research_zone_bounded_shared_vsl_limits_only_in_zone_vehicles() {
        let params = VehicleParams::default();
        let mut bounded = Simulator::new(vsl_upstream_net(), 0.1);
        bounded.set_rsu_speed_limit(60.0);
        bounded.enable_research_zone_bounded_shared_vsl().unwrap();
        bounded.insert_external_vehicle("inside", &params, Landing::on_road(1, 1, 250.0));
        bounded.insert_external_vehicle("outside", &params, Landing::on_road(1, 2, 100.0));
        bounded.vehicles.get_mut("inside").unwrap().speed = 20.0;
        bounded.vehicles.get_mut("outside").unwrap().speed = 20.0;
        run_steps(&mut bounded, 30);
        assert_eq!(bounded.type_max_speed(params.type_id), Some(60.0 / 3.6));
        assert!(bounded.vehicles["inside"].speed < 20.0);
        assert!(bounded.vehicles["outside"].speed > 20.0);
        assert_eq!(bounded.vehicle_lane_speed_cap(1, 250.0, 1, &params), 60.0 / 3.6);
        assert_eq!(bounded.vehicle_lane_speed_cap(1, 100.0, 2, &params), 30.0);
        bounded.reset();
        assert!(!bounded.vsl.research_zone_bounded_shared_vsl);

        let mut shared = Simulator::new(vsl_upstream_net(), 0.1);
        shared.set_rsu_speed_limit(60.0);
        shared.insert_external_vehicle("inside", &params, Landing::on_road(1, 1, 250.0));
        shared.insert_external_vehicle("outside", &params, Landing::on_road(1, 2, 100.0));
        shared.vehicles.get_mut("inside").unwrap().speed = 20.0;
        shared.vehicles.get_mut("outside").unwrap().speed = 20.0;
        run_steps(&mut shared, 30);
        assert!(shared.vehicles["inside"].speed < 20.0);
        assert!(
            shared.vehicles["outside"].speed < 20.0,
            "默认共享上限应同时压低区外同型车：{:?}",
            shared.vehicles["outside"].speed
        );
    }

    #[test]
    fn research_zone_bounded_shared_vsl_rejects_radio_and_missing_zone() {
        for mode in [WirelessMode::Phy, WirelessMode::PhyMac] {
            let cfg = SimConfig { wireless_mode: mode, ..SimConfig::default() };
            let mut sim = Simulator::new_with_config(vsl_upstream_net(), 0.1, &cfg);
            assert_eq!(sim.enable_research_zone_bounded_shared_vsl(),
                Err(ResearchVehicleVslError::UnsupportedWirelessMode { mode }));
            assert!(!sim.vsl.research_zone_bounded_shared_vsl);
        }
        let mut sim = Simulator::new_with_config(Network::default(), 0.1, &SimConfig::default());
        assert_eq!(sim.enable_research_zone_bounded_shared_vsl(), Err(ResearchVehicleVslError::NoVslZone));
    }

    /// 三模式诊断读表：Ideal 读 `vsl_latched`，Phy/PhyMac 读 `phy_vsl`。
    /// 两表给相反状态，读错表必红。
    #[test]
    fn vsl_vehicle_state_latched_follows_mode_specific_table() {
        for mode in [WirelessMode::Ideal, WirelessMode::Phy, WirelessMode::PhyMac] {
            for (ideal_latched, phy_limit) in [(true, None), (false, Some(60.0))] {
                let mut cfg = SimConfig::default();
                cfg.wireless_mode = mode;
                let mut sim = Simulator::new_with_config(vsl_upstream_net(), 0.1, &cfg);
                sim.insert_external_vehicle(
                    "v1",
                    &VehicleParams::default(),
                    Landing::on_road(1, 1, 50.0),
                );
                sim.vsl.vsl_latched.insert("v1".to_string(), ideal_latched);
                if let Some(limit) = phy_limit {
                    sim.vsl.phy_vsl.insert(
                        "v1".to_string(),
                        PhyVslState {
                            current_vsl_limit_kmh: Some(limit),
                            active_vsl_source: true,
                        },
                    );
                }
                let expected = match mode {
                    WirelessMode::Ideal => ideal_latched,
                    WirelessMode::Phy | WirelessMode::PhyMac => phy_limit.is_some(),
                };
                assert_eq!(
                    sim.vsl_vehicle_state("v1").expect("state").latched,
                    expected,
                    "{mode:?} 必须读取自己的 VSL 状态表（ideal={ideal_latched}, phy={phy_limit:?}）"
                );
            }
        }
    }

    /// **阳性对照**：同一合成网、同一 60 km/h 目标，车停在路段 1 的 `pos = 250`
    /// （距末端 50 m < 100 ⇒ **区内**）⇒ 1 s 广播相位内被限到 `60 / 3.6 = 16.666… m/s`。
    ///
    /// 作用：锁住上一条「区外不限速」不是空断言（若 apply 链路根本不生效，本条红）。
    /// `min`→`max` 下本条仍绿（两种口径下 `pos = 250` 都在区内）⇒ 判别力全在上一条。
    #[test]
    fn build_vsl_zone_limits_vehicle_inside_the_upstream_tail() {
        let type_id = VehicleType::default().id;
        let mut sim = Simulator::new(vsl_upstream_net(), 0.1);
        sim.set_rsu_speed_limit(60.0);
        sim.insert_external_vehicle("near", &VehicleParams::default(), Landing::on_road(1, 1, 250.0));
        sim.vehicles.get_mut("near").expect("刚插入的车必须在网").speed = 0.0;
        for _ in 0..10 {
            sim.step();
        }
        let expected_ms = 60.0 / 3.6; // 60 km/h 手算成 m/s = 16.666…
        assert_eq!(
            sim.type_max_speed(type_id),
            Some(expected_ms),
            "区内车被 VSL 限到 16.666… m/s（60/3.6）"
        );
    }

    /// BSM 必须带全原版 11 项属性（`ReceivedBsmRecord.java:14`），
    /// 且 `hypot(vx,vy) == speedMs`（本实现 vx/vy 由链速 × 车道纵向角派生）。
    #[test]
    fn bsm_carries_source_attribute_set() {
        let mut net = straight_net(1, 300.0, 1, 0.0);
        net.rsu = Some(crate::network::Rsu {
            name: "RSU_1".to_string(),
            rsu_no: 1,
            x: 0.0,
            y: 0.0,
            radius: 1.0e9,
            road_no: 1,
            enabled: true,
            radio: crate::network::RadioConfig::default(),
        });
        let mut sim = Simulator::new(net, 0.1);
        assert!(sim.try_spawn(0, 1), "前置：投放应成功");
        sim.step();
        let b = sim.vsl.bsms.back().expect("step 后应至少有一条 BSM");
        assert!(b.speed_ms > 0.0, "BSM speed 应 > 0，实得 {}", b.speed_ms);
        assert!(
            (b.vx.hypot(b.vy) - b.speed_ms).abs() < 1e-9,
            "vx/vy 必须与 speedMs 自洽：hypot={} speed={}",
            b.vx.hypot(b.vy),
            b.speed_ms
        );
        assert!(b.heading.is_finite(), "heading 必须有限");
        assert!(b.accel.is_finite(), "accel 必须有限");
        assert_eq!(sim.last_bsm_sequence(), b.sequence);
        assert_eq!(sim.first_available_bsm_sequence(), 1);
    }

    /// `VslControl` 的构造与复位由它自己持有 —— `Default` 的 17 个取值
    /// 必须与 `VslControl` 的字段清单**逐项相同**，`Simulator::reset()` 后本用例断言 8 个
    /// 有状态字段送回默认（`phy_vsl` 由 PHY 用例覆盖）。
    ///
    /// 期望值来源：`Simulator::new_with_config` 的 17 行构造字面量（已整块变成
    /// `VslControl::default()`，见本文件 `impl Default for VslControl`），以及 `Simulator::reset`
    /// 的逐字段复位（旧 `VslControl::reset` API 已移除；现为重建式
    /// `*self = Self::new_with_config(..)`，同样经 `VslControl::default()` ⇒ 复位仍回默认）。字段语义见
    /// `struct VslControl` 的字段注释。另 4 个派生字段（`vsl_zone_edges` /
    /// `vsl_upstream` / `type_max_speed` / `type_base_max_speed`）由 `build_vsl_zone()` 重建，
    /// 故 `reset()` 后只断言 8 个有状态字段回到默认，不断言派生字段（它们在 `reset()` 内已归零、
    /// 随后由 `build_vsl_zone()` 填回）。
    ///
    /// 可失败性（实测）：把 `VslControl::default()` 的 `bsm_first_seq` 改成 `0`（或在 `reset()`
    /// 里显式把该字段写回 `0`）⇒ 本用例红；另把 `reset()` 改回只清 8 个有状态字段之外的部分
    /// 字段（漏 `vsl_latched`）⇒ 本用例红（构造侧 unaffected、复位侧被抓）。
    #[test]
    fn vsl_control_default_equals_a_fresh_round() {
        // ---- 1) 17 个字段的默认值（逐项对照 `VslControl` 的字段清单）----
        let d = VslControl::default();
        assert_eq!(d.rsu_speed_limit_kmh, None, "从未提交目标（`Some(0.0)` 是合法目标，不是默认）");
        assert!(!d.rsu_has_broadcast, "未广播过");
        assert_eq!(d.rsu_last_broadcast_kmh, None, "上一次广播值：未广播即 None");
        assert_eq!(d.last_broadcast_time, 0.0, "上一次广播时刻归零");
        assert!(d.bsms.is_empty(), "BSM 缓存空");
        assert_eq!(d.next_bsm_seq, 0, "已发出条数 0");
        assert_eq!(
            d.bsm_first_seq, 1,
            "空缓存时仍可读取的最早序号是 1（不是 0：`firstAvailableSequence = lastSequence + 1`）"
        );
        assert!(d.vsl_zone_edges.is_empty(), "控制区路段表由 `build_vsl_zone()` 推导");
        assert!(d.vsl_upstream.is_empty(), "上游延伸表同理");
        assert!(d.type_max_speed.is_empty(), "按车型共享上限表由 `build_vsl_zone()` 填");
        assert!(d.type_base_max_speed.is_empty(), "车型原始上限表同理");
        assert!(d.vsl_latched.is_empty(), "latch 表空");
        assert!(d.phy_vsl.is_empty(), "PHY 逐车 VSL 状态表空");
        assert!(d.research_vehicle_vsl_targets.is_empty(), "研究逐车 VSL 请求表空");
        assert!(d.research_vehicle_vsl_active.is_empty(), "研究逐车 VSL 生效表空");
        assert!(!d.sticky_shared_vsl);
        assert!(!d.research_zone_bounded_shared_vsl);

        // ---- 2) 造一个「跑过几步 + 提交过 VSL + 发过 BSM + latch 过」的脏回合 ----
        let mut net = straight_net(1, 300.0, 1, 0.0);
        net.rsu = Some(crate::network::Rsu {
            name: "RSU_1".to_string(),
            rsu_no: 1,
            x: 0.0,
            y: 0.0,
            radius: 1.0e9,
            road_no: 1,
            enabled: true,
            radio: crate::network::RadioConfig::default(),
        });
        let mut sim = Simulator::new(net, 0.1);
        // 本合成网无加速车道 ⇒ 手工声明 VSL 控制区（原版 `zoneProvider.isVslEnabled()`）
        sim.vsl.vsl_zone_edges = vec![1];
        assert!(sim.try_spawn(0, 1), "前置：投放应成功");
        sim.set_rsu_speed_limit(40.0);
        // 第 10 步跨整秒 ⇒ 广播记账 + apply 相位 latch 住区内的车
        for _ in 0..10 {
            sim.step();
        }
        // 前置断言：脏回合确实把 7 个有状态字段推离了默认值（否则下面的断言无意义）
        assert!(sim.vsl.next_bsm_seq > 0, "前置：应已发出 BSM");
        assert!(!sim.vsl.bsms.is_empty(), "前置：BSM 缓存非空");
        assert_eq!(sim.vsl.rsu_speed_limit_kmh, Some(40.0), "前置：目标已提交");
        assert!(sim.vsl.rsu_has_broadcast, "前置：整秒相位应已记账广播");
        assert_eq!(sim.vsl.rsu_last_broadcast_kmh, Some(40.0), "前置：广播值已记");
        assert!(sim.vsl.last_broadcast_time > 0.0, "前置：广播时刻已推进");
        assert!(!sim.vsl.vsl_latched.is_empty(), "前置：区内车应已 latch 住 VSL 限速");

        // ---- 3) `reset()` 后 8 个有状态字段回到 `VslControl::default()` ----
        sim.reset();
        assert!(sim.vsl.bsms.is_empty(), "reset 后 BSM 缓存必须清空");
        assert_eq!(sim.vsl.next_bsm_seq, 0, "reset 后已发出条数归零");
        assert_eq!(sim.vsl.bsm_first_seq, 1, "reset 后首可读序号回到 1（不是 0）");
        assert_eq!(sim.vsl.rsu_speed_limit_kmh, None, "reset 后目标必须清空");
        assert!(!sim.vsl.rsu_has_broadcast, "reset 后广播标志必须清");
        assert_eq!(sim.vsl.rsu_last_broadcast_kmh, None, "reset 后上次广播值必须清");
        assert_eq!(sim.vsl.last_broadcast_time, 0.0, "reset 后广播时刻归零");
        assert!(
            sim.vsl.vsl_latched.is_empty(),
            "reset 后 latch 表必须清空：漏清会让第 2 回合沿用第 1 回合的 VSL 限速（M1 回归）"
        );
        assert!(sim.vsl.research_vehicle_vsl_targets.is_empty(), "reset 后研究请求表必须清空");
        assert!(sim.vsl.research_vehicle_vsl_active.is_empty(), "reset 后研究生效表必须清空");
        assert!(!sim.vsl.sticky_shared_vsl);
        assert!(!sim.vsl.research_zone_bounded_shared_vsl);
    }

    /// `setRsuSpeedLimit` 只记目标，广播记账延到 1 s 相位（源码
    /// `RSUAppLayer.java:104-112` 只写 `targetSpeedLimitKmh`；`:122-131` 在周期任务里写
    /// `lastBroadcastSpeedLimitKmh/lastBroadcastTimeSeconds`），且 `0 km/h` 是**合法目标**。
    #[test]
    fn rsu_speed_limit_broadcast_is_deferred_to_whole_second_phase() {
        let mut sim = Simulator::new(straight_net(1, 300.0, 1, 0.0), 0.1);
        // 本网没有加速车道 ⇒ 手工声明 VSL 控制区（原版 `zoneProvider.isVslEnabled()`）
        sim.vsl.vsl_zone_edges = vec![1];
        assert_eq!(sim.rsu_status().has_target, false, "前置：未提交时 hasTarget=false");

        sim.set_rsu_speed_limit(60.0);
        let st = sim.rsu_status();
        assert!(st.has_target && (st.target_kmh - 60.0).abs() < 1e-12, "目标必须立即记下");
        assert!(
            !st.has_broadcast && st.last_broadcast_kmh == 0.0 && st.last_broadcast_time == 0.0,
            "提交本身**不得**置广播记账"
        );

        // 前 9 步（0.1–0.9 s）不得广播
        for _ in 0..9 {
            sim.step();
        }
        assert_eq!(sim.rsu_status().has_broadcast, false, "0.9 s 时仍未到广播相位");
        // 第 10 步跨整秒 ⇒ 广播记账
        sim.step();
        let st = sim.rsu_status();
        assert!(st.has_broadcast, "整秒相位必须广播");
        assert!(
            (st.last_broadcast_kmh - 60.0).abs() < 1e-12,
            "lastBroadcast 应为 60，实得 {}",
            st.last_broadcast_kmh
        );
        assert!(
            (st.last_broadcast_time - 1.0).abs() < 1e-9,
            "lastBroadcastTime 应为 1.0，实得 {}",
            st.last_broadcast_time
        );

        // 0 km/h 是合法目标（不是「未提交」）
        sim.set_rsu_speed_limit(0.0);
        let st = sim.rsu_status();
        assert!(st.has_target, "0 km/h 必须仍是「已提交」");
        assert_eq!(st.target_kmh, 0.0);

        // reset 清空目标与广播记账
        sim.reset();
        let st = sim.rsu_status();
        assert!(
            !st.has_target
                && st.target_kmh == 0.0
                && !st.has_broadcast
                && st.last_broadcast_kmh == 0.0
                && st.last_broadcast_time == 0.0,
            "reset 后 RSU 状态必须回到未提交"
        );
    }

    /// `rsu_status()` 的读面是**具名字段**（[`RsuStatus`]），不是 5 元组。
    ///
    /// 为什么要有这条：5 元组的第 0 位 `has_target` 与第 2 位 `has_broadcast` **都是 `bool`**，
    /// 位置解构写反时类型检查照样通过 ⇒ `legacy_api` 的 `hasBroadcast` 会被静默错标。
    /// 断言口径 = 逐字段钉死源码态：提交 `Some(0.0)` 后跑过 1 s 相位，五个字段各有期望值，
    /// 且「已提交、未广播」这一中间态让两个 `bool` 取**相反值**（交换赋值即红）。
    #[test]
    fn rsu_status_struct_fields_follow_the_source_state() {
        let mut sim = Simulator::new(straight_net(1, 300.0, 1, 0.0), 0.1);
        // 本网没有加速车道 ⇒ 手工声明 VSL 控制区（原版 `zoneProvider.isVslEnabled()`）
        sim.vsl.vsl_zone_edges = vec![1];

        // 初始：未提交 / 未广播
        let st = sim.rsu_status();
        assert!(!st.has_target, "未提交时 hasTarget=false");
        assert_eq!(st.target_kmh, 0.0, "未提交时目标值取 0.0");
        assert!(!st.has_broadcast, "未广播时 hasBroadcast=false");
        assert_eq!(st.last_broadcast_kmh, 0.0, "未广播时广播值取 0.0");
        assert_eq!(st.last_broadcast_time, 0.0, "未广播时广播时刻取 0.0");

        // 提交 `Some(0.0)`：0 km/h 是**合法目标**（`RSUAppLayer.java:104-112`），且不置广播记账
        sim.set_rsu_speed_limit(0.0);
        let st = sim.rsu_status();
        assert!(st.has_target, "提交后 hasTarget=true（0 km/h 仍是合法目标）");
        assert_eq!(st.target_kmh, 0.0, "目标值逐位等于提交值");
        assert!(!st.has_broadcast, "提交本身不得置广播记账（TD-152）");
        assert_eq!(st.last_broadcast_kmh, 0.0, "未广播时广播值取 0.0");
        assert_eq!(st.last_broadcast_time, 0.0, "未广播时广播时刻取 0.0");

        // 跑过 1 s 相位（10 步 × 0.1 s）⇒ 广播记账（`updateAndBroadcastVsl:122-131`）
        for _ in 0..10 {
            sim.step();
        }
        let st = sim.rsu_status();
        assert!(st.has_target, "广播后目标仍在");
        assert_eq!(st.target_kmh, 0.0, "广播不改目标值");
        assert!(st.has_broadcast, "整秒相位后 hasBroadcast=true");
        assert_eq!(st.last_broadcast_kmh, 0.0, "上次广播值 = 目标 0.0");
        assert!(
            (st.last_broadcast_time - 1.0).abs() < 1e-9,
            "广播时刻应为 1.0，实得 {}",
            st.last_broadcast_time
        );
    }

    /// PHY VSL 夹具：加速车道路段 2 + 静止 RSU(x=60)，默认车型 id=3；可控的 OBU/RSU 电台。
    fn phy_vsl_sim(rsu_tx_power_dbm: f64) -> Simulator {
        phy_vsl_sim_dt(rsu_tx_power_dbm, 0.1)
    }

    fn phy_vsl_sim_dt(rsu_tx_power_dbm: f64, dt: f64) -> Simulator {
        let mut net = vsl_upstream_net();
        net.rsu = Some(Rsu {
            name: "RSU_1".to_string(),
            rsu_no: 1,
            x: 60.0,
            y: 0.0,
            radius: 1000.0,
            road_no: 1,
            enabled: true,
            radio: RadioConfig { tx_power_dbm: rsu_tx_power_dbm, ..RadioConfig::default() },
        });
        let mut cfg = SimConfig::default();
        cfg.wireless_mode = WirelessMode::Phy;
        Simulator::new_with_config(net, dt, &cfg)
    }

    /// 往 PHY VSL 夹具里放一辆静止 OBU 车（`edge=2` 在控制区内，`edge=1,pos<200` 在区外）。
    fn add_phy_obu(sim: &mut Simulator, id: &str, edge: i32, pos: f64) -> i32 {
        let mut params = VehicleParams::default();
        params.norm_speed = 0.0;
        params.desired_speed = 0.0;
        params.obu_radio = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        sim.insert_external_vehicle(id, &params, Landing::on_road(edge, 1, pos));
        if let Some(v) = sim.vehicles.get_mut(id) {
            v.speed = 0.0;
            v.accel = 0.0;
        }
        params.type_id
    }

    fn run_steps(sim: &mut Simulator, n: usize) {
        for _ in 0..n {
            sim.step();
        }
    }

    #[test]
    fn phy_vsl_applies_on_downlink_and_records_broadcast() {
        let mut sim = phy_vsl_sim(100.0);
        let type_id = add_phy_obu(&mut sim, "v1", 2, 50.0);
        sim.set_rsu_speed_limit(60.0);
        assert!(!sim.rsu_status().has_broadcast, "前置：未到 1 s 不广播");
        run_steps(&mut sim, 10);
        let st = sim.rsu_status();
        assert!(st.has_broadcast);
        assert_eq!(st.last_broadcast_kmh, 60.0);
        assert!((st.last_broadcast_time - 1.0).abs() < 1e-9, "整秒广播记账");
        let phy = sim.vsl.phy_vsl.get("v1").expect("下行送达后应有逐车状态");
        assert_eq!(phy.current_vsl_limit_kmh, Some(60.0));
        assert!(phy.active_vsl_source);
        assert_eq!(sim.vsl.type_max_speed.get(&type_id), Some(&(60.0 / 3.6)));
        assert!(sim.vsl_vehicle_state("v1").expect("state").latched);
        assert!(sim.vsl.vsl_latched.is_empty(), "PHY 不写 Ideal 的 latch 表");
        assert_eq!(sim.wireless.pending_vsl_len(), 0, "到达事件应在步末交付");
        assert!(sim.type_max_speed(type_id).is_some());
    }

    #[test]
    fn phy_vsl_downlink_loss_keeps_old_value_then_tx_power_restores_update() {
        let mut sim = phy_vsl_sim(100.0);
        let type_id = add_phy_obu(&mut sim, "v1", 2, 50.0);
        sim.set_rsu_speed_limit(60.0);
        run_steps(&mut sim, 10);
        assert_eq!(sim.vsl.phy_vsl["v1"].current_vsl_limit_kmh, Some(60.0));
        // 只降 RSU 发射功率：下一次广播在灵敏度处丢失，旧值保持。
        sim.test_net_mut().rsu.as_mut().expect("rsu").radio.tx_power_dbm = -100.0;
        sim.set_rsu_speed_limit(80.0);
        run_steps(&mut sim, 10);
        assert_eq!(sim.vsl.phy_vsl["v1"].current_vsl_limit_kmh, Some(60.0), "丢包保持旧值");
        assert_eq!(sim.vsl.type_max_speed.get(&type_id), Some(&(60.0 / 3.6)));
        assert_eq!(sim.rsu_status().last_broadcast_kmh, 80.0, "广播记账与接收无关");
        // 恢复 RSU 功率：下一整秒收到新值并 apply。
        sim.test_net_mut().rsu.as_mut().expect("rsu").radio.tx_power_dbm = 100.0;
        run_steps(&mut sim, 10);
        assert_eq!(sim.vsl.phy_vsl["v1"].current_vsl_limit_kmh, Some(80.0));
        assert_eq!(sim.vsl.type_max_speed.get(&type_id), Some(&(80.0 / 3.6)));
    }

    #[test]
    fn phy_vsl_outside_zone_ignores_then_entering_applies() {
        let mut sim = phy_vsl_sim(100.0);
        let type_id = add_phy_obu(&mut sim, "v1", 1, 50.0); // 上游路段 50 m：区外（上游延伸只到末尾 100 m）
        let base = sim.vsl.type_base_max_speed[&type_id];
        sim.set_rsu_speed_limit(60.0);
        run_steps(&mut sim, 10);
        assert!(sim.vsl.phy_vsl.is_empty(), "区外收到 VSL 不应用");
        assert_eq!(sim.vsl.type_max_speed[&type_id], base, "共享车型上限也不变");
        assert!(sim.rsu_status().has_broadcast, "广播仍发生");
        // 车辆进入控制区（加速车道所在路段 2）→ 下一整秒广播 apply。
        {
            let v = sim.test_vehicles_mut().get_mut("v1").expect("v1");
            v.edge = 2;
            v.pos = 50.0;
            v.speed = 0.0;
        }
        run_steps(&mut sim, 10);
        assert_eq!(sim.vsl.phy_vsl["v1"].current_vsl_limit_kmh, Some(60.0));
    }

    #[test]
    fn phy_vsl_leaving_zone_clears_at_10hz_and_reentry_reapplies() {
        let mut sim = phy_vsl_sim(100.0);
        let type_id = add_phy_obu(&mut sim, "v1", 2, 50.0);
        let base = sim.vsl.type_base_max_speed[&type_id];
        sim.set_rsu_speed_limit(60.0);
        run_steps(&mut sim, 10);
        assert_eq!(sim.vsl.phy_vsl["v1"].current_vsl_limit_kmh, Some(60.0));
        assert_eq!(sim.vsl.type_max_speed[&type_id], 60.0 / 3.6);
        // 离开控制区后只走一步（10 Hz）就清出，不等下一整秒广播。
        {
            let v = sim.test_vehicles_mut().get_mut("v1").expect("v1");
            v.edge = 1;
            v.pos = 10.0;
            v.speed = 0.0;
        }
        run_steps(&mut sim, 2);
        assert!(sim.vsl.phy_vsl.is_empty(), "离开区后 10 Hz 清出");
        assert_eq!(sim.vsl.type_max_speed[&type_id], base, "共享上限恢复");
        assert!(!sim.vsl_vehicle_state("v1").expect("state").latched);
        // 重进控制区 → 下一整秒重收并重新 apply。
        {
            let v = sim.test_vehicles_mut().get_mut("v1").expect("v1");
            v.edge = 2;
            v.pos = 50.0;
            v.speed = 0.0;
        }
        for _ in 0..10 {
            sim.step();
        }
        assert_eq!(sim.vsl.phy_vsl["v1"].current_vsl_limit_kmh, Some(60.0));
        assert_eq!(sim.vsl.type_max_speed[&type_id], 60.0 / 3.6);
    }

    #[test]
    fn phy_vsl_vehicle_exit_prunes_state_and_reset_clears_everything() {
        let mut sim = phy_vsl_sim(100.0);
        let type_id = add_phy_obu(&mut sim, "v1", 2, 50.0);
        sim.set_rsu_speed_limit(60.0);
        run_steps(&mut sim, 10);
        assert_eq!(sim.vsl.phy_vsl.len(), 1);
        assert!(sim.remove_vehicle("v1"), "车辆退出");
        run_steps(&mut sim, 1);
        assert!(sim.vsl.phy_vsl.is_empty(), "退出车的逐车 VSL 状态必须清掉");
        assert_eq!(
            sim.vsl.type_max_speed[&type_id], 60.0 / 3.6,
            "原版 deactivate 不主动 clear 共享车型上限"
        );
        // reset 重建：逐车状态/在途事件/广播记账/车型上限全部归零。
        sim.set_rsu_speed_limit(80.0);
        run_steps(&mut sim, 10);
        sim.reset();
        assert!(sim.vsl.phy_vsl.is_empty());
        assert!(sim.vsl.vsl_latched.is_empty());
        assert_eq!(sim.wireless.pending_vsl_len(), 0);
        assert!(!sim.rsu_status().has_broadcast);
        assert_eq!(sim.type_max_speed(type_id), Some(33.33));
    }

    #[test]
    fn phy_vsl_disabled_rsu_does_not_broadcast_or_apply() {
        let mut net = vsl_upstream_net();
        net.rsu = Some(Rsu {
            name: "RSU_1".to_string(),
            rsu_no: 1,
            x: 60.0,
            y: 0.0,
            radius: 1000.0,
            road_no: 1,
            enabled: false,
            radio: RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() },
        });
        let mut cfg = SimConfig::default();
        cfg.wireless_mode = WirelessMode::Phy;
        let mut sim = Simulator::new_with_config(net, 0.1, &cfg);
        add_phy_obu(&mut sim, "v1", 2, 50.0);
        sim.set_rsu_speed_limit(60.0);
        run_steps(&mut sim, 10);
        assert!(!sim.rsu_status().has_broadcast, "停用 RSU 不广播");
        assert!(sim.vsl.phy_vsl.is_empty(), "停用 RSU 无下行应用");
        assert!(sim.wireless.pending_vsl_len() == 0);
    }

    #[test]
    fn phy_vsl_clear_keeps_other_vehicle_state_but_restores_shared_cap() {
        // 共享开关语义（LiikeSimVslSpeedLimitApplier）：a 出区 clear 恢复车型上限，
        // b 的 currentVslLimit 仍是旧值；下一次同值广播不重新 apply（值未变）⇒ 上限保持恢复态。
        let mut sim = phy_vsl_sim(100.0);
        let type_id = add_phy_obu(&mut sim, "a", 2, 40.0);
        add_phy_obu(&mut sim, "b", 2, 60.0);
        let base = sim.vsl.type_base_max_speed[&type_id];
        sim.set_rsu_speed_limit(60.0);
        run_steps(&mut sim, 10);
        assert_eq!(sim.vsl.phy_vsl["a"].current_vsl_limit_kmh, Some(60.0));
        assert_eq!(sim.vsl.phy_vsl["b"].current_vsl_limit_kmh, Some(60.0));
        assert_eq!(sim.vsl.type_max_speed[&type_id], 60.0 / 3.6);
        {
            let v = sim.test_vehicles_mut().get_mut("a").expect("a");
            v.edge = 1;
            v.pos = 10.0;
            v.speed = 0.0;
        }
        run_steps(&mut sim, 1);
        assert!(!sim.vsl.phy_vsl.contains_key("a"), "a 出区清出");
        assert_eq!(sim.vsl.phy_vsl["b"].current_vsl_limit_kmh, Some(60.0), "b 状态保留");
        assert_eq!(sim.vsl.type_max_speed[&type_id], base, "a clear 恢复共享上限");
        run_steps(&mut sim, 9); // 到 2.0 s 广播：b 同值不重新 apply
        assert_eq!(sim.vsl.phy_vsl["b"].current_vsl_limit_kmh, Some(60.0));
        assert_eq!(sim.vsl.type_max_speed[&type_id], base, "同值广播不写共享上限");
    }

    #[test]
    fn phy_vsl_in_flight_downlink_drops_when_receiver_vehicle_exits() {
        // dt=0.0001 s：VSL 帧时长 0.000139 s > dt ⇒ 1.0 s 广播后事件仍在途。
        let mut sim = phy_vsl_sim_dt(100.0, 0.0001);
        let type_id = add_phy_obu(&mut sim, "v1", 2, 50.0);
        sim.set_rsu_speed_limit(60.0);
        for _ in 0..10_000 {
            sim.step();
        }
        assert_eq!(sim.vsl.phy_vsl.len(), 0, "到达前不得 apply");
        assert_eq!(sim.wireless.pending_vsl_len(), 1, "下行事件在途");
        assert!(sim.remove_vehicle("v1"));
        for _ in 0..5 {
            sim.step();
        }
        assert_eq!(sim.wireless.pending_vsl_len(), 0);
        assert!(sim.vsl.phy_vsl.is_empty(), "接收车退出 ⇒ 到达事件丢弃");
        assert_eq!(sim.type_max_speed(type_id), Some(33.33));
    }

    #[test]
    fn phy_vsl_in_flight_downlink_does_not_hit_reused_id_but_keeps_live_vehicle() {
        // dt=0.0001 s：1.0 s 广播后 VSL 帧仍在途；退出 v1 后立即用同 id 重投新车。
        let mut sim = phy_vsl_sim_dt(100.0, 0.0001);
        let _old_type_id = add_phy_obu(&mut sim, "v1", 2, 50.0);
        let live_type_id = add_phy_obu(&mut sim, "v2", 2, 30.0);
        sim.set_rsu_speed_limit(60.0);
        for _ in 0..10_000 {
            sim.step();
        }
        assert_eq!(sim.vsl.phy_vsl.len(), 0, "到达前不得 apply");
        assert_eq!(sim.wireless.pending_vsl_len(), 2, "两辆接收车各有一条在途事件");
        assert!(sim.remove_vehicle("v1"));
        // 立即重用同一 id 重投（新车实例代号不同、独立车型 4），位置相同也在控制区内。
        let mut params = VehicleParams::default();
        params.type_id = 4;
        params.norm_speed = 0.0;
        params.desired_speed = 0.0;
        params.obu_radio = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
        sim.insert_external_vehicle("v1", &params, Landing::on_road(2, 1, 50.0));
        if let Some(v) = sim.vehicles.get_mut("v1") {
            v.speed = 0.0;
            v.accel = 0.0;
        }
        for _ in 0..5 {
            sim.step();
        }
        assert_eq!(sim.wireless.pending_vsl_len(), 0);
        assert!(!sim.vsl.phy_vsl.contains_key("v1"), "旧指令不得命中重用 id 的新车");
        assert_eq!(
            sim.type_max_speed(4),
            None,
            "新车车型上限不被旧指令污染（独立车型 4 仍无覆盖值）"
        );
        assert_eq!(sim.vsl.phy_vsl["v2"].current_vsl_limit_kmh, Some(60.0), "存活原车仍能接收");
        assert_eq!(sim.type_max_speed(live_type_id), Some(60.0 / 3.6));
    }

    #[test]
    fn phy_vsl_in_flight_downlink_still_delivers_after_rsu_disabled() {
        // 同 Java：发送事件已调度后，接收方存活守卫只看 OBU；RSU 停用不撤回在途消息。
        let mut sim = phy_vsl_sim_dt(100.0, 0.0001);
        let type_id = add_phy_obu(&mut sim, "v1", 2, 50.0);
        sim.set_rsu_speed_limit(60.0);
        for _ in 0..10_000 {
            sim.step();
        }
        assert_eq!(sim.wireless.pending_vsl_len(), 1);
        sim.test_net_mut().rsu.as_mut().expect("rsu").enabled = false;
        for _ in 0..5 {
            sim.step();
        }
        assert_eq!(sim.wireless.pending_vsl_len(), 0);
        assert_eq!(sim.vsl.phy_vsl["v1"].current_vsl_limit_kmh, Some(60.0));
        assert_eq!(sim.type_max_speed(type_id), Some(60.0 / 3.6));
    }
}
