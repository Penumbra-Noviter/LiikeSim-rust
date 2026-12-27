# TECH_DEBT 归档 —— 技术债处置记录（2026-12-27 批次 279 T-1131 迁入）

> 自 `TECH_DEBT.md`〈技术债处置记录〉迁出；原节逐字搬移、编号不变；索引见 `devlog/INDEX.md`。

## 技术债处置记录

### 2026-12-27 批次 278（TD-336）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-336 | 立项 T-1129 | `parse_diag` / `sim_diag` 共用的 CLI 解析、退出码 0/1/2 分派、用法打印与路网加载/空路网拒绝收进 `src/bin/common/mod.rs` 单份实现；两二进制只留各自 `USAGE`、业务输出与专属测试，9 个同名共享测试合并为单份；`tools/test_name_baseline.json` 显式重锚，`wiki/test-list.md` / `CODE_WIKI.md` 机械标记重算；提交 `ce64b8b` |

### 2026-12-27 批次 272

TD-335 转 T-1113。T-1106 原版探针证实越界游标响应带中文前缀，其他错误分支未据此推断。

> 既有节（2026-12-25 批次 231、230）已逐字迁入 `devlog/2026-12-private-history-2.md`；批次 233（随 262 滚动）、236（随 263 滚动）、262（随 264 滚动）、263（随 265 滚动）、264（随 266 滚动）、265（随 267 滚动）、266（随 268 滚动）、267（随 270 滚动）、268（随 270 第一批滚动）也迁入同卷（原文未改、编号不变）；保留节标题以维持 `scripts/pool_cleanup_check.py` 的 legacy 模式判定（删掉本节会切到 simplified 模式），后续处置按 `DOCUMENTATION_STANDARDS.md` 的记录约定写入并按滚动规则归档。

### 2026-12-26 批次 270（0.3.1 评审消费）

| 编号 | 处置 | 结果（可由源码/文档事实复核） |
|---|---|---|
| TD-320 | 立项 T-1086 | `r5_accept::verdict` 拒绝 NaN/±inf/缺值；`band_selfcheck` 缺值行 `[FAIL]` 并纳入退出码 1，正常原版仍通过；新增 `tests/test_acceptance_metrics.py` 3 条；提交 `a183ff9` |
| TD-321 | 立项 T-1087 | `ExperimentConfig::net_path_in`/`validate_in`/`plan_json_in` 按 GUI cwd 输出绝对 `net_path`；节点计划与 `sweep.py` 读取同一字节；GUI 390→391、Python +1；提交 `4693887` |
| TD-322 | 立项 T-1088 | `StaticTables` 增信号构型指纹，运行期改时长/灯色后重建；历史分桶规则=按最新周期重算整个 `[0,time)` 且原始样本不改写；未变路口保持原值；主库 1121→1123；提交 `dfee9f3` |
| TD-323 | 立项 T-1089 | 删除 2000 条 BSM 响应截断；单次返回全部可用未读且游标到最新，覆盖 1999/2000/2001 与缓存淘汰；主库 1123→1124；提交 `9af45ee` |
| TD-324 | 立项 T-1090 | BSM `attributes` 缺键/null/空列表返回全字段，显式列表投影，非字符串与未知属性按原版报错；主库 1124→1125；提交 `4bd73dc` |
| TD-325 | 立项 T-1091 | `r5_accept::metrics` 不再先舍入 `inject_edge1`，`verdict` 用原始值；`format_value` 仅展示舍入三位，`band_selfcheck` 改用；新增 2042/2043 辆测试（4 条）；提交 `8f7375f` |
| TD-326 | 立项 T-1092 | 导出回执改为 `result_api::ExportReceipt`，GUI 只列本次写成文件并展示失败原因，删除目录差集；socket R1 不变；主库 +2、GUI 391→393；提交 `b21f876` |
| TD-327 | 立项 T-1093 | `afterSequence` 负值/负小数/超末序号回原版游标错误；0、末序号与已淘汰区间按契约处理；新增覆盖测试；主库 1127→1128；提交 `6809f2c` |
| TD-328 | 立项 T-1094 | `phy_mac`/`phy` 通信事件时钟独立于交通时钟并随重启清零，`lastEventTimeSeconds` 取它；双时钟样本覆盖无事件/已有事件/重启；主库 1128→1129；提交 `13b2fa9` |
| TD-329 | 立项 T-1095 | `Vehicle` 实例代号 + M2 `PendingVsl` 接收者实例比对，退出后重用 id 的新车不受旧 VSL 指令影响，存活车仍接收；dt=0.0001 s 测试；主库 1129→1130；提交 `875a2d6` |
| TD-330 | 立项 T-1096 | `diff_lines` 补齐路段类型/上下游节点/车道方向/`laFunction`，逐字段测试覆盖预览=写回、取消不改盘、无改动无虚假差异；GUI 393→394；提交 `0ae209e` |
| TD-331 | 立项 T-1097 | `resolve_close(Discard)` 的 `HidePanel` 重载失败返回 `None`、显式错误并保留可恢复草稿与旧快照；正常放弃清旧快照、重开无旧草稿；GUI 394→395；提交 `a77b9bd` |
| TD-332 | 立项 T-1098 | `RunnerHandle::spawn` 返回 `Result`，启动失败落 `Failed` 并保留诊断可重试；`poll` 检测终态前通道断连；正常完成/取消保持；GUI 395→397；提交 `2571101` |
| TD-333 | 立项 T-1099 | 场景模式不校验/不输出表单交互种子，清空后仍可启动；需求模式仍拒绝空种子；GUI 397→398；提交 `93cabc5` |
| TD-317 | 立项 T-1083 | `EditorSession` 记录打开/保存/恢复时指纹 `source_hash`（`persist_to` 写已记录值、不再重读磁盘）；`ensure_source_unchanged` 在 `save` 前拒绝覆盖外部新版并保留草稿可另存；恢复侧快照前/后修改均拒绝；新增 GUI 2 测试（388→390），修前 2 条红；ADR-19 修订；提交 `ebea3e6` |
| TD-318 | 立项 T-1084 | `network_doc::create_temp_sibling`（`create_new` 独占名 `<name>.<tag>.<pid>.<seq>.tmp`）+ `save_temp_for_validation`；`save_to`/`save_and_validate` 用隔离提示文件并清理本轮临时文件，预置 `a.xml.tmp`/`a.xml.validate.tmp` 哨兵在成功与失败路径均保原字节；新增主库测试（1119→1120），修前成功路径消耗哨兵红；提交 `b405104` |
| TD-319 | 立项 T-1085 | 结果文件改用 `create_fresh_result_file` 以 `create_new` 原子占位逐号让位，删除 1000 上限与固定回落名；占满 t..t+1000 旧字节不变、新产物落 t+1001、8 并发写者各自独立；R1 保持；新增主库 3 测试（1120→1121），修前占满窗口截断旧文件与并发内容互串均红；提交 `eb96226` |

早期立项表已[原样归档](devlog/2026-12-private-history-2.md)。
