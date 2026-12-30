# 0.7.0 五类合成路网正式矩阵执行器

本目录在不改动 `benchmarks/model_validation/synthetic/v1`–`v5` 资产的前提下，提供统一矩阵执行器 [run.py](run.py)。默认 `--version v1` 使用五份只读 v1 profile，`--version v2`/`v3`/`v4`/`v5` 使用冻结的独立 profile，`--version v6`（多入口高速分组观测与组级判定）与 `--version v7`（双路口逐周期恢复判定）使用新版独立 profile。结果清单见 [Rust-only smoke](SMOKE_RUST_REPORT.md)、[v1 formal 正式矩阵](FORMAL_REPORT.md)、[v2 formal](FORMAL_V2_REPORT.md)、[v3 formal](FORMAL_V3_REPORT.md)、[v4 Rust 预研](SMOKE_V4_REPORT.md)与 [v4 formal](FORMAL_V4_REPORT.md)、[v5 Rust 预研](SMOKE_V5_REPORT.md)与 [v5 formal](FORMAL_V5_REPORT.md)、[v6 Rust 预研](SMOKE_V6_REPORT.md)与 [v7 Rust 预研](SMOKE_V7_REPORT.md)、[v6 正式矩阵](FORMAL_V6_REPORT.md)与 [v7 正式矩阵](FORMAL_V7_REPORT.md)。

## 运行模式

| 模式 | 命令 | 引擎 | 授权门 | 判定 |
|---|---|---|---|---|
| `smoke` | `python -m benchmarks.model_validation.synthetic.matrix.run --mode smoke --out runs/synthetic_v1_rust_smoke` | 仅 Rust（每 profile 含 `traj_diag` 2× 复现与全部 Rust 臂） | 无需 Java | `formal_matrix=false`，`formal_verdict=not-run-rust-smoke` |
| `formal` | `python -m benchmarks.model_validation.synthetic.matrix.run --mode formal --confirm-formal --out <目录>` | Rust + Java（v1 为 `r1..r3`，v2–v7 为 `r1..r5`）。Java 使用隐藏桌面，在端口 7000 顺序运行 | 必须显式 `--confirm-formal` 且端口为 7000，否则 exit 2 | 逐重复组调用对应版本的 `check.decide` 产出 `supported / inconclusive / not_supported / invalid` |
| `verify` | `python -m benchmarks.model_validation.synthetic.matrix.run --verify <目录>` | 无（纯离线复核） | 无需 | 重验封签、输入指纹、五项完整性与判定 |

## 密封目录布局

- `inputs.json`：冻结的运行前快照（git HEAD、所选 profile 外部锚点与双哈希、源文件 LF 哈希、适用时记录 `offset10` 派生网哈希、二进制 SHA-256）。
- `manifest.json`：模式、`inputs_sha256`、前后漂移检查、逐 profile 判定与退出码。
- `inventory.json` / `REPORT.md`：紧凑结果清单与 Markdown 报告。
- `<profile>/traj_repro/{data.json,sha256.txt}`：`traj_diag` 两次复现密封记录。
- `<profile>/sessions/<key>/{data.json,sha256.txt,server.log,work/}`：单次协议会话密封记录，含 `start_attempts`、`start_replies`、`tick_stats`、`event_receipts`、`vehicle_ledger` 与原始 `run` 载荷。`server.log` 与 `work/` 隔离在会话目录内，避免污染仓库根。
- `<profile>/<key>.interrupted/` 与 `<profile>/traj_repro.interrupted/` 保留续跑前的未密封现场，重名时依次追加 `-2`、`-3`。复核仍拒绝 `sessions/` 下的任何计划外目录，包括同名备份。旧归档如有此类目录，先核对确为中断现场，再移至该 profile 根目录的空闲名称，保留已有封签与失败记录。

## 完整性与失败语义

- 五项 `integrity_checks` 全部从原始密封记录重算，禁止硬编码：
  1. `input_fingerprints`：运行前后重跑对应版本的 `check.load_profile` 与二进制 SHA-256 比对。
  2. `session_matrix`：精确匹配计划会话集合、无多余目录、封签与 `identity` 完好、`start_attempts` 在政策内（Rust = 1，Java ∈ [1, 2]）。
  3. `observation_coverage`：非空、哨兵正常、时间单调且误差 ≤ `time_tolerance_s`、期末在网为 0、VSL 区整段有样本、分窗完整、`signal_observations` 覆盖精确 `(tick, traffic_light_id)` 网格。
  4. `event_receipts`：每条事件与 `arms.<arm>.events` 逐项一致且回复成功；无事件臂不得出现控制回执。
  5. `vehicle_ledger`：由逐车账本独立重算 `entered/exited/present_end/origins/exits/od`，要求无非法末边、全部注册 OD 命中、边际严格闭合。
- `reruns=0`：已落盘的 `failure.json` 在 `--resume` 下**不会**静默重跑。已密封通过的单元直接复用，已有封签却缺数据或摘要不符的单元按损坏处理。进程中断留下的未密封目录会改名保留现场后重跑，缺少最终 `manifest.json` 时凭 `inputs.json` 直接续跑。
- 拒绝覆盖非空输出目录（exit 2）；若不传 `--confirm-formal` 调 `formal` 直接 exit 2。

## 边界

- 跨引擎判定只检查结构与控制响应方向，不声称数值等价或 highM 七项验收带。
- 本执行器不修改 `src/`、`LS_*`、`Cargo.*`、`networks/`、`v1/` 预注册或任何 `source_sha256_lf` 文件。
