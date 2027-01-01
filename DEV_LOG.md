# DEV_LOG —— liikesim-rs 开发记录

> 批次 365 及以前已滚入 [devlog/2027-01-batches365-347.md](devlog/2027-01-batches365-347.md)；索引见 [devlog/INDEX.md](devlog/INDEX.md)。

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
- **后续**：D 段边界沿用既有事实（非 highM 无轨迹验收带；`cross_engine.py` 拒 `net_path`；分析口径未在非 highM 上验证）。三档派生路网在 `.scratch/t1298/`，未入库；原型脚本在分支 `prototype/t1298-net-readback`。

