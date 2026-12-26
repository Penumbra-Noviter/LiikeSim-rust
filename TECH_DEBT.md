# TECH_DEBT —— liikesim-rs 技术债候选池

> **未立项的评审发现**放这里，**不自动进入任何 session 的 preflight 认领**。
> 消费方式 = 显式「立项」：从候选区取出 → 转入 `TO-TICKETS.md` 活跃工单，或标记 ❌ 不立项附理由。
>
> 条目字段：编号 / 来源 / 强度 / 状态 / 归属方向。
> 强度：**强**（已量化、影响验收）/ **中**（有证据、影响可维护性）/ **弱**（推测、待验证）。

## 技术债候选区

| 编号 | 条目 | 来源 | 强度 | 状态 | 归属方向 |
|---|---|---|---|---|---|


## 复核关闭

> 完整关闭表（60 条数据行 + 表头）已逐字迁入 `devlog/2026-12-private-history-2.md`（原表逐字搬移、编号不变）。本表保留最小表头供后续关闭项登记；60 行上限由 `scripts/pool_cleanup_check.py` 的 J2 执行，超限时先把最旧行逐字迁 `devlog/` 归档再移出（本文件不在 Git 内，无 `git log` 可回溯）。

| 编号 | 条目 | 关闭理由（可由源码/文档事实复核） | 日期 |
|---|---|---|---|
| TD-313 | 期末四轴残余（批次 264，弱）：`run_edit` 每次 move 拍全量 `EditorSnapshot`（几何拖拽由「拖拽中不拍」变为每 move 克隆）；混合帧「Frame 后 Immediate」仍只 1 步撤销（旧 `history_barrier` 现状，未拆） | 批次 269 实测快照开销可接受：小夹具 `EditorSession::snapshot()` 5000 次 470.95 ms ≈ 94.2 µs/次；`runs/highM_decoded.xml` 500 次 140.51 ms ≈ 0.28 ms/次（拖拽事件级 <0.3 ms，不构成瓶颈）；混合帧单步撤销为被测试特征化的既有行为，拆开属行为变更需另立功能票，非技术债。❌ 不立项 | 2026-12-26 |
| TD-314 | 期末四轴 Falsify（批次 265，弱）：`SimRound::reset()` 与并发 `step_and_record` 交错可丢该步记账；两宿主串行不可达 | 批次 269 复核两宿主均串行：`src/server.rs::accept_loop` 一次只服务一个连接（阻塞单连接循环），`gui/src/controller.rs::WorkerCore` 由单个 worker 线程顺序处理命令；窗口当前不可达。已在 `src/sim_round.rs` 模块文档写入「宿主串行前提」（未来并发宿主须把 reset 的两锁操作并入同一临界区）。❌ 不立项 | 2026-12-26 |

## 技术债处置记录

> 既有节（2026-12-25 批次 231、230）已逐字迁入 `devlog/2026-12-private-history-2.md`；批次 233（随 262 滚动）、236（随 263 滚动）、262（随 264 滚动）、263（随 265 滚动）、264（随 266 滚动）、265（随 267 滚动）、266（随 268 滚动）也迁入同卷（原文未改、编号不变）；保留节标题以维持 `scripts/pool_cleanup_check.py` 的 legacy 模式判定（删掉本节会切到 simplified 模式），后续处置按 `DOCUMENTATION_STANDARDS.md` 的记录约定写入并按滚动规则归档。

### 2026-12-26 批次 270（0.3.1 工程评审，TD-317 至 TD-333 立项）

评审基线为 `f2a7027`，下表行号均指该快照。原编号 S / P / A / F 分别对应规范、协议、架构与反例。强度衡量证据，执行优先级和验收条件见 `TO-TICKETS.md` 活跃表。此处记录立项，修复尚待验证。

| 编号 | 原编号 | 强度与依据 | 缺陷及触发条件 | 处置 |
|---|---|---|---|---|
| TD-317 | F1 | 强 · 实测 | `gui/src/road_editor/persistence.rs:165` 旧草稿配上外部新版指纹，恢复后保存让相位时长从 33 秒退回 20 秒。 | 立项 T-1083 |
| TD-318 | F2 | 强 · 实测 | `src/network_edit.rs:2655` 保存 a.xml 会消耗已有的 a.xml.tmp 和 a.xml.validate.tmp，写入路径另见 src/network_doc.rs:276。 | 立项 T-1084 |
| TD-319 | S1 | 中 · 静态 | `src/result_api.rs:285` 第 331 行的兜底文件名可能已被占用，检查与创建分离也会造成并发覆盖。 | 立项 T-1085 |
| TD-320 | F5 | 强 · 实测 | `tools/band_selfcheck.py:46` 原版轨迹单个速度改为 NaN 后合流速度仍判通过，缺值也未计失败。另见 tools/r5_accept.py:110。 | 立项 T-1086 |
| TD-321 | S2 | 强 · 启动计划实测 | `gui/src/experiment.rs:353` GUI 与子进程按不同目录解析同一相对路径，实测两份路网字节不同，未跑完整 sweep。 | 立项 T-1087 |
| TD-322 | A1 | 强 · 实测 | `src/result_stats.rs:530` 路口 1 配时从 20+20 改成 30+20 后，旧记录器仍报 40 秒，新记录器报 50 秒。 | 立项 T-1088 |
| TD-323 | P1 | 强 · 实测 | `src/legacy_api.rs:207` highM 前 100 秒累计 8197 条 BSM，同刻从 0 读取仅返回 2000 条且仍有积压。 | 立项 T-1089 |
| TD-324 | P2 | 强 · 实测 | `src/legacy_api.rs:183` 训练客户端默认 attributes=null 抛异常，含数字的属性列表反被接受。 | 立项 T-1090 |
| TD-325 | F6 | 强 · 边界计算 | `tools/r5_accept.py:92` 2042/3300 低于 0.619，先取三位小数会误判合格。 | 立项 T-1091 |
| TD-326 | A2 | 中 · 静态 | `gui/src/controller.rs:434` 目录差集可误收写入失败的残件或同期产生的其他 CSV。 | 立项 T-1092 |
| TD-327 | P3 | 强 · 实测 | `src/legacy_api.rs:176` afterSequence 为 −1 时静默从 0 重放 2000 条记录。 | 立项 T-1093 |
| TD-328 | P4 | 中 · 静态 | `src/legacy_api.rs:217` lastEventTimeSeconds 取交通时钟，phy_mac 的最近通信事件可能与之错开。 | 立项 T-1094 |
| TD-329 | P5 | 中 · 静态 | `src/sim/vsl.rs:521` PHY 下行消息只按 ID 找接收者，原车退出后复用 ID 的新车可能接收旧限速。 | 立项 T-1095 |
| TD-330 | F3 | 中 · 静态 | `gui/src/road_editor.rs:2524` 保存预览漏掉路段类型、上下游节点及车道方向、la_function，仍可实际写回。 | 立项 T-1096 |
| TD-331 | F4 | 强 · 实测 | `gui/src/road_editor.rs:4306` 移走源文件后放弃修改，重载失败仍返回收起结果，草稿保持脏状态。 | 立项 T-1097 |
| TD-332 | S3 | 中 · 静态 | `gui/src/experiment.rs:656` 线程启动错误被丢弃，事件通道断开未处理，任务可能永久排队。 | 立项 T-1098 |
| TD-333 | S4 | 强 · 实测 | `gui/src/experiment.rs:379` 场景自带种子，清空不写入场景计划的交互种子仍被拒绝。 | 立项 T-1099 |

### 2026-12-26 批次 268（TD-315 / TD-316 消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-315 | 立项 T-1081 | `with_sim`/`with_recorder` 不可重入写入 I5 与文档；A6 不扫清单加 `gui/src/bench.rs`；`sim_mut`/`recorder_mut` 改 `#[cfg(test)] fn`（私有）+ GUI 测试访问器闭包化（`with_sim_for_test`/`with_recorder_for_test`，44 处调用迁移）；`result_api::show_simulation_result_output` + `SimRound::export_results -> String` 去掉不可达 Option 分支；新增 `direct_borrow_accessors_are_test_only` 门禁；提交 `d2b579e` + 评审修复 `50e7551`；API-SURFACE 3 项已声明；lib 1118、GUI 386、gate 14/14 PASS（HEAD bf1cf46；评审修复 50e7551 注释对齐） |
| TD-316 | 立项 T-1082 | `src/signal.rs` `Light::from_display_name`（按 `display_name` 反查）；`gui/src/signals.rs::light_color` 经 `Light` 类型映射调色板；`phase_state_preview` 移除上游 `link_index > 0` 过滤依赖并改 `checked_sub(1)`+`usize::try_from` 显式守卫；提交 `bf1cf46`；lib 1119、GUI 388、冒烟通过、gate 14/14 PASS（HEAD bf1cf46） |

## 清出机制（防膨胀）

1. 候选区只留开放条目（📝 待立项 / 🔄 进行中）；处置后整行移出候选区，
   处置详情写入下方「技术债处置记录」。
2. ❌ 关闭条目压缩为「复核关闭」表单行摘要（保留以阻止 review 重复提出），
   该表按 **60 行**滚动保留（超限时先把最旧行逐字迁 `devlog/` 归档再移出；文档已入 Git）。
3. 处置记录按日期分节，滚动保留最近 2 节；更早的节**先原样归档、再移出本文**。
   文档已入 Git（2026-12-25 起），历史可用 `git log -p` 查；按本仓规则归档仍落 `devlog/` 各归档卷
   （如 `devlog/2026-12-private-history-2.md` 与后续同目录卷）；本地备份见 `.scratch/docs-simplify-*`。
4. **候选区空态禁写叙述**：0 项时正文只留标题 + 空表格，不写占位行。
