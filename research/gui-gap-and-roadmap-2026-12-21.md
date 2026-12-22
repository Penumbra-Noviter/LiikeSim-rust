# GUI 板块缺口盘点与后续开展方向（调研笔记）

- 初版日期：2026-12-21；本次复核：2026-12-21，仓库基线 `049f4ed`（批次 162 的 P0 已交付，后续 CI 修复已合入）；
  2026-12-22 补记：批次 166（T-922A–B）已交付 NMV 上屏（P1-5），基线 `7459736`。
- 性质：研究笔记（非规范、非工单）。本次按当前工作区重排候选；任何开发项仍须从 `TO-TICKETS.md` 显式立项。
- 一手来源：
  1. 本仓源码：`gui/src/*.rs`、`src/network.rs`、`src/network_edit.rs`、`src/sim/view.rs`、`README.md`、`DEV_LOG.md`、`TECH_DEBT.md`；
  2. 原版 JavaFX 源码（CFR 反编译）：`F:\rs\decompiled\com\nj\simapp\{layout,jfxcontroller,menu,components}\...`；
  3. 原始 jar 内 FXML（`D:\Desktop\ai-course\simapp-1.0.2.jar` → `BOOT-INF/classes/FXML/*.fxml`，共 20 个，本文逐个提取了 `text/title` 属性）；
  4. 逆向文档：`F:\rs\docs\01_概览与架构.md`（§4 包职责、§5 主循环）。

---

## 一、结论摘要

1. **主链已通，编辑覆盖仍窄**：Rust GUI 已有查看器（G0/G1）、运行期控制（G2）、结果分析（G3）与路网编辑（G4）。批次 162 已新增车辆输入、数据采集点、静态信号配时三张编辑表；批次 164 新增车辆路径与静态路径表；对原版 13 个左栏模块，按严格模块口径约 **7/13 有至少部分入口**（路段、节点坐标、信号配时、车辆输入、数据采集点、车辆路径、非机动车输入）；普通连接器是右键菜单能力，不计入左栏 13 项。已覆盖的 7 项中，路段和节点仍不完整，信号配时只编辑静态 XML，未覆盖独立信号灯头实体；车辆路径画布选线已补（批次 165：右键起点/终点、typeId 限制、流量平均分配、双击复位、画布标记），无画布删除/拖拽已有标记。路段类型、冲突区域、车型模板、绿化带、行人输入、断面仍无完整编辑能力。
2. **已有数据上屏的首批工作已完成，剩余边界明确**：批次 162 已绘制障碍物、行人、RSU 覆盖圆、静态采集点、车道覆盖层、路段/连接器标注与比例尺，并提供图层开关；批次 166 已补 NMV 上屏（`FrameView.nmv`、`VIEW_SCHEMA_VERSION` 4 + ADR-16、`LayerOptions.nmv`/`draw_nmv`/菜单）；批次 168 已补检测器实时值上屏（`DetectorView.vehicle_num/average_speed`、schema 5 + ADR-17、`draw_detector_values`）；批次 171 已补路口编号（`NodeView.position`、schema 6 + ADR-18、`LayerOptions.node_numbers`）。剩余：RSU 位置仍按所属路段首条车道中点近似；NMV 未按类型分色/轨迹/检查器。
3. **主库已解析、编辑层未开放的首批三项已完成**：车辆输入、数据采集点、静态信号配时均已由 T-918A/C 增加 DTO、校验、字段级写回与编辑表。静态信号配时目前只改 XML，不改变运行期当前信号；导入/导出独立配时 XML 尚未接线。下一批宜转向「能直接交付用户的发布包」和「具备模型/数据前置的编辑能力」，而不是重复立项这三张表。
4. **深水区（需主库补解析/动内核）**：车辆路径 `carRoutes/staticCarRoutes` 文档表与画布选线已补（批次 164 T-920A/B + 批次 165 T-921A–C；无画布删除/拖拽标记）、行人输入 `pedInfos/pedAreas/zebraCrossings/pedInputs`（默认路网已有这些段，但 `src/network.rs` 对 ped/zebra/transect/greenbelt/expectedSpeed/queueCounter/trunk/drone 的解析命中为 0）、断面、绿化带、路段类型、冲突区域；`rdConnector`/`rampConnector` 重建；画布建路（添加路段）与节点拖拽联动端点。
5. **原版「插件/工具」类菜单不建议逐个复刻**：信号控制机（`TrafficControllerEdit.fxml`）、配时计算/时段划分（`TimeDivision.fxml`）、双向绿波工具（`FXML/greenwave/*`）、转为 SUMO 路网（依赖外部 SUMO bin）、测试碰撞、浏览器预览、软件激活——要么是原版专有工具链，要么与当前「Rust 重放 + socket 兼容」定位无关；建议列为产品裁决项（默认不立项）。
6. **交付与体验未闭环项已收窄（批次 163）**：`dist/` 现有 headless v0.2.0 与 GUI 独立包 v0.1.0（`liikesim-gui-0.1.0-win64.zip`，T-919B）；CI 已有 GUI release + debug 测试与无窗 egui 基准，真实窗口冒烟由本地 `tools/gui_smoke_check.py --archive` 复验（CI 仍无桌面窗口 job）；GUI debug 18 条 `TexturesDelta` 断言失败已修（T-919A，debug/release 均 176 绿，批次 165 后）。批次 162 已持久化最近路网与最近编辑文件列表，**没有持久化撤销/重做历史**。`road_editor.rs` 规模仍大，但单纯按行数拆文件没有独立用户收益，应由具体功能增长或可验证维护痛点触发。
7. **速度档位已扩展（批次 169 / T-925A）**：原版 1/2/4/8/10/20/30/60 倍，Rust GUI 现提供 0.5/1/2/4/8/10/20/30/60 倍；worker 改为「按步长截止 + 批量补步（上限 64/次）+ 16 ms 帧节流」，`step_batch` 连推多步只构建一帧，`seq` 仍为物理步计数。

---

## 二、原版 JavaFX GUI 能力基线（一手）

### 2.1 顶栏菜单（`RootFXML.fxml`，`\uXXXX` 解码后可见项）

| 菜单 | 项 | 备注 |
|---|---|---|
| 文件 | 导入、保存、另存为、退出 | `新建/上传` 在 FXML 里 `visible="false"` |
| 列表→路网 | 路口连接器、交叉口、（干线设置 visible=false） | 表格式列表 |
| 基本数据 | 加载数据 |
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

## 三、当前 Rust GUI 已覆盖（原始基线 `ce96ab7`；批次 162 后 GUI release 测试 163 条）

| 块 | 现状 | 证据 |
|---|---|---|
| 查看器 | 默认/打开路网；播放/暂停/单步/复位；0.5–60x；画布及批次 162 的障碍物/行人/RSU/采集点/车道覆盖层/编号/比例尺（批次 166 NMV、168 检测器实时值）；车辆检查器、信号面板、事件面板、实时曲线；最近路网记录已落盘 | `README.md`；`gui/src/{app,render,interp,inspect,signals,events,plot,fonts,net_picker,prefs}.rs` |
| 运行期控制 | 信号相位切换/状态/时长、车道限速/开闭/限行、RSU 目标限速、障碍物（仅落石，主库 `ROCK_TYPE` 硬编码「落石」）、行人添加/移动/移除（待落地语义）；控制结果日志（50 条） | `gui/src/{control,control_panel}.rs`；`src/obstacle.rs:30-44` |
| 结果分析 | 9 张全局图（6 原 + 相位通行能力/相位延误/路口总延误）＋输入路段/车道后的 3 张周期图；CSV 导出（queue/trajectory；周期 simdelay/simStopTimes）；单图 SVG/PNG | `research/gui-g3-results-matrix.md`；`gui/src/{results,results_panel,chart_export}.rs` |
| 路网编辑（G4） | 路段/车道/几何/节点坐标/普通连接器/NMV/车辆输入/采集点/静态信号配时表/RSU 表；撤销重做（100 步）、差异预览、保存/另存为/重载与校验写回；最近编辑文件列表已落盘，撤销栈不落盘 | `gui/src/road_editor.rs`；`src/network_edit.rs`；`research/gui-g4-road-editor-matrix.md` |
| 文件与验证 | 加密/解密对话框；最近路网/最近编辑文件列表写入配置；CI GUI release 构建/测试/无窗布局基准；本地窗口冒烟与 WorkingSet 检查 | `gui/src/{netfile,prefs}.rs`；`.github/workflows/ci.yml`；`research/gui-g0-3-decision.md` |

---

## 四、缺口矩阵

### A. 画布 / 查看器（批次 162 已完成首轮消费；以下列出剩余缺口）

| # | 缺口 | 数据是否可达 | 说明 / 证据 | 量级 |
|---|---|---|---|---|
| A1 | 障碍物（落石多边形）不上屏 | ✅ 已完成（T-918B） | 落石多边形/圆点按可用几何绘制 | — |
| A2 | 行人不上屏 | ✅ 已完成（T-918B） | 绘制行人点与速度方向 | — |
| A3 | RSU 圆/控制区不上屏 | ✅ 已完成（T-918B） | 按所属路段首条车道中点近似定位覆盖圆；不是精确 RSU 坐标 | — |
| A4 | 数据采集点/实时检测器值 | ✅ 已完成（批次 162 静态采集点；批次 168 / T-924A 实时值） | `FrameView.detectors` 增当前秒 `vehicle_num`/`average_speed`（`VIEW_SCHEMA_VERSION` 4→5 + ADR-17），GUI `draw_detector_values` 在采集点旁显示 `"{n}辆 {v:.1}m/s"`（随 `capture_points` 图层）；历史曲线仍在结果面板 | — |
| A5 | 车道运行期覆盖层无高亮 | ✅ 已完成（T-918B） | 封闭/限行/限速覆盖层按状态着色 | — |
| A6 | NMV 智能体不上屏 | ✅ 已完成（批次 166 / T-922A，`7459736`） | `FrameView.nmv: Vec<NmvView>`（按 id 升序、`angle` 度口径、只读投影 `NmvRuntime::agents()`）、`VIEW_SCHEMA_VERSION` 3→4（ADR-16，旧 1/2/3 被拒）、GUI `LayerOptions.nmv`（默认开）/`draw_nmv`（圆点+朝向短线、外部个体外圈、非有限 skipped）/菜单「非机动车（NMV）」；未做类型分色/轨迹/检查器 | — |
| A7 | 路段/连接器/路口编号显示开关、比例尺（10/20/50/100 m） | ✅ 已完成（批次 162 路段/连接器编号与比例尺；批次 171 / T-927A 路口编号） | `NodeView.position: Option<[f64;2]>` 按原版 `NodeUI.showNo` 端点平均（`Network.road_nodes` 增量解析 up/downNodeId，rdConnector 端点路段排除；`VIEW_SCHEMA_VERSION` 5→6 + ADR-18）；GUI `LayerOptions.node_numbers`/`draw_labels` 三元组/`OverlayStats.node_labels`/菜单「显示路口编号」；`rampConnector` 未解析（排除集只含 rdConnector）、无 up/downNodeId 的旧路网 `position=None` | — |
| A8 | 倍速档位 8/10/20/30/60x | ✅ 已完成（批次 169 / T-925A） | `MAX_SPEED` 16→60、`SPEED_CHOICES` 9 档；worker `next_step` 截止 + `steps_due` 批量补步（≤64/次）+ `next_frame` 帧节流（16 ms）；`WorkerCore::step_batch(n)` 连推 n 步只构建一帧，seq 每步 +1、recorder 每步记账、到 `end_time` 即停 | — |
| A9 | 检查器字段与选中对象类型 | ✅ 已完成（批次 172 / T-928A） | `inspect::Target` 五类（Vehicle/Road/Signal/Rsu/CapturePoint）、`pick_target` 优先级 车辆 → 信号节点（`NodeView.position`）→ 采集点 → 路段（车道中心线，容差含半宽）→ RSU（近似圆心圆内）；`InspectorReport` 枚举：路段（车道摘要）/信号（相位 + 运行期灯色）/RSU/采集点（当前秒检测器值）；`inspector_ui` 分派；`render::rsu_anchor_world` 共用 | — |
| A10 | 背景图片（原版 `imageviews`、添加/锁定/删除） | ⛔ 产品裁决：不实现（2026-12-22） | 画布绘制需图片解码（PNG/JPEG）；本仓 `Cargo.toml`/`Cargo.lock` 零 diff 硬门禁禁止新增依赖，且无自实现解码器的价值；`NetworkDoc` 已能原样保留 `<imageviews>` 段 | 需新增依赖（当前不可执行） |

### B. 编辑器：原版左栏 13 个模块的覆盖（约 6/13 有至少部分入口）

| 原版模块 | 现状 | 缺口/依赖 | 量级 |
|---|---|---|---|
| 路段（RouteEdit/Routecreate） | 部分：名称/描述/通行能力/宽度/等级/车道数±/几何/`geom`；**无新建路段、无删除路段、无类型/显示类型/层/起始结束高度/Z 偏移/厚度、无上/下游节点号编辑**（`up_node_id/down_node_id` 只读，`RouteUpdate` 无此字段，`src/network_edit.rs:29-42`） | 画布建路＝拓扑交互，需主库 `add_route/remove_route`（引用与 G1 影响评估） | L |
| 路段类型 | ⛔ 产品裁决：不实现（2026-12-22） | 原版 `RdsectTypeApiUtils` 走外部 HTTP API（`URLPath.BASE_URL + "rdtype/"` 的 `all`/`saveAll`），不是路网 XML；离线编辑器无可对接服务 | 外部服务依赖 |
| 交叉口节点 | 部分：仅 `x/y/z` 元数据表；无画布拖动联动端点、无「一键生成连接器」（按进出口方向批量生成） | 节点拖拽联动端点是已登记未立项候选（`research/gui-g4-road-editor-matrix.md §5`）；需单独产品/技术决策后立项 | M–L |
| 冲突区域 | ⛔ 产品裁决：不实现（2026-12-22） | `ConflictService` 仅从几何/运行数据计算展示，无保存/读取路径（无 XML 段）；属分析视图而非编辑数据 | 派生数据 |
| 信号灯头 / 信号配时 | 静态 `signalTimings` 编辑表 ✅ 批次 162；运行期当前相位/状态/时长可控；导入/导出配时 XML、独立信号灯头实体表、`PhaseStateEdit`、配时计算/控制机/时段划分未做 | T-918A/C 完成 DTO、校验、写回与 GUI 表；导入/导出 XML 可在现有模型上接线；控制机/配时计算需单独产品与内核评估 | M（导入/导出）／L（控制机/配时计算） |
| 车型模版 | ⛔ 产品裁决：不实现（2026-12-22） | `<carInput><vehicleProperties>` 已原样保留（不编辑）；原版「保存/重置车型参数配置」写全局配置文件（`ConfigLoadUtils.saveVehProConfig`），不是路网 XML；独立车型模板表依赖外部服务 | 配置/外部服务 |
| 车辆输入 `carInputs` | ✅ 批次 162 | T-918A/C 已加 DTO、CRUD、字段校验、写回与 GUI 表；保存前经 `save_and_validate` 校验 reload 后的 `end_time` | — |
| 车辆路径 `carRoutes/staticCarRoutes` | ✅ 批次 164/165（T-920A/B、T-921A–C） | 主库 DTO/CRUD/校验 + `RouteEdit.type_id` 只读 + GUI 车辆路径表/静态路径子表 + 画布选线（右键起点/终点、`location` 弧长、`nodeId` 来源、编号 max+1、流量整数平均分配 1→100/2→50-50/3→33-33-34、`typeId` 6/8/9 拒绝、双击复位起点、品红/蓝跨路标记、失败回滚/一步撤销）；原版 `DrawCRLine` 的 JavaFX 像素级线宽/高亮未复刻，画布删除/拖拽已有标记未做 | ✅ 文档表 + 画布选线完成；无画布删除/拖拽标记 |
| 绿化带 | ✅ 批次 175 / T-931A：主库 `GreenbeltEdit`（`<greenbelts><greenbelt num/geom/greenbeltWidth>` 增删改查、未知属性/子节点保留、`parse_geom_text`/`format_geom` 复用）；GUI「绿化带（greenbelts）」折叠表（编辑/新增/删除/撤销/diff/草稿关闭确认） | 画布绘制/拖拽绿化带未做（仅 XML 编辑表）；`Network` 不解析绿化带（仿真核不消费） | 画布交互（可选） |
| 数据采集点 `dataCapturePoints` | ✅ 批次 162 | DTO/CRUD/写回/GUI 表与画布位置标记已做；仍可改善画布选点交互 | — |
| 行人输入 / 行人区 / 斑马线 / 行人信号 | ✅ XML 编辑完成（批次 181 / T-937A–B：`PedAreaEdit` + `PedInputEdit` + GUI 两张折叠表；批次 182 / T-938A–B：`ZebraCrossingEdit` 9 属性 + GUI「斑马线（zebraCrossings）」折叠表） | 画布框选/绘制斑马线、行人信号灯运行时、行人仿真独立开关未做；`Network` 仍不解析（仿真核不消费） | 画布/仿真开关（可选） |
| 断面 `transects` | ✅ 批次 176 / T-932A：主库 `TransectEdit`（`<transects><transect roadNo/transectNo/transectName/location/coordinates/sectionIndex>` 增删改查、未知属性/子节点保留、校验）；GUI「断面（transects）」折叠表（编辑/新增/删除/撤销/diff/草稿关闭确认） | 画布绘制/拖拽断面未做（仅 XML 编辑表）；`Network` 不解析断面（仿真核不消费） | 画布交互（可选） |
| 非机动车输入 | ✅ 已编辑（6 属性 CRUD）；NMV 运行时已随批次 161 完整复刻；NMV 已上屏（批次 166，见 A6） | — | — |
| （附加）RSU 静态 | ✅ 批次 170 / T-926A：主库 `RsuEdit` + `rsu()/add_rsu/update_rsu/remove_rsu`（最后一条有效 `<rsu>`、读取口径对齐 `handle_rsu`、未知属性/未知子节点保留）；GUI「RSU（rsus）」折叠表（编辑/新增/删除、撤销重做、diff、草稿关闭确认） | 画布右键「新增 RSU」未做（折叠表已可新增/编辑/删除）；多 RSU 同时编辑未做 | 画布右键交互（可选） |
| （附加）连接器 | 普通 connector 增/删/重建 ✅；**`rdConnector`/`rampConnector` 只保留不重建** | 已登记未立项候选 | M |
| （附加）其他 XML 段 | ✅ 批次 177 / T-933A：`queueCounters`（`QueueCounterEdit` 六属性增删改查 + GUI 折叠表；原版写侧误用 `allExpectedSpeeds` 判空的 bug 不复刻）；✅ 批次 178 / T-934A：`expectedSpeeds`（`ExpectedSpeedEdit` 15 属性增删改查 + GUI 折叠表）；✅ 批次 183 / T-939A：`trunkLine`（`TrunkLineEdit` 六属性，`<root>` 直接子元素）+ `droneRoutes`（`DroneRouteEdit` 八属性）增删改查 + GUI「干线（trunkLine）」「无人机航线（droneRoutes）」折叠表（原版菜单多被注释未启用，但用户点名立项）；`imageviews` 需图片解码依赖（见 A10） | 仅 `imageviews` 未做（图片解码依赖阻塞） | — |

**属性覆盖细化**：

- `route` 原版 22 属性（`research/gui-g4-road-editor-matrix.md §1`）：当前可改 6 个 + `geom/length` + `laneNum` ±；不可改：`type/typeId/priority/spreadType/endOffset/distance/createTime/updateTime/bikeLaneWidth/startHeight/endHeight/upNodeId/downNodeId`（`up/downNodeId` 在 `RouteEdit` 只读）。
- `lane` 原版 30 属性：当前可改 11 个（speed/width/acceleration/allow/disallow/changeLeft/changeRight/nodeId/inputLeftLine/inputRightLine + 应急线）；不可改：`detectorId/direction/adjacentNodeId/adjacentNodeName/geom/laFunction/roadsegName/shape/type/isLocateLamp/isMixedLane/isRightSpecial/endOffset/leftRealLineLen/typeNo/duration`。

### C. 文件 / 全局菜单 / 体验

| 缺口 | 说明 | 量级 |
|---|---|---|
| 路网文件加密/解密对话框 | ✅ 已完成（T-918D）：标准 Base64 转换、同目录输出与 GUI 对话框 | — |
| 信号配时 XML 导入/导出 | 原版 `RootLayout.java:292-330`；需先有静态信号编辑模型 | M（依赖 B 信号配时） |
| 历史记录菜单（清空记录） | ✅ 部分完成（批次 179 / T-935A）：`RoadEditor.history` 记录成功变更命令（中文标签、最新在前、上限 200，含撤销/重做）+ 顶栏「历史记录」列表与「清空记录」 | 原版全局跨模块 `HistoryRecord` 汇总未做（仅编辑器命令）；不持久化/不回放/不点击跳转 | — |
| 最近编辑/最近打开落盘 | ✅ 已完成（T-918D）：最近路网与最近编辑文件列表写入配置；编辑撤销栈仍为内存状态 | — |
| 左下角数据列表（表格浏览） | ✅ 部分完成（批次 174 / T-930A）：底部页签「事件 / 路网对象」，分组列出路段/车道/连接器/节点/信号/RSU/采集点/车辆并点击联动检查器 | 原版「层 / 背景」页签未做（背景图片需图片解码依赖，另议）；编辑仍在「路网编辑」面板 | — |
| 仿真设置（跟驰/换道模型选择） | ⛔ 产品裁决：不实现（2026-12-22） | 原版 `SimulationSettings.fxml`；主库仅 Krauss+LC2013 一套实现，选 IDM/CACC/Platoon 需内核先实现（当前未做）；不伪造无效果下拉 | 产品裁决；内核依赖 |
| V2X 开关、保存/重置车型参数 | ⛔ 产品裁决：不实现（2026-12-22） | V2X 开关只翻转 `RootLayout.containV2X` 并改菜单文字，全仓无消费点（原版空转开关）；保存/重置车型参数写全局配置文件（非路网 XML） | 原版空转/配置 |
| 双向绿波工具、信号控制机、配时计算/时段划分、SUMO 导出、测试碰撞、浏览器预览、非机动车仿真测试、软件激活 | 原版插件/工具；多数依赖原版专有工具链或外部 SUMO；建议默认不立项 | 产品裁决 |
| 行人仿真独立开关（`行人仿真` 菜单） | 原版行人区/斑马线独立仿真控制 | 与 B 行人输入同批 |

### D. 工程 / 发布 / 验证

| 缺口 | 证据 |
|---|---|
| GUI 未进 `dist/` 发布包 | ✅ 已完成（批次 163 / T-919B）：`scripts/package_gui_dist.ps1` 产出 `dist\liikesim-gui-0.1.0-win64.zip`（exe/使用说明/OFL/样例路网/BUILD_INFO/SHA256SUMS），不改 headless `package_dist.ps1` 产物与说明 |
| CI 无真实窗口/GPU 上屏 job；当前有 Windows GUI debug+release build/test 与无窗 egui 基准 | `.github/workflows/ci.yml`（批次 163 增 debug test）；`research/gui-g0-3-decision.md`；真实窗口/归档冒烟由本地 `tools/gui_smoke_check.py [--archive]` 运行（批次 163 新增归档模式） |
| GUI debug 全量测试 18 条既有 egui `TexturesDelta` 断言失败 | ✅ 已修（批次 163 / T-919A）：无头 `run_ui` 输出显式清空 `textures_delta`；debug/release 各 180 绿（批次 166 后），CI 双档覆盖 |
| 无吸附/搜索/撤销历史持久化 | ✅ 部分完成（批次 180 / T-936A）：几何区路段搜索（编号/名称过滤下拉）与拖拽吸附（12px 容差、可开关）；撤销/重做栈仍不持久化（产品裁决：内存态撤销即可，不落盘）；最近编辑文件列表已落盘 |
| `gui/src/road_editor.rs` 2,953 行、`app.rs` 1,272 行、`control.rs` 1,064 行；编辑面板仍集中在一个模块 | 行数统计（`Get-Content | Measure-Object -Line`） |
| 应急车道 `emergency` 不落盘（原版行为；产品要求跨 reload 保留需扩 XML 属性） | `TECH_DEBT.md` TD-233 已按原版不落盘复核关闭（批次 168） |
| 右侧「结果分析」需手动「刷新」；无原版「仿真结束自动弹结果」 | ✅ 部分完成（批次 173 / T-929A）：打开面板与到达 `end_time` 自动发 `RefreshResults`（不自动弹面板、不自动写文件，#42 保持）；仍可手动刷新 | `reference/known-differences.md #42`；`gui/src/{app,results_panel}.rs` |

---

## 五、推荐后续开展方向

### P0（已完成；不再作为后续计划）

批次 162 的 T-918A–D 已交付：车辆输入/数据采集点/静态信号配时三张表、障碍物/行人/RSU/采集点/车道覆盖层/编号/比例尺、加密/解密对话框、最近路网与最近编辑文件列表持久化及菜单接线。

| 原 P0 项 | 当前结果 | 未覆盖边界 |
|---|---|---|
| 画布叠加层、标注与比例尺 | ✅ T-918B + 批次 166/168/171 | 检测器实时值、NMV、路口编号已补；RSU 坐标仍近似；节点位置用端点平均（原版口径） |
| 车辆输入/采集点/静态信号配时编辑 | ✅ T-918A/C | 信号配时只改 XML；独立 XML 导入/导出未接线 |
| 加密/解密、最近文件与编辑历史落盘 | ✅ T-918D | 最近文件列表已持久化；撤销栈与全局历史记录未持久化 |
| GUI 发布与测试卫生 | ✅ 已完成（批次 163 / T-919A–B） | GUI 已进 dist；CI 双档测试 + 无窗基准；真实窗口由本地 `gui_smoke_check.py` 复验 |

验收证据：GUI release 163/163、`gate --full` 13/13、窗口冒烟 PASS、G1 不变；详见 `DEV_LOG.md`〈批次 162〉和 `TO-TICKETS.md`。

### P1（建议先完成交付闭环，再扩编辑能力）

1. **GUI 进入发布包**（✅ 批次 163 / T-919B `51cdc57`）：新增 `scripts/package_gui_dist.ps1` 产出 `dist\liikesim-gui-0.1.0-win64.zip`（exe/使用说明/OFL/样例路网/BUILD_INFO/SHA256SUMS）；`default_network_path` 增 exe 同目录 `sample/m4_with_dcp.xml` 回落使解压目录不带 `--net` 可打开随包样例；headless `package_dist.ps1` 未改、产物/说明无回归。验收：干净解压可启动、打开随包/用户路网、退出正常（`gui_smoke_check.py --archive` PASS）。
2. **完成 GUI 验证闭环**（✅ 批次 163 / T-919A `a94eb6d`）：18 条 debug `TexturesDelta` 失败根因 = 无头 `ctx.run_ui` 的 `FullOutput.textures_delta` 未清空触发 epaint debug Drop 断言；已修（测试 helper + bench 生产输出清空 + 回归测试），CI `gui` job 同时跑 debug 与 release 测试；`gui_smoke_check.py` 增 `--archive` 对发布包干净解压目录做窗口冒烟。**剩余边界**：CI 真实窗口/GPU job 仍不做（runner 桌面能力未证），真实窗口由本地复验。
3. **信号配时 XML 导入/导出**（✅ 批次 163 / T-919C `c1ac97d`）：真实原版格式已核对（`example_timing_zl.decoded.xml` 入库为 `tools/golden/timing_xml/example_timing_zl.xml`）；主库 `NetworkEditModel::export_signal_timing_xml`/`import_signal_timings_xml`（明文/Base64/整份路网、6 必填 + `pedPhaseState`/`offset` 缺省、失败原子、真实样例 8 条往返）；GUI 信号配时区导入/导出入口与撤销接线。**剩余边界**：导入空 `<signalTimings/>` 拒绝（不清空）；只改静态 XML、不改运行期当前信号；原版控制机/配时计算仍属产品裁决。
4. **车辆路径编辑**（✅ 批次 164 / T-920A `7d5c540`+评审修复 `9a2bc1d` + T-920B `0825961`+评审修复 `92bc03e`）：主库 `CarRouteEdit`/`StaticCarRouteEdit` DTO、`car_routes()/static_car_routes()` 视图与 CRUD/校验（`carRouteNo` 唯一、同父 `staticCarRouteNo` 唯一、`static.carRouteNo==parent`、`roadNo`/`desRoadNo` 必须存在、`volume` 非负整数、父编号变更级联、失败原子不改文档/表/dirty）；GUI 车辆路径折叠表 + 按父展开静态路径表（新增/应用/删除、撤销/差异/保存、草稿关闭确认、差异按编号匹配）；真实默认路网 2 父各 1 子 + `example_net_zl.decoded.xml` 4 父各 3 子片段往返通过。**画布选线**（✅ 批次 165 / T-921A `bc56409` + T-921B `038f0c7` + T-921C `ad016f5`）：`RouteEdit.type_id` 只读；右键路段创建起点/追加静态终点（`location` 沿车道中心线弧长、`nodeId` 取路段 `downNodeId`/父节点、编号 max+1、同父 `volume` 整数平均分配、`typeId∈{6,8,9}` 起点/终点拒绝、双击复位起点、品红/蓝跨路标记、失败回滚/一步撤销）；`car_route_pick_parent` 不入撤销快照，表格改号/删父/撤销后按有效父回退起点态。**剩余边界**：画布删除/拖拽已有标记未做（表格删除已支持）；原版起点 `typeId` 分支漏 `return` 与编号取「最后一条+1」按修正处理（文档记录）；`volume` 允许 >100（真实样例 raw 值，原版读取按同父累计截断，本编辑器保序不截断），相对流量合计≠100% 仅 GUI 提示、不阻断编辑。
5. **NMV 上屏**（✅ 批次 166 / T-922A–B，`7459736`）：`FrameView` 新增 `nmv: Vec<NmvView>`（`id`/`x`/`y`/`angle`（度）/`speed`/`type_id`/`external_controlled`，按 id 升序；无运行时/无个体为空表），`VIEW_SCHEMA_VERSION` 3→4 + ADR-16，旧 schema 1/2/3 被拒；`SOURCE_FIELD_BINDINGS` 增 `NmvAgent → NmvView`（18 条/17 DTO）；GUI 新增 `LayerOptions.nmv`（默认开）、`OverlayStats.nmv_drawn/nmv_skipped`、`draw_nmv`（圆点+朝向短线、外部个体外圈、非有限 skipped）与「图层/标注 → 非机动车（NMV）」复选框；不改 `src/sim.rs`/`Cargo.*`/`LS_*`，G1 逐字节不变。剩余边界：类型分色/图例/轨迹/选中检查器未做。

### P2（依赖领域数据、交互设计或产品裁决）

6. **剩余路网编辑模块**：✅ 已交付 绿化带（批次 175）、断面（批次 176）、排队计数器（批次 177）、期望速度（批次 178）、行人区/行人输入（批次 181）、斑马线（批次 182）；路段类型（外部 HTTP API）/冲突区域（派生数据）/独立车型模板（全局配置）按 §八 裁决不实现。
7. **拓扑交互**：新增/删除路段、节点拖拽联动端点、`rdConnector`/`rampConnector` 重建。依赖引用约束核验与 G1 影响分析；验收证明失败操作回滚、撤销/重做闭环、保存重载拓扑一致。**决策文档已出**（`research/gui-topology-decision.md`，批次 186，未写码）；推荐分期与待裁决的开放问题见该文档 §5/§7，拍板后拆票。
8. **高倍速播放**：仅在用户明确需要 8x 以上后立项。先定义 deadline 与仿真步数、UI 帧刷新关系；验收需证明仿真时钟推进率、控制响应和事件/结果完整性，不只验证按钮显示。
9. **原版插件级功能**：信号控制机、配时计算/时段划分、双向绿波、SUMO 导出、新跟驰/换道模型等依赖产品价值与外部/内核能力，维持未立项状态。
10. **路网编辑器拆分**：只列观察项，不以文件行数作为立项理由。触发条件应是具体变更导致定位/测试/维护成本可量化；验收要求行为零变化并通过现有 GUI release 测试。

### P0 后建议顺序

1. ~~先做 **GUI 发布包与验证闭环**~~ ✅ 批次 163（T-919A/B，`a94eb6d`/`51cdc57`）已完成；剩余仅 CI 真实窗口 job（未证 runner 桌面能力，本地复验）。
2. ~~再做 **信号配时 XML 导入/导出**~~ ✅ 批次 163（T-919C，`c1ac97d`）已完成。
3. ~~下一步候选：**NMV 上屏（P1-5）**~~ ✅ 批次 166（T-922A–B，`7459736`）已交付：`FrameView.nmv`、schema 4 + ADR-16、GUI 图层与测试；车辆路径编辑 P1-4 已由批次 164 完成文档表、批次 165 完成画布选线，剩余仅画布删除/拖拽已有标记等增强。大型编辑模块随后按真实样例和引用复杂度逐项拆分。

上述是研究建议，不代表已立项。技术债候选区已清零（TD-233 应急车道按原版不落盘、TD-238 既有编辑表草稿守卫均已在批次 168 / 167 复核关闭）。

---

## 六、风险与口径提醒

- **G1 护栏**：编辑层只能经 `NetworkDoc` 字段级写回（`research/gui-g4-road-editor-matrix.md §4`）；默认构建轨迹 89,437,420 B 的 SHA256 是最终判据，不调用新编辑路径即逐字节不变。
- **视图 schema 升级**：任何 `FrameView/StaticView` 新字段（NMV 上屏）都要 `VIEW_SCHEMA_VERSION` +1、ADR、`API-SURFACE:` 声明、旧版本拒绝测试（TD-219/TD-223 的先例）。
- **原版语义边界**：`<node x/y/z>` 只是元数据；`emergency` 按原版不落盘（TD-233 已复核关闭）；行人/非机动车运行期约束见 `known-differences.md #35/#37/#38`。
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
- 当前编辑模型：`src/network_edit.rs` `NetworkEditModel`；主库路网字段：`src/network.rs` `pub struct Network`（含 `road_nodes`）；视图字段：`src/sim/view.rs` `StaticView`/`FrameView`（`VIEW_SCHEMA_VERSION = 6`，批次 171 / ADR-18 起；`FrameView.nmv` 为 NMV 投影、`FrameView.detectors[].vehicle_num/average_speed` 为当前秒检测器值、`NodeView.position` 为路口编号位置）。
- 默认路网 XML 段计数（`runs/highM_decoded.xml`，base64 解包后）：`lane 11, connector 6, carInput 6, vehicleProperties 6, obu 6, route 5, signalTiming 4, rdConnector 3, node 2, carRoute 2, staticCarRoutes 2, rsu 1, trunkLine 1, pedInfos 1, pedAreas 1, zebraCrossings 1, pedInputs 1`。
- 既有决策/矩阵：`research/gui-g0-3-decision.md`、`research/gui-g3-results-matrix.md`、`research/gui-g4-road-editor-matrix.md`、`TECH_DEBT.md`（候选区已清零）。

---

## 八、剩余项裁决（2026-12-22，批次 182 后）

> 批次 163–182 已交付：A4–A9 查看器/上屏/检查器、历史记录菜单、结果分析自动刷新、左下角数据列表、路段搜索与几何吸附、
> 路网编辑器的 RSU/绿化带/断面/排队计数器/期望速度/行人区/行人输入/斑马线 XML 表。技术债候选区为 0。
> 下表是**不立项/不可执行**的剩余项及依据（已逐条核对原版实现与仓库门禁）：

| 剩余项 | 裁决 | 依据 |
|---|---|---|
| A10 背景图片（`imageviews`） | 不实现（依赖门禁阻塞） | 绘制需 PNG/JPEG 解码；`Cargo.toml`/`Cargo.lock` 零 diff 硬门禁禁止新增依赖；`NetworkDoc` 已原样保留段 |
| 路段类型 | 不实现（外部服务） | 原版 `RdsectTypeApiUtils` 走 `URLPath.BASE_URL + "rdtype/"` 的 HTTP API（`all`/`saveAll`），非路网 XML |
| 冲突区域 | 不实现（派生数据） | `ConflictService` 仅从几何/运行数据计算展示，无保存/读取路径 |
| 独立车型模板 / 保存重置车型参数 | 不实现（配置/外部） | `<carInput><vehicleProperties>` 原样保留；原版「保存/重置车型参数配置」写全局配置文件（`ConfigLoadUtils.saveVehProConfig`） |
| V2X 开关 | 不实现（原版空转） | 只翻转 `RootLayout.containV2X` 并改菜单文字，全仓无消费点 |
| 仿真设置（跟驰/换道模型选择） | 不实现（内核依赖） | 主库仅 Krauss+LC2013 一套实现；不伪造无效果下拉 |
| 原版插件级功能（信号控制机、配时计算/时段划分、双向绿波、SUMO 导出等） | 不立项（产品裁决） | 依赖原版专有工具链或外部 SUMO；研究建议默认不立项 |
| 拓扑交互（新增/删除路段、节点拖拽联动端点、`rdConnector`/`rampConnector` 重建） | 未立项；**决策文档已出**（`research/gui-topology-decision.md`，批次 186） | 推荐分期与开放问题见决策文档 §5/§7；待用户拍板后拆票，G1 零影响 |
| 撤销/重做栈持久化 | ✅ 批次 184 已交付（ADR-19，`editor_session.json`） | 编辑器会话整栈（baseline/current + undo/redo + model_dirty）持久化，重启恢复；损坏/版本/源文件变化一律丢弃 |
| `trunkLine` / `droneRoutes` 编辑 | ✅ 批次 183 已交付 | 主库 `TrunkLineEdit`（`<root>` 直接子元素 6 属性）/`DroneRouteEdit`（`<droneRoutes><droneRoute>` 8 属性）增删改查 + GUI 两张折叠表；原版菜单多被注释未启用，用户点名立项后交付。剩余：真实 `droneRoutes` 语料缺口（TD-242） |
| 画布级交互（画布框选斑马线/绿化带/断面、右键新增 RSU、画布删除/拖拽车辆路径标记、行人仿真独立开关） | ✅ 部分完成（批次 185 / T-941A）：画布拖拽/右键删除车辆路径标记、右键新增 RSU（两个复选框开关，默认关）；画布框选/绘制斑马线/绿化带/断面未做；行人仿真独立开关不做（`Network` 不解析 `pedInfos`，内核无消费点） | 剩余仅画布绘制类交互（成本高、未立项） |
| 路网编辑器拆分 | 观察项 | roadmap §五 P2 第 10 条：仅具体变更导致定位/测试/维护成本可量化时触发 |
