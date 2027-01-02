# LiikeSim-rust

LiikeSim-rust 用 Rust 重写了 LiikeSim（`com.nj.simapp`）微观交通仿真引擎，兼容原版 socket 协议，现有训练程序可直接接入。

## 当前状态

<!-- 仅在重要里程碑完成时更新本节。日常进度见工单。 -->
**1.1.1 · 帮助菜单与随包手册。** 当前发行版为 1.1.1。1.1.1 在 1.1.0 之上给图形版加了顶栏「帮助」菜单，可直接打开图形版手册与使用说明；92 KB 图文手册、12 张截图与架构图随图形版包和研究包提供；OSM 导入器及其依赖补进研究包，包内 SUMO 转换器恢复可用。1.1.0 在 1.0.5 之上把外部路网接进来：新增 OSM 与 SUMO `net.xml` 两个窄转换器（含双向、OD 路由、信号两相位、可选采集点与 RSU），把原版 jar 的五份示例网入库，让 per-network profile 打通非 highM 路网的实验驱动，补上 [GUI 图文手册](wiki/gui-guide.md)（13 章 + 12 张截图 + 快捷键与术语附录），并修掉路网编辑器「注释含 `--` 能打开却永远存不了」的死锁与 `traj_diag` 的崩溃路径。1.0.5 在 1.0.1 之上接入任意路网需求编辑与实验模板，修复两轮 GUI 走查发现的问题与路网装载期的崩溃，并首次随包附[后来者指南](HANDOFF.md)；0.5.0 控制研究已收尾（三阶段均未形成稳定收益，第三阶段协同控制按前置关闭，见[收尾结论](research/control-research-0.5.0-conclusion-2026-12-30.md)），0.6.0 实验平台已初步实现，0.7.0 已完成[路线图](research/roadmap-0.5-to-1.0.md)列出的五类合成路网样本验证；1.0.0 稳定交付检查表与候选包验收见[验收记录](research/delivery-acceptance-2026-12-30.md)。

- **模型验证**　仅 highM 有[轨迹验收标准](PROJECT_REFERENCE.md)。第二张路网 [ramp_merging 跨引擎验证](benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V4.md)支持三档固定限速的响应方向与排序一致，数值等价性未验证。highM [动态限速响应小矩阵 v2](benchmarks/vsl/dynamic_response/v2/REPORT.md)中两侧方向、恢复与排序一致（`supported`，v1 n=3 的 `conflict` 为历史），数值等价性未验证。
- **合成路网**　[多入口多出口高速](benchmarks/model_validation/MULTI_IO_REPORT.md)、[连续合流与分流](benchmarks/model_validation/CONSECUTIVE_MERGE_DIVERGE_REPORT.md)、[瓶颈车道缩减与临时封闭](benchmarks/model_validation/BOTTLENECK_LANE_REPORT.md)、[单个信号交叉口](benchmarks/model_validation/SIGNAL_INTERSECTION_REPORT.md)和[多交叉口协调控制](benchmarks/model_validation/SIGNAL_CORRIDOR_REPORT.md)已核对加载、守恒、特有行为、控制响应与跨引擎差异。双路口样本中，两引擎均可用协议错开放行并恢复同步。下游 XML `offset=10` 时，两端均在第 11 秒切回相位 1。结论限于这些样本，未验证数值等价性。
- **0.7.0 预注册**　五类合成路网的独立 profile、输入指纹和验收判据见[预注册 v1](benchmarks/model_validation/synthetic/v1/PLAN.md)。`python benchmarks/model_validation/synthetic/v1/check.py --check` 只读校验五份配置、canonical 网络、采样代码和偏移派生网，不启动正式矩阵。基于只读 v1 profile 的[正式矩阵执行器](benchmarks/model_validation/synthetic/matrix/PLAN.md)已完成 [Rust-only smoke](benchmarks/model_validation/synthetic/matrix/SMOKE_RUST_REPORT.md) 与 [formal 正式矩阵](benchmarks/model_validation/synthetic/matrix/FORMAL_REPORT.md)（Rust + Java `r1..r3`，44 会话）。v1 的 `signalized_intersection` 结果保持 `invalid`，其独立 [v2 预注册](benchmarks/model_validation/synthetic/v2/PLAN.md)在 Rust-only 预研和 12 会话 formal（Java `r1..r5`）中判定 `supported`，报告见 [FORMAL_V2_REPORT.md](benchmarks/model_validation/synthetic/matrix/FORMAL_V2_REPORT.md)。v3 只提高双向需求至 `volume=45`，Rust-only smoke 与 12 会话 formal 均通过并判定 `supported`，报告见 [FORMAL_V3_REPORT.md](benchmarks/model_validation/synthetic/matrix/FORMAL_V3_REPORT.md)。[v4 非对称需求](benchmarks/model_validation/synthetic/matrix/FORMAL_V4_REPORT.md)保持名义总量 90，将东西向与南北向输入改为 60/30。12 个会话全部清空，控制响应方向判定为 `supported`。[v5 恢复窗对齐](benchmarks/model_validation/synthetic/matrix/FORMAL_V5_REPORT.md)只将恢复窗改到恢复后首个东西向绿灯相位 `(205,220]`，12 个会话全部清空并判定 `supported`，恢复窗内控制臂记录到东西向穿越与出口样本。TD-346/347 的独立新版 [v6 多入口分组观测](benchmarks/model_validation/synthetic/v6/PLAN.md)与 [v7 双路口逐周期恢复](benchmarks/model_validation/synthetic/v7/PLAN.md)已完成 Rust-only smoke 与正式矩阵（[v6 报告](benchmarks/model_validation/synthetic/matrix/FORMAL_V6_REPORT.md)、[v7 报告](benchmarks/model_validation/synthetic/matrix/FORMAL_V7_REPORT.md)），均判定 `supported`。
- **限速策略与控制研究**　[原反馈](benchmarks/vsl/FORMAL_RESULTS.md)、[限幅反馈](benchmarks/vsl/strategy_pilot/floor90/REPORT.md)、[峰前短时限速](benchmarks/vsl/strategy_pilot/prepeak/REPORT.md)与[策略可辨识性 pilot](benchmarks/vsl/strategy_identification_v1_1/REPORT.md)均未稳定胜过固定 108 km/h；120% 需求持续拥堵下[短时 60 km/h 跨引擎对拍](benchmarks/vsl/congestion/flow120/REPORT.md)的出口损失方向 `supported`（Java 组差 −7.8 辆，95% CI [−9.734, −5.866]；Rust 配对 −1 至 −8 辆），只判方向、不声称幅度等价。0.5.0 第一阶段[四状态与形成/消散响应](benchmarks/vsl/congestion/states/REPORT.md)与第二阶段[需求时间结构](benchmarks/vsl/demand_structure/REPORT.md)均未形成稳定收益；第三阶段逐车 VSL [确认矩阵](benchmarks/vsl/per_vehicle_vsl/REPORT.md)（ADR-43，Rust `ideal`）判定 `no_engineering_benefit`（逐车四场 `no_gain`、相对共享增量四场 `inconclusive`），分路段差异化限速[确认矩阵](benchmarks/vsl/segment_vsl/REPORT.md)（ADR-50，Rust `ideal`）判定 `no_engineering_benefit`（分路段四场 `no_gain`、相对共享三场 `segment_better` 但优势来自共享成本增加），匝道流量控制[确认矩阵](benchmarks/vsl/ramp_control/REPORT.md)（ADR-51，Rust `ideal`）判定 `no_engineering_benefit`（闸门四场 `no_gain`、相对共享三场 `ramp_better` 但优势来自共享成本增加），VSL 与匝道协同控制按路线图前置未启动并随 0.5.0 收尾关闭（见[收尾结论](research/control-research-0.5.0-conclusion-2026-12-30.md)）。已有归档的[现有权限收益机会审计](benchmarks/vsl/EXISTING_PERMISSIONS_AUDIT.md)未找到窄正区域（TD-358 关闭），[偏差量级预分析](benchmarks/vsl/DEVIATION_SCALE_PREANALYSIS.md)显示已知偏差与已归档策略效应同量级（TD-357 仍为候选）。
- **实验平台**　0.6.0 初步完成时空分析、双实验同步回放、场景管理、实验断点续跑与对比报告（详见 [DEV_LOG](DEV_LOG.md) 批次 318–326）；体验缺口按[走查盲区审计](research/gui-walkthrough-blindspot-audit-2026-12-31.md)处理，高、中与中低优先级项已在批次 356/357 修复，剩余 11 条【低】项未立项。
- **暂缓事项**　按 [ADR-11](reference/adr-1-12.md) 保持默认标定（跨路网与合成路网验证同样不重调参数）。[多场景强化学习训练复验](TO-TICKETS.md#活跃工单)仍暂停。

> 原版 Java 程序、JAR、训练程序为外部资产，不在本仓库内；仓库 `networks/` 仅保存十四份路网文件（七份 canonical 主路网、五份原版示例网、两份信号交叉口需求变体）与索引（其余测试路网 fixture 在 `tools/golden/` 与 `src/network_edit/testdata/`）。

## 背景

- 原版 LiikeSim 是 Java/JavaFX 的微观交通仿真。本实现以原版行为为对照，优先复刻**机理**（跟驰、换道、合流、信号、VSL、无线通信等），而非只对齐单点数值。
- 功能口径：**完整实现功能集**。
- 默认构建是**确定性**的（同输入同参数可逐字节复现），便于回归验证与对照实验。

## 包含内容

- **仿真服务 `liikesim-rs`**：TCP 单行 JSON 协议（默认端口 7000），实现全部 68 条命令（含 11 条 legacy）；支持服务运行、轨迹导出、诊断与无窗使用。
- **独立 GUI `gui/`**：路网查看与播放、运行期控制、结果分析与时空分析（速度时空图、排队与入口积压）、图表/CSV 导出、路网编辑与实验任务（基于 `egui` 的独立 crate）。
- **验证与诊断**：`tools/` 提供协议冒烟、语料对拍、模型验证、性能与诊断工具；`tests/` 为 Python 回归；`benchmarks/` 保存可复现基准与报告。
- **主路网副本**：`networks/` 放 canonical 主路网与合成研究派生网（含 highM、ramp_merging、multi_entry_exit_highway、consecutive_merge_diverge_highway、bottleneck_lane_highway、signalized_intersection、signalized_intersection_high_demand、signalized_intersection_asymmetric、signal_corridor）、原版 jar 的五份示例网（`orig_*`）与索引，不搬动既有 fixture。
- **技术文档**：协议、模块、约束、开关、数据格式与测试口径见 `CODE_WIKI.md` 与 `wiki/`；验收标准、当前状态与决策见 `PROJECT_REFERENCE.md`。

## 验收与性能基准

- socket 协议 **68/68** 条命令已实现（含 legacy 命令）。
- 八项验收口径 **6/8**：轨迹 7 项 **6/7**（唯一未进带项为 `mean_vehicle_count`）；端到端 `mean_reward` 一项按 ADR-11 冻结。逐项当前值、目标带与说明以 `PROJECT_REFERENCE.md` §2.2 为准。
- 默认基线指纹：G1 轨迹 `447232A8…AB920EAB` / **89,437,420 B**（权威值见 `PROJECT_REFERENCE.md` §2.3）。
- 性能参考：受控配对基准（3 对交替、3600 s 单回合）Rust 中位约 **42.5 s**，原版约 **2231.9 s**（中位约 **52.5×**）；详见 `benchmarks/2026-12-17-paired/REPORT.md`。

## 快速开始

第一次使用图形版，请看 [GUI 图文手册](wiki/gui-guide.md) 和 [项目架构与实验能力图](wiki/liikesim-architecture.svg)。图形版包与研究包里也带这份手册，顶栏「帮助」菜单可直接打开。第 01 章带你运行样例并导出 CSV。已有研究包和 Python 3.12 时，可直接按第 11 章运行匝道合流实验。

学生与第一次接手的人先读 [HANDOFF.md](HANDOFF.md)。它说明三个发行包怎么选、第一回合怎么跑、哪些资产在仓库之外、哪些东西不能动。下面是从源码构建的路径。

前置：Rust（edition 2024）与 Cargo；Python 3.12（工具与打包脚本，仅用标准库）。

```powershell
# 编译与测试
cargo build --release
cargo test --release

# 启动 socket 仿真服务
.\target\release\liikesim-rs.exe serve --net <路网.xml> --dt 0.1 --port 7000

# 另开终端运行原训练程序（参数与原版一致；路径与参数按本机训练程序说明）
python main.py --mode baseline --net <路网.xml> --simulator_dir <仿真目录> ...
```

```powershell
# 独立 GUI（在 gui/ 子目录构建）
cd gui
cargo build --release --locked
.\target\release\liikesim-gui.exe --net ..\runs\highM_decoded.xml
```

完整验证：`python tools/gate.py --full`。新克隆没有完整的 `runs/`，先按 [HANDOFF.md](HANDOFF.md) 第 6 节放回两个门禁输入，并给命令加 `--skip-runs-refs`；本地两套 Cargo 测试入口（根 crate + GUI）：`python tools/local_verify.py`（`--gui-debug` 追加 GUI debug）；只检查文档一致性：`python scripts/doc_sync.py --check`。

验证与诊断工具按「日常入口 / 兼容对拍 / 历史复验」分层索引：见 `wiki/tools.md` 顶部〈使用导航〉。

## 跨路网实验通用化（V0.4.0）

研究包的运行、复核范围和依赖见[使用说明](scripts/research_usage.md)。在 Windows 仓库根执行 `python scripts/package_research.py --out dist/<版本>`，向一个**尚不存在**的目录生成三个 ZIP（脚本拒绝覆盖已有目录，重打请换目录名）。开发工作区可用 `LIIKESIM_EXPERIMENT_ROOT` 指定可信仓库绝对路径。原 highM 动态响应 v2 的严格校验保留，另可用 `python -m benchmarks.experiments.research v2-offline runs/dynamic_response_v2` 仅复算已有样本，不校验原程序。

- **一条命令入口**：`python -m benchmarks.experiments.cli smoke --out <输出目录>` 运行单个 Rust 单元并产出可复现报告（`report.md` / `report.json` / `metrics_by_run.csv` 与 `manifest.json`）。它是快速运行态验证，`manifest.json` 标 `formal_matrix: false`、`verdict` 预期 `invalid`，**不是**正式矩阵判定。
- **formal 全矩阵**：`python -m benchmarks.experiments.cli formal --out <输出目录> --confirm-formal`（默认加载 v4 预注册；`--profile v3`/`v2` 可复跑冻结历史），支持输入指纹先落盘、拒绝覆盖、断点续跑与失败保留；**正式矩阵须用户明确授权**，`formal` 不进入 `gate --full`。v2 已运行且 `verdict=invalid`（T-1145）；v3 已运行且 `verdict=partial`（T-1147）；v4 已运行且 `verdict=supported`（T-1149）。
- 预注册与口径：[v4 计划](benchmarks/model_validation/ramp_cross_engine/RAMP_CROSS_ENGINE_PLAN_V4.md)、[v4 预注册](benchmarks/model_validation/ramp_cross_engine/preregistration_v4.json)、[v4 报告](benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V4.md)、[v3 预注册](benchmarks/model_validation/ramp_cross_engine/preregistration_v3.json)、[v3 报告](benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V3.md)、[v2 预注册](benchmarks/model_validation/ramp_cross_engine/preregistration_v2.json)（冻结历史）、[V0.4.0 路线图](research/v040-cross-network-experiment-roadmap-2026-12-27.md)。报告只按预注册判定方向/排序一致性，不声称数值等价或 7 项轨迹验收。

## 范围与边界

- 默认 7 项轨迹验收带只针对 `runs/highM_decoded.xml`；其他/合成路网只做可复现性与边界对照，不作准确度声称。
- GUI 为独立实现，不复刻原版 JavaFX 界面的每个控件；部分拓扑编辑能力仍在演进（见 `research/gui-topology-decision.md`）。
- 训练程序与原版 JAR 需自备，不在仓库内；`networks/` 只保存那十四份路网副本（来源与哈希见索引），其余路网需自备。

## 技术栈

| 部分 | 选择 |
|---|---|
| 仿真服务 | Rust 2024；`quick-xml`、`serde`/`serde_json`、`std::net`（无异步运行时） |
| GUI | 独立 `gui/` crate：`eframe`/`egui`（glow）、`egui_plot` |
| 协议 | TCP 单行 JSON：`{"clientRequestFunction": …, "clientRequestParameter": {…}}\n` |
| 工具与测试 | Python 3（标准库）；Rust 单元/集成测试 |

## 目录

```text
src/          仿真内核、路网/几何、协议命令、socket 服务与诊断二进制
gui/          独立 GUI crate（查看器、运行控制、结果分析、路网编辑、实验）
tools/        协议冒烟、对拍、诊断、基准与验收工具
scripts/      构建/打包、文档校验与启停脚本
tests/        Python 回归测试
benchmarks/   基准实验报告与可复现脚本
networks/     十四份路网 + 索引（七份 canonical、五份原版示例、两份需求变体；不替代既有 fixture）
research/     外部调研与技术设计记录
reference/    ADR 与已知差异全文
wiki/         技术手册明细（与 CODE_WIKI.md 章节对应）
```

## 文档

| 文档 | 内容 |
|---|---|
| `PROJECT_REFERENCE.md` | 验收标准与当前状态、标定取舍、已知差异索引、基准与 ADR 索引 |
| `CODE_WIKI.md` | 技术权威源：模块、接口、实现约束、开关、工具、数据格式与测试口径（明细在 `wiki/`） |
| `reference/` | ADR 与已知差异全文 |
| `benchmarks/` | 基准与模型验证报告（可复现脚本） |
| [0.5.0–1.0.0 路线图](research/roadmap-0.5-to-1.0.md) | 控制研究、实验平台、多路网验证与稳定交付的复核条件 |
| `research/` | 外部生态调研与技术设计记录 |
| `AGENTS.md` | 协作规则、开工预检、出口门与环境坑 |
| `DEV_LOG.md` / `devlog/` | 重要经验和历史归档，索引见 `devlog/INDEX.md` |
| `TO-TICKETS.md` / `TECH_DEBT.md` | 已立项任务与归档、待评估候选与复核关闭记录 |
| `DOCUMENTATION_STANDARDS.md` | 文档角色、体量滚动规则与机械门禁 |
| [HANDOFF.md](HANDOFF.md) | 后来者指南：发行包选择、第一回合、仓库外资产、不可动项、常见坑、发版步骤 |

以上文档均随仓库分发。
