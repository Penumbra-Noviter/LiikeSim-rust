# DOCUMENTATION_STANDARDS —— liikesim-rs 文档规范总表

> 2026-12-10 建立（doc-scaffold 落地）。本文件统一维护**文档角色与单一事实来源分配 / 文档体量、滚动与迁移规则 / 机械门禁挂载与职责 / 测试与知识库、记录约定**。
> 核心原则：**同一信息只允许存在于一个文档，其他文档引用而非复制**——凡在两处出现即漂移信号，须合并或改为引用。
> AI 行为边界、开工 preflight、改动纪律、批次出口门（必须执行的命令/禁止项）、环境事实与坑见 `AGENTS.md`（执行面）；两者不互相指认「以谁为准」，各自只维护自己范围内的规则。
>
> 项目档位：**完整档**（模块数 ≥ 8、文档 > 1 页、多场景引用；`CODE_WIKI.md` + `scripts/doc_sync.py` 已就位）。

---

## 一、文档清单与单一事实来源分配

| 文档 | 角色 | 唯一来源（什么信息只归它管） |
|------|------|------------------------------|
| `AGENTS.md` | AI 行为边界与执行规矩（项目级，继承全局） | 项目性质与基线记法、开工 preflight、改动纪律、**批次出口门（必须执行的命令/禁止项）**、环境事实与坑、阅读导航；文档职责与记录约定只留指针指向本总表 |
| `PROJECT_REFERENCE.md` | 项目事实与决策 | 验收标准与**当前状态**（§2，唯一权威）、标定参数取舍（§3）、**已知差异编号索引**（§4，明细在 `reference/known-differences.md` 与 `reference/known-differences-1-20.md`）、基准数据（§5）、ADR 摘要索引（§6，全文在 `reference/adr.md`、`reference/adr-13-24.md` 与 `reference/adr-1-12.md`）、环境事实（§7） |
| `CODE_WIKI.md` | 技术细节单一权威源（兼 CODE_MAP，不另建） | 文件结构**索引**（§1，文件树全文在 `wiki/file-tree.md`，模块职责明细在 `wiki/modules.md`）、socket 接口**索引**（§2，明细在 `wiki/socket-api.md`）、关键实现约束（§3，全文在 `wiki/constraints.md`）、逆向对应表（§4，明细在 `wiki/reverse-map.md`）、VSL 语义（§5，全文在 `wiki/vsl.md`）、开关登记索引（§6，全文在 `wiki/switches.md`）、诊断工具索引（§7，全表在 `wiki/tools.md`）、数据格式与口径（§8，全文在 `wiki/data-formats.md`）、测试基线与验证命令（§9，清单在 `wiki/test-list.md`，M1 手册在 `wiki/test-organization.md`）、调试（§10，字段清单在 `wiki/debugging.md`） |
| `DEV_LOG.md` | 已做 + 叙述 | 每批的动机/改动/实测表/**否证清单**/预测偏差/过程遥测。只记「已做」，不记待办；记录字数与滚动/迁移约定见 §2.2 / §2.6 |
| `TO-TICKETS.md` | **唯一任务池** | 活跃工单 + 已完成归档紧凑表（每票一行 `批次/票/标题/commit`，完整逐票原文逐字迁 `devlog/` 归档）+ 交付后复核断言；每票详细结果只写 `DEV_LOG.md` 一处；待办**绝不落** DEV_LOG / memory；滚动与归档约定见 §2.5 |
| `TECH_DEBT.md` | 未立项候选 + 复核关闭表 | 未立项候选（编号/来源/强度/状态/归属方向）+ 复核关闭表；滚动与单一模式约定见 §2.5；不自动进入 preflight 认领 |
| `DOCUMENTATION_STANDARDS.md` | 本文件（规范总表） | 文档角色与单一事实来源分配、体量/滚动/迁移规则、机械门禁挂载与职责、测试与知识库/记录约定 |
| `README.md` | 用户视角 | 一句话定位、怎么跑、技术栈、G1 指纹、文档导航 |
| `KNOWLEDGE_BASE.md` | 知识库路由（项目侧登记点） | 所属 vault / 项目页 / persona / 经验路径 |

**不要写进**：每类信息只写其唯一来源（例如验收状态/标定/已知差异不写进 `DEV_LOG.md` 或 `TO-TICKETS.md`；外部生态调研不写进核心文档；任务池不写进 `DEV_LOG.md` / `TECH_DEBT.md`；技术债候选不写进 `TO-TICKETS.md`；文档规范不写进 `AGENTS.md` 正文，只在 `AGENTS.md` 留指针）。

**分卷产物 / 二级文档（不入登记集合，只做引用存在性校验）**：

- `devlog/` —— 历史归档卷 + `devlog/INDEX.md`（归档索引：按批次/轮次列出所在归档）。来源 = `DEV_LOG.md` / `TO-TICKETS.md` / `TECH_DEBT.md` / `AGENTS.md` 的历史迁出段（正文逐字搬移、编号不变）；**当前卷清单、批次归档与最新迁移状态只查 `devlog/INDEX.md`**，本文件不抄固定卷数或最新批次号。`devlog/*.md` 由 `scripts/doc_sync.py` 的 `DocSync.docs()` 目录扫描自动纳入校验（新卷只落 `devlog/`，无需登记 `DOCS`）。
- `reference/` —— `reference/known-differences.md`（已知差异 #21–#65 全文）+ `reference/known-differences-1-20.md`（#1–#20 全文分卷）+ `reference/adr.md`（ADR-25–ADR-39 全文）+ `reference/adr-13-24.md`（ADR-13–ADR-24 全文）+ `reference/adr-1-12.md`（ADR-1–ADR-12 全文），来源 = `PROJECT_REFERENCE.md` §4 / §6（详见 §2.4）。
- `wiki/` —— `wiki/socket-api.md`（§2 明细）、`wiki/test-list.md`（`test_list` 机械标记宿主）、`wiki/modules.md`（§1 模块职责边界）、`wiki/file-tree.md`（§1 文件树全文）、`wiki/reverse-map.md`（§4 逆向对应）、`wiki/vsl.md`（§5 VSL 语义）、`wiki/data-formats.md`（§8 数据格式与口径）、`wiki/test-organization.md`（§9 M1 测试手册）、`wiki/debugging.md`（§10 调试字段）、`wiki/constraints.md`（§3 关键实现约束 1–20 全文）、`wiki/switches.md`（§6 开关全表全文，`CODE_WIKI.md` §6 只留开关名索引与标记）、`wiki/tools.md`（§7 工具全表）。各分册对应 `CODE_WIKI.md` 同号章节。
- `research/*.md` —— 外部生态调研（对标物能力/许可/可借鉴项、一次性研究产物），不写进核心文档。
- `benchmarks/` —— 一次性实验报告与可复现脚本（`benchmarks/2026-12-17-paired/REPORT.md` 为 Java-vs-Rust 受控配对基准）；原始 CSV/日志留本机 runs/，不入库；结论摘要归 `PROJECT_REFERENCE.md` §5.6–§5.7（按基准分节）。

## 二、格式与滚动约定

### 2.1 单体上限与分卷（2026-12-10 立）

- **上限**：单一文档 **≤ 2000 行 且 ≤ 100 KB**（行数或字节任一超限即列入分卷候选；两个条件不叠加判定）。
- **分卷目的地**：`devlog/`（历史节，按年代）· `reference/`（项目事实的长表）· `wiki/`（技术明细与机器表格）。
- **分卷三铁律**：
  1. **正文逐字搬移**，不改写、不重排、不摘要（全部开发文档自 2026-12-25 起入库，变更可用 `git log -p` 查；`devlog/` 归档文件 + 本地快照仍保留原文以便检索核对）；
  2. **编号锚不变**：`§4 #N`、`§2.N`、`## 批次 N`、`#N` 等既有编号在目标文件里保持同一数值 ⇒ **引用不必改写**。原文件不再为已归档节保留「编号 + 标题」索引表（2026-12-19 修正：该表随历史增长会反超体量阈值）——`DEV_LOG.md` 的索引表只留现行节，已归档批次的索引行在 `devlog/INDEX.md`；`reference/` / `wiki/` 分卷仍保留原编号索引（如 §4 编号表）；
  3. 每份归档文件头部写一行「自何处分卷、编号是否变化、索引在哪」。
- **分卷后验证（机械）**：搬走的每一段正文必须在目标文件里**逐字可命中**；原文件只剩索引与指针；跨文件引用（如 `CODE_WIKI.md §2.10`）统一改写成「`wiki/socket-api.md` + 原编号」。
- **体量机械检查**：`scripts/doc_standards_check.py` 扫根 `*.md` 与 `wiki/` / `reference/` / `devlog/` / `research/` / `benchmarks/`：**> 2000 行或 > 100 KB（102400 B）⇒ FAIL**；`DEV_LOG.md` > 500 行或 > 60 KB（61440 B）⇒ **提示**（不阻断，把滚动变成显式待办）；非 `devlog/` 文档 > 1600 行或 > 80 KB ⇒ **提示**「接近硬顶 / 分卷候选」。自检：`python scripts/doc_standards_check.py --self-test`。

### 2.2 `DEV_LOG.md`

- **现行区**：维护节 + 最新批 + 必要的指针/索引行（已归档批次的索引行在 `devlog/INDEX.md`；`LS_*` 开关登记历史已迁入 `devlog/2026-12-private-history.md`，`AGENTS.md` §4 只留规则与指针）。
- **滚动阈值（2026-12-15 立）**：现行区超过 **500 行或 60 KB**（任一）时，把除维护节与最新一节外的历史节整段搬入 `devlog/` 区间归档，原文件只留现行节/指针与 `devlog/INDEX.md` 指针；未超阈值不动作。**全局硬上限仍是 §2.1 的 2000 行 / 100 KB**（日志先滚动、参考文档到硬顶才分卷）。
- **压缩前先归档**：任何滚动/压缩前必须先把原文**逐字**迁入 `devlog/` 归档卷（开发文档已入 Git，`git log -p` 可追溯；本地快照可另存备份，但不替代 `devlog/`）。**不按新字数标准回溯压缩既有历史**。
- **归档区**：`devlog/` 归档卷清单与索引以 `devlog/INDEX.md` 为准（不在此抄固定卷数/最新批次号）。**检索顺序**：`devlog/INDEX.md` → 对应归档卷；开发文档入库后可用 `git log -p` 查 2026-12-25 起的变更，更早历史以 `devlog/` 归档卷与本地备份为准。
- **不新建 `<5 KB` 微碎片归档卷**：同类小段按大阶段/月合卷；归档仍先逐字搬移再移出原文件。新卷只落 `devlog/`（目录即登记，无需登记 `DOCS`），并写 `devlog/INDEX.md`。
- **每节含**：动机 / 改动 / 实测表 / **否证清单** / 预测偏差；数字只写一处（验收状态归 `PROJECT_REFERENCE.md` §2）。

### 2.3 `CODE_WIKI.md`

- 机械标记的**宿主映射**以 `scripts/doc_sync.py` 的 `MARKER_FILES` 为准：`src_size` / `env_switch_count` /
  `tools_count` 在 `CODE_WIKI.md`，`test_list` 在 `wiki/test-list.md`（摘要 = 按源文件计数表 +
  「源文件 + 测试名」清单 `sha256` 指纹 + 总数；逐测试明细用 `python scripts/doc_sync.py --inventory`
  按需输出、不入库；改名/增删/移动都会使指纹或计数漂移）。
- 手改标记区会被 `--check` 判漂移；必须 `python scripts/doc_sync.py --write` 重算。
- `tools_count` 的登记集合取 `CODE_WIKI.md` 与 `wiki/tools.md` 正文的并集，分别排除机械标记。主文档保留 §7 索引与计数，工具说明写入分册。
- `env_switch_count` 的 `doc_switches()` 只从 `CODE_WIKI.md` 正文取 ⇒ **§6 开关名索引必须留在 `CODE_WIKI.md`**
  （全集 + `env_switch_count` 标记；开关数量以标记为唯一权威处，不手抄）；§6 的语义/表格明细在 `wiki/switches.md`。
- **§1 文件树不是登记来源，可分卷**：文件树代码块逐字搬到 `wiki/file-tree.md`（无小节编号），`CODE_WIKI.md` §1 与目录只留指针。

### 2.4 `PROJECT_REFERENCE.md`

- §2 验收状态是唯一权威（`AGENTS.md` 只留计数与指针，不抄逐项数值）。
- §4 只留「#N + 标题」索引；全文在 `reference/known-differences.md`（#21–#65）与 `reference/known-differences-1-20.md`（#1–#20），编号不变；编号一致性由 `doc_standards_check.py` 对「主文件 + 分卷」并集校验。
- §6 只留「ADR 编号 + 标题」索引；全文在 `reference/adr-1-12.md`（ADR-1–ADR-12）、`reference/adr-13-24.md`（ADR-13–ADR-24）与 `reference/adr.md`（ADR-25–ADR-39），编号与标题不变。
- `CODE_WIKI.md` §6 只留「开关名按 6.1–6.4 分组索引」+ `env_switch_count` 标记；全文在 `wiki/switches.md`，编号不变，`doc_sync` 的开关计数由索引名满足。

### 2.5 `TO-TICKETS.md` / `TECH_DEBT.md`

- 生命周期与滚动规则由本节承载（AI 执行边界见 `AGENTS.md`；机械判据 = `scripts/pool_cleanup_check.py`，挂 pre-commit，候选区节名 `## 技术债候选区`）：
  - **`TO-TICKETS.md`**：活跃表只留当前工单（禁止 ✅/❌ 滞留）；完成即移入「已完成归档」紧凑表 `批次 | 票 | 标题 | commit`（**每票一行**；标题取该票首提交 subject、commit 取结果句哈希；无票的折叠索引节各留一行指针，commit 为 `—`），完整逐票原文**先逐字迁 `devlog/` 归档**（原节逐字搬移、编号不变；卷放 `devlog/` 即由 `DocSync.docs()` 目录扫描自动纳入校验（无需登记 `DOCS`），索引写 `devlog/INDEX.md`）；每票详细结果只写 `DEV_LOG.md` 一处，不再在归档表复写长句；历史归档索引 ≤60 行，超限先把最旧行迁 `devlog/` 归档再移出（文档已入 Git，仍按先归档后移出处理）。
  - **`TECH_DEBT.md`**：候选区只留开放条目（📝 待立项 / 🔄 进行中）；处置后整行移出候选区（处置详情只写 `DEV_LOG.md`）；关闭项压缩为「复核关闭」单行摘要（≤60 行，超限先迁 `devlog/` 归档再移出）。**单一模式：不再有 `## 技术债处置记录` 台账节**（`pool_cleanup_check.py` 每次判定，出现即判违规；历史处置记录逐字迁 `devlog/` 归档卷，索引见 `devlog/INDEX.md`）。
- 门禁已校验的细节（候选区状态、无处置记录台账节、复核关闭表 J1/J2/J3、活跃表状态、无完整批次节、历史归档索引上限、表格列数、脚注编号）由 `scripts/pool_cleanup_check.py` 承担，本文件只留规则与挂载概述（见 §四）。

### 2.6 记录与写作文书约定（面向未来）

- 普通批次 `DEV_LOG.md` 记录 **100–300 字**（复杂变更按需展开）；**每票结果只写 `DEV_LOG.md` 一处**（`TO-TICKETS.md` 归档紧凑表只留 `批次 | 票 | 标题 | commit` 一行索引，不再复写结果长句；`TECH_DEBT.md` 只留候选/关闭/指针）；压缩/移出前**必须先逐字迁 `devlog/`**（保留可检索原文；即使有 Git 历史也不替代归档）。
- **代码注释**只解释行为、源码依据、标定/兼容性约束、风险、为什么必须如此；**不记录工单号/批次/日期/搬移流水**（source basis 与测试可失败性说明不算工单流水）；公共函数保留契约/源码依据，类型签名已表达的不重述；写盘/并发/恢复须写清副作用与失败行为。
- **测试**优先行为/业务不变量；不放宽或删除架构护栏；源码扫描测试应跳过注释/字符串（JS/Rust 等按语言规则）；注释措辞不是测试判据。
- 保留历史原文（`devlog/` 归档）与 load-bearing 规则的例外：上述约定只约束**未来**写法，不回溯改写历史正文，也不得为压缩而删掉机械门禁依赖的锚点/副本。

### 2.7 治理减负原则（2026-12-27 S1/S7）

- **门禁分层**：行为门禁（G1 / `tools/proto_smoke.py` / `corpora` / `bands`）+ 构建/测试 + 极薄文档标记/引用/清出检查（`scripts/doc_sync.py` / `scripts/pool_cleanup_check.py` / `scripts/doc_standards_check.py` / `scripts/api_surface_check.py`）。真回归靠行为门禁与编译/测试拦截；文档层只守机械标记、引用存在性、清出状态与公共 API 面，不再为流程纪律叠层。
- **暂停新增独立脚本检查器**：新增独立 checker 前须有实测失败案例（能复现该类假绿/漏检）并先征得用户批准；优先扩展现有判据或补行为测试。现有门禁集合即当前上限，不扩面。
- **源码自扫冻结**：不再新增 `include_str!` 源码文本自扫元测试；能用类型系统/可见性/行为测试覆盖的约束优先用后者，存量自扫待等价行为测试替代后再删。既有自扫的价值不受影响，仅冻结增量（与 §2.6「源码扫描测试应跳过注释/字符串」并用）。

## 三、测试与验证

- 单元/集成：`cargo build --release` 干净 + `cargo test --release` 全绿（测试数以 `wiki/test-list.md` 与
  `CODE_WIKI.md` §9 的机械标记为准，不写死）。
- 一键门禁：`python tools/gate.py --full`；`--fast`（提交前）覆盖 build/warnings/tests/test_names/doc_sync，`--full` 的段清单、并发与早停语义以 `tools/gate.py` 的 `SEGMENTS_FAST` / `SEGMENTS_FULL` 常量为唯一权威处（不在此抄固定段数与清单）。
- 协议面：`python tools/proto_smoke.py --exe target/release/liikesim-rs.exe` 与
  `python tools/gate.py --full --only corpora`（7 份语料），两者是**独立于被测代码的第三方断言**。

## 四、机械门禁

| 门禁 | 挂载点 | 作用（概述） |
|------|--------|--------------|
| `scripts/pool_cleanup_check.py --check --candidate-section "## 技术债候选区"` | pre-commit（`scripts/pre-commit.sh`） | TO-TICKETS / TECH_DEBT 清出机制（候选区开放条目、无处置记录台账节、复核关闭表状态/J1/J2/J3、活跃表无 ✅❌、无完整批次节、历史归档索引 ≤60 行、表格列数、脚注编号）；成功也打印判定面；`--self-test` 临时夹具自检 |
| `scripts/doc_sync.py --check` | pre-commit、CI、gate | 机械标记防漂移（`src_size` / `test_list` / `env_switch_count` / `tools_count`）、文档反引号引用存在性、文本卫生（C0 控制字符 / U+FFFD）、符号引用定义检查、G1 / `LS_*` 副本一致性；扫描面 = 活跃文档显式列举在 `DOCS` + `devlog/*.md` 由 `DocSync.docs()` 目录扫描自动纳入（不递归子目录；`devlog/` 不存在时只扫 `DOCS`，干净克隆不报错）；先跑 `--self-test`；`--skip-runs-refs` 供没有本地产物的 CI 干净克隆 |
| `scripts/doc_standards_check.py --check` | pre-commit | 本总表合规：登记表格式与仓库根目录 `.md` 双向覆盖、门禁表脚本存在性、pre-commit 实际调用 token（三道门禁）、已知差异编号一致性、文档体量阈值；`--self-test` |
| `scripts/api_surface_check.py --base HEAD^ --head HEAD` | `tools/gate.py --full` 的 `api_surface` 段 | 公共 API 面收窄/删除守卫（`src/` 显式 `pub` 项集合差；删除/收窄/改签名须在提交说明用 `API-SURFACE:` 声明或在本次提交新增 `.api-surface-allow` 行，否则 exit 1；不覆盖 `pub use` 重导出 / trait 隐式公开方法 / 宏生成项） |

钩子体在 `scripts/pre-commit.sh`（入库，可 review），由 `scripts/install-hooks.bat` 复制到
`.git/hooks/pre-commit`（**不入库** ⇒ 换机器/重 clone 必须重跑安装器）。手动自测：
`sh .git/hooks/pre-commit` 应 exit 0；临时跳过用 `git commit --no-verify`（跳过后收尾补跑）。

**能力边界（不得据「门禁全绿」宣称文档健康）**：三道门禁只覆盖机械层——标记数字与抗漂移、登记集合、
结构上限与**文档体量阈值**（硬顶阻断 / 滚动阈值提示）、清出状态、**引用存在性**（覆盖面见 `scripts/doc_sync.py` 的 `DocSync.docs()`：`DOCS` + `devlog/*.md` 扫描）、
**文本卫生**与**符号引用**。**叙述层**缺陷（同一事实双写、ADR 与修订记录脱节、跨文档数字过期、
`.scratch/` 引用失效、引用存在但内容错误、散文里的「N 条测试」与机械标记不一致）不在覆盖内，
靠 code-review 的 Standards 轴与收尾核对承接。`scripts/pool_cleanup_check.py` 的判定面（verdict ledger）
在成功时也打印；复核关闭表无「状态」列时显式声明「状态维度不适用」，由 J1/J2/J3 补足实质内容。
本仓版 `scripts/pool_cleanup_check.py` 与 `doc-scaffold` 模板已分叉（支持无状态列变体 + J1/J2/J3 + 判定面，
模板版按 5 列带状态列假设）；回推候选见 `TECH_DEBT.md` 候选区。

## 五、知识库闭环

- 路由：`KNOWLEDGE_BASE.md` 声明 vault（当前 Obsidian `demo` 程序开发 vault；注册表在 `demo/项目/README.md`）。
- 预检（读）：先按路由选库，按 frontmatter `project:` 限定范围，两级加载（先扫摘要再精读），
  单次注入 ≤ 5 条 / ≤ 1000 字。
- 蒸馏（写）：阶段完成有教训时经 `distill-lesson` skill 写原子笔记（`summary` + `provenance` 必填）；无教训不写。
- 记忆分工：经验本体入知识库；会话 memory 只留快速指针（单向权威，细节以知识库为准）。

## 六、档位制

| 档位 | 文档 | 启用条件（全部满足才升档） |
|------|------|---------------------------|
| 标准档（默认） | `AGENTS.md` + `PROJECT_REFERENCE.md` + `TO-TICKETS.md` + `DEV_LOG.md` | — |
| 完整档 | 标准档 + `CODE_WIKI.md` + `scripts/doc_sync.py` | 模块数 ≥ 8 且 文档 > 1 页 且 多场景引用（新人 / Agent / review） |

**本项目当前状态：完整档**（2026-08-15 升档；2026-12-10 补 `DOCUMENTATION_STANDARDS.md` 与三道 pre-commit 门禁）。
新增核心文档须先在本表「一、文档清单」登记角色与单一事实来源，再落盘。
