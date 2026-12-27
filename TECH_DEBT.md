# TECH_DEBT —— liikesim-rs 技术债候选池

> **未立项的评审发现**放这里，**不自动进入任何 session 的 preflight 认领**。
> 消费方式 = 显式「立项」：从候选区取出 → 转入 `TO-TICKETS.md` 活跃工单，或标记 ❌ 不立项附理由。
>
> 条目字段：编号 / 来源 / 强度 / 状态 / 归属方向。
> 强度：**强**（已量化、影响验收）/ **中**（有证据、影响可维护性）/ **弱**（推测、待验证）。

## 技术债候选区

| 编号 | 条目 | 来源 | 强度 | 状态 | 归属方向 |
|---|---|---|---|---|---|
| TD-338 | S9：27 个零引用 `tools/` 探针与判负/历史 `LS_*` 开关的去留（论文/汇报复现需求）需用户拍板 | 审计 S9 | 中 | 📝 待立项 | 工具/开关 |
| TD-339 | S10：四个超大单文件的内联测试拆分（`gui/src/road_editor.rs`、`src/network_edit.rs`、`src/vehicle_api.rs`、`src/server.rs`；低优先级可读性） | 审计 S10 | 弱 | 📝 待立项 | 结构/可读性 |
| TD-341 | V0.4.0 实验代码可读性与工具重复：`metrics.py`/`analysis.py`/`report.py` 受每票 1000 行门压缩导致超长单行（最长 >1600 字符）；`_profile_payload`/`_canonical_sha256`/`_file_sha256` 跨模块重复 | 批次 287 期末四轴（Standards/Architecture 非阻断） | 中 | 📝 待立项 | 实验/可维护性 |
| TD-342 | V0.4.0 实验跨模块契约：`ledger`/`gate_inputs` 无类型字符串键 dict、`end_policy` 在 `analysis.py` 重复解析；`cli.py`（约 640 行）混合参数/快照/持久化/并发/恢复 | 批次 287 期末四轴（Architecture 非阻断） | 中 | 📝 待立项 | 实验/架构 |
| TD-343 | V0.4.0 预注册锚点与通用化残余：G8 无独立外部冻结锚点（运行前一致改写 v2 仍通过，T-1145 前须人工/git 锚定）；`zone_mean_speed_ms` 1.0 s 网格硬编码 ramp tick；`load_profile` 默认 v1 与 CLI 默认 v2；`sample_dt` 未生效；`DEFAULT_JAR/JAVA` 本机路径；`dev_prestudy_v2` zone 0.1 s 与正式 1.0 s 口径差异 | 批次 287 期末四轴（Spec 非阻断） | 中 | 📝 待立项 | 实验/验证 |


## 复核关闭

> 完整关闭表（60 条数据行 + 表头）已逐字迁入 `devlog/2026-12-private-history-2.md`（原表逐字搬移、编号不变）。本表保留最小表头供后续关闭项登记；60 行上限由 `scripts/pool_cleanup_check.py` 的 J2 执行，超限时先把最旧行逐字迁 `devlog/` 归档再移出（本文件自 2026-12-25 起已入 Git，可经 `git log -- TECH_DEBT.md` 回溯）。

| 编号 | 条目 | 关闭理由（可由源码/文档事实复核） | 日期 |
|---|---|---|---|
| TD-334 | 统计派生表刷新顺序依赖宿主 | ❌ 不立项。GUI 控制成功和读取快照时均显式刷新，暂停改配回归已覆盖。公开读面自身仍不刷新，新增读取方或发现漏刷新时重开。 | 2026-12-27 |
| TD-313 | 期末四轴残余（批次 264，弱）：`run_edit` 每次 move 拍全量 `EditorSnapshot`（几何拖拽由「拖拽中不拍」变为每 move 克隆）；混合帧「Frame 后 Immediate」仍只 1 步撤销（旧 `history_barrier` 现状，未拆） | 批次 269 实测快照开销可接受：小夹具 `EditorSession::snapshot()` 5000 次 470.95 ms ≈ 94.2 µs/次；`runs/highM_decoded.xml` 500 次 140.51 ms ≈ 0.28 ms/次（拖拽事件级 <0.3 ms，不构成瓶颈）；混合帧单步撤销为被测试特征化的既有行为，拆开属行为变更需另立功能票，非技术债。❌ 不立项 | 2026-12-26 |
| TD-314 | 期末四轴 Falsify（批次 265，弱）：`SimRound::reset()` 与并发 `step_and_record` 交错可丢该步记账；两宿主串行不可达 | 批次 269 复核两宿主均串行：`src/server.rs::accept_loop` 一次只服务一个连接（阻塞单连接循环），`gui/src/controller.rs::WorkerCore` 由单个 worker 线程顺序处理命令；窗口当前不可达。已在 `src/sim_round.rs` 模块文档写入「宿主串行前提」（未来并发宿主须把 reset 的两锁操作并入同一临界区）。❌ 不立项 | 2026-12-26 |

## 清出机制（防膨胀）

1. 候选区只留开放条目（📝 待立项 / 🔄 进行中）；处置后整行移出候选区，
   处置详情只写 `DEV_LOG.md`。
2. ❌ 关闭条目压缩为「复核关闭」表单行摘要（保留以阻止 review 重复提出），
   该表按 **60 行**滚动保留（超限时先把最旧行逐字迁 `devlog/` 归档再移出；文档已入 Git）。
3. 处置详情不进本文件；需要追溯时查 `DEV_LOG.md` 与 `git log`（历史归档卷见 `devlog/`）。
4. **候选区空态禁写叙述**：0 项时正文只留标题 + 空表格，不写占位行。
