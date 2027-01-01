# DEV_LOG —— liikesim-rs 开发记录

> 批次 365 及以前已滚入 [devlog/2027-01-batches365-347.md](devlog/2027-01-batches365-347.md)；索引见 [devlog/INDEX.md](devlog/INDEX.md)。

## 批次 369（2027-01-01）—— GUI 发行包启动不再弹控制台黑窗（T-1301）

来源：用户反馈 GUI 版发行包启动后弹黑色控制台窗口。

- **根因**：`gui/src/main.rs` 没有 `#![windows_subsystem]`，release exe 是 console 子系统，双击或从资源管理器启动都附带控制台窗口。
- **改动**：加 `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`。release 变 GUI 子系统（PE 可选头 subsystem=2，实测），debug 仍 console（`cargo run` 看输出）。
- **实测坑**：GUI 子系统 exe 在 PowerShell 的**赋值捕获**（`$o = & exe ...`）与 `>`/`*>` 文件重定向下拿不到任何输出（PowerShell 对 GUI 子系统程序不等待、不建重定向）；直连调用、管道（`| Out-String` / `| Out-File`）与 Python `subprocess` 管道正常。`package_gui_dist.ps1` 原来正是赋值捕获取 `--help` 横幅，首跑直接 throw「横幅与版本不一致：；」。改为 `(& $exeSrc --help 2>&1 | Out-String)` + 切行取首行。
- **验收**：`package_gui_dist.ps1 -OutputDirectory <tmp>` 五步通过（横幅 1.0.5 / commit e63658c、zip 7 条目与哈希）；`tools/gui_smoke_check.py --archive <zip>` 对最终 zip 真窗口冒烟 PASS（557 帧、`avg_fps=72.1`、18 辆车、peak 109.9 MB、growth 0.99 MB）；GUI crate 510 测试全过；四道文档门禁绿。
- **文档**：`scripts/gui_dist_usage.md` 增「没有控制台黑窗」一节，写明 PowerShell 直连与管道有输出、`>` 与赋值捕获取不到。
- **边界**：只改 release 的 PE 子系统与打包取横幅方式；仿真核、协议、`LS_*`、G1 零变化。cmd 直连运行 `--help` 看不到输出（GUI 子系统不附加控制台），改用 PowerShell 或管道。

## 批次 368（2027-01-01）—— 第二张非 highM 路网与校验层缺陷（T-1300）

来源：用户要求把 `consecutive_merge_diverge` 也加进 profile 跑一个原型。首跑暴露了 T-1299 的残留缺陷：校验层仍在硬校验 highM 的吞吐出口。

- **profile**：`benchmarks/vsl/networks/consecutive_merge_diverge.json`（9 条路、三入口三出口）。映射 `edges=[1,2]`、`target=[3]`、`ramp_edge=7`、`ramp_extension_edge=2`/`lane=3`、`downstream_edge=6`、`throughput_edge=6`。第二匝道 8 与两个侧出口 9/10 记在 topology 里但不进训练观测（训练 schema 只支持一组 ramp/downstream）。
- **缺陷（实测）**：首跑 `wrong client configuration`。`run_contract.validate_run_folder` 的必填字段里 `throughput_edge` 取 `pc.default_timing()`（highM 的 4），`rsu_id` 写死 `RSU_1`。`multi_entry_exit` 的吞吐出口恰好也是 4，所以 T-1299 没暴露这一层。
- **修复**：拆出纯函数 `required_client_config(speed, seed, *, timing, rsu_id)`；`validate_run_folder` 接受 `timing`/`rsu_id` 关键字；`sweep._validate` 传 profile 的冻结时序与 RSU 编号。highM 路径不传时仍取默认，行为不变。
- **实测（`consecutive_merge_diverge`）**：`status=done`，仿真到 3600 s，114 窗，`mean_reward=0.0507`，回合耗时 22.0 s；`throughput_edge=6` 写入任务 config。证据 `.scratch/t1299/cmd2/`。
- **测试**：`TestRequiredClientConfig` 3 条（默认 highM、profile 覆盖、缺省回退）；`test_every_shipped_profile_loads` 遍历 `networks/*.json`，坏 profile 不得入库。`test_run_contract` + `test_plan_contract` + `test_vsl_sweep` 37 passed。
- **边界**：`consecutive_merge_diverge` 的 RSU 圆（r=500）只覆盖 road1 末端约 60 m，vsl 区域样本稀疏；这是路网几何与 RSU 位置的既有事实，不是本票改动引入。`cross_engine.py` 仍拒 `net_path`；非 highM 仍无轨迹验收带。

## 批次 367（2027-01-01）—— 路网口径 profile：非 highM 路网进入实验管线（T-1299）

来源：用户要求「让本项目适配其它路网的实验仿真」。转译为：把实验管线对路网假设的硬编码提升为显式 profile，让计划、驱动/观测、分析、验收四面由 profile 驱动。前一轮 T-1298 的 C 段判否（`rsu_collector.py:111` 报「通信观测道路不存在」）是起点。

- **调研结论**：训练程序早已参数化，九项路网口径全部是 CLI 参数（`--rsu_id`、`--edges`、`--mainline_lanes`、`--target`、`--ramp_edge`、`--ramp_extension_edge`、`--ramp_extension_lane`、`--downstream_edge`、`--throughput_edge`），默认值全是 highM。缺口在本仓 `sweep.py` 只传 `--throughput_edge`，其余靠训练程序默认值；`plan_contract` 又把 timing 冻结成 highM 一组常量。
- **结构约束（实测）**：训练程序 `common/arguments.py:185-189` 要求五区域互不重叠且 `ramp_extension_edge ∈ edges`、`ramp_extension_lane ∉ mainline_lanes`。`ramp_merging` 只有 4 条路（主线 1、合流 2、出口 3、匝道 4），主线与合流段是同一条，映射不出互斥的 `edges/target/ramp/downstream`，实跑在 argparse 阶段 exit 2（「奖励路段不能重复」）。首样本因此改用 `multi_entry_exit_highway`（6 条路，主线入口 1 + 匝道入口 5 → 合流前 2 → 合流后 3 → 出口 4/6），与 highM 同构。
- **实现**：新增 `benchmarks/vsl/networks/<id>.json` 口径 profile（schema v1）：绑定路网 `canonical_path`/`bytes`/`sha256_file`，`topology` 四角色（`mainline`/`ramp`/`merge`/`downstream`），`trainer` 九项观测参数，`timing` 为 per-network 冻结时序（键集与正式时序相同、`fixed` 必须为 true）。`plan_contract` 新增 `load_network_profile`/`trainer_cli_args`/`repo_root`/`validate_profile_timing`，`normalize_plan` 接受 `network` 并把 profile 的 `timing` 与 `canonical_path` 注入计划；`sweep.py` 按任务携带的 profile 生成训练程序命令行。指纹、未知道路、车道越界、角色缺失都在装载期拒绝。
- **实测（`multi_entry_exit`）**：`sweep.py --plan`（`demands=[100]`、108 km/h、重复 1）→ 任务 `status=done`，仿真到 3600 s，114 窗（`windows.jsonl` 115 行含表头），`mean_reward=0.1167`，回合耗时 14.7 s。`--edges 1 2 --target 3 --ramp_edge 5 --ramp_extension_edge 2 --ramp_extension_lane 3 --downstream_edge 4 --throughput_edge 4` 全部由 profile 派生。证据 `.scratch/t1299/mee/`。
- **回归**：`tests/test_plan_contract.py` 新增 6 条（指纹绑定、未知道路/车道拒绝、错误指纹、profile 计划归一化与幂等、`network` 与 `net_path` 冲突、无 profile 时 highM 冻结时序不变），`test_plan_contract.py` + `test_vsl_sweep.py` 25 passed。highM 默认路径无 `network`/`net_path` 键，`timing` 与 `plan_defaults.json` 逐字段相同。
- **未改**：训练程序（仓外，零改动）、仿真核、协议、`LS_*`、G1。`cross_engine.py` 仍拒绝 `net_path`（自选路网暂不能跨引擎对拍）；非 highM 仍无轨迹验收带；`analyze.py` 的 114 窗判据与时序绑定，本样本仍是 114 窗因而成立，但 `max_sim_time` 改变时需同步。

## 批次 366 预研（2027-01-01）—— T-1298 自选路网可行性（已结）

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
- **后续**：D 段边界沿用既有事实（非 highM 无轨迹验收带；`cross_engine.py` 拒 `net_path`；分析口径未在非 highM 上验证）。三档派生路网在 `.scratch/t1298/`，未入库；原型脚本曾提交到本地分支 `prototype/t1298-net-readback`（`80b01d8`），2027-01-01 用户裁决删除，未推送远端。

