# `ramp_merging` 跨引擎验证预注册 v2 修订说明（T-1142 / ADR-37）

- 状态：**已预注册，未运行正式矩阵**（`preregistered-not-run`）
- 机器预注册：[preregistration_v2.json](ramp_cross_engine/preregistration_v2.json)（v2；T-1143/T-1144 消费）
- 开发预研记录：[dev_prestudy_v2.json](ramp_cross_engine/dev_prestudy_v2.json)（Rust-only 固定网格原始结果摘要与派生哈希）
- 历史基线：[preregistration.json](ramp_cross_engine/preregistration.json)（v1，**本票未修改**）与 [RAMP_CROSS_ENGINE_PLAN.md](RAMP_CROSS_ENGINE_PLAN.md)
- 关联契约：ADR-37（V0.4.0 通用化与指标三分级）、路线图 `research/v040-cross-network-experiment-roadmap-2026-12-27.md` §4

## 1. 版本与修订日志

| 版本 | 日期 | 来源 | 说明 |
|---|---|---|---|
| v1 | 2026-12-27 | T-1137 / ADR-35 | 冻结 ramp_merging 观测口径、出口 road3、三臂与判定规则 |
| v2 | 2026-12-27 | T-1142 / ADR-37 | 冻结低/临界/高需求三场景、派生网络哈希、每变体 `max_s`/`end_policy`；临界档仅由 Rust-only 固定网格开发预研按预注册规则选出；G4 引入未完成车账本；v1 必需字段与主指标公式保持不变 |

## 2. 三需求场景（冻结）

| id | 角色 | pct | volumes(road1/road4) | wrapper SHA-256 | decoded SHA-256 | max_s | max_ticks | end_policy | primary |
|---|---|---:|---|---|---|---:|---:|---|---|
| `d_low` | low | 125 | 63 / 38 | `c083f159…a881` | `261f7358…5fa3` | 180.1 | 1801 | `require_empty` | true |
| `d_critical` | critical | 200 | 100 / 60 | `184421cd…6aec` | `2a340e20…ea9c` | 180.1 | 1801 | `require_empty` | true |
| `d_high` | high | 225 | 113 / 68 | `15844866…6ad9` | `687227f6…0e17` | 180.1 | 1801 | `truncate_with_open_ledger` | false |

- 卷值公式：`(volume * pct + 50) // 100`（canonical 卷值 road1=50、road4=30）；只替换两条 `carInput.volume`，其余字节不变；完整哈希见 v2 JSON。
- `d_high` 为截断压力辅助需求（`primary=false`），仅它允许 `truncate_with_open_ledger`；`d_low`/`d_critical` 必须期末清空。仅 `primary=true` 需求参与主判定。

## 3. 开发预研协议与规则（先于结果冻结于 `dev_prestudy_v2.json`）

- 固定网格 pct：`[25, 50, 75, 100, 125, 150, 175, 200, 225, 250, 300]`；仅 Rust 参考臂 `fixed-108`、`LS_SEED=default`（仅设 `LS_DEMAND_SEED=default`）、v1 时序 0.1 s/180.1 s/1801 ticks、canonical 网络；每网格点一次；不读取正式跨引擎或 Java 结果（`formal_results_used=false`、`java_results_read=false`）。
- 统一账本守恒：`entered + present_start == exits(road3) + present_end`（0.1 s 采样账本）；清空点另需 `remaining_end == 0` 且 `exports(1)+exports(4)==exports(2)==exports(3)>0`。
- 选择规则：`critical` = 可清空网格点中 pct 最大者；`high` = pct 大于 critical 且 `remaining_end > 0` 的最小 pct；`low` = 低于 critical、可清空且 `mean_vehicles <= 0.5 * mean_vehicles(critical)` 的候选最大 pct（无候选退回最接近 50% 的清空点）。
- 执行时发现初始 `eligible` 谓词误把截断点排除，已按工单账本规则修正并记入 `dev_prestudy_v2.json` 的 `protocol_amendments`；网格未重跑、判据/阈值未变。

| pct | volumes | remaining_end | last_exit_tick | mean_vehicles | mean / zone speed (m/s) | ledger_ok |
|---:|---|---:|---:|---:|---|---|
| 25 | 13 / 8 | 0 | 983 | 1.510 | 28.05 / 29.34 | true |
| 50 | 25 / 15 | 0 | 1133 | 2.748 | 28.49 / 29.52 | true |
| 75 | 38 / 23 | 0 | 1154 | 4.321 | 27.91 / 28.28 | true |
| 100 | 50 / 30 | 0 | 1141 | 5.377 | 27.16 / 27.01 | true |
| 125 | 63 / 38 | 0 | 1154 | 7.384 | 25.51 / 25.04 | true |
| 150 | 75 / 45 | 0 | 1216 | 10.508 | 21.98 / 20.32 | true |
| 175 | 88 / 53 | 0 | 1327 | 12.559 | 20.83 / 19.68 | true |
| 200 | 100 / 60 | 0 | 1681 | 17.853 | 17.94 / 16.13 | true |
| 225 | 113 / 68 | 2 | 1798 | 19.552 | 18.14 / 16.52 | true |
| 250 | 125 / 75 | 9 | 1797 | 21.718 | 17.17 / 15.65 | true |
| 300 | 150 / 90 | 9 | 1788 | 26.329 | 15.76 / 14.25 | true |

- 结果：`low=125`、`critical=200`、`high=225`（阈值 `0.5×17.853=8.926`，低档候选最大 pct=125）；`critical` 期末清空、`high` 期末剩 2 辆且账本自洽。

## 4. 与 v1 的差异与不变式

- **差异**：(1) 需求由 d100/d75/d125 改为 d_low/d_critical/d_high（仍 3 需求 × 3 臂 = 9 单元）；(2) 每需求冻结 `max_s=180.1`、`max_ticks=1801`、`end_policy`；(3) `d_high` 允许截断并以未完成车账本校验（不套用 v1 `remaining=0` 硬门）；(4) G7 复现单元改为 `d_critical × fixed-108`（default 种子，2 次，不计入 n=3）；(5) 新增 `scenario_selection`、`three_tier` 指标分级与 `primary` 标志语义/D_valid 规则。
- **不变式**：v1 文件 `preregistration.json` 与 `RAMP_CROSS_ENGINE_PLAN.md` 未改；canonical 网络与派生哈希规则未变；主指标仍为 road1/2/3/4 的 `timeExitVehicleTravelTimeList` 之和 ÷ road3 出口数；时序/窗口/三臂/种子/Java n=9 不变；不改默认标定、不新增 `LS_*`、`Cargo.*` 零 diff；v2 运行后不可修改，不声称两引擎数值等价或 7 项轨迹带。
