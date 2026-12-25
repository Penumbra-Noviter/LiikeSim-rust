# TO-TICKETS 归档 —— 批次 166–144（2026-12-22）

> 自 `TO-TICKETS.md` 分卷而来（2026-12-22 批次 184 收尾，原 `TO-TICKETS.md` 超 100 KB 硬顶
> ⇒ 按 `DOCUMENTATION_STANDARDS.md` §2.1 分卷；原节逐字搬移、编号不变）。
> 保留在 `TO-TICKETS.md` 的完整节 = 批次 184/183/182/181/180/179（最近 6 批）；
> 批次 143 及更早的单行索引仍留在 `TO-TICKETS.md` 的「历史归档索引」表。

### 批次 166（2026-12-22）——NMV 上屏（P1-5；T-922A–B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-922A | 主库 `FrameView.nmv` 投影 + schema v4 + ADR-16 + GUI NMV 图层实现与测试 | `7459736`（review-166 修复 `28ea76a`） | `src/sim/view.rs`：`VIEW_SCHEMA_VERSION` 3→4、新增 `NmvView`（`id`/`x`/`y`/`angle`(度)/`speed`/`type_id`/`external_controlled`，`deny_unknown_fields`）、`FrameView.nmv: Vec<NmvView>`、`view_frame` 只读投影 `NmvRuntime::agents()` 按 id 升序、无运行时/无个体空表；`src/sim/view/tests.rs` 新增投影/只读 2 测试、旧 schema 字面量 1/2/3、JSON 夹具补 `nmv`、`SOURCE_FIELD_BINDINGS` 增 `NmvAgent → NmvView`（`physics` ignored）18 条/17 DTO；GUI `render.rs` 新增 `LayerOptions.nmv`（默认 true）/`OverlayStats.nmv_drawn`/`nmv_skipped`/`draw_nmv`（圆点 + 朝向短线、外部个体外圈、非有限 skipped）/`draw_overlays` 接线/新测试，`app.rs` 菜单「非机动车（NMV）」，其余 GUI 字面量与 schema 断言同步；`reference/adr.md` ADR-16、`PROJECT_REFERENCE.md` §6、`wiki/modules.md` 同步；+419/−48；提交说明含 `API-SURFACE: VIEW_SCHEMA_VERSION` 声明；review-166 修复 `28ea76a`（`nmv_tip_world` 纯函数 + 度→弧度可失败测试） |
| T-922B | 批次 166 收尾文档 / 证据 / 门禁 / 发布包 | `0351e8b` | `README.md`、`CODE_WIKI.md`、`research/gui-gap-and-roadmap-2026-12-21.md`、`TO-TICKETS.md`、`DEV_LOG.md`（分卷 165–163）、`devlog/INDEX.md`、`wiki/test-list.md`；review-166 结论落 `.scratch/nmv-view-20261222/evidence/`；GUI/headless 发布包重建并更新 release notes（GUI `1606f921…` / exe `8fd3e616…`，headless `cac630af…` / exe `410c6e1f…`）；`gate --full` 13/13 PASS（tests 924 / lib 916 / warnings 0）；G1 逐字节不变；工作区干净 |
| 说明 | 原计划三票（主库 / GUI / 收尾）；`FrameView` 新字段需同批改完 GUI 字面量且共用 `render.rs` ⇒ 合并为 T-922A（代码）+ T-922B（收尾）。证据在 `.scratch/nmv-view-20261222/`（本机，不入库） | — | 主库 tests 922→924（lib 914→916）；GUI release/debug 179→181；`LS_*` 39、依赖零 diff、`src/sim.rs` SHA256 不变；未做：NMV 类型分色/图例/检查器、TD-238、TD-233、画布删除/拖拽、高倍速 |

### 批次 165（2026-12-22）——车辆路径画布选线（P1-4 收尾；T-921A–D）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-921A | 主库 `RouteEdit.type_id` 只读字段与测试 | `bc56409` | `src/network_edit.rs` `RouteEdit` 新增只读 `pub type_id: i32`（`typeId` 缺省 0，不进入 `RouteUpdate`/写回）；新增 `reads_route_type_id_with_default_zero`（10/缺省 0/6；更新其它属性保留 typeId）；`network_edit::tests` 40→41；`CODE_WIKI.md` 同步 |
| T-921B | GUI 车辆路径画布选线实现（拾取/状态/叠加层/App 接线） | `038f0c7` | `gui/src/road_editor.rs` 增 `car_route_pick`/`car_route_pick_parent` UI 状态、`CanvasCarRouteState`/`CarRoutePickOutcome`、`set_car_route_picking`/`car_route_picking_enabled`/`canvas_car_route_state`/`reset_car_route_pick_start`/`canvas_pick_miss`/`canvas_pick_car_route`（起点/终点/typeId 6/8/9 拒绝、`location` 弧长、`nodeId` 来源、max+1、流量整数平均分配、失败 `EditorSnapshot` 回滚、一步撤销）；纯函数 `pick_road_location`（12 px 最近车道中心线→弧长）与 `draw_car_route_overlay`（品红/蓝跨路短线+圆点+CR/SR 标签、skipped 计数）；UI 复选框+状态提示；`gui/src/app.rs` `canvas_car_route_click`、右键/双击接线、编辑可见时绘制叠加层。实现行 +557/−2（测试拆至 T-921C 以满足 1000 行硬上限） |
| T-921C | GUI 车辆路径画布选线测试 | `ad016f5` | 7 条测试：拾取弧长/半径/多路段；起点→静态→流量 1→100/2→50-50/3→33-33-34、草稿同步、撤销/重做、保存重载；重分配中途失败回滚；typeId=6 起点/终点拒绝/坏输入/未命中/未启用/复位；表格父 1→5 活动父迁移、max+1 新父 6、删活跃父清空；叠加层 (2,1)/(0,0)；App headless GuiApp 右键命中/空白/禁用。GUI release/debug 169→176 |
| T-921D | 批次 165 收尾文档 / 证据 / 门禁 / 发布包 | `1238836` | `README.md`、`CODE_WIKI.md`、`research/gui-gap-and-roadmap-2026-12-21.md`、`TO-TICKETS.md`、`DEV_LOG.md`、`wiki/test-list.md` 同步；评审修复 `f5b4770`；`gate --full` 13/13 PASS（tests 922 / lib 914 / warnings 0）；GUI/headless 发布包重建并更新 release notes（GUI `2bc8e7ec…`、headless `50aea103…`）；G1 不变、工作区干净 |
| 说明 | 原计划 T-921B 单 commit 实测 +1049/−2 超 1000 行人写硬上限，按规则拆为 T-921B（实现）+ T-921C（测试）+ T-921D（文档）；证据在 `.scratch/gui-car-route-canvas-20261222/evidence/`（本机，不入库） | — | 主库 tests 921→922（lib 913→914）；GUI tests 169→176；`LS_*` 39、依赖零 diff；未做：NMV 上屏（P1-5，需产品确认+ADR）、画布删除/拖拽已有标记、TD-233/TD-238 |

### 批次 164（2026-12-21）——车辆路径编辑 P1-4（T-920A–C）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-920A | 主库车辆路径 DTO/CRUD/校验与测试 | `7d5c540` | `src/network_edit.rs` 新增 `CarRouteEdit`/`StaticCarRouteEdit` DTO、`car_routes()`/`static_car_routes(index)` 视图与 `add/update/remove_car_route`、`add/update/remove_static_car_route`；`carRouteNo` 全局唯一、同父 `staticCarRouteNo` 唯一、`static.carRouteNo==parent`、`roadNo`/`desRoadNo` 必须存在、`location` 有限非负、`nodeId>=0`、名称/类别 XML 卫生；父编号变更级联子编号；更新只改已知属性、未知属性/子元素/注释保留；删父清空段但保留未知子元素与同名后续段；失败原子不改文档/表/dirty；新增 6 条测试（含真实 `example_net_zl` 4 父×3 静态片段） |
| T-920B | GUI 车辆路径表与静态路径子表 | `0825961` | `gui/src/road_editor.rs` 新增 `CarRouteRow`/`StaticCarRouteRow` 草稿、`EditorSnapshot` 纳入 `car_routes`、六个 `EditorCommand` 经 `apply_table_command` 接线；UI 增加「车辆路径（carRoutes）」折叠区（父表 + 按父展开静态子表 + 新增行 + 相对流量合计/原版截断提示），草稿编辑置 `draft_dirty`/撤销快照；`diff_lines` 按编号匹配父/子路径；新增 3 条无头测试（状态机往返、真实展开渲染、删父不误报子行差异） |
| 评审修复 | 四轴审核（review-164）：1 🔴 + 6 🟡 + 3 💭 | `9a2bc1d` / `92bc03e` | 🔴 修正 `volume` 语义：真实样例 raw 值可 >100（32/178/34 等），原版读取按同父累计截断，本保序编辑器保留原值，校验只要求非负；补真实 4×3 样例测试与同名 `<carRoutes>` 段保留测试/修复；删除 helper 去重与注释归位；GUI 草稿编辑触发 `draft_dirty`、差异按编号匹配、补展开渲染测试与失败路径测试（重复编号/不存在路段） |
| T-920C | 批次 164 收尾文档 / 证据 / 门禁 | 随收尾提交 | `CODE_WIKI.md`/`README.md`/`research/gui-gap-and-roadmap-2026-12-21.md`/`wiki/test-list.md` 同步；`DEV_LOG.md` 新增批次 164；`TO-TICKETS.md` 归档；`gate --full` 13/13 PASS（tests 921 / lib 913）；G1 不变；工作区干净 |
| 说明 | 两张代码票各一 commit（`7d5c540`/`0825961`）+ 评审修复 `9a2bc1d`/`92bc03e`，收尾文档单独提交；证据在 `.scratch/gui-car-route-20261221/evidence/`（本机，不入库） | — | 主库 tests 915→921（lib 907→913）；GUI tests 166→169（release/debug 全绿）；`LS_*` 39、依赖零 diff；未做：画布点选路段序列（后置）、NMV 上屏（P1-5，未立项） |

### 批次 163（2026-12-21）——GUI 交付闭环：发布包 + 验证闭环 + 信号配时 XML I/O（T-919A–D）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-919A | GUI debug 测试 TexturesDelta 修复 + CI 双档 + 发布包归档冒烟 | `a94eb6d` | `gui/src/lib.rs` `run_ui_headless` 清空 `FullOutput.textures_delta`（22 处测试调用与 `bench.rs` 生产无头输出统一走 helper）、新增回归测试；CI `gui` job 增 debug 测试；`tools/gui_smoke_check.py` 增 `--archive <zip>`（安全解压/定位 `liikesim-gui.exe` 与 `sample/*.xml`、self-check 10→14→17）；debug/release GUI 166 全绿；真实窗口冒烟 + 归档模式 PASS |
| T-919B | GUI 独立发布包脚本与使用说明 | `51cdc57` | 新增 `scripts/package_gui_dist.ps1`（`dist\liikesim-gui-0.1.0-win64.zip`：exe/使用说明/OFL/样例路网/BUILD_INFO/SHA256SUMS，条目与哈希校验；不覆盖 headless 产物）、`scripts/gui_dist_usage.md`；`gui/src/lib.rs` 默认路网候选增加 exe 同目录 `sample/m4_with_dcp.xml` 回落（打包目录不带 `--net` 可开随包样例）+ 单测；README 打包段同步；干净解压验收 PASS |
| T-919C | 信号配时 XML 导入/导出（主库 + GUI 接线） | `c1ac97d` | 主库 `NetworkEditModel::export_signal_timing_xml` / `import_signal_timings_xml`（原版格式；明文/Base64/整份路网；6 必填 + pedPhaseState/offset 缺省；失败原子不改文档/表/dirty；真实样例 `tools/golden/timing_xml/example_timing_zl.xml` 8 条逐字段往返）；GUI 信号配时区「导入/导出配时 XML」路径输入 + 命令/撤销接线；主库 915（lib 907）、GUI 166 全绿；3 条定向变异全杀 |
| 评审修复 | 四轴审核 🟡/💭 全修 | `3ece0d9` | 复用 `network_doc::escape_attr`（换行/制表符字符引用）、真实样例 8 条全字段循环断言；GUI 导出拒绝覆盖已有文件/当前路网并改临时文件+重命名写入；self-check 补绝对路径/盘符/坏 zip（17 条）；`run_ui_headless` 去 `cfg(test)` 与 bench 复用；`gate --full` 13/13 PASS（人写 +149/−46） |
| T-919D | 批次 163 收尾文档 / 证据 / 门禁 | 随收尾提交 | `CODE_WIKI.md`/`README.md`/`research/gui-gap-and-roadmap-2026-12-21.md`/`wiki/test-list.md` 同步；`DEV_LOG.md` 新增批次 163 并滚动归档 162–157；`TO-TICKETS.md` 归档；`gate --full` 13/13 PASS；G1 不变；工作区干净 |
| 说明 | 三张代码票各一 commit（`a94eb6d`/`51cdc57`/`c1ac97d`）+ 评审修复 `3ece0d9`，收尾文档单独提交；证据在 `.scratch/gui-delivery-20261221/evidence/`（本机，不入库） | — | 主库 tests 911→915（lib 903→907）；GUI tests 163→166；`LS_*` 39、依赖零 diff；未做：P1-4 车辆路径编辑、P1-5 NMV 上屏（仍按路线前置未立项） |

### 批次 162（2026-12-21）——GUI 缺口调研 + 用户圈选 P0 四项落地（T-918A–D）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| — | GUI 缺口调研 | 随 `81d302f` 入库 | 对照原版 JavaFX（13 个左栏模块 / 顶栏菜单 / 右键菜单 / 20 个 FXML 对话框）与本仓 `gui/` 能力，产出 `research/gui-gap-and-roadmap-2026-12-21.md`（缺口矩阵 + P0/P1/P2）；经 `present_files` 交付；用户圈选 P0 批注「先做这几项」 |
| T-918A | 主库 `network_edit` 三 DTO：车辆输入/数据采集点/信号配时 | `999a1d9` | `CarInputEdit`(10 属性)/`CapturePointEdit`(6)/`SignalTimingEdit`(8) + getter + add/update/remove_* + `read_*`；写回保留嵌套 `<vehicleProperties>` 与未知属性；校验完整、失败不改文档；+5 测试（`network_edit` 25→30） |
| T-918C | GUI 路网编辑面板三张编辑表 | `db96539` | 车辆输入/采集点/信号配时三个折叠表（默认折叠），草稿行入快照与撤销栈，`diff_lines` 增差异，`EditorCommand` 三组命令复用于 `apply_table_command`；+1 测试（往返+精确 diff+Undo） |
| T-918B | GUI 画布叠加层补全 + 标注/比例尺 | `6245bdb` | `render.rs` `LayerOptions`/`OverlayStats`/`draw_overlays`：车道覆盖层着色、落石障碍物、行人点、RSU 覆盖圆、数据采集点菱形、路段编号与连接器灯位号标注、比例尺 10/20/50/100 m；+2 测试；路口编号因 `NodeView` 无坐标未做 |
| T-918D | 加密/解密对话框 + 最近文件/编辑历史落盘 + 菜单接线 | `2e41b5d` | 新增 `gui/src/netfile.rs`（标准 Base64，同目录 `-encrypt.xml`/`-decrypt.xml`，语义照 `XMLBinaryConverter`）、`gui/src/prefs.rs`（`prefs.json` 写应用配置目录、临时文件+rename、损坏回落、去重上限 8）；`app.rs` 顶栏「文件工具→加密/解密…」「图层/标注」菜单与防抖 0.8 s 落盘；+8 测试（netfile 5 + prefs 3） |
| 收尾 | 文档 / 门禁 | `81d302f` | `CODE_WIKI.md`、`README.md`、`wiki/test-list.md`、`research/gui-gap-and-roadmap-2026-12-21.md` 入库；`gate --full` 13/13 PASS；G1 `447232A8…` / 89,437,420 B 不变；`src/sim.rs` 零 diff |
| 说明 | 四张代码票 + 收尾文档各一 commit；故障/边界见 `DEV_LOG.md`〈批次 162〉 | — | 主库 tests 906→911（lib 898→903）；GUI tests 152→163；`LS_*` 39、依赖零 diff；未做（圈选外）：GUI 进 dist、CI 真实窗口 job、18 条 debug 失败排查 |

### 批次 161（2026-12-21）——TD-232 消费：NMV 完整复刻与 socket 绑定（T-917A–D）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-917A | NMV 路径与力模型底层 | `9b80f47` | 新增 crate 私有 `src/nmv_path.rs`：路线/曲线几何、`rdConnector` Bezier 半径拟合、`Segment`/`AgentPath`/`PhysicsState`/`Neighbor`、自驱+排斥+墙力（接触衰减/并行阻挡/避让目标）；5 条定向单测绿；`src/lib.rs` 声明 `mod nmv_path;` |
| T-917B | NMV 运行时完整复刻 | `6066547` | 重写 `src/nmv_runtime.rs`：多类型（Young/Middle/Old）生成与类型分布、固定种子 SplitMix64、跨路段路径推进与到点移除、跟驰/避让/墙力步进、外部 add/move/remove 即时生效、四属性查询/复位；7 条测试绿（含 XML 解析/跨路段/确定性） |
| T-917C | Simulator 持有 NMV 运行时 | `1d88921` | `Simulator` 新增 `nmv: Option<NmvRuntime>`，构造时按 `net.nmv_inputs` 绑定、`step` 内按 `dt` 推进，新增 `nmv()/nmv_mut()`；GUI `WorkerCore` 删除自有 `nmv` 字段改委托（加载/复位/步进不再重复绑定）；新增 Simulator 绑定/步进测试；GUI release lib 152 绿 |
| T-917D | socket nmv_api 绑定成功路径 | `5caf8f3` | `src/nmv_api.rs` 5 条命令：未绑定保持 #38；已绑定走原版成功/错误串——id 列表 JSON 字符串数组、单查属性子集 JSON（4 位小数）、add/move/remove 中文成功串并即时生效；整数 id 解析/不存在/重复/未知属性错误串；新增绑定成功/错误与校验顺序测试；空输入表未绑定测试与 `proto_smoke`/golden 保持绿 |
| 收尾 | 文档 / 证据 / 门禁 | 随本批收尾提交 | `CODE_WIKI.md`、`wiki/modules.md`、`wiki/socket-api.md`、`reference/known-differences.md` #38、`PROJECT_REFERENCE.md`、`README.md`、`research/gui-g4-road-editor-matrix.md`、`TECH_DEBT.md`（TD-232 复核关闭）、`TO-TICKETS.md`、`DEV_LOG.md` 同步；`gate --full` 13/13 PASS；G1 不变 |
| 说明 | 三张代码票 + socket 票一票一 commit，收尾文档单独提交；证据在 `.scratch/td232-nmv-replication/`（本机，不入库） | — | 主库 tests 898（lib 890 + main 7 + traj 1）不变（删 2 旧契约测试、增 2 绑定测试 + 新增模块测试）；GUI tests 152；`LS_*` 39、依赖零 diff；候选区剩余 TD-233 |

### 批次 160（2026-12-21）——消费架构审查候选 C2–C4：laneNum 单一引擎 / RoadEditor seam / 加载事务（T-916A–D）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-916A | TD-234：laneNum 四模式统一单一引擎 | `a0aa95f` | `src/network_edit.rs` 新增私有 `LaneConnectorPolicy::{BlockAny, DropOrdinary}`，四模式全部委托私有 `apply_lane_change`（统一校验/rd-ramp 保护/外侧与内侧增删/宽度和/普通连接器删除与车道号平移/`linkIndex` 重排/失败回滚），删除 `apply_inner_change`/`apply_inner_change_inner` 旧副本；新增统一引擎测试；2 条定向变异杀死并还原；`network_edit::tests` 25 绿、主库 898 全绿、`^warning:` 0；`CODE_WIKI`/`wiki/test-list` 机械标记同步 |
| T-916B | TD-235：RoadEditor command seam 与脏关闭确认收拢 | `c254c4e` | `gui/src/road_editor.rs` 新增私有 `EditorCommand`/`CommandOutcome` + `transact` 原子编辑；`ui` 按钮/快捷键/模态全部走 `apply_command`；关闭 seam（`EditorCloseIntent`/`Choice`/`Outcome` + `request_close`/`resolve_close`/`close_modal_ui`）迁入编辑器，`gui/src/app.rs` 删除自有意图字段与两方法改为消费结果；新增 2 条 seam 测试；2 条定向变异杀死；GUI release lib 148→150 |
| T-916C | TD-236：pending_load 收拢为加载事务 | `1708598` | `gui/src/app.rs` 新增 `LoadTransaction` 状态机替换 `pending_load` 字段；`GuiApp` 集中 `request_load`/`request_picker_load`/`complete_pending_load`/`fail_pending_load`/`abort_pending_load`/`reset_simulation`；drain/关闭保存/编辑器 reload/picker/reset 走统一入口；新增状态机单测 + 真实 worker app 级握手测试（成功切换/失败保留原路径/取消复位清事务）；2 条定向变异杀死；GUI release lib 150→152 |
| T-916D | 批次收尾：文档 / 证据 / 门禁 | `93f55c1` | `CODE_WIKI.md`、`TECH_DEBT.md`（TD-234/235/236 复核关闭 + 最旧 TD-172/173/174 滚出 + 处置记录）、`TO-TICKETS.md`、`DEV_LOG.md`、`.scratch/arch-consume-20261221/` 同步；`gate --full` 13/13 PASS；G1 不变；工作区干净 |
| 说明 | 三张代码票一票一 commit（`a0aa95f`/`c254c4e`/`1708598`），收尾文档单独提交；证据在 `.scratch/arch-consume-20261221/evidence/`（本机，不入库） | — | 主库 tests 898（lib 890 + main 7 + traj 1）不变于 T-916A 后；GUI tests 148→152；`LS_*` 39、依赖零 diff；候选区剩余 TD-232/233 |

### 批次 159（2026-12-21）——架构审查 C1 消费：ResultStats 周期分析单一 owner（T-915A–C）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-915A | 主库 `ResultStats` 周期分析单一 owner | 0327c44 | `src/result_stats.rs` 新增 `CycleBucket`/`CycleAnalytics` + `ResultStats::cycle_analytics(time)`（`buckets` 补零桶、`csv_texts` 统一 CSV）；旧 `cycle_delay_index_rows`/`cycle_stop_rows`/`delay_csv_text`/`stop_csv_text` 全委托唯一 `cycle_metrics`；主库 `result_stats::` 6 passed、lib 889 全绿；2 条定向变异（去 f32 舍入、`<`→`<=`）杀死并还原；`CODE_WIKI`/`wiki/test-list` 机械标记同步 |
| T-915B | GUI 快照消费统一 `CycleAnalytics` | 8e08107 | `gui/src/results.rs`：`ResultSnapshot` 删 `exit_records`/`stop_records`/`signal_cycles` 改携 `cycle_analytics`；`cycle_charts`/`cycle_csv_texts` 删本地分桶/CSV 拼接并委托主库；新增 `build_snapshot_wires_cycle_analytics_from_result_stats`；GUI release lib 148 passed（147+1）；2 条定向变异杀死并还原；净 −28 行 |
| T-915C | 批次收尾：文档 / 证据 / 门禁 | `acdaf8f` | `CODE_WIKI.md` 模块说明、`TECH_DEBT.md`（TD-237 复核关闭 + 最旧 TD-175 滚出 + 候选新增 TD-234/235/236 + 处置记录）、`TO-TICKETS.md`、`DEV_LOG.md`、`.scratch/arch-review-20261221/` 同步；`gate --full` 13/13 PASS；G1 不变；工作区干净 |
| 说明 | 两张代码票一票一 commit（`0327c44`/`8e08107`），收尾文档单独提交；审查报告在 `%TEMP%\architecture-review-20261221-0915.html`（不入库，候选与证据落盘） | — | 主库 tests 897 不变（lib 889 + main 7 + traj 1）；GUI tests 147→148；`LS_*` 39、依赖零 diff；未选 C2–C4 落 TD-234/235/236；无删除候选 |

### 批次 158（2026-12-21）——TD-228 + TD-229 消费：GUI 验证自动化（T-914A–D）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-914A | `--bench` 增加无窗 egui 布局与 tessellation 基准 | 743175a | `GuiApp` 抽出 `ui_content` + `new_headless`/`bench_frame`（`gui/src/app.rs`）；`bench.rs` 第二段用 `egui::Context::run_ui` 跑真实全界面并 `tessellate`，追加 `ui_egui_us p50/p95/p99/max/mean`、`ui_egui_shapes_mean`、`ui_egui_vertices_mean`（`steps` 上限 60 帧，5 帧预热）；GUI lib 147 测试全绿；变异「顶点数清零」被新断言杀死；默认路网实测 `ui_egui_us` p50≈116 µs / 3152 顶点；golden 路网可用；churn +115/−7 |
| T-914B | `tools/gui_smoke_check.py` 窗口冒烟自动检查器 | 1ae9b4b | 启动 `--smoke-seconds`、解析 `[smoke]`、Windows psapi WorkingSet 采样（`--warmup-seconds` 默认 2 s 跳过启动预热）、阈值判定 exit 0/1/2、`--json`、`--self-check` 10/10；遵守 `**no_window()`（`check_no_window.py` 14/14）；工具真跑 8 s/4x PASS（66.0 fps、WorkingSet min 108.18 / peak 109.34 / growth 1.16 MB）；CODE_WIKI §7 登记；churn +439 |
| T-914C | CI 新增 GUI job | 434dd4a | `.github/workflows/ci.yml` 增加 `gui` job（windows-latest）：GUI `cargo build --release --locked` + `cargo test --release --locked` + `--bench 30 --net tools/golden/m4_datacapture/m4_with_dcp.xml`；`repository-checks` 加 `gui_smoke_check.py --self-check`；YAML 解析校验通过；churn +22 |
| T-914D | 批次收尾：文档 / 门禁 / 证据 | 72b0266 | README、`research/gui-g0-3-decision.md`、TECH_DEBT（TD-228/229 复核关闭 + 最旧两行滚出）、TO-TICKETS、DEV_LOG、`.scratch/gui-verify-automation/` 同步；`gate --full` 13/13 PASS；G1 不变；工作区干净 |
| 说明 | 三张代码票一票一 commit（`743175a`/`1ae9b4b`/`434dd4a`），收尾文档单独提交；证据在 `.scratch/gui-verify-automation/`（本机，不入库） | — | 主库 tests 897 不变、GUI tests 147 不变（bench 断言加在原测试内）；`LS_*` 39、依赖零 diff；残留：GPU 上屏耗时/CI 真实窗口 job 仍由本地工具人工复验 |

### 批次 157（2026-12-21）——TD-230 消费：G3 相位/周期结果统计、图与周期 CSV（T-913A–D）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-913A | 只读结果统计观察者 `src/result_stats.rs` | 4dbca64 | 新模块 `ResultStats`：相位通行能力（1600 veh/h，图筛选 `黄灯 \|\| duration != 3`，车道利用系数按源码死分支恒 1.0）、相位延误/路口总延误、`edgeLaneDelayTimeList`、`exitTime`/`delayIndex`、`stopTimeList`；`ResultRecorder::record_step` 每步驱动、`clear()` 同步清；`protocol_next_conn` 只读入口；6 条单元测试；`src/sim.rs` 零 diff；churn 人写 997 ≤1000 |
| T-913B | 周期桶与两份周期 CSV 文本 | 66320ca | `signal_cycles`（节点 `signalTiming.duration` 之和）、`cycle_delay_index_rows`/`cycle_stop_rows`（桶 `[i,i+cycle)`，标签 `"{i+cycle}s"`）、`delay_csv_text`/`stop_csv_text`（表头逐字照抄 `SimResultUtilsV3.java:640,661` + CRLF）；socket 仍只写两文件（`proto_smoke` RS3）；churn 人写 145 |
| T-913C | GUI 相位/周期图与周期 CSV 导出 | 7315044 | `gui/src/results.rs` 快照扩字段 + 9 张全局图 + `cycle_charts`（路段/车道号>0 且有信号周期且 `floor(sim_time) ≥ 1` 时 3 张）+ `cycle_csv_texts`；`results_panel.rs` 两个输入框 + 「导出周期 CSV」写 `<millis>-simdelay.csv`/`<millis>-simStopTimes.csv` + 回执；`controller.rs` 传 `stats()`；GUI 145→147 全绿；churn 人写 549 ≤1000 |
| T-913D | 批次收尾：文档 / 门禁 / GUI 冒烟 / 证据 | 748d561 | README、`research/gui-g3-results-matrix.md`、`known-differences.md` #41、PROJECT_REFERENCE §4、CODE_WIKI 模块表、TECH_DEBT（TD-230 复核关闭 + TD-178 滚出）、TO-TICKETS、DEV_LOG、`.scratch/gui-g3-extra/` 同步；`gate --full` 13/13 PASS；G1 不变；GUI release build + 窗口冒烟通过；仓库干净 |
| 说明 | 三张代码票一票一 commit（`4dbca64`/`66320ca`/`7315044`），收尾文档单独提交；证据在 `.scratch/gui-g3-extra/`（本机，不入库） | — | 主库 lib 883→889（+6 result_stats）、GUI tests 145→147；`LS_*` 39、依赖零 diff；残留边界见 `known-differences.md` #41 |

### 批次 156（2026-12-21）——G4 第二段：车道数 / 节点 / 连接器重建（T-911A–F）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-911A | `laneNum` 外侧尾部增减、默认车道属性、`route.width=Σlane.width` 与 GUI 控制 | efca9ea | 主库 `set_lane_num`/`apply_lane_change`：文档副本上构造→回读替换；新车道按原版 `XMLUtils.createXML` 补齐 22 属性（`width=3.5`、`speed=30.0`、`adjacentNodeId=route.upNodeId`、`nodeId=route.downNodeId`、继承首车道 `direction`、字符串空串不写字面 `null`）；`update_lane(width)` 同步 `<route width>` = Σ 车道宽；被 connector/rdConnector/rampConnector 引用的尾部车道拒绝删除且零副作用；GUI 路段表「车道数」列 + ＋/－、`diff_lines` 报车道数与增删；主库测试 14→18、GUI 139→141；变异 M1（宽度默认值）/M2（引用检查边）杀死；churn +761/−31（人写 761 ≤1000） |
| T-911B | `<node x/y/z>` 元数据编辑 + GUI 节点表 | 65347d2 | 主库 `NodeEdit{num,x,y,z}`/`read_nodes`（`num` 重复报错）/`update_node_coords`（只改三属性、非有限拒绝、失败零副作用）；GUI 节点表 + 差异行（`节点 N x: 旧 → 新`）；代码注释与票面写明「`<node x/y/z>` 只是元数据，画布拖节点联动路段端点是额外产品扩展，不偷做」；主库测试 18→21、GUI 141→143；变异 M3（漏写 z）杀死；churn +349/−3 |
| T-911C | 连接器重建核心（DTO / 4 点 `shape` / `drawPath` 三支 `length` / 增删 / `linkIndex` 重排 / 保存校验） | b68db30 | 新增 `src/connector_geom.rs`（逐字复刻 `PolylineUtils.getCornerPoints`、`Route.getLanePoint`、`Connector.setPointsGeom`、`ConnectorEventUtils.drawPath`、`ConnectorUtils.getQuadCurveLength`、`Transformation.pointToString`）；`NetworkEditModel` 增 `ConnectorEdit`/`ConnectorKey`/`connector_shape_length`/`add_connector`（`linkIndex` = 同节点最大 +1）/`remove_connector`（同节点重排 1..n）/`rebuild_connectors`（先算全部再落地、幂等）/`validate_connector_refs`（接入 `save_and_validate`）；`RouteEdit` 增 `up_node_id`/`down_node_id`；默认路网 6 条真实连接器 `shape` 逐点与 `length` 均 ≤0.01 对拍；角度归一化到 `[-180,180]` 由 3:1→4:1 的 `30.07` 锚定；变异 M4（直线支端点）/M5（shape 点序）杀死；主库测试 21→22；churn +877/−2 |
| T-911D | GUI 连接器表 / 新增 / 删除 / 重建 + 允许删除被普通 connector 引用的尾部车道 | a7a00c3 | 主库 `set_lane_num_dropping_connectors`（裁减时删引用被裁车道的普通连接器并重排 `linkIndex`；rd/ramp 引用仍阻断；`restore_backup` 整体回滚）；GUI 连接器面板（表/单选/新增表单/删除选中/重建 shape+length）+ 连接器差异行（新增/修改/删除）；主库测试 22→23、GUI 143→144；变异 M6（跳过 `linkIndex` 重排）/M7（跳过连接器删除）杀死；churn +484/−9 |
| T-911E | 内侧 `laneNum` 增删与连接器车道号重映射 + GUI 模式选择 | 2c75b63 | `LaneChangeMode` 扩为四模式、`set_lane_num_mode` 单入口；内侧增在 `laneNo=1` 侧插入并整体平移既有车道号与普通连接器 `fromLane`/`toLane`，内侧减删 `1..=deata` 并平移其余，随后 `rebuild_connectors`；两处明确偏离写入注释（rd/ramp 引用该路段时拒绝；原版第 299 行 `removes.get(i)` 取错列表按意图实现）；GUI「内侧调整（laneNo 1 侧）」复选框；主库测试 23→24、GUI 144→145；变异 M8（不平移 `toLane`）/M9（不平移 `laneNo`）杀死；churn +502/−9 |
| T-911F | 批次收尾：文档 / 全量门禁 / GUI 测试与窗口冒烟 / 证据 | 本提交 | README、`research/gui-g4-road-editor-matrix.md`、DEV_LOG、TO-TICKETS、TECH_DEBT（TD-231 移入复核关闭）、SPEC、orchestration、`evidence/T-911.md` 同步；`gate --full` 13/13 PASS；G1 `447232A8…` / 89,437,420 B 不变；窗口 smoke 通过；仓库干净 |
| 说明 | 五张代码票一票一 commit（`efca9ea`/`65347d2`/`b68db30`/`a7a00c3`/`2c75b63`），收尾文档单独提交；证据在 `.scratch/gui-g4-editor/evidence/T-911A.md`–`T-911F.md`（本机，不入库） | — | 主库 `network_edit` 测试 14→24、GUI tests 139→145；`LS_*` 39 不变、依赖零 diff；TD-231 复核关闭，残留未立项项 = rd/ramp 几何重建、画布节点拖拽联动路段端点 |

### 批次 155（2026-12-21）——G4 编辑器体验补齐（T-912）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-912 | 编辑器体验补齐：撤销/重做、保存前差异对比、快捷键、脏关闭提示、最近文件 | e8c64a7 | GUI-only：`road_editor.rs` 快照撤销/重做（上限 100，拖拽合并一步，保存/另存为/重载/打开后清历史）、`diff_lines` 与保存前差异预览（确认才写盘）、Ctrl+Z/Y/Shift+Z/S 快捷键、内存最近编辑（去重/最新在前/上限 8）、脏状态重载/最近打开确认；`app.rs` 退出/收起面板脏确认（保存并继续/放弃/取消，保存失败不关闭）、画布拖拽 begin/end、`SyncLaneEmergency` 同步 worker；GUI tests 134→139；定向变异杀死；release 0 新 warning；窗口冒烟通过；`gate --full` 13/13 PASS；G1 不变；代码 churn +887/−65（人写 888 ≤1000） |
| 说明 | 文档收尾 `b0674fe`；证据在 `.scratch/gui-g4-editor/evidence/T-912.md`（本机，不入库） | — | 剩余候选 T-911（laneNum/节点移动/连接器重建）保留在 `TECH_DEBT.md` TD-231；gate 结果见 `DEV_LOG.md`〈批次 155〉 |

### 批次 154（2026-12-21）——G4 第二段第一刀：路段几何编辑（T-910A / T-910B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-910A | 主库路段几何编辑与校验（`RoutePoint`/`RouteUpdate.geom`/`RouteEdit.geom`，`geom` 写回并同步 `length`） | 1e9394c | `src/network_edit.rs` 增几何点解析/校验/格式化与写回：至少 2 点、坐标有限、折线二维总长 > 0；写回 `geom="[x,y,z;…]"` 同步 `length="折线总长"`；标量更新不触碰原文本；畸形 `geom` 在 `from_doc` 报错；主库 `network_edit` 测试 7→10；默认路径零影响 |
| T-910B | GUI 控制点编辑、画布拖拽预览与保存联动 | da2e293 | `gui/src/road_editor.rs` 增「路段几何（控制点）」面板（选路段、x/y/z 数值编辑、插入/删除点，保留至少 2 点）与 `pick_geometry_point`/`draw_geometry_overlay`/`geom_polyline_len`；`gui/src/app.rs` 画布覆盖层与 12 px 拾取拖拽（「地图拖拽控制点」开关，拖拽时不平移底图，切换路网清拖拽态）；仅 `geom_dirty` 保存才传 `RouteUpdate.geom`；GUI tests 131→134；release 0 新 warning；窗口冒烟通过 |
| 说明 | T-910 分 A/B 两 commit（主库 / GUI）；证据在 `.scratch/gui-g4-editor/evidence/`（本机，不入库） | — | 收尾文档提交见最终 HEAD；gate 结果见 `DEV_LOG.md`〈批次 154〉 |

### 批次 153（2026-12-21）——G4 路网编辑第一段收尾：GUI 编辑器面板、NMV 运行时绑定、应急车道语义与第二段规划（T-908C/D/E/F）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-908C | GUI 路网编辑面板 | a7e2a46 | 新增 `gui/src/road_editor.rs`：三表（路段/车道/NMV）编辑、脏标记、保存（`save_and_validate` 后 `LoadNetwork` 重载）、另存为、重新载入；非法字段阻断且磁盘不变；app 顶栏「路网编辑」左停靠面板；GUI tests 125→129；主库零改动 |
| T-908D | NMV 运行时绑定 | cb2ce25 | 新增 `src/nmv_runtime.rs`：输入表非空绑定、空表不绑定；复刻 `rebuildSchedule` 生成计划、推进、外部增移删与四属性查询；`Network.nmv_inputs` 解析 `<nonMotorizedVehInput>`；`WorkerCore` 加载/复位绑定并随步推进；socket `nmv_api` 保持 #38；主库 tests +5、GUI tests 129→131 |
| T-908E | 应急车道语义 | 000425b | `LaneState.emergency` + `Simulator::set_lane_emergency`；`lane_open` 拒绝应急出发/换出（目标选择按原版只看限行）；`LaneUpdate` 新增 `inputLeftLine/inputRightLine`、`RouteEdit.length`；GUI 车道表「应急」复选框按 `TollStationUtils` 写本车道/相邻车道线属性并下发 `SetLaneEmergency`；flag 不落盘；主库 tests +2、GUI tests +1 |
| T-908F | 收尾与第二段规划 | 见收尾提交 | 全量 `gate --full` 13/13 PASS、GUI tests 全绿、窗口冒烟通过；README/known-differences/`research/gui-g4-road-editor-matrix.md`/DEV_LOG/TECH_DEBT 更新；第二段拆为候选 TD-231..TD-233；修复 `LaneState.emergency` 的视图字段绑定 ignored 声明 |
| 说明 | 每票一 commit、各自定向测试/变异；证据在 `.scratch/gui-g4-editor/evidence/`（本机，不入库）；最终 HEAD 见收尾文档提交 | — | 最终收尾 gate 结果见 `DEV_LOG.md`〈批次 153〉 |

### 批次 152（2026-12-21）——GUI G0-3 决策门 + G4 第一段地基：窗口冒烟指标、保序 XML 文档模型、路网编辑 DTO 与 G4 分票计划

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-909 | G0-3 决策门：真实窗口可复现冒烟与决策 | 86c289f | 新增 `--smoke-seconds`/`--smoke-speed` 自动播放并输出 `[smoke]` 真实 UI 帧数/接受帧/仿真时刻/车辆数；实测 4x 20 s 67.6 fps、 WorkingSet 113.1→113.6 MB、`--bench 1000` 16,761 steps/s；`research/gui-g0-3-decision.md` 决策 Go 进入 G4 但先做无损文档地基；GUI tests 125 passed |
| T-908A | G4 地基：保序原始 XML 文档模型 | 9b41e22 | 新建 `src/network_doc.rs`：整树保序保留未知元素/属性/注释/文本/CDATA、明文/base64 自动识别与原包装写回、属性/元素查找、原子 `save_to`；默认路网往返单测；主库 tests 853→860；变异（丢注释）杀死；`src/network.rs` 仅 base64 模块补 `encode`，G1 不变 |
| T-908B | G4 地基：编辑 DTO、校验与 G4 矩阵计划 | 72df033 | 新建 `src/network_edit.rs`（`NetworkEditModel`/`RouteEdit`/`LaneEdit`/`NmvInputEdit`）：路段/车道标量更新、NMV 增删改、非法值不污染文档、`save_and_validate` 先临时文件经 `load_network` 验证再原子替换；主库 tests 860→867；变异（去 capacity 校验）杀死；新建 `research/gui-g4-road-editor-matrix.md` 与 `.scratch/gui-g4-editor/{SPEC,orchestration,issues}`（本地） |
| 说明 | 每票一 commit、定向变异先红后绿；证据在 `.scratch/gui-g4-editor/`（本机，不入库）；收尾 `gate --full` 13/13 PASS | — | 最终 HEAD 见收尾文档提交 |

> 批次 152 的动机、实测表、否证与后续票拆解（T-908C GUI 编辑器面板、T-908D NMV 运行时绑定待决策、T-908E 应急车道、T-908F 收尾）见 `DEV_LOG.md`〈批次 152〉、`research/gui-g0-3-decision.md` 与 `research/gui-g4-road-editor-matrix.md`。

### 批次 151（2026-12-21）——GUI G3 结果分析与导出：字段/口径矩阵 + `ResultRecorder`/`result_api` CSV 导出 + 六类图与 SVG/PNG 导出（T-907 拆 5 票，主库零改动）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-907A | G3 字段/口径矩阵 + SPEC | 846c17e | 新建 `research/gui-g3-results-matrix.md`（原版 `showAll` 8 图/4 文件 vs 主库现有只读面；缺统计不伪造；v1 六类图口径）；+74 |
| T-907B | 结果 recorder 与 CSV 导出 seam | 18a04ae | `WorkerCore` 接 `ResultRecorder`（`step_once` 记账、reset/load 清空）；`SimCommand::ExportResults`/`WorkerEvent::ExportResult` 经 `result_api::dispatch("showSimulationResult", …)` 写文件并报新增文件；导出字节与 `queue_csv_text`/`trajectory_csv_text` 逐字节相等；GUI 107 passed；变异去 `record_step` 杀死；+180/−1 |
| T-907C | 结果快照与六类图数据适配 | 8510980 | 新建 `gui/src/results.rs`（`build_snapshot`/`chart_data`/`DetectorHistory`）；队列 CSV 解析、`edge_time_stats`、`detector_api` 1 s 窗口查询（t<1 不查、`avg<0`→None）；`SimCommand::RefreshResults`/`WorkerEvent::ResultSnapshot`；GUI 113 passed；t<1 门变异杀死；+710 |
| T-907D | 图表 SVG/PNG 导出 | fb8fb6a | 新建 `gui/src/chart_export.rs`：零新依赖自实现 SVG（XML 转义/path）与 PNG（RGB 光栅 + stored deflate + CRC32/Adler32）；非法尺寸 Err；GUI 120 passed；`escape_xml` 变异杀死；+584 |
| T-907E | 结果面板 UI 与停靠集成 | 3812728 | 新建 `gui/src/results_panel.rs`（右侧停靠面板、快照摘要、`egui_plot` 六图、单图 PNG/SVG 导出、刷新/导出按钮动作）；app 顶栏「结果分析」、`drain_events` 消费两类事件、epoch 同步；GUI 124 passed；`sync_epoch` 变异杀死；+400 |
| 说明 | 每票一 commit、各自变异实测（先红后绿）；证据在 `.scratch/gui-g3-results/evidence/`（本机，不入库）；收尾 `gate --full` 13/13 PASS；主库 `src/` 零改动 | — | 最终 HEAD 见收尾文档提交 |

> 批次 151 的详细动机、实测表、否证清单与缺口（相位/周期图、`-simdelay.csv`/`-simStopTimes.csv` → TD-230）见 `DEV_LOG.md`〈批次 151〉与 `research/gui-g3-results-matrix.md`；T-908..T-909 为后续活跃工单，见上方活跃表。

### 批次 150（2026-12-21）——GUI G2 运行期控制：`SimCommand`/`ControlResult` seam + 信号、车道、RSU、障碍物、行人操作（T-906 拆 5 票，主库零改动）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-906A | GUI 控制 seam（`RuntimeOp`/`ControlOutcome`/`execute` + `SimCommand::Control` + `WorkerEvent::ControlResult{refresh}`）与信号三操作 + 「运行期控制」浮窗骨架 | c2aa8c7 | 新建 `control.rs` / `control_panel.rs`；成功同 seq 刷新不推进仿真、`apply_event` 不计入接受帧；80 passed；变异成功分支 refresh 改 None 杀死；+996/−4=1000 |
| T-906B | 车道限速 / 开闭 / 车型限行三操作与面板车道分区 | 8289b23 | 委托 `lane_api::dispatch`（`isOpen` 1/0）；`parse_banned_types` 中英文逗号容忍；88 passed；变异 `isOpen` 反转杀死；+448/−2 |
| T-906C | RSU 目标限速与面板 RSU 分区 | 5bc62e4 | 按 `legacy_api.rs:88-108` 同序校验后调 `Simulator::set_rsu_speed_limit`；面板默认预填静态 RSU 名并显示帧侧状态；94 passed；变异去掉负值校验杀死；+396/−3 |
| T-906D | 障碍物添加（落石）与面板障碍物分区 | 96a4421 | `obstacle_api::dispatch("addObstacle", …)`；失败串逐字对齐；帧 `obstacles` 保持追加序、同 id 不去重；99 passed；变异 type 写死杀死；+260 |
| T-906E | 行人添加 / 移动 / 移除（pending 语义）与面板行人分区 | f9933ce | 委托 `people_api::dispatch`（`addPeopleXY`/`moveSinglePeople`/`removePeople`）；未 step 不可见、未落地 id 返主库失败串；角度单位为主库的**度**（面板标签已按度）；105 passed；变异 angle 写死 0.0 杀死；+383/−0 |
| 说明 | 每票一 commit、各自变异实测（先红后绿）；证据在 `.scratch/gui-g2-control/evidence/`（本机，不入库）；收尾 `gate --full` 13/13 PASS（G1 `447232A8…` / 89,437,420 B 不变）；窗口冒烟通过（标题 `LiikeSim-rs GUI`、WS ≈99.6 MB、无残留） | — | 最终 HEAD 见收尾文档提交 |

> 批次 150 的详细动机、实测表、否证清单见 `DEV_LOG.md`〈批次 150〉（已归档 `devlog/2026-12-batches150-146.md`）；T-908..T-909 为后续活跃工单，见上方活跃表。

### 批次 149（2026-12-20）——GUI G1 剩余：选车检查器 / 信号灯相位面板 / 事件面板 / 帧间插值 / 实时曲线（egui_plot）/ 中文字体打包 / 路网选择器（T-905 拆 7 票，主库零改动）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-905A | 点击选车、检查器面板与选中高亮 | feb1043 | `inspect.rs`（屏幕空间矩形拾取、`Selection::sync_epoch`）+ 检查器面板 + `render` 选中高亮；36 passed；变异平距 `>=`→`>` 杀死 |
| T-905B | 信号灯/相位时钟面板与连接器灯位标记 | f781805 | `signals.rs` 静态/帧节点并集（帧侧独有无相位节点保留、相位名按号查不回落首相位）+ `draw_signals` 连接器末端灯位圆点；42 passed；变异相位名回落 2/2 杀死 |
| T-905C | 事件面板与被接受帧返回 | 2391ee0 | `events.rs` 环形 200 条（epoch 清空）+ `ViewState::apply_event` 返回 `Option<FrameEnvelope>` + 底部面板；48 passed；变异 epoch 不清杀死 |
| T-905D | 帧间平滑外推与画布接线 | 3d55376 | `interp.rs` prev→cur 位移外推、最短弧 heading、暂停/跳号回退 + `render::draw_vehicle_list` + app 接线；53 passed；变异去最短弧杀死 |
| T-905E | 实时曲线（吸收 `egui_plot 0.39.0`） | c24c143 | `plot.rs` 系列 600 点、均值只平均有限速度；仅 `gui/Cargo.toml` + `gui/Cargo.lock`（+13 行）；56 passed；变异均值分母杀死 |
| T-905F | 中文字体打包（消费 TD-226） | db3ff66 | `gui/assets/NotoSansSC-subset.ttf`（2,031,900 B，3901 字符）+ `OFL.txt`；`fonts.rs` `include_bytes!` 注册嵌入字体，系统回退保留；59 passed；变异 family 注册杀死 |
| T-905G | 路网文件选择对话框与原子 `LoadNetwork`（消费 TD-227） | 9bb1ea6 | `net_picker.rs` 界面内对话框 + `SimCommand::LoadNetwork(PathBuf)`（成功 `seq=0/epoch+1/暂停`，失败零副作用）+ 顶栏「打开路网…」；66 passed；变异失败前改 `seq` 杀死；churn 人写 507 |
| 说明 | 每票一 commit、各自变异实测（先红后绿）；证据在 `.scratch/gui-g1-remaining/evidence/`（本机，不入库）；收尾 `gate --full` 13/13 PASS（G1 `447232A8…` / 89,437,420 B 不变）；窗口冒烟通过（标题 `LiikeSim-rs GUI`、WS ≈101.5 MB、无残留） | — | 最终 HEAD 见收尾文档提交 |

> 批次 149 的详细动机、实测表、egui_plot 评估与变异清单见 `DEV_LOG.md`〈批次 149〉；T-906..T-909 为后续活跃工单，见上方活跃表。

### 批次 148（2026-12-20）——GUI G0/G1 首个交付（独立 crate 只读查看器、播放控制、性能基准；5 票，T-903 因 churn 上限拆成 T-903A/T-903B）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-900 | 修正 `FrameView` 排序注释总述：`obstacles` 按追加顺序、同 `id` 多块并存、不得去重或当唯一键 | 3ab9c5e | `src/sim/view.rs` 注释修正；`cargo test --release --lib view::` 38 passed；`doc_sync --check` 通过；零行为改动 |
| T-901 | 新建独立 `gui/` crate（`liikesim-gui`，eframe/egui 0.38.1、`liikesim-rs` 路径依赖、`serde_json`）与锁定 `Cargo.lock` | ce07e90 | `cargo check/build/test --release --locked` 通过；`--help`/`--net` 路网校验冒烟通过；`.gitignore` 加 `/gui/target` |
| T-902 | worker 控制器与 reset 语义：`WorkerCore` 独占 `Simulator` + `seq` + `epoch` + 播放/速度/结束状态；`SimCommand`、`WorkerEvent`、`WorkerHandle` | 5ed0334 | 13 tests passed（epoch/seq 过滤、reset、速度 clamp、自动暂停）；0 warnings |
| T-903A | 相机与只读地图/车辆渲染：`Camera`（fit/坐标变换/平移/缩放，退化不 NaN）与 `render`（车道、连接器、车辆旋转矩形） | e7732b8 | 23 tests passed（controller+camera+render）；587 insertions；独立构建通过 |
| T-903B | 应用壳与播放控制：egui 面板、播放/暂停/单步/复位、速度倍率、状态栏、拖拽平移/滚轮缩放/双击适配、CJK 字体回退 | 163e946 | 26 tests passed；窗口冒烟：默认路网可打开、播放/4x/复位正常、关闭无残留；523 insertions |
| T-904 | 性能基准 `--bench <N>`、窗口冒烟证据、README GUI 用法与后续工单/技术债落盘 | ef40341 | 29 tests passed；`--bench 1000`：view_frame p50=6.10 µs/p99=10.30 µs、帧 JSON max=6365 B、15,744 steps/s；主库 `gate --full` 13/13 PASS |
| 说明 | T-903 原单提交 1,110 行超过 churn 硬上限 1,000，已 `git reset --soft` 撤回并按 `T-903A`（camera/render）/`T-903B`（app/main）拆分重提；原 commit `1f05548` 不作为最终历史 | — | 拆分后两票各自独立 build/test 通过，最终 HEAD `ef40341` |

> 批次 148 的详细动机、实测表、否证清单与技术债登记见 `DEV_LOG.md`〈批次 148〉；T-905..T-909 为后续活跃工单，见上方活跃表。

### 批次 147（2026-12-20）——技术债折回消费 TD-221..TD-225：view 测试段搬出 / VSL 判据单 owner / 相位时钟字段 schema 3 / 帧侧字段绑定 / 退化语义（5 票，来源 = `src/sim/view.rs` 架构审查候选 C3–C7）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-147A | `view.rs` 测试段搬到 `src/sim/view/tests.rs`（`include!` 文本片段，保留缩进）并删 `view_production_lines`（TD-224 / C6） | 07eecea | color-moved 1287/1289 认搬移；`cargo test view::` 34 = 34；lib 841（总 849）不变、`^warning:` 0、G1 `447232A8…` / 89,437,420 B、`gate --fast` 4/4 PASS |
| T-147B | `has_vsl_zone` 判据收归 `vsl::has_vsl_zone(&Network)` 单一 owner，内核/投影共用（TD-222 / C4） | e1a53da | 冗余 `vsl_upstream` 子句删（`build_vsl_zone` 只对 `to_edge ∈ zone_edges` 写 upstream）；四组字面夹具（裸网 / 有 RSU 无加速 / road1 true / road2 true）+ 3 变异全杀；lib 841（总 849）、0 警告、G1 逐字节、`gate --fast` 4/4 PASS |
| T-147C | `SignalStateView` 补运行期相位时钟三字段 `phase_duration`/`next_phase`/`cycle_time` + `VIEW_SCHEMA_VERSION` 2→3 + ADR-15（TD-223 / C5） | f93a166 | 新测试 20/2/40→30/2/50 + 静态仍 20/40；旧版本 1/2 拒绝；4 变异全杀；`API-SURFACE` 3 字段已声明；lib 841→842（总 850）、0 警告、G1 逐字节、`gate --fast` 4/4 PASS |
| T-147D | `SOURCE_FIELD_BINDINGS` 扩帧侧 8 DTO + `Conn→ConnRef`（17 条 = 静态 8 + 帧侧 9，跨 8 源文件，含私有字段 / `nested` 类别）（TD-221 / C3） | b73cea6 | DTO 侧按 view 聚合双向精确相等；4 变异全杀（源 pub / DTO 加字段 / 聚合缺项 / 源私有字段）；偏差 `Vehicle.id` 归 projected（已记 evidence + SPEC 修订）；lib 842（总 850）、0 警告、G1 逐字节、`gate --fast` 4/4 PASS |
| T-147E | 退化语义文档限定「非退化时」6 处 + 3 条退化夹具（零长弦连接器 / 空路网全 0 框 + 阳性对照 / 非有限点忽略）（TD-225 / C7） | 742741c | 生产实现零改动；3 变异全杀；lib 842→845（总 853）、0 警告、G1 逐字节、`gate --full` 13/13 PASS；四轴评审 0 阻断（2 🟡 文档漂移已修） |

### 批次 146（2026-12-20）——架构审查 C2 消费：`obstacles` 的契约改成「追加列表」面（1 票，来源 = `src/sim/view.rs` 架构审查候选 C2 / TD-220）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-146A | `FrameView.obstacles` 的字段契约由「按 `id` 升序」（字面为假）改为「按追加顺序；同 `id` 多块并存」（ADR-14，用户拍板走列表面而非视图面） | 3b8e6ec | 零行为改动（导出仍 `ObstacleTable::iter()`）；`id` 恒 `Rock_0` ⇒ 非键、不能去重或 join；新增 `frame_obstacles_are_the_append_list_not_a_by_id_view`（3 块不同坐标石头 ⇒ 追加序 + `id` 全同）；2 条定向变异全杀（`skip(1)` 两测试同红 / 改 `view(ROCK_ID)` 即被否决的方案 A 只新测试红）；lib 840→**841**（总 849）、`^warning:` 0、G1 `447232A8…` / 89,437,420 B 逐字节、`traj_diag` 实跑同哈希、`gate --full` 13/13 PASS |

### 批次 145（2026-12-20）——架构审查 C1 消费：连接器相位改由身份表达（1 票，来源 = `src/sim/view.rs` 架构审查候选 C1 / TD-219）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-145A | `VehicleFrame.on_connector` 布尔 → `conn: Option<ConnRef>`（嵌套四元组、不带 `len`）；`VIEW_SCHEMA_VERSION` 1→2（ADR-13） | 99ced3f | 相位 = `conn.is_some()`，两个错向（`conn: None && pos < 0` 假阳性 / `conn: Some && pos == 0.0` 假阴性）同时修好；旧测试「`put_car` 置 `conn: None` 却断言 `on_connector`」拆成三条真值回归 + 版本拒绝测试；`API-SURFACE` 两行已声明；4 条定向变异全杀；lib 837→**840**（总 848）、`^warning:` 0、G1 `447232A8…` / 89,437,420 B 逐字节、`traj_diag` 实跑 CSV 同哈希、`gate --full` 13/13 PASS；四轴评审 0 阻断（S1/S2/S3/F1–F4 已处置，A1 记入 TD-221） |

### 批次 144（2026-12-19）——架构审查 C5 消费：落盘根单一 owner + 调试日志路径去硬编码（2 票，来源 = 架构审查报告 `D:\tmp\architecture-review-20261219-1415.html`；Speculative 部分关闭）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-144A | 落盘根解析移入 `result_api`（单一 owner）+ 调试日志路径相对化 | de66112 | `resolve_result_dir` 从 `server.rs` 移入 `result_api.rs`（紧邻 `DEFAULT_RESULT_DIR`）+ 测试随迁（断言逐字不变）；`serve` 改调 `result_api::resolve_result_dir`；`log_req` 路径改 `req_log_path()` = 进程 CWD 相对 `_req.log`（不再硬编码 `D:\...\_req.log`）+ 新测试 `req_log_path_is_cwd_relative_not_hardcoded`；Speculative 项（serve 拆分 / socket 测改 / `LIIKESIM_LOG_REQ→LS_*`）关闭不做；`api_surface` 移除 0；3 条定向变异实测；tests 835→836；G1 逐字节 |
| T-144B | 审查修复：`serve` 的 `--result-dir` 接线守卫（P1）+ `.gitignore` 补 `/_req.log`（S1）+ 依赖线补边（A2） | d5d434b | 新增 `serve_wires_result_dir_through_resolve_result_dir`（`include_str!` 归一化 CRLF，`pub fn serve(` 到列 0 `\n}\n` 区间含 `result_api::resolve_result_dir(result_dir)`；审查实测 `serve` 丢参 836 单测全绿 ⇒ 补守卫，变异实测红）；`.gitignore` `/_req.log`；`wiki/modules.md` 依赖线补 `server → result_api`；tests 836→837；G1 逐字节 |
