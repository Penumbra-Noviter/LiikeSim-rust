# GUI G3 结果分析字段/口径矩阵（T-907A）

> 2026-12-21（批次 151 初版 / 批次 157 更新）。来源：原版 `F:\rs\decompiled\com\nj\simapp\simulation\result\SimResultUtilsV3.java`（CFR）、
> `simulation/car/statistics/VehicleStatistics.java`、`simulation/car/execute/UpdateVehicleLocation.java`、
> `F:\rs\docs\05_统计指标与结果输出.md`、主库现有公开面与只读投影。
> 批次 151 裁决 G3 v1 先做可同源复用项；批次 157（T-913 / TD-230）补主库只读统计并关闭缺口。

## 1. 原版 `showSimulationResult` → `SimResultUtilsV3.showAll`

### 1.1 图表（8 张，按原版方法）

| # | 面板 | 数据源（VehicleStatistics） | 形状 |
|---|---|---|---|
| 1 | 通行能力统计 | `intersectionPhaseCapacity`（源码筛选 `phaseName.contains("黄灯") \|\| duration != 3`） | 相位图（veh/h）；本实现按路口成系列、x=相位号 |
| 2 | 相位延误统计 | `intersectionPhaseDelayTimeList` 均值 | 相位折线（s）；本实现按路口成系列、x=相位号 |
| 3 | 路口总延误时间统计 | 相位延误均值按路口求和 | 路口折线（s）；x=路口编号 |
| 4 | 断面流量统计 | `transectFlow` | 断面折线（veh/h）；本实现由检测器窗口近似（既有 G3 六类图 #5） |
| 5 | 断面速度统计 | `transectSpeed` | 断面折线（m/s）；本实现由检测器窗口近似（既有 G3 六类图 #6） |
| 6 | 周期-最大排队长度 | `queueDataDtoList` 按选中 `roadNo/laneNo` 每周期取最大 | 周期折线；x=周期末时刻(s) |
| 7 | 周期-延误指数 | `exitTime` + `delayIndex` 按选中路段车道每周期求和 | 周期折线；x=周期末时刻(s) |
| 8 | 周期-停车次数 | `stopTimeList` 按选中路段车道每周期计数 | 周期折线；x=周期末时刻(s) |

`showAll` 只在 GUI 全局 `roadNo>0 && laneNo>0` 时生成 6–8；1–5 在路口集合非空时生成，
无路口时退化为 4/5（都空则弹提示、不写文件）。本实现对应的门：结果面板输入正整数「路段编号/车道编号」
且该路段有信号周期、`floor(sim_time) ≥ 1` 时在 9 张全局图后追加 3 张周期图（`cycle_charts`）。

### 1.2 结果文件（`path = C:\simfiles\`）

| 文件 | 原版内容 | 主库现状 |
|---|---|---|
| `<millis>-simQueue.csv` | 队列四列；原版实际写 HSSF/BIFF8 字节但扩展名 `.csv` | **已实现**：`src/result.rs` + `src/result_api.rs`，按 B 档裁决写文本 CSV |
| `<millis>-simTrajectory.csv` | `simTime,vehicleId,x,y,z,radian,speed` 文本 CSV | **已实现**：同上 |
| `<millis>-simdelay.csv` | `路段编号,车道编号,时间(s),延迟指数`（原版同样是 HSSF 字节） | **已实现（批次 157 / T-913）**：主库 `ResultStats::delay_csv_text`（文本 CSV+CRLF）；GUI 结果面板「导出周期 CSV」按需写 13 位毫秒戳文件 |
| `<millis>-simStopTimes.csv` | `路段编号,车道编号,时间(s),停车次数`（原版同样是 HSSF 字节） | **已实现（批次 157 / T-913）**：主库 `ResultStats::stop_csv_text`；GUI 面板同上成对写出 |

> **socket `showSimulationResult` 仍只写 queue/trajectory 两份文件**（`proto_smoke` RS3 锁定恰两文件；
> 原版 `saveDelayToFile`/`saveStopToFile` 也只在 GUI `showDelayPanel`/`showStopPanel` 渲染时触发，
> 且要求全局 `roadNo/laneNo>0`）⇒ 周期 CSV 由 GUI 面板按需导出，不加进 socket 命令副作用。

## 2. 主库现有可同源复用的只读数据（G3 不做主库新统计）

| 来源 | 公开入口 | 可得字段 | 口径 |
|---|---|---|---|
| 结果记账器 | `ResultRecorder::queue_rows`（typed 行）/ `ResultStats`（检测器窗口聚合）/ `queue_csv_text` / `trajectory_csv_text` | 队列行（时间、路段、车道、排队长度）、轨迹行（每车每步 7 列） | 快照读 typed 行，不再重解析 CSV；CSV 与 `showSimulationResult` 落盘**同一份字节** |
| 结果协议 | `result_api::dispatch("showSimulationResult", …)` | 成功串 + 文件名规则 | 写盘根由调用方传入；GUI 默认 `DEFAULT_RESULT_DIR` |
| 检测器协议 | `detector_api::dispatch("getSingleDataCaptureInfo", …)` / `single_window_sample` | `edgeId/laneId/vehicleNumber/vehicleAverageSpeed` | 窗口 `[time-interval+1, time]`；均速按车数加权，`roundFloat(…,4)`；GUI 快照与协议共用 `window_average_speed_value`/`single_window_sample` |
| 路段历史 | `Simulator::edge_time_stats(edge)`（`src/sim/history.rs`） | 时间桶（10 Hz）→ 投放数、驶离通行时间列表、路段均速/均加速度 | 原版 `VehicleStatistics.edgeStatistic` 同源 |
| 帧投影 | `FrameView`（`src/sim/view.rs`） | 车辆、事件、信号、RSU、障碍物、行人、检测点身份 | 只读视图；`view_frame` 不推进 |
| 实时统计 | `Simulator::stats()`（`src/sim/stats.rs`） | 单步诊断计数 | 非 `VehicleStatistics`，不冒充结果指标 |

**缺口（原版 `VehicleStatistics` 有、主库没有）**：批次 151 初版记缺
`intersectionPhaseCapacity`、`intersectionPhaseDelayTime(List)`、`edgeLaneDelayTimeList`、`exitTime`、`delayIndex`、`stopTimeList`；
**批次 157 已由 `src/result_stats.rs` 只读观察者补齐**（`ResultStats` 经 `ResultRecorder::record_step` 每步驱动，
`ResultStats::clear` 随 `ResultRecorder::clear` 清空；`src/sim.rs` 零 diff）。仍走检测器近似的仅 `transectFlow` / `transectSpeed`（G3 既有 5/6 图）。
源码事实：`VehicleStatistics.calculateLaneUtilizationFactor` 的 `fromConnections.size()==1` 提前返回使后续
`while(size==1)` 合流链分支不可达 ⇒ 车道利用系数恒 1.0（本实现逐字保留并锁测试）；相位通行能力图筛选是
`黄灯 || duration != 3`（不是只剔除黄灯）。

## 3. G3 v1 六类图（本批交付口径）

| # | 图 | 数据来源（同源） | 轴/口径 |
|---|---|---|---|
| 1 | 排队长度 | `ResultRecorder::queue_rows()` typed 行 | x=仿真时刻(s)，y=排队长度(m)；每条路段-车道一条线 |
| 2 | 路段平均速度 | `Simulator::edge_time_stats(edge)` 的 `speed_accel` | x=时间桶/10(s)，y=平均速度(m/s)；每条路段一条线 |
| 3 | 路段投放车辆数 | `edge_time_stats` 的 `entrance_count` | x=时间桶/10(s)，y=该桶投放车辆数；每条路段一条线 |
| 4 | 路段平均行程时间 | `edge_time_stats` 的 `exit_travel` | x=时间桶/10(s)，y=该桶驶离车辆通行时间均值(s)；每条路段一条线 |
| 5 | 断面流量 | `detector_api::single_window_sample`（typed） | GUI 每次刷新记一点；`x=查询时刻(s)`，`y=vehicleNumber×3600/interval`(veh/h) |
| 6 | 断面平均速度 | `detector_api::single_window_sample`（typed） | GUI 每次刷新记一点；`x=查询时刻(s)`，`y=均值(m/s)`（`-1` 表示窗口无车） |

- 六类图统一用同一 `ChartData { title, x_label, y_label, series: Vec<ChartSeries> }` 数据形状；
  `egui_plot` 直接画折线；SVG/PNG 由纯 Rust 导出（不引入新依赖）；屏显与 SVG/PNG 共用
  `results::CHART_PALETTE` / `chart_series_color` / `chart_series_color_hex` 单一 owner。
- 检测器查询按 `interval = 1` 秒窗口（`time < 1` 时不查询，面板显示「仿真时间 ≥1s 后产生统计」）。
- 结果面板可停靠在右侧；CSV 导出走 `result_api::dispatch`，与 socket `showSimulationResult` 同源；
  轨迹/排队写出文件名沿用 `<millis>-simQueue.csv` / `<millis>-simTrajectory.csv`。
- **批次 157 补齐（T-913 / TD-230）**：全局图由 6 张扩为 9 张（新增通行能力统计 / 相位延误统计 / 路口总延误时间统计，
  数据取 `ResultSnapshot.phase_capacity/phase_delays/intersection_delays`）；面板输入路段/车道号且路段有信号周期时
  追加 3 张周期图（数据取 `queue_series` + `exit_records` + `stop_records`，周期 `Σ signalTiming.duration`，时长
  `floor(sim_time)` 整秒）；「导出周期 CSV」写 `<millis>-simdelay.csv` / `<millis>-simStopTimes.csv`
  （13 位毫秒戳 + 文本 CSV+CRLF，表头逐字照抄 `SimResultUtilsV3.java:640,661`）。
- **仍非目标（已记已知差异 #41 / 技术债）**：原版跨多次仿真累加的 `simResultDataDtoList`；步后观察者与源码
  逐动作模拟的单步粒度差；`transectFlow/transectSpeed` 检测器窗口近似。

## 4. 字段/口径对账结论

- 队列/轨迹：GUI 与 socket 共用 `ResultRecorder` 与 `result_api`，**字节级同源**，测试做固定样例逐字节核对。
- 路段图：直接读 `Simulator` 公开的 `edge_time_stats`，与路段族协议属性同源，不另算。
- 断面图：直接调主库 `detector_api::dispatch`，不重写窗口聚合（尤其不把「按车数加权均速」写成逐秒再平均）。
- 缺失统计：批次 157 主库新增 `src/result_stats.rs` 模块（`pub mod result_stats`，API 仅新增不删）；**不改 `VIEW_SCHEMA_VERSION`**
  （无新投影字段 ⇒ 不触发 schema 升级/ADR）。统计观察者只读、默认路径 G1 逐字节不变。
- 步后观测口径（登记于 `reference/known-differences.md` #41）：相位切换按步间快照检测、位移 `max(0, pos−prev_pos)`、
  首次见到车以当前时刻作 `edgeEntranceTime`、stop/unstop 取步后 `speed/last_speed`；原版同一步内可完成
  穿越+新边计数+再次停车，本实现按步粒度近似，不伪造未发生的事件。