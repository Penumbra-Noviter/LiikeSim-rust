# highM 预注册正式矩阵结果（批次 273）

按 [PREREGISTRATION.md](PREREGISTRATION.md)、[preregistration.json](preregistration.json) 与 [ADR-34](../../reference/adr.md#adr-34) 执行正式非训练矩阵，不训练，不修改本版预注册。

- 运行基线：`cbb31e1855de47d83b9daf7a693b11317d1e58c6`。
- 运行二进制：`target/release/examples/trip_observe.exe` SHA256 `A69BE10CE121C9B3DF9699F146924BD19A7AA6CE7611F184F7AB08E8F85DD949`；`target/release/liikesim-rs.exe` SHA256 `BB07CCC7F1E3FCFF26AE2D72030A69EB0102EAB1F8055FAFAAFFD61047630C54`。
- 预注册文件：`preregistration.json` SHA256 `61E4BD1DB3617D885F4E02FEA2CBD7198E07D2C9D399E3D1134DB586846121DC`；`scenarios/preregistered.json` SHA256 `4D2DA618A082785AB5A797709A690DDC0A180E4BB8CE7582F3A94B84F0C3FE16`。
- 统计期 `(180, 3600]`，窗口 30 s，时长 3600 s；每场景每臂一次。固定臂用 `trip_runner.py --fixed-speed`，反馈臂用 `policy_runner.py --policy feedback`（客户端种子 42）保存动作后经 `trip_runner.py --from-policy-log` 回放。

## 验证集（先于测试集运行并冻结胜者）

验证集三类各一场景，分别跑恒 90 与恒 108 km/h。成本 `C = vehicle_seconds + entry_waiting_vehicle_seconds`，取三场景均值；精确平局按预注册选 108。

| 场景 | 固定 90 成本 | 固定 108 成本 | 90 在网车秒 | 108 在网车秒 | 90 入口等待车秒 | 108 入口等待车秒 | 90 出口 | 108 出口 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| val-steady | 958107.7 | 874092.9 | 186610.7 | 177556.9 | 771497.0 | 696536.0 | 2825 | 2879 |
| val-burst | 1503904.3 | 1435002.3 | 167045.9 | 158130.7 | 1336858.4 | 1276871.6 | 2777 | 2826 |
| val-ramp | 1205399.4 | 1135111.3 | 190730.0 | 186050.4 | 1014669.4 | 949060.9 | 2784 | 2830 |
| 三场景均值 | 1222470.4667 | 1148068.8333 | — | — | — | — | — | — |

六次运行均通过车辆守恒与逐窗账本核验（`valid=true`，`edge_exit_difference=0`，窗口 120 个）。

**验证胜者：固定 108 km/h**（三场景平均总成本 1148068.8333 < 1222470.4667）。胜者在打开测试集前记录于本文件并提交；`runs/b273/validation/` 保留六份原始行程目录，`runs/b273/validation_winner.json` 为独立复算记录。
