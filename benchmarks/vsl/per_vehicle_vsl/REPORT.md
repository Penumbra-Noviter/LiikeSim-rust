# 0.5.0 第三阶段候选一 · 逐车 VSL 确认矩阵报告

**判定：`no_engineering_benefit`。** 四个 highM 需求时间结构、5 对新配对种子、同一开环 60 km/h 120 s 脉冲规则下，逐车 VSL 臂相对恒 108 四个场景全部 `no_gain`（成本均值 −1.42% 至 −0.15%，即成本上升），共享 VSL 臂也全部 `no_gain`。逐车相对共享的主比较在四个场景均为 `inconclusive`（配对成本差 95% 区间全部跨 0）。逐车权限把脉冲段实际有效限速覆盖率从共享的 0.458–0.500 提高到 0.965–0.973，但在这个开环规则下没有带来成本改善，也没有统计上可分辨的增量收益；不宣称闭环策略收益或跨引擎等价。

[预注册](PREREGISTRATION.md)、[驱动](run.py)、观察器 `examples/vsl_vehicle_matrix.rs`、共享需求构造与 `examples/common/mod.rs` 在接触确认种子前提交（`02cd742`）；确认样本 60 格全部有效、无重跑/补种子。开发阶段（3 对种子、36 格）先完成观察器与校验验证（`dev_results.json`），不进入确认统计。**仅 Rust `ideal`**；未改 `src/`、默认标定、`LS_*`、协议或训练，未运行 Java。

## 确认矩阵与动作规则

- 复用 0.5.0 第二阶段四个 highM 需求时间结构：`stagger`、`ramp_pulse`、`rapid_fall`、`multi_cycle`（`demand_structure/profiles.py` 派生网，入口总需求不变）。
- 每种子对 × 场景三臂：`fixed108`（RSU 108 全程）、`shared_vsl`（RSU 108→60→108）、`vehicle_vsl`（与共享臂字节相同的 plan，经 ADR-43 逐车研究 seam，不写共享表）。脉冲均长 120 s：`stagger` 1200–1320、`ramp_pulse` 1500–1620（`pulse-at`）、`rapid_fall` 1800–1920、`multi_cycle` 900–1020。
- 确认种子：需求 64101..64105、交互 74101..74105；固定样本量 5。观察窗 30 s × 120，控制期 `(180, 3600]`。
- 口径：`C = 控制期在网车秒 + 入口等待车秒`；`gain% = 100·(C_fixed108 − C_arm)/C_fixed108`（正值节省）；`exit_loss%` 同理（正值损失）。`vehicle vs shared` 主比较：`ΔC = C_vehicle − C_shared`（负值逐车更省）。均值与双侧 95% t 区间（df=4，t=2.776）。有效覆盖率 `cap/zone`（控制区样本中有效限速等于当前计划限速的比例）。
- 边界：恒定 108 与共享臂沿用共享车型表（区外同车型也受读写），逐车臂只在控制区生效；因此 `vehicle vs shared` / `vs fixed108` 的差值包含空间范围差，不能单独归因于某一分支。本轮仅验证该开环脉冲规则，不证明其他规则/场景/闭环策略的优劣。

## 逐场景三臂摘要（5 种子均值）

| 场景 | 臂 | 成本 C s | 出口辆 | 控制区均速 km/h | 控制期有效覆盖 | 脉冲段有效覆盖 | 相对 108 判定 |
|---|---|---:|---:|---:|---:|---:|---|
| `stagger` | `fixed108` | 823,645.1 | 2878.6 | 37.63 | 0.470 | — | — |
| `stagger` | `shared_vsl` | 845,442.0 | 2866.8 | 37.17 | 0.471 | 0.500 | `no_gain` |
| `stagger` | `vehicle_vsl` | 834,725.7 | 2872.6 | 37.31 | 0.973 | 0.965 | `no_gain` |
| `ramp_pulse` | `fixed108` | 1,059,189.6 | 2822.0 | 36.48 | 0.478 | — | — |
| `ramp_pulse` | `shared_vsl` | 1,073,295.3 | 2817.8 | 36.44 | 0.481 | 0.483 | `no_gain` |
| `ramp_pulse` | `vehicle_vsl` | 1,074,263.9 | 2816.0 | 36.33 | 0.974 | 0.968 | `no_gain` |
| `rapid_fall` | `fixed108` | 1,734,032.8 | 2878.4 | 35.63 | 0.477 | — | — |
| `rapid_fall` | `shared_vsl` | 1,741,287.5 | 2874.0 | 35.42 | 0.472 | 0.458 | `no_gain` |
| `rapid_fall` | `vehicle_vsl` | 1,736,629.6 | 2877.6 | 35.63 | 0.974 | 0.973 | `no_gain` |
| `multi_cycle` | `fixed108` | 551,691.2 | 2893.2 | 35.45 | 0.467 | — | — |
| `multi_cycle` | `shared_vsl` | 558,714.5 | 2897.4 | 35.48 | 0.468 | 0.478 | `no_gain` |
| `multi_cycle` | `vehicle_vsl` | 553,120.8 | 2897.6 | 35.59 | 0.974 | 0.973 | `no_gain` |

`fixed108` 的 `pulse` 段不存在（plan 全程 108），脉冲有效覆盖为 `—`；共享臂控制期有效覆盖约 0.47 是既有共享车型表机制的结果，非本轮新增诊断。逐车臂脉冲段有效覆盖均值 0.965–0.973，明显高于共享臂 0.458–0.500；脉冲段均速（`pulse_zone_speed`）见 `results.json` 的 `cells`。

## 配对差值（5 对种子均值 [95% t 区间]）

| 场景 | 臂 | `gain%` vs 108 [95% CI] | `exit_loss%` 均值 / 最大 | ΔC s（臂−108） | 判定 |
|---|---|---:|---:|---:|---|
| `stagger` | `shared_vsl` | −2.67 [−4.65, −0.69] | 0.41 / 0.81 | +21,796.9 | `no_gain` |
| `stagger` | `vehicle_vsl` | −1.38 [−3.37, +0.61] | 0.21 / 0.72 | +11,080.6 | `no_gain` |
| `ramp_pulse` | `shared_vsl` | −1.33 [−2.39, −0.28] | 0.15 / 0.60 | +14,105.6 | `no_gain` |
| `ramp_pulse` | `vehicle_vsl` | −1.42 [−2.25, −0.60] | 0.21 / 0.46 | +15,074.3 | `no_gain` |
| `rapid_fall` | `shared_vsl` | −0.42 [−0.82, −0.02] | 0.15 / 0.55 | +7,254.7 | `no_gain` |
| `rapid_fall` | `vehicle_vsl` | −0.15 [−0.54, +0.24] | 0.03 / 0.34 | +2,596.8 | `no_gain` |
| `multi_cycle` | `shared_vsl` | −1.14 [−4.14, +1.86] | −0.15 / 0.03 | +7,023.3 | `no_gain` |
| `multi_cycle` | `vehicle_vsl` | −0.26 [−2.94, +2.42] | −0.15 / 0.00 | +1,429.6 | `no_gain` |

四个场景 `exit_loss%` 最大 0.81%（<2% 护栏），均未触发 `exit_guard`；但全部成本均值未超过 1% 门槛，且逐车臂相对恒 108 没有正向区间下界，均 `no_gain`。

## 主比较：逐车 vs 共享（5 对种子）

| 场景 | 机制判定 | ΔC s（逐车−共享）[95% CI] | `gain_vs_shared%` [95% CI] | 出口损失差均值 / 最大（正=逐车少出口） | 有效覆盖差（逐车−共享） | 脉冲有效覆盖差 | 控制区均速差 km/h |
|---|---|---:|---:|---:|---:|---:|---:|
| `stagger` | `inconclusive` | −10,716.4 [−30,207.8, +8,775.0] | +1.25 [−0.98, +3.47] | −0.20 / 0.10 | +0.502 | +0.465 | +0.14 |
| `ramp_pulse` | `inconclusive` | +968.6 [−3,307.0, +5,244.3] | −0.09 [−0.48, +0.30] | +0.06 / 0.21 | +0.493 | +0.486 | −0.11 |
| `rapid_fall` | `inconclusive` | −4,657.8 [−13,365.0, +4,049.3] | +0.27 [−0.24, +0.78] | −0.13 / 0.07 | +0.502 | +0.515 | +0.22 |
| `multi_cycle` | `inconclusive` | −5,593.7 [−14,546.8, +3,359.5] | +0.86 [−0.82, +2.54] | −0.01 / 0.21 | +0.506 | +0.495 | +0.11 |

四场景配对成本差的 95% 区间均跨 0：逐车权限在本轮没有统计上可分辨的增量收益方向（点估计三场略低、一场略高），但覆盖差稳定为约 +0.49 至 +0.52（脉冲段）且在四场一致。

## 总判定与完整性

- 总判定 `no_engineering_benefit`：`usable_benefit_all_scenarios=false`、`mechanism_increment_all_scenarios=false`；`vehicle_verdicts` 四场全 `no_gain`，`mechanism_verdicts` 四场全 `inconclusive`。按预注册，逐车只优于共享但仍劣于 108 不算可用收益；本轮连“优于共享”的区间也未成立。
- 完整性与校验：确认 60/60 格、开发 36/36 格通过观察器/驱动校验；`shared_vsl` 与 `vehicle_vsl` 使用同一 plan JSON；脉冲前共享臂与 `fixed108` 整行一致、逐车臂与 `fixed108` 的物理交通字段逐窗一致；逐窗守恒、到达一致、车道汇总一致；逐车臂每窗 `shared_caps_base=true`（共享表从未被写入），共享臂每窗 `broadcasts=30`、逐车臂 `broadcasts=0`；`--check` 离线复核 dev/confirm 均通过。
- 开发阶段（3 对新种子，36 格，`runs/per_vehicle_dev/`）只用于观察器/动作校验：逐车臂四场均为 `no_gain`（`gain%` −1.28% 至 −0.32%）且脉冲有效覆盖 0.97 左右，机制对比四场均 `inconclusive`；不进确认统计。
- 输入指纹（`runs/per_vehicle_v1/inputs.json` 关键 SHA-256 前缀）：预注册 `712cb6af4e8f`、驱动 `72239d80b505`、观察器 `2f33102be6b9`、`highM.xml` `a71a9ab5114a`、可执行 `2900ac56ef39`；运行前后一致。

## 复算

在仓库根使用已构建的 release 示例二进制；`--check` 只读重放与重算，不启动仿真。

```powershell
cargo build --release --locked --example vsl_vehicle_matrix
python benchmarks/vsl/per_vehicle_vsl/run.py runs/per_vehicle_dev --stage dev --check
python benchmarks/vsl/per_vehicle_vsl/run.py runs/per_vehicle_v1 --stage confirm --check
```

本机原始窗口与结果在 `runs/per_vehicle_dev/`、`runs/per_vehicle_v1/`（`runs/` 不入 Git）。本报告结论只适用于该 4 场景、新 5 对种子、开环 60 km/h 120 s 脉冲规则、Rust `ideal` 与 ADR-43 逐车研究 seam 的当前语义；不外推到闭环策略、跟驰分支扩展、无线模式、Java 跨引擎或长期 `LS_*` 开关。
