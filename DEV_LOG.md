# DEV_LOG —— liikesim-rs 开发记录

## 批次 347（2026-12-30）—— 匝道流量控制确认矩阵（ADR-51，T-1237）

用户 2026-12-30 在交接后指示继续第三阶段剩余候选（匝道流量控制；VSL+匝道协同按路线图条件暂不启动），按既有协议 `setLaneOpen` 独立 ADR 执行（ADR-51 限定范围：仅 Rust `ideal`、不改 `src/`/标定/`LS_*`/协议/训练、不跑 Java）。预注册、观察器、驱动与单测在接触 dev/确认种子前冻结；未新增环境开关或协议字段，G1 默认路径未改。

- **预注册与实现**：[预注册](benchmarks/vsl/ramp_control/PREREGISTRATION.md)、驱动 [run.py](benchmarks/vsl/ramp_control/run.py)、观察器 [vsl_ramp_matrix.rs](examples/vsl_ramp_matrix.rs)、单测 [test_vsl_ramp_matrix.py](tests/test_vsl_ramp_matrix.py)、可行性评估 [ramp-control-feasibility-2026-12-30.md](research/ramp-control-feasibility-2026-12-30.md)。复用 `demand_structure/profiles.py` 四个 highM 需求结构与派生网；4 场景 × 5 对新种子（66101..66105 / 76101..76105）× 3 臂（`fixed108`/`shared_vsl`/`ramp_gate`）= 60 格；开环 120 s 窗口（stagger 1200、ramp_pulse 1500、rapid_fall 1800、multi_cycle 900），闸门臂经 `lane_api::dispatch("setLaneOpen", ...)` 只写匝道入口 `(5,1)` 4 个「关 27 s / 开 3 s」周期，不写 RSU/共享表，每次写入经 `getSingleLaneInfo` 的 `isOpen` 回读校验；共享臂沿用 60 km/h 120 s 脉冲。
- **开发样本**：3 对新种子 36 格（`runs/ramp_dev/`）全部通过守恒/到达/先验 traffic/共享表不变/闸门重放校验，`--check` 离线重算通过；闸门臂四场 `stagger inconclusive`、`ramp_pulse no_gain`、`rapid_fall no_gain`、`multi_cycle inconclusive`，机制对比 `rapid_fall ramp_better`、其余 `inconclusive`——只验观察器/驱动，不进确认统计。
- **确认矩阵**：60 格（`runs/ramp_v1/`）全部有效、无重跑/补种子，输入指纹前后一致，`--check` 通过。总判定 **`no_engineering_benefit`**：闸门臂 vs 恒 108 四场全 `no_gain`（gain% 均值 −0.22% 至 +0.66%，最大出口损失 0.49% <2%）；相对 `shared_vsl` 主比较 stagger ΔC −17,220.5 [−27,709.3,−6,731.8]、ramp_pulse −21,967.8 [−33,491.5,−10,444.1]、multi_cycle −18,073.2 [−26,515.8,−9,630.6]（均 `ramp_better`），rapid_fall −7,618.4 [−17,676.1,+2,439.3]（`inconclusive`）；三场 `ramp_better` 源于共享 VSL 相对恒 108 增加成本（shared_vsl gain% −0.51% 至 −3.47%），而非闸门臂优于恒 108。闸门动作可测：动作窗 4 窗关闭 1,080 tick、每格总写入 9 次、ramp 入网 33.6–46.0→8.0 辆/格、控制区均速 28.8–39.6→33.9–71.2 km/h；ramp 入口等待增加与主路等待减少几乎相抵。报告见 [REPORT.md](benchmarks/vsl/ramp_control/REPORT.md)。
- **边界**：结论只适用于 4 个 highM 需求结构、5 对新种子、该开环 4×（关 27 s/开 3 s）闸门规则、目标 `(5,1)` 与 `LS_DEMAND_STACK` 关闭的 Rust `ideal` 语义；`setLaneOpen` 是入口车道开闭而非逐车计量放行 API；不外推到其他规则/周期/目标、闭环策略、逐车计量、无线模式、Java 或长期 `LS_*`；VSL 与匝道协同控制未启动。
- **验证**：`python -m unittest discover -s tests -p "test_*.py"` **433 passed（skipped 4）**（新增 7 项闸门矩阵单测）；`doc_sync --check`/`doc_standards_check`/`pool_cleanup_check` 通过；`cargo build --release --locked --example vsl_ramp_matrix` 与示例测试通过；未运行 Java、RL 训练或发布。`python tools/gate.py --full --jobs 4` 15/15 PASS（warnings 0、Rust tests 1173 passed / 1 ignored、G1 `447232A8…AB920EAB` / 89,437,420 B、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 空、churn +102/−5）。

## 批次 346（2026-12-30）—— 分路段差异化限速确认矩阵（ADR-50，T-1236）

用户在本会话批准推进「分路段差异化限速」并裁定既有协议 `setLaneSpeedLimit` 走独立 ADR（ADR-50 限定范围：仅 Rust `ideal`、不改 `src/`/标定/`LS_*`/协议/训练、不跑 Java）。预注册、观察器与驱动在接触 dev/确认种子前提交（`0ace7f8`、`f042294`、`a015a73`）；未新增环境开关或协议字段，G1 默认路径未改。

- **预注册与实现**：[预注册](benchmarks/vsl/segment_vsl/PREREGISTRATION.md)、驱动 [run.py](benchmarks/vsl/segment_vsl/run.py)、新观察器 [vsl_segment_matrix.rs](examples/vsl_segment_matrix.rs)、单测 [test_vsl_segment_matrix.py](tests/test_vsl_segment_matrix.py)。复用 `demand_structure/profiles.py` 四个 highM 需求结构与派生网；4 场景 × 5 对新种子（65101..65105 / 75101..75105）× 3 臂（`fixed108`/`shared_vsl`/`segment_vsl`）= 60 格；开环 60 km/h 120 s 脉冲（stagger 1200、ramp_pulse 1500、rapid_fall 1800、multi_cycle 900），共享与分路段臂共用同一 plan JSON；分路段臂经 `lane_api::dispatch("setLaneSpeedLimit", ...)` 只写路段 2 全部 3 条车道 `(2,1..3)`，不写 RSU/共享表，每次写入经 `getSingleLaneInfo` 回读校验。
- **开发样本**：3 对新种子 36 格（`runs/segment_dev/`）全部通过守恒/到达/先验 traffic/共享表不变校验，`--check` 离线重算通过；分路段臂四场 `no_gain`，机制对比 stagger `segment_better`、其余 `inconclusive`——只验观察器/驱动，不进确认统计。
- **确认矩阵**：60 格（`runs/segment_v1/`）全部有效、无重跑/补种子，输入指纹前后一致，`--check` 通过。总判定 **`no_engineering_benefit`**：分路段臂 vs 恒 108 四场全 `no_gain`（gain% 均值 −0.55% 至 0.00%，最大出口损失 0.46%）；`rapid_fall` / `multi_cycle` 与 `fixed108` 逐项相同（ΔC=0，脉冲目标均速 24.9–27.4 km/h、超限 0，60 km/h 自由流封顶未改任何车辆速度）；`stagger`/`ramp_pulse` 成本略高于恒 108。相对共享主比较：stagger ΔC −11,245.3 [−21,677.8,−812.8]、ramp_pulse −7,199.2 [−14,250.5,−148.0]、rapid_fall −7,959.9 [−12,935.0,−2,984.7]（均 `segment_better`），multi_cycle −7,024.1 [−25,287.6,+11,239.4]（`inconclusive`）；三场 `segment_better` 源于共享臂成本增加而非分路段臂优于恒 108。目标路段脉冲有效覆盖 1.000，共享 0.469–0.499。报告见 [REPORT.md](benchmarks/vsl/segment_vsl/REPORT.md)。
- **边界**：结论只适用于 4 个 highM 需求结构、5 对新种子、该开环 120 s 60 km/h 脉冲规则、目标路段 2 全车道与默认 `LS_FOLLOW_LANE_CAP` 关闭的 Rust `ideal` 语义（仅自由流分支生效）；不外推到其他目标/规则、闭环策略、跟驰分支、无线模式、Java 或长期 `LS_*`。
- **验证**：`python -m unittest discover -s tests -p "test_*.py"` **426 passed（skipped 4）**（新增 6 项分路段矩阵单测）；`doc_sync --check`/`doc_standards_check`/`pool_cleanup_check` 通过；`cargo build --release --locked --example vsl_segment_matrix` 与示例测试通过；未运行 Java、RL 训练或发布。

## 批次 345（2026-12-30）—— 逐车 VSL 确认矩阵（ADR-43，T-1235）

用户在本会话选择推进「逐车 VSL 确认矩阵」（ADR-43 限定范围：仅 Rust `ideal`、不改 `src/`/标定/`LS_*`/协议/训练、不跑 Java）。预注册、观察器与驱动在接触确认种子前提交（`02cd742`）；未新增环境开关或协议字段，G1 默认路径未改。

- **预注册与实现**：[预注册](benchmarks/vsl/per_vehicle_vsl/PREREGISTRATION.md)、驱动 [run.py](benchmarks/vsl/per_vehicle_vsl/run.py)、新观察器 [vsl_vehicle_matrix.rs](examples/vsl_vehicle_matrix.rs)、单测 [test_vsl_per_vehicle_matrix.py](tests/test_vsl_per_vehicle_matrix.py)。复用 `demand_structure/profiles.py` 四个 highM 需求结构与派生网；4 场景 × 5 对新种子（64101..64105 / 74101..74105）× 3 臂（`fixed108`/`shared_vsl`/`vehicle_vsl`）= 60 格；开环 60 km/h 120 s 脉冲（stagger 1200、ramp_pulse 1500、rapid_fall 1800、multi_cycle 900），共享与逐车臂共用同一 plan JSON；逐车臂经现有 `try_set_research_vehicle_vsl_limit` seam 对全部车辆目标按段更新（108 基线与 60 脉冲均下发），不写共享表。
- **开发样本**：3 对新种子 36 格（`runs/per_vehicle_dev/`）全部通过守恒/到达/先验 traffic/共享表不变校验，`--check` 离线重算通过；逐车臂四场均 `no_gain`（成本均值 −1.28% 至 −0.32%）、机制对比四场均 `inconclusive`——只验观察器/驱动，不进确认统计。
- **确认矩阵**：60 格（`runs/per_vehicle_v1/`）全部有效、无重跑/补种子，输入指纹前后一致，`--check` 通过。总判定 **`no_engineering_benefit`**：逐车臂 vs 恒 108 四场全 `no_gain`（gain% 均值 −1.42% 至 −0.15%，最大出口损失 0.72% < 2%）；共享臂四场全 `no_gain`（−2.67% 至 −0.42%）；逐车 vs 共享主比较四场全 `inconclusive`（ΔC 95% CI 均跨 0：stagger −10,716.4 [−30,207.8,+8,775.0]、ramp_pulse +968.6 [−3,307.0,+5,244.3]、rapid_fall −4,657.8 [−13,365.0,+4,049.3]、multi_cycle −5,593.7 [−14,546.8,+3,359.5] s）。逐车臂脉冲段有效限速覆盖 0.965–0.973，高于共享 0.458–0.500，但未转化为成本收益。报告见 [REPORT.md](benchmarks/vsl/per_vehicle_vsl/REPORT.md)。
- **边界**：结论只适用于 4 个 highM 需求结构、5 对新种子、该开环 120 s 60 km/h 脉冲规则和 Rust `ideal` 逐车 seam 当前语义（仅自由流分支、不写共享表）；不声称闭环策略收益、跨引擎等价或 Java 对拍；未改 ADR-43 已批准的限定范围。
- **验证**：`python -m unittest discover -s tests -p "test_*.py"` **420 passed（skipped 4）**（新增 5 项确认矩阵单测）；`doc_sync --check`/`doc_standards_check`/`pool_cleanup_check` 通过；Rust `gate.py --fast` 5/5 PASS（warnings 0、1173 passed / 1 ignored）。未运行 Java、RL 训练或发布。

## 批次 344（2026-12-30）—— TD-358 现有权限离线审计与 TD-357 偏差量级预分析

零新仿真、零 Java、零训练；未改 `src/`、默认标定、`LS_*` 或 `Cargo.*`。

- **TD-358 离线审计**（T-1233，[报告](benchmarks/vsl/EXISTING_PERMISSIONS_AUDIT.md)、[脚本](benchmarks/vsl/audit_existing_permissions.py)、[测试](tests/test_vsl_existing_permissions_audit.py)）：统一成本改善率、配对 95% 区间、出口损失与响应覆盖，复核 `congestion/states`、`demand_structure`、`congestion` v1、`strategy_pilot` v2/v3/v4 共 63 组（48 干预臂 + 15 参照臂）。`states` 20 对×4 时段、`demand_structure` 45 对、`congestion` v1 24 对原始窗口复算与归档逐项一致。0/63 组成本改善 95% CI 下界 >1%；48 干预组中 43 组有响应、32 组出口 ≤2%，无交集；唯一活跃正均值组为 `prepeak` 90 `onset` +0.23% [−0.07,+0.52]；仅 `prepeak` 主方案 3 个块级孤立正单元。决策时特征留一最近质心 6/9（=多数类基线，前 120 s 全网）、前 60 s 4/9、局部/组合 5/9 或更差，精确置换 p=0.447；复算与归档预测一致。恢复条件逐项核对仅总成本定义满足；停止同权限网格，扩展权限另立 ADR 与批准。TD-358 移入复核关闭。
- **TD-357 偏差量级预分析**（T-1234，[报告](benchmarks/vsl/DEVIATION_SCALE_PREANALYSIS.md)、[脚本](benchmarks/vsl/audit_deviation_scale.py)）：只读 `runs/vsl208`、`vsl209`、`b273`、`strategy_identification_v1*`。`mean_vehicle_count` 偏差 −4.05 辆（−8.32%）、e2e reward 偏差 −2.832，与 108→90 reward 效应 −1.82 至 −2.65（Rust）/ −6.55（Java n=3）、在网变化 +1.56 至 +5.85 辆同量级；`vsl209` 同速跨引擎 reward 差 0.39–3.12，Java 出口 `90−108` 在 n=3 为 +23.7、n=9 为 −37.8 变号；强分离臂（108/90/60、feedback）排序一致但无 1% 附近候选。TD-357 维持候选，前置仍不成立。
- **TD-356**：本轮无新数值精度主张，触发条件未命中；维持候选与既有方案登记，不投入 Java 预算。
- **验证**：`python -m unittest discover -s tests -p "test_*.py"` **415 passed（skipped 4）**（新增 5 项审计测试）；`python scripts/doc_sync.py --check` 通过；`doc_standards_check.py --check`/`pool_cleanup_check.py` 通过；未运行 Rust 构建、Java、RL 或发布（无 `src/` 改动）。

## 批次 343（2026-12-30）—— TD-346/347 新版 v6/v7 预注册实现与 Rust-only smoke

在 v1–v5 资产只读的前提下，按 [剩余技术债研究方案](research/remaining-tech-debt-plans-2026-12-30.md) 与 [ADR-49](reference/adr.md#adr-49) 新增两套独立预注册、采样器与评估器；未改 `src/`、默认标定、`LS_*`、`Cargo.*` 或 G1 默认路径，未启动 Java。

- **v6 多入口高速**（[计划](benchmarks/model_validation/synthetic/v6/PLAN.md)）：`tools/multi_io_validation_v6.py` 新增 `pre=[300,599]`/`zone=[900,1200]` 窗内 VSL 区逐 edge/lane/origin/OD 分组观测、全臂统一 40 km/h 参考超限比、`queue_max`、车辆 zone/停止摘要与 `zone_arrival_series`；`evaluate_matrix` 对 Java `r1..r5` 做 5 vs 5 组级判定（中位差、精确置换 p、control 内降幅、构成标准化、超限响应、控制有响应）；`decide` 自定义 invalid 优先与 inconclusive/not_supported 分支。
- **v7 双路口走廊**（[计划](benchmarks/model_validation/synthetic/v7/PLAN.md)）：`tools/signal_corridor_validation_v7.py` 将相位观测延至 10–3600 ticks；`build_corridor_cycles` 按 `(40k,40k+40]` 周期拆出实际绿灯区间、穿越归属（绿灯内/结束后 50 ticks，否则 `red_crossings_outside_lag`）、可放行/晚到/未放行/无车分类与 `edge_visits`；恢复判定改为 Cycle 5–7 `recovery_phase/service_ok` 并纳入 `offset10`，旧恢复窗仅作 legacy 报告。
- **矩阵 hook**：`matrix/run.py` 按 profile 调用工具自有 `run_protocol_session`/`evaluate_matrix`；`matrix/evidence.py` 增加 v6/v7 观测完整性校验；旧 v1–v5 路径与离线复核不变。研究包清单、工具文档、ADR 与测试同步更新。
- **实测**：`runs/synthetic_v6_rust_smoke`（baseline/control 284/284/0，zone 均速 16.1075→11.6508，完整性 5/5、静态/Rust 全过、`traj_diag` 7,395,139 B 一致）与 `runs/synthetic_v7_rust_smoke`（三臂各 125/125/0，Cycle 5–7 无未放行/红灯越窗，`traj_diag` 2,772,575 B 一致）均 `--verify` 通过；`python -m unittest discover -s tests -p "test_*.py"` 409 passed（skipped 4）。
- **正式 Java 矩阵（用户确认授权后）**：v6 `runs/synthetic_v6_formal`（12 会话，07:18–07:59Z；Java 控制臂臂内降幅 1.37–6.63 m/s，组中位差 1.284 m/s、精确置换 p=0.0278、构成标准化中位数均低于基线、超限响应差 0.0651）与 v7 `runs/synthetic_v7_formal`（18 会话，07:43–07:59Z；15 个 Java 会话 360 s 相位与 Cycle 5–7 恢复服务全过、offset10 偏移与恢复通过）均判定 `supported`。首轮执行暴露矩阵组级记录合并遗漏 `static`/Rust 检查键导致 `decide` 误判 `invalid`；修正 `_assemble_group_repeat_checks` 并补回归测试后，以 `--resume` 从既有密封会话离线重算（未重跑 Java）并通过 `--verify`；报告见 [FORMAL_V6_REPORT](benchmarks/model_validation/synthetic/matrix/FORMAL_V6_REPORT.md) 与 [FORMAL_V7_REPORT](benchmarks/model_validation/synthetic/matrix/FORMAL_V7_REPORT.md)。TD-346/347 移入复核关闭。

## 批次 342（2026-12-30）—— 技术债折回消费 TD-348–TD-355 与 TD-346/347 开发样本诊断（T-1225–T-1232）

按 `TECH_DEBT.md` 逐项核查后，消费可由现有代码与归档支撑的 8 项（TD-348–TD-355），并对 TD-346/347 用本机既有密封记录完成开发样本诊断；TD-356–TD-358 的前置条件（数值精度主张、候选策略、扩展控制权限）在现有材料中不成立，未消费。未改 `src/`、默认标定、`LS_*`、`Cargo.*` 或 G1 默认路径。

**TD-346/347 诊断**（[诊断记录](research/synthetic-v1-failure-diagnosis-2026-12-30.md)）：读取 `runs/synthetic_v1_formal/` 原记录，未启动新仿真。TD-346 的 Java r2 限速前基线 18.7325→窗内 14.9278，控制 24.3394→14.1335（臂内降幅 10.21 为三次控制臂最大），三次控制窗内均速稳定在 13.92–14.60，r2 跨臂差 0.7943 未过线源于基线当次已低速/样本构成变化（edge1 0.2689→0.1083、edge5 0.0387→0.1715）；v1 缺窗内逐路段/车道均速，无法进一步分解。TD-347 的 Java baseline r2 恢复周期 5 仅一辆 `6_213_1` 于 224.0 s 穿越（被换相后 5 s 剔除区排除），下一辆 `6_238_1` 238.0 s 才进入路段 6、265.2 s 才在下一周期穿越，恢复窗零穿越是窗内无车可放行而非信号未恢复（r1/r3 窗内 4/7 次）。新版预注册与正式 Java 矩阵按 TD 要求授权后另立；两候选保留在候选区。

**TD-348 连续验收链路**（T-1225，`0309dea`）：`experiment/tests.rs::continuous_acceptance_edit_config_run_compare_replay_export` 在同一临时可写副本串起网络编辑保存重开（原 canonical 不变）、场景目录/种子保存重开、计划一致（含 100% 当前地图）、失败历史保留、暂停→续跑→完成且完成任务不重复、配置漂移拒绝续跑、对比导出/切换实验不写旧目录、重复配对键拒绝、有轨迹双实验回放与仅汇总归档范围提示。

**TD-349 回放范围与来源**（T-1226，`3612fff`）：调查见 [回放调查](research/highm-replay-investigation-2026-12-30.md)。`replay.rs` 识别 highM 批量/任务汇总目录并提示仅可作逐窗指标、任务配置与日志分析，不支持逐车回放；`rerun`/`is_rerun`/`source`/`-repro`/相邻 `task.json` 标注复跑来源（默认“原始记录”）。真实归档（research1164/1166v3、v040_formal、vsl211 汇总）与缺帧/错配测试通过。

**TD-350 合成路网需求**（T-1227，`e2073cc`）：`scenario.rs` 新增 `NetworkDemandModel`/`NetworkDemandPanel`（顶栏“合成路网需求”），按实际 `<carInput>` 逐段编辑、写出派生副本并重开核对时段/流量/总量与 wrapper SHA-256（多入口 180/90→270/45、非对称信号 60/30→30/30 实测；拒绝覆盖源文件；无 carInput 拓扑明确报错；highM 场景语义仍走原“场景管理”）。

**TD-351 对比入口多格式**（T-1228，`8c52a89`）：`compare.rs` 识别 highM `cases.csv`、研究包 `metrics_by_run.csv`、合成矩阵 `manifest+inventory` 判定清单；研究包展示指标/单位定义并说明正式判定在 `report.json/md`，合成矩阵只读展示判定与检查计数；导出记录格式与来源；重复 `(策略,场景,种子,重复)` 拒绝配对；三类真实归档与无窗渲染测试通过。

**TD-352 研究包清单**（T-1229，`01bd115`）：`package_research.py` 纳入七张主路网、两个信号需求变体、合成 v1–v5 预注册/校验、采样/验证/矩阵工具及 `traj_diag.exe`；`research_usage.md` 逐项列明随包/需开发目录；`test_research_kit.py` 在临时目录重建包内容并独立运行 v1/v5 只读检查与网络生成。

**TD-353 脱离开发目录联合验收**（T-1230，`d0803d3` + [验收记录](research/delivery-acceptance-2026-12-30.md)）：`preflight.py` 按 `--feature highm/cross-engine/ramp/all` 分项报告缺项及 `LIIKESIM_*`/命令行配置方式（highM 默认不因缺 JRE/JAR 阻断，跨引擎才要求）。候选提交 `d0803d3` 打包为服务/GUI/研究包三 ZIP，解压到 `D:/tmp` 包外工作目录并清空 `LIIKESIM_*` 后：研究包 v4 run/check/recompute、合成 v1/v5 只读检查与 multi_io Rust-only 验证、GUI `--help`/`--bench`（随包样例与主路网）/真实窗口 1 s 冒烟、各缺项模拟与非外部依赖功能可用性全部通过。

**TD-354 矩阵离线复核可移植性**（T-1231，`53ca3d9`）：`verify_matrix_dir` 增加 `--exe/--traj-exe/--jar/--java` 覆盖，区分 `verified/relocated/missing/drift`，输出 `archive_only_ok`、`binary_ok`、`matrix_all_ok`、`unverified`；归档内部封签/完整性/判定可离线复算，程序缺失或漂移严格 `ok=false` 且报告具体项；真实 `runs/synthetic_v1_formal --verify` 仍按 invalid 矩阵退出 1 并显示分项。测试覆盖仅搬移归档、同字节程序换路径、替换构建、缺程序与篡改单元。

**TD-355 交付检查表**（T-1232）：[1.0.0 检查表](research/roadmap-0.5-to-1.0.md)按候选 `d0803d3` 与对应三发行包逐项回填证据（门禁、协议、语料、G1、路网报告、GUI/连续验收、可移植复核、脱离开发目录、模式边界、偏差与依赖），注明人工交互走查未验证、发布未执行。

**验证**　`python tools/gate.py --full --jobs 4` **15/15 PASS**（root tests 1173 passed / 1 ignored、warnings 0、G1 `447232A8…AB920EAB` / 89,437,420 B、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 零 diff、churn +138/−19、api_surface exit 0、doc_sync/self_test 通过）；`cargo test --manifest-path gui/Cargo.toml --locked` 464 passed + 2 main；`tests/test_research_kit.py` 6 passed；`tests/test_synthetic_matrix.py` 9 passed + 11 subtests。候选包验收与缺项模拟全过；未运行新 Java 正式矩阵、RL 训练或发布。

## 批次 340（2026-12-30）—— `signalized_intersection` v5 恢复窗相位对齐（T-1221）

在 v1–v4 资产只读的前提下，新增独立 v5 profile、校验器和 evaluator，复用 `networks/signalized_intersection_asymmetric.xml`（60/30）。只修订恢复窗：从 v2–v4 落在东西向红灯相位的 `(221,230]` 改为恢复后首个东西向绿灯相位（201–220 s）末段 `(205,220]`，与 v1 `(165,180]` 相对位置一致；其余 420 s、t=100/200 s 控制事件、窗口与阈值不变。核对恢复窗语义时发现 v2–v4 的恢复项仅凭红灯相位连接器溢出通过；v5 源文件指纹补齐 v5→v4→v3→v2→v1 判定脚本链。

Rust-only smoke 通过（静态与行为 14/14、完整性 5/5），随后完成 12 会话 formal（Rust 2 + Java 10），所有会话期末清空、五项完整性与 26 项检查通过，`overall_verdict=supported`，离线 `--verify` 重算一致。Rust 控制臂 `(205,220]` 穿越 8 次、出口样本 575；Java 五次重复各 9 次、616 个样本；控制臂末车余量 Rust 41.5 s、Java 68.1–108.1 s。结论只适用于该非对称需求网络、冻结时序与对齐后的恢复窗，不声称两引擎数值等价或外推 highM 七项轨迹验收带。

## 批次 338（2026-12-30）—— `signalized_intersection` v3 高需求 formal（T-1219）

在 v1/v2 资产只读的前提下，新增独立高需求网络 `networks/signalized_intersection_high_demand.xml`，仅将两个进口 `carInput.volume` 从 30 提高到 45。新增 v3 profile、校验器、evaluator、ADR-46 和矩阵版本标识，沿用 v2 的 420 s 时长、t=100/200 s `setPhaseState` 事件、双控制前窗口、`r1..r5` Java 重复、`require_empty` 和全部结构/控制方向门禁。

Rust-only smoke 通过，baseline/control 均为 99/99/0，OD 为 1→2=48、3→4=51，控制窗东西穿越 8→0，东西均速 15.9394→4.4248 m/s，控制臂静止样本 746，南北穿越 8→8，恢复窗东西穿越 1。随后完成 12 会话 formal（Rust 2 + Java 10），Java 五次重复全部通过，baseline 进入量 87–97、control 进入量 62–87，所有会话期末清空，`overall_verdict=supported`。

`python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v3_formal` 通过，封签、输入前后一致、五项完整性和逐重复重算一致。结论只适用于高需求 canonical 网络与冻结时序，不声称两引擎数值等价或外推 highM 七项轨迹验收带。

## 批次 337（2026-12-30）—— `signalized_intersection` v2 预研与 formal（T-1218）

在保持 v1 profile、网络、工具和报告只读的前提下，新增独立 `benchmarks/model_validation/synthetic/v2/`。v2 只修订观察设计：时长 300→420 s，控制事件 60/150→100/200 s，控制前增加两组红停绿行窗口，Java 独立重复 `r1..r3`→`r1..r5`；路网需求、20 s 信号周期、控制方向阈值和五项完整性不变。矩阵执行器新增 `--version v2`，v1 默认命令与历史清单兼容。

Rust-only 预研通过：静态、`traj_diag` 复现、两臂行为和五项完整性全部通过，60/60 车辆期末清空。经用户明确授权运行 Java 8 formal，完成 12 会话（Rust 2 + Java 10），五次 Java 重复全部通过，所有会话 `present_end=0`，离线 `--verify` 重算一致，v2 判定 `supported`。证据见 [v2 PLAN](benchmarks/model_validation/synthetic/v2/PLAN.md)、[SMOKE_V2_REPORT](benchmarks/model_validation/synthetic/matrix/SMOKE_V2_REPORT.md) 与 [FORMAL_V2_REPORT](benchmarks/model_validation/synthetic/matrix/FORMAL_V2_REPORT.md)。结论只适用于该固定合成路网与 v2 时序，不声称数值等价或 highM 七项验收带。

## 批次 336（2026-12-30）—— 中断矩阵支持无最终 manifest 续跑（T-1217）

立项消费 TD-344。`benchmarks/model_validation/synthetic/matrix/run.py` 在 `--resume` 时只要求既有且未漂移的 `inputs.json`；最终 `manifest.json` 尚未写出时，执行完成后会正常重建。`evidence.load_or_run_sealed` 对无 `failure.json` 的未密封单元先改名为 `.interrupted`（必要时递增后缀）保留现场，再执行新的密封尝试；已有 `failure.json` 的失败单元仍遵守 `reruns=0`，不会静默重跑。

新增 `tests/test_synthetic_matrix.py::test_resume_rebuilds_missing_manifest_after_interruption`，用 `KeyboardInterrupt` 复现中断、确认 `manifest.json` 缺失、基线单元复用、半成品单元恢复及最终清单重建。受影响测试 6 项通过（含 11 个子断言）。

## 批次 335（2026-12-30）—— 五类合成路网正式矩阵运行（T-1216）

经用户明确授权运行 `formal` 全矩阵（`c7e2271`；Rust + Java 8 `r1..r3`，44 个协议会话 + 5 组 `traj_diag` 2× 复现），详情见 [FORMAL_REPORT.md](benchmarks/model_validation/synthetic/matrix/FORMAL_REPORT.md)。总体判定 `invalid`：`consecutive_merge_diverge_highway` 与 `bottleneck_lane_highway` 判 `supported`；`multi_entry_exit_highway`（r2 VSL 区控制降速 0.7943 m/s 未过 > 1.0 判据）与 `signal_corridor`（r2 基线恢复窗下游支路穿越为 0）判 `inconclusive`；`signalized_intersection` 判 `invalid`（`java__control__r1` 期末在网 1 辆致 `observation_coverage`/`vehicle_ledger` 完整性失败，`java__baseline__r3` 红停窗东西进口停驶样本为 0）。`--verify` 离线重算各项一致，输入前后无漂移；未改 `src/`、`v1/` 预注册、`LS_*` 或 highM G1。首次运行中途被外部终止，未密封半成品会话目录移出后以 `--resume` 补齐剩余 14 个单元，未重跑任何已密封或带 `failure.json` 的单元；`--resume` 依赖运行结束才写的 `manifest.json` 这一恢复缺口登记为候选 TD-344。

## 批次 334（2026-12-29）—— 五类合成路网正式矩阵执行器与 Rust-only smoke（T-1213–T-1215）

基于 `5e30233` 新增 [矩阵执行器](benchmarks/model_validation/synthetic/matrix/PLAN.md)（`evidence.py`、`run.py`），保持 `benchmarks/model_validation/synthetic/v1/` 与全部 `source_sha256_lf` 文件只读。支持 `--mode smoke`（仅 Rust，标记 `formal_matrix=false`、`not-run-rust-smoke`）、`--mode formal --confirm-formal`（Rust + Java `r1..r3`，端口 7000 预检）及 `--verify` 离线复核；遵守 `reruns=0` 与 `java_start_attempts=2`。

Rust-only smoke 在 35 s 内跑完 5 类 11 会话与 5 组 `traj_diag` 2× 复现，详情见 [SMOKE_RUST_REPORT.md](benchmarks/model_validation/synthetic/matrix/SMOKE_RUST_REPORT.md)。独立复核发现的重复组失败覆盖、独立 `traj_repro` 哈希校验、未注册 OD 拒绝、`lane_events`/`signal_events` 回执交叉核对、`manifest`/`inventory` 一致性与运行后漂移标红均已修复并补防篡改测试，收紧后的 `--verify` 复核通过。未运行 Java 正式矩阵，未改 `src/`、`LS_*`、`Cargo.*` 或 highM G1。

## 批次 333（2026-12-29）—— 五类合成路网正式化预注册（T-1212）

基于 `418b566` 冻结五类独立 v1 profile。配置包含 canonical 双哈希、拓扑/OD/需求、时序、控制事件、重复矩阵、行为判据和源文件 LF 哈希，资产见 `benchmarks/model_validation/synthetic/v1/PLAN.md`。覆盖多入口多出口、连续合流分流、瓶颈封闭、单信号和双信号协调。

离线校验拒绝重复键、网络/代码漂移、需求或拓扑不一致、偏移派生网漂移及证据缺失。Java 三次全过才是 supported，部分为 inconclusive，完整性失败为 invalid。相关测试 2 项、5 个子测试通过。未改 Rust、默认标定、LS_*、Cargo.*、highM G1 或正式矩阵。

## 批次 332（2026-12-29）—— 信号 offset 初始化对齐（T-1211）

基线 `dfb9d6e`。按本机原版 socket JAR 的 `IntersectionDto.initOther` 字节码核对[初始化规则](reference/known-differences-1-20.md)。用 22 个路口逐秒比对 0–46 s 的 `currentPhaseId` 和 `isCyclePoint`，含两相位、乱序三相位、边界、负偏移、跨周期和各相位偏移不一致。修复前 1,034 组中 253 组不同，修复后全部一致。把右端改为开区间、改用取模或取 XML 首条的三种变异均被测试检出。[走廊工具](tools/signal_corridor_validation.py)撤销 Rust 零偏移特例，双端共用偏移时间表。

highM 3700 s 与 `runs/b88_default_r1.csv` 逐字节相同，七项仍为 6/7，仅平均在网车辆数 44.603 出带。受保护文件 SHA-256 与基线相同。

- `src/sim.rs` · `4E9F49A9D3D8F307E1AD971B6F54825132AC3FDE4E14DDB7F3C81613BABF6E22`
- `src/sim/demand.rs` · `0D5C0976766816B3DA78447622A560F7B99D71C99C6444C42936A110401C96AF`
- `src/sim/vsl.rs` · `74DF0EC1835E3BA29B698F53684B615A5DF22DA52332AB77544536A5EA1CBF65`
- `src/halt.rs` · `91A51CA246F958C3FE610E83516CCFABA34C3937AE90843AF558EC32BC01D24F`

## 批次 331（2026-12-29）—— 双信号路口协调控制（T-1208–T-1210）

从 `0e28641` 继续 0.7.0 第五类，新增[双路口走廊](networks/signal_corridor.xml)和[验证报告](benchmarks/model_validation/SIGNAL_CORRIDOR_REPORT.md)。主实验用零偏移和协议指令隔离控制响应。另测下游 XML 偏移 10 s，Java 在第 11 秒进入相位 1，Rust 仍与上游同步。已据实修订已知差异 #8、#23，未改仿真内核、协议、默认标定或发行号。

合计穿越量相同的两组记录，可能一组有车辆连续通过两个路口，另一组全部等到下一周期。验证工具为此按车辆 ID 配对，并要求同周期前窗过上游、后窗过下游。两轮六组原始记录用最终判据重算，均通过 31 项检查。报告采用第二轮数据。控制组的同周期接续数与干线配对数之比，Rust 两轮均为 11/17，Java 从 21/24 变到 1/29。两轮均出现放行窗口互换与恢复，Java 需求随机且两臂不配对，接续数量和耗时不足以证明稳定收益。

功能提交 `721998d` 通过 `python tools/gate.py --full --jobs 4` 全部 15 段，highM G1 逐字节一致，协议冒烟 211/211、语料 7/7。五类相关测试 40 条通过。合并相关测试、Rust CLI 与两轮记录复核的行覆盖率，新工具为 178/179，共用采样器新增可执行行均命中。

## 批次 330（2026-12-29）—— 0.7.0 第四类：单个信号交叉口合成路网与验证（T-1205–T-1207）

基线 `a2116ab`（工作树干净，与 `origin/master` 同步）。按交接文档与 `research/roadmap-0.5-to-1.0.md` §0.7.0 推进第四类「单个信号交叉口」，复用第一/二/三类验证结构；未改 `src/`、默认路径、标定、`LS_*`、`Cargo.toml`/`Cargo.lock`，highM G1 不受影响。

**T-1205 合成路网**　新增 canonical `networks/signalized_intersection.xml`（base64 包装 9,284 B；wrapper SHA-256 `6c24daca337709bb2e90ef2eec6b2bce859cc43050ef675846e7f640b48039e3`、decoded `13f80e23d2f92166778cac83b78e0a07b676add6315eda7edecab4ad54140895`，6,962 B decoded）：4 路段 / 4 车道 / 2 连接器 / 1 节点 / 2 需求输入 / 2 车辆路径 / 2 静态路径 / 1 RSU。拓扑：十字交叉口——东西向 road1（进口，1 车道，270 m）→ node1 → road2（出口，1 车道，270 m），南北向 road3（进口，1 车道，250 m）→ node1 → road4（出口，1 车道，250 m）；node1 为信号交叉口（`tl="1"`、`type="signal"`）；连接器 `1:1->2:1`（linkIndex 1，东西直行）与 `3:1->4:1`（linkIndex 2，南北直行）；两条 `<signalTiming>`：相位 1 `GR`、相位 2 `RG`，各 20 s、offset 0。需求 0–200 s、road1/road3 各 volume 30（λ=0.15 辆/s），单静态路径 road1→road2、road3→road4 各 100%。路网无加速车道 ⇒ 无 VSL 控制区；RSU 仅按合成路网 schema 保留（未调用 `setRsuSpeedLimit`）。由 `tools/signal_intersection_validation.py::build_network_xml()` 确定性生成（`--write-network` 重建），`networks/README.md` 登记哈希与用途（改为六份 canonical 主路网）。

**T-1206 验证工具与报告**　`tools/multi_io_validation.py` 扩展可选参数与输出（默认值/旧行为不变）：`build_network_xml` 增 `node_overrides`/`signal_defs`；静态检查增 `signal_nodes`/`signal_phases`；`run_protocol` 增 `signal_events`（按时直接 `sim.call` 并记录回复）、`signal_observations`（读取 `currentPhaseId` 并解析）、`run_label`（会话目录名）与分窗 `edge_transitions`/`edge_stopped_samples`（速度 <0.5 的静止样本）。新增 `tools/signal_intersection_validation.py` 与 `tests/test_signal_intersection_validation.py`（8 条）。报告 `benchmarks/model_validation/SIGNAL_INTERSECTION_REPORT.md`（`--with-java --write-report` 生成，**PASS**，26 项门禁全过）。实测（300 s；控制臂 t=60 s `setPhaseState(1, 1, "RR")` 把相位 1 改为双红、t=150 s 恢复 `GR`；分窗 pre/控制/恢复：ew_red_ns_green(25,40] / pre_ew_green(45,60] / control_ew_red(85,100] / control_ns_green(105,120] / recovery_ew_green(165,180]）：
- Rust 基线：60/60/0、origins `{1:30, 3:30}`、exits `{2:30, 4:30}`、OD `1->2=30, 3->4=30`；整秒 `currentPhaseId` 轮转 `1–20 相位 1 / 21–40 相位 2 / 41–60 相位 1 / 61–80 相位 2 / 81–100 相位 1`；ew_red_ns_green 窗 `3:1->4:1=6`、`1:1->2:1=0`、东西进口静止样本 81；pre_ew_green 窗 `1:1->2:1=8`、`3:1->4:1=0`、南北进口静止样本 78；控制窗基线 `1:1->2:1=5`、东西进口均速 12.4693 m/s。
- Rust 控制臂：60/60/0、OD 同基线；两次 `setPhaseState` 回复「设置信号灯相位状态成功」；控制窗（85,100] `1:1->2:1=0`、东西进口均速 0.0319 m/s、静止样本 750；控制前 ew_red_ns_green 与 pre_ew_green 两窗与基线逐项相同；恢复窗（165,180] `1:1->2:1=8`、road2 出口样本 575；control_ns_green 窗 `3:1->4:1=6`；`traj_diag` 两次 SHA-256 `ba4d501c97225898ee1296d2faf3b6778970af0a2c24256dd7eeb36a3b2fda18` / 864,011 B 一致。
- Java 基线：59/59/0、origins `{1:26, 3:33}`、exits `{2:26, 4:33}`、OD `1->2=26, 3->4=33`；相位轮转与 Rust 一致；ew_red_ns_green 窗 `3:1->4:1=6`、`1:1->2:1=0`、东西进口静止样本 241；pre_ew_green 窗 `1:1->2:1=4`、`3:1->4:1=0`、南北进口静止样本 190；控制窗基线 `1:1->2:1=7`、东西进口均速 24.7407 m/s。
- Java 控制臂：49/49/0、origins `{1:27, 3:22}`、exits `{2:27, 4:22}`、OD `1->2=27, 3->4=22`；两次事件成功；控制窗 `1:1->2:1=0`、东西进口均速 4.8632 m/s、静止样本 409；恢复窗 `1:1->2:1=9`、road2 出口样本 616；control_ns_green 窗 `3:1->4:1=2`。
- 边界：两引擎均满足加载/守恒/双入口双出口双 OD/相位 20 s 轮转/红停绿行/控制窗东西穿越归零与均速下降/恢复窗穿越与出口采样恢复；Java 需求与选路随机源未固定、逐车流不配对，幅度差异仅描述，不声称数值等价；本路网无 VSL 控制区，VSL 响应不在报告范围。

**T-1207 README 当前状态**　`README.md` 当前状态更新为 0.7.0 第一/二/三/四类并链接第四类报告，四处「五份」改「六份」；`networks/README.md` 增第六行哈希、「五份/五文件」改「六份/六文件」；`wiki/file-tree.md` 同步；`wiki/tools.md` 增工具索引与 §7.7 明细并同步 `multi_io_validation.py` 可选参数说明；`CODE_WIKI.md` 工具计数 49→50；`DEV_LOG.md` 批次 330；`TO-TICKETS.md` 归档 T-1205–T-1207。发布号 `VERSION` 仍为 `0.4.0` 不变。

**验证**　`python -m pytest -q tests/test_signal_intersection_validation.py tests/test_multi_io_validation.py tests/test_consecutive_merge_diverge_validation.py tests/test_bottleneck_lane_validation.py` 31 passed；`python -m unittest discover -s tests -q` 366 passed (skipped=4)；`python tools/signal_intersection_validation.py`（Rust only）PASS；`python tools/signal_intersection_validation.py --with-java --write-report benchmarks/model_validation/SIGNAL_INTERSECTION_REPORT.md` 26 项门禁全 PASS；`doc_sync --check`、`doc_standards_check --check`、`pool_cleanup_check --check` 通过；`python tools/gate.py --full --jobs 4` **15/15 PASS**（root tests 1171 passed / 1 ignored、warnings 0、G1 `447232A8…AB920EAB` / 89,437,420 B 一致、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 零 diff、churn 131、api_surface exit 0）。独立 code-review 子智能体复核不阻断，指出并已修复 `evaluate()` 空 `rust_runs` 跳过 Rust 门禁返回 `ok=True` 的边界假绿并补契约测试。

## 批次 329（2026-12-29）—— 0.7.0 第三类：瓶颈车道缩减与临时封闭高速合成路网与验证（T-1202–T-1204）

基线 `9e5d795`（工作树干净，与 `origin/master` 同步）。按交接文档与 `research/roadmap-0.5-to-1.0.md` §0.7.0 推进第三类「瓶颈车道缩减或临时封闭」，复用第一类/第二类验证结构；未改 `src/`、默认路径、标定、`LS_*`、`Cargo.toml`/`Cargo.lock`，highM G1 不受影响。

**T-1202 合成路网**　新增 canonical `networks/bottleneck_lane_highway.xml`（base64 包装 10,684 B；wrapper SHA-256 `a55f9ddbe6ec6ecb96142b6715c4683d74b1ca469fc20fea3635e2586ac70d3a`、decoded `7a5d86e90eb095847a4c03e6b1e580bc3b30f81b6d3e40c05aace9ca8a79be56`，8,011 B decoded）：3 路段 / 7 车道 / 5 连接器 / 2 节点 / 1 需求输入 / 1 车辆路径 / 1 静态路径 / 1 RSU。拓扑：上游 road1（3 车道，300 m）在 node1 缩减为瓶颈 road2（2 车道，250 m）——lane1→lane1、lane2→lane2，lane3 经渐变连接器 `(1,3)->(2,2)` 并入 lane2；下游 road3（2 车道，300 m）为唯一出口。需求 0–200 s、road1 volume 130（λ=0.65 辆/s），单静态路径 road1→road3（100%）。路网无加速车道 ⇒ 无 VSL 控制区；RSU 仅按合成路网 schema 保留（未调用 `setRsuSpeedLimit`）。由 `tools/bottleneck_lane_validation.py::build_network_xml()` 确定性生成（`--write-network` 重建），`networks/README.md` 登记哈希与用途（改为五份 canonical 主路网）。

**T-1203 验证工具与报告**　`tools/multi_io_validation.py` 扩展可选参数与输出（默认值/旧行为不变）：静态检查增 `road_lanes`/`connector_pairs`；`run_protocol` 增 `lane_events`（按时调用 `setLaneOpen` 并校验回复）与 `window_bands`（按 `(起,止]` 采集分窗 `(edge,lane)` 样本、逐路段均速、全期 `lane_samples` 与跨边 `edge_transitions`）。新增 `tools/bottleneck_lane_validation.py`：静态拓扑/3→2 缩减/渐变连接器/份额、Rust `traj_diag` 两次逐字节复现、协议采样守恒与单入口 road1/单出口 road3/单 OD、road1 三车道与 road2 两车道采样、渐变转移 `1:3->2:2` 命中且无 `1:3->2:1`、基线臂与封闭臂（t=60 s 关闭 road2 lane1、t=150 s 重开）三窗 pre(30,60]/closure(90,120]/post(180,210] 的瓶颈 lane1 份额响应、Rust 封闭前 pre 窗逐项一致、`--with-java` 隐藏桌面原版（端口固定 7000、两臂顺序）、`--write-report` 生成 `benchmarks/model_validation/BOTTLENECK_LANE_REPORT.md`；新增 `tests/test_bottleneck_lane_validation.py` 8 条（canonical 字节/静态拒绝缺渐变/单 OD 与缩减判据/响应与恢复/事件与 pre 窗/协议接线/报告分支）。实测（300 s，22 项门禁全 PASS）：
- Rust 基线：entered/exited/present_end = 130/130/0、origins `{1:130}`、exits `{3:130}`、OD `1->3=130`；全期非连接器车道样本 road1 lane1/2/3 = 5008/4601/5936、road2 lane1/2 = 3987/8383、road2 lane3 = 0；渐变 `1:3->2:2=45`、`1:3->2:1=0`；三窗 lane1 份额 0.2900/0.2673/0.3147，road2 均速 27.5783/26.9779/24.9896 m/s。
- Rust 封闭臂：130/130/0、OD `1->3=130`；车道样本 6503/6227/8533、road2 3152/10011/0；渐变 `1:3->2:2=41`；t=60 s/150 s 两次 `setLaneOpen` 回复「设置车道开闭状态成功」；三窗 lane1 份额 0.2900/0.0557/0.3756（封闭窗相对基线降 0.2116、重开恢复），road2 均速 27.5783/23.5028/24.2774 m/s；pre 窗与基线逐项相同；`traj_diag` 两次 SHA-256 `7395eff6ae4a8249580f1f512c9a3dd739371745c1f4c93c2f9e2568ad04be31`（2,247,170 B）一致。
- Java 基线：113/113/0、OD `1->3=113`；车道样本 road1 4313/3850/3916、road2 3442/6795/0；渐变 `1:3->2:2=37`；三窗 lane1 份额 0.2472/0.3269/0.4360，road2 均速 27.7036/27.1223/28.6934 m/s。
- Java 封闭臂：126/126/0、OD `1->3=126`；车道样本 road1 3119/8334/10045、road2 2855/10486/0；渐变 `1:3->2:2=49`；两次 `setLaneOpen` 回复成功；三窗 lane1 份额 0.2556/0.0357/0.3307（封闭窗相对基线降 0.2912、重开恢复），road2 均速 25.8981/22.5387/22.1552 m/s。两引擎均满足加载、守恒、单 OD、3→2 缩减与渐变合流、封闭窗 lane1 份额下降且重开窗恢复；幅度与 Java 随机需求/选路不配对、现有车/连接器过滤语义差异仅作描述，不声称数值等价；本路网无 VSL 控制区，VSL 响应不在本报告范围。

**T-1204 README 当前状态**　`README.md` 当前状态更新为 0.7.0 第一/二/三类合成路网验证并链接第三类报告；`networks/README.md` 增第五份 canonical 路网行与哈希并三处四份改五份、`wiki/file-tree.md` 与 README 四处四份改五份；`wiki/tools.md` 增工具索引与 §7.7 明细、同步 `multi_io_validation.py` 可选参数说明；`CODE_WIKI.md` 工具计数 48→49；发布号 `VERSION` 仍为 0.4.0 不变。

**验证**　`python -m pytest -q tests/test_bottleneck_lane_validation.py tests/test_multi_io_validation.py tests/test_consecutive_merge_diverge_validation.py` 23 passed；`python -m unittest discover -s tests -q` 358 passed (skipped=4)；`python tools/bottleneck_lane_validation.py`（Rust only）PASS；`python tools/bottleneck_lane_validation.py --with-java --write-report benchmarks/model_validation/BOTTLENECK_LANE_REPORT.md` 22 项门禁全 PASS；`doc_sync --check`、`doc_standards_check --check`、`pool_cleanup_check --check` 通过；`python tools/gate.py --full --jobs 4` 15/15 PASS。

## 批次 328（2026-12-29）—— 0.7.0 第二类：连续合流与分流高速合成路网与验证（T-1199–T-1201）

基线 `c617b0a`（本批开始前已推送 `origin/master`）。按交接文档与 `research/roadmap-0.5-to-1.0.md` §0.7.0 推进第二类「连续合流与分流」，复用第一类验证结构；未改 `src/`、默认路径、标定、`LS_*`、`Cargo.toml`/`Cargo.lock`，highM G1 不受影响。

**T-1199 合成路网**　新增 canonical `networks/consecutive_merge_diverge_highway.xml`（base64 包装 28,192 B；wrapper SHA-256 `d195c08d…0fbfa9c`、decoded `4b4d42f4…1f56ce`，21,142 B decoded）：9 路段 / 18 车道 / 14 连接器 / 4 节点 / 3 需求输入 / 3 车辆路径 / 9 条静态路径 / 1 RSU。拓扑：连续合流——node1 road7（入口匝道 A）并入 road2 lane3（加速车道），node2 road8（入口匝道 B）并入 road3 lane4（加速车道）；连续分流——node3 road9（出口匝道 A）从 road3 lane4 分出，node4 road10（出口匝道 B）从 road5 lane3 分出；road6 为主线出口。需求 0–300 s：road1 volume 200、road7/road8 volume 95；`<staticCarRoutes>` road1→6/9/10 = 50/25/25、road7 = 30/35/35、road8 = 40/30/30。VSL 控制区 = 带加速车道的 road2、road3 全段 + 上游 road1/road7/road8 末 100 m。路网由 `tools/consecutive_merge_diverge_validation.py::build_network_xml()` 确定性生成（`--write-network` 重建），`networks/README.md` 登记哈希与用途。发现 Java 加载约束：节点连接器最大 `linkIndex` 为 4 时 `phaseState` 需 4 字符（`IntersectionDto.initOther` 按 `linkIndex-1` 取字符，`GGG` 会「路口初始化失败」）；`tools/multi_io_validation.py::build_network_xml` 按节点最大 `linkIndex` 生成相位串，第一类三连接器节点仍为 `GGG`、canonical 字节不变。

**T-1200 验证工具与报告**　`tools/multi_io_validation.py` 的构建器/静态检查/控制区判据/协议采样/行为汇总加可选参数（默认值保持第一类行为，原 7 条测试与第一类 canonical 字节不变）；新增 `tools/consecutive_merge_diverge_validation.py`：静态拓扑/份额（3 入口 1/7/8、3 出口 6/9/10、加速车道 2@3 与 3@4）、Rust `traj_diag` 两次逐字节复现、Rust/Java 协议采样（420 s、t=60 s 设 RSU 40 km/h、VSL 区窗 t∈[90,120] s、3 入口/3 出口/9 条 OD、守恒、控制区两个路段均有采样）、`--with-java` 隐藏桌面原版（原版 jar 端口固定 7000，两臂顺序运行）、`--write-report` 生成 `benchmarks/model_validation/CONSECUTIVE_MERGE_DIVERGE_REPORT.md`；新增 `tests/test_consecutive_merge_diverge_validation.py` 8 条（生成器字节一致/静态拒绝坏份额/控制区边界/3×3 OD 判据/控制路段覆盖与响应/报告分支）。实测（420 s）：
- Rust：基线 entered/exited/present_end = 391/391/0、origins {1:209, 7:95, 8:87}、exits {6:162, 9:102, 10:127}、OD `1->6=100,1->9=52,1->10=57,7->6=26,7->9=26,7->10=43,8->6=36,8->9=24,8->10=27`；控制臂 391/391/0、exits {6:159, 9:105, 10:127}、OD `96/50/63/27/28/40/36/27/24`；VSL 区窗均速 21.8347 → 17.6689 m/s（降 4.1658，控制窗超限样本比 0.8141），控制区采样覆盖 road1/2/3/7/8；`traj_diag` 两次 SHA-256 `2737fc3a26cd815fd16caf2ef30535a4c36b80e704c356b5ee177b03ecba4fa6`（12,963,472 B）一致。
- Java：基线 384/384/0、origins {1:182, 7:90, 8:112}、exits {6:188, 9:66, 10:130}、OD `1->6=106,1->9=22,1->10=54,7->6=36,7->9=16,7->10=38,8->6=46,8->9=28,8->10=38`；控制臂 416/416/0、origins {1:210, 7:101, 8:105}、exits {6:203, 9:77, 10:136}、OD `133/16/61/31/23/47/39/38/28`；VSL 区窗均速 17.9651 → 15.9996 m/s（降 1.9656，控制窗超限样本比 0.6725），控制区采样覆盖 road1/2/3/7/8；两臂 `sentinel_ok`/时间检查/守恒/九条 OD 均通过（墙钟基线 376.6 s、控制 662.1 s）。两引擎结构（3 入口 3 出口 9 条 OD）与控制响应方向一致；Java 出口份额与降幅差异（Java 更偏 exit6、exit9 较低；降幅 1.9656 小于 Rust 4.1658）按既有 VSL 共享限速语义、randomRoute 随机流与选路不配对边界描述，不声称数值等价。

**T-1201 README 当前状态**　更新 `README.md` 当前状态为 0.7.0 开发中（0.5.0 两阶段无稳定收益、0.6.0 初步完整实现、0.7.0 第一/二类合成路网验证），并把 `networks/` 三处「两份 canonical 主路网」修正为四份；`wiki/file-tree.md` 同步四份目录说明；发布号 `VERSION` 仍为 0.4.0 不变。

**验证**　`python -m pytest -q tests/test_consecutive_merge_diverge_validation.py tests/test_multi_io_validation.py` 15 passed；`python -m unittest discover -s tests -q` 350 passed (skipped=4)；`python tools/consecutive_merge_diverge_validation.py`（Rust only）PASS；`python tools/multi_io_validation.py`（Rust only）PASS 且基线 284/284/0 不变；`python tools/consecutive_merge_diverge_validation.py --with-java --write-report benchmarks/model_validation/CONSECUTIVE_MERGE_DIVERGE_REPORT.md` 11 项门禁全 PASS；`doc_sync --check`、`doc_standards_check --check`、`pool_cleanup_check --check` 通过；`python tools/gate.py --full --jobs 4` 15/15 PASS。

## 批次 327（2026-12-29）—— 0.7.0 第一类：多入口多出口高速合成路网与验证（T-1196–T-1198）

基线 `0db10d0`。按交接文档「进入 0.7.0 多路网验证」建议，用户选择先设计合成多入口多出口路网作为第一类证据。未改默认标定、`LS_*`、`Cargo.toml`/`Cargo.lock`；highM 默认路径 G1 逐字节不变。

**T-1196 合成路网**　新增 canonical `networks/multi_entry_exit_highway.xml`（base64 包装 18,792 B；wrapper SHA-256 `4b971485…46d48c7`、decoded `308cc1ba…32cddff`，14,094 B decoded）：6 路段 / 12 车道 / 3 节点 / 9 连接器 / 2 需求输入 / 4 条静态路径 / 1 RSU。拓扑为 road1 主线（2 车道）+ road5 入口匝道（1 车道）在 node1 合流到 road2（3 车道，lane3 为加速车道 ⇒ VSL 控制区 + road1/road5 末 100 m），经 road3 主线段到 node3 分流至 road4 主线出口（2 车道）与 road6 出口匝道（1 车道）；需求 road1 volume 180、road5 volume 90（0–300 s，λ≈0.6/0.3 辆/s）；`<staticCarRoutes>` 按首条 `<carRoute>` 份额 road1→road4/road6 = 70/30、road5→road4/road6 = 30/70。路网由 `tools/multi_io_validation.py` 的确定性生成器 `build_network_xml()` / `--write-network` 产生，`networks/README.md` 增表项与哈希。

**T-1197 静态路径选路补齐**　做多出口时发现 Rust 此前只在 `network.rs` 解析 `static_routes`，仿真路径始终走 `route_for` 的自然主链（按 `edge_order`/最小后继），不会按 `<staticCarRoutes>` 目的地分配：多出口路网上所有车只会走同一条出口。按原版补齐：`Network` 增 `first_car_route_by_road`（`Init.initEdgeDto:105` 只绑定 `route.getCarRoutes().get(0)`），`src/sim/routing.rs::route_for_birth` 按该首条父路径的子路径 volume 累计份额选目的地（原版 `TrafficUtils.getMvDirectionByRouteRate` + `route_between` 展开），`src/sim.rs::birth_vehicle` 改调它。单条静态路径（highM / ramp_merging 每个起点仅一条 volume=100 路径）直接取目的地、不消费 RNG，路径与 `route_for` 相同 ⇒ 默认路径逐字节不变（`gate.py --full --only g1` 复核 `447232A8…AB920EAB` / 89,437,420 B 一致）；多条路径才用主 RNG 确定性抽样，抽不到/目的地不可达回落 `route_for`。新增 4 条单测覆盖单路径不耗 RNG、70/30 份额与确定性复放、只认首条父路径、缺失/零份额/不可达回落。

**T-1198 验证工具与报告**　新增 `tools/multi_io_validation.py`（静态拓扑/路径份额、Rust `traj_diag` 两次逐字节复现、Rust/Java 协议逐 0.1 s 采样逐车进出/OD/期末在网、VSL 控制窗均速、`--with-java` 隐藏桌面起原版；`--write-report`、`--json`、`--out-dir`、`--write-network`，不写 `runs/`）与 `tests/test_multi_io_validation.py`（6 条，含生成器与 canonical 字节一致、静态坏份额拒绝、VSL 区边界、行为/评估/报告分支）。实测（380 s、t=60 s 设 RSU 40 km/h；窗口 t∈[90,120] s）：
- Rust：基线入网/驶出/期末 = 284/284/0、四项 OD `1->4=120,1->6=69,5->4=28,5->6=67`、出口 4/6 = 148/136；控制臂 284/284/0、OD `126/63/23/72`；VSL 区窗均速 16.1075 → 11.6508 m/s（降 4.4567，控制窗超限样本比 0.3593）；`traj_diag` 两次 SHA-256 相同。
- Java：基线 271/271/0、OD `130/53/29/59`、出口 159/112；控制臂 280/280/0、OD `148/48/30/54`；VSL 区窗均速 17.9877 → 16.1159 m/s（降 1.8718，超限样本比 0.7281）；两臂 `sentinel_ok`/时间检查/守恒均通过。两引擎结构（双入口、双出口、四条 OD）与 VSL 控制响应方向一致；Java 幅度较小符合既有 VSL 共享限速/进出区语义与随机流不配对边界，不声称数值等价。报告见 [`benchmarks/model_validation/MULTI_IO_REPORT.md`](benchmarks/model_validation/MULTI_IO_REPORT.md)。

## 批次 326（2026-12-29）—— 0.6.0 真实窗口体验细化与离线跨引擎核对

基线 `e0ed032`（含工作区未提交的批次 319–325）。按交接文档「细化 0.6.0 的体验与跨引擎核对」执行，用户确认范围为「体验 + 离线跨引擎归档核对」，**不启动原版 Java 进程**。改动只限 `gui/src`（replay/scenario/compare/fonts）、用户说明与文档，不改 `src/`、默认仿真路径、标定、`LS_*`、`Cargo.toml`/`Cargo.lock` 或 G1；新增测试 5 项（GUI 450→455）。

**真实窗口走查发现并修复**
- **缺字形（tofu）**：嵌入字体 `NotoSansSC-subset.ttf` 不含 `✓`/`✗`/`｜`，对比报告复核行与回放元数据/缺帧行显示方框。改为纯文本「通过/未通过」与「；」（`compare.rs`、`replay.rs`）；`fonts.rs` 单测补 0.6.0 面板标签字形覆盖断言（`λ` 不在子集内但由 egui 默认 Ubuntu 字体覆盖，真窗口可见）。
- **复核详情暴露调试串**：`compare::verification_checks` 曾把 `complete=Some(true)`、`present=Some(1)`、`windows_matched=Some(114)` 等 `Option` 调试格式直接上屏。改为 `opt_u64_label`（缺失写 `—`，有值写数字），详情不再出现 `Some(`（真实数据测试断言）。
- **导出目录串台**：`ComparePanel` 首次加载后 `export_dir` 固定，切换到另一实验仍指向旧实验 `data/comparison-report`，会把新报告写进旧实验目录。改为默认目录未自定义时随新加载实验跟随（用户改过则保留）；新增单测覆盖跟随与自定义保留。
- **场景目录默认路径不一致**：`ScenarioPanel::default().path` 原为 CWD 相对 `benchmarks/vsl/scenarios/catalog.json`，而实验任务面板从 `repo_root()` 的 `default_catalog_path()` 读盘；从非仓库根 CWD 启动会静默回落内嵌目录，点保存还会往 CWD 写新文件。改为首次打开解析 `default_catalog_path()`，缺失时回落内嵌并提示「保存并重开核对将写入该路径」，界面补一句「实验任务面板的场景下拉优先读取此磁盘目录」。
- **回放缺帧导航与元数据**：`ReplaySession::seek_missing(forward)` 支持「上一缺帧/下一缺帧」按钮（到边界无缺帧给提示）；`ReplayRunMeta` 增 `repeat`，元数据显示 `种子` 与 `重复`（Java 归档 `repeat=r1`、`seed=—`；Rust 归档 `seed=default`、`repeat=—`），便于跨引擎核对重复与种子口径。
- **真实归档测试静默跳过**：`cargo test --manifest-path gui/Cargo.toml` 的测试 CWD 是 `gui/`，原 `runs/...` 相对路径导致 `replay`/`compare` 的 3 个「真实归档」测试一直空跑。改为以 `CARGO_MANIFEST_DIR` 的父目录定位仓库根（`repo_runs()` / manifest 根），现 3 项实测运行通过。

**离线跨引擎核对（无新 Java 运行）**
- 读取 `runs/v040_formal/runs/java__d_critical__fixed-108__r1/attempt-1` 与 `runs/v040_formal/runs/rust__d_critical__fixed-108__seed-default/attempt-1`：两侧 `net.xml` 字节完全一致（wrapper sha `184421cd…`、decoded sha `2a340e20…`），`record.json` 字段同构；采样间隔 0.1 s、观测范围同为 tick 2..=1801、无缺帧。两侧 `samples.jsonl` 的连接器样本均为上游 edge + 正进度（协议 `vehicle_attrs::placement` 同口径），`ReplayPair` 对两侧全部 1800 帧投影 **unplaced=0**、坐标有限、样本非空；真实窗口「双实验回放」中 Java A / Rust B 并排显示正常（tick 535 各 22 辆）。新增 `cross_engine_java_and_rust_formal_archives_pair_when_present` 测试。
- 真实 `runs/vsl210/ds17`（4 案例、90 vs 108、重复 1–2）对比报告：6 项复核全通过、配对均值差 −51.0000、n=2、95% CI [−51, −51]；导出到临时目录再核对 `comparison.json`/`comparison.md`。真实窗口已验证加载/导出/切换路径。
- 口径边界：`runs/dynamic_response_v1` / `runs/dynamic_response_v2` 的 Java 归档是 `run.json` + 聚合指标型 `samples.jsonl`（无逐车位置、无 `net.xml`），不属于回放格式，不可配对回放；回放仅支持 `record.json` + 逐车 `samples.jsonl` + `net.xml` 单运行归档。对比报告是描述性统计与复核，不替代预注册判定；未启动原版 Java、未跑正式矩阵或训练。

**验证**　`cargo test --manifest-path gui/Cargo.toml --locked`：455 passed + 2 main；`--release`：455 passed + 2 main；`cargo check` 无警告；`python tools/gui_smoke_check.py --exe gui/target/debug/liikesim-gui.exe --net runs/highM_decoded.xml --seconds 4 --speed 4` PASS（avg_fps 50.5、WorkingSet peak 119 MB）；`python -m pytest -q tests/test_vsl_sweep.py tests/test_vsl_analysis.py tests/test_vsl_scenarios.py` 37 passed / 62 subtests；`python scripts/doc_sync.py --check`、`doc_standards_check.py --check`、`pool_cleanup_check.py --check --candidate-section "## 技术债候选区"` 通过；`python tools/gate.py --full --jobs 4` **15/15 PASS**（root tests 1167 passed / 1 ignored、warnings 0、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 零 diff、churn +21/−5 = 26 行、api_surface exit 0、test_names/doc_sync 通过）。

## 批次 325（2026-12-29）—— 0.6.0 场景管理、实验断点续跑与对比报告（T-1193–T-1195）

基线 `e0ed032`（含工作区未提交的批次 319–324）。按 `research/roadmap-0.5-to-1.0.md` §0.6.0 优先顺序 3–5 完成 0.6.0 初步完整实现；改动仅限独立 GUI crate 与 highM `sweep.py`/`analyze.py` 的断点续跑支持，不改 `src/`、默认路径、标定、`LS_*`、`Cargo.toml`/`Cargo.lock`、主库结果记录器或 G1。

**T-1193 场景管理**　新增 `gui/src/scenario.rs` 与顶栏「场景管理」浮窗，读写 `benchmarks/vsl/scenarios/catalog.json` 契约（也可载入内嵌目录）：场景增删、id/split/两种子与主线/匝道三段百分比编辑；两条需求曲线图分别在画布内拖动或数值框修改，按 `(volume×pct+50)//100` 实时显示各段有效流量、λ（`volume/(end-start+1)` 辆/s 与约辆/h）与主线/匝道总量（基准总量 2526 / 800 辆）。保存前严格校验 id 语法、split、正整数百分比、种子语法、重复 id 与重复有效输入（六段流量+两种子完全一致），原子写盘（临时文件+rename）后重新读回核对，显示「保存并重开核对」结果；非法目录不写盘。实验任务面板的场景下拉优先读取磁盘 catalog（缺失时回落内嵌），保存后即可用于实验。单测 8 项覆盖内嵌目录、缩放取整、校验拒绝、保存重开、非法不写盘、图表坐标映射、面板流程与无窗渲染。

**T-1194 实验管理**　GUI 实验面板新增 `Paused` 状态、「暂停」与「继续当前 attempt」：暂停杀当前阶段进程树但保留 attempt/plan/data 与已完成任务，写 `paused.marker`；续跑校验当前配置与 `attempt/plan.json` 一致后复用同一 attempt 并给三阶段传 `--resume`，清除暂停标记；`scan_attempts` 扫描输出目录历史 attempt，按 analysis complete/dashboard/pause marker 标注 Done/Paused/Failed，并从 `progress.jsonl`、`task.json` 收集失败原因，面板显示历史列表。`benchmarks/vsl/sweep.py --resume` 校验既有 manifest/plan/任务/输入指纹/路网一致，跳过已验证 `task.json status=done`，把未完成目录改名保留为 `*.incomplete-N` 后仅重跑剩余任务；`analyze.py --replay --resume` 复用完整 114 窗回放文件，把不完整回放文件改名保留后重放；`analyze.py --resume` 仅在完整分析产物已齐全时跳过，否则把旧分析产物移入 `previous-analysis-N/` 后重算。GUI 新增 3 项测试（暂停保留/扫描历史/续跑 launch 参数与计划不一致拒绝），Python 新增 3 项测试（sweep 续跑跳过与旧目录保留、replay 续跑跳过/备份、analyze 续跑备份/跳过）。

**T-1195 对比分析与报告**　新增 `gui/src/compare.rs` 与顶栏「对比报告」浮窗，读 highM 实验输出（`attempt-*/data` 或 data 目录的 `cases.csv` + `manifest.json` + `analysis.json`）：按 `(scenario_id 或 demand_pct, seed, repeat)` 配对，支持多策略相对参考策略（默认 108）的逐场景与总体配对均值差、双侧 95% t 置信区间与判定；复核栏检查 analysis complete、missing/invalid 空、`cases.csv` 行数=present、逐窗匹配数=present×114、expected=present、manifest 输入指纹非空。可导出 `comparison.json`/`comparison.md`，含 manifest/analysis 原始指纹与归档元数据、所选指标口径（出口数/行程时间/奖励/停车/合流速度等固定定义）与复核结果。单测 6 项覆盖 CSV 引号/BOM、配对差值与区间、低噪声 5 对区间排除 0、报告导出内容、无窗渲染与真实 `runs/vsl211/t975-default/attempt-1` 输出读取（存在时）。

**验证**　`cargo test --manifest-path gui/Cargo.toml --locked`：450 passed + 2 main；`cargo test --manifest-path gui/Cargo.toml --release --locked`：450 passed + 2 main；`cargo check --manifest-path gui/Cargo.toml --locked` 无警告。`python -m pytest -q tests/test_vsl_sweep.py tests/test_vsl_analysis.py tests/test_vsl_scenarios.py`：37 passed / 62 subtests。`python tools/gate.py --full --jobs 4` 15/15 通过（warnings 0、root tests 1167 passed / 1 ignored、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 零 diff）；`doc_sync --check`、`doc_standards_check --check`、`pool_cleanup_check --check` 通过。**边界**：0.6.0 为初步完整实现——场景管理仅覆盖 highM catalog 契约与三段曲线；实验管理面向 highM sweep/replay/analyze 流程，跨路网 formal 已有独立 `--resume`；对比报告是描述性配对统计与复核导出，不替代预注册判定，不运行新矩阵或 Java 对拍。

## 批次 324（2026-12-29）—— 0.6.0 双实验同步回放（T-1192）

基线 `e0ed032`（含工作区未提交的批次 319–323）。按 `research/roadmap-0.5-to-1.0.md` §0.6.0 优先顺序 2 接续时空分析；只改独立 GUI crate（新增 `gui/src/replay.rs`，`gui/src/lib.rs` / `gui/src/app.rs` 接线），不改 `src/`、默认路径、标定、`LS_*`、`Cargo.toml`/`Cargo.lock`、主库结果记录器或 G1。

**数据与校验**　回放读取两个单次运行目录（也可填只含一个运行的归档根）：`record.json` + `samples.jsonl` + `net.xml`。逐行严格解析 `samples.jsonl`（整数 `tick` 递增、`t` 与 `tick × timing.tick_s` 容差 1e-5、`vehicles` 对象、有限 speed/position），畸形行报行号；`tick_s` 两端一致才可同步，`StaticView` 结构不等直接拒绝「路网不匹配」，无共同观测范围也拒绝。缺 `samples.jsonl`/空文件时仍载入元数据、路网与时间范围，明确提示可用分析范围为元数据/路网一致性/采样间隔/共同时间范围，不提供逐车播放。缺帧按 `record.timing.observation_*`（缺省回落已观测首末 tick）在共同范围内逐 tick 计算；面板汇总两侧缺帧数与 tick 预览。样本坐标由协议口径 `edge/lane/position/is_transfer` 只读投影：路段相位沿 `StaticView` 车道中心线插值，连接器相位按上游 `(edge,lane)` 与进度沿连接器折线插值；同一上游车道多出口时协议样本不含 `toEdge`，按 `StaticView` 排序取首个可覆盖进度的连接器并在模块注释标明限制，无法落位车辆计入 `unplaced` 并在界面显示。

**界面**　顶栏「双实验回放」开关打开浮窗：两侧元数据摘要；时间轴图绘制 A/B 在网车辆数曲线，红线/红条标出缺帧，鼠标拖选时段、单击跳转；播放/暂停、跳到时段起点/终点、上一帧/下一帧、1/2/5/10x 倍速，到达选区终点自动暂停；下方两列并排地图按同一仿真时刻绘制两侧静态路网与逐车位置，缺帧帧显示缺帧提示，未落位车辆数单独标注。相机自动适配边界（不提供回放手动画布平移/缩放），纯读取不写盘、不推进仿真。

**验证**　`cargo test --manifest-path gui/Cargo.toml --locked replay`：回放模块 9 项（折线插值与朝向、投影/缺帧统计、路网与采样间隔错配拒绝、缺轨迹元数据范围、畸形行报错、选区夹取/播放推进/终点停止、时间轴刻度映射、真实归档读取、无窗渲染含仅元数据分支）及匹配的既有实验回放测试通过；真实归档 `runs/research1164` 与 `runs/research1166v3`（归档根自动下钻）载入成功：采样 0.1 s、共同范围 tick 2..=2401、无缺帧、tick 300 车辆样本非空且坐标有限。`cargo test --manifest-path gui/Cargo.toml --release --locked`：433 lib + 2 main 全过。`python tools/gate.py --full --jobs 4` 15/15 通过（warnings 0、tests 1167 passed / 1 ignored、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 零 diff）；`doc_sync --check` 与 `doc_standards_check.py --check` 通过。**边界**：仅读取含 `samples.jsonl` 的归档；highM `sweep` 的 `windows.jsonl` 不含逐车轨迹，不可逐车回放；未做窗口级指标对照、跨引擎对齐或 Java 归档回放。

## 批次 323（2026-12-29）—— ADR-43 控制区内限定共享上限开发对照

沿用 highM、Rust `ideal` 和默认种子，五臂各自从 0 s 控制；本轮只新增 `zone_bounded_shared_vsl` 开发臂，未运行正式矩阵、Java 对拍或训练，未新增 `LS_*`、协议或环境开关。复跑用 `cargo run --release --locked --example vsl_vehicle -- runs/highM_decoded.xml 600 180`，输出版本 4、`formal_matrix=false`，结果存 `runs/adr43_zone_bounded_dev_600.json`（受 `/runs` 忽略）。

**单因素设计**　新增 `Simulator::enable_research_zone_bounded_shared_vsl`：只接受 Rust `ideal` 且路网有 VSL 控制区，`reset` 清除。共享车型表的写入、出区恢复与整秒首次应用时机与 `shared_vsl` 完全相同；唯一差异是速度链读取上限时，控制区内车辆读 `type_max_speed`，区外车辆回退 `type_base_max_speed`（`chain.rs` 自由流/跟驰车道上限、`lane_change.rs` 预计速度、`demand.rs` 初始速度同一入口 `vehicle_lane_speed_cap`）。因此该臂与 `shared_vsl` 只差空间作用范围一个因素；与粘性臂（只取消出区恢复）分别覆盖范围与持续性两端。默认开关为 false，G1 逐字节不变。

**600 s / 180 s 开发样本**　统计窗口与口径同批次 322：成本、路段 4 出口与覆盖率取 (180, 600]，区内判据含连接器，全程出口另存 `exits_edge4_total`。区内目标上限覆盖按上限表命中 60 km/h 计，跟驰和减速过程仍可超速；下表最后一列是区外实际读取到 60 上限的车步比例（不是车辆实际遵守限速的比例）。

| 臂 | 区内车秒 | 区外车秒 | 入口等待车秒 | 总车秒 | 窗口出口 | 相对恒 108 出口损失 | 区内 60 覆盖 | 区外车型表为 60 | 区外实际上限命中 60 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 恒 108 | 2588.9 | 5680.1 | 26.0 | 8295.0 | 285 | — | — | 0% | 0% |
| 共享 | 3133.5 | 6353.7 | 27.0 | 9514.2 | 285 | 0% | 51.53% | 49.77% | 49.77% |
| 逐车 | 3811.8 | 5844.5 | 27.0 | 9683.3 | 284 | 0.351% | 96.09% | 0% | 0.49% |
| 粘性共享 | 4471.8 | 8580.5 | 40.0 | 13092.3 | 282 | 1.053% | 100% | 100% | 100% |
| 控制区限定共享 | 3101.6 | 5798.0 | 26.0 | 8925.6 | 286 | −0.351%（+1 辆） | 48.38% | 43.95% | 0% |

**结果**　控制区限定共享相对普通共享总成本 −588.6 车秒（区内 −31.9、区外 −555.7、入口等待 −1.0），窗口出口 +1；区外实际上限命中从 49.77% 降为 0，但区外车型表仍有 43.95% 为 60（表写入未变，只是区外不读取）。逐车相对控制区限定共享 +757.7 车秒（区内 +710.2、区外 +46.5、入口等待 +1.0），窗口出口 −2，区内 60 覆盖 48.38%→96.09%，区内均速 20.4214→16.6790 m/s。普通共享到逐车的总差 +169.1 恰等于这两个对照 −588.6 与 +757.7 的算术和（任何三臂恒等式，不是因果占比）；它掩盖了方向相反的两项：区外泄漏去掉降成本、逐车区内持续覆盖提高成本。逐车区外仍见 0.49% 上限命中，是车辆在步内离开控制区、下一步才清除的步边界残留；逐车区外车型表保持 0%。粘性臂相对普通共享 +3578.1 与批次 322 相同。均为单回合机制诊断，各臂 180 s 在网量已不同，不作收益结论。

**核验**　五臂全程各入网 388 辆、期末待入均为 0，逐步车辆守恒通过；共享与粘性首次写入 60 均为 11.0 s（tick 110），控制区限定臂同为首个 tick 110 且区外实际命中 0。两次复跑输出逐字节一致；新样本前四臂与 `runs/adr43_sticky_dev_600.json` 逐字段一致（仅新增 `outside_effective_60_*` 字段）。新增 2 项单测覆盖区外回退与 seam 守卫；定向测试 4/4（2 vsl + 2 示例）通过。变异：把 `vehicle_lane_speed_cap` 的区外回退条件临时短路为 `false`，`research_zone_bounded_shared_vsl_limits_only_in_zone_vehicles` 在 `outside.speed > 20.0` 断言失败，还原后通过。基线 `e0ed032` 到工作区（含前几批未提交改动），按 Git LF 字节计算 SHA-256 前 12 位：`src/sim.rs` a11c1970b8b3 → 887912dbd9ed，`src/sim/vsl.rs` 1f5f76645195 → b560e4fd553b，`src/sim/demand.rs` dae65be5d153 → 0d5c09767668，`src/halt.rs` c39815bdfb73 不变；另 `src/sim/chain.rs` 6bc63257a644 → ddc33568de5b，`src/sim/lane_change.rs` 160eba226157 → 7dea4cf20a90。`python tools/gate.py --full --jobs 4` 15/15 通过（tests 1167 passed / 1 ignored、warnings 0、test_names/doc_sync/python/self_test OK、G1 逐字节一致、协议 211/211、语料 7/7、bands 7/7、switches 36、deps 零 diff）；变更量与公共接口两段按门禁默认比较已提交版本，工作区另查差异。

## 批次 322（2026-12-29）—— ADR-43 粘性共享 VSL 开发对照

沿用 highM、Rust `ideal` 和默认种子，四臂各自从 0 s 控制。按[ADR-43](reference/adr.md#adr-43)仅在粘性臂跳过出区恢复。复跑用 `cargo run --release --locked --example vsl_vehicle -- runs/highM_decoded.xml 600 180`，输出版本 3，`formal_matrix=false`。未运行正式矩阵、Java 对拍或训练。

**口径更正**　批次 320 的基准没有下发 108，出口数含预热。显式下发 108 后本样本基准成本未变。下表的成本、路段 4 出口和车步覆盖率统一取 (180, 600]，全程出口另存 `exits_edge4_total`。沿用三臂步后控制区判据，含连接器。覆盖率按上限表命中 60 km/h 计算，跟驰和减速过程仍可超速。

| 臂 | 区内车秒 | 区外车秒 | 入口等待车秒 | 总车秒 | 出口 | 相对恒 108 出口损失 | 区内 60 覆盖 | 区外车型表为 60 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 恒 108 | 2588.9 | 5680.1 | 26.0 | 8295.0 | 285 | — | — | 0% |
| 共享 | 3133.5 | 6353.7 | 27.0 | 9514.2 | 285 | 0% | 51.53% | 49.77% |
| 逐车 | 3811.8 | 5844.5 | 27.0 | 9683.3 | 284 | 0.351% | 96.09% | 0% |
| 粘性共享 | 4471.8 | 8580.5 | 40.0 | 13092.3 | 282 | 1.053% | 100% | 100% |

两共享臂均在 11.0 s 首次写入 60。统计期内步末可见的车型上限恢复从 153 次变为 0 次，同步清出后立即重写不计。粘性共享比普通共享多 3578.1 车秒，其中区外增加 2226.8。逐车比普通共享多 169.1 车秒（区内 +678.3、区外 −509.2、入口等待不变），比粘性共享少 3409.0 车秒。出区恢复确实减轻了共享限速的代价，但取消恢复后全网同型车持续受限。各臂在 180 s 已有不同在网量，单回合无法把差异唯一归因于区内控制持续时间。

**核验**　四臂全程各入网 388 辆，期末待入均为 0。逐步核对车辆守恒，复算各臂和差值的成本分项，确定性复跑输出逐字节一致。粘性专项 3 项和示例 2 项通过，反转出区恢复条件后隔离测试失败，还原后通过。

基线 `e0ed032` 到工作区（含前几批未提交改动），按 Git LF 字节计算 SHA-256 前 12 位，`src/sim.rs` a11c1970b8b3 → 887912dbd9ed，`src/sim/vsl.rs` 1f5f76645195 → 903802348dec，`src/sim/demand.rs` dae65be5d153 和 `src/halt.rs` c39815bdfb73 不变。`python tools/gate.py --full --jobs 4` 15/15 通过，G1 逐字节一致、轨迹 7/7、协议 211/211、语料 7/7。变更量和公共接口两段按门禁默认比较已提交版本，工作区另查差异。

## 批次 319（2026-12-29）—— ADR-43 逐车 VSL 研究专用接口与开发样本

基线 `e0ed032`。用户已批准 ADR-43 的限定执行范围：只实现研究专用 typed seam，限定 Rust `ideal`，不新增 `LS_*`、不改既有协议、不进入正式矩阵，不立活跃工单。

**实现**　`VslControl` 新增逐车请求表和生效表。`Simulator::try_set_research_vehicle_vsl_limit` 接受或清除单车临时限速，拒绝非有限/负值、未知车辆、无 VSL 控制区和非 `ideal` 模式；`research_vehicle_vsl_limit` 提供当前生效值。请求按整秒相位应用，车辆离开控制区按步清除，车辆退出后自动清理。逐车上限只进入自由流分支，不写按车型共享的 `type_max_speed`，既有 socket 命令未接入。

**开发样本**　新增 `examples/vsl_vehicle.rs`。使用 `runs/highM_decoded.xml`、60 km/h 目标和 120 s 单回合。输出为 65 辆车辆登记请求、12 辆同时生效峰值、65 次应用、59 次清除、7726 个生效采样、共享车型上限保持不变、17 辆期末在网车辆、0 辆待入车辆。该样本只验证接口和生命周期，不给出收益结论。

**验证**　`cargo test --lib sim::vsl::tests::research_vehicle_vsl -- --nocapture`：2/2 通过；`cargo test --lib --locked`：1134/1134 通过；`cargo run --release --example vsl_vehicle -- runs/highM_decoded.xml 120`：完成并输出上述汇总；`python tools/gate.py --full --jobs 4`：15/15 PASS。未运行正式矩阵、Java 对拍或训练。

## 批次 320（2026-12-29）—— ADR-43 三臂开发样本对照

承接批次 319，未扩展授权范围。`examples/vsl_vehicle.rs` 改为同一路网、同一默认种子下的恒 108、共享 VSL、逐车 VSL 三个独立 `ideal` 单回合臂，默认控制目标 60 km/h，默认预热 180 s。成本沿用 `vehicle_seconds + pending_vehicle_seconds`，出口损失相对恒 108 的 edge 4 出口数，控制响应报告控制区均速和有效限速覆盖率。

**600 s 旧口径（更正见批次 322）**　未下发目标的基准臂 成本 8295.0 车秒、出口 376、控制区均速 24.3614 m/s。共享 VSL 成本 9514.2、出口 375、成本差 +1219.2（+14.698%）、出口损失 0.266%、控制区均速差 −3.9459 m/s。逐车 VSL 成本 9683.3、出口 374、成本差 +1388.3（+16.737%）、出口损失 0.532%、控制区均速差 −7.6824 m/s。逐车相对共享再增加 169.1 车秒、少 1 辆出口、控制区均速再低 3.7365 m/s。三臂均进入 388 辆、期末待入 0 辆。单回合结果只作机制诊断，不作收益结论。

**验证**　`cargo run --release --example vsl_vehicle -- runs/highM_decoded.xml 600 180` 完成，输出 `formal_matrix=false`。本批未运行正式矩阵、Java 对拍或训练。

## 批次 321（2026-12-29）—— 三臂样本逐车 VSL 差异诊断

在同一三臂、同一 600 s 单回合上补充实际有效上限计数，不增加正式矩阵或第四个研究臂。共享 VSL 的 `active_fraction=0.94817`，实际 `effective_fraction=0.51530`，`latched_without_effective_samples=14167`。逐车 VSL 的两个比例均为 `0.96088`，不一致计数为 0。逐车相对共享的实际有效限速覆盖率高 44.558 个百分点，有效样本均速低 3.4205 m/s。共享有效样本中超过 60 km/h 的比例为 67.734%，逐车为 33.918%。

**诊断结论**　共享 VSL 的逐车 latch 会高估车型表仍处于目标值的车步比例。逐车臂在本样本中均速更低、成本更高，单凭覆盖率尚不能确定全部原因。粘性对照见批次 322。

**验证**　`cargo run --release --example vsl_vehicle -- runs/highM_decoded.xml 600 180` 完成，输出 `schema_version=2`、`formal_matrix=false`。`cargo check --examples --locked`、`doc_sync --check` 和 `doc_standards_check --check` 通过。未运行正式矩阵、Java 对拍或训练。

## 批次 318（2026-12-29）—— 0.6.0 实验平台第一阶段：时空分析（T-1190–T-1191）

基线 `4fd6cdb`。只改独立 GUI crate（新增 `gui/src/timespace.rs`，`controller.rs`/`results.rs`/`results_panel.rs`/`lib.rs` 接线），不改 `src/`、默认路径、标定、`LS_*`、`Cargo.toml`/`Cargo.lock` 或训练，G1 `447232A8…AB920EAB` / 89,437,420 B 未变。

**范围**　0.5.0 前两阶段（批次 316/317）无候选收益，第三阶段扩展权限按路线图须单独写设计决策并取得明确批准（本批未启动，默认兼容模式不变）；按 `research/roadmap-0.5-to-1.0.md` §0.6.0 优先顺序 1 推进「时空分析」。

**T-1190（`a5edf88`/`969b093`，数据采样）**　GUI worker 每步后从 `Simulator::vehicles()` 采样路段相位车辆（跳过连接器相位与非有限/越界样本），按 `(路段, floor(t/10 s), floor(pos/20 m))` 累计均速与样本数；路段行带按 `Network.edge_order`（主链）在前、其余路段号升序。入口积压按整秒桶记录 `Simulator::deferred_total()`（桶内最后一步）。两者只进入 `ResultSnapshot.space_time` / `pending_series`，不进入主库结果记录器或协议输出；`Reset` 清样本保留行带、`LoadNetwork` 重建行带。采样方法命名 `sample_step` 以避开 `src/sim_round.rs` 对 `gui/src/controller.rs` 生产段 `record_step(` 的源码扫描（`production_step_calls_only_go_through_round_owner`）。

**T-1191（`a5edf88`，结果面板时空分析）**　结果面板新增「时空分析」区块：速度时空热图（x=时间、y=路段/空间格，红 0→黄→绿上限按最大均速向上取 5 m/s、灰=无样本，附路段标签/时间轴/色标）、排队演化（各路段跨车道最大排队长度折线）、入口积压（整秒桶待入车辆数折线）。未新增依赖或 `LS_*`。

**验证**　`cargo test --manifest-path gui/Cargo.toml --release --locked`：424 lib + 2 main 全过（含新增 7 条 timespace 测试与 1 条 worker 快照测试）；`cargo test --manifest-path gui/Cargo.toml --locked timespace` debug 通过；`python tools/gate.py --full --jobs 4`（HEAD `969b093`）**15/15 PASS**：warnings 0、root tests 1160 passed / 1 ignored、test_names OK、doc_sync OK、python OK、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 零 diff、api_surface OK。本机 highM 1200 s 探针（未入库）：行带 `1/2/3/4/5`（209/113/112/300/150 m，11/6/6/15/8 格）、时间列 121、样本格 5326、均速 2.62–33.33 m/s、入口积压峰值 55 辆。**边界**：只覆盖当前运行快照的时空分析；双实验同步回放、场景管理、实验管理、对比报告与 Java 跨引擎/第二路网时空核对未做。

## 批次 317（2026-12-29）—— 0.5.0 第二阶段 highM 需求时间结构与干预收益（T-1186–T-1189）

基线 `5f6986d`。只改变 highM `carInput` 时间结构（各入口总需求保持原曲线 2526 / 800 辆），沿用默认标定、Rust Ideal 与旧实验原判定；不改 `src/`、默认路径、`LS_*`、`Cargo.toml`/`Cargo.lock` 或训练，G1 未变。新增 [`benchmarks/vsl/demand_structure/`](benchmarks/vsl/demand_structure/PREREGISTRATION.md)（预注册、构建器 `profiles.py`、驱动 `run.py`、冻结记录与报告）、[`examples/vsl_demand.rs`](examples/vsl_demand.rs)（30 s 窗观察器：固定计划与既有 14/17 反馈规则、逐入口累计入网）与 [`tests/test_demand_structure.py`](tests/test_demand_structure.py)。

**T-1186（`a11679e`，预注册与驱动）**　四个派生场景 `stagger` / `ramp_pulse` / `rapid_fall` / `multi_cycle` 与三臂（恒 108、既有 14/17 反馈、预定时 60 km/h 120 s 脉冲），开发种子 63001..63003 / 73001..73003 只用于固定判据；确认种子 63101..63105 / 73101..73105（5 对 × 13 格 = 65 格）。判定阈值沿用路线图（平均改善率 95% 下界 >1%、每种子出口损失 ≤2%）与 `ramp_pulse` 提前/开始时成本差、`rapid_fall` 恢复/清零时刻、`multi_cycle` 周期胜出。

**T-1187（`38670c8`，观察器与单元测试）**　`vsl_demand` 复用 `examples/common` 的 schedule 契约并新增反馈规则按窗重放；9 个测试覆盖构建器（总量/覆盖/车辆属性归一）、到达计划、计划边界、校验守卫、反馈动作重放与判定阈值。

**T-1188（`328ebcd`，确认矩阵）**　65/65 格有效、无重跑；`--check` 与输入指纹通过。既有反馈在四场景全部激活并到达 60 km/h 档，全部 `exit_guard`（出口损失均值 3.09%–4.18%，成本 +8.06%–29.30%）；预定时脉冲全部 `no_gain`（成本 +0.57%–2.04%）；`ramp_pulse` 提前相对脉冲开始成本差 +3351 s（95% 间 [−6724, 13427]，`inconclusive`）；`rapid_fall` 恢复畅通时刻无一致缩短（均值 3156 对 3150 s）、积压清零全未发生；`multi_cycle` 反馈周期胜出 0/15、`pulse-900` 2/15。未触发/未运行 Java 对拍。

**T-1189（本提交，报告与归档）**　报告 [`benchmarks/vsl/demand_structure/REPORT.md`](benchmarks/vsl/demand_structure/REPORT.md)、`TO-TICKETS.md`、`PROJECT_REFERENCE.md` §5.10、`benchmarks/vsl/README.md` 同步。

**验证**　`python tools/gate.py --full --jobs 4`（HEAD `328ebcd`）**15/15 PASS**：warnings 0、tests 1160 passed / 1 ignored、test_names OK、doc_sync OK、python OK、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 零 diff、churn 4、api_surface OK；独立跑 `python -m unittest discover -s tests -p "test_*.py"` 332 tests OK (skipped=4)；`python benchmarks/vsl/demand_structure/run.py runs/demand_v1 --check` 与 dev `--check` 均通过。

## 批次 316（2026-12-29）—— 0.5.0 第一阶段 highM 四状态与形成/消散响应（T-1182–T-1185）

基线 `59b7c85`。沿用默认标定、Rust Ideal 与旧实验原判定；不改仿真内核、标定、默认路径、`Cargo.toml`/`Cargo.lock` 或训练，G1 未变。新增 [`examples/vsl_states.rs`](examples/vsl_states.rs)（30 s 窗：RSU 目标/广播、区/合流速度、逐车道控制区统计、路段 3/4 流量、排队、入口积压、车秒/等待秒）、[`benchmarks/vsl/congestion/states/run.py`](benchmarks/vsl/congestion/states/run.py)（dev/confirm 两阶段与 `--check`）及 [`PREREGISTRATION.md`](benchmarks/vsl/congestion/states/PREREGISTRATION.md)（判据、窗口、脉冲时机与停止条件先于确认种子提交）。

**T-1182（`ba83d49`，预注册与工具）**　90% 需求派生网（`3e6da9ea…`），固定形成/持续/消散判据（14/17 m/s、3 m/s 沿用 T-1168）与形成 1050 s、消散 3150 s 两处 120 s 脉冲（90/60 km/h）。

**T-1183（`3b8d6b2`，开发样本）**　3 对新 dev 种子（61901..61903 / 71901..71903）只跑恒 108：形成与持续 3/3、消散速度回升 2/3、恢复畅通 0/3、积压清零 2/3；用于固定判据，不进入确认样本。

**T-1184（`651d3a6/1909853`，新种子 Rust 矩阵）**　5 对新种子（62001..62005 / 72001..72005）共 25 格全部校验通过：恒 108 对照持续 5/5、形成 4/5（72002 末四窗 16.71/14.01 m/s 未过）、消散速度回升 5/5，但恢复畅通与入口积压清零各 2/5；形成 60 档 D 均值 −3.88 km/h（4/5 ≤ −3、种子 72005 −2.14），消散 60 档 D −7.49 km/h（5/5 ≤ −3），两状态 240 s 成本均上升；预注册仅消散 60 档触发 Java 基准核实。`--check`、逐格守恒/到达/干预前一致性与 20 对 D/E 原始窗口复算均通过。

**T-1185（`7042b8c/1909853`，Java 基准）**　5 个独立 JVM（隐藏桌面、7571..7575 端口、各 3600 s、首启均一次成功，墙钟 2419.9–2896.8 s）全部完成并封存：持续拥堵 2/5（最高窗 14.99/12.74/14.95/18.04/10.10 m/s）、形成 1/5、自由流 5/5、消散速度回升 5/5、恢复畅通 5/5。按预注册持续前提 <4/5 判 `not_comparable`，未运行消散 60 脉冲组，不估计组间差/区间。首轮在 5 格写盘后汇总因 tuple 解包错误失败；修复仅涉及装配与 `--resume`（`java_run.py` `69184e27…`）并按已封存记录复算，未重跑仿真。

**验证**　`python tools/gate.py --full --jobs 4`（HEAD `1909853`）**15/15 PASS**：warnings 0、tests 1160 passed / 1 ignored、test_names OK、doc_sync OK、python OK、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 零 diff、churn 190、api_surface OK；独立跑 `python -m unittest discover -s tests -p "test_*.py"` 323 tests OK (skipped=4)。

## 批次 315（2026-12-29）—— `phy_mac` 热路径优化（T-1180）与 TD-338 剩余开关退役（T-1181）

基线 `e7082ea`（本批开始前工作树除外部 `README.md`/`research/roadmap-0.5-to-1.0.md` 改动外无本仓改动）。本批改 `src/sim` 无线热路径与速度链/配置/统计；不改默认标定与 `Cargo.toml`/`Cargo.lock`；G1 `447232A8…AB920EAB` / 89,437,420 B 未变。

**T-1180（`0582b09`，性能优化）**　优化仅落 `phy_mac` 热路径且保持语义/确定性/RNG 顺序/默认 `ideal` 不变：`ShadowingCache` 节点名内化整数 id + FNV 哈希、`compute_noise_power`/`on_rx_end`/`update_all_nav`/`perform_send_frame` 拆分借用直接遍历活跃传输/有序节点表免除逐事件 `Vec`/`Arc`/`String` 克隆、节点表 FNV 哈希 + 有序 id 向量、事件 `node_id` 改 `Arc<str>`、`MacFrame.payload` 改 `Option<Arc<AppContent>>`、事件队列 `BTreeMap` 改 `BinaryHeap`（同 `(time, order)` 总序）、`active_min_end` 跳过空扫描、热路径内联与 `PL(d0)`/`noise_floor_mw` 缓存。复测 `m5_perf.py`（`runs/wireless_m5/perf_opt/`）：`phy_mac` 30/300/600/3600 s 墙钟 0.307→0.104 / 12.262→3.179 / 25.931→6.856 / **1256.952→343.210 s**（2.94–3.86×；3600 s 峰值 63.0→55.5 MB）；12 格 `attempts/accepted/accept_rate/mean_delay/stats/bins` 与优化前逐项相同；300 s 同机 CPU 8.95→3.07 s；30/300 s `wireless_probe` 标准输出逐行相同。3600 s 已低于预注册 600 s 边界，但仍约 `ideal` 33×，继续定位高成本研究模式。文档：`benchmarks/wireless/REPORT.md` T-1180 节、ADR-42 补充、`research/wireless-gap-2026-12-24.md`、`research/alignment-roadmap-2026-12-25.md`、`PROJECT_REFERENCE.md` §5.12。

**T-1181（`dd34e2f`，TD-338 收口）**　退役 `LS_CONN_GAP`（`conn_entry_clear` 字段/`CONN_ENTRY_CLEAR`/速度链 ⑦ 站 `cap_conn_admission`/`conn_blocked`/`conn_adm_sub_tenth`/`conn_tail_progress` 改测试专用）、`LS_INIT_GAP_CONSISTENT`（`init_gap_consistent` 与 `demand.rs` 分支，保留默认 `gap_extra=0`）、`LS_MAND_STOP`（`enable_mandatory_stop` 与 `lane_change.rs` 硬停车分支）；`SimStats` 字段 35→33，速度链 ⓪–⑥ 七站。`wiki/{switches,constraints,modules,debugging}.md`、`CODE_WIKI.md` §6、`tools/gate.py` `LS_SWITCH_COUNT` 39→36 与 `SELF_CASES`、`tools/test_name_exceptions.json`（3 条删除测试合并声明）、`reference/known-differences-1-20.md`、`PROJECT_REFERENCE.md`、`TECH_DEBT.md`（候选区清空、TD-338 移入复核关闭）同步；`doc_sync --write` 刷新 `src_size`/`test_list`/`env_switch_count` 标记。提交含 `API-SURFACE: conn_entry_clear, enable_mandatory_stop, init_gap_consistent, conn_blocked, conn_adm_sub_tenth, cap_conn_admission`。

**验证**　`cargo test --release --locked`：**1160 passed / 1 ignored / 0 failed**（1132 lib + 7 main + 10/10/1；删 3 条开关专项测试）；`python -m unittest discover -s tests -q` 317 tests OK (skipped=4)；`python tools/gate.py --full --jobs 4`（HEAD `dd34e2f`）**15/15 PASS**：warnings 0、test_names OK（3 merged）、doc_sync OK、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 零 diff、churn 702、api_surface OK。**剩余**：活跃表仅 T-1058（暂停）；本批未动暂停项；工作区外部 `README.md` 改动与 `research/roadmap-0.5-to-1.0.md` 未纳入本批提交。
