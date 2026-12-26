# DEV_LOG —— liikesim-rs 开发记录

## 批次 266（2026-12-26）—— phaseState 灯色映射单一 owner（`signal` Light）

基线 `11675fe`（立项 T-1078；架构审查 C6 / TD-311）；提交见 `git log --grep T-1078`。

**T-1078 实现**
- `src/signal.rs`：`light_of_char(ch: char) -> Option<Light>` 改 `pub`（函数体逐字不动：R/Y/G → Red/Yellow/Green，其余 → None）；新增 `impl Light { pub fn display_name(self) -> &'static str }`（Red/Yellow/Green → red/yellow/green）+ 中文 `///` 契约文档；`apply_state` 校验与 `phase_light` 构建零改动。
- `src/sim/view.rs`：`LinkLightView.light` 的三臂 match 改为 `light.display_name().to_string()`（输出字符串逐字不变，schema/顺序不变）。
- `gui/src/road_editor.rs`：`phase_state_light(state, link_index) -> Option<&'static str>` 保留签名，改为 `phase_state_light_kind(state, link_index).map(Light::display_name)`；新增 `pub(crate) fn phase_state_light_kind(state, link_index) -> Option<Light>` 委托 `liikesim_rs::signal::light_of_char`（`link_index <= 0`/越界/未识别字符 → None）；`phase_state_preview` 保持升序去重、越界跳过、输出逐字不变（串内未识别字符仍按既有口径列为 `"off"`）。
  - 基线事实校正：CONSENSUS §2/§4 记 `phase_state_light` 对非法字符返回 None，但基线代码实际是 `Some(match ch { … _ => "off" })`（既有测试 `phase_state_preview_maps_sorted_link_index_to_lights` 钉住 `(2, "off")`）。按 D3 把 `phase_state_light` 收敛为 `light_of_char(ch).map(Light::display_name)`（非法字符 → None）后，由 `phase_state_preview` 对串内未识别字符显式保留 `"off"`，使预览/UI 文本与既有测试逐字保持。
- `gui/src/road_editor/ui.rs`：两处 RGB match 合并为唯一 `fn light_color(light: Option<Light>) -> egui::Color32`（Green (70,210,120) / Yellow (240,200,60) / Red (235,80,80) / None → GRAY）；预览列表与灯头表共用该 helper（灯头表 `相位{}:{}` 用 `kind.map(Light::display_name).unwrap_or("off")`，文本与 `"off"`/GRAY 语义逐字不变）。
- **T-1078 测试**（主库 lib 1114 → 1117，+3；GUI 378 → 380，+2）：`signal_light_of_char_maps_rgb_and_rejects_other_chars`（A1）、`light_display_name_is_red_yellow_green`（A2）、`view_light_names_come_from_display_name`（A3，`GYR` 三色全覆 + 逐灯位与 `display_name` 交叉核对）、`gui_phase_state_light_matches_signal_mapping`（A4，G/Y/R/非法/小写、link_index 0/负/`i32::MIN`/越界/`i32::MAX`、空串/宽字符；与 `light_of_char` 一致）、`light_color_maps_all_lights_and_gray_for_none`（A5）；既有 `phase_state_preview_maps_sorted_link_index_to_lights` 与 signal/view 既有测试全绿。
- **T-1078 验证**：`cargo test --release` = lib 1117 + main 7 + traj_diag 1 全绿；`cargo test --manifest-path gui/Cargo.toml --release` = 380 passed；`cargo build --release` 0 warning、GUI 构建仅既有 `SignalTimingRow` 1 条；定向突变 3 条全红并复原（`light_of_char` G→Red：A1/A3/A4 红；`display_name` Yellow→amber：A2/A3/A4 红；GUI `phase_state_light_kind` 绕回本地错误 match：A4 + 既有预览测试红）；`src/sim.rs` 零 diff（SHA256 `58471914…C71A`）；`python scripts/doc_sync.py --check` 通过；`gate.py --full --only g1,corpora` = G1 `447232A8…0EAB` / 89,437,420 B + 语料 7/7；`proto_smoke` 211/211；证据 `.scratch/arch-deepen-20261226/c6/evidence/T-1078.md`。
- **变更量**：实测 `+236/−43`（`-w` 同；机械 15 = `CODE_WIKI.md` +3/−3 与 `wiki/test-list.md` +5/−4 的 `doc_sync --write` 标记；`color-moved=blocks` 搬移 0 ⇒ 人写 `+228/−36 = 264 ≤ 1000`）。超预估：`+228/−36` 实测 vs `+150/−80` 预估（新增 1.52× / 删除 0.45×），原因：5 条新测试（A1–A5 含极值/宽字符/交叉核对约 150 行）占新增大头，生产收敛约 +70/−29；删除侧因 GUI 两处 match 改短后仅 −36。

**收尾验收**（HEAD `d0c4f1a`；证据 `.scratch/arch-deepen-20261226/c6/evidence/`；编排 `.scratch/arch-deepen-20261226/c6/orchestration.md`）
- 期末四轴 review **通过（无需继续修改）**；无 Critical/Recommended；声明偏差核实：基线 `phase_state_light` 未知字符旧为 `Some("off")`（CONSENSUS 事实描述有误），新实现 `None`；`phase_state_preview` 显式保留 `"off"`、越界跳过，`phase_state_preview` 输出/UI 文本/RGB/`unwrap_or("off")` 逐字不变，`phase_state_light` 唯一调用方已补偿 ⇒ 外部行为等价；`apply_state` 状态机零改动。
- 主树全量：`cargo test --release` = lib 1117 + main 7 + traj_diag 1；`cargo test --manifest-path gui/Cargo.toml --release` = 380 passed；GUI release 构建干净（1 条既有 `SignalTimingRow` 提示）；`gui_smoke_check.py` 真实窗口通过（`ok: true`）。
- `python tools/gate.py --full` = **14/14 PASS**（HEAD `d0c4f1a`）：tests 1125（lib 1117 + main 7 + 1）、warnings 0、G1 `447232A8…0EAB` / 89,437,420 B 不变、proto_smoke 211/211、corpora 7/7、LS_* 42、deps 空、api_surface 0、churn 262（HEAD=d0c4f1a）。
- 债务处置：TD-311 消费完毕（T-1078 已入 TO-TICKETS 批次 266 归档；TECH_DEBT 处置记录新增 266 节并滚动 264 节至 `devlog/2026-12-private-history-2.md`）；期末 Architecture 观察（`gui/src/signals.rs::light_color` 仍按 `"red"/"yellow"/"green"` 字面匹配 `LinkLightView.light`，显示名改动会静默落入未知色）记候选 **TD-316**。

## 归档与历史指针

> 2026-12-21 至 2026-12-25 批次 229 的预检召回记要、旧 `## 索引` 表与历史滚动横幅、`## 维护` 各节（2026-12-24 架构审查 / 文档体量整理 / 2026-12-22 期末架构审查 / 2026-12-21 CI 逻辑修复与复核 / 全库检查与大清扫 / 2026-12-19 取消不做 GUI 定位）、以及〈附录：`LS_*` 开关登记历史〉已**逐字迁入** `devlog/2026-12-private-history.md`（原节逐字搬移、编号不变）；批次 231 与其预检召回于批次 232 收尾逐字滚动追加至同卷。
> 2026-12-26 批次 266 收尾滚动：批次 265–232 逐字迁入 `devlog/2026-12-batches265-232.md`（原节逐字搬移、编号不变）。
> 现行区只保留文件头、最新批 266 与其预检记要；历史检索入口 = `devlog/INDEX.md` 与归档卷。
