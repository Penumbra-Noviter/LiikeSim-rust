# 决策记录（ADR-40–ADR-55）（`PROJECT_REFERENCE.md` §6 分卷）

> 2026-12-30 分卷：原第三卷（ADR-25–ADR-51）接近 100 KB 硬顶，ADR-25–ADR-39 已逐字迁入 [adr-25-39.md](adr-25-39.md)；本卷收录 ADR-40 起的决策，编号与标题不变。
> [第一卷](adr-1-12.md) 收录 ADR-1 至 ADR-12，[第二卷](adr-13-24.md) 收录 ADR-13 至 ADR-24。

<a id="adr-55"></a>

### ADR-55：场景目录的 `network` 字段与六段需求契约（2027-01-01，T-1305）

> **状态**　已实施。

**背景**　场景目录（`benchmarks/vsl/scenarios/catalog.json`）的 `network` 字段必须是 `"highM"`：`scenario_library.py` 与 `gui/src/scenario.rs` 各两处硬拒，保存时还重写回 `highM`。场景本身的语义是「两条入口 × 三个时段」六条 `carInput` 的百分比，与 highM 的六个需求输入一一对应；换成别的网就没有表达方式，`scaled_net` 也硬校验 `HIGHM_VOLUMES`。

**最终选择**

- `network` 是本仓相对路径（`networks/<id>.xml`）或纯标识符；纯标识符按旧口径映射到 `networks/<id>.xml`。保存回写原值，不再重写成 `highM`。
- 场景语义固定为六段：`mainline_pct` 与 `ramp_pct` 各三个时段，对应路网文档顺序的前三条与后三条 `carInput`。角色分组（哪三条属主线、哪三条属匝道）由调用方按 profiling 时的顺序决定，本契约不推断拓扑。
- `scaled_net(source, pcts, volumes=None)`：`volumes` 是期望基线，缺省沿用 `HIGHM_VOLUMES`，保持既有调用契约；`scenario_net` 改为从 `source` 自身读基线。
- 条数不匹配时报错并指引改用 `net_path` 加需求倍率，不做 `zip` 静默截断。

**理由**　把「场景只能跑 highM」换成「场景可跑任何六段网」，代价是显式声明基线来源，收益是非 highM 网能复用既有场景工作流（需求曲线、分段核对、计划生成）。首样本 `orig_trunk_demo_a`（原版示例干线一，六条 `carInput`）。

**边界**

- 不新增 `LS_*`；不改 socket 协议、仿真核、默认标定或 G1。
- 场景与 `net_path` 仍互斥；`plan.scenario.network` 只在场景模式下生效。
- GUI 场景编辑器画布基线固定按 highM 六卷值展示，非 highM 目录在面板顶部明示「绝对流量仅作参考」，需要按实际基线编辑请走实验面板的「当前地图」。
- 两入口三时段之外的拓扑（单入口、三入口以上）不在本契约内，需另立 ADR。

**验收**　生成期与装载期同口径：`plan_contract.normalize_scenario` 允许可选 `network` 并拒绝绝对路径与 `..`；`scenario_library` 把 `network` 传播进每个场景并纳入去重键；`sweep.scenario_net` 用网自身基线逐段缩放。测试覆盖非 highM catalog、按自身基线缩放、100% 逐条不变、两入口网被拒并给出方向；GUI 覆盖非 highM 目录 round-trip 与空/越界 `network` 拒绝。

**证伪面**　若同一场景在非 highM 网上按 highM 基线缩放、100% 改变字节、条数不匹配被静默接受，或保存把非 highM 目录改写成 highM，票据失败。

<a id="adr-54"></a>

### ADR-54：crate 版本升 1.0.0，`deps` 判据收窄为除本 crate 自身 version 外零 diff（2027-01-01，T-1294）

> **状态**　已实施。修订 [ADR-36](adr-25-39.md#adr-36) 中「不改 `Cargo.toml`/`Cargo.lock`、crate 版本仍为 0.1.0」的约束；`VERSION` 仍是发行号的唯一来源。

**背景**　[ADR-36](adr-25-39.md#adr-36) 把 crate 版本定为「由各 `Cargo.toml` 自管的包元数据」，并以「`Cargo.toml`/`Cargo.lock` 零 diff」为不可变前提：`tools/gate.py` 的 `deps` 段把两个文件相对批基线 `DEP_BASE_COMMIT` 整文件比对，有任何差异即判红。用户 2027-01-01 裁定两个 crate 的版本升为 1.0.0。升版必然改动 `Cargo.toml` 的 `version` 行与两个 `Cargo.lock` 里对应 `[[package]]` 块的 `version` 行，旧判据会把它判红。零新增依赖这条硬门的理由没有变；变的是本 crate 自己的版本号不再算作依赖变化。

**最终选择**

- 根 crate `liikesim-rs` 与 GUI crate `liikesim-gui` 的 `version` 均为 `1.0.0`。两个 `Cargo.lock` 由 cargo 自身刷新，除对应的 `version` 行外没有其他差异。crate 版本与发行号（`VERSION`）仍是两个独立编号，互不推导；GUI 横幅继续分列 `发行版 / crate / commit`。
- `tools/gate.py` 的 `deps` 段判据由「`Cargo.toml`/`Cargo.lock` 整文件零 diff」收窄为「除本 crate 自身 version 外零 diff」。`judge_deps` 不变：收到空文本判 PASS，收到 `None` 判无法判定。变化在 `_deps` 喂给它的文本：
    1. 对 `DEP_FILES` 里的每个文件，基线侧取 `git show DEP_BASE_COMMIT:<file>`，工作区侧直接读文件；两侧的 CRLF 先归一为 LF。
    2. 两侧各自遮蔽恰一行，再交给 `difflib.unified_diff`（`n=0`）；各文件的输出拼接后交 `judge_deps`。
    3. `Cargo.toml` 的遮蔽范围是 `[package]` 表：从 `[package]` 表头行起，到下一行以 `[` 开头的行止。表内有 `name = "liikesim-rs"` 行、且表内恰有一行匹配 `^version\s*=` 时，把该行换成 `version = "<own>"`。
    4. `Cargo.lock` 的遮蔽范围是 `name = "liikesim-rs"` 的那个 `[[package]]` 块：从它的 `[[package]]` 行起，到下一 `[[package]]` 行止。只换块内那一行 `version =`，其他块逐字节保留。
    5. 任一前提不成立都不遮蔽，原文进入比对，diff 保持非空：没有 `[package]` 表、表的 `name` 不是 `liikesim-rs`、表或块内 `version` 行不是恰一行、锁里 `liikesim-rs` 块不是恰一个。
- 批基线取不到（git 不可用、批基线不可解析、基线里没有该文件）仍传 `None`，判无法判定。工作区读不到某文件按非空 diff 判 FAIL，与旧实现 `git diff` 显示整文件删除同向。

**理由**　门禁要防的是依赖集合与依赖版本的变化，本 crate 自己的 semver 不在其中。行级遮蔽把判据收窄到恰一行，其余每个字节仍在比对之内；前提不成立时只会更严，不会假绿。不引入 TOML 解析依赖，`tools/` 的 Python 侧维持零新增依赖，遮蔽逻辑是几十行纯函数，可以脱开 git 自检。

**影响**

- 现在判 PASS：只有本 crate `version` 行变化的 `Cargo.toml`/`Cargo.lock`。以后升版或回退版本都不再需要改门禁基线。
- 仍判 FAIL：新增或删除依赖、依赖版本变化、`[package]` 内其他键变化（如 `edition`）、本 crate 锁块的 `dependencies` 列表变化、`[package]` 表结构异常、锁里出现多个 `liikesim-rs` 块。
- `gui/Cargo.toml` 与 `gui/Cargo.lock` 不在 `DEP_FILES` 内，与改动前一样不受 `deps` 段守卫。
- CI 跑同一组判据：`python tools/gate.py --self-test` 覆盖遮蔽面的纯函数样本，`python tools/gate.py --fast --skip-runs-refs` 走提交前门禁。

**备选方案**

1. crate 版本保持 0.1.0，只升 `VERSION`：门禁零改动，但用户已裁定 crate 版本为 1.0.0，否决。
2. 用 TOML 解析器比对依赖图（解析 `[dependencies]` 与全部 `[[package]]` 后比较）：语义上更贴近「依赖」二字，但要让仓库新增一个 Python 依赖或自写解析器，锁文件的格式头（`version = 4`）也要单独处理；行级遮蔽已把非 version 字节全部留在比对里，否决。
3. 把 `DEP_BASE_COMMIT` 改到升版提交：每次升版都要改门禁基线，而基线一改，上一次基线到新基线之间的依赖变化就脱离比对；否决。

**验收**　`python tools/gate.py --self-test` 通过；`python tools/gate.py --full --only deps` 对升版后的四个 Cargo 文件判 PASS；向根 `Cargo.toml` 临时加入 `anyhow = "1"`（不动 `Cargo.lock`）后同一段判 FAIL，还原后恢复 PASS；两个 crate 的 `cargo build --release --locked` 均成功；GUI `--help` 首行为 `liikesim-gui 发行版 1.0.1 / crate 1.0.0 / commit <短 sha>`；`python tools/gate.py --fast --skip-runs-refs` 全段通过。

**证伪面**　① 依赖版本、依赖集合或 `[package]` 其他键任一变化而 `deps` 段仍 PASS ⇒ 遮蔽范围过宽，判据失效；② `git show` 取不到基线而 `deps` 段判 PASS ⇒ 把「没判成」折成了绿；③ 锁里出现第二个 `liikesim-rs` 块仍 PASS ⇒ 前提检查失效；④ `Cargo.lock` 出现对应 `version` 行以外的差异 ⇒ 本 ADR「cargo 自身刷新、无其他差异」的前提不成立。

<a id="adr-53"></a>

### ADR-53：任意路网 `carInput` 统一需求倍率（2026-12-31，T-1269）

> **状态**　已实施。取代 [ADR-52](#adr-52) 中仅限 100% 和接入副本重置倍率的约束。

**背景**　ADR-52 已把需求编辑器接入实验面板，但当前地图仍只接受 `demands == [100]`，`sweep.py` 也会把同一份 `net_path` 交给所有任务。这样无法使用实验面板已有的 75%、100%、125% 需求档位，也没有逐条 `carInput` 的守恒证据。

**最终选择**

- 对任意路网的每条 `<carInput>`，读取其非负十进制整数 `volume`，按 `(volume * pct + 50) // 100` 计算缩放后的整数流量。
- `pct` 使用计划已有的正整数需求倍率。一个任务内所有 `carInput` 使用同一个 `pct`，不同入口和不同时间段分别计算，不合并入口，也不改变时段、路段或其他 XML 属性。
- 100% 返回原始网络字节。其他倍率保持明文 XML 或 base64 包装表示，并只替换 `carInput.volume` 属性。
- `sweep.py` 按倍率生成 `d75.xml`、`d100.xml` 或 `d125.xml`。只选 100% 时沿用 `current.xml`。任务的 `net_file` 指向对应文件，清单的 `hashes.net` 记录实际输入。旧清单若记录了默认路网指纹，续跑还须核对归档的 `current.xml` 与当前输入逐字节一致。
- GUI 需求模型增加统一倍率操作，并用逐条结果和总量守恒测试锁定口径。任意路网需求编辑器保存的副本作为 100% 基线，实验任务再按计划倍率派生副本。

**输入约束**　实验路径中的 `carInput.volume` 必须是非负十进制整数。发现小数、负数、缺失属性或没有 `carInput` 时拒绝生成派生网络并报告原因。现有需求编辑器仍可编辑有限浮点值，但这类文件不能进入统一倍率实验。

**守恒口径**　总计划量等于逐条四舍五入后的和。两条流量各为 2 的输入按 75% 缩放，每条 1.5 进位到 2，合计 4。先合计再舍入会得到 3。此约束只校验计划输入，实际投放量还受随机抽样和入口积压影响。

**边界**

- 场景计划仍与 `net_path` 互斥。场景目录的三段倍率继续使用原有 `scenario_net`，不改其字段语义。
- 不新增 `LS_*`，不改 socket 协议、默认仿真路径、highM 基线或对比报告口径。
- 自选路网计划使用 `plan_defaults.json` 的需求档位。为保证仿真侧 `f64` 能精确表示整数，每条基准量和结果均不得超过 `2^53 - 1`。派生器拒绝带 DOCTYPE 的 XML。
- `net_path` 由 Rust `sweep.py` 消费。`cross_engine.py` 拒绝该字段，防止误用默认路网。统一缩放适用于多个入口和出口，现有 highM 逐窗回放仍要求 `RSU_1`、可统计排队的车道和路段 4 单出口。

**验收**　GUI 测试覆盖多条 `carInput` 的统一缩放、逐条结果、总量守恒、100% 基线和保存重开核对。Python 测试覆盖任意数量 `carInput`、base64 与明文输入、任务到网络文件的映射、非整数输入拒绝和 100% 字节保持。实验计划单测确认任意 `net_path` 可与多个需求倍率组合。

**证伪面**　若任一任务复用错误倍率的网络文件、逐条缩放值不符合公式、总量不等于逐条结果之和、100% 改变输入字节，或非整数 `volume` 被静默接受，票据失败。

<a id="adr-52"></a>

### ADR-52：任意路网需求编辑与实验模板接入（2026-12-31，T-1268）

> **状态**　接入派生副本的流程仍有效。需求倍率与副本基准的现行规则见 [ADR-53](#adr-53)。

**背景**　0.6.0 已有 `NetworkDemandPanel`，可按实际 `<carInput>` 分段编辑任意路网并保存后重开核对。实验面板已有 `net_path` 入口，但用户必须离开实验面板手工打开需求编辑器、复制派生路径，再返回填写路径，两个入口没有状态接线。`sweep.py` 已支持 `net_path`，但为避免猜测任意路网的容量，明确要求 `demands == [100]`。

**最终选择**　实验面板新增「打开任意路网需求编辑」入口。应用从该入口打开需求编辑器，需求编辑器成功保存派生副本后通过单向信号把路径交给实验面板。实验面板接收路径时自动清空场景选择、设置当前地图和 100% 需求倍率，保留限速、种子、重复数与输出目录。计划仍使用现有 `net_path` 字段，`sweep.py`、计划 schema、回放与对比口径不变。

**理由**　把已有编辑能力接到已有实验入口，消除手工复制路径这一断点，同时保持容量语义明确。派生副本是用户显式保存的输入，实验运行只读取这份文件，不在模板中隐式重写任意路网需求。

**边界**

- 场景模式仍与 `net_path` 互斥。入口只在需求模式显示，保存结果不会覆盖场景计划。
- 任意路网必须有可校验的 `<carInput>`，保存仍拒绝覆盖源文件并执行重开核对。
- `demands` 仍必须为 `[100]`；若要支持任意倍率，须另立 ADR，先定义每条 `carInput` 的缩放和守恒口径。
- 不新增 `LS_*`，不改 `Cargo.*`、socket 协议、默认仿真路径或 highM G1。

**验收**　GUI 行为测试覆盖入口请求、成功保存后的路径接线、场景模式不接线和 100% 约束。实验计划单测确认接线后生成绝对 `net_path` 且不改变既有字段。以 `networks/multi_entry_exit_highway.xml` 的任意路网需求编辑回归作为真实样本，现有 GUI 测试与文档门禁通过。未运行外部训练端到端矩阵，原因是本票只改变 GUI 接线，训练依赖不在仓库内。

**证伪面**　若保存后计划没有 `net_path`、场景字段与当前地图同时出现、需求倍率不是 100%，或保存动作覆盖源文件，票据失败并保留现场。

<a id="adr-51"></a>

### ADR-51：0.5.0 第三阶段候选三——匝道流量控制研究模式（2026-12-30，T-1237）

> **状态**　用户 2026-12-30 在交接待办中指示继续第三阶段剩余候选；本轮按既有协议 `setLaneOpen` 作为匝道入口开/关闸门走独立 ADR。本 ADR 限定 Rust `ideal` 研究与既有协议驱动，不改默认路径。

**背景**　[路线图](../research/roadmap-0.5-to-1.0.md) §0.5.0 第三阶段要求每次只增加一种扩展权限并单独写设计决策。逐车 VSL 与分路段差异化限速已完成确认矩阵并判 `no_engineering_benefit`（[ADR-43](#adr-43)、[ADR-50](#adr-50)）；第 4 项 VSL 与匝道协同控制按路线图要求等第 2/3 项各自单独验证有收益后再考虑。既有审计指出匝道流量控制「无计量放行 API；`setLaneOpen` 关入口车道可造成 deferred，但语义是车道开闭」，故需要独立设计决策。按 [ADR-50](#adr-50) 同一先例，本轮将既有协议 `setLaneOpen` 的独立研究与驱动走独立 ADR，不改 `src/`。

**研究问题**　在相同 highM 四个需求时间结构、新配对种子与相同动作窗口下，用既有 `setLaneOpen` 仅对匝道入口车道 `(edge=5, lane=1)` 施加周期开/关闸门（120 s 窗口内 4 周期，每周期关 27 s、开 3 s），相对恒 108 与共享 VSL 同窗口 60 km/h 脉冲，能否通过直接调节匝道供给产生可用成本收益并改变出口与入口等待代价。

**设计边界**
- 仅 Rust `ideal`；不改 `src/`、默认仿真路径、默认标定、`LS_*`、既有协议或训练接口；不运行 Java。观察器经现有 `lane_api::dispatch("setLaneOpen", ...)` 驱动，并在每次写入后经 `getSingleLaneInfo` 的 `isOpen` 回读校验（整数完全相等）。
- 匝道闸门臂目标为 `(edge=5, lane=1)`，按计划写 `isOpen=0/1`；不写 RSU 目标、不写共享车型表；其他车道保持 XML 默认 30 m/s。共享臂沿用 `RSU_1` 共享 VSL；恒 108 臂沿用既有 108 目标。共享臂诊断目标 `(2,1..3)` 仅用于与既有报告同口径的速度/有效覆盖统计。
- 已知边界：`setLaneOpen` 语义是入口车道开闭而非逐车计量放行 API；关闭只阻止 road 5 新投放并进入既有 `deferred` 等待队列，不驱逐 road 5 已有车辆（其经 `(5,1)→(2,3)` 驶出不受影响），road 5 单车道无换道；打开时整秒投放受 `entry_clear`（`SEEN_DISTANCE=10 m`）约束，开 3 s 约提供 3 个整秒投放机会（约 1 辆/s 量级）。默认 `LS_DEMAND_STACK` 关（计数模型）。报告须单列这些边界。
- 场景、种子、判定与校验以 [预注册](../benchmarks/vsl/ramp_control/PREREGISTRATION.md) 为准。

**理由**　保持默认兼容模式和 G1 不变，只通过既有协议与独立驱动回答直接调节匝道供给是否能改善总成本与出口/入口等待代价；不新增 seam、`LS_*` 或协议字段，不引入逐车计量信号 API。

**代价与边界**　每周期切换增加两次协议写入与回读；整秒网格与入口净距限制使闸门只能近似节流，不能精确控制单车放行间隔；结论只适用于该 4 场景、新配对种子、4×（关 27 s/开 3 s）开环闸门、目标 `(5,1)` 与当前 Rust `ideal` 语义。

**证伪面**　① 闸门臂若写入 RSU 目标或改变共享车型表，说明机制隔离错误；② 默认路径或 G1 改变、`setLaneOpen` 语义/协议被修改，退出本 ADR；③ 写入失败、回读不一致或 `entered+pending` 守恒破裂，整矩阵 `invalid`；④ 收益只出现在事后挑选的场景/目标/种子，结论无效；⑤ 若必须修改需求投放语义、协议或默认标定才能得到效果，停止并新立 ADR。

**批准门**　用户 2026-12-30 指示继续第三阶段剩余候选（匝道流量控制；VSL+匝道协同按路线图条件暂不启动），本轮按 ADR 执行 Rust `ideal` 预注册、观察器、驱动、开发样本与确认矩阵。Java 对拍、新的 `LS_*`、协议扩展、逐车计量 API、需求语义修改与协同控制仍未批准。

**执行记录（2026-12-30）**　按[预注册](../benchmarks/vsl/ramp_control/PREREGISTRATION.md)完成 4 个 highM 需求时间结构、5 对新配对种子（需求 66101..66105、交互 76101..76105）、三臂（`fixed108`/`shared_vsl`/`ramp_gate`）60 格确认矩阵与 36 格开发矩阵；闸门臂经既有 `setLaneOpen` 只写 `(5,1)`，窗口内 4 个「关 27 s / 开 3 s」周期，不写 RSU/共享车型表，每次写入回读 `isOpen` 校验。**判定 `no_engineering_benefit`**：闸门臂相对恒 108 四场全部 `no_gain`（成本均值 −0.22% 至 +0.66%，最大出口损失 0.49%）；相对共享主比较三场 `ramp_better`、`rapid_fall` `inconclusive`（三场优势来自共享 VSL 成本增加而非闸门臂优于恒 108）。闸门动作可测：动作窗 4 窗关闭 1,080 tick、ramp 入网 33.6–46.0→8.0 辆/格、控制区均速 28.8–39.6→33.9–71.2 km/h，ramp 入口等待增加与主路等待减少几乎相抵。开发 36/36、确认 60/60 格通过校验与 `--check`；未改 `src/`、标定、`LS_*` 或协议，未运行 Java/训练。完整结果见[报告](../benchmarks/vsl/ramp_control/REPORT.md)。

<a id="adr-50"></a>

### ADR-50：0.5.0 第三阶段候选二——分路段差异化限速研究模式（2026-12-30，T-1236）

> **状态**　用户 2026-12-30 批准推进分路段差异化限速，并裁定既有协议 `setLaneSpeedLimit` 走独立 ADR（不计入现有权限）。本 ADR 限定 Rust `ideal` 研究与既有协议驱动，不改默认路径。

**背景**　[路线图](../research/roadmap-0.5-to-1.0.md) §0.5.0 第三阶段要求每次只增加一种扩展权限并单独写设计决策。逐车 VSL 已完成确认矩阵并判 `no_engineering_benefit`（[ADR-43](#adr-43)）。现有协议 `setLaneSpeedLimit` 可写 `(edge, lane)` 限速覆盖层，但既有审计明确其是否算“现有权限”需用户裁定；用户现裁定走独立 ADR，故按候选二单独立项。

**研究问题**　在相同 highM 需求时间结构、新配对种子与相同开环动作规则下，用既有 `setLaneSpeedLimit` 仅对合流段上游路段 2 全部车道施加 60 km/h 120 s 脉冲，相对恒 108 与共享 VSL 同脉冲，能否改变上游到达节奏并产生可用成本收益。

**设计边界**
- 仅 Rust `ideal`；不改 `src/`、默认仿真路径、默认标定、`LS_*`、既有协议或训练接口；不运行 Java。观察器经现有 `lane_api::dispatch("setLaneSpeedLimit", ...)` 驱动，并在每次写入后经 `getSingleLaneInfo` 回读校验。
- 分路段臂目标为 `(edge=2, lane=1..3)` 全部车道，按计划写 108→60→108 km/h 对应的 m/s 值；不写 RSU 目标、不写共享车型表；其他路段保持 XML 默认 30 m/s。共享臂沿用 `RSU_1` 共享 VSL；恒 108 臂沿用既有 108 目标。
- 默认 `LS_FOLLOW_LANE_CAP` 关闭，车道限速只在自由流分支与需求初始速度生效；覆盖层作用于整条车道/整段路段，不能只覆盖路段 2 末尾 100 m；分路段臂与共享臂的差值包含空间范围差。报告须单列这些边界。
- 场景、种子、判定与校验以 [预注册](../benchmarks/vsl/segment_vsl/PREREGISTRATION.md) 为准。

**理由**　保持默认兼容模式和 G1 不变，只通过既有协议与独立驱动回答分路段差异化空间限速是否能改善上游到达节奏；不新增 seam、`LS_*` 或协议字段。

**代价与边界**　每条目标车道每次段切换增加一次协议写入与回读；自由流分支之外的实际响应受限；结论只适用于该 4 场景、新配对种子、60 km/h 120 s 脉冲、路段 2 全车道目标与当前 Rust `ideal` 语义。

**证伪面**　① 分路段臂若写入 RSU 目标或改变共享车型表，说明机制隔离错误；② 默认路径或 G1 改变、`setLaneSpeedLimit` 语义/协议被修改，退出本 ADR；③ 写入失败或回读不一致，整矩阵 `invalid`；④ 收益只出现在事后挑选的场景/目标/种子，结论无效；⑤ 若必须修改跟驰分支、协议或默认标定才能得到效果，停止并新立 ADR。

**批准门**　用户已批准推进分路段差异化限速并裁定 `setLaneSpeedLimit` 走独立 ADR；本轮执行 Rust `ideal` 预注册、观察器、驱动、开发样本与确认矩阵。Java 对拍、新的 `LS_*`、协议扩展、跟驰分支扩展及其他第三阶段机制仍未批准。

**执行记录（2026-12-30）**　按[预注册](../benchmarks/vsl/segment_vsl/PREREGISTRATION.md)完成 4 个 highM 需求时间结构、5 对新配对种子（需求 65101..65105、交互 75101..75105）、三臂（`fixed108`/`shared_vsl`/`segment_vsl`）60 格确认矩阵与 36 格开发矩阵；分路段臂经既有 `setLaneSpeedLimit` 只写路段 2 全部 3 条车道，不写 RSU/共享车型表，每次写入回读校验。**判定 `no_engineering_benefit`**：分路段臂相对恒 108 四场全部 `no_gain`（成本均值 −0.55% 至 0.00%，最大出口损失 0.46%）；`rapid_fall` / `multi_cycle` 与 `fixed108` 轨迹逐格相同，另两场成本略高于恒 108；相对共享的主比较三场 `segment_better`、`multi_cycle` `inconclusive`（三场优势来自共享 VSL 成本增加而非分路段臂优于恒 108）。目标路段脉冲有效覆盖 1.000（共享 0.469–0.499）。开发 36/36、确认 60/60 格通过校验与 `--check`；未改 `src/`、标定、`LS_*` 或协议，未运行 Java/训练。完整结果见[报告](../benchmarks/vsl/segment_vsl/REPORT.md)。

<a id="adr-49"></a>

### ADR-49：TD-346/347 独立新版 v6/v7 预注册——补分组观测与逐周期恢复判定（2026-12-30）

> **状态**　冻结研究方案。[Rust-only smoke](../benchmarks/model_validation/synthetic/matrix/SMOKE_V6_REPORT.md) 与正式矩阵（[v6](../benchmarks/model_validation/synthetic/matrix/FORMAL_V6_REPORT.md) 12 会话、[v7](../benchmarks/model_validation/synthetic/matrix/FORMAL_V7_REPORT.md) 18 会话）均已通过，判定 `supported`。承接 [ADR-44](#adr-44) 与[剩余技术债研究方案](../research/remaining-tech-debt-plans-2026-12-30.md)。运行进度见 [v6 计划](../benchmarks/model_validation/synthetic/v6/PLAN.md) 与 [v7 计划](../benchmarks/model_validation/synthetic/v7/PLAN.md)。

**背景**　v1 合成矩阵中 TD-346（多入口高速 Java r2 降幅 0.7943 m/s 未过 1 m/s）与 TD-347（双路口基线 r2 恢复窗下游穿越为 0）的诊断表明：不是控制/信号机理失效，而是 v1 缺少窗内分组观测与逐周期分类，且 Java 同编号被当作配对。v1–v5 已冻结，任何观测/判定修订须另立版本。

**最小预研**　仅以本机既有 `runs/synthetic_v1_formal/` 密封记录复核原因；未启动新 Java。v6/v7 的 Rust-only smoke 以 `runs/synthetic_v6_rust_smoke`、`runs/synthetic_v7_rust_smoke` 验证完整性 5/5、静态/Rust 行为全过且离线 `--verify` 一致。

**最终选择**
1. 分设 `synthetic/v6`（`multi_entry_exit_highway`，TD-346）与 `synthetic/v7`（`signal_corridor`，TD-347），独立 profile、canonical 锚点、工具与 PLAN；v1–v5 只读，不改网络/需求/控制事件。
2. v6：`pre=[300,599]`、`zone=[900,1200]`；`reference_limit_kmh=40` 对所有臂（含 baseline）统一计算超限；采样新增 `window_group_stats`（edge/lane/origin/OD 样本、占比、均速、超限、静止、`queue_max`、窗内到达）与 `zone_arrival_series`；Java `r1..r5` 独立进程，组级判定（中位差 >1 m/s、精确 5 vs 5 置换 `p<=0.05`、control 内 pre-zone 降幅、构成标准化稳健性、超限响应、控制有响应），`invalid/not_supported/inconclusive/supported` 语义见 PLAN。
3. v7：相位观测延至 10–3600 ticks；按 `(40k,40k+40]` 周期记录实际绿灯区间、穿越归属（绿灯内或结束后 50 ticks）、可放行/晚到/未放行/无车分类、`red_crossings_outside_lag`；保留 v1 routes/clock/events/progression/pre-unchanged 与旧恢复窗 legacy 报告（不把 224.0 s 迁入旧窗）；恢复判定改为 Cycle 5–7 `(2001,3200]` 的 `recovery_phase/service_ok`，`offset10` 纳入恢复检查；Java `r1..r5`（18 会话），全部有恢复需求重复通过判 `supported`，部分失败或恢复需求不足判 `inconclusive`。
4. 矩阵执行器按 profile 调用工具自有 `run_protocol_session` 与 `evaluate_matrix` hook，旧 v1–v5 路径、报告与离线复核保持不变；v6/v7 profile 的 `source_sha256_lf` 锁定新工具及复用的冻结模块。

**代价与边界**　新增两套独立采样/评估器与测试；正式 Java 会话增量 v6 10 个、v7 15 个（均需另行授权）。结果只判结构与方向/恢复服务，不声称数值等价或 highM 验收带；选择 Java 重复数/门槛在冻结前已预注册，不得事后改窗或追加重复。

**证伪面**　若 v6/v7 任一完整性字段缺失、来源哈希漂移、窗口/事件/阈值改变，按 invalid 或作废处理；若 v7 的 Cycle 5–7 出现 eligible 而未放行或红灯越窗穿越，如实失败；若 v6 组级/构成标准化任一不满足，如实记 inconclusive 或 not_supported，不通过追加重复挽救。

<a id="adr-48"></a>

### ADR-48：`signalized_intersection` v5 将恢复窗对齐到恢复后首个东西向绿灯相位（2026-12-30，T-1221）

> **状态**　冻结研究方案。沿用 [ADR-47](#adr-47) 的非对称需求网络，仅修订恢复窗相位对齐。运行进度见 [v5 计划](../benchmarks/model_validation/synthetic/v5/PLAN.md)。

**背景**　v4 在 60/30 非对称需求下判定 `supported`，但恢复窗 `(221,230]` 位于东西向红灯相位（相位 2），控制臂仅凭连接器溢出记录到 1 次东西向穿越，不能独立证明恢复后东西向绿灯服务恢复。v1 的恢复窗 `(165,180]` 位于恢复时刻 150 s 后首个东西向绿灯相位（相位 1，161–180 s）末 15 s；v2 将恢复时刻后移到 200 s 后把恢复窗设为 `(221,230]`，却落在相位 2，v3/v4 沿用了该窗口。v1–v4 已冻结，修订观测位置须另立版本。

**最小预研**　只在 v4 非对称网络（road1=60、road3=30）与 420 s 时序上增加对齐窗口 `(205,220]`；Rust-only 结果 baseline/control 均为 94/94/0，控制臂控制窗东西穿越 8→0、均速 6.3304→1.6037 m/s、静止样本 1522、南北穿越 6→6；`(205,220]` 内两臂东西向穿越各 8 次、出口车道样本各 575，控制臂末车驶出 378.5 s（余量 41.5 s）。

**最终选择**　新增独立 v5 profile、校验器和 evaluator，复用 `networks/signalized_intersection_asymmetric.xml`。唯一修订是把 `recovery_ew_green` 从 `[2211, 2300]` 改为 `[2051, 2200]`，即恢复后首个东西向绿灯相位 201–220 s 的末 15 s（与 v1 恢复窗相对位置一致）。其余沿用 v4 的网络、需求、420 s 时长、t=100/200 s `setPhaseState` 事件、其他窗口、`r1..r5` Java 独立重复、0.1 s post-step 采样、`require_empty` 及全部结构与控制方向门禁；矩阵执行器增加 `--version v5`；v5 源文件指纹补齐 v2–v5 链式复用的全部判定脚本依赖。

**理由**　修正恢复窗的红灯相位歧义，使恢复判据直接观测东西向绿灯服务，同时不改变任何仿真机制、阈值或高流量/非对称需求变量。不新增 `LS_*`，不改默认仿真、协议、Cargo 或 highM G1。

**证伪面**　若任一 Rust 或 Java 重复出现未清空、OD 不闭合、控制窗东西穿越不归零、均速下降不足、南北服务缺失或对齐后的恢复窗无东西向穿越/出口样本，v5 如实记录失败，不修改 v1–v4，也不事后换回 `(221,230]` 或放宽阈值。`supported` 只适用于该非对称需求网络和冻结时序，不表示数值等价或 highM 七项轨迹验收带。

<a id="adr-44"></a>

### ADR-44：五类合成路网按场景独立预注册（2026-12-29，T-1212）

ADR-37 的 `ExperimentProfile` 要求单出口、单个目标路段、VSL 区和固定限速臂。五类样本含多出口选路、
车道封闭、相位写入和仅修改 XML 的偏移对照。用虚构的出口或限速字段填充旧结构会丢失验收语义。

在[合成路网 v1](../benchmarks/model_validation/synthetic/v1/PLAN.md)扩展实验配置，每张网独立声明入口、出口、OD、
对照臂、时间窗、重复数和验收条件。共享原有哈希口径、协议采样与各场景判定器。旧 profile、历史报告和 highM 验收带保持原样。
本版只判断指定需求下能否复现结构和控制响应方向。采样代理必须与守恒、路径及控制证据共同判断。

代价是新格式不能直接交给旧版固定限速 CLI。验收要求离线可独立检查五份配置，拒绝网络、输入脚本和规则漂移，
且缺少引擎、对照臂或重复记录不能判通过。既有样本只用于设计，正式运行另行授权。修订须新建版本，披露已查看的结果。

<a id="adr-47"></a>

### ADR-47：`signalized_intersection` v4 固定总量下改变需求分配（2026-12-30，T-1220）

> **状态**　冻结研究方案。沿用 [ADR-46](#adr-46) 的总需求，调整两个进口的需求分配。运行进度见 [v4 计划](../benchmarks/model_validation/synthetic/v4/PLAN.md)。

**背景**　v3 已在两个进口各 `volume=45` 的均衡高需求下判定 `supported`。该结果覆盖总需求 90 的均衡分配，不能说明高流量集中在受控东西向时，期末清空、南北服务和恢复方向仍成立。v1/v2/v3 已冻结，改变需求分配须另立版本。

**最小预研**　临时网络只把两个 `<carInput>` 改为 road1=`volume=60`、road3=`volume=30`，总需求仍为 90。Rust 420 s `traj_diag` 两次逐字节一致，输出 2,288,600 B。baseline/control 均为 94/94/0，OD 为 1→2=64、3→4=30；控制窗东西穿越 8→0，均速 6.3304→1.6037 m/s，控制臂静止样本 1522，南北穿越 6→6，恢复窗东西穿越 1。

**最终选择**　新增独立 v4 canonical 网络、profile、校验器和 evaluator。唯一变量是需求分配 60/30，其余沿用 v3 的 420 s 时长、t=100/200 s `setPhaseState` 事件、双控制前窗口、`r1..r5` Java 独立重复、0.1 s post-step 采样、`require_empty` 及全部结构/控制方向门禁。矩阵执行器增加 `--version v4`，输出目录与 v1/v2/v3 分离。

**理由**　固定总量改变分配能把负荷集中效应与总需求效应分开，仍保持拓扑、信号机理和判定合同不变。不新增 `LS_*`，不改默认仿真、协议、Cargo 或 highM G1。

**证伪面**　若任一 Rust 或 Java 重复出现未清空、OD 不闭合、控制窗东西穿越不归零、均速下降不足、南北服务缺失或恢复窗无东西向恢复，v4 如实记录失败，不修改 v3。若高流量入口导致观察窗不足，另立 timing revision，不事后延长时长或放宽门禁。`supported` 只适用于该非对称需求网络和冻结时序，不表示数值等价或 highM 七项轨迹验收带。

<a id="adr-46"></a>

### ADR-46：`signalized_intersection` v3 提高双向需求强度（2026-12-30，T-1219）

> **状态**　冻结版本。沿用 [ADR-45](#adr-45) 的时序，为 [ADR-47](#adr-47) 提供均衡需求基线。

**背景**　v2 已在两个进口各 `volume=30` 的均衡需求下得到 `supported`。该结论只覆盖固定需求，不能说明更高负荷下车辆守恒、期末清空和信号控制方向仍成立。ADR-45 规定改变需求必须另立版本，v1/v2 资产保持只读。

**最小预研**　临时网络只把两个 `<carInput>` 的 `volume` 改为 45。Rust 420 s `traj_diag` 生成 99 辆车、期末在网为 0，最后一条轨迹约 245.9 s。协议两臂均为 99/99/0，控制窗东西穿越 8→0、均速 15.9394→4.4248 m/s，控制臂静止样本 746，南北穿越 8→8，恢复窗东西穿越 1。预研未修改 v1/v2 文件，也未使用 Java formal 结果反选参数。

**最终选择**　新增独立 v3 canonical 网络、profile、校验器和 evaluator。唯一输入变量是两个进口 `volume=45`，其余沿用 v2 的 420 s 时长、t=100/200 s `setPhaseState` 事件、双控制前窗口、`r1..r5` Java 独立重复、0.1 s post-step 采样、`require_empty` 及全部结构/控制方向门禁。矩阵执行器增加 `--version v3`，输出目录与 v2 分离。

**理由**　需求强度是对 v2 结论的最小外推边界，保持拓扑、信号机理和判定合同不变，能区分“控制方向在更高负荷下仍成立”与“只在低负荷样本成立”。不新增 `LS_*`，不改默认仿真、协议、Cargo 或 highM G1。

**验证**　Rust-only smoke 的静态、`traj_diag`、两臂行为和五项完整性全部通过。随后在 Java 8、隐藏桌面、端口 7000 下完成 12 个会话，五次 Java 重复全部通过，所有会话 `present_end=0`，离线 `--verify` 重算一致，v3 判定为 `supported`。

**证伪面**　Rust-only 或 formal 任一项若出现期末未清空、非法 OD、控制窗东西穿越不归零、控制均速未下降、南北服务缺失或恢复窗无东西向恢复，v3 如实保留失败证据。若高负荷导致观测窗不足，另立 timing revision，不事后延长时长或放宽阈值。`supported` 仍只适用于该高需求 canonical 网络与冻结时序，不表示数值等价或 highM 七项轨迹验收带。

<a id="adr-45"></a>

### ADR-45：`signalized_intersection` v2 只修复观察时序并增加独立重复（2026-12-30，T-1218）

> **状态**　冻结版本。依据 [ADR-44](#adr-44) 修订时序与重复数，后续 [ADR-46](#adr-46) 沿用该设计。

**背景**　v1 formal 矩阵的 `signalized_intersection` 因一个 Java 控制重复期末剩 1 辆车、一个 Java 基线红停窗没有停驶样本而判 `invalid`。v1 已冻结，不能通过改写旧报告、放宽完整性或事后调参修复。v1 的 Rust-only 与 Java 单次报告显示路网、需求、信号周期和控制命令本身可观测，问题集中在期末余量与单个 15 s 红灯窗的随机覆盖。

**最终选择**　新增独立 v2 profile、校验器和 evaluator，v1 全部文件只读。v2 保持 canonical 路网、需求输入、20 s 两相位、车辆守恒、控制方向和五项完整性口径不变，只做以下预注册修订：单次时长 300→420 s，控制事件 60/150→100/200 s，在控制前增加第二组红停绿行窗口，控制窗改为 125–140 s、南北服务窗 145–160 s、恢复窗 221–230 s，Java 独立重复 r1..r3→r1..r5。两个同方向窗口在 v2 evaluator 中合并判定，Rust 控制前窗口仍须逐窗与基线完全相同。

**理由**　控制事件后移让两个相位周期在干预前可见，第二组窗口降低单窗随机缺样概率，延长时长为 Java 需求随机波动留出清空余量，增加重复数提供独立跨引擎证据。没有使用 v1 formal 结果反选车辆、需求或成功阈值，也没有修改默认仿真、协议、`LS_*` 或 highM G1。

**验证**　Rust-only smoke 的静态、`traj_diag`、两臂行为和五项完整性全部通过。随后在 Java 8、隐藏桌面、端口 7000 下运行 12 个会话（Rust 2 + Java 10），五次 Java 重复全部通过，12 个会话均 `present_end=0`，离线 `--verify` 重算一致，v2 判定为 `supported`。

**边界**　`supported` 只适用于该 canonical 路网、固定需求和 v2 时序，表示结构与控制响应方向一致，不表示数值等价，也不外推 highM 七项轨迹验收带。若要改变需求、拓扑或判定方向，另立 v3。

<a id="adr-43"></a>

### ADR-43：0.5.0 第三阶段候选一——逐车 VSL 研究模式（已批准限定范围）

> **实施进度**　研究接口、Rust `ideal` 开发样本与经用户 2026-12-30 批准的确认矩阵已完成（见文末确认矩阵执行记录）。下文的授权范围仍有效。

**状态**　已批准的限定实施范围。用户已批准先实现研究专用接口并运行开发样本，限定 Rust `ideal`，不新增 `LS_*`、不改既有协议、不进入正式矩阵。跨引擎对拍、训练恢复、其他第三阶段机制和长期环境开关仍未授权。

**背景**　`research/roadmap-0.5-to-1.0.md` §0.5.0 将第三阶段定义为有条件的扩展权限研究，并要求每次只增加一种机制，实施前单独写设计决策并取得明确批准。0.5.0 第一阶段和第二阶段均未得到稳定收益，`DEV_LOG.md` 已记录第三阶段暂未启动。现有 VSL 将 `VehicleType.maxSpeed` 作为按车型共享的可变上限，`setSingleVehicleMaxSpeed` 也写入同一张共享表，无法单独回答逐车控制权限是否具有增量价值。

**研究问题**　在相同路网、需求、种子、观测和动作规则下，把 VSL 上限从按车型共享改为按车辆临时生效，是否产生可重复的增量收益，并且不破坏车辆守恒、出口安全边界和默认仿真确定性。

**设计边界**

- 本 ADR 只覆盖第三阶段顺序中的第 1 项「逐车 VSL」。分路段差异化限速、匝道流量控制和 VSL 与匝道协同控制仍需各自的 ADR。
- 首轮研究限定 Rust `ideal` 模式。`phy`、`phy_mac` 的目标寻址、丢包保持、应用时序和跨引擎可比性另行决策。
- 既有 68 条 socket 命令、默认路网、默认标定、训练接口和兼容模式均保持不变。
- 研究入口拟采用仅供预注册驱动使用的 typed seam，不能通过既有 socket 命令触发。是否需要长期可用的显式环境开关，留待批准后的独立决策。
- 本 ADR 不改变跟驰分支的 `maxSpeedCopy` 语义。逐车上限首轮只复用当前 VSL 的自由流限速路径，以便把变量限定在控制权限范围。若要把逐车上限扩展到跟驰分支，须另立 ADR。

**拟议语义**

1. 研究入口接收一组明确的 `(vehicle_id, limit_kmh)` 目标和当前控制时刻。目标车辆只在 VSL 控制区内获得临时上限，其他同车型车辆不受影响。
2. 逐车有效上限与车道限速、车辆基础车型上限共同参与自由流速度计算。建议采用三者的最小值，逐车上限清除后回到车辆基础车型上限与车道限速的既有组合。
3. 逐车状态独立存储，不写 `type_max_speed`，也不通过恢复共享车型表来清除另一辆车的状态。
4. 控制时序沿用当前 VSL 的整秒动作网格和 10 Hz 出区检查。车辆离开控制区、离网或目标失效时清除该车临时上限。
5. 研究驱动必须记录命令目标、实际应用、清除、目标车辆不在区内、车辆离网和未观测到目标等事件。未应用的命令不能计入控制覆盖率。
6. 目标集合必须由决策时可用的状态按预注册规则生成。使用已记录动作回放时，结果只解释为权限机制的开环对照，不宣称闭环策略收益。

**候选方案**

1. 保持现有共享车型上限，第三阶段不启动。优点是零实现风险，代价是无法回答共享权限是否掩盖逐车控制效果。
2. 在研究专用 typed seam 中实现逐车临时上限，默认路径不启用，首轮只跑 Rust `ideal`。这是本草案的拟议方案。
3. 修改 socket 协议或无线消息，增加车辆目标标识，并同步支持跨引擎。该方案协议表面和对拍成本较高，不纳入首轮。
4. 直接把现有 `setSingleVehicleMaxSpeed` 改成逐车语义。该方案会改变既有协议含义，违反当前源码事实和兼容边界，不采纳。

**待批准的研究矩阵**

- 先做开发样本，确认逐车状态的应用、清除、车辆守恒和默认模式不变，再决定是否进入确认矩阵。
- 确认矩阵建议复用 0.5.0 第二阶段登记的四个 highM 需求时间结构，使用新的配对种子。具体样本量、场景选择和停止条件须在用户批准后写入独立预注册文件。
- 每个场景至少保留恒 108 参考臂、现有共享 VSL 臂和逐车 VSL 臂。共享臂与逐车臂使用同一动作规则和输入种子。
- 主要比较是逐车 VSL 相对共享 VSL 的增量差值，同时继续检查相对恒 108 的总成本、出口损失和实际速度响应。逐车臂若只优于共享臂但仍劣于恒 108，不判为可用收益。
- Java 对拍不属于本 ADR 的授权范围。只有 Rust 研究结果显示语义稳定，且另有 ADR 规定 Java 端目标寻址语义时，才可提出跨引擎对拍。

**拟议验收条件**

- shared 默认模式的 G1 轨迹逐字节一致，既有协议冒烟、语料和门禁不因草案实施而改变。
- 逐车模式只改变目标车辆的临时上限，不改变同车型其他车辆，也不写入共享车型上限表。
- 目标应用、出区清除、车辆离网清理和未命中事件均有可复核记录，车辆守恒成立。
- 按既有路线图口径计算总成本。若要宣称收益，独立场景上的相对恒 108 平均改善率双侧 95% 置信区间下界须严格大于 1%，每个场景出口损失不得超过 2%，且动作必须产生可测交通响应。
- 决策只使用当时可用的状态信息。使用未来轨迹、事后筛选目标车辆或事后改动阈值的结果不得进入收益判定。
- 任一默认路径、协议语义、标定参数或 `LS_*` 集合变化，都自动退出本 ADR，转入新的决策记录。

**代价与边界**　逐车状态会增加仿真状态和诊断输出，研究驱动需要处理车辆生命周期与目标集合复算。首轮 Rust `ideal` 结果不能证明 Java 或无线模式下的逐车控制等价，也不能证明策略最优。保留当前自由流分支语义会使跟驰车辆的实际响应受既有 `maxSpeedCopy` 限制，报告必须单列该边界。

**证伪面**　① 若逐车清除仍会恢复其他车辆的共享上限，说明状态隔离设计错误；② 若目标车辆不在控制区时仍产生有效限速，说明控制区判定或时序错误；③ 若 shared 模式 G1 改变，说明默认路径被意外接入；④ 若逐车臂的收益只出现在事后挑选的场景或目标集合，结论无效；⑤ 若必须修改现有 socket 命令、无线帧格式或跟驰分支才能得到预期效果，当前方案停止并新立 ADR。

**批准门**　用户已批准本 ADR 的第一步执行范围（研究专用 typed seam、Rust `ideal` 和开发样本），并于 2026-12-30 批准按本 ADR 拟议范围执行确认矩阵（Rust `ideal`、4 场景、5 对新配对种子、三臂；对应 T-1235）。尚未批准：Java 对拍、新的 `LS_*`、协议扩展、跟驰分支扩展以及其他第三阶段机制。

**执行记录（限定范围）**　已实现研究专用 typed seam `Simulator::try_set_research_vehicle_vsl_limit` 与只读读面 `research_vehicle_vsl_limit`，新增逐车请求表和生效表。开发样本为 `examples/vsl_vehicle.rs`，使用 `runs/highM_decoded.xml`、Rust `ideal`、120 s 单回合。结果为 65 辆车辆登记请求、12 辆同时生效峰值、65 次请求、7726 个生效采样、65 次应用、59 次清除、共享车型上限保持不变。该结果只验证接口和状态生命周期，不构成正式收益结论。

**三臂开发样本更正**　早期示例将未下发 RSU 目标的臂标为恒 108，并将全程出口数与预热后的成本并列。批次 322 显式下发 108 km/h，统一统计窗口。原始口径见开发日志批次 320，复核结果见批次 322。

**粘性共享诊断（用户追加批准，仅开发样本）**　通过 `Simulator::enable_research_sticky_shared_vsl` 在 Rust `ideal` 单回合中跳过出区恢复车型上限。出区仍清除本车标记，初次限速和后续更新仍需该车型有车在整秒进区。即使控制区清空，最近写入的上限也持续作用于全网同车型，直到下一次写入或重置。无额外限速值、环境开关或 socket 命令。

用粘性共享与普通共享的差值检验取消恢复的影响，再看逐车与粘性共享的成本差是否消失。[开发记录](../DEV_LOG.md)批次 322 显示差距反向且区外车秒显著不同。该对照不支持将原差距全部归因于出区恢复，不能据此估计单一机制的贡献比例。

**控制区内限定共享诊断（用户追加批准，仅开发样本）**　通过 `Simulator::enable_research_zone_bounded_shared_vsl` 开启：共享车型表的写入、出区恢复与整秒首次应用时机不变，仅速度链读取时让控制区内车辆读共享表、区外车辆回退 `type_base_max_speed`。只接受 Rust `ideal` 与有 VSL 控制区的路网，`reset` 清除，无新增限速值、环境开关或协议。该臂与普通共享只差空间作用范围一个因素；与粘性臂分别隔离范围与持续性。[开发记录](../DEV_LOG.md)批次 323 显示：相对普通共享总成本 −588.6 车秒（区外 −555.7），逐车相对控制区限定共享 +757.7 车秒（区内 +710.2、有效覆盖 48.38%→96.09%）；普通共享到逐车的 +169.1 是方向相反的两项对照之和，不是因果占比。单回合开发样本且预热后各臂在网量不同，不构成收益或一般化结论。

**确认矩阵执行记录（用户 2026-12-30 批准，T-1235）**　按[预注册](../benchmarks/vsl/per_vehicle_vsl/PREREGISTRATION.md)在 4 个 highM 需求时间结构、5 对全新配对种子（需求 64101..64105、交互 74101..74105）上完成 Rust `ideal` 三臂（`fixed108`/`shared_vsl`/`vehicle_vsl`）60 格确认矩阵，开环动作规则为各场景 120 s 60 km/h 脉冲（与共享臂同一 plan JSON）；逐车臂用既有 study seam 在控制区整秒生效、不写共享表。**判定 `no_engineering_benefit`**：逐车臂相对恒 108 四场全部 `no_gain`（成本均值 −1.42% 至 −0.15%，最大出口损失 0.72%），共享臂也全部 `no_gain`；主比较逐车 vs 共享四场全部 `inconclusive`（配对成本差 95% 区间均跨 0）。逐车臂脉冲段实际有效限速覆盖率 0.965–0.973，明显高于共享臂 0.458–0.500，但未转化为成本收益。60/60 确认格与 36/36 开发格通过守恒/到达/先验一致性校验，`--check` 离线重算通过；未改 `src/`、标定、`LS_*` 或协议，未运行 Java/训练。完整结果见[报告](../benchmarks/vsl/per_vehicle_vsl/REPORT.md)。

<a id="adr-42"></a>

### ADR-42：无线 M4 范围收口与 M5 验收范围（T-1176，批次 313，2026-12-29）

> **状态**　M4 范围已确定，M5a–M5c 已完成，见[无线验证报告](../benchmarks/wireless/REPORT.md)。

**背景**：ADR-30/31 已交付 M1–M3（`ideal` 默认、`phy`、`phy_mac`），M4（OLSR、静态路由、完整 V2X 消息与编码）和 M5（联合对拍、性能优化、训练与评价验证）尚未立项。wireless-gap 调研按原版全协议栈估算 M4 的 OLSR/路由 6–12 人日、消息/编码 4–10 人日。本票先回答「OLSR/路由是否真的需要」。

**源码事实（`<RS>\decompiled` CFR 树）**
- **单播/路由无消费者**：`ApplicationLayer.sendUnicastMessage`（`ApplicationLayer.java:52`）与 `MAPMessage.sendMAPMessage`（`MAPMessage.java:85`）在整个 `com/nj/simapp` 树中零调用方；`NetworkLayer.sendPacket`（`NetworkLayer.java:59`，唯一走路由查表）只被 `sendUnicastMessage` 调用；`StaticRoutingProtocol` 仅被 import/`instanceof`，无 `new` 实例化；运行期 BSM（`BSMMessage.java:99-104` → `ApplicationLayer.broadcastSafetyMessage`）与 RSU VSL（`RSUAppLayer.java:122-131`）均为 `NetworkLayer.broadcastPacket`（`finalDest == null`），不查路由、不转发。
- **ASN.1 编码不执行**：`BSMMessage` 构造 `BasicSafetyMessage` 对象但只提供 `getAsn1Bsm` 访问器，树内无 `encode` 调用；实际只按固定模拟大小 `40 + 54 + 120 = 214` 字节计入帧长（`MacLayer.estimateSize` ⇒ 1872 bit；本实现 `BSM_FRAME_BITS` 同值）。VSL 文本走 `AppDataPayload(sender, msg, time)` ⇒ `msg.getBytes().length + 54`，忽略 `broadcastSafetyMessage` 的 `packetSize=200` 实参；本实现 `vsl_frame_bits` 同口径。M4 不改帧长与消息字段。
- **OLSR 控制帧是运行期唯一实际无线动作**：`NodeV2XRegistry.syncFromDirector`（`:34,46`）给每个 OBU/RSU 装配 `new OLSRRoutingProtocol(node)`；`NodeV2X.activate`（`:152`）启动协议（`isRunning` 守卫下只启动一次）。`OLSRRoutingProtocol` 周期广播 HELLO（2.0 s，`:42,81`）与 TC（1.0 s，`:43,124`；仅当存在至少一个双向邻居时发送，`:131-137`；邻居变化即时补发 TC，`:315-319`），`OlsrPayload` 无 simulatedSize ⇒ 载荷 0 字节 ⇒ `MacLayer.estimateSize` 得 **160 bit** 广播 DATA 帧；与 BSM/VSL 共用 MAC 队列和共享信道。邻居表/MPR/路由表/ETX 仅被 GUI `SimulationPanel.drawConnections` 读取（`SimulationPanel.java:75-80`），socket 与训练观测均不读取；`NetworkLayer.getNeighbors` 无调用方。
- **测试与线缆面**：Rust 现有 `phy_mac`（M3）的 BSM 帧 1872 bit、VSL 帧 `vsl_frame_bits`、网络层 `(src, seq)` 去重与 RSU/OBU 应用语义与上述原版广播路径一致，本决策不需要改代码。

**OLSR 控制帧上界实测**（临时原型：每个 OBU/RSU 在激活时刻起无条件每 2 s HELLO、每 1 s TC 各入队一条 160 bit 广播帧；真实 TC 受双向邻居门控，故这是上界；原型已还原、未入库；方法见 `benchmarks/wireless/REPORT.md` 的 T-1176 节）
- highM 30 s（默认无线种子）：attempts 2336 不变；enqueued 2336→2761（+18.2% 帧量）；RSU BSM 接收 302→296（**−1.99% 相对**，接受率 0.129281→0.126712）。
- highM 300 s：attempts 53409 不变；enqueued 53527→62197（+16.2%）；接收 7267→7305（**+0.52% 相对**，接受率 0.136063→0.136775）。
- 两时长符号相反、幅度 ≤2%，且原型还包含固定的 RNG 流位移（退避/衰落抽样序列随新增帧改变）⇒ 无系统性损失证据；`lastEventTimeSeconds` 也因只增少量同网格事件而无量级变化（MAC tick 已每节点 0.01 s 推进事件时钟）。
- 同机 300 s Rust 三模式：`ideal` 0.524 / 0 μs；`phy` 0.1603 / 312 μs；`phy_mac` 0.1361 / 4249 μs（T-998 Java base 300 s 3 次合并 0.1301 / 4.19 ms，仅作量级参照，正式跨引擎对照属 M5a）。

**可选方案**
1. 完整复刻 M4：实现 OLSR 路由表/MPR/Dijkstra、静态路由、单播转发、MAP、ASN.1 编码——主要路径零调用方、无任何 socket/训练可观测消费，成本 10–22 人日仅换来死代码与额外事件开销。
2. 最小 M4：只为 OLSR 控制帧建模（160 bit HELLO/TC + 双向邻居门控）——上界实测信道效果 ≤2% 且符号不定；需新增邻居表/平滑 RSSI/门控状态与定时事件，收益与行为差异不成比例。
3. **收口 M4：不实现 OLSR/路由/编码；M5 按三项范围立项，先做跨引擎对拍与性能基线**（本 ADR 选择）。

**最终选择**：方案 3。
- **M4 关闭**：不实现 OLSR 路由表/MPR/邻居状态机、静态路由、单播/转发、MAP、ASN.1 编解码、OLSR 控制帧；现有 `phy_mac` 的 BSM/VSL 帧长与字段口径经本票核对无需改动。不新增 `LS_*`，默认 `ideal`、G1 与 `phy_mac` 输出不变。残余近似登记到已知差异 #7 与 wireless-gap 调研。
- **M5 范围**（拆票 `T-1177`–`T-1179`，均不改变默认模式）：
  - **M5a 跨引擎对拍（T-1177）**：highM 300 s、10 m 箱、默认种子；Java 独立重复运行（RNG 不可播种，沿用 T-998 的独立重复口径），Rust 确定性跑 `ideal`/`phy`/`phy_mac`；报告分箱接受率、到达时延、合并值与缓存/过期检查；描述性对照，不设「数值接近即通过」的任意阈值，不改参数来贴曲线。
  - **M5b 观测/策略/奖励影响（T-1178）**：把各模式收到的 BSM 交给同一观测编码器与固定/反馈策略（复用训练程序 `LiikesimEnv`/`policy_runner.py` 口径），比较字段缺失率、观测差异与动作分歧；闭环奖励另做同种子配对实验；不得把开环观测差异直接归因为奖励变化。
  - **M5c 性能基线与优化边界（T-1179）**：测 `ideal`/`phy`/`phy_mac` 在 highM 30/300/600/3600 s 的墙钟、峰值内存与事件/帧量（记录 commit 与二进制摘要）；现有基线：30 s 0.165 s、300 s 6.97 s（`phy_mac`，本机单次）。先评估是否需在 M5b 全回合前优化；任何优化须保持模式语义/种子可复现，破坏既有 fixture 读数的行为改动另立 ADR。

**代价与边界**：M4 残余为「OLSR 控制帧不建模」——理论上共享信道竞争/NAV/干扰与 `lastEventTimeSeconds` 微序可能不同，上界实测 ≤2% 相对且无系统方向；训练/评估若要逐包对齐 Java 仍需先证伪此项。M5a 仍是描述性对照，`supported` 不宣称逐包等价；M5b 依赖外部训练程序环境与时延较长的 `phy_mac` 全回合（M5c 先给成本）；M5c 不承诺具体加速倍数。默认路径、`LS_*` 数与 `Cargo.*` 不变。

**证伪面**：① 若发现原版运行期路径实际调用 `sendUnicastMessage`/`MAPMessage`/路由表或 socket/训练读取 OLSR 邻居状态 ⇒ M4 重开；② 若后续高密度/多场景实测发现 OLSR 控制帧或路由变化显著改变收包/观测（超出本票上界幅度与随机涨落）⇒ 重评最小 OLSR 控制帧建模；③ 若 M5a 出现与 MAC/时序解释不符的分箱形状差异 ⇒ 先诊断模型而非调参，必要时另立 ADR；④ 若 M5b 因全回合耗时无法执行 ⇒ 按 M5c 结果限定场景或先优化，不静默改默认模式；⑤ 若本决策改动默认轨迹/G1 或新增 `LS_*` ⇒ 判错。

**执行补充（T-1177–T-1179，2026-12-29 / 批次 314）**：三项已执行，工具与预注册见 [`benchmarks/wireless/M5_PREREGISTRATION.md`](../benchmarks/wireless/M5_PREREGISTRATION.md) 与 `m5_compare.py`/`m5_policy.py`/`m5_perf.py`，完整表见 [`benchmarks/wireless/REPORT.md`](../benchmarks/wireless/REPORT.md) 的 M5a/M5b/M5c 节。
- M5a：highM 300 s，Java 3 次合并 0.129880 / 4111.7 µs；Rust `phy_mac` 0.136063 / 4249.3 µs，0–120 m 逐箱差 −2.34…+2.23 pp；`phy` 0.160310、`ideal` 0.523826 ⇒ `phy_mac` 逐箱与合并量级最接近 Java（描述性，不宣称逐包等价）。
- M5b：highM 3600 s、种子 7/7，6 单元全 `complete`；fixed 策略三模式动作/奖励相同（missing_fraction 0 / 0.005848 / 0.019006，均集中在 `downstreamMeanSpeedMs`）；feedback 三模式动作序列也相同（0 分歧），但 `reward_sum` ideal −1228.058、phy −1081.251、phy_mac −1029.755（同动作下差异来自 VSL 下行送达/生效时机，不归因于上行观测或策略动作）。
- M5c：`phy_mac` 3600 s 墙钟 1256.952 s（600 s 25.931 s）、峰值 62.98 MB；`ideal`/`phy` ~12 s。超过 600 s 边界 ⇒ 全回合 `phy_mac` 为高成本研究模式，另立 T-1180 优化票；默认与语义未改。**T-1180 优化后（2026-12-29）**：`phy_mac` 3600 s 墙钟 343.210 s（600 s 6.856 s；12 格指标与优化前完全一致，300 s CPU 8.95→3.07 s），已低于 600 s 边界但仍是 `ideal` 的约 33×，继续定位为高成本研究模式；T-1180 关闭。

<a id="adr-41"></a>

### ADR-41 研究包接入 highM/训练实验链与外部运行依赖（T-1172）

> **状态**　现行研究包范围。部分替代 [ADR-40](#adr-40)，研究包已接入 highM 实验链。

ADR-40 决定研究包只复用 ramp_merging 快速验证、highM 旧链留在开发工作区。用户要求消除该覆盖缺口：研究包与 GUI 实验面板同时接入 highM 旧实验链（固定限速 `sweep.py`/`analyze.py`/`preflight.py`、固定与反馈策略 `policy_runner.py`、跨引擎 `cross_engine.py`/`compare_engines.py` 及实验 CLI），不再依赖源码工作区。

决定：研究包额外携带上述脚本与契约模块、`plan_defaults.json`、场景文件、canonical `networks/highM.xml` 与同源构建的 `target/release/examples/vsl_observe.exe`；路径默认按包根、同级目录与仓库 canonical 路网解析，外部依赖可用 `LIIKESIM_TRAINER`/`LIIKESIM_TRAINER_PYTHON`/`LIIKESIM_SIMULATOR_DIR`/`LIIKESIM_JAR`/`LIIKESIM_JAVA` 覆盖。Python 3.12、训练程序目录及其 Python 环境、Java jar/JRE 与 numpy 不随包分发，只在包内使用说明注明运行环境依赖与默认同级布局（用户指示：包内注明即可，不单独配置）。GUI 研究面板在研究包（无 `.git`）默认显示 ramp_merging，开发工作区保持 highM 默认。历史动态响应 v2 离线复算与需携带原样本的正式矩阵仍在开发工作区执行。

代价：研究包增加约 1.3 MB 观察器；外部依赖缺失时 highM/训练实验在 preflight 阶段失败并列出具体路径。验收：脱开源码目录解压后，按包内说明放置或指定外部依赖，preflight、单格 highM sweep→replay→analyze 与 GUI 脚本定位通过，ramp_merging 快速实验与归档复核保持通过。

<a id="adr-40"></a>

### ADR-40 实验资产与研究发行边界（T-1163）

> **状态**　部分替代。研究包的 highM 覆盖范围见 [ADR-41](#adr-41)。资产指纹、隔离与正式矩阵授权原则仍有效。

基线 0df4316。highM 峰前 v4 的 45 格原日志可通过 --check。动态响应 v2 同一命令因 target 中 Rust 程序从 b2bb4f70 变为 04b7d0e6 被拒，其他输入一致，按记录复算的四份分析产物与入库版相同。ramp v4 正式报告也记录旧程序。发布 GUI 仅六项文件，实验启动还依赖编译机上的 sweep、analyze 和外部训练环境。

决定保留所有冻结入口及指纹。新研究入口每次创建独立目录，运行前复制 Rust 程序，以空间换取构建隔离。严格校验核实归档文件，离线复算只声明样本与分析一致，不补造丢失的程序。摘要用于检测意外变化，不提供来源认证。Java 和训练程序留在外部。

研究包复用已注册的 ramp 版本做 Rust 快速验证，highM 旧链保留在开发工作区。验收要求脱离源码目录运行、重读结果、拒绝覆盖和损坏资产。正式矩阵仍须单独授权。
