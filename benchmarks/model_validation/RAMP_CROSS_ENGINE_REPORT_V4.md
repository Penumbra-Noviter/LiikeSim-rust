# `ramp_merging` 跨引擎验证正式报告（T-1149 / ADR-39 / 预注册 v4）

- 状态：**正式矩阵已完成（2026-12-28 01:04 → 2026-12-28 02:33 +0800；report 生成 UTC 2026-12-27T18:33:47Z）**；**总体判定：`supported`**（仅表示 `D_valid` 需求上三档固定限速的方向与排序在两引擎一致；不表示数值等价、精度达标或 7 项轨迹验收）。
- 运行方式：`python -m benchmarks.experiments.cli formal --out runs/v040_formal_v4 --confirm-formal --jobs 4 --port 7200`（默认 v4 profile；本地原始产物：`runs/v040_formal_v4/manifest.json`、`report.json`、`metrics_by_run.csv`、`runs/` 各 attempt；`runs/` 不入库）。
- **运行前锚定（T-1148）**：v4 预注册文件规范化 SHA-256 `71405fb1b7ccd18d394257e5aea5627b7b1402ce37e4dc425934e2897aa7ba4e`；canonical JSON SHA-256 `b6c318dfd8dee6ed5129a45619e5d2f450540b2138df1fc057526ba65b041c9e`；git blob `27fec558c644f15e11361231f5a8d4f9272bd4e4`，锚定于 HEAD `344ebb3`；运行前后重读一致（`preregistration_unchanged=True`），v4 未改。
- **执行概况**：469 个计划任务（3 需求 × 3 臂 ×（Rust 3 种子 + Java 49 重复）+ 1 个 G7 复跑）最终全部有效（469/469 valid；Rust 27 + G7 复跑 1、Java 441 条最新有效记录）；累计 469 个 attempt，旧/失败记录保留为 superseded（0 条）。账本 468/469 期末清空；1 条截断（java/d_high/fixed-60/r17: remaining=3, last_exit_tick=2396），属 d_high `truncate_with_open_ledger` 允许的开放账本（conservation_ok 全 True），不构成 G4 失败；末次出口 tick 范围 1103..2396（<= 2401）。
- **门禁结果（G1–G8）**：G1=True、G2=True、G3=True、G4=True、G5=True、G6=True、G7=True、G8=True。`D_valid = ['d_low', 'd_critical', 'd_high']`；排除需求：无。
- **需求级方向/排序分类**：d_low: direction=direction_full_match, ranking=rank_full_match；d_critical: direction=direction_full_match, ranking=rank_full_match；d_high: direction=direction_full_match, ranking=rank_full_match。
- **主指标两两方向/排序关系**：d_low: 108/90=match, 108/60=match, 90/60=match；d_critical: 108/90=match, 108/60=match, 90/60=match；d_high: 108/90=match, 108/60=match, 90/60=match。
- **结果边界**：AE/Δ/相对 AE 仅作描述性报告，不进入判定；采样代理只报告、Rust-only 诊断不进入跨引擎比较；不改默认标定、`LS_*`、`Cargo.*` 与 highM G1；不声称两引擎数值等价或 7 项轨迹验收。

---

# 跨引擎验证报告（ramp_merging）
- 生成时间: 2026-12-27T18:33:47Z
- 实验指纹 SHA-256: `761494fbc982d52d0ed382cb27d8907e91b6bab1aa8eafd4baeefa4cef0f5f9c`
- profile SHA-256: `bb40aa380f38acf4dce8336e2ba933d70e91ba8b418263ec1fdb55149711eeb2`
- 预注册 SHA-256: `b6c318dfd8dee6ed5129a45619e5d2f450540b2138df1fc057526ba65b041c9e`
- 网络 wrapper SHA-256: `0fd3859a0bbdabd83477a4ba82b8cbbcbc98caf4292b0d517bdb1be652474bff`
- 网络 decoded SHA-256: `c797a8832b0d7359343ca0eb07ae20c95270f814857ce1903989a3575b248c87`
- 引擎指纹 rust: `["b2bb4f7095ee25775a2414d589aa2e9111a0089f1df32ffcc966e8246bb89cbd"]`
- 引擎指纹 java: `["5dbf6b7a53356fe65c0fcbe6d445ffe4d4067a2e36e4fa0632946e291d305d5d"]`

## 总体判定
**verdict: supported**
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
| d_critical | direction_full_match | rank_full_match |
| d_high | direction_full_match | rank_full_match |

## 两两方向/排序 pairs 明细（主指标进入裁决；次级指标仅描述）
| demand | metric | pair | rust_effect | java_effect | relation | in_verdict | rust_diffs | java_CI95 |
|---|---|---|---|---|---|---|---|---|
| d_low | mean_network_edge_travel_time_s | [108.0, 90.0] | v1_faster | v1_faster | match | true | [-1.0146067415730329, -1.623595505617974, -1.5247191011235959] | [-1.04047, -0.592312] |
| d_low | mean_network_edge_travel_time_s | [108.0, 60.0] | v1_faster | v1_faster | match | true | [-3.4123595505617974, -4.54943820224719, -3.7764044943820245] | [-2.61345, -2.02606] |
| d_low | mean_network_edge_travel_time_s | [90.0, 60.0] | v1_faster | v1_faster | match | true | [-2.3977528089887645, -2.925842696629216, -2.2516853932584286] | [-1.83017, -1.17656] |
| d_low | zone_mean_speed_ms | [108.0, 90.0] | v2_faster | v2_faster | match | false | [2.2743269291489625, 3.0640706035998235, 2.8534718667591292] | [1.04823, 1.91571] |
| d_low | zone_mean_speed_ms | [108.0, 60.0] | v2_faster | v2_faster | match | false | [6.052910841526412, 7.109161060266615, 5.790440757125271] | [3.53413, 4.42134] |
| d_low | zone_mean_speed_ms | [90.0, 60.0] | v2_faster | v2_faster | match | false | [3.7785839123774494, 4.045090456666792, 2.936968890366142] | [2.00518, 2.98635] |
| d_critical | mean_network_edge_travel_time_s | [108.0, 90.0] | v1_faster | v1_faster | match | true | [-0.4164473684210499, -2.4921052631578924, -1.2848684210526322] | [-1.66806, -0.945893] |
| d_critical | mean_network_edge_travel_time_s | [108.0, 60.0] | v1_faster | v1_faster | match | true | [-6.0473684210526315, -5.645394736842093, -5.128947368421056] | [-4.08295, -2.94859] |
| d_critical | mean_network_edge_travel_time_s | [90.0, 60.0] | v1_faster | v1_faster | match | true | [-5.630921052631582, -3.1532894736842003, -3.8440789473684234] | [-2.80525, -1.61234] |
| d_critical | zone_mean_speed_ms | [108.0, 90.0] | v2_faster | v2_faster | match | false | [0.1762208163912522, 2.114439350804499, 1.0174028541014923] | [1.21763, 2.22012] |
| d_critical | zone_mean_speed_ms | [108.0, 60.0] | v2_faster | v2_faster | match | false | [4.274377307098966, 4.1447316119597115, 3.9471132858259015] | [3.30747, 4.50988] |
| d_critical | zone_mean_speed_ms | [90.0, 60.0] | v2_faster | v2_faster | match | false | [4.098156490707714, 2.0302922611552123, 2.929710431724409] | [1.55475, 2.82485] |
| d_high | mean_network_edge_travel_time_s | [108.0, 90.0] | v1_faster | v1_faster | match | true | [-1.295266272189341, -1.455029585798819, -1.6940828402366925] | [-2.05673, -1.09864] |
| d_high | mean_network_edge_travel_time_s | [108.0, 60.0] | v1_faster | v1_faster | match | true | [-5.628402366863899, -5.390532544378697, -4.866863905325438] | [-4.60771, -3.32666] |
| d_high | mean_network_edge_travel_time_s | [90.0, 60.0] | v1_faster | v1_faster | match | true | [-4.333136094674558, -3.935502958579878, -3.1727810650887456] | [-3.0721, -1.7069] |
| d_high | zone_mean_speed_ms | [108.0, 90.0] | v2_faster | v2_faster | match | false | [1.0795567681026554, 1.339124622679785, 1.3345255585562814] | [1.18283, 2.3233] |
| d_high | zone_mean_speed_ms | [108.0, 60.0] | v2_faster | v2_faster | match | false | [4.072531554410018, 3.9322601684694973, 3.2866703417011003] | [3.18326, 4.48364] |
| d_high | zone_mean_speed_ms | [90.0, 60.0] | v2_faster | v2_faster | match | false | [2.9929747863073626, 2.5931355457897123, 1.9521447831448189] | [1.41051, 2.75026] |

## 单元绝对误差与原始样本统计（AE/Δ 只作描述，不进入判定）
| demand | arm | limit_kmh | rust_n | rust_mean | rust_min | rust_max | java_n | java_mean | java_sd | java_95%_CI | AE | delta | relative_AE_pct |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| d_low | fixed-108 | 108 | 3 | 14.2307 | 14.0034 | 14.4584 | 49 | 13.7517 | 0.422963 | [13.6303, 13.8732] | 0.478967 | 0.478967 | 3.48296 |
| d_low | fixed-90 | 90 | 3 | 15.6184 | 15.018 | 15.9831 | 49 | 14.5681 | 0.665333 | [14.377, 14.7592] | 1.05022 | 1.05022 | 7.209 |
| d_low | fixed-60 | 60 | 3 | 18.1434 | 17.4157 | 18.7798 | 49 | 16.0715 | 0.939036 | [15.8018, 16.3412] | 2.07195 | 2.07195 | 12.892 |
| d_critical | fixed-108 | 108 | 3 | 19.7412 | 19.4421 | 19.9224 | 49 | 16.2838 | 0.766923 | [16.0636, 16.5041] | 3.45739 | 3.45739 | 21.232 |
| d_critical | fixed-90 | 90 | 3 | 21.139 | 20.3388 | 21.9342 | 49 | 17.5908 | 1.01497 | [17.2993, 17.8824] | 3.54822 | 3.54822 | 20.1708 |
| d_critical | fixed-60 | 60 | 3 | 25.3485 | 24.9882 | 25.9697 | 49 | 19.7996 | 1.83364 | [19.2729, 20.3263] | 5.54885 | 5.54885 | 28.025 |
| d_high | fixed-108 | 108 | 3 | 20.2501 | 19.6592 | 21.1533 | 49 | 17.4552 | 1.03325 | [17.1584, 17.752] | 2.79493 | 2.79493 | 16.012 |
| d_high | fixed-90 | 90 | 3 | 21.7316 | 20.9544 | 22.8473 | 49 | 19.0329 | 1.33481 | [18.6495, 19.4163] | 2.6987 | 2.6987 | 14.1792 |
| d_high | fixed-60 | 60 | 3 | 25.5454 | 25.2876 | 26.0201 | 49 | 21.4224 | 1.99778 | [20.8485, 21.9962] | 4.12301 | 4.12301 | 19.2463 |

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
| java | d_low | fixed-108 | r1 | 133 | 0 | 133 | 0 | 0 | false | true | 1261 | [18, 34, 40, 37, 4, 0, 0, 0] |
| java | d_low | fixed-108 | r2 | 94 | 0 | 94 | 0 | 0 | false | true | 1129 | [15, 27, 27, 25, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r3 | 107 | 0 | 107 | 0 | 0 | false | true | 1158 | [17, 22, 35, 33, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r4 | 94 | 0 | 94 | 0 | 0 | false | true | 1143 | [11, 27, 36, 20, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r5 | 96 | 0 | 96 | 0 | 0 | false | true | 1202 | [11, 34, 25, 25, 1, 0, 0, 0] |
| java | d_low | fixed-108 | r6 | 108 | 0 | 108 | 0 | 0 | false | true | 1162 | [13, 34, 36, 25, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r7 | 102 | 0 | 102 | 0 | 0 | false | true | 1155 | [9, 33, 31, 29, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r8 | 97 | 0 | 97 | 0 | 0 | false | true | 1137 | [12, 26, 32, 27, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r9 | 111 | 0 | 111 | 0 | 0 | false | true | 1192 | [18, 33, 32, 28, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r10 | 106 | 0 | 106 | 0 | 0 | false | true | 1103 | [16, 33, 41, 16, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r11 | 96 | 0 | 96 | 0 | 0 | false | true | 1168 | [16, 30, 27, 23, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r12 | 109 | 0 | 109 | 0 | 0 | false | true | 1201 | [20, 34, 20, 35, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r13 | 84 | 0 | 84 | 0 | 0 | false | true | 1130 | [12, 28, 24, 20, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r14 | 112 | 0 | 112 | 0 | 0 | false | true | 1149 | [17, 37, 32, 26, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r15 | 109 | 0 | 109 | 0 | 0 | false | true | 1169 | [19, 30, 34, 26, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r16 | 101 | 0 | 101 | 0 | 0 | false | true | 1144 | [14, 30, 28, 29, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r17 | 123 | 0 | 123 | 0 | 0 | false | true | 1143 | [20, 34, 39, 30, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r18 | 86 | 0 | 86 | 0 | 0 | false | true | 1128 | [13, 25, 30, 18, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r19 | 109 | 0 | 109 | 0 | 0 | false | true | 1192 | [12, 40, 27, 30, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r20 | 92 | 0 | 92 | 0 | 0 | false | true | 1144 | [11, 31, 27, 23, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r21 | 112 | 0 | 112 | 0 | 0 | false | true | 1245 | [14, 35, 30, 30, 3, 0, 0, 0] |
| java | d_low | fixed-108 | r22 | 94 | 0 | 94 | 0 | 0 | false | true | 1163 | [17, 25, 25, 27, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r23 | 98 | 0 | 98 | 0 | 0 | false | true | 1160 | [14, 35, 26, 23, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r24 | 105 | 0 | 105 | 0 | 0 | false | true | 1141 | [17, 27, 38, 23, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r25 | 92 | 0 | 92 | 0 | 0 | false | true | 1137 | [14, 30, 22, 26, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r26 | 118 | 0 | 118 | 0 | 0 | false | true | 1256 | [18, 30, 34, 33, 3, 0, 0, 0] |
| java | d_low | fixed-108 | r27 | 91 | 0 | 91 | 0 | 0 | false | true | 1138 | [13, 29, 27, 22, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r28 | 103 | 0 | 103 | 0 | 0 | false | true | 1196 | [9, 30, 32, 32, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r29 | 99 | 0 | 99 | 0 | 0 | false | true | 1127 | [15, 31, 37, 16, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r30 | 90 | 0 | 90 | 0 | 0 | false | true | 1142 | [14, 24, 30, 22, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r31 | 128 | 0 | 128 | 0 | 0 | false | true | 1250 | [16, 38, 36, 35, 3, 0, 0, 0] |
| java | d_low | fixed-108 | r32 | 110 | 0 | 110 | 0 | 0 | false | true | 1173 | [13, 30, 35, 32, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r33 | 77 | 0 | 77 | 0 | 0 | false | true | 1189 | [15, 13, 21, 28, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r34 | 106 | 0 | 106 | 0 | 0 | false | true | 1149 | [12, 40, 29, 25, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r35 | 115 | 0 | 115 | 0 | 0 | false | true | 1180 | [19, 29, 35, 32, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r36 | 101 | 0 | 101 | 0 | 0 | false | true | 1196 | [17, 27, 29, 28, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r37 | 108 | 0 | 108 | 0 | 0 | false | true | 1150 | [16, 33, 33, 26, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r38 | 89 | 0 | 89 | 0 | 0 | false | true | 1148 | [6, 26, 31, 26, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r39 | 93 | 0 | 93 | 0 | 0 | false | true | 1188 | [14, 31, 22, 26, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r40 | 95 | 0 | 95 | 0 | 0 | false | true | 1156 | [6, 27, 35, 27, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r41 | 85 | 0 | 85 | 0 | 0 | false | true | 1139 | [7, 29, 28, 21, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r42 | 101 | 0 | 101 | 0 | 0 | false | true | 1153 | [17, 29, 35, 20, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r43 | 105 | 0 | 105 | 0 | 0 | false | true | 1154 | [16, 35, 29, 25, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r44 | 92 | 0 | 92 | 0 | 0 | false | true | 1146 | [16, 23, 29, 24, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r45 | 87 | 0 | 87 | 0 | 0 | false | true | 1147 | [11, 24, 28, 24, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r46 | 97 | 0 | 97 | 0 | 0 | false | true | 1189 | [19, 25, 25, 28, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r47 | 91 | 0 | 91 | 0 | 0 | false | true | 1143 | [12, 28, 32, 19, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r48 | 82 | 0 | 82 | 0 | 0 | false | true | 1113 | [18, 22, 25, 17, 0, 0, 0, 0] |
| java | d_low | fixed-108 | r49 | 96 | 0 | 96 | 0 | 0 | false | true | 1193 | [15, 23, 33, 25, 0, 0, 0, 0] |
| rust | d_low | fixed-90 | default | 89 | 0 | 89 | 0 | 0 | false | true | 1157 | [9, 32, 32, 16, 0, 0, 0, 0] |
| rust | d_low | fixed-90 | 7 | 89 | 0 | 89 | 0 | 0 | false | true | 1173 | [10, 28, 34, 17, 0, 0, 0, 0] |
| rust | d_low | fixed-90 | 17 | 89 | 0 | 89 | 0 | 0 | false | true | 1158 | [9, 30, 33, 17, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r1 | 98 | 0 | 98 | 0 | 0 | false | true | 1165 | [14, 25, 33, 26, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r2 | 121 | 0 | 121 | 0 | 0 | false | true | 1342 | [18, 25, 31, 39, 8, 0, 0, 0] |
| java | d_low | fixed-90 | r3 | 132 | 0 | 132 | 0 | 0 | false | true | 1266 | [19, 39, 35, 35, 4, 0, 0, 0] |
| java | d_low | fixed-90 | r4 | 97 | 0 | 97 | 0 | 0 | false | true | 1144 | [12, 26, 31, 28, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r5 | 114 | 0 | 114 | 0 | 0 | false | true | 1243 | [17, 31, 33, 30, 3, 0, 0, 0] |
| java | d_low | fixed-90 | r6 | 98 | 0 | 98 | 0 | 0 | false | true | 1172 | [11, 27, 30, 30, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r7 | 122 | 0 | 122 | 0 | 0 | false | true | 1259 | [12, 32, 36, 38, 4, 0, 0, 0] |
| java | d_low | fixed-90 | r8 | 107 | 0 | 107 | 0 | 0 | false | true | 1238 | [15, 32, 27, 31, 2, 0, 0, 0] |
| java | d_low | fixed-90 | r9 | 94 | 0 | 94 | 0 | 0 | false | true | 1176 | [15, 32, 33, 14, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r10 | 91 | 0 | 91 | 0 | 0 | false | true | 1147 | [14, 34, 19, 24, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r11 | 105 | 0 | 105 | 0 | 0 | false | true | 1230 | [17, 39, 26, 21, 2, 0, 0, 0] |
| java | d_low | fixed-90 | r12 | 119 | 0 | 119 | 0 | 0 | false | true | 1167 | [14, 38, 36, 31, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r13 | 102 | 0 | 102 | 0 | 0 | false | true | 1275 | [14, 26, 29, 29, 4, 0, 0, 0] |
| java | d_low | fixed-90 | r14 | 96 | 0 | 96 | 0 | 0 | false | true | 1182 | [14, 28, 25, 29, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r15 | 86 | 0 | 86 | 0 | 0 | false | true | 1129 | [19, 27, 22, 18, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r16 | 109 | 0 | 109 | 0 | 0 | false | true | 1173 | [8, 34, 34, 33, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r17 | 95 | 0 | 95 | 0 | 0 | false | true | 1176 | [17, 20, 32, 26, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r18 | 98 | 0 | 98 | 0 | 0 | false | true | 1165 | [10, 39, 34, 15, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r19 | 102 | 0 | 102 | 0 | 0 | false | true | 1227 | [15, 29, 31, 25, 2, 0, 0, 0] |
| java | d_low | fixed-90 | r20 | 92 | 0 | 92 | 0 | 0 | false | true | 1151 | [13, 23, 33, 23, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r21 | 100 | 0 | 100 | 0 | 0 | false | true | 1194 | [10, 31, 28, 31, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r22 | 90 | 0 | 90 | 0 | 0 | false | true | 1168 | [16, 27, 26, 21, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r23 | 111 | 0 | 111 | 0 | 0 | false | true | 1215 | [15, 25, 33, 37, 1, 0, 0, 0] |
| java | d_low | fixed-90 | r24 | 105 | 0 | 105 | 0 | 0 | false | true | 1199 | [15, 32, 33, 25, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r25 | 94 | 0 | 94 | 0 | 0 | false | true | 1166 | [14, 32, 27, 21, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r26 | 127 | 0 | 127 | 0 | 0 | false | true | 1279 | [19, 35, 36, 32, 5, 0, 0, 0] |
| java | d_low | fixed-90 | r27 | 111 | 0 | 111 | 0 | 0 | false | true | 1183 | [15, 32, 31, 33, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r28 | 86 | 0 | 86 | 0 | 0 | false | true | 1145 | [11, 21, 30, 24, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r29 | 106 | 0 | 106 | 0 | 0 | false | true | 1190 | [17, 29, 28, 32, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r30 | 106 | 0 | 106 | 0 | 0 | false | true | 1194 | [14, 32, 31, 29, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r31 | 99 | 0 | 99 | 0 | 0 | false | true | 1162 | [12, 21, 33, 33, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r32 | 117 | 0 | 117 | 0 | 0 | false | true | 1384 | [19, 32, 31, 26, 9, 0, 0, 0] |
| java | d_low | fixed-90 | r33 | 105 | 0 | 105 | 0 | 0 | false | true | 1147 | [15, 34, 34, 22, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r34 | 96 | 0 | 96 | 0 | 0 | false | true | 1165 | [11, 33, 28, 24, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r35 | 90 | 0 | 90 | 0 | 0 | false | true | 1175 | [16, 25, 27, 22, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r36 | 102 | 0 | 102 | 0 | 0 | false | true | 1192 | [11, 29, 31, 31, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r37 | 107 | 0 | 107 | 0 | 0 | false | true | 1151 | [13, 34, 33, 27, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r38 | 103 | 0 | 103 | 0 | 0 | false | true | 1159 | [12, 32, 27, 32, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r39 | 106 | 0 | 106 | 0 | 0 | false | true | 1180 | [18, 31, 27, 30, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r40 | 100 | 0 | 100 | 0 | 0 | false | true | 1274 | [9, 19, 34, 34, 4, 0, 0, 0] |
| java | d_low | fixed-90 | r41 | 96 | 0 | 96 | 0 | 0 | false | true | 1182 | [6, 34, 27, 29, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r42 | 91 | 0 | 91 | 0 | 0 | false | true | 1221 | [5, 26, 37, 22, 1, 0, 0, 0] |
| java | d_low | fixed-90 | r43 | 119 | 0 | 119 | 0 | 0 | false | true | 1225 | [15, 31, 40, 31, 2, 0, 0, 0] |
| java | d_low | fixed-90 | r44 | 105 | 0 | 105 | 0 | 0 | false | true | 1173 | [10, 32, 35, 28, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r45 | 109 | 0 | 109 | 0 | 0 | false | true | 1141 | [14, 38, 34, 23, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r46 | 100 | 0 | 100 | 0 | 0 | false | true | 1180 | [10, 29, 33, 28, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r47 | 91 | 0 | 91 | 0 | 0 | false | true | 1134 | [10, 30, 32, 19, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r48 | 99 | 0 | 99 | 0 | 0 | false | true | 1160 | [8, 25, 36, 30, 0, 0, 0, 0] |
| java | d_low | fixed-90 | r49 | 86 | 0 | 86 | 0 | 0 | false | true | 1180 | [12, 28, 24, 22, 0, 0, 0, 0] |
| rust | d_low | fixed-60 | default | 89 | 0 | 89 | 0 | 0 | false | true | 1177 | [8, 30, 34, 17, 0, 0, 0, 0] |
| rust | d_low | fixed-60 | 7 | 89 | 0 | 89 | 0 | 0 | false | true | 1198 | [7, 27, 36, 19, 0, 0, 0, 0] |
| rust | d_low | fixed-60 | 17 | 89 | 0 | 89 | 0 | 0 | false | true | 1158 | [7, 28, 35, 19, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r1 | 98 | 0 | 98 | 0 | 0 | false | true | 1200 | [11, 32, 21, 34, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r2 | 111 | 0 | 111 | 0 | 0 | false | true | 1205 | [14, 39, 29, 28, 1, 0, 0, 0] |
| java | d_low | fixed-60 | r3 | 105 | 0 | 105 | 0 | 0 | false | true | 1156 | [14, 34, 32, 25, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r4 | 113 | 0 | 113 | 0 | 0 | false | true | 1208 | [19, 27, 30, 36, 1, 0, 0, 0] |
| java | d_low | fixed-60 | r5 | 81 | 0 | 81 | 0 | 0 | false | true | 1127 | [12, 29, 20, 20, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r6 | 96 | 0 | 96 | 0 | 0 | false | true | 1233 | [16, 23, 22, 33, 2, 0, 0, 0] |
| java | d_low | fixed-60 | r7 | 97 | 0 | 97 | 0 | 0 | false | true | 1143 | [13, 26, 36, 22, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r8 | 98 | 0 | 98 | 0 | 0 | false | true | 1216 | [9, 33, 28, 27, 1, 0, 0, 0] |
| java | d_low | fixed-60 | r9 | 91 | 0 | 91 | 0 | 0 | false | true | 1200 | [9, 28, 29, 25, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r10 | 111 | 0 | 111 | 0 | 0 | false | true | 1215 | [9, 35, 38, 27, 2, 0, 0, 0] |
| java | d_low | fixed-60 | r11 | 105 | 0 | 105 | 0 | 0 | false | true | 1179 | [12, 38, 30, 25, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r12 | 109 | 0 | 109 | 0 | 0 | false | true | 1184 | [10, 39, 28, 32, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r13 | 87 | 0 | 87 | 0 | 0 | false | true | 1138 | [17, 22, 23, 25, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r14 | 100 | 0 | 100 | 0 | 0 | false | true | 1198 | [9, 27, 27, 37, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r15 | 94 | 0 | 94 | 0 | 0 | false | true | 1150 | [11, 32, 22, 29, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r16 | 94 | 0 | 94 | 0 | 0 | false | true | 1145 | [16, 35, 23, 20, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r17 | 112 | 0 | 112 | 0 | 0 | false | true | 1152 | [10, 35, 36, 31, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r18 | 100 | 0 | 100 | 0 | 0 | false | true | 1140 | [15, 32, 30, 23, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r19 | 100 | 0 | 100 | 0 | 0 | false | true | 1166 | [11, 36, 27, 26, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r20 | 93 | 0 | 93 | 0 | 0 | false | true | 1219 | [12, 21, 33, 25, 2, 0, 0, 0] |
| java | d_low | fixed-60 | r21 | 102 | 0 | 102 | 0 | 0 | false | true | 1245 | [12, 31, 29, 25, 5, 0, 0, 0] |
| java | d_low | fixed-60 | r22 | 107 | 0 | 107 | 0 | 0 | false | true | 1271 | [11, 24, 36, 32, 4, 0, 0, 0] |
| java | d_low | fixed-60 | r23 | 100 | 0 | 100 | 0 | 0 | false | true | 1383 | [13, 21, 26, 30, 10, 0, 0, 0] |
| java | d_low | fixed-60 | r24 | 92 | 0 | 92 | 0 | 0 | false | true | 1158 | [13, 23, 30, 26, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r25 | 112 | 0 | 112 | 0 | 0 | false | true | 1242 | [11, 39, 33, 26, 3, 0, 0, 0] |
| java | d_low | fixed-60 | r26 | 105 | 0 | 105 | 0 | 0 | false | true | 1322 | [11, 37, 27, 25, 5, 0, 0, 0] |
| java | d_low | fixed-60 | r27 | 100 | 0 | 100 | 0 | 0 | false | true | 1189 | [14, 31, 28, 27, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r28 | 100 | 0 | 100 | 0 | 0 | false | true | 1168 | [7, 34, 30, 29, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r29 | 103 | 0 | 103 | 0 | 0 | false | true | 1277 | [13, 27, 30, 26, 7, 0, 0, 0] |
| java | d_low | fixed-60 | r30 | 111 | 0 | 111 | 0 | 0 | false | true | 1338 | [10, 22, 31, 38, 10, 0, 0, 0] |
| java | d_low | fixed-60 | r31 | 98 | 0 | 98 | 0 | 0 | false | true | 1209 | [11, 32, 26, 28, 1, 0, 0, 0] |
| java | d_low | fixed-60 | r32 | 106 | 0 | 106 | 0 | 0 | false | true | 1164 | [14, 32, 36, 24, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r33 | 108 | 0 | 108 | 0 | 0 | false | true | 1290 | [16, 22, 30, 34, 6, 0, 0, 0] |
| java | d_low | fixed-60 | r34 | 102 | 0 | 102 | 0 | 0 | false | true | 1254 | [15, 31, 28, 26, 2, 0, 0, 0] |
| java | d_low | fixed-60 | r35 | 98 | 0 | 98 | 0 | 0 | false | true | 1158 | [17, 26, 33, 22, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r36 | 95 | 0 | 95 | 0 | 0 | false | true | 1208 | [17, 33, 28, 16, 1, 0, 0, 0] |
| java | d_low | fixed-60 | r37 | 100 | 0 | 100 | 0 | 0 | false | true | 1167 | [10, 25, 36, 29, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r38 | 97 | 0 | 97 | 0 | 0 | false | true | 1221 | [18, 27, 27, 24, 1, 0, 0, 0] |
| java | d_low | fixed-60 | r39 | 111 | 0 | 111 | 0 | 0 | false | true | 1320 | [15, 28, 39, 24, 5, 0, 0, 0] |
| java | d_low | fixed-60 | r40 | 96 | 0 | 96 | 0 | 0 | false | true | 1228 | [8, 32, 28, 26, 2, 0, 0, 0] |
| java | d_low | fixed-60 | r41 | 100 | 0 | 100 | 0 | 0 | false | true | 1273 | [13, 27, 32, 24, 4, 0, 0, 0] |
| java | d_low | fixed-60 | r42 | 102 | 0 | 102 | 0 | 0 | false | true | 1216 | [12, 32, 27, 30, 1, 0, 0, 0] |
| java | d_low | fixed-60 | r43 | 87 | 0 | 87 | 0 | 0 | false | true | 1241 | [10, 25, 22, 28, 2, 0, 0, 0] |
| java | d_low | fixed-60 | r44 | 116 | 0 | 116 | 0 | 0 | false | true | 1401 | [17, 34, 31, 24, 10, 0, 0, 0] |
| java | d_low | fixed-60 | r45 | 90 | 0 | 90 | 0 | 0 | false | true | 1208 | [12, 32, 24, 21, 1, 0, 0, 0] |
| java | d_low | fixed-60 | r46 | 89 | 0 | 89 | 0 | 0 | false | true | 1133 | [13, 28, 24, 24, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r47 | 101 | 0 | 101 | 0 | 0 | false | true | 1225 | [19, 26, 28, 27, 1, 0, 0, 0] |
| java | d_low | fixed-60 | r48 | 84 | 0 | 84 | 0 | 0 | false | true | 1137 | [10, 28, 29, 17, 0, 0, 0, 0] |
| java | d_low | fixed-60 | r49 | 105 | 0 | 105 | 0 | 0 | false | true | 1202 | [7, 32, 34, 31, 1, 0, 0, 0] |
| rust | d_critical | fixed-108 | default | 152 | 0 | 152 | 0 | 0 | false | true | 1681 | [15, 38, 43, 32, 15, 9, 0, 0] |
| rust | d_critical | fixed-108 | 7 | 152 | 0 | 152 | 0 | 0 | false | true | 1710 | [17, 37, 43, 29, 15, 11, 0, 0] |
| rust | d_critical | fixed-108 | 17 | 152 | 0 | 152 | 0 | 0 | false | true | 1660 | [16, 37, 44, 31, 16, 8, 0, 0] |
| java | d_critical | fixed-108 | r1 | 157 | 0 | 157 | 0 | 0 | false | true | 1260 | [20, 45, 44, 43, 5, 0, 0, 0] |
| java | d_critical | fixed-108 | r2 | 161 | 0 | 161 | 0 | 0 | false | true | 1572 | [18, 46, 39, 38, 16, 4, 0, 0] |
| java | d_critical | fixed-108 | r3 | 169 | 0 | 169 | 0 | 0 | false | true | 1603 | [17, 39, 41, 49, 17, 6, 0, 0] |
| java | d_critical | fixed-108 | r4 | 167 | 0 | 167 | 0 | 0 | false | true | 1364 | [23, 49, 45, 41, 9, 0, 0, 0] |
| java | d_critical | fixed-108 | r5 | 144 | 0 | 144 | 0 | 0 | false | true | 1417 | [14, 46, 41, 31, 12, 0, 0, 0] |
| java | d_critical | fixed-108 | r6 | 151 | 0 | 151 | 0 | 0 | false | true | 1432 | [22, 44, 37, 35, 13, 0, 0, 0] |
| java | d_critical | fixed-108 | r7 | 159 | 0 | 159 | 0 | 0 | false | true | 1289 | [23, 40, 47, 41, 8, 0, 0, 0] |
| java | d_critical | fixed-108 | r8 | 146 | 0 | 146 | 0 | 0 | false | true | 1376 | [20, 37, 39, 40, 10, 0, 0, 0] |
| java | d_critical | fixed-108 | r9 | 177 | 0 | 177 | 0 | 0 | false | true | 1564 | [23, 48, 40, 46, 16, 4, 0, 0] |
| java | d_critical | fixed-108 | r10 | 186 | 0 | 186 | 0 | 0 | false | true | 1610 | [18, 51, 46, 47, 18, 6, 0, 0] |
| java | d_critical | fixed-108 | r11 | 171 | 0 | 171 | 0 | 0 | false | true | 1442 | [20, 45, 46, 43, 17, 0, 0, 0] |
| java | d_critical | fixed-108 | r12 | 156 | 0 | 156 | 0 | 0 | false | true | 1448 | [25, 46, 44, 28, 13, 0, 0, 0] |
| java | d_critical | fixed-108 | r13 | 178 | 0 | 178 | 0 | 0 | false | true | 1688 | [19, 47, 39, 47, 16, 10, 0, 0] |
| java | d_critical | fixed-108 | r14 | 183 | 0 | 183 | 0 | 0 | false | true | 1714 | [21, 45, 45, 44, 17, 11, 0, 0] |
| java | d_critical | fixed-108 | r15 | 143 | 0 | 143 | 0 | 0 | false | true | 1221 | [19, 42, 41, 39, 2, 0, 0, 0] |
| java | d_critical | fixed-108 | r16 | 145 | 0 | 145 | 0 | 0 | false | true | 1215 | [18, 44, 41, 40, 2, 0, 0, 0] |
| java | d_critical | fixed-108 | r17 | 155 | 0 | 155 | 0 | 0 | false | true | 1338 | [22, 41, 47, 37, 8, 0, 0, 0] |
| java | d_critical | fixed-108 | r18 | 156 | 0 | 156 | 0 | 0 | false | true | 1405 | [19, 37, 44, 44, 12, 0, 0, 0] |
| java | d_critical | fixed-108 | r19 | 162 | 0 | 162 | 0 | 0 | false | true | 1689 | [16, 42, 45, 33, 16, 10, 0, 0] |
| java | d_critical | fixed-108 | r20 | 169 | 0 | 169 | 0 | 0 | false | true | 1510 | [23, 43, 42, 44, 16, 1, 0, 0] |
| java | d_critical | fixed-108 | r21 | 152 | 0 | 152 | 0 | 0 | false | true | 1378 | [14, 42, 45, 39, 12, 0, 0, 0] |
| java | d_critical | fixed-108 | r22 | 174 | 0 | 174 | 0 | 0 | false | true | 1571 | [23, 42, 47, 41, 17, 4, 0, 0] |
| java | d_critical | fixed-108 | r23 | 168 | 0 | 168 | 0 | 0 | false | true | 1441 | [23, 42, 45, 42, 16, 0, 0, 0] |
| java | d_critical | fixed-108 | r24 | 161 | 0 | 161 | 0 | 0 | false | true | 1435 | [20, 42, 48, 38, 13, 0, 0, 0] |
| java | d_critical | fixed-108 | r25 | 172 | 0 | 172 | 0 | 0 | false | true | 1395 | [21, 45, 49, 43, 14, 0, 0, 0] |
| java | d_critical | fixed-108 | r26 | 149 | 0 | 149 | 0 | 0 | false | true | 1461 | [19, 47, 39, 30, 14, 0, 0, 0] |
| java | d_critical | fixed-108 | r27 | 162 | 0 | 162 | 0 | 0 | false | true | 1452 | [23, 50, 42, 33, 14, 0, 0, 0] |
| java | d_critical | fixed-108 | r28 | 156 | 0 | 156 | 0 | 0 | false | true | 1262 | [20, 48, 44, 40, 4, 0, 0, 0] |
| java | d_critical | fixed-108 | r29 | 156 | 0 | 156 | 0 | 0 | false | true | 1451 | [17, 37, 38, 48, 16, 0, 0, 0] |
| java | d_critical | fixed-108 | r30 | 150 | 0 | 150 | 0 | 0 | false | true | 1416 | [17, 42, 41, 38, 12, 0, 0, 0] |
| java | d_critical | fixed-108 | r31 | 156 | 0 | 156 | 0 | 0 | false | true | 1404 | [23, 42, 47, 33, 11, 0, 0, 0] |
| java | d_critical | fixed-108 | r32 | 144 | 0 | 144 | 0 | 0 | false | true | 1360 | [20, 36, 44, 35, 9, 0, 0, 0] |
| java | d_critical | fixed-108 | r33 | 173 | 0 | 173 | 0 | 0 | false | true | 1682 | [18, 42, 42, 43, 18, 10, 0, 0] |
| java | d_critical | fixed-108 | r34 | 162 | 0 | 162 | 0 | 0 | false | true | 1491 | [22, 42, 41, 40, 17, 0, 0, 0] |
| java | d_critical | fixed-108 | r35 | 154 | 0 | 154 | 0 | 0 | false | true | 1554 | [13, 39, 41, 42, 16, 3, 0, 0] |
| java | d_critical | fixed-108 | r36 | 160 | 0 | 160 | 0 | 0 | false | true | 1473 | [21, 45, 45, 34, 15, 0, 0, 0] |
| java | d_critical | fixed-108 | r37 | 134 | 0 | 134 | 0 | 0 | false | true | 1355 | [19, 29, 37, 40, 9, 0, 0, 0] |
| java | d_critical | fixed-108 | r38 | 160 | 0 | 160 | 0 | 0 | false | true | 1310 | [20, 45, 47, 40, 8, 0, 0, 0] |
| java | d_critical | fixed-108 | r39 | 144 | 0 | 144 | 0 | 0 | false | true | 1369 | [17, 39, 40, 39, 9, 0, 0, 0] |
| java | d_critical | fixed-108 | r40 | 154 | 0 | 154 | 0 | 0 | false | true | 1469 | [17, 40, 43, 40, 14, 0, 0, 0] |
| java | d_critical | fixed-108 | r41 | 149 | 0 | 149 | 0 | 0 | false | true | 1246 | [22, 45, 40, 39, 3, 0, 0, 0] |
| java | d_critical | fixed-108 | r42 | 172 | 0 | 172 | 0 | 0 | false | true | 1823 | [16, 42, 42, 38, 17, 15, 2, 0] |
| java | d_critical | fixed-108 | r43 | 159 | 0 | 159 | 0 | 0 | false | true | 1518 | [20, 43, 43, 36, 16, 1, 0, 0] |
| java | d_critical | fixed-108 | r44 | 171 | 0 | 171 | 0 | 0 | false | true | 1602 | [19, 40, 46, 42, 18, 6, 0, 0] |
| java | d_critical | fixed-108 | r45 | 145 | 0 | 145 | 0 | 0 | false | true | 1286 | [18, 45, 43, 34, 5, 0, 0, 0] |
| java | d_critical | fixed-108 | r46 | 167 | 0 | 167 | 0 | 0 | false | true | 1392 | [20, 44, 45, 45, 13, 0, 0, 0] |
| java | d_critical | fixed-108 | r47 | 162 | 0 | 162 | 0 | 0 | false | true | 1510 | [21, 45, 45, 35, 15, 1, 0, 0] |
| java | d_critical | fixed-108 | r48 | 154 | 0 | 154 | 0 | 0 | false | true | 1367 | [21, 36, 44, 44, 9, 0, 0, 0] |
| java | d_critical | fixed-108 | r49 | 160 | 0 | 160 | 0 | 0 | false | true | 1411 | [21, 42, 48, 38, 11, 0, 0, 0] |
| rust | d_critical | fixed-90 | default | 152 | 0 | 152 | 0 | 0 | false | true | 1699 | [13, 41, 41, 32, 15, 10, 0, 0] |
| rust | d_critical | fixed-90 | 7 | 152 | 0 | 152 | 0 | 0 | false | true | 1749 | [16, 33, 43, 32, 16, 12, 0, 0] |
| rust | d_critical | fixed-90 | 17 | 152 | 0 | 152 | 0 | 0 | false | true | 1725 | [15, 36, 44, 31, 15, 11, 0, 0] |
| java | d_critical | fixed-90 | r1 | 154 | 0 | 154 | 0 | 0 | false | true | 1375 | [21, 44, 43, 36, 10, 0, 0, 0] |
| java | d_critical | fixed-90 | r2 | 151 | 0 | 151 | 0 | 0 | false | true | 1472 | [17, 39, 44, 36, 15, 0, 0, 0] |
| java | d_critical | fixed-90 | r3 | 150 | 0 | 150 | 0 | 0 | false | true | 1289 | [19, 43, 45, 38, 5, 0, 0, 0] |
| java | d_critical | fixed-90 | r4 | 148 | 0 | 148 | 0 | 0 | false | true | 1223 | [20, 40, 44, 42, 2, 0, 0, 0] |
| java | d_critical | fixed-90 | r5 | 157 | 0 | 157 | 0 | 0 | false | true | 1362 | [25, 42, 44, 37, 9, 0, 0, 0] |
| java | d_critical | fixed-90 | r6 | 176 | 0 | 176 | 0 | 0 | false | true | 1594 | [17, 46, 43, 46, 19, 5, 0, 0] |
| java | d_critical | fixed-90 | r7 | 158 | 0 | 158 | 0 | 0 | false | true | 1288 | [20, 47, 39, 44, 8, 0, 0, 0] |
| java | d_critical | fixed-90 | r8 | 155 | 0 | 155 | 0 | 0 | false | true | 1245 | [17, 39, 46, 49, 4, 0, 0, 0] |
| java | d_critical | fixed-90 | r9 | 153 | 0 | 153 | 0 | 0 | false | true | 1437 | [18, 41, 43, 38, 13, 0, 0, 0] |
| java | d_critical | fixed-90 | r10 | 167 | 0 | 167 | 0 | 0 | false | true | 1483 | [21, 49, 39, 43, 15, 0, 0, 0] |
| java | d_critical | fixed-90 | r11 | 163 | 0 | 163 | 0 | 0 | false | true | 1510 | [21, 38, 41, 42, 20, 1, 0, 0] |
| java | d_critical | fixed-90 | r12 | 140 | 0 | 140 | 0 | 0 | false | true | 1340 | [18, 38, 36, 40, 8, 0, 0, 0] |
| java | d_critical | fixed-90 | r13 | 161 | 0 | 161 | 0 | 0 | false | true | 1606 | [19, 44, 41, 35, 16, 6, 0, 0] |
| java | d_critical | fixed-90 | r14 | 146 | 0 | 146 | 0 | 0 | false | true | 1324 | [22, 40, 35, 40, 9, 0, 0, 0] |
| java | d_critical | fixed-90 | r15 | 170 | 0 | 170 | 0 | 0 | false | true | 1694 | [19, 43, 41, 40, 17, 10, 0, 0] |
| java | d_critical | fixed-90 | r16 | 155 | 0 | 155 | 0 | 0 | false | true | 1357 | [16, 42, 38, 48, 11, 0, 0, 0] |
| java | d_critical | fixed-90 | r17 | 150 | 0 | 150 | 0 | 0 | false | true | 1308 | [22, 39, 42, 40, 7, 0, 0, 0] |
| java | d_critical | fixed-90 | r18 | 151 | 0 | 151 | 0 | 0 | false | true | 1367 | [20, 42, 41, 39, 9, 0, 0, 0] |
| java | d_critical | fixed-90 | r19 | 153 | 0 | 153 | 0 | 0 | false | true | 1382 | [20, 42, 45, 36, 10, 0, 0, 0] |
| java | d_critical | fixed-90 | r20 | 183 | 0 | 183 | 0 | 0 | false | true | 1531 | [21, 45, 46, 50, 19, 2, 0, 0] |
| java | d_critical | fixed-90 | r21 | 137 | 0 | 137 | 0 | 0 | false | true | 1322 | [18, 41, 38, 33, 7, 0, 0, 0] |
| java | d_critical | fixed-90 | r22 | 160 | 0 | 160 | 0 | 0 | false | true | 1361 | [20, 41, 43, 45, 11, 0, 0, 0] |
| java | d_critical | fixed-90 | r23 | 133 | 0 | 133 | 0 | 0 | false | true | 1341 | [15, 32, 46, 33, 7, 0, 0, 0] |
| java | d_critical | fixed-90 | r24 | 163 | 0 | 163 | 0 | 0 | false | true | 1487 | [18, 37, 43, 45, 20, 0, 0, 0] |
| java | d_critical | fixed-90 | r25 | 169 | 0 | 169 | 0 | 0 | false | true | 1390 | [23, 48, 46, 42, 10, 0, 0, 0] |
| java | d_critical | fixed-90 | r26 | 141 | 0 | 141 | 0 | 0 | false | true | 1427 | [15, 35, 37, 42, 12, 0, 0, 0] |
| java | d_critical | fixed-90 | r27 | 155 | 0 | 155 | 0 | 0 | false | true | 1487 | [19, 43, 34, 43, 16, 0, 0, 0] |
| java | d_critical | fixed-90 | r28 | 166 | 0 | 166 | 0 | 0 | false | true | 1545 | [21, 41, 42, 43, 16, 3, 0, 0] |
| java | d_critical | fixed-90 | r29 | 163 | 0 | 163 | 0 | 0 | false | true | 1408 | [19, 46, 47, 40, 11, 0, 0, 0] |
| java | d_critical | fixed-90 | r30 | 164 | 0 | 164 | 0 | 0 | false | true | 1529 | [18, 48, 40, 39, 17, 2, 0, 0] |
| java | d_critical | fixed-90 | r31 | 159 | 0 | 159 | 0 | 0 | false | true | 1487 | [20, 43, 38, 39, 19, 0, 0, 0] |
| java | d_critical | fixed-90 | r32 | 151 | 0 | 151 | 0 | 0 | false | true | 1372 | [19, 43, 39, 39, 11, 0, 0, 0] |
| java | d_critical | fixed-90 | r33 | 178 | 0 | 178 | 0 | 0 | false | true | 1510 | [21, 44, 47, 47, 18, 1, 0, 0] |
| java | d_critical | fixed-90 | r34 | 166 | 0 | 166 | 0 | 0 | false | true | 1555 | [21, 45, 42, 40, 15, 3, 0, 0] |
| java | d_critical | fixed-90 | r35 | 197 | 0 | 197 | 0 | 0 | false | true | 1831 | [21, 47, 44, 47, 22, 14, 2, 0] |
| java | d_critical | fixed-90 | r36 | 163 | 0 | 163 | 0 | 0 | false | true | 1344 | [21, 42, 46, 46, 8, 0, 0, 0] |
| java | d_critical | fixed-90 | r37 | 143 | 0 | 143 | 0 | 0 | false | true | 1362 | [24, 34, 38, 38, 9, 0, 0, 0] |
| java | d_critical | fixed-90 | r38 | 177 | 0 | 177 | 0 | 0 | false | true | 1749 | [19, 40, 47, 39, 19, 13, 0, 0] |
| java | d_critical | fixed-90 | r39 | 159 | 0 | 159 | 0 | 0 | false | true | 1416 | [16, 48, 42, 41, 12, 0, 0, 0] |
| java | d_critical | fixed-90 | r40 | 176 | 0 | 176 | 0 | 0 | false | true | 1669 | [25, 39, 44, 40, 19, 9, 0, 0] |
| java | d_critical | fixed-90 | r41 | 153 | 0 | 153 | 0 | 0 | false | true | 1408 | [20, 37, 43, 42, 11, 0, 0, 0] |
| java | d_critical | fixed-90 | r42 | 179 | 0 | 179 | 0 | 0 | false | true | 1585 | [22, 41, 49, 46, 16, 5, 0, 0] |
| java | d_critical | fixed-90 | r43 | 175 | 0 | 175 | 0 | 0 | false | true | 1603 | [23, 42, 46, 40, 18, 6, 0, 0] |
| java | d_critical | fixed-90 | r44 | 160 | 0 | 160 | 0 | 0 | false | true | 1390 | [23, 45, 41, 41, 10, 0, 0, 0] |
| java | d_critical | fixed-90 | r45 | 154 | 0 | 154 | 0 | 0 | false | true | 1456 | [17, 38, 40, 44, 15, 0, 0, 0] |
| java | d_critical | fixed-90 | r46 | 168 | 0 | 168 | 0 | 0 | false | true | 1457 | [17, 41, 45, 47, 18, 0, 0, 0] |
| java | d_critical | fixed-90 | r47 | 154 | 0 | 154 | 0 | 0 | false | true | 1368 | [24, 43, 42, 36, 9, 0, 0, 0] |
| java | d_critical | fixed-90 | r48 | 171 | 0 | 171 | 0 | 0 | false | true | 1583 | [22, 40, 41, 44, 19, 5, 0, 0] |
| java | d_critical | fixed-90 | r49 | 158 | 0 | 158 | 0 | 0 | false | true | 1511 | [15, 42, 46, 38, 16, 1, 0, 0] |
| rust | d_critical | fixed-60 | default | 152 | 0 | 152 | 0 | 0 | false | true | 1891 | [11, 32, 39, 35, 17, 13, 5, 0] |
| rust | d_critical | fixed-60 | 7 | 152 | 0 | 152 | 0 | 0 | false | true | 1886 | [13, 32, 42, 29, 18, 13, 5, 0] |
| rust | d_critical | fixed-60 | 17 | 152 | 0 | 152 | 0 | 0 | false | true | 1898 | [12, 34, 40, 32, 16, 13, 5, 0] |
| java | d_critical | fixed-60 | r1 | 141 | 0 | 141 | 0 | 0 | false | true | 1514 | [18, 35, 39, 35, 13, 1, 0, 0] |
| java | d_critical | fixed-60 | r2 | 154 | 0 | 154 | 0 | 0 | false | true | 1429 | [19, 37, 38, 46, 14, 0, 0, 0] |
| java | d_critical | fixed-60 | r3 | 159 | 0 | 159 | 0 | 0 | false | true | 1601 | [15, 36, 44, 41, 17, 6, 0, 0] |
| java | d_critical | fixed-60 | r4 | 156 | 0 | 156 | 0 | 0 | false | true | 1332 | [15, 36, 44, 48, 13, 0, 0, 0] |
| java | d_critical | fixed-60 | r5 | 145 | 0 | 145 | 0 | 0 | false | true | 1367 | [12, 32, 40, 46, 15, 0, 0, 0] |
| java | d_critical | fixed-60 | r6 | 160 | 0 | 160 | 0 | 0 | false | true | 1613 | [19, 40, 42, 37, 16, 6, 0, 0] |
| java | d_critical | fixed-60 | r7 | 146 | 0 | 146 | 0 | 0 | false | true | 1268 | [19, 45, 38, 39, 5, 0, 0, 0] |
| java | d_critical | fixed-60 | r8 | 146 | 0 | 146 | 0 | 0 | false | true | 1473 | [20, 33, 39, 38, 16, 0, 0, 0] |
| java | d_critical | fixed-60 | r9 | 146 | 0 | 146 | 0 | 0 | false | true | 1525 | [13, 38, 34, 40, 19, 2, 0, 0] |
| java | d_critical | fixed-60 | r10 | 164 | 0 | 164 | 0 | 0 | false | true | 1389 | [17, 41, 45, 44, 17, 0, 0, 0] |
| java | d_critical | fixed-60 | r11 | 174 | 0 | 174 | 0 | 0 | false | true | 1831 | [17, 42, 43, 39, 16, 15, 2, 0] |
| java | d_critical | fixed-60 | r12 | 152 | 0 | 152 | 0 | 0 | false | true | 1551 | [12, 43, 42, 37, 16, 2, 0, 0] |
| java | d_critical | fixed-60 | r13 | 155 | 0 | 155 | 0 | 0 | false | true | 1519 | [17, 39, 38, 43, 17, 1, 0, 0] |
| java | d_critical | fixed-60 | r14 | 180 | 0 | 180 | 0 | 0 | false | true | 1958 | [14, 42, 45, 43, 16, 13, 7, 0] |
| java | d_critical | fixed-60 | r15 | 145 | 0 | 145 | 0 | 0 | false | true | 1424 | [13, 34, 40, 44, 14, 0, 0, 0] |
| java | d_critical | fixed-60 | r16 | 181 | 0 | 181 | 0 | 0 | false | true | 1716 | [15, 41, 46, 46, 21, 12, 0, 0] |
| java | d_critical | fixed-60 | r17 | 148 | 0 | 148 | 0 | 0 | false | true | 1451 | [19, 34, 41, 36, 18, 0, 0, 0] |
| java | d_critical | fixed-60 | r18 | 173 | 0 | 173 | 0 | 0 | false | true | 1811 | [20, 38, 41, 41, 19, 13, 1, 0] |
| java | d_critical | fixed-60 | r19 | 162 | 0 | 162 | 0 | 0 | false | true | 1649 | [21, 38, 40, 35, 21, 7, 0, 0] |
| java | d_critical | fixed-60 | r20 | 180 | 0 | 180 | 0 | 0 | false | true | 1923 | [15, 42, 43, 38, 22, 14, 6, 0] |
| java | d_critical | fixed-60 | r21 | 160 | 0 | 160 | 0 | 0 | false | true | 1689 | [15, 40, 38, 38, 20, 9, 0, 0] |
| java | d_critical | fixed-60 | r22 | 147 | 0 | 147 | 0 | 0 | false | true | 1494 | [11, 43, 42, 33, 18, 0, 0, 0] |
| java | d_critical | fixed-60 | r23 | 164 | 0 | 164 | 0 | 0 | false | true | 1330 | [19, 47, 44, 39, 15, 0, 0, 0] |
| java | d_critical | fixed-60 | r24 | 151 | 0 | 151 | 0 | 0 | false | true | 1416 | [19, 35, 45, 40, 12, 0, 0, 0] |
| java | d_critical | fixed-60 | r25 | 152 | 0 | 152 | 0 | 0 | false | true | 1580 | [16, 36, 39, 39, 18, 4, 0, 0] |
| java | d_critical | fixed-60 | r26 | 170 | 0 | 170 | 0 | 0 | false | true | 1630 | [18, 41, 45, 38, 21, 7, 0, 0] |
| java | d_critical | fixed-60 | r27 | 163 | 0 | 163 | 0 | 0 | false | true | 1429 | [19, 45, 46, 40, 13, 0, 0, 0] |
| java | d_critical | fixed-60 | r28 | 156 | 0 | 156 | 0 | 0 | false | true | 1573 | [18, 40, 39, 39, 16, 4, 0, 0] |
| java | d_critical | fixed-60 | r29 | 165 | 0 | 165 | 0 | 0 | false | true | 1710 | [20, 40, 42, 40, 13, 10, 0, 0] |
| java | d_critical | fixed-60 | r30 | 155 | 0 | 155 | 0 | 0 | false | true | 1541 | [16, 41, 40, 39, 17, 2, 0, 0] |
| java | d_critical | fixed-60 | r31 | 154 | 0 | 154 | 0 | 0 | false | true | 1497 | [17, 42, 41, 38, 16, 0, 0, 0] |
| java | d_critical | fixed-60 | r32 | 175 | 0 | 175 | 0 | 0 | false | true | 1833 | [17, 38, 43, 41, 18, 16, 2, 0] |
| java | d_critical | fixed-60 | r33 | 184 | 0 | 184 | 0 | 0 | false | true | 2001 | [14, 35, 45, 44, 23, 14, 9, 0] |
| java | d_critical | fixed-60 | r34 | 179 | 0 | 179 | 0 | 0 | false | true | 1560 | [20, 43, 44, 47, 21, 4, 0, 0] |
| java | d_critical | fixed-60 | r35 | 138 | 0 | 138 | 0 | 0 | false | true | 1411 | [15, 38, 40, 34, 11, 0, 0, 0] |
| java | d_critical | fixed-60 | r36 | 176 | 0 | 176 | 0 | 0 | false | true | 1718 | [14, 45, 40, 47, 18, 12, 0, 0] |
| java | d_critical | fixed-60 | r37 | 151 | 0 | 151 | 0 | 0 | false | true | 1472 | [16, 38, 39, 39, 19, 0, 0, 0] |
| java | d_critical | fixed-60 | r38 | 169 | 0 | 169 | 0 | 0 | false | true | 1712 | [21, 41, 42, 39, 16, 10, 0, 0] |
| java | d_critical | fixed-60 | r39 | 164 | 0 | 164 | 0 | 0 | false | true | 1752 | [18, 37, 40, 42, 15, 12, 0, 0] |
| java | d_critical | fixed-60 | r40 | 144 | 0 | 144 | 0 | 0 | false | true | 1315 | [18, 45, 34, 40, 7, 0, 0, 0] |
| java | d_critical | fixed-60 | r41 | 150 | 0 | 150 | 0 | 0 | false | true | 1369 | [18, 40, 45, 38, 9, 0, 0, 0] |
| java | d_critical | fixed-60 | r42 | 155 | 0 | 155 | 0 | 0 | false | true | 1507 | [19, 40, 46, 35, 14, 1, 0, 0] |
| java | d_critical | fixed-60 | r43 | 153 | 0 | 153 | 0 | 0 | false | true | 1608 | [19, 40, 40, 35, 14, 5, 0, 0] |
| java | d_critical | fixed-60 | r44 | 180 | 0 | 180 | 0 | 0 | false | true | 1652 | [20, 40, 44, 42, 26, 8, 0, 0] |
| java | d_critical | fixed-60 | r45 | 141 | 0 | 141 | 0 | 0 | false | true | 1347 | [17, 38, 40, 35, 11, 0, 0, 0] |
| java | d_critical | fixed-60 | r46 | 169 | 0 | 169 | 0 | 0 | false | true | 1677 | [19, 35, 45, 43, 17, 10, 0, 0] |
| java | d_critical | fixed-60 | r47 | 149 | 0 | 149 | 0 | 0 | false | true | 1536 | [12, 34, 45, 39, 16, 3, 0, 0] |
| java | d_critical | fixed-60 | r48 | 157 | 0 | 157 | 0 | 0 | false | true | 1626 | [17, 42, 40, 38, 14, 6, 0, 0] |
| java | d_critical | fixed-60 | r49 | 161 | 0 | 161 | 0 | 0 | false | true | 1515 | [16, 43, 40, 40, 21, 1, 0, 0] |
| rust | d_high | fixed-108 | default | 169 | 0 | 169 | 0 | 0 | false | true | 1840 | [19, 43, 43, 30, 17, 15, 2, 0] |
| rust | d_high | fixed-108 | 7 | 169 | 0 | 169 | 0 | 0 | false | true | 1806 | [19, 39, 46, 34, 16, 14, 1, 0] |
| rust | d_high | fixed-108 | 17 | 169 | 0 | 169 | 0 | 0 | false | true | 1848 | [15, 39, 45, 37, 16, 14, 3, 0] |
| java | d_high | fixed-108 | r1 | 174 | 0 | 174 | 0 | 0 | false | true | 1551 | [14, 46, 43, 49, 19, 3, 0, 0] |
| java | d_high | fixed-108 | r2 | 188 | 0 | 188 | 0 | 0 | false | true | 1658 | [21, 50, 45, 48, 15, 9, 0, 0] |
| java | d_high | fixed-108 | r3 | 183 | 0 | 183 | 0 | 0 | false | true | 1794 | [19, 48, 45, 40, 15, 16, 0, 0] |
| java | d_high | fixed-108 | r4 | 184 | 0 | 184 | 0 | 0 | false | true | 1694 | [22, 45, 46, 45, 16, 10, 0, 0] |
| java | d_high | fixed-108 | r5 | 173 | 0 | 173 | 0 | 0 | false | true | 1755 | [21, 40, 40, 43, 15, 14, 0, 0] |
| java | d_high | fixed-108 | r6 | 173 | 0 | 173 | 0 | 0 | false | true | 1688 | [24, 39, 43, 40, 17, 10, 0, 0] |
| java | d_high | fixed-108 | r7 | 181 | 0 | 181 | 0 | 0 | false | true | 1579 | [23, 41, 48, 48, 16, 5, 0, 0] |
| java | d_high | fixed-108 | r8 | 184 | 0 | 184 | 0 | 0 | false | true | 1427 | [22, 50, 43, 48, 21, 0, 0, 0] |
| java | d_high | fixed-108 | r9 | 161 | 0 | 161 | 0 | 0 | false | true | 1336 | [20, 46, 46, 42, 7, 0, 0, 0] |
| java | d_high | fixed-108 | r10 | 176 | 0 | 176 | 0 | 0 | false | true | 1479 | [26, 48, 48, 39, 15, 0, 0, 0] |
| java | d_high | fixed-108 | r11 | 159 | 0 | 159 | 0 | 0 | false | true | 1393 | [18, 44, 47, 39, 11, 0, 0, 0] |
| java | d_high | fixed-108 | r12 | 192 | 0 | 192 | 0 | 0 | false | true | 1767 | [21, 48, 49, 43, 17, 14, 0, 0] |
| java | d_high | fixed-108 | r13 | 189 | 0 | 189 | 0 | 0 | false | true | 1524 | [27, 47, 48, 48, 17, 2, 0, 0] |
| java | d_high | fixed-108 | r14 | 163 | 0 | 163 | 0 | 0 | false | true | 1481 | [21, 43, 44, 40, 15, 0, 0, 0] |
| java | d_high | fixed-108 | r15 | 213 | 0 | 213 | 0 | 0 | false | true | 1912 | [19, 49, 51, 50, 22, 16, 6, 0] |
| java | d_high | fixed-108 | r16 | 193 | 0 | 193 | 0 | 0 | false | true | 1772 | [22, 45, 51, 44, 17, 14, 0, 0] |
| java | d_high | fixed-108 | r17 | 189 | 0 | 189 | 0 | 0 | false | true | 1522 | [23, 50, 48, 48, 18, 2, 0, 0] |
| java | d_high | fixed-108 | r18 | 175 | 0 | 175 | 0 | 0 | false | true | 1500 | [24, 45, 49, 41, 16, 0, 0, 0] |
| java | d_high | fixed-108 | r19 | 163 | 0 | 163 | 0 | 0 | false | true | 1467 | [16, 45, 44, 42, 16, 0, 0, 0] |
| java | d_high | fixed-108 | r20 | 168 | 0 | 168 | 0 | 0 | false | true | 1406 | [22, 47, 42, 44, 13, 0, 0, 0] |
| java | d_high | fixed-108 | r21 | 188 | 0 | 188 | 0 | 0 | false | true | 1875 | [19, 44, 48, 42, 15, 16, 4, 0] |
| java | d_high | fixed-108 | r22 | 178 | 0 | 178 | 0 | 0 | false | true | 1697 | [19, 40, 47, 46, 15, 11, 0, 0] |
| java | d_high | fixed-108 | r23 | 190 | 0 | 190 | 0 | 0 | false | true | 1548 | [25, 46, 46, 50, 20, 3, 0, 0] |
| java | d_high | fixed-108 | r24 | 178 | 0 | 178 | 0 | 0 | false | true | 1624 | [24, 43, 46, 42, 16, 7, 0, 0] |
| java | d_high | fixed-108 | r25 | 189 | 0 | 189 | 0 | 0 | false | true | 1524 | [24, 50, 44, 50, 19, 2, 0, 0] |
| java | d_high | fixed-108 | r26 | 154 | 0 | 154 | 0 | 0 | false | true | 1393 | [21, 43, 38, 41, 11, 0, 0, 0] |
| java | d_high | fixed-108 | r27 | 174 | 0 | 174 | 0 | 0 | false | true | 1387 | [22, 41, 48, 49, 14, 0, 0, 0] |
| java | d_high | fixed-108 | r28 | 214 | 0 | 214 | 0 | 0 | false | true | 1873 | [24, 49, 51, 49, 21, 16, 4, 0] |
| java | d_high | fixed-108 | r29 | 171 | 0 | 171 | 0 | 0 | false | true | 1417 | [22, 46, 48, 43, 12, 0, 0, 0] |
| java | d_high | fixed-108 | r30 | 183 | 0 | 183 | 0 | 0 | false | true | 1414 | [24, 45, 52, 48, 14, 0, 0, 0] |
| java | d_high | fixed-108 | r31 | 175 | 0 | 175 | 0 | 0 | false | true | 1498 | [22, 46, 48, 43, 16, 0, 0, 0] |
| java | d_high | fixed-108 | r32 | 168 | 0 | 168 | 0 | 0 | false | true | 1547 | [23, 40, 44, 43, 15, 3, 0, 0] |
| java | d_high | fixed-108 | r33 | 170 | 0 | 170 | 0 | 0 | false | true | 1327 | [22, 46, 43, 48, 11, 0, 0, 0] |
| java | d_high | fixed-108 | r34 | 194 | 0 | 194 | 0 | 0 | false | true | 1609 | [20, 46, 50, 48, 24, 6, 0, 0] |
| java | d_high | fixed-108 | r35 | 166 | 0 | 166 | 0 | 0 | false | true | 1501 | [18, 43, 44, 44, 17, 0, 0, 0] |
| java | d_high | fixed-108 | r36 | 171 | 0 | 171 | 0 | 0 | false | true | 1400 | [23, 47, 44, 45, 12, 0, 0, 0] |
| java | d_high | fixed-108 | r37 | 178 | 0 | 178 | 0 | 0 | false | true | 1573 | [21, 45, 51, 41, 16, 4, 0, 0] |
| java | d_high | fixed-108 | r38 | 185 | 0 | 185 | 0 | 0 | false | true | 1567 | [21, 47, 49, 45, 19, 4, 0, 0] |
| java | d_high | fixed-108 | r39 | 171 | 0 | 171 | 0 | 0 | false | true | 1473 | [25, 44, 42, 44, 16, 0, 0, 0] |
| java | d_high | fixed-108 | r40 | 177 | 0 | 177 | 0 | 0 | false | true | 1344 | [24, 45, 51, 46, 11, 0, 0, 0] |
| java | d_high | fixed-108 | r41 | 186 | 0 | 186 | 0 | 0 | false | true | 1807 | [26, 43, 42, 42, 17, 15, 1, 0] |
| java | d_high | fixed-108 | r42 | 169 | 0 | 169 | 0 | 0 | false | true | 1455 | [20, 42, 49, 44, 14, 0, 0, 0] |
| java | d_high | fixed-108 | r43 | 183 | 0 | 183 | 0 | 0 | false | true | 1428 | [25, 48, 52, 45, 13, 0, 0, 0] |
| java | d_high | fixed-108 | r44 | 183 | 0 | 183 | 0 | 0 | false | true | 1665 | [22, 44, 44, 46, 18, 9, 0, 0] |
| java | d_high | fixed-108 | r45 | 198 | 0 | 198 | 0 | 0 | false | true | 1728 | [20, 50, 49, 48, 19, 12, 0, 0] |
| java | d_high | fixed-108 | r46 | 199 | 0 | 199 | 0 | 0 | false | true | 1621 | [22, 48, 49, 52, 21, 7, 0, 0] |
| java | d_high | fixed-108 | r47 | 205 | 0 | 205 | 0 | 0 | false | true | 1747 | [22, 49, 51, 50, 20, 13, 0, 0] |
| java | d_high | fixed-108 | r48 | 180 | 0 | 180 | 0 | 0 | false | true | 1761 | [19, 49, 43, 40, 15, 14, 0, 0] |
| java | d_high | fixed-108 | r49 | 195 | 0 | 195 | 0 | 0 | false | true | 1845 | [20, 49, 46, 45, 17, 15, 3, 0] |
| rust | d_high | fixed-90 | default | 169 | 0 | 169 | 0 | 0 | false | true | 1863 | [19, 40, 40, 36, 17, 14, 3, 0] |
| rust | d_high | fixed-90 | 7 | 169 | 0 | 169 | 0 | 0 | false | true | 1881 | [17, 40, 43, 33, 18, 14, 4, 0] |
| rust | d_high | fixed-90 | 17 | 169 | 0 | 169 | 0 | 0 | false | true | 1914 | [15, 39, 42, 36, 17, 14, 6, 0] |
| java | d_high | fixed-90 | r1 | 181 | 0 | 181 | 0 | 0 | false | true | 1751 | [24, 44, 44, 41, 15, 13, 0, 0] |
| java | d_high | fixed-90 | r2 | 166 | 0 | 166 | 0 | 0 | false | true | 1416 | [20, 46, 41, 45, 14, 0, 0, 0] |
| java | d_high | fixed-90 | r3 | 190 | 0 | 190 | 0 | 0 | false | true | 1587 | [21, 47, 45, 47, 25, 5, 0, 0] |
| java | d_high | fixed-90 | r4 | 181 | 0 | 181 | 0 | 0 | false | true | 1588 | [21, 44, 43, 45, 23, 5, 0, 0] |
| java | d_high | fixed-90 | r5 | 164 | 0 | 164 | 0 | 0 | false | true | 1667 | [18, 43, 41, 38, 15, 9, 0, 0] |
| java | d_high | fixed-90 | r6 | 183 | 0 | 183 | 0 | 0 | false | true | 1806 | [18, 41, 46, 45, 17, 15, 1, 0] |
| java | d_high | fixed-90 | r7 | 187 | 0 | 187 | 0 | 0 | false | true | 1590 | [24, 48, 42, 48, 20, 5, 0, 0] |
| java | d_high | fixed-90 | r8 | 186 | 0 | 186 | 0 | 0 | false | true | 1600 | [23, 47, 45, 47, 18, 6, 0, 0] |
| java | d_high | fixed-90 | r9 | 179 | 0 | 179 | 0 | 0 | false | true | 1591 | [19, 43, 43, 50, 19, 5, 0, 0] |
| java | d_high | fixed-90 | r10 | 203 | 0 | 203 | 0 | 0 | false | true | 1751 | [21, 46, 49, 50, 24, 13, 0, 0] |
| java | d_high | fixed-90 | r11 | 176 | 0 | 176 | 0 | 0 | false | true | 1405 | [21, 47, 50, 46, 12, 0, 0, 0] |
| java | d_high | fixed-90 | r12 | 179 | 0 | 179 | 0 | 0 | false | true | 1725 | [17, 44, 47, 44, 16, 11, 0, 0] |
| java | d_high | fixed-90 | r13 | 226 | 0 | 226 | 0 | 0 | false | true | 1651 | [26, 49, 50, 51, 41, 9, 0, 0] |
| java | d_high | fixed-90 | r14 | 172 | 0 | 172 | 0 | 0 | false | true | 1487 | [20, 47, 47, 43, 15, 0, 0, 0] |
| java | d_high | fixed-90 | r15 | 190 | 0 | 190 | 0 | 0 | false | true | 1824 | [21, 43, 46, 45, 19, 14, 2, 0] |
| java | d_high | fixed-90 | r16 | 206 | 0 | 206 | 0 | 0 | false | true | 1711 | [23, 49, 48, 48, 27, 11, 0, 0] |
| java | d_high | fixed-90 | r17 | 174 | 0 | 174 | 0 | 0 | false | true | 1575 | [22, 41, 46, 44, 17, 4, 0, 0] |
| java | d_high | fixed-90 | r18 | 167 | 0 | 167 | 0 | 0 | false | true | 1601 | [15, 40, 37, 49, 21, 5, 0, 0] |
| java | d_high | fixed-90 | r19 | 172 | 0 | 172 | 0 | 0 | false | true | 1383 | [24, 44, 47, 43, 14, 0, 0, 0] |
| java | d_high | fixed-90 | r20 | 177 | 0 | 177 | 0 | 0 | false | true | 1440 | [17, 46, 49, 46, 19, 0, 0, 0] |
| java | d_high | fixed-90 | r21 | 181 | 0 | 181 | 0 | 0 | false | true | 1468 | [19, 46, 46, 47, 23, 0, 0, 0] |
| java | d_high | fixed-90 | r22 | 191 | 0 | 191 | 0 | 0 | false | true | 1651 | [20, 46, 47, 47, 23, 8, 0, 0] |
| java | d_high | fixed-90 | r23 | 172 | 0 | 172 | 0 | 0 | false | true | 1576 | [20, 40, 45, 46, 17, 4, 0, 0] |
| java | d_high | fixed-90 | r24 | 163 | 0 | 163 | 0 | 0 | false | true | 1402 | [24, 44, 41, 43, 11, 0, 0, 0] |
| java | d_high | fixed-90 | r25 | 190 | 0 | 190 | 0 | 0 | false | true | 1945 | [15, 44, 42, 43, 24, 15, 7, 0] |
| java | d_high | fixed-90 | r26 | 168 | 0 | 168 | 0 | 0 | false | true | 1459 | [23, 46, 40, 43, 16, 0, 0, 0] |
| java | d_high | fixed-90 | r27 | 194 | 0 | 194 | 0 | 0 | false | true | 1725 | [22, 48, 50, 45, 18, 11, 0, 0] |
| java | d_high | fixed-90 | r28 | 175 | 0 | 175 | 0 | 0 | false | true | 1694 | [23, 39, 43, 44, 16, 10, 0, 0] |
| java | d_high | fixed-90 | r29 | 183 | 0 | 183 | 0 | 0 | false | true | 1565 | [23, 46, 46, 45, 19, 4, 0, 0] |
| java | d_high | fixed-90 | r30 | 159 | 0 | 159 | 0 | 0 | false | true | 1421 | [23, 46, 40, 38, 12, 0, 0, 0] |
| java | d_high | fixed-90 | r31 | 182 | 0 | 182 | 0 | 0 | false | true | 1432 | [23, 48, 49, 47, 15, 0, 0, 0] |
| java | d_high | fixed-90 | r32 | 179 | 0 | 179 | 0 | 0 | false | true | 1687 | [17, 47, 41, 43, 21, 10, 0, 0] |
| java | d_high | fixed-90 | r33 | 214 | 0 | 214 | 0 | 0 | false | true | 1929 | [24, 46, 50, 49, 24, 14, 7, 0] |
| java | d_high | fixed-90 | r34 | 195 | 0 | 195 | 0 | 0 | false | true | 1885 | [21, 45, 47, 44, 19, 14, 5, 0] |
| java | d_high | fixed-90 | r35 | 192 | 0 | 192 | 0 | 0 | false | true | 1691 | [24, 49, 45, 48, 16, 10, 0, 0] |
| java | d_high | fixed-90 | r36 | 199 | 0 | 199 | 0 | 0 | false | true | 1880 | [20, 41, 48, 49, 22, 15, 4, 0] |
| java | d_high | fixed-90 | r37 | 212 | 0 | 212 | 0 | 0 | false | true | 1935 | [21, 47, 48, 50, 24, 15, 7, 0] |
| java | d_high | fixed-90 | r38 | 148 | 0 | 148 | 0 | 0 | false | true | 1290 | [21, 47, 43, 32, 5, 0, 0, 0] |
| java | d_high | fixed-90 | r39 | 202 | 0 | 202 | 0 | 0 | false | true | 1760 | [24, 48, 47, 46, 24, 13, 0, 0] |
| java | d_high | fixed-90 | r40 | 167 | 0 | 167 | 0 | 0 | false | true | 1394 | [22, 43, 46, 43, 13, 0, 0, 0] |
| java | d_high | fixed-90 | r41 | 181 | 0 | 181 | 0 | 0 | false | true | 1734 | [20, 39, 45, 46, 19, 12, 0, 0] |
| java | d_high | fixed-90 | r42 | 176 | 0 | 176 | 0 | 0 | false | true | 1628 | [18, 45, 46, 45, 15, 7, 0, 0] |
| java | d_high | fixed-90 | r43 | 166 | 0 | 166 | 0 | 0 | false | true | 1454 | [23, 46, 41, 41, 15, 0, 0, 0] |
| java | d_high | fixed-90 | r44 | 173 | 0 | 173 | 0 | 0 | false | true | 1657 | [19, 41, 45, 42, 17, 9, 0, 0] |
| java | d_high | fixed-90 | r45 | 206 | 0 | 206 | 0 | 0 | false | true | 1846 | [22, 49, 48, 48, 22, 14, 3, 0] |
| java | d_high | fixed-90 | r46 | 187 | 0 | 187 | 0 | 0 | false | true | 1762 | [21, 40, 47, 47, 19, 13, 0, 0] |
| java | d_high | fixed-90 | r47 | 193 | 0 | 193 | 0 | 0 | false | true | 1561 | [22, 49, 49, 48, 21, 4, 0, 0] |
| java | d_high | fixed-90 | r48 | 179 | 0 | 179 | 0 | 0 | false | true | 1636 | [23, 43, 45, 45, 16, 7, 0, 0] |
| java | d_high | fixed-90 | r49 | 143 | 0 | 143 | 0 | 0 | false | true | 1343 | [18, 39, 34, 43, 9, 0, 0, 0] |
| rust | d_high | fixed-60 | default | 169 | 0 | 169 | 0 | 0 | false | true | 2009 | [14, 35, 41, 37, 19, 13, 10, 0] |
| rust | d_high | fixed-60 | 7 | 169 | 0 | 169 | 0 | 0 | false | true | 2020 | [13, 36, 40, 37, 19, 13, 11, 0] |
| rust | d_high | fixed-60 | 17 | 169 | 0 | 169 | 0 | 0 | false | true | 2069 | [10, 36, 43, 36, 18, 13, 13, 0] |
| java | d_high | fixed-60 | r1 | 167 | 0 | 167 | 0 | 0 | false | true | 1481 | [19, 46, 42, 38, 22, 0, 0, 0] |
| java | d_high | fixed-60 | r2 | 181 | 0 | 181 | 0 | 0 | false | true | 1568 | [16, 44, 44, 51, 22, 4, 0, 0] |
| java | d_high | fixed-60 | r3 | 180 | 0 | 180 | 0 | 0 | false | true | 1719 | [21, 41, 44, 42, 20, 12, 0, 0] |
| java | d_high | fixed-60 | r4 | 146 | 0 | 146 | 0 | 0 | false | true | 1626 | [18, 33, 35, 38, 16, 6, 0, 0] |
| java | d_high | fixed-60 | r5 | 206 | 0 | 206 | 0 | 0 | false | true | 2028 | [18, 44, 45, 46, 25, 16, 12, 0] |
| java | d_high | fixed-60 | r6 | 201 | 0 | 201 | 0 | 0 | false | true | 2346 | [17, 44, 46, 40, 17, 12, 14, 11] |
| java | d_high | fixed-60 | r7 | 180 | 0 | 180 | 0 | 0 | false | true | 2019 | [17, 37, 46, 39, 18, 13, 10, 0] |
| java | d_high | fixed-60 | r8 | 154 | 0 | 154 | 0 | 0 | false | true | 1633 | [20, 37, 39, 35, 16, 7, 0, 0] |
| java | d_high | fixed-60 | r9 | 200 | 0 | 200 | 0 | 0 | false | true | 2237 | [22, 46, 44, 39, 16, 14, 13, 6] |
| java | d_high | fixed-60 | r10 | 199 | 0 | 199 | 0 | 0 | false | true | 1923 | [19, 42, 46, 41, 28, 16, 7, 0] |
| java | d_high | fixed-60 | r11 | 205 | 0 | 205 | 0 | 0 | false | true | 1935 | [22, 46, 46, 46, 22, 16, 7, 0] |
| java | d_high | fixed-60 | r12 | 192 | 0 | 192 | 0 | 0 | false | true | 1778 | [20, 41, 46, 41, 29, 15, 0, 0] |
| java | d_high | fixed-60 | r13 | 187 | 0 | 187 | 0 | 0 | false | true | 1812 | [14, 44, 44, 38, 31, 15, 1, 0] |
| java | d_high | fixed-60 | r14 | 188 | 0 | 188 | 0 | 0 | false | true | 1925 | [22, 45, 45, 37, 20, 14, 5, 0] |
| java | d_high | fixed-60 | r15 | 178 | 0 | 178 | 0 | 0 | false | true | 1748 | [23, 43, 46, 36, 19, 11, 0, 0] |
| java | d_high | fixed-60 | r16 | 196 | 0 | 196 | 0 | 0 | false | true | 2080 | [17, 41, 45, 46, 21, 14, 12, 0] |
| java | d_high | fixed-60 | r17 | 207 | 0 | 204 | 3 | 3 | true | true | 2396 | [20, 42, 43, 41, 19, 13, 13, 13] |
| java | d_high | fixed-60 | r18 | 178 | 0 | 178 | 0 | 0 | false | true | 1760 | [20, 43, 45, 40, 18, 12, 0, 0] |
| java | d_high | fixed-60 | r19 | 157 | 0 | 157 | 0 | 0 | false | true | 1600 | [19, 40, 34, 36, 22, 6, 0, 0] |
| java | d_high | fixed-60 | r20 | 194 | 0 | 194 | 0 | 0 | false | true | 2064 | [21, 41, 44, 40, 23, 13, 12, 0] |
| java | d_high | fixed-60 | r21 | 178 | 0 | 178 | 0 | 0 | false | true | 1849 | [21, 45, 38, 40, 18, 14, 2, 0] |
| java | d_high | fixed-60 | r22 | 184 | 0 | 184 | 0 | 0 | false | true | 1792 | [14, 45, 42, 45, 22, 16, 0, 0] |
| java | d_high | fixed-60 | r23 | 163 | 0 | 163 | 0 | 0 | false | true | 1614 | [16, 36, 35, 48, 22, 6, 0, 0] |
| java | d_high | fixed-60 | r24 | 150 | 0 | 150 | 0 | 0 | false | true | 1327 | [15, 44, 44, 38, 9, 0, 0, 0] |
| java | d_high | fixed-60 | r25 | 175 | 0 | 175 | 0 | 0 | false | true | 1640 | [18, 39, 46, 42, 22, 8, 0, 0] |
| java | d_high | fixed-60 | r26 | 172 | 0 | 172 | 0 | 0 | false | true | 1844 | [15, 45, 35, 45, 17, 13, 2, 0] |
| java | d_high | fixed-60 | r27 | 189 | 0 | 189 | 0 | 0 | false | true | 2054 | [21, 43, 42, 38, 21, 12, 12, 0] |
| java | d_high | fixed-60 | r28 | 187 | 0 | 187 | 0 | 0 | false | true | 1889 | [20, 44, 44, 41, 18, 15, 5, 0] |
| java | d_high | fixed-60 | r29 | 183 | 0 | 183 | 0 | 0 | false | true | 1706 | [15, 47, 44, 44, 23, 10, 0, 0] |
| java | d_high | fixed-60 | r30 | 190 | 0 | 190 | 0 | 0 | false | true | 1757 | [21, 44, 41, 49, 21, 14, 0, 0] |
| java | d_high | fixed-60 | r31 | 161 | 0 | 161 | 0 | 0 | false | true | 1720 | [18, 40, 41, 38, 14, 10, 0, 0] |
| java | d_high | fixed-60 | r32 | 162 | 0 | 162 | 0 | 0 | false | true | 1566 | [15, 46, 40, 41, 16, 4, 0, 0] |
| java | d_high | fixed-60 | r33 | 157 | 0 | 157 | 0 | 0 | false | true | 1723 | [15, 41, 41, 37, 13, 10, 0, 0] |
| java | d_high | fixed-60 | r34 | 183 | 0 | 183 | 0 | 0 | false | true | 1957 | [16, 43, 41, 38, 21, 16, 8, 0] |
| java | d_high | fixed-60 | r35 | 179 | 0 | 179 | 0 | 0 | false | true | 1747 | [18, 38, 42, 48, 20, 13, 0, 0] |
| java | d_high | fixed-60 | r36 | 169 | 0 | 169 | 0 | 0 | false | true | 1672 | [19, 37, 43, 44, 17, 9, 0, 0] |
| java | d_high | fixed-60 | r37 | 163 | 0 | 163 | 0 | 0 | false | true | 1533 | [14, 40, 42, 47, 18, 2, 0, 0] |
| java | d_high | fixed-60 | r38 | 189 | 0 | 189 | 0 | 0 | false | true | 1920 | [20, 42, 38, 46, 24, 13, 6, 0] |
| java | d_high | fixed-60 | r39 | 172 | 0 | 172 | 0 | 0 | false | true | 1545 | [22, 45, 42, 42, 18, 3, 0, 0] |
| java | d_high | fixed-60 | r40 | 162 | 0 | 162 | 0 | 0 | false | true | 1585 | [12, 42, 46, 41, 16, 5, 0, 0] |
| java | d_high | fixed-60 | r41 | 157 | 0 | 157 | 0 | 0 | false | true | 1529 | [16, 36, 45, 40, 18, 2, 0, 0] |
| java | d_high | fixed-60 | r42 | 216 | 0 | 216 | 0 | 0 | false | true | 2014 | [22, 42, 44, 52, 29, 16, 11, 0] |
| java | d_high | fixed-60 | r43 | 145 | 0 | 145 | 0 | 0 | false | true | 1394 | [18, 37, 39, 38, 13, 0, 0, 0] |
| java | d_high | fixed-60 | r44 | 180 | 0 | 180 | 0 | 0 | false | true | 1859 | [10, 41, 44, 43, 23, 16, 3, 0] |
| java | d_high | fixed-60 | r45 | 162 | 0 | 162 | 0 | 0 | false | true | 1518 | [19, 39, 40, 43, 20, 1, 0, 0] |
| java | d_high | fixed-60 | r46 | 188 | 0 | 188 | 0 | 0 | false | true | 1734 | [20, 45, 43, 45, 24, 11, 0, 0] |
| java | d_high | fixed-60 | r47 | 165 | 0 | 165 | 0 | 0 | false | true | 1926 | [17, 43, 40, 32, 14, 13, 6, 0] |
| java | d_high | fixed-60 | r48 | 175 | 0 | 175 | 0 | 0 | false | true | 1871 | [22, 41, 39, 39, 18, 13, 3, 0] |
| java | d_high | fixed-60 | r49 | 190 | 0 | 190 | 0 | 0 | false | true | 1731 | [20, 45, 46, 44, 23, 12, 0, 0] |
| rust | d_critical | fixed-108 | default | 152 | 0 | 152 | 0 | 0 | false | true | 1681 | [15, 38, 43, 32, 15, 9, 0, 0] |

## 声明
- 绝对误差（AE/Δ/相对 AE）只作描述性报告，不进入通过/不通过判定
- 采样代理指标只报告、不参与裁决；Rust-only 诊断不进入跨引擎比较
- supported 仅表示 D_valid 需求上三档固定限速的方向与排序一致，不表示数值等价或 7 项轨迹验收
- 被排除需求已从 D_valid 排除，原因是需求级门禁失败
