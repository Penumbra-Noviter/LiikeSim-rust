# 0.5.0 第三阶段候选一 · 逐车 VSL 确认矩阵预注册

日期：2026-12-30。基线：`64fb191`。用户在本会话选择推进「逐车 VSL 确认矩阵」（2026-12-30）；本预注册按其批准的 ADR-43 限定范围执行：**仅 Rust `ideal`，不新增 `LS_*`，不改既有协议、默认仿真路径、默认标定或训练接口，不运行 Java 对拍、不恢复训练**。确认矩阵的研究矩阵规格按 ADR-43「待批准的研究矩阵」写入本文件；本预注册、驱动与新的只读观察器在接触 dev/确认种子前冻结。

## 研究问题与边界

- 研究问题：在相同 highM 四个需求时间结构、相同新配对种子和相同开环动作规则下，逐车临时 VSL 上限（Rust `ideal` 研究 seam）相对现有共享 VSL 权限是否产生可重复的增量，以及相对恒 108 是否出现可用收益。
- 机制对照限定在 ADR-43 已实现的 `Simulator::try_set_research_vehicle_vsl_limit`（逐车请求/生效表，控制区内整秒生效、出区/离网清除，不写共享车型上限表；只走自由流分支，不改变跟驰 `maxSpeedCopy`）。
- 已知边界：恒 108 参考臂与共享 VSL 臂沿用既有 RSU 目标（共享车型表，区外同车型也受影响）；逐车臂只用逐车 seam（区外车辆回退车型基础上限）。因此逐车臂与共享/恒 108 臂的差值包含权限的空间范围差，不能单独归因于某一段分支。区外范围分离的机制诊断已在 ADR-43 开发样本（批次 322–323）做过，本确认矩阵不重复该诊断臂。
- 本轮只验证开环动作规则（固定 60 km/h 120 s 脉冲），**不宣称闭环策略收益**；不扩展到跟驰分支、不扩展到慢速/无线模式、不扩展到 Java。

## 场景、动作规则与臂

复用 0.5.0 第二阶段四个 highM 需求时间结构（`demand_structure/profiles.py` 的 `build_net` 派生网，各入口总需求与 highM 相同）：`stagger`、`ramp_pulse`、`rapid_fall`、`multi_cycle`。步长 0.1 s、总时长 3600 s、预热 180 s，30 s 窗口共 120 个；首步后按既有 schedule 规则设置目标。

开环动作计划（三条计划段，0–3600 s；60 km/h 段长 120 s）：

| 场景 | 主脉冲起点 s | 60 km/h 段 | 来源（0.5.0 第二阶段预注册） |
|---|---:|---|---|
| `stagger` | 1200 | 1200–1320 | `pulse-1200` |
| `ramp_pulse` | 1500 | 1500–1620 | `pulse-at`（匝道脉冲开始；不纳入 `pulse-early`） |
| `rapid_fall` | 1800 | 1800–1920 | `pulse-1800` |
| `multi_cycle` | 900 | 900–1020 | `pulse-900` |

每个种子对 × 场景跑三臂：

| 臂 | 机制 | 动作计划 |
|---|---|---|
| `fixed108` | `shared`（RSU `try_rsu_set_speed_limit`） | 全程 108 km/h（与既有基准同口径） |
| `shared_vsl` | `shared`（RSU） | 场景开环计划：108 → 60（120 s）→ 108 |
| `vehicle_vsl` | `vehicle`（逐车 seam，不写 RSU/共享表） | 与 `shared_vsl` **字节相同的同一 plan JSON** |

- `shared` 机制按既有 schedule 时序（首次 tick=1 步后设置首段目标；段边界在 `start_s+0.1 s` 处提交目标）。
- `vehicle` 机制：对当前存在的所有车辆跟踪请求目标，初始化及段边界将目标更新为当前计划段限速（108 或 60），新车出现时登记；逐车 seam 只在车辆位于 VSL 控制区时按整秒申请生效，出区由 seam 清除生效值，重入再按整秒恢复；段切换时所有现有车辆请求同步切到计划值。逐车臂从不调用 RSU 目标，因此共享车型表在整个回合必须保持基础 `max_speed`（33.33 m/s）；共享臂不得出现该表全程不变的情况。
- 三臂共享 `LS_SEED = interaction_seed`、`LS_DEMAND_SEED = demand_seed`，其余 `LS_*` 清空；每格独立进程从 0 秒开始。

## 种子与阶段

- **dev**：3 对新种子：需求种子 `64001..64003`、交互种子 `74001..74003`（编号 1–3），全部 4 场景 × 3 臂 = 36 格。dev 只用于验证观察器、状态语义、守恒、确定性/输入指纹与聚合；不进入确认样本。
- **确认**：5 对新种子：需求种子 `64101..64105`、交互种子 `74101..74105`（编号 1–5），4 场景 × 3 臂 = **60 格**。固定样本量 5，不追加、不替换、不因中间结果变更场景/脉冲/时刻/阈值；不重叠既有 phase-2 开发/确认种子（63001–63003/73001–73003、63101–63105/73101–73105）或 ADR-43 默认种子开发样本。
- 阶段结果分别写 `dev_results.json` 与 `results.json`；`inputs.json`/`dev_inputs.json` 冻结本文件、驱动 `run.py`、`demand_structure/profiles.py`、`examples/vsl_vehicle_matrix.rs`、`examples/common/mod.rs`、`networks/highM.xml`、可执行文件与四个派生网字节。`--check` 离线重放校验与结果逐字节比较，不启动仿真。

## 指标与口径

- 窗口为左开右闭 30 s 窗（`t = 30…3600`）；控制期 `(180,3600]` 共 114 窗。`C = Σ_{t>180}(vehicle_ticks + waiting)/10`（在网车秒 + 入口等待车秒，含期末未完成行程）；`E = Σ_{t>180} exits`（路段 4 出口）。
- 每臂每场景每种子摘要：`cost_s`、`vehicle_s`、`waiting_s`、`exits`、`flow`、控制区均速 `zone_speed_kmh = 3.6·Σzone_sum/Σzone/1e6`（`on_road_phase` 样本）；控制期有效限速覆盖率 `effective_fraction = Σcap/Σzone`、共享 latch/逐车生效比例 `latched_fraction`、超限比例 `over_limit_fraction = Σover/Σzone`；脉冲 4 窗的 `pulse_zone_samples`、`pulse_cap_samples`、`pulse_effective_fraction`、`pulse_over_limit_fraction`、`pulse_zone_speed_kmh`。
- `cap` 定义：控制区样本中**有效限速等于当前计划限速**的样本数。共享臂取 `type_max_speed`；逐车臂取 `research_vehicle_vsl_limit`（无生效值回退共享表/基础上限）。因此 `effective_fraction` 对两机制同口径。
- 响应判据：每臂每种子在脉冲 4 窗内 `pulse_zone_samples > 0` 且 `pulse_cap_samples > 0`；一个场景某臂要求 5 个种子全部满足。
- 配对差值：每种子同场景三臂共享同一派生网与种子对。`gain% = 100·(C_fixed108 − C_arm)/C_fixed108`（正值表示相对恒 108 节省成本）；`exit_loss% = 100·(E_fixed108 − E_arm)/E_fixed108`；`ΔC = C_arm − C_fixed108`。`vehicle vs shared` 主比较：`ΔC_vs_shared = C_vehicle − C_shared`，`gain_vs_shared% = 100·(C_shared − C_vehicle)/C_shared`（正值表示逐车更省）；同时报告出口差、控制区速度差、有效覆盖率差与脉冲覆盖率差。
- 不确定性：每场景每对比用 5 个种子的配对均值、样本 sd 与双侧 95% t 区间（df=4，t=2.776）；dev 3 种子只作描述，不用于确认判定。

## 判定规则（确认矩阵）

逐格完整性/静态/输入失败或 `--check` 不一致 → 整矩阵 `invalid`，不产出结果。否则每个场景分别判定：

1. **逐车臂 vs 恒 108**（及并列报告共享臂 vs 恒 108）：任一配对 `exit_loss% > 2%` → `exit_guard`；任一配对无响应 → `inactive`；否则均值 `gain% ≤ 1%` → `no_gain`；均值 `>1%` 且 95% CI 下界 `>1%` → `candidate`；其余 → `inconclusive`。顺序为 `inactive` → `exit_guard` → `no_gain` → `candidate` → `inconclusive`。
2. **机制增量（主比较）`vehicle vs shared`**：5 个配对 `ΔC_vs_shared` 的 95% CI 上界 `< 0` → `vehicle_better`；下界 `> 0` → `shared_better`；其余（含 0）→ `inconclusive`。同时逐场景报告 `gain_vs_shared%` 均值与区间；不以单种子/窗口作判定。
3. **总判定**：
   - `supported`：4 个场景逐车臂 vs 恒 108 全部 `candidate`，且 4 个场景机制增量全部 `vehicle_better`（可用收益成立；逐车若只优于共享臂但仍劣于恒 108，不判可用收益）。
   - `no_engineering_benefit`：4 个场景逐车臂 vs 恒 108 全部属于 `no_gain` 或 `exit_guard` 或 `inactive`（机制增量是否出现单独报告；不把“优于共享但仍劣于恒 108”算作可用收益）。
   - `inconclusive`：其余情况（含部分场景 candidate、或可用收益与机制增量不一致）。
- 不做跨场景合并检验，不因结果追加种子/改阈值/换窗；`shared_vsl` 与 `vehicle_vsl` 的逐 seed 差值、各场景分项全部保留在结果 JSON 中。

## 校验与失效

每格 120 窗齐全；时间 `t=30k`；字段有限非负；`limit` 与计划逐窗重放一致；`mechanism` 与期望机制一致；共享臂每窗 `broadcasts=30`，逐车臂 `broadcasts=0` 且 `shared_caps_base` 每窗为真；共享臂共享表至少发生一次变化；`0 < merge ≤ zone ≤ vehicle_ticks`；逐车道排序/唯一、汇总与 `zone/sum/latched/cap/over/close` 一致；`entered_road` 为 `[1,5]` 且单调；每窗 `entered = 累计 exits + remaining`；同种子对全部三臂逐窗 `entered + pending` 相等；共享臂 `shared_vsl` 在脉冲前（`t ≤ pulse_start_s`）整行与 `fixed108` 一致；逐车臂在脉冲前所有物理交通字段与 `fixed108` 一致（只比较 `zone/zone_sum/merge/merge_sum/flow/exits/entered/entered_road/remaining/pending/pending_peak/pending_mean/waiting/vehicle_ticks/queue_max_m/queue_mean_m`，不比较 `latched/cap/over/close/lanes/broadcasts` 诊断字段）。任一失败或输入指纹前后漂移 → 矩阵 `invalid`；保留失败记录，不做静默重跑/补种子。

## 复算与产出

```powershell
cargo build --release --locked --example vsl_vehicle_matrix
python benchmarks/vsl/per_vehicle_vsl/run.py runs/per_vehicle_dev --stage dev
python benchmarks/vsl/per_vehicle_vsl/run.py runs/per_vehicle_dev --stage dev --check
python benchmarks/vsl/per_vehicle_vsl/run.py runs/per_vehicle_v1 --stage confirm
python benchmarks/vsl/per_vehicle_vsl/run.py runs/per_vehicle_v1 --stage confirm --check
```

产出：确认结果 `results.json`、报告 `REPORT.md`（记录逐场景三臂摘要、逐种子配对、机制增量、完整性校验与判定）；开发结果 `dev_results.json` 仅作观察器/门禁验证。未改 `src/`、默认标定、`LS_*`、协议或训练。
