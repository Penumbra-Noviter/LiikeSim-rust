# 策略可辨识性小矩阵 v1.1 报告

## 结论

两次运行共用两个 highM 输入。按 [v1 原指标](../strategy_identification_v1/preregistration.json) 补测后，反馈奖励与出口均低于固定 108，命中 `candidate_rejected`。v1.1 是查看 v1 结果后对同一输入的成本复核，只说明复现性。两次运行合计仍是两个配对场景。

## 执行边界

- Rust-only，未启动 Java 原版。
- 未修改仿真源码、默认标定、`LS_*`、Cargo 文件或训练程序。
- 运行基线 HEAD：`71b631b6b116adab72938fca09c6e896a2cfb029`。
- v1、v1.1 分别在各自运行前写入本机并校验，均在运行后入 Git。v1 的 pilot 标签在执行目录按工具要求写为 test。下列预注册摘要按初始 LF 字节计算。
- 原始输出保存在 `runs/strategy_identification_v1_1/`，每个单元独立目录。

预注册文件 SHA-256 如下。

| 文件 | SHA-256 |
|---|---|
| `preregistration.json` | `8F6BF640695FF3AECFCDC5FFEF03D35100506A6A33FA1AD0BB49928ADE7A45A8` |
| `catalog.json` | `7484D9085811A58BFFBA84BE8DC569A290FAAA39CC9F1815B747D5F951826068` |
| `PREREGISTRATION.md` | `8F20C08DDFB35049897D3CDE567CB68827369C1074ED3D3CBDC36EC2E1125A68` |
| `target/release/liikesim-rs.exe` | `B2BB4F7095EE25775A2414D589AA2E9111A0089F1DF32FFCC966E8246BB89CBD` |
| `target/release/examples/trip_observe.exe` | `5E308F7F2EC16B5A809E79515D4EA7569D01914402511F3F5FC32998935D0B59` |

## 矩阵结果

主指标是 `C = vehicle_seconds + entry_waiting_vehicle_seconds`。每个场景只作为一个配对单位。

| 场景 | 策略 | 总成本 C | 出口数 | 平均排队 m | 最大排队 m | 相对 fixed-108 成本 | 相对 fixed-108 出口 |
|---|---|---:|---:|---:|---:|---:|---:|
| `pilot-mainline-rise` | `fixed-108` | 1,442,156.1 | 2869 | 2.641725 | 66 | — | — |
| `pilot-mainline-rise` | `fixed-90` | 1,516,188.5 | 2811 | 3.884152 | 49 | +5.133453% | −2.021610% |
| `pilot-mainline-rise` | `feedback-14-17` | 1,612,729.4 | 2737 | 4.909678 | 34 | +11.827659% | −4.600906% |
| `pilot-ramp-rise` | `fixed-108` | 1,226,808.0 | 2871 | 3.901228 | 67 | — | — |
| `pilot-ramp-rise` | `fixed-90` | 1,305,421.1 | 2820 | 4.976637 | 51 | +6.407938% | −1.776385% |
| `pilot-ramp-rise` | `feedback-14-17` | 1,388,678.6 | 2750 | 5.555819 | 35 | +13.194453% | −4.214559% |

反馈规则在两个场景的总成本都更高，且两个场景的出口数都更低，命中预注册的 `candidate_rejected` 条件。

## 动作和账本核验

- 两份反馈 `windows.jsonl` 均为 114 个控制窗。
- 两份日志通过 `policy_runner.py --replay-log`，动作不匹配数均为 0。
- 六个行程目录均通过 `trip_analysis.summarize_run`，`valid=true`，守恒和账本检查没有错误。
- 两个场景的派生路网哈希在三条策略之间一致。
- 六个单元使用相同 release 可执行文件哈希。

## v1 原指标补测与边界

v1 初跑只为反馈收集了客户端记录，固定臂行程账本没有奖励。查看成本后才冻结 v1.1 并重跑，六格的行程、窗口、调度和观察器输出逐文件相同。随后在 v1 原目录补跑固定臂客户端，沿用原种子与路网。六份在线日志各 114 窗，动作回放、摘要复算和出口对账均通过。反馈在两场均从 108 逐档降至 60，最后 83 窗保持 60。

| 场景 | 限速 | 平均奖励 | 停车事件 | 拥堵惩罚和 |
|---|---|---:|---:|---:|
| 主线突增 | 108 | −6.05596 | 373 | 305.101 |
| 主线突增 | 90 | −8.97875 | 550 | 356.652 |
| 主线突增 | 反馈 | −11.41643 | 692 | 415.538 |
| 匝道突增 | 108 | −9.43313 | 555 | 398.025 |
| 匝道突增 | 90 | −11.65162 | 703 | 420.203 |
| 匝道突增 | 反馈 | −12.88365 | 780 | 445.505 |

补测使用下方在线命令，目录与场景清单换为 v1，参数换成 `--policy fixed --fixed-speed 108` 或 90，写到独立的 fixed-108-online 或 fixed-90-online。仅评价这条反馈规则，未训练。

## 复现入口

```powershell
python benchmarks/vsl/scenario_library.py validate --catalog benchmarks/vsl/strategy_identification_v1_1/catalog.json
python benchmarks/vsl/policy_runner.py --replay-log runs/strategy_identification_v1_1/<scene>/feedback-14-17-online/windows.jsonl --policy feedback --feedback-low 14 --feedback-high 17
```

固定臂单元使用以下模板。

```powershell
python benchmarks/vsl/trip_runner.py --out runs/strategy_identification_v1_1/<scene>/fixed-108 --catalog benchmarks/vsl/strategy_identification_v1_1/catalog.json --scenario <scene> --fixed-speed 108 --exe target/release/examples/trip_observe.exe
python benchmarks/vsl/trip_runner.py --out runs/strategy_identification_v1_1/<scene>/fixed-90 --catalog benchmarks/vsl/strategy_identification_v1_1/catalog.json --scenario <scene> --fixed-speed 90 --exe target/release/examples/trip_observe.exe
```

反馈臂先生成在线动作，再从同一日志生成行程账本。

```powershell
python benchmarks/vsl/policy_runner.py --out runs/strategy_identification_v1_1/<scene>/feedback-14-17-online --catalog benchmarks/vsl/strategy_identification_v1_1/catalog.json --scenario <scene> --policy feedback --feedback-low 14 --feedback-high 17 --exe target/release/liikesim-rs.exe --port <port>
python benchmarks/vsl/trip_runner.py --out runs/strategy_identification_v1_1/<scene>/feedback-14-17 --catalog benchmarks/vsl/strategy_identification_v1_1/catalog.json --from-policy-log runs/strategy_identification_v1_1/<scene>/feedback-14-17-online/windows.jsonl --exe target/release/examples/trip_observe.exe
```

正式矩阵入口仍保持独立，未把本 pilot 接入 `gate --full`。
