# 并行 episode 吞吐验收（T-1045，2026-12-25）

- 运行代码基线：`d863c56`（T-1043 基线）+ 本票 `parallel_episodes.py` 工作树（提交后代码同内容）
- 固定配置：`--mode baseline`、highM、`--max-sim-time 3600`、`--preheat 180`、`--ctr-period 30`、`--seed 42`
- 口径：每回合独立服务进程/端口/`--output`/服务端 `--result-dir`；训练程序不修改；每回合结果签名比较忽略 `episode`/`wall_seconds`。
- 对照基线：`benchmarks/alignment/BASELINE.md`（T-1043）。

## 运行命令

```powershell
foreach ($n in 1,2,4,8) {
  python benchmarks/alignment/parallel_episodes.py `
    --out .scratch/alignment-throughput-20261225/n$n `
    --episodes $n --parallel $n `
    --max-sim-time 3600 --preheat 180 --ctr-period 30 --seed 42 --port-base 7450
}
```

## 吞吐结果

| N | 总墙钟 s | episodes/hour | 相对 N=1 | 完成/失败 | 每回合确定 | 端口释放 | 服务端峰值 MB | 训练程序峰值 MB |
|---:|---:|---:|---:|---:|---|---|---:|---:|
| 1 | 42.239 | 85.23 | 1.00× | 1/0 | True | True | 147.47 | 333.86 |
| 2 | 59.358 | 121.30 | 1.42× | 2/0 | True | True | 147.25 | 333.89 |
| 4 | 69.440 | 207.37 | 2.43× | 4/0 | True | True | 147.71 | 333.95 |
| 8 | 84.984 | 338.89 | 3.98× | 8/0 | True | True | 146.95 | 333.89 |

结论：本机 20 逻辑核上，8 路并行把吞吐从 85.23 提升到 338.89 episodes/hour（3.98×），但**不是线性扩展**；所有回合结果确定、端口全部释放。T-1043 同机基线测得 N=8 为 422.26 episodes/hour（4.48×），与本次差异属运行负载波动；两处数字分别以各自报告为准，不把 N 倍当承诺。

## 失败清理验收

用 `--episodes 1 --parallel 1 --max-sim-time 3600 --timeout 1 --port-base 7470` 触发训练程序超时：

- 退出码 1；`summary.json` 保留 `failed=1` 与 `error=TimeoutError('trainer timed out after 1.0s')`；
- 进程树被杀、端口 7470 未监听，`ports_free_after=True`；
- 失败结果不冒充完成，聚合文件仍写出。

## 边界

- 默认 `baseline` 是训练程序的无学习基线负载，用于吞吐/确定性/清理验收；`--mode train` 可运行，但训练方法收益与多场景评价归 T-1052，本 runner 不证明“训练有效”。
- 单回合确定性比较 `episodes.csv` 去掉身份/计时字段后的签名；并行吞吐受 CPU/内存/OS 调度影响，需同机对照。
- 不把并行吞吐写进阻断门禁；原始运行目录在 `.scratch/`，不入库。
