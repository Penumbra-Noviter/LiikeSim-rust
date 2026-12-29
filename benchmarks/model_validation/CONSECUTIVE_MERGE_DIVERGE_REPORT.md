# 连续合流与分流高速合成路网验证（0.7.0 第二类）

- 状态：**PASS**（`python tools/consecutive_merge_diverge_validation.py --with-java --write-report benchmarks/model_validation/CONSECUTIVE_MERGE_DIVERGE_REPORT.md`）
- 路网：`networks/consecutive_merge_diverge_highway.xml`（base64 包装；wrapper SHA-256 `d195c08d323af06773f8eb29253e7dbf15a4e3aeb74f0a46354b521430fbfa9c` / 28192 B；decoded SHA-256 `4b4d42f4cae8a6fdb453cce314312346b6b7a2afd61cba81006dea76f51f56ce` / 21142 B）
- 拓扑：连续合流（node1 road7→road2 lane3 加速车道；node2 road8→road3 lane4 加速车道）与连续分流（node3 road9 从 road3 lane4 分出；node4 road10 从 road5 lane3 分出）
- 运行时：Rust + 原版 Java；单次时长 420 s，采样步长 0.1 s；控制臂在 t=60 s 设 RSU 40 km/h；VSL 区均速窗口 t∈[90,120] s；VSL 区 = road2、road3 全段 + road1/road7/road8 末 100 m

## 静态加载

- 拓扑计数：9 路段 / 18 车道 / 14 连接器 / 4 节点 / 3 需求输入 / 3 车辆路径 / 9 静态路径 / 1 RSU
- 入口：[1, 7, 8]；出口：[6, 9, 10]；加速车道：[{'edge': 2, 'lane': 3}, {'edge': 3, 'lane': 4}]；静态路径份额：{'1': {'6': 50, '9': 25, '10': 25}, '7': {'6': 30, '9': 35, '10': 35}, '8': {'6': 40, '9': 30, '10': 30}}
- 静态检查：PASS

## Rust 可复现

- `traj_diag` 两次 SHA-256：`['2737fc3a26cd815fd16caf2ef30535a4c36b80e704c356b5ee177b03ecba4fa6', '2737fc3a26cd815fd16caf2ef30535a4c36b80e704c356b5ee177b03ecba4fa6']`；字节：[12963472, 12963472]；**一致**

## 车辆守恒与特有行为（协议采样）

| 引擎/臂 | entered | exited | present_end | conservation_ok | origins | exits | OD | invalid_last_edges | 判定 |
|---|---:|---:|---:|---|---|---|---|---|---|
| rust/baseline | 391 | 391 | 0 | True | {'1': 209, '7': 95, '8': 87} | {'6': 162, '9': 102, '10': 127} | {'1->6': 100, '1->9': 52, '1->10': 57, '7->6': 26, '7->9': 26, '7->10': 43, '8->6': 36, '8->9': 24, '8->10': 27} | {} | PASS |
| rust/control | 391 | 391 | 0 | True | {'1': 209, '7': 95, '8': 87} | {'6': 159, '9': 105, '10': 127} | {'1->6': 96, '1->9': 50, '1->10': 63, '7->6': 27, '7->9': 28, '7->10': 40, '8->6': 36, '8->9': 27, '8->10': 24} | {} | PASS |
| java/baseline | 384 | 384 | 0 | True | {'1': 182, '7': 90, '8': 112} | {'6': 188, '9': 66, '10': 130} | {'1->6': 106, '1->9': 22, '1->10': 54, '7->6': 36, '7->9': 16, '7->10': 38, '8->6': 46, '8->9': 28, '8->10': 38} | {} | PASS |
| java/control | 416 | 416 | 0 | True | {'1': 210, '7': 101, '8': 105} | {'6': 203, '9': 77, '10': 136} | {'1->6': 133, '1->9': 16, '1->10': 61, '7->6': 31, '7->9': 23, '7->10': 47, '8->6': 39, '8->9': 38, '8->10': 28} | {} | PASS |

## 控制响应（VSL 区均速，m/s）

| 引擎 | 基线均速 | 控制均速 | 降幅 | 控制窗超限样本比 | 控制路段采样 | 响应判定 |
|---|---:|---:|---:|---:|---|---|
| rust | 21.8347（n=10080） | 17.6689（n=11939） | 4.1658 | 0.8141 | road2+road3 | PASS |
| java | 17.9651（n=13998） | 15.9996（n=14443） | 1.9656 | 0.6725 | road2+road3 | PASS |

## 跨引擎差异（描述性，不声称数值等价）

- 基线：Rust entered=391 / exits={'6': 162, '9': 102, '10': 127} / exit_share={'6': 0.4143, '9': 0.2609, '10': 0.3248}；Java entered=384 / exits={'6': 188, '9': 66, '10': 130} / exit_share={'6': 0.4896, '9': 0.1719, '10': 0.3385}；静态份额 road1=50/25/25、road7=30/35/35、road8=40/30/30（出口 6/9/10），按 Rust 各入口进入数加权的期望出口份额 {'6': 0.4292, '9': 0.2854, '10': 0.2854}。
- 两引擎均满足：入口 {'1': 209, '7': 95, '8': 87} / {'1': 182, '7': 90, '8': 112}、出口 {'6': 162, '9': 102, '10': 127} / {'6': 188, '9': 66, '10': 130}、九条 OD 均命中且守恒闭合。
- 控制响应方向：Rust 降幅 4.1658 m/s，Java 降幅 1.9656 m/s；只比较方向，不比较幅度等价。Java 控制窗超限占比 0.6725，幅度差异与既有 VSL 共享限速主要在自由流分支生效、进出区状态复位及两引擎随机流不配对的边界一致。
- Java 需求与选路随机源未固定，逐车轨迹与 Rust 不配对；差异仅作描述。

## 门禁清单

- `static`: PASS
- `rust_traj_repro`: PASS
- `rust_baseline_characteristic`: PASS
- `rust_control_characteristic`: PASS
- `rust_control_zone_speed_drops`: PASS
- `java_baseline_characteristic`: PASS
- `java_control_characteristic`: PASS
- `java_control_zone_speed_drops`: PASS
- `cross_engine_structure_ok`: PASS
- `rust_zone_spans_both_merge_segments`: PASS
- `java_zone_spans_both_merge_segments`: PASS

## 范围与边界

- 本报告只验证合成样本的加载、守恒、3 入口/3 出口与连续合流/分流特有行为、九条 OD、VSL 控制响应与跨引擎结构/方向；不建立 7 项轨迹验收带，不宣称两引擎数值等价或精度达标。
- 合成路网仅用于 0.7.0 第二类（连续合流与分流）验证；highM 的 7 项验收带只适用于 highM。
- 默认路径（highM G1）不受本路网与验证工具影响：新增验证不进入默认仿真路径。
