# AGENTS.md —— liikesim-rs 项目行为规矩

> 本文件是**项目级行为规矩**，继承全局 `$DSH_HOME/AGENTS.md`（不重复其内容）。
> 项目**事实/决策**在 `PROJECT_REFERENCE.md`，**技术细节**在 `CODE_WIKI.md`，
> **做过什么**在 `DEV_LOG.md`，**待办**在 `TO-TICKETS.md` / `TECH_DEBT.md`。

## 1. 项目性质（决定了工作方式）

- **git 仓库（2026-11-26 起）**：`.git` 已有提交历史，`master` 为工作分支。
  **基线 = `git rev-parse HEAD` + `src/sim.rs` SHA256 双记**：git 给可 diff/可回滚的基线，
  SHA256 给「默认路径本不该变」的逐字节证据（两者互补，都要记）。
  开工前记录 `git rev-parse HEAD` + `Get-FileHash src\sim.rs`，收尾再各记一次；
  改动面 = `git diff --stat <基线>`，默认路径未变则以**轨迹字节哈希**为最终证据。
  > **2026-12-16（批次 110）起 SHA256 双记的对象扩面**：默认路径的行为也落在
  > `src/sim/demand.rs`（需求投放）、`src/sim/vsl.rs`（RSU/VSL/BSM）、`src/halt.rs`（停驶谓词）
  > ⇒ 纯搬移后 `src/sim.rs` 的哈希必然变化，此时**逐字节证据以 G1 轨迹为准**，
  > 并同时记这三个文件的 `Get-FileHash`（三者本不该变）。
- **验收只有一组硬指标**（8 项，见 `PROJECT_REFERENCE.md` §2），计数分**两套口径**：
  **轨迹 7 项 = 6/7；e2e 第 8 项最新实测 = −6.0457（2026-12-16，HEAD 5217a22；批次 88 改默认后未重测旧值 −6.0837）⇒ ✗ ⇒ 八项口径 6/8**
  （轨迹侧：`rsu_mean_halting`、`stop_events`、ramp、merge、`lane_changes`、edge1 注入率六项在带内；
  `mean_vehicle_count` 一项仍 ✗（归因见 §2.2 与 `devlog/2026-12-project-reference-history.md` 的历史取证）；
  ⇒ **逐项现值、目标带与余量一律以 `PROJECT_REFERENCE.md` §2.2 为唯一权威处；本文件只留计数
  与指针，不抄逐项数值**）。**报数时必须说清是哪一套**——批次 51 就因两边各写一套（3/7 vs 3/8）被评审记为不一致。
- **✓ 项的余量极薄**：**任何机理改动都必须重跑全部 7 项轨迹验收**，不能只看你改的那一项
  （当前余量与验收状态以上 `PROJECT_REFERENCE.md` §2.2 为唯一权威处，不在此抄数字）。
- **默认构建确定性**（sd = 0）。若改动本不该影响默认路径，必须**逐字节相同**——
  这是最强的"没有回归"证据，比数值接近更有说服力。

## 2. 开工前 preflight（顺序固定，约 5 分钟）

1. 读 `TO-TICKETS.md` 活跃工单 → 认领（📝 → 🔄），确认自己做的事在工单范围内。
2. 读 `TECH_DEBT.md`「复核关闭」表 → **确认自己不是在做已关闭的项**。
3. 读 `DEV_LOG.md` 各轮「否证清单」+ `PROJECT_REFERENCE.md`「已知差异」→
   确认方向没被前几轮否证过。**这是本项目最省时间的一步**：历轮已否证 25+ 条捷径
   （2026-12-14 起批次 74 及更早的节已分卷到 `devlog/`，检索入口 = `devlog/INDEX.md`）。
4. 读 `PROJECT_REFERENCE.md` §2.3 基线，记录 `src/sim.rs` SHA256。
5. 若涉及换道/合流/入口，先读 `wiki/constraints.md` §3「关键实现约束」与 `wiki/vsl.md` §5「VSL 语义」。

## 3. 改动纪律

### 3.1 标定项 vs 源码事实必须分清

本实现有多处**刻意偏离源码的标定补偿**（`min_gap_extra`、`entry_gap_extra`、
`ZIP_APPROACH_ZONE`、`adjustSpeed` 复刻）。规矩：

- 新增任何偏离源码的行为，**必须在代码注释与 `PROJECT_REFERENCE.md` 里标注为标定项**，
  并给环境变量开关（`LS_*`），不得伪装成源码事实。
- 反过来：发现源码事实与本实现不符时，**先实现为默认关闭的开关 + 实测**，
  再决定是否入默认（见第 4–7 轮：`LS_LC_YIELD`、`LS_LC_PROB`、`LS_LC_RESET_GAIN` 全部实测后未入默认）。

### 3.2 一次只改一件事 + 必须有量化归因

- 新机制先量**绑定率/生效占比**，再决定是否为它牺牲标定点
  （第 6 轮后车让行绑定率仅 1.9% 就这么被否掉的）。
- 多配置对比用 `tools/accept_error.py` 排序，不要凭单项指标拍板。
- **不要为了凑单一指标而牺牲其它护栏**——第 4 轮「需求等比放大」已证「密度能凑，机理凑不出」。

### 3.3 诊断优先于调参

遇到"哪一层在卡"的问题，**先设计诊断计数器**再动手（`SimStats` 是范例：
第 7 轮 8 个换道计数器一个比值就推翻了上一轮主线，成本是一次 `traj_diag`）。

### 3.4 逐车道对照必须两侧同口径

连接器样本的 `edge` 归属**两侧相反**：原版 `is_transfer=1` 时**保留 `from_edge/from_lane`（上游）**、
`position` 是**连接器进度（正数）**；**本实现**才是记 `to_edge`（下游）+ 负 `pos` 的一方。
只按 `is_transfer` 过滤会系统性抬高本实现的车道占用。
用 `tools/lane_band_profile.py` / `lc_matrix.py`（已默认两侧都剔）或
`lane_occupancy.py` 的 B/C 口径。

## 4. 批次出口门（收尾前必须过，不满足不宣告完成）

> 本节是**全局 `AGENTS.md` §二 2「默认出口门」的本仓具体化**（基线记法、必绿门禁、逐字比的硬常量）。
> **两节冲突时以本节为准**，全局那份只补本节没覆盖的面。
> 沿用旧名「变更出口门」时曾与全局同名不同内容 ⇒「过了出口门」这句话不可验证（2026-12-03 改名）。

1. **基线固定**：开工前 `src/sim.rs` SHA256，收尾复核；若默认路径本不该变，**逐字节相同**。
2. **真实验证**：`cargo build --release` 干净 + `cargo test --release` **全绿**
   （当前测试数以 `CODE_WIKI.md` §9 为准，此处不写死数字），
   且本轮改动过机理时重跑 `r5_accept.py` 的 7 项并贴表。
3. **Falsify 快审**：对本次改动构造 1–3 个失败输入/状态并给出结论。本项目已验证过的坑：
   概率公式 `exp` 溢出、`gap2pred≈0` 除零、`pos<0` 渲染、连接器 `pos` 语义、
   环境变量取负/极大值。
4. **关键路径运行**：跑一次 `traj_diag`（约 53 s）或端到端 `--max_episode 1`（约 64–85 s，中位 ~64 s）。
5. **diff 越界硬检查**：新增开关是否登记进 `CODE_WIKI.md` §6？新增工具是否登记 §7？
   新数字是否落到 `DEV_LOG.md`？文档是否 `doc_sync --check` 通过？**注释卫生**：`doc_sync --check` 以
   `scripts/comment_history_baseline.json` 为存量基线只拦新增/增加的 `T-…`/`TD-…`/`批次 N`/日期历史标记
   （反引号路径与 `§` 坐标豁免；规则见 `DOCUMENTATION_STANDARDS.md` §2.6，`--print-comment-baseline` 可看当前计数）。
6. **协议面改动 ⇒ 两个既有工具必须绿**（它们自带 exit code 契约，不是「看一眼」）：
   - `python tools/proto_smoke.py --exe target/release/liikesim-rs.exe` ⇒ **exit 0**（当前 **211 项断言**；
     以它末尾自打印的 `分节之和 N == 总 N：一致` 为准，N 现为 211 —— 不得带着少掉的断言通过）。
     落盘根契约：默认写 `C:\simfiles\`，可用 `--result-dir` 覆盖；该目录不可创建/不可写即 **exit 2**；
   - `python tools/gate.py --full --only corpora` 共 7 份，各 exit 0。M1 车辆（177 项）、M3 路段（232 项）各用专用比对器。
     其余 5 份由 `python tools/m2_parity_diff.py --golden <语料>` 处理。
     ① 默认 M2（`tools/golden/m2_signals.json`，门禁显式传路径）
     ② `tools/golden/m4_datacapture/m4_dcp.json`
     ③ 同目录 `m4_empty.json`
     ④ `tools/golden/m5_obstacles/m5_obstacles.json`
     ⑤ `tools/golden/m6_people_nmv/m6_people_nmv.json`（M6 新增）
     **新增语料必须同步本节**：清单加一行 + 份数同步改，两者必须是同一份清单。
   为什么写死：这两个工具是「**独立于被测代码的第三方断言**」。M4 的 T-419 实测过 ——
   子代理把实现与自己的单测按同一个错误理解写成一对 ⇒ `cargo test` 自洽全绿，
   而 `proto_smoke.py` 的既有断言当场会红。**单元测试不算交叉验证，这两个才算。**
7. **硬常量（比数字，不凭印象；写错一次就白跑一票）**：
   - G1：**真值以 `PROJECT_REFERENCE.md` §2.3 为唯一权威处** —— 当前值、字节数、历史坐标块
     与 `LS_SPAWN_HOLD_STEPS=0` 回退装置的旧值**全部写在那里**，本节只留指针；
     门禁脚本 `tools/gate.py` 顶部常量 `G1_SHA256` / `G1_BYTES` 必须与 §2.3 逐字一致，
     `python tools/gate.py --full` 的 `g1` 段是**物理判据**（脚本不读文档、文档不抄脚本）。
     **本节零 G1 字面量**：副本一致性由 `python scripts/doc_sync.py --check` 的
     「G1 副本一致性」段（G1a–G1d）双端互校落地 —— 不一致时**两端取值同时打印、由人裁定改哪端**，
     脚本不裁决真值（`docgov2` 批次，spec §4.4）。
   - `^warning:` **≤ 18**（`cargo build --release 2>&1 | Select-String '^warning:'` 的计数）。
     **这是上限，不是目标值**：2026-12-06（td-burnout 收尾）实测 **16** —— 票 16 删
     `FollowingModel` / `debug_backlog` / `debug_arrival` 死代码降了 2，余量从 0 变成 2。
     **不把上限改成 16 的理由**（2026-12-06 判定）：一改成 16，16 立刻变成新的顶格，
     任何一次合法的小幅上升（例如新增一个「先落地、后接线」的私有 helper 触发一次 `dead_code`）
     都会判 FAIL，逼着人要么提前接线要么加 `#[allow]` —— 两者都比「多 1 条警告」更差。
     上限的职责是**防回归**，不是追当前值；追平会把门禁变成压力源（全局 `AGENTS.md` §三 4 度量纪律：
     阈值一旦成为唯一目标，会从地板变成天花板）。**若将来实测升到 17**，先查是不是新的真死代码，
     而不是先动这个数字；
   - `Cargo.toml` / `Cargo.lock` 零 diff；**`LS_*` 计数以 `CODE_WIKI.md` §6 的 `env_switch_count`
     机械标记为唯一权威处**（`doc_sync --write` 从源码重算 ⇒ 不会过期）；`gate.py::LS_SWITCH_COUNT`
     由 `doc_sync --check` 的「`LS_*` 副本一致性」段与之互校（脚本不读文档、文档不抄脚本）。
     **本节不写数字**（加开关当时的 `X → Y` 增量记录不是当前值）；每次新增/翻默认的增量登记历史已迁至 `devlog/2026-12-private-history.md`〈附录：LS_* 开关登记历史〉（2026-12-18 `/retro` #5：AGENTS 只留规矩与指针）。新增开关仍须用户明确批准，并把当前集合登记到 `CODE_WIKI.md` §6（`env_switch_count` 机械标记）。
   > 这三条不在 `doc_sync` 的机械标记里，历史上全靠派单 prompt 手抄 ⇒ 抄错过哈希。
   > **T-004 已落地（2026-12-08，`td-cleanup` D01）**：以 `python tools/gate.py --full` 的判据为准 ——
   > 上述**四条**硬常量（G1 指纹+字节数、`^warning:` ≤ 18、`LS_*` 计数（权威处 = `CODE_WIKI.md` §6 机械标记）、`Cargo.toml`/`Cargo.lock` 零 diff）
   > 连同第 6 条的两个工具与第 8 条的变更量核算**全部内嵌在脚本里**（`--full` 覆盖第 6、7、8 条；
   > `--fast` 覆盖第 2、5 条的命令面）。**不要再手抄这些数字**：抄错一次就白跑一票。
   > `--full` 另含 **`bands` 段**（2026-12-14 批次 68 / TD-142）：跑 `tools/band_selfcheck.py`，
   > 要求**原版轨迹在官方口径下每项都进带** —— 防「改了口径/改了带却让原版自己出带」的自相矛盾。
   > 每个硬常量的权威处按它自己那一行确定（G1 → `PROJECT_REFERENCE.md` §2.3；`LS_*` → `CODE_WIKI.md` §6
   > 机械标记），`gate.py` 顶部常量由 `doc_sync --check` 的「G1 副本一致性」「`LS_*` 副本一致性」两段
   > 与文档互校（脚本不读文档、文档不抄脚本）。
   > **测试地板同理（2026-12-24 T-964）**：`tools/gate.py` 的 `TEST_MIN_*` 是唯一权威处，现状文档里
   > `TEST_MIN_* = 数字` 的具名陈述由 `doc_sync --check` 的「测试地板副本一致性」段互校——**改常量时同票同步叙述**。
   >
   > **`--full` 的票面预估是可选参数**：`python tools/gate.py --full [--estimate-added <a> --estimate-deleted <b>]`。
   > 2026-12-18 起 **1.5× 超预估由阻断门禁降为提示**（`churn` 段仍 PASS，detail 打「提示（不阻断）…」）；
   > 不给预估只跳过这条提示、不判 `部分`/exit 2。硬上限 `人写逻辑行 ≤ 1000` 仍阻断。理由（批次 126 T-126D）：
   > 零逻辑的整块左移缩进 + 调用点机械改写把人写行推到 2.0–2.5× ⇒ 旧 FAIL 是假红；真正该拦的 API 收窄 /
   > 封装缺失由四轴评审抓到（churn 抓不到）。
   >
   > **2026-12-18 `/retro` #3/#4 起**：`--full` 为 **14 段**（`--fast` 四段：build/warnings/tests/doc_sync；`--full` 另含 `python` 段自动发现全部 Python 回归，及 `api_surface` = `scripts/api_surface_check.py`：`HEAD^..HEAD` 的 `src/` 显式 `pub` 项集合差——被删除/收窄/改签名的项必须在提交说明用 `API-SURFACE: <name>` 行声明（或本次提交新增 `.api-surface-allow` 行），否则 FAIL；提交说明声称「纯搬移」却删 public 项 ⇒ FAIL；T-126B `hop_admissible` 事故的机械守卫）；
   > `build`/`warnings` 与 `tests` 仍串行（保留 build/tests FAIL 即早停），其余独立段并发执行（`--jobs` 默认 4；`--jobs 1` 串行）；`--only g1,corpora` 逗号分隔可只跑指定段；`churn` 的**人写基线**改用 `git show -w --numstat`（纯缩进/空白变化不计人写，T-126D 实测 354→144；`-w` 失败 ⇒ 无法判定）；`proto_smoke` 在 gate 内固定 7061/7062 端口（避免与 `corpora` 的 7036 撞端口）。搬移验证用 `tools/verify_move.py --base <rev> --fn <name> --to <file>`（见 `CODE_WIKI.md` §7.8）。
8. **本票变更量核算（人写逻辑行 ≤ 1000；超即 FAIL，不满足不宣告完成）**：
   核算命令（本票 commit 落地后**逐字复制执行**）：`git show --numstat HEAD`
   —— 只想看 numstat 行时可加 `--format=` 去掉提交头（`git show --numstat --format= HEAD`），numstat 行不变。
   一票一 commit（见 `TO-TICKETS.md` 头部的维护节奏）⇒ `HEAD` 就是本票的完整改动面；
   多票并成一次提交时走下方「例外」。
   **求和口径**：每行形如「新增 TAB 删除 TAB 路径」，**变更量 = Σ 第 1 列 + Σ 第 2 列**；
   二进制文件两列都是 `-`，按 0 计但必须在证据里具名列出（当前仓库无此类入库文件）。
   **分母口径（两条，缺一条就算不清）**：
   ① **人写逻辑行 ≤ 1000** —— 变更量扣掉 ② 之后的数字；**`> 1000` ⇒ FAIL**；
   ② `doc_sync --write` 派生的机械语料（黄金 JSON 等）与 `--write` 重算的标记行**另计**，
      证据里单列一行「机械 N 行」，不进 ① 的分母。
   **与票面预估的比对（2026-12-18 起降为提示，不阻断）**：票面〈预估变更量〉写 `+a / −b`，实测写 `+A / −B`；
   **`A > 1.5a` 或 `B > 1.5b` 只打「提示（不阻断）」**（`churn` 段仍 PASS，detail 带提示），不再判 FAIL。
   仍建议在收尾汇报写一行「超预估：+A/−B 实测 vs +a/−b 预估，原因：…」并在 `DEV_LOG.md` 记预测偏差
   （惯例要求，不是门禁）。阈值 1.5 保留为提示口径。
   **例外（唯一，两种情形）**：① **并票**——多票并成一次提交；② **机械性搬移**——单票本身超 1000 行
   但改动是整块剪贴。两种都要满足同一组条件：票面显式写「预计超额 + 理由」，并贴
   `git diff --color-moved=blocks <基线>` 证明超额部分是**搬移而不是新写**。
   本批 13 号票即按 ② 申报：`+1201/−1201`、净 0 行、单一文件、`--color-moved=blocks` 显示测试块
   100% 移动（票面〈粒度例外申报〉）。两项缺任一 ⇒ 例外不成立，仍按上面**分母口径 ①** 判 **FAIL**。
   > **搬移判据已机械化（2026-12-14，批次 85 T-85A）**：`gate.py` 的 `churn` 段现在用
   > `git --color-moved=blocks`（强制 magenta/cyan 配色）逐侧数搬移行并在人写侧扣除——
   > **纯搬移不计人写、复制没有删除侧不计**（实测三态：纯搬移 20/20、复制 0/0、普通增删 0/0）。
   > 因此「整块剪贴」的例外不再靠人肉贴证据：脚本直接按搬移行扣分，剩下的新增/删除才受
   > 1000 行硬上限（`1.5×` 预估自 2026-12-18 起只作提示）约束。自检样本：`SELF_CASES` 的 `moved 解析` / `churn 纯搬移` /
   > `churn 搬移夹带真实新增` / `churn 只有新增侧（复制）` 四条。
   > 为什么写成硬判据：第 3 轮起多次出现单票实测 **1.8–4.0×** 预估、并有票净 +1177 行破
   > 1000 行上限却无人核算——「应当核算」这种措辞在这里等于没写。
   > **T-004（一键门禁脚本）落地后**：`--full` **覆盖本条**（含 1000 行硬上限与超预估提示），
   > `--fast` **明确不覆盖**——它是提交前跑的，那时 `git show --numstat HEAD` 拿到的还不是本票的
   > commit。写清这一句是为了让本条在 T-004 落地后不静默失效（票面见 `TO-TICKETS.md` 的 T-004）。

## 5. 文档职责分工（改文档前先确认写哪个文件）

> 文档角色、单一事实来源分配与「不要写进」表统一维护在 `DOCUMENTATION_STANDARDS.md` §一；本文件不复制，
> 避免双写漂移。改文档前先看那张登记表。
>
> 防漂移：`CODE_WIKI.md` 的机械标记（源码行数/测试清单/开关数/工具数）由 `python scripts/doc_sync.py --check`
> 校验（**收尾必跑**）；钩子体在 `scripts/pre-commit.sh`（**不入库**，由 `scripts/install-hooks.bat` 安装到
> `.git/hooks/pre-commit`，换机器/重 clone 须重装；自测 `sh .git/hooks/pre-commit`，临时跳过
> `git commit --no-verify` 后收尾补跑）。三道门禁的脚本、挂载点与能力边界见 `DOCUMENTATION_STANDARDS.md` §四。

## 6. 环境事实与坑

| 项 | 说明 |
|---|---|
| 路网 XML | **base64 包装**的 XML，直接读会得到乱码；`network.rs` 负责解包 |
| 训练程序 | `D:\Desktop\ai-course\高速公路_RSU_学生版（本科）\训练程序\main.py`，用 `venv38\python.exe` |
| 端到端 | 必须显式 `--max_episode 1`；端口参数是 `main.py --socket_port` |
| 端口冲突 | 服务端默认 7000；端到端验证脚本用 7021 |
| `cargo build` 失败 | 多半是 `liikesim-rs.exe` 正在运行占用 → 先 `Stop-Process` |
| 耗时基准 | `traj_diag` 3700 s ≈ 53 s / CSV 84 MB；端到端一回合实测 64–85 s（中位 ~64 s；负载漂移可达 ~148 s） |
| 开关机制 | 全部走**环境变量** `LS_*`，不是 CLI 参数（清单见 `CODE_WIKI.md` §6） |
| 诊断输出 | `traj_diag` 的 stderr 打 `[stats] SimStats {...}` 与 `[spawn] ...`（口径见 `wiki/data-formats.md` §8.4） |
| 基准数据 | `runs/highM_decoded.xml`（**所有 G1/轨迹命令的输入路网，勿删**）、`runs/orig_sock_highM/`、`runs/orig_dist/`、`runs/r5/base.csv`、`runs/r5/final.csv` **勿删** |
| **`runs/` 清理口径**（2026-12-13 批次 50 立规则；**2026-12-14 批次 94 首次实测清理**） | `runs/` 是本仓库最大体积（清理前实测 **7.70 GiB / 277 个文件**；本批删 **76 个 / 2.95 GiB**（回收站可恢复）后 **4.74 GiB / 201 个文件**；`target/` 只有 0.12 GB ⇒ 不是「测试缓存」而是**每轮实验的轨迹 CSV**，一次 `traj_diag 3700` ≈ 84–130 MB）。**清理规则**：① 只删**未被仓库文档反引号引用**的 `runs/...` 文件——`scripts/doc_sync.py` 的 `check_refs` 会校验文档里的 `runs/` 路径存在性，删了被引用的文件会**当场把 `doc_sync --check` 判红**；② 上表「基准数据」那 5 项与 `runs/b37_stopped_hold*.csv`（G1 逐字节证据）永不删；③ **批次 ≥79 的验收/A-B 证据 CSV 与 e2e 结果目录保留**（哪怕未被文档引用——它们是最近几批报告数字的再验证材料，批次 94 的删除档只取早年 sweep：`b72/b75/b76/b77`、`b33_grid`、`b63_probe*`、jar 产物 `communication_log/` `conf/`、`m1_*` 冒烟日志）；④ 删完必跑 `python scripts/doc_sync.py --check` 复核；⑤ 走 `safe-rm.ps1`（回收站可恢复），不用裸 `Remove-Item`；⑥ 空目录同批清（本批 5 个）。|
| 原版 jar 起停规程（**在线对拍前必读**，M1 实测） | ① 起法：`D:\Desktop\ai-course\jre\bin\java.exe -Dfile.encoding=UTF-8 -jar D:\Desktop\ai-course\simapp-socket.jar`，端口 **7000**；`-Dfile.encoding=UTF-8` 不能省。② **每个新进程的第一次 `start` 必失败**（`开启仿真失败：null`），重试第二次才成功；不重试会得到 `未识别车辆类型：{t}`（车型表未载入）的假象。③ **每次 `simulationStep` 后用 `getEdgeIdList` 做哨兵**：返回 `[]` = 原版换道 NPE 把整场景重置了（`getSimulationTime` 回 0），该段断言必须作废 + 重 `start`，否则会误判成"命令把车删了"。④ **两个调用会直接关掉 socket 连接**：`getRsuReceivedBsms`（NPE）与任何**缺必填键**的命令 ⇒ RSU id 直接从路网 XML 取（`rsuName="RSU_1"`），别用命令探。⑤ jar 会在**当前工作目录**写 `communication_log/` 与 `conf/` —— 启动时把 CWD 设到 `runs/`，否则仓库根会多出两个未跟踪目录。完整操作规程见 `.scratch/parity-m1/spike-orig-online.md` 末节 |
| **同一 jar 进程的第二次 `start` 不重置 `endTime`**（批次 63 实测） | 仿真在**第一次跑的时长**处**静默停止**：`simulationStep` 照常返回、`getAllVehiclesInfo` 返空、驱动 loop 正常结束 ⇒ 表现为「跑到 1150 s 但 CSV 只到 ~610 s」，不报错。**要跑更长必须重启进程**（`Stop-Process` → 重新 `Start-Process` → 确认 7000 LISTENING）。判据：`probe.csv` 的 `max(sim_time)` 是否等于 `--end`。 |
| **源文件一律不用 PowerShell 做内容拼接**（M3 T-303 实测） | `Substring`/`LastIndexOf`/字符串相加写 `src/sim.rs` 时参数算错，把 433 KB 的文件**清成 0 字节**。改源文件只用 `edit` 工具 / 编辑器逐块替换；脚本生成器如必须用，**先写临时文件再 `git diff` 确认**，不直接覆写仓库文件 |
| **含反引号的文本不要用 PowerShell 双引号内嵌 `python -c "…"` 批改**（批次 126 实测，2026-12-18） | PowerShell 把双引号字符串里的反引号当转义符：`` `v ``→`\x0b`、`` `b ``→`\x08`、`` `f ``→`\x0c`，并吞掉前导字符（`TECH_DEBT.md` 事故：`verify_t126a.py`→`erify_t126a.py`、提交哈希首字符被吞）。**做法**：批改脚本写成文件（`write` 工具落 `.py` 再执行），文本用 `edit` 工具改；含反引号/中文的 markdown 不要走 `python -c "…"`。**门禁**：`doc_sync --check` 的「文本卫生」段已扫全部 `DOCS` 的 C0 控制字符与 U+FFFD（2026-12-18 加；同时加的「符号引用」段校 `src/<file>.rs::<sym>` 与「`src/<file>.rs` 的 `<sym>`」须在该文件有定义，历史叙述豁免） |
| **变异实验/临时改动还原后必须刷新 mtime**（M3 T-303 实测） | `Copy-Item` **保留源文件 mtime** ⇒ cargo 判定未变更、**不重编** ⇒ 测试跑在变异后的旧二进制上，表现为"源码里明明有 `.round()` 但测试红"或反过来送假绿。还原后必须 `(Get-Item <file>).LastWriteTime = Get-Date`，或 `cargo clean -p liikesim-rs` |
| **worktree 并行隔离**（M3 T-303 实测） | 子智能体**必须在自己的 `.worktrees/<票>` 内改文件**。直接在主工作树改会：(a) 其他并发 worktree 看不到（它们各自 checkout 旧基线）⇒ 下游票会正确报 BLOCKED；(b) 主树改动未 commit 时，`git checkout --` 还原即丢工作。派单 prompt 必须显式写明工作目录，收尾必查主树 `git status` 为空 |
| **覆盖率口径**（M3 实测） | 本机无常驻覆盖率工具（`cargo llvm-cov` / `tarpaulin` 均未安装），且硬门「零新增依赖」排除装工具链 ⇒ **覆盖率的替代证据 = 突变实验全杀 + 全量测试绿 + G1 逐字节**，不是机器百分比。详见 `CODE_WIKI.md` §9 |
| **worktree / CI 干净克隆没有 `runs/`**（M3 T-308 实测；2026-12-17 CI 红点后更新） | `.gitignore` 有 `/runs` ⇒ 新 worktree / CI checkout 后**没有 `runs/` 目录**，而 `doc_sync --check` 默认校验文档里反引号包住的 `runs/...` 路径存在性（2026-12-17 CI 实测 **58** 条假「引用不存在」）。做法二选一：本地 worktree 建 junction `New-Item -ItemType Junction -Path runs -Target 'D:\Desktop\ai-course\liikesim-rs\runs'`；或 CI / 无本地产物环境显式 `python scripts/doc_sync.py --check --skip-runs-refs`（只跳过 `runs/` 引用存在性，G1 / `LS_*` 仍校验；本地默认与 pre-commit 不变）。 |
| **改文档不要用 `Set-Content`/`Out-File` 重写整文件**（M3 T-308 实测） | 本仓 6 份文档在工作区是 **CRLF**（`git ls-files --eol` = `i/lf w/crlf`），git 对象是 LF。`doc_sync.py --write` **只替换标记区、保留原有 CRLF**（T-308 实测 1,351 行全 CRLF、`bare_lf = 0`）；但一旦用 cmdlet 重写整文件就会得到混行或全 LF ⇒ `git diff` 出现**整文件级**（数千行）假改动。⇒ 改文档用编辑工具逐块替换，收尾必核 `git diff --stat` 不是整文件级 |
| **`.scratch/` 是本机工作区，不是可移植证据链**（F3 免责，2026-12-04 用户裁决） | 它在本机存在，但 `.gitignore:6` 有 `/.scratch` ⇒ **不入库**，换机器/重 clone 后不存在。各文档里对 `.scratch/...` 的引用**仅作历史坐标**——用来告诉你去哪台机器的哪个目录找原始产物，**不是可复现的证据链**；引用失效时不要当成文档 bug 去修。**本行不写死处数**（2026-12-04 期末评审修：旧文写「86 处」而按它自己给的命令跑是 92 —— 差额恰是该行自身新增的 token，属**自指计数漂移**：用「改这行之前」的快照当「改完」的终态）。要看当前数就现跑：`git grep -o '\.scratch' -- '*.md' \| Measure-Object -Line`（`git grep -c '\.scratch' -- '*.md'` 给分项）。量级约九十处，分布主要在 `DEV_LOG.md` / `PROJECT_REFERENCE.md`。另：`scripts/doc_sync.py:50` 的 `SCAN_ROOTS` 不含 `.scratch/`（`("src/", "tools/", "scripts/", "bin/", "runs/")`）⇒ **机械门禁对 `.scratch` 引用零覆盖**：这些路径打不打得开，`--check` 永远是绿的，只能靠人判断。裁决理由：扩 `SCAN_ROOTS` 会在 clone 后让这批引用全部变成假阳性，成本远高于收益 |
| **`.NET` 相对路径写在 `cd` 之后仍落到「启动目录」**（td-burnout 票 02 实测，2026-12-06） | 现象：`cd D:\...\.worktrees\T-02` 之后执行 `[System.IO.File]::WriteAllText('tools/x.py', …)`，写入却落到了**主工作树** `D:\...\liikesim-rs\tools\x.py`（本批真实发生一次：`tools/proto_smoke.py` 的 `**no_window()` 被删，主树残留 ⇒ **其它并行票跑冒烟时读到的是被改过的文件，证据一起失真**）。根因：PowerShell 的 `cd` 只改 `$PWD`，**不改 .NET 的 `Environment.CurrentDirectory`** ⇒ PS cmdlet 用 `$PWD` 解析相对路径（正确落在 worktree），而 `[System.IO.*]` / `[IO.File]::*` 用 .NET CWD（仍是进程启动目录 = 主树）。**判据命令**：`"PS=$PWD"; "DOTNET=$([Environment]::CurrentDirectory)"` —— 两者不一致时**禁止**任何 `[System.IO.File]` 相对路径写。**防法**：变异/还原一律用 `edit` 工具（或只用绝对路径）；还原后跑 `git diff --exit-code -- <file>`（exit 0 = 复原完整）作机械判据，别靠肉眼比对 |
| **并行 worktree 不要共用 `target`**（td-burnout 票 09a 实测，2026-12-06） | 现象：票 09a 报 `^warning:` = 18，主树同步实测 = 16，**同一份代码两个数**。根因：为跑 G1 / `proto_smoke` 给各 worktree 建了 `target` junction 指向主树 `target/`，而主树 HEAD 在工作期间已前进（票 16 删了死代码）⇒ **cargo 增量构建在主树源码与 worktree 源码之间来回 thrash**，worktree 里的 `cargo build` 可能重编的是**主树的源码** ⇒ 警告计数读到别人的态（正确解法是查证：`git show <自己的基线>:src/sim.rs` 证明源码未变 + 隔离目录全量重编；主树 `cargo clean` + 全量重编确认 **16 才是真值**）。**结论**：构建类门禁（`cargo build` / `test` / G1 / 冒烟）要么各 worktree **独立 `target`**，要么直接在主树跑；**`runs` junction 相反是安全的** —— 它只被 `doc_sync` 做路径存在性校验读，不参与构建。断开用 `cmd /c rmdir <path>`（只删链接，主树 `target` 完好，断完 `Test-Path` 复核） |

## 7. 不要重犯（指针，不在此重复内容）

| 主题 | 看哪里 |
|---|---|
| 已否证的捷径与归因（20+ 条） | `DEV_LOG.md` 各轮「否证清单」；`TECH_DEBT.md`「复核关闭」 |
| 不能同开的开关组合 | `PROJECT_REFERENCE.md` §4 #6；`CODE_WIKI.md` §6.3 |
| 已结案的机理问题（停车、`minSafeDistance`、dawdle、节点相位…） | `PROJECT_REFERENCE.md` §4 索引 → `reference/known-differences.md`；旧轮次编号（`DEV_LOG.md` 5.9 / 6.4 这类）见 `devlog/`（按编号 grep 该目录） |
| 口径陷阱（连接器样本、`per_road` 第二个数、归一化误差两套口径、**`laneLength` vs `Road.length`**、**`traj_diag` 与 e2e 不可互换**） | `wiki/data-formats.md` §8（含 **§8.5 / §8.6 / §8.7**）；`PROJECT_REFERENCE.md` §2.2 |
| **原版源码事实的最终仲裁**（行为/错误串/属性表的"到底哪个对"） | `<RS>\decompiled`（CFR；`<RS>` = 外部逆向事实源根目录，映射见 `wiki/reverse-map.md`，锚点见 `PROJECT_REFERENCE.md` §7）。三份反编译的差异见 `PROJECT_REFERENCE.md` §逆向源；类 → 路径表见 `CODE_WIKI.md` §7（`原版类名均在 <RS>\decompiled 下`）。⚠ **其中的中文串是 `\uXXXX` 转义**（如 `"\u6570\u636e\u91c7\u96c6\u70b9"` = `数据采集点`）⇒ 直接 grep 中文**恒 0 命中**，别据此断定"原版没有这句"；按**类名/方法名**定位，再读转义串 |

**任何"再查一下 XX"之前，先 `Select-String` 搜这三处**——历轮重复排查的代价远高于搜索成本。

## 8. 记录规矩

- 记录的格式、字数、滚动/迁移规则与注释/测试写作约定统一见 `DOCUMENTATION_STANDARDS.md` §2.2 / §2.5 / §2.6（不在此复制）。
- 操作边界：本轮做完 → `DEV_LOG.md` 追加一节（倒序放最前）；本轮产生的新候选 → `TECH_DEBT.md` 候选区；
  工单完成 → `TO-TICKETS.md` 移入「已完成归档」，活跃表**禁止 ✅ 滞留**；数字**只写一处**
  （验收状态 → `PROJECT_REFERENCE.md` §2，实验矩阵 → `DEV_LOG.md`）。
