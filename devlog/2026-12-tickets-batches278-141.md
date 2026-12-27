# TO-TICKETS 归档 —— 批次 278–141（2026-12-27 批次 279 T-1130 迁入）

> 自 `TO-TICKETS.md`〈已完成归档〉迁出；原节逐字搬移、编号不变；索引见 `devlog/INDEX.md`。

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
| T-1034 | 注释卫生阻断门禁（TD-302）：`doc_sync` 注释扫描 + scripts/comment_history_baseline.json（已退役）（3 文件 / 18 标记）只拦新增；`5a3fb0f` |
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
