# TO-TICKETS 归档：批次 140–111（2026-12-16 / 2026-12-19）

> 自 `TO-TICKETS.md` 分卷而来（2026-12-20 批次 146 收尾滚动，原节逐字搬移、编号不变）。
> 现行区（活跃工单 + 最近 6 批完整节 + 历史归档索引）仍在 `TO-TICKETS.md`；
> 逐批单行索引见其〈历史归档索引〉表；文件末尾另附原 `TO-TICKETS.md` 尾部的「交付后复核」清单（M1–M4 / 批次 28）。

### 批次 140（2026-12-19）——架构审查 C1 消费：失败串契约的单一 owner（3 票，来源 = 架构审查报告 `D:\tmp\architecture-review-20261219-1415.html`）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-140A | `signal_api` 建 `mod prefix`（4 族前缀 + `PREFIXES` 表）+ 生产段结构守卫 | a0438da | 27 处失败串内联字面量改走 `fail_with`（带参正文 `format_args!`），前缀/正文分界逐字保留（含 `交叉口{id}` 无冒号 vs `交叉口:{id}` 有冒号的不对称）；新增逐字锁 + `include_str!` 生产段守卫（先跳注释再匹配、剔除 `mod prefix` 块并另断言该块含每条前缀、扫空守卫）；4 条定向变异全杀；tests 827→829；G1 逐字节 |
| T-140B | `road_api` / `legacy_api` 收口 + 6 族 `PREFIXES` + `protocol.rs` 中央契约清单 | 3313751 | 删 `road_api` 模块级 `const PREFIX_GET` 与 `legacy_api` 内联 `请求失败：车辆不存在`，两族各建 `mod prefix`；6 族补表（`nmv` 显式空表）；测试期 `Family::prefix_table`（`match self` 穷尽 10 变体，无 `_` 臂）+ `EXPECTED_PREFIXES`（30 条 = 29 族内 + 1 共享）+ 两条硬断言（并集↔清单双向相等、表↔同名常量逐项相等）；4 条定向变异全杀；tests 829→831；G1 逐字节 |
| T-140C | 四轴审查修复：统一生产段失败串字面量守卫 + `PREFIXES` 测试期化 + `protocol.rs` 3 处内联收敛 | e7ecfae | 审查 🔴 B1/C2（新前缀不登记完全不可见）→ `no_production_failure_literal_outside_prefix_declarations`（扫 9 族 + `protocol.rs` 生产段；行对切 `#[cfg(test)]`+`mod tests`；含「失败」字面量只许在 `mod prefix` 的 `pub const` 声明行且已登记；内层正文豁免 `is_prefix_shaped`；假设断言防 `r#"`/`'"'`）；9 族 `PREFIXES` 改 `#[cfg(test)]`；`protocol.rs` 3 处内联 `请求失败：` → `fail_with(REQUEST, format_args!(…))`；删 `signal_api` 旧守卫；6 条定向变异全杀；lib 831 不变；G1 逐字节 |

### 批次 139（2026-12-19）——view 只读投影模块（4 票，来源 = `research/view-snapshot-interface-2026-12.md`）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-139A | `view` 模块骨架 + `StaticView`（路网骨架 + 静态状态表）+ 几何 seam | c45b124 | 新建 `src/sim/view.rs`（`pub mod view`，后代模块直读私有字段，不扩 `Simulator` 可见性）；`geom` 增 `lane_vertex_frame`/`LaneSide`/`lane_centerline`/`lane_edge_polyline`/`connector_curve`，`connector_endpoint_len` 重构为委托（算术逐表达式不变）；`vsl_zone_edges` 抽为 `pub(crate)` 唯一判据；tests 798→808；G1 逐字节；churn 人写 964 |
| T-139B | `FrameView`（车辆 + 事件 + 全部动态段）+ `view_frame` 入口 | 612d658 | `Simulator::view_frame(&self, seq)`；车辆走 `vehicle_samples()` seam（不直读 `vehicles`）；事件读 `departed_tick`/`arrived_tick`；灯色/连接器类别用字符串；`LaneOverlay::iter`（保留 `None`）；tests 808→819；G1 逐字节；churn 人写 587 |
| T-139C | 只读等价性证明 + 序列化契约测试 | 1fbda85 | 同参数双 `Simulator` 100 步抓帧 vs 不抓帧逐字段全等（含反自欺守卫）；`reset()` 前后等价；逐帧 id 序列一致；JSON 往返、未知字段拒绝（顶层/嵌套，含阳性对照）、整数序列化、`deny_unknown_fields` 结构锁；tests 819→826；6 条定向变异全中；G1 逐字节；churn 人写 283 |
| T-139D | 文档收口 + 门禁 | 858b5a5 | `wiki/modules.md` + `CODE_WIKI.md` §1 模块树登记 `sim/view.rs`（15→16 生产子模块）；`DEV_LOG.md` 批次 139 节（实测表 + 否证清单 8 条）；`doc_sync --write` 重算标记；`gate.py --full` 13/13 PASS |
| T-139E | 四轴 code-review 收口：修复 9 条确认发现 + 1 条证伪 | 930790a | A1 对称断言补 `.abs()`；A2 3 车型去重夹具；A3 弯曲连接器夹具（`bent_connector_net`）+ 11 点 Bezier 测试；A4 扫描判据顺序；A5 `bounds_of` 纳入左右边界；B1 `cycle_time` 文档如实化；C1 两层 signals 语义文档；C2 `expect_view_schema_version` 反序列化校验；C3 贝塞尔公式单一实现；B2 证伪（`seg_normal` 已拦弦退化）；4 条定向变异实测全红；tests 826→827（lib 827 + main 7 + traj_diag 1 = 835）；G1 逐字节；`gate --full` 13/13 |

### 批次 134（2026-12-19）——技术债折回消费 TD-206/207/208/209/210（5 票）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-134A | `parse_seed` / `DEFAULT_SIM_SEED` 迁入 `sim/config.rs`（TD-210） | dd27672 | 定义只在 `config.rs`；`sim.rs` 经 `pub use` 重导出；tests 815 不变；G1 逐字节；gate 13/13 PASS；churn 人写 20 |
| T-134B | 实体类型迁入 `src/sim/vehicle.rs`（TD-207） | 146160b | 8 个实体类型 + `extrapolate_back`/`interpolate`；`sim.rs` `mod vehicle;` + `pub use` 重导出（路径零改名）；搬移 529/529、人写 47；G1 逐字节；gate 13/13 PASS |
| T-134C | `Intersection` 8 个 `pub` 字段私有 + 只读访问器（TD-209） | 7aed59a | 8 个访问器；`signal_api`/`sim/tests` 读点改形（断言逐字不变）；Falsify E0616；API-SURFACE 8 字段；G1 逐字节；gate 13/13 PASS |
| T-134D | `Simulator` 字段私有 + 访问器（编译期守内核读面，TD-208） | f351da2 | 25 字段全私有；6 公共访问器 + `protocol_roads()` + `#[cfg(test)]` 测试访问器；bin/`queue_stat`/测试改方法；Falsify E0616；API-SURFACE 19 字段；G1 逐字节；gate 13/13 PASS |
| T-134E | `sim/tests.rs` 剩余按 owner 归位（TD-206） | 622340b | 183→115 核心；68 条 → `sim/tests/{lane_change,vehicle,demand,config,routing,zipper,capture_points,halt_counter}.rs`；17 夹具 → `test_support` 的 `mod fixtures` + `fixtures.rs`；tests 815 不变；churn 人写 883；gate 13/13 PASS |

### 批次 133（2026-12-18）——架构审查 5 候选模块深化（属性投影 seam / stats / config / 测试面 locality 第一步）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-133A | 属性投影抽成 `vehicle_attrs` module（C4） | d66e642 | 新建 `src/vehicle_attrs.rs`：`VEHICLE_ATTRS`(22) / `AttrMode{Legacy,Strict}` / 私有 `Placement`·`placement`·`route_edge_id`·`next_edge_id`·`attr_value`·`num` / `pub fn vehicle_attrs`；`vehicle_api.rs` 经 `pub use` + `#[cfg(test)] pub(crate) use` 重导出（调用点零改名，`Placement`/`attr_value` 不再可见）；3 条直测 seam 单测；lib 800→803（总 808→811）；gate 13/13 PASS；churn 人写 +128/−6 = 134（搬移 +202/−202） |
| T-133B | `SimStats` 家族移出 `sim.rs` → `sim/stats.rs`（C2b） | a0c979b | 新建 `src/sim/stats.rs`：`sim_stats_fields!` 宏 + `SimStats` + `AddAssign<&SimStats>` + `SpawnStats` / `EdgeStat` / `VehStats` / `EdgeTimeStats`；`sim.rs` 留 `mod stats;` + `pub use` 重导出；4 条 seam 直测（重导出绝对路径 / Debug 首字段+前四相对序 / `EdgeStat` 两态均值 / AddAssign 四字段抽检）；lib 803→807（总 811→815）；gate 13/13 PASS；churn 人写 +96/−1 = 97（搬移 +263/−263） |
| T-133C | `SimConfig` + env/dt/port 解析 → `sim/config.rs`（C2a） | 688119d | 新建 `src/sim/config.rs`（三处非连续区段）：`SimConfig`（字段级 doc + `Default` + `from_env`/`from_lookup`）、`pub(crate) fn env_flag` / `env_flag_default_on`（TD-08 三态）、`validate_dt` / `parse_dt_arg` / `parse_port_arg`；`sim.rs` 留 `mod config;` + `pub use`（4 项）+ `#[cfg(test)] pub(crate) use`（`env_flag` 家族）；T-108B 结构锁 `from_lookup` 锚点改读 `sim/config.rs`；`MIN_MOVE_FOR_SAMPLE`/`WHOLE_SECOND_EPS`/`has_moved` 与 `parse_seed`/`DEFAULT_SIM_SEED` 留 `sim.rs`；gate 13/13 PASS；tests 815 不变；churn 人写 +40/−8 = 48（搬移 +583/−583） |
| T-133D | 测试面 locality 第一步：夹具模块 + chain/motion 直测归位（C1） | d0fe8bc | 新建 `src/sim/test_support.rs`（`straight_road_t102`/`straight_net`/`put_car`，无断言/无 `#[test]`）、`src/sim/tests/chain.rs`（4 条逐字节）、`src/sim/tests/motion.rs`（3 条逐字节）；`sim/chain.rs`/`sim/motion.rs` 加 `#[cfg(test)] mod tests { include!(...); }`；`sim.rs` `mod tests` 引 `use super::test_support::*;`；gate 13/13 PASS；tests 815 不变；churn 人写 +116/−74 = 190（搬移 +415/−416）；评审补搬 history 2 条入 `src/sim/tests/history.rs`（收尾 commit `14b697e`） |

**收尾验证**（收尾 commit `14b697e`）：主树 `gate.py --full` **13/13 PASS**（exit 0）；`cargo test --release` passed **815**（lib 807 + main 7 + traj_diag 1）、failed 0；`^warning:` **0**；G1 `447232A8E869E9EF03A76674C119223303E93D9254E70B9DE29FD424AB920EAB` / 89,437,420 B 逐字节不变；`proto_smoke` 211/211；5 语料 5/5；`LS_*` 39；Cargo 零 diff；`api_surface` PASS。期末四轴评审（Standards / Spec / Falsify / Architecture，4 并行子智能体）0 阻断；2 条收尾欠账（`CODE_WIKI.md` §1 文件树、`DEV_LOG`/`TO-TICKETS` 记录）与 🟡/💭 修补入收尾 commit；汇总 `.scratch/arch-deepen-133/review-final.md`（不入库）。`TECH_DEBT.md` 候选区 0→4（TD-206..209）+ 评审新候 **TD-210**（弱）：`parse_seed` / `DEFAULT_SIM_SEED` 仍留 `sim.rs`。`DEV_LOG.md` 批次 133 节。

### 批次 132（2026-12-18）——技术债折回消费 TD-204 + TD-205（字段守护括号 place / 原始标识符；测试地板抬到跨平台最小）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-132A | 字段守护补齐括号 place 与原始标识符（TD-204） | d7df43e | `is_parenthesized_deref`→`is_parenthesized_place`：括号内只有 `&`/`*`/`mut` 限定符即同一 place（`(sim)` / `(&sim)` / `(&mut sim)` / `(*sim)`），`foo(sim)` / `v[sim]` / `f::<X>(sim)` 与表达式关键字 `if`/`while`/`match`… 分治；`lex_code` 吞 `r#` 前缀（`sim.r#net` ≡ `sim.net`）；新增 13 条断言自检（7 正 6 反）+ 2 处变异红证；lib 799→800；G1 逐字节；gate 13/13 PASS；churn 人写 +65/−14 |
| T-132B | 测试地板抬到跨平台最小实测（TD-205） | 23e32d4 | `tools/gate.py`：`TEST_MIN_LIB` 757→**799**、`TEST_MIN_PASSED` 764→**806**（`src/result_api.rs` 1 条 `#[cfg(windows)]` 用例 ⇒ Windows 800 / Linux 799，取跨平台最小值；Windows 差值由 CI 双平台腿覆盖）；`_TESTS_FLOORS` + 6 条 `SELF_CASES` 样本字面量同批同步；Falsify：2 条 lib 测试临时 `#[ignore]` ⇒ lib 798，`--full --only tests` 判 FAIL；还原后 `--full` 13/13 PASS；churn 人写 +35/−23 |

**收尾验证**：主树 `gate.py --full` 两票均 **13/13 PASS**（exit 0）；`cargo test --release` passed **808**（lib 800 + main 7 + traj_diag 1）、failed 0；`^warning:` **0**；G1 `447232A8E869E9EF03A76674C119223303E93D9254E70B9DE29FD424AB920EAB` / 89,437,420 B 逐字节不变；`proto_smoke` 211/211；5 语料 5/5；`LS_*` 39；Cargo 零 diff；`api_surface` PASS。`TECH_DEBT.md` 候选区 1→**0**（TD-204/TD-205 入复核关闭表，滚动删最旧 TD-137/TD-138 保持 60 行）；`DEV_LOG.md` 批次 132 节。

### 批次 131（2026-12-18）——继续处理 TD-200/201/202/203（routing 跨边 seam / server 行帧 seam / java_float 统一 / 字段守护加固）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-131A | 跨边路径计划应用收回 `sim/routing.rs` seam（TD-200） | ccaf94c | 新增 `route_on_edge_entry`（裁队首/空 map 保 route_edge/命中/耗尽/plan_route 展开）；motion 跨节点支只调 seam、删 route_map clone；1 seam 测试 + 裁队首变异红证；tests 801；G1 逐字节；gate 13/13 PASS；churn 119 |
| T-131B | server 请求行帧抽 `read_request_line` 纯逻辑 seam（TD-201） | 1ff7bd4 | `LineOutcome` + `read_request_line(BufRead, 期限, 注入时钟/set_timeout)`；64 KiB 上限/空闲超时/行期限/早醒/半行 EOF/非法 UTF-8 收口；4 条 ScriptReader 测试无 socket/sleep；边界变异红证；tests 805；G1 逐字节；gate 13/13 PASS；churn 412 |
| T-131C | `geom::java_float` 统一到 `java_number::{round_float,float_text}`（TD-202） | 542a479 | 原版 `Utils.java:7-13` + JDK 21 oracle 实证旧实现负半值/1e9 差异；删除独立 f64 舍入副本，非有限值保留可读分支；oracle 字面量测试 + 舍入位数变异红证；tests 806；proto_smoke 211/211；G1 逐字节；gate 13/13 PASS；churn 77 |
| T-131D | 协议字段守护 token/注释感知加固（TD-203） | 2882a59 | `mask_non_code` 屏蔽注释/字符串 + token 级 `field_hits`（空白/跨行/括号解引用/简单别名/非 ASCII 边界）+ `production_part` 假标记防护；10 命令族守护全绿；非 ASCII 边界变异红证；tests 807；G1 逐字节；gate 13/13 PASS；churn 372；任意函数参数/闭包别名登记为文本级边界 |

**收尾验证**：主树 `gate.py --full` **13/13 PASS**（exit 0）；`cargo test --release` passed **807**（lib 799 + main 7 + traj_diag 1）、failed 0；`^warning:` **0**；G1 `447232A8E869E9EF03A76674C119223303E93D9254E70B9DE29FD424AB920EAB` / 89,437,420 B 逐字节不变；`proto_smoke` 211/211；5 语料 5/5；`LS_*` 39；Cargo 零 diff；`api_surface` PASS；churn 119/412/77/372。四票证据与 gate 日志在 `.scratch/td-consume-131/`。`TECH_DEBT.md` 候选区 4→**1**（TD-200/201/202/203 入复核关闭表保持 60 行；期末四轴 💭1/2 新候 **TD-204** 弱，💭3 无动作）；`DEV_LOG.md` 批次 131 节（批次 130–128 滚入 `devlog/2026-12-batches130-128.md`）；README 候选 1。期末四轴报告 `.scratch/td-consume-131/review-final.md`：结论位 **通过（无需继续修改）**（0 Critical / 0 Recommended / 💭 3 非阻断；JDK 21 oracle 已独立复核；工作树三份收尾文档改动非评审产生）。

### 批次 130（2026-12-18）——架构审查 3 候选消费（命令表读写效果 / 协议守护 RSU seam / 历史统计模块）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-130B | 协议字段守护识别换行 + legacy RSU 走 `protocol` seam（C2） | 6b95c8a | `sim/protocol.rs` 新增 `protocol_rsu_active`；`legacy_api` 两处 RSU 直读改走 seam；`field_hits` 改空白/换行感知标识符边界扫描，守护补全到 10 个命令族（含 nmv/result）；新增 2 条自检 + 变异红证；tests 795→797；G1 逐字节；gate 13/13 PASS；churn 人写 108 |
| T-130A | 命令表读写效果类型 + 去 28 个只读合成包装（C1） | 0c32d53（amend 前 79194a6） | 新增 `src/command_table.rs`：`CommandHandler::{Read(fn(&Value,&Simulator)), Write(fn(&Value,&mut Simulator))}` + 统一 dispatch；8 实体族 `COMMANDS` 改表，删 28 只读 `&mut` 包装、3 lane-boundary 适配器降 Read；`result_api`/`legacy_api` 留专属表；`pub fn dispatch` 签名（含形参名）不变；1 条分派单测 + 变异红证；提交说明声明 `API-SURFACE: Handler`/`COMMANDS`；tests 798；G1 逐字节；gate 13/13 PASS；churn 512 |
| T-130C | 车辆/边历史统计收进 `src/sim/history.rs`（C3） | c3edf63 | 新增 `sim/history.rs`：`record_birth` / `record_vehicle_samples` / `stat_enter_edge` / `stat_leave_edge` / `stat_edge_time_series` / `stat_entrance_count` / `time_bucket` + 4 读访问器唯一 owner；`sim.rs`/`motion.rs` 按原时点调用；2 条 seam 测试 + 变异红证；`sim.rs` SHA256 预期变 `E7EEA8A5…`，demand/vsl/halt 不变；tests **800**；G1 逐字节；gate 13/13 PASS；churn 180 |

**收尾验证**：主树 `gate.py --full` **13/13 PASS**（exit 0）；`cargo test --release` passed **800**（lib 792 + main 7 + traj_diag 1）、failed 0；`^warning:` **0**；G1 `447232A8E869E9EF03A76674C119223303E93D9254E70B9DE29FD424AB920EAB` / 89,437,420 B 逐字节不变；`proto_smoke` 211/211；5 语料 5/5；`LS_*` 39；Cargo 零 diff；`api_surface` PASS；churn 人写 T-130B/A/C = 108/512/180（≤1000）；`doc_sync` / `doc_standards_check` / `pool_cleanup_check` 绿。期末四轴报告 `.scratch/arch-deepen-130/review-final.md`：结论位 **通过（无需继续修改）**（0 Critical / 0 Recommended / 💭 4 非阻断；💭1 票面范围申报偏差、💭2/3 守护残差→TD-203、💭4 wiki 措辞已改）；候选区 0→**4**（TD-200/201/202 架构报告未消费 + TD-203 期末 Falsify；复核关闭表仍 60 行）；README 候选数→4。全套预检/共识/威胁模型/SPEC/票面/证据在 `.scratch/arch-deepen-130/`（不入库）。
> **交付后复核（约一周）**：① G1 仍 `447232A8…` / 89,437,420 B；② `cargo test --release` 800 全绿、`^warning:` 0；③ `legacy_api` 生产段零 `sim` 字段直读且守护能识别跨行；④ 8 实体族只读命令均为 `CommandHandler::Read`（`&Simulator`）、命令集合 68 条不变；⑤ `veh_stats`/`edge_time_stats` 写面与 4 访问器在 `sim/history.rs`；⑥ `TECH_DEBT.md` 候选区 4 条（TD-200/201/202/203）。

### 批次 129（2026-12-18）——技术债折回消费 TD-199（步内车队快照显式传值）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-129A | 步内快照显式传值 + `step_ids` 仅作步后外读/回收契约（TD-199） | 19072d0 | `update_vehicles` 返回 `Vec<String>` 有序快照；`step()` 显式传 `emit_bsms(&fleet_ids)` / `stat_edge_time_series(&fleet_ids)`；`observer.rs` `pub(super) vehicle_samples_for_ids`（公开 `vehicle_samples_from_step_ids` 签名/语义不变）；`step_ids` 仅作步后外读 + 下一拍 `mem::take` 回收；4 条新测试 + 3 突变红证；tests 791→795；G1/stack 逐字节；gate 13/13 PASS；churn 241 |

**收尾验证**（收尾 commit `8da5732`：3 个 review 💭 修 + `README.md` 候选 0；`gate --full` 13/13 PASS；churn 人写 19）：主树 `gate.py --full` **13/13 PASS**；`cargo test --release` passed **795**（lib 787 + main 7 + traj_diag 1）、failed 0；`^warning:` 0；G1 `447232A8E869E9EF03A76674C119223303E93D9254E70B9DE29FD424AB920EAB` / 89,437,420 B、`LS_DEMAND_STACK=1` `37C5BF5FA956F593CFF3F23F59E80DA4EE83A1367EE1DFC73BD5533FEA32B1AF` / 90,179,719 B 逐字节不变；`proto_smoke` 211/211；5 语料 5/5；`LS_*` 39；Cargo 零 diff；`api_surface` PASS（`emit_bsms` `pub(super)` 签名变化已在提交说明 `API-SURFACE:` 声明）；期末四轴 + 波末增量 **通过（无需继续修改）**（0 Critical / 0 Recommended blocking）。`TECH_DEBT.md` 候选区 1→0（TD-199 消费，复核关闭 +1 滚动删 TD-130）。
> **交付后复核（约一周）**：① G1 仍 `447232A8…` / 89,437,420 B、stack 仍 `37C5BF5F…`；② `step()` 后 `vehicle_samples_from_step_ids()` 返回上一拍字典序快照、未在网 id 跳过；③ `emit_bsms` / `stat_edge_time_series` 不再读 `step_ids` 字段；④ `cargo test --release` 795 全绿、`^warning:` 0；⑤ `TECH_DEBT.md` 候选区空。

### 维护（2026-12-18）——文档分卷（CODE_WIKI §6 / PROJECT_REFERENCE §6）

| 项 | 标题 | commit | 结果 |
|---|---|---|---|
| DOCS | `CODE_WIKI.md` §6 开关全表 → `wiki/switches.md`；`PROJECT_REFERENCE.md` §6 ADR → `reference/adr.md` | 3ebe511 | 正文逐字搬移（117 / 238 行比对通过）；父文只留索引 + 标记；DOCS 38→40；`doc_sync` / `doc_standards` / `pool_cleanup` 绿；两父文降至 68.99 KB / 76.06 KB |

### 维护（2026-12-18）—— `/retro` #3–#6 机械守卫与文档治理

| 项 | 标题 | commit | 结果 |
|---|---|---|---|
| #3 | 公共 API 面收窄守卫 + 可复用搬移验证器 | 7ed9c5f | `scripts/api_surface_check.py` + `tools/verify_move.py`；历史回放 `28da805` 抓到 `hop_admissible` 收窄；工具数 55→56；两份 `--self-test` 全绿 |
| #4 | `gate --full` 段并发 + `--only` 逗号 + `churn -w` + 接 `api_surface` 段 | 675ffab | `--full` 13 段；`--only g1,proto_smoke,corpora` 3/3 PASS；T-126D `-w` 354→144；proto_smoke 端口 7061/7062 |
| #5/#6 | 文档体量机械检查 + CODE_WIKI §3 / known-differences #1–#20 / DEV_LOG 119–125 分卷 + LS 历史迁 DEV_LOG 附录 | aae4103 / b708c6c | `doc_standards_check --self-test` 8 组；`gate --full` 13/13 PASS；DOCS 33→38；AGENTS 45.3→35.7 KB；`b708c6c` 二次滚动 7 个维护节后 `DEV_LOG.md` 270 行 / 53.3 KB |

### 批次 128（2026-12-18）——架构审查 6 候选消费（sim chain/motion / 常量归位 / 投放流水线 / 出生 seam / 连接器索引 / 协议命令表单表化）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-128A | 速度链抽成 `src/sim/chain.rs`（TD-196 前半） | b69d61a | 6 站方法 + 逐车早退/记账/写回集中 `evaluate_speed_chain`；新增 4 条直接测试；tests 779→783；G1 逐字节、gate 13/13 PASS；churn 人写 727 |
| T-128B | 运动转移抽成 `src/sim/motion.rs`（TD-196 后半） | 1b17764 | 位移循环 + `sample_capture_points` + `stat_enter_edge`/`stat_leave_edge` → `apply_motion`；新增 3 条测试；tests 786；G1 逐字节；churn 209 |
| T-128C | LC/SEEN 常量归位 + 子模块显式 import（TD-198） | 4842761 | 9 个 `LC_*` → `lane_change.rs`、`SEEN_DISTANCE` → `follow.rs`、5 个子模块去 `use super::*`；tests 786；G1 逐字节；churn 68 |
| T-128D | demand 投放流水线 + `entry_clear`/`safe_init_speed` 归位（C4） | 13a794d | 两路径共用 `pick_spawn_lane` / `spawn_on_lane`；`LS_DEMAND_STACK=1` 轨迹逐字节不变（`37C5BF5F…`/90,179,719 B）；tests 787；churn 150 |
| T-128E | Vehicle 出生 seam（C5） | 9c2993d | `BirthArgs` + `birth_vehicle`（27 字段唯一构造点）；两来源 4 组差异显式；新增 1 条测试；tests 788；G1 逐字节；churn 238 |
| T-128F | 连接器相位查询走 LaneIndex（C6） | 59a814d（原 959123f amend 说明） | `LaneIndex.conn_lists`；`conn_leader`/`conn_tail_progress` 走索引（新增 `index` 首参，`chain.rs` 2 行实参）；新增 3 条测试（含相等进度按 rank 确定性）；G1 逐字节（默认轨迹无平局）；tests 791；churn 259 |
| T-128G | 8 实体族命令表驱动 dispatch（TD-197 前半） | 2683d8d | 8 族各持 `pub(crate) const COMMANDS: &[(&str, Handler)]`；删 `road_api` 生产闸门与族内重复清单；proto_smoke 211/211、5 语料 exit 0；G1 逐字节；churn 627 |
| T-128H | 协议注册表由族命令表派生 + legacy/result 表（TD-197 后半） | 10395bd | `legacy_api`/`result_api` 改 `COMMANDS` 表；删 `COMMAND_FAMILY_TABLE` 与 10 份 `*_COMMANDS` 清单；`Family::ALL` + `Family::claims`；14 项 `pub(crate)` 删除已在提交说明 `API-SURFACE:` 声明；proto_smoke/语料/G1 不变；churn 944 |

**收尾验证**：主树 `gate.py --full` **13/13 PASS**（exit 0）；`cargo build --release` 干净、`^warning:` **0**；`cargo test --release` passed **791**（lib 783 + main 7 + traj_diag 1）、failed 0；`proto_smoke` 211/211；5 份语料 5/5 exit 0；G1 `447232A8E869E9EF03A76674C119223303E93D9254E70B9DE29FD424AB920EAB` / 89,437,420 B 逐字节不变；`LS_DEMAND_STACK=1` 轨迹 `37C5BF5FA956F593CFF3F23F59E80DA4EE83A1367EE1DFC73BD5533FEA32B1AF` / 90,179,719 B 逐字节不变；`LS_*` 39；`Cargo.toml`/`Cargo.lock` 零 diff；`api_surface` PASS；churn 人写最大 944（T-128H）≤ 1000。期末四轴结论位 **通过（无需继续修改）**（0 Critical / 0 Recommended blocking；28/28 files reviewed）；波内增量审核 Wave 1/2 均通过。未选候选 C7（`step_ids` 快照所有权）落 `TECH_DEBT.md` **TD-199**。
> **交付后复核（约一周）**：① 默认轨迹 G1 仍为 `447232A8…` / 89,437,420 B、`LS_DEMAND_STACK=1` 仍为 `37C5BF5F…`；② `sim/chain.rs` 9 站次序与早退位置、`sim/motion.rs` 4 个采集钩子未漂移；③ 68 条命令以各族 `COMMANDS` 表为唯一登记（`COMMAND_FAMILY_TABLE` 已删）；④ `cargo test --release` 791 全绿、`^warning:` 0；⑤ 连接器相位查询走 `LaneIndex` 后无回归；⑥ `TECH_DEBT.md` 候选区 = TD-199 1 条、复核关闭表 = 60 行。

### 批次 127（2026-12-18）——架构审查 5 候选（attributes seam / 字段守护 / NetworkBuilder / BSM 表 / 去再导出）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-127A | attributes 查询深模块（并修复 signal 预检顺序） | fc7980b | 新增 crate 私有 `attr_query`；7 族统一形态/全量预检/未知消息；signal `["bogus",1]` 改回原版 `attributes中包含非字符串类型`；新增 6 条测试（信号回归修复前实测红） |
| T-127B | 守护测试从 Simulator 源码派生字段集合 | 2aeb46b | 删手写 14 项 `FIELD_NEEDLES`，由 `include_str!("../sim.rs")` 派生全部字段并加 canary/新字段自检；测试-only |
| T-127C | NetworkBuilder 收拢 XML 解析状态 | 37ff79c | `network.rs` 解析期 10 个散状态收进私有 `NetworkBuilder`；按标签拆私有方法；36 条 network 测试全绿、G1 逐字节 |
| T-127D | BSM 属性白名单与投影共用一张表 | 48d9c9a | `BSM_FIELDS: [(&str, fn(&Bsm) -> Value); 11]` 同时承担校验与投影；键集/错误串/键序不变 |
| T-127E | 删除 proto_util 对 java_number 的再导出 | bc714e7 | 3 个 `pub use` 删除；4 处消费直接引用 `java_number`；文档/注释同步 |

**收尾验证**：`gate.py --full` **13/13 PASS**；`cargo build --release` 干净、`^warning:` **0**；`cargo test --release` passed **779**（lib 771 + main 7 + traj_diag 1）、failed 0；`proto_smoke` 211/211；5 份语料 5/5 exit 0；G1 `447232A8E869E9EF03A76674C119223303E93D9254E70B9DE29FD424AB920EAB` / 89,437,420 B 逐字节不变；`LS_*` 39；`Cargo.toml`/`Cargo.lock` 零 diff；`api_surface` PASS。期末四轴结论位 **需修 Recommended**（0 Critical）→ 已修 `7e3813c`（派生器 fail-loud/`pub(...)`/3 条自检 + 4 处陈旧路径引用），复审 targeted 6/6 + `gate --full` 13/13 PASS。未选候选（02 速度链/运动转移、04 命令登记单表、06 局部常量/显式 import）已落 `TECH_DEBT.md` 候选区。
> **交付后复核（约一周）**：确认 ① signal 混合类型属性数组仍返回 `attributes中包含非字符串类型`；② `sim::protocol::tests` 的字段派生在新增 Simulator 字段时自动覆盖；③ `NetworkBuilder` 后置 pass 顺序未漂移；④ `proto_util` 无新增舍入再导出。

### 批次 126（2026-12-17）——技术债折回消费 TD-190..TD-195（5 票 + 1 关闭）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-126A | TD-190 `conn_*` 三函数 → `sim/lane_index.rs` | c5bf8c3 | 逐字节搬移（`verify_t126a.py` 3/3）；G1 逐字节、warning 0、tests lib 760 + main 7、`gate.py --full` 12/12 PASS（人写 +11/−3 = 14） |
| T-126B | TD-191 `hop_admissible` → `routing.rs`；`cap_zip`/`conn_hold_hit` → `zipper.rs` | 28da805 | 逐字节搬移（`verify_t126b.py` 3/3）；G1 逐字节、12/12 PASS（人写 +10/−6 = 16） |
| T-126E | TD-193 `parse_network_text` 跨模块采用 + 1 条不依赖磁盘测试 | d7b663b | env-gated 真实路网桩改读文本经 seam；`signal.rs` 新增内联 XML 测试（lib 761）；G1 逐字节、12/12 PASS（人写 +57/−7 = 64） |
| T-126C | TD-195 `MergeControl` 结构体 | 5b39f8a | `sim/zipper.rs` 新增 `MergeControl { merges, conn_index }`；`Simulator::merge_control` 单一字段；12/12 PASS（人写 +44/−24 = 68） |
| T-126D | TD-194 Krauss 原语自由函数 seam | e497ec9 | `sim/follow.rs` 解除 `impl Simulator`、`dt`/`cfg` 显式（`verify_t126d.py` 9/9）；G1 逐字节；**`gate.py --full` 11/12**（churn 超预估：人写 +172/−178 vs +90/−70，已记账） |

关闭项：TD-192 ❌ 不立项（`protocol_*` 一行透传是 TD-187/C6 seam 的设计本身；无实测缺陷与验收度量）。
收尾：文档同步 `8f78e4b`；四轴评审修复 `8e844f4`（`hop_admissible` 保持 `pub fn`、`MergeControl` 改私有字段 + 只读访问方法并删 `Default`、`follow.rs` 改显式 f64 间距余量并删 `_cap`、`reference/known-differences.md::cap_zip` 路径）→ `gate.py --full` 12/12 PASS。
> **交付后复核（约一周）**：确认 ① 默认轨迹 G1 仍为 `447232A8…` / 89,437,420 B；② `cargo test --release` 769（lib 761 + main 7 + traj 1）全绿、`^warning:` 0；③ `TECH_DEBT.md` 候选区 0 条（复核关闭表 60 行）；④ 搬移后文档指针（`wiki/modules.md`、`CODE_WIKI.md`、`reference/known-differences.md`）与源码归属一致。

### 批次 125（2026-12-17）——架构审查 8 候选按强度顺序逐个消费

**T-125A（C1）内核测试套件搬出 `sim.rs`** —— `e4b7a34`。`mod tests { include!("sim/tests.rs"); }`：
7,707 行测试体搬入 `src/sim/tests.rs`，行内容零变更（`--color-moved` 判定 +7705/−7705、人写 21 行）。
`sim.rs` 11,939→4,233 行。结构锁的两处 `include_str!` 按新基准修正（`../sim.rs` + 自读 `tests.rs`）。
G1 逐字节、769 测试全绿、warning 0、`gate.py --full` 12/12 PASS。

**T-125C（C3）前车查询簇抽成 `sim/lane_index.rs`** —— `LaneIndex`（4 字段 + `list`/`id`/`rank`）
与 `build_lane_index(_with_ids)`、`leader_of` / `leader_in_lane` / `leader_vehicle_in_lane` /
`lookahead_leader` 整块搬入新模块（222 行）；`conn_progress` / `conn_tail_progress` / `conn_leader` /
`build_merge_points` / `build_conn_index` **不搬**（属连接器相位 / 合流族，留给 T-125E）。
三处只在编译期暴露的可见性：子模块私有项父模块读不到（`LaneIndex` + 6 方法 + **4 个字段**全
`pub(super)`）、`LcVehicle` 是 `sim.rs` 的私有 `use` 不会被 glob 带过去（`lane_index.rs` 显式引入）。
`sim.rs` 4108→3,888 行。G1 逐字节、769 测试全绿、warning 0、`gate.py --full` 12/12 PASS。

**T-125B（C2）LC2013 所有权归并** —— 4 个残留方法（`slow_down_cap` / `blockage` /
`preferred_change_lane` / `mandatory_slow_constraint`，共 125 行）与其 S1–S4 测试（28 条 + 1 fixture，
500 行）搬回 `sim/lane_change.rs`；被父模块调用的方法一律 `pub(super)`（子模块私有对父不可见，
E0624 当场点出）。**改判**：报告称本票「闭合双向环」不成立——搬后仍调父模块查询，收益是**所有权
归并**；拆环的是 T-125C。`lane_change.rs` 1,318→1,956 行且首次拥有自己的测试。
G1 逐字节、769 测试全绿（**搬移非复制**：复制会是 789）、warning 0、`gate.py --full` 12/12 PASS。

**T-125D（C5）删三个零调用点的 `clear()` 复位缝** —— `1f88cc9`。`ObstacleTable::clear` /
`PeopleTable::clear` / `LaneOverlay::clear` 三个 `pub fn` 生产代码零调用点（唯一调用者是各自单测），
且 `reset()` 自 TD-165 起是整对象重建、不经过 `clear()` ⇒ 连同 4 条专属单测一并删除（净 −4 测试）。
reset 契约仍由 `reset_clears_lane_overlay` / `reset_clears_obstacles` / `reset_makes_the_read_side_return_empty_object`
等**经 `dispatch("start")` 的生产入口测试**覆盖。顺带修 3 处因删除而失效的引用：`server.rs` 的
`server_start_clears_people` Falsify 注（原指 `self.people.clear()`，该行已不存在）、`lane_state.rs`
的悬空 intra-doc link `[`LaneOverlay::clear`]`、`people_api.rs` 的 `clear_clears_table_and_all_pending`
→ `reset_clears_table_and_all_pending`（测试体一直走 `reset()`，名字指向已删方法）。G1 逐字节、
lib 757 + main 7（passed 765）全绿、warning 0、`gate.py --full` 12/12 PASS（人写 +15/−119 = 134）。
**测试地板未改**——实测删 4 条而非 5 条，761 − 4 = 757 正好落在原地板 `TEST_MIN_LIB` 上。

**T-125E（C4）路由与合流分家** —— `bdc2aff`。`sim/routing.rs`（新，201 行）：`route_for` /
`route_between` / `plan_route` / `refresh_route` / `next_hop` / `next_conn` / `lane_reaches`
（7 方法）；`sim/zipper.rs`（新，228 行）：`MergePoint` + `build_merge_points` +
`build_conn_index` + `conn_progress` + `zipper_conn_admitted` + `connector_of_conn` +
`zipper_constraints`。14 个块**逐字节原样搬移**（脚本比对 14/14；`--color-moved` 认出的搬移
行 +356/−356），只给签名行/字段加 `pub(super)`（子模块私有项父模块读不到，E0624）。顺带去
`sim.rs` 的 `BTreeSet` import、`lane_change.rs` 测试块的 `use super::super::*;`（变 unused）。
**不做 `MergeControl` 结构体**（改字段布局的重构，与零行为变更不同类，留后续候选）。
`sim.rs` 3,891→3,522 行。G1 逐字节、lib 757 + main 7（passed 765）全绿、warning 0、
`gate.py --full` 12/12 PASS（人写 +86/−27 = 113）。

**T-125F（C6）协议族字段访问 seam 补到 8 族** —— `c6965f9`。TD-187 的 seam 只有 3 族被
守护测试守住，另 5 族（`road_api` / `lane_api` / `obstacle_api` / `detector_api` /
`legacy_api`）生产段仍在直读内核字段。实测 15 处直读全部改走访问器，新增 7 个
`pub(crate) fn protocol_*`（`road_ids` / `time` / `vehicle_ids` / `vehicles` / `obstacles` /
`detector_ids` / `detector_point`；升序排序收进内核侧，因为三处调用方都要同一口径）。
守护测试 `files` 从 3 族扩到 8 族。**顺带修好守护测试自身的假阳性**：断言用裸
`String::contains`，`"sim.time"` 会命中合法方法 `sim.time_entrance_vehicle_count(..)`
（3 族时代没暴露是因为那三个文件没有同前缀方法）⇒ 改为 Rust 标识符边界匹配，并补一条
自检测试 `field_matcher_respects_identifier_boundaries` 同时锁「不漏」与「不误报」。
另改写 `lane_api.rs` 文档里字面出现的 `sim.vehicles`（说明串也会被扫描判红）。
G1 逐字节、lib 758（+1 自检）+ main 7（passed 766）全绿、warning 0、
`gate.py --full` 12/12 PASS（人写 +111/−24 = 135，机械 +55/−54）。

**T-125G（C7）Krauss 跟驰原语归位 `sim/follow.rs`** —— `3b69586`。`sim.rs` 第 2458..=2611 行
（`// 跟驰模型` 节头 + 9 个方法，154 行）整块搬入新的 `src/sim/follow.rs`（182 行）；
顺带删掉 T-125E 留下的悬空 `// 车道与合流` 节头与空行（10 行）。**共识改判**：架构报告说
这些是「无状态原语」，实测 7 个读 `self.dt`（2 个还读 `self.cfg`）⇒ 保持 `impl Simulator`
上的方法、签名零改名（搬成自由函数就得改签名，不是纯搬移）。**可见性只放宽 7 个**：
`brake_gap` / `emergency_decel` 模块外零调用点（只在 `follow.rs:88` / `:93` 自用）⇒ 保持私有，
搬移脚本最初给 9 个一律加 `pub(super)` 是调用点普查纠正的。`verify_c7.py` 双重证明：归一化后
154 行逐字节相同 + 未归一化原文差异**恰好 7 行**且全为 `pub(super) fn ` 前缀插入、函数名集合
逐字匹配。G1 逐字节、lib 758 + main 7（passed 766）全绿、warning 0、`gate.py --full` 12/12 PASS
（人写 +38/−17 = 55，搬移 +147/−147）。

**T-125H（C8）路网解析字符串级 seam `parse_network_text`** —— `491b6d4`。
`src/network.rs`：新增 `pub(crate) fn parse_network_text(text: &str) -> Result<Network, String>`
（BOM 剥离 → base64/明文嗅探 → `parse_xml`），`load_network` 只剩读文件 + `from_utf8_lossy`
并尾调它。顺带把自初始提交起就是哑的 `decodes_base64_and_parses_roads`
（`let _ = SAMPLE;`、零断言）写成真的，并加两条字符串直喂测试（明文 XML；base64 带首尾空白
+ 非法 base64 报错）。G1 逐字节、lib 760（+2）+ main 7（passed 768）全绿、warning 0。
`gate.py --full` **11/12**：仅 churn FAIL —— 人写 `+83/−1 = 84` vs 预估 `+25/−10`
（**超预估**，预测偏差已记 DEV_LOG）；其余 11 段 PASS。

### 批次 124（2026-12-17）——TD-185：性能剩余热点（1 票）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-124A | 换道决策值快照 `LcVehicleView`/`LcVehicle` 去整辆 `Vehicle` 克隆；`build_lane_index` 回收 `step_ids` String 分配；VSL 借用 keys；投放去 `Road`/车型表克隆；`traj_diag` 复用步序 observer | 43ccbe8 | G1 逐字节不变（`447232A8…` / 89,437,420 B）、`[stats]` 逐字相同；tests 769 全绿、warning 0；profile lane_change 1042.51→802.45 ms、activate 304.08→83.67 ms、csv_write 423.82→329.96 ms、build_index 239.82→193.91 ms；`gate.py --full` 12/12 PASS（人写 +199/−72 = 271）。详见 `DEV_LOG.md`〈批次 124〉 |

### 批次 123（2026-12-17）——TD-189：统一 step observer 快照 seam（1 票）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-123A | 新增 `src/sim/observer.rs`：`VehicleSample` 惰性几何 + `vehicle_samples()`/`vehicle_samples_from_step_ids()`；result/traj_diag/stat_edge_time_series/emit_bsms 四处收口 | 98913e7 | G1 逐字节不变（`447232A8…` / 89,437,420 B）、`[stats]` 逐字相同；tests 769 全绿、warning 0；`gate.py --full` 12/12 PASS（人写 +93/−26 = 119）。详见 `DEV_LOG.md`〈批次 123〉 |

### 批次 122（2026-12-17）——TD-188：深化 `ServerState` 回合 seam（1 票）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-122A | `ServerState` 字段私有化 + `with_sim`/`with_recorder`/`with_recorder_dir`/`reset_round`/`step_and_record`；`protocol.rs` 与 `legacy_api.rs` 生产段改走作用域接口 | edd8830 | G1 逐字节不变（`447232A8…` / 89,437,420 B）；tests 769 全绿、warning 0；`proto_smoke` exit 0；`gate.py --full` 12/12 PASS（人写 +166/−73 = 239）。详见 `DEV_LOG.md`〈批次 122〉 |

### 批次 121（2026-12-17）——TD-187：深化内核协议接口（1 票）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-121A | 新增 `src/sim/protocol.rs`：三协议族生产段字段访问收口为 `pub(crate) protocol_*` 视图/命令；新增 source-scan 不变量测试 | 6995379 | G1 逐字节不变（`447232A8…` / 89,437,420 B）；tests 767 全绿、warning 0；`proto_smoke` exit 0；M2 对拍 5 语料 exit 0；`gate.py --full` 12/12 PASS（人写 +318/−101 = 419）。详见 `DEV_LOG.md`〈批次 121〉 |

### 批次 120（2026-12-17）——TD-186：深化换道模块（1 票，纯搬移）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-120A | LC2013 决策纯函数/类型与换道决策链/执行整块迁入 `src/sim/lane_change.rs`，父模块仅留调用点与共享查询；可见性收为 `pub(super)`，无新增 `pub` API | d1ba2cb | G1 逐字节不变（`447232A8…` / 89,437,420 B）；tests 766 全绿、warning 0；`gate.py --full` 12/12 PASS（人写 +129/−102 = 231）。详见 `DEV_LOG.md`〈批次 120〉 |

### 批次 119（2026-12-17）——TD-183 第三笔：速度/位移循环 `Vehicle` 克隆消除（1 票，纯性能）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-119A | `update_vehicles` 速度循环改只读借用 + 延迟写回 `decrement_spawn`；位移循环改字段快照，跨节点支按需克隆 `route/route_map` | 92334b9 | G1 逐字节不变（`447232A8…` / 89,437,420 B）；tests 766 全绿、warning 0；`gate.py --full` 12/12 PASS（人写 +39/−22 = 61）。详见 `DEV_LOG.md`〈批次 119〉 |

### 批次 118（2026-12-17）——TD-183 第二笔：`traj_diag` CSV 快速定点格式化（1 票，纯性能）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-118A | `traj_diag` 手写整数/定点拼行 + 单次 `write_all`，贴近半整数/非有限回退 `core::fmt`；新增 `fixed_formatter_matches_std` | 5b2176b | G1 逐字节不变；`csv_write` 2.1–2.5 s → **0.676 s**；tests 766 全绿、warning 0。详见 `DEV_LOG.md`〈批次 118〉 |

### 批次 117（2026-12-17）——TD-183 第一笔：紧凑 `LaneIndex` + 复用排序 ids + 热路径去克隆（1 票，纯性能）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-117A | `LaneIndex` 改 rank 表结构并复用排序 ids；换道推进/BSM 发射去掉整表克隆与排序；速度循环去 `Vehicle` 克隆；新增 `next_pedestrian_stop_hold` 纯计算与单测 | 0781ef9 | G1 逐字节不变；`update_vehicles` 5094→2952 ms（约 −42%）；tests 765 全绿、warning 0。详见 `DEV_LOG.md`〈批次 117〉 |

### 批次 116（2026-12-17）——消费 TD-184：gate.py 依赖批基线重定（`--full` deps 段恢复可判定，1 票，纯工具修复）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-116A | TD-184：`tools/gate.py` 的 `DEP_BASE_COMMIT` 由不在当前历史的 `97bf0b1d6…` 改为现存最早提交=初始提交 `0fb455f82ed7…`（`Cargo.toml`/`Cargo.lock` 唯一改动提交）；注释记录重定依据 | 173e987 | `git diff 0fb455f82ed7 -- Cargo.toml Cargo.lock` 为空；`gate.py --self-test` exit 0；`gate.py --full` 的 `deps` 段 PASS（由「无法判定」转 PASS），12/12 全 PASS、exit 0；无 Rust 源码改动、G1 逐字节不变。详见 `DEV_LOG.md`〈批次 116〉 |

### 批次 115（2026-12-17）——性能优化二轮：换道决策路段缓存 + 速度环下标签表化 + veh_stats 去重复克隆（1 票，纯性能）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-115A | `lane_change_decisions` 路段/车道改为每步局部路段表（每步 6 次克隆替代每车深克隆）；`next_speed` 改为按 `ids` 下标的 `Vec<Option<f64>>`；`veh_stats` 已有条目避免 `id.clone()` | 58ee442 | `traj_diag 3700` 6.5 s → **6.15–6.40 s**；profile 中 `update_vehicles` 4347→3824 ms、`lane_change_decisions` 1359→1045 ms；G1 逐字节不变（`447232A8…` / 89,437,420 B）；tests 764 全绿、warning 0。详见 `DEV_LOG.md`〈批次 115〉 |

### 批次 114（2026-12-17）——性能优化首轮：分段计时 + BSM 缓存 O(1) 淘汰 + 速度循环去克隆（1 票，纯性能）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-114A | 性能首轮：新增默认关闭的 `src/prof.rs` 分段计时（`LIIKESIM_PROFILE=1`）；BSM 缓存 `Vec`→`VecDeque`（`trim_bsms` 的 `drain(..drop)` 从 O(100k)/步降为 O(drop)/步）；速度循环借用 `&Road` 去整份克隆；`leader_vehicle_in_lane` 比较去 `String` 克隆 | ee7ca63 | `traj_diag 3700` 63.85 s → **6.5 s**（约 10×）；e2e baseline 1 回合 64–85 s → **40.3 s**（reward −6.0457 不变）；G1 逐字节不变（`447232A8…` / 89,437,420 B）；tests 764 全绿、warning 0；`proto_smoke` 211 断言 exit 0、5 golden 语料全 exit 0。详见 `DEV_LOG.md`〈批次 114〉；后续候选见 TECH_DEBT TD-183 |

### 批次 113（2026-12-16）——消费 TD-182：测试侧既存 3 警告（被重复 `#[test]` 吞掉的测试 + 死 helper）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-113A | TD-182：拆开重复 `#[test]` 接入 `safe_init_speed_is_monotone_in_gap_and_leader_speed` + 删 `all_keys` + 机械测试清单重算 | c39ce39 | test-profile 警告 3→**0**；该测试实跑 ok、生产变异实测红；**前提订正**：lib 仍 757（libtest 原先把 `init_gap_consistent_switch_is_wired` 重复列出两次，一增一消）⇒ 地板 764/757/7 与 `gate.py` 零改动；`wiki/test-list.md` 独立测试函数 763→764；G1 逐字节不变。详见 `DEV_LOG.md`〈批次 113〉 |

> **交付后复核（约一周）**：确认 ① 默认轨迹 G1 仍为 `447232A8…` / 89,437,420 B；② `cargo test --release` **764**（lib 757 + main 7）全绿、`^warning:` 0；③ `cargo test --release --no-run` test-profile 警告仍为 0、两个 `safe_init_speed*` 测试均在运行列表；④ 候选区为空。

### 批次 112（2026-12-16）——技术债候选区 5 条独立核验后消费 4 条 + 复核关闭 1 条（4 票 + 收口，纯行为保持）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-112A | TD-179：删 `merge_area_occupied` 死状态 + `refresh_vsl_zone_occupancy` 调用链 | `9881eea` | 原版 `zipperMergeVehicles` 无 mergeArea（`VehicleFollower.java:88-161`）；grep 零命中、`pub` 字段 19→18；tests 764、warning 0、G1 逐字节不变。详见 `DEV_LOG.md`〈批次 112〉 |
| T-112D | TD-165：`Simulator::reset` 重建式（`*self = Self::new_with_config(net, dt, &cfg)`）+ 删 `VslControl::reset` | `5ab4db8` | 前提修订（TD-167 已在批次 111 消费）；等价性对照表 + 变异 reset 改 no-op ⇒ 12 failed；tests 764、G1 不变。详见 `DEV_LOG.md`〈批次 112〉 |
| T-112B | TD-180：12 个 `Simulator` `pub` 字段 → `pub(crate)` + 4 条 VSL 契约测试迁入 `src/sim/vsl.rs` | `ce9a2fe` | `pub` 字段恰 6 个；4 条测试 `sim.rs` 零命中 / `vsl.rs` 各 1 且实跑；搬移主体由 `--color-moved` 识别；tests 764、G1 不变。详见 `DEV_LOG.md`〈批次 112〉 |
| T-112C | TD-181：`gate.py::judge_tests` 按 target 分列地板（lib 757 / main 7）+ 假绿形态自检样本 | `1ac7e8d` | `TEST_MIN_LIB, TEST_MIN_MAIN = 757, 7`、`TEST_MIN_PASSED = 之和`；`lib 764` 独占 ⇒ FAIL、无标题行 ⇒ 无法判定；变异去分目标判据 ⇒ `--self-test` exit 1 后还原；`--fast` actual 含 `lib 757 / main 7`。详见 `DEV_LOG.md`〈批次 112〉 |
| 收口 | 期末四轴（0 🔴 / 0 🟡（manifest 内）/ 2 💭）+ 台账同步（TD-179/180/181/165 消费、TD-164 复核关闭、新候 TD-182） | 本收口 commit | `gate --full` 12/12 PASS（含 G1、proto_smoke 211/211、corpora 5/5、self_test、churn） |

> **交付后复核（约一周）**：确认 ① 默认轨迹 G1 仍为 `447232A8…` / 89,437,420 B；② `cargo test --release` **764**（lib 757 + main 7）全绿、`^warning:` 0；③ `gate.py --self-test` exit 0 且 `--fast` 的 `tests` 段 actual 仍含 `lib / main` 分目标读数；④ `merge_area_occupied` / `refresh_vsl_zone_occupancy` / `VslControl::reset` 零回流（`git grep` 零命中）、`Simulator` 的 `pub` 字段仍为 6 个（`net/time/dt/vehicles/spawn/stats`）；⑤ 候选区 TD-182 是否被消费（**已由批次 113 T-113A 消费**）。

### 批次 111（2026-12-16）——技术债折回消费：VslControl 自持 / RsuStatus / 候选集与阈值收敛 / 9 条缺测补漏 / bin 复用 lib（5 票 + 收口，纯重构+测试）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-111A | TD-167 + TD-177：`VslControl` `Default`+`reset()`（初值单源）+ BSM 读面移入 `sim/vsl.rs` | `097135b` | 12 字段 `Default` 与旧字面量逐字一致；`reset()` 收口时改 `*self = Self::default()`（编译器点名 Default 即覆盖 reset）；`sim.rs` 构造字面量/逐字段赋值 0 残留；新增 `vsl_control_default_equals_a_fresh_round` 红→绿；测试 1491→1493；G1 逐字节不变。churn 超预估 2.1×（+148/−24 vs +70/−35，DEV_LOG 预测偏差）。详见 `DEV_LOG.md`〈批次 111〉 |
| T-111B | TD-169：`rsu_status()` 5 元组 → 具名 `RsuStatus`（5 字段），8 处调用改字段访问 | `b1aca01` | 第 0/2 位 `bool` 交换由类型系统拦（新增测试红→绿）；`legacy_api` 协议输出串逐字不变（`proto_smoke` 211/211、5 语料 exit 0）；复审订正 1 次（删 `#[allow(unused_imports)]` 后警告回 9）；测试 1493→1495；G1 逐字节不变。churn 超预估 2.4×。详见 `DEV_LOG.md`〈批次 111〉 |
| T-111C | TD-178 + TD-171：停驶候选集收敛为 `Simulator::cars_on_edge/cars_on_lane`；3 处诊断计数统一到 `is_halted`（f32） | `fbc56b0` | `on_road_phase()` 三文件 inline 0 残留；`sim.rs:3203` Krauss `x<0.1` 公式截断保留字面量；2 条新测（候选集子集关系 + 分歧窗口径）红→绿 + 4 变异全杀；`proto_smoke` 211/211、5 语料；测试 1495→1499；G1 逐字节不变。churn 超预估 3.6×。详见 `DEV_LOG.md`〈批次 111〉 |
| T-111D | TD-170/172/173(淘汰路径)/174：补 9 条零覆盖测试（多车型加权抽样 4 / NaN 停驶 1+1 + halt 1 / BSM 超容淘汰 + VSL 上游 100m 截断 + 阳性对照） | `44df271` | 9 条测试变异矩阵全红（M1/M2/M4/M5/M7/V1/V2 + M-ear）；`sim.rs` 诊断驱动测试 3 条；测试 1499→1517（lib/bin 各 +9）；G1 逐字节不变；churn 1.34× 未超。详见 `DEV_LOG.md`〈批次 111〉与 `evidence/T-111D.md` |
| T-111E | TD-175：`src/main.rs` 26 条私有 `mod` → `use liikesim_rs::{…};`；门禁测试地板按去重口径重定 | `bb91d1d` | `^warning:` **9→0**；干净构建 19.4→13.0 s（−33%）；测试累加 1517→762（lib 755 + main 7，模块只编一遍）；`gate.py::TEST_MIN_PASSED` 1407→762 + `SELF_CASES` 地板对改写；`--self-test` exit 0、`proto_smoke` 211/211、G1 逐字节不变；churn 未超。详见 `DEV_LOG.md`〈批次 111〉 |
| 收口 | 期末四轴 finding 落地（F-01..F-08）：`reset()` 单源、文档/注释对齐、gate 注释与地板 762→764、Falsify 2 条判别测试（acc 侧 clamp / 短上游 `min` 下界） | `d728eb1` | 四轴报告 0 🔴 / 16 🟡 / 4 💭；F-05/F-06 变异实测红→还原绿；`cargo test --release` **764**（lib 757 + main 7）；`gate --full` **12/12 PASS**（G1 `447232A8…` / 89,437,420 B、proto_smoke 211/211、corpora 5/5）；`TECH_DEBT` 关闭 TD-168/173/176 + 消费 10 条，新候 TD-179/180/181。详见 `DEV_LOG.md`〈批次 111〉与 `evidence/review-fixes.md` |

> **交付后复核（约一周）**：确认 ① 默认轨迹 G1 仍为 `447232A8…` / 89,437,420 B；② `cargo test --release` **764** 全绿、`^warning:` 0；③ 测试去重结构保持（`src/main.rs` 无私有 `mod`、`gate.py::TEST_MIN_PASSED`=764、`--self-test` exit 0）；④ `VslControl::reset` 仍为 `*self = Self::default()` 且 `on_road_phase()` 候选集无 inline 回流。（**批次 112 T-112D 已取代 ④**：`VslControl::reset` 已删除，`Simulator::reset` 改为 `*self = Self::new_with_config(...)` 重建式，初值单源仍在 `VslControl::default()`；其余 ①②③ 仍适用。）

---

## 附：交付后复核清单（历史存档，原 `TO-TICKETS.md` 尾部）

## 交付后复核（M1，约一周后或下次提及本项目时回答三问）

- **预期**：23 条车辆实体命令可被官方 Python 客户端 `interface_socket` 零改动调用；协议语义不再需要重扫
  （`research-protocol-semantics.md` + `spike-orig-online.md` 已把 23 条固化成事实）；M2 起的新命令沿用同一套
  「单一入口 + 属性单一装配 + 真 socket 冒烟 + 原版对拍」四件套。
- **可观测断言**：
  ① 任何一条 M1 命令被改坏 → `python tools/proto_smoke.py` 立即红（断言数以脚本自打印为准，当前 **211** 条，
  含 M1 车辆节 35 条 + M2 signal 节 32 条 + M3 road 节 45 条，逐字比对）；
  ② 协议基线漂移 → `python tools/m1_parity_diff.py --ours-dir runs/ours_cmds` 退出码非 0
  （`--orig` 默认即 `tools/golden/m1_cmds/`，黄金语料已入库，无需再传参）；
  ③ 默认动力学被误改 → `traj_diag 3700s` 的 SHA256 不再等于 `PROJECT_REFERENCE.md` §2.3 当前 G1
  （由 `tools/gate.py --full` 的 `g1` 段判定，本文不写死哈希）。
- **三问**：① 这套冒烟/对拍工具还在用吗？② 哪里返工了（例如快照忘了重采、`EXPECTED_DIFF_OVERRIDES` 被当成放行通道）？
  ③ 下次改进一处？
- 结论一行记入 `DEV_LOG.md`（个人版 change fail rate，作为阈值标定复盘的结果侧输入）。

## 交付后复核（M2，约一周后或下次提及本项目时回答三问）

- **预期**：7 条信号命令 + 相位内核可被官方 Python 客户端零改动调用；有信号路网换成含 `R` 相位后
  门控直接生效，不需要再改内核；M3 起的新命令沿用同一套「单一入口 + 真 socket 冒烟 + 原版对拍」四件套
  （M2 已把黄金语料从 gitignored 的 `runs/` 迁到入库的 `tools/golden/`，对拍链路已可 CI 复现）。
- **可观测断言**：
  ① 任何一条信号命令或门控被改坏 → `python tools/proto_smoke.py` 立即红（signal 节 32 条断言逐字比对）
     或 `python tools/m2_parity_diff.py` 退出码非 0；
  ② 相位时钟被改坏 → `phase_flips_on_21st_whole_second_tick` / `duration_unit_is_sim_seconds_not_steps` 红；
  ③ 门控被改成「`None` 也剔除」→ `zipper_inert_on_default_network` 与两条既有 zipper 排序测试同时红
     （这是 G1 的真正护栏，Wave D 实测突变红 6 条）；
  ④ 默认动力学被误改 → `traj_diag 3700s` 的 SHA256 不再等于 `PROJECT_REFERENCE.md` §2.3 当前 G1
     （由 `tools/gate.py --full` 的 `g1` 段判定，本文不写死哈希）。
- **三问**：① 这套冒烟/对拍工具还在用吗？② 哪里返工了（例如 `EXPECTED_DIFFS` 被当成放行通道、
  黄金语料忘了随代码更新、有人见并行假红就去改产品代码）？③ 下次改进一处？
- 结论一行记入 `DEV_LOG.md`（个人版 change fail rate，作为阈值标定复盘的结果侧输入）。

## 交付后复核（M3，约一周后或下次提及本项目时回答三问）

- **预期**：10 条路段/车道命令可被官方 Python 客户端零改动调用；车道动态覆盖层（限速/开闭/限行）
  在 `simulationRestart` 后**正确丢回 XML 默认**，不需额外心智负担；M4 起的新命令沿用同一套
  「两个平级钩子 + 属性单一装配 + 真 socket 冒烟 + 入库黄金语料对拍」四件套。
- **可观测断言**：
  ① 任何一条路段/车道命令被改坏 → `python tools/proto_smoke.py` 立即红（road 节 45 条断言逐字比对）
     或 `python tools/m3_parity_diff.py` 退出码非 0（基准：一致 153 / 不一致 0 / 合计 232）；
  ② 车道可用性判定被合回「单一闸门」或三谓词被拆散 →
     `lane_availability_predicates_have_three_distinct_truth_tables` 与
     `empty_overlay_leaves_every_predicate_true_on_every_lane` 同时红；
  ③ 覆盖层没在 `reset()` 清空 → `reset_clears_lane_overlay` 红（跨回合污染前科有测试锁定）；
  ④ `laneLength` 被改成读 `Road.length` 属性 → `m3_parity_diff.py` 的 AC4 段（11 条车道 `delta < 1e-4`）红；
  ⑤ 默认动力学被误改 → `traj_diag 3700s` 的 SHA256 不再等于 `PROJECT_REFERENCE.md` §2.3 当前 G1
     （由 `tools/gate.py --full` 的 `g1` 段判定，本文不写死哈希）。
- **三问**：① 三个谓词的分工还在用吗（还是有人又在调用点自己拼开闭/限行）？
  ② 哪里返工了（例如 `laneLength` 又被当成 `Road.length`、覆盖层又被就地改 `Network`、
  又一票把 `tools_count` 漂移留给文档票）？③ 下次改进一处？
- 结论一行记入 `DEV_LOG.md`（个人版 change fail rate，作为阈值标定复盘的结果侧输入）。

## 交付后复核（M4，约一周后或下次提及本项目时回答三问）

- **预期**：4 条检测器命令可被官方 Python 客户端零改动调用；**两条退化命令的形状保持原样**
  （`getMultiple` 非空恒报错、`getAll` 恒 `{}`）——它们不是 bug，原版如此；
  协议形态的回归靠**两条命令**守住：入库语料对拍（`tools/m2_parity_diff.py --golden …`）
  与真 socket 冒烟（`tools/proto_smoke.py` 的 detector 节，双实例）。
- **可观测断言**：
  ① 任一检测器命令被改坏 → `python tools/proto_smoke.py` 立即红（detector 节断言逐字比对，
     断言数以脚本自打印为准，当前 **211/211**）或 `python tools/m2_parity_diff.py --golden tools/golden/m4_datacapture/m4_dcp.json`
     退出码非 0（基准：一致 31 / 不一致 0 / 预期不一致 1）；
  ② 有人「顺手修好」两条退化命令 → `mc1_mc2_*`（非空报错 vs 空表 `{}`）与 `ac6_ac7_*`
     （`{}` + 0 段校验）同时红，且对拍语料的 4 条退化 case 变红；
  ③ 采样链路被改（半开区间 / 多处命中 / `d>0.01` 守卫 / `reset` 整表重建）→
     `sim::tests::*` 的 SC6/SC7 与 `detector::tests::*` 红（**G1 抓不到**：默认路网零采集点）；
  ④ 跨 `start` 累积被「实现上」→ `m4_dcp.json` 的 `M4A` 预期不一致项变成真不一致（白名单外泄即红）；
  ⑤ 默认动力学被误改 → `traj_diag 3700s` 的 SHA256 不再等于 `PROJECT_REFERENCE.md` §2.3 当前 G1
     （由 `tools/gate.py --full` 的 `g1` 段判定，本文不写死哈希）。
- **三问**：① 这两条命令（对拍 + 双实例冒烟）还在用吗，还是有人手工跑 `runs/` 里的一次性产物？
  ② 哪里返工了（例如把退化命令「修好」、`EXPECTED_DIFFS` 又多出登记项、
  黄金语料忘了随代码更新、双实例端口忘了复核就宣布通过）？③ 下次改进一处？
- 结论一行记入 `DEV_LOG.md`（个人版 change pass rate，作为阈值标定复盘的结果侧输入）。

## 交付后复核（批次 28，约一周后或下次提及本项目时回答三问）

- **预期**：自然投放车（`carInput` 撒出来的车）出生后**速度恒定恰好 4 步**、第 5 步才起加速
  （原版 `PedestrianYieldAdvisorImpl.java:43-50` 的 `clearFrameCount < 5` 对全体车生效；
  T-002 实测原版占 99.5%）；`LS_SPAWN_HOLD_STEPS=0` 仍是**可用回退装置**（回到旧行为）。
- **可观测断言**：
  ① 默认动力学未被误改 → `traj_diag runs/highM_decoded.xml 3700 <csv>` 的 SHA256
     == `PROJECT_REFERENCE.md` §2.3 当前 G1（由 `tools/gate.py --full` 的 `g1` 段判定，本文不写死哈希）；
  ② 回退装置仍有效 → `LS_SPAWN_HOLD_STEPS=0` 的产物逐字节 == §2.3「保留装置说明」登记的旧值
     （`runs/td119_r1.csv`，历史坐标）；**若这条不再成立，说明改动面不止「默认值」**；
  ③ 有人把默认改回 0 或给保持期加了新写入点 → `python tools/gate.py --full` 的 `g1` 段立刻红
     （**这是本批唯一能抓「默认值被改」的机械门**；`cargo test` 里只有值域测试守 `spawn_hold_steps`
     的解析落点，守不住轨迹）；
  ④ 有人「为了凑验收」把 hold 调到 8（批 28 实测可到 5/8：merge 11.202 / lane 2230 / inject 0.619 进带）
     → 那不是本批语义（原版是 4），属**新决策**：必须先过 Grilling 并显式登记为标定项/新批次，
     不许当「顺手优化」。
- **三问**：① 这个 4 步保持期还在默认路径上吗，还是被后续批次用别的手段抵消了？
  ② 哪里返工了（例如 `inject_edge1` 被错误归因到本批、g1 重冻结漏了某处副本、`=0` 回退跑被当成
  「默认跑」）？③ 下次改进一处？
- 结论一行记入 `DEV_LOG.md`（个人版 change pass rate，作为阈值标定复盘的结果侧输入）。

---
