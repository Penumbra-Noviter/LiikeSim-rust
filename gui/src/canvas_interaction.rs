//! 画布指针交互控制器：工具状态、拖拽生命周期、框选、准入互斥与复位。
//!
//! 本模块把原先散落在 [`crate::app`] 与 [`crate::road_editor`] 之间的画布指针交互状态机收进
//! 一个深模块：[`CanvasInteraction`] 拥有当前活跃拖拽（单槽，同一时刻至多一个工具）与已提交
//! 的节点框选选择；[`CanvasInput`] / [`CanvasFrame`] 是 `GuiApp` 每帧翻译的只读输入，
//! [`CanvasOutcome`] / [`CanvasPaintState`] 是控制器回给 `GuiApp` 的相机动作与绘制状态。
//!
//! `RoadEditor` 仍拥有模型、会话、撤销栈与编辑事务 seam 的拖拽槽：控制器只调用既有语义命令
//! （`begin_*_drag` / `move_*` / `end_*_drag` / 右键写入命令），不直接改模型或撤销栈。

use std::path::Path;

use eframe::egui;
use liikesim_rs::sim::view::StaticView;

use crate::camera::Camera;
use crate::road_editor::{self, CarRouteMarkerRef, CanvasRightClick, RoadEditor};

/// 一帧画布指针输入的语义归一化（`GuiApp` 从 egui `Response` / `InputState` 翻译）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CanvasInput {
    /// 当前交互指针位置（`Response::interact_pointer_pos`）；无指针为 `None`。
    pub pointer: Option<egui::Pos2>,
    /// 指针按下点（`InputState::pointer.press_origin`）；标记/节点/框选的命中判定用。
    pub press_origin: Option<egui::Pos2>,
    /// 本帧开始拖拽。
    pub drag_started: bool,
    /// 本帧拖拽中。
    pub dragged: bool,
    /// 本帧结束拖拽。
    pub drag_stopped: bool,
    /// 本帧普通左键点击。
    pub clicked: bool,
    /// 本帧双击。
    pub double_clicked: bool,
    /// 本帧右键点击。
    pub secondary_clicked: bool,
    /// Shift 修饰键是否按下。
    pub shift: bool,
}

/// 本帧画布只读上下文（`GuiApp` 提供；控制器不持有相机/视图/路径）。
pub struct CanvasFrame<'a> {
    /// 画布矩形（屏幕坐标）。
    pub rect: egui::Rect,
    /// 当前相机（世界 ↔ 屏幕）。
    pub camera: &'a Camera,
    /// 当前静态路网视图（画布拾取与右键写入的几何来源）。
    pub static_view: Option<&'a StaticView>,
    /// 当前查看的路网文件路径（准入判据 `edits_net`）。
    pub net_path: &'a Path,
}

/// 一帧处理的相机/选择动作出口（`GuiApp` 执行）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CanvasOutcome {
    /// 双击：适配视图（`GuiApp` 置 `auto_fit` 并在有静态视图时 `camera.fit`）。
    pub fit_view: bool,
    /// 未被消费的普通左键位置：交给 viewer 对象拾取（`inspect::pick_for_map`）。
    pub select_at: Option<egui::Pos2>,
}

/// 交互层绘制状态（`GuiApp` 按此绘制拖拽高亮、框选与选中环）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasPaintState<'a> {
    /// 正在拖拽的几何控制点下标。
    pub geometry_point: Option<usize>,
    /// 正在拖拽的车辆路径标记。
    pub car_route_marker: Option<CarRouteMarkerRef>,
    /// 正在拖拽的节点号。
    pub node: Option<i32>,
    /// 进行中的节点框选（起点, 终点）。
    pub node_box: Option<(egui::Pos2, egui::Pos2)>,
    /// 已提交的框选节点号（升序、去重）。
    pub selected_nodes: &'a [i32],
    /// 是否有任何活跃拖拽（含框选）：为真时抑制相机平移。
    pub drag_active: bool,
    /// 几何控制点叠加层门控：同源 + 可见 + 几何拖拽开关开 + 几何草稿存在。
    pub geometry_overlay: bool,
    /// 节点叠加层门控：同源 + 可见 + 节点拖拽开关开。
    pub node_overlay: bool,
    /// 车辆路径叠加层门控：编辑器与当前查看路网同源且可见。
    pub editor_overlay: bool,
}

/// 画布交互复位原因（决定已提交框选选择是否保留；活跃拖拽一律经对应 `end_*` 闭合）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasReset {
    /// 工作区切换（观察 / 编辑 / 分析）：保留已提交的节点框选选择。
    WorkspaceSwitch,
    /// 编辑器重载路网：清空已提交的节点框选选择。
    Reload,
    /// 关闭编辑面板：清空已提交的节点框选选择。
    Close,
    /// 仿真 epoch 前进（Reset / 新路网）：清空已提交的节点框选选择与进行中的框/批标志。
    EpochChange,
}

/// 唯一活跃拖拽槽（私有）：同一时刻至多一个工具占用，取代旧的四组独立字段与续拖门。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum ActiveDrag {
    /// 无活跃拖拽。
    #[default]
    None,
    /// 几何控制点拖拽（选中路段的第 `index` 个点）。
    Geometry { index: usize },
    /// 车辆路径标记拖拽。
    CarRouteMarker { marker: CarRouteMarkerRef },
    /// 节点拖拽（节点号、上一次世界坐标、是否批量拖动已选节点）。
    Node { num: i32, last_world: [f64; 2], batch: bool },
    /// 节点框选（起点、当前终点，屏幕坐标）。
    NodeBox { from: egui::Pos2, to: egui::Pos2 },
}

/// 每帧叠加层门控（[`CanvasInteraction::handle`] 计算一次，绘制层直接读 [`CanvasPaintState`]）。
#[derive(Debug, Clone, Copy, Default)]
struct CanvasGates {
    geometry_overlay: bool,
    node_overlay: bool,
    editor_overlay: bool,
}

/// 画布指针交互控制器。
///
/// 拥有：单槽活跃拖拽、已提交的框选节点选择；每帧 [`Self::handle`] 把输入翻译成对
/// [`RoadEditor`] 的语义命令；[`Self::reset`] 按原因清瞬态；[`Self::paint_state`] 给绘制层
/// 与平移抑制提供读模型。
#[derive(Debug, Default)]
pub struct CanvasInteraction {
    active: ActiveDrag,
    selected_nodes: Vec<i32>,
    gates: CanvasGates,
}

/// 几何拖拽吸附容差（世界米）：屏幕 12 px 换算；相机 scale 非有限或 ≤0 时为 0（不吸附）。
fn geometry_snap_tolerance(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        12.0 / scale
    } else {
        0.0
    }
}

impl CanvasInteraction {
    /// 处理一帧画布输入：拖拽生命周期、框选、点击/双击/右键分支。
    ///
    /// 返回本帧的相机/选择动作出口（[`CanvasOutcome`]）；绘制状态与平移抑制读
    /// [`Self::paint_state`]。
    pub fn handle(
        &mut self,
        input: &CanvasInput,
        frame: &CanvasFrame<'_>,
        editor: &mut RoadEditor,
    ) -> CanvasOutcome {
        let mut outcome = CanvasOutcome::default();
        let same_net_visible = editor.visible && editor.edits_net(frame.net_path);
        let geometry_on = same_net_visible
            && editor.geometry_edit_enabled()
            && editor.geometry_draft().is_some();
        let marker_on = same_net_visible && editor.car_route_marker_edit_enabled();
        let node_on = same_net_visible && editor.node_edit_enabled();
        // 叠加层门控：与准入同源，一次算好供绘制层读取（不在 GuiApp 里重复拼判据）。
        self.gates = CanvasGates {
            geometry_overlay: geometry_on,
            node_overlay: node_on,
            editor_overlay: same_net_visible,
        };

        // 1) 准入失效即结束活跃拖拽（释放唯一槽）；框选一旦开始不受准入/Shift 影响。
        match self.active {
            ActiveDrag::Geometry { .. } if !geometry_on => {
                editor.end_geometry_drag();
                self.active = ActiveDrag::None;
            }
            ActiveDrag::CarRouteMarker { .. } if !marker_on => {
                editor.end_car_route_marker_drag();
                self.active = ActiveDrag::None;
            }
            ActiveDrag::Node { .. } if !(node_on && !input.shift) => {
                editor.end_node_drag();
                self.active = ActiveDrag::None;
            }
            _ => {}
        }

        // 2) 只有空槽才允许新起拖拽；启动优先级：几何 > 标记 > 框选 > 节点（前一个未命中才轮到下一个）。
        if matches!(self.active, ActiveDrag::None) && input.drag_started {
            if geometry_on {
                // 几何拖拽用 `drag_started` 帧的当前指针拾取（不是按下点）。
                let points = editor.geometry_draft().map(|(_, pts)| pts);
                if let (Some(points), Some(p)) = (points, input.pointer) {
                    let picked =
                        road_editor::pick_geometry_point(frame.camera, frame.rect, &points, p, 12.0);
                    if let Some(index) = picked {
                        editor.begin_geometry_drag();
                        self.active = ActiveDrag::Geometry { index };
                    }
                }
            }
            if matches!(self.active, ActiveDrag::None) && marker_on {
                // 标记/节点/框选命中判定用按下点：`drag_started` 帧指针已越过拖拽阈值。
                if let Some(p) = input.press_origin.or(input.pointer) {
                    let picked = match (frame.static_view, editor.canvas_car_route_state()) {
                        (Some(view), Some(state)) => road_editor::pick_car_route_marker(
                            frame.camera, frame.rect, view, &state, p, 12.0,
                        ),
                        _ => None,
                    };
                    if let Some(marker) = picked {
                        editor.begin_car_route_marker_drag();
                        self.active = ActiveDrag::CarRouteMarker { marker };
                    }
                }
            }
            if matches!(self.active, ActiveDrag::None) && node_on {
                if let Some(p) = input.press_origin.or(input.pointer) {
                    if input.shift {
                        self.active = ActiveDrag::NodeBox { from: p, to: p };
                        self.selected_nodes.clear();
                    } else {
                        let positions = editor.node_draft_positions();
                        let picked = road_editor::pick_node(
                            frame.camera, frame.rect, &positions, p, 12.0,
                        );
                        if let Some(num) = picked {
                            let last_world = frame.camera.screen_to_world(p, frame.rect);
                            let batch = self.selected_nodes.contains(&num);
                            editor.begin_node_drag();
                            self.active = ActiveDrag::Node { num, last_world, batch };
                        }
                    }
                }
            }
        }
        // 本帧开始（含本帧新启动）的框是否打开：点击清选择的 `else if` 复刻用。
        let box_open = matches!(self.active, ActiveDrag::NodeBox { .. });

        // 3) 本帧（含同帧启动）的续拖与松手。
        match self.active {
            ActiveDrag::Geometry { index } => {
                if let (true, Some(p)) = (input.dragged, input.pointer) {
                    let world = frame.camera.screen_to_world(p, frame.rect);
                    let tolerance = geometry_snap_tolerance(frame.camera.scale);
                    let world = editor.snap_geometry_point(index, world[0], world[1], tolerance);
                    let _ = editor.move_geometry_point(index, world[0], world[1]);
                }
                if input.drag_stopped {
                    editor.end_geometry_drag();
                    self.active = ActiveDrag::None;
                }
            }
            ActiveDrag::CarRouteMarker { marker } => {
                if let (true, Some(p)) = (input.dragged, input.pointer) {
                    let picked = frame.static_view.and_then(|view| {
                        road_editor::pick_road_location(frame.camera, frame.rect, view, p, 24.0)
                    });
                    if let Some((road_no, location)) = picked {
                        let bound = frame
                            .static_view
                            .and_then(|view| road_editor::marker_bound(view, road_no));
                        if let Some(bound) = bound {
                            let _ = editor.move_car_route_marker(marker, road_no, location, bound);
                        }
                    }
                }
                if input.drag_stopped {
                    editor.end_car_route_marker_drag();
                    self.active = ActiveDrag::None;
                }
            }
            ActiveDrag::Node { num, last_world, batch } => {
                if let (true, Some(p)) = (input.dragged, input.pointer) {
                    let world = frame.camera.screen_to_world(p, frame.rect);
                    let (dx, dy) = (world[0] - last_world[0], world[1] - last_world[1]);
                    if dx != 0.0 || dy != 0.0 {
                        if batch && !self.selected_nodes.is_empty() {
                            let targets: Vec<(i32, f64, f64)> =
                                self.selected_nodes.iter().map(|&n| (n, dx, dy)).collect();
                            let _ = editor.move_nodes_linked(&targets);
                        } else {
                            let _ = editor.move_node_linked(num, dx, dy);
                        }
                        self.active = ActiveDrag::Node { num, last_world: world, batch };
                    }
                }
                if input.drag_stopped {
                    editor.end_node_drag();
                    self.active = ActiveDrag::None;
                }
            }
            ActiveDrag::NodeBox { from, .. } => {
                let to = input.pointer.unwrap_or(from);
                self.active = ActiveDrag::NodeBox { from, to };
                if input.drag_stopped {
                    let nodes = editor.node_draft_positions();
                    self.selected_nodes =
                        road_editor::pick_nodes_in_rect(frame.camera, frame.rect, &nodes, from, to);
                    self.active = ActiveDrag::None;
                }
            }
            ActiveDrag::None => {}
        }

        // 4) 点击画布清空已提交的节点框选选择（与准入无关；本帧有框时不清）。
        if input.clicked && !box_open {
            self.selected_nodes.clear();
        }

        // 5) 双击 / 右键 / 普通左键（双击优先于右键）。
        if input.double_clicked {
            outcome.fit_view = true;
            if editor.visible && editor.car_route_picking_enabled() {
                editor.reset_car_route_pick_start();
            }
        } else if input.secondary_clicked {
            if let Some(pointer) = input.pointer {
                right_click(pointer, frame, editor);
            }
        } else if input.clicked {
            outcome.select_at = input.pointer;
        }
        outcome
    }

    /// 复位画布交互瞬态（进行中拖拽、框与批量标志）与按原因清空已提交的节点框选选择。
    ///
    /// 槽内有活跃的几何/标记/节点拖拽时，一律先经对应 `end_*` 闭合（有改动 1 步撤销、
    /// 无改动 0 步）；`WorkspaceSwitch` 保留已提交的节点框选选择，`Reload` / `Close` /
    /// `EpochChange` 清空它。重复调用幂等（槽已空，不再调 `end_*`，不再压撤销）。
    pub fn reset(&mut self, cause: CanvasReset, editor: &mut RoadEditor) {
        match std::mem::replace(&mut self.active, ActiveDrag::None) {
            ActiveDrag::Geometry { .. } => editor.end_geometry_drag(),
            ActiveDrag::CarRouteMarker { .. } => editor.end_car_route_marker_drag(),
            ActiveDrag::Node { .. } => editor.end_node_drag(),
            ActiveDrag::NodeBox { .. } | ActiveDrag::None => {}
        }
        if cause != CanvasReset::WorkspaceSwitch {
            self.selected_nodes.clear();
        }
    }

    /// 当前交互层绘制状态（含平移抑制判据 `drag_active`）。
    pub fn paint_state(&self) -> CanvasPaintState<'_> {
        let (geometry_point, car_route_marker, node, node_box) = match self.active {
            ActiveDrag::Geometry { index } => (Some(index), None, None, None),
            ActiveDrag::CarRouteMarker { marker } => (None, Some(marker), None, None),
            ActiveDrag::Node { num, .. } => (None, None, Some(num), None),
            ActiveDrag::NodeBox { from, to } => (None, None, None, Some((from, to))),
            ActiveDrag::None => (None, None, None, None),
        };
        CanvasPaintState {
            geometry_point,
            car_route_marker,
            node,
            node_box,
            selected_nodes: &self.selected_nodes,
            drag_active: !matches!(self.active, ActiveDrag::None),
            geometry_overlay: self.gates.geometry_overlay,
            node_overlay: self.gates.node_overlay,
            editor_overlay: self.gates.editor_overlay,
        }
    }
}

/// 画布右键：准入与优先级由 [`RoadEditor::canvas_right_click`] 单点判定，本函数只执行拾取与写入。
///
/// 画布几何来自仿真视图 `static_view`，写入目标却是编辑器模型；两者不同源时经
/// [`RoadEditor::canvas_reject_foreign_net`] 拒绝并提示。
fn right_click(pointer: egui::Pos2, frame: &CanvasFrame<'_>, editor: &mut RoadEditor) {
    let mode = editor.canvas_right_click();
    if mode == CanvasRightClick::None {
        return;
    }
    if !editor.edits_net(frame.net_path) {
        editor.canvas_reject_foreign_net(mode == CanvasRightClick::PickCarRoute);
        return;
    }
    match mode {
        CanvasRightClick::AddRoute => {
            let world = frame.camera.screen_to_world(pointer, frame.rect);
            let _ = editor.canvas_add_route_point(world[0], world[1]);
        }
        CanvasRightClick::PickCarRoute => {
            let picked = frame.static_view.and_then(|view| {
                road_editor::pick_road_location(frame.camera, frame.rect, view, pointer, 12.0)
            });
            if let Some((road_no, location)) = picked {
                let _ = editor.canvas_pick_car_route(road_no, location);
            } else {
                editor.canvas_pick_miss();
            }
        }
        CanvasRightClick::RemoveMarker | CanvasRightClick::RemoveMarkerThenAddRsu => {
            let picked = match (frame.static_view, editor.canvas_car_route_state()) {
                (Some(view), Some(state)) => road_editor::pick_car_route_marker(
                    frame.camera, frame.rect, view, &state, pointer, 12.0,
                ),
                _ => None,
            };
            if let Some(marker) = picked {
                let _ = editor.remove_car_route_marker(marker);
                return;
            }
            // 标记未命中：仅当编辑器判定「删除后仍要回落新增 RSU」时才写 RSU。
            if mode == CanvasRightClick::RemoveMarkerThenAddRsu {
                add_rsu_at_pointer(pointer, frame, editor);
            }
        }
        CanvasRightClick::AddRsu => add_rsu_at_pointer(pointer, frame, editor),
        CanvasRightClick::None => {}
    }
}

/// 右键新增 RSU：命中路段（24 px 容差）时取该路段，否则回落首路段（由编辑器决定）。
fn add_rsu_at_pointer(pointer: egui::Pos2, frame: &CanvasFrame<'_>, editor: &mut RoadEditor) {
    let road_no = frame.static_view.and_then(|view| {
        road_editor::pick_road_location(frame.camera, frame.rect, view, pointer, 24.0)
            .map(|(road_no, _)| road_no)
    });
    let world = frame.camera.screen_to_world(pointer, frame.rect);
    let _ = editor.canvas_add_rsu_at(world[0], world[1], road_no);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// 两条路段：1 在 y=0（被拖控制点所在），2 在 y=30（吸附目标端点 (100,30)）。
    const GEOMETRY_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="10.0" roadLevel="1" typeId="10" geom="[0,0,0;100,0,0]"/><route roadNo="2" capacity="10" name="B" desp="d" laneNum="1" length="100.0" width="10.0" roadLevel="1" typeId="10" geom="[0,30,0;100,30,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="0" speed="20.0" width="10.0"/><lane roadsegId="2" laneNo="1" nodeId="0" speed="20.0" width="10.0"/></lanes></root>"#;
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    /// 几何拖拽控制器夹具：相机把世界 (50, 0) 对准画布中心（世界 (x, y) → 屏幕 (200 + (x−50)·2, 100 − y·2)）。
    struct GeometryFixture {
        canvas: CanvasInteraction,
        editor: RoadEditor,
        path: PathBuf,
        rect: egui::Rect,
        camera: Camera,
    }

    impl GeometryFixture {
        fn new(tag: &str) -> Self {
            let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "liikesim_gui_canvas_interaction_{tag}_{}_{}.xml",
                std::process::id(),
                id
            ));
            std::fs::write(&path, GEOMETRY_XML).expect("写临时路网");
            let mut editor = RoadEditor::default();
            editor.visible = true;
            editor.open_path(&path).expect("打开测试路网");
            editor.set_geometry_edit_for_test(true);
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0));
            let camera = Camera { center_x: 50.0, center_y: 0.0, scale: 2.0 };
            Self { canvas: CanvasInteraction::default(), editor, path, rect, camera }
        }

        fn handle(&mut self, input: CanvasInput) -> CanvasOutcome {
            let frame = CanvasFrame {
                rect: self.rect,
                camera: &self.camera,
                static_view: None,
                net_path: &self.path,
            };
            self.canvas.handle(&input, &frame, &mut self.editor)
        }

        fn screen(&self, world: [f64; 2]) -> egui::Pos2 {
            self.camera.world_to_screen(world, self.rect)
        }
    }

    impl Drop for GeometryFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    #[test]
    fn geometry_snap_tolerance_uses_12px_and_rejects_bad_scale() {
        assert_eq!(geometry_snap_tolerance(10.0), 1.2);
        assert_eq!(geometry_snap_tolerance(0.5), 24.0);
        assert_eq!(geometry_snap_tolerance(0.0), 0.0);
        assert_eq!(geometry_snap_tolerance(-3.0), 0.0);
        assert_eq!(geometry_snap_tolerance(f64::NAN), 0.0);
        assert_eq!(geometry_snap_tolerance(f64::INFINITY), 0.0);
    }

    #[test]
    fn geometry_drag_snaps_and_commits_one_undo_step() {
        let mut fx = GeometryFixture::new("geometry_drag");
        let hold = fx.screen([100.0, 0.0]);
        // drag_started 用当前指针拾取控制点 1（(100,0)）。
        fx.handle(CanvasInput { pointer: Some(hold), drag_started: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().geometry_point, Some(1), "按下控制点应进入几何拖拽");
        assert!(fx.canvas.paint_state().drag_active);
        // 拖到 (101,29)：距路段 2 端点 (100,30) 约 1.41 m ≤ 容差 6 m ⇒ 吸附到 (100,30)。
        let near = fx.screen([101.0, 29.0]);
        fx.handle(CanvasInput { pointer: Some(near), dragged: true, ..Default::default() });
        let pts = fx.editor.geometry_draft().unwrap().1;
        assert_eq!((pts[1].x, pts[1].y), (100.0, 30.0), "应吸附到最近控制点而非裸世界坐标");
        fx.handle(CanvasInput { pointer: Some(near), drag_stopped: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().geometry_point, None, "松手释放拖拽槽");
        assert!(!fx.canvas.paint_state().drag_active);
        assert!(fx.editor.undo(), "整次拖拽应压一步撤销");
        assert!(!fx.editor.can_undo(), "整次拖拽只压一步撤销");
        let pts = fx.editor.geometry_draft().unwrap().1;
        assert_eq!((pts[1].x, pts[1].y), (100.0, 0.0), "撤销应恢复拖拽前控制点");
    }

    #[test]
    fn canvas_interaction_drag_commits_through_txn_seam() {
        let mut fx = GeometryFixture::new("txn_seam_drag");
        let hold = fx.screen([100.0, 0.0]);
        fx.handle(CanvasInput { pointer: Some(hold), drag_started: true, ..Default::default() });
        for x in [90.0, 80.0, 70.0] {
            let p = fx.screen([x, 0.0]);
            fx.handle(CanvasInput { pointer: Some(p), dragged: true, ..Default::default() });
        }
        assert!(!fx.editor.can_undo(), "拖拽期间不产生撤销步");
        assert!(fx.editor.history().is_empty(), "拖拽期间不记历史");
        fx.handle(CanvasInput { pointer: Some(hold), drag_stopped: true, ..Default::default() });
        assert!(fx.editor.can_undo(), "松手后经 seam 提交一步撤销");
        assert!(fx.editor.history().is_empty(), "拖拽不记历史");
        assert!(fx.editor.undo());
        assert!(!fx.editor.can_undo(), "整次拖拽恰一步");
        let pts = fx.editor.geometry_draft().unwrap().1;
        assert_eq!((pts[1].x, pts[1].y), (100.0, 0.0), "撤销回到拖拽前");
    }

    /// 复位/epoch 夹具：两条相接路段 + 三个节点（1/2 在框内、3 在框外）+ 一个父标记（路段 1 里程 11）。
    const EPOCH_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="10.0" roadLevel="1" typeId="10" upNodeId="1" downNodeId="2" geom="[0,0,0;100,0,0]"/><route roadNo="2" capacity="10" name="B" desp="d" laneNum="1" length="100.0" width="10.0" roadLevel="1" typeId="10" upNodeId="2" downNodeId="3" geom="[100,0,0;200,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="2" speed="20.0" width="10.0"/><lane roadsegId="2" laneNo="1" nodeId="3" speed="20.0" width="10.0"/></lanes><nodes><node num="1" x="0" y="0" z="3"/><node num="2" x="100" y="0" z="4"/><node num="3" x="200" y="0" z="5"/></nodes><carRoutes><carRoute carRouteNo="5" crName="路径A" roadNo="1" location="11" carClass="" allCarType="false" nodeId="0"><staticCarRoutes staticCarRouteNo="1" scrName="静态A" carRouteNo="5" desRoadNo="1" location="22" volume="100" nodeId="0"/></carRoute></carRoutes></root>"#;

    fn epoch_view() -> StaticView {
        use liikesim_rs::sim::view::{Bounds, LaneView, RoadView, VIEW_SCHEMA_VERSION};
        let lane = |line: Vec<[f64; 2]>| LaneView {
            no: 1, width: 10.0, speed: 20.0, acceleration: false, node_id: 0,
            centerline: line.clone(), left_edge: line.clone(), right_edge: line,
            solid_left: Vec::new(), solid_right: Vec::new(),
        };
        let road = |edge: i32, line: Vec<[f64; 2]>| RoadView {
            edge, name: "R".into(), length: 100.0, width: 10.0, speed_limit: 20.0,
            lanes: vec![lane(line)],
        };
        StaticView {
            schema_version: VIEW_SCHEMA_VERSION, dt: 0.1, end_time: 100.0,
            bounds: Bounds { min_x: 0.0, min_y: 0.0, max_x: 200.0, max_y: 0.0 },
            roads: vec![
                road(1, vec![[0.0, 0.0], [100.0, 0.0]]),
                road(2, vec![[100.0, 0.0], [200.0, 0.0]]),
            ],
            connectors: Vec::new(), nodes: Vec::new(), signals: Vec::new(), rsu: None,
            vehicle_types: Vec::new(), capture_points: Vec::new(),
        }
    }

    /// 复位/epoch 控制器夹具（相机同 [`GeometryFixture`]：世界 (50,0) 对准画布中心，scale 2）。
    struct EpochFixture {
        canvas: CanvasInteraction,
        editor: RoadEditor,
        view: StaticView,
        path: PathBuf,
        rect: egui::Rect,
        camera: Camera,
    }

    impl EpochFixture {
        fn new(tag: &str) -> Self {
            let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "liikesim_gui_canvas_epoch_{tag}_{}_{}.xml",
                std::process::id(),
                id
            ));
            std::fs::write(&path, EPOCH_XML).expect("写临时路网");
            let mut editor = RoadEditor::default();
            editor.visible = true;
            editor.open_path(&path).expect("打开测试路网");
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0));
            let camera = Camera { center_x: 50.0, center_y: 0.0, scale: 2.0 };
            Self { canvas: CanvasInteraction::default(), editor, view: epoch_view(), path, rect, camera }
        }

        fn handle(&mut self, input: CanvasInput) -> CanvasOutcome {
            let frame = CanvasFrame {
                rect: self.rect,
                camera: &self.camera,
                static_view: Some(&self.view),
                net_path: &self.path,
            };
            self.canvas.handle(&input, &frame, &mut self.editor)
        }

        fn screen(&self, world: [f64; 2]) -> egui::Pos2 {
            self.camera.world_to_screen(world, self.rect)
        }

        fn press(&self, world: [f64; 2]) -> CanvasInput {
            let pos = self.screen(world);
            CanvasInput { pointer: Some(pos), press_origin: Some(pos), drag_started: true, ..Default::default() }
        }

        fn drag(&self, world: [f64; 2]) -> CanvasInput {
            CanvasInput { pointer: Some(self.screen(world)), dragged: true, ..Default::default() }
        }

        fn release(&self, world: [f64; 2]) -> CanvasInput {
            CanvasInput { pointer: Some(self.screen(world)), drag_stopped: true, ..Default::default() }
        }

        /// 框选节点 1、2（屏幕 (60,40) → (340,160)）并提交。
        fn box_select(&mut self) {
            let a = egui::pos2(60.0, 40.0);
            let b = egui::pos2(340.0, 160.0);
            self.handle(CanvasInput { pointer: Some(a), press_origin: Some(a), drag_started: true, shift: true, ..Default::default() });
            self.handle(CanvasInput { pointer: Some(b), dragged: true, shift: true, ..Default::default() });
            self.handle(CanvasInput { pointer: Some(b), drag_stopped: true, shift: true, ..Default::default() });
        }

        fn node_position(&self, num: i32) -> [f64; 2] {
            self.editor
                .node_draft_positions()
                .into_iter()
                .find(|(n, _)| *n == num)
                .map(|(_, p)| p)
                .expect("节点应存在")
        }
    }

    impl Drop for EpochFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    #[test]
    fn epoch_change_clears_node_selection_and_box_state() {
        // 已提交选择 + 进行中的框：epoch 前进同时清掉两者，不压撤销。
        let mut fx = EpochFixture::new("epoch_box");
        fx.editor.set_node_edit_for_test(true);
        fx.box_select();
        assert_eq!(fx.canvas.paint_state().selected_nodes, [1, 2]);
        let a = egui::pos2(60.0, 40.0);
        fx.handle(CanvasInput { pointer: Some(a), press_origin: Some(a), drag_started: true, shift: true, ..Default::default() });
        assert!(fx.canvas.paint_state().node_box.is_some());
        fx.canvas.reset(CanvasReset::EpochChange, &mut fx.editor);
        let paint = fx.canvas.paint_state();
        assert!(paint.node_box.is_none(), "epoch 前进应清进行中的框");
        assert!(paint.selected_nodes.is_empty(), "epoch 前进应清已提交节点选择");
        assert!(!paint.drag_active);
        assert!(!fx.editor.can_undo(), "框选与复位不压撤销");

        // 批量拖拽进行中 epoch 前进：批标志随槽清空、拖拽闭合为 1 步撤销，重复复位幂等。
        let mut fx = EpochFixture::new("epoch_batch");
        fx.editor.set_node_edit_for_test(true);
        fx.box_select();
        fx.handle(fx.press([100.0, 0.0]));
        fx.handle(fx.drag([110.0, 0.0]));
        assert_eq!(fx.node_position(1), [10.0, 0.0], "批量拖拽先移动节点 1");
        fx.canvas.reset(CanvasReset::EpochChange, &mut fx.editor);
        fx.canvas.reset(CanvasReset::EpochChange, &mut fx.editor);
        assert!(fx.canvas.paint_state().selected_nodes.is_empty());
        assert_eq!(fx.canvas.paint_state().node, None);
        assert!(fx.editor.undo(), "epoch 复位应闭合活跃拖拽（1 步撤销）");
        assert!(!fx.editor.can_undo(), "重复 epoch 复位不得重复压撤销");
        assert_eq!(fx.node_position(1), [0.0, 0.0]);
    }

    #[test]
    fn reload_close_clear_node_selection_workspace_switch_keeps_it() {
        for cause in [CanvasReset::Reload, CanvasReset::Close, CanvasReset::EpochChange] {
            let mut fx = EpochFixture::new("clear_selection");
            fx.editor.set_node_edit_for_test(true);
            fx.box_select();
            assert_eq!(fx.canvas.paint_state().selected_nodes, [1, 2], "{cause:?}");
            fx.canvas.reset(cause, &mut fx.editor);
            assert!(fx.canvas.paint_state().selected_nodes.is_empty(), "{cause:?}: 应清空已提交节点选择");
        }
        let mut fx = EpochFixture::new("keep_selection");
        fx.editor.set_node_edit_for_test(true);
        fx.box_select();
        fx.canvas.reset(CanvasReset::WorkspaceSwitch, &mut fx.editor);
        assert_eq!(fx.canvas.paint_state().selected_nodes, [1, 2], "工作区切换保留已提交选择");
    }

    #[test]
    fn reset_closes_active_editor_drag_once() {
        for cause in [
            CanvasReset::WorkspaceSwitch,
            CanvasReset::Reload,
            CanvasReset::Close,
            CanvasReset::EpochChange,
        ] {
            // 几何：有改动 → 1 步撤销；重复 reset 幂等。
            let mut fx = EpochFixture::new("reset_geo");
            fx.editor.set_geometry_edit_for_test(true);
            fx.handle(fx.press([100.0, 0.0]));
            fx.handle(fx.drag([50.0, 10.0]));
            fx.canvas.reset(cause, &mut fx.editor);
            fx.canvas.reset(cause, &mut fx.editor);
            assert_eq!(fx.canvas.paint_state().geometry_point, None, "{cause:?}");
            assert!(!fx.canvas.paint_state().drag_active, "{cause:?}");
            assert!(fx.editor.undo(), "{cause:?}: 几何拖拽应闭合为一步撤销");
            assert!(!fx.editor.can_undo(), "{cause:?}: 重复 reset 不得重复压撤销");

            // 标记：有改动 → 1 步撤销。
            let mut fx = EpochFixture::new("reset_marker");
            fx.editor.set_car_route_marker_edit(true);
            fx.handle(fx.press([11.0, 0.0]));
            fx.handle(fx.drag([40.0, 0.0]));
            fx.canvas.reset(cause, &mut fx.editor);
            assert_eq!(fx.canvas.paint_state().car_route_marker, None, "{cause:?}");
            assert!(!fx.canvas.paint_state().drag_active, "{cause:?}");
            assert!(fx.editor.undo(), "{cause:?}: 标记拖拽应闭合为一步撤销");
            assert!(!fx.editor.can_undo(), "{cause:?}: 标记只压一步撤销");

            // 节点：有改动 → 1 步撤销。
            let mut fx = EpochFixture::new("reset_node");
            fx.editor.set_node_edit_for_test(true);
            fx.handle(fx.press([100.0, 0.0]));
            fx.handle(fx.drag([110.0, 0.0]));
            fx.canvas.reset(cause, &mut fx.editor);
            assert_eq!(fx.canvas.paint_state().node, None, "{cause:?}");
            assert!(!fx.canvas.paint_state().drag_active, "{cause:?}");
            assert!(fx.editor.undo(), "{cause:?}: 节点拖拽应闭合为一步撤销");
            assert!(!fx.editor.can_undo(), "{cause:?}: 节点只压一步撤销");

            // 未改动拖拽 → 0 步撤销；框选瞬态清空。
            let mut fx = EpochFixture::new("reset_noop");
            fx.editor.set_geometry_edit_for_test(true);
            fx.editor.set_node_edit_for_test(true);
            fx.handle(fx.press([100.0, 0.0]));
            fx.canvas.reset(cause, &mut fx.editor);
            assert_eq!(fx.canvas.paint_state().geometry_point, None, "{cause:?}");
            assert!(!fx.editor.can_undo(), "{cause:?}: 未改动拖拽复位不压撤销");
        }
    }

    #[test]
    fn stale_selection_cannot_resume_batch_drag() {
        let mut fx = EpochFixture::new("stale_batch");
        fx.editor.set_node_edit_for_test(true);
        fx.box_select();
        assert_eq!(fx.canvas.paint_state().selected_nodes, [1, 2]);
        fx.canvas.reset(CanvasReset::Reload, &mut fx.editor);
        assert!(fx.canvas.paint_state().selected_nodes.is_empty());
        // 复位后按节点 2 拖拽：只移动节点 2，不得用旧选择做批量移动。
        fx.handle(fx.press([100.0, 0.0]));
        fx.handle(fx.drag([110.0, 0.0]));
        assert_eq!(fx.node_position(2), [110.0, 0.0]);
        assert_eq!(fx.node_position(1), [0.0, 0.0], "复位后旧选择不得再批量移动");
        fx.handle(fx.release([110.0, 0.0]));
    }

    fn shift_start(pos: egui::Pos2) -> CanvasInput {
        CanvasInput { pointer: Some(pos), press_origin: Some(pos), drag_started: true, shift: true, ..Default::default() }
    }

    fn temp_network(tag: &str, xml: &str) -> PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "liikesim_gui_canvas_tmp_{tag}_{}_{}.xml",
            std::process::id(),
            id
        ));
        std::fs::write(&path, xml).expect("写临时路网");
        path
    }

    fn shift_drag(pos: egui::Pos2) -> CanvasInput {
        CanvasInput { pointer: Some(pos), dragged: true, shift: true, ..Default::default() }
    }

    fn shift_release(pos: egui::Pos2) -> CanvasInput {
        CanvasInput { pointer: Some(pos), drag_stopped: true, shift: true, ..Default::default() }
    }

    fn right_click(pos: Option<egui::Pos2>) -> CanvasInput {
        CanvasInput { pointer: pos, secondary_clicked: true, ..Default::default() }
    }

    fn all_tools_fixture(tag: &str) -> EpochFixture {
        let mut fx = EpochFixture::new(tag);
        fx.editor.set_geometry_edit_for_test(true);
        fx.editor.set_node_edit_for_test(true);
        fx.editor.set_car_route_marker_edit(true);
        fx
    }

    fn parent_marker() -> CarRouteMarkerRef {
        CarRouteMarkerRef { parent_index: 0, static_index: None }
    }

    #[test]
    fn marker_drag_uses_press_origin_and_suppresses_pan() {
        let mut fx = EpochFixture::new("marker_drag");
        fx.editor.set_car_route_marker_edit(true);
        let marker_screen = fx.screen([11.0, 0.0]);
        // 当前指针已越过 12 px 阈值（世界 18 vs 标记 11，相距 14 px）：只有按下点拾取才命中。
        let far = fx.screen([18.0, 0.0]);
        fx.handle(CanvasInput { pointer: Some(far), press_origin: Some(marker_screen), drag_started: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().car_route_marker, Some(parent_marker()), "按下点应命中父标记");
        assert!(fx.canvas.paint_state().drag_active, "标记拖拽期间应抑制平移");
        fx.handle(fx.drag([70.0, 0.0]));
        let state = fx.editor.canvas_car_route_state().unwrap();
        assert_eq!(state.car_routes[0].road_no, 1);
        assert!((state.car_routes[0].location - 70.0).abs() < 1e-3);
        // 跨路段拖到路段 2 里程 50：bound 取路段 2 首车道中心线长。
        fx.handle(fx.drag([150.0, 0.0]));
        let state = fx.editor.canvas_car_route_state().unwrap();
        assert_eq!(state.car_routes[0].road_no, 2, "跨路段拖拽应切换父标记 roadNo");
        assert!((state.car_routes[0].location - 50.0).abs() < 1e-3);
        assert!(fx.editor.error.is_none(), "{:?}", fx.editor.error);
        fx.handle(fx.release([150.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().car_route_marker, None);
        assert!(!fx.canvas.paint_state().drag_active);
        assert!(fx.editor.undo(), "整次标记拖拽应压一步撤销");
        assert!(!fx.editor.can_undo(), "整次标记拖拽只压一步撤销");
        let state = fx.editor.canvas_car_route_state().unwrap();
        assert_eq!(state.car_routes[0].road_no, 1);
        assert!((state.car_routes[0].location - 11.0).abs() < 1e-3);
    }

    #[test]
    fn canvas_right_click_creates_car_route_and_static_in_editor() {
        let mut fx = EpochFixture::new("car_route_canvas");
        fx.editor.set_car_route_picking(true);
        let center = fx.rect.center();
        assert_eq!(fx.editor.canvas_car_route_state().unwrap().car_routes.len(), 1, "夹具已有 1 条父路径");
        // 右键路段中心：起点态创建新父（世界 50 m，路段 1）。
        let out = fx.handle(right_click(Some(center)));
        assert_eq!(out.select_at, None, "右键应被消费");
        let state = fx.editor.canvas_car_route_state().unwrap();
        assert_eq!(state.car_routes.len(), 2);
        assert_eq!(state.car_routes[1].road_no, 1);
        assert!((state.car_routes[1].location - 50.0).abs() < 1e-3);
        assert_eq!(state.active_parent, Some(6), "活动父应为新建父路径");
        // 再次右键：终点态给活动父追加静态路径。
        fx.handle(right_click(Some(center)));
        let state = fx.editor.canvas_car_route_state().unwrap();
        assert_eq!(state.static_routes[1].len(), 1);
        assert_eq!(state.static_routes[1][0].des_road_no, 1);
        assert!((state.static_routes[1][0].location - 50.0).abs() < 1e-3);
        // 右键空白：报未命中且不改模型。
        fx.handle(right_click(Some(egui::Pos2::ZERO)));
        assert!(fx.editor.error.as_deref().is_some_and(|e| e.contains("未命中路段")), "{:?}", fx.editor.error);
        let state = fx.editor.canvas_car_route_state().unwrap();
        assert_eq!(state.static_routes[1].len(), 1);
        assert_eq!(state.car_routes.len(), 2);
        // 关闭画布选线后右键不再创建。
        fx.editor.set_car_route_picking(false);
        fx.handle(right_click(Some(center)));
        let state = fx.editor.canvas_car_route_state().unwrap();
        assert_eq!(state.car_routes.len(), 2);
        assert_eq!(state.static_routes[1].len(), 1);
    }

    #[test]
    fn canvas_right_click_adds_rsu_and_deletes_marker_when_toggles_on() {
        let mut fx = EpochFixture::new("canvas_marker_toggles");
        let parent_screen = fx.screen([11.0, 0.0]);
        let empty_screen = fx.screen([40.0, 0.0]);
        assert!(!fx.editor.car_route_marker_edit_enabled());
        assert!(!fx.editor.canvas_rsu_add_enabled());
        // 两个开关默认关闭：右键不改模型、不报错。
        fx.handle(right_click(Some(parent_screen)));
        assert_eq!(fx.editor.canvas_car_route_state().unwrap().car_routes.len(), 1);
        assert!(!fx.editor.diff_lines().iter().any(|l| l.contains("RSU 新增")));
        assert!(fx.editor.error.is_none());
        // 只开「画布右键新增 RSU」：路段右键新增 RSU，标记处也不删除。
        fx.editor.set_canvas_rsu_add(true);
        fx.handle(right_click(Some(empty_screen)));
        assert!(fx.editor.diff_lines().iter().any(|l| l.contains("RSU 新增")), "{:?}", fx.editor.diff_lines());
        assert_eq!(fx.editor.canvas_car_route_state().unwrap().car_routes.len(), 1, "未开标记编辑不应删标记");
        assert!(fx.editor.error.is_none(), "{:?}", fx.editor.error);
        // 只开「画布编辑标记」：标记上右键删除整条车辆路径；撤销可恢复。
        fx.editor.set_canvas_rsu_add(false);
        fx.editor.set_car_route_marker_edit(true);
        fx.handle(right_click(Some(parent_screen)));
        assert!(fx.editor.canvas_car_route_state().unwrap().car_routes.is_empty(), "{:?}", fx.editor.error);
        assert!(fx.editor.error.is_none(), "{:?}", fx.editor.error);
        assert!(fx.editor.undo(), "删除应可撤销");
        assert_eq!(fx.editor.canvas_car_route_state().unwrap().car_routes.len(), 1);
        // 画布选线开启时右键优先选线（新建父路径，而不是删除已有标记）。
        fx.editor.set_car_route_picking(true);
        fx.handle(right_click(Some(parent_screen)));
        assert_eq!(fx.editor.canvas_car_route_state().unwrap().car_routes.len(), 2, "画布选线优先");
    }

    #[test]
    fn canvas_click_branch_handles_secondary_and_double_click() {
        let mut fx = EpochFixture::new("canvas_branch");
        fx.editor.set_car_route_picking(true);
        let center = fx.rect.center();
        // 右键：有指针 → 拾取；无指针 → 忽略（仍被消费、不报误导弹错）。
        let out = fx.handle(right_click(Some(center)));
        assert_eq!(out.select_at, None);
        assert_eq!(fx.editor.canvas_car_route_state().unwrap().car_routes.len(), 2);
        assert!(fx.editor.error.is_none());
        let out = fx.handle(right_click(None));
        assert_eq!(out.select_at, None, "无指针右键仍被消费");
        assert!(fx.editor.error.is_none());
        assert_eq!(fx.editor.canvas_car_route_state().unwrap().car_routes.len(), 2);
        // 双击：适配视图 + 复位起点态（活动父清空，画布选线仍开启）。
        assert_eq!(fx.editor.canvas_car_route_state().unwrap().active_parent, Some(6));
        let out = fx.handle(CanvasInput { double_clicked: true, ..Default::default() });
        assert!(out.fit_view, "双击应请求适配视图");
        assert_eq!(out.select_at, None);
        assert_eq!(fx.editor.canvas_car_route_state().unwrap().active_parent, None);
        assert!(fx.editor.car_route_picking_enabled());
        // 普通左键：交回 viewer 拾取（select_at = 当前指针）；无指针时为 None。
        let out = fx.handle(CanvasInput { pointer: Some(center), clicked: true, ..Default::default() });
        assert!(!out.fit_view);
        assert_eq!(out.select_at, Some(center), "普通左键返回 select_at");
        let out = fx.handle(CanvasInput { pointer: None, clicked: true, ..Default::default() });
        assert_eq!(out.select_at, None);
    }

    #[test]
    fn double_click_takes_priority_over_right_click() {
        let mut fx = EpochFixture::new("double_over_right");
        fx.editor.set_car_route_picking(true);
        let center = fx.rect.center();
        let both = CanvasInput {
            pointer: Some(center),
            double_clicked: true,
            secondary_clicked: true,
            ..Default::default()
        };
        let out = fx.handle(both);
        assert!(out.fit_view, "双击优先：应适配视图");
        assert_eq!(out.select_at, None);
        assert_eq!(fx.editor.canvas_car_route_state().unwrap().car_routes.len(), 1, "双击优先不得触发右键绘图");
        assert_eq!(fx.editor.message.as_deref(), Some("车辆路径画布选线：已复位为起点模式"));
        // 选线关、RSU 开关开：双击 + 右键同置仍不得新增 RSU。
        fx.editor.set_car_route_picking(false);
        fx.editor.set_canvas_rsu_add(true);
        let out = fx.handle(both);
        assert!(out.fit_view);
        assert!(!fx.editor.diff_lines().iter().any(|l| l.contains("RSU 新增")), "{:?}", fx.editor.diff_lines());
    }

    #[test]
    fn canvas_right_click_rejects_when_editor_file_differs_from_view() {
        let mut fx = EpochFixture::new("canvas_src_a");
        let other = temp_network("canvas_src_b", EPOCH_XML);
        fx.editor.open_path(&other).unwrap();
        fx.editor.set_car_route_picking(true);
        let center = fx.rect.center();
        fx.handle(right_click(Some(center)));
        assert_eq!(
            fx.editor.error.as_deref(),
            Some("编辑中的路网与当前查看路网不同，无法画布选线；请先保存/另存为并重新载入")
        );
        assert_eq!(fx.editor.canvas_car_route_state().unwrap().car_routes.len(), 1, "异源不得写入");
        fx.editor.set_car_route_picking(false);
        fx.editor.set_canvas_rsu_add(true);
        fx.editor.error = None;
        fx.handle(right_click(Some(center)));
        assert_eq!(
            fx.editor.error.as_deref(),
            Some("编辑中的路网与当前查看路网不同，无法画布交互；请先保存/另存为并重新载入")
        );
        assert!(!fx.editor.diff_lines().iter().any(|l| l.contains("RSU 新增")));
        let _ = std::fs::remove_file(other);
    }

    #[test]
    fn canvas_right_click_two_points_adds_route_with_world_coords_and_saves() {
        let mut fx = EpochFixture::new("canvas_add_route");
        fx.editor.set_canvas_route_add(true);
        assert_eq!(fx.editor.canvas_right_click(), CanvasRightClick::AddRoute);
        let start = fx.screen([20.0, 5.0]);
        let end = fx.screen([80.0, -5.0]);
        // 第一次右键只记录起点：不建路段、不压撤销、不记历史。
        fx.handle(right_click(Some(start)));
        assert!(
            fx.editor.message.as_deref().is_some_and(|m| m.contains("起点")),
            "{:?}",
            fx.editor.message
        );
        assert!(!fx.editor.can_undo(), "记录起点不压撤销");
        assert!(fx.editor.history().is_empty(), "记录起点不记历史");
        // 第二次右键按世界坐标（非屏幕像素）提交两点折线。
        fx.handle(right_click(Some(end)));
        assert!(fx.editor.error.is_none(), "{:?}", fx.editor.error);
        assert_eq!(fx.editor.history().first().map(String::as_str), Some("新增路段"));
        // 撤销/重做各一步，保存后磁盘随之更新。
        assert!(!fx.editor.diff_lines().is_empty(), "新增路段应在差异中可见");
        assert!(fx.editor.undo(), "新增路段应可撤销");
        assert!(fx.editor.diff_lines().is_empty(), "撤销回到基线无差异");
        assert!(fx.editor.redo(), "撤销后可重做");
        assert!(!fx.editor.diff_lines().is_empty(), "重做恢复新增路段");
        fx.editor.save().expect("画布新增路段应保存");
        assert!(fx.editor.diff_lines().is_empty(), "保存后基线刷新");
        let saved =
            liikesim_rs::network_edit::NetworkEditModel::from_file(&fx.path).expect("保存后可重载");
        let route = saved
            .routes()
            .iter()
            .find(|r| r.road_no == 3)
            .expect("应新增 3 号路段");
        assert_eq!(route.geom.len(), 2);
        assert!(
            (route.geom[0].x - 20.0).abs() < 1e-6
                && (route.geom[0].y - 5.0).abs() < 1e-6
                && route.geom[0].z == 0.0,
            "{:?}",
            route.geom
        );
        assert!(
            (route.geom[1].x - 80.0).abs() < 1e-6
                && (route.geom[1].y + 5.0).abs() < 1e-6
                && route.geom[1].z == 0.0,
            "{:?}",
            route.geom
        );
    }

    #[test]
    fn canvas_right_click_route_add_takes_priority_over_other_tools() {
        let mut fx = EpochFixture::new("canvas_route_priority");
        fx.editor.set_canvas_route_add(true);
        fx.editor.set_car_route_picking(true);
        fx.editor.set_car_route_marker_edit(true);
        fx.editor.set_canvas_rsu_add(true);
        let marker = fx.screen([11.0, 0.0]);
        let end = fx.screen([60.0, 0.0]);
        assert_eq!(fx.editor.canvas_right_click(), CanvasRightClick::AddRoute);
        fx.handle(right_click(Some(marker)));
        fx.handle(right_click(Some(end)));
        let state = fx.editor.canvas_car_route_state().unwrap();
        assert_eq!(state.car_routes.len(), 1, "画布新增路段优先：不得选线或删标记");
        assert_eq!(state.static_routes[0].len(), 1, "既有静态路径不变");
        assert_eq!(fx.editor.history().first().map(String::as_str), Some("新增路段"));
        assert!(
            !fx.editor.diff_lines().iter().any(|l| l.contains("RSU 新增")),
            "{:?}",
            fx.editor.diff_lines()
        );
        // 关闭画布新增路段后，右键回到既有优先级：画布选线优先于标记删除与新增 RSU。
        fx.editor.set_canvas_route_add(false);
        fx.handle(right_click(Some(marker)));
        assert_eq!(
            fx.editor.canvas_car_route_state().unwrap().car_routes.len(),
            2,
            "关闭后右键应回到画布选线"
        );
    }

    #[test]
    fn canvas_right_click_route_add_rejects_foreign_net() {
        let mut fx = EpochFixture::new("canvas_route_src_a");
        let other = temp_network("canvas_route_src_b", EPOCH_XML);
        fx.editor.open_path(&other).unwrap();
        fx.editor.set_canvas_route_add(true);
        let start = fx.screen([20.0, 5.0]);
        let end = fx.screen([80.0, -5.0]);
        let expected = "编辑中的路网与当前查看路网不同，无法画布交互；请先保存/另存为并重新载入";
        fx.handle(right_click(Some(start)));
        assert_eq!(fx.editor.error.as_deref(), Some(expected));
        fx.handle(right_click(Some(end)));
        assert_eq!(fx.editor.error.as_deref(), Some(expected));
        assert!(!fx.editor.can_undo(), "异源拒绝不得压撤销");
        assert!(fx.editor.history().is_empty(), "异源拒绝不得记历史");
        assert!(
            !fx.editor.diff_lines().iter().any(|l| l.contains("新增路段")),
            "{:?}",
            fx.editor.diff_lines()
        );
        let _ = std::fs::remove_file(other);
    }

    #[test]
    fn box_select_picks_sorted_nodes_without_undo() {
        let mut fx = EpochFixture::new("box_select");
        fx.editor.set_node_edit_for_test(true);
        let a = egui::pos2(60.0, 40.0);
        let start_pointer = egui::pos2(80.0, 60.0);
        let b = egui::pos2(340.0, 160.0);
        // 起框：起点取按下点（当前指针已离开），并立刻清空旧选择。
        fx.handle(CanvasInput { pointer: Some(start_pointer), press_origin: Some(a), drag_started: true, shift: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().node_box, Some((a, start_pointer)), "起框起点取按下点、终点跟当前指针");
        assert!(fx.canvas.paint_state().selected_nodes.is_empty());
        fx.handle(shift_drag(b));
        assert_eq!(fx.canvas.paint_state().node_box, Some((a, b)));
        fx.handle(shift_release(b));
        assert_eq!(fx.canvas.paint_state().node_box, None);
        assert_eq!(fx.canvas.paint_state().selected_nodes, [1, 2], "矩形内节点 1/2 升序，节点 3 在框外");
        assert!(!fx.editor.can_undo(), "框选只读，不得压撤销");
        // 新框开始先清旧选择；拖只含节点 2 的框。
        let a2 = egui::pos2(250.0, 50.0);
        fx.handle(shift_start(a2));
        assert!(fx.canvas.paint_state().selected_nodes.is_empty(), "新框开始应先清空旧选择");
        fx.handle(shift_drag(b));
        fx.handle(shift_release(b));
        assert_eq!(fx.canvas.paint_state().selected_nodes, [2]);
        assert!(!fx.editor.can_undo(), "框选全程不压撤销");
    }

    #[test]
    fn canvas_click_clears_box_selection() {
        let mut fx = EpochFixture::new("box_click_clear");
        fx.editor.set_node_edit_for_test(true);
        fx.box_select();
        assert_eq!(fx.canvas.paint_state().selected_nodes, [1, 2]);
        // 普通点击清空已提交的框选选择。
        fx.handle(CanvasInput { pointer: Some(egui::pos2(200.0, 100.0)), clicked: true, ..Default::default() });
        assert!(fx.canvas.paint_state().selected_nodes.is_empty(), "普通点击应清空已提交选择");
        // 松手提交帧即使同置 clicked 也不得清掉刚提交的选择（复刻 else-if）。
        let a = egui::pos2(60.0, 40.0);
        let b = egui::pos2(340.0, 160.0);
        fx.handle(shift_start(a));
        fx.handle(shift_drag(b));
        fx.handle(CanvasInput { pointer: Some(b), drag_stopped: true, clicked: true, shift: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().selected_nodes, [1, 2], "提交帧同置 clicked 不得清掉选择");
        // 编辑器隐藏时普通点击仍清空选择，并照常交回 viewer 拾取。
        fx.editor.visible = false;
        let at = egui::pos2(200.0, 100.0);
        let out = fx.handle(CanvasInput { pointer: Some(at), clicked: true, ..Default::default() });
        assert!(fx.canvas.paint_state().selected_nodes.is_empty(), "编辑器隐藏时点击仍清空选择");
        assert_eq!(out.select_at, Some(at));
        assert!(!fx.editor.can_undo(), "框选与点击都不压撤销");
    }

    #[test]
    fn box_select_suppresses_pan() {
        let mut fx = EpochFixture::new("box_pan");
        fx.editor.set_node_edit_for_test(true);
        let a = egui::pos2(60.0, 40.0);
        let b = egui::pos2(340.0, 160.0);
        fx.handle(shift_start(a));
        assert!(fx.canvas.paint_state().drag_active, "框选期间应抑制平移");
        fx.handle(shift_drag(b));
        assert!(fx.canvas.paint_state().drag_active, "拖框期间持续抑制平移");
        fx.handle(shift_release(b));
        assert!(!fx.canvas.paint_state().drag_active, "框选结束后恢复平移");
    }

    #[test]
    fn node_drag_single_and_batch_one_undo_step() {
        let mut fx = EpochFixture::new("node_drag");
        fx.editor.set_node_edit_for_test(true);
        let node2 = fx.screen([100.0, 0.0]);
        // 单节点：按下点拾取（当前指针距节点 2 已 20 px，超 12 px 阈值）。
        fx.handle(CanvasInput { pointer: Some(fx.screen([90.0, 0.0])), press_origin: Some(node2), drag_started: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().node, Some(2), "按下点应命中节点 2");
        assert!(fx.canvas.paint_state().drag_active, "节点拖拽期间应抑制平移");
        fx.handle(fx.drag([110.0, 5.0]));
        assert_eq!(fx.node_position(2), [110.0, 5.0]);
        fx.handle(fx.drag([115.0, 5.0]));
        assert_eq!(fx.node_position(2), [115.0, 5.0]);
        fx.handle(fx.release([115.0, 5.0]));
        assert_eq!(fx.canvas.paint_state().node, None);
        assert!(!fx.canvas.paint_state().drag_active);
        assert!(fx.editor.undo(), "整次节点拖拽应压一步撤销");
        assert!(!fx.editor.can_undo(), "整次节点拖拽只压一步撤销");
        assert_eq!(fx.node_position(2), [100.0, 0.0]);
        // 批量：框选节点 1、2 后按节点 2 拖拽 ⇒ 两节点同增量移动、1 步撤销。
        fx.box_select();
        assert_eq!(fx.canvas.paint_state().selected_nodes, [1, 2]);
        fx.handle(CanvasInput { pointer: Some(node2), press_origin: Some(node2), drag_started: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().node, Some(2));
        fx.handle(fx.drag([110.0, 0.0]));
        assert_eq!(fx.node_position(1), [10.0, 0.0], "批量拖拽应移动已选节点 1");
        assert_eq!(fx.node_position(2), [110.0, 0.0], "批量拖拽应移动被按节点 2");
        assert_eq!(fx.node_position(3), [200.0, 0.0], "未选节点 3 不动");
        fx.handle(fx.release([110.0, 0.0]));
        assert!(fx.editor.undo());
        assert!(!fx.editor.can_undo(), "批量拖拽只压一步撤销");
        assert_eq!(fx.node_position(1), [0.0, 0.0]);
        assert_eq!(fx.node_position(2), [100.0, 0.0]);
    }

    #[test]
    fn shift_suppresses_and_cancels_node_drag() {
        let mut fx = EpochFixture::new("node_shift");
        fx.editor.set_node_edit_for_test(true);
        // (a) Shift+按下不启动节点拖拽，进入框选；原地松手选中按住的节点 2。
        fx.handle(shift_start(fx.screen([100.0, 0.0])));
        assert_eq!(fx.canvas.paint_state().node, None, "Shift+按下不得启动节点拖拽");
        assert!(fx.canvas.paint_state().node_box.is_some(), "Shift+按下应进入框选");
        fx.handle(shift_release(fx.screen([100.0, 0.0])));
        assert_eq!(fx.canvas.paint_state().selected_nodes, [2]);
        assert_eq!(fx.node_position(2), [100.0, 0.0], "Shift+拖拽不得移动节点");
        assert!(!fx.editor.can_undo());
        // (b) 拖拽途中按 Shift：节点拖拽结束并落 1 步撤销；后续拖动帧不再移动。
        fx.handle(CanvasInput { pointer: Some(egui::pos2(10.0, 10.0)), clicked: true, ..Default::default() });
        assert!(fx.canvas.paint_state().selected_nodes.is_empty());
        fx.handle(fx.press([100.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().node, Some(2));
        fx.handle(fx.drag([110.0, 0.0]));
        assert_eq!(fx.node_position(2), [110.0, 0.0]);
        fx.handle(CanvasInput { pointer: Some(fx.screen([120.0, 0.0])), dragged: true, shift: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().node, None, "拖拽中按 Shift 应结束节点拖拽");
        assert_eq!(fx.node_position(2), [110.0, 0.0], "结束帧不得再移动节点");
        fx.handle(fx.drag([130.0, 0.0]));
        fx.handle(fx.release([130.0, 0.0]));
        assert_eq!(fx.node_position(2), [110.0, 0.0]);
        assert!(fx.editor.undo());
        assert!(!fx.editor.can_undo(), "Shift 取消只压一步撤销");
        assert_eq!(fx.node_position(2), [100.0, 0.0]);
    }

    #[test]
    fn only_one_canvas_tool_can_own_a_drag() {
        let marker = |fx: &EpochFixture| fx.screen([11.0, 0.0]);
        let node3 = |fx: &EpochFixture| fx.screen([200.0, 0.0]);
        let box_start = |fx: &EpochFixture| fx.screen([150.0, 30.0]);

        // A) 几何占用槽：标记 / 框选 / 节点均不得启动，Shift 变化不跳出。
        let mut fx = all_tools_fixture("mutex_geometry");
        fx.handle(fx.press([0.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().geometry_point, Some(0));
        fx.handle(fx.press([200.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().geometry_point, Some(0), "几何拖拽仍占用唯一槽");
        assert_eq!(fx.canvas.paint_state().node, None, "不得同时启动节点拖拽");
        let ms = marker(&fx);
        fx.handle(CanvasInput { pointer: Some(ms), press_origin: Some(ms), drag_started: true, shift: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().geometry_point, Some(0));
        assert_eq!(fx.canvas.paint_state().car_route_marker, None, "Shift+按下不得启动标记拖拽");
        assert_eq!(fx.canvas.paint_state().node_box, None, "不得同时开始框选");
        fx.handle(CanvasInput { pointer: Some(ms), dragged: true, shift: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().geometry_point, Some(0), "Shift 变化不得跳出几何拖拽");
        fx.handle(fx.drag([1.0, 1.0]));
        let pts = fx.editor.geometry_draft().unwrap().1;
        assert!((pts[0].x - 1.0).abs() < 1e-3 && (pts[0].y - 1.0).abs() < 1e-3, "{:?}", (pts[0].x, pts[0].y));
        fx.handle(fx.release([1.0, 1.0]));
        assert_eq!(fx.canvas.paint_state().geometry_point, None);
        assert!(!fx.canvas.paint_state().drag_active);
        assert_eq!(fx.editor.canvas_car_route_state().unwrap().car_routes[0].location, 11.0);
        assert_eq!(fx.node_position(3), [200.0, 0.0], "节点 3 未被移动");
        assert!(fx.editor.undo());
        assert!(!fx.editor.can_undo(), "一段拖拽只有一步撤销");
        let pts = fx.editor.geometry_draft().unwrap().1;
        assert_eq!((pts[0].x, pts[0].y), (0.0, 0.0));

        // B) 标记占用槽：几何 / 框选 / 节点均不得启动。
        let mut fx = all_tools_fixture("mutex_marker");
        fx.handle(fx.press([11.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().car_route_marker, Some(parent_marker()));
        fx.handle(fx.press([0.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().geometry_point, None, "不得同时启动几何拖拽");
        assert_eq!(fx.canvas.paint_state().car_route_marker, Some(parent_marker()));
        let bs = box_start(&fx);
        fx.handle(CanvasInput { pointer: Some(bs), press_origin: Some(bs), drag_started: true, shift: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().node_box, None, "不得同时开始框选");
        assert_eq!(fx.canvas.paint_state().car_route_marker, Some(parent_marker()));
        fx.handle(fx.press([200.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().node, None, "不得同时启动节点拖拽");
        assert_eq!(fx.canvas.paint_state().car_route_marker, Some(parent_marker()));
        fx.handle(fx.drag([30.0, 0.0]));
        fx.handle(fx.release([30.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().car_route_marker, None);
        assert!(!fx.canvas.paint_state().drag_active);
        assert!((fx.editor.canvas_car_route_state().unwrap().car_routes[0].location - 30.0).abs() < 1e-3);
        assert_eq!(fx.node_position(3), [200.0, 0.0]);
        let pts = fx.editor.geometry_draft().unwrap().1;
        assert_eq!((pts[0].x, pts[0].y), (0.0, 0.0));
        assert!(fx.editor.undo());
        assert!(!fx.editor.can_undo(), "一段拖拽只有一步撤销");

        // C) 框选占用槽：几何 / 标记 / 节点均不得启动，框仍按原起点提交。
        let mut fx = all_tools_fixture("mutex_box");
        let a = egui::pos2(60.0, 40.0);
        let b = egui::pos2(340.0, 160.0);
        fx.handle(shift_start(a));
        assert!(fx.canvas.paint_state().node_box.is_some());
        fx.handle(fx.press([0.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().geometry_point, None);
        assert!(fx.canvas.paint_state().node_box.is_some());
        fx.handle(fx.press([11.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().car_route_marker, None);
        assert!(fx.canvas.paint_state().node_box.is_some());
        fx.handle(fx.press([200.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().node, None);
        assert!(fx.canvas.paint_state().node_box.is_some());
        fx.handle(shift_drag(b));
        fx.handle(shift_release(b));
        assert_eq!(fx.canvas.paint_state().node_box, None);
        assert_eq!(fx.canvas.paint_state().selected_nodes, [1, 2], "框选仍按原起点提交");
        assert!(!fx.canvas.paint_state().drag_active);
        assert!(!fx.editor.can_undo(), "框选不压撤销");
        assert!((fx.editor.canvas_car_route_state().unwrap().car_routes[0].location - 11.0).abs() < 1e-3);
        assert_eq!(fx.node_position(3), [200.0, 0.0]);
        let pts = fx.editor.geometry_draft().unwrap().1;
        assert_eq!((pts[0].x, pts[0].y), (0.0, 0.0));

        // D) 节点占用槽：几何 / 标记不得启动；按 Shift 只结束节点拖拽，不与框选重叠。
        let mut fx = all_tools_fixture("mutex_node");
        fx.handle(fx.press([200.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().node, Some(3));
        fx.handle(fx.press([0.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().geometry_point, None, "不得同时启动几何拖拽");
        assert_eq!(fx.canvas.paint_state().node, Some(3));
        fx.handle(fx.press([11.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().car_route_marker, None, "不得同时启动标记拖拽");
        assert_eq!(fx.canvas.paint_state().node, Some(3));
        fx.handle(fx.drag([210.0, 5.0]));
        assert_eq!(fx.node_position(3), [210.0, 5.0]);
        fx.handle(CanvasInput { pointer: Some(node3(&fx)), dragged: true, shift: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().node, None, "按 Shift 应结束节点拖拽");
        assert_eq!(fx.canvas.paint_state().node_box, None, "按 Shift 不得同帧起框");
        assert!(!fx.canvas.paint_state().drag_active);
        fx.handle(fx.release([210.0, 5.0]));
        assert!(fx.editor.undo());
        assert!(!fx.editor.can_undo(), "一段拖拽只有一步撤销");
        assert_eq!(fx.node_position(3), [200.0, 0.0]);
    }

    #[test]
    fn shift_press_on_geometry_point_starts_geometry_only() {
        let mut fx = EpochFixture::new("shift_geometry_priority");
        fx.editor.set_geometry_edit_for_test(true);
        fx.editor.set_node_edit_for_test(true);
        fx.box_select();
        assert_eq!(fx.canvas.paint_state().selected_nodes, [1, 2], "先框选旧选择");
        // Shift+按下落在几何控制点 0（与节点 1 同点）：几何优先，框不启动、旧选择不变。
        let p = fx.screen([0.0, 0.0]);
        fx.handle(CanvasInput { pointer: Some(p), press_origin: Some(p), drag_started: true, shift: true, ..Default::default() });
        let paint = fx.canvas.paint_state();
        assert_eq!(paint.geometry_point, Some(0), "Shift+按下几何点只启动几何拖拽");
        assert_eq!(paint.node_box, None, "不得同时开始框选");
        assert_eq!(paint.node, None);
        assert_eq!(paint.selected_nodes, [1, 2], "旧选择不变");
        assert!(paint.drag_active, "拖拽期间抑制平移");
        // 按住 Shift 拖动：几何点移动、不画框、选择不变。
        let to = fx.screen([50.0, 10.0]);
        fx.handle(CanvasInput { pointer: Some(to), dragged: true, shift: true, ..Default::default() });
        let paint = fx.canvas.paint_state();
        assert_eq!(paint.geometry_point, Some(0));
        assert_eq!(paint.node_box, None);
        assert_eq!(paint.selected_nodes, [1, 2]);
        let pts = fx.editor.geometry_draft().unwrap().1;
        assert!((pts[0].x - 50.0).abs() < 1e-3 && (pts[0].y - 10.0).abs() < 1e-3, "{:?}", (pts[0].x, pts[0].y));
        assert_eq!(fx.node_position(1), [0.0, 0.0], "节点 1 未被拖走");
        // 松开：几何拖拽闭合为 1 步撤销；选择仍保留。
        fx.handle(CanvasInput { pointer: Some(to), drag_stopped: true, shift: true, ..Default::default() });
        let paint = fx.canvas.paint_state();
        assert_eq!(paint.geometry_point, None);
        assert_eq!(paint.node_box, None);
        assert!(!paint.drag_active, "结束后恢复平移");
        assert_eq!(paint.selected_nodes, [1, 2]);
        assert!(fx.editor.undo());
        assert!(!fx.editor.can_undo(), "整次拖拽只压一步撤销");
        let pts = fx.editor.geometry_draft().unwrap().1;
        assert_eq!((pts[0].x, pts[0].y), (0.0, 0.0));
    }

    #[test]
    fn press_origin_none_falls_back_to_pointer_for_press_picks() {
        let mut fx = EpochFixture::new("press_fallback");
        fx.editor.set_car_route_marker_edit(true);
        fx.editor.set_node_edit_for_test(true);
        // 标记：press_origin=None → 回落到当前指针。
        let marker = fx.screen([11.0, 0.0]);
        fx.handle(CanvasInput { pointer: Some(marker), press_origin: None, drag_started: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().car_route_marker, Some(parent_marker()), "标记拾取回落到指针");
        fx.handle(fx.release([11.0, 0.0]));
        // 框选：press_origin=None → 起点回落到当前指针。
        let a = egui::pos2(60.0, 40.0);
        fx.handle(CanvasInput { pointer: Some(a), press_origin: None, drag_started: true, shift: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().node_box, Some((a, a)), "框选起点回落到指针");
        fx.handle(shift_release(a));
        // 节点：press_origin=None → 回落到当前指针。
        let node2 = fx.screen([100.0, 0.0]);
        fx.handle(CanvasInput { pointer: Some(node2), press_origin: None, drag_started: true, ..Default::default() });
        assert_eq!(fx.canvas.paint_state().node, Some(2), "节点拾取回落到指针");
        fx.handle(fx.release([100.0, 0.0]));
        assert!(!fx.editor.can_undo(), "三次均未改动，不压撤销");
    }

    #[test]
    fn paint_gates_follow_visible_same_net_and_tool_switches() {
        let mut fx = EpochFixture::new("paint_gates");
        // 初始未调用 handle：门控默认 false。
        let paint = fx.canvas.paint_state();
        assert!(!paint.geometry_overlay && !paint.node_overlay && !paint.editor_overlay);
        // 同源可见、开关全关：仅车辆路径（编辑器）叠加层开。
        fx.handle(CanvasInput::default());
        let paint = fx.canvas.paint_state();
        assert!(!paint.geometry_overlay, "几何开关关");
        assert!(!paint.node_overlay, "节点开关关");
        assert!(paint.editor_overlay, "同源可见即开车辆路径叠加层");
        // 打开几何 / 节点开关。
        fx.editor.set_geometry_edit_for_test(true);
        fx.editor.set_node_edit_for_test(true);
        fx.handle(CanvasInput::default());
        let paint = fx.canvas.paint_state();
        assert!(paint.geometry_overlay, "同源可见 + 几何开关 + 有草稿");
        assert!(paint.node_overlay, "同源可见 + 节点开关");
        assert!(paint.editor_overlay);
        // 编辑器隐藏：三个门控全关。
        fx.editor.visible = false;
        fx.handle(CanvasInput::default());
        let paint = fx.canvas.paint_state();
        assert!(!paint.geometry_overlay && !paint.node_overlay && !paint.editor_overlay, "隐藏时全关");
        // 异源（编辑会话指向别的文件）：三个门控全关。
        let mut fx = EpochFixture::new("paint_gates_foreign");
        fx.editor.set_geometry_edit_for_test(true);
        fx.editor.set_node_edit_for_test(true);
        let other = temp_network("paint_gates_other", EPOCH_XML);
        fx.editor.open_path(&other).unwrap();
        fx.handle(CanvasInput::default());
        let paint = fx.canvas.paint_state();
        assert!(!paint.geometry_overlay && !paint.node_overlay && !paint.editor_overlay, "异源时全关");
        let _ = std::fs::remove_file(other);
    }

    fn attempt_all_drags(fx: &mut EpochFixture, tag: &str) {
        let geom0 = fx.screen([0.0, 0.0]);
        let marker = fx.screen([11.0, 0.0]);
        let node3 = fx.screen([200.0, 0.0]);
        let box_point = egui::pos2(60.0, 40.0);
        let inputs = [
            CanvasInput { pointer: Some(geom0), press_origin: Some(geom0), drag_started: true, ..Default::default() },
            CanvasInput { pointer: Some(marker), press_origin: Some(marker), drag_started: true, ..Default::default() },
            CanvasInput { pointer: Some(box_point), press_origin: Some(box_point), drag_started: true, shift: true, ..Default::default() },
            CanvasInput { pointer: Some(node3), press_origin: Some(node3), drag_started: true, ..Default::default() },
        ];
        for input in inputs {
            fx.handle(input);
            let paint = fx.canvas.paint_state();
            assert_eq!(
                (paint.geometry_point, paint.car_route_marker, paint.node, paint.node_box),
                (None, None, None, None),
                "{tag}: 不得启动任何拖拽"
            );
            assert!(!paint.drag_active, "{tag}: 不得占用拖拽槽");
        }
        assert!(!fx.editor.can_undo(), "{tag}: 不压撤销");
        assert!(fx.editor.error.is_none(), "{tag}: 不产生错误");
    }

    #[test]
    fn drag_admission_requires_visible_same_net_and_tool_on() {
        // 编辑器隐藏：三个开关全开也不启动。
        let mut fx = all_tools_fixture("admission_hidden");
        fx.editor.visible = false;
        attempt_all_drags(&mut fx, "隐藏");
        // 路网异源：三个开关全开也不启动。
        let mut fx = all_tools_fixture("admission_foreign");
        let other = temp_network("admission_foreign_other", EPOCH_XML);
        fx.editor.open_path(&other).unwrap();
        attempt_all_drags(&mut fx, "异源");
        let _ = std::fs::remove_file(other);
        // 同源且可见，但工具开关全关：不启动。
        let mut fx = EpochFixture::new("admission_switches_off");
        attempt_all_drags(&mut fx, "开关关");
    }

    #[test]
    fn active_drag_ends_when_admission_lost() {
        // 几何：中途关开关 → 结束并落 1 步撤销；结束帧不再移动。
        let mut fx = EpochFixture::new("admission_lost_geo");
        fx.editor.set_geometry_edit_for_test(true);
        fx.handle(fx.press([100.0, 0.0]));
        fx.handle(fx.drag([50.0, 10.0]));
        fx.editor.set_geometry_edit_for_test(false);
        fx.handle(fx.drag([70.0, 10.0]));
        assert_eq!(fx.canvas.paint_state().geometry_point, None);
        assert!(!fx.canvas.paint_state().drag_active);
        let pts = fx.editor.geometry_draft().unwrap().1;
        assert!((pts[1].x - 50.0).abs() < 1e-3 && (pts[1].y - 10.0).abs() < 1e-3, "结束帧不得再移动: {:?}", (pts[1].x, pts[1].y));
        assert!(fx.editor.undo());
        assert!(!fx.editor.can_undo());
        // 几何未改动即失去准入（隐藏）：0 步撤销。
        let mut fx = EpochFixture::new("admission_lost_geo_noop");
        fx.editor.set_geometry_edit_for_test(true);
        fx.handle(fx.press([100.0, 0.0]));
        fx.editor.visible = false;
        fx.handle(fx.drag([100.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().geometry_point, None);
        assert!(!fx.editor.can_undo(), "未改动拖拽失去准入不压撤销");
        // 标记：中途关开关 → 结束并落 1 步撤销。
        let mut fx = EpochFixture::new("admission_lost_marker");
        fx.editor.set_car_route_marker_edit(true);
        fx.handle(fx.press([11.0, 0.0]));
        fx.handle(fx.drag([40.0, 0.0]));
        assert!((fx.editor.canvas_car_route_state().unwrap().car_routes[0].location - 40.0).abs() < 1e-3);
        fx.editor.set_car_route_marker_edit(false);
        fx.handle(fx.drag([60.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().car_route_marker, None);
        assert!(!fx.canvas.paint_state().drag_active);
        assert!((fx.editor.canvas_car_route_state().unwrap().car_routes[0].location - 40.0).abs() < 1e-3, "结束帧不得再移动标记");
        assert!(fx.editor.undo());
        assert!(!fx.editor.can_undo());
        // 节点：中途关开关 → 结束并落 1 步撤销。
        let mut fx = EpochFixture::new("admission_lost_node");
        fx.editor.set_node_edit_for_test(true);
        fx.handle(fx.press([100.0, 0.0]));
        fx.handle(fx.drag([110.0, 0.0]));
        assert_eq!(fx.node_position(2), [110.0, 0.0]);
        fx.editor.set_node_edit_for_test(false);
        fx.handle(fx.drag([120.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().node, None);
        assert!(!fx.canvas.paint_state().drag_active);
        assert_eq!(fx.node_position(2), [110.0, 0.0], "结束帧不得再移动节点");
        assert!(fx.editor.undo());
        assert!(!fx.editor.can_undo());
        // 框选：中途关掉节点编辑开关仍按现状完成本次选择。
        let mut fx = EpochFixture::new("admission_lost_box");
        fx.editor.set_node_edit_for_test(true);
        let a = egui::pos2(60.0, 40.0);
        let b = egui::pos2(340.0, 160.0);
        fx.handle(shift_start(a));
        fx.editor.set_node_edit_for_test(false);
        fx.handle(shift_drag(b));
        fx.handle(shift_release(b));
        assert_eq!(fx.canvas.paint_state().node_box, None);
        assert_eq!(fx.canvas.paint_state().selected_nodes, [1, 2], "框选越过开关关闭完成本次选择");
        assert!(!fx.editor.can_undo());
    }

    #[test]
    fn reset_workspace_switch_ends_active_drag() {
        // 几何：有改动 → 1 步撤销；重复 reset 与后续松手帧不重复压撤销。
        let mut fx = EpochFixture::new("reset_geo");
        fx.editor.set_geometry_edit_for_test(true);
        fx.handle(fx.press([100.0, 0.0]));
        fx.handle(fx.drag([50.0, 10.0]));
        fx.canvas.reset(CanvasReset::WorkspaceSwitch, &mut fx.editor);
        assert_eq!(fx.canvas.paint_state().geometry_point, None);
        assert!(!fx.canvas.paint_state().drag_active);
        fx.canvas.reset(CanvasReset::WorkspaceSwitch, &mut fx.editor);
        fx.handle(fx.release([50.0, 10.0]));
        assert!(fx.editor.undo());
        assert!(!fx.editor.can_undo(), "重复 reset 与后续松手不得重复压撤销");
        // 标记：有改动 → 1 步撤销。
        let mut fx = EpochFixture::new("reset_marker");
        fx.editor.set_car_route_marker_edit(true);
        fx.handle(fx.press([11.0, 0.0]));
        fx.handle(fx.drag([40.0, 0.0]));
        fx.canvas.reset(CanvasReset::WorkspaceSwitch, &mut fx.editor);
        assert_eq!(fx.canvas.paint_state().car_route_marker, None);
        assert!(fx.editor.undo());
        assert!(!fx.editor.can_undo());
        // 节点：有改动 → 1 步撤销。
        let mut fx = EpochFixture::new("reset_node");
        fx.editor.set_node_edit_for_test(true);
        fx.handle(fx.press([100.0, 0.0]));
        fx.handle(fx.drag([110.0, 0.0]));
        fx.canvas.reset(CanvasReset::WorkspaceSwitch, &mut fx.editor);
        assert_eq!(fx.canvas.paint_state().node, None);
        assert!(fx.editor.undo());
        assert!(!fx.editor.can_undo());
        // 未改动活拖拽：0 步撤销；已提交选择保留。
        fx.handle(fx.press([100.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().geometry_point, None, "几何开关未开时不启动");
        let mut fx = EpochFixture::new("reset_geo_noop");
        fx.editor.set_geometry_edit_for_test(true);
        fx.editor.set_node_edit_for_test(true);
        fx.box_select();
        assert_eq!(fx.canvas.paint_state().selected_nodes, [1, 2]);
        fx.handle(fx.press([100.0, 0.0]));
        assert_eq!(fx.canvas.paint_state().geometry_point, Some(1));
        fx.canvas.reset(CanvasReset::WorkspaceSwitch, &mut fx.editor);
        assert_eq!(fx.canvas.paint_state().geometry_point, None);
        assert_eq!(fx.canvas.paint_state().selected_nodes, [1, 2], "工作区切换保留已提交选择");
        assert!(!fx.editor.can_undo(), "未改动拖拽复位不压撤销");
        // 进行中的框：复位清掉瞬态（无撤销）。
        let mut fx = EpochFixture::new("reset_box");
        fx.editor.set_node_edit_for_test(true);
        fx.handle(shift_start(egui::pos2(60.0, 40.0)));
        assert!(fx.canvas.paint_state().node_box.is_some());
        fx.canvas.reset(CanvasReset::WorkspaceSwitch, &mut fx.editor);
        assert!(fx.canvas.paint_state().node_box.is_none(), "复位清掉进行中的框");
        assert!(!fx.canvas.paint_state().drag_active);
        assert!(!fx.editor.can_undo());
    }

    #[test]
    fn active_canvas_drag_suppresses_pan() {
        let mut fx = EpochFixture::new("pan_geo");
        fx.editor.set_geometry_edit_for_test(true);
        assert!(!fx.canvas.paint_state().drag_active);
        fx.handle(fx.press([100.0, 0.0]));
        assert!(fx.canvas.paint_state().drag_active, "几何拖拽抑制平移");
        fx.handle(fx.release([100.0, 0.0]));
        assert!(!fx.canvas.paint_state().drag_active);
        let mut fx = EpochFixture::new("pan_marker");
        fx.editor.set_car_route_marker_edit(true);
        fx.handle(fx.press([11.0, 0.0]));
        assert!(fx.canvas.paint_state().drag_active, "标记拖拽抑制平移");
        fx.handle(fx.release([11.0, 0.0]));
        assert!(!fx.canvas.paint_state().drag_active);
        let mut fx = EpochFixture::new("pan_node");
        fx.editor.set_node_edit_for_test(true);
        fx.handle(fx.press([100.0, 0.0]));
        assert!(fx.canvas.paint_state().drag_active, "节点拖拽抑制平移");
        fx.handle(fx.release([100.0, 0.0]));
        assert!(!fx.canvas.paint_state().drag_active);
        let mut fx = EpochFixture::new("pan_box");
        fx.editor.set_node_edit_for_test(true);
        let a = egui::pos2(60.0, 40.0);
        fx.handle(shift_start(a));
        assert!(fx.canvas.paint_state().drag_active, "框选抑制平移");
        fx.handle(shift_release(a));
        assert!(!fx.canvas.paint_state().drag_active);
    }

    #[test]
    fn degenerate_inputs_do_not_panic_or_mutate() {
        // 相机 scale = 0 / NaN：回落到有效 scale、吸附容差 0（不吸附）、不 panic。
        for bad_scale in [0.0, f64::NAN] {
            let mut fx = EpochFixture::new("degenerate_scale");
            fx.editor.set_geometry_edit_for_test(true);
            fx.camera.scale = bad_scale;
            fx.handle(fx.press([100.0, 0.0]));
            assert_eq!(fx.canvas.paint_state().geometry_point, Some(1), "scale={bad_scale}");
            fx.handle(fx.drag([101.0, 29.0]));
            let world = fx.camera.screen_to_world(fx.screen([101.0, 29.0]), fx.rect);
            assert!(world[0].is_finite() && world[1].is_finite());
            let pts = fx.editor.geometry_draft().unwrap().1;
            assert!((pts[1].x - world[0]).abs() < 1e-6 && (pts[1].y - world[1]).abs() < 1e-6, "容差 0 时不得吸附: {:?} vs {world:?}", (pts[1].x, pts[1].y));
            fx.handle(fx.release([101.0, 29.0]));
            assert_eq!(fx.canvas.paint_state().geometry_point, None);
        }
        // NaN 指针的框选：不 panic、不选中、不压撤销。
        let mut fx = EpochFixture::new("degenerate_nan_box");
        fx.editor.set_node_edit_for_test(true);
        let nan = egui::Pos2::new(f32::NAN, f32::NAN);
        fx.handle(CanvasInput { pointer: Some(nan), press_origin: Some(nan), drag_started: true, shift: true, ..Default::default() });
        fx.handle(shift_drag(nan));
        fx.handle(shift_release(nan));
        assert!(fx.canvas.paint_state().node_box.is_none());
        assert!(fx.canvas.paint_state().selected_nodes.is_empty());
        assert!(!fx.editor.can_undo());
        // 无指针 / NaN 指针的右键与双击：不 panic、不改模型。
        let mut fx = EpochFixture::new("degenerate_pointer");
        fx.editor.set_car_route_picking(true);
        fx.editor.set_canvas_rsu_add(true);
        let out = fx.handle(right_click(None));
        assert_eq!(out.select_at, None);
        assert!(fx.editor.error.is_none());
        assert_eq!(fx.editor.canvas_car_route_state().unwrap().car_routes.len(), 1);
        let out = fx.handle(CanvasInput { double_clicked: true, ..Default::default() });
        assert!(out.fit_view);
        fx.editor.error = None;
        fx.handle(right_click(Some(nan)));
        assert!(fx.editor.error.as_deref().is_some_and(|e| e.contains("未命中路段")), "{:?}", fx.editor.error);
        assert_eq!(fx.editor.canvas_car_route_state().unwrap().car_routes.len(), 1);
        // 拖拽启动帧无指针：不启动、不压撤销。
        let mut fx = all_tools_fixture("degenerate_no_pointer");
        fx.handle(CanvasInput { pointer: None, press_origin: None, drag_started: true, shift: true, ..Default::default() });
        assert!(!fx.canvas.paint_state().drag_active);
        assert!(!fx.editor.can_undo());
    }
}
