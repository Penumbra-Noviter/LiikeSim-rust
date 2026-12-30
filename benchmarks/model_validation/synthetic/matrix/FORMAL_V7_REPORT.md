# 双路口走廊 v7 正式矩阵

**判定为 `supported`。** [v7 预注册](../v7/PLAN.md)（摘要 `fecedb1081e9534432a2c3b9bf338abf6f9473617bab1a1244c4036872c5efc4`）沿用 v1 网络、需求、360 s 时序、三臂与 t=80/200 s `setCurrentPhaseId` 控制事件，将相位观测扩至 10–3600 ticks，并以逐周期（Cycle 0–8）绿灯区间、可放行/晚到/未放行分类和 Cycle 5–7 恢复服务替代旧 15 s 恢复窗单独门禁；旧窗只保留为 legacy 报告，不把 224.0 s 迁入旧窗。Rust 3 个会话与 Java 15 个独立 JVM 会话全部清空，五项完整性检查与 40 项行为/静态检查全通过。

## 结果摘要

- 三臂（baseline/control/offset10）Rust 会话均 125 进入 / 125 驶出 / 期末 0，OD 为 `1->3: 42`、`4->5: 35`、`6->7: 48`；Java 五次重复各臂进入量 98–140，三条 OD 均命中且守恒闭合。
- 15 个 Java 会话的 10–3600 ticks × 2 节点相位均与预注册期望逐秒一致；`offset10` 下游相位转换相对 baseline 精确偏移 +100 ticks，恢复期相位同步恢复。
- Cycle 5–7 恢复服务：所有重复的四条 link 状态仅出现 `served` / `no_demand`，无 `vehicle_not_released` / `observation_insufficient` / `red_crossings_outside_lag`；至少 1 个 Java 重复在 Cycle 5–7 下游支路 6→7 观测到 eligible 需求（实际 5 个均有），`java_recovery_demand_observed` 全为真。
- Rust 控制前车辆轨迹逐车不变（`rust_pre_unchanged`），同周期接续仅在 control 臂出现；Java 五次重复的 routes/clock/events/progression/recovery 检查全部通过。

## 证据与复核

- 运行时间 2026-12-30T07:43:53Z → 07:59:41Z；两个基线 `traj_diag` 与 [Rust 预研](SMOKE_V7_REPORT.md) 一致（2,772,575 B，`36046bf5…`）。输入前后一致（`inputs_unchanged=true`）。
- 首轮矩阵执行时组级结果合并遗漏 `static`/Rust 检查键导致 `decide` 判 `invalid`；修正矩阵组级记录合并后以 `--resume` 从既有 18 个密封会话离线重算（未重跑 Java），随后 `--verify` 通过（`ok=true`、`archive_only_ok=true`）。
- 原始密封记录保存在本机 `runs/synthetic_v7_formal/`，未纳入 Git；v1–v5 资产保持只读。

```text
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v7_formal
```

`supported` 只适用于该双路口走廊与冻结时序，表示结构、相位、逐周期恢复服务一致，不表示两引擎数值等价，也不外推 highM 七项轨迹验收带。
