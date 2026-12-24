# LiikeSim-rust

LiikeSim（`com.nj.simapp` 微观交通仿真）的 **Rust 重写**：实现 7000 端口 socket 协议，让 `训练程序/main.py` 零改动接入，跑 baseline / train 闭环；当前以 `serve` 服务形态交付。

受控配对实测（2026-12-18，3 对交替，标准 3600 s 单回合；基准二进制 `2c9ecba`）：Rust 中位 **42.5 s**（37.6–50.3 s）vs 原版 **2231.9 s**（2221.8–2274.4 s），约 **44–61×**（中位 52.5×）；原版 GC 暂停仅占墙钟 **0.54%**。100 回合训练实测 2.2 h（中位 64.4 s/回合，含训练与客户端开销）。详见 `benchmarks/2026-12-17-paired/REPORT.md`。

## 当前状态

- Socket 协议 **68 条命令全部实现**（含 11 条 legacy，见 `wiki/socket-api.md`）。
- 验收 **6/8**：轨迹 7 项 **6/7**（唯一 ✗ `mean_vehicle_count`）；e2e 第 8 项 `mean_reward` 按 ADR-11 冻结（当前默认实测 −6.0457）。逐项现值见 `PROJECT_REFERENCE.md` §2.2。
- 默认构建确定性（sd = 0），基线指纹 `447232A8…AB920EAB` / **89,437,420 B**（权威值见 `PROJECT_REFERENCE.md` §2.3）。
- 活跃工单 0（批次 185 已完成画布交互增强：车辆路径标记的画布拖拽移动与右键删除（`pick_car_route_marker` / `begin/move/end_car_route_marker_drag` / `remove_car_route_marker`）、画布右键新增 RSU（`canvas_add_rsu_at`），两个开关默认关闭；批次 184 已完成撤销/重做栈持久化：编辑器会话整栈（`baseline`/`current` 快照 + `undo`/`redo` 栈 + `model_dirty`）落到 `<config_dir>/editor_session.json`（`version: 1`，FNV-1a 64 源文件指纹，临时文件+rename 原子写；防抖 0.5 s + max-wait 2.0 s 写盘、退出强制冲刷、会话干净且双栈空则删文件；损坏/版本不符/路网文件被外部改动一律丢弃）+ `resolve_close(Discard)` + `ExitApp` 删除已落盘会话（ADR-19）；批次 183 已完成 trunkLine / droneRoutes 编辑：主库 `TrunkLineEdit`（`<root>` 直接子元素 `<trunkLine>` 6 属性：`trunkNo`/`trunkName`/`maxEdgeClo`/`minEdgeClo`/`maxEdgeId`/`minEdgeId`，多条时最后一条生效、删除后前一条接任、`trunkNo == 0` 拒绝）+ `DroneRouteEdit`（`<droneRoutes>/<droneRoute>` 8 属性：`startTime`/`endTime`/`dno`/`dName`/`start`/`end`/`speed`/`height`，`dno` 唯一正整数、`endTime >= startTime`、`speed`/`height` 有限非负、删空且无未知子节点移除段）+ GUI「干线（trunkLine）」「无人机航线（droneRoutes）」折叠表；批次 182 已完成斑马线编辑：主库 `ZebraCrossingEdit`（`<pedInfos>/<zebraCrossings>/<zebraCrossing>` 9 属性增删改查、空可选属性写回移除、路段/行人区引用校验）+ GUI「斑马线（zebraCrossings）」折叠表；批次 181 已完成行人区/行人输入编辑；批次 180 已完成路段搜索与几何吸附；批次 179 已完成历史记录菜单；批次 178 已完成期望速度编辑；批次 177 已完成排队计数器编辑；批次 176 已完成断面编辑；批次 175 已完成绿化带编辑；批次 174 已完成左下角路网对象数据列表；批次 173 已完成结果分析自动刷新；批次 172 已完成检查器扩展（五类目标）；批次 171 已完成路口编号（`NodeView.position` + schema 6 + ADR-18）；批次 170 已完成 RSU 静态编辑；批次 169 已完成高倍速 0.5–60x + 批量步进/帧节流；批次 168 已完成检测器实时值上屏 + ADR-17；批次 167 已消费 TD-238；批次 166 已完成 NMV 上屏；批次 165 已完成车辆路径画布选线；批次 164 已完成车辆路径编辑表；批次 163 已完成 GUI 独立发布包与信号配时 XML 导入/导出；拓扑交互决策文档见 `research/gui-topology-decision.md`（未立项、不写码）；技术债候选区 11 条待立项（TD-239–249，含期末架构审查 C1–C4）），技术债候选见 `TECH_DEBT.md`；详见 `TO-TICKETS.md` / `TECH_DEBT.md`。

## 范围与边界

- **支持**：base64 包装的路网 XML；Krauss 跟驰、LC2013 换道、zipper 合流、信号相位、VSL、BSM；`--dt` 默认 0.1 s（允许 `0 < dt < 1 − 1e-9` 的任意步长，非整除步长亦按累计步数计时）；结果落盘默认 `C:\simfiles\`（`--result-dir` 可覆盖）。
- **尚未实现**：原版 JavaFX 桌面程序未逐控件复刻；独立 `gui/` crate 已提供 Rust 原生查看器、运行期控制、结果分析与 G4 路网编辑（标量字段、NMV 输入表、应急车道勾选、路段控制点几何编辑与画布拖拽预览，保序 XML 写回与校验；NMV 运行时已随批次 161 按原版完整复刻）；`laneNum` 四模式增减、节点坐标表与连接器重建已于批次 156（T-911）补齐；画布拖动节点联动路段端点仍未立项（见 `TECH_DEBT.md`）；编辑器体验已补齐撤销/重做、保存前差异预览、快捷键、脏关闭确认、最近编辑列表、信号配时 XML 导入/导出、车辆路径与静态路径表（批次 164）及画布选线（批次 165：右键起点/终点、双击复位起点、画布叠加层）；GUI 独立发布包与验证闭环见批次 163（`scripts/gui_dist_usage.md`、`tools/gui_smoke_check.py --archive`）；NMV 已上屏（批次 166：`FrameView.nmv`、`VIEW_SCHEMA_VERSION` 4、GUI 图层开关与 `draw_nmv`；见 `research/gui-gap-and-roadmap-2026-12-21.md`）。
- 默认基准只针对 `runs/highM_decoded.xml`；其它/合成路网需自行验证。

## 快速开始

```powershell
$NET = "D:\Desktop\ai-course\高速公路_RSU_学生版（本科）\训练程序\roadNet\ramp_merge_2_zadao_highM.xml"

# 编译 + 测试
cargo build --release
cargo test --release

# 1) 启动服务（无窗启动：cscript //nologo scripts\start_sim.vbs $NET 7000）
.\target\release\liikesim-rs.exe serve --net $NET --dt 0.1 --port 7000

# 2) 另开终端运行训练程序（与原版 jar 命令一致）
cd "D:\Desktop\ai-course\高速公路_RSU_学生版（本科）\训练程序"
D:\Desktop\ai-course\venv38\Scripts\python.exe main.py --mode baseline --net $NET `
  --baseline_speed_limit 108 --max_sim_time 3600 --preheat 180 --ctr_period 30 `
  --simulator_dir D:\Desktop\ai-course --output <输出目录>
```

## GUI 查看器、运行期控制与结果分析（G0/G1 + G2 + G3）

顶栏用 **观察 / 编辑 / 分析** 切换视图。三者共用一张地图，切换时仿真继续，草稿和撤销记录保留。编辑旁的圆点表示有未保存的修改。需要结束编辑时点「关闭编辑」，有改动会先询问。

- **观察**：点底部「路网对象」中的可选行，地图定位到该对象，右侧显示详情。地图直接点选只改变选择。青色线标出选中路段，金色圈标出对象位置。双击地图恢复全图，平移、缩放或主动定位后保留视角。
- **编辑**：点地图路段切换几何草稿，或从「选中路段」下拉框反向定位地图。「定位编辑路段」可重新居中。编辑器和地图打开不同文件时停用联动。
- **分析**：点地图路段填入周期图路段号，换路段后重新选车道。也可手填路段号再点「地图定位」。只有已加载且有可用几何的路段能定位。过期快照须先刷新才能导出。

编辑和分析视图中，地图左键只选路段，方便选中车流下方的道路。要点选车辆或信号灯，请切回观察。

独立 crate `gui/`（`liikesim-gui`，eframe/egui 0.38.1，曲线用 `egui_plot` 0.39.0）不依赖主库 CLI，直接消费 `StaticView` / `FrameView`。当前能力：打开默认路网（或顶栏「打开路网…」界面内对话框切换路网）；支持播放/暂停/单步/复位与 0.5–60x 速度；地图（车道/连接器）与车辆旋转矩形只读刷新，播放时按两帧位移外推平滑移动；点击地图对象（车辆/信号灯节点/采集点/路段/RSU）选中并在检查器面板显示详情（车辆高亮）；信号灯/相位时钟面板（静态与帧侧信号节点并集，地图上连接器末端显示灯位圆点）；底部事件面板（发车/到达，环形 200 条，epoch 变化清空）；右侧实时曲线（速度/加速度/均值，最近 600 帧）；界面中文字体由嵌入的 Noto Sans SC OFL 子集提供（`gui/assets/`，不依赖系统字体）；状态栏显示时间、seq、车辆数、`view_frame` 耗时、帧率、schema 版本与 epoch。G2 运行期控制：顶栏「运行期控制」打开浮窗，经 worker 线程下发并显示结果（最新在前，上限 50 条），成功时以同 seq 刷新帧就地更新视图；覆盖信号相位/状态/时长、车道限速/开闭/限行、RSU 目标限速、障碍物添加（落石）、行人添加/移动/移除（行人写命令为待落地，推进一个仿真步后生效）。G3 结果分析与导出：顶栏「结果分析」打开右侧停靠面板；「刷新」向 worker 请求结果快照（不推进仿真），显示时刻/车辆数/排队行/轨迹行与检测器快照；「导出 CSV」经主库 `result_api::dispatch("showSimulationResult", …)` 将与 socket 路径字节同源的 `-simQueue.csv`/`-simTrajectory.csv` 写入导出目录（默认 `C:\simfiles\`，可编辑）并显示本次新增文件；九类全局图（六类：排队长度、路段平均速度、路段投放车辆数、路段平均行程时间、断面流量、断面平均速度；批次 157 新增：相位通行能力、相位延误、路口总延误时间）与按选定路段/车道号追加的三类周期图（周期-最大排队长度、周期-延误指数、周期-停车次数）用 `egui_plot` 绘制，单图可导出 SVG/PNG（零新依赖自实现，不画 PNG 文字）；批次 157（T-913 / TD-230）起主库 `src/result_stats.rs` 只读观察者提供相位/周期统计，「导出周期 CSV」按需写 `<millis>-simdelay.csv` / `<millis>-simStopTimes.csv`（socket `showSimulationResult` 仍只写 queue/trajectory 两文件；口径边界见 `reference/known-differences.md` #41）。G0-3 决策门已完成（`research/gui-g0-3-decision.md`：4x 真实窗口 20 s ≈ 67.6 fps / 114 MB ⇒ Go G4）；批次 209 新增「实验任务」浮窗（`gui/src/experiment.rs`）：可选 highM 需求/限速/交互种子、Python 种子、需求种子（default 或十进制 u64，ADR-23）、重复数、输出目录、并发与端口（时序只读，与 sweep 校验/重放一致），后台线程顺序执行 `sweep.py --plan`、`analyze.py --replay` 与 `analyze.py`（计划与日志留在 `attempt-N` 根，sweep 数据写到未创建的 `attempt-N/data` 子目录），显示排队/运行/回放/校验/完成/失败/已取消、进度与日志；取消只杀本任务进程树，重试写新 `attempt-N` 目录，只有三段成功且 `analysis.json` 的 `complete=true` 与 `dashboard.html` 齐全的 `Done` 才能打开 `data/dashboard.html`；回放/校验失败或未通过校验不判完成；结果面板对过期快照醒目标注并禁用导出，CSV 导出携带 epoch/seq 守卫（worker 不一致拒绝），播放→暂停且面板可见时自动刷新；车道 m/s 与 RSU km/h 显示换算；G4 路网编辑第一段（批次 153）：顶栏「路网编辑」打开左侧停靠面板，按当前路网路径加载保序文档（base64/明文），三张表编辑路段/车道/NMV 输入并显示脏标记；「保存」一次性校验后原子写回并经 worker `LoadNetwork` 重载，失败不改磁盘；「另存为」切换会话路径；应急车道勾选按原版写 `inputLeftLine`/`inputRightLine` 的 `{length},S,WHITE;` 并经新增 `SetLaneEmergency` 即时驱动仿真核（flag 不落盘，reload 后回到非应急，与原版一致）；非空 `<nonMotorizedVehicles>` 输入表在 worker 绑定确定性 NMV 运行时（空表不绑定；socket 5 条命令仍保持既有未绑定契约 #38）；设计矩阵、已完成范围与第二段拆票见 `research/gui-g4-road-editor-matrix.md`。G4 第二段第一刀（批次 154，T-910）：主库 `RoutePoint`/`RouteUpdate.geom`/`RouteEdit.geom` 支持读改校验并写回 `route.geom`（`[x,y,z;…]`）同步 `length`（折线二维总长），非法几何（少于 2 点、非有限坐标、零长）阻断保存且磁盘不变；GUI 面板新增「路段几何（控制点）」区（选路段、x/y/z 数值编辑、插入/删除点，至少保留 2 点），勾选「地图拖拽控制点」后画布以金色折线/圆点覆盖层预览并支持拾取拖拽（12 px 阈值，拖拽时不平移底图），仅几何被改动时保存才重写 `geom`/`length`（标量保存保留原文本）；不涉及 `laneNum` 与连接器重建，默认路网/G1 不变。G4 编辑器体验补齐（批次 155，T-912）：`RoadEditor` 增加基于快照的撤销/重做（上限 100 步，画布单次拖拽合并为一步，恢复草稿/几何/应急线属性/NMV，撤销重做后同步 worker 应急标志，保存/另存为/重载/打开成功后清空历史）；「保存」「另存为」先弹「保存前差异对比」窗（逐项列出相对最近保存基线的路名/车道/几何/应急线属性/NMV 差异，确认后才经 `save_and_validate` 写盘，取消不落盘）；快捷键 Ctrl+Z 撤销、Ctrl+Y 或 Ctrl+Shift+Z 重做、Ctrl+S 打开保存预览；窗口退出、收起编辑面板、重新载入或打开最近文件时若有未保存修改先确认（保存并继续 / 放弃修改 / 取消，保存失败不关闭）；「最近编辑」内存列表（最新在前、去重、上限 8）记录打开/另存为成功的路径并可点击切换（窗口关闭即清空，不落盘配置）。批次 162（T-918）：① 画布叠加层补全——顶栏「图层/标注」开关控制车道运行期覆盖层着色（封闭红/限行紫/限速琥珀）、障碍物（落石多边形）、行人（点+速度方向）、RSU 覆盖圆、数据采集点菱形标记（沿所属车道中心线按 `location` 弧长取点）、路段编号与连接器灯位号标注、比例尺（10/20/50/100 m，默认 50 m）；叠加层画在路网之上、车辆与信号之下，计数进 `OverlayStats`；② 路网编辑面板新增三张可折叠表：车辆输入（`<carInput>` 十属性增删改，嵌套 `<vehicleProperties>` 原样保留）、数据采集点（`<capturePoint>` 六属性）、信号配时（`<signalTiming>` 八属性，只改静态 XML 不改运行期信号），走同一 `EditorCommand` 命令状态机/撤销栈/差异预览/原子保存；③ 顶栏「文件工具 → 加密/解密…」对话框（明文 XML → Base64 同目录 `<名>-encrypt.xml`；Base64 → 明文同目录 `<名>-decrypt.xml`，语义照原版 `XMLBinaryConverter`）；④ 最近打开与最近编辑写入应用配置目录 `prefs.json`（`%APPDATA%\liikesim-gui\`，可用 `LIIKESIM_GUI_CONFIG_DIR` 覆盖；变化后防抖约 0.8 s 写盘，损坏/缺失回落空列表）。

```powershell
# 在仓库根目录构建（独立 Cargo.lock，--locked 可复现）
cd gui
cargo build --release --locked
cargo test --release --locked
cargo test --locked                              # debug 档（egui/epaint debug 断言也须绿；批次 163 起）

# 启动窗口（默认 runs/highM_decoded.xml；发布包内回落到随包 sample/m4_with_dcp.xml；--net / --dt 可覆盖）
.\target\release\liikesim-gui.exe
.\target\release\liikesim-gui.exe --net ..\runs\highM_decoded.xml --dt 0.1

# 可复现窗口冒烟（G0-3 决策门）：自动播放 N 秒，打印 [smoke] 帧数/接受帧/时刻/车辆后关窗
.\gui\target\release\liikesim-gui.exe --net runs\highM_decoded.xml --smoke-seconds 20 --smoke-speed 4

# 自动检查窗口冒烟 + WorkingSet 阈值（批次 158）：
python tools\gui_smoke_check.py --exe .\gui\target\release\liikesim-gui.exe --net runs\highM_decoded.xml --seconds 8 --speed 4

# 发布包干净解压窗口冒烟（批次 163 / T-919A）：
python tools\gui_smoke_check.py --archive dist\liikesim-gui-0.1.0-win64.zip --seconds 4 --speed 4
```

窗口操作：拖拽平移、滚轮以指针为锚缩放、双击适配路网（车辆路径画布选线开启时双击同时复位为起点态）；车辆路径折叠区勾选「画布选线」后，右键路段中心线附近创建车辆路径起点 / 给当前父追加静态路径终点，再次双击复位起点；「图层/标注」菜单可开关非机动车（NMV）等图层；关闭窗口后进程干净退出。实测（2026-12-21，默认路网）：`--bench 1000` 的 `view_frame` p50 ≈ 5.9 µs / p99 ≈ 11.1 µs、16,761 steps/s；窗口 4x 播放 20 s 真实 UI 平均 67.6 fps、接受 646 帧、sim_time 64.5 s、工作集 113.1→113.6 MB（G0-3 决策记录见 `research/gui-g0-3-decision.md`）。GUI 验证自动化（批次 158，T-914 / TD-228+TD-229）：`--bench` 追加无窗 egui 布局 + tessellation 实测（`ui_egui_us` / `ui_egui_shapes_mean` / `ui_egui_vertices_mean`，不打开窗口）；`tools/gui_smoke_check.py` 启动真实窗口冒烟并解析 `[smoke]`、周期采样 WorkingSet、按阈值判定（exit 0/1/2，`--self-check` 17 条含归档解析/路径穿越/绝对路径/盘符/坏 zip/缺 exe 拒绝）；CI `gui` job（windows-latest）执行 GUI release build/test、**debug test**（批次 163 起）与无窗布局基准（GPU 上屏耗时、真实窗口与 CI 真实窗口仍由本地/人工/`--archive` 复验）。

批次 163（T-919A–C）：① GUI debug 套件 18 条 `TexturesDelta` 失败根因修复——无头 `egui::Context::run_ui` 返回的 `FullOutput` 被丢弃时 `textures_delta` 未清空，epaint 0.38.1 在 debug Drop 断言 panic；新增 `gui/src/lib.rs` 的 `run_ui_headless` 清空增量，22 处测试调用与 `bench.rs` 生产无头输出统一走该 helper 并加回归测试，debug/release GUI 测试均 166 全绿；② GUI 独立发布包 `scripts/package_gui_dist.ps1` → `dist\liikesim-gui-0.1.0-win64.zip`（exe/使用说明/OFL/样例路网/BUILD_INFO/SHA256SUMS；不改 headless 包），干净解压可启动、打开随包或用户指定路网并正常退出，`gui/src/lib.rs` 的 `default_network_path` 增加 exe 同目录 `sample/m4_with_dcp.xml` 回落；③ 信号配时 XML 导入/导出：主库 `NetworkEditModel::export_signal_timing_xml` / `import_signal_timings_xml`（原版 `<root><signalTimings><signalTiming .../>` 8 属性格式；明文/Base64/整份路网输入；6 必填属性 + `pedPhaseState`/`offset` 缺省；失败原子不改文档/表/dirty；真实样例 `tools/golden/timing_xml/example_timing_zl.xml` 8 条可往返；属性转义复用 `network_doc::escape_attr`，含换行/制表符字符引用）；GUI 信号配时折叠区新增「配时 XML」路径输入与「导入配时 XML」「导出配时 XML」按钮（导入入撤销快照、失败提示且不改表；空表/空路径/目标已存在/目标为当前路网均拒绝导出；临时文件+重命名写入）。

批次 164（T-920A/B，车辆路径编辑 P1-4）：主库 `NetworkEditModel` 新增 `CarRouteEdit` / `StaticCarRouteEdit` 视图（`car_routes()` / `static_car_routes(index)`）与 `add/update/remove_car_route`、`add/update/remove_static_car_route`；`carRouteNo` 全局唯一、同父 `staticCarRouteNo` 唯一、`static.carRouteNo == parent`、`roadNo`/`desRoadNo` 必须存在于路段表、`volume` 非负整数（真实样例 raw 值可 >100；原版读取时按同父累计截断，本保序编辑器不截断）、`location` 有限非负、`nodeId >= 0`，父编号更新级联子编号，未知属性/子元素保留，失败原子不改文档/表/dirty；GUI 路网编辑面板新增「车辆路径（carRoutes）」折叠区（父行字段 + 应用/删除 + 新增行，按父展开静态路径子表含相对流量合计与原版截断语义提示，草稿编辑触发关闭确认，差异按编号匹配），命令走既有 `EditorCommand` 撤销/差异/保存链路。画布点选路段序列后置；NMV 上屏（需 `FrameView` schema 升级 + ADR）仍未立项。

批次 165（T-921A–C，车辆路径画布选线）：主库 `RouteEdit` 增只读 `type_id`（`typeId`，缺省 0）；GUI 车辆路径折叠区新增「画布选线（右键路段：起点/终点；双击复位起点）」复选框与状态提示。右键点击路段中心线 12 px 内：起点态创建父 `carRoute`（编号 max+1、`车辆路径{n}`、`nodeId` = 路段 `downNodeId`、`location` = 点击点沿车道中心线弧长），终点态给活动父追加 `staticCarRoutes`（编号 max+1、`静态车辆路径{n}`、`nodeId` = 父、`location` 弧长、同父 `volume` 按原版整数平均分配 `ratio=100/n`/末条取余：1→100、2→50/50、3→33/33/34）；`typeId∈{6,8,9}`（进口道/隧道/收费站）起点/终点均拒绝并提示；失败经 `EditorSnapshot` 回滚模型/草稿/dirty，一次成功落一步撤销；画布绘制品红起点/蓝色静态路径跨路短线 + 圆点 + `CR`/`SR` 标签（缺路段/车道/超里程计 skipped）；表格改父编号/删父/撤销后活动父自动同步或回退起点态；不改 `FrameView`/`VIEW_SCHEMA_VERSION`/默认仿真路径。原版起点 `typeId` 分支漏 `return`（弹提示后仍创建）与编号取「最后一条+1」的差异已在代码/路线笔记记录并修正。

批次 166（T-922A–B，NMV 上屏 P1-5）：主库 `FrameView` 新增 `nmv: Vec<NmvView>`（`id`/`x`/`y`/`angle`（度）/`speed`/`type_id`/`external_controlled`，按 id 升序，只读投影 `NmvRuntime::agents()`；无运行时/无个体为空表），`VIEW_SCHEMA_VERSION` 3→4 且旧 schema 1/2/3 被拒（ADR-16）；`SOURCE_FIELD_BINDINGS` 增 `NmvAgent → NmvView`（`physics` ignored）18 条/17 DTO；GUI 新增 `LayerOptions.nmv`（默认开）、`OverlayStats.nmv_drawn/nmv_skipped`、`draw_nmv`（圆点 + 朝向短线、外部控制个体外圈、非有限坐标/角度计 skipped）与「图层/标注 → 非机动车（NMV）」复选框；不改 `src/sim.rs`/`Cargo.*`/`LS_*`，G1 逐字节不变。

批次 167（T-923A–B，TD-238）：四张既有编辑表（NMV / 车辆输入 / 数据采集点 / 信号配时）的未应用草稿编辑（已有行与新增行）经 `.changed()` 置 `draft_table_changed` → `session.draft_dirty = true; mutated = true`（推撤销快照），关闭面板/退出触发未保存确认；`EditorSnapshot` 纳入 `new_*` 表单草稿与 `new_connector`；新增 headless egui 测试 `table_draft_edits_mark_dirty_and_guard_close`（`Event::Text` 覆四表 8 case + Cancel/撤销重做）。

批次 168（T-924A–B，路线 A4 检测器实时值上屏）：`DetectorView` 增 `vehicle_num: i32`（当前秒 `num_at(self.time.round())`）与 `average_speed: Option<f64>`（`avg_at`，无样本 `None`；与 socket 1 s 窗口加权聚合口径区分），`VIEW_SCHEMA_VERSION` 4→5（ADR-17，旧 1/2/3/4 被拒）；GUI 新增 `render::draw_detector_values`（采集点菱形下方 `"{n}辆 {v:.1}m/s"` / `"{n}辆 —"`，随 `capture_points` 图层开关，`OverlayStats.detector_values_drawn/skipped`）；同批 TD-233 按原版不落盘复核关闭（候选区清零）。

批次 169（T-925A–B，路线 A8 高倍速）：`MAX_SPEED` 16→60，速度档位 `[0.5, 1, 2, 4, 8, 10, 20, 30, 60]`；worker 调度改为 `next_step` 截止 + `steps_due` 批量补步（上限 64/次）+ `next_frame` 帧节流（16 ms ≈60 fps）；新增 `WorkerCore::step_batch(n)`（连推 n 步只构建一帧，seq 每步 +1、recorder 每步记账、到 `end_time` 即停）；`seq` 仍为物理步计数。

批次 170（T-926A–B，RSU 静态编辑）：主库 `RsuEdit`（`name/rsu_no/x/y/radius/road_no/enabled`，XML `rsuName/rsuNo/location="[x,y]"/radius/roadNo/status`）+ `NetworkEditModel::rsu()/add_rsu/update_rsu/remove_rsu`（取最后一条有效 `<rsu>`、读取口径对齐 `Network::handle_rsu`，未知属性与其他 `<rsu>` 原样保留，校验失败不改模型）；GUI `road_editor` 新增 `RsuRow` 草稿、「RSU（rsus）」折叠表（编辑/新增/删除、撤销重做、差异预览、未应用草稿标脏与关闭确认）。

批次 171（T-927A–B，路线 A7 路口编号）：`Network` 增 `road_nodes: HashMap<edge,(upNodeId,downNodeId)>`（`handle_route` 增量解析，`Road` 结构未动）；`NodeView` 增 `position: Option<[f64;2]>`（按原版 `NodeUI.showNo`：`ConnKind::RdConnector` 的 `from_edge`/`to_edge` 端点路段排除，其余 `downNodeId == num` 取末点、否则 `upNodeId == num` 取首点，平均；无命中/非有限 ⇒ `None`，不用 XML `<node x/y>`）；`VIEW_SCHEMA_VERSION` 5→6（ADR-18，旧 1..=5 被拒）；GUI `LayerOptions.node_numbers`（默认 false）、`draw_labels` 返回三元组、`OverlayStats.node_labels`、菜单「显示路口编号」。

批次 172（T-928A–B，路线 A9 检查器扩展）：`inspect::Target` 五类（Vehicle/Road/Signal/Rsu/CapturePoint）、`pick_target` 按 车辆 → 信号节点 → 采集点 → 路段 → RSU 拾取（`Selection` 存 `Option<Target>`，`selected()` 仍只回车辆 id）；`InspectorReport` 改为枚举（车辆/路段含车道摘要/信号含相位与运行期灯色/RSU/采集点含当前秒检测器值）；`render::rsu_anchor_world` 供 `draw_rsu` 与拾取共用；`inspector_ui` 分派绘制；`app.rs` 点击允许无帧选静态对象。

批次 173（T-929A–B，结果分析自动刷新）：打开「结果分析」面板（`visible` false→true）时发一次 `SimCommand::RefreshResults`；`drain_events` 在状态由未结束→已到达 `end_time` 且面板可见时自动发一次（`should_auto_refresh_results` 纯函数）；不自动弹面板、不自动写结果文件（known-differences #42 保持）。

批次 174（T-930A–B，左下角数据列表）：新增 `gui/src/data_list.rs`（`BottomTab { Events, Objects }`、`DataRow`、`data_rows` 投影 路段→车道→连接器→节点→信号→RSU→采集点→车辆、`data_list_ui` 分组表格）；底部面板加页签「事件 / 路网对象」，点击行经 `inspect::Target` 写入 `Selection` 联动检查器。

批次 175（T-931A–B，绿化带编辑）：主库 `GreenbeltEdit { num, geom: Vec<RoutePoint>, greenbelt_width }` + `greenbelts()/add_greenbelt/update_greenbelt/remove_greenbelt`（`<greenbelts><greenbelt num/geom/greenbeltWidth>`，未知属性/子节点保留；校验 num 唯一/几何 ≥2 点且总长 >0/宽度 >0；`parse_geom_text`/`format_geom` 公开复用）；GUI `road_editor` 新增 `GreenbeltRow` 草稿、「绿化带（greenbelts）」折叠表（编辑/新增/删除、撤销重做、差异预览、未应用草稿标脏与关闭确认）。

批次 176（T-932A–B，断面编辑）：主库 `TransectEdit { road_no, transect_no, transect_name, location, coordinates, section_index }` + `transects()/add_transect/update_transect/remove_transect`（`<transects><transect roadNo/transectNo/transectName/location/coordinates/sectionIndex>`，未知属性/子节点保留；校验 transectNo 唯一正整数/roadNo 存在/location 有限非负/sectionIndex 非负/文本合法）；GUI `road_editor` 新增 `TransectRow` 草稿、「断面（transects）」折叠表（编辑/新增/删除、撤销重做、差异预览、未应用草稿标脏与关闭确认）。

批次 177（T-933A–B，排队计数器编辑）：主库 `QueueCounterEdit { id, road_no, qc_no, qc_name, location, node_id }` + `queue_counters()/add_queue_counter/update_queue_counter/remove_queue_counter`（`<queueCounters><queueCounter id/roadNo/qcNo/qcName/location/nodeId>`，未知属性/子节点保留；校验 id/qcNo 唯一正整数、roadNo 存在、location 有限非负、nodeId 非负、名称合法）；GUI `road_editor` 新增 `QueueCounterRow` 草稿、「排队计数器（queueCounters）」折叠表（编辑/新增/删除、撤销重做、差异预览、未应用草稿标脏与关闭确认）。

批次 178（T-934A–B，期望速度编辑）：主库 `ExpectedSpeedEdit`（15 属性 `id/startTime/endTime/roadNo/laneNo/esNo/esName/location/esDistribution1..6/nodeId`）+ `expected_speeds()/add_expected_speed/update_expected_speed/remove_expected_speed`（`<expectedSpeeds><expectedSpeed>`，未知属性/子节点保留；校验 id/esNo 唯一正整数、路段/车道存在、nodeId 非负、startTime>=0、endTime>=startTime、location 有限非负、文本合法）；GUI `road_editor` 新增 `ExpectedSpeedRow` 草稿、「期望速度（expectedSpeeds）」折叠表（编辑/新增/删除、撤销重做、差异预览、未应用草稿标脏与关闭确认）。

批次 179（T-935A–B，历史记录菜单）：`RoadEditor.history`（最新在前、上限 200，成功变更的命令记中文标签，撤销/重做也记；失败/无变更不记）；`history()`/`clear_history()`；顶栏「历史记录」菜单显示列表并可「清空记录」；顺带把编辑器 5 个 update 的 `[index]` 越界改为 Err（原 `UpdateNmv(99)` 会 panic）。

批次 180（T-936A–B，路段搜索与几何吸附）：几何区「选中路段」下拉按搜索框（编号子串/名称不区分大小写，`route_matches_query`）过滤；「吸附控制点」复选框（默认开）与 `snap_geometry_point`（全部路段控制点中取容差内最近点，排除被拖点自身）；画布拖拽控制点按 `12px / camera.scale` 容差先吸附再移动；搜索与吸附为 UI 状态，不入快照、不标脏。

批次 181（T-937A–C，行人区/行人输入编辑）：主库 `PedAreaEdit { id, length, x, y }` 与 `PedInputEdit { area_id, node_id, start_time, end_time, volume }` + 嵌套段 helper（`<pedInfos>/<pedAreas>`、`<pedInfos>/<pedInputs>`；未知属性/子节点保留；删空按层移除）+ `ped_areas()/ped_inputs()` 与 6 个 CRUD/校验（area id 唯一正整数、length 有限 >0、x/y 有限；input areaId 引用存在 area、nodeId>=0、startTime>=0、endTime>=startTime、volume>=0；删除被引用行人区拒绝）；GUI `road_editor` 新增 `PedAreaRow`/`PedInputRow` 草稿、「行人区（pedAreas）」「行人输入（pedInputs）」折叠表。

批次 182（T-938A–C，斑马线编辑）：主库 `ZebraCrossingEdit`（`id/nodeId/roadNo/lightDurationsUpper/lightDurationsLower/lightColor/connectedAreas/area1Id/area2Id`）+ `zebra_crossings()/add_zebra_crossing/update_zebra_crossing/remove_zebra_crossing`（`<pedInfos>/<zebraCrossings>/<zebraCrossing>`，未知属性/子节点保留；空的可选字符串写回移除属性；校验 id 唯一正整数、路段存在、nodeId>=0、area1Id/area2Id 非 0 引用存在行人区、connectedAreas 空或逗号分隔正整数引用存在行人区）；GUI `road_editor` 新增 `ZebraRow` 草稿、「斑马线（zebraCrossings）」折叠表（编辑/新增/删除、撤销重做、差异预览、未应用草稿标脏与关闭确认）。

批次 183（T-939A–C，干线 / 无人机航线编辑）：主库 `TrunkLineEdit { trunk_no, trunk_name, max_edge_clo, min_edge_clo, max_edge_id, min_edge_id }` + `trunk_line()/add_trunk_line/update_trunk_line/remove_trunk_line`（`<root>` **直接子元素** `<trunkLine>`，非 section 包裹；多条时最后一条生效、删除后前一条接任；`trunkNo == 0` 拒绝、`trunkName` 合法 XML 文本、四个 edge/clo 字段无范围约束（默认路网 `maxEdgeId="0"` 合法）、未知属性/子节点保留）；`DroneRouteEdit { start_time, end_time, dno, d_name, start, end, speed, height }` + `drone_routes()/add_drone_route/update_drone_route/remove_drone_route`（`<droneRoutes><droneRoute>`，`startTime`/`endTime`/`dno` 必填整数、`speed`/`height` 缺省 0.0、`dName`/`start`/`end` 缺省空串；校验 `startTime >= 0`、`endTime >= startTime`、`dno` 唯一正整数、`speed`/`height` 有限非负、字符串合法 XML 文本；未知属性/子节点保留、删空且无未知子节点移除段）；GUI `road_editor` 新增 `TrunkLineRow`/`DroneRouteRow` 草稿、「干线（trunkLine）」「无人机航线（droneRoutes）」折叠表（编辑/新增/删除、撤销重做、差异预览、未应用草稿标脏与关闭确认）。原版依据：`TrunkLineService.readTrunkLine/createTrunkInfo`、`DroneRouteService.readDroneRoutes/createDroneRoutes`。

批次 184（T-940A–C，编辑器会话持久化）：`gui/src/editor_persist.rs`（新建）文件层——`<config_dir>/editor_session.json`（与 `prefs.json` 同目录，`LIIKESIM_GUI_CONFIG_DIR` 可覆盖）、`SESSION_VERSION = 1`、自实现 `fnv1a64_hex` / `file_fingerprint`（不用 `std` 随机种子 SipHash，跨进程稳定）、`read_session`（不存在 ⇒ `Ok(None)`；坏 JSON / 顶层非对象 / 版本不符 ⇒ 中文 `Err`）、`write_session`（临时文件+rename 原子替换，失败清临时文件）、`remove_session`（幂等）；`road_editor` 侧——`EditorSnapshot::to_json`/`from_json` 逐字段编解码 18 类行草稿 + 模型 XML（`NetworkDoc::encode()` 保留 base64/明文包装）+ `draft_dirty` + `new_*` 表单、`RoadEditor::persist_to`/`restore_from`/`persist_default`/`restore_default`/`flush_persistence(now)`/`flush_persistence_now`（防抖 0.5 s；会话干净且双栈空 ⇒ 删文件）、`RestoreOutcome::{None, Restored{undo,redo}, Discarded(reason)}`（失败一律丢弃 + 删文件 + 提示，不 panic）、`model_dirty` 顶层键 + `EditorSession::restored_dirty`（`dirty()` = `draft_dirty || model.dirty() || restored_dirty`，`save()`/`save_as()` 后清零）；`app` 接线——启动 `restore_default()`（丢弃原因记 `editor.error`）、帧末 `flush_persistence(now)`、关闭/退出路径 `flush_persistence_now()`；Discard 语义补齐——`resolve_close(EditorCloseChoice::Discard)` + `ExitApp` 删除已落盘会话（`HidePanel` 走 `reload()`，随后落盘判据删旧快照）。ADR-19；零新增依赖（`serde_json` 已是 GUI 依赖）；GUI 217→233（review-184 修复：删 4 处多余 `allow(dead_code)`、丢弃文件清理失败并入原因、防抖 max-wait 2.0 s）。

批次 185（T-941A，画布交互增强）：`road_editor` 新增 `CarRouteMarkerRef { parent_index, static_index }`、`pick_car_route_marker`（屏幕 12 px 半径内最近标记，同距全局父优先）、`begin/move/end_car_route_marker_drag`（一次拖拽合并一步撤销；同值移动不置脏/不压撤销）、`remove_car_route_marker`（父标记删整条车辆路径、静态标记删该静态路径，走 `apply_command` 一步撤销）、`canvas_add_rsu_at(x, y, road_no)`（默认 `RSU_1`/1/200/enabled，`road_no=None` 回落首路段，已存在主 RSU 拒绝）；`EditorSession` 两个 UI 开关 `car_route_marker_edit` / `canvas_rsu_add`（默认关、不入快照、恢复置 false）；车辆路径折叠区「画布编辑标记（拖拽移动 / 右键删除）」与 RSU 折叠区「画布右键新增 RSU」复选框；`app.rs` `canvas_car_route_click` 右键优先级「画布选线 > 标记删除 > 新增 RSU」、`canvas_ui` 标记拖拽分支与平移互斥（`car_route_drag`）。不做画布框选/绘制斑马线/绿化带/断面与行人仿真开关。GUI 233→242（review-185 修复：同值移动不置脏、跨父同距父优先、右键分派注释）。

批次 186（决策文档，不写码）：`research/gui-topology-decision.md` —— 拓扑交互（新增/删除路段、节点拖拽联动端点、`rdConnector`/`rampConnector` 重建）的原版事实、本实现现状、引用面、推荐方案与分期、G1 影响评估、开放问题；未立项，待用户拍板后拆票。

## 验证

```powershell
powershell -ExecutionPolicy Bypass -File tools\verify.ps1   # 现场健康检查：起服→1 回合短 baseline→断言→收尾
python tools/e2e_restart_smoke.py                           # 两回合重启确定性回归（ep2 == ep1）
.\target\release\traj_diag.exe $NET 3700 runs\smoke.csv     # 无服务轨迹导出（约 2–5 s；旧版约 53 s）
```

全量门禁：`python tools/gate.py --full [--estimate-added <a> --estimate-deleted <b>]`（14 段；独立段默认并发 4 路、`--only g1,corpora` 可只跑指定段；票面预估可选——给了会按 1.5× 阈值打「超预估」提示、不阻断；人写 ≤ 1000 行是硬上限）；
文档防漂移：`python scripts/doc_sync.py --check`（CI 用 `--check --skip-runs-refs`）。

## 交付打包

```powershell
# headless / socket 服务包（既有）
pwsh -File scripts\package_dist.ps1              # 编译 release → 二进制 + 必要文档 → dist\liikesim-rs-0.2.0-win64.zip
pwsh -File scripts\package_dist.ps1 -SkipBuild   # 跳过编译，用现有 target\release

# GUI 独立包（批次 163 / T-919B）
pwsh -File scripts\package_gui_dist.ps1              # 编译 GUI release → dist\liikesim-gui-0.1.0-win64.zip
pwsh -File scripts\package_gui_dist.ps1 -SkipBuild   # 跳过编译，用现有 gui\target\release
```

产物在 `dist\`（已 gitignore）：headless 包含 zip + `使用说明.md` + `SHA256SUMS.txt`（收件人见 `scripts/dist_usage.md`）；
GUI 包含 zip + `liikesim-gui-使用说明.md` + `liikesim-gui-SHA256SUMS.txt`（收件人见 `scripts/gui_dist_usage.md`）。
GUI 包内包含 `liikesim-gui.exe`、`sample/m4_with_dcp.xml`、`licenses/OFL.txt`、`BUILD_INFO.txt`、`SHA256SUMS.txt`；
干净解压后可用 `python tools\gui_smoke_check.py --archive dist\liikesim-gui-0.1.0-win64.zip --seconds 4 --speed 4` 做窗口冒烟验收。

## 技术栈

| 层 | 选择 |
|---|---|
| 语言 | Rust 2024 |
| 依赖 | `quick-xml`、`serde` + `serde_json`、`std::net`（无 tokio） |
| GUI | 独立 `gui/` crate：`eframe` / `egui` 0.38.1（glow 后端）、`egui_plot` 0.39.0、`liikesim-rs` 路径依赖、`serde_json` |
| 协议 | TCP 单行 JSON：`{"clientRequestFunction": …, "clientRequestParameter": {…}}\n` |
| 工具 | Python 3（`tools/`，无第三方依赖） |

## 文档

| 文档 | 内容 |
|---|---|
| `AGENTS.md` | 行为规矩、开工 preflight、出口门、环境坑（开工先读） |
| `CODE_WIKI.md` | 技术权威源：模块、接口、约束、开关、工具、数据格式、测试基线 |
| `PROJECT_REFERENCE.md` | 验收标准与状态、标定取舍、已知差异、基准、ADR |
| `DEV_LOG.md` | 历轮动机、改动、实测表、否证清单（历史卷在 `devlog/INDEX.md`） |
| `TO-TICKETS.md` / `TECH_DEBT.md` | 工单与归档 / 技术债候选与复核关闭 |
| `KNOWLEDGE_BASE.md` | 知识库登记（vault / persona） |
| `research/` | 外部生态调研（一次性产物） |
| `benchmarks/` | 一次性实验报告与可复现脚本（受控配对基准等） |

## 目录

```text
src/         路网/几何/仿真内核/停驶谓词/各命令族/信号/socket/CLI
src/bin/     parse_diag / sim_diag / traj_diag
gui/         独立 GUI crate（liikesim-gui：camera/render/controller/bench/smoke/inspect/interp/signals/events/plot/fonts/net_picker/control/control_panel/results/results_panel/chart_export，查看器 + 运行期控制 + 结果分析 + 窗口冒烟指标）
tools/       诊断、对照与验收工具（全表见 wiki/tools.md）
scripts/     doc_sync.py、start_sim.vbs / stop_sim.vbs
benchmarks/  一次性实验报告（2026-12-17 受控配对基准）
runs/        本地产物（勿提交；orig_*、r5/ 是基准，勿删）
```
