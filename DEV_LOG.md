# DEV_LOG —— liikesim-rs 开发记录

## 批次 277（2026-12-27）—— S4/S5 门禁减负

基线 `4506f84`（工作树干净），全自动档，源码 + 文档，不打包/不发布；四个受保护仿真源码文件哈希全程不变（`src/sim.rs` `3893B217…75BCD9`、`src/sim/demand.rs` `E2838057…1C7BAC`、`src/sim/vsl.rs` `7C90F47B…589712`、`src/halt.rs` `8449F717…3A5FCC78`）。预检：persona 与 3 条相关经验（防漏项假绿 / `部分` 折 0 / 变异还原机械判据）已读；活跃表仅两张暂停票（T-1064/T-1058 未动），`TECH_DEBT` 候选 TD-336/337 不动；本地 pre-commit 与 CI 均在位；Python 无统一锁（既有降级项）；开源预检无可吸收轮子。

**执行**　T-1125（`8274fb7`）退役 `TEST_MIN_*` 测试数地板与 `doc_sync::check_test_floor_consistency` 副本校验（同时删其自检样本），`judge_tests` 只判 `exit 0` / `failed 0` / 至少一行 `test result:`（无汇总行仍无法判定）；`test_names` 段移入 `--fast`（CI 只跑 `--fast`，测试删改守卫由此生效），保留 `tools/test_name_diff.py` 与 `wiki/test-list.md` 两处既有清单；同步 AGENTS / DOCUMENTATION_STANDARDS / CODE_WIKI / wiki/tools / CI 注释与 `tools/test_name_diff.py` 文档。T-1126（`3751cd0`）`WARNING_MAX` 18→0；自检样本同步，3 个 Rust 注释里的 `^warning: ≤ 18` 同步为 0。T-1127（`523c25f`）`churn` 段删除 `--estimate-added/--estimate-deleted`、`ESTIMATE_RATIO`、1.5× 提示、ANSI `--color-moved` 解析与搬移行扣除；只保留 `git show -w --numstat` + 机械行（`tools/golden/`、`wiki/test-list.md`、`CODE_WIKI.md` 标记块）扣除后判人写 ≤1000，搬移例外由人贴 `git diff --color-moved=blocks <基线>` 证据；同步 AGENTS §4 第 8 条、DOCUMENTATION_STANDARDS、wiki/tools 与 `src/sim/tests.rs` / `src/sim/view/tests.rs` 注释。

**Falsify**　T-1125：`judge_tests` 去掉 failed 判据 ⇒ `--self-test` exit 1（1 项 tests 样本红）；`SEGMENTS_FAST` 移出 `test_names` ⇒ exit 1（`[BROKEN]` 段清单）；均恢复并 `git diff --exit-code -- tools/gate.py` 空。T-1126：`judge_warnings` 恒 PASS ⇒ exit 1（2 项红）。T-1127：`human > HUMAN_LINE_MAX` 改恒假 ⇒ exit 1（churn 1001 红）；`--estimate-added` 现为 argparse 未知参数 exit 2。原始日志在 `.scratch/batch277/evidence/`。

**验证**　`python tools/gate.py --full` 在代码 HEAD `523c25f` **15/15 PASS**：build / warnings 0 / tests 1163 / test_names / doc_sync / python / g1 `447232A8…AB920EAB` 89,437,420 B / proto_smoke 211/211 / corpora 7/7 / bands 7 项+指纹 / self_test / switches 42 / deps 空 / churn 人写 `+68/−228 = 296` / api_surface 0；日志 `.scratch/batch277/gate_full_code.log`。三道文档门禁 exit 0（`reference/adr.md` 体量提示不阻断）；本批未触及 GUI，沿用批次 276 GUI release/debug 各 407。预测偏差：T-1125 `+84/−338` vs 预估 `+180/−120`（删除远大于预估：退役地板校验与其样本）；T-1126 `+17/−23` vs `+15/−15`；T-1127 `+69/−229` vs `+80/−110`（删除侧超 1.5×）。未改仿真机理、验收带、开关默认值或依赖。

## 批次 276（2026-12-27）—— 治理止血与可移植性

基线交接 `3831cbb`；立项 `e09e668`（6 张低风险票，全自动档，源码+文档，不动门禁/开关/工具/Cargo 版本）。四仿真文件哈希全程不变（`src/sim.rs` `3893B217…75BCD9`、`demand.rs` `E2838057…1C7BAC`、`vsl.rs` `7C90F47B…589712`、`halt.rs` `8449F717…3A5FCC78`）。

**预检与独立核验**　知识库 persona 与 3 条相关经验已读；本地 pre-commit + CI 在位；Python 无统一锁（降级项）；三道文档门禁基线 exit 0。交接的 8 个复核剩余项均仍未完成；未跟踪的 `research/over-engineering-audit-2026-12-27.md` 经独立核验后入库作本批依据，并修正其部分统计/口径（S1 近 40 提交、S2 KB 桶、S3「25」为历史注记、S5 解析器行数、S9 零引用口径；详见 spec §1）。

**执行**　W1：T-1119 诊断二进制改命令行路网路径（退出码 0/1/2、空路网拒绝、`wiki/debugging.md` §10.2，两 bin 各 10 测试）；T-1120 修正 `traj_diag` 约 2–5 s、e2e 补 T-1108 复测、ADR-34、已知差异 #1–#65；T-1123 `gui/build.rs` 注入发行号/提交号，横幅贯穿 `--help`/启动/bench，打包脚本注入并校验，不改 Cargo 文件。W2：T-1121 `wiki/tools.md` 三层导航（不移动工具，tools 仍 62）；T-1122 42 个 `LS_*` 状态（当前 17 / 历史 22 / 拟废弃候选 3，未改默认值/源码）；T-1124 删重复 `@classmethod` 一行。提交 `12fc2df`/`96b1297`/`8325351`/`4f38a1e`/`82fed4e`/`692a42f`，机械刷新 `ed1d7e8`。

**审核与修复**　四轴结论「通过但有建议」（0 Critical，3 Recommended）：空/空白路网误成功、`-SkipBuild` 横幅与 BUILD_INFO 失配、两 bin CLI 解析重复；另修导航节指针、退出码表、测试缺口、临时文件名唯一化、`-Version` 规范化。修复提交 `00115e7`；重复 CLI 与发行号/crate 版本双源落 `TECH_DEBT.md` TD-336/337；审核报告 `.scratch/batch276/evidence/review.md`。

**验证**　根 release 1163 passed（lib 1135 + main 7 + traj 1 + parse 10 + sim 10）；GUI release/debug 各 407；Python 173；两诊断二进制正常 exit 0、空文件 exit 1；GUI `--help` 开发/注入横幅正确；`package_gui_dist.ps1` exit 0、`-SkipBuild` 失配 exit 1；G1 `447232A8…AB920EAB` / 89,437,420 B 不变。收尾 `gate.py --full` 在 `00115e7` **15/15 PASS**（warnings 0、proto 211/211、corpora 7/7、LS_* 42、Cargo.* 零 diff；日志 `.scratch/batch276/gate_full_final.log`）。

**预测偏差与过程**　T-1119 +359/−40 vs 预估 +60/−15、T-1123 +225/−24 vs +90/−10、T-1122 +65/−51 vs +70/−20（删除侧超 1.5×，新增状态列重写 42 行）；W1/W2 各 3 路并行，无冲突/空返回；T-1119 票内因机械标记未刷新临时 `--no-verify`，合并后重算通过。本批未改仿真机理、验收带、开关默认或门禁强度。

## 批次 275（2026-12-27）—— canonical 主路网专用目录

**T-1118 目录与索引**　新建 `networks/`，只放两份 canonical 主路网原文件与 [networks/README.md](networks/README.md) 索引：`highM.xml`（来自外部训练程序 `roadNet/ramp_merge_2_zadao_highM.xml` 原字节，20864 B，SHA256 `A71A9AB5…64FB24BD`，解码 `54387869…536A74D2`，拓扑 5/11/2/4/0/6/1）与 `ramp_merging_into_the_road_network.xml`（15732 B，SHA256 `0FD3859A…52474BFF`，解码 `c797a883…5b248c87`，拓扑 4/11/2/4/0/2/1）。不搬动也不替代既有 fixture（`tools/golden/`、`src/network_edit/testdata/` 原路径与字节未改）；`README.md` 与 `wiki/file-tree.md` 同步目录入口，`networks/README.md` 记录来源/哈希/用途边界。未改仿真源码。

## 批次 274（2026-12-27）—— 评审建议处理与新路网入库

**T-1116 评审建议**　S1：批次 273 的逐场实测数字与统计统一以 [FORMAL_RESULTS.md](benchmarks/vsl/FORMAL_RESULTS.md) 为唯一来源，本文件批次 273 仅留结论与指针。S2：`PROJECT_REFERENCE.md` §5.7 增加正式矩阵结论指针，同步 §5.6–§5.7 基准索引。S3：批次 273 工单登记晚于首轮验证运行，作为过程偏差记入其节；本批开工前先登记 T-1116/T-1117 再动工。未改仿真源码、预注册文件或测试集；暂停票 T-1064、T-1058 未动。

**T-1117 新路网**　用户提供 `D:\Desktop\ai-course\ramp_merging_into_the_road_network.xml`（base64 包装，15732 B，SHA256 `0FD3859A…652474BFF`），按原始字节入库 `tools/golden/model_validation/ramp_merging_into_the_road_network.xml`；解码后 SHA256 `c797a883…75b248c87`，拓扑 4 路段/11 车道/2 节点/4 信号/0 采集点/2 需求输入/1 RSU（主线 road1 50 辆、匝道 road4 30 辆，均 0–100 s，终点 road3）。接入 `tools/model_validation.py` 的 `ramp_merging` 场景（无 7 项带，只报可复现性），刷新 `benchmarks/model_validation/REPORT.md`（120 s 重复 2 次，轨迹 SHA256 `a7e37845…`，可复现）；`tests/test_model_validation.py` 增拓扑断言，`wiki/tools.md` 同步。该路网可供后续小规模匝道合流验证/试验；不声称 7 项验收带。

## 批次 273（2026-12-27）—— 预注册正式非训练实验矩阵

基线 `cbb31e1`，工作树干净，四个仿真文件 SHA256 与批次 272 一致（`src/sim.rs` `3893B217…75BCD9`、`src/sim/demand.rs` `E2838057…1C7BAC`、`src/sim/vsl.rs` `7C90F47B…589712`、`src/halt.rs` `8449F717…3A5FCC78`）并在收尾复核不变。完整模式、全自动档、源码与报告交付，不打包发布；未触碰暂停票 T-1064、T-1058。预检：已读知识库 persona 与项目 57 条摘要（无缺 summary），精读《预注册判据的分支必须穷尽值域》，其余按摘要过滤；本地 pre-commit 与 CI 均在位；Python 无统一锁、无 pip-audit/osv-scanner，记降级项；三道文档门禁 `doc_sync` / `pool_cleanup` / `doc_standards` 均 exit 0（`reference/adr.md` 仅体量提示）；`scenario_library.py validate --catalog benchmarks/vsl/scenarios/preregistered.json` 输出 train=0 validation=3 test=6。复用现有 `benchmarks/vsl` 工具与既有 Rust 工具链，无新增依赖、无开源替代评估需求。

**执行**　按 [ADR-34](reference/adr.md#adr-34) 与[冻结预注册](benchmarks/vsl/PREREGISTRATION.md)先冻结运行版本：基线 `cbb31e1`，`trip_observe.exe` SHA256 `A69BE10C…F85DD949`，`liikesim-rs.exe` SHA256 `BB07CCC7…47630C54`。验证集用 `trip_runner.py --fixed-speed` 跑 3 场景 × 恒 90/108 共 6 次（每次 3600 s、30 s 窗、120 个行程窗口），胜者记录并提交（`d734e6e`）后才运行测试集。验证三场景平均总成本最低者为**固定 108 km/h**（逐场与均值见 [FORMAL_RESULTS.md](benchmarks/vsl/FORMAL_RESULTS.md)）。测试集 6 场景按预注册每场恒 108 与反馈两臂（胜者即对照，共用同一份固定记录）：固定臂 `trip_runner.py --fixed-speed 108`，反馈臂 `policy_runner.py --policy feedback --feedback-low 14 --feedback-high 17 --client-seed 42` 产生 114 窗动作日志后由 `trip_runner.py --from-policy-log` 回放；共 18 份行程目录（验证 6 + 测试 12）与 6 份在线动作日志。所有运行单次、沿用原种子与输入。

**结果**　`assess_policy.py` 对 18 个行程目录返回 exit 0、`verdict=no_engineering_benefit`、`reason=exit loss above guard`；六场反馈成本均高于恒 108，出口损失均超过 2% 护栏。逐场实测表、均值与 95% t 区间、逐场出口损失及边界见 [FORMAL_RESULTS.md](benchmarks/vsl/FORMAL_RESULTS.md)（本批数字唯一来源）。

**独立复核**　18 份行程 `config.json` 的 `exe_sha256` 均等于实际 `trip_observe.exe`，6 份在线 `config.json` 的 `build.exe_sha256` 均等于实际 `liikesim-rs.exe`；6 份在线 `windows.jsonl` 各 114 窗，`policy_runner.py --replay-log` 六份 `ok=True`、0 不匹配，`control_policy.replay_decisions` 独立复算无差异；行程 `schedule.json` 与 `schedule_from_policy_log` 重建结果一致，`source_policy_log` 指向对应在线日志。9 个场景路网字节由原始 highM 经 `sweep.scenario_net` 重算，SHA256 与运行目录 `sc<id>.xml` / `net_sha256` 一致；场景定义、六项有效 carInput 量与双种子均与预注册清单一致，在线客户端种子均为 42。全部 18 份行程 `summarize_run` 返回 `valid=true`、`edge_exit_difference=0`。原始记录在 `runs/b273/` 与 `.scratch/batch273/evidence/`。

**否证与边界**　未用正式测试结果回调本版参数，未修改仿真源码、预注册文件或场景清单，未训练；结论仅约束本反馈规则（14/17 m/s 滞回）、控制权限与本组测试场景，不能排除其他动态策略或据此恢复训练。六场出口损失均触发护栏先于区间判定，因此无需依赖区间符号作主裁决；辅助比较（胜者替换 108）与主比较相同。收尾三道文档门禁均 exit 0；`python tools/gate.py --full` **15/15 PASS**（warnings 0、Rust 测试 1143、G1 `447232A8…920EAB` / 89437420 B 逐字节相同、proto_smoke 211/211、语料 7/7、LS_* 42），日志见本机 `.scratch/batch273/gate_final.log`。过程偏差：T-1114/T-1115 的活跃登记随验证选参提交才落盘（晚于首轮验证运行），评审指出后记入；后续批次先登记再运行。

## 批次 272（2026-12-27）—— VSL 策略可辨识性预注册与 BSM 越界响应

基线 `44327f2`，四个仿真文件 SHA256 见本机 `.scratch/batch272/preflight.md`。项目画像与《预注册判据的分支必须穷尽值域》已读，56 条摘要无缺项。三道文档门禁注入违规均 exit 1，恢复后均 0。既有本地钩子和 CI 配置保留。Python 依赖未统一锁定，本批无新增依赖。

**开发回放**　按 [ADR-34](reference/adr.md#adr-34) 与[冻结方案](benchmarks/vsl/PREREGISTRATION.md)，仅跑开发输入。六组各 360 个整秒，RSU 目标逐点等于命令，应用、解除、跟驰与自由行驶均有样本。下表取 (120,240] 区内车辆样本，速度单位 m/s。持有不代表收包，分母随交通变化。

|模式|恒 108 均速|恒 90 均速|切到 60 均速|切档中段持有 / 区内|恢复段均速|
|---|---:|---:|---:|---:|---:|
|Ideal|21.370|18.988|16.437|1178 / 1190|26.980|
|PhyMac|21.370|19.038|18.254|668 / 1070|27.589|

另用 `train-base-d7-i7` 跑至 360 s，控制期恒 108 和恒 90 各出口 129，成本分别 3668.8 和 3796.6 车秒。开发记录输入判定器返回 invalid / 2。仅验证可观测性与口径，未运行新目录验证集、测试集或 RL 训练。原始回放在 `runs/b272/`。

**协议**　原版实证见上一批 T-1106。主树 socket 实测 121 步末号 66，负小数和末号加一与原版错误逐字一致，非数值裸串和后续帧正常。专项 15 项通过。对数值越界错误做全文匹配的调用方需同步更新。TD-334 裁决见技术债关闭表。

**否证与验证**　初版 `ae23870` 完整门禁 15/15，增量评审和四轴审核仍查出窗口余额、非有限数、负队长与重复车可漏检。修复 `e5af365` 后两组各 255 辆共 24 窗独立复算入、余、出与在网积分均吻合，四类坏输入均被拒绝，复审通过。判定器分支综合覆盖 99%，主树十处变异均触发断言。Python 173、Rust release 1143、GUI release 403 通过；构建无警告，测试编译仍有既有 unused_mut。G1 逐字节一致、协议 211/211、语料 7/7。未测全仓覆盖率。

**过程**　首波两路约 4 分钟，第二波单路约 4 分钟，评审修复一轮。无冲突、回退或空返回。T-1111、T-1113、T-1112 预估 +190、+50、+360，实测 +143、+30/−18（机械 6 行）、+352 后加固 +97/−15。新增公开入口仅判定器 main，复用既有模块，无跨模块私有导入。四个仿真文件哈希与开工一致。

## 批次 271 第三批（2026-12-27）—— 复核报告 P1-2 / P1-3（T-1104–T-1110）

基线 `5cd9c0d`（工作树干净；`src/sim.rs` SHA256 `3893B21799F2B8E95018842371143EE0BB0CD385595E68F61847E36ED575BCD9`、`src/sim/demand.rs` `E2838057B9E63DC92261DC6E08E4ACA74F313DEA575AA0AD68E9ADADF71C7BAC`、`src/halt.rs` `8449F717796940806E674E5F04A5EF6E5002D6FB06F038B31E7DAA093A5FCC78` 全程不变）；提交：T-1104 `e68dedd` / T-1105 `a66a1b6` / T-1106 `a9484f4` / T-1107 `c2f36cd` / T-1108 `5c0c724` / T-1109 `66c1cd3` / T-1110 `be276d2`；收尾文档随本提交。

**预检**：知识库 `项目/liikesim-rs/persona.md` 已读；精读经验「防漏项门禁的假绿比不设门禁更危险」（T-1104/T-1105 的判据设计）；守卫反查无缺 summary。活跃工单 7 张全为本批范围；`TECH_DEBT.md` 候选仅 TD-334（未认领）；本地 pre-commit + 远端 CI 双门禁；Python 无 requirements lock（可选降级项）。

**T-1104 实现**
- `write_result_file_from` 测试辅助函数移回 `mod tests`；`write_path_contains_no_panicking_error_handling` 改为按**完整函数名**校验 `write_result_file_result` / `write_result_text` / `create_fresh_result_file` / `now_millis` 覆盖，再扫生产段 `.unwrap()` / `.expect(`；内置变异自证（四个函数逐个注入 `.unwrap()` 必报警 + 测试标记提前必点名缺失函数）。真实创建/写入/锁定失败用例保留。`e68dedd`。

**T-1105 实现**
- GUI 测试共享词法掩码 `gui/src/test_scan.rs::mask_code_only`（自 road_editor 测试迁出，road_editor 的 `compact_code` 复用）；`export_receipt_source_gate_ignores_comments_and_string_literals` 屏蔽注释/字符串后只命中真实调用 `self.round.export_results_with_receipt(dir)` 恰好 1 次，并加「只剩注释/字符串提到方法名」反例。
- 真实回执用例：`export_results_receipt_lists_only_files_written_this_call`（预置无关文件 + 旧残件 + 异步写者并发新增；回执恰 2 个真实文件且内容与记账同源）；`export_result_event_keeps_partial_receipt_and_reports_failures`（从 `WorkerCore::export_results` 抽出的回执→事件映射：部分失败只列实写文件并保留 failures 与 R1 成功串）。GUI 401→403。`a66a1b6`。

**T-1106 实现**
- 原版在线双端探针（`.scratch/review-followup-p1-20261227/java_cursor_probe.py`，`simapp-socket.jar` + `m4_with_dcp.xml`，步进到 `lastSequence=65`）：`-1.5` 越界、`-0.5`/`0`/`0.5` 均接受并返回 65 条、`65.5` 接受空批次、`66` 越界；转换政策 = Gson 数字→Double→`Number.longValue()` 向零截断（`ClientRequest.java:276`）→ `RSUAppLayer.java:68` 判界。本实现浮点分支改 `f as i64`（向零截断）后 `<0` 拒绝，与整数/非数字分支保持；新增 `bsm_cursor_fractional_samples_follow_java_longvalue_truncation`（六组样本）。`wiki/socket-api.md` 记入转换政策。`a9484f4`。
- 观察（本票不扩围）：原版在线错误串带 `获取RSU接收记录失败：` 前缀，本实现与既有断言为裸串 ⇒ 记 `TECH_DEBT.md` 候选 TD-335（待立项）。

**T-1107 实现**
- 原版依据 `SimResultUtilsV3.java:737-751,802-814`（`for (i=0; i<time; i+=cycle)`；样本过滤 `t>=i && t<i+cycle`；标签 `i+cycle+"s"`）：`time` 只决定桶数，末桶为完整周期，样本不截断于 `time`。
- 主库新增 `cycle_last_bucket_is_complete_and_samples_use_full_bucket_range`（time=25/cycle=10：19.9→[10,20)，24.9/25.0/29.9→[20,30)，30.0 排除，CSV `30s`；time=30/31 边界）；GUI `build_snapshot_wires_cycle_analytics_from_result_stats` 扩边界队列样本（25.5 进末桶、30.0 排除，队列图 `[[10,0],[20,4],[30,7]]`，周期 CSV 末桶 30s）。`src/result_stats.rs` 相关 doc/测试注释统一口径。`c2f36cd`。

**T-1108 复测（未复现异常退出）**
- 固定 release 二进制（HEAD `c2f36cd`）、baseline/highM/seed 42/3600 s/端口隔离/独立输出目录：启动器单路 `parallel_episodes.py` exit 0、wall 38.43 s（runner 37.79 s）、completed=1/failed=0/deterministic=True/ports_free=True、trainer_exit=0、36,000 步全 ok、114 窗、mean_reward −6.045687653938658；手工直连（端口 7451）trainer exit 0、34.49 s、36,000 步全 ok、末步 3600.0、114 窗、同值、清理后无监听/无残留进程。复核报告的 1,350–1,590 s 中途退出（外层 −1/连接重置）在无原始现场下**未复现、未定因**，不归因项目缺陷；中断回合不计吞吐样本由 `test_aggregate_results_throughput_and_determinism` 新断言（completed=1/failed=1→360 ep/h）与 `parallel_episodes.render_report` 口径段锁定。`5c0c724`。

**T-1109 实现**
- 新增 `tools/test_name_diff.py` + `tools/test_name_baseline.json`（1546 测试 = src 1143 + gui/src 403；跨平台 1545 + Windows 特有 1）+ `tools/test_name_exceptions.json`（显式 `renames`/`merged` 附理由）；缺失分「跨平台 / Windows 特有」报告；跨平台地板 `gate.py::TEST_MIN_*` 不变；接入 `gate.py --full` 新段 `test_names`（`--full` 15 段，`--fast` 仍 4 段）。新增 `tools/local_verify.py` 本地双 Cargo 入口（`--gui-debug`/`--no-root`/`--no-gui`/`--list`；`**no_window()`）。新增 `tests/test_test_name_diff.py`（5）与 `tests/test_local_verify.py`（3）。`wiki/tools.md`/`README.md` 登记；`doc_sync --write` 更新 `tools_count`。`66c1cd3`。

**T-1110 实现**
- `PROJECT_REFERENCE.md` §3.2 更新为当前默认 `min_gap_extra=3.5` 下 2.0→2.5 实测（merge 11.356→11.432 均进带、lane_changes 2145→2114 余量 32→1.3、stop 392→426），标注 11.27→11.19 为旧 `min_gap_extra=5.0` 历史；`TECH_DEBT.md` 删除「本文件不在 Git 内」旧句。`be276d2`。

**否证与口径**
- T-1104：旧扫描段对旧源码的机械复现（`fn write_result_file` 恒真、3 个函数不在扫描段）；新判据内置变异四杀 + 覆盖截断反例。
- T-1105：旧 GUI 门禁移除真实调用后三条 contains 仍全真（注释满足）；新判据掩码后只数真实调用 + 仅注释反例失败；真实回执用例覆盖异步新增/残件/部分失败映射。
- T-1106：双端样本表见证据；修前实现（`f.is_finite() && f >= 0.0`）拒绝 `-0.5`（与 Java 在线相反）→ 修后一致；`-1.5`/`+1` 仍拒。
- T-1107：主库/GUI 边界断言均绿（主库 2 tests、GUI 1 test 扩展）；Java 侧为反编译静态依据。
- T-1108：启动器/直连两条路径复测全完成并同值；无残留监听。
- 验证：主库 `cargo test --release --locked` = lib 1135 + main 7 + traj_diag 1（passed 1143）；GUI release 403、GUI debug 403；Python unittest 163 passed；`check_no_window.py` 16/16；`gate --full` **15/15 PASS**（代码 HEAD `be276d2` 日志 `.scratch/review-followup-p1-20261227/gate_full_code.log`：warnings 0、G1 `447232A8…0EAB` / 89,437,420 B 不变、proto_smoke 211/211、corpora 7/7、bands 7 项、LS_* 42、deps 空、api_surface PASS、test_names PASS）。

## 批次 271 第二批（2026-12-27）—— 复核报告 P1-1：场景需求种子 + 导出回执（T-1102 / T-1103）

基线 `33ca728`（复核报告已入库 `5453391`）；提交 `e8d5cfd`（T-1102）/ `3628a05`（T-1103）。

**T-1102 实现**
- `ExperimentConfig::validate_in` 的 `demand_seed` 校验只保留在 `!scenario_mode` 分支：场景模式不校验不进入计划的需求种子，空值与非法残留都不阻断；`plan_json_in` 场景分支继续不写 `demand_seed`/`seeds`/`demands`，场景启动计划不受影响。
- UI 在场景模式禁用「需求种子」输入框（不参与计划）。
- 新增 `scenario_mode_ignores_form_demand_seed_and_switching_back_rejects_it`：空值/非法残留均通过且计划与默认相同、`build_launch` 不含 `demand_seed`；切回普通需求模式后空值与非法值仍拒绝；合法 `default` 与 `0` 计划保留区别。
- 修前必红（旧实现对空 `demand_seed` 报需求种子错误）；GUI 399→400。

**T-1103 实现**
- `ResultsPanel::set_export_result`：底层协议文本为 `SUCCESS_TEXT` 时按回执计数显示——有文件无失败「成功」、有文件且有失败「部分成功」、无文件有失败「全部失败」，并附本次新增文件/失败明细；非协议成功串（过期快照拒绝原因等）只显示原文，不叠加成功或未新增文件。
- `WorkerEvent::ExportResult.message` 保留底层协议文本（非过期时恒为 R1 成功串），socket `showSimulationResult` 的 R1 成功串不变；`files` 文档改为实际契约（回执写入顺序：队列、轨迹；目录为相对时保留相对），删除「按名字升序绝对路径」的未实现声明。
- 新增 `export_result_status_reflects_receipt_and_stale_message_stays_separate` 覆盖成功/部分/全败/过期快照；全败不出现成功标题。
- 修前必红（GUI 文本仍以「显示仿真结果成功」开头）；GUI 400→401。

**否证与口径**
- 反例覆盖：场景模式空/非法需求种子与计划一致性、切回需求模式后拒绝、`default` vs `0`；导出成功/部分/全败/过期快照与协议文本保留。
- 验证：GUI 401 passed；main lib 1133 passed；Python unittest 155 passed；`doc_sync --check` 通过；收尾 `python tools/gate.py --full`：**14/14 PASS**（tests passed 1141 = lib 1133 + main 7 + traj_diag 1；warnings 0；G1 `447232A8…0EAB` / 89,437,420 B 不变；proto_smoke 211/211；corpora 7/7；bands 7 项进带；LS_* 42；deps 空；api_surface PASS）。

## 批次 271（2026-12-27）—— 复核报告新发现立项 + P0 修复（T-1100 / T-1101）

**立项**：依据复核报告 `research/LiikeSim-rs-复核报告.md`（结论快照 `264ef3b`）§1/§6/§7，把新发现 A–I 与同优先级附带项正式登记到 `TO-TICKETS.md`：A→T-1100、B→T-1101、C→T-1102、D→T-1103、E→T-1104、F→T-1105、G→T-1106、H→T-1107、I→T-1108，P1-2 门禁测试名差异/本地 GUI 入口→T-1109、P1-3 过期文档→T-1110；提交 `5696d35`。开工基线 `264ef3b`（工作树干净，`src/sim.rs` SHA256 `3893B21799F2B8E95018842371143EE0BB0CD385595E68F61847E36ED575BCD9` 不变）；本批先交付两个 P0，T-1102–T-1110 留活跃表待后续。

**T-1100 实现**
- `vsl_vehicle_states` 的 `latched` 按 `wireless_mode()` 穷举：Ideal 读 `vsl_latched`，Phy/PhyMac 复用 `has_phy_vsl_limit`（`phy_vsl` 的 `current_vsl_limit_kmh.is_some()`）；`is_phy()` 语义不变；诊断文档改为 Phy/PhyMac 同一口径。
- `app_tests` 在 PhyMac 收到/清除两端补公开诊断断言；新增 `vsl_vehicle_state_latched_follows_mode_specific_table`（两表反向状态锁定三模式读表）与 `phy_mac_vsl_downlink_requires_target_and_separates_delivery_from_effect`（无目标无广播/无交付；显式目标 60 km/h 有广播与交付；区外收到只计交付不 latch，区内才生效）。
- 显式目标/无目标 highM 对照（`LS_WIRELESS_MODE=phy_mac`、dt=0.1 s、默认无线种子）：30/100/300 s 无目标 broadcasts/OBU 交付/latched 车步 = 0/0/0；60 km/h = 30/33/434、100/275/3668、300/850/11735（累计交付与车步口径，不能换算独立车辆数/成功率/服从率；交付 ≠ 生效）。
- 更正 `benchmarks/wireless/REPORT.md`、`wiki/vsl.md`、`reference/adr.md`：保留无目标 `rx_delivered_obu_vsl=0` 原始结果并标注其前提（探针未设目标），撤回“下行无法成功/VSL 高失效率”的因果归因；REPORT 增显式目标对照表，写明 highM RSU 实际 `txPower=23 dBm`（25 为缺省）与 `rx_sir_fail` 为混合计数。
- 主库 lib 1130→1132（新增 2 条，测试清单机械同步）；提交 `3770943`；变更量 +133/−29（含文档/机械标记）。

**T-1101 实现**
- `ResultStats::observe` 的静态表重建抽成 `sync_static_tables`；新增 `ResultStats::refresh_static_tables`（`pub(crate)`）与 `ResultRecorder::refresh_static_tables`（pub）：只按信号指纹刷新 `StaticTables`，不追加样本、不推进 `steps`，首次观察前不建表；`observe` 保持首建/重建原行为。
- GUI `WorkerCore::apply_control` 成功路径按锁序 sim→recorder 刷新；`result_snapshot` 读快照前再按指纹刷新；失败不刷新、保留旧表。
- 新增 `paused_signal_timing_change_refreshes_snapshot_without_recording`：暂停态推进 2.0 s 后改节点 1 相位 1 的 20→30 s，不步进即见周期 50（节点 3 保持 40）；周期图末点与周期 CSV 标签均为 50s；轨迹/队列行数、`steps`、`stop_times`、`exit_records` 不变；0 秒失败控制后仍保持 50。
- GUI 398→399 passed；主库 +1 刷新契约测试（lib 1132→1133）；提交 `73672a3`；变更量 +146/−8。

**否证与口径**
- 修前必红：T-1100 模式表测试在旧实现红（PhyMac 读错 `vsl_latched`，left true / right false），无目标/交付生效测试红（区内交付后公开 `latched=false`）；T-1101 新测试在旧实现红（节点 1 周期 left `Some(40)` / right `Some(50)`）。
- 反例覆盖：三模式两表反向；无目标/显式目标/区外/区内；暂停态改配时成功/失败、未改路口、无新样本；图表与周期 CSV 同源。
- 验证：main lib 1133 passed；GUI 399 passed；Python unittest 155 passed；`python scripts/doc_sync.py --check` 通过；收尾 `python tools/gate.py --full`：**14/14 PASS**（tests passed 1141 = lib 1133 + main 7 + traj_diag 1；warnings 0；G1 `447232A8…0EAB` / 89,437,420 B 不变；proto_smoke 211/211；corpora 7/7；bands 7 项进带；LS_* 42；deps 空；api_surface PASS）。

**code-review 后收口（`review-271`，固定点 `264ef3b..907ca3b`）**
- 四轴评审（13/13 文件覆盖）无 Critical；Recommended 与 Nit 已处理：`VslVehicleState.latched` 公开字段文档对齐三模式口径；ADR/wiki 去掉与 REPORT ④ 重复的 300 s 数值改为指针；`ResultRecorder::refresh_static_tables`/`ResultStats` 返回与首建契约、`apply_control` 成功刷新与 `result_snapshot` 派生表缓存副作用文档化；新增 `refresh_static_tables_requires_existing_table_and_does_not_record` 钉住首次观察前不建表/不记账/不推进步数（lib 1132→1133）。
- 残留非阻断架构项：`ResultRecorder::stats()` 等公开读面自身不刷新、派生表一致性排序契约仍在宿主调用点 → 落 `TECH_DEBT.md` TD-334（中，📝 待立项）。

## 批次 270 第四批（2026-12-26）—— 消费 TD-330 ~ TD-333：完善界面反馈与恢复

基线 `48b6681`；提交 `0ae209e`（T-1096）/ `a77b9bd`（T-1097）/ `2571101`（T-1098）/ `93cabc5`（T-1099）。

**T-1096 实现**
- `EditorSession::diff_lines` 补齐路段类型（`type_id`）、上游节点（`up_node_id`）、下游节点（`down_node_id`）与车道方向（`direction`）、`laFunction`（`la_function`）的差异行；保存预览与写回同源，未改动不产生虚假差异。
- 新增逐字段测试（每字段单独修改：预览行 = `diff_lines`、确认前不改磁盘、取消保存不改磁盘且保留草稿、确认保存后 XML 与模型回读一致、保存后 diff 清空）；GUI 393→394。

**T-1097 实现**
- `resolve_close(Discard)` 的 `HidePanel` 分支处理 `reload()` 结果：重载失败返回 `None`（不宣告放弃成功）、保留会话草稿与差异/已落盘旧快照，并写入显式错误 `放弃修改失败：无法重新载入 <path>：<err>`；正常放弃仍重载回磁盘基线并清旧快照。
- 新增测试模拟源文件移走：失败后仍脏、草稿与差异完整、快照文件保留；源文件恢复后正常放弃、清快照、重开无旧草稿；GUI 394→395。

**T-1098 实现**
- `RunnerHandle::spawn` 返回 `Result`；`start_launch` 在线程创建失败时经 `fail_start` 落到 `Failed` 终态并保存 `detail`/`last_error`，不留下永久 `Queued`，可立即重试；`poll` 检测事件通道在终态前 `Disconnected` 时同样落到 `Failed` 并给可诊断消息（正常终态事件优先，不误报）。
- 新增测试：注入线程创建失败后状态/错误/无产物且可重试成功；Queued 空通道与 Running 后断连均诊断失败并可重试；既有 Done/Cancel 测试继续通过；GUI 395→397。

**T-1099 实现**
- `ExperimentConfig::validate_in` 仅在需求模式校验交互种子（非空 + 合法默认集合）；场景模式（`train-base-d7-i7` 等自带种子）允许清空或残留表单交互种子，`plan_json_in` 继续不写 `seeds`/`demands` 字段；普通需求模式仍拒绝空种子。
- 新增测试覆盖场景模式空种子校验与 `build_launch` 计划不含 `seeds`、残留非法表单种子被忽略、需求模式空种子报错；GUI 397→398。

**否证与口径**
- 反例覆盖：五个遗漏字段逐一修改/取消/保存、源文件移走后放弃修改、线程创建失败、终态前断连（Queued/Running）、场景模式空/残留种子与需求模式空种子。
- 验证：主库 lib 1130 + main 7 + traj_diag 1 全绿；GUI 398 passed；`tests/test_acceptance_metrics.py` 4 passed。
- 收尾 `python tools/gate.py --full`：**14/14 PASS**（代码/测试收尾提交 `78dd4c9`；随后仅文档收尾）：tests 1138（lib 1130 + main 7 + traj_diag 1）、warnings 0、G1 `447232A8…0EAB` / 89,437,420 B 不变、proto_smoke 211/211、corpora 7/7、bands 7 项进带、LS_* 42、deps 空、api_surface PASS。T-1095 收尾补 `src/sim/view/tests.rs` 的 `instance_id` ignored 声明（`78dd4c9`）。

## 批次 270 第三批（2026-12-26）—— 消费 TD-325 ~ TD-329：补齐边界行为

基线 `7e57fd5`；提交 `8f7375f`（T-1091）/ `b21f876`（T-1092）/ `6809f2c`（T-1093）/ `13b2fa9`（T-1094）/ `875a2d6`（T-1095）。

**T-1091 实现**
- `tools/r5_accept.py::metrics` 不再先把 `inject_edge1` 舍入三位；`verdict` 直接按原始值判带，新增 `format_value` 仅在展示时对 `inject_edge1` 舍入三位。`tools/band_selfcheck.py` 改用 `format_value`。
- `tests/test_acceptance_metrics.py` 新增 2042/2043 辆边界 2 条（共 4 条）；真实 `runs/orig_sock_highM/traj.csv` 自检仍 7 项全 OK（带不变）。

**T-1092 实现**
- `result_api` 新增 `ExportReceipt { files, failures }` 与 `export_results_with_receipt`：与 socket 写盘共用 `write_result_file_result`，逐项独立容错；`SimRound::export_results_with_receipt` 走同一把 recorder 锁。
- GUI `WorkerCore::export_results` 改用回执（删除目录差集 `result_file_names`/`before/after`），只列本次成功写成的路径并附 `failures`；`WorkerEvent::ExportResult` 增 `failures` 字段，`ResultsPanel::set_export_result` 展示「新增/未新增文件 · 失败 N 项：原因」。socket `showSimulationResult` 写盘失败仍逐字回成功串（R1）。
- 测试：主库 +2（`export_receipt_lists_only_files_written_this_call_and_reports_write_failure` 覆盖创建后写失败残件/部分成功/并发新增无关 CSV；`export_receipt_reports_failure_while_socket_keeps_r1_success_text` 覆盖 R1 与回执）；GUI 391→393（回执失败提示 + 源码门禁禁止目录差集）；`results_panel`/`app` 回执断言同步。

**T-1093 实现**
- `legacy_api` 的 `afterSequence` 解析不再把负值静默落到 0：负整数/负小数与超过末序号均回原版游标错误；0、末序号、已淘汰区间分别按契约返回（淘汰区间仍标 `truncated` 并返回可用记录）。
- 新增测试覆盖 `-1/-2/-1.5`、`11`（末序号 10）、非数值、`0`、`10`、`2`（已淘汰区间）；lib 1127→1128。

**T-1094 实现**
- `WirelessMacControl`（`phy_mac`）与 `WirelessControl`（`phy`）各增 `last_event_time`，按 `CommClock.currentTime` 语义在派发到达事件时更新（alive 丢弃也更新；M2 取已到期事件最大到达时刻），无事件为 0.0，`reset()` 重建清零。
- `Simulator::protocol_last_event_time` 供 BSM 响应使用：`phy_mac`/`phy` 取通信事件时钟，`ideal` 无独立事件时钟沿用交通时刻。新增 PhyMac 双时钟测试（无事件 0.0 vs 交通 5.0；30 步后事件时钟按 `current_time+dt` 窗口推进并与交通时刻错开；重启后回 0.0）；lib 1128→1129。

**T-1095 实现**
- `Vehicle` 增出生递增的 `instance_id`（`Simulator` 发号、`reset()` 清零）；M2 下行 `PendingVsl` 记录广播时的 `receiver_instance`，到达时先比对当前同 id 车辆实例，不匹配即丢弃（不写逐车状态也不改车型共享上限）；M3 既有节点 generation alive 守卫不变。
- 新增 dt=0.0001 s 测试：v1 退出后立即用同 id 重投（独立车型 4），旧指令不命中新车且车型 4 上限不被污染，存活 v2 仍收到 60 km/h；lib 1129→1130。

**否证与口径**
- 反例覆盖：2042/2043 辆注入率、创建后写失败/空残件/并发无关 CSV、负游标与超末序号、PhyMac 无事件/已有事件/重启双时钟、dt=0.0001 s 下车 id 立即复用。
- 验证：主库 lib 1130 + main 7 + traj_diag 1 全绿；GUI 393 passed；`tests/test_acceptance_metrics.py` 4 passed；Python 全量与 G1/corpora 由收尾 `gate --full` 复核。本批 `src/sim.rs` 增车辆实例发号器字段（默认轨迹路径未改），G1 仍以收尾门禁逐字节结果为准。

## 批次 270 第二批（2026-12-26）—— 消费 TD-320 ~ TD-324：保障实验与训练结果可信

基线 `ca94851`；提交 `a183ff9`（T-1086）/ `4693887`（T-1087）/ `dfee9f3`（T-1088）/ `9af45ee`（T-1089）/ `4bd73dc`（T-1090）。

**T-1086 实现**
- `tools/r5_accept.py::verdict` 拒绝缺失、NaN、±inf（仅有限且带内判 ✓）；`tools/band_selfcheck.py` 缺值行改为 `[FAIL]` 并纳入退出码 1。新增 `tests/test_acceptance_metrics.py` 3 条测试（非有限/缺值逐项 `[FAIL]`、正常原版仍通过）；真实 `runs/orig_sock_highM/traj.csv` 自检仍 7 项全 OK。

**T-1087 实现**
- `ExperimentConfig` 以 `net_path_in(base_dir)` 把相对路网路径按 GUI 进程目录解析为绝对路径；`validate_in`/`plan_json_in` 共用该路径，计划 JSON 写绝对 `net_path`，子进程切到仓库根后 `sweep.py` 读取同一份字节。GUI 测试 +1（390→391）覆盖两工作目录同名异内容；`tests/test_vsl_sweep.py` +1 验证绝对 `net_path` 按字节复制为 `current.xml`。

**T-1088 实现**
- `StaticTables` 增信号构型指纹（FNV-1a 覆盖相位表/名称/状态/时长/灯色/周期）；`observe` 每步比对，运行期改时长或灯色后重建表，通行能力/周期/灯色归属立即更新，未变路口保持原值。
- 跨配时变更的历史分桶规则：静态表按最新构型重建，周期桶/图表/CSV 用最新周期重算整个 `[0, time)` 历史（不保留旧周期边界）；原始 `exit_time`/`stop_times` 样本不改写。测试 +2（lib 1121→1123），修前 2 条红。

**T-1089 实现**
- 删除 `MAX_BSM_PER_RESPONSE = 2000` 截断，`getRsuReceivedBsms` 单次返回 `bsms_after` 的全部可用未读并把 `nextSequence` 推进到最新；`truncated` 仍只表示缓存淘汰。测试 +1（lib 1123→1124）覆盖 1999/2000/2001 条、游标不重放与淘汰区间。

**T-1090 实现**
- BSM `attributes` 缺失/null/空列表均返回全 11 字段；显式列表只投影指定字段；非字符串成员返回 `attributes中包含非字符串类型`，未知属性返回 `未知BSM属性：{a}`（逐成员顺序），非列表返回 `attributes不是列表类型`。测试 +1（lib 1124→1125）。

**否证与口径**
- 反例覆盖：NaN/±inf/缺值、两个工作目录同名异内容路网、运行期改配时与灯色（含未变路口）、2001 条 BSM 与淘汰区间、null/非字符串/未知属性的 `attributes`。
- 验证：主库 lib 1125 + main 7 + traj_diag 1 全绿；GUI 391 passed；Python 全量测试由收尾门禁覆盖。本批不触碰 `src/sim.rs` 默认轨迹路径，G1 由收尾 `gate --full` 复核。

## 批次 270 第一批（2026-12-26）—— 消费 TD-317 / TD-318 / TD-319：防文件丢失

基线 `fe3214b`；提交 `ebea3e6`（T-1083）/ `b405104`（T-1084）/ `eb96226`（T-1085）。`src/sim.rs` 零 diff，G1 仍逐字节一致，默认轨迹不受影响。

**T-1083 实现**
- `EditorSession` 新增 `source_hash`：打开/保存/另存/恢复时记录当前模型所基于的路网文件指纹；`persist_to` 写这份已记录的指纹，不再在写盘瞬间重读磁盘。
- `EditorSession::ensure_source_unchanged` 在 `save` 前重算磁盘指纹，不一致或读不到即拒绝原地保存并保留草稿/历史，可 `save_as_to` 另存；恢复侧沿用旧指纹比对，外部修改后一律 `Discarded`。
- 新增 2 条 GUI 测试（388→390）：快照前、快照后外部修改分别断言恢复拒绝、原地保存拒绝且磁盘保持外部新版、草稿能另存并切换后续保存基线；修前 2 条均红（旧实现把新版指纹配给旧快照/直接覆盖）。ADR-19 指纹语义同步修订。

**T-1084 实现**
- `network_doc` 新增 `create_temp_sibling`（`<文件名>.<tag>.<pid>.<序号>.tmp`，`create_new` 独占创建）与 `save_temp_for_validation`；`save_to` 改用独占临时文件；`save_and_validate` 的校验副本也走隔离名并只清理本轮临时文件。
- 新增主库测试 `save_and_validate_preserves_preexisting_sibling_tmp_files`（lib 1119→1120）：预置 `a.xml.tmp` / `a.xml.validate.tmp` 两份哨兵，成功、连接器引用校验失败、目标被目录占住写回失败三条路径均保留哨兵原字节且目标不变；修前成功路径即消耗哨兵变红。

**T-1085 实现**
- 删除 `MAX_NAME_BUMP` 有界让位与「检查存在→`File::create`」两步路径；新增 `create_fresh_result_file` 从基准毫秒戳起逐号 `create_new` 原子占位，`AlreadyExists` 只让位不截断、不回落固定名；`write_result_file_from` 抽出写入错误串 helper，R1 仍由命令层吞错返回成功串。
- 新增 `occupied_t_to_t_plus_1000_never_overwrites_old_files`（占满 t..t+1000 旧字节不变、新产物落 t+1001）、`concurrent_writers_get_distinct_files_and_keep_old_contents`（8 写者争用同一基准毫秒各自独占且内容归属正确）；Windows 锁句柄写失败用例改为直达 `write_result_text`（lib 1120→1121）。修前占满窗口回落到 t+1000 截断旧文件、并发写者内容互串均红。

**否证与口径**
- 反例覆盖：外部修改在快照前/后、t..t+1000 占满、8 并发写者、锁定句柄写失败；R1 的创建失败路径由既有 `unwritable_target_still_returns_success_and_recovers_afterwards` 覆盖，协议入口与语料门禁见收尾 `gate --full`。
- 变更量：T-1083 `+150/−7`；T-1084 `+170/−37`（机械 14，人写 193）；T-1085 `+194/−438`（机械 12，人写 620；`-w` 后 608），三票均在 1000 人写行上限内。

**验证**
- 主库 `cargo test --release --locked`：lib 1121 + main 7 + traj_diag 1 全绿；GUI `cargo test --release --locked --manifest-path gui/Cargo.toml`：390 passed。
- 收尾 `python tools/gate.py --full`：14/14 PASS（build 0 warning、G1 `447232A8…` / 89,437,420 B、proto_smoke 211/211、corpora 7/7、bands 7 项进带）。

## 批次 270（2026-12-26）—— 0.3.1 工程评审分批立项

基线 `f2a7027`。按用户要求把 17 项评审发现逐项立项。优先保护已有文件，再处理实验可信度、边界行为与界面恢复。原始证据和转票关系见 `TECH_DEBT.md`，排期与验收条件见 `TO-TICKETS.md`。批次 267 处置记录原样迁至 `devlog/2026-12-private-history-2.md`。

**否证清单**：核对漏项、重号、错配、暂停票状态和归档原文。仅登记任务，不改变 ADR-11 验收口径，不把静态推断记为实测或修复。无代码变更量预估。

## 批次 269（2026-12-26）—— 裁决 TD-313 / TD-314（不立项关闭）

基线 `62d857b`（批次 268 收尾后）；无工单（决策批次，不立项）。消费 `TECH_DEBT.md` TD-313 / TD-314 候选区两条弱债务，结论均为 **❌ 不立项**，关闭理由入 `TECH_DEBT.md` 复核关闭表。

**TD-313（快照开销实测）**
- 临时探针（未入库；`git diff --exit-code -- gui/src/road_editor.rs` 机械核对已还原）对 `EditorSession::snapshot()` 做黑盒循环计时：小夹具 `snapshot_all_tables_xml` 5000 次 470.95 ms ≈ **94.2 µs/次**；真实 `runs/highM_decoded.xml` 500 次 140.51 ms ≈ **0.28 ms/次**。
- 判读：拖拽 move 事件级快照成本 <0.3 ms，不构成瓶颈；混合帧「Frame 后 Immediate」只 1 步撤销是既有行为且被既有测试特征化，拆开属行为变更需另立功能票 → 关闭（不立项）。

**TD-314（并发窗口复核）**
- `src/server.rs::accept_loop` 为串行接受循环（一次只服务一个连接，阻塞处理后才 accept 下一个）；`gui/src/controller.rs::WorkerCore` 由单个 worker 线程顺序处理命令 ⇒ 现有两宿主均无并发 reset/step 交错窗口。
- 在 `src/sim_round.rs` 模块文档 I5 后补「宿主串行前提」一条（服务端单连接循环 + GUI 单 worker；未来并发宿主须将 reset 的两锁操作并入同一临界区）→ 关闭（不立项）。

**收尾**：`TECH_DEBT.md` 候选区清空（0 项，保留表头）；复核关闭表新增 TD-313/TD-314 两行；`src/sim_round.rs` 仅增文档行（`doc_sync --write` 重算 `src_size`）。

## 批次 268（2026-12-26）—— 消费 TD-315 + TD-316：SimRound 小项收口 + 信号灯色反向映射 owner

基线 `f94d363`（立项；消费 `TECH_DEBT.md` TD-315 / TD-316，弱）；提交 `d2b579e`（T-1081）/ `bf1cf46`（T-1082）/ `50e7551`（评审修复：导出路径注释对齐）。

**预检召回**：沿用同 session 已读 persona 与 2 条经验笔记（`不变量护栏下沉模块受保护写`、`变异实验的还原必须由机械判据确认`）；本批无需新召回（无新增缺 summary 笔记）。技术债预检消费 TD-315/TD-316；活跃工单 T-1064/T-1058 ⏸ 不认领。先搜开源：仓内收敛无新增依赖。证据 `.scratch/batch268-td315-316/`（`preflight.md`、`CONSENSUS.md`、`spec.md`、`issues/`、`evidence/`）。

**T-1081 实现**
- `src/sim_round.rs`：I5 增补 `with_sim`/`with_recorder` 不可重入（同线程持锁再嵌套会自锁；持 sim 守卫只能嵌套 `with_recorder`）；方法文档同步。A6 不扫清单增加 `gui/src/bench.rs`（基准工具直接持裸 `Simulator`，非回合宿主）。
- `sim_mut`/`recorder_mut` 从公开 API 移出 → `#[cfg(test)] fn`（私有直借，仅本文件单测使用）；`gui/src/controller.rs` `#[cfg(test)]` 访问器改闭包式 `with_sim_for_test`/`with_recorder_for_test`（委托 `with_sim`/`with_recorder`），`gui/src/controller/tests.rs` 44 处调用机械迁移（`with_sim_for_test(|sim| sim.insert_external_vehicle(...))`、`with_recorder_for_test(|r| r.method())`）；行为不变。
- `src/result_api.rs` 新增 `pub(crate) fn show_simulation_result_output(recorder, dir) -> String`（复用 `show_simulation_result` handler）；`SimRound::export_results(&self, dir) -> String` 改调用它（去掉不可达 `Option::None` 分支）；`gui/src/controller.rs` 删除不可达 `"请求失败：未实现 showSimulationResult"` 回落后备。
- 新增源码门禁 `direct_borrow_accessors_are_test_only`：断言 `sim_mut`/`recorder_mut` 定义前一行是 `#[cfg(test)]`、非 `pub`，且 `sim_round.rs`/`gui/src/controller.rs`/`server_state.rs` 生产段无 `.sim_mut(`/`.recorder_mut(` 调用。
- **T-1081 验证**：`cargo test --release` = lib 1117→1118 + main 7 + traj_diag 1；GUI 386 passed（迁移后不变）；`python scripts/api_surface_check.py --base d2b579e^ --head d2b579e` = `[OK]`（旧侧 25 / 新侧 24，移除或改签名 3 项均已用 `API-SURFACE: SimRound::sim_mut, SimRound::recorder_mut, SimRound::export_results` 声明）；定向突变 2 条红证（M1 去掉 `sim_mut` 的 `#[cfg(test)]` → `direct_borrow_accessors_are_test_only` 红；M2 `export_results` 返回 `String::new()` → `export_results_writes_files...` 红 `left "" right "显示仿真结果成功"`），均复原重跑通过。

**T-1082 实现**
- `src/signal.rs`：`impl Light` 新增 `pub fn from_display_name(name: &str) -> Option<Light>`（`[Red, Yellow, Green].into_iter().find(|l| l.display_name() == name)`，显示名唯一 owner，无第二份字面量）+ 单测 `light_from_display_name_round_trips_and_rejects_unknown`。
- `gui/src/signals.rs`：`light_color(&str)` 改 `match Light::from_display_name(light) { Some(Red) => LIGHT_RED, Some(Yellow) => LIGHT_YELLOW, Some(Green) => LIGHT_GREEN, None => LIGHT_UNKNOWN }`；签名、`LIGHT_*` RGB 与未知回退不变；测试 `light_color_follows_light_display_names`。
- `gui/src/road_editor.rs`：`phase_state_preview` 移除 `conn.link_index > 0` 上游过滤依赖，循环内 `link.checked_sub(1).and_then(|v| usize::try_from(v).ok())` 显式守卫跳过非正/越界，注释写明；新增测试 `phase_state_preview_skips_nonpositive_links_with_explicit_guard`（linkIndex 0/-1/1/2，输出 `[(1,"green"),(2,"red")]`）。
- **T-1082 验证**：`cargo test --release` = lib 1118→1119；GUI 386→388（+2 新测试）；定向突变 2 条红证（M1 `from_display_name` 候选列表删 Yellow/Green → 新 lib 测试红 `yellow ... left None right Some(Yellow)`；M2 `light_color` Red 分支映射到 `LIGHT_GREEN` → GUI 测试红 `left #4C_D9_64_FF right #FF_52_52_FF`），均复原重跑通过。

**变更量**
- T-1081：`+165/−96`（机械 14 = `CODE_WIKI.md` 3/3 + `wiki/test-list.md` 4/4；人写 +158/−89 = 247）；符合预估 +180/−90（偏差在文档机械行）。
- T-1082：`+96/−15`（机械 12 = `CODE_WIKI.md` 2/2 + `wiki/test-list.md` 4/4；人写 +90/−9 = 99）；符合预估 +90/−40。
- 评审修复 `50e7551`：`+9/−7` 注释/文档标记对齐（无行为改动）。`src/sim.rs` 零 diff（SHA256 `58471914…C71A`）；`Cargo.*` 零 diff。

**收尾验收**（实现 HEAD `bf1cf46`；评审修复 `50e7551`；证据 `.scratch/batch268-td315-316/evidence/`）
- 独立四轴 review **需修 Recommended**（仅 4 处过时文档注释：`src/sim_round.rs` I4/A4、`gui/src/controller.rs` 两处仍写 `dispatch("showSimulationResult")`，实际已走 `show_simulation_result_output` 同一 handler）→ 已在 `50e7551` 修复（改 4 处措辞 + `doc_sync --write` 重算 `src_size`），复审确认文档与实现一致；无 Critical、行为/测试/门禁无缺陷。
- 主树全量：`cargo test --release` = lib 1119 + main 7 + traj_diag 1；`cargo test --manifest-path gui/Cargo.toml --release` = 388 passed；GUI release 构建仅既有 1 条 `SignalTimingRow` 提示；`gui_smoke_check.py` 真实窗口通过（`ok: true`）。
- `python tools/gate.py --full` = **14/14 PASS**（HEAD `bf1cf46`）：tests 1127（lib 1119 + main 7 + 1）、warnings 0、G1 `447232A8…0EAB` / 89,437,420 B 不变、proto_smoke 211/211、corpora 7/7、LS_* 42、deps 空、api_surface PASS、churn（本提交）+96/−15。
- 债务处置：TD-315 / TD-316 消费完毕（T-1081/T-1082 入 TO-TICKETS 批次 268 归档；TECH_DEBT 处置记录新增 268 节并滚动 266 节至 `devlog/2026-12-private-history-2.md`）；候选区仅余 TD-313 / TD-314（待批次 269 裁决）。

## 批次 267（2026-12-26）—— 消费 TD-312：C3 写入网关残余（表族键类型化 + 行级草稿差分对账）

基线 `a617a0b`（立项；消费 `TECH_DEBT.md` TD-312，中，批次 263 期末四轴 Architecture 残余）；提交 `8f0dd5a`（T-1079）/ `ee084ee`（T-1080）/ 收尾见 `git log --grep T-1080`。

**预检召回**：知识库 persona 已读（固定约束：一票一 commit、数字只写一处、`src/sim.rs` 零 diff、中文 Conventional Commits）；精读经验 2 条——`不变量护栏下沉模块受保护写`（一致性守卫放被调用方受保护路径，本批把行级草稿字段对账下沉到网关/类型）、`变异实验的还原必须由机械判据确认`（还原后 `git diff --exit-code` + 刷新 mtime，再跑全量）。无新增缺 summary 笔记。技术债预检消费 TD-312；活跃工单仅 T-1064/T-1058（⏸ 不认领）。先搜开源：仓内私有类型/宏收敛，无新增依赖/现成轮子 → 自建。证据 `.scratch/batch267-td312/`（`preflight.md`、`CONSENSUS.md`、`spec.md`、`issues/`、`evidence/`）。

**T-1079 实现**
- `snapshot_families!` 生成 `TableFamily`（15 变体，与声明同源）+ `#[cfg(test)] ALL/name` + 内部 `from_name`；`CommitPolicy::DirectOverwrite(&'static [TableFamily])`、`DraftRefresh::Families(&'static [TableFamily])`、`refresh_family_drafts(&[TableFamily])`、`refresh_topology_drafts(&[TableFamily])`。
- 生产 3 处（`remove_rsu`/`remove_trunk_line`/`import_signal_timing_xml_from_path`）与测试 2 处调用改 `TableFamily::rsu/trunk_line/signal_timings`；字符串切片族名不再能传入。
- **T-1079 测试**（GUI 380→382）：`table_family_all_matches_declaration_order`（A1，15 族声明序）、`typed_family_refresh_rebuilds_only_listed_family_and_keeps_pending_raw_text`（A2，单族 refresh 只重建列出族、空集不触碰、其它族 pending 原文保留）；定向突变 1 条（`refresh_family_drafts` 条件改 `if true`）红证并复原。

**T-1080 实现**
- `draft_row!` 加 `@patch` 臂 + `patch_changed(before, after)`：仅模型 DTO 实际变化字段用 `@read` 新值覆盖，未变化字段保留原文（支持 `field => dto` 别名）。
- `snapshot_families!` 加 `@reconcile`（Vec/Option/Vec+children）臂与 `EditorSession::reconcile_changed_rows(before, changed)`：仅处理 `changed.families` 中的族；长度减少跳过（删除由调用方按索引 remove 对齐）、长度增加按旧长度前缀对账（尾行由调用方 push）；行 `parse()==新模型` 整行跳过；否则仅回写变化字段；嵌套子行同规则。
- `CommitPolicy`：`DirectNone` 拆为 `DirectRows`（直写 + 网关按模型前后差分对账行级草稿）与 `DirectNoDraft`（直写、不触碰任何草稿表）；`commit_model` 穷举 match 增第 4 轴 `reconcile`；提交用 `std::mem::replace(&mut self.model, next)` 取旧模型（守卫失败仍在替换前返回 ⇒ 失败原子性）；源码门禁 `self.model =` 现仅 `restore` 1 处。
- 28 写入点迁移：`DirectRows` 15 个（宏 CRUD 5、marker 2、pick 2、car/static route 6）；`DirectNoDraft` 3 个（`remove_selected_connector`/`generate_node_connectors`/`toggle_emergency`）；其余 `SaveBackfill`/`ApplyLanes`/`ApplyNone`×2/`Topology`×3/`DirectOverwrite`×3 不变。
- 删除手工字段镜像：marker 两处行/子行赋值；`update_car_route` 静态子行 `car_route_no` 循环；`pick_car_route_endpoint` volume 手工循环（新子行改取模型新行 `from_edit`）。保留行级 push/remove 对齐、`new_static.car_route_no` 与 `car_route_pick_parent` 跟随（非草稿表状态）。
- 显式行为差异 **D1**：`pick_car_route_endpoint` 追加静态路径时，模型重分配后既有兄弟行模型值未变（旧 50 → 新 50）而其草稿 volume 处于 pending 时，保留 pending 原文（旧实现无条件写回 redistributed 字符串）；模型值实际变化的字段照旧回写（与手工镜像语义一致）。B3 测试固定。
- **T-1080 测试**（GUI 382→386）：`direct_rows_reconcile_patches_only_changed_fields_and_preserves_raw_text`（B1）、`update_car_route_cascade_mirrors_children_without_manual_loop`（B2）、`direct_rows_reconcile_bounds_append_and_remove_alignment`（B3，含列表/静态追加删除对齐、pick volume 更新与 D1 保留）、`direct_no_draft_policy_preserves_existing_connector_and_emergency_behavior`（B4）；既有 380 测试全绿（含 11580/11792/11657/11850、v1 会话、源码门禁）。
- 定向突变 3 条全红并复原：M1 `commit_model if reconcile` → `if false`（B1 红：子行父编号 "4" vs "7"）；M2 `@patch` 条件 → `if true`（B1 红：原文 "66" vs "0100"）；M3 嵌套臂 `new_parents.len() >= old_parents.len()` → `>`（B2 红：子行父编号 "4" vs "7"）。初版 M3 误改通用 Vec 臂未触发目标测试，识别为测试选择偏差后改到实际被测路径。

**变更量**
- T-1079：`+106/−11` = 117（人写同）；超预估 `+106/−11` vs `+120/−60`（删除侧因实现比预估短）。
- T-1080：`git show --numstat --format= ee084ee` = `+422/−77`（`-w` +405/−60；机械 0、搬移 0 ⇒ 人写 +405/−60 = 465 ≤ 1000）；对应票面预估 +300/−190：实测新增 1.41× / 删除 0.41×。原因：新增 4 条 B 测试约 +150 生产约 +250；删除侧删除手工镜像后净删 77。
- 批次合计（两个实现提交）人写逻辑行约 582 ≤ 1000；`src/sim.rs` 零 diff（SHA256 `58471914…C71A`）；`Cargo.toml`/`Cargo.lock` 零 diff。

**收尾验收**（HEAD `ee084ee`；证据 `.scratch/batch267-td312/evidence/`）
- 独立四轴 review **通过（无需继续修改）**（`.scratch/batch267-td312/evidence/review_267.md`；无 Critical/Recommended；非阻断观察：`pick` 取模型末行的不可达错误分支若未来模型变更会破坏原子性、`changed.families` 字符串与 `TableFamily` 两套表示可后续统一）。
- 主树全量：`cargo test --release` = lib 1117 + main 7 + traj_diag 1 全绿；`cargo test --manifest-path gui/Cargo.toml --release` = **386 passed**；GUI release 构建 1 条既有 `SignalTimingRow` 提示；`gui_smoke_check.py` 真实窗口通过（`ok: true`）。
- `python tools/gate.py --full` = **14/14 PASS**（HEAD `ee084ee`）：tests 1125（lib 1117 + main 7 + 1）、warnings 0、G1 `447232A8…0EAB` / 89,437,420 B 不变、proto_smoke 211/211、corpora 7/7、LS_* 42、deps 空、api_surface PASS、churn +405/−60 = 465。
- 债务处置：TD-312 消费完毕（T-1079/T-1080 入 TO-TICKETS 批次 267 归档；TECH_DEBT 处置记录新增 267 节并滚动 265 节至 `devlog/2026-12-private-history-2.md`）；候选区仅余 TD-313/314/315/316。

## 批次 266（2026-12-26）—— phaseState 灯色映射单一 owner（`signal` Light）

基线 `11675fe`（立项 T-1078；架构审查 C6 / TD-311）；提交见 `git log --grep T-1078`。

**T-1078 实现**
- `src/signal.rs`：`light_of_char(ch: char) -> Option<Light>` 改 `pub`（函数体逐字不动：R/Y/G → Red/Yellow/Green，其余 → None）；新增 `impl Light { pub fn display_name(self) -> &'static str }`（Red/Yellow/Green → red/yellow/green）+ 中文 `///` 契约文档；`apply_state` 校验与 `phase_light` 构建零改动。
- `src/sim/view.rs`：`LinkLightView.light` 的三臂 match 改为 `light.display_name().to_string()`（输出字符串逐字不变，schema/顺序不变）。
- `gui/src/road_editor.rs`：`phase_state_light(state, link_index) -> Option<&'static str>` 保留签名，改为 `phase_state_light_kind(state, link_index).map(Light::display_name)`；新增 `pub(crate) fn phase_state_light_kind(state, link_index) -> Option<Light>` 委托 `liikesim_rs::signal::light_of_char`（`link_index <= 0`/越界/未识别字符 → None）；`phase_state_preview` 保持升序去重、越界跳过、输出逐字不变（串内未识别字符仍按既有口径列为 `"off"`）。
  - 基线事实校正：CONSENSUS §2/§4 记 `phase_state_light` 对非法字符返回 None，但基线代码实际是 `Some(match ch { … _ => "off" })`（既有测试 `phase_state_preview_maps_sorted_link_index_to_lights` 钉住 `(2, "off")`）。按 D3 把 `phase_state_light` 收敛为 `light_of_char(ch).map(Light::display_name)`（非法字符 → None）后，由 `phase_state_preview` 对串内未识别字符显式保留 `"off"`，使预览/UI 文本与既有测试逐字保持。
- `gui/src/road_editor/ui.rs`：两处 RGB match 合并为唯一 `fn light_color(light: Option<Light>) -> egui::Color32`（Green (70,210,120) / Yellow (240,200,60) / Red (235,80,80) / None → GRAY）；预览列表与灯头表共用该 helper（灯头表 `相位{}:{}` 用 `kind.map(Light::display_name).unwrap_or("off")`，文本与 `"off"`/GRAY 语义逐字不变）。
- **T-1078 测试**（主库 lib 1114 → 1117，+3；GUI 378 → 380，+2）：`signal_light_of_char_maps_rgb_and_rejects_other_chars`（A1）、`light_display_name_is_red_yellow_green`（A2）、`view_light_names_come_from_display_name`（A3，`GYR` 三色全覆 + 逐灯位与 `display_name` 交叉核对）、`gui_phase_state_light_matches_signal_mapping`（A4，G/Y/R/非法/小写、link_index 0/负/`i32::MIN`/越界/`i32::MAX`、空串/宽字符；与 `light_of_char` 一致）、`light_color_maps_all_lights_and_gray_for_none`（A5）；既有 `phase_state_preview_maps_sorted_link_index_to_lights` 与 signal/view 既有测试全绿。
- **T-1078 验证**：`cargo test --release` = lib 1117 + main 7 + traj_diag 1 全绿；`cargo test --manifest-path gui/Cargo.toml --release` = 380 passed；`cargo build --release` 0 warning、GUI 构建仅既有 `SignalTimingRow` 1 条；定向突变 3 条全红并复原（`light_of_char` G→Red：A1/A3/A4 红；`display_name` Yellow→amber：A2/A3/A4 红；GUI `phase_state_light_kind` 绕回本地错误 match：A4 + 既有预览测试红）；`src/sim.rs` 零 diff（SHA256 `58471914…C71A`）；`python scripts/doc_sync.py --check` 通过；`gate.py --full --only g1,corpora` = G1 `447232A8…0EAB` / 89,437,420 B + 语料 7/7；`proto_smoke` 211/211；证据 `.scratch/arch-deepen-20261226/c6/evidence/T-1078.md`。
- **变更量**：实测 `+236/−43`（`-w` 同；机械 15 = `CODE_WIKI.md` +3/−3 与 `wiki/test-list.md` +5/−4 的 `doc_sync --write` 标记；`color-moved=blocks` 搬移 0 ⇒ 人写 `+228/−36 = 264 ≤ 1000`）。超预估：`+228/−36` 实测 vs `+150/−80` 预估（新增 1.52× / 删除 0.45×），原因：5 条新测试（A1–A5 含极值/宽字符/交叉核对约 150 行）占新增大头，生产收敛约 +70/−29；删除侧因 GUI 两处 match 改短后仅 −36。

**收尾验收**（HEAD `d0c4f1a`；证据 `.scratch/arch-deepen-20261226/c6/evidence/`；编排 `.scratch/arch-deepen-20261226/c6/orchestration.md`）
- 期末四轴 review **通过（无需继续修改）**；无 Critical/Recommended；声明偏差核实：基线 `phase_state_light` 未知字符旧为 `Some("off")`（CONSENSUS 事实描述有误），新实现 `None`；`phase_state_preview` 显式保留 `"off"`、越界跳过，`phase_state_preview` 输出/UI 文本/RGB/`unwrap_or("off")` 逐字不变，`phase_state_light` 唯一调用方已补偿 ⇒ 外部行为等价；`apply_state` 状态机零改动。
- 主树全量：`cargo test --release` = lib 1117 + main 7 + traj_diag 1；`cargo test --manifest-path gui/Cargo.toml --release` = 380 passed；GUI release 构建干净（1 条既有 `SignalTimingRow` 提示）；`gui_smoke_check.py` 真实窗口通过（`ok: true`）。
- `python tools/gate.py --full` = **14/14 PASS**（HEAD `d0c4f1a`）：tests 1125（lib 1117 + main 7 + 1）、warnings 0、G1 `447232A8…0EAB` / 89,437,420 B 不变、proto_smoke 211/211、corpora 7/7、LS_* 42、deps 空、api_surface 0、churn 262（HEAD=d0c4f1a）。
- 债务处置：TD-311 消费完毕（T-1078 已入 TO-TICKETS 批次 266 归档；TECH_DEBT 处置记录新增 266 节并滚动 264 节至 `devlog/2026-12-private-history-2.md`）；期末 Architecture 观察（`gui/src/signals.rs::light_color` 仍按 `"red"/"yellow"/"green"` 字面匹配 `LinkLightView.light`，显示名改动会静默落入未知色）记候选 **TD-316**。

## 归档与历史指针

> 2026-12-21 至 2026-12-25 批次 229 的预检召回记要、旧 `## 索引` 表与历史滚动横幅、`## 维护` 各节（2026-12-24 架构审查 / 文档体量整理 / 2026-12-22 期末架构审查 / 2026-12-21 CI 逻辑修复与复核 / 全库检查与大清扫 / 2026-12-19 取消不做 GUI 定位）、以及〈附录：`LS_*` 开关登记历史〉已**逐字迁入** `devlog/2026-12-private-history.md`（原节逐字搬移、编号不变）；批次 231 与其预检召回于批次 232 收尾逐字滚动追加至同卷。
> 2026-12-26 批次 266 收尾滚动：批次 265–232 逐字迁入 `devlog/2026-12-batches265-232.md`（原节逐字搬移、编号不变）。
> 现行区只保留文件头、最新批 269、268、267、266 与其预检记要；历史检索入口 = `devlog/INDEX.md` 与归档卷。
