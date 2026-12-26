//! 画布指针交互控制器：工具状态、拖拽生命周期、框选、准入互斥与复位。
//!
//! 本模块把原先散落在 [`crate::app`] 与 [`crate::road_editor`] 之间的画布指针交互状态机收进
//! 一个深模块：[`CanvasInteraction`] 拥有当前活跃拖拽（单槽，同一时刻至多一个工具）与已提交
//! 的节点框选选择；[`CanvasInput`] / [`CanvasFrame`] 是 `GuiApp` 每帧翻译的只读输入，
//! [`CanvasOutcome`] / [`CanvasPaintState`] 是控制器回给 `GuiApp` 的相机动作与绘制状态。
//!
//! `RoadEditor` 仍拥有模型、会话、撤销栈与 `DragSession` 快照：控制器只调用既有语义命令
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

/// 画布指针交互控制器。
///
/// 拥有：单槽活跃拖拽、已提交的框选节点选择；每帧 [`Self::handle`] 把输入翻译成对
/// [`RoadEditor`] 的语义命令；[`Self::reset`] 按原因清瞬态；[`Self::paint_state`] 给绘制层
/// 与平移抑制提供读模型。
#[derive(Debug, Default)]
pub struct CanvasInteraction {
    active: ActiveDrag,
    selected_nodes: Vec<i32>,
}

/// 几何拖拽吸附容差（世界米）：屏幕 12 px 换算；相机 scale 非有限或 ≤0 时为 0（不吸附）。
pub fn geometry_snap_tolerance(scale: f64) -> f64 {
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
}
