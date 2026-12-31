# 调试（CODE_WIKI §10 分卷）

> 自 `CODE_WIKI.md` 分卷（2026-12-15；为满足文档单体 ≤100 KB 阈值）。

---

## 10. 调试

- `LIIKESIM_LOG_REQ=1`：把每对请求/响应摘要写入 `_req.log`。
- `traj_diag` 的 stderr 在每 6000 步打一次进度，结束时打 `[stats] SimStats {...}` 与
  `[spawn] peak_deferred=... per_road=...`（口径见 `wiki/data-formats.md` §8.4）。

### 10.1 M1 新增的状态字段与访问器（定位 M1 相关问题时看这里）

| 位置 | 名称 | 一句话用途 |
|---|---|---|
| `Vehicle.route_edge`: `RouteEdge` | **第 5 个** M1 新增字段（前 4 个是 `inject_next_speed` / `final_target_lane` / `route_map` / `frozen`） | `routeEdgeId` 的字段化状态，三态枚举 `Unset` / `Exhausted` / `Planned(i32)`（原 `Option<i32>`，TD-27）；`Unset` = 从未被路径计划改写（自然车口径），**不能**由 `route_map` + `route` 纯函数推出 |
| `Simulator.departed_tick`: `Vec<String>` | 本步**出发**的车辆 id 增量 | `getDepartedVehicleIdList` 的数据源；`step()` 开头清空 |
| `Simulator.arrived_tick`: `Vec<String>` | 本步**驶出路网**的车辆 id 增量 | `getArrivedVehicleIdList` 的数据源；`removeVehicle` 的车**不**进 |
| `Simulator.veh_stats`: `BTreeMap<String, VehStats>` | 「曾出现过」全部车辆的逐边统计 | `getAllVehiclesStatistics` 的数据源；出生即建、移除/驶出不删 |
| `Simulator.type_class_name`: `HashMap<i32, String>` | 车型 id → 中文名 | `vehicleType` 属性（避免给 `VehicleParams` 加 `String` 破坏 `Copy`） |
| `Simulator::type_max_speed(type_id)` / `set_type_max_speed(type_id, v)` | 按车型**共享**的速度上限读写 | `maxSpeed` 属性与 `setSingleVehicleMaxSpeed` 共用同一张表（与 VSL 写入点同源） |
| `Simulator::remove_vehicle(id) -> bool` | 从在网车辆表移除 | 返回是否命中；**不**写 `arrived_tick`、**不**删 `veh_stats` |
| `Simulator::insert_external_vehicle(id, params, landing)` / `move_vehicle_to(id, landing) -> bool` | 外部加车 / 摆位的唯一内核 | `addVehicle`/`addVehicleXY` 与 `move*` 共用；`Landing` 把「路段落位 / 连接器落位」的 `pos` 负值约定收敛在一处 |
| `Simulator::route_between(from, to)` / `refresh_route(id)` | 确定性 BFS（最少跳、同层边号最小）/ 按 `route_map` 重算路径 | `setSingleVehicleRoute` 的落地点；跨边时命中新边才重算 |

- `SimStats` 全部字段（`veh_steps`、`mandatory_slow`、`zip_slow`、`lookahead_lead`、`free`、
  `dual_occupy`、`lc_yield`、`lc_will_left/right`、`lc_left/right_unsafe`、
  `lc_start_left/right`、`lc_no_target`、`lc_try_mand/gain`、`lc_nt_mand/gain`、
  `lc_nt_both_blocked`、`lc_nt_dir_not_allowed`、`lc_line_bound_hit`、
  `lc_esc_will/start/unsafe`、`lc_esc_prob_drop`、
  `zip_cap_sub_half`、`zip_cap_sub_tenth`、`conn_follow_sub_tenth`、`zip_release_hit`、
  `chain_steps`、`chain_base_centi`、`chain_final_centi`、`chain_cut_steps`）
  都是**每步计数累计**，用于定位瓶颈而非语义。其中
  `zip_cap_sub_half` / `zip_cap_sub_tenth` 是 dwell 深度诊断（2026-12-09）：
  在 `cap_zip` 站内，当 zipper 触发且确实压低速度时，按压后速度分别记 `< 0.5 m/s`（明显减速）
  与 `< 0.1 m/s`（halting 口径，与 `flow_compare.py:161` 一致）的车辆步数，与只数「是否压低」的
  `zip_slow` 口径分离、不混装。**纯诊断计数，不参与任何行为分支** ⇒ 默认轨迹逐字节不变
  （G1 背书）；不是新开关，不计入 §4.7 的 `LS_*` 数。
- `lc_line_bound_hit` 的口径：本次换道决策中，位置边界（`pos ∉ [0, 路段长度]`，见
  `network.rs::pos_within_road`）否决了**至少一个原本被实线判定放行**的方向的车辆步数。
  **只在 `lane_change_decisions` 这一处计数**（`preferred_change_lane` / `has_safe_change_target`
  两处虽同样接上界，但不计数，避免同一车辆步被记多次）。只有 `LS_LC_LINE_BOUND=1` 时才可能
  非零；开关关闭（默认）时恒为 0。
- `chain_*` 的口径（批次 57，速度链落差归因）：在速度链终点（⑥ 之后、停稳覆写处）累计
  `chain_steps` = 车辆步分母、`chain_base_centi` = **⓪ 基准**速度之和 ×100、`chain_final_centi` = 终值之和 ×100、
  `chain_cut_steps` = 终值严格小于基准的车辆步数。判读：`base_sum/steps` 与 `final_sum/steps` 之差
  就是**整条链（①–⑥ + 停稳覆写）**贡献的压低量。实测该差只有 **0.103 m/s**（14.7% 的步），
  ⇒ 跟驰落差主要来自 **⓪ 基准里的 `min_gap_extra = 5.0`**（标定项），不在链上任何一站。
  **纯计数、不改行为**（G1 逐字节背书），非开关。
- `lc_esc_*` 的口径（逃逸被占用加速车道，`LS_LC_ACCEL_ESCAPE=1` 才可能非零，默认恒 0）：  `lc_esc_will` = 逃逸规则把「增益未达阈值、本不愿换道」的车抬成愿意换道的车辆步数
  （计数点在**意愿判定段**，对应源码 `isWillingToChangeLane:187-191`）；
  `lc_esc_start` = 逃逸选定的目标车道**实际发起**换道的车辆步数（口径同 `lc_start_*`，过闸门+概率）；
  `lc_esc_unsafe` = 逃逸选定的目标车道被**执行闸门**否决的车辆步数。
  `lc_esc_prob_drop` = 逃逸尝试通过安全闸门、但被**概率闸门**丢弃的车辆步数
  （T-705 新增；此前这类尝试没有任何计数器，空转比的分母不完整）。
  四者只统计逃逸目标，**不替代** `lc_left/right_unsafe` / `lc_start_*`（逃逸发起/被拒同时照常记入后者）。
  前置判据口径：`lc_esc_unsafe / (lc_esc_start + lc_esc_unsafe)`，> 0.90 判「空转」；
  含概率丢弃的完整分母为 `lc_esc_start + lc_esc_unsafe + lc_esc_prob_drop`。
- `lc_no_target` 的拆分口径（`lc_try_*` = 进入目标选择的车辆步数，`lc_nt_*` = 其中返回「无目标」的车辆步数）：
  `lc_nt_mand + lc_nt_gain == lc_no_target`；`lc_nt_both_blocked + lc_nt_dir_not_allowed == lc_nt_gain`。
  后两者的划界由纯函数 `classify_gain_target` 唯一给出（「两侧方向都不可用」vs「意愿侧方向不可用」）。
- **安全拒绝的归属（T-001c 起的口径）**：目标选择只回答「想去哪」，安全判定只在执行闸门
  一处（源码两段式：`getTargetLane:389-393` 返回车道 → `changeLane:87` 一票否决）。因此：
  - `lc_left_unsafe` / `lc_right_unsafe` = **选定了方向但闸门拒绝**，**含强制分支**；
  - `lc_no_target` = 只剩「方向不可用」一类，**不含**任何安全拒绝；
    （历史注记：曾用 `lc_nt_mand_unsafe` 记「强制分支候选不安全」，该字段自 T-001c 起无写入点、
    已于 td-burndown 批次删除；安全拒绝一律看 `lc_left_unsafe` / `lc_right_unsafe`。）
  - `lc_no_target` 的下降必然伴随
    `lc_left_unsafe` 等量的上升（重分类，非行为变化——核对口径见 `PROJECT_REFERENCE.md` §2.3.1）。
- 跑着 `liikesim-rs.exe` 时 `cargo build` 会因 exe 占用失败 → 先 `Stop-Process`。

### 10.2 诊断二进制用法与最小示例

`parse_diag` / `sim_diag` 都只接收**一个命令行参数**：路网文件路径（仓库内已带 base64 包装的
`networks/highM.xml`，不需要外部课程目录或本机绝对路径）。两个二进制的参数语义与退出码一致：

| 二进制 | 作用 | 最小示例 |
|---|---|---|
| `parse_diag` | 加载路网，打印 roads / connectors / car_inputs / RSU 摘要 | `cargo run --release --bin parse_diag -- networks/highM.xml` |
| `sim_diag` | 加载路网后步进 500 步，打印每 50 步车辆数与最终值 | `cargo run --release --bin sim_diag -- networks/highM.xml` |

| 情形 | 行为 | 退出码 |
|---|---|---|
| 单个路网路径且可加载 | stdout 打印摘要 / 步进曲线 | 0 |
| `-h` / `--help` | stdout 打印用法 | 0 |
| 无参数、空串、多个参数、`-` 开头的未知参数 | stderr 打印错误与用法 | 2 |
| 路径不存在 / 读取失败 / 解析失败 / 空路网（零字节、纯空白或无路段） | stderr 打印可读中文错误（不 panic） | 1 |

定向测试：`cargo test --release --bin parse_diag --bin sim_diag`。

### 10.3 并行工作流与环境坑

- **worktree 并行隔离**：子智能体必须在自己的 `.worktrees/<票>` 内改文件。直接在主工作树改会：(a) 其他并发 worktree 看不到（它们各自 checkout 旧基线）⇒ 下游票会正确报 BLOCKED；(b) 主树改动未 commit 时，`git checkout --` 还原即丢工作。派单 prompt 必须显式写明工作目录，收尾必查主树 `git status` 为空。
- **并行 worktree 不要共用 `target`**：构建类门禁（`cargo build` / `test` / G1 / 冒烟）要么各 worktree **独立 `target`**，要么直接在主树跑；`runs` junction 相反是安全的（它只被 `doc_sync` 做路径存在性校验读，不参与构建）。断开用 `cmd /c rmdir <path>`（只删链接，主树 `target` 完好，断完 `Test-Path` 复核）。
- **`.NET` 相对路径写在 `cd` 之后仍落到「启动目录」**：PowerShell 的 `cd` 只改 `$PWD`，**不改 .NET 的 `Environment.CurrentDirectory`** ⇒ PS cmdlet 用 `$PWD` 解析相对路径（正确落在 worktree），而 `[System.IO.*]` / `[IO.File]::*` 用 .NET CWD（仍是进程启动目录 = 主树）。**判据命令**：`"PS=$PWD"; "DOTNET=$([Environment]::CurrentDirectory)"` —— 两者不一致时**禁止**任何 `[System.IO.File]` 相对路径写。**防法**：变异/还原一律用 `edit` 工具（或只用绝对路径）；还原后跑 `git diff --exit-code -- <file>`（exit 0 = 复原完整）。
- **变异实验/临时改动还原后必须刷新 mtime**：`Copy-Item` **保留源文件 mtime** ⇒ cargo 判定未变更、**不重编** ⇒ 测试跑在变异后的旧二进制上，表现为"源码里明明有 `.round()` 但测试红"或反过来送假绿。还原后必须 `(Get-Item <file>).LastWriteTime = Get-Date`，或 `cargo clean -p liikesim-rs`。
- **PowerShell 编辑坑**：源文件一律不用 PowerShell 做内容拼接，只用 `edit` 工具 / 编辑器逐块替换；脚本生成器如必须用，先写临时文件再 `git diff` 确认。含反引号的文本不要用 PowerShell 双引号内嵌 `python -c "…"` 批改（PowerShell 把反引号当转义符：`` `v ``→`\x0b`、`` `b ``→`\x08`、`` `f ``→`\x0c`，并吞掉前导字符）：批改脚本写成文件（`write` 工具落 `.py` 再执行），文本用 `edit` 工具改。
- **worktree / CI 干净克隆没有 `runs/`**：`.gitignore` 有 `/runs` ⇒ 新 worktree / CI checkout 后没有 `runs/` 目录，而 `doc_sync --check` 默认校验文档里反引号包住的 `runs/...` 路径存在性。本地 worktree 建 junction `New-Item -ItemType Junction -Path runs -Target 'D:\Desktop\ai-course\liikesim-rs\runs'`；CI 显式 `python scripts/doc_sync.py --check --skip-runs-refs`（只跳过 `runs/` 引用存在性，G1 / `LS_*` 仍校验）。
