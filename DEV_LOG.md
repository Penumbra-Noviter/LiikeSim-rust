# DEV_LOG —— liikesim-rs 开发记录

## 批次 266（2026-12-26）—— phaseState 灯色映射单一 owner（`signal` Light）

基线 `11675fe`（立项 T-1078；架构审查 C6 / TD-311）；提交见 `git log --grep T-1078`。

**T-1078 实现**
- `src/signal.rs`：`light_of_char(ch: char) -> Option<Light>` 改 `pub`（函数体逐字不动：R/Y/G → Red/Yellow/Green，其余 → None）；新增 `impl Light { pub fn display_name(self) -> &'static str }`（Red/Yellow/Green → red/yellow/green）+ 中文 `///` 契约文档；`apply_state` 校验与 `phase_light` 构建零改动。
- `src/sim/view.rs`：`LinkLightView.light` 的三臂 match 改为 `light.display_name().to_string()`（输出字符串逐字不变，schema/顺序不变）。
- `gui/src/road_editor.rs`：`phase_state_light(state, link_index) -> Option<&'static str>` 保留签名，改为 `phase_state_light_kind(state, link_index).map(Light::display_name)`；新增 `pub(crate) fn phase_state_light_kind(state, link_index) -> Option<Light>` 委托 `liikesim_rs::signal::light_of_char`（`link_index <= 0`/越界/未识别字符 → None）；`phase_state_preview` 保持升序去重、越界跳过、输出逐字不变（串内未识别字符仍按既有口径列为 `"off"`）。
  - 基线事实校正：CONSENSUS §2/§4 记 `phase_state_light` 对非法字符返回 None，但基线代码实际是 `Some(match ch { … _ => "off" })`（既有测试 `phase_state_preview_maps_sorted_link_index_to_lights` 钉住 `(2, "off")`）。按 D3 把 `phase_state_light` 收敛为 `light_of_char(ch).map(Light::display_name)`（非法字符 → None）后，由 `phase_state_preview` 对串内未识别字符显式保留 `"off"`，使预览/UI 文本与既有测试逐字保持。
- `gui/src/road_editor/ui.rs`：两处 RGB match 合并为唯一 `fn light_color(light: Option<Light>) -> egui::Color32`（Green (70,210,120) / Yellow (240,200,60) / Red (235,80,80) / None → GRAY）；预览列表与灯头表共用该 helper（灯头表 `相位{}:{}` 用 `kind.map(Light::display_name).unwrap_or("off")`，文本与 `"off"`/GRAY 语义逐字不变）。
- **T-1078 测试**（主库 lib 1114 → 1117，+3；GUI 378 → 380，+2）：`signal_light_of_char_maps_rgb_and_rejects_other_chars`（A1）、`light_display_name_is_red_yellow_green`（A2）、`view_light_names_come_from_display_name`（A3，`GYR` 三色全覆 + 逐灯位与 `display_name` 交叉核对）、`gui_phase_state_light_matches_signal_mapping`（A4，G/Y/R/非法/小写、link_index 0/负/`i32::MIN`/越界/`i32::MAX`、空串/宽字符；与 `light_of_char` 一致）、`light_color_maps_all_lights_and_gray_for_none`（A5）；既有 `phase_state_preview_maps_sorted_link_index_to_lights` 与 signal/view 既有测试全绿。
- **T-1078 验证**：`cargo test --release` = lib 1117 + main 7 + traj_diag 1 全绿；`cargo test --manifest-path gui/Cargo.toml --release` = 380 passed；`cargo build --release` 0 warning、GUI 构建仅既有 `SignalTimingRow` 1 条；定向突变 3 条全红并复原（`light_of_char` G→Red：A1/A3/A4 红；`display_name` Yellow→amber：A2/A3/A4 红；GUI `phase_state_light_kind` 绕回本地错误 match：A4 + 既有预览测试红）；`src/sim.rs` 零 diff（SHA256 `58471914…C71A`）；`python scripts/doc_sync.py --check` 通过；`gate.py --full --only g1,corpora` = G1 `447232A8…0EAB` / 89,437,420 B + 语料 7/7；`proto_smoke` 211/211；证据 `.scratch/arch-deepen-20261226/c6/evidence/T-1078.md`。
- **变更量**：实测 `+236/−43`（`-w` 同；机械 15 = `CODE_WIKI.md` +3/−3 与 `wiki/test-list.md` +5/−4 的 `doc_sync --write` 标记；`color-moved=blocks` 搬移 0 ⇒ 人写 `+228/−36 = 264 ≤ 1000`）。超预估：`+228/−36` 实测 vs `+150/−80` 预估（新增 1.52× / 删除 0.45×），原因：5 条新测试（A1–A5 含极值/宽字符/交叉核对约 150 行）占新增大头，生产收敛约 +70/−29；删除侧因 GUI 两处 match 改短后仅 −36。

**收尾验收**（HEAD `d0c4f1a`；证据 `.scratch/arch-deepen-20261226/c6/evidence/`；编排 `.scratch/arch-deepen-20261226/c6/orchestration.md`）
- 期末四轴 review **通过（无需继续修改）**；无 Critical/Recommended；声明偏差核实：基线 `phase_state_light` 未知字符旧为 `Some("off")`（CONSENSUS 事实描述有误），新实现 `None`；`phase_state_preview` 显式保留 `"off"`、越界跳过，`phase_state_preview` 输出/UI 文本/RGB/`unwrap_or("off")` 逐字不变，`phase_state_light` 唯一调用方已补偿 ⇒ 外部行为等价；`apply_state` 状态机零改动。
- 主树全量：`cargo test --release` = lib 1117 + main 7 + traj_diag 1；`cargo test --manifest-path gui/Cargo.toml --release` = 380 passed；GUI release 构建干净（1 条既有 `SignalTimingRow` 提示）；`gui_smoke_check.py` 真实窗口通过（`ok: true`）。
- `python tools/gate.py --full` = **14/14 PASS**（HEAD `d0c4f1a`）：tests 1125（lib 1117 + main 7 + 1）、warnings 0、G1 `447232A8…0EAB` / 89,437,420 B 不变、proto_smoke 211/211、corpora 7/7、LS_* 42、deps 空、api_surface 0、churn 262（HEAD=d0c4f1a）。
- 债务处置：TD-311 消费完毕（T-1078 已入 TO-TICKETS 批次 266 归档；TECH_DEBT 处置记录新增 266 节并滚动 264 节至 `devlog/2026-12-private-history-2.md`）；期末 Architecture 观察（`gui/src/signals.rs::light_color` 仍按 `"red"/"yellow"/"green"` 字面匹配 `LinkLightView.light`，显示名改动会静默落入未知色）记候选 **TD-316**。

## 批次 265（2026-12-26）—— C5 仿真回合生命周期单一 owner（`SimRound`）

基线 `ea94501`（立项 T-1076/T-1077）；提交见 `git log --grep T-1076`。

**T-1076 实现**
- 新增 `src/sim_round.rs`（`pub mod sim_round;`）：`SimRound { sim: Mutex<Simulator>, recorder: Mutex<ResultRecorder> }` —— 仿真回合生命周期唯一 owner：`new` / `with_sim` / `with_recorder` / `sim_mut` / `recorder_mut` / `step_and_record`（每步恰一次 `record_step`，锁序 sim → recorder）/ `reset`（先 sim 复位释放再 recorder 清空，不嵌套）/ `replace_sim`（换内核 + 清账，调用方先完成全部可失败步骤）/ `export_results`（只锁 recorder，经 `result_api::dispatch("showSimulationResult", {})`）；`#[cfg(test)] pub(crate) lock_sim`/`lock_recorder` 供宿主保持既有测试 guard 签名。
- `src/server_state.rs`：`ServerState { round: SimRound, result_dir: PathBuf }`；`new/with_sim/with_recorder/with_recorder_dir/reset_round/step_and_record/test_sim/test_recorder` 签名逐字保持、全部委托 owner（`with_recorder_dir` 经本模块 `with_recorder` 再委托，`result_dir` 仍留 `ServerState`）；零调用点改动、无需 `API-SURFACE` 声明。
- 文档真实化：`src/result.rs`（生命周期/入账入口/挂点）、`src/server_state.rs`、`src/legacy_api.rs` 注释、`wiki/modules.md`（`sim_round.rs` 新行 + 依赖方向）、`wiki/file-tree.md`、`wiki/socket-api.md`（挂点/清零）；`doc_sync --write` 重算 `CODE_WIKI.md`/`wiki/test-list.md` 机械标记。
- **T-1076 测试**（主库 lib 1104 → 1114，+10）：`step_and_record_advances_sim_once_and_records_exactly_once`（A1）、`step_and_record_without_vehicles_advances_time_and_records_nothing`、`reset_clears_sim_and_recorder_together_and_again_records_from_one`（A2）、`replace_sim_swaps_kernel_and_clears_recorder`（A3）、`export_results_writes_files_from_current_recorder_through_result_api`（A4）、`export_results_keeps_success_text_when_target_dir_is_unusable`、`sim_mut_and_recorder_mut_borrow_kernel_and_recorder_directly`、`production_step_calls_only_go_through_round_owner`（A6：`src_scan::code_only` 掩码 + `#[cfg(test)]`+`mod tests` 行对切生产段，`server_state.rs`/`legacy_api.rs`/`protocol.rs` 计 0、`sim_round.rs` 恰 1+1；豁免 `src/sim/**`/`src/bin/**`/`lib.rs`/`main.rs`/`gui/**`）、`concurrent_step_and_record_with_recorder_reads_does_not_deadlock`（A7：`SimRound: Send + Sync`，200 步并发 + 嵌套读 + 并发导出）；`server_state.rs` 新增 `server_state_accessors_and_round_share_one_owner`（A5；两条既有测试断言未改）。A6 的 `gui/src/controller.rs` 整文件条款按票面文件范围（不改 GUI）顺延到 T-1077。
- **T-1076 验证**：`cargo build --release` 0 warning；`cargo test --release` lib 1114 passed（+10）/ main 7 passed / doc 1 passed；定向突变 5 条全红并复原（双记 → A1/A2/A3/A4/A6/A7 7 红；删 `record_step` → 同 7 红；`reset` 只清 sim → A2/A4/`reset_round_clears_sim_and_recorder`/A5 4 红；`replace_sim` 不清账 → A3 红；`ServerState::step_and_record` 绕过委托手写 step+record → A6 红）；`src/sim.rs` 零 diff（SHA256 `58471914…C71A`）；`proto_smoke` 211/211；`gate --full --only g1,corpora` G1 `447232A8…0EAB` / 89,437,420 B + 语料 7/7；`doc_sync --check` 通过；证据 `.scratch/arch-deepen-20261226/c5/evidence/T-1076.md`。
- **变更量**：实测 `+707/−61`（`-w` 同；机械 20 = `doc_sync` 派生的 `CODE_WIKI.md`/`wiki/test-list.md` 标记；`color-moved=blocks` 搬移 14/14 ⇒ 人写 `+682/−38 = 720 ≤ 1000`）。超预估：`+682/−38` 实测 vs `+390/−110` 预估（新增 1.75× / 删除 0.35×），原因：`sim_round.rs` 9 条测试（含 200 步并发、导出文件断言、源码词法掩码扫描）约 430 行超预估约 170 行；`server_state.rs` 旧文档改写而非删除 + 新 A5 测试 44 行 ⇒ 删除侧少约 40 行。

**T-1077 实现**（承接 T-1076 提交 `2255c02`）
- `gui/src/controller.rs`：`WorkerCore` 持 `round: SimRound`（+ `cfg`/`seq`/`epoch`/`playing`/`speed`/`finished`），删 `sim`/`recorder` 两字段；`advance_steps` 循环 `round.step_and_record()` + `seq += 1` + `reached_end` 经 `with_sim`；`load_network` 先在局部完成解析/构造后 `round.replace_sim(new_sim)`（失败零副作用）；`reset` 用 `round.reset()`；`export_results` 调 `round.export_results(dir)` 并保留 stale 守卫与文件 diff；`result_snapshot` 经 `with_sim` 内嵌套 `with_recorder`（锁序 sim → recorder）；`apply_control`/`build_frame`/`static_view`/`state`/`dt`/`step_once`/`step_batch` 全经 owner 作用域访问、语义不变；测试适配 `recorder_for_test(&mut self)`（经 `recorder_mut`）与 `#[cfg(test)] nmv_agent_count()`（经 `with_sim` 读投影，替代 `nmv()` 防守卫逃逸）。
- **A6 GUI 条款收口（声明范围扩展）**：`src/sim_round.rs` **仅测试段**把 `SCAN_TARGETS` 4→5 加入 `gui/src/controller.rs`，`production_lines` 容忍 `#[cfg(test)]` + `#[path = "…"]` + `mod tests;` 行组；重写扫描范围/豁免文档（实际 5 份扫描文件 + 明确不扫清单）；`src/sim_round.rs` 生产逻辑零改动；`wiki/modules.md` 同步扫描清单；`.scratch` `spec.md`/`issues/T-1077.md` 记范围扩展。
- **T-1077 测试**（GUI 371 → 378，+7）：`advance_steps_records_one_row_per_step_through_shared_round_owner`（B1）、`reset_and_load_clear_round_recorder_through_shared_owner`（B2）、`load_network_failure_leaves_sim_recorder_epoch_and_seq_untouched`（B3）、`finished_boundary_records_exactly_the_final_step`（B4）、`zero_steps_records_nothing_and_builds_no_frame`（B5）、`export_after_reset_and_stale_guard_use_shared_round_owner`（B6）、`result_snapshot_and_control_do_not_record_or_advance`（B7）；`nmv_runtime_binds_only_when_inputs_nonempty_and_advances_with_steps` 改 `nmv_agent_count()` 断言语义不变；B8 既有 GUI 回归全绿。
- **T-1077 验证**：`cargo test --manifest-path gui/Cargo.toml --release` = 378 passed / 0 failed；`cargo build --manifest-path gui/Cargo.toml --release` exit 0（仅既有 `SignalTimingRow` 提示 1 条，与基线同）；主库 `cargo test --release` = lib 1114 / main 7 / doc 1 全绿、`cargo build --release` 0 warning；定向突变 7 条全红并复原（GUI 绕过 owner 手写 step+record（行为等价）→ 主库 A6 红 `gui/src/controller.rs: .step()×1 / record_step(×1`；`advance_steps` 漏记 → 11 红；`reset` 只清 sim → 5 红；`load_network` 失败先 reset → 2 红；去掉 stale 守卫 → 2 红；到达 end_time 先 break 后计数 → 5 红；`result_snapshot` 推进一步 → 2 红）；`python scripts/doc_sync.py --check` 通过；证据 `.scratch/arch-deepen-20261226/c5/evidence/T-1077.md`。
- **变更量**：实测 `+489/−80`（`-w` `+486/−77`；机械 +2/−2 = `CODE_WIKI.md` 的 `src_size` 标记；`color-moved=blocks` 搬移 0 ⇒ 人写 `+484/−75 = 559 ≤ 1000`）。超预估：`+484/−75` 实测 vs `+190/−150` 预估（新增 2.55× / 删除 0.5×），原因：GUI 测试新增 7 条（B1–B7，约 377 行含注释与断言）超预估约 170 行；`controller.rs` 适配与文档 +78/−61；`src/sim_round.rs` A6 扫描扩展（仅测试段）+23/−9 为声明范围扩展；旧实现约 60 行被改写/替换 ⇒ 删除侧仅 75 行。

**收尾验收**（HEAD `3d7e733`；证据 `.scratch/arch-deepen-20261226/c5/evidence/`；编排 `.scratch/arch-deepen-20261226/c5/orchestration.md`）
- 波 1 增量审核「通过（可进入波 2）」（2 Recommended 已由 T-1077 闭环：GUI 文档兑现、A6 扫描含 `gui/src/controller.rs`）；期末四轴 review **通过（无需继续修改）**：无 Critical/Recommended；仅 1 条既有并发窗口（`reset` 释放 sim 锁后才清 recorder，与并发 `step_and_record` 交错可丢一行；旧 `ServerState::reset_round` 同形、两宿主目前串行不可达）⇒ 记录 **TD-314**；另有 SimRound 小项（`with_sim` 不可重入文档、bench 扫外清单、`sim_mut`/`recorder_mut` 测试面、`export_results` `None` 支路）记 **TD-315**。
- 主树全量：`cargo test --release` = lib 1114 + main 7 + doc 1；`cargo test --manifest-path gui/Cargo.toml --release` = 378 passed；GUI release 构建干净（1 条既有 `SignalTimingRow` 提示）；`gui_smoke_check.py` 真实窗口通过（`ok: true`）。
- `python tools/gate.py --full` = **14/14 PASS**（HEAD `3d7e733`）：tests 1122（lib 1114 + main 7 + 1）、warnings 0、G1 `447232A8…0EAB` / 89,437,420 B 不变、proto_smoke 211/211、corpora 7/7、LS_* 42、deps 空、api_surface 0、churn 559（HEAD=3d7e733）。
- 债务处置：TD-310 消费完毕（T-1076/T-1077 已入 TO-TICKETS 批次 265 归档；TECH_DEBT 处置记录新增 265 节并滚动 263 节至 `devlog/2026-12-private-history-2.md`）；`src/sim.rs` 零 diff（SHA256 不变）。

## 批次 264（2026-12-26）—— C4 编辑事务 seam（undo/rollback/persist 单一入口，架构审查候选 4）

基线 `c67ad0f`（master 含 C3 收尾与 T-1073/T-1074 立项）；提交见 `git log --grep T-1073`（T-1074 见其 commit）。

**T-1073 实现**
- 新增 `gui/src/road_editor/txn.rs`：`EditTransactions`（`RoadEditor.edits`）持有 UI 帧合并状态；`RoadEditor::run_edit(timing, label, op, message)` 为唯一写事务入口（`TxnTiming::{Immediate, Frame}`、`Edit<T>{value, changed}`、`Committed<T>{value, changed, immediate}`）：成功 changed → 清 error → 记历史（label）→ Immediate 压撤销+标待写 / Frame 只标待写并计入帧 `mutated` → 可选覆盖 message；失败 `restore` 快照 + `error` + `Err`；no-op 无副作用。
- 帧末合并从 `ui.rs` 移入 seam：`begin_frame`/`note_frame_mutation`/`end_frame`（`end_frame` 取走帧态、`mutated && !immediate_committed` 才 `push_undo_mark_pending`；重复/重入幂等）；`apply_command` 用 `note_command_outcome` 注入非事务命令 outcome，并新增 `CommandOutcome.history_recorded` 避免 seam 已记历史/待写被重复记。
- `transact` 退化为 `run_edit(Immediate, None, …)` 薄壳；`apply_table_command`/表族宏/静态车路径/`ToggleEmergency` 走 `run_edit(Frame, Some(label), …)`；`apply_command_inner` 立即命令分支改走 `run_edit(Immediate, Some(label), …)`（`change_lane_num` 拆 `change_lane_num_txn(label)`）；`merge_outcome` 只合并 action，`apply_table_ui_flags` 去掉两个 `&mut bool`。保留表族命令失败快照回滚（C3 下等价无操作）。双标路径收敛为单标：`edit_revision` 绝对增量在 transact/命令路径由 2 次降为 1 次，`persist_pending()` 布尔与防抖语义逐点不变（CONSENSUS §8-A4）。
- **T-1073 测试**（新 10 条，GUI 351 → 361 passed）：`edit_txn_matrix_ui_and_table_commands_lock_undo_history_persist_dirty`（A1）、`frame_end_coalesces_multiple_table_commands_into_one_undo_step`（A2）、`frame_end_skips_extra_step_after_immediate_command`（A3，含混合帧特征化）、`frame_table_command_failure_is_rolled_back_and_does_not_flush`（A4）、`end_frame_twice_is_idempotent_and_does_not_push_extra_undo`（A5，含 `begin_frame` 重入）、`frame_timed_command_without_frame_marks_history_persist_without_undo`（A6）、`history_labels_and_error_strings_are_identical_after_txn_seam`（A7）、`txn_success_marks_persist_and_failure_noop_do_not`（A8）、`failed_transaction_restores_full_session_snapshot`（A9）、`noop_transaction_leaves_session_undo_history_persist_and_message_untouched`（no-op 不变式）；A10 既有回归全绿。
- **T-1073 验证**：`cargo test --manifest-path gui/Cargo.toml --release` = 361 passed；`cargo build --manifest-path gui/Cargo.toml --release` 干净（仅既有 `SignalTimingRow` 提示）；定向变异 6 条全红并复原（去失败回滚 → A9 红；noop 标待写 → noop 测试红；`end_frame` 不清帧 → A5 红；去 `record_history` → A7 红；Frame 去 `mark_persist_pending` → A8 红；去帧末屏障 → A3 红）；证据 `.scratch/arch-deepen-20261226/c4/evidence/T-1073.md`。

**T-1074 实现**（拆票：原 T-1074 全量实测人写 ~1012+ 行 > 1000 上限 ⇒ 画布单击/几何写入路径与 B1/B2/B7/B8 拆至 T-1075；见 spec 修订日志）
- `gui/src/road_editor/txn.rs` 增 `DragSlot::{Geometry, CarRouteMarker, Node}`、`TxnTiming::Drag(DragSlot)`、`Edit::noop`、三槽 `DragTxn` 与 `begin_drag`/`end_drag`/`reset_drag`/`reset_drags`/`drag_active`：`run_edit(Drag(slot))` 成功时活动槽只标 `changed`（Geometry/CarRouteMarker 每次成功移动 `mark_persist_pending`，Node 不标）；空闲槽 Geometry/CarRouteMarker `push_undo_mark_pending`、Node 保持无操作（现状不对称）；失败回滚快照+error；no-op 无副作用。
- `RoadEditor` 删 `DragSession` 字段与 `geometry_drag`/`car_route_drag`/`node_drag` → `edits` 三槽；`begin_*_drag`/`end_*_drag` 公开签名保持（内部转 `begin_drag`/`end_drag`）；复位点 `open_path`/`ConfirmSavePreview`/`save`/`save_as_to` → `reset_drags()`，`ConfirmDiscard` → `reset_drag(Geometry)`，`persistence::restore_from` → `reset_drag(Geometry)`+`reset_drag(CarRouteMarker)`（2 行必要适配；CONSENSUS 复位点清单遗漏该文件；行为逐字保持：不复位 Node）。
- 拖拽入口迁移：`move_geometry_point`（`Edit::changed`/`noop`）、`move_car_route_marker`（同值 noop 清 error 现状保留在入口）、`move_nodes_linked`/`move_node_linked`（Node 槽，失败整批回滚 + 无会话 error 保持）。**行为差异（documented）**：几何控制点移动/`extend_geometry_tail` 成功经 seam 统一清 error（旧手写路径未清）。
- **T-1074 测试**（新 4 条，GUI 361 → 365 passed）：`drag_slots_begin_move_end_and_reset_keep_one_undo_step_and_zero_for_noop`（B3）、`standalone_move_geometry_and_marker_push_one_step_while_node_move_preserves_current_behavior`（B4，含 marker noop 清 error）、`drag_move_failure_restores_per_move_snapshot_and_records_error`（B5）、`canvas_interaction_drag_commits_through_txn_seam`（B6）；既有 `canvas_drag_sessions_are_independent_until_ended` 改 `drag_active` 访问器，B9-拖拽回归全绿。
- **T-1074 验证**：`cargo test --manifest-path gui/Cargo.toml --release` = 365 passed；`cargo build --manifest-path gui/Cargo.toml --release` 干净（仅既有 `SignalTimingRow` 提示）；定向变异 4 条全红并复原（每次移动即压撤销 → B3 红；end 不判 changed 提交 noop → B3 红；去 marker noop 清 error → B4 红；活动槽去待写标记 → B3 红）；证据 `.scratch/arch-deepen-20261226/c4/evidence/T-1074.md`。

**T-1075 实现**（T-1074 拆出：画布单击/几何写入路径 + B1/B2/B7/B8）
- `canvas_add_rsu_at`：前置校验留在事务外（只设 error），`new_rsu` 赋值 + `session.add_rsu()` 移入 `run_edit(Immediate, Some("新增 RSU"), …)`（快照含旧表单、失败回滚含表单）；`canvas_pick_car_route`：校验与父归一化在事务外，`pick_car_route_endpoint` + `draft_dirty` + outcome 变体 message 入 `run_edit(Immediate, None, …)`，Started 成功后更新 `car_route_pick_parent`；`remove_car_route_marker` 改 `run_edit(Immediate, Some(command.history_label()), …)` 替代 `apply_command + push_undo`；`extend_geometry_tail` 改 `run_edit(Immediate, None, …)`（无选中路段 → noop）。
- 行为保持：错误串逐字、历史标签（新增 RSU / 删除车辆路径 / 删除静态车辆路径）、undo 步数与 persist/dirty、pick 回滚母状态/静态子表与父归一化现状；几何写入成功统一清 error（与 T-1074 同源的 documented seam 归一化）。
- **T-1075 测试**（新 4 条，GUI 365 → 369 passed）：`edit_txn_matrix_ui_table_canvas_and_drag_lock_step_label_rollback_persist_dirty`（B1）、`canvas_click_failure_restores_snapshot_keeps_undo_history_and_error`（B2）、`canvas_pick_and_drags_do_not_record_history_while_marker_delete_and_add_rsu_do`（B7）、`undo_redo_after_canvas_and_drag_transactions_restores_state_and_dirty`（B8）；B9 全量回归（T-1073/T-1074 新测试 + `canvas_interaction.rs` + C3 网关）全绿。
- **T-1075 验证**：`cargo test --manifest-path gui/Cargo.toml --release` = 369 passed；`cargo build --manifest-path gui/Cargo.toml --release` 干净（仅既有 `SignalTimingRow` 提示）；定向变异 4 条全红并复原（去 `新增 RSU` 历史标签 → B7 红；去标记删除历史标签 → B7 红；去 pick typeId 守卫 → B2 红；`extend_geometry_tail` 记历史 → B7 红）；证据 `.scratch/arch-deepen-20261226/c4/evidence/T-1075.md`。

**C4 评审修复（2026-12-26）**（评审结论：需修 Recommended，无 Critical）
- **F1a/F1b**：新增锁定测试 `geometry_move_and_extend_success_clear_prior_error_through_seam`（accepted delta：`run_edit` 成功统一清 error，几何点移动/`extend_geometry_tail` 成功后清先前 error）与 `canvas_entry_inside_open_frame_commits_one_step_and_one_history_label`（UI 帧打开期间画布单击入口走 Immediate 屏障：恰 1 步 undo + 1 条历史标签，帧末不补压）；spec 修订日志同步；两条测试均有定向突变红证（去 `error=None` → F1a 红；去 `immediate_committed` → F1b 红）。
- **F2**：修正 `canvas_add_rsu_at` 文档（改述 `run_edit` + `history_label()`）、`road_editor.rs` 顶部状态归属补 `txn`、`txn::drag_active` 文档注明 `commit_drag_move` 共用；订正证据 T-1073/T-1074/T-1075 的 color-moved 记录（gate 口径分别 +14/−14、+3/−3、+8/−1 ⇒ 人写 928/570/445，仍远低于 1000）。
- **F3**：`transact` 保留为 `remove_geometry_point` 唯一生产调用方的薄兼容壳并在文档注明。**F4**：`run_edit` 每次调用拍全量 `EditorSnapshot`（含几何拖拽 move，旧几何路径拖拽中不拍）为已知性能权衡记此，列为后续候选（本票不重构）。
- **验证**：`cargo test --manifest-path gui/Cargo.toml --release` = 371 passed（369→371）；`cargo build --manifest-path gui/Cargo.toml --release` 干净（仅既有 `SignalTimingRow` 提示）；`doc_sync --check` 通过；证据 `.scratch/arch-deepen-20261226/c4/evidence/review_fix.md`。

**收尾验收**（HEAD `d2bc1ae`；证据 `.scratch/arch-deepen-20261226/c4/evidence/`）
- 期末四轴 code review：首轮需修 Recommended（几何/帧内屏障两处归一化未进 spec/无测试、3 处文档、证据 color-moved 小出入、per-move 快照权衡）→ 修复轮 1（`d2bc1ae`）→ 复审 **通过（无需继续修改）**；无 Critical。
- 主树全量：`cargo test --manifest-path gui/Cargo.toml --release` = 371 passed；GUI release 构建干净；`gui_smoke_check.py` 真实窗口通过（`ok: true`，2026 B）。
- `python tools/gate.py --full` = **14/14 PASS**（HEAD `d2bc1ae`）：tests 1112（lib 1104 + main 7）、warnings 0、G1 `447232A8…0EAB` / 89,437,420 B 不变、proto_smoke 211/211、corpora 7/7、LS_* 42、deps 空、api_surface 0、churn 63（HEAD=d2bc1ae）。
- 债务处置：TD-309 消费完毕（T-1073/T-1074/T-1075 已入 TO-TICKETS 批次 264 归档；TECH_DEBT 处置记录新增 264 节并滚动 262 节至 `devlog/2026-12-private-history-2.md`）；期末残余（run_edit 每次 move 拍全量 `EditorSnapshot` 的 per-move 性能权衡；混合帧「Frame 后 Immediate」仍 1 步未拆）落盘候选 **TD-313**。

## 批次 263（2026-12-26）—— C3 EditorSession 模型写入统一网关（架构审查候选 3）

基线 `77a1a99`（master 含 C2 收尾与立项）；提交见 `git log --grep T-1070`（T-1072/T-1071 见各自 commit；评审修复见 `git log --grep 评审修复`）。

**T-1070 实现**
- `gui/src/road_editor.rs` 新增私有网关：`DraftApply::{Auto,Direct}`、`DraftSync::{None,Lanes,RouteBackfill,FamiliesRefuse,FamiliesOverwrite,Topology}`、`ChangedTables`、`Committed<T>` 与 `EditorSession::commit_model(apply, sync, op)`：模型副本上可选 `apply_drafts_to` + 闭包 → 旧/新模型 DTO 差分得受影响表 → 按策略检查受影响族未应用草稿（Refuse/Topology 命中即整体拒绝）→ 成功才提交并按策略刷新。
- 宏 `snapshot_families!` 新增 `@changed`（Vec/Option/带子行 Vec，比较模型 DTO 与 `car_routes` 子行）；宏生成 `changed_families` / `pending_changed_families` / `refresh_changed_families`（仅重建受影响族）；`refresh_table_drafts_from_model` 全 15 族无条件重建删除；`refresh_topology_drafts(families)` 只重建路由/节点/车道 + 受影响族草稿。
- 迁移写入点：`apply_drafts`（Auto+RouteBackfill）、`set_lane_num`（Auto+Lanes）、`add_connector`（Auto+None）、`remove_selected_connector`（Direct+None，获得副本原子性）、`rebuild_connectors`、`generate_node_connectors`（新会话方法，命令层只调它）、`add_route`/`remove_route`/`move_node_linked`（Auto+Topology）、`toggle_emergency`（Direct+None，多次 `update_lane` 同一次提交）、`remove_rsu`/`remove_trunk_line`/`import_signal_timing_xml_from_path`（Direct+FamiliesOverwrite）。`self.model =` 非测试区仅剩网关与 `restore`。
- **D1**：拓扑操作（增删路段/节点联动）遇到受影响族未应用草稿 → 拒绝（`存在未应用的表格草稿（…）；请先点击行内「应用」或撤销后再执行该操作`），模型/草稿/撤销/盘不变。**D2**：未受影响族 pending 草稿保留（旧实现重建全 15 族静默去）；保存仍由 `ensure_table_drafts_applied` 阻断。**D3**：`toggle_emergency` 中途 `update_lane` 失败整体不提交（旧实现前半写入留模型）。**D4**：`remove_selected_connector`/RSU/干线/配时/应急直接调用失败均网关本地回滚，成功输出不变。**D5**：简单节点拖动不重建任何表族（仅 routes/nodes/lanes）。
- **T-1070 测试**（新 10 条，GUI 333 → 343 passed）：`commit_model_reports_exact_changed_tables`（A1）、`delete_route_cascade_refreshes_all_five_family_drafts_and_save_succeeds`（A2）、`topology_op_refuses_when_changed_family_has_unapplied_draft`（A3）、`topology_op_preserves_pending_drafts_in_unchanged_families`（A4）、`failed_model_op_leaves_session_identical_and_no_partial_refresh`（A5）、`explicit_replace_ops_overwrite_pending_family_drafts`（A6）、`lane_num_change_preserves_emergency_and_refreshes_through_gateway`（A7）、`toggle_emergency_writes_lines_and_is_atomic_through_gateway`（A8）、`remove_connector_rebuild_and_generate_node_connectors_keep_errors_and_undo`（A9）、`gateway_keeps_v1_session_shape_and_restore`（A10）；A12 见验证。
- **拆票**：T-1070+T-1072 全量实测 `+1069/−275`（tests +632）超 1000 行硬上限 ⇒ `RoadEditor` 直写（`move_car_route_marker`/`canvas_pick_car_route`）与 A11 拆至 T-1072（`spec.md` 修订日志、`issues/T-1072.md`、TO-TICKETS）；T-1070 实测 `+814/−120`（`-w` 782/88，搬移 0；人写 < 1000）。
- **验证**：`cargo test --manifest-path gui/Cargo.toml --release` = 343 passed；`cargo build --release` 干净（1 条既有 `SignalTimingRow` 提示）；定向变异 5 条全红并 `git diff --exit-code` 复原（去 pending 守卫 → A3 红；无条件重建全 15 族 → A4 红；硬编码漏 nmv/transects 的族名单 → A1/A2 红；应急改回直写无副本回滚 → A8 红；表族刷新改 no-op → A2 红）；证据 `.scratch/arch-deepen-20261226/c3/evidence/T-1070.md`。

**T-1072 实现**（自 T-1070 拆出：RoadEditor 车辆路径直写迁移）
- `EditorSession::update_car_route_marker`（父/静态标记只改 `roadNo`/`desRoadNo`/`location` 并同步草稿行同名字段；值未变 `Ok(false)` noop；草稿行缺失在提交前拒绝）与 `EditorSession::pick_car_route_endpoint`（起点新建父 / 终点追加静态 + 同父 `volume` 平均分配，模型写单次 `commit_model(Direct, None, …)` 提交后同步草稿行）。
- `RoadEditor::move_car_route_marker` / `canvas_pick_car_route` 只保留参数校验、快照回滚、成功消息与撤销/脏标记；`session.model.update_car_route`/`update_static_car_route`/`add_car_route`/`add_static_car_route` 直调消失（源码扫描断言）。
- **T-1072 测试**：`car_route_marker_and_canvas_pick_go_through_gateway_with_unchanged_behavior`（A11；含无变化 noop 不压撤销、同族静态子行 pending 原文保留、起点/终点画布选线与 volume 重分配）；既有 marker/canvas 回归全绿；GUI 343 → 344 passed。
- **T-1072 验证**：`cargo test --manifest-path gui/Cargo.toml --release` = 344 passed；`cargo build --release` 无新增 warning；定向变异 3 条全红并 `git diff --exit-code` 复原（去草稿行字段同步 → A11 红；去 noop 守卫 → A11 红；跳过新建父草稿行 push → A11 红）；实测 `gui/src/road_editor.rs` +259/−155（整票 +266/−156：DEV_LOG +6、TO-TICKETS +1/−1），`-w` 同，`color-moved=blocks` +46/−49 ⇒ 人写 327（证据 `.scratch/arch-deepen-20261226/c3/evidence/T-1072.md`）。

**T-1071 实现**（表族/车辆路径行级命令接入网关 + 全局干净草稿不变式）
- 宏生成 12 个 list 族 `$l_oa/$l_ou/$l_or` 与 2 个 single 族 `$s_oa/$s_ou` 的模型写改走 `commit_model(Direct, None, …)` + 原有行级配对（add push 表单原文 / remove 删行 / update 保留行原文；不重建整族）；手写 `add/update/remove_car_route`、`add/update/remove_static_car_route` 同样改走网关；`update_car_route` 的父子编号级联与 `car_route_pick_parent` 补丁保留。
- 至此非测试区 `self.model =` 仅剩网关与 `restore` 两处；全部模型变更（表族 CRUD/车辆路径手工方法/非表族写入口）均经 `commit_model`。
- **T-1071 测试**（新 4 条，GUI 344 → 348 passed）：`every_model_mutating_command_keeps_table_drafts_consistent`（B1；源码扫描门禁 + 50 条命令矩阵 + 连接器四命令）、`manual_car_route_commands_preserve_pending_sibling_rows`（B2）、`family_command_single_value_overwrite_and_raw_text`（B3）、`restored_session_after_topology_ops_stays_consistent`（B4；v1 样本恢复 pending 集合不变 + 恢复态级联拒绝/应用/保存 + v1 键形）。
- **T-1071 验证**：`cargo test --manifest-path gui/Cargo.toml --release` = 348 passed；`cargo build --release` 无新增 warning；定向变异 3 条全红并 `git diff --exit-code` 复原（宏 list 新增保留 `self.model` 直写 → B1 源码门禁红；手写车辆路径更新保留 `self.model` 直写 → B1 源码门禁红；`$l_or` 漏删草稿行 → B1 矩阵 `RemoveNmv` 红）；实测 `gui/src/road_editor.rs` +387/−15（整票 +394/−16，`-w` 同，搬移 0；证据 `.scratch/arch-deepen-20261226/c3/evidence/T-1071.md`）。

**评审修复**（提交见 `git log --grep 评审修复`；证据 `.scratch/arch-deepen-20261226/c3/evidence/review_fix.md`）
- **Critical（Falsify 🔴）**：旧 `FamiliesOverwrite` 按模型差分刷新，显式替换产生**等值 DTO** 时 pending 草稿不被覆盖（模型 `offset=7` + 草稿 `offset="99"` + 等值 `ImportSignalTimingXml` ⇒ 返回 Ok 但草稿仍 99、保存阻断、应用写回 99）。修复：`DraftApply`/`DraftSync` 合并为 `CommitPolicy`（`SaveBackfill`/`ApplyLanes`/`ApplyNone`/`DirectNone`/`Topology`/`DirectOverwrite(&'static [&'static str])`；`FamiliesRefuse` 折叠进 `Topology`），`commit_model(policy, op)` 一次穷举拆出写前应用/写前守卫/写后刷新三轴；`DirectOverwrite(&["signal_timings"])`/`(&["rsu"])`/`(&["trunk_line"])` **无条件**重建目标表族（不看差分）；`DirectNone` 文档明确「调用方负责行级同步草稿，网关不刷新」；`#[allow(dead_code)]` 改 `#[cfg_attr(not(test), allow(dead_code))]`（`FamiliesRefuse` 消失后仅剩 2 处）。
- **回归测试**（新 3 条，GUI 348 → 351 passed）：`import_signal_timing_equal_value_overwrites_pending_draft_and_saves`（直调网关验证等值导入 `changed.families == []` 仍重建草稿 + 命令路径 offset 99→7、`unapplied_table_drafts()` 空、save 成功、重读 offset=7）、`remove_rsu_and_trunk_line_takeover_overwrites_pending_draft`（三条 RSU〔A,B,B〕等值接任 + 两条干线〔前,后〕接任；pending 均被覆盖、草稿显示接任行、save 成功、文件 rsu 2 条/trunkLine 1 条）、`source_scan_gate_ignores_comments_and_string_literals`（掩码自测）。既有 A6 `explicit_replace_ops_overwrite_pending_family_drafts` 仍绿。
- **D6（行为差异）**：多 `<rsu>` 文档删主 RSU 后，前一条有效 `<rsu>` 接任并进入草稿（旧 GUI `self.rsu = None` 无条件清空）；主干线删除由前一条 `<trunkLine>` 接任；显式替换/删除无条件覆盖该族 pending（已记 CONSENSUS §4 D6 + spec 显式差异）。
- **B1 矩阵补全**：补 `AddSignalTiming`/`UpdateSignalTiming`/`RemoveSignalTiming`（15 族全覆盖；矩阵 50 → 53 条命令）。
- **Standards**：源码扫描门禁改为代码掩码扫描——`mask_code_only`（词法掩掉 `//`/嵌套 `/* */` 注释、普通/原始/字节字符串、字符字面量；同口径改写自 `src/lib.rs::src_scan`）→ `compact_code` 去空白，门禁/自测共用；两份新测试的 `keys` 闭包去重为 `sorted_json_keys`。
- **NIT/A1**：A1 的 `changed.families` 按 `snapshot_families!` 宏声明顺序断言为 `["nmv","car_inputs","capture_points","car_routes","transects"]`（spec/CONSENSUS 原字面数组顺序与声明顺序不一致，按 §3.1「按声明顺序输出」实现）；T-1072 变更量按 gate 同口径（`color-moved=blocks` +46/−49 ⇒ 人写 327）已与证据对齐。
- **残余（不阻断）**：20/28 个 `CommitPolicy::DirectNone` 写入点仍由调用方手工配对草稿行（主会话另记 TECH_DEBT 候选）；`DEV_LOG.md` 超滚动提示留给收尾。
- **验证**：`cargo test --manifest-path gui/Cargo.toml --release` = 351 passed；`cargo build --release` 无新增 warning；`python scripts/doc_sync.py --check` 通过；定向变异 2 条全红并 `git diff --exit-code` 复原（`DraftRefresh::Families` 改为仅差分命中时刷新 → 等值导入与 RSU 接任两条新测试红、A6 仍绿；`mask_code_only` 跳过 `//` → 掩码自测红）；gate 口径变更量：原始 `+461/−106`（`-w` +455/−100；color-moved 搬移 +1/−1 ⇒ 人写 +454/−99 = 553）见证据。

**收尾验收**（HEAD `ba3f985`；证据 `.scratch/arch-deepen-20261226/c3/evidence/`）
- 期末四轴 code review：首轮 **需修 Critical**（`FamiliesOverwrite` 以模型 DTO 差分驱动，显式替换产生等值 DTO 时 pending 草稿不被覆盖 → 导入被静默回退）→ 修复轮 1（`ba3f985`）→ 复审 **通过（无需继续修改）**；全部 🟡 落地（Overwrite 无条件重建 + 等值/RSU 接任回归、源码门禁掩码注释/字符串、`cfg_attr` 替代裸 allow、B1 矩阵补 SignalTiming 三命令、D6 记档）。
- 主树全量：`cargo test --manifest-path gui/Cargo.toml --release` = 351 passed；GUI release 构建干净（1 条既有 `SignalTimingRow` 提示）；`gui_smoke_check.py` 真实窗口通过（`ok: true`，2028 B）。
- `python tools/gate.py --full` = **14/14 PASS**（HEAD `ba3f985`）：tests 1112（lib 1104 + main 7）、warnings 0、G1 `447232A8…0EAB` / 89,437,420 B 不变、proto_smoke 211/211、corpora 7/7、LS_* 42、deps 空、api_surface 0、churn 553（HEAD=ba3f985）。
- 债务处置：TD-308 消费完毕（T-1070/T-1072/T-1071 已入 TO-TICKETS 批次 263 归档；TECH_DEBT 处置记录新增 263 节并滚动 236 节至 `devlog/2026-12-private-history-2.md`）；期末 Architecture 残余（20/28 个 `DirectNone` 写点仍由调用方手工配对草稿行）落盘候选 **TD-312**。

## 批次 262（2026-12-26）—— C2 查看器 epoch 状态单一 owner（`ViewerSession`）

基线 `74addd3`；提交见 `git log --grep T-1068`（T-1069 见其 commit）。

- 新增 `gui/src/viewer_session.rs`：`ViewState` 原样搬入（`app::ViewState` re-export 保留）；`ViewerSession` 拥有唯一 epoch 游标（`view.epoch`）与 events/history/selection/interp/NMV 轨迹；`apply_event` 在 epoch 前进时先 `reset_epoch_scoped()` 再按 events → history → trails → interp 喂被接受帧；访问器 `epoch/accepts_epoch/view/take_static_changed/events/history/selection/select/interp/nmv_trails`。
- 消费者去游标：`EventLog`/`SeriesHistory`/`Selection`/`FrameInterpolator` 删 epoch 字段与 `sync_epoch`/`epoch()`，增 `clear()`/`reset()`（`push_frame(&FrameView)`、`on_frame` 只比 `cur_seq`）；`GuiApp` 六字段（view/events/history/selection/interp/nmv_trails）收为一个 `session: ViewerSession`，`drain_events` 删喂帧循环与轨迹后置清空。
- **D1（行为差异）**：旧实现在喂帧后才 `nmv_trails.clear()`，同一次 drain 内新 epoch 帧的轨迹被清掉；现在先复位再喂帧，同 drain 新 epoch 的轨迹/事件/曲线/插值保留（旧 epoch 数据不残留）。
- **T-1068 测试**：`viewer_session_feeds_accepted_frames_in_acceptance_order`、`nmv_trails_skip_non_finite_and_cap_at_40`、`epoch_bump_resets_every_session_derived_state`、`epoch_bump_keeps_new_epoch_state_from_same_drain`、`same_epoch_static_and_duplicate_frames_do_not_clear_derived_state`、`stale_epoch_frame_and_status_are_dropped_without_resetting`；迁移 `interpolator_extrapolates_on_increasing_seq_and_resets_on_reset`、`selection_clear_empties_only_on_clear`、`series_history_capped_and_clear_empties`、`clear_empties_entries`。
- 验证：`cargo test --manifest-path gui/Cargo.toml --release` = 328 passed（基线 322 + 新 6）；release 构建干净（1 条既有 warning）；定向变异 4 条全红并复原（先喂后清、漏清 interp、喂后再比 epoch、关掉轨迹 40 点上限）；证据 `.scratch/arch-deepen-20261226/c2/evidence/T-1068.md`。
- **T-1069 实现**（提交见 `git log --grep T-1069`）：
  - `ControlPanel` 删 `log_epoch`/`sync_epoch` → `reset_for_epoch()`（只清日志，保留表单输入与可见性）；`push_result` 的 `epoch` 仅作 `ControlLogEntry.epoch` 元数据，不再跨 epoch 自清。`DetectorHistory` 删 `epoch`/`sync_epoch`/`epoch()` → `clear()`，`push_snapshot` 不再按 epoch 清空。`ResultsPanel::sync_epoch` → `reset_for_epoch()`（清 snapshot、history、last_export、last_cycle_export；保留导出目录与周期图选择）。
  - `app.rs` 新增私有纯函数 `route_event_to_panels(&WorkerEvent, current_epoch, &mut ControlPanel, &mut ResultsPanel)`：同 epoch 的 `ControlResult`/`ResultSnapshot`/`ExportResult` 转发，过时 epoch 载荷直接丢弃；`drain_events` 改用该路由并在 `session.epoch()` 变化处调 `reset_after_epoch_change()`（`controls.reset_for_epoch` + `results.reset_for_epoch` + `canvas.reset(EpochChange)`），删除末尾面板 `sync_epoch` 调用与旧顺序；`gui/src/*.rs` 中 `sync_epoch|log_epoch|cur_epoch` 零命中。
  - **D2（行为差异）**：周期 CSV 导出回执 `last_cycle_export` 只在 epoch 转换清空（旧实现每 drain 清一次、只活一帧）。
  - **D3（行为差异）**：旧 epoch 面板载荷在进入面板前丢弃，不再先写后清（不误伤当前 epoch 日志/检测器历史/快照/导出回执）。
  - **T-1069 测试**：`control_panel_log_newest_first_capped_and_reset_for_epoch_clears`、`results_panel_reset_for_epoch_clears_snapshot_history_export_and_cycle_receipt`、`detector_history_push_dedups_and_clear_empties`、`stale_epoch_panel_payloads_are_dropped_without_touching_current_state`、`same_epoch_panel_payloads_are_forwarded`、`app_epoch_bump_clears_every_derived_state`、`cycle_export_receipt_persists_until_epoch_change`；`cargo test --manifest-path gui/Cargo.toml --release` = 332 passed；定向变异 4 条全红并复原（去掉载荷 epoch 守卫、drain 每轮清周期回执、漏调 controls 复位、reset_for_epoch 漏清周期回执）；证据 `.scratch/arch-deepen-20261226/c2/evidence/T-1069.md`。
- **C2 评审修复**（提交见 `git log --grep 评审修复`）：F1 新增 drain 级测试 `drain_events_resets_in_place_between_epoch_bump_and_payload`（同 drain 三序：Static(new)→ControlResult(new) 保留、ControlResult(cur)→Static(new) 清除、Static(new)→ControlResult(old) 守卫丢弃；测试注入 `#[cfg(test)] injected_events` 队列走同一 `drain_events` 路径）；F3 `route_event_to_panels` 改收 `accepts_epoch` 谓词（生产传 `session.accepts_epoch`，守卫单源）；F5 `control_panel.rs` 模块文档改述 owner 驱动的 `reset_for_epoch`；F4 保持 before/after 比较（不扩 `apply_event` 返回签名）。GUI 测试 332 → 333 passed；定向变异 3 条（reset 移出循环、reset 提前到循环前、守卫恒真）全红并复原；证据 `.scratch/arch-deepen-20261226/c2/evidence/review_fix.md`。

**收尾验收**（HEAD `76aa200`；证据 `.scratch/arch-deepen-20261226/c2/evidence/`）
- 期末四轴 code review 复审结论「通过（无需继续修改）」；修复轮 1 后无阻断、无新问题（F2/F6 收尾项由主会话闭环）。
- 主树全量：`cargo test --manifest-path gui/Cargo.toml --release` = 333 passed；`cargo build --manifest-path gui/Cargo.toml --release` 干净（1 条既有 `SignalTimingRow` 提示）；`gui_smoke_check.py` 真实窗口通过（`ok: true`，avg_fps 53.6、accepted_frames 131）。
- `python tools/gate.py --full` = **14/14 PASS**（HEAD `76aa200`）：tests 1112（lib 1104 + main 7）、warnings 0、G1 `447232A8…0EAB` / 89,437,420 B 不变、proto_smoke 211/211、corpora 7/7、LS_* 42、deps 空、api_surface 0、churn 152（HEAD=76aa200）。
- 债务处置：TD-307 消费完毕（T-1068/T-1069 已入 TO-TICKETS 批次 262 归档；TECH_DEBT 处置记录新增 262 节并滚动 233 节至 `devlog/2026-12-private-history-2.md`）。

## 批次 261（2026-12-26）—— C1 画布交互控制器（`CanvasInteraction`）

基线 `417d7d2`；提交见 `git log --grep T-1065`（T-1066/T-1067 见各自 commit）。

**T-1065 实现**
- 新增 `gui/src/canvas_interaction.rs`：`CanvasInteraction::{handle, reset, paint_state}` + `CanvasInput`/`CanvasFrame`/`CanvasOutcome`/`CanvasPaintState`/`CanvasReset`（私有单槽 `ActiveDrag`）；`geometry_snap_tolerance` 迁入。
- `gui/src/app.rs`：删 6 个画布工具字段与 `canvas_click_action`/`canvas_car_route_click`/`canvas_add_rsu_at_pointer`/`marker_drag_allowed`，改持 `canvas`；`canvas_ui` 只构造输入、调 `handle`、按 `outcome`/`paint_state` 绘制与抑制平移；工作区切换/重载/关闭走 `reset`。
- `gui/src/road_editor.rs`：删 `canvas_drag_active`，增 `canvas_reject_foreign_net(picking)`（两条原异源错误串）与 `cfg(test)` 夹具 setter。
- 收紧：单槽互斥（四类拖拽至多一个）、框选抑制平移；reload/close 暂保留原语义（保留框选选择、不调 `end_*`，T-1066 改）。

**验证**
| 检查 | 结果 |
|---|---|
| `cargo test --manifest-path gui/Cargo.toml --release` | 296 passed |
| `cargo build --manifest-path gui/Cargo.toml --release` | 干净 |
| 变更量/证据 | `git show --numstat HEAD` 与证据 `.scratch/arch-deepen-20261226/c1/evidence/T-1065.md` |

**拆票**：控制器回归矩阵（标记/节点/框选/互斥/准入/复位/坏输入 + 框选不平移指针级）超出单票 1000 行人写上限 ⇒ 拆到 T-1067；T-1065 保留迁移的几何吸附测试与几何拖拽控制器测试。

**T-1066 实现**（`git log --grep T-1066`）
- `CanvasReset::EpochChange` 接入 `drain_events` 的 `was_epoch != view.epoch` 分支；`reset` 对四种原因统一经对应 `end_*` 闭合活跃编辑器拖拽（有改动 1 步撤销、无改动 0 步，重复 reset 幂等）。
- `Reload`/`Close`/`EpochChange` 清空已提交节点框选选择（`WorkspaceSwitch` 保留）；epoch 前进同时清进行中的框与批标志，旧选择不能恢复批量拖拽。
- 新增 4 条控制器测试 + 1 条 app 级测试；GUI 296 → 301 passed。

**T-1067 实现**（`git log --grep T-1067`，自 T-1065 拆出的回归矩阵）
- 控制器级测试 17 条：标记 press-origin/bound/跨路/撤销；右键与双击（`canvas_right_click_*` 断言自 app 迁入控制器，含两条异源错误串逐字与双击优先）；框选升序去重/新框清旧选择/点击清空/松手帧 clicked 不清/抑制平移；节点单/批量 1 步撤销与 Shift 抑制/取消；四工具互斥矩阵；准入（隐藏/异源/开关关）与续拖失去准入；`WorkspaceSwitch` 闭合拖拽且保留选择；坏输入（scale 0/NaN、NaN 指针、无指针）。
- app 级指针测试 `canvas_box_select_suppresses_pan`（egui Shift+拖拽框选不平移相机）；GUI 301 → 319 passed。
- 复位语义以 T-1066 落地后为准：`reset_reload_close_clear_transient_but_keep_selection`（T-1065 语义）已被 T-1066 的 `reload_close_clear_node_selection_workspace_switch_keeps_it` 与 `reset_closes_active_editor_drag_once` 取代。

**评审修复**（提交见 `git log --grep 评审修复`，按 code review F1–F7）
- F1：新增 `shift_press_on_geometry_point_starts_geometry_only`（Shift+按几何控制点只启几何拖拽、不框选、旧选择不变、拖拽期不平移）。
- F2：`CanvasPaintState` 增 `geometry_overlay`/`node_overlay`/`editor_overlay` 门控（`handle` 每帧按同源/可见/开关算一次），`canvas_ui` 不再重复 `visible && edits_net && *_enabled`，新增 `paint_gates_follow_visible_same_net_and_tool_switches`。
- F3：新增 `press_origin_none_falls_back_to_pointer_for_press_picks`；F6 `CanvasRightClick` 文档指向 `canvas_interaction.rs`；F7 `geometry_snap_tolerance` 降为模块私有。
- F4/F5 保留：`car_route_marker` 绘制字段留作后续叠加层；右键/双击 app 级测试保留（改为经控制器驱动）并另有控制器级复证。GUI 319 → 322 passed。

**收尾验收**（HEAD `6c1ec93`；证据 `.scratch/arch-deepen-20261226/c1/evidence/`）
- 期末四轴 code review 复审结论「通过（无需继续修改）」；修复轮 1 后仅余 1 条无消费者的读模型 Nit（`reset()` 不刷新 gates，`canvas_ui` 每帧先 `handle` 再读，无实际影响）。`review_fix.md` 记录修复与 6 条定向变异全杀。
- 主树全量：`cargo test --release` = 1104 lib + 7 main + 1 traj_diag；`cargo test --manifest-path gui/Cargo.toml --release` = 322 passed；GUI release 构建干净；`gui_smoke_check.py` 真实窗口 5 s 通过（avg_fps 51.9、accepted_frames 127、peak 107.04 MB、growth 33.29 MB）。
- `python tools/gate.py --full` = **14/14 PASS**：tests 1112、warnings 0、G1 `447232A8…0EAB` / 89,437,420 B 不变、proto_smoke 211/211、corpora 7/7、LS_* 42、deps 空、churn 152（HEAD=6c1ec93）、api_surface 0。
- 架构审查未消费候选 C2–C6 落盘 `TECH_DEBT.md` 候选区（TD-307…TD-311）；C1 候选按本批消费完毕。

## 批次 260（2026-12-26）—— 交付确认（T-1064/T-1058 留作后续）

用户确认接受当前交付：`master` HEAD `68c5ca6`；**T-1064**（编辑器画布绘制新路段/几何）与 **T-1058**（多场景 RL 训练方法复验，需训练资源）标记为「⏸ 留作后续」；goal 完成。已完成票、门禁与边界见各批次记录及最终交付总结。

> 按时间**倒序**记录"已经做了什么"：每轮的动机、改动、实测数字、负结果、被推翻的推断。
>
> **不写**：当前状态与验收（→ `PROJECT_REFERENCE.md`）；代码结构/开关/工具（→ `CODE_WIKI.md`）；
> 待办（→ `TO-TICKETS.md` / `TECH_DEBT.md`）。
>
> 本轮次的历史叙述**是防重复踩坑的主要资产**——尤其「被推翻的推断」与「否证的捷径」两节，
> 动手机理改动前先搜本文。

> **2026-12-25 批次 232 预检召回**：`persona.md` 已读；经验「注释依据/风险会过期、按实际代码与测试核对」「私有历史不在 Git，压缩前先逐字迁 devlog」「源码扫描测试只扫代码，避免注释假红/假绿」「测试优先行为/护栏，不绑定注释措辞」已读；守卫反查按摘要（未跑查询式）；预检：baseline `3842908`、`src/sim.rs` `8C045F6662D79808234515C235BEBF7882B35256C38C2ACE507382060E901013` / 72,615 B；`python tools/gate.py --full` 14/14 PASS（Rust 1097、Python exit 0，warnings 0）、worktree 可用、pre-commit + CI 双门禁；Python 无 requirements lock（可选降级）。

> **2026-12-25 批次 236 预检召回**：`persona.md` 已读；经验「长文档追加小节用最小锚点插入勿整节替换」「自指计数写死必然对不上」「文档命令必须按文档实跑一遍再发布」「批次文档收尾须与审核窗口对齐」已按摘要精读；守卫反查按摘要（相关笔记均带 summary）。预检：baseline `f8c6049`、`src/sim.rs` `E131AB32…CEB7990` / 70,618 B、工作区干净、worktree 可用、pre-commit + CI 双门禁；三道文档门禁 exit 0；Python 无 requirements lock 记可选降级项。本轮目标 = TD-303（`AGENTS.md` §4/§6 历史外迁）。

## 批次 259（2026-12-26）—— 框选节点批量拖拽（T-1063，缩小范围）

基线 `fad8771`；提交见 `git log --grep T-1063`。

**实现**
- `gui/src/road_editor.rs::move_nodes_linked(&[(i32,f64,f64)])`：同一世界增量逐个 `session.move_node_linked`，任一失败恢复快照并记录错误；成功标脏并合入一次撤销步。
- `gui/src/app.rs`：拖拽起点落在框选节点内时 `node_batch_drag=true`，拖拽中把同一 delta 应用到全部 `node_box_selected`；松开/异常结束清标志。普通单节点拖拽不变。
- 画布绘制新路段/几何未做，拆 T-1064。

**验证**
| 检查 | 结果 |
|---|---|
| `cargo test --manifest-path gui/Cargo.toml --release` | 296 passed |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1063/final-gate.txt` |

**否证清单 / 边界**
- 批量拖拽未新增独立单测（现有 GUI 全绿，路径复用单节点联动测试覆盖的 `move_node_linked`）；失败回滚基于会话快照。
- 不改模型/协议/G1；画布绘制未做。

## 批次 258（2026-12-26）—— 节点框选高亮（T-1061，缩小范围）

基线 `f30ed0c`；提交见 `git log --grep T-1061`。用户选择先做节点框选高亮；批量拖拽/画布绘制拆 T-1063。

**实现**
- `gui/src/road_editor.rs::pick_nodes_in_rect`：屏幕矩形内节点号，升序去重、跳过非有限坐标；新增测试 `pick_nodes_in_rect_selects_only_inside_and_sorts`。
- `gui/src/app.rs`：Shift+拖拽在节点编辑且路网同源时绘制矩形，松手计算框选节点并高亮圆环（只读选择）；Shift 时跳过节点拖拽；普通点击清空高亮；不改模型/不产生撤销步。
- GUI 296 passed。

**验证**
| 检查 | 结果 |
|---|---|
| `cargo test --manifest-path gui/Cargo.toml --release` | 296 passed |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1061/final-gate.txt` |

**否证清单 / 边界**
- 只读选择，不批量拖拽/删除/移动，不画新对象；画布绘制/批量操作拆 T-1063。
- 非有限/越界节点跳过；不写模型/协议/G1。

## 批次 257（2026-12-26）—— 信号灯头派生只读表（T-1062，缩小范围）

基线 `b449882`；提交见 `git log --grep T-1062`。

**实现**
- `road_editor.rs` 抽出 `phase_state_light(state, link_index)`（字符越界/非法返回 None），`phase_state_preview` 复用。
- 连接器面板新增「信号灯头表（派生只读，不写 XML）」：遍历 model connectors（nodeId>0、linkIndex>0），按同节点 signalTimings 列出各相位 `phaseNo:color`；无相位提示。
- 原版 `SignalHeadSign` 为运行期挂在 connector 上的视图对象，无独立 `signalHeads` XML；本票不新增 XML 契约/模型，不改协议/G1。

**验证**
| 检查 | 结果 |
|---|---|
| `cargo test --manifest-path gui/Cargo.toml --release` | 295 passed |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1062/final-gate.txt` |

**否证清单 / 边界**
- 派生只读不等于「独立 signalHeads XML 增删改查」；若未来产品要求新增 XML 段，须另立 ADR。
- 不改模型/信号/协议/G1；非法 nodeId/缺失字符不 panic。

## 批次 256（2026-12-26）—— PhaseState 灯头只读预览（T-1060，缩小范围）

基线 `1bcfaf2`；提交见 `git log --grep T-1060`。用户选择先做 PhaseState 只读预览；独立信号灯头实体表拆 T-1062。

**实现**
- `gui/src/road_editor.rs::phase_state_preview`：按同节点 `connector.node_id` 匹配、`linkIndex` 升序去重，取 `phaseState` 第 `linkIndex-1` 字符映射 `G=green/Y=yellow/R=red/其它=off`；非法数值/缺字符跳过；只读不改模型。
- 连接器面板新增「PhaseState 灯头预览（只读）」：逐 signalTimings 行显示节点/相位与 `L<link>:color` 标签。
- 新增 GUI 测试 `phase_state_preview_maps_sorted_link_index_to_lights`（含 off 映射）；GUI 295 passed。

**验证**
| 检查 | 结果 |
|---|---|
| `cargo test --manifest-path gui/Cargo.toml --release` | 295 passed |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1060/final-gate.txt` |

**否证清单 / 边界**
- 只读预览，不写 signalHeads/不改运行期信号/协议/G1；独立信号灯头实体表与 `PhaseStateEdit` 编辑能力未做，拆 T-1062。
- 字符越界/未知字符按跳过/off，不 panic。

## 批次 255（2026-12-26）—— 节点缺失连接器生成（T-1059）

基线 `7ec8174`；提交见 `git log --grep T-1059`。

**实现**
- 主库 `NetworkEditModel::generate_node_connectors(node_id) -> Result<usize,String>`：按入路段（downNodeId=node）全车道 → 出路段（upNodeId=node）全车道生成缺失普通 `<connector>`；候选排序去重、跳过自连与已有、克隆模型试算失败原子、幂等返回新增数；`rd/ramp` 不参与。
- GUI `EditorCommand::GenerateNodeConnectors` + 连接器面板按钮「生成节点缺失连接器」：用选中连接器 nodeId 调主库，生成数>0 才需撤销步；无缺失报错。
- 测试：`network_edit` 103 passed（含批量生成/幂等/节点 999/节点 0 失败原子）；GUI 294 passed。

**验证**
| 检查 | 结果 |
|---|---|
| `cargo test --release --lib network_edit::tests` | 103 passed |
| `cargo test --manifest-path gui/Cargo.toml --release` | 294 passed |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1059/final-gate.txt` |

**否证清单 / 边界**
- 语义为「入全车道→出全车道」批量补缺，不是原版节点四向（左/直/右）专用映射；原版 `NodeController` 按 north/east/south/west 进出口与 `laneNum` 规则生成，需方向字段/专用几何后才能对齐，另记边界。
- 不改协议/仿真/G1；不自动建 `<node>`。

## 批次 254（2026-12-26）—— T-1055 拆分（范围管理）

基线 `12e1d2a`。T-1055 含三项独立大功能（节点连接器生成 / 信号灯头·PhaseState / 画布绘制·框选）；询问用户拆分时
工具报「插件更新换代/卸载，取消了这条仍在等待回答的提问」，未取得选择。按推荐做可逆规划拆分，不写生产代码：
- T-1055 移出活跃表，拆为 **T-1059** 节点连接器生成、**T-1060** 信号灯头/PhaseState、**T-1061** 画布绘制/框选；
  roadmap 同步；后续可继续按 T-1059 → T-1060 → T-1061 推进，或由用户调整顺序。
- 未改代码/协议/G1；`gate --full` 见 `.scratch/t1055-split/final-gate.txt`。

## 批次 253（2026-12-26）—— 性能报告与 GUI 发布回归（T-1054）

基线 `3e0009d`；提交见 `git log --grep T-1054`。

**实现/证据**
- 新增 `benchmarks/alignment/T1054.md`：汇总 T-1044/T-1045/T-1046/T-1051/T-1052 既有性能与实验数字，不重复新口径、不设阈值。
- 本地真实窗口：`python tools/gui_smoke_check.py --exe gui/target/release/liikesim-gui.exe --net runs/highM_decoded.xml --seconds 5 --json` exit 0；`avg_fps=53.3`、`accepted_frames=130`、`sim_time=20.1`、peak 107.02 MB、growth 0.24 MB。
- CI 真实窗口 job 未新增：runner 桌面/GPU 能力未证，沿用本地复验边界；既有 CI（Rust gate --fast、Python 回归、GUI debug/release + 无窗 bench）未改。

**验证**
| 检查 | 结果 |
|---|---|
| GUI 真实窗口冒烟 | exit 0，全部检查通过 |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1054/final-gate.txt` |

**否证清单 / 边界**
- 不把本地窗口结果说成 CI 已覆盖；不把并行吞吐写成 N 倍承诺；未改生产代码/协议/G1。

## 批次 252（2026-12-26）—— 已知差异 #1–#65 处置矩阵（T-1053）

基线 `7a23dfd`；提交见 `git log --grep T-1053`。

**实现**
- 新增 `research/known-differences-disposition-2026-12-26.md`，覆盖 #1–#65 共 65 行处置矩阵：已对齐/已修、有意保留、自定契约、ADR-11 维持、后续研究。
- 结论：本轮不改默认行为；#1/#2/#3 属 ADR-11 维持的 6/8 验收差距；#7 无线差异另按研究/工单；#55/#56/#57/#64 保持默认关；#60 会破 sd=0 不实现。

**验证**
| 检查 | 结果 |
|---|---|
| 矩阵编号核对 | 65 行，1..65 无缺号 |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1053/final-gate.txt` |

**否证清单 / 边界**
- 没有高价值且可在 ADR-11 内安全入默认的代码修复；本票为处置矩阵，不改仿真/协议/G1。
- 若把 #1/#2/#3 入默认改计数，即越过 ADR-11，需用户重新拍板。

## 批次 251（2026-12-25）—— 多场景独立评价（T-1052，缩小范围）

基线 `14c8c39`；提交见 `git log --grep T-1052`。用户拍板：先做多场景独立评价，不重训 DQN；多场景 RL/训练方法复验拆 T-1058。

**实现**
- 新增 `benchmarks/vsl/scenario_eval.py`：从 `scenarios/catalog.json` 选场景，调用现有 `policy_runner.py` 跑 `fixed:108` 与 `feedback:14:17`，输出逐场景 `summary.json` 与聚合 `mean_reward`；不覆盖已有输出。
- 实测 `val-base-d0-i7`（validation，114 窗）：fixed108 `mean_reward=-6.685663736732272`；feedback 14-17 `-12.691692988088317`；单场景证据，不外推多场景结论。

**验证**
| 检查 | 结果 |
|---|---|
| `python benchmarks/vsl/scenario_eval.py --out .scratch/t1052-eval --scenarios val-base-d0-i7 --port 7310` | exit 0；两策略各 1 回合、114 窗 |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1052/final-gate.txt` |

**否证清单 / 边界**
- 仅 1 个 validation 场景、无 DQN 训练；feedback 在该场景低于 fixed108，不得外推“反馈无效”或“多场景 RL 无效”。
- 未改训练程序/协议/内核；`scenario_eval.py` 只是独立评价编排，训练复验仍待 T-1058。

## 批次 250（2026-12-25）—— 当前地图+多场景实验模板（T-1051，缩小范围）

基线 `a24ce16`；提交见 `git log --grep T-1051`。用户拍板：先做当前地图+多场景；任意路网接入后续扩展。

**实现**
- `gui/src/experiment.rs`：`ExperimentConfig` 增 `net_path`（空=highM；仅 demands=[100]）与 `scenario_id`（catalog 场景）；`validate` 检查路径/场景/冲突/100% 限制；`task_count` 场景模式=speeds×repeats；`plan_json` 场景模式写 `scenario`、否则写 demands/seeds/demand_seed + 可选 `net_path`；UI 增场景下拉与当前地图路径输入。
- `benchmarks/vsl/plan_contract.py`：允许可选 `net_path`（非空字符串，与 scenario 互斥），保留于 canonical plan。
- `benchmarks/vsl/sweep.py`：plan 有 `net_path` 时用该文件作 source，仅允许 `demands == [100]`；highM 场景/旧 demands 路径不变。
- 新增 GUI 测试 `scenario_and_current_map_plans`；旧 highM plan 键集/行为不变。

**验证**
| 检查 | 结果 |
|---|---|
| `cargo test --manifest-path gui/Cargo.toml --release experiment` | 24 passed |
| `python -m pytest -q tests/test_plan_contract.py` | 7 passed |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1051/final-gate.txt` |

**否证清单 / 边界**
- 当前地图只允许需求 100%（不猜测 carInput 容量）；任意路网通用缩放/非 highM 场景目录/分析器分组未做，另立 ADR/票。
- 场景与 net_path 互斥；旧 highM 默认计划不变。

## 批次 248（2026-12-25）—— 查看器 NMV 轨迹（T-1057）

基线 `30f533d`；提交见 `git log --grep T-1057`。

**实现**
- `GuiApp.nmv_trails: HashMap<i32, Vec<[f64;2]>>`：每个被接受帧把有限位置追加到对应 id，保留最近 40 点；epoch 变化清空。
- `render::draw_nmv_trails`：按当前帧 agent 的 `nmv_color(type_id)` 画相邻历史点折线；受 `LayerOptions.nmv` 开关控制，在叠加层之后绘制。
- 纯 GUI 历史，不改 `src/sim/view.rs` schema、协议或内核。

**验证**
| 检查 | 结果 |
|---|---|
| `cargo test --manifest-path gui/Cargo.toml --release` | 全绿 |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1057/final-gate.txt` |

**否证清单 / 边界**
- 轨迹不是内核状态，不参与仿真/协议；重载/复位清空；非有限坐标跳过。

## 批次 247（2026-12-25）—— 查看器 RSU 精确坐标（T-1056）

基线 `d5aeeb4`；提交见 `git log --grep T-1056`。ADR-33：`RsuView` 增 `position`、`VIEW_SCHEMA_VERSION` 6→7。

**实现**
- `src/sim/view.rs`：`RsuView.position: Option<[f64;2]>`；`rsu_view` 用 `Network.rsu.x/y`（非有限为 `None`）；schema 升 7。
- `gui/src/render.rs::rsu_anchor_world` 优先精确 `position`，缺失/非有限回退原「路段首条车道中点」近似；`inspect` 拾取经同一函数自动使用精确圆心。
- 测试夹具三处 `RsuView` 构造补 `position: None`；NMV 轨迹拆 T-1057。

**验证**
| 检查 | 结果 |
|---|---|
| `cargo test --release` | 全绿（gate 内） |
| `cargo test --manifest-path gui/Cargo.toml --release` | 全绿 |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1056/final-gate.txt` |

**否证清单 / 边界**
- schema 6→7 为不兼容字段集变更；旧视图消费者按既有约定拒绝。
- `position=None` 仍走旧近似，兼容无坐标/非有限 RSU 夹具；G1/协议/仿真内核未改。

## 批次 246（2026-12-25）—— 查看器 NMV 分色与检查器（T-1050）

基线 `88fe5ec`；提交见 `git log --grep T-1050`。T-1050 原范围含 RSU 精确坐标/NMV 轨迹；本票先交付 GUI 只读部分（无 schema 变更），剩余拆 T-1056。

**实现**
- `render::nmv_color(type_id)`：1=Young 绿、2=Middle 橙、3=Old 蓝、未知灰；`draw_nmv` 的圆点/外圈/朝向线统一按类型着色。
- `inspect`：新增 `Target::Nmv(i32)`、`NmvReport`、`InspectorReport::Nmv`；观察模式在车辆之后、信号/路段之前拾取容差内最近 NMV（按 id 破平）；检查器显示 id/类型/位置/朝向/速度/外部控制。
- 新增 `nmv_colors_distinguish_types_and_fall_back` 测试。

**验证**
| 检查 | 结果 |
|---|---|
| `cargo test --manifest-path gui/Cargo.toml --release` | 293 passed |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1050/final-gate.txt` |

**否证清单 / 边界**
- 未改 `src/sim/view.rs` schema / 未改协议；RSU 精确坐标需 `RsuView` 新字段与 schema 升级，已拆 T-1056；NMV 轨迹未做，拆 T-1056。
- 检查器拾取只影响观察模式；编辑/分析 `roads_only` 仍只拾取路段。

## 批次 245（2026-12-25）—— 编辑器 route/lane 字段补全（T-1049）

基线 `dd6ef14`；提交见 `git log --grep T-1049`。T-1049 原范围含节点连接器生成/信号灯头/画布绘制，范围过大；本票只做可验证的 route/lane 字段补全，剩余拆为 T-1055（避免一票超 1000 行与夹带未验证大功能）。

**实现**
- 主库 `RouteUpdate` 增 `type_id` / `up_node_id` / `down_node_id`（非负校验、写 `typeId`/`upNodeId`/`downNodeId`、同步视图）；`LaneUpdate` 与 `LaneEdit` 增 `direction`（原样文本，缺失按 `"2"`）/`la_function`（原样文本，缺失空串），写 `direction`/`laFunction`、同步视图。
- GUI `RouteRow`/`LaneRow` 增字段与 JSON 键；`open`/`refresh_topology_drafts`/`refresh_lane_drafts`/`apply_drafts_to` 接线；route 表增 typeId/上/下游节点列，lane 表增方向/功能列。
- 新增主库测试 `route_and_lane_extra_fields_update_atomically`；GUI 旧快照夹具 `session_v1.json` 补新键（缺失键会报错的既有 v1 语义保留）。

**验证**
| 检查 | 结果 |
|---|---|
| `cargo test --release --lib network_edit::tests` | 103 passed（含新增字段测试） |
| `cargo test --manifest-path gui/Cargo.toml --release` | 292 passed |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1049/final-gate.txt` |

**否证清单 / 边界**
- `direction` 保持原样文本（原版真实样例含 `"2"` 与测试夹具 `"left"`），不强行整数化。
- 旧会话快照若缺少新键会报错（未做向后兼容默认填充）；本票以夹具更新锁定 v1 契约。
- 节点连接器生成、信号灯头/PhaseState、画布绘制/框选未做，已拆 T-1055；未改协议/仿真/G1。

## 批次 244（2026-12-25）—— GUI 拓扑编辑（T-1048）

基线 `0e9e451`；提交见 `git log --grep T-1048`。

**实现**
- `RoadEditor` 新增 `new_route: RouteCreateForm`、`pending_route_delete`、`node_drag`；`EditorCommand::{AddRoute, RequestRemoveRoute, ConfirmRemoveRoute}`；`EditorSession::{add_route, remove_route, move_node_linked, refresh_topology_drafts}`。
- `gui/src/road_editor/ui.rs`：路段表加行内「删除」；新增「新增路段（拓扑）」折叠表单（编号/名称/描述/通行能力/等级/typeId/上下节点/车道数/车道宽度/速度/几何）；默认阻断失败弹「删除路段确认」级联确认窗；节点区加「地图拖拽节点（联动路段端点与 length）」开关。
- `gui/src/app.rs`：节点拖拽与几何/车辆路径标记互斥；拾取用 `pick_node`（草稿坐标），拖拽按世界坐标增量调用 `move_node_linked`，整次拖拽 `begin_node_drag`/`end_node_drag` 合并一步撤销；叠加层 `draw_node_overlay`。
- 新增 6 项 GUI 测试：新增路段+撤销/重做、引用删除确认+级联+撤销（含 carRoutes/carInputs 草稿同步）、节点拖拽一步撤销、节点拾取、新增路段表单解析失败不落盘、highm 新增路段保存重载闭环。
- 期末四轴评审 Critical：级联删除后 `car_routes/car_inputs/nmv/transects/capture_points` 草稿未同步，保存被 `ensure_table_drafts_applied` 阻断。修复：宏生成 `refresh_table_drafts_from_model`，拓扑刷新时重建全部表族草稿；补多表级联断言。另修：节点拖拽首帧按指针偏移跳变（改用按下点世界坐标）、非引用错误误弹级联确认窗、`TO-TICKETS` 空行、`node_edit` 反向改写、重复 reset/注释同步。

**验证**
| 检查 | 结果 |
|---|---|
| `cargo test --manifest-path gui/Cargo.toml --release` | 见 `.scratch/t1048-gui-test.txt` |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1048/final-gate.txt` |

**否证清单 / 边界**
- 节点拖拽只在画布触发；表格改 x/y 仍只改元数据（与主库 `update_node_coords` 语义一致）；`z` 不跟随。
- 级联确认窗只在默认阻断失败后出现；确认走 `Cascade`，硬引用（RSU/queueCounter/expectedSpeed/zebraCrossing）仍会失败并留错误。
- 未改协议/仿真/主库解析；G1 不变；GUI 独立 crate，不新增依赖。

## 批次 243（2026-12-25）—— 主库拓扑编辑（T-1047）

基线 `07a091a`；提交见 `git log --grep T-1047`。用户已拍板 `research/gui-topology-decision.md` §7 五项推荐：
默认阻断 + 显式级联；`type/typeId=1`、车道方向 2、`width` 按车道重算；节点拖拽 z 不跟随、节点必须存在、仅画布触发；`rd/ramp` 只读保留不重建；`trunkLine` 不自动改只提示。

**实现**
- `NetworkEditModel::add_route(RouteCreateInput)`：校验编号/车道/宽度/几何/文本；创建 `<route>` 与 `1..=lane_num` 条 `<lane>`；`width` 恒为车道宽度和；`type=1`、`typeId` 取输入；不建连接器/节点；成功返回 `RouteChangeReport`，`trunkLine` 仅 warning。
- `remove_route(road_no, DeletePolicy)`：`BlockOnDependents` 默认拒绝任何引用；`Cascade` 级联删普通/rd/ramp 连接器、carRoute 父+static、carInput、NMV、transect、capturePoint，并删路段与车道；RSU/queueCounter/expectedSpeed/zebraCrossing 在两种策略下都阻断；失败原子；`trunkLine` 仅 warning。
- `move_node_linked(num, dx, dy)`：节点必须存在且坐标有限；同 `upNodeId` 路段首点、同 `downNodeId` 路段末点平移，重算 `length`，`z` 不变；退化/缺失节点/非有限位移拒绝且原子。
- 说明：`signalTiming`/`pedInput` 实际 XML 只有 `nodeId`、无 `roadNo` 直接引用（删除路段不删节点），故不阻断；`rd/ramp` 的级联删除属于 `remove_route` 清理，不代表重建（重建仍不做）。
- 新增测试 8 项：`add_route` 宽度/车道/类型、原子校验、highm 保存 `load_network`；删除阻断/级联、硬引用阻断、无引用删除、highm 级联保存；节点联动与退化原子。
- 期末四轴评审：通过（无 Critical）；Recommended 已修：级联删除后按受影响节点重排普通/rd/ramp 连接器 `linkIndex`；`lane_num` 上限 1024；`move_node_linked` 拒绝 `num<=0`；补齐静态子项级联/`lane.nodeId`/route2 length 断言；`RouteCreateInput::Default`；模块/节点注释与文档同步。

**验证**
| 检查 | 结果 |
|---|---|
| `cargo test --release --lib network_edit::tests::add_route` | 3 passed |
| `cargo test --release --lib network_edit::tests::remove_route` | 4 passed |
| `cargo test --release --lib network_edit::tests::move_node_linked` | 1 passed |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1047/final-gate.txt` |

**否证清单 / 边界**
- 新增路段不强制 `up/downNodeId` 存在于 `<nodes>`（原版 0/任意），节点拖拽则强制节点存在；两者语义分开。
- 级联不删 `signalTiming`/`pedInput`（无 roadNo 直接引用）；若未来表新增 roadNo 引用须补硬引用校验。
- 未改 `src/network.rs`/`src/sim.rs`；默认 G1 不受影响。

## 批次 242（2026-12-25）—— 训练侧低开销路径 spike（T-1046）

基线 `80afcef`；提交见 `git log --grep T-1046`。

**动机与改动**
- 新增 `benchmarks/alignment/client_probe.py`：用与训练程序 baseline 相同的请求形状（36,000 次 `simulationStep` + 每 1 s 一次 time/BSM/traffic）测最小 Python 协议地板；新增 `tests/test_client_probe.py`（3 项）。
- 报告 `benchmarks/alignment/T1046.md`：协议地板 12.297 s（292.76 ep/h）；训练回合 33.1 s 中约 20.8 s 是训练程序 collector/reward/numpy/对象构造；cProfile 显示 `_sample_communication` 30.7 s、`rsu_collector.poll` 29.7 s、`get_rsu_received_bsms` 18.1 s、`ReceivedBsmRecord` 构造 13.4 s（903,627 条 BSM；profiler 会放大绝对时间）。
- 决定：T-1046 **不实现** native/batch 生产路径、不新增依赖/协议命令；继续用并行 runner。若后续允许改训练程序，优先优化 Python BSM 解析（A）> 批量协议（B）> 原生环境（C）；任何实现先单独立项并对拍 `episodes.csv`/`windows.jsonl`。

**验证**
| 检查 | 结果 |
|---|---|
| `python -m pytest -q tests/test_client_probe.py` | 3 passed |
| `python benchmarks/alignment/client_probe.py --out .scratch/t1046-client-probe ...` | exit 0；12.297 s；903,627 BSM；36,000 步 |
| `python -m cProfile ... main.py --mode baseline ...` | exit 0；报告见 `.scratch/t1046-profile/` |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/t1046-profile/final-gate.txt` |

**否证清单 / 边界**
- 协议地板探针不做 collector/reward/numpy，不代表训练程序可直接替换；cProfile 绝对时间受 profiler 放大，仅用于排序。
- 结论是“暂不实现”，不是“native 不可行”；纯仿真约 2 s 是上限参考，但重写 observation/reward/训练接入的成本与 DQN 有效性未证明。
- 未改训练程序/协议/依赖/`LS_*`；训练程序仍零改动接入 socket。

## 批次 241（2026-12-25）—— 服务端热路径剖析与优化（T-1044）

基线 `7e77a23`；提交见 `git log --grep T-1044`。

**预检（project-kickoff 全自动档）**
- 知识库 persona 已读；相关经验精读 3 条（均摘要+正文要点）：〈突变实验的还原必须由机械判据确认〉、〈并行 worktree 不要共用 target 目录〉、〈突变测试报全绿时先怀疑测量装置〉。
- `git rev-parse HEAD` = `7e77a23`；`src/sim.rs` 基线 SHA256 `E131AB32…B7990`（本轮允许变）；worktree 可用；pytest 9.1.1 / cargo 可用；本地 pre-commit hook 存在（软门禁），CI 为远端正门禁；无 requirements/lock 漏洞扫描（既有降级项，本轮无新依赖）。
- 技术债候选区空；无现成可复用性能方案；不新增依赖/`LS_*`。交付形态：源码跑通（4.5 冒烟）。

**动机与改动**
- 剖析：`LIIKESIM_PROFILE=1 traj_diag ... 3600`；热点为 `uv.speed_loop` / `uv.lane_change_decisions` / `uv.veh_stats_loop` / 前车查询。
- `LaneIndex` 快照 `speed`/`maxDecel`/`length`；`leader_in_lane_with_len`、`follower_in_lane_with_len` 免 `rank(me)` 二分与回查车辆表；普通车前车/后车/连接器/前视查询用快照，冻结车 `speed` 在速度循环中途改写，查询经 `speed_at` 回读实时值。
- 新增测试 `leader_and_follower_with_known_length_match_rank_based_lookup`、`frozen_injected_speed_is_visible_to_later_follower_in_same_step`；报告 `benchmarks/alignment/T1044.md`。
- `LcTarget.safe` 复用安全判定，`lc_safety_gate` 不再重复搜索；`veh_stats` 改 HashMap（`protocol_veh_stats_iter` 显式按 id 排序）；`emit_bsms` 拷贝 RSU 字段代替 clone；新增 `prof` 槽位。

**验证**
| 检查 | 结果 |
|---|---|
| `cargo test --release` | 全绿（新增测试通过；既有 wireless 测试 `unused_mut` 警告非本轮） |
| `python tools/gate.py --full --only g1` | PASS：`447232A8…920EAB` / 89,437,420 B |
| `traj_diag` A/B（5 对交替，无 profile） | 基线中位 2339.0 ms → 1994.2 ms（1.173×）；报告见 `T1044.md` |
| 单回合（T-1043 基线 vs 本次） | 步合计 7.993→6.882 s；p50 0.2202→0.1724 ms；mean_reward 逐位一致 |
| `python tools/gate.py --full` | 14/14 PASS；证据 `.scratch/t1044-profile/final-gate.txt` |

**期末四轴评审（全自动档）**
- 1 个 Critical（三轴同根因）：`LaneIndex.speeds` 快照在速度循环中被冻结车 `chain.rs` 写速路径过期，后车会读到旧速度。修复：`LaneIndex.frozen` 快照 + `speed_at` 对冻结车回读 `vehicles` 实时速度；新增回归测试 `frozen_injected_speed_is_visible_to_later_follower_in_same_step`。
- Recommended 已修：报告测点/改动陈述校正（`T1044.md`）；`follower_in_lane` 旧名注释；`lc_safety_gate` 注释自相矛盾；`protocol_veh_stats_iter` 显式按 id 排序；`prof` 槽位数组编译期长度断言；报告补被测二进制 SHA256。

**否证清单 / 边界**
- 普通车用索引快照；冻结车在速度循环中途写 `speed`，查询经 `speed_at` 回读实时值。若未来其他分支也在 LC/速度链阶段改 `speed`/`maxDecel`/`length`，必须同样回读或同步快照。
- `traj_diag` 墙钟受频率/负载影响；A/B 用交替对消，单回合前后非严格配对。
- 未改协议/算法/依赖/`LS_*`；默认 G1 逐字节不变。

## 批次 240（2026-12-25）—— 并行 episode 训练 runner 与吞吐验收（T-1045）

基线 `d863c56`；提交见 `git log --grep T-1045`。

**动机与改动**
- 新增 `benchmarks/alignment/parallel_episodes.py`：复用 `episode_runner.run_parallel`，CLI 支持 `--episodes/--parallel/--mode baseline|fixed|train`、端口区间校验、每回合结果 CSV 聚合、`summary.json`、失败清理与 `ports_free_after` 复核；默认要求每回合确定，`--allow-nondeterministic` 仅用于诊断。
- 新增 `benchmarks/alignment/THROUGHPUT.md`：N=1/2/4/8 的吞吐/墙钟/内存/确定性实测与超时失败清理验收；结论与边界见报告（数字唯一权威处）。
- 新增 `tests/test_parallel_episodes.py`（7 项）：参数校验、聚合 CSV、报告章节、成功/非确定/校验失败退出码、并行兄弟失败隔离。

**验证**
| 检查 | 结果 |
|---|---|
| `python -m pytest -q tests/test_parallel_episodes.py` | 7 passed |
| `python benchmarks/alignment/parallel_episodes.py --out .scratch/alignment-throughput-20261225/n{1,2,4,8} ...` | 四次 exit 0；全部完成/确定/端口释放 |
| 超时清理：`--timeout 1` | exit 1；失败记录保留、端口 7470 释放、无残留 |
| `python scripts/doc_sync.py --check` | exit 0 |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/alignment-roadmap-2026-12-25/final-gate-t1045.txt` |

**否证清单 / 边界**
- N=8 实测 3.98× 非线性；与 T-1043 同机基线（4.48×）存在运行波动，不能把 N 倍当承诺。
- 默认验收负载是 `baseline`（无学习），不是 DQN 训练收益；`--mode train` 可运行但训练方法评价归 T-1052。
- 失败清理覆盖“超时杀进程树 + 端口释放 + 失败结果保留”；不包含恶意进程/端口被外部占用等环境级恢复。
- 不把吞吐阈值写进阻断门禁；原始 episode 目录在 `.scratch/`，不入库。

## 批次 239（2026-12-25）—— 对齐基线：单步/单回合/N 路并行/内存/GUI（T-1043）

基线 `2cbda9c`；提交见 `git log --grep T-1043`。

**动机与改动**
- 按 ADR-32 的固定基准口径，新增 `benchmarks/alignment/episode_runner.py`（独立端口/输出/result-dir 的回合执行、进程树内存采样、并行聚合与确定性签名）与 `benchmark.py`（单步/单回合/N=1/2/4/8 并行/GUI 冒烟+无窗 bench 的固定入口）；结果写入 `benchmarks/alignment/BASELINE.md`（数字唯一权威处）。
- 能力矩阵按当前代码/文档复核，结论见 `BASELINE.md` 末节；只新增基准脚本/测试，未改仿真/协议/生产代码/既有测试/依赖。
- 修复点：训练程序输出目录必须绝对路径（否则相对路径会落到训练程序 CWD）；venv `python.exe` 是启动器，内存必须采样进程树，不能只采启动器。

**验证**
| 检查 | 结果 |
|---|---|
| `python -m pytest -q tests/test_alignment_benchmark.py` | 9 passed |
| `python benchmarks/alignment/benchmark.py --out .scratch/alignment-baseline-20261225b --parallel 1,2,4,8 ...` | exit 0；四个 N 均 `ok`/确定；GUI ok |
| `python scripts/doc_sync.py --check` | exit 0 |
| `python scripts/doc_standards_check.py --check` | exit 0（既有 `reference/adr.md` 体量提示） |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/alignment-roadmap-2026-12-25/final-gate-t1043.txt` |

**否证清单 / 边界**
- 基线只测默认 `baseline`、highM 3600 s、单机；N=8 并行吞吐不是线性扩展（实测见报告），不能把 N 倍当承诺；T-1044/T-1045 以同一报告对照。
- 单步是 `simulation_steps.csv` 的含 socket 往返口径，不是纯服务端 `step()` 内核耗时；与 2026-12-17 配对基准同口径。
- GUI 帧率是真实窗口冒烟（5 s/10x）与无窗 egui 布局 bench 的组合，不含 GPU 上屏单独拆分；不设阻断阈值。
- 原始运行目录在 `.scratch/`（不入库）；报告保留命令、提交、二进制 SHA256 与配置，便于复跑。

## 批次 238（2026-12-25）—— 对齐原版能力与训练吞吐路线图 + ADR-32 + 工单拆分（T-1042）

基线 `52c53f6`；提交见 `git log --grep T-1042`。

**动机与改动**
- 用户拍板：ADR-11 维持 6/8 终态；保持 `Cargo.*` 零 diff；优先仿真/编辑器/实验核心，外部 HTTP/SUMO/激活/专有信号控制机等按价值取舍；"极大提升" = 训练吞吐/并行 episode，并建立单步/单回合/N 路并行/内存/GUI 帧率固定基准。
- 新增 `research/alignment-roadmap-2026-12-25.md`：能力矩阵（已实现/部分/未做/不实现）、关键差距、固定基准定义与当前基线、分阶段路径与风险边界。
- 新增 ADR-32（`reference/adr.md` + `PROJECT_REFERENCE.md` §6 索引）；`TO-TICKETS.md` 录入 T-1043–T-1054（性能/吞吐 → GUI 拓扑/编辑 → 实验/训练 → 行为对齐 → 工程/发布），本批 T-1042 归档。

**验证**
| 检查 | 结果 |
|---|---|
| `python scripts/doc_sync.py --check` | exit 0 |
| `python scripts/doc_standards_check.py --check` | exit 0 |
| `python scripts/pool_cleanup_check.py --check --candidate-section "## 技术债候选区"` | exit 0 |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/alignment-roadmap-2026-12-25/final-gate.txt` |

**否证清单 / 边界**
- 本批只落规划/决策/工单，不改代码/测试/依赖/验收数字；ADR-11 维持 6/8，不把精度攻关混入本轮。
- 能力矩阵按当前源码与既有研究记录汇总；未拍板的拓扑开放问题（`gui-topology-decision.md` §7）留给 T-1047/T-1048 认领前确认。
- 背景图片/XLS 等受 `Cargo.*` 零 diff 政策限制，本轮不立项；若政策改变须先补 ADR。

## 批次 237（2026-12-25）—— GUI 文档口径修正（T-1041）

基线 `0d1dc68`；提交见 `git log --grep T-1041`。

**动机与改动**
- 用户指出 `PROJECT_REFERENCE.md` §2.0.2 第 3/4 行仍写「GUI 菜单未实现 / 路网编辑器尚未实现 / 当前交付形态是无 GUI 的 socket 服务」，与 ADR-12 及当前 `gui/` 实现不一致。
- 修正当前事实口径：`PROJECT_REFERENCE.md` §1（交付形态 = socket 服务 + 独立 GUI）、§2.0.2 第 3/4 行及说明（加密/解密对话框、路网编辑器/保存 XML、车辆输入十属性可编辑且 `<vehicleProperties>` 原样保留；独立车型模板/全局参数配置按产品裁决不实现）、§4 #64（应急车道 GUI 内存通道已实现，XML 不落盘与原版同构）。
- 同步 `reference/known-differences.md` #64 与 `reference/known-differences-1-20.md` #8（信号灯色 GUI 渲染已实现）；ADR-12 决策记录保留当时语境，不改历史正文。

**验证**
| 检查 | 结果 |
|---|---|
| `python scripts/doc_sync.py --check` | exit 0 |
| `python scripts/doc_standards_check.py --check` | exit 0 |
| `python scripts/pool_cleanup_check.py --check --candidate-section "## 技术债候选区"` | exit 0 |
| `python tools/gate.py --full` | 收尾执行，证据 `.scratch/gui-doc-consistency-20261225/final-gate.txt` |

**否证清单 / 边界**
- 仅改文档事实口径，不改代码/测试/门禁/验收数字；ADR-12 历史决策记录不改写，仅更新现行事实文档。
- 不扩大范围：未处理 `research/experiment-readiness-2026-12-24.md` 等带「立项时快照」声明的历史研究记录。

## 批次 236（2026-12-25）—— TD-303 消费：AGENTS.md §4/§6 历史外迁（T-1040）

基线 `f8c6049`；提交见 `git log --grep T-1040`。

**动机与改动**
- 用户以 `TECH_DEBT.md` TD-303 折回消费：`AGENTS.md` §4/§6 仍夹带实现史/事故展开（T-004、批次/日期标注、实测数字与事故经过）。
- 新建 `devlog/2026-12-agents-history.md`（145 行 / 24,214 B）：迁移前 §4/§6 原文快照（逐字搬移、编号不变）；`AGENTS.md` §4 仍 8 条出口门、§6 环境事实/坑表保留，历史叙事改为归档指针；`devlog/INDEX.md` 加索引行。
- 登记新卷：`scripts/doc_sync.py::DOCS`；`TO-TICKETS.md` 归档 T-1040；`TECH_DEBT.md` TD-303 移出候选区并记处置（候选区空态）。

**验证**
| 检查 | 结果 |
|---|---|
| `python .scratch/td303-20261225/verify_t1040.py` | exit 0：迁移前 §4/§6 原文在归档卷逐字命中；现行 §4/§6 无历史标记残留（48/48 checks） |
| `python scripts/doc_sync.py --check` | exit 0（G1c AGENTS token=0；LS 42/42/42；测试地板 797/7/804；注释卫生基线 18 无增量） |
| `python scripts/doc_standards_check.py --check` | exit 0（`[doc-standards] OK`） |
| `python scripts/pool_cleanup_check.py --check --candidate-section "## 技术债候选区"` | exit 0（legacy；候选区 0 行；活跃表无滞留） |
| `python tools/gate.py --full` | 证据 `.scratch/td303-20261225/final-gate.txt`（收尾执行） |
| `src/sim.rs` / G1 / `Cargo.*` | SHA256 `E131AB32…CEB7990` / 70,618 B 未变；G1、`Cargo.*` 零改动 |

**否证清单 / 边界**
- 历史边界：只迁 §4/§6 的实现史/事故展开；§1/§2/§3 等其余历史不在本票范围（不扩大范围）。
- 规则保留：§4 八条出口门、阈值（≤18 / ≤1000 / 1.5× 提示）、`bands`/`api_surface`/`--fast`/`--full` 契约与 §6 全部操作规矩保留；归档指针为 `devlog/2026-12-agents-history.md`。
- 归档卷为迁移前原文快照，不是现行规则的替代来源（卷首已注明「当前执行规矩只以 `AGENTS.md` §4/§6 为准」）。
- 未改任何 Rust 源码/测试/依赖；未新增门禁阈值；`.scratch` 证据为本机工作区（不入库）。

## 批次 235（2026-12-25）——开发文档入 Git（T-1039）

基线 `a818d6c`；提交见 `git log --grep T-1039`。

**动机与改动**
- 用户决定取消开发文档的本地私有策略：`AGENTS.md` / `DEV_LOG.md` / `TO-TICKETS.md` / `TECH_DEBT.md` / `devlog/` 全部纳入仓库（自本批提交起有 Git 历史；此前历史不再追补）。
- `.gitignore` 删除这 5 项忽略（`.scratch/`、`runs/` 等仍忽略）；`README.md` 文档导航补入并删除「仅本机维护」说明；`DOCUMENTATION_STANDARDS.md`、`TECH_DEBT.md`、`TO-TICKETS.md`、`CODE_WIKI.md`、`wiki/tools.md` 的「私有/不入库/Git 无历史」表述改为入库事实；归档/滚动仍先逐字迁 `devlog/`。
- CI 与门禁：`.github/workflows/ci.yml` 去掉 `--skip-private-docs`（保留 `--skip-runs-refs`，`runs/` 仍忽略）；`scripts/doc_sync.py` / `tools/gate.py` 的 `--skip-private-docs` 仅兼容保留并更新说明；`scripts/pool_cleanup_check.py`、`scripts/doc_standards_check.py` 提示语与 `tests/test_doc_sync.py` skip 文案更新。

**验证**
- `python scripts/doc_sync.py --check --skip-runs-refs` exit 0（DOCS 含新入库文档与 56 卷 devlog；G1b/覆盖守卫/注释卫生/副本一致通过）；`doc_standards_check --check` OK；`pool_cleanup_check --check` OK；`python -m pytest -q tests` 全绿；`python tools/gate.py --fast --skip-runs-refs` exit 0（见提交前输出）。
- 入库清点：新增 `AGENTS.md`、`DEV_LOG.md`、`TO-TICKETS.md`、`TECH_DEBT.md` 与 `devlog/` 全部归档卷；`.scratch/`、`.worktrees/`、`runs/` 等仍被忽略。

## 批次 234（2026-12-25）——README 重写（T-1038）

基线 `016eede`；commit `a818d6c`（仅 `README.md`，143 行 → 92 行 / 5,327 B，CRLF 保留）。

**动机与改动**
- 用户反馈原 README「太杂乱」⇒ 重写为面向使用者的简洁入口：一句话定位与外部资产声明、背景（机理优先、完整功能、确定性）、内容（仿真服务/GUI/工具/文档）、当前状态（68 条命令、6/8、G1 指纹、配对基准）、快速开始（构建/服务/GUI/验证）、范围边界、技术栈、目录与文档导航。
- 移除逐项实现细节（GUI 交互细节、命令参数清单、打包产物细节、门禁段数等），保留必要入口与权威指针；当时另注明开发文档仅本机维护（批次 235 已改为入库并改写 README）。
- 保留 G1 缩写 token `447232A8…AB920EAB` 与字节数（G1b 通过）；路径引用均存在。

**验证**
- `python scripts/doc_sync.py --check` exit 0（G1b README 身份键 `447232A8`）；`doc_standards_check --check` OK（README 已登记）；`pool_cleanup_check --check` OK。
- 未改代码/测试/门禁；未跑 `gate --full`（仅文档改动；上一批 HEAD `016eede` 已 14/14 PASS）。证据 `.scratch/docs-followup-20261225/evidence/T-1038.md`。

## 批次 233（2026-12-25）——全仓注释清理 + 注释卫生门禁 + 文档治理（T-1033A–H / T-1034–T-1037）

基线 `1201926`（`src/sim.rs` `ABAAE5D9…D8EA0`）；12 票、10 个 commit + 复核修正 `016eede`（终局 HEAD）：T-1033A `e854219`、T-1033B `7d062ae`、T-1033C `f17004e`、T-1033D `b5ee0fa`、T-1033E `39be0b4`、T-1033F `5e8ff51`、T-1033G `3aec8af`、T-1033H `80ee0c7`、T-1035 `1f6fbcc`、T-1034/T-1036/T-1037 并票 `5a3fb0f`。

**动机与改动**
- T-1033A–H（全仓注释清理，74 个 `src` 文件、+1,469/-1,469 注释行）：去注释里的 `T-…`/`TD-…`/`批次 N`/日期标签、纯 provenance 括号/搬移流水与旧测试统计；保留源码依据（`*.java:N`/反编译/`probe-*.md`/`§` 坐标）、`LS_*`、标定、不变量、可失败性/Falsify、可见性边界与 G1 证据。全仓历史 token 1,362→18（残留 3 文件 18 个语义/证据引用）。
- T-1034（TD-302）：`doc_sync` 新增注释卫生段（Rust 词法只取注释；`T-/TD-/批次/日期` 标记按 `scripts/comment_history_baseline.json` 基线只拦新增/增加；反引号路径与 `§` 坐标豁免；`--print-comment-baseline` 打印计数）；接入既有 `pre-commit`/`gate` 的 `doc_sync` 段（未改 gate 段清单/阈值）；更新 `DOCUMENTATION_STANDARDS.md` §2.6/§四与 `AGENTS.md` §4。
- T-1035（TD-304）：`PROJECT_REFERENCE.md` §2.2/§2.3/§3/§5 历史（原 116–384、413–457、501–551、556–576、677–686、688–757 行）逐字迁入新卷 `devlog/2026-12-project-reference-history.md`（500 行 / 47,750 B）；现行区 81,033→37,896 B，保留当前验收/基线 + 旧基线坐标登记/标定/§4 编号/§6 ADR/§7；`AGENTS.md` §1 与 `devlog/INDEX.md` 同步。
- T-1036（TD-305）：`wiki/test-list.md` 摘要化（按源文件计数表 + 排序 `path\tname` 清单指纹 + 总数），逐测试名改为 `doc_sync --inventory` 按需输出；62,314→3,428 B；文件数 1,101 不变；`CODE_WIKI.md` §9 / `DOCUMENTATION_STANDARDS.md` §2.3 同步。
- T-1037（TD-306）：`DOCS` 52→80（补登 27 卷 devlog + 新归档卷；现存 56 卷全登记）；新增 `check_docs_coverage` 守卫（CI 无 `devlog/` 跳过）+ 测试；`DOCUMENTATION_STANDARDS.md` §四同步。

**实测证据**

| 检查 | 结果 |
|---|---|
| 全门禁 `python tools/gate.py --full`（HEAD `016eede`） | **14/14 PASS**（`final-gate.txt`）：tests 1101（lib 1093 + main 7 + traj_diag 1）、warnings 0、python exit 0、proto_smoke 211/211、corpora 7/7、bands 7 项进带、switches 42、deps 空、churn 人写 92≤1000（复核修正提交）、api_surface exit 0 |
| `cargo test --release` / `cargo build --release` | 1,101 passed / 0 failed；`^warning:` 0 |
| G1 / 依赖 | G1 `447232A8…920EAB` / **89,437,420 B** 不变（gate g1 逐字节）；`Cargo.toml`/`Cargo.lock` 零 diff；`src/sim.rs` `ABAAE5D9…`→`E131AB32…`（只改注释，行数/EOL/代码 token 经 verifier 逐文件不变） |
| 注释清理核验 | `t1033_verify.py` 全部 `src` 81 个 `ok`、0 FAIL；历史 token 1,362→18；每票 churn 见 `TO-TICKETS.md`（≤452） |
| Python 回归 | `python -m pytest -q tests` → **131 passed / 118 subtests**；`test_doc_sync.py` 10 passed / 3 subtests |
| 文档门禁 | `doc_sync --check`、`doc_standards_check --check`、`pool_cleanup_check --check` 全 exit 0；注释卫生基线 3 文件 / 18 标记（超基线 0） |
| 迁移核验 | 归档卷逐字命中（缺失 0 行）；`PROJECT_REFERENCE.md` 402 行 / 37,896 B；`devlog/2026-12-project-reference-history.md` 500 行 / 47,750 B；`wiki/test-list.md` 82 行 / 3,428 B；`DOCS` 80 项 |
| 证据目录 | `.scratch/docs-followup-20261225/evidence/`（T-1033/T-1034/T-1035/T-1036/T-1037.md、final-gate.txt、closeout-233.md） |

**否证清单 / 边界**
- 不能按 `T-`/`TD-`/日期全局词表批量删注释：其中混有源码依据/标定/可失败性/证据坐标 ⇒ 只清 provenance 叙述，残留 18 个语义/证据引用保留并登记基线；注释卫生门禁因此用基线 ratchet 而非全局禁词。
- 独立四轴复核（`review-233`）**0 阻断**；已修 `016eede`：反引号豁免过宽（只豁免路径/模板形态，裸 `T-999` 计数；清 people_api 6 处反引号 `T-601c`）、`T-\d+` 位数补齐、坏基线 JSON 回报问题、真实跨文件移动测试、5 处 §2.2 悬空指针改指归档卷。残余：src 注释仍有少量「票面/本票」等散文化过程用语（非 token，未用全局词表）；`t1033_verify.py` 锚 HEAD 仅作过程辅助（复核独立复算 74 文件代码 token/行数/CRLF 零差异）。
- 原 verifier 用等长空格遮蔽比对注释导致「缩短注释行=代码变化」误报，子智能体一度用行尾空格 padding 凑长 ⇒ 改为注释外代码 token 流比对并清除 padding（28 文件）。
- `T-1034/T-1036/T-1037` 同改 `scripts/doc_sync.py` 与 `tests/test_doc_sync.py`，按并票合并为一 commit `5a3fb0f`（已在归档/证据声明），单票文件范围仍可 trace。
- 未知/未做：TD-303（AGENTS §4/§6 剩余历史）不在本批五项内，留在候选区；私有文档（AGENTS/DEV_LOG/TO-TICKETS/TECH_DEBT/devlog）不入 Git；`devlog/` 归档卷仅在本地（CI 由 `--skip-private-docs` 跳过）。
- 预测偏差：未设票面数字预估（本批以 audit 范围与逐票 diff 为准）；最终并票 commit 人写 466 行 ≤1000。

## 批次 232（2026-12-25）——文档/注释/测试精简试点 + hanhua WIP 修复

基线 `3842908`；五票 commit：T-1032 `31c15e4`、T-1028 `e7c7937`、T-1031 `5415269`、T-1029 `620e116`、T-1030 `9a4d905`；复核补丁 `e28c3e6`（docstring 私有历史表述）、`1201926`（4 处模块归属措辞，终局 HEAD）。另同时修复 hanhua 未提交 WIP（修复仍在工作区、未提交）。

**动机与改动**
- T-1032：DEV_LOG/TO-TICKETS/TECH_DEBT/AGENTS 的 13 个迁出块逐字归档到 `devlog/2026-12-private-history.md`/`2026-12-private-history-2.md`，原地压缩为指针/折叠索引；本轮收尾再把批次 231 与预检滚动入卷。
- T-1028：修正 AGENTS / DOCUMENTATION_STANDARDS / PROJECT_REFERENCE 的权威循环、重复表与陈旧事实；立普通批 100–300 字记录、注释写依据/风险/约束、测试优先行为/护栏不绑定措辞等未来约定；`pool_cleanup_check` 提示改为先迁 devlog。未改门禁阈值/load-bearing 锚点。
- T-1031：`doc_sync` 的 `test_list` 去逐测试行号，保留文件名/测试名/计数；`tests/test_doc_sync.py` 补改名/增删测试的漂移检测。
- T-1029：`src/lib.rs` 新增 `#[cfg(test)] mod src_scan` 词法掩码；5 类源码扫描 + server 正向扫描改只扫代码/字面量（原始架构断言全保留，零删测）；新增 4 条测试与变异证据。
- T-1030：10 源文件注释第一刀：7 处过时/误导 + 34 行分隔标题/5 处模块头纯 provenance 清理；保留源码依据、标定、`LS_*`、安全/兼容性不变量、可失败性说明。
- hanhua WIP 复核修复（H-01/H-02，跨仓）：消除 `doc_sync --check` 标记硬阻断，ADR-013 说明 summary+按需明细覆盖契约；恢复 glossary 实参、懒加载真实调用、`sys`/`skip_result` 守卫；全量 pytest 9761 passed / 48 skipped / 97.02%，修复未提交（证据见 `.scratch/docs-simplify-20261225/evidence/H-0*.md`）。
- 四轴复核（0 阻断）：未发现代码/门禁弱化；只发现证据数字与 4 处模块归属措辞需修——已补 `e28c3e6`、`1201926`，订正 T-1029 证据；最终 `gate --full` 于 `1201926` 重跑通过。

**实测证据**

| 检查 | 结果 |
|---|---|
| 全门禁 | `python tools/gate.py --full`（终局 `1201926`）→ **14/14 PASS**；tests **1101 passed**（lib 1093 + main 7 + traj 1）、warnings 0、proto_smoke 211/211、corpora 7/7、python exit 0 |
| Python 回归 | `python -m pytest -q tests` → **126 passed / 118 subtests** |
| G1 / 依赖 | `447232A8…920EAB` / 89,437,420 B 不变；`src/sim.rs` `8C045F66…` → `ABAAE5D9…`（仅注释文字；G1 逐字节不变）；`Cargo.toml`/`Cargo.lock`/`gui/Cargo.lock` 零 diff；`api_surface` PASS |
| 文档门禁 | `doc_sync --check`、`doc_standards_check --check`、`pool_cleanup_check --check`（候选区）均 exit 0；history 13 块逐字核验 + 收尾批次 231 块 8,081 B 逐字命中通过 |

**否证清单 / 边界**
- 0 个测试断言注释正文（16 个源码扫描中 5 类误把注释/字面量计入）⇒ 不批量删测试，改掩码；变异证明注释中的 `.or_else(`/`.unwrap()`/表名不再造成假红/假绿，真实违规仍捕获。
- 私有文档不在 Git，`git log` 查不到历史 ⇒ 迁 devlog 逐字留档（非回溯改写）；源文件本身不在忽略名单，`git log` 仍可用。
- 未做全仓 76 文件注释清理、PROJECT_REFERENCE 历史外移、test-list 摘要化、注释卫生阻断 ratchet；未把私有文档入库。已记 `TECH_DEBT.md` 候选。

## 归档与历史指针

> 2026-12-21 至 2026-12-25 批次 229 的预检召回记要、旧 `## 索引` 表与历史滚动横幅、`## 维护` 各节（2026-12-24 架构审查 / 文档体量整理 / 2026-12-22 期末架构审查 / 2026-12-21 CI 逻辑修复与复核 / 全库检查与大清扫 / 2026-12-19 取消不做 GUI 定位）、以及〈附录：`LS_*` 开关登记历史〉已**逐字迁入** `devlog/2026-12-private-history.md`（原节逐字搬移、编号不变）；批次 231 与其预检召回于批次 232 收尾逐字滚动追加至同卷。
> 现行区只保留文件头、最新批 232 与其预检记要；历史检索入口 = `devlog/INDEX.md` 与归档卷。
