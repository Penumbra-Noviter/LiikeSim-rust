# DEV_LOG —— liikesim-rs 开发记录

## 批次 315（2026-12-29）—— `phy_mac` 热路径优化（T-1180）与 TD-338 剩余开关退役（T-1181）

基线 `e7082ea`（本批开始前工作树除外部 `README.md`/`research/roadmap-0.5-to-1.0.md` 改动外无本仓改动）。本批改 `src/sim` 无线热路径与速度链/配置/统计；不改默认标定与 `Cargo.toml`/`Cargo.lock`；G1 `447232A8…AB920EAB` / 89,437,420 B 未变。

**T-1180（`0582b09`，性能优化）**　优化仅落 `phy_mac` 热路径且保持语义/确定性/RNG 顺序/默认 `ideal` 不变：`ShadowingCache` 节点名内化整数 id + FNV 哈希、`compute_noise_power`/`on_rx_end`/`update_all_nav`/`perform_send_frame` 拆分借用直接遍历活跃传输/有序节点表免除逐事件 `Vec`/`Arc`/`String` 克隆、节点表 FNV 哈希 + 有序 id 向量、事件 `node_id` 改 `Arc<str>`、`MacFrame.payload` 改 `Option<Arc<AppContent>>`、事件队列 `BTreeMap` 改 `BinaryHeap`（同 `(time, order)` 总序）、`active_min_end` 跳过空扫描、热路径内联与 `PL(d0)`/`noise_floor_mw` 缓存。复测 `m5_perf.py`（`runs/wireless_m5/perf_opt/`）：`phy_mac` 30/300/600/3600 s 墙钟 0.307→0.104 / 12.262→3.179 / 25.931→6.856 / **1256.952→343.210 s**（2.94–3.86×；3600 s 峰值 63.0→55.5 MB）；12 格 `attempts/accepted/accept_rate/mean_delay/stats/bins` 与优化前逐项相同；300 s 同机 CPU 8.95→3.07 s；30/300 s `wireless_probe` 标准输出逐行相同。3600 s 已低于预注册 600 s 边界，但仍约 `ideal` 33×，继续定位高成本研究模式。文档：`benchmarks/wireless/REPORT.md` T-1180 节、ADR-42 补充、`research/wireless-gap-2026-12-24.md`、`research/alignment-roadmap-2026-12-25.md`、`PROJECT_REFERENCE.md` §5.12。

**T-1181（`dd34e2f`，TD-338 收口）**　退役 `LS_CONN_GAP`（`conn_entry_clear` 字段/`CONN_ENTRY_CLEAR`/速度链 ⑦ 站 `cap_conn_admission`/`conn_blocked`/`conn_adm_sub_tenth`/`conn_tail_progress` 改测试专用）、`LS_INIT_GAP_CONSISTENT`（`init_gap_consistent` 与 `demand.rs` 分支，保留默认 `gap_extra=0`）、`LS_MAND_STOP`（`enable_mandatory_stop` 与 `lane_change.rs` 硬停车分支）；`SimStats` 字段 35→33，速度链 ⓪–⑥ 七站。`wiki/{switches,constraints,modules,debugging}.md`、`CODE_WIKI.md` §6、`tools/gate.py` `LS_SWITCH_COUNT` 39→36 与 `SELF_CASES`、`tools/test_name_exceptions.json`（3 条删除测试合并声明）、`reference/known-differences-1-20.md`、`PROJECT_REFERENCE.md`、`TECH_DEBT.md`（候选区清空、TD-338 移入复核关闭）同步；`doc_sync --write` 刷新 `src_size`/`test_list`/`env_switch_count` 标记。提交含 `API-SURFACE: conn_entry_clear, enable_mandatory_stop, init_gap_consistent, conn_blocked, conn_adm_sub_tenth, cap_conn_admission`。

**验证**　`cargo test --release --locked`：**1160 passed / 1 ignored / 0 failed**（1132 lib + 7 main + 10/10/1；删 3 条开关专项测试）；`python -m unittest discover -s tests -q` 317 tests OK (skipped=4)；`python tools/gate.py --full --jobs 4`（HEAD `dd34e2f`）**15/15 PASS**：warnings 0、test_names OK（3 merged）、doc_sync OK、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 零 diff、churn 702、api_surface OK。**剩余**：活跃表仅 T-1058（暂停）；本批未动暂停项；工作区外部 `README.md` 改动与 `research/roadmap-0.5-to-1.0.md` 未纳入本批提交。

## 批次 314（2026-12-29）—— 无线 M5 验证执行（T-1177–T-1179 / ADR-42）

基线 `f1088e1`（工作树干净），全自动档。未改 `src/`、GUI、默认标定、`LS_*`、`Cargo.*`、既有 fixture；新增 benchmark 工具/测试与 `policy_runner --wireless-mode` 可选参数（默认 `None` 保持旧行为），结果落本机 `runs/wireless_m5/`、报告与结论入 `benchmarks/wireless/REPORT.md`。预注册冻结于 `benchmarks/wireless/M5_PREREGISTRATION.md`。

**工具（`14d24b4`）**　`m5_compare.py`（M5a：Java 独立重复 vs Rust 三模式分箱/时延；合法性检查非空、无缓存截断）；`m5_policy.py`（M5b：逐 (policy, mode) 调 `policy_runner.py --wireless-mode`，汇总观测缺失/动作分歧/奖励/出口）；`m5_perf.py`（M5c：每格新进程跑 `wireless_probe`，墙钟 + `psutil` 峰值内存 + 表汇总 + `phy_mac` stats）；`analysis.aggregate_rows` 共用；`tests/test_wireless_m5.py` 9 项（全量 Python 308→317）。`policy_runner` 配置新增 `wireless_mode` 字段，默认不传时环境与行为不变。

**M5a（T-1177）**　highM 300 s、10 m 箱、Java 3 次独立重复：attempts 157,161、received 20,412、合并接受率 0.129880、平均时延 4111.7 µs（单次运行 0.1292–0.1305，均 `truncated_any=0`、`delay>0.1 s`=0）；Rust `ideal` 0.523826/0 µs、`phy` 0.160310/312.1 µs、`phy_mac` 0.136063/4249.3 µs。`phy_mac` 0–120 m 逐箱差 −2.34…+2.23 pp（多数 ≤1 pp），合并接受率与平均时延最接近 Java；`phy` 在 20–70 m 偏高 4.6–14.8 pp。描述性结论，不宣称逐包等价。

**M5b（T-1178）**　canonical `networks/highM.xml`、3600 s（114 窗）、种子 7/7、client 42，6 单元全部 complete、`config.wireless_mode` 与请求一致。fixed 策略三模式 action 全为 5（0 分歧）、reward_sum 均 −658.488、出口 2903、停车 359；观测 missing_fraction 0 / 0.005848 / 0.019006（缺失仅在 `downstreamMeanSpeedMs` 4/13 窗），receivedBsm 887,674 / 318,705 / 245,916。feedback 策略三模式 action 序列也完全相同（0 分歧，action 0/1/2/3/4/5 = 82/1/1/1/1/28），但 reward_sum ideal −1228.058、phy −1081.251、phy_mac −1029.755，出口 2776 / 2809 / 2834，停车 655 / 579 / 562；missing_fraction 0 / 0.004386 / 0.021930（`downstreamMeanSpeedMs` 3/15 窗），receivedBsm 1,007,635 / 354,148 / 265,262。动作一致的条件下，闭环差异来自 VSL 下行送达/生效时机差异，不归因上行观测或策略动作；fixed 108 不约束故三项状态相同。

**M5c（T-1179）**　`phy_mac` 30/300/600/3600 s 墙钟 0.307/12.262/25.931/**1256.952 s**、峰值内存 6.14/8.73/11.60/62.98 MB；`ideal`/`phy` 3600 s 12.0/11.6 s（34.5/35.2 MB）。3600 s `phy_mac` `rx_sir_fail=32263439`、`nav_updates=56964723`、`defer_nav=578610307` 等；墙钟超预注册 600 s 边界 ⇒ 全回合 `phy_mac` 为高成本研究模式，另立 T-1180 优化票（未改仿真语义）；测量期间同机有 M5a/M5b 并发任务，供量级参考。

**文档（`e743a36`）**　`benchmarks/wireless/REPORT.md` 新增 M5a/M5b/M5c 节；ADR-42 追加执行补充；`research/wireless-gap-2026-12-24.md`、已知差异 #7、`research/alignment-roadmap-2026-12-25.md`、`PROJECT_REFERENCE.md` §5.12 同步。

**验证**　全量 Python `python -m unittest discover -s tests -q` **317 tests OK (skipped=4)**；`python tools/gate.py --full --jobs 4`（代码状态 `e743a36`）**15/15 PASS**：Rust 1163 passed/1 ignored、warnings 0、G1 `447232A8…AB920EAB` / 89,437,420 B 未变、proto 211/211、corpora 7/7、bands 7/7、switches 39、deps 零 diff、churn 109、api_surface OK；`doc_sync --check`、`doc_standards_check --check`、`pool_cleanup_check --check` 通过。**剩余**：T-1180 待立项后执行；TD-338 剩余 3 个次级删除候选未动；暂停票 T-1058 未动。

## 批次 313（2026-12-29）—— 无线 M4/M5 范围决策（T-1176 / ADR-42）

基线 `299a276`（工作树干净），全自动档。只出范围决策与证据文档，未改 `src/`、GUI、默认标定、`LS_*`、`Cargo.*`；OLSR 上界原型为临时改动，已还原（`git diff` 为空、已重编基线二进制核对）。

**源码核对**　`<RS>\decompiled` 全树 grep：`ApplicationLayer.sendUnicastMessage`（`ApplicationLayer.java:52`）与 `MAPMessage.sendMAPMessage`（`MAPMessage.java:85`）零调用方；`NetworkLayer.sendPacket`（唯一查路由）只被 `sendUnicastMessage` 调用；`StaticRoutingProtocol` 无 `new` 实例化；运行期 BSM/VSL 均为 `broadcastPacket`（`finalDest == null`）。`BSMMessage` 构造 ASN.1 对象但不调用 `encode`，帧长按固定模拟大小 214 字节（1872 bit，本实现已同值）；VSL 文本长度口径本实现 `vsl_frame_bits` 已同值。唯一实际动作是每节点 OLSR：`OLSRRoutingProtocol` 周期广播 HELLO 2 s、TC 1 s（双向邻居门控），`OlsrPayload` 载荷 0 字节 ⇒ 160 bit 广播 DATA 帧；邻居/路由表仅 GUI `SimulationPanel` 画线读取，socket/训练不读。

**上界实测**　临时原型给每个 OBU/RSU 从激活起无条件排 HELLO 2 s + TC 1 s（160 bit 广播，真实负载上界），highM 默认无线种子：30 s enqueued 2336→2761（+18.2%）、RSU BSM 接收 302→296（−1.99% 相对）；300 s enqueued 53527→62197（+16.2%）、接收 7267→7305（+0.52% 相对）；attempts 不变（2336/53409）。两时长符号相反、幅度 ≤2% 且含 RNG 流位移 ⇒ 无系统损失证据。同机 300 s Rust 三模式：ideal 0.524/0 μs、phy 0.1603/312 μs、phy_mac 0.1361/4249 μs；phy_mac 墙钟 30 s 0.165 s、300 s 6.97 s。

**决策（`fb63d45`）**　ADR-42：M4 收口为不实现（OLSR 路由表/MPR/邻居状态机、静态路由、单播/转发、MAP、ASN.1 编码、OLSR 控制帧）；`phy_mac` 帧长/字段口径无需改，默认 `ideal`、G1、`LS_*` 不变。M5 拆三项活跃工单（已录入）：T-1177 跨引擎对拍（Java vs Rust 三模式 highM 300 s 分箱与延迟）、T-1178 观测/策略/奖励影响、T-1179 性能基线与优化边界。证据落 `benchmarks/wireless/REPORT.md` 的 T-1176 节、`research/wireless-gap-2026-12-24.md`、已知差异 #7 与能力矩阵。

**验证**　`python tools/gate.py --full --jobs 4`（代码状态 `fb63d45`）**15/15 PASS**：build/warnings 0、Rust tests 1163 passed/1 ignored、python exit 0、G1 `447232A8…AB920EAB` / 89,437,420 B 未变、proto 211/211、corpora 7/7、bands 7/7、self_test OK、switches 39、deps 零 diff、churn 人写 +87/−6=93、api_surface OK；`doc_sync --check`、`doc_standards_check --check`、`pool_cleanup_check --check` 通过。**剩余**：T-1177–T-1179 未执行；TD-338 剩余 3 个次级删除候选开关未动；暂停票 T-1058 未动。

## 批次 312（2026-12-29）—— TD-338 清单执行（T-1175）

基线 `01b76eb`。按用户确认的逐项分类执行最小清理；未改默认标定与 `Cargo.*`。

**工具归档（`b7c8d10`）**　把 16 个历史诊断探针从 `tools/` 顶层移入 `tools/archive/`（保留脚本与 `README.md` 说明），同步更新文档路径引用与 `wiki/tools.md`；顶层脚本 62→46，`doc_sync --write` 刷新 `tools_count` 标记。保留 11 个有日常/口径/取证价值的探针（`m3_probe.py`、`m6_probe.py`、`runs_guard.py`、`verify_move.py`、`lane_band_profile.py`、`lc_matrix.py`、`lane_occupancy.py`、`dwell_decomp.py`、`accept_error.py`、`vsl_probe.py`、`entry_release.py`）。

**开关退役（`2a6bf3a`）**　删除 `LS_ENTRY_FREE_S`、`LS_CONN_HOLD`、`LS_CONN_HOLD_GAP` 的解析/字段/执行分支与对应 `SimStats::conn_hold_trigger`；`SimConfig` 删 `entry_free_s`、`conn_hold`、`conn_hold_gap`，`zipper.rs` 删 `conn_hold_hit`；速度链注释 ⓪–⑧ 九站更新为 ⓪–⑦ 八站。提交说明含 `API-SURFACE: conn_hold, conn_hold_gap, entry_free_s, conn_hold_hit, conn_hold_trigger`。`wiki/switches.md` / `CODE_WIKI.md` 删除对应登记，`gate.py` `LS_SWITCH_COUNT` 42→39 并同步 `SELF_CASES` 样本；`doc_sync --write` 刷新 `env_switch_count` 标记。次级删除候选 `LS_CONN_GAP` / `LS_INIT_GAP_CONSISTENT` / `LS_MAND_STOP` 本次保留待后续确认。

**验证**　`python tools/gate.py --full --jobs 4` **15/15 PASS**：build/warnings 0、Rust tests 1163 passed/1 ignored、python exit 0、G1 `447232A8…AB920EAB` / 89,437,420 B 未变、proto 211/211、corpora 7/7、bands 7/7、self_test OK、switches 39、deps 零 diff、churn 人写 182、api_surface OK；`doc_sync --check`、`doc_standards_check --check`、`pool_cleanup_check --check` 通过。

## 批次 311（2026-12-29）—— 架构审查候选 1/2 深模块抽取（T-1173–T-1174）

基线 `f951d05`。只改 Python 实验工具；未改 `src/`、GUI、默认标定、`LS_*`、`Cargo.*`。既有拥堵/跨引擎冻结 `inputs.json` 指纹涉及的 `run.py`、`sweep.py`、`observer.py` 等文件均保持原字节。

**T-1173（`4132456`）**　新增 `benchmarks/experiments/sealed_matrix.py`：`sealed_cell`（attempt-1/2 封条与一次重试、identity 校验、`failure.json` 保留）、`run_stage`（有序并发与输入漂移回调）、`freeze_json`（清单创建/校验）；新增 `tests/test_sealed_matrix.py` 5 项。已冻结的 `congestion/flow|flow120|capacity/run.py` 不改，后续拥堵式驱动复用该模块。

**T-1174（`b848308`）**　新增 `benchmarks/vsl/task_executor.py`：`TaskLaunch` / `execute_task` 统一 queued→running→validating→done/failed、`case.json`、server/client 环境分离、验证与 effective 落盘；`cross_engine.py::run_task` 改为适配器并保持原状态与失败语义；研究包清单补入 `task_executor.py`。新增 `tests/test_task_executor.py` 3 项，`tests/test_run_contract.py` 守护适配为检查 `task_executor.py` 使用 `rc.start_server`、`cross_engine.py` 委托 `te.execute_task`。

**验证**　全量 Python `python -m unittest discover -s tests -q`：308 tests OK（skipped=4）；`python tools/gate.py --full --jobs 4` 15/15 PASS（Rust tests 1163 passed/1 ignored、warnings 0、G1 `447232A8…AB920EAB` / 89,437,420 B 未变、proto 211/211、corpora 7/7、bands 7/7、`LS_*` 42、deps 零 diff、churn 人写 354、api_surface OK）。

## 批次 292（2026-12-28）—— 策略可辨识性小矩阵

预注册前应先拿同一开发输入走完所有臂的取数路径。固定臂行程观察器不产出客户端奖励。看过结果后用原种子改指标重跑仅能核对复现性，指标补测与新样本须分开报告。

## 批次 291（2026-12-28）—— 技术债折回消费 TD-341/342/343 与 TD-338/339 复核（T-1150–T-1153）

基线 `7368425`（工作树干净），全自动档；未改 `src/`、GUI、默认标定、`LS_*`、`Cargo.*`、预注册 JSON（v1–v4 字节未动）。预检：全量 Python 271 tests OK（skipped=3）；`doc_sync --check`、`doc_standards_check --check`、`pool_cleanup_check --check` 全 exit 0。

**T-1150（`74275ca`/`a067b2b`/`737dcb6`/`eb87dfb`，TD-341）**　`profile.py` 成为 `canonical_sha256`/`file_sha256`/`profile_payload`/`timing_payload` 单一 owner，`cli`/`report`/`analysis`/`server`/`observer` 复用（`observer` 缺失 exe 仍抛 `FileNotFoundError` 保持行为）；`metrics.py`/`analysis.py`/`report.py` 用 ruff（line-length=120）分段重排为多行，逐文件 AST 等价核对；`>1600` 字符单行归零（残余最长：metrics 746 字符 docstring、analysis 228、report 184），每 commit 人写变更量 667/612/503/822 ≤1000。

**T-1151（`5339a3d`/`49eb7f3`/`d37ccef`，TD-342）**　`metrics.py` 新增 `LedgerData`/`GateInputsData`/`RunMetricsResult` TypedDict 契约；`profile.demand_end_policy` 收敛 end_policy 解析（`analysis._check_g4` 调用）；`cli.py` 混合职责拆分：新增 `preregistration.py`（加载/快照/不变性）、`execution.py`（哈希/输入指纹/记录与 attempt/输出守卫/默认路径）、`formal.py`（任务规划/并发/续跑）、`smoke.py`（单单元入口），`cli.py` 583→156 行仅保留参数解析与分派（保留 `_load_preregistration`/`_observer_run_id`/`_profile_payload` 等测试别名）；`cli.run_observation` 注入点保持可 patch。每 commit 人写变更量 488/702/747 ≤1000。

**T-1152（`a521c2e`，TD-343）**　`preregistration.PREREG_ANCHORS` 登记 v1–v4 canonical SHA-256 外部冻结锚点（`load_preregistration`/`prereg_snapshot`/`resolve_prereg_snapshot`/G8 均校验；v4 改 `revision_log` 亦触发 G8 失败）；`load_profile` 默认切到当前 v4（v1/v2/v3 用显式 `preregistration_path`，测试同步）；`sample_dt` 必须等于 `tick_s`（不等报 `ProfileError`；指标契约按每 tick 采样）；jar/java 默认路径支持 `LIIKESIM_JAR`/`LIIKESIM_JAVA`/`JAVA_HOME` 并保留本机 fallback；`dev_prestudy_v2` 的 0.1 s zone 口径差异已在 `metrics.py`/`report.py` 注释与公式串注明（历史预研文件不改）。新增测试：v1–v4 锚点与篡改副本拒绝、默认 profile=v4、sample_dt 不等拒绝、路径环境变量覆盖。

**T-1153（技术债复核）**　TD-339（S10 内联测试拆分）复核不立项：四文件 top-level `mod tests` 8429/7195/2342/1894 行，现行 `gate.py` churn 口径按 `git show -w --numstat` 计搬移（纯搬移不再免计，T-1127），整段拆出即超 1000 行上限且无行为收益（已移入复核关闭表）。TD-338（S9 零引用 `tools/` 探针与判负/历史 `LS_*` 开关）仍需用户拍板论文/汇报复现取舍，保留候选区未动（审计 S9：27 个零引用探针、14 行判负/实验开关）。

**验证**　全量 `python -m unittest discover -s tests -p "test_*.py"` **274 tests OK (skipped=3)**；`python tools/gate.py --full`（代码 HEAD `a521c2e`）**15/15 PASS**：Rust 1163 passed/1 ignored、warnings 0、G1 `447232A8…AB920EAB` / 89,437,420 B 未变、proto 211/211、corpora 7/7、bands 7/7、LS_* 42、Cargo.* 零 diff、churn 165、api_surface OK；`doc_sync --check` / `doc_standards_check --check` / `pool_cleanup_check --check` 全 exit 0。

## 批次 290（2026-12-28）—— `ramp_merging` 预注册 v4（Java 独立重复 9→49）与正式矩阵 supported（T-1148–T-1149 / ADR-39）

用户指令：删除 `runs/v040_formal*/_jars/` 释放空间；继续把 v3 未分辨对 `(108,90)` 作为下一步（另立预注册/ADR）。用户未回答 n/λ 选择问题，按推荐默认执行（n=49、不启用 λ 对齐）并在预注册中披露。

**磁盘**　`safe-rm.sh -P` 删除 `runs/v040_formal` 与 `runs/v040_formal_v3` 的 `_jars` 子目录（各 4 份 282 MB jar，共约 2.2 GB）；v2 目录降至 588 MB、v3 降至 299 MB。v4 运行后同样删除 `runs/v040_formal_v4` 的 `_jars` 子目录（1.1 GB），v4 输出保留 1.3 GB。jar 均可用 `tools/make_port_variants.py` 按端口重建。

**T-1148（`344ebb3`，+1921/−580，15 files）**　v3 verdict=partial：Java n=9 时 `(108,90)` 在 `d_critical`/`d_high` unresolved（Welch 95% CI 含 0；Rust 3 种子同号），无 conflict。仅修订采样量：`preregistration_v4.json`（schema/version 4、ADR-39、`runs.java.repeat_labels` r1..r49、`n_per_cell` 49、`total_planned_runs` 468、G2/failure 文本；其余网络/时序/需求/臂/指标/门禁/判定与 v3 逐字段相同；披露已查看 v3 结果、不重选需求、不调参）、`dev_prestudy_v4.json`（样本量设计：按 v3 Java n=9 组内方差预测 `(108,90)` 的 `|z(n)|`，n=49 时三需求 7.03/4.04/2.23 均 >2.0，n=36 时 d_high 1.91 仍临界，n=64 时 2.55 但约 90 分钟；λ 对齐预研 27/27 runs 设 `LS_DEMAND_LAMBDA_2DP=1` 与 v3 记录 entered/exits/主指标/区均速完全一致 → 不启用）、`RAMP_CROSS_ENGINE_PLAN_V4.md`、ADR-39；CLI 默认 profile 切到 `ramp_merging-v4`（`v3`/`v2` 别名指向冻结文件；`load_profile` 默认仍 v1）；新增 `tests/test_ramp_v4_scenarios.py`（5 项）并更新 v3/CLI 测试；全量 Python 271 tests OK (skipped=3)。`reference/adr.md` 超 100 KB 硬顶 → 将 ADR-13–24 逐字分卷至 `reference/adr-13-24.md`（编号不变；ADR-13–24 无外链受影响），同步 `DOCUMENTATION_STANDARDS`/`PROJECT_REFERENCE`。会话期间另有外部 commit `757f391`（AGENTS/文档流程调整），非本批改动。

**T-1149（`421247b` 报告）**　运行前锚定 v4（规范化文件 SHA-256 `71405fb1…7ba4e`、canonical `b6c318df…41c9e`、git blob `27fec558…d4e4`，锚定于 HEAD `344ebb3`；`.scratch/v040-v4/T-1148-anchor.json`）。`python -m benchmarks.experiments.cli formal --out runs/v040_formal_v4 --confirm-formal --jobs 4 --port 7200`（默认 v4；共享 `_jars/` 4 份）运行 2026-12-28 01:04 → 02:33（+0800，约 89.5 分钟；Java 441 次），**469/469 任务一次通过**（469 attempts、0 失败/重跑、superseded 0；Rust 27 + G7 复跑 1、Java 441），运行后预注册哈希一致。**结果：verdict=`supported`**——G1–G8 全 True；`D_valid=[d_low,d_critical,d_high]` 无排除；三需求均 `direction_full_match`/`rank_full_match`；主指标三对 `(108,90)`、`(108,60)`、`(90,60)` 全需求 `match`（Java 95% CI 如 `d_low (108,90) [-1.040,-0.592]`、`d_critical [-1.668,-0.946]`、`d_high [-2.057,-1.099]`；无 conflict）。账本 468/469 期末清空；**1 条允许截断**：`java/d_high/fixed-60/r17` 期末剩 3 辆、末次出口 tick 2396（239.6 s）、entered 207=exits 204+3、per-edge `{1:115,2:207,3:204,4:92}`、conservation_ok=true，按 d_high `truncate_with_open_ledger` 开放账本校验，不构成 G4 失败；末次出口 tick 范围 1103..2396。描述性 AE 仍大（如 `d_critical/fixed-60` 5.5489 s/28.03%；`d_low/fixed-108` 0.4790 s/3.48%），不进入判定、不据此调参。报告 [benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V4.md](benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V4.md)。**边界**：`supported` 只表示三档固定限速方向/排序在两引擎一致，不是数值等价；`d_high×fixed-60` 已接近 240.1 s 窗末（239.6 s/剩 3 辆），后续如扩展实验需注意窗口余量。v3 报告保持 partial 历史记录。

**验证**　T-1148 后全量 Python 271 tests OK (skipped=3)；代码状态 HEAD `421247b` `python tools/gate.py --full` **15/15 PASS**（`.scratch/v040-v4/gate_full.log`；Rust 1163 passed/1 ignored、warnings 0、G1 `447232A8…AB920EAB` 89,437,420 B、proto 211/211、corpora 7/7、bands 7/7、LS_* 42、Cargo.* 零 diff、churn +616/−4、api_surface OK）；四受保护源码与 Cargo.* 哈希未变；归档 commit 后复核 doc_sync/doc_standards/pool_cleanup。**剩余**：活跃表仅暂停 T-1064/T-1058；TD-338/339/341–343 候选未动。

## 批次 289（2026-12-28）—— `ramp_merging` 预注册 v3（观测窗 240.1 s）与正式矩阵重跑（T-1146–T-1147 / ADR-38）

基线 `4c9fe7c`（工作树干净），全自动档；用户在方案选择中确认「延长观测窗至 240.1 s（推荐）」。四受保护源码与 `Cargo.*` 哈希全程不变；未改 `src/`、GUI、默认标定、`LS_*`；v1/v2 预注册与 v2 报告保持不改。

**T-1146（`24d6e78`，+1820/−30，17 files）**　v2 正式矩阵（T-1145）唯一失败是主需求 `d_critical`（200%，`require_empty`）在 `fixed-60` 期末未清空（Rust 3 种子各剩 5 辆、Java `r7` 剩 1 辆）；根因是临界档仅由 `fixed-108` 参考臂预研选出，未覆盖更低限速导致的更长行程/更低通行能力。用户选定仅延长观测窗：新增 `preregistration_v3.json`（180.1 s/1801 ticks/6×30 s 窗 → 240.1 s/2401 ticks/8×30 s 窗；每需求 `max_s/max_ticks` 同步；`zone_mean_speed_ms` 1.0 s 网格 `11..2401 step 10`（k=1..240）；需求档位 low=125/critical=200/high=225、派生哈希、三臂、种子/重复、主指标、G1–G8 门禁结构与判定规则沿用 v2，不重选不调参；`timing_revision`/`revision_log` 披露已查看 v2 结果）与 `RAMP_CROSS_ENGINE_PLAN_V3.md`、`dev_prestudy_v3.json`、ADR-38。代码泛化：`metrics.py` 的 zone 1.0 s 网格按 profile `observation_end_tick` 推导（标签 `11..{obs_end} step 10`），`report.py` 指标公式串同步，CLI 默认 profile 切到 v3（`v2` 别名指向冻结 v2；`load_profile` 默认 v1 未动）。Rust-only 可行性预研（先于正式运行）：9 格默认种子 + `d_critical×fixed-60` 种子 7/17 共 11 次全部 valid、账本闭合、`remaining_end=0`；`d_critical×fixed-60` 末次出口 tick 1891/1886/1898；9 格最大末次出口 tick 2009（`d_high×fixed-60`），距 2401 余量 392 ticks。新增 `tests/test_ramp_v3_scenarios.py`（6 项：v3 冻结哈希与校验、计划文档、预研可复算、默认 profile/v2 别名、zone 网格泛化、v3 合成矩阵门禁与篡改）；更新 analysis 测试 micro-grid 标签与 live smoke profile。全量 Python 266 tests OK (skipped=3)；真实 v3 smoke exit 0（G1/G3/G4/G6/G8=True，单 run 预期 G2/G5/G7=False）。TD-343 部分消费：zone 网格硬编码与 CLI 默认 v2 已解决，其余留候选。

**T-1147（`e53ae82` 报告）**　运行前锚定 v3（规范化文件 SHA-256 `0379e4bf…889b7`、canonical JSON `7a7d564a…a77ba`、git blob `076d90dc…a28a0`，锚定于 HEAD `24d6e78`；`.scratch/v040-v3/T-1146-anchor.json`）。`python -m benchmarks.experiments.cli formal --out runs/v040_formal_v3 --confirm-formal --jobs 4 --port 7200`（默认 v3 profile；共享 `_jars/` 4 份约 1.1GB，无逐 attempt jar）运行 2026-12-27 23:42 → 2026-12-28 00:00（+0800），**109/109 任务一次通过**（109 attempts、0 失败/重跑、superseded 0；Rust 27 + G7 复跑 1、Java 81），运行后重读预注册哈希一致未改。**结果：verdict=partial**——G1–G8 全 True，`D_valid = [d_low, d_critical, d_high]` 无排除；账本 109/109 期末清空（`remaining_end=0`、无截断），末次出口 tick 范围 1140..2069（< 2401）。需求级：`d_low` direction/ranking 全匹配；`d_critical`、`d_high` 均 `direction_partial_match`/`rank_partial_match`（主指标 `(108,60)`、`(90,60)` 全需求 match；`(108,90)` 仅 `d_low` match，`d_critical`/`d_high` 为 unresolved——Java Welch 95% 区间含 0；无 conflict）。描述性 AE/Δ/相对 AE 见报告（如 `d_low/fixed-108` AE 0.5425 s / 3.96%，`d_critical/fixed-60` AE 4.7290 s / 22.93%）；不据此调参。报告 [benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V3.md](benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V3.md)；v2 报告与 invalid 结论保持历史记录。

**验证**　全量 Python 266 tests OK (skipped=3)；`python tools/gate.py --full`（代码状态 HEAD `e53ae82`）**15/15 PASS**（`.scratch/v040-v3/gate_full.log`；Rust 1163 passed/1 ignored、warnings 0、G1 `447232A8…AB920EAB` 89,437,420 B、proto 211/211、corpora 7/7、bands 7/7、LS_* 42、Cargo.* 零 diff、churn +257/−4、api_surface OK）。原始产物 `runs/v040_formal_v3/`（约 1.1GB，含 `_jars/` 4 份可重建）保留本机。**剩余**：活跃表仅暂停 T-1064/T-1058；TD-338/339/341–343 候选未动；v3 verdict=partial 的未分辨对（108/90）为证据边界，不重调参数。

## 批次 288（2026-12-27）—— T-1145 `ramp_merging` 跨引擎正式矩阵运行与报告定稿

用户授权运行，运行前人工锚定 v2 预注册（规范化文件 SHA-256 `eab4031c…77693`、canonical JSON `3d202404…329a`、git blob `ff18a87a…4e8b1`，锚定于 HEAD `78ae33d`；运行后重读一致、v2 未改）。本轮只改 `benchmarks/experiments/` 运行修订 + 报告/文档，不改 `src/`、默认标定、`LS_*`、`Cargo.*`；四受保护源码哈希未变。

**执行**　`python -m benchmarks.experiments.cli formal --out runs/v040_formal --confirm-formal --resume --jobs 4 --port 7200`。首轮 109 任务：93 valid / 16 Java 失败（5 路并行下 `start` 立即重试仍返回 `开启仿真失败：null`）→ `b7206cd` 修复：重试前等待 1.5 s（仍恰 1 次重试）、`metrics.compute_run_metrics` 去 O(n²) 列表包含（3.3 s→0.077 s，输出逐字段相同）、`--resume` 按预注册失败重跑规则对失败 cell 整单元（3 Rust + 9 Java）新 attempt。用户确认后删除 117 份逐 attempt 端口变体 jar（约 31GB，可由原始 jar 重建），`formal` 改为共享 `_jars/` 按端口复用（`ec1a0b4`）；共享路径相对导致第二轮 45 Java `Unable to access jarfile` → `cc01e15` 解析绝对路径。最终 **109/109 任务 valid**（Rust 27 + G7 复跑 1、Java 81；280 attempts，168 条旧/失败 attempt 保留为 superseded；G7 复跑与首跑逐位一致）。原始产物在 `runs/v040_formal/`（gitignore；manifest/report.json/metrics_by_run.csv/attempts），共享 `_jars/` 4 份。

**结果（如实，不调参）**　总体 **verdict = invalid**：G1/G2/G3/G5/G6/G7/G8 通过，**G4 失败**——主需求 `d_critical`（`require_empty`）在 `fixed-60` 期末未清空（Rust 3 种子均剩 5 辆，入口出口和 151/152/151 vs road3 147、road2 149；Java r7 剩 1 辆，159 vs 158）；`D_valid={d_low,d_high}`，`d_critical` 排除。按 v2 预注册 §5/§6：主需求任一 gate 失败 ⇒ invalid，不执行方向/排序分支；`d_low`/`d_high` 的描述性 `direction_partial_match`/`rank_partial_match` 不构成结论。根因：T-1142 临界档由 `fixed-108` 参考臂预研选出（200% 清空），未覆盖 `fixed-60` 限速降低导致行程变长/通行能力下降；本版冻结口径不改，后续若需可用结论须另立预注册版本。正式报告 [benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT.md](benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT.md)。

**验证**　`python -m unittest discover -s tests -p "test_*.py"` 260 tests OK (skipped=3)；最终 HEAD `python tools/gate.py --full` 15/15 PASS（`.scratch/v040-experiments/gate_full.log`；Rust 1163 passed/1 ignored、G1 `447232A8…AB920EAB` 89,437,420 B、proto 211/211、corpora 7/7、LS_* 42、Cargo.* 零 diff）。**剩余**：活跃表仅暂停 T-1064/T-1058；TD-338/339/341–343 候选未动；`.scratch/v040-experiments/` 与 `runs/v040_formal/` 保留本地证据。

## 批次 287（2026-12-27）—— V0.4.0 跨路网实验通用化实现（T-1140–T-1144）

基线 `05325ba`，全自动档 `/goal` 阶段目标 = 实现五票（T-1145 正式矩阵需用户另行授权，未运行）。四受保护源码与 Cargo 哈希全程不变（`src/sim.rs` `470FDE95…8D376`、`src/sim/demand.rs` `E2838057…1C7BAC`、`src/sim/vsl.rs` `7C90F47B…589712`、`src/halt.rs` `8449F717…3A5FCC78`；`Cargo.toml` `8EA0199F…97B65`、`Cargo.lock` `E036A51A…A2B49`）。预检：persona 与经验已读；活跃表 T-1140–T-1145 与暂停 T-1064/T-1058；TD-338/339 未动；pre-commit 本地 hook 在位；无新增依赖。

**执行**　五票按依赖串/并行交付（每票一个实现 commit + 合并；复核修订另 commit）：
- T-1140（`3bac3ac`，998 行；复核 `e877f43`）：新增 `benchmarks/experiments/{__init__,profile,demand}.py` 与 `tests/test_experiment_profile.py`；`ExperimentProfile` 从 v1 预注册 JSON 读取 ramp 值（highM 显式拒绝）；`metric_contract()` 三分级 14 项；`derive_demand`/`derive_variant_from_volumes` 只改两条 `carInput.volume`、100% 返回 canonical 字节、命中预注册条目时强制校验 volumes/wrapper/decoded 哈希。覆盖率 99.0%。
- T-1141（`7394d14`，885 行；复核 `0c238be`）：新增 `protocol.py`/`server.py`/`observer.py` 与 `tests/test_experiment_observer.py`；复用 `SocketSim`/`make_port_variants`；Java 首启败恰重试 1 次、`getEdgeIdList` 哨兵、端口变体/临时 CWD、停服 PID 树；`RunRecord` + `samples.jsonl`/`record.json`；输出目录拒绝仓库根/祖先。覆盖率 96.46%；live Rust/Java 单单元冒烟通过（Rust 44+25=69=69=69）。
- T-1142（`99bee9b`，636 行；行尾修订 `ceeb366`；日志 `ee327a4`）：Rust-only 固定网格 `[25..300]` 预研（`fixed-108`/default/180.1 s）；按规则选出 `low=125`/`critical=200`/`high=225`（remaining 0/0/2，账本闭合）；冻结 `preregistration_v2.json`（三需求哈希/`max_s=180.1`/`end_policy`：low/critical `require_empty`、high `truncate_with_open_ledger`）与 `dev_prestudy_v2.json`、`RAMP_CROSS_ENGINE_PLAN_V2.md`；v1 文件未改。预研中 `eligible` 谓词按工单账本补全并记 `protocol_amendments`（v2 `revision_log` 已补记）。
- T-1143（`4416dd8`，853 行；复核 `4e2e4c6`）：新增 `metrics.py`/`analysis.py`/`report.py` 与 `tests/test_experiment_analysis.py`；主判定/采样代理/Rust-only 指标与账本、G1–G8 门禁、Rust 同种子严格同号 + Java Welch 95% 区间、五分支判定与报告（AE 只描述、可比/不可比清单）；`zone_mean_speed_ms` 按预注册 1.0 s 网格（ticks 11..1801 step 10），`time_weighted_mean_speed_ms` 0.1 s 全样本。覆盖率 98.3%。
- T-1144（`ce5af50`，900 行；复核 `f0479a1`/`30a1bc4`）：新增 `cli.py` 与 `tests/test_experiment_cli.py`：`--mode smoke|formal`（兼容位置子命令）；smoke 一条命令产出 manifest/report/SMOKE_NOTICE；formal 需 `--confirm-formal`、先落盘输入指纹、拒绝覆盖、`--resume` 跳 valid/失败保留新 attempt/损坏 record 不锁死、运行前后预注册文件哈希不变性（变更则 verdict invalid + exit 1）；未进 `gate --full`；README/wiki 登记。覆盖率 93.8%。**正式矩阵未运行**（T-1145 等待用户授权）。

**审核与修订**　期末四轴 review（固定点 `05325ba`）判「需修 Critical」：2 个 Blocker——G1 把 v2 `primary=True` 派生需求误当 canonical、G4 对 `truncate_with_open_ledger` 仍查入口和==road3；另有 G8 字段校验不足、`zone_mean_speed_ms` 采样口径（0.1 s vs 冻结 1.0 s）、派生哈希未校验、CLI 损坏 record 锁死/输出目录守卫/停服静默、`--mode` 漂移等 Recommended。五项修订已合并并各补回归断言（真实 v2 109-run 合成矩阵 G1–G8 全 True、d_high 入 `D_valid`；损坏 record 恢复；G8 八类字段篡改红；`derive_*` 篡改拒绝）。复审确认 Blocker 清零，结论降为「需修 Recommended」；其 2 项（CLI `preregistration` 形参、运行期变更进报告 verdict）已由 `30a1bc4` 修复。剩余非阻断项落 TECH_DEBT 候选 TD-341–343。

**验证**　`python -m unittest discover -s tests -p "test_*.py"` **260 tests OK (skipped=3)**；`gate --fast` 5/5 PASS（Rust tests 1163 passed/0 failed/1 ignored，warnings 0，test_names/doc_sync 绿）；`gate --full` 15/15 PASS（见 `.scratch/v040-experiments/gate_full.log`）；真实 `python -m benchmarks.experiments.cli --mode smoke --out .scratch/v040-experiments/smoke_final` exit 0（record valid、exits 89、守恒、G1/G3/G4/G6/G8=True，G2/G5/G7=False 为单 run 预期，verdict invalid）；`formal --out …` 未带 `--confirm-formal` exit 2 且不建目录；仓库根无 `communication_log/`/`conf/`；无残留服务端口。`Cargo.toml`/`Cargo.lock` 零 diff；highM G1 逐字节不变。

**剩余**　T-1145（正式矩阵运行与报告定稿，须用户明确授权运行）留在活跃表；T-1064/T-1058 暂停未动；TD-338/339/341–343 候选未立项不动。工作树另有一处非本批的未提交 `.gitignore` 改动（未纳入本批 commit，未还原）。

## 批次 286（2026-12-27）—— V0.4.0 跨路网实验通用化方案修订与工单立项（T-1139）

基线 `a64da47`（工作树干净），全自动档，文档/路线图/任务池改动，不打包/不发布；未改仿真源码、默认标定、`Cargo.*`。预检：活跃表仅两张暂停票（T-1064/T-1058 未动）；`TECH_DEBT` 候选 TD-338/339 未动；沿用本会话已读 persona 与经验。

**执行**　`32205e5`（+160/−7，7 files）按上一轮 V0.4.0 审核建议落盘：新增 [ADR-37](reference/adr.md#adr-37)（profile 解耦、直连协议观测、指标三分级、场景/截断规则、一条命令与边界）和 [V0.4.0 路线图](research/v040-cross-network-experiment-roadmap-2026-12-27.md)（现状风险、模块/Profile 字段、指标契约、预注册 v2 规则、工单拆分）；`RAMP_CROSS_ENGINE_PLAN.md` 追加 §9 修订说明（v1 预注册 JSON 保持不变，v2 由 T-1142 冻结）；同步 ADR 索引/分卷范围至 ADR-37、README 下一步；`TO-TICKETS.md` 活跃表录入 **T-1140–T-1145**（T-1139 规划票本批归档）。

**审核结论落点**　① TD-340 设计已完成不重做；② highM `plan_defaults`/`cross_engine`/`compare_engines`/`trip_observe` 硬编码不动，新建 `benchmarks/experiments/`；③ 队列/入口等待/换道/停车/VSL 内部状态按「主判定 / 采样代理 / Rust-only 诊断」分级；④ ADR-35「期末空网」与高需求拥堵冲突，v2 必须冻结每变体 `max_s`/`end_policy` 并允许截断账本；⑤ 更新阶段退出条件与测试/运行预算。

**验证**　`doc_sync --check`、`doc_standards_check --check`（ADR 体量提示不阻断，未超 100 KB 硬顶）、`pool_cleanup --check` 全 exit 0；`python -m unittest discover -s tests -p "test_*.py"` 179 tests OK；最终 HEAD `gate --full` 15/15 PASS（见 `.scratch/batch286/gate_full.log`）。**剩余**：实现票 T-1140–T-1145 待后续执行；T-1145 需用户明确授权运行；TD-338/339 不动；本批未改默认标定与 G1。

## 批次 285（2026-12-27）—— 发行号单一来源与 crate 版本语义冻结（TD-337 / T-1138）

基线 `8ff8676`（工作树干净），全自动档，脚本 + 文档，不打包分发；四受保护仿真源码与四份 `Cargo.*` 哈希全程不变（`src/sim.rs` `470FDE95…8D376`、`src/sim/demand.rs` `E2838057…1C7BAC`、`src/sim/vsl.rs` `7C90F47B…589712`、`src/halt.rs` `8449F717…3A5FCC78`；`Cargo.toml` `8EA0199F…97B65`、`Cargo.lock` `E036A51A…A2B49`、`gui/Cargo.toml` `30ABBE05…EA5F5`、`gui/Cargo.lock` `ACC7EBE8…C9672`）。预检：活跃表仅两张暂停票（T-1064/T-1058 未动）；TD-337 显式立项为 T-1138。

**执行**　`c2ab962`（+56/−10，9 files；新增根 `VERSION` = `0.3.3`）按 ADR-36 决定「不迁移 Workspace、不改 Cargo」：发行号收敛到 `VERSION` 单一来源，`scripts/package_dist.ps1` / `scripts/package_gui_dist.ps1` 默认读取它并校验缺失/空白/换行，`-Version` 显式覆盖保留；crate 版本 0.1.0 保留为内部 crate 语义，GUI 横幅继续分列 `发行版 / crate / commit`。同步 `scripts/gui_dist_usage.md`、`reference/adr.md`（ADR-36）、`PROJECT_REFERENCE` §6、`DOCUMENTATION_STANDARDS` 分卷范围至 ADR-36、`wiki/file-tree.md`，并从 `TECH_DEBT.md` 移出 TD-337。

**事实与否证**　PowerShell 语法解析两脚本通过；headless 脚本临时夹具：默认 `VERSION` → 生成 `liikesim-rs-0.3.3-win64.zip`（exit 0），`-Version 9.9.9` → `liikesim-rs-9.9.9-win64.zip`（exit 0），缺失 `VERSION`、空白/0 字节 `VERSION`、显式 `-Version ''` 均 exit 1；`-Version a\..\..\x` 与 `../x` 因非法字符 exit 1；GUI 脚本以 `VERSION` + HEAD 注入重建横幅 `liikesim-gui 发行版 0.3.3 / crate 0.1.0 / commit 8ff8676`，`-SkipBuild` 默认打包 exit 0 并校验通过，`-Version 0.0.0` 因横幅不匹配 exit 1；测试备份还原 `dist/`。`target/release/liikesim-rs.exe` 无参首行实测 `liikesim-rs 0.3.3 — LiikeSim 原型`。

**审查修订**　四轴审查无 Blocker，提出 3 项应修：`reference/adr.md` 头注范围仍写 ADR-13–ADR-29 → 同步至 ADR-36；`src/main.rs` 无参横幅硬编码 `0.2.0` → 改为 `include_str!("../VERSION").trim()` 同名单一来源；`-Version` 只挡空值/换行 → 增加 `^[0-9A-Za-z][0-9A-Za-z._+-]*$` 字符集校验并修复 0 字节 `VERSION` 的 `$null.Trim()` 报错路径。两条脚本的重复解析逻辑作为判断项保留（两脚本声明相互独立）。

**验证**　`doc_sync --check`、`doc_standards_check --check`（ADR 体量提示不阻断）、`pool_cleanup --check` 全 exit 0；`python -m unittest discover -s tests -p "test_*.py"` 179 tests OK；`cargo test --release --locked` 全绿（1163 passed / 1 ignored）；最终 HEAD `gate.py --fast` 5 段 PASS、`gate.py --full` 15 段 PASS（见 `.scratch/batch285/gate_full.log`）。**剩余**：TD-338/339 候选不动；未改 `Cargo.toml`/`Cargo.lock`、默认仿真或打包产物。

## 批次 284（2026-12-27）—— `ramp_merging` 第二路网跨引擎验证方案与预注册（TD-340 / T-1137）

基线 `7a9c10a`（工作树干净），全自动档，文档/预注册改动，不打包/不发布；四受保护源文件哈希全程不变（`src/sim.rs` `470FDE95…8D376`、`src/sim/demand.rs` `E2838057…1C7BAC`、`src/sim/vsl.rs` `7C90F47B…589712`、`src/halt.rs` `8449F717…3A5FCC78`）。预检：persona 与 5 条相关经验已读；活跃表仅两张暂停票（T-1064/T-1058 未动）；TD-340 显式立项为 T-1137。四个设计问题询未获答复，按推荐项作明示假设（只设计/三档限速×三档需求/门禁+分类判定/直接 socket 驱动设计；见 ADR-35 与 `.scratch/batch284/preflight.md`）。

**执行**　`077348c`（+462/−5，7 files；未改 `src/`/GUI/`Cargo.*`）新增 ADR-35、[`benchmarks/model_validation/RAMP_CROSS_ENGINE_PLAN.md`](benchmarks/model_validation/RAMP_CROSS_ENGINE_PLAN.md) 与 [`ramp_cross_engine/preregistration.json`](benchmarks/model_validation/ramp_cross_engine/preregistration.json)：固定 ramp_merging 的观测口径（无预热、t=0.1 s 起控、观测 (0.1,180.1] 六窗、出口 road3、控制区=road2 全段+road1/4 末 100 m）、固定限速 108/90/60 × 需求 100%/75%/125%（100% 主）、Java n=9/Rust 3 种子、主指标=四路 `timeExitVehicleTravelTimeList` 之和÷road3 出口数、G1–G8 门禁与 `invalid/conflict/supported/partial/inconclusive` 穷尽判定、后续可分发小示例边界；同步 `PROJECT_REFERENCE` §6、`README`、`networks/README`、`TECH_DEBT`（移出 TD-340）。

**事实与否证**　复核默认无控 3600 s 轨迹 69 车、首 3.0 s/末 114.0 s；直连 Rust 实测 108/60：观测期末空网，四路出口 44+25=69=69=69，主指标 13.142/14.697 s，区均速 27.014/23.672 m/s；原版 Java 对 canonical 包装文件实测：首启 `开启仿真失败：null`、重试一次 `开启仿真成功` 且 `simulationStep` 成功（仅验证方案协议/输入表示/门禁在默认路径可满足，未跑正式矩阵）。定向证伪：README 加空引用 ⇒ `doc_sync --check` exit 1；候选区加非开放状态行 ⇒ `pool_cleanup --check` exit 1；复原后全绿。JSON 与 canonical 网络哈希/拓扑/需求交叉核对一致。

**审查修订**　四轴审查子智能体在 `077348c` 上发现 2 Blocker（失败样本规则与硬门禁冲突、网络输入字节表示未冻结）及 8 项 Recommended/Nit，已修订方案与预注册：统一失败样本规则（整单元重跑、旧失败标 superseded、不删单次样本）；冻结引擎输入为 canonical base64 包装字节；登记需求 λ 两位小数跨引擎差异并保持 Rust 默认开关不动；唯一化 `zone_mean_speed_ms` 采样/公式；排序/方向分类互斥与 `D_valid`（辅助需求失败只排除该需求）；端口变体 jar 的 SHA/verify 规则；tick 边界与 180.1 含端点；同步 `DOCUMENTATION_STANDARDS.md` ADR 范围至 ADR-35。

**验证**　`json.tool` 解析 OK；`doc_sync --check`、`doc_standards_check --check`（ADR 体量提示不阻断）、`pool_cleanup --check` 全 exit 0；`python -m unittest discover -s tests -p "test_*.py"` 179 tests OK；`python tools/gate.py --fast` 5 段 PASS（tests 1163 / 0 failed / 1 ignored）；最终 HEAD `gate.py --full` 15 段 PASS（见 `.scratch/batch284/gate_full.log`）。**剩余**：TD-337/338/339 候选不动；正式驱动/小示例/正式矩阵未实现、未运行，需后续授权/立项；本批未改默认标定。

## 批次 283（2026-12-27）—— README 阶段摘要（T-1136）

为便于重新接手项目，`58c0e05` 在 README 顶部概括已交付能力、验证边界和暂停事项，原有基准保留在下方。摘要随重要里程碑更新。

**验证与否证**　逐一检查摘要的 6 个链接及其中 2 个章节锚点，均可定位。对照候选池和活跃表，确认 TD-340 未立项、两张暂停票未变。文档同步、归档及规范检查通过。

## 批次 282（2026-12-27）—— 治理减负原则文档化与剩余候选登记（S1/S7 收尾）

基线 `ca4bcc7`（工作树干净），全自动档，文档/候选池改动，不打包/不发布；四受保护仿真源码文件哈希全程不变（`src/sim.rs` `470FDE95…8D376`、`src/sim/demand.rs` `E2838057…1C7BAC`、`src/sim/vsl.rs` `7C90F47B…589712`、`src/halt.rs` `8449F717…3A5FCC78`）。预检：persona 与 4 条相关经验已读；活跃表仅两张暂停票（T-1064/T-1058 未动），`TECH_DEBT` 候选 TD-337 未动。

**执行**　T-1135（`eb75776`，+10/−1，3 files，churn 11）：`AGENTS.md` §6 文本卫生行改「扫全部活跃文档与 `devlog/` 卷（`DocSync.docs()`）」（批次 281 改目录扫描后的措辞同步）；`DOCUMENTATION_STANDARDS.md` 新增 `### 2.7 治理减负原则（2026-12-27 S1/S7）`：门禁分层（G1/`proto_smoke`/corpora/bands + 构建测试 + `doc_sync`/`pool_cleanup`/`doc_standards`/`api_surface` 极薄检查）、暂停新增独立脚本检查器（须实测失败案例 + 用户批准，优先扩展现有判据/行为测试）、源码自扫冻结（不新增 `include_str!` 元测试，优先类型/可见性/行为测试，存量待等价替代后删）；`TECH_DEBT.md` 候选区追加 TD-338（S9 零引用探针与判负/历史 `LS_*` 开关去留需用户拍板）、TD-339（S10 四个超大单文件内联测试拆分）、TD-340（P2-1 `ramp_merging` 第二路网原版对照绝对误差/方向/策略排序与可分发小示例），TD-337 原位保留。

**Falsify**　临时把 TD-338 状态改 `✅ 已修` ⇒ `pool_cleanup --check` exit 1（非开放条目）；临时在 `DOCUMENTATION_STANDARDS.md` 加不存在路径反引号（scripts/ghost_checker.py）⇒ `doc_sync --check` exit 1；复原后 `git diff` 哈希一致、三道门禁全绿。证据 `.scratch/batch282/evidence/T-1135.md`。

**验证**　`python scripts/doc_sync.py --check`、`python scripts/doc_standards_check.py --check`、`python scripts/pool_cleanup_check.py --check --candidate-section "## 技术债候选区"` 全 exit 0（`reference/adr.md` 体量提示不阻断）；`python -m unittest discover -s tests -p "test_*.py"` 179 tests OK；`python tools/gate.py --fast` 5 段 PASS（warnings 0；Rust tests 1163 / failed 0 / ignored 1）；收尾 `python tools/gate.py --full` 在最终 HEAD 15/15 PASS（`.scratch/batch282/gate_full.log`）。未改仿真行为/验收带/开关/依赖；未触碰 GUI（沿用批次 276 GUI release/debug 各 407）。**剩余候选**：S9 需用户拍板（TD-338）、S10 低优先级（TD-339）、P2-1 需新实验设计/预注册（TD-340）、TD-337（Cargo 零 diff 下的版本双源决策）、暂停票 T-1064/T-1058 不动；P2-2 已由 T-1046 评估「暂不实现 native/batch，保留并行 runner」。

## 批次 281（2026-12-27）—— S2 `devlog/` 自动发现与归档规则收敛

基线 `ffdbb44`（工作树干净），全自动档，源码 + 文档，不打包/不发布；四个受保护仿真源码文件哈希全程不变（`src/sim.rs` `470FDE95…8D376`、`src/sim/demand.rs` `E2838057…1C7BAC`、`src/sim/vsl.rs` `7C90F47B…589712`、`src/halt.rs` `8449F717…3A5FCC78`）。预检：persona 与 4 条相关经验已读；活跃表仅两张暂停票（T-1064/T-1058 未动），`TECH_DEBT` 候选 TD-337 未动；本地 pre-commit 与 CI 在位；开源预检无可吸收轮子。

**执行**　T-1134（`e18f273`，+70/−140，4 files，churn 208）把 `scripts/doc_sync.py::DOCS` 收敛为 24 条活跃文档（根 8 + `reference/` 4 + `wiki/` 12，零 `devlog/` 条目），新增 `DocSync.docs()` 动态返回 `DOCS` + `sorted(root/devlog/*.md)`（本仓 85 份 = 24 活跃 + 61 卷），`check_refs` / `check_text_hygiene` / `check_symbol_refs` 改遍历 `self.docs()`，删除 `check_docs_coverage` 及调用；`tests/test_doc_sync.py` 删 2 旧测补 3 新测（`DOCS` 无 devlog / 新卷被扫描且悬空引用报红 / 缺活跃文档仍报 / `check_docs_coverage` 已移除），Python 测试 178→179；`DOCUMENTATION_STANDARDS.md` §一/§2.2/§2.5/§四同步为「活跃文档显式列举、`devlog/*.md` 目录扫描自动纳入、新卷只落 `devlog/` 并写 `devlog/INDEX.md`」，新增「不新建 `<5 KB` 微碎片归档卷（按大阶段/月合卷）」规则；修正 `devlog/2026-12-tickets-batch141.md` 卷头过期前提（2026-12-25 起已入 Git；正文未动）。

**Falsify**　临时在 `devlog/` 新增含悬空引用 `` `src/missing_probe.rs` `` 的探针卷 ⇒ `doc_sync --check` exit 1 并报该卷引用，移除后 exit 0；让 `docs()` 只返回 `DOCS` ⇒ 新测试 FAIL；临时恢复 `check_docs_coverage` 方法 ⇒ 新测试 FAIL；后两项复原后哈希逐字一致、重跑绿。证据 `.scratch/batch281/evidence/T-1134.md`。

**验证**　`python -m unittest discover -s tests -p "test_*.py"` 179 tests OK；`doc_sync --check` / `--self-test`（正例 1 + 变异 11）、`doc_standards --check`、`pool_cleanup --check`（单一模式）全 exit 0（`reference/adr.md` 体量提示不阻断）；`python tools/gate.py --fast` 5 段 PASS（warnings 0；Rust tests 1163 / failed 0 / ignored 1；test_names；doc_sync）；收尾 `python tools/gate.py --full` 在最终 HEAD 15/15 PASS（见 `.scratch/batch281/gate_full*.log`）。未触碰 GUI（沿用批次 276 GUI release/debug 各 407）；未改仿真行为、验收带、开关默认值或依赖。

## 批次 280（2026-12-27）—— 注释卫生门禁退役与注释瘦身（S6 + S1 子集）

基线 `e22f8a6`（工作树干净），全自动档，源码 + 文档，不打包/不发布。预检：persona 与 4 条相关经验已读；活跃表仅两张暂停票（T-1064/T-1058 未动），`TECH_DEBT` 候选 TD-337 未动；本地 pre-commit 与 CI 在位；开源预检无可吸收轮子。保护面：`src/sim.rs` 因纯注释变化 SHA256 `3893B217…75BCD9` → `470FDE95…8D376`（收尾复核），`src/sim/demand.rs` / `src/sim/vsl.rs` / `src/halt.rs` 全程保持 `E2838057…1C7BAC` / `7C90F47B…589712` / `8449F717…3A5FCC78`；默认轨迹 G1 最终以物理判据证逐字节不变。

**执行**　T-1132（`abc4b96`，+21/−294，9 files，churn 315）退役注释卫生基线门禁：`scripts/doc_sync.py` 删除 `comment_history*` / `_rust_comments` / `check_comment_hygiene` / `--print-comment-baseline` 与成功文案接线（−192 行），删注释卫生基线 JSON 文件，`tests/test_doc_sync.py` 删 2 旧测补 2 新测（未知旗标 exit 2、`check_comment_hygiene` 不存在）；`AGENTS.md` §4 第 5 条与 `DOCUMENTATION_STANDARDS.md` §2.6/§四 删门禁描述（注释写作规则保留）。删基线文件后 `doc_sync check_refs` 命中 4 个 devlog 历史卷的退役路径反引号引用；经 lead 裁定方案 A，最小修改 4 个历史卷仅去反引号加「（已退役）」，不改 `check_refs` 语义。T-1133（`78ed892`，+60/−142，4 files，churn 200/机械 6）注释瘦身：`tools/gate.py` 顶部删批次流水/旧 G1 哈希/LS 放开流水与历史实测数（保留常量为唯一权威语义与指针）；`src/sim/config.rs` 压缩自辩段、删 `DEV_LOG`/`TECH_DEBT`/批次/TD 指针（保留源码依据/标定/约束）；`src/sim.rs` 删过期扫描数与旧 `DEV_LOG` 节号指针改指 `PROJECT_REFERENCE.md` §3.1/§3.2；`doc_sync --write` 重算 `CODE_WIKI.md` 机械标记。

**Falsify**　T-1132：临时加回 `--print-comment-baseline` argparse 参数 / 加回 `check_comment_hygiene` 方法，对应新测试 FAIL（exit 1）；复原后哈希回原值、15 测 OK。T-1133：改错 `gate.py::G1_BYTES` 1 字节 ⇒ `doc_sync --check` exit 1（G1a 两端不一致）、`gate --only g1` exit 1；改错 `config.rs::DEFAULT_SIM_SEED` 尾数 ⇒ `cargo test --release` exit 101（2 条红）；复原刷 mtime 后逐字一致、重跑全绿；另有注释-only 脚本证明：去注释 token 逐字相同（`sim.rs`/`config.rs`）与 `gate.py` AST 相同（`.scratch/batch280/tmp/comment_only_proof.py`）。证据 `.scratch/batch280/evidence/T-1132.md`、`T-1133.md`。

**验证**　`cargo build --release` warning 0；`cargo test --release` 1163 passed / 0 failed / 1 ignored；`python -m unittest discover -s tests -p "test_*.py"` 178 tests OK；`doc_sync --check` / `doc_standards --check` / `pool_cleanup --check`（单一模式）全 exit 0（`reference/adr.md` 体量提示不阻断）；`python tools/gate.py --full` 在代码 HEAD `78ed892` **15/15 PASS**（warnings 0；tests 1163；test_names；doc_sync；python；g1 `447232A8…AB920EAB` / 89,437,420 B；proto_smoke 211/211；corpora 7/7；bands 7 项+指纹；self_test；switches 42；deps 空；churn 人写 +56/−138=194；api_surface 0）；日志 `.scratch/batch280/gate_full.log`。未触碰 GUI，沿用批次 276 GUI release/debug 各 407；未改仿真可执行行为/验收带/开关/依赖。

## 批次 279（2026-12-27）—— 记录收敛与清出单模式（S3 + S8b）

基线 `2c21c1b`（工作树干净），全自动档，源码 + 文档，不打包/不发布；四个受保护仿真源码文件哈希全程不变（`src/sim.rs` `3893B217…75BCD9`、`src/sim/demand.rs` `E2838057…1C7BAC`、`src/sim/vsl.rs` `7C90F47B…589712`、`src/halt.rs` `8449F717…3A5FCC78`）。预检：persona 与 4 条相关经验已读；活跃表仅两张暂停票（T-1064/T-1058 未动），`TECH_DEBT` 候选 TD-337 未动；本地 pre-commit 与 CI 均在位；开源预检无可吸收轮子。

**执行**　T-1130（`ae7ec43`，+476/−361，5 files，churn 837）把 `TO-TICKETS.md`「已完成归档」下 51 个完整节/折叠节共 359 行逐字迁入 `devlog/2026-12-tickets-batches278-141.md`，原地改为 `| 批次 | 票 | 标题 | commit |` 紧凑表（100 票行 + 3 折叠指针）；标题取首提交 subject、commit 取结果句首哈希；`devlog/INDEX.md` 与 `DOCS` 登记新卷；`DOCUMENTATION_STANDARDS.md` §一/§2.5/§2.6 写明每票一行归档与「每票结果只写 `DEV_LOG.md` 一处」。T-1131（`370e18d`，+78/−79，6 files，churn 153）把 `TECH_DEBT.md` 的 `## 技术债处置记录` 整节 37 行逐字迁入 `devlog/2026-12-techdebt-disposal-278-270.md`，删除该节并改清出机制为处置详情只写 `DEV_LOG.md`；`scripts/pool_cleanup_check.py` 收敛单一模式（删 `mode`/`_is_simplified`/legacy 分支，始终检查无处置台账节与无完整批次节；`_BATCH_SECTION_RE` 同时拦 `### 批次` 与 `### 20xx`；自检 8 组含两条新违规）；`DOCUMENTATION_STANDARDS.md` §一/§2.5/§四与 `README.md` 文档导航同步。

**Falsify**　T-1130：删归档卷一行 ⇒ 逐字校验失败；删紧凑表一票行 ⇒ 票标签覆盖断言失败；字节恢复后 `git diff --exit-code` 空、校验 exit 0。T-1131：插回 `## 技术债处置记录` ⇒ `pool_cleanup --check` exit 1；插 `### 批次 999` 或 `### 2026-12-27 残留` ⇒ exit 1（完整批次节）；`check_files(..., mode="simplified")` 抛 `TypeError`（参数已移除）；复原后 check exit 0。原始证据 `.scratch/batch279/evidence/T-1130.md`、`T-1131.md`。

**验证**　`cargo test --release` 1163 passed / 0 failed / 1 ignored；`python -m unittest discover -s tests -p "test_*.py"` 178 tests OK；`pool_cleanup --check`（单一模式，判定面新增两条命中）与 `--self-test`（8 组）、`doc_sync --check`、`doc_standards --check` 全 exit 0（`reference/adr.md` 体量提示不阻断）；`python tools/gate.py --full` 在代码 HEAD `370e18d` **15/15 PASS**（warnings 0；tests 1163；test_names；doc_sync；python；G1 `447232A8…AB920EAB` / 89,437,420 B；proto_smoke 211/211；corpora 7/7；bands 7 项+指纹；self_test；switches 42；deps 空；churn 人写 +76/−77=153；api_surface 0）；日志 `.scratch/batch279/gate_full.log`。未改仿真机理/验收带/开关/依赖；未触碰 GUI（沿用批次 276 GUI release/debug 各 407）。

## 批次 278（2026-12-27）—— S8a 化石清理 + TD-336 诊断 CLI 去重

基线 `a88a147`（工作树干净），全自动档，源码 + 文档，不打包/不发布；四个受保护仿真源码文件哈希全程不变（`src/sim.rs` `3893B217…75BCD9`、`src/sim/demand.rs` `E2838057…1C7BAC`、`src/sim/vsl.rs` `7C90F47B…589712`、`src/halt.rs` `8449F717…3A5FCC78`）。预检：persona 与 4 条相关经验（防漏项假绿 / 部分判定折 0 / 技术债前提过期 / 变异还原机械判据）已读；活跃表仅两张暂停票（T-1064/T-1058 未动），`TECH_DEBT` 候选 TD-336 本批显式立项、TD-337 不动；本地 pre-commit 与 CI 均在位；Python 无统一锁（既有降级项）；开源预检无可吸收轮子。

**执行**　T-1128（`72bb62a`，+85/−30，5 files）清除已退役兼容化石：`scripts/doc_sync.py` 删 `PRIVATE_DOCS` / `skip_private_docs` / `--skip-private-docs` 及三段兼容跳过分支（保留 `--skip-runs-refs`），`tools/gate.py` 删同名透传旗标，`scripts/doc_standards_check.py` 删模板遗留 `_KNOWN_EXTERNAL` 豁免；`DOCUMENTATION_STANDARDS.md` 门禁描述同步；`tests/test_doc_sync.py` 新增 5 例（未知旗标 exit 2、缺失 DOCS 文档三段报红、`runs/` 仅显式跳过、总表不存在路径引用报红、gate 拒绝旧旗标）。T-1129（`ce64b8b`，+222/−318，8 files，TD-336）新建 `src/bin/common/mod.rs` 单份承接 `parse_diag`/`sim_diag` 的命令行解析、退出码 0/1/2 分派、用法打印与路网加载/空路网拒绝；两二进制只留各自 `USAGE`、业务输出与专属测试，9 个同名共享测试合并为单份；`tools/test_name_baseline.json` 显式重锚（1570→1561，`test_name_diff` exit 0），`wiki/test-list.md`（1163→1154 独立测试函数，运行态仍 1163 passed）与 `CODE_WIKI.md`（src_size 77505→77395）由 `doc_sync --write` 重算；TO-TICKETS/TECH_DEBT 归档与 TD-336 处置同步。

**Falsify**　T-1128：临时复活 `_KNOWN_EXTERNAL` 豁免、`doc_sync`/`gate` 旧旗标、缺文档跳过分支、弱化 `runs/` 跳过条件等 6 项，对应测试全红；复原后 `git diff --exit-code` 空、重跑全绿。T-1129：共享 `parse_args` 放行多余参数 / 非法旗标退 0 / 空路网拒绝失效 3 项，对应测试全红；复原并刷 mtime 后 `cargo test --release --bin parse_diag --bin sim_diag` 10+10 绿。原始证据 `.scratch/batch278/evidence/T-1128.md`、`T-1129.md`。

**验证**　`cargo test --release` 1163 passed / 0 failed / 1 ignored（doctest）；`python -m unittest discover -s tests -p "test_*.py"` 178 tests OK；`doc_sync --check`、`doc_standards --check`/`--self-test`、`pool_cleanup --check` 全 exit 0（`reference/adr.md` 体量提示不阻断）；`python tools/gate.py --full` 在代码 HEAD `ce64b8b` **15/15 PASS**（warnings 0；tests 1163；test_names；doc_sync；python；G1 `447232A8…AB920EAB` / 89,437,420 B；proto_smoke 211/211；corpora 7/7；bands 7 项+指纹；self_test；switches 42；deps 空；churn 人写 +212/−310=522；api_surface 0）；日志 `.scratch/batch278/gate_full.log`。运行态冒烟：直接运行 release `parse_diag.exe networks\highM.xml`（解析成功，roads 5 / connectors 9 / car inputs 6 / RSU_1）与 `sim_diag.exe networks\highM.xml`（final t=50.0 vehicles=24）。未触碰 GUI，沿用批次 276 GUI release/debug 各 407；未改仿真机理、验收带、开关默认值或依赖。

## 批次 277（2026-12-27）—— S4/S5 门禁减负

基线 `4506f84`（工作树干净），全自动档，源码 + 文档，不打包/不发布；四个受保护仿真源码文件哈希全程不变（`src/sim.rs` `3893B217…75BCD9`、`src/sim/demand.rs` `E2838057…1C7BAC`、`src/sim/vsl.rs` `7C90F47B…589712`、`src/halt.rs` `8449F717…3A5FCC78`）。预检：persona 与 3 条相关经验（防漏项假绿 / `部分` 折 0 / 变异还原机械判据）已读；活跃表仅两张暂停票（T-1064/T-1058 未动），`TECH_DEBT` 候选 TD-336/337 不动；本地 pre-commit 与 CI 均在位；Python 无统一锁（既有降级项）；开源预检无可吸收轮子。

**执行**　T-1125（`8274fb7`）退役 `TEST_MIN_*` 测试数地板与 `doc_sync::check_test_floor_consistency` 副本校验（同时删其自检样本），`judge_tests` 只判 `exit 0` / `failed 0` / 至少一行 `test result:`（无汇总行仍无法判定）；`test_names` 段移入 `--fast`（CI 只跑 `--fast`，测试删改守卫由此生效），保留 `tools/test_name_diff.py` 与 `wiki/test-list.md` 两处既有清单；同步 AGENTS / DOCUMENTATION_STANDARDS / CODE_WIKI / wiki/tools / CI 注释与 `tools/test_name_diff.py` 文档。T-1126（`3751cd0`）`WARNING_MAX` 18→0；自检样本同步，3 个 Rust 注释里的 `^warning: ≤ 18` 同步为 0。T-1127（`523c25f`）`churn` 段删除 `--estimate-added/--estimate-deleted`、`ESTIMATE_RATIO`、1.5× 提示、ANSI `--color-moved` 解析与搬移行扣除；只保留 `git show -w --numstat` + 机械行（`tools/golden/`、`wiki/test-list.md`、`CODE_WIKI.md` 标记块）扣除后判人写 ≤1000，搬移例外由人贴 `git diff --color-moved=blocks <基线>` 证据；同步 AGENTS §4 第 8 条、DOCUMENTATION_STANDARDS、wiki/tools 与 `src/sim/tests.rs` / `src/sim/view/tests.rs` 注释。

**Falsify**　T-1125：`judge_tests` 去掉 failed 判据 ⇒ `--self-test` exit 1（1 项 tests 样本红）；`SEGMENTS_FAST` 移出 `test_names` ⇒ exit 1（`[BROKEN]` 段清单）；均恢复并 `git diff --exit-code -- tools/gate.py` 空。T-1126：`judge_warnings` 恒 PASS ⇒ exit 1（2 项红）。T-1127：`human > HUMAN_LINE_MAX` 改恒假 ⇒ exit 1（churn 1001 红）；`--estimate-added` 现为 argparse 未知参数 exit 2。原始日志在 `.scratch/batch277/evidence/`。

**验证**　`python tools/gate.py --full` 在代码 HEAD `523c25f` **15/15 PASS**：build / warnings 0 / tests 1163 / test_names / doc_sync / python / g1 `447232A8…AB920EAB` 89,437,420 B / proto_smoke 211/211 / corpora 7/7 / bands 7 项+指纹 / self_test / switches 42 / deps 空 / churn 人写 `+68/−228 = 296` / api_surface 0；日志 `.scratch/batch277/gate_full_code.log`。三道文档门禁 exit 0（`reference/adr.md` 体量提示不阻断）；本批未触及 GUI，沿用批次 276 GUI release/debug 各 407。预测偏差：T-1125 `+84/−338` vs 预估 `+180/−120`（删除远大于预估：退役地板校验与其样本）；T-1126 `+17/−23` vs `+15/−15`；T-1127 `+69/−229` vs `+80/−110`（删除侧超 1.5×）。未改仿真机理、验收带、开关默认值或依赖。

**独立审核与修复**　期末四轴独立审核结论：**通过**（0 Critical / 0 阻断；1 Recommended + 若干 NIT）。Recommended：删 passed 地板后，`#[ignore]` 或整体 `#[cfg(any())]` 关掉测试可使 `tests` 与 `test_names` 同时判绿 ⇒ 已修：`judge_tests` 增 `passed > 0` 判据（`_TEST_RESULT` 解析 ignored 仅作展示；全 ignore/cfg 掉 ⇒ passed==0 红；现存 1 条 doc-test ignored 保持通过）并补两条自检样本；NIT 同步：gate 并发段清单与 `assumes` 示例、`TO-TICKETS` 两条历史回访注记、`wiki/test-list.md` 删改守卫指针、spec 文件范围措辞。审核未发现越界或残留死机制（`tools/verify_move.py` 等历史工具未动）；证据 `.scratch/batch277/evidence/`。

## 归档与历史指针

> 2026-12-21 至 2026-12-25 批次 229 的预检召回记要、旧 `## 索引` 表与历史滚动横幅、`## 维护` 各节（2026-12-24 架构审查 / 文档体量整理 / 2026-12-22 期末架构审查 / 2026-12-21 CI 逻辑修复与复核 / 全库检查与大清扫 / 2026-12-19 取消不做 GUI 定位）、以及〈附录：`LS_*` 开关登记历史〉已**逐字迁入** `devlog/2026-12-private-history.md`（原节逐字搬移、编号不变）；批次 231 与其预检召回于批次 232 收尾逐字滚动追加至同卷。
> 2026-12-26 批次 266 收尾滚动：批次 265–232 逐字迁入 `devlog/2026-12-batches265-232.md`（原节逐字搬移、编号不变）。
> 2026-12-27 批次 277 收尾滚动：批次 276–266 逐字迁入 `devlog/2026-12-batches277-266.md`（原节逐字搬移、编号不变）。
> 现行区只保留文件头、最新批 277 与其指针节；历史检索入口 = `devlog/INDEX.md` 与归档卷。
