# TO-TICKETS 归档 —— 批次 199–167（2026-12-24）

> 自 `TO-TICKETS.md` 分卷而来（2026-12-24 体量整理；原文件 91,471 B 超 80 KB 提示阈值，按 `DOCUMENTATION_STANDARDS.md` §2.1 分卷；原节逐字搬移、编号不变）。
> 保留在 `TO-TICKETS.md` 的完整节 = 批次 218–200；折叠索引在 `TO-TICKETS.md`〈已完成归档〉末尾；批次 166–144 及更早见 `devlog/` 其它归档。

### 批次 199（2026-12-23）——T-949 阶段 5：逐族样板生成与测试面收敛

| 编号 | 标题 | 结果 |
|---|---|---|
| T-949R | 表族声明生成 `diff_lines` 逐族块 | `0dcac6e`（+336/−347，人写 683）；`[diff index/id/single/custom …]` 子句生成 `table_diff_lines`（14 族，`car_routes` 留手写、`car_inputs` 走 `[diff custom]`）；新增 pin 测试逐族锁确切文案（GUI 257→258）；3 变异全杀；gate 13/13。 |
| T-949S | 表族声明生成 `EditorSession` 字段与 open/restored/snapshot/restore | `cb39cf8`（+220/−435，人写 655）；`[model <访问器>]`（`car_routes` 带 `children`）生成 15 族字段与四方法逐族管道；GUI 258 零改动全绿；3 变异必红；gate 13/13。 |
| T-949T1 | 8 条新增表单草稿测试收敛为 1 条参数化表族测试 | `df18e9c`（+55/−340；`-w` 人写 345）；`new_form_draft_marks_dirty_and_undo_restores_text_for_every_generated_family` 8 例逐族 pin id/文本/字段访问器；GUI 251；2 变异必红；gate 13/13。 |
| T-949T2 | 4 条 list 族 roundtrip 测试收敛为 1 条参数化用例 | `25f3bb6`（+368/−396；`-w` 人写 612）；`list_family_table_edits_roundtrip_with_undo_diff_and_save` 4 例闭包保留全部断言点；GUI 248；2 变异必红；gate 13/13。 |
| T-949 | C1 表族 module 阶段 1–5（ADR-20 分期实施） | **阶段 5 收口，全五阶段交付完毕，本票关闭**（阶段 4 于批次 198 交付：T-949O `8d51ea1`、P `8a3c567`、Q1 `2de521c`、Q2 `43a96fa`、Q3 `ce3590e`）。 |

### 批次 198（2026-12-23）——T-949O–Q3 阶段 4：命令 / 会话 / UI 骨架生成

| 编号 | 标题 | 结果 |
|---|---|---|
| T-949O | `[cmd list/single/manual]` 生成命令变体/历史标签/分派 | `8d51ea1`；新增 `every_family_command_is_driveable_without_window`（GUI 256）。 |
| T-949P | 宏生成 `EditorSession` list 族增改删与 single 族增改 | `8a3c567`；保留 `remove_rsu`/`remove_trunk_line` 与车辆路径 3 方法手写。 |
| T-949Q1 | `[ui …]` 生成 4 个 list 族 UI 区 | `2de521c`（+246/−396 = 642）；`table_ui_flags_dispatch_every_generated_family`（GUI 257）。 |
| T-949Q2 | `[ui …]` 迁 transects/queue_counters/expected_speeds/ped_areas/ped_inputs | `43a96fa`（+72/−519 = 591）；测试扩到 9 族。 |
| T-949Q3 | `[ui …]` 迁 zebra_crossings/drone_routes + signal_timings 表体 | `ce3590e`（+41/−310 = 351）；12 个 list 族 UI 全生成（RSU/trunkLine/carRoutes 仍手写）。 |

### 批次 197（2026-12-23）——ADR-20 阶段 3

| 编号 | 标题 | 结果 |
|---|---|---|
| T-949K | 输入、行人等八族 | `5f8247a` 草稿声明生成行和会话字段 |
| T-949L | 其余八族 | `608834f` 保留几何、布尔和车辆路径子行语义 |
| T-949M | 快照声明与 v1 兼容 | `a54160b` 旧会话恢复、编辑与双栈回放通过 |
| T-949N | 只读属性反查 | `3b0b606` 十六族声明跨库校验，三处临时豁免已退役 |

### 批次 196（2026-12-23）——T-949I + T-949J

| 编号 | 标题 | 结果 |
|---|---|---|
| T-949I | `carRoutes`/`staticCarRoutes` 父子级联两族迁移 + 引擎第三次扩展 | 引擎增 `BoolOrFalse`、`SectionRow::LABEL`、`ChildSectionRow`/`ChildSectionTable`/`read_children`、宏 `shape: child_of` + `parent_default`；父编号变更级联 XML 与内存子视图、删父同步删子视图；`a08a46d`（+494/−371，机械 186，人写 663 行）；47 步差分 + 12 读容错新旧零差、highM 保存同哈希；gate 13/13。 |
| T-949J | `carRoutes`/`staticCarRoutes` 测试补充（golden 21 场景 + 4 条行为测试 + schema pin） | `302528a`（+914/−49，机械 +52/−47，人写 864 行）；21 场景 golden 逐字节（迁移前采集）+ schema pin 扩两族 + 4 条行为测试；7 条定向变异全杀；lib `network_edit` 96→101，全量 lib 980→985（总 988→993）；GUI 247 通过；`^warning:` 0；gate 13/13。 |

### 批次 195（2026-12-23）——T-949G + T-949H

| 编号 | 标题 | 结果 |
|---|---|---|
| T-949G | `pedInfos/*` 嵌套三族（`pedAreas`/`pedInputs`/`zebraCrossings`）声明式迁移 + 引擎第二次扩展 | 三族读写由声明驱动；引擎增嵌套段 `under`、`remove_guard` 删除前钩子、按族 `ctx` 上下文（TD-255 消费）与 `TrimmedText` 口径；`2de6c6c`（+539/−473，机械 186，人写约 826 行）；6 条变异全杀。 |
| T-949H | `pedInfos/*` 嵌套三族测试补充（golden 18 场景 + 5 条行为测试） | `ed810ac`（+799/−3，机械 12，人写 790 行）；18 场景 golden 逐字节 + 行为测试 5 条；lib `network_edit` 90→96，全量 lib 974→980（总 982→988）。 |

### 批次 194（2026-12-23）——T-949F

| 编号 | 标题 | 结果 |
|---|---|---|
| T-949F | RSU 与非机动车输入迁移、TD-256 修复 | 两族读写由声明驱动，主 RSU 的选择、更新、删除、接任统一按同名序号定位。 |

### 批次 193（2026-12-23）——T-949E

| 编号 | 标题 | 结果 |
|---|---|---|
| T-949E | 车辆输入、采集点、信号配时迁移 | 三族声明驱动读写，保留末行删段、车辆输入首错顺序及独立配时严格导入。 |

### 批次 192（2026-12-23）——T-949D

| 编号 | 标题 | 结果 |
|---|---|---|
| T-949D | 断面与绿化带读写迁移 | 两族共用 SectionTable，点列与坐标原串分开处理。 |

### 批次 191（2026-12-23）——T-949C：`queueCounter` + `expectedSpeed` 声明式迁移（全自动档）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-949C | 阶段 2 继续：两族读路径 + 增删改 + `ValidateCtx` 进引擎 | `88758dd` | `table_family.rs`：`ValidateCtx { routes, lanes }`、`RootTable`/`SectionTable` `validate` 扩参、两族 `declare_table_family!` 单声明（6/15 属性）、2 个校验器迁入；`network_edit.rs` 删 6 手写读/写 + 2 `validate_*`，8 个公开 CRUD 改走 `SectionTable`；golden 12 场景 + schema 4 族 + 删除非首行 ×2 + add 上下文；lib 961→966（总 969→974）；`^warning:` 0 |
| review-191 | 期末四轴（review-191，固定点 `e6b91e6`） | 文档修复 commit | 需修 Recommended（零 Critical）：① `CODE_WIKI.md` §1 补 `table_family` 4 族 + `ValidateCtx` 叙述（已修）；2 Architecture Nit：`ValidateCtx` 能力面偏宽 → **TD-255**；嵌套族需第二次引擎扩展 → ADR-20 阶段 2 补注。Falsify 137 条旧/新差分逐字一致；M1–M4 评审复跑全杀 |
| 说明 | 证据在 `.scratch/b191-20261223/`（spec / issues / golden 迁移前采集 / evidence `T-949C.md` / verify 脚本；本机，不入库）；`gate --full` 13/13 PASS；G1 逐字节；`Cargo.*`/`LS_*` 零 diff | — | 改动面仅 `src/network_edit.rs`、`src/network_edit/table_family.rs`、`reference/adr.md`、`CODE_WIKI.md`+`wiki/test-list.md`（机械标记）+ 文档修复 |

### 批次 190（2026-12-23）——两族写路径试点

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-949B | 阶段 2 写路径试点 + TD-252 | `e6b91e6` | trunkLine / droneRoute 增删改由声明绑定，统一读写定位，保留失败回滚及差量校验。 |

### 批次 189（2026-12-23）——TECH_DEBT 滚动清理 + TD-250 折回消费（全自动档）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| （清理） | TECH_DEBT 处置记录滚动清理（11 节 → 2 节） | —（文档，不入库） | 更早 9 节先原样归档到 `.scratch/tech-debt-archive-20261223.md` 再移出；清出机制第 3 条更正（`TECH_DEBT.md` 不在 git 历史内，「归档由 git 历史承担」不成立） |
| T-950A | TD-250：路网保存前拒绝 XML 1.0 非法字符（判据单源 + 读侧分层） | `1356f3b` | `network_doc`：`is_legal_xml_char`/`first_illegal_xml_char` 判据单源；`NetworkDoc::save_to` 写盘前守卫（点名元素+属性/文本，临时文件创建前拒）；`from_text` 对不可编辑节点（文本/CDATA/注释）读侧即拒；`network_edit::validate_xml_text` 改共用；渲染层 `to_xml`/`encode` 保持无错；ADR-21；lib 952→959（+7 条净增，总 960→967） |
| review-250 | 轻量只读复核（需修 Recommended 3 条） | 同上（未另提交） | ① 边界测试盲区（U+FFFE/U+FFFF + 合法非 BMP）→ 补边界测试；② M2 杀伤数重测更正（2→5）；③ 注释/文本/CDATA 不可修死锁 → 读侧即拒。另 Nit 5（元素名/属性名分支零覆盖）补测试；Nit 4（结构面）记 TD-254。6 条变异全杀并还原（哈希相同） |
| 说明 | 证据在 `.scratch/`（另行记录）；`gate --full` 13/13 PASS；G1 逐字节；`Cargo.*` 零 diff | — | 改动面仅 `src/network_doc.rs`、`src/network_edit.rs`、`reference/adr.md`、`PROJECT_REFERENCE.md`、`CODE_WIKI.md`+`wiki/test-list.md`（机械标记） |

### 批次 188（2026-12-23）——T-949 阶段 1：表族 module 试点（全自动档）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-949A | T-949 阶段 1：`droneRoute` + `trunkLine` 声明式读路径试点 | `9ad948f` | 新建 `src/network_edit/table_family.rs`（398 行）：`AttrKind`/`AttrDecl`/`TableRow` + 引擎 `read_root_last`/`read_sectioned`/`row_element`/`apply_row_attrs` + `declare_table_family!`（每族一次声明）；删 6 个逐族私有函数、5 处调用点改走引擎；golden 7 场景逐字节 + schema 钉死 + 7 条引擎自测；lib 941→950；`^warning:` 0 |
| review-188 | 期末四轴（review-949a）+ 修复轮 2 | `17770b1` | 评审「需修 Recommended，无 Critical」，3 条全修：① 族形态收窄到类型层（`RootLastRow`/`SectionRow` marker trait，错配 ⇒ `E0277`，删 `FamilyShape`/`SHAPE`/`section_name()`）；② `Text` 不 trim 回归断言（`.trim()` 变异实测红）；③ highM 字节验收 hermetic 可重跑（冻结副本 `src/network_edit/testdata/` + `include_str!`）；顺带删 `apply_row_attrs` Middle Man、`allow(dead_code)` 补退役条件、`CODE_WIKI.md` §1 补职责；lib 950→952（总 958→960） |
| 说明 | 证据在 `.scratch/td246-stage1-20261223/`（spec / issues / golden 迁移前采集 / evidence / review-949a 报告；本机，不入库） | — | 仅 `src/network_edit.rs`、新建 `src/network_edit/table_family.rs`、`src/network_edit/testdata/*.xml`、`CODE_WIKI.md`+`wiki/test-list.md` 标记区；`src/sim.rs`/`network_doc.rs`/`gui/**`/`Cargo.*` 零改动；G1 逐字节；`LS_*` 39 不变 |
| 说明-2 | `gate --full` **13/13 PASS**；`runs/highM_decoded.xml` 保存产物 15,753 B / `7CDFF854…` 与迁移前逐字节相同、`validate_saved_network` Ok；主树三道 pre-commit 绿 | — | — |

### 批次 187（2026-12-22）——技术债候选区 TD-239–249 消费（全自动）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-943 | TD-240 + TD-241：trunkLine 删除原子性 + 同名表段多副本拒绝 | `c45e248` | `src/network_edit.rs`：`remove_trunk_line` 改「副本重读成功再落盘」+ `#[cfg(test)] doc_mut` 不可达分支测试；`from_doc` 新增 `reject_duplicate_sections`（16 个已知顶层表段，`trunkLine` 按设计除外），旧重复段守卫测试改写为解析期拒绝；`network_edit` 62→63 绿 |
| T-944 | TD-244 + TD-245：拖拽会话统一 + 标记里程上界 | `2657368` | `gui/src/road_editor.rs`：私有 `DragSession`（两套拖拽四字段→两个会话）+ `canvas_drag_active()`；`move_car_route_marker` 按 `RouteEdit::length` 上界校验；`app.rs` 互斥改调编辑器单点；GUI 242→244 绿；变异 2 条杀死 |
| T-946 | TD-239：droneRoute 更新放行既有校验错误（单族试点） | `176ef26` | `src/network_edit.rs`：`tolerate_preexisting(旧行校验, 新行校验)`（同一错误串放行、新错误拒绝）接入 `update_drone_route`；新增 4 断言测试；变异「总是放行」杀死；其余表族保留既有严格写侧（`expected_speed` 测试锁定） |
| T-945 | TD-247：setRsuSpeedLimit 校验收进主库 seam | `2090043` | `src/sim/vsl.rs`：`rsu_set_speed_limit(&mut Simulator, rsu_id, Option<f64>) -> String` + `RSU_SET_SPEED_FAIL_PREFIX`（唯一 owner），`sim.rs` 重导出；`legacy_api` 与 `gui/src/control.rs` 改 adapter；新增 seam 测试；变异「删 VSL 判定」杀死 |
| T-948 | TD-249：画布准入收口 + 右键优先级进编辑器 | `0e30124` | `RoadEditor::edits_net(path)` 替换 `app.rs` 五处重复守卫；新增 `CanvasRightClick` 枚举 + `canvas_right_click()`（选线 > 标记删除 > 新增 RSU）+ `canvas_add_rsu_at_pointer`；GUI 244→245 绿；变异「交换优先级」杀死 |
| T-947 | TD-246 立项 + ADR-20（C1 表族 module 分期） | 收尾提交 | `reference/adr.md` ADR-20（seam、阶段 1–5 与每期验收、例外 > 3 族回 Grilling 的证伪面）+ `PROJECT_REFERENCE.md` §6 索引；本票**只落 ADR**，实现另立活跃票 **T-949**（audit-187 指出旧文案把 T-947/T-949 写反，已更正） |
| review-187 | 期末四轴修复（Recommended 4 条 + Nit 2 条） | `dc38786` | TD-245 上界改「首车道中心线」（初版误用 `RouteEdit::geom`，被 audit-187 用直角双车道 20 vs 21.8796 反例证伪，`daea302` 再修为 `marker_bound`）；TD-239 改**逐字段校验**（一行两个既有错误时只修一个不再死锁）；TD-241 补 `<pedInfos>` 嵌套段重复检测；TD-249 增 `RemoveMarkerThenAddRsu` + 标记续拖门；测试 +2，2 条定向变异杀死 |
| audit-187 | 独立复核（5 处不成立）与修复 | `daea302` | ① TD-243 关闭理由常量/计数错误、未否证单调 revision ⇒ 重开候选；② TD-245 上界与渲染不同源 ⇒ `move_car_route_marker(..., max_location)` + `marker_bound(&StaticView)`；③ TD-249 标记续拖门包住续拖（次帧提前 end）⇒ `marker_drag_allowed`；④ TD-239 全族外推无据 ⇒ 措辞收窄为「未验证」；⑤ T-947/T-949 写反、批次提交数 8 非 7 ⇒ 已更正。新增 GUI 测试 1 条，变异 2 条杀死 |
| 说明-2 | 独立复核结论：`gate --only g1,doc_sync,switches,deps` 4/4 PASS；主库 949 / GUI 247 全绿；G1 逐字节；`Cargo.*` 零 diff。未覆盖：未重跑全程 `gate --full`、未做窗口级 GUI 冒烟（评审侧声明） | — | — |
| 说明 | 证据在 `.scratch/td-consume-20261222/`（本机，不入库） | — | 仅 `src/network_edit.rs`、`src/sim/vsl.rs`、`src/sim.rs`、`src/legacy_api.rs`、`gui/src/{road_editor,app,control}.rs` + 文档；`src/sim.rs` 默认路径零行为变化；G1 逐字节；`Cargo.*`、`LS_*` 零改动 |

### 批次 186（2026-12-22）——拓扑交互决策文档（不写码）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-942 | 拓扑交互决策文档 | 收尾提交 | `research/gui-topology-decision.md`：原版事实（`RouteCreateController`/`RouteEventsUtils.delRoute`/`NodeMouseAction`/`ConnectorEventUtils`）、本实现现状、引用面表、推荐方案（`add_route` / `remove_route(DeletePolicy)` 默认阻断+显式级联 / `move_node_linked` / rd-ramp 维持只读保留）、推荐分期 4 票、G1 影响评估、开放问题 5 条；未立项、不写码 |

### 批次 185（2026-12-22）——画布交互增强（T-941A）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-941A/1 | 画布车辆路径标记拖拽/删除 + 右键新增 RSU（road_editor API） | `7d862fe` | `gui/src/road_editor.rs`（+824）：`CarRouteMarkerRef`、`pick_car_route_marker`（12px 最近、同距全局父优先）、`begin/move/end_car_route_marker_drag`（合并一步撤销、失败回滚、同值 no-op）、`remove_car_route_marker`（走 `apply_command`）、`canvas_add_rsu_at`（`RSU_1`/1/200/enabled、`road_no=None` 回落首路段、已存在拒绝）、两个 UI 开关（默认关、不入快照）+ 折叠区复选框 + 测试 |
| T-941A/2 | app 接线（右键分派 + 拖拽互斥） | `b8e3e06`（review-185 修复 `d1cf3ce`） | `gui/src/app.rs`（+278/−12）：`car_route_drag`、`canvas_car_route_click` 右键优先级「画布选线 > 标记删除 > 新增 RSU」、不同源提示、`canvas_ui` 标记拖拽分支（`press_origin` 打靶、`pick_road_location(…,24)` 重落位）与平移/几何拖拽互斥；GUI 233→242（review-185：同值不置脏、跨父同距父优先、右键分派注释） |
| 说明 | 证据在 `.scratch/canvas-interactions-20261222/`（本机，不入库） | — | 仅 `gui/src/road_editor.rs` + `gui/src/app.rs` + 文档；`src/`、`Cargo.*`、`LS_*` 零改动；G1 逐字节；不做画布框选/绘制、行人仿真开关 |

### 批次 184（2026-12-22）——编辑器会话整栈持久化（T-940A–C）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-940A/1 | 编辑器会话持久化文件层 `editor_session.json` | `651ec04` | `gui/src/editor_persist.rs`（新建，+211）：`SESSION_VERSION = 1`、`PERSIST_FILE_NAME`、`session_path()`（`prefs::config_dir()` 下）、自实现 `fnv1a64_hex`/`file_fingerprint`（FNV-1a 64，非 `std` SipHash）、`read_session`（缺失 ⇒ `Ok(None)`；坏 JSON / 非对象 / 版本不符 ⇒ 中文 `Err`）、`write_session`（临时文件+rename 原子写，失败清临时文件）、`remove_session`（幂等）；`gui/src/lib.rs` 挂模块；4 条测试 |
| T-940A/2 | 编辑器快照 JSON 编解码（18 类行逐字段） | `22454b0` | `gui/src/road_editor.rs`：`EditorSnapshot::to_json`/`from_json` 逐字段编解码（String→字符串、i32/f64→数字、bool→布尔、`RouteRow.geom`→`format_geom` 文本）+ 模型 XML（`NetworkDoc::encode()` 保留 base64/明文包装）+ `draft_dirty` + `new_*` 表单；严格解码（缺字段/类型错/模型 XML 坏 ⇒ `Err`）；往返保真测试 |
| T-940B | `RoadEditor` 持久化/恢复 API + app 接线 | `0183eda` | `gui/src/road_editor.rs` + `gui/src/app.rs`：`persist_to`/`restore_from`/`persist_default`/`restore_default`/`flush_persistence(now)`/`flush_persistence_now`、`RestoreOutcome::{None, Restored{undo,redo}, Discarded(reason)}`、`model_dirty` 顶层键 + `EditorSession::restored_dirty`（`dirty()` 三值之或，`save()`/`save_as()` 后清零）、变更标记点全表；app 启动恢复 + 帧末防抖 flush + 关闭/退出强制 flush；GUI 217→229 |
| T-940C | 批次 184 收尾：Discard 删盘修复 + ADR-19 文档 / 门禁 / 推送 | `3d6e7e8`（修复）+ `b00f6e5`（文档）+ `8f3368f`（review-184 修复） | 代码修复 `fix(gui): Discard+ExitApp 删除已落盘的编辑会话快照`（`gui/src/road_editor.rs`，+132/−8）：`resolve_close(Discard)` + `ExitApp` 删 `<config_dir>/editor_session.json` 并清 `persist_pending`/`persist_due_since`，删除失败只记 `self.error`；新测试 `discard_on_exit_removes_persisted_session`、`discard_on_hide_panel_also_drops_persisted_session`（GUI 229→231）；review-184 修复（`8f3368f`，+83/−15）：删 4 处多余 `allow(dead_code)`、`discarded_with_cleanup` 记录删除失败、防抖 max-wait 2.0 s + 2 条测试（GUI 231→233）；文档：`reference/adr.md` ADR-19、`PROJECT_REFERENCE.md` §6、`CODE_WIKI.md` §1、`README.md`、`TO-TICKETS.md`、`DEV_LOG.md`、`devlog/*`；`TO-TICKETS.md` 超 100 KB 硬顶 ⇒ 按 §2.1 分卷批次 166–144 到 `devlog/2026-12-tickets-batches166-144.md` |
| 说明 | 证据在 `.scratch/undo-persist-20261222/`（本机，不入库）；规格 `spec.md` / 共识 `consensus.md` | — | 仅 `gui/src/` 与文档；`src/`、`Cargo.toml`/`Cargo.lock`/`gui/Cargo.toml`、`LS_*` 零改动；G1 逐字节不变 |

### 批次 183（2026-12-22）——trunkLine / droneRoutes 编辑（T-939A–C）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-939A | 主库干线/无人机航线编辑模型 + 测试 | `20ab888` | `src/network_edit.rs`：`TrunkLineEdit` 6 字段（`<root>` 直接子元素 `<trunkLine>`，多条时最后一条生效、删除后前一条接任）+ `DroneRouteEdit` 8 字段（`<droneRoutes><droneRoute>`）；`trunk_line()`/`add/update/remove_trunk_line`、`drone_routes()`/`add/update/remove_drone_route`；校验 trunkNo!=0、trunkName 合法 XML 文本；drone 的 startTime>=0、endTime>=startTime、dno 唯一正整数、speed/height 有限非负、字符串合法 XML 文本；未知属性/子节点保留、失败不改模型/dirty；新测试 `trunk_line_view_update_add_remove_and_validation`、`trunk_line_reads_missing_and_rejects_bad_attrs`、`drone_routes_view_update_add_remove_and_validation`、`drone_routes_reads_missing_section_defaults_and_rejects_bad_attrs`；主库 tests 941→945（lib 933→937） |
| T-939B | GUI 干线/无人机航线折叠表 + 测试 | `704a6d2`（review-183 修复 `072b643`） | `gui/src/road_editor.rs`：`TrunkLineRow`/`DroneRouteRow` 草稿 + `EditorSnapshot`/`EditorSession` 四字段 + `EditorCommand::{AddTrunkLine,UpdateTrunkLine,RemoveTrunkLine,AddDroneRoute,UpdateDroneRoute,RemoveDroneRoute}` + 折叠区「干线（trunkLine）」「无人机航线（droneRoutes）」+ 草稿标脏/关闭确认 + `diff_lines` 六种变更行 + `history_label` 6 变体；新测试 `trunk_line_and_drone_routes_table_edits_with_undo_diff_and_save`、`drone_route_new_form_draft_marks_dirty_and_undo_restores_text`、`trunk_line_diff_reports_add_after_remove`（review-183 补）；TD-238 守卫纳入两表既有行 + 新增表单；GUI 214→217 |
| T-939C | 批次 183 收尾文档 / 门禁 / 推送 | 收尾提交 | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（§四 B 行 + §八 行）、`CODE_WIKI.md`、`TECH_DEBT.md`（新增 TD-239–242）、`TO-TICKETS.md`、`DEV_LOG.md`、`devlog/*`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-183 见证据 |
| 说明 | 证据在 `.scratch/remaining-roadmap-20261222/`（本机，不入库） | — | 仅 `src/network_edit.rs` + `gui/src/road_editor.rs` + 文档；`src/network.rs`/`src/sim.rs`/`Cargo.*`/`LS_*` 未动；原版依据 `TrunkLineService`/`DroneRouteService` |

### 批次 182（2026-12-22）——斑马线编辑（T-938A–C）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-938A | 主库斑马线编辑模型 + 测试 | `513b10e`（review-182 修复 `05a238b`） | `src/network_edit.rs`：`ZebraCrossingEdit` 9 字段；`zebra_crossings()`；`add/update/remove_zebra_crossing`（嵌套 `<pedInfos>/<zebraCrossings>`；未知属性/子节点保留；空可选字符串写回移除属性；删空按层移除）；校验 id>0 唯一、roadNo 存在、nodeId>=0、area1Id/area2Id 非 0 引用存在行人区、connectedAreas 空或逗号分隔正整数引用存在行人区、文本控制字符；失败不改模型/dirty；新测试 `zebra_crossing_view_update_add_remove_and_validation`、`zebra_crossing_reads_missing_section_defaults_and_rejects_bad_attrs`；主库 tests 939→941（lib 931→933） |
| T-938B | GUI 斑马线折叠表 + 测试 | `7907a6a` | `gui/src/road_editor.rs`：`ZebraRow` 草稿 + `EditorSnapshot.zebra_crossings/new_zebra` + `EditorCommand::{AddZebraCrossing,UpdateZebraCrossing,RemoveZebraCrossing}` + 折叠区「斑马线（zebraCrossings）」（9 字段，应用/删除/新增）+ 草稿标脏/关闭确认 + `diff_lines` 斑马线 新增/删除/修改 + `history_label` 3 变体；新测试 `zebra_crossing_table_edits_with_undo_diff_and_save`、`zebra_new_form_draft_marks_dirty_and_undo_restores_text`，TD-238 守卫纳入斑马线既有行；GUI 212→214 |
| T-938C | 批次 182 收尾文档 / 门禁 | `0430e49` | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（行人行 + §八 剩余项裁决）、`CODE_WIKI.md`、`TO-TICKETS.md`、`DEV_LOG.md`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-182 见证据 |
| 说明 | 证据在 `.scratch/zebra-crossings-20261222/`（本机，不入库） | — | 仅 `src/network_edit.rs` + `gui/src/road_editor.rs` + 文档；`src/network.rs`/`src/sim.rs`/`Cargo.*`/`LS_*` 未动 |

### 批次 181（2026-12-22）——行人区/行人输入编辑（T-937A–C）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-937A | 主库行人区/行人输入编辑模型 + 测试 | `ed4cdef`（review-181 修复 `399c29b`） | `src/network_edit.rs`：`PedAreaEdit { id, length, x, y }`、`PedInputEdit { area_id, node_id, start_time, end_time, volume }`；嵌套段 helper（`nested_section`/`nested_section_mut`/`ensure_nested_section`/`remove_nested_child_preserving_unknown`，未知子节点/属性保留、删空按层移除）；`ped_areas()/ped_inputs()`；`add/update/remove_ped_area` 与 `add/update/remove_ped_input`（area id>0 唯一、length 有限>0、x/y 有限；input areaId 引用存在 area、nodeId>=0、startTime>=0、endTime>=startTime、volume>=0；失败不改模型/dirty）；读取缺省（area length/x/y 缺省 0、pedInput nodeId 缺省 0）；新测试 `ped_area_and_input_view_update_add_remove_and_validation`、`ped_infos_missing_sections_defaults_and_empty_removal`；主库 tests 937→939（lib 929→931） |
| T-937B | GUI 行人区/行人输入折叠表 + 测试 | `9bd84bd`（review-181 修复 `399c29b`） | `gui/src/road_editor.rs`：`PedAreaRow`/`PedInputRow` 草稿 + `EditorSnapshot.ped_areas/ped_inputs/new_ped_area/new_ped_input` + `EditorCommand::{AddPedArea,UpdatePedArea,RemovePedArea,AddPedInput,UpdatePedInput,RemovePedInput}` + 折叠区「行人区（pedAreas）」「行人输入（pedInputs）」+ 草稿标脏/关闭确认 + `diff_lines` 行人区/行人输入 新增/删除/修改 + `history_label` 覆盖；新测试 `ped_area_and_input_table_edits_with_undo_diff_and_save`、`ped_area_new_form_draft_marks_dirty_and_undo_restores_text`，TD-238 守卫纳入两表既有行；GUI 210→212 |
| T-937C | 批次 181 收尾文档 / 门禁 | 收尾提交 | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（行人行）、`CODE_WIKI.md`、`TO-TICKETS.md`、`DEV_LOG.md`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-181 见证据 |
| 说明 | 证据在 `.scratch/ped-infos-20261222/`（本机，不入库） | — | 仅 `src/network_edit.rs` + `gui/src/road_editor.rs` + 文档；`src/network.rs`/`src/sim.rs`/`Cargo.*`/`LS_*` 未动；zebraCrossings 另批 |

### 批次 180（2026-12-22）——路段搜索与几何吸附（T-936A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-936A | 编辑器路段搜索 + 几何吸附 + 测试 | `bd34eb7`（review-180 修复 `13e6226`） | `gui/src/road_editor.rs`：`EditorSession.route_search: String`（UI 状态，不入快照）+ `route_matches_query(row, query)`（空/空白匹配全部；编号十进制子串或名称不区分大小写包含）；几何区「选中路段」ComboBox 按搜索框过滤 + 「搜索」输入框 + 「吸附控制点」复选框（`geometry_snap` 默认 true）；`snap_geometry_point(dragged_index, x, y, tolerance)`（全部路段控制点取容差内最近点，排除被拖点自身，同路段其它点/其它路段点可吸附；关闭/非有限/容差≤0/无命中原样返回）；`RoadEditor::snap_geometry_point` 委托；`gui/src/app.rs` 画布拖拽按 `12px / camera.scale` 容差先吸附再 `move_geometry_point`；新测试 `route_search_matches_id_or_name`、`geometry_snap_to_nearest_point_and_toggle`、`geometry_snap_tolerance_uses_12px_and_rejects_bad_scale`；GUI 207→210 |
| T-936B | 批次 180 收尾文档 / 门禁 | 收尾提交 | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（D 行）、`TO-TICKETS.md`、`DEV_LOG.md`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-180 见证据 |
| 说明 | 证据在 `.scratch/editor-snap-search-20261222/`（本机，不入库） | — | 仅 `gui/src/{road_editor,app}.rs` + 文档；主库 937 不变；不改 schema/G1 |

### 批次 179（2026-12-22）——历史记录菜单（T-935A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-935A | 编辑器操作历史 + 顶栏历史记录菜单 + 测试 | `f621d2a`（review-179 修复 `08d6487`） | `gui/src/road_editor.rs`：`RoadEditor.history: Vec<String>`（最新在前、上限 200）+ `history()/clear_history()`；`EditorCommand::history_label()` 覆盖全部变体中文标签；`apply_command` 外层仅在 `mutated`（或撤销/重做成功）时记录、`apply_command_inner` 原逻辑；顺带把 `update_nmv/car_input/capture_point/signal_timing/car_route` 的 `[index]` 改为 `.get(index)` 越界 Err（原 `UpdateNmv(99)` 会 panic）；`gui/src/app.rs` 顶栏「历史记录」菜单（列表 ScrollArea + 「清空记录」+ 空态「暂无记录」）；新测试 `history_records_mutations_undo_redo_and_clears`（失败不记/成功记「新增 RSU」/撤销「撤销」/重做「重做」/清空/上限 200 截断）；GUI 206→207 |
| T-935B | 批次 179 收尾文档 / 门禁 | 收尾提交 | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（历史记录行）、`TO-TICKETS.md`、`DEV_LOG.md`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-179 见证据 |
| 说明 | 证据在 `.scratch/history-menu-20261222/`（本机，不入库） | — | 仅 `gui/src/{road_editor,app}.rs` + 文档；主库 937 不变；不改 schema/G1 |

### 批次 178（2026-12-22）——期望速度编辑（T-934A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-934A | 主库期望速度编辑模型 + GUI 折叠表 + 测试 | `72efe6f`（review-178 修复 `73393c3`） | `src/network_edit.rs`：`ExpectedSpeedEdit`（15 字段）；`expected_speeds()/add_expected_speed/update_expected_speed/remove_expected_speed/validate_expected_speed/read_expected_speeds`（id/startTime/endTime/roadNo/laneNo/esNo/nodeId 必填整数、location 有限数缺省 0、esName/esDistribution1..6 缺省空；`remove_section_child_preserving_unknown`；未知属性/子节点保留；校验 id>0 唯一、esNo>0 唯一、roadNo 存在、车道 road/lane 存在、nodeId>=0、startTime>=0、endTime>=startTime、location 有限非负、7 个文本合法，失败不改模型）；`gui/src/road_editor.rs`：`ExpectedSpeedRow` 草稿 + `EditorSnapshot.expected_speeds/new_expected_speed` + `EditorCommand::{AddExpectedSpeed,UpdateExpectedSpeed,RemoveExpectedSpeed}` + 折叠区「期望速度（expectedSpeeds）」（15 字段，应用/删除/新增）+ 草稿标脏/关闭确认 + `diff_lines` 期望速度 新增/删除/修改；新测试主库 `expected_speed_view_update_add_remove_and_validation`、`expected_speed_reads_missing_section_defaults_and_rejects_bad_attrs`，GUI `expected_speed_table_edits_with_undo_diff_and_save`、`expected_speed_new_form_draft_marks_dirty_and_undo_restores_text`，TD-238 守卫纳入期望速度既有行；主库 tests 935→937（lib 927→929）、GUI 204→206 |
| T-934B | 批次 178 收尾文档 / 门禁 | 收尾提交 | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（其他 XML 段行）、`CODE_WIKI.md`、`TO-TICKETS.md`、`DEV_LOG.md`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-178 见证据 |
| 说明 | 证据在 `.scratch/expected-speed-20261222/`（本机，不入库） | — | 仅 `src/network_edit.rs` + `gui/src/road_editor.rs` + 文档；`src/network.rs`/`src/sim.rs`/`Cargo.*`/`LS_*` 未动 |

### 批次 177（2026-12-22）——排队计数器编辑（T-933A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-933A | 主库排队计数器编辑模型 + GUI 折叠表 + 测试 | `c4cf436`（review-177 修复 `2f0a43d`） | `src/network_edit.rs`：`QueueCounterEdit { id, road_no, qc_no, qc_name, location, node_id }`；`queue_counters()/add_queue_counter/update_queue_counter/remove_queue_counter/validate_queue_counter/read_queue_counters`（id/roadNo/qcNo/nodeId 必填整数、location 有限数缺省 0、qcName 缺省空；`remove_section_child_preserving_unknown`；未知属性/子节点保留；校验 id>0 唯一、qcNo>0 唯一、roadNo 存在、location 有限非负、nodeId>=0、名称合法，失败不改模型）；`gui/src/road_editor.rs`：`QueueCounterRow` 草稿 + `EditorSnapshot.queue_counters/new_queue_counter` + `EditorCommand::{AddQueueCounter,UpdateQueueCounter,RemoveQueueCounter}` + 折叠区「排队计数器（queueCounters）」（ID/路段/编号/名称/位置/路口，应用/删除/新增）+ 草稿标脏/关闭确认 + `diff_lines` 排队计数器 新增/删除/修改；新测试主库 `queue_counter_view_update_add_remove_and_validation`、`queue_counter_reads_missing_section_defaults_and_rejects_bad_attrs`，GUI `queue_counter_table_edits_with_undo_diff_and_save`、`queue_counter_new_form_draft_marks_dirty_and_undo_restores_text`，TD-238 守卫纳入排队计数器既有行；主库 tests 933→935（lib 925→927）、GUI 202→204 |
| T-933B | 批次 177 收尾文档 / 门禁 | 收尾提交 | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（其他 XML 段行）、`CODE_WIKI.md`、`TO-TICKETS.md`、`DEV_LOG.md`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-177 见证据 |
| 说明 | 证据在 `.scratch/queue-counter-20261222/`（本机，不入库） | — | 仅 `src/network_edit.rs` + `gui/src/road_editor.rs` + 文档；`src/network.rs`/`src/sim.rs`/`Cargo.*`/`LS_*` 未动 |

### 批次 176（2026-12-22）——断面编辑（T-932A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-932A | 主库断面编辑模型 + GUI 断面折叠表 + 测试 | `1c03170`（review-176 修复 `ae2fe06`） | `src/network_edit.rs`：`TransectEdit { road_no, transect_no, transect_name, location, coordinates, section_index }`；`transects()/add_transect/update_transect/remove_transect/validate_transect/read_transects`（roadNo/transectNo/sectionIndex 必填整数、location 有限数缺省 0、transectName/coordinates 缺省空；`remove_section_child_preserving_unknown`；未知属性/子节点保留；校验 transectNo>0 唯一、roadNo 存在、location 有限非负、sectionIndex>=0、文本合法，失败不改模型）；`gui/src/road_editor.rs`：`TransectRow` 草稿 + `EditorSnapshot.transects/new_transect` + `EditorCommand::{AddTransect,UpdateTransect,RemoveTransect}` + 折叠区「断面（transects）」（路段号/编号/名称/位置/坐标/段索引，应用/删除/新增）+ 草稿标脏/关闭确认 + `diff_lines` 断面 新增/删除/修改；新测试主库 `transect_view_update_add_remove_and_validation`、`transect_reads_missing_section_defaults_and_rejects_bad_attrs`，GUI `transect_table_edits_with_undo_diff_and_save`、`transect_new_form_draft_marks_dirty_and_undo_restores_text`，TD-238 守卫纳入断面既有行；主库 tests 931→933（lib 923→925）、GUI 200→202 |
| T-932B | 批次 176 收尾文档 / 门禁 | 收尾提交 | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（断面行）、`CODE_WIKI.md`、`TO-TICKETS.md`、`DEV_LOG.md`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-176 见证据 |
| 说明 | 证据在 `.scratch/transect-20261222/`（本机，不入库） | — | 仅 `src/network_edit.rs` + `gui/src/road_editor.rs` + 文档；`src/network.rs`/`src/sim.rs`/`Cargo.*`/`LS_*` 未动 |

### 批次 175（2026-12-22）——绿化带编辑（T-931A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-931A | 主库绿化带编辑模型 + GUI 绿化带折叠表 + 测试 | `f103325`（review-175 修复 `99ccfe2`） | `src/network_edit.rs`：`GreenbeltEdit { num, geom: Vec<RoutePoint>, greenbelt_width }`；`greenbelts()/add_greenbelt/update_greenbelt/remove_greenbelt/validate_greenbelt/read_greenbelts`（`num` 必填、`geom` 复用 `parse_geom_points`、`greenbeltWidth` 缺省 0；`remove_section_child_preserving_unknown`；未知属性/子节点保留；校验 num>0 唯一、geom ≥2 有限点总长>0、宽度有限>0，失败不改模型）；`parse_geom_points` 核心抽 `pub parse_geom_text`、`format_geom` 改 pub、`validate_geom_points` 委托 `validate_geom_points_labeled`（既有文案不变）；`gui/src/road_editor.rs`：`GreenbeltRow` 草稿 + `EditorSnapshot.greenbelts/new_greenbelt` + `EditorCommand::{AddGreenbelt,UpdateGreenbelt,RemoveGreenbelt}` + 折叠区「绿化带（greenbelts）」（编号/宽度/几何文本，应用/删除/新增）+ 草稿标脏/关闭确认 + `diff_lines` 绿化带 新增/删除/修改；新测试主库 `greenbelt_view_update_add_remove_and_validation`、`greenbelt_reads_missing_section_and_rejects_bad_attrs`，GUI `greenbelt_table_edits_with_undo_diff_and_save`、`greenbelt_new_form_draft_marks_dirty_and_undo_restores_text`，TD-238 守卫纳入绿化带既有行；主库 tests 929→931（lib 921→923）、GUI 198→200 |
| T-931B | 批次 175 收尾文档 / 门禁 | 收尾提交 | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（绿化带行）、`CODE_WIKI.md`、`TO-TICKETS.md`、`DEV_LOG.md`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-175 见证据 |
| 说明 | 证据在 `.scratch/greenbelt-20261222/`（本机，不入库） | — | 仅 `src/network_edit.rs` + `gui/src/road_editor.rs` + 文档；`src/network.rs`/`src/sim.rs`/`Cargo.*`/`LS_*` 未动 |

### 批次 174（2026-12-22）——左下角数据列表（T-930A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-930A | 数据列表模块 + 底部页签接线 + 测试 | `7c17926`（review-174 修复 `f9da324`） | 新 `gui/src/data_list.rs`：`BottomTab { Events, Objects }`、`DataRow { section, id, summary, target }`、`data_rows(static, frame)`（分组 路段→车道→连接器→节点→信号→RSU→采集点→车辆；target 映射 路段/车道→Road、节点仅在有相位时 Signal、连接器 None、RSU/CapturePoint/Vehicle；采集点摘要带当前秒检测器值，无帧/无检测器 → 0 辆 / —）、`data_list_ui`（分组标题带条数、可选行 `selectable_label` 高亮、不可选行 `label`、空表提示）；`gui/src/app.rs` 底部面板页签「事件 / 路网对象」（默认事件），`apply_data_list_click` 写 `Selection` 联动检查器；`lib.rs` 增 `pub mod data_list`；新测试 `data_rows_lists_objects_from_static_and_frame`、`data_list_ui_renders_headlessly`、`data_list_ui_click_returns_target_and_selection_paints_background`、`bottom_tabs_default_events_and_objects_tab_selects_from_data_list`；GUI 194→198 |
| T-930B | 批次 174 收尾文档 / 门禁 | 收尾提交 | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（C 行）、`TO-TICKETS.md`、`DEV_LOG.md`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-174 见证据 |
| 说明 | 证据在 `.scratch/data-list-20261222/`（本机，不入库） | — | 仅 `gui/src/{data_list,app,lib}.rs`；主库 929 不变；不改 schema/G1 |

### 批次 173（2026-12-22）——结果分析自动刷新（T-929A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-929A | 结果分析自动刷新（打开/结束）+ 纯函数测试 | `49448f0`（review-173 修复 `a950019`） | `gui/src/app.rs`：`should_auto_refresh_results(was_finished, now_finished, results_visible)`（`!was_finished && now_finished && results_visible`）；`drain_events` 在状态由未结束→已结束且结果面板可见时发 `SimCommand::RefreshResults`（Reset/LoadNetwork 的 true→false 不触发、已结束后不重复）；`toggle_results_panel()` 打开面板时发一次（关闭不发）；测试 `auto_refresh_requires_finished_transition_and_visible_results` + headless 集成测试 `results_auto_refresh_on_panel_open_and_on_end_time`（极小 end_time=0.1 路网：打开面板/到达结束快照到达、关闭不刷新）；GUI 192→194 |
| T-929B | 批次 173 收尾文档 / 门禁 | 收尾提交 | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（D 行）、`TO-TICKETS.md`、`DEV_LOG.md`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-173 见证据 |
| 说明 | 证据在 `.scratch/results-refresh-20261222/`（本机，不入库） | — | 仅 `gui/src/app.rs`；不自动弹面板、不自动写文件（#42 保持）；主库 929 不变 |

### 批次 172（2026-12-22）——检查器扩展（A9；T-928A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-928A | 检查器五类目标拾取/报告/UI + 测试 | `9a0c6bc`（review-172 修复 `679a9f1`） | `gui/src/inspect.rs`：`Target { Vehicle, Road, Signal, Rsu, CapturePoint }`、`Selection` 存 `Option<Target>`（`selected()` 仍只回车辆 id、新增 `target()`）、`distance_to_polyline`、`pick_target`（车辆 → 信号节点 → 采集点 → 路段 → RSU，容差含半车道宽/圆内，平距按 `(dist, id)` 打破）、`InspectorReport` 枚举（Vehicle/Road 车道摘要/Signal 相位 + 运行期灯色/Rsu/CapturePoint 检测器值 join）、`inspector_report(&Target, static, frame) -> Option<..>`、`inspector_ui` 五分支；`render.rs` 抽 `rsu_anchor_world` 供 `draw_rsu` 与拾取共用；`app.rs` 点击改 `pick_target`（允许无帧选静态对象）、检查器走 `target()`；新测试 `distance_to_polyline_measures_segments_and_rejects_degenerate`、`pick_target_prefers_vehicle_signal_road_capture_and_rsu`（含半宽/圆外/平距 tie）、`inspector_report_for_road_signal_rsu_and_capture_point`、扩展既有 3 条（含 UI 运行期/检测器 Some 分支）；GUI 189→192 |
| T-928B | 批次 172 收尾文档 / 门禁 | 收尾提交 | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（A9 ✅）、`TO-TICKETS.md`、`DEV_LOG.md`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-172 见证据 |
| 说明 | 证据在 `.scratch/inspector-20261222/`（本机，不入库） | — | 仅 `gui/src/{inspect,render,app}.rs`；`src/`/`Cargo.*`/`LS_*`/G1 未动；主库 929 不变 |

### 批次 171（2026-12-22）——路口编号（A7；T-927A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-927A | 主库 `road_nodes` + `NodeView.position` + schema 6 + ADR-18 + GUI 路口编号 | `089797f`（review-171 修复 `599f179`） | `src/network.rs`：`Network.road_nodes: HashMap<edge,(upNodeId,downNodeId)>`（`handle_route` 有效路段分支解析，`Road` 结构未动）；`src/sim/view.rs`：`NodeView.position: Option<[f64;2]>` 按原版 `NodeUI.showNo`（`rd_endpoint_exclusions` 逐条复刻三分支守卫；`downNodeId == num` 取末点否则 `upNodeId == num` 取首点；按 edge 排序累加；无命中/非有限 ⇒ None）；`VIEW_SCHEMA_VERSION` 5→6（提交说明含 `API-SURFACE:`）；ADR-18、`PROJECT_REFERENCE` §6、`wiki/modules`、`CODE_WIKI` 同步；`view/tests.rs` 新测试 `node_views_carry_positions_from_route_endpoints_excluding_rd_connectors`（解析+rd 排除+冲突守卫+缺失/NaN → None）、旧 schema 字面量 1..=5、绑定表 `derived` 增 `position`；GUI `render.rs`：`LayerOptions.node_numbers`（默认 false）、`draw_labels` 三元组、`OverlayStats.node_labels`、新测试 `draw_labels_draws_node_numbers_and_skips_missing_or_non_finite`；`app.rs` 菜单「显示路口编号」；`controller/tests.rs` schema 断言 5→6；主库 tests 928→929（lib 920→921）、GUI 188→189 |
| T-927B | 批次 171 收尾文档 / 门禁 | 收尾提交 | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（A7 ✅）、`TO-TICKETS.md`、`DEV_LOG.md`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-171 见证据 |
| 说明 | 证据在 `.scratch/node-labels-20261222/`（本机，不入库） | — | `src/network.rs` 仅增量字段/解析；`src/sim.rs`/`Cargo.*`/`LS_*` 未动；G1 逐字节 |

### 批次 170（2026-12-22）——RSU 静态编辑（T-926A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-926A | 主库 RSU 编辑模型 + GUI RSU 折叠表 + 测试 | `24f9915`（review-170 修复 `667a7ad`） | `src/network_edit.rs`：`RsuEdit`（七字段）+ `rsu()`/`add_rsu`/`update_rsu`/`remove_rsu`/`validate_rsu`/`read_rsu`/`apply_rsu_attrs`（最后一条有效 `<rsu>`，读取口径对齐 `Network::handle_rsu`，`rsuName/rsuNo/location="[x,y]"/radius/roadNo/status`，未知属性与其他 `<rsu>` 保留；空名/非法 XML 字符/编号/有限数/半径/路段校验，失败不改模型；删除保留段内未知子节点并重读剩余主 RSU）；`gui/src/road_editor.rs`：`RsuRow` 草稿 + `EditorSnapshot.rsu/new_rsu` + `EditorCommand::{AddRsu,UpdateRsu,RemoveRsu}` + 折叠区「RSU（rsus）」+ 草稿标脏/关闭确认 + `diff_lines` RSU 新增/删除/修改；新测试主库 3 条（读取/保留未知属性/校验/删除段/新增/重复新增/写盘回读、缺省坏值回落、多 RSU 最后有效与未知子节点保留）、GUI 3 条（修改/撤销重做/保存回读/删除/新增/重复拒绝；新增表单草稿标脏与撤销恢复；TD-238 守卫纳入 RSU 既有行）；主库 tests 925→928（lib 917→920）、GUI 186→188 |
| T-926B | 批次 170 收尾文档 / 门禁 | 收尾提交 | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（RSU 行 ✅）、`CODE_WIKI.md`、`TO-TICKETS.md`、`DEV_LOG.md`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-170 见证据 |
| 说明 | 证据在 `.scratch/rsu-edit-20261222/`（本机，不入库） | — | 仅 `src/network_edit.rs` + `gui/src/road_editor.rs` + 文档；`src/sim.rs`/`src/network.rs`/`Cargo.*`/`LS_*` 未动 |

### 批次 169（2026-12-22）——高倍速（A8；T-925A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-925A | 高倍速 60x + 批量步进调度 + 测试 | `7e9ba2e`（review-169 修复 `f982d27`） | `gui/src/controller.rs`：`MAX_SPEED` 16→60、`MIN_FRAME_INTERVAL_SECS=0.016`、`MAX_STEPS_PER_TICK=64`、`step_interval_secs`/`steps_due` 纯函数、`WorkerCore::advance_steps(n)`（不构建帧）+ `step_batch(n)`（推进+构建一帧；seq 每步 +1、recorder 每步记账、到 `end_time` 即停）；worker 主循环 `next_step` 截止 + 批量补步 + `next_frame` 帧节流（仅上限截断才重置 deadline 保留残差；Pause 补发同 seq 帧）；`interp.rs` 跳号帧仍可外推、`frame_interval` 下限 16 ms；`gui/src/app.rs` `SPEED_CHOICES` 扩为 `[0.5,1,2,4,8,10,20,30,60]`；新测试 `high_speed_choices_and_steps_due_math`、`step_batch_steps_n_times_builds_one_frame_and_stops_at_end_time`、`worker_high_speed_batches_steps_without_per_step_frames`（60x 600 ms：seq≥120、存在 seq 跨度>1、帧率≤80 fps、Pause 同 seq 帧）；GUI 183→186 |
| T-925B | 批次 169 收尾文档 / 门禁 | 收尾提交 | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（A8 ✅）、`TO-TICKETS.md`、`DEV_LOG.md`；`gate --full` 13/13 PASS；G1 不变；review-169 见证据 |
| 说明 | 证据在 `.scratch/high-speed-20261222/`（本机，不入库） | — | 仅 `gui/src/{controller,app}.rs`；`src/`/`Cargo.*`/`LS_*` 未动；主库 tests 925 不变 |

### 批次 168（2026-12-22）——检测器实时值上屏（A4；T-924A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-924A | 主库 `DetectorView` 当前秒值 + schema 5 + ADR-17 + GUI 绘制与测试 | `ca491bc`（review-168 修复 `a2a5934`） | `src/sim/view.rs`：`DetectorView` 增 `vehicle_num: i32`（`num_at(self.time.round())`）与 `average_speed: Option<f64>`（`avg_at`，无样本 None），`VIEW_SCHEMA_VERSION` 4→5（提交说明含 `API-SURFACE:`）；ADR-17、`PROJECT_REFERENCE.md` §6、`wiki/modules.md`、`CODE_WIKI.md` 同步；`view/tests.rs` 新测试 `frame_detector_views_carry_the_current_second_values`（有/无样本、`time_step≠0` 仍取 `time` 整秒桶、换秒清零、逐字段等于内核）、旧 schema 字面量 1/2/3/4、绑定表 derived 增两字段；GUI `render::draw_detector_values`（`"{n}辆 {v:.1}m/s"` / `"{n}辆 —"`、随 `capture_points` 图层、`OverlayStats.detector_values_drawn/skipped`）+ 新测试（`Shape::Text` 逐字断言/按 id 匹配/图层开关）、`controller/tests.rs` schema 断言 4→5；主库 tests 924→925（lib 916→917）、GUI 182→183 |
| T-924B | 批次 168 收尾文档 / 证据 / 门禁 / 发布包 | `a2a5934`（随 review-168 修复提交） | `README.md`、`research/gui-gap-and-roadmap-2026-12-21.md`（A4 ✅）、`TO-TICKETS.md`、`TECH_DEBT.md`（TD-233 复核关闭，候选区清零）、`DEV_LOG.md`、`wiki/test-list.md`；`gate --full` 13/13 PASS；G1 不变；review-168 见证据 |
| 说明 | 证据在 `.scratch/detector-live-20261222/`（本机，不入库） | — | `LS_*` 39、`Cargo.*` 零 diff、`src/sim.rs` SHA256 不变；TD-233 按原版不落盘裁决（不立项） |

### 批次 167（2026-12-22）——TD-238 既有编辑表草稿守卫（T-923A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-923A | 四张编辑表草稿 `.changed()` → `draft_dirty` + 测试 | `485ec85`（review-167 修复 `19b1b1f`） | `gui/src/road_editor.rs`：NMV / 车辆输入 / 数据采集点 / 信号配时四张表（已有行 + 新增行）文本输入 `.changed()` 置 `draft_table_changed`，帧末 `session.draft_dirty = true; mutated = true`（推撤销快照）；显式 `egui::Id::unique(("road_editor_*", row, field))`；`EditorSnapshot` 纳入 `new_*` 表单草稿与 `new_connector`；新增 `table_draft_edits_mark_dirty_and_guard_close`（headless `Event::Text` 覆四张表已有行+新增行 8 case + Cancel/撤销重做）；GUI release/debug 182 通过 |
| T-923B | 批次 167 收尾文档 / 门禁 | 收尾提交 | `README.md`、`TECH_DEBT.md`（TD-238 复核关闭 + 处置记录）、`TO-TICKETS.md`、`DEV_LOG.md`；`gate --full` 13/13 PASS；G1 不变；review-167 见证据 |
| 说明 | 证据在 `.scratch/td238-20261222/`（本机，不入库） | — | 候选区 2→1（TD-233 留）；主库 tests 924 不变；GUI 181→182 |

