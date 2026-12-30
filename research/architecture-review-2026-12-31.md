# 全库架构审查（批次 351，2026-12-31）

> 基线 `0d4b512`（工作树干净）。用户指令：审校全库架构、给出优化候选、按强度顺序逐个优化直到清空（全自动）。
> 本文件是**审查工件**（候选全集 + 处置 + 拒绝理由 + 数量闭合），供 `plan-tickets` 建票与事后复核。
> 施工记录见 `DEV_LOG.md` 批次 351；工单见 `TO-TICKETS.md`。

## 0. 方法与口径

- 三路只读勘察（Rust 核心/协议、GUI crate、Python 实验基础设施）+ 主会话逐条核实（每条候选读实现、必要时跑最小反例）。
- 使用 `codebase-design` 词汇：模块、接口表面、深度、seam、适配器、杠杆、locality；对每个候选做删除测试。
- 已先剔除批次 350（T-1242–T-1249）消费过的方向，以及其记录的放弃项（三份冻结 VSL 驱动、`network_edit` ADR-20 阶段 5、GUI typed IO、gate 段表单源、协议 `ProtocolContract`、`signal` 裸表读面）。
- 冻结面（本批候选一律不碰）：`runs/*/inputs.json` 记录的源文件指纹（`analysis.py`、`observer.py`、`profiles.py`、`sweep.py`、`run_contract.py`、`schedule_contract.py`、`vsl_coverage.py`、`server.py`、`hidden_desktop.py`、`protocol.py` 与各 `run.py`）、`tools/gate.py` 现有判据。

## 1. 候选全集与处置（20 项）

强度：**强** = 有可达的错误路径或跨模块不变式重复；**中** = 有证据、影响可维护性；**弱** = 边界清晰但影响小。

| # | 候选 | 强度 | 处置 | 票 |
|---|---|---|---|---|
| R1 | 路段引用面清单在表族声明、Block 报告、Cascade 删除三处各维护一份 | 强 | 已交付 | T-1254 |
| R2 | `result_stats` 停驶判定绕过 `halt::is_halted`（f64 内联比较） | 强 | 已交付 | T-1251 |
| R3 | 连接器路径/分支/控制点几何三套 owner（编辑器 / 运行时视图 / NMV） | 中 | **拒绝**（理由见 §2.1） | — |
| R4 | `VEHICLE_STAT_ATTRS` 白名单与投影分离，投影 `_` 兜底成加速度 | 中 | 已交付 | T-1256 |
| R5 | NMV 四属性在运行时校验、协议层再投影一次（`_ => continue` 静默丢键） | 中 | 已交付 | T-1257 |
| R6 | 车道 XML `allow`/`disallow` 默认值无运行时 owner，接口文档声称 XML 是默认来源 | 中 | **拒绝**（理由见 §2.2） | — |
| R7 | `int_list` 同名五份、两种接受面（饱和/严格） | 弱 | **拒绝**（理由见 §2.3） | — |
| G1 | 加载事务无请求标识：任意 `Static` 确认 pending（含 Reset、连续加载 A→B） | 强 | 已交付 | T-1250 |
| G2 | attempt 历史两个真相源：live 事件与文件推断；`Cancelled` 不落盘；`progress.jsonl` 三处解析 | 强 | 已交付 | T-1253 |
| G3 | `road_editor` 保存/打开收口四份近似序列；`restore_from` 复位清单已漂移 | 中 | 已交付 | T-1259 |
| G4 | GUI 原子写盘三份实现，失败清理已不一致 | 中 | 已交付 | T-1258 |
| G5 | 最近文件列表策略三份实现，上限与 trim 已漂移 | 弱 | 已交付（收窄） | T-1263 |
| G6 | `valid_demand_seed` 与 `scenario::valid_seed` 同一语法两份 | 弱 | 已交付 | T-1264 |
| P1 | 七份 `synthetic/*/check.py` 是同一份加载/校验器的复制 | 强 | 已交付 | T-1252 |
| P2 | G7 复跑 `record.json` 的 `run_id` 与任务 id 冲突 | 中 | **拒绝**（理由见 §2.4） | — |
| P3 | `profile.load_profile` 绕过预注册冻结锚点，默认路径另写一份 | 中 | 已交付 | T-1255 |
| P4 | G1–G8 scope/判定顺序在运行时无消费者，代码另存一份 | 中 | **拒绝**（理由见 §2.5） | — |
| P5 | Java/JAR 路径解析三套实现，preflight 提示与实际解析不一致 | 中 | 已交付 | T-1262 |
| P6 | 派生指标 `zone_mean_speed_ms` 不在 `metric_contract`，元数据在 metrics/report 各一份 | 中 | 已交付 | T-1260 |
| P7 | `benchmarks/vsl/analyze.py` 绕过 `task_record.read_task` 直接解析 `task.json` | 弱 | **拒绝**（理由见 §2.6） | — |

**数量闭合**：20 = 14 张票 + 6 项拒绝（T-1261 经 plan-tickets 重裁后不立项）。

## 2. 拒绝理由（可复核）

### 2.1 R3 连接器几何三套 owner

- 证据：`src/geom.rs`（中心线方向 + `acos` + 采样弧长，运行时 `Connector.length` 与视图折线）、`src/connector_geom.rs`（边界点向量 + `atan2` + 解析弧长，编辑器写回）、`src/nmv_path.rs`（边界点向量 + 圆拟合，NMV 运动）。
- 删除测试：删任一份都不是「复杂度集中」，而是把一套数学搬进另一个模块；三处各自锚定不同源码事实（0.01° 直线 vs 24.37° 曲线），合并会改写运行时长度或编辑器写回值。
- 结论：需要独立预注册的几何口径研究（三条路径分别对拍、明确 XML shape 与运行时 path 的输入源），不是单 commit 的深化；本批不做。

### 2.2 R6 车道 `allow`/`disallow`

- 证据：`LaneInfo` 不解析这两个属性；`lane_state.rs` 与 `lane_api.rs` 文档称「无记录 ⇒ XML 默认」，实现是 `None => Vec::new()`；GUI 编辑器可编辑并保存这两个属性。
- 删除测试：删掉 `lane_api` 的空数组兜底只会藏错；真正的修复要么让仿真消费 XML 限行（改变选道/注入语义），要么把文档改为「不消费」并登记已知差异。两者都需要源码仲裁与行为决策，超出架构深化范围。
- 结论：不立项；如要推进，另立「XML 限行语义」研究与 ADR。

### 2.3 R7 `int_list` 五份

- 证据：`proto_util.rs` 公共 + `lane_api`/`vehicle_api`（严格）与 `road_api`/`signal_api`（饱和）私有副本。
- 既有裁决：TD-104 判定「三组语义有意不合并」，两套接受面都是源码事实。
- 删除测试：合并会把两种接受面压成一种；改名为 `java_int_list`/`exact_int_list` 只是消除同名歧义，属命名与注释问题，5 文件改动无行为收益。按「最小充分」不立项。

### 2.4 P2 G7 复跑记录身份

- 证据：`formal.py` 任务 id 带 `-repro`；`observer._run_id` 无 `rerun` 参数；`execution.finalize_attempt` 发现既有 `record.json` 时直接返回。
- 反证：`research/highm-replay-investigation-2026-12-30.md` 的复跑来源契约允许以「相邻 `task.json` 的 `run_id` 以 `-repro` 结尾」标注；`record.run_id` 是观察器运行身份，与任务 id 有意分层；当前无消费方按 `record.run_id` 去重。
- 结论：拒绝。改写既有证据文件的 `run_id` 会改变证据语义，收益未证；如未来出现按记录身份联结的需求，再按新契约开票。

### 2.5 P4 G1–G8 判定顺序守卫

- 证据：`analysis.py` 硬编码 scope 表、门禁顺序、ranking/direction 互斥与 verdict 顺序；预注册数据同样声明这些内容但无运行时消费者。
- 约束：`analysis.py` 被 `runs/flow1169/inputs.json` 等冻结，不能改成数据驱动。
- 删除测试：新增 `decision_contract.py` 只能把顺序期望从 `analysis.py` 复制到检查器（复杂度搬家），且当前无「自定义预注册乱序仍通过」的实测失败案例。
- 结论：按 `DOCUMENTATION_STANDARDS` §2.7（新检查器须先有实测失败案例并经批准）不立项。

### 2.6 P7 `analyze.py` 走 `task_record.read_task`

- 证据：`benchmarks/vsl/analyze.py` 的 `task.json` 分支手工取 `status`/`validation`/`config`；`task_record.read_task` 是共享加载器。
- 删除测试不成立：两者共享的只有 `json.loads` 与两行状态判断；`analyze` 真正做的事是「计划描述 ↔ 记录 `config`」的交叉校验，`validate_task` 不能承担。删任一侧都不会让复杂度集中，只是把 schema 校验**加**到一个历史驱动上。
- 无实测失败案例：runner 经 `write_task_atomic` 写出的记录必过 schema；本机 46 份归档 `task.json` 实测 46/46 通过 `read_task`。收紧后反而改变历史目录「invalid 可达面」，收益未证；4 处手写最小夹具需全部重写，纯测试成本。
- 结论：不立项。残余（手工改坏的记录被聚合为 valid）仅手改可达；**触发条件**：一旦观察到该假绿，按 bug 修（行级 invalid），不按重构修。

## 3. 已交付票与证据

| 票 | 范围 | 关键证据 |
|---|---|---|
| T-1250 | GUI 加载请求身份：`SimCommand::LoadNetwork { request }`、`StaticOrigin::{Initial,Reset,Load}`、`LoadFailed` | 连续加载 A→B 各自结算；Reset 的 Static 不再误确认；取消等待不回滚但如实切网 |
| T-1251 | `result_stats` 停驶/恢复移动改用 `halt::is_halted` / 新增 `is_moving` | 收窄后恰为 0.1 的车速两处口径一致；新增边界测试 |
| T-1252 | `synthetic/contract.py` 统一七版加载/校验；各 `check.py` 只留数据与判定 | 七版 `--check` 全过；新增「不得重新内联」源码守卫；研究包清单更新 |
| T-1253 | attempt 历史单次扫描 + `cancelled.marker` | 取消后历史显示「已取消」；续跑清除标记；`progress.jsonl` 只解析一次 |
| T-1254 | `ROUTE_REF_SURFACES` 单表驱动计数/级联/硬引用 | 新增测试锁「与表族 `ctx: [routes]` 同集合」；删除行为不变 |
| T-1255 | `load_profile` 走 `verify_prereg_anchor`，默认路径复用 `PREREGISTRATION_REL` | 篡改已登记预注册经该入口也被拒；未登记 id 不误伤 |
| T-1256 | 统计属性「名字 + 投影」同表 | 四个互异值锁逐项映射 |
| T-1257 | `NMV_INFO_ATTRS` / `NmvInfo::project` 单一投影 | 运行时白名单与协议层共用；逐项映射测试 |
| T-1258 | `editor_persist::write_atomic` 统一三处原子写 | 成功/失败均不留 `.tmp` |
| T-1259 | `commit_saved` / `finish_save` / `reset_ui_after_install` 单点收口 | 恢复与打开共用复位清单；删重复 `reset_drags` |
| T-1260 | `zone_mean_speed_ms` 进 `metric_contract`（secondary/derived_from/`{obs_end}` 模板） | `contract_formula` 单一渲染；运行记录与报告同类别；v3 网格 2401 断言绿 |
| T-1262 | `execution.java_path/jar_path` 单一 owner；preflight/cross_engine 委托 | 四层优先级测试 + 跨模块同一函数断言；`vsl_coverage` 冻结文件保留兼容别名 |
| T-1263 | `prefs::push_recent/normalize_recent` 单一策略；三处 8 常量合一 | record→save→load 恒等；seed 与 normalize 同判据 |
| T-1264 | `scenario::valid_seed` 唯一语法；删除 `valid_demand_seed` | 边界表（`0`/前导零/20 位/非 ASCII） |
| 复核修复 | T-1253 标记优先级、T-1254 三元组守卫、T-1258 rename 失败清理、T-1259 拖拽槽断言 | `933925e`；Triple 守卫经变异（outer 改错）实测变红 |

## 4. 重裁结果

`plan-tickets` 对 5 张待裁票的结论：T-1260 保留（收口要求 `contract_formula` 单一渲染）、T-1262 保留、T-1263 保留但收窄到 `prefs`、T-1264 保留、**T-1261 砍掉**（理由见 §2.6）。全部保留项已交付；无剩余待裁票。

## 5. 流程事故记录

本批前 10 票**先实现后补票**：主会话未按 `project-kickoff` 读取 references（preflight / plan-tickets / wave-execution / review-and-build），未先落盘候选与工单即开始施工。根因与改正在 `DEV_LOG.md` 批次 351 的「流程复核」节；工件顺序规则见同节。
