# DEV_LOG —— liikesim-rs 开发记录

## 批次 316（2026-12-29）—— 0.5.0 第一阶段 highM 四状态与形成/消散响应（T-1182–T-1185）

基线 `59b7c85`。沿用默认标定、Rust Ideal 与旧实验原判定；不改仿真内核、标定、默认路径、`Cargo.toml`/`Cargo.lock` 或训练，G1 未变。新增 [`examples/vsl_states.rs`](examples/vsl_states.rs)（30 s 窗：RSU 目标/广播、区/合流速度、逐车道控制区统计、路段 3/4 流量、排队、入口积压、车秒/等待秒）、[`benchmarks/vsl/congestion/states/run.py`](benchmarks/vsl/congestion/states/run.py)（dev/confirm 两阶段与 `--check`）及 [`PREREGISTRATION.md`](benchmarks/vsl/congestion/states/PREREGISTRATION.md)（判据、窗口、脉冲时机与停止条件先于确认种子提交）。

**T-1182（`ba83d49`，预注册与工具）**　90% 需求派生网（`3e6da9ea…`），固定形成/持续/消散判据（14/17 m/s、3 m/s 沿用 T-1168）与形成 1050 s、消散 3150 s 两处 120 s 脉冲（90/60 km/h）。

**T-1183（`3b8d6b2`，开发样本）**　3 对新 dev 种子（61901..61903 / 71901..71903）只跑恒 108：形成与持续 3/3、消散速度回升 2/3、恢复畅通 0/3、积压清零 2/3；用于固定判据，不进入确认样本。

**T-1184（`651d3a6/1909853`，新种子 Rust 矩阵）**　5 对新种子（62001..62005 / 72001..72005）共 25 格全部校验通过：恒 108 对照持续 5/5、形成 4/5（72002 末四窗 16.71/14.01 m/s 未过）、消散速度回升 5/5，但恢复畅通与入口积压清零各 2/5；形成 60 档 D 均值 −3.88 km/h（4/5 ≤ −3、种子 72005 −2.14），消散 60 档 D −7.49 km/h（5/5 ≤ −3），两状态 240 s 成本均上升；预注册仅消散 60 档触发 Java 基准核实。`--check`、逐格守恒/到达/干预前一致性与 20 对 D/E 原始窗口复算均通过。

**T-1185（`7042b8c/1909853`，Java 基准）**　5 个独立 JVM（隐藏桌面、7571..7575 端口、各 3600 s、首启均一次成功，墙钟 2419.9–2896.8 s）全部完成并封存：持续拥堵 2/5（最高窗 14.99/12.74/14.95/18.04/10.10 m/s）、形成 1/5、自由流 5/5、消散速度回升 5/5、恢复畅通 5/5。按预注册持续前提 <4/5 判 `not_comparable`，未运行消散 60 脉冲组，不估计组间差/区间。首轮在 5 格写盘后汇总因 tuple 解包错误失败；修复仅涉及装配与 `--resume`（`java_run.py` `69184e27…`）并按已封存记录复算，未重跑仿真。

**验证**　`python tools/gate.py --full --jobs 4`（HEAD `1909853`）**15/15 PASS**：warnings 0、tests 1160 passed / 1 ignored、test_names OK、doc_sync OK、python OK、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 零 diff、churn 190、api_surface OK；独立跑 `python -m unittest discover -s tests -p "test_*.py"` 323 tests OK (skipped=4)。

## 批次 315（2026-12-29）—— `phy_mac` 热路径优化（T-1180）与 TD-338 剩余开关退役（T-1181）

基线 `e7082ea`（本批开始前工作树除外部 `README.md`/`research/roadmap-0.5-to-1.0.md` 改动外无本仓改动）。本批改 `src/sim` 无线热路径与速度链/配置/统计；不改默认标定与 `Cargo.toml`/`Cargo.lock`；G1 `447232A8…AB920EAB` / 89,437,420 B 未变。

**T-1180（`0582b09`，性能优化）**　优化仅落 `phy_mac` 热路径且保持语义/确定性/RNG 顺序/默认 `ideal` 不变：`ShadowingCache` 节点名内化整数 id + FNV 哈希、`compute_noise_power`/`on_rx_end`/`update_all_nav`/`perform_send_frame` 拆分借用直接遍历活跃传输/有序节点表免除逐事件 `Vec`/`Arc`/`String` 克隆、节点表 FNV 哈希 + 有序 id 向量、事件 `node_id` 改 `Arc<str>`、`MacFrame.payload` 改 `Option<Arc<AppContent>>`、事件队列 `BTreeMap` 改 `BinaryHeap`（同 `(time, order)` 总序）、`active_min_end` 跳过空扫描、热路径内联与 `PL(d0)`/`noise_floor_mw` 缓存。复测 `m5_perf.py`（`runs/wireless_m5/perf_opt/`）：`phy_mac` 30/300/600/3600 s 墙钟 0.307→0.104 / 12.262→3.179 / 25.931→6.856 / **1256.952→343.210 s**（2.94–3.86×；3600 s 峰值 63.0→55.5 MB）；12 格 `attempts/accepted/accept_rate/mean_delay/stats/bins` 与优化前逐项相同；300 s 同机 CPU 8.95→3.07 s；30/300 s `wireless_probe` 标准输出逐行相同。3600 s 已低于预注册 600 s 边界，但仍约 `ideal` 33×，继续定位高成本研究模式。文档：`benchmarks/wireless/REPORT.md` T-1180 节、ADR-42 补充、`research/wireless-gap-2026-12-24.md`、`research/alignment-roadmap-2026-12-25.md`、`PROJECT_REFERENCE.md` §5.12。

**T-1181（`dd34e2f`，TD-338 收口）**　退役 `LS_CONN_GAP`（`conn_entry_clear` 字段/`CONN_ENTRY_CLEAR`/速度链 ⑦ 站 `cap_conn_admission`/`conn_blocked`/`conn_adm_sub_tenth`/`conn_tail_progress` 改测试专用）、`LS_INIT_GAP_CONSISTENT`（`init_gap_consistent` 与 `demand.rs` 分支，保留默认 `gap_extra=0`）、`LS_MAND_STOP`（`enable_mandatory_stop` 与 `lane_change.rs` 硬停车分支）；`SimStats` 字段 35→33，速度链 ⓪–⑥ 七站。`wiki/{switches,constraints,modules,debugging}.md`、`CODE_WIKI.md` §6、`tools/gate.py` `LS_SWITCH_COUNT` 39→36 与 `SELF_CASES`、`tools/test_name_exceptions.json`（3 条删除测试合并声明）、`reference/known-differences-1-20.md`、`PROJECT_REFERENCE.md`、`TECH_DEBT.md`（候选区清空、TD-338 移入复核关闭）同步；`doc_sync --write` 刷新 `src_size`/`test_list`/`env_switch_count` 标记。提交含 `API-SURFACE: conn_entry_clear, enable_mandatory_stop, init_gap_consistent, conn_blocked, conn_adm_sub_tenth, cap_conn_admission`。

**验证**　`cargo test --release --locked`：**1160 passed / 1 ignored / 0 failed**（1132 lib + 7 main + 10/10/1；删 3 条开关专项测试）；`python -m unittest discover -s tests -q` 317 tests OK (skipped=4)；`python tools/gate.py --full --jobs 4`（HEAD `dd34e2f`）**15/15 PASS**：warnings 0、test_names OK（3 merged）、doc_sync OK、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 零 diff、churn 702、api_surface OK。**剩余**：活跃表仅 T-1058（暂停）；本批未动暂停项；工作区外部 `README.md` 改动与 `research/roadmap-0.5-to-1.0.md` 未纳入本批提交。
