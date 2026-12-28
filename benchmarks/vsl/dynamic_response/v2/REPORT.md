# highM 动态限速响应跨引擎对照 v2

**预注册判定 `supported`。** 将每臂 Java 独立重复从 3 提高到 9（其余调度、窗口、门禁与判据与 [v1](../REPORT.md) 完全相同）后，24 格全部门禁通过；Java 与 Rust 均满足 60/90 km/h 降档、恢复与 D60 < D90 < 0 排序条件。v1 的 `conflict` 保留为历史记录：n=3 时 Java 90 km/h 段无法分辨方向，n=9 后方向转为与 Rust 一致。

[预注册 v2](PREREGISTRATION.md)、[机器预注册](preregistration.json)与[驱动](run.py)在首个新输入运行前提交（`a9c25aa`）。派生数据见 [results.csv](results.csv)、[summary.csv](summary.csv)、[effects.csv](effects.csv)、[verdict.json](verdict.json)；原始逐格记录在本机 `runs/dynamic_response_v2/`（不入库）。

## 方式

- 与 v1 相同：highM 100% 需求、600 s、0.1 s 步长、1 s 采样，两臂 `fixed108` 与 `dyn`（108→60→108→90→108，每段 120 s），五个分析窗 W0–W4。
- 仅改变两处并在运行前冻结：① 每臂 Java 独立重复 r1–r9（Rust 仍 default/7/17，共 24 格）；② Java 经 `benchmarks/experiments/hidden_desktop.py` 在隔离的 Windows 隐藏桌面启动，窗口不出现在前台桌面，jar 字节、JVM 参数、端口与协议不变。
- 启动记录：24/24 首次运行成功（Java 12 格记录一次 `开启仿真失败：null` 后 1.5 s 重试成功，6 格首次成功；均记录在 `run.json`），无失败格、无重跑、无缺失窗。所有 Java 运行 `launch=hidden_desktop`；Rust 6 格结果与 v1 逐值一致（确定性种子复现）。隐藏桌面下 Java 单格墙钟约 155–198 s，Rust 约 5.1–5.4 s，仅记录不作性能比较。

## 结果

各窗组均值（Java n=9，Rust n=3）单位 km/h；完整 [summary.csv](summary.csv)：

| 引擎 | 臂 | W0 108 | W1 60 | W2 108 | W3 90 | W4 108 |
|---|---|---:|---:|---:|---:|---:|
| Java | fixed108 | 100.33 | 98.49 | 99.88 | 99.12 | 97.67 |
| Java | dyn | 101.21 | 84.05 | 97.68 | 96.03 | 99.40 |
| Rust | fixed108 | 97.86 | 101.18 | 89.95 | 91.65 | 95.63 |
| Rust | dyn | 97.86 | 80.82 | 86.25 | 84.23 | 95.20 |

效应（同引擎组均值差，单位 km/h）：

| 引擎 | D60 | D90 | R60 | R90 | drop60 | drop90 | recovery60 | recovery90 | order |
|---|---:|---:|---:|---:|---|---|---|---|---|
| Java | −14.44 | −3.10 | +13.63 | +3.38 | 通过 | 通过 | 通过 | 通过 | 通过 |
| Rust | −20.36 | −7.43 | +5.43 | +10.97 | 通过 | 通过 | 通过 | 通过 | 通过 |

- Java 90 段：D90 约 −3.10（近似 95% 区间 [−6.17, −0.02]），9 个重复中 8 个 dyn W3 低于 fixed108 均值；R90 9 个重复中 8 个为正。v1 同指标为 +0.83（n=3，区间跨 0）。Java 60 段 9/9 重复方向一致（D60 −25.88…−9.85，R60 +3.02…+27.82）；Rust 3/3 种子全部方向一致。
- 两侧均满足预注册全部五项条件，判定 `supported`。`supported` 只表示方向、恢复与档位排序一致，**不表示数值等价**：Java 与 Rust 的 D90、R90 幅度仍不同（−3.10 vs −7.43；+3.38 vs +10.97），固定档绝对速度水平也不同。

## 协议层与辅助观测

- 24 格均 `valid`，每格 600 个采样、t=1..600、时间网格误差 ≤1e-5 s 且严格递增、哨兵每采样非空；所有分析窗两侧 `target_kmh` 与 `broadcast_kmh` 逐采样等于调度值，首次出现延迟最大 1.0 s（1 s 分辨率）。
- 每窗每格控制区样本数 1519–6863；覆盖车道 `2:1,2:2,2:3,3:1,3:2,3:3`，车型仅 `家用小轿车`。
- 超限比组均值：60 段 Java 0.815 / Rust 0.827；90 段 Java 0.668 / Rust 0.424；108 段两侧约 0–0.03。路段 4 出口记录仅描述（Java 各格 331–402 辆），不参与判定。

## 边界

结论仅限 highM 100% 需求、600 s 低需求时段、该 1 s 采样直连驱动与 108→60→108→90→108 序列；不外推到其他路网、需求、调度或工程收益。v1/v2 的 Java 重复环境不同（前台 vs 隐藏桌面），未混合样本；v1 仍为 `conflict`。未恢复 RL，未改默认标定或仿真源码。

## 复现与复核

在仓库根使用全新目录（本机原始记录 `runs/dynamic_response_v2/`）；`--check` 只读复算，不重跑：

```powershell
cargo build --release --locked --bin liikesim-rs
python benchmarks/vsl/dynamic_response/v2/run.py runs/dynamic_response_v2_new --jobs 3
python benchmarks/vsl/dynamic_response/v2/run.py runs/dynamic_response_v2_new --check
```

本机 inputs.json 指纹：v2 预注册 `de4ba69d…`、v2 驱动 `b11d73a1…`、v1 驱动 `9bdcdb0b…`、`server.py` `8cd26479…`、`hidden_desktop.py` `0464246d…`、路网 `a71a9ab5…`、Rust `b2bb4f70…`、jar `5dbf6b7a…`、Java `5744c51a…`。`--check` 通过；受保护源码与 `Cargo.*` 未改（`src/sim.rs` `470fde95…`、`src/sim/demand.rs` `e2838057…`、`src/sim/vsl.rs` `7c90f47b…`、`src/halt.rs` `8449f717…`）。
