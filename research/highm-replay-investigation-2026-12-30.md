# highM 批量实验回放兼容性与复跑成本调查（TD-349）

日期：2026-12-30。只读调查现有归档与 `gui/src/replay.rs` 代码路径，并运行相关单元测试；不启动高M训练任务、不改默认路径。

## 现有 highM 归档缺什么

以本机 `runs/vsl211/t975-default/attempt-1/data/` 为例：

- 任务目录 `d100_sdefault_v108_r1/` 有 `task.json`、`case.json` 与日志，`task.json.config` 包含完整可复跑配置（`net`、`net_sha256`、`demand_pct`、`speed_kmh`、`demand_seed`、`client_seed`、`sim_seed`、`repeat`、`port`、`time_step`、`preheat`、`ctr_period`、`max_sim_time`、`throughput_edge`、`init_speed`、`fixed_speed_limit`、`client_mode`）。
- 实际逐窗记录在 `d100_sdefault_v108_r1/20261224_132711_684265_fixed/windows.jsonl`；`analyze.py --replay` 另写 `data/replay/d100_sdefault_v108_r1.jsonl`。两处每行只含 30 s 窗口汇总字段（如 `count`、`edge_s`、`entered`、`lane_max_m`、`pending_*`、`remaining`、`trip_ticks`），**没有逐车位置/速度轨迹**。
- `cases.csv` / `manifest.json` / `analysis.json` 是批量汇总，同样没有逐车样本。

因此 highM 批量归档不能直接作为双实验逐车回放入口的数据源；只凭汇总也无法反推车辆位置。

## 可选路径与成本

1. **关联已有轨迹**：当前只有研究包/正式直连观察器归档（`record.json` + `net.xml` + `samples.jsonl`，例如 `runs/research1164/`、`runs/v040_formal/`）带逐车位置；highM 批量任务目录没有逐车采样，无法无损关联。不能用其它网络/其它策略归档冒充。
2. **按 task.json 配置单独复跑采集**：
   - 本机已有一个 Rust highM 任务记录时间戳 `13:27:10 → 13:27:47`（约 37 s；`wall_seconds` 未填，仅作本机坐标），历史端到端全回合中位约 64–85 s（环境事实）。
   - 要得到逐车样本需在复跑时打开直连协议逐 tick 采样（`benchmarks/experiments/observer.py` 的模式）或扩展训练客户端采集；任务数量 × 每回合采样与磁盘开销需按实际规模评估，本次未新增采集实现。
   - 复跑记录必须显式标注来源（`rerun`/`is_rerun`、`-repro` 命名或 `source` 字段）；回放在元数据显示 `原始记录` 或 `复跑/重采集（来源：…）`，不冒充原始记录。

## 回放入口核对与本次改动

`gui/src/replay.rs` 读取单次运行目录（或只含一个运行的归档根）时：

- 必须核对 `record.json`（`run_id`、`timing.tick_s`、可选观测起止 tick）、`net.xml`（可解析并与另一侧 `StaticView` 完全一致）、逐车 `samples.jsonl`（每行整数 tick 递增、`t` 与 `tick×tick_s` 容差 1e-5、`vehicles` 对象、有限 speed/position，越界/畸形报行号）以及时间轴（共同观测范围、缺帧与跳转）。
- 两侧采样间隔不一致或路网不匹配即拒绝；只有单侧缺轨迹时仍可核对元数据并明确可用分析范围，不提供逐车播放。
- 新增：识别 highM 批量/任务汇总目录（`cases.csv`、`analysis.json`、`replay/`、`progress.jsonl`、`windows.jsonl` 或 `task.json`/`case.json`），返回明确提示“仅汇总统计，可用分析范围为逐窗指标、任务配置与原始文本日志，不支持逐车回放；如需逐车回放须另行复跑并归档 record.json+net.xml+samples.jsonl”。
- 新增：`record.json` 的 `rerun`/`is_rerun`/`source`/`origin`/`source_policy_log`、相邻 `task.json` 的 `rerun` 或 `run_id` 以 `-repro` 结尾时标为复跑/重采集并显示来源。
- 真实归档核对：`runs/research1164` 与 `runs/research1166v3` 配对回放（tick 2..=2401、无缺帧、tick 300 有车）；`runs/v040_formal` 的 Java/Rust 正式归档配对回放；`runs/vsl211/t975-default/attempt-1` 返回汇总范围提示而非 `record.json 缺少`。相关回归见 `gui/src/replay.rs` 测试 `real_*`、`summary_only_highm_archive_*`、`rerun_records_are_labeled_*` 与 `gui/src/experiment/tests.rs::continuous_acceptance_edit_config_run_compare_replay_export`。
