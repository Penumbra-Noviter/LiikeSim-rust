# TECH_DEBT 归档：复核关闭表滚动移出行 + 处置记录旧节（2026-12-20 批次 147 收尾）

> 本仓 `TECH_DEBT.md` 不被 git 跟踪，滚动删除会永久丢失，故移出内容原样搬移至此。
>
> 1. 复核关闭表保持 60 行上限，移出最旧 5 行（TD-156 / TD-158 / TD-159 / TD-160 / TD-161）；
> 2. 处置记录保留最近 2 节，移出 2026-12-19（批次 143）节。

## 复核关闭表滚动移出行（5 行）

| 编号 | 条目 | 关闭理由（可 `git grep` 复核的事实） | 日期 |
|---|---|---|---|
| TD-161 | 需求/投放子系统无模块接口：规划/λ 取整/栈顺延/准入/id/RNG 顺序散在 `sim.rs` 约 476 行 | **已消费（批次 110 T-110A）**：新建 `src/sim/demand.rs`（`sim` 的后代模块）承接 `PlannedVehicle` / `DemandSource`（含独立随机源）/ `demand_lambda` / `build_demand` / `pick_vehicle_type` + `impl Simulator` 的 `rebuild_demands` / `activate_vehicles(_stacked)` / `try_spawn(_planned)` / `commit_natural_spawn`；调用点零改名；搬移 414/414 由 `--color-moved=blocks` 判定；RNG 消费次序与算术表达式逐字保持（G1 逐字节）。**入口占位 `entry_clear` 与初速 `safe_init_speed` 按边界留在 `sim.rs`**。**残留多车型抽样零覆盖已转 TD-170**。详见 `DEV_LOG.md`〈批次 110〉 | 2026-12-16 |
| TD-160 | 换道安全间距 `is_safe_for_target` 的 maxDecel 取源与源码不符（leader-only 用前车 decel、follower-only 用本车 decel、both leader 支用前车 decel） | **已消费（批次 108 T-108A）**：按 `LC2013ModelImpl.java:666/671/677/680` 改为「减速主体」取源（leader-only ego / follower-only follower / both leader 支 ego、follower 支 follower）；新增异构 `maxDecel` 测试（9.0 vs 1.0 夹逼 + 反转，阈值 19.1 vs 19.9，修复前红→后绿）；默认路网全车型 9.0 ⇒ G1 逐字节不变、7 项 6/7 不变；详见 `DEV_LOG.md`〈批次 108〉 | 2026-12-15 |
| TD-159 | T-105 期末四轴 3 条 Nit（server.rs 日志重复 / SPEC 测试表述 / SPEC seam 表述） | **已消费（批次 107 T-107D）**：`server.rs` 两对重复日志抽私有 helper（生产探针复核超长/超时/非法 UTF-8/空行/10.01s 恢复，日志逐字一致）；删无调用方 `parse_port` 与未用 `HashMap`；`.scratch/t105-input-server-hardening/SPEC.md` 与 `issues/T-105B.md` 改为实际 `accept_loop_with` 泛型 seam + test-only `accept_loop_with_limits`，并注明非法 UTF-8/空行由生产探针验证、无既有单测；详见 `DEV_LOG.md`〈批次 107〉 | 2026-12-15 |
| TD-158 | simplify-codebase 清熵（无具名对象） | **已消费（批次 107 T-107C/T-107D）**：Broad Survey 覆盖 9 域并产出 proof record（`.scratch/b107-td156-159/simplify-survey.md`）；采纳 S1（3 处 `SimConfig::from_lookup` 绕 seam 的 `std::env::var` → `env_flag`，接线测试 14→17 且改动前红）、S2（删无调用方 `server::parse_port`）、S3（未用 import/常量清理，warning 16→11）；R1–R5 拒绝并附理由；新发现 `is_safe_for_target` decel 取源 bug 入候选 TD-160；详见 `DEV_LOG.md`〈批次 107〉 | 2026-12-15 |
| TD-156 | #64 三个默认关开关需合成网 A/B 并隔离 Simulator.rng | **已消费（批次 107 T-107A）**：三开关在合成网 A/B + 受控协议探针均证实绑定（A：关 LC+3 seed 下 road2 成功 +3.4%/重试 −41.5%，但 road5 成功 −17.9%/重试 +365%、总注入 −1.6%，下游回压非 RNG 伪影；B：同边车型合并使慢车覆盖整边、投放 −45%；C：length=8 全网近中性，受控 pos=17 探针 OFF 投放 2/ON 0）；**三开关保持默认关**，默认路网绑定 0、G1 不变；订正 `known-differences.md` #64「同边多 carInput」方向；详见 `DEV_LOG.md`〈批次 107〉与 `.scratch/b107-td156-159/evidence/T-107A.md` | 2026-12-15 |

## 处置记录旧节：2026-12-19（批次 143）

### 2026-12-19（批次 143：TD-217 消费 —— `Intersection` 语义读面替代裸 `&BTreeMap` 出口）

**处置总账**：候选区 **2 → 1**（TD-217 立项消费为 T-143A；TD-218 保留）。复核关闭表 +1（TD-217；滚动删最旧 TD-151，保持 60 行）。G1 逐字节 `447232A8…` / 89,437,420 B 不变；warning 0；tests **843**（lib **835** + main 7 + traj 1，自 842 增 1）；`gate.py --full` **13/13 PASS**；`proto_smoke` 211/211；5 语料 5/5；`LS_*` 39；Cargo 零 diff；`api_surface` OK（4 项已声明）；`doc_sync --write` 重算 `src_size` / `test_list`。

| 票 / TD | commit | 结论 |
|---|---|---|
| T-143A / TD-217 | `2222f87` | 删 `phases`/`phase_time`/`phase_light`/`now_light` 4 个 `&BTreeMap` 访问器，换语义读面 `has_phases`/`phase`/`phases_in_order`/`phase_deadlines`/`phase_lights`/`light_at`/`now_lights`；`light_of` 改经 `light_at`；协议 JSON 相位键改用 `phase.no`；`signal_api`/`view`/`sim/tests` 生产+测试 31 处改写；新契约测试 `semantic_readers_keep_phase_and_link_order`；3 条定向变异全杀（27 / 2 / 3 红）；API-SURFACE 4 项已声明 |
