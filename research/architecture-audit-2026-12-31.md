# 架构审计 2026-12-31（性能 / 可靠性 / 效率）

> 基线 `c887b70`（工作树干净）。全库只读审计，未改任何源码；下列「实测」由主会话在本机复跑并可复现，「推断」来自代码阅读。
> 立项见 `TO-TICKETS.md` 活跃表（T-1284 … T-1292）。

## 0. 方法与基线

- 基线产物：`traj_diag runs/highM_decoded.xml 3700` ⇒ SHA256 `447232A8…920EAB`、89,437,420 B，与 `PROJECT_REFERENCE.md` §2.3 的 G1 基线逐字节一致 ⇒ 测量站在默认路径上。
- 未开计时的墙钟（3700 s）：**3.53 / 3.63 / 3.73 s**（中位 3.63 s）。
- `LIIKESIM_PROFILE=1` 分段（总 4.98 s，计时自身约 +37% 开销）：

| 段 | ms | 说明 |
|---|---:|---|
| `step.update_vehicles` | 3697 | 74% |
| ├ `uv.speed_loop` | 1767 | 35% |
| ├ `uv.lane_change_decisions` | 1131 | 23% |
| │ └ `lc.forced_intent` | 791 | 16%，调用 1,516,361 次，其中只有 74,145 次进强制分支 |
| ├ `uv.build_lane_index` | 304 | 6% |
| ├ `uv.zipper_constraints` | 119 | 2% |
| `csv_write`（非核） | 551 | 89 MB 写出 |
| `step.emit_bsms` | 282 | 6% |

- 同机 A/B 证伪「自 T-1044 起仿真核退化」：`80afcef` 自身二进制 vs 当前 HEAD，3600 s 交替各 3 次 ⇒ 2850 / 2860 / 2825 ms 对 2941 / 2702 / 2873 ms，中位比 **1.008×**，两份 CSV 逐字节相同（`a1f8d128…52c3e`、87,546,503 B）。`benchmarks/alignment/T1044.md` 记录的 1994 ms 今天在这台机器上不可复现 ⇒ 历史性能坐标不能当同会话 A/B 用。
- 端到端 3600 s 单回合墙钟中位 42.5 s，其中真实步进只 ~8 s，其余在训练程序侧 ⇒ 核侧再提速对用户墙钟收益很小。

## 1. 性能（候选按收益排序，均需保持 G1 逐字节）

| 票 | 候选 | 位置 | 收益（推断） |
|---|---|---|---:|
| T-1289 | `lane_change_decisions` 每步深克隆整张 `HashMap<i32, Road>` | `src/sim/lane_change.rs:652-655` | 40–90 ms |
| T-1290 | `zipper_constraints` 每个合流点两遍全表扫描，且先跑贵的 `next_conn` 再跑便宜的成员判定 | `src/sim/zipper.rs:131-183` | 30–50 ms |
| T-1291 | `record_step` 没有任何 prof 计时槽位（e2e 记录路径无观测） | `src/result.rs:175-197` | 先可测 |

其他已定位但本次不立项：`lc_forced_intent` 增益分支每车每步 3 次 `anticipate_speed` + 3 次 `count_lane` 且 `lane_reaches` 线性扫连接器（`src/sim/routing.rs:281`）；`build_lane_index_with_ids` 每 tick 重建 6 个 Vec + 2 个 HashMap（`src/sim/lane_index.rs:109-169`）；`lookahead_leader` 全表扫描无早退（`src/sim/lane_index.rs:299`）；`emit_bsms` 每车每步 `id.clone()`（`src/sim/vsl.rs:775`）。这些量级均为数十 ms，属「改到该文件时顺手」。

## 2. 效率（人等的墙钟）

| 票 | 发现 | 实测 | 收益 |
|---|---|---|---:|
| T-1284 | `tests/test_experiment_observer.py` 一个文件 16.69 s，其中 4.50 + 4.50 + 1.51 = **10.52 s** 是 `start_with_retry` 默认 `retry_delay_s=1.5` 的纯 sleep，另 6.07 s 的用例里 5 s 是 `ready_timeout_s=5.0` 空等 | 整文件 pytest 16.69 s；整套 `tests` 33.89 s（460 passed / 4 skipped / 617 subtests） | 每次 `gate --full` 省 10–15 s |
| T-1285 | `doc_sync --check` 三遍读 `src/`、`check_text_hygiene` 逐字符 Python 循环、`check_symbol_refs` 每个符号对重读源文件 | `doc_sync` 段 0.82–1.02 s（子智能体实测，分解 0.643 s 内 178 ms 逐字符 + 146 ms 重复读源码） | 0.4–0.5 s × 每次提交 2 次 + CI |

`gate --full` 的 `python` 段 34.8 s 是临界路径（`build` ~11 s 后可并行段里最慢的一个）；`bands` 段 15.07 s 来自 `analyse_dual` 对同一批行跑两遍（单次 `analyse` 4.55 s、`analyse_dual` 12.49 s），本次未立项。

## 3. 可靠性（✅ = 主会话亲手复现）

| 票 | 缺陷 | 触发与后果 | 状态 |
|---|---|---|---|
| T-1286 | `carInput endTime="inf"` 或 ≥1e11 | `src/network.rs:841` 只判 `end >= start`；`src/sim/demand.rs:175` `n = duration.round() as i64` 饱和成 `i64::MAX` ⇒ 装载期死循环。实测 `sim_diag` 12 s 超时被杀（exit 124），零输出，连 `listening` 都不打印；GUI 侧同样卡在 `load_network` | ✅ |
| T-1287 | `<route laneNum="-1">` | `src/network.rs:743` `attr_i32(..) as usize` 负数变 `usize::MAX`，`:749` 判 `> 0` 通过，`:1015` 走 `vec![3.5; usize::MAX]` ⇒ panic `capacity overflow`，实测 exit 101 | ✅ |
| T-1288 | 被拒 `<route>` 完全静默 | `src/network.rs:743-780`：`laneNum` 非整数 / `length <= 0` / `geom` 点数 < 2 时整条路线不入网且零 `[net-warn]`（同文件别处都有）。实测 `laneNum="abc"`：路段 1 消失，其 6 条 `carInput` 需求仍列出、静默零投放，只有下游连接器告警 | ✅ |

本次不立项的已确认项（供后续参考）：`SimRound` 两把锁全是 `.lock().unwrap()`，一次 panic 后 poisons 锁使服务永久不可用（`src/sim_round.rs:66/75/95/97/113/115`，全仓 `catch_unwind` 零命中）；GUI crate 不在 `gate.py` 内，`--full` 全绿不代表 GUI 能编过；GUI `write_atomic` 临时名固定 `.tmp` 可被两个实例互踩（`gui/src/editor_persist.rs:114-122`）。

## 4. 架构

未立项，仅登记：`gui/src/scenario.rs:867-1454` 的「路网需求编辑」与 35-866 的「场景目录」无共享状态可分文件；`FrameView`/`StaticView` 测试夹具在 9 个 GUI 文件各写一份（21 + 23 处字面量），view schema 每加字段改 9 处；`src/network_edit.rs` 剩余三块可按变化原因切开。

明确零发现（子智能体删除测试）：`*_api.rs` 一族不是浅模块；`server_state.rs` 是有意薄壳；协议旁路为零（`server.rs` 无命令名字面量）；GUI 不摸内核内部。

## 5. R4 / R5 / R6 独立验证与选择

| 编号 | 原报告 | 独立核对结论 |
|---|---|---|
| R4 | 结果 CSV 直接写最终文件名，写失败留截断文件 | **降级：不是缺陷**。落盘失败留残件是既有锁定口径：`src/result_api.rs:901-955` 的测试**显式断言**残件留在磁盘上且回执不列它（`:943-949`）；与已知差异 #44 同族。要改先改契约 |
| R5 | 轨迹表常驻内存，导出再拼一整块 String | **成立**。`src/result.rs:105` `BTreeMap<String, Vec<TrajectorySample>>` 每步每车 push（`record_step`，`src/sim_round.rs` 唯一生产调用点）；`trajectory_csv_text`（`:264-289`）按 `rows × 96` 预留一整块 String 后再 `write_all`。实测口径：3600 s ≈ 1.73 M 行 × 40 B ≈ 70 MB 样本 + 166 MB 预留 String（实际文本 ~85 MB，预留 2×）。`BTreeMap` 已按 id 排序 ⇒ 流式写出零风险 |
| R6 | `num_param` 放行非有限值污染场景 | **部分成立**。(i) 协议层其实不可达非有限值：JSON 无法携带 Infinity，`serde_json::json!` 把 `f64::INFINITY` 落成 `null` ⇒ `as_f64()` → `None`，测试 `other_numeric_entries_do_not_truncate` 因**理由错误**而通过（它注释声称 `num_param` 过滤 `is_finite`，实际 `src/vehicle_api.rs:175-180` 没有该过滤；`num_param` 自己的注释说非有限值是有意对齐原版 `Float.parseFloat`）。(ii) `1e308`（合法 JSON 有限数）能进 `maxSpeed`/`speed`，会与 `people_api`/`obstacle_api` 的 `finite_f32_param` 口径不一致，且是否与原版 `Float.parseFloat("1e308")=Infinity` 一致需在线探针裁决 |

**选择 R5（T-1292）**：唯一既成立、又不触碰 parity 语义与既有测试契约的一项。动作限于「导出改流式」：`BTreeMap` 现成的 id 顺序可直接逐车写文件，`trajectory_csv_text` 保留为测试/内部对照（改为复用同一写出函数防漂移）；`(b)` 无上界本身与原版同构且 §2.0.1 明确不设仿真时长上限，单列为契约问题。

## 6. 不做

1. 不追「仿真核自 T-1044 退化」：同机 A/B 1.008× 证伪。
2. 不再压仿真核：e2e 墙钟被 Python 侧锁死，核侧 5 项合计只占 `traj_diag` 10–18%。
3. 不给 `vehicles`/`LaneIndex` 换自定义哈希表（仓库已实测零收益并回滚）。
4. 不换 `powf`/`sqrt` 近似（破 G1 数值口径）。

## 7. 复现命令

```powershell
# 基线 G1 与墙钟
.\target\release\traj_diag.exe runs\highM_decoded.xml 3700 $env:TEMP\g1.csv
sha256sum $env:TEMP\g1.csv                       # 447232a8…920eab / 89,437,420 B

# 分段
$env:LIIKESIM_PROFILE='1'; .\target\release\traj_diag.exe runs\highM_decoded.xml 3700 $env:TEMP\p.csv

# 可靠性三个探针（对 networks/highM.xml 解码后只改一个属性再 base64 回写）
.\target\release\sim_diag.exe <endTime="inf" 的探针文件>        # 期望：挂死，timeout 124
.\target\release\sim_diag.exe <laneNum="-1" 的探针文件>         # 期望：panic capacity overflow，exit 101
.\target\release\sim_diag.exe <laneNum="abc" 的探针文件>        # 期望：路段静默消失，仅下游连接器告警

# 测试与耗时
python -m pytest tests -q --durations=10
python -m pytest tests/test_experiment_observer.py -q --durations=10
```
