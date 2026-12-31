//! 编辑器面板与关闭确认窗渲染（T-1005 / TD-284）。
//!
//! 状态归属：本模块只读取/提交命令、绘制 UI；不拥有撤销栈、基线或持久化 payload。
use super::*;
use eframe::egui;
use liikesim_rs::signal::Light;
use std::collections::BTreeMap;

/// 灯色 → 预览文字/灯头表颜色（唯一 RGB 映射；`None` 与未识别灯色一律 GRAY）。
fn light_color(light: Option<Light>) -> egui::Color32 {
    match light {
        Some(Light::Green) => egui::Color32::from_rgb(70, 210, 120),
        Some(Light::Yellow) => egui::Color32::from_rgb(240, 200, 60),
        Some(Light::Red) => egui::Color32::from_rgb(235, 80, 80),
        None => egui::Color32::GRAY,
    }
}

/// 路段宽度在保存时由该路段各车道宽度之和覆盖（`network_edit::update_lane` 同步），
/// 所以表格这一列展示派生值而不是输入框：做成可编辑会让差异预览显示一条永远不落盘的
/// 变更，并在保存后被静默回退。宽度串解析失败时不臆造数值。
fn derived_route_widths(lanes: &[LaneRow]) -> BTreeMap<i32, String> {
    let mut sums: BTreeMap<i32, Option<f64>> = BTreeMap::new();
    for lane in lanes {
        let entry = sums.entry(lane.road_no).or_insert(Some(0.0));
        match lane.width.trim().parse::<f64>() {
            Ok(value) if value.is_finite() => {
                if let Some(sum) = entry.as_mut() {
                    *sum += value;
                }
            }
            _ => *entry = None,
        }
    }
    sums.into_iter()
        .map(|(road_no, sum)| {
            let text = sum
                .map(|value| value.to_string())
                .unwrap_or_else(|| "—".to_string());
            (road_no, text)
        })
        .collect()
}

impl RoadEditor {
    /// 绘制脏关闭确认窗并定案；只返回窗口/面板结果，worker 重载由外层执行。
    pub fn close_modal_ui(&mut self, ctx: &egui::Context) -> Option<EditorCloseOutcome> {
        let intent = self.close_intent?;
        let (mut save_then, mut discard, mut cancel) = (false, false, false);
        egui::Window::new("未保存的路网编辑")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(match intent {
                    EditorCloseIntent::HidePanel => "路网编辑有未保存的修改，收起面板前要保存吗？",
                    EditorCloseIntent::ExitApp => "路网编辑有未保存的修改，退出前要保存吗？",
                });
                ui.horizontal(|ui| {
                    save_then |= ui.button("保存并继续").clicked();
                    discard |= ui.button("放弃修改").clicked();
                    cancel |= ui.button("取消").clicked();
                });
            });
        if cancel {
            self.resolve_close(EditorCloseChoice::Cancel);
            None
        } else if save_then {
            self.resolve_close(EditorCloseChoice::Save)
        } else if discard {
            self.resolve_close(EditorCloseChoice::Discard)
        } else {
            None
        }
    }

    /// 绘制面板；返回需由外层执行的动作。
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<RoadEditorAction> {
        let modal_open = self.save_preview.is_some()
            || self.pending_discard.is_some()
            || self.pending_route_delete.is_some();
        let (shortcut_undo, shortcut_redo, shortcut_save) =
            if modal_open || self.session.is_none() {
                (false, false, false)
            } else {
                ui.input_mut(|i| {
                    let undo = i.consume_shortcut(&egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Z,
                    ));
                    let redo = i.consume_shortcut(&egui::KeyboardShortcut::new(
                        egui::Modifiers {
                            shift: true,
                            ..egui::Modifiers::COMMAND
                        },
                        egui::Key::Z,
                    )) || i.consume_shortcut(&egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::Y,
                    ));
                    let save = i.consume_shortcut(&egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        egui::Key::S,
                    ));
                    (undo, redo, save)
                })
            };
        let mut action = None;
        if shortcut_undo {
            action = self.apply_command(EditorCommand::Undo).action;
        } else if shortcut_redo {
            action = self.apply_command(EditorCommand::Redo).action;
        } else if shortcut_save {
            let _ = self.apply_command(EditorCommand::RequestSavePreview);
        }

        ui.horizontal(|ui| {
            ui.heading("路网编辑");
            if let Some(s) = &self.session {
                let path = s.path.display().to_string();
                ui.label(path);
                if s.dirty() {
                    ui.colored_label(egui::Color32::YELLOW, "● 未保存");
                }
            }
        });
        if let Some(msg) = &self.message {
            ui.colored_label(egui::Color32::LIGHT_GREEN, msg);
        }
        if let Some(err) = &self.error {
            ui.colored_label(egui::Color32::LIGHT_RED, err);
        }
        ui.separator();

        let mut want_save = false;
        let mut want_save_as = false;
        let mut want_reload = false;
        let mut want_undo = false;
        let mut want_redo = false;
        let mut table_flags = TableUiFlags::default();
        let mut recent_click: Option<PathBuf> = None;
        let mut want_add_rsu = false;
        let mut want_update_rsu = false;
        let mut want_remove_rsu = false;
        let mut want_add_trunk_line = false;
        let mut want_update_trunk_line = false;
        let mut want_remove_trunk_line = false;
        let mut want_import_signal_timing_xml = false;
        let mut want_export_signal_timing_xml = false;
        let mut want_add_car_route = false;
        let mut car_route_action: Option<(usize, bool)> = None;
        let mut want_add_static_car_route: Option<usize> = None;
        let mut static_car_route_action: Option<(usize, usize, bool)> = None;
        let mut draft_table_changed = false;
        let mut emergency_toggle: Option<usize> = None;
        let mut lane_num_action: Option<(i32, i32)> = None;
        let mut connector_select: Option<usize> = None;
        let mut want_add_connector = false;
        let mut want_remove_connector = false;
        let mut want_rebuild_connectors = false;
        let mut want_generate_node_connectors = false;
        let mut want_add_route = false;
        let mut route_delete_request: Option<i32> = None;
        let mut geometry_error: Option<String> = None;
        let can_undo = self.can_undo();
        let can_redo = self.can_redo();
        let mut canvas_route_add = self.canvas_route_add_enabled();
        let mut canvas_route_add_changed = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!modal_open && can_undo, egui::Button::new("撤销"))
                .on_hover_text("Ctrl+Z")
                .clicked()
            {
                want_undo = true;
            }
            if ui
                .add_enabled(!modal_open && can_redo, egui::Button::new("重做"))
                .on_hover_text("Ctrl+Y / Ctrl+Shift+Z")
                .clicked()
            {
                want_redo = true;
            }
            if ui
                .add_enabled(!modal_open, egui::Button::new("保存"))
                .on_hover_text("Ctrl+S：先预览差异再写盘")
                .clicked()
            {
                want_save = true;
            }
            ui.label("另存为：");
            // 预览打开时冻结路径输入：确认用的是请求瞬间记下的目标，输入框若仍可编辑
            // 就会出现「框里写 B、实际写 A」且保存后被静默改回 A。
            ui.add_enabled(
                !modal_open,
                egui::TextEdit::singleline(&mut self.save_as).desired_width(260.0),
            );
            if ui
                .add_enabled(!modal_open, egui::Button::new("另存为"))
                .clicked()
            {
                want_save_as = true;
            }
            if ui
                .add_enabled(!modal_open, egui::Button::new("重新载入"))
                .clicked()
            {
                want_reload = true;
            }
        });
        ui.small(SAVE_CANONICAL_REWRITE_NOTICE);
        if !self.recent.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.small("最近编辑：");
                for item in self.recent.clone() {
                    if ui.small_button(&item).clicked() {
                        recent_click = Some(PathBuf::from(item));
                    }
                }
            });
        }
        if let Some(path) = recent_click {
            let outcome = self.apply_command(EditorCommand::RequestOpenRecent(path));
            if let Some(next) = outcome.action {
                action = Some(next);
            }
        }

        if self.session.is_none() {
            ui.label("尚未打开路网。请先使用顶栏「打开路网…」，再点「路网编辑」。");
            if want_reload {
                self.reload().ok();
            }
            return action;
        }

        self.begin_frame();
        // 直接改草稿字段（egui 控件，不经命令）的变更由本地标记汇总后一次性通知 seam。
        let mut draft_mutated = false;
        {
            let session = self.session.as_mut().expect("checked above");
            ui.separator();
            ui.label("路段（路由）");
            ui.small("路段宽度 = 该路段各车道宽度之和（保存时按车道同步）；车道数用「＋/－」外侧增减");
            ui.horizontal_wrapped(|ui| {
                if ui
                    .checkbox(&mut canvas_route_add, "画布新增路段（右键两点）")
                    .changed()
                {
                    canvas_route_add_changed = true;
                }
                ui.small(if canvas_route_add {
                    "右键画布记录起点，再右键终点提交两点路段；优先于画布选线/标记删除/新增 RSU"
                } else {
                    "画布新增路段未启用"
                });
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut session.lane_mode_inner, "内侧调整（laneNo 1 侧）");
                ui.small(if session.lane_mode_inner {
                    "＋/－ 在 laneNo 1 侧插入/删除，既有车道号与连接器车道号整体平移；该路段有 rd/ramp 引用时拒绝"
                } else {
                    "＋/－ 在尾部追加/裁减；裁减时删除引用被裁车道的普通连接器"
                });
            });
            let width_sums = derived_route_widths(&session.lanes);
            egui::ScrollArea::vertical()
                .id_salt("road_editor_routes")
                .max_height(150.0)
                .show(ui, |ui| {
                    egui::Grid::new("road_editor_routes_grid")
                        .striped(true)
                        .show(ui, |ui| {
                            for h in ["路段号", "名称", "描述", "通行能力", "宽度", "等级", "typeId", "上游节点", "下游节点", "车道数", "操作"] {
                                ui.label(h);
                            }
                            ui.end_row();
                            for row in &mut session.routes {
                                ui.label(row.road_no.to_string());
                                for field in [&mut row.name, &mut row.desp, &mut row.capacity] {
                                    let r = ui.add(
                                        egui::TextEdit::singleline(field).desired_width(58.0),
                                    );
                                    if r.changed() {
                                        session.draft_dirty = true;
                                        draft_mutated = true;
                                    }
                                }
                                let derived = width_sums
                                    .get(&row.road_no)
                                    .cloned()
                                    .unwrap_or_else(|| "—".to_string());
                                ui.label(derived).on_hover_text(
                                    "由该路段各车道宽度之和派生；要改宽度请改车道宽度",
                                );
                                for field in [
                                    &mut row.road_level,
                                    &mut row.type_id,
                                    &mut row.up_node_id,
                                    &mut row.down_node_id,
                                ] {
                                    let r = ui.add(
                                        egui::TextEdit::singleline(field).desired_width(58.0),
                                    );
                                    if r.changed() {
                                        session.draft_dirty = true;
                                        draft_mutated = true;
                                    }
                                }
                                let road_no = row.road_no;
                                let lanes = row.lane_num.clone();
                                ui.horizontal(|ui| {
                                    ui.label(lanes);
                                    if ui.small_button("＋").on_hover_text("尾部追加一条默认车道").clicked() {
                                        lane_num_action = Some((road_no, 1));
                                    }
                                    if ui.small_button("－").on_hover_text("裁减尾部车道；仍被连接器引用时拒绝").clicked() {
                                        lane_num_action = Some((road_no, -1));
                                    }
                                    if ui.small_button("删除").on_hover_text("默认阻断；有引用时弹出级联确认").clicked() {
                                        route_delete_request = Some(road_no);
                                    }
                                });
                                ui.end_row();
                            }
                        });
                });

            ui.separator();
            ui.label("路段几何（控制点）");
            let mut geom_changed = false;
            let mut insert_after: Option<usize> = None;
            let mut remove_at: Option<usize> = None;
            ui.horizontal(|ui| {
                ui.label("选中路段：");
                let selected_text = session
                    .selected_route
                    .map(|n| format!("路段 {n}"))
                    .unwrap_or_else(|| "（无）".into());
                egui::ComboBox::from_id_salt("road_editor_route_select")
                    .selected_text(selected_text)
                    .show_ui(ui, |ui| {
                        for row in &session.routes {
                            if !route_matches_query(row, &session.route_search) {
                                continue;
                            }
                            ui.selectable_value(
                                &mut session.selected_route,
                                Some(row.road_no),
                                format!("路段 {}", row.road_no),
                            );
                        }
                    });
                ui.label("搜索：");
                ui.add(
                    egui::TextEdit::singleline(&mut session.route_search)
                        .id(egui::Id::unique("road_editor_route_search"))
                        .desired_width(90.0)
                        .hint_text("编号/名称"),
                );
                ui.checkbox(&mut session.geometry_snap, "吸附控制点");
                ui.checkbox(&mut session.geometry_edit, "地图拖拽控制点");
            });
            if session.geometry_edit {
                ui.small("在地图拖动圆点，或在下方编辑/增删；保存后写回 geom 与 length");
            }
            if let Some(idx) = session.selected_route_index() {
                let row = &mut session.routes[idx];
                ui.label(format!(
                    "控制点 {} 个，折线长 {:.2} m",
                    row.geom.len(),
                    geom_polyline_len(&row.geom)
                ));
                let point_count = row.geom.len();
                egui::ScrollArea::vertical()
                    .id_salt("road_editor_geom")
                    .max_height(140.0)
                    .show(ui, |ui| {
                        for (i, p) in row.geom.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(format!("#{}", i + 1));
                                for (value, prefix) in [
                                    (&mut p.x, "x "),
                                    (&mut p.y, "y "),
                                    (&mut p.z, "z "),
                                ] {
                                    geom_changed |= ui
                                        .add(
                                            egui::DragValue::new(value)
                                                .speed(0.5)
                                                .prefix(prefix),
                                        )
                                        .changed();
                                }
                                if ui
                                    .small_button("＋")
                                    .on_hover_text("在后一点取中点插入；末点则延长 10m")
                                    .clicked()
                                {
                                    insert_after = Some(i);
                                }
                                if ui
                                    .add_enabled(point_count > 2, egui::Button::new("－"))
                                    .clicked()
                                {
                                    remove_at = Some(i);
                                }
                            });
                        }
                    });
            }
            if geom_changed {
                if let Some(idx) = session.selected_route_index() {
                    session.mark_geometry_dirty(idx);
                    draft_mutated = true;
                }
            }
            if let Some(i) = insert_after {
                session.insert_geometry_after(i);
                draft_mutated = true;
            }
            if let Some(i) = remove_at {
                match session.remove_geometry_at(i) {
                    Ok(()) => draft_mutated = true,
                    Err(e) => geometry_error = Some(e),
                }
            }

            ui.separator();
            ui.label("节点（x/y/z 元数据）");
            let mut node_edit = session.node_edit;
            if ui
                .checkbox(&mut node_edit, "地图拖拽节点（联动路段端点与 length）")
                .changed()
            {
                session.node_edit = node_edit;
            }
            ui.small("表格只改 XML 坐标；画布拖拽节点时按 up/downNodeId 联动路段首末点，z 不跟随；整次拖拽一步撤销");
            egui::ScrollArea::vertical()
                .id_salt("road_editor_nodes")
                .max_height(140.0)
                .show(ui, |ui| {
                    egui::Grid::new("road_editor_nodes_grid")
                        .striped(true)
                        .show(ui, |ui| {
                            for h in ["节点号", "x", "y", "z"] {
                                ui.label(h);
                            }
                            ui.end_row();
                            for row in session.nodes.iter_mut() {
                                ui.label(row.num.to_string());
                                for field in [&mut row.x, &mut row.y, &mut row.z] {
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(field).desired_width(80.0),
                                        )
                                        .changed()
                                    {
                                        session.draft_dirty = true;
                                        draft_mutated = true;
                                    }
                                }
                                ui.end_row();
                            }
                        });
                });

            ui.separator();
            ui.label("车道");
            // 这两个属性原版与本实现都不消费（只原样保存），界面必须说出来，
            // 否则用户改完保存、仿真无反应，会以为是自己填错了。
            ui.small(
                "「允许 / 限行」只按原样写入 XML：原版与本实现的仿真都不消费这两个属性（限行车型只来自收费站逻辑与 setLaneVehicleTypeRestriction 命令）。",
            );
            egui::ScrollArea::vertical()
                .id_salt("road_editor_lanes")
                .max_height(210.0)
                .show(ui, |ui| {
                    egui::Grid::new("road_editor_lanes_grid")
                        .striped(true)
                        .show(ui, |ui| {
                            for h in [
                                "路段", "车道", "限速", "宽度", "加速", "允许", "限行",
                                "左换道", "右换道", "节点", "方向", "功能", "应急",
                            ] {
                                ui.label(h);
                            }
                            ui.end_row();
                            for (idx, row) in session.lanes.iter_mut().enumerate() {
                                ui.label(format!("{}:{}", row.road_no, row.lane_no));
                                let mut changed = false;
                                for field in [&mut row.speed, &mut row.width] {
                                    changed |= ui
                                        .add(egui::TextEdit::singleline(field).desired_width(48.0))
                                        .changed();
                                }
                                changed |= ui.checkbox(&mut row.acceleration, "").changed();
                                for field in [
                                    &mut row.allow,
                                    &mut row.disallow,
                                    &mut row.change_left,
                                    &mut row.change_right,
                                    &mut row.node_id,
                                    &mut row.direction,
                                    &mut row.la_function,
                                ] {
                                    changed |= ui
                                        .add(egui::TextEdit::singleline(field).desired_width(48.0))
                                        .changed();
                                }
                                if changed {
                                    session.draft_dirty = true;
                                    draft_mutated = true;
                                }
                                if ui.checkbox(&mut row.emergency, "").changed() {
                                    emergency_toggle = Some(idx);
                                }
                                ui.end_row();
                            }
                        });
                });

            ui.separator();
            ui.label("连接器（普通 connector）");
            ui.small("shape/length 由几何重建；rdConnector / rampConnector 只保留不重建");
            let connector_rows: Vec<(String, i32, i32, f64, String)> = session
                .model
                .connectors()
                .iter()
                .map(|conn| {
                    (
                        format!(
                            "{}:{} → {}:{}",
                            conn.from_edge, conn.from_lane, conn.to_edge, conn.to_lane
                        ),
                        conn.node_id,
                        conn.link_index,
                        conn.length,
                        shape_brief(&conn.shape),
                    )
                })
                .collect();
            let selected_connector = session.selected_connector;
            egui::ScrollArea::vertical()
                .id_salt("road_editor_connectors")
                .max_height(150.0)
                .show(ui, |ui| {
                    egui::Grid::new("road_editor_connectors_grid")
                        .striped(true)
                        .show(ui, |ui| {
                            for h in [
                                "",
                                "fromEdge:fromLane → toEdge:toLane",
                                "nodeId",
                                "linkIndex",
                                "length",
                                "shape",
                            ] {
                                ui.label(h);
                            }
                            ui.end_row();
                            for (index, (route, node_id, link_index, length, shape)) in
                                connector_rows.iter().enumerate()
                            {
                                if ui
                                    .selectable_label(
                                        selected_connector == Some(index),
                                        format!("#{}", index + 1),
                                    )
                                    .clicked()
                                {
                                    connector_select = Some(index);
                                }
                                ui.label(route);
                                ui.label(node_id.to_string());
                                ui.label(link_index.to_string());
                                ui.label(format!("{length:.2}"));
                                ui.small(shape);
                                ui.end_row();
                            }
                        });
                });
            ui.horizontal(|ui| {
                ui.label("新增：");
                for i in 0..4 {
                    let field = &mut session.new_connector[i];
                    if ui
                        .add(egui::TextEdit::singleline(field).desired_width(40.0))
                        .changed()
                    {
                        session.draft_dirty = true;
                        draft_mutated = true;
                    }
                }
                ui.small("顺序：起点路段 / 起点车道 / 终点路段 / 终点车道");
                if ui.button("新增连接器").clicked() {
                    want_add_connector = true;
                }
                if ui
                    .add_enabled(session.selected_connector.is_some(), egui::Button::new("删除选中"))
                    .clicked()
                {
                    want_remove_connector = true;
                }
                if ui
                    .add_enabled(
                        session.selected_connector.is_some(),
                        egui::Button::new("生成节点缺失连接器"),
                    )
                    .on_hover_text("按选中连接器的 nodeId：入路段全车道 → 出路段全车道，跳过已有/自连；原子生成")
                    .clicked()
                {
                    want_generate_node_connectors = true;
                }
                if ui.button("重建 shape/length").clicked() {
                    want_rebuild_connectors = true;
                }
                if !session.signal_timings.is_empty() {
                    ui.separator();
                    ui.label("PhaseState 灯头预览（只读：linkIndex → 字符；不改模型/信号）");
                    for timing in &session.signal_timings {
                        let lights = crate::road_editor::phase_state_preview(&session.model, timing);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("节点{} 相位{}", timing.node_id, timing.phase_no));
                            if lights.is_empty() {
                                ui.small("无同节点连接器或无对应字符");
                            }
                            for (link, color) in lights {
                                let kind = crate::road_editor::phase_state_light_kind(
                                    &timing.phase_state,
                                    link,
                                );
                                ui.colored_label(light_color(kind), format!("L{link}:{color}"));
                            }
                        });
                    }
                }
                if !session.model.connectors().is_empty() && !session.signal_timings.is_empty() {
                    ui.separator();
                    egui::CollapsingHeader::new("信号灯头表（派生只读，不写 XML）")
                        .id_salt("road_editor_signal_heads")
                        .default_open(false)
                        .show(ui, |ui| {
                            for conn in session.model.connectors() {
                                if conn.node_id <= 0 || conn.link_index <= 0 {
                                    continue;
                                }
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(format!(
                                        "节点{} L{}: {}:{}→{}:{}",
                                        conn.node_id,
                                        conn.link_index,
                                        conn.from_edge,
                                        conn.from_lane,
                                        conn.to_edge,
                                        conn.to_lane
                                    ));
                                    let mut shown = false;
                                    for timing in &session.signal_timings {
                                        let Ok(node_id) = timing.node_id.trim().parse::<i32>() else {
                                            continue;
                                        };
                                        if node_id != conn.node_id {
                                            continue;
                                        }
                                        let kind = crate::road_editor::phase_state_light_kind(
                                            &timing.phase_state,
                                            conn.link_index,
                                        );
                                        ui.colored_label(
                                            light_color(kind),
                                            format!(
                                                "相位{}:{}",
                                                timing.phase_no,
                                                kind.map(Light::display_name).unwrap_or("off")
                                            ),
                                        );
                                        shown = true;
                                    }
                                    if !shown {
                                        ui.small("无同节点相位");
                                    }
                                });
                            }
                        });
                }
            });

            session.ui_nmv(ui, &mut table_flags, &mut draft_table_changed);

            ui.separator();
            session.ui_car_inputs(ui, &mut table_flags, &mut draft_table_changed);

            session.ui_capture_points(ui, &mut table_flags, &mut draft_table_changed);

            egui::CollapsingHeader::new("RSU（rsus）")
                .id_salt("road_editor_rsu")
                .default_open(false)
                .show(ui, |ui| {
                    ui.small("字段：名称 / 编号 / x / y / 半径 / 路段 / 启用（只编辑第一条 <rsu>，未知属性保留）");
                    let mut rsu_add = session.canvas_rsu_add;
                    let mut rsu_add_changed = false;
                    ui.horizontal_wrapped(|ui| {
                        if ui.checkbox(&mut rsu_add, "画布右键新增 RSU").changed() {
                            rsu_add_changed = true;
                        }
                        ui.small(if rsu_add {
                            "画布右键空白/路段：在落点新增主 RSU（已有主 RSU 时提示）"
                        } else {
                            "画布新增 RSU 未启用"
                        });
                    });
                    if rsu_add_changed {
                        session.canvas_rsu_add = rsu_add;
                    }
                    if let Some(row) = session.rsu.as_mut() {
                        ui.horizontal_wrapped(|ui| {
                            for (field_idx, (val, w)) in [
                                (&mut row.name, 110.0),
                                (&mut row.rsu_no, 40.0),
                                (&mut row.x, 80.0),
                                (&mut row.y, 80.0),
                                (&mut row.radius, 60.0),
                                (&mut row.road_no, 40.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique(("road_editor_rsu", 0usize, field_idx)))
                                            .desired_width(w),
                                    )
                                    .changed()
                                {
                                    draft_table_changed = true;
                                }
                            }
                            if ui.checkbox(&mut row.enabled, "启用").changed() {
                                draft_table_changed = true;
                            }
                            if ui.button("应用").clicked() {
                                want_update_rsu = true;
                            }
                            if ui.button("删除").clicked() {
                                want_remove_rsu = true;
                            }
                        });
                    } else {
                        ui.label("当前路网没有 RSU。");
                        ui.horizontal_wrapped(|ui| {
                            ui.label("新增：");
                            let row = &mut session.new_rsu;
                            for (field_idx, (val, w)) in [
                                (&mut row.name, 110.0),
                                (&mut row.rsu_no, 40.0),
                                (&mut row.x, 80.0),
                                (&mut row.y, 80.0),
                                (&mut row.radius, 60.0),
                                (&mut row.road_no, 40.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique(("road_editor_rsu_new", field_idx)))
                                            .desired_width(w),
                                    )
                                    .changed()
                                {
                                    draft_table_changed = true;
                                }
                            }
                            if ui.checkbox(&mut row.enabled, "启用").changed() {
                                draft_table_changed = true;
                            }
                            if ui.button("新增").clicked() {
                                want_add_rsu = true;
                            }
                        });
                    }
                });

            session.ui_greenbelts(ui, &mut table_flags, &mut draft_table_changed);

            session.ui_transects(ui, &mut table_flags, &mut draft_table_changed);

            session.ui_queue_counters(ui, &mut table_flags, &mut draft_table_changed);

            session.ui_expected_speeds(ui, &mut table_flags, &mut draft_table_changed);

            session.ui_ped_areas(ui, &mut table_flags, &mut draft_table_changed);

            session.ui_ped_inputs(ui, &mut table_flags, &mut draft_table_changed);

            session.ui_zebra(ui, &mut table_flags, &mut draft_table_changed);

            egui::CollapsingHeader::new("干线（trunkLine）")
                .id_salt("road_editor_trunk_line")
                .default_open(false)
                .show(ui, |ui| {
                    ui.small("字段：编号 / 名称 / 最大里程桩 / 最小里程桩 / 最大路段 / 最小路段（直接挂在 <root> 下，只改已知属性，未知 XML 保留）");
                    if let Some(row) = session.trunk_line.as_mut() {
                        ui.horizontal_wrapped(|ui| {
                            for (field_idx, (val, w)) in [
                                (&mut row.trunk_no, 40.0),
                                (&mut row.trunk_name, 110.0),
                                (&mut row.max_edge_clo, 50.0),
                                (&mut row.min_edge_clo, 50.0),
                                (&mut row.max_edge_id, 50.0),
                                (&mut row.min_edge_id, 50.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique((
                                                "road_editor_trunk_line",
                                                0usize,
                                                field_idx,
                                            )))
                                            .desired_width(w),
                                    )
                                    .changed()
                                {
                                    draft_table_changed = true;
                                }
                            }
                            if ui.button("应用").clicked() {
                                want_update_trunk_line = true;
                            }
                            if ui.button("删除").clicked() {
                                want_remove_trunk_line = true;
                            }
                        });
                    } else {
                        ui.label("当前路网没有 trunkLine。");
                        ui.horizontal_wrapped(|ui| {
                            ui.label("新增：");
                            let row = &mut session.new_trunk_line;
                            for (field_idx, (val, w)) in [
                                (&mut row.trunk_no, 40.0),
                                (&mut row.trunk_name, 110.0),
                                (&mut row.max_edge_clo, 50.0),
                                (&mut row.min_edge_clo, 50.0),
                                (&mut row.max_edge_id, 50.0),
                                (&mut row.min_edge_id, 50.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique((
                                                "road_editor_trunk_line_new",
                                                field_idx,
                                            )))
                                            .desired_width(w),
                                    )
                                    .changed()
                                {
                                    draft_table_changed = true;
                                }
                            }
                            if ui.button("新增").clicked() {
                                want_add_trunk_line = true;
                            }
                        });
                    }
                });

            session.ui_drone_routes(ui, &mut table_flags, &mut draft_table_changed);

            egui::CollapsingHeader::new("信号配时（signalTimings）")
                .id_salt("road_editor_signal_timings")
                .default_open(false)
                .show(ui, |ui| {
                    ui.small("字段：节点 / 相位 / 名称 / 状态 / 行人状态 / 下一相位 / 时长 / 相位差（只改静态 XML，不改运行期信号）");
                    ui.horizontal_wrapped(|ui| {
                        ui.label("配时 XML：");
                        ui.add(
                            egui::TextEdit::singleline(&mut session.signal_timing_io_path)
                                .hint_text("导入/导出 .xml 文件路径")
                                .desired_width(280.0),
                        );
                        if ui.button("导入配时 XML").clicked() {
                            want_import_signal_timing_xml = true;
                        }
                        if ui.button("导出配时 XML").clicked() {
                            want_export_signal_timing_xml = true;
                        }
                    });
                    session.ui_signal_timing_rows(ui, &mut table_flags, &mut draft_table_changed);
                });

            egui::CollapsingHeader::new("车辆路径（carRoutes）")
                .id_salt("road_editor_car_routes")
                .default_open(false)
                .show(ui, |ui| {
                    ui.small("字段：编号 / 名称 / 起点路段 / 起点位置 / 车辆类别 / 全部车型 / 节点（只改已知属性，未知 XML 保留）");
                    let active_parent = session.effective_car_route_pick_parent();
                    let mut pick = session.car_route_pick;
                    let mut pick_changed = false;
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .checkbox(
                                &mut pick,
                                "画布选线（右键路段：起点/终点；双击复位起点）",
                            )
                            .changed()
                        {
                            pick_changed = true;
                        }
                        if pick {
                            let active = if pick_changed { None } else { active_parent };
                            ui.small(match active {
                                Some(no) => format!("终点模式：父路径 {no}（右键追加静态路径）"),
                                None => "起点模式（右键新建车辆路径）".to_string(),
                            });
                        } else {
                            ui.small("画布选线未启用");
                        }
                    });
                    if pick_changed {
                        session.set_car_route_pick(pick);
                    }
                    let mut marker_edit = session.car_route_marker_edit;
                    let mut marker_edit_changed = false;
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .checkbox(&mut marker_edit, "画布编辑标记（拖拽移动 / 右键删除）")
                            .changed()
                        {
                            marker_edit_changed = true;
                        }
                        ui.small(if marker_edit {
                            "拖拽移动标记；标记上右键删除（画布选线开启时右键优先选线）"
                        } else {
                            "画布标记编辑未启用"
                        });
                    });
                    if marker_edit_changed {
                        session.car_route_marker_edit = marker_edit;
                    }
                    for (p_idx, parent) in session.car_routes.iter_mut().enumerate() {
                        let mut remove_parent = false;
                        ui.horizontal_wrapped(|ui| {
                            for (val, w) in [
                                (&mut parent.car_route_no, 34.0),
                                (&mut parent.cr_name, 110.0),
                                (&mut parent.road_no, 40.0),
                                (&mut parent.location, 55.0),
                                (&mut parent.car_class, 80.0),
                                (&mut parent.node_id, 34.0),
                            ] {
                                if ui
                                    .add(egui::TextEdit::singleline(val).desired_width(w))
                                    .changed()
                                {
                                    draft_table_changed = true;
                                }
                            }
                            if ui.checkbox(&mut parent.all_car_type, "全部车型").changed() {
                                draft_table_changed = true;
                            }
                            if ui.button("应用").clicked() {
                                car_route_action = Some((p_idx, false));
                            }
                            if ui.button("删除").clicked() {
                                remove_parent = true;
                            }
                        });
                        if remove_parent {
                            car_route_action = Some((p_idx, true));
                        }
                        let mut volume_total: i64 = 0;
                        let mut volume_invalid = false;
                        for static_row in &parent.statics {
                            match static_row.volume.trim().parse::<i64>() {
                                Ok(volume) => volume_total += volume,
                                Err(_) => volume_invalid = true,
                            }
                        }
                        let volume_hint = if volume_invalid {
                            "，存在非法流量草稿".to_string()
                        } else if volume_total == 100 {
                            String::new()
                        } else {
                            "，原版读取时按 100% 截断；本编辑器保序不截断".to_string()
                        };
                        ui.indent(format!("car_route_statics_{p_idx}"), |ui| {
                            ui.small(format!(
                                "静态车辆路径（父编号 {}；相对流量合计 {}%{}）",
                                parent.car_route_no.trim(),
                                volume_total,
                                volume_hint
                            ));
                            for (s_idx, static_row) in parent.statics.iter_mut().enumerate() {
                                let mut remove_static = false;
                                ui.horizontal_wrapped(|ui| {
                                    for (val, w) in [
                                        (&mut static_row.static_car_route_no, 34.0),
                                        (&mut static_row.scr_name, 100.0),
                                        (&mut static_row.des_road_no, 40.0),
                                        (&mut static_row.location, 55.0),
                                        (&mut static_row.volume, 40.0),
                                        (&mut static_row.node_id, 34.0),
                                    ] {
                                        if ui
                                            .add(egui::TextEdit::singleline(val).desired_width(w))
                                            .changed()
                                        {
                                            draft_table_changed = true;
                                        }
                                    }
                                    ui.label(format!("carRouteNo={}", static_row.car_route_no));
                                    if ui.button("应用").clicked() {
                                        static_car_route_action = Some((p_idx, s_idx, false));
                                    }
                                    if ui.button("删除").clicked() {
                                        remove_static = true;
                                    }
                                });
                                if remove_static {
                                    static_car_route_action = Some((p_idx, s_idx, true));
                                }
                            }
                            ui.horizontal_wrapped(|ui| {
                                ui.label("新增静态：");
                                let row = &mut parent.new_static;
                                for (val, w) in [
                                    (&mut row.static_car_route_no, 34.0),
                                    (&mut row.scr_name, 100.0),
                                    (&mut row.des_road_no, 40.0),
                                    (&mut row.location, 55.0),
                                    (&mut row.volume, 40.0),
                                    (&mut row.node_id, 34.0),
                                ] {
                                    if ui
                                        .add(egui::TextEdit::singleline(val).desired_width(w))
                                        .changed()
                                    {
                                        draft_table_changed = true;
                                    }
                                }
                                if ui.button("新增").clicked() {
                                    want_add_static_car_route = Some(p_idx);
                                }
                            });
                        });
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("新增车辆路径：");
                        let row = &mut session.new_car_route;
                        for (val, w) in [
                            (&mut row.car_route_no, 34.0),
                            (&mut row.cr_name, 110.0),
                            (&mut row.road_no, 40.0),
                            (&mut row.location, 55.0),
                            (&mut row.car_class, 80.0),
                            (&mut row.node_id, 34.0),
                        ] {
                            if ui
                                .add(egui::TextEdit::singleline(val).desired_width(w))
                                .changed()
                            {
                                draft_table_changed = true;
                            }
                        }
                        if ui.checkbox(&mut row.all_car_type, "全部车型").changed() {
                            draft_table_changed = true;
                        }
                        if ui.button("新增").clicked() {
                            want_add_car_route = true;
                        }
                    });
                });
        }

        egui::CollapsingHeader::new("新增路段（拓扑）")
            .id_salt("road_editor_add_route")
            .default_open(false)
            .show(ui, |ui| {
                ui.small("编号/名称/车道数/几何；width 按车道宽度重算，type=1，方向=2，不自动建连接器/节点");
                let form = &mut self.new_route;
                ui.horizontal_wrapped(|ui| {
                    for (label, value, width) in [
                        ("编号", &mut form.road_no, 36.0),
                        ("名称", &mut form.name, 90.0),
                        ("描述", &mut form.desp, 80.0),
                        ("通行能力", &mut form.capacity, 50.0),
                        ("等级", &mut form.road_level, 50.0),
                        ("typeId", &mut form.type_id, 40.0),
                        ("上游节点", &mut form.up_node_id, 40.0),
                        ("下游节点", &mut form.down_node_id, 40.0),
                        ("车道数", &mut form.lane_num, 36.0),
                        ("车道宽度(逗号分隔，空=3.5)", &mut form.lane_widths, 110.0),
                        ("车道速度", &mut form.lane_speed, 45.0),
                        ("几何 [x,y,z;…]", &mut form.geom, 240.0),
                    ] {
                        ui.label(label);
                        ui.add(egui::TextEdit::singleline(value).desired_width(width));
                    }
                    if ui.button("新增路段").clicked() {
                        want_add_route = true;
                    }
                });
            });

        if canvas_route_add_changed {
            self.set_canvas_route_add(canvas_route_add);
        }
        if draft_table_changed {
            if let Some(session) = self.session.as_mut() {
                session.draft_dirty = true;
            }
            draft_mutated = true;
        }
        if draft_mutated {
            self.note_frame_mutation();
        }

        // 按钮动作在借用结束后统一经命令状态机执行。
        if let Some(e) = geometry_error {
            self.error = Some(e);
        }
        if want_undo {
            Self::merge_outcome(
                self.apply_command(EditorCommand::Undo),
                &mut action,
            );
        }
        if want_redo {
            Self::merge_outcome(
                self.apply_command(EditorCommand::Redo),
                &mut action,
            );
        }
        if let Some((road_no, delta)) = lane_num_action {
            Self::merge_outcome(
                self.apply_command(EditorCommand::ChangeLaneNum { road_no, delta }),
                &mut action,
            );
        }
        if let Some(index) = connector_select {
            let _ = self.apply_command(EditorCommand::SelectConnector(index));
        }
        if let Some(road_no) = route_delete_request {
            Self::merge_outcome(
                self.apply_command(EditorCommand::RequestRemoveRoute(road_no)),
                &mut action,
            );
        }
        if want_add_route {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddRoute),
                &mut action,
            );
        }
        if want_add_connector {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddConnector),
                &mut action,
            );
        }
        if want_remove_connector {
            Self::merge_outcome(
                self.apply_command(EditorCommand::RemoveConnector),
                &mut action,
            );
        }
        if want_rebuild_connectors {
            Self::merge_outcome(
                self.apply_command(EditorCommand::RebuildConnectors),
                &mut action,
            );
        }
        if want_generate_node_connectors {
            Self::merge_outcome(
                self.apply_command(EditorCommand::GenerateNodeConnectors),
                &mut action,
            );
        }
        if let Some(idx) = emergency_toggle {
            Self::merge_outcome(
                self.apply_command(EditorCommand::ToggleEmergency(idx)),
                &mut action,
            );
        }
        if want_save {
            let _ = self.apply_command(EditorCommand::RequestSavePreview);
        }
        if want_save_as {
            let target = self.save_as.clone();
            let _ = self.apply_command(EditorCommand::RequestSaveAsPreview(target));
        }
        if want_reload {
            Self::merge_outcome(
                self.apply_command(EditorCommand::RequestReload),
                &mut action,
            );
        }
        self.apply_table_ui_flags(table_flags, &mut action);
        if want_add_rsu {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddRsu),
                &mut action,
            );
        }
        if want_update_rsu {
            Self::merge_outcome(
                self.apply_command(EditorCommand::UpdateRsu),
                &mut action,
            );
        }
        if want_remove_rsu {
            Self::merge_outcome(
                self.apply_command(EditorCommand::RemoveRsu),
                &mut action,
            );
        }
        if want_add_trunk_line {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddTrunkLine),
                &mut action,
            );
        }
        if want_update_trunk_line {
            Self::merge_outcome(
                self.apply_command(EditorCommand::UpdateTrunkLine),
                &mut action,
            );
        }
        if want_remove_trunk_line {
            Self::merge_outcome(
                self.apply_command(EditorCommand::RemoveTrunkLine),
                &mut action,
            );
        }
        if want_import_signal_timing_xml {
            let path = self
                .session
                .as_ref()
                .map(|s| s.signal_timing_io_path.clone())
                .unwrap_or_default();
            Self::merge_outcome(
                self.apply_command(EditorCommand::ImportSignalTimingXml(path)),
                &mut action,
            );
        }
        if want_export_signal_timing_xml {
            let path = self
                .session
                .as_ref()
                .map(|s| s.signal_timing_io_path.clone())
                .unwrap_or_default();
            Self::merge_outcome(
                self.apply_command(EditorCommand::ExportSignalTimingXml(path)),
                &mut action,
            );
        }
        if want_add_car_route {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddCarRoute),
                &mut action,
            );
        }
        if let Some((idx, remove)) = car_route_action {
            let command = if remove {
                EditorCommand::RemoveCarRoute(idx)
            } else {
                EditorCommand::UpdateCarRoute(idx)
            };
            Self::merge_outcome(
                self.apply_command(command),
                &mut action,
            );
        }
        if let Some(parent) = want_add_static_car_route {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddStaticCarRoute(parent)),
                &mut action,
            );
        }
        if let Some((parent, idx, remove)) = static_car_route_action {
            let command = if remove {
                EditorCommand::RemoveStaticCarRoute(parent, idx)
            } else {
                EditorCommand::UpdateStaticCarRoute(parent, idx)
            };
            Self::merge_outcome(
                self.apply_command(command),
                &mut action,
            );
        }

        // 保存前差异预览窗（模态意图：确认才写盘）。
        if let Some(preview) = self.save_preview.clone() {
            let (mut confirm, mut cancel) = (false, false);
            egui::Window::new("保存前差异对比").collapsible(false).resizable(false).show(ui.ctx(), |ui| {
                let title = match &preview.save_as_target {
                    Some(target) => format!("另存为前确认以下差异（目标：{target}）："),
                    None => "保存前确认以下差异：".to_string(),
                };
                ui.label(title);
                ui.small(preview.notice.as_str());
                if preview.lines.is_empty() {
                    ui.label("与已保存版本无差异。");
                } else {
                    egui::ScrollArea::vertical().id_salt("road_editor_diff_scroll").max_height(260.0).show(ui, |ui| {
                        for line in &preview.lines { ui.label(line); }
                    });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    confirm |= ui.button("确认保存").clicked();
                    cancel |= ui.button("取消").clicked();
                });
            });
            if confirm {
                Self::merge_outcome(
                    self.apply_command(EditorCommand::ConfirmSavePreview),
                    &mut action,
                );
            } else if cancel {
                self.save_preview = None;
            }
        }

        // 删除路段级联确认（默认阻断失败后出现）。
        if let Some((road_no, message)) = self.pending_route_delete.clone() {
            let (mut cascade, mut cancel) = (false, false);
            egui::Window::new("删除路段确认")
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.label(format!("路段 {road_no} 仍被引用：{message}"));
                    ui.label("可确认级联删除连接器（普通/rd/ramp）、车路径、车输入、NMV、断面、采集点；RSU/排队计数器/期望速度/斑马线仍会阻断。");
                    ui.horizontal(|ui| {
                        cascade |= ui.button("级联删除").clicked();
                        cancel |= ui.button("取消").clicked();
                    });
                });
            if cascade {
                Self::merge_outcome(
                    self.apply_command(EditorCommand::ConfirmRemoveRoute(road_no)),
                    &mut action,
                );
            } else if cancel {
                self.pending_route_delete = None;
                self.error = None;
            }
        }

        // 丢弃未保存修改的确认窗（重新载入/打开最近文件）。
        if let Some(pending) = self.pending_discard.clone() {
            let (mut confirm, mut cancel) = (false, false);
            egui::Window::new("未保存的路网编辑").collapsible(false).resizable(false).show(ui.ctx(), |ui| {
                ui.label(match &pending {
                    DiscardAction::Reload => "有未保存的修改，重新载入将丢弃它们。".to_string(),
                    DiscardAction::Open(path) => format!("有未保存的修改，打开 {} 将丢弃它们。", path.display()),
                });
                ui.horizontal(|ui| {
                    confirm |= ui.button("放弃修改并继续").clicked();
                    cancel |= ui.button("取消").clicked();
                });
            });
            if confirm {
                Self::merge_outcome(
                    self.apply_command(EditorCommand::ConfirmDiscard),
                    &mut action,
                );
            } else if cancel {
                let _ = self.apply_command(EditorCommand::CancelDiscard);
            }
        }

        // 帧末收口（含草稿表/复选框等不经过 `apply_command` 的变更）由编辑事务 seam 统一处理。
        self.end_frame();
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 路段宽度列是派生展示，必须与保存时写入的车道宽度和一致；宽度串坏掉时
    /// 不臆造数值（显示 `—`），而不是把整条路段也算成 0。
    ///
    /// 可失败性：只累加第一条车道 ⇒ 路段 1 得到 3.5 ⇒ 红；忽略解析失败 ⇒ 路段 2 得到 3 ⇒ 红。
    #[test]
    fn derived_route_widths_sum_lanes_and_refuse_parsing_garbage() {
        fn lane(road_no: i32, width: &str) -> LaneRow {
            LaneRow {
                road_no,
                lane_no: 1,
                speed: "20".into(),
                width: width.into(),
                acceleration: false,
                allow: String::new(),
                disallow: String::new(),
                change_left: String::new(),
                change_right: String::new(),
                node_id: "0".into(),
                direction: String::new(),
                la_function: String::new(),
                emergency: false,
            }
        }
        let widths = derived_route_widths(&[
            lane(1, "3.3"),
            lane(1, "3.3"),
            lane(2, "3"),
            lane(2, "oops"),
        ]);
        // 3.3 不是二进制精确值：若中途过 f32，和会变成 6.5999999… 而不是 `f64` 的 6.6。
        assert_eq!(widths.get(&1).map(String::as_str), Some("6.6"));
        assert_eq!(
            widths.get(&2).map(String::as_str),
            Some("—"),
            "宽度解析失败不臆造数值"
        );
    }

    #[test]
    fn light_color_maps_all_lights_and_gray_for_none() {
        use liikesim_rs::signal::Light;

        assert_eq!(
            light_color(Some(Light::Green)),
            egui::Color32::from_rgb(70, 210, 120)
        );
        assert_eq!(
            light_color(Some(Light::Yellow)),
            egui::Color32::from_rgb(240, 200, 60)
        );
        assert_eq!(
            light_color(Some(Light::Red)),
            egui::Color32::from_rgb(235, 80, 80)
        );
        assert_eq!(light_color(None), egui::Color32::GRAY);
    }
}
