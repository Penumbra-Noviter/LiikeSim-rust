# 0.5.0 第三阶段候选三 · 匝道流量控制确认矩阵报告

**判定：`no_engineering_benefit`。** 四个 highM 需求时间结构、5 对新配对种子、同一开环 120 s 窗口（`ramp_gate` 臂为 4 个「关 27 s / 开 3 s」周期）下，`ramp_gate` 臂相对恒 108 四个场景全部 `no_gain`（成本均值 −0.22% 至 +0.66%，最大出口损失 0.49%）；相对 `shared_vsl` 的机制比较在 `stagger`、`ramp_pulse`、`multi_cycle` 为 `ramp_better`、`rapid_fall` 为 `inconclusive`，三个 `ramp_better` 来自共享 VSL 相对恒 108 增加成本，而非闸门臂优于恒 108。闸门臂动作可测：脉冲 4 窗内闸门关闭 1,080 tick、ramp 入网 33.6–46.0 → 8.0 辆/格、控制区均速明显抬升，但未转化为相对恒 108 的可用成本收益。

[预注册](PREREGISTRATION.md)、驱动 [run.py](run.py)、观察器 `examples/vsl_ramp_matrix.rs` 与单测 [test_vsl_ramp_matrix.py](../../../tests/test_vsl_ramp_matrix.py) 在接触 dev/确认种子前提交；[ADR-51](../../../reference/adr.md#adr-51) 记录独立 ADR、既有协议 `setLaneOpen` 闸门语义与边界。确认 60/60 格与开发 36/36 格全部有效、无重跑/补种子。**仅 Rust `ideal`**；未改 `src/`、默认标定、`LS_*`、协议或训练，未运行 Java。

## 确认矩阵与动作规则

- 复用 0.5.0 第二阶段四个 highM 需求时间结构：`stagger`、`ramp_pulse`、`rapid_fall`、`multi_cycle`（`demand_structure/profiles.py` 派生网，入口总需求不变）。
- 每种子对 × 场景三臂：`fixed108`（RSU 108 全程）、`shared_vsl`（RSU 108→60→108，120 s 脉冲）、`ramp_gate`（与共享臂同一 120 s 窗口：4 个周期，每周期关 27 s、开 3 s；经 `lane_api::dispatch("setLaneOpen", ...)` 对匝道入口 `(edge=5, lane=1)` 写 `isOpen=0/1`，不写 RSU 目标/共享车型表，其他车道保持 XML 默认 30 m/s）。
- 动作窗口：`stagger` 1200–1320、`ramp_pulse` 1500–1620、`rapid_fall` 1800–1920、`multi_cycle` 900–1020（与既有共享 VSL 脉冲同起点、长 120 s）。
- 确认种子：需求 66101..66105、交互 76101..76105（编号 1–5）；开发种子 66001..66003 / 76001..76003（36 格，不进确认统计）。固定样本量 5。
- 窗口 30 s × 120，控制期 `(180, 3600]`；`C = 控制期在网车秒 + 入口等待车秒`（`waiting` 为每 tick `deferred_total()` 累加）；`ramp_waiting_s` 为控制期 road 5 累计 `blocked` 增量（逐入口入口等待代价分解，road 1 为 `mainline_waiting_s`）；`gain% = 100·(C_fixed108 − C_arm)/C_fixed108`（正值节省）；`exit_loss%` 同理（正值损失）。`ramp_gate vs shared_vsl` 主比较：`ΔC = C_ramp_gate − C_shared_vsl`（负值闸门更省），`gain_vs_shared% = 100·(C_shared_vsl − C_ramp_gate)/C_shared_vsl`。
- 机制边界：既有协议无逐车计量放行 API；`setLaneOpen` 语义是入口车道开闭（关闭时阻止 road 5 新投放并进入既有 `deferred` 等待队列，不驱逐 road 5 已有车辆、也不影响其经 `(5,1)→(2,3)` 驶出；road 5 单车道无换道）；打开时整秒投放受 `entry_clear`（`SEEN_DISTANCE=10 m`）约束，开 3 s 约提供 3 个整秒投放机会。闸门臂的目标有效覆盖率 1.000 是 108 km/h 基线诊断值（`min(车道默认值, 共享车型上限)` 与当前 `limit=108` 相等），**不代表控制动作**。

## 逐场景三臂摘要（5 种子均值）

| 场景 | 臂 | 成本 C s | 出口辆 | 控制区均速 km/h | 合流均速 km/h | 入口等待 s（ramp / mainline） | 动作窗控制区均速 km/h | 动作窗 ramp 进入 / 受阻 | 相对 108 判定 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| `stagger` | `fixed108` | 900,040.5 | 2899.4 | 37.37 | 37.09 | 12,481 / 723,248 | 39.62 | 33.6 / 16.4 | — |
| `stagger` | `shared_vsl` | 911,034.6 | 2892.8 | 37.00 | 36.68 | 11,093 / 735,261 | 36.32 | 33.6 / 20.8 | `no_gain` |
| `stagger` | `ramp_gate` | 893,814.1 | 2899.8 | 37.09 | 37.26 | 26,945 / 699,330 | 62.69 | 8.0 / 1,646.2 | `no_gain` |
| `ramp_pulse` | `fixed108` | 1,129,575.0 | 2849.6 | 36.46 | 37.27 | 351,910 / 608,151 | 35.71 | 46.0 / 2,879.2 | — |
| `ramp_pulse` | `shared_vsl` | 1,154,430.4 | 2832.8 | 35.91 | 36.69 | 362,977 / 620,885 | 32.87 | 45.0 / 2,936.0 | `no_gain` |
| `ramp_pulse` | `ramp_gate` | 1,132,462.6 | 2846.0 | 37.44 | 38.25 | 409,195 / 557,011 | 71.15 | 8.0 / 5,598.4 | `no_gain` |
| `rapid_fall` | `fixed108` | 1,738,905.6 | 2899.6 | 36.40 | 37.02 | 138,793 / 1,428,331 | 28.83 | 33.6 / 13,574.8 | — |
| `rapid_fall` | `shared_vsl` | 1,747,657.2 | 2894.2 | 36.08 | 36.73 | 140,158 / 1,434,895 | 26.12 | 33.0 / 13,582.4 | `no_gain` |
| `rapid_fall` | `ramp_gate` | 1,740,038.7 | 2896.4 | 36.21 | 36.68 | 156,041 / 1,412,413 | 33.93 | 8.0 / 15,225.0 | `no_gain` |
| `multi_cycle` | `fixed108` | 527,697.5 | 2917.0 | 36.39 | 36.39 | 13,092 / 343,587 | 28.95 | 34.4 / 500.6 | — |
| `multi_cycle` | `shared_vsl` | 546,597.0 | 2907.0 | 35.69 | 35.68 | 13,572 / 360,181 | 26.33 | 34.0 / 518.6 | `no_gain` |
| `multi_cycle` | `ramp_gate` | 528,523.8 | 2912.8 | 36.29 | 36.21 | 19,882 / 337,536 | 40.17 | 8.0 / 2,291.8 | `no_gain` |

`ramp_gate` 每格总写入 9 次（tick 1 初始开 + 8 个段边界）、动作窗关闭 1,080 tick（4 窗 × 270）。闸门臂脉冲段 ramp 入网固定 8.0 辆（每周期打开 3 s 至多 3 个整秒投放机会），控制区均速在动作窗明显抬升（33.9–71.2 km/h vs 恒 108 28.8–39.6 km/h），同时 ramp 入口等待由关闭闸门直接增加（`ramp_waiting_s` 均值 26,945 / 409,195 / 156,041 / 19,882 s），主路等待相应减少；总成本几乎相抵。

## 配对差值（vs 恒 108，5 对种子均值 [95% t 区间]）

| 场景 | 臂 | `gain%` [95% CI] | `exit_loss%` 均值 / 最大 | ΔC s（臂−108）[95% CI] | 判定 |
|---|---|---:|---:|---:|---|
| `stagger` | `shared_vsl` | −1.32 [−3.05, +0.42] | 0.23 / 0.49 | +10,994.2 [−5,849.0, +27,837.3] | `no_gain` |
| `stagger` | `ramp_gate` | 0.66 [−0.73, +2.06] | −0.01 / 0.31 | −6,226.4 [−20,037.2, +7,584.5] | `no_gain` |
| `ramp_pulse` | `shared_vsl` | −2.25 [−3.59, −0.91] | 0.59 / 0.91 | +24,855.4 [+11,303.3, +38,407.5] | `no_gain` |
| `ramp_pulse` | `ramp_gate` | −0.22 [−1.08, +0.64] | 0.13 / 0.49 | +2,887.6 [−7,004.1, +12,779.2] | `no_gain` |
| `rapid_fall` | `shared_vsl` | −0.51 [−0.89, −0.13] | 0.19 / 0.35 | +8,751.5 [+2,879.9, +14,623.1] | `no_gain` |
| `rapid_fall` | `ramp_gate` | −0.04 [−0.57, +0.49] | 0.11 / 0.38 | +1,133.1 [−8,497.5, +10,763.8] | `no_gain` |
| `multi_cycle` | `shared_vsl` | −3.47 [−5.25, −1.68] | 0.34 / 0.58 | +18,899.5 [+6,466.4, +31,332.6] | `no_gain` |
| `multi_cycle` | `ramp_gate` | 0.02 [−1.91, +1.94] | 0.14 / 0.27 | +826.3 [−10,458.1, +12,110.7] | `no_gain` |

四个场景 `ramp_gate` 最大 `exit_loss%` 为 0.49%（<2% 护栏），均未触发 `exit_guard`；但平均 `gain%` 均 ≤1% 且 95% CI 下界不为正，全部 `no_gain`（逐种子 gain%：`stagger` 0.65/1.69/1.30/0.91/−1.22，`ramp_pulse` −0.44/−0.53/0.63/0.33/−1.09，`rapid_fall` 0.08/−0.56/0.53/0.09/−0.36，`multi_cycle` 0.28/−2.36/0.75/−0.39/1.81）。

## 主比较：闸门 vs 共享 VSL（5 对种子）

| 场景 | 机制判定 | ΔC s（闸门−共享）[95% CI] | `gain_vs_shared%` [95% CI] | 出口损失差均值 / 最大（正=闸门少出口） | 控制区均速差 km/h | ramp 等待差 s | 动作窗 ramp 入网差 |
|---|---|---:|---:|---:|---:|---:|---:|
| `stagger` | `ramp_better` | −17,220.5 [−27,709.3, −6,731.8] | +1.95 [+0.73, +3.17] | −0.24 / −0.10 | +0.09 | +15,851.8 | −25.6 |
| `ramp_pulse` | `ramp_better` | −21,967.8 [−33,491.5, −10,444.1] | +1.97 [+0.80, +3.15] | −0.47 / −0.38 | +1.53 | +46,218.0 | −37.0 |
| `rapid_fall` | `inconclusive` | −7,618.4 [−17,676.1, +2,439.3] | +0.47 [−0.14, +1.08] | −0.08 / +0.27 | +0.13 | +15,882.8 | −25.0 |
| `multi_cycle` | `ramp_better` | −18,073.2 [−26,515.8, −9,630.6] | +3.36 [+1.58, +5.15] | −0.20 / +0.03 | +0.60 | +6,309.8 | −26.0 |

三个 `ramp_better` 的成因是 `shared_vsl` 相对恒 108 明显增加成本（成本均值 +0.51% 至 +3.47%，四个场景全部为负 `gain%`），而 `ramp_gate` 相对恒 108 的成本均值仅 −0.22% 至 +0.66% 且均 `no_gain`；`rapid_fall` 配对 ΔC 区间跨 0（逐种子 ΔC −14,718.5 / +1,386.1 / −11,296.5 / −14,345.5 / +882.3 s）。闸门相对共享臂的另一个差异是 ramp 等待更高（动作窗入网被压到 8 辆），但总成本仍略低于共享臂，因主路等待下降更多；这不是相对恒 108 的收益。

## 总判定与完整性

- 总判定 `no_engineering_benefit`：`usable_benefit_all_scenarios=false`、`mechanism_increment_all_scenarios=false`；`ramp_verdicts` 四场全 `no_gain`，`mechanism_verdicts` 为 stagger/ramp_pulse/multi_cycle `ramp_better`、rapid_fall `inconclusive`。按预注册，闸门臂只优于共享但仍劣于恒 108 不算可用收益。
- 完整性与校验：确认 60/60 格、开发 36/36 格全部通过驱动校验；每格 120 窗、时间/机制/limit 重放一致；`shared` 臂每窗 `rsu_target=true`、`broadcasts=30` 且共享表发生过变化；`gate` 臂每窗 `rsu_target=false`、`broadcasts=0`、`shared_caps_base=true`，`gate_writes` / `gate_closed_ticks` / `gate_open` 与计划逐窗重放一致，写入总数 9 且每次写入后 `getSingleLaneInfo` 回读 `isOpen` 整数完全一致；逐车道排序/聚合、目标计数、`entered_road` 单调与守恒、`entered = 累计 exits + remaining` 与同种子对三臂 `entered + pending` 一致；`shared_vsl` 动作窗前整行与 `fixed108` 一致，`ramp_gate` 动作窗前物理交通字段与 `fixed108` 一致；`--check` 离线重放 dev/confirm 均通过。
- 开发阶段（3 对新种子，36 格，`runs/ramp_dev/`）只用于观察器/动作校验：总体 `inconclusive`，闸门四场 `stagger inconclusive`、`ramp_pulse no_gain`、`rapid_fall no_gain`、`multi_cycle inconclusive`，机制增量 `stagger/ramp_pulse/multi_cycle inconclusive`、`rapid_fall ramp_better`；不进确认统计。
- 输入指纹（`runs/ramp_v1/inputs.json` 关键 SHA-256 前缀）：预注册 `f4676644e9fa`、驱动 `0ca277963c03`、观察器 `014e7a28bb58`、`highM.xml` `a71a9ab5114a`、可执行 `a056de000b25`、`profiles.py` `9a6101df55b5`、`common/mod.rs` `89815261b4c5`；运行前后一致。

## 复算

在仓库根使用已构建的 release 示例二进制；`--check` 只读重放与重算，不启动仿真。

```powershell
cargo build --release --locked --example vsl_ramp_matrix
python benchmarks/vsl/ramp_control/run.py runs/ramp_dev --stage dev --check
python benchmarks/vsl/ramp_control/run.py runs/ramp_v1 --stage confirm --check
```

本机原始窗口与结果在 `runs/ramp_dev/`、`runs/ramp_v1/`（`runs/` 不入 Git）。本报告结论只适用于该 4 场景、新 5 对种子、开环 4×（关 27 s / 开 3 s）120 s 闸门计划、目标 `(edge=5, lane=1)`、默认 `LS_DEMAND_STACK` 关闭与当前 Rust `ideal` 语义；不外推到其他动作规则/周期/目标路段、闭环策略、逐车计量闸门、无线模式、Java 跨引擎或长期 `LS_*` 开关。VSL 与匝道协同控制按路线图要求仍不启动（分路段差异化限速已判 `no_engineering_benefit`，且需第 2/3 项各自单独验证有收益后再考虑）。
