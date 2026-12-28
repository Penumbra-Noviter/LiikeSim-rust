# highM 动态限速响应跨引擎对照 v1

**问题**：同一随时间变化的限速序列经同一协议下发时，Java 原版与 Rust 的协议层覆盖和交通速度响应（方向、恢复、档位排序）是否一致。只做响应一致性验证，不评价策略收益、不声称数值等价、不运行 RL、不改默认标定。

本方案、[机器预注册](preregistration.json)与[驱动](run.py)在首个新输入运行前提交。已查看既有 108→60→108 单次探针（[CROSS_ENGINE_REPORT.md](../CROSS_ENGINE_REPORT.md)）与固定档跨引擎结果；本轮的动态序列、重复数与判据在运行前冻结。

## 设计与观测口径

- **路网与输入**：`networks/highM.xml` 包装字节原样，100% 需求（六个 `carInput.volume` 不变），两侧收到同一路网字节。SHA-256 以 `preregistration.json` 为准。
- **驱动**：直连 socket，两侧同一命令序列；每格独立服务进程与工作目录（Java 独立 JVM/端口），0.1 s 步长，首个激活步后设初始 108 km/h，观察 600 s（6000 步）。每 1 s 采样（t=1..600）。分析窗固定为左开右闭五段 W0 (0,120]、W1 (120,240]、W2 (240,360]、W3 (360,480]、W4 (480,600]（每窗 120 个采样）。
- **两臂**：

| 臂 | 各段目标限速 km/h（每段 120 s） | 用途 |
|---|---|---|
| `fixed108` | 108 全程 | 分窗基准（区分时间趋势） |
| `dyn` | 108 → 60 → 108 → 90 → 108 | 动态序列：两次降档、两次恢复 |

- **重复**：每臂 Java 3 次独立重复 r1–r3（仿真随机源不可控，独立 JVM 进程/目录/端口，不与 Rust 同种子配对）；Rust 3 个交互种子 default/7/17（`LS_SEED`，`LS_DEMAND_SEED=default`）。共 2 臂 ×（3+3）= 12 格。
- **协议层**：`setRsuSpeedLimit` 成功串；`getRsuReceivedBsms` 的 `hasTargetSpeedLimit`/`targetSpeedLimitKmh` 与 `hasBroadcast`/`lastBroadcastSpeedLimitKmh`/`lastBroadcastTimeSeconds`。1 s 采样分辨率；延迟 = 窗内首次看到该段目标/广播值的采样时刻减窗起点（沿用既有探针口径）。
- **控制区与速度**：控制区 = 路段 3 整幅 + 路段 2 末 100 m（路段长度取自 XML），剔除 `isTransfer` 连接器样本。速度取 `getAllVehiclesInfo` 的 `speed`（m/s）。窗均速 = 先取每个 1 s 采样点控制区非连接器车辆样本均速，再对窗内采样等权平均（与 `vsl_coverage.summarize` 同口径）。同时记录车步样本数、逐采样 p90/最大均值、超限比（`speed > limit_kmh/3.6 + 0.5 m/s` 的样本占比按采样等权平均）、车道与车型覆盖。
- **辅助**：运行结束查询路段 4 的 `timeExitVehicleTravelTimeList`，记录总记录数与旅行时间和；仅描述，不参与判定。
- **可比/不可比**：目标与广播值及延迟、控制区样本、均速/分布/超限比、车道与车型覆盖可比；种子配对、墙钟/步耗时、未落盘逐车身份、两引擎绝对速度水平不可比。判定只比较同一引擎内的方向/排序/恢复，以及两侧结论是否同向。

## 预先判据

**门禁**（逐格；任一不满足则整矩阵 `invalid`，保留失败证据，仅允许同预注册输入在新目录复跑并披露）：

1. `inputs.json` 指纹与预注册文件、脚本、路网及引擎二进制一致；每格 `run.json` 记录路网与引擎哈希。
2. 每格恰好 600 个采样，t=1..600；仿真时间与 0.1 s 网格差 ≤1e-5 s 且严格递增；每采样 `getEdgeIdList` 非空（未发生场景重置）；初始及每次切换 `setRsuSpeedLimit` 成功。
3. 每个分析窗内所有采样的 `target_kmh` 与 `broadcast_kmh` 均等于该臂该窗调度值；目标与广播首次出现延迟 ≤1.0 s。
4. 每个分析窗内每格控制区车辆样本数 > 0，速度有限；无缺失窗。

**响应指标**（窗均速，单位 km/h；每引擎独立计算，组均值按 3 次重复）：

- `D60 = mean(dyn, W1) − mean(fixed108, W1)`
- `D90 = mean(dyn, W3) − mean(fixed108, W3)`
- `R60 = mean(dyn, W2) − mean(dyn, W1)`（逐格相减后平均，与均值差等价）
- `R90 = mean(dyn, W4) − mean(dyn, W3)`

**引擎通过条件**：`drop60`（D60 < 0）、`drop90`（D90 < 0）、`recovery60`（R60 > 0）、`recovery90`（R90 > 0）、`order`（D60 < D90 < 0）。

**判定**：

- `invalid`：任一门禁失败或存在缺失/失败格。
- `conflict`：D60 / D90 / R60 / R90 任一在两侧方向严格相反（一侧 <0、另一侧 >0）。
- `supported`：两侧均满足全部五项引擎条件（方向、恢复、档位排序一致）。
- `partial`：其余（无相反方向但未全部满足）。

`supported` 只表示该动态序列下的响应方向/排序/恢复一致，不表示数值等价、不证明内部机制相同，不外推到其他路网、需求、限速序列或工程收益。

## 执行与复核

在仓库根使用全新目录（本机原始记录计划放 `runs/dynamic_response_v1/`）：

```powershell
cargo build --release --locked --bin liikesim-rs
python benchmarks/vsl/dynamic_response/run.py runs/dynamic_response_v1 --jobs 3
python benchmarks/vsl/dynamic_response/run.py runs/dynamic_response_v1 --check
```

`run.py` 先写 `inputs.json` 再运行；`--check` 仅复核指纹、逐格样本与汇总文件，不重跑仿真。失败格保留其目录；仅允许同输入在新目录整矩阵或单格复跑并在报告中披露。
