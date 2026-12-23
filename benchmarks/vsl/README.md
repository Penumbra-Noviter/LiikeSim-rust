# highM 固定限速响应实验

实验设计见 [PLAN.md](PLAN.md)。使用仓库根目录运行，建议 Python 3.12，仿真与重放只依赖仓库已有 Rust 工具链。训练客户端依赖本机配套训练程序和它的 Python 环境，未随本仓库分发。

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
- 每个任务单独起服，训练客户端 fixed 模式、CPU、Python seed 42。清除继承的 LS_* 环境变量，仿真端单独设置 LS_SEED。多进程会争用 CPU，耗时列不可作性能基准。每个训练进程超时 600 秒。失败时保留目录并以非零退出，不会用零值填缺项；检查该任务的 client.log 和 server.log。修复后在新目录重新运行。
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
- 运行追加 `progress.jsonl` 结构化状态事件（`event=task|run`，含 index/total/status/exit_code），
  供 GUI 或脚本读取；任何失败保留目录并以非零退出，不用零值填缺项。
- `analyze.py` 对部分矩阵写 `analysis.json`（expected / present / missing / invalid / complete），
  缺项在 dashboard 头部明示且退出非零；单任务也可独立校验与汇总。没有 108 对照时 `summary.csv`
  的 `*_delta` 为空并标 `baseline_missing`，不伪造配对。默认 54 回合与旧结果目录仍可读。
- 观测记录/计划字段的完整契约见 `reference/adr.md` ADR-22 与 `benchmarks/vsl/task_record.py`。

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
