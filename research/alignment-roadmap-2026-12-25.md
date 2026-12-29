# 对齐原版能力与训练吞吐路线图（2026-12-25）

- 基线：`52c53f6`（2026-12-25）
- 状态：规划文档（用户已拍板四项，见 §0）；实施工单已录入 `TO-TICKETS.md` 活跃表（T-1043–T-1054）。
- 关联决策：ADR-11（维持 6/8 终态）、ADR-12（取消不做 GUI）、ADR-32（本路线图）、ADR-25–ADR-31（实验/无线）。
- 输入：[PROJECT_REFERENCE.md](../PROJECT_REFERENCE.md) §2/§4/§5.6、[known-differences.md](../reference/known-differences.md)、[gui-gap-and-roadmap-2026-12-21.md](gui-gap-and-roadmap-2026-12-21.md)、[gui-topology-decision.md](gui-topology-decision.md)、[experiment-readiness-2026-12-24.md](experiment-readiness-2026-12-24.md)、[paired benchmark REPORT](../benchmarks/2026-12-17-paired/REPORT.md)。

## 0. 已拍板与不变量

用户 2026-12-25 拍板：

1. **ADR-11 维持 6/8 终态**：不重锚带、不换标定哲学、不追 `mean_vehicle_count` / e2e `mean_reward`；本路线图不做精度攻关。
2. **保持 `Cargo.*` 零 diff**：不新增第三方依赖；需要新依赖的能力（如图片解码/XLS）不进入本轮，若将来要做须单独立项并先改此政策。
3. **优先仿真/编辑器/实验核心**：外部 HTTP、SUMO、软件激活、专有信号控制机等按价值取舍，不盲目照搬。
4. **“极大提升”= 训练吞吐 / 并行 episode**：固定基准必须覆盖单步、单回合、N 路并行吞吐、内存、GUI 帧率；先测基线再定目标倍数。

硬不变量：socket 协议 68/68 不回归；默认路径 G1 逐字节（`447232A8…920EAB` / 89,437,420 B）；`gate --full`、`proto_smoke` 211/211、`corpora` 7/7；默认确定性（sd = 0）；无新增 `^warning:`；文档三道门禁。

## 1. 能力矩阵（已实现 / 部分 / 未做 / 不实现）

状态定义：**已实现** = 有代码、测试与入口；**部分** = 有主链但存在明确缺口；**未做** = 已识别但未立项/未写码；**不实现** = 当前产品/政策裁决不做（非遗漏）。

| 领域 | 项 | 状态 | 说明 / 证据 |
|---|---|---|---|
| 协议/服务 | socket 协议 68/68 条命令 | 已实现 | 含 11 条 legacy；`proto_smoke` 211 项断言 |
| 协议/服务 | 默认确定性 / G1 | 已实现 | 同输入同参数逐字节；`gate --full` 的 g1 段 |
| 协议/服务 | 命令边缘语义 / 错误串 / 输出格式 | 部分 | 无缺命令；差异见 `PROJECT_REFERENCE.md` §4 #1–#65 |
| 仿真核心 | 跟驰/换道/合流/信号/VSL/NMV | 已实现 | M1–M6 主链；NMV 运行时与 socket 5 条已接 |
| 仿真核心 | 无线通信 | 部分 | 默认 Ideal；`phy`（M2）与 `phy_mac`（M3）已实现；M4 范围决策已收口（路由/单播/OLSR 控制帧/编码不实现，见 ADR-42）；M5 三项已执行（T-1177–T-1179：`phy_mac` 300 s 分箱差 ≤2.34 pp、3600 s 观测/奖励验证、全回合成本边界），T-1180 优化后 3600 s 343 s（原 1257 s） |
| 仿真核心 | 行人 | 部分 | socket 外部行人状态表已实现；`pedInfos/pedInputs` 等内部行人输入不被仿真核消费；车辆不让行等见 #35 |
| 仿真核心 | 验收精度 | 已知 6/8 | 轨迹 6/7（`mean_vehicle_count` ✗）、e2e ✗；ADR-11 维持终态 |
| 仿真核心 | 已知差异 #1–#65 | 部分/有意偏离 | 完整清单见 `PROJECT_REFERENCE.md` §4 与 `reference/known-differences*.md` |
| GUI/查看器 | 查看、播放、倍速、运行控制 | 已实现 | 0.5–60x；障碍物/行人/RSU/采集点/车道覆盖/编号/比例尺；检查器五类目标 |
| GUI/查看器 | 结果分析 | 已实现 | 9 张全局图 + 3 张周期图、CSV/SVG/PNG、自动刷新、过期守卫；#41 残留步后口径差 |
| GUI/编辑器 | XML 表编辑（车辆输入/路径/采集点/信号配时/RSU/绿化带/断面/排队/期望速度/行人区/斑马线/干线/无人机/NMV） | 已实现 | 表族生成 + 撤销/重做/差异预览/保存校验/草稿关闭确认/会话持久化 |
| GUI/编辑器 | 路段/车道字段覆盖 | 部分 | 路段 22 属性当前可改 6 个 + `geom/length/laneNum`；车道 30 属性当前可改 11 个；`upNodeId/downNodeId` 只读 |
| GUI/编辑器 | 拓扑编辑（新增/删除路段、节点拖拽联动、rd/ramp 重建） | 未做 | 决策文档已出（`gui-topology-decision.md`）；`add_route`/`remove_route`/`move_node_linked` 均无实现 |
| GUI/编辑器 | 节点连接器生成 / 信号灯头 / PhaseStateEdit / 配时计算 | 未做/按价值取舍 | 静态信号配时表已做；独立信号灯头/相位状态/控制机/配时计算/时段划分未做 |
| GUI/编辑器 | 画布交互（绿化带/断面/斑马线绘制、框选；车辆路径标记增强） | 部分 | 车辆路径标记拖拽/右键删除、右键新增 RSU 已做（T-941A）；绿化带/断面/斑马线画布绘制未做 |
| GUI/编辑器 | 加密/解密对话框 | 已实现 | `gui/src/netfile.rs`，同目录输出 `-encrypt.xml` / `-decrypt.xml` |
| GUI/编辑器 | 背景图片 `imageviews` | 不实现 | 需图片解码依赖，与 `Cargo.*` 零 diff 政策冲突；`NetworkDoc` 原样保留段 |
| GUI/实验 | 实验任务面板 | 部分 | highM 固定限速实验、三段执行 sweep→replay→analyze、attempt 续号、种子传递已做；模板固定 highM，打开的地图不会自动成为实验输入；任意路网接入未做 |
| GUI/工程 | 发布包 / CI | 部分 | GUI 独立包与 debug/release 测试、无窗基准已做；CI 无真实窗口/GPU job，真实窗口由本地 `gui_smoke_check.py` 复验 |
| 实验/训练 | 固定限速实验、场景库、回放、完整旅行成本与配对统计 | 已实现 | T-971–T-979 / ADR-25–29；含场景划分、逐车诊断、策略接口、守恒与配对 |
| 实验/训练 | 多场景 RL、独立评价与训练方法复验 | 未做/未证明 | DQN 100 回合最终策略 = 恒 108；多场景 RL 与独立评价仍是后续方向 |
| 插件/工具 | 信号配时 XML 导入/导出 | 已实现 | 真实格式样例 + 导入/导出/撤销接线；仅静态 XML，不改运行期当前信号 |
| 插件/工具 | 信号控制机、配时计算、时段划分、双向绿波、SUMO 导出、测试碰撞、浏览器预览、软件激活 | 不实现/按价值取舍 | 依赖原版专有工具链或外部 SUMO；用户拍板不盲目照搬 |
| 插件/工具 | 路段类型（外部 HTTP）、冲突区域（派生数据）、独立车型模板/全局车型参数配置、V2X 开关、仿真设置模型选择 | 不实现（当前裁决） | 外部服务/派生数据/全局配置/原版空转/内核只有 Krauss+LC2013；不伪造无效果 UI |
| 性能 | 固定基准（单步/单回合/N 路并行/内存/GUI 帧率） | 部分/待建 | 单步与单回合有历史实测；N 路并行、内存、GUI 帧率尚无固定基准脚本/报告（T-1043） |

## 2. 关键差距与优先级

1. **训练吞吐**（最高 ROI）：端到端 42.5 s 中约 80% 是 Python/窗口开销；Rust 服务端步耗时已 0.2–0.29 ms。优先做并行 episode runner，再做服务端热点优化；原生/低开销客户端路径先做 spike 评估。
2. **GUI 拓扑与编辑**：拓扑交互（新增/删除路段、节点拖拽联动、rd/ramp 重建）是 GUI 与原版最大的功能差距；先拍板 `gui-topology-decision.md` §7 的删除策略/节点联动/rd-ramp 问题，再拆主库与 GUI 两票。
3. **实验平台**：解除 highM 固定模板、支持任意路网/场景；补多场景 RL 与独立评价，避免把单场景/单随机源结果外推。
4. **行为/协议细节**：已知差异 #1–#65 按用户可见度排序；优先结果文件/输出格式/行人/协议边缘，保留原版缺陷不照抄与有意标定差异；ADR-11 不重开。
5. **工程**：真实窗口 CI/发布回归、性能报告入库；不把性能基线写进阻断门禁（避免 Goodhart/机器抖动）。

## 3. 固定基准（T-1043 已实测，结果见 `benchmarks/alignment/BASELINE.md`）

基准纪律：同机同路网同参数、每次全新进程、记录 commit + 二进制 SHA256、默认无 `LS_*`；性能对比用交替顺序、多次运行取中位/范围；禁止跨时段直接比较墙钟；性能改动不得破坏 G1/确定性/协议/语料。

| 指标 | 定义 | 基线（T-1043 实测） |
|---|---|---|
| 单步 | `simulation_steps.csv` 的 step 耗时 p50/p95/p99/max；36,000 步合计 | 见 [BASELINE.md](../benchmarks/alignment/BASELINE.md) |
| 单回合 | `episodes.csv.wall_seconds`，3600 s 仿真、`--max_episode 1` | 见 BASELINE.md |
| N 路并行吞吐 | N=1/2/4/8 独立服务进程/端口，固定时长内的 episodes/hour、墙钟、CPU、每回合确定性 | 见 BASELINE.md |
| 内存 | 服务端/训练程序/组合 WorkingSet 峰值（含 venv 子进程）；GUI 进程峰值 | 见 BASELINE.md |
| GUI 帧率 | `gui_smoke_check.py` 真实窗口 avg_fps + 无窗 egui 布局 bench | 见 BASELINE.md |
| 正确性护栏 | `gate --full`、`proto_smoke`、`corpora`、G1、确定性 | 14/14 PASS、211/211、7/7、`447232A8…920EAB` / 89,437,420 B、sd = 0 |

## 4. 开发路径与工单

| 阶段 | 工单 | 目标 / 验收要点 | 依赖 |
|---|---|---|---|
| 0 规划 | T-1042（本批已完成） | 本路线图 + ADR-32 + TO-TICKETS 拆分 | — |
| 1 性能/吞吐 | T-1043（已完成） | 固定基准脚本与报告（五指标 + 正确性护栏）；能力矩阵复核；不承诺未测倍数 | — |
| 1 | T-1044（已完成） | 服务端热路径剖析与优化；单步/单回合改善；G1、确定性、协议/语料不回归 | T-1043 |
| 1 | T-1045（已完成） | 并行 episode 训练 runner（多端口/多实例、结果聚合、失败清理、每回合确定性）；吞吐扩展效率验收 | T-1043；核心目标 |
| 1 | T-1046（已完成） | 训练侧低开销路径 spike（原生/优化客户端/批量接口）；结论：暂不实现 native/batch，优先并行；若允许改训练程序优先优化 Python BSM 解析；见 `benchmarks/alignment/T1046.md` | T-1043、T-1045 |
| 2 GUI/编辑器 | T-1047（已完成） | 主库拓扑编辑：`add_route`、`remove_route(DeletePolicy)`、`move_node_linked`（含引用校验/失败原子/测试）；rd/ramp 先只读阻断；§7 五项已按推荐拍板 | topology §7 已拍板；与 T-1048 串行 |
| 2 | T-1048（已完成） | GUI 拓扑编辑：新增/删除路段、节点拖拽、级联确认、撤销/重做、保存重载闭环 | T-1047 |
| 2 | T-1049（已完成） | 编辑器 route/lane 字段补全；节点连接器生成 T-1059、PhaseState 只读预览 T-1060、信号灯头派生只读表 T-1062 已完成；节点框选高亮 T-1061、批量拖拽 T-1063 已完成；画布绘制新路段拆 T-1064 | T-1048 后避免 `road_editor.rs` 冲突 |
| 2 | T-1050（已完成） | 查看器 NMV 分色与检查器；RSU 精确坐标 T-1056 已完成、NMV 轨迹 T-1057 已完成；背景图保持不实现（零 diff） | — |
| 3 实验/训练 | T-1051（已完成，缩小范围） | 当前地图+多场景实验模板（net_path 仅 demands=[100]、catalog 场景）；任意路网通用缩放后续另立 ADR/票 | T-1043（基准） |
| 3 | T-1052（已完成，缩小范围） | 多场景独立评价（`scenario_eval.py`；fixed108/feedback）；多场景 RL/训练方法复验拆 T-1058；不把单场景/单随机源结果外推 | T-1051、T-978/T-979 |
| 4 行为对齐 | T-1053（已完成） | 已知差异 #1–#65 处置矩阵（`research/known-differences-disposition-2026-12-26.md`）；本轮无安全高价值默认修复，ADR-11 维持 6/8 | 与 T-1044 共享 `src/sim` 时串行 |
| 5 工程/发布 | T-1054（已完成） | 性能报告入库（`benchmarks/alignment/T1054.md`）+ 本地真实窗口 GUI 冒烟；CI 真实窗口 job 未做（runner 桌面能力未证） | GUI 改动完成后 |

不进入本轮工单（当前政策/裁决）：背景图片 `imageviews`（零 diff 阻塞）、外部 HTTP 路段类型、冲突区域、独立车型模板/全局配置、V2X 空转开关、仿真设置模型选择、专有信号控制机/配时计算/绿波/SUMO/激活等（按价值取舍，单独立项才做）。

## 5. 风险与边界

- **客户端瓶颈**：单回合 e2e 的地板约 30 s 来自外部训练程序/窗口开销；并行吞吐是最大可控杠杆；原生/低开销路径会偏离“零改动训练程序”兼容层，必须并存而非替换。
- **并行资源**：N 路扩展受 CPU/内存限制；需测 CPU 饱和、端口隔离、输出目录隔离与失败清理，不能把墙钟抖动当收益。
- **拓扑决策**：删除路段默认阻断/级联、节点联动 `z`、`rd/ramp` 是否重建仍是用户开放问题；未拍板前不写码。
- **已知差异**：不照抄原版崩溃/内存泄漏/随机性；`LS_*` 偏离按规矩登记；ADR-11 维持，不把 8/8 混入本路线图。
- **零依赖政策**：背景图片、XLS 等能力受 `Cargo.*` 零 diff 限制；若将来放宽，先改 ADR/政策再立项。
- **文件冲突**：`gui/src/road_editor.rs` 被 T-1047–T-1049 共用、`src/sim` 被 T-1044/T-1053 共用；并行时必须串行或独立 worktree + 合并仲裁。
- **度量纪律**：性能目标在 T-1043 基线之后设定；不把性能数字做成单一 KPI；每次改动必须通过正确性护栏。

## 6. 参考

- [PROJECT_REFERENCE.md](../PROJECT_REFERENCE.md) §2（验收）、§4（已知差异索引）、§5.6（配对基准）
- [known-differences.md](../reference/known-differences.md)、[known-differences-1-20.md](../reference/known-differences-1-20.md)
- [gui-gap-and-roadmap-2026-12-21.md](gui-gap-and-roadmap-2026-12-21.md)、[gui-topology-decision.md](gui-topology-decision.md)
- [experiment-readiness-2026-12-24.md](experiment-readiness-2026-12-24.md)、[benchmarks/vsl/REPORT.md](../benchmarks/vsl/REPORT.md)
- [benchmarks/2026-12-17-paired/REPORT.md](../benchmarks/2026-12-17-paired/REPORT.md)
