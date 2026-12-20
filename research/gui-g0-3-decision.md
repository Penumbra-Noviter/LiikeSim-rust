# GUI G0-3 决策门实测记录（T-909）

> 2026-12-21；基线 `047b08e`；环境：Windows / release 构建 / 默认路网 `runs/highM_decoded.xml`、`dt=0.1`。
> 目的：用真实 Rust GUI 窗口（不是无窗模拟）给出可复现帧率/内存/基准证据，决定是否扩大 GUI 范围进入 G4 路网编辑。

## 1. 可复现测量入口

- 新增 `--smoke-seconds <秒>`：打开窗口后自动 `SetSpeed` + `Play`，到墙钟时长后打印一行 `[smoke]` 指标并由 eframe `ViewportCommand::Close` 关闭。
- 新增 `--smoke-speed <倍率>`：冒烟播放速度（默认 1.0）。
- 指标口径：`frames` = 真实 `ui()` 调用次数（平均真实渲染帧率 = frames / seconds）；`accepted_frames` = 被 `ViewState` 接受的 worker 仿真帧；`sim_time` / `vehicles` 来自状态栏 worker 状态。
- 内存由外部 PowerShell 进程计数（`WorkingSet64`）采样；`--bench` 仍是无窗 DTO/步进基准，不混用为帧率。

## 2. 实测结果（2026-12-21）

| 场景 | 结果 |
|---|---|
| `--bench 1000` | `view_frame_us` p50=5.90 / p95=8.10 / p99=11.10 / max=21.10；`view_frame_json` mean=4,134.2 B max=6,365 B；1000 步总墙钟 59.66 ms = 16,761 steps/s；车辆数 max=25 / mean=15.63 |
| 窗口 4x 播放 8 s | exit 0；`frames=556`（平均 69.3 fps）；`accepted_frames=260`；`sim_time=25.9`；`vehicles=13`；WorkingSet 113.1 → 113.3 MB（3 s → 6 s） |
| 窗口 4x 播放 20 s（稳态复验） | exit 0；`frames=1353`（平均 67.6 fps）；`accepted_frames=646`；`sim_time=64.5`；`vehicles=24`；WorkingSet 113.1 → 113.6 MB（4 s → 16 s，增长 +0.5 MB）；Peak 113.6 MB |
| 窗口 1x 播放 8 s | exit 0；`frames=214`（平均 26.5 fps，**事件驱动重绘**：1x 下 worker 每 0.1 s 才发一帧，无输入时不会持续以 60 fps 空转）；`accepted_frames=76`；`sim_time=7.5`；WorkingSet 112.8 → 113.1 MB |

说明：1x 的低平均帧数是按需重绘语义，不是卡顿；4x 持续播放 20 s 真实渲染稳定在约 68 fps，内存无增长泄漏迹象。

## 3. 决策

**Go：进入 G4 路网编辑，但分阶段、先做无损文档地基与可校验写回**，不一次性复刻原版 JavaFX 全部拖拽几何编辑器。

理由与边界：
1. 性能/内存余量足够：4x 真实窗口 20 s 约 68 fps、常驻约 114 MB；主库步进与 DTO 构建开销在微秒级，编辑器 UI 不是性能瓶颈。
2. 主要风险在**数据保真**而非渲染：原版 `XMLUtils.createXML` 从内存列表重建整份 XML，会丢掉当前实现不认识的字段；主库 `Network` 也只保留仿真所需子集，直接写回会破坏 VIP/未知段落。
3. 因此 G4 第一段只做：原始 XML DOM 保留（未知元素/属性/顺序/文本）+ base64 包装往返 + 字段级属性编辑 + 写回前校验与原子写文件；NMV 输入绑定、应急车道先落在文档层，再决定是否进入仿真内核。
4. 复杂几何拖拽/拓扑重绘留到第二段，单独评审后再排期。

复现命令：

```powershell
.\gui\target\release\liikesim-gui.exe --net runs\highM_decoded.xml --bench 1000
.\gui\target\release\liikesim-gui.exe --net runs\highM_decoded.xml --smoke-seconds 20 --smoke-speed 4
```