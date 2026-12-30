# `ramp_merging` 离线 TOST 等价可行性核算（TD-356 / T-1270）

日期：2026-12-31。基线：`c9e1ee7`。本文为**事后探索性开发样本核算**：只读本机 `runs/v040_formal_v4/metrics_by_run.csv`，不启动仿真、Java 或训练，不作确认性判定，不改变 TD-356 候选状态、触发条件或既有 `ramp_merging` 预注册与验收带。

## 范围与依据

- 依据：`research/remaining-tech-debt-plans-2026-12-30.md` §TD-356、`TECH_DEBT.md` TD-356、`benchmarks/model_validation/ramp_cross_engine/preregistration_v4.json`。
- 数据：`runs/v040_formal_v4/metrics_by_run.csv`（v4 正式矩阵，469 行）。剔除 1 条 G7 复跑（`rerun=True`）后为 9 单元 ×（Rust 3 种子 + Java 49 独立重复）= 468 条。
- 主指标：`mean_network_edge_travel_time_s`（roads 1–4 出口行程时长和 ÷ road3 出口数）；v4 预注册声明 `connector_time_included=false`，即连接器时间不计入。次要指标 `zone_mean_speed_ms`（1.1–240.1 s、`isTransfer` 样本排除）只作描述。
- 口径核对：读取时核对 `status=valid`、`conservation_ok`、预注册 `end_policy`（`d_low`/`d_critical` 为 `require_empty`，截断或剩余车辆会拒绝；仅 `d_high` 允许开放账本截断）与每个单元两引擎样本数完整；允许的开放账本截断单独列出，不作为等价性证据。

## 方法（先定后算）

- 差值：`Δ = mean(Rust) − mean(Java)`，两引擎为独立样本（Rust 交互种子 `default/7/17` 与 Java `r1..r49` 不做同编号配对）。
- 区间：Welch 两独立样本 t 区间。等价检验（TOST）使用双侧 90% CI（各单侧 α=0.05）；95% CI 仅作方向描述，不作等价判据。
- 等价界限：以 Java 单元均值为参照，`δ_abs = pct/100 × |mean(Java)|`，候选相对界限 `pct ∈ {2, 5, 10}`；界限只用于可行性核算，不是预注册 δ。
- TOST 判定：90% CI 完全落入 `[−δ_abs, +δ_abs]` 为 `equivalent`；点估计 `|Δ| ≥ δ_abs` 或区间完全在界限外为 `not_equivalent`；其余（区间跨界限）为 `insufficient_evidence`；数据不完整或完整性不变量失败时审计入口报错拒绝，不给出判定。
- 各界限所需 n：每臂等量分配、TOST 各单侧 α=0.05、正态近似、目标统计功效 0.80；给出 `Δ=0`（仅由方差决定）的每臂所需样本量 `n0` 与按开发样本观测 Δ 代入的 `n_obs`（`|Δ| ≥ δ_abs` 时无有限 n，记 `null`/∞）。公式与阈值写进脚本与结果 JSON。

## 本批候选与验收（开工时）

- C1 → T-1270：只读脚本对上述 CSV 输出 9 单元的 Δ、90%/95% CI、三档界限 TOST 判定与每臂所需 n；单测覆盖 CI/判定/样本量；报告填表并与脚本输出核对一致。

## 结果

**核对**：`metrics_by_run.csv` 共 469 行；剔除 1 条 G7 复跑（`rerun=True`）后 468 行，状态全部 `valid`、`conservation_ok` 468/468；唯一截断为 `java-ramp_merging-d_high-fixed-60-seed-default-r17`（`remaining_end=3`，属 `d_high` 的 `truncate_with_open_ledger` 允许范围）。9 个单元均为 Rust n=3（交互种子 `default/7/17`）与 Java n=49（`r1..r49` 独立重复）。需求档位 `d_low=125`、`d_critical=200`、`d_high=225`；主指标为 `mean_network_edge_travel_time_s`，v4 预注册 `connector_time_included=false`；次要 `zone_mean_speed_ms` 按预注册排除 `isTransfer` 样本。数据文件 SHA-256 `3b18e6bef1d009f016f1b0042425ae32ca2a130a8a33ab1b5e00fbcc10e9e50e`。

**结论（开发样本、非确认性）**：主指标 Rust−Java 差全部为正，为 `+0.479` 至 `+5.549 s`（`+3.48%` 至 `+28.03%`）；90% CI 全部在 0 以上，95% CI 仅 `d_low/fixed-90` 跨 0。TOST 在 ±2% 界限 9/9 单元 `not_equivalent`；±5% 为 8/9 `not_equivalent`、1 个 `insufficient_evidence`；±10% 为 7/9 `not_equivalent`、1 个 `insufficient_evidence`，仅 `d_low/fixed-108` 在开发样本上判 `equivalent`（点估计 +3.48%，90% CI `[+0.1354, +0.8226] s` 在 ±1.3752 s 内）。这只是旧归档上的探索性核算，不是等价成立的确认证据。

### 主指标单元差值与区间（秒；Δ = Rust − Java）

| 需求 | 臂 | n（R/J） | Rust 均值 ± sd | Java 均值 ± sd | Δ | Δ% | 90% CI（TOST） | 95% CI（仅方向） |
|---|---|---|---:|---:|---:|---:|---|---|
| d_low | fixed-108 | 3 / 49 | 14.2307 ± 0.2275 | 13.7517 ± 0.4230 | +0.4790 | +3.48% | [+0.1354, +0.8226] | [+0.0126, +0.9454] |
| d_low | fixed-90 | 3 / 49 | 15.6184 ± 0.5239 | 14.5681 ± 0.6653 | +1.0502 | +7.21% | [+0.2239, +1.8765] | [-0.1128, +2.2133] |
| d_low | fixed-60 | 3 / 49 | 18.1434 ± 0.6866 | 16.0715 ± 0.9390 | +2.0719 | +12.89% | [+0.9976, +3.1463] | [+0.5686, +3.5753] |
| d_critical | fixed-108 | 3 / 49 | 19.7412 ± 0.2610 | 16.2838 ± 0.7669 | +3.4574 | +21.23% | [+3.0751, +3.8397] | [+2.9664, +3.9483] |
| d_critical | fixed-90 | 3 / 49 | 21.1390 ± 0.7977 | 17.5908 ± 1.0150 | +3.5482 | +20.17% | [+2.2905, +4.8060] | [+1.7780, +5.3184] |
| d_critical | fixed-60 | 3 / 49 | 25.3485 ± 0.5403 | 19.7996 ± 1.8336 | +5.5489 | +28.03% | [+4.7497, +6.3480] | [+4.5391, +6.5586] |
| d_high | fixed-108 | 3 / 49 | 20.2501 ± 0.7945 | 17.4552 ± 1.0333 | +2.7949 | +16.01% | [+1.5451, +4.0448] | [+1.0389, +4.5510] |
| d_high | fixed-90 | 3 / 49 | 21.7316 ± 0.9909 | 19.0329 ± 1.3348 | +2.6987 | +14.18% | [+1.1457, +4.2517] | [+0.5229, +4.8745] |
| d_high | fixed-60 | 3 / 49 | 25.5454 ± 0.4117 | 21.4224 ± 1.9978 | +4.1230 | +19.25% | [+3.4559, +4.7901] | [+3.3053, +4.9407] |

### 各界限 TOST 判定与所需 n（每臂等量分配，TOST α=0.05、功效 0.80）

格式：`判定 / n0 / n_obs`；`n0` 为 Δ=0 时仅由方差决定的每臂所需样本量，`n_obs` 按开发样本观测 Δ 代入，`∞` 表示 `|Δ| ≥ δ` 时无有限 n 可达（`required_n_observed_diff=null`）。δ = pct × |Java 均值|。

| 需求 | 臂 | ±2% | ±5% | ±10% |
|---|---|---|---|---|
| d_low | fixed-108 | not_equivalent / 27 / ∞ | insufficient_evidence / 5 / 33 | equivalent / 2 / 2 |
| d_low | fixed-90 | not_equivalent / 73 / ∞ | not_equivalent / 12 / ∞ | insufficient_evidence / 3 / 27 |
| d_low | fixed-60 | not_equivalent / 113 / ∞ | not_equivalent / 18 / ∞ | not_equivalent / 5 / ∞ |
| d_critical | fixed-108 | not_equivalent / 53 / ∞ | not_equivalent / 9 / ∞ | not_equivalent / 3 / ∞ |
| d_critical | fixed-90 | not_equivalent / 116 / ∞ | not_equivalent / 19 / ∞ | not_equivalent / 5 / ∞ |
| d_critical | fixed-60 | not_equivalent / 200 / ∞ | not_equivalent / 32 / ∞ | not_equivalent / 8 / ∞ |
| d_high | fixed-108 | not_equivalent / 120 / ∞ | not_equivalent / 20 / ∞ | not_equivalent / 5 / ∞ |
| d_high | fixed-90 | not_equivalent / 164 / ∞ | not_equivalent / 27 / ∞ | not_equivalent / 7 / ∞ |
| d_high | fixed-60 | not_equivalent / 195 / ∞ | not_equivalent / 32 / ∞ | not_equivalent / 8 / ∞ |

即使忽略观测偏差，Δ=0 时每臂所需样本量 `n0` 在 ±2% 界限下为 27–200 次、±5% 为 5–32 次；当前 Rust 每单元仅 3 个交互种子。`n_obs` 一列显示：按观测 Δ，±2% 9/9、±5% 8/9、±10% 7/9 单元已无有限 n 能使 TOST 等价；只有 `d_low/fixed-108`（±5%）与 `d_low/fixed-90`（±10%）仍需 33 / 27 次/臂，且 `d_low/fixed-108` 在 ±10% 已等价。

### 速度与出口差（次要；描述性，不作等价判据）

| 需求 | 臂 | `zone_mean_speed_ms` Δ（Δ%） | 90% CI（m/s） | 出口数 Δ（Δ%） | 90% CI（辆） |
|---|---|---:|---|---:|---|
| d_low | fixed-108 | -1.4438 (-5.61%) | [-2.5689, -0.3187] | -11.59 (-11.52%) | [-14.39, -8.80] |
| d_low | fixed-90 | -2.6924 (-11.09%) | [-4.3591, -1.0258] | -13.76 (-13.39%) | [-16.32, -11.19] |
| d_low | fixed-60 | -3.7836 (-17.37%) | [-5.1926, -2.3745] | -11.24 (-11.22%) | [-13.16, -9.33] |
| d_critical | fixed-108 | -4.7915 (-22.67%) | [-5.1700, -4.4130] | -7.49 (-4.70%) | [-10.20, -4.78] |
| d_critical | fixed-90 | -4.1753 (-21.50%) | [-5.2961, -3.0545] | -7.86 (-4.92%) | [-10.87, -4.84] |
| d_critical | fixed-60 | -5.0049 (-29.05%) | [-5.5718, -4.4380] | -7.16 (-4.50%) | [-10.12, -4.21] |
| d_high | fixed-108 | -3.4995 (-17.93%) | [-4.4853, -2.5137] | -11.67 (-6.46%) | [-14.79, -8.56] |
| d_high | fixed-90 | -2.9975 (-16.88%) | [-4.1302, -1.8648] | -13.22 (-7.26%) | [-17.12, -9.33] |
| d_high | fixed-60 | -3.4299 (-21.87%) | [-3.9384, -2.9213] | -9.35 (-5.24%) | [-13.38, -5.31] |

控制区均速 Rust 普遍低于 Java（−5.61% 至 −29.05%，9/9 的 90% CI 都在 0 以下），出口数也系统偏低（−4.50% 至 −13.39%）。`metrics_by_run.csv` 不含排队类字段，本次未核算排队指标。

## 边界与下一步

- 这是**开发样本上的探索性可行性核算**，不构成确认性等价检验；不得据此声称两引擎数值等价、精度达标或改写 `ramp_merging` 的方向/排序结论（该结论仍为 `supported`）。
- TD-356 维持候选，触发条件不变：仅在需要主张绝对数值/精度或策略迁移依赖幅度差时，先写单路网预注册（δ、指标、观测窗、样本量与检验方法，δ 不得由本次结果反推），再申请新 Java 重复；本次未运行 Java/仿真/训练，未改默认路径、冻结证据或验收带。
- 现有开发样本提示：±2% 界限下 9/9 单元的观测偏差已越过界限；±5% 下 8/9 越界，仅 `d_low/fixed-108` 仍在界内但 90% CI 跨上限（按观测偏差需约 33 次/臂才达 80% 功效）；±10% 下 7/9 越界，`d_low/fixed-90` 在界内但证据不足（按观测偏差需约 27 次/臂），`d_low/fixed-108` 在开发样本上已判 `equivalent`（非确认性）。后续若真要主张精度，需先决定是否接受引擎系统偏差并重立预注册。
- 复现：`python benchmarks/model_validation/ramp_tost_feasibility.py --csv runs/v040_formal_v4/metrics_by_run.csv --out .scratch/td356-tost-feasibility-20261231/result.json`（`runs/` 不入库，换机需先恢复 v4 归档）。
