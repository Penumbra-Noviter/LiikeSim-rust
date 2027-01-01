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
3. **用户点名 `project-kickoff` 时，先读该 skill 的「读取协议」命中的 `references/` 再开工；只读主文件不等于执行流程。** 工序不可减免：审查/方案工件与候选→票映射落盘、工单登记、首个 commit、独立复核、收尾。「全自动」只决定确认节奏，不减免工序；**拒绝/降级候选属于范围变更，须用户裁决并留理由**。`scripts/kickoff_gate.py`（pre-commit）机械要求代码提交前存在 🔄 活跃工单；批次 351 是「有没有票」的事故，批次 372 是「谁执行」的事故。**派发表是工序的一部分**：Grilling / plan-tickets / Implement / Neat 由对应子智能体执行，主会话只做编排与门禁；串行执行也不降级为主会话实现。批次清单的「分派」段由 `scripts/kickoff_gate.py` 的第二道校验。

## 3. 改动纪律

### 3.1 标定项与源码事实

本实现有多处**刻意偏离源码的标定补偿**（记录见 `PROJECT_REFERENCE.md` §3）。规矩：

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

连接器样本的 `edge` 归属两侧相反（原版 `is_transfer=1` 保留上游 `from_edge` + 正进度；本实现记下游 `to_edge` + 负 `pos`），只按 `is_transfer` 过滤会系统性抬高本实现的车道占用。口径表与已同口径的工具（`tools/lane_band_profile.py` / `lc_matrix.py` / `lane_occupancy.py` B/C）见 `wiki/data-formats.md` §8.3。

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

> 常驻条目已按主题迁到按需文档（代码注释里的 `AGENTS.md` §6 即指本表）。

| 主题 | 详见 |
|---|---|
| 原版 jar 起停规程（首启必失败、`getEdgeIdList` 哨兵、断连接调用、CWD）、同一 jar 第二次 `start` 不重置 `endTime`、隐藏桌面启动与冻结指纹 | `wiki/tools.md`〈兼容对拍（原版对照）〉 |
| 端到端（`--max_episode 1`、`--socket_port`、端口 7021）与耗时基准 | `wiki/tools.md` §7.5 |
| 路网 XML（base64 包装）、训练程序、基准轨迹 | `PROJECT_REFERENCE.md` §7 |
| 开关机制（`LS_*` 环境变量）、诊断输出、`cargo build` exe 占用 | `CODE_WIKI.md` §6 / §10；`wiki/debugging.md` §10.1 |
| worktree 并行隔离、不共用 `target`、`.NET` 相对路径、mtime 刷新、PowerShell 编辑坑、CI 无 `runs/` | `wiki/debugging.md` §10.3 |
| 改文档 CRLF、`.scratch/` 政策 | `DOCUMENTATION_STANDARDS.md` §2.8 |

| 保护项 | 说明 |
|---|---|
| 基准数据与 `runs/` 清理口径 | 只删未被文档反引号引用的 `runs/...`（`scripts/doc_sync.py --check` 会拦截引用失效）；永不删 `runs/highM_decoded.xml`（所有 G1/轨迹命令的输入路网）、`runs/orig_sock_highM/`、`runs/orig_dist/`、`runs/r5/base.csv`、`runs/r5/final.csv`、`runs/b37_stopped_hold*.csv`（G1 逐字节证据）；批次 ≥79 的验收/A-B 证据 CSV 与 e2e 结果目录保留（哪怕未被文档引用）；删后跑 `python scripts/doc_sync.py --check` 复核。 |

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
