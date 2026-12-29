# 多入口多出口高速合成路网验证（0.7.0 第一类）

- 状态：**PASS**（`python tools/multi_io_validation.py --with-java --write-report benchmarks/model_validation/MULTI_IO_REPORT.md`）
- 路网：`networks/multi_entry_exit_highway.xml`（base64 包装；wrapper SHA-256 `4b9714852fa889363a7ce08138445f96ee9a568f20ebb83cb4db4ed2446d48c7` / 18792 B；decoded SHA-256 `308cc1ba78720e04f8d9e13b038d4269452f398368e794474d85391b232cddff` / 14094 B）
- 运行时：Rust + 原版 Java；单次时长 380 s，采样步长 0.1 s；控制臂在 t=60 s 设 RSU 40 km/h；VSL 区均速窗口 t∈[90,120] s

## 静态加载

- 拓扑：6 路段 / 12 车道 / 9 连接器 / 3 节点 / 2 需求输入 / 4 静态路径 / 1 RSU
- 入口：[1, 5]；出口：[4, 6]；加速车道：[{'edge': 2, 'lane': 3}]；静态路径份额：{'1': {'4': 70, '6': 30}, '5': {'4': 30, '6': 70}}
- 静态检查：PASS

## Rust 可复现

- `traj_diag` 两次 SHA-256：`['fe3fd5074a1520c8a63f860ec24fe25a690bfd1c0323def28c759d4e97b60f95', 'fe3fd5074a1520c8a63f860ec24fe25a690bfd1c0323def28c759d4e97b60f95']`；字节：[7395139, 7395139]；**一致**

## 车辆守恒与特有行为（协议采样）

| 引擎/臂 | entered | exited | present_end | conservation_ok | origins | exits | OD | invalid_last_edges | 判定 |
|---|---:|---:|---:|---|---|---|---|---|---|
| rust/baseline | 284 | 284 | 0 | True | {'1': 189, '5': 95} | {'4': 148, '6': 136} | {'1->4': 120, '1->6': 69, '5->4': 28, '5->6': 67} | {} | PASS |
| rust/control | 284 | 284 | 0 | True | {'1': 189, '5': 95} | {'4': 149, '6': 135} | {'1->4': 126, '1->6': 63, '5->4': 23, '5->6': 72} | {} | PASS |
| java/baseline | 271 | 271 | 0 | True | {'1': 183, '5': 88} | {'4': 159, '6': 112} | {'1->4': 130, '1->6': 53, '5->4': 29, '5->6': 59} | {} | PASS |
| java/control | 280 | 280 | 0 | True | {'1': 196, '5': 84} | {'4': 178, '6': 102} | {'1->4': 148, '1->6': 48, '5->4': 30, '5->6': 54} | {} | PASS |

## 控制响应（VSL 区均速，m/s）

| 引擎 | 基线均速 | 控制均速 | 降幅 | 控制窗超限样本比 | 响应判定 |
|---|---:|---:|---:|---:|---|
| rust | 16.1075（n=4446） | 11.6508（n=5291） | 4.4567 | 0.3593 | PASS |
| java | 17.9877（n=3977） | 16.1159（n=4979） | 1.8718 | 0.7281 | PASS |

## 跨引擎差异（描述性，不声称数值等价）

- 基线：Rust entered=284 / exits={'4': 148, '6': 136} / exit_share={'4': 0.5211, '6': 0.4789}；Java entered=271 / exits={'4': 159, '6': 112} / exit_share={'4': 0.5867, '6': 0.4133}；静态份额配置 road1=70/30、road5=30/70（按各入口进入数加权的 exit6 期望约 43.4%）。
- 两引擎均满足：双方入口 {'1': 189, '5': 95} / {'1': 183, '5': 88}、出口 {'4': 148, '6': 136} / {'4': 159, '6': 112}、四条 OD 均命中且守恒闭合。
- 控制响应方向：Rust 降幅 4.4567 m/s，Java 降幅 1.8718 m/s；只比较方向，不比较幅度等价。Java 控制窗超限占比 0.7281，幅度较小与既有 VSL 共享限速主要在自由流分支生效、进出区状态复位及两引擎随机流不配对的既有边界一致。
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

## 范围与边界

- 本报告只验证合成样本的加载、守恒、双入口/双出口特有行为、VSL 控制响应与跨引擎结构/方向；不建立 7 项轨迹验收带，不宣称两引擎数值等价或精度达标。
- 合成路网仅用于 0.7.0 第一类（多入口多出口高速）验证；highM 的 7 项验收带只适用于 highM。
- 默认路径（highM G1）不受本路网与验证工具影响：新增验证不进入默认仿真路径；staticCarRoutes 选路为原版既有语义补齐（默认路网单静态路径，不消费 RNG）。
