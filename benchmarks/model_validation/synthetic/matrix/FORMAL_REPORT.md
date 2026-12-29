# 0.7.0 五类合成路网正式矩阵结果

- 模式：`formal`（`formal_matrix: true`）
- 基线 HEAD：`c7e22719c58b9fe7ac479458861acca00fa21c6b`
- 预注册版本：`benchmarks/model_validation/synthetic/v1/`（只读未改）
- 运行时间：2026-12-29T16:00:59Z → 2026-12-29T18:11:44Z（含中断后恢复间隔；各会话墙钟合计 4,864.2 s）
- 本地密封目录：`runs/synthetic_v1_formal/`（未入库）
- 总结：FAIL；输入前后一致：`True`；总体判定：`invalid`
- 离线复核 `--verify`：重算一致（`inputs_ok=true`、`verdicts_match=true`、`integrity_match=true`、`inventory_match=true`、`meta_match=true`），`overall_verdict="invalid"`，退出码 1（因 `all_ok=false`）

> [!NOTE]
> 本报告为经用户明确授权的 **formal 全矩阵**结果：Rust + 原版 Java `r1..r3`（Java 8 `D:\Desktop\ai-course\jre\bin\java.exe`、隐藏桌面、端口 7000）。
> 首次运行在 `signalized_intersection/java__control__r3` 中途被外部终止，留下 35 个已密封单元与 1 个未密封半成品目录（无 `data.json`/`sha256.txt`/`failure.json`）。半成品目录移出至 `runs/synthetic_v1_formal_interrupted/` 后，以 `--resume` 完成剩余 14 个单元；`inputs_unchanged=true`，未重跑任何已密封或带 `failure.json` 的单元（遵守 `reruns=0`；半成品并非密封失败单元，从未产生判定记录，补齐时只运行一次）。

## 汇总

| Profile | Anchor（前 12） | 会话 | 完整性 | 行为/静态 | 判定 |
|---|---|---:|---|---|---|
| `multi_entry_exit_highway` | `0ba6721f9a49` | 8 | 5/5 | 8/9 | `inconclusive` |
| `consecutive_merge_diverge_highway` | `e324e823e36b` | 8 | 5/5 | 11/11 | `supported` |
| `bottleneck_lane_highway` | `9bfb4c347986` | 8 | 5/5 | 22/22 | `supported` |
| `signalized_intersection` | `5d7ae884431e` | 8 | 3/5 | 23/26 | `invalid` |
| `signal_corridor` | `ff0177d8dfa4` | 12 | 5/5 | 30/31 | `inconclusive` |

## 失败项明细

- `multi_entry_exit_highway`（`inconclusive`）：仅 `r2` 的 `java_control_zone_speed_drops` 为 false（判据要求控制臂相对基线均速下降 > 1.0 m/s）：基线 14.9278 → 控制 14.1335 m/s，降幅 0.7943 m/s；`r1` 降幅 12.4318、`r3` 降幅 3.7983，其余 8 项全过。
- `signal_corridor`（`inconclusive`）：仅 `r2` 的 `java_baseline_recovery` 为 false：基线恢复窗 `recovery=[0, 0, 7, 0]`，要求 `[False, False, True, True]`（下游支路方向恢复窗穿越数为 0）；`r1/r3` 该检查通过，其余 30 项全过（含 `offset10` 臂）。
- `signalized_intersection`（`invalid`）：
  - `java__control__r1` 出现 `present_end=1`（进入 69 / 驶出 68），导致整体 `observation_coverage` 与 `vehicle_ledger` 完整性失败（3/5），按预注册优先判 `invalid`；同次运行 `control` 臂 `characteristic_ok=false`，并触发 `java_control_characteristic` 与 `cross_engine_structure_ok` 失败。
  - `java__baseline__r3` 的 `red_stop_ok=false`：`ew_red_ns_green` 窗内东西向进口道停驶样本为 0（期望 >0），其余红停绿行子条件满足；相应 `java_baseline_red_stop` 失败。
  - `java__control__r2` 全项通过；`r2` 的完整性全过。
- `consecutive_merge_diverge_highway` 与 `bottleneck_lane_highway`：`r1/r2/r3` 全部检查与完整性通过，判 `supported`。
- 未运行 Java/跨引擎检查：0 项（44 个协议会话与 5 组 `traj_diag` 2× 复现全部完成，全部 `start_attempts=1`）。

## 会话矩阵与逐车账本摘要

| Profile | 会话 | 状态 | start | 进入/驶出/期末 | OD | 事件 | 相位观察 | 墙钟 s |
|---|---|---|---:|---:|---|---:|---:|---:|
| `multi_entry_exit_highway` | `rust__baseline__default` | ok | 1 | 284/284/0 | 1->4=120, 1->6=69, 5->4=28, 5->6=67 | 0 (ok) | 0 | 4.061 |
| `multi_entry_exit_highway` | `rust__control__default` | ok | 1 | 284/284/0 | 1->4=126, 1->6=63, 5->4=23, 5->6=72 | 1 (ok) | 0 | 3.748 |
| `multi_entry_exit_highway` | `java__baseline__r1` | ok | 1 | 247/247/0 | 1->4=126, 1->6=44, 5->4=23, 5->6=54 | 0 (ok) | 0 | 126.754 |
| `multi_entry_exit_highway` | `java__control__r1` | ok | 1 | 303/303/0 | 1->4=157, 1->6=36, 5->4=34, 5->6=76 | 1 (ok) | 0 | 225.279 |
| `multi_entry_exit_highway` | `java__baseline__r2` | ok | 1 | 305/305/0 | 1->4=149, 1->6=52, 5->4=42, 5->6=62 | 0 (ok) | 0 | 170.424 |
| `multi_entry_exit_highway` | `java__control__r2` | ok | 1 | 279/279/0 | 1->4=134, 1->6=44, 5->4=30, 5->6=71 | 1 (ok) | 0 | 194.658 |
| `multi_entry_exit_highway` | `java__baseline__r3` | ok | 1 | 262/262/0 | 1->4=133, 1->6=40, 5->4=31, 5->6=58 | 0 (ok) | 0 | 140.079 |
| `multi_entry_exit_highway` | `java__control__r3` | ok | 1 | 281/281/0 | 1->4=141, 1->6=49, 5->4=21, 5->6=70 | 1 (ok) | 0 | 161.87 |
| `consecutive_merge_diverge_highway` | `rust__baseline__default` | ok | 1 | 391/391/0 | 1->10=57, 1->6=100, 1->9=52, 7->10=43, 7->6=26, 7->9=26, 8->10=27, 8->6=36, 8->9=24 | 0 (ok) | 0 | 4.9 |
| `consecutive_merge_diverge_highway` | `rust__control__default` | ok | 1 | 391/391/0 | 1->10=63, 1->6=96, 1->9=50, 7->10=40, 7->6=27, 7->9=28, 8->10=24, 8->6=36, 8->9=27 | 1 (ok) | 0 | 5.121 |
| `consecutive_merge_diverge_highway` | `java__baseline__r1` | ok | 1 | 362/362/0 | 1->10=66, 1->6=113, 1->9=18, 7->10=41, 7->6=32, 7->9=15, 8->10=23, 8->6=34, 8->9=20 | 0 (ok) | 0 | 292.574 |
| `consecutive_merge_diverge_highway` | `java__control__r1` | ok | 1 | 386/386/0 | 1->10=67, 1->6=125, 1->9=18, 7->10=43, 7->6=33, 7->9=14, 8->10=24, 8->6=33, 8->9=29 | 1 (ok) | 0 | 538.893 |
| `consecutive_merge_diverge_highway` | `java__baseline__r2` | ok | 1 | 368/368/0 | 1->10=46, 1->6=105, 1->9=17, 7->10=47, 7->6=29, 7->9=20, 8->10=42, 8->6=43, 8->9=19 | 0 (ok) | 0 | 286.308 |
| `consecutive_merge_diverge_highway` | `java__control__r2` | ok | 1 | 413/413/0 | 1->10=58, 1->6=135, 1->9=14, 7->10=48, 7->6=42, 7->9=9, 8->10=47, 8->6=26, 8->9=34 | 1 (ok) | 0 | 660.894 |
| `consecutive_merge_diverge_highway` | `java__baseline__r3` | ok | 1 | 366/366/0 | 1->10=69, 1->6=90, 1->9=21, 7->10=45, 7->6=34, 7->9=21, 8->10=35, 8->6=29, 8->9=22 | 0 (ok) | 0 | 311.349 |
| `consecutive_merge_diverge_highway` | `java__control__r3` | ok | 1 | 407/407/0 | 1->10=66, 1->6=140, 1->9=12, 7->10=51, 7->6=31, 7->9=17, 8->10=30, 8->6=22, 8->9=38 | 1 (ok) | 0 | 664.001 |
| `bottleneck_lane_highway` | `rust__baseline__default` | ok | 1 | 130/130/0 | 1->3=130 | 0 (ok) | 0 | 2.568 |
| `bottleneck_lane_highway` | `rust__closure__default` | ok | 1 | 130/130/0 | 1->3=130 | 2 (ok) | 0 | 2.622 |
| `bottleneck_lane_highway` | `java__baseline__r1` | ok | 1 | 122/122/0 | 1->3=122 | 0 (ok) | 0 | 52.695 |
| `bottleneck_lane_highway` | `java__closure__r1` | ok | 1 | 129/129/0 | 1->3=129 | 2 (ok) | 0 | 60.779 |
| `bottleneck_lane_highway` | `java__baseline__r2` | ok | 1 | 119/119/0 | 1->3=119 | 0 (ok) | 0 | 50.496 |
| `bottleneck_lane_highway` | `java__closure__r2` | ok | 1 | 106/106/0 | 1->3=106 | 2 (ok) | 0 | 51.919 |
| `bottleneck_lane_highway` | `java__baseline__r3` | ok | 1 | 122/122/0 | 1->3=122 | 0 (ok) | 0 | 50.104 |
| `bottleneck_lane_highway` | `java__closure__r3` | ok | 1 | 134/134/0 | 1->3=134 | 2 (ok) | 0 | 57.23 |
| `signalized_intersection` | `rust__baseline__default` | ok | 1 | 60/60/0 | 1->2=30, 3->4=30 | 0 (ok) | 100 | 2.788 |
| `signalized_intersection` | `rust__control__default` | ok | 1 | 60/60/0 | 1->2=30, 3->4=30 | 2 (ok) | 100 | 2.737 |
| `signalized_intersection` | `java__baseline__r1` | ok | 1 | 43/43/0 | 1->2=23, 3->4=20 | 0 (ok) | 100 | 24.412 |
| `signalized_intersection` | `java__control__r1` | ok | 1 | 69/68/1 | 1->2=42, 3->4=26 | 2 (ok) | 100 | 47.543 |
| `signalized_intersection` | `java__baseline__r2` | ok | 1 | 62/62/0 | 1->2=43, 3->4=19 | 0 (ok) | 100 | 32.616 |
| `signalized_intersection` | `java__control__r2` | ok | 1 | 70/70/0 | 1->2=34, 3->4=36 | 2 (ok) | 100 | 47.472 |
| `signalized_intersection` | `java__baseline__r3` | ok | 1 | 60/60/0 | 1->2=32, 3->4=28 | 0 (ok) | 100 | 35.097 |
| `signalized_intersection` | `java__control__r3` | ok | 1 | 59/59/0 | 1->2=24, 3->4=35 | 2 (ok) | 100 | 40.594 |
| `signal_corridor` | `rust__baseline__default` | ok | 1 | 125/125/0 | 1->3=42, 4->5=35, 6->7=48 | 0 (ok) | 480 | 3.201 |
| `signal_corridor` | `rust__control__default` | ok | 1 | 125/125/0 | 1->3=42, 4->5=35, 6->7=48 | 2 (ok) | 480 | 3.261 |
| `signal_corridor` | `rust__offset10__default` | ok | 1 | 125/125/0 | 1->3=42, 4->5=35, 6->7=48 | 0 (ok) | 480 | 2.772 |
| `signal_corridor` | `java__baseline__r1` | ok | 1 | 98/98/0 | 1->3=28, 4->5=40, 6->7=30 | 0 (ok) | 480 | 47.588 |
| `signal_corridor` | `java__control__r1` | ok | 1 | 106/106/0 | 1->3=29, 4->5=35, 6->7=42 | 2 (ok) | 480 | 50.991 |
| `signal_corridor` | `java__offset10__r1` | ok | 1 | 133/133/0 | 1->3=37, 4->5=48, 6->7=48 | 0 (ok) | 480 | 56.342 |
| `signal_corridor` | `java__baseline__r2` | ok | 1 | 121/121/0 | 1->3=43, 4->5=41, 6->7=37 | 0 (ok) | 480 | 59.402 |
| `signal_corridor` | `java__control__r2` | ok | 1 | 125/125/0 | 1->3=43, 4->5=41, 6->7=41 | 2 (ok) | 480 | 61.237 |
| `signal_corridor` | `java__offset10__r2` | ok | 1 | 118/118/0 | 1->3=38, 4->5=41, 6->7=39 | 0 (ok) | 480 | 54.463 |
| `signal_corridor` | `java__baseline__r3` | ok | 1 | 123/123/0 | 1->3=35, 4->5=41, 6->7=47 | 0 (ok) | 480 | 59.053 |
| `signal_corridor` | `java__control__r3` | ok | 1 | 115/115/0 | 1->3=46, 4->5=37, 6->7=32 | 2 (ok) | 480 | 57.293 |
| `signal_corridor` | `java__offset10__r3` | ok | 1 | 116/116/0 | 1->3=40, 4->5=38, 6->7=38 | 0 (ok) | 480 | 55.973 |

## `traj_diag` 复现与二进制指纹

- `exe`：`85fb64786cd0f99255fd89f195219b4c319e422dc8495576e194a78d36604a16` / 1703936 B
- `traj_exe`：`cf6f25994457b923d704ea839632f599b8371f3779eee42da5cefcd3f4484f64` / 1154048 B
- `jar`：`5dbf6b7a53356fe65c0fcbe6d445ffe4d4067a2e36e4fa0632946e291d305d5d` / 282516117 B
- `java`：`5744c51a1a26ac76a875e4c1032604aeeab21fc8c38ccf241eda1fc36ac2aef9` / 309344 B
- `multi_entry_exit_highway` traj_diag：一致（`fe3fd5074a1520c8…` / 7395139 B）
- `consecutive_merge_diverge_highway` traj_diag：一致（`2737fc3a26cd815f…` / 12963472 B）
- `bottleneck_lane_highway` traj_diag：一致（`7395eff6ae4a8249…` / 2247170 B）
- `signalized_intersection` traj_diag：一致（`ba4d501c97225898…` / 864011 B）
- `signal_corridor` traj_diag：一致（`36046bf5ca49efb7…` / 2772575 B）

## 复核与复现命令

- `python -m benchmarks.model_validation.synthetic.matrix.run --mode formal --confirm-formal --out runs/synthetic_v1_formal --java "D:\Desktop\ai-course\jre\bin\java.exe"`（中断后加 `--resume` 补齐剩余单元）
- `python -m benchmarks.model_validation.synthetic.matrix.run --verify runs/synthetic_v1_formal`

## 范围与边界

- 跨引擎判定只检查结构与控制响应方向，不声称数值等价或 highM 七项验收带。
- highM G1 不在本矩阵运行范围；v1 profile 与采样/验收脚本保持只读未改。
- 本报告 FAIL / `invalid` 是预注册判据下的实际结果，未放宽阈值、未重跑任何带 `failure.json` 的单元。
