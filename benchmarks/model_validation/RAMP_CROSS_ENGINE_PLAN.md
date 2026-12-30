# `ramp_merging` 第二路网跨引擎验证方案与预注册

- 状态：**已预注册，未运行正式矩阵**（`preregistered-not-run`）
- ADR：[ADR-35](../../reference/adr-25-39.md#adr-35)
- 来源：`TECH_DEBT.md` TD-340（复核报告 P2-1）；交接文档 `liikesim-rs-2026-12-27-155627.md`
- 本批边界：只冻结方案、验收标准与机器可读预注册（`ramp_cross_engine/preregistration.json`）。
  不改仿真源码、默认标定、开关、验收带；不实现运行脚本；不运行 Java/Rust 正式矩阵。
- 结论边界：本方案不建立第二路网的七项轨迹验收带，不宣称两引擎数值等价，不用于调参。
- **V0.4.0 修订（2026-12-27，T-1139 / ADR-37）**：本文件 v1 保持为已冻结的设计基线（`preregistration.json` 未改）；V0.4.0 的 profile 通用化、指标三分级、低/临界/高场景与截断规则见 §9 与 [路线图](../../research/v040-cross-network-experiment-roadmap-2026-12-27.md)。正式矩阵运行前由 T-1142 产出**预注册 v2**并冻结，v2 覆盖本文件与 JSON 中相应条目，v1 保留历史。

## 1. 网络与需求事实（预检复核）

| 项 | 值 |
|---|---|
| canonical 文件 | `networks/ramp_merging_into_the_road_network.xml`（base64 包装，15732 B） |
| 文件 SHA256 | `0fd3859a0bbdabd83477a4ba82b8cbbcbc98caf4292b0d517bdb1be652474bff` |
| 解码 XML SHA256 | `c797a8832b0d7359343ca0eb07ae20c95270f814857ce1903989a3575b248c87` |
| 拓扑 | 4 路段 / 11 车道 / 2 节点 / 4 信号 / 0 采集点 / 2 需求输入 / 1 RSU |
| 需求 | road1（主线）volume 50、road4（匝道）volume 30，均 start 0 / end 100；静态路径均指向 road3（volume 100） |
| 车型 | 唯一车型 `家用小轿车`（id 3，`maxSpeed=33.33`，`length=5.0`，`minGap=2.5`，`tau=2.0`） |
| RSU | `RSU_1`，位置 `[3005.75, 1982.35]`，半径 500 m，启用 |
| 默认无控复测 | `traj_diag` 3600 s：69 辆车，首车 3.0 s，末车 114.0 s（本机 release 二进制复测） |

路段与连接器：

| road | 车道数 | 长度 m | 节点 | 角色 |
|---|---:|---:|---|---|
| 1 | 3 | 150.64 | 0→1 | 主线输入 |
| 4 | 1 | 150.38 | 0→1 | 匝道输入 |
| 2 | 4 | 100.24 | 1→2 | 合流段；lane4 `acceleration="true"` |
| 3 | 3 | 107.84 | 2→0 | **出口**（不是 road4；road4 是入口） |

- 连接器：road1 lane1–3 → road2 lane1–3；road4 lane1 → road2 lane4；road2 lane1–3 → road3 lane1–3；road2 lane4 → road3 lane3。
- 需求语义（`src/sim/demand.rs`）：`duration = end - start + 1 = 101`，`λ = volume / 101`，分桶键为
  `start+1 ..= end+1`，即实际投放发生在整数秒 1–101。默认无控轨迹中 69 辆车已全部离网。

### RSU 控制范围

- **500 m 半径不是 VSL 控制区**：半径只用于通信/观测圆。
- VSL 控制区按源码规则（`wiki/vsl.md` §5、`vsl_zone_edges` / `build_vsl_zone`）：带加速车道的路段整幅
  + 汇入该路段的连接器上游 100 m 延伸。
- 本路网加速车道是 road2 lane4 ⇒ 控制区 = **road2 全段**（`pos ∈ [0, 100.24]`）
  + **road1 末 100 m**（`pos ≥ 150.64 − 100 = 50.64`）
  + **road4 末 100 m**（`pos ≥ 150.38 − 100 = 50.38`）。
- 限速写入按车型共享的 `VehicleType.maxSpeed`，只压自由流分支；跟驰分支走构造时 `maxSpeedCopy`
  （`wiki/vsl.md` §5）。本路网只有一种车型，因此任一车 apply/clear 都作用于同车型全局上限。
- 观测/辅助指标排除连接器样本（`isTransfer=true`），避免两侧连接器 `edge/pos` 约定相反的口径差（`AGENTS.md` §3.4）。

## 2. 有效观测窗口、出口与起控协议

沿用 `benchmarks/vsl/plan_defaults.json` 的 highM 模板会出错：180 s 预热把 0–100 s 全部需求排除在控制期外，
出口 4 是入口匝道而非出口，3600 s 总时长与需求长度不匹配；故本方案单独定义 profile，不改 highM 契约。

- `time_step = 0.1 s`；目标时长 `180.1 s`（1801 个 0.1 s tick：`tick k` 对应 `t = k × 0.1 s`）。
- **无预热**：`start` 后先 `simulationStep` 1 步（tick 1，t=0.1 s）激活 RSU，再发 `setRsuSpeedLimit`；
  控制起点为 tick 1 / t=0.1 s。首个 0.1 s 各臂都按路网默认限速运行，作为固定协议相位保留，不视作处理效应。
- **观测期 `(0.1, 180.1]` = tick 2..1801（含端点 180.1）**，出口 = road3；6 个 30 s 窗按 tick 边界唯一划分：

| 窗 | 区间 s | tick（含首尾） |
|---:|---|---|
| 1 | (0.1, 30.1] | 2..301 |
| 2 | (30.1, 60.1] | 302..601 |
| 3 | (60.1, 90.1] | 602..901 |
| 4 | (90.1, 120.1] | 902..1201 |
| 5 | (120.1, 150.1] | 1202..1501 |
| 6 | (150.1, 180.1] | 1502..1801 |

- 边界判定以 tick 整数（`round(t / 0.1)`）比较，不以浮点相等；`getSimulationTime` 返回的时间须与 tick 网格一致（容差 1e-5 s）。
- 时长依据：最晚投放 t=101 s；按 60 km/h（16.67 m/s）走最长路径（路网路段长 358.72 m，含连接器约 382.41 m）
  约 22–23 s，最晚离网估算约 124 s ⇒ 观测期在注入结束后留 79 s、扣除最慢行程后仍有约 56 s 余量；
  默认无控实测末车 114 s，余量 66 s。
- **截断规则**：期末（tick 1801 / 180.1 s）仍有车辆在网（剩余 > 0）⇒ 删失，该单元标记无效，
  不得按已离网均值当结论；出口发生在 tick ≤1801（含 180.1 s）且期末空网属于有效观测，不额外要求
  `last_exit < 180.1`。若确需延长 T，另起预注册版本并记录已查看的数据，不修改本版后重报。

## 3. 对照臂、需求变体与样本

### 对照臂（固定限速）

| 臂 id | RSU 目标 km/h | 角色 |
|---|---:|---|
| `fixed-108` | 108 | 参考臂 |
| `fixed-90` | 90 | 处理臂 |
| `fixed-60` | 60 | 处理臂 |

不引入反馈/自适应策略（需求只持续约 100 s，30 s 窗口下仅约 6 个决策点，反馈臂判别力不足且不是本票目标）。

### 需求场景

- `d100`（**主分析**）：canonical 包装文件字节不变（base64 包装；两引擎输入统一传这同一份包装文件字节，Rust 与原版 Java 均已实测可读该包装文件），road1=50、road4=30；解码 XML 哈希用于语义核对。
- `d75` / `d125`（辅助稳健性）：仅按 `(volume * pct + 50) // 100` 改两条 `carInput.volume`，其余 XML 字段与字节不变。
  生成方式：解码 canonical 包装文件 → 只按字节替换两条 `carInput.volume` → 重新 base64 编码；同时记录包装文件与解码 XML 的 SHA256。`d100` 不重新编码，直接使用 canonical 包装字节。

| demand | road1 volume | road4 volume | 说明 |
|---|---:|---:|---|
| d100 | 50 | 30 | 主分析；canonical 包装字节 |
| d75 | 38 | 23 | 辅助 |
| d125 | 63 | 38 | 辅助 |

- 生成的路网变体只存运行输出目录，不写入 `networks/`（该目录只保留两份 canonical 主路网）。

### 样本量与种子

- 3 需求 × 3 限速 = **9 个单元**。
- **Rust**（`target/release/liikesim-rs.exe`）：每单元 `LS_SEED ∈ {default, 7, 17}` 各 1 次，`LS_DEMAND_SEED=default`，其余 `LS_*` 不设置
  （3 个交互种子样本；确定性模型不把同一输入的重复运行当独立样本）。
- **Java**（`simapp-socket.jar`，独立 JVM/独立工作目录/端口变体）：每单元 9 次独立重复（`r1`–`r9`），
  `sim_seed=uncontrolled`、`sim_seed_controlled=false`；不与 Rust 种子配对。
- 总计：Rust 27 次 + Java 81 次 = **108 次计划运行**（外加 G7 在 `d100 × fixed-108` 的 Rust `default` 种子 1 次复跑；
  复跑不计入 n=3、不触发 G2 重复判据）。
- 运行前记录并固定：exe、原 jar、各端口变体 jar、网络包装/解码 SHA256；任何二进制变化视为新版本，不得混入同一矩阵。
- Java 端口变体：若并行运行，允许复用 `tools/make_port_variants.py` 由原 `simapp-socket.jar` 生成端口变体
  （只改 AppLauncher 端口常量，`verify` 通过）；每个端口固定同一变体 jar，其 SHA256 与端口映射运行前登记，原 jar SHA 不变。
- 操作约定：每个新 JVM 第一次 `start` 若返回 `开启仿真失败：null`，允许重试**恰 1 次**并记录首次失败与重试；
  第二次仍失败或退出码非 0 ⇒ 该次运行无效。每步检查仿真时间按 tick 单调递增、`getEdgeIdList` 采样非空
  （防原版换道 NPE 静默重置）。
- 失败记录与补跑规则：任何一次未完成、时间不单调、`getEdgeIdList` 为空、退出码非 0、目标设置失败或触发 G3/G4 的运行
  ⇒ 该次运行判无效并保留失败记录；若同一单元需要重跑，必须按**同一预注册输入重跑整个单元**
  （Rust 该单元 3 个种子、Java 该单元 9 次新独立重复），旧失败记录标 `superseded`；
  不得只删除单次样本后把剩余样本继续计作 n=9。报告记录重跑次数、原因与旧/新记录 ID。

### 已知跨引擎输入口径差异（冻结，不调参）

- 需求强度 λ：原版 `Init.java:341-342` 用 `CommonUtils.divideTwoDecimal(volume, duration)`（两位小数）；
  本实现默认 `LS_DEMAND_LAMBDA_2DP` 关，走精确 `volume/101`（`src/sim/demand.rs`）。
  本预注册保持 Rust 默认（不设该开关）并把该差异列为已知输入生成差异：d100 期望约 0.50/0.30 vs 0.4950/0.2970 辆/秒，
  101 s 期望差约 0.5/0.3 辆，相对 Java 独立重复波动与方向/排序判定不构成控制变量；报告须记录每臂实际出口/样本数。
  若正式结果出现与该差异相关的异常，只作记录，不据此调参。

## 4. 指标与跨引擎比较规则

### 4.1 指标定义

- **主指标** `mean_network_edge_travel_time_s`（越低越好）：
  对观测期内 road1/2/3/4 分别查询 `getSingleEdgeInfo(edge, ["timeExitVehicleTravelTimeList"])`，
  将四个路段在该期报告的行程时长求和，再除以 road3 出口车数（即每辆离网车的路段行程时间之和均值）。
  连接器时间不入该指标；两引擎用同一协议查询，口径对称。若两引擎返回的键/字段不可用，按门禁判无效，
  不得静默改用其他指标替代。
- **辅助指标**：
  - `zone_mean_speed_ms`：唯一公式与采样网格如下。采样时刻 `t_k = 0.1 + 1.0 × k`（`k = 1..180`，即 1.1, 2.1, …, 180.1 s；共 180 个采样时刻，均属于观测期 tick 11..1801）；每次调用
    `getAllVehiclesInfo(attributes=["edgeId", "speed", "position", "isTransfer"])`；排除 `isTransfer=true`；控制区谓词为
    `edge==2`（任意 pos）或 `edge==1` 且 `50.64 ≤ pos ≤ 150.64` 或 `edge==4` 且 `50.38 ≤ pos ≤ 150.38`（闭区间）；
    速度取 `speed` 字段。定义
    `V_zone = (Σ_{k=1..180} Σ_{v ∈ zone(t_k)} speed(v,t_k)) / (Σ_{k=1..180} |zone(t_k)|)`。
    采样为等间隔 1.0 s 瞬时网格，等价于该网格上的车时加权均值；分母为 0 时该运行指标不可用。
  - `exit_count_road3`：观测期 road3 出口车数（守恒/截断护栏）。
  - 每窗出口数、每单元总出口、`last_exit_time_s`、期末在网车辆数、`d100` 下 `zone_mean_speed_ms(60)` 相对 `(108)` 的变化。
  - 所有指标同时报告引擎内均值、范围/区间与逐次原始值摘要（原始运行记录留本机，不入库）。

### 4.2 绝对误差与方向

对每个单元 `(demand, arm)`：

- `rust_mean` = 3 个 Rust 种子指标均值；同时报告 min/max。
- `java_mean` = 9 次独立重复指标均值，附样本标准差与 95% t 区间（df=8）。
- **绝对误差**：`AE = |rust_mean − java_mean|`；同时报告有符号差 `Δ = rust_mean − java_mean`
  （符号约定：正 = Rust 高于 Java）与相对绝对误差 `100 × AE / java_mean`（仅当 `java_mean > 0`）。
- 绝对误差**只做描述性报告**，不进入通过/不通过判定；不因为误差大而调参。

引擎内相对参考臂（108）的效果与两两比较：

- 对每对限速 `{v1, v2}`（含 `(108,90)`、`(108,60)`、`(90,60)`）计算主指标差
  `diff = M(v1) − M(v2)`（按引擎内均值；负值表示 v1 更快）。
- **Rust 关系判定**：对每个种子 s 计算配对差 `diff_s = M_s(v1) − M_s(v2)`；仅当 3 个 `diff_s` 严格同号时
  判定方向（`v1_faster` 若全 <0，`v2_faster` 若全 >0），否则 `undetermined`。
- **Java 关系判定**：对两组各 9 次独立重复做主指标差的双样本 Welch 95% t 区间（Welch–Satterthwaite 自由度）；
  区间不含 0 时判定方向（<0 ⇒ v1 更快，>0 ⇒ v2 更快），否则 `undetermined`。
  若两组方差均为 0：均值不等时按符号判定，均值相等时判 `undetermined`。
- 每对关系跨引擎分类：
  - `match`：两侧均 resolved 且方向相同；
  - `conflict`：两侧均 resolved 且方向相反；
  - `unresolved`：其余情况（至少一侧 `undetermined`）。
- 方向关系指 `(108,90)` 与 `(108,60)` 两对；排序关系使用全部三对；两者都按需求分别报告。
  同时定义次要指标 `zone_mean_speed_ms` 的同构方向关系（仅描述，不参与总体判定；速度越高越好）。

## 5. 数据与控制可观测性门禁（硬门槛）

门禁作用域：G1、G6、G8 为全局；G2–G5、G7 按运行/需求生效。**主需求 d100** 任一运行或需求级门禁失败 ⇒
总体 `invalid`；辅助需求 `d75`/`d125` 全部门禁通过则进入有效需求集 `D_valid`，若失败则该需求记 `demand_invalid`
并从总体判定中排除（逐项报告原因，不连带否决 d100）。任何失败运行保留失败记录；需要补跑时按 §3
「失败记录与补跑规则」重跑**整个受影响单元**，不得只删单次样本；若发现设计错误另起版本并记录已查看数据，
不得本版内改口径重报。

1. **G1 输入指纹**：canonical 包装文件字节 SHA256 `0fd3859a…bff` 与解码 XML SHA256 `c797a883…8c87` 与 §1 一致；
   `d100` 输入逐字节等于 canonical 包装文件（两引擎均实测可读包装文件：Rust `serve` 与原版 Java `start`）；
   `d75`/`d125` 派生网络按 §3 生成且仅两条 volume 不同，包装/解码哈希均记录；两引擎每单元传入字节完全相同；
   exe、原 jar、端口变体 jar 的 SHA256 运行前记录固定，变体仅允许 AppLauncher 端口常量差异且 `verify` 通过。
2. **G2 完备性**：9 单元齐全；每个有效单元 Rust 3 个种子各 1 次 + Java 9 次独立重复（不含 G7 复跑）；
   无缺项、无额外未预注册臂；每次进程退出码 0；每个新 JVM 首次 `start` 最多重试 1 次并记录首次失败
   （第二次必须成功；重试不改变 n）。
3. **G3 时序与重置**：控制起点 tick 1 / t=0.1 s；总长 tick 1801 / 180.1 s；6 个窗按 tick 边界
   `2..301 / 302..601 / 602..901 / 902..1201 / 1202..1501 / 1502..1801` 精确匹配；
   每步 `simulationStep` 成功；`getSimulationTime` 与 tick 网格一致（容差 1e-5 s）且单调；`getEdgeIdList` 采样非空；无重置/重启。
4. **G4 守恒与清空**：每单元每次有效运行中，
   `exits(road1) + exits(road4) = exits(road2) = exits(road3) = N > 0`；
   各窗出口之和等于期末逐路段查询的累计总量；期末（tick 1801）在网车辆数 = 0；
   末次出口 tick ≤ 1801（180.1 s 出口归属第 6 窗，属有效观测）；所有时长与计数有限、非负且时长 > 0。
5. **G5 控制可观测**：每次 `setRsuSpeedLimit(RSU_1, limit)` 返回成功（不接受错误串替代成功）；
   对每个有效需求，每引擎均满足 `V_zone(fixed-60) < V_zone(fixed-108)`（严格小于，且两臂控制区样本数 > 0）。
   d100 不满足 ⇒ 总体 `invalid`；d75/d125 不满足 ⇒ 该需求 `demand_invalid` 并排除。
6. **G6 指标可用**：四路段的 `timeExitVehicleTravelTimeList` 在两引擎均可读取且结构一致（可解析）；
   主/辅指标有限；不得以次要指标静默替代主指标；协议字段行为与预期不符时停止并修订设计。
7. **G7 Rust 确定性**：`d100 × fixed-108` 的 `default` 种子复跑 1 次（总运行 2 次：首跑 + 1 次复跑；复跑不计入 n=3），
   主/辅指标与首跑逐位一致（零容差）；失败 ⇒ 总体 `invalid`。Java 无重现性要求（随机源不可控）。
8. **G8 判据前置**：门禁与规则在打开结果前冻结为本文件与 JSON；运行后不得修改预注册文件；
   绝对误差不设阈值、不进入判定。

## 6. 预注册判定规则（分支穷尽）

先执行 §5：若全局门禁或主需求 `d100` 任一失败 ⇒ 总体 `invalid`，以下分支不执行。
辅助需求失败记 `demand_invalid`；有效需求集 `D_valid = {d100} ∪ {d ∈ {d75,d125} 且全部门禁通过者}`。
以下分支只在 `D_valid` 上执行，报告须列出被排除需求及原因。

对每个需求 `d ∈ D_valid` 按 §4.2 得到三对限速关系的 `match/conflict/unresolved`：

| 需求级排序分类 | 条件（互斥，按 conflict → full → partial → undetermined 判定） |
|---|---|
| `rank_conflict` | 三对关系中任一为 `conflict` |
| `rank_full_match` | 无 conflict 且三对关系全部为 `match`（两引擎三档总排序完全一致） |
| `rank_partial_match` | 无 conflict 且恰有 1 或 2 对为 `match` |
| `rank_undetermined` | 无 conflict 且三对全部为 `unresolved` |

方向级（只用 `(108,90)`、`(108,60)` 两对）互斥分类为
`direction_conflict`（任一 conflict）→ `direction_full_match`（无 conflict 且两对都 match）→
`direction_partial_match`（无 conflict 且恰有一对 match）→ `direction_undetermined`（无 conflict 且零对 match），
逐需求报告并在有效需求上汇总。

**总体判定**（按序命中即停）：

| 顺序 | 条件 | 判定 | 含义 |
|---:|---|---|---|
| 1 | 全局门禁或主需求 d100 任一门禁失败 | `invalid` | 数据/控制不可用，不得作结论 |
| 2 | `D_valid` 中任一需求任一关系 `conflict` | `conflict` | 两引擎方向或排序存在已分辨的相反结论 |
| 3 | `D_valid` 中每个需求均为 `direction_full_match` 且 `rank_full_match` | `supported` | 仅表示有效需求上的三档方向与排序在两引擎一致；不表示数值等价或精度达标 |
| 4 | 无 conflict 且 `D_valid` 中至少一对关系 `match` | `partial` | 部分方向/排序一致，其余证据不足 |
| 5 | 其余（无 conflict 且 `D_valid` 中没有任何 `match`） | `inconclusive` | 证据不足 |

- `supported` 的结论范围只覆盖本方案的三档固定限速、`D_valid` 需求（含 d100）和默认引擎参数；不外推到反馈策略、
  其它路网、动态控制或真实道路安全；辅助需求被排除时须在报告中显著标注。
- 若出现 `conflict` / `partial` / `inconclusive`：如实记录并列为已知差异/后续研究输入；
  **不重调参数**（包括 `min_gap_extra`、`entry_gap_extra`、`ZIP_APPROACH_ZONE`、`adjustSpeed` 等）。
  调参必须另立 ADR 并由用户授权。
- 报告必须同时给出所有有效单元及被排除需求的绝对误差（AE/Δ/相对 AE）、方向/排序分类、原始样本统计与门禁结果；
  不得只报总判定。

## 7. 可分发小示例（后续实现票的设计，不在本批实现）

- 位置：`benchmarks/model_validation/ramp_merging_example/`（后续票创建）。
- 目标：在干净 checkout 上只用 Python 标准库 + 仓库路网 + 已构建 Rust 服务（或外部 Java jar）
  跑通最小单臂固定限速示例；**只证明可运行性，不冒充真实校准/精度验证**。
- 最小行为：`start` → 1 步激活 → `setRsuSpeedLimit(RSU_1, 108 或 --limit)` → 跑到 180.1 s；
  输出 JSON 摘要：引擎/限速/出口数（road3）/守恒布尔/主指标/区均速/末次出口/剩余车辆/哈希；
  默认不写仓库文件（显式 `--out` 才落盘）；缺失路网/服务起不来/未清空时非零退出。
- 后续验收：Rust 默认种子两次运行摘要一致；Java（提供 jar 时）可跑通并满足守恒门禁；
  README 明示「runnability only, not calibration」；不进入正式矩阵统计，不替代 §6 判定。

## 8. 不做与边界

- 不改 `src/`、GUI、默认标定、`LS_*` 开关、G1、七项验收带、`Cargo.toml`/`Cargo.lock`。
- 不修改 highM 的 `benchmarks/vsl/plan_defaults.json`、预注册文件或 highM 结果。
- 本批不实现驱动/示例、不跑任何 Java 或正式 Rust 矩阵；任何正式运行需后续授权/立项。
- 本文件与 `ramp_cross_engine/preregistration.json` 是同一预注册的文档/机器可读两面；数字不一致时以
  `preregistration.json` 为机器判据、本文件为说明，先修订再运行。
- 本方案不建立第二路网的七项轨迹验收带，不声称与原版等价，不用于标定。

## 9. V0.4.0 通用化修订（ADR-37，预注册 v2 范围；v1 仍为基线）

V0.4.0 在**不改本文件 v1 已冻结核心参数与 `preregistration.json`** 的前提下，扩展实验通用层与指标契约；执行工单见 `TO-TICKETS.md` T-1140–T-1145，实现方案见 [V0.4.0 路线图](../../research/v040-cross-network-experiment-roadmap-2026-12-27.md)。本条只列对 v1 的增量与冲突处理，v2 文件冻结后以 v2 为准：

1. **配置解耦**：新建 `benchmarks/experiments/` 的 `NetworkProfile` + `ExperimentProfile`，独立表达每张路网的入口、出口、预热/起控、时长、窗口、RSU 控制区与采样参数；ramp 值从本预注册读取/校验，不另抄一份数字；highM 旧工具链与 `plan_defaults.json` 不迁移、不改动。
2. **直连协议观测**：新驱动使用 Python 标准库 + `tools/orig_socket_traj.py::SocketSim` 直连 Rust/Java，统一 0.1 s 采样；不使用 highM 训练客户端；Java 首启失败重试一次/哨兵/临时 CWD/端口变体沿用既有约束。
3. **指标三分级**：
   - **主判定（跨引擎）**：注入量、出口量、车辆守恒、平均在网车辆数、车时加权平均速度、旅行时间（沿用本文件 §4.1 主指标，采样首末行程仅辅助）、期末清空/截断；
   - **采样代理（辅助，不单独裁决）**：排队长度（共同采样算法，Rust 内部 `queue_stat` 不可比）、停车事件（0.1 s 采样速度阈值）、换道（同 edge 相邻采样 laneId 变化）、VSL 实际影响范围（目标成功 + 几何控制区 + 区内样本/均速/超限占比；RSU 半径不是控制区）；
   - **Rust-only 诊断（不进跨引擎差值表）**：`deferred_total`/入口等待、内部队列、`lc_start_*` 换道计数、`vsl_trace` latch。
4. **需求变体与截断**：低/临界/高需求按 profile 只改两条 `carInput.volume` 生成派生字节（不改 canonical）；临界档由与正式结果隔离的 Rust-only 开发预研按预注册规则确定并冻结。每个变体须在 v2 冻结 `max_s` 与 `end_policy`：能清空则保留 §5 G4 `remaining=0`；若高需求拥堵导致期末未清空，v2 必须显式允许截断并以未完成车账本计（守恒仍校验），不得沿用 v1「一律空网」判定。
5. **v2 冻结与不调参**：T-1142 产出带版本号/修订日志/指标公式/门禁/判定规则的预注册 v2，正式运行前记录哈希；运行后不改 v2，不用正式跨引擎结果反选临界档，不据结果调默认标定。highM 的 G1、`benchmarks/vsl` 与 `Cargo.*` 零 diff 不变。
