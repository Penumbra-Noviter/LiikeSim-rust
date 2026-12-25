# LiikeSim-rust

LiikeSim（`com.nj.simapp` 微观交通仿真）的 **Rust 重写**：实现 7000 端口 socket 协议，让 `训练程序/main.py` 零改动接入，跑 baseline / train 闭环；当前以 `serve` 服务形态交付。

受控配对实测（2026-12-18，3 对交替，标准 3600 s 单回合；基准二进制 `2c9ecba`）：Rust 中位 **42.5 s**（37.6–50.3 s）vs 原版 **2231.9 s**（2221.8–2274.4 s），约 **44–61×**（中位 52.5×）；原版 GC 暂停仅占墙钟 **0.54%**。100 回合训练实测 2.2 h（中位 64.4 s/回合，含训练与客户端开销）。详见 `benchmarks/2026-12-17-paired/REPORT.md`。

## 当前状态

- Socket 协议 **68 条命令全部实现**（含 11 条 legacy，见 `wiki/socket-api.md`）。
- 验收 **6/8**：轨迹 7 项 **6/7**（唯一 ✗ `mean_vehicle_count`）；e2e 第 8 项 `mean_reward` 按 ADR-11 冻结（当前默认实测 −6.0457）。逐项现值见 `PROJECT_REFERENCE.md` §2.2。
- 默认构建确定性（sd = 0），基线指纹 `447232A8…AB920EAB` / **89,437,420 B**（权威值见 `PROJECT_REFERENCE.md` §2.3）。
- **当前无活跃工单**；技术债候选以 `TECH_DEBT.md` 为准；批次 230 架构优化（T-1015–T-1019）已完成（VSL 语义单一 owner、runner lifecycle/正式时序 seam、GUI `plan_defaults` owner、共享 `ShadowingCache`）；无线通信 `phy`（T-995～T-998，M1/M2）与 **M3 `phy_mac`（T-1010–T-1014，批次 229）已完成并归档**（`LS_WIRELESS_MODE=ideal|phy|phy_mac`；默认 `ideal` 不变）；M4 路由/编码、M5 联合对拍待后续立项。任务状态以 `TO-TICKETS.md` / `TECH_DEBT.md` 为准，历史见 `DEV_LOG.md`。

## 范围与边界

- **支持**：base64 包装的路网 XML；Krauss 跟驰、LC2013 换道、zipper 合流、信号相位、VSL、BSM、无线通信（Ideal / PHY / M3 `phy_mac` 全节点共享信道+MAC 状态机）；`--dt` 默认 0.1 s（允许 `0 < dt < 1 − 1e-9` 的任意步长，非整除步长亦按累计步数计时）；结果落盘默认 `C:\simfiles\`（`--result-dir` 可覆盖）。
- **GUI**：原版 JavaFX 桌面程序未逐控件复刻；独立 `gui/` crate 提供 Rust 原生查看器、运行期控制、结果分析、实验任务与 G4 路网编辑。画布拖动节点联动路段端点仍未实现（拓扑决策见 `research/gui-topology-decision.md`）。
- **模型验证适用范围**：默认 7 项轨迹验收带只针对 `runs/highM_decoded.xml`；其他/合成路网不做准确度声称，只做可复现性与独立边界/协议语料对照（`tools/model_validation.py`，报告见 `benchmarks/model_validation/REPORT.md`）。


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

- **独立 crate**：`gui/`（`liikesim-gui`，eframe/egui 0.38.1，`egui_plot` 0.39.0）直接消费 `StaticView` / `FrameView`，不依赖主库 CLI；顶栏「观察 / 编辑 / 分析」共用一张地图，切换时仿真继续，草稿和撤销记录保留。
- **观察与播放**：支持打开路网（含界面内对话框）、播放/暂停/单步/复位、0.5–60x 速度、车辆外推平滑移动、图层/标注（车道运行期状态、障碍物、行人、NMV、RSU 覆盖、采集点、编号、比例尺）、检查器（车辆/路段/信号/RSU/采集点）、信号灯相位时钟、底部事件/路网对象列表、实时曲线；中文字体由嵌入的 Noto Sans SC OFL 子集提供。
- **运行期控制与结果分析**：浮窗下发信号相位/状态/时长、车道限速/封闭/限行、RSU 目标限速、障碍物与行人、应急车道；结果面板显示时刻/车辆/排队/轨迹/检测器快照、九类全局图与按路段/车道三类周期图，导出 queue/trajectory/cycle CSV（带 epoch/seq 守卫与过期快照禁导出；`showSimulationResult` 仍只写 queue/trajectory 两文件）。
- **路网编辑（G4）**：按当前路网加载保序文档（base64/明文），覆盖路段/车道/几何/连接器、NMV、车辆输入与路径、数据采集点、信号配时、RSU、trunkLine、droneRoutes、绿化带、断面、排队计数器、期望速度、行人区/行人输入、斑马线等编辑；支持撤销/重做（100 步，整栈持久化，ADR-19）、保存前差异预览、快捷键、脏关闭确认与恢复、历史记录（200 条）、最近文件/prefs、信号配时 XML 导入/导出、画布选线与标记拖拽/删除/右键新增 RSU；保存前会校验未应用草稿（TD-278）。状态按职责拆分为 `road_editor/{history,persistence,ui}.rs`（TD-284）。
- **实验与验证**：`gui/` 提供实验任务面板（需求/限速/种子/重复/并发/端口、审计与回放、取消/重试）；独立发布包与无窗/窗口冒烟脚本见下文。

```powershell
# 在仓库根目录构建（独立 Cargo.lock，--locked 可复现）
cd gui
cargo build --release --locked
cargo test --release --locked
cargo test --locked                              # debug 档（egui/epaint debug 断言也须绿）

# 启动窗口（默认 runs/highM_decoded.xml；发布包内回落到随包 sample/m4_with_dcp.xml；--net / --dt 可覆盖）
.\target\release\liikesim-gui.exe
.\target\release\liikesim-gui.exe --net ..\runs\highM_decoded.xml --dt 0.1

# 可复现窗口冒烟（G0-3 决策门）：自动播放 N 秒，打印 [smoke] 帧数/接受帧/时刻/车辆后关窗
.\gui\target\release\liikesim-gui.exe --net runs\highM_decoded.xml --smoke-seconds 20 --smoke-speed 4

# 自动检查窗口冒烟 + WorkingSet 阈值：
python tools\gui_smoke_check.py --exe .\gui\target\release\liikesim-gui.exe --net runs\highM_decoded.xml --seconds 8 --speed 4

# 发布包干净解压窗口冒烟：
python tools\gui_smoke_check.py --archive dist\liikesim-gui-0.1.0-win64.zip --seconds 4 --speed 4
```


窗口操作：拖拽平移、滚轮以指针为锚缩放、双击适配路网；车辆路径折叠区勾选「画布选线」后，右键路段中心线附近创建起点/终点、双击复位起点；图层菜单可开关 NMV 等图层；关闭窗口后进程干净退出。实测（2026-12-21，默认路网）：`--bench 1000` 的 `view_frame` p50 ≈ 5.9 µs / p99 ≈ 11.1 µs、16,761 steps/s；窗口 4x 播放 20 s 真实 UI 平均 67.6 fps、接受 646 帧、sim_time 64.5 s、工作集 113.1→113.6 MB。GUI 验证自动化：`--bench` 追加无窗 egui 布局/tessellation 指标；`tools/gui_smoke_check.py` 做真实窗口冒烟与 `--self-check`；CI `gui` job 跑 release/debug build+test 与无窗基准（GPU 上屏/真实窗口仍本地或 `--archive` 复验）。


## 验证

```powershell
powershell -ExecutionPolicy Bypass -File tools\verify.ps1   # 现场健康检查：起服→1 回合短 baseline→断言→收尾
python tools/e2e_restart_smoke.py                           # 两回合重启确定性回归（ep2 == ep1）
.\target\release\traj_diag.exe $NET 3700 runs\smoke.csv     # 无服务轨迹导出（约 2–5 s）
python tools\model_validation.py --end-time 120 --write-report benchmarks\model_validation\REPORT.md  # 跨路网/场景可复现性与适用范围
```

全量门禁：`python tools/gate.py --full [--estimate-added <a> --estimate-deleted <b>]`（14 段；独立段默认并发 4 路、`--only g1,corpora` 可只跑指定段；票面预估可选——给了会按 1.5× 阈值打「超预估」提示、不阻断；人写 ≤ 1000 行是硬上限）；
文档防漂移：`python scripts/doc_sync.py --check`（CI 用 `--check --skip-runs-refs`）。

## 交付打包

```powershell
# headless / socket 服务包（既有）
pwsh -File scripts\package_dist.ps1              # 编译 release → 二进制 + 必要文档 → dist\liikesim-rs-0.2.0-win64.zip
pwsh -File scripts\package_dist.ps1 -SkipBuild   # 跳过编译，用现有 target\release

# GUI 独立包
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
gui/         独立 GUI crate（camera/render/controller/bench/smoke/inspect/interp/signals/events/plot/fonts/net_picker/control/control_panel/results/results_panel/chart_export/road_editor；查看器 + 运行期控制 + 结果分析 + 编辑 + 冒烟指标）
tools/       诊断、对照与验收工具（全表见 wiki/tools.md）
scripts/     doc_sync.py、start_sim.vbs / stop_sim.vbs
benchmarks/  一次性实验报告与可复现脚本（配对基准、无线功率对拍、跨路网模型验证等）
runs/        本地产物（勿提交；orig_*、r5/ 是基准，勿删）
```
