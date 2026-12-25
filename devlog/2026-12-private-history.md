# 私有开发历史归档（一）—— DEV_LOG / TO-TICKETS（2026-12-25 T-1032 迁入）

> 2026-12-25 T-1032 将 `DEV_LOG.md` 与 `TO-TICKETS.md` 中除现行区外的历史正文逐字迁入本卷；原文未改、编号不变。因 `devlog/` 单文件硬顶 100 KB（`DOCUMENTATION_STANDARDS.md` §2.1），同批迁出的 `TECH_DEBT.md` 与 `AGENTS.md` 历史段落放在 `devlog/2026-12-private-history-2.md`。

## 来源：DEV_LOG.md

> 迁入范围：预检召回记要（2026-12-21 至 2026-12-25 批次 229 等）、`## 索引` 与历史滚动横幅、`## 维护` 各节、〈附录：`LS_*` 开关登记历史〉。原文逐字未改、编号不变。

> **2026-12-21 TD-232 预检召回**：`persona.md` + 经验「同字段跨族抽公共helper的null语义可能相反」「延迟落地契约的命令时刻与步边界」「API面与字段守护按字面签名和子串会漏」已精读；守卫反查无缺 summary。

> **2026-12-22 CI 修复**：远端 0s 失败 = workflow 无效（job 级 env 不能用 `runner.temp`）→ 改 `github.workspace`（`119982d`）；修复后 rust job `tests` 无法判定 = CI `CARGO_TERM_COLOR=always` 套 ANSI 致 `Running` 标题匹配失败 → `tools/gate.py` 解析前 `strip_ansi` + 2 条自检（`0c0f94d`）；run `50848572623` 全绿，本地 `gate --full` 13/13。

> **2026-12-24 批次 209 预检召回**：`persona.md` + 经验「量测口径与源码方法不同式等于另一个量」「跨实现对拍的首样本相位差会伪装成实现差异」「两侧约定不同的样本会伪造出只在一侧存在的差异」「开关接线测试必须断言行为而非字段值」「技术债条目的前提本身会过期」已精读；守卫反查无缺 summary。预检：baseline f5c4547、pytest 13 passed/16 subtests、doc_sync 通过、worktree 可用、pre-commit+CI 双门禁；Python 无 requirements lock 记可选降级项。

> **2026-12-24 批次 219 预检召回**：`persona.md` 已读；经验「覆盖率数字必须带口径声明」「工单验收标准避免行号与grep计数」「测试与架构高频小坑汇总」摘要已读；守卫反查无缺 summary。预检：baseline `f776e1e1`、pytest 54 passed/16 subtests、四核心源文件指纹与 G1 已记、pre-commit+CI 双门禁、net/trainer/python/simulator_dir 本机存在；pytest 无 lock 记可选降级项。

> **2026-12-24 批次 220 预检**：baseline `433168e5`；`python -m pytest -q tests` 68 passed/75 subtests；`git status` 干净；`git worktree` 可用；本地 pre-commit + 远端 CI 双门禁；Python 无 requirements lock 记可选降级项。本轮仅新增只读诊断读面（`src/sim/vsl.rs` 指纹将变化），G1 与轨迹验收在收尾重跑。

> **2026-12-24 批次 222 预检**：baseline `a40cc11`；`python -m pytest -q tests` 77 passed/102 subtests；工作树干净；`trip_observe` 新增 example 不改核心源文件/依赖。

> **2026-12-24 批次 224 预检**：`persona.md` 已读；经验「开关接线测试必须断言行为而非字段值」「行为断言与值域断言互补接线测行为落点测字段值」「测试直调内部函数替代被测路径等于没测」「共用RNG的AB先隔离随机流协变量」「跨实现对拍的首样本相位差会伪装成实现差异」已精读；守卫反查无缺 summary。预检：baseline `5e38e90`、`src/sim.rs` `AAB2D7D4…6507B`/69,952 B、pytest 93 passed/118 subtests、Rust 1004 passed、`^warning:` 0、`gate --fast` 4/4、`gate --full` 13/13、worktree 可用、pre-commit + 远端 CI 双门禁；Python 无 requirements lock 记可选降级项。

> **2026-12-24 批次 225 预检召回**：`persona.md` 已读；经验「开关接线测试必须断言行为而非字段值」「跨实现对拍的首样本相位差会伪装成实现差异」「两侧约定不同的样本会伪造出只在一侧存在的差异」「量测口径与源码方法不同式等于另一个量」「条件对比前先跑身份自检取噪声底」已精读；守卫反查无缺 summary。预检：baseline `91bd0ed`、`src/sim.rs` `97D1BE53…49E6D`/70,942 B、pytest 93 passed/118 subtests、Rust 1027 passed、`^warning:` 0、worktree 可用、pre-commit + 远端 CI 双门禁；Python 无 requirements lock 记可选降级项；Java/JAR/训练程序/`runs/highM_decoded.xml` 本机存在（实测 `getRsuReceivedBsms` 带齐 `rsuId/afterSequence/attributes` 可调用）。

> **2026-12-24 批次 226 预检召回**：`persona.md` 已读；经验「开关接线测试必须断言行为而非字段值」「条件对比前先跑身份自检取噪声底」「跨实现对拍的首样本相位差会伪装成实现差异」「量测口径与源码方法不同式等于另一个量」「两侧约定不同的样本会伪造出只在一侧存在的差异」已精读；守卫反查无缺 summary。预检：baseline `d7d2e1b`、`src/sim.rs` `97D1BE53…49E6D`/70,942 B、pytest 103 passed/118 subtests、Rust 1031 lib/1039 total、`^warning:` 0、worktree 可用、pre-commit + 远端 CI 双门禁；Java 事实核到 `RSUAppLayer.java:122-131` / `OBUAppLayer.java:43-91` / `PhyLayer.java` / `AppDataPayload.java`。

> **2026-12-24 批次 228 预检召回**：`persona.md` 已读；经验「量测口径与源码方法不同式等于另一个量」「跨实现对拍的首样本相位差会伪装成实现差异」「两侧约定不同的样本会伪造出只在一侧存在的差异」「开关接线测试必须断言行为而非字段值」「技术债条目的前提本身会过期」已精读；守卫反查无缺 summary。预检：baseline `5a2577d`、`src/sim.rs` `D3F18BFFA4A8A1B8D0E91D2169A31701F25BA362B7A55B0E9E8C969A82A47550`/71,681 B、Rust 1040、pytest 105 passed/118 subtests、GUI debug/release 各 284、`^warning:` 0、worktree 可用、pre-commit + 远端 CI 双门禁；Python 无 requirements lock 记可选降级项。

> **2026-12-25 批次 229 预检召回**：`persona.md` 已读；经验「共用RNG的AB先隔离随机流协变量」「跨实现对拍的首样本相位差会伪装成实现差异」「量测口径与源码方法不同式等于另一个量」「开关接线测试必须断言行为而非字段值」「两侧约定不同的样本会伪造出只在一侧存在的差异」已精读；守卫反查无缺 summary。预检：baseline `8395a71`、`src/sim.rs` `D3F18BFFA4A8A1B8D0E91D2169A31701F25BA362B7A55B0E9E8C969A82A47550`/71,681 B、pytest 113 passed/118 subtests、doc 三门禁绿、worktree 可用、pre-commit + 远端 CI 双门禁；Python 无 requirements lock 记可选降级项；Java 反编译源（`MacLayer.java`/`PhyLayer.java`/`Channel.java`/`MacFrame.java`/`Phy80211p.java`/`NetworkLayer.java`/`OBUAppLayer.java`/`RSUAppLayer.java`/`NodeV2X.java`/`CommClock.java`）本机可读。

> 批次 230–229（及 2026-12-25 CI 修复）已归档到 `devlog/2026-12-batches230-229.md`（原节逐字搬移、编号不变）。

## 索引

> **2026-12-25 批次 231 收尾滚动**：批次 **230–229** 与 2026-12-25 CI 修复已整段移至 `devlog/2026-12-batches230-229.md`（原节逐字搬移、编号不变）；本表现行区 = 批次 231 + 索引 + 维护 + 〈附录〉（低于 500 行 / 60 KB 阈值）。

> **2026-12-24 批次 228 收尾**：现行区 = 批次 228 + 批次 227 + 索引 + 维护 + 附录（379 行 / 55.5 KB，未超 500 行/60 KB 滚动阈值）；批次 226–224 仍在 `devlog/2026-12-batches227-224.md`。

> **2026-12-24 批次 227 收尾滚动**：现行区超过 60 KB 阈值 ⇒ 批次 **226–224** 已整段移至 `devlog/2026-12-batches227-224.md`（原节逐字搬移、编号不变）；本表现行区 = 批次 227 + 索引 + 维护 + 〈附录〉。

> **2026-12-24 批次 224 收尾滚动**：现行区超 60 KB 阈值 ⇒ 批次 **223–218** 已整段移至 `devlog/2026-12-batches223-218.md`（原节逐字搬移、编号不变）；本表现行区 = 批次 224 + 索引 + 维护 + 〈附录〉。

> **2026-12-24 体量整理**：现行区 429 行 / 58,737 B 逼近滚动阈值（500 行 / 60 KB）⇒ 提前滚动；批次 **217–206** 已整段移至 `devlog/2026-12-batches217-206.md`（原节逐字搬移、编号不变）；本表现行区 = 批次 218 + 索引 + 维护 + 〈附录〉。

> 2026-12-24 批次 206 收尾，现行区超 60 KB，批次 205–199 原样移至 `devlog/2026-12-batches205-199.md`。

> **2026-12-23 索引化（批次 191 收尾）**：现行区 549 行 / 61,098 B 超滚动阈值（500 行 / 60 KB）⇒ 批次 **190–187** 已整段归档到 `devlog/2026-12-batches190-187.md`（原节逐字搬移、编号不变）；本表现行区 = 批次 191 + 索引 + 维护 + 〈附录〉。
> **2026-12-23 索引化（批次 199 收尾）**：现行区 515 行 / 59,953 B 超滚动阈值（500 行 / 60 KB）⇒ 批次 **198–191** 已整段归档到 `devlog/2026-12-batches198-191.md`（原节逐字搬移、编号不变）；本表现行区 = 批次 199 + 索引 + 维护 + 〈附录〉。

> **2026-12-23 索引化（批次 187 复核收尾）**：现行区 514 行 > 500 行阈值 ⇒ 批次 **186/185/184** 已整段归档到 `devlog/2026-12-batches187-184.md`（原节逐字搬移、编号不变）；本表现行区 = 批次 187 + 索引 + 维护 + 〈附录〉。
> **2026-12-22 索引化（批次 184 收尾）**：现行区超滚动阈值 ⇒ 批次 **183** 已整段归档到 `devlog/2026-12-batches183.md`（原节逐字搬移、编号不变）；本表现行区 = 批次 187 + 索引 + 维护 + 〈附录〉。

> **2026-12-22 索引化（批次 183 收尾）**：批次 **182–175** 已整段归档到 `devlog/2026-12-batches182-175.md`（原节逐字搬移、编号不变）；该批次的索引行已移入 `devlog/INDEX.md`。
> **2026-12-14 文档治理（批次 85）**：批次 **74 及更早**（含 docgov2 / 文档治理小节）已分卷到 `devlog/`（6 份年代归档），其索引行移入 `devlog/INDEX.md`；本表只索引现行节（维护 + 最新批）；批次 90–107 已归档到 `devlog/2026-12-batches108-90.md`；批次 108–111 已归档到 `devlog/2026-12-batches112-108.md`。检索历史：先看 `devlog/INDEX.md`，再按行末归档文件名定位；`git log -p -- DEV_LOG.md` 仍是终极来源。

> **2026-12-15 索引化**：批次 **90–107** 的完整叙述（含实测表 / 否证清单）已归档到 `devlog/2026-12-batches108-90.md`；本表只留索引，逐节指针见 `devlog/INDEX.md`。

> **2026-12-16 索引化（批次 112 收口）**：现行区 62.9 KB > 60 KB 阈值 ⇒ 批次 **108–111** 已整段归档到 `devlog/2026-12-batches112-108.md`（原节逐字搬移、编号不变）；本表保留索引行，所在归档见 `devlog/INDEX.md`。

> **2026-12-18 索引化（`/retro` #5/#6）**：现行区 103 KB / 959 行 超滚动阈值（500 行 / 60 KB）⇒ 批次 **119–125** 已整段归档到 `devlog/2026-12-batches125-119.md`（原节逐字搬移、编号不变）；本表现行区 = 维护（`/retro` #3–#6）+ 门禁调整 + 批次 126 + 〈附录〉；2026-12-15–17 的维护节同批并入 `devlog/2026-12-batches125-119.md`（二次滚动，使现行区 ≤ 60 KB）。另：`LS_*` 增量登记历史（原 `AGENTS.md` §4.7 块）见本文件末尾〈附录〉。

> **2026-12-18 索引化（批次 128 收尾）**：现行区超 60 KB 阈值（约 61 KB）⇒ 批次 **127** / **门禁调整** / **批次 126** 已整段归档到 `devlog/2026-12-batches127-126.md`（原节逐字搬移、编号不变）；本表现行区 = 批次 128 + 维护节 + 〈附录〉。

> **2026-12-18 索引化（批次 131 收尾）**：现行区超 60 KB 阈值 ⇒ 批次 **130–128** 已整段归档到 `devlog/2026-12-batches130-128.md`（原节逐字搬移、编号不变）；本表现行区 = 批次 131 + 维护节 + 〈附录〉。

> **2026-12-18 索引化（批次 132 收尾）**：现行区超 60 KB 阈值 ⇒ 批次 **131** / **发布 v0.2.0** / **维护（历史重写）** / **维护（文档分卷收口）** / **维护（`/retro` #3–#6）** 已整段归档到 `devlog/2026-12-batches132-131.md`（原节逐字搬移、编号不变）；本表现行区 = 批次 132 + 索引 + 〈附录〉。

> **2026-12-19 索引化（批次 134 收尾）**：现行区超 60 KB 阈值 ⇒ 批次 **133** / **132** 已整段归档到 `devlog/2026-12-batches134-132.md`（原节逐字搬移、编号不变）；本表现行区 = 批次 134 + 索引 + 〈附录〉。

> **2026-12-19 索引化（批次 138 收尾）**：现行区超 60 KB 阈值 ⇒ 批次 **134** 已整段归档到 `devlog/2026-12-batches134-132.md`（原节逐字搬移、编号不变，文件改题批次 134–132）；本表现行区 = 维护（取消不做 GUI 定位）/ 批次 138 / 137 / 136 + 索引 + 〈附录〉。

> **2026-12-19 索引化（批次 139 收尾）**：现行区超 60 KB 阈值 ⇒ 批次 **138–135** 已整段归档到 `devlog/2026-12-batches138-135.md`（原节逐字搬移、编号不变）；本表现行区 = 维护（取消不做 GUI 定位）/ 批次 139 + 索引 + 〈附录〉。

> **2026-12-19 索引化（批次 141 收尾）**：现行区超 60 KB 阈值 ⇒ 批次 **140–139** 已整段归档到 `devlog/2026-12-batches140-139.md`（原节逐字搬移、编号不变）；本表现行区 = 维护（取消不做 GUI 定位）/ 批次 141 + 索引 + 〈附录〉。

> **2026-12-21 索引化（批次 151 收尾）**：现行区 59.7 KB 逼近/将超 60 KB 阈值 ⇒ 批次 **150–146** 已整段归档到 `devlog/2026-12-batches150-146.md`（原节逐字搬移、编号不变）；本表现行区 = 批次 151 + 维护（取消不做 GUI 定位）+ 〈附录〉。

> **2026-12-22 索引化（批次 175 收尾）**：现行区超滚动阈值 ⇒ 批次 **174–166** 已整段归档到 `devlog/2026-12-batches174-166.md`（原节逐字搬移、编号不变）；本表现行区 = 批次 175 + 索引 + 维护 + 〈附录〉。

| 轮次 | 日期 | 一句话 | 结果 |
|---|---|---|---|
| 批次 **226–224** | 2026-12-24 | 已整段分卷到 `devlog/2026-12-batches227-224.md`（原节逐字搬移、编号不变） | — |
| 批次 **217–206** | 2026-12-24 | 已整段分卷到 `devlog/2026-12-batches217-206.md`（原节逐字搬移、编号不变） | — |
| 批次 205–200 | 2026-12-23 至 24 | 归档见 `devlog/2026-12-batches205-199.md` | — |
| **批次 199（T-949 阶段 5 收口：T-949R/S/T1/T2）** | 2026-12-23 | `[diff …]` 生成 `table_diff_lines`、`[model …]` 生成 `EditorSession` 15 族字段与 open/restored/snapshot/restore 管道；8 条表单草稿测试与 4 条 list 族 roundtrip 测试收敛为参数化用例；T-949 全阶段关闭 | `0dcac6e` `cb39cf8` `df18e9c` `25f3bb6`；GUI 258→251→248；各票 `gate --full` 13/13 PASS；G1 逐字节 |
| 批次 **198 / 197 / 196 / 195 / 194 / 193 / 192 / 191** | — | 已整段分卷到 `devlog/2026-12-batches198-191.md`（2026-12-23 批次 199 收尾滚动，原节逐字搬移、编号不变） | — |
| 批次 **190 / 189 / 188 / 187** | — | 已整段分卷到 `devlog/2026-12-batches190-187.md`（2026-12-23 批次 191 收尾滚动，原节逐字搬移、编号不变） | — |
| 批次 **186 / 185 / 184** | — | 已整段分卷到 `devlog/2026-12-batches187-184.md`（2026-12-23 批次 187 复核收尾滚动，原节逐字搬移、编号不变） | — |
| 批次 **183** | — | 已整段分卷到 `devlog/2026-12-batches183.md`（2026-12-22 批次 184 收尾滚动，原节逐字搬移、编号不变）；索引行已移入 `devlog/INDEX.md` | — |
| 批次 **182 / 181 / 180 / 179 / 178 / 177 / 176 / 175** | — | 已整段分卷到 `devlog/2026-12-batches182-175.md`（2026-12-22 批次 183 收尾滚动，原节逐字搬移、编号不变）；索引行已移入 `devlog/INDEX.md` | — |
| 批次 **174 / 173 / 172 / 171 / 170 / 169 / 168 / 167 / 166** | — | 已整段分卷到 `devlog/2026-12-batches174-166.md`（2026-12-22 批次 175 收尾滚动，原节逐字搬移、编号不变）；索引行已移入 `devlog/INDEX.md` | — |
| 批次 **165 / 164 / 163** | — | 已整段分卷到 `devlog/2026-12-batches165-163.md`（2026-12-22 批次 166 收尾滚动，原节逐字搬移、编号不变）；索引行已移入 `devlog/INDEX.md` | — |
| **维护（2026-12-21）：CI 逻辑修复与复核** | 2026-12-21 | 修复 CI 评审发现：protocol-smoke 断言总数守卫（`--expect-asserts`，CI 从 `gate.PROTO_SMOKE_ASSERTS` 取值）、补齐 5 份黄金语料对拍（`--net` 同步改写 `start` 路径，干净克隆用入库 golden 派生 highM 路网）、`gate --fast --skip-runs-refs --skip-private-docs --locked` 纳入警告/测试地板/doc_sync、死条件步骤改无私有文档依赖的自检（新增 `pool_cleanup_check.py --self-test`）、fixture 正则断言 + 按 run 隔离临时目录、超时/失败日志 artifact、GUI 无窗基准输出断言 | 本地 `gate --fast` 4/4 PASS（tests 911、warning 0）；干净克隆同命令 4/4 PASS；proto_smoke 211/211；5 份语料全 GREEN；GUI 163 测试 + bench 30 步输出断言通过；`doc_sync`/三门禁通过；仅 CI 与工具/文档改动，`src/` 与 `Cargo.*` 未动 |
| 批次 **162 / 161 / 160 / 159 / 158 / 157** | — | 已整段分卷到 `devlog/2026-12-batches162-157.md`（2026-12-21 批次 163 收尾滚动，原节逐字搬移、编号不变）；索引行已移入 `devlog/INDEX.md` | — |
| 批次 **156 / 155 / 154 / 153 / 152 / 151** | — | 已整段分卷到 `devlog/2026-12-batches157-151.md`（2026-12-21 批次 157 收尾滚动，原节逐字搬移、编号不变）；索引行已移入 `devlog/INDEX.md` | — |
| 批次 **150 / 149 / 148 / 147 / 146** | — | 已整段分卷到 `devlog/2026-12-batches150-146.md`（2026-12-21 批次 151 收尾滚动，原节逐字搬移、编号不变）；索引行已移入 `devlog/INDEX.md` | — |
| 批次 **145 / 144 / 143 / 142 / 141** | — | 已整段分卷到 `devlog/2026-12-batches145-141.md`（2026-12-20 批次 146 收尾滚动，原节逐字搬移、编号不变）；索引行已移入 `devlog/INDEX.md` | — |

| [**维护（2026-12-21）：全库检查与大清扫**](#维护2026-12-21全库检查与大清扫) | 2026-12-21 | 清理 `.scratch/`、过时构建产物（`target/`、`gui/target/`、pycache、旧 0.1.0 包）与 `runs/` 无引用临时日志；保留基准/批次≥79 证据与被源码引用的 research 设计材料 | 清理 25 项（回收站可恢复）；`doc_sync` / `doc_standards` / `pool_cleanup` 全绿；`git status` 干净；未改源码 |
| [**维护（2026-12-19）：取消「不做 GUI」定位（文档、注释、CLI 文案同步）**](#维护2026-12-19取消不做-gui-定位文档注释cli-文案同步) | 2026-12-19 | 用户拍板不再保留「不做 GUI」共识：PROJECT_REFERENCE §1/§2.0.2/§2.0.3/§4 #41/#64、known-differences #38/#41/#64、known-differences-1-20 灯色上色、dist_usage、wiki/socket-api 与 main/nmv_api/signal/server/sim 注释同步为「当前未实现/当前形态不可达，GUI 不再排除」；新增 ADR-12；README 标题/范围已在前一提交 `8a860d2` 更新 | 纯文档+注释/CLI 文案，无默认路径行为改动；`gate --fast` 4/4 PASS（build exit 0 / warning 0 / tests 806 / doc_sync）；`gate --full --only g1,proto_smoke` 2/2 PASS（G1 `447232A8…` / 89,437,420 B、proto_smoke 211/211）；三门禁绿 |

> 本表只索引现行节（维护 + 最新批）。已归档批次（91–184）的索引行见 `devlog/INDEX.md`（含「所在归档」列）。

## 维护（2026-12-24）：架构审查（improve-codebase-architecture）

**输入**：用户 `/improve-codebase-architecture`；baseline `0487f99`；只读审查，未改源码/测试/工作树。

**过程**：按 `codebase-design` 词汇扫描近期热点（`benchmarks/vsl/*.py`、`gui/src/experiment.rs`、`gui/src/results.rs`、`src/result.rs`、`src/detector_api.rs`、`examples/vsl_*.rs`、`src/sim/vsl.rs`），两个 fresh-context 只读子代理复查候选；报告写 `D:\tmp\architecture-review-20261224-1819.html`（临时，不入库）。

**候选（5 条，全部落盘 TECH_DEBT.md 候选区，未选/未实施）**：
- C1（Strong，Top）：plan / formal timing / seed 契约多 owner 且漂移 → TD-273
- C2（Strong）：结果快照以 CSV/JSON 文本 round-trip 替代 typed read → TD-274
- C3（Worth exploring）：VSL runner 生命周期与下划线 helper 事实 interface → TD-275
- C4（Worth exploring）：VSL observer 工具缺共享 harness → TD-276
- C5（Worth exploring）：图表 palette 两套映射（屏显 vs 导出）→ TD-277

**实测证据（只读探针）**：`sweep.load_plan` 接受 seed `²`/`007` 且拒绝额外 timing key；`cross_engine.load_plan` 接受额外 timing key，timing 非对象时抛 `AttributeError`；`sweep` 对同输入抛 `ValueError`。未运行测试/构建（无源码改动）。

## 维护（2026-12-24）：文档体量整理（DEV_LOG / TO-TICKETS / ADR 分卷）

用户要求处理上一轮洁癖收尾的三条体量提示（均不阻断）。整理前：`DEV_LOG.md` 429 行 / 58,737 B（滚动阈值 500 行 / 60 KB，逼近未超）；`TO-TICKETS.md` 91,471 B；`reference/adr.md` 82,904 B（两文件超 80 KB 提示）。

- `DEV_LOG.md`：按 §2.2 提前滚动，批次 217–206（12 节）原样移至 `devlog/2026-12-batches217-206.md`；保留批次 218 + 索引 + 维护 + 附录，`devlog/INDEX.md` 顶部登记。整理后 37,192 B / 287 行。
- `TO-TICKETS.md`：批次 199–167（33 节）原样移至 `devlog/2026-12-tickets-batches199-167.md`，原位置保留折叠索引；保留批次 218–200 完整节与历史索引。整理后 42,113 B / 311 行。
- `reference/adr.md`：ADR-1–ADR-12 原样移至 `reference/adr-1-12.md`，`reference/adr.md` 保留 ADR-13–ADR-25；`PROJECT_REFERENCE.md` §6 索引说明、`DOCUMENTATION_STANDARDS.md` §一/§2.2/§2.4/§2.5 与 `scripts/doc_sync.py` 的 `DOCS` 清单同步（显式登记三份新分卷）。整理后 `adr.md` 57,728 B / 586 行、分卷 25,563 B / 252 行。
- 分卷三铁律核验：DEV_LOG 217–206、TO-TICKETS 199–167、ADR-1–12 三段迁移文本与备份逐字相等（`True`）；原文件无对应节残留（DEV_LOG 无批次 217–206；TO-TICKETS 原节替换为折叠索引；ADR 无 ADR-1–12）；编号与锚点不变（ADR-25 `<a id="adr-25">` 保留在 adr.md）。
- 门禁：`doc_sync --check`、`doc_standards_check.py`、`pool_cleanup_check.py` 全绿；doc_standards 不再提示上述三条（文档均低于 80 KB，DEV_LOG 低于滚动阈值）。

## 维护（2026-12-22）：期末架构审查（improve-codebase-architecture）

**输入**：用户路线末项「全部交付后执行一次 `/improve-codebase-architecture` 架构审查」；HEAD `3c9ed81`
（主库 945 / GUI 242 / gate 13/13）。

**过程**：`codebase-design` 词汇（module / interface / depth / seam / adapter / leverage / locality）+
fresh-context 探索子代理（只读，热点 = 批次 163–185 连续改动的 `gui/src/road_editor.rs` 12,995 行、
`gui/src/app.rs` 2,234 行、`src/network_edit.rs` 8,140 行）→ 4 候选（C1–C4），逐条核对代码事实 →
自包含 HTML 报告（Tailwind + Mermaid，临时目录 `D:\tmp\architecture-review-20261222-214607.html`；
工作区副本 `.scratch/arch-review-20261222/architecture-review.html`）。

**候选（全部落盘 TECH_DEBT.md 候选区，未选/未实施）**：
- **C1（Strong，Top recommendation）**：18 个表族知识横跨双 crate、散在 12+ 处（每族约 1,300 行成本）→
  一个表族 module 拥有 schema/读写校验/行编解码/快照差异/命令 UI 骨架，各族只声明字段差异 → **TD-246**。
- **C2（Strong）**：运行期控制 seam 只共享一半——GUI 除 `setRsuSpeedLimit` 外都委托主库
  `dispatch(&mut Simulator)`，唯独 RSU 限速复制了校验/active 判定/4 条文案（`legacy_api` 绑 `ServerState`）→
  收进主库 `&mut Simulator` seam、两端各一 adapter → **TD-247**。
- **C3（Worth exploring）**：同一张表三份真相（XML doc / `NetworkEditModel` / GUI `*Row`），同步/回滚/撤销边界
  靠调用方（`apply_drafts`/`backfill`/`move_car_route_marker`/每帧 `before_ui` 快照）→ 行草稿 module 拥有原子编辑
  → **TD-248**。
- **C4（Worth exploring）**：画布交互准入与优先级留在 `app.rs`（`editor.path()==net_path` 五次重复守卫、
  右键优先级、两套拖拽、模式 getter/setter）→ 编辑器自守的画布交互 module → **TD-249**（与 TD-244/245 同源更宽）。
- 已考虑但放弃：`EditorCommand` 巨型枚举单列（删除测试显示值得保留，TD-235 已定）；三份原子写/两套防抖
  （删掉只是搬移十来行）。

**结论**：本轮不实施重构（架构审查为路线末项；候选已入 TECH_DEBT 供后续立项）。工作树干净，无源码改动。

## 维护（2026-12-21）：CI 逻辑修复与复核

**动机**：用户问「这个仓库 GitHub 挂载的 CI 检查有没有逻辑错误、编写错误」，评审后要求「把你说的全修一遍，并复核一下」。

**基线**：`81d302f`；本轮只改 `.github/workflows/ci.yml`、`tools/gate.py`、`tools/proto_smoke.py`、`tools/m2_parity_diff.py`、`scripts/pool_cleanup_check.py` 与跟踪文档（CODE_WIKI / DOCUMENTATION_STANDARDS），未改 `src/` 与 `Cargo.*`。

**改动**：
- CI `rust`（ubuntu+windows）改跑 `python tools/gate.py --fast --skip-runs-refs --skip-private-docs`：gate.py 新增两个透传 doc_sync 的干净克隆参数，并把 build/test 固定 `--locked`；CI 因此强制 `^warning: ≤18`、分目标测试地板（≥804）与 doc_sync。
- CI `protocol` 合并原 `protocol-smoke` 并补 5 份黄金语料：fixture 派生改 `re.subn` 断言恰好 1 段且无残留；`proto_smoke.py` 新增 `--expect-asserts N`（CI 从 `gate.PROTO_SMOKE_ASSERTS` 读取），`report()` 对分节之和/总数不一致也返 exit 1；`m2_parity_diff.py --net` 同步改写 `reset`/setup 中 `start.roadNetworkXmlFilePath`，使干净克隆可用入库 golden 派生的 highM 路网跑 M2/M4-empty/M5/M6；失败时上传临时目录日志。
- `repository-checks` 原条件步骤在干净克隆恒跳过，改为无条件跑 `doc_standards_check.py --self-test` 与新增的 `pool_cleanup_check.py --self-test`（6 组临时夹具）。
- CI 全 job 加 `timeout-minutes`；临时目录按 `run_id`/`run_attempt` 隔离；GUI headless bench 改为冒烟并断言输出含 `steps=30` 与 egui 指标行（不设性能阈值）。

**复核实测**：
| 项 | 结果 |
|---|---|
| `python tools/gate.py --fast --skip-runs-refs --skip-private-docs` | 4/4 PASS：build exit 0 / warnings 0 / tests 911（lib 903 + main 7 + traj 1，failed 0）/ doc_sync PASS |
| 干净归档克隆（无 AGENTS/DEV_LOG/runs）同命令 | 4/4 PASS（同测试读数）；`doc_sync --skip-*` 与 `gate --fast --only doc_sync` 均 exit 0 |
| `proto_smoke.py ... --expect-asserts 211` | exit 0；汇总 `通过 211/211`、`分节之和 211 == 总 211`、`期望断言总数 211 == 实际 211`；另用空 `Smoke` 调 `report(211)` 得 exit 1（守卫可失败） |
| 5 份语料（M2/M4-DCP/M4-empty/M5/M6） | 全 `ALL GREEN`，合计 37/32/4/20/36 项；M6 `--net` 覆盖后 `start` 路径改写为 clean fixture |
| GUI | `cargo test --manifest-path gui/Cargo.toml --release --locked` 163 passed / 0 failed；`--bench 30` 输出匹配 `steps=30` 与 `ui_egui_shapes_mean/vertices_mean` 断言 |
| Python 自检 | `gate.py --self-test`、`gui_smoke_check.py --self-check` 10/10、`doc_standards_check.py --self-test`、`pool_cleanup_check.py --self-test` 6 组、`check_no_window.py .`、`doc_sync.py --check --skip-runs-refs --skip-private-docs` 全 exit 0 |
| `gate.py --full --skip-runs-refs --skip-private-docs` | **13/13 PASS**（g1 `447232A8…` / 89,437,420 B、proto_smoke 211/211、corpora 5/5、bands/self_test/switches/deps/churn/api_surface 全 PASS） |

**否证/边界**：未新增缓存 action（属耗时优化，避免引入额外外部依赖）；未在 GitHub 真实 runner 上重跑（本地已按干净归档克隆模拟 rust/repository-checks，并按 CI 命令逐条复跑 protocol/GUI 步骤）；`m2_parity_diff` 的 `--net` 只改写 `start` 路网输入、不改期望串。

## 维护（2026-12-21）：全库检查与大清扫

**动机**：用户要求对仓库做一次全库检查与大清扫，清理冗余文档、过时构建产物与临时产物（已授权删除）。

**盘点与边界**：基线 `ce96ab7`；工作区干净。`runs/` 按 AGENTS.md §6 口径逐文件核对文档反引号引用与批次边界：5 项基准 + b37 + 批次≥79 验收/A-B 证据 CSV 及近批 e2e/benchmark 结果目录全部保留；删除的仅为 17 个无引用临时日志（旧 gate 输出、proto/parity 冒烟日志）。`research/` 下 3 个 ignored 文件仍被 `src/sim/view.rs` 及调研报告作为设计一手材料引用，未删；`dist/` 当前 0.2.0 包与说明保留。

**清理**（全部经 `F:\tools\bin\safe-rm.ps1` 移入回收站，可恢复）：`.scratch/`（415 文件 / 90.01 MB）、`target/`（833.8 MB）、`gui/target/`（2531.6 MB）、scripts 与 tools 下的 __pycache__、`.serena/cache`、dist 下 0.1.0 旧包（rar/zip）与 `runs/` 17 个临时日志；共 25 项（含目录）。清理后 `runs/` 275 文件 / 3884.7 MB。

**验证**：`python scripts/doc_sync.py --check` 通过；`python scripts/doc_standards_check.py` 通过（仅保留既有 CODE_WIKI.md 82,736 B 分卷提示）；`python scripts/pool_cleanup_check.py` 合规。`git status --short` 为空；未改源码，无需重跑构建/测试。

**否证/边界**：未删除 `runs/` 中未引用的 b79–b84 CSV 与 paired_bench/e2e_restart_smoke/verify_smoke（按批次≥79 证据/e2e 结果保留规则）；未删除 `.scratch` 之外的历史 `devlog/` 与内部流程文档；`.scratch` 中历史坐标引用按 AGENTS.md §6 已声明失效不修。

## 维护（2026-12-19）：取消「不做 GUI」定位（文档、注释、CLI 文案同步）

**动机**：用户拍板不再保留「不做 GUI」共识；仓库更名为 `LiikeSim-rust`，README 已在上一提交 `8a860d2` 更新。原「无头服务、不做 GUI 与编辑器」是 §2.0.2 判据与已知差异 #38/#41/#64 等的依据，取消后逐处复核。

**改动（纯文档/注释/CLI 文案，无默认路径行为改动）**：
- `PROJECT_REFERENCE.md`：§1 定位改为 Rust 重写 + 当前 socket 服务形态；§2.0.2 第 3/4 行与判据、§2.0.3 NMV 增补改为「当前未实现 / 当前无 GUI 输入表」并写明补齐路径；§4 #41/#64 索引同步；§6 增 ADR-12。
- `reference/adr.md`：新增 ADR-12（取消不做 GUI 定位，并列出受影响条目与不变边界）；`reference/known-differences.md`：#38、#41、#64 改为当前形态口径；`reference/known-differences-1-20.md`：信号灯色上色 `lampChange()` 改为当前无 GUI 消费者、后续补齐。
- `scripts/dist_usage.md`：headless 版→socket 服务版；删除「没有 GUI 不是缺点」表述，范围说明改为「当前尚未包含 GUI（不再排除）」。
- `wiki/socket-api.md`：NMV 3 条成功串改为「当前架构无该通道；GUI 接入后补齐」。
- 源码注释/CLI 文案：`src/main.rs`（去掉 headless 限定；「不在此范围」→「尚未实现，GUI 不再排除」；无参横幅去掉 headless）、`src/nmv_api.rs`、`src/signal.rs`、`src/server.rs`、`src/sim.rs`；均不改逻辑。

**不改**：`DEV_LOG.md` / `TO-TICKETS.md` 历史条目与归档保留原样（历史事实）；`README.md` 已在 `8a860d2` 更新。

**验证**：
- `python scripts/doc_sync.py --check` PASS；`python scripts/doc_standards_check.py --check` OK；`python scripts/pool_cleanup_check.py --check --candidate-section "## 技术债候选区"` OK。
- `python tools/gate.py --fast` 4/4 PASS：build exit 0、`^warning:` 0、tests 806（lib 798 / main 7，合计含 traj 1）、doc_sync 0。
- `python tools/gate.py --full --only g1,proto_smoke` 2/2 PASS：G1 逐字节 `447232A8…` / 89,437,420 B；proto_smoke 211/211、分节和一致。
- 提交后 `python tools/gate.py --full` **13/13 PASS**（tests 806、warning 0、G1 逐字节、5 语料 5/5、churn 人写 +57/−42=99、api_surface 0）。
- 说明：`src/sim.rs` 仅改顶部注释（hash 变化），G1 轨迹逐字节不变。

**否证/边界**：本批无行为改动；未重新打包 dist（`scripts/dist_usage.md` 改动会在下次打包生效）。若后续实现 GUI，需按 ADR-12 另立项并补验收。

## 附录：`LS_*` 开关登记历史（自 `AGENTS.md` §4.7 迁入，2026-12-18）

> 批次 210（2026-12-24）用户明确批准 39 → 40，LS_DEMAND_SEED 独立控制 Rust 需求流，缺省不变。

> 来源 = `AGENTS.md` §4.7 的长历史块（`/retro` #5：AGENTS 只留规矩 + 指针）。以下为**加开关当时**的
> 增量登记原文（`X → Y` 不是当前值；当前集合/默认值以 `CODE_WIKI.md` §6 的 `env_switch_count` 机械标记与
> §6.1–§6.4 表为准）。新增开关仍须用户明确批准，并登记到 `CODE_WIKI.md` §6。

> **36 → 37 → 38 → 39（2026-12-14/15，用户预授权：全自动档）**：批次 97 `LS_ENTRY_CLEAR_EXCLUDE_TRANSFER`、
> 98 `LS_DEMAND_MERGE_CARINPUT`、99 `LS_ENTRY_CLEAR_TYPE_LEN` 三个默认关开关（默认路网绑定均 0，
> 全部保持默认关）；详见 `DEV_LOG.md`〈批次 97 复核补记〉〈批次 98〉〈批次 99〉。
> **35 → 36（2026-12-14，批次 88 T-88A，用户预授权：本会话全自动档「跳过审批按推荐」）**：
> 新增 `LS_SPAWN_HOLD_FREEZE`（**默认关** = 源码语义；`=1` 复现旧「速度冻结」，是逐字节回退装置）：
> 启动保持期照跑速度链、终值取 `min(链, 当前速度)`——源码 `PedestrianYieldAdvisorImpl:44-50`
> 返回当前速度作 cap、`VehicleFollower:83-84` 的 `if (cap < nextSpeed)` ⇒ **只禁加速、允许减速**。
> 旧实现把整条速度链短路 ⇒ 头 4 步连刹车都不允许（原版 4.94% 的车在这 4 步净减速、median −0.40 m/s）。
> **实测入默认**：7 项仍 6/7，`stop` 400→**392**、ramp 9.646→**9.793**、merge 11.311→**11.356**、
> `lane_changes` 2135→**2145**（余量 22→**32**）、inject 0.644→0.645；`veh` 44.73→**44.603**（本已 ✗）。
> **G1 已重冻结**（回退装置 `LS_SPAWN_HOLD_FREEZE=1` 逐字节复现旧值，均**以
> `PROJECT_REFERENCE.md` §2.3 为唯一权威处**，本文件不写 G1 字面量）。登记：`CODE_WIKI.md` §6.2；
> 详见 `DEV_LOG.md`〈批次 88〉。
> **34 → 35（2026-12-14，批次 84 T-84B，用户预授权：本会话全自动档「跳过审批按推荐」）**：
> 新增 `LS_DEMAND_LAMBDA_2DP`（**默认关 = 现行为**；`=1` 开 = 源码口径的 λ）：
> 原版 `Init.java:341-342` 的 `CommonUtils.divideTwoDecimal` = **float 除法 + `DecimalFormat("0.00")`**
> （HALF_EVEN）⇒ 本路网 λ 取 2 位小数（0.49 / 0.92 / 0.48 / 0.17 / 0.28 / 0.16）、期望需求 +0.4%。
> **实测未入默认**：7 项仍 6/7，`veh` 44.73→**44.889**（仍差 0.81），但 `lane_changes` 余量 22→**7**、
> ramp 9.646→**9.482** ⇒ 保真正确却换薄护栏，默认关保留作对照；已知差异
> `PROJECT_REFERENCE.md` §4 #57。**默认路径逐字节不变**（G1 未重冻结）。
> 登记：`CODE_WIKI.md` §6.3；详见 `DEV_LOG.md`〈批次 84〉。
> **33 → 34（2026-12-14，批次 83 T-83A，用户预授权：本会话全自动档「跳过审批按推荐」）**：
> 新增 `LS_DEMAND_STACK`（**默认关 = 现行为**；`=1` 开 = 原版「对象栈」需求模型）：建栈时固定
> id/车型/计划秒（`VehicleBuilder.java:26-48`）、每秒清单 `pop()` = **LIFO**（`VehicleManagement.java:65-70`）、
> 受阻车**带身份**顺延到下一秒栈顶（`:248-253`）；id 形态变 `{路段}_{计划秒}_{桶内序号}`
> （`TrafficUtils.generateVehicleId:19-26`）。车数抽样只走一遍（车型独立派生流）⇒ 开关不改每秒
> 需求车数。**实测未入默认、零验收收益**：7 项仍 6/7，`veh` 44.73→**44.618**（更差 0.11）、其余六项
> 在带内小幅移动；轨迹侧 id 语义与延迟分布（d==0 28.3% vs 原版 31.3%）与原版同形 ⇒ 保留作对照。
> **默认路径逐字节不变**（G1 未重冻结）。登记：`CODE_WIKI.md` §6.3；已知差异
> `PROJECT_REFERENCE.md` §4 #56；详见 `DEV_LOG.md`〈批次 83〉与 `TECH_DEBT.md` 复核关闭表 TD-145。
> **32 → 33（2026-12-14，批次 79 T-79A，用户预授权：本会话全自动档「跳过审批按推荐」）**：
> 新增 `LS_NO_LC_RESET_HOP`（**默认开**，`=1` 关 = 旧默认）：进入 **`Connection` 型**连接器时清
> 4 个换道增益（源码字面 `UpdateVehicleLocation.java:219-230` 的 `initAllParameter`；本路网
> `RdConnection`（edge2→3）只清换道状态）。旧默认两种换段都只清 `veh.change` ⇒ 增益带着跨段走
> （`edge4 2→1` 217 次里 209 次进 edge4 前最后在 edge3 lane2）。**实测入默认、轨迹 5/7 → 6/7**：
> `lane_changes` 2338→**2135**（进带）、merge 10.928→**11.311**、ramp 9.539→**9.646**、halting
> 0.107、stop 400、inject 0.644；代价 `veh` 45.497→**44.73**（本已 ✗）。**G1 已重冻结**
> （新值与回退装置 `LS_NO_LC_RESET_HOP=1` 的旧值均**以 `PROJECT_REFERENCE.md` §2.3 为唯一权威处**，
> 本文件不写 G1 字面量；两次独立跑同值、关掉可逐字节复现旧值）。登记：`CODE_WIKI.md` §6.3；
> 详见 `DEV_LOG.md`〈批次 79〉与 `PROJECT_REFERENCE.md` §2.2/§2.3。
> **31 → 32（2026-12-14，批次 76 T-76B，用户预授权：本会话全自动档「跳过审批按推荐」）**：
> 新增 `LS_LC_LANE_WIDTH`（**换道横向完成阈值改用单车道宽 3.5 m**，布尔，**默认关 = 现行为 = 路幅宽**，
> **源码对齐项**——原版 `LC2013ModelImpl.java:1067` 的 `currentLane.getRoad().getWidth()` 是
> 每车道一个的 `sprite/Road`、宽度 = `<lane width>` 3.5；本实现用 `<route width>` 7.0/10.5
> ⇒ 横向要走两个车道宽才算完成，时长 2.65 s → 3.57/3.80 s）。**实测判负、未入默认**：
> 当前 62.5% 的换道起手在跨路段时被清掉（808/2157 跑完），时长压短会让更多换道跑完，
> `lane_changes` 2338 → **2576**（离带上限 2243 更远）；同时 halting 0.109→**0.056**、
> stop 405→**214**、merge 10.928→**12.173**、veh 45.497→**42.548** ⇒ **2/7**。
> 保留作对照；登记：`CODE_WIKI.md` §6.3；详见 `DEV_LOG.md`〈批次 76〉与 `TECH_DEBT.md` 复核关闭表 TD-147。
> **31 → 31（2026-12-14，批次 75，**未新增、只改名 + 翻默认**）：`LS_NO_MANDATORY_SLOW`
> → `LS_MANDATORY_SLOW`（**默认关**，`=1` 复现旧行为）。理由：原版 `LC2013ModelImpl.adjustSpeed`
> 在 823 个反编译 `.java` 里**零调用点**（死代码），旧默认开属自造机制；`LS_NO_*` 命名只适用于
> 「默认开」的机制，翻默认必须同时改名，否则「关的开关」会变成「开的开关」。`LS_*` 计数不变。
> 同步改了 `DEFAULT_MIN_GAP_EXTRA` 5.0 → 3.5（标定重定，G1 已重冻结，权威值见 `PROJECT_REFERENCE.md` §2.3）。
> 登记：`CODE_WIKI.md` §6.1；ADR-10。
> **30 → 31（2026-12-14，用户批准，批次 65 T-65A）**：新增 `LS_CONN_LEADER_SAME_CONN`
> （**连接器相「同车道前车」只认同一条连接器的车**，布尔，**默认关 = 现行为**，**源码对齐项**——
> 原版 `VehicleDto.findPredVehicle:192-223` 对 transfer 车按 `getNextConnection()` 等值过滤，
> 两股合流车在节点内互不可见；本实现按 `(edge,lane)` 建索引使两条 3→4 连接器共用 `(4,2)`，
> 默认会把另一股车当同车道前车、跨 lane 冲突被双重计数）。**实测判负、未入默认**：
> 默认档 `stop_events` 427→**474**（靠向原版 493）、`veh` 45.99→46.93，但 halting 0.131→**0.148**、
> ramp 8.243→**7.813**、merge 10.303→**9.910**、inject 0.602→**0.595**；源码字面成员集
> （`LS_ZIP_APPROACH=0`）下**零效果**。登记：`CODE_WIKI.md` §6.2。
> **29 → 30（2026-12-13，用户批准，批次 50B T-50B）**：新增 `LS_ZIP_RELEASE_FRAMES`
> （**合流站放行的停驶帧数门槛**，数值型，**默认 0 = 关 = 现行为**，**标定项**——原版
> `zipperMergeVehicles` 的合流约束没有帧数上限）。开 = 速度链 ④ `cap_zip` 对「已连续停驶
> `≥ n` 帧 ∧ 合流虚拟前车速度 `> 0`」的车输出 `min(链上当前速度, 虚拟前车速度)` 而非跟驰值。
> 停驶帧数复用 `Vehicle::ped_stopped_frame_count`，不新增逐车字段；命中量 = `zip_release_hit`。
> **实测判负、未入默认**：绑定 537/86/48 次（N=10/15/20），dwell ≥2 s 6.1%→**0.6%**（N=10）——
> 长尾巴确实被削掉，但 halting 0.131→**0.144/0.150/0.139**、stop_events 427→**512/508/460**、
> ramp 8.243→**7.870/7.928/8.279**、merge 10.303→**9.940/9.956/10.229**；
> e2e `mean_reward` −7.062→**−7.420**、`stop_event_count_sum` 419→**440**。
> 保留作对照。登记：`CODE_WIKI.md` §6.2。
> **28 → 29（2026-12-12，用户批准「先落地看实测」，批次 49 TD-126）**：新增 `LS_FOLLOW_LANE_CAP`
> （**跟驰分支按车道限速封顶**，布尔，**默认关 = 现行为**）。源码依据：原版 `CalculateSpeed:82`
> 取 `speedLimit = lane.getSpeed()`（本路网 30.0）→ `:91` 作为 `desSpeed` 传入 `followSpeed` →
> `:115` `Math.min(kraussFollowSpeed, desSpeed)` ⇒ 跟驰被车道限速封顶；本实现只夹 `maxSpeedCopy`（33.33）。
> **实测判负、未入默认**：超速样本确实归零（44,827 → 0，max 33.33 → 30.00，与原版一致），
> 但 ramp 8.243→**7.516**、merge 10.303→**9.542**、stop_events 427→**548**、
> halting 0.131→**0.170** ⇒ 验收 3/7 → 2/7。保留作对照。
> 登记：`CODE_WIKI.md` §6.2。
> **27 → 28（2026-12-12，用户批准「批准」直接授权，批次 47 H11）**：新增 `LS_INIT_GAP_CONSISTENT`
> （**投放初速与入场跟驰的余量一致性**，布尔，**默认关 = 现行为**）。背景：`safe_init_speed` 默认用
> `gap_extra = 0`（对齐原版只减 XML `minGap`），而新车入场后立刻走 `follow_speed_for`
> （入口区余量 `entry_gap_extra = 2.0`）⇒ 余量跳变 2 m。开 = 初速改用入场同源余量。
> **实测判负、未入默认**：整跑轨迹与默认**逐字节相同**（`AD3EBCD6…`）——单测证明开关确实改变
> `safe_init_speed`（`init_gap_consistent_switch_is_wired`），但本路网真实投放序列里不改变二分收敛点。
> 保留作对照（同 `LS_LC_LINE_BOUND` 等的处置）。登记：`CODE_WIKI.md` §6.2。
> **26 → 27（2026-12-09，用户批准，T-003 seed）**：新增 `LS_SEED`（**仿真核可控随机种子**，ADR-001 方案 B：
> 仅接管 `Simulator.rng`，`obstacle_rng` / `DemandSource.rng` **不动**（两者独立性是明确保留的不变量）；
> 未设或非法值均落回旧硬编码常量 `0x5DEE_CE66_D0F1_1234` ⇒ 默认轨迹逐字节不变，由 `gate.py --full` 的 g1 段背书。
> 登记：`CODE_WIKI.md` §6.4；ADR 见 `.scratch/t003-seed/ADR-001-seed-semantics.md`）。
> **25 → 26 的上一次放开（2026-12-09，用户批准）**：新增 `LS_SPAWN_HOLD_STEPS`（自然投放车保持初速步数，
> 当时**默认 0 = 现行为**，实测判负：hold=4 与默认几乎无差 ⇒ 保留作对照，同 `LS_LC_LINE_BOUND` 等的处置）。
> ⚠ **该「默认 0」已于批次 28（2026-12-10 / TD-78）翻成 4** —— 上面那句只保留为**加开关当时**的历史记录，
> 当前默认与语义以 §4 第 7 条的 `G1` 行、`CODE_WIKI.md` §6.2 与 `PROJECT_REFERENCE.md` §2.3 为准
> （`=0` 现在是**显式关闭**，不是「现行为」）。
> 「零新增」仍是默认纪律：再加开关必须同样先拿到用户明确批准并在此登记。


## 来源：TO-TICKETS.md

> 迁入范围：完整批次节（批次 231–200）与 `## 历史归档索引` 原「当前实况（2026-12-24 体量整理）」历史段落。原文逐字未改、编号不变。

### 批次 231（2026-12-25）——技术债全量折回消费（T-1020–T-1027，消费 TD-289–292、TD-299–301；TD-293/TD-289b 不立项）

- ✅ T-1020（`08cd178`，TD-289a）：删除 `AppRequest`/`MacNode.app_requests` 无界观察队列与两处 push；定时语义保留 `TimerRecord`；源级守卫扫描 `wireless_mac.rs`/`mac.rs`/`app.rs`；lib 1083；G1 不变。
- ✅ T-1021（`e9b13a7`，TD-290）：M3 `update_node_state` 对坏 `phy_rate_bps` 按 `from_attrs` 口径回落默认 6e6；0/NaN/负/inf 构造测试断言传输/交付且不卡 `Transmitting`，合法值保留；lib 1085。
- ✅ T-1022（`0e2e999`，TD-291）：新增 `data_retry_after_lost_ack_succeeds` / `rts_retry_after_lost_cts_succeeds`（真实事件时钟，变异删 retry `schedule_backoff` 双红）；种子隔离两测试显式断言无 VSL 区/无目标限速前提；lib 1087。
- ✅ T-1023（`6052f06`，TD-292a-c）：`EventTime` PartialEq 与 Ord 同用 `total_cmp`；`EventKind`+`EventPayload` 合并为单一 `Event`（载荷内联、穷尽匹配、无静默 no-op）；`BsmSnapshot` 去重坐标/速度分量读 `MacNode.state`；lib 1088。
- ✅ T-1024（`e1b38ad`，TD-292d）：`wireless_mac.rs` 纯搬移拆为 `wireless_mac/{mac.rs,app.rs,tests.rs,mac_tests.rs,app_tests.rs}`（核心留 `wireless_mac.rs` 655 行）；`gate --only churn` moved 1877/1877、人写 +61/−37=98；测试 1088 不变。
- ✅ T-1025（`fee8792`，TD-299）：删除 `run_contract.running_server`，四 runner 统一 `with rc.start_server(...)`；`vsl_coverage` `_server_start` contextmanager 化去 `finally: stop()`；补 `__exit__` 异常优先/stop 失败传播/源级守卫；pytest 125 passed/118 subtests。
- ✅ T-1026（`e85e91a`，TD-300）：`ShadowingCache` 键类型化 `ShadowKey::{Single, Pair}`；单/对键同文本不共享条目测试；变异单键走 `pair_key` 杀死；lib 1089。
- ✅ T-1027（`9131c71`，TD-301）：GUI `PlanDefaults` 类型化一次解析 + 校验（13 条非法输入断言、`OnceLock`，非法资源 fail loud）；`window_ui` 静态切片不重建 Vec、`validate` 走已解析 bounds；GUI 286 passed。
- 关闭（不立项）：TD-293（Java CTS fallthrough 在 M3 无路由协议/邻居表 ⇒ 零可观测面，M4 接 OLSR 重评）；TD-289b（`shadow_cache` prune 与 Java `clearCache()` 0 调用点/源码忠实冲突，无长跑压力实测）。
- review 修正 `b2d0f72`（review-231 **通过，0 阻断**）：README 去 `running_server`、`ServerProcess.__exit__` body 异常+stop 失败补 `logger.warning`、GUI `plan_json.timing` 测试改对照默认值原始对象（变异删 `preheat` 红）、移除未读 `PlanDefaults.engines`、守卫纳 `channel.rs`、补 `log_path`/`cwd` 断言。
- 总门禁：`gate --full` **14/14 PASS**（HEAD 文档收尾；tests 1097 = lib 1089 + main 7 + traj 1、warnings 0、G1 `447232A8…0EAB`/89,437,420 B、proto_smoke 211/211、corpora 7/7、python exit 0）；pytest 125 passed/118 subtests；GUI debug/release 各 286 passed；`wireless_probe phy_mac highM 30 s` 冒烟 exit 0（stats 与批次 229/230 基线一致）；独立评审 review-231 结论见 `DEV_LOG.md` 批次 231。证据 `.scratch/techdebt-consume-20261225/evidence/T-1020..T-1027.md`、`review-fix.md`。

### 批次 230（2026-12-25）——架构优化（T-1015–T-1019，消费 TD-294–TD-297；TD-298 不立项）

- ✅ T-1015（`00b5098`，TD-294）：VSL 语义单一 owner（`VslControl::has_zone/record_broadcast/has_phy_vsl_limit/retain_phy_vsl`；`wireless_mac` 不再重算区判据/直接写广播与清理）。lib 1080；`gate --fast` 4/4、G1 不变。
- ✅ T-1016（`904ec69`，TD-295）：`run_contract` server lifecycle seam（`ServerProcess`/`start_server`/`running_server`）+ `sweep`/`cross_engine` 正式时序从 `plan_contract.default_timing()` 派生；pytest 116。
- ✅ T-1017（`00e0a48`，TD-295）：`policy_runner`/`vsl_coverage` 接入共享 lifecycle；`DEFAULT_TIMING`/`--dt` 从 owner 派生；pytest 119。
- ✅ T-1018（`4b508b0`，TD-296）：新增 `benchmarks/vsl/plan_defaults.json`；`plan_contract`/`task_record`/GUI 共用；GUI 测试断言同源；GUI debug/release 各 284。
- ✅ T-1019（`909596b`，TD-297）：M2/M3 共用 `ShadowingCache`（单一 `ShadowEntry`/命中容差/抽样）；lib 1081；G1 不变。
- review 修正 `b1f41e8` + `9d31088`（review-230 **通过，无阻断**）：清理日志 `logger.warning`、M3 无 OBU 清理测试、readiness 日志关闭断言、`integer_bounds`/`timing_cli_args`、`scenario_library` 计划边界 owner。
- 总门禁：`gate --full` **14/14 PASS**（HEAD `9d31088`；tests 1090 = lib 1082 + main 7 + traj 1、warnings 0、G1 `447232A8…0EAB`/89,437,420 B、proto_smoke 211/211、corpora 7/7、python exit 0）；pytest 120 passed/118 subtests；GUI debug/release 各 284 passed；`wireless_probe` phy_mac highM 30 s 冒烟 exit 0。详见 `DEV_LOG.md` 批次 230 与 `.scratch/arch-opt-20261225/evidence/T-1015–T-1019.md`、`review-fix.md`。

### 批次 229（2026-12-25）——无线通信 M3 `phy_mac`（T-1010–T-1014，ADR-31）

- ✅ T-1010（`8d76114`）：M3a `phy_mac` 模式接入、通信事件时钟、全节点注册与应用定时；人写 +958/−18=976；lib 1049；0 warning；G1 逐字节；2 条变异红证。
- ✅ T-1011A（`0f9ef22`）：M3b-1 共享信道全节点广播/接收判决/重叠干扰（PHY 核心）；人写 +859/−72=931；lib 1054；M1–M3 变异全杀（原 T-1011 单票实测 +1398 破 1000 硬上限 ⇒ 按 spec 修订 2 拆 A/B）。
- ✅ T-1011B（`7009240`）：M3b-2 NAV、物理载波侦听（`energyDetectionThreshold_dBm=0.0`）、`MacFrame.setDuration` 固定 6e6（RTS 3 SIFS）；人写 +323/−17=340；lib 1060；B1–B3 变异全杀。
- ✅ T-1012（`1277cfa`）：M3c MAC 状态机（DIFS/退避/CW/CS/NAV/重传 + RTS/CTS/ACK 握手；源码缺陷保留并测试锁定）；人写 +932/−20=952；lib 1072；M1–M3 变异全杀。
- ✅ T-1013（`6eda23b`）：M3d 应用交付语义（`(src,seq)` 去重、RSU BSM 缓存、OBU VSL apply/clear、10 Hz 离区清出、RSU VSL 广播记账）+ 公开 `PhyMacStats`/`Simulator::phy_mac_stats()`；人写 +610/−24=634；lib 1079；M1–M3 变异全杀。
- ✅ T-1014（`0a5120c` 收尾 + `a6ea14a` 评审修正）：`wireless_probe` `phy_mac` 表格 + `# stats`；固化 `benchmarks/wireless/fixtures/highM_30s_phy_mac.txt` + 往返测试；`benchmarks/wireless/REPORT.md` M3 实测节（highM 30 s 三模式对照 + 密度梯度）；ADR-31 与 `PROJECT_REFERENCE.md` §6 索引；wiki/README/DEV_LOG/TO-TICKETS 收尾；`gate --full` 14/14 PASS（各票最终门禁与实测详见 `DEV_LOG.md` 批次 229 与 `.scratch/m3-kickoff-20261225/evidence/T-10xx.md`）；独立评审 review-m3 **无阻断**，非阻断项：注释同步 `a6ea14a`，其余记 TECH_DEBT TD-289–TD-293。

### 批次 228（2026-12-24）——剩余 P2/P3 技术债（T-1005–T-1009，消费 TD-284–TD-288）

- ✅ T-1009（`1c35f81`，TD-288）：`java_number::double_text` 成为 Java `Double.toString` 唯一 owner（1e-3/1e7 阈值、科学计数、非有限值）；`proto_util::java_double_text` 与 `sim::wireless` 共用；同步已知差异 #15/#47；`PhyVslState.active_vsl_source` 保留单 RSU 对齐并写明多 RSU 边界；G1 逐字节不变。
- ✅ T-1008（`ae1686e`，TD-287）：`benchmarks/wireless` 公开 helper docstring 补齐；`record_steps` 对 BSM 响应做 schema 与序列连续性校验（缺失 `messages`/空 dict/类型错误/跳号/`nextSequence` 不一致/`firstAvailableSequence` 回退均 fail loud）；新增真实探针 fixture `highM_30s_{ideal,phy}.txt` 与解析往返/文档测试；pytest 113 passed/118 subtests。
- ✅ T-1007（`4474ef5`，TD-286）：新增 `tools/model_validation.py`、合成直路 fixture 与 `benchmarks/model_validation/REPORT.md`；highM / m4 采集点变体 / 合成直路 / 需求 seed 场景各重复两次报告可复现性；采集点不变性、需求种子敏感性、独立几何/运动学边界；明确仅 highM 有 7 项验收带，其他场景不声称准确度；5 条测试。
- ✅ T-1005（`f84b4a4`，TD-284）：`gui/src/road_editor.rs` 按职责拆出 `road_editor/{history,persistence,ui}.rs`；模块文档明确状态归属、保存/恢复/重做一致性约束与 TD-278/TD-279 回归；GUI debug/release 各 284 passed。
- ✅ T-1006（`47a6b6e`，TD-285）：README 移除批次 163–186 逐批历史/过期候选与活跃状态，保留当前状态、范围边界、GUI 能力与运行入口；TO-TICKETS 活跃区只留当前状态与归档指针；TECH_DEBT 归档过期处置节、清理剩余候选旧句；更新 wiki 模块/文件树。
- 总门禁：`gate --full` **14/14 PASS**（HEAD `8395a71`；tests 1041 = lib 1033 + main 7 + traj 1、warnings 0、G1 `447232A8…0EAB`/89,437,420 B 逐字节不变、proto_smoke 211/211、corpora 7/7、python exit 0）；pytest **113 passed/118 subtests**；GUI debug/release 各 284 passed；独立评审（review-228）无阻断、P3 已随 `8395a71` 修正；候选区 0 项；无活跃工单；无剩余 P2/P3 候选，M3 待后续立项。

### 批次 227（2026-12-24）——P0/P1 技术债折回（T-999–T-1004，消费 TD-278–TD-283）

- ✅ T-999（`d61805d`，TD-278）：GUI 保存/另存为前校验既有表格行与嵌套子行草稿和模型一致；存在未应用草稿时明确失败并保留草稿、脏标志与磁盘（「保存并继续」不关闭），新增 `save_blocks_unapplied_table_draft_and_close_preserves_it`；顺手修复 T-995 后 `gui/src/control.rs` 测试夹具缺 `Rsu.radio` 的编译断裂。GUI lib debug/release 各 283 passed。
- ✅ T-1000（`9381240` + 复核 `32f9d74`，TD-279）：`undo`/`redo` 恢复快照后按当前内容与 `baseline` 的实际差异补回 `restored_dirty`（不能假设栈底=基线；`MAX_UNDO_STEPS` 会截断旧快照）；恢复会话后重做必须标脏，重做后再次持久化/恢复仍脏，undo 回基线恢复干净；新增 `restored_session_redo_marks_dirty_and_roundtrips_dirty` 与 `restored_undo_past_truncated_history_stays_dirty`。GUI lib debug/release 各 284 passed。
- ✅ T-1001（`fde734a`，TD-280）：`benchmarks/vsl/trip_analysis.py` 同一 `(scenario_id, policy_id, 确定性输入)` 的 repeat 只保留最低 repeat 作为独立样本并输出 `deterministic_duplicates`；`n_pairs`/区间不被同输入 repeat 虚增；新增同输入/独立种子测试。
- ✅ T-1002（`40e9d12`，TD-281）：`compare_runs` 配对前要求 target/ref 统计期 `(preheat_s, max_s]` 一致；不一致记 `unpaired(reason=period_mismatch)` 与非空 `period_mismatches`，不进入配对；新增 `test_mismatched_analysis_periods_are_rejected`。
- ✅ T-1003（`06ba52d`，TD-282）：非默认步长时钟修复——跨整秒保留 `time_step` 余量、`whole_second_tick` 驱动 1 Hz VSL 相位、`current_time = time + time_step`；`dt=0.3/0.6/0.999` 100 步累计时间准确无重复且整秒事件（含信号相位）正确；默认 `0.1` G1 逐字节不变；同步 `validate_dt`/已知差异 #53/README/测试。
- ✅ T-1004（`8de140f` + 复核 `5a2577d`，TD-283）：CI `repository-checks` 改为 `python -m unittest discover -s tests -p "test_*.py"` 自动发现全部 Python 回归；`tools/gate.py` 新增 `python` 段并只挂在 `--full`（`--fast` 保持 4 段、`--full` 14 段，自检与文档同步），避免与 CI 显式步骤重复执行全部 Python 测试。
- 总门禁：`gate --full` **14/14 PASS**（tests 1040 = lib 1032 + main 7 + traj 1、warnings 0、G1 `447232A8…0EAB`/89,437,420 B 不变、proto_smoke 211/211、corpora 7/7、python 段 exit 0）；pytest 105 passed/118 subtests；GUI debug/release 各 284 passed；本批结束时后续候选 TD-284～TD-288 已在批次 228 消费（见上）。详见 `DEV_LOG.md` 批次 227。

### 批次 226（2026-12-24）——T-997 单 RSU 下行 VSL 广播接收（PHY 逐车应用/清出）

- ✅ T-997（`426f9da`）：PHY 模式新增下行 VSL 广播接收——`WirelessControl.pending_vsl` 事件表与 `submit_downlink_vsl` / `vsl_frame_bits` / `java_double_string`；`VslControl.phy_vsl`（逐车 `current_vsl_limit_kmh`/`active_vsl_source`，与 Ideal `vsl_latched` 分开）；`update_vsl_phy`（10 Hz 离区清出 + 整秒 1 Hz 广播/记账）与 `deliver_vsl_downlink`（OBU `handleTextCommand`：入区值变才 apply 共享 `type_max_speed`、区外 clear 恢复 `type_base_max_speed`、丢包保旧值、车辆退出/重置清理）；Ideal 分支早退保持 G1 逐字节不变。新增 3 条 wireless 单元测试 + 9 条 PHY VSL 集成测试（含丢包/离区/重进/共享上限/在途退出/RSU 停用）；文档更新 ADR-30 M2b、`wiki/vsl.md`、modules/file-tree/switches 与 test-list。验证：`gate --full` 13/13 PASS（tests 1039、warnings 0、G1 `447232A8…0EAB`/89,437,420 B 不变、proto_smoke 211/211、corpora 7/7、churn 人写 +733/−51=784、api_surface 0）；highM 30 s `vsl_trace` PHY 冒烟 exit 0（1..30 s 全部广播、444 个 latched 车样本、共享上限在 16.667/33.33 间切换）。边界：沿用整秒广播相位；不含 MAC 竞争/多 RSU；详见 `DEV_LOG.md` 批次 226。

### 批次 225（2026-12-24）——T-998 OBU/RSU 功率分离 Java×Rust 分箱对拍

- ✅ T-998（`d7d2e1b`）：新增 `benchmarks/wireless/`（`variants.py` 生成只改目标 txPower 的 base/obu_tx10/rsu_tx10 XML，`java_recorder.py` 步级记录 Java 发送尝试与 `getRsuReceivedBsms` 接收，`analysis.py` 10 m 分箱/合并/比较，`experiment.py` 串联 Rust Ideal/PHY + Java 独立重复）；`tests/test_wireless_bench.py` 10 条测试（覆盖 98%，pytest 103 passed/118 subtests）；`benchmarks/wireless/REPORT.md` 与 `research/wireless-gap-2026-12-24.md` 记实测。highM 300 s、Java 3 次/臂：合并接受率 base 0.1301 / obu_tx10 0.0519 / rsu_tx10 0.1300（rsu 0.1284–0.1316）；Rust Ideal 三变体输出逐字节相同，Rust PHY base 与 rsu 逐字节相同、与 obu 不同；Java 到达时延均值 2.7–4.2 ms vs Rust 312–313 µs；`gate --full` 13/13 PASS。边界：Java 需求随机源未播种，轨迹不可跨臂固定（独立重复按分布对照）；详见 `DEV_LOG.md` 批次 225。

### 批次 224（2026-12-24）——无线通信差异第一切片（T-995/T-996；ADR-30）

- ✅ T-995（M1）无线通信接口、独立随机流、事件时钟与无线电属性解析（`9adda33`，ADR-30）：新增 `src/sim/wireless.rs`（`WirelessMode` ideal/phy、`WirelessControl` 独立 RNG/在途事件表/阴影缓存、`flush_wireless` 步末时钟）、`LS_WIRELESS_MODE`/`LS_WIRELESS_SEED`（`LS_*` 40→42）、`RadioConfig` 解析 `<obu>`/`<rsu>` 无线电属性（缺省/坏值/非正 phyRate 回落 config.properties 默认）；默认 Ideal 路径 G1 逐字节不变（`447232A8…0EAB`/89,437,420 B）；22 条新测试（wireless 21 + network 2，含边界/退出/reset/RNG 隔离）；独立四轴评审无阻断、1 项应修已修（phyRate 非正/非有限与到达非有限丢弃）。
- ✅ T-996（M2a）单 RSU 上行 PHY 收包判决与 `wireless_probe`（`91bd0ed`，ADR-30）：`emit_bsms` PHY 分支提交传播/判决（LogDistance d0=1/n=3 → Shadowing σ=4 → Nakagami m=2，2.4 GHz 实参；rx<sensitivity 丢、SIR>=minSIR；`d/c + 1872/phyRate` 时延；到达序分配 sequence）；`examples/wireless_probe.rs` 10 m 距离分箱；实测 highM 60 s：Ideal 圆内 1.000，PHY 0–10 m 1.000 → 50–60 m 0.478 → 140 m+ 0；只改 OBU txPower 23→10：1274→480/8361；只改 RSU sensitivityr −92→−60：1274→593/8361（−72 无变化因 SIR 门限 ≈−69.96 dBm 主导）；`gate --full` 13/13 PASS（tests 1027、churn 人写 729、api_surface 0）。详见 `DEV_LOG.md` 批次 224。

### 批次 223（2026-12-24）——架构审查 C1–C5（T-990–T-994，消费 TD-273–TD-277）

- ✅ T-990 统一 VSL 实验 plan / formal timing / seed 文法契约（`8d9390e`，TD-273）：新增 `benchmarks/vsl/plan_contract.py` 唯一 owner，sweep/cross_engine/scenario_library/analyze/policy_runner/trip_runner 改适配；6 条新测试，pytest 88 passed / 113 subtests。
- ✅ T-991 结果快照改用 typed 队列行与检测器窗口读面（`153695a`，TD-274）：`ResultRecorder::queue_rows`、`detector_api::single_window_sample` / `window_average_speed_value`；GUI 删除 CSV/JSON 重解析；lib 996 / GUI 279 passed。
- ✅ T-992 收拢 VSL runner 证据/进程生命周期 seam（`78634e1`，TD-275）：新增 `run_contract.py`；跨模块 `_` helper 引用 31→0；pytest 90 passed / 113 subtests。
- ✅ T-993 深化 VSL observer harness 与 typed 命令/快照 seam（`fb46cd0`，TD-276）：新增 `schedule_contract.py`、`examples/common/mod.rs`、`try_rsu_set_speed_limit`、`VslVehicleState` / 批量 `vsl_vehicle_states`；三个 example 改 typed outcome；pytest 93 passed / 118 subtests、examples build 0 warning、三个 example 真实冒烟 exit 0；`API-SURFACE: vsl_vehicle_state` 已声明。
- ✅ T-994 统一图表系列调色板 owner（`2ea724f`，TD-277）：`gui/src/results.rs` 的 `CHART_PALETTE` / `chart_series_color` / `chart_series_color_hex` 由屏显与 SVG/PNG 共用；GUI 281 passed。
- 总门禁：`gate --full` 13/13 PASS，G1 `447232A8E869E9EF03A76674C119223303E93D9254E70B9DE29FD424AB920EAB` / 89,437,420 B 逐字节不变。

### 批次 222（2026-12-24）
- ✅ T-979 完整旅行成本、拥堵与跨场景统计评价（ADR-29）：新增 `examples/trip_observe.rs`（逐车 `trips.jsonl`、30 s `windows.jsonl`、控制期 `observer.json`）、`trip_runner.py`（固定或 T-978 策略日志生成新目录）与 `trip_analysis.py`（统一统计期 `(preheat, max]`、守恒与车辆秒核对、主线/匝道、入口等待、拥堵/出口、按 `(scenario_id, repeat)` 配对差值与 t 95% 区间；重复/无效/缺配对/零出口排除）。真实 `train-time-rise-d7-idefault`：固定 108 出口 2800、反馈 2674（与 T-978 一致）；n=1 不给区间；`fixed-90 vs fixed-108` 跨 2 场景 n=2 示例区间。详见 DEV_LOG 批次 222。

### 批次 221（2026-12-24）
- ✅ T-978 统一策略接口，建立固定与反馈控制基线（ADR-28）：新增 `control_policy.py`（梯级 60–108 km/h 固定与 mergeMeanSpeedMs 14/17 滞回反馈、纯函数边界/回放）与 `policy_runner.py`（复用训练程序 `LiikeSimEnv` 的 reset/时钟/观测/奖励/日志，服务器起停、逐窗落盘、`--compare-log`、`--replay-log`）。真实 highM 场景固定 108 与旧基线 114 窗一致（退出 2800、mean_reward −5.923391854966126；忽略墙钟、浮点 1e-9 容差）；反馈实跑产生全部 6 个动作（60/70/80/90/100/108），114 窗决策回放 ok。详见 DEV_LOG 批次 221。

### 批次 220（2026-12-24）
- ✅ T-977 VSL 逐车生效和动态响应诊断（ADR-27）：新增只读 `Simulator::vsl_vehicle_state`（进区/latch/路段相位/前车间距）与 `examples/vsl_trace.rs`、`benchmarks/vsl/vsl_diagnostics.py`；支持多段限速计划、按车道/车型/跟驰状态分层、命令/广播/apply/clear 延迟与速度响应、缺失与不可观察项报告；与 `runs/vsl209/coverage_rust/coverage.json` 在 1 s 网格对账通过（最大差 1.09e-5 m/s，容差 1e-4）。详见 DEV_LOG 批次 220。

### 批次 219（2026-12-24）
- ✅ T-976 扩展 highM 需求场景库、训练/验证/测试划分与场景计划（`433168e`）：新增 `benchmarks/vsl/scenario_library.py` 与 `benchmarks/vsl/scenarios/catalog.json`（train=9 / validation=4 / test=4；主线/匝道三时段百分比、需求种子、交互种子；有效体积+两种子签名拒绝跨集合/集合内重复与重复 id；标量/列表等价归一化）；`sweep.py` 支持 `scenario` 计划（单一场景×固定限速策略、`sc<id>.xml`、`sc<id>_s...` 任务、记录场景字段、旧默认/旧计划不变）；`analyze.py` 场景绑定校验与场景网络/双种子回放；`cross_engine.py` / `compare_engines.py` 拒绝场景计划/任务；新增 ADR-26。pytest 68 passed / 75 subtests；真实单任务两次实跑 114 窗匹配；`gate --full` 13/13 PASS（churn 人写 960）；G1 `447232A8…` / 89,437,420 B 逐字节、四个核心源文件指纹不变。详见 DEV_LOG 批次 219。

### 批次 218（2026-12-24）

- ✅ T-989 无线通信调研已补充工作量、实测及分阶段复刻方案，TD-268 仍待立项。

### 批次 217（2026-12-24）
- ✅ T-987 收拢 GUI 实验 runner 三阶段分发（消费 TD-270，`c559a01`）：sweep/replay/analyze 共用同一 `phases` 循环与失败/取消分发（退出码详情仍按 sweep/replay/analyze 命名），`analysis_complete` 补文档注释；新增取消发生在 analyze 阶段的回归测试。GUI debug/release 各 277 passed。
- ✅ T-988 GUI 重启后自动跳过已有 attempt 目录（消费 TD-272，`a91ce16`）：新增 `output_base` / `next_attempt_number` 扫描输出目录下既有 `attempt-<n>`（含文件项，忽略非匹配名），`start()` 用 `planned_attempt()` 取 max(内存 hint+1, 最大已有+1)，保留 `prepare` 的不覆盖守卫；新增测试覆盖 attempt-1/3/4(file)、非匹配目录与 hint 递增。GUI debug/release 各 278 passed；真实窗口冒烟 PASS（2 s / 138 帧 / 68.4 fps / 20.2 s）。

### 批次 216（2026-12-24）
- ✅ T-986 修正 Rust `effective.simulator_seed_controlled`（消费 TD-269）：`summarize_effective` 该字段改由任务 config/引擎契约的必填关键字参数 `sim_seed_controlled` 提供，不再读训练客户端恒为 false 的 `simulator_seed_controlled`；sweep/cross_engine 三处传入。Rust effective=true、Java effective=false；2 条测试先红后绿；pytest 54 passed/16 subtests，gate --full 13/13 PASS。

### 批次 215（2026-12-24）
- ✅ T-985 跨引擎与比较器按记录客户端种子校验（消费 TD-271）：`cross_engine.run_task`/`record_existing` 与 `compare_engines.load_windows` 三处 `sweep._validate` 传入计划/记录中的真实客户端种子，不再硬编码期望 42；非 42 客户端种子的跨引擎任务不再被误判 `wrong client configuration`。2 条测试先红后绿；pytest 53 passed/16 subtests，gate --full 13/13 PASS。

### 批次 214（2026-12-24）
- ✅ T-975 GUI 实验启动、回放与种子传递修复：attempt 根存计划/日志、sweep 写入未创建的 `data/` 子目录；补齐 `analyze.py --replay` 独立回放阶段（失败/取消不进入 Done）；客户端种子 `client_seed` 与仿真端 `LS_SEED`/`LS_DEMAND_SEED` 分离并全链记录/校验；GUI 增加需求种子入口（default 或十进制 u64）。原生 GUI 实跑 highM 单任务（默认与 client 77/interaction 7/demand 17）各 3600 s、114 窗匹配、Done 可打开报告；取消/重试、旧目录拒绝、端口占用均实测。详见 DEV_LOG 批次 214。

### 批次 213（2026-12-24）

T-980 已补充已知差异 #7 和无线通信调研，后续实验保留为候选 TD-268。

### 批次 211（2026-12-24）
- ✅ T-974 GUI 观察、编辑、分析布局和地图联动。三视图共用选中态，列表定位、路段高亮和编辑/分析双向定位已接入。

### 批次 210（2026-12-24）
- ✅ T-972 Rust 需求随机源独立配置与评估场景库（用户确认 Rust 范围，ADR-23）。验证见 DEV_LOG 批次 210。Java 未改。

### 批次 209（2026-12-24）——实验任务记录、跨引擎与 GUI 实验平台（T-971 / T-973 拆分）

| 编号 | 标题 | 结果 |
|---|---|---|
| T-973A | ADR-22 与共享任务记录模块 | `benchmarks/vsl/task_record.py`（schema_version=1、状态枚举、planned/effective、formal/smoke、原子写）+ 8 项测试；ADR-22 落 `reference/adr.md` 与 §6 索引。 |
| T-973B | sweep 子集/计划/结构化进度与 analyze 部分矩阵 | `sweep.py --plan`（子集/重复/`progress.jsonl`/`task.json`）、`analyze.py` 部分矩阵（`analysis.json`/缺项/动态 dashboard 头）；默认 54 回合仍兼容，旧结果可读；pytest 27 项通过。 |
| T-971A | 跨引擎运行适配与逐窗对照工具 | `cross_engine.py`（Java/Rust 独立进程与目录、端口变体 jar、task.json、record 既有目录）与 `compare_engines.py`（逐窗对照、序号对齐、引擎内相对 108、可比/不可比字段）；6 项测试通过。 |
| T-973C | GUI 实验配置、后台任务队列与结果打开 | 「实验任务」面板（配置/任务数预览/只读时序）、后台 sweep→analyze、状态机与日志、取消杀进程树、重试新 attempt、Done 需校验产物；实验面板 12 项测试通过（核心/测试/补充拆三提交）。 |
| T-973D | 结果快照过期、导出时刻守卫与单位提示 | 快照/当前时刻与过期标注、暂停自动刷新、CSV 导出 epoch/seq 守卫（不匹配拒绝且不写文件）、过期禁用导出、m/s↔km/h 换算；GUI 265 项测试通过（debug+release）。 |
| T-973 | GUI 实验配置与任务队列、快照时间和单位提示 | **父票关闭**：T-973A/B/C/D 全部交付（ADR-22、sweep/analyze 子集与部分矩阵、GUI 实验面板、快照与单位守卫）。 |
| T-971B | 三档真回合矩阵、VSL 覆盖探针与报告 | Java 60/90/108 ×3 独立重复 + Rust 9 任务 + 1,026 配对窗口全部校验；108→60→108 四层覆盖探针（Java/Rust）；报告 `benchmarks/vsl/CROSS_ENGINE_REPORT.md`；Java 90 与 108 差在重复波动内，不能宣称排序跨引擎一致。 |
| T-971 | 跨引擎策略排序与 VSL 覆盖核验 | **父票关闭**：T-971A/B 全部交付；结论与边界见 `benchmarks/vsl/CROSS_ENGINE_REPORT.md`。 |
| T-971C | Java 90/108 追加独立重复与排序波动判定 | Java 90/108 各追加 6 次独立重复（n=3→9，共 12 新任务 all done）；`repeat_stats.py`（Welch 95% + 20000 次固定种子置换）；n=9 时 90−108 差 −37.78、95% 区间 [−94.53, +18.98]、p=0.156 ⇒ 首轮 +23.67 反转被证伪为波动，90/108 仍无法判别，点估计回到 108>90>60（与 Rust 方向一致）；6 项测试。 |

### 批次 208（2026-12-24）——实验适用性验证与实验平台建设

| 编号 | 标题 | 结果 |
|---|---|---|
| T-969 | highM 固定限速批量执行器 | 预案、54 组执行矩阵与结果校验；真实 100% 默认 108 与历史奖励对齐，程序测试 4 项通过。 |
| T-970 | 六档响应与独立重放 | 54/54 完成，6156 窗核对，18 组汇总与离线交互图。报告在 benchmarks/vsl/REPORT.md |

### 批次 207（2026-12-24）——文档治理

| 编号 | 标题 | 结果 |
|---|---|---|
| T-966 | TD-265 工具登记扩至 §7 分册并搬移说明 | 工具登记 59/59，说明逐字搬至 wiki/tools.md，主文档保留计数。 |
| T-967 | TD-266 按源文件压缩测试清单 | 1000 条函数与位置逐项保持，清单从 84141 B 降至 60330 B。 |
| T-968 | TD-267 三类副本一致性自检随门禁执行 | 临时仓库正例与 16 组反例；逐段关闭检查均被拦截，干净副本验证通过。 |

### 批次 206（2026-12-24）——逐字段平价进入门禁

| 编号 | 标题 | 结果 |
|---|---|---|
| T-965 | 三脚本去留与平价门禁 | 保留现场健康检查，修正多车冻结测量，M1/M3 进入本地与 CI 共用清单。全门 13/13，证据见 `.scratch/b206/` |

### 批次 205（2026-12-24）——TD-264 立项消费（T-964）

| 编号 | 标题 | 结果 |
|---|---|---|
| T-964 | 测试地板叙述加机械守卫（TD-264）：现状文档里的地板数值必须等于 `tools/gate.py` 常量 | `e617785`（+100/−5）：`scripts/doc_sync.py` 新增「测试地板副本一致性」段（具名陈述须等于常量、三个名字各至少一次、记历史的文档豁免）；「两套口径」段的不具名当前值改为具名写法；文档规范总表与 `CODE_WIKI.md` 的检查面描述同步；变异 4 杀 |
| 说明 | 证据在 `.scratch/b205/`（本机，不入库） | `gate --full` 13/13 PASS；tests 1000（lib 992 / main 7）；G1 逐字节不变；无源码改动、无新 `LS_*`、无依赖 diff；候选区新增 TD-267 |

### 批次 204（2026-12-24）——TD-257 立项消费（T-963）

| 编号 | 标题 | 结果 |
|---|---|---|
| T-963 | 编辑器 RSU 读入判据向仿真对齐（TD-257）：半径为 `NaN` 的行编辑器不再显示 | `4718835`（+89/−57，机械 +54/−53，人写 +35/−4 = 39）：`rsu_eligible` 改为与 `Network::handle_rsu` 同一条件（半径 > 0 且名称非空）；新增两侧同口径测试（6 个半径取值 + 有效行在前、`NaN` 行在后）；变异 1 杀 |
| 说明 | 证据在 `.scratch/b204/`（本机，不入库） | `gate --full` 13/13 PASS；tests 1000（lib 992 / main 7）；G1 逐字节不变；无新 `LS_*`、无依赖 diff；仿真加载路径未动 |

### 批次 203（2026-12-24）——TD-263 文档更正 + CODE_WIKI 分卷（T-961 / T-962）

| 编号 | 标题 | 结果 |
|---|---|---|
| T-961 | `CODE_WIKI.md` 测试地板叙述更正（TD-263） | `64b4380`（+2/−2）：gate.py 行与「两套口径」段改为 797 / 7 / 804，写明以 `tools/gate.py` 常量为唯一权威处；核对脚本指向更正前的文档时 exit 1 |
| T-962 | `CODE_WIKI.md` 分卷：§1 文件树逐字搬到 `wiki/file-tree.md`，§1 与目录留指针 | `7b41b66`（+266/−248，搬移 +240/−240，人写 +26/−8）：`CODE_WIKI.md` 94,928 → 66,897 B；`doc_sync` 的 `DOCS` 45 → 46 并登记进文档规范总表；逐字校验通过、变异 2 杀；§7 工具全表按 `DOCUMENTATION_STANDARDS.md` §2.3 不外移 |
| 说明 | 证据在 `.scratch/b203/`（本机，不入库） | `gate --full` 13/13 PASS；四核心 SHA256 未变、G1 逐字节不变、无新 `LS_*`、无依赖 diff；候选区新增 TD-264 / TD-265 / TD-266 |

### 批次 202（2026-12-24）——TD-262 立项消费（T-960）

| 编号 | 标题 | 结果 |
|---|---|---|
| T-960 | gate `tests` 段非 PASS 时落盘原始 `cargo test` 输出并点名失败用例（TD-262） | `01a4a87`；`tools/gate.py` 新增 `failed_test_names`（`test … FAILED` 行 + 结尾 `failures:` 名单，先剥 ANSI），`judge_tests` 在 `failed > 0` 时 `detail` 点名失败用例与 `panicked at` 位置；`tests` 段非 PASS 时把原始输出写到 `.scratch/gate/cargo_test.log`（`--log-dir` 可改，PASS 不写、目录不可写只提示不改判据）；`--self-test` 新增样本；变异全杀；gate 13/13。 |
| 说明 | 证据在 `.scratch/b202/`（本机，不入库）；规格 `spec.md` / 共识 = §2 设计共识 | TD-257 保持候选区（需产品裁决）；四核心 SHA256 未变、G1 逐字节不变、无新 `LS_*` / 无依赖 diff。 |

### 批次 201（2026-12-24）——批次 200 已知残留 ①②③ 立项消费（TD-259 / TD-260 / TD-261）

| 编号 | 标题 | 结果 |
|---|---|---|
| T-957 | `network_doc` 写盘守卫拒绝同元素重复属性名（TD-259） | `ea94fe8`（+50/−0）；`illegal_xml_structure_location` 用 `HashSet` 查重复属性名（不相邻也抓），`save_to` 临时文件创建前拒绝并点名；读侧 quick-xml 已先拒，加口径 pin；+2 测试；3 变异全杀；gate 13/13。 |
| T-958 | `wiki/modules.md` 补 `network_doc` / `connector_geom` 模块行（TD-260） | `8ca578d`（+6/−2）；两行模块职责；更正 `connector_geom`「不进仿真路径」的过期表述（`nmv_path.rs` 自 TD-232 起复用）；gate 13/13。 |
| T-959 | 编辑器「压撤销 + 标待写」收成一个调用点，去掉 2 处重复标记（TD-261） | `ef20f73`（+57/−24）；私有 `push_undo_mark_pending`，6 处成对手写改调它；`mark_persist_pending` 直接调用点 16 → 8；+1 测试并补 `transact` 成功/失败断言；4 变异全杀；GUI 251；gate 13/13。 |
| 说明 | 证据在 `.scratch/b201/`（本机，不入库）；规格 `spec.md` / 共识 = §2 处置清单 | TD-257 保持候选区（需产品裁决）；新增候选 TD-262（gate `tests` 段不落盘原始输出）；四核心 SHA256 未变、G1 逐字节不变、无新 `LS_*` / 无依赖 diff。 |

### 批次 200（2026-12-23）——技术债候选区消费 5 条 + 批次 198 遗留 Q1 变异补漏

| 编号 | 标题 | 结果 |
|---|---|---|
| T-951 | pre-commit 挂载检查只认实际调用 token（TD-258） | `7d71632`（+104/−14，人写 118）；`_hook_invocations` 用 `shlex.split` 只认解释器+脚本名/行首可执行/分隔符后三种实际调用形态；`--self-test` 增钩子自检（6 组 token 判据 + 3 组端到端，含删调用只留 echo 反例）；探针修前 FALSE-GREEN / 修后 RED；3 变异全杀；gate 13/13。 |
| T-952 | `wiki/modules.md` 补 `network_edit` 模块行与依赖线（TD-253） | `dfe4a33`（+3/0）；补 `network_edit.rs`（含私有 `table_family`）行 + 依赖线 3 行；明细只留指针 `CODE_WIKI.md` §1；gate 13/13。 |
| T-953 | `network_doc` 写盘守卫补 XML 结构面（TD-254） | `ff3c02a`（人写 +158/0，机械 +18/−16）；`is_legal_xml_name` + `illegal_xml_structure_location`（元素/属性名、注释 `--`/尾 `-`、CDATA `]]>`）；`save_to` 临时文件创建前拒绝并点名；+2 测试；5 变异全杀；gate 13/13。 |
| T-954 | 非负校验统一拒绝 `-0.0`（TD-251） | `a5de55e`（人写 +143/−16 = 159，机械 +96/−95）；`is_finite_non_negative`（`is_finite() && !is_sign_negative()`）；`update_lane` 1 处 + `table_family` 10 处 + `validate_car_input.end_time` 共 12 判据点；+1 测试覆盖 12 判据点；5 变异全杀；gate 13/13。 |
| T-955 | 待写状态改由编辑代号差派生（TD-243） | `c1204d7`（+56/−15 = 71）；删 `persist_pending: bool`，改 `edit_revision`/`persisted_revision` 两计数器，`persist_pending()` 派生 `!=`；`reference/adr.md` ADR-19 同步；+1 测试；3 变异全杀；GUI 249；gate 13/13。 |
| T-956 | 生成 `TABLE_UI_FIELD_SPECS` 并 pin 12 族 86 字段（批次 198 Q1 变异补漏） | `9b1af5a`（+50/0）；`snapshot_families!` 生成 `#[cfg(test)] const TABLE_UI_FIELD_SPECS`；pin 测试 12 族 86 字段（名/宽/序）；删 nmv `volume`（M-Q2a）等 3 变异全杀；GUI 250；gate 13/13。 |
| 说明 | 证据在 `.scratch/b200/`（本机，不入库）；规格 `spec.md` / 共识 = §2 处置清单 | TD-257 保持候选区（需产品裁决）；四核心 SHA256 未变、G1 逐字节不变、无新 `LS_*` / 无依赖 diff。 |

> **当前实况（2026-12-24 体量整理）**：完整节 = 批次 **218–200（19 节）**（实测 `grep '^### 批次'` 逐节计数）；
> 批次 **199–167** 已折成「已完成归档」末尾的折叠索引（完整节原文整段搬移到 `devlog/2026-12-tickets-batches199-167.md`，
> 2026-12-24 分卷——本文件当时 91,471 B 超 80 KB 提示阈值，按 `DOCUMENTATION_STANDARDS.md` §2.1 分卷，分卷后 42,113 B / 311 行）；
> 批次 **166–144** 已折成「已完成归档」末尾的折叠索引（完整节原文整段搬移到 `devlog/2026-12-tickets-batches166-144.md`，
> 2026-12-22 批次 184 收尾分卷——本文件当时 104,254 B 超 100 KB 硬顶，按 `DOCUMENTATION_STANDARDS.md` §2.1 分卷，
> 分卷后 54,526 B / 310 行）；
> 批次 **143** 已折成下方单行索引（完整节原文整段搬移到 `devlog/2026-12-tickets-batch143.md`）；
> 批次 **142、141** 已折成下方单行索引（完整节原文整段搬移到 `devlog/2026-12-tickets-batch142.md`、`devlog/2026-12-tickets-batch141.md`）；
> 批次 **140–111** 已折成下方单行索引（完整节原文整段搬移到 `devlog/2026-12-tickets-batches140-111.md`）；
> 索引保持 **60** 行上限，2026-12-20 批次 149 收口时把最旧 3 行（批次 **80、79、78**）搬移到
> `devlog/2026-12-tickets-index-batches80-78.md`。
>
> 索引行超 60 时最旧行**搬移**（本仓不入 git，不删）；索引表按**批次号降序**。

## 来源：DEV_LOG.md（批次 231 与其预检召回，2026-12-25 批次 232 收尾滚动归档）

> **2026-12-25 批次 231 预检召回**：`persona.md` 已读；经验「技术债条目的前提本身会过期」「开关接线测试必须断言行为而非字段值」「测试直调内部函数替代被测路径等于没测」「变异实验的还原必须由机械判据确认」「共用RNG的AB先隔离随机流协变量」「清出台账候选行前先搬走只属于它的知识」已精读；守卫反查无缺 summary。预检：baseline `8d2b8d7`、`src/sim.rs` `8C045F6662D79808234515C235BEBF7882B35256C38C2ACE507382060E901013`/72,615 B、Rust 1090 passed（lib 1082 + main 7 + traj 1）、pytest 121 passed/118 subtests、GUI 284 passed、doc 三门禁绿、worktree 可用、pre-commit + 远端 CI 双门禁；Python 无 requirements lock 记可选降级项；Java 反编译源 `MacLayer.java`/`NetworkLayer.java`/`ShadowingModel.java` 本机可读。

## 批次 231（2026-12-25）——技术债全量折回消费 T-1020–T-1027（TD-289–292、TD-299–301；TD-293/TD-289b 不立项）

基线 `8d2b8d7`（`src/sim.rs` `8C045F66…` / 72,615 B）；逐票 commit：T-1020 `08cd178`、T-1021 `e9b13a7`、T-1022 `0e2e999`、T-1023 `6052f06`、T-1024 `e1b38ad`、T-1025 `fee8792`、T-1026 `e85e91a`、T-1027 `9131c71`（收尾文档 commit 见 HEAD）。范围 = `TECH_DEBT.md` 候选区全部 8 条候选；逐条前提核实后 6 条修复（拆 8 票）、2 条复核关闭。

**动机与改动**
- T-1020（TD-289a）：删除 `AppRequest`/`MacNode.app_requests`（生产只 push 无消费者、每拍无界增长）与两处 push；定时观测保留 `TimerRecord`（`bsm_requests`/`vsl_ticks`）；新增源级守卫扫描 `wireless_mac.rs`/`mac.rs`/`app.rs` 防回潮。TD-289b `shadow_cache` prune 复核关闭（`ShadowingModel.clearCache()` 调用点 0；prune 会改变同 id 重注册阴影复用与 RNG 消费；M3 无长跑内存压力实测）。
- T-1021（TD-290）：`channel.rs::update_node_state` 对坏 `phy_rate_bps`（非有限/非正）按 `from_attrs` 口径回落 `RadioConfig::default().phy_rate_bps`（6e6）；0/NaN/负/inf 构造测试断言入队/真实发送/BSM 交付且不卡 `Transmitting`，合法 5e6 保留。
- T-1022（TD-291）：新增 `data_retry_after_lost_ack_succeeds`、`rts_retry_after_lost_cts_succeeds`（事件时钟步进到首次超时重试等待态 → 恢复接收 → 完成；变异删 retry `schedule_backoff` 双红）；两条种子隔离测试显式断言 `!vsl.has_zone() && rsu_speed_limit_kmh.is_none()`。
- T-1023（TD-292a-c）：`EventTime` 手写 `PartialEq` 与 `Ord` 同用 `total_cmp`（NaN 自等、±0 区分）；`EventKind`+`EventPayload` 合并为单一 `Event`（载荷内联，`advance_to` 穷尽匹配、无静默 no-op；测试 `EventKind` 仅 `#[cfg(test)]` 标签）；`BsmSnapshot` 删 `x/y/vx/vy`（读 `MacNode.state`），补速度/航向一致性断言。
- T-1024（TD-292d）：纯搬移拆 `wireless_mac.rs`（655 行核心）→ `wireless_mac/{mac.rs 442, app.rs 245, tests.rs 536, mac_tests.rs 415, app_tests.rs 293}`；跨模块方法可见性 `pub(super)`/`pub(in crate::sim)` 适配；`gate --only churn` moved +1877/−1877、人写 +61/−37=98；`wiki/modules.md`/`wiki/file-tree.md` 同步新结构。
- T-1025（TD-299）：删除 `run_contract.running_server` 重复包装，四 runner 统一 `with rc.start_server(...)`；`vsl_coverage._server_start` 改 `@contextmanager`（内部 with `start_server`），`run_probe` 删 `try/finally: stop()`；新增 `ServerProcess.__exit__` 异常优先/stop 失败传播/源级无 `running_server` 守卫与 `_server_start` 上下文异常测试。
- T-1026（TD-300）：`ShadowingCache` 键类型化 `ShadowKey::{Single, Pair}`；`single_key`/`pair_key` 返回类型化键；新增单键/对键同文本不共享条目测试；变异单键走 `pair_key` 被杀死；RNG/命中结果不变。
- T-1027（TD-301）：GUI `PlanDefaults` 类型化（`IntBound`/`TimingDefaults`）+ 一次解析校验（13 个非法输入断言）+ `OnceLock` 缓存；`window_ui` 用静态切片不重建 Vec、`validate` 走已解析 bounds；`plan_json` 形状不变；删 6 个逐次解析 `expect` 函数。
- TD-293 ❌ 复核关闭（不立项）：Java `MacLayer.onReceive` `case CTS` fallthrough → `handleBeaconFrame` → `NetworkLayer.onReceiveFromNeighbor` 仅当 `routingProtocol instanceof OLSRRoutingProtocol` 执行；M3 无路由协议/邻居表 ⇒ 零可观测影响；M4 接 OLSR 时重评（`git grep -n 'onReceiveFromNeighbor'` 仅网络层定义 + MacLayer 调用）。

**实测证据**

| 检查 | 命令/口径 | 结果 |
|---|---|---|
| Rust 全测 | `cargo test --release --locked` | **1097 passed**（lib 1089 + main 7 + traj 1）；0 failed；build warning 0 |
| 全门禁 | `python tools/gate.py --full` | **14/14 PASS**（build/warnings/tests 1097/doc_sync/python/g1/proto_smoke 211/211/corpora 7/7/bands/self_test/switches 42/deps 空/api_surface 0/churn 文档收尾） |
| G1 | `gate --full --only g1` | `447232A8E869E9EF03A76674C119223303E93D9254E70B9DE29FD424AB920EAB` / 89,437,420 B **逐字节不变** |
| Python 回归 | `python -m pytest -q tests` | **125 passed / 118 subtests** |
| GUI 回归 | `cargo test --manifest-path gui/Cargo.toml [--release] --locked` | debug/release 各 **286 passed** |
| 运行态冒烟 | `LS_WIRELESS_MODE=phy_mac target/release/examples/wireless_probe.exe runs/highM_decoded.xml 30` | exit 0；`# stats enqueued=2336 dropped_retry_exhausted=0 tx_started=2336 rx_busy=3165 rx_below_sensitivity=6609 rx_sir_fail=11807 rx_delivered_rsu_bsm=302 rx_delivered_obu_vsl=0 nav_updates=16903 defer_nav=78108 defer_busy=1996`（与批次 229/230 基线逐项一致） |
| 变更量 | `git show --numstat` 逐票 | 各票 ≤1000；T-1024 纯搬移 churn 98；T-1027 401（超预估提示，不阻断）；明细见 `.scratch/techdebt-consume-20261225/orchestration.md` |

**否证清单 / 边界**
- 候选前提核实：TD-293 的 CTS fallthrough 在 M3 无可观测面（`NetworkLayer.onReceiveFromNeighbor` 仅 OLSR 分支）；TD-289b 的 `shadow_cache` prune 与源码忠实冲突（Java `clearCache()` 0 调用点），按规则关闭而非硬修；`app_requests` 移除后定时语义由 `TimerRecord` 承接（既有断言改后全绿）。
- 所有修复均不进默认 Ideal 路径（G1 逐字节）；无新依赖/新 `LS_*` 开关（42 不变）/无 `Cargo.*` diff；`PhyMacStats` 字段面未变。
- T-1024 纯搬移由 `--color-moved` 计数证明（moved 1877/1877）；只改 import/可见性/文档；测试总数保持不变。
- T-1027 `PlanDefaults::parse` 在解析期排序 `speeds`（与旧 `default_speeds` 行为一致）；`plan_json` 用 `TimingDefaults::to_json()` 恢复同形对象；非法内嵌默认值在首次 `plan_defaults()` 以带字段路径的 panic fail loud。
- 超预估提示：T-1027 实测 +320/−85（=405 行）vs 预估 +200/−120（1.5× 阈值 300，提示不阻断），原因 = 手工类型化解析器 + 13 条非法输入断言。
- 收尾文档：`DEV_LOG.md` 滚动（批次 230–229 与 CI 修复移入 `devlog/2026-12-batches230-229.md`）；`TECH_DEBT.md` 候选区清空（8 条全处置；关闭 2 条入复核关闭表，最旧 2 行滚动移除）；`TO-TICKETS.md` 批次 231 归档。
- 独立评审 review-231（四轴，范围 `8d2b8d7..9131c71`）：**通过（无需继续修改），0 阻断**；Falsify 实跑变异 8 组 7 杀 1 存活（存活 = GUI `plan_json.timing` 断言自比，已修）。4 条应修/建议全部在 `b2d0f72` 修正：`benchmarks/vsl/README.md` 去除已删 `running_server`；`ServerProcess.__exit__` body 异常 + stop 失败补 `logger.warning`（`assertLogs` 锁定，旧 `running_server` 诊断不丢）；GUI `plan_json.timing` 测试改为对照 `PLAN_DEFAULTS_JSON` 原始对象（变异删 `preheat` → 红）；移除未被读取的 `PlanDefaults.engines` 字段；`Event::ObuBsm` 注释修正；源级守卫纳入 `channel.rs`；补 `_server_start` 的 `log_path`/`cwd` 断言。复审后 Rust 1089 lib、GUI 286、pytest 125、warnings 0 仍全绿。
