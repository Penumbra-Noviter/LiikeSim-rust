# LiikeSim-rust

LiikeSim-rust 用 Rust 重写了 LiikeSim（`com.nj.simapp`）微观交通仿真引擎，兼容原版 socket 协议，现有训练程序可直接接入。

## 当前状态

<!-- 仅在重要里程碑完成时更新本节。日常进度见工单。 -->
**0.3.3 · 仿真服务和桌面 GUI 已交付。** 可以编辑已有路网、运行仿真、回放轨迹和比较实验结果。

- **验证进展**　目前仅 highM 有[轨迹验收标准](PROJECT_REFERENCE.md)。在[六个测试场景](benchmarks/vsl/FORMAL_RESULTS.md)中，采用反馈限速的总成本均高于固定限速 108 km/h 的方案。
- **下一步建议**　第二张路网 `ramp_merging` 的[轨迹已可复现](benchmarks/model_validation/REPORT.md)。V0.4.0 [跨路网实验通用化](research/v040-cross-network-experiment-roadmap-2026-12-27.md)（[ADR-37](reference/adr.md#adr-37)）已实现；[v2 预注册](benchmarks/model_validation/ramp_cross_engine/preregistration_v2.json) 正式矩阵（T-1145）判 `verdict=invalid`（`d_critical×fixed-60` 期末未清空，[报告](benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT.md)）；[v3 预注册](benchmarks/model_validation/ramp_cross_engine/preregistration_v3.json)（[ADR-38](reference/adr.md#adr-38)）将观测窗延至 240.1 s，正式矩阵（T-1147）109/109 有效、G1–G8 全过、判 `verdict=partial`（`d_low` 方向/排序全匹配；`d_critical`/`d_high` 的 108/90 对未分辨；[报告](benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V3.md)）；[v4 预注册](benchmarks/model_validation/ramp_cross_engine/preregistration_v4.json)（[ADR-39](reference/adr.md#adr-39)）将 Java 独立重复 9→49；正式矩阵（T-1149）469/469 有效、G1–G8 全过、判 `verdict=supported`（三需求方向/排序全部匹配；[报告](benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V4.md)）；仅表示方向/排序一致，不表示数值等价或 7 项轨迹验收。
- **暂缓事项**　按 [ADR-11](reference/adr-1-12.md) 保持默认标定（第二路网验证同样不重调参数）。[多场景强化学习训练复验和画布绘制新路段](TO-TICKETS.md#活跃工单)仍暂停。

> 原版 Java 程序、JAR、训练程序为外部资产，不在本仓库内；仓库 `networks/` 仅保存两份 canonical 主路网副本与索引（其余测试路网 fixture 在 `tools/golden/` 与 `src/network_edit/testdata/`）。

## 背景

- 原版 LiikeSim 是 Java/JavaFX 的微观交通仿真。本实现以原版行为为对照，优先复刻**机理**（跟驰、换道、合流、信号、VSL、无线通信等），而非只对齐单点数值。
- 功能口径：**完整实现功能集**。
- 默认构建是**确定性**的（同输入同参数可逐字节复现），便于回归验证与对照实验。

## 包含内容

- **仿真服务 `liikesim-rs`**：TCP 单行 JSON 协议（默认端口 7000），实现全部 68 条命令（含 11 条 legacy）；支持服务运行、轨迹导出、诊断与无窗使用。
- **独立 GUI `gui/`**：路网查看与播放、运行期控制、结果分析与图表/CSV 导出、路网编辑与实验任务（基于 `egui` 的独立 crate）。
- **验证与诊断**：`tools/` 提供协议冒烟、语料对拍、模型验证、性能与诊断工具；`tests/` 为 Python 回归；`benchmarks/` 保存可复现基准与报告。
- **主路网副本**：`networks/` 只放两份 canonical 主路网（highM、ramp_merging）与索引，不搬动既有 fixture。
- **技术文档**：协议、模块、约束、开关、数据格式与测试口径见 `CODE_WIKI.md` 与 `wiki/`；验收标准、当前状态与决策见 `PROJECT_REFERENCE.md`。

## 验收与性能基准

- socket 协议 **68/68** 条命令已实现（含 legacy 命令）。
- 八项验收口径 **6/8**：轨迹 7 项 **6/7**（唯一未进带项为 `mean_vehicle_count`）；端到端 `mean_reward` 一项按 ADR-11 冻结。逐项当前值、目标带与说明以 `PROJECT_REFERENCE.md` §2.2 为准。
- 默认基线指纹：G1 轨迹 `447232A8…AB920EAB` / **89,437,420 B**（权威值见 `PROJECT_REFERENCE.md` §2.3）。
- 性能参考：受控配对基准（3 对交替、3600 s 单回合）Rust 中位约 **42.5 s**，原版约 **2231.9 s**（中位约 **52.5×**）；详见 `benchmarks/2026-12-17-paired/REPORT.md`。

## 快速开始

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

完整验证：`python tools/gate.py --full`；本地两套 Cargo 测试入口（根 crate + GUI）：`python tools/local_verify.py`（`--gui-debug` 追加 GUI debug）；只检查文档一致性：`python scripts/doc_sync.py --check`。

验证与诊断工具按「日常入口 / 兼容对拍 / 历史复验」分层索引：见 `wiki/tools.md` 顶部〈使用导航〉。

## 跨路网实验通用化（V0.4.0）

- **一条命令入口**：`python -m benchmarks.experiments.cli smoke --out <输出目录>` 运行单个 Rust 单元并产出可复现报告（`report.md` / `report.json` / `metrics_by_run.csv` 与 `manifest.json`）。它是快速运行态验证，`manifest.json` 标 `formal_matrix: false`、`verdict` 预期 `invalid`，**不是**正式矩阵判定。
- **formal 全矩阵**：`python -m benchmarks.experiments.cli formal --out <输出目录> --confirm-formal`（默认加载 v4 预注册；`--profile v3`/`v2` 可复跑冻结历史），支持输入指纹先落盘、拒绝覆盖、断点续跑与失败保留；**正式矩阵须用户明确授权**，`formal` 不进入 `gate --full`。v2 已运行且 `verdict=invalid`（T-1145）；v3 已运行且 `verdict=partial`（T-1147）；v4 已运行且 `verdict=supported`（T-1149）。
- 预注册与口径：[v4 计划](benchmarks/model_validation/ramp_cross_engine/RAMP_CROSS_ENGINE_PLAN_V4.md)、[v4 预注册](benchmarks/model_validation/ramp_cross_engine/preregistration_v4.json)、[v4 报告](benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V4.md)、[v3 预注册](benchmarks/model_validation/ramp_cross_engine/preregistration_v3.json)、[v3 报告](benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V3.md)、[v2 预注册](benchmarks/model_validation/ramp_cross_engine/preregistration_v2.json)（冻结历史）、[V0.4.0 路线图](research/v040-cross-network-experiment-roadmap-2026-12-27.md)。报告只按预注册判定方向/排序一致性，不声称数值等价或 7 项轨迹验收。

## 范围与边界

- 默认 7 项轨迹验收带只针对 `runs/highM_decoded.xml`；其他/合成路网只做可复现性与边界对照，不作准确度声称。
- GUI 为独立实现，不复刻原版 JavaFX 界面的每个控件；部分拓扑编辑能力仍在演进（见 `research/gui-topology-decision.md`）。
- 训练程序与原版 JAR 需自备，不在仓库内；`networks/` 只保存两份 canonical 主路网副本（来源与哈希见索引），其余路网需自备。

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
networks/     两份 canonical 主路网 + 索引（不替代既有 fixture）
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
| `research/` | 外部生态调研与技术设计记录 |
| `AGENTS.md` | 协作规则、开工预检、出口门与环境坑 |
| `DEV_LOG.md` / `devlog/` | 重要经验和历史归档，索引见 `devlog/INDEX.md` |
| `TO-TICKETS.md` / `TECH_DEBT.md` | 已立项任务与归档、待评估候选与复核关闭记录 |
| `DOCUMENTATION_STANDARDS.md` | 文档角色、体量滚动规则与机械门禁 |

以上文档均随仓库分发。
