# AGENTS.md —— liikesim-rs 项目行为规矩

> 本文件是**项目级行为规矩**，继承全局 `$DSH_HOME/AGENTS.md`（不重复其内容）。
> 项目**事实/决策**在 `PROJECT_REFERENCE.md`，**技术细节**在 `CODE_WIKI.md`，
> **做过什么**在 `DEV_LOG.md`，**待办**在 `TO-TICKETS.md` / `TECH_DEBT.md`。

## 1. 项目性质（决定了工作方式）

- **基线与确定性**：Git HEAD 是回滚基线。涉及仿真默认路径时记录 `src/sim.rs`、
  `src/sim/demand.rs`、`src/sim/vsl.rs`、`src/halt.rs` 的哈希，默认路径不应改变时以 G1
  轨迹逐字节一致为最终证据。
- **验收状态唯一来源**：8 项口径、当前数值和目标带只读 `PROJECT_REFERENCE.md` §2.2。涉及机理的改动
  重跑完整 7 项轨迹验收。默认构建应保持确定性，行为不应改变时要求 G1 逐字节一致。

## 2. 开工前检查

1. 核对 Git HEAD、已有改动和本次范围。纯文字维护直接核对受影响内容，不要求工单或批次日志。
2. 开发任务查看对应活跃工单。涉及机理时检索相关既有否证与基线，换道、合流、入口和 VSL 另查 `wiki/constraints.md`、`wiki/vsl.md`。
3. **用户点名 `project-kickoff` 时，先读该 skill 的「读取协议」命中的 `references/` 再开工；只读主文件不等于执行流程。** 工序不可减免：审查/方案工件与候选→票映射落盘、工单登记、首个 commit、独立复核、收尾。「全自动」只决定确认节奏，不减免工序；**拒绝/降级候选属于范围变更，须用户裁决并留理由**。`scripts/kickoff_gate.py`（pre-commit）机械要求代码提交前存在 🔄 活跃工单；事故记录见 `DEV_LOG.md` 批次 351。

## 3. 改动纪律

### 3.1 标定项与源码事实

本实现有多处**刻意偏离源码的标定补偿**（`min_gap_extra`、`entry_gap_extra`、
`ZIP_APPROACH_ZONE`、`adjustSpeed` 复刻）。规矩：

- 将影响默认结果、协议语义或研究结论的偏离标明为标定项，并在 `PROJECT_REFERENCE.md` 记录事实和证据。
  优先沿用现有配置。确需新增 `LS_*` 开关须用户明确批准，默认关闭并登记到 `CODE_WIKI.md` §6。
- 发现源码事实与本实现不符时，先做最小可证伪实验，再决定是否修改默认行为。不要为了保留每个历史候选而新增开关。

### 3.2 改动与归因

- 新机制先测是否实际生效，再用完整验收指标和护栏判断。多配置对比使用现有分析工具，不凭单项指标拍板。
- 一次只改一个会影响结论的机制。若只是整理、搬移或文案修订，按受影响范围验证，不套用机理改动流程。

### 3.3 诊断优先于调参

遇到"哪一层在卡"的问题，**先设计诊断计数器**再动手（`SimStats` 是范例：
第 7 轮 8 个换道计数器一个比值就推翻了上一轮主线，成本是一次 `traj_diag`）。

### 3.4 逐车道对照必须两侧同口径

连接器样本的 `edge` 归属**两侧相反**：原版 `is_transfer=1` 时**保留 `from_edge/from_lane`（上游）**、
`position` 是**连接器进度（正数）**；**本实现**才是记 `to_edge`（下游）+ 负 `pos` 的一方。
只按 `is_transfer` 过滤会系统性抬高本实现的车道占用。
用 `tools/lane_band_profile.py` / `lc_matrix.py`（已默认两侧都剔）或
`lane_occupancy.py` 的 B/C 口径。

## 4. 批次出口门

按改动风险运行最小充分验证。仓库专属硬门仍以 `tools/gate.py` 为准。

1. **仿真机理或默认路径**：记录受保护源码哈希，运行 `python tools/gate.py --full`，并核对 G1 与完整 7 项轨迹验收。
2. **协议改动**必须同时通过 `proto_smoke` 与全部 `corpora`，命令见 `DOCUMENTATION_STANDARDS.md` §三。数据格式、生成或发布改动另验相关产物。
3. **普通代码改动**运行受影响测试和关键路径。覆盖率按现有设施和仓库约定执行。
4. **文案、注释、链接和规则维护**核对格式、引用及语义。若改变实际命令、生成逻辑或运行契约，按相应影响验证。
5. 对本次改动构造一个失败输入或状态。风险很低时可用静态核对替代。未执行的检查说明原因，不把未验证写成通过。

保留 `tools/gate.py` 的现有判据，包括依赖零变更、开关登记、构建警告、变更量和公共接口检查。不得通过压行或削弱测试达标。

## 5. 文档职责分工（改文档前先确认写哪个文件）

> 文档分工与已有挂载见 `DOCUMENTATION_STANDARDS.md` §一、§四。改动文档或机械标记时运行 `python scripts/doc_sync.py --check`，同版本钩子或 gate 已覆盖时复用结果。

## 6. 环境事实与坑

| 项 | 说明 |
|---|---|
| 路网 XML | **base64 包装**的 XML，直接读会得到乱码；`network.rs` 负责解包 |
| 训练程序 | `D:\Desktop\ai-course\高速公路_RSU_学生版（本科）\训练程序\main.py`，用 `venv38\python.exe` |
| 端到端 | 必须显式 `--max_episode 1`；端口参数是 `main.py --socket_port` |
| 端口冲突 | 服务端默认 7000；端到端验证脚本用 7021 |
| `cargo build` 失败 | 多半是 `liikesim-rs.exe` 正在运行占用 → 先 `Stop-Process` |
| 耗时基准 | `traj_diag` 3700 s ≈ 2–5 s / CSV 84 MB；端到端一回合实测 64–85 s（中位 ~64 s；负载漂移可达 ~148 s） |
| 开关机制 | 全部走**环境变量** `LS_*`，不是 CLI 参数（清单见 `CODE_WIKI.md` §6） |
| 诊断输出 | `traj_diag` 的 stderr 打 `[stats] SimStats {...}` 与 `[spawn] ...`（口径见 `wiki/data-formats.md` §8.4） |
| 基准数据 | `runs/highM_decoded.xml`（**所有 G1/轨迹命令的输入路网，勿删**）、`runs/orig_sock_highM/`、`runs/orig_dist/`、`runs/r5/base.csv`、`runs/r5/final.csv` **勿删** |
| **`runs/` 清理口径** | **清理规则**：① 只删**未被仓库文档反引号引用**的 `runs/...` 文件——`scripts/doc_sync.py` 的 `check_refs` 会校验文档里的 `runs/` 路径存在性，删了被引用的文件会**当场把 `doc_sync --check` 判红**；② 上表「基准数据」那 5 项与 `runs/b37_stopped_hold*.csv`（G1 逐字节证据）永不删；③ **批次 ≥79 的验收/A-B 证据 CSV 与 e2e 结果目录保留**（哪怕未被文档引用）；④ 删完必跑 `python scripts/doc_sync.py --check` 复核；⑤ 走 `safe-rm.ps1`（回收站可恢复），不用裸 `Remove-Item`；⑥ 空目录同批清。 |
| 原版 jar 起停规程（**在线对拍前必读**；完整操作规程见 `.scratch/parity-m1/spike-orig-online.md` 末节） | ① 起法：`D:\Desktop\ai-course\jre\bin\java.exe -Dfile.encoding=UTF-8 -jar D:\Desktop\ai-course\simapp-socket.jar`，端口 **7000**；`-Dfile.encoding=UTF-8` 不能省。② **每个新进程的第一次 `start` 必失败**（`开启仿真失败：null`），重试第二次才成功；不重试会得到 `未识别车辆类型：{t}`（车型表未载入）的假象。③ **每次 `simulationStep` 后用 `getEdgeIdList` 做哨兵**：返回 `[]` = 原版换道 NPE 把整场景重置了（`getSimulationTime` 回 0），该段断言必须作废 + 重 `start`，否则会误判成"命令把车删了"。④ **两个调用会直接关掉 socket 连接**：`getRsuReceivedBsms`（NPE）与任何**缺必填键**的命令 ⇒ RSU id 直接从路网 XML 取（`rsuName="RSU_1"`），别用命令探。⑤ jar 会在**当前工作目录**写 `communication_log/` 与 `conf/` —— 启动时把 CWD 设到 `runs/`，否则仓库根会多出两个未跟踪目录。 |
| **同一 jar 进程的第二次 `start` 不重置 `endTime`** | 仿真在**第一次跑的时长**处**静默停止**：`simulationStep` 照常返回、`getAllVehiclesInfo` 返空、驱动 loop 正常结束 ⇒ 表现为「跑到 1150 s 但 CSV 只到 ~610 s」，不报错。**要跑更长必须重启进程**（`Stop-Process` → 重新 `Start-Process` → 确认 7000 LISTENING）。判据：`probe.csv` 的 `max(sim_time)` 是否等于 `--end`。 |
| **原版 Java 隐藏桌面启动（Windows）** | 无前台窗口跑原版 Java 用 `benchmarks/experiments/server.py` 的 `start_server(..., hidden_desktop=True)`（实现 `benchmarks/experiments/hidden_desktop.py`：`CreateDesktopW` + `CreateProcessW(lpDesktop)`，stdout/stderr 重定向）；仅 Windows/java 生效，默认仍 `hidden_desktop=False`，jar 字节/JVM 参数/端口/协议与前台启动相同（窗口建在隔离桌面）。首次 `start` 仍可能 `开启仿真失败：null`，1.5 s 后重试一次，失败即判 invalid。**不要改 `benchmarks/experiments/server.py` 与 `hidden_desktop.py`**：它们已纳入 `benchmarks/vsl/dynamic_response/v2/run.py::input_fingerprints` 的冻结指纹（改任一文件会让 v2 `--check` 失配）；需改行为须新建版本/新预注册。 |
| **源文件一律不用 PowerShell 做内容拼接** | 改源文件只用 `edit` 工具 / 编辑器逐块替换；脚本生成器如必须用，**先写临时文件再 `git diff` 确认**，不直接覆写仓库文件。 |
| **含反引号的文本不要用 PowerShell 双引号内嵌 `python -c "…"` 批改** | PowerShell 把双引号字符串里的反引号当转义符：`` `v ``→`\x0b`、`` `b ``→`\x08`、`` `f ``→`\x0c`，并吞掉前导字符。**做法**：批改脚本写成文件（`write` 工具落 `.py` 再执行），文本用 `edit` 工具改；含反引号/中文的 markdown 不要走 `python -c "…"`。**门禁**：`doc_sync --check` 的「文本卫生」段扫全部活跃文档与 `devlog/` 卷（`DocSync.docs()`）的 C0 控制字符与 U+FFFD；「符号引用」段校 `src/<file>.rs::<sym>` 与「`src/<file>.rs` 的 `<sym>`」须在该文件有定义（历史叙述豁免）。 |
| **变异实验/临时改动还原后必须刷新 mtime** | `Copy-Item` **保留源文件 mtime** ⇒ cargo 判定未变更、**不重编** ⇒ 测试跑在变异后的旧二进制上，表现为"源码里明明有 `.round()` 但测试红"或反过来送假绿。还原后必须 `(Get-Item <file>).LastWriteTime = Get-Date`，或 `cargo clean -p liikesim-rs`。 |
| **worktree 并行隔离** | 子智能体**必须在自己的 `.worktrees/<票>` 内改文件**。直接在主工作树改会：(a) 其他并发 worktree 看不到（它们各自 checkout 旧基线）⇒ 下游票会正确报 BLOCKED；(b) 主树改动未 commit 时，`git checkout --` 还原即丢工作。派单 prompt 必须显式写明工作目录，收尾必查主树 `git status` 为空。 |
| **Rust 覆盖率** | 无覆盖率工具时，仿真核心按 `CODE_WIKI.md` §9 用变异实验、完整测试和 G1 佐证。不得把替代证据报成实测百分比。 |
| **worktree / CI 干净克隆没有 `runs/`** | `.gitignore` 有 `/runs` ⇒ 新 worktree / CI checkout 后**没有 `runs/` 目录**，而 `doc_sync --check` 默认校验文档里反引号包住的 `runs/...` 路径存在性。做法二选一：本地 worktree 建 junction `New-Item -ItemType Junction -Path runs -Target 'D:\Desktop\ai-course\liikesim-rs\runs'`；或 CI / 无本地产物环境显式 `python scripts/doc_sync.py --check --skip-runs-refs`（只跳过 `runs/` 引用存在性，G1 / `LS_*` 仍校验；本地默认与 pre-commit 不变）。 |
| **改文档不要用 `Set-Content`/`Out-File` 重写整文件** | 本仓多份文档在工作区是 **CRLF**，git 对象是 LF。`doc_sync.py --write` **只替换标记区、保留原有 CRLF**；一旦用 cmdlet 重写整文件就会得到混行或全 LF ⇒ `git diff` 出现**整文件级**假改动。⇒ 改文档用编辑工具逐块替换，收尾必核 `git diff --stat` 不是整文件级。 |
| **`.scratch/` 是本机工作区，不是可移植证据链**（用户裁决） | 它在本机存在，但 `.gitignore` 有 `/.scratch` ⇒ **不入库**，换机器/重 clone 后不存在。各文档里对 `.scratch/...` 的引用**仅作历史坐标**——用来告诉你去哪台机器的哪个目录找原始产物，**不是可复现的证据链**；引用失效时不要当成文档 bug 去修。**本行不写死处数**；要看当前数就现跑：`git grep -o '\.scratch' -- '*.md' \| Measure-Object -Line`（`git grep -c '\.scratch' -- '*.md'` 给分项）。另：`scripts/doc_sync.py` 的 `SCAN_ROOTS` 不含 `.scratch/` ⇒ **机械门禁对 `.scratch` 引用零覆盖**：这些路径打不打得开，`--check` 永远是绿的，只能靠人判断。裁决理由：扩 `SCAN_ROOTS` 会在 clone 后让这批引用全部变成假阳性，成本远高于收益。 |
| **`.NET` 相对路径写在 `cd` 之后仍落到「启动目录」** | 根因：PowerShell 的 `cd` 只改 `$PWD`，**不改 .NET 的 `Environment.CurrentDirectory`** ⇒ PS cmdlet 用 `$PWD` 解析相对路径（正确落在 worktree），而 `[System.IO.*]` / `[IO.File]::*` 用 .NET CWD（仍是进程启动目录 = 主树）。**判据命令**：`"PS=$PWD"; "DOTNET=$([Environment]::CurrentDirectory)"` —— 两者不一致时**禁止**任何 `[System.IO.File]` 相对路径写。**防法**：变异/还原一律用 `edit` 工具（或只用绝对路径）；还原后跑 `git diff --exit-code -- <file>`（exit 0 = 复原完整）作机械判据，别靠肉眼比对。 |
| **并行 worktree 不要共用 `target`** | 构建类门禁（`cargo build` / `test` / G1 / 冒烟）要么各 worktree **独立 `target`**，要么直接在主树跑；**`runs` junction 相反是安全的** —— 它只被 `doc_sync` 做路径存在性校验读，不参与构建。断开用 `cmd /c rmdir <path>`（只删链接，主树 `target` 完好，断完 `Test-Path` 复核）。共用 `target` 会让增量构建在不同源码间 thrash，导致构建类门禁读到别人的态。 |

> 上述事故展开与逐条实测证据见 `devlog/2026-12-agents-history.md`（`AGENTS.md` §6 原文）。

## 7. 不要重犯（指针，不在此重复内容）

| 主题 | 看哪里 |
|---|---|
| 已否证的捷径与归因（20+ 条） | `DEV_LOG.md` 各轮「否证清单」；`TECH_DEBT.md`「复核关闭」 |
| 不能同开的开关组合 | `PROJECT_REFERENCE.md` §4 #6；`CODE_WIKI.md` §6.3 |
| 已结案的机理问题（停车、`minSafeDistance`、dawdle、节点相位…） | `PROJECT_REFERENCE.md` §4 索引 → `reference/known-differences.md`；旧轮次编号（`DEV_LOG.md` 5.9 / 6.4 这类）见 `devlog/`（按编号 grep 该目录） |
| 口径陷阱（连接器样本、`per_road` 第二个数、归一化误差两套口径、**`laneLength` vs `Road.length`**、**`traj_diag` 与 e2e 不可互换**） | `wiki/data-formats.md` §8（含 **§8.5 / §8.6 / §8.7**）；`PROJECT_REFERENCE.md` §2.2 |
| **原版源码事实的最终仲裁**（行为/错误串/属性表的"到底哪个对"） | `<RS>\decompiled`（CFR；`<RS>` = 外部逆向事实源根目录，映射见 `wiki/reverse-map.md`，锚点见 `PROJECT_REFERENCE.md` §7）。三份反编译的差异见 `PROJECT_REFERENCE.md` §逆向源；类 → 路径表见 `CODE_WIKI.md` §7（`原版类名均在 <RS>\decompiled 下`）。⚠ **其中的中文串是 `\uXXXX` 转义**（如 `"\u6570\u636e\u91c7\u96c6\u70b9"` = `数据采集点`）⇒ 直接 grep 中文**恒 0 命中**，别据此断定"原版没有这句"；按**类名/方法名**定位，再读转义串 |

重查机理前先按主题查上述索引，避免重复已否证的尝试。

## 8. 记录规矩

按 `DOCUMENTATION_STANDARDS.md` §2.2、§2.5、§2.6 记录和归档。仅在有实质经验时写日志。

<!-- pstack:profile -->
## pstack profile
<!-- budget: large -->
Role-to-agent-type choices for pstack runs. Delete a line to use the skill default.
code, prose, judgment: poteto-agent
bug-fix: poteto-agent
perf-issue: poteto-agent
hillclimb: poteto-agent
feature, refactoring: poteto-agent
read-only judge, source sweep: Explore
adversarial review: code-review
research: Research
prototype: Prototype
verification: general-purpose
arena runners: poteto-agent, general-purpose
arena cross-judge pool: code-review, Explore
swarm workers: general-purpose
interrogate reviewers: code-review, general-purpose
<!-- /pstack:profile -->
