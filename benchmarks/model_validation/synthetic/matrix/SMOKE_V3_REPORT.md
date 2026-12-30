# `signalized_intersection` v3 Rust-only smoke

- 预注册：`benchmarks/model_validation/synthetic/v3/`
- 网络：`networks/signalized_intersection_high_demand.xml`，两个进口 `volume=45`
- 运行：Rust baseline/control 各 1 次，`traj_diag` 2 次，420 s
- 结果：**PASS**，`all_ok=true`，五项完整性 5/5，行为/静态 14/14

| 臂 | entered / exited / present_end | OD | 事件 |
|---|---:|---|---:|
| Rust baseline | 99 / 99 / 0 | 1→2=48，3→4=51 | 0 |
| Rust control | 99 / 99 / 0 | 1→2=48，3→4=51 | 2 |

控制窗东西向穿越为 8→0，东西均速为 15.9394→4.4248 m/s，控制臂静止样本为 746，南北穿越为 8→8，恢复窗东西向穿越为 1。输入指纹、封签、车辆账本、相位观察和事件回执均通过。此 smoke 未启动 Java，不能单独签发 `supported`。

复核命令：

```text
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v3_rust_smoke
```
