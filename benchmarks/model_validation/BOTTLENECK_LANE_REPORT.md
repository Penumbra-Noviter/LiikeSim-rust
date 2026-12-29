# 瓶颈车道缩减与临时封闭高速合成路网验证（0.7.0 第三类）

- 状态：**PASS**（`python tools/bottleneck_lane_validation.py --with-java --write-report benchmarks/model_validation/BOTTLENECK_LANE_REPORT.md`）
- 路网：`networks/bottleneck_lane_highway.xml`（base64 包装；wrapper SHA-256 `a55f9ddbe6ec6ecb96142b6715c4683d74b1ca469fc20fea3635e2586ac70d3a` / 10684 B；decoded SHA-256 `7a5d86e90eb095847a4c03e6b1e580bc3b30f81b6d3e40c05aace9ca8a79be56` / 8011 B）
- 拓扑：上游 road1（3 车道，300 m）在 node1 缩减为瓶颈 road2（2 车道，250 m）——lane1→lane1、lane2→lane2，lane3 经渐变连接器 `(1,3)->(2,2)` 并入 lane2；下游 road3（2 车道，300 m）为唯一出口；无加速车道、无 VSL 控制区
- 运行时：Rust + 原版 Java；单次时长 300 s，采样步长 0.1 s；需求 0–200 s volume 130（λ=0.65 辆/s）；封闭臂在 t=60 s `setLaneOpen` 关闭 road2 lane1、t=150 s 重开；分窗指 `(起,止]`：pre(30,60] / closure(90,120] / post(180,210]

## 静态加载

- 拓扑计数：3 路段 / 7 车道 / 5 连接器 / 2 节点 / 1 需求输入 / 1 车辆路径 / 1 静态路径 / 1 RSU
- 各路段车道数：{'1': 3, '2': 2, '3': 2}；连接器四元组：[[1, 1, 2, 1], [1, 2, 2, 2], [1, 3, 2, 2], [2, 1, 3, 1], [2, 2, 3, 2]]
- 入口：[1]；出口：[3]；加速车道：[]；静态路径份额：{'1': {'3': 100}}
- 静态检查：PASS

## Rust 可复现

- `traj_diag` 两次 SHA-256：`['7395eff6ae4a8249580f1f512c9a3dd739371745c1f4c93c2f9e2568ad04be31', '7395eff6ae4a8249580f1f512c9a3dd739371745c1f4c93c2f9e2568ad04be31']`；字节：[2247170, 2247170]；**一致**

## 车辆守恒与车道缩减特有行为（协议采样）

| 引擎/臂 | entered | exited | present_end | conservation_ok | origins | exits | OD | invalid_last_edges | lane_drop | taper | closure_events | 判定 |
|---|---:|---:|---:|---|---|---|---|---|---|---|---|---|
| rust/baseline | 130 | 130 | 0 | True | {'1': 130} | {'3': 130} | {'1->3': 130} | {} | True | True | True | PASS |
| rust/closure | 130 | 130 | 0 | True | {'1': 130} | {'3': 130} | {'1->3': 130} | {} | True | True | True | PASS |
| java/baseline | 113 | 113 | 0 | True | {'1': 113} | {'3': 113} | {'1->3': 113} | {} | True | True | True | PASS |
| java/closure | 126 | 126 | 0 | True | {'1': 126} | {'3': 126} | {'1->3': 126} | {} | True | True | True | PASS |

## 车道缩减行为（全期非连接器样本数）

| 引擎/臂 | road1 lane1 | road1 lane2 | road1 lane3 | road2 lane1 | road2 lane2 | road2 lane3 | 渐变 `1:3->2:2` | 非渐变 `1:3->2:1` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| rust/baseline | 5008 | 4601 | 5936 | 3987 | 8383 | 0 | 45 | 0 |
| rust/closure | 6503 | 6227 | 8533 | 3152 | 10011 | 0 | 41 | 0 |
| java/baseline | 4313 | 3850 | 3916 | 3442 | 6795 | 0 | 37 | 0 |
| java/closure | 3119 | 8334 | 10045 | 2855 | 10486 | 0 | 49 | 0 |

## 控制响应（临时封闭：瓶颈 road2 lane1 样本份额与均速，m/s）

| 引擎 | 窗口 | 基线 lane1 份额 | 封闭臂 lane1 份额 | 差值 | 基线 road2 均速 | 封闭臂 road2 均速 |
|---|---|---:|---:|---:|---:|---:|
| rust | pre | 0.2900 | 0.2900 | 0.0000 | 27.5783 | 27.5783 |
| rust | closure | 0.2673 | 0.0557 | 0.2116 | 26.9779 | 23.5028 |
| rust | post | 0.3147 | 0.3756 | -0.0609 | 24.9896 | 24.2774 |
| java | pre | 0.2472 | 0.2556 | -0.0083 | 27.7036 | 25.8981 |
| java | closure | 0.3269 | 0.0357 | 0.2912 | 27.1223 | 22.5387 |
| java | post | 0.4360 | 0.3307 | 0.1053 | 28.6934 | 22.1552 |

- rust 判定：封闭窗基线/封闭臂 lane1 份额 0.2673→0.0557；重开窗封闭臂 lane1 份额 0.3756（基线同窗 0.3147）
- java 判定：封闭窗基线/封闭臂 lane1 份额 0.3269→0.0357；重开窗封闭臂 lane1 份额 0.3307（基线同窗 0.4360）

## 跨引擎差异（描述性，不声称数值等价）

- 基线：Rust entered=130 / exits={'3': 130}；Java entered=113 / exits={'3': 113}；两引擎均单入口 {'1': 130}/{'1': 113}、单出口 {'3': 130}/{'3': 113}、OD {'1->3': 130}/{'1->3': 113} 命中且守恒闭合。
- 车道缩减：Rust/Java 基线均在 road1 lane1/2/3 与 road2 lane1/2 有采样、road2 lane3 为 0；渐变连接器 `1:3->2:2` 均命中且 `1:3->2:1` 为 0。
- 临时封闭：Rust 基线/封闭臂封闭窗 lane1 份额 0.2673/0.0557，重开窗 0.3756；Java 0.3269/0.0357，重开窗 0.3307；两引擎方向一致（封闭窗 lane1 份额下降、重开窗恢复），只比较方向与结构，不比较幅度等价。
- 幅度差异与 Java 需求/选路随机源未固定、逐车流不配对及两引擎封闭车道现有车/连接器过滤语义边界一致；差异仅作描述。

## 门禁清单

- `static`: PASS
- `rust_traj_repro`: PASS
- `rust_baseline_characteristic`: PASS
- `rust_baseline_lane_drop`: PASS
- `rust_baseline_taper_transition`: PASS
- `rust_closure_characteristic`: PASS
- `rust_closure_lane_drop`: PASS
- `rust_closure_taper_transition`: PASS
- `rust_closure_events`: PASS
- `rust_closure_lane_share_drops`: PASS
- `rust_reopen_lane_share_recovers`: PASS
- `rust_pre_window_unchanged`: PASS
- `java_baseline_characteristic`: PASS
- `java_baseline_lane_drop`: PASS
- `java_baseline_taper_transition`: PASS
- `java_closure_characteristic`: PASS
- `java_closure_lane_drop`: PASS
- `java_closure_taper_transition`: PASS
- `java_closure_events`: PASS
- `java_closure_lane_share_drops`: PASS
- `java_reopen_lane_share_recovers`: PASS
- `cross_engine_structure_ok`: PASS

## 范围与边界

- 本报告只验证合成样本的加载、守恒、3→2 车道缩减与渐变合流特有行为、单 OD、`setLaneOpen` 临时封闭响应与跨引擎结构/方向；不建立 7 项轨迹验收带，不宣称两引擎数值等价或精度达标。
- 本路网无加速车道 ⇒ 无 VSL 控制区；未调用 `setRsuSpeedLimit`，VSL 响应不由本报告覆盖。
- 合成路网仅用于 0.7.0 第三类（瓶颈车道缩减或临时封闭）验证；highM 的 7 项验收带只适用于 highM。
- 默认路径（highM G1）不受本路网与验证工具影响：新增验证不进入默认仿真路径。
