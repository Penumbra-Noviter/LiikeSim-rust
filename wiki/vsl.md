# VSL（可变限速）语义与实现（CODE_WIKI §5 分卷）

> 自 `CODE_WIKI.md` 分卷（2026-12-15；为满足文档单体 ≤100 KB 阈值）。

---

## 5. VSL（可变限速）语义与实现

这是本项目**最容易做错**的一处（源码 + 字节码 + 双端实测三重证据）：

1. **后端**：`config.properties` 里 `VSL.backend=liikeSim`（`drivingClock` 那行是注释），
   所以走 `LiikeSimVslSpeedLimitApplier` → `VehicleInterface.changeVehicleSpeedLimit`。
2. **写入对象是「按车型共享」的 `VehicleType.maxSpeed`**，不是逐车：
   `vehicleDto.getVehicleType().setMaxSpeed(limit/3.6)`。本路网只有 `家用小轿车`(id=3)，
   所以**一辆车 apply 会影响全路网同车型所有车**。
3. **只有自由流被限速**：`CalculateSpeed` 的自由流分支用
   `freeSpeed(veh, min(车道限速, maxSpeed), 车道限速)`；而跟驰分支的速度上限走
   `maxNextSpeed → getMaxSpeedCopy()`。**`maxSpeedCopy` 只在构造时从 XML `maxSpeed` 赋值一次，
   `setMaxSpeed` 不会改它**（字节码核实：`setMaxSpeedCopy` 全 jar 只在 `VehicleType` 内部出现）
   → 跟驰中的车可以跑到 33.33 m/s，不受限速约束。
4. **控制区**：`LiikeSimVslZoneProvider.isInControlZone` = 「加速车道所在路段整幅路面
   + 上游 100 m 延伸」的 Shape（`VehicleInterface.getMergeAreas` +
   `createUpstreamExtension(..., 100.0)`）。本路网 = 路段 3 全部 + 路段 2 末尾 100 m。
5. **进区 apply、出区 clear 的共享开关**：RSU 每 1 s 广播 `VSL_UPSTREAM:<kmh>:<start>:<end>`，
   而 `OBUAppLayer.checkAndClearExpiredVsl` 挂在 **10 Hz** 的 BSM 定时器上。
   apply 机会是 clear 的 1/10，所以这个共享值大部分时间是「已复原」状态。
   **提交与广播是两件事（批次 91 / TD-152）**：`setRsuSpeedLimit` 只写 `targetSpeedLimitKmh`
   （源码 `RSUAppLayer.java:104-112`），`lastBroadcastSpeedLimitKmh/lastBroadcastTimeSeconds`
   只在 1 s 周期的 `updateAndBroadcastVsl:122-131` 写 ⇒ 本实现 `set_rsu_speed_limit` 只记账目标，
   `update_vsl_switch` 在整秒相位置 `rsu_has_broadcast` 并推进时间。**`targetSpeedLimitKmh = 0`
   是合法目标**（`is_some` 判「已提交」，不是 `> 0`）。
6. **没有**密度反算控制器、**没有**限幅、**没有**变化率限制：`VSL.rhoTarget`、`speedGain`、
   `baseFreeKmh`、`minSpeedLimitKmh`、`maxSpeedLimitKmh`、`maxSpeedChangeKmhPerSecond`、
   `baseMinKmh`、`densityFilterTimeConstant` 这些键在**字节码里 0 个引用类**（死配置）。

**实测（`tools/vsl_probe.py`，40 km/h = 11.11 m/s，控制区内车辆样本）**：

| 指标 | 原版 A 段（无限速） | 原版 B 段（限速后） | Rust A 段 | Rust B 段 |
|---|---|---|---|---|
| 区内平均速度 (m/s) | 28.61 | 18.90 | 28.94 | 17.50 |
| 区内 p90 | 30.00 | **29.36** | 30.00 | 26.05 |
| 区内最大 | 30.00 | 30.00 | 32.53 | 32.93 |
| **区内超过限速的样本占比** | 1.000 | **0.804** | 1.000 | **0.789** |
| 区外平均速度 (m/s) | 28.32 | 23.67 | 29.36 | 23.11 |

→ 原版的限速**只有约 20% 的样本真正被压到限速以下**（这就是以往实验里
「约束臂机制上离开了 108 但物理上几乎无效」的原因）。本实现复刻了这套共享开关
（`update_vsl_switch`），超限比例 0.789 对 0.804。

> 早期版本把限速当成「对所有车全程硬压」，会把区内速度压到 6.5 m/s、超限比例 0，
> 相当于给了 RL 智能体远大于原版的控速权限——已修正。**改 VSL 前必读本节。**

## PHY 模式（T-997，批次 226；ADR-30）

`LS_WIRELESS_MODE=phy` 时，上表的「进区 apply / 出区 clear」共享开关改由下行消息驱动，
逐车状态放在 `VslControl.phy_vsl`（与 Ideal 的 `vsl_latched` 分开；`vsl_vehicle_state.latched`
在 PHY/PhyMac 报告 `currentVslLimit.is_some()`，Ideal 仍读 `vsl_latched`）：

- RSU 在整秒广播相位发 `VSL_UPSTREAM:<limit>:800.0:1750.0`（帧长 = `msg 字节 + 54 + 20`，
  单位 bit），经与上行 BSM 同一传播/灵敏度/SIR 链（发送=RSU 电台、接收=OBU 电台；到达 =
  生成 + `d/c` + 帧长/RSU.phyRate）形成到达事件。
- OBU 到达时在控制区且限速值变化才 apply（写共享 `VehicleType.maxSpeed`）；同值不重写；
  区外收到或 10 Hz 离开区则 clear（恢复 `type_base_max_speed`）。丢包保持旧值。
  **已知后果（Java 原版共享开关如此）**：同车型一车 clear 恢复共享上限后，另一车仍持有
  `currentVslLimit`，但同值广播不重写共享表 ⇒ 其 VSL 实际失效直到值变化；
  `OBUAppLayer.java:54-60` + `LiikeSimVslSpeedLimitApplier.clear`，多车测试已锁定。
- 沿用本实现整秒广播格点与生成时刻快照求值；不含 MAC 退避/重叠干扰/多 RSU（M3+）。

源码依据与边界见 [ADR-30](../reference/adr-25-39.md#adr-30)；测试与实测见 `DEV_LOG.md` 批次 226。

## PhyMac 模式（M3 / T-1013，批次 229；ADR-31）

`LS_WIRELESS_MODE=phy_mac` 时 VSL 仍走 `VslControl.phy_vsl`（与 `phy` 同一 apply/clear 语义，
实现体 `deliver_vsl_message` 与 `deliver_vsl_downlink` 共用），但触发与传输改由 M3 事件驱动：

- **RSU 1 Hz**：`EventKind::RsuVsl` → 目标限速存在且 VSL 有效区非空才入队广播 DATA 帧
  （帧长 `vsl_frame_bits(target)`；payload `AppContent::Vsl{limit_kmh}`），并在入队时记录
  `rsu_has_broadcast` / `rsu_last_broadcast_kmh` / `last_broadcast_time`（由
  `Simulator::advance_wireless_mac_events` 步末排空 outbox 回写，时刻 = 入队 tick）。
- **传输**：共享信道 + MAC DIFS/退避（固定 6e6 duration；`energyDetectionThreshold_dBm=0.0`
  源码事实）；SIR 通过后 `NetworkLayer` 按 `(src, seq)` 去重再交 `deliver_vsl_message`。
- **OBU 10 Hz 清出**：由该 OBU 的 `EventKind::ObuBsm` 拍触发 `checkAndClearExpiredVsl`
  （出区且持有效限速才清；车辆离网/不再装 OBU 时只丢弃逐车状态，不主动恢复共享车型上限）。
- **诊断读表（2026-12-27 复核修订，T-1100）**：`vsl_vehicle_state(s).latched` 在 `phy` 与
  `phy_mac` 均读 `phy_vsl` 的 `current_vsl_limit_kmh.is_some()`，`ideal` 读 `vsl_latched`；
  `is_phy()` 仍只代表 `phy`，不为诊断扩大其含义。
- **VSL 下行前提与显式目标对照**：未提交目标（`rsu_speed_limit_kmh=None`）时 RSU 不广播 VSL，
  此时 `rx_delivered_obu_vsl=0` 是前提不满足，不是下行不可达的根因证据（原始无目标结果保留）。
  显式目标对照见 `benchmarks/wireless/REPORT.md` ④：无目标为零，显式目标才产生广播与交付；
  数字、累计口径与交付≠生效的说明以该表为唯一处。没有接收机会时记「不适用」。
  `energyDetectionThreshold_dBm=0.0` 等源码事实仍保留，但不再据此推断真实步进下行必败。

源码依据与边界见 [ADR-31](../reference/adr-25-39.md#adr-31)；测试与实测见 `DEV_LOG.md` 批次 229。

## 研究专用 seam（ADR-43，非默认路径）

下列 typed seam 只在 Rust `ideal` 开发样本启用，默认关闭、不进协议、不新增 `LS_*`，`reset()` 随 `VslControl` 重建清除；默认共享 VSL 行为不变：

- `try_set_research_vehicle_vsl_limit` / `research_vehicle_vsl_limit`：逐车请求表与生效表；车辆在控制区内按整秒相位获得上限，离开控制区按步清除，不写 `type_max_speed`。逐车上限只进入自由流分支。
- `enable_research_sticky_shared_vsl`：跳过出区时的车型表恢复；出区仍清本车 latch，首次限速及后续写入仍由 RSU 整秒进区逻辑决定。
- `enable_research_zone_bounded_shared_vsl`：共享表写入/恢复/整秒应用不变，速度链读取时区外车辆回退 `type_base_max_speed`；`chain.rs`、`lane_change.rs`、`demand.rs` 共用 `vehicle_lane_speed_cap`。默认开关为 false，默认路径仍直接读 `lane_speed_cap`。

授权边界、单因素对照口径与开发样本结果见 [ADR-43](../reference/adr.md#adr-43) 与 `DEV_LOG.md` 批次 319–323。
