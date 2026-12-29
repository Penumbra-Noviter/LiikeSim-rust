# 0.7.0 五类合成路网预注册 v1

- 状态：preregistered-not-run
- 机器校验：python benchmarks/model_validation/synthetic/v1/check.py --check
- 版本基线：418b56681c90bfc6e4aef3d35258806f3f5cde3b
- 决策：ADR-44

本目录为五张 canonical 合成路网分别冻结一份 JSON。每份文件保存网络双哈希、拓扑、入口/出口、OD、需求输入、运行时序、对照臂、观测窗、行为判据、源文件 LF 哈希和独立 canonical JSON 摘要。check.py 只读校验这些事实，不启动 Rust 或 Java，不生成正式结果。

## 共同运行契约

- 采样步长为 0.1 s，车辆样本在每个 simulationStep 之后读取，连接器样本按 isTransfer 排除。
- 每个 arm 要记录非空、时间单调、哨兵正常、车辆守恒、全部注册出口和 OD 命中、无非法末边。
- Rust 默认种子运行一次，traj_diag 做两次字节复现。Java 使用 r1、r2、r3 三次独立启动，每次新 JVM 首次 start 失败时只重试一次。
- 每次会话必须保存输入指纹、会话矩阵、观测覆盖、命令回复和逐车账本。缺字段、非布尔门禁、源文件漂移、网络哈希漂移或重复键都判 invalid。
- 所有跨引擎结论只检查结构和控制响应方向。不建立稳定的数值等价或 highM 七项验收带声明。

## 独立 profile

| 类别 | profile | 样本与控制 | 关键验收 |
|---|---|---|---|
| 第一类 | multi_entry_exit_highway | 380 s，2 入口、2 出口、4 OD。t=60 s setRsuSpeedLimit(RSU_1, 40)，窗口 [90,120] s | 全部 OD 和守恒，VSL 区整段有样本，控制区均速下降超过 1 m/s |
| 第二类 | consecutive_merge_diverge_highway | 420 s，3 入口、3 出口、9 OD。t=60 s 设置 40 km/h | 第一类条件，加速车道合流区 road2、road3 都有样本 |
| 第三类 | bottleneck_lane_highway | 300 s，road2 lane1 在 t=60 s 关闭、t=150 s 重开。窗口 pre(30,60]、closure(90,120]、post(180,210] | 3→2 车道映射、渐变转移正确，封闭窗份额下降，重开窗恢复，pre 窗 Rust 两臂相同 |
| 第四类 | signalized_intersection | 300 s，单节点 20 s 两相位。t=60 s setPhaseState(...,RR)，t=150 s 恢复 GR | 相位轮转、红停绿行、控制窗东西穿越归零且均速下降、南北绿灯服务、恢复窗恢复 |
| 第五类 | signal_corridor | 360 s，两个节点。t=80 s 下游 setCurrentPhaseId(2,2)，t=200 s 恢复 1，另有下游 offset=10 派生 arm | 下游错相和恢复、逐车有序路径、同车同周期接续，Rust 与 Java 的 offset 时刻一致 |

## 判定

每个 profile 的 required_checks 是该场景判定器的完整布尔集合。三次 Java 重复记录都通过时为 supported。只有部分 Java 重复通过时为 inconclusive。Rust 门禁失败、Java 全部失败或无 Java 证据时为 not_supported。输入、会话、观测、回复、账本或 profile 完整性缺失时优先为 invalid。

status=preregistered-not-run 表示本次只冻结配置和验收规则。正式运行须另行授权，并在新报告中记录运行前 profile 摘要和运行后证据。
