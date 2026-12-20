# GUI G3 结果分析字段/口径矩阵（T-907A）

> 2026-12-21。来源：原版 `F:\rs\decompiled\com\nj\simapp\simulation\result\SimResultUtilsV3.java`（CFR）、
> `F:\rs\docs\05_统计指标与结果输出.md`、主库现有公开面与只读投影。
> 本文是 G3 的范围裁决依据：**能同源复用的直接做；需要补 VehicleStatistics 的统计不伪造，记缺口。**

## 1. 原版 `showSimulationResult` → `SimResultUtilsV3.showAll`

### 1.1 图表（8 张，按原版方法）

| # | 面板 | 数据源（VehicleStatistics） | 形状 |
|---|---|---|---|
| 1 | 通行能力统计 | `intersectionPhaseCapacity`（剔除黄灯相位） | 相位柱状图（veh/h） |
| 2 | 相位延误统计 | `intersectionPhaseDelayTimeList` 均值 | 相位折线（s） |
| 3 | 路口总延误时间统计 | 相位延误按路口求和 | 路口折线（s） |
| 4 | 断面流量统计 | `transectFlow` | 断面折线（veh/h） |
| 5 | 断面速度统计 | `transectSpeed` | 断面折线（m/s） |
| 6 | 周期-最大排队长度 | `queueDataDtoList` 按选中 `roadNo/laneNo` 每周期取最大 | 周期折线 |
| 7 | 周期-延误指数 | `exitTime` + `delayIndex` 按选中路段车道每周期求和 | 周期折线 |
| 8 | 周期-停车次数 | `stopTimeList` 按选中路段车道每周期计数 | 周期折线 |

`showAll` 只在 GUI 全局 `roadNo>0 && laneNo>0` 时生成 6–8；1–5 在路口集合非空时生成，
无路口时退化为 4/5（都空则弹提示、不写文件）。

### 1.2 结果文件（`path = C:\simfiles\`）

| 文件 | 原版内容 | 主库现状 |
|---|---|---|
| `<millis>-simQueue.csv` | 队列四列；原版实际写 HSSF/BIFF8 字节但扩展名 `.csv` | **已实现**：`src/result.rs` + `src/result_api.rs`，按 B 档裁决写文本 CSV |
| `<millis>-simTrajectory.csv` | `simTime,vehicleId,x,y,z,radian,speed` 文本 CSV | **已实现**：同上 |
| `<millis>-simdelay.csv` | `路段编号,车道编号,时间(s),延迟指数`（原版同样是 HSSF 字节） | **未实现**：缺 `exitTime` / `delayIndex` 统计 |
| `<millis>-simStopTimes.csv` | `路段编号,车道编号,时间(s),停车次数`（原版同样是 HSSF 字节） | **未实现**：缺 `stopTimeList` 统计 |

## 2. 主库现有可同源复用的只读数据（G3 不做主库新统计）

| 来源 | 公开入口 | 可得字段 | 口径 |
|---|---|---|---|
| 结果记账器 | `ResultRecorder::record_step` / `queue_csv_text` / `trajectory_csv_text` | 队列行（时间、路段、车道、排队长度）、轨迹行（每车每步 7 列） | 与 `showSimulationResult` 落盘**同一份字节** |
| 结果协议 | `result_api::dispatch("showSimulationResult", …)` | 成功串 + 文件名规则 | 写盘根由调用方传入；GUI 默认 `DEFAULT_RESULT_DIR` |
| 检测器协议 | `detector_api::dispatch("getSingleDataCaptureInfo", …)` | `edgeId/laneId/vehicleNumber/vehicleAverageSpeed` | 窗口 `[time-interval+1, time]`；均速按车数加权，`roundFloat(…,4)` |
| 路段历史 | `Simulator::edge_time_stats(edge)`（`src/sim/history.rs`） | 时间桶（10 Hz）→ 投放数、驶离通行时间列表、路段均速/均加速度 | 原版 `VehicleStatistics.edgeStatistic` 同源 |
| 帧投影 | `FrameView`（`src/sim/view.rs`） | 车辆、事件、信号、RSU、障碍物、行人、检测点身份 | 只读视图；`view_frame` 不推进 |
| 实时统计 | `Simulator::stats()`（`src/sim/stats.rs`） | 单步诊断计数 | 非 `VehicleStatistics`，不冒充结果指标 |

**缺口（原版 `VehicleStatistics` 有、主库没有）**：
`intersectionPhaseCapacity`、`intersectionPhaseDelayTime(List)`、`transectFlow`、`transectSpeed`、
`edgeLaneDelayTimeList`、`exitTime`、`delayIndex`、`stopTimeList`。
因此原版 1–3、6（除排队长度外）、7、8 与 `-simdelay.csv` / `-simStopTimes.csv` 在 G3 **不伪造**。

## 3. G3 v1 六类图（本批交付口径）

| # | 图 | 数据来源（同源） | 轴/口径 |
|---|---|---|---|
| 1 | 排队长度 | `ResultRecorder::queue_csv_text` 解析 | x=仿真时刻(s)，y=排队长度(m)；每条路段-车道一条线 |
| 2 | 路段平均速度 | `Simulator::edge_time_stats(edge)` 的 `speed_accel` | x=时间桶/10(s)，y=平均速度(m/s)；每条路段一条线 |
| 3 | 路段投放车辆数 | `edge_time_stats` 的 `entrance_count` | x=时间桶/10(s)，y=该桶投放车辆数；每条路段一条线 |
| 4 | 路段平均行程时间 | `edge_time_stats` 的 `exit_travel` | x=时间桶/10(s)，y=该桶驶离车辆通行时间均值(s)；每条路段一条线 |
| 5 | 断面流量 | `detector_api` 单点窗口 `vehicleNumber` | GUI 每次刷新记一点；`x=查询时刻(s)`，`y=vehicleNumber×3600/interval`(veh/h) |
| 6 | 断面平均速度 | `detector_api` 单点窗口 `vehicleAverageSpeed` | GUI 每次刷新记一点；`x=查询时刻(s)`，`y=均值(m/s)`（`-1` 表示窗口无车） |

- 六类图统一用同一 `ChartData { title, x_label, y_label, series: Vec<ChartSeries> }` 数据形状；
  `egui_plot` 直接画折线；SVG/PNG 由纯 Rust 导出（不引入新依赖）。
- 检测器查询按 `interval = 1` 秒窗口（`time < 1` 时不查询，面板显示「仿真时间 ≥1s 后产生统计」）。
- 结果面板可停靠在右侧；CSV 导出走 `result_api::dispatch`，与 socket `showSimulationResult` 同源；
  轨迹/排队写出文件名沿用 `<millis>-simQueue.csv` / `<millis>-simTrajectory.csv`。
- **非目标（记技术债/已知差异）**：相位通行能力/相位延误/路口总延误/周期延误指数/周期停车次数、
  `-simdelay.csv` / `-simStopTimes.csv`，以及原版跨多次仿真累加的 `simResultDataDtoList`。

## 4. 字段/口径对账结论

- 队列/轨迹：GUI 与 socket 共用 `ResultRecorder` 与 `result_api`，**字节级同源**，测试做固定样例逐字节核对。
- 路段图：直接读 `Simulator` 公开的 `edge_time_stats`，与路段族协议属性同源，不另算。
- 断面图：直接调主库 `detector_api::dispatch`，不重写窗口聚合（尤其不把「按车数加权均速」写成逐秒再平均）。
- 缺失统计：不新增公开 DTO、不改 `VIEW_SCHEMA_VERSION`（无新投影字段 ⇒ 不触发 schema 升级/ADR）。