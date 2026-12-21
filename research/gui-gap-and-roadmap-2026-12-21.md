# GUI 板块缺口盘点与后续开展方向（调研笔记）

- 日期：2026-12-21；仓库基线 `ce96ab7`（批次 161 收尾）；`research/` 既有 GUI 矩阵：`gui-g3-results-matrix.md`、`gui-g4-road-editor-matrix.md`、`gui-g0-3-decision.md`。
- 性质：研究笔记（非规范、非工单）。未改源码、未 commit；候选优先级的最终裁决在用户。
- 一手来源：
  1. 本仓源码：`gui/src/*.rs`、`src/network.rs`、`src/network_edit.rs`、`src/sim/view.rs`、`README.md`、`DEV_LOG.md`、`TECH_DEBT.md`；
  2. 原版 JavaFX 源码（CFR 反编译）：`F:\rs\decompiled\com\nj\simapp\{layout,jfxcontroller,menu,components}\...`；
  3. 原始 jar 内 FXML（`D:\Desktop\ai-course\simapp-1.0.2.jar` → `BOOT-INF/classes/FXML/*.fxml`，共 20 个，本文逐个提取了 `text/title` 属性）；
  4. 逆向文档：`F:\rs\docs\01_概览与架构.md`（§4 包职责、§5 主循环）。

---

## 一、结论摘要

1. **主链已通，覆盖仍窄**：Rust GUI 已完成「查看器（G0/G1）＋运行期控制（G2）＋结果分析（G3）＋路网编辑（G4，4 张编辑表）」，但它对原版 JavaFX 的 **左栏 13 个编辑模块只覆盖 4 个**（路段/车道、交叉口节点坐标、连接器、非机动车输入），其余 9 个模块（路段类型、冲突区域、信号灯头、车型模版、车辆输入、车辆路径、绿化带、数据采集点、行人输入、断面）没有编辑入口。
2. **最划算的一批缺口在「已有数据没上屏」**：`FrameView`/`StaticView` 已经带出 `obstacles`、`people`、`rsu`、`detectors`、`lane_overlays`、`capture_points`，但画布只画车道、连接器、信号灯、车辆（`gui/src/app.rs:610-645` 只调 `draw_static`/`draw_signals`/`draw_vehicle_list`），运行期加进来的落石/行人、静态检测点、限速/封闭覆盖层在画布上都看不见。NMV（`src/nmv_runtime.rs`）甚至不在 `FrameView` 里（`src/sim/view.rs` 零 `nmv` 命中）⇒ 要上屏需升 `VIEW_SCHEMA_VERSION`（当前 3）＋ADR。
3. **第二划算的是「主库已解析、编辑层未开放」的 3 个模块**：车辆输入 `carInputs`（默认路网 6 条）、数据采集点 `dataCapturePoints`（golden `m4_with_dcp` 有现成语料）、静态信号配时 `signalTimings`（默认路网 4 条）。三者的 XML 实体主库已在算/已解析，编辑侧只需按 `NetworkEditModel` 同一模式扩 DTO＋GUI 表（信号配时需要先补静态段解析与写回格式）。
4. **深水区（需主库补解析/动内核）**：车辆路径 `carRoutes/staticCarRoutes`、行人输入 `pedInfos/pedAreas/zebraCrossings/pedInputs`（默认路网已有这些段，但 `src/network.rs` 对 ped/zebra/transect/greenbelt/expectedSpeed/queueCounter/trunk/drone 的解析命中为 0）、断面、绿化带、路段类型、冲突区域；`rdConnector`/`rampConnector` 重建；画布建路（添加路段）与节点拖拽联动端点。
5. **原版「插件/工具」类菜单不建议逐个复刻**：信号控制机（`TrafficControllerEdit.fxml`）、配时计算/时段划分（`TimeDivision.fxml`）、双向绿波工具（`FXML/greenwave/*`）、转为 SUMO 路网（依赖外部 SUMO bin）、测试碰撞、浏览器预览、软件激活——要么是原版专有工具链，要么与当前「Rust 重放 + socket 兼容」定位无关；建议列为产品裁决项（默认不立项）。
6. **工程/发布缺口**：`dist/` 交付包（v0.2.0）只含 headless `liikesim-rs.exe`，**GUI 不在发布包内**；CI 的 `gui` job 只跑无窗构建/测试/无窗 `--bench`，真实窗口帧率与 GPU 上屏仍靠本地人工；`DEV_LOG.md:122` 记有「GUI debug 全量测试 18 条既有 egui `TexturesDelta` debug 断言失败」（当前按 `--release` 验收）；「最近编辑」与编辑历史不落盘；`gui/src/road_editor.rs` 已 2,953 行，是 GUI 侧最大单文件。
7. **速度档位**：原版倍速菜单 1/2/4/8/10/20/30/60，Rust GUI 只暴露 0.5/1/2/4（`gui/src/app.rs:38`），且 `controller.rs` 的 worker 是「一个 deadline 走一步」（`controller.rs:158` `interval_for = dt/speed`，上限 `MAX_SPEED=16`）——直接加 8x–60x 按钮会每步发一帧帧事件，需要先把高倍速改成「一次 deadline 批量步进、每渲染帧只发 1 帧」。

---

## 二、原版 JavaFX GUI 能力基线（一手）

### 2.1 顶栏菜单（`RootFXML.fxml`，`\uXXXX` 解码后可见项）

| 菜单 | 项 | 备注 |
|---|---|---|
| 文件 | 导入、保存、另存为、退出 | `新建/上传` 在 FXML 里 `visible="false"` |
| 列表→路网 | 路口连接器、交叉口、（干线设置 visible=false） | 表格式列表 |
| 基本数据 | 加载数据 | |
| 信号控制 | 配时计算、信号控制机、导入信号配时、导出信号配时、信号配时设置 | 5 项，对 `SignalTimingEdit/PhaseStateEdit/TrafficControllerEdit/TimeDivision.fxml` |
| 视图 | 隐藏数据列表；显示/隐藏 路段编号、连接器编号、路口编号；比例尺 10/20/50/100 m | `RootController.java:244-316,629-669` |
| 配置 | 保存车型参数配置、重置车型参数配置、关闭/开启 V2X 通信功能 | |
| 插件 | 双向绿波工具、（在浏览器预览、格式化路网文件 visible=false） | `FXML/greenwave/*` |
| 历史记录 | 清空记录（每条 `HistoryRecord` = 新增路段/删除路段等，`RootLayout.java:372-431`） | |
| 仿真/倍速 | 1、2、4、8、10、20、30、60 倍速；暂停/加速/结束/重新开始 | `RootLayout.java:756-763` |

### 2.2 左栏编辑模块（`RootFXML.fxml:163-199`，未注释的 `String fx:value`）

`路段`、`路段类型`、`交叉口节点`、`冲突区域`、`信号灯头`、`车型模版`、`车辆输入`、`车辆路径`、`绿化带`、`数据采集点`、`行人输入`、`断面`、`非机动车输入`（13 个；被注释的：期望速度决、减速区域、冲突范围、优先规则、停车标志、收费站、停车场、公交站/线、节点、车辆出行时、排队计数器、背景图片、车道标识、障碍物、行人路径、无人机）。

对应业务服务（`menu/*Service.java`，规模看字节数）：路段类型 `RdsectTypeService` 11.4 KB、冲突区域 `ConflictService` 16.7 KB、信号灯头 `SignalHeadService` 10.0 KB、车型模版（`components/vehicletype` 5 类）、车辆输入 `CarInputService` 29.1 KB、车辆路径 `CarRouteService` 45.6 KB、绿化带 `GreenbeltService` 7.5 KB、数据采集点 `DataCapturePointService` 19.4 KB、行人输入 `PedestrianInputService` 17.6 KB + `ZebraLineService` 34.8 KB、断面 `TransectService` 14.1 KB、非机动车输入 `NonMotorizedVehService` 24.8 KB。

### 2.3 右键/画布菜单与行人菜单（`RootLayout.java:534-551,1234-1242`）

- 右键：添加路段、添加背景图片、路口连接器、路段连接器、匝道连接器、新增 RSU、锁定/取消锁定、删除、仿真、非机动车仿真测试、测试碰撞、转为 SUMO 路网。
- 行人仿真设置：生成行人区、生成斑马线、删除斑马线、设置行人信号灯、行人仿真、仿真暂停、仿真加速。
- 文件对话框：对路网文件加密/解密（`RootController.java:467-512`）、导入信号配时 XML（`RootLayout.java:292-330`）、另存为（`RootLayout.java:441-464`）。

### 2.4 20 个 FXML 对话框（jar 内提取的标题/标签要点）

| FXML | 能力 |
|---|---|
| `RootFXML` | 主窗口：菜单、左栏模块列表、底部数据表（列：编号/名称/描述/车道数/长度/宽度/上游路口/下游路口/关联类型编号/坐标集/…）、编号显示开关 |
| `RouteEdit` / `Routecreate` | 路段编辑/新建：编号、车道数（内侧/外侧增/减）、长度、名称、类型、显示类型、层、起始/结束高度、Z 偏移、厚度、上/下游路口编号 |
| `Node` / `NodeEdit` | 交叉口节点：东南西北进出口 + 一键生成连接器；连接器编辑：从路段→到路段快速生成 |
| `Connector` | 连接器属性（编号、中点、长度、名称、行为类型、显示类型、车道、宽度、禁行车型、左右换道、坡度、评估等） |
| `RdConnectorEdit` / `RampConnectorEdit` | 路段连接器 / 匝道连接器：从路段→到路段生成 |
| `SignalTimingEdit` | 信号配时表：名称、绿灯间隔、周期时长、相位差、编号/相位/信号灯序列/红绿结束时间/黄灯与绿灯持续时间，含导入/撤回 |
| `PhaseStateEdit` | 相位状态：路口、黄灯、默认右转绿灯、相位名称/持续时间/相位差、添加/删除/保存 |
| `TrafficControllerEdit` | 信号控制机：方案/配时表/检测器/端口/信号灯组等（原版专有） |
| `TimeDivision` | 时段划分与配时计算 |
| `SimulationSettings` | 跟驰模型 / 换道模型 选择 |
| `greenwave/{Root,Node,Cycle}` | 双向绿波：路口序列、公共周期、绿灯时长、相位差、正反向速度、正/反/双向协调计算 |
| `NewProject` | 新建项目（当前 FXML 里 `newProject visible="false"`） |

---

## 三、当前 Rust GUI 已覆盖（基线 `ce96ab7`，152 条 GUI 测试）

| 块 | 现状 | 证据 |
|---|---|---|
| 查看器 | 默认路网/打开路网对话框；播放/暂停/单步/复位；0.5/1/2/4x；画布（车道、连接器、信号灯位圆点、车辆旋转矩形 + 两帧外推平滑）；点选车辆 + 检查器；信号灯/相位时钟面板；底部事件面板（环形 200 条）；右侧实时曲线（速度/加速度/均值，600 点）；嵌入 Noto Sans SC OFL 子集；状态栏 | `README.md:39-41`；`gui/src/{app,render,interp,inspect,signals,events,plot,fonts,net_picker}.rs` |
| 运行期控制 | 信号相位切换/状态/时长、车道限速/开闭/限行、RSU 目标限速、障碍物（仅落石，主库 `ROCK_TYPE` 硬编码「落石」）、行人添加/移动/移除（待落地语义）；控制结果日志（50 条） | `gui/src/{control,control_panel}.rs`；`src/obstacle.rs:30-44` |
| 结果分析 | 9 张全局图（6 原 + 相位通行能力/相位延误/路口总延误）＋输入路段/车道后的 3 张周期图；CSV 导出（queue/trajectory；周期 simdelay/simStopTimes）；单图 SVG/PNG | `research/gui-g3-results-matrix.md`；`gui/src/{results,results_panel,chart_export}.rs` |
| 路网编辑（G4） | 路段表（编号/名称/描述/通行能力/宽度/等级/车道数±）、车道表（限速/宽度/加速/允许/禁行/左右换道/节点 id/应急勾选）、路段几何控制点（数值 + 画布 12px 拾取拖拽，写 `geom`+`length`）、节点 `x/y/z` 元数据表、普通连接器表（新增/删除/重建 shape+length）、NMV 输入表；撤销/重做（100 步）、保存前差异预览、Ctrl+Z/Y/Shift+Z/S、脏关闭确认、最近编辑（内存 8 条）、保存/另存为/重载、`save_and_validate` 原子写回 | `gui/src/road_editor.rs`（2,953 行）；`src/network_edit.rs`；`research/gui-g4-road-editor-matrix.md` |
| 验证 | 窗口冒烟 `--smoke-seconds/--smoke-speed`、`tools/gui_smoke_check.py`（WorkingSet 阈值 + self-check 10 条）、无窗 egui `--bench`、CI `gui` job（windows-latest，无窗） | `.github/workflows/ci.yml`；`research/gui-g0-3-decision.md` |

---

## 四、缺口矩阵

### A. 画布 / 查看器（数据已在 `FrameView`/`StaticView`，GUI 未消费）

| # | 缺口 | 数据是否可达 | 说明 / 证据 | 量级 |
|---|---|---|---|---|
| A1 | 障碍物（落石多边形）不上屏 | ✅ `FrameView.obstacles`（`ObstacleView{id, obstacle_type, center, points}`） | 运行期控制能加落石但画布看不见结果 | S |
| A2 | 行人不上屏 | ✅ `FrameView.people`（`PersonView{id,x,y,speed,vx,vy,…}`） | 同上，行人添加/移动后画布无反馈 | S |
| A3 | RSU 圆/控制区不上屏 | ✅ `StaticView.rsu`（`RsuView{name,radius,road_no,enabled,has_vsl_zone}`）、`FrameView.rsu` | 只能看控制面板文字状态 | S |
| A4 | 数据采集点/检测器不上屏 | ✅ `StaticView.capture_points`、`FrameView.detectors` | 结果面板有数值、画布无位置标记 | S |
| A5 | 车道运行期覆盖层无高亮 | ✅ `FrameView.lane_overlays`（限速/开闭/禁行） | 运行期改了限速/封道，画布无色差 | S |
| A6 | NMV 智能体不上屏 | ❌ `src/sim/view.rs` 无 `nmv` 字段 | 需给 `FrameView` 加 NMV 投影、`VIEW_SCHEMA_VERSION` 3→4、ADR（参照 TD-219/TD-223 先例）；主库 `Simulator` 已持有 `NmvRuntime` | M |
| A7 | 路段/连接器/路口编号显示开关、比例尺（10/20/50/100 m） | 静态视图已含 id/几何 | 原版 `RootController.java:244-316,629-669`；便于对照数值 | S |
| A8 | 倍速档位 8/10/20/30/60x | controller `MAX_SPEED=16` 且一步一帧 | 需要 worker「按 deadline 批量 step，每渲染帧只发 1 帧」的改造（原版 `SimulationScene$Refresh` 即累计阈值驱动，`F:\rs\docs\01 §5`） | M |
| A9 | 检查器字段与选中对象类型 | `inspector_report` 只覆盖车辆+连接器（`gui/src/inspect.rs:125-135`） | 可扩到路段/信号/RSU 点击选中 | S–M |
| A10 | 背景图片（原版 `imageviews`、添加/锁定/删除） | `NetworkDoc` 可保留未知段；`Network` 不解析 | 原版右键「添加背景图片」+ 锁定/删除；画布绘制需读 `NetworkDoc` | M |

### B. 编辑器：原版左栏 13 个模块的覆盖（4/13）

| 原版模块 | 现状 | 缺口/依赖 | 量级 |
|---|---|---|---|
| 路段（RouteEdit/Routecreate） | 部分：名称/描述/通行能力/宽度/等级/车道数±/几何/`geom`；**无新建路段、无删除路段、无类型/显示类型/层/起始结束高度/Z 偏移/厚度、无上/下游节点号编辑**（`up_node_id/down_node_id` 只读，`RouteUpdate` 无此字段，`src/network_edit.rs:29-42`） | 画布建路＝拓扑交互，需主库 `add_route/remove_route`（引用与 G1 影响评估） | L |
| 路段类型 | ❌ | 原版 `RdsectTypeService`；主库未解析该段 | M |
| 交叉口节点 | 部分：仅 `x/y/z` 元数据表；无画布拖动联动端点、无「一键生成连接器」（按进出口方向批量生成） | 节点拖拽联动端点是已登记未立项候选（`research/gui-g4-road-editor-matrix.md §5`） | M–L |
| 冲突区域 | ❌ | `ConflictService` 16.7 KB；主库无解析 | M |
| 信号灯头 / 信号配时 | 运行期可改**当前**相位/状态/时长；**静态** `signalTimings`/相位表无编辑器、无导入/导出配时 XML、无 `PhaseStateEdit`、无配时计算/控制机/时段划分 | 主库 `Network.signal_phases` 已解析信号相位；写回 `signalTimings` 需先在 `network_edit` 建 DTO；导入/导出配时参照 `RootLayout.java:292-330` | M（静态编辑）／L（控制机/配时计算） |
| 车型模版 | ❌ | 主库只在 `<carInput><vehicleProperties>` 下解析每车输入车型动力参数（`src/network.rs:187-213`），无独立模板表；原版「保存/重置车型参数配置」也缺 | M |
| 车辆输入 `carInputs` | ❌ | 主库已解析 `Network.car_inputs`（默认路网 6 条）；`end_time = max(carInput.endTime)`；需 `NetworkEditModel` 增 CRUD + GUI 表 | M |
| 车辆路径 `carRoutes/staticCarRoutes` | ❌ | 主库已解析 `Network.static_routes`（默认 2 条）；原版 `CarRouteService` 45.6 KB（含画布画线 `DrawCRLine`） | M–L |
| 绿化带 | ❌ | 主库无解析；`GreenbeltService` 7.5 KB | S–M |
| 数据采集点 `dataCapturePoints` | ❌ | 主库已解析 `Network.capture_points`；golden `tools/golden/m4_datacapture/m4_with_dcp.xml` 可做语料；需要 `NetworkDoc` 编辑 + 画布位置选择 | S–M |
| 行人输入 / 行人区 / 斑马线 / 行人信号 | ❌ | 默认路网已有 `pedInfos/pedAreas/zebraCrossings/pedInputs`，但 `src/network.rs` 解析命中 0；`ZebraLineService` 34.8 KB（含画布框选、行人仿真开关） | L |
| 断面 `transects` | ❌ | 主库无解析；`TransectService` 14.1 KB（含画布 marker 位置） | M |
| 非机动车输入 | ✅ 已编辑（6 属性 CRUD）；NMV 运行时已随批次 161 完整复刻；但 NMV 不上画布（见 A6） | — | — |
| （附加）RSU 静态 | 运行期目标限速可设；**静态放置/新增 RSU（右键「新增RSU」）/RSU 属性编辑**无 | 主库 `Network.rsu: Option<Rsu>` 已解析；需 `network_edit` 增 RSU 编辑 | S–M |
| （附加）连接器 | 普通 connector 增/删/重建 ✅；**`rdConnector`/`rampConnector` 只保留不重建** | 已登记未立项候选 | M |
| （附加）其他 XML 段 | `expectedSpeeds`/`queueCounters`/`trunklines`/`droneRoutes` 等无编辑入口 | 原版多已在 FXML 中被注释（未启用），优先级低 | — |

**属性覆盖细化**：

- `route` 原版 22 属性（`research/gui-g4-road-editor-matrix.md §1`）：当前可改 6 个 + `geom/length` + `laneNum` ±；不可改：`type/typeId/priority/spreadType/endOffset/distance/createTime/updateTime/bikeLaneWidth/startHeight/endHeight/upNodeId/downNodeId`（`up/downNodeId` 在 `RouteEdit` 只读）。
- `lane` 原版 30 属性：当前可改 11 个（speed/width/acceleration/allow/disallow/changeLeft/changeRight/nodeId/inputLeftLine/inputRightLine + 应急线）；不可改：`detectorId/direction/adjacentNodeId/adjacentNodeName/geom/laFunction/roadsegName/shape/type/isLocateLamp/isMixedLane/isRightSpecial/endOffset/leftRealLineLen/typeNo/duration`。

### C. 文件 / 全局菜单 / 体验

| 缺口 | 说明 | 量级 |
|---|---|---|
| 路网文件加密/解密对话框 | 原版 `RootController.java:467-512`；主库 `NetworkDoc` 已支持 base64 包装往返（`research/gui-g4-road-editor-matrix.md §1`），补 UI + 另存为即可 | S |
| 信号配时 XML 导入/导出 | 原版 `RootLayout.java:292-330`；需先有静态信号编辑模型 | M（依赖 B 信号配时） |
| 历史记录菜单（清空记录） | 原版全局 `HistoryRecord`；Rust 只有编辑器内撤销栈 | S |
| 最近编辑/最近打开落盘 | 当前内存列表，关窗即清空（T-912 注） | S |
| 左下角数据列表（表格浏览） | 原版底部表 + `路网对象/层/背景` tabs；Rust 编辑表只在「路网编辑」面板内 | M（可作为统一数据浏览器的入口） |
| 仿真设置（跟驰/换道模型选择） | 原版 `SimulationSettings.fxml`；主库仅 Krauss+LC2013 一套实现，选 IDM/CACC/Platoon 需内核先实现（当前未做） | 产品裁决；内核依赖 |
| V2X 开关、保存/重置车型参数 | 原版 `配置` 菜单 | S–M（主库通信开关现状待核） |
| 双向绿波工具、信号控制机、配时计算/时段划分、SUMO 导出、测试碰撞、浏览器预览、非机动车仿真测试、软件激活 | 原版插件/工具；多数依赖原版专有工具链或外部 SUMO；建议默认不立项 | 产品裁决 |
| 行人仿真独立开关（`行人仿真` 菜单） | 原版行人区/斑马线独立仿真控制 | 与 B 行人输入同批 |

### D. 工程 / 发布 / 验证

| 缺口 | 证据 |
|---|---|
| GUI 未进 `dist/` 发布包（v0.2.0 只有 headless `liikesim-rs.exe`） | `dist/RELEASE_NOTES.md`、`dist/使用说明.md` |
| CI 无真实窗口 job；GPU 上屏耗时不在无窗基准内 | `.github/workflows/ci.yml` `gui` job；`research/gui-g0-3-decision.md`；`TECH_DEBT.md` TD-228/229 残留 |
| GUI debug 全量测试 18 条既有 egui `TexturesDelta` 断言失败（按 `--release` 验收） | `DEV_LOG.md:122` |
| 无吸附/搜索/历史持久化 | `research/gui-g4-road-editor-matrix.md §5` |
| `gui/src/road_editor.rs` 2,953 行、`app.rs` 1,272 行、`control.rs` 1,064 行；编辑面板仍集中在一个模块 | 行数统计（`Get-Content | Measure-Object -Line`） |
| 应急车道 `emergency` 不落盘（原版行为；产品要求跨 reload 保留需扩 XML 属性） | `TECH_DEBT.md` TD-233（候选区唯一 GUI 项，待产品裁决） |
| 右侧「结果分析」需手动「刷新」；无原版「仿真结束自动弹结果」 | `reference/known-differences.md #42`；`gui/src/results_panel.rs` |

---

## 五、推荐后续开展方向

### P0（只改 GUI + 极少量 `network_edit`，不触 `src/sim.rs`，默认路径零影响）

1. **画布叠加层补全（A1–A5、A7）**：把 `FrameView/StaticView` 已知字段画出来——落石多边形、行人点/朝向、RSU 圆与 VSL 区、检测点标记与实时数值、车道覆盖层着色（限速/封闭/禁行/应急），外加编号显示开关与比例尺。全部是只读消费，无 schema 变更，可直接用现有 `--bench`/`gui_smoke_check.py` 回归。
2. **三个「主库已解析」的编辑模块（B 车辆输入 / 数据采集点 / RSU 静态）**：按 `NetworkEditModel` 现有模式（DTO + 字段校验 + `NetworkDoc` 字段级写回 + `save_and_validate`）扩 `RouteUpdate/LaneUpdate` 风格的结构；GUI 在「路网编辑」面板增表；`m4_with_dcp.xml` 作采集点编辑语料；`carInput` 的 `endTime` 改成会影响 `Network.end_time`，需在保存重载后校验。
3. **文件与体验小项**：加密/解密对话框（复用 `NetworkDoc` 包装识别）、最近文件/编辑历史落盘（小 JSON，放应用配置目录）、历史记录清空。
4. **发布与测试卫生**：`scripts/package_dist.ps1` 增 GUI 可执行（及字体说明）；排查 18 条 debug 测试失败（egui `TexturesDelta` debug 断言，应属 egui 版本行为而非产品缺陷，需钉版本/降级断言或在 CI 说明）；给 GUI 冒烟检查器在仓库根提供一键脚本。

### P1（需要主库增解析/增写回，仍不动默认仿真路径）

5. **静态信号配时编辑 + 信号配时 XML 导入/导出**：`network_edit` 增 `signalTimings`/`signalPhases` 编辑 DTO（按原版 `SignalTimingEdit.fxml` 字段：编号/相位/信号灯序列/红黄绿时长/周期/相位差），GUI 增表；导入/导出按原版 dialog 语义；G1 靠「不调用即零行为」守护。
6. **车辆路径 `carRoutes/staticCarRoutes` 编辑**：主库已解析 `static_routes`，编辑侧加 CRUD；画布点选路段序列（参考 `DrawCRLine`），并做「路径引用的路段/车道被删」校验。
7. **NMV 上屏（A6）**：`FrameView` 增 NMV 投影，`VIEW_SCHEMA_VERSION` 3→4 + ADR（按 TD-219/TD-223 先例），GUI 画 NMV 点/箭头。
8. **断面的编辑 + 画布 marker**、**绿化带编辑**、**路段类型表**、**冲突区域**、**车型模版**：每项先补 `NetworkDoc`/`Network` 解析与校验测试，再上 GUI 表。

### P2（产品裁决 / 大改动）

9. **画布建路与拓扑交互**：添加路段（`Routecreate`）、路口/路段/匝道连接器绘制（`Node.fxml` 一键生成、`RdConnectorEdit`/`RampConnectorEdit`）、画布节点拖拽联动路段端点、`rdConnector`/`rampConnector` 重建；统一接入撤销栈；属于结构性编辑，需显式 G1 影响评估。
10. **高倍速播放（8x–60x）**：worker 改「按 deadline 批量步进、每渲染帧一帧」，再放开档位（A8）。
11. **行人输入/行人区/斑马线/行人信号**：需要主库先解析 `pedInfos/pedAreas/zebraCrossings/pedInputs`（默认路网已有这些段）并决定是否复刻原版行人仿真的完整语义（当前 `known-differences.md #35/#37` 已登记「车辆不让行」「复位清行人」）。
12. **原版插件级功能**：信号控制机 / 配时计算 / 时段划分 / 双向绿波 / SUMO 导出 / 仿真设置（IDM 等新跟驰模型）——建议先做产品决策：默认 ❌ 不立项（依赖原版专有工具链或新内核模型），除非明确需要。
13. **架构整理**：`road_editor.rs` 按表格拆子模块（路线/车道/几何/节点/连接器/NMV），与 `app.rs` 的加载事务、`controller.rs` 的 worker 调度分开；现有 152 条 GUI 测试与 `--bench` 可作搬移护栏。

### 建议的第一刀（若要立刻开工）

选 **P0-1（画布叠加层）＋ P0-2 中的「车辆输入表」**：前者几乎零风险、用户可见收益最大（运行期加的落石/行人、检测点、车道覆盖层立即在图上可见）；后者补的正是原版左栏使用频率最高、且默认路网直接带 6 条数据、改了就能影响仿真（`endTime`）的编辑入口。

---

## 六、风险与口径提醒

- **G1 护栏**：编辑层只能经 `NetworkDoc` 字段级写回（`research/gui-g4-road-editor-matrix.md §4`）；默认构建轨迹 89,437,420 B 的 SHA256 是最终判据，不调用新编辑路径即逐字节不变。
- **视图 schema 升级**：任何 `FrameView/StaticView` 新字段（NMV 上屏）都要 `VIEW_SCHEMA_VERSION` +1、ADR、`API-SURFACE:` 声明、旧版本拒绝测试（TD-219/TD-223 的先例）。
- **原版语义边界**：`<node x/y/z>` 只是元数据；`emergency` 按原版不落盘（TD-233 待产品裁决）；行人/非机动车运行期约束见 `known-differences.md #35/#37/#38`。
- **不伪造**：`SimulationSettings` 的模型选择在原版是跟驰/换道模型切换，本仓内核只有一套 Krauss+LC2013，不能只做界面下拉而不生效。

---

## 七、证据与复现

- 原版 FXML 提取（只读 jar，未改原文件）：

```python
import zipfile, re
z = zipfile.ZipFile(r"D:\Desktop\ai-course\simapp-1.0.2.jar")
n = "BOOT-INF/classes/FXML/RootFXML.fxml"
txt = re.sub(r"\\u([0-9a-fA-F]{4})", lambda m: chr(int(m.group(1), 16)), z.read(n).decode("utf-8", "replace"))
print(txt)
```

- 原版菜单/右键/倍速/加密解密：`F:\rs\decompiled\com\nj\simapp\layout\RootLayout.java:283-553,752-1050,1234-1251`、`jfxcontroller\RootController.java:244-316,467-512,629-669`。
- 当前 GUI 顶栏/速度/绘制入口：`gui/src/app.rs:38,504-513,601-645`；`gui/src/controller.rs:26-28,158-161,553-595`；`gui/src/render.rs:115-223`。
- 当前编辑模型：`src/network_edit.rs:18-222`；主库路网字段：`src/network.rs` `pub struct Network`；视图字段：`src/sim/view.rs` `StaticView`/`FrameView`（`VIEW_SCHEMA_VERSION = 3`，`view.rs:59`）。
- 默认路网 XML 段计数（`runs/highM_decoded.xml`，base64 解包后）：`lane 11, connector 6, carInput 6, vehicleProperties 6, obu 6, route 5, signalTiming 4, rdConnector 3, node 2, carRoute 2, staticCarRoutes 2, rsu 1, trunkLine 1, pedInfos 1, pedAreas 1, zebraCrossings 1, pedInputs 1`。
- 既有决策/矩阵：`research/gui-g0-3-decision.md`、`research/gui-g3-results-matrix.md`、`research/gui-g4-road-editor-matrix.md`、`TECH_DEBT.md`（候选区仅剩 TD-233）。