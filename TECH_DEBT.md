# TECH_DEBT —— liikesim-rs 技术债候选池

> 仅收有证据、有实际影响且值得回访的未立项问题。不自动认领。
> 消费方式 = 显式「立项」：从候选区取出 → 转入 `TO-TICKETS.md` 活跃工单，或标记 ❌ 不立项附理由。
>
> 条目字段：编号 / 来源 / 强度 / 状态 / 归属方向。
> 强度：**强**（已量化、影响验收）/ **中**（有证据、影响可维护性）/ **弱**（推测、待验证）。

## 技术债候选区

当前候选均为 **P2**：在扩大研究结论或控制权限前复核。强度表示证据和影响，独立于优先级。下文给出各项的复核方法与完成条件。

| 编号 | 条目 | 来源 | 强度 | 状态 | 归属方向 |
|---|---|---|---|---|---|
| TD-356 | **P2** 跨路网的方向证据不能证明数值等价 | [第二路网 v4](benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V4.md)、[单路口 v4](benchmarks/model_validation/synthetic/matrix/FORMAL_V4_REPORT.md) | 中 | 📝 待立项 | 模型精度 |
| TD-357 | **P2** highM 已知偏差对策略迁移的影响未量化 | [验收 §2.2](PROJECT_REFERENCE.md)、[ADR-11](reference/adr-1-12.md#adr-11) | 中 | 📝 待立项 | 策略迁移 |

### P2 · 模型和策略结论的适用范围

**TD-356**　仅在需要主张数值精度时，对目标路网分别预注册指标、等价界限、时间窗、样本量和统计方法。先核对需求、车辆守恒及连接器口径，再比较速度、流量、排队等效应差值及区间。区分方向一致、等价成立和证据不足，不套用 highM 验收带。2026-12-30 复核：当前无任何非-highM 路网数值精度主张，前置不成立；触发条件、ramp 优先设计与离线核算路径见 [方案](research/remaining-tech-debt-plans-2026-12-30.md)。2026-12-31 离线核算（T-1270，[报告](benchmarks/model_validation/RAMP_TOST_FEASIBILITY.md)）：v4 开发样本主指标 Rust−Java 为 +3.48%–+28.03%；±2% 9/9 单元 `not_equivalent`，±5% 8/9 `not_equivalent`+1 `insufficient`，±10% 7/9 `not_equivalent`+1 `insufficient`+1 `equivalent`（仅 `d_low/fixed-108`）；TD-356 维持候选，触发条件不变。

**TD-357**　平均在网车辆数和端到端奖励均未进带，当前值和目标带只查项目事实 §2.2。出现候选策略后，先用固定策略对照，在同一需求和观测定义下分别统计两端的停车、拥堵惩罚、出口量、奖励差及策略排序。报告相对收益的方向、区间及排序反转场景。轨迹与端到端口径分开，沿用 ADR-11，不重开调参或改带工作。2026-12-30 复核：当前无候选策略（T-1058 保持暂停），前置不成立；最小候选门槛、偏差量级与两端统计定义见 [方案](research/remaining-tech-debt-plans-2026-12-30.md)；[零仿真预分析](benchmarks/vsl/DEVIATION_SCALE_PREANALYSIS.md)显示 `mean_vehicle_count` 偏差 −4.05 辆、e2e reward 偏差 −2.83 与已归档策略效应同量级，跨引擎同速差 0.39–3.12、出口方向在 Java n=3/n=9 间变号，强分离臂排序一致但不足以支撑 1% 附近候选迁移。

## 复核关闭

> 完整关闭表（60 条数据行 + 表头）已逐字迁入 `devlog/2026-12-private-history-2.md`（原表逐字搬移、编号不变）。本表保留最小表头供后续关闭项登记；60 行上限由 `scripts/pool_cleanup_check.py` 的 J2 执行，超限时先把最旧行逐字迁 `devlog/` 归档再移出（本文件自 2026-12-25 起已入 Git，可经 `git log -- TECH_DEBT.md` 回溯）。

| 编号 | 条目 | 关闭理由（可由源码/文档事实复核） | 日期 |
|---|---|---|---|
| TD-361 | P2 1.0.5 之后的成果未进任何发行包 | ✅ 已消费（T-1323）：1.1.0 发布已携带信号导入与诊断修复；残余两项（`tools/osm_import.py` + `tools/net_import_model.py`、GUI 图文手册 `wiki/gui-guide.md` + 12 图 + 架构 SVG）已进研究包与图形版包清单。`python scripts/package_research.py --out D:/tmp/ls_pkg_374` 实测：图形版 zip 7→21 条目、研究包 124→140 条目，GUI 打包脚本自校验条目与 SHA256 通过；解压研究包后 `python tools/osm_import.py` 与 `sumo_net_import.py --help` 均可用，真实 OSM 样本转出 23 路段/36 连接器（39,454 B）。已发布的 1.1.0 资产不回填，用户可见生效随下一次发行 | 2027-01-03 |
| TD-360 | P2 图形版内没有通向文档的入口 | ✅ 已消费（T-1324）：顶栏新增「帮助」菜单（图形版手册、使用说明），`gui/src/help.rs` 按「程序目录 `wiki/gui-guide.md`/`使用说明.md` → 仓库 `wiki/gui-guide.md`/`scripts/gui_dist_usage.md`」解析，缺失时状态栏列出查过的路径；单测覆盖候选顺序、源码树解析与缺失提示；GUI debug/release 测试全过，图形版包内实测含手册与 12 图。菜单点击已用 Computer Use 真机验证：先点「帮助」再点两项（按下-移 1 像素-松开），默认程序分别打开 `wiki/gui-guide.md` 与 `scripts/gui_dist_usage.md`（验证用的是仓库构建 exe，走仓库回落；包内路径由单测与包内容核对覆盖） | 2027-01-03 |
| TD-359 | P2 研究包依赖预检把维护机的绝对路径当最终回退 | ✅ 已消费（T-1296/T-1297，复核修复 `9757d12`）：预检链（`execution.java_path`/`jar_path`、`tools/e2e_restart_smoke.py`）不再以固定课程目录为末级回退，同级布局不存在时返回约定位置，课程目录外的包上修复前零输出 exit 0、修复后列五项缺失 exit 1（实测）；依赖齐全时打印一行摘要；`gate --full` 的 `proto_smoke`/`corpora` 段改由 gate 显式传 `--net networks/highM.xml`，隐藏该文件后两段变无法判定（实测），门禁输入由 `scripts/package_research.py --baselines` 提供。`tools/multi_io_validation.py` 的同类常量被 v1–v7 profile 哈希锁定，保留并由 `HANDOFF.md` §5 说明 | 2027-01-01 |
| TD-358 | P2 现有控制权限下未识别稳定收益机会 | ✅ 已消费（T-1233）：[现有权限审计](benchmarks/vsl/EXISTING_PERMISSIONS_AUDIT.md) 复核 63 组 0 组成本 CI 下界 >1%（48 个干预臂中 43 有响应、32 出口≤2% 但无交集）；决策时特征可分性未超多数类基线；停止同权限网格，扩展权限另行 ADR 与批准 | 2026-12-30 |
| TD-346 | P1 多入口多出口高速的限速响应不稳定 | ✅ 已消费：新增 v6 预注册/采样/组级评估，正式矩阵 12 会话清空、判定 supported（[报告](benchmarks/model_validation/synthetic/matrix/FORMAL_V6_REPORT.md)、[ADR-49](reference/adr.md#adr-49)） | 2026-12-30 |
| TD-347 | P1 双路口基线恢复窗缺少下游支路穿越 | ✅ 已消费：新增 v7 预注册/逐周期恢复评估，正式矩阵 18 会话清空、判定 supported（[报告](benchmarks/model_validation/synthetic/matrix/FORMAL_V7_REPORT.md)、[ADR-49](reference/adr.md#adr-49)） | 2026-12-30 |
| TD-355 | 稳定交付检查表缺少同一候选版本的综合证据 | ✅ 已消费（T-1232）：[路线图 1.0.0 检查表](research/roadmap-0.5-to-1.0.md)按候选 `d0803d3` 与对应发行包逐项回填并链接证据；完整验收见 [交付验收记录](research/delivery-acceptance-2026-12-30.md)，注明人工交互走查未验证等边界 | 2026-12-30 |
| TD-354 | 合成矩阵复核依赖原程序路径，跨机构建后难以复算 | ✅ 已消费（T-1231）：`verify_matrix_dir` 增加程序路径覆盖、缺失/漂移/迁移分项与 `archive_only_ok`/`unverified`；`test_verify_is_portable_across_archive_and_program_paths` 覆盖仅搬移归档、同字节程序换路径、替换构建、缺程序、篡改单元 | 2026-12-30 |
| TD-353 | 新版 GUI 与研究包缺少脱离开发目录的联合验收 | ✅ 已消费（T-1230）：`preflight.py` 按 `--feature highm/cross-engine/ramp/all` 分项检查并给出 `LIIKESIM_*`/命令行配置方式；包外 `D:/tmp` 解压实测 run/check/recompute、GUI `--bench`/真窗口冒烟、缺 Python/JRE/JAR/训练程序/观察器模拟见 [验收记录](research/delivery-acceptance-2026-12-30.md) | 2026-12-30 |
| TD-352 | 研究包清单未覆盖新增合成路网和验证工具 | ✅ 已消费（T-1229）：`research_files` 覆盖七张主路网、两个需求变体、合成 v1–v5 预注册/校验、采样/验证/矩阵工具与 `traj_diag.exe`；`test_research_kit.py` 校验包内独立解压可跑只读检查与最小生成 | 2026-12-30 |
| TD-351 | 对比报告入口只识别 highM 实验格式 | ✅ 已消费（T-1228）：`compare.rs` 识别 highM `cases.csv`、研究包 `metrics_by_run.csv`、合成矩阵 `manifest+inventory` 清单；复核报告单位/口径提示、来源导出、重复配对键拒绝、真实三类归档与无窗渲染测试 | 2026-12-30 |
| TD-350 | 场景编辑与合成路网需求配置尚未衔接 | ✅ 已消费（T-1227）：`scenario.rs` 新增 `NetworkDemandModel`/`NetworkDemandPanel` 按实际 `<carInput>` 分段编辑/派生副本保存重开与 SHA-256 指纹核对（多入口、非对称路口实测，原始资产不覆盖，不支持拓扑明确报错） | 2026-12-30 |
| TD-349 | highM 批量实验的逐窗统计无法直接逐车回放 | ✅ 已消费（T-1226）：回放入口识别逐窗汇总归档并给出可用分析范围，复跑/重采集记录按 `rerun`/`-repro`/`source` 标明来源；真实归档同步跳转、缺帧、路网/采样间隔拒绝与成本调查见 [调查记录](research/highm-replay-investigation-2026-12-30.md) | 2026-12-30 |
| TD-348 | GUI 缺少从编辑到报告导出的连续验收记录 | ✅ 已消费（T-1225）：`experiment/tests.rs::continuous_acceptance_edit_config_run_compare_replay_export` 在同一可写副本串起编辑/保存重开、场景种子、失败历史/暂停/续跑、对比导出、回放（有轨迹与汇总两条路径）并核对来源一致 | 2026-12-30 |
| TD-345 | 矩阵续跑成功后离线复核误报额外会话 | ✅ 已消费（T-1222）。[中断现场](benchmarks/model_validation/synthetic/matrix/PLAN.md)保留在各路网目录，连续中断分次编号。[回归测试](tests/test_synthetic_matrix.py)覆盖续跑后复核、封签保留、损坏或失败单元不重跑及同名额外会话拒绝。 | 2026-12-30 |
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
