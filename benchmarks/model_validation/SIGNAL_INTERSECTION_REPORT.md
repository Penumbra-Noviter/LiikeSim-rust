# 单个信号交叉口合成路网验证（0.7.0 第四类）

- 状态：**PASS**（`python tools/signal_intersection_validation.py --with-java --write-report benchmarks/model_validation/SIGNAL_INTERSECTION_REPORT.md`）
- 路网：`networks/signalized_intersection.xml`（base64 包装；wrapper SHA-256 `6c24daca337709bb2e90ef2eec6b2bce859cc43050ef675846e7f640b48039e3` / 9284 B；decoded SHA-256 `13f80e23d2f92166778cac83b78e0a07b676add6315eda7edecab4ad54140895` / 6962 B）
- 拓扑：东西向 road1（进口，1 车道，270 m）→ node1 → road2（出口，1 车道，270 m），南北向 road3（进口，1 车道，250 m）→ node1 → road4（出口，1 车道，250 m）；node1 为信号交叉口（`tl="1"`、`type="signal"`）；连接器 `1:1->2:1`（linkIndex 1，东西直行）与 `3:1->4:1`（linkIndex 2，南北直行）；相位 1 `GR`、相位 2 `RG`，各 20 s、offset 0；无加速车道、无 VSL 控制区
- 运行时：Rust + 原版 Java；单次时长 300 s，采样步长 0.1 s；需求 0–200 s road1/road3 各 volume 30（λ=0.15 辆/s）；控制臂在 t=60 s `setPhaseState(1, 1, "RR")` 把相位 1 改为双红、t=150 s 恢复 `"GR"`；分窗指 `(起,止]`：ew_red_ns_green(25,40] / pre_ew_green(45,60] / control_ew_red(85,100] / control_ns_green(105,120] / recovery_ew_green(165,180]

## 静态加载

- 拓扑计数：4 路段 / 4 车道 / 2 连接器 / 1 节点 / 2 需求输入 / 2 车辆路径 / 2 静态路径 / 1 RSU
- 各路段车道数：{'1': 1, '2': 1, '3': 1, '4': 1}；连接器四元组：[[1, 1, 2, 1], [3, 1, 4, 1]]
- 入口：[1, 3]；出口：[2, 4]；加速车道：[]；静态路径份额：{'1': {'2': 100}, '3': {'4': 100}}
- 信号节点：[1]；相位配置：[[1, 1, 'GR', 2, 20, 0], [1, 2, 'RG', 1, 20, 0]]
- 静态检查：PASS

## Rust 可复现

- `traj_diag` 两次 SHA-256：`['ba4d501c97225898ee1296d2faf3b6778970af0a2c24256dd7eeb36a3b2fda18', 'ba4d501c97225898ee1296d2faf3b6778970af0a2c24256dd7eeb36a3b2fda18']`；字节：[864011, 864011]；**一致**

## 车辆守恒与信号特有行为（协议采样）

| 引擎/臂 | entered | exited | present_end | conservation_ok | origins | exits | OD | invalid_last_edges | 相位轮转 | 红停绿行 | 判定 |
|---|---:|---:|---:|---|---|---|---|---|---|---|---|
| rust/baseline | 60 | 60 | 0 | True | {'1': 30, '3': 30} | {'2': 30, '4': 30} | {'1->2': 30, '3->4': 30} | {} | True | True | PASS |
| rust/control | 60 | 60 | 0 | True | {'1': 30, '3': 30} | {'2': 30, '4': 30} | {'1->2': 30, '3->4': 30} | {} | True | True | PASS |
| java/baseline | 59 | 59 | 0 | True | {'1': 26, '3': 33} | {'2': 26, '4': 33} | {'1->2': 26, '3->4': 33} | {} | True | True | PASS |
| java/control | 49 | 49 | 0 | True | {'1': 27, '3': 22} | {'2': 27, '4': 22} | {'1->2': 27, '3->4': 22} | {} | True | True | PASS |

## 相位轮转（基线观察，`currentPhaseId` 每整秒读取）

- rust/baseline：[[1.0, 20.0, 1], [21.0, 40.0, 2], [41.0, 60.0, 1], [61.0, 80.0, 2], [81.0, 100.0, 1]]
- rust/control：[[1.0, 20.0, 1], [21.0, 40.0, 2], [41.0, 60.0, 1], [61.0, 80.0, 2], [81.0, 100.0, 1]]
- java/baseline：[[1.0, 20.0, 1], [21.0, 40.0, 2], [41.0, 60.0, 1], [61.0, 80.0, 2], [81.0, 100.0, 1]]
- java/control：[[1.0, 20.0, 1], [21.0, 40.0, 2], [41.0, 60.0, 1], [61.0, 80.0, 2], [81.0, 100.0, 1]]

## 控制响应（相位 1 改写为 `RR` 后恢复 `GR`）

| 引擎 | 基线控制窗东西穿越 | 控制臂控制窗东西穿越 | 基线控制窗东西均速 | 控制臂控制窗东西均速 | 控制臂控制窗东西静止样本 | 控制臂恢复窗东西穿越 | 控制臂恢复窗出口样本 |
|---|---:|---:|---:|---:|---:|---:|---:|
| rust | 5 | 0 | 12.4693 | 0.0319 | 750 | 8 | 575 |
| java | 7 | 0 | 24.7407 | 4.8632 | 409 | 9 | 616 |

## 跨引擎差异（描述性，不声称数值等价）

- 基线：Rust entered=60 / exits={'2': 30, '4': 30} / OD={'1->2': 30, '3->4': 30}；Java entered=59 / exits={'2': 26, '4': 33} / OD={'1->2': 26, '3->4': 33}；两引擎均双入口、双出口、两条 OD 命中且守恒闭合。
- 相位轮转：两引擎基线 `currentPhaseId` 均在 t=1–20 / 41–60 / 81–100 为相位 1，t=21–40 / 61–80 为相位 2（20 s 轮转、offset 0）；相位 1 窗东西连接器有穿越且南北为 0、相位 2 窗南北连接器有穿越且东西为 0，红停绿行方向一致。
- 控制响应：Rust 基线/控制臂控制窗东西穿越 5/0，东西均速 12.4693→0.0319 m/s；Java 7/0，均速 24.7407→4.8632 m/s；两引擎方向一致（控制窗东西穿越归零、均速下降、静止样本出现，恢复窗穿越与出口采样恢复），只比较方向与结构，不比较幅度等价。
- 控制臂 entered：Rust 60 / Java 49；Java 需求与选路随机源未固定，逐车流不配对，幅度差异仅作描述；控制臂仅改写相位 1 灯色，相位 2 的南北服务窗两臂方向保持。

## 门禁清单

- `static`: PASS
- `rust_traj_repro`: PASS
- `rust_baseline_characteristic`: PASS
- `rust_baseline_phase_schedule`: PASS
- `rust_baseline_red_stop`: PASS
- `rust_control_characteristic`: PASS
- `rust_control_phase_schedule`: PASS
- `rust_control_red_stop`: PASS
- `rust_control_events`: PASS
- `rust_control_ew_crossing_zero`: PASS
- `rust_control_ew_speed_drops`: PASS
- `rust_recovery_ew_green`: PASS
- `rust_control_ns_served`: PASS
- `rust_pre_window_unchanged`: PASS
- `java_baseline_characteristic`: PASS
- `java_baseline_phase_schedule`: PASS
- `java_baseline_red_stop`: PASS
- `java_control_characteristic`: PASS
- `java_control_phase_schedule`: PASS
- `java_control_red_stop`: PASS
- `java_control_events`: PASS
- `java_control_ew_crossing_zero`: PASS
- `java_control_ew_speed_drops`: PASS
- `java_recovery_ew_green`: PASS
- `java_control_ns_served`: PASS
- `cross_engine_structure_ok`: PASS

## 范围与边界

- 本报告只验证合成样本的加载、守恒、双入口/双出口/双 OD、信号相位轮转与红停绿行特有行为、`setPhaseState` 相位灯色控制响应与跨引擎结构/方向；不建立 7 项轨迹验收带，不宣称两引擎数值等价或精度达标。
- 本路网只含两条冲突直行连接器与单交叉口，不含转向、行人相位与多交叉口协调；无加速车道 ⇒ 无 VSL 控制区，未调用 `setRsuSpeedLimit`。
- 合成路网仅用于 0.7.0 第四类（单个信号交叉口）验证；highM 的 7 项验收带只适用于 highM。
- 默认路径（highM G1）不受本路网与验证工具影响：新增验证不进入默认仿真路径。
