# 0.5.0 第三阶段候选三 · 匝道流量控制确认矩阵预注册

日期：2026-12-30。基线：`abc7478`。用户 2026-12-30 在交接后指示继续第三阶段剩余候选；本轮按 [ADR-51](../../../reference/adr.md#adr-51) 以既有协议 `setLaneOpen` 作为匝道入口开/关闸门执行：**仅 Rust `ideal`，不改 `src/`、默认仿真路径、默认标定、`LS_*`、既有协议或训练接口，不运行 Java 对拍、不恢复训练**。本预注册、驱动与观察器在接触 dev/确认种子前冻结；VSL 与匝道协同控制不在本轮范围（路线图要求第 2/3 项各自单独验证有收益后再考虑）。

## 研究问题与边界

- 研究问题：在相同 highM 四个需求时间结构、相同新配对种子和相同开环动作窗口下，用既有协议 `setLaneOpen(5,1,0/1)` 对 highM 匝道入口车道 `(edge=5, lane=1)` 施加周期开/关闸门（120 s 窗口内 4 个周期，每周期关 27 s、开 3 s），能否通过直接调节匝道供给改变出口与入口等待代价，并相对恒 108 或共享 VSL 产生可用成本收益。
- 机制（`ramp_gate` 臂）：不写 RSU 目标、不写共享车型表；按计划在整秒网格经 `lane_api::dispatch("setLaneOpen", ...)` 对 `(edge=5, lane=1)` 写入 `isOpen=0/1`，每次写入立即经 `getSingleLaneInfo` 的 `isOpen` 回读并要求整数完全相等。`fixed108`/`shared_vsl` 臂沿用 `RSU_1` 共享 VSL；`ramp_gate` 臂共享车型上限保持基础值（`shared_caps_base=true`），其他车道保持 XML 默认 30 m/s。
- 已知边界：既有协议没有逐车计量放行 API；`setLaneOpen` 语义是车道开闭（关闭时阻止 road 5 新投放并进入既有 `deferred` 等待队列，不驱逐 road 5 已有车辆，也不影响其经 `(5,1)→(2,3)` 驶出）；road 5 为单车道，关闭不影响换道；打开时整秒投放机会受 `entry_clear`（`SEEN_DISTANCE=10 m`）约束，因此这是开环周期闸门而非逐车计量信号灯，亦不改变 `LS_DEMAND_STACK`（默认关，计数模型）。结论只适用于当前 Rust `ideal` 语义与该路网/动作计划。

## 场景、动作规则与臂

复用 0.5.0 第二阶段四个 highM 需求时间结构（`demand_structure/profiles.py` 的 `build_net` 派生网，各入口总需求与 highM 相同）：`stagger`、`ramp_pulse`、`rapid_fall`、`multi_cycle`。步长 0.1 s、总时长 3600 s、预热 180 s，30 s 窗口共 120 个。每场景的动作窗口与既有共享 VSL 60 km/h 120 s 脉冲同起点：

| 场景 | 窗口起点 s | 窗口 | 来源（0.5.0 第二阶段预注册） |
|---|---:|---|---|
| `stagger` | 1200 | 1200–1320 | `pulse-1200` |
| `ramp_pulse` | 1500 | 1500–1620 | `pulse-at` |
| `rapid_fall` | 1800 | 1800–1920 | `pulse-1800` |
| `multi_cycle` | 900 | 900–1020 | `pulse-900` |

每个种子对 × 场景跑三臂：

| 臂 | 机制 | 目标/动作计划 |
|---|---|---|
| `fixed108` | `shared`（`try_rsu_set_speed_limit`） | 全程 108 km/h（与既有基准同口径） |
| `shared_vsl` | `shared`（`try_rsu_set_speed_limit`） | 场景开环计划：108 → 60（120 s）→ 108 |
| `ramp_gate` | `gate`（`setLaneOpen`，目标 `5:1`） | 全程不写 RSU；窗口内 4 个周期：每周期 `[30k, 30k+27)` 关闭、`[30k+27, 30k+30)` 打开（k=0..3），窗口外及窗口末段保持打开 |

- `shared` 机制按既有 schedule 时序（首次 tick=1 步后设置首段目标；段边界在 `start_s+0.1 s` 处提交目标）。
- `gate` 机制在相同 tick 网格提交开闭段边界（首个开段在 tick=1 步后提交；每周期关闭 27 s、打开 3 s；最后一个开段从 `start+117` 延续到 3600）；`gate` 臂全程 `rsu_target=false`、`broadcasts=0`、共享车型表保持基础值，`fixed108`/`shared_vsl` 臂不写任何车道开闭覆盖层。
- 三臂共享 `LS_SEED = interaction_seed`、`LS_DEMAND_SEED = demand_seed`，其余 `LS_*` 清空；每格独立进程从 0 秒开始。诊断目标车道：共享臂为 `(2,1..3)`（同分路段研究口径），闸门臂为 `(5,1)`。

## 种子与阶段

- **dev**：3 对新种子：需求种子 `66001..66003`、交互种子 `76001..76003`（编号 1–3），全部 4 场景 × 3 臂 = 36 格；只用于验证观察器、命令回读、开闭闸门语义、守恒、确定性/输入指纹与聚合；不进入确认样本。
- **确认**：5 对新种子：需求种子 `66101..66105`、交互种子 `76101..76105`（编号 1–5），4 场景 × 3 臂 = **60 格**。固定样本量 5，不追加、不替换、不因中间结果变更场景/窗口/周期/目标/阈值；不与既有 62001–62005/72001–72005、63001–63105/73001–73105、64001–64105/74001–74105、65001–65003/75001–75003、65101–65105/75101–75105 重叠。
- 阶段结果分别写 `dev_results.json` 与 `results.json`；`inputs.json`/`dev_inputs.json` 冻结本文件、驱动 `run.py`、`demand_structure/profiles.py`、`examples/vsl_ramp_matrix.rs`、`examples/common/mod.rs`、`networks/highM.xml`、可执行文件与四个派生网字节。`--check` 离线重放校验与结果逐字节比较，不启动仿真。

## 指标与口径

- 窗口为左开右闭 30 s 窗（`t = 30…3600`）；控制期 `(180,3600]` 共 114 窗；动作窗为 `(start, start+120]` 共 4 窗。`C = Σ_{t>180}(vehicle_ticks + waiting)/10`（在网车秒 + 入口等待车秒，含期末未完成行程）；`E = Σ_{t>180} exits`（路段 4 出口）。`waiting` 为每 tick `deferred_total()` 累加（总入口等待）；各入口累计 `blocked` 取自 `spawn_stats().per_road`，`ramp_waiting_s = blocked(road 5, t=3600) − blocked(road 5, t=180)`（`mainline_waiting_s` 同理取 road 1），作为入口等待代价的逐入口分解。
- 每臂每场景每种子摘要：`cost_s`、`vehicle_s`、`waiting_s`、`ramp_waiting_s`、`mainline_waiting_s`、`exits`、`flow`、控制区均速 `zone_speed_kmh`、合流均速 `merge_speed_kmh`、控制区/目标有效覆盖率、动作窗（4 窗）内的 `pulse_zone_speed_kmh`、`pulse_merge_speed_kmh`、`pulse_exits`、`pulse_flow`、`pulse_ramp_entered`、`pulse_ramp_blocked`、`pulse_mainline_entered`、`pulse_pending_peak`，以及闸门计数 `gate_writes_total`、`pulse_gate_writes`、`pulse_gate_closed_ticks`、`control_gate_closed_ticks`。
- `cap` 定义：样本中**有效限速等于当前计划限速**的样本数。共享臂取 `type_max_speed`；闸门臂取 `min(目标车道覆盖值, 共享车型上限)`（全程 108 km/h 基线，仅作诊断，不代表控制动作）。
- 响应判据：`shared_vsl` 臂在动作窗 4 窗内 `pulse_target_samples > 0` 且 `pulse_target_cap_samples > 0`（沿用分路段研究口径）；`ramp_gate` 臂在动作窗内 `pulse_gate_closed_ticks > 0` 且 `pulse_ramp_blocked > 0`（关闸确实发生且造成 ramp 入口受阻/顺延）。
- 配对差值：每种子同场景三臂共享同一派生网与种子对。`gain% = 100·(C_fixed108 − C_arm)/C_fixed108`（正值表示相对恒 108 节省成本）；`exit_loss% = 100·(E_fixed108 − E_arm)/E_fixed108`；`ΔC = C_arm − C_fixed108`。`ramp_gate vs shared_vsl` 主比较：`ΔC_vs_shared = C_ramp_gate − C_shared_vsl`，`gain_vs_shared% = 100·(C_shared_vsl − C_ramp_gate)/C_shared_vsl`（正值表示闸门更省）；同时报告出口差、控制区/合流均速差、入口等待差与动作窗 ramp 进入/受阻差。
- 不确定性：每场景每对比用 5 个种子的配对均值、样本 sd 与双侧 95% t 区间（df=4，t=2.776）；dev 3 种子只作描述，不用于确认判定。

## 判定规则（确认矩阵）

逐格完整性/静态/输入失败或 `--check` 不一致 → 整矩阵 `invalid`，不产出结果。否则每个场景分别判定：

1. **闸门臂 vs 恒 108**（及并列报告共享臂 vs 恒 108）：任一配对 `exit_loss% > 2%` → `exit_guard`；任一配对无响应 → `inactive`；否则均值 `gain% ≤ 1%` → `no_gain`；均值 `>1%` 且 95% CI 下界 `>1%` → `candidate`；其余 → `inconclusive`。顺序为 `inactive` → `exit_guard` → `no_gain` → `candidate` → `inconclusive`。
2. **机制增量（主比较）`ramp_gate vs shared_vsl`**：5 个配对 `ΔC_vs_shared` 的 95% CI 上界 `< 0` → `ramp_better`；下界 `> 0` → `shared_better`；其余（含 0）→ `inconclusive`。同时逐场景报告 `gain_vs_shared%` 均值与区间；不以单种子/窗口作判定。
3. **总判定**：
   - `supported`：4 个场景闸门臂 vs 恒 108 全部 `candidate`，且 4 个场景机制增量全部 `ramp_better`（可用收益成立；闸门若只优于共享臂但仍劣于恒 108，不判可用收益）。
   - `no_engineering_benefit`：4 个场景闸门臂 vs 恒 108 全部属于 `no_gain` 或 `exit_guard` 或 `inactive`（机制增量是否出现单独报告；不把“优于共享但仍劣于恒 108”算作可用收益）。
   - `inconclusive`：其余情况（含部分场景 candidate、或可用收益与机制增量不一致）。
- 不做跨场景合并检验，不因结果追加种子/改阈值/换窗；`shared_vsl` 与 `ramp_gate` 的逐 seed 差值、各场景分项全部保留在结果 JSON 中。

## 校验与失效

每格 120 窗齐全；时间 `t=30k`；字段有限非负；`limit` 与计划逐窗重放一致（闸门臂恒 108）；`mechanism` 与期望机制一致；共享臂每窗 `rsu_target=true`、`broadcasts=30`、共享表至少发生一次变化；闸门臂每窗 `rsu_target=false`、`broadcasts=0`、`shared_caps_base=true`，`gate_writes`/`gate_closed_ticks`/`gate_open` 与计划逐窗重放一致（每窗写入数、关闭 tick 数、窗末开闭状态），写入总数等于目标数 1 × 计划段数 9，每次写入后 `getSingleLaneInfo` 回读的 `isOpen` 与目标整数完全相等；`0 < merge ≤ zone ≤ vehicle_ticks`；逐车道排序/唯一、汇总与 `zone/sum/latched/cap/over/close` 一致；`target_cap/target_over ≤ target ≤ vehicle_ticks`；`entered_road` 为 `[1,5]` 且 `entered` 与 `blocked` 各单调不减；每窗 `entered = 累计 exits + remaining`；同种子对全部三臂逐窗 `entered + pending` 相等；共享臂 `shared_vsl` 在动作窗前（`t ≤ pulse_start_s`）整行与 `fixed108` 一致；闸门臂在动作窗前所有物理交通字段与 `fixed108` 一致（只比较 `zone/zone_sum/merge/merge_sum/flow/exits/entered/entered_road/remaining/pending/pending_peak/pending_mean/waiting/vehicle_ticks/queue_max_m/queue_mean_m`，不比较 `latched/cap/over/close/target*/lanes/broadcasts/rsu_target/gate_*/limit` 诊断字段）。任一失败或输入指纹前后漂移 → 矩阵 `invalid`；保留失败记录，不做静默重跑/补种子。

## 复算与产出

```powershell
cargo build --release --locked --example vsl_ramp_matrix
python benchmarks/vsl/ramp_control/run.py runs/ramp_dev --stage dev
python benchmarks/vsl/ramp_control/run.py runs/ramp_dev --stage dev --check
python benchmarks/vsl/ramp_control/run.py runs/ramp_v1 --stage confirm
python benchmarks/vsl/ramp_control/run.py runs/ramp_v1 --stage confirm --check
```

产出：确认结果 `results.json`、报告 `REPORT.md`（记录逐场景三臂摘要、逐种子配对、机制增量、失败与判定）；开发结果 `dev_results.json` 仅作观察器/门禁验证。未改 `src/`、默认标定、`LS_*`、协议或训练。
