# liikesim-rs 后来者指南

写给两类人。第一类是第一次拿到这个软件的学生。第二类是接手维护的人。
学生只需要发行包，不需要源码、Rust 或 Python 工具链。维护才需要仓库。
本文只放入口、选择和汇总。验收数字、开关语义、协议明细各归其源文档，文中给出路径。

文中路径按仓库书写。`liikesim-rs` 包的 `docs/` 下只有 `README.md`、`PROJECT_REFERENCE.md`、`CODE_WIKI.md`、`wiki/socket-api.md` 与 `wiki/reverse-map.md` 五份，清单以 `scripts/package_dist.ps1` 为准。其余文档只在仓库里。

## 1. 三个包怎么选

下载页是 <https://github.com/Penumbra-Noviter/LiikeSim-rust/releases>。

| 包 | 适用场景 | 内容 |
|---|---|---|
| `liikesim-gui-<版本>-win64.zip` | 看仿真、编辑路网、在界面里跑实验 | `liikesim-gui.exe`、样例路网、字体许可 |
| `liikesim-rs-<版本>-win64.zip` | 用训练程序跑实验，用法与原版 jar 相同 | `liikesim-rs.exe` socket 服务、启停脚本、`docs/` |
| `liikesim-research-<版本>-win64.zip` | 跑跨引擎、合成路网和 highM 实验 | 前两个包的可执行文件，加观察器、七张主路网、实验脚本与预注册 |

每个包解压后都有《使用说明.md》、《后来者指南.md》、`BUILD_INFO.txt` 和 `SHA256SUMS.txt`。图形版包与研究包另带 `wiki/gui-guide.md` 图形版图文手册及配图。三个包的文件清单以 `scripts/package_dist.ps1`、`scripts/package_gui_dist.ps1` 和 `scripts/package_research.py` 为准。研究包根目录另有 `server-build.txt`，记录服务端 `liikesim-rs.exe` 的构建信息。
先用 `SHA256SUMS.txt` 核对文件，再确认 `BUILD_INFO.txt` 的提交号与下载页一致。
下载页另有 `liikesim-baselines-<版本>.zip`，只有接手维护的人需要，用法见第 6 节。它只有 `runs/`、`BUILD_INFO.txt` 和 `SHA256SUMS.txt`。

## 2. 第一回合

### 2.1 只想看仿真

1. 解压 GUI 包，双击 `liikesim-gui.exe`。窗口打开随包的样例路网 `sample/m4_with_dcp.xml`。
2. 点顶栏的 **播放**。车辆开始移动，右侧曲线随之更新。
3. 要看训练程序的路网，改用命令行 `.\liikesim-gui.exe --net "<路网.xml>"`。明文 XML 与 base64 包装的 XML 都能打开。

### 2.2 跟着训练程序跑

1. 解压 `liikesim-rs` 包，在包根目录打开终端，运行 `.\liikesim-rs.exe serve --net "<路网.xml>" --dt 0.1 --port 7000`。终端出现 `[liikesim-rs] listening on 127.0.0.1:7000`。
2. 另开一个终端，按原版参数运行训练程序 `main.py`。`--simulator_dir` 仍指向含 `simapp-socket.jar` 的目录。训练程序只检查这个文件存在，不启动它。
3. 结束时在服务终端按 Ctrl+C。

这一步需要训练程序和它的 Python 3.8 环境，见第 3 节。

### 2.3 不装外部环境，先跑通一个实验

1. 安装 Python 3.12，确认终端里 `python` 可用。
2. 完整解压研究包。双击 `liikesim-gui.exe`，打开 **实验任务**。
3. 选 **ramp_merging 研究包** 与 v4，填一个尚不存在的目录，点 **新建并运行**。
4. 运行结束后打开该目录下的 `data/report.md`。单次运行的 `status` 为 `valid`。没跑完整跨引擎矩阵时 `verdict` 为 `invalid`，这是预期结果。

## 3. 仓库之外的资产

原版 Java 程序、训练程序和逆向事实源不属于本仓库，也不随发行包分发。它们是课程资产，向课程方或上一任维护者索取。

| 资产 | 用途 | 没有它时 |
|---|---|---|
| 原版 jar，`simapp-1.0.2.jar` 与 `simapp-socket.jar` | 跨引擎对拍 | Rust 单引擎实验、GUI、强化学习训练照常可用。跨引擎对拍不可用 |
| JRE，`jre/bin/java.exe` | 运行原版 jar | 同上 |
| 训练程序 `训练程序/main.py` 与 Python 3.8 环境 `venv38` | 强化学习训练与 highM 端到端实验 | ramp_merging 快速实验与合成路网的 Rust-only 校验不需要它 |
| 逆向事实源 `<RS>` | 复核「原版源码事实」类引用 | 行为层验收不依赖它 |
| `numpy` | 只有 `policy_runner.py` 需要 | 其余实验脚本只用标准库 |

本实现对齐的 jar 版本以 `PROJECT_REFERENCE.md` §7 的 SHA256 为准。
研究包默认解压到与 `jre`、`simapp-socket.jar`、`venv38`、训练程序目录同级的子目录，这样不用配置。
放在别处时，用 `LIIKESIM_TRAINER`、`LIIKESIM_TRAINER_PYTHON`、`LIIKESIM_SIMULATOR_DIR`、`LIIKESIM_JAR`、`LIIKESIM_JAVA` 指定路径。
不确定缺什么时先跑 `python -B benchmarks/vsl/preflight.py --feature all`。依赖齐全时它打印一行 `依赖齐全` 并以 0 退出。有缺失时它列出缺失项与对应的配置方式，并以非 0 退出。包外依赖缺失时给出的路径，是没有设置环境变量时的默认查找位置，也就是本包所在目录的同级。包内文件缺失时给出的是包内路径。

## 4. 不要动的东西

- 默认轨迹指纹 G1。改动不应改变默认路径行为时，它必须逐字节不变。权威值在 `PROJECT_REFERENCE.md` §2.3。
- `runs/` 下的基准文件：`highM_decoded.xml`、`orig_sock_highM/`、`orig_dist/`、`r5/base.csv`、`r5/final.csv`、`b37_stopped_hold*.csv`。它们是 G1 与轨迹验收的输入和证据，不在 Git 里。`runs/highM_decoded.xml` 与 `runs/orig_sock_highM/traj.csv` 可从发行版基准包恢复，其余删了要重新采集。完整保护表在 `AGENTS.md` §6。
- `networks/` 下的主路网与索引。指纹记录在 `networks/README.md`。
- `LS_*` 环境变量开关。清单在 `CODE_WIKI.md` §6。新增开关要仓库负责人批准，默认关闭。
- `Cargo.toml` 与 `Cargo.lock` 里的依赖。gate 的 `deps` 段会拦下新增依赖。

## 5. 常见坑

- **端口 7000 被占用**。服务只监听 `127.0.0.1:7000`，同一时刻只服务一个连接。先停掉旧进程（`scripts/stop_sim.vbs`），或换端口并同步改训练程序的 `--socket_port`。
- **`cargo build` 报 exe 被占用**。`liikesim-rs.exe` 或 `liikesim-gui.exe` 还在运行。先结束进程再构建。
- **原版 jar 第一次 `start` 失败**。每个新 jar 进程的第一次 `start` 都返回 `开启仿真失败：null`，重试一次即可。不重试会看到 `未识别车辆类型` 的假象。
- **原版 jar 第二次 `start` 后提前停止**。同一 jar 进程的第二次 `start` 不重置 `endTime`，仿真在第一次跑的时长处静默停止，不报错。要跑更长就重启 jar 进程。
- **原版跑到一半 `getSimulationTime` 回到 0**。原版换道时发生 NPE，整场景被重置。每次 `simulationStep` 后用 `getEdgeIdList` 判断，返回 `[]` 就丢弃该段并重 `start`。
- **原版 jar 在启动目录写出 `communication_log/` 与 `conf/`**。启动 jar 时把工作目录设到 `runs/`。
- **`JAVA_HOME` 指向别的 JDK**。跨引擎工具优先用 `JAVA_HOME` 下的 java。原版按 Java 8 运行，用 `LIIKESIM_JAVA` 显式指向 `jre/bin/java.exe`。
- **合成路网验证工具的 `--with-java` 要显式传 `--jar` 与 `--java`**。`tools/multi_io_validation.py` 和引用其默认值的验证工具，这两个参数的默认值是一个固定路径，在别的机器上不存在。这些文件的字节被 v1–v7 预注册的哈希锁定，改动会让 `check.py --check` 失败，所以保留。
- **改了 `src/` 下的 `.rs` 文件后提交被拒**。`CODE_WIKI.md` 的行数标记漂移了。先跑 `python scripts/doc_sync.py --write` 再提交。
- **提交被文档门禁拒绝**。pre-commit 会跑 `doc_sync`、`doc_standards_check`、`pool_cleanup_check`、`kickoff_gate`，清单以 `scripts/pre-commit.sh` 为准。按报错指出的文件与行号改。改代码前 `TO-TICKETS.md` 活跃表里要先有 🔄 工单。

原版 jar 的完整起停规程在 `wiki/tools.md`〈兼容对拍（原版对照）〉。

## 6. 维护线：从源码构建与验证

前置只有两样。Rust edition 2024 与 Cargo。Python 3.12，脚本只用标准库。

1. 克隆仓库，运行 `scripts/install-hooks.bat` 安装 pre-commit 钩子。钩子不在 Git 里，换机器或重新克隆后要重跑。
2. 构建。`cargo build --release`。GUI 是独立的 crate，在 `gui/` 下执行 `cargo build --release --locked`。
3. 测试。`cargo test --release`。两套 Cargo 测试一次跑完用 `python tools/local_verify.py`。
4. 提交前跑 `python tools/gate.py --fast`。
5. 发布前，或改了仿真机理后，跑 `python tools/gate.py --full`。要求全部段 PASS，且 G1 逐字节不变。按第 6 步只放回两个文件的克隆没有历史批次证据，给命令加 `--skip-runs-refs`，它跳过文档里对那些文件的引用检查。
6. 新克隆没有 `runs/`。从下载页取上一个发行版的基准包，解压并核对 `SHA256SUMS.txt`，再把其中的 `runs/` 复制到仓库根。它只有两个文件，是第 5 步里 G1 与 `bands` 两段读取的输入。

## 7. 规则与记录在哪

- `AGENTS.md` 是维护者与 agent 的执行规矩。文档分工在 `DOCUMENTATION_STANDARDS.md`。
- 已立项工作在 `TO-TICKETS.md`。未立项的候选在 `TECH_DEBT.md`。
- 决策记录是 `reference/` 下的 ADR。验收标准与当前状态在 `PROJECT_REFERENCE.md` §2.2。技术明细在 `CODE_WIKI.md` 与 `wiki/`。
- 开工前先读 `AGENTS.md` §2。已否证的捷径在 `DEV_LOG.md` 与 `devlog/`，重查机理前先翻。

## 8. 发一版

1. 升仓库根 `VERSION`，同步 `README.md` 的当前状态行与各使用说明里的版本示例。两个 crate 的版本号各自独立，不跟着发行号走。
2. 在干净的工作树上运行 `python scripts/package_research.py --out dist/<版本>`。目标目录必须**尚不存在**（脚本 `exist_ok=False`，重打换目录名）。它产出三个 ZIP、各自的《使用说明.md》与 `SHA256SUMS.txt`。同一目录再运行 `python scripts/package_research.py --baselines --out dist/<版本>`，产出 `liikesim-baselines-<版本>.zip`。它打包 `gate --full` 读取的两个本地产物，同样须在干净工作树上生成。
3. 解压 ZIP 冒烟。至少跑一次 2.3 节的实验与 `liikesim-gui.exe --help`。
4. 写 `dist/<版本>/RELEASE_NOTES.md`。以上一版为模板，要含发布提交、`gate --full` 结果、G1 指纹与三个 ZIP 及基准包的 SHA256。
5. 打注解 tag，推送分支与 tag，在 GitHub 建 Release 并上传三个 ZIP 与基准包。Release 正文以上一个 GitHub Release 为基准写主要更新。

## 9. 已知边界

- 八项验收里六项进带。未进带的两项与原因见 `PROJECT_REFERENCE.md` §2.2。按 ADR-11 保持默认标定，不为进带重调参数。
- 只有 highM 路网有轨迹验收带。其他路网的跨引擎结果支持方向与排序一致，数值等价没有验证。
- GUI 没有复刻原版 JavaFX 的全部编辑器模块。缺口清单在 `research/gui-gap-and-roadmap-2026-12-21.md`。
- 多场景强化学习训练复验（T-1058）暂停，需要训练资源。
