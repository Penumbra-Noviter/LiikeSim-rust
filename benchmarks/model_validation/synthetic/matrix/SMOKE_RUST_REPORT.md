# 0.7.0 五类合成路网 Rust-only smoke 结果清单

- 模式：`smoke`（`formal_matrix: false`）
- 基线 HEAD：`5e302338ea2c9e2ec37e97c4d4fcb9841d0394b3`
- 预注册版本：`benchmarks/model_validation/synthetic/v1/`（只读未改）
- 运行时间：2026-12-29T15:46:23Z → 2026-12-29T15:46:58Z（墙钟总计 35 s；端口 7051）
- 本地密封目录：`runs/synthetic_v1_rust_smoke/`（未入库）
- 总结：PASS；输入前后一致：`True`；复核 `--verify`：`ok=true`（`inputs_ok=true`、`verdicts_match=true`、`integrity_match=true`、`inventory_match=true`、`meta_match=true`）；总体判定：`not-run-rust-smoke`

> [!NOTE]
> 本清单仅覆盖 **Rust-only smoke**（静态校验 + `traj_diag` 2× 复现 + 全部 Rust 臂协议会话）。
> **未启动原版 Java**，未运行 `r1..r3` 重复，不签发 `supported`；正式矩阵须用户明确授权并传 `--mode formal --confirm-formal`（原版 jar 固定端口 7000）。

## 汇总

| Profile | Anchor（前 12） | 会话 | 完整性 | 行为/静态 | 判定 |
|---|---|---:|---|---|---|
| `multi_entry_exit_highway` | `0ba6721f9a49` | 2 | 5/5 | 5/5 | `not-run-rust-smoke` |
| `consecutive_merge_diverge_highway` | `e324e823e36b` | 2 | 5/5 | 6/6 | `not-run-rust-smoke` |
| `bottleneck_lane_highway` | `9bfb4c347986` | 2 | 5/5 | 12/12 | `not-run-rust-smoke` |
| `signalized_intersection` | `5d7ae884431e` | 2 | 5/5 | 14/14 | `not-run-rust-smoke` |
| `signal_corridor` | `ff0177d8dfa4` | 3 | 5/5 | 17/17 | `not-run-rust-smoke` |

## 会话矩阵与逐车账本摘要

| Profile | 会话 | 状态 | start | 进入/驶出/期末 | OD | 事件 | 相位观察 | 墙钟 s |
|---|---|---|---:|---:|---|---:|---:|---:|
| `multi_entry_exit_highway` | `rust__baseline__default` | ok | 1 | 284/284/0 | 1->4=120, 1->6=69, 5->4=28, 5->6=67 | 0 (ok) | 0 | 3.191 |
| `multi_entry_exit_highway` | `rust__control__default` | ok | 1 | 284/284/0 | 1->4=126, 1->6=63, 5->4=23, 5->6=72 | 1 (ok) | 0 | 3.375 |
| `consecutive_merge_diverge_highway` | `rust__baseline__default` | ok | 1 | 391/391/0 | 1->6=100, 1->9=52, 1->10=57, 7->6=26, 7->9=26, 7->10=43, 8->6=36, 8->9=24, 8->10=27 | 0 (ok) | 0 | 3.796 |
| `consecutive_merge_diverge_highway` | `rust__control__default` | ok | 1 | 391/391/0 | 1->6=96, 1->9=50, 1->10=63, 7->6=27, 7->9=28, 7->10=40, 8->6=36, 8->9=27, 8->10=24 | 1 (ok) | 0 | 4.411 |
| `bottleneck_lane_highway` | `rust__baseline__default` | ok | 1 | 130/130/0 | 1->3=130 | 0 (ok) | 0 | 2.632 |
| `bottleneck_lane_highway` | `rust__closure__default` | ok | 1 | 130/130/0 | 1->3=130 | 2 (ok) | 0 | 2.564 |
| `signalized_intersection` | `rust__baseline__default` | ok | 1 | 60/60/0 | 1->2=30, 3->4=30 | 0 (ok) | 100 | 2.448 |
| `signalized_intersection` | `rust__control__default` | ok | 1 | 60/60/0 | 1->2=30, 3->4=30 | 2 (ok) | 100 | 2.505 |
| `signal_corridor` | `rust__baseline__default` | ok | 1 | 125/125/0 | 1->3=42, 4->5=35, 6->7=48 | 0 (ok) | 480 | 2.907 |
| `signal_corridor` | `rust__control__default` | ok | 1 | 125/125/0 | 1->3=42, 4->5=35, 6->7=48 | 2 (ok) | 480 | 2.743 |
| `signal_corridor` | `rust__offset10__default` | ok | 1 | 125/125/0 | 1->3=42, 4->5=35, 6->7=48 | 0 (ok) | 480 | 2.824 |

## `traj_diag` 复现与二进制指纹

- `exe`：`85fb64786cd0f99255fd89f195219b4c319e422dc8495576e194a78d36604a16` / 1,703,936 B
- `traj_exe`：`cf6f25994457b923d704ea839632f599b8371f3779eee42da5cefcd3f4484f64` / 1,154,048 B
- `multi_entry_exit_highway` traj_diag：一致（`fe3fd5074a1520c8…` / 7,395,139 B）
- `consecutive_merge_diverge_highway` traj_diag：一致（`2737fc3a26cd815f…` / 12,963,472 B）
- `bottleneck_lane_highway` traj_diag：一致（`7395eff6ae4a8249…` / 2,247,170 B）
- `signalized_intersection` traj_diag：一致（`ba4d501c97225898…` / 864,011 B）
- `signal_corridor` traj_diag：一致（`36046bf5ca49efb7…` / 2,772,575 B）

## 复核说明与未运行项

- 运行后经独立只读代码复核收紧了 `evidence.py`/`run.py` 的六处校验（重复组失败汇总、独立 `traj_repro` 哈希/字节校验、未注册 OD 拒绝、`lane_events`/`signal_events` 与回执交叉核对、`manifest`/`inventory` 一致性核对、`max_time_error_s ≥ 0` 及 Java 首次失败回复校验、运行后漂移同步标红 `repeat_checks`、`formal` 端口 7000 预检），并用收紧后的 `--verify` 重新通过上述密封目录。
- 未运行 Java/跨引擎检查：`multi_entry_exit_highway` 4 项、`consecutive_merge_diverge_highway` 5 项、`bottleneck_lane_highway` 10 项、`signalized_intersection` 12 项、`signal_corridor` 14 项（合计 45 项）。
- 复现命令：
  - `python -m benchmarks.model_validation.synthetic.matrix.run --mode smoke --out runs/synthetic_v1_rust_smoke --port 7051`
  - `python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v1_rust_smoke`

## 范围与边界

- 跨引擎判定只检查结构与控制响应方向，不声称数值等价或 highM 七项验收带。
- highM G1 不在本矩阵运行范围；v1 profile 与采样/验收脚本保持只读未改。
