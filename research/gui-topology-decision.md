# GUI 拓扑交互决策（新增/删除路段、节点拖拽联动、rdConnector/rampConnector 重建）

- 写于：2026-12-22（批次 186；`research/` 入库文件）
- 状态：**决策文档（未立项、不写码）**——本文件只记录原版事实、现状、引用约束、备选方案与推荐分期；
  后续拆票立项前须由用户对 §7 的开放问题拍板。
- 输入：`research/gui-gap-and-roadmap-2026-12-21.md` §五 P2 第 7 条 / §八「拓扑交互」行；
  `research/gui-g4-road-editor-matrix.md` §5；handoff（2026-12-22 05:48）§3.5。
- 原版事实源：`F:\rs\decompiled`（CFR 反编译 Java，2026-12-22 核对）。

## 1. 结论摘要

| 能力 | 推荐 | 说明 |
|---|---|---|
| 新增路段 | 主库 `add_route`（编号 max+1 默认、用户可改；车道/几何/节点引用最小字段集） | 不自动建连接器/节点 |
| 删除路段 | **默认阻断 + 显式级联**（`DeletePolicy::{BlockOnDependents, Cascade}`） | 比原版「静默留悬空引用」更安全 |
| 节点拖拽联动端点 | `move_node_linked`（节点 x/y 平移 → 同 `upNodeId` 路段首点 / 同 `downNodeId` 路段末点平移） | 原版只有图元平移，联动是本实现新增产品能力 |
| `rdConnector`/`rampConnector` 重建 | **维持只读保留 + 引用阻断**（现状），不重建 | 待单独核对 `RdConnector`/`RampConnector` 几何与 `linkIndex` 语义后再议 |

四者均只改编辑模型（保存时写 XML），不改 `src/network.rs`/`src/sim.rs`，**G1 不受影响**（见 §6）。
建议拆 4 票（§5），全部未立项。

## 2. 原版事实（`F:\rs\decompiled` 一手）

### 2.1 新增路段（`jfxcontroller/RouteCreateController.java:97-269`、`components/route/Route.java:221-231`）

- 默认编号：`routeList` 为空 ⇒ `1`，否则 `Collections.max(roadNo) + 1`；可改，重复编号弹「路段ID重复」拒绝。
- `new Route()` 默认：`roadNo=1`、`laneNum=1`、`length=100.0`、`width=50.0`、`type=1`（`Route.java:221-231`）。
- 车道：`laneList` 为空时补一条 `Lane(laneNo=1, roadNo, width=3.5, direction=2)`（`RouteCreateController:247-250`）；
  `laneNum` 变化按 `newLane(laneNo, laneNo, 3.5, roadNo, direction)` 追加 / 从尾部删除（`:252-267`）。
- `width` 重算 = Σ 各车道 width（`:210-214`）；`typeId` 来自下拉框（默认 `1.城市道路（机动车道）`）；
  `name=="" && typeId==9` ⇒ 自动写 `收费站`（`:207-209`）。
- 确认后：`RouteEventsUtils.checkRouteLength` 校验长度、`drawRoute.drawRoute(newRoute, "startLoad")`、
  `updateLengthAndGeom()`，加入 `routeList` / `drawPane`。**不自动创建连接器、不自动创建 `<node>`**。
- 备注：取消分支 `cancelnew` 会把新 `Route` 放进 `routeMap`（原版 bug 形态，`:236-244`）——不复刻。

### 2.2 删除路段（`components/route/RouteEventsUtils.java:373-384`）

`delRoute(route)` 按序级联：

```
drawPane 移除图元
ConnectorEventUtils.delRouteConnector(route)   // 引用该路段的普通 connector + rdConnector + rampConnector
CarRouteService.delRouteCRS(route)             // carRoutes / staticCarRoutes 引用该路段
CarInputService.delRouteCIS(route)             // carInputs.roadNo == route
NonMotorizedVehService.delRouteNIS(route)      // nonMotorizedVehicles.roadNo == route
TransectService.delRouteTransects(route)       // transects.roadNo == route
DataCapturePointService.delRouteDCPS(route)    // capturePoints.roadNo == route
routeList.remove(route); routeMap.remove(roadNo)
```

原版**不检查**其余引用面（RSU、queueCounters、expectedSpeeds、signalTimings、pedInfos、zebraCrossings 等）——
删除后会留下悬空引用（保存后重开可能行为异常）。本实现应把「引用阻断 / 级联」显式化（§4.2）。

### 2.3 节点拖拽（`utils/NodeMouseAction.java`、`utils/NodeAction.java`）

- 原版节点是 JavaFX `Node` 图元：`dragNode` 只改 `node.setLayoutX/Y`（**只移动图元显示位置**），
  `NodeAction` 也只是平移图元；**没有**联动 `route.geom` 或 `<node x/y/z>` 的代码。
- XML 里 `<node num x y z>`（节点元数据）与 `<route geom="[x,y,z;…]">`（路段端点几何）是两套独立数据；
  `src/network.rs` 的 `road_nodes: HashMap<i32, (up, down)>` 由 `<route upNodeId/downNodeId>` 派生
  （`src/network.rs:344,624`），**不是独立 XML 段**。
- ⇒「节点拖拽联动路段端点」是本实现要**新增**的产品能力，不是复刻原版行为。

### 2.4 `rdConnector` / `rampConnector`

- 加载：`<rdConnectors><rdConnector …>` / `<rampConnectors><rampConnector …>` 进
  `RootLayout.rdConnectorList` / `rampConnectorList` 与 node 列表；普通连接器进 `connectorList`。
- 删除引用该路段的连接器：`ConnectorEventUtils.delRouteConnector` 对三类连接器都按 `fromEdge/toEdge == roadNo` 移除
  （`ConnectorEventUtils.java:259-275`）。
- 灯位号重排：`ConnectorEventUtils.java:227-238` 对同 node 的 ramp/rd 连接器按列表重建 `linkIndex = i`。
- 几何：`ConnectorXmlUtils.createConnectors` / `Connector.setPointsGeom`（主库 `src/connector_geom.rs` 已逐字复刻
  `getCornerPoints`/`lane_quad`/`shape_points`/`path_length`，目前只接普通 `<connector>`）。
  `RdConnector`/`RampConnector` 的 `setPointsGeom` 与普通 connector 是否同构、`linkIndex` 归谁维护，**尚未逐行核对**。

## 3. 本实现现状（Rust，HEAD `37404ed`）

已有（批次 153–184）：
- `NetworkEditModel`（`src/network_edit.rs`，保序 DOM）：路由标量 + `geom`/`length`、车道标量、节点 `x/y/z`
  （`update_node_coords`，仅元数据，不联动端点）、车道数四模式（普通连接器重映射/删除，`rd/ramp` 引用阻断）、
  普通连接器 add/remove/rebuild（`connector_geom` 几何）、车路径/车输入/采集点/信号配时/绿化带/断面/排队计数器/
  期望速度/行人区/行人输入/斑马线/RSU/trunkLine/droneRoutes 全表编辑；`validate_connector_refs`；`save_and_validate`
  （临时文件经 `load_network` 校验后原子替换）。
- GUI：表式编辑 + 几何控制点画布拖拽 + 车辆路径画布选线 + 撤销/重做（快照）+ 差异预览 + 会话持久化（ADR-19）。

未做（本决策覆盖）：
1. 新增路段（`add_route`）
2. 删除路段（引用检查 / 级联 / 阻断）
3. 节点拖拽联动端点
4. `rdConnector`/`rampConnector` 重建

## 4. 引用面与方案

### 4.1 引用面（按 XML 段枚举；`src/network_edit.rs` 各表校验与 `src/network.rs` 解析）

| 引用者 | 引用的键 | 说明 |
|---|---|---|
| `<connectors><connector>` | `fromEdge/toEdge`（路段）、`fromLane/toLane`（车道）、`nodeId` | 普通连接器；`rebuild_connectors` 已管 |
| `<rdConnectors><rdConnector>` / `<rampConnectors><rampConnector>` | `fromEdge/toEdge`、`fromLane/toLane`、`nodeId` | 只读保留；车道数变化时阻断 |
| `<carRoutes><carRoute>` / `<staticCarRoutes><staticCarRoute>` | `roadNo` / `desRoadNo`、`nodeId` | 车路径 |
| `<carInputs><carInput>` | `roadNo`、`nodeId` | 车辆输入 |
| `<nonMotorizedVehicles><nonMotorizedVehInput>` | `roadNo`、`nodeId` | NMV 输入 |
| `<dataCapturePoints><capturePoint>` | `roadNo`、`laneNo`、`nodeId`? | 采集点 |
| `<signalTimings><signalTiming>` | `roadNo`、`laneNo` | 静态信号配时 |
| `<expectedSpeeds><expectedSpeed>` | `roadNo`、`laneNo`、`nodeId` | 期望速度 |
| `<queueCounters><queueCounter>` | `roadNo`、`nodeId` | 排队计数器 |
| `<transects><transect>` | `roadNo` | 断面 |
| `<rsus><rsu>` | `roadNo` | 主 RSU（校验要求路段存在） |
| `<pedInfos><pedInputs><pedInput>` | `areaId`、`nodeId` | 行人输入 |
| `<pedInfos><zebraCrossings><zebraCrossing>` | `roadNo`、`nodeId`、`area1Id/area2Id/connectedAreas` | 斑马线 |
| `<greenbelts><greenbelt>` | 无（几何独立） | 不引用路段 |
| `<trunkLine>` | `minEdgeId/maxEdgeId/minEdgeClo/maxEdgeClo` | 干线范围（不参与引用校验） |

> 以上属性名以 `src/network_edit.rs` 各 `read_*` 与 `validate_*` 为准；未来拆票前须逐条再核对一次
> （尤其 `nodeId` 是否参与引用校验：现有校验对多数表只查 `>= 0`，不查 `<nodes>` 是否存在）。

### 4.2 新增路段：`add_route(RouteCreateInput) -> Result<RouteEdit, String>`

- DTO 建议：`RouteCreateInput { road_no, name, desp, lane_num, width, road_level, type_id, up_node_id,
  down_node_id, geom: Vec<RoutePoint>, lane_width: Option<f64> }`。
- 编号：GUI 默认 `max(roadNo) + 1`（原版语义），用户可改；模型层校验 `road_no > 0` 且唯一。
- 车道：创建 `lane_num` 条 `<lane>`（`laneNo` 1..n，`width = lane_width.unwrap_or(3.5)`，`nodeId = down_node_id`，
  `speed` 等取默认）；`route.width` 必须等于 Σ 车道宽度（或由模型按车道重算，二者择一并在 spec 写死）。
- `geom`：至少 2 点、有限、总长 > 0；`length` = 折线二维总长（复用 `update_route` 的几何写回口径）。
- 节点：`up_node_id`/`down_node_id` 不强制存在于 `<nodes>`（原版可 0/任意；GUI 给已存在节点下拉）。
- 元素最小字段集：`roadNo/capacity/name/desp/laneNum/length/width/roadLevel/type/typeId/upNodeId/downNodeId/geom`
  （`type` 默认 1，`typeId` 默认 1；其余未知字段不写）。
- 写回：`<route>` 追加到 `<routes>` 末尾、`<lane>` 追加到 `<lanes>` 末尾；**不**自动建连接器/`<node>`；
  成功后 `dirty = true`；失败不改模型/文档；`save_and_validate` 必须能通过 `load_network`（`network.rs` 对
  `roadNo` 必需、其余宽容）。
- **否决**：自动补连接器/节点（原版无此行为，且引用面爆炸）。

### 4.3 删除路段：`remove_route(road_no, policy: DeletePolicy)`

```rust
pub enum DeletePolicy {
    /// 默认：任一引用面存在引用 ⇒ Err（列出引用计数与段名），不改模型。
    BlockOnDependents,
    /// 显式：按原版 delRoute 语义级联删除连接器（普通/rd/ramp）、车路径（父+其静态）、车输入、NMV、断面、采集点；
    /// 其余直接引用面（RSU/queueCounter/expectedSpeed/zebraCrossing）仍阻断。`signalTiming`/`pedInput`
    /// 实际 XML 只有 `nodeId`、无 `roadNo` 直接引用（删除路段不删节点），不阻断。
    Cascade,
}
```

- 无论哪种策略：同时删除 `<route>` 与 `<lanes>` 中 `roadsegId == roadNo` 的车道；`trunkLine` 的 edge 范围不自动改
  （可给提示）。
- 编号删除后不复用（沿用原版 max+1 语义即可；删最大号后下次新增会复用该号——记入 spec）。
- GUI：删除按钮先试 `BlockOnDependents`，失败显示引用清单；提供「级联删除」二次确认（走 `Cascade`）。
- **否决**：完全照原版「静默留悬空引用」——保存后重开可能出现悬空引用导致加载失败/行为异常。

### 4.4 节点拖拽联动端点：`move_node_linked(num, dx, dy)` 或 `update_node_coords_linked(num, x, y, z)`

- 语义（推荐）：节点 `num` 的 `x/y` 变更后，对所有 `upNodeId == num` 的路段：`geom[0]` 平移 `(dx, dy)`；
  对所有 `downNodeId == num` 的路段：`geom[last]` 平移 `(dx, dy)`；同步各路段 `length`（折线长）。
  `z` 不跟随（节点 `z` 与路段端点 `z` 语义不同；如需要可另加开关，先不做）。
- 节点 `num` 必须存在于 `<nodes>`（否则 Err）；涉及路段 `geom.len() < 2` 或平移后退化 ⇒ Err 且不改任何路段
  （先算全部再落盘，原子）。
- GUI：画布拖拽节点（拾取 `<node>` 位置投影点）→ 一次拖拽合并为一步撤销（仿 `begin/end_geometry_drag`）；
  表格改节点 x/y 不联动（仅元数据），联动只在画布拖拽触发（或显式按钮），避免表格误改拓扑。
- **否决**：只改 `<node>` 不联动（无产品意义）；改 geom 不更新 node（数据不一致）。

### 4.5 `rdConnector` / `rampConnector` 重建

- 推荐（本轮）：**维持现状**——只读保留、不重建；拓扑/车道数编辑时经 `validate_connector_refs` 校验，引用被删车道
  或路段时阻断；「重建连接器」按钮只重建普通 `<connector>`（现状）。
- 若将来要做：需先逐行核对 `RdConnector`/`RampConnector` 的 `setPointsGeom` 是否与普通 connector 同构、
  `linkIndex` 重排归属（`ConnectorEventUtils.java:227-238`），并补真实样例对拍；另立 ADR/票。

## 5. 推荐分期（后续立项拆票建议）

| 票 | 范围 | 依赖 | 验收要点 |
|---|---|---|---|
| T-94x-A（主库） | `add_route` + `remove_route(DeletePolicy)` 全引用面校验 + 测试 | — | 失败原子（不改模型/文档/dirty）；保存→`load_network` 通过；未知属性/子节点保留；默认路网/G1 不变 |
| T-94x-B（主库+GUI） | 节点拖拽联动端点（`move_node_linked` + 画布拾取 + 一步撤销 + 测试） | — | 同节点多路段联动；退化/缺失节点 Err 原子；撤销/重做闭环 |
| T-94x-C（GUI） | 新增/删除路段 UI（表格 + 画布选中、引用清单、级联二次确认） | A | 与主库命令接线；差异预览；撤销/重做；草稿标脏/关闭确认 |
| T-94x-D（主库+GUI） | `rdConnector`/`rampConnector` 重建（**待 §7 拍板；默认不做**） | A | 原版语义对齐 + 真实样例对拍 + `linkIndex` 重排 |

每票统一验收：
- 失败原子（不改模型/文档/`dirty`）；
- 撤销/重做闭环（一步一撤销、恢复草稿/模型一致）；
- 保存 → 重载拓扑一致（`NetworkEditModel::from_file` 与 `load_network` 都通过）；
- G1 逐字节不变（`src/sim.rs`/`src/network.rs` 零改动；默认路网不被改）；
- 主库/GUI 测试全绿、`gate --full` 13/13、`doc_sync --check` 通过。

## 6. G1 影响评估

- 本决策所有能力只改**编辑器模型**（`NetworkEditModel` 保序 DOM）并在用户显式保存时写 XML；
  `src/network.rs`/`src/sim.rs` 不改 ⇒ 默认轨迹 `G1` 逐字节不变（`447232A8…` / 89,437,420 B）。
- 风险点在「保存后的路网能否被 `load_network` 解析」：`save_and_validate` 已有临时文件 `load_network` 校验兜底；
  新增/删除路段后 `validate_connector_refs` 与全引用面校验必须补齐，否则会写出带悬空引用的文件。
- 真实样例覆盖：`runs/highM_decoded.xml`（5 路段、3 rdConnector、2 节点）可作新增/删除/拖拽的往返样本。

## 7. 开放问题（需用户/产品裁决，拍板后才拆票）

> **2026-12-25 用户拍板（批次 243，T-1047）**：五项全部采用推荐方案。
> 1. 删除：`BlockOnDependents` 默认阻断 + 显式 `Cascade`（未覆盖引用仍阻断）。
> 2. 新增：`type/typeId` 默认 1、车道方向默认 2、`width` 由模型按车道重算。
> 3. 节点拖拽：`z` 不跟随；节点必须存在于 `<nodes>`；仅画布拖拽触发联动。
> 4. `rdConnector`/`rampConnector` 维持只读保留，不重建。
> 5. `trunkLine` 不自动改范围，只提示。

1. 删除路段：原版静默级联 + 留悬空引用；推荐「默认阻断 + 显式级联（仍阻断未覆盖段）」——是否接受？
2. 新增路段默认值：`typeId`/`type` 默认 1？车道方向默认 2？`width` 由模型按车道重算还是强制等于输入？
3. 节点拖拽联动：`z` 是否跟随节点 `z`；`<nodes>` 里不存在的 `nodeId` 是否允许联动；联动是否只由画布拖拽触发？
4. `rdConnector`/`rampConnector` 重建是否立项（推荐维持只读保留）？
5. 删除/新增路段是否要同步 `trunkLine` 的 `minEdgeId/maxEdgeId` 范围（推荐不自动改、只提示）？
