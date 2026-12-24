# Java 与 Rust 的车路无线通信差异

2026-12-24 · [已知差异 #7](../reference/known-differences-1-20.md) · 研究候选 TD-268，尚未立项。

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
