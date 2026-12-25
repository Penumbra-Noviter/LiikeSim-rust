# TO-TICKETS 归档 —— 批次 143（原文搬移）

### 批次 143（2026-12-19）——架构审查 C4 消费：`Intersection` 语义读面替代裸 `&BTreeMap` 出口（1 票，来源 = 架构审查报告 `D:\tmp\architecture-review-20261219-1415.html`）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-143A | `Intersection` 语义读面替代 4 个 `&BTreeMap` 出口 + 全部消费点改写 | 2222f87 | 删 `phases`/`phase_time`/`phase_light`/`now_light` 4 个 `&BTreeMap` 访问器，换语义读面 `has_phases`/`phase`/`phases_in_order`/`phase_deadlines`/`phase_lights`/`light_at`/`now_lights`；`light_of` 改经 `light_at`；协议 JSON 相位键改用 `phase.no`；视图/测试 31 处消费点改写；新增契约测试 `semantic_readers_keep_phase_and_link_order`；API-SURFACE 4 项已声明；3 条定向变异全杀；tests 834→835；G1 逐字节 |