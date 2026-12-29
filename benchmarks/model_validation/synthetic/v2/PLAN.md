# `signalized_intersection` 合成路网预注册 v2

- 状态：**formal 已运行，`supported`**
- 机器校验：`python benchmarks/model_validation/synthetic/v2/check.py --check`
- 版本基线：`1cbb94e4bfc85fdafc636de9e44ba7729ebda09b`（v1 保持只读）
- 关联决策：ADR-45 / T-1218

## 修订边界

v1 的 formal 结果保持原样。v2 只针对两个已观察到的证据缺口重新冻结时序和采样，不改路网、需求、信号周期、控制命令语义或跨引擎判定方向。

1. 单次时长由 300 s 延长到 420 s，给 Java 随机需求留下更大的期末清空余量。
2. 控制事件由 t=60/150 s 后移到 t=100/200 s。控制前保留两个完整的相位周期，并为每个红灯方向增加第二个 15 s 观测窗。
3. 控制窗改为 `(125,140]`，南北服务窗改为 `(145,160]`，恢复窗改为 `(221,230]`。
4. v2 evaluator 将两个控制前窗口分别合并后判定红停绿行，控制响应与 v1 保持同一方向阈值。Rust 控制前窗口必须逐窗与基线一致。
5. Java 独立重复由 `r1..r3` 增为 `r1..r5`，不使用 Java 结果反选规则或调节参数。

路网文件、需求输入、入口/出口、OD、20 s 相位配置和 v1 工具均不改。v2 使用独立 `check.py`、独立 evaluator 与独立 canonical 摘要。

## 运行契约

- Rust 默认种子运行 baseline/control 各 1 次，`traj_diag` 复现 2 次。
- Java 每个 arm 运行 `r1..r5`，每次新 JVM，首次 `start` 失败时按既有协议最多重试一次。
- 采样仍为 0.1 s，样本在 `simulationStep` 后读取，连接器样本排除 `isTransfer`。
- 五项完整性检查与 v1 相同。formal 需显式传 `--version v2 --confirm-formal`，不得覆盖已有输出目录。

## 判定与边界

v2 的 `supported` 仅表示本路网固定需求、两臂、五次 Java 独立重复在结构、红停绿行和相位控制方向上全部通过。它不表示两引擎数值等价，也不外推 highM 七项轨迹验收带。

复现命令：

```text
python -m benchmarks.model_validation.synthetic.matrix.run --mode smoke --version v2 --profile signalized_intersection --out runs/synthetic_v2_rust_smoke
python -m benchmarks.model_validation.synthetic.matrix.run --mode formal --version v2 --profile signalized_intersection --confirm-formal --out runs/synthetic_v2_formal --java "D:\Desktop\ai-course\jre\bin\java.exe"
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v2_formal
```

证据报告：[Rust-only smoke](../matrix/SMOKE_V2_REPORT.md) 与 [formal](../matrix/FORMAL_V2_REPORT.md)。
