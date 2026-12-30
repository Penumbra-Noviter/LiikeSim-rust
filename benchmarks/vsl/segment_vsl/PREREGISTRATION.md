# 0.5.0 第三阶段候选二 · 分路段差异化限速确认矩阵预注册

日期：2026-12-30。基线：`f053e91`。用户 2026-12-30 选择推进「分路段差异化限速」，并裁定既有协议 `setLaneSpeedLimit` 走独立 ADR（归档为 [ADR-50](../../../reference/adr.md#adr-50)）。本预注册按该批准范围执行：**仅 Rust `ideal`，不改 `src/`、默认仿真路径、默认标定、`LS_*`、既有协议或训练接口，不运行 Java 对拍、不恢复训练**。本预注册、驱动与观察器在接触 dev/确认种子前冻结。

## 研究问题与边界

- 研究问题：在相同 highM 四个需求时间结构、相同新配对种子和相同开环动作规则下，用既有 `setLaneSpeedLimit` 只对合流段上游路段 `(edge=2, lane=1..3)` 施加与共享 VSL 相同的 60 km/h 120 s 脉冲，能否改变上游到达节奏并相对恒 108 或共享 VSL 产生可用成本收益。
- 机制：`segment_vsl` 臂不写 RSU 目标、不写共享车型表；按计划在整秒网格经 `lane_api::dispatch("setLaneSpeedLimit", ...)` 对路段 2 全部 3 条车道写入 `speedLimit = limit_kmh / 3.6`（108/60/108），其余路段车道保持 XML 默认 30 m/s。每次写入立即经 `getSingleLaneInfo` 回读并校验。
- 已知边界：默认 `LS_FOLLOW_LANE_CAP` 关闭，`lane_speed_cap` 只在自由流分支与需求初始速度生效，跟驰分支不受车道限速封顶；覆盖层作用于整条车道/整段路段，不能只覆盖路段 2 末尾 100 m；`shared_vsl` 通过共享车型表影响控制区（路段 3 + 路段 2 末 100 m），`segment_vsl` 只影响路段 2 全段，因此两者的差值包含空间范围差。与 ADR-43 一致，本轮不扩展跟驰分支、无线模式或跨引擎。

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
| `segment_vsl` | `segment`（`setLaneSpeedLimit`，目标 `2:1,2:2,2:3`） | 与 `shared_vsl` **字节相同的同一 plan JSON** |

- `shared` 机制按既有 schedule 时序（首次 tick=1 步后设置首段目标；段边界在 `start_s+0.1 s` 处提交目标）。
- `segment` 机制在相同 tick 网格对目标车道写入当前计划限速的 m/s 值（108 km/h → 30.0，60 km/h → 16.6667）；从不调用 RSU 目标，因此 `rsu_target` 全程为 false、`broadcasts=0`，共享车型表全程保持基础 `max_speed`（33.33 m/s）。
- 三臂共享 `LS_SEED = interaction_seed`、`LS_DEMAND_SEED = demand_seed`，其余 `LS_*` 清空；每格独立进程从 0 秒开始。

## 种子与阶段

- **dev**：3 对新种子：需求种子 `65001..65003`、交互种子 `75001..75003`（编号 1–3），全部 4 场景 × 3 臂 = 36 格；只用于验证观察器、命令回读、状态语义、守恒、确定性/输入指纹与聚合；不进入确认样本。
- **确认**：5 对新种子：需求种子 `65101..65105`、交互种子 `75101..75105`（编号 1–5），4 场景 × 3 臂 = **60 格**。固定样本量 5，不追加、不替换、不因中间结果变更场景/脉冲/时刻/目标/阈值；不与既有 62001–62005/72001–72005、63001–63105/73001–73105、64001–64105/74001–74105 重叠。
- 阶段结果分别写 `dev_results.json` 与 `results.json`；`inputs.json`/`dev_inputs.json` 冻结本文件、驱动 `run.py`、`demand_structure/profiles.py`、`examples/vsl_segment_matrix.rs`、`examples/common/mod.rs`、`networks/highM.xml`、可执行文件与四个派生网字节。`--check` 离线重放校验与结果逐字节比较，不启动仿真。

## 指标与口径

- 窗口为左开右闭 30 s 窗（`t = 30…3600`）；控制期 `(180,3600]` 共 114 窗。`C = Σ_{t>180}(vehicle_ticks + waiting)/10`（在网车秒 + 入口等待车秒，含期末未完成行程）；`E = Σ_{t>180} exits`（路段 4 出口）。
- 每臂每场景每种子摘要：`cost_s`、`vehicle_s`、`waiting_s`、`exits`、`flow`；控制区均速 `zone_speed_kmh` 与超限/覆盖率；目标路段 `(2,1..3)` 的 `target_speed_kmh`、`target_effective_fraction`、`target_over_limit_fraction`，以及脉冲 4 窗的 `pulse_target_samples`、`pulse_target_cap_samples`、`pulse_target_effective_fraction`、`pulse_target_over_limit_fraction`、`pulse_target_speed_kmh`。
- `cap` 定义：样本中**有效限速等于当前计划限速**的样本数。共享臂取 `type_max_speed`；分路段臂取 `min(目标车道覆盖值, 共享车型上限)`，非目标车道取 XML 默认车道限速与共享车型上限的组合。`target_*` 只统计路段相位（`on_road_phase`）且位于目标车道的样本。
- 响应判据：每臂每种子在脉冲 4 窗内 `pulse_target_samples > 0` 且 `pulse_target_cap_samples > 0`；一个场景某臂要求 5 个种子全部满足。
- 配对差值：每种子同场景三臂共享同一派生网与种子对。`gain% = 100·(C_fixed108 − C_arm)/C_fixed108`（正值表示相对恒 108 节省成本）；`exit_loss% = 100·(E_fixed108 − E_arm)/E_fixed108`；`ΔC = C_arm − C_fixed108`。`segment vs shared` 主比较：`ΔC_vs_shared = C_segment − C_shared`，`gain_vs_shared% = 100·(C_shared − C_segment)/C_shared`（正值表示分路段更省）；同时报告出口差、控制区速度差、目标路段速度差与目标路段有效覆盖率差。
- 不确定性：每场景每对比用 5 个种子的配对均值、样本 sd 与双侧 95% t 区间（df=4，t=2.776）；dev 3 种子只作描述，不用于确认判定。

## 判定规则（确认矩阵）

逐格完整性/静态/输入失败或 `--check` 不一致 → 整矩阵 `invalid`，不产出结果。否则每个场景分别判定：

1. **分路段臂 vs 恒 108**（及并列报告共享臂 vs 恒 108）：任一配对 `exit_loss% > 2%` → `exit_guard`；任一配对无响应 → `inactive`；否则均值 `gain% ≤ 1%` → `no_gain`；均值 `>1%` 且 95% CI 下界 `>1%` → `candidate`；其余 → `inconclusive`。顺序为 `inactive` → `exit_guard` → `no_gain` → `candidate` → `inconclusive`。
2. **机制增量（主比较）`segment vs shared`**：5 个配对 `ΔC_vs_shared` 的 95% CI 上界 `< 0` → `segment_better`；下界 `> 0` → `shared_better`；其余（含 0）→ `inconclusive`。同时逐场景报告 `gain_vs_shared%` 均值与区间；不以单种子/窗口作判定。
3. **总判定**：
   - `supported`：4 个场景分路段臂 vs 恒 108 全部 `candidate`，且 4 个场景机制增量全部 `segment_better`（可用收益成立；分路段若只优于共享臂但仍劣于恒 108，不判可用收益）。
   - `no_engineering_benefit`：4 个场景分路段臂 vs 恒 108 全部属于 `no_gain` 或 `exit_guard` 或 `inactive`（机制增量是否出现单独报告；不把“优于共享但仍劣于恒 108”算作可用收益）。
   - `inconclusive`：其余情况（含部分场景 candidate、或可用收益与机制增量不一致）。
- 不做跨场景合并检验，不因结果追加种子/改阈值/换窗；`shared_vsl` 与 `segment_vsl` 的逐 seed 差值、各场景分项全部保留在结果 JSON 中。

## 校验与失效

每格 120 窗齐全；时间 `t=30k`；字段有限非负；`limit` 与计划逐窗重放一致；`mechanism` 与期望机制一致；共享臂每窗 `rsu_target=true`、`broadcasts=30`、共享表至少发生一次变化；分路段臂每窗 `rsu_target=false`、`broadcasts=0`、`shared_caps_base=true`，且 `segment_writes` 合计等于目标数 × 计划段数；每次写入后 `getSingleLaneInfo` 回读的 `speedLimit` 与目标毫秒值误差 ≤1e-3；`0 < merge ≤ zone ≤ vehicle_ticks`；逐车道排序/唯一、汇总与 `zone/sum/latched/cap/over/close` 一致；`target_cap/target_over ≤ target ≤ vehicle_ticks`；`entered_road` 为 `[1,5]` 且单调；每窗 `entered = 累计 exits + remaining`；同种子对全部三臂逐窗 `entered + pending` 相等；共享臂 `shared_vsl` 在脉冲前（`t ≤ pulse_start_s`）整行与 `fixed108` 一致；分路段臂在脉冲前所有物理交通字段与 `fixed108` 一致（只比较 `zone/zone_sum/merge/merge_sum/flow/exits/entered/entered_road/remaining/pending/pending_peak/pending_mean/waiting/vehicle_ticks/queue_max_m/queue_mean_m`，不比较 `latched/cap/over/close/target*/lanes/broadcasts/rsu_target/segment_writes` 诊断字段）。任一失败或输入指纹前后漂移 → 矩阵 `invalid`；保留失败记录，不做静默重跑/补种子。

## 复算与产出

```powershell
cargo build --release --locked --example vsl_segment_matrix
python benchmarks/vsl/segment_vsl/run.py runs/segment_dev --stage dev
python benchmarks/vsl/segment_vsl/run.py runs/segment_dev --stage dev --check
python benchmarks/vsl/segment_vsl/run.py runs/segment_v1 --stage confirm
python benchmarks/vsl/segment_vsl/run.py runs/segment_v1 --stage confirm --check
```

产出：确认结果 `results.json`、报告 `REPORT.md`（记录逐场景三臂摘要、逐种子配对、机制增量、完整性校验与判定）；开发结果 `dev_results.json` 仅作观察器/门禁验证。未改 `src/`、默认标定、`LS_*`、协议或训练。
