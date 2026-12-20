# GUI G4 路网编辑矩阵与分阶段计划（T-908）

> 2026-12-21；基线 `9b41e22`（已含 `src/network_doc.rs`）。本文件只盘点**源码事实与差距、分阶段边界**，
> 不把未实现项写成已完成。原版事实源：`F:\rs\decompiled\com\nj\simapp\...`。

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
| 原始 XML 文档保留 | ✅ `src/network_doc.rs`（9b41e22）：顺序 DOM、base64 明文自动识别与按原包装写回、属性编辑、原子写回、未知/注释/文本/CDATA 保留 | 尚未接 GUI |
| 编辑 DTO 与校验 | ✅ `src/network_edit.rs`：路段/车道标量更新、NMV 输入增删改、字段校验、写前临时文件经 `load_network` 校验 | 尚未接 GUI；几何/拓扑字段未开放 |
| 仿真路网模型 | `src/network.rs` 只保留仿真字段；`Network` 不保存原始 DOM | 编辑层不要改 `Network` 解析契约（G1 冻结）；编辑器独立持有 `NetworkDoc` |
| GUI 界面 | 只读地图/车辆、G2 运行期控制、G3 结果分析 | 无路网编辑面板、无脏标记/保存/另存为、无 NMV 表格、无应急车道 UI |
| NMV 仿真绑定 | 主库 5 条命令参数校验已复刻但恒「尚未绑定」 | 需要主库 NMV 生成/步进/查询和 GUI runtime 绑定（拆独立票，先决策范围） |
| 应急车道 | 仿真核无 `emergency` 字段；XML 不解析不写 | 需要 `LaneInfo`/运行期状态/落位跳过/换道闸门及编辑器 UI |
| 复现窗口性能门 | ✅ `--smoke-seconds` / `--smoke-speed`（86c289f）；4x 20 s ≈ 67.6 fps，工作集约 114 MB | 无自动化 CI 窗口 job（TD-228 仍在） |

## 3. 分阶段计划（G4 第一段：文档与标量编辑）
| 票 | 范围 | 验收硬指标 | 依赖 |
|---|---|---|---|
| T-908A（已完成） | `src/network_doc.rs` 保序文档模型 + base64 往返 + 原子写回 + 单测 | 默认路网读→写→读 DOM 等价；base64 往返等价；未知字段/注释保留；`src/network.rs` 默认解析/G1 不变 | — |
| T-908B（已完成） | 主库 `src/network_edit.rs`：从 `NetworkDoc` 构建可编辑 DTO（路段/车道/NMV 输入），字段定位键、标量校验、修改落回属性；NMV 段增删改并保持未知属性 | 表驱动单测：合法修改只改目标属性；非法值返回明确错误且不污染文档；未知属性/未知段保持；默认路网完整往返一致 | T-908A（已满足） |
| T-908C | GUI 编辑器面板：从当前路网路径加载 `NetworkDoc`（base64/明文），三张表（路段/车道/NMV 输入）展示与标量编辑、脏标记、保存/另存为（保存先 `save_and_validate`，成功后发 `LoadNetwork` 重载预览） | headless UI 测试 + 真实窗口冒烟；取消/失败不覆盖磁盘；保存后 `load_network` 成功；文件名/状态栏显示脏状态 | T-908B（已满足） |
| T-908D | NMV 运行时绑定（可独立决策）：主库非机动车生成/推进/查询，GUI 启动时按非空 NMV 输入绑定 runtime，解除 `known-differences` #38 的 GUI 缺口 | 生成时刻/流量/路段键与 `NonMotorizedVehInput` 一致；空表不绑定；协议面仍按既有口径 | T-908C；需先确认是否本轮纳入 |
| T-908E | 应急车道：按原版实现勾选后的线属性效果 + 内存 flag + 仿真核 `emergency` 消费（可用/换道/落位跳过）；持久化策略单列决策 | 勾选后 `inputLeftLine`/`inputRightLine` 写 `{length},S,WHITE;`；默认 XML reload 行为与原版一致（flag 不落盘）；仿真消费有定向单测 | T-908C；持久化扩展需用户批准 |
| T-908F | 收尾：G4 第二段（几何/拓扑拖拽）评估与拆票；文档/ADR/known-differences 更新；全量 gate、GUI 测试与窗口冒烟 | `gate.py --full` 13/13 PASS；GUI lib 测试全绿；窗口 smoke 通过 | T-908C/D/E |

## 4. 关键决策与风险
1. **写回保真优先**：不得用 `Network` 重建 XML；所有修改走 `NetworkDoc`，未知字段和文档顺序必须保留。
2. **结构性改动后置**：`geom`/`laneNum`/连接器拓扑拖拽牵动 `Network` 解析与 G1，先不做 UI 拖拽，留给 T-908F 之后的独立批次。
3. **应急车道持久化冲突**：忠实原版 = 只落盘线属性、`emergency` 不落盘；若产品需要跨 reload 保留，须新增扩展属性并写入 known-differences/ADR，不能默认打开。
4. **NMV 范围**：XML 编辑与 runtime 绑定拆开；若本轮只做编辑层，界面须明确「仅编辑/保存，不参与仿真」。
5. **保存校验**：写盘前 `save_and_validate` 用临时文件经 `load_network` 验证，失败不替换原文件。