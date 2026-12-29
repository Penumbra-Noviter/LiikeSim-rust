# Java 与 Rust 的车路无线通信差异

2026-12-24 · [已知差异 #7](../reference/known-differences-1-20.md) · 研究候选 TD-268，**已立项**：
[ADR-30](../reference/adr.md#adr-30) / T-995～T-998（批次 224；T-995+T-996 第一切片、T-997 下行 VSL、T-998 对拍均完成，批次 226）。
2026-12-29：M4 范围已收口（ADR-42 / T-1176：路由/单播/MAP/编码不实现，OLSR 控制帧上界实测影响小不建模）；M5 范围拆为 T-1177–T-1179。

立项参考可直接读[工作量与性能预算](#budget)、[实测依据](#measurements)和[分阶段方案](#stages)。

Java 对单个数据包计算传播与接收条件。Rust 在覆盖圆内直接记为收到 BSM。
两端即使车辆轨迹一致，RSU 可见的车辆、消息数量和到达时间仍可能不同。
这会不会改变控制策略的观测、动作或奖励，尚未通过配对实验量化。

## 如何复核 Java 的收包路径

本地样本为仓库上级目录的 `simapp-socket.jar.orig`，SHA256 为
`415A31E8EFC440B4B520ABECAD98DEB65324601CAA25EF83F92ADCACD723AB08`。
从 JAR 的 `BOOT-INF/classes/com/nj/simapp/simulation/wireless/` 提取下表相关 class，
用 `javap -c -p <文件.class>` 查调用和条件跳转。所查无线类与同目录
`simapp-socket.jar`、`simapp-1.0.2.jar` 对应字节码一致。JAR 与历史试点文件均未入库。

| 位置 | 已核实的行为 |
|---|---|
| OBUAppLayer → BSMMessage → ApplicationLayer | 定时发 BSM，经 broadcastSafetyMessage 进入 NetworkLayer.broadcastPacket |
| NetworkLayer → MacLayer → PhyLayer | enqueueDataFrame 入队，MAC 检查信道及收发状态，调用 PhyLayer.send |
| Init、SimulationScene、SimulationEngine | 初始化路径使用无参 PropagationManager。场景名含高速公路不能证明调用了 buildHighwayProfile |
| PropagationManager | 默认 setNext 链为 LogDistancePathLossModel → ShadowingModel → NakagamiModel。RicianModel 虽被构造，未串入此链。传播时延为距离（米）除以 299792458 |
| PhyLayer → MacLayer.onReceive | 计算接收功率，检查灵敏度，考虑干扰、噪声及多普勒噪声估计，比较 getMinSIR_dB 门限后决定是否上交 |

以上证据支持分组级物理层仿真，不能证明存在逐采样波形、调制解调或完整标准一致性。
Rust 对照入口为 [emit_bsms](../src/sim/vsl.rs) 和同文件的 VSL 生效逻辑。
下行限速按区域与时钟更新，不能从上行 BSM 计数推断下行送达率。训练程序的 TCP 连接独立于无线信道。

## 历史功率试点的适用范围

仓库上级目录的 `丢包_试点.py` 调用 socket 版 Java，结果见 `丢包_试点_结果.json`。
每档两回合，常规需求，以下为已有均值。本次未重跑。

| OBU 和 RSU 共同发射功率 | 每回合接收 BSM 数 | 观测字段缺失率 |
|---|---:|---:|
| 23 dBm | 125996 | 2.12% |
| 10 dBm | 46414.5 | 44.08% |
| 5 dBm | 31147 | 64.99% |

`丢包_生成路网.py` 全文替换 txPower。解码训练程序 roadNet 目录的
`ramp_merge_2_zadao.xml` 及其 drop10、drop5 变体，三份均有 6 个 obu 和 1 个 rsu，
各档七处功率同步变化。无法单独归因于车载发射功率。
训练程序 main.py 的 missing_fraction 按窗口和可空字段统计无效项占比。
缺少实际发送数时，接收总数和字段缺失率都不能换算成丢包率。

## 建议先做的对照实验

1. 固定交通输入、车辆轨迹、统计时窗和 RSU，记录随机种子及重复次数。先固定 RSU 为 23 dBm，
   仅改变 OBU 功率，再反向固定 OBU，单独改变 RSU。逐份检查 XML 差异，避免再次同时改两端。
2. 按发送车辆、生成时刻和目标 RSU 配对。按发送时距离分箱，分别记录生成、实际发射、成功接收和应用可读数量。
   每箱用去重成功接收数除以对应实际发射数，分母为零时标为无样本。另报到达时延、过期与缓存淘汰。
3. 用同一批发送事件对照 Rust 的几何判定。先验证只改功率时 Rust 收包集合不变。
   若 Java 也无变化，优先查配置是否生效及样本是否覆盖接收门限，再考虑模型选型。
4. 将两端收到的消息分别送入同一观测编码器和固定策略，对比字段缺失、动作分歧。
   奖励影响另做闭环配对实验，避免把交通变化直接归为无线损耗。

<a id="budget"></a>

## 工作量与性能预算

**建议先用 10–20 人日验证 M1–M2 的单 RSU 链路，再决定是否投入完整协议栈。**
完整复刻按 45–90 人日预留，目标是复现 Java 的分组级收发行为，包括车车通信、路由和上下行应用。
范围不含逐采样波形仿真。以下各行是从当前版本出发的独立估算，不能相加。

| 目标范围 | 预计新增 Rust 行数 | 工程量（人日） | 耗时 / 现状（预测） | highM 每回合耗时（预测） |
|---|---:|---:|---:|---:|
| 统计丢包与时延 | 800–1,500 | 3–5 | 1.05–1.3 倍 | 4.7–5.9 s |
| 车路物理层，限定车与 RSU 的收发关系 | 2,000–4,000 | 8–15 | 1.2–2 倍 | 5.4–9 s |
| 全节点广播、物理层与 MAC | 5,000–9,000 | 20–40 | 5–15 倍 | 约 23–68 s |
| 完整无线协议栈 | 10,000–18,000 | 45–90 | 8–30 倍 | 约 36–135 s |

按当前约 4.5 s 的轨迹导出基线折算，串行 1,000 回合从约 1.25 小时增至完整模式约 10–37.5 小时。
未计 Python 训练、Socket 和 GUI。完整模式区间置信度低，属于容量规划假设，不能作为交付承诺。
实际耗时取决于活跃节点密度、MAC 退避、路由控制流量和队列调度。M1–M2 预算比单独车路物理层多留了集成与对拍时间。

本地反编译树 `F:\rs\decompiled\com\nj\simapp\simulation\wireless` 共 226 个 Java 文件。
扣除空行、主要注释、包声明与导入后约 17,443 行，其中 V2X 消息定义 162 个文件、13,256 行，其余约 4,187 行。
消息结构重复较多，不能按源文件行数等比例换算人日。完整范围按以下工作包估算。

| 工作包 | 人日 | 工作包 | 人日 |
|---|---:|---|---:|
| 通信时钟与事件生命周期 | 4–7 | 传播模型 | 3–5 |
| 物理层收发与判决 | 4–7 | 信道占用与重叠 | 3–6 |
| MAC 竞争、退避与握手 | 6–12 | OLSR、静态路由与邻居表 | 6–12 |
| V2X 消息、编码与帧长 | 4–10 | BSM、VSL、过期处理 | 3–5 |
| 交通引擎集成 | 4–7 | 原版对拍、回归与优化 | 8–19 |

<a id="measurements"></a>

## 实测依据

### 当前 Rust 基线

2026-12-24，Intel Core i7-12700H，Release，highM 无 VSL，仿真 3,700 s，步长 0.1 s。
在仓库根运行以下 PowerShell 命令。NUL 省去磁盘写入，仍包含轨迹格式化和分段计时成本。

```powershell
cargo build --release --bin traj_diag
$env:LIIKESIM_PROFILE = '1'
1..3 | ForEach-Object {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    target/release/traj_diag.exe runs/highM_decoded.xml 3700 NUL 2>&1 | Select-String 'step.emit_bsms'
    $sw.Elapsed.TotalSeconds
}
```

| 运行 | 总墙钟时间（s） | emit_bsms（ms） |
|---|---:|---:|
| 1 | 4.514 | 263.71 |
| 2 | 4.737 | 275.57 |
| 3 | 4.214 | 251.58 |
| 均值 | 4.49 | 263.62 |

当前 BSM 生成及入缓存约占 5.9%，仿真约为实时的 824 倍。该占比不能外推到全节点广播。

### 真实轨迹上的独立 Rust 微基准

输入 `runs/b88_default_r1.csv` 的 SHA256 与 [G1 基线](../PROJECT_REFERENCE.md) 一致。
37,000 步共 1,649,019 个车辆样本，平均在网 44.57 辆，峰值 69 辆。假设每辆车每步发起一次广播，
每步 N 辆车和 1 个 RSU，排除发送者后每车有 N 个候选接收端。全程逐步累加 N² 得 85,816,995 对。
Java 的 PhyLayer.performSendBroadcast 和 updateAllNAV 均遍历已注册节点，实际发射次数仍受 MAC 竞争影响。

| 计算范围与队列清空时机 | 合成事件数 | 单次独立耗时 |
|---|---:|---:|
| 仅车到 RSU，每个发送者后清空 | 4,514,590 | 0.322 s |
| 全节点，每个发送者后清空 | 221,256,362 | 12.348 s |
| 全节点，每个交通步后清空 | 221,256,362 | 18.462 s |

临时探针用 `rustc -O` 编译，按时间步预读坐标后开始计时。每对节点按米计算距离 d（下限 1），
用简化公式 `23 − 47.86 − 25 log10(d) + 10 log10(−ln U)` 两次独立抽样，U 为均匀随机数，种子 417。
第一次达到 −92 dBm 时加入 NAV 事件，第二次总是加入接收开始事件，达门限再加入结束事件。
最小堆以传播时延排序，合成帧长固定 400 μs。两种清空方式只用于测量队列规模的影响。

**边界**：探针源码未入库，表中是历史单次测量。未模拟完整衰落链、并发干扰、退避、路由或编码。
独立计时不能直接加到交通耗时上，也不能据此断言完整模式必然慢 8–30 倍。立项后应先固化可复跑基准，
再对相同输入多次测量集成版耗时、峰值内存、事件数和收包结果，避免通过少处理事件换取表面提速。

<a id="stages"></a>

## 分阶段复刻方案

候选方案保留 Ideal 作为默认路径，Statistical 用于可控丢包和时延实验，PHY 用于车路传播研究，
Full 用于全协议栈对照。各模式共用 BSM 和 VSL 应用接口。是否新增模式和配置开关留待立项时通过 ADR 决定。

| 阶段 | 优先级 | 交付内容 | 进入下一阶段前的验证 |
|---|---|---|---|
| M1 | P0 | 分离通信接口和随机数流，在交通步内按事件时间推进通信时钟 | 默认模式 G1 逐字节相同，覆盖同刻事件排序、车辆退出和回合重置 |
| M2 | P0 | 单 RSU 上下行、传播模型、灵敏度与接收判决 | 按上文功率实验分开改变两端参数，对拍距离分箱收包率和时延，复测耗时 |
| M3 | P1 | 全节点广播、重叠干扰、信道侦听、NAV、退避及握手 | 构造同时发送和繁忙信道，核对失败原因，按密度记录事件量与耗时 |
| M4 | P2 | OLSR、静态路由、完整 V2X 消息与编码 | 核对邻居变化、路由更新、消息字段及帧长对占用时间的影响 |
| M5 | P1 | 联合对拍、性能优化、训练与评价验证 | 在固定策略和多场景下比较观测、动作、奖励与端到端耗时，分别报告各模式 |

M5 的测量从 M1 开始，完整模式验收依赖 M4。若首轮研究只关心功率对观测的影响，
可在 M2 结束时先评审结果。若误差随车流密度增大，优先用 M3 的竞争与干扰实验验证归因。

## M4/M5 范围决策（2026-12-29 / ADR-42 / T-1176）

- **M4 不实现 OLSR 路由/静态路由/单播转发/MAP/ASN.1 编码**：原版运行期这些路径零调用方
  （`ApplicationLayer.sendUnicastMessage`、`MAPMessage.sendMAPMessage` 无人调用，`StaticRoutingProtocol` 无实例化），
  BSM/VSL 都走 `broadcastPacket` 且 `finalDest == null`；`BasicSafetyMessage` 只建对象不调用 `encode`，
  帧长由固定模拟大小 214 字节（本实现 `BSM_FRAME_BITS` 1872 bit）与 VSL 文本长度决定，现有 `phy_mac` 已对齐。
- **OLSR 控制帧不建模**：原版每个 OBU/RSU 启动 OLSR，周期广播 HELLO（2 s）与 TC（1 s，双向邻居门控），
  载荷 0 字节 ⇒ 160 bit 广播 DATA 帧，是唯一会占用共享信道的运行期动作；邻居表/路由表仅 GUI 画线读取，
  socket/训练观测不读。临时原型按上界（每节点无条件 HELLO 2 s + TC 1 s）实测：highM 30 s 接收 302→296
  （−1.99% 相对）、300 s 7267→7305（+0.52% 相对），符号相反、无系统损失（方法与原始统计见
  [`benchmarks/wireless/REPORT.md`](../benchmarks/wireless/REPORT.md) 的 T-1176 节）。
- **M5 范围**：T-1177 跨引擎对拍（Java vs Rust `ideal`/`phy`/`phy_mac`，highM 300 s 分箱与到达时延）、
  T-1178 观测/策略/奖励影响（同一观测编码器与固定/反馈策略比较字段缺失、动作分歧与闭环配对奖励）、
  T-1179 性能基线与优化边界（30/300/600/3600 s 墙钟、内存、事件量）。均不改默认 `ideal` 模式与 G1。

## M5 实测结果（T-1177–T-1179，2026-12-29）

- **M5a 跨引擎对拍**（highM 300 s、10 m 箱、Java 3 次独立重复）：Java 合并接受率 0.129880、到达时延 4111.7 µs；Rust `ideal` 0.523826/0 µs、`phy` 0.160310/312.1 µs、`phy_mac` 0.136063/4249.3 µs。`phy_mac` 在 0–120 m 逐箱与 Java 差 −2.34…+2.23 pp，合并接受率与平均时延最接近 Java；无缓存截断、`delay>0.1 s`=0。
- **M5b 观测/策略/奖励**（highM 3600 s、种子 7/7、6 单元 complete）：fixed 策略三模式动作与奖励完全相同（reward_sum −658.488、出口 2903），但观测缺失率 0 / 0.005848 / 0.019006（均只缺 `downstreamMeanSpeedMs` 窗口）；feedback 策略三模式动作序列也相同（action 分歧 0 窗），reward_sum 依次 −1228.058 / −1081.251 / −1029.755，出口 2776 / 2809 / 2834——同动作下闭环差来自 VSL 下行送达/生效时机，不归因上行观测或策略动作。
- **M5c 性能基线**：`phy_mac` 30/300/600/3600 s 墙钟 0.307 / 12.262 / 25.931 / 1256.952 s，3600 s 峰值内存 62.98 MB；`ideal`/`phy` 3600 s 约 12 s。1257 s 超过预注册 600 s 边界 ⇒ 全回合 `phy_mac` 为高成本研究模式，另立 T-1180（优化票，本批不改语义）；墙钟受同机并发任务影响，非硬性能承诺。
- 工具/预注册/完整表：`benchmarks/wireless/M5_PREREGISTRATION.md` 与 `benchmarks/wireless/REPORT.md` 的 M5a/M5b/M5c 节；默认 `ideal`/G1 未改。

## 实测结果（T-998，批次 225，2026-12-24）

- 工具与完整分箱表见 [`benchmarks/wireless/REPORT.md`](../benchmarks/wireless/REPORT.md)（`variants.py` / `java_recorder.py` / `experiment.py`）；highM 300 s、10 m 箱、Java 每臂 3 次独立运行（未播种 `Math.random`，轨迹不可跨臂固定）。
- Rust Ideal 三变体输出逐字节相同；Rust PHY `base` 与 `rsu_tx10` 逐字节相同、与 `obu_tx10` 不同 ⇒ 上行接收只受 OBU 发射功率影响。
- Java 合并接受率：base 0.1301、obu_tx10 0.0519、rsu_tx10 0.1300（rsu 三次运行 0.1284–0.1316）；10–20 m 起 OBU 降功率逐箱下降。
- Java/Rust PHY 衰减形状一致；Java 到达时延均值 2.7–4.2 ms（含 MAC 排队），Rust 312–313 µs（无 MAC）；`delay>0.1 s`=0、缓存 `truncated`=0。
- 限制：Java 交通随机不可固定（独立重复按分布对照）；`match_mismatch` 5.8–8.5% 来自 Java 0.1 s 调度浮点漂移（≈3 m）；不把 MAC 未建模当传播模型错误。
