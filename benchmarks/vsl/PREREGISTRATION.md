# highM 反馈限速能否降低出行成本？

按 [ADR-34](../../reference/adr-25-39.md#adr-34) 预先登记。当前仅做开发回放。**正式矩阵封存**，不启动训练。实验前记录本文件、[方案](preregistration.json)、[场景](scenarios/preregistered.json) 所在提交和运行二进制指纹。若发现设计错误，另发版本并记录已查看的数据，不能修改本版后重报。

## 开发回放

在仓库根运行。校验目录不会步进仿真。使用原始 highM 和开发种子，避开验证集和测试集。以下 Python 片段在构建后执行，输出目录必须全新。

~~~powershell
python benchmarks/vsl/scenario_library.py validate --catalog benchmarks/vsl/scenarios/preregistered.json
cargo build --release --locked --example vsl_trace
~~~

~~~python
import sys
sys.path.insert(0, "benchmarks/vsl")
from vsl_diagnostics import DEFAULT_SCHEDULE, run_trace

for mode in ("ideal", "phy_mac"):
    env = {"LS_WIRELESS_MODE": mode, "LS_WIRELESS_SEED": "7",
           "LS_SEED": "7", "LS_DEMAND_SEED": "7"}
    for arm in (108, 90, "switch"):
        schedule = DEFAULT_SCHEDULE if arm == "switch" else [
            {"start_s": 0, "end_s": 360, "limit_kmh": arm}]
        run_trace("runs/highM_decoded.xml", schedule, f"runs/dev-{mode}-{arm}",
                  env_extra=env, sample_dt=1.0)
~~~

切档每 120 秒依次命令 108、60、108 km/h。分别检查两种模式的完整网格、区内车辆数、限速持有和解除、车型共享上限、实际速度与跟驰状态。持有表示应用，无法据此统计无线收包率。若无区内样本、缺切档或应用链路无法确认，先停下定位，不从速度相近推断控制无效。两种模式不合并，正式比较限于 Rust Ideal。

## 冻结比较顺序

1. 按 highM 原三段入口量独立调整主线与匝道的百分比。平稳指倍率不随时段变化，突增和集中分别提高主线和匝道中段倍率。按六个取整后的输入量核对旧目录，需求和交互种子也与旧目录隔离。未见仅相对于仓库目录和本次开发回放。
2. 验证集每类一个场景，分别跑 90、108 两个固定档。取三场景平均总成本最低者，精确平局选 108。记录胜者后再打开测试集。反馈低、高阈值沿用已有默认值，不参与选参。由 108 起步，合流区均速低于 14 m/s 降一档，高于 17 m/s 升一档，区间内含端点或缺测则保持。
3. 测试集每类两个场景，各跑恒 108、验证胜者、反馈。若胜者为 108，仅运行并引用同一份固定记录。每个场景内沿用同一输入和种子，每臂一次。固定臂用 `trip_runner.py --fixed-speed`，反馈臂用 `policy_runner.py --policy feedback`（客户端种子 42）保存动作，通过 `trip_runner.py --from-policy-log` 回放其 `windows.jsonl`。两工具均显式指定 `--catalog benchmarks/vsl/scenarios/preregistered.json`，固定臂和在线策略另传 `--scenario`。保留默认策略名，逐场核对路网指纹、种子、动作日志和统计期。
4. 时长 3600 秒，预热 180 秒，30 秒一窗。控制期 (180, 3600] 的成本 C 为 `trip_analysis.summarize_run` 的 `vehicle_seconds + entry_waiting_vehicle_seconds`。前者含已离网车辆在期内的贡献和未完车辆截至终点的贡献，不再加完成行程时长。后者计入口待入，不外推终点之后的等待。另报路段 4 出口数、排队、车辆守恒与限速变化，奖励和停车数仅在有对应观测时附报，缺测不填零。

## 一次性判定

以独立测试场景为等权单位，每场改善为 `100 × (C108 − C反馈) / C108`。在六个配对改善值上用 `trip_analysis.paired_stats` 给出均值和双侧 95% t 区间。验证胜者替换 108 的比较仅作辅助，不改变主裁决。列出逐场结果，不将控制窗或重复运行当独立样本。小样本区间只描述这组设定下的不确定性。

依次命中即停止，未完成矩阵不作中途收益判断。

| 条件 | 结论 |
|---|---|
| 缺配对、重复、种子或统计期不符、守恒失败、非有限数、成本或出口非正等 | 数据无效，定位后按原输入补正，保留失败记录 |
| 任一测试场景反馈出口数较恒 108 减少超过 2% | 无工程收益，触及护栏 |
| 无法估计区间 | 证据不足 |
| 改善区间下界严格大于 1% | 有收益 |
| 改善区间上界小于等于 1% | 无工程收益 |
| 其余，包括下界恰为 1% 且上界更高 | 证据不足 |

1% 是本方案愿意进一步研究的最小相对改善，2% 是可容忍的逐场出口损失，均为事先约定的工程取舍，不是实测值。停止后不追加种子寻找显著性。无收益仅约束本反馈规则、控制权限及场景，不能排除其他策略，更不自动恢复训练。

## 离线复核

正式实验完成后，把验证和测试两阶段的行程观察器输出目录作为独立参数传给 `python benchmarks/vsl/assess_policy.py RUN_DIR [RUN_DIR ...]`。每个目录只传一次，顺序不限。保留原始逐窗记录和逐车账本，仅凭汇总表无法核实种子与车辆守恒。

程序只读取已有记录。输出 JSON 的 `verdict` 取值为 `benefit`（有收益）、`no_engineering_benefit`（无工程收益）、`inconclusive`（证据不足）或 `invalid`（数据无效）。前三种退出码为 0，最后一种为 2。开发短回放应被拒绝。

判定器复算目录内路网文件的摘要，核对各臂申报的观察器摘要和限速计划。它不打开配置中指向外部的文件。正式报告前还须独立复核实际二进制、原始反馈动作日志与场景生成过程。仅凭换档步幅合规无法证明动作由指定反馈规则产生。
