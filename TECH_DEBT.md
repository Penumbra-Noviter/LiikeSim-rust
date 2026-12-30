# TECH_DEBT —— liikesim-rs 技术债候选池

> 仅收有证据、有实际影响且值得回访的未立项问题。不自动认领。
> 消费方式 = 显式「立项」：从候选区取出 → 转入 `TO-TICKETS.md` 活跃工单，或标记 ❌ 不立项附理由。
>
> 条目字段：编号 / 来源 / 强度 / 状态 / 归属方向。
> 强度：**强**（已量化、影响验收）/ **中**（有证据、影响可维护性）/ **弱**（推测、待验证）。

## 技术债候选区

| 编号 | 条目 | 来源 | 强度 | 状态 | 归属方向 |
|---|---|---|---|---|---|
| TD-345 | 矩阵续跑把未密封目录备份到 `sessions/` 下，随后 `--verify` 会把 `.interrupted` 计作额外会话。建议分离备份与会话目录，保留对多余会话的拒绝。 | T-1220 在 v4 smoke 副本仅新增空的 `rust__control__default.interrupted` 目录即复现，`integrity_match` 和 `inventory_match` 由真变假。T-1217 用例只查续跑清单。 | 强 | 📝 待立项 | 矩阵复核 |


## 复核关闭

> 完整关闭表（60 条数据行 + 表头）已逐字迁入 `devlog/2026-12-private-history-2.md`（原表逐字搬移、编号不变）。本表保留最小表头供后续关闭项登记；60 行上限由 `scripts/pool_cleanup_check.py` 的 J2 执行，超限时先把最旧行逐字迁 `devlog/` 归档再移出（本文件自 2026-12-25 起已入 Git，可经 `git log -- TECH_DEBT.md` 回溯）。

| 编号 | 条目 | 关闭理由（可由源码/文档事实复核） | 日期 |
|---|---|---|---|
| TD-344 | 五类合成路网矩阵中断后续跑 | ✅ 已消费（T-1217）：`--resume` 可从仅有 `inputs.json` 与部分密封单元的中断目录恢复，缺少最终 `manifest.json` 时自动重建运行清单 | 2026-12-30 |
| TD-338 | S9 收尾：探针与拟废弃开关 | ✅ 已消费（T-1175 / T-1181）：16 个零引用探针归档 `tools/archive/`；`LS_ENTRY_FREE_S`/`LS_CONN_HOLD`/`LS_CONN_HOLD_GAP`（T-1175）与 `LS_CONN_GAP`/`LS_INIT_GAP_CONSISTENT`/`LS_MAND_STOP`（T-1181）退役，`LS_*` 42→36，默认 G1 不变 | 2026-12-29 |
| TD-343 | V0.4.0 预注册锚点与通用化残余 | ✅ 已消费（T-1152 / `a521c2e`）：`preregistration.PREREG_ANCHORS` 记录 v1–v4 canonical SHA-256 外部冻结锚点，`load_preregistration`/`prereg_snapshot`/`resolve_prereg_snapshot`/G8 均校验（改 `revision_log` 也触发 G8 失败）；`load_profile` 默认 v4（历史版本显式 `preregistration_path`）；`sample_dt` 必须等于 `tick_s`（不等报 `ProfileError`）；jar/java 默认路径支持 `LIIKESIM_JAR`/`LIIKESIM_JAVA`/`JAVA_HOME`；`dev_prestudy_v2` 的 0.1 s zone 口径差异已在 `metrics.py`/`report.py` 注释与公式串注明（历史预研文件不改） | 2026-12-28 |
| TD-342 | V0.4.0 实验跨模块契约 | ✅ 已消费（T-1151 / `5339a3d`/`49eb7f3`/`d37ccef`）：`metrics.py` 新增 `LedgerData`/`GateInputsData`/`RunMetricsResult` TypedDict 契约；`profile.demand_end_policy` 收敛 end_policy 解析（`analysis._check_g4` 调用）；`cli.py` 职责拆为 `preregistration.py`（加载/快照）、`execution.py`（指纹/记录/attempt/输出守卫）、`formal.py`、`smoke.py`，`cli.py` 仅保留参数解析与分派（583→156 行） | 2026-12-28 |
| TD-341 | V0.4.0 实验代码可读性与工具重复 | ✅ 已消费（T-1150 / `74275ca`/`a067b2b`/`737dcb6`/`eb87dfb`）：`canonical_sha256`/`file_sha256`/`profile_payload`/`timing_payload` 单一 owner 归 `profile.py`（`server`/`observer`/`cli`/`report`/`analysis` 复用）；`metrics.py`/`analysis.py`/`report.py` ruff 分段重排且 AST 等价，`>1600` 字符单行归零（残余最长 746 字符为既有 docstring） | 2026-12-28 |
| TD-339 | S10：四个超大单文件的内联测试拆分（低优先级可读性） | ❌ 不立项。四个文件 top-level `mod tests` 分别占 8429/7195/2342/1894 行（`gui/src/road_editor.rs`/`src/network_edit.rs`/`src/vehicle_api.rs`/`src/server.rs`）；现行 `gate.py` 的 churn 口径按 `git show -w --numstat` 计搬移（纯搬移不再免计，T-1127），单文件整段拆出即超 1000 行上限且无行为收益；若未来恢复搬移豁免或调整 churn 口径可重开 | 2026-12-28 |
| TD-334 | 统计派生表刷新顺序依赖宿主 | ❌ 不立项。GUI 控制成功和读取快照时均显式刷新，暂停改配回归已覆盖。公开读面自身仍不刷新，新增读取方或发现漏刷新时重开。 | 2026-12-27 |
| TD-313 | 期末四轴残余（批次 264，弱）：`run_edit` 每次 move 拍全量 `EditorSnapshot`（几何拖拽由「拖拽中不拍」变为每 move 克隆）；混合帧「Frame 后 Immediate」仍只 1 步撤销（旧 `history_barrier` 现状，未拆） | 批次 269 实测快照开销可接受：小夹具 `EditorSession::snapshot()` 5000 次 470.95 ms ≈ 94.2 µs/次；`runs/highM_decoded.xml` 500 次 140.51 ms ≈ 0.28 ms/次（拖拽事件级 <0.3 ms，不构成瓶颈）；混合帧单步撤销为被测试特征化的既有行为，拆开属行为变更需另立功能票，非技术债。❌ 不立项 | 2026-12-26 |
| TD-314 | 期末四轴 Falsify（批次 265，弱）：`SimRound::reset()` 与并发 `step_and_record` 交错可丢该步记账；两宿主串行不可达 | 批次 269 复核两宿主均串行：`src/server.rs::accept_loop` 一次只服务一个连接（阻塞单连接循环），`gui/src/controller.rs::WorkerCore` 由单个 worker 线程顺序处理命令；窗口当前不可达。已在 `src/sim_round.rs` 模块文档写入「宿主串行前提」（未来并发宿主须把 reset 的两锁操作并入同一临界区）。❌ 不立项 | 2026-12-26 |

## 清出机制（防膨胀）

1. 候选区只保留开放条目（📝 待立项 / 🔄 进行中）。处置后移出，已有结论直接引用。
2. ❌ 关闭条目压缩为「复核关闭」表单行摘要（保留以阻止 review 重复提出），
   该表按 **60 行**滚动保留（超限时先把最旧行逐字迁 `devlog/` 归档再移出；文档已入 Git）。
3. 处置详情不进本文件；需要追溯时查 `DEV_LOG.md` 与 `git log`（历史归档卷见 `devlog/`）。
4. **候选区空态禁写叙述**：0 项时正文只留标题 + 空表格，不写占位行。
