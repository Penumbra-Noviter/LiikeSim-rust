# V0.4.0 跨路网验证与实验通用化路线图（2026-12-27）

- 基线：`a64da47`（2026-12-27，批次 285 收尾）
- 状态：规划已冻结；执行工单 T-1140–T-1145 已录入 `TO-TICKETS.md` 活跃表（T-1139 为本规划票）
- 关联决策：[ADR-35](../reference/adr-25-39.md#adr-35)（ramp_merging 预注册设计）、[ADR-37](../reference/adr-25-39.md#adr-37)（V0.4.0 通用实验基座与指标契约）
- 输入：用户 V0.4.0 方案与顺序；`benchmarks/model_validation/RAMP_CROSS_ENGINE_PLAN.md`、`benchmarks/model_validation/ramp_cross_engine/preregistration.json`、`research/LiikeSim-rs-复核报告.md` P2-1/P2-3

## 0. 结论与边界

用户方案方向正确，作为下一阶段主线。执行前修正四点：

1. TD-340 设计阶段已完成（T-1137 / ADR-35），不再重做；V0.4.0 建在其上，正式矩阵前由 T-1142 产出预注册 v2。
2. highM 的 `benchmarks/vsl` 工具链写死 highM 模板/时序/出口/训练客户端；必须新建通用层，不改 highM 契约。
3. 用户指标中只有一部分是协议可跨引擎观测的；其余按采样代理或 Rust-only 诊断分级，不混入跨引擎差值结论。
4. ADR-35 的「期末空网」门禁与高需求拥堵场景冲突；T-1142 必须在正式运行前冻结每场景的时长与截断规则。

硬边界：不改 `src/`、GUI、默认标定、`LS_*`、验收带、`Cargo.toml`/`Cargo.lock`；highM G1 逐字节不变；不据结果调参；不声称数值等价或 7 项带。

## 1. 现状与关键风险

- **已有**：ADR-35 + `benchmarks/model_validation/ramp_merging` 方案与预注册 v1；`tools/model_validation.py` 的 120 s 可复现检查；highM 的 `benchmarks/vsl/` 预注册实验工具链（仅 highM）。
- **硬编码清单（不能直接复用）**：
  - `benchmarks/vsl/plan_contract.py`：`template=highM`、timing 固定 180/30/3600/出口 4；
  - `benchmarks/vsl/sweep.py`：6 条 `carInput.volume` 固定顺序；
  - `benchmarks/vsl/cross_engine.py`：训练客户端 fixed 参数按 highM 形状；
  - `benchmarks/vsl/compare_engines.py`：114 窗、edge4、highM 字段名；
  - `examples/trip_observe.rs`：默认 preheat=180/max=3600/edge=4，origin 写死 edge5 或 (edge2,lane3)。
- **协议可观测边界**：`getAllVehiclesInfo` / `getSingleEdgeInfo` 等是共同面；`queue_stat`、`deferred_total`、`SimStats` 换道/停驶计数、VSL `latched` 仅 Rust 内部，或 Java 无对应读面。

## 2. 实现架构（新包，不碰 highM 路径）

新建 `benchmarks/experiments/`（实验平台代码，不改 `benchmarks/vsl/` 旧链）：

| 模块 | 职责 |
|---|---|
| `profile.py` | `NetworkProfile`/`ExperimentProfile` schema 与校验；按 `network_id` 加载；ramp 读取 `benchmarks/model_validation/ramp_cross_engine/preregistration.json`（v2 由 T-1142 冻结，v1 为设计基线） |
| `demand.py` | base64 包装解码、按 profile 只替换 `carInput.volume`、重编码；校验/记录 wrapper+decoded SHA256；全 100 返回原字节 |
| `protocol.py` | 封装/复用 `tools/orig_socket_traj.py::SocketSim`；统一协议调用、超时、错误处理 |
| `server.py` | Rust `serve` 与 Java jar 生命周期；Java 新 JVM 首次 `start` 失败重试恰一次并留痕；`getEdgeIdList` 哨兵；端口变体 jar；临时 CWD |
| `observer.py` | 直连协议最小驱动：`start → 1 步激活 → setRsuSpeedLimit → 0.1 s 采样 → 窗口/任务落盘`；不依赖训练客户端 |
| `metrics.py` | 纯函数：守恒/车秒/均速/行程/采样队列/停车/换道/VSL 区影响/AE/方向/排序输入 |
| `analysis.py` | G1–G8 门禁、`invalid/conflict/supported/partial/inconclusive` 分支、逐需求有效集 `D_valid` |
| `report.py` | Markdown + JSON/CSV 报告；可比/不可比字段清单、指纹、失败/重跑记录 |
| `cli.py` | 唯一入口：`smoke`（快速，Rust）/`formal`（全矩阵，可恢复） |

**Profile 字段（每张路网独立）**：

| 维度 | 字段 | ramp_merging 值 |
|---|---|---|
| 网络 | `net_path`、`sha256_wrapper`、`sha256_decoded` | canonical 文件 / 解码哈希 |
| 入口 | `entry_roads`、`car_inputs`（road/start/end/volume） | road1(50)、road4(30)，0–100 |
| 出口 | `exit_road`、`observe_edges` | exit road3；观测 1/2/3/4 |
| 时段 | `time_step`、`activation_steps`、`control_start_s`、`max_s`、`window_s` | 0.1 / 1 / 0.1 s / 180.1 s / 30 s（无预热） |
| RSU | `rsu_id`、`rsu_radius`、`control_zone`（whole roads + upstream tail） | RSU_1，500 m；road2 全段 + road1/4 末 100 m |
| 观察 | `sample_dt`、`stop_threshold_ms`、`queue_definition`、`connector_filter` | 0.1 s；`isTransfer=true` 排除 |
| 实验 | `arms`、`repeats`、`demand_variants`、`censoring_policy` | 108/90/60；Java 9 / Rust 3 种子；v2 冻结 |

highM 旧路径不迁移：`benchmarks/vsl/plan_defaults.json`、`cross_engine.py` 保持冻结；新包只支持新 profile（ramp 起），后续新路网按同 schema 扩展。

## 3. 指标契约（分级）

| 用户指标 | 类别 | 跨引擎定义/来源 | 说明 |
|---|---|---|---|
| 车辆注入量/出口量/守恒 | 主判定 | 0.1 s `getAllVehiclesInfo` 采样唯一 ID + `getSingleEdgeInfo(timeExitVehicleTravelTimeList)`；`entered+present_start=exits+present_end` | 需求 λ 口径差异需记录实际注入数；不要求两引擎注入数完全相同 |
| 平均在网车辆数 | 主判定 | `vehicle_seconds / 观测时长`（采样计数/行程账本） | 统一控制期 tick |
| 平均速度 | 主判定 | 非连接器车辆车时加权均值（全网/控制区/路段分层） | 排除 `isTransfer`；协议 `speed` |
| 旅行时间 | 主判定 | 沿用 ADR-35 主指标（四路 `timeExitVehicleTravelTimeList` 之和 ÷ road3 出口数）；采样首末时刻行程作辅助 | 采样相位有 ±0.1 s 偏差，不能作主指标 |
| 排队长度 | 辅助代理 | 双方同一算法从 `getAllVehiclesInfo` 计算（停止车辆样本/位置排序；阈值在 profile 冻结） | Rust 内部 `queue_stat` 不跨引擎；不参与主判定 |
| 入口等待时间 | Rust-only 诊断 | Java 无 deferred 读面、到达时刻不可控 | 不进入跨引擎差值表；报告中单独标注 |
| 停车事件 | 辅助代理 | 0.1 s 采样 `speed < 0.1 m/s` 的进入/持续事件（双方同一实现） | 与训练程序 1 s 停车统计不同，报告写明 |
| 换道情况 | 辅助代理 | 同 edge 相邻采样 `laneId` 变化计数 | 漏短时/连接器换道；不等于 Rust `lc_start_*` |
| 限速实际影响范围 | 主/辅观测 | `setRsuSpeedLimit` 成功 + 几何控制区（非 RSU 圆）+ 区内样本数/均速/超限占比（按车道） | Java 无 `latched`；内部 apply/clear 仅 Rust 诊断 |

指标分级与门禁：主判定指标进入最终分类；辅助代理只报告；Rust-only 诊断不进入跨引擎分布比较。不得用主指标外的字段静默替代主指标。

## 4. 场景与预注册 v2 规则

- 变体生成只改 profile 指定 `carInput.volume`，不改 canonical `networks/`；输出运行目录并记录 wrapper/decoded 哈希。
- 低/临界/高三档名必须操作化：T-1142 先以固定网格做 **Rust-only 开发预研**（默认参数、不读 Java 结果），按预注册规则选出低/临界/高需求（记录容量/队列/速度判据），再冻结 v2；不得用正式跨引擎结果反选。
- 时长与截断：每需求变体冻结 `max_s` 与 `end_policy`。优先验证「末车清空」；若拥堵场景无法清空，必须显式允许截断并在指标中用未完成车账本（守恒仍校验），不再套用 ADR-35 的 `remaining=0` 硬门。
- v2 必须写版本号与修订日志、种子/重复/指标公式/门禁/判定规则；运行前记录哈希；正式运行后不改。ADR-35 预注册 v1 保留为历史基线，不覆盖。

## 5. 工单拆分（执行票 T-1140–T-1145）

| 票 | 标题 | 依赖 | 主要文件/交付 | 验收要点 |
|---|---|---|---|---|
| T-1140 | 通用实验 profile 与指标契约 | T-1139 | `benchmarks/experiments/{profile,demand}.py`、`tests/test_experiment_profile.py`、ADR-37 落地 | ramp/highM 边界校验；缺入口/出口/控制区/时序不可运行；缩放/哈希/全 100 字节保持；pure tests |
| T-1141 | 直连协议观察器与运行记录 | T-1140 | `benchmarks/experiments/{protocol,server,observer}.py`、`tests/test_experiment_observer.py` | fake socket 单测；Rust `d100×108` 真实 smoke；Java 首启重试/哨兵/端口变体；不写仓库根 |
| T-1142 | 低/临界/高需求场景与预注册 v2 | T-1140,T-1141 | `benchmarks/model_validation/ramp_cross_engine/` 场景定义、预注册 v2、开发预研记录、测试 | 派生网络哈希/卷值可复算；临界规则与正式结果隔离；时长/截断规则冻结；不在运行时改 v2 |
| T-1143 | 跨引擎指标分析、门禁与报告判定器 | T-1141 | `benchmarks/experiments/{metrics,analysis,report}.py`、`tests/test_experiment_analysis.py` | 纯函数/合成 fixture 覆盖缺失/重复/NaN/零方差/冲突/截断/守恒失败；分类分支穷尽；含可比/不可比清单 |
| T-1144 | 一条命令入口与可复现报告 | T-1141,T-1142,T-1143 | `benchmarks/experiments/cli.py`、README/wiki 更新、测试 | `--mode smoke|formal`、拒绝覆盖、断点续跑、失败保留；smoke 一条命令产出报告；不把 formal 塞进 gate |
| T-1145 | 正式矩阵运行与报告定稿 | T-1142,T-1143,T-1144；需用户明确授权运行 | 运行报告、`benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT.md`（或同域报告）、文档归档 | Java n=9/Rust 3 种子全单元完整或失败留痕；哈希/门禁/判定全留证；不改默认标定 |

实现顺序：T-1140 → T-1141 → T-1142/T-1143（可并行，共享 schema 需先冻结）→ T-1144 → T-1145。T-1145 前必须完成一次 smoke 与一次 Java 单单元冒烟；正式矩阵执行时间与并行度在 T-1144 报告预算中确定。

## 6. 阶段退出条件

1. 独立 profile 可驱动 ramp smoke 与 formal 规划，不携带 highM 硬编码；`benchmarks/vsl` 与 highM G1 不变。
2. 每个指标有类别（主判定/采样代理/Rust-only）与统一公式；报告显式列可比/不可比字段。
3. 正式运行前输入（网络/派生变体/臂/种子/时长/采样/预注册 v2）冻结并记录哈希；临界选择不用正式跨引擎结果。
4. 正式矩阵全单元完整或失败记录按约定重跑；守恒、截断/清空规则、门禁全部满足。
5. 报告给出每单元绝对误差、响应方向、排序判定与原始样本统计；不声称数值等价/7 项带。
6. 不改默认标定、空 `LS_*` 新增、`Cargo.*` 零 diff；highM G1 指纹/字节数不变；`gate --full` 15/15 通过。

## 7. 测试与运行预算

- 单元：profile 校验、demand 变换/哈希、指标纯函数、分类边界、报告格式、失败/重试策略；不依赖外部 jar 的全跑。
- 运行态：Rust smoke 真实起服；Java 单单元冒烟（本机有 jar 时，不进入 CI 必跑）。
- 预算：Java 9 需求/速度单元 ×9 重复 + Rust 9×3 = 108 次计划运行；180.1 s 仿真单次 Java 估约百秒级，需并行端口变体与断点续跑；不得以墙钟作为交通指标。
- 门禁：既有 `gate --full` 不跑 formal；新增测试由 `tests` 段自动发现；每票保持四受保护源码与 `Cargo.*` 哈希。
