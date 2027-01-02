# 文件结构（CODE_WIKI §1 分卷）

> 自 `CODE_WIKI.md` §1 分卷（2026-12-24，批次 203 / T-962；为满足文档单体 ≤100 KB 阈值）。
> 编号不变：文件树代码块没有小节编号，整块原样搬移、未改写；文中「§N」仍指 `CODE_WIKI.md` 的节号
> （如「见 §7」= `CODE_WIKI.md` §7 与 `wiki/tools.md` 工具全表）。索引在 `CODE_WIKI.md` 目录与 §1；
> 模块职责边界表在 `wiki/modules.md`。

---

```text
src/
  network.rs     路网 XML 解析（base64、车道属性/实线区间/加速车道、连接器长度、车型、需求）；
                 批次 127 / T-127C 起解析期状态收进私有 `NetworkBuilder`
  network_doc.rs 原始路网 XML 文档模型（G4 编辑器地基）：整棵树保序保留（未知元素/属性/注释/文本/CDATA）、
                 base64 明文自动识别与原包装写回、属性/元素可变查找、临时文件+重命名原子写回 `save_to`；
                 不解释字段、不改 `Network` 解析路径（G1 默认路径零影响）
  network_edit.rs G4 编辑 DTO 与校验（依赖 `network_doc`、`connector_geom`）：`NetworkEditModel`
                 （`RouteEdit`/`LaneEdit`/`NodeEdit`/`ConnectorEdit`/`NmvInputEdit`/`CarInputEdit`/
                 `CapturePointEdit`/`SignalTimingEdit`/`CarRouteEdit`/`StaticCarRouteEdit`/`RsuEdit`/`GreenbeltEdit`/`TransectEdit`/`QueueCounterEdit`/`ExpectedSpeedEdit`/`PedAreaEdit`/`PedInputEdit`/`ZebraCrossingEdit`/`TrunkLineEdit`/`DroneRouteEdit`；
                 `RsuEdit` 批次 170 / T-926A：取 `<rsus>` 最后一条有效 `<rsu>`（读取口径对齐 `Network::handle_rsu`），
                 `rsuName/rsuNo/location="[x,y]"/radius/roadNo/status`，未知属性与其他 `<rsu>` 保留，
                 `rsu()/add_rsu/update_rsu/remove_rsu`；`GreenbeltEdit` 批次 175 / T-931A：`<greenbelts><greenbelt>`
                 `num/geom/greenbeltWidth` 增删改查（`parse_geom_text`/`format_geom` 复用，未知属性/子节点保留）；
                 `TransectEdit` 批次 176 / T-932A：`<transects><transect>`
                 `roadNo/transectNo/transectName/location/coordinates/sectionIndex` 增删改查（未知属性/子节点保留）；
                 `QueueCounterEdit` 批次 177 / T-933A：`<queueCounters><queueCounter>`
                 `id/roadNo/qcNo/qcName/location/nodeId` 增删改查（未知属性/子节点保留；原版写侧 `allExpectedSpeeds`
                 判空 bug 不复刻）；
                 `ExpectedSpeedEdit` 批次 178 / T-934A：`<expectedSpeeds><expectedSpeed>` 15 属性
                 `id/startTime/endTime/roadNo/laneNo/esNo/esName/location/esDistribution1..6/nodeId` 增删改查
                 （未知属性/子节点保留）；
                 `PedAreaEdit`/`PedInputEdit` 批次 181 / T-937A：`<pedInfos>/<pedAreas>/<area>`（`id/length/x/y`）与
                 `<pedInfos>/<pedInputs>/<pedInput>`（`areaId/nodeId/startTime/endTime/volume`）增删改查（嵌套段
                 helper；未知属性/子节点保留；空子段/空 `<pedInfos>` 按层移除）；
                 `ZebraCrossingEdit` 批次 182 / T-938A：`<pedInfos>/<zebraCrossings>/<zebraCrossing>`
                 `id/nodeId/roadNo/lightDurationsUpper/lightDurationsLower/lightColor/connectedAreas/area1Id/area2Id`
                 增删改查（空的可选字符串写回移除属性；校验路段/行人区引用；未知属性/子节点保留）；
                 `TrunkLineEdit` 批次 183 / T-939A：`<root>` **直接子元素** `<trunkLine>`
                 `trunkNo/trunkName/maxEdgeClo/minEdgeClo/maxEdgeId/minEdgeId` 增删改查（多条时最后一条生效、
                 删除后前一条接任；`trunkNo == 0` 拒绝；未知属性/子节点保留；原版依据 `TrunkLineService`）；
                 `DroneRouteEdit` 批次 183 / T-939A：`<droneRoutes><droneRoute>`
                 `startTime/endTime/dno/dName/start/end/speed/height` 增删改查（`dno` 唯一正整数、
                 `endTime >= startTime`、`speed`/`height` 有限非负；未知属性/子节点保留、删空且无未知子节点移除段；
                 原版依据 `DroneRouteService`）；
                 `RouteEdit.type_id` 只读
                 `typeId`（批次 165 / T-921A，车辆路径画布选线拒绝 6/8/9））、路段/车道/节点标量更新、
                 车道数四模式增减（`set_lane_num_mode`：外侧增/外侧减/内侧增/内侧减，四模式共用私有
                 `apply_lane_change` 引擎与 `LaneConnectorPolicy`；外侧裁减删普通连接器、
                 内侧模式平移或删除普通连接器车道号，`rdConnector`/`rampConnector` 引用时拒绝）、普通连接器增删与 `rebuild_connectors`、
                 NMV 增删改（空段移除）、车辆输入 `<carInput>` 十属性增删改（嵌套 `<vehicleProperties>` 原样保留）、
                 数据采集点 `<capturePoint>` 与信号配时 `<signalTiming>` 八属性增删改（段不存在时创建、删空移除）、
                 信号配时独立 XML 导入/导出（`import_signal_timings_xml` / `export_signal_timing_xml`，批次 163 / T-919C；
                 原版 `<root><signalTimings><signalTiming .../>` 8 属性格式，明文/Base64/整份路网输入，6 必填 +
                 `pedPhaseState`/`offset` 缺省；失败原子不改文档/表/dirty；`tools/golden/timing_xml/example_timing_zl.xml` 真实样例）、
                 车辆路径 `<carRoutes><carRoute>` 与嵌套 `<staticCarRoutes>` 增删改（`CarRouteEdit`/`StaticCarRouteEdit`，批次 164 / T-920A；
                 `car_routes()` / `static_car_routes(index)` 视图，`add/update/remove_car_route` 与
                 `add/update/remove_static_car_route`；`carRouteNo` 全局唯一、同父 `staticCarRouteNo` 唯一、`static.carRouteNo==parent`、
                 `roadNo`/`desRoadNo` 必须存在、`volume` 非负整数（真实样例 raw 值可 >100；原版读取按同父累计截断到 100%，本保序编辑器保留原值）；
                 父编号变更级联子编号；未知 XML 保留；删父不误删同名后续 `<carRoutes>` 段）、
                 字段校验失败不污染文档（先在文档副本上构造再替换）、
                 `save_and_validate` 先校验连接器引用与临时文件经 `load_network` 校验再原子替换；
                 不改几何/拓扑与仿真解析路径（G1 零影响）；
                 私有子模块 `table_family`（ADR-20 阶段 2–3）：`declare_table_family!` 为
                 `trunkLine` / `droneRoute` / `queueCounter` / `expectedSpeed` / `greenbelt` / `transect` /
                 `rsu` / `nonMotorizedVehInput` / `carInput` / `capturePoint` / `signalTiming` /
                 `pedAreas` / `pedInputs` / `zebraCrossings` / `carRoutes` / `staticCarRoutes` 十六族绑定形态、属性、模型字段与校验器。
                 批次 197 增加只读查询 `EditXmlField::xml_attribute`，按 DTO 字段名反查 `ATTRS`。
                 `gui/src/road_editor.rs` 的 `draft_row!` 生成各族草稿与行编解码，`snapshot_families!`
                 按声明顺序生成快照表及新增表单的双向映射。静态路径随父行持久化。
                 状态职责拆分（T-1005 / TD-284）：`road_editor.rs` 保留草稿/命令/保存状态机；
                 `road_editor/history.rs` 管撤销/重做栈与脏语义；`persistence.rs` 管会话 payload/待写/恢复；
                 `ui.rs` 管面板渲染（模块文档记录状态归属与 TD-278/TD-279 一致性约束）。
                 会话键沿用草稿字段名，跨 crate 映射由 `draft_fields_match_xml_attributes` 逐字段核对。
                 批次 198 起同一声明的 `[cmd list/single/manual …]` 子句生成 `EditorCommand` 表族变体、
                 `table_history_label` 与 `apply_table_family_command` 分派（特殊命令臂保持手写），
                 并生成 list/single 族的 `EditorSession` 增删改方法（单值族 remove 与车辆路径父子方法保留手写特例），
                 以及 `[ui …]` 声明族的 UI 区（`TableUiFlags` / `EditorSession::ui_*` / `apply_table_ui_flags`；
                 批次 198 T-949Q1 起：nmv、car_inputs、capture_points、greenbelts；T-949Q2 起：
                 transects、queue_counters、expected_speeds、ped_areas、ped_inputs；T-949Q3 起：
                 zebra_crossings、drone_routes，以及 signal_timings 的表体 `[ui body ...]`——
                 折叠区/提示/配时 XML 导入导出行仍手写）。
                 批次 199（T-949 阶段 5 收口）：同一声明新增 `[diff index/id/single/custom …]` 子句生成
                 `EditorSession::table_diff_lines`（按声明顺序输出逐族差异文案；`car_routes` 父子块留手写、
                 `car_inputs` 三子行走 `[diff custom]` 手写钩子），新增 `[model <访问器>]` 子句
                 （`car_routes` 带 `children`）生成 `EditorSession` 的 15 族字段与 `open`/`restored`/
                 `snapshot`/`restore` 的逐族管道；GUI 测试面把 8 条新增表单草稿测试与 4 条 list 族
                 roundtrip 测试各收敛为 1 条参数化用例。
                 行形态四选一：`root_last`、段内列表 `section("…")`、嵌套段
                 `section("…") under "外层"`（批次 195 起 `pedInfos/*` 三族用嵌套形态：
                 逐层清理空段、未知子节点保留）、父子行 `child_of(父族, 父字段)`（批次 196 起
                 `staticCarRoutes` 挂在每个 `<carRoute>` 下：`ChildSectionTable` 按父/子同名序号两级定位，
                 缺省 `carRouteNo` 经 `parent_default` 回落父编号，父编号变更由 `update_car_route` 级联
                 子元素与内存子视图；`carRoutes` 仍是顶层 `section("carRoutes")`）。声明可带 `remove_guard`（删除前钩子，
                 `pedAreas` 读 `ped_inputs` 计数拒删被引用的行人区；`Err` 时文档/视图/dirty 不变）。
                 `AttrKind::TrimmedText` 写侧 trim、空串移除属性，读侧原样（斑马线四个文本属性）；
                 `AttrKind::BoolOrFalse` 缺失为 false、仅显式忽略大小写 `"true"` 为 true（`carRoute.allCarType`）。
                 后三族用 `OptionalI32` 处理缺省整数，非机动车输入的整数必填。后四族按 `LastRow` 在末行删除时移除整段（包括未知子节点）。
                 RSU 用 `LastValidTable` 取段内最后一条有效记录，先按同名直接子元素编号再筛选，删除后重选并保留未知节点。
                 `LocationXY` 取前两个可解析分量，写回单个 location 属性。
                 `carInput` 的 `read_order` 指定首错顺序，写回遵循属性声明顺序。独立配时导入另走严格解析。
                 绿化带点列使用 `Geom`，断面坐标使用 `Text`。根级主行与段内列表
                 分别由 `RootTable` / `SectionTable` 同步写入文档与视图，读写共用同名直接子元素遍历；
                 校验器按族声明的 `ctx: [字段…]` 子句取 `ValidateCtx` 上下文（`routes` / `lanes` /
                 `ped_areas` / `ped_inputs`，未列出的切片为空；TD-255 收窄）。
                 批次 196 验收：21 场景 golden 逐字节（迁移前采集）、47 步差分 + 12 读容错新旧零差、
                 highM 保存 15,727 B 同哈希、4 条行为测试 + schema pin、7 条定向变异全杀；
                 lib 985 / 总 993 + GUI 247 全绿、`^warning:` 0。
  connector_geom.rs 连接器重建的纯几何（G4 / T-911C）：逐字复刻原版 `PolylineUtils.getCornerPoints`、
                 `Route.getLanePoint`、`Connector.setPointsGeom`、`ConnectorEventUtils.drawPath`
                 （直线 / 交点二次曲线 / 掉头三支）与 `ConnectorUtils.getQuadCurveLength`；
                 多段折线取首/末段法向（票面允许的简化），不参与仿真默认路径（G1 零影响）
  attr_query.rs  attributes 查询契约的唯一实现（形态/全量字符串预检、eager/lazy 白名单策略、
                 未知属性消息；crate 私有，T-127A）
  command_table.rs 协议命令表的读写效果类型与统一分派（CommandHandler::Read(&Simulator) /
                 Write(&mut Simulator)、dispatch 查表；8 个实体族共用；crate 私有，批次 130 / T-130A）
  geom.rs        纯几何（无仿真状态）：车道横向偏移、XY → (edge,lane,pos) 反解、连接器反解、
                 车道边界垂距、前推路径点、车道几何折线长 `lane_polyline_len`、路段段方向角
                 `segment_longitudinal_radian`、Java 浮点文本 `java_float`（委托 `java_number::round_float + float_text`）
  sim.rs         仿真内核（Krauss、逐秒泊松需求、LC2013、zipper 合流、VSL 共享开关、BSM）
                 + M2 起持 `signals: IntersectionTable`（`new()` 建 / `reset()` 重建 /
                 整秒分支推进相位 / 速度循环信号停线 / zipper 绿灯过滤）
                 + 18 个生产子模块（见 `wiki/modules.md`；批次 110 / 120 / 125 / 128 / 130 / 133 / 134 / 139 与 TD-186/187/189 抽出；批次 224 / ADR-30 增 `sim/wireless.rs`；批次 229 / T-1010 增 `sim/wireless_mac.rs`）：
                   sim/vehicle.rs     车辆实体类型唯一 owner：`VehicleParams` / `LaneChange` / `Conn` / `Landing` / `RouteEdge` /
                                      `SpawnHold` / `Vehicle` / `Bsm` 与私有几何 helper（批次 134 / T-134B；`sim.rs` 经 `pub use` 重导出）
                   sim/demand.rs 需求/投放子系统（λ 口径、需求源、整秒投放、受阻顺延、投放流水线
                                 `pick_spawn_lane`/`spawn_on_lane`、入口占位 `entry_clear`、初速 `safe_init_speed`）
                   sim/vsl.rs    RSU / VSL / BSM（`VslControl` 12 字段 + `Default` + 15 方法（含 `deliver_bsm`）+ 2 个 `pub(crate)` 访问器；协议层只走访问器；公开类型 `RsuStatus`）
                   sim/wireless.rs  无线信道子系统（批次 224 / ADR-30：模式/独立随机流/事件时钟/单 RSU 上下行 PHY 判决；T-997 补下行 VSL；批次 229 / T-1010 `WirelessMode` 增 `PhyMac` 值；默认 Ideal 不进入）
                   sim/wireless_mac.rs  M3 `phy_mac` 底座核心（批次 229 / T-1010 起 / ADR-31 拟定；T-1024 拆分）：`WirelessMacControl` 全节点注册 + OBU BSM 0.1 s / RSU VSL 1.0 s / 双 MAC tick 0.01 s 定时 + `(time, 插入序)` 事件时钟严格 `<` + 独立无线 RNG + 单一 `Event` 枚举 + `EventTime`（Eq/Ord 同用 total_cmp）+ `MacNode`/`TimerRecord`/`BsmSnapshot`
                    wireless_mac/mac.rs  MAC 状态机（T-1024 纯搬移：`MacState`/`ProcessingMacFrame`/`pending_data` 退避、重传、RTS/CTS/ACK 握手与接收分派）
                    wireless_mac/app.rs  应用交付与 `Simulator` 接线（T-1024 纯搬移：BSM/VSL 入队、`seen_packets` 去重、`AppAction` outbox → `deliver_bsm`/`deliver_vsl_message`/`check_and_clear_expired_vsl`、`sync_wireless_mac_nodes`/`advance_wireless_mac_events`、公开 `PhyMacStats` + `Simulator::phy_mac_stats()`；T-1021 坏 phyRate 回落默认）
  wireless_mac/channel.rs  M3 PHY 共享信道（T-1011A+B：`MacFrame`/`FrameType`/`ActiveTx`/`ChannelState`/`PhyMacCounters`/`NodeState`；`send_frame`→`perform_send_frame` 全节点 `RxStart` + `update_all_nav`；`on_rx_start`/`on_rx_end` 重叠干扰 SIR；`apply_nav`；`is_physical_carrier_idle_at`/`compute_noise_power`（门限 0.0 dBm）；T-1026 `ShadowingCache` 键类型化 `ShadowKey`）
                   sim/lane_change.rs LC2013 换道（批次 120 / T-125B）
                   sim/protocol.rs    协议视图/命令 seam（TD-187 / T-125F；10 命令族 + `queue_stat` 走 `protocol_*`；批次 134 / T-134D 起 `Simulator` 字段全私有 ⇒ 编译器是强制门；批次 135 / T-135A 删除原 source-scan 词法扫描器与 8 条自测）
                   sim/observer.rs    步观察者快照 seam（TD-189；显式 ids 入口 `vehicle_samples_for_ids` + `step_ids` 步后外读契约，批次 129 / T-129A）
                   sim/lane_index.rs  车道占用索引与前车查询（T-125C）
                   sim/routing.rs     路径计划与下一跳（T-125E）
                   sim/zipper.rs      合流表与合流准入（T-125E）
                   sim/follow.rs      Krauss 跟驰原语（T-125G）
                   sim/chain.rs       单车速度链 ⓪–⑧ 九站次序与逐车求值 `evaluate_speed_chain`（批次 128 / T-128A）
                   sim/motion.rs      运动转移 `apply_motion` + `sample_capture_points`（批次 128 / T-128B；进出边记账实现归 history）
                   sim/history.rs     车辆/边历史统计唯一 owner（出生/每步采样/进出边/10 Hz 时间序列与读访问器；批次 130 / T-130C）
                   sim/stats.rs       诊断计数口径唯一 owner：`SimStats` 字段清单宏 `sim_stats_fields!` + `SpawnStats` /
                                      `EdgeStat` / `VehStats` / `EdgeTimeStats`（批次 133 / T-133B；`sim.rs` 经 `pub use` 重导出）
                   sim/config.rs      配置值对象与环境解析唯一 owner：`SimConfig`（字段级 doc + `Default` + `from_env` /
                                      `from_lookup`）、`env_flag` / `env_flag_default_on`、`validate_dt` / `parse_dt_arg` /
                                      `parse_port_arg`、`parse_seed` / `DEFAULT_SIM_SEED`（批次 133 / T-133C；批次 134 / T-134A 收 seed 解析；
                                      `sim.rs` 经 `pub use` 重导出；测试片段 `sim/tests/config.rs` 11 条）
                   sim/view.rs        只读投影唯一 owner（`pub mod view`，批次 139 / T-139A–C）：`StaticView`（路网骨架 +
                                      静态状态表）+ `FrameView`（每步一帧全部运行期状态，含 `nmv: Vec<NmvView>`（批次 166 / ADR-16，按 id 升序、`angle` 度口径、只读投影 `NmvRuntime::agents()`）与 `detectors[].vehicle_num/average_speed`（批次 168 / ADR-17，当前秒 `time.round()` 的 `num_at`/`avg_at`，非 socket 窗口聚合））；入口
                                      `StaticView::from_network(&Network, dt)` / `Simulator::view_static(&self)` /
                                      `Simulator::view_frame(&self, seq)`；DTO 全部 `pub` 字段 + serde
                                      + `deny_unknown_fields`，`VIEW_SCHEMA_VERSION = 6` 随帧带出（旧 1/2/3/4/5 被拒；`NodeView.position`
                                      为原版 `NodeUI.showNo` 端点平均，批次 171 / ADR-18）；几何与车辆位姿
                                      走 `geom` seam 与 `sim/observer.rs`，不另算一套；**DTO ↔ 源类型字段集绑定**：测试侧
                                      `SOURCE_FIELD_BINDINGS`（18 条 = 静态 8 + 帧侧 10，跨 9 个源文件；
                                      projected/nested/ignored/derived，含私有字段；
                                      批次 142 / TD-216 + 批次 147 / TD-221 + 批次 166 / ADR-16）+ 源码扫描测试
                   sim/test_support.rs 共享测试夹具 + `#[cfg(test)]` 字段访问器（批次 133 / T-133D 起；批次 134 / T-134E 扩夹具，T-134D 增访问器）
                   sim/tests/fixtures.rs 共享夹具片段（17 个夹具；`include!` 嵌入 `sim/test_support.rs` 的 `mod fixtures`；批次 134 / T-134E 整块搬移）
                   sim/tests.rs       内核核心测试套件（115 条；`include!` 嵌入 `mod tests`；T-125A；批次 133/134 剪出 9 个 owner 片段与夹具）
                   sim/tests/chain.rs    速度链站点直测 4 条（`include!` 嵌入 `sim/chain.rs` 的 `mod tests`；批次 133 / T-133D）
                   sim/tests/halt_counter.rs 停驶诊断计数口径直测 1 条（`include!` 嵌入 `sim/chain.rs` 的 `mod tests`；批次 134 / T-134E）
                   sim/tests/motion.rs   运动转移站点直测 3 条（`include!` 嵌入 `sim/motion.rs` 的 `mod tests`；批次 133 / T-133D）
                   sim/tests/capture_points.rs 采集点接线 11 条（`include!` 嵌入 `sim/motion.rs` 的 `mod tests`；批次 134 / T-134E）
                   sim/tests/history.rs  历史统计站点直测 2 条（`include!` 嵌入 `sim/history.rs` 的 `mod tests`；批次 133 评审补搬）
                   sim/tests/lane_change.rs 换道 11 条 / sim/tests/vehicle.rs 实体与保持期 8 条 / sim/tests/demand.rs 入口与初速 4 条 /
                   sim/tests/routing.rs 路径 7 条 / sim/tests/zipper.rs 合流 15 条 / sim/tests/config.rs 配置 11 条（批次 134 / T-134E 按 owner 归位）
  halt.rs        停驶判定的**唯一谓词** `is_halted(f64)`（f32 收窄口径；crate 内私有，只在 `lib.rs` 声明）
  vehicle_api.rs M1 车辆实体族 23 条命令装配（参数解析 → Simulator 调用 → 响应串，
                 `COMMANDS` 命令表驱动 `dispatch`，批次 128 / T-128G）；
                 协议侧只经 `dispatch` 一个入口（22 属性投影经 `pub use` 取自 `vehicle_attrs.rs`）
  vehicle_attrs.rs 22 属性投影唯一实现 `vehicle_attrs` + `AttrMode`（`Legacy` / `Strict`）与私有
                 `Placement` / `placement` / `attr_value` / `num`（crate 私有 `mod`；
                 批次 133 / T-133A 自 `vehicle_api.rs` 抽出；`vehicle_api` / `legacy_api` 两个 adapter 共用）
  signal.rs      M2 信号族相位内核（交叉口构型 / 相位环 `phaseTime` / 整秒 `phase_change` 时钟 /
                 连接器灯色查询 `light_of`）；纯逻辑，可脱离仿真单测；`Intersection` 只读面 =
                 语义读面 `has_phases` / `phase` / `phases_in_order` / `phase_deadlines` /
                 `phase_lights` / `light_at` / `now_lights`（不再外露 `&BTreeMap`，批次 143 / TD-217）
  signal_api.rs  M2 信号族 7 条命令装配（参数解析 → `IntersectionTable` 调用 → 响应串）；
                 协议侧只经 `dispatch` 一个入口（`COMMANDS` 命令表驱动，批次 128 / T-128G）；
                 失败串前缀唯一组织点 `mod prefix`（4 个族前缀 + `PREFIXES` 表，批次 140 / TD-214）
  lane_state.rs  M3 车道动态覆盖层 `LaneOverlay`（限速/开闭/限行）；**旁挂**而非就地改 `Network`，
                 `reset()` 清空即回落到 `Network` 现值（限行车型为空列表：XML `disallow` 两端都不消费）
  road_api.rs    M3 路段族 4 条命令装配（参数解析 → `Simulator` 读 → 响应串）；协议侧只经自己
                 的 `dispatch`（表内 4 条，由 `server.rs` 的 `Family::Road` 分派）；
                 失败串前缀唯一组织点 `mod prefix`（`REQUEST` + `GET` + `PREFIXES` 表，批次 140 / TD-214）
  lane_api.rs    M3 车道族 6 条命令装配（3 读 + 3 写 → `LaneOverlay`）；协议侧只经自己的 `dispatch`
  detector.rs    M4 采集点表：路网采集点**定义** + 逐秒统计状态（`CapturePoint` 的
                 `vehicleNum` / `vehicleAverageSpeed` 两张逐秒表）；`rebuild()` 整表重建即丢弃写入
  detector_api.rs M4 检测器族 4 条命令装配（参数解析 → `DetectorTable` 读 → 响应串）；
                 两段式前缀分类（`mod prefix` + `InfoError{Param,Domain}` + `render()`）
  obstacle.rs    M5 障碍物**状态表**（追加式列表 + 按 id 取值的视图，同 id 后写覆盖）+ 落石多边形
                 生成（顶点数 6~13 等概率、角度精确 `2πi/n` 无抖动、半径 `size*(0.7+u*0.6)`）；
                 **不依赖内核任何类型**，纯数据层
  obstacle_api.rs M5 障碍物族 2 条命令装配（`addObstacle` 写侧 / `getAllObstaclesInfo` 读侧）；
                 三个前缀（`请求失败：` / `添加障碍物失败：` / `获取障碍物信息失败：`）；
                 三属性回读走 `round_double`（**不是** `round_float`，见 `wiki/socket-api.md` §2.10）
  people.rs      行人**状态表**（`PeopleTable`：id 顺序列表 + 三个 pending 队列 adds/removals/moves）
                 + 落地语义 `process_pending`（顺序恒 adds → removals → moves）；
                 **不依赖内核任何类型**；外部行人从不由内核推进（位置只被 `moveSinglePeople` 改）
  people_api.rs  行人族 5 条命令装配（3 写 + 2 读），五个前缀（`请求失败：` / `添加行人失败：` /
                 `移动行人失败：` / `移除行人失败：` / `获取行人信息失败：`）；四属性回读走 `round_double`
  nmv_api.rs     非机动车族 5 条命令装配（3 写 + 2 读；`Simulator::nmv()` 未绑定回
                 `请求失败：非机动车运行管理器尚未绑定`，已绑定走 id 列表 JSON / 单查属性 JSON /
                 中文成功串）；整数 id 解析与 `attributes` 白名单，错误统一 `请求失败：`
  nmv_runtime.rs 非机动车运行时（`NmvRuntime`：输入表非空绑定、固定种子 SplitMix64、
                 多类型生成/跨路段路径/跟驰避让墙力步进、外部增移删即时生效、四属性查询/复位）
  nmv_path.rs    NMV 路径与受力层（crate 私有：路线/曲线几何、Bezier 半径拟合、Social Force
                 自驱+排斥+墙力、接触衰减与避让目标；无 I/O 依赖）
  prof.rs        可选性能分段计时（`LIIKESIM_PROFILE=1` 开启、默认关闭；非 `LS_*` 开关，不改任何输出）
  proto_util.rs  TD-51 协议工具模块（`java_list` / `java_string_list` / `fail_with` / `REQUEST` /
                 `int_param` / `finite_f32_param` / `string_list` / `int_list` / `java_int_value` /
                 `java_double_text`）；数值舍入/文本唯一定义在 `java_number.rs`（`double_text` 自
                 T-1009 起为 `Double.toString` 单一 owner，T-127E 起无再导出）；
                 当前消费者 = 各 `*_api` 协议族 + `result`（两份结果文件的数值文本）
  result.rs      T-801 结果记账容器（`ResultRecorder`：按车分组的轨迹采样表 + 队列表 + 两份 CSV 文本）；
                 **只读观察**——不进 `sim.rs`，由服务端构造期持有；每步同时驱动 `result_stats` 观察者
  result_api.rs  T-801 结果族 1 条命令装配（表头/CRLF/文件名/落盘/容错）；`COMMANDS` 命令表
                 驱动 `dispatch`（批次 128 / T-128H）一个入口，落盘根 `C:\simfiles\` 由构造期注入、协议参数不参与；
                 **落盘根概念的单一 owner**：默认常量 `DEFAULT_RESULT_DIR` + `resolve_result_dir`（CLI 覆盖
                 优先，批次 144 / TD-218）
  result_stats.rs 结果统计只读观察者（批次 157 / T-913A–C / TD-230；批次 159 / T-915A–B）：
                 相位通行能力（1600 veh/h × 相位时长/周期，图筛选 `黄灯 || duration != 3`）、相位延误/路口总延误、
                 `edgeLaneDelayTimeList`、`exitTime`/`delayIndex`、`stopTimeList`；
                 **周期分析单一 owner**：`CycleAnalytics`/`CycleBucket` + `ResultStats::cycle_analytics(time)`
                 统一桶边界、延误/停车聚合与 `-simdelay.csv` / `-simStopTimes.csv` 格式化；GUI 快照只消费结果，
                 不再自行分桶或拼 CSV；经 `ResultRecorder::record_step` 每步只读 `Simulator` +
                 `protocol_signal_intersections` / `protocol_next_conn`
  server.rs      socket 传输层（accept loop、请求行帧 seam `read_request_line`：读时限/64 KiB 行上限/UTF-8、
                 响应写帧、`serve`）；调试请求日志 `LIIKESIM_LOG_REQ=1` 写进程 CWD 下 `_req.log`（相对路径，
                 不硬编码；批次 144 / TD-218）
  server_state.rs 服务端共享状态外壳（`ServerState`：`result_dir` + 回合 owner `SimRound`；
                  `with_sim`/`with_recorder`/`with_recorder_dir`/`reset_round`/`step_and_record` 全为委托）
  sim_round.rs    仿真回合生命周期唯一 owner（`SimRound`：`Mutex<Simulator>` + `Mutex<ResultRecorder>`；
                  `step_and_record` 每步恰记一次、`reset` 同清、`replace_sim` 换内核清账、`export_results`
                  经 `result_api::dispatch`；锁序 sim → recorder；服务端与 GUI 两宿主共用）
  protocol.rs    协议分派层：`Family`（10 族，`Family::ALL` 由穷尽 `match` 派生 + `claims`）、`dispatch`（JSON 解析 →
                 逐族查 `COMMANDS` 命令表 → 族入口 → 兜底串）；路由由 10 张族表派生，无手写 68 行
                 路由表（批次 128 / T-128G / T-128H）；
                 **失败串契约清单的唯一 owner**（测试期 `EXPECTED_PREFIXES` + `Family::prefix_table`，
                 各族 `PREFIXES` 的并集必须与之双向相等；批次 140 / TD-214）；**生产段失败串字面量
                 统一守卫** `no_production_failure_literal_outside_prefix_declarations`（扫 9 族 + 本文件，
                 `pub const` 声明行外不得有含「失败」的前缀字面量；批次 140 T-140C）
  legacy_api.rs  legacy 族 11 条命令（回合/时钟/RSU/车辆快照）的参数解析与响应装配、BSM 投影
                 （`COMMANDS` 命令表驱动 `dispatch`，批次 128 / T-128H）；失败串前缀唯一组织点
                 `mod prefix`（`REQUEST` + `RSU_SET_SPEED` + `PREFIXES` 表，批次 140 / TD-214）
  main.rs        CLI（serve / diag）
  lib.rs         库入口，只做 `pub mod` 声明
  bin/
    parse_diag.rs  路网解析诊断（打印 road/connector/carInput 摘要）
    sim_diag.rs    车辆数增长曲线
    traj_diag.rs   轨迹导出（与 tools/flow_compare.py 配套），stderr 打全部诊断计数器；`LIIKESIM_PROFILE=1` 时末尾另打分段计时
tools/         诊断/对照工具，见 §7
scripts/       doc_sync.py（文档机械防漂移）与打包脚本
VERSION        产品发行号单一来源（打包脚本默认读取；crate 版本见各自 Cargo.toml）
networks/      canonical 主路网与合成研究派生网（含 highM / ramp_merging / multi_entry_exit_highway / consecutive_merge_diverge_highway / bottleneck_lane_highway / signalized_intersection / signalized_intersection_high_demand / signalized_intersection_asymmetric / signal_corridor）+ README.md 索引，不替代既有 fixture
runs/          实测产物（轨迹/统计/日志，勿提交、勿删基准）
benchmarks/    可复现基准实验与模型验证（报告与脚本）
  experiments/  V0.4.0 通用跨路网实验包（profile/demand/protocol/server/observer/metrics/
                analysis/report/cli；唯一命令入口 cli.py 提供 smoke/formal）
  model_validation/
    synthetic/contract.py  合成路网预注册加载/校验共享内核（v1–v7 check.py 只留数据与判定）
    synthetic/v1/        0.7.0 五类合成路网独立 profile、计划与离线校验
    synthetic/v2/        0.7.0 signalized_intersection v2 独立预注册、校验器与观察窗 evaluator
    synthetic/v3/        0.7.0 signalized_intersection v3 高需求独立预注册、校验器与计划
    synthetic/v4/        0.7.0 signalized_intersection v4 非对称需求独立预注册、校验器与计划
    synthetic/v5/        0.7.0 signalized_intersection v5 恢复窗相位对齐独立预注册、校验器与计划
    synthetic/v6/        0.7.0 multi_entry_exit_highway v6 分组观测与组级判定独立预注册、校验器与计划
    synthetic/v7/        0.7.0 signal_corridor v7 逐周期恢复判定独立预注册、校验器与计划
    synthetic/matrix/    0.7.0 合成路网 v1–v7 矩阵执行器、Rust-only smoke 与 formal 结果清单
    RAMP_CROSS_ENGINE_PLAN.md       ramp_merging 跨引擎方案（v1）
    RAMP_CROSS_ENGINE_REPORT.md     v2 正式报告（T-1145；verdict=invalid）
    RAMP_CROSS_ENGINE_REPORT_V3.md  v3 正式报告（T-1147；verdict=partial）
    RAMP_CROSS_ENGINE_REPORT_V4.md  v4 正式报告（T-1149；verdict=supported）
    ramp_cross_engine/
      RAMP_CROSS_ENGINE_PLAN_V2.md  v2 修订说明
      RAMP_CROSS_ENGINE_PLAN_V3.md  v3 修订说明（观测窗 240.1 s；ADR-38）
      RAMP_CROSS_ENGINE_PLAN_V4.md  v4 修订说明（Java 重复 9→49；ADR-39）
      preregistration.json          v1 预注册（历史基线）
      preregistration_v2.json       v2 预注册（冻结；T-1142）
      preregistration_v3.json       v3 预注册（冻结；T-1146）
      preregistration_v4.json       v4 预注册（冻结；T-1148）
      dev_prestudy_v2.json          Rust-only 开发预研记录
      dev_prestudy_v3.json          v3 时序可行性预研（Rust-only）
      dev_prestudy_v4.json          v4 样本量设计与 λ 对齐预研
gui/           独立 GUI crate（`liikesim-gui`：camera/render/controller/bench/smoke/inspect/interp/
               geom/stats/signals/events/plot/fonts/net_picker/control/control_panel/results/results_panel/
               timespace/replay/scenario/compare/chart_export/data_list/prefs/help/road_editor；模块清单与职责见 `README.md` 目录说明）
               `geom.rs` 折线长度/弧长取点/点线距离单一实现（render/inspect/replay/road_editor 共用）；
               `stats.rs` 双侧 95% t 临界值（与 `benchmarks/vsl/repeat_stats.py` 同表，compare 面板消费）
  editor_persist.rs 路网编辑器会话持久化（ADR-19，批次 184）：`<config_dir>/editor_session.json`、
               FNV-1a 64 源文件指纹、临时文件+rename 原子写、损坏/版本不符/源文件变化一律丢弃
```
