# 双路口走廊 v7 · Rust-only smoke

[预注册 v7](../v7/PLAN.md)（锚点 `fecedb1081e9534432a2c3b9bf338abf6f9473617bab1a1244c4036872c5efc4`；基线 `7af0525`）。本清单仅覆盖 Rust-only smoke（静态校验 + `traj_diag` 2× 复现 + baseline/control/offset10 三臂），未启动 Java。

- 三臂均 125 进入 / 125 驶出 / 期末 0；OD 均为 `1->3: 42`、`4->5: 35`、`6->7: 48`。
- 相位观测 10–3600 ticks 完整，静态/路由/时钟/事件/progression/恢复相位与恢复服务检查全过（offset10 含偏移时钟与恢复服务）。
- 逐周期恢复表（Cycle 5–7）状态：baseline/control/offset10 均为 C5 四向 `served`、C6 `4->5 no_demand` 其余 `served`、C7 仅 `2->3 served` 其余 `no_demand`；无 `vehicle_not_released`/`red_crossings_outside_lag`。
- 完整性检查 5/5 通过；`traj_diag` 两次逐字节一致（2,772,575 B，SHA-256 `36046bf5ca49efb7263188dc700658b11b3e4ac0b8574c35f5bed224ab6c48ae`）。离线 `--verify` 通过。

```text
python -m benchmarks.model_validation.synthetic.matrix.run --mode smoke --version v7 --profile signal_corridor --out runs/synthetic_v7_rust_smoke
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v7_rust_smoke
```

正式 Java 矩阵（`r1..r5`，18 会话）须另行授权；本 smoke 不签发 `supported`，不声称数值等价或 highM 验收带。
