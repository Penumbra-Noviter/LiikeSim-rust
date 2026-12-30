# `signalized_intersection` 合成路网预注册 v4

- [Rust-only smoke](../matrix/SMOKE_V4_REPORT.md) 已通过，[正式矩阵](../matrix/FORMAL_V4_REPORT.md) 的 12 个会话全部清空，判定为 **`supported`**。
- 机器校验：`python benchmarks/model_validation/synthetic/v4/check.py --check`
- 设计基线为 `23c90b9`，运行使用预注册提交 `57f2f16`。已查看 [v3 正式报告](../matrix/FORMAL_V3_REPORT.md)和 [Rust 预研](../../../../research/signalized-intersection-v4-findings.md)。
- 关联决策：ADR-47 / T-1220

## 研究问题

v3 已覆盖双向均衡高需求 `volume=45/45`。v4 保持两个进口总需求不变，把需求分配改为
road1=`60`、road3=`30`，检验高流量集中在受控东西向时，车辆守恒、期末清空、南北服务和恢复方向是否仍成立。

这是需求分配边界实验，不改变路网拓扑、OD、20 s 相位、控制命令、观测时序或判定阈值。

## 冻结修订

1. 新网络为 `networks/signalized_intersection_asymmetric.xml`，仅将两个 `carInput.volume`
   冻结为 60 和 30。v1/v2/v3 网络与 profile 不变。
2. 保留 v3 的 420 s 时长、t=100/200 s 控制事件、双组控制前窗口、`r1..r5` Java 独立重复、
   0.1 s post-step 采样和 `require_empty` 期末策略。
3. v4 evaluator 复用 v3 的结构、红停绿行、控制方向和五项完整性门禁，不使用正式结果反选
   需求或放宽阈值。

## 证伪条件

- Rust-only 或 formal 任一项若出现未清空、非法 OD、控制窗东西向穿越不归零、控制均速未下降、
  南北服务缺失或恢复窗无东西向恢复，v4 保留失败证据。
- Java 每次实际进入量不要求等于 94，仍按车辆账本、两条 OD、期末清空、控制方向和输入指纹判定。
- 若高流量入口导致观测窗不足，另立 timing revision，不事后延长时长或放宽门禁。

完整性、事件回执或重复集合失效，优先判 `invalid`。完整性通过后，五组行为检查全过判 `supported`，部分通过判 `inconclusive`，全部未过判 `not_supported`。Java 各臂独立启动，重复编号不表示同一车流。

## 运行契约

以下命令记录首次运行方式。复算本机结果只执行 `--verify` 行。重新采样须另选空目录，并先通过 Rust-only smoke。

```text
python -m benchmarks.model_validation.synthetic.matrix.run --mode smoke --version v4 --profile signalized_intersection --out runs/synthetic_v4_rust_smoke
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v4_rust_smoke
```

只有 smoke 的静态、`traj_diag`、两臂行为和完整性全部通过，才运行显式确认的 Java formal：

```text
python -m benchmarks.model_validation.synthetic.matrix.run --mode formal --version v4 --profile signalized_intersection --confirm-formal --out runs/synthetic_v4_formal --java "D:\Desktop\ai-course\jre\bin\java.exe"
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v4_formal
```

`supported` 只适用于该非对称需求 canonical 网络与冻结时序，表示结构和控制响应方向一致，不表示
两引擎数值等价，也不外推 highM 七项轨迹验收带。
