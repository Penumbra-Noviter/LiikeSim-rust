# 决策记录（ADR 摘要）（`PROJECT_REFERENCE.md` §6 分卷）

> 自 `PROJECT_REFERENCE.md` §6 分卷（2026-12-18，按文档单体体量阈值分卷）；ADR-1–ADR-12 编号与标题不变，索引在 `PROJECT_REFERENCE.md` §6。

## 6. 决策记录（ADR 摘要）

### ADR-1：为什么 `min_gap_extra` 是标定项而非源码常量

- **不可变事实**：源码 `minGap=2.5`；原版实测平衡间距 ≈ `2v+5`；两者不自洽。
- **习得惯例**：以为"照抄 XML 就是忠实"。理由消失（实测对不上）后必须重估。
- **选择**：加 5 m 标定余量，并在代码注释与文档中**显式标注它是偏离项**，而非伪装成源码事实。
- **影响**：宏观量对上，但"同密度下更稀"的基本图差异被这条余量部分掩盖——这是后续多轮
  排查的起点（见 `DEV_LOG.md` 第 6/7 轮）。

### ADR-2：为什么保留已被证伪的 `adjustSpeed` 复刻

- **不可变事实**：源码里 `adjustSpeed` 零调用点（两次独立核实）。
- **冲突**：忠实源码 ⇒ 关掉它；但关掉后 ramp/merge 护栏立刻崩（ramp 11.07 反而更接近原版，
  却把 halting/stops/LC 推出带）。
- **选择**：保留为默认开启，**明确记为"非源码事实的标定补偿"**，并给 `LS_NO_MANDATORY_SLOW` 开关。
- **影响**：换取 5/8；代价是它压住了匝道速度，成为"为什么匝道比原版慢"的直接变量。

### ADR-3：为什么诊断计数器优先于继续调参

- **背景**：第 5/6 轮连续两轮把残差归因到"密度/车道分布"，都靠间接推理。
- **选择**：第 7 轮改加 8 个换道计数器，用比值（12.7 万 vs 1.98 万）直接推翻上一轮主线。
- **影响**：定位成本从"再跑一轮扫描"降到"跑一次 traj_diag"。
  **后续凡是"哪一层在卡"的问题，先设计计数器。**

### ADR-4：为什么文档采用完整档（CODE_WIKI + doc_sync）

- **触发**：README 一度承载 1000+ 行、混合了介绍/接口/约束/标定/逐轮过程/工单。
- **选择**：按 AGENTS.md §3.6 升到完整档——README 只做简明介绍与导航，
  技术权威源独立成 `CODE_WIKI.md`，项目事实/决策进 `PROJECT_REFERENCE.md`，
  逐轮过程进 `DEV_LOG.md`，待办进 `TO-TICKETS.md`/`TECH_DEBT.md`；
  机械标记（行数/测试数/开关数/工具数）由 `scripts/doc_sync.py` 校验。
- **影响**：README 从 1000+ 行降到 ~120 行；机械漂移可自动发现；
  叙述防漂移仍靠文件级引用校验 + review。

### ADR-5：为什么 `LS_SEED` 只接管 `Simulator.rng`（不动 `obstacle_rng` / demand-seed）（T-003，2026-12-09）

- **不可变事实**：仓库有**三条相互独立**的 64-bit LCG（`Simulator.rng` / `Simulator.obstacle_rng` / `DemandSource.rng`），
  各自独立推进；默认路径的逐字节确定性是冻结基线（G1）。
- **可选方案**：① 固定值（无环境变量）；② 全量可配置（三个 rng 都接管）；③ **方案 B —— 仅 `LS_SEED` 接管 `Simulator.rng`**。
- **选择**：方案 B。理由：① `Simulator.rng` 是换道随机性（`lc_rand` / 初始意图等）的唯一源，
  接管它就能做运行间分布 / 随机性敏感度回归 / 故障种子归档；②
  `obstacle_rng` 与 demand-seed 派生是**另外的独立性维度**，牵入会让「一次接管 = 一个受控变量」变含糊；③
  方案 B 保持 G1 冻结（未设 / 非法值均落回旧硬编码常量 `0x5DEE_CE66_D0F1_1234` ⇒ 默认轨迹逐字节不变）。
- **影响**：默认路径零变化（`gate.py --full` g1 段背书）；`LS_*` 26→27（用户批准）；
  接管 `obstacle_rng` / demand-seed 若将来要做，属**独立决策**（不变量明确保留）。

### ADR-6：标定哲学——把「压密度」的职责从跟驰空间余量移出去（2026-12-13，**用户已批准两段式 + 预授权 1 个 `LS_*`**）

- **触发**：批次 57 证明「边内速度低 1.1–2.0 m/s」的 0.67 m/s/步来自 `min_gap_extra = 5.0`，
  而 `LS_MIN_GAP_EXTRA=0`（源码忠实）**七项全面恶化**。完整 ADR 见
  `.scratch/batch58-calibration/ADR-001-calibration-philosophy.md`（本机工作区，非可移植证据链）。
- **不可变事实**：跟驰公式与原版一致（批次 48/54/56 三重证明，原版一步残差中位与 p90 = 0.000）；
  速度链 ①–⑧ + 停稳覆写只压 **0.103 m/s**（批次 57 的 `chain_*` 计数，G1 逐字节背书）。
- **习得惯例被重估**：「`min_gap_extra = 5.0` 是维持 halting 的必要代价」—— 它同时压住速度，
  且连自己的目标都没达成（halting 仍 0.131 > 0.13）。
- **定量支点**（Little 定律，同窗口同口径 `W = L/λ`）：原版 **67.0 s**、默认 **76.4 s**、
  `extra=0` **115.2 s**（且 `extra=0` 的注入率反而略降 0.602→0.594 ⇒ **密度暴涨不是流入造成的**）。
  ⇒ 真实缺口是**停留时间/吞吐**，`min_gap_extra` 是把该缺陷藏进 `veh` 带内的**补偿控制**。
- **选择**：**两段式**。第一段只读把 115 s 的停留分解到「入口等待 / 路段行驶 / 合流等待 / 连接器」
  四段（预注册：某段 ≥60% 总差 ⇒ 第二段只针对该段；最大段 <40% ⇒ 判无法支撑、退回结账）；
  第二段条件式实施「投放侧/该段默认关闭开关 + A/B」，判负同样退回结账。
- **影响**：把「速度 vs 密度」从单旋钮解耦成两个可独立观测的对象；**下行风险为零**
  （即使判无法支撑，结果与「保留标定结账」相同，7 项维持 3/7）。
  **用户已预授权第二段可能新增的 1 个 `LS_*`（30 → 31）**；真正新增时仍需在 `AGENTS.md` §4 第 7 条登记。
- **第一段结果（T-58A，2026-12-13，只读探针 `tools/dwell_decomp.py`）**：三列（每车秒，原版/默认/`extra=0`）
  入口 **16.27/19.57/30.07**、路段 **28.47/30.51/44.72**、合流 **2.51/2.33/3.52**、连接器 **5.42/5.13/8.53**；
  合计 52.67/57.54/86.84，与逐车 `last−first`（52.57/57.44/86.74）严格闭合（差 = `dt`）。
  `extra=0` − 原版的**总差 +34.17 s** 里 **`travel` 47.55%**、`entry` 40.40%、`connector` 9.08%、`merge` 2.96%
  （W 口径 47.94 / 39.84 / 9.15 / 3.07，同构）⇒ **未达 ≥60% 启动线**，也不在 <40% 档。
  ⇒ **第二段不启动**（ADR-6 的启动条件是「给出单一主因段」），两段式在第一段终止；
  **默认 `min_gap_extra = 5.0` 保持不动，验收 7 项维持 3/7**。⚠ 预注册的 60%/40% 两阈值**不穷尽值域**
  （实测落在 40–60% 未覆盖区）——已记入 `DEV_LOG.md`〈批次 58〉，下次预注册须写成穷尽式。
  **顺带口径校正**：`W = L/λ` 不是平均停留时间（λ 只数 edge1 到达、L 含匝道车、两者窗口不同源），
  见 `wiki/data-formats.md` §8.8。完整分解表、六口径稳健性与 Falsify 见 `DEV_LOG.md`〈批次 58〉。
  **后续（批次 59，既有开关 2×2）**：`(LS_MIN_GAP_EXTRA, LS_ZIP_GAP)` 四格最佳仍 **3/7**；
  源码等价 zipper（净 7.5 m）把 ramp/merge/inject 与每车停留拉平到原版（**52.28 s vs 52.57**），
  但 `stop_events` **18 vs 493**、`veh` **43.25 vs 48.65** ⇒ 剩余缺口转为「**入口吞吐 + 合流停走形态**」
  （TD-137），既有开关空间结账。详见 `DEV_LOG.md`〈批次 59〉。

### ADR-7：TD-139 的仪器顺序——先「轨迹侧缺口持续性」，再「原版在线探针」（2026-12-14，**用户已批准开 ADR 并跑在线探针**）

- **触发**：批次 62（T-62A）判 **J1**：进场时对侧连接器被占的比例两侧几乎相同（58.1% vs 61.9%，
  `r_occ` 0.939），但**给定被占**时停驶率 **5.3% vs 46.3%**（`r_cond` 0.113）。
  同时用源码对照**排除**了「余量不够严」：原版连接器内净要求 **12.5 m**（`VehicleFollower:156`
  的 `gap − 5.0` 是源码事实 + `minGap 2.5`），我们 **14.5 m**（`entry_gap_extra 2.0`，因为连接器车
  `pos < 0 < entry_zone`）——**更严 2 m 却少停 4.6×**。
- **不可变事实**：
  1. 跟驰公式两侧一致（批次 48/54/56 三重证明，原版一步残差中位与 p90 = 0.000）；
  2. 合流调用的原文与位置口径已知（`VehicleFollower:151-158`：排序 → `followSpeed(…, gap − 5.0, …)`
     → `setNextSpeed(min(nextSpeed))`）；
  3. 官方 socket 协议**不暴露** `gap2pred` / `predSpeed` / zip 调用结果（`README.md` 第 5 轮 5.7）
     ⇒ 要拿内部路径只能插桩；
  4. 本 ADR **不解锁任何 `LS_*`**、不改 `src/**`（批次 63 仍是只读票）。
- **习得惯例被重估**：「轨迹侧已经用完，只能上 jar」——**不成立**。轨迹里 **zip 缺口是逐帧可算的**
  （两侧同一式子，批次 61 已验证到毫秒级对拍）。批次 61/62 把 jar 当唯一入口，是因为当时问的是
  「**谁**在约束」；现在问的是「**缺口持续多久**」，这一问离线能答。
- **可选方案**：
  1. 只做代码侧（读链 + 加诊断计数）：成本最低，但静态推断回答不了「对侧车是不是一直慢」，
     而加计数就要改 `src`（需另开实现票）；
  2. 只做在线探针：直接给内部 `nextSpeed`，但 jar 起停规程繁琐（首次 `start` 必失败需重试、
     类遮蔽要解包 ~380 MB 并用 JDK21 编 Java8 类），而且**跑不出反事实**（只能观测原版自身）；
  3. **两段式**：① 轨迹侧「缺口持续性」判据（零成本、可判 Go/No-go）→ ② 按①的结论**裁剪探针字段**
     再上 jar。
- **选择**：**方案 3，两段都做**，顺序固定——先出轨迹侧判据，再由判据决定探针只记哪些字段。
  理由：探针字段设计如果脱离判据，会退化成「把所有字段都打出来再看」（本项目 `[GB]` 探针
  在 2026-11-25 已经吃过一次：触发条件写在 `speed<0.3`，只能看到已经停下来的车）。
- **预注册判据（先落盘再测量）**：对「**进场即负缺口**」的 episode（两侧同一口径），取其后
  `N = 12` 帧（1.2 s）的 zip 缺口序列，定义 `persistence` = 从进场帧起**连续为负**的帧数。
  - **K1（对侧/队列动态主导）**：ORIG 的 `persistence ≥ 3` 占比 **≥ 50%** 且 AP0 **< 20%**
    ⇒ 缺口在「**对侧车是否一直慢**」（即 peer 自身的队列处境），代码侧下一步只需查
    「为什么我们的 peer 不慢」；在线探针只记 zip 调用是否被施加 + 返回是否 ≈ `vmin`。
  - **K2（规则不绑定主导）**：两侧 `persistence` 的 ≥3 帧占比差 **≤ 15 个百分点**
    ⇒ 缺口在「**我们的规则没把速度压下去**」（`vmin = speed − emergencyDecel·dt` 地板、
    `x < 0.1 ⇒ 0` 截断、停稳计时器覆盖三者之一）⇒ 探针必须记 zip 调用入参**与返回值**，
    定位到具体钳位站。
  - **K3（混合）**：两者都对一半（不满足 K1 也不满足 K2）⇒ 两条腿都查，探针按 K2 的全字段。
  - **退化**：负缺口 episode **< 30** ⇒ 只报方向，不作点估计（项目既有惯例）。
- **影响**：
  - 正面：把「连接器内 zip 绑定强度」从一个笼统对象拆成「peer 动态」与「我方钳位」两问，
    且**先花零成本的一问**；探针字段由判据裁剪，避免「全字段打印再看」。
  - 代价：jar 侧一次性成本（解包 + 编译 + 起停规程），产物落 `.scratch/batch63-*/`（不入库）；
    默认轨迹/G1/`LS_*` 全部不受影响（零源码改动）。
  - **不做**：任何机制改动（真改仍需新 ADR + 新 `LS_*` + 用户批准，见 TD-139）；
    不把在线探针的观测当「因果证明」（只能给「原版内部是什么」，不能给「换成我们会怎样」）。
- **执行结果（T-63A，2026-12-14，只读）**：
  1. **预注册统计量失效**：K 判据用的是「`persistence ≥ 3` 帧占比」，实测两侧 **0.997 vs 0.991**
     ⇒ **零判别力**（脚本输出 `K2*`，`*` = 判别量已饱和）。**有判别力**的是
     「`persistence ≥ need`（磨得下来）」**0.669 vs 0.136** 与 **给定磨得下来时真停率 0.765 vs 0.724**。
  2. **在线探针（O2）结论**：原版 zip 调用 1298 次，`out − speed` p50 **−0.800**、`out == vmin` 63%
     （负缺口子集 **92%**）、压过 `nextSpeed` **96%**；`out == 0` 只出现在 `speed ≤ 0.79` 的收尾步
     （**无一步突降**）；17 条停驶序列全为 `2.1→1.3→0.5→0.0` 的地板磨。车型类名 100% `家用小轿车`
     ⇒ `自动驾驶` 特判分支不适用。**与我们 `vmin` 地板 + `cap_zip` 的 min 语义逐条一致**。
  3. **判定 → 对象改写**：`P(halt)` = ①进场即负缺口 × ②窗口够长 × ③给定①②真停
     = **0.534×0.669×0.765 = 0.273**（实测 0.287）/ **0.251×0.136×0.724 = 0.025**（实测 0.030）；
     **第三因子两侧 1.06×（相同）** ⇒ 「规则绑定强度」不成立，差在 **前向 peer 速度 p50
     3.50 vs 6.72 m/s**（①与②的共同上游）。TD-139 已按此改写。
  详见 `DEV_LOG.md`〈批次 63〉；`AGENTS.md` §6 另记一条 jar 规程坑（第二次 `start` 不重置 `endTime`）。

### ADR-8：连接器相「同车道前车」是否只认同一条连接器的车（2026-12-14，**用户批准新增 1 个 `LS_*` 做 A/B**）

- **触发**：批次 64 判「极限环」（合流组 ORIG 3 车 vs 我们 2 车）后转向读码，发现一处**真实的源码对齐缺口**。
- **不可变事实**：① 原版 `VehicleDto.findPredVehicle`（`VehicleDto.java:192-223`）对 `isTransfer` 的车
  **先按 `getNextConnection()` 等值过滤**（`intersectionVehicleNum` 里同一条连接器的车），取 `transferPos`
  最近者，**找不到才回落到下游车道头车** ⇒ 3-2→4-2 与 3-3→4-2 两股车在节点内**互不可见**，跨 lane 只由 zipper 仲裁；
  ② 同一份代码里节点表**没有准入门也没有驻留门**（`UpdateVehicleLocation:130/232` 纯位移驱动，`:104`
  的 `while (dis > 0.01)` 允许一步跨多段）⇒ 「节点内物理驻留」假设关闭（与批次 30 `LS_CONN_GAP` 零效果一致）。
- **习得惯例被重估**：「车道索引按 `(edge,lane)` 建 = 与源码等价」——**不成立**。两条 3→4 连接器都落在
  `(4,2)`，于是连接器内「同车道前车」会把**另一条连接器**的车算进来，缺口只减半车长（**不减** zip 的 5 m）
  ⇒ 跨 lane 冲突被 **zipper + 同车道跟驰双重计数**。
- **可选方案**：① 直接改默认（会破 G1 冻结，且未经 A/B）；② **新增布尔开关 `LS_CONN_LEADER_SAME_CONN`
  （默认关 = 现行为）做单变量 A/B**。选 ②。
- **预注册判据**：`Go = 3 车组占比 ≥0.60 ∧ stop_events ∈[350,500] ∧ ramp ≥9 ∧ merge ∈[11.2,12.2]`；
  `Partial = 停驶进带但速度项出带`（记录为「机制成立但不可入默认」）；`No-Go = 停驶/3 车组不动`。
- **执行结果（T-65A）**：默认关 ⇒ 轨迹 **逐字节 = G1**，单测 + 突变（删门控 ⇒ 红）通过。
  **默认 + 开**：`stop_events` 427→**474** ✓（靠向原版 493）、`veh` 45.99→**46.93** ✓、`LC` 2203→**2204** ✓，
  但 halting 0.131→**0.148** ✗、ramp 8.243→**7.813** ✗、merge 10.303→**9.910** ✗、inject 0.602→**0.595** ✗
  ⇒ **Go 不成立**（仍是「速度 vs 密度」二选一前沿）。**`LS_ZIP_APPROACH=0` + 开**：`stop_events` 52→**56**、
  3 车组占比 41.1%→**39.4%**、`J0` 位置 25.96 m（0.17 m）⇒ **零效果**。
  ⇒ **开关默认关保留作对照**，`LS_*` 30→31（已登记 `AGENTS.md` §4.7 / `CODE_WIKI.md` §6.2），G1 不变。

### ADR-9：换标定哲学——把「源码字面成员集」当新基线搜合流标定（2026-12-14，**用户裁决走「换标定哲学」**）

- **触发**：批次 60–65 证明**规则侧已无剩余自由度**（公式/地板/施加相位/无一步突降全部一致），
  既有七个旋钮在**结构错位的基线**（`ZIP_APPROACH=30`）上全部试尽。唯一没搜过的象限是：
  **在位置正确的基线（`ZIP_APPROACH=0`，批次 62 判 `D` p50 25.76 vs 26.13）上重搜合流标定**。
- **前提拆解**：不可变 —— ① 规则一致 ⇒ 任何新机制都是**自造机制**；② 自造机制必须接受与标定量的耦合
  （用户裁决的前提）；③ G1 冻结；④ 7 项硬带不可互相换。习得惯例被重估 ——
  「标定空间已搜过」**不成立**（过去的网格全部建立在错位基线上）。
- **选择**：**零新增 `LS_*`** 的 4 格网格：`LS_ZIP_APPROACH=0` × `LS_ZIP_GAP ∈ {7.5,10}` ×
  `LS_ZIP_KRAUSS_EXTRA ∈ {2,4}`，预注册 `Go = 7 项全进带`；`No-Go = 4 格无一进带 ⇒ 本线结案、转入口吞吐`。
- **结果**：**No-Go**（无一格 7 项全进带）。

  | 格 | halting | stop | ramp | merge | veh | LC | inject | ✓ |
  |---|---:|---:|---:|---:|---:|---:|---:|---:|
  | 目标带 | 0.10–0.13 | 350–500 | ≥9 | 11.2–12.2 | 45.7–51.7 | 2112.7–2243.3 | ≥0.619 | — |
  | g7.5 k2 | 0.002 ✗ | 253 ✗ | 8.777 ✗ | 10.697 ✗ | 46.66 ✓ | 2234 ✓ | 0.613 ✗ | 2/7 |
  | g7.5 k4 | 0.003 ✗ | 426 ✓ | 8.615 ✗ | 10.089 ✗ | 47.35 ✓ | 2253 ✗ | 0.600 ✗ | 2/7 |
  | **g10 k2** | 0.005 ✗ | **494 ✓** | 7.975 ✗ | 9.931 ✗ | 48.27 ✓ | 2246 ✗ | 0.597 ✗ | 2/7 |
  | g10 k4 | 0.006 ✗ | 683 ✗ | 7.038 ✗ | 8.780 ✗ | 51.07 ✓ | 2219 ✓ | 0.567 ✗ | 2/7 |

- **两条附带结论（比网格本身更重要）**：
  1. **停走「形状」其实可以复现**：`g10 k2` 的 `stop_dwell` 为 **494 次 / dwell p50 1.00 s / 96.6% 在连接器内**
     —— 与 ORIG 的 **493 次 / 1.00 s / 100%** 几乎逐项相同。**买不到的是「同一时刻的速度带」**。
  2. **`rsu_mean_halting` 的边缘归属口径不对称**（详见 §2.2 的 ⚠ 段与 TD-140）：同一份轨迹
     列口径 0.005 / 几何口径 0.058（11×）⇒ 过去多批的「halting 缺口」部分来自**口径**，
     而列口径奖励的正是「停在进口带」这一错位行为。
- **影响**：本线（合流停走）**结案**；`ZIP_GAP`/`ZIP_KRAUSS_EXTRA` **不改默认**、G1 不变；
  下一落点转**入口吞吐**（H-A：edge1 入口 dwell p50 2.40 vs 2.00 s，批次 60 已判成立但一直让位）。

### ADR-10：`adjustSpeed` 复刻是原版**零调用点死代码** ⇒ 默认关闭 + `min_gap_extra` 重标定（2026-12-14，批次 75）

- **触发**：批次 74 关闭 TD-141 后，「速度-密度前沿」只剩「改标定哲学 / 接受前沿」两条路。
  批次 75 的方向取证（3 个子代理并行）把前沿侧的三条假设（拥挤支容量、停车恢复、同速车头距）逐一否证／定位后，
  回头对读源码，发现一条**自造机制被当成了源码行为**。
- **前提拆解**：
  - **不可变事实**：① 原版 `LC2013ModelImpl.adjustSpeed`
    （`<RS>\decompiled\com\nj\simapp\simulation\car\lcmodels\Impl\LC2013ModelImpl.java:803`）
    在 823 个反编译 `.java` 里**只有定义、零调用点**（`cfmodels/Impl` 下那份是重复副本）⇒ **死代码**；
    ② 它在本实现里的触发面是「强制换道 ∧ 无安全目标 ∧ 距末端 < `LS_MAND_SLOW_DIST`（默认 1e9 = 全路段）」，
    默认档命中 **5.9%** 车步、`mge=0` 档 **7.9%**；③ 它落地为 `max(v − norm_decel·dt, 0.3·maxSpeed = 10.0)`，
    在加速车道（edge3 lane3）造出 **10.0 m/s 的众数**（默认档 5.1% 样本恰在 10.0；关掉后 10.0 退出前五）。
  - **习得惯例被重估**：「`adjustSpeed` 是源码行为，只是原版路网没暴露」——**不成立**。
    零调用点的函数在任何路网上都不会执行；跑它就是自造机制，违反 `AGENTS.md` §3.1。
- **可选方案**：① 只关机制、不动标定（在网 43.27，验收 3/7）；② **关机制 + 重扫 `min_gap_extra`**；
  ③ 保留机制、用 `LS_MAND_SLOW_DIST` 折中。
- **选择**：**方案 ②**，并把开关由 `LS_NO_MANDATORY_SLOW`（默认开型）**改名为 `LS_MANDATORY_SLOW`**
  （默认关型，`=1` 可复现旧行为）；`LS_*` **计数不变（31）**，只改语义与默认值。
  方案 ③ 不做：在自造机制内部调参收益上限低，且会让「源码事实」继续模糊。
- **理由**：
  - 关掉的直接效应是**把被压掉的速度还原**：ramp 8.041→10.24、merge 10.303→11.676、inject 0.602→0.626；
  - 重标定不是自由参数搜索：5.0 原本是补偿「自造机制压速」的（§3.1），补偿对象消失后**必须**重标；
    表 B 的 2.5–3.5 四格都能到 5/7，取**余量最宽**的 3.5（不是单点撞带）。
- **影响**：
  - 正面：轨迹 **3/7 → 5/7**、八项 **3/8 → 5/8**；默认更忠实（删掉一条不存在的源码行为）；
    e2e `mean_reward` −7.0624 → **−6.3937**（方向一致，仍未进带）。
  - 代价：**G1 重冻结**（`18B5C1DA…B698` / 91,195,250 B）；以 `AD3EBCD6…` 为基线的历史逐字节对比全部降为历史坐标；
    `mean_vehicle_count`（−0.203）与 `lane_changes`（+95）仍出带，各自归因见 §2.2。
  - 不做：不动 `entry_gap_extra` / `ZIP_*` / 换道参数 —— 一次只改一件事。
- **证伪面（本 ADR 可能被什么推翻）**：① 若将来证明原版另有一处等价于该减速的机制在起作用，
  则「死代码」只免了字面复刻、不免行为，需重开；② 若 `veh`/`LC` 的缺口被证明与本次开关强相关
  （而不是 §2.2 归因的两条），则 3.5 这个选择点要重新审。

### ADR-11：余下两项（`veh` / e2e）**维持 6/8 为终态，不重锚带、不换标定哲学**（2026-12-14，**用户拍板「A. 维持」**）

- **触发**：批次 76–81 把票级能做的全部完成（验收 5/8→6/8、轨迹 6/7、5 条候选收口、门禁 12 段），
  只剩两项 ✗ 且都已归因到「结构差/标定哲学」；交接文档给出 A/B/C 三个选项，**用户选 A（维持）**。
- **前提拆解**：
  - 不可变事实：① 轨迹带锚在**唯一一份**原版拥堵支捕获（`runs/orig_sock_highM`），没有第二份可重锚；
    ② e2e 带 [−2.5,−1.5] 是原版**好分支**（原版 5 次中 2 次在内），改分布口径 [−4.43,−1.99] 后我们**仍 ✗**；
    ③ `veh` 在 `mge` 3.5–3.65 三格全部出带（批次 80），且 `LC` 已只剩 22 余量。
  - 习得惯例被重估：「把两项都修进带」不是本阶段可达目标——它要求改验收含义或换标定哲学，
    而 ADR-6 / ADR-9 的两次同类尝试都已 No-Go。
- **选择**：**维持 6/8 为终态**；两项在 §2.2 标「ADR 级待决（已拍板维持）」，不再开票追。
  `TECH_DEBT.md` 的 TD-146（e2e）随之 **❌ 不立项**（理由：用户拍板维持；修它要动停的位置与速度前沿）。
- **理由**：继续追的期望收益为负（要动验收语义，且改带后仍不过）；现有 6/8 的每一项都有实测与门禁背书，
  维持现状使「哪些是结构差、哪些是标定哲学」的归因保持清晰，避免把验收带改到能过为止。
- **影响**：正面 —— 阶段收口、归因链完整；代价 —— 八项停在 6/8（e2e 与 veh 两项 ✗ 作为已登记终态；2026-12-16 复核：当前默认 e2e 实测 **−6.0457**，仍 ✗；旧 −6.0837 为批次 79 值）。
- **证伪面**：若将来拿到**原版第二份以上**同口径轨迹捕获（可重锚轨迹带），或 e2e 的停位置机制有新证据，
  本 ADR 可重开（届时按新 ADR 处理，不默认翻案）。

### ADR-12：取消「不做 GUI」项目定位（2026-12-19，**用户拍板**）

- **触发**：用户明确不再保留「不做 GUI」共识，并将仓库更名为 `LiikeSim-rust`；GUI 视图数据接口的调研与原型已完成。
- **前提拆解**：
  - **不可变事实**：当前交付形态是 socket 服务（`serve`），GUI/编辑器本身尚未实现；已知差异 #38（NMV 恒未绑定，依赖 GUI 输入表）、#41（GUI 结果面板/六类图/`-simdelay.csv`/`-simStopTimes.csv`）、#64（应急车道仅存在于 GUI 内存模型、不从 XML 落盘）都建立在「当前无 GUI」这一事实上；§2.0 的「不复现教育版限制、功能一律做全」口径不变。
  - **重估惯例**：「项目定位 = 无头服务、不做 GUI 与编辑器」不再作为约束；GUI/编辑器改为后续按需演进方向（不承诺排期与具体形态）。
- **选择**：取消「不做 GUI」定位。文档中原本以「项目定位/不在范围」为由的条目，改为「当前未实现 / 当前形态不可达」，并写明补齐 GUI/编辑器时须按原版能力实现（#38 接入 GUI 输入表并绑定 runtime；#41 结果面板、六类图与两个 CSV；#64 `emergency` 内存属性及仿真核消费路径；信号灯色上色 `lampChange()` 等）。
- **影响**：当前默认路径与 68 条 socket 协议行为不变（仅文档与注释/CLI 文案更新）；同步更新 `README.md`、`PROJECT_REFERENCE.md`、`reference/known-differences*.md`、`reference/adr.md`、`scripts/dist_usage.md`、`wiki/socket-api.md` 与相关源码注释。后续 GUI 工作另立工单并按需新增 ADR/验收口径。

### ADR-13：连接器相位改由**身份**表达（`VehicleFrame.conn`），删除派生布尔 `on_connector`（2026-12-20，批次 145 / TD-219）

- **触发**：`src/sim/view.rs` 架构审查候选 C1（`TECH_DEBT.md` 的 TD-219）。`view_frame` 写 `on_connector: v.pos < 0.0`，
  而内核在 `Vehicle::on_road_phase` 的文档里明写「里程为负 ⇒ 车在连接器相位」这条编码的**唯一读出点**在那里，
  并要求其它消费者**不要再写 `v.pos < 0.0`**。该布尔在**两个方向**上都错，且测试把错名锁成了「对的」。
- **前提拆解**：
  - **不可变事实**：① 内核的权威结构化答案是 `Vehicle.conn: Option<Conn>`（已是 `pub`，`Conn` = 四元组 + `len`）；
    ② `on_road_phase()` 是**统计口径**谓词而非纯相位谓词 —— 它是合取 `conn.is_none() && pos >= 0.0`，
    对 `conn: None && pos < 0`（`addVehicle` 不校验 `position` 范围，实测可达）返回 `false`，正是为了保住
    三处统计的既有口径；③ `Landing::on_connector` 让 `conn: Some && pos == 0.0`（端点重合）成为**可表达**状态
    （TD-101 判定当前路网不可达，换路网必须复核）；④ 连接器四元组在 G1 路网 **9/9 唯一**，而 `(to_edge, to_lane)` 有重复
    （`3-2→4-2` 与 `3-3→4-2` 并存）；⑤ `view` 模块当前**无任何生产消费者**（默认路径不调用，G1 逐字节不变）。
  - **习得惯例被重估**：「DTO 给个布尔，省消费者一次比较」——这个便利的代价是**让消费者与内核各自重推同一编码**。
    布尔一旦与身份并列，两者就可能互相矛盾；本缺陷的两种错向正是这么来的。便利不成立：`conn.is_some()` 就是那一次比较。
- **可选方案**：
  1. 保留 `on_connector`，改由 `v.conn.is_some()` 派生，另加身份字段 —— 字段只增不减，但同一事实两个说法，
     将来仍可能被写歪（这正是缺陷成因）。
  2. 保留 `on_connector`，改由 `!v.on_road_phase()` 派生 —— 仍是错的：`on_road_phase()` 对
     `conn: None && pos < 0` 返回 `false`，取反得 `true`，把路段上的车报成连接器（假阳性照旧）。
  3. **删除 `on_connector`，只留 `conn: Option<ConnRef>`** —— 相位 = `conn.is_some()`，身份即答案。
- **最终选择**：✅ **方案 3**（用户在三问中确认；另两问：身份用**嵌套** `ConnRef{from_edge, from_lane, to_edge, to_lane}`
  **不带 `len`**；`VIEW_SCHEMA_VERSION` **1 → 2**）。
- **理由**：
  - **结构强于派生**：身份是唯一事实，布尔是它的一个投影；删掉布尔就不存在「两个说法打架」的状态空间。
  - **两个错向同时修好**：`conn: None && pos < 0` 报「在路段上」（真值，几何仍由 `x_y` 向后外推）；
    `conn: Some && pos == 0.0` 报「在连接器上」（真值）。旧布尔在这两种车上都给了相反答案。
  - **接口变得可执行**：`view.rs` 旧文档指引「`pos < 0` ⇒ 画图走 `connector.path`」，但 `VehicleFrame` 没有
    `from_edge`/`from_lane` 而 `(to_edge, to_lane)` 多对一 ⇒ 消费者**无法** join。四元组正是 `StaticView.connectors` 的 join key。
  - **嵌套而非四个扁平 `Option`**：扁平四字段允许 `from_edge = Some` 而 `from_lane = None` 的非法半态；
    嵌套使「半有半无」不可表达（与 `Conn` 同构，`From<Conn>` 单向映射，映射逻辑只有一处）。
  - **不带 `len`**：长度经 join 到 `StaticView.connectors.length` 可取；带上就是第二个长度事实。
  - **抬版本零成本**：模块注释已写「不兼容的字段增删必须抬版本号」；当前无消费者，晚抬要破消费者。
- **影响**：
  - 正面：投影 DTO 不再重推内核编码；`view.rs` 与 `vehicle.rs` 的「唯一读出点」声明重新自洽；测试从「锁错名」变成
    锁真值（新增两条回归：`conn: None && pos < 0` 不算连接器相位、`conn: Some && pos == 0.0` 算）。
  - 代价：`VehicleFrame` 字段集不兼容变更（`VIEW_SCHEMA_VERSION = 2`）；`pos` 的文档语义改为「连接器相位时 `pos ∈
    [-len, 0]` 且 `conn.is_some()`」，并点明 `conn: None && pos < 0` 是**未校验投放**的退化落位而非连接器相位。
  - 不做：不改 `on_road_phase()`（它是统计口径，三处统计依赖其合取语义）；不动 `Landing::on_connector` 的端点重合
    （TD-101）；不新增 `LS_*`；不动默认路径。
- **证伪面（本 ADR 可能被什么推翻）**：① 若将来证明「投影必须与统计口径同义」——即消费者要求「统计意义上的连接器相位」
  而非「结构意义上的连接器身份」——则需另加一个**显式命名**的统计谓词（如 `counts_as_connector_phase`），
  而不是把布尔塞回 DTO；② 若换路网后四元组不再唯一（`network.rs` 允许重复连接器），join key 失效，须改带 `index` 字段；
  ③ 若 `conn: Some && pos == 0.0` 在默认路网变为可达且语义需要区分「端点」与「连接器内部」，须再抬版本。

### ADR-14：`FrameView.obstacles` 走「追加列表」面，不走「按 id 的视图」面（2026-12-20，批次 146 / TD-220）

- **触发**：`FrameView.obstacles` 的字段文档写「按 `id` 升序」，而导出实际走 `ObstacleTable::iter()`
  （追加序、不去重、不排序）。每块落石的 `id` **恒为** `ROCK_ID = "Rock_0"`（`src/obstacle.rs` 的常量；
  源头是 `RockfallEvent.java:40` 的 `"Rock_" + count.get()`，而 `count` 是 `RockfallEvent.java:19` 的
  `static AtomicInteger`、本类**从不自增** ⇒ 恒 `Rock_0`）⇒「按 `id` 升序」对这批数据**既非键序、
  也无唯一键**，契约字面为假。

- **前提拆解**：
  - 内核 `ObstacleTable` 刻意保留**两个面**：追加列表（`iter` / `len`，对应原版 `activeObstacles` 的
    `ArrayList`，`EmergencyEventManager.java:15`）与按 id 取值的视图（`view`，同 id 后写覆盖，
    对应 `ObstacleValueRetrieval.java:67` 读时 `result.put(id, …)` 建出的 `HashMap`）。投影必须选一个面，
    并把契约写成**可证伪**的。
  - 不可变事实：每块落石 `id` 恒 `Rock_0`（`push_rock` 逐块写入同一字面量）；两个面语义不同、长度不联动
    （票面契约 A；在线实证 P10/P11：2 块落石 ⇒ 列表 2 项、视图 1 个键）；`view` 模块当前**无任何生产消费者**
    （bin 侧零消费，协议面另走 `getAllObstaclesInfo`）。
  - 习得惯例（「同结构体里的列表字段都按**某个键**升序」——`people` 显式 `sort+dedup`、`detectors` 走
    `BTreeMap` 键序、`vehicles` 按 `id`、`signals` 按 `node_id`、`lane_overlays` 按 `(edge, lane)`）：
    该惯例**对落石不适用**，因为 `id` 不是键。惯例的理由（「列表元素有唯一 id」）在这里不成立 ⇒ 不得套用。

- **可选方案**：
  1. **A. 走视图面**：`obstacles` 只导 1 条（最后写入的那块）。优势：与协议面 `getAllObstaclesInfo` 的
     `HashMap` 口径一致，字段文档「按 `id` 升序」变真。代价：另外 N−1 块石头的几何在投影里消失。
  2. **B. 走列表面 + 改契约**：导出 N 条、追加序，文档改成「按追加顺序；同 `id` 多块并存」。优势：信息完整，
     与内核的列表面一致。代价：与 `people`/`detectors` 不同形，必须在文档里点名差异。
  3. **C. 两个面都导出**：消费者自选。代价：同一事实两种表示并存，协议表面变大。

- **最终选择**：✅ **方案 B**（2026-12-20 用户拍板；TD-220 / 批次 146）

- **理由**：
  - **落石是真实几何**：GUI 必须画出用户投放的每一块石头；折叠成 1 条会静默丢掉 N−1 块 —— 这是**信息损失**，
    不是口径统一。
  - **与内核刻意保留的列表面一致**：`ObstacleTable` 的双面设计正是「列表承载事件流、视图承载协议读」；
    投影服务 GUI 消费，取列表面。
  - **与协议面的差异有理由**：协议面按 id 覆盖是原版 `HashMap.put` 的产物，不必强求两个面同形。

- **影响**：
  - 正面：字段契约字面为真且**可证伪**（`frame_obstacles_are_the_append_list_not_a_by_id_view` 用 3 块
    **非单调**坐标的石头断言「追加序 + `id` 全同」；`.skip(1)` / `view(ROCK_ID)` / 按 center 排序三种变异全杀）；
    文档不再与代码矛盾。
  - 代价：在 `FrameView` 的**顶层实体列表**字段里，`obstacles` 是**唯一**「按追加序」的一个（`vehicles` / `people` /
    `detectors` / `signals` / `lane_overlays` 都按某个键升序）⇒ 字段文档必须显式写出差异（已点名「`id` 不是键」）。
    （`events.departed` / `events.arrived` 也按投放/到达顺序，但它们是**事件日志**、不是实体列表，与本次讨论不同类。）
  - 残余风险：两种顺序语义在**类型层不可区分**（都是裸 `Vec<DTO>`，`SOURCE_FIELD_BINDINGS` 只绑静态侧字段集、
    不绑顺序语义）⇒ 一旦接入 GUI，不对称只靠字段文档一句散文在挡。今天零消费者 ⇒ 无实际伤害；是否加类型层
    机制（顺序语义 newtype / 「除 `obstacles` 外实体列表均按键升序」的机械断言）留待接入前判断。
  - **不做**：不改 `ObstacleTable`（两个面都是内核契约）；不改协议面 `getAllObstaclesInfo`；不新增 `LS_*`；
    不动默认路径（G1 逐字节）。

- **证伪面（本 ADR 可能被什么推翻）**：
  ① **消费者按 `id` 索引 `obstacles`**（`iter().find(|o| o.id == x)` 或收进 `HashMap<&str, _>`）——这在类型上完全合法、
  编译无警告，运行时静默只留最后一块、丢掉 N−1 块几何。这是最可能发生的失效模式（比「消费者要求与协议面同形」
  更现实），届时须引入类型层区分或另加 `obstacles_by_id`；
  ② 若 GUI 消费者要求「与协议面同形」（直接按帧与 `getAllObstaclesInfo` 对账），则须改为视图面或另加 `obstacles_by_id`；
  ③ 若将来落石 `id` 不再恒定（新增带唯一 id 的障碍物类型），则「追加序」可换成「按 `id` 升序」且两义合一，本 ADR 重估；
  ④ 若接入原版的删除路径（`EmergencyEventManager.java:33` 的 `activeObstacles.remove(...)`，我们未实现），
  追加序的稳定性保证消失，须重新定义顺序契约。

### ADR-15：`SignalStateView` 补运行期相位时钟字段（`VIEW_SCHEMA_VERSION` 2→3）（2026-12-20，批次 147 / TD-223）

- **触发**：`SignalStateView` 只带 `node_id` / `phase` / `lights`，而 `SignalNodeView::cycle_time` 的
  文档自承是 `&Network` 纯函数产物、看不到 `setPhaseDuration`（协议层 `protocol_signal_apply_duration`
  → `Intersection::apply_duration`，`src/signal.rs:325`）对 `cycle_time` / 相位 `duration` 的改写
  ⇒ 「此刻的相位时长 / 下一相位 / 环总时长」**两层都读不到**：静态侧过期，帧侧缺字段。

- **可选方案**：
  1. **A. 不动**，只在文档里说明「运行期改时长后静态侧过期」。代价：消费者（GUI 倒计时）拿不到
     运行期相位时钟，只能自己重放 `setPhaseDuration` 命令史。
  2. **B. 让 `StaticView` 读运行期值**。不可行：`StaticView::from_network(&Network, dt)` 是无状态纯函数，
     根本拿不到 `Simulator`；把它改成运行期快照等于推翻「静态构型 = XML 纯函数」的既有契约。
  3. **C. 帧侧 `SignalStateView` 追加三个运行期字段 + 抬 `VIEW_SCHEMA_VERSION` 2→3**（选）。

- **最终选择**：✅ **方案 C**（全自动档按推荐落盘，随最终汇报呈报）。

- **实现要点**：
  - `SignalStateView` 在 `phase` 与 `lights` 之间新增 `phase_duration: i32`（`Intersection::phase(phase).duration`）、
    `next_phase: i32`（`phase(phase).next`）、`cycle_time: i32`（`Intersection::cycle_time()`）；
    `phase == 0`（无相位环 / 无此相位）时三者均为 `0`。`signal_state_views()` 同一次 `now_phase()` 读数填齐。
  - `VIEW_SCHEMA_VERSION` 2→3（字段集不兼容变更）；`SignalNodeView::cycle_time` 文档指向帧侧新字段。

- **影响**：
  - 正面：运行期相位时钟在帧侧**可读且可证伪** —— 新测试 `signal_state_carries_the_runtime_phase_clock`
    钉死初始 `20 / 2 / 40` → `protocol_signal_apply_duration(1, 1, 30)` 后帧侧 `30 / 2 / 50`、静态侧仍 `20 / 40`、
    node 2 不受影响；`frame_signals_report_the_current_light_per_link` 逐节点对照内核
    `phase(now)` / `cycle_time()`；旧版本拒绝测试覆盖字面量 `1` 与 `2`。
  - 代价：`FrameView` 字段集不兼容变更（`VIEW_SCHEMA_VERSION = 3`），旧消费者会被 `expect_view_schema_version`
    显式拒绝；静态侧 `SignalNodeView::cycle_time` 依旧看不到改写（语义未变，文档已点名帧侧出口）。

- **证伪面（本 ADR 可能被什么推翻）**：
  ① 若将来 `StaticView` 改为运行期快照（推翻「静态 = `&Network` 纯函数」契约），则 `SignalNodeView::cycle_time`
  与帧侧三字段的「静态 / 运行期」分层须重估；
  ② 若将来允许相位号 `0` 作为真实相位（当前 `0` 保留为「无相位」哨兵），`phase == 0 ⇒ 0` 的语义须连同版本号重定；
  ③ 若消费者要求帧侧另带「当前相位剩余秒数」，那是 `now_cycle_time` 口径（`Intersection::now_cycle_time()`），
  属另一次字段增量，不在本 ADR 范围。

### ADR-16：`FrameView` 补 `nmv: Vec<NmvView>`（NMV 上屏，`VIEW_SCHEMA_VERSION` 3→4）（2026-12-22，批次 166 / P1-5）

- **触发**：批次 161（TD-232）已把非机动车运行时完整复刻进内核（`Simulator.nmv: Option<NmvRuntime>`，每步推进），
  但 `src/sim/view.rs` 的 `FrameView` 没有 NMV 字段 ⇒ GUI 只能看车辆/行人/障碍物，NMV 不上屏
  （路线笔记 `research/gui-gap-and-roadmap-2026-12-21.md` A6 / P1-5）。

- **可选方案**：
  1. **A. 不加**，NMV 继续不可见。代价：已复刻的运行时在 GUI 里没有观测面，产品缺口不闭环。
  2. **B. 放进 `StaticView`**。不可行：NMV 个体每步移动/生成/移除，是运行期状态；`StaticView` 是
     `&Network` 纯函数、加载后不变。
  3. **C. 帧侧 `FrameView` 追加 `nmv: Vec<NmvView>` + 抬 `VIEW_SCHEMA_VERSION` 3→4**（选）。

- **最终选择**：✅ **方案 C**（全自动档按推荐假设落盘，随最终汇报呈报）。

- **实现要点**：
  - `NmvView { id: i32, x: f64, y: f64, angle: f64, speed: f64, type_id: i32, external_controlled: bool }`，
    全部字段 `pub` + `Serialize/Deserialize` + `deny_unknown_fields`。
  - `view_frame` 只读投影 `NmvRuntime::agents()`，按 `id` 升序（与 `vehicles`/`people`/`detectors` 同契约；
    与 socket `getNonMotorIdList` 的插入顺序不同，字段文档写明）；无运行时或无个体 ⇒ 空 `Vec`。
  - `angle` 沿用内核/socket 的**度**口径（速度方向 `atan2(vy, vx).to_degrees()`，零速度 0），不是弧度；
    `type_id` = 内核 `non_motor_type_id`（1=Young / 2=Middle / 3=Old）；`external_controlled` = 内核同名标记。
  - `VIEW_SCHEMA_VERSION` 3→4；旧版本 `1/2/3` 由 `expect_view_schema_version` 拒绝。
  - `SOURCE_FIELD_BINDINGS` 增 `NmvAgent → NmvView`（`physics` 私有字段记 `ignored`），自检 18 条 / 17 个 DTO。
  - GUI：`LayerOptions.nmv`（默认 `true`）+ `render::draw_nmv`（圆点 + 朝向短线，按度换算）+ 菜单
    「非机动车（NMV）」复选框；非有限坐标/角度跳过并计 `nmv_skipped`。

- **影响**：
  - 正面：NMV 运行时在 `FrameView` 可观测且可证伪 —— 新测试钉死投影逐字段等于内核 `NmvAgent`、按 id 升序、
    `angle` 度口径、外部标记；只读测试证明每步抓帧不改变 NMV 终态；旧 schema 字面量 `1/2/3` 全部拒绝。
  - 代价：`FrameView` 字段集不兼容变更（`VIEW_SCHEMA_VERSION = 4`），旧消费者被显式拒绝；
    默认路径不调用 `view_frame` ⇒ G1 逐字节不变；`src/sim.rs` 不改。

- **证伪面（本 ADR 可能被什么推翻）**：
  ① 若消费者要求 NMV 分类型配色/标签或轨迹历史，那是在 `NmvView` 上追加字段（须再次升 schema）或纯 GUI 映射，
  不在本 ADR 范围；
  ② 若未来 NMV 视图改按插入顺序（与 socket 一致）以对齐 `getNonMotorIdList`，则排序契约须连同版本号重定；
  ③ 若要求弧度口径 `angle`，应另加字段（或改语义）并再次升 schema，不得静默改现有字段口径。

### ADR-17：`DetectorView` 补当前秒统计值（检测器实时值上屏，`VIEW_SCHEMA_VERSION` 4→5）（2026-12-22，批次 168 / A4）

- **触发**：路线笔记 A4：静态采集点已上屏（批次 162），但 `FrameView.detectors` 只有静态身份
  （`id` / `road_no` / `lane_no`），画布上看不到实时车辆数/平均速度；这些值只在结果面板
  （走 socket `getSingleDataCaptureInfo` 的 1 s 窗口聚合）可见。

- **可选方案**：
  1. **A. GUI 另调 socket 聚合**：GUI 同进程持有 `Simulator`，但结果面板的查询路径需要 `&mut Simulator`
     且是 1 s 窗口口径；画布每帧都要值，另起查询链会引入第二份口径与锁竞争。
  2. **B. 放进 `StaticView`**：不可行，逐秒统计是运行期状态。
  3. **C. 帧侧 `DetectorView` 追加当前秒字段 + 抬 `VIEW_SCHEMA_VERSION` 4→5**（选）。

- **最终选择**：✅ **方案 C**（全自动档按推荐假设落盘，随最终汇报呈报）。

- **实现要点**：
  - `DetectorView` 增 `vehicle_num: i32`（`CapturePoint::num_at(sec)`，未记录=0）与
    `average_speed: Option<f64>`（`CapturePoint::avg_at(sec)`；该秒无样本 `None`）。
  - `sec = self.time.round() as i32`，与采样侧 `sample_capture_points` 写桶的 `sec` 同源（**不是**
    `current_time()` 的 `time + time_step`）。
  - **口径边界**：这是当前秒原始值；socket `getSingleDataCaptureInfo` 是 `interval` 窗口的按车数加权
    聚合、空窗口回 `-1.0`（`detector_api` 的唯一 owner）。视图不复用其聚合，也不填 `-1.0` 哨兵。
  - `SOURCE_FIELD_BINDINGS` 的 `CapturePoint → DetectorView` 的 `derived` 增两字段（源字段仍经
    `num_at`/`avg_at` 访问器读，ignored 不变）。
  - GUI：`render::draw_detector_values` 在采集点菱形下方画 `"{n}辆 {v:.1}m/s"` / `"{n}辆 —"`；
    随 `capture_points` 图层开关；`OverlayStats` 增 `detector_values_drawn/skipped`。

- **影响**：
  - 正面：画布可实时看到采集点当前秒计数与均速；主库测试钉死「逐字段等于内核 num_at/avg_at、
    无样本 0/None、换秒清零」；旧 schema 1/2/3/4 被拒。
  - 代价：`FrameView` 字段集不兼容变更（`VIEW_SCHEMA_VERSION = 5`）；默认路径不调用 `view_frame` ⇒ G1 不变。

- **证伪面（本 ADR 可能被什么推翻）**：
  ① 若产品要求画布显示 socket 1 s 窗口加权值，应另加字段（或改语义）并再次升 schema，不得静默复用；
  ② 若未来 `time` 与采样桶对齐方式改变（例如改 `current_time()` 口径），`sec` 的取法须同步并重定本 ADR；
  ③ 若采集点数量很大导致每帧投影变慢，可在投影侧缓存（但不得引入写状态破坏只读契约）。

### ADR-18：`NodeView` 补 `position`（路口编号上屏，`VIEW_SCHEMA_VERSION` 5→6）（2026-12-22，批次 171 / A7）

- **触发**：路线笔记 A7：路段/连接器编号与比例尺已完成，但 `StaticView.nodes` 的 `NodeView` 只有
  `num` / `tl` / `node_type` 没有坐标，画布无法按原版 `NodeUI.showNo` 绘制路口编号；原版位置 = 相邻路段
  端点平均（排除 rdConnector/rampConnector 引用的端点路段），**不用** XML `<node x/y>`（默认路网里全是 0）。

- **可选方案**：
  1. **A. 用 XML `<node x/y>`**：不可行——默认路网全 0，且原版不这么算。
  2. **B. GUI 从 `StaticView` 现算**：`RoadView` 无路段几何端点（车道折线有，但缺 `upNodeId/downNodeId`），
     无法还原「哪条路段的端点属于哪个节点」；且每个消费者各算一份易漂移。
  3. **C. 主库 `Network` 增 `road_nodes: HashMap<edge, (up, down)>` + `NodeView.position: Option<[f64;2]>`
     + 抬 `VIEW_SCHEMA_VERSION` 5→6**（选）。

- **最终选择**：✅ **方案 C**（全自动档按推荐假设落盘）。

- **实现要点**：
  - `Network.road_nodes` 由 `handle_route` 解析 `<route upNodeId/downNodeId>`（缺省/坏值 0）；
    **不改** `Road` 字段（避免 40+ 测试字面量）与 `src/sim.rs`。
  - `node_position`（`src/sim/view.rs`）：`rd_endpoint_exclusions` 逐条复刻原版 `NodeUI.showNo`
    的三分支守卫（`r2upnode` 收 `to_edge`、`r2downnode` 收 `from_edge`；重叠 rdConnector 时**不是**
    无条件并集；遍历顺序 = `Network.connectors` 的 XML 文档顺序）；按 `edge` 升序遍历路段：
    `down_node_id == num && !r2downnode` → 取折线**末点**；否则 `up_node_id == num && !r2upnode`
    → 取折线**首点**；无命中或平均非有限 ⇒ `None`。
  - **边界**：核心只解析 `connector`/`rdConnector`，未解析 `rampConnector` ⇒ 原版 ramp 排除集缺失；
    未写 `upNodeId/downNodeId` 的旧路网 `position = None`（不画假编号）。
  - GUI：`LayerOptions.node_numbers`（默认 false，与路段/连接器编号一致）、`draw_labels` 返回
    `(route_labels, connector_labels, node_labels)`、`OverlayStats.node_labels`、菜单「显示路口编号」。

- **影响**：
  - 正面：画布可按原版口径显示路口编号；`StaticView` 确定性（按 edge 排序累加，不泄漏 HashMap 序）；
    主库测试钉死 rd 排除/端点平均/缺失与 NaN → None。
  - 代价：`StaticView` 字段集不兼容变更（`VIEW_SCHEMA_VERSION = 6`）；`src/network.rs` 增量解析
    `road_nodes`（默认路径不读 ⇒ G1 逐字节不变）。

- **证伪面（本 ADR 可能被什么推翻）**：
  ① 若将来核心解析 `rampConnector`，须把 ramp 的 `from_edge/to_edge` 加入排除集并重定本 ADR；
  ② 若产品要求用 `<node x/y>` 元数据而不是端点平均，应改语义并再次升 schema（与「忠实复刻」冲突，需裁决）；
  ③ 若节点编号需要显示 z/3D 坐标，应另加字段（`position` 是 2D）。

### ADR-19：编辑器会话整栈持久化（`editor_session.json`）（2026-12-22，批次 184 / T-940A–C）

- **背景**：`RoadEditor` 的撤销/重做栈只活在内存里。窗口一关，「刚编辑到一半的路网 + 可撤销历史」全丢，
  用户下次只能从头改；而 `prefs.json` 只存「最近打开/最近编辑的路径」，不存会话本身。
  G4 编辑器已具备快照（`EditorSnapshot`）+ 撤销/重做 + 脏关闭确认（批次 155 / 160 / 167），
  缺的正是「把这份会话跨进程留住」。

- **可选方案**：
  1. **A. 只持久化当前草稿 + 路径，撤销栈不跨进程**：不满足目标——重启后能接着改，但改错了退不回去，
     等于把「撤销/重做栈持久化」只做了一半。
  2. **B. 用 `serde` derive 全量序列化行结构**：`serde` 未列入 `gui/Cargo.toml` 依赖，新增依赖违反本仓
     「零新增依赖」约定；且 derive 会把 18 类行草稿的字段类型锁进 `serde` 宏，改动面反而更大。
  3. **C. 整栈持久化到独立 JSON 文件**（选）：把 `baseline`/`current` 快照 + `undo`/`redo` 栈 +
     `model_dirty` 整体写进 `<config_dir>/editor_session.json`，恢复时重建会话。

- **决策**：✅ **方案 C**。
  - **文件与位置**：`<config_dir>/editor_session.json`，与 `prefs.json` 同目录
    （`prefs::config_dir()`，`LIIKESIM_GUI_CONFIG_DIR` 可覆盖；平台回落链见 `gui/src/prefs.rs`）。
    独立文件而非塞进 `prefs.json`：两者生命周期不同（偏好长期累积、会话是一次性的），
    会话损坏/被丢弃时不该连偏好一起陪葬。
  - **payload**（顶层 `version: 1`）：`version` / `path` / `source_hash` / `model_dirty` /
    `baseline` / `current` / `undo` / `redo`。`baseline`/`current` 是 `EditorSnapshot` 的 JSON 编码，
    其中 `model` 走 `NetworkDoc::encode()`（保留 base64 / 明文包装），行草稿与 `new_*` 表单逐字段
    原生 JSON（String→字符串、i32/f64→数字、bool→布尔、`RouteRow.geom`→`format_geom` 文本）。
  - **校验（`source_hash`）**：持久化时对**磁盘路网文件字节**算 FNV-1a 64 并写成小写 16 位 hex
    （`editor_persist::fnv1a64_hex`，自实现，不依赖 `std` 的 `DefaultHasher`——后者是随机种子的
    SipHash，**跨进程不稳定**，不能用来判断「文件是否被外部改过」）。恢复时重算比对，不符
    （文件缺失 / 被外部改动）⇒ 丢弃 + 删文件 + `Discarded(reason)`。
    同理，JSON 损坏 / 顶层非对象 / `version` 不受支持 / 字段缺失或类型错 / 栈深超
    `MAX_UNDO_STEPS`（100）一律丢弃 + 删文件 + `Discarded`，绝不 panic、绝不安装半个会话。
    **review-184 补**：`version` 严格按 `u64` 比对，JSON 浮点 `1.0`、字符串 `"1"`、`null` 均拒绝
    （`SESSION_VERSION` 是整数版本号，不做宽松数值转换）；被丢弃文件的删除若失败，原因串追加
    「（清理持久化文件失败：…）」，不静默吞掉（否则被目录占位的文件会每次启动重复报「已丢弃」而用户无从得知）。
  - **何时写**：会话发生变化（命令成功 mutated / undo / redo / 几何拖拽结束 / 草稿标脏 / save /
    save_as / open / reload）时推进编辑代号 `edit_revision`（待写谓词
    `persist_pending()` = `edit_revision != persisted_revision`，TD-243 起不再维护独立布尔位）；
    `flush_persistence(now)` 由 `GuiApp` 每帧调用，
    待写变更静置 **0.5 s** 后写盘（防抖：连续编辑不产生一串写盘）。**review-184 补**：连续编辑会每帧
    复位防抖计时，故另设 **max-wait 上限 2.0 s**（`PERSIST_MAX_WAIT_SECS`，从首次进入待写起算）——
    否则不停手就永不写盘，强杀会丢整段撤销栈。退出/关闭路径（`close_requested`
    允许关闭时、`EditorCloseOutcome::ExitApp` 分支）强制 `flush_persistence_now()`。
    **会话干净且 `undo`/`redo` 双栈皆空 ⇒ 删除文件**——未编辑过的会话不落盘，保持「打开编辑器面板
    默认载入仿真路网」的既有行为不被持久化改变。
  - **Discard 语义**：`resolve_close(EditorCloseChoice::Discard)` 的语义就是「丢弃未保存修改」，
    ⇒ 退出后不该再恢复被放弃的内容。`ExitApp` 分支**删除已落盘的会话文件**并清待写状态
    （`persisted_revision` 追平 `edit_revision`）与 `persist_due_since`/`persist_first_pending`
    （`session_path()` 为 `None` 时静默跳过；删除失败只记
    `self.error`，不 panic、不阻止退出）。`HidePanel` 分支走 `reload()`（会话回到「打开时的磁盘状态」、
    双栈皆空），随后落盘判据按「干净且双栈空 ⇒ 删除」处理。
  - **`model_dirty`**：`NetworkEditModel` 在 `from_text` 重建后 `dirty()` 恒为 `false`，且 `src/`
    无 setter（内核侧不为此开洞）⇒ 模型侧脏语义必须单独落盘。恢复时回填
    `EditorSession::restored_dirty`，`dirty()` = `draft_dirty || model.dirty() || restored_dirty`；
    `save()` / `save_as()` 后清零。不这样做的话，「恢复 → 再落盘」会把脏标记洗白成干净。
  - **不新增依赖**：`serde_json` 已在 `gui/Cargo.toml`（基准模式量测帧字节数用）；未开
    `preserve_order` ⇒ 落盘键序为字典序，diff 稳定性已满足，不需要额外排序代码。
  - **触发范围**：只改 `gui/src/`（新建 `editor_persist.rs` + `road_editor.rs` + `app.rs` + `lib.rs`）
    与文档；`src/`、`Cargo.*`、`LS_*` 零改动，G1 逐字节不变（持久化不在仿真默认路径上）。

- **理由**：Discard 之后会话内容回到「打开时的磁盘状态」；此时若持久化文件还在，下次启动就会恢复一个
  与磁盘不一致的旧快照，等于把用户主动放弃的修改又塞回来。**无法证明一致就丢弃**——与 ADR-19 自身
  在恢复侧的失败处置同向（哈希不符即丢弃），也与本仓「宁可丢一次会话，不可静默给出错误状态」的取向一致。
  同理，删除而非「写一份干净快照」是唯一与 Discard 语义相符的处置：写干净快照会在恢复时制造一次
  无意义的 `Restored{0,0}` 提示，并让「打开面板默认载入仿真路网」的既有行为发生变化。

- **后果**：
  - 正面：关闭窗口/退出后重开，会话（含可撤销 N 步 / 可重做 M 步）原样回来；文件损坏、版本不符、
    栈超限、路网文件被外部改动或删除时一律安全丢弃并提示，不会把半截状态装上屏；
    默认路径（`cargo test --release` 的 945 条与 G1 轨迹）不受影响。
  - 代价：多一份磁盘状态需要维护（格式版本号一旦不兼容必须递增 `SESSION_VERSION`）；
    防抖窗口内的最后一次变更若进程被强杀仍会丢（退出路径有强制 flush 兜底，强杀无法兜）。
  - 边界：不跨「不同路网文件」保留撤销栈（打开新文件即重写/清空旧会话落盘）；不做多会话历史；
    不做恢复确认对话框（自动恢复 + 错误提示，用户可继续撤销或重新打开其他文件）。
  - 已否证的备选：方案 A（不持久化撤销栈）只做一半，不满足目标；方案 B（`serde` derive）需新增依赖。

- **证伪面（本 ADR 可能被什么推翻）**：
  ① 若产品要求「放弃修改后仍保留可撤销历史」，则 Discard 的删盘处置须重定义（但那与「放弃」的语义冲突，
     需用户裁决）；
  ② 若将来 `NetworkEditModel` 长出 dirty setter（`src/` 侧改口径），`restored_dirty` 这条补偿通道应
     退役并把 `dirty()` 收回单一来源，否则会出现两套脏语义；
  ③ 若会话规模增长到 `undo` 上限 100 步也撑不住（单快照含整份 XML），须改成分片/增量格式并递增
     `SESSION_VERSION`，届时本 ADR 的「整栈一次性写入」假设失效；
  ④ 若 `prefs::config_dir()` 的平台回落链变化，`editor_session.json` 与 `prefs.json` 的同目录关系
     须同步复核（当前共用同一函数，不各自实现）。

### ADR-20：表族 module（C1）分期实施——一个族只声明一次，读写/校验/行编解码/命令骨架由 module 拥有

- **背景**：`src/network_edit.rs`（8.3k 行）与 `gui/src/road_editor.rs`（13k 行）里，19 个表段
  （`routes` / `lanes` / `nodes` / `connectors` + 下列 15 个：`greenbelt` / `transect` / `queueCounter` /
  `expectedSpeed` / `pedArea` / `pedInput` / `zebra` / `trunkLine` / `droneRoute` / `carInput` /
  `capturePoint` / `signalTiming` / `carRoute` / `staticCarRoute` / `rsu`）
  的同一份知识横跨双 crate、散在 12+ 处：主库每族 DTO + `read_*` + `*_element` + `apply_*_attrs` +
  `validate_*` + `add/update/remove_*`；GUI 每族 `*Row::from_edit/empty/parse` + `row_json!` +
  `EditorCommand` 三变体 + `history_label` + `apply_command_inner` + `EditorSnapshot` 字段 +
  `to_json/from_json` + `diff_lines` + UI 折叠区 + 每族测试。期末架构审查实测：新增一族约 **1,300 行**
  （T-937–939：527+579、596+687）。调用方要逐族知晓接口，是浅的横向接口（shallow）。

- **可选方案**：
  1. **A. 维持现状，只加测试**：每族新增成本不降；下一族仍要改 12+ 处，漏一处即静默不持久化/不撤销。
  2. **B. 引入 `serde` derive 统一编解码**：`gui/Cargo.toml` 无 `serde` 依赖，违反本仓「零新增依赖」；
     且会把 18 族字段类型锁进宏，改动面反而更大（与 ADR-19 方案 B 同因被否）。
  3. **C. 表族 module + 每族一份声明（选）**：一个 module 拥有 schema（段名/行标签/属性表/必填性）+
     读写/校验 + 行编解码 + 快照/差异 + 命令/UI 骨架；每族只声明字段差异与例外校验器。

- **决策**：✅ **方案 C，分期实施**（Strong 候选，跨 crate，单批不可完成）。
  - **seam 落点**：主库新增表族 module（阶段 1 定稿落点：`src/network_edit.rs` 内的 `table_family`
    子模块，或届时另起的独立文件；本 ADR 不预先钉死文件名，避免文档指向不存在的路径），对 GUI
    暴露的唯一表面是「按族名取声明 + 通用 CRUD/编解码」；
    GUI 的 `*Row` 由声明派生，命令变体保留（TD-235 已定 `EditorCommand` 值得保留：无窗口测试、
    `transact`、历史与错误集中靠它），只把「每族手写三份样板」换成「声明 + 一个通用臂」。
  - **分期与每期验收**（每期可分票，每票一个 commit，人写逻辑行 ≤ 1000）：
    - **阶段 0（本批 T-947）**：ADR 落盘 + `TO-TICKETS.md` 立项，不写码。
    - **阶段 1（试点）**：声明式 `read_*`/`*_element`/`apply_*_attrs` 迁移 **2 族**
      （`droneRoute` + `trunkLine`，二者语义最简单且已有真实/合成测试）。验收：保存后 XML
      与迁移前**逐字节相同**；两族既有测试全绿；`validate_saved_network` 对
      `runs/highM_decoded.xml` 通过。
    - **阶段 2（主库写路径）**：`add/update/remove` 由声明驱动，迁移其余表段（嵌套族
      `carRoutes`/`staticCarRoutes`、`pedInfos/*` 最后做）。验收：每族既有测试全绿 + 真实路网
      保存-重读 round-trip 逐字节 + G1 逐字节。
      批次 190 先迁两族写路径（T-949B，含 TD-252），其余族后续分票。语义校验挂在族声明上，
      因为时间区间与编号唯一性依赖整行和同表数据，单个 `AttrKind` 无法表达；沿用原有
      新增全量、航线更新仅校验改动字段、干线更新全量的边界。两形态共用同名直接子元素遍历，
      保留根级末行接任与段内未知节点保护。
      批次 191（T-949C）迁 `queueCounter` + `expectedSpeed` 两族（读路径 + 增删改），并把校验器
      需要的**模型上下文**（`routes` / `lanes`）以 `ValidateCtx` 接进引擎（`SectionTable` /
      `RootTable` 的 `validate` 签名扩一个 `&ValidateCtx<'_>` 参数，既有两族校验器接受 `_ctx`、
      语义不动）。两族校验策略**逐族保留不统一**：`queueCounter` 为 lets-own 同值豁免、
      `expectedSpeed` 不豁免自身；迁移前后 12 场景保存 XML 逐字节相同。
      批次 192（T-949D）沿用段内列表迁移断面与绿化带。绿化带的点列在读取时允许缺失，
      写入时须校验几何并规范化坐标。采用独立的 `Geom` 属性类型复用现有点列编解码，
      避免将点列降为文本后在表族内再次解析。断面的 `coordinates` 仍保留原串。
      批次 193（T-949E）迁移 `carInput`、`capturePoint`、`signalTiming`。三族旧逻辑删除最后一行时
      同时丢弃段内未知节点。统一保留未知节点会改变保存结果，故在声明中显式选择按末行删段，
      其他族仍仅移除无子节点的段。路网内缺失整数读作 0，独立配时导入仍严格解析。
      车辆输入多字段非法时的首个错误也属于兼容范围，允许单独指定读取顺序，属性声明顺序仍决定写回顺序。
      批次 194（T-949F）非机动车输入沿用段内列表与末行删段规则。RSU 在段内选最后一条有效记录，
      删除后由前一条有效记录接任。根级末行遇到解析错误需拒绝，普通列表又暴露全部行，均不适用。
      增加 `section_last_valid` 形态，复用同名直接子元素遍历，先编号再筛有效性（TD-256）。
      无效同名行占序号，其他节点不占。位置属性映射到两个坐标，读侧保留原编辑器的容错，写侧严格校验。
      余下普通族的非嵌套形态可由现有 `ValidateCtx`（`routes`/`lanes`）与 `SectionTable` 覆盖，但**嵌套族
      （`pedInfos/*`）需要第二次引擎扩展**：`ValidateCtx` 还要带 `ped_areas` 等跨表上下文、
      `SectionTable` 需支持嵌套段形态与删除前钩子（`remove_ped_area` 要查 `ped_inputs` 引用、
      `carRoutes` 有父编号级联）——下一票按此估工作量，不要假设「只加声明」。
      批次 195（T-949G）完成这次引擎扩展并迁 `pedInfos/*` 嵌套三族（`pedAreas`/`pedInputs`/`zebraCrossings`）：
      `SectionRow` 增 `OUTER`（`section("…") under "外层"`）与 `REMOVE_GUARD`（删除前钩子），
      段定位/删除/清理走嵌套 helper（删空内段再删空外层；任一层有未知子节点就保留，与迁移前逐字一致）；
      `ValidateCtx` 增 `ped_areas`/`ped_inputs` 两切片与 `EMPTY`，宏的 `ctx: […]` 子句按族声明填充所需上下文
      （消费 TD-255：未声明的切片为空）；`AttrKind::TrimmedText` 收斑马线四个文本属性（写侧 trim、空串删属性）。
      验收：18 场景 golden 逐字节（期望串为迁移前采集）、81 步差分 + 20 个读容错用例新旧零差、
      highM 保存 16,056 B 新旧同哈希；四核心文件零 diff、G1 逐字节。实现与引擎扩展记 T-949G，
      18 场景 golden 与 5 条行为测试单列 T-949H（一票一提交，各自人写逻辑行 ≤ 1000）。其余带父子级联的族
      （`carRoutes`/`staticCarRoutes`）留后续票。
      批次 196（T-949I + T-949J）迁最后两族 `carRoutes`/`staticCarRoutes`（阶段 2 全部表族收官）：
      引擎第三次扩展——`AttrKind::BoolOrFalse`（缺失 false、忽略大小写 `"true"`，`allCarType` 口径）、
      `SectionRow::LABEL`（子表复用父索引错误前缀）、`ChildSectionRow` / `ChildSectionTable` / `read_children`
      与宏 `shape: child_of(父族, 父字段)`（可选 `parent_default: 字段: "属性" <- 父字段`，缺省回落父值）。
      `staticCarRoutes` 的 `carRouteNo` 缺省回落父 `car_route_no`；父编号变更由 `update_car_route` 在引擎更新后
      级联到全部直接子 `<staticCarRoutes>` 与内存子视图；删父同步删子视图（`index < len` 保护）；子表校验器
      收到父行列表、父索引与同父兄弟切片，错误串与顺序逐字保留。验收：21 场景 golden 逐字节（期望串为
      迁移前采集）、47 步操作/错误串差分 + 12 个读容错用例新旧零差、highM 保存 15,727 B 新旧同哈希；
      另增 4 条行为测试 + schema pin 扩两族，7 条定向变异全杀；lib 985 / 总 993 + GUI 247 全绿、`^warning:` 0；
      四核心文件零 diff、G1 逐字节。实现记 T-949I、golden/行为测试记 T-949J
      （一票一提交，各自人写逻辑行 ≤ 1000）。
    - **阶段 3（GUI 行编解码）**：`*Row` 的 `from_edit/empty/parse` 与 `row_json!` 收进声明；
      `EditorSnapshot` 字段与 `to_json/from_json` 由声明枚举驱动。验收：ADR-19 的
      `editor_session.json` 形状与 `version: 1` **不变**（旧会话文件仍可恢复），GUI 全量测试绿。
      批次 197（T-949K–N）迁入十六族。GUI 保留本地解析器、错误文案及默认值，声明中的别名
      绑定主库 DTO 字段。主库从同一份 XML 属性声明派生只读反查 `EditXmlField::xml_attribute`，
      仅返回属性名，`TableRow` 和属性类型继续私有。代价是增加一个跨 crate 查询契约。
      反查用于测试，生产会话键仍取草稿字段名，避免 XML 命名变更连带改变旧会话格式。
      快照先解码十五个顶层表族，再解码各自的新增表单，保留原首错顺序。静态路径和它的
      新增表单放在车辆路径行内。路段、车道、节点与连接器表单沿用原有独立处理。
      以 `302528a` 生成的 v1 会话样本核对整栈恢复、再次保存及编辑后的撤销重做。
    - **阶段 4（命令/UI 骨架）**：`EditorCommand` 变体、`history_label`、`apply_command_inner`、
      `diff_lines`、UI 折叠区按族声明生成骨架。验收：无窗口测试可驱动全部族命令；GUI 测试绿。
      批次 198（T-949O）起 `snapshot_families!` 追加 `[cmd list/single/manual …]` 子句，生成
      `EditorCommand` 表族变体、`table_history_label` 与 `apply_table_family_command` 分派；
      T-949P 同一声明生成 list/single 族的 `EditorSession` 增/改（list 含删；单值族删除与
      车辆路径父子方法保留手写特例）；T-949Q1 起 `[ui …]` 子句生成表族 UI 骨架
      （`TableUiFlags`、`EditorSession::ui_*` 折叠区/行编辑/新增表单、`apply_table_ui_flags` 分发；
      Q2 续迁 transects/queue_counters/expected_speeds/ped_areas/ped_inputs；
      Q3 迁 zebra_crossings/drone_routes 与 signal_timings 表体（`[ui body ...]`，信号配时
      XML 导入导出行与折叠区仍手写）。连接器/应急/配时导入导出/静态子行/保存预览等特殊命令保持手写。
    - **阶段 5（收口）**：删除逐族样板与重复测试，测试面收敛为参数化表族测试。
  - **不做的**：不改协议面（socket 68 条命令）；不改 `editor_session.json` 的 payload 形状/版本；
    不引 `serde`；不动默认仿真路径（`src/sim.rs` 零 diff，G1 逐字节）。

- **证伪面（本 ADR 可能被什么推翻）**：
  ① 若某族的字段差异无法用声明表达（父子嵌套、条件必填、跨行唯一性之外的特殊语义），该族保留
     手写并在声明旁登记例外；**例外 > 3 族** ⇒ C1 的「一份声明搞定一族」前提被削弱，回到 Grilling
     重估（可能退化为「只统一读路径」）；
  ② 若阶段 3 无法在不改 `editor_session.json` 形状的前提下完成（行编解码与快照字段强耦合），
     则 ADR-19 的格式承诺与 C1 冲突，需用户裁决是升 `version` 还是保留 GUI 手写；
  ③ 若每阶段真实 churn 持续 > 1.5× 预估且人写行超硬上限，说明「声明 + 通用臂」的抽象税高于样板，
     应停在已迁移族并回写本 ADR。

- **与其它候选的关系**：C3（TD-248，三份真相的原子编辑）并入阶段 2/3 的 seam——原子编辑是表族
  module 的职责，不单独立项；C4（TD-249）已在本批单独收口（画布准入与右键优先级进编辑器），
  不依赖本 ADR。C2（TD-247）已在本批收口（RSU 限速 seam）。

### ADR-21：路网保存前拒绝 XML 1.0 非法字符（读侧宽容 / 写侧拒绝，判据单源）（2026-12-23，批次 189 / T-950A）

- **背景**：`NetworkDoc` 的解析器（quick-xml）是**宽容**的——`<a name="x&#1;y"/>` 能解析成功，
  属性值里带 `U+0001`。而渲染层 `escape_attr`/`escape_text` 只转义 `& < > "` 与 TAB/LF/CR，
  **不转义 C0 控制字符**（XML 1.0 里 C0 连字符引用都不允许，转义也救不了）。结果：模型读进来的
  既有坏值被**原样写回磁盘**，产出不是 well-formed XML 的文件；而 `validate_saved_network`
  用的还是同一个宽容解析器，返回 `Ok(())` ⇒ 全链路无人报错（TD-250，期末四轴 Falsify F6 实测）。
  另一处相关事实：写侧字段校验 `network_edit::validate_xml_text` 早已拒绝这些字符，
  但**只作用于用户新输入的值**，对「读进来的既有坏值」无效。

- **可选方案**：
  1. **读侧即拒**（解析失败）：最严，但会把「打开既有坏文件去修」这条路彻底堵死，
     与 TD-239 已确立的「读侧宽容、写侧严格」口径冲突。
  2. **渲染层替换/丢弃非法字符**：静默改数据，用户不知道自己丢了内容。
  3. **写盘前拒绝并点名位置（选）**：读得进、改得动，但**写不出去**，错误串指出
     「哪个元素、哪个属性/文本」；用户改完该字段即可保存。

- **决策**：✅ 方案 3，并补一条**读侧分层**（review-250 发现不可修死锁后加）：
  - 判据单源：`network_doc::is_legal_xml_char` 按 XML 1.0 `Char` 产生式
    （`#x9|#xA|#xD|[#x20-#xD7FF]|[#xE000-#xFFFD]|[#x10000-#x10FFFF]`），
    写盘守卫（`illegal_xml_char_location`，遍历元素名/属性名/属性值/文本/CDATA/注释）
    与 `network_edit::validate_xml_text` **共用**它——原先两份手写判据已合并。
  - **读侧分层**：许可改的字段（属性名/属性值/元素名，可在表格里编辑）保留「读侧宽容 + 写侧拒绝」；
    **不可编辑节点**（文本 / CDATA / 注释，`NetworkEditModel` 无修改入口）里的非法字符在
    `NetworkDoc::from_text` **读侧即拒**（错误串点名元素与节点类别）——否则「能打开、任何保存都被拒、
    矛头指向不存在的编辑动作」是死锁（review-250 第 3 条）。写盘守卫仍覆盖全部节点（防 `root_mut`
    程序化注入）。
  - 拒绝点在 `NetworkDoc::save_to` 的**临时文件创建之前**：拒绝时目标文件与 `.tmp` 都不产生
    （原子性由测试钉住）。`NetworkEditModel::save_to` / `save_and_validate` 因此自动继承。
  - **渲染层保持无错**：`to_xml()` / `encode()` 仍原样输出（GUI 预览、`editor_session.json`
    快照、既有逐字节 golden 都依赖它们无错返回）。边界写清楚，避免后来人以为渲染层也校验。

- **不做的**：不改解析器宽容度；不做字符替换/删除；不动 `editor_session.json` 形状
  （快照里若含非法字符，`serde_json` 会转义成 `\u0001`，JSON 本身合法，真正被拒的是随后的路网保存）；
  不拦**结构面**（注释里的 `--`、CDATA 里的 `]]>`、名字里的 `<`/空格/`=`）——这些经解析路径不可达、
  只能由公开可变字段注入，已记候选 TD-254。

- **证伪面**：
  ① 若将来有真实路网必须保存含 C0 的值（例如某第三方字段本就要存控制字符），本决策会挡住合法用例
     —— 届时需要的是「白名单字段 + 显式开关」，不是放宽全局守卫；
  ② 若 GUI 侧希望**保存前**就把非法字段高亮出来（而不是等到点保存才报错），需要把
     `illegal_xml_char_location` 提升为公开 API 供 GUI 预检——本轮按 YAGNI 保持私有，等有真实需求再开；
  ③ 若 XML 1.0 之外的方言（如允许 C1 控制字符的 XML 1.1）成为需求，判据需要升版并重跑
     golden/`proto_smoke`（当前全仓按 XML 1.0 判定）；
  ④ 若读侧拒「文本/CDATA/注释」被证明挡住了某个合法工作流（例如用户要打开带非法注释的旧文件
     手工查看），可退化为「读入时把这几个节点剔除并提示」——本轮选择直接拒，不静默改数据。

- **与其它候选的关系**：TD-250 的「读侧不校验」另一半（语义字段的读侧宽容）由 TD-239 处理，
  两者同族不同层（本 ADR 管**字符合法性**，TD-239 管**语义字段校验时机**）。

### ADR-22：实验任务记录与跨引擎/GUI 共用契约（2026-12-24，批次 209 / T-971 & T-973）

- **背景**：批次 208 的 `sweep.py` / `analyze.py` 只面向完整 54 回合 Rust 矩阵；下一批要同时做
  跨引擎（Java 原版 / Rust）排序验证与 GUI 实验平台。原脚本无子集、无逐任务记录、无结构化进度，
  GUI 不能硬编码 54 这个数字，也不能用「退出码 0」代替校验。
- **决策**：
  1. **每任务一个 `task.json`**（`benchmarks/vsl/task_record.py`，schema_version=1，唯一 owner = 软件线）：
     `experiment_id`、`task_id`（`<engine>_d<demand>_s<sim_seed>_v<speed>_r<repeat>`）、`engine`、
     `profile`（`formal` / `smoke`）、`config`（计划：net+sha256、需求、限速、客户端种子、仿真种子及
     是否可控、重复号、端口、步长/预热/周期/总时长/统计出口/初速/固定限速/固定模式）、`build`
     （引擎与训练客户端指纹）、`output_dir`、`status`（queued / running / validating / done / failed /
     cancelled）、`exit_code`、`validation`、`effective`（从真实 config.json 与 windows.jsonl 提取的
     生效值）、`error`、起止时间与墙钟。**计划与实测分离**；`done` 必须 `validation.ok=true` 且
     `exit_code=0`。`profile=formal` 只接受冻结的标准时序（0.1 s / 180 s / 30 s / 3600 s / 出口 4 /
     初速 108 / fixed），否则为 smoke，smoke 不进正式统计。
  2. **Java 仿真种子不可控**是断言：`engine=java` 必须 `sim_seed="uncontrolled"` 且
     `sim_seed_controlled=false`，重复按独立样本报告，不虚构同种子配对；Rust 记录 `LS_SEED`。
  3. **脚本单一修改人**：`benchmarks/vsl/sweep.py`、`analyze.py`、`dashboard.html`、`README.md`
     由软件线（T-973B）唯一修改；实验线（T-971）只通过公开接口与 `task_record` 读写自己的新文件
     （`cross_engine.py`、`compare_engines.py`、`vsl_coverage.py`）。默认 CLI 不带选择参数时保持
     原 54 回合行为与既有结果布局可读；新矩阵走 `--plan plan.json` 并写 manifest 的 tasks 列表。
  4. **结构化进度**：runner 追加 `progress.jsonl`（task 状态与整体事件，含 attempt/序号/时间），
     GUI 与 CLI 读同一文件；单任务独立校验并产出摘要，部分矩阵在 `analysis.json` 与 dashboard
     明示 expected/present/missing/invalid，禁止用 0 填缺项或硬写「54 回合」。
  5. **GUI 执行**：后台线程启动 `sweep.py --plan` 再 `analyze.py`，状态机与 cancelled/failed 落盘；
     取消只杀本任务进程树；重试写新 attempt 目录，不覆盖历史；只有 `done`（校验通过）才能打开结果。
     过期事件按 attempt 标识丢弃。
  6. **结果时刻与单位**：结果快照携带 epoch/seq/sim_time；面板显示快照时刻与当前仿真时刻，过期显著
     标注，暂停即自动刷新；CSV 导出带 epoch/seq 守卫（与 worker 当前不一致拒绝），图表导出在过期时
     拒绝，禁止一次导出混用两个时刻；车道限速 m/s 与 RSU km/h 同时显示换算。
- **不做**：不改 `src/sim.rs` 默认路径；不把 Java 无同种子配对包装成配对；不把固定限速结论外推到
  动态控制/真实道路/Java 通用；不新增 `LS_*` 开关；不重写 `runs/vsl208/`。
- **证伪面**：① 若将来 Rust 观察器支持非标准时序，需要把 `profile=formal` 的冻结时序表升版并同步测试；
  ② 若 Java 以后暴露可控种子，需改 task_record 的断言与跨引擎统计口径；③ 若 GUI 需要在运行中热改
  仿真参数，必须另立 ADR，当前配置页把时序设为只读（执行与校验固定标准时序）；④ 若任务目录布局
  再变，`analyze.py` 必须同时保留旧布局读取分支，否则 `runs/vsl208` 不再可读。



### ADR-23：独立控制 Rust 需求场景（T-972，批次 210）

- **背景和约束**：ADR-5 保留了按路段和输入序号固定的泊松流。只改交互种子无法覆盖到达波动，旧实验必须能逐字节重放。
- **选择**：保留 LS_SEED 的职责。新增可选 LS_DEMAND_SEED，显式值乘以 SplitMix64 步长后与旧来源种子相加后用 SplitMix64 终混函数打散，避免相近输入直接作为 LCG 初态。未设或解析失败完全跳过混合。沿用现有栈模式的车型子流派生。
- **替代方案和代价**：共用交互种子会混淆两种效应。每份 highM 计划固定一个需求种子，分目录运行，避免跨场景借用 108 基线，代价是跨场景汇总需另做。计划使用十进制字符串保留 u64 精度。重复仅验确定性，独立样本数按不同需求场景计。Java 保持 uncontrolled。

### ADR-24：观察、编辑和分析共用地图（T-974，批次 211）

- **背景**：原有三块侧栏默认宽度合计 1300 px，初始窗口宽 1280 px。仿真状态归 worker，编辑草稿可能属于另一份文件，切换布局不能重启仿真或丢弃草稿。
- **取舍**：叠加多个可缩放面板保留并排阅读能力，但依赖手动收起。选择互斥布局，观察显示检查器，编辑显示左侧编辑器，分析显示右侧结果。复用面板可见性推导当前视图，切换统一处理，显式关闭编辑仍走脏检查。
- **联动**：沿用 Selection 作为地图选中态。列表或面板发起定位时只移动一次相机，地图点选保持视角。只向同文件的编辑器传路段号。周期图输入经显式定位才移动地图，避免逐键输入时跳转。切换视图不提交草稿，不触发导出。
- **代价**：查看完整检查器需切回观察。地图反映当前已加载路网，编辑中的几何仍走已有草稿叠加层。

<a id="adr-25"></a>

### ADR-25：动态交通控制实验的首批立项范围与验收口径（批次 212，2026-12-24）

**决策背景**：[实验就绪度调研](../research/experiment-readiness-2026-12-24.md)记录了 GUI 生产启动链路的两个阻断点、历史 DQN 对照结果和指标缺口。需要同时解决实验能否执行、控制是否生效、结果能否公平比较三个问题。

**前提拆解**

- 不可变事实：已有 highM 固定限速和默认轨迹基线。原始样本需保留。相同交通场景的确定性复跑不能增加独立样本量。Java 随机源仍不可控。
- 习得惯例：highM、180 秒预热、30 秒控制窗、108 km/h 对照来自既有实验。首轮沿用以便回归，其他场景须另记适用范围。恒 108 和不施加控制须分别定义。

**可选方案**：直接扩大训练能复用现有程序，但难以区分策略失效、动作未生效和指标遗漏。先打通真实执行、场景、诊断、对照和评价，会推迟大规模训练，但能逐层核验结果。

**已确认的选择**：用户批准先立项 T-975～T-979，保留调研记录与决策共识。当前不启动实现。既有 ADR-11、ADR-22～24 继续适用，不重设 6/8 验收带，不据此批准新增环境开关。T-980～T-984 仅为前次建议，未立项。工单状态只在本机 TO-TICKETS 维护。

**执行建议与验收草案**（供认领时细化，具体算法和数值阈值尚未拍板）

| 工单 | 交付与可复核的通过条件 |
|---|---|
| T-975 | 在独立输出目录从真实 GUI 发起 highM 3600 秒实验。依次完成批跑、观察器回放、分析，114 窗全部匹配，面板可打开报告。核对非默认 Python、交互、需求种子从表单、计划到实际进程与记录一致。旧输出不可覆盖，失败、取消、重试和缺回放均不得误报完成。 |
| T-976 | 在 highM 上组合主线与匝道需求、分时变化、需求种子和交互种子。交付可复跑清单与训练、验证、测试划分。同一场景跨策略共享，跨集合重复输入可检出。抽验同配置复现、异需求改变到达序列、默认配置不变。 |
| T-977 | 用限速下降、恢复和多次切换记录命令、广播、逐车接收或应用、速度响应和出区恢复。按车道、车型及跟驰状态区分可观测样本，报告覆盖分母、延迟分辨率、缺失与不可观测项。对账已有短探针，不用超速比例代替接收率。 |
| T-978 | 统一观测、动作、时钟、重置与逐窗日志，接入固定控制和至少一种可解释的反馈规则。固定 108 复现旧基线，反馈策略在构造输入和实跑路网中验证动作切换、边界与回放。没有收益也可通过工程验收。 |
| T-979 | 统一统计期，分别列出入口等待、在网时间、未完成行程、主线/匝道、拥堵及出口指标。说明预热与截尾口径，核对车辆守恒并防止重复计时。按匹配场景计算差值与区间，标出样本量；缺配对、零出口和重复运行不得伪造有效样本。 |

**依赖与影响**：建议先修 T-975。T-976 与 T-977 可独立准备，T-978 用两者验证场景和动作，T-979 可提前定义口径，最终用 T-978 的同场景对照验收。首轮产出应能解释策略在哪些条件下改善、持平、恶化或证据不足。是否扩大训练或迁移到 Java 留待结果复核。
