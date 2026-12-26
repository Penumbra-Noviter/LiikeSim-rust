# TECH_DEBT —— liikesim-rs 技术债候选池

> **未立项的评审发现**放这里，**不自动进入任何 session 的 preflight 认领**。
> 消费方式 = 显式「立项」：从候选区取出 → 转入 `TO-TICKETS.md` 活跃工单，或标记 ❌ 不立项附理由。
>
> 条目字段：编号 / 来源 / 强度 / 状态 / 归属方向。
> 强度：**强**（已量化、影响验收）/ **中**（有证据、影响可维护性）/ **弱**（推测、待验证）。

## 技术债候选区

| 编号 | 条目 | 来源 | 强度 | 状态 | 归属方向 |
|---|---|---|---|---|---|
| TD-311 | 架构审查 C6（中）：`phaseState` char→Light→显示名三份实现（内核 `signal.rs::light_of_char`、`sim/view.rs` 字符串、GUI `phase_state_light` + ui.rs 两份 RGB 映射）；T-1060/1062 新增 GUI 第三份，无防漂移测试（`src/signal.rs:634-641`、`src/sim/view.rs:1144-1155`、`gui/src/road_editor.rs:4794-4830`） | 架构审查 2026-12-26（`D:\tmp\architecture-review-20261226-1030.html` C6） | 中 | 📝 待立项 | 信号/GUI |
| TD-312 | 期末四轴 Architecture（批次 263，中）：`CommitPolicy::DirectNone` 的 20/28 个写入点仍由调用方手工配对草稿行（`refresh` 由网关结构拥有仅 8/28；`update_car_route` 手工镜像 `car_route_no` 级联，级联变更而漏镜像时下一次 update 会解析漂移草稿写回模型，save 前无检测）；`DirectOverwrite(&[&str])` 族名用字符串无编译期校验（拼错静默跳过重建）（`gui/src/road_editor.rs:1851,1866`） | 期末四轴 Architecture 残余（批次 263） | 中 | 📝 待立项 | GUI/编辑器 |
| TD-313 | 期末四轴残余（批次 264，弱）：`run_edit` 每次 move 拍全量 `EditorSnapshot`（几何拖拽由「拖拽中不拍」变为每 move 克隆，未实测性能影响）；混合帧「Frame 后 Immediate」仍只 1 步撤销（旧 `history_barrier` 现状，保留并特征化未拆；拆开属行为变更，需另立） | 期末四轴 Falsify/Architecture（批次 264） | 弱 | 📝 待立项 | GUI/编辑器 |
| TD-314 | 期末四轴 Falsify（批次 265，弱，既有缺陷非回归）：`SimRound::reset()` 先释放 sim 锁再取 recorder 清账，若与并发 `step_and_record` 交错，可丢掉该步记账（sim 已前进一步而轨迹无该步样本）；旧 `ServerState::reset_round` 同形；两宿主目前串行不可达，仅未来并发宿主有风险（`src/sim_round.rs:92-95`） | 期末四轴 Falsify（批次 265） | 弱 | 📝 待立项 | 内核/服务端 |
| TD-315 | 期末四轴小项（批次 265，弱）：`SimRound::with_sim` 不可重入未写入 I5 文档；`gui/src/bench.rs` 为唯一扫外 `.step()`（非回合宿主，未列入不扫清单）；`sim_mut`/`recorder_mut` 为 `pub` 但生产段零调用（仅 GUI `cfg(test)` 访问器用）；`export_results` 对常量命令的 `Option` `None` 支路不可达（`src/sim_round.rs:59-62,71-78,110-114,471-476`） | 期末四轴 Falsify/Architecture（批次 265） | 弱 | 📝 待立项 | 内核/服务端 |


## 复核关闭

> 完整关闭表（60 条数据行 + 表头）已逐字迁入 `devlog/2026-12-private-history-2.md`（原表逐字搬移、编号不变）。本表保留最小表头供后续关闭项登记；60 行上限由 `scripts/pool_cleanup_check.py` 的 J2 执行，超限时先把最旧行逐字迁 `devlog/` 归档再移出（本文件不在 Git 内，无 `git log` 可回溯）。

| 编号 | 条目 | 关闭理由（可由源码/文档事实复核） | 日期 |
|---|---|---|---|

## 技术债处置记录

> 既有节（2026-12-25 批次 231、230）已逐字迁入 `devlog/2026-12-private-history-2.md`；批次 233（随 262 滚动）、236（随 263 滚动）、262（随 264 滚动）、263（随 265 滚动）也迁入同卷（原文未改、编号不变）；保留节标题以维持 `scripts/pool_cleanup_check.py` 的 legacy 模式判定（删掉本节会切到 simplified 模式），后续处置按 `DOCUMENTATION_STANDARDS.md` 的记录约定写入并按滚动规则归档。

### 2026-12-26 批次 265（TD-310 消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-310 | 立项 T-1076 / T-1077 | 新增 `src/sim_round.rs` `SimRound { sim: Mutex<Simulator>, recorder: Mutex<ResultRecorder> }`：`step_and_record`（每步恰一次 record，锁序 sim→recorder）/`reset`（不同锁嵌套）/`replace_sim`（换内核+清账）/`export_results`（`result_api::dispatch("showSimulationResult")`）；`ServerState` 薄委托保持全部既有签名；GUI `WorkerCore` 持 `round: SimRound`，`advance_steps`/`load_network`/`reset`/`export_results` 经 owner；过期文档真实化 + A6 扫描含 `gui/src/controller.rs`；提交 `2255c02` / `3d7e733`；主库 1114+7、GUI 378 passed、冒烟通过、gate 14/14 PASS（G1 逐字节不变）；残余 → TD-314 / TD-315 |

### 2026-12-26 批次 264（TD-309 消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-309 | 立项 T-1073 / T-1074 / T-1075 | 新增 `gui/src/road_editor/txn.rs`：`EditTransactions`/`run_edit(TxnTiming::{Immediate,Frame,Drag(DragSlot)}, label, op, message)` + `begin_frame`/`note_frame_mutation`/`end_frame`/`note_command_outcome` + 三 `DragSlot`；帧末合并从 `ui.rs` 移入 seam；UI/表族/画布单击/拖拽/几何写入全走 seam（T-1074 拆拖拽、T-1075 拆画布/几何）；undo 归 `EditorSession::push_undo`、persist 归 `mark_persist_pending`；D1（无行为 delta；F1a 几何成功清 error、帧内画布 Immediate 屏障为已声明归一化）；提交 `621987d`/`78a8849`/`92ccba2`/`d2bc1ae`；GUI 371 passed、冒烟通过、gate 14/14 PASS；残余 → TD-313 |

## 清出机制（防膨胀）

1. 候选区只留开放条目（📝 待立项 / 🔄 进行中）；处置后整行移出候选区，
   处置详情写入下方「技术债处置记录」。
2. ❌ 关闭条目压缩为「复核关闭」表单行摘要（保留以阻止 review 重复提出），
   该表按 **60 行**滚动保留（超限时先把最旧行逐字迁 `devlog/` 归档再移出；文档已入 Git）。
3. 处置记录按日期分节，滚动保留最近 2 节；更早的节**先原样归档、再移出本文**。
   文档已入 Git（2026-12-25 起），历史可用 `git log -p` 查；按本仓规则归档仍落 `devlog/` 各归档卷
   （如 `devlog/2026-12-private-history-2.md` 与后续同目录卷）；本地备份见 `.scratch/docs-simplify-*`。
4. **候选区空态禁写叙述**：0 项时正文只留标题 + 空表格，不写占位行。
