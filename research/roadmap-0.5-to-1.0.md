# LiikeSim-rs 0.5.0–1.0.0 研究与交付路线图

**下一步建议先用 highM 验证拥堵形成期和消散期。** 自由流和持续拥堵已有对照。先查恒 108 km/h 下能否稳定观察到另外两种状态，再用独立样本检验干预效果。

本文记录阶段目标、先后关系和复核条件。起点为 2026-12-29 的 `e7082ea`，承接 [0.4.0 跨路网实验](v040-cross-network-experiment-roadmap-2026-12-27.md)。立项与进度查[工单池](../TO-TICKETS.md)，验收基线查[项目事实 §2](../PROJECT_REFERENCE.md)，发行号查 [VERSION](../VERSION)。路线图本身不授权正式实验、扩展控制权限或恢复训练。

## 从哪里接着做

| 阶段 | 起点已有证据 | 下一次检查要回答的问题 |
|---|---|---|
| 0.5.0 控制研究（已收尾） | [动态响应 v2](../benchmarks/vsl/dynamic_response/v2/REPORT.md)与[持续拥堵对拍](../benchmarks/vsl/congestion/flow120/REPORT.md)确认了特定条件下的响应方向 | 形成和消散时能否测到干预效果？决策时能否识别降低总成本的机会？ |
| 0.6.0 实验平台 | [研究包](../scripts/research_usage.md)可运行和复核归档，GUI 已有编辑、运行与结果分析入口 | 能否从两次实验的指标差异定位到同一时刻、同一路段的交通状态？ |
| 0.7.0 多路网 | [两张主路网](../networks/README.md)均涉及高速合流。[第二路网 v4](../benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V4.md)支持固定限速响应方向和排序一致 | 引入不同交通机理后，哪些结论仍有独立证据？ |
| 1.0.0 稳定交付 | 已有[协议实现](../wiki/socket-api.md)、确定性基线和独立发行包 | 离开开发目录后，使用者能否完成实验并核查结论和限制？ |

[无线 M5](../benchmarks/wireless/REPORT.md) 三项已归档。T-1180 单独评估 `phy_mac` 全回合性能。建议 0.5.0 首轮沿用默认 `ideal`，把无线模式固定下来，避免同时改变信道和交通需求。

## 0.5.0 控制权限与收益边界研究

### 第一阶段 · 分清四种交通状态

| 状态 | [Rust 配对诊断](../benchmarks/vsl/congestion/REPORT.md)与跨引擎证据 | 待核对项 |
|---|---|---|
| 自由流 | 三组基准均满足自由流判据。动态响应 v2 另有低需求时段的降速与恢复对照 | 沿用作响应参照，注明需求和采样口径 |
| 拥堵形成 | 900 秒处三组均未达到形成判据，只能称为峰初 | 在恒 108 对照中核实由畅通转为拥堵的过程 |
| 持续拥堵 | 90% 需求下 [Java 基准不可比](../benchmarks/vsl/congestion/flow/REPORT.md)。经[独立复验](../benchmarks/vsl/congestion/capacity/REPORT.md)选定 120% 后，两端均观察到短时 60 km/h 造成出口损失 | 保留损失方向结论，分开报告两端幅度 |
| 拥堵消散 | 3150 秒处三组均相对缓解，仅一组达到 17 m/s | 分开记录速度回升、恢复畅通和入口积压消退 |

建议按以下顺序补证。

1. 在开发样本上只跑恒 108，参考[既有状态判据](../benchmarks/vsl/congestion/PREREGISTRATION.md)。预先固定形成与消散的判据、观察窗、干预时机、样本量和停止条件。旧实验保留原判定。
2. 用新需求种子和交互种子做 Rust 小矩阵。每组共享恒 108 对照，另两次分别短时降至 90、60 后恢复。核对干预前一致性、到达量与车辆守恒。按对照判定状态，保留未达标样本。
3. 每 30 秒汇总限速目标与广播、实际限速覆盖、控制区和合流区速度、合流通过量、出口流量、排队长度、入口积压、在网车秒及入口等待车秒。区分干预期、恢复期和全期。逐车道比较按[连接器口径](../wiki/data-formats.md)处理，内部共享上限与入口等待单列为 Rust 诊断。
4. 仅对状态稳定且响应有判别力的场景安排 Java 对拍。先核实 Java 基准状态，用独立进程重复估计组间差异，避免与 Rust 种子配对。状态不匹配时报告不可比。

**复核产物**为四状态对照表、预注册和可复算记录。逐状态列出有效样本、速度与流量变化、成本及证据缺口。若原需求曲线无法稳定产生某状态，将缺口带到下一阶段，保留原有判据和失败记录。

### 第二阶段 · 只改变 highM 需求的时间结构

保留路网、[原版 RSU 按车型共享限速](../wiki/vsl.md)和默认标定。参考[现有场景库](../benchmarks/vsl/scenarios/catalog.json)及[突增实验](../benchmarks/vsl/strategy_identification_v1_1/REPORT.md)，记录主线、匝道各自的分段需求和累计计划到达量。改变曲线形状时，尽量让每个入口的总需求与其原曲线一致，单列实际到达与待入量。

| 建议顺序 | 派生场景 | 要检验的问题 |
|---|---|---|
| 1 | 主线与匝道高峰错开 | 两股车流到达合流段的时间差是否改变干预收益？ |
| 2 | 匝道短时脉冲到达 | 提前限速相对脉冲开始时限速能否降低全期成本？ |
| 3 | 临界饱和后需求快速回落 | 干预能否缩短拥堵恢复和入口积压消退时间？ |
| 4 | 多次短周期需求波动 | 动态策略能否在多个周期内稳定胜过固定策略？ |

首轮对照建议采用恒 108、已有反馈规则和预先定时的短时干预。先在 Rust 筛选，冻结候选规则与可用观测，再用未见场景独立配对。报告逐场差值和不确定性，列出无收益、证据不足和数据无效的情形。仅对有判别价值的结果做跨引擎核对。

### 第三阶段 · 有条件地研究扩展权限

若前两阶段仍缺乏稳定收益，先说明现有权限限制了哪一步。按下表逐项考虑，每次只增加一种机制。实施前单独写设计决策并取得明确批准，默认兼容模式保持不变。

| 顺序 | 研究模式 | 相对既有对照要分辨的影响 |
|---|---|---|
| 1 | 逐车 VSL | 车型共享上限的影响 |
| 2 | 分路段差异化限速 | 分区控制能否改变合流段上游到达节奏 |
| 3 | 匝道流量控制 | 直接调节匝道供给后的出口变化与入口等待代价 |
| 4 | VSL 与匝道协同控制 | 联合决策较各单独控制方式的增量收益 |

2026-12-30：逐车 VSL 已按 [ADR-43](../reference/adr.md#adr-43) 完成 Rust `ideal` 确认矩阵（T-1235，4 场景 × 5 新配对种子 × 3 臂），判定 `no_engineering_benefit`（逐车四场 `no_gain`，相对共享的增量四场 `inconclusive`），详见[报告](../benchmarks/vsl/per_vehicle_vsl/REPORT.md)。分路段差异化限速已按 [ADR-50](../reference/adr.md#adr-50)（`setLaneSpeedLimit` 独立 ADR）完成 Rust `ideal` 确认矩阵（T-1236，4 场景 × 5 新配对种子 × 3 臂），判定 `no_engineering_benefit`（分路段四场 `no_gain`；相对共享三场 `segment_better`、`multi_cycle` `inconclusive`，优势来自共享 VSL 成本增加而非分路段优于恒 108），详见[报告](../benchmarks/vsl/segment_vsl/REPORT.md)；只读可行性评估见 [segment-vsl-feasibility-2026-12-30.md](segment-vsl-feasibility-2026-12-30.md)。匝道流量控制已按 [ADR-51](../reference/adr.md#adr-51)（既有 `setLaneOpen` 独立 ADR）完成 Rust `ideal` 确认矩阵（T-1237，4 场景 × 5 新配对种子 × 3 臂），判定 `no_engineering_benefit`（闸门四场 `no_gain`；相对共享三场 `ramp_better`、`rapid_fall` `inconclusive`，优势来自共享 VSL 成本增加而非闸门优于恒 108），详见[报告](../benchmarks/vsl/ramp_control/REPORT.md)；只读可行性评估见 [ramp-control-feasibility-2026-12-30.md](ramp-control-feasibility-2026-12-30.md)。VSL 与匝道协同控制按本表条件仍未启动（第 2/3 项均未显示单独收益）；其余扩展权限机制仍需独立 ADR 与用户批准。

2026-12-30 收尾：0.5.0 控制研究按[收尾结论](control-research-0.5.0-conclusion-2026-12-30.md)关闭——三阶段均未得到可重复的稳定工程收益，已有权限审计 63 组无窄正区域；第三阶段第 4 项 VSL 与匝道协同控制因第 2/3 项均无单独收益、前置条件未满足而**不启动并随 0.5.0 关闭**；T-1058 保持暂停（恢复 6 条条件仅总成本定义满足），TD-356/TD-357 维持候选且前置不成立。未来重启控制研究或协同控制须按该结论的记录约束另立 ADR、由用户批准并重新预注册。

### 恢复强化学习的条件

[正式反馈实验](../benchmarks/vsl/FORMAL_RESULTS.md)、[限幅反馈](../benchmarks/vsl/strategy_pilot/floor90/REPORT.md)和[峰前干预与状态识别](../benchmarks/vsl/strategy_pilot/prepeak/REPORT.md)尚未证明稳定收益。沿用[正式实验统计口径](../benchmarks/vsl/PREREGISTRATION.md)，复核时逐项附证据。

- [ ] 在未见场景上完成独立配对，按场景等权统计。同一场景的窗口和确定性复跑不增加独立样本数。
- [ ] 总成本为控制期在网车秒与入口等待车秒之和，计入期末尚未完成行程的车辆在期内的贡献。
- [ ] 相对恒 108 的平均成本改善率，双侧 95% 置信区间下界严格大于 1%。
- [ ] 每个测试场景相对恒 108 的出口损失均不超过 2%。
- [ ] 控制动作能产生可测的实际交通响应。
- [ ] 仅用决策时已知的状态信息即可识别收益机会，在独立样本上检验触发结果，排除使用未来交通数据的判断。

全部满足后再复核 T-1058 的恢复决定，比较简单规则、传统优化和强化学习。若未满足，报告结论适用的场景、策略和权限范围，平台工作可继续。

## 0.6.0 面向实际使用的实验平台

从打开或编辑路网开始，配置需求与种子、选择策略、建立批量任务、运行或恢复、比较指标、回放关键时段，最后导出可复核报告。

优先核对归档中路网、时间轴、采样间隔、单位和种子能否对应。逐窗记录支持指标比较，逐车回放需要带时间和位置的轨迹。缺少轨迹时明确显示可用的分析范围。

| 优先顺序 | 能力 | 操作验收 |
|---|---|---|
| 1 | 时空分析 | 在速度时空图上找到拥堵起点和传播方向，对照排队演化与入口积压 |
| 2 | 双实验同步回放 | 从图上选择时段，同一路网两种策略按仿真时间并排播放、暂停和跳转。标出缺帧，拒绝错配路网 |
| 3 | 场景管理 | 在图上分别查看和编辑主线、匝道需求曲线，保存后重开，核对分段流量与总量 |
| 4 | 实验管理 | 建立批量任务，查看历史和失败原因，验证暂停续跑和失败后的断点恢复，保留原尝试与已完成结果 |
| 5 | 对比分析与报告 | 多策略、多种子展示逐场配对差值与置信区间，导出输入指纹、指标口径和复核结果 |

## 0.7.0 多路网与复杂交通场景

建议依次验证多入口多出口高速、连续合流与分流、瓶颈车道缩减或临时封闭、单个信号交叉口、多交叉口协调控制。先完成第一类的证据，再决定下一类的范围。

每类路网单独核对加载、车辆守恒、特有交通行为、控制响应和跨引擎差异。参照[跨路网验证报告](../benchmarks/model_validation/REPORT.md)标明样本与适用范围，highM 验收带仅用于 highM。

## 1.0.0 稳定交付检查表

> 2026-12-30 回填：候选代码 `d0803d3` 与对应三个发行包；证据汇总见 [交付验收记录](delivery-acceptance-2026-12-30.md)。未验证项在各条注明。

- [x] 原有 68 条协议保持兼容，协议冒烟与全部语料通过。→ `gate.py --full` `proto_smoke 211/211`、`corpora 7/7`（[验收记录](delivery-acceptance-2026-12-30.md)）；协议面见 [`wiki/socket-api.md`](../wiki/socket-api.md)。
- [x] 默认仿真确定性可复核，按项目基线核验 G1。→ `gate.py --full` 实测 `447232A8E869E9EF03A76674C119223303E93D9254E70B9DE29FD424AB920EAB` / 89,437,420 B，与 [`PROJECT_REFERENCE.md` §2.3](../PROJECT_REFERENCE.md) 一致。
- [x] 每类声明支持的路网都有对应的验证报告。→ [多入口](../benchmarks/model_validation/MULTI_IO_REPORT.md)、[连续合流分流](../benchmarks/model_validation/CONSECUTIVE_MERGE_DIVERGE_REPORT.md)、[瓶颈车道](../benchmarks/model_validation/BOTTLENECK_LANE_REPORT.md)、[单信号](../benchmarks/model_validation/SIGNAL_INTERSECTION_REPORT.md)、[双信号走廊](../benchmarks/model_validation/SIGNAL_CORRIDOR_REPORT.md)、[第二路网 v4](../benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V4.md) 与 [`networks/README.md`](../networks/README.md)；五类合成正式判定见 [`synthetic/matrix/FORMAL_REPORT.md`](../benchmarks/model_validation/synthetic/matrix/FORMAL_REPORT.md) 及单路口 v2–v5 报告。
- [x] GUI 可完成编辑、保存、重开、运行和分析。→ 自动连续验收 `gui/src/experiment/tests.rs::continuous_acceptance_edit_config_run_compare_replay_export`、GUI 469 tests、包内真实窗口冒烟与 `--bench`（[验收记录](delivery-acceptance-2026-12-30.md)）；人工交互式桌面逐项走查已补齐（编辑→配置→运行→暂停/继续→时空分析→对比→回放→导出，见[走查记录](gui-manual-walkthrough-2026-12-30.md)），真实使用发现 T-1239–T-1241 已在批次 349 修复（W3 按口径 (a) 保存预览与面板明示规范 XML 全量重写）。2027-01-01 更正：「已补齐」只覆盖上面这条主链；[第二轮走查](gui-manual-walkthrough-2026-12-31-2.md)〈未覆盖范围〉仍列拖拽控制点、零宽选区、场景管理、运行期控制、图层/标注、分析工作区四个面板，以及 Java 路径与发行包解压。
- [x] 实验搬到其他目录或更换构建后能复核，并区分原程序严格校验与样本离线复算。→ `tests/test_synthetic_matrix.py::test_verify_is_portable_across_archive_and_program_paths`（仅搬移归档/同字节程序换路径/替换构建/缺程序/篡改单元）；研究包 `research check`/`recompute` 实测。
- [x] 发行包可脱离开发工作区运行，按包说明在干净目录验证。→ `D:/tmp` 解压解耦、包外工作目录、清空 `LIIKESIM_*` 的 run/check/recompute、预检缺项与 `--feature` 分支实测（[验收记录](delivery-acceptance-2026-12-30.md)）。
- [x] 兼容模式和研究扩展模式的默认值、启用方式与结果适用范围明确。→ 默认/研究开关见 [`CODE_WIKI.md` §6](../CODE_WIKI.md) 与 [`wiki/switches.md`](../wiki/switches.md)；研究模式默认值与边界见 [`PROJECT_REFERENCE.md` §4](../PROJECT_REFERENCE.md) #64/#65 及 [ADR-43](../reference/adr.md)。
- [x] 已知偏差、未验证能力和外部依赖均有说明。→ 已知偏差 [`PROJECT_REFERENCE.md` §4](../PROJECT_REFERENCE.md) 与 [`reference/known-differences.md`](../reference/known-differences.md)；外部依赖与不随包资产见 [`scripts/research_usage.md`](../scripts/research_usage.md)；各验证报告的适用范围与未验证项随报告注明。

发布不以八项验收全部进带或强化学习取得正收益为条件。后续复核时，把预注册、报告或发布验证记录链接到对应条目，工单状态继续由工单池维护。
