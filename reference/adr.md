# 决策记录（ADR-25–ADR-51）（`PROJECT_REFERENCE.md` §6 分卷）

<a id="adr-51"></a>

### ADR-51：0.5.0 第三阶段候选三——匝道流量控制研究模式（2026-12-30，T-1237）

> **状态**　用户 2026-12-30 在交接待办中指示继续第三阶段剩余候选；本轮按既有协议 `setLaneOpen` 作为匝道入口开/关闸门走独立 ADR。本 ADR 限定 Rust `ideal` 研究与既有协议驱动，不改默认路径。

**背景**　[路线图](../research/roadmap-0.5-to-1.0.md) §0.5.0 第三阶段要求每次只增加一种扩展权限并单独写设计决策。逐车 VSL 与分路段差异化限速已完成确认矩阵并判 `no_engineering_benefit`（[ADR-43](#adr-43)、[ADR-50](#adr-50)）；第 4 项 VSL 与匝道协同控制按路线图要求等第 2/3 项各自单独验证有收益后再考虑。既有审计指出匝道流量控制「无计量放行 API；`setLaneOpen` 关入口车道可造成 deferred，但语义是车道开闭」，故需要独立设计决策。按 [ADR-50](#adr-50) 同一先例，本轮将既有协议 `setLaneOpen` 的独立研究与驱动走独立 ADR，不改 `src/`。

**研究问题**　在相同 highM 四个需求时间结构、新配对种子与相同动作窗口下，用既有 `setLaneOpen` 仅对匝道入口车道 `(edge=5, lane=1)` 施加周期开/关闸门（120 s 窗口内 4 周期，每周期关 27 s、开 3 s），相对恒 108 与共享 VSL 同窗口 60 km/h 脉冲，能否通过直接调节匝道供给产生可用成本收益并改变出口与入口等待代价。

**设计边界**
- 仅 Rust `ideal`；不改 `src/`、默认仿真路径、默认标定、`LS_*`、既有协议或训练接口；不运行 Java。观察器经现有 `lane_api::dispatch("setLaneOpen", ...)` 驱动，并在每次写入后经 `getSingleLaneInfo` 的 `isOpen` 回读校验（整数完全相等）。
- 匝道闸门臂目标为 `(edge=5, lane=1)`，按计划写 `isOpen=0/1`；不写 RSU 目标、不写共享车型表；其他车道保持 XML 默认 30 m/s。共享臂沿用 `RSU_1` 共享 VSL；恒 108 臂沿用既有 108 目标。共享臂诊断目标 `(2,1..3)` 仅用于与既有报告同口径的速度/有效覆盖统计。
- 已知边界：`setLaneOpen` 语义是入口车道开闭而非逐车计量放行 API；关闭只阻止 road 5 新投放并进入既有 `deferred` 等待队列，不驱逐 road 5 已有车辆（其经 `(5,1)→(2,3)` 驶出不受影响），road 5 单车道无换道；打开时整秒投放受 `entry_clear`（`SEEN_DISTANCE=10 m`）约束，开 3 s 约提供 3 个整秒投放机会（约 1 辆/s 量级）。默认 `LS_DEMAND_STACK` 关（计数模型）。报告须单列这些边界。
- 场景、种子、判定与校验以 [预注册](../benchmarks/vsl/ramp_control/PREREGISTRATION.md) 为准。

**理由**　保持默认兼容模式和 G1 不变，只通过既有协议与独立驱动回答直接调节匝道供给是否能改善总成本与出口/入口等待代价；不新增 seam、`LS_*` 或协议字段，不引入逐车计量信号 API。

**代价与边界**　每周期切换增加两次协议写入与回读；整秒网格与入口净距限制使闸门只能近似节流，不能精确控制单车放行间隔；结论只适用于该 4 场景、新配对种子、4×（关 27 s/开 3 s）开环闸门、目标 `(5,1)` 与当前 Rust `ideal` 语义。

**证伪面**　① 闸门臂若写入 RSU 目标或改变共享车型表，说明机制隔离错误；② 默认路径或 G1 改变、`setLaneOpen` 语义/协议被修改，退出本 ADR；③ 写入失败、回读不一致或 `entered+pending` 守恒破裂，整矩阵 `invalid`；④ 收益只出现在事后挑选的场景/目标/种子，结论无效；⑤ 若必须修改需求投放语义、协议或默认标定才能得到效果，停止并新立 ADR。

**批准门**　用户 2026-12-30 指示继续第三阶段剩余候选（匝道流量控制；VSL+匝道协同按路线图条件暂不启动），本轮按 ADR 执行 Rust `ideal` 预注册、观察器、驱动、开发样本与确认矩阵。Java 对拍、新的 `LS_*`、协议扩展、逐车计量 API、需求语义修改与协同控制仍未批准。

**执行记录（2026-12-30）**　按[预注册](../benchmarks/vsl/ramp_control/PREREGISTRATION.md)完成 4 个 highM 需求时间结构、5 对新配对种子（需求 66101..66105、交互 76101..76105）、三臂（`fixed108`/`shared_vsl`/`ramp_gate`）60 格确认矩阵与 36 格开发矩阵；闸门臂经既有 `setLaneOpen` 只写 `(5,1)`，窗口内 4 个「关 27 s / 开 3 s」周期，不写 RSU/共享车型表，每次写入回读 `isOpen` 校验。**判定 `no_engineering_benefit`**：闸门臂相对恒 108 四场全部 `no_gain`（成本均值 −0.22% 至 +0.66%，最大出口损失 0.49%）；相对共享主比较三场 `ramp_better`、`rapid_fall` `inconclusive`（三场优势来自共享 VSL 成本增加而非闸门臂优于恒 108）。闸门动作可测：动作窗 4 窗关闭 1,080 tick、ramp 入网 33.6–46.0→8.0 辆/格、控制区均速 28.8–39.6→33.9–71.2 km/h，ramp 入口等待增加与主路等待减少几乎相抵。开发 36/36、确认 60/60 格通过校验与 `--check`；未改 `src/`、标定、`LS_*` 或协议，未运行 Java/训练。完整结果见[报告](../benchmarks/vsl/ramp_control/REPORT.md)。

<a id="adr-50"></a>

### ADR-50：0.5.0 第三阶段候选二——分路段差异化限速研究模式（2026-12-30，T-1236）

> **状态**　用户 2026-12-30 批准推进分路段差异化限速，并裁定既有协议 `setLaneSpeedLimit` 走独立 ADR（不计入现有权限）。本 ADR 限定 Rust `ideal` 研究与既有协议驱动，不改默认路径。

**背景**　[路线图](../research/roadmap-0.5-to-1.0.md) §0.5.0 第三阶段要求每次只增加一种扩展权限并单独写设计决策。逐车 VSL 已完成确认矩阵并判 `no_engineering_benefit`（[ADR-43](#adr-43)）。现有协议 `setLaneSpeedLimit` 可写 `(edge, lane)` 限速覆盖层，但既有审计明确其是否算“现有权限”需用户裁定；用户现裁定走独立 ADR，故按候选二单独立项。

**研究问题**　在相同 highM 需求时间结构、新配对种子与相同开环动作规则下，用既有 `setLaneSpeedLimit` 仅对合流段上游路段 2 全部车道施加 60 km/h 120 s 脉冲，相对恒 108 与共享 VSL 同脉冲，能否改变上游到达节奏并产生可用成本收益。

**设计边界**
- 仅 Rust `ideal`；不改 `src/`、默认仿真路径、默认标定、`LS_*`、既有协议或训练接口；不运行 Java。观察器经现有 `lane_api::dispatch("setLaneSpeedLimit", ...)` 驱动，并在每次写入后经 `getSingleLaneInfo` 回读校验。
- 分路段臂目标为 `(edge=2, lane=1..3)` 全部车道，按计划写 108→60→108 km/h 对应的 m/s 值；不写 RSU 目标、不写共享车型表；其他路段保持 XML 默认 30 m/s。共享臂沿用 `RSU_1` 共享 VSL；恒 108 臂沿用既有 108 目标。
- 默认 `LS_FOLLOW_LANE_CAP` 关闭，车道限速只在自由流分支与需求初始速度生效；覆盖层作用于整条车道/整段路段，不能只覆盖路段 2 末尾 100 m；分路段臂与共享臂的差值包含空间范围差。报告须单列这些边界。
- 场景、种子、判定与校验以 [预注册](../benchmarks/vsl/segment_vsl/PREREGISTRATION.md) 为准。

**理由**　保持默认兼容模式和 G1 不变，只通过既有协议与独立驱动回答分路段差异化空间限速是否能改善上游到达节奏；不新增 seam、`LS_*` 或协议字段。

**代价与边界**　每条目标车道每次段切换增加一次协议写入与回读；自由流分支之外的实际响应受限；结论只适用于该 4 场景、新配对种子、60 km/h 120 s 脉冲、路段 2 全车道目标与当前 Rust `ideal` 语义。

**证伪面**　① 分路段臂若写入 RSU 目标或改变共享车型表，说明机制隔离错误；② 默认路径或 G1 改变、`setLaneSpeedLimit` 语义/协议被修改，退出本 ADR；③ 写入失败或回读不一致，整矩阵 `invalid`；④ 收益只出现在事后挑选的场景/目标/种子，结论无效；⑤ 若必须修改跟驰分支、协议或默认标定才能得到效果，停止并新立 ADR。

**批准门**　用户已批准推进分路段差异化限速并裁定 `setLaneSpeedLimit` 走独立 ADR；本轮执行 Rust `ideal` 预注册、观察器、驱动、开发样本与确认矩阵。Java 对拍、新的 `LS_*`、协议扩展、跟驰分支扩展及其他第三阶段机制仍未批准。

**执行记录（2026-12-30）**　按[预注册](../benchmarks/vsl/segment_vsl/PREREGISTRATION.md)完成 4 个 highM 需求时间结构、5 对新配对种子（需求 65101..65105、交互 75101..75105）、三臂（`fixed108`/`shared_vsl`/`segment_vsl`）60 格确认矩阵与 36 格开发矩阵；分路段臂经既有 `setLaneSpeedLimit` 只写路段 2 全部 3 条车道，不写 RSU/共享车型表，每次写入回读校验。**判定 `no_engineering_benefit`**：分路段臂相对恒 108 四场全部 `no_gain`（成本均值 −0.55% 至 0.00%，最大出口损失 0.46%）；`rapid_fall` / `multi_cycle` 与 `fixed108` 轨迹逐格相同，另两场成本略高于恒 108；相对共享的主比较三场 `segment_better`、`multi_cycle` `inconclusive`（三场优势来自共享 VSL 成本增加而非分路段臂优于恒 108）。目标路段脉冲有效覆盖 1.000（共享 0.469–0.499）。开发 36/36、确认 60/60 格通过校验与 `--check`；未改 `src/`、标定、`LS_*` 或协议，未运行 Java/训练。完整结果见[报告](../benchmarks/vsl/segment_vsl/REPORT.md)。

<a id="adr-49"></a>

### ADR-49：TD-346/347 独立新版 v6/v7 预注册——补分组观测与逐周期恢复判定（2026-12-30）

> **状态**　冻结研究方案。[Rust-only smoke](../benchmarks/model_validation/synthetic/matrix/SMOKE_V6_REPORT.md) 与正式矩阵（[v6](../benchmarks/model_validation/synthetic/matrix/FORMAL_V6_REPORT.md) 12 会话、[v7](../benchmarks/model_validation/synthetic/matrix/FORMAL_V7_REPORT.md) 18 会话）均已通过，判定 `supported`。承接 [ADR-44](#adr-44) 与[剩余技术债研究方案](../research/remaining-tech-debt-plans-2026-12-30.md)。运行进度见 [v6 计划](../benchmarks/model_validation/synthetic/v6/PLAN.md) 与 [v7 计划](../benchmarks/model_validation/synthetic/v7/PLAN.md)。

**背景**　v1 合成矩阵中 TD-346（多入口高速 Java r2 降幅 0.7943 m/s 未过 1 m/s）与 TD-347（双路口基线 r2 恢复窗下游穿越为 0）的诊断表明：不是控制/信号机理失效，而是 v1 缺少窗内分组观测与逐周期分类，且 Java 同编号被当作配对。v1–v5 已冻结，任何观测/判定修订须另立版本。

**最小预研**　仅以本机既有 `runs/synthetic_v1_formal/` 密封记录复核原因；未启动新 Java。v6/v7 的 Rust-only smoke 以 `runs/synthetic_v6_rust_smoke`、`runs/synthetic_v7_rust_smoke` 验证完整性 5/5、静态/Rust 行为全过且离线 `--verify` 一致。

**最终选择**
1. 分设 `synthetic/v6`（`multi_entry_exit_highway`，TD-346）与 `synthetic/v7`（`signal_corridor`，TD-347），独立 profile、canonical 锚点、工具与 PLAN；v1–v5 只读，不改网络/需求/控制事件。
2. v6：`pre=[300,599]`、`zone=[900,1200]`；`reference_limit_kmh=40` 对所有臂（含 baseline）统一计算超限；采样新增 `window_group_stats`（edge/lane/origin/OD 样本、占比、均速、超限、静止、`queue_max`、窗内到达）与 `zone_arrival_series`；Java `r1..r5` 独立进程，组级判定（中位差 >1 m/s、精确 5 vs 5 置换 `p<=0.05`、control 内 pre-zone 降幅、构成标准化稳健性、超限响应、控制有响应），`invalid/not_supported/inconclusive/supported` 语义见 PLAN。
3. v7：相位观测延至 10–3600 ticks；按 `(40k,40k+40]` 周期记录实际绿灯区间、穿越归属（绿灯内或结束后 50 ticks）、可放行/晚到/未放行/无车分类、`red_crossings_outside_lag`；保留 v1 routes/clock/events/progression/pre-unchanged 与旧恢复窗 legacy 报告（不把 224.0 s 迁入旧窗）；恢复判定改为 Cycle 5–7 `(2001,3200]` 的 `recovery_phase/service_ok`，`offset10` 纳入恢复检查；Java `r1..r5`（18 会话），全部有恢复需求重复通过判 `supported`，部分失败或恢复需求不足判 `inconclusive`。
4. 矩阵执行器按 profile 调用工具自有 `run_protocol_session` 与 `evaluate_matrix` hook，旧 v1–v5 路径、报告与离线复核保持不变；v6/v7 profile 的 `source_sha256_lf` 锁定新工具及复用的冻结模块。

**代价与边界**　新增两套独立采样/评估器与测试；正式 Java 会话增量 v6 10 个、v7 15 个（均需另行授权）。结果只判结构与方向/恢复服务，不声称数值等价或 highM 验收带；选择 Java 重复数/门槛在冻结前已预注册，不得事后改窗或追加重复。

**证伪面**　若 v6/v7 任一完整性字段缺失、来源哈希漂移、窗口/事件/阈值改变，按 invalid 或作废处理；若 v7 的 Cycle 5–7 出现 eligible 而未放行或红灯越窗穿越，如实失败；若 v6 组级/构成标准化任一不满足，如实记 inconclusive 或 not_supported，不通过追加重复挽救。

<a id="adr-48"></a>

### ADR-48：`signalized_intersection` v5 将恢复窗对齐到恢复后首个东西向绿灯相位（2026-12-30，T-1221）

> **状态**　冻结研究方案。沿用 [ADR-47](#adr-47) 的非对称需求网络，仅修订恢复窗相位对齐。运行进度见 [v5 计划](../benchmarks/model_validation/synthetic/v5/PLAN.md)。

**背景**　v4 在 60/30 非对称需求下判定 `supported`，但恢复窗 `(221,230]` 位于东西向红灯相位（相位 2），控制臂仅凭连接器溢出记录到 1 次东西向穿越，不能独立证明恢复后东西向绿灯服务恢复。v1 的恢复窗 `(165,180]` 位于恢复时刻 150 s 后首个东西向绿灯相位（相位 1，161–180 s）末 15 s；v2 将恢复时刻后移到 200 s 后把恢复窗设为 `(221,230]`，却落在相位 2，v3/v4 沿用了该窗口。v1–v4 已冻结，修订观测位置须另立版本。

**最小预研**　只在 v4 非对称网络（road1=60、road3=30）与 420 s 时序上增加对齐窗口 `(205,220]`；Rust-only 结果 baseline/control 均为 94/94/0，控制臂控制窗东西穿越 8→0、均速 6.3304→1.6037 m/s、静止样本 1522、南北穿越 6→6；`(205,220]` 内两臂东西向穿越各 8 次、出口车道样本各 575，控制臂末车驶出 378.5 s（余量 41.5 s）。

**最终选择**　新增独立 v5 profile、校验器和 evaluator，复用 `networks/signalized_intersection_asymmetric.xml`。唯一修订是把 `recovery_ew_green` 从 `[2211, 2300]` 改为 `[2051, 2200]`，即恢复后首个东西向绿灯相位 201–220 s 的末 15 s（与 v1 恢复窗相对位置一致）。其余沿用 v4 的网络、需求、420 s 时长、t=100/200 s `setPhaseState` 事件、其他窗口、`r1..r5` Java 独立重复、0.1 s post-step 采样、`require_empty` 及全部结构与控制方向门禁；矩阵执行器增加 `--version v5`；v5 源文件指纹补齐 v2–v5 链式复用的全部判定脚本依赖。

**理由**　修正恢复窗的红灯相位歧义，使恢复判据直接观测东西向绿灯服务，同时不改变任何仿真机制、阈值或高流量/非对称需求变量。不新增 `LS_*`，不改默认仿真、协议、Cargo 或 highM G1。

**证伪面**　若任一 Rust 或 Java 重复出现未清空、OD 不闭合、控制窗东西穿越不归零、均速下降不足、南北服务缺失或对齐后的恢复窗无东西向穿越/出口样本，v5 如实记录失败，不修改 v1–v4，也不事后换回 `(221,230]` 或放宽阈值。`supported` 只适用于该非对称需求网络和冻结时序，不表示数值等价或 highM 七项轨迹验收带。

<a id="adr-44"></a>

### ADR-44：五类合成路网按场景独立预注册（2026-12-29，T-1212）

ADR-37 的 `ExperimentProfile` 要求单出口、单个目标路段、VSL 区和固定限速臂。五类样本含多出口选路、
车道封闭、相位写入和仅修改 XML 的偏移对照。用虚构的出口或限速字段填充旧结构会丢失验收语义。

在[合成路网 v1](../benchmarks/model_validation/synthetic/v1/PLAN.md)扩展实验配置，每张网独立声明入口、出口、OD、
对照臂、时间窗、重复数和验收条件。共享原有哈希口径、协议采样与各场景判定器。旧 profile、历史报告和 highM 验收带保持原样。
本版只判断指定需求下能否复现结构和控制响应方向。采样代理必须与守恒、路径及控制证据共同判断。

代价是新格式不能直接交给旧版固定限速 CLI。验收要求离线可独立检查五份配置，拒绝网络、输入脚本和规则漂移，
且缺少引擎、对照臂或重复记录不能判通过。既有样本只用于设计，正式运行另行授权。修订须新建版本，披露已查看的结果。

<a id="adr-47"></a>

### ADR-47：`signalized_intersection` v4 固定总量下改变需求分配（2026-12-30，T-1220）

> **状态**　冻结研究方案。沿用 [ADR-46](#adr-46) 的总需求，调整两个进口的需求分配。运行进度见 [v4 计划](../benchmarks/model_validation/synthetic/v4/PLAN.md)。

**背景**　v3 已在两个进口各 `volume=45` 的均衡高需求下判定 `supported`。该结果覆盖总需求 90 的均衡分配，不能说明高流量集中在受控东西向时，期末清空、南北服务和恢复方向仍成立。v1/v2/v3 已冻结，改变需求分配须另立版本。

**最小预研**　临时网络只把两个 `<carInput>` 改为 road1=`volume=60`、road3=`volume=30`，总需求仍为 90。Rust 420 s `traj_diag` 两次逐字节一致，输出 2,288,600 B。baseline/control 均为 94/94/0，OD 为 1→2=64、3→4=30；控制窗东西穿越 8→0，均速 6.3304→1.6037 m/s，控制臂静止样本 1522，南北穿越 6→6，恢复窗东西穿越 1。

**最终选择**　新增独立 v4 canonical 网络、profile、校验器和 evaluator。唯一变量是需求分配 60/30，其余沿用 v3 的 420 s 时长、t=100/200 s `setPhaseState` 事件、双控制前窗口、`r1..r5` Java 独立重复、0.1 s post-step 采样、`require_empty` 及全部结构/控制方向门禁。矩阵执行器增加 `--version v4`，输出目录与 v1/v2/v3 分离。

**理由**　固定总量改变分配能把负荷集中效应与总需求效应分开，仍保持拓扑、信号机理和判定合同不变。不新增 `LS_*`，不改默认仿真、协议、Cargo 或 highM G1。

**证伪面**　若任一 Rust 或 Java 重复出现未清空、OD 不闭合、控制窗东西穿越不归零、均速下降不足、南北服务缺失或恢复窗无东西向恢复，v4 如实记录失败，不修改 v3。若高流量入口导致观察窗不足，另立 timing revision，不事后延长时长或放宽门禁。`supported` 只适用于该非对称需求网络和冻结时序，不表示数值等价或 highM 七项轨迹验收带。

<a id="adr-46"></a>

### ADR-46：`signalized_intersection` v3 提高双向需求强度（2026-12-30，T-1219）

> **状态**　冻结版本。沿用 [ADR-45](#adr-45) 的时序，为 [ADR-47](#adr-47) 提供均衡需求基线。

**背景**　v2 已在两个进口各 `volume=30` 的均衡需求下得到 `supported`。该结论只覆盖固定需求，不能说明更高负荷下车辆守恒、期末清空和信号控制方向仍成立。ADR-45 规定改变需求必须另立版本，v1/v2 资产保持只读。

**最小预研**　临时网络只把两个 `<carInput>` 的 `volume` 改为 45。Rust 420 s `traj_diag` 生成 99 辆车、期末在网为 0，最后一条轨迹约 245.9 s。协议两臂均为 99/99/0，控制窗东西穿越 8→0、均速 15.9394→4.4248 m/s，控制臂静止样本 746，南北穿越 8→8，恢复窗东西穿越 1。预研未修改 v1/v2 文件，也未使用 Java formal 结果反选参数。

**最终选择**　新增独立 v3 canonical 网络、profile、校验器和 evaluator。唯一输入变量是两个进口 `volume=45`，其余沿用 v2 的 420 s 时长、t=100/200 s `setPhaseState` 事件、双控制前窗口、`r1..r5` Java 独立重复、0.1 s post-step 采样、`require_empty` 及全部结构/控制方向门禁。矩阵执行器增加 `--version v3`，输出目录与 v2 分离。

**理由**　需求强度是对 v2 结论的最小外推边界，保持拓扑、信号机理和判定合同不变，能区分“控制方向在更高负荷下仍成立”与“只在低负荷样本成立”。不新增 `LS_*`，不改默认仿真、协议、Cargo 或 highM G1。

**验证**　Rust-only smoke 的静态、`traj_diag`、两臂行为和五项完整性全部通过。随后在 Java 8、隐藏桌面、端口 7000 下完成 12 个会话，五次 Java 重复全部通过，所有会话 `present_end=0`，离线 `--verify` 重算一致，v3 判定为 `supported`。

**证伪面**　Rust-only 或 formal 任一项若出现期末未清空、非法 OD、控制窗东西穿越不归零、控制均速未下降、南北服务缺失或恢复窗无东西向恢复，v3 如实保留失败证据。若高负荷导致观测窗不足，另立 timing revision，不事后延长时长或放宽阈值。`supported` 仍只适用于该高需求 canonical 网络与冻结时序，不表示数值等价或 highM 七项轨迹验收带。

<a id="adr-45"></a>

### ADR-45：`signalized_intersection` v2 只修复观察时序并增加独立重复（2026-12-30，T-1218）

> **状态**　冻结版本。依据 [ADR-44](#adr-44) 修订时序与重复数，后续 [ADR-46](#adr-46) 沿用该设计。

**背景**　v1 formal 矩阵的 `signalized_intersection` 因一个 Java 控制重复期末剩 1 辆车、一个 Java 基线红停窗没有停驶样本而判 `invalid`。v1 已冻结，不能通过改写旧报告、放宽完整性或事后调参修复。v1 的 Rust-only 与 Java 单次报告显示路网、需求、信号周期和控制命令本身可观测，问题集中在期末余量与单个 15 s 红灯窗的随机覆盖。

**最终选择**　新增独立 v2 profile、校验器和 evaluator，v1 全部文件只读。v2 保持 canonical 路网、需求输入、20 s 两相位、车辆守恒、控制方向和五项完整性口径不变，只做以下预注册修订：单次时长 300→420 s，控制事件 60/150→100/200 s，在控制前增加第二组红停绿行窗口，控制窗改为 125–140 s、南北服务窗 145–160 s、恢复窗 221–230 s，Java 独立重复 r1..r3→r1..r5。两个同方向窗口在 v2 evaluator 中合并判定，Rust 控制前窗口仍须逐窗与基线完全相同。

**理由**　控制事件后移让两个相位周期在干预前可见，第二组窗口降低单窗随机缺样概率，延长时长为 Java 需求随机波动留出清空余量，增加重复数提供独立跨引擎证据。没有使用 v1 formal 结果反选车辆、需求或成功阈值，也没有修改默认仿真、协议、`LS_*` 或 highM G1。

**验证**　Rust-only smoke 的静态、`traj_diag`、两臂行为和五项完整性全部通过。随后在 Java 8、隐藏桌面、端口 7000 下运行 12 个会话（Rust 2 + Java 10），五次 Java 重复全部通过，12 个会话均 `present_end=0`，离线 `--verify` 重算一致，v2 判定为 `supported`。

**边界**　`supported` 只适用于该 canonical 路网、固定需求和 v2 时序，表示结构与控制响应方向一致，不表示数值等价，也不外推 highM 七项轨迹验收带。若要改变需求、拓扑或判定方向，另立 v3。

<a id="adr-43"></a>

### ADR-43：0.5.0 第三阶段候选一——逐车 VSL 研究模式（已批准限定范围）

> **实施进度**　研究接口、Rust `ideal` 开发样本与经用户 2026-12-30 批准的确认矩阵已完成（见文末确认矩阵执行记录）。下文的授权范围仍有效。

**状态**　已批准的限定实施范围。用户已批准先实现研究专用接口并运行开发样本，限定 Rust `ideal`，不新增 `LS_*`、不改既有协议、不进入正式矩阵。跨引擎对拍、训练恢复、其他第三阶段机制和长期环境开关仍未授权。

**背景**　`research/roadmap-0.5-to-1.0.md` §0.5.0 将第三阶段定义为有条件的扩展权限研究，并要求每次只增加一种机制，实施前单独写设计决策并取得明确批准。0.5.0 第一阶段和第二阶段均未得到稳定收益，`DEV_LOG.md` 已记录第三阶段暂未启动。现有 VSL 将 `VehicleType.maxSpeed` 作为按车型共享的可变上限，`setSingleVehicleMaxSpeed` 也写入同一张共享表，无法单独回答逐车控制权限是否具有增量价值。

**研究问题**　在相同路网、需求、种子、观测和动作规则下，把 VSL 上限从按车型共享改为按车辆临时生效，是否产生可重复的增量收益，并且不破坏车辆守恒、出口安全边界和默认仿真确定性。

**设计边界**

- 本 ADR 只覆盖第三阶段顺序中的第 1 项「逐车 VSL」。分路段差异化限速、匝道流量控制和 VSL 与匝道协同控制仍需各自的 ADR。
- 首轮研究限定 Rust `ideal` 模式。`phy`、`phy_mac` 的目标寻址、丢包保持、应用时序和跨引擎可比性另行决策。
- 既有 68 条 socket 命令、默认路网、默认标定、训练接口和兼容模式均保持不变。
- 研究入口拟采用仅供预注册驱动使用的 typed seam，不能通过既有 socket 命令触发。是否需要长期可用的显式环境开关，留待批准后的独立决策。
- 本 ADR 不改变跟驰分支的 `maxSpeedCopy` 语义。逐车上限首轮只复用当前 VSL 的自由流限速路径，以便把变量限定在控制权限范围。若要把逐车上限扩展到跟驰分支，须另立 ADR。

**拟议语义**

1. 研究入口接收一组明确的 `(vehicle_id, limit_kmh)` 目标和当前控制时刻。目标车辆只在 VSL 控制区内获得临时上限，其他同车型车辆不受影响。
2. 逐车有效上限与车道限速、车辆基础车型上限共同参与自由流速度计算。建议采用三者的最小值，逐车上限清除后回到车辆基础车型上限与车道限速的既有组合。
3. 逐车状态独立存储，不写 `type_max_speed`，也不通过恢复共享车型表来清除另一辆车的状态。
4. 控制时序沿用当前 VSL 的整秒动作网格和 10 Hz 出区检查。车辆离开控制区、离网或目标失效时清除该车临时上限。
5. 研究驱动必须记录命令目标、实际应用、清除、目标车辆不在区内、车辆离网和未观测到目标等事件。未应用的命令不能计入控制覆盖率。
6. 目标集合必须由决策时可用的状态按预注册规则生成。使用已记录动作回放时，结果只解释为权限机制的开环对照，不宣称闭环策略收益。

**候选方案**

1. 保持现有共享车型上限，第三阶段不启动。优点是零实现风险，代价是无法回答共享权限是否掩盖逐车控制效果。
2. 在研究专用 typed seam 中实现逐车临时上限，默认路径不启用，首轮只跑 Rust `ideal`。这是本草案的拟议方案。
3. 修改 socket 协议或无线消息，增加车辆目标标识，并同步支持跨引擎。该方案协议表面和对拍成本较高，不纳入首轮。
4. 直接把现有 `setSingleVehicleMaxSpeed` 改成逐车语义。该方案会改变既有协议含义，违反当前源码事实和兼容边界，不采纳。

**待批准的研究矩阵**

- 先做开发样本，确认逐车状态的应用、清除、车辆守恒和默认模式不变，再决定是否进入确认矩阵。
- 确认矩阵建议复用 0.5.0 第二阶段登记的四个 highM 需求时间结构，使用新的配对种子。具体样本量、场景选择和停止条件须在用户批准后写入独立预注册文件。
- 每个场景至少保留恒 108 参考臂、现有共享 VSL 臂和逐车 VSL 臂。共享臂与逐车臂使用同一动作规则和输入种子。
- 主要比较是逐车 VSL 相对共享 VSL 的增量差值，同时继续检查相对恒 108 的总成本、出口损失和实际速度响应。逐车臂若只优于共享臂但仍劣于恒 108，不判为可用收益。
- Java 对拍不属于本 ADR 的授权范围。只有 Rust 研究结果显示语义稳定，且另有 ADR 规定 Java 端目标寻址语义时，才可提出跨引擎对拍。

**拟议验收条件**

- shared 默认模式的 G1 轨迹逐字节一致，既有协议冒烟、语料和门禁不因草案实施而改变。
- 逐车模式只改变目标车辆的临时上限，不改变同车型其他车辆，也不写入共享车型上限表。
- 目标应用、出区清除、车辆离网清理和未命中事件均有可复核记录，车辆守恒成立。
- 按既有路线图口径计算总成本。若要宣称收益，独立场景上的相对恒 108 平均改善率双侧 95% 置信区间下界须严格大于 1%，每个场景出口损失不得超过 2%，且动作必须产生可测交通响应。
- 决策只使用当时可用的状态信息。使用未来轨迹、事后筛选目标车辆或事后改动阈值的结果不得进入收益判定。
- 任一默认路径、协议语义、标定参数或 `LS_*` 集合变化，都自动退出本 ADR，转入新的决策记录。

**代价与边界**　逐车状态会增加仿真状态和诊断输出，研究驱动需要处理车辆生命周期与目标集合复算。首轮 Rust `ideal` 结果不能证明 Java 或无线模式下的逐车控制等价，也不能证明策略最优。保留当前自由流分支语义会使跟驰车辆的实际响应受既有 `maxSpeedCopy` 限制，报告必须单列该边界。

**证伪面**　① 若逐车清除仍会恢复其他车辆的共享上限，说明状态隔离设计错误；② 若目标车辆不在控制区时仍产生有效限速，说明控制区判定或时序错误；③ 若 shared 模式 G1 改变，说明默认路径被意外接入；④ 若逐车臂的收益只出现在事后挑选的场景或目标集合，结论无效；⑤ 若必须修改现有 socket 命令、无线帧格式或跟驰分支才能得到预期效果，当前方案停止并新立 ADR。

**批准门**　用户已批准本 ADR 的第一步执行范围（研究专用 typed seam、Rust `ideal` 和开发样本），并于 2026-12-30 批准按本 ADR 拟议范围执行确认矩阵（Rust `ideal`、4 场景、5 对新配对种子、三臂；对应 T-1235）。尚未批准：Java 对拍、新的 `LS_*`、协议扩展、跟驰分支扩展以及其他第三阶段机制。

**执行记录（限定范围）**　已实现研究专用 typed seam `Simulator::try_set_research_vehicle_vsl_limit` 与只读读面 `research_vehicle_vsl_limit`，新增逐车请求表和生效表。开发样本为 `examples/vsl_vehicle.rs`，使用 `runs/highM_decoded.xml`、Rust `ideal`、120 s 单回合。结果为 65 辆车辆登记请求、12 辆同时生效峰值、65 次请求、7726 个生效采样、65 次应用、59 次清除、共享车型上限保持不变。该结果只验证接口和状态生命周期，不构成正式收益结论。

**三臂开发样本更正**　早期示例将未下发 RSU 目标的臂标为恒 108，并将全程出口数与预热后的成本并列。批次 322 显式下发 108 km/h，统一统计窗口。原始口径见开发日志批次 320，复核结果见批次 322。

**粘性共享诊断（用户追加批准，仅开发样本）**　通过 `Simulator::enable_research_sticky_shared_vsl` 在 Rust `ideal` 单回合中跳过出区恢复车型上限。出区仍清除本车标记，初次限速和后续更新仍需该车型有车在整秒进区。即使控制区清空，最近写入的上限也持续作用于全网同车型，直到下一次写入或重置。无额外限速值、环境开关或 socket 命令。

用粘性共享与普通共享的差值检验取消恢复的影响，再看逐车与粘性共享的成本差是否消失。[开发记录](../DEV_LOG.md)批次 322 显示差距反向且区外车秒显著不同。该对照不支持将原差距全部归因于出区恢复，不能据此估计单一机制的贡献比例。

**控制区内限定共享诊断（用户追加批准，仅开发样本）**　通过 `Simulator::enable_research_zone_bounded_shared_vsl` 开启：共享车型表的写入、出区恢复与整秒首次应用时机不变，仅速度链读取时让控制区内车辆读共享表、区外车辆回退 `type_base_max_speed`。只接受 Rust `ideal` 与有 VSL 控制区的路网，`reset` 清除，无新增限速值、环境开关或协议。该臂与普通共享只差空间作用范围一个因素；与粘性臂分别隔离范围与持续性。[开发记录](../DEV_LOG.md)批次 323 显示：相对普通共享总成本 −588.6 车秒（区外 −555.7），逐车相对控制区限定共享 +757.7 车秒（区内 +710.2、有效覆盖 48.38%→96.09%）；普通共享到逐车的 +169.1 是方向相反的两项对照之和，不是因果占比。单回合开发样本且预热后各臂在网量不同，不构成收益或一般化结论。

**确认矩阵执行记录（用户 2026-12-30 批准，T-1235）**　按[预注册](../benchmarks/vsl/per_vehicle_vsl/PREREGISTRATION.md)在 4 个 highM 需求时间结构、5 对全新配对种子（需求 64101..64105、交互 74101..74105）上完成 Rust `ideal` 三臂（`fixed108`/`shared_vsl`/`vehicle_vsl`）60 格确认矩阵，开环动作规则为各场景 120 s 60 km/h 脉冲（与共享臂同一 plan JSON）；逐车臂用既有 study seam 在控制区整秒生效、不写共享表。**判定 `no_engineering_benefit`**：逐车臂相对恒 108 四场全部 `no_gain`（成本均值 −1.42% 至 −0.15%，最大出口损失 0.72%），共享臂也全部 `no_gain`；主比较逐车 vs 共享四场全部 `inconclusive`（配对成本差 95% 区间均跨 0）。逐车臂脉冲段实际有效限速覆盖率 0.965–0.973，明显高于共享臂 0.458–0.500，但未转化为成本收益。60/60 确认格与 36/36 开发格通过守恒/到达/先验一致性校验，`--check` 离线重算通过；未改 `src/`、标定、`LS_*` 或协议，未运行 Java/训练。完整结果见[报告](../benchmarks/vsl/per_vehicle_vsl/REPORT.md)。

<a id="adr-42"></a>

### ADR-42：无线 M4 范围收口与 M5 验收范围（T-1176，批次 313，2026-12-29）

> **状态**　M4 范围已确定，M5a–M5c 已完成，见[无线验证报告](../benchmarks/wireless/REPORT.md)。

**背景**：ADR-30/31 已交付 M1–M3（`ideal` 默认、`phy`、`phy_mac`），M4（OLSR、静态路由、完整 V2X 消息与编码）和 M5（联合对拍、性能优化、训练与评价验证）尚未立项。wireless-gap 调研按原版全协议栈估算 M4 的 OLSR/路由 6–12 人日、消息/编码 4–10 人日。本票先回答「OLSR/路由是否真的需要」。

**源码事实（`<RS>\decompiled` CFR 树）**
- **单播/路由无消费者**：`ApplicationLayer.sendUnicastMessage`（`ApplicationLayer.java:52`）与 `MAPMessage.sendMAPMessage`（`MAPMessage.java:85`）在整个 `com/nj/simapp` 树中零调用方；`NetworkLayer.sendPacket`（`NetworkLayer.java:59`，唯一走路由查表）只被 `sendUnicastMessage` 调用；`StaticRoutingProtocol` 仅被 import/`instanceof`，无 `new` 实例化；运行期 BSM（`BSMMessage.java:99-104` → `ApplicationLayer.broadcastSafetyMessage`）与 RSU VSL（`RSUAppLayer.java:122-131`）均为 `NetworkLayer.broadcastPacket`（`finalDest == null`），不查路由、不转发。
- **ASN.1 编码不执行**：`BSMMessage` 构造 `BasicSafetyMessage` 对象但只提供 `getAsn1Bsm` 访问器，树内无 `encode` 调用；实际只按固定模拟大小 `40 + 54 + 120 = 214` 字节计入帧长（`MacLayer.estimateSize` ⇒ 1872 bit；本实现 `BSM_FRAME_BITS` 同值）。VSL 文本走 `AppDataPayload(sender, msg, time)` ⇒ `msg.getBytes().length + 54`，忽略 `broadcastSafetyMessage` 的 `packetSize=200` 实参；本实现 `vsl_frame_bits` 同口径。M4 不改帧长与消息字段。
- **OLSR 控制帧是运行期唯一实际无线动作**：`NodeV2XRegistry.syncFromDirector`（`:34,46`）给每个 OBU/RSU 装配 `new OLSRRoutingProtocol(node)`；`NodeV2X.activate`（`:152`）启动协议（`isRunning` 守卫下只启动一次）。`OLSRRoutingProtocol` 周期广播 HELLO（2.0 s，`:42,81`）与 TC（1.0 s，`:43,124`；仅当存在至少一个双向邻居时发送，`:131-137`；邻居变化即时补发 TC，`:315-319`），`OlsrPayload` 无 simulatedSize ⇒ 载荷 0 字节 ⇒ `MacLayer.estimateSize` 得 **160 bit** 广播 DATA 帧；与 BSM/VSL 共用 MAC 队列和共享信道。邻居表/MPR/路由表/ETX 仅被 GUI `SimulationPanel.drawConnections` 读取（`SimulationPanel.java:75-80`），socket 与训练观测均不读取；`NetworkLayer.getNeighbors` 无调用方。
- **测试与线缆面**：Rust 现有 `phy_mac`（M3）的 BSM 帧 1872 bit、VSL 帧 `vsl_frame_bits`、网络层 `(src, seq)` 去重与 RSU/OBU 应用语义与上述原版广播路径一致，本决策不需要改代码。

**OLSR 控制帧上界实测**（临时原型：每个 OBU/RSU 在激活时刻起无条件每 2 s HELLO、每 1 s TC 各入队一条 160 bit 广播帧；真实 TC 受双向邻居门控，故这是上界；原型已还原、未入库；方法见 `benchmarks/wireless/REPORT.md` 的 T-1176 节）
- highM 30 s（默认无线种子）：attempts 2336 不变；enqueued 2336→2761（+18.2% 帧量）；RSU BSM 接收 302→296（**−1.99% 相对**，接受率 0.129281→0.126712）。
- highM 300 s：attempts 53409 不变；enqueued 53527→62197（+16.2%）；接收 7267→7305（**+0.52% 相对**，接受率 0.136063→0.136775）。
- 两时长符号相反、幅度 ≤2%，且原型还包含固定的 RNG 流位移（退避/衰落抽样序列随新增帧改变）⇒ 无系统性损失证据；`lastEventTimeSeconds` 也因只增少量同网格事件而无量级变化（MAC tick 已每节点 0.01 s 推进事件时钟）。
- 同机 300 s Rust 三模式：`ideal` 0.524 / 0 μs；`phy` 0.1603 / 312 μs；`phy_mac` 0.1361 / 4249 μs（T-998 Java base 300 s 3 次合并 0.1301 / 4.19 ms，仅作量级参照，正式跨引擎对照属 M5a）。

**可选方案**
1. 完整复刻 M4：实现 OLSR 路由表/MPR/Dijkstra、静态路由、单播转发、MAP、ASN.1 编码——主要路径零调用方、无任何 socket/训练可观测消费，成本 10–22 人日仅换来死代码与额外事件开销。
2. 最小 M4：只为 OLSR 控制帧建模（160 bit HELLO/TC + 双向邻居门控）——上界实测信道效果 ≤2% 且符号不定；需新增邻居表/平滑 RSSI/门控状态与定时事件，收益与行为差异不成比例。
3. **收口 M4：不实现 OLSR/路由/编码；M5 按三项范围立项，先做跨引擎对拍与性能基线**（本 ADR 选择）。

**最终选择**：方案 3。
- **M4 关闭**：不实现 OLSR 路由表/MPR/邻居状态机、静态路由、单播/转发、MAP、ASN.1 编解码、OLSR 控制帧；现有 `phy_mac` 的 BSM/VSL 帧长与字段口径经本票核对无需改动。不新增 `LS_*`，默认 `ideal`、G1 与 `phy_mac` 输出不变。残余近似登记到已知差异 #7 与 wireless-gap 调研。
- **M5 范围**（拆票 `T-1177`–`T-1179`，均不改变默认模式）：
  - **M5a 跨引擎对拍（T-1177）**：highM 300 s、10 m 箱、默认种子；Java 独立重复运行（RNG 不可播种，沿用 T-998 的独立重复口径），Rust 确定性跑 `ideal`/`phy`/`phy_mac`；报告分箱接受率、到达时延、合并值与缓存/过期检查；描述性对照，不设「数值接近即通过」的任意阈值，不改参数来贴曲线。
  - **M5b 观测/策略/奖励影响（T-1178）**：把各模式收到的 BSM 交给同一观测编码器与固定/反馈策略（复用训练程序 `LiikesimEnv`/`policy_runner.py` 口径），比较字段缺失率、观测差异与动作分歧；闭环奖励另做同种子配对实验；不得把开环观测差异直接归因为奖励变化。
  - **M5c 性能基线与优化边界（T-1179）**：测 `ideal`/`phy`/`phy_mac` 在 highM 30/300/600/3600 s 的墙钟、峰值内存与事件/帧量（记录 commit 与二进制摘要）；现有基线：30 s 0.165 s、300 s 6.97 s（`phy_mac`，本机单次）。先评估是否需在 M5b 全回合前优化；任何优化须保持模式语义/种子可复现，破坏既有 fixture 读数的行为改动另立 ADR。

**代价与边界**：M4 残余为「OLSR 控制帧不建模」——理论上共享信道竞争/NAV/干扰与 `lastEventTimeSeconds` 微序可能不同，上界实测 ≤2% 相对且无系统方向；训练/评估若要逐包对齐 Java 仍需先证伪此项。M5a 仍是描述性对照，`supported` 不宣称逐包等价；M5b 依赖外部训练程序环境与时延较长的 `phy_mac` 全回合（M5c 先给成本）；M5c 不承诺具体加速倍数。默认路径、`LS_*` 数与 `Cargo.*` 不变。

**证伪面**：① 若发现原版运行期路径实际调用 `sendUnicastMessage`/`MAPMessage`/路由表或 socket/训练读取 OLSR 邻居状态 ⇒ M4 重开；② 若后续高密度/多场景实测发现 OLSR 控制帧或路由变化显著改变收包/观测（超出本票上界幅度与随机涨落）⇒ 重评最小 OLSR 控制帧建模；③ 若 M5a 出现与 MAC/时序解释不符的分箱形状差异 ⇒ 先诊断模型而非调参，必要时另立 ADR；④ 若 M5b 因全回合耗时无法执行 ⇒ 按 M5c 结果限定场景或先优化，不静默改默认模式；⑤ 若本决策改动默认轨迹/G1 或新增 `LS_*` ⇒ 判错。

**执行补充（T-1177–T-1179，2026-12-29 / 批次 314）**：三项已执行，工具与预注册见 [`benchmarks/wireless/M5_PREREGISTRATION.md`](../benchmarks/wireless/M5_PREREGISTRATION.md) 与 `m5_compare.py`/`m5_policy.py`/`m5_perf.py`，完整表见 [`benchmarks/wireless/REPORT.md`](../benchmarks/wireless/REPORT.md) 的 M5a/M5b/M5c 节。
- M5a：highM 300 s，Java 3 次合并 0.129880 / 4111.7 µs；Rust `phy_mac` 0.136063 / 4249.3 µs，0–120 m 逐箱差 −2.34…+2.23 pp；`phy` 0.160310、`ideal` 0.523826 ⇒ `phy_mac` 逐箱与合并量级最接近 Java（描述性，不宣称逐包等价）。
- M5b：highM 3600 s、种子 7/7，6 单元全 `complete`；fixed 策略三模式动作/奖励相同（missing_fraction 0 / 0.005848 / 0.019006，均集中在 `downstreamMeanSpeedMs`）；feedback 三模式动作序列也相同（0 分歧），但 `reward_sum` ideal −1228.058、phy −1081.251、phy_mac −1029.755（同动作下差异来自 VSL 下行送达/生效时机，不归因于上行观测或策略动作）。
- M5c：`phy_mac` 3600 s 墙钟 1256.952 s（600 s 25.931 s）、峰值 62.98 MB；`ideal`/`phy` ~12 s。超过 600 s 边界 ⇒ 全回合 `phy_mac` 为高成本研究模式，另立 T-1180 优化票；默认与语义未改。**T-1180 优化后（2026-12-29）**：`phy_mac` 3600 s 墙钟 343.210 s（600 s 6.856 s；12 格指标与优化前完全一致，300 s CPU 8.95→3.07 s），已低于 600 s 边界但仍是 `ideal` 的约 33×，继续定位为高成本研究模式；T-1180 关闭。

<a id="adr-41"></a>

### ADR-41 研究包接入 highM/训练实验链与外部运行依赖（T-1172）

> **状态**　现行研究包范围。部分替代 [ADR-40](#adr-40)，研究包已接入 highM 实验链。

ADR-40 决定研究包只复用 ramp_merging 快速验证、highM 旧链留在开发工作区。用户要求消除该覆盖缺口：研究包与 GUI 实验面板同时接入 highM 旧实验链（固定限速 `sweep.py`/`analyze.py`/`preflight.py`、固定与反馈策略 `policy_runner.py`、跨引擎 `cross_engine.py`/`compare_engines.py` 及实验 CLI），不再依赖源码工作区。

决定：研究包额外携带上述脚本与契约模块、`plan_defaults.json`、场景文件、canonical `networks/highM.xml` 与同源构建的 `target/release/examples/vsl_observe.exe`；路径默认按包根、同级目录与仓库 canonical 路网解析，外部依赖可用 `LIIKESIM_TRAINER`/`LIIKESIM_TRAINER_PYTHON`/`LIIKESIM_SIMULATOR_DIR`/`LIIKESIM_JAR`/`LIIKESIM_JAVA` 覆盖。Python 3.12、训练程序目录及其 Python 环境、Java jar/JRE 与 numpy 不随包分发，只在包内使用说明注明运行环境依赖与默认同级布局（用户指示：包内注明即可，不单独配置）。GUI 研究面板在研究包（无 `.git`）默认显示 ramp_merging，开发工作区保持 highM 默认。历史动态响应 v2 离线复算与需携带原样本的正式矩阵仍在开发工作区执行。

代价：研究包增加约 1.3 MB 观察器；外部依赖缺失时 highM/训练实验在 preflight 阶段失败并列出具体路径。验收：脱开源码目录解压后，按包内说明放置或指定外部依赖，preflight、单格 highM sweep→replay→analyze 与 GUI 脚本定位通过，ramp_merging 快速实验与归档复核保持通过。

<a id="adr-40"></a>

### ADR-40 实验资产与研究发行边界（T-1163）

> **状态**　部分替代。研究包的 highM 覆盖范围见 [ADR-41](#adr-41)。资产指纹、隔离与正式矩阵授权原则仍有效。

基线 0df4316。highM 峰前 v4 的 45 格原日志可通过 --check。动态响应 v2 同一命令因 target 中 Rust 程序从 b2bb4f70 变为 04b7d0e6 被拒，其他输入一致，按记录复算的四份分析产物与入库版相同。ramp v4 正式报告也记录旧程序。发布 GUI 仅六项文件，实验启动还依赖编译机上的 sweep、analyze 和外部训练环境。

决定保留所有冻结入口及指纹。新研究入口每次创建独立目录，运行前复制 Rust 程序，以空间换取构建隔离。严格校验核实归档文件，离线复算只声明样本与分析一致，不补造丢失的程序。摘要用于检测意外变化，不提供来源认证。Java 和训练程序留在外部。

研究包复用已注册的 ramp 版本做 Rust 快速验证，highM 旧链保留在开发工作区。验收要求脱离源码目录运行、重读结果、拒绝覆盖和损坏资产。正式矩阵仍须单独授权。

> 本卷由 [PROJECT_REFERENCE.md](../PROJECT_REFERENCE.md) §6 分出，保留原编号与标题。
> [第一卷](adr-1-12.md) 收录 ADR-1 至 ADR-12，[第二卷](adr-13-24.md) 收录 ADR-13 至 ADR-24。本卷从 ADR-25 起，范围见卷首。

## 6. 决策记录（ADR 摘要）

<a id="adr-25"></a>

### ADR-25：动态交通控制实验的首批立项范围与验收口径（批次 212，2026-12-24）

> **状态**　首批立项已落实。场景、诊断、策略和统计分别见 [ADR-26](#adr-26) 至 [ADR-29](#adr-29)，后续比较规则见 [ADR-34](#adr-34)。

**决策背景**：[实验就绪度调研](../research/experiment-readiness-2026-12-24.md)记录了 GUI 生产启动链路的两个阻断点、历史 DQN 对照结果和指标缺口。需要同时解决实验能否执行、控制是否生效、结果能否公平比较三个问题。

**前提拆解**

- 不可变事实：已有 highM 固定限速和默认轨迹基线。原始样本需保留。相同交通场景的确定性复跑不能增加独立样本量。Java 随机源仍不可控。
- 习得惯例：highM、180 秒预热、30 秒控制窗、108 km/h 对照来自既有实验。首轮沿用以便回归，其他场景须另记适用范围。恒 108 和不施加控制须分别定义。

**可选方案**：直接扩大训练能复用现有程序，但难以区分策略失效、动作未生效和指标遗漏。先打通真实执行、场景、诊断、对照和评价，会推迟大规模训练，但能逐层核验结果。

**已确认的选择**：用户批准先立项 T-975～T-979，保留调研记录与决策共识。当前不启动实现。既有 ADR-11、ADR-22～24 继续适用，不重设 6/8 验收带，不据此批准新增环境开关。T-980～T-984 仅为前次建议，未立项。工单状态只在本机 TO-TICKETS 维护。

**执行建议与验收草案**（供认领时细化，具体算法和数值阈值尚未拍板）

| 工单 | 交付与可复核的通过条件 |
|---|---|
| T-975 | 在独立输出目录从真实 GUI 发起 highM 3600 秒实验。依次完成批跑、观察器回放、分析，114 窗全部匹配，面板可打开报告。核对非默认 Python、交互、需求种子从表单、计划到实际进程与记录一致。旧输出不可覆盖，失败、取消、重试和缺回放均不得误报完成。 |
| T-976 | 在 highM 上组合主线与匝道需求、分时变化、需求种子和交互种子。交付可复跑清单与训练、验证、测试划分。同一场景跨策略共享，跨集合重复输入可检出。抽验同配置复现、异需求改变到达序列、默认配置不变。 |
| T-977 | 用限速下降、恢复和多次切换记录命令、广播、逐车接收或应用、速度响应和出区恢复。按车道、车型及跟驰状态区分可观测样本，报告覆盖分母、延迟分辨率、缺失与不可观测项。对账已有短探针，不用超速比例代替接收率。 |
| T-978 | 统一观测、动作、时钟、重置与逐窗日志，接入固定控制和至少一种可解释的反馈规则。固定 108 复现旧基线，反馈策略在构造输入和实跑路网中验证动作切换、边界与回放。没有收益也可通过工程验收。 |
| T-979 | 统一统计期，分别列出入口等待、在网时间、未完成行程、主线/匝道、拥堵及出口指标。说明预热与截尾口径，核对车辆守恒并防止重复计时。按匹配场景计算差值与区间，标出样本量；缺配对、零出口和重复运行不得伪造有效样本。 |

**依赖与影响**：建议先修 T-975。T-976 与 T-977 可独立准备，T-978 用两者验证场景和动作，T-979 可提前定义口径，最终用 T-978 的同场景对照验收。首轮产出应能解释策略在哪些条件下改善、持平、恶化或证据不足。是否扩大训练或迁移到 Java 留待结果复核。

<a id="adr-26"></a>

### ADR-26：highM 需求场景目录与场景计划扩展（T-976，批次 219）

**背景**：ADR-25 要求 T-976 在 highM 上组合主线与匝道需求、分时变化、需求种子和交互种子，交付可复跑清单与训练/验证/测试划分。既有计划的 `demands` 只能给六条 `carInput` 施加同一比例，无法表达独立主线/匝道需求与分时变化，也没有跨集合重复输入判据。

**选择**：
- 场景目录 `benchmarks/vsl/scenarios/catalog.json` 显式列 `train` / `validation` / `test` 场景；每个场景含 `id`、`split`、`mainline_pct`、`ramp_pct`（各为标量或 3 元素正整数列表，对应 highM 主线 1 / 匝道 5 的 `0–900 / 900–2700 / 2700–3610` 三个时段）、`demand_seed`、`interaction_seed`（两者均用 `default` 或无前导零的十进制 u64 字符串）。缩放沿用 `(volume * pct + 50) // 100`，全部 100 返回原始路网字节。
- 输入签名 = 取整后的六个 `carInput.volume` + `demand_seed` + `interaction_seed`；`scenario_library.validate_catalog` 拒绝重复 id 与跨集合/集合内重复签名（标量与列表写法归一化后等价也会命中）。
- 场景与策略解耦：`build_plan(scenario, speeds=...)` 用同一场景展开不同固定限速策略；场景计划以 `scenario` 字段取代旧 `demands` / `seeds` / `demand_seed`，任务目录与 ID 使用 `sc<id>_s<交互种子>_v<限速>_r<重复>`，路网写 `sc<id>.xml`；任务记录与分析记录携带场景字段并互相核对，`demand_pct` 固定写 100 仅作旧分组轴占位。旧计划与默认 54 回合路径的键集、目录名和路网字节不变。
- 跨引擎工具拒绝场景计划/任务；Java 随机源仍不可控，不作场景配对。

**代价与边界**：一个计划只承载一个场景（跨场景汇总由目录层另做）；`demand_pct` 占位值兼容旧分组但需读 `scenario_id` 区分；新增场景须显式入目录并通过签名唯一性；首轮只覆盖 highM 六输入三时段结构，其他路网或时段数须扩展格式。

**证伪面**：① 若后续需要同计划内多场景或按场景汇总，需要扩展 analyze 分组键与 manifest 场景列表；② 若路网/时段结构改变，`HIGHM_VOLUMES` 顺序与 `scaled_net` 校验必须升版；③ 若 T-978 策略接口替换固定限速列表，`build_plan` 的 policy 入参与任务 `speed_kmh` 映射需同步；④ 若 Java 获得可控需求/交互随机源，跨引擎拒绝项需重新评估。

<a id="adr-27"></a>

### ADR-27：VSL 逐车诊断读面与多段限速追踪（T-977，批次 220）

**背景**：ADR-25 要求 T-977 记录限速下降/恢复/多次切换下的命令、广播、逐车接收或应用、速度响应与出区恢复，并按车道、车型、跟驰状态分层。既有 `vsl_coverage.py` 每 1 s 只读协议四层，无法区分逐车 latch 或跟驰状态，也没有多段调度与逐车事件账本。

**选择**：
- `Simulator::vsl_vehicle_state(id) -> Option<VslVehicleState>` 提供只读单车诊断：`in_control_zone` / `latched` / `on_road_phase` / `leader_gap_m`，直接复用内核 `in_vsl_zone` / `vsl_latched`，前车按 `(edge, lane, pos, id)` 顺序取最近前方车辆（诊断用；不是新协议命令、不改默认行为）；T-993 将匿名四元组改为命名字段并新增同义批量 `vsl_vehicle_states`。
- 新增 `examples/vsl_trace.rs`：按 0.1 s 网格执行任意连续限速段计划，输出 meta + sample JSONL（RSU 状态、逐车 zone/latch/phase/speed/type/leader gap/type cap）；`benchmarks/vsl/vsl_diagnostics.py` 解析、分层、计算覆盖分母、应用/清出延迟与速度响应，并报告缺失/不可观测项。
- 对账口径：把 0.1 s trace 重采样到既有探针的 1 s 网格，复用 `vsl_coverage.sample_zone_stats` / `summarize`；因协议侧速度为 f32 口径，容差 1e-4 m/s。超速比例只作速度辅助字段，不作为接收/应用率。

**代价与边界**：OBU 下行接收事件在协议中不可观测，报告为 `unobservable`；latch 位是内核 apply 相位证据，不等于 OBU 实际收包。`type_cap_ms` 是按车型共享表，单车的清出不代表全局上限一定恢复（其他同型车仍可能 latch）。首轮只覆盖 highM 路网和固定 dt=0.1 s；逐车前车是诊断近似，不替代内核 `LaneIndex`。

**证伪面**：① 多车同类型仍 latch 时不应把全局 type cap 恢复当逐车事实；② 车辆离开 trace 前仍 latch 要记 `latched_at_trace_end` 或 `disappeared_while_latched`，不能伪造 clear；③ 零在区样本时覆盖率分母为空，输出 `None` 而不是 0/1；④ 1 s 对账若差超过协议 f32 容差则不得声称一致。

<a id="adr-28"></a>

### ADR-28：统一固定/反馈控制策略接口与决策回放（T-978，批次 221）

**背景**：既有固定限速实验通过外部训练程序 `main.py --mode fixed` 跑，动作在整回合恒定，无法表达按观测切换动作的反馈策略，也没有统一的策略边界/回放验收。直接重写环境会复制 observation、时钟、重置与奖励，带来口径漂移风险。

**选择**：
- 复用 `训练程序/env/LiikesimEnv`（reset、时钟、BSM 观测、奖励、`simulation_steps.csv`、逐窗 `windows.jsonl` schema）作为唯一观测/时钟/重置/日志实现；`benchmarks/vsl/policy_runner.py` 只增加策略层、服务器起停与日志落盘。运行用项目 Python 3.12（需 numpy），通过 `--trainer-dir` 指向本机训练程序目录；不改变训练程序文件。
- `benchmarks/vsl/control_policy.py` 提供纯函数策略：`fixed` 恒发一个梯级限速；`feedback` 按上一窗 BSM 观测 `mergeMeanSpeedMs` 做滞回控制——`< low_ms` 降一档、`> high_ms` 升一档、带内/缺失/非有限保持；梯级 `[60,70,80,90,100,108]` km/h，`action` 索引与训练程序 `speed_limits` 默认顺序一致。参数只允许 `low_ms < high_ms`，初值为预热 108。
- 每窗日志沿用训练程序 schema，额外 `policy.json`/`config.json`/`summary.json`；`--compare-log` 逐窗比较（忽略墙钟字段，浮点按 9 位小数），`--replay-log` 从日志 observation 重放策略并逐窗核对动作。固定 108 使用同一 trainer Env 复现旧基线；反馈规则工程验收不要求优于固定基线。

**代价与边界**：`policy_runner.py` 依赖训练程序 `env` 目录与 numpy（不随仓库分发），只在完整环境可跑；策略只读 BSM 观测，不直接读交通真值；反馈规则是单阈值滞回基线，不是学习策略，结果只作工程验证；`--compare-log` 的 1e-9 浮点容差是因 Python/numpy 版本导致的求和差（实测 ~1e-13），不能据此宣称逐字节相同；墙钟字段始终排除。

**证伪面**：① `mergeMeanSpeedMs` 恰等于 `low`/`high` 必须保持（不是降/升）；② 梯级边界 60/108 不得越界；③ 缺失/NaN 观测不得切换动作；④ 日志被篡改一个动作时回放必须 `ok=false`；⑤ 固定 108 的退出数/奖励与旧基线不一致（超出浮点容差）不得判通过。

<a id="adr-29"></a>

### ADR-29：完整旅行成本、守恒与跨场景配对统计（T-979，批次 222）

**背景**：T-978 的逐窗日志含出口/奖励/交通观测但缺少逐车停留、入口等待、主线/匝道与守恒账本；既有分析器缺配对时会回退均值，零出口也可能被当作有效旅行时间。

**选择**：新增 `examples/trip_observe.rs` 输出逐车 `trips.jsonl`（entry/exit tick、origin 主线/匝道、completed/unfinished）、`windows.jsonl`（30 s 出口/路段 4 通行时间、车辆秒、入口等待车辆秒、队列均值/p95/最大）与 `observer.json` 控制期汇聚。`benchmarks/vsl/trip_runner.py` 从固定策略或 T-978 策略日志生成新目录；`trip_analysis.py` 统一统计期 `(preheat_s, max_s]`，核对 `present_start + new_entries = exits + present_end` 及账本/窗口 vehicle-seconds；比较按 `(scenario_id, repeat)` 配对，重复键/无效/缺配对/零出口样本逐项排除，用配对差值给出 n 与配对 t 95% 区间（n=1 无区间）。

**代价与边界**：入口等待只有总量（`deferred_total` 车辆秒）不能逐车归属；主线/匝道按首次出现的边 5 或 (2,3) 判匝道，其余主线；`max_s` 截尾使未完成为删失，不宣称完整行程；队列 p95 为控制期逐步最近秩；配对区间仅反映已匹配重复/场景的差值波动。**实现补充（T-1001 / TD-280）**：同一确定性输入（场景/策略/种子/统计期/路网与可执行文件指纹）只按最低 repeat 号保留一个样本，其余列入 `deterministic_duplicates`，不增加独立样本量。**实现补充（T-1002 / TD-281）**：配对前要求两侧 `(preheat_s, max_s]` 统计期一致，不一致记入 `period_mismatches`/`unpaired`（`period_mismatch`）且不配对。**证伪面**：预热门槛计入或截尾未完当完成、零出口伪造均值、缺配对回退均值、重复运行当独立样本均判错。

<a id="adr-30"></a>

### ADR-30：无线通信复刻分阶段与第一切片（T-995～T-998，批次 224，2026-12-24）

**背景**：[已知差异 #7](../research/wireless-gap-2026-12-24.md) 记录 Java 对每个数据包计算传播与接收条件（默认链 LogDistance → Shadowing → Nakagami、灵敏度与 SIR 门限、传播时延），Rust 的 `emit_bsms` 在覆盖圆内直接把 BSM 记为收到且 `receive_time == generation_time`；`Rsu` 不解析 XML 的无线电属性，只改功率时 Rust 收包集合不变。调研给出分阶段方案（M1 接口/时钟 → M2 单 RSU 上下行 → M3 全节点/干扰/退避 → M4 路由/编码 → M5 联合对拍），建议先验证 M1–M2，并保留 Ideal 作默认路径。TD-268（候选）要求分离 OBU/RSU 功率变化并量化无线收包差异对观测与控制的影响。

**前提拆解**：不可变事实：默认路径 G1 逐字节是硬门；`runs/highM_decoded.xml` 同时含 6 处 `<obu txPower=23.0 ...>` 与 1 处 `<rsu txPower=23.0 ...>`；Java 侧功率试点同时改了两端，不能归因于 OBU 功率；Java 的 `Signal` 载频实参为 2.4e9 Hz（`PhyLayer.java:144`），路径损耗 d0=1、n=3.0、阴影 σ=4、Nakagami m=2；MAC 退避与重叠干扰属 M3（`MacLayer`/`Channel`），不在 M2 单 RSU 链路内。习得惯例：零新增依赖；环境开关按 `LS_*` 并登记；默认行为改动才需开关义务（新能力默认不进入即零影响）。

**可选方案**：① 直接复刻完整无线协议栈（45–90 人日；本批不可验收，且默认路径风险大）；② 只做「统计丢包/时延」模型（简单，但无法与 Java 功率实验按距离分箱对拍，因为传播模型缺失）；③ **分阶段、默认 Ideal、先落地单 RSU 上行 PHY 收包判决 + 独立随机流/事件时钟**（本 ADR 选择）。M2b 下行 VSL 接收与 Java×Rust 功率分离对拍分别立 T-997/T-998。

**最终选择**：③。新增环境开关两个并已登记 `CODE_WIKI.md` §6：
- `LS_WIRELESS_MODE=ideal|phy`（默认 `ideal`；未知值回落 `ideal`，探针打印生效模式；不声明未实现的 `statistical`/`full` 名称）；
- `LS_WIRELESS_SEED`（十进制或 `0x` 十六进制；默认 `DEFAULT_WIRELESS_SEED`，与 `LS_SEED`/`OBSTACLE_RNG_SEED` 不同；只驱动无线信道随机流）。
- `src/network.rs` 新增 `RadioConfig`（`tx_power_dbm`/`sensitivity_dbm`/`min_sir_db`/`noise_floor_dbm`/`phy_rate_bps`/`interference_distance_m`，默认取 JAR `config.properties` 值 25.0/-92.0/10.0/-100.0/6e6/200.0），`VehicleType.obu_radio` 由 `<obu>` 属性填充、`Rsu.radio` 由 `<rsu>` 属性填充；缺省/坏值回落默认（沿用 `attr_*` 纪律，不 panic）。
- 新模块 `src/sim/wireless.rs`：`WirelessControl` 持有模式、独立 RNG、待到达事件表与阴影缓存；`emit_bsms` 按模式分派（Ideal 原路径不动；PHY 遍历在网且有 OBU 的车辆，生成 BSM 快照，经传播/收包判决把到达事件入表）；每个交通步末尾把事件时钟推进到 `current_time + dt`（严格 `<`，同 `CommClock.runUntil`），按 `(receive_time, 提交序)` 交付给 `VslControl` 的 BSM 缓存（到达序分配 `sequence`、容量淘汰同口径）。
- PHY 公式与 §源码事实同式：`PL(d0)=20log10(d0)+20log10(f)−147.55`（f=2.4e9、d0=1、n=3）、`rx=tx−PL+Shadow(σ=4)+Nakagami(2,1)`；`rx < sensitivity` 丢弃；`SIR = rx − (noiseFloor_mW + Doppler噪声_mW) ≥ minSIR`（无其它发射商）；Doppler `2log10(1+0.02·2·f·|v_radial|/c)` 上限 `noiseFloor_mW×100`；`receive_time = generation_time + d/299792458 + 1872/phyRate`。
- **M2a 明确不含** MAC DIFS/退避、其它节点重叠干扰、路由/OLSR、V2X 消息编码与下行 VSL；`receive_time` 不与 Java 逐值相同，对拍只能比分布/分箱（T-998 预注册）。默认 Ideal 路径与原实现逐字节等价（gate `g1`）。

**代价与边界**：`wireless` 模块只在 PHY 模式被消费；`emit_bsms` 多一次模式分支（Ideal 分支体内连模式判定都只在函数入口做一次）；Ideal 的 VSL apply/clear 仍用区/时钟近似，PHY 改为逐车 `phy_vsl`（T-997，见下）；阴影缓存按发送车 id 存（单 RSU 上下行的 Java `NodePair` 无序对特化）；无线随机流与 Java `ThreadLocalRandom` 不可逐值对齐（Java 随机源本就不可控）。**求值时刻偏离（已登记）**：Java 在 `receiveStartTime` 求 `rxPower`/阴影、在 `onRxEnd` 用活态速度求 Doppler 噪声；本实现统一在生成时刻用 BSM 快照求值（避免事件引用可变车辆状态），时延 ≤0.31 ms、单步位移 ≤3 m ⇒ 偏差远小于 σ=4 dB 阴影与 Nakagami 起伏，对拍只按分箱/分布比较。**坏值回落**：XML `phyRate` 非正或非有限一律回落 6e6（否则发送时延 +∞/负值会让到达事件永不交付或时间倒流；`arrive` 非有限的直接提交也被丢弃）。**RSU 存活**：步末交付前检查 `net.rsu.enabled`，停用时到达事件出队即丢弃（同 Java `receiver::isAlive`）；发送车退出不撤在途事件。

**M2b 追加（T-997，批次 226，2026-12-24）**：
- 下行 VSL 复用 M2a 同一传播/判决链：`submit_downlink_vsl` 发送方 = RSU `RadioConfig`、接收方 = OBU `RadioConfig`；帧长按 Java `AppDataPayload(String,..)`（`msg 字节 + 54`）再加 `MacLayer.estimateSize`（`+20`）得 `vsl_frame_bits`；消息文本 `VSL_UPSTREAM:<limit>:800.0:1750.0`（OBU 只解析 limit，后两段只影响帧长）。到达 = 生成 + `d/c` + 帧长/RSU.phyRate；生成时刻快照求值的偏离同 M2a。
- 时序：沿用本实现的整秒广播相位（1 Hz；与 Ideal 的 `rsu_has_broadcast` / `last_broadcast_time` 同一格点；Java RSU 激活后从 `startTime` 起每 1 s 广播，首拍相位 0.1 s 的差异属已知近似）；每步先做 10 Hz 清出（`checkAndClearExpiredVsl`），整秒再广播/记账；`flush_wireless` 步末按 `(arrive, 提交序)` 交付，下行事件携带广播时的 limit。
- OBU 语义（`handleTextCommand`）：到达时在控制区 ⇒ `currentVslLimit` 为空或值不同才 apply（写共享 `VehicleType.maxSpeed = limit/3.6`）并置 `activeVslSource = RSU`；同值不重写共享表。区外且当前来源为本 RSU ⇒ clear（恢复车型 `type_base_max_speed`）；10 Hz 离区同样 clear。**已知后果（Java 原版如此，非本实现缺口）**：同车型一辆车离区 clear 恢复共享上限后，另一辆仍持有 `currentVslLimit` 但同值广播不重写共享表 ⇒ 其 VSL 实际失效直到限速值变化（`OBUAppLayer.java:54-60` 的 value-gate + `LiikeSimVslSpeedLimitApplier.clear` 的无条件恢复）；测试 `phy_vsl_clear_keeps_other_vehicle_state_but_restores_shared_cap` 锁定。单 RSU 下 `active_vsl_source` 在存在状态时恒 true（字段对齐 Java；多 RSU 未建模）。`VslControl.phy_vsl` 与 Ideal `vsl_latched` 分开；`vsl_vehicle_state.latched` 在 PHY 报告 `currentVslLimit.is_some()`。车辆退出：丢弃逐车状态与在途接收事件，共享车型上限按原版 `deactivate` 不主动 clear；`reset()` 重建全部归零。停用 RSU 不广播/不记账；已调度下行事件不因 RSU 停用撤回（同 Java 只检查 receiver 的 `isAlive`）。
- 明确不含：MAC DIFS/退避/竞争（M3）、多 RSU/其它下行发送者、路由/OLSR/编码（M4）；不逐包对齐 Java `receiveTime`。默认 Ideal 仍逐字节不变（G1 兜底）。

**证伪面**：① 默认模式或 `LS_WIRELESS_MODE` 未知值若改变 G1 轨迹/字节数 ⇒ 判错；② 只改 OBU `txPower` 或只改 RSU `sensitivityr` 不改变 PHY 接收集合 ⇒ 判错；③ `receive_time − generation_time` 与 `d/c + 1872/phyRate` 不符、到达序未按 `(receive_time, 提交序)`、发送车退出误撤在途事件 ⇒ 判错；④ 改 `LS_WIRELESS_SEED` 影响车流轨迹、或改 `LS_SEED` 影响无线抽样序列 ⇒ 判错；⑤ 灵敏度/SIR 边界（等于门限）误判：`rx == sensitivity` 必须**接收**（`<` 才丢）、`SIR == minSIR` 必须接收（`>=`）；⑥ M2b 下行：只改 RSU `txPower` 不改变区内接收/应用集合、或只改 OBU `txPower` 反而改变下行 ⇒ 判错；区外广播误 apply、离开区未在 10 Hz 清出、丢包未保持旧值、重进区未重收、车辆退出仍交付在途事件、`vsl_frame_bits`/到达公式不符 ⇒ 判错。

<a id="adr-31"></a>

### ADR-31：M3 无线通信 `phy_mac`——全节点共享信道、MAC 状态机与应用交付（T-1010–T-1014，批次 229，2026-12-25）

**背景**：ADR-30 的 `phy` 只建模单 RSU 上下行传播/判决，无 MAC 退避、其它节点重叠干扰、NAV、握手与应用交付统计；M3 要在**不改默认 Ideal、不改 `phy` 行为/测试**的前提下提供完整全节点无线机制（`phy_mac`），并与 M2 同输入可比。

**最终选择**：新增模式值 `LS_WIRELESS_MODE=phy_mac`（开关数不变；`ideal` 默认、`phy` 保持；`is_phy()` 仍只代表 `phy`）。新模块 `src/sim/wireless_mac.rs` + `wireless_mac/channel.rs`：`WirelessMacControl` 持有模式、独立无线 RNG（`LS_WIRELESS_SEED`，不碰 `Simulator.rng`/M2 RNG）、`BTreeMap<(EventTime, 插入序)>` 事件队列、`BTreeMap` 节点表（OBU 每车 + 启用 RSU）；周期事件 OBU BSM 0.1 s / RSU VSL 1.0 s / 双 MAC tick 0.01 s（`NodeV2X.activate` 两次）；`advance_to` 严格 `<`（`CommClock.runUntil`）、同刻按插入序、alive 守卫（节点注销/新代次丢弃在途事件）、每事件前 `Channel.cleanup`（`end_time < now`）。PHY：全节点广播/单播 `RxStart`、传播链 LogDistance→Shadowing(σ=4)→Nakagami(2,1)、灵敏度 `<` 丢、重叠干扰 SIR `>=` 收（`getOverlappingTransmissionsAtReceiver` 闭区间 + `distance <= interferenceRange` + Doppler）、NAV 仅可达节点（`computeRxPower >= sensitivity`）、物理载波侦听（`noiseFloor_mW` + 干扰距离内活跃传输功率 `<` 门限）。MAC：`MacState` 七态、DIFS=5.8e-5/slot=1.3e-5/SIFS=3.2e-5、CWmin=15/CWmax=1023、RTS 阈值 1500 bit（严格 `>`）、重试上限 DATA=4/RTS=7（源码 `tick` 恒传 `needRtsCts=false` ⇒ 实际恒 DATA 4）、RTS/CTS/ACK 160 bit、广播 DATA 发送开始出队、单播 ACK/CTS 超时重传。应用：`MacFrame.payload`（`Bsm`/`Vsl`）、网络层 `(src, seq)` 去重（`seen_packets`）、RSU BSM 到达序入缓存（`deliver_bsm`）、OBU VSL `deliver_vsl_message`（与 M2 `deliver_vsl_downlink` 同体）、OBU 10 Hz `checkAndClearExpiredVsl`（离网只丢逐车状态不恢复共享上限）、RSU 1 Hz 目标+区门控入队与入队时刻记账；`AppAction` outbox 在 `Simulator::advance_wireless_mac_events` 步末按入队序排空；公开只读 `PhyMacStats` + `Simulator::phy_mac_stats()`（非 `phy_mac` 返回 `None`）。

**源码事实保留（不修补、测试锁定）**：① `PhyLayer` 6 参构造未赋值 `energyDetectionThreshold_dBm` ⇒ **0.0 dBm**（非 `config.properties` 的 -85）；② 每节点双 MAC tick 流（同拍偏移随机）；③ `MacLayer.responseFrameSizeBits=112`、ACK/CTS 896 bit；④ `MacFrame.setDuration` 固定 6e6 bps：DATA=`size/6e6+SIFS+896/6e6`、RTS=`2*160/6e6+3*SIFS+2*896/6e6`（`MacFrame.java:41`）、CTS=`2*160/6e6+2*SIFS+896/6e6`、ACK=0；⑤ `tick` 恒传 `needRtsCts=false` ⇒ RTS 重试也按 DATA 上限 4；⑥ 重试耗尽分支不重置 `macState`；⑦ ACK 帧 sequence 恒 0（`MacLayer.java:110`）⇒ 首帧（seq 0）后单播 ACK 永不匹配、第二帧起重试耗尽；⑧ 干扰列表不排除本节点自身发送（`Channel.getOverlappingTransmissionsAtReceiver` 源码语义；`energyDetectionThreshold_dBm=0.0` 等源码事实保留）。**2026-12-27 复核更正（T-1100）**：原结论「RSU 默认 25 dBm + 行驶 Doppler 封顶 ⇒ 真实步进下 OBU 收 VSL 失效率高（实测 `rx_delivered_obu_vsl=0`）」不成立——该零交付来自从未提交限速目标的无目标探针（目标缺失 ⇒ RSU 不入队广播），且 highM 实际 RSU `txPower=23 dBm`（`25 dBm` 为缺省值）。显式目标与无目标对照见 `benchmarks/wireless/REPORT.md` ④（无目标零广播/零交付，显式目标才产生广播与交付；数字与累计口径以该表为唯一处）。交付 ≠ 生效，源码事实保留但不据此推断下行不可达。以上在代码注释/测试/`benchmarks/wireless/REPORT.md` M3 节具名；M4 单播/路由接入前须评审决策。

**代价与边界**：`phy_mac` 仅在显式模式激活，默认 Ideal 与 `phy` 输出/fixture/测试不变（G1 逐字节 `447232A8…0EAB`）；`phy_mac` 不逐包/逐值对齐 Java（RNG 不可播种、同刻顺序与传播快照口径不同），只做内部三模式与构造场景实测（`wireless_probe` `# stats`）；事件时钟开销使 highM 30 s 墙钟约 176 ms（`phy` ~16 ms）；`MacFrame` 应用载荷只建模 BSM/VSL 语义（VSL 帧长同 `vsl_frame_bits`，不构造 Java 文本串）；不含路由/OLSR/编码（M4）、不含 Java 在线对拍（M5）；M3 未新增 `LS_*`（仍 42），`Cargo.toml/lock` 零 diff。

**证伪面**：① 改 `ideal`/`phy` 任一输出或 G1 字节 ⇒ 判错；② 同种子两次 `phy_mac` 输出/统计不一致，或 `LS_WIRELESS_SEED` 改变车流轨迹 ⇒ 判错；③ 灵敏度/`SIR`/RTS 阈值/NAV 边界错（等于门限误判、`>` 写成 `>=`、NAV 未到期提前发）⇒ 判错；④ `(src,seq)` 去重失效、BSM `receive_time` 不在到达时刻、OBU 离区不清出 ⇒ 判错；⑤ `setDuration` 固定 6e6 / RTS 3 个 SIFS / ACK duration 0 不符 ⇒ 判错；⑥ 非 `phy_mac` 暴露 `PhyMacStats` 或读取改变输出 ⇒ 判错。

<a id="adr-32"></a>

### ADR-32：对齐原版能力与训练吞吐路线图（T-1042，批次 238，2026-12-25）

**背景**：[alignment-roadmap-2026-12-25.md](../research/alignment-roadmap-2026-12-25.md) 汇总对齐原版的差距：验收 6/8（ADR-11 终态）、已知差异 #1–#65、GUI 拓扑/字段/画布缺口、实验模板固定 highM、以及性能瓶颈在客户端（端到端 42.5 s 中约 80% 为 Python/窗口开销；服务端步耗时 0.2–0.29 ms/步）。

**前提拆解**
- 不可变事实：socket 68/68 已实现；默认路径 G1 逐字节；`Cargo.*` 零 diff；训练程序需零改动可接；ADR-11 已拍板维持 6/8；当前端到端 52.5× 的剩余时间主要在客户端。
- 习得惯例：新增偏离按标定项 + `LS_*` 登记；性能与能力改动必须先过 `gate --full`/`proto_smoke`/`corpora`/确定性；研究文档只做规划，实施走 `TO-TICKETS` 显式认领。

**可选方案**：A 先追 8/8 精度；B 先补 GUI 全功能；C 性能/训练吞吐优先、能力矩阵分阶段推进。A 与 ADR-11 冲突且历史证据为负；B 的拓扑交互依赖尚未拍板的开放问题；C 直接对应用户“极大提升训练吞吐”的目标，且不阻断后续 GUI/实验工作。

**最终选择**：C。用户拍板：
1. **ADR-11 维持 6/8 终态**，不重锚带、不换标定哲学、不追 `mean_vehicle_count`/e2e reward。
2. **保持 `Cargo.*` 零 diff**；图片解码/XLS 等需新依赖的能力不进入本轮，若要做先改政策并单独立项。
3. **优先仿真/编辑器/实验核心**；外部 HTTP、SUMO、软件激活、专有信号控制机等按价值取舍，不盲目照搬；不实现清单见路线图 §1。
4. **“极大提升”= 训练吞吐/并行 episode**；固定基准覆盖单步、单回合、N 路并行吞吐、内存、GUI 帧率，先测基线再定目标。
5. 能力矩阵与阶段工单落 `research/alignment-roadmap-2026-12-25.md` 与 `TO-TICKETS.md`：T-1043–T-1054（性能/吞吐 → GUI 拓扑/编辑 → 实验/训练 → 行为对齐 → 工程/发布）；不把 8/8 精度攻关混入本轮。

**理由**：当前服务端已 211–308× 步级加速，继续只压内核收益有限；并行 episode/低开销客户端直接对应训练吞吐目标。ADR-11 维持避免高成本、低置信的精度重开；零依赖政策保护现有门禁与可复现性；核心优先符合项目“可复现 RL 环境 + 交通仿真基座”的定位。

**影响**：正面——性能/吞吐与能力对齐各有明确工单和验收，GUI/实验不再与精度目标互相拖累。代价——背景图片/XLS 等能力继续缺位；拓扑删除策略、节点联动、rd/ramp 重建仍需用户先拍板；并行吞吐受 CPU/内存限制，原生路径会偏离零改动训练程序兼容层（只能并存，不能替换）；性能目标须等 T-1043 基线。

**证伪面**：① 并行 N 路吞吐扩展远低于预期 ⇒ 需提前转 T-1046 原生/低开销路径或重排优先级；② 性能改动破坏 G1/确定性/协议 ⇒ 回退并按正确性护栏优先；③ 已知差异出现用户可见影响 ⇒ T-1053 提前；④ 拓扑开放问题未拍板或零依赖政策阻碍能力 ⇒ 单独立 ADR，不静默改政策；⑤ 若用户未来重开 ADR-11，须新 ADR 取代本节，不把 8/8 混入本路线图。

<a id="adr-33"></a>

### ADR-33：`RsuView` 补 `position`（RSU 精确坐标，`VIEW_SCHEMA_VERSION` 6→7）（2026-12-25，T-1056）

**背景**：GUI RSU 覆盖圆与拾取圆心一直按「所属路段首条车道中心线中点」近似；原版 XML `<rsu location="[x,y]">` 已有精确坐标，`Network.rsu` 也已保存 `x/y`。

**选择**：`RsuView` 新增 `position: Option<[f64;2]>`（非有限/缺失为 `None`），`rsu_view` 从 `rsu.x/y` 填入；`VIEW_SCHEMA_VERSION` 6→7（字段集不兼容变更）。GUI `rsu_anchor_world` 优先用 `position`，缺失/非有限时回退旧近似；G1/协议/仿真内核不变。

**影响**：正面——RSU 覆盖圆/拾取与 XML 精确坐标一致；代价——视图 schema 升版，旧视图消费者按既有约定拒绝；仅 ADR 级变更，无新依赖/开关。

<a id="adr-34"></a>

### ADR-34：先冻结 VSL 策略比较规则，再使用未见场景

**背景与事实**　既有策略在已测输入上未超过恒 108。相邻控制窗共享车辆和历史，确定性重复也不能增加独立样本量。只统计出口车辆会遗漏入口等待和期末积压。训练复验仍暂停。

**选项与决定**　沿用旧测试集调参成本低，但会泄漏评估信息。选择复用 ADR-27 至 ADR-29 的诊断、控制和记账，单独冻结新需求与种子、选参规则、配对成本和四种判定。固定档位与反馈策略是本轮对照惯例，不能据此排除所有动态策略。先在开发输入上回放，正式矩阵另行启动。

**影响**　同一控制期内按在网与待入车秒之和比较，已离网车辆贡献包含在在网积分中。额外成本是维护独立场景清单。开发回放只能证明执行路径可用，不能推断正式收益。

<a id="adr-35"></a>

### ADR-35：`ramp_merging` 第二路网跨引擎验证先冻结观测口径与判定规则（2026-12-27，TD-340 设计阶段 / T-1137）

> **状态**　初始设计。运行框架由 [ADR-37](#adr-37) 接管，后续观测时长与样本量分别见 [ADR-38](#adr-38)、[ADR-39](#adr-39)。

**背景**　`ramp_merging` 目前只有 120 s 轨迹可复现记录与 M1–M6 语料对拍，尚无 Java 原版对照、有效观测窗口、出口/RSU 控制区与跨引擎判定规则。交接文档在默认无控 3600 s 诊断中观察到：需求仅在 0–100 s（代码实际入桶 1–101 s），69 辆车末次轨迹在 114 s；照搬 highM 的 180 s 预热与出口 4 会错过全部车辆并选错出口。

**前提拆解（第一性原理）**
- **不可变事实**：canonical `ramp_merging` 为 road1 主线（50 辆）+ road4 匝道（30 辆）→ road2（4 车道，lane4 加速车道）→ road3（出口）；RSU 半径 500 m 只是通信/观测圆；VSL 控制区按源码规则是 road2 全段 + road1/road4 末 100 m；限速写共享 `VehicleType.maxSpeed` 只压自由流分支，且本网仅一种车型。需求有限导致各固定限速臂最终出口数趋于相同，排序不能以总出口数为主指标。
- **重估惯例**：highM 的 180 s 预热、3600 s 时长、出口 4 与 114 个 30 s 窗属于成对实验合同，不可跨拓扑照搬；跨引擎「同种子配对」在 Java 随机源不可控下不成立，只能按引擎内分布比较。
- **本轮假设（AskUserQuestion 未获答复，按推荐项设计；可被后续新 ADR 取代）**：本轮只出设计与预注册，不实现驱动/不运行矩阵、不改默认标定；对照臂 108/90/60 固定限速，需求 100% 主分析 + 75%/125% 辅助；验收采用门禁 + 分类判定，绝对误差只描述；协议采用直接 socket 最小驱动设计。

**可选方案**
1. 照搬 highM `plan_defaults.json`：否证——预热 180 s 与出口 4 使全部车辆落在观测期外，且出口非 road3。
2. 先冻结第二路网 profile、门禁、判定规则与预注册，再另行实现/运行（**选择**）。
3. 直接跑一轮无预注册的 Java/Rust 对照：会引入事后选口径/调参风险，且现有工具硬编码 highM 形状。

**最终选择**　方案 2。冻结：无预热、t=0.1 s 经一步激活 RSU 后起控，观测期 `(0.1, 180.1]` 共 6×30 s 窗，出口 road3；主指标为 road1/2/3/4 的 `timeExitVehicleTravelTimeList` 之和 ÷ road3 出口数，辅助为控制区均速/出口数/守恒/清空；Java 每单元 n=9 独立重复、Rust 3 个交互种子；门禁 G1–G8 与 `invalid/conflict/supported/partial/inconclusive` 穷尽分类。完整规则见 [方案文档](../benchmarks/model_validation/RAMP_CROSS_ENGINE_PLAN.md) 与 [机器预注册](../benchmarks/model_validation/ramp_cross_engine/preregistration.json)。

**理由**　第二路网无 7 项带且不允许重调参数，先冻结口径可避免把观测窗口/出口/指标选成「看起来一致」；有限需求下行程时间/控制区速度比总出口数更有判别力；分类判定把「方向/排序是否一致」与「数值误差多大」分开，绝对误差保持描述性，避免任意精度带反向成为调参目标。

**影响**　正面——第二路网跨引擎验证有可复现、可证伪的统一口径，覆盖窗口/出口/控制区/样本/判定；不触碰默认路径与 highM 契约。代价——新增 profile/驱动与报告需后续票实现与跑矩阵；`supported` 只证明方向/排序一致，不等于数值等价或 7 项带；Java n=9 × 9 单元与 Rust 27 次运行成本需在实现票承担。

**证伪面**　① 实现时发现原版/本实现在 ramp_merging 上 `setRsuSpeedLimit` 无控制区或 60<108 区均速不成立 ⇒ 控制不可观测，判 `invalid` 并修订方案；② 期末未清空或四路段出口时长字段结构不一致 ⇒ 主指标/窗口假设不成立，另起版本延长 T 或换指标，不静默替代；③ 正式结果出现 `conflict`/`inconclusive` ⇒ 如实列为差异，不据此调参；④ 本 ADR 的推荐项假设若与用户意图不符 ⇒ 以新 ADR 取代，不把本轮设计当用户拍板。

<a id="adr-36"></a>

### ADR-36：发行号收敛到根 `VERSION` 单一来源，crate 版本保留内部语义（2026-12-27，TD-337 / T-1138）

**背景**　`TD-337` 指出版本元数据横跨打包脚本 `-Version` 默认值、环境变量、`gui/build.rs` 与 `Cargo.toml` 的 crate 版本；两个打包脚本此前各自硬编码发行号 `0.3.3`，两个 crate 的版本为 `0.1.0`。复核报告 P2-3 认为有辨识风险；`T-1123` 已让 GUI 横幅同时显示 `发行版 / crate / commit`，但发行号仍是脚本内双写、且与 crate 版本的语义关系未冻结。

**前提拆解（第一性原理）**
- **不可变事实**：`Cargo.toml`/`Cargo.lock` 在 ADR-32 下为零 diff 硬门（`tools/gate.py::DEP_BASE_COMMIT` 判据）；两个 crate 独立构建，根 crate 依赖隔离是既有选择；发行号是产品交付版本，crate 版本是 Rust 包元数据，二者目前不同值（0.3.3 / 0.1.0）且被横幅分列展示。
- **重估惯例**：为「版本号看起来一致」去改 `Cargo.toml`/`Cargo.lock` 或迁移 Workspace，会把一个弱发布标注问题升级为构建/锁文件/门禁基线变更；Gopher 语义上两者也未必必须相等。

**可选方案**
1. 统一为 0.3.3：修改两个 `Cargo.toml` 与两个 `Cargo.lock`，同步 `gate.py::DEP_BASE_COMMIT`、ADR-32 政策与所有包脚本默认值——代价是每次发版触碰锁文件与门禁基线，收益仅为显示一致。
2. 迁移为 Cargo Workspace 共享 `workspace.package.version`：可真正单一来源，但改变两 crate 构建/锁文件布局，违背 ADR-32 对根 crate 依赖隔离与零 diff 的既有约束。
3. **保留两个版本命名空间**，发行号以仓库根 `VERSION` 为单一来源（两个打包脚本默认读取、`-Version` 显式覆盖）；crate 版本继续由各 `Cargo.toml` 管（横幅明确标 `crate`）；不改 Cargo 文件——**选择**。

**最终选择**　方案 3。根 [`VERSION`](../VERSION) 冻结当前发行号 `0.3.3`；`scripts/package_dist.ps1` 与 `scripts/package_gui_dist.ps1` 未显式传 `-Version` 时读取它并校验非空/无换行/无路径字符，缺文件或非法值即失败；`src/main.rs` 无参横幅也读同一 `VERSION`（不再写死 `0.2.0`）；GUI 打包仍在编译前注入 `LIIKESIM_RELEASE_VERSION` 并校验 exe 横幅。文档明确 `发行版` 来自 `VERSION`、`crate` 来自 `Cargo.toml`、`commit` 来自编译前 git HEAD。

**理由**　消除了两个打包脚本的发行号双写；保持 Cargo 零 diff、不迁移 Workspace、不把 crate semver 与产品发行号硬绑定；GUI 横幅已分列三个字段，开发者可直接辨识。未来若业务要求统一 crate 版本或 Workspace，按新 ADR 重定 ADR-32 与门禁基线。

**影响**　正面——发版只改 `VERSION`（及发布说明），打包脚本默认一致，`Cargo.*` 仍零 diff；代价——`VERSION` 与 README/发布说明中的版本叙述需在发版时同步，`crate` 版本仍由各 Cargo 清单独立维护（本决策不改变二者数值差异）。

**证伪面**　① 若不传 `-Version` 且缺失/空白 `VERSION`，两个脚本必须失败而不是静默回落到旧硬编码；② 显式传 `-Version 0.0.0` 必须以传入值打包/注入（覆盖生效）；③ 若未来要求 crate 版本与发行号相等或迁移 Workspace，本 ADR 与 ADR-32 须重开，不允许在脚本内再抄一份发行号字面量。

<a id="adr-37"></a>

### ADR-37：V0.4.0 跨路网实验通用化——profile 解耦、直连协议观测与指标分级（2026-12-27，T-1139）

> **状态**　现行跨路网实验框架。承接 [ADR-35](#adr-35) 的观测设计，按场景定义截断规则。

**背景**　用户提出 V0.4.0「跨路网验证与实验通用化」六项计划。审核确认方向正确，但现有 highM 工具链写死 highM 模板/时序/出口/训练客户端；用户指标中队列、入口等待、换道、停车、VSL 内部状态并非全部跨引擎可观测；ADR-35 的「期末空网」门禁与高需求拥堵场景冲突。T-1137 已完成第二路网预注册设计，T-1138 已消费 TD-337；V0.4.0 执行需先冻结通用契约，避免边写边改口径。

**前提拆解（第一性原理）**
- **不可变事实**：highM 的 `benchmarks/vsl/plan_defaults.json`、`cross_engine.py` 与 highM 预注册已冻结，不能为其改口径；`Cargo.*` 零 diff、`src/sim*` 默认路径 G1 逐字节是硬约束；Java 原版随机源不可控，且协议不暴露 `queue_stat`/`deferred_total`/内部换道计数/VSL latch。
- **重估惯例**：不为「统一所有实验工具」重写 highM 工具链；新建 `benchmarks/experiments/` 通用包，复用 `SocketSim` 与服务器启停/端口变体的通用部分，huge高M 旧链保持只读。
- **观测原则**：能用协议共同观测的指标才进入跨引擎判定；其余按采样代理或 Rust-only 诊断分级；采样相位、连接器归属与截断按 ADR-35 的失败教训统一口径。

**最终选择**
1. **配置解耦**：新建 `NetworkProfile` + `ExperimentProfile`（见路线图 `research/v040-cross-network-experiment-roadmap-2026-12-27.md` §2），ramp_merging 从 ADR-35 预注册读取/扩展，不复制数字；highM 不迁移到新 profile。
2. **直接 socket 观测**：`benchmarks/experiments/` 以 Python 标准库 + `tools/orig_socket_traj.py::SocketSim` 直连 Rust/Java；0.1 s 采样，同一驱动与口径；不复用 highM 训练客户端；Java 首启失败重试一次、哨兵检查、端口变体与临时 CWD 按既有约束落实。
3. **指标三分级**：主判定（注入/出口/守恒、平均在网车辆、车时加权平均速度、ADR-35 主指标旅行时间）、采样代理（排队、停车、采样换道、VSL 区影响，只报告不单独裁决）、Rust-only 诊断（`deferred_total`/内部队列/`lc_start_*`/latch，不进入跨引擎差值表）。测试/报告均带类别与公式。
4. **场景与截断规则**：低/临界/高需求由固定公式与 Rust-only 开发预研按预注册规则选出并冻结；正式前由 T-1142 产出 **预注册 v2**（保留 v1 历史），每变体冻结 `max_s` 与 `end_policy`；若允许截断则用未完成车账本，不再套用 `remaining=0` 硬门。不得用正式跨引擎结果反选临界档。
5. **一条命令与验收**：`benchmarks/experiments/cli.py` 提供 `smoke|formal` 模式；formal 需显式触发、拒绝覆盖、可断点续跑，不进入 `gate --full`。阶段退出条件按路线图 §6；正式矩阵（T-1145）需用户明确授权，不改默认标定、不新增 `LS_*`、不改 `Cargo.*`，保持 highM G1 与 `gate --full` 15/15。

**影响**　正面——第二张路网及后续路网有独立配置/统一观测/可复现报告，跨引擎差异可量化且边界诚实；highM 冻结路径零风险。代价——新增 `benchmarks/experiments/` 与 6 张执行票（T-1140–T-1145），需要为 Java 运行时间做并行/续跑预算；部分指标只能降级为代理或 Rust-only。

**证伪面**　① 若某个新网络无法以 profile 表达入口/出口/控制区/时序，必须先扩 schema 再立项，不得在代码里再写死一张网；② 若指标在 Java 无对应协议读面，强制降级并报告，不得以 Rust 内部字段冒充跨引擎；③ 若高需求截断使守恒/指标定义失效，退回预注册修订而不是事后筛选结果；④ 任何默认标定改动或 `Cargo.*` diff 触发新 ADR，不包含在 V0.4.0 执行票内。

<a id="adr-38"></a>

### ADR-38：`ramp_merging` 跨引擎验证预注册 v3——仅延长观测窗至 240.1 s 以解除固定 60 km/h 臂 G4 截断（2026-12-27，T-1146）

> **状态**　冻结版本。v3 结论保留为 `partial`。[ADR-39](#adr-39) 沿用观测时长并调整 Java 重复数。

**背景**　v2 正式矩阵（T-1145，109/109 任务有效）总体 `verdict=invalid`：主需求 `d_critical`（200%，`end_policy=require_empty`）在 `fixed-60` 臂期末未清空（Rust 3 种子各剩 5 辆；Java `r7` 剩 1 辆），G4 失败；按 v2 §5/§6 invalid 优先，方向/排序分支不执行。根因：v2 临界档由 `fixed-108` 参考臂 Rust-only 预研选出（180.1 s 可清空），未覆盖 `fixed-60` 更低限速导致的更长行程与更低通行能力。v2 已冻结不可改，需另立版本才能得到可用结论。

**前提拆解（第一性原理）**
- **不可变事实**：v2 预注册/计划/报告与 `invalid` 结论保持不改写；需求档位、三臂、种子/重复、主指标、G1–G8 与判定规则是 v2 冻结合同；主指标分母为 road3 出口数，期末截断会把最慢车辆删失（Rust 全部种子截断 vs Java 仅部分，产生删失不对称）；Rust/Java 协议与 0.1 s 采样口径不变。
- **重估惯例**：修正 v2 失败不应通过事后放宽门禁（把 `d_critical` 改为 `truncate_with_open_ledger`）或看过 v2 结果后重选需求档位；应保持假设、需求与判定规则不变，只修正观测窗设计缺陷（观测窗不足以让最低限速臂排空）。
- **最小实验证据**：Rust-only 预研（T=240.1 s）显示 `d_critical×fixed-60` 三种子末次出口 tick 1886–1898，9 格默认种子最大末次出口 tick 2009（`d_high×fixed-60`），距 2401 余量 392 ticks（39.2 s）；所有 11 次 valid、账本闭合、`remaining_end=0`。

**最终选择**
1. 新增 `preregistration_v3.json`：**仅**将 timing 由 180.1 s / 1801 ticks / 6×30 s 窗延长为 240.1 s / 2401 ticks / 8×30 s 窗；各需求 `max_s/max_ticks` 同步；`zone_mean_speed_ms` 的 1.0 s 网格随观测期末延到 `11..2401 step 10`（k=1..240）。
2. 需求档位（low=125 / critical=200 / high=225）、派生哈希、三臂、Rust 3 种子 + Java 9 重复 + G7 复跑、主指标公式、G1–G8 门禁结构与判定规则全部沿用 v2；不重选需求、不调参。
3. 先产出 Rust-only 可行性预研 `dev_prestudy_v3.json`（不参与需求选择、不读正式跨引擎/Java 结果）；查看过 v2 正式结果的事实写入 v3 `timing_revision` 与 `RAMP_CROSS_ENGINE_PLAN_V3.md`，v2 报告保持 `invalid`。
4. 代码泛化：`benchmarks/experiments/metrics.py` 的 `zone_mean_speed_ms` 采样网格按 `profile.timing.observation_end_tick` 推导（标签 `11..{obs_end} step 10`），`report.py` 指标公式串同步；CLI 默认 profile 切到 v3（保留 `v2` 别名指向冻结 v2 文件）；`load_profile` 默认保持 v1 不动。
5. v3 独立重跑完整 109 任务并另出 `RAMP_CROSS_ENGINE_REPORT_V3.md`；运行前锚定 v3 哈希、运行后不改 v3。

**影响**　正面——G4 在全部臂可满足且无需截断/删失，需求与判定合同与 v2 连续可对比，v2 作为历史基线保留。代价——完整矩阵需重跑（109 任务），Java 每运行仿真时长约增 33%；`zone_mean_speed_ms` 数值因网格延长而变化（仍只描述、不参与裁决）。

**证伪面**　① 若 240.1 s 下任一格期末未清空或预研不可复现，则 v3 不成立、须回到设计阶段（再延长或改预注册定义）；② 若 v3 正式矩阵出现新的 G4/G5/G7 失败，按 v3 规则判 invalid 并保留证据，不得在本版改口径重报；③ 若 v3 判 `supported`，其边界仍只限三档固定限速与 `D_valid` 需求，不外推数值等价或 7 项轨迹验收带。

<a id="adr-39"></a>

### ADR-39：`ramp_merging` 跨引擎验证预注册 v4——仅将 Java 独立重复数 9→49 以提高 `(108,90)` 检验力（2026-12-28，T-1148）

> **状态**　`ramp_merging` v4 沿用 [ADR-38](#adr-38) 的 240.1 s 观测时长，将 Java 每单元独立重复数从 9 增至 49。

**背景**　v3 正式矩阵（T-1147）109/109 任务有效、G1–G8 全 True，但总体 `verdict=partial`：`d_low` 方向/排序全匹配；`d_critical`、`d_high` 的主指标 `(108,90)` 关系为 `unresolved`——Rust 3 种子同号判 `v1_faster`，而 Java n=9 的 Welch 95% 区间含 0（`d_critical` Δ=−0.903 s CI [−2.01, 0.20]；`d_high` Δ=−0.430 s CI [−1.40, 0.54]）；无 conflict。v3 已冻结不可改，需另立版本。

**前提拆解（第一性原理）**
- **不可变事实**：v3 预注册/计划/报告与 partial 结论不改写；需求档位、三臂、时序 240.1 s、指标、门禁与判定规则是 v3 冻结合同；Java 随机源不可控，只能靠独立重复增加样本量；Rust 3 种子为确定性交互种子样本，不参与 Java 配对。
- **重估惯例**：不通过放宽判定规则（如忽略未分辨对）或调参来追求 `supported`；只提高检验力并保持同一判定公式；`supported` 仍只表示方向/排序一致，不等于数值等价。
- **证据**：基于 v3 Java n=9 组内方差，预测 `(108,90)` 的 `|z(n)|`：n=49 时 `d_low/d_critical/d_high = 7.03/4.04/2.23`（均 > 2.0），n=36 时 `d_high=1.91` 仍临界，n=64 时 `d_high=2.55` 但约 90 分钟；λ 两位小数对齐预研 27/27 运行输出与 v3 逐指标相同且不缩小 Java 方差。

**最终选择**
1. 新增 `preregistration_v4.json`：**仅**将 `runs.java.repeat_labels` 由 `r1..r9` 扩为 `r1..r49`（`n_per_cell` 9→49，`total_planned_runs` 108→468，G2/`failure_rerun_policy` 文本同步），共 469 任务（另含 1 个 G7 复跑）。
2. 其余全部沿用 v3：需求档位与派生哈希、`end_policy`、三臂、Rust 3 种子与 G7 复跑、时序 240.1 s/2401 ticks/8 窗、指标与 zone 网格、G1–G8 结构与判定规则；不重选需求、不调参。
3. 不启用 `LS_DEMAND_LAMBDA_2DP`：预研实测 27/27 运行与 v3 输出逐位相同、不影响 Java 方差；保持 v3 环境策略（不改通信器 env 策略、不改源码）。
4. 披露已查看 v3 结果与基于 v3 方差的 post-hoc 样本量选择（`dev_prestudy_v4.json`、`sampling_revision`、`RAMP_CROSS_ENGINE_PLAN_V4.md`）；v3 报告保持 partial；v4 独立全矩阵重跑并另出 `RAMP_CROSS_ENGINE_REPORT_V4.md`。
5. CLI 默认 profile 切到 `ramp_merging-v4`（保留 `v3`、`v2` 别名指向冻结文件）；`load_profile` 默认仍 v1。

**影响**　正面——在判定规则不变的前提下提高 `(108,90)` 关系可分辨概率；v3 作为历史基线保留。代价——Java 运行量 81→441（约 70 分钟、输出约 1.3 GB）；若真实效应过小仍可能 unresolved，按 v4 规则如实判定，不得事后改口径。

**证伪面**　① 若 n=49 仍出现 `(108,90)` unresolved（尤其 `d_high`），说明效应量/方差比预期更不利，须如实记录为 partial 并停止靠加样本追逐结论，或另立 ADR 评估其他输入对齐/机制假设；② 若 v4 出现 G2/G4/G5/G7 失败，按 v4 规则判 invalid 并保留证据；③ 若 v4 判 `supported`，其边界仍只限三档固定限速与 `D_valid` 需求，不外推数值等价或 7 项轨迹验收带。

