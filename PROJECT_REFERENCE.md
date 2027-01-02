# PROJECT_REFERENCE —— liikesim-rs 项目事实与决策

> 本文件记录**项目层的稳定事实与已拍板的决策**：定位、验收标准与当前状态、标定参数、
> 已知差异、基准数据、决策记录。
>
> **不写**：代码结构、接口、开关清单、工具用法（那些在 `CODE_WIKI.md`）；
> 不写：逐轮开发过程与负结果细节（那些在 `DEV_LOG.md`）；
> 不写：待办（那些在 `TO-TICKETS.md` / `TECH_DEBT.md`）。

## 1. 项目定位

LiikeSim（`com.nj.simapp` 微观交通仿真）的 **Rust 重写**：复刻 7000 端口 socket 协议，
让 `训练程序/main.py` **零改动**接入，跑 baseline / train 闭环。交付形态 = **socket 服务 + 独立 GUI**
（`gui/`：查看器、运行控制、结果分析、路网编辑器、实验任务面板）。
**2026-12-19 起取消「不做 GUI」项目定位**（ADR-12）：GUI 主链已交付，剩余编辑/拓扑能力按需演进
（现状与缺口见 `research/gui-gap-and-roadmap-2026-12-21.md`）。

- **逆向事实源**：`<RS>`（外部逻辑根目录，映射与说明见 `wiki/reverse-map.md`；锚点见 §7）
- **目标路网**：`ramp_merge_2_zadao_highM.xml`（主链 1→2→3→4 + 匝道 5，3 车道合流）
- **核心诉求**：作为 RL 环境与"无噪声基座"——**机理**对齐比单点数值对齐更重要，
  因为训练信号来自停车/走停波这类机理特征。

## 2. 验收标准与当前状态

### 2.0 总体验收口径：**功能集完整，但不复现「教育版限制」这一限制本身**（2026-11-28 用户拍板）

> 顶层约束，与 §2.3 的「socket 68 条命令功能平价」并列；**M2–M6 路线图开工前必读**。
>
> **一句话**：该有的功能**全都要有**；只是**不把教育版的限制当作要复刻的行为**。
> 本决策**只减去限制**，**不减去任何功能**。

原版 jar 的版本等级由 `com.nj.simapp.consts.SoftwareVersion` 定义，且 `SimCheckUtils.edition`
**硬编码为 `EDUCATION_EDITION`**。它带来两类东西，**处置原则相反**：

| 类别 | 内容 | 本实现处置 |
|---|---|---|
| **限制机制**（不该复刻） | 规模/时长上限、以及「因版本降级而**禁用**的开关」 | **不复现**：不加限制，不因版本而降级能力 |
| **功能本身**（照旧复刻） | 全部仿真能力与 socket 协议面 | **完整实现**：按研究版/企业版能力为准，一项不少 |

#### 2.0.1 不复现的限制机制（类 A）

`SimCheckUtils.check` + `checkRoadLength` 是 GUI 启动仿真前的弹窗校验：

| 版本 | `versionId` | 节点数 | 路网总长 | 仿真时长 |
|---|---|---|---|---|
| COMMUNITY 社区版 | 1 | 3 | 3,000 m | 1,800 s |
| BASE 基础学习版 | 2 | 10 | 10,000 m | 3,600 s |
| **EDUCATION 教育版（原版当前）** | 3 | **25** | **20,000 m** | **14,400 s** |
| RESEARCH 研究版 / BUSSINESS 企业版 | 4 / 5 | 无限制 | 无限制 | 无限制 |

⇒ 本实现**不加**节点数上限、**不加**路网总长上限、**不做** `simTime` 截断
（原版教育版会把 `carInput.endTime > 14,400` 判为非法并拒绝启动仿真）。

> **现状**：本路网 2 节点 / 1,127.48 m、验收基线 3,700 s，三项**均未触发**教育版限制
> ⇒ 该差异在当前路网上不可观测，属**能力口径**而非实测差异。

#### 2.0.2 功能一律做全（类 B）——**这是本节的重点，别把「不复现限制」误解成「砍功能」**

教育版有 4 处 `versionId < RESEARCH_EDITION` 的**能力降级**。这些降级**不属于要复刻的行为**，
所以本实现一律按**研究版/企业版的完整能力**实现，一项不少：

| 源码位置 | 教育版被**降级**成 | 研究版**完整**能力 | 本实现 |
|---|---|---|---|
| `VehiclePropertyService:575`、`CarInputService:482` | 强制 3 种基础车型（小/中/大按 ratio） | 读**自定义** `vehiclePropertyList` | **完整支持自定义车型**（多属性维度，按 XML 实际内容） |
| `NodeEditController:249` | 连接器表**无**「左转区 / 左转区长」列 | 有 `leftTrunArea` / `leftTrunLength` | **完整支持**这两个路网字段及其转向行为 |
| `RootController:403` | 无「路网文件加密/解密」菜单 | 有该菜单 | 加密/解密的**文件格式**与 **GUI 加密/解密对话框**均已实现（`network.rs` 解包 base64 包装 XML + `gui/src/netfile.rs` 复刻原版对话框语义）；这不是「因限制砍功能」 |
| `CarInputService:534` | 保存 XML **不写**车辆属性 | 写 | GUI 路网编辑器已实现保存/另存为（`NetworkEditModel` 校验写回）；车辆输入 `<carInput>` 十属性可编辑，嵌套 `<vehicleProperties>` 原样保留并随 XML 写回（不编辑/不重建）；独立车型模板与「保存/重置车型参数配置」不实现（产品裁决，见 `research/gui-gap-and-roadmap-2026-12-21.md` §八） |

第 3、4 行均不是「因为教育版没有所以不做」；ADR-12 起 GUI/编辑器已不是排除项，主链已交付，剩余能力按需演进。

**功能范围不因本节收缩**：socket 协议面仍是 §2.3 的 68 条命令全集；
M2–M6 路线图（31 条）按原计划推进，**不得**以「教育版没有」为由跳过任何一条。

#### 2.0.3 边界说明

本节与「不复刻原版缺陷」的既有决定同向——`PROJECT_REFERENCE.md` §4 #17
（`setMultipleVehiclesTargetLane` 原版恒崩但本实现按意图实现）、#18（原版换道 NPE 整场景重置不复刻）
都是「明知原版如此，仍不照抄」。本节把这个原则从**个别决定**上升为**总体验收口径**，
但**只针对限制与缺陷**，不针对真实行为。

**不适用范围**：本节**不**放宽对「原版真实行为」的复刻义务——§4 登记的已知差异里，
凡属**实现细节**（浮点文本格式、`maxSpeed` 共享粒度、统计口径等）而非**版本限制**的，
仍按原判处置。本批已修的三条（TD-16 注入车加速延迟 / TD-20 路径命令校验顺序 /
TD-22 moved 车写入 / TD-30 浮点钳制）都是**真实行为差异**，与版本限制无关，不因本节回退。

**2026-12-05 增补（M6 收尾）——NMV 能力依赖 GUI 输入表，当前架构无该通道**：非机动车 5 条命令的
**真能力**在原版纯 socket 会话下恒不可用，原因是 runtime 绑定点是 GUI 的「非机动车输入表」
（`SimulationScene.java:75-79` 的 `RootLayout.allNMVInputs`，初值空表、只由
`NonMotorizedVehService:361` / `RouteEventsUtils:244` 两个 GUI 路径填充）⇒ 原版纯 socket 会话下
runtime 恒未绑定 ⇒ 5 条命令一律 `请求失败：非机动车运行管理器尚未绑定`。
按本节口径，处置始终是**功能一律做全**：5 条命令全部认领、参数校验顺序逐条复刻、
协议面仍 68 条一条不少（`68 = 11 legacy + 57 实体/结果族`，批次 128 / T-128H 起由 10 个族模块各自的 `COMMANDS` 命令表派生登记、`protocol.rs::Family` 逐族查表定位）。
**2026-12-19 起 GUI 不再作为项目排除项**；**2026-12-21 批次 161（TD-232）落地完整复刻**：
路网含 `<nonMotorizedVehInput>` 时 `Simulator` 绑定 `NmvRuntime` 并随步推进（多类型/跨路段路径/
跟驰避让墙力），socket `nmv_api` 5 条走原版成功路径；空输入表仍回未绑定串。实现取舍与出处见 §4 #38。

### 2.1 八项验收（目标带来自原版实测）

> **带的「口径」列（2026-12-14 批次 68 / TD-142）**：带必须与测量口径绑定。`geo` = 按坐标几何分类、
> `col` = 信轨迹 CSV 的 `edge/lane` 列。**带的机械自洽由 `python tools/band_selfcheck.py`（`gate --full` 的
> `bands` 段）守护**：原版轨迹在官方口径下必须每项进带，红即说明「带与口径不自洽」（TD-142 就是这么暴露的）。

| 指标 | 目标带 | 口径 | 含义 |
|---|---|---|---|
| `rsu_mean_halting` | 0.10–0.13 | **geo** | RSU 圈内**每步平均停车车辆数**（`circle_halt / 步数`，短停同样计入；不是「停车事件占比」） |
| `stop_events` | 350–500 | col（口径无关） | 停车事件数 |
| `ramp_speed_ms` | ≥ 9.0 | **geo** | 匝道区平均速度 |
| `merge_speed_ms` | **10.7–11.7** | **geo** | 合流区平均速度（**旧带 11.2–12.2 是列口径值**；原版几何口径 11.183 ⇒ 按同一规则重锚到 11.2 ± 0.5） |
| `mean_vehicle_count` | 48.7 ± 3 | col（口径无关） | 平均在网车辆数 |
| `lane_changes` | 2178 ± 3% | col | 换道次数（几何分类会改写 lane 归属 ⇒ 必须用列口径） |
| 注入率 edge1 | ≥ 0.619 辆/s | col（口径无关） | 主线注入率（300–3600 s 窗口） |
| 端到端 `mean_reward` | [−2.5, −1.5] | e2e | 训练程序一回合平均奖励 |

### 2.2 当前状态：**轨迹 6/7；八项 6/8**（2026-12-14 批次 88 翻默认）

> 验收带见 §2.1、基线见 §2.3；历史实测、否证与逐批归因（批次 79/75/76/30/31/32/28、TD-119 等及原 §2.2.1 取证）已迁 `devlog/2026-12-project-reference-history.md`。

| 指标 | 目标带 | 口径 | 原版 | **当前默认（批次 88）** |
|---|---|---|---:|---:|
| `rsu_mean_halting` | 0.10–0.13 | geo | **0.110 ✓** | **0.107 ✓** |
| `stop_events` | 350–500 | col | 493 ✓ | **392 ✓** |
| `ramp_speed_ms` | ≥9 | geo | 9.655 ✓ | **9.793 ✓** |
| `merge_speed_ms` | 10.7–11.7 | geo | 11.183 ✓ | **11.356 ✓** |
| `mean_vehicle_count` | 45.7–51.7 | col | 48.653 ✓ | **44.603 ✗** |
| `lane_changes` | 2112.7–2243.3 | col | 2178 ✓ | **2145 ✓（余量 32）** |
| `inject_edge1` | ≥0.619 | col | 0.726 ✓ | **0.645 ✓** |
| **轨迹合计** | | | **7/7** | **6/7** |

> 口径与带自洽由 `tools/band_selfcheck.py`（`gate --full` 的 `bands` 段）守护；两套计数（轨迹与 e2e）不可混用（`wiki/data-formats.md` §8.7）。
>
> **唯一 ✗ 是 `mean_vehicle_count`**（当前 44.603，带 45.7–51.7）：上游速度/管线深度造成的结构性容量差（取证与排除项见 `devlog/2026-12-project-reference-history.md`）。**ADR-11 用户拍板（2026-12-14）：维持 6/8 为终态**——`veh` 与 e2e 两项标为「ADR 级待决（已拍板维持）」，不再开票追；不重锚带、不换标定哲学（全文见 [ADR-11](reference/adr-1-12.md#adr-11)）。
>
> **✓ 项的余量都极薄**——具体余量以上表为准，任何机理改动都必须重跑全套 7 项轨迹验收，不能只看单项。

**第 8 项 e2e（端到端 `mean_reward`）当前实测 = −6.0457**（首次默认实测 2026-12-16，HEAD `5217a22`，默认种子 `-Mode baseline` 一回合；三次独立进程同值，5 个 `LS_SEED` 面板均值 −5.9338 / 样本 sd 0.4660；证据 `D:\Desktop\ai-course\rs_rl_precheck\REPORT.md`；批次 271 T-1108 复测 2026-12-27，固定 release 二进制 HEAD `c2f36cd`、seed 42 一回合，同值 −6.0457，见 `DEV_LOG.md` 批次 271 第三批）：带 [−2.5, −1.5] ⇒ **✗**；配套 `stop_event_count_sum` **387**、`congestion_penalty_sum` **288.69**、`ramp_speed_ms` 9.533 / `merge_speed_ms` 10.747。⇒ **八项口径 = 6/8**。

### 2.3 验收基线（逐字节可复现）

默认构建是**确定性**的（sd = 0）。基线轨迹（**批次 88 重冻结，2026-12-14**）：
`traj_diag runs/highM_decoded.xml 3700 <csv>` ⇒ SHA256
`447232A8E869E9EF03A76674C119223303E93D9254E70B9DE29FD424AB920EAB`、**89,437,420 B**
（3700 s、无 VSL；两次独立跑逐字节同值，证据文件为 `runs/b88_default_r1.csv` 与
`runs/b88_default_r2.csv`）。

**重冻结的必要性与等价的机械证据**：批次 88 把默认路径的启动保持期从「速度冻结」改成**源码语义**——
照跑速度链、终值取 `min(链, 当前速度)`（源码 `PedestrianYieldAdvisorImpl.java:44-50` 返回当前速度作 cap，
`VehicleFollower.java:83-84` 的 `if (cap < nextSpeed)` ⇒ 只禁加速、允许减速）。
等价性：**`LS_SPAWN_HOLD_FREEZE=1`** 的产物（`runs/b88_freeze.csv`）与批次 79 的旧 G1
`3636575E…630CFC9C` / 89,688,985 B **逐字节相同** ⇒ 证明改动面恰好就是「保持期语义」，没有夹带
其它行为变化。

旧基线 `3636575E…630CFC9C` / 89,688,985 B（批次 79）降为**历史坐标**，仍保留于
`runs/b79_default_r1.csv` / `_r2.csv`（**勿删**）；其回退装置 `LS_NO_LC_RESET_HOP=1` 的产物是
`18B5C1DA…B698` / 91,195,250 B（批次 75，`runs/b79_off.csv`、`runs/b75_new_g1_r1.csv` / `_r2.csv`，**勿删**）；
更早的 `AD3EBCD6…BBA419F` / 92,067,813 B（批次 37）保留于
`runs/b37_stopped_hold.csv` 与 `runs/b37_stopped_hold_r2.csv`（**勿删**）；
`5B3D9D77…D0EDA29ED` / 88,604,308 B（批次 28 前）物证为 `runs/td78_r1.csv`。
其余历史基线坐标（登记）：`829CED40…3E477AB` / 88,165,215 B（TD-118）、`4BF71A08…F557AA` / 88,337,791 B（TD-38）、`FE8A93B2…DD58E19` / 88,189,982 B（TD-38 前）；详见 `devlog/2026-12-project-reference-history.md`。
任何改动后应重跑并与当前基线对比；若 default 路径本不该变，则必须**逐字节相同**。

> **保留装置说明（批次 88 后）**：`LS_SPAWN_HOLD_STEPS=0` 仍可显式关掉整个保持期，其产物等于
> TD-119 的旧值 `DE7EDADA…34AD9A79` / 88,407,979 B（`runs/td119_r1.csv`）；它与
> `LS_SPAWN_HOLD_FREEZE=1` 是两件事——前者关掉保持期，后者只把「只禁加速」退回「冻结」。
> 历史重冻结记录（TD-78/TD-119/TD-118/TD-38/M3/M4）已迁 `devlog/2026-12-project-reference-history.md`；上列旧值/回退装置坐标保留作机械登记。

#### 2.3.1 换道诊断计数器基线（`lc_*`，T-001c 重记）

> 历史 `lc_*` 基线自 T-001c 起**作废**（用户拍板 Q0/Q1）：T-001a 的拆分把「候选不安全」
> 错记在 `lc_no_target` 下，T-001c 把它挪回执行闸门的归属。**轨迹未变**——本表只是记账口径，
> 不是性能改善的度量。实测数字与归因过程见 `DEV_LOG.md` 的 T-001a / T-001c 两节。

默认构建实测（`traj_diag` 3700 s，无任何 `LS_*`）：

| 计数器 | 基线值 | 口径 |
|---|---|---|
| `lc_no_target` | **59,344** | 愿意换道但目标选择返回「无目标」（T-001c 后只剩「方向不可用」一类） |
| `lc_left_unsafe` | **80,753** | 选定向左目标但被**执行闸门**安全判定拒绝（含强制分支） |
| `lc_right_unsafe` | 4,262 | 选定向右目标但被**执行闸门**安全判定拒绝 |
| `lc_start_left` | 1,493 | 实际发起换道（左向） |
| `lc_start_right` | 488 | 实际发起换道（右向） |
| `lc_try_mand` | 68,335 | 强制分支进入目标选择 |
| `lc_try_gain` | 78,997 | 增益分支进入目标选择 |
| `lc_nt_mand` | **0** | 强制分支返回「无目标」（= 两侧方向都不可用） |
| `lc_nt_gain` | 59,344 | 增益分支返回「无目标」 |
| `lc_nt_both_blocked` | 238 | 增益分支「两侧方向都不可用」 |
| `lc_nt_dir_not_allowed` | 59,106 | 增益分支「意愿侧方向不可用」 |

恒等式（收尾校验口径）：`lc_nt_mand + lc_nt_gain == lc_no_target`；
`lc_nt_both_blocked + lc_nt_dir_not_allowed == lc_nt_gain`。

> **`lc_nt_mand_unsafe` 已于 td-burndown 批次（2026-11-28）删除**：该字段自 T-001c 起
> 无写入点、按构造恒 0、不可证伪。要观察安全拒绝请用 `lc_left_unsafe` / `lc_right_unsafe`
> （T-001c 起含强制分支）。

> 另 5 个计数器（`lc_line_bound_hit` / `lc_esc_will` / `lc_esc_start` / `lc_esc_unsafe` /
> `lc_esc_prob_drop`）绑定**默认关闭**的开关，默认构建恒为 0（上表未列）；口径见 `wiki/debugging.md` §10.1。
> 其中 `lc_esc_prob_drop` 补全空转比的分母：逃逸尝试通过安全闸门后被概率闸门丢弃的次数，
> 使 `lc_esc_unsafe + lc_esc_prob_drop` 覆盖「过了安全闸门却没发起」的全部原因。

## 3. 标定参数（偏离源码，都是"标定项"不是"源码事实"）

### 3.1 `min_gap_extra = 3.5 m`（`LS_MIN_GAP_EXTRA`，2026-12-14 批次 75 由 5.0 重标定）

按源码名义值（`minGap=2.5`）跑出来，本实现落进「拥堵分支」（在网 70 辆、区内 6 m/s），
原版是 42 辆 / 14 m/s。逐车轨迹对拍显示原版实际平衡间距约 `2*v + 5` m，
且同等流量下原版保持稳定、不出现走走停停。⇒ 需要给安全间距加标定余量。**换路网必须重新对拍。**

> **两次标定余量变化的原因不同，不能混谈**：5.0（旧码基）补偿的是当时默认开着的 `adjustSpeed` 自造偏差；3.5（批次 75）补偿的是网络自身的车道缩减容量差。详细扫描表（表 A/表 B）、选 3.5 的判据与分批否证已迁 `devlog/2026-12-project-reference-history.md`。
>
> **`mge` 不是单调旋钮**：间距一改，Poisson 序列与拥堵支就换工作点，指标分段不连续；3.5 是可行域中余量最宽的点，不是唯一可行点。**换路网必须重新对拍。**

### 3.2 `entry_gap_extra = 2.0 m`（`LS_ENTRY_GAP`，第 5 轮引入）

入口区（车心距路段起点 < 15 m = 原版 `isAvailableDepartureForVehicle` 门槛）单独用更小的余量。
**两个余量都是标定项，都不是源码事实。** 当前 `entry_gap_extra = 2.0 m`；在默认 `min_gap_extra = 3.5 m` 下，把 `LS_ENTRY_GAP` 从 2.0 调到 2.5 的实测为 `merge` 11.356 → 11.432（均在带 10.7–11.7 内）、`lane_changes` 2145 → 2114（余量 32 → 1.3，仍在带内）、`stop_events` 392 → 426（仍在带内）——**当前并未翻带，但 `lane_changes` 余量已很薄**（复核报告 §3.1 / `DEV_LOG.md` 批次 271）。旧记录「11.27 ✓ 翻到 11.19 ✗」来自 `min_gap_extra = 5.0` 的历史码基，不能当作当前默认的刀锋判据；历史扫描表与 dwell 归因仍见 `devlog/2026-12-project-reference-history.md`。

### 3.3 `ZIP_APPROACH_ZONE = 30 m`（`LS_ZIP_APPROACH`）

源码 zipper 作用区以**合流点（连接器末端）**为原点量 30 m；本路网 3→4 连接器约 30.1 m，
源码口径下**进口车道的车根本进不了合流队列**（只有已驶入连接器的车参与排序）。
本实现额外把「进口车道最后 30 m」也纳入，作为明确的标定补偿（已在代码注释里写明偏离）。
`LS_ZIP_APPROACH=0` 切到源码字面（会导致停车 277→112、奖励 −1.93→−0.92，更顺畅）。

## 4. 已知差异（与原版不一致的地方）

> **2026-12-10 分卷时 54 条**：**完整条目**在 `reference/known-differences.md`（正文逐字保留、编号 #1–#54 不变）；
> **批次 76 追加 #55**（换道横向完成阈值，条目同样在明细文件），此后追加 #56–#65（批次 83 / 84 / 86 / 89；完整条目见明细文件，#1–#20 全文另分卷在 `reference/known-differences-1-20.md`）。**当前本表覆盖 #1–#65**，只保留「编号 + 标题」作锚点——`PROJECT_REFERENCE.md` §4 #N 的引用以本表编号为准，
> 需要细节时按编号到明细文件检索（或看本行标题定位）。

| # | 标题（明细见 `reference/known-differences.md`） |
|---|---|
| 1 | 停车机理不同：原版「合流点短停 1 s」，本实现「提前 20–80 m 短停 ~0.5 s」（明细含批次 30 成对救济判负） |
| 2 | 在网车辆数偏低 9%（44.00 vs 48.65）、RSU 停车样本偏低 3.5 倍（0.037 vs 0.129） |
| 3 | 主线上游注入率低 14% |
| 4 | `adjustSpeed` 那套「强制换道礼让减速」是本实现自己加的（原版**零调用点**死代码）——**批次 75 起默认关闭** |
| 5 | 换道执行期「目标车道后车让行」默认关闭 |
| 6 | 换道增益累积器不重置 + 换道概率用近似式 |
| 7 | [BSM 收包差异与无线通信研究](research/wireless-gap-2026-12-24.md)（历史计数偏高 4 倍） |
| 8 | ~~无信号控制~~ → 已实现相位构型 / 时钟 / 门控；本路网全绿 ⇒ 门控恒惰性。[双路口实测](benchmarks/model_validation/SIGNAL_CORRIDOR_REPORT.md)中，下游 XML `offset=10` 的初始相位和换相时刻与 Java 一致，边界规则见[信号配时说明](reference/known-differences-1-20.md) |
| 9 | `getSingleEdgeInfo.timeExitVehicleTravelTimeList` 已实现（M3 收尾订正） |
| 10 | 结果确定性 |
| 11 | `maxSpeed` 的共享粒度按 `type_id`（原版按「车型实例」） |
| 12 | `addVehicleXY` 对同 id 报冲突（原版静默覆盖并返回成功） |
| 13 | `moveSingleVehicle` 之后 `xCoordinate/yCoordinate` 走几何反算（原版保留旧坐标） |
| 14 | ~~注入车的「加速启动延迟」未对齐~~（T-717 已对齐；冻结车的速度写入见下方「已对齐」段 #TD-22） |
| 15 | ~~`java_double` 与 Java `Double.toString` 在 \|x\| ≥ 1e7 分叉~~（T-1009 / TD-288 已修） |
| 16 | 连接器相位车「自带 x/y 回填」被拒 |
| 17 | `setMultipleVehiclesTargetLane` 按意图实现（原版恒崩） |
| 18 | 原版换道 NPE 导致的「整场景重置」不复刻 |
| 19 | 目标车道钩子的换道概率用确定性口径（原版是 ≥0.5 的随机闸） |
| 20 | 默认路径不做 `pos ∈ [0, length]` 位置边界判定（源码有该判定） |
| 21 | `setPhaseDuration` 的相位环断裂不照抄挂死 |
| 22 | 缺必填键不断连接 |
| 23 | 相位配置非法时的降级策略（不 panic） |
| 24 | `laneLength` 与 `Road.length` 同源同值 |
| 25 | `setLaneSpeedLimit` / `setLaneVehicleTypeRestriction` 的两处刻意拒绝（M3 T-305 裁决） |
| 26 | 跨 `start` 的采集点表累积不复刻 |
| 27 | 采集点 id 列表与 JSON 的键序不锁 |
| 28 | 采集点采样不按「几何段切分」 |
| 29 | `vehicleAverageSpeed` 的具体数值不与原版逐位相同 |
| 30 | 采样边界支：驶出支与落地支各自单列采样 |
| 31 | `addObstacle` 缺必填键/坏值不断连接，返回 `请求失败：<键名>不是数字类型` |
| 32 | `addObstacle` 的 `type` 非字符串/缺失自定为 `请求失败：type不是字符串类型` |
| 33 | `obstaclePoints` / `obstacleCenterPoint` 的科学计数文本与 Gson 分叉 |
| 34 | `isVehicleObstructed`（车辆受阻）恒 `false` 是 |
| 35 | 车辆对行人「不让行」 |
| 36 | 行人 `peopleId` 只收 JSON 字符串，且在解析层早失败（D3 型自定契约） |
| 37 | 跨 `start` / `simulationRestart` 不保留行人（本实现两条复位都清） |
| 38 | 非机动车 5 条：空输入表仍报 `请求失败：非机动车运行管理器尚未绑定`；有 NMV 输入时走本地完整复刻运行时（确定性种子/仿真毫秒/横向限值等取舍见 `reference/known-differences.md` #38） |
| 39 | `getSinglePeopleInfo` 的 JSON 键序是确定升序，大数文本形态可能与原版分叉 |
| 40 | `-simQueue.csv` 是纯文本 CSV，原版是 XLS（HSSF/BIFF8 二进制） |
| 41 | GUI 结果面板统计已补齐（批次 157 / T-913 / TD-230：9 张全局图 + 3 张周期图 + `-simdelay.csv`/`-simStopTimes.csv` 面板导出；socket 仍只写两文件；残留步后观测口径差） |
| 42 | 不复刻 endTime 自动落盘 |
| 43 | 不复刻 `clear()` 不清轨迹表的内存泄漏 |
| 44 | 结果文件不清理、不设配额、不覆盖 |
| 45 | 早退闸门不复刻 |
| 46 | 队列行序确定化为 `(时刻, 路段, 车道)` 升序 |
| 47 | ~~`java_double_text` 的指数形态与 Java 不同~~（T-1009 / TD-288 已修；极端尾数残留见详情） |
| 48 | 已驶离车辆不产「冻结行」 |
| 49 | 重复 `dcNo`：本实现「一次采样让该点 `num += 2`」，原版是「两个独立实体各 `num += 1`」 |
| 50 | 坏采集点属性：本实现逐个字段静默回落默认值，原版让整张路网加载失败 |
| 51 | `setLaneVehicleTypeRestriction` 的元素是「零转换」而不是 `intValue()` —— 契约差异，不朝 Java 改（D02 / TD-104） |
| 52 | `setMultipleVehiclesTargetLane` 的元素是「恒 CCE」而不是可用的转换 —— 有意偏离，不朝 Java 改（D02 / TD-104） |
| 53 | `--dt` 上界 `dt < 1.0 − WHOLE_SECOND_EPS` 是本实现新增的输入校验（`0 < dt` 且低于上界的任意步长均受支持并正确累计；TD-282 修非整除步长漂移）—— 输入定义域收紧，不改任何默认路径行为（D04 / TD-103；理由层经 D04 与期末审核两次订正） |
| 54 | `Connector.length` = 三分支端点几何口径（TD-118 + TD-119，2026-12-10 已对齐原版） |
| 55 | 换道横向完成阈值用路幅宽（源码用单车道宽 3.5；`LS_LC_LANE_WIDTH=1` 可切，实测翻默认更差 ⇒ 故意保留） |
| 56 | 自然投放车 id 语义：默认 `{路段}_{全局投放序号}_1`，原版 `{路段}_{计划秒}_{桶内序号}`（`LS_DEMAND_STACK=1` 可切到原版对象栈语义；实测零验收收益 ⇒ 默认关） |
| 57 | 需求强度 λ 精度：默认 f64 精确值，原版 `divideTwoDecimal` 取 2 位小数（`LS_DEMAND_LAMBDA_2DP=1` 可切；实测 6/7 但换薄 LC 余量 22→7 ⇒ 默认关） |
| 58 | 全部车道不可行驶时：原版抛异常终止仿真、本实现顺延（协议场景可达，默认路网不可达；有意更安全） |
| 59 | VSL 控制区横向覆盖：原版「edge3 整幅 + 3.5 m×100 m 上游带」，本实现上游三车道全宽（`traj_diag` 不调 VSL ⇒ 轨迹零影响，只登记） |
| 60 | 缺原版 `rand ∈ [0.99,1.01]` 速度乘子（~5% 车步、±1%；引入破 sd=0 ⇒ 有意取舍） |
| 61 | 合流队列收录「已落地下游 0–30 m 车」（比源码宽；批次 34 判负，仅补记账；`LS_ZIP_ZONE` 的「源码字面」只对上游成立） |
| 62 | 换道安全闸门前车侧减速能力取前车 `maxDecel`（源码取本车；单车型零绑定，latent） |
| 63 | 投放初速未按车道限速封顶（源码 `desSpeed=30`；频率极低、方向不可测 ⇒ 登记不实现） |
| 64 | 需求/投放/入口层 6 处 latent 差异（连接器相位占位、多 `carInput` 覆盖、车长硬编码 5.0、`duration.max(1.0)`、投放抽样与 LC 共流 RNG、应急车道 XML 不落盘）——本路网绑定 0；**第 6 子项（应急车道）**：`emergency` 属性只存在于 GUI 内存模型、从不落盘（`XMLUtils` 读写零命中、`TollStationService` 不写）；**GUI 路网编辑器已实现该内存通道**（勾选时写 `inputLeftLine/inputRightLine` 并即时驱动仿真核；XML 重载读回 false 与原版同构）；仿真核「当前车道关/应急」闸门已在批次 87 / TD-150 落地；前 3 项已有默认关开关并按批次 107 合成网 A/B 复核保持默认关（详见 `reference/known-differences.md` #64） |
| 65 | 通信/统计层 2 处口径差（VSL 目标变化不向在区车重施=亚秒迟滞；BSM `speedMs`=纵向链速≠位移差分）——对 7 项轨迹零影响 |

## 5. 基准数据

### 5.1 原版奖励分布（**后续一切端到端对照以本表为准**）

同一 jar、同一路网（`highM`）、同一命令，5 次独立运行（3 次并行跑不同端口 + 2 次历史 golden）：

| run | mean_reward | vsl_speed | merge_speed | ramp_speed | vsl 车数 | merge 车数 | stop_events | 拥堵惩罚 | 停车惩罚 | 墙钟 |
|---|---|---|---|---|---|---|---|---|---|---|
| golden #1 | **-1.427** | 13.66 | 14.16 | 21.68 | 6.92 | 7.23 | 166 | 138.9 | 249.0 | 2451 s |
| golden #2 | **-2.151** | 13.22 | 13.81 | 22.50 | 7.50 | 7.65 | 206 | 150.1 | 309.0 | 2962 s |
| 新 p7003 | **-3.727** | 12.67 | 12.38 | 14.45 | 7.62 | 8.44 | 290 | 192.1 | 435.0 | 2980 s |
| 新 p7002 | **-4.156** | 12.85 | 12.49 | 17.34 | 7.64 | 8.45 | 321 | 195.9 | 481.5 | 2808 s |
| 新 p7001 | **-4.608** | 12.61 | 11.89 | 13.01 | 7.61 | 8.74 | 337 | 218.9 | 505.5 | 3108 s |
| **分布** | **-3.21 ± 1.22** | 13.00 ± 0.39 | 12.95 ± 0.88 | 17.80 ± 3.78 | 7.46 ± 0.28 | 8.10 ± 0.57 | 264 ± 67 | 179 ± 30 | 396 ± 106 | 2862 ± 226 |

**结论 1：原版落在两个分支上。** 好分支 −1.4 / −2.2（2/5），拥堵分支 −3.7 / −4.2 / −4.6（3/5）。
系统处在合流能力临界点，扰动会把整回合推到拥堵分支。**因此单次运行不能当靶子。**

**结论 3：本实现是确定性的**（4 次并行同参数运行，所有指标逐位相同，sd = 0）。
原版 sd 1.22 来自 Java 侧 `new Random()` 未定种。

**结论 2 对本实现的旧对照（第 4 轮 −1.93）及本实现 e2e 对照原始记录（−6.0457 / 旧值 −6.0837）已迁 `devlog/2026-12-project-reference-history.md`；当前状态见 §2.2。**

> §5.2–§5.4（历史观测点、M1 前后分布测量、逐车轨迹对拍、早期单点对照与 102.7 h 撤下注记）已迁 `devlog/2026-12-project-reference-history.md`；当前基准见 §5.1、§5.6 与 §5.7。

### 5.5 运行时基准（本机）

| 任务 | 耗时 |
|---|---|
| `cargo build --release` | ~11 s（增量） |
| `cargo test --release` | < 1 s |
| `traj_diag` 3700 s（轨迹导出） | 约 2–5 s（2026-12-17/18 实测，输出 CSV ~84 MB；旧稿 ~53 s 已过时） |
| 端到端 baseline 单回合（`--max_episode 1`，3600 s 仿真） | 受控配对见 §5.6：Rust 中位 **42.5 s**（37.6–50.3 s）；原版中位 **2231.9 s**（2221.8–2274.4 s）；更早 HEAD 的 64–85 s 为历史值 |

### 5.6 受控配对基准（2026-12-18，3 对交替，标准 3600 s 单回合）

- **设计**：同一台机器、同一路网、同一未改 `训练程序/main.py`、同参数（`max_sim_time=3600 / preheat=180 / ctr_period=30 / max_episode=1 / seed=42`）、端口 7000，每次运行全新服务进程；交替顺序 `orig_1, rust_1, orig_2, rust_2, orig_3, rust_3`。原版 jar SHA256 `5dbf6b7a…305d5d`、JRE `1.8.0_421`；Rust 二进制为 HEAD `2c9ecba`（SHA256 `4fdb11de…`）。6 次运行全部 `status=complete`、36000/36000 步 ok。
- **墙钟（`episodes.csv.wall_seconds`）**：原版 2231.889 / 2274.415 / 2221.808 s（中位 **2231.889**，样本 sd 27.9）；Rust 42.479 / 37.563 / 50.344 s（中位 **42.479**，sd 6.45）。逐对比值 52.54× / 60.55× / 44.13×（中位 **52.54×**，均值比 51.60×，观测范围 44.13–60.55×）。
- **步级（`simulation_steps.csv`）**：步耗时合计 原版 2204.1/2245.3/2189.7 s vs Rust 8.15/7.30/10.36 s（**211–308×**）；Rust 回合墙钟约 80% 为 Python/窗口间开销（30–40 s），端到端比值被客户端压住。
- **原版 GC（Java 8，`-XX:+PrintGCDetails -XX:+PrintGCDateStamps -Xloggc:…`，默认 ParallelGC）**：三次 GC 总暂停 14.533/14.341/7.689 s，占墙钟 0.651%/0.631%/0.346%，合计 **0.543%**；单次最大 443–463 ms，p95 3.3–4.3 ms；扣掉全部 GC 后比值仍 43.98–60.17×。**GC 停顿非 44–61× 差距的来源**（“JavaFX 占大头”仍未测）。
- **确定性**：Rust 三次 episode 行（去 `wall_seconds`）逐位相同（`mean_reward=-6.0457`、`stop=387`）；原版三次不同（−2.0085/−4.0444/−4.0987）。
- **边界**：n=3、单机单配置、未 CPU 隔离；原版动力学非确定（`new Random()`）；基准二进制为 `2c9ecba`，非结束时 HEAD `425eb6b`。旧“原版 100 回合链 102.7 h”无实测出处，按本次单回合均值外推约 62.3 h，已撤下。
- **完整报告与数据**：`benchmarks/2026-12-17-paired/REPORT.md`（同目录含 `harness.py`、`analyze.py`、`summary.json`、`manifest.json`、gate 日志）；原始 32.5 MB CSV/日志留本机 runs/paired_bench_20261217/（未入库）。同轮 `gate.py --full` 在结束时 HEAD `425eb6b` 为 **12/12 PASS**（日志 `benchmarks/2026-12-17-paired/gate_full_425eb6b.log`）。

### 5.7 预注册 VSL 正式矩阵（2026-12-27）

按 [ADR-34](reference/adr-25-39.md#adr-34) 与冻结预注册，在 highM 独立验证/测试场景上完成正式非训练矩阵（批次 273）。验证胜者为固定 108 km/h；反馈策略（14/17 m/s 滞回）的离线判定为 `no_engineering_benefit`（六场出口损失均超过 2% 护栏，反馈成本亦均高于恒 108）。逐场实测、统计与独立复核见 [FORMAL_RESULTS.md](benchmarks/vsl/FORMAL_RESULTS.md)，执行记录归 `DEV_LOG.md` 批次 273。结论仅约束本反馈规则、控制权限与测试场景，不训练、不恢复训练、不据此调参。

### 5.8 策略可辨识性小矩阵（2026-12-28）

[highM 两个突增场景](benchmarks/vsl/strategy_identification_v1_1/REPORT.md)中，14/17 m/s 反馈的平均奖励和出口数均低于固定 108。v1.1 是同样本成本复核。

[双路网小矩阵 v2](benchmarks/vsl/strategy_pilot/REPORT.md) 用新种子和合流段实际均速检验同一反馈规则。highM 三档均无候选收益。ramp_merging 低档未激活，临界和高档证据不足。[日志诊断](benchmarks/vsl/strategy_pilot/REPORT.md#反馈失效诊断)显示 highM 高需求下，恒 108 的观测也足以让原规则长期输出最低档。

[四臂对照 v3](benchmarks/vsl/strategy_pilot/floor90/REPORT.md) 中，最低限速抬至 90 km/h 后，highM 三档相对原反馈均减损，成本仍高于恒 108。ramp_merging 未触发限幅。

[highM 开环对照 v4](benchmarks/vsl/strategy_pilot/prepeak/REPORT.md) 中，短时限速后恢复 108 有局部节省，三种时机均未达到预注册的候选收益条件。[全网状态](benchmarks/vsl/strategy_pilot/prepeak/REPORT.md#干预前能否识别收益)与[合流段局部状态](benchmarks/vsl/strategy_pilot/prepeak/REPORT.md#合流段局部状态)均未稳定区分同档收益与损失。

### 5.9 highM 动态限速响应跨引擎对照（2026-12-28）

[highM 动态限速响应小矩阵 v1](benchmarks/vsl/dynamic_response/REPORT.md)在相同 108→60→108→90→108 序列（600 s，Java 3 次独立重复、Rust 3 个交互种子）上比较两侧响应；协议层与 60 km/h 降档/恢复两侧同向，90 km/h 段方向相反，预注册判定为 `conflict`。

[v2 复核](benchmarks/vsl/dynamic_response/v2/REPORT.md)将 Java 独立重复增至 9（并从隔离隐藏桌面启动避免前台窗口；其余门禁、观测与判据不变），24 格全部通过，两侧均满足降档、恢复与 D60 < D90 < 0 排序条件，判定为 `supported`。结论只表示该序列的方向/排序/恢复一致，不表示数值等价或策略收益；v1 的 `conflict` 保留历史。

### 5.10 highM 持续拥堵控制能力

[Rust 配对矩阵](benchmarks/vsl/congestion/REPORT.md)中，90% 需求下持续拥堵时短时降至 60 km/h，三块出口均减少并达到流量对拍筛选线。两档均未达到逐块速度筛选线。Java 在同一状态下的出口响应尚未验证，训练仍暂停。

[跨引擎流量验证](benchmarks/vsl/congestion/flow/REPORT.md)中，Rust 协议出口与前轮行程账本一致。相同派生路网的 Java 恒 108 基准只有 2/5 次达到持续拥堵条件，未过 4/5 门槛，预注册判定为 `not_comparable`。未运行 Java 短时限速组。

[恒 108 需求扫描与独立复验](benchmarks/vsl/congestion/capacity/REPORT.md)在 100–140% 五档扫描后按 minimax 相邻对冻结 `[120%, 130%]` 复验；两端点 Rust 与 Java 各 5/5 通过持续拥堵判据，预注册给出 `restart_at_pct = 120`，建议下一票在 120% 重启短时限速对拍（仍需新恒 108 对照与独立预注册）。

[120% 短时限速跨引擎对拍](benchmarks/vsl/congestion/flow120/REPORT.md)中，Java 恒 108 与短时组状态门各 5/5 通过；短时组出口均值 238.0 对 245.8，差 −7.8 辆（Welch 95% 区间 [−9.73, −5.87]），预注册判定 `supported` 并达到 −5 辆筛选线；Rust 五对新种子配对差 −1/−1/−8/−7/−7（均值 −4.8）。只验证出口损失方向，不声称幅度等价或策略收益，训练仍暂停。

[四状态与形成期/消散期 VSL 响应](benchmarks/vsl/congestion/states/REPORT.md)（0.5.0 第一阶段，90% 需求、5 对新种子）中，恒 108 对照 5/5 通过持续拥堵、4/5 通过形成判据、5/5 通过消散速度回升，但恢复畅通与入口积压清零各仅 2/5。形成期 1050 s 脉冲 60 档 D 均值 −3.88 km/h（4/5 ≤ −3）、消散期 3150 s 脉冲 60 档 D 均值 −7.49 km/h（5/5 ≤ −3），两状态 240 s 成本均上升；按预注册仅消散 60 档触发 Java 基准核实；Java 5 个独立 JVM 的 90% 恒 108 基准仅 2/5 通过持续拥堵（形成 1/5），预注册判定 `not_comparable`，未运行 Java 脉冲组，不给出形成/消散期跨引擎方向结论。

[需求时间结构与干预收益](benchmarks/vsl/demand_structure/REPORT.md)（0.5.0 第二阶段，保持各入口原总需求、4 个派生时间结构、5 对新种子）中，65/65 格有效；既有 14/17 反馈在四场景全部 `exit_guard`（出口损失均值 3.09%–4.18%，成本 +8.06%–29.30%），预定时 60 km/h 120 s 脉冲全部 `no_gain`（成本 +0.57%–2.04%）；`ramp_pulse` 提前 180 s 相对脉冲开始成本差 `inconclusive`；`rapid_fall` 恢复畅通无一致缩短、积压清零全未发生；`multi_cycle` 反馈周期胜出 0/15。未运行 Java 对拍，训练仍暂停。

### 5.11 研究包 highM/训练实验链

研究包与 GUI 实验面板现已接入 highM 固定限速/训练客户端实验链（`sweep.py`/`analyze.py`/`preflight.py`）、固定/反馈策略（`policy_runner.py`）、跨引擎工具与实验 CLI，并携带 canonical `highM.xml`、`vsl_observe.exe` 观察器、OSM/SUMO 路网导入器与 GUI 图文手册；外部 Python 3.12、训练程序目录/venv38、Java jar/JRE 仅在包内使用说明注明并按同级目录或 `LIIKESIM_*` 环境变量解析，不随包分发。详见 [ADR-41](reference/adr.md#adr-41) 与 [使用说明](scripts/research_usage.md)。

### 5.12 无线 M5 验证（T-1177–T-1179）

highM 300 s 跨引擎对拍：Java 3 次合并接受率 0.1299、到达时延 4.11 ms；Rust `ideal` 0.5238、`phy` 0.1603、`phy_mac` 0.1361 / 4.25 ms（`phy_mac` 0–120 m 分箱差 −2.34…+2.23 pp，最接近 Java）。highM 3600 s 观测/策略验证（fixed/feedback × 三模式，种子 7/7）：fixed 策略三模式动作/奖励相同（观测缺失率 0 / 0.005848 / 0.019006，均集中在 `downstreamMeanSpeedMs`）；feedback 三模式动作逐窗一致，`reward_sum` ideal −1228.058 / phy −1081.251 / phy_mac −1029.755（同动作下差异来自 VSL 下行送达/生效时机）。性能基线：`phy_mac` 3600 s 优化前 1257 s、T-1180 优化后 343 s（约 3.66×，12 格指标一致，峰值 55.5 MB；`ideal`/`phy` ~10–12 s，仍为高成本研究模式）。默认 `ideal`/G1 未改。TD-338 剩余 3 个开关（`LS_CONN_GAP`/`LS_INIT_GAP_CONSISTENT`/`LS_MAND_STOP`）已于 T-1181 退役（`LS_*` 39→36，G1 不变）。详见 [benchmarks/wireless/REPORT.md](benchmarks/wireless/REPORT.md) M5/T-1180 节与 [ADR-42](reference/adr.md#adr-42)。

### 5.13 0.6.0 实验平台·时空分析（T-1190–T-1191）

GUI 结果面板新增「时空分析」区块：GUI worker 步进累计速度时空网格（路段相位车辆按 10 s 时间格与 20 m 空间格累计均速；路段行带按 `edge_order` 主链在前、其余按路段号升序）与整秒桶入口积压（`deferred_total`），面板显示速度时空热图（红 0→黄→绿上限按最大均速向上取 5 m/s、灰=无样本）、各路段跨车道最大排队长度折线与入口积压折线。采样只存在于 GUI crate（`ResultSnapshot.space_time` / `pending_series`），不进入主库结果记录器、协议输出或 G1。详见 `gui/src/timespace.rs` 与 `DEV_LOG.md` 批次 318。

### 5.14 0.6.0 实验平台·双实验同步回放（T-1192，批次 324）

GUI 顶栏「双实验回放」浮窗读取两个研究运行目录（`record.json` + `samples.jsonl` + `net.xml`，也支持只含一个运行的归档根）：校验两实验路网结构一致且采样间隔相同，否则拒绝；按共同观测范围汇总缺帧，缺 `samples.jsonl` 时仅显示元数据与可用分析范围。时间轴图按仿真时间显示两侧在网车辆数曲线、缺帧红线/红条，支持拖选时段与单击跳转；并排两侧地图按同一时刻绘制逐车位置（由 `edge/lane/position/is_transfer` 投影到 `StaticView` 几何），支持播放/暂停、起点/终点跳转、单步、上一/下一缺帧跳转、倍速与缺帧/无法落位标注；元数据展示 `seed` 与 `repeat` 两项（Java 运行以 `repeat` 标识、`seed` 为 `—`，Rust 运行以 `seed` 标识、`repeat` 默认 `—`）。实现只在 GUI crate，不改主库、协议、`LS_*` 或 G1；离线跨引擎核对确认 `runs/v040_formal` 的 Java/Rust 同路网归档可直接配对回放（1800 tick 无缺帧、全部样本落位，两个引擎的协议样本同为上游 edge + 正进度）；详见 `gui/src/replay.rs`、`DEV_LOG.md` 批次 324 与 326。

### 5.15 0.6.0 实验平台·场景管理（T-1193，批次 325）

GUI 顶栏「场景管理」浮窗编辑 highM 场景目录（`catalog.json` 契约）：场景增删、id/split/需求与交互种子、主线/匝道三段需求百分比；两条需求曲线图支持画布拖动与数值框修改，实时显示分段有效流量 `(volume×pct+50)//100`、λ 与总量（基准 2526/800 辆）。保存前校验 id/split/正整数百分比/种子语法/重复 id/重复有效输入；原子写盘后重新读回核对并报告分段流量与总量一致；非法目录不写盘。默认路径首次打开时按 `default_catalog_path()`（仓库根，不依赖启动 CWD）解析，缺失时回落内嵌目录并提示保存将写入该路径；实验任务面板优先读取同一磁盘 catalog。详见 `gui/src/scenario.rs` 与 `DEV_LOG.md` 批次 325、326。

### 5.16 0.6.0 实验平台·实验管理与断点续跑（T-1194，批次 325）

GUI 实验任务面板新增 `Paused` 状态、暂停/继续当前 attempt 与历史 attempt 列表（Done/Paused/Failed、进度、失败原因）；暂停保留 attempt/plan/data 与已完成任务。取消时落 `cancelled.marker`（与 `paused.marker` 同构），历史重扫据此把该 attempt 显示为「已取消」而不是从 `progress.jsonl` 末尾推断成「运行中」；续跑/重试启动时清除该标记。`benchmarks/vsl/sweep.py --resume` 校验既有 manifest/计划/输入指纹/路网后复用已完成任务、把未完成目录改名保留为 `*.incomplete-N` 并重跑剩余任务；`analyze.py --replay --resume` 复用完整 114 窗回放、保留不完整回放后重放；`analyze.py --resume` 完整时跳过、否则把旧分析产物移入 `previous-analysis-N/` 后重算。详见 `gui/src/experiment.rs`、`benchmarks/vsl/sweep.py`、`benchmarks/vsl/analyze.py` 与 `DEV_LOG.md` 批次 325。

### 5.17 0.6.0 实验平台·对比分析与报告（T-1195，批次 325）

GUI 顶栏「对比报告」浮窗读取 highM 实验 `cases.csv` + `manifest.json` + `analysis.json`：按场景/种子/重复配对，支持多策略相对参考策略的逐场与总体均值差、双侧 95% t 置信区间与判定；复核栏检查分析完成度、缺项/无效项、行数与逐窗匹配数、manifest 输入指纹（以「通过/未通过」纯文本展示，详情不暴露调试串）；导出目录在用户未自定义时随新加载实验跟随默认（`data/comparison-report`）；可导出 `comparison.json`/`comparison.md`（输入指纹、指标口径、复核结果与配对统计）。只作描述性核对，不替代预注册判定。详见 `gui/src/compare.rs` 与 `DEV_LOG.md` 批次 325、326。

### 5.18 `signalized_intersection` v3 需求强度预注册（T-1219）

v3 在独立 `networks/signalized_intersection_high_demand.xml` 中把两个进口的 `carInput.volume` 从 30 提高到 45，保持 v2 的 420 s 时长、t=100/200 s 信号控制、双组控制前窗口、`r1..r5` 独立重复和全部结构/控制方向门禁。Rust-only smoke 与 12 会话 formal 均通过，所有会话期末清空，Java 五次重复全部通过，判定为 `supported`。v1/v2 资产保持只读。详见 [v3 计划](benchmarks/model_validation/synthetic/v3/PLAN.md)、[v3 研究发现](research/signalized-intersection-v3-findings.md)、[SMOKE_V3_REPORT](benchmarks/model_validation/synthetic/matrix/SMOKE_V3_REPORT.md)、[FORMAL_V3_REPORT](benchmarks/model_validation/synthetic/matrix/FORMAL_V3_REPORT.md) 与 [ADR-46](reference/adr.md#adr-46)。

### 5.19 单信号交叉口 v4 非对称需求（T-1220）

[v4 预注册](benchmarks/model_validation/synthetic/v4/PLAN.md)保持 v3 的名义总量 90，把东西向和南北向输入量调整为 60/30。Rust 和 Java 的 12 个会话全部在 420 s 内清空，五组均支持预注册的控制响应方向。Rust 控制臂清空余量缩至 41.5 s。逐组数据、恢复窗含义与续跑记录见[正式报告](benchmarks/model_validation/synthetic/matrix/FORMAL_V4_REPORT.md)。

### 5.20 单信号交叉口 v5 恢复窗相位对齐（T-1221）

[v5 预注册](benchmarks/model_validation/synthetic/v5/PLAN.md)只把恢复窗从 v2–v4 落在东西向红灯相位的 `(221,230]` 修正为恢复后首个东西向绿灯相位末段 `(205,220]`（与 v1 恢复窗相对位置一致），其余沿用 v4 的非对称需求 60/30、420 s 时长、t=100/200 s 控制事件、`r1..r5` 独立重复和全部门禁。Rust 与 Java 的 12 个会话全部在 420 s 内清空，恢复窗内控制臂记录到 8–9 次东西向穿越与 575/616 个出口车道样本，判定 `supported`。v1–v4 资产保持只读。详见[正式报告](benchmarks/model_validation/synthetic/matrix/FORMAL_V5_REPORT.md)、[研究发现](research/signalized-intersection-v5-findings.md) 与 [ADR-48](reference/adr.md#adr-48)。

### 5.21 TD-346/347 独立新版 v6/v7 预注册与 Rust-only smoke

[剩余技术债研究方案](research/remaining-tech-debt-plans-2026-12-30.md)给出 TD-346/347 的新版设计：`synthetic/v6`（多入口高速）补充 `pre/zone` 窗内逐 edge/lane/origin/OD 分组观测、全臂统一 40 km/h 参考超限比、车辆 zone/停止摘要，并把 Java `r1..r5` 改为独立进程组级判定（中位差、精确 5 vs 5 置换、构成标准化等）；`synthetic/v7`（双路口走廊）把相位观测延到 360 s，逐周期记录可放行/晚到/未放行分类与穿越归属，恢复判定改为 Cycle 5–7 并纳入 `offset10`。v1–v5 资产保持只读；两个新 profile 已通过 Rust-only smoke 与正式 Java 矩阵：v6 12 会话全部清空（Java 控制臂臂内降幅 1.37–6.63 m/s，组中位差 1.284 m/s、精确置换 p=0.0278；[v6 报告](benchmarks/model_validation/synthetic/matrix/FORMAL_V6_REPORT.md)），v7 18 会话全部清空（15 个 Java 会话 360 s 相位与 Cycle 5–7 恢复服务全过；[v7 报告](benchmarks/model_validation/synthetic/matrix/FORMAL_V7_REPORT.md)），均判定 `supported` 且离线 `--verify` 通过。命令与判定见 [v6 计划](benchmarks/model_validation/synthetic/v6/PLAN.md)、[v7 计划](benchmarks/model_validation/synthetic/v7/PLAN.md) 与 [ADR-49](reference/adr.md#adr-49)。

### 5.22 控制权限收益审计与偏差量级预分析（2026-12-30）

[现有控制权限收益机会审计](benchmarks/vsl/EXISTING_PERMISSIONS_AUDIT.md)（TD-358，零新仿真）复核 0.5.0 四状态/需求结构、`strategy_pilot` v2/v3/v4（含 `prepeak`）与 `congestion` v1 共 63 个归档组：0 组相对恒 108 的成本改善 95% CI 下界 > 1%；48 个干预臂中 43 个有可测响应、32 个出口损失 ≤ 2%，但无交集；仅 `prepeak` 主方案 3 个块级孤立正单元，决策时特征可分性未超多数类基线（6/9）。结论：现有共享车型限速与固定控制区权限下停止同权限网格，扩展权限需另立 ADR 与用户批准。

[已知偏差对策略迁移预分析](benchmarks/vsl/DEVIATION_SCALE_PREANALYSIS.md)（TD-357，零新仿真）显示 `mean_vehicle_count` 偏差 −4.05 辆、e2e `mean_reward` 偏差 −2.83 与已归档策略效应同量级（108→90 reward −1.82 至 −6.55；在网变化 +2.4 至 +5.9 辆），跨引擎同速 reward 差 0.39–3.12、出口方向在 Java n=3/n=9 间变号；强分离臂排序一致但无 1% 附近候选，TD-357 维持候选。

### 5.23 逐车 VSL 确认矩阵（ADR-43，T-1235）

按用户 2026-12-30 批准与 [ADR-43](reference/adr.md#adr-43) 的限定范围（Rust `ideal`、不改 `src/`/标定/`LS_*`/协议/训练）完成[预注册](benchmarks/vsl/per_vehicle_vsl/PREREGISTRATION.md)、观察器 `examples/vsl_vehicle_matrix.rs` 与[确认矩阵报告](benchmarks/vsl/per_vehicle_vsl/REPORT.md)：4 个 highM 需求时间结构、5 对新配对种子（64101..64105/74101..74105）、三臂（`fixed108`/`shared_vsl`/`vehicle_vsl`）共 60 格；开环 60 km/h 120 s 脉冲，逐车臂使用 ADR-43 seam 在控制区按整秒生效且不写共享表。**判定 `no_engineering_benefit`**：逐车四场全部 `no_gain`（成本均值 −1.42% 至 −0.15%，最大出口损失 0.72%），逐车相对共享的增量四场全部 `inconclusive`（ΔC 95% 区间均跨 0）；脉冲段有效限速覆盖率由共享 0.458–0.500 提高到 0.965–0.973，但未带来成本收益。开发 36/36、确认 60/60 格通过校验，离线 `--check` 通过。

### 5.24 分路段差异化限速确认矩阵（ADR-50，T-1236）

按用户 2026-12-30 批准与 [ADR-50](reference/adr.md#adr-50) 的限定范围（`setLaneSpeedLimit` 独立 ADR；Rust `ideal`、不改 `src/`/标定/`LS_*`/协议/训练）完成[预注册](benchmarks/vsl/segment_vsl/PREREGISTRATION.md)、观察器 `examples/vsl_segment_matrix.rs` 与[确认矩阵报告](benchmarks/vsl/segment_vsl/REPORT.md)：4 个 highM 需求时间结构、5 对新配对种子（65101..65105/75101..75105）、三臂（`fixed108`/`shared_vsl`/`segment_vsl`）共 60 格；开环 60 km/h 120 s 脉冲，分路段臂经既有 `setLaneSpeedLimit` 只写路段 2 全部 3 条车道，不写 RSU/共享车型表。**判定 `no_engineering_benefit`**：分路段四场全部 `no_gain`（成本均值 −0.55% 至 0.00%，最大出口损失 0.46%）；`rapid_fall` / `multi_cycle` 与 `fixed108` 轨迹逐格相同（ΔC=0），另两场成本略高于恒 108；相对共享的主比较三场 `segment_better`、`multi_cycle` `inconclusive`，其中三场优势来自共享 VSL 增加成本而非分路段臂优于恒 108。目标路段脉冲有效覆盖 1.000（共享 0.469–0.499）。开发 36/36、确认 60/60 格通过校验，离线 `--check` 通过。

### 5.25 匝道流量控制确认矩阵（ADR-51，T-1237）

按 [ADR-51](reference/adr.md#adr-51)（既有协议 `setLaneOpen` 独立 ADR；Rust `ideal`、不改 `src/`/标定/`LS_*`/协议/训练）完成[预注册](benchmarks/vsl/ramp_control/PREREGISTRATION.md)、观察器 `examples/vsl_ramp_matrix.rs` 与[确认矩阵报告](benchmarks/vsl/ramp_control/REPORT.md)：4 个 highM 需求时间结构、5 对新配对种子（66101..66105/76101..76105）、三臂（`fixed108`/`shared_vsl`/`ramp_gate`）共 60 格；开环 120 s 窗口内 `ramp_gate` 臂经既有 `setLaneOpen` 对匝道入口 `(5,1)` 执行 4 个「关 27 s / 开 3 s」周期，不写 RSU/共享车型表。**判定 `no_engineering_benefit`**：闸门臂相对恒 108 四场全部 `no_gain`（成本均值 −0.22% 至 +0.66%，最大出口损失 0.49%）；相对共享主比较三场 `ramp_better`、`rapid_fall` `inconclusive`，三场优势来自共享 VSL 成本增加而非闸门臂优于恒 108。闸门动作可测（动作窗 4 窗关闭 1,080 tick、ramp 入网 33.6–46.0→8.0 辆/格、控制区均速 28.8–39.6→33.9–71.2 km/h），但 ramp 入口等待增加与主路等待减少几乎相抵。开发 36/36、确认 60/60 格通过校验，离线 `--check` 通过。VSL 与匝道协同控制仍未启动（路线图要求第 2/3 项各自单独验证有收益后再考虑；第 2 项分路段与第 3 项匝道均判 `no_engineering_benefit`）。

### 5.26 0.5.0 控制研究收尾结论（2026-12-30，零仿真）

按 [0.5.0 控制研究收尾结论](research/control-research-0.5.0-conclusion-2026-12-30.md)（T-1238，零新仿真/Java/训练）：三个阶段均未形成可重复稳定工程收益，已有权限归档审计 63 组无窄正区域；第三阶段第 4 项 VSL 与匝道协同控制因第 2/3 项均 `no_engineering_benefit`、前置条件未满足而**不启动并随 0.5.0 收尾关闭**；T-1058 保持暂停（RL 恢复 6 条条件仅总成本定义满足）；TD-356/TD-357 维持候选且前置不成立。重启约束（新 ADR/用户批准、一次一种机制、Rust `ideal`、默认/G1 不变、独立未见样本、成本 CI 下界 >1%、逐场出口 ≤2%、可测响应、决策时仅用已知状态、协同须 VSL 与匝道各先有独立可用收益）记录于该结论；未改 `src/`、默认标定、`LS_*`、协议或默认路径。

### 5.27 `ramp_merging` 离线 TOST 等价可行性核算（T-1270，2026-12-31）

[离线核算报告](benchmarks/model_validation/RAMP_TOST_FEASIBILITY.md)（TD-356，只读 v4 开发样本 `runs/v040_formal_v4/metrics_by_run.csv`，未启动仿真/Java/训练）：剔除 1 条 G7 复跑后 468 条、9 单元（Rust n=3、Java n=49）；主指标 `mean_network_edge_travel_time_s` 的 Rust−Java 差为 +0.479–+5.549 s（+3.48%–+28.03%），90% CI 全部在 0 以上；TOST 在 ±2% 界限 9/9 单元 `not_equivalent`，±5% 为 8 `not_equivalent`+1 `insufficient_evidence`，±10% 为 7 `not_equivalent`+1 `insufficient_evidence`+1 `equivalent`（仅 `d_low/fixed-108`）；控制区均速低 5.61%–29.05%、出口数低 4.50%–13.39%。结论为开发样本上的非确认性可行性核算，TD-356 维持候选与触发条件不变。

## 6. 决策记录（ADR 摘要）

> **分卷说明**：ADR-1–ADR-12 全文在 `reference/adr-1-12.md`（2026-12-24 体量分卷）；ADR-13–ADR-24 全文在 `reference/adr-13-24.md`（2026-12-28 体量分卷）；ADR-25–ADR-39 全文在 `reference/adr-25-39.md`（2026-12-30 体量分卷）；ADR-40–ADR-54 全文在 `reference/adr.md`；编号与标题不变，本文件只留索引。

| ADR | 标题 |
|---|---|
| [ADR-1](reference/adr-1-12.md#adr-1) | 为什么 `min_gap_extra` 是标定项而非源码常量 |
| [ADR-2](reference/adr-1-12.md#adr-2) | 为什么保留已被证伪的 `adjustSpeed` 复刻 |
| [ADR-3](reference/adr-1-12.md#adr-3) | 为什么诊断计数器优先于继续调参 |
| [ADR-4](reference/adr-1-12.md#adr-4) | 为什么文档采用完整档（CODE_WIKI + doc_sync） |
| [ADR-5](reference/adr-1-12.md#adr-5) | 为什么 `LS_SEED` 只接管 `Simulator.rng`（不动 `obstacle_rng` / demand-seed）（T-003，2026-12-09） |
| [ADR-6](reference/adr-1-12.md#adr-6) | 标定哲学——把「压密度」的职责从跟驰空间余量移出去（2026-12-13，**用户已批准两段式 + 预授权 1 个 `LS_*`**） |
| [ADR-7](reference/adr-1-12.md#adr-7) | TD-139 的仪器顺序——先「轨迹侧缺口持续性」，再「原版在线探针」（2026-12-14，**用户已批准开 ADR 并跑在线探针**） |
| [ADR-8](reference/adr-1-12.md#adr-8) | 连接器相「同车道前车」是否只认同一条连接器的车（2026-12-14，**用户批准新增 1 个 `LS_*` 做 A/B**） |
| [ADR-9](reference/adr-1-12.md#adr-9) | 换标定哲学——把「源码字面成员集」当新基线搜合流标定（2026-12-14，**用户裁决走「换标定哲学」**） |
| [ADR-10](reference/adr-1-12.md#adr-10) | `adjustSpeed` 复刻是原版**零调用点死代码** ⇒ 默认关闭 + `min_gap_extra` 重标定（2026-12-14，批次 75） |
| [ADR-11](reference/adr-1-12.md#adr-11) | 余下两项（`veh` / e2e）**维持 6/8 为终态，不重锚带、不换标定哲学**（2026-12-14，**用户拍板「A. 维持」**） |
| [ADR-12](reference/adr-1-12.md#adr-12) | 取消「不做 GUI」项目定位，GUI/编辑器改为按需演进（2026-12-19，**用户拍板**） |
| [ADR-13](reference/adr-13-24.md#adr-13) | 连接器相位改由**身份**表达（`VehicleFrame.conn: Option<ConnRef>`），删除派生布尔 `on_connector`；`VIEW_SCHEMA_VERSION` 1→2（2026-12-20，批次 145 / TD-219，**用户确认三问**） |
| [ADR-14](reference/adr-13-24.md#adr-14) | `FrameView.obstacles` 走「追加列表」面而非「按 id 的视图」面（`id` 恒 `Rock_0` ⇒ 非键、不能去重；折叠会丢 N−1 块几何）（2026-12-20，批次 146 / TD-220，**用户拍板**） |
| [ADR-15](reference/adr-13-24.md#adr-15) | `SignalStateView` 补运行期相位时钟字段 `phase_duration` / `next_phase` / `cycle_time`（`setPhaseDuration` 改写后帧侧可读，静态侧保持 `&Network` 纯函数值）；`VIEW_SCHEMA_VERSION` 2→3（2026-12-20，批次 147 / TD-223） |
| [ADR-16](reference/adr-13-24.md#adr-16) | `FrameView` 补 `nmv: Vec<NmvView>`（NMV 上屏，按 id 升序，`angle` 为度口径）；`VIEW_SCHEMA_VERSION` 3→4（2026-12-22，批次 166 / P1-5，全自动档按推荐假设） |
| [ADR-17](reference/adr-13-24.md#adr-17) | `DetectorView` 补当前秒 `vehicle_num` / `average_speed`（检测器实时值上屏，当前秒原始值，非 socket 窗口聚合）；`VIEW_SCHEMA_VERSION` 4→5（2026-12-22，批次 168 / A4） |
| [ADR-18](reference/adr-13-24.md#adr-18) | `NodeView` 补 `position: Option<[f64;2]>`（路口编号上屏，原版 `NodeUI.showNo` 端点平均 + rdConnector 端点排除；`Network.road_nodes` 增量解析）；`VIEW_SCHEMA_VERSION` 5→6（2026-12-22，批次 171 / A7） |
| [ADR-34](reference/adr-25-39.md#adr-34) | VSL 策略可辨识性预注册与测试集隔离（T-1111、T-1112） |
| [ADR-35](reference/adr-25-39.md#adr-35) | `ramp_merging` 第二路网跨引擎验证：先冻结观测窗口、出口/控制区、对照臂与判定规则（TD-340 设计阶段，T-1137；方案见 `benchmarks/model_validation/RAMP_CROSS_ENGINE_PLAN.md`；v2 正式矩阵 T-1145 已运行 verdict=invalid，v3 修订见 ADR-38） |
| [ADR-36](reference/adr-25-39.md#adr-36) | 发行号收敛到根 `VERSION` 单一来源，crate 版本保留内部语义（TD-337，T-1138；打包脚本默认读取、`-Version` 可覆盖，不改 `Cargo.*`；crate 版本与 deps 判据由 ADR-54 修订） |
| [ADR-37](reference/adr-25-39.md#adr-37) | V0.4.0 跨路网实验通用化：profile 解耦、直连协议观测、指标三分级与场景/截断规则（T-1139–T-1145；路线图见 `research/v040-cross-network-experiment-roadmap-2026-12-27.md`） |
| [ADR-38](reference/adr-25-39.md#adr-38) | `ramp_merging` 跨引擎验证预注册 v3：仅将观测窗 180.1→240.1 s 以解除 `fixed-60` 臂 G4 截断（T-1146；需求档位/臂/规则沿用 v2，不重选不调参） |
| [ADR-40](reference/adr.md#adr-40) | 实验资产与研究发行边界 |
| [ADR-41](reference/adr.md#adr-41) | 研究包接入 highM/训练实验链与外部运行依赖（T-1172；包内脚本、canonical 路网与观察器随包，外部训练程序/Python/Java 依赖在包内注明） |
| [ADR-42](reference/adr.md#adr-42) | 无线 M4 范围收口与 M5 验收范围（T-1176；路由/单播/MAP/编码为原版死路径、OLSR 控制帧上界实测 ≤2% 不建模；M5 拆 M5a/M5b/M5c 三项工单） |
| [ADR-43](reference/adr.md#adr-43) | 0.5.0 第三阶段候选一——逐车 VSL 研究模式（已批准限定范围；仅研究接口与 Rust `ideal` 开发样本，仍不新增 `LS_*`、不改既有协议、不进正式矩阵） |
| [ADR-44](reference/adr.md#adr-44) | 五类合成路网按场景独立预注册（T-1212） |
| [ADR-45](reference/adr.md#adr-45) | `signalized_intersection` v2 只修复观察时序并增加独立重复（T-1218） |
| [ADR-46](reference/adr.md#adr-46) | `signalized_intersection` v3 提高双向需求强度（T-1219） |
| [ADR-47](reference/adr.md#adr-47) | `signalized_intersection` v4 固定总量下改变需求分配（T-1220） |
| [ADR-48](reference/adr.md#adr-48) | `signalized_intersection` v5 将恢复窗对齐到恢复后首个东西向绿灯相位（T-1221） |
| [ADR-49](reference/adr.md#adr-49) | TD-346/347 独立新版 v6/v7 预注册：多入口分组观测与双路口逐周期恢复判定（2026-12-30） |
| [ADR-50](reference/adr.md#adr-50) | 0.5.0 第三阶段候选二——分路段差异化限速研究模式（2026-12-30，T-1236；`setLaneSpeedLimit` 独立 ADR） |
| [ADR-51](reference/adr.md#adr-51) | 0.5.0 第三阶段候选三——匝道流量控制研究模式（2026-12-30，T-1237；`setLaneOpen` 独立 ADR） |
| [ADR-52](reference/adr.md#adr-52) | 任意路网需求编辑与实验模板接入（2026-12-31，T-1268；需求倍率由 ADR-53 取代） |
| [ADR-53](reference/adr.md#adr-53) | 任意路网 `carInput` 统一需求倍率（2026-12-31，T-1269；逐条缩放与总量守恒） |
| [ADR-54](reference/adr.md#adr-54) | crate 版本升 1.0.0，`deps` 判据收窄为除本 crate 自身 version 外零 diff（2027-01-01，T-1294；修订 ADR-36 的 Cargo 零变更约束） |
| [ADR-39](reference/adr-25-39.md#adr-39) | `ramp_merging` 跨引擎验证预注册 v4：仅将 Java 独立重复数 9→49 以提高 `(108,90)` 检验力（T-1148；需求/时序/指标/判定规则沿用 v3，不重选不调参） |
| [ADR-33](reference/adr-25-39.md#adr-33) | `RsuView` 补 `position: Option<[f64;2]>`（RSU 精确坐标；GUI 覆盖圆/拾取优先精确值、缺失回退近似）；`VIEW_SCHEMA_VERSION` 6→7（2026-12-25，T-1056） |
| [ADR-19](reference/adr-13-24.md#adr-19) | 编辑器会话整栈持久化（`editor_session.json`，2026-12-22，批次 184） |
| [ADR-20](reference/adr-13-24.md#adr-20) | 表族 module（C1）分期实施：一族只声明一次，读写/校验/行编解码/命令骨架由 module 拥有；阶段 1–5 各期验收与例外上限（2026-12-22，本批 T-947 / TD-246） |
| [ADR-21](reference/adr-13-24.md#adr-21) | 路网保存前拒绝 XML 1.0 非法字符：读侧宽容 / 写侧拒绝（点名元素与属性）、判据单源 `is_legal_xml_char`、渲染层保持无错（2026-12-23，批次 189 / T-950A / TD-250） |
| [ADR-30](reference/adr-25-39.md#adr-30) | 无线通信复刻分阶段与第一切片（默认 Ideal、`LS_WIRELESS_MODE=phy`、独立随机流；T-995～T-998，批次 224，2026-12-24） |
| [ADR-31](reference/adr-25-39.md#adr-31) | M3 无线通信 `phy_mac`：全节点共享信道、MAC 状态机与应用交付（T-1010–T-1014，批次 229，2026-12-25） |
| [ADR-32](reference/adr-25-39.md#adr-32) | 对齐原版能力与训练吞吐路线图（ADR-11 维持 6/8、`Cargo.*` 零 diff、核心优先、固定基准；T-1042–T-1054，2026-12-25；deps 判据由 ADR-54 修订） |
| [ADR-29](reference/adr-25-39.md#adr-29) | 完整旅行成本、车辆守恒与跨场景配对统计（T-979，批次 222，2026-12-24） |
| [ADR-28](reference/adr-25-39.md#adr-28) | 统一固定/反馈控制策略接口与决策回放（T-978，批次 221，2026-12-24） |
| [ADR-27](reference/adr-25-39.md#adr-27) | VSL 逐车诊断读面与多段限速追踪（T-977，批次 220，2026-12-24） |
| [ADR-26](reference/adr-25-39.md#adr-26) | highM 需求场景目录与场景计划扩展（T-976，批次 219，2026-12-24） |
| [ADR-25](reference/adr-25-39.md#adr-25) | 动态交通控制实验的首批立项范围与验收口径（T-975～T-979，2026-12-24） |
| [ADR-24](reference/adr-13-24.md#adr-24) | 观察、编辑和分析共用地图（T-974，2026-12-24） |
| [ADR-23](reference/adr-13-24.md#adr-23) | 独立控制 Rust 需求场景（T-972，2026-12-24） |
| [ADR-22](reference/adr-13-24.md#adr-22) | 实验任务记录与跨引擎/GUI 共用契约：每任务 `task.json`（planned/effective、formal/smoke、Java 不可控种子断言）、`sweep/analyze` 单一修改人、部分矩阵缺项明示、GUI 后台任务与结果时刻/单位守卫（2026-12-24，批次 209 / T-971 & T-973） |

---

## 7. 环境事实

| 项 | 值 |
|---|---|
| 工作区 | `D:\Desktop\ai-course\liikesim-rs` |
| 版本控制 | **git 仓库**（`master`，2026-11-26 起有提交历史）；基线 = `git rev-parse HEAD` + `src/sim.rs` SHA256 双记 |
| 逆向源 | `<RS>` 外部逻辑根目录（本机映射与说明见 `wiki/reverse-map.md`；`decompiled`=CFR、`decompiled_vf`=Vineflower、`decompiled_cfr_fullcp`=CFR 全类路径） |
| 事实源锚点 | 依据 jar SHA256（`evidence/hashes.tsv`）：`simapp-1.0.2.jar`=`d6975b3ba7aa6e292eec4d6f31c24015c48eb765d4401620d7b874c409792382`（282,604,911 B）、`simapp-socket.jar`=`5dbf6b7a53356fe65c0fcbe6d445ffe4d4067a2e36e4fa0632946e291d305d5d`（282,516,117 B）、`simapp-nottraj.jar`=`90a6d6477525da0b330234dc0ca7f5aa6c9824201ee3bbb6eb9615127911e118`（282,516,110 B）；反编译 CFR 0.152（JDK 17）；树清单 `<RS>\MANIFEST.sha256`：2,531 文件（不含 `_work/` 解包中间产物与清单自身）/ 348,676 B / SHA256 `c9834309803f7157bb2c1dc28889acb940f3dc697927a1043c3d91aff4dda682` |
| 路网 | `D:\Desktop\ai-course\高速公路_RSU_学生版（本科）\训练程序\roadNet\ramp_merge_2_zadao_highM.xml`（**base64 包装的 XML**） |
| 训练程序 | `...\训练程序\main.py`，用 `D:\Desktop\ai-course\venv38\Scripts\python.exe` |
| 基准轨迹（**勿删**） | `runs/orig_sock_highM/`、`runs/orig_dist/`、`runs/r5/base.csv`、`runs/r5/final.csv` |
| 交接文档目录 | `D:\Desktop\Craft\handoff` |

## 8. 外部调研的落点

外部生态调研（「Rust 里有没有对标物、能借鉴什么」）**不属本项目事实**，独立成文：

- `research/rust-traffic-sim-landscape-2026-11.md`（2026-11-27 核实）

该文件只承载**外部项目的能力与许可**，会随生态变化过期；
本文件只承载**本项目自己的**验收状态、标定取舍、已知差异与决策记录。
