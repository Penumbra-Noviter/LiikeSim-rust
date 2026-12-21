# GUI G4 路网编辑矩阵与分阶段计划（T-908）

> 2026-12-21（批次 153 收尾更新）：T-908A–F 已完成，基线收尾 HEAD 见 `TO-TICKETS.md` 批次 153。
> 本文件保留原版事实、第一段交付状态与第二段拆票候选；未立项候选不进入活跃工单。

## 1. 原版保存/装载事实
| 环节 | 原版事实 | 对本实现的要求 |
|---|---|---|
| 保存入口 | `layout/RootLayout.java:441-464` 新建 `XMLUtils`，保存按钮走 `KeyCombinationUtils.save(...)`；另存为先把 `xmlFilePath=null` 再调同一函数 | GUI 至少提供「保存」与「另存为」，另存为成功后更新当前文档路径 |
| 写回模型 | `utils/global/XMLUtils.java:98-260` `createXML` 从内存列表重建文档：`routes`/`lanes` → 连接器（`ConnectorXmlUtils.createConnectors`）→ `nodes` → `greenbelts` → `imageviews` → `carInputs`/`carRoutes`/`dataCapturePoints`/`expectedSpeeds`/`queueCounters`/`nonMotorizedVehicles`/`transects`/`rsus`/`signalTimings`/`trunklines`/`pedInfos`/`droneRoutes`，UTF-8 pretty print | 本实现**不照抄整份重建**（会丢不认识的字段/顺序）；在 `NetworkDoc` 保序 DOM 上做字段级修改，未知段落原样保留 |
| 文件包装 | `XMLUtils.createXML:257-258` 默认 `encry=true` 时调用 `XMLBinaryConverter.convertXmlToBinary`：UTF-8 去换行文本 → Base64 → 写回原文件；`readXML:512-514` 读完删除临时明文 | `NetworkDoc` 记住来源是否 base64，`encode` 按原包装写回（已实现） |
| 读入分发 | `XMLUtils.readXML:296-522` 按根元素名分发；`routes`/`lanes` 成对读取，`lane` 按 `roadsegId` 归到 route 后按 `laneNo` 排序 | 编辑器按 `roadNo` / `(roadsegId, laneNo)` 定位，不依赖 DOM 物理相邻 |
| route 字段 | `XMLUtils.createXML:110-131` 共 22 个属性：`roadNo, capacity, name, desp, laneNum, length, width, roadLevel, type, upNodeId, downNodeId, typeId, priority, geom, spreadType, endOffset, distance, createTime, updateTime, bikeLaneWidth, startHeight, endHeight` | 第一阶段允许编辑不改变几何/拓扑的标量属性；`geom`/`laneNum` 的结构性改动后置 |
| lane 字段 | `XMLUtils.createXML:135-163`：`roadsegId, laneNo, adjacentNodeId, detectorId, direction, nodeId, inputLeftLine, inputRightLine, adjacentNodeName, geom, laFunction, roadsegName, allow, changeLeft, changeRight, disallow, shape, type, isLocateLamp, isMixedLane, isRightSpecial, acceleration, endOffset, speed, width, leftRealLineLen`（原版重复 add 一次 `leftRealLineLen`，dom4j 后者覆盖）、`typeNo, duration` | 第一阶段编辑 `speed`/`width`/`allow`/`disallow`/`changeLeft`/`changeRight`/`acceleration` 等标量并校验数值/布尔；重复 `leftRealLineLen` 写回时收敛为一个属性 |
| NMV 字段 | `menu/nmv/NonMotorizedVehService.java:365-379` 写 `<nonMotorizedVehicles><nonMotorizedVehInput startTime endTime roadNo fino fiName volume/>`；`:352-362` 读回六个属性；`:80-92` 表格列：编号=`fino`、名称=`fiName`、路段=`roadNo`、开始/结束/流量 | 文档层先完整保留/编辑该段；注意 `roadNo` 是**路段号**不是车道号，六个属性必填且整数/文本类型明确 |
| NMV 绑定 | `simulation/car/scene/SimulationScene.java:73-79`：仅当 `RootLayout.allNMVInputs` 非空才 `initData()` → `generateSpawnSchedule()` → `NonMotorInterface.bindRuntime(new SceneManagerNonMotorRuntime(...))`。原版 socket 面不绑定（known-differences #38） | GUI 绑定是独立能力：需要主库非机动车仿真与 runtime 生命周期接线，不能只在界面里显示表格；拆独立票 |
| 应急车道 | `components/tollstation/TollStationUtils.java:266-317` 勾选列改 `lane.setEmergency(bool)`，同一回调同时把 `{length},S,WHITE;` 写进 `inputLeftLine`/`inputRightLine`；`components/route/Lane.java:63` 是内存属性；`XMLUtils` 读写两侧均**没有** `emergency` 属性 ⇒ 原版 save→reload 后 `emergency` 回 `false`，只有线属性效果落盘（known-differences #64） | 必须补齐「内存 flag + 仿真核消费 + 线属性写入」；是否额外持久化 `emergency="true"` 属**有偏扩展**，需用户确认后才能做，不得伪装源码事实 |

## 2. 当前实现差距（G0–G3 已交付 vs G4）
| 能力 | 当前状态 | 缺口 |
|---|---|---|
| 原始 XML 文档保留 | ✅ `src/network_doc.rs`（9b41e22）：顺序 DOM、base64 明文自动识别与按原包装写回、属性编辑、原子写回、未知/注释/文本/CDATA 保留 | 已接 GUI（T-908C） |
| 编辑 DTO 与校验 | ✅ `src/network_edit.rs`：路段/车道标量更新（含 `inputLeftLine`/`inputRightLine`/route `length`）、路段控制点几何（`RoutePoint`、`geom` 写回 `[x,y,z;…]` 并同步 `length`，非法几何阻断且不污染文档）、NMV 输入增删改、字段校验、写前临时文件经 `load_network` 校验 | 已接 GUI（T-908C/T-910B）；`laneNum`/拓扑字段未开放（T-911） |
| 仿真路网模型 | `src/network.rs` 只保留仿真字段并新增只读 `nmv_inputs`；`Network` 不保存原始 DOM | 编辑层不要改 `Network` 解析契约（G1 冻结）；编辑器独立持有 `NetworkDoc` |
| GUI 界面 | 只读地图/车辆、G2 运行期控制、G3 结果分析、G4 左侧「路网编辑」面板（三表、路段几何控制点表、脏标记、保存前差异预览、撤销/重做、快捷键、脏关闭确认、最近编辑、保存/另存为、重载）；勾选「地图拖拽控制点」后画布金色折线/圆点覆盖层预览、12 px 拾取拖拽；批次 156 补齐车道数四模式增减（外侧/内侧 × 增/减）、节点 `x/y/z` 坐标表、连接器表（新增/删除/重建 shape+length） | 无（G4 第二段已闭合；`rdConnector`/`rampConnector` 重建、画布节点拖拽联动路段端点仍为未立项候选，见 §5） |
| NMV 仿真绑定 | 主库 `src/nmv_runtime.rs` + `src/nmv_path.rs`（`Simulator` 持有并每步推进）：输入表→生成计划/多类型/跨路段路径/跟驰避让墙力，空表不绑定；socket `nmv_api` 5 条已随批次 161（TD-232）切到绑定成功路径，空表仍保持未绑定契约 #38 | 已完整复刻原版 nmvsim 核心路径，取舍记 known-differences #38 |
| 应急车道 | `LaneState.emergency` 覆盖 + `lane_open` 闸门（拒绝出发/换出，目标选择按原版只看限行）；GUI 车道表「应急」复选框写线属性并即时下发 `SetLaneEmergency`；`emergency` 不落盘（known-differences #64） | 若产品需要跨 reload 保留须扩展 XML 属性并获批（TD-233） |
| 复现窗口性能门 | ✅ `--smoke-seconds` / `--smoke-speed`（86c289f）；批次 158 补齐：`--bench` 增加无窗 egui 布局/细分（T-914A）、`tools/gui_smoke_check.py` 自动解析 `[smoke]` + WorkingSet 采样（T-914B）、CI `gui` job 构建/测试/无窗基准（T-914C） | 无（TD-228/TD-229 已关闭；GPU 上屏耗时与 CI 真实窗口 job 为已记录边界，后者依赖可显示桌面 runner） |

## 3. 分阶段计划（G4 第一段：文档与标量编辑）
| 票 | 范围 | 验收硬指标 | 依赖 |
|---|---|---|---|
| T-908A（已完成） | `src/network_doc.rs` 保序文档模型 + base64 往返 + 原子写回 + 单测 | 默认路网读→写→读 DOM 等价；base64 往返等价；未知字段/注释保留；`src/network.rs` 默认解析/G1 不变 | — |
| T-908B（已完成） | 主库 `src/network_edit.rs`：从 `NetworkDoc` 构建可编辑 DTO（路段/车道/NMV 输入），字段定位键、标量校验、修改落回属性；NMV 段增删改并保持未知属性 | 表驱动单测：合法修改只改目标属性；非法值返回明确错误且不污染文档；未知属性/未知段保持；默认路网完整往返一致 | T-908A（已满足） |
| T-908C（已完成，a7e2a46） | GUI 编辑器面板 `gui/src/road_editor.rs`：从当前路网路径加载 `NetworkDoc`，三张表（路段/车道/NMV 输入）展示与标量编辑、脏标记、保存/另存为（`save_and_validate` 成功返回 `Reload` → `LoadNetwork` 重载预览）、非法字段阻断且不改磁盘；应急列在 T-908E 接入 | headless UI 测试 + 真实窗口冒烟；保存后 `load_network` 成功；文件名/状态栏显示脏状态 | T-908B（已满足） |
| T-908D（已完成，cb2ce25） | 主库 `src/nmv_runtime.rs`：`NmvInput`/`NmvAgent`/`NmvInfo`/`NmvRuntime::bind/update/get_info/add_external/move_external/remove/id_list/agents/schedules`，生成计划逐行复刻原版公式；`Network.nmv_inputs` 解析 `<nonMotorizedVehInput>`；`WorkerCore` 加载/复位时非空输入绑定、空表 `None`、`step_once` 推进；socket `nmv_api` 保持 #38 契约不变 | 生成时刻/流量/路段键与 `NonMotorizedVehInput` 一致；空表不绑定；协议面仍按既有口径 | T-908C（已满足） |
| T-908E（已完成，000425b） | `LaneOverlay` 增 `emergency` + `Simulator::set_lane_emergency`；`lane_open` 拒绝应急车道出发/换出（对齐 `LaneDto`），目标选择按原版 `isVehicleTypeAllowed` 不拦应急；`LaneUpdate` 支持 `inputLeftLine/inputRightLine`、`RouteEdit.length`；GUI 车道表应急复选框按 `TollStationUtils` 写本车道及相邻车道线属性并下发 `RuntimeOp::SetLaneEmergency`；`emergency` 不落盘（已知差异 #64），默认 XML reload 行为与原版一致 | 勾选后 `inputLeftLine`/`inputRightLine` 写 `{length},S,WHITE;`；仿真消费有定向单测；持久化扩展未做（未获用户批准） | T-908C（已满足） |
| T-908F（已完成） | 收尾：README/known-differences/本矩阵/DEV_LOG/TO-TICKETS/TECH_DEBT 同步；拆第二段候选 TD-231..TD-233；全量 gate、GUI 测试与窗口冒烟；修复 `view` 字段绑定表对 `LaneState.emergency` 的 ignored 声明 | `gate.py --full` 13/13 PASS；GUI lib 测试全绿；窗口 smoke 通过 | T-908C/D/E |
| T-910A（已完成，1e9394c） | 主库 `NetworkEditModel`：`RoutePoint{x,y,z}`、`RouteUpdate.geom`、`RouteEdit.geom`；`update_route` 校验（≥2 点、有限、折线总长 > 0）并写回 `geom` 与 `length`；`parse_geom_points`/`geom_length`/`format_geom`/`validate_geom_points`；标量更新不触碰原 `geom`/`length` 文本；畸形 `geom` 在 `from_doc` 报错 | 主库 `network_edit` 7→10 条测试（写回与 reload 验证、非法几何不污染、畸形属性报错）；默认路径零影响 | — |
| T-910B（已完成，da2e293） | GUI `road_editor.rs`/`app.rs`：`RouteRow.geom/geom_dirty`、`EditorSession` 选路段/几何 dirty；面板「路段几何（控制点）」选路段、x/y/z `DragValue`、插入/删除点（≥2 点）；`geometry_draft/move_geometry_point/extend_geometry_tail/remove_geometry_point`；`pick_geometry_point`/`draw_geometry_overlay`/`geom_polyline_len`；画布开启「地图拖拽控制点」后金色覆盖层与 12 px 拾取拖拽（拖动时不平移底图，切路网/关闭模式清拖拽态）；仅 `geom_dirty` 时提交 `RouteUpdate.geom` | GUI tests 131→134（移动/延长/删除后保存写 `geom` 与 `length`、至少 2 点错误、标量保存保留原文本、投影拾取与阈值）；release 0 新 warning；窗口 smoke 通过 | T-910A |
| T-912（已完成，批次 155） | 编辑器体验补齐（GUI-only）：`EditorSnapshot` + 撤销/重做（上限 100，拖拽合并一步，保存/另存为/打开成功清空历史）；`diff_lines()` +「保存前差异对比」窗（列出路段/车道/几何/应急线属性/NMV 差异，确认后才写盘，另存为同样预览）；Ctrl+Z/Y/Shift+Z/S 快捷键；退出窗口/收起面板/重新载入/打开最近文件的脏状态确认（保存并继续/放弃/取消，保存失败不关闭）；「最近编辑」内存列表（去重、最新在前、上限 8）；撤销/重做后 `SyncLaneEmergency` 同步 worker | GUI tests 134→139（撤销/重做/拖拽合并/保存清历史、差异逐项/保存后清空、最近文件去重上限/另存为记录、脏状态重载与最近打开需确认、headless 快捷键撤销/重做/保存预览不落盘）；定向变异删 `push_undo` 被 2 条测试杀；release build 0 新 warning；窗口 smoke 通过 | T-910B |

| T-911A（已完成，efca9ea） | 主库 `set_lane_num` + `apply_lane_change`：外侧尾部追加/裁减，新车道按原版 `XMLUtils.createXML` 补齐全部属性（`width=3.5`、`speed=30.0`、`adjacentNodeId=route.upNodeId`、`nodeId=route.downNodeId`、继承首车道 `direction`、字符串写空串）；`update_lane(width)` 同步 `<route width>` = Σ 车道宽；裁减被 connector/rdConnector/rampConnector 引用时拒绝且零副作用。GUI 路段表增「车道数」列 + 「＋/－」，`diff_lines` 报车道数与车道增删 | 文档副本上构造 → 回读替换；夹具对拍 `load_network`；`laneNum` 与宽度和一致 | — |
| T-911B（已完成，65347d2） | 主库 `NodeEdit{num,x,y,z}` + `read_nodes`（`num` 重复报错）+ `update_node_coords`（只改三个属性、非有限拒绝）；GUI 节点表 + 差异行。**语义边界**：`<node x/y/z>` 只是元数据，原版节点徽标位置取路段端点平均，本仓 `Network::Node` 不读坐标 ⇒ 不做「拖节点联动路段端点」 | 其它属性/未知属性/顺序不变；未编辑节点逐字节不变；回读数值相等 | T-911A |
| T-911C（已完成，b68db30） | 新增 `src/connector_geom.rs`：逐字复刻 `PolylineUtils.getCornerPoints`、`Route.getLanePoint`、`Connector.setPointsGeom`、`ConnectorEventUtils.drawPath`（直线 / 交点二次曲线 / 掉头三支）、`ConnectorUtils.getQuadCurveLength`、`Transformation.pointToString`；`NetworkEditModel` 增 `ConnectorEdit`/`ConnectorKey`/`connector_shape_length`/`add_connector`（`linkIndex` = 同节点最大 +1）/`remove_connector`（同节点重排 1..n）/`rebuild_connectors`（先算全部再落地）/`validate_connector_refs`（接入 `save_and_validate`）；`RouteEdit` 增 `up_node_id`/`down_node_id` | 默认路网 6 条真实连接器 shape 逐点 ≤0.01、length ≤0.01；掉头支与退化输入覆盖 | T-911B |
| T-911D（已完成，a7a00c3） | 主库 `set_lane_num_dropping_connectors`（裁减时删引用被裁车道的**普通**连接器并重排 `linkIndex`；rd/ramp 引用仍阻断；`restore_backup` 整体回滚）；GUI 连接器面板（表 + 单选 + 新增表单 + 删除选中 + 重建 shape/length）+ 连接器差异行 | 新增/删除/重建/撤销/差异/落盘全链路 headless 覆盖；车道删除解禁两种情形 | T-911C |
| T-911E（已完成，2c75b63） | `LaneChangeMode` 四模式 + `set_lane_num_mode`：内侧增在 `laneNo = 1` 侧插入并整体平移既有车道号与普通连接器 `fromLane/toLane`，内侧减删 `1..=deata` 并平移其余；GUI「内侧调整」复选框决定 ＋/－ 的模式 | 映射矩阵单测（增/减各一轮 + 属性随车平移 + 引用校验）；rd/ramp 引用该路段时拒绝 | T-911D |
| T-911F（已完成，批次 156 收尾） | README/本矩阵/DEV_LOG/TO-TICKETS/TECH_DEBT/SPEC/orchestration 同步；`gate --full` 13 段、GUI 测试与窗口冒烟、证据落盘 | `gate --full` 13/13 PASS；G1 不变；仓库干净 | T-911E |

## 4. 关键决策与风险
1. **写回保真优先**：不得用 `Network` 重建 XML；所有修改走 `NetworkDoc`，未知字段和文档顺序必须保留。
2. **结构性改动后置**：第一段不做 `geom`/`laneNum`/连接器拓扑拖拽；批次 154 的 T-910 已只放开「路段控制点 `geom` 写回 + `length` 同步」并保持「仅几何 dirty 才重写文本」，`laneNum`/节点移动/连接器重建仍留给 T-911。
3. **应急车道持久化冲突**：忠实原版 = 只落盘线属性、`emergency` 不落盘；若产品需要跨 reload 保留，须新增扩展属性并写入 known-differences/ADR，不能默认打开。
4. **NMV 范围**：XML 编辑与 runtime 绑定拆开；若本轮只做编辑层，界面须明确「仅编辑/保存，不参与仿真」。
5. **保存校验**：写盘前 `save_and_validate` 用临时文件经 `load_network` 验证，失败不替换原文件。

## 5. G4 第二段候选拆票（T-910 / T-912 / T-911 均已交付；剩余未立项候选见下）

> 第二段直接改 `geom` / `laneNum` / 连接器拓扑，牵动 `Network` 解析与默认轨迹/G1，须独立工单并做显式 G1 影响评估。T-910（路段几何）与 T-912（编辑器体验）已完成；T-911 仍需显式立项。

| 候选 | 范围 | 风险与前置 |
|---|---|---|
| TD-231 / T-910（已完成，批次 154：1e9394c + da2e293） | 路段几何控制点编辑：主库 `geom` 写回并同步折线总长 `length`（`RoutePoint`/`RouteUpdate.geom`/`RouteEdit.geom`）；GUI 面板选路段、x/y/z 数值编辑、插入/删除点（至少 2 点）；画布金色覆盖层预览与 12 px 拾取拖拽；仅几何 dirty 时重写 `geom`/`length` 文本；不涉及 `laneNum`/连接器重建 | 默认路网/G1 零影响（已验）；未做吸附（T-912 已补撤销重做） |
| TD-231 / T-911（已完成，批次 156：efca9ea / 65347d2 / b68db30 / a7a00c3 / 2c75b63） | 车道数与几何拓扑编辑：`laneNum` 四模式增减（外侧/内侧 × 增/减）、车道宽度落位（`route.width` = Σ 车道宽）、节点 `x/y/z` 元数据编辑、连接器重建（shape 4 点 + length 按 `drawPath` 三支，对齐原版 `ConnectorXmlUtils.createConnectors` / `Connector.setPointsGeom` 语义） | 已交付；多段折线取首/末段法向（票面允许的简化），rd/ramp 只保留不重建；画布节点拖拽联动路段端点仍未立项 |
| TD-231 / T-912（已完成，批次 155） | 编辑器体验补齐：撤销/重做（快照历史）、保存前差异对比（确认后才写盘）、快捷键 Ctrl+Z/Y/Shift+Z/S、脏关闭提示（退出/收起面板/重载/最近打开）、最近编辑（内存、去重、上限 8） | 不落盘最近列表（窗口关闭即清空）；未做吸附/搜索/撤销历史持久化（非本轮范围） |
| TD-232（已消费） | NMV 物理/避让/类型与路径传播完整复刻（`nmvsim` `SceneManager` 的跟驰/避让/跨路段），socket `nmv_api` 5 条切入成功路径 | 批次 161 已实现（`nmv_path.rs`/`nmv_runtime.rs`/`nmv_api.rs`），known-differences #38 更新，空输入未绑定契约保持 |
| TD-233（候选） | 应急车道 `emergency` 跨 save→reload 持久化扩展（新增 XML 属性） | 与 known-differences #64 冲突，属有偏产品扩展，需用户明确批准并记 ADR |