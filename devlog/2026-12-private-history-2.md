# 私有开发历史归档（二）—— TECH_DEBT / AGENTS（2026-12-25 T-1032 迁入）

> 2026-12-25 T-1032 将 `TECH_DEBT.md` 与 `AGENTS.md` 中迁出的历史正文逐字迁入本卷；原文未改、编号不变。本卷为 `devlog/2026-12-private-history.md` 的第二卷（单文件 100 KB 硬顶拆分，第一卷承载 DEV_LOG / TO-TICKETS 迁出段）。

## 来源：TECH_DEBT.md

> 迁入范围：`## 复核关闭` 完整关闭表（表头 + 60 行数据行）、`## 技术债处置记录` 既有两节、文末 M3 / 架构审查历史统计注释。原文逐字未改、编号不变。

| 编号 | 条目 | 关闭理由（可 `git grep` 复核的事实） | 日期 |
|---|---|---|---|
| TD-293 | Java `MacLayer.onReceive` 的 `case CTS:` 无 `break`，会 fallthrough 到 `handleBeaconFrame`（含 OLSR 邻居表更新）；Rust `mac_on_receive` 未建模此 fallthrough | **❌ 复核关闭（批次 231，不立项）**：`git grep -n 'onReceiveFromNeighbor' F:/rs/decompiled` 仅 `NetworkLayer.java:182-188` 定义与 `MacLayer.java:202` 调用；`NetworkLayer.onReceiveFromNeighbor` 仅当 `routingProtocol instanceof OLSRRoutingProtocol` 时更新邻居表；M3 无路由协议/邻居表 ⇒ 无可观测影响；无线 M4 接 OLSR 时重评 | 2026-12-25 |
| TD-289b | `phy_mac` `shadow_cache` 在节点注销/重激活时不 prune（长跑条目累积） | **❌ 复核关闭（批次 231，不立项）**：`git grep -n 'clearCache(' F:/rs/decompiled` 只命中定义 `ShadowingModel.java:45`（0 调用点）；按节点集 prune 会改变同 id 重注册时阴影复用与 RNG 消费（无 LS 开关授权的源码偏离），M3 无长跑内存压力实测；`app_requests` 部分已由 T-1020 消费 | 2026-12-25 |
| TD-255 | `ValidateCtx` 能力面偏宽：所有表族校验器都拿到完整的 `routes` + `lanes` 切片 | **已消费（T-949G 批次 195）**：`table_family::ValidateCtx` 增 `ped_areas`/`ped_inputs` 两切片与 `EMPTY`；`declare_table_family!` 的 `ctx: [字段…]` 子句按族声明构造（`ctx: ValidateCtx { … ..ValidateCtx::EMPTY }`，未列出的切片为空），14 个族逐一补齐：trunk/drone/signal/greenbelt `[]`、nmv/rsu/carInput/transect/queueCounter `[routes]`、capturePoint/expectedSpeed `[routes, lanes]`、pedAreas `[ped_inputs]`、pedInputs `[ped_areas]`、zebraCrossings `[routes, ped_areas]` | 2026-12-23 |
| TD-250 | 表族读侧不校验 XML 文本合法性：`<trunkLine trunkName="a&#1;b">`（U+0001）能读入、保存产物含裸控制字符而 `validate_saved_network` 仍 Ok | **已修（T-950A `1356f3b` + ADR-21）**：判据单源 `network_doc::is_legal_xml_char`（XML 1.0 `Char` 产生式）+ `first_illegal_xml_char`；`network_edit::validate_xml_text` 改为共用。`NetworkDoc::save_to` 写盘前守卫（临时文件创建前拒绝，遍历元素名/属性名/属性值/文本/CDATA/注释并点名位置）；**读侧分层**（review-250）：不可编辑节点（文本/CDATA/注释）在 `from_text` 读侧即拒（避免能打开永远存不了），属性值保留读侧宽容+写侧拒绝。渲染层 `to_xml`/`encode` 仍无错。测试 +10（`network_doc` 13 条中含 6 条新）；6 条变异全杀（M1 守卫空转 3 红 / M2 放行 C0 5 红 / M3 TAB 过宽 2 红 / M4 上界 FFFF 1 红 / M5 删非 BMP 2 红 / M6 读侧拒空转 1 红）。**残留**：结构面（注释 `--`/CDATA `]]>`/名字字符）记 TD-254 | 2026-12-23 |
| TD-239 | 表族读侧不校验语义字段，导致「能读不能改」的编辑死锁（`endTime < startTime` 或重复 `dno` 的 `<droneRoute>` 任何修改都被 `validate_drone_route` 拒绝） | **已消费（部分，T-946 `176ef26` + review-187 修复 `dc38786`）**：`validate_drone_route_update` 逐字段校验（未改字段不参与），测试 `update_drone_route_validates_only_changed_fields` 覆盖「两个既有错误 / 只修一个 / 新错误拒绝」；变异「改回全字段校验」杀死。**残留**：其余表族未接入。**审计更正（audit-187）**：只有 `expected_speed` 一族有「保留重复 id 的更新必须报重复」的测试锁定；其余 13 族未逐一核实（各有 parser/validator，但没有同等「缺段/缺省/坏 attrs」的总族证据），故「其余族保持严格」只对 `expected_speed` 有实证，其余按**未验证**处理——全族放行需产品裁决 | 2026-12-22 |
| TD-240 | `remove_trunk_line` 先改文档后重读：重读 Err 时文档已被改而模型未变 | **已修（T-943 `c45e248`）**：改「文档副本删除 + 重读成功才替换 `self.doc`」；新增 `remove_trunk_line_keeps_document_when_reread_fails`（用 `#[cfg(test)] doc_mut` 注入不可达状态）钉死文档/模型/`dirty` 不变，变异「先改后读」杀死 | 2026-12-22 |
| TD-241 | 同名段多副本的段级 helper 语义不一致（`section()`/`ensure_section()`/`remove_first_section()` 按首个同名段，删首段后次段成孤儿） | **已修（T-943 `c45e248` + review-187 修复 `dc38786`，产品语义拍板：多副本非法）**：`from_doc` 新增 `reject_duplicate_sections`，对 **16 个已知顶层表段**做重复检测并返回点名段名与副本数的中文 Err；`trunkLine` 按设计支持多条（取最后一条、删后前一条接任）不在此列；未知段名不受影响。**review-187 F3 已修**：`<pedInfos>` 下的 `pedAreas`/`pedInputs`/`zebraCrossings` 同样检测（`PED_NESTED_SECTIONS`）。旧守卫测试 `removing_last_car_route_keeps_later_duplicate_car_routes_section` 改写为 `duplicate_car_routes_section_is_rejected_at_parse_time`；新增 `duplicate_known_table_sections_are_rejected`（含嵌套段反例） | 2026-12-22 |
| TD-242 | 表族新增的真实样本覆盖缺口：仓库无 `<droneRoutes>` 真实路网，droneRoutes 读侧只有合成 fixture | **❌ 复核关闭（不立项）**：本批复核仓库全部 `*.xml` 与 `<RS>\decompiled`（`F:\rs\decompiled` 若存在）均无含 `droneRoutes` 的路网样本；从原版 GUI 导出一份需在线驱动 jar + GUI，超出本批可验证范围。属证据缺口非缺陷；合成 fixture 已覆盖读/写/校验路径，待将来有真实样本再补（用户可随时提供一份含无人机航线的路网） | 2026-12-22 |
| TD-244 | 画布拖拽两套生命周期字段与逻辑成对复制（`geo_drag`/`car_route_drag` 同构；互斥靠 `app.rs` 约定） | **已修（T-944 `2657368`）**：新增私有 `DragSession { before, changed }`（`begin`/`mark_changed`/`is_active`/`take`/`reset`），`RoadEditor` 两个拖拽字段替换原四字段，公开签名与语义不变；新增 `canvas_drag_active()` 单点互斥，`app.rs` 改调它。新增 `canvas_drag_sessions_are_independent_and_active_flag_tracks_both`；变异「`mark_changed` 空操作」被 2 条既有测试杀死 | 2026-12-22 |
| TD-245 | `move_car_route_marker` 公开 API 接受超里程 `location`，标记不可见不可拾取 | **已修（T-944 `2657368` + review-187 修复 `dc38786` + 复核修复 `daea302`）**：上界改由调用方用 `road_editor::marker_bound(&StaticView, road_no)` 算出的**首车道中心线折线长**（与 `car_route_marker_world` 同一份 `LaneView.centerline`），`move_car_route_marker(..., max_location: f64)` 只做「有限非负 + 不超上界（容差 1e-6）」判定，**不再从 `RouteEdit::geom` 或 XML `length` 猜上界**。**review-187 F1 反例已钉**：两车道各 3.5 m、10 m + 10 m 直角弯，`geom` 长 20 m、首车道中心线 21.8796 m —— `move_car_route_marker_bound_follows_first_lane_centerline_not_geom` 断言 21.0 被允许、超界被拒；变异「改用 `road.length`」杀死。`API-SURFACE: move_car_route_marker` 已在提交说明声明。边界：无视图可算上界的调用方必须显式给上界（不允许跳过校验） | 2026-12-22 |
| TD-246 | 架构报告 C1（Strong）：19 个表段知识横跨双 crate、散在 12+ 处（新增一族约 1,300 行） | **已立项分期（ADR-20）**：**T-947 是已归档的 ADR 票**（`reference/adr.md` ADR-20），实现票为**活跃的 T-949**（阶段 1–5；阶段 1 = `droneRoute` + `trunkLine` 两族试点，验收 = 保存 XML 逐字节不变）。audit-187 指出旧文案把两者写反，已更正 | 2026-12-22 |
| TD-247 | 架构报告 C2（Strong）：`setRsuSpeedLimit` 校验/文案被 `legacy_api` 与 GUI 各复制一份（`protocol_rsu_active` 为 crate 私有） | **已修（T-945 `2090043`）**：`src/sim/vsl.rs` 新增 `rsu_set_speed_limit(&mut Simulator, rsu_id, Option<f64>) -> String` 与 `RSU_SET_SPEED_FAIL_PREFIX`（唯一 owner），`sim.rs` 重导出；`legacy_api::set_rsu_speed_limit` 与 `gui/src/control.rs::execute_rsu_speed_limit` 改为只做参数/锁/结果适配；`prefix::RSU_SET_SPEED` 改再导出（测试期保留给协议层前缀契约审计）。新增 `rsu_set_speed_limit_seam_owns_validation_and_texts`；变异「删 VSL 判定」被杀死 | 2026-12-22 |
| TD-248 | 架构报告 C3（Worth exploring）：同一张表三份真相（XML doc / model / `*Row` 草稿），同步与撤销边界靠调用方 | **❌ 复核关闭（不单独立项，并入 TD-246 分期）**：C3 要的「改模型+改行+失败回滚」原子编辑正是表族 module 阶段 2/3 的职责；单独立项会与 C1 抢同一 seam。ADR-20「与其它候选的关系」段已写明 | 2026-12-22 |
| TD-249 | 架构报告 C4（Worth exploring）：画布交互准入与优先级留在 `app.rs`（`editor.path()==net_path` 五处重复、右键优先级、两套拖拽） | **已修（T-948 `0e30124` + review-187 修复 `dc38786` + 复核修复 `daea302`）**：`RoadEditor::edits_net(path)` 单点准入替换 `app.rs` 五处重复守卫；`CanvasRightClick` 枚举（含 `RemoveMarkerThenAddRsu`）+ `canvas_right_click()` 单点优先级；`app.rs` 只执行拾取/写入。**review-187 F4 已修**：`marker_drag_allowed(续拖, 其它拖拽)` 只在新起拖拽时要求互斥、续拖放行（旧 gate 把整段包住 ⇒ 首帧 begin 后次帧提前 end，长按最多一帧）；测试 `marker_drag_gate_allows_continuation_but_blocks_new_drag_while_other_is_active`，变异「去掉续拖放行」杀死。画布绘制仍留在 `app.rs`（本项只收准入/优先级/拾取） | 2026-12-22 |
| TD-233 | 应急车道 `emergency` 按原版不落盘（save→reload 回 false）；若产品需要跨 reload 保留需新增 XML 属性（有偏扩展） | **❌ 复核关闭（不立项，批次 168 裁决）**：原版 XML 读/写两侧均无 `emergency` 属性（`reference/known-differences.md` #64 复核：`XMLUtils` 写侧 `:156`、读侧 `:431` 只处理 `acceleration`）；唯一写入点是收费站编辑器勾选（`TollStationUtils.java:301`），物理效果 `{length},S,WHITE;` 写 `inputLeftLine`/`inputRightLine` —— 本实现已复刻（`gui/src/road_editor.rs::toggle_emergency` + `SetLaneEmergency` 即时驱动仿真核）。跨 reload 保留需新增非原版 XML 属性，属产品裁决；保持忠实复刻不擅自扩展。若将来产品明确要求持久化，另开 ADR + XML 扩展 | 2026-12-22 |
| TD-238 | GUI 既有编辑表（NMV / 车辆输入 / 数据采集点 / 信号配时）未点「应用」的草稿不置 `draft_dirty`、不触发关闭确认，收起/退出/重载静默丢弃草稿；车辆路径表已按 `.changed()` 模式补守卫，其余表沿用旧缺口 | **已消费（批次 167 / T-923A，`485ec85` + review-167 修复 `19b1b1f`）**：`gui/src/road_editor.rs` 四张表（已有行 + 新增行）文本输入 `.changed()` 置 `draft_table_changed`，帧末 `session.draft_dirty = true; mutated = true`（推撤销快照）；显式 `egui::Id::unique(("road_editor_*", row, field))`；`EditorSnapshot` 纳入 `new_*` 表单草稿与 `new_connector`；新增 `table_draft_edits_mark_dirty_and_guard_close`（`Event::Text` 覆四张表已有行+新增行 8 case + Cancel/撤销重做）；GUI release/debug 182 通过、`gate --full` 13/13 PASS、G1 不变 | 2026-12-22 |
| TD-232 | NMV 运行时为确定性简化模型（直线单车道路段 5.4 m/s 匀速推进、固定类型 1），未复刻原版 `nmvsim` 的跟驰/避让/多类型/跨路段路径；socket `nmv_api` 5 条命令仍保持未绑定契约 #38 | **已消费（批次 161 / T-917A–D，`9b80f47`/`6066547`/`1d88921`/`5caf8f3`）**：新增 `src/nmv_path.rs`（路线/曲线几何、Bezier 半径、Social Force 自驱/排斥/墙力、接触衰减、避让）与重写 `src/nmv_runtime.rs`（多类型生成/跨路段路径/固定种子 SplitMix64/外部增移删即时生效/四属性/复位）；`Simulator` 持有并 step 推进、GUI 委托；socket `nmv_api` 5 条已绑定走原版成功/错误串与 JSON，空输入表保持未绑定契约 #38；`gate --full` 13/13 PASS、G1 不变 | 2026-12-21 |
| TD-236 | 架构审查候选 C4（较弱）：`pending_load` 由 UI 事件处理器在四处直接改写（picker/编辑器 reload/关闭保存/清理），成功 Static 确认、Error 回滚、取消与复位散落，app 级测试未覆盖加载握手与关闭守卫（`gui/src/app.rs`） | **已消费（批次 160 / T-916C，`1708598`）**：`gui/src/app.rs` 新增 `LoadTransaction`（`begin`/`pending_path`/`confirm_on_static`/`fail`/`cancel`）替换 `pending_load` 字段；`GuiApp` 集中 `request_load`/`request_picker_load`/`complete_pending_load`/`fail_pending_load`/`abort_pending_load`/`reset_simulation`；drain/关闭保存/编辑器 reload/picker/reset 走统一入口；新增状态机单测 + 真实 worker app 级握手测试（成功切换、坏路网失败保留原路径与视图、取消/复位清理事务）；2 条定向变异杀死；GUI lib 150→152 | 2026-12-21 |
| TD-235 | 架构审查候选 C3（中）：`RoadEditor::ui` 720 行内混合绘制与状态机，多动作块重复 snapshot/push_undo/message/error 样板；保存预览与脏关闭确认在 `RoadEditor` 与 `GuiApp` 各有一套（`gui/src/road_editor.rs`、`gui/src/app.rs`） | **已消费（批次 160 / T-916B，`c254c4e`）**：`RoadEditor` 新增私有 `EditorCommand`/`CommandOutcome` + `transact`（成功压撤销、失败回滚记错），`ui` 按钮/快捷键/模态动作统一经 `apply_command`；关闭 seam（`EditorCloseIntent`/`EditorCloseChoice`/`EditorCloseOutcome`、`request_close`/`resolve_close`/`close_modal_ui`）迁入编辑器，`GuiApp` 删除自有意图字段与两方法改为消费结果；新增 command/close seam 测试各 1；2 条定向变异杀死；GUI lib 148→150 | 2026-12-21 |
| TD-234 | 架构审查候选 C2（中）：`NetworkEditModel` 外侧/内侧 laneNum 路径各自复制车道连续性校验、route 元数据读取、宽度和计算、备份回滚与连接器策略（`src/network_edit.rs` `apply_lane_change` / `apply_inner_change` / `set_lane_num_dropping_connectors`），两套测试各自锁定部分语义，易漂移 | **已消费（批次 160 / T-916A，`a0aa95f`）**：四个公开车道数入口统一委托私有 `apply_lane_change(road_no, new_lane_num, mode, policy)`（`LaneConnectorPolicy::{BlockAny, DropOrdinary}`），删除 `apply_inner_change`/`apply_inner_change_inner` 旧副本；统一校验、rd/ramp 保护、车道增删、宽度和（新车道默认 3.5）、普通连接器删除/平移、同节点 `linkIndex` 重排与失败回滚；新增统一引擎测试；2 条定向变异杀死；主库 lib 890（总 898），`network_edit::tests` 25 绿 | 2026-12-21 |
| TD-237 | 架构审查候选 C1（强）：周期分析在主库 `ResultStats`（`cycle_delay_index_rows`/`cycle_stop_rows`/`delay_csv_text`/`stop_csv_text`，生产入口无人调用）与 GUI `results.rs`（`cycle_charts`/`cycle_csv_texts` 另行分桶与拼 CSV）各有一套实现，存在漂移风险 | **已消费（批次 159 / T-915A–B，`0327c44`/`8e08107`）**：新增 `CycleBucket`/`CycleAnalytics` + `ResultStats::cycle_analytics(time)`（`src/result_stats.rs`）；旧四接口委托唯一 `cycle_metrics`，`CycleAnalytics::buckets` 无记录车道补零桶、`csv_texts` 统一 CSV；GUI `ResultSnapshot` 删 `exit_records`/`stop_records`/`signal_cycles` 改携 `cycle_analytics`，`cycle_charts`/`cycle_csv_texts` 删除本地分桶/格式化并委托主库；主库 lib 889、GUI release 148 全绿；4 条定向变异全杀；G1 不变、默认路径零改动 | 2026-12-21 |
| TD-229 | `--bench` 只测 `view_frame` DTO 构建与 JSON；真实窗口帧率/内存靠人工 | **已修（批次 158 / T-914A+B，`743175a`/`1ae9b4b`）**：`--bench` 第二段用真实 `GuiApp` 在 `egui::Context::run_ui` 跑完整节点布局并 `tessellate`，输出 `ui_egui_us`/`ui_egui_shapes_mean`/`ui_egui_vertices_mean`（`gui/src/bench.rs`、`GuiApp::new_headless`/`bench_frame`）；`tools/gui_smoke_check.py` 自动跑窗口冒烟 + psapi WorkingSet 采样（预热 2 s，峰值/增长阈值）+ `--self-check` 10/10；**残留**：GPU 上屏耗时仍不在无窗基准内，仍由窗口实测工具人工复验 | 2026-12-21 |
| TD-228 | GUI 无自动化 CI job；内存采样靠外部脚本 | **已修（批次 158 / T-914B+C，`1ae9b4b`/`434dd4a`）**：`.github/workflows/ci.yml` 新增 `gui` job（windows-latest）跑 `cargo build`/`cargo test --manifest-path gui/Cargo.toml --release --locked` 与 `--bench 30 --net tools/golden/m4_datacapture/m4_with_dcp.xml`；repository-checks 加 `gui_smoke_check.py --self-check`；内存采样由新工具自动完成（`**no_window()` 无控制台）；**残留**：CI 真实窗口 job 仍不做（runner 无桌面显示，依赖可显示桌面本地复验） | 2026-12-21 |
| TD-230 | GUI 结果面板只覆六类图；相位/周期类图与 `-simdelay.csv`/`-simStopTimes.csv` 缺主库统计未实现 | **已修（批次 157 / T-913A–D，`4dbca64`→`66320ca`→`7315044`→`748d561`）**：新增 `src/result_stats.rs` 只读观察者（`ResultRecorder::record_step` 每步驱动；`src/sim.rs` 零 diff、G1 不变）提供相位通行能力/相位延误/路口总延误/`edgeLaneDelayTimeList`/`exitTime`/`delayIndex`/`stopTimeList` 与周期桶 + `-simdelay.csv`/`-simStopTimes.csv` 文本（表头逐字照抄源码）；GUI 9 张全局图 + 输入路段/车道号时 3 张周期图 + 「导出周期 CSV」按需写 13 位毫秒戳文件（socket `showSimulationResult` 仍只写两文件）；lib 883→889、GUI 145→147 全绿；`gate --full` 13/13 PASS；残留步后观测口径差与利用系数死分支记 `known-differences.md` #41 | 2026-12-21 |
| TD-231 | G4 第二段剩余：`laneNum` 增减、节点移动、连接器重建（T-911 候选）未实现 | **已修（批次 156 / T-911A–F，`efca9ea`/`65347d2`/`b68db30`/`a7a00c3`/`2c75b63`）**：主库 `set_lane_num_mode` 四模式（外侧/内侧 × 增/减）含连接器车道号重映射与 rd/ramp 引用阻断、`NodeEdit`+`update_node_coords` 节点 `x/y/z` 元数据编辑、新增 `src/connector_geom.rs` 逐字复刻 `getCornerPoints`/`getLanePoint`/`setPointsGeom`/`drawPath`/`getQuadCurveLength` 并由 `add_connector`/`remove_connector`/`rebuild_connectors`/`validate_connector_refs` 接入保存链路（默认路网 6 条真实连接器 shape/length ≤0.01 对拍）；GUI 车道数 ＋/－ 与内侧模式、节点表、连接器面板；`gate --full` 13/13 PASS、G1 `447232A8…` / 89,437,420 B 不变；残留未立项项 = `rdConnector`/`rampConnector` 几何重建、画布节点拖拽联动路段端点 | 2026-12-21 |
| TD-227 | GUI 无界面内文件选择器，切换路网只能通过 `--net` 命令行；无最近文件/错误对话框 | **已修（批次 149 / T-905G，`9bb1ea6`）**：`gui/src/net_picker.rs` 界面内对话框（路径输入、最近 5 项、错误显示、载入/取消）+ `SimCommand::LoadNetwork(PathBuf)` 原子切换（成功 `seq=0/epoch+1/暂停`，失败零副作用）+ 顶栏「打开路网…」；3 条 controller 测试（成功/失败/worker 线程）+ 4 条 net_picker 测试；变异「失败前改 seq」杀死；GUI tests 66 passed | 2026-12-20 |
| TD-226 | GUI 中文依赖系统字体（从 `C:/Windows/Fonts` 候选加载，未打包字体；跨机/精简系统可能缺字或 tofu） | **已修（批次 149 / T-905F，`db3ff66`）**：`gui/assets/NotoSansSC-subset.ttf`（2,031,900 B，3901 字符，Noto Sans SC OFL 子集）+ `OFL.txt`；`gui/src/fonts.rs` `include_bytes!` 注册 `embedded_noto_sans_sc`（Proportional + Monospace 回退链），系统字体回退保留；glyph 覆盖测试含反例（私用区无字形）；变异 family 注册杀死 | 2026-12-20 |
| TD-225 | 架构审查候选 C7（弱/推测）：退化被折叠成「看起来合法」的空值，且文档承诺更强（`ConnectorView` 端点等式无条件承诺、`bounds_of` 全 0 兜底、`push_point` 静默丢弃非有限点） | **已消费（批次 147 / T-147E，`742741c`）**：文档 6 处限定「非退化时」（`ConnectorView` 顶/`path`/`control`、`StaticView.bounds`、`bounds_of`、`push_point`）+ 3 条退化夹具（`degenerate_connector_has_empty_path_and_no_control` / `empty_network_bounds_are_all_zero` / `push_point_ignores_non_finite_and_keeps_finite_box`）；生产实现零改动、DTO 形状与 schema 不变；3 条定向变异全杀（删 `is_finite` 守卫 / `connector_curve` 回退画假直线 / `bounds_of` 兜底 `max_x=1.0`）；lib 842→845（总 853）；`gate --full` 13/13 PASS | 2026-12-20 |
| TD-224 | 架构审查候选 C6（中）：`view.rs` 测试段 1,170 行（占 55%）内联，逼出本可删掉的切段启发式 `view_production_lines` 与 `:45` 陷阱注释 | **已消费（批次 147 / T-147A，`07eecea`）**：测试段搬 `src/sim/view/tests.rs` 文本片段（`include!` 嵌入 `mod tests`，保留缩进）；`view_production_lines` 与陷阱注释删除；`include_str!` 路径基准调整（`../view.rs` / `../../network.rs`）；color-moved 1287/1289 认搬移；`cargo test view::` 34 = 34（lib 841 / 总 849 不变）；`doc_sync --write` 重算 `src_size` / `test_list`；`gate --fast` 4/4 PASS | 2026-12-20 |
| TD-223 | 架构审查候选 C5（中）：运行期相位时长在两层之间无处可读（静态 `cycle_time`/`duration` 永久陈旧；帧侧 `SignalStateView` 只有 phase 号与灯色） | **已消费（批次 147 / T-147C，`f93a166`）**：`SignalStateView` 新增 `phase_duration`/`next_phase`/`cycle_time`（取自 `Intersection::phase(now_phase)`/`cycle_time()`；无相位环时全 0）；`VIEW_SCHEMA_VERSION` 2→3 + ADR-15（`reference/adr.md`、`PROJECT_REFERENCE.md` §6、`wiki/modules.md`）；commit `API-SURFACE:` 3 字段已声明；新测试钉死 20/2/40→30/2/50、静态仍 20/40、旧版本 1/2 拒绝；4 条定向变异全杀；lib 841→842（总 850）；`gate --full` 13/13 PASS | 2026-12-20 |
| TD-222 | 架构审查候选 C4（中）：`RsuView.has_vsl_zone` 是第二个判据而非「同一判据」（视图侧 `!vsl_zone_edges(net).is_empty()`；内核侧 `!zone_edges.is_empty() \|\| !vsl_upstream.is_empty()`；今天等价只因不变量，测试夹具令两支同时为真） | **已消费（批次 147 / T-147B，`e1a53da`）**：`vsl.rs::has_vsl_zone(&Network) -> bool`（= `!vsl_zone_edges(net).is_empty()`）唯一 owner；`Simulator::has_vsl_zone` 委托、`view::rsu_view` 调用；冗余 `vsl_upstream` 子句删除（`build_vsl_zone` 只对 `to_edge ∈ zone_edges` 写 upstream）；测试四组字面期望（裸网 / 有 RSU 无加速 / road1 加速 true / road2 加速 + upstream true）；3 条定向变异全杀；lib 841（总 849）不变；`gate --full` 13/13 PASS | 2026-12-20 |
| TD-221 | 架构审查候选 C3（中）：投影 DTO 字段集绑定只盖住静态半边，帧侧 9 个 DTO 无绑定（含 `Conn→ConnRef`） | **已消费（批次 147 / T-147D，`b73cea6`）**：`SOURCE_FIELD_BINDINGS` 8→17 条（静态 8 + 帧侧 9：`Vehicle`/`VehicleParams`→`VehicleFrame`、`LaneState`→`LaneOverlayView`、`RsuStatus`→`RsuStateView`、`Intersection`→`SignalStateView`、`Obstacle`→`ObstacleView`、`Person`→`PersonView`、`CapturePoint`→`DetectorView`、`Conn`→`ConnRef`），跨 8 源文件；`FieldBinding` 增 `source_file`/`nested`；`struct_fields` 收私有字段（`Obstacle` 4 / `CapturePoint` 3）；DTO 侧按 view 聚合双向精确相等；偏差 `Vehicle.id` 归 projected（已记 evidence + SPEC 修订）；4 条定向变异全杀（源 pub / DTO 加字段 / 多源聚合缺项 / 源私有字段）；lib 842（总 850）；`gate --full` 13/13 PASS | 2026-12-20 |
| TD-220 | 架构审查候选 C2（强）：`FrameView.obstacles` 的「按 `id` 升序」契约字面为假（`push_rock` 令每块落石 `id` 恒 `ROCK_ID`；`iter()` 走追加列表、不去重不覆盖 ⇒ 字段文档既非键序也无唯一键；协议面 `getAllObstaclesInfo` 逐块 `put` 后写覆盖是 1 条，投影是 N 条同 id；原测试只摆 1 块石头 ⇒ 结构上不可能红） | **已消费（批次 146 / T-146A，`3b8e6ec`）**：按 ADR-14（**用户拍板**）走**列表面**、把契约改成可证伪 —— 字段文档改为「按追加顺序；同 `id` 多块并存 ⇒ `id` 不是键，不能去重或当 join key」并点名与同结构体 `people`/`detectors`（按 `id` 升序）的差异来源；导出点加注释指回 ADR-14；**零行为改动**（仍是 `ObstacleTable::iter()`，生产代码一行未变）；新增 `frame_obstacles_are_the_append_list_not_a_by_id_view`（3 块不同坐标石头 ⇒ 断言追加序 + `id` 全同）；2 条定向变异全杀（`skip(1)` 两测试同红 / 改 `view(ROCK_ID)` 即被否决的方案 A **只**新测试红，证明夹具才是新增检验力）；lib 840→**841**（总 849）、`^warning:` 0、G1 `447232A8…` / 89,437,420 B 逐字节、`traj_diag` 3700 s 实跑 CSV 同哈希、`gate --full` 13/13 PASS。**被否决的方案**：A = 只导 1 条（后写覆盖，与协议面同形）——折叠会静默丢 N−1 块几何；C = 两面都导出（同一事实两种表示并存） | 2026-12-20 |
| TD-219 | 架构审查候选 C1（强）：`VehicleFrame.on_connector` 绕过内核声明的唯一读出点、且缺连接器身份（两个错向：`conn: None && pos < 0` 的路段车被报成连接器车；`conn: Some && pos == 0.0` 的端点重合车两个谓词同时说「都不是」；`(to_edge, to_lane)` 多对一使「画图走 `connector.path`」在接口上不可执行） | **已消费（批次 145 / T-145A，`99ced3f`）**：`on_connector: bool` 删除，改结构化身份 `conn: Option<ConnRef>`（嵌套四元组 `from_edge/from_lane/to_edge/to_lane`，**不带 `len`**，长度经 join `StaticView.connectors` 取）；`From<Conn> for ConnRef` 是唯一映射点（单向：wire-format 知识留在投影侧）；相位 = `conn.is_some()`；`VIEW_SCHEMA_VERSION` 1→2（`API-SURFACE` 两行已声明）；`pos` 文档改为「连接器相位时 `pos ∈ [-length, 0]`」并点明 `conn: None && pos < 0` 是未校验投放的退化落位；测试：原 `frame_vehicle_on_a_connector_keeps_a_negative_pos`（`put_car` 置 `conn: None` 却断言 `on_connector`）拆成三条真值测试（假阳性支 / 端点重合假阴性支 / 真实连接器相位）+ 镜像测试补一辆 `conn: Some` 车（否则 `conn` 断言只覆盖 `None` 一侧）+ 新增「过期 schema 版本必须被拒」测试；**4 条定向变异全杀**（`conn` 恒 `None` 3 红 / `from`↔`to` 互换 2 红 / 恢复 `pos<0` 判相位 端点支 1 红 / 关掉版本校验 新测试 1 红）；lib 837→**840**、总 837+7+1 → **848**；`traj_diag` 3700 s 实跑 CSV 89,437,420 B 且 SHA256 = G1 逐字节；`gate --full` 13/13 PASS；四轴评审 0 阻断（S1/S2/S3/F1/F2/F3/F4 已按建议处置，A1 记入 TD-221） | 2026-12-20 |
| TD-218 | 架构审查候选 C5（Speculative / 弱）：`server.rs` 混装传输/生命周期/落盘策略（硬编码日志路径 `D:\...\_req.log`；`resolve_result_dir` 在 `server.rs` 与 `DEFAULT_RESULT_DIR` 在 `result_api.rs`「一处概念两处」；`serve()` 12 行 5 动作、~12 条 socket 测试、`LIIKESIM_LOG_REQ` 非 `LS_*`） | **已消费（批次 144 / T-144A + T-144B）**：`resolve_result_dir` 移入 `result_api.rs`（落盘根概念单一 owner）+ 测试随迁；`serve` 改调 `result_api::resolve_result_dir` 并加源码守卫 `serve_wires_result_dir_through_resolve_result_dir`（审查实测 `serve` 丢参单测全绿 ⇒ T-144B 补）；`log_req` 路径改 `req_log_path()`=CWD 相对 `_req.log` + `req_log_path_is_cwd_relative_not_hardcoded`；`.gitignore` `/_req.log`；**Speculative 项关闭**：`serve()` 不拆（顺序即语义）、socket 测试不改（真实传输面）、`LIIKESIM_LOG_REQ` 不升 `LS_*`（新增开关需用户批准）；lib 835→837；3+1 条定向变异全杀；`gate --full` 13/13 PASS | 2026-12-19 |
| TD-217 | 架构审查候选 C4（中）：`Intersection` 暴露 `&BTreeMap`，协议层依赖内部键（4 个只读访问器返回 `&BTreeMap`；`signal_api` 迭代原始 map 建 JSON；灯色两条读路径 `light_of` vs 视图 `now_light()`，唯一对齐断言 `view.rs:1387`） | **已消费（批次 143 / T-143A，`2222f87`）**：删 4 个 `&BTreeMap` 访问器，换语义读面 `has_phases`/`phase`/`phases_in_order`/`phase_deadlines`/`phase_lights`/`light_at`/`now_lights`；`light_of` 改经 `light_at`（唯一单点灯色查询）；协议 JSON 相位键改用 `phase.no`；`signal_api`/`view`/`sim/tests` 生产+测试 31 处改写；新契约测试 `semantic_readers_keep_phase_and_link_order`；API-SURFACE 4 项已声明；3 条定向变异全杀（27 / 2 / 3 红）；lib 834→835；`gate --full` 13/13 PASS | 2026-12-19 |
| TD-216 | 架构审查候选 C3（中）：投影 DTO 与 `network.rs` 字段集无绑定（`sim/view.rs` 21 个 `pub struct` / 123 字段，无仓内生产消费者；多数为 `network.rs` 类型的机械改名/投影；无测试绑两侧字段集 ⇒ 源类型加字段时投影静默陈旧而测试仍绿） | **已消费（批次 142 / T-142A，`c071b4e`）**：`view.rs` 测试段新增 `SOURCE_FIELD_BINDINGS`（8 条 `projected`/`ignored`/`derived` 声明表：Road/LaneInfo/Connector/Node/Rsu/VehicleType/CapturePointSpec/SignalPhase）+ `view_dto_field_sets_are_bound_to_network_sources`（`include_str!` 扫 `network.rs` 与 view 生产段字段集，两侧并集双向精确相等；缺/多/重复皆红点名）+ `pub_struct_fields` / `view_production_lines`（行对切生产段，避开 `:45` 的 `#[cfg(test)] use`）；生产段零改动；4 条定向变异全杀（源侧加字段 / DTO 侧加字段 / 表漏项 / 重复处置）；lib 833→834；`gate --full` 13/13 PASS | 2026-12-19 |
| TD-215 | 架构审查候选 C2（强）：`Family::ALL` 是静默注册缺口（写死 `[Family; 10]` 数组；`entry`/`claims`/`command_names`/`prefix_table` 四处穷尽 match 都不指向它 ⇒ 补齐后 `ALL` 静默过期、新族命令永不路由）；另 `ALL` 长度写在类型里、删一项加一项重复项仍长度 10 | **已消费（批次 141 / T-141A，`715c838`）**：`ALL` 改为穷尽 `match Family::Vehicle { 10 个 or-pattern 臂 => [...] }` 的产物（禁 `_` 臂）⇒ 新增变体编译失败点落在 `ALL` 定义处（与 `claims` 同口径；`cargo check` 实测 `E0004` 含 `protocol.rs:140`）；新增 `family_all_lists_every_variant_exactly_once`（BTreeSet 去重 + 长度 10；变异 `Legacy`→`Result` 红点名重复）；`dispatch`/`claims`/`entry`/`command_names`/`prefix_table` 一字未改；行为零改动；lib 831→832；`gate --full` 13/13 PASS | 2026-12-19 |
| TD-214 | 架构审查候选 C1（强）：失败串契约没有单一 owner（`signal_api` 生产段 27 处内联字面量、5 个前缀；`road_api` 半迁移；逐字锁只覆盖 `vehicle_api` 一族） | **已消费（批次 140 / T-140A + T-140B，`a0438da` + `3313751`）**：`signal_api` / `road_api` / `legacy_api` 各建 `mod prefix`（族前缀 + `PREFIXES` 表），10 族表齐；`protocol.rs` 测试期新增 `Family::prefix_table` + 中央契约清单 `EXPECTED_PREFIXES`（30 条 = 29 族内 + 1 共享 `REQUEST`），两条硬断言：并集与清单双向相等、表与同名常量逐项相等；`signal_api` 另加生产段「无内联失败前缀」结构守卫（先跳注释再匹配）。协议输出文本零漂移（`proto_smoke` 211/211、5 语料 5/5、G1 逐字节）；tests 827 → **831**（lib）；`gate --full` 13/13 PASS | 2026-12-19 |
| TD-213 | 架构审查候选 #4（推测）：BSM 缓冲只有两个 `#[cfg(test)]` 裸 mutator（`bsms_mut()` + `set_bsm_seq_cursor()`），夹具手写 11 字段 `Bsm` 字面量并手工维持 `bsms[0].sequence == bsm_first_seq` | **已消费（批次 138 / T-138A，`c70d5d8`）**：`bsms_mut()` 删除，新增 `#[cfg(test)] pub(crate) fn seed_bsms(impl IntoIterator<Item = Bsm>)` 整体灌缓存并由缓冲区派生 `next_bsm_seq`（尾条/空=0）与 `bsm_first_seq`（首条/空=next+1）；`legacy_api.rs` 两处夹具改 `seed_bsms`；`vsl.rs` 淘汰夹具改 `seed_bsms` + `bsms_after(0)`；`set_bsm_seq_cursor` 保留，唯一调用点 `server.rs:475` 空缓存淘汰模拟；lib 798 / 总 806 不变、G1 逐字节、`gate --full` 13/13 PASS | 2026-12-19 |
| TD-212 | 架构审查候选 #2（推测）：只读探针重复 `_fmt`×6 / `_pct`×4 / `_split_arg`×4 / `_split_row`×3 / `_header`×3 / `_q`·`_share`×2 | **已消费（批次 137 / T-137A，`5c6a682`）**：新建 `tools/_probe_table.py`（`fmt_num` / `fmt_pct_ratio` / `quantile_nearest` / `ratio_or_none` / `split_path_label` / `read_csv_header` / `split_probe_row` + `_self_check`）；`edge_speed_probe` / `merge_capacity_probe` / `ramp_capacity_probe` 删 7 个同名同体 helper 改别名导入；同名不同义的 `zip_sustain_probe._pct/_split_arg`、`dwell_decomp._pct/_fmt_pct/_split_item` 保持本地；三探针改前改后真实 CSV 输出逐字节相同（8169/5342/4809 B）、`gate --full` 13/13 PASS | 2026-12-19 |
| TD-211 | proof-tool harness 重复：`proto_smoke.py` / `m2_parity_diff.py` / `m3_parity_diff.py` 各复制一套 server 生命周期 + `ProtoSocket` + CLI 管道（16 同名 helper 相似度 0.93–1.00） | **已消费（批次 136 / T-136A，`497cf13`）**：新建 `tools/_proof_harness.py`（`ProtoSocket` / `repo_root` / `clean_env` / `port_report` / `port_in_use` / `wait_port_free` / `wait_port_bindable` / `kill_tree` / `start_server` / `connect` / `tail` / `port_arg` + `_self_check`），只收传输/进程/CLI 管道，不收黄金期望/比对策略/`_fmt`/`_clip`/`_parse_args`；三工具删 12 个本地副本（共 −390 行）改别名导入；占用判据统一「netstat 本地地址列非 `TIME_WAIT`」（修 proto_smoke 旧实现与文档相反）；`CODE_WIKI.md` §7.0 登记；`gate --full` 13/13 PASS（proto_smoke 211/211、corpora 5/5、tests 806）、m2 自检 49/49、m3 自检 46/46 + 真跑 ALL GREEN、`check_no_window` 12/12 | 2026-12-19 |
| TD-206 | 测试面 locality 拆分的**剩余段**：`src/sim/tests.rs` 183 条与 8 子模块用例混住一个 `include!` 片段 | **已消费（批次 134 / T-134E，`622340b`）**：`sim/tests.rs` 183→**115** 条核心；68 条按真实 owner 归位到 `sim/tests/{lane_change,vehicle,demand,config,routing,zipper,capture_points,halt_counter}.rs`；候选标签订正（conn_index 4 条→`zipper.rs`、capture 11 条→`motion.rs`、`cars_on_lane` 留 sim 核、`env_switch_lists`/`field_by_name` 同步→config 片段）；17 个共享夹具→`sim/test_support.rs` 的 `mod fixtures` + `src/sim/tests/fixtures.rs`（整块搬移）；lib 807 / 总 815 不变、G1 逐字节、`gate --full` 13/13 PASS；churn 人写 883 | 2026-12-19 |
| TD-207 | `src/sim.rs` 仍持 `Vehicle`/`VehicleParams`/`Conn`/`Landing`/`Bsm` 等实体类型（未归位） | **已消费（批次 134 / T-134B，`146160b`）**：新建 `src/sim/vehicle.rs` 承接 `VehicleParams` / `LaneChange` / `Conn` / `Landing` / `RouteEdge` / `SpawnHold` / `Vehicle`（含 impl）/ `Bsm` + `extrapolate_back` / `interpolate`；`sim.rs` 经 `mod vehicle;` + `pub use self::vehicle::{…}` 重导出（既有 `crate::sim::{Vehicle, …}` 路径零改名）；搬移 529/529、人写 47；G1 逐字节、`gate --full` 13/13 PASS | 2026-12-19 |
| TD-208 | 内核读面由**词法扫描**维持；`queue_stat.rs:75` 直读 `sim.net.roads`、6 个 `pub` 字段为 bin 保留 ⇒ seam 非编译器强制 | **已消费（批次 134 / T-134D，`f351da2`）**：`Simulator` **25 字段全部私有**（仅 `sim.rs` 后代可访问）；新增 6 个公共只读访问器（`net`/`time`/`dt`/`vehicles`/`stats`/`spawn_stats`）+ `protocol_roads()` + `#[cfg(test)]` 测试访问器；bin/`queue_stat`/仓内测试改走方法；Falsify 在 `queue_stat.rs` 直读 `sim.net`/`sim.vehicles` 实测 E0616；源扫描测试降级为文档性检查；G1 逐字节、`gate --full` 13/13 PASS；API-SURFACE 19 字段已声明 | 2026-12-19 |
| TD-209 | `signal.rs::Intersection` 暴露 8 个 `pub` 可变字段（可绕过 `apply_state` 直接改表） | **已消费（批次 134 / T-134C，`7aed59a`）**：8 个 `pub` 字段改私有（`id` 保留 `pub`）+ 8 个只读访问器（`phases`/`phase_time`/`phase_light`/`now_light`/`cycle_time`/`now_phase`/`now_cycle_time`/`offset`）；`signal_api.rs` 与 `sim/tests.rs` 读点改访问器（断言值逐字不变）；Falsify 写入 `inter.now_phase = 1` 实测 E0616；G1 逐字节、`gate --full` 13/13 PASS；API-SURFACE 8 字段已声明 | 2026-12-19 |
| TD-210 | `parse_seed`（`LS_SEED` 解析器）与 `DEFAULT_SIM_SEED` 仍在 `src/sim.rs`（`sim/config.rs` 经 `use super::{…}` 引用） | **已消费（批次 134 / T-134A，`dd27672`）**：二者迁入 `src/sim/config.rs`（`pub const DEFAULT_SIM_SEED` + `pub(crate) fn parse_seed`）；`sim.rs` 经 `pub use self::config::DEFAULT_SIM_SEED` 重导出（测试侧 `#[cfg(test)] pub(crate) use` 于 T-134E 测试归位后被清掉）；lib 807 / 总 815 不变、G1 逐字节、`gate --full` 13/13 PASS；churn 人写 20 | 2026-12-19 |
| TD-205 | 测试地板落后实测：`TEST_MIN_LIB = 757` / `TEST_MIN_PASSED = 764` 而 lib 实测 800 ⇒ 43 条 lib 测试可被删而门禁仍绿 | **已消费（批次 132 / T-132B，`23e32d4`）**：`tools/gate.py` 地板抬到**跨平台最小实测** `TEST_MIN_LIB = 799` / `TEST_MIN_PASSED = 806`（`src/result_api.rs` 有 1 条 `#[cfg(windows)]` 用例 ⇒ lib = 800 Windows / 799 Linux，取 799，Windows 差由 CI 双平台腿覆盖，注释写明是结构性差值不是漏抬）；`SELF_CASES` 的 `_TESTS_FLOORS` 与 6 条样本字面量同批同步；**Falsify**：把 2 条 lib 测试临时 `#[ignore]` ⇒ `cargo test` lib 798，`gate --full --only tests` 判 **FAIL（lib 798 < 799）**，还原后 `git diff` 为空、`--full` 13/13 PASS | 2026-12-18 |
| TD-204 | 字段守护的文本级残余：`(&sim).net` / `(&mut sim).net`（括号内无 `*` 的自动解引用）仍 0 命中；`sim.r#net` 原始标识符字段名漏计；任意函数参数/闭包/重绑定别名在文本级检查能力外 | **已消费（批次 132 / T-132A）**：`sim/protocol.rs` 的 `is_parenthesized_deref` 改为 `is_parenthesized_place`（括号内只有 `&`/`*`/`mut` 限定符 ⇒ 同一 place，计入；`foo(sim)`/`v[sim]`/`f::<X>(sim)` 排除），`lex_code` 吞 `r#` 前缀使 `sim.r#net` 与 `sim.net` 等价；新增 13 条断言自检（7 正 6 反）；两处变异（`r#` 只吞 1 字节、括号要求 `*`）各自打红对应断言后还原；lib 799→800、G1 逐字节 `447232A8…` / 89,437,420 B、proto_smoke 211/211、5 语料 exit 0、`gate --full` 13/13 PASS。**第三项（函数参数/闭包/重绑定别名）保留为文本级边界**，已在模块文档写明需编译器级分析 | 2026-12-18 |
| TD-200 | 路由计划的跨边应用内联在 `sim/motion.rs`，`sim/routing.rs` 只拥有 plan/refresh | **已消费（批次 131 / T-131A，`ccaf94c`）**：`sim/routing.rs` 新增 `route_on_edge_entry(route, route_edge, next_edge, route_map) -> (Vec<i32>, RouteEdge)`，统一裁队首、空 map 保留 `route_edge`、命中/耗尽/`plan_route` 展开；`sim/motion.rs` 跨节点支只调用 seam 并删除临时 route_map clone；新增 1 条 seam 测试 + 裁队首变异红证；G1 逐字节 `447232A8…` / 89,437,420 B、tests 801、gate 13/13 PASS、churn 119 | 2026-12-18 |
| TD-201 | server 请求行帧逻辑与 dispatch/写帧缠在一起，测试依赖真实 socket + sleep | **已消费（批次 131 / T-131B，`1ff7bd4`）**：`server.rs` 新增 `LineOutcome` + `read_request_line(BufRead, read_timeout, line_deadline, set_timeout, now)`，把 64 KiB 上限、首字节前空闲超时、行完成期限、计时器早醒、半行 EOF、非法 UTF-8 收进纯逻辑 seam；`handle_client_with_limits` 改调同一实现；`ScriptReader` 4 条测试不依赖 socket/sleep；`>`→`>=` 边界变异红证；tests 805、G1 逐字节、gate 13/13 PASS、churn 412 | 2026-12-18 |
| TD-202 | `geom::java_float` 独立于 `java_number` 的第二套 4 位舍入/文本 | **已消费（批次 131 / T-131C，`542a479`）**：原版 `F:\rs\decompiled\com\nj\simapp\Interface\Utils.java:7-13` + JDK 21 oracle 确认旧 f64 `round()` 差异（`-0.00005` 0.0、`-1.23455→-1.2345`、`1e9→214748.36`）；`geom::java_float` 改委托 `java_number::{round_float, float_text}`，删除独立舍入副本，非有限值保留 `special_text` 可读分支并写入边界；新增 oracle 字面量测试 + `round_float(x,2)` 变异红证；tests 806、proto_smoke 211/211、5 语料、G1 逐字节、gate 13/13 PASS、churn 77 | 2026-12-18 |
| TD-203 | 协议字段守护的注释/别名/Unicode 残差与 `production_part` 假标记截断 | **已消费（批次 131 / T-131D，`2882a59`）**：`sim/protocol.rs` 新增 `mask_non_code`（行/嵌套块注释、普通/raw/char 字面量屏蔽，保字节长度）+ token 级 `field_hits`（`sim /*c*/ .net`、`(*sim).net`、`&mut *sim`、简单 `let s = sim; s.net`、非 ASCII 边界）；`production_part` 在屏蔽后定位测试段；新增 1 条生产段假标记测试并扩展反例自检；非 ASCII 边界变异红证；10 命令族守护全绿、tests 807、G1 逐字节、gate 13/13 PASS、churn 372；任意函数参数/闭包别名登记为文本级检查边界 | 2026-12-18 |
| TD-199 | 步内有序车队快照 `step_ids` 以字段跨阶段传递、有效期只写在注释 | **已消费（批次 129 T-129A，`19072d0`）**：`update_vehicles` 返回 `Vec<String>` 有序快照；`step()` 显式传 `emit_bsms(&fleet_ids)` / `stat_edge_time_series(&fleet_ids)`；`observer.rs` `pub(super) vehicle_samples_for_ids`（公开 `vehicle_samples_from_step_ids` 不变）；`step_ids` 仅作步后外读 + 下一拍 `mem::take` 回收；4 条新测试 + 3 突变红证；G1/stack 逐字节、tests 795、gate 13/13 PASS、churn 241 | 2026-12-18 |
| TD-196 | 速度链 + 运动转移内联在 `sim.rs::update_vehicles` | **已消费（批次 128 T-128A/T-128B，`b69d61a`/`1b17764`）**：单车速度链 6 站 + 逐车早退/记账/写回 → `src/sim/chain.rs::evaluate_speed_chain`；位移循环 + `sample_capture_points` + `stat_enter_edge`/`stat_leave_edge` → `src/sim/motion.rs::apply_motion`；`update_vehicles` 只留编排；新增 7 条直接测试；G1 逐字节 / 89,437,420 B、gate 13/13 PASS | 2026-12-18 |
| TD-197 | 68 条命令登记多副本（规范表 / match 臂 / 10 份 claim 清单 / road 生产闸门） | **已消费（批次 128 T-128G/T-128H，`2683d8d`/`10395bd`）**：10 族各持 `pub(crate) const COMMANDS: &[(&str, Handler)]` 驱动 dispatch；删 `COMMAND_FAMILY_TABLE` 68 行表、10 份 claim 清单与源码扫描测试；`Family::ALL` + `Family::claims` 逐族查表；表级不变量测试（总 68 / 每族条数 / 无重名 / 未知兜底）；proto_smoke 211/211 + 5 语料 exit 0、G1 逐字节 | 2026-12-18 |
| TD-198 | LC 常量 / `SEEN_DISTANCE` / 5 个子模块 `use super::*` 接口泄漏 | **已消费（批次 128 T-128C，`4842761`）**：9 个 `LC_*` 迁入 `sim/lane_change.rs`、`SEEN_DISTANCE` 迁入 `sim/follow.rs`（读点 9/9 核对）、5 个生产子模块改显式 import；G1 逐字节、tests 786、gate 13/13 PASS | 2026-12-18 |
| TD-190 | 前车查询概念未完全归位（`conn_tail_progress` / `conn_leader` 在 `sim.rs`、`conn_progress` 在 `sim/zipper.rs`） | **已消费（批次 126 T-126A，`c5bf8c3`）**：三函数整块搬入 `src/sim/lane_index.rs`；函数体逐字节相同、只加 `pub(super)`；`verify_t126a.py` 3/3 | 2026-12-17 |
| TD-191 | 路由/合流内部耦合留 `sim.rs`（`hop_admissible` / `cap_zip` / `conn_hold_hit`） | **已消费（批次 126 T-126B，`28da805`）**：`hop_admissible` → `sim/routing.rs`；`cap_zip` / `conn_hold_hit` → `sim/zipper.rs`；`verify_t126b.py` 3/3 | 2026-12-17 |
| TD-192 | `protocol_*` 访问器多为一行透传（leverage≈1） | **❌ 复核关闭（批次 126，不立项）**：前提成立（`git grep -c 'fn protocol_' src/sim/protocol.rs` = 44 个访问器），但一行透传是 TD-187/C6 seam 的设计本身（守护测试要的统一入口）；「意图级查询」是推测性 API 重设计，无实测缺陷与验收度量 | 2026-12-17 |

## 技术债处置记录

### 2026-12-25（批次 231：全量折回消费 T-1020–T-1027 消费 TD-289–292、TD-299–301；TD-293/TD-289b 不立项）

- TD-289a `app_requests` 无界增长 → T-1020（`08cd178`）：删除 `AppRequest`/`MacNode.app_requests` 与两处 push；定时语义保留 `TimerRecord`；源级守卫扫描 `wireless_mac.rs`/`mac.rs`/`app.rs` 防回潮；lib 1083 passed。TD-289b `shadow_cache` prune ❌ 复核关闭（不立项）：`clearCache()` 全仓调用点 0；prune 改变同 id 重注册阴影复用/RNG（无开关授权的源码偏离）；M3 无长跑内存压力实测。
- TD-290 坏 `phy_rate_bps` 卡死 → T-1021（`e9b13a7`）：`update_node_state` 对非有限/非正 `phy_rate_bps` 按 `from_attrs` 同口径回落默认 6e6；0/NaN/负/inf 构造场景测试 + 不卡 `Transmitting` 断言；lib 1085 passed。
- TD-291 重试成功测试缺口 → T-1022（`0e2e999`）：新增丢 ACK/丢 CTS 重试成功两条测试（事件时钟驱动，变异删 retry `schedule_backoff` 双红）；两条种子隔离测试显式断言无 VSL 区/无目标限速前提；lib 1087 passed。
- TD-292a-c 结构项 → T-1023（`6052f06`）：`EventTime` 手写 `PartialEq` 与 `Ord` 同用 `total_cmp`；`EventKind`+`EventPayload` 合并单一 `Event` 枚举（载荷内联、穷尽匹配、无静默 no-op）；`BsmSnapshot` 删重复 `x/y/vx/vy` 读 `MacNode.state`；lib 1088 passed。
- TD-292d 模块体量 → T-1024（`e1b38ad`）：纯搬移拆 `wireless_mac.rs`（655 行核心）+ `wireless_mac/{mac.rs 442, app.rs 245, tests.rs 536, mac_tests.rs 415, app_tests.rs 293}`；`gate --only churn` moved +1877/−1877、人写 +61/−37=98；lib 1088 passed；`wiki/modules.md`/`wiki/file-tree.md` 同步。
- TD-299 lifecycle 重复 → T-1025（`fee8792`）：删 `running_server`；四 runner 统一 `with rc.start_server(...)`；`vsl_coverage` contextmanager 化去 `finally: stop()`；新增 `__exit__` 原异常优先/stop 失败传播/源级守卫测试；pytest 125 passed/118 subtests。
- TD-300 键魔数槽 → T-1026（`e85e91a`）：`ShadowKey::{Single, Pair}` 类型化键 + `BTreeMap<ShadowKey, ShadowEntry>`；单键/对键不共享条目测试；变异单键走 `pair_key` 被杀死；lib 1089 passed。
- TD-301 GUI 默认值解析 → T-1027（`9131c71`）：类型化 `PlanDefaults`（`IntBound`/`TimingDefaults`，手工解析 + 13 条非法输入校验 + `OnceLock` 一次解析，非法资源 panic 带字段路径）；`window_ui` 静态切片不重建 Vec、`validate` 走已解析 bounds；GUI 286 passed（284+2）。
- TD-293 Java CTS fallthrough 未建模 ❌ 复核关闭（不立项）：`NetworkLayer.onReceiveFromNeighbor` 仅 `routingProtocol instanceof OLSRRoutingProtocol` 时更新邻居表（`NetworkLayer.java:182-188`）；M3 无路由协议/邻居表 ⇒ 无可观测影响；M4 接 OLSR 时重评。
- 验证：`gate --full` **14/14 PASS**（HEAD 文档收尾；tests 1097 = lib 1089 + main 7 + traj 1、warnings 0、G1 `447232A8…0EAB`/89,437,420 B 逐字节、proto_smoke 211/211、corpora 7/7、python exit 0）；pytest 125 passed/118 subtests；GUI debug/release 各 286 passed；`wireless_probe phy_mac highM 30 s` 冒烟 exit 0（stats 与批次 229/230 基线一致）；候选区 0 项。

### 2026-12-25（批次 230：架构审查 T-1015–T-1019 消费 TD-294–TD-297；TD-298 不立项）

- TD-294 → T-1015（`00b5098`）：`VslControl` 新增 `has_zone`/`record_broadcast`/`has_phy_vsl_limit`/`retain_phy_vsl`；`wireless_mac` 不再重算区判据、不再直接写广播记账或 `phy_vsl`。`gate --fast` 4/4、G1 不变。
- TD-295 → T-1016（`904ec69`）+ T-1017（`00e0a48`）：`run_contract` 新增 `ServerProcess`/`start_server`/`running_server`；四个 runner（sweep/cross_engine/policy_runner/vsl_coverage）统一走 seam；正式时序从 `plan_contract.default_timing()` 派生，runner 源码不再 inline `Popen`。pytest 119 passed。
- TD-296 → T-1018（`4b508b0`）：新增 `benchmarks/vsl/plan_defaults.json` 作为 schema/默认选项/冻结时序唯一 owner；`plan_contract`/`task_record` 与 GUI 读取同一文件；`tests/test_plan_contract.py` + GUI 测试断言两端同源。GUI debug/release 各 284 passed。
- TD-297 → T-1019（`909596b`）：新增共享 `ShadowingCache`；M2/M3 共用一个 `ShadowEntry`、命中容差与抽样路径，保留各自键语义；lib 1081 passed、G1 不变。
- TD-298 ❌ 复核不立项（不消费）：三模式步内分派 seam 涉及 `update_vsl_switch`（移动前）/`emit_bsms`（移动后）/`flush_wireless`（步末）的相位边界，抽出统一 seam 需重排相位、G1 风险高且无实测缺陷；M4 新增模式时重评（`git grep -n 'fn update_vsl_switch\|fn emit_bsms\|fn flush_wireless' src/sim` 现状仍成立）。
- review 修正 → `b1f41e8` + `9d31088`：`run_contract` 清理失败改为 `logger.warning`（消除 5 处 `except Exception: pass`）；新增 M3 无 OBU/离网 `phy_vsl` 清理测试；readiness 失败测试改为可失败的日志关闭断言；`plan_contract.integer_bounds`/`timing_cli_args` 收口 repeats/client_seed/jobs 边界与四 runner 时序参数；`scenario_library` 不再自留计划边界字面量。复审 `review-230` **通过（无阻断）**。
- 验证：`gate --full` **14/14 PASS**（HEAD `9d31088`；tests 1090 = lib 1082 + main 7 + traj 1、warnings 0、G1 `447232A8…0EAB`/89,437,420 B、proto_smoke 211/211、corpora 7/7、python exit 0）；pytest 120 passed/118 subtests；GUI debug/release 各 284 passed；`wireless_probe phy_mac highM 30 s` 冒烟 exit 0（stats 与批次 229 基线一致）；候选区保留 TD-289–293 与 review-230 残余非阻断项 TD-299–301。

<!-- 本批统计（M3，2026-12-02）：候选区 7 → 8（未消费；新增 TD-47）；\n     保留 TD-01/34/35/36/37/38/45/47；复核关闭表 16 → 16 行（本批零改动）；\n     处置记录节 = 2（2026-12-02 + 2026-12-01；2026-11-28 节已按滚动保留策略删除，归档见 `git log -p -- TECH_DEBT.md`）。 -->

<!-- 架构审查（2026-12-02，`improve-codebase-architecture`）：候选区 11 → 18（`11 + 7 = 18`，新增 TD-51/52/53/54/55/56/57，无跳号）；\n     TD-45 追加第 2 次提议的量化复核。来源标记「架构审查」的条目首次入库（此前 0 条），\n     下轮扫描按 file:line + 问题描述去重；〈架构审查来源条目索引〉节已于 2026-12-15 删除（内容已随批次消费，git 历史可溯）。\n     本批零消费、零关闭（复核关闭表 16 → 16 行）；只做纸面审查，未跑测试、未改代码。 -->

## 来源：AGENTS.md

> 迁入范围：§1 历史注记（2026-11-26 之前 `.git` 0 commit）、§3.4「纠错（2026-11-27）」引用块。原文逐字未改；其余含事故细节的段落因同时承载当前规则/环境事实而留在原文件
> （见 `.scratch/docs-simplify-20261225/evidence/T-1032.md` 的保留清单）。

  （历史注记：2026-11-26 之前本仓库 `.git` 存在但 0 commit，只靠 SHA256；该状态已结束。）

> **纠错（2026-11-27）**：本节旧版把父子关系写反了（称「原版记下游、本实现记上游」）。
> 实测证据：`runs/orig_sock_highM/traj.csv`（原版 socket 轨迹，**185,255 条** transfer 样本）里
> `9.5,1_2_1,1,1,30.0,1.4085,1,…`（`edge=1` 上游、`position` 正进度）与
> `18.3,1_2_1,3,1,30.0,6.1981,1,…`（`edge=3` 上游）。
> **操作结论不变**（逐车道对照仍必须两侧同口径剔除），改的是理由。
> 与 `CODE_WIKI.md` §7 / `wiki/data-formats.md` §8.3 的同一处纠错、`PROJECT_REFERENCE.md` §4 同源。

---

## 技术债处置记录滚动归档（2026-12-26 批次 262 滚动，原样移出 `TECH_DEBT.md`）

> 批次 262 新增「2026-12-26 批次 262」节后，保留最近 2 节（批次 236 / 批次 262）需移出本旧节；原文逐字未改、编号不变。

### 2026-12-25 批次 233（TD-302 / TD-304 / TD-305 / TD-306 消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-302 | 立项 T-1034 | `doc_sync --check` 注释卫生段：scripts/comment_history_baseline.json（已退役）（3 文件 / 18 标记）只拦新增/增加的历史标记（反引号路径与 `§` 坐标豁免）；`5a3fb0f` |
| TD-304 | 立项 T-1035 | `PROJECT_REFERENCE.md` §2.2/§2.3/§3/§5 历史逐字迁 `devlog/2026-12-project-reference-history.md`（500 行）；现行区保留当前验收/基线/标定/编号索引/环境事实；`1f6fbcc` |
| TD-305 | 立项 T-1036 | `wiki/test-list.md` 改为计数表 + 「源文件 + 测试名」指纹摘要，明细按需 `doc_sync --inventory`；`5a3fb0f` |
| TD-306 | 立项 T-1037 | `DOCS` 补登 27 卷 devlog + 新归档卷（52→80），新增 `check_docs_coverage` 守卫 + 测试；`5a3fb0f` |

---

## 技术债处置记录滚动归档（2026-12-26 批次 263 滚动，原样移出 `TECH_DEBT.md`）

> 批次 263 新增「2026-12-26 批次 263」节后，保留最近 2 节（批次 263 / 批次 262）需移出批次 236 旧节；原文逐字未改、编号不变。

### 2026-12-25 批次 236（TD-303 消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-303 | 立项 T-1040 | `AGENTS.md` §4/§6 实现史/事故展开逐字迁 `devlog/2026-12-agents-history.md`（迁出前原文）；现行区只留执行规矩/阈值/命令/指针；`scripts/doc_sync.py::DOCS` + `devlog/INDEX.md` 同步；提交见 `git log --grep T-1040` |

---

## 技术债处置记录滚动归档（2026-12-26 批次 264 滚动，原样移出 `TECH_DEBT.md`）

> 批次 264 新增「2026-12-26 批次 264」节后，保留最近 2 节（批次 264 / 批次 263）需移出批次 262 旧节；原文逐字未改、编号不变。

### 2026-12-26 批次 262（TD-307 消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-307 | 立项 T-1068 / T-1069 | 新增 `gui/src/viewer_session.rs` 单一 owner（`ViewState` + events/history/selection/interp/NMV 轨迹；epoch 前进先复位再喂帧）；`ControlPanel`/`DetectorHistory`/`ResultsPanel` 去 epoch 游标 + `route_event_to_panels` 过时载荷守卫；D1–D3 行为差异与验收见 `DEV_LOG.md` 批次 262；提交 `e957829` / `f90c1d0` / `76aa200`；GUI 333 passed、冒烟通过、gate 14/14 PASS；`sync_epoch|log_epoch|cur_epoch` 在 `gui/src` 零命中 |

---

## 技术债处置记录滚动归档（2026-12-26 批次 265 滚动，原样移出 `TECH_DEBT.md`）

> 批次 265 新增「2026-12-26 批次 265」节后，保留最近 2 节（批次 265 / 批次 264）需移出批次 263 旧节；原文逐字未改、编号不变。

### 2026-12-26 批次 263（TD-308 消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-308 | 立项 T-1070 / T-1072 / T-1071 | `gui/src/road_editor.rs` 私有网关 `commit_model(policy, op)`（`CommitPolicy` 穷举三轴：写前应用/写前守卫/写后刷新；`DirectOverwrite` 无条件重建命名表族）+ 模型 DTO 差分只刷新受影响表 + 全部模型写入点经网关 + B1 命令矩阵/源码掩码门禁；修复 T-1048 级联陈旧草稿类（A2 保存成功）；D1–D6 行为差异与验收见 `DEV_LOG.md` 批次 263；提交 `4fdd5a6` / `6c9617d` / `7ce30d7` / `ba3f985`；GUI 351 passed、冒烟通过、gate 14/14 PASS；残余 → TD-312 |

---

## 技术债处置记录滚动归档（2026-12-26 批次 266 滚动，原样移出 `TECH_DEBT.md`）

> 批次 266 新增「2026-12-26 批次 266」节后，保留最近 2 节（批次 266 / 批次 265）需移出批次 264 旧节；原文逐字未改、编号不变。

### 2026-12-26 批次 264（TD-309 消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-309 | 立项 T-1073 / T-1074 / T-1075 | 新增 `gui/src/road_editor/txn.rs`：`EditTransactions`/`run_edit(TxnTiming::{Immediate,Frame,Drag(DragSlot)}, label, op, message)` + `begin_frame`/`note_frame_mutation`/`end_frame`/`note_command_outcome` + 三 `DragSlot`；帧末合并从 `ui.rs` 移入 seam；UI/表族/画布单击/拖拽/几何写入全走 seam（T-1074 拆拖拽、T-1075 拆画布/几何）；undo 归 `EditorSession::push_undo`、persist 归 `mark_persist_pending`；D1（无行为 delta；F1a 几何成功清 error、帧内画布 Immediate 屏障为已声明归一化）；提交 `621987d`/`78a8849`/`92ccba2`/`d2bc1ae`；GUI 371 passed、冒烟通过、gate 14/14 PASS；残余 → TD-313 |

---

## 技术债处置记录滚动归档（2026-12-26 批次 267 滚动，原样移出 `TECH_DEBT.md`）

> 批次 267 新增「2026-12-26 批次 267」节后，保留最近 2 节（批次 267 / 批次 266）需移出批次 265 旧节；原文逐字未改、编号不变。

### 2026-12-26 批次 265（TD-310 消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-310 | 立项 T-1076 / T-1077 | 新增 `src/sim_round.rs` `SimRound { sim: Mutex<Simulator>, recorder: Mutex<ResultRecorder> }`：`step_and_record`（每步恰一次 record，锁序 sim→recorder）/`reset`（不同锁嵌套）/`replace_sim`（换内核+清账）/`export_results`（`result_api::dispatch("showSimulationResult")`）；`ServerState` 薄委托保持全部既有签名；GUI `WorkerCore` 持 `round: SimRound`，`advance_steps`/`load_network`/`reset`/`export_results` 经 owner；过期文档真实化 + A6 扫描含 `gui/src/controller.rs`；提交 `2255c02` / `3d7e733`；主库 1114+7、GUI 378 passed、冒烟通过、gate 14/14 PASS（G1 逐字节不变）；残余 → TD-314 / TD-315 |

---

## 技术债处置记录滚动归档（2026-12-26 批次 268 滚动，原样移出 `TECH_DEBT.md`）

> 批次 268 新增「2026-12-26 批次 268」节后，保留最近 2 节（批次 268 / 批次 267）需移出批次 266 旧节；原文逐字未改、编号不变。

### 2026-12-26 批次 266（TD-311 消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-311 | 立项 T-1078 | `src/signal.rs` 暴露 `pub fn light_of_char` 并新增 `Light::display_name`（red/yellow/green）；`src/sim/view.rs` 与 GUI `road_editor::phase_state_light`/`phase_state_light_kind` 消费同一映射；`gui/src/road_editor/ui.rs` 两份 RGB match 合并为 `light_color(Option<Light>)`；`src/sim.rs` 零 diff、G1 逐字节不变；提交 `d0c4f1a`；主库 1117+7、GUI 380 passed、冒烟通过、gate 14/14 PASS；残余 → TD-316 |

## 技术债处置记录滚动归档（2026-12-26 批次 270 滚动，原样移出 `TECH_DEBT.md`）

> 批次 270 登记评审立项后保留批次 270、268 两节。以下批次 267 原文逐字迁入，编号不变。

### 2026-12-26 批次 267（TD-312 消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-312 | 立项 T-1079 / T-1080 | `snapshot_families!` 生成 `TableFamily`（15 族，声明同源）；`DirectOverwrite`/`DraftRefresh::Families`/`refresh_family_drafts`/`refresh_topology_drafts` 改类型化族键；`CommitPolicy::DirectNone` 拆 `DirectRows`（15 行级写入点，网关按模型前后 DTO 差分回写变化字段、未变字段原文保留）/`DirectNoDraft`（连接器/应急 3 点）；删除 marker/update_car_route/pick volume 手工镜像；提交 `8f0dd5a` / `ee084ee`；GUI 380→386 passed、冒烟通过、gate 14/14 PASS；`src/sim.rs` 零 diff；残余观察（非阻断）见 DEV_LOG 批次 267 |

---

## 技术债处置记录滚动归档（2026-12-26 批次 270 第一批滚动，原样移出 `TECH_DEBT.md`）

> 批次 270 第一批登记消费结果后保留批次 270 第一批、270 立项两节。以下批次 268 原文逐字迁入，编号不变。

### 2026-12-26 批次 268（TD-315 / TD-316 消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-315 | 立项 T-1081 | `with_sim`/`with_recorder` 不可重入写入 I5 与文档；A6 不扫清单加 `gui/src/bench.rs`；`sim_mut`/`recorder_mut` 改 `#[cfg(test)] fn`（私有）+ GUI 测试访问器闭包化（`with_sim_for_test`/`with_recorder_for_test`，44 处调用迁移）；`result_api::show_simulation_result_output` + `SimRound::export_results -> String` 去掉不可达 Option 分支；新增 `direct_borrow_accessors_are_test_only` 门禁；提交 `d2b579e` + 评审修复 `50e7551`；API-SURFACE 3 项已声明；lib 1118、GUI 386、gate 14/14 PASS（HEAD bf1cf46；评审修复 50e7551 注释对齐） |
| TD-316 | 立项 T-1082 | `src/signal.rs` `Light::from_display_name`（按 `display_name` 反查）；`gui/src/signals.rs::light_color` 经 `Light` 类型映射调色板；`phase_state_preview` 移除上游 `link_index > 0` 过滤依赖并改 `checked_sub(1)`+`usize::try_from` 显式守卫；提交 `bf1cf46`；lib 1119、GUI 388、冒烟通过、gate 14/14 PASS（HEAD bf1cf46） |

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
