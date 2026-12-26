# TECH_DEBT —— liikesim-rs 技术债候选池

> **未立项的评审发现**放这里，**不自动进入任何 session 的 preflight 认领**。
> 消费方式 = 显式「立项」：从候选区取出 → 转入 `TO-TICKETS.md` 活跃工单，或标记 ❌ 不立项附理由。
>
> 条目字段：编号 / 来源 / 强度 / 状态 / 归属方向。
> 强度：**强**（已量化、影响验收）/ **中**（有证据、影响可维护性）/ **弱**（推测、待验证）。

## 技术债候选区

| 编号 | 条目 | 来源 | 强度 | 状态 | 归属方向 |
|---|---|---|---|---|---|
| TD-307 | 架构审查 C2（强）：epoch 作用域查看器状态没有单一 owner——7 个组件各自持有 epoch 游标 + `sync_epoch`，`drain_events` 需 5 次显式同步并手清 `nmv_trails`；新增派生状态必须记得注册（`gui/src/app.rs:642-733` 与 `events/plot/inspect/control_panel/results/results_panel/interp.rs`） | 架构审查 2026-12-26（`D:\tmp\architecture-review-20261226-1030.html` C2） | 强 | 📝 待立项 | GUI/查看器 |
| TD-308 | 架构审查 C3（中）：`EditorSession` 的 model→draft-row 同步靠调用方手工刷新（18 张草稿表；拓扑操作绕过表族命令需链式 refresh；T-1048 期末 Critical 漏刷新致保存被阻）（`gui/src/road_editor.rs:1074-1107,1721-1930,2427-2643`） | 架构审查 2026-12-26（`D:\tmp\architecture-review-20261226-1030.html` C3） | 中 | 📝 待立项 | GUI/编辑器 |
| TD-309 | 架构审查 C4（中）：编辑器 undo/rollback/persist 三套事务实现（`transact` 立即撤销 / 表命令延后到帧末合并 / 画布与拖拽手写 snapshot+restore+push_undo）；TD-261 与 review-187 F4 已见漂移（`gui/src/road_editor.rs:3439-3505,3978-4215,4507-4746`） | 架构审查 2026-12-26（`D:\tmp\architecture-review-20261226-1030.html` C4） | 中 | 📝 待立项 | GUI/编辑器 |
| TD-310 | 架构审查 C5（中）：仿真回合生命周期两宿主各写一份（`ServerState::step_and_record/reset_round` 与 GUI `WorkerCore::advance_steps/reset`），`src/result.rs` 文档仍声称 ServerState 单一生命周期 owner（已过期）（`src/server_state.rs:40-103`、`gui/src/controller.rs:200-467`、`src/result.rs:88-95,138`） | 架构审查 2026-12-26（`D:\tmp\architecture-review-20261226-1030.html` C5） | 中 | 📝 待立项 | 内核/服务端 |
| TD-311 | 架构审查 C6（中）：`phaseState` char→Light→显示名三份实现（内核 `signal.rs::light_of_char`、`sim/view.rs` 字符串、GUI `phase_state_light` + ui.rs 两份 RGB 映射）；T-1060/1062 新增 GUI 第三份，无防漂移测试（`src/signal.rs:634-641`、`src/sim/view.rs:1144-1155`、`gui/src/road_editor.rs:4794-4830`） | 架构审查 2026-12-26（`D:\tmp\architecture-review-20261226-1030.html` C6） | 中 | 📝 待立项 | 信号/GUI |


## 复核关闭

> 完整关闭表（60 条数据行 + 表头）已逐字迁入 `devlog/2026-12-private-history-2.md`（原表逐字搬移、编号不变）。本表保留最小表头供后续关闭项登记；60 行上限由 `scripts/pool_cleanup_check.py` 的 J2 执行，超限时先把最旧行逐字迁 `devlog/` 归档再移出（本文件不在 Git 内，无 `git log` 可回溯）。

| 编号 | 条目 | 关闭理由（可由源码/文档事实复核） | 日期 |
|---|---|---|---|

## 技术债处置记录

> 既有两节（2026-12-25 批次 231、2026-12-25 批次 230）已逐字迁入 `devlog/2026-12-private-history-2.md`（原文未改、编号不变）；保留节标题以维持 `scripts/pool_cleanup_check.py` 的 legacy 模式判定（删掉本节会切到 simplified 模式），后续处置按 `DOCUMENTATION_STANDARDS.md` 的记录约定写入并按滚动规则归档。

### 2026-12-25 批次 236（TD-303 消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-303 | 立项 T-1040 | `AGENTS.md` §4/§6 实现史/事故展开逐字迁 `devlog/2026-12-agents-history.md`（迁出前原文）；现行区只留执行规矩/阈值/命令/指针；`scripts/doc_sync.py::DOCS` + `devlog/INDEX.md` 同步；提交见 `git log --grep T-1040` |

### 2026-12-25 批次 233（TD-302 / TD-304 / TD-305 / TD-306 消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-302 | 立项 T-1034 | `doc_sync --check` 注释卫生段：`scripts/comment_history_baseline.json`（3 文件 / 18 标记）只拦新增/增加的历史标记（反引号路径与 `§` 坐标豁免）；`5a3fb0f` |
| TD-304 | 立项 T-1035 | `PROJECT_REFERENCE.md` §2.2/§2.3/§3/§5 历史逐字迁 `devlog/2026-12-project-reference-history.md`（500 行）；现行区保留当前验收/基线/标定/编号索引/环境事实；`1f6fbcc` |
| TD-305 | 立项 T-1036 | `wiki/test-list.md` 改为计数表 + 「源文件 + 测试名」指纹摘要，明细按需 `doc_sync --inventory`；`5a3fb0f` |
| TD-306 | 立项 T-1037 | `DOCS` 补登 27 卷 devlog + 新归档卷（52→80），新增 `check_docs_coverage` 守卫 + 测试；`5a3fb0f` |

## 清出机制（防膨胀）

1. 候选区只留开放条目（📝 待立项 / 🔄 进行中）；处置后整行移出候选区，
   处置详情写入下方「技术债处置记录」。
2. ❌ 关闭条目压缩为「复核关闭」表单行摘要（保留以阻止 review 重复提出），
   该表按 **60 行**滚动保留（超限时先把最旧行逐字迁 `devlog/` 归档再移出；文档已入 Git）。
3. 处置记录按日期分节，滚动保留最近 2 节；更早的节**先原样归档、再移出本文**。
   文档已入 Git（2026-12-25 起），历史可用 `git log -p` 查；按本仓规则归档仍落 `devlog/` 各归档卷
   （如 `devlog/2026-12-private-history-2.md` 与后续同目录卷）；本地备份见 `.scratch/docs-simplify-*`。
4. **候选区空态禁写叙述**：0 项时正文只留标题 + 空表格，不写占位行。
