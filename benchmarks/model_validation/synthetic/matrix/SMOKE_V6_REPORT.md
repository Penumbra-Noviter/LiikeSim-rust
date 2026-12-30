# 多入口多出口高速 v6 · Rust-only smoke

[预注册 v6](../v6/PLAN.md)（锚点 `6b1ccc9d8cf7d3f3d559b9bf4309da1dcfe6d9b601110ae3e56989109ad14cd3`；基线 `7af0525`）。本清单仅覆盖 Rust-only smoke（静态校验 + `traj_diag` 2× 复现 + baseline/control 两臂），未启动 Java。

| 指标 | baseline | control |
|---|---:|---:|
| 进入 / 驶出 / 期末在网 | 284 / 284 / 0 | 284 / 284 / 0 |
| 四条 OD（1→4 / 1→6 / 5→4 / 5→6） | 120 / 69 / 28 / 67 | 126 / 63 / 23 / 72 |
| pre `[300,599]` 区内均速（m/s） | 19.8932 | 19.8932 |
| zone `[900,1200]` 区内均速（m/s） | 16.1075 | 11.6508 |
| zone 超限比（40 km/h 参考阈值） | 0.7620 | 0.3593 |
| 车辆 zone 样本数 | 4446 | 5291 |

完整性检查 5/5 通过，静态/Rust 行为检查全过；`traj_diag` 两次逐字节一致（7,395,139 B，SHA-256 `fe3fd5074a1520c8a63f860ec24fe25a690bfd1c0323def28c759d4e97b60f95`）。离线 `--verify` 通过。

```text
python -m benchmarks.model_validation.synthetic.matrix.run --mode smoke --version v6 --profile multi_entry_exit_highway --out runs/synthetic_v6_rust_smoke
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v6_rust_smoke
```

正式 Java 矩阵（`r1..r5`）须另行授权；本 smoke 不签发 `supported`，不声称数值等价或 highM 验收带。
