# `multi_entry_exit_highway` 合成路网预注册 v6

- 机器校验：`python benchmarks/model_validation/synthetic/v6/check.py --check`
- [Rust-only smoke](../matrix/SMOKE_V6_REPORT.md) 已通过；[正式矩阵](../matrix/FORMAL_V6_REPORT.md) 的 12 个会话全部清空，判定为 **`supported`**。
- 设计依据：[剩余技术债研究方案](../../../../research/remaining-tech-debt-plans-2026-12-30.md)（TD-346）
- 关联：v1 保持只读，不改网络/需求/控制事件；新版只补观测与组级判定

## 研究问题

v1 的 Java r2 跨臂差 0.7943 m/s 未过 1 m/s 门槛。诊断显示控制臂自身降幅 10.2059 m/s，
失败来自基线当次已低速及窗内样本构成变化；v1 没有窗内逐路段/车道/OD 均速与排队，
且基线超限比例因 `limit_ms` 为空结构性记为 0。v6 在保持输入、阈值和旧结论不变的前提下，
补齐窗内分组观测，并把 Java 重复改为独立进程组级分布判定（不按 r 编号配对）。

## 冻结配置

- 网络 `networks/multi_entry_exit_highway.xml`、需求（road1 180、road5 90，0–300 s）、静态路径份额、
  VSL 区、380 s / 0.1 s、t=60 s `setRsuSpeedLimit(RSU_1, 40)` 与 v1 相同；Rust 默认种子仍为确定性对照。
- 观测窗（tick 闭区间）：`pre=[300,599]`（严格排除 tick 600 命令后样本）、`zone=[900,1200]`。
- 所有臂（含 baseline）统一按 `reference_limit_kmh=40.0`（40/3.6 m/s）计算超限比例；
  超限判据 `speed > limit_ms + 0.5`，静止判据 `speed < 0.5`。
- Java 独立进程 `r1..r5`，每臂 5 次，共 10 个 Java 会话 + 2 个 Rust 会话 = `protocol_sessions=12`；
  `reruns=0`；固定跑完计划会话，不按结果提前停止、追加重复或换窗。
- 逐窗观测字段：`run.window_group_stats[window]` 的 `by_edge`/`by_lane`/`by_origin`/`by_od`
  （样本数、占比、均速、超限比、静止样本、`queue_max`、窗内到达与进区到达）；
  `run.zone_arrival_series` 记录车辆首次进区/入网 tick；`vehicle_ledger` 追加 zone/停止字段。
- 判定（invalid 优先；完整性与回执门禁沿用矩阵通用五项）：
  - Rust：`rust_control_zone_speed_drops`（zone 均速下降 > 1 m/s）与两臂特征完整。
  - Java：5 vs 5 组级——`java_group_direction`（zone 中位差 > 1 m/s）、
    `java_group_separation`（精确单侧置换 `p <= 0.05`）、`java_within_control_drop`
    （每个 control 重复 `pre - zone > 1 m/s`）、`java_composition_robust`（按 baseline 的 lane/OD
    构成标准化 control 后仍低于 baseline 中位数）、`java_over_limit_response`（control 超限中位比
    低于 baseline 且差 ≥ 0.05）、`java_control_response`（不得所有 control 无响应）。
  - 完整性/静态失败 → `invalid`；Rust 失败或控制完全无响应 → `not_supported`；
    全部检查通过 → `supported`；其余组级部分失败 → `inconclusive`，并报告逐次降幅、门槛、
    覆盖、守恒、逐组指标。

## 证伪条件

- 任一完整性字段（窗口/分组/账本扩展字段）缺失 → `invalid`；覆盖不足或篡改可被 `--verify` 检出。
- 若 JSON 无重复键、来源哈希漂移、窗口/控制事件/阈值改变，按既有报告边界作废。
- 若所有 Java control 重复响应不足或控制中位数不高于 baseline，判 `not_supported`；不通过追加
  重复或事后改窗挽救。

## 运行契约

```text
python -m benchmarks.model_validation.synthetic.matrix.run --mode smoke --version v6 --profile multi_entry_exit_highway --out runs/synthetic_v6_rust_smoke
python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v6_rust_smoke
```

正式 Java 矩阵需用户明确授权后另跑（`--mode formal --confirm-formal --version v6`），不要自动运行。
结论只适用于该 canonical 网络与冻结时序，只判结构与控制响应方向，不声称数值等价或外推 highM 验收带。
