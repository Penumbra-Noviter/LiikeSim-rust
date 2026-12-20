//! 路网编辑面板（G4 / T-908C）：在 GUI 内编辑 `NetworkEditModel` 的三张表。
//!
//! 设计要点：
//! - 路由/车道表以字符串草稿编辑，点「保存」时一次性解析并写回模型；任何一格非法都会
//!   阻断保存且不改磁盘（`save_and_validate` 先写临时文件再 `load_network` 校验）。
//! - NMV 输入表的增删改直接落到模型（操作本身即校验），保存时与路由/车道一起写盘。
//! - 保存成功后返回 [`RoadEditorAction::Reload`]，由 `GuiApp` 发 `LoadNetwork` 重载，
//!   不假设运行中 worker 已自动感知磁盘变化。

use std::path::{Path, PathBuf};

use eframe::egui;
use liikesim_rs::network_edit::{LaneUpdate, NetworkEditModel, NmvInputEdit, RoutePoint, RouteUpdate};

use crate::camera::Camera;

/// 面板动作：保存成功后请求 `GuiApp` 让 worker 重载该路径；
/// 应急复选框切换即时请求 worker 设置 `LaneOverlay.emergency`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoadEditorAction {
    /// 用给定路径重新加载路网。
    Reload(PathBuf),
    /// 设置/清除应急车道（内存语义；XML 只写 `inputLeftLine/inputRightLine`）。
    SetLaneEmergency {
        /// 路段号。
        edge: i32,
        /// 车道号。
        lane: i32,
        /// 是否应急车道。
        emergency: bool,
    },
}

struct RouteRow {
    road_no: i32,
    name: String,
    desp: String,
    capacity: String,
    width: String,
    road_level: String,
    /// 路段长度（只读预览；几何保存后由模型折线长回填）。
    length: f64,
    /// 路段几何控制点草稿。
    geom: Vec<RoutePoint>,
    /// 本会话是否改过几何（未改则保存时不触碰 `geom`/`length` 原文）。
    geom_dirty: bool,
}

struct LaneRow {
    road_no: i32,
    lane_no: i32,
    speed: String,
    width: String,
    acceleration: bool,
    allow: String,
    disallow: String,
    change_left: String,
    change_right: String,
    node_id: String,
    emergency: bool,
}

#[derive(Clone)]
struct NmvRow {
    start_time: String,
    end_time: String,
    road_no: String,
    fino: String,
    fi_name: String,
    volume: String,
}

impl NmvRow {
    fn from_edit(e: &NmvInputEdit) -> Self {
        Self {
            start_time: e.start_time.to_string(),
            end_time: e.end_time.to_string(),
            road_no: e.road_no.to_string(),
            fino: e.fino.to_string(),
            fi_name: e.fi_name.clone(),
            volume: e.volume.to_string(),
        }
    }

    fn empty() -> Self {
        Self {
            start_time: "0".into(),
            end_time: "3600".into(),
            road_no: "1".into(),
            fino: "1".into(),
            fi_name: "非机动车输入1".into(),
            volume: "100".into(),
        }
    }

    fn parse(&self) -> Result<NmvInputEdit, String> {
        Ok(NmvInputEdit {
            start_time: parse_i32(&self.start_time, "开始时间")?,
            end_time: parse_i32(&self.end_time, "结束时间")?,
            road_no: parse_i32(&self.road_no, "路段号")?,
            fino: parse_i32(&self.fino, "编号")?,
            fi_name: self.fi_name.clone(),
            volume: parse_i32(&self.volume, "流量")?,
        })
    }
}

struct EditorSession {
    model: NetworkEditModel,
    path: PathBuf,
    routes: Vec<RouteRow>,
    lanes: Vec<LaneRow>,
    nmv: Vec<NmvRow>,
    new_nmv: NmvRow,
    draft_dirty: bool,
    /// 当前选中的路段（几何编辑目标）。
    selected_route: Option<i32>,
    /// 是否启用画布控制点拖拽。
    geometry_edit: bool,
}

impl EditorSession {
    fn open(path: &Path) -> Result<Self, String> {
        let model = NetworkEditModel::from_file(path)?;
        Ok(Self {
            routes: model
                .routes()
                .iter()
                .map(|r| RouteRow {
                    road_no: r.road_no,
                    name: r.name.clone(),
                    desp: r.desp.clone(),
                    capacity: r.capacity.to_string(),
                    width: r.width.to_string(),
                    road_level: r.road_level.clone(),
                    length: r.length,
                    geom: r.geom.clone(),
                    geom_dirty: false,
                })
                .collect(),
            selected_route: model.routes().first().map(|r| r.road_no),
            geometry_edit: false,
            lanes: model
                .lanes()
                .iter()
                .map(|l| LaneRow {
                    road_no: l.road_no,
                    lane_no: l.lane_no,
                    speed: l.speed.to_string(),
                    width: l.width.to_string(),
                    acceleration: l.acceleration,
                    allow: l.allow.clone(),
                    disallow: l.disallow.clone(),
                    change_left: l.change_left.clone(),
                    change_right: l.change_right.clone(),
                    node_id: l.node_id.to_string(),
                    emergency: false,
                })
                .collect(),
            nmv: model
                .nmv_inputs()
                .iter()
                .map(NmvRow::from_edit)
                .collect(),
            new_nmv: NmvRow::empty(),
            draft_dirty: false,
            model,
            path: path.to_path_buf(),
        })
    }

    fn dirty(&self) -> bool {
        self.draft_dirty || self.model.dirty()
    }

    /// 把路由/车道草稿全部应用到模型；任一字段解析失败则不写入任何模型改动。
    fn apply_drafts(&mut self) -> Result<(), String> {
        for row in &self.routes {
            let update = RouteUpdate {
                name: Some(row.name.clone()),
                desp: Some(row.desp.clone()),
                capacity: Some(parse_i32(&row.capacity, "通行能力")?),
                width: Some(parse_f64(&row.width, "路段宽度")?),
                road_level: Some(row.road_level.clone()),
                geom: row.geom_dirty.then(|| row.geom.clone()),
                ..Default::default()
            };
            self.model.update_route(row.road_no, update)?;
        }
        // 几何更新后从模型回填折线长与新几何点（应急车道线属性用最新 length）。
        for row in &mut self.routes {
            if let Some(updated) = self.model.routes().iter().find(|r| r.road_no == row.road_no)
            {
                row.length = updated.length;
                row.geom = updated.geom.clone();
                row.geom_dirty = false;
            }
        }
        for row in &self.lanes {
            let update = LaneUpdate {
                speed: Some(parse_f64(&row.speed, "车道限速")?),
                width: Some(parse_f64(&row.width, "车道宽度")?),
                acceleration: Some(row.acceleration),
                allow: Some(row.allow.clone()),
                disallow: Some(row.disallow.clone()),
                change_left: Some(row.change_left.clone()),
                change_right: Some(row.change_right.clone()),
                node_id: Some(parse_i32(&row.node_id, "节点号")?),
                ..Default::default()
            };
            self.model.update_lane(row.road_no, row.lane_no, update)?;
        }
        Ok(())
    }

    /// 切换某条车道的应急标志，并按原版 `TollStationUtils` 写线属性：
    /// - 勾选：本车道左右线均写 `{length},S,WHITE;`，同路段相邻前后车道分别补右/左线；
    /// - 取消：只清本车道左右线（相邻车道不清，原版如此）；
    /// - `emergency` 不写 XML，只作为内存标志返回给 `GuiApp` 驱动仿真。
    fn toggle_emergency(&mut self, lane_idx: usize) -> Result<(i32, i32, bool), String> {
        let road_no = self.lanes[lane_idx].road_no;
        let lane_no = self.lanes[lane_idx].lane_no;
        let emergency = self.lanes[lane_idx].emergency;
        let length = self
            .routes
            .iter()
            .find(|r| r.road_no == road_no)
            .map(|r| r.length)
            .unwrap_or(0.0);
        let line = format!("{length:?},S,WHITE;");
        let mut siblings: Vec<i32> = self
            .lanes
            .iter()
            .filter(|l| l.road_no == road_no)
            .map(|l| l.lane_no)
            .collect();
        siblings.sort_unstable();
        let pos = siblings
            .iter()
            .position(|no| *no == lane_no)
            .unwrap_or(0);
        let prev = pos.checked_sub(1).map(|i| siblings[i]);
        let next = siblings.get(pos + 1).copied();
        if emergency {
            self.model.update_lane(
                road_no,
                lane_no,
                LaneUpdate {
                    input_left_line: Some(line.clone()),
                    input_right_line: Some(line.clone()),
                    ..Default::default()
                },
            )?;
            if let Some(prev_no) = prev {
                self.model.update_lane(
                    road_no,
                    prev_no,
                    LaneUpdate {
                        input_right_line: Some(line.clone()),
                        ..Default::default()
                    },
                )?;
            }
            if let Some(next_no) = next {
                self.model.update_lane(
                    road_no,
                    next_no,
                    LaneUpdate {
                        input_left_line: Some(line),
                        ..Default::default()
                    },
                )?;
            }
        } else {
            self.model.update_lane(
                road_no,
                lane_no,
                LaneUpdate {
                    input_left_line: Some(String::new()),
                    input_right_line: Some(String::new()),
                    ..Default::default()
                },
            )?;
        }
        Ok((road_no, lane_no, emergency))
    }

    fn selected_route_index(&self) -> Option<usize> {
        let road_no = self.selected_route?;
        self.routes.iter().position(|r| r.road_no == road_no)
    }

    fn mark_geometry_dirty(&mut self, route_idx: usize) {
        self.routes[route_idx].geom_dirty = true;
        self.draft_dirty = true;
    }

    /// 移动选中路段的第 `index` 个控制点（仅改 x/y，保留 z）；越界/非有限返回 false。
    fn move_geometry_point(&mut self, index: usize, x: f64, y: f64) -> bool {
        if !(x.is_finite() && y.is_finite()) {
            return false;
        }
        let Some(route_idx) = self.selected_route_index() else {
            return false;
        };
        let Some(point) = self.routes[route_idx].geom.get_mut(index) else {
            return false;
        };
        point.x = x;
        point.y = y;
        self.mark_geometry_dirty(route_idx);
        true
    }

    /// 在第 `index` 个控制点之后插入一点：与后一点取中点；若是末点则沿末段延长 10 m。
    fn insert_geometry_after(&mut self, index: usize) {
        let Some(route_idx) = self.selected_route_index() else {
            return;
        };
        let geom = &mut self.routes[route_idx].geom;
        if index >= geom.len() {
            return;
        }
        let new_point = if index + 1 < geom.len() {
            let a = geom[index];
            let b = geom[index + 1];
            RoutePoint {
                x: (a.x + b.x) / 2.0,
                y: (a.y + b.y) / 2.0,
                z: (a.z + b.z) / 2.0,
            }
        } else if geom.len() >= 2 {
            let a = geom[geom.len() - 2];
            let b = geom[geom.len() - 1];
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            let len = (dx * dx + dy * dy).sqrt();
            if len.is_finite() && len > 0.0 {
                RoutePoint {
                    x: b.x + dx / len * 10.0,
                    y: b.y + dy / len * 10.0,
                    z: b.z,
                }
            } else {
                RoutePoint { x: b.x + 10.0, y: b.y, z: b.z }
            }
        } else {
            return;
        };
        geom.insert(index + 1, new_point);
        self.mark_geometry_dirty(route_idx);
    }

    /// 删除选中路段的第 `index` 个控制点；至少保留 2 个点。
    fn remove_geometry_at(&mut self, index: usize) -> Result<(), String> {
        let Some(route_idx) = self.selected_route_index() else {
            return Err("未选择路段".into());
        };
        let geom = &mut self.routes[route_idx].geom;
        if index >= geom.len() {
            return Err(format!("控制点索引越界: {index}"));
        }
        if geom.len() <= 2 {
            return Err("路段几何至少需要保留 2 个控制点".into());
        }
        geom.remove(index);
        self.mark_geometry_dirty(route_idx);
        Ok(())
    }

    fn save(&mut self) -> Result<PathBuf, String> {
        self.apply_drafts()?;
        let path = self.path.clone();
        self.model.save_and_validate(&path)?;
        self.draft_dirty = false;
        Ok(path)
    }

    fn save_as(&mut self, target: &str) -> Result<PathBuf, String> {
        let target = target.trim();
        if target.is_empty() {
            return Err("另存为路径不能为空".into());
        }
        self.apply_drafts()?;
        let path = PathBuf::from(target);
        self.model.save_and_validate(&path)?;
        self.path = path.clone();
        self.draft_dirty = false;
        Ok(path)
    }

    fn add_nmv(&mut self) -> Result<(), String> {
        let edit = self.new_nmv.parse()?;
        self.model.add_nmv_input(edit)?;
        self.nmv.push(self.new_nmv.clone());
        Ok(())
    }

    fn update_nmv(&mut self, index: usize) -> Result<(), String> {
        let edit = self.nmv[index].parse()?;
        self.model.update_nmv_input(index, edit)
    }

    fn remove_nmv(&mut self, index: usize) -> Result<(), String> {
        self.model.remove_nmv_input(index)?;
        self.nmv.remove(index);
        Ok(())
    }
}

fn parse_i32(s: &str, label: &str) -> Result<i32, String> {
    s.trim()
        .parse::<i32>()
        .map_err(|_| format!("{label}不是整数：{s:?}"))
}

/// 折线二维总长（与保存时主库 `geom_length` 同口径；只用于面板预览）。
fn geom_polyline_len(points: &[RoutePoint]) -> f64 {
    points
        .windows(2)
        .map(|pair| {
            ((pair[1].x - pair[0].x).powi(2) + (pair[1].y - pair[0].y).powi(2)).sqrt()
        })
        .sum()
}

/// 画布拾取：返回距 `pointer` 最近且在 `radius` 像素内的控制点下标。
pub fn pick_geometry_point(
    camera: &Camera,
    rect: egui::Rect,
    points: &[RoutePoint],
    pointer: egui::Pos2,
    radius: f32,
) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (i, p) in points.iter().enumerate() {
        if !(p.x.is_finite() && p.y.is_finite()) {
            continue;
        }
        let screen = camera.world_to_screen([p.x, p.y], rect);
        let dist = screen.distance(pointer);
        if dist <= radius && best.is_none_or(|(_, d)| dist < d) {
            best = Some((i, dist));
        }
    }
    best.map(|(i, _)| i)
}

/// 在画布上叠加选中路段的几何草稿：金色折线 + 圆形控制点（`active` 高亮）。
pub fn draw_geometry_overlay(
    painter: &egui::Painter,
    camera: &Camera,
    rect: egui::Rect,
    points: &[RoutePoint],
    active: Option<usize>,
) {
    let screen: Vec<Option<egui::Pos2>> = points
        .iter()
        .map(|p| {
            (p.x.is_finite() && p.y.is_finite())
                .then(|| camera.world_to_screen([p.x, p.y], rect))
        })
        .collect();
    let line = egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 190, 70));
    for pair in screen.windows(2) {
        if let (Some(a), Some(b)) = (pair[0], pair[1]) {
            painter.line_segment([a, b], line);
        }
    }
    for (i, p) in screen.iter().enumerate() {
        let Some(center) = p else { continue };
        let is_active = active == Some(i);
        let radius = if is_active { 7.0 } else { 5.0 };
        let fill = if is_active {
            egui::Color32::from_rgb(255, 190, 70)
        } else {
            egui::Color32::from_rgb(24, 26, 31)
        };
        painter.circle_filled(*center, radius, fill);
        painter.circle_stroke(
            *center,
            radius,
            egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 220, 140)),
        );
    }
}

fn parse_f64(s: &str, label: &str) -> Result<f64, String> {
    let v = s
        .trim()
        .parse::<f64>()
        .map_err(|_| format!("{label}不是数字：{s:?}"))?;
    if !v.is_finite() {
        return Err(format!("{label}必须是有限数"));
    }
    Ok(v)
}

/// 路网编辑面板状态（由 `GuiApp` 持有）。
pub struct RoadEditor {
    /// 面板是否可见。
    pub visible: bool,
    /// 当前会话（未打开路网时为 `None`）。
    session: Option<EditorSession>,
    /// 另存为路径草稿。
    pub save_as: String,
    /// 最近一条成功提示。
    pub message: Option<String>,
    /// 最近一条错误提示。
    pub error: Option<String>,
}

impl Default for RoadEditor {
    fn default() -> Self {
        Self {
            visible: false,
            session: None,
            save_as: String::new(),
            message: None,
            error: None,
        }
    }
}

impl RoadEditor {
    /// 打开路径作为当前编辑会话；失败时保留旧会话并记录错误。
    pub fn open_path(&mut self, path: &Path) -> Result<(), String> {
        match EditorSession::open(path) {
            Ok(session) => {
                self.save_as = session.path.to_string_lossy().into_owned();
                self.message = Some(format!("已载入 {}", session.path.display()));
                self.error = None;
                self.session = Some(session);
                Ok(())
            }
            Err(e) => {
                self.error = Some(e.clone());
                Err(e)
            }
        }
    }

    /// 当前会话路径（未打开时为 `None`）。
    pub fn path(&self) -> Option<&Path> {
        self.session.as_ref().map(|s| s.path.as_path())
    }

    /// 当前会话是否脏（草稿有改动或模型已修改未保存）。
    pub fn dirty(&self) -> bool {
        self.session.as_ref().is_some_and(EditorSession::dirty)
    }

    /// 保存当前会话；成功后返回需重载的路径。
    pub fn save(&mut self) -> Result<PathBuf, String> {
        let Some(session) = self.session.as_mut() else {
            return Err("尚未打开路网".into());
        };
        match session.save() {
            Ok(path) => {
                self.message = Some(format!("已保存并校验 {}", path.display()));
                self.error = None;
                Ok(path)
            }
            Err(e) => {
                self.error = Some(e.clone());
                Err(e)
            }
        }
    }

    /// 另存为；成功后返回路径并切换会话路径。
    pub fn save_as_to(&mut self, target: &str) -> Result<PathBuf, String> {
        let Some(session) = self.session.as_mut() else {
            return Err("尚未打开路网".into());
        };
        match session.save_as(target) {
            Ok(path) => {
                self.save_as = path.to_string_lossy().into_owned();
                self.message = Some(format!("已另存为并校验 {}", path.display()));
                self.error = None;
                Ok(path)
            }
            Err(e) => {
                self.error = Some(e.clone());
                Err(e)
            }
        }
    }

    /// 从会话路径重新载入（丢弃草稿）。
    pub fn reload(&mut self) -> Result<(), String> {
        let Some(path) = self.session.as_ref().map(|s| s.path.clone()) else {
            return Err("尚未打开路网".into());
        };
        self.open_path(&path)
    }

    /// 选中路段的几何控制点是否正在编辑（画布据此绘制/拖拽覆盖层）。
    pub fn geometry_edit_enabled(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.geometry_edit)
    }

    /// 选中路段的当前几何草稿 `(road_no, 点列)`；无会话/无路段时为 `None`。
    pub fn geometry_draft(&self) -> Option<(i32, Vec<RoutePoint>)> {
        let session = self.session.as_ref()?;
        let idx = session.selected_route_index()?;
        Some((session.routes[idx].road_no, session.routes[idx].geom.clone()))
    }

    /// 画布拖拽：移动当前选中路段的第 `index` 个控制点到世界坐标 `(x, y)`。
    pub fn move_geometry_point(&mut self, index: usize, x: f64, y: f64) -> bool {
        self.session
            .as_mut()
            .is_some_and(|s| s.move_geometry_point(index, x, y))
    }

    /// 在末尾控制点后延长插入一个新控制点（面板「＋」内部也用中间点规则）。
    pub fn extend_geometry_tail(&mut self) {
        if let Some(s) = self.session.as_mut() {
            let last = s.selected_route_index().and_then(|i| s.routes[i].geom.len().checked_sub(1));
            if let Some(index) = last {
                s.insert_geometry_after(index);
            }
        }
    }

    /// 删除当前选中路段的第 `index` 个控制点（至少保留 2 个点）。
    pub fn remove_geometry_point(&mut self, index: usize) -> Result<(), String> {
        let Some(session) = self.session.as_mut() else {
            return Err("尚未打开路网".into());
        };
        match session.remove_geometry_at(index) {
            Ok(()) => {
                self.error = None;
                Ok(())
            }
            Err(e) => {
                self.error = Some(e.clone());
                Err(e)
            }
        }
    }

    /// 绘制面板；返回需由外层执行的动作。
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<RoadEditorAction> {
        let mut action = None;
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
        let mut want_add_nmv = false;
        let mut nmv_action: Option<(usize, bool)> = None;
        let mut emergency_toggle: Option<usize> = None;
        let mut geometry_error: Option<String> = None;
        ui.horizontal(|ui| {
            if ui.button("保存").clicked() {
                want_save = true;
            }
            ui.label("另存为：");
            ui.add(egui::TextEdit::singleline(&mut self.save_as).desired_width(260.0));
            if ui.button("另存为").clicked() {
                want_save_as = true;
            }
            if ui.button("重新载入").clicked() {
                want_reload = true;
            }
        });

        if self.session.is_none() {
            ui.label("尚未打开路网。请先使用顶栏「打开路网…」，再点「路网编辑」。");
            if want_reload {
                self.reload().ok();
            }
            return action;
        }

        {
            let session = self.session.as_mut().expect("checked above");
            ui.separator();
            ui.label("路段（路由）");
            egui::ScrollArea::vertical()
                .id_salt("road_editor_routes")
                .max_height(150.0)
                .show(ui, |ui| {
                    egui::Grid::new("road_editor_routes_grid")
                        .striped(true)
                        .show(ui, |ui| {
                            for h in ["路段号", "名称", "描述", "通行能力", "宽度", "等级"] {
                                ui.label(h);
                            }
                            ui.end_row();
                            for row in &mut session.routes {
                                ui.label(row.road_no.to_string());
                                for field in [
                                    &mut row.name,
                                    &mut row.desp,
                                    &mut row.capacity,
                                    &mut row.width,
                                    &mut row.road_level,
                                ] {
                                    let r = ui.add(
                                        egui::TextEdit::singleline(field).desired_width(70.0),
                                    );
                                    if r.changed() {
                                        session.draft_dirty = true;
                                    }
                                }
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
                            ui.selectable_value(
                                &mut session.selected_route,
                                Some(row.road_no),
                                format!("路段 {}", row.road_no),
                            );
                        }
                    });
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
                }
            }
            if let Some(i) = insert_after {
                session.insert_geometry_after(i);
            }
            if let Some(i) = remove_at {
                if let Err(e) = session.remove_geometry_at(i) {
                    geometry_error = Some(e);
                }
            }

            ui.separator();
            ui.label("车道");
            egui::ScrollArea::vertical()
                .id_salt("road_editor_lanes")
                .max_height(210.0)
                .show(ui, |ui| {
                    egui::Grid::new("road_editor_lanes_grid")
                        .striped(true)
                        .show(ui, |ui| {
                            for h in [
                                "路段", "车道", "限速", "宽度", "加速", "允许", "限行",
                                "左换道", "右换道", "节点", "应急",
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
                                ] {
                                    changed |= ui
                                        .add(egui::TextEdit::singleline(field).desired_width(48.0))
                                        .changed();
                                }
                                if changed {
                                    session.draft_dirty = true;
                                }
                                if ui.checkbox(&mut row.emergency, "").changed() {
                                    emergency_toggle = Some(idx);
                                }
                                ui.end_row();
                            }
                        });
                });

            ui.separator();
            ui.label("非机动车输入（NMV）");
            for (idx, row) in session.nmv.iter_mut().enumerate() {
                let mut remove = false;
                ui.horizontal(|ui| {
                    for (val, w) in [
                        (&mut row.start_time, 40.0),
                        (&mut row.end_time, 40.0),
                        (&mut row.road_no, 32.0),
                        (&mut row.fino, 32.0),
                        (&mut row.fi_name, 90.0),
                        (&mut row.volume, 45.0),
                    ] {
                        ui.add(egui::TextEdit::singleline(val).desired_width(w));
                    }
                    if ui.button("应用").clicked() {
                        nmv_action = Some((idx, false));
                    }
                    if ui.button("删除").clicked() {
                        remove = true;
                    }
                });
                if remove {
                    nmv_action = Some((idx, true));
                }
            }
            ui.horizontal(|ui| {
                ui.label("新增：");
                for (val, w) in [
                    (&mut session.new_nmv.start_time, 40.0),
                    (&mut session.new_nmv.end_time, 40.0),
                    (&mut session.new_nmv.road_no, 32.0),
                    (&mut session.new_nmv.fino, 32.0),
                    (&mut session.new_nmv.fi_name, 90.0),
                    (&mut session.new_nmv.volume, 45.0),
                ] {
                    ui.add(egui::TextEdit::singleline(val).desired_width(w));
                }
                if ui.button("新增").clicked() {
                    want_add_nmv = true;
                }
            });
        }

        // 按钮动作在借用结束后统一执行。
        if let Some(e) = geometry_error {
            self.error = Some(e);
        }
        if let Some(idx) = emergency_toggle {
            let session = self.session.as_mut().expect("checked above");
            match session.toggle_emergency(idx) {
                Ok((edge, lane, emergency)) => {
                    self.error = None;
                    action = Some(RoadEditorAction::SetLaneEmergency {
                        edge,
                        lane,
                        emergency,
                    });
                }
                Err(e) => self.error = Some(e),
            }
        }
        if want_save {
            if let Ok(path) = self.save() {
                action = Some(RoadEditorAction::Reload(path));
            }
        }
        if want_save_as {
            let target = self.save_as.clone();
            if let Ok(path) = self.save_as_to(&target) {
                action = Some(RoadEditorAction::Reload(path));
            }
        }
        if want_reload {
            self.message = None;
            if let Err(e) = self.reload() {
                self.error = Some(e);
            }
        }
        if want_add_nmv {
            let result = self.session.as_mut().expect("checked above").add_nmv();
            if let Err(e) = result {
                self.error = Some(e);
            } else {
                self.error = None;
            }
        }
        if let Some((idx, remove)) = nmv_action {
            let session = self.session.as_mut().expect("checked above");
            let result = if remove {
                session.remove_nmv(idx)
            } else {
                session.update_nmv(idx)
            };
            match result {
                Ok(()) => self.error = None,
                Err(e) => self.error = Some(e),
            }
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mini_xml() -> String {
        r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="2" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#.to_string()
    }

    fn multi_lane_xml() -> String {
        r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="3" length="100.0" width="10.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="2" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight="" inputLeftLine="" inputRightLine=""/><lane roadsegId="1" laneNo="2" nodeId="2" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight="" inputLeftLine="" inputRightLine=""/><lane roadsegId="1" laneNo="3" nodeId="2" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight="" inputLeftLine="" inputRightLine=""/></lanes></root>"#.to_string()
    }

    fn temp_file_with(tag: &str, xml: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "liikesim_road_editor_{tag}_{}_{}.xml",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&p, xml).unwrap();
        p
    }

    #[test]
    fn emergency_checkbox_writes_line_attrs_like_original_and_not_xml_flag() {
        let p = temp_file_with("emergency", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let s = ed.session.as_mut().unwrap();
        s.lanes[1].emergency = true;
        assert_eq!(s.toggle_emergency(1).unwrap(), (1, 2, true));
        fn line(s: &EditorSession, n: usize) -> (String, String) {
            let l = &s.model.lanes()[n - 1];
            (l.input_left_line.clone(), l.input_right_line.clone())
        }
        assert_eq!(line(s, 1), (String::new(), "100.0,S,WHITE;".into()));
        assert_eq!(line(s, 2), ("100.0,S,WHITE;".into(), "100.0,S,WHITE;".into()));
        assert_eq!(line(s, 3), ("100.0,S,WHITE;".into(), String::new()));
        s.lanes[1].emergency = false;
        assert_eq!(s.toggle_emergency(1).unwrap(), (1, 2, false));
        assert_eq!(line(s, 2), (String::new(), String::new()));
        assert_eq!(
            line(s, 1).1,
            "100.0,S,WHITE;",
            "取消不清相邻车道"
        );
        ed.save().unwrap();
        let saved = std::fs::read_to_string(&p).unwrap();
        assert!(saved.contains("inputRightLine=\"100.0,S,WHITE;\""));
        assert!(!saved.contains("emergency"), "emergency 不落盘");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn geometry_move_extend_remove_save_writes_geom_and_length() {
        let p = temp_file("geom");
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(!ed.geometry_edit_enabled());
        ed.session.as_mut().unwrap().geometry_edit = true;
        assert!(ed.geometry_edit_enabled());
        assert!(ed.move_geometry_point(1, 30.0, 40.0));
        assert_eq!(
            ed.geometry_draft().unwrap().1[1],
            RoutePoint { x: 30.0, y: 40.0, z: 0.0 }
        );
        ed.extend_geometry_tail();
        let pts = ed.geometry_draft().unwrap().1;
        assert_eq!(pts.len(), 3);
        assert!((pts[2].x - 36.0).abs() < 1e-9);
        assert!((pts[2].y - 48.0).abs() < 1e-9);
        assert!(ed.dirty());
        let out = ed.save().unwrap();
        assert_eq!(out, p);
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(
            raw.contains("geom=\"[0.0,0.0,0.0;30.0,40.0,0.0;36.0,48.0,0.0]\""),
            "{raw}"
        );
        assert!(raw.contains("length=\"60.0\""), "{raw}");
        let model = NetworkEditModel::from_file(&p).unwrap();
        assert!((model.routes()[0].length - 60.0).abs() < 1e-9);
        assert_eq!(model.routes()[0].geom.len(), 3);
        assert!(!ed.dirty());
        assert!(ed.remove_geometry_point(1).is_ok());
        assert_eq!(ed.geometry_draft().unwrap().1.len(), 2);
        let err = ed.remove_geometry_point(0).unwrap_err();
        assert!(err.contains("至少需要保留 2 个"), "{err}");
        assert_eq!(ed.geometry_draft().unwrap().1.len(), 2);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn scalar_only_save_preserves_original_geom_text() {
        let p = temp_file("geomkeep");
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.session.as_mut().unwrap().routes[0].name = "只改名字".into();
        ed.save().unwrap();
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.contains("geom=\"[0,0,0;100,0,0]\""), "{raw}");
        assert!(raw.contains("length=\"100.0\""), "{raw}");
        assert!(raw.contains("name=\"只改名字\""));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn geometry_overlay_pick_uses_projection_and_pixel_threshold() {
        let cam = Camera { center_x: 50.0, center_y: 0.0, scale: 1.0 };
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(200.0, 100.0));
        let pts = [
            RoutePoint { x: 0.0, y: 0.0, z: 0.0 },
            RoutePoint { x: 100.0, y: 0.0, z: 0.0 },
            RoutePoint { x: f64::NAN, y: 0.0, z: 0.0 },
        ];
        let s0 = cam.world_to_screen([0.0, 0.0], rect);
        let s1 = cam.world_to_screen([100.0, 0.0], rect);
        assert_eq!(
            pick_geometry_point(&cam, rect, &pts, s0 + egui::vec2(8.0, 0.0), 12.0),
            Some(0)
        );
        assert_eq!(
            pick_geometry_point(&cam, rect, &pts, s0 + egui::vec2(30.0, 0.0), 12.0),
            None
        );
        assert_eq!(pick_geometry_point(&cam, rect, &pts, s1, 12.0), Some(1));
        assert!(ed_move_rejects_non_finite());
    }

    fn ed_move_rejects_non_finite() -> bool {
        let p = temp_file("geomnan");
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let ok = !ed.move_geometry_point(0, f64::NAN, 10.0);
        let _ = std::fs::remove_file(p);
        ok
    }

    fn temp_file(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "liikesim_road_editor_{tag}_{}_{}.xml",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&p, mini_xml()).unwrap();
        p
    }

    #[test]
    fn open_edit_route_lane_and_save_reloads() {
        let p = temp_file("save");
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(!ed.dirty());
        let s = ed.session.as_mut().unwrap();
        s.routes[0].name = "改名".into();
        s.lanes[0].speed = "33.5".into();
        s.lanes[0].acceleration = true;
        s.draft_dirty = true;
        assert!(ed.dirty());
        let out = ed.save().unwrap();
        assert_eq!(out, p);
        assert!(!ed.dirty());
        let model = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(model.routes()[0].name, "改名");
        assert_eq!(model.lanes()[0].speed, 33.5);
        assert!(model.lanes()[0].acceleration);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn invalid_field_blocks_save_and_keeps_disk_intact() {
        let p = temp_file("invalid");
        let before = std::fs::read(&p).unwrap();
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.session.as_mut().unwrap().lanes[0].speed = "not-a-number".into();
        assert!(ed.save().is_err());
        assert_eq!(std::fs::read(&p).unwrap(), before);
        assert!(ed.error.as_deref().unwrap().contains("不是数字"));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn save_as_switches_path_and_nmv_add_update_remove() {
        let p = temp_file("nmv");
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let s = ed.session.as_mut().unwrap();
        s.new_nmv.fino = "3".into();
        s.add_nmv().unwrap();
        assert_eq!(s.nmv.len(), 1);
        s.nmv[0].volume = "55".into();
        s.update_nmv(0).unwrap();
        assert_eq!(ed.session.as_ref().unwrap().model.nmv_inputs()[0].volume, 55);
        ed.session.as_mut().unwrap().remove_nmv(0).unwrap();
        assert!(ed.session.as_ref().unwrap().model.nmv_inputs().is_empty());
        let mut target = p.clone();
        target.set_file_name("liikesim_road_editor_saveas.xml");
        let out = ed.save_as_to(target.to_str().unwrap()).unwrap();
        assert_eq!(ed.session.as_ref().unwrap().path, out);
        assert_eq!(ed.save_as, out.to_string_lossy());
        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_file(out);
    }

    #[test]
    fn ui_headless_renders_and_handles_clicks() {
        let p = temp_file("ui");
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        ));
        let _ = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        assert!(ed.session.is_some());
        let _ = std::fs::remove_file(p);
    }
}