# CODE_WIKI —— liikesim-rs 技术权威源

> 本文件是**技术细节的唯一权威源**，兼代码导览（文件结构 + 模块职责 = CODE_MAP 职能，不另建 CODE_MAP）。
> 与 `PROJECT_REFERENCE.md`（项目介绍/验收/标定决策/已知差异）**零重叠**：
> 想知道「为什么这么定」看 PROJECT_REFERENCE，想知道「代码里怎么实现、约束是什么」看本文件。
>
> 机械标记（行数/测试数/开关数）由 `scripts/doc_sync.py` 维护，
> 手改会被 `--check` 判漂移。叙述部分无自动校验，改动时请同步更新对应引用。

## 目录

1. [文件结构与模块职责](#1-文件结构与模块职责)（文件树全文见 `wiki/file-tree.md`，模块职责明细见 `wiki/modules.md`）
2. 已实现的 socket 接口 —— 明细见 `wiki/socket-api.md`（本节只留索引）
3. [关键实现约束（踩过的坑）](#3-关键实现约束踩过的坑) —— 全文见 `wiki/constraints.md`
4. [逆向结论 ↔ 实现对应表](#4-逆向结论--实现对应表) —— 明细见 `wiki/reverse-map.md`
5. [VSL（可变限速）语义与实现](#5-vsl可变限速语义与实现) —— 全文见 `wiki/vsl.md`
6. [环境变量开关全表](#6-环境变量开关全表) —— 全文见 `wiki/switches.md`（本节只留开关名索引与标记）
7. [诊断工具全表](#7-诊断工具全表) —— [工具分册](wiki/tools.md)
8. [数据格式与口径契约](#8-数据格式与口径契约) —— 全文见 `wiki/data-formats.md`
9. [测试基线与验证命令](#9-测试基线与验证命令)（M1 测试手册见 `wiki/test-organization.md`）
10. [调试](#10-调试) —— 字段清单见 `wiki/debugging.md`

---

## 1. 文件结构与模块职责

> **2026-12-24 分卷（批次 203 T-962）**：文件树（逐文件职责说明）全文已移至 `wiki/file-tree.md`，
> 正文逐字保留、未改写（文中「§N」仍指本文件的节号）。本节只留指针：查某个源文件做什么，直接看那边。

### 机械标记：源码规模

<!-- doc_sync:begin src_size -->
| 文件 | 行数 |
|---|---|
| `src/attr_query.rs` | 119 |
| `src/bin/parse_diag.rs` | 233 |
| `src/bin/sim_diag.rs` | 208 |
| `src/bin/traj_diag.rs` | 213 |
| `src/command_table.rs` | 100 |
| `src/connector_geom.rs` | 270 |
| `src/detector.rs` | 477 |
| `src/detector_api.rs` | 1384 |
| `src/geom.rs` | 1469 |
| `src/halt.rs` | 124 |
| `src/java_number.rs` | 727 |
| `src/lane_api.rs` | 1530 |
| `src/lane_state.rs` | 352 |
| `src/legacy_api.rs` | 811 |
| `src/lib.rs` | 305 |
| `src/main.rs` | 432 |
| `src/network.rs` | 2427 |
| `src/network_doc.rs` | 1126 |
| `src/network_edit/table_family.rs` | 2116 |
| `src/network_edit.rs` | 10850 |
| `src/nmv_api.rs` | 1031 |
| `src/nmv_path.rs` | 1151 |
| `src/nmv_runtime.rs` | 728 |
| `src/obstacle.rs` | 463 |
| `src/obstacle_api.rs` | 1203 |
| `src/people.rs` | 405 |
| `src/people_api.rs` | 1611 |
| `src/prof.rs` | 160 |
| `src/proto_util.rs` | 889 |
| `src/protocol.rs` | 1069 |
| `src/queue_stat.rs` | 429 |
| `src/result.rs` | 650 |
| `src/result_api.rs` | 1301 |
| `src/result_stats.rs` | 1624 |
| `src/road_api.rs` | 1963 |
| `src/server.rs` | 2251 |
| `src/server_state.rs` | 190 |
| `src/signal.rs` | 2517 |
| `src/signal_api.rs` | 1780 |
| `src/sim/chain.rs` | 371 |
| `src/sim/config.rs` | 668 |
| `src/sim/demand.rs` | 695 |
| `src/sim/follow.rs` | 186 |
| `src/sim/history.rs` | 246 |
| `src/sim/lane_change.rs` | 2026 |
| `src/sim/lane_index.rs` | 414 |
| `src/sim/motion.rs` | 262 |
| `src/sim/observer.rs` | 91 |
| `src/sim/protocol.rs` | 364 |
| `src/sim/routing.rs` | 265 |
| `src/sim/stats.rs` | 358 |
| `src/sim/test_support.rs` | 180 |
| `src/sim/tests/capture_points.rs` | 433 |
| `src/sim/tests/chain.rs` | 272 |
| `src/sim/tests/config.rs` | 666 |
| `src/sim/tests/demand.rs` | 151 |
| `src/sim/tests/fixtures.rs` | 333 |
| `src/sim/tests/halt_counter.rs` | 187 |
| `src/sim/tests/history.rs` | 39 |
| `src/sim/tests/lane_change.rs` | 275 |
| `src/sim/tests/motion.rs` | 143 |
| `src/sim/tests/routing.rs` | 269 |
| `src/sim/tests/vehicle.rs` | 244 |
| `src/sim/tests/zipper.rs` | 622 |
| `src/sim/tests.rs` | 4685 |
| `src/sim/vehicle.rs` | 563 |
| `src/sim/view/tests.rs` | 2052 |
| `src/sim/view.rs` | 1245 |
| `src/sim/vsl.rs` | 1757 |
| `src/sim/wireless.rs` | 1251 |
| `src/sim/wireless_mac/app.rs` | 245 |
| `src/sim/wireless_mac/app_tests.rs` | 341 |
| `src/sim/wireless_mac/channel.rs` | 957 |
| `src/sim/wireless_mac/mac.rs` | 442 |
| `src/sim/wireless_mac/mac_tests.rs` | 415 |
| `src/sim/wireless_mac/tests.rs` | 539 |
| `src/sim/wireless_mac.rs` | 666 |
| `src/sim/zipper.rs` | 330 |
| `src/sim.rs` | 1194 |
| `src/sim_round.rs` | 653 |
| `src/vehicle_api.rs` | 3384 |
| `src/vehicle_attrs.rs` | 338 |
| **合计** | **77505** |
<!-- doc_sync:end -->

### 模块职责边界

> **2026-12-15 分卷**：模块职责与依赖方向表已移至 `wiki/modules.md`（编码前仍须读）。

---

## 2. 已实现的 socket 接口

> **2026-12-10 分卷**：本节 68 条命令的族表、参数、语义与成功/失败串原文**全部**移至
> `wiki/socket-api.md`（正文逐字保留、小节编号 2.1–2.12 不变）。
> 本节只保留编号占位：查命令直接看 `wiki/socket-api.md`；小节编号 2.1–2.12 在那边继续有效。

## 3. 关键实现约束（踩过的坑）

> **2026-12-18 分卷（`/retro` #5/#6）**：本节 1–20 条全文已移至 `wiki/constraints.md`（条目编号与标题不变；引用写法：`wiki/constraints.md` §3 第 N 条）。本节只留指针，正文不在 CODE_WIKI 维护副本。

---

## 4. 逆向结论 ↔ 实现对应表

> **2026-12-15 分卷**：本节明细（含原版关键类与行号速查）已移至 `wiki/reverse-map.md`。

---

## 5. VSL（可变限速）语义与实现

> **2026-12-15 分卷**：本节全文已移至 `wiki/vsl.md`（改 VSL 前必读）。

---

## 6. 环境变量开关全表

> **2026-12-18 分卷**：§6 全文（四态语义、6.1–6.4 开关表、边界澄清）已移至 `wiki/switches.md`；编号不变。本文件只保留开关名索引与机械标记。
>
> **开关状态图例**（`当前使用` / `历史复验` / `拟废弃候选（待确认）`）：见 `wiki/switches.md` §6 开头；§6.1–6.4 每张开关表都带「状态」列，只标注分类，不改默认值、行为与名称。

### 6.1 标定项（偏离源码，勿当源码事实）

明细见 `wiki/switches.md` §6.1：`LS_MIN_GAP_EXTRA` · `LS_ENTRY_GAP` · `LS_ENTRY_ZONE` · `LS_ZIP_APPROACH` · `LS_ZIP_KRAUSS_EXTRA` · `LS_ZIP_RELEASE_FRAMES` · `LS_MANDATORY_SLOW` · `LS_MAND_SLOW_DIST`

### 6.2 源码字面口径（保持默认即当前行为，`=0`/开关可切到别处）

明细见 `wiki/switches.md` §6.2：`LS_ZIP_GAP` · `LS_ZIP_ZONE` · `LS_CONN_GAP` · `LS_CONN_LEADER_SAME_CONN` · `LS_ENTRY_FREE_S` · `LS_ENTRY_CLEAR_EXCLUDE_TRANSFER` · `LS_DEMAND_MERGE_CARINPUT` · `LS_ENTRY_CLEAR_TYPE_LEN` · `LS_INIT_GAP_CONSISTENT` · `LS_FOLLOW_LANE_CAP` · `LS_SPAWN_HOLD_STEPS` · `LS_SPAWN_HOLD_FREEZE`

### 6.3 源码缺口补全（已实现但**默认关**，见 PROJECT_REFERENCE「已知差异」）

明细见 `wiki/switches.md` §6.3：`LS_LC_YIELD` · `LS_LC_YIELD_GAP` · `LS_LC_RESET_GAIN` · `LS_LC_PROB` · `LS_LC_LINE_BOUND` · `LS_LC_ACCEL_ESCAPE` · `LS_LC_LANE_WIDTH` · `LS_NO_LC_RESET_HOP` · `LS_DEMAND_STACK` · `LS_DEMAND_LAMBDA_2DP`

### 6.4 实验/对照开关

明细见 `wiki/switches.md` §6.4：`LS_INIT_SPEED` · `LS_SEED` · `LS_DEMAND_SEED` · `LS_CONN_HOLD` · `LS_CONN_HOLD_GAP` · `LS_MAND_STOP` · `LS_NO_LC` · `LS_NO_ZIP` · `LS_NO_LOOKAHEAD` · `LS_IGNORE_CONN_LEADER` · `LS_WIRELESS_MODE` · `LS_WIRELESS_SEED`

<!-- doc_sync:begin env_switch_count -->
源码中出现的 `LS_*` 开关名去重后共 **42** 个，本文件登记 **42** 个。

登记完整：源码与文档的开关集合一致。
<!-- doc_sync:end -->

---

## 7. 诊断工具全表

> **工具数口径**（`td-cleanup` D01 建立，批次 51A 复核更新；勿混用）：`doc_sync` 的 `tools()` 计
> `tools/` **顶层** `*.py` + `*.ps1`，**不含** `tools/shadow/` 与子目录
> （`tools/golden/{m4,m5,m6}_*/derive_corpus.py` 三个只在「递归」口径里才会出现）。
> **具体数字以 §7 末的 `tools_count` 机械标记为准，本段不写死** —— 2026-12-13（批次 58）实测本段
> 手写的「43 = 42 + 1」已与实际（45 = 44 + 1）漂移 2，故删掉字面量、只留计数口径。

[查看完整工具表](wiki/tools.md)（`wiki/tools.md`）

实验目录另有 [VSL 策略离线判定](benchmarks/vsl/PREREGISTRATION.md#离线复核)（`benchmarks/vsl/assess_policy.py`），只读行程记录，不计入顶层工具数。

- §7.0–7.2 公共入口、原版采集和宏观统计
- §7.3–7.5 车道与里程、入口与停车、专项探针和端到端验收
- §7.6–7.8 协议平价、全量门禁、代码搬移和公共 API 守卫

<!-- doc_sync:begin tools_count -->
`tools/` 下脚本共 **62** 个，主文档与 §7 分册合计登记 **62** 个。

登记完整。
<!-- doc_sync:end -->

---

## 8. 数据格式与口径契约

> **2026-12-15 分卷**：本节 8.1–8.8 全文已移至 `wiki/data-formats.md`（交付口径/陷阱以该文件为准）。

---

## 9. 测试基线与验证命令

```powershell
cargo build --release                 # 必须干净（无 error）
cargo test --release                  # 全绿；**以下方机械标记区的数字为准**（不在此处手写）
```

> **为什么不写死数字**：这里是叙述区，`doc_sync` 只守护 `<!-- doc_sync:begin/end -->` 标记区
> （例外：`TEST_MIN_* = 数字` 形态的地板数值，2026-12-24 T-964 起由「测试地板副本一致性」段与 `tools/gate.py` 常量互校）。
> 历史上这两行曾同时留着 `124`/`125` 两个过期数字，而 `--check` 一直是绿的（技术债 TD-36）。
> 测试数唯一可信来源 = 下方 `test_list` 机械标记区。

> **测试数两套口径（2026-12-15 澄清；2026-12-16 T-111E 去重后更新）**：`wiki/test-list.md` 机械标记里的「共 **N** 个测试」按源码 `#[test] fn` **去重独立函数数**计（口径不变；数值由 `doc_sync --write` 从源码重算，以该文件为准，不手抄）；`cargo test --release` 的 `passed` 是**各 target 累计**。T-111E（TD-175）后 `src/main.rs` 的 26 条私有 `mod` 改为 `use liikesim_rs::{…};` ⇒ 模块测试**只编一遍**，累计 = lib + main + traj_diag（批次 128 实测 **791 = lib 783 + main 7 + traj_diag 1**；`wiki/test-list.md` 独立函数数 789，以机械标记为准）（TD-182：修复 `src/sim.rs` 重复 `#[test]` 后，被吞掉的 `safe_init_speed_is_monotone_in_gap_and_leader_speed` 接入、同时 `init_gap_consistent_switch_is_wired` 不再被 libtest 重复列两次，lib 仍 757；`wiki/test-list.md` 的独立测试函数数 763→764；T-111E 时 762 = lib 755 + main 7；期末四轴 Falsify 补 2 条 lib 测试；前值 **1517 = 755 + 762** 是 lib/bin 各编一遍的双编口径；门禁地板现为 `tools/gate.py::TEST_MIN_PASSED = 804`（`TEST_MIN_LIB = 797` + `TEST_MIN_MAIN = 7`；真值以 `tools/gate.py` 常量为准：批次 132 T-132B 抬到 806（当时 lib 799 + main 7，实测 lib 800（Windows，含 1 条 `#[cfg(windows)]`）/ 799（Linux）+ main 7 + traj_diag 1 = 808 / 807），批次 135 T-135A 删 8 条扫描器自测后下调））。两数口径不同但都真实：验收全绿看 `cargo test --release`，清单覆盖看 `wiki/test-list.md` 的独立函数数。

### 覆盖率口径：**替代证据，不是机器百分比**（M3 立的口径）

本仓库**没有**常驻覆盖率工具（`cargo llvm-cov` / `cargo tarpaulin` 均未安装），
而硬门「零新增依赖」排除了为覆盖率装工具链。⇒ **覆盖率的替代证据是三条并集**：

1. **突变实验全杀**（每票先证判据能红，再收实现）：T-303 15/15、T-304 15/15、T-305 7/7，
   M2 的 T-210 突变红 6 条、M1 的 T-106 抓出伪测试；
2. **全量测试绿**（数量以下方 `test_list` 机械标记为准）；
3. **G1 轨迹逐字节**（默认路径未被改动的结构性证据）。

> 这不是「凑数字」：本仓历史上多次出现「机器覆盖率达标但灵敏度为零」的伪测试
> （T-303 的 F3 首版、T-205 的 `isCyclePoint` 写死常量仍全绿、T-208 自查出 2 处零灵敏度）。
> 突变实验能抓到这类问题，百分比覆盖率不能。

### 机械标记：测试清单

> [测试清单摘要](wiki/test-list.md)（`wiki/test-list.md`）。按源文件给出 `#[test]` 计数与「源文件 + 测试名」清单指纹（`sha256`）；逐测试名明细按需运行 `python scripts/doc_sync.py --inventory`（按需输出、不入库），避免长清单与注释/搬移造成机械位移。
> 用 `python scripts/doc_sync.py --write` 从源码重建摘要。

**M1 前基线（29 个，历史快照，用于读旧记录）**：那时**全部是纯函数**测试、无一构造仿真状态——
`network.rs` 3 个（base64 解包解析 + 位置边界 `pos_within_road` 的闭区间四点与 `NaN` 各 1 个），
`sim.rs` 26 个——几何/解析 3 个、换道增益分支的目标分类器 `classify_gain_target` 5 个（输入布尔量/增益 →
期望的侧向或「无目标原因」枚举）、相邻车道候选选择器 `pick_lane_candidate` 5 个（候选的「能否直达」/
车辆数 + 次级比较键 → 期望的车道号）、左右方向允许判定 `lane_change_allowance` 9 个
（邻车道存在 / 实线区间 / 前视窗口 / 可选路段长度上界；后 2 个锁的是 `Some(..)` 分支语义，
`LS_LC_LINE_BOUND=1` 打开时才由调用点传上界）、逃逸方向谓词 `accel_escape_side` 4 个
（只吃「左/右邻是有车的加速车道」两个布尔量 → 逃往哪一侧；1 个锁「两侧都占时左邻优先」）。
**现状以测试清单分册为准**（按文件分布、含 M1 新增的构造仿真状态用例）；
仍未覆盖的是**跟驰/zipper/需求/换道执行的数值口径**——它们依赖车道占用索引与步骤时序，
无法在不构造仿真的前提下断言，正确性靠「默认构建逐字节可复现 + 两侧轨迹对拍」保障，
见 PROJECT_REFERENCE「验收基线」。补测试的候选方向登记在 `TECH_DEBT.md` TD-03。

### M1 新增测试的组织与 fixture 手册

> **2026-12-15 分卷**：手册全文已移至 `wiki/test-organization.md`；改 M1 测试前必读。

### 主入口冒烟（不做端到端时的最快验证）

```powershell
# 3700 s 轨迹导出，约 2–5 s（旧稿 ~53 s 已过时）；stderr 会打 [stats] SimStats 全部计数器
.\target\release\traj_diag.exe `
  "D:\Desktop\ai-course\高速公路_RSU_学生版（本科）\训练程序\roadNet\ramp_merge_2_zadao_highM.xml" `
  3700 runs\smoke.csv

# 验收 7 项并排
cd tools; python r5_accept.py ..\runs\smoke.csv:smoke

# 归一化误差排序（多配置对比时用）
python accept_error.py ..\runs\a.csv:A ..\runs\b.csv:B
```

### 文档一致性检查

```powershell
python scripts/doc_sync.py --self-test  # 仅在临时仓库验证 G1、开关计数和测试地板的正反例
python scripts/doc_sync.py --check    # CI/pre-commit 自动先跑上述自检；漂移则非零退出（标记 + 路径引用 + 文本卫生 + 符号引用 + 副本一致性）
python scripts/doc_sync.py --check --skip-runs-refs  # CI 干净克隆：无 gitignored 的 runs/ 本地产物
python scripts/doc_sync.py --write    # 重算并写回机械标记
```

> **2026-12-18 新增两段检查（`doc_sync --check` 内）**：① **文本卫生**——文档（含 `devlog/` 归档卷与开发历程
> 文档）不得含 C0 控制字符（`\t\r\n` 除外）或 U+FFFD；防「PowerShell 双引号内嵌 `python -c "…"` 时反引号
> 被当转义符吞掉」（批次 126 `TECH_DEBT.md` 事故：`verify` → `erify`、提交哈希首字符被吞并写入
> `\x0b`/`\x08`/`\x0c`）。② **符号引用**——`src/<file>.rs::<sym>` 与「`src/<file>.rs` 的 `<sym>`」写法须在该文件里
> **有定义**（`devlog/`、`DEV_LOG.md`、`TO-TICKETS.md`、`TECH_DEBT.md` 历史叙述豁免）；防搬移/改名后
> 文档死指针（批次 126 修了 `known-differences` 8 处 `src/sim.rs::…` 与 `round4` 一处）。

> **2026-12-24 新增一段检查（T-964，消费 TD-264）**：**测试地板副本一致性**——现状文档里 `TEST_MIN_* = 数字`
> 形态的具名陈述必须等于 `tools/gate.py` 顶部常量，且三个名字各至少出现一次；`devlog/` 归档与开发日志、
> 工单表、技术债表记历史，豁免。历史值请用文字叙述（「当时抬到 799」），不要写成具名形态。
> 来历：地板叙述曾从批次 135 漂移到批次 203 才被发现（T-961 更正），此后由本段机械把关。

---

## 10. 调试

> **2026-12-15 分卷**：调试开关与 M1 状态字段/访问器清单已移至 `wiki/debugging.md`。
>
> **性能分段计时（默认关）**：`LIIKESIM_PROFILE=1 target/release/traj_diag.exe <net> <end> <out.csv>`
> 会在 stderr 末尾追加 `[profile] <section>,<ms>,<calls>` 汇总（槽位定义在 `src/prof.rs`；
> `Simulator::new_with_config` 构造时读一次环境变量，关闭时零行为改变）。`csv_write` 是
> `traj_diag` 自己的导出耗时（不属于仿真核）。实测口径与热点见 `DEV_LOG.md`〈批次 114〉。
