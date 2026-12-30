# 多入口多出口高速 v6 正式矩阵

**判定为 `supported`。** [v6 预注册](../v6/PLAN.md)（摘要 `6b1ccc9d8cf7d3f3d559b9bf4309da1dcfe6d9b601110ae3e56989109ad14cd3`）沿用 v1 网络、需求、380 s 时序、t=60 s `setRsuSpeedLimit(RSU_1, 40)` 与 VSL 区，只新增 `pre=[300,599]`/`zone=[900,1200]` 窗内 VSL 区逐 edge/lane/origin/OD 分组观测、全臂统一 40 km/h 参考超限比，并把 Java 重复改为 5 个独立 JVM 的组级判定。Rust 2 个会话与 Java 10 个会话全部清空（`present_end=0`），五项完整性检查与 13 项行为/静态检查全通过。

## 观测结果（VSL 区内均速与 40 km/h 参考超限比）

| 会话 | 进入量 | pre 均速 (m/s) | zone 均速 (m/s) | control 内降幅 (m/s) | zone 超限比 |
|---|---:|---:|---:|---:|---:|
| Rust baseline | 284 | 19.8932 | 16.1075 | 3.7857 | 0.7620 |
| Rust control | 284 | 19.8932 | 11.6508 | 8.2425 | 0.3593 |
| Java baseline r1 | 280 | 18.2023 | 15.2145 | — | 0.7502 |
| Java control r1 | 265 | 17.3342 | 15.9671 | 1.3671 | 0.8021 |
| Java baseline r2 | 280 | 17.6597 | 15.1883 | — | 0.7313 |
| Java control r2 | 296 | 18.8800 | 13.5384 | 5.3416 | 0.6093 |
| Java baseline r3 | 265 | 18.7951 | 15.3093 | — | 0.7419 |
| Java control r3 | 291 | 19.2512 | 13.3305 | 5.9207 | 0.6160 |
| Java baseline r4 | 244 | 27.9187 | 17.6597 | — | 0.7523 |
| Java control r4 | 283 | 20.6568 | 14.0252 | 6.6316 | 0.7253 |
| Java baseline r5 | 289 | 18.2854 | 19.3262 | — | 0.9138 |
| Java control r5 | 300 | 20.7669 | 14.9773 | 5.7897 | 0.6851 |

## 组级判定

- `java_group_direction`：baseline zone 均速中位数 15.3093 − control 中位数 14.0252 = **1.2840 m/s**，超过预注册的 1 m/s 门槛。
- `java_group_separation`：5 vs 5 精确单侧置换 `p = 0.027778`（≤ 0.05）。
- `java_within_control_drop`：5 个 control 重复的臂内 `pre − zone` 降幅为 1.3671–6.6316 m/s，全部 >1 m/s。
- `java_composition_robust`：按 baseline 的 lane/OD 构成分别标准化 control 后，标准化均速中位数 lane 14.3910、OD 14.7362，均低于 baseline 中位数 15.3093。
- `java_over_limit_response`：baseline 超限比中位数 0.7502、control 0.6851，差 0.0651 ≥ 0.05。
- `java_control_response` 为真；所有会话满足双入口（1/5）、双出口（4/6）、四条 OD 命中与守恒闭合。

## 证据与复核

- 运行时间 2026-12-30T07:18:10Z → 07:59:29Z；基线轨迹与 [Rust 预研](SMOKE_V6_REPORT.md) 一致（7,395,139 B，`fe3fd507…`）。输入前后一致（`inputs_unchanged=true`）。
- 首轮矩阵执行时组级结果合并遗漏 `static`/Rust 检查键导致 `decide` 判 `invalid`；修正矩阵组级记录合并后以 `--resume` 从既有 12 个密封会话离线重算（未重跑 Java），随后 `--verify` 通过（`ok=true`、`archive_only_ok=true`）。
- 原始密封记录保存在本机 `runs/synthetic_v6_formal/`，未纳入 Git；v1–v5 资产保持只读。

```text
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v6_formal
```

`supported` 只适用于该多入口高速 canonical 网络与冻结时序，表示结构与限速响应方向一致，不表示两引擎数值等价，也不外推 highM 七项轨迹验收带。
