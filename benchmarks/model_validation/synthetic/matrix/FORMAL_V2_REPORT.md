# 0.7.0 五类合成路网正式矩阵结果

- 模式：`formal`（`formal_matrix: true`）
- 基线 HEAD：`1cbb94e4bfc85fdafc636de9e44ba7729ebda09b`
- 预注册版本：`benchmarks/model_validation/synthetic/v2/`（v1 保持只读）
- 运行时间：2026-12-29T19:07:22Z → 2026-12-29T19:12:53Z
- 总结：PASS；输入前后一致：`True`；总体判定：`supported`

## 汇总

| Profile | Anchor（前 12） | 会话 | 完整性 | 行为/静态 | 判定 |
|---|---|---:|---|---|---|
| `signalized_intersection` | `9cafe4f6d4c9` | 12 | 5/5 | 26/26 | `supported` |

## 会话矩阵与逐车账本摘要

| Profile | 会话 | 状态 | start | 进入/驶出/期末 | OD | 事件 | 相位观察 | 墙钟 s |
|---|---|---|---:|---:|---|---:|---:|---:|
| `signalized_intersection` | `rust__baseline__default` | ok | 1 | 60/60/0 | 1->2=30, 3->4=30 | 0 (ok) | 100 | 3.027 |
| `signalized_intersection` | `rust__control__default` | ok | 1 | 60/60/0 | 1->2=30, 3->4=30 | 2 (ok) | 100 | 3.058 |
| `signalized_intersection` | `java__baseline__r1` | ok | 1 | 48/48/0 | 1->2=24, 3->4=24 | 0 (ok) | 100 | 25.627 |
| `signalized_intersection` | `java__control__r1` | ok | 1 | 75/75/0 | 1->2=34, 3->4=41 | 2 (ok) | 100 | 39.625 |
| `signalized_intersection` | `java__baseline__r2` | ok | 1 | 61/61/0 | 1->2=33, 3->4=28 | 0 (ok) | 100 | 27.621 |
| `signalized_intersection` | `java__control__r2` | ok | 1 | 57/57/0 | 1->2=34, 3->4=23 | 2 (ok) | 100 | 38.671 |
| `signalized_intersection` | `java__baseline__r3` | ok | 1 | 55/55/0 | 1->2=28, 3->4=27 | 0 (ok) | 100 | 25.748 |
| `signalized_intersection` | `java__control__r3` | ok | 1 | 71/71/0 | 1->2=42, 3->4=29 | 2 (ok) | 100 | 38.932 |
| `signalized_intersection` | `java__baseline__r4` | ok | 1 | 64/64/0 | 1->2=38, 3->4=26 | 0 (ok) | 100 | 27.695 |
| `signalized_intersection` | `java__control__r4` | ok | 1 | 64/64/0 | 1->2=31, 3->4=33 | 2 (ok) | 100 | 36.553 |
| `signalized_intersection` | `java__baseline__r5` | ok | 1 | 56/56/0 | 1->2=33, 3->4=23 | 0 (ok) | 100 | 26.604 |
| `signalized_intersection` | `java__control__r5` | ok | 1 | 55/55/0 | 1->2=26, 3->4=29 | 2 (ok) | 100 | 37.672 |

## `traj_diag` 复现与二进制指纹

- `exe`：`85fb64786cd0f99255fd89f195219b4c319e422dc8495576e194a78d36604a16` / 1703936 B
- `traj_exe`：`cf6f25994457b923d704ea839632f599b8371f3779eee42da5cefcd3f4484f64` / 1154048 B
- `jar`：`5dbf6b7a53356fe65c0fcbe6d445ffe4d4067a2e36e4fa0632946e291d305d5d` / 282516117 B
- `java`：`5744c51a1a26ac76a875e4c1032604aeeab21fc8c38ccf241eda1fc36ac2aef9` / 309344 B
- `signalized_intersection` traj_diag：一致（`ba4d501c97225898…` / 864011 B）

## 失败或未运行项

- `signalized_intersection`：失败完整性=无；失败检查=无；未运行 Java/跨引擎检查=0 项

## 范围与边界

- 跨引擎判定只检查结构与控制响应方向，不声称数值等价或 highM 七项验收带。
- highM G1 不在本矩阵运行范围；v1 profile 与采样/验收脚本保持只读未改。
