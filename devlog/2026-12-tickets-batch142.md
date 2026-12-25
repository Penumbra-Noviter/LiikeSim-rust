# TO-TICKETS 归档：批次 142（完整节原文）

> 2026-12-20 批次 148 收尾滚动：完整节保留最近 6 批（148..143），批次 142 整段搬移至此（非删除）。

### 批次 142（2026-12-19）——架构审查 C3 消费：投影 DTO ↔ 源类型字段集绑定（1 票，来源 = 架构审查报告 `D:\tmp\architecture-review-20261219-1415.html`）

| 编号 | 标题 | commit | 结果 |
|---|---|---|---|
| T-142A | 静态投影 DTO ↔ 源类型字段集绑定（声明表 + 源码扫描测试） | c071b4e | `sim/view.rs` 测试段新增 `SOURCE_FIELD_BINDINGS`（8 条 `projected`/`ignored`/`derived`：Road/LaneInfo/Connector/Node/Rsu/VehicleType/CapturePointSpec/SignalPhase）+ `view_dto_field_sets_are_bound_to_network_sources`（`include_str!` 扫 `network.rs` 与 view 生产段字段集，两侧并集双向精确相等；缺/多/重复皆红点名）+ `pub_struct_fields`/`view_production_lines`（行对切生产段，避开 `:45` 的 `#[cfg(test)] use`）；生产段零改动；4 条定向变异全杀；tests 833→834；G1 逐字节 |