# 双信号路口走廊验证（0.7.0 第五类）

**PASS** · Rust 与原版 Java。本次分别检验协议协调与 XML 偏移。两引擎采用同一相位时间表验收。

`python tools/signal_corridor_validation.py --with-java --write-report benchmarks/model_validation/SIGNAL_CORRIDOR_REPORT.md`

路网 `networks/signal_corridor.xml`，base64 包装 15228 B，SHA-256 `f3311b64ded9afbfea3a05711dd74e3ca9dafd0c9a19f34ef826aa2b9ead0f72`。解码 11420 B，SHA-256 `8e4872e173012145ee5446270fa2be0d9ba46d4a468095616fb6280ce8cea7a5`。

干线 1→2→3 串联两个路口，中段 420 m。两条支路分别为 4→5 和 6→7。7 段各一条车道，3 个入口在 0–240 s 各设 volume 40，各有一条 100% 静态路径。每组独立运行 360 s，步长 0.1 s。两节点按 GR、RG 两相位交替，每相位 20 s。

## 车辆守恒与逐车配对

| 引擎 | 组别 | 进入 / 驶出 / 期末 | 1→3 / 4→5 / 6→7 | 干线配对数 | 同周期接续 | 中位耗时 (s) |
|---|---|---:|---:|---:|---:|---:|
| rust | baseline | 125 / 125 / 0 | 42 / 35 / 48 | 17 | 0 | 38.20 |
| rust | control | 125 / 125 / 0 | 42 / 35 / 48 | 17 | 11 | 27.10 |
| rust | offset10 | 125 / 125 / 0 | 42 / 35 / 48 | 17 | 6 | 17.10 |
| java | baseline | 128 / 128 / 0 | 40 / 39 / 49 | 27 | 0 | 38.00 |
| java | control | 138 / 138 / 0 | 54 / 45 / 39 | 26 | 12 | 31.05 |
| java | offset10 | 97 / 97 / 0 | 39 / 26 / 32 | 20 | 9 | 17.40 |

全程按车辆 ID 核对三种路径及先后顺序。耗时只取 (80,200] s 进入路段 2 的车辆，从首个路段 2 非连接器样本计到同车首个路段 3 非连接器样本，允许跨过恢复时刻。

## 下游相位协调

baseline 两灯同步。control 在 80 s 步末调用 `setCurrentPhaseId(2, 2)`，将下游支路绿灯从相位起点重新计时。下游干线绿灯随之滞后 20 s。200 s 步末调用 `setCurrentPhaseId(2, 1)` 恢复同步。上游不发命令。

| 引擎 | 组别 | 前半周期 | 后半周期 | 恢复窗 |
|---|---|---|---|---|
| rust | baseline | [17, 16, 0, 0] | [0, 0, 17, 20] | [0, 0, 8, 5] |
| rust | control | [17, 0, 0, 14] | [0, 23, 17, 0] | [0, 0, 8, 8] |
| java | baseline | [25, 17, 0, 0] | [0, 0, 17, 23] | [0, 0, 3, 8] |
| java | control | [23, 0, 0, 12] | [0, 27, 23, 0] | [0, 0, 8, 9] |

每列依次统计上游干线、下游干线、上游支路、下游支路的穿越车次。取驶离连接器后的首个非连接器样本。以 80、120、160 s 为周期起点，分别合计相对时间 (5,20] 和 (25,40] s，避开换相时仍在连接器上的车辆。控制组下游两方向的通行窗口应互换，上游保持原方向。恢复窗 (225,240] s 应仅两条支路通行。

同周期接续要求同一辆车在前窗通过上游、在同一周期的后窗通过下游。基线应为零，协议控制组应有实际接续。偏移对照只描述该数值。

## 两节点相位与偏移对照

逐秒读取 1–240 s 的 currentPhaseId，表中为起始秒→相位。offset10 只将下游两条 signalTiming 的 offset 改为 10 s，无协议写入。

| 引擎 | 组别 | 上游 | 下游 |
|---|---|---|---|
| rust | baseline | 1→1 21→2 41→1 61→2 81→1 101→2 121→1 141→2 161→1 181→2 201→1 221→2 | 1→1 21→2 41→1 61→2 81→1 101→2 121→1 141→2 161→1 181→2 201→1 221→2 |
| rust | control | 1→1 21→2 41→1 61→2 81→1 101→2 121→1 141→2 161→1 181→2 201→1 221→2 | 1→1 21→2 41→1 61→2 101→1 121→2 141→1 161→2 181→1 221→2 |
| rust | offset10 | 1→1 21→2 41→1 61→2 81→1 101→2 121→1 141→2 161→1 181→2 201→1 221→2 | 1→2 11→1 31→2 51→1 71→2 91→1 111→2 131→1 151→2 171→1 191→2 211→1 231→2 |
| java | baseline | 1→1 21→2 41→1 61→2 81→1 101→2 121→1 141→2 161→1 181→2 201→1 221→2 | 1→1 21→2 41→1 61→2 81→1 101→2 121→1 141→2 161→1 181→2 201→1 221→2 |
| java | control | 1→1 21→2 41→1 61→2 81→1 101→2 121→1 141→2 161→1 181→2 201→1 221→2 | 1→1 21→2 41→1 61→2 101→1 121→2 141→1 161→2 181→1 221→2 |
| java | offset10 | 1→1 21→2 41→1 61→2 81→1 101→2 121→1 141→2 161→1 181→2 201→1 221→2 | 1→2 11→1 31→2 51→1 71→2 91→1 111→2 131→1 151→2 171→1 191→2 211→1 231→2 |

两引擎的协议控制均改变下游放行窗口并恢复同步。下游 XML 偏移 10 s 时，两端下游第 1–10 秒均为相位 2，第 11 秒进入相位 1。上游时钟保持不变。

## 复现与判定

Rust 基线两次 traj_diag 的 SHA-256 与字节数为 `['36046bf5ca49efb7263188dc700658b11b3e4ac0b8574c35f5bed224ab6c48ae', '36046bf5ca49efb7263188dc700658b11b3e4ac0b8574c35f5bed224ab6c48ae']`、`[2772575, 2772575]`。

- `static` PASS
- `rust_repro` PASS
- `rust_complete` PASS
- `rust_baseline_routes` PASS
- `rust_baseline_clock` PASS
- `rust_baseline_events` PASS
- `rust_baseline_progression` PASS
- `rust_baseline_recovery` PASS
- `rust_control_routes` PASS
- `rust_control_clock` PASS
- `rust_control_events` PASS
- `rust_control_progression` PASS
- `rust_control_recovery` PASS
- `rust_offset10_routes` PASS
- `rust_offset10_clock` PASS
- `rust_offset10_events` PASS
- `rust_pre_unchanged` PASS
- `java_complete` PASS
- `java_baseline_routes` PASS
- `java_baseline_clock` PASS
- `java_baseline_events` PASS
- `java_baseline_progression` PASS
- `java_baseline_recovery` PASS
- `java_control_routes` PASS
- `java_control_clock` PASS
- `java_control_events` PASS
- `java_control_progression` PASS
- `java_control_recovery` PASS
- `java_offset10_routes` PASS
- `java_offset10_clock` PASS
- `java_offset10_events` PASS

样本只含直行，无 VSL 控制区。Java 需求随机，两组车辆不配对。耗时仅描述本次样本，不据此推断效率增益或数值等价。highM 验收带不适用于本路网。
