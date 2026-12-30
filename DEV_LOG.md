# DEV_LOG —— liikesim-rs 开发记录

## 批次 349（2026-12-30）—— GUI 人工走查发现修复（T-1239–T-1241）

按 2026-12-30 GUI 人工走查记录与用户指示修复 W1/W2/W3；仅改 GUI crate（`gui/src/experiment.rs`、`gui/src/experiment/tests.rs`、`gui/src/road_editor.rs`、`gui/src/road_editor/ui.rs`），未改 `src/`、默认仿真路径、G1、协议、`LS_*`、场景目录或基准资产。

- **T-1239（W1，`465994a`）**：`summarize_attempt` 依据 `progress.jsonl` 最近 `run`/`task` 状态区分运行/排队/暂停/回放/校验/失败，`failed_task_error` 不再把运行期任务初始 `validation.ok=false` 当失败；真实失败保留原因。新增 2 项单测（六种历史状态夹具 + 无窗渲染历史行显示「运行」）。
- **T-1240（W2，`5e4535a`）**：场景模式禁用需求倍率、交互种子、需求种子与当前地图控件，切换进入场景模式清空当前地图并显示由 catalog 决定需求/种子的说明，切回 demands 模式恢复；既有互斥校验继续兜底。新增 2 项单测（模式切换与控件状态、无窗渲染说明与恢复）。
- **T-1241（W3，`1bb69fa`，用户定口径 a）**：接受保存经 `NetworkDoc` 规范 XML 全量重写；新增 `SAVE_CANONICAL_REWRITE_NOTICE` 在编辑面板常驻与保存前差异预览中明示未编辑字段数值文本可能归一化并补空默认属性。新增 1 项单测并验证面板与预览无窗渲染出现该提示。
- **验证**：`cargo test --manifest-path gui/Cargo.toml --release --locked` 469 passed + 2 main；`doc_sync --check`、`doc_standards_check --check`、`pool_cleanup_check --check` 通过；未运行 root 构建/仿真/Java（无 `src/` 与默认路径改动）。

## 批次 348（2026-12-30）—— 0.5.0 控制研究收尾结论（T-1238，零仿真）

用户指示做 0.5.0 收尾结论（零仿真，确认是否关闭第三阶段剩余协同控制并记录约束）。本轮只汇总既有归档与审计，不启动新仿真/Java/训练，不改 `src/`、默认标定、`LS_*`、协议或默认路径；新增 [0.5.0 收尾结论](research/control-research-0.5.0-conclusion-2026-12-30.md) 并同步路线图、README、`PROJECT_REFERENCE.md` §5.26、工单与日志。

- **结论**：0.5.0 控制研究按现有路线图与证据收尾——三阶段均未得到可重复稳定工程收益（第一阶段形成/消散脉冲成本上升且 Java 基准不可比；第二阶段 65/65 格无候选收益、反馈四场 `exit_guard`、脉冲全 `no_gain`；第三阶段逐车 VSL/分路段/匝道流量控制三项均 `no_engineering_benefit`，已有权限审计 63 组无窄正区域）；第三阶段第 4 项 VSL 与匝道协同控制因第 2/3 项均无单独收益、前置条件未满足而**不启动并随 0.5.0 关闭**；T-1058 保持暂停（恢复 6 条条件仅总成本定义满足）；TD-356/TD-357 维持候选且前置不成立。
- **记录约束**：未来任何控制研究重启需新独立 ADR 与用户批准，一次一种机制、Rust `ideal`、默认/G1 不变；冻结预注册与未见样本独立配对；总成本 CI 下界 >1%、逐场出口损失 ≤2%、可测交通响应、决策时仅用已知状态；协同控制额外要求 VSL 与匝道两种变体各自先通过独立预注册测试并显示可用收益；T-1058 须补齐路线图 6 条条件并处理 TD-357 偏差尺度。
- **验证**：`python scripts/doc_sync.py --check`、`python scripts/doc_standards_check.py --check`、`python scripts/pool_cleanup_check.py` 通过；零仿真/零代码改动，未运行 Java、RL 或 Rust 构建（纯文档维护按受影响范围验证）。

## 批次 347（2026-12-30）—— 匝道流量控制确认矩阵（ADR-51，T-1237）

用户 2026-12-30 在交接后指示继续第三阶段剩余候选（匝道流量控制；VSL+匝道协同按路线图条件暂不启动），按既有协议 `setLaneOpen` 独立 ADR 执行（ADR-51 限定范围：仅 Rust `ideal`、不改 `src/`/标定/`LS_*`/协议/训练、不跑 Java）。预注册、观察器、驱动与单测在接触 dev/确认种子前冻结；未新增环境开关或协议字段，G1 默认路径未改。

- **预注册与实现**：[预注册](benchmarks/vsl/ramp_control/PREREGISTRATION.md)、驱动 [run.py](benchmarks/vsl/ramp_control/run.py)、观察器 [vsl_ramp_matrix.rs](examples/vsl_ramp_matrix.rs)、单测 [test_vsl_ramp_matrix.py](tests/test_vsl_ramp_matrix.py)、可行性评估 [ramp-control-feasibility-2026-12-30.md](research/ramp-control-feasibility-2026-12-30.md)。复用 `demand_structure/profiles.py` 四个 highM 需求结构与派生网；4 场景 × 5 对新种子（66101..66105 / 76101..76105）× 3 臂（`fixed108`/`shared_vsl`/`ramp_gate`）= 60 格；开环 120 s 窗口（stagger 1200、ramp_pulse 1500、rapid_fall 1800、multi_cycle 900），闸门臂经 `lane_api::dispatch("setLaneOpen", ...)` 只写匝道入口 `(5,1)` 4 个「关 27 s / 开 3 s」周期，不写 RSU/共享表，每次写入经 `getSingleLaneInfo` 的 `isOpen` 回读校验；共享臂沿用 60 km/h 120 s 脉冲。
- **开发样本**：3 对新种子 36 格（`runs/ramp_dev/`）全部通过守恒/到达/先验 traffic/共享表不变/闸门重放校验，`--check` 离线重算通过；闸门臂四场 `stagger inconclusive`、`ramp_pulse no_gain`、`rapid_fall no_gain`、`multi_cycle inconclusive`，机制对比 `rapid_fall ramp_better`、其余 `inconclusive`——只验观察器/驱动，不进确认统计。
- **确认矩阵**：60 格（`runs/ramp_v1/`）全部有效、无重跑/补种子，输入指纹前后一致，`--check` 通过。总判定 **`no_engineering_benefit`**：闸门臂 vs 恒 108 四场全 `no_gain`（gain% 均值 −0.22% 至 +0.66%，最大出口损失 0.49% <2%）；相对 `shared_vsl` 主比较 stagger ΔC −17,220.5 [−27,709.3,−6,731.8]、ramp_pulse −21,967.8 [−33,491.5,−10,444.1]、multi_cycle −18,073.2 [−26,515.8,−9,630.6]（均 `ramp_better`），rapid_fall −7,618.4 [−17,676.1,+2,439.3]（`inconclusive`）；三场 `ramp_better` 源于共享 VSL 相对恒 108 增加成本（shared_vsl gain% −0.51% 至 −3.47%），而非闸门臂优于恒 108。闸门动作可测：动作窗 4 窗关闭 1,080 tick、每格总写入 9 次、ramp 入网 33.6–46.0→8.0 辆/格、控制区均速 28.8–39.6→33.9–71.2 km/h；ramp 入口等待增加与主路等待减少几乎相抵。报告见 [REPORT.md](benchmarks/vsl/ramp_control/REPORT.md)。
- **边界**：结论只适用于 4 个 highM 需求结构、5 对新种子、该开环 4×（关 27 s/开 3 s）闸门规则、目标 `(5,1)` 与 `LS_DEMAND_STACK` 关闭的 Rust `ideal` 语义；`setLaneOpen` 是入口车道开闭而非逐车计量放行 API；不外推到其他规则/周期/目标、闭环策略、逐车计量、无线模式、Java 或长期 `LS_*`；VSL 与匝道协同控制未启动。
- **验证**：`python -m unittest discover -s tests -p "test_*.py"` **433 passed（skipped 4）**（新增 7 项闸门矩阵单测）；`doc_sync --check`/`doc_standards_check`/`pool_cleanup_check` 通过；`cargo build --release --locked --example vsl_ramp_matrix` 与示例测试通过；未运行 Java、RL 训练或发布。`python tools/gate.py --full --jobs 4` 15/15 PASS（warnings 0、Rust tests 1173 passed / 1 ignored、G1 `447232A8…AB920EAB` / 89,437,420 B、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 空、churn +102/−5）。
