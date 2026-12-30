# 第三阶段候选三 · 匝道流量控制只读可行性评估（已实施）

日期：2026-12-30。承接 [路线图](roadmap-0.5-to-1.0.md) §0.5.0 第三阶段第 3 项与 [剩余技术债研究方案](remaining-tech-debt-plans-2026-12-30.md) 的扩权候选列表（逐车 VSL 与分路段差异化限速已完成并判 `no_engineering_benefit`）。本文只核对既有源码、测试与文档；**不启动仿真、Java 或训练，不改 `src/`、默认标定、`LS_*` 或协议**；机制选择与是否算“既有权限”仍需用户裁定。

> 2026-12-30 后续：用户在交接后指示继续第三阶段剩余候选。本轮按既有协议 `setLaneOpen` 走独立 ADR（[ADR-51](../../reference/adr.md#adr-51)），已完成 Rust `ideal` 确认矩阵（T-1237），结果见[报告](../../benchmarks/vsl/ramp_control/REPORT.md)。

## 源码事实

- **无专用匝道计量放行 API**：既有 68 条协议命令中没有匝道计量/节流命令；与匝道供给直接相关的既有写命令是 `setLaneOpen(edgeId, laneId, isOpen)`（`src/lane_api.rs`、`src/lane_state.rs`）。它把 `(edge, lane)` 的开闭写入 `LaneOverlay`，`isOpen != 0` 即开，无值域校验（只要求整数值），成功串 `设置车道开闭状态成功`；`getSingleLaneInfo` 的 `isOpen` 回读为整数 `1`/`0`。`reset()` 随覆盖层重建清空。
- **highM 匝道是单车道入口路段**：`runs/highM_decoded.xml` 中 road 5 为 `laneNum=1`、长 150 m，其 `carInput` 三段总量 150+500+150=800 辆（高需求段 λ≈0.278 辆/s；派生 `ramp_pulse` 场景中 λ≈0.832 辆/s）。road 5 没有入向连接器（连接器只有 3→4、5→2、1→2 与 2→3），其唯一出向连接器为 `(5,1)→(2,3)`。
- **关闭入口车道的实际语义是“入口闸门”**：`Simulator::lane_open` 的消费点包括需求投放（`src/sim/demand.rs::pick_spawn_lane`，真 ⇒ 允许从该车道投放、假 ⇒ 本次投放失败并 `deferred += 1`）、换道（`src/sim/lane_change.rs` 对当前车道关闭禁止换出；road 5 仅 1 条车道，无换道可用方向）与下一跳可达性（`src/sim/routing.rs::hop_admissible` 只查**目标**车道开闭）。因此把 `(5,1)` 置为关闭：① 阻止 road 5 新投放，车辆进入入口 `deferred` 等待队列（计入既有 `waiting`）；② **不驱逐**已在 road 5 上的车辆，且它们经 `(5,1)→(2,3)` 继续行驶不受影响；③ 不影响其他路段车道。既有测试覆盖了 `setLaneOpen` 的写入、回读与 `lane_open` 语义（`src/lane_api.rs`、`src/sim/tests.rs`）。
- **放行能力受入口净距约束**：整秒投放时 `entry_clear` 以 `follow::SEEN_DISTANCE = 10 m`（5 m 车长时阈值 15 m）判断入口是否有空位；打开 3 s 至多获得约 3 个整秒投放机会（约 1 辆/s 的量级），因此“开/关闸门”只能在整秒网格上近似节流，不是逐车计量信号灯。默认 `LS_DEMAND_STACK` 关（计数模型），阻断车辆进入 `deferred` 计数；`LS_DEMAND_STACK=1` 的对象栈语义未在本轮使用。

## 拟议研究边界（草案，已按 ADR-51 批准范围执行）

- 只做 Rust `ideal`；不改默认路径、默认标定、`LS_*`、既有协议或训练，不运行 Java。沿用既有 `setLaneOpen` 覆盖层与 `lane_api::dispatch` 驱动，不改 `src/`。
- 研究问题：在相同 highM 四个需求时间结构、新配对种子与相同开环动作窗口下，对匝道入口车道 `(edge=5, lane=1)` 施加周期开/关闸门（120 s 窗口内 4 个周期，每周期关 27 s、开 3 s），相对恒 108 及共享 VSL 同窗口 60 km/h 脉冲，能否通过直接调节匝道供给改善总成本、出口变化与入口等待代价。
- 护栏沿用路线图：总成本 `C`、出口损失 ≤2%、可测交通响应、仅用决策时状态；主比较为 `ramp_gate` 相对 `fixed108`，次级机制比较为 `ramp_gate` 相对 `shared_vsl`。
- 主要待定决策（已由 ADR-51 记录）：① 用既有 `setLaneOpen` 作为匝道开/关闸门（算独立 ADR 的扩展权限，不计入现有权限）；② 不新增研究 seam 或逐车计量 API；③ 侧重点为开环周期闸门的开环对照，不声称闭环策略收益。

## 下一步

按 [ADR-51](../../reference/adr.md#adr-51) 与[预注册](../../benchmarks/vsl/ramp_control/PREREGISTRATION.md) 实现观察器/驱动、运行开发样本与确认矩阵并归档报告。VSL 与匝道协同控制仍按路线图要求等第 2/3 项各自单独验证有收益后再考虑（分路段限速已判 `no_engineering_benefit`）。
