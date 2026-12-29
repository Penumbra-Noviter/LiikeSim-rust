# 0.7.0 五类合成路网 Rust-only smoke 结果清单

- 模式：`smoke`（`formal_matrix: false`）
- 基线 HEAD：`1cbb94e4bfc85fdafc636de9e44ba7729ebda09b`
- 预注册版本：`benchmarks/model_validation/synthetic/v2/`（v1 保持只读）
- 运行时间：2026-12-29T19:06:52Z → 2026-12-29T19:06:58Z
- 总结：PASS；输入前后一致：`True`；总体判定：`not-run-rust-smoke`

> [!NOTE]
> 本清单仅覆盖 **Rust-only smoke**（静态校验 + `traj_diag` 2× 复现 + 全部 Rust 臂协议会话）。
> **未启动原版 Java**，未运行 `r1..r5` 重复，不签发 `supported`；正式矩阵须用户明确授权并传 `--mode formal --version v2 --confirm-formal`。

## 汇总

| Profile | Anchor（前 12） | 会话 | 完整性 | 行为/静态 | 判定 |
|---|---|---:|---|---|---|
| `signalized_intersection` | `9cafe4f6d4c9` | 2 | 5/5 | 14/14 | `not-run-rust-smoke` |

## 会话矩阵与逐车账本摘要

| Profile | 会话 | 状态 | start | 进入/驶出/期末 | OD | 事件 | 相位观察 | 墙钟 s |
|---|---|---|---:|---:|---|---:|---:|---:|
| `signalized_intersection` | `rust__baseline__default` | ok | 1 | 60/60/0 | 1->2=30, 3->4=30 | 0 (ok) | 100 | 3.085 |
| `signalized_intersection` | `rust__control__default` | ok | 1 | 60/60/0 | 1->2=30, 3->4=30 | 2 (ok) | 100 | 3.046 |

## `traj_diag` 复现与二进制指纹

- `exe`：`85fb64786cd0f99255fd89f195219b4c319e422dc8495576e194a78d36604a16` / 1703936 B
- `traj_exe`：`cf6f25994457b923d704ea839632f599b8371f3779eee42da5cefcd3f4484f64` / 1154048 B
- `signalized_intersection` traj_diag：一致（`ba4d501c97225898…` / 864011 B）

## 失败或未运行项

- `signalized_intersection`：失败完整性=无；失败检查=无；未运行 Java/跨引擎检查=12 项

## 范围与边界

- 跨引擎判定只检查结构与控制响应方向，不声称数值等价或 highM 七项验收带。
- highM G1 不在本矩阵运行范围；v1 profile 与采样/验收脚本保持只读未改。
