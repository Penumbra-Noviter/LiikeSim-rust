# DEV_LOG —— liikesim-rs 开发记录

> 批次 365 及以前已滚入 [devlog/2027-01-batches365-347.md](devlog/2027-01-batches365-347.md)；索引见 [devlog/INDEX.md](devlog/INDEX.md)。

## 批次 374（2027-01-03）—— 技术债折回：发行包补齐与 GUI 帮助菜单（T-1323/T-1324）

来源：用户「折回消费技术债」。候选区复核后只做两条：TD-356/357 前置仍不成立（无数值精度主张、无候选策略），维持候选；TD-360（图形版无文档入口）与 TD-361（370–372 成果未进包）折回消费。

- **TD-361 的真实缺口**：1.1.0 发布已携带信号导入与诊断修复，但研究包只有 `tools/sumo_net_import.py`，缺它 import 的 `tools/net_import_model.py`，包内 SUMO 转换器实际不可用；`tools/osm_import.py` 与 GUI 手册（`wiki/gui-guide.md`、12 张图、架构 SVG）不在任何包内。
- **T-1323 打包补齐**（`bbdf7cb`）：`research_files` 增 OSM 两个模块与手册 14 个文件；`package_gui_dist.ps1` 的 `$files`/`$required` 增手册、架构图与全部 jpeg。新增三条包内行为测试（tools 同级 import 必须同包、手册本地图片逐条落在包内、required 覆盖 OSM/手册）。红先绿：修复前 3 条失败，修复后 14 条全过。实测 `python scripts/package_research.py --out D:/tmp/ls_pkg_374`：GUI zip 7→21 条目、研究包 124→140 条目，打包脚本自校验条目与 SHA256 通过；解压研究包后两个导入器 `--help` 可用，真实 OSM 样本转出 23 路段/36 连接器（39,454 B）。
- **T-1324 GUI 帮助菜单**（`ca208dd`）：新增 `gui/src/help.rs`，候选顺序为程序目录 `wiki/gui-guide.md`/`使用说明.md`，回落仓库 `wiki/gui-guide.md`/`scripts/gui_dist_usage.md`；缺失时状态栏列出查过的路径；Windows 用 `cmd /C start` 并 `CREATE_NO_WINDOW`。单测 4 条（候选顺序、源码树解析、缺失列路径、pick 语义）。GUI debug 521 条目测与 release 套件全过。
- **验证**：`tools/gui_smoke_check.py --archive` 对 GUI 发行包真窗口 PASS（447 帧、`avg_fps=55.7`、18 辆车、peak 112.08 MB、growth 35.23 MB）；`doc_sync --check`、`doc_standards_check --check`、`pool_cleanup_check --check` 全过。
- **边界**：帮助菜单已用 Computer Use 真机验证：先点「帮助」再点两项（按下-移 1 像素-松开），默认程序夸克分别打开 `wiki/gui-guide.md` 与 `scripts/gui_dist_usage.md`。验证用的是仓库构建 exe，走仓库回落；包内路径由单测与包内容核对覆盖。Windows 无 `.md` 关联时由系统弹选择打开方式。已发布的 1.1.0 资产不回填，补齐项随下一次发行生效。
- **行尾修正**：`scripts/gui_dist_usage.md` 的 git 对象原为 CRCRLF（异常），本次编辑归一为 LF，提交含一次性整文件 diff（内容改动仅包内文件表与帮助节）。

## 批次 372（2027-01-01）—— 全面完善：手册入库、F1 死锁、OSM 信号与工具健壮性（T-1313–T-1318）

来源：用户「我想继续完善这个应用，从各个方面能完善的都完善」，点名 `project-kickoff`。先做候选扫描（代码内 TODO/抑制/协议兜底串、文档与 GUI 一致性、技术债候选），落盘 9 条候选后拒绝 2 条（GUI 内「帮助」入口、发布 1.1.0），其余 7 条合成 6 张票。

- **T-1313 手册入库**（`f8ad600`）：工作树里另一条线写了 644 行 13 章的 `wiki/gui-guide.md` + 12 张真窗口截图 + `wiki/liikesim-architecture.svg`，接线（README/DS/doc_sync）也已就位；本批接管核验后提交。复核抽查文档里 151 个「」引用的控件名，148 个在 `gui/src/` 同名存在，3 个是运行时格式化；12 张图一一对应无孤儿。随后修掉复核查出的表述错位（`94e2954`）：打包示例写 `--out dist/1.0.5` 而脚本 `exist_ok=False`，照抄必崩；`networks/` 份数 README 说七份、索引表 14 行、索引正文又说「七份+两份」；手册第 10 章把浏览器 dashboard 的控件名（「观察指标」）当成 GUI 控件。手册 644 行/82 KB 触发「分卷候选」提示（硬顶 2000 行/100 KB），保留单文件——线性手册更利于按序读，再增章时再分。
- **T-1314 F1 死锁**（`f041fcf`）：注释含 `--` 或以 `-` 结尾的路网读侧接受、写侧永远拒绝，而注释在编辑器里没有修改入口 ⇒ 能打开、怎么改都存不了。开工实测红态：31 例对抗样例 2 例 R3 失败。修法是给写侧守卫补配对的读侧拒绝（`unrepresentable_comment_location`），而不是删写侧守卫、也不静默改写用户文件；`#[ignore]` 的 R3 用例转常规回归，四条性质全绿。复核后（`175a8f6`）把判据收敛成 `comment_structure_error` 一份给读侧写侧共用——F1 的成因正是两侧判据不同步。
- **T-1315 OSM 信号**（`95a0262` + 两轮复核修复 `175a8f6`、`e4a8293`）：OSM 把 `traffic_signals` 画在**进口道**上，转换器取「该路段下游端点」作被控路口，按进向夹角分两轴配两相位，灯位号 1..N（`phaseState` 字符位 = `linkIndex-1`）。**第一次实现是错的，独立复核在自己的 golden 样本上推翻了它**：只要 piece 含信号就算给段尾，于是一段 605 m 的 way 沿途 4 个信号（距段尾 213–605 m）全塌到一个 157.6 m 内没有信号的路口，样本里四个真信号路口反倒因度数不足被丢掉。旧样本也一并弃用，换东单路口一带 primary × trunk 的真实样本（19 路段/53 连接器/4 受控路口/8 相位/36 灯位；四个受控路口各自最近的真实信号在 11.6–17.1 m）。三条判据缺一不可：距下游端点 ≤60 m；**离下游端点比离上游端点近**（块长 ≤120 m 时只判上限会让同一个信号同时算给前后两个路口）；相位组内**两两**共线（只比组首会让同一 36° 锥里的外侧两枚同相）。带新判据的红先绿：对最初实现 6 条测试失败（31 通过），对上一版修复仍 2 条失败（35 通过），修后 37 条全过；规则收紧前后两份产物逐字节相同（`e52bc00a…` / `66ecf5be…`）。实测 300 s：有信号全样本 7.77 m/s、45.0% 采样点停车；`--no-signals` 20.73 m/s、0.0%（117,955 vs 53,890 行）。地块名先写成「西单」是事实错误（样本自带 tag 是东单北大街/东单路口），第二轮复核指出后已改。
- **T-1316 观测点**（同上提交）：`--dcp` 给每条带需求的入口一个采集点、`--rsu` 在第一条入口中点放一台 RSU；默认关闭，故既有样本产物不变（`b4e6ccc6…` / `2c625f71…` 与批次 371 记录一致，已进 `7680e87` 的 sha256 锁）。
- **T-1317 过期表述**（`24fa537`）：crate 文档仍写「尚未实现：原版 JavaFX GUI」，而 `gui/` 已 4 万行；`signal.rs` 的 `lampChange` 注释是乱句且称 GUI 不消费；`MacFrame::frame_type` 上一条 `#[cfg_attr(not(test), allow(dead_code))]` 早已过期（该字段在 `mac.rs:230` 生产读取）。
- **T-1318 traj_diag**（同上）：路网读不出、输出目录不存在、磁盘写失败原本 `.expect`/`.unwrap` panic，非法 `end_time` 静默回落 3700。改成与 `parse_diag`/`sim_diag`/`common` 同口径（可读中文错误 + 退出码 1，用法错 2），正常输出与改前 `cmp` 逐字节相同（117,108 B）。
- **验收**：`gate --fast` 5/5（Rust 1194 / Python 525 / ignored 1）、`gate --full` 15/15（G1 `447232A8E869E9EF03A76674C119223303E93D9254E70B9DE29FD424AB920EAB` / 89,437,420 B 不变，churn 43 行）。复核第一轮 1 🔴 / 3 🟡 / 2 💭 全部落地；第二轮增量复核见批次清单。
- **边界**：OSM 前端仍不转行人/自行车、不做车道级 `lanes:forward`/`turn:lanes`；配时是等分两相位的默认值，不是真实绿信比；SUMO 前端仍不转 `tlLogic`。60 m 判据的器量边界：双向路段短于 120 m 且信号在中间时，正反两个方向都可能被判为「进口道信号」。
- **不借道**：`tertiary` 曾被顺手加进默认白名单（为了取到路口横向道路），复核对出这属未声明的默认行为变更，已撤回；样本改用 trunk × primary（trunk 本来就在白名单里）。
- **流程复盘（用户 2027-01-01 指出）**：skill 的派发表（Grilling / plan-tickets / Implement / Neat）没有执行，六票全部由主会话实现，只派了一个 `code-review`；候选 C5/C6 由主会话自行拒绝、未请裁决（违反 `AGENTS.md` §2.3 与 skill 硬规则 5）。根因三条：随时在上下文的 `AGENTS.md` §2.3 没提派发表、把 skill 的「串行降级」误读成「主会话实现」、正确路径与错误路径都没有摩擦。整改：`scripts/kickoff_gate.py` 第二道（活跃批次清单必须有「分派」执行者与候选拒绝的「裁决」）＋自检 10 例＋CI 接线（`624b28e`）；`AGENTS.md` §2.3 补派发表一句（`0d058ff`）；C5/C6 按用户裁决计入技术债 TD-360/TD-361。**留档**：`624b28e` 的提交信息里反引号被 shell 吞掉、票号误写 T-1319，实际对应 T-1320；因另一会话已在其上提交两个 commit，不改写历史。
- **并行事故**：本批有两个会话同时在同一工作树提交——`64402d3`（手册补目录与附录）、`e4a8293`（T-1315 第二轮：补「离下游更近」判据、相位组改两两共线）、`56ba438`（本批收尾）出自另一会话。fork 未隔离工作区，发现后停止在共享文件上提交，未回退任何一方改动。

## 批次 371（2027-01-01）—— OSM 路网导入正式化（T-1310/T-1311）

来源：用户先问「SUMO 生态更完善，它用什么语言和架构，值得学还是复刻」，结论是读它的设计、不复刻它、把它当上游格式源；随后批准把「OSM → 本格式」走成一个实验，再批准按实验结论继续投入开发。

- **实验（`.scratch/osm_chain/`，未入库）**：Overpass 直拉北京京藏高速（G6/G110）一个真实互通立交，8,341 B / 66 node / 9 way。一次性原型转换后 `diag` 装载 12 路段 20 连接器，`traj_diag` 300 s 跑出 47,508 车步，GUI 真窗口 866 帧 / `avg_fps=43.3` / 15 辆车，NetworkDoc round-trip 幂等通过。实验暴露三个缺口：匝道接在主线 way 的中间节点（必须在共享节点打断）、匝道无 `lanes` 且全网无 `maxspeed`（必须补默认值）、无 `<carRoutes>` 时车流走错岔。
- **走错岔的实测**：无 OD 路由时 `route_for` 对不在 `edge_order` 主链上的路段取「连接器最小边号」（`src/sim/routing.rs:37`）。该互通 `road 12` 有两条出边（1 车道匝道 4、3 车道主线 7），`min(4,7)=4`，30 辆车**全部**进了单车道匝道，3 车道主线一辆没进；补 OD 后路径变为 `12 → 7 → 8 → 5`，覆盖从 7/12 升到 9/12。有 `carRoute` 时走的是 `route_between` 的 BFS 最短路（`routing.rs:93`），所以前端只需声明起点路与终点路，不必生成逐跳路径。
- **SUMO 那一段未验证**：`netconvert` 在本机拿不到。winget 下载源 `sumo.dlr.de` 报 `0x80072efd`，SourceForge 的 win64 msi 返回 404，GitHub releases 无 Windows 二进制，PyPI `eclipse-sumo` 只有 manylinux wheel，本机无 WSL/docker，该域直连与 7897 代理均不通。因此验证的是「OSM → 本格式」，不是「OSM → SUMO → 本格式」；`net.xml → 本格式` 仍只有 `tools/golden/sumo/mini_network.net.xml` 这一份合成 fixture 的证据。
- **T-1310 渲染层**（`9335f50`）：新增 `tools/net_import_model.py`，把本格式的全部字面量收进 `NetModel.to_xml`，`sumo_net_import` 改为构造 `NetModel`。抽取前后对 fixture 的输出**逐字节一致**（sha256 `52ce8bb3…`，3,398 B）。`Node.x`/`Node.y` 与 `Connector.speed` 刻意用字符串透传，就是为了保住这一点。
- **T-1311 OSM 前端**（同一提交）：新增 `tools/osm_import.py`。在共享节点处打断 way；`DEFAULT_LANES`/`DEFAULT_KMH` 按类型补默认值，双向路的 `lanes` 视为双向合计、每向取一半；`IMPLIED_ONEWAY` 让 motorway 与 motorway_link 未标注时按单行处理。双向用两条独立 `<route>` 表达（`direction` 属性本实现不消费），路口处排除同一条 way 正反向的掉头连接。
- **入口判定的真 bug（测试抓到）**：最初用「谁的 `down_node` 落在这个节点」判入口。双向路段的正反向虽被掉头规则排除，却仍互为「入边」，两端都不算入口、OD 路由为空。改为按**实际生成的连接器表**判定（`has_incoming = {c.to_road}`），修复后城市样本入口从 2 变成 7。
- **真实样本入库**：`tools/golden/osm/highway_interchange.osm`（8,341 B）与 `urban_bidirectional.osm`（17,258 B），均取自 OpenStreetMap（ODbL）。规模：高速 12 路段/20 连接器/4 需求/4 路由；城市 16 条 way 展开成 23 路段/36 连接器（跳过双向只剩 11 路段且碎成 2 块）。车流实测城市网能走 10 段长链 `13→12→4→3→11→15→5→6→22→14`，掉头 0 辆。
- **测试**：`tests/test_osm_import.py` 13 条。合成样本锁双向展开、geom 点序反转、匝道中途接入、无掉头、默认车道与限速、白名单外类型丢弃、OD 可达；真实样本锁 12/20/14/4/4 与 23 路段、几何可读性、无掉头；边界锁缺节点与全身白名单外类型都必须显式报错。
- **独立复核修复**（T-1312，`a19fb24`）：code-review 复核 `e581d13..HEAD`（LARGE_CHANGESET，0 🔴 / 3 🟡 / 1 💭）后修掉四条静默失败。①纯环状有向图没有入口时 `entries` 为空，原本静默产出 0 需求路网（`car_inputs=0`、exit 0、`traj_diag` 只有表头），改为显式 `ValueError`、退出 1。②`maxspeed="50 mph"` 把单位丢掉按 km/h 解码（偏低 38%），改为按 `_SPEED_UNIT_FACTORS` 换算，未知单位回退类型默认值而不猜。③`oneway=1`/`true` 落到双向分支，幻影反向路段还在入口判定里拿到一条 `carInput`，改为认 `yes|1|true` 与 `-1|reverse` 两组同义写法。④模块 docstring 指向仓库里不存在的 `docs/`（本项目该名指仓外逆向源树），改为 `DEV_LOG.md`。新增 5 条测试，两份 golden 样本输出逐字节不变（sha256 `b4e6ccc6…` / `2c625f71…`）。复核方另外独立复算了「抽取前后逐字节一致」与三条硬规则的红先绿对照，均确认成立；`carRoutes` 的路由**效果**靠手工红先绿验证，入库测试只锁结构，这条仍无自动回归。
- **两票一个提交**：T-1310 的渲染层抽取会让 `tools_count` 单独漂移，中间态过不了 doc_sync 门禁，所以合成一个可独立验证的提交。
- **边界**：不转信号配时（SUMO `tlLogic` 相位串与本格式两字状态未对齐）、不转行人与自行车、不做车道级 `lanes:forward`/`turn:lanes`；转换产物无 RSU 与采集点，不进训练驱动；非 highM 仍无轨迹验收带。

## 批次 370（2027-01-01）—— 更多路网进得了仿真与实验（T-1302–T-1309）

来源：用户问「想和原版一样支持更多路网还能做哪些努力」，批准按下述顺序执行到完成。八票分三层：路网资产、实验接线、外部导入。

- **T-1302 原版示例网入库**（d33daf0）：原版 jar 的 `BOOT-INF/classes/xml/` 有五份示例网，四份是旧版几何格式（明文 + `geom="x1,y1,x2,y2"`），本实现按 `;` 分点只剩一个点，一律判「折线点数不足 2」丢弃。新增 `tools/import_orig_examples.py` 把 4 数字扁平 geom 还原成两个 z=0 的 3D 点并包装入库，只处理 4 数字形态、其它数字个数直接报错。入库五张（`orig_two_lane_cross` / `orig_three_lane_cross` / `orig_three_lane_t` / `orig_trunk_demo_a` / `orig_trunk_demo_b`），补上路口与干线两类拓扑，两个干线示例各带一段 `trunkLine`。核对：diag 装载 8/8/6/16/12 路段；`model_validation.py` 新增五场景双跑哈希一致（38 辆 / 189 辆，max_speed 33.33）；GUI 真窗口打开 `orig_two_lane_cross` PASS（60.4 fps）；新增 Rust 测试遍历 networks/ 全 14 张做「读入 → 写出 → 再读入」幂等。
- **T-1303 研究包补清单**（e0e6bff）：`package_research.py` 不带 `benchmarks/vsl/networks/*.json`，包内 `plan.network` 装载即拒。补两份 profile、五张示例网与三个新工具；新增护栏测试「profile 与其 `canonical_path` 同包」。
- **T-1304 GUI 接 profile**（2ebea26）：`ExperimentConfig` 加 `network_profile`，非空时计划写 `network` 键（绝对路径），与 `net_path`/场景互斥并在 GUI 侧提前拒绝；进入场景模式清空。面板加「口径 profile」输入框。
- **T-1305 场景目录解除 highM 硬编码**（a4f0ce0，ADR-55）：`network` 改为仓库相对路径或纯标识符并原值回写；`scaled_net` 加可选 `volumes`（缺省 `HIGHM_VOLUMES` 保持既有契约），`scenario_net` 从 source 自身读基线，条数不匹配明确报错、不做 zip 截断；GUI `ScenarioCatalog` 加 `network` 字段并在非 highM 目录提示基线口径。
- **T-1306 观察器与台账时序参数化**（313e3b8）：`vsl_observe` 加 `--rsu-id/--exit-edge/--warm/--period/--ticks`，默认值与旧常量逐字段相同，默认输出与旧二进制逐字节一致；`analyze.py` 从 `manifest.plan` 读冻结时序与 profile 的 `rsu_id` 并显式传参，`_valid_replay` 的 114 改为派生；`run_contract` 抽出 `expected_run_shape(timing)`，`validate_run_folder` 的 36000/115/114/180+30i/300 全部改为派生。
- **T-1307 GUI 新建空路网与体检**（de2c78e）：新增 `gui/src/net_checkup.rs`（空白模板单路段 2 车道、`check_network` 四项体检、对话框），写盘拒绝覆盖，创建后自动体检并切到新路网。
- **T-1308 profile 生成向导**（e581c5d）：`tools/profile_wizard.py` 用 `--topology road:role:lanes[:accel=N]` 生成 profile，按训练程序口径前移三条互斥校验，写盘前用 `load_network_profile` 自检；`multi_entry_exit` 黄金回放与入库文件语义一致，`--refresh`/`--check` 支持指纹同步与核对。
- **T-1309 SUMO 窄转换器**（dd5002b）：`tools/sumo_net_import.py` 把 SUMO net.xml 的 edge/lane/junction/connection 转本格式，跳过 id 含 `:` 的内部边，无 incoming connection 的边各生成一条 `carInput`；fixture 转换后 diag 装载 2 路段 2 连接器 1 需求，traj_diag 60 s 产出 13 辆车、875 行轨迹。
- **边界**：五张示例网无 RSU 与采集点，不进训练驱动；`ramp_merging`、`bottleneck_lane_highway` 与两张信号网仍不能进训练（五段约束）；非 highM 仍无轨迹验收带；SUMO 转换器不转信号配时与行人；`cross_engine.py` 与 `compare_engines.py` 保持 highM 专用，新网走 `benchmarks/experiments/cli`。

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

