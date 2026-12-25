# TO-TICKETS 归档：批次 141 完整节（2026-12-19）

> 2026-12-20 批次 147 收尾分卷：完整节按「≤6 批次」自限折成索引行，原文整段搬移至此（本仓 `TO-TICKETS.md` 与 `devlog/` 不被 git 跟踪，搬移而非删除）。

### 批次 141（2026-12-19）——架构审查 C2 消费：`Family::ALL` 注册缺口的编译器收口（2 票，来源 = 架构审查报告 `D:\tmp\architecture-review-20261219-1415.html`）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-141A | `Family::ALL` 改为穷尽 match 派生 + 注册表唯一性测试 | 715c838 | `ALL` 由写死的 `[Family; 10]` 改为 `match Family::Vehicle { 10 个 or-pattern 臂 => [...] }`（禁 `_` 臂）⇒ 新增族时编译失败点落在 `ALL` 定义处；新增 `family_all_lists_every_variant_exactly_once`（BTreeSet 去重 + 长度 10）；`dispatch`/`claims`/`entry`/`command_names`/`prefix_table` 一字未改；2 条定向变异全杀（`Bogus` 报 E0004 三处含 `ALL`；`Legacy`→`Result` 红点名 `Result`）；tests 831→832；G1 逐字节 |
| T-141B | 四轴审查修复：`ALL` 机制自守卫（禁 `_ =>` / 禁退回数组）+ 删恒真断言 + 措辞订正 | bffd58a | 审查无 🔴；新增 `all_match_arm_lists_every_variant_not_wildcard`（`include_str!` 自扫：`ALL` 必须 `= match …` 且区间内无 `_ =>`；通配臂 / 退回数组两条变异实测红；修正 doc 注释含声明串的假绿）；删恒真 `seen.len()==ALL.len()`；订正 doc/SPEC 措辞；tests 832→833；G1 逐字节 |
