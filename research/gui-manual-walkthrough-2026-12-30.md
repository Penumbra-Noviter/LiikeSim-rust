# GUI 人工交互式桌面逐项走查（0.6.0 实验平台）

日期：2026-12-30。本记录补 [交付验收记录](delivery-acceptance-2026-12-30.md)「未验证项」中未做的人工交互式桌面逐项走查，对应 [路线图 0.5.0–1.0.0](roadmap-0.5-to-1.0.md) §0.6.0 的五项能力与编辑→配置→运行→对比→回放→导出链路。

## 环境与边界

- 机器：Windows x64（10.0.26100），桌面交互；仓库根工作目录，HEAD `8f92f2a`。
- 程序：`gui/target/release/liikesim-gui.exe --help` 横幅为 `发行版 1.0.0 / crate 0.1.0 / commit 0d96b2623c837a1ecb1cc1ce9ea23be83c249009`（tag `v1.0.0`）。`0d96b26..8f92f2a` 对 `gui/src`、`gui/Cargo.toml`、`src/` 零差异，二进制与当前源码一致。
- 隔离方式：路网副本 `D:/tmp/liikesim_walkthrough/net/highM_walk.xml`（由 `runs/highM_decoded.xml` 复制）；场景目录副本 `D:/tmp/liikesim_walkthrough/catalog_walk.json`；实验输出 `D:/tmp/liikesim_walkthrough/exp_out`；导出目录 `compare_out` / `result_export`。未改仓库基准资产，走查后 `git status` 为空。
- 走查只做桌面交互与落盘只读核对，**未改动代码、未重跑 `gate.py`**。

## 走查路径与结果

| 步骤 | 操作 | 实测结果 |
|---|---|---|
| 1 打开路网 | 启动 `--net highM_walk.xml` | 地图显示 5 路段、2 个信号节点、RSU_1 覆盖圆；状态栏 `时间 0.00/3610.00 s，序号 0，车辆 0` |
| 2 编辑路网 | 编辑工作区把路段 1 描述 `""` 改为 `"main1"` → 保存 | 差异窗只列 `路段 1 描述: " " → "main1"`；确认后显示 `已保存并校验 …highM_walk.xml`，脏标记清除；重新载入后描述保留；落盘字节差异见 W3 |
| 3 场景管理 | 加载 `catalog_walk.json`，`train-base-d7-i7` 主线第 1 段 0–900 s 由 100% 改 90%，点「保存并重开核对」 | 曲线与流量同步更新为 394 辆；核对 `394 + 1650 + 438 = 2482`（匝道 `150+500+150=800`，合计 3282）；保存后提示「17 个场景…分段合计与总量一致」，原 `benchmarks/vsl/scenarios/catalog.json` 未动 |
| 4 实验任务 | 场景 `train-base-d7-i7`，限速仅留 90/108（2 任务），重复 1、并发 1、端口 7210、输出 `exp_out`；启动 → 暂停 → 继续当前 attempt | 任务数预览 2；启动后运行 `rust_sctrain-base-d7-i7_s7_v90_r1`，约 45 s/任务；暂停保留 attempt 并显示「已暂停」；继续后重跑未完成任务 1，完成 2/2、`校验通过`；保留 `sctrain-base-d7-i7_s7_v90_r1.incomplete-1/` 旧现场；`data/` 生成 `cases.csv`（2 行）、`summary.csv`、`analysis.json`（`complete=true, present=2, missing=[], invalid=[], windows_matched=228`）、`dashboard.html`、`replay/` |
| 5 打开结果 | 点「打开结果」 | 调系统默认程序打开 `dashboard.html`（页面标题「LiikeSim · 固定限速响应曲线」，正文含场景、2 回合、228 窗与指标口径）；直接读文件同样可核对，见 `D:/tmp/liikesim_walkthrough/exp_out/attempt-1/data/dashboard.html` |
| 6 时空分析 | 分析工作区载入 `highM_walk.xml`，60x 推进到 1079.6 s 暂停后点「刷新」；另推进到 `end_time` | 快照信息 `epoch 0 / 1079.60 s 与当前仿真一致`，`车辆 57 · 排队 97164 行 · 轨迹 233817 行`；速度时空图按 5 路段带（209/113/112/300/150 m，时间窗 10 s、空间格 20 m）着色并带色标（0 / 中段 / 35 m/s / 无样本）；下方有排队演化图（1–5 号路段图例）与入口积压图（`最新待入：17 辆（1079 s）`）。到 3610 s 后自动刷新为 `3610.00 s · 车辆 39 · 排队 324900 行 · 轨迹 1618385 行`，工具栏显示「已到达 end_time（复位后可继续）」 |
| 7 结果导出 | 结果面板导出目录改为 `result_export`，点「导出 CSV」 | 成功写出 `1798638345759-simQueue.csv`（1,454,931 B）与 `1798638345787-simTrajectory.csv`（17,934,349 B）；首行表头 `时间,路段编号,车道编号,排队长度` / `simTime,vehicleId,x,y,z,radian,speed` 正确 |
| 8 对比分析与报告 | 对比面板加载 `exp_out/attempt-1/data` | 识别为 `highM 实验 cases.csv`（2 行 25 列）；复核 8 项全通过（analysis 完成、missing=0、invalid=0、行数=present、逐窗 228、expected=present、manifest 指纹、配对键唯一）；指标 `exits`、参考策略 108、目标 90 得均值差 `-53.0000`，`n=1` 时判 `配对样本不足（n<2，不计算区间）`；导出到 `compare_out` 生成 `comparison.json`（6,222 B）与 `comparison.md`（5,241 B），含指标口径、输入指纹、复核结果 |
| 9 双实验回放 | 回放面板填 `runs/v040_formal/runs/rust__d_critical__fixed-108__seed-default/attempt-1` 与 `...fixed-60__seed-default/attempt-1` | 显示 `路网一致 · 采样间隔 0.1 s · 共同范围 tick 2..=1801（0.2–180.1 s）`，缺帧 `A 0 帧；B 0 帧`；A/B 元数据与限速 108/60 正确；播放/暂停、跳到时段终点（tick 1801：A 0 辆、B 5 辆）、时间轴单击跳转（tick 651：A 36 辆、B 42 辆）与双侧地图同步均正常。样本 `samples.jsonl` 仅记到 180.1 s，面板按实际范围标注 |

## 发现与已立项工单（同日批次 349 已修复）

以下 3 条已按用户 2026-12-30 指示立项：W1→T-1239、W2→T-1240、W3→T-1241（先定口径）。同日晚间批次 349 已实现并归档：T-1239（`465994a`）、T-1240（`5e4535a`）、T-1241（`1bb69fa`，用户定口径 (a) 接受规范 XML 全量重写并在面板与保存预览明示）。

### W1 运行中的 attempt 在历史列表显示为「失败」

工单：T-1239（已修复）。

- 现象：启动批量实验后，主状态为 `运行 · attempt 1 · 进度 0/2（失败 0）`，下方「历史尝试」立即显示 `attempt 1 · 失败 · 进度 0/2（失败 0）`，重试详情为 `sctrain-base-d7-i7_s7_v90_r1: 任务状态 running`；暂停后显示 `已暂停`，完成后恢复正确状态。
- 证据：`gui/src/experiment.rs::summarize_attempt` 只在 `analysis_complete + dashboard.html` 齐全时返回 `Done`、`paused.marker` 存在时返回 `Paused`，其余一律 `Failed`；`failed_task_error` 把 `validation.ok == false`（运行期任务的初始 `validation.ok=false`，`status=running`）也当失败。实测 `task.json` 运行期 `status="running", validation={"ok":false}`。
- 影响：实验运行期间历史列表误导性地把当前 attempt 标为失败；不影响实际任务与结果。
- 建议：`summarize_attempt` 读取 `progress.jsonl` 最近 `run`/`task` 状态，运行/排队中返回 `Running`/`Queued`（或区分 `missing analysis` 与真正失败）。

### W2 场景模式下被忽略的配置仍可操作可编辑

工单：T-1240（已修复）。

- 现象：选择场景 `train-base-d7-i7` 后，需求倍率（75/100/125）、交互种子（default/7/17）仍高亮可点，当前地图输入框仍可编辑；但任务数预览随场景模式变为 `限速档位数 × 重复数`（6 档时 54→6，保留 90/108 时 2），计划 JSON 只带 `scenario`、不带 `demands`/`seeds`/`net_path`；若同时填当前地图，只有点「启动」校验时才报 `多场景模式与当前地图 net_path 不能同时设置`。
- 证据：`gui/src/experiment.rs::ExperimentConfig::task_count/plan_json_in`；UI 的 `demand/seeds` 控件无条件渲染，未按 `scenario_mode` 禁用。实测选择场景后需求倍率/交互种子仍为选中态，任务数 54→6→2 仅随限速变化。
- 影响：用户会以为这些选项作用于当前场景配置；属可避免的误配置路径（有校验兜底，不产生错误结果）。
- 建议：场景模式下置灰/隐藏需求倍率、交互种子、当前地图（或选择场景时自动清空并提示），在控件旁说明「场景模式由 catalog 决定需求与种子」。

### W3 保存前差异预览只列字段语义差异，落盘会重排并归一化全文件

工单：T-1241（已修复，口径 (a)）。

- 现象：仅修改路段 1 描述后，差异预览只列 `路段 1 描述: "" → "main1"`；确认保存后 `highM_walk.xml` 由 15,646 B 单行变为 16,295 B、107 行。逐属性核对（`xml.etree` 对比副本与原文件）：数值语义未变，但未编辑内容文本被归一化/补齐：
  - `route` `width` `7.0` → `7`（路段 1 与路段 4 均改）；节点 `x/y/z` `0.0` → `0`；
  - 全部 11 条 `lane` `speed` `30.0` → `30`，并新增空属性 `allow="" disallow="" changeLeft="" changeRight=""`；路段 4、5 的 2 条车道补 `laFunction=""`；
  - 未知段落/属性顺序保留（`NetworkDoc`），保存校验通过且重新载入可读。
- 证据/原因：`gui/src/road_editor.rs::save` 先 `ensure_table_drafts_applied`/`apply_drafts`，`apply_drafts_to` 对全部路线/车道/节点调用 `update_node_coords/update_route/update_lane`，把界面具型化行（含默认值）整体写回 `NetworkEditModel`，从而触发全文重序列化；差异预览比较的是界面行快照，不含落盘文本归一化。
- 影响：若用户按字节/原始 XML 差异核对编辑结果或做文件指纹，编辑一个字段会产生全文件级 diff；语义与仿真加载不受影响（实测 `load_network` 校验通过）。属产品口径问题（是否要求最小字节写回），而非直接错误。
- 建议：先定口径——(a) 接受全量归一化，但在差异预览和面板文案中明示「保存按规范 XML 重写，未编辑字段数值文本可能归一化并补空默认属性」；或 (b) 改为仅提交真正变更的字段/行（`apply_drafts_to` 按 dirty 行），保持未编辑属性原文本。

## 未覆盖范围

- 未走查「合成路网需求」面板（T-1227 的任意路网 carInput 分段编辑）、路网编辑的另存为/画布拖拽控制点/撤销重做、对比面板的另两类归档（研究包 `metrics_by_run.csv`、合成矩阵清单）、回放面板的错配路网拒绝与缺帧样本、Java 路径与真实发行包解压（沿用 [交付验收记录](delivery-acceptance-2026-12-30.md) 的既有结果）。
- 本次为手册式桌面走查，未新增或修改自动化测试；若要固化上述修复/行为，再按仓库出口门验证。
