# `signal_corridor` 合成路网预注册 v7

- 机器校验：`python benchmarks/model_validation/synthetic/v7/check.py --check`
- [Rust-only smoke](../matrix/SMOKE_V7_REPORT.md) 已通过；[正式矩阵](../matrix/FORMAL_V7_REPORT.md) 的 18 个会话全部清空，判定为 **`supported`**。
- 设计依据：[剩余技术债研究方案](../../../../research/remaining-tech-debt-plans-2026-12-30.md)（TD-347）
- 关联：v1 保持只读，不改网络/需求/三臂/控制时刻；新版只扩展相位观测与逐周期判定

## 研究问题

v1 基线 r2 的恢复窗 `(225.1,240.0]` 下游支路穿越为 0。逐车记录显示 `6_213_1` 在 213.0 s
进入路段 6、224.0 s 穿越（被换相后 5 s 剔除区排除），`6_238_1` 238.0 s 才进入路段 6、
265.2 s 在下一周期穿越；旧窗零穿越是无车可放行，不是信号未恢复。v7 把恢复判定改为逐周期
可放行/晚到/有车未放行分类，并补全 360 s 相位观测与 offset10 恢复服务判据。

## 冻结配置

- 网络 `networks/signal_corridor.xml`、三入口各 volume 40（0–240 s）、三臂
  `baseline`/`control`/`offset10`、20 s 两相位、360 s / 0.1 s、t=80 s `setCurrentPhaseId(2,2)`、
  t=200 s 恢复 `setCurrentPhaseId(2,1)` 与 offset10 派生网 +10 s 与 v1 相同。
- 相位观测扩至 `first_tick=10, last_tick=3600, step_ticks=10`（全 360 s 逐秒）。
- Java 独立进程 `r1..r5`，每臂 5 次 = 15 个 Java 会话 + 3 个 Rust 会话 = `protocol_sessions=18`；
  `reruns=0`；固定跑完计划会话。
- 逐周期字段：`run.corridor_cycles` 按 `(40k, 40k+40]` s（`k=0..8`）记录每节点实际绿灯区间、
  每 link 的穿越归属（绿灯内或绿灯结束后 `connector_lag_ticks=50` 内归最近绿灯，否则记
  `red_crossings_outside_lag`）、`waiting_at_green_start`/`arrived_during_green`/`late_arrivals`
  （`min_clear_ticks`：1→2 50、2→3 150、4→5 50、6→7 50）、`eligible_for_release`、
  `unserved_eligible` 与 `service_status`（`served`/`no_demand`/`no_eligible_vehicle`/
  `vehicle_not_released`/`observation_insufficient`）；`vehicle_ledger` 追加 `edge_visits`。
- 恢复判定：`recovery_cycles=[5,6,7]`，`recovery_horizon_ticks=[2001,3200]`；保留 v1 的
  routes/clock/events/progression/pre-unchanged 与旧恢复窗 legacy 报告（旧窗不得迁入 224.0 s）。
  `recovery_phase_ok` 核对恢复期相位与预注册期望一致；`recovery_service_ok` 要求 Cycle 5–7
  不存在 `vehicle_not_released`/`observation_insufficient`/`red_crossings_outside_lag`；
  `offset10` 纳入 `offset10_recovery_service` 与 `offset10_recovery_phase`。
- Java 组级判定：全部结构/相位/事件/恢复服务通过且至少 1 个 Java 重复在 Cycle 5–7 下游支路
  6→7 出现 eligible 需求 → `supported`；部分失败或恢复需求不足 → `inconclusive`；
  Rust 失败或全部有需求 Java 重复失败 → `not_supported`；完整性失败 → `invalid`。

## 证伪条件

- 任一完整性字段（`corridor_cycles`/`edge_visits`/全 360 s 相位网格）缺失 → `invalid`。
- 若旧恢复窗 `(225.1,240.0]` 计数仍为 0 而周期表显示 Cycle 5/6 已服务（如 r2 夹具），
  新判定应通过且旧窗报告保留原值，不将 224.0 s 迁入旧窗。
- 存在 eligible 却无归入该绿灯的穿越 → `vehicle_not_released` 不通过；只有晚到或无车不得
  误判为信号未恢复；全部 Java 重复均无恢复需求 → `inconclusive`（不空过）。

## 运行契约

```text
python -m benchmarks.model_validation.synthetic.matrix.run --mode smoke --version v7 --profile signal_corridor --out runs/synthetic_v7_rust_smoke
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v7_rust_smoke
```

正式 Java 矩阵需用户明确授权后另跑（`--mode formal --confirm-formal --version v7`）。结论只适用于该
走廊与冻结时序，只判结构/相位/恢复方向，不声称数值等价或外推 highM 验收带。
