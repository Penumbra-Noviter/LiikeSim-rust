# `ramp_merging` 跨引擎验证正式报告（T-1147 / ADR-38 / 预注册 v3）

- 状态：**正式矩阵已完成（2026-12-27 23:42 → 2026-12-28 00:00 +0800；report 生成 UTC 2026-12-27T16:00:11Z）**；**总体判定：`partial`**（部分方向/排序一致，其余证据不足；不表示数值等价、精度达标或 7 项轨迹验收）。
- 运行方式：`python -m benchmarks.experiments.cli formal --out runs/v040_formal_v3 --confirm-formal --jobs 4 --port 7200`（默认 v3 profile；本地原始产物：`runs/v040_formal_v3/manifest.json`、`report.json`、`metrics_by_run.csv`、`runs/` 各 attempt；`runs/` 不入库）。
- **运行前锚定（T-1146）**：v3 预注册文件规范化 SHA-256 `0379e4bf40b669575e9c14ea3359ad3dd6fde514dce95874656731e11a5889b7`；canonical JSON SHA-256 `7a7d564a25bf42fd645f6ff96b574fbe7693e89203f368fc3833af4cee2a77ba`；git blob `076d90dce5c83b591887b0d9093f7e96522a28a0`，锚定于 HEAD `24d6e78`；运行前后重读一致（`preregistration_unchanged=True`），v3 未改。
- **执行概况**：109 个计划任务（3 需求 × 3 臂 ×（Rust 3 种子 + Java 9 重复）+ 1 个 G7 复跑）最终全部有效（109/109 valid；Rust 27 + G7 复跑 1、Java 81 条最新有效记录）；累计 109 个 attempt，旧/失败记录保留为 superseded（0 条）。账本 109/109 期末清空（remaining_end=0、无截断），末次出口 tick 范围 1140..2069（< 2401）。
- **门禁结果（G1–G8）**：G1=True、G2=True、G3=True、G4=True、G5=True、G6=True、G7=True、G8=True。`D_valid = ['d_low', 'd_critical', 'd_high']`；排除需求：无。
- **需求级方向/排序分类**：d_low: direction=direction_full_match, ranking=rank_full_match；d_critical: direction=direction_partial_match, ranking=rank_partial_match；d_high: direction=direction_partial_match, ranking=rank_partial_match。
- **主指标两两方向/排序关系**：d_low: 108/90=match, 108/60=match, 90/60=match；d_critical: 108/90=unresolved, 108/60=match, 90/60=match；d_high: 108/90=unresolved, 108/60=match, 90/60=match。
- **结果边界**：AE/Δ/相对 AE 仅作描述性报告，不进入判定；采样代理只报告、Rust-only 诊断不进入跨引擎比较；不改默认标定、`LS_*`、`Cargo.*` 与 highM G1；不声称两引擎数值等价或 7 项轨迹验收。

---

# 跨引擎验证报告（ramp_merging）
- 生成时间: 2026-12-27T16:00:11Z
- 实验指纹 SHA-256: `d9d3d2ccda2c5583fba6b050ed3011c609e32c2a26d7bfee15f217dd46f472bd`
- profile SHA-256: `e58f13d9b9f4e8cf866b41fa9fd66f271ca457d6b4deba8744e51fe16ef32aff`
- 预注册 SHA-256: `7a7d564a25bf42fd645f6ff96b574fbe7693e89203f368fc3833af4cee2a77ba`
- 网络 wrapper SHA-256: `0fd3859a0bbdabd83477a4ba82b8cbbcbc98caf4292b0d517bdb1be652474bff`
- 网络 decoded SHA-256: `c797a8832b0d7359343ca0eb07ae20c95270f814857ce1903989a3575b248c87`
- 引擎指纹 rust: `["b2bb4f7095ee25775a2414d589aa2e9111a0089f1df32ffcc966e8246bb89cbd"]`
- 引擎指纹 java: `["5dbf6b7a53356fe65c0fcbe6d445ffe4d4067a2e36e4fa0632946e291d305d5d"]`

## 总体判定
**verdict: partial**
边界声明:
- supported 仅表示 D_valid 需求上三档固定限速的方向与排序在两引擎一致；不表示数值等价、精度达标或 7 项轨迹验收
- 绝对误差（AE/Δ/相对 AE）只作描述性报告，不进入通过/不通过判定
- 采样代理指标不参与裁决；Rust-only 诊断不进入跨引擎比较或差值表
- 不因任何判定结果重调默认标定参数（调参须另立 ADR 并由用户授权）

## 被排除需求（显著标注）
- 无（D_valid 覆盖全部需求）
- D_valid: ["d_low", "d_critical", "d_high"]

## 门禁结果（G1–G8）
| gate | ok | scope | failures |
|---|---|---|---|
| G1 | true | global | 无 |
| G2 | true | per_demand | 无 |
| G3 | true | per_run | 无 |
| G4 | true | per_run | 无 |
| G5 | true | per_demand | 无 |
| G6 | true | global | 无 |
| G7 | true | global | 无 |
| G8 | true | global | 无 |
- overall_invalid: false
- invalid_reasons: []

## 需求级方向/排序分类
| demand | direction | ranking |
|---|---|---|
| d_low | direction_full_match | rank_full_match |
| d_critical | direction_partial_match | rank_partial_match |
| d_high | direction_partial_match | rank_partial_match |

## 两两方向/排序 pairs 明细（主指标进入裁决；次级指标仅描述）
| demand | metric | pair | rust_effect | java_effect | relation | in_verdict | rust_diffs | java_CI95 |
|---|---|---|---|---|---|---|---|---|
| d_low | mean_network_edge_travel_time_s | [108.0, 90.0] | v1_faster | v1_faster | match | true | [-1.0146067415730329, -1.623595505617974, -1.5247191011235959] | [-1.44679, -0.244049] |
| d_low | mean_network_edge_travel_time_s | [108.0, 60.0] | v1_faster | v1_faster | match | true | [-3.4123595505617974, -4.54943820224719, -3.7764044943820245] | [-2.8535, -1.4183] |
| d_low | mean_network_edge_travel_time_s | [90.0, 60.0] | v1_faster | v1_faster | match | true | [-2.3977528089887645, -2.925842696629216, -2.2516853932584286] | [-2.07935, -0.501603] |
| d_low | zone_mean_speed_ms | [108.0, 90.0] | v2_faster | v2_faster | match | false | [2.2743269291489625, 3.0640706035998235, 2.8534718667591292] | [0.271242, 2.81528] |
| d_low | zone_mean_speed_ms | [108.0, 60.0] | v2_faster | v2_faster | match | false | [6.052910841526412, 7.109161060266615, 5.790440757125271] | [2.61451, 4.93435] |
| d_low | zone_mean_speed_ms | [90.0, 60.0] | v2_faster | v2_faster | match | false | [3.7785839123774494, 4.045090456666792, 2.936968890366142] | [1.03171, 3.43063] |
| d_critical | mean_network_edge_travel_time_s | [108.0, 90.0] | v1_faster | undetermined | unresolved | true | [-0.4164473684210499, -2.4921052631578924, -1.2848684210526322] | [-2.00931, 0.203172] |
| d_critical | mean_network_edge_travel_time_s | [108.0, 60.0] | v1_faster | v1_faster | match | true | [-6.0473684210526315, -5.645394736842093, -5.128947368421056] | [-5.39229, -3.32707] |
| d_critical | mean_network_edge_travel_time_s | [90.0, 60.0] | v1_faster | v1_faster | match | true | [-5.630921052631582, -3.1532894736842003, -3.8440789473684234] | [-4.5089, -2.40431] |
| d_critical | zone_mean_speed_ms | [108.0, 90.0] | v2_faster | undetermined | unresolved | false | [0.1762208163912522, 2.114439350804499, 1.0174028541014923] | [-0.340013, 2.71347] |
| d_critical | zone_mean_speed_ms | [108.0, 60.0] | v2_faster | v2_faster | match | false | [4.274377307098966, 4.1447316119597115, 3.9471132858259015] | [3.60291, 6.18054] |
| d_critical | zone_mean_speed_ms | [90.0, 60.0] | v2_faster | v2_faster | match | false | [4.098156490707714, 2.0302922611552123, 2.929710431724409] | [2.37633, 5.03365] |
| d_high | mean_network_edge_travel_time_s | [108.0, 90.0] | v1_faster | undetermined | unresolved | true | [-1.295266272189341, -1.455029585798819, -1.6940828402366925] | [-1.40482, 0.544462] |
| d_high | mean_network_edge_travel_time_s | [108.0, 60.0] | v1_faster | v1_faster | match | true | [-5.628402366863899, -5.390532544378697, -4.866863905325438] | [-6.82267, -2.56027] |
| d_high | mean_network_edge_travel_time_s | [90.0, 60.0] | v1_faster | v1_faster | match | true | [-4.333136094674558, -3.935502958579878, -3.1727810650887456] | [-6.32673, -2.19585] |
| d_high | zone_mean_speed_ms | [108.0, 90.0] | v2_faster | undetermined | unresolved | false | [1.0795567681026554, 1.339124622679785, 1.3345255585562814] | [-0.755568, 1.85888] |
| d_high | zone_mean_speed_ms | [108.0, 60.0] | v2_faster | v2_faster | match | false | [4.072531554410018, 3.9322601684694973, 3.2866703417011003] | [2.37382, 6.15689] |
| d_high | zone_mean_speed_ms | [90.0, 60.0] | v2_faster | v2_faster | match | false | [2.9929747863073626, 2.5931355457897123, 1.9521447831448189] | [2.01718, 5.41022] |

## 单元绝对误差与原始样本统计（AE/Δ 只作描述，不进入判定）
| demand | arm | limit_kmh | rust_n | rust_mean | rust_min | rust_max | java_n | java_mean | java_sd | java_95%_CI | AE | delta | relative_AE_pct |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| d_low | fixed-108 | 108 | 3 | 14.2307 | 14.0034 | 14.4584 | 9 | 13.6882 | 0.477977 | [13.3208, 14.0556] | 0.54253 | 0.54253 | 3.96349 |
| d_low | fixed-90 | 90 | 3 | 15.6184 | 15.018 | 15.9831 | 9 | 14.5336 | 0.693522 | [14.0005, 15.0667] | 1.08475 | 1.08475 | 7.46373 |
| d_low | fixed-60 | 60 | 3 | 18.1434 | 17.4157 | 18.7798 | 9 | 15.8241 | 0.869128 | [15.156, 16.4922] | 2.31936 | 2.31936 | 14.6572 |
| d_critical | fixed-108 | 108 | 3 | 19.7412 | 19.4421 | 19.9224 | 9 | 16.2598 | 1.08888 | [15.4228, 17.0968] | 3.48143 | 3.48143 | 21.4113 |
| d_critical | fixed-90 | 90 | 3 | 21.139 | 20.3388 | 21.9342 | 9 | 17.1629 | 1.12461 | [16.2984, 18.0273] | 3.97617 | 3.97617 | 23.1673 |
| d_critical | fixed-60 | 60 | 3 | 25.3485 | 24.9882 | 25.9697 | 9 | 20.6195 | 0.97229 | [19.8721, 21.3668] | 4.72899 | 4.72899 | 22.9346 |
| d_high | fixed-108 | 108 | 3 | 20.2501 | 19.6592 | 21.1533 | 9 | 17.7701 | 1.17477 | [16.8671, 18.6731] | 2.48003 | 2.48003 | 13.9562 |
| d_high | fixed-90 | 90 | 3 | 21.7316 | 20.9544 | 22.8473 | 9 | 18.2003 | 0.664173 | [17.6897, 18.7108] | 3.53131 | 3.53131 | 19.4025 |
| d_high | fixed-60 | 60 | 3 | 25.5454 | 25.2876 | 26.0201 | 9 | 22.4615 | 2.65717 | [20.4191, 24.504] | 3.08382 | 3.08382 | 13.7293 |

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
| zone_mean_speed_ms | secondary | false | 预注册 1.0 s 网格 ticks 11..2401 step 10 的控制区非连接器样本均速 Σspeed/Σcounts（zone 谓词按 profile.network.vsl_zone）；与 dev_prestudy_v2.json 的 0.1 s 口径不同；不进入裁决 | protocol |

## 失败与重跑记录
失败运行:
| run_id | engine | demand | arm | seed | repeat | status | errors |
|---|---|---|---|---|---|---|---|
| unavailable | unavailable | unavailable | unavailable | unavailable | unavailable | unavailable | unavailable |
重跑/复现记录:
| run_id | engine | demand | arm | seed | repeat | rerun | superseded | status |
|---|---|---|---|---|---|---|---|---|
| rust-ramp_merging-d_critical-fixed-108-seed-default-repro | rust | d_critical | fixed-108 | default | unavailable | true | false | valid |

## 账本与截断信息
| engine | demand | arm | seed/repeat | entered | present_start | exits | present_end | remaining_end | truncated | conservation_ok | last_exit_tick | per_window_exits |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| rust | d_low | fixed-108 | default | 89 | 0 | 89 | 0 | 0 | false | true | 1154 | [10, 32, 31, 16, 0, 0, 0, 0] |
| rust | d_low | fixed-108 | 7 | 89 | 0 | 89 | 0 | 0 | false | true | 1166 | [11, 29, 33, 16, 0, 0, 0, 0] |
| rust | d_low | fixed-108 | 17 | 89 | 0 | 89 | 0 | 0 | false | true | 1154 | [10, 30, 33, 16, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r1 | 108 | 0 | 108 | 0 | 0 | false | true | 1159 | [14, 22, 41, 31, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r2 | 87 | 0 | 87 | 0 | 0 | false | true | 1143 | [16, 25, 24, 22, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r3 | 112 | 0 | 112 | 0 | 0 | false | true | 1184 | [15, 33, 32, 32, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r4 | 104 | 0 | 104 | 0 | 0 | false | true | 1159 | [18, 33, 27, 26, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r5 | 107 | 0 | 107 | 0 | 0 | false | true | 1154 | [17, 38, 33, 19, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r6 | 120 | 0 | 120 | 0 | 0 | false | true | 1170 | [20, 31, 33, 36, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r7 | 93 | 0 | 93 | 0 | 0 | false | true | 1153 | [11, 27, 31, 24, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r8 | 87 | 0 | 87 | 0 | 0 | false | true | 1140 | [13, 26, 26, 22, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r9 | 105 | 0 | 105 | 0 | 0 | false | true | 1168 | [19, 29, 31, 26, 0, 0, 0, 0] |
| rust | d_low | fixed-90 | default | 89 | 0 | 89 | 0 | 0 | false | true | 1157 | [9, 32, 32, 16, 0, 0, 0, 0] |
| rust | d_low | fixed-90 | 7 | 89 | 0 | 89 | 0 | 0 | false | true | 1173 | [10, 28, 34, 17, 0, 0, 0, 0] |
| rust | d_low | fixed-90 | 17 | 89 | 0 | 89 | 0 | 0 | false | true | 1158 | [9, 30, 33, 17, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r1 | 90 | 0 | 90 | 0 | 0 | false | true | 1163 | [11, 20, 36, 23, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r2 | 111 | 0 | 111 | 0 | 0 | false | true | 1173 | [17, 38, 32, 24, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r3 | 105 | 0 | 105 | 0 | 0 | false | true | 1156 | [7, 31, 38, 29, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r4 | 102 | 0 | 102 | 0 | 0 | false | true | 1164 | [12, 29, 33, 28, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r5 | 119 | 0 | 119 | 0 | 0 | false | true | 1281 | [17, 31, 31, 35, 5, 0, 0, 0] |
| java | d_low | fixed-90 | r6 | 118 | 0 | 118 | 0 | 0 | false | true | 1188 | [15, 35, 37, 31, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r7 | 96 | 0 | 96 | 0 | 0 | false | true | 1193 | [19, 32, 28, 17, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r8 | 81 | 0 | 81 | 0 | 0 | false | true | 1155 | [11, 20, 29, 21, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r9 | 102 | 0 | 102 | 0 | 0 | false | true | 1177 | [16, 30, 28, 28, 0, 0, 0, 0] |
| rust | d_low | fixed-60 | default | 89 | 0 | 89 | 0 | 0 | false | true | 1177 | [8, 30, 34, 17, 0, 0, 0, 0] |
| rust | d_low | fixed-60 | 7 | 89 | 0 | 89 | 0 | 0 | false | true | 1198 | [7, 27, 36, 19, 0, 0, 0, 0] |
| rust | d_low | fixed-60 | 17 | 89 | 0 | 89 | 0 | 0 | false | true | 1158 | [7, 28, 35, 19, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r1 | 94 | 0 | 94 | 0 | 0 | false | true | 1144 | [7, 31, 34, 22, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r2 | 107 | 0 | 107 | 0 | 0 | false | true | 1228 | [18, 31, 27, 29, 2, 0, 0, 0] |
| java | d_low | fixed-60 | r3 | 118 | 0 | 118 | 0 | 0 | false | true | 1401 | [15, 30, 31, 30, 12, 0, 0, 0] |
| java | d_low | fixed-60 | r4 | 89 | 0 | 89 | 0 | 0 | false | true | 1167 | [11, 27, 20, 31, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r5 | 104 | 0 | 104 | 0 | 0 | false | true | 1199 | [14, 37, 24, 29, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r6 | 90 | 0 | 90 | 0 | 0 | false | true | 1180 | [17, 23, 29, 21, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r7 | 92 | 0 | 92 | 0 | 0 | false | true | 1146 | [8, 27, 30, 27, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r8 | 105 | 0 | 105 | 0 | 0 | false | true | 1181 | [12, 30, 30, 33, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r9 | 97 | 0 | 97 | 0 | 0 | false | true | 1164 | [12, 29, 27, 29, 0, 0, 0, 0] |
| rust | d_critical | fixed-108 | default | 152 | 0 | 152 | 0 | 0 | false | true | 1681 | [15, 38, 43, 32, 15, 9, 0, 0] |
| rust | d_critical | fixed-108 | 7 | 152 | 0 | 152 | 0 | 0 | false | true | 1710 | [17, 37, 43, 29, 15, 11, 0, 0] |
| rust | d_critical | fixed-108 | 17 | 152 | 0 | 152 | 0 | 0 | false | true | 1660 | [16, 37, 44, 31, 16, 8, 0, 0] |
| java | d_critical | fixed-108 | r1 | 130 | 0 | 130 | 0 | 0 | false | true | 1217 | [13, 41, 34, 40, 2, 0, 0, 0] |
| java | d_critical | fixed-108 | r2 | 144 | 0 | 144 | 0 | 0 | false | true | 1330 | [20, 39, 37, 38, 10, 0, 0, 0] |
| java | d_critical | fixed-108 | r3 | 160 | 0 | 160 | 0 | 0 | false | true | 1520 | [18, 42, 44, 39, 16, 1, 0, 0] |
| java | d_critical | fixed-108 | r4 | 171 | 0 | 171 | 0 | 0 | false | true | 1562 | [23, 44, 38, 45, 17, 4, 0, 0] |
| java | d_critical | fixed-108 | r5 | 157 | 0 | 157 | 0 | 0 | false | true | 1353 | [19, 49, 41, 40, 8, 0, 0, 0] |
| java | d_critical | fixed-108 | r6 | 152 | 0 | 152 | 0 | 0 | false | true | 1388 | [20, 39, 42, 41, 10, 0, 0, 0] |
| java | d_critical | fixed-108 | r7 | 176 | 0 | 176 | 0 | 0 | false | true | 1467 | [21, 44, 51, 43, 17, 0, 0, 0] |
| java | d_critical | fixed-108 | r8 | 145 | 0 | 145 | 0 | 0 | false | true | 1277 | [22, 46, 35, 38, 4, 0, 0, 0] |
| java | d_critical | fixed-108 | r9 | 168 | 0 | 168 | 0 | 0 | false | true | 1526 | [20, 45, 44, 41, 16, 2, 0, 0] |
| rust | d_critical | fixed-90 | default | 152 | 0 | 152 | 0 | 0 | false | true | 1699 | [13, 41, 41, 32, 15, 10, 0, 0] |
| rust | d_critical | fixed-90 | 7 | 152 | 0 | 152 | 0 | 0 | false | true | 1749 | [16, 33, 43, 32, 16, 12, 0, 0] |
| rust | d_critical | fixed-90 | 17 | 152 | 0 | 152 | 0 | 0 | false | true | 1725 | [15, 36, 44, 31, 15, 11, 0, 0] |
| java | d_critical | fixed-90 | r1 | 169 | 0 | 169 | 0 | 0 | false | true | 1479 | [20, 39, 46, 47, 17, 0, 0, 0] |
| java | d_critical | fixed-90 | r2 | 132 | 0 | 132 | 0 | 0 | false | true | 1278 | [18, 36, 34, 40, 4, 0, 0, 0] |
| java | d_critical | fixed-90 | r3 | 165 | 0 | 165 | 0 | 0 | false | true | 1522 | [20, 44, 45, 39, 15, 2, 0, 0] |
| java | d_critical | fixed-90 | r4 | 180 | 0 | 180 | 0 | 0 | false | true | 1526 | [20, 42, 48, 47, 21, 2, 0, 0] |
| java | d_critical | fixed-90 | r5 | 160 | 0 | 160 | 0 | 0 | false | true | 1432 | [21, 43, 37, 45, 14, 0, 0, 0] |
| java | d_critical | fixed-90 | r6 | 145 | 0 | 145 | 0 | 0 | false | true | 1422 | [18, 39, 40, 36, 12, 0, 0, 0] |
| java | d_critical | fixed-90 | r7 | 153 | 0 | 153 | 0 | 0 | false | true | 1340 | [20, 43, 40, 42, 8, 0, 0, 0] |
| java | d_critical | fixed-90 | r8 | 165 | 0 | 165 | 0 | 0 | false | true | 1331 | [24, 45, 45, 41, 10, 0, 0, 0] |
| java | d_critical | fixed-90 | r9 | 147 | 0 | 147 | 0 | 0 | false | true | 1251 | [14, 44, 45, 41, 3, 0, 0, 0] |
| rust | d_critical | fixed-60 | default | 152 | 0 | 152 | 0 | 0 | false | true | 1891 | [11, 32, 39, 35, 17, 13, 5, 0] |
| rust | d_critical | fixed-60 | 7 | 152 | 0 | 152 | 0 | 0 | false | true | 1886 | [13, 32, 42, 29, 18, 13, 5, 0] |
| rust | d_critical | fixed-60 | 17 | 152 | 0 | 152 | 0 | 0 | false | true | 1898 | [12, 34, 40, 32, 16, 13, 5, 0] |
| java | d_critical | fixed-60 | r1 | 144 | 0 | 144 | 0 | 0 | false | true | 1486 | [17, 40, 37, 37, 13, 0, 0, 0] |
| java | d_critical | fixed-60 | r2 | 152 | 0 | 152 | 0 | 0 | false | true | 1611 | [20, 36, 39, 31, 20, 6, 0, 0] |
| java | d_critical | fixed-60 | r3 | 170 | 0 | 170 | 0 | 0 | false | true | 1593 | [21, 39, 40, 44, 21, 5, 0, 0] |
| java | d_critical | fixed-60 | r4 | 163 | 0 | 163 | 0 | 0 | false | true | 1539 | [15, 44, 40, 40, 22, 2, 0, 0] |
| java | d_critical | fixed-60 | r5 | 159 | 0 | 159 | 0 | 0 | false | true | 1628 | [18, 42, 38, 37, 18, 6, 0, 0] |
| java | d_critical | fixed-60 | r6 | 158 | 0 | 158 | 0 | 0 | false | true | 1311 | [16, 38, 45, 46, 13, 0, 0, 0] |
| java | d_critical | fixed-60 | r7 | 163 | 0 | 163 | 0 | 0 | false | true | 1834 | [15, 36, 46, 37, 14, 13, 2, 0] |
| java | d_critical | fixed-60 | r8 | 157 | 0 | 157 | 0 | 0 | false | true | 1628 | [13, 41, 44, 35, 18, 6, 0, 0] |
| java | d_critical | fixed-60 | r9 | 159 | 0 | 159 | 0 | 0 | false | true | 1585 | [13, 44, 40, 41, 16, 5, 0, 0] |
| rust | d_high | fixed-108 | default | 169 | 0 | 169 | 0 | 0 | false | true | 1840 | [19, 43, 43, 30, 17, 15, 2, 0] |
| rust | d_high | fixed-108 | 7 | 169 | 0 | 169 | 0 | 0 | false | true | 1806 | [19, 39, 46, 34, 16, 14, 1, 0] |
| rust | d_high | fixed-108 | 17 | 169 | 0 | 169 | 0 | 0 | false | true | 1848 | [15, 39, 45, 37, 16, 14, 3, 0] |
| java | d_high | fixed-108 | r1 | 185 | 0 | 185 | 0 | 0 | false | true | 1537 | [22, 50, 50, 44, 17, 2, 0, 0] |
| java | d_high | fixed-108 | r2 | 181 | 0 | 181 | 0 | 0 | false | true | 1544 | [22, 46, 47, 46, 17, 3, 0, 0] |
| java | d_high | fixed-108 | r3 | 173 | 0 | 173 | 0 | 0 | false | true | 1404 | [25, 50, 49, 38, 11, 0, 0, 0] |
| java | d_high | fixed-108 | r4 | 170 | 0 | 170 | 0 | 0 | false | true | 1621 | [21, 41, 47, 39, 15, 7, 0, 0] |
| java | d_high | fixed-108 | r5 | 170 | 0 | 170 | 0 | 0 | false | true | 1574 | [22, 42, 43, 43, 16, 4, 0, 0] |
| java | d_high | fixed-108 | r6 | 202 | 0 | 202 | 0 | 0 | false | true | 1791 | [27, 51, 46, 42, 21, 15, 0, 0] |
| java | d_high | fixed-108 | r7 | 192 | 0 | 192 | 0 | 0 | false | true | 1642 | [21, 46, 48, 50, 19, 8, 0, 0] |
| java | d_high | fixed-108 | r8 | 209 | 0 | 209 | 0 | 0 | false | true | 1966 | [25, 46, 48, 47, 19, 15, 9, 0] |
| java | d_high | fixed-108 | r9 | 177 | 0 | 177 | 0 | 0 | false | true | 1770 | [19, 47, 45, 36, 16, 14, 0, 0] |
| rust | d_high | fixed-90 | default | 169 | 0 | 169 | 0 | 0 | false | true | 1863 | [19, 40, 40, 36, 17, 14, 3, 0] |
| rust | d_high | fixed-90 | 7 | 169 | 0 | 169 | 0 | 0 | false | true | 1881 | [17, 40, 43, 33, 18, 14, 4, 0] |
| rust | d_high | fixed-90 | 17 | 169 | 0 | 169 | 0 | 0 | false | true | 1914 | [15, 39, 42, 36, 17, 14, 6, 0] |
| java | d_high | fixed-90 | r1 | 169 | 0 | 169 | 0 | 0 | false | true | 1604 | [15, 45, 44, 43, 17, 5, 0, 0] |
| java | d_high | fixed-90 | r2 | 175 | 0 | 175 | 0 | 0 | false | true | 1441 | [23, 42, 49, 45, 16, 0, 0, 0] |
| java | d_high | fixed-90 | r3 | 186 | 0 | 186 | 0 | 0 | false | true | 1550 | [23, 43, 47, 49, 21, 3, 0, 0] |
| java | d_high | fixed-90 | r4 | 165 | 0 | 165 | 0 | 0 | false | true | 1584 | [19, 41, 43, 41, 16, 5, 0, 0] |
| java | d_high | fixed-90 | r5 | 162 | 0 | 162 | 0 | 0 | false | true | 1448 | [23, 43, 43, 40, 13, 0, 0, 0] |
| java | d_high | fixed-90 | r6 | 180 | 0 | 180 | 0 | 0 | false | true | 1776 | [19, 40, 44, 44, 19, 14, 0, 0] |
| java | d_high | fixed-90 | r7 | 187 | 0 | 187 | 0 | 0 | false | true | 1816 | [18, 42, 42, 49, 19, 16, 1, 0] |
| java | d_high | fixed-90 | r8 | 168 | 0 | 168 | 0 | 0 | false | true | 1632 | [19, 45, 43, 39, 15, 7, 0, 0] |
| java | d_high | fixed-90 | r9 | 171 | 0 | 171 | 0 | 0 | false | true | 1558 | [24, 47, 40, 39, 18, 3, 0, 0] |
| rust | d_high | fixed-60 | default | 169 | 0 | 169 | 0 | 0 | false | true | 2009 | [14, 35, 41, 37, 19, 13, 10, 0] |
| rust | d_high | fixed-60 | 7 | 169 | 0 | 169 | 0 | 0 | false | true | 2020 | [13, 36, 40, 37, 19, 13, 11, 0] |
| rust | d_high | fixed-60 | 17 | 169 | 0 | 169 | 0 | 0 | false | true | 2069 | [10, 36, 43, 36, 18, 13, 13, 0] |
| java | d_high | fixed-60 | r1 | 189 | 0 | 189 | 0 | 0 | false | true | 1950 | [18, 44, 47, 38, 21, 14, 7, 0] |
| java | d_high | fixed-60 | r2 | 179 | 0 | 179 | 0 | 0 | false | true | 1774 | [21, 41, 42, 41, 19, 15, 0, 0] |
| java | d_high | fixed-60 | r3 | 197 | 0 | 197 | 0 | 0 | false | true | 1841 | [18, 46, 46, 47, 22, 15, 3, 0] |
| java | d_high | fixed-60 | r4 | 199 | 0 | 199 | 0 | 0 | false | true | 1806 | [20, 46, 43, 49, 25, 15, 1, 0] |
| java | d_high | fixed-60 | r5 | 169 | 0 | 169 | 0 | 0 | false | true | 1586 | [19, 42, 40, 39, 24, 5, 0, 0] |
| java | d_high | fixed-60 | r6 | 179 | 0 | 179 | 0 | 0 | false | true | 1689 | [19, 42, 44, 45, 19, 10, 0, 0] |
| java | d_high | fixed-60 | r7 | 167 | 0 | 167 | 0 | 0 | false | true | 1723 | [21, 44, 42, 36, 14, 10, 0, 0] |
| java | d_high | fixed-60 | r8 | 189 | 0 | 189 | 0 | 0 | false | true | 1910 | [22, 41, 38, 46, 23, 14, 5, 0] |
| java | d_high | fixed-60 | r9 | 195 | 0 | 195 | 0 | 0 | false | true | 1841 | [14, 48, 44, 42, 31, 14, 2, 0] |
| rust | d_critical | fixed-108 | default | 152 | 0 | 152 | 0 | 0 | false | true | 1681 | [15, 38, 43, 32, 15, 9, 0, 0] |

## 声明
- 绝对误差（AE/Δ/相对 AE）只作描述性报告，不进入通过/不通过判定
- 采样代理指标只报告、不参与裁决；Rust-only 诊断不进入跨引擎比较
- supported 仅表示 D_valid 需求上三档固定限速的方向与排序一致，不表示数值等价或 7 项轨迹验收
- 被排除需求已从 D_valid 排除，原因是需求级门禁失败
