# 剩余技术债研究方案（TD-346 / TD-347 / TD-356 / TD-357 / TD-358）

日期：2026-12-30。基线：`0d96b26`（本轮另含 CI 修复 `41166a3`）。本文只做方案、证据路径评估与预注册草案，不启动新仿真、不运行 Java、不改默认仿真路径；正式 Java 矩阵、新版预注册冻结与扩展控制权限均需用户另行授权。

> 2026-12-30 实现进展：用户确认 D1/D2/D4 后，已实现 [v6 计划](../benchmarks/model_validation/synthetic/v6/PLAN.md)与 [v7 计划](../benchmarks/model_validation/synthetic/v7/PLAN.md)并完成 Rust-only smoke 与正式 Java 矩阵（[v6 正式报告](../benchmarks/model_validation/synthetic/matrix/FORMAL_V6_REPORT.md)、[v7 正式报告](../benchmarks/model_validation/synthetic/matrix/FORMAL_V7_REPORT.md)，均判定 `supported` 且 `--verify` 通过）；TD-346/347 已消费关闭，TD-356/357/358 未启动。
>
> 2026-12-30 后续零仿真进展：[TD-358 现有权限收益机会审计](../benchmarks/vsl/EXISTING_PERMISSIONS_AUDIT.md)复核 63 组 0 窄正区域并关闭 TD-358（停止同权限网格，扩权需另立 ADR）；[TD-357 偏差量级预分析](../benchmarks/vsl/DEVIATION_SCALE_PREANALYSIS.md)完成但无候选策略，TD-357/TD-356 仍为候选。
>
> 2026-12-30 后续扩展权限进展：用户批准推进逐车 VSL 确认矩阵（ADR-43 限定范围，T-1235），已完成 [Rust ideal 确认矩阵](../benchmarks/vsl/per_vehicle_vsl/REPORT.md)，判定 `no_engineering_benefit`；其他第三阶段机制未启动。
>
> 2026-12-30 后续扩展权限进展二：用户批准推进分路段差异化限速并裁定 `setLaneSpeedLimit` 走独立 ADR（ADR-50，T-1236），已完成 [Rust ideal 确认矩阵](../benchmarks/vsl/segment_vsl/REPORT.md)，判定 `no_engineering_benefit`；其余第三阶段机制未启动。
>
> 2026-12-30 后续扩展权限进展三：用户指示继续第三阶段剩余候选，匝道流量控制按既有协议 `setLaneOpen` 走独立 ADR（ADR-51，T-1237），已完成 [Rust ideal 确认矩阵](../benchmarks/vsl/ramp_control/REPORT.md)，判定 `no_engineering_benefit`；VSL 与匝道协同控制按路线图条件仍未启动（第 2/3 项均未显示单独收益）。
>
> 2026-12-31 离线核算进展：TD-356 `ramp_merging` v4 开发样本 TOST 等价可行性 [报告](../benchmarks/model_validation/RAMP_TOST_FEASIBILITY.md)完成（T-1270）：主指标 Rust−Java +3.48%–+28.03%；±2/5/10% 界限分别 9/8/7 单元 `not_equivalent`（仅 `d_low/fixed-108` 在 ±10% 判 `equivalent`，非确认性）；TD-356 维持候选，正式预注册与 Java 重复仍未授权。

## 结论速览

| 编号 | 现状判定 | 建议下一步（按可执行顺序） | 需单独授权 |
|---|---|---|---|
| TD-346 | v1 失败源于基线当次低速与窗内构成变化；v1 采样/判定无法分解 | 新建独立 `synthetic/v6`（`multi_entry_exit_highway`）profile + 新采样/评估器；Rust-only 开发样本验证后冻结锚点 | 新版预注册冻结；正式 Java 矩阵 |
| TD-347 | v1 失败源于恢复窗内无可放行车辆，非信号未恢复 | 新建独立 `synthetic/v7`（`signal_corridor`）profile + 逐周期采样/判定 | 同上 |
| TD-356 | 当前无非-highM 路网数值精度主张，前置不成立 | 维持候选，登记触发条件；若触发先做 `ramp_merging` 离线开发样本等价核算（非确认性） | 新数值等价预注册；新 Java 样本 |
| TD-357 | 无候选策略，前置不成立 | 维持候选，登记“前置不成立”与候选门槛；未来候选出现后再做两端统计 | 未来候选评估与可能的 Java 确认（先 Rust） |
| TD-358 | 仍成立；执行瓶颈在权限结构而非命令未发出 | 先做零新仿真离线审计（补区间/覆盖/可分性）；无窄正区域则不同权限网格，转入扩权决策 | 扩权 ADR 与对应研究；未来 Rust 小矩阵/Java/训练 |

## 共同边界

- `benchmarks/model_validation/synthetic/v1`–`v5` 的 profile、`check.py` 与 `source_sha256_lf` 已冻结，且锁定 `tools/multi_io_validation.py`、`tools/signal_corridor_validation.py`、`tools/_spawn.py`、`benchmarks/experiments/{protocol,server,hidden_desktop}.py` 等；不得为新增观测修改这些文件。新版必须新立版本目录与新工具模块。
- 不修改 `src/**`、默认标定、`LS_*`、`Cargo.*`；不启动 Java、RL 训练、发布与 `runs/` 清理。
- 保留 v1–v5 输入、阈值、报告与 `runs/synthetic_v1_formal/` 密封记录；旧窗计数只作 legacy 报告，不得事后改写窗口。

## TD-346 多入口多出口高速：v6 方案草案

### 失败复核与新增发现

- r2 控制臂自身降幅 10.2059 m/s（三次控制最大），跨臂差 0.7943 未过线来自 baseline r2 限速前已低速（18.7325 → 14.9278）与样本构成变化；诊断见 `research/synthetic-v1-failure-diagnosis-2026-12-30.md`。
- v1 实际没有窗内分组观测：`matrix/run.py` 只累加整体 `zone_*` 与 `zone_edge_samples`，`window_stats={}`（`single_window_defs` 排除名为 `zone` 的窗口）；`data.json` 无逐 lane/OD 均速、超限、排队或样本占比详情。
- v1 baseline 的 `zone_window_over_limit_ratio = 0.0` 是结构性未计算：只有控制臂有 `setRsuSpeedLimit` 事件、`limit_ms` 才非空，累加 `zone_over` 的分支才执行；不能与 control 的 0.7178 比较。
- v1 `zone_before_limit` 的 tick 600 先执行限速命令后采样，实际包含命令后样本；新版 pre 窗需显式排除 tick 600。

### v6 冻结配置草案（`multi_entry_exit_highway`）

- 保留 v1 网络（wrapper `4b971485…` / 18792 B，decoded `308cc1ba…` / 14094 B）、需求（road1 180、road5 90，0–300 s）、静态路径份额、VSL 区、380 s、0.1 s tick、t=60 s `setRsuSpeedLimit(RSU_1, 40)` 与 Rust 默认种子对照。
- `runs.java_repeats = ["r1".."r5"]`：每臂 5 个独立 JVM，共 10 个 Java 会话；`protocol_sessions=12`（Rust 2 + Java 10）；`reruns=0`；重复编号仅作会话标识，不作跨臂同种子配对。固定跑完计划会话，禁止按结果提前停止、追加重复或换窗。
- 观测窗（tick 闭区间）：`pre=[300,599]`（t 30.0–59.9 s，严格在 tick 600 命令前）、`zone=[900,1200]`（t 90–120 s，沿用 v1 控制窗）。所有臂统一按参考阈值 `reference_limit_kmh=40.0`（`limit_ms=40/3.6`）计算超限比；超限判据 `speed > limit_ms + 0.5`，静止判据 `speed < 0.5`。
- 新增观测块（写入密封 `data.json`，兼容旧字段）：
  - `run.window_group_stats[window]`：`total_samples`、`mean_speed`、`over_limit_ratio`、`stopped_samples/stopped_share`；`by_edge`、`by_lane`、`by_origin`、`by_od` 各含 `samples`、`sample_share`、`mean_speed`、`over_limit_ratio`、`stopped_samples/stopped_share`、`queue_max`；OD 分组按 `vehicle_ledger` 首/末边归并，`arrived_in_window` 与 `zone_arrived_in_window` 分开。
  - `run.zone_arrival_series`：车辆首次进入 zone / approach 的 tick（用于窗内到达与头车时距）。
  - `vehicle_ledger[vid]` 追加 `zone_first_tick/zone_last_tick/zone_samples/zone_first_edge/zone_first_lane/stop_samples`（保持轻量，存逐车摘要而非全量逐 tick 样本）。
- 判定规则（invalid 优先；全部会话完整性/守恒/覆盖/回执/无多余会话先过关）：
  1. `java_group_direction`：`median(java baseline zone_mean) - median(java control zone_mean) > 1.0 m/s`；
  2. `java_group_separation`：5 vs 5 精确单侧置换检验（C(10,5)=252 种分配），统计量 `mean(baseline)-mean(control)`，`p <= 0.05`；
  3. `java_within_control_drop`：每个 control 重复的 `pre_mean - zone_mean > 1.0 m/s`；
  4. `java_composition_robust`：以 baseline 臂 `zone` 窗的 lane 构成与 OD 构成分别标准化 control 均速，标准化后仍 `baseline median > control`，并报告逐 lane/OD 均速与占比（禁止只报总均速）；
  5. `java_over_limit_response`：`median(control over_limit_ratio) < median(baseline over_limit_ratio)` 且差值 ≥ 0.05（阈值冻结前由 Rust 开发样本确定）。
  6. 完整性失败 → `invalid`；结构性检查与行为检查全过 → `supported`；部分行为未过且观测显示基线低速/构成变化/证据不足 → `inconclusive`；控制方向完全无响应 → `not_supported`。每次降幅与门槛、覆盖、守恒、逐分组指标全部报告。

### 落地与验收

- 新建 `benchmarks/model_validation/synthetic/v6/{PLAN.md,check.py,profiles/multi_entry_exit_highway.json}` 与独立工具 `tools/multi_io_validation_v6.py`（复用旧工具的路网生成/静态检查，不修改旧文件）；矩阵 `CATALOGS` 与 `matrix/run.py`/`evidence.py` 增加显式新版 hook（旧 v1–v5 路径保持不变）。
- 新工具/evaluator 单元测试覆盖：pre 窗排除 tick 600、各分组样本占比加总、baseline 超限也按参考阈值计算、构成标准化反例（仅构成变化不得判 supported）、缺失字段/覆盖不足 invalid、r2 型基线低速分类、置换检验边界。
- 无 Java 授权即可做：实现、单元测试、Rust-only dev smoke（baseline/control 各一次 + `traj_diag` 2× 字节复现）、离线复核。正式 Java 矩阵与锚点冻结另批。

## TD-347 双路口走廊：v7 方案草案

### 失败复核与新增发现

- 旧恢复窗 `(225.1, 240.0]` 的 `6→7` 为 0；`run.crossings` 与 `vehicle_ledger` 独立核对：`6_213_1` 213.0 s 进入路段 6、224.0 s 穿越（落在换相后 5 s 剔除区），`6_238_1` 238.0 s 进入路段 6、265.2 s 才穿越。旧窗零穿越是窗内无车可放行，不是信号未恢复；r1/r3 窗内为 4/7 次。
- v1 采样只统计固定 15 s 恢复窗的穿越布尔，没有逐周期“可放行车辆/实际相位/四方向穿越/晚到/未放行”分类；`same_cycle` 只在控制中段检查；相位观测只到 240 s；`offset10` 跳过 progression/recovery 检查。

### v7 冻结配置草案（`signal_corridor`）

- 保留 v1 网络（`f3311b…` / 15228 B，decoded `8e4872…` / 11420 B）、三入口 40 辆 0–240 s、三臂 `baseline`/`control`/`offset10`、20 s 两相位、360 s、控制事件（t=80 s `setCurrentPhaseId(2,2)`、t=200 s 恢复 1）与 `offset10` 派生网 +10 s；保留 v1 的 routes/clock/events/progression/pre-unchanged/same_cycle 判据与旧窗报告（旧窗只作 legacy 明细，不得把 224.0 s 迁入旧窗）。
- `phase_observations` 扩至 `first_tick=10, last_tick=3600, step_ticks=10`（全 360 s 逐秒），覆盖恢复后周期。
- `runs.java_repeats = ["r1".."r5"]`：每臂 5 个独立 JVM，共 15 个 Java 会话 + Rust 3 个 = `protocol_sessions=18`；`reruns=0`。
- 新增 `run.corridor_cycles`（周期 `k=0..8`，`(40k, 40k+40]` s / ticks `(400k, 400k+400]`）：每节点实际相位序列与绿灯区间、每 link 的 `crossings`、`waiting_at_green_start`、`arrived_during_green`、`late_arrivals`、`eligible_for_release`、`unserved_eligible`、`queue_max`、`service_status`；`same_cycle_pairs`、`ordered_paths_ok`、`phase_transitions` 与 `offset_summary`。`vehicle_ledger[vid]` 追加 `edge_visits: {edge: {first_tick,last_tick,samples,stopped_samples}}`。
- 关键归属规则：穿越 tick 归入“绿灯内或绿灯结束后 `connector_lag_ticks=50` 内”的最近绿灯区间（尾车归上一周期，不污染下一周期；224.0 s 归 Cycle 5 当前绿灯，但不迁入旧恢复窗）；`eligible` 需排除在绿灯结束前不足 `min_clear_ticks` 才进入 approach 的 `late_arrivals`（初始建议 1→2:50、2→3:150、4→5:50、6→7:50，冻结前用 Rust 开发样本校准一次）。
- 状态分类：`no_demand`（无 approach 样本）、`no_eligible_vehicle`（只有晚到/不可清除）、`vehicle_not_released`（有 eligible 却无归入该绿灯的穿越或仍有未放行）、`served`；相位/观测缺失 → `observation_insufficient`（完整性失败 `invalid`）。
- 恢复判定范围：冻结 `Cycle 5–7`（`(200,320]` s，ticks `(2000,3200]`）。`recovery_phase_ok`（实际相位转换与预注册期望一致；control 恢复后不得保留错相；offset10 下游精确 +100 ticks）；`recovery_service_ok`（Cycle 5–7 任一条 `vehicle_not_released`、`red_crossings_outside_lag` 或 `observation_insufficient` 即失败；仅 `no_demand`/`no_eligible_vehicle` 不失败）；`recovery_demand_observed`（至少 1 次 Java 重复在 Cycle 5–7 下游支路出现 eligible，防止全无车空过；`min_java_repeats_with_recovery_demand` 建议 1，可讨论改 ≥3）。`offset10` 同时纳入 `offset10_clock_ok` 与按偏移绿灯的 `offset10_recovery_service_ok`。
- 判定：完整性/静态/输入失败 → `invalid`；全部结构/相位/事件通过且有恢复需求重复均 `recovery_service_ok` → `supported`；Rust 或所有有需求 Java 重复失败 → `not_supported`；部分失败/无足够恢复需求重复 → `inconclusive`，并逐重复列出 Cycle 5–7 明细。

### 落地与验收

- 新建 `benchmarks/model_validation/synthetic/v7/{PLAN.md,check.py,profiles/signal_corridor.json}` 与独立工具 `tools/signal_corridor_validation_v7.py`（复用旧工具生成器/静态检查，不修改旧文件）。
- 测试：用 v1 r2 的 `6_213_1`（213.0→224.0）、`6_238_1`（238.0→265.2）与 202.0 尾车夹具验证“旧窗仍 0、Cycle 5 当前绿灯 served、Cycle 6 served、不失败”；无车周期不失败；仅晚到不判未放行；有 eligible 未穿越判 `vehicle_not_released`；归属边界（绿灯内/结束后 ≤5 s/超 5 s）；`offset10` 偏移服务；全无 recovery demand 不空过；`--verify` 重整周期表一致。
- 现有 v1 密封记录可离线复核旧窗与原穿越时间线；新采样（含逐车 edge_visits/停车）必须等实现后跑 Rust dev smoke，正式 Java 另行授权。

## TD-356 数值等价

- **前置判定**：当前无非-highM 路网的数值精度主张（README、各跨引擎报告与 `PLAN.md` 均声明只判方向/排序/结构；`highM` 验收带只适用 `highM`）。故 TD-356 维持候选，暂不立项、不投入 Java 预算。
- **最小触发条件**（任一满足才启动）：发布/论文/对外说明需要声明绝对数值或“精度达标”；策略迁移结论依赖跨引擎幅度/成本差而非方向排序；拟将合成路网升级为验收带/基准精度；用户或复核明确要求绝对误差/真实校准验收。
- **若触发**：先写“单路网预注册”（主指标、次要/护栏指标、等价界限 δ、观测窗、样本量与检验方法），且不得套用 highM 带、不得由结果反推界限；先做旧归档离线开发样本核算（非确认性），再决定是否申请新 Java 重复。
- **设计要点**：主指标建议 `ramp_merging` 用 `mean_network_edge_travel_time_s`，等价检验用 TOST：Δ 的 90% CI 完全落入 `[-δ,+δ]` 为 `equivalent`，点估计或区间明确越界为 `not_equivalent`，区间跨界限为 `insufficient_evidence`，完整性失败 `invalid`；报告 95% CI 只用于方向，不能直接当等价判据。需求随机性必须显式处理：Rust 多交互种子/多需求种子与 Java 独立进程分布比较；禁止同编号配对。
- **已有数据的提示（仅开发样本）**：`runs/v040_formal_v4/metrics_by_run.csv`（469 运行）上主指标 Rust−Java 差约 +3.5%–+28%（多数单元 CI 不含 0），控制区均速低约 5.6%–29%；在 ±5%–10% 常见工程界限下，现有开发样本已提示等价主张很难成立。`signalized_intersection` 基线跨重复方差大（v5 Java n=5 edge1 均速 sd 约 4.07 m/s），±10% 界限量级需约 65–259 次/臂，不优先。
- 无需 Java 即可做：输出开发样本等价可行性核算表（各单元 Δ、90% CI、各界限所需 n），不作确认性判定。

## TD-357 已知偏差对策略迁移

- **前置判定**：当前无候选策略。现有反馈/短时/固定策略全部 `no_engineering_benefit`、`candidate_rejected`、`exit_guard` 或证据不足；T-1058 保持暂停。TD-357 维持候选，登记“前置不成立、延后到候选策略出现”。
- **候选策略最小门槛**（建议沿用恢复 RL 条件）：未见场景/种子独立配对、按场景等权；总成本 `C = 控制期在网车秒 + 入口等待车秒`（含未完行程）；相对恒 108 的平均成本改善率双侧 95% CI 下界 > 1%；每个测试场景出口损失 ≤ 2%；控制动作产生可测实际交通响应；收益识别仅用决策时已知状态。未过门槛不得触发 TD-357。
- **偏差量级**：`mean_vehicle_count` 缺口 −4.05 辆（−8.3%），e2e `mean_reward` 缺口约 2.83/窗；已归档策略效应（如 108→90 reward 差约 −1.5 至 −2.0、在网变化 +2.4–+5.2 辆）与偏差同量级，说明迁移风险真实、不能忽略；但现有强效应臂两端排序一致，尚无“1% 收益附近候选”的检验样本，不能据此声称迁移安全。
- **未来候选出现后的两端统计定义**：轨迹端与 e2e 端口径分开、禁止混用（`traj_diag`/e2e、停车计数、在网车数、连接器口径等）；同需求同观测定义下，固定策略对照（恒 108 主对照，必要时 90）、候选策略动作日志可回放、逐场景/种子配对；两端分别报告成本/出口/reward/停车与拥堵分量差、95% CI、方向与排序，显式报告排序反转场景及分量解释；窗口与确定性复跑不计独立样本；`n` 与最小可分辨效应需先凭开发样本方差冻结，不得事后追加种子。
- 可立即做（零仿真、只读）：用 `runs/vsl208/cases.csv`、`runs/vsl209/...`、`runs/b273/test/`、`runs/strategy_identification_*` 输出“偏差尺度 vs 策略效应量级”与排序稳定性表，明确标注为探索性预分析。

## TD-358 现有控制权限下的收益机会

- **证据核对结论**：TD-358 仍成立。需求时间结构 65/65 格有效、反馈四场景全触发 `exit_guard`、预定时短脉冲全 `no_gain`；四状态在形成/消散的 60 km/h 干预产生可测响应（速度 D 约 −3 至 −7.5 km/h、出口 −5 至 −8 辆），但总成本上升且多数触发 >2% 出口损失。指令/广播逐秒核对无失效格，不是命令没执行。
- **执行瓶颈在权限结构**：VSL 写共享 `VehicleType.maxSpeed`（同车型全路网受影响、区外溢出），跟驰分支 `maxSpeedCopy` 不随 VSL 变，仅自由流分支受约束；控制区固定为路段 3 全幅 + 路段 2 末 100 m；持续拥堵实测共享上限命中率约 48.8%（`latched` 97.7%），自由流超限样本约 78%。因此要区分“有效干预仍无收益”与“权限不足”；已测 60 km/h 属前者（响应成立但成本升/护栏触发），但删除共享限制后能否获利未被现有证据否定。
- **恢复 RL 6 条件**：仅总成本定义满足；可测响应对已测动作为部分满足；其余 4 条（未见场景独立配对正结果、CI 下界 >1%、逐场出口 ≤2%、决策时可识别收益）均不满足。无依据恢复 T-1058，不重复立训练票。
- **零新仿真可做（优先）**：用 `benchmarks/vsl/congestion/states/results.json`、`demand_structure/results.json`、`strategy_pilot/*.csv`、`prepeak/{pre_state,local_state}.csv` 与原始窗口记录，统一口径重算逐场成本差、95% CI、出口损失、覆盖/响应；对决策时可用特征做留一/留出可分性审计（明确为事后探索）。若所有已有权限条件下均无窄正区域（成本 CI 下界 >1% 且出口 ≤2% 且特征可识别），停止同权限网格。
- **扩展权限候选（每项需独立 ADR + 用户批准，一次只验证一种机制、Rust ideal 默认关、不改默认路径）**：
  1. 逐车 VSL：已有 ADR-43 研究 seam；单回合开发样本中逐车有效覆盖 96.09% vs 共享 51.53%，但成本 9683.3 vs 共享 9514.2（恒 108 8295.0），方向不利；是否批准“确认矩阵”需用户决定，扩展跟驰分支须另立 ADR。
  2. 分路段差异化限速：`setLaneSpeedLimit` 写 `(edge,lane)` 覆盖层属既有协议；是否算“现有权限”需用户裁定，不混入现有 VSL 预注册。
  3. 匝道流量控制：无计量放行 API；`setLaneOpen` 关入口车道可造成 deferred，但语义是车道开闭；新闸门/节流需设计决策。
  4. VSL+匝道协同：仅在 2/3 各自单独验证有收益后考虑。

## 授权决策点（待用户确认）

| 编号 | 决策 | 推荐默认 | 影响 |
|---|---|---|---|
| D1 | TD-346/347 新版组织 | 分设 `v6`（multi_io）与 `v7`（signal_corridor），各自独立冻结/授权/失败隔离 | 若合并为单版本，两路网绑定同一锚点 |
| D2 | 新版预注册冻结时机 | 先批准实现 + Rust-only dev smoke，复核后再冻结锚点 | 冻结后不可改 profile |
| D3 | Java 重复与统计门槛 | 两版统一 `r1..r5`（5 vs 5）；TD-346 1 m/s + 精确置换 p≤0.05；TD-347 `min_java_repeats_with_recovery_demand=1` | Java 会话 TD-346 10 个、TD-347 15 个（约 20–30 / 15 分钟量级，另需正式运行规程） |
| D4 | 恢复窗与边界 | TD-347 用 Cycle 5–7 `(200,320]`，全 360 s 相位观测，保留旧窗只作 legacy；TD-346 pre `[300,599]` 严格排除 tick 600 | 冻结前可调整；冻结后不得事后改 |
| D5 | 正式 Java 矩阵授权 | 等 D1–D4 与 Rust dev smoke 完成后再批 | 未批不得运行任何 Java 会话/正式矩阵 |
| D6 | TD-356 是否主张数值精度 | 当前不需要；维持候选并只登记触发条件 | 若需要，先定 δ 并做 ramp 离线核算 |
| D7 | TD-357 只读预分析 | 可选零新仿真；正式两端评估等候选策略出现 | 不触发 Java/训练 |
| D8 | TD-358 扩权方向 | 先离线审计；若批准，依次考虑 ADR-43 逐车 VSL 确认矩阵或其他机制（每次一种） | 扩权需独立 ADR 与授权 |

## 建议执行顺序

1. 用户确认 D1/D2/D4 后：实现 `v6`/`v7` 草案代码与测试 → Rust-only dev smoke → 复核冻结锚点（D2）。
2. 确认 D5 后：按正式规程运行 Java 矩阵并归档报告；结果允许 `inconclusive`/`not_supported`，不得追加种子挽救。
3. 并行可做（无新授权）：TD-358 离线区间/可分性审计、TD-357 偏差量级只读预分析、TD-356 触发条件登记。
4. 后续按结果决定是否启动 TD-356 数值等价预注册、TD-357 候选评估或 TD-358 扩权 ADR。
