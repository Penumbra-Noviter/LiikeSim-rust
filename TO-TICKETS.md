# TO-TICKETS —— liikesim-rs 任务池

> 本文件只管理已立项工作。按当前请求认领匹配项，不自动恢复暂停项或启动需另行授权的任务。
> 微小维护按 `AGENTS.md` 执行。未立项候选见 `TECH_DEBT.md`。
>
> 状态：📝 已录入 / 🔄 进行中 / ✅ 已完成 / ❌ 不立项
> 维护节奏：开工前改 🔄；会话结束 commit 前把完成的移入「已完成归档」（活跃表**禁止** ✅ 滞留）。
> 本仓库自 2026-11-26 起为 git 仓库（`master`），每票一个 commit；自 2026-12-25 起全部开发文档（含本文件、`TECH_DEBT.md`/`DEV_LOG.md`/`AGENTS.md`/`devlog/`）纳入 Git，归档改动随提交保存并以 `devlog/` + 证据核对（规范见 `DOCUMENTATION_STANDARDS.md` §2.5）。


## 活跃工单

| 编号 | 标题 | 状态 | 来源 | 归属方向 |
|---|---|---|---|---|
| T-1295 | 发布 1.0.5 交接版（VERSION 升版、候选包解压走查、三 ZIP、tag 与 GitHub Release） | 📝 已录入 | 用户裁决 2027-01-01（版本号 1.0.5） | 发布/交接 |
| T-1294 | crate 版本升 1.0.0，deps 判据收窄为「除本 crate 自身 version 外零 diff」（ADR-54） | 📝 已录入 | 用户裁决 2027-01-01（crate 版本 1.0.0） | 构建/门禁 |
| T-1293 | 《后来者指南》与包内说明事实修订（指南进三个发行包） | 📝 已录入 | 用户裁决 2027-01-01（后续开发建议） | 交接/文档 |
| T-1058 | 多场景 RL 训练方法复验（T-1052 剩余；需实际训练资源） | ⏸ 留作后续（2026-12-26 用户确认） | ADR-32 / `research/experiment-readiness-2026-12-24.md` | 实验/训练 |

> 编号规则：百位 = 批次（M1 = `T-1xx` … M6 = `T-6xx`），`T-8xx` 为独立工程。
> 历史立项、路线图共同注意事项与数量闭合流水已归入下方归档、`DEV_LOG.md` 与 `devlog/INDEX.md`，此处只保留当前状态与指针。

## 已完成归档

> 已完成归档为每票一行紧凑表（`批次 | 票 | 标题 | commit`）；完整逐票原文逐字迁入 `devlog/2026-12-tickets-batches278-141.md`（原节逐字搬移、编号不变，索引见 `devlog/INDEX.md`）。

| 批次 | 票 | 标题 | commit |
|---|---|---|---|
| 363 | T-1292 | [轨迹结果导出改流式写出（R5）](research/architecture-audit-2026-12-31.md) | d9e93bf/b2a4ca8 |
| 362 | T-1291 | [record_step 加 prof 计时槽位（e2e 记录路径无观测）](research/architecture-audit-2026-12-31.md) | 8b77abe |
| 362 | T-1290 | [zipper_constraints 两趟全表扫描合并且便宜判据前置（P3）](research/architecture-audit-2026-12-31.md) | a97fe68 |
| 362 | T-1289 | [lane_change_decisions 每步深克隆 Road 表改为预建借用（P2）](research/architecture-audit-2026-12-31.md) | 5226c42 |
| 361 | T-1288 | [被拒 route 补 net-warn 诊断（R7）](research/architecture-audit-2026-12-31.md) | 7d0e1bf |
| 361 | T-1287 | [route laneNum 非法值导致容量溢出 panic（R2）](research/architecture-audit-2026-12-31.md) | 182d3f8 |
| 361 | T-1286 | [carInput 非有限或超大 time 绑定装载期死循环与溢出（R1）](research/architecture-audit-2026-12-31.md) | 1ceb9f1/b2a4ca8 |
| 360 | T-1285 | [doc_sync --check 单次读源码并缓存文本卫生扫描（E3）](research/architecture-audit-2026-12-31.md) | 97e5974/f7fcd77 |
| 360 | T-1284 | [观察器测试注入重试与就绪等待，缩短 gate python 段（E1）](research/architecture-audit-2026-12-31.md) | eb872a5/f7fcd77 |
| 359 | T-1283 | [合成矩阵 Profile 判定列复用归档判定配色（走查 W6）](research/gui-manual-walkthrough-2026-12-31-2.md) | e4821f6 |
| 359 | T-1282 | [需求面板非实验入口保存不再声称实验会缩放（走查 W5）](research/gui-manual-walkthrough-2026-12-31-2.md) | 06a06f0/78c0da1 |
| 358 | T-1281 | [对比面板区分「归档 0 数据行」「零配对」「全复跑」三种零结果归因](research/gui-manual-walkthrough-2026-12-31-2.md) | 0f366cc/328b0af |
| 357 | T-1275 | [回放零宽选区扩到相邻 tick 并分开单 tick 文案](research/gui-walkthrough-blindspot-audit-2026-12-31.md) | 179b904 |
| 357 | T-1276 | [回放汇总归档探测支持两层 windows.jsonl](research/gui-walkthrough-blindspot-audit-2026-12-31.md) | b470d84 |
| 357 | T-1277 | [车道 allow/disallow 口径改为两端均不消费并加编辑器提示](research/gui-walkthrough-blindspot-audit-2026-12-31.md) | 20b3e50/60950ab |
| 357 | T-1278 | [对比面板显示归档正式判定与需求排除集](research/gui-walkthrough-blindspot-audit-2026-12-31.md) | b5612c5/60950ab |
| 357 | T-1279 | [路段宽度改为车道宽度和的派生展示](research/gui-walkthrough-blindspot-audit-2026-12-31.md) | 727cff9/60950ab |
| 357 | T-1280 | [对比指纹绑定被对比文件 SHA256 并固化空归档拒绝导出](research/gui-walkthrough-blindspot-audit-2026-12-31.md) | 348010b/60950ab |
| 356 | T-1271 | [对比面板排除复跑行并阻止零配对导出](research/gui-walkthrough-blindspot-audit-2026-12-31.md) | 90c0440 |
| 356 | T-1272 | [保存预览确认时校验内容未变（预览窗非模态）](research/gui-walkthrough-blindspot-audit-2026-12-31.md) | ed56397 |
| 356 | T-1273 | [派生副本拒绝覆盖非本会话写出的既存路网](research/gui-walkthrough-blindspot-audit-2026-12-31.md) | 4648b9b |
| 356 | T-1274 | [另存为拒绝当前路径并在预览中披露既存目标](research/gui-walkthrough-blindspot-audit-2026-12-31.md) | ed56397 |
| 355 | T-1270 | [TD-356 `ramp_merging` 离线 TOST 等价可行性核算](benchmarks/model_validation/RAMP_TOST_FEASIBILITY.md) | 9301183/19a109b |
| 354 | T-1269 | [任意路网逐条缩放 carInput 与计划总量守恒](reference/adr.md#adr-53) | 7b59166 |
| 353 | T-1268 | 任意路网需求编辑与实验模板接入（ADR-52） | c2be4fb |
| 352 | T-1267 | 发布 1.0.1 维护版本（文档/注释清理、pstack 配置与形式化验证资产入库） | 90868da |
| 351 | T-1266 | [恢复被吞掉的最近文件测试属性（`test_names` 红）](gui/src/road_editor.rs) | 0efda3e |
| 351 | T-1265 | [kickoff 工序门禁：无活跃工单拒绝代码提交（流程复核）](scripts/kickoff_gate.py) | f2adc48 |
| 351 | T-1264 | [需求种子校验去重到 `scenario::valid_seed`（G6）](gui/src/scenario.rs) | 4d521f5 |
| 351 | T-1263 | [最近文件策略收进 `prefs` 单一 owner（G5）](gui/src/prefs.rs) | e991055 |
| 351 | T-1262 | [Java/JAR 路径解析收敛到 `execution` 单一实现（P5）](benchmarks/experiments/execution.py) | abfb2cf |
| 351 | — | [批次 351 独立复核发现修复（T-1253/T-1254/T-1258/T-1259）](research/architecture-review-2026-12-31.md) | 933925e |
| 351 | T-1260 | [控制区派生指标元数据收进 `metric_contract`（P6）](benchmarks/experiments/profile.py) | cba87b7 |
| 351 | T-1259 | [编辑器打开/保存/恢复收口为单点（G3）](gui/src/road_editor.rs) | 8959087 |
| 351 | T-1258 | [GUI 原子写盘收拢到 editor_persist 单一实现（G4）](gui/src/editor_persist.rs) | 9acf552 |
| 351 | T-1257 | [NMV 四属性白名单与投影共用一张表（R5）](src/nmv_runtime.rs) | a9bbcc0 |
| 351 | T-1256 | [车辆统计属性名与投影合并为同一张表（R4）](src/vehicle_api.rs) | 95b64cb |
| 351 | T-1255 | [load_profile 走预注册冻结锚点并复用单一默认路径（P3）](benchmarks/experiments/profile.py) | 87be871 |
| 351 | T-1254 | [路段引用面收敛为单一声明表（R1）](src/network_edit.rs) | 6843ae3 |
| 351 | T-1253 | [attempt 历史单一读取并落取消终态标记（G2）](gui/src/experiment.rs) | 5494e8e |
| 351 | T-1252 | [合成路网七版离线校验收敛到共享加载契约（P1）](benchmarks/model_validation/synthetic/contract.py) | 37790d9 |
| 351 | T-1251 | [结果统计停驶判定改用 halt 单一谓词（R2）](src/result_stats.rs) | 62bc0c0 |
| 351 | T-1250 | [加载事务按请求身份结算并分离 Reset/加载的 Static（G1）](gui/src/controller.rs) | fec65d0 |
| 350 | T-1249 | [result_stats 周期桶边界单一迭代器（补零桶与指标桶同源）](src/result_stats.rs) | 7e8b8ef/e10c218 |
| 350 | T-1248 | [统计契约：GUI t 临界值对齐共享表并新增互校测试](gui/src/stats.rs) | 9c463b0 |
| 350 | T-1247 | [synthetic matrix 封签生命周期复用 sealed_matrix](benchmarks/model_validation/synthetic/matrix/evidence.py) | f5a5e49 |
| 350 | T-1246 | [GUI 折线几何收进 geom 单一实现](gui/src/geom.rs) | e93aba9 |
| 350 | T-1245 | [结果族导出经 ServerState 唯一出口](src/server_state.rs) | dff44c5 |
| 350 | T-1244 | [信号/路段属性白名单与投影同表派生](src/signal_api.rs) | c8296ba |
| 350 | T-1243 | [路网文本与 Base64 编解码单一 owner](src/network.rs) | f01ee8f |
| 350 | T-1242 | [场景目录由 scenario 严格校验单一 owner](gui/src/scenario.rs) | 79e2293/e10c218 |
| 349 | T-1241 | [GUI 保存预览与面板明示规范 XML 全量重写口径（W3，用户定口径 a）](research/gui-manual-walkthrough-2026-12-30.md#w3-保存前差异预览只列字段语义差异落盘会重排并归一化全文件) | 1bb69fa |
| 349 | T-1240 | [GUI 场景模式禁用被忽略的需求倍率、交互种子与当前地图（W2）](research/gui-manual-walkthrough-2026-12-30.md#w2-场景模式下被忽略的配置仍可操作可编辑) | 5e4535a |
| 349 | T-1239 | [GUI 实验历史按进度与任务状态显示运行/排队/暂停（W1）](research/gui-manual-walkthrough-2026-12-30.md#w1-运行中的-attempt-在历史列表显示为失败) | 465994a |
| 348 | T-1238 | [0.5.0 控制研究收尾结论与第三阶段协同控制关闭（零仿真）](research/control-research-0.5.0-conclusion-2026-12-30.md) | — |
| 347 | T-1237 | [匝道流量控制确认矩阵（ADR-51，Rust ideal，60 格，no_engineering_benefit）](benchmarks/vsl/ramp_control/REPORT.md) | — |
| 346 | T-1236 | [分路段差异化限速确认矩阵（ADR-50，Rust ideal，60 格，no_engineering_benefit）](benchmarks/vsl/segment_vsl/REPORT.md) | — |
| 345 | T-1235 | [逐车 VSL 确认矩阵（ADR-43，Rust ideal，60 格，no_engineering_benefit）](benchmarks/vsl/per_vehicle_vsl/REPORT.md) | — |
| 344 | T-1234 | [已知偏差对策略迁移的零仿真预分析（TD-357）](benchmarks/vsl/DEVIATION_SCALE_PREANALYSIS.md) | — |
| 344 | T-1233 | [现有控制权限收益机会离线审计（TD-358，63 组 0 正区域，停止同权限网格）](benchmarks/vsl/EXISTING_PERMISSIONS_AUDIT.md) | — |
| 342 | T-1232 | [1.0.0 稳定交付检查表按候选提交与发行包回填证据（TD-355）](research/delivery-acceptance-2026-12-30.md) | — |
| 342 | T-1231 | [合成矩阵离线复核支持程序换路径并分项报告缺失/漂移（TD-354）](benchmarks/model_validation/synthetic/matrix/run.py) | 53ca3d9 |
| 342 | T-1230 | [依赖预检按功能分项并给出配置方式（TD-353）](benchmarks/vsl/preflight.py) | d0803d3 |
| 342 | T-1229 | [研究包纳入新增主路网、需求变体与合成验证工具（TD-352）](scripts/package_research.py) | 01bd115 |
| 342 | T-1228 | [对比报告入口识别三类归档并校验配对（TD-351）](gui/src/compare.rs) | 8c52a89 |
| 342 | T-1227 | [合成路网需求按 carInput 分段读写派生副本（TD-350）](gui/src/scenario.rs) | e2073cc |
| 342 | T-1226 | [回放入口识别逐窗汇总归档并标明复跑来源（TD-349）](gui/src/replay.rs) | 3612fff |
| 342 | T-1225 | [补齐 GUI 编辑到报告导出的连续验收链路（TD-348）](gui/src/experiment/tests.rs) | 0309dea |
| 341 | T-1222 | [合成矩阵中断现场移出会话目录，验证连续中断、恢复与独立复核（TD-345）](tests/test_synthetic_matrix.py) | — |
| 340 | T-1221 | [单信号交叉口 v5 恢复窗相位对齐预注册、Rust 预研与正式矩阵（supported）](benchmarks/model_validation/synthetic/matrix/FORMAL_V5_REPORT.md) | 75d6ae0 |
| 339 | T-1220 | [单信号交叉口 v4 非对称需求预注册、Rust 预研与正式矩阵（supported）](benchmarks/model_validation/synthetic/matrix/FORMAL_V4_REPORT.md) | 57f2f16 |
| 337 | T-1218 | [`signalized_intersection` v2 预注册、Rust-only 预研与 formal 矩阵（supported）](benchmarks/model_validation/synthetic/v2/PLAN.md) | — |
| 338 | T-1219 | [`signalized_intersection` v3 高需求预注册、Rust-only smoke 与 formal 矩阵（supported）](benchmarks/model_validation/synthetic/v3/PLAN.md) | — |
| 336 | T-1217 | [五类合成路网矩阵中断后无最终 manifest 时支持 `--resume`](benchmarks/model_validation/synthetic/matrix/run.py) | — |
| 335 | T-1216 | [五类合成路网正式矩阵运行与结果报告（Rust + Java r1..r3，总体 invalid）](benchmarks/model_validation/synthetic/matrix/FORMAL_REPORT.md) | — |
| 334 | T-1215 | [五类合成路网矩阵契约与防篡改测试及结果清单归档](benchmarks/model_validation/synthetic/matrix/SMOKE_RUST_REPORT.md) | — |
| 334 | T-1214 | [五类合成路网正式矩阵执行器与 Rust-only smoke 运行](benchmarks/model_validation/synthetic/matrix/run.py) | — |
| 334 | T-1213 | [五类合成路网矩阵证据契约、密封校验与离线复核模块](benchmarks/model_validation/synthetic/matrix/evidence.py) | — |
| 333 | T-1212 | [五类合成路网独立 profile、验收判据与离线冻结检查](benchmarks/model_validation/synthetic/v1/PLAN.md) | — |
| 332 | T-1211 | [Rust 信号 offset 对齐原版、双路口同口径验证及 highM G1 回归](benchmarks/model_validation/SIGNAL_CORRIDOR_REPORT.md) | — |
| 331 | T-1210 | [第五类验证索引与非零偏移差异说明](PROJECT_REFERENCE.md) | — |
| 331 | T-1209 | [协议错相与恢复、同车同周期穿越、非零偏移跨引擎对照](benchmarks/model_validation/SIGNAL_CORRIDOR_REPORT.md) | 721998d |
| 331 | T-1208 | [双信号路口走廊样本与生成校验](networks/signal_corridor.xml) | 721998d |
| 330 | T-1207 | [README 当前状态更新（0.7.0 第四类单个信号交叉口与六份 canonical 主路网）](README.md) | — |
| 330 | T-1206 | [单个信号交叉口合成路网验证工具与报告：加载/守恒/双入口双出口双 OD/相位轮转与红停绿行/setPhaseState 控制响应/跨引擎方向](benchmarks/model_validation/SIGNAL_INTERSECTION_REPORT.md) | — |
| 330 | T-1205 | [合成单个信号交叉口 canonical 路网、生成器与网络索引（0.7.0 第四类样本）](networks/signalized_intersection.xml) | — |
| 329 | T-1204 | [README 当前状态更新（0.7.0 第三类瓶颈车道缩减/临时封闭与五份 canonical 主路网）](README.md) | — |
| 329 | T-1203 | [瓶颈车道缩减与临时封闭高速验证工具与报告：加载/守恒/3→2 缩减与渐变合流/setLaneOpen 封闭与重开响应/跨引擎方向](benchmarks/model_validation/BOTTLENECK_LANE_REPORT.md) | — |
| 329 | T-1202 | [合成瓶颈车道缩减与临时封闭高速 canonical 路网、生成器与网络索引（0.7.0 第三类样本）](networks/bottleneck_lane_highway.xml) | — |
| 328 | T-1201 | [README 当前状态更新（0.5.0–0.7.0 进展与四份 canonical 主路网）](README.md) | — |
| 328 | T-1200 | [连续合流与分流高速验证工具与报告：加载/守恒/3 入口 3 出口 9 条 OD/连续合流分流控制响应/跨引擎结构](benchmarks/model_validation/CONSECUTIVE_MERGE_DIVERGE_REPORT.md) | — |
| 328 | T-1199 | [合成连续合流与分流高速 canonical 路网、生成器与网络索引（0.7.0 第二类样本）](networks/consecutive_merge_diverge_highway.xml) | — |
| 327 | T-1198 | [多入口多出口高速验证工具与报告：加载/守恒/特有行为/VSL 控制响应/Rust+Java 跨引擎结构](benchmarks/model_validation/MULTI_IO_REPORT.md) | — |
| 327 | T-1197 | [Rust 补齐 `<staticCarRoutes>` 按首条 `<carRoute>` 份额选路与单测（默认单路径不消费 RNG，G1 不变）](src/sim/routing.rs) | — |
| 327 | T-1196 | [合成多入口多出口高速 canonical 路网、生成器与网络索引（0.7.0 第一类样本）](networks/multi_entry_exit_highway.xml) | — |
| 325 | T-1195 | [0.6.0 对比分析与报告：多策略多种子配对差值、95% CI 与指纹/口径/复核导出](gui/src/compare.rs) | — |
| 325 | T-1194 | [0.6.0 实验管理断点续跑：暂停/继续、历史失败原因、sweep/analyze --resume](gui/src/experiment.rs) | — |
| 325 | T-1193 | [0.6.0 场景管理：主线/匝道需求曲线编辑、保存重开与分段流量总量核对](gui/src/scenario.rs) | — |
| 324 | T-1192 | [0.6.0 双实验同步回放：归档校验、时间轴选区与并排逐车回放](gui/src/replay.rs) | — |
| 318 | T-1191 | [结果面板时空分析：速度时空热图、排队演化与入口积压对照](gui/src/timespace.rs) | a5edf88 |
| 318 | T-1190 | [0.6.0 时空分析数据采样：GUI worker 时空速度网格与入口积压序列](gui/src/timespace.rs) | a5edf88/969b093 |
| 317 | T-1189 | [第二阶段 highM 需求时间结构与干预收益报告与文档归档](benchmarks/vsl/demand_structure/REPORT.md) | — |
| 317 | T-1188 | [新种子需求时间结构确认矩阵（65/65 有效，无候选收益）与冻结输入指纹](benchmarks/vsl/demand_structure/results.json) | 328ebcd |
| 317 | T-1187 | [需求时间结构观察器（固定计划 + 14/17 反馈）与单元测试](benchmarks/vsl/demand_structure/REPORT.md) | 38670c8 |
| 317 | T-1186 | [预注册 highM 需求时间结构与驱动（4 派生场景/恒 108、反馈、预定时脉冲）](benchmarks/vsl/demand_structure/PREREGISTRATION.md) | a11679e |
| 316 | T-1185 | [Java 90% 基准状态核实与条件对拍（持续拥堵 2/5，判定 `not_comparable`）](benchmarks/vsl/congestion/states/REPORT.md) | 7042b8c/1909853 |
| 316 | T-1184 | [新种子 Rust 四状态小矩阵（5 对 × 对照 + 形成/消散 × 90/60）与四状态对照表](benchmarks/vsl/congestion/states/REPORT.md) | 651d3a6/1909853 |
| 316 | T-1183 | [开发样本恒 108 四状态核查（3 对 dev 种子）](benchmarks/vsl/congestion/states/PREREGISTRATION.md) | 3b8d6b2 |
| 316 | T-1182 | [0.5.0 第一阶段预注册四状态判据、观察器与驱动（形成 1050 s / 消散 3150 s 脉冲）](benchmarks/vsl/congestion/states/PREREGISTRATION.md) | ba83d49 |
| 315 | T-1181 | [退役 TD-338 剩余 3 个候选开关（LS_CONN_GAP / LS_INIT_GAP_CONSISTENT / LS_MAND_STOP），LS_* 39→36](TECH_DEBT.md) | dd34e2f |
| 315 | T-1180 | [优化 phy_mac 全回合热路径：3600 s 1257→343 s，12 格指标完全一致](benchmarks/wireless/REPORT.md) | 0582b09 |
| 314 | T-1179 | [无线 M5c 性能基线：ideal/phy/phy_mac highM 30/300/600/3600 s 墙钟、内存与事件量](benchmarks/wireless/REPORT.md) | 14d24b4/e743a36 |
| 314 | T-1178 | [无线 M5b 观测/策略/奖励影响：fixed/feedback × 三模式 highM 3600 s](benchmarks/wireless/REPORT.md) | 14d24b4/e743a36 |
| 314 | T-1177 | [无线 M5a 跨引擎对拍：Java vs Rust 三模式 highM 300 s 分箱与到达时延](benchmarks/wireless/REPORT.md) | 14d24b4/e743a36 |
| 313 | T-1176 | [无线 M4 范围收口与 M5 范围决策（ADR-42；OLSR 控制帧上界实测不建模）](research/wireless-gap-2026-12-24.md) | fb63d45 |
| 312 | T-1175 | [清理 16 个历史诊断探针与 3 个拟废弃 LS_* 开关（TD-338）](tools/archive/README.md) | b7c8d10/2a6bf3a |
| 311 | T-1174 | [统一任务执行生命周期深模块并接入 cross_engine（候选 2）](benchmarks/vsl/task_executor.py) | b848308 |
| 311 | T-1173 | [抽取拥堵 sealed-matrix 驱动共用生命周期（候选 1）](benchmarks/experiments/sealed_matrix.py) | 4132456 |
| 310 | T-1172 | [研究包接入 highM/训练实验链与外部依赖说明（ADR-41）](scripts/research_usage.md) | 7dd6449 |
| 309 | T-1171 | [120% 需求短时限速跨引擎对拍，Java 出口损失方向 supported](benchmarks/vsl/congestion/flow120/REPORT.md) | 7c6e946 |
| 308 | T-1170 | [恒 108 跨引擎需求扫描与独立复验，120%/130% 两端全部通过](benchmarks/vsl/congestion/capacity/REPORT.md) | f400b8f |
| 307 | T-1169 | [跨引擎流量验证，Java 基准未满足持续拥堵条件](benchmarks/vsl/congestion/flow/REPORT.md) | 1171cd0 |
| 306 | T-1168 | [拥堵 VSL 控制诊断与 Rust 配对矩阵](benchmarks/vsl/congestion/REPORT.md) | f1267af |
| 305 | T-1167 | 研究发行包与隔离验收 | — |
| 304 | T-1166 | GUI 路网 profile 与报告读取 | 876cb7a |
| 303 | T-1165 | GUI 实验定位与依赖预检 | 13a7066 |
| 302 | T-1164 | 实验二进制归档与离线复算 | ec92c2d |
| 301 | T-1163 | 实验资产与复核审计 | 966c627 |
| 300 | T-1064 | GUI 拓扑交互：节点拖拽联动与画布两点新增路段（面板开关、右键优先级、异源拒绝与保存回归） | — |
| 299 | T-1162 | [highM 动态限速响应跨引擎 v2（Java n=9、隐藏桌面启动）](benchmarks/vsl/dynamic_response/v2/REPORT.md) | a9c25aa |
| 298 | T-1161 | [highM 动态限速响应跨引擎预注册与小矩阵对照](benchmarks/vsl/dynamic_response/REPORT.md) | a53a8d5 |
| 297 | T-1160 | [合流段局部状态与开环收益识别](benchmarks/vsl/strategy_pilot/prepeak/REPORT.md#合流段局部状态) | — |
| 296 | T-1159 | [干预前交通状态与收益方向分析](benchmarks/vsl/strategy_pilot/prepeak/REPORT.md#干预前能否识别收益) | 1962973 |
| 295 | T-1158 | [高峰前短时降速与定时恢复的开环对照](benchmarks/vsl/strategy_pilot/prepeak/REPORT.md) | 07df034 |
| 294 | T-1157 | [最低 90 km/h 限幅反馈四臂对照](benchmarks/vsl/strategy_pilot/floor90/REPORT.md) | 7154de7 |
| 293 | T-1156 | [反馈失效诊断](benchmarks/vsl/strategy_pilot/REPORT.md#反馈失效诊断)与限幅对照建议 | 38783b7 |
| 292 | T-1155 | 双路网三档需求策略预注册与 36 格配对验证 | e8aa16b |
| 292 | T-1154 | highM 两个突增场景奖励补测与成本复核 | f231732 |
| 291 | T-1153 | 技术债候选复核与去留（TD-338 保留待拍板 / TD-339 不立项） | — |
| 291 | T-1152 | V0.4.0 预注册外部冻结锚点与通用化残余（TD-343） | a521c2e |
| 291 | T-1151 | V0.4.0 跨模块契约类型化与 CLI 职责拆分（TD-342） | 5339a3d/49eb7f3/d37ccef |
| 291 | T-1150 | V0.4.0 实验代码超长行重排与工具函数去重（TD-341） | 74275ca/a067b2b/737dcb6/eb87dfb |
| 290 | T-1149 | v4 正式矩阵重跑与报告定稿（supported：469/469 有效，G1–G8 全过，三需求方向/排序全匹配） | 421247b/344ebb3 |
| 290 | T-1148 | ramp_merging 预注册 v4（Java 独立重复 9→49）与样本量/λ 预研 | 344ebb3 |
| 289 | T-1147 | v3 正式矩阵重跑与报告定稿（partial：G1–G8 全过，d_critical/d_high 108/90 未分辨） | e53ae82/24d6e78 |
| 289 | T-1146 | ramp_merging 预注册 v3（观测窗延至 240.1 s）与实验代码泛化 | 24d6e78 |
| 288 | T-1145 | 正式矩阵运行与报告定稿（invalid：d_critical×fixed-60 G4 未清空） | b7206cd/ec1a0b4/cc01e15 |
| 287 | T-1144 | 一条命令入口与可复现报告 | ce5af50/f0479a1/30a1bc4 |
| 287 | T-1143 | 跨引擎指标分析、门禁与报告判定器 | 4416dd8/4e2e4c6 |
| 287 | T-1142 | 低/临界/高需求场景与预注册 v2 | 99bee9b/ceeb366/ee327a4 |
| 287 | T-1141 | 直连协议观察器与运行记录（Rust/Java 同驱动） | 7394d14/0c238be |
| 287 | T-1140 | 通用实验 profile 与指标契约（解耦路网/实验参数） | 3bac3ac/e877f43 |
| 286 | T-1139 | V0.4.0 跨路网实验通用化方案修订与工单立项 | 32205e5 |
| 285 | T-1138 | 发行号收敛到根 VERSION 单一来源并冻结 crate 版本语义 | c2ab962 |
| 284 | T-1137 | ramp_merging 第二路网跨引擎验证方案与预注册 | 077348c |
| 283 | T-1136 | README 顶部补充阶段摘要与验证入口 | 58c0e05 |
| 282 | T-1135 | 固化治理减负原则并登记剩余候选 | eb75776 |
| 281 | T-1134 | devlog 卷改目录扫描自动纳入校验 | e18f273 |
| 280 | T-1132 | 退役注释卫生基线门禁 | abc4b96 |
| 280 | T-1133 | 压缩门禁与仿真配置的历史流水注释 | 78ed892 |
| 279 | T-1130 | 收敛 TO-TICKETS 归档为每票一行 | ae7ec43 |
| 279 | T-1131 | 清出检查收敛单模式并移除技术债处置台账 | 370e18d |
| 278 | T-1128 | 清除私有文档兼容开关与模板豁免 | 72bb62a |
| 278 | T-1129 | 合并诊断二进制重复 CLI 与测试 | ce64b8b |
| 277 | T-1125 | 退役测试数地板并把测试名守卫移入 --fast | 8274fb7 |
| 277 | T-1126 | 收紧警告上限至 0 | 3751cd0 |
| 277 | T-1127 | 简化变更量门禁，移除 ANSI 搬移解析与预估提示 | 523c25f |
| 276 | T-1119 | 诊断二进制改命令行路网参数 | 12fc2df/00115e7 |
| 276 | T-1120 | 修正过期文档事实 | 96b1297 |
| 276 | T-1121 | 工具导航按日常/对拍/复验分层 | 4f38a1e/00115e7 |
| 276 | T-1122 | 标注旧开关当前使用/历史复验/拟废弃候选 | 82fed4e |
| 276 | T-1123 | GUI 显示发行号/crate 号/提交号 | 8325351/00115e7 |
| 276 | T-1124 | 删除 doc_sync 重复 @classmethod | 692a42f |
| 275 | T-1118 | 新建 networks 专用目录放两份 canonical 主路网 | 3831cbb |
| 274 | T-1116 | 处理批次 273 评审非阻断建议 | fe9c453 |
| 274 | T-1117 | 新路网 ramp_merging 入库并接入模型验证 | a31e643 |
| 273 | T-1114 | 批次 273 验证集选参冻结固定 108 | d734e6e |
| 273 | T-1115 | 批次 273 正式非训练矩阵结果与独立复核 | 9b7d20f |
| 272 | T-1111 | 冻结 VSL 配对实验场景、判据与开发回放 | db19835 |
| 272 | T-1112 | 离线核对 VSL 配对输入并按预注册规则判定策略收益 | 2030b50/e5af365 |
| 272 | T-1113 | 对齐 BSM 数值游标越界响应前缀 | 12479f5 |
| 271 第三批 | T-1104 | 加固结果落盘源码扫描门禁覆盖 | e68dedd |
| 271 第三批 | T-1105 | GUI 导出回执门禁屏蔽注释字符串并补真实回执用例 | a66a1b6 |
| 271 第三批 | T-1106 | 小数 BSM 游标按原版 longValue 向零截断 | a9484f4 |
| 271 第三批 | T-1107 | 统一周期末桶与样本截止口径并补边界用例 | c2f36cd |
| 271 第三批 | T-1108 | 锁定中断回合不计入吞吐样本并记录单路复测 | 5c0c724 |
| 271 第三批 | T-1109 | 增加测试名基线差异门禁与本地双 Cargo 验证入口 | 66c1cd3 |
| 271 第三批 | T-1110 | 修订 entry_gap_extra 标定示例与 TECH_DEBT Git 旧句 | be276d2 |
| 271 第二批 | T-1102 | 场景模式忽略表单需求种子 | e8d5cfd |
| 271 第二批 | T-1103 | 修正 GUI 导出回执状态与路径契约描述 | 3628a05 |
| 271 | T-1100 | 修正 VSL 诊断读表与下行归因 | 3770943 |
| 271 | T-1101 | 暂停改配时与统计快照同步 | 73672a3 |
| 270 第四批 | T-1096 | 补齐保存差异预览 | 0ae209e |
| 270 第四批 | T-1097 | 处理放弃修改时的重载失败 | a77b9bd |
| 270 第四批 | T-1098 | 恢复异常实验任务 | 2571101 |
| 270 第四批 | T-1099 | 按模式校验种子 | 93cabc5 |
| 270 第三批 | T-1091 | 用原始注入率判带 | 8f7375f |
| 270 第三批 | T-1092 | 核实 GUI 导出回执 | b21f876 |
| 270 第三批 | T-1093 | 校验 BSM 游标 | 6809f2c |
| 270 第三批 | T-1094 | 核对最近通信事件时刻 | 13b2fa9 |
| 270 第三批 | T-1095 | 隔离在途 VSL 接收者 | 875a2d6 |
| 270 第二批 | T-1086 | 拒绝无效验收指标 | a183ff9 |
| 270 第二批 | T-1087 | 统一实验路网路径 | 4693887 |
| 270 第二批 | T-1088 | 同步运行期信号与统计 | dfee9f3 |
| 270 第二批 | T-1089 | 对齐 BSM 未读批次 | 9af45ee |
| 270 第二批 | T-1090 | 对齐 BSM 属性选择 | 4bd73dc |
| 270 第一批 | T-1083 | 保护编辑器会话外部修改 | ebea3e6 |
| 270 第一批 | T-1084 | 隔离路网保存临时文件 | b405104 |
| 270 第一批 | T-1085 | 保证结果文件不覆盖 | eb96226 |
| 268 | T-1081 | SimRound 小项收口 | d2b579e |
| 268 | T-1082 | 信号灯色反向映射单一 owner 与越界守卫显式化 | bf1cf46 |
| 267 | T-1079 | 编辑器网关表族键类型化 | 8f0dd5a |
| 267 | T-1080 | 网关按模型差分对账行级草稿 | ee084ee |
| 266 | T-1078 | phaseState 灯色映射单一 owner（signal Light） | d0c4f1a |
| 265 | T-1076 | 仿真回合生命周期收口 SimRound owner 与 ServerState 委托 | 2255c02 |
| 265 | T-1077 | GUI WorkerCore 接入 SimRound 回合 owner | 3d7e733 |
| 264 | T-1073 | 编辑事务 seam 统一 undo/rollback/persist | 621987d |
| 264 | T-1074 | 拖拽槽 seam 接入画布拖拽路径 | 78a8849 |
| 264 | T-1075 | 画布单击与几何写入路径接入编辑事务 seam | 92ccba2 |
| 263 | T-1070 | EditorSession 模型写入统一网关与差分刷新 | 4fdd5a6 |
| 263 | T-1072 | RoadEditor 车辆路径直写迁移到模型网关 | 6c9617d |
| 263 | T-1071 | 表族命令接入模型网关并加干净草稿不变式测试 | 7ce30d7 |
| 262 | T-1068 | ViewerSession owns epoch-scoped viewer state | e957829 |
| 262 | T-1069 | panels drop epoch cursors and stale payloads | f90c1d0 |
| 261 | T-1065 | 画布交互控制器（CanvasInteraction） | 91ca688 |
| 261 | T-1066 | 画布复位清空节点框选选择 | 8d547be |
| 261 | T-1067 | 画布交互控制器回归矩阵 | 39ab668/6c1ec93 |
| 259 | T-1063 | 框选节点批量拖拽（缩小范围） | 68c5ca6 |
| 258 | T-1061 | 编辑器节点框选高亮（只读选择） | fad8771 |
| 257 | T-1062 | 信号灯头派生只读表（不新增 XML 契约） | f30ed0c |
| 256 | T-1060 | PhaseState 灯头只读预览（缩小范围） | b449882 |
| 255 | T-1059 | 节点缺失连接器生成（入全车道→出全车道） | 1bcfaf2 |
| 253 | T-1054 | 性能报告与 GUI 发布回归 | 12e1d2a |
| 252 | T-1053 | 已知差异 #1-#65 处置矩阵 | 3e0009d |
| 251 | T-1052 | 多场景独立评价（缩小范围；不重训 DQN） | 7a23dfd |
| 250 | T-1051 | 当前地图+多场景实验模板（缩小范围） | 14c8c39 |
| 248 | T-1057 | 查看器 NMV 轨迹 | bb61ed8 |
| 247 | T-1056 | 查看器 RSU 精确坐标（VIEW_SCHEMA_VERSION 6->7，ADR-33） | 30f533d |
| 246 | T-1050 | 查看器 NMV 分色与检查器 | d5aeeb4 |
| 245 | T-1049 | 编辑器 route/lane 字段补全（typeId/节点/direction/laFunction） | 88fe5ec |
| 244 | T-1048 | GUI 拓扑编辑（新增/删除路段、节点拖拽联动、级联确认） | dd6ef14 |
| 243 | T-1047 | 主库拓扑编辑（新增/删除路段、节点拖拽联动） | 0e9e451 |
| 242 | T-1046 | 训练侧低开销路径 spike（协议地板 12.3s；暂不实现 native/batch） | 07a091a |
| 241 | T-1044 | 服务端热路径剖析与优化（保 G1） | 80afcef |
| 240 | T-1045 | 并行 episode 训练 runner 与吞吐验收 | 7e77a23 |
| 239 | T-1043 | 对齐基线（单步/单回合/N 路并行/内存/GUI） | d863c56 |
| 238 | T-1042 | 对齐原版能力与训练吞吐路线图 + ADR-32 + 工单拆分 | 2cbda9c |
| 237 | T-1041 | 修正 GUI 现状口径（PROJECT_REFERENCE/known-differences） | 52c53f6 |
| 236 | T-1040 | TD-303 消费——AGENTS 第4/6节历史外迁 devlog（只留规则与指针） | 0d1dc68 |
| 235 | T-1039 | 开发文档入库（解除 gitignore + 门禁/CI/文档同步入库事实） | f8c6049 |
| 234 | T-1038 | README 重写（面向使用者的背景/内容/状态/快速开始/文档导航） | a818d6c |
| 233 | T-1033A–G | 注释清理 A 组（9 文件：去 provenance 标签/流水，保留源码依据与不变量） | e854219/7d062ae/f17004e |
| 233 | T-1033H | 注释清理 H 组（6 文件残余 provenance） | 80ee0c7 |
| 233 | T-1034 | 注释卫生基线门禁 + test-list 摘要化/--inventory + DOCS 全量补登记与覆盖守卫 | 5a3fb0f |
| 233 | T-1035 | PROJECT_REFERENCE 历史外移（§2.2/§2.3/§3/§5 历史迁 devlog 归档；保留当前验收/基线/标定/锚点） | 1f6fbcc |
| 233 | T-1036 | 注释卫生基线门禁 + test-list 摘要化/--inventory + DOCS 全量补登记与覆盖守卫 | 5a3fb0f |
| 233 | T-1037 | 注释卫生基线门禁 + test-list 摘要化/--inventory + DOCS 全量补登记与覆盖守卫 | 5a3fb0f |
| 232 | T-1032 | 私有开发历史逐字迁入 devlog 并压缩现行区 | 31c15e4 |
| 232 | T-1028 | 规则与事实纠偏、面向未来的写作与记录约定 | e7c7937 |
| 232 | T-1031 | 测试清单去逐测试行号并同步校验与文档 | 5415269 |
| 232 | T-1029 | 源码扫描测试按 Rust 词法掩码注释与字面量 | 620e116 |
| 232 | T-1030 | 注释第一刀（修 7 处过时/误导 + 纯 provenance 小批） | 9a4d905 |
| 231–200 | — | 折叠索引，完整节见 `devlog/2026-12-private-history.md` | — |
| 199–167 | — | 折叠索引，完整节见 `devlog/2026-12-tickets-batches199-167.md` | — |
| 166–144 | — | 折叠索引，完整节见 `devlog/2026-12-tickets-batches166-144.md` | — |

## 历史归档索引

> 归档清出机制（防膨胀）：完整保留**最近 6 个批次**；更早批次折叠为下方单行
> （工单号 + 提交哈希 + 一句话摘要），细节由 `DEV_LOG.md` 与 `devlog/` 归档承担。
> （本仓 `TO-TICKETS.md` 与 `devlog/` **不被 git 跟踪**，所以「细节由 git 历史承担」不成立，
> 一律**搬移到 `devlog/` 归档**而非删除。）
>
> **当前实况（2026-12-25，T-1032）**：完整批次节（231–200）已整段迁入 `devlog/2026-12-private-history.md`（原节逐字搬移、编号不变），原地改为上方折叠索引；批次 199–167、166–144 的既有折叠索引与下方单行索引保留；旧「当前实况（2026-12-24 体量整理）」段落与完整批次节原文一并归档。
>
> 索引保持 **60** 行上限（超限时最旧行先迁 `devlog/` 归档、再移出；本仓不入 git 不删）；索引表按**批次号降序**。

| 批次 | 日期 | 工单 | 一句话摘要 |
|---|---|---|---|
| 143 | 2026-12-19 | T-143A | 架构审查 C4 消费：`Intersection` 语义读面替代裸 `&BTreeMap` 出口（1 票）；详见 `DEV_LOG.md`〈批次 143〉与 `devlog/2026-12-tickets-batch143.md` |
| 142 | 2026-12-19 | T-142A | 架构审查 C3 消费：静态投影 DTO ↔ 源类型字段集绑定（1 票）；详见 `DEV_LOG.md`〈批次 142〉与 `devlog/2026-12-tickets-batch142.md` |
| 141 | 2026-12-19 | T-141A T-141B | 架构审查 C2 消费：`Family::ALL` 注册缺口的编译器收口（2 票）；详见 `DEV_LOG.md`〈批次 141〉与 `devlog/2026-12-tickets-batch141.md` |
| 140 | 2026-12-19 | T-140A T-140B T-140C | 架构审查 C1 消费：失败串契约的单一 owner（3 票，来源 = 架构审查报告 `D:\tmp\architecture-review-20261219-1415.html`）；详见 `DEV_LOG.md`〈批次 140〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 139 | 2026-12-19 | T-139A T-139B T-139C T-139D T-139E | view 只读投影模块（4 票，来源 = `research/view-snapshot-interface-2026-12.md`）；详见 `DEV_LOG.md`〈批次 139〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 134 | 2026-12-19 | T-134A T-134B T-134C T-134D T-134E | 技术债折回消费 TD-206/207/208/209/210（5 票）；详见 `DEV_LOG.md`〈批次 134〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 133 | 2026-12-18 | T-133A T-133B T-133C T-133D | 架构审查 5 候选模块深化（属性投影 seam / stats / config / 测试面 locality 第一步）；详见 `DEV_LOG.md`〈批次 133〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 132 | 2026-12-18 | T-132A T-132B | 技术债折回消费 TD-204 + TD-205（字段守护括号 place / 原始标识符；测试地板抬到跨平台最小）；详见 `DEV_LOG.md`〈批次 132〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 131 | 2026-12-18 | T-131A T-131B T-131C T-131D | 继续处理 TD-200/201/202/203（routing 跨边 seam / server 行帧 seam / java_float 统一 / 字段守护加固）；详见 `DEV_LOG.md`〈批次 131〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 130 | 2026-12-18 | T-130B T-130A T-130C | 架构审查 3 候选消费（命令表读写效果 / 协议守护 RSU seam / 历史统计模块）；详见 `DEV_LOG.md`〈批次 130〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 129 | 2026-12-18 | T-129A | 技术债折回消费 TD-199（步内车队快照显式传值）；详见 `DEV_LOG.md`〈批次 129〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 128 | 2026-12-18 | T-128A T-128B T-128C T-128D T-128E T-128F T-128G T-128H | 架构审查 6 候选消费（sim chain/motion / 常量归位 / 投放流水线 / 出生 seam / 连接器索引 / 协议命令表单表化）；详见 `DEV_LOG.md`〈批次 128〉与 `devlog/2026-12-tickets-batches140-111.md` |
| — | 2026-12-18 | — | 维护：文档分卷（`CODE_WIKI` §6 / `PROJECT_REFERENCE` 分卷收口）；详见 `devlog/2026-12-tickets-batches140-111.md` |
| — | 2026-12-18 | — | 维护：`/retro` #3–#6 机械守卫与文档治理（`api_surface` 段 / churn `-w` 基线 / `doc_sync` 文本卫生与符号引用）；详见 `devlog/2026-12-tickets-batches140-111.md` |
| 127 | 2026-12-18 | T-127A T-127B T-127C T-127D T-127E | 架构审查 5 候选（attributes seam / 字段守护 / NetworkBuilder / BSM 表 / 去再导出）；详见 `DEV_LOG.md`〈批次 127〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 126 | 2026-12-17 | T-126A T-126B T-126E T-126C T-126D | 技术债折回消费 TD-190..TD-195（5 票 + 1 关闭）；详见 `DEV_LOG.md`〈批次 126〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 125 | 2026-12-17 | — | 架构审查 8 候选按强度顺序逐个消费；详见 `DEV_LOG.md`〈批次 125〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 124 | 2026-12-17 | T-124A | TD-185：性能剩余热点（1 票）；详见 `DEV_LOG.md`〈批次 124〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 123 | 2026-12-17 | T-123A | TD-189：统一 step observer 快照 seam（1 票）；详见 `DEV_LOG.md`〈批次 123〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 122 | 2026-12-17 | T-122A | TD-188：深化 `ServerState` 回合 seam（1 票）；详见 `DEV_LOG.md`〈批次 122〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 121 | 2026-12-17 | T-121A | TD-187：深化内核协议接口（1 票）；详见 `DEV_LOG.md`〈批次 121〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 120 | 2026-12-17 | T-120A | TD-186：深化换道模块（1 票，纯搬移）；详见 `DEV_LOG.md`〈批次 120〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 119 | 2026-12-17 | T-119A | TD-183 第三笔：速度/位移循环 `Vehicle` 克隆消除（1 票，纯性能）；详见 `DEV_LOG.md`〈批次 119〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 118 | 2026-12-17 | T-118A | TD-183 第二笔：`traj_diag` CSV 快速定点格式化（1 票，纯性能）；详见 `DEV_LOG.md`〈批次 118〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 117 | 2026-12-17 | T-117A | TD-183 第一笔：紧凑 `LaneIndex` + 复用排序 ids + 热路径去克隆（1 票，纯性能）；详见 `DEV_LOG.md`〈批次 117〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 116 | 2026-12-17 | T-116A | 消费 TD-184：gate.py 依赖批基线重定（`--full` deps 段恢复可判定，1 票，纯工具修复）；详见 `DEV_LOG.md`〈批次 116〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 115 | 2026-12-17 | T-115A | 性能优化二轮：换道决策路段缓存 + 速度环下标签表化 + veh_stats 去重复克隆（1 票，纯性能）；详见 `DEV_LOG.md`〈批次 115〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 114 | 2026-12-17 | T-114A | 性能优化首轮：分段计时 + BSM 缓存 O(1) 淘汰 + 速度循环去克隆（1 票，纯性能）；详见 `DEV_LOG.md`〈批次 114〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 113 | 2026-12-16 | T-113A | 消费 TD-182：测试侧既存 3 警告（被重复 `#[test]` 吞掉的测试 + 死 helper）；详见 `DEV_LOG.md`〈批次 113〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 112 | 2026-12-16 | T-112A T-112D T-112B T-112C | 技术债候选区 5 条独立核验后消费 4 条 + 复核关闭 1 条（4 票 + 收口，纯行为保持）；详见 `DEV_LOG.md`〈批次 112〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 111 | 2026-12-16 | T-111A T-111B T-111C T-111D T-111E | 技术债折回消费：VslControl 自持 / RsuStatus / 候选集与阈值收敛 / 9 条缺测补漏 / bin 复用 lib（5 票 + 收口，纯重构+测试）；详见 `DEV_LOG.md`〈批次 111〉与 `devlog/2026-12-tickets-batches140-111.md` |
| 110 | 2026-12-16 | T-110A~D | 架构技术债深化：需求投放 / RSU-VSL-BSM / 停驶谓词 / 协议测试 locality（4 票）。提交 d3c174e / 0c7c7e5 / e943f97 / 3d3f53c；详见 `DEV_LOG.md`〈批次 110〉 |
| 109 | 2026-12-15 | T-109A T-109B | legacy 命令语义外移 + 68 条统一登记 + 几何方位角去重（2 票）。提交 2f36bab / 39c8a82（收口 24a3510）；详见 `DEV_LOG.md`〈批次 109〉 |
| 108 | 2026-12-15 | T-108A~C | TD-160 `is_safe_for_target` maxDecel 取源修复 + 开关接线机械校验 + server 两条 socket 回归（3 票）。提交 dbd0421 / 93a20da / a5fcbfb；详见 `DEV_LOG.md`〈批次 108〉 |
| 107 | 2026-12-15 | T-107A~D | TD-156/157/158/159 技术债折回消费（4 票）：三开关 A/B 保持默认关、协议 Low/Info 复核关闭、simplify 清熵、server 日志 helper。提交 b135b5d / 96015b1；详见 `DEV_LOG.md`〈批次 107〉 |
| 105 | 2026-12-15 | T-105A T-105B | XML 属性解析 fail-fast + socket 请求行 10s 总完成期限（2 票）。提交 e309539 / a22ac4d / 3fb11ef / 43b37db；详见 `DEV_LOG.md`〈批次 105〉 |
| 104 | 2026-12-15 | T-104A | 入口说明更新（README + main.rs 顶部）+ `LS_*` 计数单一权威（CODE_WIKI §6 标记，doc_sync 三端互校）。提交 7b310a3；详见 `DEV_LOG.md`〈批次 104〉 |
| 103 | 2026-12-15 | T-103A | 三项技术债候选落账（TD-156 合成网 A/B / TD-157 协议审计 Low-Info 余项 / TD-158 simplify-codebase 清熵）。提交 68d9270；详见 `DEV_LOG.md`〈批次 103〉 |
| 102 | 2026-12-15 | T-102A | #64 第 6 子项：应急车道未建模判「不在范围」（#64 六子项全关）。提交 cfd01b1；详见 `DEV_LOG.md`〈批次 102〉 |
| 101 | 2026-12-15 | T-101A | #64 第 5 子项：投放抽样与换道共流 RNG 方法论记录（无代码改动）。提交 b08afb8；详见 `DEV_LOG.md`〈批次 101〉 |
| 100 | 2026-12-15 | T-100A | #64 第 4 子项：`duration.max(1.0)` 直接修正（`endTime<startTime` 不再造车），G1 不动。提交 13e960f；详见 `DEV_LOG.md`〈批次 100〉 |
| 99 | 2026-12-15 | T-99A | #64 第 3 子项：入口判据新车长硬编码落成默认关开关 `LS_ENTRY_CLEAR_TYPE_LEN`，`LS_*` 38→39，G1 不动。提交 3ec5700；详见 `DEV_LOG.md`〈批次 99〉 |
| 98 | 2026-12-15 | T-98A | #64 第 2 子项：同边多 `carInput` 车型表落成默认关开关 `LS_DEMAND_MERGE_CARINPUT`，`LS_*` 37→38，G1 不动。提交 398645f；详见 `DEV_LOG.md`〈批次 98〉 |
| 97 | 2026-12-14 | T-97A | #64 连接器相位占位：`entry_clear` 新增默认关开关 `LS_ENTRY_CLEAR_EXCLUDE_TRANSFER`（复核保持默认关）。提交 6076b67 / 9ad40ce；详见 `DEV_LOG.md`〈批次 97〉 |
| 96 | 2026-12-14 | T-96A | set* 协议保真落地（NaN/±∞ 接受 + Multiple catch-and-continue + 精确消息），TD-153 部分/TD-155 消费/TD-154 ❌。提交 6ab8c2a；详见 `DEV_LOG.md`〈批次 96〉 |
| 95 | 2026-12-14 | T-95A | 第三轮协议保真审计（`vehicle_api` set* 族 + `result.rs` 输出层），立 TD-153/154/155。提交 62d12a9；详见 `DEV_LOG.md`〈批次 95〉 |
| 94 | 2026-12-14 | T-94A | `runs/` 首次实测清理（删 76 个 / 2.95 GiB，7.70→4.74 GiB / 201 文件；基准与 ≥79 证据保留；坑：根目录提法误保护全部）；G1 未动。详见 `DEV_LOG.md`〈批次 94〉 |
| 93 | 2026-12-14 | T-93A | 协议/门禁面断言有效性抽查：抽 10 个 server/协议与门禁测试逐处注入合理错误实现 ⇒ **10/10 杀死**（阈 ≥8；本批新证 4 条 + 会话内既有红证 6 条，按诚实性分列）。零源码改动、G1 不变；详见 `DEV_LOG.md`〈批次 93〉 |
| 92 | 2026-12-14 | T-92A | 已知差异编号一致性机械门禁（四类注入全红；`doc_standards_check.py` 第 5 项）。详见 `DEV_LOG.md`〈批次 92〉 |
| 91 | 2026-12-14 | T-91A | TD-152 消费：`setRsuSpeedLimit` 校验/广播记账时机/0 km/h 语义（默认 G1 逐字节不变）。提交 37169a0；详见 `DEV_LOG.md`〈批次 91〉 |
| 90 | 2026-12-14 | T-90A | TD-151 消费：RSU/BSM 协议保真（id/游标/truncated + 11 属性集），默认 G1 逐字节不变。提交 7e33ea9；详见 `DEV_LOG.md`〈批次 90〉 |
| 89 | 2026-12-14 | T-89A | 第二轮审计落账：已知差异 #64/#65 + RSU/BSM 三件套立项 TD-151（纯文档，无源码改动、G1 不动）。提交 fbef4f2；详见 `DEV_LOG.md`〈批次 89〉 |
| 88 | 2026-12-14 | T-88A | 保持期改源码语义「只禁加速、允许减速」入默认（`LS_SPAWN_HOLD_FREEZE` 回退）；六项 ✓ 余量全变厚，G1 重冻结。提交 7c95301；详见 `DEV_LOG.md`〈批次 88〉 |
| 87 | 2026-12-14 | T-87A | TD-150 消费：主决策链补接「当前车道关/应急」闸门（协议保真，G1 逐字节不变，TD-150 关闭）。提交 2fb0044；详见 `DEV_LOG.md`〈批次 87〉 |
| 86 | 2026-12-14 | T-86A | 三线对抗审计（速度链/换道/连接器+信号+VSL）：无新立项，登记 #58–#63 + 概率闸门口径订正 + TD-150。提交 a8a73e3；详见 `DEV_LOG.md`〈批次 86〉 |
| 85 | 2026-12-14 | T-85A+T-85B | `gate.py churn` 搬移判据机械化（`--color-moved=blocks`）+ `DEV_LOG` 分卷 543 KB→70 KB（6 份 `devlog/` 归档）。详见 `DEV_LOG.md`〈批次 85〉 |
| 84 | 2026-12-14 | T-84A+T-84B | 断言有效性抽查 10/10；λ 2 位小数保真开关 `LS_DEMAND_LAMBDA_2DP`（默认关，LC 余量 22→7）。详见 `DEV_LOG.md`〈批次 84〉 |
| 83 | 2026-12-14 | T-83A | TD-145 消费：需求对象栈落成 `LS_DEMAND_STACK`（默认关），保真对齐但零验收收益（6/7 不变，`veh` 44.618）；G1 逐字节不变。详见 `DEV_LOG.md`〈批次 83〉 |
| 82 | 2026-12-14 | T-82A | ADR-11 落账：用户拍板「维持 6/8 为终态」，§2.2 终态标注 + TD-146 ❌。提交 b4aa94e；详见 `DEV_LOG.md`〈批次 82〉 |
| 81 | 2026-12-14 | T-81A | `TO-TICKETS` 归档折叠（批次 74…27 共 37 节 → 37 行索引），恢复「完整节 ≤6」自限。详见 `DEV_LOG.md`〈批次 81〉 |

更早批次（第 1–3 轮骨架/协议/首版机理，2026-11-23 至 11-24）细节已并入
`DEV_LOG.md`〈早期轮次〉与 `CODE_WIKI.md`。**注意**：第 1–5 轮发生在建 git 之前
（初始提交 `0fb455f` 之前的成果未入库），故无提交哈希可溯；自 T-001 批次（批次 8）起每票 commit 可溯。

## 交付后复核（待回访）

| 批次 | 交付日期 | 预期结果 / 验收断言 | 回访记录 |
|---|---|---|---|
| 226 | 2026-12-24 | 按 ADR-30 M2b 与 `wiki/vsl.md` 复跑 PHY VSL：下行走 RSU→OBU 传播/判决链；丢包保旧值、10 Hz 离区清出、重进重收、共享上限按 Java 共享开关语义；Ideal G1 不变 | （待回访） |
| 225 | 2026-12-24 | 可按 `benchmarks/wireless/REPORT.md` 复跑 T-998；只改 OBU 功率显著降上行接受率，只改 RSU 功率不改变上行（Rust PHY 逐字节相同）；Java 轨迹不可固定需独立重复 | （待回访） |
| 208 | 2026-12-24 | 核实固定限速排序能否迁移到原版及其他需求曲线 | （待回访） |
| 207 | 2026-12-24 | 复查新工具登记、测试清单增长与一致性自检误报 | （待回访） |
| 206 | 2026-12-24 | 跟踪七份语料稳定性及单回合演示使用情况 | （待回访） |
| 205 | 2026-12-24 | 只改 `tools/gate.py` 的测试地板常量而不改文档时，`doc_sync --check` 报红并点名文件与行号；文档里的数值与常量一致时通过（测试地板守卫已随批次 277 T-1125 退役，本回访项关闭）。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 204 | 2026-12-24 | 打开半径为 `NaN` 的路网时，编辑器不再显示该 RSU 行，与仿真加载的结论一致；有效行在前、`NaN` 行在后时两边都取有效行。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 203 | 2026-12-24 | `CODE_WIKI.md` 两处测试地板叙述与 `tools/gate.py` 常量一致（当时 797 / 7 / 804；测试地板守卫已随批次 277 T-1125 退役）；按 `CODE_WIKI.md` §1 的指针到 `wiki/file-tree.md` 能查到任一源文件的职责，内容与分卷前逐行相同；`doc_sync --check` 的校验面覆盖 `wiki/file-tree.md`。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 202 | 2026-12-24 | `gate.py` 的 `tests` 段只要不是 PASS，就能在 `.scratch/gate/cargo_test.log` 看到完整 `cargo test` 输出，并在结论行直接看到失败用例名与 panic 位置；全绿时不产生文件。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 201 | 2026-12-24 | 程序化注入的同元素重复属性名写盘必被拒且目标文件零字节不动（点名元素与属性名）；`wiki/modules.md` 对 `connector_geom` 的消费者描述与 `nmv_path.rs` 的实际引用一致；编辑器经 `transact` / 拖拽结束 / 画布选线的成功变更在防抖窗口后落盘、失败不落盘，撤销栈步数不变。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 194 | 2026-12-23 | 混排 RSU 只更新或删除最后一条有效行，非机动车输入读写与末行删段行为不变。 | （待回访） |
| 193 | 2026-12-23 | 三族末行删除与旧版一致，路网和独立配时读写兼容，车辆输入报错顺序不变。 | （待回访） |
| 192 | 2026-12-23 | 绿化带点列与断面原串保存重读一致，修改非首行不影响未知节点。 | （待回访） |
| 191 | 2026-12-23 | `queueCounter` + `expectedSpeed` 迁移后：12 场景保存 XML 逐字节 unchanged（迁移前 golden）；两族校验语义保持相反（queue lets-own / expectedSpeed 不豁免）；校验上下文 `ValidateCtx { routes, lanes }` 在 add/update 两侧都生效；删除非首行正确；旧/新 137 场景差分一致。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 190 | 2026-12-23 | 两族写路径改造后，非首行删除的视图与重读结果一致，highM 增删航线后恢复冻结字节。 | （待回访） |
| 189 | 2026-12-23 | TD-250 交付后：含 `&#1;` 等 XML 1.0 非法字符的路网**写盘必被拒且目标文件零字节不动**（点名元素+属性/文本+码位）；文本/CDATA/注释含非法字符在 `from_text` 读侧即拒（无「能打开永远存不了」死锁）；可编辑属性值仍「读侧宽容 + 写侧拒绝」；渲染层 `to_xml`/`encode` 仍无错；6 条变异全杀。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 188 | 2026-12-23 | T-949 阶段 1 交付后：`table_family` 两族读路径行为与迁移前完全等价（golden 7 场景 + highM 保存字节 15,753 B / `7CDFF854…` 可重跑，`include_str!` 冻结副本）；形态错配必须编译失败（`RootLastRow`/`SectionRow` marker）；加第三族只需 1 次 `declare_table_family!` 调用 + 1 处调用点。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 149 | 2026-12-20 | GUI G1 剩余 7 项可用：点击车辆出现检查器与选中高亮；信号面板同时列出静态/帧节点并显示相位时钟；底部事件面板按 epoch 清空并环形保留 200 条；播放时车辆按两帧位移外推平滑移动；右侧实时曲线（egui_plot）显示速度/加速度/均值；中文界面不依赖系统字体（嵌入 Noto Sans SC OFL 子集）；顶栏「打开路网…」可加载新路网（成功 `epoch+1/seq=0/暂停`、失败不改状态）；主库 G1 `447232A8…` / 89,437,420 B 不变。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 148 | 2026-12-20 | GUI G0/G1 首交付：`gui/` crate 可独立构建、打开默认路网、播放/暂停/单步/复位、地图与车辆只读刷新；`--bench 1000` 可复现 `view_frame` p50≈6 µs/p99≈10 µs 与帧 JSON 体积；T-903 拆分后无超 churn 上限；T-905..T-909 接续 G1 剩余/G2/G3/G4/G0-3；默认轨迹 G1 `447232A8…` / 89,437,420 B 不变。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |
| 147 | 2026-12-20 | 消费 TD-221..TD-225 后：view DTO 字段集变更被 `view_dto_field_sets_are_bound_to_network_sources` 拦下（帧侧 9 DTO + 私有字段亦红）；`has_vsl_zone` 只有 `vsl::has_vsl_zone` 一个判据（内核/投影共用）；`SignalStateView` 三运行期字段在 `setPhaseDuration` 后与内核同值、`VIEW_SCHEMA_VERSION = 3` 拒绝旧帧；退化连接器 / 空路网全 0 框 / 非有限点忽略三夹具持续绿；默认轨迹 G1 `447232A8…` / 89,437,420 B 不变。约一周后三问：还在用吗 / 哪里返工了 / 下次改进一处 | （待回访） |

## 交付后复核（历史存档）

> M1–M4 与批次 28 的「约一周后回答三问」清单已整段移入 `devlog/2026-12-tickets-batches140-111.md`（2026-12-20 分卷；无外部引用、结论从未回填，保留仅为可追溯）。
