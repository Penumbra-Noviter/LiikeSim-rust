# `ramp_merging` 跨引擎验证预注册 v3 修订说明（T-1146 / ADR-38）

- 状态：**已预注册，未运行正式矩阵**（`preregistered-not-run`）
- 机器预注册：[preregistration_v3.json](ramp_cross_engine/preregistration_v3.json)（v3）
- 时序可行性预研：[dev_prestudy_v3.json](ramp_cross_engine/dev_prestudy_v3.json)（Rust-only T=240.1 s）
- 历史基线：[preregistration_v2.json](ramp_cross_engine/preregistration_v2.json) 与 [RAMP_CROSS_ENGINE_PLAN_V2.md](ramp_cross_engine/RAMP_CROSS_ENGINE_PLAN_V2.md)（**本票未修改**）；v1 同
- 关联契约：ADR-38（v3 时序修订）、ADR-37（V0.4.0 通用化与指标三分级）；v2 正式报告 [RAMP_CROSS_ENGINE_REPORT.md](RAMP_CROSS_ENGINE_REPORT.md)（verdict=invalid）

## 1. 版本与修订日志

| 版本 | 日期 | 来源 | 说明 |
|---|---|---|---|
| v1 | 2026-12-27 | T-1137 / ADR-35 | 冻结 ramp_merging 观测口径、出口 road3、三臂与判定规则 |
| v2 | 2026-12-27 | T-1142 / ADR-37 | 冻结低/临界/高需求三场景、派生哈希、每变体 `max_s`/`end_policy`、G4 未完成车账本 |
| v3 | 2026-12-27 | T-1146 / ADR-38 | 仅观测窗 180.1 s → 240.1 s（6→8 个 30 s 窗）；需求/臂/种子/主指标/门禁/判定沿用 v2；不重选需求、不调参 |

## 2. 修订原因（已查看 v2 结果披露）

- v2 正式矩阵 109/109 任务有效但总体 **verdict=invalid**：主需求 `d_critical`（`require_empty`）在 `fixed-60` 期末未清空（Rust 3 种子各剩 5 辆；Java `r7` 剩 1 辆），G4 失败；按 v2 规则 invalid 优先，方向/排序分支不执行。
- 根因：临界档 200% 由 `fixed-108` 参考臂预研选出（v2 下清空），未覆盖 `fixed-60` 更低限速导致的更长行程与更低通行能力。
- 本版在查看 v2 正式结果后另立；v2 预注册与报告保持原样（invalid），不把 v2 结果改写成通过，也不用 v2 正式结果反选需求或调参。

## 3. v3 时序（冻结）

- `time_step = 0.1 s`；总长 **240.1 s / 2401 ticks**；无预热，tick 1（0.1 s）激活并起控，协议不变。
- 观测期 `(0.1, 240.1]` = tick 2..2401，8 个 30 s 窗：

| 窗 | 区间 s | tick（含首尾） |
|---:|---|---|
| 1 | (0.1, 30.1] | 2..301 |
| 2 | (30.1, 60.1] | 302..601 |
| 3 | (60.1, 90.1] | 602..901 |
| 4 | (90.1, 120.1] | 902..1201 |
| 5 | (120.1, 150.1] | 1202..1501 |
| 6 | (150.1, 180.1] | 1502..1801 |
| 7 | (180.1, 210.1] | 1802..2101 |
| 8 | (210.1, 240.1] | 2102..2401 |

- 每需求 `max_s=240.1`、`max_ticks=2401`；`end_policy` 沿用 v2：`d_low`/`d_critical` `require_empty`，`d_high` `truncate_with_open_ledger`。
- `zone_mean_speed_ms` 的 1.0 s 网格随观测期末延到 `k=1..240`（`t_k=0.1+1.0k`，1.1..240.1 s；ticks `11..2401 step 10`）；其余采样与公式不变。

## 4. 不变的冻结项

- 需求档位 `low=125` / `critical=200` / `high=225` 及其 volumes/派生网络哈希（逐个沿用 v2，不重选）；三臂 108/90/60；Rust 种子 `default/7/17`、Java 9 次独立重复（`r1`–`r9`）、G7 复跑 `d_critical × fixed-108 × default`。
- 主指标 `mean_network_edge_travel_time_s`（road1/2/3/4 `timeExitVehicleTravelTimeList` 之和 ÷ road3 出口数）、辅助指标与三分级；G1–G8 门禁结构；`invalid/conflict/supported/partial/inconclusive` 判定规则与边界声明。
- 需求 λ 两位小数差异、Java 种子不可控等 v2 已知差异处理不变。

## 5. 时序修订可行性预研（Rust-only，先于正式结果）

- 范围：3 需求 × 3 臂默认种子各 1 次（9 次）+ `d_critical × fixed-60` 追加种子 7、17（2 次）= 11 次；全部 `valid`、账本闭合、`remaining_end=0`。
- `d_critical × fixed-60` 末次出口 tick：default **1891**、7 **1886**、17 **1898**（≤2401，余量 ≥50 s）。
- 9 格默认种子最大末次出口 tick **2009**（`d_high × fixed-60`），距 2401 余量 392 ticks（39.2 s）。
- 预研只验证 T=240.1 清空可行性；不重选需求档位、不使用正式跨引擎或 Java 结果、不调参。

## 6. 运行、锚定与不变式

- 运行前记录 v3 预注册规范化文件 SHA-256 / canonical JSON SHA-256 / git blob，运行后重读一致；运行后不得修改 v3，发现口径缺陷须另起版本并记录已查看数据。
- 正式矩阵 = 9 单元 ×（Rust 3 种子 + Java 9 重复）+ 1 个 G7 复跑 = **109 任务**；失败按 v2 失败重跑规则重跑整个受影响单元并保留旧 attempt 为 `superseded`。
- 不变式：v1/v2 预注册与计划文件未改；canonical 网络与派生哈希规则未变；不改 `src/`、GUI、默认标定、`LS_*`、`Cargo.*`、highM 旧链；不声称两引擎数值等价或 7 项轨迹验收。
- 报告：`benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V3.md`（v3 正式结果）；v2 报告及 invalid 结论保持历史记录。
