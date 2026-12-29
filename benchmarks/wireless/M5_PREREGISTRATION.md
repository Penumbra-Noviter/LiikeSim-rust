# 无线 M5 验证预注册（T-1177–T-1179，2026-12-29）

依据 [ADR-42](../../reference/adr.md#adr-42) 与 [wireless-gap 调研](../../research/wireless-gap-2026-12-24.md)。本文件在运行 M5 矩阵前冻结参数、有效性检查与报告口径；三项均为**描述性测量/对照**，不设「数值接近即通过」的阈值，不据此调参，不改变默认 `ideal` 模式、`LS_*` 开关或 `Cargo.*`。

## M5a 跨引擎对拍（T-1177）

- 输入：`runs/highM_decoded.xml`（SHA-256 记入 `summary.json`）；输出目录 `runs/wireless_m5/m5a/`（本机，不入库）。
- 参数：`end_time=300 s`、`dt=0.1 s`、`bin_m=10`；Java `simapp-socket.jar` 每臂（本次仅 base 变体）独立进程重复 `3` 次、端口 `7000`；Rust `wireless_probe` 以默认无线种子分别跑 `ideal` / `phy` / `phy_mac` 各 1 次。
- 有效性：Java attempts>0、received>0、`truncated_any=false`（缓存截断即失败）；Rust 探针输出可解析、非空表。失败即停止并保留日志，不替换参数重跑。
- 报告字段：Java 3 次合并分箱表与合并接受率/平均到达时延；Rust 各模式同样指标；Java−Rust 逐箱与合并差（`analysis.compare_tables`）；Java 运行间 `received/attempts`、`match_mismatch`、`delay_over_0_1s` 诊断。已知限制：Java RNG 不可播种、轨迹无法跨臂固定；只按分布/分箱比较，不追求逐包相等。

## M5b 观测/策略/奖励影响（T-1178）

- 输入：canonical `networks/highM.xml`；输出目录 `runs/wireless_m5/m5b/`。
- 参数：`ls_seed=7`、`ls_demand_seed=7`、`client_seed=42`；formal timing（`plan_defaults.json`：dt 0.1 s、预热 180 s、控制窗 30 s、仿真 3600 s）；策略 `fixed`（恒 108 km/h）与 `feedback`（默认 14/17 m/s 滞回）；模式 `ideal` / `phy` / `phy_mac`；每个 (policy, mode) 单元独立服务进程与目录、端口从 7310 起递增。复用 `benchmarks/vsl/policy_runner.py` 与训练程序 `LiikesimEnv` 的观测/奖励口径；`policy_runner --wireless-mode` 把模式传给服务端 `LS_WIRELESS_MODE` 并写入 `config.json`。
- 有效性：每单元 `config.wireless_mode` 与请求一致；`summary.json` 存在且 114 个控制窗（预热 180 s + 3600 s 期末）；窗口日志含唯一 reset、`encoding.valid` 字段齐备；执行失败不静默跳过。
- 报告字段（每模式，与 `ideal` 对比）：`missing_fraction` 与逐 nullable 字段缺失计数、`clip_fraction`；`receivedBsmCount` / `validBsmCount` 合计；`action` 与 `speed_limit_kmh` 分歧窗口数（feedback 策略的主要分歧指标；fixed 策略应恒 0）；观测数值字段平均绝对差；`reward_sum` / `reward_mean` 差、下游出口数与停车事件差。解释边界：各模式反馈闭环会改变交通轨迹（限速下行差异经控制影响车辆），故奖励差是闭环综合差，**不能单独归因为无线收包差**；需归因时另做开环/同动作对照。

## M5c 性能基线（T-1179）

- 输入：`runs/highM_decoded.xml`；输出目录 `runs/wireless_m5/perf/`；工具 `benchmarks/wireless/m5_perf.py`。
- 参数：模式 `ideal` / `phy` / `phy_mac`；时长 `30 / 300 / 600 / 3600 s`；每格全新进程、默认无线种子；记录墙钟（`time.perf_counter`）、采样峰值内存（`psutil` 进程峰值工作集，0.05 s 轮询；短进程仅能采到一次近似）、表汇总（attempts/accepted/rate/mean delay）与 `phy_mac` `# stats` 计数。
- 口径：单机单次采样，机器负载/后台进程会影响墙钟；报告注明测量时无其他本仓库构建任务并行，但同机仍有其他进程，不把单点墙钟当硬性能承诺；不据此声称加速倍数。
- 优化边界（运行前约定）：若 `phy_mac` 3600 s 单次墙钟 ≤ 10 分钟且峰值内存 ≤ 1 GB，则作为研究模式可用性结论记录、不立即做优化；若超出，则记为全回合训练/评价的高成本模式，M5b 若受耗时限制只报告受影响的单元并另立优化票（不在本批改仿真语义）。任何后续优化必须保持 `phy_mac` 输出/确定性或另立 ADR。

## 运行环境与留证

- 所有结果 JSON 写入 `runs/wireless_m5/`（本机）；报告表与结论写 `benchmarks/wireless/REPORT.md`；工具与测试入库（`m5_compare.py` / `m5_policy.py` / `m5_perf.py` / `tests/test_wireless_m5.py`）。
- 已知环境依赖：Java `D:\Desktop\ai-course\jre\bin\java.exe` 与 `simapp-socket.jar`；训练程序 `D:\Desktop\ai-course\高速公路_RSU_学生版（本科）\训练程序`（Python 3.12 + numpy，经 `_proof_harness`/`policy_runner` 默认路径解析）。
