# `signalized_intersection` 合成路网预注册 v3

- 状态：**Rust-only smoke 待运行**
- 机器校验：`python benchmarks/model_validation/synthetic/v3/check.py --check`
- 版本基线：当前 HEAD（v1/v2 保持只读）
- 关联决策：ADR-46 / T-1219

## 研究问题

v2 只覆盖两个进口各 `volume=30` 的均衡需求。v3 只提高两个进口的需求至
`volume=45`，检验在更高负荷下结构守恒、期末清空和 `setPhaseState` 控制响应方向是否仍成立。

这是需求强度边界实验，不改变路网拓扑、OD、信号周期、控制命令、观测时序或判定阈值。

## 冻结修订

1. 新网络为 `networks/signalized_intersection_high_demand.xml`，仅将两个 `carInput.volume`
   从 30 改为 45。v1/v2 canonical 网络与 profile 不变。
2. 保留 v2 的 420 s 时长、t=100/200 s 控制事件、双组控制前窗口、`r1..r5` Java 独立重复、
   0.1 s post-step 采样和 `require_empty` 期末策略。
3. v3 evaluator 复用 v2 的结构、红停绿行、控制方向和五项完整性门禁，不使用正式结果反选
   需求或放宽阈值。

## 证伪条件

- Rust-only 在正式 profile 中出现未清空、非法 OD、控制窗东西向穿越不归零、控制均速未下降、
  南北服务缺失或恢复窗无东西向恢复，v3 保留为失败证据。
- Java 任一独立重复的完整性失败按既有 `invalid` / `not_supported` 规则记录，不回写 v2。
- 若高需求导致观测窗不足，另立 timing revision，不以正式结果事后延长时长。

## 运行契约

先运行 Rust-only smoke：

```text
python -m benchmarks.model_validation.synthetic.matrix.run --mode smoke --version v3 --profile signalized_intersection --out runs/synthetic_v3_rust_smoke
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v3_rust_smoke
```

只有 smoke 的静态、`traj_diag`、两臂行为和完整性全部通过，才运行显式确认的 Java formal：

```text
python -m benchmarks.model_validation.synthetic.matrix.run --mode formal --version v3 --profile signalized_intersection --confirm-formal --out runs/synthetic_v3_formal --java "D:\\Desktop\\ai-course\\jre\\bin\\java.exe"
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v3_formal
```

`supported` 只适用于该高需求 canonical 网络与冻结时序，表示结构和控制响应方向一致，不表示
两引擎数值等价，也不外推 highM 七项轨迹验收带。
