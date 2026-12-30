# 第三阶段候选二 · 分路段差异化限速只读可行性评估（已实施）

日期：2026-12-30。承接 [路线图](roadmap-0.5-to-1.0.md) §0.5.0 第三阶段第 2 项与 [剩余技术债研究方案](remaining-tech-debt-plans-2026-12-30.md) 的扩权候选列表（逐车 VSL 已完成并判 `no_engineering_benefit`）。本文只核对既有源码、测试与文档，**不启动仿真、Java 或训练，不改 `src/`、默认标定、`LS_*` 或协议**；机制选择与是否算“既有权限”仍需用户裁定。

> 2026-12-30 后续：用户批准推进分路段差异化限速并裁定 `setLaneSpeedLimit` 走独立 ADR（[ADR-50](../../reference/adr.md#adr-50)）；已按 [预注册](../../benchmarks/vsl/segment_vsl/PREREGISTRATION.md) 完成 Rust `ideal` 确认矩阵（T-1236），判定 `no_engineering_benefit`，见[报告](../../benchmarks/vsl/segment_vsl/REPORT.md)。

## 源码事实

- **既有协议命令已能写车道限速**：`setLaneSpeedLimit(edgeId, laneId, speedLimit)` 写入 `LaneOverlay.speed_limit`（`src/lane_api.rs`、`src/lane_state.rs`）；成功串为 `设置车道限速成功`，无值域校验，`reset()` 随覆盖层重建清空。它是现有 68 条命令之一，不是新协议。
- **默认只约束自由流**：`Simulator::lane_speed_cap` 取 `min(车道覆盖值或 XML 默认, 共享车型上限)`（`src/sim/vsl.rs`）；`speed_base` 的自由流分支与 `demand.rs` 初始速度使用该 cap；跟驰分支只有在 `LS_FOLLOW_LANE_CAP=1` 时才取 cap，默认关（`src/sim/config.rs`、`src/sim/chain.rs`）。这与原版 `CalculateSpeed` 用车道限速作跟驰 `desSpeed` 的已知差异一致。也就是说，默认模式下该命令只影响自由流，作用对象是整条车道、整段路段，且不像共享 VSL 那样限于固定控制区。
- **现有实验归档未使用该命令做控制**：`benchmarks/vsl/` 现有矩阵使用 `RSU_1` 共享 VSL 或 ADR-43 逐车研究 seam，未发现 `setLaneSpeedLimit` 的控制实验归档。
- **权限边界尚待用户裁定**：既有审计把「分路段差异化限速」列为扩权候选 2，并明确 `setLaneSpeedLimit`「是否算‘现有权限’需用户裁定，不混入现有 VSL 预注册」（见 [现有权限审计](../benchmarks/vsl/EXISTING_PERMISSIONS_AUDIT.md) 与 [剩余技术债研究方案](remaining-tech-debt-plans-2026-12-30.md)）。

## 拟议研究边界（草案，未批准）

- 只做 Rust `ideal`；不改默认路径、默认标定、`LS_*`、既有协议或训练，不运行 Java。优先沿用既有 `setLaneSpeedLimit` 覆盖层；若示例/驱动需要在无 socket 的 Rust 路径里直接调用，需决定是走 `liikesim_rs::protocol` 分派还是新增研究专用 typed seam（后者须另写 ADR）。
- 研究问题：在相同 highM 派生场景与配对种子下，对合流上游路段与匝道施加差异化限速（例如上游降速、合流段/匝道保持或分级限速），相对恒 108 基线及同权限共享 VSL 对照，能否改变上游到达节奏并带来成本收益；护栏沿用路线图（总成本 `C`、出口损失 ≤2%、可测交通响应、仅用决策时状态）。
- 主要待定决策：① `setLaneSpeedLimit` 是否算既有权限（若算，仅需预注册与驱动；若算扩展权限，需独立 ADR）；② 目标路段/车道组合与动作规则（开环脉冲或分区常值）需先用开发样本标定；③ 是否要求跟驰分支也受车道限速（涉及 `LS_FOLLOW_LANE_CAP` 或另立 ADR，默认值不可改）。

## 下一步

用户选定机制并批准后，再按项目流程编写独立 ADR（拟议语义、对照臂、种子、判据、证伪面）与预注册，随后实现观察器/驱动并运行开发样本。未批准前不启动新仿真。
