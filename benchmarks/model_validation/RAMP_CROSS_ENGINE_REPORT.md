# `ramp_merging` 跨引擎验证正式报告（T-1145 / ADR-37 / 预注册 v2）

- 状态：**正式矩阵已完成（2026-12-27）**；**总体判定：`invalid`**（主需求 `d_critical` 在 `fixed-60` 触发 G4 清空失败，按预注册 §5/§6 判定 invalid，不得据此声称方向/排序结论，不重调参数）。
- 运行方式：`python -m benchmarks.experiments.cli formal --out runs/v040_formal --confirm-formal --resume --jobs 4 --port 7200`（本地原始产物：`runs/v040_formal/manifest.json`、`report.json`、`metrics_by_run.csv`、`runs/` 各 attempt；`runs/` 不入库）。
- **运行前锚定（TD-343）**：v2 预注册文件规范化 SHA-256 `eab4031c2bff3d1824692e8c03885266095d1cf9414a7201c8f248be23477693`；canonical JSON SHA-256 `3d202404b2cd5e8f97af74287a8a1c20b02471ae5df791d390fd04e5508a329a`；git blob `ff18a87a840059e03bf637b2820a61260b94e8b1`（锚定于 HEAD `78ae33d`）。运行后重读哈希一致（`preregistration_unchanged=True`），运行前后 v2 未改。
- **执行概况**：9 个 cell（3 需求 × 3 臂）×（Rust 3 种子 + Java 9 重复）+ 1 个 G7 复跑 = 109 任务，全部最终有效（109/109 valid；Rust 28、Java 81 条最新有效记录）。执行中发生两轮基础设施失败并保留旧 attempt：① 并行 Java 首启 `start` 无等待重试连续失败（16 任务）→ 修复 `b7206cd`（重试前等待 1.5 s、指标 O(n) 优化、按 cell 整单元续跑）；② 共享端口变体 jar 相对路径导致 Java 子进程找不到 jar（45 任务）→ 修复 `ec1a0b4`/`cc01e15`（`_jars/` 按端口共享 + 绝对路径）。累计 280 个 attempt，最新有效 109 个，168 条旧/失败记录保留为 superseded（不丢弃失败证据）；117 份逐 attempt 变体 jar 副本（约 31GB，可由原始 jar 重建）已清理，共享 `_jars/` 保留 4 份。
- **门禁结果（G1–G8）**：G1=True、G2=True、G3=True、**G4=False**、G5=True、G6=True、G7=True（Rust 确定性逐位一致）、G8=True。`D_valid = ["d_low","d_high"]`；`d_critical` 被排除（primary=true）。
- **G4 失败原因（预注册直接结果）**：`d_critical` 的 `end_policy=require_empty`，在 `fixed-60` 臂期末未清空——Rust 3 种子 `default/7/17` 均剩 5 辆（入口出口和 151/152/151 vs road3 出口 147，road2 出口 149），Java `r7` 剩 1 辆（出口和 159 vs 158，road2 159）。其余 8 个 cell 与 `d_critical` 的 fixed-108/fixed-90 均满足 G4。按 v2 预注册 §5/§6：主需求任一 gate 失败 ⇒ 总体 `invalid`，且不再执行方向/排序分支；`invalid` 表示数据/控制条件未全部满足，不得作结论。后续若需可用结论，须另立预注册版本（如调整 critical 定义/end_policy 或延长该臂窗口），不得在本版事后修改口径或调参。
- **结果边界**：`invalid`；不声称两引擎数值等价、精度达标或 7 项轨迹带；AE/Δ/相对 AE 仅作描述性报告；采样代理只报告、Rust-only 诊断不进入跨引擎比较；不改默认标定、`LS_*`、`Cargo.*` 与 highM G1。
- 下列为 CLI 生成的完整报告（含门禁、pairs 明细、cell 效应表、可比/不可比字段清单、失败/重跑与账本截面）。

---

# 跨引擎验证报告（ramp_merging）
- 生成时间: 2026-12-27T15:06:54Z
- 实验指纹 SHA-256: `adb9e17dbc8112fcc9bf57815b53f6fd8feb6dbf2f6c7434631ea80b43d6f9b0`
- profile SHA-256: `bfdba86e40beca251a28548f55bee57ba678f22d28de359d931a00757d5b9bcb`
- 预注册 SHA-256: `3d202404b2cd5e8f97af74287a8a1c20b02471ae5df791d390fd04e5508a329a`
- 网络 wrapper SHA-256: `0fd3859a0bbdabd83477a4ba82b8cbbcbc98caf4292b0d517bdb1be652474bff`
- 网络 decoded SHA-256: `c797a8832b0d7359343ca0eb07ae20c95270f814857ce1903989a3575b248c87`
- 引擎指纹 rust: `["b2bb4f7095ee25775a2414d589aa2e9111a0089f1df32ffcc966e8246bb89cbd"]`
- 引擎指纹 java: `["5dbf6b7a53356fe65c0fcbe6d445ffe4d4067a2e36e4fa0632946e291d305d5d"]`

## 总体判定
**verdict: invalid**
边界声明:
- supported 仅表示 D_valid 需求上三档固定限速的方向与排序在两引擎一致；不表示数值等价、精度达标或 7 项轨迹验收
- 绝对误差（AE/Δ/相对 AE）只作描述性报告，不进入通过/不通过判定
- 采样代理指标不参与裁决；Rust-only 诊断不进入跨引擎比较或差值表
- 不因任何判定结果重调默认标定参数（调参须另立 ADR 并由用户授权）

## 被排除需求（显著标注）
- **排除 d_critical**（primary=true）: G4 [rust/d_critical/fixed-60/default] require_empty 但期末剩余车辆 5 != 0; G4 [rust/d_critical/fixed-60/default] 入口出口和 151 != 出口路 3 出口数 147; G4 [rust/d_critical/fixed-60/default] 路段 2 出口数 149 != N=147; G4 [rust/d_critical/fixed-60/7] require_empty 但期末剩余车辆 5 != 0; G4 [rust/d_critical/fixed-60/7] 入口出口和 152 != 出口路 3 出口数 147; G4 [rust/d_critical/fixed-60/7] 路段 2 出口数 149 != N=147; G4 [rust/d_critical/fixed-60/17] require_empty 但期末剩余车辆 5 != 0; G4 [rust/d_critical/fixed-60/17] 入口出口和 151 != 出口路 3 出口数 147; G4 [rust/d_critical/fixed-60/17] 路段 2 出口数 149 != N=147; G4 [java/d_critical/fixed-60/r7] require_empty 但期末剩余车辆 1 != 0; G4 [java/d_critical/fixed-60/r7] 入口出口和 159 != 出口路 3 出口数 158; G4 [java/d_critical/fixed-60/r7] 路段 2 出口数 159 != N=158
- D_valid: ["d_low", "d_high"]

## 门禁结果（G1–G8）
| gate | ok | scope | failures |
|---|---|---|---|
| G1 | true | global | 无 |
| G2 | true | per_demand | 无 |
| G3 | true | per_run | 无 |
| G4 | false | per_run | G4 [rust/d_critical/fixed-60/default] require_empty 但期末剩余车辆 5 != 0; G4 [rust/d_critical/fixed-60/default] 入口出口和 151 != 出口路 3 出口数 147; G4 [rust/d_critical/fixed-60/default] 路段 2 出口数 149 != N=147; G4 [rust/d_critical/fixed-60/7] require_empty 但期末剩余车辆 5 != 0; G4 [rust/d_critical/fixed-60/7] 入口出口和 152 != 出口路 3 出口数 147; G4 [rust/d_critical/fixed-60/7] 路段 2 出口数 149 != N=147; G4 [rust/d_critical/fixed-60/17] require_empty 但期末剩余车辆 5 != 0; G4 [rust/d_critical/fixed-60/17] 入口出口和 151 != 出口路 3 出口数 147; G4 [rust/d_critical/fixed-60/17] 路段 2 出口数 149 != N=147; G4 [java/d_critical/fixed-60/r7] require_empty 但期末剩余车辆 1 != 0; G4 [java/d_critical/fixed-60/r7] 入口出口和 159 != 出口路 3 出口数 158; G4 [java/d_critical/fixed-60/r7] 路段 2 出口数 159 != N=158 |
| G5 | true | per_demand | 无 |
| G6 | true | global | 无 |
| G7 | true | global | 无 |
| G8 | true | global | 无 |
- overall_invalid: true
- invalid_reasons: ["G4 [rust/d_critical/fixed-60/default] require_empty 但期末剩余车辆 5 != 0", "G4 [rust/d_critical/fixed-60/default] 入口出口和 151 != 出口路 3 出口数 147", "G4 [rust/d_critical/fixed-60/default] 路段 2 出口数 149 != N=147", "G4 [rust/d_critical/fixed-60/7] require_empty 但期末剩余车辆 5 != 0", "G4 [rust/d_critical/fixed-60/7] 入口出口和 152 != 出口路 3 出口数 147", "G4 [rust/d_critical/fixed-60/7] 路段 2 出口数 149 != N=147", "G4 [rust/d_critical/fixed-60/17] require_empty 但期末剩余车辆 5 != 0", "G4 [rust/d_critical/fixed-60/17] 入口出口和 151 != 出口路 3 出口数 147", "G4 [rust/d_critical/fixed-60/17] 路段 2 出口数 149 != N=147", "G4 [java/d_critical/fixed-60/r7] require_empty 但期末剩余车辆 1 != 0", "G4 [java/d_critical/fixed-60/r7] 入口出口和 159 != 出口路 3 出口数 158", "G4 [java/d_critical/fixed-60/r7] 路段 2 出口数 159 != N=158"]

## 需求级方向/排序分类
| demand | direction | ranking |
|---|---|---|
| d_low | direction_partial_match | rank_partial_match |
| d_high | direction_partial_match | rank_partial_match |

## 两两方向/排序 pairs 明细（主指标进入裁决；次级指标仅描述）
| demand | metric | pair | rust_effect | java_effect | relation | in_verdict | rust_diffs | java_CI95 |
|---|---|---|---|---|---|---|---|---|
| d_low | mean_network_edge_travel_time_s | [108.0, 90.0] | v1_faster | undetermined | unresolved | true | [-1.0146067415730329, -1.623595505617974, -1.5247191011235959] | [-0.982633, 0.00479844] |
| d_low | mean_network_edge_travel_time_s | [108.0, 60.0] | v1_faster | v1_faster | match | true | [-3.4123595505617974, -4.54943820224719, -3.7764044943820245] | [-2.27572, -1.13308] |
| d_low | mean_network_edge_travel_time_s | [90.0, 60.0] | v1_faster | v1_faster | match | true | [-2.3977528089887645, -2.925842696629216, -2.2516853932584286] | [-1.69012, -0.740847] |
| d_low | zone_mean_speed_ms | [108.0, 90.0] | v2_faster | undetermined | unresolved | false | [2.2743269291489625, 3.0640706035998235, 2.8534718667591292] | [-0.179721, 2.1756] |
| d_low | zone_mean_speed_ms | [108.0, 60.0] | v2_faster | v2_faster | match | false | [6.052910841526412, 7.109161060266615, 5.790440757125271] | [1.9265, 4.24669] |
| d_low | zone_mean_speed_ms | [90.0, 60.0] | v2_faster | v2_faster | match | false | [3.7785839123774494, 4.045090456666792, 2.936968890366142] | [1.25408, 2.92322] |
| d_critical | mean_network_edge_travel_time_s | [108.0, 90.0] | v1_faster | undetermined | unresolved | true | [-0.4164473684210499, -2.4921052631578924, -1.2848684210526322] | [-0.939046, 0.708064] |
| d_critical | mean_network_edge_travel_time_s | [108.0, 60.0] | v1_faster | v1_faster | match | true | [-6.639536340852132, -6.281023988542778, -5.6904493376297935] | [-4.58484, -2.57026] |
| d_critical | mean_network_edge_travel_time_s | [90.0, 60.0] | v1_faster | v1_faster | match | true | [-6.223088972431082, -3.7889187253848853, -4.405580916577161] | [-4.5328, -2.39131] |
| d_critical | zone_mean_speed_ms | [108.0, 90.0] | v2_faster | undetermined | unresolved | false | [0.1762208163912522, 2.114439350804499, 1.0174028541014923] | [-1.09886, 1.22528] |
| d_critical | zone_mean_speed_ms | [108.0, 60.0] | v2_faster | v2_faster | match | false | [4.302259699897826, 4.174457723095987, 3.984776243385639] | [2.61356, 4.91124] |
| d_critical | zone_mean_speed_ms | [90.0, 60.0] | v2_faster | v2_faster | match | false | [4.126038883506574, 2.0600183722914878, 2.9673733892841465] | [2.44126, 4.95712] |
| d_high | mean_network_edge_travel_time_s | [108.0, 90.0] | v1_faster | undetermined | unresolved | true | [-1.3912668638626329, -1.7363852813852816, -1.8805750609801208] | [-2.05702, 0.127292] |
| d_high | mean_network_edge_travel_time_s | [108.0, 60.0] | v1_faster | v1_faster | match | true | [-6.132719466726925, -6.081298975286309, -5.447729379054678] | [-4.56231, -1.99167] |
| d_high | mean_network_edge_travel_time_s | [90.0, 60.0] | v1_faster | v1_faster | match | true | [-4.7414526028642925, -4.344913693901027, -3.5671543180745573] | [-3.64693, -0.977324] |
| d_high | zone_mean_speed_ms | [108.0, 90.0] | v2_faster | undetermined | unresolved | false | [1.083979882150377, 1.355922927843002, 1.3893843303345594] | [-0.24222, 2.74213] |
| d_high | zone_mean_speed_ms | [108.0, 60.0] | v2_faster | v2_faster | match | false | [4.190553429238403, 4.086283809688341, 3.4869918536795623] | [1.86437, 4.83178] |
| d_high | zone_mean_speed_ms | [90.0, 60.0] | v2_faster | v2_faster | match | false | [3.1065735470880256, 2.730360881845339, 2.097607523345003] | [0.635147, 3.56109] |

## 单元绝对误差与原始样本统计（AE/Δ 只作描述，不进入判定）
| demand | arm | limit_kmh | rust_n | rust_mean | rust_min | rust_max | java_n | java_mean | java_sd | java_95%_CI | AE | delta | relative_AE_pct |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| d_low | fixed-108 | 108 | 3 | 14.2307 | 14.0034 | 14.4584 | 9 | 13.8124 | 0.585918 | [13.362, 14.2627] | 0.418346 | 0.418346 | 3.02878 |
| d_low | fixed-90 | 90 | 3 | 15.6184 | 15.018 | 15.9831 | 9 | 14.3013 | 0.358599 | [14.0256, 14.5769] | 1.31707 | 1.31707 | 9.20945 |
| d_low | fixed-60 | 60 | 3 | 18.1434 | 17.4157 | 18.7798 | 9 | 15.5168 | 0.556874 | [15.0887, 15.9448] | 2.62668 | 2.62668 | 16.928 |
| d_critical | fixed-108 | 108 | 3 | 19.7412 | 19.4421 | 19.9224 | 9 | 16.9504 | 0.720185 | [16.3968, 17.504] | 2.79083 | 2.79083 | 16.4647 |
| d_critical | fixed-90 | 90 | 3 | 21.139 | 20.3388 | 21.9342 | 9 | 17.0659 | 0.90995 | [16.3664, 17.7653] | 4.07315 | 4.07315 | 23.8672 |
| d_critical | fixed-60 | 60 | 3 | 25.9449 | 25.5497 | 26.5619 | 9 | 20.5279 | 1.20038 | [19.6053, 21.4506] | 5.41695 | 5.41695 | 26.3882 |
| d_high | fixed-108 | 108 | 3 | 20.4431 | 19.8503 | 21.4446 | 9 | 17.3104 | 1.02224 | [16.5246, 18.0961] | 3.13275 | 3.13275 | 18.0975 |
| d_high | fixed-90 | 90 | 3 | 22.1125 | 21.2416 | 23.3252 | 9 | 18.2753 | 1.1567 | [17.3861, 19.1644] | 3.83729 | 3.83729 | 20.9972 |
| d_high | fixed-60 | 60 | 3 | 26.3304 | 25.983 | 26.8923 | 9 | 20.5874 | 1.48192 | [19.4483, 21.7265] | 5.743 | 5.743 | 27.8958 |

## 可比/不可比字段清单（主判定 vs 采样代理 vs Rust-only vs 派生/secondary）
### 主判定（可比，进入裁决）
| id | category | in_verdict | formula | source |
|---|---|---|---|---|
| vehicle_injection_count | primary | true | 观测期注入车辆唯一 ID 计数（0.1 s getAllVehiclesInfo 采样去重） | protocol |
| vehicle_exit_count | primary | true | 观测期出口路段离网车数（timeExitVehicleTravelTimeList 记录数） | protocol |
| vehicle_conservation | primary | true | entered + present_start == exits + present_end（同一采样账本） | protocol |
| mean_vehicles_in_network | primary | true | vehicle_seconds / observation_duration_s（0.1 s 采样在网车辆计数积分） | protocol |
| time_weighted_mean_speed_ms | primary | true | sum(speed(v,t)*dt) / sum(dt)（非连接器样本，全网/控制区/路段分层） | protocol |
| mean_network_edge_travel_time_s | primary | true | observe_edges 的 timeExitVehicleTravelTimeList 时长和 / exit_road 出口数 | protocol |

### 采样代理（只报告，不参与裁决）
| id | category | in_verdict | formula | source |
|---|---|---|---|---|
| queue_length | proxy | false | 同一采样算法从 getAllVehiclesInfo 计算：停止车辆样本/位置排序，阈值冻结在 profile | protocol |
| stop_events | proxy | false | 0.1 s 采样 speed < profile.stop_threshold_ms 的进入/持续停车事件计数 | protocol |
| sampled_lane_changes | proxy | false | 同 edge 相邻采样 laneId 变化的车辆计数（漏短时/连接器换道） | protocol |
| vsl_zone_impact | proxy | false | setRsuSpeedLimit 成功 + 几何控制区样本数/均速/超限占比；RSU 半径不是控制区 | protocol |

### Rust-only 诊断（不可比，不进入跨引擎差值表）
| id | category | in_verdict | formula | source |
|---|---|---|---|---|
| entry_wait_deferred | rust_only | false | deferred_total / 入口等待时间（Java 无 deferred 读面） | rust_internal |
| internal_queue | rust_only | false | Rust SimStats 内部 queue_stat（不跨引擎） | rust_internal |
| lc_start_counts | rust_only | false | Rust SimStats lc_start_* 换道开始计数（不等于采样换道） | rust_internal |
| vsl_latch | rust_only | false | Rust vsl_trace latched 状态与 apply/clear 诊断（Java 无对应读面） | rust_internal |

### 派生/次要指标（不可比，不进入裁决；v2 secondary）
| id | category | in_verdict | formula | source |
|---|---|---|---|---|
| zone_mean_speed_ms | secondary | false | 预注册 v1/v2 1.0 s 网格 ticks 11..1801 step 10 的控制区非连接器样本均速 Σspeed/Σcounts（zone 谓词按 profile.network.vsl_zone）；与 dev_prestudy_v2.json 的 0.1 s 口径不同；不进入裁决 | protocol |

## 失败与重跑记录
失败运行:
| run_id | engine | demand | arm | seed | repeat | status | errors |
|---|---|---|---|---|---|---|---|
| unavailable | unavailable | unavailable | unavailable | unavailable | unavailable | unavailable | unavailable |
重跑/复现记录:
| run_id | engine | demand | arm | seed | repeat | rerun | superseded | status |
|---|---|---|---|---|---|---|---|---|
| rust-ramp_merging-d_low-fixed-108-seed-default | rust | d_low | fixed-108 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_low-fixed-108-seed-7 | rust | d_low | fixed-108 | 7 | unavailable | false | true | valid |
| rust-ramp_merging-d_low-fixed-108-seed-17 | rust | d_low | fixed-108 | 17 | unavailable | false | true | valid |
| java-ramp_merging-d_low-fixed-108-seed-default-r1 | java | d_low | fixed-108 | unavailable | r1 | false | true | valid |
| java-ramp_merging-d_low-fixed-108-seed-default-r2 | java | d_low | fixed-108 | unavailable | r2 | false | true | valid |
| java-ramp_merging-d_low-fixed-108-seed-default-r3 | java | d_low | fixed-108 | unavailable | r3 | false | true | valid |
| java-ramp_merging-d_low-fixed-108-seed-default-r4 | java | d_low | fixed-108 | unavailable | r4 | false | true | valid |
| java-ramp_merging-d_low-fixed-108-seed-default-r5 | java | d_low | fixed-108 | unavailable | r5 | false | true | valid |
| java-ramp_merging-d_low-fixed-108-seed-default-r6 | java | d_low | fixed-108 | unavailable | r6 | false | true | valid |
| java-ramp_merging-d_low-fixed-108-seed-default-r7 | java | d_low | fixed-108 | unavailable | r7 | false | true | valid |
| java-ramp_merging-d_low-fixed-108-seed-default-r8 | java | d_low | fixed-108 | unavailable | r8 | false | true | failed |
| java-ramp_merging-d_low-fixed-108-seed-default-r9 | java | d_low | fixed-108 | unavailable | r9 | false | true | failed |
| rust-ramp_merging-d_low-fixed-90-seed-default | rust | d_low | fixed-90 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_low-fixed-90-seed-7 | rust | d_low | fixed-90 | 7 | unavailable | false | true | valid |
| rust-ramp_merging-d_low-fixed-90-seed-17 | rust | d_low | fixed-90 | 17 | unavailable | false | true | valid |
| java-ramp_merging-d_low-fixed-90-seed-default-r1 | java | d_low | fixed-90 | unavailable | r1 | false | true | valid |
| java-ramp_merging-d_low-fixed-90-seed-default-r2 | java | d_low | fixed-90 | unavailable | r2 | false | true | valid |
| java-ramp_merging-d_low-fixed-90-seed-default-r3 | java | d_low | fixed-90 | unavailable | r3 | false | true | valid |
| java-ramp_merging-d_low-fixed-90-seed-default-r4 | java | d_low | fixed-90 | unavailable | r4 | false | true | valid |
| java-ramp_merging-d_low-fixed-90-seed-default-r5 | java | d_low | fixed-90 | unavailable | r5 | false | true | valid |
| java-ramp_merging-d_low-fixed-90-seed-default-r6 | java | d_low | fixed-90 | unavailable | r6 | false | true | valid |
| java-ramp_merging-d_low-fixed-90-seed-default-r7 | java | d_low | fixed-90 | unavailable | r7 | false | true | valid |
| java-ramp_merging-d_low-fixed-90-seed-default-r8 | java | d_low | fixed-90 | unavailable | r8 | false | true | failed |
| java-ramp_merging-d_low-fixed-90-seed-default-r9 | java | d_low | fixed-90 | unavailable | r9 | false | true | valid |
| rust-ramp_merging-d_low-fixed-60-seed-default | rust | d_low | fixed-60 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_low-fixed-60-seed-7 | rust | d_low | fixed-60 | 7 | unavailable | false | true | valid |
| rust-ramp_merging-d_low-fixed-60-seed-17 | rust | d_low | fixed-60 | 17 | unavailable | false | true | valid |
| java-ramp_merging-d_low-fixed-60-seed-default-r1 | java | d_low | fixed-60 | unavailable | r1 | false | true | valid |
| java-ramp_merging-d_low-fixed-60-seed-default-r2 | java | d_low | fixed-60 | unavailable | r2 | false | true | valid |
| java-ramp_merging-d_low-fixed-60-seed-default-r3 | java | d_low | fixed-60 | unavailable | r3 | false | true | failed |
| java-ramp_merging-d_low-fixed-60-seed-default-r4 | java | d_low | fixed-60 | unavailable | r4 | false | true | valid |
| java-ramp_merging-d_low-fixed-60-seed-default-r5 | java | d_low | fixed-60 | unavailable | r5 | false | true | valid |
| java-ramp_merging-d_low-fixed-60-seed-default-r6 | java | d_low | fixed-60 | unavailable | r6 | false | true | valid |
| java-ramp_merging-d_low-fixed-60-seed-default-r7 | java | d_low | fixed-60 | unavailable | r7 | false | true | failed |
| java-ramp_merging-d_low-fixed-60-seed-default-r8 | java | d_low | fixed-60 | unavailable | r8 | false | true | failed |
| java-ramp_merging-d_low-fixed-60-seed-default-r9 | java | d_low | fixed-60 | unavailable | r9 | false | true | valid |
| rust-ramp_merging-d_critical-fixed-108-seed-default | rust | d_critical | fixed-108 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-108-seed-default | rust | d_critical | fixed-108 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-108-seed-default | rust | d_critical | fixed-108 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-108-seed-7 | rust | d_critical | fixed-108 | 7 | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-108-seed-7 | rust | d_critical | fixed-108 | 7 | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-108-seed-7 | rust | d_critical | fixed-108 | 7 | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-108-seed-17 | rust | d_critical | fixed-108 | 17 | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-108-seed-17 | rust | d_critical | fixed-108 | 17 | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-108-seed-17 | rust | d_critical | fixed-108 | 17 | unavailable | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r1 | java | d_critical | fixed-108 | unavailable | r1 | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r1 | java | d_critical | fixed-108 | unavailable | r1 | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r1 | java | d_critical | fixed-108 | unavailable | r1 | false | true | failed |
| java-ramp_merging-d_critical-fixed-108-seed-default-r2 | java | d_critical | fixed-108 | unavailable | r2 | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r2 | java | d_critical | fixed-108 | unavailable | r2 | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r2 | java | d_critical | fixed-108 | unavailable | r2 | false | true | failed |
| java-ramp_merging-d_critical-fixed-108-seed-default-r3 | java | d_critical | fixed-108 | unavailable | r3 | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r3 | java | d_critical | fixed-108 | unavailable | r3 | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r3 | java | d_critical | fixed-108 | unavailable | r3 | false | true | failed |
| java-ramp_merging-d_critical-fixed-108-seed-default-r4 | java | d_critical | fixed-108 | unavailable | r4 | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r4 | java | d_critical | fixed-108 | unavailable | r4 | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r4 | java | d_critical | fixed-108 | unavailable | r4 | false | true | failed |
| java-ramp_merging-d_critical-fixed-108-seed-default-r5 | java | d_critical | fixed-108 | unavailable | r5 | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r5 | java | d_critical | fixed-108 | unavailable | r5 | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r5 | java | d_critical | fixed-108 | unavailable | r5 | false | true | failed |
| java-ramp_merging-d_critical-fixed-108-seed-default-r6 | java | d_critical | fixed-108 | unavailable | r6 | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r6 | java | d_critical | fixed-108 | unavailable | r6 | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r6 | java | d_critical | fixed-108 | unavailable | r6 | false | true | failed |
| java-ramp_merging-d_critical-fixed-108-seed-default-r7 | java | d_critical | fixed-108 | unavailable | r7 | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r7 | java | d_critical | fixed-108 | unavailable | r7 | false | true | failed |
| java-ramp_merging-d_critical-fixed-108-seed-default-r8 | java | d_critical | fixed-108 | unavailable | r8 | false | true | failed |
| java-ramp_merging-d_critical-fixed-108-seed-default-r8 | java | d_critical | fixed-108 | unavailable | r8 | false | true | failed |
| java-ramp_merging-d_critical-fixed-108-seed-default-r9 | java | d_critical | fixed-108 | unavailable | r9 | false | true | valid |
| java-ramp_merging-d_critical-fixed-108-seed-default-r9 | java | d_critical | fixed-108 | unavailable | r9 | false | true | failed |
| rust-ramp_merging-d_critical-fixed-90-seed-default | rust | d_critical | fixed-90 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-90-seed-default | rust | d_critical | fixed-90 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-90-seed-default | rust | d_critical | fixed-90 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-90-seed-7 | rust | d_critical | fixed-90 | 7 | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-90-seed-7 | rust | d_critical | fixed-90 | 7 | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-90-seed-17 | rust | d_critical | fixed-90 | 17 | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-90-seed-17 | rust | d_critical | fixed-90 | 17 | unavailable | false | true | valid |
| java-ramp_merging-d_critical-fixed-90-seed-default-r1 | java | d_critical | fixed-90 | unavailable | r1 | false | true | valid |
| java-ramp_merging-d_critical-fixed-90-seed-default-r1 | java | d_critical | fixed-90 | unavailable | r1 | false | true | failed |
| java-ramp_merging-d_critical-fixed-90-seed-default-r2 | java | d_critical | fixed-90 | unavailable | r2 | false | true | valid |
| java-ramp_merging-d_critical-fixed-90-seed-default-r2 | java | d_critical | fixed-90 | unavailable | r2 | false | true | failed |
| java-ramp_merging-d_critical-fixed-90-seed-default-r3 | java | d_critical | fixed-90 | unavailable | r3 | false | true | valid |
| java-ramp_merging-d_critical-fixed-90-seed-default-r3 | java | d_critical | fixed-90 | unavailable | r3 | false | true | failed |
| java-ramp_merging-d_critical-fixed-90-seed-default-r4 | java | d_critical | fixed-90 | unavailable | r4 | false | true | failed |
| java-ramp_merging-d_critical-fixed-90-seed-default-r4 | java | d_critical | fixed-90 | unavailable | r4 | false | true | failed |
| java-ramp_merging-d_critical-fixed-90-seed-default-r5 | java | d_critical | fixed-90 | unavailable | r5 | false | true | valid |
| java-ramp_merging-d_critical-fixed-90-seed-default-r5 | java | d_critical | fixed-90 | unavailable | r5 | false | true | failed |
| java-ramp_merging-d_critical-fixed-90-seed-default-r6 | java | d_critical | fixed-90 | unavailable | r6 | false | true | valid |
| java-ramp_merging-d_critical-fixed-90-seed-default-r6 | java | d_critical | fixed-90 | unavailable | r6 | false | true | failed |
| java-ramp_merging-d_critical-fixed-90-seed-default-r7 | java | d_critical | fixed-90 | unavailable | r7 | false | true | failed |
| java-ramp_merging-d_critical-fixed-90-seed-default-r7 | java | d_critical | fixed-90 | unavailable | r7 | false | true | failed |
| java-ramp_merging-d_critical-fixed-90-seed-default-r8 | java | d_critical | fixed-90 | unavailable | r8 | false | true | valid |
| java-ramp_merging-d_critical-fixed-90-seed-default-r8 | java | d_critical | fixed-90 | unavailable | r8 | false | true | failed |
| java-ramp_merging-d_critical-fixed-90-seed-default-r9 | java | d_critical | fixed-90 | unavailable | r9 | false | true | valid |
| java-ramp_merging-d_critical-fixed-90-seed-default-r9 | java | d_critical | fixed-90 | unavailable | r9 | false | true | failed |
| rust-ramp_merging-d_critical-fixed-60-seed-default | rust | d_critical | fixed-60 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-60-seed-default | rust | d_critical | fixed-60 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-60-seed-7 | rust | d_critical | fixed-60 | 7 | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-60-seed-7 | rust | d_critical | fixed-60 | 7 | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-60-seed-17 | rust | d_critical | fixed-60 | 17 | unavailable | false | true | valid |
| rust-ramp_merging-d_critical-fixed-60-seed-17 | rust | d_critical | fixed-60 | 17 | unavailable | false | true | valid |
| java-ramp_merging-d_critical-fixed-60-seed-default-r1 | java | d_critical | fixed-60 | unavailable | r1 | false | true | valid |
| java-ramp_merging-d_critical-fixed-60-seed-default-r1 | java | d_critical | fixed-60 | unavailable | r1 | false | true | failed |
| java-ramp_merging-d_critical-fixed-60-seed-default-r2 | java | d_critical | fixed-60 | unavailable | r2 | false | true | valid |
| java-ramp_merging-d_critical-fixed-60-seed-default-r2 | java | d_critical | fixed-60 | unavailable | r2 | false | true | failed |
| java-ramp_merging-d_critical-fixed-60-seed-default-r3 | java | d_critical | fixed-60 | unavailable | r3 | false | true | valid |
| java-ramp_merging-d_critical-fixed-60-seed-default-r3 | java | d_critical | fixed-60 | unavailable | r3 | false | true | failed |
| java-ramp_merging-d_critical-fixed-60-seed-default-r4 | java | d_critical | fixed-60 | unavailable | r4 | false | true | valid |
| java-ramp_merging-d_critical-fixed-60-seed-default-r4 | java | d_critical | fixed-60 | unavailable | r4 | false | true | failed |
| java-ramp_merging-d_critical-fixed-60-seed-default-r5 | java | d_critical | fixed-60 | unavailable | r5 | false | true | valid |
| java-ramp_merging-d_critical-fixed-60-seed-default-r5 | java | d_critical | fixed-60 | unavailable | r5 | false | true | failed |
| java-ramp_merging-d_critical-fixed-60-seed-default-r6 | java | d_critical | fixed-60 | unavailable | r6 | false | true | valid |
| java-ramp_merging-d_critical-fixed-60-seed-default-r6 | java | d_critical | fixed-60 | unavailable | r6 | false | true | failed |
| java-ramp_merging-d_critical-fixed-60-seed-default-r7 | java | d_critical | fixed-60 | unavailable | r7 | false | true | valid |
| java-ramp_merging-d_critical-fixed-60-seed-default-r7 | java | d_critical | fixed-60 | unavailable | r7 | false | true | failed |
| java-ramp_merging-d_critical-fixed-60-seed-default-r8 | java | d_critical | fixed-60 | unavailable | r8 | false | true | valid |
| java-ramp_merging-d_critical-fixed-60-seed-default-r8 | java | d_critical | fixed-60 | unavailable | r8 | false | true | failed |
| java-ramp_merging-d_critical-fixed-60-seed-default-r9 | java | d_critical | fixed-60 | unavailable | r9 | false | true | failed |
| java-ramp_merging-d_critical-fixed-60-seed-default-r9 | java | d_critical | fixed-60 | unavailable | r9 | false | true | failed |
| rust-ramp_merging-d_high-fixed-108-seed-default | rust | d_high | fixed-108 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_high-fixed-108-seed-default | rust | d_high | fixed-108 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_high-fixed-108-seed-7 | rust | d_high | fixed-108 | 7 | unavailable | false | true | valid |
| rust-ramp_merging-d_high-fixed-108-seed-7 | rust | d_high | fixed-108 | 7 | unavailable | false | true | valid |
| rust-ramp_merging-d_high-fixed-108-seed-17 | rust | d_high | fixed-108 | 17 | unavailable | false | true | valid |
| rust-ramp_merging-d_high-fixed-108-seed-17 | rust | d_high | fixed-108 | 17 | unavailable | false | true | valid |
| java-ramp_merging-d_high-fixed-108-seed-default-r1 | java | d_high | fixed-108 | unavailable | r1 | false | true | valid |
| java-ramp_merging-d_high-fixed-108-seed-default-r1 | java | d_high | fixed-108 | unavailable | r1 | false | true | failed |
| java-ramp_merging-d_high-fixed-108-seed-default-r2 | java | d_high | fixed-108 | unavailable | r2 | false | true | valid |
| java-ramp_merging-d_high-fixed-108-seed-default-r2 | java | d_high | fixed-108 | unavailable | r2 | false | true | failed |
| java-ramp_merging-d_high-fixed-108-seed-default-r3 | java | d_high | fixed-108 | unavailable | r3 | false | true | failed |
| java-ramp_merging-d_high-fixed-108-seed-default-r3 | java | d_high | fixed-108 | unavailable | r3 | false | true | failed |
| java-ramp_merging-d_high-fixed-108-seed-default-r4 | java | d_high | fixed-108 | unavailable | r4 | false | true | failed |
| java-ramp_merging-d_high-fixed-108-seed-default-r4 | java | d_high | fixed-108 | unavailable | r4 | false | true | failed |
| java-ramp_merging-d_high-fixed-108-seed-default-r5 | java | d_high | fixed-108 | unavailable | r5 | false | true | failed |
| java-ramp_merging-d_high-fixed-108-seed-default-r5 | java | d_high | fixed-108 | unavailable | r5 | false | true | failed |
| java-ramp_merging-d_high-fixed-108-seed-default-r6 | java | d_high | fixed-108 | unavailable | r6 | false | true | valid |
| java-ramp_merging-d_high-fixed-108-seed-default-r6 | java | d_high | fixed-108 | unavailable | r6 | false | true | failed |
| java-ramp_merging-d_high-fixed-108-seed-default-r7 | java | d_high | fixed-108 | unavailable | r7 | false | true | failed |
| java-ramp_merging-d_high-fixed-108-seed-default-r7 | java | d_high | fixed-108 | unavailable | r7 | false | true | failed |
| java-ramp_merging-d_high-fixed-108-seed-default-r8 | java | d_high | fixed-108 | unavailable | r8 | false | true | valid |
| java-ramp_merging-d_high-fixed-108-seed-default-r8 | java | d_high | fixed-108 | unavailable | r8 | false | true | failed |
| java-ramp_merging-d_high-fixed-108-seed-default-r9 | java | d_high | fixed-108 | unavailable | r9 | false | true | valid |
| java-ramp_merging-d_high-fixed-108-seed-default-r9 | java | d_high | fixed-108 | unavailable | r9 | false | true | failed |
| rust-ramp_merging-d_high-fixed-60-seed-default | rust | d_high | fixed-60 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_high-fixed-60-seed-default | rust | d_high | fixed-60 | default | unavailable | false | true | valid |
| rust-ramp_merging-d_high-fixed-60-seed-7 | rust | d_high | fixed-60 | 7 | unavailable | false | true | valid |
| rust-ramp_merging-d_high-fixed-60-seed-7 | rust | d_high | fixed-60 | 7 | unavailable | false | true | valid |
| rust-ramp_merging-d_high-fixed-60-seed-17 | rust | d_high | fixed-60 | 17 | unavailable | false | true | valid |
| rust-ramp_merging-d_high-fixed-60-seed-17 | rust | d_high | fixed-60 | 17 | unavailable | false | true | valid |
| java-ramp_merging-d_high-fixed-60-seed-default-r1 | java | d_high | fixed-60 | unavailable | r1 | false | true | valid |
| java-ramp_merging-d_high-fixed-60-seed-default-r1 | java | d_high | fixed-60 | unavailable | r1 | false | true | failed |
| java-ramp_merging-d_high-fixed-60-seed-default-r2 | java | d_high | fixed-60 | unavailable | r2 | false | true | valid |
| java-ramp_merging-d_high-fixed-60-seed-default-r2 | java | d_high | fixed-60 | unavailable | r2 | false | true | failed |
| java-ramp_merging-d_high-fixed-60-seed-default-r3 | java | d_high | fixed-60 | unavailable | r3 | false | true | valid |
| java-ramp_merging-d_high-fixed-60-seed-default-r3 | java | d_high | fixed-60 | unavailable | r3 | false | true | failed |
| java-ramp_merging-d_high-fixed-60-seed-default-r4 | java | d_high | fixed-60 | unavailable | r4 | false | true | valid |
| java-ramp_merging-d_high-fixed-60-seed-default-r4 | java | d_high | fixed-60 | unavailable | r4 | false | true | failed |
| java-ramp_merging-d_high-fixed-60-seed-default-r5 | java | d_high | fixed-60 | unavailable | r5 | false | true | failed |
| java-ramp_merging-d_high-fixed-60-seed-default-r5 | java | d_high | fixed-60 | unavailable | r5 | false | true | failed |
| java-ramp_merging-d_high-fixed-60-seed-default-r6 | java | d_high | fixed-60 | unavailable | r6 | false | true | valid |
| java-ramp_merging-d_high-fixed-60-seed-default-r6 | java | d_high | fixed-60 | unavailable | r6 | false | true | failed |
| java-ramp_merging-d_high-fixed-60-seed-default-r7 | java | d_high | fixed-60 | unavailable | r7 | false | true | valid |
| java-ramp_merging-d_high-fixed-60-seed-default-r7 | java | d_high | fixed-60 | unavailable | r7 | false | true | failed |
| java-ramp_merging-d_high-fixed-60-seed-default-r8 | java | d_high | fixed-60 | unavailable | r8 | false | true | valid |
| java-ramp_merging-d_high-fixed-60-seed-default-r8 | java | d_high | fixed-60 | unavailable | r8 | false | true | failed |
| java-ramp_merging-d_high-fixed-60-seed-default-r9 | java | d_high | fixed-60 | unavailable | r9 | false | true | failed |
| java-ramp_merging-d_high-fixed-60-seed-default-r9 | java | d_high | fixed-60 | unavailable | r9 | false | true | failed |
| rust-ramp_merging-d_critical-fixed-108-seed-default-repro | rust | d_critical | fixed-108 | default | unavailable | true | false | valid |
| rust-ramp_merging-d_critical-fixed-108-seed-default-repro | rust | d_critical | fixed-108 | default | unavailable | true | true | valid |
| rust-ramp_merging-d_critical-fixed-108-seed-default-repro | rust | d_critical | fixed-108 | default | unavailable | true | true | valid |

## 账本与截断信息
| engine | demand | arm | seed/repeat | entered | present_start | exits | present_end | remaining_end | truncated | conservation_ok | last_exit_tick | per_window_exits |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| rust | d_low | fixed-108 | default | 89 | 0 | 89 | 0 | 0 | false | true | 1154 | [10, 32, 31, 16, 0, 0] |
| rust | d_low | fixed-108 | 7 | 89 | 0 | 89 | 0 | 0 | false | true | 1166 | [11, 29, 33, 16, 0, 0] |
| rust | d_low | fixed-108 | 17 | 89 | 0 | 89 | 0 | 0 | false | true | 1154 | [10, 30, 33, 16, 0, 0] |
| java | d_low | fixed-108 | r1 | 103 | 0 | 103 | 0 | 0 | false | true | 1150 | [12, 34, 30, 27, 0, 0] |
| java | d_low | fixed-108 | r2 | 94 | 0 | 94 | 0 | 0 | false | true | 1148 | [19, 25, 28, 22, 0, 0] |
| java | d_low | fixed-108 | r3 | 108 | 0 | 108 | 0 | 0 | false | true | 1161 | [20, 24, 37, 27, 0, 0] |
| java | d_low | fixed-108 | r4 | 107 | 0 | 107 | 0 | 0 | false | true | 1192 | [17, 28, 36, 26, 0, 0] |
| java | d_low | fixed-108 | r5 | 84 | 0 | 84 | 0 | 0 | false | true | 1195 | [15, 17, 25, 27, 0, 0] |
| java | d_low | fixed-108 | r6 | 112 | 0 | 112 | 0 | 0 | false | true | 1218 | [14, 30, 30, 37, 1, 0] |
| java | d_low | fixed-108 | r7 | 109 | 0 | 109 | 0 | 0 | false | true | 1161 | [17, 36, 31, 25, 0, 0] |
| java | d_low | fixed-108 | r8 | 102 | 0 | 102 | 0 | 0 | false | true | 1212 | [16, 28, 30, 27, 1, 0] |
| java | d_low | fixed-108 | r9 | 115 | 0 | 115 | 0 | 0 | false | true | 1198 | [22, 30, 29, 34, 0, 0] |
| rust | d_low | fixed-90 | default | 89 | 0 | 89 | 0 | 0 | false | true | 1157 | [9, 32, 32, 16, 0, 0] |
| rust | d_low | fixed-90 | 7 | 89 | 0 | 89 | 0 | 0 | false | true | 1173 | [10, 28, 34, 17, 0, 0] |
| rust | d_low | fixed-90 | 17 | 89 | 0 | 89 | 0 | 0 | false | true | 1158 | [9, 30, 33, 17, 0, 0] |
| java | d_low | fixed-90 | r1 | 93 | 0 | 93 | 0 | 0 | false | true | 1179 | [7, 25, 25, 36, 0, 0] |
| java | d_low | fixed-90 | r2 | 112 | 0 | 112 | 0 | 0 | false | true | 1202 | [17, 32, 31, 31, 1, 0] |
| java | d_low | fixed-90 | r3 | 101 | 0 | 101 | 0 | 0 | false | true | 1247 | [14, 31, 27, 26, 3, 0] |
| java | d_low | fixed-90 | r4 | 96 | 0 | 96 | 0 | 0 | false | true | 1173 | [14, 28, 32, 22, 0, 0] |
| java | d_low | fixed-90 | r5 | 80 | 0 | 80 | 0 | 0 | false | true | 1148 | [12, 21, 25, 22, 0, 0] |
| java | d_low | fixed-90 | r6 | 100 | 0 | 100 | 0 | 0 | false | true | 1156 | [19, 29, 30, 22, 0, 0] |
| java | d_low | fixed-90 | r7 | 104 | 0 | 104 | 0 | 0 | false | true | 1144 | [10, 37, 31, 26, 0, 0] |
| java | d_low | fixed-90 | r8 | 121 | 0 | 121 | 0 | 0 | false | true | 1241 | [15, 38, 36, 29, 3, 0] |
| java | d_low | fixed-90 | r9 | 86 | 0 | 86 | 0 | 0 | false | true | 1159 | [14, 25, 29, 18, 0, 0] |
| rust | d_low | fixed-60 | default | 89 | 0 | 89 | 0 | 0 | false | true | 1177 | [8, 30, 34, 17, 0, 0] |
| rust | d_low | fixed-60 | 7 | 89 | 0 | 89 | 0 | 0 | false | true | 1198 | [7, 27, 36, 19, 0, 0] |
| rust | d_low | fixed-60 | 17 | 89 | 0 | 89 | 0 | 0 | false | true | 1158 | [7, 28, 35, 19, 0, 0] |
| java | d_low | fixed-60 | r1 | 102 | 0 | 102 | 0 | 0 | false | true | 1195 | [12, 30, 30, 30, 0, 0] |
| java | d_low | fixed-60 | r2 | 77 | 0 | 77 | 0 | 0 | false | true | 1231 | [10, 26, 19, 20, 2, 0] |
| java | d_low | fixed-60 | r3 | 94 | 0 | 94 | 0 | 0 | false | true | 1146 | [13, 28, 27, 26, 0, 0] |
| java | d_low | fixed-60 | r4 | 105 | 0 | 105 | 0 | 0 | false | true | 1236 | [14, 25, 32, 32, 2, 0] |
| java | d_low | fixed-60 | r5 | 87 | 0 | 87 | 0 | 0 | false | true | 1208 | [11, 31, 25, 18, 2, 0] |
| java | d_low | fixed-60 | r6 | 91 | 0 | 91 | 0 | 0 | false | true | 1173 | [11, 30, 26, 24, 0, 0] |
| java | d_low | fixed-60 | r7 | 105 | 0 | 105 | 0 | 0 | false | true | 1169 | [11, 31, 33, 30, 0, 0] |
| java | d_low | fixed-60 | r8 | 91 | 0 | 91 | 0 | 0 | false | true | 1199 | [13, 25, 28, 25, 0, 0] |
| java | d_low | fixed-60 | r9 | 93 | 0 | 93 | 0 | 0 | false | true | 1284 | [13, 25, 28, 23, 4, 0] |
| rust | d_critical | fixed-108 | default | 152 | 0 | 152 | 0 | 0 | false | true | 1681 | [15, 38, 43, 32, 15, 9] |
| rust | d_critical | fixed-108 | 7 | 152 | 0 | 152 | 0 | 0 | false | true | 1710 | [17, 37, 43, 29, 15, 11] |
| rust | d_critical | fixed-108 | 17 | 152 | 0 | 152 | 0 | 0 | false | true | 1660 | [16, 37, 44, 31, 16, 8] |
| java | d_critical | fixed-108 | r1 | 179 | 0 | 179 | 0 | 0 | false | true | 1703 | [20, 47, 44, 40, 17, 11] |
| java | d_critical | fixed-108 | r2 | 163 | 0 | 163 | 0 | 0 | false | true | 1619 | [22, 41, 42, 36, 15, 7] |
| java | d_critical | fixed-108 | r3 | 179 | 0 | 179 | 0 | 0 | false | true | 1580 | [25, 43, 46, 44, 16, 5] |
| java | d_critical | fixed-108 | r4 | 185 | 0 | 185 | 0 | 0 | false | true | 1510 | [24, 47, 44, 49, 20, 1] |
| java | d_critical | fixed-108 | r5 | 169 | 0 | 169 | 0 | 0 | false | true | 1643 | [17, 43, 45, 41, 15, 8] |
| java | d_critical | fixed-108 | r6 | 163 | 0 | 163 | 0 | 0 | false | true | 1282 | [26, 43, 43, 45, 6, 0] |
| java | d_critical | fixed-108 | r7 | 171 | 0 | 171 | 0 | 0 | false | true | 1638 | [18, 47, 42, 41, 15, 8] |
| java | d_critical | fixed-108 | r8 | 155 | 0 | 155 | 0 | 0 | false | true | 1384 | [21, 44, 40, 40, 10, 0] |
| java | d_critical | fixed-108 | r9 | 163 | 0 | 163 | 0 | 0 | false | true | 1443 | [21, 49, 43, 37, 13, 0] |
| rust | d_critical | fixed-90 | default | 152 | 0 | 152 | 0 | 0 | false | true | 1699 | [13, 41, 41, 32, 15, 10] |
| rust | d_critical | fixed-90 | 7 | 152 | 0 | 152 | 0 | 0 | false | true | 1749 | [16, 33, 43, 32, 16, 12] |
| rust | d_critical | fixed-90 | 17 | 152 | 0 | 152 | 0 | 0 | false | true | 1725 | [15, 36, 44, 31, 15, 11] |
| java | d_critical | fixed-90 | r1 | 133 | 0 | 133 | 0 | 0 | false | true | 1184 | [22, 36, 41, 34, 0, 0] |
| java | d_critical | fixed-90 | r2 | 147 | 0 | 147 | 0 | 0 | false | true | 1355 | [20, 45, 41, 33, 8, 0] |
| java | d_critical | fixed-90 | r3 | 143 | 0 | 143 | 0 | 0 | false | true | 1313 | [16, 38, 40, 42, 7, 0] |
| java | d_critical | fixed-90 | r4 | 167 | 0 | 167 | 0 | 0 | false | true | 1433 | [19, 41, 45, 44, 18, 0] |
| java | d_critical | fixed-90 | r5 | 148 | 0 | 148 | 0 | 0 | false | true | 1370 | [19, 38, 39, 41, 11, 0] |
| java | d_critical | fixed-90 | r6 | 172 | 0 | 172 | 0 | 0 | false | true | 1543 | [21, 39, 46, 45, 18, 3] |
| java | d_critical | fixed-90 | r7 | 154 | 0 | 154 | 0 | 0 | false | true | 1293 | [20, 40, 46, 42, 6, 0] |
| java | d_critical | fixed-90 | r8 | 157 | 0 | 157 | 0 | 0 | false | true | 1410 | [17, 40, 42, 45, 13, 0] |
| java | d_critical | fixed-90 | r9 | 159 | 0 | 159 | 0 | 0 | false | true | 1733 | [14, 44, 37, 38, 14, 12] |
| rust | d_critical | fixed-60 | default | 152 | 0 | 147 | 5 | 5 | true | true | 1788 | [11, 32, 39, 35, 17, 13] |
| rust | d_critical | fixed-60 | 7 | 152 | 0 | 147 | 5 | 5 | true | true | 1785 | [13, 32, 42, 29, 18, 13] |
| rust | d_critical | fixed-60 | 17 | 152 | 0 | 147 | 5 | 5 | true | true | 1798 | [12, 34, 40, 32, 16, 13] |
| java | d_critical | fixed-60 | r1 | 171 | 0 | 171 | 0 | 0 | false | true | 1708 | [18, 36, 44, 45, 17, 11] |
| java | d_critical | fixed-60 | r2 | 164 | 0 | 164 | 0 | 0 | false | true | 1636 | [17, 44, 40, 38, 18, 7] |
| java | d_critical | fixed-60 | r3 | 154 | 0 | 154 | 0 | 0 | false | true | 1353 | [18, 45, 41, 40, 10, 0] |
| java | d_critical | fixed-60 | r4 | 161 | 0 | 161 | 0 | 0 | false | true | 1782 | [15, 41, 33, 41, 19, 12] |
| java | d_critical | fixed-60 | r5 | 165 | 0 | 165 | 0 | 0 | false | true | 1708 | [15, 38, 43, 36, 22, 11] |
| java | d_critical | fixed-60 | r6 | 160 | 0 | 160 | 0 | 0 | false | true | 1569 | [17, 41, 42, 40, 16, 4] |
| java | d_critical | fixed-60 | r7 | 159 | 0 | 158 | 1 | 1 | true | true | 1786 | [15, 37, 40, 34, 19, 13] |
| java | d_critical | fixed-60 | r8 | 163 | 0 | 163 | 0 | 0 | false | true | 1550 | [14, 41, 44, 41, 20, 3] |
| java | d_critical | fixed-60 | r9 | 176 | 0 | 176 | 0 | 0 | false | true | 1632 | [21, 43, 44, 42, 19, 7] |
| rust | d_high | fixed-108 | default | 169 | 0 | 167 | 2 | 2 | true | true | 1798 | [19, 43, 43, 30, 17, 15] |
| rust | d_high | fixed-108 | 7 | 169 | 0 | 168 | 1 | 1 | true | true | 1785 | [19, 39, 46, 34, 16, 14] |
| rust | d_high | fixed-108 | 17 | 169 | 0 | 166 | 3 | 3 | true | true | 1785 | [15, 39, 45, 37, 16, 14] |
| java | d_high | fixed-108 | r1 | 167 | 0 | 167 | 0 | 0 | false | true | 1382 | [20, 47, 47, 40, 13, 0] |
| java | d_high | fixed-108 | r2 | 162 | 0 | 162 | 0 | 0 | false | true | 1650 | [26, 40, 40, 32, 16, 8] |
| java | d_high | fixed-108 | r3 | 188 | 0 | 188 | 0 | 0 | false | true | 1755 | [22, 48, 42, 45, 17, 14] |
| java | d_high | fixed-108 | r4 | 169 | 0 | 169 | 0 | 0 | false | true | 1560 | [23, 46, 41, 40, 15, 4] |
| java | d_high | fixed-108 | r5 | 204 | 0 | 201 | 3 | 3 | true | true | 1800 | [24, 49, 50, 45, 17, 16] |
| java | d_high | fixed-108 | r6 | 180 | 0 | 180 | 0 | 0 | false | true | 1534 | [23, 47, 46, 46, 16, 2] |
| java | d_high | fixed-108 | r7 | 155 | 0 | 155 | 0 | 0 | false | true | 1505 | [23, 37, 44, 35, 15, 1] |
| java | d_high | fixed-108 | r8 | 183 | 0 | 183 | 0 | 0 | false | true | 1446 | [25, 50, 51, 42, 15, 0] |
| java | d_high | fixed-108 | r9 | 181 | 0 | 181 | 0 | 0 | false | true | 1663 | [23, 41, 49, 43, 16, 9] |
| rust | d_high | fixed-90 | default | 169 | 0 | 166 | 3 | 3 | true | true | 1801 | [19, 40, 40, 36, 17, 14] |
| rust | d_high | fixed-90 | 7 | 169 | 0 | 165 | 4 | 4 | true | true | 1799 | [17, 40, 43, 33, 18, 14] |
| rust | d_high | fixed-90 | 17 | 169 | 0 | 163 | 6 | 6 | true | true | 1792 | [15, 39, 42, 36, 17, 14] |
| java | d_high | fixed-90 | r1 | 180 | 0 | 180 | 0 | 0 | false | true | 1647 | [24, 44, 45, 43, 16, 8] |
| java | d_high | fixed-90 | r2 | 164 | 0 | 164 | 0 | 0 | false | true | 1307 | [23, 43, 43, 46, 9, 0] |
| java | d_high | fixed-90 | r3 | 188 | 0 | 188 | 0 | 0 | false | true | 1488 | [22, 47, 45, 51, 23, 0] |
| java | d_high | fixed-90 | r4 | 179 | 0 | 177 | 2 | 2 | true | true | 1784 | [21, 42, 44, 39, 16, 15] |
| java | d_high | fixed-90 | r5 | 187 | 0 | 187 | 0 | 0 | false | true | 1657 | [24, 43, 45, 46, 20, 9] |
| java | d_high | fixed-90 | r6 | 200 | 0 | 200 | 0 | 0 | false | true | 1683 | [24, 42, 48, 51, 25, 10] |
| java | d_high | fixed-90 | r7 | 188 | 0 | 188 | 0 | 0 | false | true | 1680 | [21, 46, 45, 49, 17, 10] |
| java | d_high | fixed-90 | r8 | 167 | 0 | 167 | 0 | 0 | false | true | 1451 | [21, 42, 47, 44, 13, 0] |
| java | d_high | fixed-90 | r9 | 177 | 0 | 177 | 0 | 0 | false | true | 1465 | [17, 46, 45, 48, 21, 0] |
| rust | d_high | fixed-60 | default | 169 | 0 | 159 | 10 | 10 | true | true | 1787 | [14, 35, 41, 37, 19, 13] |
| rust | d_high | fixed-60 | 7 | 168 | 0 | 158 | 10 | 10 | true | true | 1782 | [13, 36, 40, 37, 19, 13] |
| rust | d_high | fixed-60 | 17 | 166 | 0 | 156 | 10 | 10 | true | true | 1778 | [10, 36, 43, 36, 18, 13] |
| java | d_high | fixed-60 | r1 | 193 | 0 | 186 | 7 | 7 | true | true | 1790 | [21, 44, 45, 42, 20, 14] |
| java | d_high | fixed-60 | r2 | 169 | 0 | 169 | 0 | 0 | false | true | 1519 | [17, 40, 45, 45, 21, 1] |
| java | d_high | fixed-60 | r3 | 151 | 0 | 151 | 0 | 0 | false | true | 1591 | [14, 35, 44, 38, 16, 4] |
| java | d_high | fixed-60 | r4 | 168 | 0 | 168 | 0 | 0 | false | true | 1571 | [21, 43, 42, 42, 17, 3] |
| java | d_high | fixed-60 | r5 | 186 | 0 | 177 | 9 | 9 | true | true | 1792 | [11, 44, 46, 44, 16, 16] |
| java | d_high | fixed-60 | r6 | 170 | 0 | 170 | 0 | 0 | false | true | 1594 | [19, 43, 39, 45, 19, 5] |
| java | d_high | fixed-60 | r7 | 179 | 0 | 177 | 2 | 2 | true | true | 1800 | [14, 44, 45, 41, 17, 16] |
| java | d_high | fixed-60 | r8 | 183 | 0 | 171 | 12 | 12 | true | true | 1791 | [18, 44, 42, 36, 18, 13] |
| java | d_high | fixed-60 | r9 | 186 | 0 | 185 | 1 | 1 | true | true | 1796 | [19, 42, 44, 43, 21, 16] |
| rust | d_critical | fixed-108 | default | 152 | 0 | 152 | 0 | 0 | false | true | 1681 | [15, 38, 43, 32, 15, 9] |

## 声明
- 绝对误差（AE/Δ/相对 AE）只作描述性报告，不进入通过/不通过判定
- 采样代理指标只报告、不参与裁决；Rust-only 诊断不进入跨引擎比较
- supported 仅表示 D_valid 需求上三档固定限速的方向与排序一致，不表示数值等价或 7 项轨迹验收
- 被排除需求已从 D_valid 排除，原因是需求级门禁失败
