# 候选交付包脱离开发目录联合验收（TD-353 / TD-355）

日期：2026-12-30。候选代码提交 `d0803d3baaee3a4ea7c2f059b73b274b753d9897`（`git rev-parse HEAD` 于打包时；本文件与工单/日志归档随后另行提交文档变更，不改代码）。

## 打包产物

由 `python scripts/package_research.py --out D:/tmp/liikesim_accept_pkg2` 在仓库根构建，运行环境 Windows x64、Python 3.12.10、PowerShell 7.6.9、cargo 1.97.1：

| 包 | 文件 | ZIP SHA-256 | 包内关键指纹 |
|---|---|---|---|
| 服务端 | `liikesim-rs-0.4.0-win64.zip` | `da2fea297640964a44903d1396552a4d4639ca6034d5651c870dcd1c6631f15b` | `liikesim-rs.exe` `85fb6478…604a16` / 1,703,936 B；11 条目 |
| GUI | `liikesim-gui-0.4.0-win64.zip` | `f200bf9adf61769ca8397790a2a01bd05b321c94bc1afd0d73a4622f47bf2e56` | `liikesim-gui.exe` `7ab6e659…ce9e92` / 13,907,968 B；横幅 `发行版 0.4.0 / crate 0.1.0 / commit d0803d3baaee…`；6 条目 |
| 研究包 | `liikesim-research-0.4.0-win64.zip` | `cb5ef84131288a3b4ae4379b4b48cdfe8d2ff3c6e761787230f724724a8e6f6f` | 102 条目：服务/GUI exe、`traj_diag.exe`、`vsl_observe.exe`、七张主路网+两个需求变体、合成预注册/工具、Python 脚本与说明 |

三个 ZIP 的 `SHA256SUMS.txt` 逐条与实际字节核对一致，归档文件集合与清单双向一致。

## 脱离开发目录实测

解压到 `D:/tmp/liikesim_accept_run/{rs,gui,research}`，命令工作目录为 `D:/tmp/liikesim_accept_run/cwd`（开发目录之外），清空 `LIIKESIM_*` 与 `LS_*` 环境变量。结果（完整脚本日志在本机 `.scratch/td-consume-346-355/acceptance.log`）：

| 验证项 | 结果 |
|---|---|
| 研究包 v4 快速实验 `research run/check/recompute`（工作目录在包外） | `run` 完成、`check` 输出 `ENGINE VERIFIED v4 smoke only`、`recompute` 输出 `OFFLINE engine unchecked`，全部 exit 0 |
| 包内样本加载与只读配置检查 | `synthetic/v1/check.py --check` 五份全 `[OK]`；`synthetic/v5.check --check` `[OK]`；`multi_io_validation.py` Rust-only 静态/复现/两臂全过（`"ok": true`） |
| 包内主路网生成器 | `multi_io_validation` 静态核对通过，生成字节与 canonical `networks/multi_entry_exit_highway.xml` 一致（单元测试） |
| GUI 内置样例与主路网 | `liikesim-gui.exe --help` 横幅匹配；`--bench 20` 用包内 `sample/m4_with_dcp.xml` exit 0；`--net …/networks/multi_entry_exit_highway.xml --bench 20` exit 0 |
| GUI 真实窗口冒烟 | `liikesim-gui.exe --net …/sample/m4_with_dcp.xml --smoke-seconds 1 --smoke-speed 4` exit 0（avg_fps 54.7、accepted_frames 33、vehicles 2） |
| highM 依赖预检（缺训练程序/训练 Python/仿真器目录） | 各单独与组合模拟均 exit 1，定位缺项并给出 `LIIKESIM_TRAINER`/`LIIKESIM_TRAINER_PYTHON`/`LIIKESIM_SIMULATOR_DIR` 与命令行配置方式 |
| 缺观察器 | 包副本重命名 `vsl_observe.exe` 后预检 exit 1，定位观察器路径并给配置提示 |
| 缺 JRE/JAR | highM 默认检查仍 exit 0 并提示“跨引擎对照可选依赖缺失（不影响 Rust highM 实验）”；`--feature cross-engine` exit 1 并给出 `LIIKESIM_JAVA`/`LIIKESIM_JAR`/`--java`/`--jar` 配置方式 |
| 无需外部资产的功能仍可用 | 外部依赖全部指向缺失路径时，`synthetic/v1/check.py --check` 与 v4 快速实验仍 exit 0；`--feature ramp` preflight exit 0 |
| 保存重开与连续链路 | GUI 自动测试 `experiment::tests::continuous_acceptance_edit_config_run_compare_replay_export` 通过（可写副本编辑→保存重开、场景/种子保存重开与计划、失败历史/暂停/续跑、对比导出与切换实验、双实验有轨迹回放与汇总归档范围） |

## 同一候选版本的完整门禁

在候选代码 `d0803d3` 上运行 `python tools/gate.py --full --jobs 4`：**15/15 PASS**。关键实测：

- `build` exit 0 / warnings 0；Rust 测试 1173 passed / failed 0 / ignored 1；`test_names` 通过；`python`（tests/ 全量 unittest）通过。
- `g1` 逐字节 `447232A8E869E9EF03A76674C119223303E93D9254E70B9DE29FD424AB920EAB` / 89,437,420 B（与 `PROJECT_REFERENCE.md` §2.3 基线一致）。
- `proto_smoke` 211/211、分节和一致；`corpora` 7/7；`bands` 7 项进带且指纹 `024c5c7c0b66…`。
- `switches` `LS_* == 36`；`deps` Cargo 零 diff；`churn` 人写 +138/−19；`api_surface` exit 0；`doc_sync`/`self_test` 通过。
- GUI 测试：`cargo test --manifest-path gui/Cargo.toml --locked` 464 passed + 2 main。

## 未验证项与边界

- 本次没有重新做人工交互式桌面逐项走查；GUI 侧由自动连续验收测试、无窗面板渲染、真实窗口 1 s 冒烟和 `--bench` 覆盖。
- 本次没有运行新的正式 Java 矩阵或 RL 训练；跨引擎结论沿用既有报告（`FORMAL_V5_REPORT.md`、`RAMP_CROSS_ENGINE_REPORT_V4.md` 等）的适用范围，不外推 highM 七项带。
- 候选包只验证到构建/解压/运行/复核，不属于正式发布（发布需另行确认）；包内不含外部课程资产，按 `scripts/research_usage.md` 说明配置。
