# 决策记录（ADR 摘要）（`PROJECT_REFERENCE.md` §6 分卷）

> 自 `PROJECT_REFERENCE.md` §6 分卷（2026-12-18，按文档单体体量阈值分卷）；ADR-13–ADR-38 编号与标题不变，索引在 `PROJECT_REFERENCE.md` §6。
> **2026-12-24 分卷**：ADR-1–ADR-12 全文移至 `reference/adr-1-12.md`（原编号与标题不变）；本文件保留 ADR-13–ADR-38。

## 6. 决策记录（ADR 摘要）

### ADR-13：连接器相位改由**身份**表达（`VehicleFrame.conn`），删除派生布尔 `on_connector`（2026-12-20，批次 145 / TD-219）

- **触发**：`src/sim/view.rs` 架构审查候选 C1（`TECH_DEBT.md` 的 TD-219）。`view_frame` 写 `on_connector: v.pos < 0.0`，
  而内核在 `Vehicle::on_road_phase` 的文档里明写「里程为负 ⇒ 车在连接器相位」这条编码的**唯一读出点**在那里，
  并要求其它消费者**不要再写 `v.pos < 0.0`**。该布尔在**两个方向**上都错，且测试把错名锁成了「对的」。
- **前提拆解**：
  - **不可变事实**：① 内核的权威结构化答案是 `Vehicle.conn: Option<Conn>`（已是 `pub`，`Conn` = 四元组 + `len`）；
    ② `on_road_phase()` 是**统计口径**谓词而非纯相位谓词 —— 它是合取 `conn.is_none() && pos >= 0.0`，
    对 `conn: None && pos < 0`（`addVehicle` 不校验 `position` 范围，实测可达）返回 `false`，正是为了保住
    三处统计的既有口径；③ `Landing::on_connector` 让 `conn: Some && pos == 0.0`（端点重合）成为**可表达**状态
    （TD-101 判定当前路网不可达，换路网必须复核）；④ 连接器四元组在 G1 路网 **9/9 唯一**，而 `(to_edge, to_lane)` 有重复
    （`3-2→4-2` 与 `3-3→4-2` 并存）；⑤ `view` 模块当前**无任何生产消费者**（默认路径不调用，G1 逐字节不变）。
  - **习得惯例被重估**：「DTO 给个布尔，省消费者一次比较」——这个便利的代价是**让消费者与内核各自重推同一编码**。
    布尔一旦与身份并列，两者就可能互相矛盾；本缺陷的两种错向正是这么来的。便利不成立：`conn.is_some()` 就是那一次比较。
- **可选方案**：
  1. 保留 `on_connector`，改由 `v.conn.is_some()` 派生，另加身份字段 —— 字段只增不减，但同一事实两个说法，
     将来仍可能被写歪（这正是缺陷成因）。
  2. 保留 `on_connector`，改由 `!v.on_road_phase()` 派生 —— 仍是错的：`on_road_phase()` 对
     `conn: None && pos < 0` 返回 `false`，取反得 `true`，把路段上的车报成连接器（假阳性照旧）。
  3. **删除 `on_connector`，只留 `conn: Option<ConnRef>`** —— 相位 = `conn.is_some()`，身份即答案。
- **最终选择**：✅ **方案 3**（用户在三问中确认；另两问：身份用**嵌套** `ConnRef{from_edge, from_lane, to_edge, to_lane}`
  **不带 `len`**；`VIEW_SCHEMA_VERSION` **1 → 2**）。
- **理由**：
  - **结构强于派生**：身份是唯一事实，布尔是它的一个投影；删掉布尔就不存在「两个说法打架」的状态空间。
  - **两个错向同时修好**：`conn: None && pos < 0` 报「在路段上」（真值，几何仍由 `x_y` 向后外推）；
    `conn: Some && pos == 0.0` 报「在连接器上」（真值）。旧布尔在这两种车上都给了相反答案。
  - **接口变得可执行**：`view.rs` 旧文档指引「`pos < 0` ⇒ 画图走 `connector.path`」，但 `VehicleFrame` 没有
    `from_edge`/`from_lane` 而 `(to_edge, to_lane)` 多对一 ⇒ 消费者**无法** join。四元组正是 `StaticView.connectors` 的 join key。
  - **嵌套而非四个扁平 `Option`**：扁平四字段允许 `from_edge = Some` 而 `from_lane = None` 的非法半态；
    嵌套使「半有半无」不可表达（与 `Conn` 同构，`From<Conn>` 单向映射，映射逻辑只有一处）。
  - **不带 `len`**：长度经 join 到 `StaticView.connectors.length` 可取；带上就是第二个长度事实。
  - **抬版本零成本**：模块注释已写「不兼容的字段增删必须抬版本号」；当前无消费者，晚抬要破消费者。
- **影响**：
  - 正面：投影 DTO 不再重推内核编码；`view.rs` 与 `vehicle.rs` 的「唯一读出点」声明重新自洽；测试从「锁错名」变成
    锁真值（新增两条回归：`conn: None && pos < 0` 不算连接器相位、`conn: Some && pos == 0.0` 算）。
  - 代价：`VehicleFrame` 字段集不兼容变更（`VIEW_SCHEMA_VERSION = 2`）；`pos` 的文档语义改为「连接器相位时 `pos ∈
    [-len, 0]` 且 `conn.is_some()`」，并点明 `conn: None && pos < 0` 是**未校验投放**的退化落位而非连接器相位。
  - 不做：不改 `on_road_phase()`（它是统计口径，三处统计依赖其合取语义）；不动 `Landing::on_connector` 的端点重合
    （TD-101）；不新增 `LS_*`；不动默认路径。
- **证伪面（本 ADR 可能被什么推翻）**：① 若将来证明「投影必须与统计口径同义」——即消费者要求「统计意义上的连接器相位」
  而非「结构意义上的连接器身份」——则需另加一个**显式命名**的统计谓词（如 `counts_as_connector_phase`），
  而不是把布尔塞回 DTO；② 若换路网后四元组不再唯一（`network.rs` 允许重复连接器），join key 失效，须改带 `index` 字段；
  ③ 若 `conn: Some && pos == 0.0` 在默认路网变为可达且语义需要区分「端点」与「连接器内部」，须再抬版本。

### ADR-14：`FrameView.obstacles` 走「追加列表」面，不走「按 id 的视图」面（2026-12-20，批次 146 / TD-220）

- **触发**：`FrameView.obstacles` 的字段文档写「按 `id` 升序」，而导出实际走 `ObstacleTable::iter()`
  （追加序、不去重、不排序）。每块落石的 `id` **恒为** `ROCK_ID = "Rock_0"`（`src/obstacle.rs` 的常量；
  源头是 `RockfallEvent.java:40` 的 `"Rock_" + count.get()`，而 `count` 是 `RockfallEvent.java:19` 的
  `static AtomicInteger`、本类**从不自增** ⇒ 恒 `Rock_0`）⇒「按 `id` 升序」对这批数据**既非键序、
  也无唯一键**，契约字面为假。

- **前提拆解**：
  - 内核 `ObstacleTable` 刻意保留**两个面**：追加列表（`iter` / `len`，对应原版 `activeObstacles` 的
    `ArrayList`，`EmergencyEventManager.java:15`）与按 id 取值的视图（`view`，同 id 后写覆盖，
    对应 `ObstacleValueRetrieval.java:67` 读时 `result.put(id, …)` 建出的 `HashMap`）。投影必须选一个面，
    并把契约写成**可证伪**的。
  - 不可变事实：每块落石 `id` 恒 `Rock_0`（`push_rock` 逐块写入同一字面量）；两个面语义不同、长度不联动
    （票面契约 A；在线实证 P10/P11：2 块落石 ⇒ 列表 2 项、视图 1 个键）；`view` 模块当前**无任何生产消费者**
    （bin 侧零消费，协议面另走 `getAllObstaclesInfo`）。
  - 习得惯例（「同结构体里的列表字段都按**某个键**升序」——`people` 显式 `sort+dedup`、`detectors` 走
    `BTreeMap` 键序、`vehicles` 按 `id`、`signals` 按 `node_id`、`lane_overlays` 按 `(edge, lane)`）：
    该惯例**对落石不适用**，因为 `id` 不是键。惯例的理由（「列表元素有唯一 id」）在这里不成立 ⇒ 不得套用。

- **可选方案**：
  1. **A. 走视图面**：`obstacles` 只导 1 条（最后写入的那块）。优势：与协议面 `getAllObstaclesInfo` 的
     `HashMap` 口径一致，字段文档「按 `id` 升序」变真。代价：另外 N−1 块石头的几何在投影里消失。
  2. **B. 走列表面 + 改契约**：导出 N 条、追加序，文档改成「按追加顺序；同 `id` 多块并存」。优势：信息完整，
     与内核的列表面一致。代价：与 `people`/`detectors` 不同形，必须在文档里点名差异。
  3. **C. 两个面都导出**：消费者自选。代价：同一事实两种表示并存，协议表面变大。

- **最终选择**：✅ **方案 B**（2026-12-20 用户拍板；TD-220 / 批次 146）

- **理由**：
  - **落石是真实几何**：GUI 必须画出用户投放的每一块石头；折叠成 1 条会静默丢掉 N−1 块 —— 这是**信息损失**，
    不是口径统一。
  - **与内核刻意保留的列表面一致**：`ObstacleTable` 的双面设计正是「列表承载事件流、视图承载协议读」；
    投影服务 GUI 消费，取列表面。
  - **与协议面的差异有理由**：协议面按 id 覆盖是原版 `HashMap.put` 的产物，不必强求两个面同形。

- **影响**：
  - 正面：字段契约字面为真且**可证伪**（`frame_obstacles_are_the_append_list_not_a_by_id_view` 用 3 块
    **非单调**坐标的石头断言「追加序 + `id` 全同」；`.skip(1)` / `view(ROCK_ID)` / 按 center 排序三种变异全杀）；
    文档不再与代码矛盾。
  - 代价：在 `FrameView` 的**顶层实体列表**字段里，`obstacles` 是**唯一**「按追加序」的一个（`vehicles` / `people` /
    `detectors` / `signals` / `lane_overlays` 都按某个键升序）⇒ 字段文档必须显式写出差异（已点名「`id` 不是键」）。
    （`events.departed` / `events.arrived` 也按投放/到达顺序，但它们是**事件日志**、不是实体列表，与本次讨论不同类。）
  - 残余风险：两种顺序语义在**类型层不可区分**（都是裸 `Vec<DTO>`，`SOURCE_FIELD_BINDINGS` 只绑静态侧字段集、
    不绑顺序语义）⇒ 一旦接入 GUI，不对称只靠字段文档一句散文在挡。今天零消费者 ⇒ 无实际伤害；是否加类型层
    机制（顺序语义 newtype / 「除 `obstacles` 外实体列表均按键升序」的机械断言）留待接入前判断。
  - **不做**：不改 `ObstacleTable`（两个面都是内核契约）；不改协议面 `getAllObstaclesInfo`；不新增 `LS_*`；
    不动默认路径（G1 逐字节）。

- **证伪面（本 ADR 可能被什么推翻）**：
  ① **消费者按 `id` 索引 `obstacles`**（`iter().find(|o| o.id == x)` 或收进 `HashMap<&str, _>`）——这在类型上完全合法、
  编译无警告，运行时静默只留最后一块、丢掉 N−1 块几何。这是最可能发生的失效模式（比「消费者要求与协议面同形」
  更现实），届时须引入类型层区分或另加 `obstacles_by_id`；
  ② 若 GUI 消费者要求「与协议面同形」（直接按帧与 `getAllObstaclesInfo` 对账），则须改为视图面或另加 `obstacles_by_id`；
  ③ 若将来落石 `id` 不再恒定（新增带唯一 id 的障碍物类型），则「追加序」可换成「按 `id` 升序」且两义合一，本 ADR 重估；
  ④ 若接入原版的删除路径（`EmergencyEventManager.java:33` 的 `activeObstacles.remove(...)`，我们未实现），
  追加序的稳定性保证消失，须重新定义顺序契约。

### ADR-15：`SignalStateView` 补运行期相位时钟字段（`VIEW_SCHEMA_VERSION` 2→3）（2026-12-20，批次 147 / TD-223）

- **触发**：`SignalStateView` 只带 `node_id` / `phase` / `lights`，而 `SignalNodeView::cycle_time` 的
  文档自承是 `&Network` 纯函数产物、看不到 `setPhaseDuration`（协议层 `protocol_signal_apply_duration`
  → `Intersection::apply_duration`，`src/signal.rs:325`）对 `cycle_time` / 相位 `duration` 的改写
  ⇒ 「此刻的相位时长 / 下一相位 / 环总时长」**两层都读不到**：静态侧过期，帧侧缺字段。

- **可选方案**：
  1. **A. 不动**，只在文档里说明「运行期改时长后静态侧过期」。代价：消费者（GUI 倒计时）拿不到
     运行期相位时钟，只能自己重放 `setPhaseDuration` 命令史。
  2. **B. 让 `StaticView` 读运行期值**。不可行：`StaticView::from_network(&Network, dt)` 是无状态纯函数，
     根本拿不到 `Simulator`；把它改成运行期快照等于推翻「静态构型 = XML 纯函数」的既有契约。
  3. **C. 帧侧 `SignalStateView` 追加三个运行期字段 + 抬 `VIEW_SCHEMA_VERSION` 2→3**（选）。

- **最终选择**：✅ **方案 C**（全自动档按推荐落盘，随最终汇报呈报）。

- **实现要点**：
  - `SignalStateView` 在 `phase` 与 `lights` 之间新增 `phase_duration: i32`（`Intersection::phase(phase).duration`）、
    `next_phase: i32`（`phase(phase).next`）、`cycle_time: i32`（`Intersection::cycle_time()`）；
    `phase == 0`（无相位环 / 无此相位）时三者均为 `0`。`signal_state_views()` 同一次 `now_phase()` 读数填齐。
  - `VIEW_SCHEMA_VERSION` 2→3（字段集不兼容变更）；`SignalNodeView::cycle_time` 文档指向帧侧新字段。

- **影响**：
  - 正面：运行期相位时钟在帧侧**可读且可证伪** —— 新测试 `signal_state_carries_the_runtime_phase_clock`
    钉死初始 `20 / 2 / 40` → `protocol_signal_apply_duration(1, 1, 30)` 后帧侧 `30 / 2 / 50`、静态侧仍 `20 / 40`、
    node 2 不受影响；`frame_signals_report_the_current_light_per_link` 逐节点对照内核
    `phase(now)` / `cycle_time()`；旧版本拒绝测试覆盖字面量 `1` 与 `2`。
  - 代价：`FrameView` 字段集不兼容变更（`VIEW_SCHEMA_VERSION = 3`），旧消费者会被 `expect_view_schema_version`
    显式拒绝；静态侧 `SignalNodeView::cycle_time` 依旧看不到改写（语义未变，文档已点名帧侧出口）。

- **证伪面（本 ADR 可能被什么推翻）**：
  ① 若将来 `StaticView` 改为运行期快照（推翻「静态 = `&Network` 纯函数」契约），则 `SignalNodeView::cycle_time`
  与帧侧三字段的「静态 / 运行期」分层须重估；
  ② 若将来允许相位号 `0` 作为真实相位（当前 `0` 保留为「无相位」哨兵），`phase == 0 ⇒ 0` 的语义须连同版本号重定；
  ③ 若消费者要求帧侧另带「当前相位剩余秒数」，那是 `now_cycle_time` 口径（`Intersection::now_cycle_time()`），
  属另一次字段增量，不在本 ADR 范围。

### ADR-16：`FrameView` 补 `nmv: Vec<NmvView>`（NMV 上屏，`VIEW_SCHEMA_VERSION` 3→4）（2026-12-22，批次 166 / P1-5）

- **触发**：批次 161（TD-232）已把非机动车运行时完整复刻进内核（`Simulator.nmv: Option<NmvRuntime>`，每步推进），
  但 `src/sim/view.rs` 的 `FrameView` 没有 NMV 字段 ⇒ GUI 只能看车辆/行人/障碍物，NMV 不上屏
  （路线笔记 `research/gui-gap-and-roadmap-2026-12-21.md` A6 / P1-5）。

- **可选方案**：
  1. **A. 不加**，NMV 继续不可见。代价：已复刻的运行时在 GUI 里没有观测面，产品缺口不闭环。
  2. **B. 放进 `StaticView`**。不可行：NMV 个体每步移动/生成/移除，是运行期状态；`StaticView` 是
     `&Network` 纯函数、加载后不变。
  3. **C. 帧侧 `FrameView` 追加 `nmv: Vec<NmvView>` + 抬 `VIEW_SCHEMA_VERSION` 3→4**（选）。

- **最终选择**：✅ **方案 C**（全自动档按推荐假设落盘，随最终汇报呈报）。

- **实现要点**：
  - `NmvView { id: i32, x: f64, y: f64, angle: f64, speed: f64, type_id: i32, external_controlled: bool }`，
    全部字段 `pub` + `Serialize/Deserialize` + `deny_unknown_fields`。
  - `view_frame` 只读投影 `NmvRuntime::agents()`，按 `id` 升序（与 `vehicles`/`people`/`detectors` 同契约；
    与 socket `getNonMotorIdList` 的插入顺序不同，字段文档写明）；无运行时或无个体 ⇒ 空 `Vec`。
  - `angle` 沿用内核/socket 的**度**口径（速度方向 `atan2(vy, vx).to_degrees()`，零速度 0），不是弧度；
    `type_id` = 内核 `non_motor_type_id`（1=Young / 2=Middle / 3=Old）；`external_controlled` = 内核同名标记。
  - `VIEW_SCHEMA_VERSION` 3→4；旧版本 `1/2/3` 由 `expect_view_schema_version` 拒绝。
  - `SOURCE_FIELD_BINDINGS` 增 `NmvAgent → NmvView`（`physics` 私有字段记 `ignored`），自检 18 条 / 17 个 DTO。
  - GUI：`LayerOptions.nmv`（默认 `true`）+ `render::draw_nmv`（圆点 + 朝向短线，按度换算）+ 菜单
    「非机动车（NMV）」复选框；非有限坐标/角度跳过并计 `nmv_skipped`。

- **影响**：
  - 正面：NMV 运行时在 `FrameView` 可观测且可证伪 —— 新测试钉死投影逐字段等于内核 `NmvAgent`、按 id 升序、
    `angle` 度口径、外部标记；只读测试证明每步抓帧不改变 NMV 终态；旧 schema 字面量 `1/2/3` 全部拒绝。
  - 代价：`FrameView` 字段集不兼容变更（`VIEW_SCHEMA_VERSION = 4`），旧消费者被显式拒绝；
    默认路径不调用 `view_frame` ⇒ G1 逐字节不变；`src/sim.rs` 不改。

- **证伪面（本 ADR 可能被什么推翻）**：
  ① 若消费者要求 NMV 分类型配色/标签或轨迹历史，那是在 `NmvView` 上追加字段（须再次升 schema）或纯 GUI 映射，
  不在本 ADR 范围；
  ② 若未来 NMV 视图改按插入顺序（与 socket 一致）以对齐 `getNonMotorIdList`，则排序契约须连同版本号重定；
  ③ 若要求弧度口径 `angle`，应另加字段（或改语义）并再次升 schema，不得静默改现有字段口径。

### ADR-17：`DetectorView` 补当前秒统计值（检测器实时值上屏，`VIEW_SCHEMA_VERSION` 4→5）（2026-12-22，批次 168 / A4）

- **触发**：路线笔记 A4：静态采集点已上屏（批次 162），但 `FrameView.detectors` 只有静态身份
  （`id` / `road_no` / `lane_no`），画布上看不到实时车辆数/平均速度；这些值只在结果面板
  （走 socket `getSingleDataCaptureInfo` 的 1 s 窗口聚合）可见。

- **可选方案**：
  1. **A. GUI 另调 socket 聚合**：GUI 同进程持有 `Simulator`，但结果面板的查询路径需要 `&mut Simulator`
     且是 1 s 窗口口径；画布每帧都要值，另起查询链会引入第二份口径与锁竞争。
  2. **B. 放进 `StaticView`**：不可行，逐秒统计是运行期状态。
  3. **C. 帧侧 `DetectorView` 追加当前秒字段 + 抬 `VIEW_SCHEMA_VERSION` 4→5**（选）。

- **最终选择**：✅ **方案 C**（全自动档按推荐假设落盘，随最终汇报呈报）。

- **实现要点**：
  - `DetectorView` 增 `vehicle_num: i32`（`CapturePoint::num_at(sec)`，未记录=0）与
    `average_speed: Option<f64>`（`CapturePoint::avg_at(sec)`；该秒无样本 `None`）。
  - `sec = self.time.round() as i32`，与采样侧 `sample_capture_points` 写桶的 `sec` 同源（**不是**
    `current_time()` 的 `time + time_step`）。
  - **口径边界**：这是当前秒原始值；socket `getSingleDataCaptureInfo` 是 `interval` 窗口的按车数加权
    聚合、空窗口回 `-1.0`（`detector_api` 的唯一 owner）。视图不复用其聚合，也不填 `-1.0` 哨兵。
  - `SOURCE_FIELD_BINDINGS` 的 `CapturePoint → DetectorView` 的 `derived` 增两字段（源字段仍经
    `num_at`/`avg_at` 访问器读，ignored 不变）。
  - GUI：`render::draw_detector_values` 在采集点菱形下方画 `"{n}辆 {v:.1}m/s"` / `"{n}辆 —"`；
    随 `capture_points` 图层开关；`OverlayStats` 增 `detector_values_drawn/skipped`。

- **影响**：
  - 正面：画布可实时看到采集点当前秒计数与均速；主库测试钉死「逐字段等于内核 num_at/avg_at、
    无样本 0/None、换秒清零」；旧 schema 1/2/3/4 被拒。
  - 代价：`FrameView` 字段集不兼容变更（`VIEW_SCHEMA_VERSION = 5`）；默认路径不调用 `view_frame` ⇒ G1 不变。

- **证伪面（本 ADR 可能被什么推翻）**：
  ① 若产品要求画布显示 socket 1 s 窗口加权值，应另加字段（或改语义）并再次升 schema，不得静默复用；
  ② 若未来 `time` 与采样桶对齐方式改变（例如改 `current_time()` 口径），`sec` 的取法须同步并重定本 ADR；
  ③ 若采集点数量很大导致每帧投影变慢，可在投影侧缓存（但不得引入写状态破坏只读契约）。

### ADR-18：`NodeView` 补 `position`（路口编号上屏，`VIEW_SCHEMA_VERSION` 5→6）（2026-12-22，批次 171 / A7）

- **触发**：路线笔记 A7：路段/连接器编号与比例尺已完成，但 `StaticView.nodes` 的 `NodeView` 只有
  `num` / `tl` / `node_type` 没有坐标，画布无法按原版 `NodeUI.showNo` 绘制路口编号；原版位置 = 相邻路段
  端点平均（排除 rdConnector/rampConnector 引用的端点路段），**不用** XML `<node x/y>`（默认路网里全是 0）。

- **可选方案**：
  1. **A. 用 XML `<node x/y>`**：不可行——默认路网全 0，且原版不这么算。
  2. **B. GUI 从 `StaticView` 现算**：`RoadView` 无路段几何端点（车道折线有，但缺 `upNodeId/downNodeId`），
     无法还原「哪条路段的端点属于哪个节点」；且每个消费者各算一份易漂移。
  3. **C. 主库 `Network` 增 `road_nodes: HashMap<edge, (up, down)>` + `NodeView.position: Option<[f64;2]>`
     + 抬 `VIEW_SCHEMA_VERSION` 5→6**（选）。

- **最终选择**：✅ **方案 C**（全自动档按推荐假设落盘）。

- **实现要点**：
  - `Network.road_nodes` 由 `handle_route` 解析 `<route upNodeId/downNodeId>`（缺省/坏值 0）；
    **不改** `Road` 字段（避免 40+ 测试字面量）与 `src/sim.rs`。
  - `node_position`（`src/sim/view.rs`）：`rd_endpoint_exclusions` 逐条复刻原版 `NodeUI.showNo`
    的三分支守卫（`r2upnode` 收 `to_edge`、`r2downnode` 收 `from_edge`；重叠 rdConnector 时**不是**
    无条件并集；遍历顺序 = `Network.connectors` 的 XML 文档顺序）；按 `edge` 升序遍历路段：
    `down_node_id == num && !r2downnode` → 取折线**末点**；否则 `up_node_id == num && !r2upnode`
    → 取折线**首点**；无命中或平均非有限 ⇒ `None`。
  - **边界**：核心只解析 `connector`/`rdConnector`，未解析 `rampConnector` ⇒ 原版 ramp 排除集缺失；
    未写 `upNodeId/downNodeId` 的旧路网 `position = None`（不画假编号）。
  - GUI：`LayerOptions.node_numbers`（默认 false，与路段/连接器编号一致）、`draw_labels` 返回
    `(route_labels, connector_labels, node_labels)`、`OverlayStats.node_labels`、菜单「显示路口编号」。

- **影响**：
  - 正面：画布可按原版口径显示路口编号；`StaticView` 确定性（按 edge 排序累加，不泄漏 HashMap 序）；
    主库测试钉死 rd 排除/端点平均/缺失与 NaN → None。
  - 代价：`StaticView` 字段集不兼容变更（`VIEW_SCHEMA_VERSION = 6`）；`src/network.rs` 增量解析
    `road_nodes`（默认路径不读 ⇒ G1 逐字节不变）。

- **证伪面（本 ADR 可能被什么推翻）**：
  ① 若将来核心解析 `rampConnector`，须把 ramp 的 `from_edge/to_edge` 加入排除集并重定本 ADR；
  ② 若产品要求用 `<node x/y>` 元数据而不是端点平均，应改语义并再次升 schema（与「忠实复刻」冲突，需裁决）；
  ③ 若节点编号需要显示 z/3D 坐标，应另加字段（`position` 是 2D）。

### ADR-19：编辑器会话整栈持久化（`editor_session.json`）（2026-12-22，批次 184 / T-940A–C）

- **背景**：`RoadEditor` 的撤销/重做栈只活在内存里。窗口一关，「刚编辑到一半的路网 + 可撤销历史」全丢，
  用户下次只能从头改；而 `prefs.json` 只存「最近打开/最近编辑的路径」，不存会话本身。
  G4 编辑器已具备快照（`EditorSnapshot`）+ 撤销/重做 + 脏关闭确认（批次 155 / 160 / 167），
  缺的正是「把这份会话跨进程留住」。

- **可选方案**：
  1. **A. 只持久化当前草稿 + 路径，撤销栈不跨进程**：不满足目标——重启后能接着改，但改错了退不回去，
     等于把「撤销/重做栈持久化」只做了一半。
  2. **B. 用 `serde` derive 全量序列化行结构**：`serde` 未列入 `gui/Cargo.toml` 依赖，新增依赖违反本仓
     「零新增依赖」约定；且 derive 会把 18 类行草稿的字段类型锁进 `serde` 宏，改动面反而更大。
  3. **C. 整栈持久化到独立 JSON 文件**（选）：把 `baseline`/`current` 快照 + `undo`/`redo` 栈 +
     `model_dirty` 整体写进 `<config_dir>/editor_session.json`，恢复时重建会话。

- **决策**：✅ **方案 C**。
  - **文件与位置**：`<config_dir>/editor_session.json`，与 `prefs.json` 同目录
    （`prefs::config_dir()`，`LIIKESIM_GUI_CONFIG_DIR` 可覆盖；平台回落链见 `gui/src/prefs.rs`）。
    独立文件而非塞进 `prefs.json`：两者生命周期不同（偏好长期累积、会话是一次性的），
    会话损坏/被丢弃时不该连偏好一起陪葬。
  - **payload**（顶层 `version: 1`）：`version` / `path` / `source_hash` / `model_dirty` /
    `baseline` / `current` / `undo` / `redo`。`baseline`/`current` 是 `EditorSnapshot` 的 JSON 编码，
    其中 `model` 走 `NetworkDoc::encode()`（保留 base64 / 明文包装），行草稿与 `new_*` 表单逐字段
    原生 JSON（String→字符串、i32/f64→数字、bool→布尔、`RouteRow.geom`→`format_geom` 文本）。
  - **校验（`source_hash`）**：打开/保存/另存/恢复时对**磁盘路网文件字节**算 FNV-1a 64 并记为
    当前模型所基于版本的指纹（小写 16 位 hex；`editor_persist::fnv1a64_hex`，自实现，不依赖
    `std` 的 `DefaultHasher`——后者是随机种子的 SipHash，**跨进程不稳定**，不能用来判断
    「文件是否被外部改过」）。持久化时写这份**已记录**的指纹，不在写盘瞬间重读磁盘；恢复时
    重算比对，不符（文件缺失 / 被外部改动）⇒ 丢弃 + 删文件 + `Discarded(reason)`。原地保存
    （`save`）前也重算比对，不符或读不到 ⇒ 拒绝覆盖并保留草稿，用户可另存为（`save_as` 切换
    会话路径与指纹）。
    同理，JSON 损坏 / 顶层非对象 / `version` 不受支持 / 字段缺失或类型错 / 栈深超
    `MAX_UNDO_STEPS`（100）一律丢弃 + 删文件 + `Discarded`，绝不 panic、绝不安装半个会话。
    **review-184 补**：`version` 严格按 `u64` 比对，JSON 浮点 `1.0`、字符串 `"1"`、`null` 均拒绝
    （`SESSION_VERSION` 是整数版本号，不做宽松数值转换）；被丢弃文件的删除若失败，原因串追加
    「（清理持久化文件失败：…）」，不静默吞掉（否则被目录占位的文件会每次启动重复报「已丢弃」而用户无从得知）。
  - **何时写**：会话发生变化（命令成功 mutated / undo / redo / 几何拖拽结束 / 草稿标脏 / save /
    save_as / open / reload）时推进编辑代号 `edit_revision`（待写谓词
    `persist_pending()` = `edit_revision != persisted_revision`，TD-243 起不再维护独立布尔位）；
    `flush_persistence(now)` 由 `GuiApp` 每帧调用，
    待写变更静置 **0.5 s** 后写盘（防抖：连续编辑不产生一串写盘）。**review-184 补**：连续编辑会每帧
    复位防抖计时，故另设 **max-wait 上限 2.0 s**（`PERSIST_MAX_WAIT_SECS`，从首次进入待写起算）——
    否则不停手就永不写盘，强杀会丢整段撤销栈。退出/关闭路径（`close_requested`
    允许关闭时、`EditorCloseOutcome::ExitApp` 分支）强制 `flush_persistence_now()`。
    **会话干净且 `undo`/`redo` 双栈皆空 ⇒ 删除文件**——未编辑过的会话不落盘，保持「打开编辑器面板
    默认载入仿真路网」的既有行为不被持久化改变。
  - **Discard 语义**：`resolve_close(EditorCloseChoice::Discard)` 的语义就是「丢弃未保存修改」，
    ⇒ 退出后不该再恢复被放弃的内容。`ExitApp` 分支**删除已落盘的会话文件**并清待写状态
    （`persisted_revision` 追平 `edit_revision`）与 `persist_due_since`/`persist_first_pending`
    （`session_path()` 为 `None` 时静默跳过；删除失败只记
    `self.error`，不 panic、不阻止退出）。`HidePanel` 分支走 `reload()`（会话回到「打开时的磁盘状态」、
    双栈皆空），随后落盘判据按「干净且双栈空 ⇒ 删除」处理。
  - **`model_dirty`**：`NetworkEditModel` 在 `from_text` 重建后 `dirty()` 恒为 `false`，且 `src/`
    无 setter（内核侧不为此开洞）⇒ 模型侧脏语义必须单独落盘。恢复时回填
    `EditorSession::restored_dirty`，`dirty()` = `draft_dirty || model.dirty() || restored_dirty`；
    `save()` / `save_as()` 后清零。不这样做的话，「恢复 → 再落盘」会把脏标记洗白成干净。
  - **不新增依赖**：`serde_json` 已在 `gui/Cargo.toml`（基准模式量测帧字节数用）；未开
    `preserve_order` ⇒ 落盘键序为字典序，diff 稳定性已满足，不需要额外排序代码。
  - **触发范围**：只改 `gui/src/`（新建 `editor_persist.rs` + `road_editor.rs` + `app.rs` + `lib.rs`）
    与文档；`src/`、`Cargo.*`、`LS_*` 零改动，G1 逐字节不变（持久化不在仿真默认路径上）。

- **理由**：Discard 之后会话内容回到「打开时的磁盘状态」；此时若持久化文件还在，下次启动就会恢复一个
  与磁盘不一致的旧快照，等于把用户主动放弃的修改又塞回来。**无法证明一致就丢弃**——与 ADR-19 自身
  在恢复侧的失败处置同向（哈希不符即丢弃），也与本仓「宁可丢一次会话，不可静默给出错误状态」的取向一致。
  同理，删除而非「写一份干净快照」是唯一与 Discard 语义相符的处置：写干净快照会在恢复时制造一次
  无意义的 `Restored{0,0}` 提示，并让「打开面板默认载入仿真路网」的既有行为发生变化。

- **后果**：
  - 正面：关闭窗口/退出后重开，会话（含可撤销 N 步 / 可重做 M 步）原样回来；文件损坏、版本不符、
    栈超限、路网文件被外部改动或删除时一律安全丢弃并提示，不会把半截状态装上屏；
    默认路径（`cargo test --release` 的 945 条与 G1 轨迹）不受影响。
  - 代价：多一份磁盘状态需要维护（格式版本号一旦不兼容必须递增 `SESSION_VERSION`）；
    防抖窗口内的最后一次变更若进程被强杀仍会丢（退出路径有强制 flush 兜底，强杀无法兜）。
  - 边界：不跨「不同路网文件」保留撤销栈（打开新文件即重写/清空旧会话落盘）；不做多会话历史；
    不做恢复确认对话框（自动恢复 + 错误提示，用户可继续撤销或重新打开其他文件）。
  - 已否证的备选：方案 A（不持久化撤销栈）只做一半，不满足目标；方案 B（`serde` derive）需新增依赖。

- **证伪面（本 ADR 可能被什么推翻）**：
  ① 若产品要求「放弃修改后仍保留可撤销历史」，则 Discard 的删盘处置须重定义（但那与「放弃」的语义冲突，
     需用户裁决）；
  ② 若将来 `NetworkEditModel` 长出 dirty setter（`src/` 侧改口径），`restored_dirty` 这条补偿通道应
     退役并把 `dirty()` 收回单一来源，否则会出现两套脏语义；
  ③ 若会话规模增长到 `undo` 上限 100 步也撑不住（单快照含整份 XML），须改成分片/增量格式并递增
     `SESSION_VERSION`，届时本 ADR 的「整栈一次性写入」假设失效；
  ④ 若 `prefs::config_dir()` 的平台回落链变化，`editor_session.json` 与 `prefs.json` 的同目录关系
     须同步复核（当前共用同一函数，不各自实现）。

### ADR-20：表族 module（C1）分期实施——一个族只声明一次，读写/校验/行编解码/命令骨架由 module 拥有

- **背景**：`src/network_edit.rs`（8.3k 行）与 `gui/src/road_editor.rs`（13k 行）里，19 个表段
  （`routes` / `lanes` / `nodes` / `connectors` + 下列 15 个：`greenbelt` / `transect` / `queueCounter` /
  `expectedSpeed` / `pedArea` / `pedInput` / `zebra` / `trunkLine` / `droneRoute` / `carInput` /
  `capturePoint` / `signalTiming` / `carRoute` / `staticCarRoute` / `rsu`）
  的同一份知识横跨双 crate、散在 12+ 处：主库每族 DTO + `read_*` + `*_element` + `apply_*_attrs` +
  `validate_*` + `add/update/remove_*`；GUI 每族 `*Row::from_edit/empty/parse` + `row_json!` +
  `EditorCommand` 三变体 + `history_label` + `apply_command_inner` + `EditorSnapshot` 字段 +
  `to_json/from_json` + `diff_lines` + UI 折叠区 + 每族测试。期末架构审查实测：新增一族约 **1,300 行**
  （T-937–939：527+579、596+687）。调用方要逐族知晓接口，是浅的横向接口（shallow）。

- **可选方案**：
  1. **A. 维持现状，只加测试**：每族新增成本不降；下一族仍要改 12+ 处，漏一处即静默不持久化/不撤销。
  2. **B. 引入 `serde` derive 统一编解码**：`gui/Cargo.toml` 无 `serde` 依赖，违反本仓「零新增依赖」；
     且会把 18 族字段类型锁进宏，改动面反而更大（与 ADR-19 方案 B 同因被否）。
  3. **C. 表族 module + 每族一份声明（选）**：一个 module 拥有 schema（段名/行标签/属性表/必填性）+
     读写/校验 + 行编解码 + 快照/差异 + 命令/UI 骨架；每族只声明字段差异与例外校验器。

- **决策**：✅ **方案 C，分期实施**（Strong 候选，跨 crate，单批不可完成）。
  - **seam 落点**：主库新增表族 module（阶段 1 定稿落点：`src/network_edit.rs` 内的 `table_family`
    子模块，或届时另起的独立文件；本 ADR 不预先钉死文件名，避免文档指向不存在的路径），对 GUI
    暴露的唯一表面是「按族名取声明 + 通用 CRUD/编解码」；
    GUI 的 `*Row` 由声明派生，命令变体保留（TD-235 已定 `EditorCommand` 值得保留：无窗口测试、
    `transact`、历史与错误集中靠它），只把「每族手写三份样板」换成「声明 + 一个通用臂」。
  - **分期与每期验收**（每期可分票，每票一个 commit，人写逻辑行 ≤ 1000）：
    - **阶段 0（本批 T-947）**：ADR 落盘 + `TO-TICKETS.md` 立项，不写码。
    - **阶段 1（试点）**：声明式 `read_*`/`*_element`/`apply_*_attrs` 迁移 **2 族**
      （`droneRoute` + `trunkLine`，二者语义最简单且已有真实/合成测试）。验收：保存后 XML
      与迁移前**逐字节相同**；两族既有测试全绿；`validate_saved_network` 对
      `runs/highM_decoded.xml` 通过。
    - **阶段 2（主库写路径）**：`add/update/remove` 由声明驱动，迁移其余表段（嵌套族
      `carRoutes`/`staticCarRoutes`、`pedInfos/*` 最后做）。验收：每族既有测试全绿 + 真实路网
      保存-重读 round-trip 逐字节 + G1 逐字节。
      批次 190 先迁两族写路径（T-949B，含 TD-252），其余族后续分票。语义校验挂在族声明上，
      因为时间区间与编号唯一性依赖整行和同表数据，单个 `AttrKind` 无法表达；沿用原有
      新增全量、航线更新仅校验改动字段、干线更新全量的边界。两形态共用同名直接子元素遍历，
      保留根级末行接任与段内未知节点保护。
      批次 191（T-949C）迁 `queueCounter` + `expectedSpeed` 两族（读路径 + 增删改），并把校验器
      需要的**模型上下文**（`routes` / `lanes`）以 `ValidateCtx` 接进引擎（`SectionTable` /
      `RootTable` 的 `validate` 签名扩一个 `&ValidateCtx<'_>` 参数，既有两族校验器接受 `_ctx`、
      语义不动）。两族校验策略**逐族保留不统一**：`queueCounter` 为 lets-own 同值豁免、
      `expectedSpeed` 不豁免自身；迁移前后 12 场景保存 XML 逐字节相同。
      批次 192（T-949D）沿用段内列表迁移断面与绿化带。绿化带的点列在读取时允许缺失，
      写入时须校验几何并规范化坐标。采用独立的 `Geom` 属性类型复用现有点列编解码，
      避免将点列降为文本后在表族内再次解析。断面的 `coordinates` 仍保留原串。
      批次 193（T-949E）迁移 `carInput`、`capturePoint`、`signalTiming`。三族旧逻辑删除最后一行时
      同时丢弃段内未知节点。统一保留未知节点会改变保存结果，故在声明中显式选择按末行删段，
      其他族仍仅移除无子节点的段。路网内缺失整数读作 0，独立配时导入仍严格解析。
      车辆输入多字段非法时的首个错误也属于兼容范围，允许单独指定读取顺序，属性声明顺序仍决定写回顺序。
      批次 194（T-949F）非机动车输入沿用段内列表与末行删段规则。RSU 在段内选最后一条有效记录，
      删除后由前一条有效记录接任。根级末行遇到解析错误需拒绝，普通列表又暴露全部行，均不适用。
      增加 `section_last_valid` 形态，复用同名直接子元素遍历，先编号再筛有效性（TD-256）。
      无效同名行占序号，其他节点不占。位置属性映射到两个坐标，读侧保留原编辑器的容错，写侧严格校验。
      余下普通族的非嵌套形态可由现有 `ValidateCtx`（`routes`/`lanes`）与 `SectionTable` 覆盖，但**嵌套族
      （`pedInfos/*`）需要第二次引擎扩展**：`ValidateCtx` 还要带 `ped_areas` 等跨表上下文、
      `SectionTable` 需支持嵌套段形态与删除前钩子（`remove_ped_area` 要查 `ped_inputs` 引用、
      `carRoutes` 有父编号级联）——下一票按此估工作量，不要假设「只加声明」。
      批次 195（T-949G）完成这次引擎扩展并迁 `pedInfos/*` 嵌套三族（`pedAreas`/`pedInputs`/`zebraCrossings`）：
      `SectionRow` 增 `OUTER`（`section("…") under "外层"`）与 `REMOVE_GUARD`（删除前钩子），
      段定位/删除/清理走嵌套 helper（删空内段再删空外层；任一层有未知子节点就保留，与迁移前逐字一致）；
      `ValidateCtx` 增 `ped_areas`/`ped_inputs` 两切片与 `EMPTY`，宏的 `ctx: […]` 子句按族声明填充所需上下文
      （消费 TD-255：未声明的切片为空）；`AttrKind::TrimmedText` 收斑马线四个文本属性（写侧 trim、空串删属性）。
      验收：18 场景 golden 逐字节（期望串为迁移前采集）、81 步差分 + 20 个读容错用例新旧零差、
      highM 保存 16,056 B 新旧同哈希；四核心文件零 diff、G1 逐字节。实现与引擎扩展记 T-949G，
      18 场景 golden 与 5 条行为测试单列 T-949H（一票一提交，各自人写逻辑行 ≤ 1000）。其余带父子级联的族
      （`carRoutes`/`staticCarRoutes`）留后续票。
      批次 196（T-949I + T-949J）迁最后两族 `carRoutes`/`staticCarRoutes`（阶段 2 全部表族收官）：
      引擎第三次扩展——`AttrKind::BoolOrFalse`（缺失 false、忽略大小写 `"true"`，`allCarType` 口径）、
      `SectionRow::LABEL`（子表复用父索引错误前缀）、`ChildSectionRow` / `ChildSectionTable` / `read_children`
      与宏 `shape: child_of(父族, 父字段)`（可选 `parent_default: 字段: "属性" <- 父字段`，缺省回落父值）。
      `staticCarRoutes` 的 `carRouteNo` 缺省回落父 `car_route_no`；父编号变更由 `update_car_route` 在引擎更新后
      级联到全部直接子 `<staticCarRoutes>` 与内存子视图；删父同步删子视图（`index < len` 保护）；子表校验器
      收到父行列表、父索引与同父兄弟切片，错误串与顺序逐字保留。验收：21 场景 golden 逐字节（期望串为
      迁移前采集）、47 步操作/错误串差分 + 12 个读容错用例新旧零差、highM 保存 15,727 B 新旧同哈希；
      另增 4 条行为测试 + schema pin 扩两族，7 条定向变异全杀；lib 985 / 总 993 + GUI 247 全绿、`^warning:` 0；
      四核心文件零 diff、G1 逐字节。实现记 T-949I、golden/行为测试记 T-949J
      （一票一提交，各自人写逻辑行 ≤ 1000）。
    - **阶段 3（GUI 行编解码）**：`*Row` 的 `from_edit/empty/parse` 与 `row_json!` 收进声明；
      `EditorSnapshot` 字段与 `to_json/from_json` 由声明枚举驱动。验收：ADR-19 的
      `editor_session.json` 形状与 `version: 1` **不变**（旧会话文件仍可恢复），GUI 全量测试绿。
      批次 197（T-949K–N）迁入十六族。GUI 保留本地解析器、错误文案及默认值，声明中的别名
      绑定主库 DTO 字段。主库从同一份 XML 属性声明派生只读反查 `EditXmlField::xml_attribute`，
      仅返回属性名，`TableRow` 和属性类型继续私有。代价是增加一个跨 crate 查询契约。
      反查用于测试，生产会话键仍取草稿字段名，避免 XML 命名变更连带改变旧会话格式。
      快照先解码十五个顶层表族，再解码各自的新增表单，保留原首错顺序。静态路径和它的
      新增表单放在车辆路径行内。路段、车道、节点与连接器表单沿用原有独立处理。
      以 `302528a` 生成的 v1 会话样本核对整栈恢复、再次保存及编辑后的撤销重做。
    - **阶段 4（命令/UI 骨架）**：`EditorCommand` 变体、`history_label`、`apply_command_inner`、
      `diff_lines`、UI 折叠区按族声明生成骨架。验收：无窗口测试可驱动全部族命令；GUI 测试绿。
      批次 198（T-949O）起 `snapshot_families!` 追加 `[cmd list/single/manual …]` 子句，生成
      `EditorCommand` 表族变体、`table_history_label` 与 `apply_table_family_command` 分派；
      T-949P 同一声明生成 list/single 族的 `EditorSession` 增/改（list 含删；单值族删除与
      车辆路径父子方法保留手写特例）；T-949Q1 起 `[ui …]` 子句生成表族 UI 骨架
      （`TableUiFlags`、`EditorSession::ui_*` 折叠区/行编辑/新增表单、`apply_table_ui_flags` 分发；
      Q2 续迁 transects/queue_counters/expected_speeds/ped_areas/ped_inputs；
      Q3 迁 zebra_crossings/drone_routes 与 signal_timings 表体（`[ui body ...]`，信号配时
      XML 导入导出行与折叠区仍手写）。连接器/应急/配时导入导出/静态子行/保存预览等特殊命令保持手写。
    - **阶段 5（收口）**：删除逐族样板与重复测试，测试面收敛为参数化表族测试。
  - **不做的**：不改协议面（socket 68 条命令）；不改 `editor_session.json` 的 payload 形状/版本；
    不引 `serde`；不动默认仿真路径（`src/sim.rs` 零 diff，G1 逐字节）。

- **证伪面（本 ADR 可能被什么推翻）**：
  ① 若某族的字段差异无法用声明表达（父子嵌套、条件必填、跨行唯一性之外的特殊语义），该族保留
     手写并在声明旁登记例外；**例外 > 3 族** ⇒ C1 的「一份声明搞定一族」前提被削弱，回到 Grilling
     重估（可能退化为「只统一读路径」）；
  ② 若阶段 3 无法在不改 `editor_session.json` 形状的前提下完成（行编解码与快照字段强耦合），
     则 ADR-19 的格式承诺与 C1 冲突，需用户裁决是升 `version` 还是保留 GUI 手写；
  ③ 若每阶段真实 churn 持续 > 1.5× 预估且人写行超硬上限，说明「声明 + 通用臂」的抽象税高于样板，
     应停在已迁移族并回写本 ADR。

- **与其它候选的关系**：C3（TD-248，三份真相的原子编辑）并入阶段 2/3 的 seam——原子编辑是表族
  module 的职责，不单独立项；C4（TD-249）已在本批单独收口（画布准入与右键优先级进编辑器），
  不依赖本 ADR。C2（TD-247）已在本批收口（RSU 限速 seam）。

### ADR-21：路网保存前拒绝 XML 1.0 非法字符（读侧宽容 / 写侧拒绝，判据单源）（2026-12-23，批次 189 / T-950A）

- **背景**：`NetworkDoc` 的解析器（quick-xml）是**宽容**的——`<a name="x&#1;y"/>` 能解析成功，
  属性值里带 `U+0001`。而渲染层 `escape_attr`/`escape_text` 只转义 `& < > "` 与 TAB/LF/CR，
  **不转义 C0 控制字符**（XML 1.0 里 C0 连字符引用都不允许，转义也救不了）。结果：模型读进来的
  既有坏值被**原样写回磁盘**，产出不是 well-formed XML 的文件；而 `validate_saved_network`
  用的还是同一个宽容解析器，返回 `Ok(())` ⇒ 全链路无人报错（TD-250，期末四轴 Falsify F6 实测）。
  另一处相关事实：写侧字段校验 `network_edit::validate_xml_text` 早已拒绝这些字符，
  但**只作用于用户新输入的值**，对「读进来的既有坏值」无效。

- **可选方案**：
  1. **读侧即拒**（解析失败）：最严，但会把「打开既有坏文件去修」这条路彻底堵死，
     与 TD-239 已确立的「读侧宽容、写侧严格」口径冲突。
  2. **渲染层替换/丢弃非法字符**：静默改数据，用户不知道自己丢了内容。
  3. **写盘前拒绝并点名位置（选）**：读得进、改得动，但**写不出去**，错误串指出
     「哪个元素、哪个属性/文本」；用户改完该字段即可保存。

- **决策**：✅ 方案 3，并补一条**读侧分层**（review-250 发现不可修死锁后加）：
  - 判据单源：`network_doc::is_legal_xml_char` 按 XML 1.0 `Char` 产生式
    （`#x9|#xA|#xD|[#x20-#xD7FF]|[#xE000-#xFFFD]|[#x10000-#x10FFFF]`），
    写盘守卫（`illegal_xml_char_location`，遍历元素名/属性名/属性值/文本/CDATA/注释）
    与 `network_edit::validate_xml_text` **共用**它——原先两份手写判据已合并。
  - **读侧分层**：许可改的字段（属性名/属性值/元素名，可在表格里编辑）保留「读侧宽容 + 写侧拒绝」；
    **不可编辑节点**（文本 / CDATA / 注释，`NetworkEditModel` 无修改入口）里的非法字符在
    `NetworkDoc::from_text` **读侧即拒**（错误串点名元素与节点类别）——否则「能打开、任何保存都被拒、
    矛头指向不存在的编辑动作」是死锁（review-250 第 3 条）。写盘守卫仍覆盖全部节点（防 `root_mut`
    程序化注入）。
  - 拒绝点在 `NetworkDoc::save_to` 的**临时文件创建之前**：拒绝时目标文件与 `.tmp` 都不产生
    （原子性由测试钉住）。`NetworkEditModel::save_to` / `save_and_validate` 因此自动继承。
  - **渲染层保持无错**：`to_xml()` / `encode()` 仍原样输出（GUI 预览、`editor_session.json`
    快照、既有逐字节 golden 都依赖它们无错返回）。边界写清楚，避免后来人以为渲染层也校验。

- **不做的**：不改解析器宽容度；不做字符替换/删除；不动 `editor_session.json` 形状
  （快照里若含非法字符，`serde_json` 会转义成 `\u0001`，JSON 本身合法，真正被拒的是随后的路网保存）；
  不拦**结构面**（注释里的 `--`、CDATA 里的 `]]>`、名字里的 `<`/空格/`=`）——这些经解析路径不可达、
  只能由公开可变字段注入，已记候选 TD-254。

- **证伪面**：
  ① 若将来有真实路网必须保存含 C0 的值（例如某第三方字段本就要存控制字符），本决策会挡住合法用例
     —— 届时需要的是「白名单字段 + 显式开关」，不是放宽全局守卫；
  ② 若 GUI 侧希望**保存前**就把非法字段高亮出来（而不是等到点保存才报错），需要把
     `illegal_xml_char_location` 提升为公开 API 供 GUI 预检——本轮按 YAGNI 保持私有，等有真实需求再开；
  ③ 若 XML 1.0 之外的方言（如允许 C1 控制字符的 XML 1.1）成为需求，判据需要升版并重跑
     golden/`proto_smoke`（当前全仓按 XML 1.0 判定）；
  ④ 若读侧拒「文本/CDATA/注释」被证明挡住了某个合法工作流（例如用户要打开带非法注释的旧文件
     手工查看），可退化为「读入时把这几个节点剔除并提示」——本轮选择直接拒，不静默改数据。

- **与其它候选的关系**：TD-250 的「读侧不校验」另一半（语义字段的读侧宽容）由 TD-239 处理，
  两者同族不同层（本 ADR 管**字符合法性**，TD-239 管**语义字段校验时机**）。

### ADR-22：实验任务记录与跨引擎/GUI 共用契约（2026-12-24，批次 209 / T-971 & T-973）

- **背景**：批次 208 的 `sweep.py` / `analyze.py` 只面向完整 54 回合 Rust 矩阵；下一批要同时做
  跨引擎（Java 原版 / Rust）排序验证与 GUI 实验平台。原脚本无子集、无逐任务记录、无结构化进度，
  GUI 不能硬编码 54 这个数字，也不能用「退出码 0」代替校验。
- **决策**：
  1. **每任务一个 `task.json`**（`benchmarks/vsl/task_record.py`，schema_version=1，唯一 owner = 软件线）：
     `experiment_id`、`task_id`（`<engine>_d<demand>_s<sim_seed>_v<speed>_r<repeat>`）、`engine`、
     `profile`（`formal` / `smoke`）、`config`（计划：net+sha256、需求、限速、客户端种子、仿真种子及
     是否可控、重复号、端口、步长/预热/周期/总时长/统计出口/初速/固定限速/固定模式）、`build`
     （引擎与训练客户端指纹）、`output_dir`、`status`（queued / running / validating / done / failed /
     cancelled）、`exit_code`、`validation`、`effective`（从真实 config.json 与 windows.jsonl 提取的
     生效值）、`error`、起止时间与墙钟。**计划与实测分离**；`done` 必须 `validation.ok=true` 且
     `exit_code=0`。`profile=formal` 只接受冻结的标准时序（0.1 s / 180 s / 30 s / 3600 s / 出口 4 /
     初速 108 / fixed），否则为 smoke，smoke 不进正式统计。
  2. **Java 仿真种子不可控**是断言：`engine=java` 必须 `sim_seed="uncontrolled"` 且
     `sim_seed_controlled=false`，重复按独立样本报告，不虚构同种子配对；Rust 记录 `LS_SEED`。
  3. **脚本单一修改人**：`benchmarks/vsl/sweep.py`、`analyze.py`、`dashboard.html`、`README.md`
     由软件线（T-973B）唯一修改；实验线（T-971）只通过公开接口与 `task_record` 读写自己的新文件
     （`cross_engine.py`、`compare_engines.py`、`vsl_coverage.py`）。默认 CLI 不带选择参数时保持
     原 54 回合行为与既有结果布局可读；新矩阵走 `--plan plan.json` 并写 manifest 的 tasks 列表。
  4. **结构化进度**：runner 追加 `progress.jsonl`（task 状态与整体事件，含 attempt/序号/时间），
     GUI 与 CLI 读同一文件；单任务独立校验并产出摘要，部分矩阵在 `analysis.json` 与 dashboard
     明示 expected/present/missing/invalid，禁止用 0 填缺项或硬写「54 回合」。
  5. **GUI 执行**：后台线程启动 `sweep.py --plan` 再 `analyze.py`，状态机与 cancelled/failed 落盘；
     取消只杀本任务进程树；重试写新 attempt 目录，不覆盖历史；只有 `done`（校验通过）才能打开结果。
     过期事件按 attempt 标识丢弃。
  6. **结果时刻与单位**：结果快照携带 epoch/seq/sim_time；面板显示快照时刻与当前仿真时刻，过期显著
     标注，暂停即自动刷新；CSV 导出带 epoch/seq 守卫（与 worker 当前不一致拒绝），图表导出在过期时
     拒绝，禁止一次导出混用两个时刻；车道限速 m/s 与 RSU km/h 同时显示换算。
- **不做**：不改 `src/sim.rs` 默认路径；不把 Java 无同种子配对包装成配对；不把固定限速结论外推到
  动态控制/真实道路/Java 通用；不新增 `LS_*` 开关；不重写 `runs/vsl208/`。
- **证伪面**：① 若将来 Rust 观察器支持非标准时序，需要把 `profile=formal` 的冻结时序表升版并同步测试；
  ② 若 Java 以后暴露可控种子，需改 task_record 的断言与跨引擎统计口径；③ 若 GUI 需要在运行中热改
  仿真参数，必须另立 ADR，当前配置页把时序设为只读（执行与校验固定标准时序）；④ 若任务目录布局
  再变，`analyze.py` 必须同时保留旧布局读取分支，否则 `runs/vsl208` 不再可读。



### ADR-23：独立控制 Rust 需求场景（T-972，批次 210）

- **背景和约束**：ADR-5 保留了按路段和输入序号固定的泊松流。只改交互种子无法覆盖到达波动，旧实验必须能逐字节重放。
- **选择**：保留 LS_SEED 的职责。新增可选 LS_DEMAND_SEED，显式值乘以 SplitMix64 步长后与旧来源种子相加后用 SplitMix64 终混函数打散，避免相近输入直接作为 LCG 初态。未设或解析失败完全跳过混合。沿用现有栈模式的车型子流派生。
- **替代方案和代价**：共用交互种子会混淆两种效应。每份 highM 计划固定一个需求种子，分目录运行，避免跨场景借用 108 基线，代价是跨场景汇总需另做。计划使用十进制字符串保留 u64 精度。重复仅验确定性，独立样本数按不同需求场景计。Java 保持 uncontrolled。

### ADR-24：观察、编辑和分析共用地图（T-974，批次 211）

- **背景**：原有三块侧栏默认宽度合计 1300 px，初始窗口宽 1280 px。仿真状态归 worker，编辑草稿可能属于另一份文件，切换布局不能重启仿真或丢弃草稿。
- **取舍**：叠加多个可缩放面板保留并排阅读能力，但依赖手动收起。选择互斥布局，观察显示检查器，编辑显示左侧编辑器，分析显示右侧结果。复用面板可见性推导当前视图，切换统一处理，显式关闭编辑仍走脏检查。
- **联动**：沿用 Selection 作为地图选中态。列表或面板发起定位时只移动一次相机，地图点选保持视角。只向同文件的编辑器传路段号。周期图输入经显式定位才移动地图，避免逐键输入时跳转。切换视图不提交草稿，不触发导出。
- **代价**：查看完整检查器需切回观察。地图反映当前已加载路网，编辑中的几何仍走已有草稿叠加层。

<a id="adr-25"></a>

### ADR-25：动态交通控制实验的首批立项范围与验收口径（批次 212，2026-12-24）

**决策背景**：[实验就绪度调研](../research/experiment-readiness-2026-12-24.md)记录了 GUI 生产启动链路的两个阻断点、历史 DQN 对照结果和指标缺口。需要同时解决实验能否执行、控制是否生效、结果能否公平比较三个问题。

**前提拆解**

- 不可变事实：已有 highM 固定限速和默认轨迹基线。原始样本需保留。相同交通场景的确定性复跑不能增加独立样本量。Java 随机源仍不可控。
- 习得惯例：highM、180 秒预热、30 秒控制窗、108 km/h 对照来自既有实验。首轮沿用以便回归，其他场景须另记适用范围。恒 108 和不施加控制须分别定义。

**可选方案**：直接扩大训练能复用现有程序，但难以区分策略失效、动作未生效和指标遗漏。先打通真实执行、场景、诊断、对照和评价，会推迟大规模训练，但能逐层核验结果。

**已确认的选择**：用户批准先立项 T-975～T-979，保留调研记录与决策共识。当前不启动实现。既有 ADR-11、ADR-22～24 继续适用，不重设 6/8 验收带，不据此批准新增环境开关。T-980～T-984 仅为前次建议，未立项。工单状态只在本机 TO-TICKETS 维护。

**执行建议与验收草案**（供认领时细化，具体算法和数值阈值尚未拍板）

| 工单 | 交付与可复核的通过条件 |
|---|---|
| T-975 | 在独立输出目录从真实 GUI 发起 highM 3600 秒实验。依次完成批跑、观察器回放、分析，114 窗全部匹配，面板可打开报告。核对非默认 Python、交互、需求种子从表单、计划到实际进程与记录一致。旧输出不可覆盖，失败、取消、重试和缺回放均不得误报完成。 |
| T-976 | 在 highM 上组合主线与匝道需求、分时变化、需求种子和交互种子。交付可复跑清单与训练、验证、测试划分。同一场景跨策略共享，跨集合重复输入可检出。抽验同配置复现、异需求改变到达序列、默认配置不变。 |
| T-977 | 用限速下降、恢复和多次切换记录命令、广播、逐车接收或应用、速度响应和出区恢复。按车道、车型及跟驰状态区分可观测样本，报告覆盖分母、延迟分辨率、缺失与不可观测项。对账已有短探针，不用超速比例代替接收率。 |
| T-978 | 统一观测、动作、时钟、重置与逐窗日志，接入固定控制和至少一种可解释的反馈规则。固定 108 复现旧基线，反馈策略在构造输入和实跑路网中验证动作切换、边界与回放。没有收益也可通过工程验收。 |
| T-979 | 统一统计期，分别列出入口等待、在网时间、未完成行程、主线/匝道、拥堵及出口指标。说明预热与截尾口径，核对车辆守恒并防止重复计时。按匹配场景计算差值与区间，标出样本量；缺配对、零出口和重复运行不得伪造有效样本。 |

**依赖与影响**：建议先修 T-975。T-976 与 T-977 可独立准备，T-978 用两者验证场景和动作，T-979 可提前定义口径，最终用 T-978 的同场景对照验收。首轮产出应能解释策略在哪些条件下改善、持平、恶化或证据不足。是否扩大训练或迁移到 Java 留待结果复核。

<a id="adr-26"></a>

### ADR-26：highM 需求场景目录与场景计划扩展（T-976，批次 219）

**背景**：ADR-25 要求 T-976 在 highM 上组合主线与匝道需求、分时变化、需求种子和交互种子，交付可复跑清单与训练/验证/测试划分。既有计划的 `demands` 只能给六条 `carInput` 施加同一比例，无法表达独立主线/匝道需求与分时变化，也没有跨集合重复输入判据。

**选择**：
- 场景目录 `benchmarks/vsl/scenarios/catalog.json` 显式列 `train` / `validation` / `test` 场景；每个场景含 `id`、`split`、`mainline_pct`、`ramp_pct`（各为标量或 3 元素正整数列表，对应 highM 主线 1 / 匝道 5 的 `0–900 / 900–2700 / 2700–3610` 三个时段）、`demand_seed`、`interaction_seed`（两者均用 `default` 或无前导零的十进制 u64 字符串）。缩放沿用 `(volume * pct + 50) // 100`，全部 100 返回原始路网字节。
- 输入签名 = 取整后的六个 `carInput.volume` + `demand_seed` + `interaction_seed`；`scenario_library.validate_catalog` 拒绝重复 id 与跨集合/集合内重复签名（标量与列表写法归一化后等价也会命中）。
- 场景与策略解耦：`build_plan(scenario, speeds=...)` 用同一场景展开不同固定限速策略；场景计划以 `scenario` 字段取代旧 `demands` / `seeds` / `demand_seed`，任务目录与 ID 使用 `sc<id>_s<交互种子>_v<限速>_r<重复>`，路网写 `sc<id>.xml`；任务记录与分析记录携带场景字段并互相核对，`demand_pct` 固定写 100 仅作旧分组轴占位。旧计划与默认 54 回合路径的键集、目录名和路网字节不变。
- 跨引擎工具拒绝场景计划/任务；Java 随机源仍不可控，不作场景配对。

**代价与边界**：一个计划只承载一个场景（跨场景汇总由目录层另做）；`demand_pct` 占位值兼容旧分组但需读 `scenario_id` 区分；新增场景须显式入目录并通过签名唯一性；首轮只覆盖 highM 六输入三时段结构，其他路网或时段数须扩展格式。

**证伪面**：① 若后续需要同计划内多场景或按场景汇总，需要扩展 analyze 分组键与 manifest 场景列表；② 若路网/时段结构改变，`HIGHM_VOLUMES` 顺序与 `scaled_net` 校验必须升版；③ 若 T-978 策略接口替换固定限速列表，`build_plan` 的 policy 入参与任务 `speed_kmh` 映射需同步；④ 若 Java 获得可控需求/交互随机源，跨引擎拒绝项需重新评估。

<a id="adr-27"></a>

### ADR-27：VSL 逐车诊断读面与多段限速追踪（T-977，批次 220）

**背景**：ADR-25 要求 T-977 记录限速下降/恢复/多次切换下的命令、广播、逐车接收或应用、速度响应与出区恢复，并按车道、车型、跟驰状态分层。既有 `vsl_coverage.py` 每 1 s 只读协议四层，无法区分逐车 latch 或跟驰状态，也没有多段调度与逐车事件账本。

**选择**：
- `Simulator::vsl_vehicle_state(id) -> Option<VslVehicleState>` 提供只读单车诊断：`in_control_zone` / `latched` / `on_road_phase` / `leader_gap_m`，直接复用内核 `in_vsl_zone` / `vsl_latched`，前车按 `(edge, lane, pos, id)` 顺序取最近前方车辆（诊断用；不是新协议命令、不改默认行为）；T-993 将匿名四元组改为命名字段并新增同义批量 `vsl_vehicle_states`。
- 新增 `examples/vsl_trace.rs`：按 0.1 s 网格执行任意连续限速段计划，输出 meta + sample JSONL（RSU 状态、逐车 zone/latch/phase/speed/type/leader gap/type cap）；`benchmarks/vsl/vsl_diagnostics.py` 解析、分层、计算覆盖分母、应用/清出延迟与速度响应，并报告缺失/不可观测项。
- 对账口径：把 0.1 s trace 重采样到既有探针的 1 s 网格，复用 `vsl_coverage.sample_zone_stats` / `summarize`；因协议侧速度为 f32 口径，容差 1e-4 m/s。超速比例只作速度辅助字段，不作为接收/应用率。

**代价与边界**：OBU 下行接收事件在协议中不可观测，报告为 `unobservable`；latch 位是内核 apply 相位证据，不等于 OBU 实际收包。`type_cap_ms` 是按车型共享表，单车的清出不代表全局上限一定恢复（其他同型车仍可能 latch）。首轮只覆盖 highM 路网和固定 dt=0.1 s；逐车前车是诊断近似，不替代内核 `LaneIndex`。

**证伪面**：① 多车同类型仍 latch 时不应把全局 type cap 恢复当逐车事实；② 车辆离开 trace 前仍 latch 要记 `latched_at_trace_end` 或 `disappeared_while_latched`，不能伪造 clear；③ 零在区样本时覆盖率分母为空，输出 `None` 而不是 0/1；④ 1 s 对账若差超过协议 f32 容差则不得声称一致。

<a id="adr-28"></a>

### ADR-28：统一固定/反馈控制策略接口与决策回放（T-978，批次 221）

**背景**：既有固定限速实验通过外部训练程序 `main.py --mode fixed` 跑，动作在整回合恒定，无法表达按观测切换动作的反馈策略，也没有统一的策略边界/回放验收。直接重写环境会复制 observation、时钟、重置与奖励，带来口径漂移风险。

**选择**：
- 复用 `训练程序/env/LiikesimEnv`（reset、时钟、BSM 观测、奖励、`simulation_steps.csv`、逐窗 `windows.jsonl` schema）作为唯一观测/时钟/重置/日志实现；`benchmarks/vsl/policy_runner.py` 只增加策略层、服务器起停与日志落盘。运行用项目 Python 3.12（需 numpy），通过 `--trainer-dir` 指向本机训练程序目录；不改变训练程序文件。
- `benchmarks/vsl/control_policy.py` 提供纯函数策略：`fixed` 恒发一个梯级限速；`feedback` 按上一窗 BSM 观测 `mergeMeanSpeedMs` 做滞回控制——`< low_ms` 降一档、`> high_ms` 升一档、带内/缺失/非有限保持；梯级 `[60,70,80,90,100,108]` km/h，`action` 索引与训练程序 `speed_limits` 默认顺序一致。参数只允许 `low_ms < high_ms`，初值为预热 108。
- 每窗日志沿用训练程序 schema，额外 `policy.json`/`config.json`/`summary.json`；`--compare-log` 逐窗比较（忽略墙钟字段，浮点按 9 位小数），`--replay-log` 从日志 observation 重放策略并逐窗核对动作。固定 108 使用同一 trainer Env 复现旧基线；反馈规则工程验收不要求优于固定基线。

**代价与边界**：`policy_runner.py` 依赖训练程序 `env` 目录与 numpy（不随仓库分发），只在完整环境可跑；策略只读 BSM 观测，不直接读交通真值；反馈规则是单阈值滞回基线，不是学习策略，结果只作工程验证；`--compare-log` 的 1e-9 浮点容差是因 Python/numpy 版本导致的求和差（实测 ~1e-13），不能据此宣称逐字节相同；墙钟字段始终排除。

**证伪面**：① `mergeMeanSpeedMs` 恰等于 `low`/`high` 必须保持（不是降/升）；② 梯级边界 60/108 不得越界；③ 缺失/NaN 观测不得切换动作；④ 日志被篡改一个动作时回放必须 `ok=false`；⑤ 固定 108 的退出数/奖励与旧基线不一致（超出浮点容差）不得判通过。

<a id="adr-29"></a>

### ADR-29：完整旅行成本、守恒与跨场景配对统计（T-979，批次 222）

**背景**：T-978 的逐窗日志含出口/奖励/交通观测但缺少逐车停留、入口等待、主线/匝道与守恒账本；既有分析器缺配对时会回退均值，零出口也可能被当作有效旅行时间。

**选择**：新增 `examples/trip_observe.rs` 输出逐车 `trips.jsonl`（entry/exit tick、origin 主线/匝道、completed/unfinished）、`windows.jsonl`（30 s 出口/路段 4 通行时间、车辆秒、入口等待车辆秒、队列均值/p95/最大）与 `observer.json` 控制期汇聚。`benchmarks/vsl/trip_runner.py` 从固定策略或 T-978 策略日志生成新目录；`trip_analysis.py` 统一统计期 `(preheat_s, max_s]`，核对 `present_start + new_entries = exits + present_end` 及账本/窗口 vehicle-seconds；比较按 `(scenario_id, repeat)` 配对，重复键/无效/缺配对/零出口样本逐项排除，用配对差值给出 n 与配对 t 95% 区间（n=1 无区间）。

**代价与边界**：入口等待只有总量（`deferred_total` 车辆秒）不能逐车归属；主线/匝道按首次出现的边 5 或 (2,3) 判匝道，其余主线；`max_s` 截尾使未完成为删失，不宣称完整行程；队列 p95 为控制期逐步最近秩；配对区间仅反映已匹配重复/场景的差值波动。**实现补充（T-1001 / TD-280）**：同一确定性输入（场景/策略/种子/统计期/路网与可执行文件指纹）只按最低 repeat 号保留一个样本，其余列入 `deterministic_duplicates`，不增加独立样本量。**实现补充（T-1002 / TD-281）**：配对前要求两侧 `(preheat_s, max_s]` 统计期一致，不一致记入 `period_mismatches`/`unpaired`（`period_mismatch`）且不配对。**证伪面**：预热门槛计入或截尾未完当完成、零出口伪造均值、缺配对回退均值、重复运行当独立样本均判错。

<a id="adr-30"></a>

### ADR-30：无线通信复刻分阶段与第一切片（T-995～T-998，批次 224，2026-12-24）

**背景**：[已知差异 #7](../research/wireless-gap-2026-12-24.md) 记录 Java 对每个数据包计算传播与接收条件（默认链 LogDistance → Shadowing → Nakagami、灵敏度与 SIR 门限、传播时延），Rust 的 `emit_bsms` 在覆盖圆内直接把 BSM 记为收到且 `receive_time == generation_time`；`Rsu` 不解析 XML 的无线电属性，只改功率时 Rust 收包集合不变。调研给出分阶段方案（M1 接口/时钟 → M2 单 RSU 上下行 → M3 全节点/干扰/退避 → M4 路由/编码 → M5 联合对拍），建议先验证 M1–M2，并保留 Ideal 作默认路径。TD-268（候选）要求分离 OBU/RSU 功率变化并量化无线收包差异对观测与控制的影响。

**前提拆解**：不可变事实：默认路径 G1 逐字节是硬门；`runs/highM_decoded.xml` 同时含 6 处 `<obu txPower=23.0 ...>` 与 1 处 `<rsu txPower=23.0 ...>`；Java 侧功率试点同时改了两端，不能归因于 OBU 功率；Java 的 `Signal` 载频实参为 2.4e9 Hz（`PhyLayer.java:144`），路径损耗 d0=1、n=3.0、阴影 σ=4、Nakagami m=2；MAC 退避与重叠干扰属 M3（`MacLayer`/`Channel`），不在 M2 单 RSU 链路内。习得惯例：零新增依赖；环境开关按 `LS_*` 并登记；默认行为改动才需开关义务（新能力默认不进入即零影响）。

**可选方案**：① 直接复刻完整无线协议栈（45–90 人日；本批不可验收，且默认路径风险大）；② 只做「统计丢包/时延」模型（简单，但无法与 Java 功率实验按距离分箱对拍，因为传播模型缺失）；③ **分阶段、默认 Ideal、先落地单 RSU 上行 PHY 收包判决 + 独立随机流/事件时钟**（本 ADR 选择）。M2b 下行 VSL 接收与 Java×Rust 功率分离对拍分别立 T-997/T-998。

**最终选择**：③。新增环境开关两个并已登记 `CODE_WIKI.md` §6：
- `LS_WIRELESS_MODE=ideal|phy`（默认 `ideal`；未知值回落 `ideal`，探针打印生效模式；不声明未实现的 `statistical`/`full` 名称）；
- `LS_WIRELESS_SEED`（十进制或 `0x` 十六进制；默认 `DEFAULT_WIRELESS_SEED`，与 `LS_SEED`/`OBSTACLE_RNG_SEED` 不同；只驱动无线信道随机流）。
- `src/network.rs` 新增 `RadioConfig`（`tx_power_dbm`/`sensitivity_dbm`/`min_sir_db`/`noise_floor_dbm`/`phy_rate_bps`/`interference_distance_m`，默认取 JAR `config.properties` 值 25.0/-92.0/10.0/-100.0/6e6/200.0），`VehicleType.obu_radio` 由 `<obu>` 属性填充、`Rsu.radio` 由 `<rsu>` 属性填充；缺省/坏值回落默认（沿用 `attr_*` 纪律，不 panic）。
- 新模块 `src/sim/wireless.rs`：`WirelessControl` 持有模式、独立 RNG、待到达事件表与阴影缓存；`emit_bsms` 按模式分派（Ideal 原路径不动；PHY 遍历在网且有 OBU 的车辆，生成 BSM 快照，经传播/收包判决把到达事件入表）；每个交通步末尾把事件时钟推进到 `current_time + dt`（严格 `<`，同 `CommClock.runUntil`），按 `(receive_time, 提交序)` 交付给 `VslControl` 的 BSM 缓存（到达序分配 `sequence`、容量淘汰同口径）。
- PHY 公式与 §源码事实同式：`PL(d0)=20log10(d0)+20log10(f)−147.55`（f=2.4e9、d0=1、n=3）、`rx=tx−PL+Shadow(σ=4)+Nakagami(2,1)`；`rx < sensitivity` 丢弃；`SIR = rx − (noiseFloor_mW + Doppler噪声_mW) ≥ minSIR`（无其它发射商）；Doppler `2log10(1+0.02·2·f·|v_radial|/c)` 上限 `noiseFloor_mW×100`；`receive_time = generation_time + d/299792458 + 1872/phyRate`。
- **M2a 明确不含** MAC DIFS/退避、其它节点重叠干扰、路由/OLSR、V2X 消息编码与下行 VSL；`receive_time` 不与 Java 逐值相同，对拍只能比分布/分箱（T-998 预注册）。默认 Ideal 路径与原实现逐字节等价（gate `g1`）。

**代价与边界**：`wireless` 模块只在 PHY 模式被消费；`emit_bsms` 多一次模式分支（Ideal 分支体内连模式判定都只在函数入口做一次）；Ideal 的 VSL apply/clear 仍用区/时钟近似，PHY 改为逐车 `phy_vsl`（T-997，见下）；阴影缓存按发送车 id 存（单 RSU 上下行的 Java `NodePair` 无序对特化）；无线随机流与 Java `ThreadLocalRandom` 不可逐值对齐（Java 随机源本就不可控）。**求值时刻偏离（已登记）**：Java 在 `receiveStartTime` 求 `rxPower`/阴影、在 `onRxEnd` 用活态速度求 Doppler 噪声；本实现统一在生成时刻用 BSM 快照求值（避免事件引用可变车辆状态），时延 ≤0.31 ms、单步位移 ≤3 m ⇒ 偏差远小于 σ=4 dB 阴影与 Nakagami 起伏，对拍只按分箱/分布比较。**坏值回落**：XML `phyRate` 非正或非有限一律回落 6e6（否则发送时延 +∞/负值会让到达事件永不交付或时间倒流；`arrive` 非有限的直接提交也被丢弃）。**RSU 存活**：步末交付前检查 `net.rsu.enabled`，停用时到达事件出队即丢弃（同 Java `receiver::isAlive`）；发送车退出不撤在途事件。

**M2b 追加（T-997，批次 226，2026-12-24）**：
- 下行 VSL 复用 M2a 同一传播/判决链：`submit_downlink_vsl` 发送方 = RSU `RadioConfig`、接收方 = OBU `RadioConfig`；帧长按 Java `AppDataPayload(String,..)`（`msg 字节 + 54`）再加 `MacLayer.estimateSize`（`+20`）得 `vsl_frame_bits`；消息文本 `VSL_UPSTREAM:<limit>:800.0:1750.0`（OBU 只解析 limit，后两段只影响帧长）。到达 = 生成 + `d/c` + 帧长/RSU.phyRate；生成时刻快照求值的偏离同 M2a。
- 时序：沿用本实现的整秒广播相位（1 Hz；与 Ideal 的 `rsu_has_broadcast` / `last_broadcast_time` 同一格点；Java RSU 激活后从 `startTime` 起每 1 s 广播，首拍相位 0.1 s 的差异属已知近似）；每步先做 10 Hz 清出（`checkAndClearExpiredVsl`），整秒再广播/记账；`flush_wireless` 步末按 `(arrive, 提交序)` 交付，下行事件携带广播时的 limit。
- OBU 语义（`handleTextCommand`）：到达时在控制区 ⇒ `currentVslLimit` 为空或值不同才 apply（写共享 `VehicleType.maxSpeed = limit/3.6`）并置 `activeVslSource = RSU`；同值不重写共享表。区外且当前来源为本 RSU ⇒ clear（恢复车型 `type_base_max_speed`）；10 Hz 离区同样 clear。**已知后果（Java 原版如此，非本实现缺口）**：同车型一辆车离区 clear 恢复共享上限后，另一辆仍持有 `currentVslLimit` 但同值广播不重写共享表 ⇒ 其 VSL 实际失效直到限速值变化（`OBUAppLayer.java:54-60` 的 value-gate + `LiikeSimVslSpeedLimitApplier.clear` 的无条件恢复）；测试 `phy_vsl_clear_keeps_other_vehicle_state_but_restores_shared_cap` 锁定。单 RSU 下 `active_vsl_source` 在存在状态时恒 true（字段对齐 Java；多 RSU 未建模）。`VslControl.phy_vsl` 与 Ideal `vsl_latched` 分开；`vsl_vehicle_state.latched` 在 PHY 报告 `currentVslLimit.is_some()`。车辆退出：丢弃逐车状态与在途接收事件，共享车型上限按原版 `deactivate` 不主动 clear；`reset()` 重建全部归零。停用 RSU 不广播/不记账；已调度下行事件不因 RSU 停用撤回（同 Java 只检查 receiver 的 `isAlive`）。
- 明确不含：MAC DIFS/退避/竞争（M3）、多 RSU/其它下行发送者、路由/OLSR/编码（M4）；不逐包对齐 Java `receiveTime`。默认 Ideal 仍逐字节不变（G1 兜底）。

**证伪面**：① 默认模式或 `LS_WIRELESS_MODE` 未知值若改变 G1 轨迹/字节数 ⇒ 判错；② 只改 OBU `txPower` 或只改 RSU `sensitivityr` 不改变 PHY 接收集合 ⇒ 判错；③ `receive_time − generation_time` 与 `d/c + 1872/phyRate` 不符、到达序未按 `(receive_time, 提交序)`、发送车退出误撤在途事件 ⇒ 判错；④ 改 `LS_WIRELESS_SEED` 影响车流轨迹、或改 `LS_SEED` 影响无线抽样序列 ⇒ 判错；⑤ 灵敏度/SIR 边界（等于门限）误判：`rx == sensitivity` 必须**接收**（`<` 才丢）、`SIR == minSIR` 必须接收（`>=`）；⑥ M2b 下行：只改 RSU `txPower` 不改变区内接收/应用集合、或只改 OBU `txPower` 反而改变下行 ⇒ 判错；区外广播误 apply、离开区未在 10 Hz 清出、丢包未保持旧值、重进区未重收、车辆退出仍交付在途事件、`vsl_frame_bits`/到达公式不符 ⇒ 判错。

<a id="adr-31"></a>

### ADR-31：M3 无线通信 `phy_mac`——全节点共享信道、MAC 状态机与应用交付（T-1010–T-1014，批次 229，2026-12-25）

**背景**：ADR-30 的 `phy` 只建模单 RSU 上下行传播/判决，无 MAC 退避、其它节点重叠干扰、NAV、握手与应用交付统计；M3 要在**不改默认 Ideal、不改 `phy` 行为/测试**的前提下提供完整全节点无线机制（`phy_mac`），并与 M2 同输入可比。

**最终选择**：新增模式值 `LS_WIRELESS_MODE=phy_mac`（开关数不变；`ideal` 默认、`phy` 保持；`is_phy()` 仍只代表 `phy`）。新模块 `src/sim/wireless_mac.rs` + `wireless_mac/channel.rs`：`WirelessMacControl` 持有模式、独立无线 RNG（`LS_WIRELESS_SEED`，不碰 `Simulator.rng`/M2 RNG）、`BTreeMap<(EventTime, 插入序)>` 事件队列、`BTreeMap` 节点表（OBU 每车 + 启用 RSU）；周期事件 OBU BSM 0.1 s / RSU VSL 1.0 s / 双 MAC tick 0.01 s（`NodeV2X.activate` 两次）；`advance_to` 严格 `<`（`CommClock.runUntil`）、同刻按插入序、alive 守卫（节点注销/新代次丢弃在途事件）、每事件前 `Channel.cleanup`（`end_time < now`）。PHY：全节点广播/单播 `RxStart`、传播链 LogDistance→Shadowing(σ=4)→Nakagami(2,1)、灵敏度 `<` 丢、重叠干扰 SIR `>=` 收（`getOverlappingTransmissionsAtReceiver` 闭区间 + `distance <= interferenceRange` + Doppler）、NAV 仅可达节点（`computeRxPower >= sensitivity`）、物理载波侦听（`noiseFloor_mW` + 干扰距离内活跃传输功率 `<` 门限）。MAC：`MacState` 七态、DIFS=5.8e-5/slot=1.3e-5/SIFS=3.2e-5、CWmin=15/CWmax=1023、RTS 阈值 1500 bit（严格 `>`）、重试上限 DATA=4/RTS=7（源码 `tick` 恒传 `needRtsCts=false` ⇒ 实际恒 DATA 4）、RTS/CTS/ACK 160 bit、广播 DATA 发送开始出队、单播 ACK/CTS 超时重传。应用：`MacFrame.payload`（`Bsm`/`Vsl`）、网络层 `(src, seq)` 去重（`seen_packets`）、RSU BSM 到达序入缓存（`deliver_bsm`）、OBU VSL `deliver_vsl_message`（与 M2 `deliver_vsl_downlink` 同体）、OBU 10 Hz `checkAndClearExpiredVsl`（离网只丢逐车状态不恢复共享上限）、RSU 1 Hz 目标+区门控入队与入队时刻记账；`AppAction` outbox 在 `Simulator::advance_wireless_mac_events` 步末按入队序排空；公开只读 `PhyMacStats` + `Simulator::phy_mac_stats()`（非 `phy_mac` 返回 `None`）。

**源码事实保留（不修补、测试锁定）**：① `PhyLayer` 6 参构造未赋值 `energyDetectionThreshold_dBm` ⇒ **0.0 dBm**（非 `config.properties` 的 -85）；② 每节点双 MAC tick 流（同拍偏移随机）；③ `MacLayer.responseFrameSizeBits=112`、ACK/CTS 896 bit；④ `MacFrame.setDuration` 固定 6e6 bps：DATA=`size/6e6+SIFS+896/6e6`、RTS=`2*160/6e6+3*SIFS+2*896/6e6`（`MacFrame.java:41`）、CTS=`2*160/6e6+2*SIFS+896/6e6`、ACK=0；⑤ `tick` 恒传 `needRtsCts=false` ⇒ RTS 重试也按 DATA 上限 4；⑥ 重试耗尽分支不重置 `macState`；⑦ ACK 帧 sequence 恒 0（`MacLayer.java:110`）⇒ 首帧（seq 0）后单播 ACK 永不匹配、第二帧起重试耗尽；⑧ 干扰列表不排除本节点自身发送（`Channel.getOverlappingTransmissionsAtReceiver` 源码语义；`energyDetectionThreshold_dBm=0.0` 等源码事实保留）。**2026-12-27 复核更正（T-1100）**：原结论「RSU 默认 25 dBm + 行驶 Doppler 封顶 ⇒ 真实步进下 OBU 收 VSL 失效率高（实测 `rx_delivered_obu_vsl=0`）」不成立——该零交付来自从未提交限速目标的无目标探针（目标缺失 ⇒ RSU 不入队广播），且 highM 实际 RSU `txPower=23 dBm`（`25 dBm` 为缺省值）。显式目标与无目标对照见 `benchmarks/wireless/REPORT.md` ④（无目标零广播/零交付，显式目标才产生广播与交付；数字与累计口径以该表为唯一处）。交付 ≠ 生效，源码事实保留但不据此推断下行不可达。以上在代码注释/测试/`benchmarks/wireless/REPORT.md` M3 节具名；M4 单播/路由接入前须评审决策。

**代价与边界**：`phy_mac` 仅在显式模式激活，默认 Ideal 与 `phy` 输出/fixture/测试不变（G1 逐字节 `447232A8…0EAB`）；`phy_mac` 不逐包/逐值对齐 Java（RNG 不可播种、同刻顺序与传播快照口径不同），只做内部三模式与构造场景实测（`wireless_probe` `# stats`）；事件时钟开销使 highM 30 s 墙钟约 176 ms（`phy` ~16 ms）；`MacFrame` 应用载荷只建模 BSM/VSL 语义（VSL 帧长同 `vsl_frame_bits`，不构造 Java 文本串）；不含路由/OLSR/编码（M4）、不含 Java 在线对拍（M5）；M3 未新增 `LS_*`（仍 42），`Cargo.toml/lock` 零 diff。

**证伪面**：① 改 `ideal`/`phy` 任一输出或 G1 字节 ⇒ 判错；② 同种子两次 `phy_mac` 输出/统计不一致，或 `LS_WIRELESS_SEED` 改变车流轨迹 ⇒ 判错；③ 灵敏度/`SIR`/RTS 阈值/NAV 边界错（等于门限误判、`>` 写成 `>=`、NAV 未到期提前发）⇒ 判错；④ `(src,seq)` 去重失效、BSM `receive_time` 不在到达时刻、OBU 离区不清出 ⇒ 判错；⑤ `setDuration` 固定 6e6 / RTS 3 个 SIFS / ACK duration 0 不符 ⇒ 判错；⑥ 非 `phy_mac` 暴露 `PhyMacStats` 或读取改变输出 ⇒ 判错。

<a id="adr-32"></a>

### ADR-32：对齐原版能力与训练吞吐路线图（T-1042，批次 238，2026-12-25）

**背景**：[alignment-roadmap-2026-12-25.md](../research/alignment-roadmap-2026-12-25.md) 汇总对齐原版的差距：验收 6/8（ADR-11 终态）、已知差异 #1–#65、GUI 拓扑/字段/画布缺口、实验模板固定 highM、以及性能瓶颈在客户端（端到端 42.5 s 中约 80% 为 Python/窗口开销；服务端步耗时 0.2–0.29 ms/步）。

**前提拆解**
- 不可变事实：socket 68/68 已实现；默认路径 G1 逐字节；`Cargo.*` 零 diff；训练程序需零改动可接；ADR-11 已拍板维持 6/8；当前端到端 52.5× 的剩余时间主要在客户端。
- 习得惯例：新增偏离按标定项 + `LS_*` 登记；性能与能力改动必须先过 `gate --full`/`proto_smoke`/`corpora`/确定性；研究文档只做规划，实施走 `TO-TICKETS` 显式认领。

**可选方案**：A 先追 8/8 精度；B 先补 GUI 全功能；C 性能/训练吞吐优先、能力矩阵分阶段推进。A 与 ADR-11 冲突且历史证据为负；B 的拓扑交互依赖尚未拍板的开放问题；C 直接对应用户“极大提升训练吞吐”的目标，且不阻断后续 GUI/实验工作。

**最终选择**：C。用户拍板：
1. **ADR-11 维持 6/8 终态**，不重锚带、不换标定哲学、不追 `mean_vehicle_count`/e2e reward。
2. **保持 `Cargo.*` 零 diff**；图片解码/XLS 等需新依赖的能力不进入本轮，若要做先改政策并单独立项。
3. **优先仿真/编辑器/实验核心**；外部 HTTP、SUMO、软件激活、专有信号控制机等按价值取舍，不盲目照搬；不实现清单见路线图 §1。
4. **“极大提升”= 训练吞吐/并行 episode**；固定基准覆盖单步、单回合、N 路并行吞吐、内存、GUI 帧率，先测基线再定目标。
5. 能力矩阵与阶段工单落 `research/alignment-roadmap-2026-12-25.md` 与 `TO-TICKETS.md`：T-1043–T-1054（性能/吞吐 → GUI 拓扑/编辑 → 实验/训练 → 行为对齐 → 工程/发布）；不把 8/8 精度攻关混入本轮。

**理由**：当前服务端已 211–308× 步级加速，继续只压内核收益有限；并行 episode/低开销客户端直接对应训练吞吐目标。ADR-11 维持避免高成本、低置信的精度重开；零依赖政策保护现有门禁与可复现性；核心优先符合项目“可复现 RL 环境 + 交通仿真基座”的定位。

**影响**：正面——性能/吞吐与能力对齐各有明确工单和验收，GUI/实验不再与精度目标互相拖累。代价——背景图片/XLS 等能力继续缺位；拓扑删除策略、节点联动、rd/ramp 重建仍需用户先拍板；并行吞吐受 CPU/内存限制，原生路径会偏离零改动训练程序兼容层（只能并存，不能替换）；性能目标须等 T-1043 基线。

**证伪面**：① 并行 N 路吞吐扩展远低于预期 ⇒ 需提前转 T-1046 原生/低开销路径或重排优先级；② 性能改动破坏 G1/确定性/协议 ⇒ 回退并按正确性护栏优先；③ 已知差异出现用户可见影响 ⇒ T-1053 提前；④ 拓扑开放问题未拍板或零依赖政策阻碍能力 ⇒ 单独立 ADR，不静默改政策；⑤ 若用户未来重开 ADR-11，须新 ADR 取代本节，不把 8/8 混入本路线图。

<a id="adr-33"></a>

### ADR-33：`RsuView` 补 `position`（RSU 精确坐标，`VIEW_SCHEMA_VERSION` 6→7）（2026-12-25，T-1056）

**背景**：GUI RSU 覆盖圆与拾取圆心一直按「所属路段首条车道中心线中点」近似；原版 XML `<rsu location="[x,y]">` 已有精确坐标，`Network.rsu` 也已保存 `x/y`。

**选择**：`RsuView` 新增 `position: Option<[f64;2]>`（非有限/缺失为 `None`），`rsu_view` 从 `rsu.x/y` 填入；`VIEW_SCHEMA_VERSION` 6→7（字段集不兼容变更）。GUI `rsu_anchor_world` 优先用 `position`，缺失/非有限时回退旧近似；G1/协议/仿真内核不变。

**影响**：正面——RSU 覆盖圆/拾取与 XML 精确坐标一致；代价——视图 schema 升版，旧视图消费者按既有约定拒绝；仅 ADR 级变更，无新依赖/开关。

<a id="adr-34"></a>

### ADR-34：先冻结 VSL 策略比较规则，再使用未见场景

**背景与事实**　既有策略在已测输入上未超过恒 108。相邻控制窗共享车辆和历史，确定性重复也不能增加独立样本量。只统计出口车辆会遗漏入口等待和期末积压。训练复验仍暂停。

**选项与决定**　沿用旧测试集调参成本低，但会泄漏评估信息。选择复用 ADR-27 至 ADR-29 的诊断、控制和记账，单独冻结新需求与种子、选参规则、配对成本和四种判定。固定档位与反馈策略是本轮对照惯例，不能据此排除所有动态策略。先在开发输入上回放，正式矩阵另行启动。

**影响**　同一控制期内按在网与待入车秒之和比较，已离网车辆贡献包含在在网积分中。额外成本是维护独立场景清单。开发回放只能证明执行路径可用，不能推断正式收益。

<a id="adr-35"></a>

### ADR-35：`ramp_merging` 第二路网跨引擎验证先冻结观测口径与判定规则（2026-12-27，TD-340 设计阶段 / T-1137）

**背景**　`ramp_merging` 目前只有 120 s 轨迹可复现记录与 M1–M6 语料对拍，尚无 Java 原版对照、有效观测窗口、出口/RSU 控制区与跨引擎判定规则。交接文档在默认无控 3600 s 诊断中观察到：需求仅在 0–100 s（代码实际入桶 1–101 s），69 辆车末次轨迹在 114 s；照搬 highM 的 180 s 预热与出口 4 会错过全部车辆并选错出口。

**前提拆解（第一性原理）**
- **不可变事实**：canonical `ramp_merging` 为 road1 主线（50 辆）+ road4 匝道（30 辆）→ road2（4 车道，lane4 加速车道）→ road3（出口）；RSU 半径 500 m 只是通信/观测圆；VSL 控制区按源码规则是 road2 全段 + road1/road4 末 100 m；限速写共享 `VehicleType.maxSpeed` 只压自由流分支，且本网仅一种车型。需求有限导致各固定限速臂最终出口数趋于相同，排序不能以总出口数为主指标。
- **重估惯例**：highM 的 180 s 预热、3600 s 时长、出口 4 与 114 个 30 s 窗属于成对实验合同，不可跨拓扑照搬；跨引擎「同种子配对」在 Java 随机源不可控下不成立，只能按引擎内分布比较。
- **本轮假设（AskUserQuestion 未获答复，按推荐项设计；可被后续新 ADR 取代）**：本轮只出设计与预注册，不实现驱动/不运行矩阵、不改默认标定；对照臂 108/90/60 固定限速，需求 100% 主分析 + 75%/125% 辅助；验收采用门禁 + 分类判定，绝对误差只描述；协议采用直接 socket 最小驱动设计。

**可选方案**
1. 照搬 highM `plan_defaults.json`：否证——预热 180 s 与出口 4 使全部车辆落在观测期外，且出口非 road3。
2. 先冻结第二路网 profile、门禁、判定规则与预注册，再另行实现/运行（**选择**）。
3. 直接跑一轮无预注册的 Java/Rust 对照：会引入事后选口径/调参风险，且现有工具硬编码 highM 形状。

**最终选择**　方案 2。冻结：无预热、t=0.1 s 经一步激活 RSU 后起控，观测期 `(0.1, 180.1]` 共 6×30 s 窗，出口 road3；主指标为 road1/2/3/4 的 `timeExitVehicleTravelTimeList` 之和 ÷ road3 出口数，辅助为控制区均速/出口数/守恒/清空；Java 每单元 n=9 独立重复、Rust 3 个交互种子；门禁 G1–G8 与 `invalid/conflict/supported/partial/inconclusive` 穷尽分类。完整规则见 [方案文档](../benchmarks/model_validation/RAMP_CROSS_ENGINE_PLAN.md) 与 [机器预注册](../benchmarks/model_validation/ramp_cross_engine/preregistration.json)。

**理由**　第二路网无 7 项带且不允许重调参数，先冻结口径可避免把观测窗口/出口/指标选成「看起来一致」；有限需求下行程时间/控制区速度比总出口数更有判别力；分类判定把「方向/排序是否一致」与「数值误差多大」分开，绝对误差保持描述性，避免任意精度带反向成为调参目标。

**影响**　正面——第二路网跨引擎验证有可复现、可证伪的统一口径，覆盖窗口/出口/控制区/样本/判定；不触碰默认路径与 highM 契约。代价——新增 profile/驱动与报告需后续票实现与跑矩阵；`supported` 只证明方向/排序一致，不等于数值等价或 7 项带；Java n=9 × 9 单元与 Rust 27 次运行成本需在实现票承担。

**证伪面**　① 实现时发现原版/本实现在 ramp_merging 上 `setRsuSpeedLimit` 无控制区或 60<108 区均速不成立 ⇒ 控制不可观测，判 `invalid` 并修订方案；② 期末未清空或四路段出口时长字段结构不一致 ⇒ 主指标/窗口假设不成立，另起版本延长 T 或换指标，不静默替代；③ 正式结果出现 `conflict`/`inconclusive` ⇒ 如实列为差异，不据此调参；④ 本 ADR 的推荐项假设若与用户意图不符 ⇒ 以新 ADR 取代，不把本轮设计当用户拍板。

<a id="adr-36"></a>

### ADR-36：发行号收敛到根 `VERSION` 单一来源，crate 版本保留内部语义（2026-12-27，TD-337 / T-1138）

**背景**　`TD-337` 指出版本元数据横跨打包脚本 `-Version` 默认值、环境变量、`gui/build.rs` 与 `Cargo.toml` 的 crate 版本；两个打包脚本此前各自硬编码发行号 `0.3.3`，两个 crate 的版本为 `0.1.0`。复核报告 P2-3 认为有辨识风险；`T-1123` 已让 GUI 横幅同时显示 `发行版 / crate / commit`，但发行号仍是脚本内双写、且与 crate 版本的语义关系未冻结。

**前提拆解（第一性原理）**
- **不可变事实**：`Cargo.toml`/`Cargo.lock` 在 ADR-32 下为零 diff 硬门（`tools/gate.py::DEP_BASE_COMMIT` 判据）；两个 crate 独立构建，根 crate 依赖隔离是既有选择；发行号是产品交付版本，crate 版本是 Rust 包元数据，二者目前不同值（0.3.3 / 0.1.0）且被横幅分列展示。
- **重估惯例**：为「版本号看起来一致」去改 `Cargo.toml`/`Cargo.lock` 或迁移 Workspace，会把一个弱发布标注问题升级为构建/锁文件/门禁基线变更；Gopher 语义上两者也未必必须相等。

**可选方案**
1. 统一为 0.3.3：修改两个 `Cargo.toml` 与两个 `Cargo.lock`，同步 `gate.py::DEP_BASE_COMMIT`、ADR-32 政策与所有包脚本默认值——代价是每次发版触碰锁文件与门禁基线，收益仅为显示一致。
2. 迁移为 Cargo Workspace 共享 `workspace.package.version`：可真正单一来源，但改变两 crate 构建/锁文件布局，违背 ADR-32 对根 crate 依赖隔离与零 diff 的既有约束。
3. **保留两个版本命名空间**，发行号以仓库根 `VERSION` 为单一来源（两个打包脚本默认读取、`-Version` 显式覆盖）；crate 版本继续由各 `Cargo.toml` 管（横幅明确标 `crate`）；不改 Cargo 文件——**选择**。

**最终选择**　方案 3。根 [`VERSION`](../VERSION) 冻结当前发行号 `0.3.3`；`scripts/package_dist.ps1` 与 `scripts/package_gui_dist.ps1` 未显式传 `-Version` 时读取它并校验非空/无换行/无路径字符，缺文件或非法值即失败；`src/main.rs` 无参横幅也读同一 `VERSION`（不再写死 `0.2.0`）；GUI 打包仍在编译前注入 `LIIKESIM_RELEASE_VERSION` 并校验 exe 横幅。文档明确 `发行版` 来自 `VERSION`、`crate` 来自 `Cargo.toml`、`commit` 来自编译前 git HEAD。

**理由**　消除了两个打包脚本的发行号双写；保持 Cargo 零 diff、不迁移 Workspace、不把 crate semver 与产品发行号硬绑定；GUI 横幅已分列三个字段，开发者可直接辨识。未来若业务要求统一 crate 版本或 Workspace，按新 ADR 重定 ADR-32 与门禁基线。

**影响**　正面——发版只改 `VERSION`（及发布说明），打包脚本默认一致，`Cargo.*` 仍零 diff；代价——`VERSION` 与 README/发布说明中的版本叙述需在发版时同步，`crate` 版本仍由各 Cargo 清单独立维护（本决策不改变二者数值差异）。

**证伪面**　① 若不传 `-Version` 且缺失/空白 `VERSION`，两个脚本必须失败而不是静默回落到旧硬编码；② 显式传 `-Version 0.0.0` 必须以传入值打包/注入（覆盖生效）；③ 若未来要求 crate 版本与发行号相等或迁移 Workspace，本 ADR 与 ADR-32 须重开，不允许在脚本内再抄一份发行号字面量。

<a id="adr-37"></a>

### ADR-37：V0.4.0 跨路网实验通用化——profile 解耦、直连协议观测与指标分级（2026-12-27，T-1139）

**背景**　用户提出 V0.4.0「跨路网验证与实验通用化」六项计划。审核确认方向正确，但现有 highM 工具链写死 highM 模板/时序/出口/训练客户端；用户指标中队列、入口等待、换道、停车、VSL 内部状态并非全部跨引擎可观测；ADR-35 的「期末空网」门禁与高需求拥堵场景冲突。T-1137 已完成第二路网预注册设计，T-1138 已消费 TD-337；V0.4.0 执行需先冻结通用契约，避免边写边改口径。

**前提拆解（第一性原理）**
- **不可变事实**：highM 的 `benchmarks/vsl/plan_defaults.json`、`cross_engine.py` 与 highM 预注册已冻结，不能为其改口径；`Cargo.*` 零 diff、`src/sim*` 默认路径 G1 逐字节是硬约束；Java 原版随机源不可控，且协议不暴露 `queue_stat`/`deferred_total`/内部换道计数/VSL latch。
- **重估惯例**：不为「统一所有实验工具」重写 highM 工具链；新建 `benchmarks/experiments/` 通用包，复用 `SocketSim` 与服务器启停/端口变体的通用部分，huge高M 旧链保持只读。
- **观测原则**：能用协议共同观测的指标才进入跨引擎判定；其余按采样代理或 Rust-only 诊断分级；采样相位、连接器归属与截断按 ADR-35 的失败教训统一口径。

**最终选择**
1. **配置解耦**：新建 `NetworkProfile` + `ExperimentProfile`（见路线图 `research/v040-cross-network-experiment-roadmap-2026-12-27.md` §2），ramp_merging 从 ADR-35 预注册读取/扩展，不复制数字；highM 不迁移到新 profile。
2. **直接 socket 观测**：`benchmarks/experiments/` 以 Python 标准库 + `tools/orig_socket_traj.py::SocketSim` 直连 Rust/Java；0.1 s 采样，同一驱动与口径；不复用 highM 训练客户端；Java 首启失败重试一次、哨兵检查、端口变体与临时 CWD 按既有约束落实。
3. **指标三分级**：主判定（注入/出口/守恒、平均在网车辆、车时加权平均速度、ADR-35 主指标旅行时间）、采样代理（排队、停车、采样换道、VSL 区影响，只报告不单独裁决）、Rust-only 诊断（`deferred_total`/内部队列/`lc_start_*`/latch，不进入跨引擎差值表）。测试/报告均带类别与公式。
4. **场景与截断规则**：低/临界/高需求由固定公式与 Rust-only 开发预研按预注册规则选出并冻结；正式前由 T-1142 产出 **预注册 v2**（保留 v1 历史），每变体冻结 `max_s` 与 `end_policy`；若允许截断则用未完成车账本，不再套用 `remaining=0` 硬门。不得用正式跨引擎结果反选临界档。
5. **一条命令与验收**：`benchmarks/experiments/cli.py` 提供 `smoke|formal` 模式；formal 需显式触发、拒绝覆盖、可断点续跑，不进入 `gate --full`。阶段退出条件按路线图 §6；正式矩阵（T-1145）需用户明确授权，不改默认标定、不新增 `LS_*`、不改 `Cargo.*`，保持 highM G1 与 `gate --full` 15/15。

**影响**　正面——第二张路网及后续路网有独立配置/统一观测/可复现报告，跨引擎差异可量化且边界诚实；highM 冻结路径零风险。代价——新增 `benchmarks/experiments/` 与 6 张执行票（T-1140–T-1145），需要为 Java 运行时间做并行/续跑预算；部分指标只能降级为代理或 Rust-only。

**证伪面**　① 若某个新网络无法以 profile 表达入口/出口/控制区/时序，必须先扩 schema 再立项，不得在代码里再写死一张网；② 若指标在 Java 无对应协议读面，强制降级并报告，不得以 Rust 内部字段冒充跨引擎；③ 若高需求截断使守恒/指标定义失效，退回预注册修订而不是事后筛选结果；④ 任何默认标定改动或 `Cargo.*` diff 触发新 ADR，不包含在 V0.4.0 执行票内。

### ADR-38：`ramp_merging` 跨引擎验证预注册 v3——仅延长观测窗至 240.1 s 以解除固定 60 km/h 臂 G4 截断（2026-12-27，T-1146）

**背景**　v2 正式矩阵（T-1145，109/109 任务有效）总体 `verdict=invalid`：主需求 `d_critical`（200%，`end_policy=require_empty`）在 `fixed-60` 臂期末未清空（Rust 3 种子各剩 5 辆；Java `r7` 剩 1 辆），G4 失败；按 v2 §5/§6 invalid 优先，方向/排序分支不执行。根因：v2 临界档由 `fixed-108` 参考臂 Rust-only 预研选出（180.1 s 可清空），未覆盖 `fixed-60` 更低限速导致的更长行程与更低通行能力。v2 已冻结不可改，需另立版本才能得到可用结论。

**前提拆解（第一性原理）**
- **不可变事实**：v2 预注册/计划/报告与 `invalid` 结论保持不改写；需求档位、三臂、种子/重复、主指标、G1–G8 与判定规则是 v2 冻结合同；主指标分母为 road3 出口数，期末截断会把最慢车辆删失（Rust 全部种子截断 vs Java 仅部分，产生删失不对称）；Rust/Java 协议与 0.1 s 采样口径不变。
- **重估惯例**：修正 v2 失败不应通过事后放宽门禁（把 `d_critical` 改为 `truncate_with_open_ledger`）或看过 v2 结果后重选需求档位；应保持假设、需求与判定规则不变，只修正观测窗设计缺陷（观测窗不足以让最低限速臂排空）。
- **最小实验证据**：Rust-only 预研（T=240.1 s）显示 `d_critical×fixed-60` 三种子末次出口 tick 1886–1898，9 格默认种子最大末次出口 tick 2009（`d_high×fixed-60`），距 2401 余量 392 ticks（39.2 s）；所有 11 次 valid、账本闭合、`remaining_end=0`。

**最终选择**
1. 新增 `preregistration_v3.json`：**仅**将 timing 由 180.1 s / 1801 ticks / 6×30 s 窗延长为 240.1 s / 2401 ticks / 8×30 s 窗；各需求 `max_s/max_ticks` 同步；`zone_mean_speed_ms` 的 1.0 s 网格随观测期末延到 `11..2401 step 10`（k=1..240）。
2. 需求档位（low=125 / critical=200 / high=225）、派生哈希、三臂、Rust 3 种子 + Java 9 重复 + G7 复跑、主指标公式、G1–G8 门禁结构与判定规则全部沿用 v2；不重选需求、不调参。
3. 先产出 Rust-only 可行性预研 `dev_prestudy_v3.json`（不参与需求选择、不读正式跨引擎/Java 结果）；查看过 v2 正式结果的事实写入 v3 `timing_revision` 与 `RAMP_CROSS_ENGINE_PLAN_V3.md`，v2 报告保持 `invalid`。
4. 代码泛化：`benchmarks/experiments/metrics.py` 的 `zone_mean_speed_ms` 采样网格按 `profile.timing.observation_end_tick` 推导（标签 `11..{obs_end} step 10`），`report.py` 指标公式串同步；CLI 默认 profile 切到 v3（保留 `v2` 别名指向冻结 v2 文件）；`load_profile` 默认保持 v1 不动。
5. v3 独立重跑完整 109 任务并另出 `RAMP_CROSS_ENGINE_REPORT_V3.md`；运行前锚定 v3 哈希、运行后不改 v3。

**影响**　正面——G4 在全部臂可满足且无需截断/删失，需求与判定合同与 v2 连续可对比，v2 作为历史基线保留。代价——完整矩阵需重跑（109 任务），Java 每运行仿真时长约增 33%；`zone_mean_speed_ms` 数值因网格延长而变化（仍只描述、不参与裁决）。

**证伪面**　① 若 240.1 s 下任一格期末未清空或预研不可复现，则 v3 不成立、须回到设计阶段（再延长或改预注册定义）；② 若 v3 正式矩阵出现新的 G4/G5/G7 失败，按 v3 规则判 invalid 并保留证据，不得在本版改口径重报；③ 若 v3 判 `supported`，其边界仍只限三档固定限速与 `D_valid` 需求，不外推数值等价或 7 项轨迹验收带。

