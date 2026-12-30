# TD-358 现有控制权限下的收益机会：既有归档离线审计

日期：2026-12-30。基线：`f1b1a48`。本文只读复核既有归档与本机 `runs/` 原始窗口，不启动仿真、Java 或训练，不改 `src/`、默认标定、`LS_*`、`Cargo.*` 或默认路径。

**结论：现有控制权限下没有识别出窄正区域，停止同权限网格搜索，转入扩展权限决策。** 63 个归档组（48 个干预臂 + 15 个固定限速参照臂）中，0 组满足“相对恒 108 的平均成本改善率双侧 95% 区间下界 > 1%”；48 个干预臂中 43 个有可测交通响应、32 个最大出口损失 ≤ 2%，没有一组同时满足成本、出口、响应三项。唯一的正均值活跃组是 `prepeak` 临界代理“峰初开始”（`onset`）的 +0.23%（95% CI [−0.07, +0.52]，出口损失最大 0.14%），远低于 1% 下界；只有 `prepeak` 主方案（`lead`）的 3 个块为孤立正单元，同组其余块为负，且决策时特征可分性未超过“一律不干预”基线。扩展权限（逐车 VSL、分路段限速、匝道控制等）需另行 ADR 与用户批准，本次不自动启动。

## 方法、来源与口径

- **脚本**：[`audit_existing_permissions.py`](audit_existing_permissions.py)，全部输入只读；`--runs runs` 指定本机原始窗口根目录。
- **统一口径**：总成本 `C = 控制期在网车秒 + 入口等待车秒`；`gain% = 100·(C_control − C_arm)/C_control`（正值节省），`exit_loss% = 100·(E_control − E_arm)/E_control`（正值出口损失）。区间为跨种子/块的配对双侧 95% t 区间。正区域判据：`gain% 区间下界 > 1%` 且任意块 `exit_loss% ≤ 2%` 且有可测响应。
- **来源与窗口**：
  - `benchmarks/vsl/congestion/states/results.json` + `runs/states_v1/`：4 组（形成/消散 × 60/90，5 对种子），主窗口为干预加恢复 240 s `(start, start+240]`，另报 `(0, 3600]` 全期。原始窗口复算的 20 对 × 4 时段成本/出口增量与密封 `results.json` 逐项一致（成本四舍五入 0.1 s）。
  - `benchmarks/vsl/demand_structure/results.json` + `runs/demand_v1/`：9 组（4 场景 × 反馈/脉冲共计 9 臂），窗口 `(180, 3600]`；45 对原始窗口的成本/出口与 `results.json` 一致。
  - `benchmarks/vsl/congestion/results.csv` + `runs/congestion_v1/`：8 组（4 个起点 × 60/90，3 块共享 108 基准），窗口 `(start, start+240]`；24 对复算一致。
  - `benchmarks/vsl/strategy_pilot/results.csv`、`strategy_pilot/floor90/results.csv`、`strategy_pilot/prepeak/results.csv`：按归档逐块 `cost_s`/`exits` 计算，未重读这些实验的原始窗口。highM 为 `(180, 3600]`，`ramp_merging` 为 `(0.1, 240.1]`。
- 表中 `n` 为独立种子/块数；`strategy_pilot` 两版每档 2 块，`prepeak` 每档 3 块（三时机共用同 9 块，不能当 27 个独立样本）。

## 主要分组结果

### 0.5.0 四状态（90% 派生网，5 对种子）

| 状态/档位 | 240 s 成本 gain% 均值 [95% CI] | 240 s 最大出口损失 | 干预期控制区速度差 D km/h | 全期 `(0,3600]` gain% 均值 [95% CI] |
|---|---|---|---:|---:|
| 形成 / 60 | −6.06 [−8.79, −3.32] | 2.78% | −3.88 | −3.64 [−6.33, −0.94] |
| 形成 / 90 | −1.47 [−4.24, +1.30] | 1.87% | −0.76 | +0.22 [−3.26, +3.70] |
| 消散 / 60 | −3.14 [−4.53, −1.74] | 4.05% | −7.49 | −0.45 [−0.65, −0.26] |
| 消散 / 90 | −1.15 [−2.24, −0.05] | 1.81% | −3.13 | −0.13 [−0.28, +0.02] |

形成 / 90 的全期均值 +0.22% 是唯一略为正的子口径，但 95% 区间跨 0 且远低于 1% 下界（240 s 主口径为 −1.47%），不构成正区域；其余全期均值为负。

### 0.5.0 需求时间结构（5 对种子）

| 场景 | 臂 | 成本 gain% 均值 [95% CI] | 最大出口损失 | 有效响应窗/种子 | 归档判定 |
|---|---|---|---:|---:|---|
| `stagger` | `feedback` | −15.88 [−17.87, −13.89] | 4.34% | 80–87 | `exit_guard` |
| `stagger` | `pulse-1200` | −2.04 [−3.28, −0.79] | 0.59% | 4 | `no_gain` |
| `ramp_pulse` | `feedback` | −8.06 [−9.45, −6.67] | 3.34% | 68–71 | `exit_guard` |
| `ramp_pulse` | `pulse-early` | −1.37 [−2.02, −0.72] | 0.28% | 4 | `no_gain` |
| `ramp_pulse` | `pulse-at` | −1.11 [−1.62, −0.59] | 0.17% | 4 | `no_gain` |
| `rapid_fall` | `feedback` | −8.82 [−9.75, −7.88] | 4.42% | 85–88 | `exit_guard` |
| `rapid_fall` | `pulse-1800` | −0.57 [−0.99, −0.15] | 0.38% | 4 | `no_gain` |
| `multi_cycle` | `feedback` | −29.30 [−33.95, −24.64] | 4.69% | 96–98 | `exit_guard` |
| `multi_cycle` | `pulse-900` | −1.01 [−2.20, +0.18] | 0.24% | 4 | `no_gain` |

`multi_cycle` 逐周期（5 种子 × 3 周期 = 15 周期）：反馈臂逐周期 gain% 均值 −23.78%（范围 −51.71% 至 −2.87%）、胜出 0/15；`pulse-900` 均值 −1.04%（范围 −2.62% 至 +1.02%）、胜出 2/15，均非稳定收益。

### 其它归档小结

- `strategy_pilot` v2 的 12 组与 `floor90` 的 18 组（每档 2 块）：相对恒 108 的 gain% 均值全部 ≤ 0，最高为 0（`ramp_merging/low` 反馈与限幅未激活，0 个有效窗）。`floor90` 高需求/临界代理的反馈与限幅臂仍有 3.7%–4.6% 出口损失或成本上升；`ramp_merging` 反馈/限幅仅在临界与高需求各有 1–2 个活跃窗，成本变化不足 0.5%。
- `prepeak` 的 9 个干预组（每档 3 块）：最高均值为 `90` 档 `onset` 的 +0.23% [−0.07, +0.52]，出口损失最大 0.14%；主方案 `lead` 为 75 档 −0.62% [−8.62, +7.38]、90 档 −0.33% [−7.67, +7.01]、125 档 −1.33% [−2.59, −0.07]；`early` 三档均为负。固定 90 参照臂成本升 4.52%–16.81%。
- `congestion_v1` 的 8 组（3 块）：均值为 −0.71% 至 −11.88%，自由流（360 s）脉冲出口损失为 0 但成本仍升 3.40%–7.71%；900/1800/3150 s 起点出口损失最大 2.0%–4.5%。

全部 63 组的逐组数值见文末附表。

## 恢复条件逐项核对

| # | 恢复条件（[路线图](../../research/roadmap-0.5-to-1.0.md)） | 审计结论 | 证据 |
|---|---|---|---|
| 1 | 未见场景上独立配对，按场景等权 | **未建立** | 归档确有未见派生场景（90% 网、4 个需求结构、prepeak 档位），但每档 n=2–5 且多组共享同一 108 对照（prepeak 三时机共用 9 块、states 形成/消散共用 5 对照）；无任何正候选可供按场景等权复现 |
| 2 | 总成本 = 控制期在网车秒 + 入口等待车秒，含未完成行程 | **满足** | `states`/`demand_structure` 原始窗口与 `congestion_v1` 原始窗口逐项复算与归档一致；`strategy_pilot`/`prepeak` 逐块 `cost_s` 口径见各预注册 |
| 3 | 相对恒 108 平均成本改善率双侧 95% CI 下界严格 > 1% | **不满足** | 0/63 组；活跃干预组最高为 `prepeak` 90 档 `onset` 的 +0.23% [−0.07, +0.52]；其余活跃组均值为负 |
| 4 | 每个测试场景出口损失均 ≤ 2% | **不满足（全局）** | 48 个干预组中 32 个通过；4 个需求场景反馈臂最大 3.34%–4.69%，states 消散/60 最大 4.05%、形成/60 最大 2.78%，`prepeak`/`pilot` 多个参照臂与个别限幅臂超 2%；通过者均同时不满足 #3 |
| 5 | 控制动作产生可测实际交通响应 | **已测有响应的动作满足，但不构成收益** | 48 个干预组 43 组有响应（states 速度 D −0.76 至 −7.49 km/h；demand 反馈每种子 68–98 有效窗、脉冲每种子 4 窗；`floor90` 高M 反馈/限幅臂 18–95 窗）；余 5 组为 `ramp_merging` 低需求未激活（0 窗），`ramp_merging` 临界/高需求反馈也仅 1–2 个活跃窗、成本变化 <0.5%；既往逐秒广播/目标核对无失效格。瓶颈在权限结构（共享车型上限、跟驰分支不限速、固定控制区），不是命令未发出 |
| 6 | 仅用决策时已知状态识别收益，独立样本检验 | **不满足** | `prepeak` 前 120 s 全网特征留一最近质心 6/9（= 多数类基线 6/9，TP 3/FP 3），按预测触发回放 9 块总成本比恒 108 多 4,179.6 s（gain −0.054%）；前 60 s 4/9；合流段局部特征 5/9；全网+局部 5/9（前 60 s 3/9）；精确置换 p=0.447，未超过随机标签分布；无独立验证样本 |

## 孤立正单元与稳定区域的区别

全表仅 3 个块级单元满足 `gain% > 1%` 且 `exit_loss% ≤ 2%`，全部来自 `prepeak` 主方案 `lead`：

| 档位/块 | gain% | 出口损失 | 同组其它块 |
|---|---:|---:|---|
| 75 / C | +2.40% | 0.00% | 75/A −4.01%、75/B −0.25% |
| 90 / A | +1.68% | −0.21% | 90/B +1.05%、90/C −3.72% |
| 90 / B | +1.05% | −0.35% | 同上 |

这三块是查看结果后的块级挑选（同组三块共用同一方案，不是三个独立场景），同档另有 −4.01% 与 −3.72% 的损失块，组级 95% 区间全部跨 0 或为负；且全部 63 组比较未做多重性校正。它们是“局部存在正单元”的线索，不是可预注册、可识别的稳定收益区域。

## 可分性复核

`prepeak` 主方案 `lead` 的 9 个块中，收益标签（`gain% > 0`）3 个。复算与归档 `pre_state.csv`/`local_state.csv` 的 `predicted_gain_*`/`local_prediction`/`combined_prediction` 完全一致：

| 特征与窗口 | TP / FP / TN / FN | 准确率 | 相对多数类基线（6/9） |
|---|---|---:|---|
| 全网，前 120 s | 3 / 3 / 3 / 0 | 6/9 | 相同（仅按需求档位分组，非真实可分性） |
| 全网，前 60 s | 2 / 4 / 2 / 1 | 4/9 | 更差 |
| 合流局部，前 120 s | 2 / 3 / 3 / 1 | 5/9 | 更差 |
| 合流局部，前 60 s | 2 / 4 / 2 / 1 | 4/9 | 更差 |
| 全网 + 局部，前 120 s | 2 / 3 / 3 / 1 | 5/9 | 更差 |
| 全网 + 局部，前 60 s | 1 / 4 / 2 / 2 | 3/9 | 更差 |

前 120 s 全网判断的 3 个假阳性使回放多耗 4,179.6 s（gain −0.054%）；全网+局部前 120 s 判断回放多耗 13,516.5 s（gain −0.173%）。现有特征不足以决定何时触发，也无独立样本可验证。

## 决定与边界

- **停止同权限网格**：在现有共享车型限速与固定控制区权限下，归档证据没有可识别的窄正区域；不新增同权限调参、RL 恢复（T-1058 保持暂停）或 Java 对拍。
- **扩展权限需另立决策**：逐车 VSL、分路段差异化限速、匝道流量控制、协同控制均属新机制，须各自独立 ADR 与用户批准，一次只验证一种、Rust ideal 默认关、不改默认路径；本文不自动启动。
- **边界**：这是对既有归档的事后探索性审计，不是新预注册实验；`strategy_pilot`/`prepeak` 用归档逐块 CSV 而非原始窗口复算；`runs/` 不入 Git，换机后需先确认原始窗口仍在（`states_v1`、`demand_v1`、`congestion_v1`）。不对未归档的其他策略、控制时机或权限作结论。

## 复核命令

```powershell
python benchmarks/vsl/audit_existing_permissions.py --out runs/existing_permissions_audit.json
```

## 附表：全部 63 个归档组

`response` 为脚本的可测响应判据（`active_windows > 0`，prepeak 用归档 `response` 标记）；固定限速参照臂（`90`、`fixed90`）的 `response=no` 仅表示它们不是按反馈/脉冲动作触发。

| study | group | arm | n | gain% mean [95% CI] | max exit loss% | response | positive |
|---|---|---|---:|---|---:|---|---|
| congestion_states | dissipation/60 | pulse-60 | 5 | -3.14 [-4.53, -1.74] | 4.05 | yes | no |
| congestion_states | dissipation/90 | pulse-90 | 5 | -1.15 [-2.24, -0.05] | 1.81 | yes | no |
| congestion_states | formation/60 | pulse-60 | 5 | -6.06 [-8.79, -3.32] | 2.78 | yes | no |
| congestion_states | formation/90 | pulse-90 | 5 | -1.47 [-4.24, 1.30] | 1.87 | yes | no |
| demand_structure | stagger | feedback | 5 | -15.88 [-17.87, -13.89] | 4.34 | yes | no |
| demand_structure | stagger | pulse-1200 | 5 | -2.04 [-3.28, -0.79] | 0.59 | yes | no |
| demand_structure | ramp_pulse | feedback | 5 | -8.06 [-9.45, -6.67] | 3.34 | yes | no |
| demand_structure | ramp_pulse | pulse-early | 5 | -1.37 [-2.02, -0.72] | 0.28 | yes | no |
| demand_structure | ramp_pulse | pulse-at | 5 | -1.11 [-1.62, -0.59] | 0.17 | yes | no |
| demand_structure | rapid_fall | feedback | 5 | -8.82 [-9.75, -7.88] | 4.42 | yes | no |
| demand_structure | rapid_fall | pulse-1800 | 5 | -0.57 [-0.99, -0.15] | 0.38 | yes | no |
| demand_structure | multi_cycle | feedback | 5 | -29.30 [-33.95, -24.64] | 4.69 | yes | no |
| demand_structure | multi_cycle | pulse-900 | 5 | -1.01 [-2.20, 0.18] | 0.24 | yes | no |
| strategy_pilot_v2 | highM/critical | 90 | 2 | -13.18 [-26.00, -0.36] | 2.26 | yes | no |
| strategy_pilot_v2 | highM/critical | feedback | 2 | -26.65 [-70.70, 17.41] | 4.32 | yes | no |
| strategy_pilot_v2 | highM/high | 90 | 2 | -3.48 [-9.43, 2.47] | 1.67 | yes | no |
| strategy_pilot_v2 | highM/high | feedback | 2 | -7.30 [-8.69, -5.91] | 3.73 | yes | no |
| strategy_pilot_v2 | highM/low | 90 | 2 | -22.68 [-110.58, 65.22] | 0.04 | yes | no |
| strategy_pilot_v2 | highM/low | feedback | 2 | -33.20 [-195.74, 129.35] | 0.00 | yes | no |
| strategy_pilot_v2 | ramp_merging/critical | 90 | 2 | -12.98 [-55.34, 29.37] | 0.00 | yes | no |
| strategy_pilot_v2 | ramp_merging/critical | feedback | 2 | -0.09 [-1.23, 1.05] | 0.00 | no | no |
| strategy_pilot_v2 | ramp_merging/high | 90 | 2 | -3.65 [-50.99, 43.70] | 0.00 | yes | no |
| strategy_pilot_v2 | ramp_merging/high | feedback | 2 | -0.79 [-10.76, 9.19] | 0.00 | no | no |
| strategy_pilot_v2 | ramp_merging/low | 90 | 2 | -8.52 [-16.58, -0.46] | 0.00 | yes | no |
| strategy_pilot_v2 | ramp_merging/low | feedback | 2 | 0.00 [0.00, 0.00] | 0.00 | no | no |
| floor90 | highM/critical | 90 | 2 | -11.41 [-37.75, 14.93] | 1.93 | yes | no |
| floor90 | highM/critical | feedback | 2 | -24.57 [-60.44, 11.30] | 4.17 | yes | no |
| floor90 | highM/critical | floor90 | 2 | -11.03 [-52.75, 30.69] | 2.10 | yes | no |
| floor90 | highM/high | 90 | 2 | -4.11 [-7.53, -0.70] | 2.12 | yes | no |
| floor90 | highM/high | feedback | 2 | -9.02 [-20.71, 2.67] | 4.56 | yes | no |
| floor90 | highM/high | floor90 | 2 | -2.77 [-7.80, 2.26] | 1.62 | yes | no |
| floor90 | highM/low | 90 | 2 | -14.38 [-41.61, 12.84] | 0.04 | yes | no |
| floor90 | highM/low | feedback | 2 | -19.40 [-235.21, 196.40] | 0.00 | yes | no |
| floor90 | highM/low | floor90 | 2 | -7.95 [-84.18, 68.28] | 0.00 | yes | no |
| floor90 | ramp_merging/critical | 90 | 2 | -10.39 [-21.64, 0.86] | 0.00 | yes | no |
| floor90 | ramp_merging/critical | feedback | 2 | -0.18 [-0.27, -0.09] | 0.00 | yes | no |
| floor90 | ramp_merging/critical | floor90 | 2 | -0.18 [-0.27, -0.09] | 0.00 | yes | no |
| floor90 | ramp_merging/high | 90 | 2 | -11.66 [-37.21, 13.89] | 0.00 | yes | no |
| floor90 | ramp_merging/high | feedback | 2 | -0.29 [-1.74, 1.16] | 0.00 | yes | no |
| floor90 | ramp_merging/high | floor90 | 2 | -0.29 [-1.74, 1.16] | 0.00 | yes | no |
| floor90 | ramp_merging/low | 90 | 2 | -14.51 [-48.50, 19.48] | 0.00 | yes | no |
| floor90 | ramp_merging/low | feedback | 2 | 0.00 [0.00, 0.00] | 0.00 | no | no |
| floor90 | ramp_merging/low | floor90 | 2 | 0.00 [0.00, 0.00] | 0.00 | no | no |
| prepeak | 125 | fixed90 | 3 | -4.52 [-5.90, -3.14] | 2.09 | no | no |
| prepeak | 125 | early | 3 | -0.19 [-0.97, 0.60] | 0.30 | yes | no |
| prepeak | 125 | lead | 3 | -1.33 [-2.59, -0.07] | 0.63 | yes | no |
| prepeak | 125 | onset | 3 | -0.32 [-1.61, 0.97] | 0.33 | yes | no |
| prepeak | 75 | fixed90 | 3 | -16.81 [-28.88, -4.73] | 0.04 | no | no |
| prepeak | 75 | early | 3 | -0.33 [-1.28, 0.61] | 0.00 | yes | no |
| prepeak | 75 | lead | 3 | -0.62 [-8.62, 7.38] | 0.00 | yes | no |
| prepeak | 75 | onset | 3 | -0.24 [-0.89, 0.40] | 0.00 | yes | no |
| prepeak | 90 | fixed90 | 3 | -12.42 [-22.79, -2.05] | 2.28 | no | no |
| prepeak | 90 | early | 3 | -1.67 [-6.75, 3.40] | 0.49 | yes | no |
| prepeak | 90 | lead | 3 | -0.33 [-7.67, 7.01] | 0.60 | yes | no |
| prepeak | 90 | onset | 3 | 0.23 [-0.07, 0.52] | 0.14 | yes | no |
| congestion_v1 | start_360/limit_60 | pulse-60 | 3 | -7.71 [-9.67, -5.76] | 0.00 | yes | no |
| congestion_v1 | start_360/limit_90 | pulse-90 | 3 | -3.40 [-5.88, -0.92] | 0.00 | yes | no |
| congestion_v1 | start_900/limit_60 | pulse-60 | 3 | -11.88 [-18.84, -4.93] | 4.50 | yes | no |
| congestion_v1 | start_900/limit_90 | pulse-90 | 3 | -4.49 [-11.46, 2.48] | 2.00 | yes | no |
| congestion_v1 | start_1800/limit_60 | pulse-60 | 3 | -2.06 [-2.35, -1.78] | 3.70 | yes | no |
| congestion_v1 | start_1800/limit_90 | pulse-90 | 3 | -0.71 [-3.29, 1.87] | 3.23 | yes | no |
| congestion_v1 | start_3150/limit_60 | pulse-60 | 3 | -2.88 [-6.40, 0.64] | 3.18 | yes | no |
| congestion_v1 | start_3150/limit_90 | pulse-90 | 3 | -1.14 [-2.55, 0.28] | 2.27 | yes | no |
