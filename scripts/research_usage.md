# LiikeSim 研究包 · Windows x64

解压完整目录，安装 Python 3.12 并确保 `python` 可用（GUI 可用 `LIIKESIM_GUI_PYTHON` 指定解释器）。运行包内实验时请取消外部 `LIIKESIM_EXPERIMENT_ROOT` 设置。包内已含 `networks/` 七张 canonical 主路网、两个信号交叉口需求变体与五张原版示例网、两份路网口径 profile、highM 与 ramp_merging 的 Python 脚本、合成路网预注册/采样/复核工具、OSM 与 SUMO 两个路网导入器、GUI 图文手册、`target/release/liikesim-rs.exe`、`target/release/traj_diag.exe` 及回放观察器 `target/release/examples/vsl_observe.exe`。

## 随包样本与复核工具

| 样本/能力 | 随包内容 | 说明与边界 |
|---|---|---|
| 七张 canonical 主路网 | `networks/` 下 `highM`、`ramp_merging_into_the_road_network`、`multi_entry_exit_highway`、`consecutive_merge_diverge_highway`、`bottleneck_lane_highway`、`signalized_intersection`、`signal_corridor` | 原始 base64 包装字节；指纹见 `networks/README.md` |
| 两个需求变体 | `networks/signalized_intersection_high_demand.xml`（45/45）、`networks/signalized_intersection_asymmetric.xml`（60/30） | 拓扑/信号沿用单路口，仅改 road1/road3 输入量 |
| 五张原版示例网 | `networks/orig_two_lane_cross`、`orig_three_lane_cross`、`orig_three_lane_t`、`orig_trunk_demo_a`、`orig_trunk_demo_b` | 原版 jar `xml/` 示例经 `tools/import_orig_examples.py` 转换；无 RSU/采集点，只做装载与可复现性核对 |
| 路网导入器 | `tools/osm_import.py`、`tools/sumo_net_import.py`、`tools/net_import_model.py` | OSM `.osm` 与 SUMO `net.xml` 转本格式。OSM 侧在共享节点打断 way、补默认车道/限速、生成 OD 路由，可选 `--dcp`/`--rsu` 与两相位信号；不转行人与自行车，SUMO `tlLogic` 不转 |
| GUI 图文手册 | `wiki/gui-guide.md` 与 `wiki/gui-guide/*.jpeg`、`wiki/liikesim-architecture.svg` | GUI 顶栏「帮助」菜单直接打开；也可用 Markdown 阅读器按相对路径读图 |
| 路网口径 profile | `benchmarks/vsl/networks/multi_entry_exit.json`、`consecutive_merge_diverge.json` | 计划用 `"network": "benchmarks/vsl/networks/<id>.json"` 引用，`sweep.py` 按 profile 生成训练程序命令行 |
| 合成路网静态校验与最小运行 | `tools/multi_io_validation.py`、`consecutive_merge_diverge_validation.py`、`bottleneck_lane_validation.py`、`signal_intersection_validation.py`（及 v2–v5）、`signal_corridor_validation.py`、`multi_io_validation_v6.py`、`signal_corridor_validation_v7.py` | 默认只跑 Rust；`--with-java` 才需要外部 jar/JRE |
| 合成路网预注册只读校验 | `benchmarks/model_validation/synthetic/v1`–`v7` 的 `check.py`、`profiles/`、`PLAN.md` | `python benchmarks/model_validation/synthetic/v1/check.py --check` |
| 合成矩阵执行与离线复核 | `benchmarks/model_validation/synthetic/matrix/{run.py,evidence.py}` 及依赖模块 | `--mode smoke` 仅 Rust；`--verify` 纯离线；正式 Java 矩阵须显式授权且需外部 Java |
| ramp_merging 跨引擎预注册 | `benchmarks/model_validation/ramp_cross_engine/preregistration*.json` | v2–v4 为当前版本链，v1 为历史基线 |

历史验证报告（`benchmarks/model_validation/*.md`）、原始运行记录与 `.scratch/` 中间产物仅保存在开发目录，不随包分发。

## 运行环境依赖

- **ramp_merging v2/v3/v4 快速实验与归档复核**：仅需 Python 3.12，不需要源码、Cargo、Java 或训练程序。
- **highM 固定限速/训练客户端实验、策略与跨引擎实验**：需要外部课程资产，不随研究包分发：
  - 训练程序目录与 Python 3.8 环境：`高速公路_RSU_学生版（本科）\训练程序\main.py`、`venv38\Scripts\python.exe`；
  - 仿真模拟器目录（训练程序只检查其中的 `simapp-socket.jar` 是否存在）；
  - 跨引擎（Java）另需 `simapp-socket.jar` 与 JRE（`jre\bin\java.exe`）；
  - `policy_runner.py` 另需系统 Python 3.12 环境中有 `numpy`。
- 默认把研究包解压到上述外部资产所在目录的**同级子目录**（例如 `D:\Desktop\ai-course\liikesim-research-1.1.1-win64`，与 `jre`、`simapp-socket.jar`、`venv38`、`高速公路_RSU_学生版（本科）` 同级）即可直接运行，无需额外配置。若放在其它位置，可用环境变量 `LIIKESIM_TRAINER`、`LIIKESIM_TRAINER_PYTHON`、`LIIKESIM_SIMULATOR_DIR`、`LIIKESIM_JAR`、`LIIKESIM_JAVA` 覆盖，或在命令行用对应参数指定（Java 也接受 `JAVA_HOME/bin/java.exe`，优先于同级 `jre/`；预检与正式运行同一解析）。

## GUI

双击 `liikesim-gui.exe`，打开「实验任务」：

- **ramp_merging 研究包**（默认）：选 v4（v2/v3 用于历史对照），固定使用自带的匝道合流路网、低需求、108 km/h 和默认种子，使用新目录并点击「新建并运行」，完成后查看 `data/report.md`。归档目录可整体搬移。
- **highM 实验**：配置需求/限速/种子或场景后点击开始；启动前自动运行 `benchmarks/vsl/preflight.py` 检查训练程序、训练 Python、路网、观察器等依赖，缺少时显示具体路径与对应的 `LIIKESIM_*`/命令行配置方式。可按功能单独检查：`--feature highm`（默认，Rust）、`--feature cross-engine`（追加 JRE/JAR）、`--feature ramp`（仅 Rust 快速实验）、`--feature all`。包外依赖缺失时给出的路径，是没有设置环境变量时的默认查找位置，也就是解压目录的同级。包内文件缺失时给出的是包内路径。

在 **highM 实验** 中将场景设为「无」，填写「当前地图」或点击「打开任意路网需求编辑」保存派生副本。可同时选择 75%、100%、125%。每档都按文件中每条 `carInput` 的非负整数流量独立四舍五入。若已在编辑器中调整流量，想直接使用保存值，实验只选 100%。

多出口路网可以编辑和缩放需求。完整的固定限速回放仍要求 `RSU_1`、可统计排队的车道和路段 4 单出口。

## 命令行

在解压目录打开终端（示例路径请换成可写的新目录）：

~~~powershell
python -B -m benchmarks.experiments.research run "D:\results\attempt-1" --profile v4
python -B -m benchmarks.experiments.research check "D:\results\attempt-1"
python -B -m benchmarks.experiments.research recompute "D:\results\attempt-1"
~~~

highM 固定限速实验与回放（`preflight.py --feature cross-engine` 可额外核对 JRE/JAR；`--feature ramp` 只核对 Rust 快速实验依赖）：

~~~powershell
python benchmarks/vsl/preflight.py
python benchmarks/vsl/preflight.py --feature cross-engine
python benchmarks/vsl/sweep.py --out "D:\results\highM-1" --plan "benchmarks/vsl/scenarios/highM-7.json" --jobs 1
python benchmarks/vsl/analyze.py "D:\results\highM-1" --replay
python benchmarks/vsl/analyze.py "D:\results\highM-1"
python benchmarks/vsl/scenario_library.py validate
~~~

固定/反馈策略与跨引擎（需对应外部依赖）：

~~~powershell
python benchmarks/vsl/policy_runner.py --out "D:\results\policy-1" --policy fixed --fixed-speed 108
python benchmarks/vsl/cross_engine.py matrix --plan "D:\results\cross-plan.json" --out "D:\results\cross-1" --jobs 1 --port 7000
python benchmarks/vsl/compare_engines.py "D:\results\cross-1"
~~~

将示例路径换成可写的新目录。失败记录保留，重试请换目录。成功后查看 `data/report.md` 和 `data/metrics_by_run.csv`。单次运行的 status 为 valid 表示观察成功，正式矩阵判定 invalid 属预期。单次结果不能证明策略收益或跨引擎一致性。

粘贴旧目录后，「读取并严格校验」核对程序、输入摘要、记录、报告并复算指标。「离线复算」可在归档程序缺失时核对样本和指标。两者均不执行归档中的程序。请保留完整归档和对应版本研究包，文件摘要无法证明来源可信。历史动态响应 v2 的离线复算与需携带原样本的正式矩阵仍建议在完整开发工作区执行。
