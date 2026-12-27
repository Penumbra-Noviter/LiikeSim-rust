# `ramp_merging` 跨引擎验证预注册 v4 修订说明（T-1148 / ADR-39）

- 状态：**已预注册，未运行正式矩阵**（`preregistered-not-run`）
- 机器预注册：[preregistration_v4.json](ramp_cross_engine/preregistration_v4.json)（v4）
- 样本量设计与 λ 对齐预研：[dev_prestudy_v4.json](ramp_cross_engine/dev_prestudy_v4.json)
- 历史基线：[preregistration_v3.json](ramp_cross_engine/preregistration_v3.json) 与 [RAMP_CROSS_ENGINE_PLAN_V3.md](ramp_cross_engine/RAMP_CROSS_ENGINE_PLAN_V3.md)（**本票未修改**）；v2/v1 同
- 关联契约：ADR-39（v4 采样量修订）、ADR-38（v3 时序修订）、ADR-37；v3 正式报告 [RAMP_CROSS_ENGINE_REPORT_V3.md](RAMP_CROSS_ENGINE_REPORT_V3.md)（verdict=partial）

## 1. 版本与修订日志

| 版本 | 日期 | 来源 | 说明 |
|---|---|---|---|
| v1 | 2026-12-27 | T-1137 / ADR-35 | 冻结 ramp_merging 观测口径、出口 road3、三臂与判定规则 |
| v2 | 2026-12-27 | T-1142 / ADR-37 | 冻结低/临界/高需求三场景、派生哈希、每变体 `max_s`/`end_policy`、G4 未完成车账本 |
| v3 | 2026-12-27 | T-1146 / ADR-38 | 观测窗 180.1→240.1 s（8 窗）；需求/臂/规则沿用 v2，不重选不调参；正式矩阵 verdict=partial |
| v4 | 2026-12-28 | T-1148 / ADR-39 | 仅将 Java 每单元独立重复数 9→49（`r1..r49`）以提高 `(108,90)` 关系检验力；其余全部沿用 v3 |

## 2. 修订原因（已查看 v3 结果披露）

- v3 正式矩阵（T-1147）109/109 有效、G1–G8 全过，**verdict=partial**：`d_low` 方向/排序全匹配；`d_critical`、`d_high` 的 `(108,90)` 主指标关系为 `unresolved`——Rust 3 种子同号判 `v1_faster`，但 Java n=9 的 Welch 95% 区间含 0（无 conflict）。
- 本版在查看 v3 正式结果后另立；v3 预注册/计划/报告保持原样（partial），不改写 v3 结论；不重选需求档位、不改时序/指标/门禁/判定规则、不调参。

## 3. v4 修订（冻结）：Java 样本量 9 → 49

- `runs.java.repeat_labels = ["r1", ..., "r49"]`，`runs.java.n_per_cell = 49`；`runs.total_planned_runs = 468`（Rust 27 + Java 441，G7 复跑另计 1，共 **469 任务**）；`failure_rerun_policy` 与 G2 文本同步为 Java 49 次。
- 样本量依据（`dev_prestudy_v4.json`；基于 v3 正式矩阵 Java n=9 组内均值/方差，`z(n)=|Δmean|/sqrt(sd108²/n+sd90²/n)`）：

| 需求 | Δmean(108−90) s | sd108 / sd90 s | z(9) | z(36) | z(49) | z(64) |
|---|---:|---|---:|---:|---:|---:|
| `d_low` | −0.845 | 0.478 / 0.694 | 3.01 | 6.02 | **7.03** | 8.03 |
| `d_critical` | −0.903 | 1.089 / 1.125 | 1.73 | 3.46 | **4.04** | 4.62 |
| `d_high` | −0.430 | 1.175 / 0.664 | 0.96 | 1.91 | **2.23** | 2.55 |

- 选择规则：取最小候选 n ∈ {36,49,64} 使三需求预测 `|z(n)| > 2.0`（n=36 时 `d_high` 仍临界 1.91；n=49 时 2.23；n=64 余量更大但约 90 分钟）；选 **n=49**（441 Java runs，按 v3 实测 median ~36 s/run、`--jobs 4` 约 70 分钟）。预测仅作设计依据，不保证结果。
- λ 口径对齐预研：Rust-only 27 次（3 需求×3 臂×3 种子，`LS_DEMAND_LAMBDA_2DP=1`）与 v3 记录逐指标对照 **27/27 完全相同**（entered/exits/主指标/区均速差 0）；且不缩小 Java 方差。v4 **不启用**该开关，保持 v3 输入/环境策略。

## 4. 沿用 v3 的冻结项

- 需求档位 `d_low=125` / `d_critical=200` / `d_high=225` 及派生哈希、`end_policy`（low/critical `require_empty`、high `truncate_with_open_ledger`）、`primary` 集合。
- 三臂 108/90/60；Rust 种子 `default/7/17`、G7 复跑 `d_critical × fixed-108 × default`；G7 复跑不计入 n=3。
- 时序 240.1 s / 2401 ticks / 8×30 s 窗；主指标 `mean_network_edge_travel_time_s`（road1/2/3/4 `timeExitVehicleTravelTimeList` 之和 ÷ road3 出口数）、辅助指标与 `zone_mean_speed_ms` 1.0 s 网格 `11..2401 step 10`。
- G1–G8 门禁结构（G2 的 Java 次数除外）与 `invalid/conflict/supported/partial/inconclusive` 判定规则与边界声明；AE/Δ 只描述、不进入判定。

## 5. 运行、锚定与不变式

- 运行前记录 v4 预注册规范化文件 SHA-256 / canonical JSON SHA-256 / git blob，运行后重读一致；运行后不得修改 v4，发现口径缺陷须另起版本并记录已查看数据。
- 正式矩阵 = 9 单元 ×（Rust 3 种子 + Java 49 次独立重复）+ 1 个 G7 复跑 = **469 任务**；失败按预注册规则重跑整个受影响单元并保留旧 attempt 为 `superseded`。
- 不变式：v1/v2/v3 预注册与计划文件未改；canonical 网络与派生哈希规则未变；不改 `src/`、GUI、默认标定、`LS_*`、`Cargo.*`、highM 旧链；不声称两引擎数值等价或 7 项轨迹验收。
- 报告：`benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V4.md`（v4 正式结果）；v3 报告及 partial 结论保持历史记录。
