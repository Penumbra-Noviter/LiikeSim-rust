# DEV_LOG —— liikesim-rs 开发记录

## 批次 277（2026-12-27）—— S4/S5 门禁减负

基线 `4506f84`（工作树干净），全自动档，源码 + 文档，不打包/不发布；四个受保护仿真源码文件哈希全程不变（`src/sim.rs` `3893B217…75BCD9`、`src/sim/demand.rs` `E2838057…1C7BAC`、`src/sim/vsl.rs` `7C90F47B…589712`、`src/halt.rs` `8449F717…3A5FCC78`）。预检：persona 与 3 条相关经验（防漏项假绿 / `部分` 折 0 / 变异还原机械判据）已读；活跃表仅两张暂停票（T-1064/T-1058 未动），`TECH_DEBT` 候选 TD-336/337 不动；本地 pre-commit 与 CI 均在位；Python 无统一锁（既有降级项）；开源预检无可吸收轮子。

**执行**　T-1125（`8274fb7`）退役 `TEST_MIN_*` 测试数地板与 `doc_sync::check_test_floor_consistency` 副本校验（同时删其自检样本），`judge_tests` 只判 `exit 0` / `failed 0` / 至少一行 `test result:`（无汇总行仍无法判定）；`test_names` 段移入 `--fast`（CI 只跑 `--fast`，测试删改守卫由此生效），保留 `tools/test_name_diff.py` 与 `wiki/test-list.md` 两处既有清单；同步 AGENTS / DOCUMENTATION_STANDARDS / CODE_WIKI / wiki/tools / CI 注释与 `tools/test_name_diff.py` 文档。T-1126（`3751cd0`）`WARNING_MAX` 18→0；自检样本同步，3 个 Rust 注释里的 `^warning: ≤ 18` 同步为 0。T-1127（`523c25f`）`churn` 段删除 `--estimate-added/--estimate-deleted`、`ESTIMATE_RATIO`、1.5× 提示、ANSI `--color-moved` 解析与搬移行扣除；只保留 `git show -w --numstat` + 机械行（`tools/golden/`、`wiki/test-list.md`、`CODE_WIKI.md` 标记块）扣除后判人写 ≤1000，搬移例外由人贴 `git diff --color-moved=blocks <基线>` 证据；同步 AGENTS §4 第 8 条、DOCUMENTATION_STANDARDS、wiki/tools 与 `src/sim/tests.rs` / `src/sim/view/tests.rs` 注释。

**Falsify**　T-1125：`judge_tests` 去掉 failed 判据 ⇒ `--self-test` exit 1（1 项 tests 样本红）；`SEGMENTS_FAST` 移出 `test_names` ⇒ exit 1（`[BROKEN]` 段清单）；均恢复并 `git diff --exit-code -- tools/gate.py` 空。T-1126：`judge_warnings` 恒 PASS ⇒ exit 1（2 项红）。T-1127：`human > HUMAN_LINE_MAX` 改恒假 ⇒ exit 1（churn 1001 红）；`--estimate-added` 现为 argparse 未知参数 exit 2。原始日志在 `.scratch/batch277/evidence/`。

**验证**　`python tools/gate.py --full` 在代码 HEAD `523c25f` **15/15 PASS**：build / warnings 0 / tests 1163 / test_names / doc_sync / python / g1 `447232A8…AB920EAB` 89,437,420 B / proto_smoke 211/211 / corpora 7/7 / bands 7 项+指纹 / self_test / switches 42 / deps 空 / churn 人写 `+68/−228 = 296` / api_surface 0；日志 `.scratch/batch277/gate_full_code.log`。三道文档门禁 exit 0（`reference/adr.md` 体量提示不阻断）；本批未触及 GUI，沿用批次 276 GUI release/debug 各 407。预测偏差：T-1125 `+84/−338` vs 预估 `+180/−120`（删除远大于预估：退役地板校验与其样本）；T-1126 `+17/−23` vs `+15/−15`；T-1127 `+69/−229` vs `+80/−110`（删除侧超 1.5×）。未改仿真机理、验收带、开关默认值或依赖。

**独立审核与修复**　期末四轴独立审核结论：**通过**（0 Critical / 0 阻断；1 Recommended + 若干 NIT）。Recommended：删 passed 地板后，`#[ignore]` 或整体 `#[cfg(any())]` 关掉测试可使 `tests` 与 `test_names` 同时判绿 ⇒ 已修：`judge_tests` 增 `passed > 0` 判据（`_TEST_RESULT` 解析 ignored 仅作展示；全 ignore/cfg 掉 ⇒ passed==0 红；现存 1 条 doc-test ignored 保持通过）并补两条自检样本；NIT 同步：gate 并发段清单与 `assumes` 示例、`TO-TICKETS` 两条历史回访注记、`wiki/test-list.md` 删改守卫指针、spec 文件范围措辞。审核未发现越界或残留死机制（`tools/verify_move.py` 等历史工具未动）；证据 `.scratch/batch277/evidence/`。

## 归档与历史指针

> 2026-12-21 至 2026-12-25 批次 229 的预检召回记要、旧 `## 索引` 表与历史滚动横幅、`## 维护` 各节（2026-12-24 架构审查 / 文档体量整理 / 2026-12-22 期末架构审查 / 2026-12-21 CI 逻辑修复与复核 / 全库检查与大清扫 / 2026-12-19 取消不做 GUI 定位）、以及〈附录：`LS_*` 开关登记历史〉已**逐字迁入** `devlog/2026-12-private-history.md`（原节逐字搬移、编号不变）；批次 231 与其预检召回于批次 232 收尾逐字滚动追加至同卷。
> 2026-12-26 批次 266 收尾滚动：批次 265–232 逐字迁入 `devlog/2026-12-batches265-232.md`（原节逐字搬移、编号不变）。
> 2026-12-27 批次 277 收尾滚动：批次 276–266 逐字迁入 `devlog/2026-12-batches277-266.md`（原节逐字搬移、编号不变）。
> 现行区只保留文件头、最新批 277 与其指针节；历史检索入口 = `devlog/INDEX.md` 与归档卷。
