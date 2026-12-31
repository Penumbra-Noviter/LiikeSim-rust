# 诊断工具全表

[返回 CODE_WIKI §7](../CODE_WIKI.md#7-诊断工具全表)。工具计数见主文档，以下保留原小节编号。

## 使用导航

按「日常入口 → 兼容对拍 → 历史复验」选入口：日常验证与回归只用第一层；改动触及原版协议面时加第二层；
需要归因探针或守卫工具时用第三层。本层只做索引，不改下面 §7 全表的小节编号与命令示例，全部顶层脚本仍在表中登记。

### 日常入口（验证 / 验收 / 本地回归）

| 入口 | 用途 | 详见 |
|---|---|---|
| `tools/gate.py` | 一键门禁：`--fast`（提交前）／`--full`（收尾全量，含语料对拍与变更量核算） | §7.7 |
| `tools/local_verify.py` | 本地两套 Cargo 测试入口（根 crate + GUI） | §7.7 |
| `tools/r5_accept.py` | 轨迹 7 项验收对照表（双口径并列，口径无关指标不一致即 exit 1） | §7.2 |
| `tools/band_selfcheck.py` | 目标带自洽性（原版轨迹必须每项进带，已挂 `gate.py --full` 的 `bands` 段） | §7.2 |
| `tools/proto_smoke.py` | 协议冒烟（真 socket 自起自停，按 M1–M6 分节断言） | §7.6 |
| `tools/gui_smoke_check.py` | GUI 窗口冒烟（`--archive` 解包后跑同一条冒烟） | §7.0 |
| `tools/run_e2e_train.ps1`、`tools/e2e_restart_smoke.py`、`tools/archive/verify.ps1` | 端到端：指定回合跑测／两回合重启回归冒烟／快速健康检查 | §7.5 |
| `tools/model_validation.py` | 跨路网、跨场景模型验证（可复现性与边界，只报告已建立的适用面） | §7.7 |
| `tools/multi_io_validation.py` | 多入口多出口高速合成路网验证（加载/守恒/特有行为/VSL 控制响应/跨引擎结构；`--with-java` 启动原版） | §7.7 |
| `tools/consecutive_merge_diverge_validation.py` | 连续合流与分流高速合成路网验证（3 入口/3 出口/9 条 OD、连续合流/分流与 VSL 控制段覆盖、跨引擎结构；`--with-java` 启动原版） | §7.7 |
| `tools/bottleneck_lane_validation.py` | 瓶颈车道缩减与临时封闭合成路网验证（3→2 缩减、渐变合流、单 OD、`setLaneOpen` 临时封闭与重开响应、跨引擎方向；`--with-java` 启动原版） | §7.7 |
| `tools/signal_intersection_validation.py` | 单个信号交叉口合成路网验证（相位轮转、红停绿行、`setPhaseState` 控制响应、跨引擎结构；`--with-java` 启动原版） | §7.7 |
| `tools/signal_intersection_v2_validation.py` | `signalized_intersection` v2 evaluator：合并控制前重复红停绿行窗口，复用冻结 v1 网络检查与控制响应判据 | §7.7 |
| `tools/signal_intersection_v3_validation.py` | `signalized_intersection` v3 evaluator：在独立高需求网络上复用 v2 结构与控制响应判据 | §7.7 |
| `tools/signal_intersection_v4_validation.py` | `signalized_intersection` v4 evaluator：在总量不变的非对称需求网络上复用 v3 结构与控制响应判据 | §7.7 |
| `tools/signal_intersection_v5_validation.py` | `signalized_intersection` v5 evaluator：在恢复窗对齐到首个东西向绿灯相位的非对称需求网络上复用 v4 判据 | §7.7 |
| `tools/signal_corridor_validation.py` | 双路口协调控制、逐车穿越配对与非零 XML 偏移对照 | §7.7 |
| `tools/multi_io_validation_v6.py` | `multi_entry_exit_highway` v6 采样与组级 evaluator：窗内分组观测、基线同阈值超限、独立 Java 重复分布判定 | §7.7 |
| `tools/signal_corridor_validation_v7.py` | `signal_corridor` v7 采样与逐周期 evaluator：全 360 s 相位、可放行/晚到/未放行分类、Cycle 5–7 恢复服务与 offset10 | §7.7 |

| `benchmarks/model_validation/synthetic/v1/check.py` | 0.7.0 五类合成路网预注册离线校验。按独立 profile 检查 canonical 双哈希、拓扑/需求、源文件指纹、偏移派生网和重复键，不启动仿真，不签发正式结果 | 模型验证 |
| `benchmarks/model_validation/synthetic/v2/check.py` | 0.7.0 `signalized_intersection` v2 独立 profile 离线校验与重复判定 | 模型验证 |
| `benchmarks/model_validation/synthetic/v3/check.py` | 0.7.0 `signalized_intersection` v3 高需求独立 profile 离线校验与重复判定 | 模型验证 |
| `benchmarks/model_validation/synthetic/v4/check.py` | 0.7.0 `signalized_intersection` v4 非对称需求独立 profile 离线校验与重复判定 | 模型验证 |
| `benchmarks/model_validation/synthetic/v5/check.py` | 0.7.0 `signalized_intersection` v5 恢复窗对齐独立 profile 离线校验与重复判定 | 模型验证 |
| `benchmarks/model_validation/synthetic/v6/check.py` | 0.7.0 `multi_entry_exit_highway` v6 分组观测与组级判定独立 profile 离线校验 | 模型验证 |
| `benchmarks/model_validation/synthetic/v7/check.py` | 0.7.0 `signal_corridor` v7 逐周期恢复判定独立 profile 离线校验 | 模型验证 |
| `benchmarks/model_validation/synthetic/matrix/run.py` | [合成路网矩阵](../benchmarks/model_validation/synthetic/matrix/PLAN.md)支持 `--version v1` 至 `v7`。`--mode smoke` 仅运行 Rust，`--mode formal --confirm-formal` 经授权后按所选版本运行 Rust 与 Java，`--verify` 离线校验封签并重算判定。 | 模型验证 |

### V0.4.0 实验入口（非 `tools/` 顶层脚本，不计入工具数）

- `benchmarks/experiments/cli.py`：跨路网实验唯一命令入口（默认加载 v4 预注册，`--profile v3`/`v2` 指向冻结历史）。`python -m benchmarks.experiments.cli smoke --out <目录>` 运行单 Rust 单元并产出可复现报告（`manifest.json` 标 `formal_matrix: false`，非正式判定）；`formal --confirm-formal` 为全矩阵规划/续跑（**不进 `gate.py --full`**；正式矩阵须用户明确授权；v2 已于 T-1145 运行判 invalid；v3 已于 T-1147 运行判 partial，报告 `RAMP_CROSS_ENGINE_REPORT_V3.md`；v4 已于 T-1149 运行，469/469 有效、G1–G8 全过、判 supported，报告 `RAMP_CROSS_ENGINE_REPORT_V4.md`）。

### 兼容对拍（原版对照）

| 入口 | 用途 | 详见 |
|---|---|---|
| `tools/m1_parity_diff.py` | M1 车辆族逐字段 diff（原版黄金响应 vs 本实现） | §7.6 |
| `tools/m2_parity_diff.py` | M2/M4/M5/M6 语料驱动对拍（同一比对器按语料自述重放比对） | §7.6 |
| `tools/m3_parity_diff.py` | M3 路段/车道族对拍（按 `kind` 策略表定比较口径） | §7.6 |
| 黄金语料 `tools/golden/` | 入库、可 diff、CI 可复现：`tools/golden/m1_cmds/`、`tools/golden/m2_signals.json`、`tools/golden/m3_roads.json`、`tools/golden/m4_datacapture/`、`tools/golden/m5_obstacles/`、`tools/golden/m6_people_nmv/` | §7.6 |
| 原版采集 `tools/orig_cmd_probe.py`、`tools/m3_probe.py`、`tools/m4_probe.py`、`tools/m5_probe.py`、`tools/m6_probe.py` | 起原版 jar 采黄金响应（环境不可用即退出码 3，不伪造数据） | §7.6（m5/m6 见 §7.1） |
| 原版抓取 `tools/orig_socket_traj.py`、`tools/archive/orig_probe.py`、`tools/orig_capture.py`、`tools/orig_traj.py` | 从原版抓轨迹与原始响应（socket 优先，HTTP 只适合看位置） | §7.1、§7.5 |
| `tools/make_port_variants.py`、`tools/shadow/` | 并行对拍的端口变体 jar／原版插桩工具链（不改 jar 本体） | §7.1 |

**原版 jar 起停规程（在线对拍前必读）**；完整操作规程另见 `.scratch/parity-m1/spike-orig-online.md` 末节（本机坐标）：

① 起法：`D:\Desktop\ai-course\jre\bin\java.exe -Dfile.encoding=UTF-8 -jar D:\Desktop\ai-course\simapp-socket.jar`，端口 **7000**；`-Dfile.encoding=UTF-8` 不能省。
② **每个新进程的第一次 `start` 必失败**（`开启仿真失败：null`），重试第二次才成功；不重试会得到 `未识别车辆类型：{t}`（车型表未载入）的假象。
③ **每次 `simulationStep` 后用 `getEdgeIdList` 做哨兵**：返回 `[]` = 原版换道 NPE 把整场景重置了（`getSimulationTime` 回 0），该段断言必须作废 + 重 `start`，否则会误判成"命令把车删了"。
④ **两个调用会直接关掉 socket 连接**：`getRsuReceivedBsms`（NPE）与任何**缺必填键**的命令 ⇒ RSU id 直接从路网 XML 取（`rsuName="RSU_1"`），别用命令探。
⑤ jar 会在**当前工作目录**写 `communication_log/` 与 `conf/` —— 启动时把 CWD 设到 `runs/`，否则仓库根会多出两个未跟踪目录。
⑥ **同一 jar 进程的第二次 `start` 不重置 `endTime`**：仿真在**第一次跑的时长**处**静默停止**（`simulationStep` 照常返回、`getAllVehiclesInfo` 返空、驱动 loop 正常结束）⇒ 表现为「跑到 1150 s 但 CSV 只到 ~610 s」，不报错。**要跑更长必须重启进程**（`Stop-Process` → 重新 `Start-Process` → 确认 7000 LISTENING）。判据：`probe.csv` 的 `max(sim_time)` 是否等于 `--end`。

**原版 Java 隐藏桌面启动（Windows）**：无前台窗口跑原版 Java 用 `benchmarks/experiments/server.py` 的 `start_server(..., hidden_desktop=True)`（实现 `benchmarks/experiments/hidden_desktop.py`：`CreateDesktopW` + `CreateProcessW(lpDesktop)`，stdout/stderr 重定向）；仅 Windows/java 生效，默认仍 `hidden_desktop=False`，jar 字节/JVM 参数/端口/协议与前台启动相同（窗口建在隔离桌面）。首次 `start` 仍可能 `开启仿真失败：null`，1.5 s 后重试一次，失败即判 invalid。**不要改 `benchmarks/experiments/server.py` 与 `hidden_desktop.py`**：它们已纳入 `benchmarks/vsl/dynamic_response/v2/run.py::input_fingerprints` 的冻结指纹（改任一文件会让 v2 `--check` 失配）；需改行为须新建版本/新预注册。

### 历史复验（诊断探针与守卫）

| 入口 | 用途 | 详见 |
|---|---|---|
| 诊断二进制 `parse_diag`、`sim_diag`（`traj_diag` 导出轨迹） | 路网解析摘要／车辆数增长曲线／轨迹导出与诊断计数器；参数语义、退出码与最小示例见 [wiki/debugging.md §10.2](debugging.md#102-诊断二进制用法与最小示例) | §7.5 |
| 宏观/区域统计探针（`tools/flow_compare.py`、`tools/entry_release.py`、`tools/accept_error.py`、`tools/archive/collect_episodes.py`、`tools/dwell_decomp.py`） | 区域口径统计、入口放行探针、多配置排序、回合汇总、停留时间分解 | §7.2 |
| 车道/里程维度探针（`tools/speed_profile.py`、`tools/lane_band_profile.py`、`tools/lane_occupancy.py`、`tools/archive/window_occupancy.py`、`tools/lc_positions.py`、`tools/lc_matrix.py`） | 分带/分车道速度与占用剖面、换道时机与换道矩阵 | §7.3 |
| 入口/停车/合流机理探针（`tools/archive/entry_report.py`、`tools/archive/halt_breakdown.py`、`tools/stop_dwell.py`、`tools/merge_capacity_probe.py` 等） | 投放与入口门控、停车样本与停车起点、停驶时长、合流区通行能力等归因探针（全节见 §7.4） | §7.4 |
| 专项探针（`tools/vsl_probe.py`、`tools/archive/e2e_decomp.py`） | VSL 语义对照／端到端奖励的分量与位置分解 | §7.5 |
| 搬移与 API 面守卫（`tools/verify_move.py`、`scripts/api_surface_check.py`） | 纯搬移逐字节验证／`pub` 面收窄守卫 | §7.8 |
| 其它守卫（`tools/test_name_diff.py`、`tools/check_no_window.py`、`tools/runs_guard.py`） | 测试名差异门禁／`_spawn.py` 约定的机械判据／`runs/` 体积盘点与保留策略 | §7.7、§7.0、§7.5 |
| 公共入口模块（`tools/_spawn.py`、`tools/_proof_harness.py`、`tools/_probe_table.py`） | 被其它工具 import 的公共实现（本身不是诊断工具） | §7.0 |

---

### 7.0 公共入口（被 §7 其它工具 import，本身不是诊断工具）

| 模块 | 用途 |
|---|---|
| `tools/_spawn.py` | **Windows 无窗启动的唯一入口**：`no_window()` 在 Windows 上返回 `{"creationflags": subprocess.CREATE_NO_WINDOW}`、其它平台返回 `{}`，调用点统一写 `**no_window()`；治的是「Python 工具召唤 `liikesim-rs.exe serve` / `taskkill` / `java.exe` 时闪过黑色控制台窗口」（T-801-08）。判定逻辑只此一处，不在各工具里复制 `os.name == "nt"` 三元式（TD-51/53/82 同族的「第 N 份副本」防治）。`python tools/_spawn.py` 是它的自检（exit 0/1） |
| `tools/gui_smoke_check.py` | **GUI 窗口冒烟自动检查器（批次 158 / T-914B / TD-228, TD-229；批次 163 / T-919A 增 `--archive`）**：启动 `liikesim-gui --smoke-seconds ...`（`**no_window()` 无控制台），解析 `[smoke]` 行；Windows 下用 psapi `GetProcessMemoryInfo` 周期采样 WorkingSet（`--warmup-seconds` 跳过启动预热，默认 2 s）；判定 exit 0 / 冒烟字段齐全 / frames≥1 / accepted_frames≥1 / sim_time>0 / avg_fps ≥ `--min-fps`（默认 5）/ 峰值 WorkingSet ≤ `--max-working-set-mb`（默认 600 MB）/ 波动 ≤ `--max-growth-mb`（默认 80 MB）；非 Windows 显式跳过内存判定；`--archive <zip>` 解压到临时干净目录（拒绝绝对路径/`..`/盘符穿越条目）定位包内 `liikesim-gui.exe` 与 `sample/*.xml` 并以解压目录为 CWD 跑同一条窗口冒烟（`--net` 可覆盖样例）；`--self-check` 17 条合成判定/归档路径自检（不启动 GUI；含路径穿越/绝对路径/盘符/坏 zip/缺 exe 拒绝）；`--json` 输出结构化结果；exit 0/1/2 |
| `tools/_proof_harness.py` | **真 socket 验收工具（`proto_smoke.py` / `m2_parity_diff.py` / `m3_parity_diff.py`）的共用传输 / 进程 / CLI harness**（TD-211 / T-136A）：`ProtoSocket`（单行 JSON + `\n` 分帧）、`repo_root` / `clean_env`、`port_report` / `port_in_use` / `wait_port_free` / `wait_port_bindable`（占用判据 = `netstat -ano` 本地地址列非 `TIME_WAIT` 行，`netstat` 字面命中行只留证）、`start_server` / `kill_tree` / `connect`、`port_arg` / `tail`。只收管道，不收黄金期望 / 比对策略 / `_fmt` / `_clip` / 各工具 `_parse_args`（那是各工具自己的断言口径）。`python tools/_proof_harness.py` 是它的自检（exit 0/1） |
| `tools/_probe_table.py` | **只读诊断探针共用表格 helper**（TD-212 / T-137A）：`fmt_num` / `fmt_pct_ratio` / `quantile_nearest` / `ratio_or_none` / `split_path_label` / `read_csv_header` / `split_probe_row`，供 `edge_speed_probe.py` / `merge_capacity_probe.py` / `ramp_capacity_probe.py` 别名导入（删 7 个同名同体副本）。**只收同名同体**：`zip_sustain_probe` 的 `_pct(hit,total)` / `_split_arg` 与 `dwell_decomp` 的 `_pct(hist,q)` / `_fmt_pct` / `_split_item` 语义不同，保持本地；各探针 `analyse` / `gate*` / `report` 不动。`python tools/_probe_table.py` 是它的自检（exit 0/1） |
| `tools/check_no_window.py` | **`_spawn.py` 约定的机械判据**：`tools/*.py` 里每个 `subprocess.Popen` / `subprocess.run` 调用点的实参列表内都必须出现 `**no_window()`。用 `tokenize`（不是文本 grep）——调用点多为多行写法，而纯括号配对会把 docstring 里的用法示例误数成调用点。**三值退出码契约**：`0` = 范围内零漏 / `1` = 有漏（逐条打印 `文件:行号`）/ `2` = 用法或 IO 错、或**无法扫描**（目录不存在、无 `.py`、源码语法错、出现 `from subprocess import run` 或 `import subprocess as sp` 这类本脚本解析不了的写法、以及**工具自身判据自检失效**）。「查不到」与「查到了没问题」刻意分成两个结论，绝不因为扫不出来就报 0。`--allowlist a.py,b.py` 给定时，范围外的漏项只作 `[OUT-OF-SCOPE]` 上报（不判失败但不许静默）。被合成路网预注册 profile 的 `source_sha256_lf` 锁定且当前字节仍与锁定值一致的文件（如 `multi_io_validation.py`）中漏项只作 `[FROZEN]` 上报（为补无窗标志改文件会破坏冻结锚点；内容改动使哈希失配后豁免自动失效、照常判漏）。调用点清单的数字**不写在这里**：每次运行自打印「合计调用点 N 处 / 已带 M 处」，本页不存第二份会漂移的数 |

**连接器样本口径（贯穿所有轨迹对照工具）**：原版 `is_transfer=1` 时**保留 `from_edge/from_lane`
（上游）**，`position` 是**连接器进度**（正数，0–40 m）；本实现记 `pos < 0`，而 `edge` 是
**`to_edge`（下游）**。只按 `is_transfer` 过滤会造成「原版剔了、本实现没剔」的隐式双口径。
**逐车道对照必须两侧同口径剔除**，见 `wiki/data-formats.md` §8.3。

> **纠错（2026-11-27，带实测证据）**：本文件 2026-11-26 版与 `AGENTS.md` 旧 §3.4 都写成
> 「原版 `is_transfer=1` 记**下游** edge，本实现 `pos<0` 记**上游** edge」——**父子关系写反了**。
> `runs/orig_sock_highM/traj.csv`（原版 socket 抓的 3700 s 轨迹，**185,255 条** transfer 样本）实测两行：
>
> ```text
> 9.5,1_2_1,1,1,30.0,1.4085,1,2822.7599,1979.0328     ← edge=1（上游）  position=1.4085（连接器 1→2 进度）
> 18.3,1_2_1,3,1,30.0,6.1981,1,3086.7593,1978.9094    ← edge=3（上游）  position=6.1981（连接器 3→4 进度）
> ```
>
> 即**原版是记上游 + 正进度**，**本实现才是记 `to_edge` + 负 `pos`** 的一方。
> 结论不变（逐车道对照仍必须两侧同口径剔除），**理由改正**：不是"原版剔下游、我们剔上游"，
> 而是"原版与我们的 `edge` 归属相反、`position` 符号相反"。

### 7.1 抓原版

| 工具 | 用途 |
|---|---|
| `tools/orig_socket_traj.py` | 从原版（socket 7000，`simapp-socket.jar`）抓 `edge/lane/speed/position/x/y`（**推荐**） |
| `tools/orig_traj.py` | 从原版（HTTP 8010）抓逐车位置轨迹（**教育版 jar，无 OBU，只适合看位置**） |
| `tools/archive/orig_probe.py` | 用**官方 socket 协议**采集扩展属性（`lastSpeed/acceleration/nextEdgeId/routeEdgeId`）；并证明该协议里没有 `gap2pred` |
| `tools/m5_probe.py` | **M5 障碍物族 2 条命令的原版在线探针**（T-501c）：起 `simapp-socket.jar` → `start` 重试 → 采 20 个 case（读侧四形态 / 加落石 / 三属性回读 / 第二块顶替 / 塌方 / 未知类型 / 五条缺键坏值 / 负坐标原样），落 `tools/golden/m5_obstacles/orig_responses.json`（**受版本控制**，是语料的唯一来源）。**case 顺序是契约**：会让原版关连接的 `P8*` 必须排在全部读侧 case 之后（否则后续用例拿到假空响应），脚本内 `assert_case_order()` 把这条钉成断言。环境不可用 ⇒ 退出码 `3` + `UNAVAILABLE.log`，**不伪造数据** |
| `tools/m6_probe.py` | **M6 行人族 + 非机动车族 10 条命令的原版在线探针**（T-601a，派生自 `m5_probe.py`）：起 `simapp-socket.jar` → `start` 重试 → **一个会话**跑 Phase 0–I 覆盖 P1–P37，落 **262 条 case** 到 `tools/golden/m6_people_nmv/orig_responses.json`（**受版本控制**，是 M6 语料的唯一来源）：读侧四形态 / 加人 / 大坐标 f32 判别 / 角度环绕 / 缺 id 三串 / `attributes` 三段 / 关连接 14 条 / 让行可达性 / 永久毒化。`--phases` 可按 phase 独立重跑；`assert_case_order()` 把「关连接段位置」与「毒化段必为末例」钉成断言；脚本内零响应字面量；环境不可用 ⇒ 退出码 `3` + `UNAVAILABLE.log`，**不伪造数据** |
| `tools/make_port_variants.py` | 生成不同 socket 端口的 `simapp-socket-<port>.jar` 副本（并行跑原版对照用，逐条目校验） |
| `tools/shadow/` | **原版插桩工具链**（类遮蔽，不改 jar 本体）：在 `KraussModelImpl.followSpeed` 入口打印 `[ZIP]` 行——**触发面 = `isTransfer ∧ gap2pred < 20`**（批次 63 从旧的「`speed<0.3`」放宽，旧条件只能看到已经停下的车），字段含 `t/edge/lane/tPR/speed/gap/predSpd/vsafe/vmin/out/nextSpeed/caller/cls/pred`，`caller` 区分「CalculateSpeed 的同车道调用」与「`zipperMergeVehicles` 的合流调用」。重建与规程见其 `README.md`（**同一进程第二次 `start` 不重置 `endTime`**，见 `AGENTS.md` §6）|

### 7.2 宏观/区域统计

| 工具 | 用途 |
|---|---|
| `tools/flow_compare.py` | 按训练程序的区域口径（vsl/merge/ramp）统计轨迹，输出速度/车辆数/停车/行程时间/换道次数 |
| `tools/flow_compare.py --geometry` | 忽略轨迹 CSV 自带的 edge/lane 列，强制几何分类（与原版同一口径） |
| `tools/flow_compare.py::analyse_dual` | **双口径一次算两遍**（TD-140，批次 67）：`col` = 信 CSV 的 `edge/lane` 列、`geo` = 按坐标分类。存在理由：两侧对连接器样本的 edge 归属相反（原版保留上游 `from_edge`、本实现记下游），任何「按 edge 过滤」的指标在单一口径下都在量不同的东西。口径无关量（`unique_vehicles`/`mean_vehicle_count`/`peak`/`stop_events`）两套必须相同，工具据此自检 |
| `tools/r5_accept.py` | **验收对照表（双口径并列）**：每份 CSV 同时算 `col`/`geo`，每行输出 `官方值 ✓/✗ [列|几何]`。官方口径按指标分配（`METRIC_COHORT`）：`rsu_mean_halting`/`ramp_speed_ms`/`merge_speed_ms` → `geo`（都按 region 的 edge 过滤算）；`lane_changes` → `col`（几何会改写 lane 归属，实测 2178→3109）。`merge` 的带已按同一规则重锚为 **10.7–11.7**（原版几何 11.183 ⇒ 11.2 ± 0.5）。`--geometry` 保留为强制全几何（历史对拍）。口径无关指标两套不一致时打印 `[口径自检 FAIL]` 并 **exit 1** |
| `tools/band_selfcheck.py` | **目标带自洽性门禁**（TD-142）：原版轨迹（默认 `runs/orig_sock_highM/traj.csv`）在 `r5_accept` 的官方口径下必须**每项进带**。存在理由：带「来自原版实测」，口径一变而带不重锚就会出现「原版自己判 ✗」（实测：`merge` 旧带 11.2–12.2 vs 原版几何 11.183）。退出码 `0` 全进带 / `1` 有出带 / `3` 缺基准轨迹；已挂进 `gate.py --full` 的 **`bands`** 段 |
| `tools/entry_release.py` | **入口放行探针**（只读，T-69A / TD-141）：以 **edge1 的一次投放**为单元，量 `t_clear15`（首现 → 首次 `pos ≥ 15`，阈值 = `SEEN_DISTANCE(10)` + 半车长）、同车道相邻投放间隔 `Δ`、**闭合残差** `Δ − ceil(t_clear15)`、以及「多等一整秒时头车还差多少到 15 m」。预注册判据：**H1** 闭合率 ≥0.80（整秒量化是否说尽机制）、**H2** `t_clear15` 原版 ≤2.0 ∧ 我们 ≥2.2、**H3** 首样本速度差 ≥1 m/s ⇒ 下一跳是初速/hold，否则入口跟驰。`--pin vid,t` 单点。**行口径**：`is_transfer=1` 的行一律剔除（原版连接器样本的 `position` 是连接器进度、且该车已不在车道车辆表里；混进来会伪造 `gap < 0` 的「紧前车」，见批次 72）。`--self-test` 机械自检：连接器样本不得当前车（4 条断言）。退出码 `0`/`1`/`3`（表头既无 `pos` 也无 `position`） |
| `tools/accept_error.py` | **多配置排序**：按验收带半宽归一化的越界距离总和打分，支持 `--rewards label=value` 并入端到端奖励 |
| `tools/archive/collect_episodes.py` | 汇总多个 run 的 `episodes.csv`，出分布（均值/极值/sd） |
| `tools/dwell_decomp.py` | **停留时间四段分解**（只读，三列对照；ADR-6 第一段 / T-58A）：把每车在网时长按帧分到 `entry`（edge1/5 入口段）/ `travel`（edge2 + edge3 非合流带 + edge4）/ `merge`（edge3 最后 30 m，即 `ZIP_APPROACH_ZONE`）/ `connector`（两侧口径各自判：本实现 `pos<0`+下游 `edge`、原版 `is_transfer=1`+上游 `edge`）四段，**互斥穷尽** ⇒ 四段之和 = 该车在网时长。每列打「秒/车、时间占比、停驶%（帧数）、p10/p50/p90、主/匝道分列、长度、时间占比/里程占比」+ **两份闭合校验**（① 四段和 − dt == 每车 `last−first`；② `ΣW_i == W=L/λ`，`W_i` 按 `T_window/span` 缩放）。`--baseline` 选对照列，`--merge-zone` / `--merge-downstream` 做口径敏感性。⚠ **`W=L/λ` 不是平均停留时间**（λ 只数 edge1 到达、L 含匝道车），见 §8.8。退出码 `0` / `1`（文件、表头、空轨迹）/ `2`（闭合 >5%）。背景与三列实测见 `DEV_LOG.md`〈批次 58〉 |

### 7.3 车道/里程维度

| 工具 | 用途 |
|---|---|
| `tools/speed_profile.py` | 路段内沿里程分带的速度/低速占比剖面（**按 edge 聚合**，会抹平车道差异） |
| `tools/lane_band_profile.py` | **分车道分带**速度/占用剖面（保留车道维度）；连接器样本两侧同口径剔除 |
| `tools/lane_occupancy.py` | **逐车道占用/速度**，A（全含连接器）/B（都剔）/C（+300–3600 s）三种口径并排 |
| `tools/archive/window_occupancy.py` | 任意 x 窗口内的平均车辆数/速度/低速占比（判断连接器是否在排队） |
| `tools/lc_positions.py` | **换道时机分布**：按里程分箱统计某 (edge, from_lane→to_lane) 的换道样本（两侧列名自适应） |
| `tools/lc_matrix.py` | **换道矩阵**：按 `(edge, from→to)` 拆换道次数 + 逐车道样本占比/均速 |

### 7.4 入口/停车

| 工具 | 用途 |
|---|---|
| `tools/archive/entry_report.py` | 入口专项：注入率、入口可投放车道占比、新车 dwell |
| `tools/archive/admit_gap.py` | 同车道相邻投放间隔分布（判断入口真实放行容量，两侧通用，不依赖占用推断） |
| `tools/archive/entry_state.py` / `tools/archive/entry_gate.py` / `tools/archive/entry_gate2.py` | 入口占用与门控列联表；**`entry_gate2.py` 是修正版**（剔除 transfer 样本，前两个的结论已被它推翻） |
| `tools/transfer_semantics.py` | **核实 `is_transfer` 语义**：证明 tr=1 是「已在下游连接器上」而非「入口 transfer 态」 |
| `tools/archive/init_speed_map.py` | 投放时刻「前车距 × 前车速度 → 初速」分箱，用于区分公式差异与状态差异 |
| `tools/inject_rate.py` | 按固定窗口统计各 edge 的注入/驶出率（首现时刻法） |
| `tools/archive/halt_breakdown.py` | **按 (edge, lane) 拆停车样本/停车起点**（两侧同一几何口径） |
| `tools/archive/halt_positions.py` | **停车位置的 10 m 分箱直方图**，区分「车道中间礼让」与「合流点排队」 |
| `tools/stop_dwell.py` | **停车时长分布**（mean/p50/p90）与停车起点车道，把「停几次」与「每次停多久」分开；**停驶起点分区**（T-60A）：按起点的 `(edge, pos, 连接器归属)` 分成 `entry` / `merge_road`（edge3 末 30 m）/ `connector` / `travel`，连接器口径两侧各自判（本实现 `pos<0`、原版 `is_transfer=1`） |
| `tools/archive/zip_sustain_probe.py` | **停驶尾巴的帧序归因**（只读，两侧同一几何口径）：`speed<0.1` 切连续停驶段 → 段长分布 + 段内 `>=10/15/20` 帧的 `real_queue`（同车道前方 15 m 有无慢车）与 `gate`（候选合流放行规则的**离线绑定面**）占比 + 直行车道 3-1 的停车段数与释放帧状态；`path:label` 可多传。口径与 `stop_dwell.py` 一致，`edge/lane` 一律走 `flow_compare.classify()`；退出码 `0` / `1`（空轨迹）/ `2`（读不到文件） |
| `tools/edge_speed_probe.py` | **边内速度水平探针**（只读，两侧同口径并排）：按边统计**自由流速度**（前方 100 m 内无车，含「本车道最前一辆」）、**跟驰速度**、间隙曲线、以及 `(间隙箱 × 前车速度箱)` 格内均速；末行打 `[gate-free]`（3 条边中 ≥2 条 `Δ ≤ −1.0` ⇒ H-F 上限差）与 `[gate-cell]`（可比格 = 两侧 n ≥ 30；≥ 半数 `Δ ≤ −1.0` ⇒ H-C 跟驰态差；全部 `|Δ| < 1.0` ⇒ H-S 结构差）。窗口 600–3600 s，只取路段样本（剔除连接器，两侧同口径）。**判读注意**：本探针的「前车」只取**同边同车道**（与原版 `calculateSafeInitSpeed` 一致），多车道边上「无前车」不等于无横向影响。退出码 `0` / `1`（空轨迹）/ `2`（读不到）/ `3`（表头缺列或位置列不是恰好一个）。背景见 `DEV_LOG.md`〈批次 55〉 |
| `tools/ramp_capacity_probe.py` | **匝道承载（H15-A）成因探针**（只读，两侧同口径并排）：把每个**匝道排队帧**（走廊 ≥2 车 ∧ 队尾 `<0.5 m/s`）的**排队首车**按「被什么挡住」三分类 —— `H-A 下游反压`（首车在走廊末段 30 m 内 ∧ edge2-lane3 尾部 `<6 m/s`）/ `H-B 局部`（首车前方 30 m 无车）/ `其余队内`；末行打 `[gate0]` 占比与判定（`≥60%` 归属，排队帧 `<100` 判样本不足）。另有速度位置剖面（5 段 × 30 m）、edge2-lane3 尾部速度耦合、单车间走廊停留时长（Little 定律核对）。**Q6 入场段段（批次 53）**：按**入场首帧净距**分箱（10–15 / 15–20 / 20–30 / ≥30 m，无前车记 999）比 `v_entry` 与 `v_30`，并按全轨迹首帧判定入场车是否**源头投放**（含投放首速）；末行打 `[gate0-entry]`（可比箱 <2 ⇒ 样本不足；全箱 `|Δv_entry| <1.0 m/s` ⇒ 分布差 H-B；≥半数箱我们低 ≥1.0 且同向 ⇒ 行为差 H-A）。**Q7 2-D 对照（批次 54）**：`(间隙箱 × 前车速度箱)` 分格比入场初速（无前车单独一格），末行打 `[gate1-2d]`（可比格 = 两侧 n ≥15，容差同为 1.0 m/s）—— 初速是**二元函数**，只控间隙等于没控变量（批次 53 就是在这里把「前车速度差」误判成「行为差」）。**走廊坐标两侧同口径**：路段 `u=pos`，连接器 `u=road_len(5)+进度`（原版 `position` 是进度；本实现 `进度=conn_len+pos`）。⚠ **本实现里匝道出口连接器记 `(edge=2, lane=3)`**（汇入 edge2 的 lane3），`from_lane` 才是 1 —— 按 `(2,1)` 过滤会静默丢掉整条 39.5 m 走廊。退出码 `0` / `1`（空轨迹）/ `2`（读不到）/ `3`（表头缺列或无位置列/两位置列）。背景与实测见 `DEV_LOG.md`〈批次 52〉〈批次 53〉 |
| `tools/conn_stop_onset.py` | **停驶起点触发点探针**（只读，两侧各自判相位）：把每个**停驶起点**（`speed<0.1` 的首帧）按 spec 的五类**互斥穷尽**分类（`step` 一步突降 / `gradual` 渐进 / `creep` 爬行 / `entered_stopped` 进区段首帧即停 / `short_window` 窗不足），并给出停驶首帧的 `D`（到合流点的剩余距离，与 `zipper_constraints` 的 `s` 同量）、`own_gap`（同 lane/同连接器前车）、`zip_gap`（跨 lane 虚拟前车，已减 `ZIP_EXTRA_GAP`）及其前车 id/速度。**`conn_len` 从数据自标定**（本实现用「路段→连接器」、原版用「连接器→路段」的位移守恒式，取中位数；样本 <5 回落 XML 属性值并打 `[warn]`）——不要抄 XML 属性（`5→2` 属性 40.27 vs 运行时 39.5257）。**两侧相位口径相反**（本实现 `pos<0`、原版 `is_transfer=1`，见 §8.3），`from_edge/from_lane` 本实现取上一个路段相位样本。段 = `connector`（连接器内，主口径）与 `merge_band`（edge3 末 30 m，**次级输出、不参与判定**）。`--pin vid,t` 打印单点状态与前 3 帧，可直接复现结论。末行打 `⇒ 判据 A/B/C` 或「样本不足」。**帧对齐容差（批次 62 修）**：`frame_at` 用「最近样本 + `dt/2` 容差」而不是精确 `1e-6` 相等 —— 原版 `sim_time` 带 ±1e-4 浮点抖动，精确匹配会漏掉同帧约 **22%** 的车辆、把真实前车判成「不存在」（批次 61 报的「104/493 无前车」即由此而来，修正后是 **0/493**）。退出码 `0` / `1`（空轨迹或读不到）/ `3`（表头缺列或位置列不唯一）。背景与实测见 `DEV_LOG.md`〈批次 61〉〈批次 62〉§62.1 |
| `tools/archive/entry_context.py` | **进场上下文探针**（只读，T-64A）：以「**有前向 peer 的合流连接器穿越**」为单元，回答「为什么进场那一刻对面那辆车快一倍」。每 episode 记 `v_in` / `peer_speed_in` / `peer_d_in` / **`peer_frames_in_conn`**（peer 已在本连接器连续停留的样本数）/ peer 的**同连接器前车** / peer 的**合流前车**（跨 lane，`D` 更小里最近）/ **`peer_ahead`**（peer 前方合流组车数）/ **`group_n`**（进场帧合流组总车数）/ ego **进场前一帧的同车道前车**（`edge3` 同 lane、`pos` 更大）/ `persistence`；另出**到达节拍**（全列合流进场间隔的分位与 ≤1 s / ≤2 s 占比）。判据（spec §2，互斥穷尽）：**L0** `persistence ≈ round((v_in−peer_speed)/0.8)` / **L1** 相位（peer 多停留 ≥2 帧或 `D` 差 ≥3 m）/ **L2** peer 被前车压（缺口 ≥5 m 或前车慢 ≥2 m/s）/ **L3** ego 上游排队（缺口 ≥5 m）/ **L4** 未解释 / 样本不足。`--pin vid,t` 打印该帧合流组与同车道车辆。退出码 `0` / `1` / `3`。背景与实测见 `DEV_LOG.md`〈批次 64〉 |
| `tools/conn_traversal.py` | **连接器穿越级机制分解**（只读，T-62A）：以**一次合流连接器穿越**（同车、同一 `(3,2)`/`(3,3)` 连接器、样本相邻）为分析单元，回答「**位置差**与**次数差**能否被同一条链条解释」。每 episode 记 `v_in` / `peer_occ_in`（进场帧另一条合流连接器是否有车）/ `zip_gap_in`（**前向** peer 的缺口，`D_me − D_peer − 车长 − ZIP_EXTRA_GAP`；对侧车在自己后面时不算约束）/ `halt`（episode 内任何 `speed<0.1`）/ `D_halt`。输出 `P(halt)`、`P(peer_occ_in)`、`P(halt\|peer_occ)`、`P(halt\|peer_empty)`、进场 zip 缺口分位、`D_halt` 分位、帧级占用（0/1/≥2 车、两连接器同帧都被占）。判据（spec §5，互斥穷尽）：**J0**（`D_halt` p50 差 ≤4 m ⇒ 位置由成员集/作用区完全解释）/ `J0-部分` / `J0-不成立` / `J0-未定`；**J1**（条件命中率更缩 ⇒ 规则差）/ **J2**（到达条件更缩 ⇒ 队列没形成）/ **J3**（双因）/ **J4**（链条不足）/ `J-退化`（分母 0）/ `J-不适用`（本列连接器内零停驶）。另有**事后三分**（不改 J1–J4）：`P(zip_gap_in<0 \| peer_occ)` × `P(halt \| peer_occ ∧ 负缺口)`。**ADR-7 追加量（批次 63）**：`persistence`（负缺口从进场帧起**连续为负到离场**的帧数）、`need`（`ceil(v_in / 0.8)`，用地板磨掉进场速度所需帧数）、「磨得下来」= `persistence ≥ need` 及其真停率、**前向 peer 速度 p50**（外生描述量），并按 ADR-7 输出 `K1 / K2* / K-样本不足`（`*` = 预注册统计量 `persistence ≥ 3` 已饱和、零判别力）。条件概率一律以 **episode 数**为分母。`--pin vid,t` 打印该帧两条连接器上的全部车与缺口。退出码 `0` / `1`（空轨迹或读不到）/ `3`（表头缺列或位置列不唯一）。背景与实测见 `DEV_LOG.md`〈批次 62〉 |
| `tools/archive/conn_timeline.py` | **连接器穿越时间轴 + 放行节拍差额的三锚点分解**（只读，T-76A）：每个 episode 记五个时刻 `t_last_edge3 → t_d30 → t_enter → t_release → t_exit`（`t_d30` = 到合流点剩余 ≤ `conn_len+30` 的**相位中立**几何锚点；`t_release` = 停驶后首个 `speed ≥ 0.1` 帧），三种配对锚点各自给出**逐对恒等式**（闭合差应恒 0）：进场锚 `Δ_enter = admit + dwell_pre + dwell_post`、离场锚 `Δ_exit = admit_n + dwell_pre_n + dwell_post_n`、D30 锚 `Δ_exit = reach_lag + wait_zone + tail`。`--metric node` 取节点 2 全部三条进口连接器、`merge` 只取两条合流连接器（**口径陷阱**：批次 75 的「放行间隔 1.00 vs 1.20 s」只在 node 口径复现，merge 口径两侧 1.9–2.0 s、被需求空档主导）。子集：`saturated`（后车在前车离开时已在末 30 m）与 `queue_active`（前车在末 30 m 被扣 ≥3 s）。`--pin vid` 打单点逐帧时间轴，`--out-dir` 才写逐车/逐对/时间轴产物。退出码 `0` / `1`（空轨迹或读不到）/ `3`（表头不合格）。背景与实测见 `DEV_LOG.md`〈批次 76〉（TD-143 收口：残差是**上游等待/管线深度**，不是合流放行槽） |
| `tools/merge_capacity_probe.py` | **合流区通行能力的四问会计 + 逐边密度-速度**（只读，两侧同口径并排）：Q1 `(3,4)` 出口流量 + 连接器占用时长、Q2 edge3 合流区内（`pos>=82 m`）停驶样本/连续停驶段、Q3 edge4 密度/慢车数/速度与回压耦合、Q4 离线重建合流队列后按 `gap_extra` 分档的净要求间距 + **用 `_follow` 逐字复刻跟驰链算出的「5 m 双计」精确生效面**、**Q5 逐边密度-速度**（帧均车数 / 均速 / 停驶占比，连接器样本剔除——`DEV_LOG.md`〈批次 51A〉那张逐边表的生产者）；末行打 `[gate0]` 判据。`path:label` 多传，**第 1 个=本实现、第 2 个=原版**；加载走 `flow_compare.load(extra_cols=...)`，`conn_len`/`road_len` 从数据反推并打印。**输入必须是完整轨迹**（从 t≈0 跑到结束）：三道 `[warn]` 守卫检查反推长度可信度（`conn_len==0` / 同一 `from_edge` 兄弟长度比 >1.05 / 出现物理不可能的 `from_edge=4`），警告不改退出码。**Q1 流量窗口 = 600–3600 s**，与 `r5_accept.inject_edge1` 的 300–3600 s **不同源**。退出码 `0` / `1`（空轨迹）/ `2`（读不到）/ `3`（表头缺 `sim_time`/`vehicle_id`/`x`/`y`/`speed`/`lane`/`edge`，或无位置列/两位置列并存）。背景与实测见 `DEV_LOG.md`〈批次 51A〉（含 §Falsify 的坏输入脚本） |

### 7.5 专项探针与端到端

| 工具 | 用途 |
|---|---|
| `tools/vsl_probe.py` | VSL 语义对照探针：同一组步骤打两个仿真器，比较限速真实效果（`wiki/vsl.md` 的表就是它出的） |
| `tools/orig_capture.py` | 原版抓包（原始 response 落盘，供离线解析） |
| `tools/run_e2e_train.ps1` | **端到端验证**：起 serve(7021) → 跑指定回合 → 收尾停服并落日志。M1 起参数化：`-Root`/`-Out`/`-Mode`（`train` 或 `baseline`）/`-MaxEpisode`/`-Port`，全部带默认值且默认行为与第 6 轮等价；末尾 `exit $code` 使退出码可作确定性门 |
| `tools/e2e_restart_smoke.py` | **训练程序两回合重启回归冒烟**（release 检查清单用，约 10–30 s）：起 `liikesim-rs serve`（默认端口 7103、剔除继承 `LS_*`）→ 跑 `main.py --mode baseline --max_episode 2 --max_sim_time 300 --preheat 60 --ctr_period 30` → 断言 `status=complete`、`episodes.csv` 两行除 `episode`/`wall_seconds` 外逐位相同、`windows.jsonl` 两回合除身份/计时字段外逐位相同、`simulation_steps.csv` 非空、收尾后子进程退出且端口释放。退出码 `0` 全过 / `1` 断言失败（含 main.py 非零）/ `2` 环境或用法错误（缺文件、端口占用、超时）；默认产物落系统临时目录，`--out` 可保留 |
| `tools/archive/verify.ps1` | **快速健康检查 / 现场验收演示**：查端口空闲（默认 7104）→ 无窗起 serve（剔 `LS_*`）→ 跑 `main.py --mode baseline --max_episode 1`（默认仿真 60 s / 预热 30 s）→ 断言 `status=complete`、`episodes=1/1` → 停服并复核端口释放。退出码 `0` / `1`（训练或断言失败）/ `2`（环境或端口占用）；日志落 `-Out` 目录（默认系统临时目录） |
| `tools/archive/e2e_decomp.py` | **端到端奖励的分量/位置分解**（只读，T-78A）：读训练程序的 `windows.jsonl`（`--col LABEL=path` 可多份），输出 ① 总账（窗口均值：`mean_reward`/合流速度/合流车数/停车事件/拥堵惩罚/速度奖励，并注明验收口径是 `episodes.csv` 的车样本加权值）；② 分桶时序（速度/车数/停车事件，看差异是「全程水平」还是「某段塌」）；③ **停车事件位置**按 `(edge_id, lane_id, is_transfer)` 聚合（两侧连接器相位约定相反，只比「在不在连接器内」与「哪个车道」）；④ 合流区「同密度下谁更慢」。背景：e2e 带 [−2.5,−1.5] 是原版**好分支**（原版 5 次中 2 次在内），分布 −3.21±1.22；当前默认实测 **−6.0457**（2026-12-16，HEAD `5217a22`；权威见 `PROJECT_REFERENCE.md` §2.2）仍在原版全区间 [−4.608,−1.427] 之外（差 1.44）⇒ 真实缺口（ADR-11 维持 6/8）。退出码 `0` / `1`（空输入或读不到）/ `3`（schema 缺键）。判读见 `DEV_LOG.md`〈批次 78〉 |
| `tools/runs_guard.py` | **`runs/` 体积盘点与保留策略**（默认**只读**）：按目录量体积降序打印，标出**保护区**（被文档正文引用的 `runs/...` 路径，删掉会让文档引用悬空）与删除候选；仅 `--prune` 推进到删除，且**一律经 `safe-rm`**（默认移入回收站），`--prune` 不带 `--yes` 时只打印命令不删任何文件。保护区由扫文档原文得出，不在代码里另存清单 |
| `bin/traj_diag.rs` | 本实现的轨迹导出（`traj_diag <net> <end> <out.csv>`），stderr 打需求层与换道诊断计数器 |
| `bin/parse_diag.rs` | 路网解析诊断（road/connector/carInput 摘要） |
| `bin/sim_diag.rs` | 车辆数增长曲线 |

**端到端与耗时注意**：训练程序必须显式 `--max_episode 1`；端口参数是 `main.py --socket_port`。服务端默认端口 7000，端到端验证脚本用 7021（`tools/run_e2e_train.ps1` 默认）。耗时基准：`traj_diag` 3700 s ≈ 2–5 s / CSV 84 MB；端到端一回合实测 64–85 s（中位 ~64 s；负载漂移可达 ~148 s）。

### 7.6 协议平价工具（七条，串成一条证据链）

| 工具 | 用途 |
|---|---|
| `tools/proto_smoke.py` | **协议冒烟（真 socket，自起自停）**：**211 项断言，覆盖 57 条命令**（M1 车辆节 35 项 + M2 signal 节 31 项 + signal 隔离性守卫 1 项 + M3 road 节 45 项 + **M4 detector 节 21 项**（T-417 的 17 项 + 票 25 活性端到端 4 项） + **M5 obstacle 节 14 项** + **M6 people 节 22 项 + nmv 节 18 项** + **T-801-06 result 节 24 项**；各节项数由运行期 `len(checks)` 计算并打印「分节之和 == 总」，故这里只是当前实测值、不是第二个真相源 —— TD-76 的修法）；成功串**逐字相等**、JSON 断键集合、文本断 `^\[.*\]$` 且不含 `"`。子进程**剔除继承的 `LS_*`**（验默认构建）；`--expect-asserts N`（CI 传 `gate.PROTO_SMOKE_ASSERTS`）强制断言总数相等，分节之和不一致也判 exit 1（防整节漏跑/断言被删仍绿）；退出码 `0` 全绿 / `1` 有失败 / `2` 环境错误。**两个服务实例**（T-417）：既有三节 + detector 空表侧在 `--port`（默认 7033，`--net` 默认训练程序路网），detector 带采集点侧在第二实例 `--port-dcp`（默认 7036，`--net-dcp` 默认 `tools/golden/m4_datacapture/m4_with_dcp.xml`）—— 中间**串行**执行「停第一实例 → 复核端口释放 → 换网重起 → 重连」，两端口各复核一次；`--net-dcp` 缺文件即 exit 2（不静默跳过该节）。**result 节**（T-801-06）：`showSimulationResult` 的响应串逐字 + 连接存活 + 结果目录的**文件副作用**（调用前后集合差分恰 2 个新文件、两个表头逐字、队列行数 `1 + 步数 × 路网信控车道数`（车道数由路网 XML 现数）、CRLF、按 `vehicleId` 字典序分组、重复调用换名不覆盖、空场景只产队列表头）—— 该节会真写结果目录，收尾按名精确删除自产文件（目录里可能还有用户自己的产物）。落盘根契约见下表之后那段（TD-96：可注入，多个冒烟进程可并发） |
| `tools/orig_cmd_probe.py` | **原版黄金响应采集**：起 `simapp-socket.jar`（端口 7000）→ warm-up `start` 重试 → 逐 phase 发同一批命令并把 `raw + 解析值 + 哨兵状态` 落 `tools/golden/m1_cmds/`（**受版本控制**，见 §7.6 下方）。每步用 `getEdgeIdList` 做哨兵；环境不可用时退出码 `3` + 落 `UNAVAILABLE.log`/`ASSUMPTIONS_PENDING.md`（**不静默跳过**） |
| `tools/m1_parity_diff.py` | **逐字段 diff**：原版黄金响应 vs 本实现响应，7 桶分类（`一致` / `容差内` / `不一致` / `预期不一致` / `参考（动态量）` / `原版未确认` / `本实现未实现`），浮点容差 1e-3；退出码 `0` 无不一致 / `1` 有 / `3` 环境不可用。**可用「原版 vs 原版」自比做可重复性对照**（M1 实测 177 项：一致 165 / 容差内 3 / 不一致 0），再用「原版 vs 本实现」判平价 |
| `tools/m2_parity_diff.py` | **逐命令族的黄金响应对拍**（M2 信号族 7 条，T-212 起步；**M4 检测器族 4 条由 T-416 复用同一份**，默认端口 7034，M4 用 7036/7037）：读**版本控制内**的黄金语料（M2 = `tools/golden/m2_signals.json` 37 个 case；M4 = `tools/golden/m4_datacapture/m4_dcp.json` 与 `tools/golden/m4_datacapture/m4_empty.json`），按每 case 的 `setup` + 复位序列重放后逐项比对。**语料驱动**：`meta.title` / `commands` / `required_covers` / `min_negatives` / `require_success_per_command` / `port` / `net` / `log` 全部由语料自述，**缺键时退回 M2 基线常量**（⇒ M2 语料行为与 T-212 基线一致）。**`--net` 覆盖**除起服务换网外，还同步改写复位/setup 里 `start` 命令的 `roadNetworkXmlFilePath`（CI 干净克隆用入库 golden 派生的 highM 路网跑语料）。比对口径由语料的 `mode` 决定：`exact`（写入成功串 + 全部错误串）/ `json_semantic`（键集 + 值，**键序无关**，`1`→`1.0` 判不一致）/ `set_text`（Java List 形态 + **按集合**比）。6 桶分类（`一致` / `容差内` / `不一致` / `预期不一致` / `本实现未实现` / `未覆盖`）；**只有 `不一致` 与 `本实现未实现` 会判失败**。退出码 `0` 全绿（结尾 `ALL GREEN`）/ `1` 有 `不一致` / `2` 环境失败。`--self-test` 可只跑工具内自检；白名单 `EXPECTED_DIFFS` **只含 D2/D3/M4A 三键**（D3 只放行「`请求失败：` 前缀」这一条自定契约；D2 在默认路网不可触发 ⇒ 标 `untriggerable` 归「未覆盖」；M4A = 跨 `start` 累积残留 + `HashMap` 桶序，spec §10.1 列为 Out of Scope）。M2 实测：**一致 32 / 不一致 0 / 预期不一致 4 / 未覆盖 1**；M4 实测：**带采集点 一致 31 / 不一致 0 / 预期不一致 1；空采集点表 一致 4 / 不一致 0**；M5 实测：**一致 15 / 不一致 0 / 预期不一致 5**。**第 4 种口径 `shape`（T-501c 新增，M5 障碍物族专用）**：`obstaclePoints` 的具体坐标由随机源决定（原版 `Math.random()` vs 本仓确定性 LCG）⇒ 两侧形状**必然不同**，逐位比会把 LCG 种子写死进语料、失去与原版对照的意义。⇒ 该字段**只断三条源码级不变量**：① 顶点数 ∈ `[6,13]`（源码 `(int)(rand*8)+6`）、② 相邻顶点极角差 == `2π/n`（容差 `1e-4 rad`；**不是** `1e-6`，因为 4 位小数坐标量化在 `r≈3.5 m` 处本身就有 `~1.4e-5 rad` 的角度误差，实测原版最大偏差 `1.19e-5 rad`）、③ 每顶点到 `shape.center` 的距离 ∈ `[0.7·size, 1.3·size]`（`size`/`center` 由语料 `shape` 自述，缺任一项则跳过该条判据而非猜测）。**同 case 的其它属性不放松**（`obstacleType` / `obstacleCenterPoint` 仍逐值比）。实现见 `compare_shape` / `check_points_shape`；判据力由 `--self-test` 的 10 条 `shape/*` 断言钉住（顶点数 5 / 14、角度不等分、半径 0.5·size、3 元组、非数字分量、非点属性改一字 —— 任一条不红即说明该模式无判据力） |
| `tools/m3_probe.py` | **M3 原版在线探针**：起 `simapp-socket.jar`（7000）→ warm-up `start` 重试 → 发 10 条路段/车道命令 + 9 条负例，并把 6 个开放项（O1–O6）实测结论一并落盘到 `tools/golden/m3_roads.json`。内置三条常设常量门禁：形态自检（AC2/AC3/AC4）、`check_write_readbacks`（写→回读必须一致，写入回读时序错位会报）、`parse_geom_length` 几何长交叉验证。环境不可用（`--attach` 端口不通）⇒ 退出码 `3` + `unavailable` 文档，**不伪造数据** |
| `tools/m3_parity_diff.py` | **M3 路段/车道族 10 条命令的黄金响应对拍**（默认端口 7024）：读入库的 `tools/golden/m3_roads.json`，按 `kind` 策略表决定比较口径（`text` 逐字 / `json_semantic` 键集+值 / `num` 容差 / `shape` 形态 / `list_set` 集合），浮点容差 `1e-4`。计数分 `一致` / `容差内` / `不一致` / `预期不一致` / `参考`（车流函数类动态量，按属性名分组核对过**无静态量混入**）/ 合计。**只有 `不一致` 会判失败**。白名单 `EXPECTED_DIFFS` **只含 D3 一键**，脚本内有断言自守该集合恰等于 `{"D3"}`。另有 `--self-test`（工具内自检）与 AC4/AC5 内建段（`laneLength` 逐 11 车道 `delta < 1e-4`、3 条写入的写后回读）。M3 实测：**一致 153 / 不一致 0 / 预期不一致 3 / 参考 76 / 合计 232** |
| `tools/m4_probe.py` | **M4 检测器族 4 条命令的原版在线探针**（M4 新增，2026-12-02）：起 `simapp-socket.jar`（7000）→ `start` 重试（**实测每进程头几次可能连续失败**，最多 4 次）→ 四个阶段：① 默认路网基线（无采集点）② 构造 `dataCapturePoints` 路网（**须 base64 重新包装**，明文原版报 `加载路网失败`）**含 interval 扫描 + 属性子集键序 + F4/F5/F6 边界**③ 稀疏 dcNo（`30/5/7`，区分「桶序 vs 排序 vs 插入序」）④ `dcNo {17,5}` **两种插入序交叉**（证明非插入序、非排序）。原始响应逐条落 `.scratch/<批次>/evidence/orig_m4_probe.{json,md}`。⚠ 缺必填键（如 `interval`）会**直接关 socket 连接**，故未把它当负例 |

落盘根契约：默认写 `C:\simfiles\`，可用 `--result-dir` 覆盖；该目录不可创建/不可写即 **exit 2**；

> **黄金语料两代同域、分文件落点**：两代都在 `tools/golden/`（**入库、可 diff、CI 可复现**）——
> M1 在 `tools/golden/m1_cmds/` 子目录（**24 份 json** = 23 条命令文档 + `_meta.json`；
> `jar.log`/`probe.log` 由采集过程同目录产出，不入库），M2 是单文件 `tools/golden/m2_signals.json`。
> **M4 是子目录 `tools/golden/m4_datacapture/`**（T-416）：`orig_responses.json`（原版实测的逐字节副本，
> = 证据文件 `orig_m4_probe.json` 的 SHA256 相等副本；**工具不读它**）+ 两份对拍语料
> `m4_dcp.json` / `m4_empty.json`（由 `tools/golden/m4_datacapture/derive_corpus.py --check|--write`
> **机械搬运**派生，脚本里不含任何响应字面量）+ 两份 base64 路网 `m4_with_dcp.xml` / `m4_with_dcp_sparse.xml`
> （原版 `start` 只吃 base64，E11；空采集点表那份语料沿用训练程序的 `ramp_merge_2_zadao_highM.xml`）。
> **M5 / M6 沿用同一落点规则，M2 比对器共处理 5 份语料**：
>
> | # | 语料（入库路径） | 来源 | case 数 | 派生脚本 |
> |---|---|---|---|---|
> | 1 | `tools/golden/m2_signals.json`（默认，M2 信号族 7 条） | T-212 | 37 | 无（手写后冻结） |
> | 2 | `tools/golden/m4_datacapture/m4_dcp.json`（带采集点） | T-416 | 32 | `tools/golden/m4_datacapture/derive_corpus.py` |
> | 3 | `tools/golden/m4_datacapture/m4_empty.json`（空采集点表） | T-416 | 4 | 同上 |
> | 4 | `tools/golden/m5_obstacles/m5_obstacles.json` | T-501c | 20 | `tools/golden/m5_obstacles/derive_corpus.py` |
> | 5 | `tools/golden/m6_people_nmv/m6_people_nmv.json`（M6 行人 5 + NMV 5） | T-601d1 | **36** | `tools/golden/m6_people_nmv/derive_corpus.py` |
>
> 「派生」= 语料由 `derive_corpus.py --write` 从**已入库的原版实测 raw**（`orig_responses.json`）**机械搬运**，
> 脚本里零响应字面量；`--check` 逐字节自校验（读入即归一化换行，TD-74 修复后恒 exit 0）。
> M6 语料 36 case 的分布：行人 **26** / NMV **10**（`addPeopleXY` 9 / `getSinglePeopleInfo` 7 / `getPeopleIdList` 6 /
> `moveSinglePeople` 2 / `removePeople` 2；NMV 侧 `getSingleNonMotorInfo` 5 / `addNonMotorXY` 2 / 其余 3 条各 1）。
> NMV 的 5 条终态串属 D3（原版关连接、无串可抄）⇒ **不**把 console 串当 `expected`（`CONSENSUS.md` §1.4 的诚实性边界）。
>
> 把语料从 `runs/` 搬进 `tools/golden/` 的理由与 M2 同源（`/runs` 在 `.gitignore` 里 ⇒ 环境重建后不可复跑）。
>
> **历史教训（勿重犯）**：M2 的共识 §6 G5 原先设想把语料放 `runs/` 下
> （具体是运行时目录 `runs/` 下的 `signals.json`），但那在 `.gitignore` 的 `/runs` 域内，
> 会被清理且 CI 不可复现 ⇒ M2 当时改落 `tools/golden/`（偏离理由记在 `DEV_LOG.md`〈M2 批次总结〉）。
> M1 侧的同族问题即技术债 `TD-39`，**已由 T-723 处置**：24 份原版黄金响应迁入
> `tools/golden/m1_cmds/`（逐份 SHA256 相同），`orig_cmd_probe.DEFAULT_OUT` 改为单一默认路径源。
> 旧的运行时目录 runs/orig_cmds/ **已不再被任何默认路径读取**，并已于 2026-12-01 经用户确认移入回收站
> （删除前逐份核对：其 24 份 json 与 `tools/golden/m1_cmds/` 的对应文件 SHA256 全部相同，无唯一内容丢失）。

> **本地与 Windows CI 共用 `python tools/gate.py --full --only corpora`**。上表五份加 M1、M3 共七份。
> M1 从入库黄金目录与新起的服务逐字段比对 177 项，包含两项原版未确认。多车移动先按单车 A6 的 0.02 m 核对落位，
> 再从落位后起算 5 步，位置变化上限 1e-6 m。M3 按命令策略核对 232 项，保留逐车道长度、写后回读与 D3 预期差异。
> 两者都检查总项数，参考项不判相等。CI 的 `--corpora-net` 只覆盖无检测器路网，带检测器语料使用自带路网。
> 指定 `--log-dir` 可保留对拍报告。门禁采集目录与手工快照隔离。

> **黄金响应基线在主仓库可消费**：`tools/golden/m1_cmds/`（**受版本控制**，24 份 json：
> 23 条命令文档 + `_meta.json`，由 `tools/orig_cmd_probe.py` 生成，需要原版 jar 在 7000 端口），
> 本实现侧的采集落 `runs/ours_cmds/`（同构快照，gitignored：23 份 + `_meta.json` + `serve.log`）。
> 因此主仓库里可直接跑离线 diff（读两份目录，不启动任何服务）：
>
> ```powershell
> python tools/m1_parity_diff.py --ours-dir runs/ours_cmds
> ```
>
> `--orig` 的默认值**不是**本文件里的字面量，而是 `from orig_cmd_probe import DEFAULT_OUT`
> （指向 `tools/golden/m1_cmds/`）——**单一默认路径源**，改语料落点只需改一处。
> 显式 `--orig <目录>` 会覆盖它（如 `--orig tools/golden/m1_cmds`，与默认等价）。
>
> 注意 `runs/ours_cmds/` 是**某次采集的快照**：源码改动后若未重新采集，diff 仍会报改动前的不一致项。
> **要看最新代码的平价，去掉 `--ours-dir` 让它自己起服务采集**（`python tools/m1_parity_diff.py`）。
>
> 现有快照的实测（2026-12-01，主仓库与 worktree 双跑同值）：**退出码 0 / 不一致 0**，
> 177 检查项 = 一致 **161** / 容差内 **2** / 预期不一致 **3** / 参考 **9** / 原版未确认 **2** / 本实现未实现 **0**。
> 「预期不一致」白名单在 `m1_parity_diff.py` 的 `EXPECTED_DIFF_OVERRIDES`（目前两项：`first_step_speed` /
> `first_step_pos_delta`，均 TD-16 同源），
> 新增条目必须同时在 `PROJECT_REFERENCE.md` §4 或 `TECH_DEBT.md` 登记，不得用它给未定论差异放行。

> **重新采集原版黄金响应**（`orig_cmd_probe.py`）要遵守**起停规程**
> （第一次 `start` 必失败、换道 NPE 会重置整场景、两个调用会断连接）——规程见 `AGENTS.md` §6，
> M1、M2、M3 比对器直接读入库黄金语料，均不启动 jar。

### 7.7 一键门禁（`AGENTS.md` §4 的 8 条出口门）

| 工具 | 用途 |
|---|---|
| `tools/model_validation.py` | **跨路网/跨场景模型验证（T-1007 / TD-286）**：对 `highM`、`m4_with_dcp`/稀疏采集点、合成直路、`LS_DEMAND_SEED=7` 与匝道合流路网（`ramp_merging`）场景各跑两次 `traj_diag`，报告 SHA256 可复现性、拓扑/需求元数据、采集点不变性、需求种子敏感性与独立几何/运动学边界；只报告已建立的适用范围（仅 highM 有 7 项验收带），不写 `runs/`。`--end-time` / `--write-report` / `--json-out`；报告见 `benchmarks/model_validation/REPORT.md` |
| `tools/multi_io_validation.py` | **多入口多出口高速合成路网验证（0.7.0 第一类）**：核对 `networks/multi_entry_exit_highway.xml` 的静态拓扑/静态路径份额、Rust `traj_diag` 两次逐字节可复现、协议采样逐车进入/离开/期末在网守恒、双入口（road1/road5）双出口（road4/road6）四条 OD 与 VSL 控制区 40 km/h 响应；`--with-java` 启动原版 jar（隐藏桌面）做同网同流程的跨引擎结构/方向比较，仅描述差异不声称数值等价；`--write-network` 重生成 canonical base64 路网，`--write-report` 生成 `benchmarks/model_validation/MULTI_IO_REPORT.md`，不写 `runs/`（Java 采样逐 tick 约 2–3 分钟/次）。静态解析/协议采样/汇总函数带可选参数，供连续合流与分流、瓶颈车道缩减、信号交叉口工具复用（含 `lane_events` 的 `setLaneOpen` 序列与 `window_bands` 分窗车道采样；信号工具另用 `node_overrides`/`signal_defs` 构建信号节点与相位、静态检查 `signal_nodes`/`signal_phases`、`signal_events` 协议写命令与 `signal_observations` 相位读取、分窗连接器穿越 `edge_transitions` 与静止样本 `edge_stopped_samples`、`run_label`） |
| `tools/consecutive_merge_diverge_validation.py` | **连续合流与分流高速合成路网验证（0.7.0 第二类）**：核对 `networks/consecutive_merge_diverge_highway.xml` 的静态拓扑/三入口三出口九条静态路径份额、Rust `traj_diag` 两次逐字节可复现、协议采样守恒与 3 入口/3 出口/9 条 OD、VSL 控制区（road2/road3 全段 + road1/road7/road8 末 100 m）40 km/h 响应与两个控制路段均有采样；`--with-java` 启动原版 jar（隐藏桌面）做同网同流程跨引擎结构/方向比较（仅描述差异不声称数值等价）；`--write-network` 重生成 canonical base64 路网，`--write-report` 生成 `benchmarks/model_validation/CONSECUTIVE_MERGE_DIVERGE_REPORT.md`，不写 `runs/`（Java 两臂顺序运行：基线约 6 分钟、控制臂约 11 分钟；单次时长默认 420 s） |
| `tools/bottleneck_lane_validation.py` | **瓶颈车道缩减与临时封闭合成路网验证（0.7.0 第三类）**：核对 `networks/bottleneck_lane_highway.xml` 的静态拓扑/3→2 车道缩减与渐变连接器份额（road1 lane3 经 `(1,3)->(2,2)` 并入瓶颈）、Rust `traj_diag` 两次逐字节可复现、协议采样守恒与单入口 road1/单出口 road3/单 OD、road1 三车道采样与 road2 仅两车道采样、渐变转移 `1:3->2:2` 命中且无 `1:3->2:1`、`setLaneOpen` 在 t=60 s 关闭瓶颈 road2 lane1、t=150 s 重开的封闭窗份额下降与重开窗恢复（分窗按 `(起,止]`）；`--with-java` 启动原版 jar（隐藏桌面、端口固定 7000，两臂顺序）做同网同流程跨引擎结构/方向比较；`--write-network` 重生成 canonical base64 路网，`--write-report` 生成 `benchmarks/model_validation/BOTTLENECK_LANE_REPORT.md`，不写 `runs/`。路网无加速车道、无 VSL 控制区，不调用 `setRsuSpeedLimit`（单次 300 s，Java 单臂约 1 分钟） |
| `tools/signal_intersection_validation.py` | **单个信号交叉口合成路网验证（0.7.0 第四类）**：核对 `networks/signalized_intersection.xml` 的静态拓扑/双入口双出口双静态路径份额、信号节点 `tl="1"` 与相位配置（相位 1 `GR`、相位 2 `RG`，各 20 s、offset 0）、Rust `traj_diag` 两次逐字节可复现、协议采样守恒与 2 入口/2 出口/2 OD、整秒读取 `currentPhaseId` 验证 `1→2→1→2→1` 相位轮转、相位 1 窗东西连接器穿越且南北 0 穿越与相位 2 窗反向的红停绿行（含红灯进口静止样本）、`setPhaseState(1, 1, "RR")`（t=60 s）与恢复 `GR`（t=150 s）的控制窗穿越归零/均速下降/静止样本出现与恢复窗穿越和出口采样恢复（分窗按 `(起,止]`）；`--with-java` 启动原版 jar（隐藏桌面、端口固定 7000，两臂顺序）做同网同流程跨引擎结构/方向比较（仅描述差异不声称数值等价）；`--write-network` 重生成 canonical base64 路网，`--write-report` 生成 `benchmarks/model_validation/SIGNAL_INTERSECTION_REPORT.md`，不写 `runs/`。路网无加速车道、无 VSL 控制区，不调用 `setRsuSpeedLimit`（单次 300 s，Java 两臂约 1 分钟） |
| `tools/signal_corridor_validation.py` | **多交叉口协调控制（0.7.0 第五类）**。验证 `networks/signal_corridor.xml` 的同步基线、下游 `setCurrentPhaseId` 错相与恢复、下游 XML 偏移 10 s 对照。每组 360 s，逐秒核对前 240 s 两节点相位，用 `multi_io_validation.py` 的可选 `record_crossings` 按车核对路段序列和耗时。默认仅 Rust，`--with-java` 在端口 7000 顺序运行原版三组。`--json` 保存含逐车记录的结果，`--write-report` 生成[报告](../benchmarks/model_validation/SIGNAL_CORRIDOR_REPORT.md)。`--write-network` 单独导出 base64 路网后退出 |
| `tools/multi_io_validation_v6.py` | **多入口高速 v6（TD-346）**：复用冻结网络/静态检查，按 `pre=[300,599]` 与 `zone=[900,1200]` 采样 VSL 区内逐 edge/lane/origin/OD 分组统计、参考 40 km/h 超限比、`queue_max`、车辆账本 zone/停止摘要；`evaluate_matrix` 对 `r1..r5` 输出组级中位差、精确 5 vs 5 置换、构成标准化与方向/超限响应判定 |
| `tools/signal_corridor_validation_v7.py` | **双路口走廊 v7（TD-347）**：复用冻结网络/静态检查，相位观测覆盖 10–3600 ticks；按周期输出绿灯区间、穿越归属（绿灯内或结束后 50 ticks）、可放行/晚到/未放行分类、`red_crossings_outside_lag`、`edge_visits`；`evaluate_matrix` 判定 Cycle 5–7 恢复服务/相位、offset10 与 Java 重复恢复需求 |
| `tools/test_name_diff.py` | **测试名差异门禁（T-1109，挂 `gate.py --fast` 的 `test_names` 段）**：扫描 `src/**/*.rs` 与 `gui/src/**/*.rs` 的 `#[test] fn` 测试名，对比 `tools/test_name_baseline.json`；缺失分「跨平台」与「Windows 特有（属性块含 `#[cfg(windows)]`）」独立报告；改名/合并/删除须在 `tools/test_name_exceptions.json` 显式申报（`renames` 旧键->新键且新键须在当前源码、`merged` 旧键->理由）。退出码 0 无未申报缺失 / 1 有缺失或改名目标不存在 / 2 无法判定（基线或例外损坏、当前零测试）；`--write-baseline` 仅在显式重锚基线时用 |
| `tools/local_verify.py` | **本地双 Cargo 验证入口（T-1109）**：一次调用根 crate release 测试 + GUI crate release 测试（`--gui-debug` 追加 GUI debug 测试；`--no-root`/`--no-gui` 单独跑一侧；`--list` 只打印命令）；顺序执行、逐条打印 `[run]`/`[exit]`，全部 exit 0 返回 0，任一失败返回 1，参数矛盾返回 2 |
| `tools/gate.py` | **一键门禁**：把 `AGENTS.md` §4 的 8 条出口门收成两条命令，硬常量写死在脚本顶部（不读文档）。`--fast`（提交前）= `build` + `warnings`（`^warning: = 0`）+ `tests`（`cargo test --release --locked` 全部 target 全绿且 passed > 0；无 passed 数地板，测试删改由 `test_names` 守卫）+ `test_names`（`tools/test_name_diff.py` 相对基线无未申报缺失，跨平台/Windows 分列）+ `doc_sync --check`（`--skip-runs-refs` 供干净克隆）。`--full` = `--fast` + `python` + G1 指纹 + `proto_smoke` + 7 份语料 + `bands`（原版进带 + `BANDS_FINGERPRINT`）+ `self_test` + `switches` + `deps` + `churn`（`git show -w --numstat` 扣机械行后判人写 ≤1000；搬移例外人工贴 `--color-moved` 证据）+ `api_surface`。三值退出码：0 全 PASS / 1 有 FAIL / 2 无法判定（含 `部分` 段，不折 0）。`--self-test` 用 `SELF_CASES` 锁判据两侧；`--only` 逗号分隔；`--jobs` 默认 4，build/tests 串行早停；`tests` 非 PASS 的原始输出落盘 `.scratch/gate/cargo_test.log`；G1 产物写系统临时目录并删净。详见 `tools/gate.py` 顶部说明。 |

### 7.8 搬移与公共 API 面守卫

| 工具 | 用途 |
|---|---|
| `tools/verify_move.py` | **可复用搬移验证器（/retro #3，2026-12-18）**：`--base <rev> --fn <name> --to <file> [--rev HEAD] [--from <file>]` 把「纯搬移」的逐字节证据从手搓脚本收成一条命令——在 base 的 `src/**/*.rs` 里找同名 fn、在目标文件找同名 fn，两侧**归一化可见性（`pub`/`pub(crate)`/`pub(super)`）与缩进**后逐行比对；不一致打印 unified diff。三值退出码：`0` 相同 / `1` 有差异 / `2` 无法判定（rev 取不到、旧侧或目标侧找不到/歧义，**找不到旧函数绝不返回 0**）。括号码在剥掉注释/字符串/raw 字符串/字符字面量之后再数。`python tools/verify_move.py --self-test` 是纯函数自检 |
| `scripts/api_surface_check.py` | **公共 API 面收窄守卫（/retro #3，2026-12-18；挂 `gate.py --full` 的 `api_surface` 段）**：比较 `HEAD^..HEAD` 的 `src/` 显式 `pub` 项（fn/struct/enum/union/trait/type/const/static/mod + 公开字段），**保留可见性**做规范化签名集合差；被删除/收窄/改签名的项必须在提交说明里用 `API-SURFACE: <name>[, …]` 行声明（或在本次提交新增的 `.api-surface-allow` 行），否则 exit 1；提交说明声称「纯搬移/纯移动/pure move」却删了 public 项 ⇒ exit 1（与票面声明对账）；`2` = 无法判定。事故背景：批次 126 T-126B 把 `hop_admissible` 从 `pub fn` 改成 `pub(super) fn` 却被票面称「纯搬移」。能力边界：不覆盖 `pub use` 重导出 / trait 隐式公开方法 / 宏生成项 |
