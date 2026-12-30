# highM 预注册正式矩阵结果（批次 273）

按 [PREREGISTRATION.md](PREREGISTRATION.md)、[preregistration.json](preregistration.json) 与 [ADR-34](../../reference/adr-25-39.md#adr-34) 执行正式非训练矩阵，不训练，不修改本版预注册。

- 运行基线：`cbb31e1855de47d83b9daf7a693b11317d1e58c6`。
- 运行二进制：`target/release/examples/trip_observe.exe` SHA256 `A69BE10CE121C9B3DF9699F146924BD19A7AA6CE7611F184F7AB08E8F85DD949`；`target/release/liikesim-rs.exe` SHA256 `BB07CCC7F1E3FCFF26AE2D72030A69EB0102EAB1F8055FAFAAFFD61047630C54`。
- 预注册文件：`preregistration.json` SHA256 `61E4BD1DB3617D885F4E02FEA2CBD7198E07D2C9D399E3D1134DB586846121DC`；`scenarios/preregistered.json` SHA256 `4D2DA618A082785AB5A797709A690DDC0A180E4BB8CE7582F3A94B84F0C3FE16`。
- 统计期 `(180, 3600]`，窗口 30 s，时长 3600 s；每场景每臂一次。固定臂用 `trip_runner.py --fixed-speed`，反馈臂用 `policy_runner.py --policy feedback`（客户端种子 42，阈值 14/17 m/s）保存动作后经 `trip_runner.py --from-policy-log` 回放。
- 本文件是批次 273 正式矩阵逐场实测数字与统计的唯一来源；`DEV_LOG.md` 批次 273 只保留结论与指针。

## 验证集（先于测试集运行并冻结胜者）

验证集三类各一场景，分别跑恒 90 与恒 108 km/h。成本 `C = vehicle_seconds + entry_waiting_vehicle_seconds`，取三场景均值；精确平局按预注册选 108。

| 场景 | 固定 90 成本 | 固定 108 成本 | 90 在网车秒 | 108 在网车秒 | 90 入口等待车秒 | 108 入口等待车秒 | 90 出口 | 108 出口 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| val-steady | 958107.7 | 874092.9 | 186610.7 | 177556.9 | 771497.0 | 696536.0 | 2825 | 2879 |
| val-burst | 1503904.3 | 1435002.3 | 167045.9 | 158130.7 | 1336858.4 | 1276871.6 | 2777 | 2826 |
| val-ramp | 1205399.4 | 1135111.3 | 190730.0 | 186050.4 | 1014669.4 | 949060.9 | 2784 | 2830 |
| 三场景均值 | 1222470.4667 | 1148068.8333 | — | — | — | — | — | — |

六次运行均通过车辆守恒与逐窗账本核验（`valid=true`，`edge_exit_difference=0`，每次运行 120 个 30 s 窗口）。

**验证胜者：固定 108 km/h**（三场景平均总成本 1148068.8333 < 1222470.4667）。胜者在打开测试集前记录于本文件并提交；`runs/b273/validation/` 保留六份原始行程目录，`runs/b273/validation_winner.json` 为独立复算记录。

## 测试集（胜者即对照 108，共用同一份固定记录）

验证胜者为 108，按预注册测试集每场景只运行恒 108 与反馈两臂（不另跑恒 90）。反馈臂先由 `policy_runner.py` 在线产生 114 个控制窗的动作日志，再由 `trip_runner.py --from-policy-log` 回放同一动作序列生成正式行程记录。

| 场景 | 恒 108 成本 | 反馈成本 | 恒 108 出口 | 反馈出口 | 出口损失 | 成本改善 | 恒 108 排队均长 m | 反馈排队均长 m | 限速变化 km/h |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| test-steady-a | 683281.2 | 851983.6 | 2876 | 2746 | 4.520% | -24.690% | 3.445 | 5.731 | 48 |
| test-steady-b | 1096694.5 | 1224426.9 | 2892 | 2790 | 3.527% | -11.647% | 2.279 | 3.490 | 104 |
| test-burst-a | 1527208.4 | 1674964.8 | 2774 | 2655 | 4.290% | -9.675% | 2.986 | 4.837 | 48 |
| test-burst-b | 1743451.2 | 1880234.0 | 2825 | 2702 | 4.354% | -7.846% | 3.132 | 5.333 | 48 |
| test-ramp-a | 912201.0 | 1054662.5 | 2824 | 2709 | 4.072% | -15.617% | 3.855 | 5.512 | 48 |
| test-ramp-b | 1272174.5 | 1410188.0 | 2826 | 2715 | 3.928% | -10.849% | 3.897 | 5.713 | 48 |

- 每场改善 `100 × (C108 − C反馈) / C108`：n=6，均值 -13.387%，样本标准差 6.111%，双侧 95% t 区间 [-19.801%, -6.974%]（`trip_analysis.paired_stats`）。胜者替换 108 的辅助比较与主比较逐值相同（胜者就是 108）。
- 出口护栏：六场出口损失均超过 2%，最大 4.520%。
- 依次判定结果：数据有效（18 份行程目录均守恒、账本与观察器一致、成本与出口为正、有限数）；命中「任一测试场景反馈出口数较恒 108 减少超过 2%」；**结论 `no_engineering_benefit`（无工程收益，触及护栏）**。
- 六份在线动作日志各 114 窗；所有行程目录各 120 个 30 s 窗口。行程观察器不记录奖励与停车数，正式表不填零。

## 独立复核

- 二进制：18 份行程 `config.json` 的 `exe_sha256` 全部等于实际 `trip_observe.exe` 的 SHA256；6 份在线 `config.json` 的 `build.exe_sha256` 全部等于实际 `liikesim-rs.exe` 的 SHA256。
- 原始反馈动作日志：6 份 `windows.jsonl` 各 114 窗；`python benchmarks/vsl/policy_runner.py --replay-log ...` 六份均 `ok=True`、0 处不匹配；用 `control_policy.replay_decisions` 独立复算动作序列与日志一致；各行程 `schedule.json` 与 `schedule_from_policy_log` 从在线日志重建的调度一致，`source_policy_log` 指向对应在线日志。
- 场景生成：用原始 highM 网经 `sweep.scenario_net` 重算 9 个场景的路网字节，SHA256 与各运行目录 `sc<id>.xml` 及 `config.json::net_sha256` 一致；场景定义、六项有效 carInput 量、交互种子与需求种子均与 `benchmarks/vsl/scenarios/preregistered.json` 一致；在线客户端种子均为 42。
- 全部 18 份行程记录经 `trip_analysis.summarize_run` 复核 `valid=true`、`edge_exit_difference=0`；离线判定器 `assess_policy.py` 基于冻结预注册返回 JSON 并 exit 0。

原始记录留在 `runs/b273/`（验证 6 份 + 测试 12 份行程目录 + 6 份在线动作日志）与 `.scratch/batch273/evidence/`，不随 Git 分发。

## 边界

结论仅约束本反馈规则（14/17 m/s 滞回）、控制权限与本组测试场景，不能排除其他动态策略，也不自动恢复训练。未用正式测试结果回调本版参数；未修改仿真源码、预注册文件或场景清单；未触碰暂停票 T-1064、T-1058。
