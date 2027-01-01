# DEV_LOG —— liikesim-rs 开发记录

## 批次 366 预研（2027-01-01）—— T-1298 原版 GUI 自动化阻塞（未结）

目标：用原版 Java GUI 画/另存一张路网，作为「编辑器产物能否被 Rust 完整读入」的样本。结论是**自动化路径不可行，必须人工产出样本**；B 段（需求倍率）已实测通过。

- **启动**：`D:\Desktop\ai-course\jre\bin\java.exe -Dfile.encoding=UTF-8 -jar D:\Desktop\ai-course\simapp-1.0.2.jar`，CWD 设 `runs/t1298_orig_gui/`。该 jar 是 Spring Boot + JavaFX 8 完整版（`Start-Class: com.nj.simapp.SimappApplication`），窗口标题「联坤--LiikeSim（微观交通仿真） 教育版(个人使用，非商业用途)」，同时起 8010 端口。菜单只有「导入 / 保存 / 另存为 / 退出」，无「打开」。
- **三个阻塞点**（证据 `runs/t1298_orig_gui/gui.log`、`gui2.log`）：
  1. UIA 动作（`AXSelect`/`AXPress`）点击左栏 ListView 行触发 JavaFX 8 无障碍桥链：`WinAccessible.changeSelection` → `ListViewSkin.executeAccessibleAction` → `RootController$7.changed(RootController.java:371)` 空指针，**JavaFX Application Thread 抛出未捕获 NPE 后死亡**，GUI 从此不响应坐标/键盘，仅进程存活。
  2. 菜单动作（点击「导入」/「保存」项）触发 `RootLayout$8.handle(RootLayout.java:439)` → `TrunkLineService.save(TrunkLineService.java:30)` 同类 NPE，线程再死一次。该 NPE 发生在菜单 handler 内，与路网内容无关。
  3. JavaFX `FileChooser` 的原生 Windows 对话框（标题「打开XML」）对 CUA 观察不可用：`getAXState`、`getScreenshot`、`pressKey`、`typeText` 全部超时或响应丢失；键盘动作偶有落地但无法确认。
- **可复现但不解决问题的路径**：`F10` 让「文件」获得聚焦，`Down` 展开菜单（纯键盘不触发 NPE）；菜单项只能靠 popup 窗口 `window_id` 的坐标点击触发，而该点击对「导入/保存」必然走到上面的 `TrunkLineService.save` NPE。主窗口坐标点击对 JavaFX 自绘菜单栏无效。
- **已排除的解释**：不是 CUA 权限或 helper 故障（helper 重启后 `list_windows` 正常、主窗口 a11y 树可读）；不是 jar 打不开（GUI 与 Spring Boot 均正常启动）；不是路网内容问题（空白路网即触发）。
- **已实测通过的 B 段**（不依赖 GUI）：`networks/ramp_merging_into_the_road_network.xml`（base64 包装、两条 `carInput` 基准 50/30）经 `sweep.uniform_demand_net` 派生 75/100/125 得逐条 38/23、50/30、63/38（合计 61/80/101，与 ADR-53 逐条四舍入口径一致，100% 逐字节相同），三档派生路网经 `liikesim-rs diag` 全部解析通过（`roads=4 connectors=8 car_inputs=2`）。
- **C 段实测为否**：`sweep.py --plan`（`net_path=ramp_merging`、`demands=[100]`、速度 108、重复 1）启动了原版训练程序，任务在 `env/rsu_collector.py:111` 抛 `ValueError: 通信观测道路不存在：[5]` 后退出 1。训练程序的通信观测道路集合是写死的，`--throughput_edge 4` 同样是 highM 编号，ramp_merging 只有 1/2/3 号路段。即：训练程序接受 `--net` 参数，但内部对 highM 拓扑有硬假设，自选路网不能直接作为训练资源。证据 `.scratch/t1298/run1/d100_sdefault_v108_r1_ds7/`（client.log/server.log）。
- **范围裁决**：用户 2027-01-01 决定去掉 A 段（原版编辑器产物兼容），理由是原版自带路网已证明格式兼容与装载可行，编辑器另存的增量风险集中在重排与丢注释，而本实现侧已有 NetworkDoc 不动点检查覆盖该面。T-1298 因此收窄为 B/C/D 三段，A 段不再验证。
- **后续**：D 段边界沿用既有事实（非 highM 无轨迹验收带；`cross_engine.py` 拒 `net_path`；分析口径未在非 highM 上验证）。三档派生路网在 `.scratch/t1298/`，未入库；原型脚本在分支 `prototype/t1298-net-readback`。

## 批次 365（2027-01-01）—— 交接可复现：预检去维护机路径与基准包（T-1296/T-1297）

基线 `ca0f918`，立项 `5086b12`，文案 `3312761`，实现 `3d38f26`（T-1296）与 `d3a4650`（T-1297），复核修复 `9757d12`。来源为 2027-01-01 `/poteto-mode` 只读咨询结论，经用户确认继续执行。咨询认定 1.0.5 已覆盖交接三件收尾，剩余可开发项只有一票已登记的修复、一件未登记的基准输入缺口、两处过时文案。

- **T-1296（`3d38f26`）**：`execution.java_path`/`jar_path` 去掉 `D:\Desktop\ai-course` 末级回退，同级布局不存在时返回约定位置（缺失提示据此指向）；`DEFAULT_JAR`/`DEFAULT_JAVA` 从模块与 `__all__` 移除，`cli.py` 的 help 改述解析顺序；`tools/e2e_restart_smoke.py` 删 `_EXTERNAL_COURSE` 与 `_resolve_default`，四个默认值只认 `LIIKESIM_*` 与仓库上一级；`preflight.main` 依赖齐全时打印一行摘要。`tools/multi_io_validation.py` 的同类常量被 v1–v7 共 12 个 profile 以 SHA256 锁定，不改，改由 `HANDOFF.md` §5 说明其 `--with-java` 需显式传参。同一表面实测：课程目录外的包上修复前零输出 exit 0，修复后列五项缺失 exit 1。顺带消除一处隐式替换——仓库缺 `networks/highM.xml` 时旧代码会静默改用训练程序目录里的另一个路网。
- **T-1297（`d3a4650`）**：`scripts/package_research.py` 新增 `baseline_files()`（两个文件）、`write_baselines()` 与 `--baselines`，打包 `gate --full` 读取的本地产物；缺输入、已跟踪文件有未提交改动、ZIP 已存在三种情况拒绝。`HANDOFF.md` §1/§4/§6/§8、`README.md` 与使用说明同步。ZIP `liikesim-baselines-1.0.5.zip` 32,250,519 B（内容 104,561,810 B），`BUILD_INFO` 记生成提交且标干净。按后来者步骤解压、核对三个校验和、把 `runs/` 复制到全新 worktree 全部通过。
- **复核修复（`9757d12`）**：独立复核 1 Important + 3 Minor。**Important**：`gate --full` 的 `proto_smoke` 与 `corpora` 段沿用各自工具的本机默认路网（`proto_smoke.py` 的 `--net` 默认是维护机路径，`m3_parity_diff.py` 同名常量同源），换机器后两段变「无法判定」与 FAIL——本批此前「干净 checkout 可复跑」的声称在非维护机上不成立，两次端到端实验都在维护机上，绝对路径照样解析，证明不了别的机器（CI 从不跑整条 `gate --full`，它直接调工具并传 `--net clean.xml`）。修法为 gate 显式传 `--net`，默认取入库的 `networks/highM.xml`：它与 `proto_smoke` 的本机默认、与 CI 从 golden 派生的无检测器路网字节相同（20,864 B，`a71a9ab5…`）。验证：`--verbose` 显示七个 `--net` 参数指向仓库内文件；隐藏该文件后两段变「无法判定」而非 PASS（证明未回落到本机默认）；恢复后 worktree 与主树各跑完整 gate 均 15/15。Minor：README/HANDOFF/DS 对 `gate --full` 与 `--skip-runs-refs` 的说法不一致（改为默认不带、仅在缺 `runs/` 时加）；三条变异能穿过新测试（三个 env 覆盖只测一个、基准包不覆盖未测、预检有缺失时是否仍打摘要未测），补齐后副本上实测 5/5 被杀；「缺失项路径即同级」只对包外依赖成立，分句改写。
- **流程失误（如实记录）**：`3d38f26` 提交前那次测试运行用了 `python -m unittest tests.test_research_kit`（`tests/` 不是可导入包，`ModuleNotFoundError`），且命令以 `;` 连接后续动作，失败退出码被吞，两次提交在无效证据下落地。提交后以 `discover` 方式在 HEAD 上重跑确认真实状态为绿。教训：验证命令不与后续动作串在一条会吞失败码的命令里。
- **验证**（`9757d12`）：worktree（`runs/` 仅含基准包两文件，`--skip-runs-refs`）`gate --full --jobs 4` 15/15 PASS；主树（完整 `runs/`，不加 skip）15/15 PASS。两项均 G1 `447232A8…AB920EAB` / 89,437,420 B 逐字节不变、proto 211/211、corpora 7/7、bands 7 项进带、`LS_*` 36、deps 空、churn 人写 87 行、api_surface exit 0。Python unittest `Ran 471 tests`、OK（skipped=4）。`gate.py --self-test` 通过。未改 `src/`、默认仿真路径、协议与 `LS_*`。
- **残留缺口**：`tools/proto_smoke.py`、`tools/m3_parity_diff.py`、`tools/m1_parity_diff.py`（经 `orig_cmd_probe`）等门禁工具自身的默认路网仍是维护机绝对路径，直接运行这些工具在别的机器上需显式传 `--net`；gate 已不依赖它们。基准包尚未上传到 GitHub Release，待用户裁决。

## 批次 364（2027-01-01）—— 交接收尾与 1.0.5 发布（T-1293–T-1295）

基线 `dc76501`，立项 `9f82fdc`，开工 `ddb78b8`。来源为 2027-01-01 用户裁决：版本号 1.0.5、交付后回访机制关闭、两个 crate 版本升 1.0.0，其余按当日后续开发建议执行。同批纯文档提交：`4c2cca2`（回访机制关闭，20 行逐字归档 `devlog/2026-12-tickets-revisit-226-147.md`，规则落 `DOCUMENTATION_STANDARDS.md` §2.5）、`2181e91`（roadmap 1.0.0 检查表的走查表述追加更正，README 体验候选改为引用盲区审计）。

- **T-1294（`005163d`，复核修复 `0eb31b2`）**：`Cargo.toml` 与 `gui/Cargo.toml` 的 `version` 升 1.0.0，两个 lockfile 由 cargo 刷新，只有对应 `version` 行变化（根 1 行、GUI 2 行）。`tools/gate.py` 的 `deps` 段由「整文件零 diff」改为「除本 crate 自身 `version` 行外零 diff」：基线侧 `git show`、工作区侧读文件，两侧各自遮蔽后做 `unified_diff` 交 `judge_deps`；`Cargo.toml` 只遮唯一 `[package]` 表内的那一行，`Cargo.lock` 只遮唯一 `liikesim-rs` 块内的那一行，任一前提不成立不遮蔽。自检 51→67 例。ADR-54 记录决策，ADR-32、ADR-36、ADR-37 各加一行修订指针。变异：根 `[dependencies]` 注入 `anyhow = "1"` 判 FAIL。
- **T-1293（`a455b54`，复核修复 `b662997`）**：新增根文档 `HANDOFF.md`（后来者指南，九节），登记 DS §一，README 的快速开始与文档表加入口。`scripts/dist_usage.md` 三处「后续可按需提供 GUI」类过时事实改为指向 GUI 包，探针补预期返回。三个打包脚本各加一个条目，三个 ZIP 根目录带 `后来者指南.md` 并计入 `SHA256SUMS.txt`；`research_sources` 把研究包的字节来源收成一个字典，新增逐字节测试。
- **T-1295（`f5bec9c`）**：`VERSION` 升 1.0.5，同步 README 状态行与打包示例、研究包示例目录名、GUI 横幅示例。发行号与 crate 版本互不推导。
- **候选包走查（`f5bec9c` 构建，仓库外临时目录解压）**：脚本部分 5/5 通过。三包 `SHA256SUMS.txt` 逐行核对 11/6/113 项，`后来者指南.md` 与 `HANDOFF.md` 字节相同，`BUILD_INFO.txt` 提交号一致且干净，横幅为 `发行版 1.0.5 / crate 1.0.0`，指南 §2.3 的 ramp_merging v4 实验按字面跑通（`status=valid`），§2.2 的服务启动与探针通过。四个此前未走查的面板由主会话用 Computer Use 走查。**场景管理**（载入 17 个场景，需求曲线与校验正常，「载入内嵌」有反馈）、**图层/标注**（勾选路段编号后地图出现编号）、**分析工作区**（快照与仿真一致，五段路速度时空热图渲染，刷新无报错）通过。**运行期控制** 的浮窗能开关、五组控件渲染，但浮窗内按钮、关窗与滚轮在合成输入下不生效，主操作未验证。合成输入经验：顶栏按钮单击多数丢失，「按下、移动 1 像素、松开」对顶栏按钮一次即中，对浮窗内按钮无效；子智能体里 Computer Use 不可用，走查须由主会话做。
- **走查发现**：`preflight.py --feature all` 在仓库外干净解压后零输出并以 0 退出，三处代码把 `D:\Desktop\ai-course` 当最终回退，登记 TD-359，本批不修。指南 3 处文字问题（预检命令缺 `-B` 且未写明通过时静默、研究包的 `server-build.txt` 未点名、G1 被误列为需要原版 jar）随 `b662997` 修正。
- **独立复核**：`dc76501..f5bec9c` 7 提交 23 文件，0 Critical / 0 Important / 5 Minor，全在文档面。`deps` 掩码用 31 组对抗输入在内存里打，无一让依赖变化通过。归档 20 行与迁移前逐字节相同。Minor 的修复在 `0eb31b2` 与 `b662997`。
- **验证**（`b662997`）：`python tools/gate.py --full --jobs 4` 15/15 PASS（build exit 0、warnings 0、Rust 1191 passed / 2 ignored、G1 `447232A8…AB920EAB` / 89,437,420 B 逐字节不变、proto 211/211、corpora 7/7、bands 7 项进带、`LS_*` 36、deps 空、churn 人写 20 行、api_surface exit 0）。Python unittest `Ran 467 tests`、OK（skipped=4，均为既有 opt-in 用例；T-1293 时点与发布提交 `a62ae5e` 各跑一次，结果相同）。默认仿真路径、协议与 `LS_*` 未改。

## 批次 363（2026-12-31）—— 轨迹结果导出改流式写出（T-1292）

基线 `7d0e1bf`，开工 `74095de`（批次 363 状态提交），实现 `d9e93bf`；复核修复 `b2a4ca8`。来源 [架构审计 2026-12-31](research/architecture-audit-2026-12-31.md) §5（R5：T-1292 唯一入选的可靠性项）。

- **T-1292（`d9e93bf`）**：`ResultRecorder::write_trajectory_csv<W: Write>` 按 `BTreeMap` 的 `vehicleId` 字典序逐车流式写（~64 KiB 行缓冲、`String::clear` 复用）；表头/行格式与 `trajectory_csv_text` 共用 `push_trajectory_row` 单一行格式实现；`trajectory_csv_text` 改为以内存 `Vec<u8>` 为 writer 复用流式函数，保留作测试/内部对照。`result_api.rs` 的 `ResultFileKind::text` → `write_to`（队列仍 `queue_csv_text` 一次写、轨迹走流式），`write_result_text` 只做错误文案包装；落盘字节、错误文案、R1/R2 约束与写盘路径四函数名不变。3600 s 大表不再构造 `rows × 96` 的整块 String（审计口径 ~166 MB 预留）。
- **复核修复（`b2a4ca8`）**：独立复核指出新增流式测试与 `trajectory_csv_text` 比较属自指（同一实现两边同错）、1500 行大表只断言长度，且小表 `Failing` 永远不进分块分支；改为字面量独立构造期望字节：小表按 `["10","a","b"]` 字典序 15 行逐字节对照，1500 行大表用计数 writer 断言 `writes >= 2` 且字节等于独立期望，`FailFirst` 分别覆盖小表末尾写失败与大表循环内首个分块写失败（后续写成功也不得吞错）。变异：删 `buf.clear()`、循环内 `let _ = write_all(...)` 两种均被杀。另更新模块头「完全不碰 IO」过期注释（`result.rs` 文本形态可写任意 `Write`，文件生命周期仍在 `result_api`）。
- **验证**：`cargo test --lib` 1191 passed / 2 ignored；`python tools/gate.py --full --jobs 4` 15/15 PASS（G1 `447232A8…AB920EAB` / 89,437,420 B 逐字节不变、proto 211/211、corpora 7/7、bands 7/7、`LS_*` 36、deps 空）；`doc_sync.py --check` 通过。未改默认仿真路径/协议/`LS_*`/冻结资产。

## 批次 362（2026-12-31）—— 仿真核三项性能/观测（T-1289–T-1291）

基线 `7d0e1bf`，开工 `664522a`，实现 `5226c42`（T-1289）/ `a97fe68`（T-1290）/ `8b77abe`（T-1291）。来源审计 §1；三票各一 commit。

- **T-1289（`5226c42`，P2）**：`Simulator` 构造期预建只读路段表 `lc_roads: HashMap<i32, Road>`（与 `net.roads` 同内容；仿真期 `net.roads` 零写点，`reset()` 经 `new_with_config` 重建）；`lane_change_decisions` 每步 `std::mem::take(&mut self.lc_roads)` 借出、循环结束放回（O(1)/零拷贝），替代旧实现每步深克隆整张 `Road` 表；`self.net.roads` 原表未动，`lc_*` 内部对 `net.roads` 的读取（`lane_exists`/`lane_speed_cap`）不受影响。`prof` 槽位 `lc.roads_clone` → `lc.roads_borrow`（`LC_ROADS_BORROW`）；提交说明声明 `API-SURFACE: LC_ROADS_CLONE, NAMES`。`cargo test --lib lane_change` 42 passed。
- **T-1290（`a97fe68`，P3）**：`zipper_constraints` 每合流点的两趟全表扫描合并为单趟（同一条车同时跑收录点 ① 进口车道候选 / ② 合流点附近队列），便宜判据（`v.conn.is_none()`、`approaches` 成员、`edge/lane/pos` 区间）前置到昂贵的 `next_conn` 之前；条目集合与 `(s,id)` 排序键不变（重复同值条目在排序后无差异），红灯过滤逐点保留。`cargo test --lib zipper` 17 passed。
- **T-1291（`8b77abe`，观测）**：`prof.rs` 新增 `RC_RECORD_STEP/RC_TRAJECTORY/RC_QUEUE/RC_STATS` 四槽（`NAMES` 35 项，编译期断言保持）；`record_step` 加总槽位与三阶段子槽位；`server.rs` 的 `accept_loop_with` 在 `LIIKESIM_PROFILE=1` 且客户端断开时打印 `prof::report()`（e2e 走 serve 的观测出口；默认关零输出）。新增子进程测试 `record_step_prof_slots_are_wired`（`result::tests::… --exact` 过滤完整路径，并断言 `1 passed` 防 0 tests 假绿）。提交说明声明 `API-SURFACE: NAMES`。实测 e2e `LIIKESIM_PROFILE=1` serve：`rc.record_step` 5 次调用 0.10 ms、`rc.result_stats` 0.08 ms。变异：移除 `RC_QUEUE` guard ⇒ 子进程断言红。
- **剖面对照**（3700 s、`LIIKESIM_PROFILE=1` 同机单跑，非严格 A/B；审计基线同机先前会话）：`uv.lane_change_decisions` 1131 → 634.85 ms、`uv.zipper_constraints` 119 → 40.69 ms、`lc.roads_borrow` 1.02 ms / 37,000 次（旧为每步深克隆 `Road` 表）、`lc.forced_intent` 791 → 476.61 ms、`step.update_vehicles` 3697 → 2217.22 ms；未开 profile `traj_diag 3700` 2.83/2.91/3.13 s。
- **复核修复（`b2a4ca8`）**：独立复核 Important——`5226c42` 删除/改名 `pub const LC_ROADS_CLONE` 且 `NAMES` 内容变化、`8b77abe` 的 `NAMES` 长度 31→35 属显式 `pub` 项签名变化，`api_surface_check` 对这两个中间提交原先 FAIL；历史重建后在两提交说明补 `API-SURFACE:` 声明（逐提交 `api_surface_check --base HEAD^ --head HEAD` exit 0）。T-1286 复核 Minor 的 `<obu>` 守卫断言也落在 `b2a4ca8`（见批次 361）。
- **验证**：`cargo test --lib` 1191 passed（基线 1185 + 6 新用例）；`gate --full` 15/15 PASS（G1 逐字节不变等同上）；`doc_sync --check` 通过。

## 批次 361（2026-12-31）—— 路网装载期数值卫生与被拒 route 诊断（T-1286–T-1288）

基线 `97e5974`，开工 `0ffdb94`，实现 `1ceb9f1`（T-1286）/ `182d3f8`（T-1287）/ `7d0e1bf`（T-1288）；复核修复 `b2a4ca8`（T-1286 补 `<obu>` 守卫断言）。来源审计 §3；三票各一 commit。按 `PROJECT_REFERENCE.md` §2.0.1 与交接口径**不复刻教育版 simTime 截断/节点上限**，只做「装载期数值卫生 + `[net-warn]` 诊断」；highM 默认轨迹 G1 逐字节不变。

- **T-1286（`1ceb9f1`，R1）**：`<carInput>` 非有限 / 超大时间窗口不再让装载期逐秒泊松分桶挂死或桶键溢出。`network.rs` 新增 `car_input_time_reject_reason`（非有限时间 / `endTime < startTime` / 跨度 `> 1e6 s` / 时间坐标绝对值 `> 1e15 s`）与 `car_input_reject_reason`（加 `roadNo<=0`、`volume` 非有限），拒收并打 `[net-warn] carInput[i] 未生效：…（装载期数值卫生；不入需求源）`；新字段 `car_input_accepting`/`car_input_seen` 使被拒输入的嵌套 `<vehicleProperty>`/`<obu>` 不再挂到上一条输入（旧实现会污染上一条）。`src/sim/demand.rs::build_demand` 纵深防御：直接构造的坏 `CarInput`（非有限/超大时间窗口或非有限 volume）回空需求源，避免 `duration.round() as i64` 饱和成 `i64::MAX`。新增两测试；实测旧探针 `endTime="inf"` 12 s 超时 → 0.06 s exit 0。变异：去 `handle_vehicle_property` 守卫 / 去 demand volume 守卫均被杀；复核 Minor：给拒收输入补 `<obu txPower="99.0"/>` 并断言已接受车型 OBU 11.0 未被覆写（`b2a4ca8`），变异去 `handle_obu` 守卫即红。
- **T-1287（`182d3f8`，R2）**：`route_lane_num` 先按 i32 校验 `laneNum ∈ 1..=MAX_ROUTE_LANES(1024)` 再转 usize（旧 `attr_i32(..) as usize` 把 `-1` 变 `usize::MAX`，通过 `>0` 准入后在道路回填 `vec![3.5; lane_num]` capacity overflow panic）；`network_edit.rs` 的 `MAX_NEW_ROUTE_LANES` 改为 `network::MAX_ROUTE_LANES` 别名保持单一常量。探针 `laneNum="-1"`：旧 exit 101 → 新 0.02 s exit 0、路段拒收；变异还原旧 cast ⇒ 新测试复现 capacity overflow panic 红。
- **T-1288（`7d0e1bf`，R7）**：`rejected_route_diag` 对被拒 `<route>` 逐项列出未满足准入条件（`roadNo` / `length` / `laneNum` / `geom` 折线点数），每条约一行 `[net-warn] route[edge] 未入网：…（路网解析继续；该路段的连接器/需求引用不会生效）`；合法 route 零诊断；`laneNum="abc"` 探针现在与下游 connector 告警同屏出现 `route[1]`。变异：关闭 else-if 发射 ⇒ 新测试红。
- **验证**：`cargo test --lib` 1191 passed（基线 1185 + 6 新用例）；`gate --full` 15/15 PASS；G1 `447232A8…AB920EAB` / 89,437,420 B 逐字节不变；三探针 release `sim_diag` 实测（inf 0.06 s exit 0，`laneNum=-1`/`abc` 0.02 s exit 0 且有 `[net-warn]`）。

## 批次 360（2026-12-31）—— 观察器测试提速与 doc_sync 缓存作用域（T-1284/T-1285）

基线 `670d7ec`，开工 `98598da`，实现 `eb872a5`（T-1284）/ `97e5974`（T-1285）；复核修复 `f7fcd77`。来源审计 §2；两票各一 commit。

- **T-1284（`eb872a5`，E1）**：`tests/test_experiment_observer.py` 16.52 s → 1.76 s。注入 `retry_delay_s=0` 去掉 4.50+4.50+1.51 s 纯 sleep；`observe_session` 新增 `retry_delay_s: float | None = None`，缺省不传、沿用 `server.start_with_retry` 的唯一默认 1.5 s（不复写默认值），测试传 0 透传；测试 `_port_open` 超时 0.3→0.05 s 并以 `patch.object(sv, "_port_open", _port_open)` 注入 `ServerProcess` 路径（Windows 对关闭端口 connect 需约 0.5 s；生命周期用例 11 次探测共 4.55 s，是审计报告把 6 s 用例记成 `ready_timeout_s=5.0` 空等的真实来源，已实测分解）。未改冻结指纹文件 `server.py`/`hidden_desktop.py`。变异：`observe_session` 强制 `retry=False` ⇒ 失败路径用例红。
- **T-1285（`97e5974`，E3）**：`doc_sync.py` 读盘加 `_text_scope`（最外层公开调用内按路径缓存、退出清空），`src/` 从 3 遍读降到 1 遍、符号引用不再重复读源；`check_text_hygiene` 改预编译正则 `_BAD_CHARS_RE.finditer`，只在命中时算行列（坏字符输出与原逐字符循环逐条一致，已对照新旧输出 29 条完全相同）。新增 `test_text_hygiene_reports_bad_chars_and_positions`/`test_public_scan_helpers_do_not_cache_across_calls`；`--check` 0.55–0.65 s → 0.28–0.40 s，12 例内联自检保留。变异：去 U+FFFD、去 >5 汇总、去 `src_switches` 作用域、两处缓存清空全去均被新测试杀。
- **复核修复（`f7fcd77`）**：独立复核 Important——`src_files`/`tests`/`src_switches`/`doc_switches` 四个公开扫描方法未加 `_text_scope`，同一 `DocSync` 复用时会返回过期文本；已全部加装饰器并新增复用测试（每个方法「读→改文件→再读」独立断言；变异去 `src_switches` 装饰器即红）。Minor——`retry_delay_s` 硬编码重复 + 无断言锁定：改为 `None` 缺省不传、新增 spy 测试断言默认调用不传参（`{}`）而 `retry_delay_s=0` 透传 `{"retry_delay_s": 0.0}`（变异硬编码 0 即红）；补 `test_real_port_probe_detects_listening_and_closed_ports` 直接锁生产 `sv._port_open`（监听 True、关闭 False）。
- **验证**：`python -m pytest tests -q` 464 passed / 4 skipped / 617 subtests in 18.91 s（基线 33.89 s）；`python scripts/doc_sync.py --check` 通过；`gate --full` 15/15 PASS、G1 逐字节不变；未改 `src/` 默认仿真路径/协议/`LS_*`/冻结资产。

## 批次 359（2026-12-31）—— 走查残留 W5/W6 两票（T-1282/T-1283）

基线 `c65e44a`，立项 `a766526`，实现 `06a06f0`（T-1282）/ `e4821f6`（T-1283），复核修复 `78c0da1`。来源 [真窗口走查 2026-12-31-2](research/gui-manual-walkthrough-2026-12-31-2.md) 的 W5/W6；用户 2026-12-31 批准「按 W5+W6 各开一票」，两票独立、各一个 commit。

- **T-1282（`06a06f0`，需求面板文案）**：`save_derived` 的成功消息原先写死「（实验任务会按需求倍率统一缩放每条 carInput）」，从工具栏单独打开面板保存时也照说。改为入口状态提前捕获为 `handoff`：只有 `apply_to_experiment` 为真才追加该句并回传 `handoff_path`，非实验入口只报保存结果与指纹。新增用例 `save_message_claims_scaling_only_from_experiment_entry` 钉两条分支（非实验入口无缩放句且无回传路径；实验入口带缩放句且回传路径一致）。变异：无条件追加、条件取反、整句删除三种都让断言变红。
- **T-1282 复核修复（`78c0da1`）**：独立复核发现入口意图会跨工具栏开合残留——顶栏按钮把 `visible` 直接置 false，`window_ui` 在不可见时提前返回，窗口关闭分支的复位永远不执行；此后从工具栏重新展开保存，仍带缩放句并静默把派生路网写成实验「需求基准」。改为不可见早退时复位 `apply_to_experiment`，补用例 `hidden_panel_drops_experiment_entry_intent`（实验入口 → 隐藏 → 展开 → 保存），变异删掉复位即变红。真窗口复验：实验入口打开面板 → 工具栏隐藏 → 工具栏展开 → 保存，消息无缩放句，实验面板不出现「设为需求基准」。
- **T-1283（`e4821f6`，对比面板配色）**：合成矩阵 Profile 表判定列原是裸 `ui.label(verdict)`，同一面板上方「归档正式判定」却走 `verdict_color`。新增 `profile_verdict_color(&str) -> Option<Color32>`：`—`（缺字段）返回 `None` 保持默认文本色，其余委托 `verdict_color`，网格按 `match` 渲染。新增用例钉 `supported`/`inconclusive`/`invalid`/`not_supported` 与 `—`。变异：`—` 并入 `verdict_color`、委托换成白色两种都变红；判定列退回裸 `label` 属渲染，由真窗口覆盖。
- **真窗口复核**（release 构建）：① W6 加载 `runs/synthetic_v1_formal`，判定列像素抽样 `supported` 绿（`130,210,140` 系）、`inconclusive` 黄（`255,200,90` 系）、`invalid` 红（`255,110,110` 系），不再三档同色；上方归档判定仍红。② W5 工具栏单独打开「合成路网需求」加载 `meeh_walk.xml` 保存，消息无缩放句、派生文件 18,864 B 落盘；从「实验任务 → 打开任意路网需求编辑」保存，消息带缩放句且实验面板状态行出现「已将 … 设为需求基准」。`—` 缺字段分支只有单测覆盖（手头归档没有缺判定的 Profile）。
- **独立复核**（`code-review` 子智能体，只读）：0 Critical / 1 Important / 0 Minor。Important 即上面的工具栏开合残留，已修并补断言。另有 3 条预存在记录项不在本批范围：保存按钮下方常驻说明句（`scenario.rs`「保存后，实验以副本流量为新基准…」）带条件从句、按中性说明保留；场景模式切换后 `attach_network_path` 静默丢弃是 base 行为（`c2be4fb`）；`compare.rs` 配对统计的判定列是 CI 措辞而非正式判定词表，不属 W6。复核同时逐项验证 W6 词表与生产端一致、`—` 例外不会吞掉真判定。
- **验证**：`cargo test --manifest-path gui/Cargo.toml --lib` 508 passed（基线 505 + 3 条新用例）；`cargo build --manifest-path gui/Cargo.toml --release` 通过并用于真窗口；`python tools/gate.py --full --jobs 4` 15/15 PASS（Rust 1185 passed / 2 ignored、warnings 0、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、`LS_*` 36、deps 空、churn 人写 +36/−0）；`doc_sync.py --check` 通过。未改 `src/`、默认仿真路径、协议、`LS_*`、`runs/` 基准资产与冻结预注册。

## 批次 358（2026-12-31）—— 真窗口走查落地与对比面板零配对归因（T-1281）

基线 `f5d130f`，立项与走查记录 `65cde69`，实现 `0f366cc`，复核修复 `328b0af`。来源 [真窗口走查 2026-12-31-2](research/gui-manual-walkthrough-2026-12-31-2.md)：交接文档要求的、批次 356/357 十条 GUI 修复的真窗口复核，17 项逐条实测（对比面板 5、编辑器 6、回放 3、需求面板 2、其它 1）。

- **走查结论**：十条修复在真窗口全部在位——复跑行排除后 v4 正式归档能算出 `fixed-60/90` 各 n=156 的配对差；预览期间改内容再确认被拒且磁盘字节不变；另存为同路径即拒、既存目标披露覆盖；宽度由车道宽度和派生（3.5→4.0 使路段宽度 7→7.5）；限行提示在位；归档判定红字、指纹绑定加载时字节、零配对拒绝导出、三类归档识别；回放多层汇总文案、路网错配拒绝、缺帧四处标注；派生副本覆盖既存路网被拒且目标文件字节未变、入口回传写进实验「需求基准」，场景模式下入口按钮消失。未覆盖项（真窗口拖拽控制点、零宽选区的精确构造）在记录里写明只有单测与源码阅读覆盖。
- **T-1281（`0f366cc`，对比面板）**：只有表头（0 数据行）的归档被报成「配对键重复」——`pairing_keys_unique` 用一个 `false` 同时表达「为空」与「有重复」，面板红字、导出拒绝理由与复核结果行都按重复键措辞。改为 `PairingHealth{Unique,Duplicate,NoRows}`，面板与导出共用 `pairing_blocked_reason`，零行归档报「CSV 只有表头（0 数据行）」，复核行改 `rows=0（归档只有表头）`。

独立复核 0 Critical / 4 Minor，全部在本批处理：零配对（键唯一但参考策略无配对行）仍被归因到「配对键重复」且与同屏复核行矛盾（补 `PairingHealth::Unique` 专属措辞，导出改取同一 helper，消掉三份文案副本）；研究包先丢 `rerun=True` 行，全复跑归档被说成「只有表头」（改为按 `excluded_reruns` 分叉，红字与复核行都点明复跑行——复核行这处是我在真窗口复验时才发现的，单测补钉）；面板分支与复核行文案原先不被任何断言钉住（抽出纯函数 `panel_blocked_notice` 并补「只有表头的研究包」与「全复跑研究包」两条 loader 路径用例）。

验证：`cargo test --manifest-path gui/Cargo.toml --lib` 505 passed；五处断言逐个变异确认变红（空行返回重复键、面板分支塌成重复键文案、复核行退回 `duplicate=0 rows=0`、零配对归因回退、`NoRows` 漏掉复跑行分支）；`cargo build --manifest-path gui/Cargo.toml --release` 通过并在真窗口复验三处文案；`python tools/gate.py --full --jobs 4` 15/15 PASS（Rust 1185 passed / 2 ignored、warnings 0、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、`LS_*` 36、deps 空、churn 人写 +106−15）；`doc_sync.py --check` 通过。未改仿真默认路径、`LS_*`、`Cargo.*`、`runs/` 基准资产与冻结预注册；走查全程用临时副本，`git diff -- networks/` 为空。

## 批次 357（2026-12-31）—— GUI 走查盲区剩余六票（T-1275–T-1280）

基线 `daebb25`，立项 `f399dd8`，实现 `179b904`（T-1275）/ `b470d84`（T-1276）/ `20b3e50`（T-1277）/ `b5612c5`（T-1278）/ `727cff9`（T-1279）/ `348010b`（T-1280），复核修复 `60950ab`。来源同 [走查盲区审计](research/gui-walkthrough-blindspot-audit-2026-12-31.md) §6，用户指示「按顺序一个一个做」。

- **T-1275（回放）**：零宽选区（拖成一个 tick）会让播放、单步与缺帧跳转全部无事可做、选区高亮 0 像素，`toggle_play` 还静默 `return`。`set_range` 改为扩到相邻 tick；`toggle_play` 在无轨迹/单 tick 时写 notice；新增 `timeline_caption` 把「无共同范围」与「共同范围仅一个时刻」分开，消除与元数据「共同范围 tick N..=N」的自相矛盾。
- **T-1276（回放）**：`summary_scope_hint` 只探一层 `windows.jsonl`，本机 `runs/b273` 是 `<root>/<group>/<case>/windows.jsonl` 两层布局 ⇒ 误报「缺少 record.json」。改为有界递归（深度 3）并补真实 `runs/b273` 用例。
- **T-1277（文档+编辑器）**：车道 `allow`/`disallow` 的口径从「XML 是默认来源」改为「两端均不消费、只原样保存」。源码仲裁：`XMLUtils.java:422-425` 只把属性读成字符串字段，仿真实体 `entity/Lane.java:59` 复制的是 `getForbidCarTypes()`，全树只有 `TollStationUtils` 会填。车道表加同义提示；`wiki/constraints.md`、`sim/view.rs`、`wiki/file-tree.md` 的同族残留一并改。
- **T-1278（对比）**：归档自身的正式判定不进面板，invalid 归档显示 5 项全绿。新增 `ArchiveVerdict`，读 `report.json`（verdict / D_valid / excluded_demands）与 `manifest.json`（overall_verdict / all_ok / exit_code），界面单列一行、报告写 `archive_verdict` 并注明不重算。
- **T-1279（编辑）**：路段宽度单元格可编辑但保存时被车道宽度和覆盖，预览会显示一条永不落盘的变更。改为派生展示（车道宽度和），宽度串解析失败显示 `—`，与保存时的求和口径一致。
- **T-1280（对比）**：指纹只含路径与行数，无法绑定到被对比文件的字节。新增 `cases_csv_sha256`，在加载解析的同一份字节上取、导出时不再读盘；空归档（只有表头）导出被拒并有测试固化。

独立复核 0 Critical / 1 Important / 3 Minor，全部修复：Important 是 `verdict_color` 把 `conflict`（两引擎结论矛盾）与 `not_supported` 判成成功绿——词表取自生产端 `analysis.py`（invalid/conflict/supported/partial/inconclusive）与 `evidence.py`（invalid/not_supported/inconclusive/supported/not-run-rust-smoke），已按红/黄/绿分级、词表外不兜底成绿，并加词表断言。Minor 为：指纹绑定时点（导出重读磁盘会把「加载时的行」与「导出时的字节」拼在一起，已改为加载时取）、`comparison.md` 缺归档判定行、`lane_state`/`view`/`file-tree` 的「XML 默认」残留。作者自测另修正一处夹具精度：路段宽度用 `3.5/3.5` 这类二进制精确值测不出精度被改坏，换成 `3.3/3.3`。

验证：`cargo test --manifest-path gui/Cargo.toml --lib` 503 passed；主 crate `cargo test --lib` 1154 passed；新增/改动断言逐个变异确认变红（扩宽选区、单 tick 提示、探测深度、判定解析、护栏求和、指纹常量与绑定时点、空归档、判定配色）；`python tools/gate.py --full --jobs 4` 15/15 PASS（Rust 1185 passed / 2 ignored、warnings 0、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、`LS_*` 36、deps 空、churn 人写 +96−18）；发布构建 + `gui_smoke_check --self-check` 17/17；`doc_sync.py --check` 通过。未改仿真默认路径、`LS_*`、`Cargo.*`、`runs/` 基准资产与冻结预注册。

## 批次 356（2026-12-31）—— GUI 走查盲区修复（T-1271–T-1274）

基线 `0f729e4`，立项 `207dada`，实现 `90c0440`（T-1271）/ `4648b9b`（T-1273）/ `ed56397`（T-1272+T-1274）。来源是只读审计 [GUI 走查盲区审计](research/gui-walkthrough-blindspot-audit-2026-12-31.md)：四类未走查面板查出 10 条 W 类缺陷（可操作但效果被丢弃、界面与落盘不一致、拒绝路径不完整），用户裁定本批只修「两条高 + 两类破坏性写入」，其余列为未立项候选。

- **T-1271（`90c0440`，对比面板）**：研究包 `rerun=True` 复跑行参与配对，与首次运行同键 ⇒ 配对键唯一检查为假 ⇒ `compute_comparisons` 返回空，而导出仍写空报告并报「已导出」。实测 `runs/v040_formal`、`_v3`、`_v4` 各恰有 1 条这样的行（`-repro`），即 v4 正式矩阵在面板里一条差值都算不出。改为加载期排除并计数（`excluded_reruns`），零配对时阻止导出（键重复，或 ≥2 策略而所有配对 `n=0`）；合成矩阵只展示判定清单不受影响，单臂归档仍可导出但消息写明「无配对结果」。导出指纹补 `pairing_rows`，`cases_csv_rows` 改回真实 CSV 行数。
- **T-1273（`4648b9b`，需求面板）**：`save_derived` 只拦「输出 == 当前源文件」，提示却写「不覆盖原始资产」、错误串写「不得覆盖预注册资产」⇒ 把输出填成 `networks/` 下冻结路网会被静默原子替换，重开核对只比内存与落盘照样通过。改为记录本会话上次写出的副本，只允许覆盖它；其它已存在路径拒绝并报明确错误。登记点放在落盘成功之后，重开核对失败后重试同一路径不会被误拒。
- **T-1272 / T-1274（`ed56397`，路网编辑器）**：保存预览是请求瞬间冻结的差异，而预览窗不是真模态（表格单元格、车道按钮、画布拖拽仍可操作），确认时按当前状态落盘 ⇒ 写盘内容里可能有一处从未出现在任何差异中的改动，另存为时这更是唯一一次核对新文件的机会。改为确认前重算 `diff_lines()`，不一致就刷新预览并拒绝写盘；预览开启时冻结「另存为」路径输入。另存为补路径同一性守卫：拒绝当前路径（那正是「保存被外部修改拦下」时提示的出路），预览标题点名目标，既存目标明示将被覆盖。

独立复核 0 Critical / 2 Important / 4 Minor，全部在本批修复：导出守卫第二条件不可达（`compute_comparisons` 对每个目标策略都 push，键唯一且有 ≥2 策略时不可能为空 ⇒ 改为 `is_empty() || 全 n==0`）、打开文件即把「另存为」框预填成当前路径导致「先承诺覆盖再拒绝」、重复键提示仍指向已被排除的复跑行、行数口径与检查项标签、`last_saved` 登记时机，以及作者自测假绿——`Path` 的 `Eq` 会归一 `.` 分量，`dir/./file` 从未走到 `canonicalize`，改用 `sub/../file` 后变异才真变红。

**事故**：T-1273 首次变异实验把守卫改成 `if false`，当时测试夹具指向仓库真实资产 `networks/consecutive_merge_diverge_highway.xml`，变异轮真的覆盖了它。已从 HEAD 还原，并把夹具改成临时副本：测试不应把仓库资产放在可写路径上。

同期顺手修正 `wiki/reverse-map.md` 的逆向事实源映射（由过期的 `F:\rs` 改为仓库根下 `rs\`，注明 `.gitignore` 收录不随包分发），这是审计过程中找不到源才发现的过期路径。

验证：`cargo test --manifest-path gui/Cargo.toml --lib` 496 passed；六处守卫逐个变异确认变红；`cargo build --manifest-path gui/Cargo.toml --release` 通过、`gui_smoke_check --self-check` 17/17；`python tools/gate.py --full --jobs 4` 15/15 PASS（Rust 1185 passed / 2 ignored、warnings 0、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、`LS_*` 36、deps 空、churn 人写 +13−1、api_surface exit 0）；`doc_sync.py --check` 通过。未改仿真核 `src/**`、默认路径、`LS_*`、`Cargo.*`、`runs/` 基准资产与冻结预注册。

## 批次 355（2026-12-31）—— TD-356 `ramp_merging` 离线 TOST 可行性核算（T-1270）

基线 `c9e1ee7`，立项 `51225a9`，实现 `9301183`，复核修复 `19a109b`。只读 v4 开发样本 468 条（剔除 1 条 G7 复跑；9 单元 Rust n=3 / Java n=49）；新增 `benchmarks/model_validation/ramp_tost_feasibility.py` 与报告，`analysis.py` 的 Welch 区间泛化到任意双侧 `alpha`（`welch_ci_95` 行为不变）。主指标 Rust−Java 差 +3.48%–+28.03%，TOST 在 ±2/5/10% 界限分别 9/8/7 单元 `not_equivalent`；仅 `d_low/fixed-108` 在 ±10% 判 `equivalent`（开发样本、非确认性）；TD-356 维持候选，未改仿真/协议/默认路径/冻结证据。独立复核首轮 0 Critical / 1 Important（报告结论与表格口径矛盾）/ 3 Minor（`n0` 命名、`require_empty` 截断未拒绝、所需 n 的 null 语义）全部修复并复审确认关闭。

验证：`python -m pytest -q tests` 460 passed、4 skipped；独立复核子智能体复跑目标测试 30 passed + 143 subtests；`python tools/gate.py --full --jobs 4` 15/15 PASS（Rust 1185 passed / 2 ignored、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、`LS_*` 36、deps 空）；报告三张表与脚本 JSON 逐项核对一致；`doc_sync.py --check` 通过。

## 批次 354（2026-12-31）—— 任意路网逐条需求倍率与总量守恒（T-1269）

基线 `26d0ab6`，实现提交 `7b59166`。ADR-53 取代 ADR-52 的 100% 约束：任意路网每条 `<carInput>` 按 `(volume * pct + 50) // 100` 统一缩放，100% 保持原始字节，非整数或缺失流量拒绝，总量按逐条结果求和。`sweep.py` 按倍率写出 `d75.xml` / `d100.xml` / `d125.xml` 并记录实际输入指纹，`cross_engine.py` 拒绝 `net_path`，GUI 需求面板增加统一倍率重算。独立复核发现的跨引擎忽略自选路网、缺失流量默认为零、GUI 大数截断三例均已修复并复审。未改仿真核、协议、`Cargo.*`、`LS_*` 或默认路径。

验证：9 份路网 × 3 档逐条核对且 100% 字节一致；GUI 调试版与发布版各 490 库测试 + 2 主程序测试通过；Python 449 通过、跳过 4；真实续跑复用全部 3 个任务并释放端口；`doc_sync.py --check` 通过。收尾补跑 `python tools/gate.py --full --jobs 4` 15/15 PASS（Rust 1185 passed / 2 ignored、warnings 0、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、`LS_*` 36、deps 空）；未跑跨引擎矩阵（本批未改默认仿真路径）。

## 批次 353（2026-12-31）—— 任意路网需求编辑与实验模板接入（T-1268）

基线 `de89c9b`，实现提交 `c2be4fb`。ADR-52 冻结本批范围。实验面板新增入口打开 `NetworkDemandPanel`，需求面板成功保存派生副本后回传路径，实验配置自动切换到当前地图并固定需求倍率 `100%`。场景模式不接收回传，保存失败不会产生回传路径，加载新路网会清除旧回传路径。没有修改 `sweep.py`、计划 schema、socket 协议、`LS_*` 或默认仿真路径。

验证结果：`cargo test --manifest-path gui/Cargo.toml` 通过，GUI 库 486 项与主程序 2 项全绿；`cargo build --manifest-path gui/Cargo.toml --release` 通过；`python tools/gui_smoke_check.py --self-check` 17/17 通过；真实窗口冒烟 8.02 s、417 帧、52.0 FPS、退出码 0；`python scripts/doc_sync.py --check` 通过。未运行外部训练端到端矩阵，因为本票只接通 GUI 状态，训练依赖不在仓库内。

## 批次 351（2026-12-31）—— 全库架构审查第二轮与流程复核（T-1250–T-1266）

基线 `0d4b512`（工作树干净）。用户指令：审校全库架构、给出候选、按强度顺序逐个优化直到清空（全自动）。

**流程复核（本批事故，先记）**：前 10 票（T-1250–T-1259）在**未读 `project-kickoff` references、未先落盘候选与工单**的情况下直接实现。根因：只读了 skill 主文件、拿批次 350 的产物形状当流程模板、把「全自动」误读为减免工件，而 pre-commit 只强制文档/池检查、不检查工序。用户叫停后按路径 A 纠正：先落盘 [架构审查工件](research/architecture-review-2026-12-31.md)（20 候选 = 14 票 + 6 拒绝，数量闭合；T-1261 经 `plan-tickets` 重裁砍掉），补建工单与完成归档，再对 `0d4b512..HEAD` 做独立复核与 `gate --full`；T-1260–T-1264 交 `plan-tickets` 重裁。新的工件顺序：**审查工件落盘 → 建票 → 首个 commit**。

- **T-1250（`fec65d0`，GUI）**：加载事务按请求身份结算。`SimCommand::LoadNetwork { request, path }`、`WorkerEvent::Static { origin: Initial|Reset|Load(id) }`、新增 `LoadFailed { request, message }`；`LoadTransaction` 改为一请求一登记，`Reset` 的 Static 不再误确认，连续加载各自结算；取消等待只标记不再报错、不回滚已发出的命令。
- **T-1251（`62bc0c0`，结果统计）**：停驶/恢复移动改用 `halt::is_halted` 与新增 `is_moving`（同一 f32 收窄、严格比较），消除 `result_stats` 内联 f64 比较与 `haltingNumber`/排队口径的分叉；补收窄边界测试。
- **T-1252（`37790d9`，实验基础设施）**：新增 `benchmarks/model_validation/synthetic/contract.py`，七版 `check.py` 的 profile/canonical/源码哈希/路网/拓扑/需求/offset10 校验收成唯一实现；各版只留 `PROFILES`、`decide`、`main`。新增源码守卫测试禁止重新内联；研究包清单登记新模块。
- **T-1253（`5494e8e`，GUI）**：`progress.jsonl` 单次扫描（`scan_progress`）供进度与历史共用；取消落 `cancelled.marker`，历史重扫显示「已取消」，续跑/重试清除标记。
- **T-1254（`6843ae3`，路网编辑）**：`ROUTE_REF_SURFACES` 单表驱动 Block 报告计数、Cascade 删除与硬引用判定；新增测试锁定其与表族 `ctx: [routes]` 同集合。
- **T-1255（`87be871`，实验 profile）**：`load_profile` 走 `verify_prereg_anchor`，默认路径复用 `PREREGISTRATION_REL`；篡改已登记预注册经该入口同样被拒，未登记 id 不误伤。
- **T-1256（`95b64cb`，车辆协议）**：`VEHICLE_STAT_ATTRS` 改为「名字 + 投影闭包」同表，删除 `_ => acceleration` 兜底；补四个互异值的逐项映射测试。
- **T-1257（`a9bbcc0`，NMV）**：`NMV_INFO_ATTRS` / `NmvInfo::project` 成为白名单与投影的唯一来源，协议层删除第二份 `match`；补逐项映射测试。
- **T-1258（`9acf552`，GUI）**：`editor_persist::write_atomic` 统一 `prefs` / 会话 / 场景目录三处 tmp+rename，失败一律清理临时文件；补成功/失败不留 `.tmp` 测试。
- **T-1259（`8959087`，GUI）**：`EditorSession::commit_saved`、`RoadEditor::finish_save`、`reset_ui_after_install` 三个单点收口保存与安装；`restore_from` 改用与 `open_path` 相同的复位清单（补 `pending_route_delete` / `new_route` / `DragSlot::Node`），删除确认预览里的重复 `reset_drags`。

**流程复核交付**：T-1265（`f2adc48`）新增 `scripts/kickoff_gate.py` 并挂为 pre-commit 第四道（代码路径提交须有 🔄 活跃工单，纯文档放行，`LIIKESIM_KICKOFF_SKIP=1` 显式逃生）；`doc_standards_check` 的挂载校验扩到四道；`project-kickoff/SKILL.md` 增「硬规则（阻断式）」并记 `REVISIONS.md`；仓库 `AGENTS.md` §2 增同名规则。

**plan-tickets 重裁与后续交付**：T-1260 保留但要求把 `{obs_end}` 代入收成 `profile.contract_formula` 单一渲染（`cba87b7`）；T-1261 砍掉（删除测试不成立且无实测假绿，理由见审查工件 §2.6）；T-1262 保留（`execution.java_path/jar_path` 单一 owner，`abfb2cf`；有意行为变更：preflight/cross_engine 的 Java 解析改为 `LIIKESIM_JAVA > JAVA_HOME > 同级 jre > 本机默认`，与正式运行一致）；T-1263 保留但收窄到 `prefs::push_recent/normalize_recent`（`e991055`）；T-1264 保留（`4d521f5`）。

**独立复核（`0d4b512..933925e` + T-1260 树）**：0 Critical / 2 Important / 2 Minor，全部在 `933925e` 修复——① T-1253 的 `paused.marker` 会遮蔽 `cancelled.marker`（两按钮 40 ms 窗口）⇒ 取消优先，补双标记重扫测试；② T-1258 的「失败清理 `.tmp`」原测试只覆盖建目录失败 ⇒ 改为目标为已存在目录触发真实 rename 失败并断言清理；③ T-1254 守卫改按宏调用切块解析 tag+section+outer 三元组（变异 outer 实测变红）；④ T-1259 恢复测试预置三个拖拽槽并断言清空。

**验证**：`python tools/gate.py --full --jobs 4` **15/15 PASS**（Rust 1185 passed / 2 ignored、warnings 0、G1 `447232A8…AB920EAB` / 89,437,420 B 不变、proto 211/211、corpora 7/7、bands 7/7、`LS_*` 36、deps 空）；根库 `cargo test` 1154 passed、GUI `485 passed + 2 main`、Python `447 passed（skipped 4）`。每票 commit 均过 pre-commit 四道（`kickoff_gate` 在收尾时实际拦下一次「无活跃工单」的测试属性修复，补 T-1266 后放行——门禁按设计工作）。

## 批次 350（2026-12-31）—— 全库架构审查 9 候选按强度逐个消费（T-1242–T-1249）

基线 `6934b8d`（工作树干净）。用户指令：审校全库架构、给出优化候选、按强度顺序逐个优化直到清空（全自动）。三路只读勘察（Rust 核心/协议、GUI、Python 实验工具）+ 主会话独立核对；9 票逐一 commit，未改默认仿真路径、G1、`LS_*`、协议响应文本、冻结预注册与归档证据。

- **T-1242（`79e2293`，GUI）**：场景目录收归 `scenario` 严格校验单一 owner。`experiment` 删除第二份 `include_str!` + 裸 `Value` 读取（只校验 id、原样嵌入 plan），改走 `scenario::load_catalog_or_embedded()` / `ScenarioRow::to_json()`；磁盘目录非法时 `validate`/`plan_json` 明确报错，不再静默退化。新增计划场景对象与目录行逐字段一致测试。
- **T-1243（`f01ee8f`，Rust+GUI）**：路网文本与 Base64 编解码单一 owner。`network::decode_network_text` 统一 BOM/明文/base64 嗅探（容忍内部换行），`parse_network_text` 与 `NetworkDoc::from_text` 共用；`network::base64_util` 公开 `encode`/`decode`/`decode_strict`，GUI `netfile` 删除第二份 Base64 表（加密/解密保留严格解码的源码事实）。同文件此前「编辑器能打开、仿真跑不了」的带换行包装行为差消失；G1 输入为明文，逐字节不变。
- **T-1244（`c8296ba`，Rust 协议）**：`signal_api`/`road_api` 的属性白名单与投影改为同一声明表（名字 + 投影闭包），白名单从表派生；未知键不再可能命中「白名单有、投影漏」的静默 `null`/`{}` 分支。响应文本逐字不变（signal 39 / road 49 测试绿）。
- **T-1245（`dff44c5`，回合生命周期）**：结果族导出收成 `ServerState::dispatch_result` 唯一出口（内部仍走 `result_api::dispatch`，目录为构造期注入），删除 `with_recorder_dir`；协议层不再同时知道 `ServerState` 与 `result_api`。新增落盘目录注入与未认领返回 `None` 的行为测试。
- **T-1246（`e93aba9`，GUI）**：新增 `gui/src/geom.rs`（`length_lossy`/`length_strict`/`point_at`/`distance_to`），`render`/`inspect`/`replay`/`road_editor` 四份折线算术改为委托；四份实现在 `NaN`/退化段/单点上的语义差消除。GUI 475 tests。
- **T-1247（`f5a5e49`，实验基础设施）**：`sealed_matrix` 新增 `sealed_single`（单次封签、`reruns=0`、`resume`/`verify_only`/中断现场备份），封签读写统一为「写带换行、读 strip、字节比较」；`synthetic/matrix/evidence.py` 的 `load_or_run_sealed` 改为适配器（只保留 `sessions/` 布局与 `MatrixError` 类型），删除其第二套封签与未用 `write_new_json`。归档 `runs/synthetic_v1_formal` / `synthetic_v7_formal` 的 `--verify` 通过；新增 3 项 `sealed_single` 测试。
- **T-1248（`9c463b0`，统计契约）**：新增 `gui/src/stats.rs`，t 临界值表与 `benchmarks/vsl/repeat_stats.py::_T975` 逐项一致（含 40/60/120 档），`compare` 删除 15 点粗表（df=60 旧值 2.02133 → 2.000）；新增 Python 只读互校测试 `tests/test_stats_contract.py`：四份冻结驱动的内联表必须是共享表子集，共享表与 `analysis._t_critical_95` 精确解在 df<120 偏差 ≤3.5e-3、df≥120 ≤2e-2（正式判定仍以精确解为准）。
- **T-1249（`7e8b8ef`，结果分析）**：`CycleAnalytics::cycle_bounds` 收成补零桶与真实指标桶共用的单一迭代器，删除两份 `i < time; i += cycle` 循环；新增边界测试（time=25/cycle=10 ⇒ 末桶 `[20,30)`）。修正时恢复既有测试的 `#[test]` 标记（`gate --full` 的 `test_names` 段抓出，教训：插入测试时勿吞掉相邻属性）。
- **独立复核修复（`e10c218`）**：完整复核（约 33 分钟、逐行读 diff + 独立跑 Rust/GUI/Python 测试与两份归档 `--verify`）结论 **0 Critical / 0 Important / 3 Minor**，三条全部修复：① `result_stats` 新测试误留重复 `#[test]`（duplicate attribute 不进 `gate` 的 `warnings` 段，Rust 用例被重复注册）——删除重复属性；② `cycle_bounds` 的 `(time + cycle - 1)` 在 `i32::MAX` 周期（`phaseDuration` 原样接受）下溢出——桶数改 `i64` 计算并补最大周期边界测试；③ 旧 GUI 可能把场景目录原始行（标量百分比/缺省种子）嵌入 plan，续跑严格比较会误判「配置不一致」——新增 `scenario::normalize_scenario_row`，`plan_matches` 比较前按同一解析器规范化 `existing.scenario`，补 helper 与完整续跑测试。

**放弃/不立项（证据与理由）**：
- 三份新 VSL 驱动的 `_matrix`/`_stats` 成片重复：`runs/per_vehicle_v1/inputs.json`、`runs/segment_v1/inputs.json`、`runs/ramp_v1/inputs.json` 记录 `run.py` 自身 SHA-256，抽公共模块即破坏归档 `--check`；三文件保持字节冻结，未来新驱动用 `sealed_matrix`/`task_executor`。
- `network_edit` ADR-20 阶段 5 残余（16 族一行 CRUD 包装、`from_doc` 清单、`static_car_routes` 内存镜像）：当前无新增表族计划，宏生成公共 CRUD 的改动面与公共 API 风险高于收益；保留 ADR-20 分期。
- GUI `archive_probe`/面板 typed IO/`ViewState` 封装：需跨 3–5 个模块改测量或搬 UI 测试，收益未证；本轮不做。
- `gate` 段表/§4/pre-commit 单源：`DOCUMENTATION_STANDARDS` §2.7 要求新增独立 checker 先有实测失败案例并经用户批准，当前无失败案例；保持现状。
- 协议 test-only `ProtocolContract` 清单：与外部 211 断言/7 语料重复且会复制 golden；不立项。
- `signal` 表级 `&BTreeMap` 读面、`third_point` 三份：前者已有语义迭代器且强度不足；后者三处锚定不同源码语义（`computeIntersection` 中点兜底 vs `getIntersection` 返回 `None`），不强行合并。

**验证**：`python tools/gate.py --full --jobs 4` **15/15 PASS**（Rust 1177 passed / 1 ignored、warnings 0、G1 `447232A8…AB920EAB` / 89,437,420 B、proto 211/211、corpora 7/7、bands 7/7、`LS_*` 36、deps 空、churn 人写 43）；GUI `cargo test` 478 passed + 2 main；Python `unittest` 439 passed（skipped 4）；归档 synthetic matrix v1/v7 的 `--verify` 中封签/身份/清单/重算判定/元数据全部一致（`archive_only_ok`、`integrity_match`、`inventory_match`、`verdicts_match`、`meta_match` 均 true）；整体 `ok=false` 仅来自当前 HEAD 重建二进制与归档记录的程序 SHA 漂移（`program_status.drift`），不是封签/格式回归。

## 批次 349（2026-12-30）—— GUI 人工走查发现修复（T-1239–T-1241）

按 2026-12-30 GUI 人工走查记录与用户指示修复 W1/W2/W3；仅改 GUI crate（`gui/src/experiment.rs`、`gui/src/experiment/tests.rs`、`gui/src/road_editor.rs`、`gui/src/road_editor/ui.rs`），未改 `src/`、默认仿真路径、G1、协议、`LS_*`、场景目录或基准资产。

- **T-1239（W1，`465994a`）**：`summarize_attempt` 依据 `progress.jsonl` 最近 `run`/`task` 状态区分运行/排队/暂停/回放/校验/失败，`failed_task_error` 不再把运行期任务初始 `validation.ok=false` 当失败；真实失败保留原因。新增 2 项单测（六种历史状态夹具 + 无窗渲染历史行显示「运行」）。
- **T-1240（W2，`5e4535a`）**：场景模式禁用需求倍率、交互种子、需求种子与当前地图控件，切换进入场景模式清空当前地图并显示由 catalog 决定需求/种子的说明，切回 demands 模式恢复；既有互斥校验继续兜底。新增 2 项单测（模式切换与控件状态、无窗渲染说明与恢复）。
- **T-1241（W3，`1bb69fa`，用户定口径 a）**：接受保存经 `NetworkDoc` 规范 XML 全量重写；新增 `SAVE_CANONICAL_REWRITE_NOTICE` 在编辑面板常驻与保存前差异预览中明示未编辑字段数值文本可能归一化并补空默认属性。新增 1 项单测并验证面板与预览无窗渲染出现该提示。
- **验证**：`cargo test --manifest-path gui/Cargo.toml --release --locked` 469 passed + 2 main；`doc_sync --check`、`doc_standards_check --check`、`pool_cleanup_check --check` 通过；未运行 root 构建/仿真/Java（无 `src/` 与默认路径改动）。

## 批次 348（2026-12-30）—— 0.5.0 控制研究收尾结论（T-1238，零仿真）

用户指示做 0.5.0 收尾结论（零仿真，确认是否关闭第三阶段剩余协同控制并记录约束）。本轮只汇总既有归档与审计，不启动新仿真/Java/训练，不改 `src/`、默认标定、`LS_*`、协议或默认路径；新增 [0.5.0 收尾结论](research/control-research-0.5.0-conclusion-2026-12-30.md) 并同步路线图、README、`PROJECT_REFERENCE.md` §5.26、工单与日志。

- **结论**：0.5.0 控制研究按现有路线图与证据收尾——三阶段均未得到可重复稳定工程收益（第一阶段形成/消散脉冲成本上升且 Java 基准不可比；第二阶段 65/65 格无候选收益、反馈四场 `exit_guard`、脉冲全 `no_gain`；第三阶段逐车 VSL/分路段/匝道流量控制三项均 `no_engineering_benefit`，已有权限审计 63 组无窄正区域）；第三阶段第 4 项 VSL 与匝道协同控制因第 2/3 项均无单独收益、前置条件未满足而**不启动并随 0.5.0 关闭**；T-1058 保持暂停（恢复 6 条条件仅总成本定义满足）；TD-356/TD-357 维持候选且前置不成立。
- **记录约束**：未来任何控制研究重启需新独立 ADR 与用户批准，一次一种机制、Rust `ideal`、默认/G1 不变；冻结预注册与未见样本独立配对；总成本 CI 下界 >1%、逐场出口损失 ≤2%、可测交通响应、决策时仅用已知状态；协同控制额外要求 VSL 与匝道两种变体各自先通过独立预注册测试并显示可用收益；T-1058 须补齐路线图 6 条条件并处理 TD-357 偏差尺度。
- **验证**：`python scripts/doc_sync.py --check`、`python scripts/doc_standards_check.py --check`、`python scripts/pool_cleanup_check.py` 通过；零仿真/零代码改动，未运行 Java、RL 或 Rust 构建（纯文档维护按受影响范围验证）。

## 批次 347（2026-12-30）—— 匝道流量控制确认矩阵（ADR-51，T-1237）

用户 2026-12-30 在交接后指示继续第三阶段剩余候选（匝道流量控制；VSL+匝道协同按路线图条件暂不启动），按既有协议 `setLaneOpen` 独立 ADR 执行（ADR-51 限定范围：仅 Rust `ideal`、不改 `src/`/标定/`LS_*`/协议/训练、不跑 Java）。预注册、观察器、驱动与单测在接触 dev/确认种子前冻结；未新增环境开关或协议字段，G1 默认路径未改。

- **预注册与实现**：[预注册](benchmarks/vsl/ramp_control/PREREGISTRATION.md)、驱动 [run.py](benchmarks/vsl/ramp_control/run.py)、观察器 [vsl_ramp_matrix.rs](examples/vsl_ramp_matrix.rs)、单测 [test_vsl_ramp_matrix.py](tests/test_vsl_ramp_matrix.py)、可行性评估 [ramp-control-feasibility-2026-12-30.md](research/ramp-control-feasibility-2026-12-30.md)。复用 `demand_structure/profiles.py` 四个 highM 需求结构与派生网；4 场景 × 5 对新种子（66101..66105 / 76101..76105）× 3 臂（`fixed108`/`shared_vsl`/`ramp_gate`）= 60 格；开环 120 s 窗口（stagger 1200、ramp_pulse 1500、rapid_fall 1800、multi_cycle 900），闸门臂经 `lane_api::dispatch("setLaneOpen", ...)` 只写匝道入口 `(5,1)` 4 个「关 27 s / 开 3 s」周期，不写 RSU/共享表，每次写入经 `getSingleLaneInfo` 的 `isOpen` 回读校验；共享臂沿用 60 km/h 120 s 脉冲。
- **开发样本**：3 对新种子 36 格（`runs/ramp_dev/`）全部通过守恒/到达/先验 traffic/共享表不变/闸门重放校验，`--check` 离线重算通过；闸门臂四场 `stagger inconclusive`、`ramp_pulse no_gain`、`rapid_fall no_gain`、`multi_cycle inconclusive`，机制对比 `rapid_fall ramp_better`、其余 `inconclusive`——只验观察器/驱动，不进确认统计。
- **确认矩阵**：60 格（`runs/ramp_v1/`）全部有效、无重跑/补种子，输入指纹前后一致，`--check` 通过。总判定 **`no_engineering_benefit`**：闸门臂 vs 恒 108 四场全 `no_gain`（gain% 均值 −0.22% 至 +0.66%，最大出口损失 0.49% <2%）；相对 `shared_vsl` 主比较 stagger ΔC −17,220.5 [−27,709.3,−6,731.8]、ramp_pulse −21,967.8 [−33,491.5,−10,444.1]、multi_cycle −18,073.2 [−26,515.8,−9,630.6]（均 `ramp_better`），rapid_fall −7,618.4 [−17,676.1,+2,439.3]（`inconclusive`）；三场 `ramp_better` 源于共享 VSL 相对恒 108 增加成本（shared_vsl gain% −0.51% 至 −3.47%），而非闸门臂优于恒 108。闸门动作可测：动作窗 4 窗关闭 1,080 tick、每格总写入 9 次、ramp 入网 33.6–46.0→8.0 辆/格、控制区均速 28.8–39.6→33.9–71.2 km/h；ramp 入口等待增加与主路等待减少几乎相抵。报告见 [REPORT.md](benchmarks/vsl/ramp_control/REPORT.md)。
- **边界**：结论只适用于 4 个 highM 需求结构、5 对新种子、该开环 4×（关 27 s/开 3 s）闸门规则、目标 `(5,1)` 与 `LS_DEMAND_STACK` 关闭的 Rust `ideal` 语义；`setLaneOpen` 是入口车道开闭而非逐车计量放行 API；不外推到其他规则/周期/目标、闭环策略、逐车计量、无线模式、Java 或长期 `LS_*`；VSL 与匝道协同控制未启动。
- **验证**：`python -m unittest discover -s tests -p "test_*.py"` **433 passed（skipped 4）**（新增 7 项闸门矩阵单测）；`doc_sync --check`/`doc_standards_check`/`pool_cleanup_check` 通过；`cargo build --release --locked --example vsl_ramp_matrix` 与示例测试通过；未运行 Java、RL 训练或发布。`python tools/gate.py --full --jobs 4` 15/15 PASS（warnings 0、Rust tests 1173 passed / 1 ignored、G1 `447232A8…AB920EAB` / 89,437,420 B、proto 211/211、corpora 7/7、bands 7/7、switches 36、deps 空、churn +102/−5）。
