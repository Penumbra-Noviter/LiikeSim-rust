# 测试清单（`doc_sync` 机械标记 `test_list`）

> 2026-12-10 自 `CODE_WIKI.md` §9 分卷而来；**本文件由 `python scripts/doc_sync.py --write` 自动重写**，
> 手改会被 `--check` 判漂移。基线与验证命令见 `CODE_WIKI.md` §9。
> **摘要制（2026-12-25 TD-305）**：标记区只存「按源文件测试计数表 + 排序后的『源文件 + 测试名』清单 `sha256` 指纹 + 总数」；
> 逐测试名明细**按需**运行 `python scripts/doc_sync.py --inventory` 输出（不写入文件）。
> 改名/新增/删除/移动测试都会改变指纹（计数表另标出每文件数量），漏同步会被 `--check` 判漂移。
> 测试删改守卫 = `gate.py --fast` 的 `test_names` 段（`tools/test_name_diff.py` 与 `tools/test_name_baseline.json`）；本文件标记区只跟踪源码测试计数摘要与指纹。
> **口径**：标记区末尾「共 **N** 个测试」= 源码 `#[test] fn` 去重后的**独立测试函数数**；
> `cargo test --release` 的 `passed` 是各 target 累计（T-111E 起 `src/main.rs` 不再双写 `mod`、模块测试只编一遍；累计与本文件的独立函数数仍是两套口径，不可直接互等——见 `CODE_WIKI.md` §9）。

### 机械标记：测试清单摘要

<!-- doc_sync:begin test_list -->
摘要：按源文件列出 `#[test]` 计数；逐测试名明细按需运行 `python scripts/doc_sync.py --inventory`（不入库）。
清单指纹（`sha256`，排序后的「源文件 + 测试名」行）：`e4af8b6ffe261dcfd8d48027927e94429aabdd2794c1d3b9e6c3290413725563`。

| 源文件 | 测试数 |
|---|---:|
| `src/attr_query.rs` | 5 |
| `src/bin/common/mod.rs` | 9 |
| `src/bin/parse_diag.rs` | 1 |
| `src/bin/sim_diag.rs` | 1 |
| `src/bin/traj_diag.rs` | 1 |
| `src/command_table.rs` | 1 |
| `src/detector.rs` | 8 |
| `src/detector_api.rs` | 23 |
| `src/geom.rs` | 30 |
| `src/halt.rs` | 6 |
| `src/java_number.rs` | 8 |
| `src/lane_api.rs` | 34 |
| `src/lane_state.rs` | 8 |
| `src/legacy_api.rs` | 10 |
| `src/lib.rs` | 3 |
| `src/main.rs` | 7 |
| `src/network.rs` | 43 |
| `src/network_doc.rs` | 17 |
| `src/network_edit.rs` | 105 |
| `src/network_edit/table_family.rs` | 10 |
| `src/nmv_api.rs` | 15 |
| `src/nmv_path.rs` | 5 |
| `src/nmv_runtime.rs` | 8 |
| `src/obstacle.rs` | 11 |
| `src/obstacle_api.rs` | 44 |
| `src/people.rs` | 6 |
| `src/people_api.rs` | 26 |
| `src/proto_util.rs` | 10 |
| `src/protocol.rs` | 15 |
| `src/queue_stat.rs` | 9 |
| `src/result.rs` | 14 |
| `src/result_api.rs` | 18 |
| `src/result_stats.rs` | 12 |
| `src/road_api.rs` | 49 |
| `src/server.rs` | 49 |
| `src/server_state.rs` | 4 |
| `src/signal.rs` | 50 |
| `src/signal_api.rs` | 39 |
| `src/sim/demand.rs` | 6 |
| `src/sim/lane_change.rs` | 28 |
| `src/sim/protocol.rs` | 1 |
| `src/sim/stats.rs` | 4 |
| `src/sim/tests.rs` | 120 |
| `src/sim/tests/capture_points.rs` | 11 |
| `src/sim/tests/chain.rs` | 2 |
| `src/sim/tests/config.rs` | 12 |
| `src/sim/tests/demand.rs` | 3 |
| `src/sim/tests/halt_counter.rs` | 1 |
| `src/sim/tests/history.rs` | 2 |
| `src/sim/tests/lane_change.rs` | 11 |
| `src/sim/tests/motion.rs` | 3 |
| `src/sim/tests/routing.rs` | 11 |
| `src/sim/tests/vehicle.rs` | 8 |
| `src/sim/tests/zipper.rs` | 15 |
| `src/sim/view.rs` | 1 |
| `src/sim/view/tests.rs` | 42 |
| `src/sim/vsl.rs` | 29 |
| `src/sim/wireless.rs` | 27 |
| `src/sim/wireless_mac/app_tests.rs` | 10 |
| `src/sim/wireless_mac/channel.rs` | 11 |
| `src/sim/wireless_mac/mac_tests.rs` | 15 |
| `src/sim/wireless_mac/tests.rs` | 17 |
| `src/sim_round.rs` | 10 |
| `src/vehicle_api.rs` | 62 |
| `src/vehicle_attrs.rs` | 3 |
| **合计** | **1179** |

共 **1179** 个测试。
<!-- doc_sync:end -->
