# `ramp_merging` 离线 TOST 等价可行性核算（TD-356 / T-1270）

日期：2026-12-31。基线：`c9e1ee7`。本文为**事后探索性开发样本核算**：只读本机 `runs/v040_formal_v4/metrics_by_run.csv`，不启动仿真、Java 或训练，不作确认性判定，不改变 TD-356 候选状态、触发条件或既有 `ramp_merging` 预注册与验收带。

## 范围与依据

- 依据：`research/remaining-tech-debt-plans-2026-12-30.md` §TD-356、`TECH_DEBT.md` TD-356、`benchmarks/model_validation/ramp_cross_engine/preregistration_v4.json`。
- 数据：`runs/v040_formal_v4/metrics_by_run.csv`（v4 正式矩阵，469 行）。剔除 1 条 G7 复跑（`rerun=True`）后为 9 单元 ×（Rust 3 种子 + Java 49 独立重复）= 468 条。
- 主指标：`mean_network_edge_travel_time_s`（roads 1–4 出口行程时长和 ÷ road3 出口数）；v4 预注册声明 `connector_time_included=false`，即连接器时间不计入。次要指标 `zone_mean_speed_ms`（1.1–240.1 s、`isTransfer` 样本排除）只作描述。
- 口径核对：读取时核对 `status=valid`、`conservation_ok`、每个单元两引擎样本数完整；允许的开放账本截断单独列出，不作为等价性证据。

## 方法（先定后算）

- 差值：`Δ = mean(Rust) − mean(Java)`，两引擎为独立样本（Rust 交互种子 `default/7/17` 与 Java `r1..r49` 不做同编号配对）。
- 区间：Welch 两独立样本 t 区间。等价检验（TOST）使用双侧 90% CI（各单侧 α=0.05）；95% CI 仅作方向描述，不作等价判据。
- 等价界限：以 Java 单元均值为参照，`δ_abs = pct/100 × |mean(Java)|`，候选相对界限 `pct ∈ {2, 5, 10}`；界限只用于可行性核算，不是预注册 δ。
- TOST 判定：90% CI 完全落入 `[−δ_abs, +δ_abs]` 为 `equivalent`；点估计 `|Δ| ≥ δ_abs` 或区间完全在界限外为 `not_equivalent`；其余（区间跨界限）为 `insufficient_evidence`；数据不完整为 `invalid`。
- 各界限所需 n：每臂等量分配、TOST 各单侧 α=0.05、正态近似、目标统计功效 0.80；给出 `Δ=0` 的方差下限 `n0` 与按开发样本观测 Δ 代入的 `n_obs`（`|Δ| ≥ δ_abs` 时无有限 n，记 `null`/∞）。公式与阈值写进脚本与结果 JSON。

## 本批候选与验收（开工时）

- C1 → T-1270：只读脚本对上述 CSV 输出 9 单元的 Δ、90%/95% CI、三档界限 TOST 判定与每臂所需 n；单测覆盖 CI/判定/样本量；报告填表并与脚本输出核对一致。

## 结果

（实施后回填，非确认性开发样本结论）
