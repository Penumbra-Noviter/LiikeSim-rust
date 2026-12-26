# 过度工程化检查报告（2026-12-27）

- 日期：2026-12-27；基线 `3831cbb`
- 模式：Survey（只读审计，未修改任何源码、门禁或核心文档）
- 范围：文档治理、代码注释、批次说明与台账、机械门禁与测试防回归、`include_str!` 自扫护栏、`tools/` 工具集、`LS_*` 开关及超大单文件结构
- 总结论：**本项目仿真内核与依赖本身克制，但围绕「防漂移、留痕、归档、守卫」演化出一套过重的元治理体系**——文档与治理脚本已反客为主，且并未真正阻止叙述层事实漂移。

---

## 一、覆盖范围与量化基线

### 1.1 已检查域与盲区

- **已检查**：根级 9 份 `.md`、`DOCUMENTATION_STANDARDS.md`、`devlog/`（58 卷）与 `devlog/INDEX.md`、`wiki/`（12 份）、`reference/`（4 份）、`scripts/`（4 个治理 Python 脚本）、`tools/`（顶层 62 个脚本及 `gate.py` 等 5 个门禁辅助脚本）、`.github/workflows/ci.yml`、`.gitignore`、`Cargo.toml` / `gui/Cargo.toml`、1,054 条 Git 提交分布、`src/` + `gui/src/`（117 个 `.rs` 文件）的注释密度、`include_str!` 命中及生产/测试行数拆分。
- **未深查（盲区）**：`src/network_edit.rs`（3,655 行生产码）与 `gui/src/road_editor.rs`（5,174 行生产码）内部逻辑重复度、62 个 `tools/` 脚本逐个的历史业务价值、`research/` 与 `benchmarks/` 报告正文之间的交叉重复、各默认关 `LS_*` 开关是否仍有外部论文/汇报复现需求。

### 1.2 量化快照

| 维度 | 实测值 | 备注 |
|---|---|---|
| 全仓 Markdown | 116 份 / 30,266 行 / 3,212.9 KB（3.21 MB） | 达 Rust 源码体积（5.31 MB）的 **60%** |
| 其中 `devlog/` | 58 份 / 20,722 行 / 2,229,640 B（2.13 MB） | `<5 KB` 7 份、`5–20 KB` 10 份、`20–60 KB` 25 份、`≥60 KB` 16 份；`INDEX.md` 46,997 B |
| 根级 `*.md` | 9 份 / 2,134 行 / 244,369 B | `DEV_LOG` 58.0 KB + `TO-TICKETS` 54.8 KB + `TECH_DEBT` 8.7 KB = 121.5 KB |
| `wiki/` / `reference/` | 12 份 259.3 KB / 4 份 227.2 KB | `reference/adr.md` 已 86,794 B（触发 `doc_standards_check` >80 KB 提示） |
| `scripts/*.py`（治理） | 4 份 / **2,907 行** | `doc_sync` 1,277 + `pool_cleanup_check` 679 + `doc_standards_check` 534 + `api_surface_check` 417 |
| `tools/` 门禁辅助脚本 | 5 份 / **3,163 行** | `gate.py` 1,573（103,584 B）+ `runs_guard.py` 479 + `check_no_window.py` 468 + `verify_move.py` 355 + `test_name_diff.py` 288 |
| Git 提交结构 | 1,054 total；纯 `docs:` **255（24.2%）** | 近 40 次提交：纯文档 16、混合 17、**纯代码仅 3**；触及上述 5 个治理核心脚本（`doc_sync` / `doc_standards_check` / `pool_cleanup_check` / `api_surface_check` / `gate.py`）达 **93 次** |
| `src/` + `gui/src/` Rust | 117 份 / 114,089 行 / 5,310.0 KB | 非空代码 87,289 行，注释 20,583 行（含 doc 16,426 行），注释率 **19.1%** |
| 顶层 `tools/` 脚本 | 62 份 `.py`/`.ps1` | **27 份**在源码/CI/测试/其他工具/示例/基准中零引用（仅在 `wiki/tools.md` 挂名） |
| `include_str!` 命中 | 69 行（含少量注释说明） | 除 XML/JSON 夹具外，大量用于源码文本自扫测试 |

---

## 二、明确保留（不算过度工程化）

- **依赖极简**：主库 `Cargo.toml` 仅 `quick-xml` / `serde` / `serde_json`（无异步运行时）；`gui/Cargo.toml` 仅 `eframe` / `liikesim-rs` / `serde_json` / `egui_plot`。
- **仓库体积卫生**：`dist/`（19.5 MB）与 `research/prototype-view-snapshot.html`（1.83 MB）已被 `.gitignore` 排除，未进 Git 对象库（`size-pack` 仅 7.95 MiB）。
- **行为级第三方护栏**：G1 默认轨迹逐字节校验、`proto_smoke.py`（211 断言）、7 份黄金对拍语料（`corpora`）、`band_selfcheck.py` + `BANDS_FINGERPRINT` 直接防仿真与协议回归。
- **`SimConfig` 值对象**：`src/sim/config.rs` 消除并行测试修改进程环境变量造成的偶发假红，设计合理（过度的是它上面的长篇辩护与历史注释，见 S6）。

---

## 三、发现清单（按优先级排序）

### S1 · 元治理体系自我膨胀（极高置信 / 高收益）

- **位置**：`scripts/doc_sync.py`（1,277 行）、`scripts/pool_cleanup_check.py`（679 行）、`scripts/doc_standards_check.py`（534 行）、`scripts/api_surface_check.py`（417 行）、`tools/gate.py`（1,573 行 / 103,584 B），以及 `AGENTS.md`（26.6 KB）、`DOCUMENTATION_STANDARDS.md`（19.3 KB）。
- **负担**：元治理代码合计 **6,070 行 Python**，维护成本已逼近中型子系统：
  - `scripts/doc_sync.py:848-849` 已出现重复的 `@classmethod` 装饰器未被察觉；
  - `tools/gate.py` 单文件 **103.6 KB**，本身就超过了本仓文档规范的 100 KB 体量上限精神；
  - 近 40 次提交中纯代码仅 3 次，大量提交用于滚动文档、登记路径和调整门禁。
- **根因**：早期开发文档未入 Git、多会话怕丢历史和假绿，不断「为防漏项再加一层门禁」。开发文档于 2026-12-25（`f8c6049`）入库后，这套只增不减的防线未做减法。
- **建议切口**：治理面收敛回「构建/测试 + 行为门禁（G1 / `proto_smoke` / `corpora` / `bands`）+ 极薄的标记与链接校验」，暂停为流程纪律新增脚本检查器。
- **风险 / 验证**：低；保留 `gate.py` 行为段后执行 `python tools/gate.py --full` 与 CI 仍能拦截真实回归。

### S2 · `devlog/` 微碎片归档 + `doc_sync.py::DOCS` 手工硬登记（极高置信 / 高收益）

- **位置**：`devlog/`（58 文件 / 2.13 MB）、`devlog/INDEX.md`（47 KB）、`scripts/doc_sync.py:80-182`（手工枚举 82 个路径的 `DOCS` 元组）。
- **负担**：为了执行「先逐字迁 `devlog/` 再移出原文件」，目录里堆积了 **7 份 `<5 KB` 微碎片**：
  - `devlog/2026-12-tickets-index-batch76.md`（476 B / 7 行，只存 1 行表格）
  - `devlog/2026-12-tickets-index-batch77.md`（516 B）
  - `devlog/2026-12-tickets-index-batches80-78.md`（770 B）
  - `devlog/2026-12-tickets-batch143.md`（885 B）
  - `devlog/2026-12-tickets-batch142.md`（1,079 B）
  - `devlog/2026-12-tickets-batch141.md`（1,546 B / 10 行）
  - `devlog/2026-12-tickets-index-batches75-50.md`（4,955 B）
  - 每拆一份还要手动追加进 `DOCS`（并由 `check_docs_coverage` 监督不漏登）；且 `devlog/2026-12-tickets-batch141.md:3` 仍残留旧前提「不被 git 跟踪，搬移而非删除」。
- **根因**：文档入 Git 后，按微碎片逐字归档的原理由已显著弱化；拒用 `glob` 而手工维护 103 行元组也只产生纯登记摩擦。
- **建议切口**：停止生成 `<5 KB` 微碎片归档（滚动移出直接依托 Git 历史或按月/大阶段合卷）；`DOCS` 改为目录扫描或只扫描活跃文档。
- **风险 / 验证**：低；合并历史卷时同步更新跨文档指针并跑 `python scripts/doc_sync.py --check`。

### S3 · 批次说明三写 + 「单一权威」规则实际失守（极高置信 / 高收益）

- **位置**：`DEV_LOG.md`（337 行 / 57,998 B，距 60 KB 滚动阈值仅 3.4 KB）、`TO-TICKETS.md`（465 行 / 54,817 B）、`TECH_DEBT.md`（66 行 / 8,705 B）。
- **三写事实**：最近工单 `T-1083..T-1118`（36 张票）同时出现在 `DEV_LOG.md`（36 个）与 `TO-TICKETS.md`（36 个），其中 **19 个票号**又在 `TECH_DEBT.md`「技术债处置记录」完整抄写第三遍（含实现细节与测试数变化）。
  - `DEV_LOG.md:13-23` 批次 273 一节含大量预检过程、知识库条目数、4 个哈希、复核口令与 `.scratch/` 路径，远超 `DOCUMENTATION_STANDARDS.md` §2.6 规定的「100–300 字」。
  - `TO-TICKETS.md` 头部声明「每批一行/要点」，但批次 261–271 实际仍为逐票长句大表格。
- **已实证的叙述层漂移（证明这套「单源 + 门禁」未挡住过期事实）**：
  1. `wiki/switches.md:93,100,114,121` 连续 **4 处**写「计数仍是 **25**」（实际 42）。
  2. `AGENTS.md:84,188` 写 `traj_diag` 3700 s「≈ **53 s**」，而 `CODE_WIKI.md:261` 与 `PROJECT_REFERENCE.md` §5.5 已改为「约 **2–5 s**（旧稿 ~53 s 已过时）」。
  3. `AGENTS.md:19` 仍留「批次 88 改默认后未重测旧值 −6.0837」，未同步批次 271 T-1108 复测事实。
  4. `DOCUMENTATION_STANDARDS.md:30,72` 与 `PROJECT_REFERENCE.md:349` 仍写 `ADR-13–ADR-31`（实际已到 `ADR-34`）。
  5. `PROJECT_REFERENCE.md:227` 仍写「54 条完整条目…批次 76 追加 #55」（表实际已到 `#65`）。
- **建议切口**：每张票只在 `DEV_LOG.md`（或 commit message）写一次结论与关键证据；`TO-TICKETS.md` 归档严格收敛为 `票号 | 标题 | commit` 一行；`TECH_DEBT.md` 处置记录只留 `TD 号 → 票号` 映射；同时修正上述 5 处过期事实。
- **风险 / 验证**：低；纯文档收敛后跑 `doc_sync --check` + `doc_standards_check --check`。

### S4 · 三层重叠的测试防回归门禁，且过期地板被门禁强留（高置信 / 中-高收益）

- **位置**：`tools/gate.py:118`（`WARNING_MAX = 18`）、`tools/gate.py:208-210`（`TEST_MIN_LIB, TEST_MIN_MAIN = 797, 7`，`TEST_MIN_PASSED = 804`）、`scripts/doc_sync.py:540-600`（`check_test_floor_consistency`）、`CODE_WIKI.md:220`、`tools/test_name_diff.py` + `tools/test_name_baseline.json`（85.5 KB）。
- **负担**：同一目标（「不无声删测试」）叠了 **3 套机制**：
  1. `TEST_MIN_* = 797 / 7 / 804`，而主库实测已 **1,143 passed**（批次 273），落后 **339 条**，已退化为名存实亡的地板；
  2. `doc_sync.py::check_test_floor_consistency` **禁止**删除现状文档中的 `TEST_MIN_* = <数字>`（报错「人读副本缺失」），迫使 `CODE_WIKI.md:220` 维持一整段夹带历史数字的绕口解释；
  3. `wiki/test-list.md`（sha256 指纹 + 分文件计数）与 T-1109 新增的 `tools/test_name_diff.py`（85.5 KB 基线 JSON + `test_name_exceptions.json`）均在追踪测试增删改。
  - 另外 `WARNING_MAX = 18` 相对当前实际 **0 warnings** 过于宽松，却挂着 ~10 行哲学式辩护注释。
- **建议切口**：保留 `test_name_diff.py`（覆盖主库 + GUI 且区分跨平台/Windows）**或** `wiki/test-list.md` 之一作为单一清单；退役已落后 339 条的 `TEST_MIN_*` 地板、`check_test_floor_consistency` 强制文案检查及 `gate.py` 中的 `_TESTS_FLOORS` `assumes` 镜像；收紧 `WARNING_MAX`。
- **风险 / 验证**：低；需同步更新 `.github/workflows/ci.yml` 与 `doc_sync.py`，验证删掉任一测试名仍 exit 1。

### S5 · 变更量核算（`churn`）过度机械化且解析脆弱（高置信 / 中收益）

- **位置**：`tools/gate.py:540-620`、`tools/gate.py:950-995`。
- **负担**：为执行「每票 ≤ 1000 人写逻辑行」，实现了多层脆弱拼装：解析 `git diff --color=always --color-moved=blocks` 的 ANSI 颜色码（`^\x1b\[(?:1;)?(?:35|36)m([+-])`）、再叠加 `git show -w --numstat`、再对比 `HEAD^:CODE_WIKI.md` 与 `HEAD:CODE_WIKI.md` 标记块 `unified_diff`、再保留已降级为非阻断提示的 `1.5×` 预估倍数及 `churn_prompt` 自检。
- **根因**：`1.5×` 曾多次因缩进调整假红，已于 2026-12-18 降为仅提示；保留 150 余行 ANSI diff 解析器的收益远低于维护成本。
- **建议切口**：删除 `1.5×` 预估参数/自检与 ANSI `--color-moved` 解析；如需保留体量提醒，仅留简单的 `git show --stat` 或非阻断提示。
- **风险 / 验证**：低（不影响任何运行时或协议行为）。

### S6 · 代码注释变成「第二份 `DEV_LOG`」，注释卫生门禁范围错位（高置信 / 中-高收益）

- **位置与极端文件**：全仓 Rust 注释率 **19.1%**（20,583 / 107,872 非空行），多个文件注释过半甚至超七成：

| 文件 | 总行数 | 非空代码 | 注释（含 doc） | 注释占比 |
|---|---:|---:|---:|---:|
| `src/sim/config.rs` | 668 | 185 | 469（454） | **71.6%** |
| `src/sim.rs` | 1,194 | 441 | 663（539） | **60.0%** |
| `src/sim/stats.rs` | 358 | 138 | 204（203） | **59.5%** |
| `src/sim/vehicle.rs` | 563 | 232 | 300（287） | **56.3%** |
| `src/proto_util.rs` | 889 | 388 | 458（392） | **54.1%** |
| `src/people.rs` | 405 | 182 | 195（186） | **51.6%** |
| `src/java_number.rs` | 727 | 338 | 358（300） | **51.4%** |

- **其他证据**：
  - `tools/gate.py:88-225` 仅 4 个常量即包裹约 **130 行**批次流水注释；
  - `src/sim/config.rs:94-115` 含长篇「为什么这不是过度设计」的自我辩护；
  - `src/sim.rs:155-160` 仍留旧码基实测数（`merge 11.27 / ramp 9.47 / 8 项验收过 5 项`），源码注释里散落 `DEV_LOG.md §4.1/§5.3` 等旧节指针；
  - `doc_sync.py:868-925` 注释卫生门禁**只扫 `src/`**（不扫 `gui/src/`，后者原始正则命中 **70 处**，其中 `gui/src/road_editor.rs` 占 42 处），经反引号路径与 `§` 坐标豁免后，`scripts/comment_history_baseline.json` 仅剩 **3 文件 / 18 条记录**（`config.rs` 9、`lane_change.rs` 5、`vehicle_api.rs` 4）——拦住了零散工单号，却放过了大段腐化的历史实验叙事。
- **建议切口**：代码注释只保留「源码依据、标定偏离、不变量与失败副作用」；批次流水、旧哈希、扫参明细交 `git log` / `reference/`。简化或退役 `comment_history_baseline.json` 门禁。
- **风险 / 验证**：极低（只改注释，G1 逐字节不变、编译语义不变）。

### S7 · `include_str!` 自扫元测试泛滥与双份手写词法掩码器（中-高置信 / 中收益）

- **位置**：全仓 **69 行**命中 `include_str!`（含少量注释说明），广泛用于源码文本自扫：`src/protocol.rs`、`src/sim_round.rs`（甚至**跨 crate** 扫 `../gui/src/controller.rs`）、`src/detector_api.rs`、`src/obstacle_api.rs`、`src/result_api.rs`、`src/server.rs`、`src/sim/tests/config.rs`、`src/sim/view/tests.rs`（10 处）、`src/sim/wireless_mac/tests.rs`、`gui/src/controller/tests.rs`、`gui/src/road_editor.rs`。
- **负担**：为防注释/字符串假绿假红，仓库手写并维护了**两份几乎同体的 Rust 词法掩码器**：`src/lib.rs:52-120`（`src_scan`）与 `gui/src/test_scan.rs`（182 行），同时催生了 `concat!("_", " =>")`、缩进锚点防自匹配等脆弱技巧。
- **建议切口**：冻结新增源码文本扫描测试；凡能由可见性/类型系统或行为测试覆盖的约束（如私有字段、导出回执契约、配置接线），改由编译器/行为测试承担并逐步剔除对应扫描。
- **风险 / 验证**：中（需逐条核对是否已有等效的编译期或行为测试）。

### S8 · 已退役机制与旧兼容模式的化石（高置信 / 低-中收益）

- **位置**：
  - `PRIVATE_DOCS` / `skip_private_docs` / `--skip-private-docs`：`scripts/doc_sync.py` **12 处命中**、`tools/gate.py` **4 处命中**、`DOCUMENTATION_STANDARDS.md` **1 处命中**。开发文档于 2026-12-25 入库后，`ci.yml` 已不再传该参数。
  - `TECH_DEBT.md` 保留 `## 技术债处置记录` 标题：仅为了维持 `scripts/pool_cleanup_check.py:119` 的 **legacy 模式**（脚本因此同时背着 simplified / legacy 双模式）。
  - `scripts/doc_standards_check.py:73` 保留来自 `doc-scaffold` 模板的 `_KNOWN_EXTERNAL = frozenset({"docs/documentation-standards.md"})`。
- **建议切口**：确认无外部脚本调用 `--skip-private-docs` 后统一删除；`pool_cleanup_check.py` 收敛为单一模式；清理模板遗留常量。
- **风险 / 验证**：低；`doc_sync --check`、`gate.py --fast`、`pool_cleanup_check.py --self-test`。

### S9 · 一次性 `tools/` 探针与默认关 `LS_*` 开关长期沉淀（中置信 / 中收益）

- **`tools/` 顶层 62 个 `.py`/`.ps1` 中零引用脚本（27 个，仅在 `wiki/tools.md` 挂名）**：
  - 大体量（≥10 KB）：`m3_probe.py`（54.7 KB）、`m6_probe.py`（42.7 KB）、`conn_timeline.py`（30.4 KB）、`dwell_decomp.py`（24.1 KB）、`entry_release.py`（22.1 KB）、`entry_context.py`（20.9 KB）、`runs_guard.py`（20.1 KB）、`zip_sustain_probe.py`（15.7 KB）、`verify_move.py`（14.9 KB）。
  - 其余 18 个：`e2e_decomp.py`、`entry_gate2.py`、`entry_report.py`、`lane_band_profile.py`、`init_speed_map.py`、`verify.ps1`、`lc_matrix.py`、`halt_breakdown.py`、`vsl_probe.py`、`entry_gate.py`、`entry_state.py`、`accept_error.py`、`orig_probe.py`、`lane_occupancy.py`、`admit_gap.py`、`halt_positions.py`、`window_occupancy.py`、`collect_episodes.py`。
  - 注：`doc_sync.py::tools_count` 强制全部顶层脚本留在文档登记表内（支持拖动效应）。
- **`LS_*` 实验开关**：`wiki/switches.md` 共 39 行（对应源码 42 个去重开关），其中 §6.2 / §6.3 有 **14 行**（全表 **18 行**）标注「判负 / 保留作对照 / 零验收收益 / 默认关 / 实验」，长期驻留 `SimConfig`、仿真主循环分支与三端一致性门禁中。
- **未决信息（需用户拍板）**：上述 27 个探针与判负 `LS_*` 开关中，哪些仍需用于论文/汇报复现，哪些已彻底结案可归档或删除。
- **风险 / 验证**：删开关会减少对照能力，须逐项确认；删除后 G1 必须逐字节不变。

### S10 · 内联测试撑大的超大单文件（低-中优先级，可读性问题）

| 文件 | 总行数 | 生产行数 | `mod tests` 行数 | 测试占比 |
|---|---:|---:|---:|---:|
| `gui/src/road_editor.rs` | 13,603 | 5,174 | 8,429 | 62.0% |
| `src/network_edit.rs` | 10,850 | 3,655 | 7,195 | 66.3% |
| `src/vehicle_api.rs` | 3,384 | 1,042 | 2,342 | 69.2% |
| `src/server.rs` | 2,251 | 357 | 1,894 | 84.1% |

- **说明**：不构成正确性缺陷，但 500–660 KB 的单文件显著拖慢检索与评审；按需将 `mod tests` 拆出独立测试文件即可，优先级低于 S1–S6。

---

## 四、建议的最小瘦身路线

1. **止血文档与过程（低风险、立竿见影）**：停建 `<5 KB` `devlog/` 微碎片；结束 `DEV_LOG` / `TO-TICKETS` / `TECH_DEBT` 三写；修正 S3 列出的 5 处过期事实；清理 S8 化石（`--skip-private-docs` 等）。
2. **门禁减负（低风险）**：在 `test_name_diff.py` 与 `wiki/test-list.md` 中保留一套测试清单，退役过期 339 条的 `TEST_MIN_*` 强制文案约束（S4）；移除 `gate.py` 中脆弱的 ANSI `--color-moved` 解析与 `1.5×` 提示逻辑（S5）；修复 `scripts/doc_sync.py:848-849` 的重复 `@classmethod`。
3. **代码与历史资产瘦身（按需 + 用户确认）**：压缩 `config.rs` / `sim.rs` / `gate.py` 顶部历史流水注释（S6）；冻结新增 `include_str!` 自扫测试（S7）；经确认后归档或清理无引用的 `tools/` 探针与已判负 `LS_*` 开关（S9）。
