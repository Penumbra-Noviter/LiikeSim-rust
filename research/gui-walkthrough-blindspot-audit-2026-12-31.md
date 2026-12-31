# GUI 走查盲区只读审计（2026-12-31）

> 对象：[`gui-manual-walkthrough-2026-12-30.md`](gui-manual-walkthrough-2026-12-30.md) §「未覆盖范围」列出的四类面板。
> 方法：只读代码审计，不启动 GUI、不改 `src/**`、不跑仿真与 Java。缺陷类限定为 **W 类**（W2/W3 同族）：
> 入口或控件可操作但效果被丢弃；界面显示与落盘/生效不一致；拒绝路径不完整导致「看似成功但结果错」。
> 每条结论附 `file:line`；凡标「实测」的条目已在真实归档上复算过。

## 结论速览

| 区域 | 发现 | 最高级别 | 是否影响真实工作流 |
|---|---|---|---|
| 对比面板 | 1 高 + 3 中 + 3 低 | 高 | 是：正式矩阵归档零结果仍可导出 |
| 保存预览/另存为/撤销 | 1 高 + 2 中 + 3 低 | 高 | 是：预览可被绕过，写盘内容未复核 |
| 合成路网需求面板 | 1 中 + 3 低 | 中 | 是：派生副本可静默覆盖其它路网 |
| 双实验回放 | 2 中 + 4 低 | 中 | 部分：真实两层汇总归档被误报 |
| 车道 `allow`/`disallow`（跨区） | 1 中 | 中 | 是：可编辑可落盘，两端仿真都不消费 |

严重度口径：**高** = 用户会据此得到与事实相反的结论，或安全门形同虚设；**中** = 归因错误、破坏性写入无门槛、真实归档被误判；**低** = 潜伏（现有配置不触发）或纯显示。

## 1. 对比面板

### 1.1【高·实测】复跑行让正式归档整盘不可比，零结果仍可导出

配对键是 `(demand_id, seed, repeat, arm_id)`，**不含 `rerun` 与 `engine`**（`gui/src/compare.rs:377-379`）。只要任一键重复，`compute_comparisons` 直接返回空（`:726-733`、`:741-743`），所有策略消失。

实测 `runs/v040_formal/metrics_by_run.csv`、`runs/v040_formal_v3/metrics_by_run.csv`、`runs/v040_formal_v4/metrics_by_run.csv` 各 **恰好 1 条重复键**，重复的两行是：

```
rust-ramp_merging-d_critical-fixed-108-seed-default        rerun=False
rust-ramp_merging-d_critical-fixed-108-seed-default-repro  rerun=True
```

归档自己的分析把 `rerun=True` 排除在外（T-1270 的 469→468 就是剔这条），对比面板不排除，于是 v4 正式矩阵一条差值都算不出。

缓解与缺口并存：`配对键唯一` 检查会变红（`:440`），所以不是无声失败；但主区域只写「没有可比较的其他策略（或参考策略无匹配行）」（`:1357`），把原因指错；`export` 只检查「已加载 + 导出目录非空」（`:1157-1186`），零结果照样写盘并报「已导出」。

现有测试挡不住：`research_kit_and_synthetic_archives_are_recognized_when_present`（`:1663-1692`）只加载 `runs/research1164`（单数据行、天然零配对），无多臂、无 rerun 用例。

### 1.2【中·实测】归档自身的 invalid 判定不进面板

- `runs/research1164/data/report.json`：`verdict.verdict=invalid`、`D_valid=[]`。
- `runs/synthetic_v1_formal/manifest.json`：`all_ok=false`、`overall_verdict=invalid`、`exit_code=1`。

面板五项检查（`:500-538`）查的是「文件在不在、manifest 与 inventory 互不互相一致」，最后一项明写「不重算配对差值，不替代预注册记录」，所以不算撒谎；但它**从不显示归档自己的 verdict**，用户看到 5/5 全绿。更麻烦的是测试把这两份 invalid 归档的全绿写成了断言（`:1673`、`:1699`），盲点被固化成通过条件。

### 1.3【中】正式排除集不参与计算

`report.json` 读了但只查存在性（`:412`、`:426`），`excluded_demands`/`D_valid` 从未解析。正式判定因 G4/G2 排除的需求行仍进入描述性差值与总体 CI，面板只用一句「正式判定见 report.json」免责。

### 1.4【中】「输入指纹」绑定不到被对比的文件

`gui/src/compare.rs` 里 `sha256` 出现 **0 次**。指纹是路径 + 行数 + 列名 + `manifest`/`analysis` 原文（`:947-956`）。改一次 CSV 再导出一份报告，两份 `input_fingerprints` 无差别，无法证明报告对应哪版归档。

### 1.5【中低】空归档可加载可导出

只有表头的 `cases.csv`/`metrics_by_run.csv`、解析失败的 `manifest.json` 都能加载成功（`:234-262`、`:552-619`、`:341-459`），随后导出空报告并报「已导出」。

### 1.6【低】缺 `seed`/`repeat` 静默补默认值，两格式还不一致

研究包补 `"default"`/`"1"`（`:366-375`），highM 保留空 `seed`、只补 `repeat="1"`（`:588-592`）。缺轴被补齐而非拒绝或告警。

### 1.7【低】缺指标行静默丢弃，报告无 unpaired 计数

缺指标或缺参考行直接 `continue`（`:762-779`），报告只输出 `n`（`:957-975`），样本量缩水无提示。

## 2. 保存预览 / 另存为 / 撤销重做

### 2.1【高】预览请求时冻结、确认时按当前状态落盘，预览窗不是真模态

- 请求瞬间冻结差异：`lines: self.diff_lines()`（`gui/src/road_editor.rs:4189-4197`、`:4199-4211`）。
- 确认时直接保存当前 session，不重算、不校验修订号（`:4213-4229`）。
- 预览窗是普通 `egui::Window`（`gui/src/road_editor/ui.rs:1255`），注释自己写的是「模态意图」；`modal_open` 只门控撤销/重做/保存/另存为/重新载入五个按钮与三个快捷键（`ui.rs:51-79`、`:143-176`）。
- 其余入口在看预览期间仍可操作：表格单元格编辑（`ui.rs:246-262`）、车道宽（`ui.rs:441`）、车道「＋/－」（`ui.rs:262-270`）、画布拖拽（`gui/src/canvas_interaction.rs:150` 的准入只判 `geometry_edit`/`visible`/`net`）。

后果：点「保存」→ 预览说「与已保存版本无差异」→ 在窗外改一个单元格 → 点「确认保存」→ 写盘内容里的这处改动**从未出现在任何差异里**。另存为时这是唯一一次核对新文件内容的机会，等于「看似已确认、实际未确认」。

现有测试挡不住：`save_preview_covers_route_type_nodes_lane_direction_and_la_function` 只在「先改、后请求预览」的顺序下断言 `preview.lines == diff_lines()`；headless 测试也覆盖不到窗口层次。

### 2.2【中】路段「宽度」单元格可编辑但被车道宽度和覆盖

`apply_drafts_to` 先按行写 route width（`gui/src/road_editor.rs:3146`），随后对每条车道传 `width`（`:3159`），`update_lane` 用车道和强制写回 route width（`src/network_edit.rs:1445-1459`、`:1541-1551`）。于是：

- 改路段宽度单元格 → 预览出现这条变更 → 落盘被覆盖 → 单元格自动回退（`road_editor.rs:2056-2064`）；
- 反向条件性缺陷：源文件 route width ≠ 车道和时，零编辑保存预览为空，落盘却改了 route width。仓库现有解码路网两者一致，未观察到实例。

现有测试挡不住：夹具 `multi_lane_xml` 的 route width 10.5 恰等于 3×3.5；预览测试的字段清单不含 route width。

### 2.3【中】另存为不校验外部修改，也不拦「目标 == 当前路径」

`save()` 有 `ensure_source_unchanged()`（`:2745`），`save_as()` 没有（`:2753-2763`）；而保存被拦时的提示原文是「请另存为新路径或重新载入」。于是：源文件被外部改 → 保存被拒 → 按提示另存为 → 粘回同一路径 → 直接覆盖外部新版，无任何确认。另存为到任意已存在路网同样无覆盖提示；预览只相对「当前打开文件」比较，会把「与已保存版本无差异」误读成目标文件没变。

### 2.4【低】拖拽中途撤销污染撤销栈并静默清空重做栈

快捷键门控只看 `modal_open` 与会话存在（`ui.rs:54-80`），不看在途拖拽；`undo`/`redo` 不重置拖拽槽（`gui/src/road_editor/history.rs:24-47`、`:94-115`），而 `end_drag` 用的是 `begin_drag` 时的旧快照入栈（`txn.rs:232-250`），`push_undo` 会清空 redo。表现为重做栈被无声清空，并多压一个等于拖拽起点的撤销步。

### 2.5【低】每次拖拽 move 都拍全量快照（含整网克隆），结果被丢弃

`txn.rs:121` 无条件拍 `EditorSnapshot`，`commit_drag_move` 只用 `before`、把本次快照丢掉（`:219-229`）。大路网拖拽每帧深拷贝 model 与全部表，影响帧率不影响结果。

### 2.6【低】任何一次保存成功都会重建 Simulator，运行中的仿真被静默丢弃

保存成功固定返回 `Reload(path)`（`road_editor.rs:4222-4225`）→ `app.rs:1240-1243` → `request_load` → 新建 `Simulator`。消息只说「已保存并校验」，不提示仿真已重置；零差异保存同样重置。

## 3. 合成路网需求面板

### 3.1【中】派生副本可静默覆盖其它路网，与「不覆盖原始资产」矛盾

`save_derived` 只拦「输出 == 当前载入的源文件」（`gui/src/scenario.rs:1147-1149`），错误串却写「不得覆盖原始路网或预注册资产」；`save_and_validate` 落到 `save_to`，对已存在目标直接原子替换（`src/network_edit.rs:2677-2691`）。把输出填成 `networks/highM.xml` 或某份预注册路网会被静默覆盖，且重开核对只比内存与落盘，保存时一切显示正常；冻结哈希锚点要等下游检查才发现。仓库无「受保护资产」名单，Python 侧 `PREREG_ANCHORS` 也不覆盖路网文件。

### 3.2【低】基准为 0 的行百分比列显示 100%

`percent()` 在 `base_volume == 0` 时返回 `None`（`gui/src/scenario.rs:1052-1055`），UI 用 `unwrap_or(100.0)` 兜底（`:1381`），把「未定义」显示成「满载」。

### 3.3【低】从实验面板进入不预填当前地图路径

`open_for_experiment` 只置标志与可见（`:1277-1280`），用户必须手打源路径。

### 3.4【低】成功消息在非实验入口也声称实验会用该副本

保存成功文案带「（实验任务会按需求倍率统一缩放每条 carInput）」（`:1257`）。从顶部菜单直接打开面板时不会发生 handoff，读起来像「已接入实验」。

## 4. 双实验回放

### 4.1【中】零宽选区后播放/单步/缺帧跳转静默失效，单 tick 共同范围文案自相矛盾

`set_range` 只夹取不拒绝（`gui/src/replay.rs:706-718`），拖出 `lo == hi` 后 `toggle_play` 直接 `return` 且不写 `notice`（`:764-766`），`seek_missing` 返回 `None`（`:727-729`）。选区高亮宽度为零像素，用户看不出已塌缩。

若两侧共同范围只剩一个 tick，时间轴写「无共同时间范围」（`:1078-1087`），而元数据同时写「共同范围 tick N..=N」（`:940-946`）。

现有测试挡不住：`playback_selection_clamps_and_stops_at_range_end` 只测 `5..10` 与夹取，无 `lo == hi` 用例。

### 4.2【中·实测】两层汇总归档被误报「缺少 record.json」

`summary_scope_hint` 只探 `direct/` 与 `direct/*/` 的 `windows.jsonl`（`:202-211`）。仓库真实归档 `runs/b273` 的布局是 `b273/test/<case>/windows.jsonl`（两层），且 `b273`、`b273/test` 下都没有 `cases.csv`/`analysis.json`/`progress.jsonl`/`replay`，于是落到兜底文案「缺少 record.json（请选择单次运行目录…）」（`:257-263`）。同样内容放在一层（`runs/b272`）则正确给出「逐窗汇总，可用范围为指标」的提示，差异纯由探测深度造成。

### 4.3【低】「路网一致」只比 `StaticView`，需求/静态路由差异被接受，错误文案字段集不符

判据是 `StaticView` 全字段相等（`:625-630`），而 `Network.car_inputs`/`static_routes`/`nmv_inputs` 不在其中；`record.json` 里的 `net_decoded_sha256` 从未被读。仅需求或静态路由不同的两张网会被标「路网一致」；反向，仅 `endTime` 或车型表不同会被拒，错误串却把原因限定为「路段/车道/连接器/节点/信号/采集点不一致」。

### 4.4【低】采样间隔容差 1e-9 被 `dt` 二次拦截

`:619-624` 放行 ≤1e-9 的差，同值又被当作 `StaticView.dt` 参与相等比较（`:625-630`），于是被报成「路网不匹配」。现存归档全为 0.1，潜伏。

### 4.5【低】`tick_s < 0.1` 时秒数按 1 位小数显示

`:940-946`、`:1058-1066`、`:1228-1233` 都用 `{:.1}`。`tick_s = 0.05` 会显示「采样间隔 0.1 s」。现存配置全为 0.1，潜伏。

### 4.6【低】失败/截断运行的原因不展示，尾部一律标成缺帧

`ReplayRunMeta`（`:57-69`）不含 `errors`/`time_checks_ok`/`sentinel_ok`/`reset_ticks`，只显示 `status`。实验中断的归档会把尾部上千 tick 画成红「缺帧」，读起来像采样器漏帧而非运行失败。

## 5. 跨区发现：车道 `allow`/`disallow`（源码仲裁结论）

**原版不消费车道级 `allow`/`disallow`**，本实现与源码一致；可编辑但不生效属于文档与界面口径问题。

证据链（`<RS>` = 仓库根下 `rs\`，见 `wiki/reverse-map.md`）：

1. `rs\decompiled\com\nj\simapp\utils\global\XMLUtils.java:422-425` 把两个属性读成 `components.route.Lane` 的字符串字段 `allow`/`disallow`。
2. 仿真实体 `rs\decompiled\com\nj\simapp\simulation\car\entity\Lane.java:59` 复制的是 `lane.getForbidCarTypes()`，不是 `getDisallow()`。
3. 全树只有 `components\tollstation\TollStationUtils.java:513-557` 会填 `forbidCarTypes`，即收费站逻辑。
4. 因此通用仿真里 `disallowedVehicleTypeNoList` 来自收费站，路网 XML 的 `disallow` 只被原样保存与回写。

本实现侧：`LaneInfo` 不解析两属性，`lane_state` 以 `None => Vec::new()` 兜底（与源码一致）；而编辑器**可编辑并落盘**这两个属性（`gui/src/road_editor.rs:3160-3161` → `update_lane`）。

需要改的是：文档里「XML 是无记录时的默认来源」改成「本实现与原版均不消费车道级限行属性，仅原样保存」；界面在车道编辑处给出同义提示。仿真语义不动。

## 6. 工单处置

批次 356 立项并实现前四票（用户 2026-12-31 裁定「修两条高 + 破坏性写入」）：

| 编号 | 范围 | 级别 | 状态 |
|---|---|---|---|
| T-1271 | 对比面板排除 `rerun=True` 行 + 零配对阻止导出 + 改正提示 | 高 | 已实现 |
| T-1272 | 保存预览确认时重算差异，内容变化即拒绝写盘（另存为路径输入同时冻结） | 高 | 已实现 |
| T-1273 | 派生副本只覆盖本会话刚写出的副本，其它既存路网拒绝 | 中 | 已实现 |
| T-1274 | 另存为拒绝当前路径，预览点名目标并在既存时披露覆盖 | 中 | 已实现 |

以下六票已在批次 357 实现（用户 2026-12-31 指示「按顺序一个一个做」）：

| 编号 | 范围 | 级别 | commit |
|---|---|---|---|
| T-1275 | 回放零宽选区拒绝/提示 + 单 tick 共同范围文案 | 中 | 179b904 |
| T-1276 | 回放汇总归档探测支持多层 `windows.jsonl` | 中 | b470d84 |
| T-1277 | 车道 `allow`/`disallow` 文档口径 + 编辑器提示（源码已仲裁） | 中 | 20b3e50/60950ab |
| T-1278 | 对比面板显示归档 verdict 与排除集 | 中低 | b5612c5/60950ab |
| T-1279 | 路段宽度单元格与车道和的冲突处理 | 中低 | 727cff9/60950ab |
| T-1280 | 对比指纹加入被对比文件 SHA256；空归档拒绝导出 | 低 | 348010b/60950ab |

## 7. 复核过但排除的候选

- 回放按索引对齐导致不同时刻并排：不存在，按 tick 值取帧（`gui/src/replay.rs:137-139`、`:1229`）。
- 保存后撤销把已保存内容覆盖回去：不存在，`reset_history` 同时清双栈并刷新基线（`road_editor/history.rs:18-22`），`history_barrier` 阻止帧末补压。
- 拖拽导致撤销粒度变成一帧一步：不存在，活动槽只用拖拽前快照（`txn.rs:219-229`）。
- 拖拽中途换文件/关面板留下未收口槽：`canvas.reset` 按原因先 `end_*`，`open_path`/`restore` 走同一复位清单，未发现悬挂。
- 预览与落盘因 W3 全量归一化不一致：仅文本层（缩进/换行/`7.0→7`），已有常驻 notice，语义未变。
- 场景模式下在实验面板打开需求编辑后被`attach_network_path`静默忽略：入口按钮在该模式不渲染（`gui/src/experiment.rs:1815-1828`），不可达。
- 对比面板跨归档把同名列当同一指标：一次只加载一个归档，无跨归档差值路径。
- 对比面板 invalid 行混入统计：生产路径 `benchmarks/vsl/analyze.py:326-336` 只把通过校验的行写进 `cases.csv`。
- 回放缺帧处插值或静默补帧：不存在，缺帧侧只画标注（`replay.rs:1267-1280`）。

## 8. 审计边界

- 全部结论来自静态阅读与既有归档复算；**未**启动 GUI，未在真实窗口上验证布局与点击路径，因此「控件可操作」类结论依据是 `add_enabled`/准入条件与窗口类型，不是实测点击。
- 子智能体返回的分级已按证据复核并下调过两处（对比 1.1 由「高」降为「高·但检查会红」、1.2 由「高」降为「中」）。
- 未触碰 `src/**`、`LS_*`、`Cargo.*`、`runs/` 基准资产与冻结预注册。

## 9. 修复落地与复核（批次 356，2026-12-31）

提交：立项与本文 `207dada`；实现 `90c0440`（T-1271）、`4648b9b`（T-1273）、`ed56397`（T-1272+T-1274）。

四票实现后经独立复核（0 Critical / 2 Important / 4 Minor），Important 与 Minor 全部在本批处理：

| 复核项 | 结论与处置 |
|---|---|
| I1 导出守卫第二条件不可达 | 采纳。`compute_comparisons` 对每个目标策略都 push（`gui/src/compare.rs:818`），键唯一且有 ≥2 策略时它不可能为空；只有参考侧缺行时才是「非空但 `overall.n == 0`」。判据改为 `is_empty() || all(n == 0)`，并补「跨场景、参考侧无可配对行」用例。单臂归档仍可导出，但消息明说「无配对结果：归档只有单一策略」。 |
| I2 默认另存为目标就是当前文件 | 采纳。打开文件即把「另存为」框预填成当前路径（`gui/src/road_editor.rs:3852`），点按钮会先承诺覆盖再拒绝。改为在 `RequestSaveAsPreview` 就地报错、不开预览。 |
| M1 配对键重复提示仍指向复跑行 | 采纳。复跑行已在加载期排除，提示改为「同臂多引擎或重复写入」。 |
| M2 行数口径与标签 | 采纳。`cases_csv_rows` 改回真实 CSV 行数（配对行 + 复跑行），另加 `pairing_rows`；检查项改名「非复跑行状态全部 valid」并写明排除条数；面板括注删掉未校验的「与归档自身分析一致」。 |
| M3 canonicalize 分支无覆盖 | 采纳且发现原断言是假绿：`Path` 的 `Eq` 会归一 `.` 分量，`dir/./file` 根本没走到 `canonicalize`。改用 `sub/../file`（`ParentDir` 不会被 `Eq` 归一），两处各补一例，变异确认才真正变红。 |
| M4 校验失败后 `last_saved` 不登记 | 采纳。落盘成功即登记，重开核对失败后重试同一路径不会被「目标已存在」挡住。 |

由此 §1.5「空归档可加载可导出」一并关闭：表头-only 的 CSV 解析出 0 行，`pairing_keys_unique` 为假，多臂或零行归档都会被导出守卫拦下。§1.2/§1.3（归档 verdict 与排除集不进面板）仍为未立项候选。

**新增变异证据**（每项去掉守卫后对应用例变红）：`rerun` 排除、导出守卫第二条件、预览内容校验、派生副本既存目标、另存为同路径、两处路径归一。

**一个操作事故（已修）**：T-1273 首次变异实验把守卫改成 `if false`，测试夹具当时指向仓库真实资产 `networks/consecutive_merge_diverge_highway.xml`，变异轮真的覆盖了它。已从 HEAD 还原，并把夹具改成临时副本 —— 测试不应把仓库资产放在可写路径上。

## 10. 剩余六票的落地与复核（批次 357）

六票实现后经独立复核（0 Critical / 1 Important / 3 Minor），全部处理：

| 复核项 | 结论与处置 |
|---|---|
| I1 判定配色把 `conflict`/`not_supported` 判成成功绿 | 采纳。生产端词表：`analysis.py` 出 invalid/conflict/supported/partial/inconclusive，`evidence.py` 出 invalid/not_supported/inconclusive/supported（smoke 另有 not-run-rust-smoke）。改为红（invalid/conflict/not_supported/fail）、黄（partial/inconclusive/not_comparable/not-run/smoke）、绿（supported/ok），词表外不兜底成绿；补词表断言。 |
| M1 指纹在导出时重读磁盘 | 采纳。改为在加载解析的同一份字节上取 SHA（`ExperimentData::table_sha256`），导出不再读盘；补「未重新加载时指纹不变」用例。 |
| M2 `comparison.md` 缺归档判定 | 采纳。「复核结果」表上方单列「归档正式判定：**X**（来源，由归档给出，本报告不重算）」。 |
| M3 「XML 默认」注释残留 | 采纳。`lane_state.rs` 的 `banned_types()` 文档、`sim/view.rs` 的三字段说明、`wiki/file-tree.md` 同步改为「回落到 XML 值；限行车型为空列表」。 |

另按复核建议把 `derived_route_widths` 的夹具从 `3.5/3.5` 换成 `3.3/3.3`：二进制精确值测不出求和精度被改坏（中转 `f32` 会得到 6.5999999 而非 6.6）。

**验证**：GUI 库 503 passed、主 crate 1154 passed；八处新断言逐个变异确认变红；`gate --full` 15/15 PASS（G1 不变）；发布构建 + GUI 冒烟 17/17。

