# highM 固定限速响应实验

拥堵状态下的控制能力见 [T-1168 Rust 配对矩阵](congestion/REPORT.md)、[预注册与复核命令](congestion/PREREGISTRATION.md)、[T-1169 跨引擎基准可比性验证](congestion/flow/REPORT.md)、[T-1170 恒 108 需求扫描与独立复验](congestion/capacity/REPORT.md)及 [T-1171 120% 需求短时限速跨引擎对拍](congestion/flow120/REPORT.md)；0.5.0 第一阶段的形成/消散四状态对照见 [T-1184 四状态与形成期/消散期响应](congestion/states/REPORT.md)；0.5.0 第二阶段的 highM 需求时间结构（4 派生场景、恒 108/14-17 反馈/预定时脉冲）见 [T-1188 需求时间结构与干预收益](demand_structure/REPORT.md)。

跨研究的离线审计与预分析见 [TD-358 现有控制权限收益机会审计](EXISTING_PERMISSIONS_AUDIT.md) 与 [TD-357 已知偏差对策略迁移预分析](DEVIATION_SCALE_PREANALYSIS.md)；0.5.0 第三阶段逐车 VSL 确认矩阵见[预注册](per_vehicle_vsl/PREREGISTRATION.md)与[报告](per_vehicle_vsl/REPORT.md)，分路段差异化限速确认矩阵见[预注册](segment_vsl/PREREGISTRATION.md)与[报告](segment_vsl/REPORT.md)，匝道流量控制确认矩阵见[预注册](ramp_control/PREREGISTRATION.md)与[报告](ramp_control/REPORT.md)。0.5.0 控制研究收尾结论（第三阶段协同控制不启动并关闭、T-1058 保持暂停与重启约束）见 [control-research-0.5.0-conclusion-2026-12-30.md](../../research/control-research-0.5.0-conclusion-2026-12-30.md)。

**策略可辨识性实验**见[预注册方案与开发回放](PREREGISTRATION.md)。新场景独立存放，默认场景库保持原样。正式矩阵已于批次 273 运行，结果与独立复核见[FORMAL_RESULTS.md](FORMAL_RESULTS.md)。

[实验就绪度调研（2026-12-24）](../../research/experiment-readiness-2026-12-24.md) · [首批立项决策 ADR-25](../../reference/adr-25-39.md#adr-25)

实验设计见 [PLAN.md](PLAN.md)。使用仓库根目录运行，建议 Python 3.12，仿真与重放只依赖仓库已有 Rust 工具链。训练客户端依赖本机配套训练程序和它的 Python 环境，未随本仓库分发；研究包已携带本页 highM 脚本、canonical `networks/highM.xml` 与 `vsl_observe.exe`，外部训练程序/Python/Java 按同级目录或 `LIIKESIM_*` 环境变量解析，详见 [研究包使用说明](../../scripts/research_usage.md)。

## Rust 需求场景库（T-972）

先按下节编译服务端和观察器，两者都须包含 ADR-23。仓库根目录执行以下 PowerShell 命令，每份计划使用新目录。

~~~powershell
foreach ($seed in 7,17) {
    $out = "runs/my_arrivals/ds$seed"
    python benchmarks/vsl/sweep.py --plan "benchmarks/vsl/scenarios/highM-$seed.json" --out $out --jobs 2
    if ($LASTEXITCODE) { throw "sweep failed" }
    python benchmarks/vsl/analyze.py $out --replay
    if ($LASTEXITCODE) { throw "replay failed" }
    python benchmarks/vsl/analyze.py $out
    if ($LASTEXITCODE) { throw "analysis failed" }
}
~~~

每份计划固定 100% 需求、默认交互种子和客户端种子 42，90/108 km/h 各两次。两次独立起服只检查复现，不能当成两个需求样本。比较场景时按 demand_seed 分开读取 cases.csv 和 summary.csv。

- 计划字段 `demand_seed` 可省略或填 `"default"`，保留原轨迹和目录名。显式值用无前导零的十进制 u64 字符串，如 `"0"`。任务 ID 和目录追加 `_ds0` 等后缀。
- `LS_DEMAND_SEED` 只传给 Rust 服务和回放观察器。manifest、case、task.config 和分析输出记录需求种子。用新目录复跑，旧版二进制可能忽略此变量。
- 交互种子仍由 `seeds` 指定；`seeds` 与 `demand_seed` 使用同一 canonical 文法（`"default"` 或无前导零十进制 u64，`"0"` 保留），`"007"` / `"²"` 一律拒绝。泊松到达和入口实际投放存在受阻顺延差异。跨引擎工具只接收默认需求场景，Java 随机源仍不可控。
- 计划 schema 数据、默认选项与 formal timing 的唯一 owner 是 `benchmarks/vsl/plan_defaults.json`；`plan_contract.py` 与 GUI（`include_str!` + `serde_json`）读取同一文件，`sweep.py` / `cross_engine.py` / `scenario_library.py` / `analyze.py` 只做适配。非法 timing、非对象 timing 与额外 timing key 在两侧一致抛 `ValueError`；GUI `plan_json` 形状由 `tests/test_plan_contract.py` 与 GUI 测试经共享文件校验。
- 运行证据、任务状态原子发布与 server 生命周期由 `benchmarks/vsl/run_contract.py` 统一提供（`hash_file` / `validate_run_folder` / `effective_summary` / `write_task_status` / `port_open` / `wait_port` / `kill_tree` / `ServerProcess` / `start_server`；四个 runner 统一 `with rc.start_server(...)`，不得 inline `Popen`/poll/kill，`tests/test_run_contract.py` 扫描守护。任务执行状态迁移（queued→running→validating→done/failed）、`case.json` 与命令环境分离由 `benchmarks/vsl/task_executor.py` 的 `TaskLaunch` / `execute_task` 统一提供，`cross_engine.py` 已接入；`sweep.py` 等被 `inputs.json` 冻结的驱动保持原字节。新拥堵式封条矩阵驱动复用 `benchmarks/experiments/sealed_matrix.py`（`sealed_cell` / `run_stage` / `freeze_json`），已冻结的 `congestion/flow|flow120|capacity/run.py` 不改写。

## 需求场景库与划分（T-976 / ADR-25）

场景清单在 `benchmarks/vsl/scenarios/catalog.json`，校验/展开工具在 `benchmarks/vsl/scenario_library.py`。每个场景把 highM 的主线（路段 1）与匝道（路段 5）需求按三个既定时段分别缩放，并独立指定需求种子与交互种子：

- 三个时段按 carInput 文档顺序对应 `0–900`、`900–2700`、`2700–3610` 秒；`mainline_pct` / `ramp_pct` 可为单个正整数（三段相同）或长度为 3 的正整数列表。缩放沿用 `(volume * pct + 50) // 100`；全部 100 时返回原始路网字节（默认不变）。
- 目录分 `train` / `validation` / `test` 三个集合（当前 9 / 4 / 4 个场景）。校验以**取整后的六个有效 `carInput.volume` + `demand_seed` + `interaction_seed`** 为输入签名：同一签名跨集合或集合内重复、场景 id 重复都会被拒绝；仅标签或百分比写法不同但有效输入相同也会被识别（例如标量 `100` 与 `[100, 100, 100]`）。
- 场景定义不含策略（策略当前由固定限速列表表示）：对同一场景换 `--speeds` 生成的不同计划共享同一个场景定义与输入签名，任务目录 `sc<id>_s<交互种子>_v<限速>_r<重复>`，路网文件 `sc<id>.xml`。任务记录与分析输出携带 `scenario_id` / `split` / `mainline_pct` / `ramp_pct`，分析器逐项与 manifest 场景核对；`demand_pct` 固定记 `100` 作为兼容旧分组轴的占位值（实际初始需求由六个体积决定）。两个种子均用 `default` 或无前导零的十进制 u64 字符串。
- `mainline_pct`/`ramp_pct` 与 `demand_seed` 的组合由服务端 `LS_DEMAND_SEED` 与实际路网共同决定，交互种子走 `LS_SEED`；`plan.with scenario` 不得同时写旧的 `demands` / `seeds` / `demand_seed`。旧计划格式与默认 54 回合路径不变。
- 跨引擎与比较工具拒绝场景计划/任务（Java 随机源不可控，首轮不做跨引擎场景配对）。

~~~powershell
python benchmarks/vsl/scenario_library.py validate
python benchmarks/vsl/scenario_library.py list --split validation
python benchmarks/vsl/scenario_library.py plan train-time-rise-d7-idefault --speeds 108,90 --out runs/my_scenario/plan.json
python benchmarks/vsl/scenario_library.py plans --split validation --speeds 108,90 --out-dir runs/my_scenario/validation
~~~

`plan` / `plans` 只写新文件（拒绝覆盖既有计划）。生成的计划按既有的 sweep → replay → analyze 三步复跑，例如：

~~~powershell
python benchmarks/vsl/sweep.py --plan runs/my_scenario/plan.json --out runs/my_scenario/run-1 --jobs 1 --port 7210
python benchmarks/vsl/analyze.py runs/my_scenario/run-1 --replay
python benchmarks/vsl/analyze.py runs/my_scenario/run-1
~~~

## VSL 逐车诊断（T-977）

`examples/vsl_trace.rs` 以 0.1 s 网格记录多段限速计划下的 RSU 命令/广播状态，以及逐车控制区归属、latch（apply 相位）、路段/连接器相位、速度、车型、前车间距和共享车型上限；`benchmarks/vsl/vsl_diagnostics.py` 读取 trace，报告按车道/车型/跟驰状态分层的覆盖分母、应用与清出延迟、速度响应及缺失项。OBU 下行接收事件不在协议中暴露，报告为 `unobservable`；`latched` 只证明 kernel 的 apply 开关，不证明 OBU 实际收包。

~~~powershell
cargo build --release --locked --example vsl_trace
python benchmarks/vsl/vsl_diagnostics.py --out runs/my_diag --coverage-reference runs/vsl209/coverage_rust/coverage.json
python benchmarks/vsl/vsl_diagnostics.py --out runs/my_diag_multi --multi-switch
~~~

默认计划是 108→60→108（各 120 s，与既有短探针对账）；`--multi-switch` 是 108→60→108→90→108（各 120 s）。`--schedule` 可给任意连续 0.1 s 网格段；`--sample-dt` 默认 0.1 s，范围 [0.1, 1.0]（1 s 响应窗口径）且须整除计划末尾；trace 样本须为完整连续网格，缺行判错；`--coverage-reference` 对账不一致时 exit 1。schedule 的 Python 校验唯一 owner 是 `benchmarks/vsl/schedule_contract.py`（exact keys、0.1 s 网格、limit≥0、从 0 连续）；`trip_runner` 在写盘/起进程前拒绝 Rust observer 会拒绝的输入，`vsl_diagnostics` 与 `trip_runner` 共用同一实现。Rust 两个 observer 共享 `examples/common/mod.rs`：同一严格解析、限速命令走 `try_rsu_set_speed_limit` 的 typed 结果（不解析显示串），`vsl_trace` 每 sample 调一次 `Simulator::vsl_vehicle_states()` 批量快照（`VslVehicleState` 命名字段），`vsl_vehicle_state` 与之同义。`latched` 只证明 kernel 的 apply 开关，不证明 OBU 实际收包；`leader_gap_m` 为同 `(edge,lane,pos,id)` 顺序最近物理前车间距，对账复用 `vsl_coverage` 的 1 s 网格与统计函数，协议 f32 速度差异容差 1e-4 m/s。`type_cap_ms` 为按车型共享上限：同型车仍 latch 时全局上限不恢复不代表单车 clear 未发生。诊断输出拒绝覆盖既有目录。

## 固定/反馈控制策略（T-978）

`benchmarks/vsl/control_policy.py` 定义梯级限速 `[60,70,80,90,100,108]` km/h 上的 `fixed` 与 `feedback` 策略（固定 108 复现旧基线；feedback 按上一窗 BSM `mergeMeanSpeedMs` 滞回：`<14` 降一档、`>17` 升一档，带内/缺失保持）。`policy_runner.py` 复用训练程序的 `LiikesimEnv` 做观测、时钟、重置、奖励与逐窗日志，只增加策略选择、服务器起停与落盘；以项目 Python（3.12 + numpy）运行，`--trainer-dir` 指向本机训练程序目录。每窗日志沿用训练程序 schema，另写 `policy.json`、`config.json`、`summary.json`。

~~~powershell
python benchmarks/vsl/policy_runner.py --out runs/my_fixed108 --scenario train-time-rise-d7-idefault --policy fixed --fixed-speed 108 --port 7230 --compare-log runs/vsl219/time-rise/sctrain-time-rise-d7-idefault_sdefault_v108_r1/20261224_163809_920685_fixed/windows.jsonl
python benchmarks/vsl/policy_runner.py --out runs/my_feedback --scenario train-time-rise-d7-idefault --policy feedback --feedback-low 14 --feedback-high 17 --port 7232
python benchmarks/vsl/policy_runner.py --replay-log runs/my_feedback/windows.jsonl --policy feedback --feedback-low 14 --feedback-high 17 --out runs/my_feedback/replay.json
~~~

- `--compare-log` 忽略墙钟字段并将浮点按 9 位小数比较（不同 Python/numpy 版本求和差约 1e-13）；退出码 1 表示不一致。
- `--replay-log` 从日志的 reset/window observation 重放动作，逐窗核对；动作被篡改即退出 1。
- feedback 仅作工程基线，不宣称优于固定 108；固定 108 的退出数/奖励须与旧基线一致（容差内）。
- 运行环境需有 numpy 与训练程序目录；训练程序文件不被修改。未给 `--scenario` 时用 `--net` 原文件与 `--ls-seed`/`--ls-demand-seed`（`default` 或十进制 u64）。

## 旅行成本与跨场景统计（T-979）

`examples/trip_observe.rs` 跑固定或日志动作计划，写逐车 `trips.jsonl`（入口/出口 tick、主线/匝道、完成/未完）、30 s `windows.jsonl`（出口、路段 4 通行时间、车辆秒、入口等待、队列）与控制期 `observer.json`。`trip_runner.py` 生成新目录；`trip_analysis.py` 以 `(preheat_s, max_s]` 为统一统计期核对车辆守恒/车辆秒并按 `(scenario_id, repeat)` 配对比较（重复键、无效、缺配对、零出口均排除；n≥2 才给配对 t 区间）。同一场景/策略/种子/统计期的不同 `repeat` 是**确定性重复**，只保留最低 repeat 号并记入 `deterministic_duplicates`，不增加独立样本量（T-1001 / TD-280）。配对的两侧必须有相同的 `(preheat_s, max_s]` 统计期；不一致记入 `period_mismatches` 与 `unpaired`（reason=`period_mismatch`），不产生配对（T-1002 / TD-281）。

~~~powershell
cargo build --release --locked --example trip_observe
python benchmarks/vsl/trip_runner.py --out runs/my_trip --scenario train-time-rise-d7-idefault --fixed-speed 108
python benchmarks/vsl/trip_runner.py --out runs/my_fb_trip --from-policy-log runs/vsl220/feedback/windows.jsonl
python benchmarks/vsl/trip_analysis.py summary runs/my_trip
python benchmarks/vsl/trip_analysis.py compare runs/my_trip runs/my_fb_trip --target-policy feedback-14-17 --reference-policy fixed-108
~~~

入口等待为 `deferred_total` 车辆秒（不逐车归属）；主线/匝道按首次出现边判定；`max_s` 为删失截尾；`completed_in_period_mean_s` 仅统计控制期内完成且控制期内停留，零出口时为 `None` 并排除出配对均值。`compare` 在无效 run、重复键、缺配对或 `n_pairs=0` 时 exit 1；`--from-policy-log` 缺省取日志目录 config 的 `net`（无场景时）与 `max_s`，固定策略经 `control_policy.normalize_policy` 校验。

## 复跑

先确认端口 7210 起的一段连续端口空闲。输出目录必须是新目录，旧数据不会被覆盖。

~~~powershell
cargo build --release --locked --bin liikesim-rs
cargo build --release --locked --example vsl_observe
python benchmarks/vsl/sweep.py --out runs/my_vsl --jobs 3 --port 7210
python benchmarks/vsl/analyze.py runs/my_vsl --replay
python benchmarks/vsl/analyze.py runs/my_vsl
python -m pytest -q tests/test_vsl_sweep.py tests/test_vsl_analysis.py
~~~

- sweep.py 默认沿用 tools/e2e_restart_smoke.py 的本机位置。可用 --trainer、--python、--simulator-dir、--exe、--net 覆盖。--net 指原版 Base64 包装的 highM XML。输入序列应为 438、1650、438、150、500、150。只修改六项 carInput.volume，75% 取 329、1238、329、113、375、113，125% 取 548、2063、548、188、625、188。
- 每个任务单独起服，训练客户端 fixed 模式、CPU、Python seed 取计划 `client_seed`（默认 42，经 `--seed` 传入并记录在 `task.json`/`case.json`）。清除继承的 LS_* 环境变量，仿真端按计划设置 LS_SEED 和 LS_DEMAND_SEED。多进程会争用 CPU，耗时列不可作性能基准。每个训练进程超时 600 秒。失败时保留目录并以非零退出，不会用零值填缺项；检查该任务的 client.log 和 server.log。修复后在新目录重新运行。
- 重放使用同一源码构建的观察程序，不改变仿真库。每窗口的出口辆数须完全一致、末段耗时之和差值不得超过 0.001 秒。还核对每窗口车辆守恒。逐步核对训练程序错误状态和时刻，逐窗核对目标限速。三种子只覆盖车辆交互变化。
- manifest.json 记录输入文件指纹与矩阵。各任务的 case.json 记录服务、训练命令与路网指纹，含本机路径。原始数据留在本地。更换训练环境时需一并保留依赖版本及训练程序源码。

## 可选取任务子集（ADR-22）

不传 `--plan` 时上节命令仍跑完整 54 回合（目录键 `d100_sdefault_v108` 等不变）。要跑子集，写一个
`plan.json` 并传 `--plan`；时序是只读的（与重放/校验一致的 0.1 s / 180 s / 30 s / 3600 s / 出口 4 / 初速 108）：

~~~json
{
  "schema_version": 1,
  "experiment_id": "my-exp",
  "template": "highM",
  "engine": "rust",
  "demands": [100],
  "seeds": ["default"],
  "speeds": [108],
  "repeats": 1,
  "client_seed": 42,
  "timing": {"time_step": 0.1, "preheat": 180, "ctr_period": 30,
             "max_sim_time": 3600, "throughput_edge": 4, "init_speed": 108, "fixed": true}
}
~~~

~~~powershell
python benchmarks/vsl/sweep.py --out runs/my_subset --plan plan.json --jobs 1 --port 7210
python benchmarks/vsl/analyze.py runs/my_subset --replay
python benchmarks/vsl/analyze.py runs/my_subset
~~~

- 每个任务目录同时写 `task.json`（planned `config` 与 `effective` 实测值分离；status =
  queued / running / validating / done / failed / cancelled；只有 `validation.ok=true` 且退出码 0
  才是 `done`）。`formal` 只给标准时序；短冒烟会标 `smoke`，不进正式统计。新目录键带 `_r<重复号>`。
- `client_seed`、`seeds`、`demand_seed` 三者独立：分别传给训练客户端 `--seed`、仿真端 `LS_SEED`
  与仿真端 `LS_DEMAND_SEED`；`task.json`/`case.json`、manifest 与分析校验都会核对三者一致。
- 运行追加 `progress.jsonl` 结构化状态事件（`event=task|run`，含 index/total/status/exit_code），
  供 GUI 或脚本读取；任何失败保留目录并以非零退出，不用零值填缺项。
- `analyze.py` 对部分矩阵写 `analysis.json`（expected / present / missing / invalid / complete），
  缺项在 dashboard 头部明示且退出非零；单任务也可独立校验与汇总。没有 108 对照时 `summary.csv`
  的 `*_delta` 为空并标 `baseline_missing`，不伪造配对。默认 54 回合与旧结果目录仍可读。
- 观测记录/计划字段的完整契约见 `reference/adr-13-24.md` ADR-22 与 `benchmarks/vsl/task_record.py`。

## 跨引擎对照与 VSL 覆盖探针

~~~powershell
# Rust 侧三档矩阵（3 个交互种子）
python benchmarks/vsl/cross_engine.py matrix --plan cross_rust.json --out runs/vsl209/cross_rust --jobs 3 --port 7240
# 原版 Java：plan.engine=java、seeds=["uncontrolled"]、repeats=3；首个进程用 7000，其余自动生成端口变体 jar
python benchmarks/vsl/cross_engine.py matrix --plan cross_java.json --out runs/vsl209/cross_java --jobs 3 --port 7010
# 把既有的完整运行目录（含 launch.json）收编为 task.json（写前重新校验）
python benchmarks/vsl/cross_engine.py record --root runs/vsl209 --engine java --demand 100
# 逐窗对照（可传多个根目录；输出 cross_windows / cross_pairs / cross_summary / compare.json）
python benchmarks/vsl/compare_engines.py runs/vsl209 runs/vsl209/cross_rust --out runs/vsl209/comparison
# 108→60→108 短探针（smoke，不进入正式统计；区间 120 s，每 1 s 采样）
python benchmarks/vsl/vsl_coverage.py --engine rust --out runs/vsl209/coverage_rust --port 7030
# 重复波动判定：按任务汇总控制期出口，Welch 95% 区间 + 固定种子置换检验
python benchmarks/vsl/repeat_stats.py runs/vsl209/comparison/cross_windows.csv --engine java --demand 100 --target 90 --reference 108
~~~

- Java 原版每个正式回合独立 JVM 进程与独立工作目录；`--port 7000` 时使用原 jar，其它端口
  自动生成端口变体 jar（只改 AppLauncher 端口常量）。`sim_seed` 记 `uncontrolled`，
  重复号代表独立样本，**不做同种子配对**。Rust 用 `LS_SEED` 区分车辆交互种子。
- Java 共用主机并发运行时，墙钟/步耗时字段会受 CPU 争用影响；它们只记在任务记录里，
  不作性能结论。耗时对照仍用原版独占运行的交替配对基准（`benchmarks/2026-12-17-paired/`）。
- `compare_engines.py` 按窗口序号对齐 Java/Rust（不按种子），列出可比字段
  （限速/目标/广播、出口、路段 4 通行时间、奖励分解、区域速度、停车）与不可比字段
  （墙钟、种子配对、未落盘逐车轨迹等）。
- `repeat_stats.py` 只做重复层面的统计：每个任务先汇总 114 个控制窗得到出口/奖励/停车，
  再给每档 n/均值/样本 sd/极差、Welch 95% 区间与 20000 次固定种子置换检验；它不替代
  正式逐窗校验（`compare_engines.py` 已校验）。
- `vsl_coverage.py` 记录四层：目标下发、RSU 广播（`getRsuReceivedBsms` 批次状态）、
  控制区（路段 3 全部 + 路段 2 末 100 m）车辆、实际速度；按车道与车型聚合。
  原版 RSU 在首个仿真步之后才激活，探针先走一步再设初速——否则 `setRsuSpeedLimit`
  会返回“RSU does not exist or is inactive”。

## 动态限速响应跨引擎对照（T-1161 / T-1162）

- **v1**：[预注册](dynamic_response/PREREGISTRATION.md) · [报告](dynamic_response/REPORT.md) · [驱动](dynamic_response/run.py)（Java n=3，`conflict`）
- **v2**：[预注册](dynamic_response/v2/PREREGISTRATION.md) · [报告](dynamic_response/v2/REPORT.md) · [驱动](dynamic_response/v2/run.py)（Java n=9，`supported`；Java 经隔离隐藏桌面启动，不弹前台窗口）

~~~powershell
python benchmarks/vsl/dynamic_response/run.py runs/dynamic_response_v1 --jobs 3
python benchmarks/vsl/dynamic_response/run.py runs/dynamic_response_v1 --check
python benchmarks/vsl/dynamic_response/v2/run.py runs/dynamic_response_v2 --jobs 3
python benchmarks/vsl/dynamic_response/v2/run.py runs/dynamic_response_v2 --check
~~~

直连协议在同路网、同调度下比较 Java 与 Rust 的多段动态限速（108→60→108→90→108，固定 108 对照，各 600 s、1 s 采样），门禁与判据见预注册；输出目录不复用。需要隐藏 Java 窗口时用 `benchmarks/experiments/server.py` 的 `start_server(..., hidden_desktop=True)`（Windows，见 `benchmarks/experiments/hidden_desktop.py`）。`server.py` 与 `hidden_desktop.py` 已包含在 v2 的 `inputs.json` 指纹内（本机 `runs/dynamic_response_v2/inputs.json`），改动会让 v2 `--check` 失配；需改行为时新建版本，不改冻结驱动。

## 读数

打开 dashboard.html 可切换需求、指标、种子和配对差值。cases.csv 每行一个回合，summary.csv 每行一个需求和限速组合。后缀 _min、_max 是种子范围，_delta 是同需求同种子减 108 后的均值，_higher、_lower 统计严格大于、小于对照的种子数。相同值两者都不计。所有比较使用未舍入值。

| 字段 | 含义 |
|---|---|
| demand_pct / speed_kmh / seed | 计划输入百分比、RSU 目标限速、仿真交互种子 |
| exits / flow_vph | (180, 3600] 内路段 4 的出口车数及等效每小时流率 |
| trip_s / edge4_s | 同一批离网车，从首次入网到离网的平均秒数 / 仅路段 4 的平均秒数 |
| queue_mean_m / queue_p95_m / queue_max_m | 每步在有效车道上取最大排队长度，报告时间均值、最近秩 P95 和峰值，单位米。沿用 queue_stat 的几何与停驶定义 |
| pending_mean / pending_peak / pending_end | 入口顺延总车数的时间均值、峰值和末值。与路内排队分开 |
| entered / remaining | 控制期实际投放数 / 仿真结束时路网内车辆数 |
| stops / congestion / reward | 客户端停车事件总数、拥堵扣分总量和窗口平均奖励 |
| merge_ms / vsl_ms | 合流区和控制区的客户端平均速度，单位 m/s |
| wall_s | 客户端该回合耗时，单位秒 |

旅行时间不计成功投放前的等待，也不包含到结束仍未驶出的车辆。比较载荷时必须同时看入口顺延与在网剩余量。这里的限速是下发动作，车辆实际响应沿用 wiki/vsl.md 所述机制。
