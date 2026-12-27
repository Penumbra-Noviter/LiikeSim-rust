# `ramp_merging` 第二路网跨引擎验证方案与预注册

- 状态：**已预注册，未运行正式矩阵**（`preregistered-not-run`）
- ADR：[ADR-35](../../reference/adr.md#adr-35)
- 来源：`TECH_DEBT.md` TD-340（复核报告 P2-1）；交接文档 `liikesim-rs-2026-12-27-155627.md`
- 本批边界：只冻结方案、验收标准与机器可读预注册（`ramp_cross_engine/preregistration.json`）。
  不改仿真源码、默认标定、开关、验收带；不实现运行脚本；不运行 Java/Rust 正式矩阵。
- 结论边界：本方案不建立第二路网的七项轨迹验收带，不宣称两引擎数值等价，不用于调参。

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

- `time_step = 0.1 s`；目标时长 `180.1 s`（1801 个仿真步）。
- **无预热**：`start` 后先 `simulationStep` 1 步（t=0.1 s）激活 RSU，再发 `setRsuSpeedLimit`；
  控制起点 `t = 0.1 s`。首个 0.1 s 各臂都按路网默认限速运行，作为固定协议相位保留，不视作处理效应。
- **观测期 `(0.1, 180.1]`**，出口 = road3；6 个 30 s 窗：

| 窗 | 区间 s |
|---:|---|
| 1 | (0.1, 30.1] |
| 2 | (30.1, 60.1] |
| 3 | (60.1, 90.1] |
| 4 | (90.1, 120.1] |
| 5 | (120.1, 150.1] |
| 6 | (150.1, 180.1] |

- 时长依据：最晚投放 t=101 s；按 60 km/h（16.67 m/s）走最长路径（路网路段长 358.72 m，含连接器约 382.41 m）
  约 22–23 s，最晚离网估算约 124 s ⇒ 观测期在注入结束后留 79 s、扣除最慢行程后仍有约 56 s 余量；
  默认无控实测末车 114 s，余量 66 s。
- **截断规则**：期末仍有车辆在网（剩余 > 0）或末车出口落在最后窗边界等价于删失 ⇒ 该单元标记无效，
  不得按已离网均值当结论；若确需延长 T，另起预注册版本并记录已查看的数据，不修改本版后重报。

## 3. 对照臂、需求变体与样本

### 对照臂（固定限速）

| 臂 id | RSU 目标 km/h | 角色 |
|---|---:|---|
| `fixed-108` | 108 | 参考臂 |
| `fixed-90` | 90 | 处理臂 |
| `fixed-60` | 60 | 处理臂 |

不引入反馈/自适应策略（需求只持续约 100 s，30 s 窗口下仅约 6 个决策点，反馈臂判别力不足且不是本票目标）。

### 需求场景

- `d100`（**主分析**）：原路网字节不变，road1=50、road4=30。
- `d75` / `d125`（辅助稳健性）：仅按 `(volume * pct + 50) // 100` 改两条 `carInput.volume`，其余 XML 字段与字节不变：

| demand | road1 volume | road4 volume | 说明 |
|---|---:|---:|---|
| d100 | 50 | 30 | 主分析；原字节 |
| d75 | 38 | 23 | 辅助 |
| d125 | 63 | 38 | 辅助 |

- 缩放纯度由生成器保证并记录派生网络 SHA256；`d100` 必须逐字节等于 canonical 文件（若实现为全 100 时返回原字节）。
- 生成的路网变体只存运行输出目录，不写入 `networks/`（该目录只保留两份 canonical 主路网）。

### 样本量与种子

- 3 需求 × 3 限速 = **9 个单元**。
- **Rust**（`target/release/liikesim-rs.exe`）：每单元 `LS_SEED ∈ {default, 7, 17}` 各 1 次，`LS_DEMAND_SEED=default`
  （3 个交互种子样本；确定性模型不把同一输入的重复运行当独立样本）。
- **Java**（`simapp-socket.jar`，独立 JVM/独立工作目录/独立端口变体）：每单元 9 次独立重复（`r1`–`r9`），
  `sim_seed=uncontrolled`、`sim_seed_controlled=false`；不与 Rust 种子配对。
- 总计：Rust 27 次 + Java 81 次 = **108 次计划运行**（外加 Rust `default` 种子在 `d100 × fixed-108`
  的 1 次确定性复跑检查；不计入统计样本）。
- 运行前记录并固定：exe、jar、网络文件 SHA256；任何二进制变化视为新版本，不得混入同一矩阵。
- 操作约定：Java 新 JVM 首次 `start` 的已知失败（`开启仿真失败：null`）允许重试一次并留痕；仍失败 ⇒ 无效。
  每步检查仿真时间单调递增、`getEdgeIdList` 非空（防原版换道 NPE 静默重置）；未完成/重置样本不入统计。

## 4. 指标与跨引擎比较规则

### 4.1 指标定义

- **主指标** `mean_network_edge_travel_time_s`（越低越好）：
  对观测期内 road1/2/3/4 分别查询 `getSingleEdgeInfo(edge, ["timeExitVehicleTravelTimeList"])`，
  将四个路段在该期报告的行程时长求和，再除以 road3 出口车数（即每辆离网车的路段行程时间之和均值）。
  连接器时间不入该指标；两引擎用同一协议查询，口径对称。若两引擎返回的键/字段不可用，按门禁判无效，
  不得静默改用其他指标替代。
- **辅助指标**：
  - `zone_mean_speed_ms`：控制区内非连接器车辆的车时加权平均速度（每 1.0 s 采样一次；控制区谓词见 §1）。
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

任一条不满足 ⇒ 本轮判定 `invalid`（定位后按**完全相同**的预注册输入补跑；保留失败记录；
若发现设计错误则另起版本并记录已查看数据，不得本版内改口径重报）。

1. **G1 输入指纹**：canonical 网络文件字节/解码哈希与 §1 一致；`d75`/`d125` 派生网络只改两条 volume 且哈希记录；
   两引擎每个单元使用的网络字节完全相同；exe/jar SHA256 运行前记录并全局一致。
2. **G2 完备性**：9 单元齐全；Rust 每单元 3 个种子各 1 次；Java 每单元 9 次独立重复；无缺项、无重复、
   无额外未预注册臂；每次进程退出码 0（Java 首启重试恰有一次留痕且第二次成功）。
3. **G3 时序与重置**：控制起点 `t=0.1 s`；总时长 180.1 s；6 个 30 s 窗边界精确匹配；
   每步 `simulationStep` 成功；`getSimulationTime` 单调；`getEdgeIdList` 采样非空；无重置/重启。
4. **G4 守恒与清空**：每单元每次运行中，
   `exits(road1) + exits(road4) = exits(road2) = exits(road3) = N > 0`；
   观测期各窗出口之和等于期末逐路段查询的累计窗口总量；期末在网车辆数 = 0；末次出口时刻 < 180.1 s；
   所有时长与计数有限、非负（时长 > 0）；
   `exit_count_road3` 与期末在网数不满足时该单元无效。
5. **G5 控制可观测**：每次 `setRsuSpeedLimit(RSU_1, limit)` 返回成功（不接受错误串替代成功）；
   每引擎每需求下控制区均速满足 `V_zone(fixed-60) < V_zone(fixed-108)`（严格小于，且两臂均有非零控制区样本）。
   任一不满足 ⇒ 不能把限速无效果误当等价，判 `invalid`。
6. **G6 指标可用**：四路段的 `timeExitVehicleTravelTimeList` 在两引擎均可读取且结构一致（非空/可解析）；
   主/辅指标有限；不得以次要指标静默替代主指标；如协议字段行为与预期不符，停止并修订设计。
7. **G7 Rust 确定性**：`d100 × fixed-108` 的 `default` 种子复跑 1 次，主/辅指标与首跑逐位一致
   （或按固定容差 0 比较）；失败判 `invalid`。Java 不做重现性要求（其随机源不可控）。
8. **G8 判据前置**：所有门禁在打开结果前已冻结为本文件与 JSON；运行后不得修改预注册文件；
   绝对误差不设阈值、不进入判定。

## 6. 预注册判定规则（分支穷尽）

先执行 §5 门禁；任何一条失败 ⇒ 总体 `invalid`，以下分支不执行。

否则对每个需求 `d ∈ {d100, d75, d125}` 按 §4.2 得到三对限速关系的 `match/conflict/unresolved`：

| 需求级排序分类 | 条件（无任一 `conflict` 时） |
|---|---|
| `rank_conflict` | 任一三对关系为 `conflict` |
| `rank_full_match` | 三对关系全部为 `match`（两引擎三档总排序完全一致） |
| `rank_partial_match` | 非 conflict，且至少一对为 `match` |
| `rank_undetermined` | 非 conflict，且三对全部 `unresolved` |

方向级（只用 `(108,90)`、`(108,60)` 两对）同理分类为 `direction_conflict` / `direction_full_match` /
`direction_partial_match` / `direction_undetermined`，逐需求报告并在全需求汇总。

**总体判定**（按序命中即停）：

| 顺序 | 条件 | 判定 | 含义 |
|---:|---|---|---|
| 1 | 任一 §5 门禁失败 | `invalid` | 数据/控制不可用，不得作结论 |
| 2 | 任一需求任一关系 `conflict` | `conflict` | 两引擎方向或排序存在已分辨的相反结论 |
| 3 | 三个需求均为 `direction_full_match` 且 `rank_full_match` | `supported` | 仅表示三档方向与排序在两引擎一致；不表示数值等价或精度达标 |
| 4 | 无 conflict 且至少一对关系 `match` | `partial` | 部分方向/排序一致，其余证据不足 |
| 5 | 其余（无 conflict 且没有任何 `match`） | `inconclusive` | 证据不足 |

- `supported` 的结论范围只覆盖本方案的三档固定限速、三档需求和默认引擎参数；不外推到反馈策略、
  其它路网、动态控制或真实道路安全。
- 若出现 `conflict` / `partial` / `inconclusive`：如实记录并列为已知差异/后续研究输入；
  **不重调参数**（包括 `min_gap_extra`、`entry_gap_extra`、`ZIP_APPROACH_ZONE`、`adjustSpeed` 等）。
  调参必须另立 ADR 并由用户授权。
- 报告必须同时给出所有单元的绝对误差（AE/Δ/相对 AE）、方向/排序分类、原始样本统计与门禁结果；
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
