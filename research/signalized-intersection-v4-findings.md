# `signalized_intersection` v4 研究发现

## 研究问题

v3 已覆盖双向均衡高需求 `volume=45/45`。下一步可在保持总需求 90 不变的情况下，把需求拆分为 `60/30`，检验控制方向承载更高入口流量时，车辆守恒、期末清空、南北服务和恢复方向是否仍成立。

这是一个单一的需求分配变量。v1、v2、v3 的网络、profile、时序、工具和 formal 证据保持只读。

## 最小 Rust-only 预研

临时网络由 v1 生成器构造，只把两个 `<carInput>` 改为 road1=`volume=60`、road3=`volume=30`。没有修改 worktree 内既有网络或 profile。运行沿用 v3 的 420 s 时长、t=100/200 s `setPhaseState(1,1,"RR"/"GR")` 事件和 v3 观察窗。

| 臂 | entered / exited / present_end | OD | 控制窗东西穿越 | 控制窗东西均速 | 静止样本 | 南北穿越 | 恢复窗东西穿越 |
|---|---:|---|---:|---:|---:|---:|---:|
| baseline | 94 / 94 / 0 | 1→2=64，3→4=30 | 8 | 6.3304 m/s | 0 | 6 | 1 |
| control | 94 / 94 / 0 | 1→2=64，3→4=30 | 0 | 1.6037 m/s | 1522 | 6 | 1 |

`traj_diag` 预研逐字节可复现，两次输出 SHA-256 为 `2c49bc3d3b53423ec5c39acd97867bb58c8a512ca055a00afbba85c4e9cba558`，每次 2,288,600 B。Rust-only 结果显示高流量东西入口的控制响应仍清晰，且两臂均在 420 s 内清空。

## v4 建议设计

1. 新建 `benchmarks/model_validation/synthetic/v4/`，新增 `networks/signalized_intersection_asymmetric.xml`，只冻结 road1=60、road3=30 的需求输入。
2. 复制 v3 的 profile、校验器和 evaluator 为独立 v4 版本。保留 420 s、v3 双组控制前窗口、r1..r5、`require_empty` 以及原有门禁。
3. 先运行 Rust-only smoke。只有静态、`traj_diag`、两臂行为和五项完整性全部通过，才运行显式确认的 Java formal。
4. formal 不要求 Java 每次实际进入量等于 94，仍以逐车账本、两条 OD、期末清空、控制方向和输入指纹判定。

## 证伪条件与风险

- 任一 Rust 臂未清空、OD 不闭合、控制窗东西穿越不归零、均速下降不足、南北服务缺失或恢复窗无东西向恢复，v4 记录失败，不修改 v3。
- Java 高流量入口的随机样本可能跨越窗口或期末未清空。若这是观察时序不足造成的失败，需另立 timing revision，不能事后延长 v4 时长。
- 该版本只回答需求分配边界，不回答非零 offset、不同周期、转向连接器或多路口协调。

## 结论

保持总需求不变、改为 60/30 的非对称需求是 v4 的最小可解释变量。Rust-only 预研已显示其在现有 v3 时序下可清空且控制方向仍然可观测，适合冻结为下一版预注册。
