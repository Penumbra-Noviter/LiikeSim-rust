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

> 文件树全文见 [wiki/file-tree.md](wiki/file-tree.md)。

### 机械标记：源码规模

<!-- doc_sync:begin src_size -->
| 文件 | 行数 |
|---|---|
| `src/attr_query.rs` | 119 |
| `src/bin/common/mod.rs` | 183 |
| `src/bin/parse_diag.rs` | 86 |
| `src/bin/sim_diag.rs` | 62 |
| `src/bin/traj_diag.rs` | 213 |
| `src/command_table.rs` | 100 |
| `src/connector_geom.rs` | 270 |
| `src/detector.rs` | 477 |
| `src/detector_api.rs` | 1384 |
| `src/geom.rs` | 1469 |
| `src/halt.rs` | 152 |
| `src/java_number.rs` | 727 |
| `src/lane_api.rs` | 1531 |
| `src/lane_state.rs` | 359 |
| `src/legacy_api.rs` | 811 |
| `src/lib.rs` | 305 |
| `src/main.rs` | 441 |
| `src/network.rs` | 2810 |
| `src/network_doc.rs` | 1204 |
| `src/network_edit/table_family.rs` | 2116 |
| `src/network_edit.rs` | 10956 |
| `src/nmv_api.rs` | 1027 |
| `src/nmv_path.rs` | 1151 |
| `src/nmv_runtime.rs` | 767 |
| `src/obstacle.rs` | 463 |
| `src/obstacle_api.rs` | 1197 |
| `src/people.rs` | 405 |
| `src/people_api.rs` | 1603 |
| `src/prof.rs` | 168 |
| `src/proto_util.rs` | 869 |
| `src/protocol.rs` | 1067 |
| `src/queue_stat.rs` | 429 |
| `src/result.rs` | 841 |
| `src/result_api.rs` | 1301 |
| `src/result_stats.rs` | 1718 |
| `src/road_api.rs` | 1971 |
| `src/server.rs` | 2256 |
| `src/server_state.rs` | 209 |
| `src/signal.rs` | 2585 |
| `src/signal_api.rs` | 1785 |
| `src/sim/chain.rs` | 331 |
| `src/sim/config.rs` | 608 |
| `src/sim/demand.rs` | 715 |
| `src/sim/follow.rs` | 186 |
| `src/sim/history.rs` | 246 |
| `src/sim/lane_change.rs` | 2021 |
| `src/sim/lane_index.rs` | 415 |
| `src/sim/motion.rs` | 262 |
| `src/sim/observer.rs` | 91 |
| `src/sim/protocol.rs` | 364 |
| `src/sim/routing.rs` | 313 |
| `src/sim/stats.rs` | 346 |
| `src/sim/test_support.rs` | 180 |
| `src/sim/tests/capture_points.rs` | 433 |
| `src/sim/tests/chain.rs` | 121 |
| `src/sim/tests/config.rs` | 662 |
| `src/sim/tests/demand.rs` | 115 |
| `src/sim/tests/fixtures.rs` | 333 |
| `src/sim/tests/halt_counter.rs` | 100 |
| `src/sim/tests/history.rs` | 39 |
| `src/sim/tests/lane_change.rs` | 275 |
| `src/sim/tests/motion.rs` | 143 |
| `src/sim/tests/routing.rs` | 364 |
| `src/sim/tests/vehicle.rs` | 244 |
| `src/sim/tests/zipper.rs` | 622 |
| `src/sim/tests.rs` | 4673 |
| `src/sim/vehicle.rs` | 563 |
| `src/sim/view/tests.rs` | 2052 |
| `src/sim/view.rs` | 1245 |
| `src/sim/vsl.rs` | 2151 |
| `src/sim/wireless.rs` | 1358 |
| `src/sim/wireless_mac/app.rs` | 249 |
| `src/sim/wireless_mac/app_tests.rs` | 341 |
| `src/sim/wireless_mac/channel.rs` | 1086 |
| `src/sim/wireless_mac/mac.rs` | 453 |
| `src/sim/wireless_mac/mac_tests.rs` | 418 |
| `src/sim/wireless_mac/tests.rs` | 539 |
| `src/sim/wireless_mac.rs` | 716 |
| `src/sim/zipper.rs` | 316 |
| `src/sim.rs` | 1173 |
| `src/sim_round.rs` | 653 |
| `src/vehicle_api.rs` | 3416 |
| `src/vehicle_attrs.rs` | 338 |
| **合计** | **78856** |
<!-- doc_sync:end -->

### 模块职责边界

> 模块职责与依赖方向表见 [wiki/modules.md](wiki/modules.md)（编码前仍须读）。

---

## 2. 已实现的 socket 接口

> 命令族、参数、语义与成功/失败串见 [wiki/socket-api.md](wiki/socket-api.md)。

## 3. 关键实现约束（踩过的坑）

> 全文见 [wiki/constraints.md](wiki/constraints.md)。

---

## 4. 逆向结论 ↔ 实现对应表

> 明细见 [wiki/reverse-map.md](wiki/reverse-map.md)。

---

## 5. VSL（可变限速）语义与实现

> 全文见 [wiki/vsl.md](wiki/vsl.md)。

---

## 6. 环境变量开关全表

> 四态语义、6.1–6.4 开关表与边界澄清见 [wiki/switches.md](wiki/switches.md)。本文件只保留开关名索引与机械标记。

### 6.1 标定项（偏离源码，勿当源码事实）

明细见 `wiki/switches.md` §6.1：`LS_MIN_GAP_EXTRA` · `LS_ENTRY_GAP` · `LS_ENTRY_ZONE` · `LS_ZIP_APPROACH` · `LS_ZIP_KRAUSS_EXTRA` · `LS_ZIP_RELEASE_FRAMES` · `LS_MANDATORY_SLOW` · `LS_MAND_SLOW_DIST`

### 6.2 源码字面口径（保持默认即当前行为，`=0`/开关可切到别处）

明细见 `wiki/switches.md` §6.2：`LS_ZIP_GAP` · `LS_ZIP_ZONE` · `LS_CONN_LEADER_SAME_CONN` · `LS_ENTRY_CLEAR_EXCLUDE_TRANSFER` · `LS_DEMAND_MERGE_CARINPUT` · `LS_ENTRY_CLEAR_TYPE_LEN` · `LS_FOLLOW_LANE_CAP` · `LS_SPAWN_HOLD_STEPS` · `LS_SPAWN_HOLD_FREEZE`

### 6.3 源码缺口补全（已实现但**默认关**，见 PROJECT_REFERENCE「已知差异」）

明细见 `wiki/switches.md` §6.3：`LS_LC_YIELD` · `LS_LC_YIELD_GAP` · `LS_LC_RESET_GAIN` · `LS_LC_PROB` · `LS_LC_LINE_BOUND` · `LS_LC_ACCEL_ESCAPE` · `LS_LC_LANE_WIDTH` · `LS_NO_LC_RESET_HOP` · `LS_DEMAND_STACK` · `LS_DEMAND_LAMBDA_2DP`

### 6.4 实验/对照开关

明细见 `wiki/switches.md` §6.4：`LS_INIT_SPEED` · `LS_SEED` · `LS_DEMAND_SEED` · `LS_NO_LC` · `LS_NO_ZIP` · `LS_NO_LOOKAHEAD` · `LS_IGNORE_CONN_LEADER` · `LS_WIRELESS_MODE` · `LS_WIRELESS_SEED`

<!-- doc_sync:begin env_switch_count -->
源码中出现的 `LS_*` 开关名去重后共 **36** 个，本文件登记 **36** 个。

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
`tools/` 下脚本共 **62** 个，主文档与 §7 分册合计登记 **57** 个。

**未登记**：`import_orig_examples.py`, `net_import_model.py`, `osm_import.py`, `profile_wizard.py`, `sumo_net_import.py`
<!-- doc_sync:end -->

---

## 8. 数据格式与口径契约

> 全文见 [wiki/data-formats.md](wiki/data-formats.md)。

---

## 9. 测试基线与验证命令

```powershell
cargo build --release                 # 必须干净（无 error）
cargo test --release                  # 全绿；**以下方机械标记区的数字为准**（不在此处手写）
```

> **为什么不写死数字**：这里是叙述区，`doc_sync` 只守护 `<!-- doc_sync:begin/end -->` 标记区。
> 测试数唯一可信来源 = 下方 `test_list` 机械标记区。

> **测试数两套口径**：`wiki/test-list.md` 机械标记里的「共 **N** 个测试」按源码 `#[test] fn` **去重独立函数数**计（数值由 `doc_sync --write` 从源码重算，以该文件为准，不手抄）；`cargo test --release` 的 `passed` 是**各 target 累计**。验收全绿看 `cargo test --release`（`tests` 段判 exit 0 / failed 0 / passed > 0）；测试删改由 `test_names` 段（`tools/test_name_diff.py` 相对基线无未申报缺失）守卫；清单覆盖看 `wiki/test-list.md` 的独立函数数。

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

### M1 新增测试的组织与 fixture 手册

> 手册见 [wiki/test-organization.md](wiki/test-organization.md)。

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
python scripts/doc_sync.py --self-test  # 仅在临时仓库验证 G1 与开关计数的正反例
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

---

## 10. 调试

> 调试开关与状态字段/访问器清单见 [wiki/debugging.md](wiki/debugging.md)。
>
> **性能分段计时（默认关）**：`LIIKESIM_PROFILE=1 target/release/traj_diag.exe <net> <end> <out.csv>`
> 会在 stderr 末尾追加 `[profile] <section>,<ms>,<calls>` 汇总（槽位定义在 `src/prof.rs`；
> `Simulator::new_with_config` 构造时读一次环境变量，关闭时零行为改变）。`csv_write` 是
> `traj_diag` 自己的导出耗时（不属于仿真核）。实测口径与热点见 `DEV_LOG.md`〈批次 114〉。
