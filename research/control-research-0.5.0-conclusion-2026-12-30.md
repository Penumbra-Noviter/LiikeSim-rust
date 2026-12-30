# 0.5.0 控制权限与收益边界研究收尾结论（零仿真）

日期：2026-12-30。基线：`6b04380`。本文只汇总既有归档报告与审计结论，**不启动新仿真、Java 或训练，不改 `src/`、默认标定、`LS_*`、协议或默认路径**。

## 结论

**0.5.0 控制研究按现有路线图与已有证据收尾：三个阶段均未得到可重复的稳定工程收益；第三阶段剩余的第 4 项「VSL 与匝道协同控制」不启动并随本阶段关闭（前置条件未满足），T-1058 强化学习继续暂停。**

- 第三阶段第 1/2/3 项（逐车 VSL、分路段差异化限速、匝道流量控制）各自完成 Rust `ideal` 确认矩阵，均判定 `no_engineering_benefit`；第 4 项按[路线图](roadmap-0.5-to-1.0.md)§0.5.0 第三阶段要求「仅在 2/3 各自单独验证有收益后考虑」，而第 2 项分路段与第 3 项匝道均未显示单独收益，**不再启动协同控制实验**。
- 已有权限下的归档审计（TD-358）在 63 组中未识别出窄正区域，同权限网格搜索停止；不追加同权限调参、Java 对拍或新的 0.5.0 控制实验。
- 恢复强化学习的 6 条条件仍不满足（仅「总成本定义」满足；「控制动作产生可测实际交通响应」对已测动作部分满足；其余未见场景独立正结果、成本改善 CI 下界 >1%、每场出口 ≤2%、决策时仅用已知状态识别收益四类均不满足），**T-1058 保持暂停**。
- `TECH_DEBT.md` 的 TD-356、TD-357 仍为候选且前置不成立：本文不产生数值精度主张，也不产生可迁移的候选策略。

## 阶段证据汇总

| 阶段 | 已测内容 | 样本与判定 | 归档结论 |
|---|---|---|---|
| 第一阶段 · 四状态 | highM 90% 需求派生网，恒 108 与形成 1050 s / 消散 3150 s 的 90、60 km/h 120 s 脉冲，5 对种子共 25 格 | 持续拥堵 5/5、形成 4/5、消散速度回升 5/5；形成期 60 档 D 均值 −3.88 km/h（4/5 ≤ −3，未达判别力门槛），消散期 60 档 −7.49 km/h（5/5）；两状态 240 s 成本均上升（形成 +876.9 s、消散 +1157.4 s），干预加恢复出口下降；90% 下 Java 基准仅 2/5 持续拥堵，按预注册判 `not_comparable`，未运行 Java 脉冲组 | 未得到形成期/消散期可重复的跨引擎方向或收益证据；恢复畅通/积压清零各 2/5，不稳定；见[报告](../benchmarks/vsl/congestion/states/REPORT.md) |
| 第二阶段 · 需求时间结构 | 4 个 highM 需求派生场景（`stagger`/`ramp_pulse`/`rapid_fall`/`multi_cycle`）× 5 对种子 × 反馈与预定时脉冲，共 65/65 格有效 | 既有 14/17 反馈四场全部 `exit_guard`（出口损失均值 3.09%–4.18%，成本 +8.06%–29.30%）；预定时 60 km/h 120 s 脉冲全部 `no_gain`（成本 +0.57%–2.04%）；`ramp_pulse` 提前 180 s 相对脉冲开始 `inconclusive`；`rapid_fall` 恢复畅通无一致缩短、积压清零全未发生；`multi_cycle` 反馈周期胜出 0/15、`pulse-900` 2/15 | 没有候选收益；未运行 Java 对拍；见[报告](../benchmarks/vsl/demand_structure/REPORT.md) |
| 第三阶段 · 候选 1 逐车 VSL | 同 4 场景、新 5 对种子（64101..64105/74101..74105）、三臂 `fixed108`/`shared_vsl`/`vehicle_vsl`，60/60 格有效，ADR-43 seam（Rust `ideal`） | 逐车臂相对恒 108 四场全 `no_gain`（成本均值 −1.42% 至 −0.15%，最大出口损失 0.72%）；相对共享四场全 `inconclusive`；脉冲段有效限速覆盖率 0.965–0.973（共享 0.458–0.500） | `no_engineering_benefit`；见[报告](../benchmarks/vsl/per_vehicle_vsl/REPORT.md) |
| 第三阶段 · 候选 2 分路段差异化限速 | 同 4 场景、新 5 对种子（65101..65105/75101..75105）、三臂 `fixed108`/`shared_vsl`/`segment_vsl`，60/60 格有效，既有 `setLaneSpeedLimit` 写路段 2 全部 3 车道（ADR-50） | 分路段臂相对恒 108 四场全 `no_gain`（成本均值 −0.55% 至 0.00%，最大出口损失 0.46%）；`rapid_fall`/`multi_cycle` 与恒 108 逐格相同（ΔC=0）；相对共享主比较三场 `segment_better`、`multi_cycle` `inconclusive`，三场优势来自共享 VSL 成本增加而非分路段优于恒 108 | `no_engineering_benefit`；见[报告](../benchmarks/vsl/segment_vsl/REPORT.md) |
| 第三阶段 · 候选 3 匝道流量控制 | 同 4 场景、新 5 对种子（66101..66105/76101..76105）、三臂 `fixed108`/`shared_vsl`/`ramp_gate`，60/60 格有效，既有 `setLaneOpen` 对 `(5,1)` 执行 120 s 内 4×（关 27 s/开 3 s）（ADR-51） | 闸门臂相对恒 108 四场全 `no_gain`（成本均值 −0.22% 至 +0.66%，最大出口损失 0.49%）；相对共享主比较三场 `ramp_better`、`rapid_fall` `inconclusive`，三场优势来自共享 VSL 成本增加而非闸门优于恒 108；闸门动作可测（动作窗 4 窗关闭 1,080 tick、ramp 入网 33.6–46.0→8.0 辆/格、控制区均速 28.8–39.6→33.9–71.2 km/h），ramp 入口等待增加与主路等待减少几乎相抵 | `no_engineering_benefit`；见[报告](../benchmarks/vsl/ramp_control/REPORT.md) |
| 第三阶段 · 候选 4 VSL+匝道协同 | 未启动 | 路线图前置条件为第 2/3 项各自单独验证有收益；第 2 项与第 3 项均 `no_engineering_benefit` | **随 0.5.0 收尾关闭，不启动** |
| 现有权限归档审计 | TD-358：`congestion/states`、`demand_structure`、`congestion` v1、`strategy_pilot`/`floor90`/`prepeak` 共 63 组 | 0 组相对恒 108 的改善率 95% CI 下界 >1%；48 个干预臂中 43 个有可测响应、32 个出口损失 ≤2%，无一组同时满足成本、出口、响应；`prepeak` 决策时可分性未超多数类基线（6/9） | 停止同权限网格，扩展权限另立 ADR；见[审计报告](../benchmarks/vsl/EXISTING_PERMISSIONS_AUDIT.md) |

上述确认矩阵均为 **Rust `ideal`**、冻结预注册、开发与确认种子隔离、输入指纹前后一致、离线 `--check` 通过；未改默认路径/G1，未运行 Java 对拍或训练。开发样本 36 格仅用于观察器/校验，不进入确认统计。

## 关闭决定

1. **0.5.0 控制研究收尾**：不再在现有权限内追加调参、策略回归、Java 对拍或新仿真；不恢复 RL 训练（T-1058 保持暂停）。
2. **第三阶段第 4 项协同控制关闭**：前置条件未满足，且没有可复用的单机制正收益；不创建协同控制预注册、观察器或实验。
3. **已完成项保留为历史记录**：ADR-43/ADR-50/ADR-51、各预注册/报告与 `runs/` 证据保持原样，不改写旧判定；本轮不新增 `LS_*`、协议字段或默认行为。
4. **候选技术债不自动激活**：TD-356 只在需要非-highM 数值精度主张时触发；TD-357 只在出现新候选策略后评估迁移；两者维持候选且前置不成立。

## 记录约束（未来重启条件）

- **任何控制研究重启**均需新的独立 ADR 与用户明确批准；若是超出当前路线图前置的协同控制或新机制，须同时在 ADR 中显式修订路线图条款。一次只验证一种机制，默认兼容模式不变，先 Rust `ideal`，不改默认标定、`LS_*`、协议或默认路径（G1 逐字节不变）。
- **候选机制的最低证据门槛**（沿用路线图与既有预注册口径）：
  1. 在未用于选题的未见场景/种子上完成独立配对，按场景等权；确定性复跑/同场景窗口不增加独立样本量；冻结预注册、场景/种子/动作规则/阈值后才接触 dev/确认样本，不事后追加种子、改阈值或换窗。
  2. 总成本 `C = 控制期在网车秒 + 入口等待车秒`（含期末未完成行程在期内的贡献）；相对恒 108 的平均成本改善率双侧 95% CI 下界严格 `> 1%`。
  3. 每个测试场景相对恒 108 的出口损失 `≤ 2%`。
  4. 控制动作产生可测的实际交通响应（命令写入、回读/广播与实际交通状态变化均有证据）。
  5. 仅用决策时已知的状态信息识别收益机会，并在独立样本检验；不得用未来轨迹或事后筛选结果。
  6. 默认路径与 G1 不变；未获批的 Java 对拍、训练、协议扩展、跟驰分支扩展和 `LS_*` 不得进入矩阵。
- **协同控制的额外前置**：若未来重新提出 VSL+匝道协同，须先有某种 VSL 变体与某种匝道控制变体各自通过上述独立预注册测试并显示可用收益（且各自获用户批准），否则不得仅凭直觉或单臂组合启动；第 2 项与第 3 项已完成的零收益结论不因后续换种子/换动作自动失效，也不可作为协同的收益证据。
- **强化学习（T-1058）**：恢复前须逐项满足路线图 6 条条件（独立正结果、成本定义、CI 下界 >1%、出口 ≤2%、可测响应、决策时信息可识别），并另见 [TD-357 预分析](../benchmarks/vsl/DEVIATION_SCALE_PREANALYSIS.md) 的偏差尺度问题；当前仅成本定义满足，不恢复。
- **结论边界**：本结论只覆盖 highM 四个需求时间结构、各自冻结的种子/动作规则与 Rust `ideal` 语义；不外推到其他路网、其他控制权限、闭环策略、无线模式、Java 跨引擎等价或数值精度主张；不改变 `VERSION`/发行包、8 项验收口径（6/8 终态）、默认标定或 TD-356/357 状态。

## 后续

0.5.0 控制研究按本结论收尾；平台侧仍可按 [0.5.0–1.0.0 路线图](roadmap-0.5-to-1.0.md) §0.6.0 继续使用验证（例如补齐 1.0.0 验收未做的人工交互式桌面逐项走查）。如出现新的机制、权限或策略候选，按上述门槛另立 ADR 与新预注册，不在本文件上直接追加实验。

## 证据索引

- 路线图：[research/roadmap-0.5-to-1.0.md](roadmap-0.5-to-1.0.md)
- 第一阶段：[benchmarks/vsl/congestion/states/REPORT.md](../benchmarks/vsl/congestion/states/REPORT.md)
- 第二阶段：[benchmarks/vsl/demand_structure/REPORT.md](../benchmarks/vsl/demand_structure/REPORT.md)
- 第三阶段：[per_vehicle_vsl/REPORT.md](../benchmarks/vsl/per_vehicle_vsl/REPORT.md)、[segment_vsl/REPORT.md](../benchmarks/vsl/segment_vsl/REPORT.md)、[ramp_control/REPORT.md](../benchmarks/vsl/ramp_control/REPORT.md)
- 现有权限审计与偏差预分析：[EXISTING_PERMISSIONS_AUDIT.md](../benchmarks/vsl/EXISTING_PERMISSIONS_AUDIT.md)、[DEVIATION_SCALE_PREANALYSIS.md](../benchmarks/vsl/DEVIATION_SCALE_PREANALYSIS.md)
- 决策记录：[ADR-43](../reference/adr.md#adr-43)、[ADR-50](../reference/adr.md#adr-50)、[ADR-51](../reference/adr.md#adr-51)- 工单与日志：[TO-TICKETS.md](../TO-TICKETS.md)、[DEV_LOG.md](../DEV_LOG.md)
