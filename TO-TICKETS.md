# TO-TICKETS —— liikesim-rs 任务池

> **本文件是仓库内唯一任务池（已立项工单）**。任何 session 的 preflight 只读本文件，
> 自动认领为任务范围。未经立项的评审候选一律放 `TECH_DEBT.md`，**不进本文件**。
>
> 状态：📝 已录入 / 🔄 进行中 / ✅ 已完成 / ❌ 不立项
> 维护节奏：开工前改 🔄；会话结束 commit 前把完成的移入「已完成归档」（活跃表**禁止** ✅ 滞留）。
> 本仓库自 2026-11-26 起为 git 仓库（`master`），每票一个 commit；自 2026-12-25 起全部开发文档（含本文件、`TECH_DEBT.md`/`DEV_LOG.md`/`AGENTS.md`/`devlog/`）纳入 Git，归档改动随提交保存并以 `devlog/` + 证据核对（规范见 `DOCUMENTATION_STANDARDS.md` §2.5）。


## 活跃工单

| 编号 | 标题 | 状态 | 来源 | 归属方向 |
|---|---|---|---|---|
| T-1064 | 编辑器画布绘制新路段/几何（T-1063 剩余） | ⏸ 留作后续（2026-12-26 用户确认） | ADR-32 / `research/gui-gap-and-roadmap-2026-12-21.md` | GUI/编辑器 |
| T-1058 | 多场景 RL 训练方法复验（T-1052 剩余；需实际训练资源） | ⏸ 留作后续（2026-12-26 用户确认） | ADR-32 / `research/experiment-readiness-2026-12-24.md` | 实验/训练 |

> 批次 278 已归档，活跃表仅留暂停项。


> 编号规则：百位 = 批次（M1 = `T-1xx` … M6 = `T-6xx`），`T-8xx` 为独立工程。
> 历史立项、路线图共同注意事项与数量闭合流水已归入下方归档、`DEV_LOG.md` 与 `devlog/INDEX.md`，此处只保留当前状态与指针。

## 已完成归档

### 批次 278（2026-12-27）—— S8a 化石清理 + TD-336 诊断 CLI 去重

| 票 | 结果一句话 |
|---|---|
| T-1128 | 清除 `--skip-private-docs`/`PRIVATE_DOCS`/`skip_private_docs` 兼容路径与模板遗留 `_KNOWN_EXTERNAL` 豁免；`doc_sync`/`doc_standards`/`gate` 与测试/文档同步；新增 5 测试；`72bb62a` |
| T-1129 | 抽取 `src/bin/common/mod.rs` 单份实现 `parse_diag` / `sim_diag` 重复的 CLI 解析、退出码 0/1/2 分派、用法打印与路网加载/空路网拒绝；两二进制只留各自 `USAGE`、业务输出与专属测试，9 个同名共享测试合并为单份；`tools/test_name_baseline.json` 显式重锚，`wiki/test-list.md` / `CODE_WIKI.md` 机械标记重算；TD-336 处置；`ce64b8b` |

### 批次 277（2026-12-27）—— S4/S5 门禁减负

| 票 | 结果一句话 |
|---|---|
| T-1125 | 退役 `TEST_MIN_*` 测试地板与 `doc_sync` 测试地板副本校验/自检；`judge_tests` 只判 exit 0 / failed 0 / 有 `test result:`；`test_names` 移入 `--fast`（CI 生效）；保留 `test_name_diff.py` + `wiki/test-list.md`；`8274fb7` |
| T-1126 | `WARNING_MAX` 18→0；自检样本与 3 处 Rust 注释同步；`3751cd0` |
| T-1127 | `churn` 删除 `--estimate-*`、`ESTIMATE_RATIO`、1.5× 提示与 ANSI `--color-moved` 解析；保留 `git show -w --numstat` + 机械行扣除判人写 ≤1000；搬移例外人工贴证据；AGENTS/DOCUMENTATION_STANDARDS/wiki/tools/两处测试注释同步；`523c25f` |

### 批次 276（2026-12-27）—— 治理止血与可移植性

| 票 | 结果一句话 |
|---|---|
| T-1119 | `parse_diag` / `sim_diag` 改命令行路网路径、退出码 0/1/2、空/空白路网拒绝与可读错误；`wiki/debugging.md` §10.2 用法示例；两二进制各 10 测试（本批共 20）；`12fc2df` + 审核修复 `00115e7` |
| T-1120 | 修正过期事实：`traj_diag` 约 2–5 s、e2e 出处补 T-1108 复测、ADR 范围到 ADR-34、已知差异注记 #1–#65；`96b1297` |
| T-1121 | `wiki/tools.md` 顶部按日常入口 / 兼容对拍 / 历史复验分层导航（不移动工具）；`README.md` 指针；`4f38a1e` + 审核修复 `00115e7` |
| T-1122 | `wiki/switches.md` 42 个 `LS_*` 状态列（当前 17 / 历史 22 / 拟废弃候选 3）与历史「25」注记限定；`CODE_WIKI.md` §6 指针；未改默认值/源码；`82fed4e` |
| T-1123 | `gui/build.rs` 编译期注入发行号/提交号，GUI `--help`/启动/bench 显示横幅；打包脚本注入并校验横幅、`-SkipBuild` 失配即失败；未改 Cargo 文件；`8325351` + 审核修复 `00115e7` |
| T-1124 | 删除 `scripts/doc_sync.py` 重复 `@classmethod` 一行，无行为变化；`692a42f` |

### 批次 275（2026-12-27）—— canonical 主路网专用目录

- T-1118 新建 `networks/` 专用目录：只放两份 canonical 主路网（`highM.xml`、`ramp_merging_into_the_road_network.xml`）与 [索引](networks/README.md)，不搬动既有 fixture；`README.md`、`wiki/file-tree.md` 同步目录入口（本批收尾提交）。

### 批次 274（2026-12-27）—— 评审建议处理与新路网入库

- T-1116 处理批次 273 评审 3 条非阻断建议：正式矩阵数字单源归 [FORMAL_RESULTS.md](benchmarks/vsl/FORMAL_RESULTS.md)、`PROJECT_REFERENCE.md` §5.7 指针与 §5.6–§5.7 基准索引、过程偏差记录（`fe9c453`）。
- T-1117 新路网 `ramp_merging_into_the_road_network.xml` 入库并接入 `model_validation` 场景 `ramp_merging`（拓扑 4/11/2/4/0/2/1，120 s 轨迹可复现），报告与文档同步（本批收尾提交）。

### 批次 273（2026-12-27）—— 预注册正式非训练实验矩阵

- T-1114 按冻结预注册完成验证集（3 场景 × 恒 90/108）选参，胜者固定 108 km/h（`d734e6e`）。
- T-1115 完成测试集恒 108 与反馈两臂、离线判定 `no_engineering_benefit`（出口损失超过 2% 护栏），并独立复核二进制、反馈动作日志与场景生成（本批收尾提交）。结果见 [正式矩阵结果](benchmarks/vsl/FORMAL_RESULTS.md)。

### 批次 272（2026-12-27）—— P1-4 与 TD-335

- T-1111 冻结 [VSL 预注册方案](benchmarks/vsl/PREREGISTRATION.md)与独立场景，开发回放通过（`db19835`）。
- T-1112 离线配对成本四态判定与逐窗账本核验（`2030b50`、`e5af365`）。下次复核应确认开发记录仍被拒绝、正式测试集未用于选参、结果是否返工。
- T-1113 仅数值越界对齐原版 BSM 错误前缀（`12479f5`），非数值输入响应保持原样。

### 批次 271 第三批（2026-12-27）—— 复核报告 P1-2 / P1-3（T-1104–T-1110）

| 票 | 结果一句话 |
|---|---|
| T-1104 | `result_api` 扫描门禁按完整函数名校验 4 个落盘生产函数并内置变异四杀 + 覆盖截断反例；测试辅助函数移回测试模块；真实创建/写入/锁定失败用例保留；`e68dedd` |
| T-1105 | GUI 回执源码门禁共享词法掩码（注释/字符串屏蔽）只认真实调用并加仅注释反例；真实回执用例覆盖异步新增无关文件/残件/部分失败映射；GUI 401→403；`a66a1b6` |
| T-1106 | 原版在线双端探针确认 `-0.5` 等向零截断为 0 合法；实现按 `Number.longValue()` 截断后再判界，新增六样本测试；`wiki/socket-api.md` 记政策；`a9484f4` |
| T-1107 | 周期末桶=完整周期、样本按完整桶区间归属（不截断于 `time`）文档与断言统一；主库/GUI 边界用例（time=25/30/31）覆盖；`c2f36cd` |
| T-1108 | 固定条件下启动器单路与手工直连均完整通过（exit 0、36,000 步全 ok、114 窗、同值、无残留监听）；原异常未复现/未定因；中断不计吞吐样本由断言与报告口径锁定；`5c0c724` |
| T-1109 | 新增 `tools/test_name_diff.py`（相对基线缺失测试名分跨平台/Windows 特有报告，改名/合并须显式申报）+ `gate.py --full` 的 `test_names` 段（15 段）+ `tools/local_verify.py` 本地双 Cargo 入口；`66c1cd3` |
| T-1110 | `entry_gap_extra` 示例更新为当前 3.5 码基下 2.0/2.5 实测并标注旧 5.0 历史；`TECH_DEBT.md` 去掉「未入 Git」旧句；`be276d2` |

### 批次 271 第二批（2026-12-27）—— 复核报告 P1-1（T-1102 / T-1103）

复核报告原文已入库（`5453391`）；两票按活跃表优先级完成。

| 票 | 结果一句话 |
|---|---|
| T-1102 | 场景模式不校验/不采用表单需求种子（空值与非法残留均通过且不写入计划，场景模式禁用需求种子输入）；切回普通需求模式仍拒绝空/非法种子；合法 `default`/0 保留区别；GUI 399→400；提交 `e8d5cfd` |
| T-1103 | GUI 导出回执按成功/失败数显示 成功／部分成功／全部失败（附文件与失败明细），非协议成功串（过期快照）只显示原文；`WorkerEvent.message` 保留底层协议与 socket R1；`files` 文档改为回执写入顺序/真实路径契约；GUI 400→401；提交 `3628a05` |

### 批次 271（2026-12-27）—— 复核报告 P0（T-1100 / T-1101）

新发现 A–I 与同优先级附带项已立项为 T-1100–T-1110（`5696d35`）；P0 两票先行完成，其余留活跃表。

| 票 | 结果一句话 |
|---|---|
| T-1100 | 按无线模式读 VSL 诊断表（Ideal=`vsl_latched`，Phy/PhyMac=`phy_vsl`）；PhyMac 收到/清除公开诊断断言；新增无目标不广播/显式目标下行/区外交付不生效测试；REPORT/wiki/ADR 撤回无目标零交付归因并补 30/100/300 s 对照；lib 1130→1132；提交 `3770943` |
| T-1101 | 静态派生表刷新从 `observe` 抽出为 `sync_static_tables`/`ResultRecorder::refresh_static_tables`（不记账、不推进、不追加样本）；控制成功与结果快照前按信号指纹刷新，失败保留旧表；暂停改配时后立即见 50 s 且图/周期 CSV 一致；GUI 398→399、主库 +1 刷新契约测试（1132→1133）；提交 `73672a3` |

### 批次 270 第四批（2026-12-26）—— 消费 TD-330 ~ TD-333：完善界面反馈与恢复

| 票 | 结果一句话 |
|---|---|
| T-1096 | 保存差异补齐路段类型/上下游节点/车道方向/`laFunction`，逐字段预览=写回、取消不改盘、无改动无差异；GUI 393→394；提交 `0ae209e` |
| T-1097 | 放弃修改收起时检查 `reload()`：失败显式报错并保留草稿/旧快照，不得宣告放弃成功；正常放弃清旧快照、重开无旧草稿；GUI 394→395；提交 `a77b9bd` |
| T-1098 | 线程创建失败返回可诊断 `Failed` 并可重试；`poll` 处理终态前通道断开；正常完成/取消保持；GUI 395→397；提交 `2571101` |
| T-1099 | 场景模式允许清空/残留表单交互种子且计划不含 `seeds`，普通需求模式仍拒绝空种子；GUI 397→398；提交 `93cabc5` |

### 批次 270 第三批（2026-12-26）—— 消费 TD-325 ~ TD-329：补齐边界行为

| 票 | 结果一句话 |
|---|---|
| T-1091 | `r5_accept::metrics` 保留原始 `inject_edge1` 判带，新增 `format_value` 仅展示时舍入三位；`band_selfcheck` 改用 `format_value`；新增 2042/2043 辆 Python 测试（共 4 条），真实原版轨迹自检全 OK；提交 `8f7375f` |
| T-1092 | `result_api::ExportReceipt` + `export_results_with_receipt`（与 socket 共用写盘、逐项容错）；GUI 导出改用回执只列本次写成文件并展示 `failures`，删除目录差集；socket 写失败仍 R1 成功串；主库 +2、GUI 391→393；提交 `b21f876` |
| T-1093 | BSM `afterSequence` 负值/负小数/超末序号回原版游标错误，0/末序号/已淘汰区间按契约处理；新增覆盖测试；主库 1127→1128；提交 `6809f2c` |
| T-1094 | `phy_mac`/`phy` 增通信事件时钟 `last_event_time`（`CommClock.currentTime` 语义，重启清零），BSM `lastEventTimeSeconds` 取它；PhyMac 双时钟样本覆盖无事件/已有事件/重启；主库 1128→1129；提交 `13b2fa9` |
| T-1095 | `Vehicle` 增出生实例代号；M2 `PendingVsl` 记录接收者实例，到达时同 id 新实例不命中，旧指令不影响新车及车型上限，存活车仍接收；dt=0.0001 s 测试；主库 1129→1130；提交 `875a2d6` |

### 批次 270 第二批（2026-12-26）—— 消费 TD-320 ~ TD-324：实验与训练结果可信

| 票 | 结果一句话 |
|---|---|
| T-1086 | `r5_accept::verdict` 拒绝 NaN/±inf/缺值；`band_selfcheck` 缺值逐项 `[FAIL]` 且非零退出，正常原版仍通过；新增 Python 测试 3 条；提交 `a183ff9` |
| T-1087 | GUI `net_path_in`/`validate_in`/`plan_json_in` 按 GUI cwd 输出绝对 `net_path`，与 `sweep.py` 读取字节统一；GUI 390→391、Python +1；提交 `4693887` |
| T-1088 | `StaticTables` 按信号构型指纹在运行期配时/灯色变更后重建；明确跨配时历史分桶规则（按最新周期重算整个 `[0,time)`，原始样本不改写）；主库 1121→1123；提交 `dfee9f3` |
| T-1089 | 删除 BSM 单次 2000 条截断，单次返回全部可用未读并推进游标，覆盖 1999/2000/2001 与缓存淘汰；主库 1123→1124；提交 `9af45ee` |
| T-1090 | BSM `attributes` 缺失/null/空列表返回全字段，显式列表投影，非字符串与未知属性按原版报错；主库 1124→1125；提交 `4bd73dc` |

### 批次 270 第一批（2026-12-26）—— 消费 TD-317 / TD-318 / TD-319：防止文件丢失

| 票 | 结果一句话 |
|---|---|
| T-1083 | `EditorSession` 记录打开/保存/恢复时的路网指纹 `source_hash`，`persist_to` 写已记录指纹而非重读磁盘；`save` 前校验外部修改并拒绝覆盖（保留草稿可另存），恢复侧快照前/后外部修改均拒绝；GUI 388→390 测试 + ADR-19 修订；提交 `ebea3e6` |
| T-1084 | `network_doc` 新增 `create_temp_sibling`/`save_temp_for_validation`（`create_new` 独占临时名）；`save_to` 与 `save_and_validate` 不再触碰预置的 `.tmp`/`.validate.tmp` 哨兵，成功/校验失败/写回失败均保原字节且目标不变；lib 1119→1120；提交 `b405104` |
| T-1085 | 结果文件改用 `create_fresh_result_file` 以 `create_new` 原子占位逐号让位（去 1000 上限回落固定名）；占满 t..t+1000 旧字节不变、8 并发写者各得独立产物；lib 1120→1121；提交 `eb96226` |

### 批次 268（2026-12-26）—— 消费 TD-315 + TD-316：SimRound 小项收口 + 信号灯色反向映射 owner

| 票 | 结果一句话 |
|---|---|
| T-1081 | `with_sim`/`with_recorder` 不可重入写入 I5 与文档；A6 不扫清单加 `gui/src/bench.rs`；`sim_mut`/`recorder_mut` 改 `#[cfg(test)] fn`（私有），GUI 测试访问器闭包化（`with_sim_for_test`/`with_recorder_for_test`，44 处调用迁移）；`result_api::show_simulation_result_output`（`pub(crate)`，同一 handler）+ `SimRound::export_results -> String`（GUI host 去不可达回落后备）；新增 `direct_borrow_accessors_are_test_only` 门禁；A1–A4 测试（lib 1117→1118）+ 2 条定向突变红证；`API-SURFACE` 声明 3 项；提交 `d2b579e` |
| T-1082 | `src/signal.rs` 新增 `Light::from_display_name`（按 `display_name` 反查）；`gui/src/signals.rs::light_color` 经 `Light` 类型映射既有调色板（去字面量）；`gui/src/road_editor.rs::phase_state_preview` 移除上游过滤依赖，改 `checked_sub(1)`+`usize::try_from` 显式越界守卫；B1–B3 测试（lib 1118→1119、GUI 386→388）+ 2 条定向突变红证；提交 `bf1cf46` |

### 批次 267（2026-12-26）—— 消费 TD-312：C3 写入网关残余（表族键类型化 + 行级草稿差分对账）

| 票 | 结果一句话 |
|---|---|
| T-1079 | `snapshot_families!` 生成 `TableFamily`（15 变体，声明同源）；`CommitPolicy::DirectOverwrite` / `DraftRefresh::Families` / `refresh_family_drafts` / `refresh_topology_drafts` 改类型化族键（拼错编译失败）；A1–A3 测试（GUI 380→382）；定向突变 1 条红证；提交 `8f0dd5a` |
| T-1080 | `draft_row!` 加 `@patch`（`patch_changed` 仅回写模型变化字段、未变字段原文保留）；`snapshot_families!` 生成 `reconcile_changed_rows`（15 族 Vec/Option/嵌套子行；`changed.families` 过滤、长度减少跳过、已一致行跳过）；`CommitPolicy::DirectNone` 拆为 `DirectRows`（15 行级写入点网关对账）与 `DirectNoDraft`（连接器/应急线 3 点无草稿表副作用）；删除 marker/update_car_route/pick volume 手工镜像；B1–B4 新测试（GUI 382→386）+ 3 条定向突变红证；提交 `ee084ee` |

### 批次 266（2026-12-26）—— phaseState 灯色映射单一 owner（`signal` Light）（架构审查候选 6）

| 票 | 结果一句话 |
|---|---|
| T-1078 | `signal::light_of_char` 改 `pub` + `Light::display_name`（red/yellow/green）单一 owner；`src/sim/view.rs` 灯色字符串与 GUI `phase_state_light`/`phase_state_light_kind` 共用它（`phase_state_preview` 输出逐字不变）；`ui.rs` 两份 RGB match 合并为 `light_color(Option<Light>)`；A1–A5 测试（主库 lib 1114→1117、GUI 378→380）+ 3 条定向突变红证；提交见 `git log --grep T-1078` |

### 批次 265（2026-12-26）—— C5 仿真回合生命周期单一 owner（`SimRound`）（架构审查候选 5）

| 票 | 结果一句话 |
|---|---|
| T-1076 | 新增 `src/sim_round.rs`（`SimRound`：`Mutex<Simulator>` + `Mutex<ResultRecorder>`；`step_and_record` 每步恰记一次、`reset` 同清、`replace_sim` 换内核清账、`export_results` 经 `result_api::dispatch`；锁序 sim → recorder）+ `ServerState` 变薄委托（签名逐字保持、零调用点改动）+ `result.rs`/`server_state.rs`/`legacy_api.rs`/`wiki/*` 文档真实化；A1–A8 主库测试（lib 1104→1114）+ 5 条定向突变红证；提交见 `git log --grep T-1076` |
| T-1077 | GUI `WorkerCore` 持 `round: SimRound`（`advance_steps`/`reset`/`load_network`/`export_results`/`result_snapshot` 全经 owner，测试改 `nmv_agent_count()`/`recorder_for_test(&mut self)`）；B1–B8 新增 7 条 GUI 测试（371→378）+ 7 条定向突变红证；A6 GUI 条款经 `src/sim_round.rs` 测试段扫描清单 4→5（声明范围扩展）收口；提交见 `git log --grep T-1077` |

### 批次 264（2026-12-26）—— C4 编辑事务 seam（架构审查候选 4）

| 票 | 结果一句话 |
|---|---|
| T-1073 | 新增 `gui/src/road_editor/txn.rs`：`EditTransactions` + `RoadEditor::run_edit`（Immediate/Frame）+ `begin_frame`/`note_frame_mutation`/`end_frame`；UI 帧末合并从 `ui.rs` 移入 seam，`apply_command` 注入 outcome 并防重复记历史；表族/立即命令/`ToggleEmergency` 接入 seam 与失败回滚；A1–A10 测试（GUI 351→361）；提交见 `git log --grep T-1073` |
| T-1074 | 拖拽槽 seam（自原 T-1074 拆分，画布单击/矩阵拆 T-1075）：`DragSlot`×3 + `TxnTiming::Drag` + `Edit::noop` 取代 `DragSession` 字段；`begin/end/reset_drag(s)/drag_active` 接管拖拽生命周期；`move_geometry_point`/`move_car_route_marker`/`move_nodes_linked`/`move_node_linked` 与 `persistence::restore_from` 复位点接入 `run_edit`；B3–B6 测试（GUI 361→365）；提交见 `git log --grep T-1074` |
| T-1075 | 画布单击/几何写入接入 seam（`canvas_add_rsu_at`/`canvas_pick_car_route`/`remove_car_route_marker`/`extend_geometry_tail` 走 `run_edit`，失败回滚 on 快照、历史/错误串逐字）；B1/B2/B7/B8 测试（GUI 365→369）+ 四路径矩阵/undo-redo 闭环；提交见 `git log --grep T-1075` |

### 批次 263（2026-12-26）—— C3 EditorSession 模型写入统一网关（架构审查候选 3）

| 票 | 结果一句话 |
|---|---|
| T-1070 | `EditorSession::commit_model(apply, sync, op)` 单一模型写网关（模型副本原子提交 + 模型前后差分 `ChangedTables` + 受影响表族刷新/pending 守卫）；宏 `@changed` 与 `refresh_changed_families`/`changed_families`/`pending_changed_families`；迁移 13 处非表族写入（apply_drafts/车道数/连接器新增删除重建与节点生成/拓扑三法/应急/ RSU/干线/配时导入）；D1 受影响族 pending 拒绝、D2 未受影响族 pending 保留、D3 应急写线原子化、D4 副本本地回滚、D5 简单节点拖动不重建表族；提交见 `git log --grep T-1070`；拆票至 T-1072（RoadEditor 直写，见 spec 修订日志） |
| T-1072 | 自 T-1070 拆出：`EditorSession::update_car_route_marker` / `pick_car_route_endpoint` 接入网关，`RoadEditor::move_car_route_marker` / `canvas_pick_car_route` 只做校验/快照/消息/撤销（外层回滚与错误串不变，同族其它行 pending 原文保留）；提交见 `git log --grep T-1072` |
| T-1071 | 宏生成 15 族 list/single CRUD 与手写 `car_routes`/static 六个方法改走 `commit_model(Direct, None, …)` + 行级配对（不重建整族、保留原文与同族 pending）；B1 命令矩阵（53 条命令后 `unapplied_table_drafts()` 空）+ 源码门禁（`self.model =` 仅网关/restore，无 `.model.<写方法>` 直调）、B2 手动车辆路径保留 pending 兄弟行、B3 单值族原文/错误串/撤销重做、B4 恢复态一致性与 v1 形状；提交见 `git log --grep T-1071` |

> 评审修复（2026-12-26，提交见 `git log --grep 评审修复`）：网关策略统一为 `CommitPolicy`（`DirectOverwrite(&[族名])` 无条件重建显式覆盖族，修等值 DTO 不覆盖 pending 的 Critical）；D6 `RemoveRsu` 接任进草稿；B1 补 signal_timings 三命令；源码门禁改代码掩码扫描；证据 `.scratch/arch-deepen-20261226/c3/evidence/review_fix.md`。

### 批次 262（2026-12-26）—— C2 查看器 epoch 状态单一 owner（架构审查候选 2）

| 票 | 结果一句话 |
|---|---|
| T-1068 | 新增 `gui/src/viewer_session.rs`：`ViewState` 搬入 + `ViewerSession` 单一 owner（events/history/selection/interp/NMV 轨迹），epoch 前进先清派生状态再喂新帧（D1 同 drain 轨迹保留）；`EventLog`/`SeriesHistory`/`Selection`/`FrameInterpolator` 去 epoch 游标改 `clear()`/`reset()`；`GuiApp` 六字段收为 `session`；提交见 `git log --grep T-1068` |
| T-1069 | 面板去 epoch 游标（`ControlPanel`/`DetectorHistory`/`ResultsPanel` → `reset_for_epoch`/`clear`）+ `route_event_to_panels` 过时载荷守卫 + `drain_events` 单一 `reset_after_epoch_change`；D2 周期回执保留到 epoch 转换、D3 过时载荷丢弃；提交见 `git log --grep T-1069` |

### 批次 261（2026-12-26）—— C1 画布交互控制器（架构审查候选 1）

| 票 | 结果一句话 |
|---|---|
| T-1065 | 抽出 `gui/src/canvas_interaction.rs`（`CanvasInteraction::{handle, reset, paint_state}` + `CanvasInput`/`CanvasFrame`/`CanvasOutcome`/`CanvasPaintState`/`CanvasReset`）：单槽互斥、框选抑制平移、`GuiApp` 只做输入翻译/绘制/相机动作；`RoadEditor` 删 `canvas_drag_active`、增 `canvas_reject_foreign_net`；回归矩阵拆 T-1067，提交见 `git log --grep T-1065` |
| T-1066 | `CanvasReset::EpochChange` 接入 `drain_events` epoch 分支；`Reload`/`Close`/`EpochChange` 清空已提交节点框选选择（`WorkspaceSwitch` 保留）；`reset` 四种原因统一经对应 `end_*` 闭合活跃编辑器拖拽（幂等，有改动 1 步撤销）；旧选择不能恢复批量拖拽；提交见 `git log --grep T-1066` |
| T-1067 | T-1065 拆出的控制器回归矩阵（17 控制器级 + 1 app 级指针测试）：标记 press-origin/bound、右键/双击/普通点击断言迁入控制器、框选/节点/Shift 互斥、四工具互斥矩阵、准入与续拖失效、`WorkspaceSwitch` 复位、四类拖拽抑制平移、坏输入（scale 0/NaN、NaN/无指针）；提交见 `git log --grep T-1067`；评审修复（Shift+几何测试、画布叠加层门控收敛、注释/可见性）见 `git log --grep 评审修复` |

### 批次 259（2026-12-26）—— 框选节点批量拖拽（T-1063，缩小范围）

| 票 | 结果一句话 |
|---|---|
| T-1063 | 框选后的节点可用拖拽批量移动：`RoadEditor::move_nodes_linked` 同增量逐个联动、失败整批回滚；拖拽选中节点时自动批量；画布绘制新路段拆 T-1064；提交见 `git log --grep T-1063` |

### 批次 258（2026-12-26）—— 节点框选高亮（T-1061，缩小范围）

| 票 | 结果一句话 |
|---|---|
| T-1061 | 编辑画布 Shift+拖拽画矩形框选节点并高亮（只读选择；`pick_nodes_in_rect` 升序/去重/跳过非有限）；不联动移动/删除/撤销；批量拖拽与画布绘制拆 T-1063；提交见 `git log --grep T-1061` |

### 批次 257（2026-12-26）—— 信号灯头派生只读表（T-1062，缩小范围）

| 票 | 结果一句话 |
|---|---|
| T-1062 | `phase_state_light` 抽出；连接器面板新增「信号灯头表（派生只读，不写 XML）」按 nodeId/linkIndex 展示各相位灯色；原版无独立 signalHeads XML 实体，不新增 XML 契约/模型；提交见 `git log --grep T-1062` |

### 批次 256（2026-12-26）—— PhaseState 灯头只读预览（T-1060，缩小范围）

| 票 | 结果一句话 |
|---|---|
| T-1060 | GUI 连接器面板新增 PhaseState 灯头只读预览：按同节点连接器 `linkIndex` 升序取 phaseState 字符映射 green/yellow/red/off；不改模型/信号；独立信号灯头实体表拆 T-1062；提交见 `git log --grep T-1060` |

### 批次 255（2026-12-26）—— 节点缺失连接器生成（T-1059）

| 票 | 结果一句话 |
|---|---|
| T-1059 | 主库 `generate_node_connectors(node_id)`：入路段全车道 → 出路段全车道生成缺失普通连接器（有序/幂等/原子，跳过自连/已有；`rd/ramp` 不参与）；GUI 连接器面板按钮按选中连接器 nodeId 生成；未做原版四向左右转专用映射（边界记录）；提交见 `git log --grep T-1059` |

### 批次 253（2026-12-26）—— 性能报告与 GUI 发布回归（T-1054）

| 票 | 结果一句话 |
|---|---|
| T-1054 | 新增 `benchmarks/alignment/T1054.md` 汇总既有性能报告；本地真实窗口 GUI 冒烟通过（avg_fps 53.3、peak 107.02 MB、growth 0.24 MB）；CI 真实窗口 job 仍不做（runner 桌面能力未证）；提交见 `git log --grep T-1054` |

### 批次 252（2026-12-26）—— 已知差异 #1–#65 处置矩阵（T-1053）

| 票 | 结果一句话 |
|---|---|
| T-1053 | 新增 `research/known-differences-disposition-2026-12-26.md`：65 条逐项处置（已对齐/已修/有意保留/自定契约/ADR-11 维持/后续研究）；本轮不改默认行为、不重开 6/8；提交见 `git log --grep T-1053` |

### 批次 251（2026-12-25）—— 多场景独立评价（T-1052，缩小范围）

| 票 | 结果一句话 |
|---|---|
| T-1052 | 新增 `scenario_eval.py`：按 catalog 场景运行 fixed108/feedback 14-17 独立评价并汇总；实测 `val-base-d0-i7`：fixed108 mean_reward −6.686 vs feedback −12.692（114 窗，单场景，不据此外推）；不重训 DQN；多场景 RL/训练复验拆 T-1058；提交见 `git log --grep T-1052` |

### 批次 250（2026-12-25）—— 当前地图+多场景实验模板（T-1051，缩小范围）

| 票 | 结果一句话 |
|---|---|
| T-1051 | GUI 实验配置增 `net_path` 与 `scenario_id`（catalog 场景）；`plan_json` 写 `scenario` 或 `net_path`；`plan_contract`/`sweep.py` 支持可选 `net_path`（任意路网仅 demands=[100]，不猜测 carInput 容量）；任意路网通用缩放后续另立 ADR/票；提交见 `git log --grep T-1051` |

### 批次 248（2026-12-25）—— 查看器 NMV 轨迹（T-1057）

| 票 | 结果一句话 |
|---|---|
| T-1057 | GUI 维护按 id 的 NMV 最近 40 点轨迹（epoch 变化清空）；`render::draw_nmv_trails` 按类型色画折线；仅 GUI 历史，不改 schema/协议；提交见 `git log --grep T-1057` |

### 批次 247（2026-12-25）—— 查看器 RSU 精确坐标（T-1056）

| 票 | 结果一句话 |
|---|---|
| T-1056 | `RsuView` 增 `position: Option<[f64;2]>`，schema 6→7（ADR-33）；`rsu_view` 填 `Network.rsu.x/y`；GUI `rsu_anchor_world` 优先精确坐标、缺失回退近似；NMV 轨迹拆 T-1057；提交见 `git log --grep T-1056` |

### 批次 246（2026-12-25）—— 查看器 NMV 分色与检查器（T-1050）

| 票 | 结果一句话 |
|---|---|
| T-1050 | NMV 按 `type_id` 分色（1 绿/2 橙/3 蓝/未知灰）；`Target::Nmv` 拾取与 `NmvReport` 检查器；RSU 精确坐标/NMV 轨迹拆为 T-1056；提交见 `git log --grep T-1050` |

### 批次 245（2026-12-25）—— 编辑器 route/lane 字段补全（T-1049）

| 票 | 结果一句话 |
|---|---|
| T-1049 | 主库 `RouteUpdate` 增 `type_id/up_node_id/down_node_id`，`LaneUpdate`/`LaneEdit` 增 `direction/la_function`；GUI route/lane 表补字段并接入草稿/保存/撤销；T-1049 剩余（节点连接器生成/信号灯头/画布绘制）拆为 T-1055；提交见 `git log --grep T-1049` |

### 批次 244（2026-12-25）—— GUI 拓扑编辑（T-1048）

| 票 | 结果一句话 |
|---|---|
| T-1048 | 编辑器新增「新增路段（拓扑）」表单与行内删除；默认阻断失败弹级联确认；节点表格加「地图拖拽节点」开关，画布拖拽经 `move_node_linked` 联动端点并合并一步撤销；新增/删除/节点拖拽均走快照撤销/重做与保存重载闭环；提交见 `git log --grep T-1048` |

### 批次 243（2026-12-25）—— 主库拓扑编辑（T-1047）

| 票 | 结果一句话 |
|---|---|
| T-1047 | `NetworkEditModel::{add_route, remove_route(DeletePolicy), move_node_linked}`：新增路段自动车道/宽度、删除默认阻断+显式级联、节点拖拽联动端点；失败原子；`trunkLine` 仅提示；测试见 `src/network_edit.rs`，提交见 `git log --grep T-1047` |

### 批次 242（2026-12-25）—— 训练侧低开销路径 spike（T-1046）

| 票 | 结果一句话 |
|---|---|
| T-1046 | 新增 `client_probe.py` + `T1046.md`：协议地板 12.30 s/292.8 ep/h；cProfile 显示最大开销是 BSM 对象化/属性访问（903,627 条）；决定暂不实现 native/batch，保留并行 runner；若允许改训练程序优先优化 Python BSM 解析；提交见 `git log --grep T-1046` |

### 批次 241（2026-12-25）—— 服务端热路径剖析与优化（T-1044）

| 票 | 结果一句话 |
|---|---|
| T-1044 | 前车/后车查询用 `LaneIndex` 快照（冻结车实时回读）、已知车长免 rank 二分、LC 安全判定复用、`veh_stats` 改 HashMap、BSM 去 Rsu clone；`traj_diag` A/B 中位 1.173×，G1/全测试通过；详见 `benchmarks/alignment/T1044.md` |

### 批次 240（2026-12-25）—— 并行 episode 训练 runner 与吞吐验收（T-1045）

| 票 | 结果一句话 |
|---|---|
| T-1045 | 新增 `benchmarks/alignment/parallel_episodes.py` + `THROUGHPUT.md`：多端口/多实例、结果聚合、失败清理、每回合确定性；N=1/2/4/8 实测 3.98×（非线性）；超时失败清理实测端口释放；提交见 `git log --grep T-1045` |

### 批次 239（2026-12-25）—— 对齐基线（T-1043）

| 票 | 结果一句话 |
|---|---|
| T-1043 | 新增 `benchmarks/alignment/{episode_runner,benchmark}.py` 与 `BASELINE.md`：实测单步/单回合/N=1/2/4/8 并行/内存/GUI 帧率；能力矩阵复核；提交见 `git log --grep T-1043` |

### 批次 238（2026-12-25）—— 对齐路线图 + ADR-32 + 工单拆分（T-1042）

| 票 | 结果一句话 |
|---|---|
| T-1042 | 新增 `research/alignment-roadmap-2026-12-25.md`（能力矩阵/差距/固定基准/阶段工单）与 ADR-32；TO-TICKETS 录入 T-1043–T-1054；提交见 `git log --grep T-1042` |

### 批次 237（2026-12-25）—— GUI 文档口径修正（T-1041）

| 票 | 结果一句话 |
|---|---|
| T-1041 | 修正 `PROJECT_REFERENCE.md` §1/§2.0.2/§4 #64 与 `reference/known-differences*.md` 的「无 GUI / 未实现」旧口径：加密解密对话框、路网编辑器/保存 XML、应急车道内存通道、信号灯色渲染均改为当前实现事实；提交见 `git log --grep T-1041` |

### 批次 236（2026-12-25）——TD-303 消费：AGENTS.md §4/§6 历史外迁（T-1040）

| 票 | 结果一句话 |
|---|---|
| T-1040 | `AGENTS.md` §4/§6 实现史/事故展开逐字迁 `devlog/2026-12-agents-history.md`（迁出前原文）；现行区只留执行规矩/阈值/命令/指针；`scripts/doc_sync.py::DOCS` 与 `devlog/INDEX.md` 同步；提交见 `git log --grep T-1040` |

### 批次 235（2026-12-25）——开发文档入 Git（T-1039）

| 票 | 结果一句话 |
|---|---|
| T-1039 | `.gitignore` 移除 AGENTS/DEV_LOG/TO-TICKETS/TECH_DEBT/devlog 忽略并入库；README/规范/门禁/CI 的私有文档假设同步更新；提交见 `git log --grep T-1039` |

### 批次 234（2026-12-25）——README 重写（T-1038）

| 票 | 结果一句话 |
|---|---|
| T-1038 | README 从 143 行实现细节清单重写为 92 行 / 5,327 B 的使用者入口（背景、内容、当前状态、快速开始、范围边界、技术栈、目录、文档导航；当时注明本地文档不入库，批次 235 已入库并改写）；`a818d6c`；G1 指纹保留 `447232A8…AB920EAB` / 89,437,420 B |

### 批次 233（2026-12-25）——全仓注释清理 + 注释卫生门禁 + 文档治理（T-1033A–H / T-1034–T-1037）

| 票 | 结果一句话 |
|---|---|
| T-1033A–G | 全仓注释清理 7 组（`e854219` / `7d062ae` / `f17004e` / `b5ee0fa` / `39be0b4` / `5e8ff51` / `3aec8af`）：去 provenance 标签/搬移流水，保留源码依据/标定/不变量/可失败性；C 组 `src/sim/tests/motion.rs` 已干净未动 |
| T-1033H | 残余 provenance 6 文件（`80ee0c7`）：全仓历史标记 1,362→18（基线）；共 74 个 `src` 文件、+1,469/-1,469 注释行 |
| T-1034 | 注释卫生阻断门禁（TD-302）：`doc_sync` 注释扫描 + `scripts/comment_history_baseline.json`（3 文件 / 18 标记）只拦新增；`5a3fb0f` |
| T-1035 | PROJECT_REFERENCE 历史外移（TD-304）：§2.2/§2.3/§3/§5 历史逐字迁 `devlog/2026-12-project-reference-history.md`（500 行 / 47,750 B），现行 81,033→37,896 B；`1f6fbcc` |
| T-1036 | test-list 摘要化（TD-305）：计数表 + 源文件/测试名 sha256 指纹 + `--inventory` 按需明细；`wiki/test-list.md` 62,314→3,428 B；`5a3fb0f` |
| T-1037 | DOCS 全量补登记（TD-306）：`DOCS` 52→80、`devlog/` 现存 56 卷全登记 + `check_docs_coverage` 守卫；`5a3fb0f` |

> 验证与边界见 `DEV_LOG.md` 批次 233；证据在 `.scratch/docs-followup-20261225/evidence/`；终局 `gate --full` 见 `final-gate.txt`。T-1034/T-1036/T-1037 因同改 `scripts/doc_sync.py` 与 `tests/test_doc_sync.py` 并票为一 commit（`5a3fb0f`）。复核修正 `016eede`（四轴 0 阻断；F1/F2/F3/F5 + S1 已修，残余见 `review-233.md`）；终局 HEAD `016eede`。

### 批次 232（2026-12-25）——文档/注释/测试精简与私有历史迁移（T-1028–T-1032；另修 hanhua WIP）

| 票 | 结果一句话 |
|---|---|
| T-1032 | `31c15e4`：DEV_LOG/TO-TICKETS/TECH_DEBT/AGENTS 13 个块逐字迁 `devlog/2026-12-private-history*.md` 两卷，现行区压缩为指针/折叠索引 |
| T-1028 | `e7c7937`：规则/事实纠偏、未来记录与注释/测试约定；未改门禁阈值/Load-bearing 锚点 |
| T-1031 | `5415269`：`wiki/test-list.md` 去逐测试行号，保留文件名/测试名/计数 |
| T-1029 | `620e116`：5 类源码扫描 + server 正向扫描改扫 Rust 词法掩码；架构断言零删除 |
| T-1030 | `9a4d905`：10 文件注释第一刀（7 处过期/误导 + 纯 provenance；源码依据/标定/不变量保留） |

> 验证与边界见 `DEV_LOG.md` 批次 232；每票证据在 `.scratch/docs-simplify-20261225/evidence/`；四轴复核 0 阻断，补丁 `e28c3e6`、`1201926`（T-1028/T-1030 复核修正）。

### 批次 231–200（折叠索引，2026-12-25 T-1032 分卷）

| 批次 | 范围 | 说明 |
|---|---|---|
| 231–200 | T-1020–T-1027 ～ T-951–T-960 | 完整节（逐票 commit + 结果）已整段搬移到 `devlog/2026-12-private-history.md`（原节逐字搬移、编号不变）；叙述见 `DEV_LOG.md` 与 `devlog/INDEX.md` |

### 批次 199–167（折叠索引，2026-12-24 分卷）

| 批次 | 范围 | 说明 |
|---|---|---|
| 199–167 | T-923A–B ～ T-965 | 完整节（逐票 commit + 结果）已整段搬移到 `devlog/2026-12-tickets-batches199-167.md`（原节逐字搬移、编号不变）；叙述见 `DEV_LOG.md` 与 `devlog/INDEX.md` |

### 批次 166–144（折叠索引，2026-12-22 批次 184 收尾分卷）

| 批次 | 范围 | 说明 |
|---|---|---|
| 166–144 | T-922A–B … T-144A–B | 完整节（逐票 commit + 结果）已整段搬移到 `devlog/2026-12-tickets-batches166-144.md`（原节逐字搬移、编号不变）；叙述见 `DEV_LOG.md`〈批次 166–144〉与 `devlog/INDEX.md` |

## 历史归档索引

> 归档清出机制（防膨胀）：完整保留**最近 6 个批次**；更早批次折叠为下方单行
> （工单号 + 提交哈希 + 一句话摘要），细节由 `DEV_LOG.md` 与 `devlog/` 归档承担。
> （本仓 `TO-TICKETS.md` 与 `devlog/` **不被 git 跟踪**，所以「细节由 git 历史承担」不成立，
> 一律**搬移到 `devlog/` 归档**而非删除。）
>
> **当前实况（2026-12-25，T-1032）**：完整批次节（231–200）已整段迁入 `devlog/2026-12-private-history.md`（原节逐字搬移、编号不变），原地改为上方折叠索引；批次 199–167、166–144 的既有折叠索引与下方单行索引保留；旧「当前实况（2026-12-24 体量整理）」段落与完整批次节原文一并归档。
>
> 索引保持 **60** 行上限（超限时最旧行先迁 `devlog/` 归档、再移出；本仓不入 git 不删）；索引表按**批次号降序**。

| 批次 | 日期 | 工单 | 一句话摘要 |
|---|---|---|---|
| 143 | 2026-12-19 | T-143A | 架构审查 C4 消费：`Intersection` 语义读面替代裸 `&BTreeMap` 出口（1 票）；详见 `DEV_LOG.md`〈批次 143〉与 `devlog/2026-12-tickets-batch143.md` |
| 142 | 2026-12-19 | T-142A | 架构审查 C3 消费：静态投影 DTO ↔ 源类型字段集绑定（1 票）；详见 `DEV_LOG.md`〈批次 142〉与 `devlog/2026-12-tickets-batch142.md` |
| 141 | 2026-12-19 | T-141A T-141B | 架构审查 C2 消费：`Family::ALL` 注册缺口的编译器收口（2 票）；详见 `DEV_LOG.md`〈批次 141〉与 `devlog/2026-12-tickets-batch141.md` |
| 140 | 2026-12-19 | T-140A T-140B T-140C | 架构审查 C1 消费：失败串契约的单一 owner（3 票，来源 = 架构审查报告 `D:\tmp\architecture-review-20261219-1415.html`）；详见 `DEV_LOG.md`〈批次 140〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 139 | 2026-12-19 | T-139A T-139B T-139C T-139D T-139E | view 只读投影模块（4 票，来源 = `research/view-snapshot-interface-2026-12.md`）；详见 `DEV_LOG.md`〈批次 139〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 134 | 2026-12-19 | T-134A T-134B T-134C T-134D T-134E | 技术债折回消费 TD-206/207/208/209/210（5 票）；详见 `DEV_LOG.md`〈批次 134〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 133 | 2026-12-18 | T-133A T-133B T-133C T-133D | 架构审查 5 候选模块深化（属性投影 seam / stats / config / 测试面 locality 第一步）；详见 `DEV_LOG.md`〈批次 133〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 132 | 2026-12-18 | T-132A T-132B | 技术债折回消费 TD-204 + TD-205（字段守护括号 place / 原始标识符；测试地板抬到跨平台最小）；详见 `DEV_LOG.md`〈批次 132〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 131 | 2026-12-18 | T-131A T-131B T-131C T-131D | 继续处理 TD-200/201/202/203（routing 跨边 seam / server 行帧 seam / java_float 统一 / 字段守护加固）；详见 `DEV_LOG.md`〈批次 131〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 130 | 2026-12-18 | T-130B T-130A T-130C | 架构审查 3 候选消费（命令表读写效果 / 协议守护 RSU seam / 历史统计模块）；详见 `DEV_LOG.md`〈批次 130〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 129 | 2026-12-18 | T-129A | 技术债折回消费 TD-199（步内车队快照显式传值）；详见 `DEV_LOG.md`〈批次 129〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 128 | 2026-12-18 | T-128A T-128B T-128C T-128D T-128E T-128F T-128G T-128H | 架构审查 6 候选消费（sim chain/motion / 常量归位 / 投放流水线 / 出生 seam / 连接器索引 / 协议命令表单表化）；详见 `DEV_LOG.md`〈批次 128〉与 `devlog/2026-12-tickets-batches140-111.md` |
| — | 2026-12-18 | — | 维护：文档分卷（`CODE_WIKI` §6 / `PROJECT_REFERENCE` 分卷收口）；详见 `devlog/2026-12-tickets-batches140-111.md` |
| — | 2026-12-18 | — | 维护：`/retro` #3–#6 机械守卫与文档治理（`api_surface` 段 / churn `-w` 基线 / `doc_sync` 文本卫生与符号引用）；详见 `devlog/2026-12-tickets-batches140-111.md` |
| 127 | 2026-12-18 | T-127A T-127B T-127C T-127D T-127E | 架构审查 5 候选（attributes seam / 字段守护 / NetworkBuilder / BSM 表 / 去再导出）；详见 `DEV_LOG.md`〈批次 127〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 126 | 2026-12-17 | T-126A T-126B T-126E T-126C T-126D | 技术债折回消费 TD-190..TD-195（5 票 + 1 关闭）；详见 `DEV_LOG.md`〈批次 126〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 125 | 2026-12-17 | — | 架构审查 8 候选按强度顺序逐个消费；详见 `DEV_LOG.md`〈批次 125〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 124 | 2026-12-17 | T-124A | TD-185：性能剩余热点（1 票）；详见 `DEV_LOG.md`〈批次 124〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 123 | 2026-12-17 | T-123A | TD-189：统一 step observer 快照 seam（1 票）；详见 `DEV_LOG.md`〈批次 123〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 122 | 2026-12-17 | T-122A | TD-188：深化 `ServerState` 回合 seam（1 票）；详见 `DEV_LOG.md`〈批次 122〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 121 | 2026-12-17 | T-121A | TD-187：深化内核协议接口（1 票）；详见 `DEV_LOG.md`〈批次 121〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 120 | 2026-12-17 | T-120A | TD-186：深化换道模块（1 票，纯搬移）；详见 `DEV_LOG.md`〈批次 120〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 119 | 2026-12-17 | T-119A | TD-183 第三笔：速度/位移循环 `Vehicle` 克隆消除（1 票，纯性能）；详见 `DEV_LOG.md`〈批次 119〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 118 | 2026-12-17 | T-118A | TD-183 第二笔：`traj_diag` CSV 快速定点格式化（1 票，纯性能）；详见 `DEV_LOG.md`〈批次 118〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 117 | 2026-12-17 | T-117A | TD-183 第一笔：紧凑 `LaneIndex` + 复用排序 ids + 热路径去克隆（1 票，纯性能）；详见 `DEV_LOG.md`〈批次 117〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 116 | 2026-12-17 | T-116A | 消费 TD-184：gate.py 依赖批基线重定（`--full` deps 段恢复可判定，1 票，纯工具修复）；详见 `DEV_LOG.md`〈批次 116〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 115 | 2026-12-17 | T-115A | 性能优化二轮：换道决策路段缓存 + 速度环下标签表化 + veh_stats 去重复克隆（1 票，纯性能）；详见 `DEV_LOG.md`〈批次 115〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 114 | 2026-12-17 | T-114A | 性能优化首轮：分段计时 + BSM 缓存 O(1) 淘汰 + 速度循环去克隆（1 票，纯性能）；详见 `DEV_LOG.md`〈批次 114〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 113 | 2026-12-16 | T-113A | 消费 TD-182：测试侧既存 3 警告（被重复 `#[test]` 吞掉的测试 + 死 helper）；详见 `DEV_LOG.md`〈批次 113〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 112 | 2026-12-16 | T-112A T-112D T-112B T-112C | 技术债候选区 5 条独立核验后消费 4 条 + 复核关闭 1 条（4 票 + 收口，纯行为保持）；详见 `DEV_LOG.md`〈批次 112〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 111 | 2026-12-16 | T-111A T-111B T-111C T-111D T-111E | 技术债折回消费：VslControl 自持 / RsuStatus / 候选集与阈值收敛 / 9 条缺测补漏 / bin 复用 lib（5 票 + 收口，纯重构+测试）；详见 `DEV_LOG.md`〈批次 111〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 110 | 2026-12-16 | T-110A~D | 架构技术债深化：需求投放 / RSU-VSL-BSM / 停驶谓词 / 协议测试 locality（4 票）。提交 d3c174e / 0c7c7e5 / e943f97 / 3d3f53c；详见 `DEV_LOG.md`〈批次 110〉 |
| 109 | 2026-12-15 | T-109A T-109B | legacy 命令语义外移 + 68 条统一登记 + 几何方位角去重（2 票）。提交 2f36bab / 39c8a82（收口 24a3510）；详见 `DEV_LOG.md`〈批次 109〉 |
| 108 | 2026-12-15 | T-108A~C | TD-160 `is_safe_for_target` maxDecel 取源修复 + 开关接线机械校验 + server 两条 socket 回归（3 票）。提交 dbd0421 / 93a20da / a5fcbfb；详见 `DEV_LOG.md`〈批次 108〉 |
| 107 | 2026-12-15 | T-107A~D | TD-156/157/158/159 技术债折回消费（4 票）：三开关 A/B 保持默认关、协议 Low/Info 复核关闭、simplify 清熵、server 日志 helper。提交 b135b5d / 96015b1；详见 `DEV_LOG.md`〈批次 107〉 |
| 105 | 2026-12-15 | T-105A T-105B | XML 属性解析 fail-fast + socket 请求行 10s 总完成期限（2 票）。提交 e309539 / a22ac4d / 3fb11ef / 43b37db；详见 `DEV_LOG.md`〈批次 105〉 |
| 104 | 2026-12-15 | T-104A | 入口说明更新（README + main.rs 顶部）+ `LS_*` 计数单一权威（CODE_WIKI §6 标记，doc_sync 三端互校）。提交 7b310a3；详见 `DEV_LOG.md`〈批次 104〉 |
| 103 | 2026-12-15 | T-103A | 三项技术债候选落账（TD-156 合成网 A/B / TD-157 协议审计 Low-Info 余项 / TD-158 simplify-codebase 清熵）。提交 68d9270；详见 `DEV_LOG.md`〈批次 103〉 |
| 102 | 2026-12-15 | T-102A | #64 第 6 子项：应急车道未建模判「不在范围」（#64 六子项全关）。提交 cfd01b1；详见 `DEV_LOG.md`〈批次 102〉 |
| 101 | 2026-12-15 | T-101A | #64 第 5 子项：投放抽样与换道共流 RNG 方法论记录（无代码改动）。提交 b08afb8；详见 `DEV_LOG.md`〈批次 101〉 |
| 100 | 2026-12-15 | T-100A | #64 第 4 子项：`duration.max(1.0)` 直接修正（`endTime<startTime` 不再造车），G1 不动。提交 13e960f；详见 `DEV_LOG.md`〈批次 100〉 |
| 99 | 2026-12-15 | T-99A | #64 第 3 子项：入口判据新车长硬编码落成默认关开关 `LS_ENTRY_CLEAR_TYPE_LEN`，`LS_*` 38→39，G1 不动。提交 3ec5700；详见 `DEV_LOG.md`〈批次 99〉 |
| 98 | 2026-12-15 | T-98A | #64 第 2 子项：同边多 `carInput` 车型表落成默认关开关 `LS_DEMAND_MERGE_CARINPUT`，`LS_*` 37→38，G1 不动。提交 398645f；详见 `DEV_LOG.md`〈批次 98〉 |
| 97 | 2026-12-14 | T-97A | #64 连接器相位占位：`entry_clear` 新增默认关开关 `LS_ENTRY_CLEAR_EXCLUDE_TRANSFER`（复核保持默认关）。提交 6076b67 / 9ad40ce；详见 `DEV_LOG.md`〈批次 97〉 |
| 96 | 2026-12-14 | T-96A | set* 协议保真落地（NaN/±∞ 接受 + Multiple catch-and-continue + 精确消息），TD-153 部分/TD-155 消费/TD-154 ❌。提交 6ab8c2a；详见 `DEV_LOG.md`〈批次 96〉 |
| 95 | 2026-12-14 | T-95A | 第三轮协议保真审计（`vehicle_api` set* 族 + `result.rs` 输出层），立 TD-153/154/155。提交 62d12a9；详见 `DEV_LOG.md`〈批次 95〉 |
| 94 | 2026-12-14 | T-94A | `runs/` 首次实测清理（删 76 个 / 2.95 GiB，7.70→4.74 GiB / 201 文件；基准与 ≥79 证据保留；坑：根目录提法误保护全部）；G1 未动。详见 `DEV_LOG.md`〈批次 94〉 |
| 93 | 2026-12-14 | T-93A | 协议/门禁面断言有效性抽查：抽 10 个 server/协议与门禁测试逐处注入合理错误实现 ⇒ **10/10 杀死**（阈 ≥8；本批新证 4 条 + 会话内既有红证 6 条，按诚实性分列）。零源码改动、G1 不变；详见 `DEV_LOG.md`〈批次 93〉 |
| 92 | 2026-12-14 | T-92A | 已知差异编号一致性机械门禁（四类注入全红；`doc_standards_check.py` 第 5 项）。详见 `DEV_LOG.md`〈批次 92〉 |
| 91 | 2026-12-14 | T-91A | TD-152 消费：`setRsuSpeedLimit` 校验/广播记账时机/0 km/h 语义（默认 G1 逐字节不变）。提交 37169a0；详见 `DEV_LOG.md`〈批次 91〉 |
| 90 | 2026-12-14 | T-90A | TD-151 消费：RSU/BSM 协议保真（id/游标/truncated + 11 属性集），默认 G1 逐字节不变。提交 7e33ea9；详见 `DEV_LOG.md`〈批次 90〉 |
| 89 | 2026-12-14 | T-89A | 第二轮审计落账：已知差异 #64/#65 + RSU/BSM 三件套立项 TD-151（纯文档，无源码改动、G1 不动）。提交 fbef4f2；详见 `DEV_LOG.md`〈批次 89〉 |
| 88 | 2026-12-14 | T-88A | 保持期改源码语义「只禁加速、允许减速」入默认（`LS_SPAWN_HOLD_FREEZE` 回退）；六项 ✓ 余量全变厚，G1 重冻结。提交 7c95301；详见 `DEV_LOG.md`〈批次 88〉 |
| 87 | 2026-12-14 | T-87A | TD-150 消费：主决策链补接「当前车道关/应急」闸门（协议保真，G1 逐字节不变，TD-150 关闭）。提交 2fb0044；详见 `DEV_LOG.md`〈批次 87〉 |
| 86 | 2026-12-14 | T-86A | 三线对抗审计（速度链/换道/连接器+信号+VSL）：无新立项，登记 #58–#63 + 概率闸门口径订正 + TD-150。提交 a8a73e3；详见 `DEV_LOG.md`〈批次 86〉 |
| 85 | 2026-12-14 | T-85A+T-85B | `gate.py churn` 搬移判据机械化（`--color-moved=blocks`）+ `DEV_LOG` 分卷 543 KB→70 KB（6 份 `devlog/` 归档）。详见 `DEV_LOG.md`〈批次 85〉 |
| 84 | 2026-12-14 | T-84A+T-84B | 断言有效性抽查 10/10；λ 2 位小数保真开关 `LS_DEMAND_LAMBDA_2DP`（默认关，LC 余量 22→7）。详见 `DEV_LOG.md`〈批次 84〉 |
| 83 | 2026-12-14 | T-83A | TD-145 消费：需求对象栈落成 `LS_DEMAND_STACK`（默认关），保真对齐但零验收收益（6/7 不变，`veh` 44.618）；G1 逐字节不变。详见 `DEV_LOG.md`〈批次 83〉 |
| 82 | 2026-12-14 | T-82A | ADR-11 落账：用户拍板「维持 6/8 为终态」，§2.2 终态标注 + TD-146 ❌。提交 b4aa94e；详见 `DEV_LOG.md`〈批次 82〉 |
| 81 | 2026-12-14 | T-81A | `TO-TICKETS` 归档折叠（批次 74…27 共 37 节 → 37 行索引），恢复「完整节 ≤6」自限。详见 `DEV_LOG.md`〈批次 81〉 |

更早批次（第 1–3 轮骨架/协议/首版机理，2026-11-23 至 11-24）细节已并入
`DEV_LOG.md`〈早期轮次〉与 `CODE_WIKI.md`。**注意**：第 1–5 轮发生在建 git 之前
（初始提交 `0fb455f` 之前的成果未入库），故无提交哈希可溯；自 T-001 批次（批次 8）起每票 commit 可溯。

## 交付后复核（待回访）

| 批次 | 交付日期 | 预期结果 / 验收断言 | 回访记录 |
|---|---|---|---|
| 226 | 2026-12-24 | 按 ADR-30 M2b 与 `wiki/vsl.md` 复跑 PHY VSL：下行走 RSU→OBU 传播/判决链；丢包保旧值、10 Hz 离区清出、重进重收、共享上限按 Java 共享开关语义；Ideal G1 不变 | （待回访） |
| 225 | 2026-12-24 | 可按 `benchmarks/wireless/REPORT.md` 复跑 T-998；只改 OBU 功率显著降上行接受率，只改 RSU 功率不改变上行（Rust PHY 逐字节相同）；Java 轨迹不可固定需独立重复 | （待回访） |
| 208 | 2026-12-24 | 核实固定限速排序能否迁移到原版及其他需求曲线 | （待回访） |
| 207 | 2026-12-24 | 复查新工具登记、测试清单增长与一致性自检误报 | （待回访） |
| 206 | 2026-12-24 | 跟踪七份语料稳定性及单回合演示使用情况 | （待回访） |
| 205 | 2026-12-24 | 只改 `tools/gate.py` 的测试地板常量而不改文档时，`doc_sync --check` 报红并点名文件与行号；文档里的数值与常量一致时通过（测试地板守卫已随批次 277 T-1125 退役，本回访项关闭）。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 204 | 2026-12-24 | 打开半径为 `NaN` 的路网时，编辑器不再显示该 RSU 行，与仿真加载的结论一致；有效行在前、`NaN` 行在后时两边都取有效行。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 203 | 2026-12-24 | `CODE_WIKI.md` 两处测试地板叙述与 `tools/gate.py` 常量一致（当时 797 / 7 / 804；测试地板守卫已随批次 277 T-1125 退役）；按 `CODE_WIKI.md` §1 的指针到 `wiki/file-tree.md` 能查到任一源文件的职责，内容与分卷前逐行相同；`doc_sync --check` 的校验面覆盖 `wiki/file-tree.md`。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 202 | 2026-12-24 | `gate.py` 的 `tests` 段只要不是 PASS，就能在 `.scratch/gate/cargo_test.log` 看到完整 `cargo test` 输出，并在结论行直接看到失败用例名与 panic 位置；全绿时不产生文件。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 201 | 2026-12-24 | 程序化注入的同元素重复属性名写盘必被拒且目标文件零字节不动（点名元素与属性名）；`wiki/modules.md` 对 `connector_geom` 的消费者描述与 `nmv_path.rs` 的实际引用一致；编辑器经 `transact` / 拖拽结束 / 画布选线的成功变更在防抖窗口后落盘、失败不落盘，撤销栈步数不变。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 194 | 2026-12-23 | 混排 RSU 只更新或删除最后一条有效行，非机动车输入读写与末行删段行为不变。 | （待回访） |
| 193 | 2026-12-23 | 三族末行删除与旧版一致，路网和独立配时读写兼容，车辆输入报错顺序不变。 | （待回访） |
| 192 | 2026-12-23 | 绿化带点列与断面原串保存重读一致，修改非首行不影响未知节点。 | （待回访） |
| 191 | 2026-12-23 | `queueCounter` + `expectedSpeed` 迁移后：12 场景保存 XML 逐字节 unchanged（迁移前 golden）；两族校验语义保持相反（queue lets-own / expectedSpeed 不豁免）；校验上下文 `ValidateCtx { routes, lanes }` 在 add/update 两侧都生效；删除非首行正确；旧/新 137 场景差分一致。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 190 | 2026-12-23 | 两族写路径改造后，非首行删除的视图与重读结果一致，highM 增删航线后恢复冻结字节。 | （待回访） |
| 189 | 2026-12-23 | TD-250 交付后：含 `&#1;` 等 XML 1.0 非法字符的路网**写盘必被拒且目标文件零字节不动**（点名元素+属性/文本+码位）；文本/CDATA/注释含非法字符在 `from_text` 读侧即拒（无「能打开永远存不了」死锁）；可编辑属性值仍「读侧宽容 + 写侧拒绝」；渲染层 `to_xml`/`encode` 仍无错；6 条变异全杀。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 188 | 2026-12-23 | T-949 阶段 1 交付后：`table_family` 两族读路径行为与迁移前完全等价（golden 7 场景 + highM 保存字节 15,753 B / `7CDFF854…` 可重跑，`include_str!` 冻结副本）；形态错配必须编译失败（`RootLastRow`/`SectionRow` marker）；加第三族只需 1 次 `declare_table_family!` 调用 + 1 处调用点。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 149 | 2026-12-20 | GUI G1 剩余 7 项可用：点击车辆出现检查器与选中高亮；信号面板同时列出静态/帧节点并显示相位时钟；底部事件面板按 epoch 清空并环形保留 200 条；播放时车辆按两帧位移外推平滑移动；右侧实时曲线（egui_plot）显示速度/加速度/均值；中文界面不依赖系统字体（嵌入 Noto Sans SC OFL 子集）；顶栏「打开路网…」可加载新路网（成功 `epoch+1/seq=0/暂停`、失败不改状态）；主库 G1 `447232A8…` / 89,437,420 B 不变。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 148 | 2026-12-20 | GUI G0/G1 首交付：`gui/` crate 可独立构建、打开默认路网、播放/暂停/单步/复位、地图与车辆只读刷新；`--bench 1000` 可复现 `view_frame` p50≈6 µs/p99≈10 µs 与帧 JSON 体积；T-903 拆分后无超 churn 上限；T-905..T-909 接续 G1 剩余/G2/G3/G4/G0-3；默认轨迹 G1 `447232A8…` / 89,437,420 B 不变。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 147 | 2026-12-20 | 消费 TD-221..TD-225 后：view DTO 字段集变更被 `view_dto_field_sets_are_bound_to_network_sources` 拦下（帧侧 9 DTO + 私有字段亦红）；`has_vsl_zone` 只有 `vsl::has_vsl_zone` 一个判据（内核/投影共用）；`SignalStateView` 三运行期字段在 `setPhaseDuration` 后与内核同值、`VIEW_SCHEMA_VERSION = 3` 拒绝旧帧；退化连接器 / 空路网全 0 框 / 非有限点忽略三夹具持续绿；默认轨迹 G1 `447232A8…` / 89,437,420 B 不变。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |

## 交付后复核（历史存档）

> M1–M4 与批次 28 的「约一周后回答三问」清单已整段移入 `devlog/2026-12-tickets-batches140-111.md`（2026-12-20 分卷；无外部引用、结论从未回填，保留仅为可追溯）。
