# 0.5.0 第三阶段候选二 · 分路段差异化限速确认矩阵报告

**判定：`no_engineering_benefit`。** 四个 highM 需求时间结构、5 对新配对种子、同一开环 60 km/h 120 s 脉冲规则下，`segment_vsl` 臂相对恒 108 四个场景全部 `no_gain`（成本均值 0.00% 至 −0.55%）；`rapid_fall` 与 `multi_cycle` 的交通轨迹逐格与 `fixed108` 完全一致（ΔC=0），`stagger` 与 `ramp_pulse` 的成本均值也略高于恒 108。`segment_vsl` 相对 `shared_vsl` 的主比较在三个场景为 `segment_better`、`multi_cycle` 为 `inconclusive`；三个 `segment_better` 来自共享 VSL 相对恒 108 增加成本，而非分路段臂优于恒 108。分路段臂目标路段脉冲有效限速覆盖为 1.000（共享臂 0.469–0.499），但未转化为可用成本收益。

[预注册](PREREGISTRATION.md)、[驱动](run.py)、观察器 `examples/vsl_segment_matrix.rs` 与单测在接触 dev/确认种子前提交（`0ace7f8`、`f042294`、`a015a73`）；[ADR-50](../../../reference/adr.md#adr-50) 记录用户批准的分路段差异化限速范围与 `setLaneSpeedLimit` 独立 ADR 裁定。确认 60/60 格与开发 36/36 格全部有效、无重跑/补种子。**仅 Rust `ideal`**；未改 `src/`、默认标定、`LS_*`、协议或训练，未运行 Java。

## 确认矩阵与动作规则

- 复用 0.5.0 第二阶段四个 highM 需求时间结构：`stagger`、`ramp_pulse`、`rapid_fall`、`multi_cycle`（`demand_structure/profiles.py` 派生网，入口总需求不变）。
- 每种子对 × 场景三臂：`fixed108`（RSU 108 全程）、`shared_vsl`（RSU 108→60→108）、`segment_vsl`（与共享臂字节相同的 plan JSON，经 `lane_api::dispatch("setLaneSpeedLimit", ...)` 写路段 2 全部 3 条车道 `(edge=2, lane=1..3)`；不写 RSU 目标/共享车型表，其他车道保持 XML 默认 30 m/s）。脉冲均长 120 s：`stagger` 1200–1320、`ramp_pulse` 1500–1620、`rapid_fall` 1800–1920、`multi_cycle` 900–1020。
- 确认种子：需求 65101..65105、交互 75101..75105（编号 1–5）；开发种子 65001..65003 / 75001..75003（36 格，不进确认统计）。固定样本量 5。
- 窗口 30 s × 120，控制期 `(180, 3600]`；`C = 控制期在网车秒 + 入口等待车秒`；`gain% = 100·(C_fixed108 − C_arm)/C_fixed108`（正值节省）；`exit_loss%` 同理（正值损失）。`segment vs shared` 主比较：`ΔC = C_segment − C_shared`（负值分路段更省），`gain_vs_shared% = 100·(C_shared − C_segment)/C_shared`。
- 机制边界：默认 `LS_FOLLOW_LANE_CAP` 关闭，`setLaneSpeedLimit` 只经自由流分支与需求初始速度生效，跟驰分支不受车道限速封顶；覆盖层作用于整条车道/整段路段，不能只覆盖路段 2 末 100 m。`shared_vsl` 经共享车型表作用于控制区（路段 3 + 路段 2 末 100 m），`segment_vsl` 只作用于路段 2 全段，因此两者差值包含空间范围差。

## 逐场景三臂摘要（5 种子均值）

| 场景 | 臂 | 成本 C s | 出口辆 | 控制区均速 km/h | 控制区有效覆盖 | 目标路段有效覆盖 | 脉冲目标有效覆盖 | 脉冲目标均速 km/h | 脉冲目标超限占比 | 相对 108 判定 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `stagger` | `fixed108` | 823,486.7 | 2872.2 | 37.10 | 0.470 | 0.463 | — | — | — | — |
| `stagger` | `shared_vsl` | 836,258.9 | 2869.6 | 36.92 | 0.470 | 0.464 | 0.499 | 42.84 | 0.116 | `no_gain` |
| `stagger` | `segment_vsl` | 825,013.6 | 2876.4 | 37.39 | 0.982 | 1.000 | 1.000 | 45.75 | 0.071 | `no_gain` |
| `ramp_pulse` | `fixed108` | 1,059,078.9 | 2826.8 | 36.61 | 0.475 | 0.469 | — | — | — | — |
| `ramp_pulse` | `shared_vsl` | 1,072,336.8 | 2817.4 | 36.32 | 0.474 | 0.468 | 0.490 | 37.29 | 0.113 | `no_gain` |
| `ramp_pulse` | `segment_vsl` | 1,065,137.6 | 2821.6 | 36.52 | 0.980 | 1.000 | 1.000 | 39.38 | 0.042 | `no_gain` |
| `rapid_fall` | `fixed108` | 1,746,088.2 | 2880.4 | 36.33 | 0.476 | 0.469 | — | — | — | — |
| `rapid_fall` | `shared_vsl` | 1,754,048.0 | 2878.0 | 36.20 | 0.476 | 0.470 | 0.468 | 24.91 | 0.000 | `no_gain` |
| `rapid_fall` | `segment_vsl` | 1,746,088.2 | 2880.4 | 36.33 | 0.975 | 1.000 | 1.000 | 27.05 | 0.000 | `no_gain` |
| `multi_cycle` | `fixed108` | 519,946.3 | 2910.2 | 36.06 | 0.475 | 0.468 | — | — | — | — |
| `multi_cycle` | `shared_vsl` | 526,970.4 | 2910.2 | 36.03 | 0.472 | 0.465 | 0.468 | 24.98 | 0.000 | `no_gain` |
| `multi_cycle` | `segment_vsl` | 519,946.3 | 2910.2 | 36.06 | 0.976 | 1.000 | 1.000 | 27.36 | 0.000 | `no_gain` |

目标路段有效覆盖为路段相位样本中有效限速等于当前计划限速的比例（不是车辆实际遵守限速的比例）；脉冲目标均速/超限占比在脉冲 4 窗上按计划 60 km/h 计算。`segment_vsl` 在 `rapid_fall` / `multi_cycle` 的交通量与 `fixed108` 逐项相等（ΔC=0、出口差 0、均速差 0），原因是脉冲段目标均速 24.9–27.4 km/h 且超限占比为 0，默认自由流分支的 60 km/h 封顶没有改变任何车辆速度。

## 配对差值（5 对种子均值 [95% t 区间])

| 场景 | 臂 | `gain%` vs 108 [95% CI] | `exit_loss%` 均值 / 最大 | ΔC s（臂−108） | 判定 |
|---|---|---:|---:|---:|---|
| `stagger` | `shared_vsl` | −1.72 [−3.91, +0.48] | 0.09 / 0.38 | +12,772.3 | `no_gain` |
| `stagger` | `segment_vsl` | −0.28 [−1.68, +1.12] | −0.15 / 0.14 | +1,527.0 | `no_gain` |
| `ramp_pulse` | `shared_vsl` | −1.23 [−1.89, −0.58] | 0.33 / 0.56 | +13,257.9 | `no_gain` |
| `ramp_pulse` | `segment_vsl` | −0.55 [−1.62, +0.52] | 0.18 / 0.46 | +6,058.7 | `no_gain` |
| `rapid_fall` | `shared_vsl` | −0.45 [−0.73, −0.17] | 0.08 / 0.21 | +7,959.9 | `no_gain` |
| `rapid_fall` | `segment_vsl` | 0.00 [0.00, 0.00] | 0.00 / 0.00 | 0.0 | `no_gain` |
| `multi_cycle` | `shared_vsl` | −1.34 [−4.75, +2.06] | −0.00 / 0.31 | +7,024.1 | `no_gain` |
| `multi_cycle` | `segment_vsl` | 0.00 [0.00, 0.00] | 0.00 / 0.00 | 0.0 | `no_gain` |

四个场景 `segment_vsl` 最大 `exit_loss%` 为 0.46%（<2% 护栏），均未触发 `exit_guard`；但全部成本均值未超过 1% 门槛且 CI 下界不为正，均 `no_gain`。`rapid_fall` / `multi_cycle` 的 `segment_vsl` 成本差在 5 个种子全部严格为 0。

## 主比较：分路段 vs 共享（5 对种子）

| 场景 | 机制判定 | ΔC s（分路段−共享）[95% CI] | `gain_vs_shared%` [95% CI] | 出口损失差均值 / 最大（正=分路段少出口） | 目标有效覆盖差均值 | 脉冲目标有效覆盖差均值 | 控制区均速差 km/h | 目标路段均速差 km/h |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `stagger` | `segment_better` | −11,245.3 [−21,677.8, −812.8] | +1.40 [+0.03, +2.76] | −0.24 / 0.59 | +0.536 | +0.501 | +0.48 | +0.45 |
| `ramp_pulse` | `segment_better` | −7,199.2 [−14,250.5, −148.0] | +0.68 [+0.02, +1.33] | −0.15 / 0.21 | +0.532 | +0.510 | +0.20 | +0.14 |
| `rapid_fall` | `segment_better` | −7,959.9 [−12,935.0, −2,984.7] | +0.45 [+0.17, +0.72] | −0.08 / 0.24 | +0.530 | +0.532 | +0.13 | +0.22 |
| `multi_cycle` | `inconclusive` | −7,024.1 [−25,287.6, +11,239.4] | +1.27 [−2.07, +4.60] | +0.00 / 0.31 | +0.535 | +0.532 | +0.03 | +0.06 |

三个 `segment_better` 的成因不同：`stagger` / `ramp_pulse` 中分路段臂相对共享臂减少了一部分成本增量，但仍高于恒 108；`rapid_fall` 中分路段臂与恒 108 完全相同，`segment_better` 仅因共享臂相对恒 108 多出 +7,959.9 s。`multi_cycle` 配对成本差区间跨 0，不能判定方向。四种场景的脉冲目标有效覆盖均稳定高于共享臂约 +0.50 至 +0.53，但未带来相对恒 108 的可重复成本改善。

## 总判定与完整性

- 总判定 `no_engineering_benefit`：`usable_benefit_all_scenarios=false`、`mechanism_increment_all_scenarios=false`；`segment_verdicts` 四场全 `no_gain`，`mechanism_verdicts` 为 stagger/ramp_pulse/rapid_fall `segment_better`、multi_cycle `inconclusive`。按预注册，分路段臂只优于共享但仍劣于恒 108 不算可用收益。
- 完整性与校验：确认 60/60 格、开发 36/36 格全部通过驱动校验；每格 120 窗、时间/机制/limit 重放一致；`shared` 臂每窗 `rsu_target=true`、`broadcasts=30` 且共享表发生过变化；`segment` 臂每窗 `rsu_target=false`、`broadcasts=0`、`shared_caps_base=true`，写入总数等于目标数 3 × 计划段数 3 = 9，每次写入 `getSingleLaneInfo` 回读 `speedLimit` 误差 ≤1e-3；逐车道排序/聚合、目标计数、守恒与到达一致；`shared_vsl` 脉冲前整行与 `fixed108` 一致，`segment_vsl` 脉冲前物理交通字段与 `fixed108` 一致；`--check` 离线重放 dev/confirm 均通过。
- 开发阶段（3 对新种子，36 格，`runs/segment_dev/`）只用于观察器/动作校验：总体 `no_engineering_benefit`，分路段四场 `no_gain`，机制增量 stagger `segment_better`、其余三场 `inconclusive`；不进确认统计。
- 输入指纹（`runs/segment_v1/inputs.json` 关键 SHA-256 前缀）：预注册 `5a0714bbf874`、驱动 `c8202fbeeeb5`、观察器 `0bc505f38e1c`、`highM.xml` `a71a9ab5114a`、可执行 `09873527c67c`；运行前后一致。

## 复算

在仓库根使用已构建的 release 示例二进制；`--check` 只读重放与重算，不启动仿真。

```powershell
cargo build --release --locked --example vsl_segment_matrix
python benchmarks/vsl/segment_vsl/run.py runs/segment_dev --stage dev --check
python benchmarks/vsl/segment_vsl/run.py runs/segment_v1 --stage confirm --check
```

本机原始窗口与结果在 `runs/segment_dev/`、`runs/segment_v1/`（`runs/` 不入 Git）。本报告结论只适用于该 4 场景、新 5 对种子、开环 60 km/h 120 s 脉冲规则、目标 `(edge=2, lane=1..3)`、默认 `LS_FOLLOW_LANE_CAP` 关闭与当前 Rust `ideal` 语义；不外推到其他目标路段/动作规则、闭环策略、跟驰分支扩展、无线模式、Java 跨引擎或长期 `LS_*` 开关。
