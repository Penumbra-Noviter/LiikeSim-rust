# liikesim-gui 使用说明（Windows · GUI 版）

`liikesim-gui.exe` 是 LiikeSim 微观交通仿真器的 **Rust 原生桌面 GUI**：可直接打开路网文件查看仿真运行、
做运行期控制、查看看板曲线、编辑路网 XML 并保存。它使用独立 crate `gui/` 构建，不依赖系统安装 Java。

> 包内已嵌入中文界面字体（Noto Sans SC OFL 子集），无需另装字体；许可全文见 `licenses/OFL.txt`。

---

## 一、包内文件

| 路径 | 说明 |
|---|---|
| `liikesim-gui.exe` | GUI 主程序（本包唯一必需的可执行文件） |
| `sample/m4_with_dcp.xml` | 随包样例路网（base64 包装，与训练程序 highM 路网同源并含一个数据采集点） |
| `licenses/OFL.txt` | 内嵌字体 Noto Sans SC 的 SIL Open Font License 1.1 全文 |
| `wiki/gui-guide.md` | 图形版图文手册（13 章 + 12 张截图） |
| `wiki/gui-guide/*.jpeg` | 手册插图 |
| `wiki/liikesim-architecture.svg` | 手册开头的项目架构与实验能力图 |
| `使用说明.md` | 本文件 |
| `BUILD_INFO.txt` / `SHA256SUMS.txt` | 版本/构建信息与全部文件校验和 |

运行要求：Windows 64 位。若提示缺少 `VCRUNTIME140.dll`，安装 Microsoft Visual C++ 2015–2022 x64 运行库即可。

## 一之一、帮助菜单

顶栏「帮助」菜单有两项：图形版手册、使用说明。手册与插图按上方路径随包提供，点击后用系统默认程序打开。系统没有 Markdown 阅读器时，Windows 会提示选择打开方式，选记事本或浏览器即可。

---

## 二、怎么启动

在解压后的 GUI 包根目录打开终端：

```powershell
# 不带 --net：按仓库路径 → 随包样例的顺序回落；解压目录里会打开 sample/m4_with_dcp.xml
.\liikesim-gui.exe

# 指定自己的路网（支持明文 XML 与 base64 包装 XML）
.\liikesim-gui.exe --net "D:\path\to\roadNet.xml" --dt 0.1

# 查看全部命令行参数（首行打印版本横幅）
.\liikesim-gui.exe --help
```

也可以直接双击 `liikesim-gui.exe`：默认打开随包样例路网。

### 没有控制台黑窗

发行版是 Windows GUI 子系统程序：双击或从资源管理器启动只出现界面窗口，不会附带黑色控制台窗口。

`--help`、`--bench`、`--smoke-seconds` 的命令行输出照常可用，只是不再恒定挂着一个控制台：

- PowerShell 里直接运行（上文示例）能直接看到输出；
- 需要存成文件时走管道：`.\liikesim-gui.exe --help | Out-File help.txt`。
  `>` 重定向和 `$out = & .\liikesim-gui.exe --help` 在 GUI 子系统程序上取不到输出。

### 版本横幅

`--help` 首行、启动行（`liikesim-gui <横幅>：打开路网 …`）与 `--bench` 标题行
都带同一条单行版本横幅，同时显示发行号、crate 号与提交号：

```text
liikesim-gui 发行版 1.1.0 / crate 1.0.0 / commit <构建提交>
```

| 字段 | 来源 | 未注入时 |
|---|---|---|
| `发行版` | 仓库根 `VERSION`（`scripts/package_gui_dist.ps1` 默认读取并注入；`-Version` 可覆盖） | 源码开发构建显示 `dev` |
| `crate` | `gui/Cargo.toml` 的 crate 版本号 | 同左（始终显示） |
| `commit` | 编译前注入的 git HEAD | 源码开发构建显示 `unknown` |

打包时发行号与提交号由脚本在 `cargo build` 前注入
（`LIIKESIM_RELEASE_VERSION` / `LIIKESIM_GIT_COMMIT`，见 `gui/build.rs`），
因此 `--help` 里的 `发行版` / `commit` 应与 `BUILD_INFO.txt` 一致。

| 参数 | 默认 | 说明 |
|---|---|---|
| `--net <路网.xml>` | 仓库 `runs/highM_decoded.xml` → 可执行文件同目录 `sample/m4_with_dcp.xml` | 路网文件路径 |
| `--dt <秒>` | `0.1` | 仿真步长（有限正数） |
| `--bench <N>` | — | 无窗口跑 N 步性能基准后退出（不出图） |
| `--smoke-seconds <秒>` | — | 打开窗口自动播放若干秒，打印 `[smoke]` 行后自动关窗（验收/排障用） |
| `--smoke-speed <倍率>` | `1.0` | 窗口冒烟播放速度 |
| `--help` / `-h` | — | 显示用法（首行为版本横幅） |

关闭窗口即可退出；若路网编辑器有未保存修改，会先弹确认（保存并继续 / 放弃修改 / 取消）。

---

## 三、界面能力概览

- **查看器**：顶栏播放/暂停/单步/复位、0.5/1/2/4 倍速；地图支持拖拽平移、滚轮缩放、双击适配路网；
  车辆按帧间位移外推平滑移动，点击车辆显示检查器；信号灯相位面板、事件面板、实时曲线。
- **图层/标注**：车道运行期覆盖层着色（封闭/限行/限速）、障碍物（落石）、行人、RSU 覆盖圆、数据采集点、
  路段编号、连接器灯位号、比例尺（10/20/50/100 m）。
- **运行期控制**：顶栏「运行期控制」浮窗——信号相位切换/状态/时长、车道限速/开闭/限行、RSU 目标限速、
  障碍物添加（落石）、行人添加/移动/移除；结果按最新在前显示（上限 50 条）。
- **结果分析**：顶栏「结果分析」右侧面板——刷新结果快照；排队/轨迹 CSV 导出，周期 `simdelay`/`simStopTimes`
  CSV 导出；9 类全局图 + 3 类周期图；时空分析（速度时空热图、排队演化与入口积压）；单图导出 SVG/PNG。
- **实验任务**：顶栏「实验任务」浮窗——选择 highM 多场景或 demands/限速/重复配置，启动/暂停/取消，暂停或失败后「继续当前 attempt」（复用已完成任务并重跑未完成项；需既有 `plan.json` 与配置一致），或「重试（新 attempt）」；历史列表显示各 attempt 状态、进度与失败原因。
- **场景管理**：顶栏「场景管理」浮窗——读取/编辑 highM `catalog.json` 场景目录：主线/匝道需求曲线（画布拖动或数值框）、分段有效流量与 λ/总量核对、id/split/两种子；保存前严格校验，保存并重开核对后写回磁盘。默认按仓库根解析目录（与实验任务面板同一来源）。实验任务面板的「场景」下拉优先读取该磁盘目录。
- **双实验回放**：顶栏「双实验回放」浮窗——选择两个单次运行目录（各含 `record.json`、`samples.jsonl`、`net.xml`，也可填只含一个运行的归档根），校验同路网与同采样间隔后按共同观测范围同步回放：时间轴拖选时段/单击跳转、播放/暂停/单步/倍速、上一/下一缺帧跳转，并排两侧地图显示逐车位置；缺帧与无法落位车辆单独标注，缺 `samples.jsonl` 时只显示元数据可用范围。
- **对比报告**：顶栏「对比报告」浮窗——读取实验输出目录（`attempt-*/data` 或 `data` 的 `cases.csv` + `manifest.json` + `analysis.json`），按场景/种子/重复配对，计算多策略相对参考策略的逐场与总体均值差、双侧 95% t 区间与判定；复核栏检查完成状态、缺项/无效项、行数与逐窗匹配数、manifest 指纹；可导出 `comparison.json` 与 `comparison.md`（描述性统计，不替代预注册判定）。
- **路网编辑**：顶栏「路网编辑」左侧面板——路段/车道/几何控制点、节点坐标、连接器、NMV 输入、车辆输入、
  数据采集点、信号配时（静态 XML）；支持撤销/重做（100 步，不跨重启保留）、保存前差异预览、
  保存/另存为/重载、脏关闭确认与原子校验写回。**信号配时表只改静态 XML，不改变当前运行期信号**。
- **文件工具**：顶栏「文件工具 → 加密/解密…」对路网 XML 做 base64 包装与还原（同目录输出 `-encrypt.xml` /
  `-decrypt.xml`）。
- **最近文件**：最近打开的路网与最近编辑文件列表保存在应用配置目录（默认 `%APPDATA%\liikesim-gui\prefs.json`，
  可用环境变量 `LIIKESIM_GUI_CONFIG_DIR` 覆盖）。

---

## 四、常见问题

- **实验任务** 轻量 GUI 包未包含实验脚本。运行 ramp_merging 请使用研究包及 Python 3.12；highM 实验同样使用研究包，但需按包内使用说明自备同级外部训练程序环境与训练 Python（策略/跨引擎另需 numpy、Java jar/JRE）。开发工作区可用 LIIKESIM_EXPERIMENT_ROOT 指向可信仓库绝对路径，LIIKESIM_GUI_PYTHON 指定 Python 解释器。

- **启动报「读取路网失败」** → `--net` 路径写错或文件不是合法路网 XML；不传 `--net` 时确认包内
  `sample/m4_with_dcp.xml` 仍在原位置。
- **想编辑后立刻看运行效果** → 编辑器保存成功后会自动重载路网；若只改了静态信号配时 XML，运行期信号需等
  重新加载/重启界面后按新配时运行。
- **缺少 VCRUNTIME140.dll** → 安装 VC++ 2015–2022 x64 运行库。
- **字体显示** → 界面字体已内嵌（`gui/assets/NotoSansSC-subset.ttf`）；需要补充字形请重新构建，不依赖系统字体。
- **已知边界** → 当前 GUI 尚未复刻原版 JavaFX 的全部编辑器模块（如车辆路径、行人输入、大型插件工具链）；
  验收与边界见仓库 `research/gui-gap-and-roadmap-2026-12-21.md`。版本与构建信息见 `--help` 首行版本横幅与 `BUILD_INFO.txt`。
