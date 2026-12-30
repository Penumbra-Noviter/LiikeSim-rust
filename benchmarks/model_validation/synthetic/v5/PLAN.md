# `signalized_intersection` 合成路网预注册 v5

- [Rust-only smoke](../matrix/SMOKE_V5_REPORT.md) 已通过，[正式矩阵](../matrix/FORMAL_V5_REPORT.md) 的 12 个会话全部清空，判定为 **`supported`**。
- 机器校验：`python benchmarks/model_validation/synthetic/v5/check.py --check`
- 设计基线为 `5886cae`，运行使用预注册提交 `75d6ae0`。已查看 [v4 正式报告](../matrix/FORMAL_V4_REPORT.md)和 [Rust 预研](../../../../research/signalized-intersection-v5-findings.md)。
- 关联决策：ADR-48 / T-1221

## 研究问题

v2–v4 的恢复窗 `(221,230]` 位于东西向红灯相位（相位 2），控制臂仅凭连接器溢出记录到 1 次东西向穿越，
不能独立证明恢复后东西向绿灯服务恢复；v1 的恢复窗 `(165,180]` 则位于恢复后首个东西向绿灯相位
（相位 1）末段。v5 保持 v4 的非对称需求 `60/30`、420 s 时长、t=100/200 s 控制事件、全部其他窗口与
判定阈值不变，只把恢复窗改回恢复后首个东西向绿灯相位的对应尾段 `(205,220]`，检验修正观测相位后
两引擎的车辆守恒、期末清空、控制方向与恢复方向是否仍成立。

这是恢复窗相位对齐的观测时序修订，不改变路网、需求、拓扑、OD、20 s 相位、控制命令或任何控制响应阈值。

## 冻结修订

1. 复用 `networks/signalized_intersection_asymmetric.xml`（road1=60、road3=30）与 v4 的非对称 profile
   网络、需求、臂、重复数和判定规则；v1/v2/v3 网络与 profile 不变。
2. 仅将 `timing.windows_ticks.recovery_ew_green` 由 `[2211, 2300]` 改为 `[2051, 2200]`：
   恢复时刻 t=200 s 后相位 1 为 201–220 s，v1 的恢复窗为恢复后相位 1 的末 15 s（避开相位起始 4 s），
   对应窗口为 `(205,220]`。其余窗口、420 s 时长、t=100/200 s 控制事件、双组控制前窗口、
   `r1..r5` Java 独立重复、0.1 s post-step 采样和 `require_empty` 期末策略不变。
3. v5 evaluator 复用 v4 的结构、红停绿行、控制方向和五项完整性门禁，不使用正式结果反选窗口或放宽阈值；
   源文件指纹补齐 v2–v4 链式复用的全部判定脚本依赖。

## 证伪条件

- Rust-only 或 formal 任一项若出现未清空、非法 OD、控制窗东西向穿越不归零、控制均速未下降、
  南北服务缺失或对齐后恢复窗无东西向恢复，v5 保留失败证据。
- Java 每次实际进入量不要求等于 94，仍按车辆账本、两条 OD、期末清空、控制方向和输入指纹判定。
- 若对齐恢复窗后观测不足，另立 timing revision，不事后改用 `(221,230]` 或放宽门禁。

完整性、事件回执或重复集合失效，优先判 `invalid`。完整性通过后，五组行为检查全过判 `supported`，部分通过判 `inconclusive`，全部未过判 `not_supported`。Java 各臂独立启动，重复编号不表示同一车流。

## 运行契约

以下命令记录首次运行方式。复算本机结果只执行 `--verify` 行。重新采样须另选空目录，并先通过 Rust-only smoke。

```text
python -m benchmarks.model_validation.synthetic.matrix.run --mode smoke --version v5 --profile signalized_intersection --out runs/synthetic_v5_rust_smoke
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v5_rust_smoke
```

只有 smoke 的静态、`traj_diag`、两臂行为和完整性全部通过，才运行显式确认的 Java formal：

```text
python -m benchmarks.model_validation.synthetic.matrix.run --mode formal --version v5 --profile signalized_intersection --confirm-formal --out runs/synthetic_v5_formal --java "D:\Desktop\ai-course\jre\bin\java.exe"
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v5_formal
```

`supported` 只适用于该非对称需求 canonical 网络与冻结时序，表示结构和控制响应方向一致，不表示
两引擎数值等价，也不外推 highM 七项轨迹验收带。
