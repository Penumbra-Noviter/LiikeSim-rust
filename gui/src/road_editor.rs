//! 路网编辑面板（G4 / T-908C）：在 GUI 内编辑 `NetworkEditModel` 的三张表。
//!
//! 设计要点：
//! - 路由/车道表以字符串草稿编辑，点「保存」时一次性解析并写回模型；任何一格非法都会
//!   阻断保存且不改磁盘（`save_and_validate` 先写临时文件再 `load_network` 校验）。
//! - NMV 输入表的增删改直接落到模型（操作本身即校验），保存时与路由/车道一起写盘。
//! - 保存成功后返回 [`RoadEditorAction::Reload`]，由 `GuiApp` 发 `LoadNetwork` 重载，
//!   不假设运行中 worker 已自动感知磁盘变化。
//! - 会话持久化（ADR-19）：`persist_to`/`restore_from` 走显式路径，`persist_default`/
//!   `restore_default` 走 `editor_session::session_path()`；`flush_persistence` 由 `GuiApp`
//!   每帧防抖调用，退出路径 `flush_persistence_now` 强制写盘。

use std::path::{Path, PathBuf};

use eframe::egui;
use liikesim_rs::network_edit::{
    CapturePointEdit, CarInputEdit, CarRouteEdit, ConnectorKey, DroneRouteEdit, ExpectedSpeedEdit,
    GreenbeltEdit, LaneChangeMode, LaneUpdate, NetworkEditModel, NmvInputEdit, NodeEdit,
    PedAreaEdit, PedInputEdit, QueueCounterEdit, RouteEdit, RoutePoint, RouteUpdate, RsuEdit, SignalTimingEdit,
    StaticCarRouteEdit, TransectEdit, TrunkLineEdit, ZebraCrossingEdit, format_geom,
    parse_geom_text,
};

use crate::camera::Camera;
use liikesim_rs::sim::view::StaticView;

/// 车辆路径画布选线状态（供 `GuiApp` 绘制叠加层与显示提示）。
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasCarRouteState {
    /// 当前模型里的车辆路径（`<carRoutes>` 文档顺序）。
    pub car_routes: Vec<CarRouteEdit>,
    /// 与 `car_routes` 平行的静态路径列表。
    pub static_routes: Vec<Vec<StaticCarRouteEdit>>,
    /// 画布选线是否启用。
    pub picking: bool,
    /// 有效活动父编号；`None` 表示起点态（右键新建车辆路径）。
    pub active_parent: Option<i32>,
}

/// 画布右键选线的成功结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CarRoutePickOutcome {
    /// 新建了一条车辆路径（起点）。
    Started { car_route_no: i32 },
    /// 给活动父追加了一条静态路径（终点）。
    AddedStatic {
        car_route_no: i32,
        static_car_route_no: i32,
    },
}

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
    /// 撤销/重做后一次性同步所有车道的应急内存标志（幂等，不写 XML）。
    SyncLaneEmergency(Vec<(i32, i32, bool)>),
}

/// 编辑器有未保存修改时，关闭/收起的目标（面板内统一管理确认状态）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorCloseIntent {
    /// 收起左侧路网编辑面板。
    HidePanel,
    /// 退出应用窗口。
    ExitApp,
}

/// 脏关闭确认窗的用户选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorCloseChoice {
    /// 先保存再继续关闭。
    Save,
    /// 放弃修改并关闭。
    Discard,
    /// 取消关闭，留在编辑器。
    Cancel,
}

/// 关闭确认完成后的动作；由 `GuiApp` 执行窗口/面板与 worker 侧效果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorCloseOutcome {
    /// 收起面板；`reload` 为保存成功后需要发给 worker 重载的路径。
    HidePanel {
        /// 保存成功后要 `LoadNetwork` 的路径；放弃修改时为 `None`。
        reload: Option<PathBuf>,
    },
    /// 保存/放弃后退出应用窗口。
    ExitApp,
}

/// 启动恢复结果（ADR-19：自动恢复 + 失败提示，不做恢复确认对话框）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreOutcome {
    /// 没有持久化文件（静默）。
    None,
    /// 已恢复；携带可撤销/可重做步数。
    Restored {
        /// 恢复出的撤销栈深度。
        undo: usize,
        /// 恢复出的重做栈深度。
        redo: usize,
    },
    /// 文件存在但不可用（损坏/版本不符/路网文件缺失或被外部修改），已删除持久化文件。
    Discarded(String),
}

/// 编辑器 UI 产生的状态机命令（与绘制分离，可在无窗口测试中直接驱动）。
#[derive(Debug, Clone, PartialEq, Eq)]
enum EditorCommand {
    Undo,
    Redo,
    ChangeLaneNum { road_no: i32, delta: i32 },
    SelectConnector(usize),
    AddConnector,
    RemoveConnector,
    RebuildConnectors,
    ToggleEmergency(usize),
    AddNmv,
    UpdateNmv(usize),
    RemoveNmv(usize),
    AddCarInput,
    UpdateCarInput(usize),
    RemoveCarInput(usize),
    AddCapturePoint,
    UpdateCapturePoint(usize),
    RemoveCapturePoint(usize),
    AddRsu,
    UpdateRsu,
    RemoveRsu,
    AddGreenbelt,
    UpdateGreenbelt(usize),
    RemoveGreenbelt(usize),
    AddTransect,
    UpdateTransect(usize),
    RemoveTransect(usize),
    AddQueueCounter,
    UpdateQueueCounter(usize),
    RemoveQueueCounter(usize),
    AddExpectedSpeed,
    UpdateExpectedSpeed(usize),
    RemoveExpectedSpeed(usize),
    AddPedArea,
    UpdatePedArea(usize),
    RemovePedArea(usize),
    AddPedInput,
    UpdatePedInput(usize),
    RemovePedInput(usize),
    AddZebraCrossing,
    UpdateZebraCrossing(usize),
    RemoveZebraCrossing(usize),
    AddTrunkLine,
    UpdateTrunkLine,
    RemoveTrunkLine,
    AddDroneRoute,
    UpdateDroneRoute(usize),
    RemoveDroneRoute(usize),
    AddSignalTiming,
    UpdateSignalTiming(usize),
    RemoveSignalTiming(usize),
    ImportSignalTimingXml(String),
    ExportSignalTimingXml(String),
    AddCarRoute,
    UpdateCarRoute(usize),
    RemoveCarRoute(usize),
    AddStaticCarRoute(usize),
    UpdateStaticCarRoute(usize, usize),
    RemoveStaticCarRoute(usize, usize),
    RequestSavePreview,
    RequestSaveAsPreview(String),
    ConfirmSavePreview,
    RequestReload,
    RequestOpenRecent(PathBuf),
    ConfirmDiscard,
    CancelDiscard,
}

impl EditorCommand {
    /// 操作历史标签（顶栏「历史记录」显示用）。
    fn history_label(&self) -> &'static str {
        match self {
            EditorCommand::Undo => "撤销",
            EditorCommand::Redo => "重做",
            EditorCommand::ChangeLaneNum { .. } => "改车道数",
            EditorCommand::SelectConnector(_) => "选择连接器",
            EditorCommand::AddConnector => "新增连接器",
            EditorCommand::RemoveConnector => "删除连接器",
            EditorCommand::RebuildConnectors => "重建连接器",
            EditorCommand::ToggleEmergency(_) => "切换应急车道",
            EditorCommand::AddNmv => "新增非机动车输入",
            EditorCommand::UpdateNmv(_) => "修改非机动车输入",
            EditorCommand::RemoveNmv(_) => "删除非机动车输入",
            EditorCommand::AddCarInput => "新增车辆输入",
            EditorCommand::UpdateCarInput(_) => "修改车辆输入",
            EditorCommand::RemoveCarInput(_) => "删除车辆输入",
            EditorCommand::AddCapturePoint => "新增采集点",
            EditorCommand::UpdateCapturePoint(_) => "修改采集点",
            EditorCommand::RemoveCapturePoint(_) => "删除采集点",
            EditorCommand::AddRsu => "新增 RSU",
            EditorCommand::UpdateRsu => "修改 RSU",
            EditorCommand::RemoveRsu => "删除 RSU",
            EditorCommand::AddGreenbelt => "新增绿化带",
            EditorCommand::UpdateGreenbelt(_) => "修改绿化带",
            EditorCommand::RemoveGreenbelt(_) => "删除绿化带",
            EditorCommand::AddTransect => "新增断面",
            EditorCommand::UpdateTransect(_) => "修改断面",
            EditorCommand::RemoveTransect(_) => "删除断面",
            EditorCommand::AddQueueCounter => "新增排队计数器",
            EditorCommand::UpdateQueueCounter(_) => "修改排队计数器",
            EditorCommand::RemoveQueueCounter(_) => "删除排队计数器",
            EditorCommand::AddExpectedSpeed => "新增期望速度",
            EditorCommand::UpdateExpectedSpeed(_) => "修改期望速度",
            EditorCommand::RemoveExpectedSpeed(_) => "删除期望速度",
            EditorCommand::AddPedArea => "新增行人区",
            EditorCommand::UpdatePedArea(_) => "修改行人区",
            EditorCommand::RemovePedArea(_) => "删除行人区",
            EditorCommand::AddPedInput => "新增行人输入",
            EditorCommand::UpdatePedInput(_) => "修改行人输入",
            EditorCommand::RemovePedInput(_) => "删除行人输入",
            EditorCommand::AddZebraCrossing => "新增斑马线",
            EditorCommand::UpdateZebraCrossing(_) => "修改斑马线",
            EditorCommand::RemoveZebraCrossing(_) => "删除斑马线",
            EditorCommand::AddTrunkLine => "新增干线",
            EditorCommand::UpdateTrunkLine => "修改干线",
            EditorCommand::RemoveTrunkLine => "删除干线",
            EditorCommand::AddDroneRoute => "新增无人机航线",
            EditorCommand::UpdateDroneRoute(_) => "修改无人机航线",
            EditorCommand::RemoveDroneRoute(_) => "删除无人机航线",
            EditorCommand::AddSignalTiming => "新增信号配时",
            EditorCommand::UpdateSignalTiming(_) => "修改信号配时",
            EditorCommand::RemoveSignalTiming(_) => "删除信号配时",
            EditorCommand::ImportSignalTimingXml(_) => "导入信号配时 XML",
            EditorCommand::ExportSignalTimingXml(_) => "导出信号配时 XML",
            EditorCommand::AddCarRoute => "新增车辆路径",
            EditorCommand::UpdateCarRoute(_) => "修改车辆路径",
            EditorCommand::RemoveCarRoute(_) => "删除车辆路径",
            EditorCommand::AddStaticCarRoute(_) => "新增静态车辆路径",
            EditorCommand::UpdateStaticCarRoute(_, _) => "修改静态车辆路径",
            EditorCommand::RemoveStaticCarRoute(_, _) => "删除静态车辆路径",
            EditorCommand::RequestSavePreview => "保存预览",
            EditorCommand::RequestSaveAsPreview(_) => "另存为预览",
            EditorCommand::ConfirmSavePreview => "保存",
            EditorCommand::RequestReload => "重载路网",
            EditorCommand::RequestOpenRecent(_) => "打开最近路网",
            EditorCommand::ConfirmDiscard => "放弃修改",
            EditorCommand::CancelDiscard => "取消放弃修改",
        }
    }
}

/// 路段搜索匹配：空/空白匹配全部；否则 `road_no` 十进制子串或 `name`（不区分大小写）包含查询串。
fn route_matches_query(row: &RouteRow, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    row.road_no.to_string().contains(&query) || row.name.to_lowercase().contains(&query)
}

/// 单条命令执行后的副作用汇总。
#[derive(Debug, Default)]
struct CommandOutcome {
    action: Option<RoadEditorAction>,
    /// 本命令已自行管理撤销步（如 `transact` 内部 `push_undo`）：帧末不再额外压栈。
    history_barrier: bool,
    /// 模型/草稿状态已实际变更（用于帧末撤销压栈与操作历史记录；失败为 `false`）。
    mutated: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct RouteRow {
    road_no: i32,
    name: String,
    desp: String,
    capacity: String,
    width: String,
    road_level: String,
    /// 路段车道数（只读展示；由「＋/－」按钮经模型 `set_lane_num` 改变）。
    lane_num: String,
    /// 路段长度（只读预览；几何保存后由模型折线长回填）。
    length: f64,
    /// 路段几何控制点草稿。
    geom: Vec<RoutePoint>,
    /// 本会话是否改过几何（未改则保存时不触碰 `geom`/`length` 原文）。
    geom_dirty: bool,
}

#[derive(Clone, Debug, PartialEq)]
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

#[derive(Clone, Debug, PartialEq)]
struct NmvRow {
    start_time: String,
    end_time: String,
    road_no: String,
    fino: String,
    fi_name: String,
    volume: String,
}

/// 节点坐标草稿行（只承载 `<node x/y/z>` 元数据，不联动路段几何）。
#[derive(Clone, Debug, PartialEq)]
struct NodeRow {
    num: i32,
    x: String,
    y: String,
    z: String,
}

impl NodeRow {
    fn from_edit(node: &NodeEdit) -> Self {
        Self {
            num: node.num,
            x: node.x.to_string(),
            y: node.y.to_string(),
            z: node.z.to_string(),
        }
    }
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

/// 车辆输入（`<carInput>`）草稿行：字段 string 化，应用时解析并交由模型校验。
#[derive(Clone, Debug, PartialEq)]
struct CarInputRow {
    cino: String,
    ci_name: String,
    road_no: String,
    node_id: String,
    start_time: String,
    end_time: String,
    volume: String,
    big_car_ratio: String,
    mid_car_ratio: String,
    small_car_ratio: String,
}

impl CarInputRow {
    fn from_edit(e: &CarInputEdit) -> Self {
        Self {
            cino: e.cino.to_string(),
            ci_name: e.ci_name.clone(),
            road_no: e.road_no.to_string(),
            node_id: e.node_id.to_string(),
            start_time: e.start_time.to_string(),
            end_time: e.end_time.to_string(),
            volume: e.volume.to_string(),
            big_car_ratio: e.big_car_ratio.clone(),
            mid_car_ratio: e.mid_car_ratio.clone(),
            small_car_ratio: e.small_car_ratio.clone(),
        }
    }

    fn empty() -> Self {
        Self {
            cino: "1".into(),
            ci_name: "车辆输入1".into(),
            road_no: "1".into(),
            node_id: "0".into(),
            start_time: "0".into(),
            end_time: "3600".into(),
            volume: "100".into(),
            big_car_ratio: "0%".into(),
            mid_car_ratio: "0%".into(),
            small_car_ratio: "100%".into(),
        }
    }

    fn parse(&self) -> Result<CarInputEdit, String> {
        Ok(CarInputEdit {
            cino: parse_i32(&self.cino, "车辆输入编号")?,
            ci_name: self.ci_name.clone(),
            road_no: parse_i32(&self.road_no, "路段号")?,
            node_id: parse_i32(&self.node_id, "节点号")?,
            start_time: parse_f64(&self.start_time, "开始时间")?,
            end_time: parse_f64(&self.end_time, "结束时间")?,
            volume: parse_f64(&self.volume, "流量")?,
            big_car_ratio: self.big_car_ratio.clone(),
            mid_car_ratio: self.mid_car_ratio.clone(),
            small_car_ratio: self.small_car_ratio.clone(),
        })
    }
}

/// 数据采集点（`<capturePoint>`）草稿行。
#[derive(Clone, Debug, PartialEq)]
struct CapturePointRow {
    dc_no: String,
    dc_name: String,
    location: String,
    node_id: String,
    road_no: String,
    lane_no: String,
}

impl CapturePointRow {
    fn from_edit(e: &CapturePointEdit) -> Self {
        Self {
            dc_no: e.dc_no.to_string(),
            dc_name: e.dc_name.clone(),
            location: e.location.to_string(),
            node_id: e.node_id.to_string(),
            road_no: e.road_no.to_string(),
            lane_no: e.lane_no.to_string(),
        }
    }

    fn empty() -> Self {
        Self {
            dc_no: "1".into(),
            dc_name: "采集点1".into(),
            location: "0".into(),
            node_id: "0".into(),
            road_no: "1".into(),
            lane_no: "1".into(),
        }
    }

    fn parse(&self) -> Result<CapturePointEdit, String> {
        Ok(CapturePointEdit {
            dc_no: parse_i32(&self.dc_no, "采集点编号")?,
            dc_name: self.dc_name.clone(),
            location: parse_f64(&self.location, "位置")?,
            node_id: parse_i32(&self.node_id, "节点号")?,
            road_no: parse_i32(&self.road_no, "路段号")?,
            lane_no: parse_i32(&self.lane_no, "车道号")?,
        })
    }
}

/// 斑马线（`<pedInfos>/<zebraCrossings>/<zebraCrossing>`）草稿行。
#[derive(Clone, Debug, PartialEq)]
struct ZebraRow {
    id: String,
    node_id: String,
    road_no: String,
    upper: String,
    lower: String,
    light_color: String,
    connected_areas: String,
    area1_id: String,
    area2_id: String,
}

impl ZebraRow {
    fn from_edit(e: &ZebraCrossingEdit) -> Self {
        Self {
            id: e.id.to_string(),
            node_id: e.node_id.to_string(),
            road_no: e.road_no.to_string(),
            upper: e.light_durations_upper.clone(),
            lower: e.light_durations_lower.clone(),
            light_color: e.light_color.clone(),
            connected_areas: e.connected_areas.clone(),
            area1_id: e.area1_id.to_string(),
            area2_id: e.area2_id.to_string(),
        }
    }

    fn empty() -> Self {
        Self {
            id: "1".into(),
            node_id: "0".into(),
            road_no: "1".into(),
            upper: String::new(),
            lower: String::new(),
            light_color: String::new(),
            connected_areas: String::new(),
            area1_id: "0".into(),
            area2_id: "0".into(),
        }
    }

    fn parse(&self) -> Result<ZebraCrossingEdit, String> {
        Ok(ZebraCrossingEdit {
            id: parse_i32(&self.id, "斑马线编号")?,
            node_id: parse_i32(&self.node_id, "斑马线路口")?,
            road_no: parse_i32(&self.road_no, "斑马线路段")?,
            light_durations_upper: self.upper.clone(),
            light_durations_lower: self.lower.clone(),
            light_color: self.light_color.clone(),
            connected_areas: self.connected_areas.clone(),
            area1_id: parse_i32(&self.area1_id, "斑马线区域1")?,
            area2_id: parse_i32(&self.area2_id, "斑马线区域2")?,
        })
    }
}

/// 行人区（`<pedInfos>/<pedAreas>/<area>`）草稿行。
#[derive(Clone, Debug, PartialEq)]
struct PedAreaRow {
    id: String,
    length: String,
    x: String,
    y: String,
}

impl PedAreaRow {
    fn from_edit(e: &PedAreaEdit) -> Self {
        Self {
            id: e.id.to_string(),
            length: e.length.to_string(),
            x: e.x.to_string(),
            y: e.y.to_string(),
        }
    }

    fn empty() -> Self {
        Self {
            id: "1".into(),
            length: "10".into(),
            x: "0".into(),
            y: "0".into(),
        }
    }

    fn parse(&self) -> Result<PedAreaEdit, String> {
        Ok(PedAreaEdit {
            id: parse_i32(&self.id, "行人区编号")?,
            length: parse_f64(&self.length, "行人区边长")?,
            x: parse_f64(&self.x, "行人区 x")?,
            y: parse_f64(&self.y, "行人区 y")?,
        })
    }
}

/// 行人输入（`<pedInfos>/<pedInputs>/<pedInput>`）草稿行。
#[derive(Clone, Debug, PartialEq)]
struct PedInputRow {
    area_id: String,
    node_id: String,
    start_time: String,
    end_time: String,
    volume: String,
}

impl PedInputRow {
    fn from_edit(e: &PedInputEdit) -> Self {
        Self {
            area_id: e.area_id.to_string(),
            node_id: e.node_id.to_string(),
            start_time: e.start_time.to_string(),
            end_time: e.end_time.to_string(),
            volume: e.volume.to_string(),
        }
    }

    fn empty() -> Self {
        Self {
            area_id: "1".into(),
            node_id: "0".into(),
            start_time: "0".into(),
            end_time: "0".into(),
            volume: "0".into(),
        }
    }

    fn parse(&self) -> Result<PedInputEdit, String> {
        Ok(PedInputEdit {
            area_id: parse_i32(&self.area_id, "行人输入行人区")?,
            node_id: parse_i32(&self.node_id, "行人输入路口")?,
            start_time: parse_i32(&self.start_time, "行人输入起始时间")?,
            end_time: parse_i32(&self.end_time, "行人输入结束时间")?,
            volume: parse_i32(&self.volume, "行人输入人次")?,
        })
    }
}

/// 期望速度（`<expectedSpeeds><expectedSpeed>`）草稿行。
#[derive(Clone, Debug, PartialEq)]
struct ExpectedSpeedRow {
    id: String,
    start_time: String,
    end_time: String,
    road_no: String,
    lane_no: String,
    es_no: String,
    name: String,
    location: String,
    d1: String,
    d2: String,
    d3: String,
    d4: String,
    d5: String,
    d6: String,
    node_id: String,
}

impl ExpectedSpeedRow {
    fn from_edit(e: &ExpectedSpeedEdit) -> Self {
        Self {
            id: e.id.to_string(),
            start_time: e.start_time.to_string(),
            end_time: e.end_time.to_string(),
            road_no: e.road_no.to_string(),
            lane_no: e.lane_no.to_string(),
            es_no: e.es_no.to_string(),
            name: e.es_name.clone(),
            location: e.location.to_string(),
            d1: e.es_distribution1.clone(),
            d2: e.es_distribution2.clone(),
            d3: e.es_distribution3.clone(),
            d4: e.es_distribution4.clone(),
            d5: e.es_distribution5.clone(),
            d6: e.es_distribution6.clone(),
            node_id: e.node_id.to_string(),
        }
    }

    fn empty() -> Self {
        Self {
            id: "1".into(),
            start_time: "0".into(),
            end_time: "0".into(),
            road_no: "1".into(),
            lane_no: "1".into(),
            es_no: "1".into(),
            name: String::new(),
            location: "0".into(),
            d1: String::new(),
            d2: String::new(),
            d3: String::new(),
            d4: String::new(),
            d5: String::new(),
            d6: String::new(),
            node_id: "0".into(),
        }
    }

    fn parse(&self) -> Result<ExpectedSpeedEdit, String> {
        Ok(ExpectedSpeedEdit {
            id: parse_i32(&self.id, "期望速度 ID")?,
            start_time: parse_i32(&self.start_time, "期望速度起始时间")?,
            end_time: parse_i32(&self.end_time, "期望速度结束时间")?,
            road_no: parse_i32(&self.road_no, "期望速度路段号")?,
            lane_no: parse_i32(&self.lane_no, "期望速度车道号")?,
            es_no: parse_i32(&self.es_no, "期望速度编号")?,
            es_name: self.name.clone(),
            location: parse_f64(&self.location, "期望速度位置")?,
            es_distribution1: self.d1.clone(),
            es_distribution2: self.d2.clone(),
            es_distribution3: self.d3.clone(),
            es_distribution4: self.d4.clone(),
            es_distribution5: self.d5.clone(),
            es_distribution6: self.d6.clone(),
            node_id: parse_i32(&self.node_id, "期望速度路口")?,
        })
    }
}

/// 排队计数器（`<queueCounters><queueCounter>`）草稿行。
#[derive(Clone, Debug, PartialEq)]
struct QueueCounterRow {
    id: String,
    road_no: String,
    qc_no: String,
    name: String,
    location: String,
    node_id: String,
}

impl QueueCounterRow {
    fn from_edit(e: &QueueCounterEdit) -> Self {
        Self {
            id: e.id.to_string(),
            road_no: e.road_no.to_string(),
            qc_no: e.qc_no.to_string(),
            name: e.qc_name.clone(),
            location: e.location.to_string(),
            node_id: e.node_id.to_string(),
        }
    }

    fn empty() -> Self {
        Self {
            id: "1".into(),
            road_no: "1".into(),
            qc_no: "1".into(),
            name: String::new(),
            location: "0".into(),
            node_id: "0".into(),
        }
    }

    fn parse(&self) -> Result<QueueCounterEdit, String> {
        Ok(QueueCounterEdit {
            id: parse_i32(&self.id, "排队计数器 ID")?,
            road_no: parse_i32(&self.road_no, "排队计数器路段号")?,
            qc_no: parse_i32(&self.qc_no, "排队计数器编号")?,
            qc_name: self.name.clone(),
            location: parse_f64(&self.location, "排队计数器位置")?,
            node_id: parse_i32(&self.node_id, "排队计数器路口")?,
        })
    }
}

/// 断面（`<transects><transect>`）草稿行。
#[derive(Clone, Debug, PartialEq)]
struct TransectRow {
    road_no: String,
    transect_no: String,
    name: String,
    location: String,
    coordinates: String,
    section_index: String,
}

impl TransectRow {
    fn from_edit(e: &TransectEdit) -> Self {
        Self {
            road_no: e.road_no.to_string(),
            transect_no: e.transect_no.to_string(),
            name: e.transect_name.clone(),
            location: e.location.to_string(),
            coordinates: e.coordinates.clone(),
            section_index: e.section_index.to_string(),
        }
    }

    fn empty() -> Self {
        Self {
            road_no: "1".into(),
            transect_no: "1".into(),
            name: String::new(),
            location: "0".into(),
            coordinates: String::new(),
            section_index: "0".into(),
        }
    }

    fn parse(&self) -> Result<TransectEdit, String> {
        Ok(TransectEdit {
            road_no: parse_i32(&self.road_no, "断面路段号")?,
            transect_no: parse_i32(&self.transect_no, "断面编号")?,
            transect_name: self.name.clone(),
            location: parse_f64(&self.location, "断面位置")?,
            coordinates: self.coordinates.clone(),
            section_index: parse_i32(&self.section_index, "断面段索引")?,
        })
    }
}

/// 绿化带（`<greenbelts><greenbelt>`）草稿行。
#[derive(Clone, Debug, PartialEq)]
struct GreenbeltRow {
    num: String,
    width: String,
    geom: String,
}

impl GreenbeltRow {
    fn from_edit(e: &GreenbeltEdit) -> Self {
        Self {
            num: e.num.to_string(),
            width: e.greenbelt_width.to_string(),
            geom: format_geom(&e.geom),
        }
    }

    fn empty() -> Self {
        Self {
            num: "1".into(),
            width: "3.5".into(),
            geom: "[0,0,0;10,0,0]".into(),
        }
    }

    fn parse(&self) -> Result<GreenbeltEdit, String> {
        Ok(GreenbeltEdit {
            num: parse_i32(&self.num, "绿化带编号")?,
            greenbelt_width: parse_f64(&self.width, "绿化带宽度")?,
            geom: parse_geom_text(&self.geom, "绿化带")?,
        })
    }
}

/// RSU（`<rsus><rsu>`）草稿行（只编辑第一条 `<rsu>`）。
#[derive(Clone, Debug, PartialEq)]
struct RsuRow {
    name: String,
    rsu_no: String,
    x: String,
    y: String,
    radius: String,
    road_no: String,
    enabled: bool,
}

impl RsuRow {
    fn from_edit(e: &RsuEdit) -> Self {
        Self {
            name: e.name.clone(),
            rsu_no: e.rsu_no.to_string(),
            x: e.x.to_string(),
            y: e.y.to_string(),
            radius: e.radius.to_string(),
            road_no: e.road_no.to_string(),
            enabled: e.enabled,
        }
    }

    fn empty() -> Self {
        Self {
            name: "RSU_1".into(),
            rsu_no: "1".into(),
            x: "0".into(),
            y: "0".into(),
            radius: "200".into(),
            road_no: "1".into(),
            enabled: true,
        }
    }

    fn parse(&self) -> Result<RsuEdit, String> {
        Ok(RsuEdit {
            name: self.name.clone(),
            rsu_no: parse_i32(&self.rsu_no, "RSU 编号")?,
            x: parse_f64(&self.x, "RSU x")?,
            y: parse_f64(&self.y, "RSU y")?,
            radius: parse_f64(&self.radius, "RSU 半径")?,
            road_no: parse_i32(&self.road_no, "RSU 路段号")?,
            enabled: self.enabled,
        })
    }
}

/// 干线（`<root>` 直接子元素 `<trunkLine>`）草稿行。
#[derive(Clone, Debug, PartialEq)]
struct TrunkLineRow {
    trunk_no: String,
    trunk_name: String,
    max_edge_clo: String,
    min_edge_clo: String,
    max_edge_id: String,
    min_edge_id: String,
}

impl TrunkLineRow {
    fn from_edit(e: &TrunkLineEdit) -> Self {
        Self {
            trunk_no: e.trunk_no.to_string(),
            trunk_name: e.trunk_name.clone(),
            max_edge_clo: e.max_edge_clo.to_string(),
            min_edge_clo: e.min_edge_clo.to_string(),
            max_edge_id: e.max_edge_id.to_string(),
            min_edge_id: e.min_edge_id.to_string(),
        }
    }

    fn empty() -> Self {
        Self {
            trunk_no: "1".into(),
            trunk_name: "干线".into(),
            max_edge_clo: "0".into(),
            min_edge_clo: "0".into(),
            max_edge_id: "0".into(),
            min_edge_id: "0".into(),
        }
    }

    fn parse(&self) -> Result<TrunkLineEdit, String> {
        Ok(TrunkLineEdit {
            trunk_no: parse_i32(&self.trunk_no, "干线编号")?,
            trunk_name: self.trunk_name.clone(),
            max_edge_clo: parse_i32(&self.max_edge_clo, "干线最大里程桩")?,
            min_edge_clo: parse_i32(&self.min_edge_clo, "干线最小里程桩")?,
            max_edge_id: parse_i32(&self.max_edge_id, "干线最大路段号")?,
            min_edge_id: parse_i32(&self.min_edge_id, "干线最小路段号")?,
        })
    }
}

/// 无人机航线（`<droneRoutes><droneRoute>`）草稿行。
#[derive(Clone, Debug, PartialEq)]
struct DroneRouteRow {
    start_time: String,
    end_time: String,
    dno: String,
    d_name: String,
    start: String,
    end: String,
    speed: String,
    height: String,
}

impl DroneRouteRow {
    fn from_edit(e: &DroneRouteEdit) -> Self {
        Self {
            start_time: e.start_time.to_string(),
            end_time: e.end_time.to_string(),
            dno: e.dno.to_string(),
            d_name: e.d_name.clone(),
            start: e.start.clone(),
            end: e.end.clone(),
            speed: e.speed.to_string(),
            height: e.height.to_string(),
        }
    }

    fn empty() -> Self {
        Self {
            start_time: "0".into(),
            end_time: "3600".into(),
            dno: "1".into(),
            d_name: String::new(),
            start: String::new(),
            end: String::new(),
            speed: "0".into(),
            height: "0".into(),
        }
    }

    fn parse(&self) -> Result<DroneRouteEdit, String> {
        Ok(DroneRouteEdit {
            start_time: parse_i32(&self.start_time, "航线开始时间")?,
            end_time: parse_i32(&self.end_time, "航线结束时间")?,
            dno: parse_i32(&self.dno, "无人机编号")?,
            d_name: self.d_name.clone(),
            start: self.start.clone(),
            end: self.end.clone(),
            speed: parse_f64(&self.speed, "航线速度")?,
            height: parse_f64(&self.height, "航线高度")?,
        })
    }
}

/// 信号配时（`<signalTiming>`）草稿行。
#[derive(Clone, Debug, PartialEq)]
struct SignalTimingRow {
    node_id: String,
    phase_no: String,
    phase_name: String,
    phase_state: String,
    ped_phase_state: String,
    next_phase: String,
    phase_duration: String,
    offset: String,
}

impl SignalTimingRow {
    fn from_edit(e: &SignalTimingEdit) -> Self {
        Self {
            node_id: e.node_id.to_string(),
            phase_no: e.phase_no.to_string(),
            phase_name: e.phase_name.clone(),
            phase_state: e.phase_state.clone(),
            ped_phase_state: e.ped_phase_state.clone(),
            next_phase: e.next_phase.to_string(),
            phase_duration: e.phase_duration.to_string(),
            offset: e.offset.to_string(),
        }
    }

    fn empty() -> Self {
        Self {
            node_id: "1".into(),
            phase_no: "1".into(),
            phase_name: "相位1".into(),
            phase_state: "GGG".into(),
            ped_phase_state: String::new(),
            next_phase: "1".into(),
            phase_duration: "20".into(),
            offset: "0".into(),
        }
    }

    fn parse(&self) -> Result<SignalTimingEdit, String> {
        Ok(SignalTimingEdit {
            node_id: parse_i32(&self.node_id, "节点号")?,
            phase_no: parse_i32(&self.phase_no, "相位号")?,
            phase_name: self.phase_name.clone(),
            phase_state: self.phase_state.clone(),
            ped_phase_state: self.ped_phase_state.clone(),
            next_phase: parse_i32(&self.next_phase, "下一相位")?,
            phase_duration: parse_i32(&self.phase_duration, "相位时长")?,
            offset: parse_i32(&self.offset, "相位差")?,
        })
    }
}

/// 静态车辆路径（`<staticCarRoutes>`）草稿行。
#[derive(Clone, Debug, PartialEq)]
struct StaticCarRouteRow {
    static_car_route_no: String,
    scr_name: String,
    car_route_no: String,
    des_road_no: String,
    location: String,
    volume: String,
    node_id: String,
}

impl StaticCarRouteRow {
    fn from_edit(e: &StaticCarRouteEdit) -> Self {
        Self {
            static_car_route_no: e.static_car_route_no.to_string(),
            scr_name: e.scr_name.clone(),
            car_route_no: e.car_route_no.to_string(),
            des_road_no: e.des_road_no.to_string(),
            location: e.location.to_string(),
            volume: e.volume.to_string(),
            node_id: e.node_id.to_string(),
        }
    }

    fn empty(car_route_no: i32) -> Self {
        Self {
            static_car_route_no: "1".into(),
            scr_name: "静态车辆路径".into(),
            car_route_no: car_route_no.to_string(),
            des_road_no: "1".into(),
            location: "0".into(),
            volume: "100".into(),
            node_id: "0".into(),
        }
    }

    fn parse(&self) -> Result<StaticCarRouteEdit, String> {
        Ok(StaticCarRouteEdit {
            static_car_route_no: parse_i32(&self.static_car_route_no, "静态路径编号")?,
            scr_name: self.scr_name.clone(),
            car_route_no: parse_i32(&self.car_route_no, "车辆路径编号")?,
            des_road_no: parse_i32(&self.des_road_no, "目的路段号")?,
            location: parse_f64(&self.location, "目的地位置")?,
            volume: parse_i32(&self.volume, "相对流量")?,
            node_id: parse_i32(&self.node_id, "节点号")?,
        })
    }
}

/// 车辆路径（`<carRoute>`）草稿行，含嵌套静态路径草稿与新增表单。
#[derive(Clone, Debug, PartialEq)]
struct CarRouteRow {
    car_route_no: String,
    cr_name: String,
    road_no: String,
    location: String,
    car_class: String,
    all_car_type: bool,
    node_id: String,
    statics: Vec<StaticCarRouteRow>,
    new_static: StaticCarRouteRow,
}

impl CarRouteRow {
    fn from_edit(e: &CarRouteEdit, statics: &[StaticCarRouteEdit]) -> Self {
        Self {
            car_route_no: e.car_route_no.to_string(),
            cr_name: e.cr_name.clone(),
            road_no: e.road_no.to_string(),
            location: e.location.to_string(),
            car_class: e.car_class.clone(),
            all_car_type: e.all_car_type,
            node_id: e.node_id.to_string(),
            statics: statics.iter().map(StaticCarRouteRow::from_edit).collect(),
            new_static: StaticCarRouteRow::empty(e.car_route_no),
        }
    }

    fn empty() -> Self {
        Self {
            car_route_no: "1".into(),
            cr_name: "车辆路径".into(),
            road_no: "1".into(),
            location: "0".into(),
            car_class: String::new(),
            all_car_type: false,
            node_id: "0".into(),
            statics: Vec::new(),
            new_static: StaticCarRouteRow::empty(1),
        }
    }

    fn parse(&self) -> Result<CarRouteEdit, String> {
        Ok(CarRouteEdit {
            car_route_no: parse_i32(&self.car_route_no, "车辆路径编号")?,
            cr_name: self.cr_name.clone(),
            road_no: parse_i32(&self.road_no, "起点路段号")?,
            location: parse_f64(&self.location, "起点位置")?,
            car_class: self.car_class.clone(),
            all_car_type: self.all_car_type,
            node_id: parse_i32(&self.node_id, "节点号")?,
        })
    }
}

/// 编辑器状态快照（撤销/重做与保存前差异对比共用）。
#[derive(Clone)]
struct EditorSnapshot {
    model: NetworkEditModel,
    routes: Vec<RouteRow>,
    lanes: Vec<LaneRow>,
    nodes: Vec<NodeRow>,
    nmv: Vec<NmvRow>,
    car_inputs: Vec<CarInputRow>,
    capture_points: Vec<CapturePointRow>,
    signal_timings: Vec<SignalTimingRow>,
    car_routes: Vec<CarRouteRow>,
    /// 主 RSU 草稿（`None` = 当前路网无 RSU）。
    rsu: Option<RsuRow>,
    /// 绿化带草稿（`<greenbelts><greenbelt>` 文档顺序）。
    greenbelts: Vec<GreenbeltRow>,
    /// 断面草稿（`<transects><transect>` 文档顺序）。
    transects: Vec<TransectRow>,
    /// 排队计数器草稿（`<queueCounters><queueCounter>` 文档顺序）。
    queue_counters: Vec<QueueCounterRow>,
    /// 期望速度草稿（`<expectedSpeeds><expectedSpeed>` 文档顺序）。
    expected_speeds: Vec<ExpectedSpeedRow>,
    /// 行人区草稿（`<pedInfos>/<pedAreas>/<area>` 文档顺序）。
    ped_areas: Vec<PedAreaRow>,
    /// 行人输入草稿（`<pedInfos>/<pedInputs>/<pedInput>` 文档顺序）。
    ped_inputs: Vec<PedInputRow>,
    /// 斑马线草稿（`<pedInfos>/<zebraCrossings>/<zebraCrossing>` 文档顺序）。
    zebra_crossings: Vec<ZebraRow>,
    /// 干线草稿（`None` = 当前路网无 `<trunkLine>`）。
    trunk_line: Option<TrunkLineRow>,
    /// 无人机航线草稿（`<droneRoutes><droneRoute>` 文档顺序）。
    drone_routes: Vec<DroneRouteRow>,
    /// 「新增」表单草稿：撤销/重做必须恢复它们，否则撤销只回退 `draft_dirty`
    /// 而表单文本仍留着改动（TD-238 / 批次 167）。
    new_nmv: NmvRow,
    new_car_input: CarInputRow,
    new_capture_point: CapturePointRow,
    new_signal_timing: SignalTimingRow,
    new_car_route: CarRouteRow,
    new_rsu: RsuRow,
    new_greenbelt: GreenbeltRow,
    new_transect: TransectRow,
    new_queue_counter: QueueCounterRow,
    new_expected_speed: ExpectedSpeedRow,
    new_ped_area: PedAreaRow,
    new_ped_input: PedInputRow,
    new_zebra: ZebraRow,
    new_trunk_line: TrunkLineRow,
    new_drone_route: DroneRouteRow,
    new_connector: [String; 4],
    draft_dirty: bool,
}

/// 行草稿 ⇄ JSON 对象的统一接口（由 [`row_json!`] 为 18 类行生成实现）。
///
/// 生产消费者是 [`RoadEditor::persist_to`] / [`RoadEditor::restore_from`]（T-940B 接线后
/// 已真实调用，不再需要 `allow(dead_code)`；review-184 实测去掉后 `^warning:` 仍为 0）。
trait RowJson: Sized {
    /// 逐字段编码为 JSON 对象。
    fn to_json(&self) -> serde_json::Value;
    /// 逐字段解码；缺键/类型错/几何文本非法都返回带键名的中文 `Err`。
    fn from_json(value: &serde_json::Value) -> Result<Self, String>;
}

/// 字段路径标签：顶层行传 `""`（得 `routes`），嵌套行传父行名（得 `CarRouteRow.statics`）。
fn json_label(row: &str, key: &str) -> String {
    if row.is_empty() {
        key.to_string()
    } else {
        format!("{row}.{key}")
    }
}

/// 取 JSON 对象的键；缺失 ⇒ 带路径的 `Err`。
fn json_field<'a>(
    obj: &'a serde_json::Map<String, serde_json::Value>,
    row: &str,
    key: &str,
) -> Result<&'a serde_json::Value, String> {
    obj.get(key)
        .ok_or_else(|| format!("会话快照缺少字段 {}", json_label(row, key)))
}

/// 取字符串字段。
fn json_str<'a>(
    obj: &'a serde_json::Map<String, serde_json::Value>,
    row: &str,
    key: &str,
) -> Result<&'a str, String> {
    json_field(obj, row, key)?
        .as_str()
        .ok_or_else(|| format!("会话快照字段 {} 必须是字符串", json_label(row, key)))
}

/// 取 32 位整数字段。
fn json_i32(
    obj: &serde_json::Map<String, serde_json::Value>,
    row: &str,
    key: &str,
) -> Result<i32, String> {
    json_field(obj, row, key)?
        .as_i64()
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| format!("会话快照字段 {} 必须是 32 位整数", json_label(row, key)))
}

/// 取浮点数字段（JSON 无法表达 NaN/Inf：此类值编码为 `null`，解码报错）。
fn json_f64(
    obj: &serde_json::Map<String, serde_json::Value>,
    row: &str,
    key: &str,
) -> Result<f64, String> {
    json_field(obj, row, key)?
        .as_f64()
        .ok_or_else(|| format!("会话快照字段 {} 必须是数值", json_label(row, key)))
}

/// 取布尔字段。
fn json_bool(
    obj: &serde_json::Map<String, serde_json::Value>,
    row: &str,
    key: &str,
) -> Result<bool, String> {
    json_field(obj, row, key)?
        .as_bool()
        .ok_or_else(|| format!("会话快照字段 {} 必须是布尔", json_label(row, key)))
}

/// 行列表编码为 JSON 数组。
fn rows_to_json<T: RowJson>(rows: &[T]) -> serde_json::Value {
    serde_json::Value::Array(rows.iter().map(RowJson::to_json).collect())
}

/// 可选单行编码：`None` ⇒ `null`。
fn optional_row_to_json<T: RowJson>(row: &Option<T>) -> serde_json::Value {
    match row {
        Some(row) => row.to_json(),
        None => serde_json::Value::Null,
    }
}

/// 解码 JSON 数组为行列表；错误消息带 `键[下标]` 前缀便于定位。
fn decode_rows<T: RowJson>(
    obj: &serde_json::Map<String, serde_json::Value>,
    row: &str,
    key: &str,
) -> Result<Vec<T>, String> {
    let label = json_label(row, key);
    let array = json_field(obj, row, key)?
        .as_array()
        .ok_or_else(|| format!("会话快照字段 {label} 必须是数组"))?;
    array
        .iter()
        .enumerate()
        .map(|(index, item)| {
            T::from_json(item).map_err(|err| format!("{label}[{index}]：{err}"))
        })
        .collect()
}

/// 解码必填单行。
fn decode_row<T: RowJson>(
    obj: &serde_json::Map<String, serde_json::Value>,
    row: &str,
    key: &str,
) -> Result<T, String> {
    let label = json_label(row, key);
    T::from_json(json_field(obj, row, key)?).map_err(|err| format!("{label}：{err}"))
}

/// 解码可空单行（`null` ⇒ `None`）。
fn decode_optional_row<T: RowJson>(
    obj: &serde_json::Map<String, serde_json::Value>,
    row: &str,
    key: &str,
) -> Result<Option<T>, String> {
    let label = json_label(row, key);
    match json_field(obj, row, key)? {
        serde_json::Value::Null => Ok(None),
        value => Ok(Some(
            T::from_json(value).map_err(|err| format!("{label}：{err}"))?,
        )),
    }
}

/// 18 类行草稿的逐字段 JSON 编解码生成器（只在本文件内使用）。
///
/// 用法：`row_json!(RouteRow { "road_no": road_no: i32, "geom": geom: geom });`
/// `kind` 取值：`str`（字符串）/ `i32` / `f64` / `bool` / `geom`
/// （`Vec<RoutePoint>` ⇄ `format_geom` / `parse_geom_text` 文本）/
/// `statics`（嵌套 `Vec<StaticCarRouteRow>` 数组）/ `static_row`（嵌套单行）。
///
/// **字段增删时两处必须同步**：结构体字段与这里的 `(JSON 键, 字段名, kind)` 列表。
/// 少写一个 decode 侧字段会在编译期被结构体字面量报错挡住；少写一个 encode 侧字段
/// 由往返测试 `editor_snapshot_json_roundtrip_is_lossless` 兜底（该字段会缺键）。
macro_rules! row_json {
    ($row:ident { $($key:literal : $field:ident : $kind:ident),+ $(,)? }) => {
        impl RowJson for $row {
            fn to_json(&self) -> serde_json::Value {
                let mut map = serde_json::Map::new();
                $( map.insert($key.to_string(), row_json!(@enc &self.$field, $kind)); )+
                serde_json::Value::Object(map)
            }

            fn from_json(value: &serde_json::Value) -> Result<Self, String> {
                let obj = value.as_object().ok_or_else(|| {
                    format!("会话快照行 {} 必须是 JSON 对象", stringify!($row))
                })?;
                Ok(Self {
                    $( $field: row_json!(@dec obj, stringify!($row), $key, $kind), )+
                })
            }
        }
    };
    // ---- 编码分支 ----
    (@enc $value:expr, str) => { serde_json::Value::String($value.clone()) };
    (@enc $value:expr, i32) => { serde_json::Value::from(*$value) };
    (@enc $value:expr, f64) => { serde_json::Value::from(*$value) };
    (@enc $value:expr, bool) => { serde_json::Value::Bool(*$value) };
    (@enc $value:expr, geom) => { serde_json::Value::String(format_geom($value)) };
    (@enc $value:expr, statics) => { rows_to_json($value) };
    (@enc $value:expr, static_row) => { $value.to_json() };
    // ---- 解码分支（`?` 在 `from_json` 函数体内生效）----
    (@dec $obj:expr, $row:expr, $key:expr, str) => { json_str($obj, $row, $key)?.to_string() };
    (@dec $obj:expr, $row:expr, $key:expr, i32) => { json_i32($obj, $row, $key)? };
    (@dec $obj:expr, $row:expr, $key:expr, f64) => { json_f64($obj, $row, $key)? };
    (@dec $obj:expr, $row:expr, $key:expr, bool) => { json_bool($obj, $row, $key)? };
    (@dec $obj:expr, $row:expr, $key:expr, geom) => {{
        let label = json_label($row, $key);
        let raw = json_str($obj, $row, $key)?;
        parse_geom_text(raw, &label)
            .map_err(|err| format!("会话快照字段 {label} 不是合法几何文本：{err}"))?
    }};
    (@dec $obj:expr, $row:expr, $key:expr, statics) => { decode_rows($obj, $row, $key)? };
    (@dec $obj:expr, $row:expr, $key:expr, static_row) => { decode_row($obj, $row, $key)? };
}

row_json!(RouteRow {
    "road_no": road_no: i32,
    "name": name: str,
    "desp": desp: str,
    "capacity": capacity: str,
    "width": width: str,
    "road_level": road_level: str,
    "lane_num": lane_num: str,
    "length": length: f64,
    "geom": geom: geom,
    "geom_dirty": geom_dirty: bool,
});

row_json!(LaneRow {
    "road_no": road_no: i32,
    "lane_no": lane_no: i32,
    "speed": speed: str,
    "width": width: str,
    "acceleration": acceleration: bool,
    "allow": allow: str,
    "disallow": disallow: str,
    "change_left": change_left: str,
    "change_right": change_right: str,
    "node_id": node_id: str,
    "emergency": emergency: bool,
});

row_json!(NmvRow {
    "start_time": start_time: str,
    "end_time": end_time: str,
    "road_no": road_no: str,
    "fino": fino: str,
    "fi_name": fi_name: str,
    "volume": volume: str,
});

row_json!(NodeRow {
    "num": num: i32,
    "x": x: str,
    "y": y: str,
    "z": z: str,
});

row_json!(CarInputRow {
    "cino": cino: str,
    "ci_name": ci_name: str,
    "road_no": road_no: str,
    "node_id": node_id: str,
    "start_time": start_time: str,
    "end_time": end_time: str,
    "volume": volume: str,
    "big_car_ratio": big_car_ratio: str,
    "mid_car_ratio": mid_car_ratio: str,
    "small_car_ratio": small_car_ratio: str,
});

row_json!(CapturePointRow {
    "dc_no": dc_no: str,
    "dc_name": dc_name: str,
    "location": location: str,
    "node_id": node_id: str,
    "road_no": road_no: str,
    "lane_no": lane_no: str,
});

row_json!(SignalTimingRow {
    "node_id": node_id: str,
    "phase_no": phase_no: str,
    "phase_name": phase_name: str,
    "phase_state": phase_state: str,
    "ped_phase_state": ped_phase_state: str,
    "next_phase": next_phase: str,
    "phase_duration": phase_duration: str,
    "offset": offset: str,
});

row_json!(ZebraRow {
    "id": id: str,
    "node_id": node_id: str,
    "road_no": road_no: str,
    "upper": upper: str,
    "lower": lower: str,
    "light_color": light_color: str,
    "connected_areas": connected_areas: str,
    "area1_id": area1_id: str,
    "area2_id": area2_id: str,
});

row_json!(PedAreaRow {
    "id": id: str,
    "length": length: str,
    "x": x: str,
    "y": y: str,
});

row_json!(PedInputRow {
    "area_id": area_id: str,
    "node_id": node_id: str,
    "start_time": start_time: str,
    "end_time": end_time: str,
    "volume": volume: str,
});

row_json!(ExpectedSpeedRow {
    "id": id: str,
    "start_time": start_time: str,
    "end_time": end_time: str,
    "road_no": road_no: str,
    "lane_no": lane_no: str,
    "es_no": es_no: str,
    "name": name: str,
    "location": location: str,
    "d1": d1: str,
    "d2": d2: str,
    "d3": d3: str,
    "d4": d4: str,
    "d5": d5: str,
    "d6": d6: str,
    "node_id": node_id: str,
});

row_json!(QueueCounterRow {
    "id": id: str,
    "road_no": road_no: str,
    "qc_no": qc_no: str,
    "name": name: str,
    "location": location: str,
    "node_id": node_id: str,
});

row_json!(TransectRow {
    "road_no": road_no: str,
    "transect_no": transect_no: str,
    "name": name: str,
    "location": location: str,
    "coordinates": coordinates: str,
    "section_index": section_index: str,
});

row_json!(GreenbeltRow {
    "num": num: str,
    "width": width: str,
    "geom": geom: str,
});

row_json!(RsuRow {
    "name": name: str,
    "rsu_no": rsu_no: str,
    "x": x: str,
    "y": y: str,
    "radius": radius: str,
    "road_no": road_no: str,
    "enabled": enabled: bool,
});

row_json!(TrunkLineRow {
    "trunk_no": trunk_no: str,
    "trunk_name": trunk_name: str,
    "max_edge_clo": max_edge_clo: str,
    "min_edge_clo": min_edge_clo: str,
    "max_edge_id": max_edge_id: str,
    "min_edge_id": min_edge_id: str,
});

row_json!(DroneRouteRow {
    "start_time": start_time: str,
    "end_time": end_time: str,
    "dno": dno: str,
    "d_name": d_name: str,
    "start": start: str,
    "end": end: str,
    "speed": speed: str,
    "height": height: str,
});

row_json!(StaticCarRouteRow {
    "static_car_route_no": static_car_route_no: str,
    "scr_name": scr_name: str,
    "car_route_no": car_route_no: str,
    "des_road_no": des_road_no: str,
    "location": location: str,
    "volume": volume: str,
    "node_id": node_id: str,
});

row_json!(CarRouteRow {
    "car_route_no": car_route_no: str,
    "cr_name": cr_name: str,
    "road_no": road_no: str,
    "location": location: str,
    "car_class": car_class: str,
    "all_car_type": all_car_type: bool,
    "node_id": node_id: str,
    "statics": statics: statics,
    "new_static": new_static: static_row,
});

impl EditorSnapshot {
    /// 编码为 JSON（ADR-19 会话快照）。
    ///
    /// 顶层键为固定集合；`serde_json::Map` 未开 `preserve_order`，落盘键序是字典序
    /// （跨进程稳定，便于 diff）。`model` 只存 `{"xml": NetworkDoc::encode()}`：
    /// `encode()` 按来源包装写回（base64 来源仍是 base64），解码用
    /// [`NetworkEditModel::from_text`] 自动识别，`wrapped()` 因此往返保真。
    fn to_json(&self) -> serde_json::Value {
        let mut map = serde_json::Map::new();
        map.insert(
            "model".to_string(),
            serde_json::json!({ "xml": self.model.doc().encode() }),
        );
        map.insert("routes".to_string(), rows_to_json(&self.routes));
        map.insert("lanes".to_string(), rows_to_json(&self.lanes));
        map.insert("nodes".to_string(), rows_to_json(&self.nodes));
        map.insert("nmv".to_string(), rows_to_json(&self.nmv));
        map.insert("car_inputs".to_string(), rows_to_json(&self.car_inputs));
        map.insert(
            "capture_points".to_string(),
            rows_to_json(&self.capture_points),
        );
        map.insert(
            "signal_timings".to_string(),
            rows_to_json(&self.signal_timings),
        );
        map.insert("car_routes".to_string(), rows_to_json(&self.car_routes));
        map.insert("rsu".to_string(), optional_row_to_json(&self.rsu));
        map.insert("greenbelts".to_string(), rows_to_json(&self.greenbelts));
        map.insert("transects".to_string(), rows_to_json(&self.transects));
        map.insert(
            "queue_counters".to_string(),
            rows_to_json(&self.queue_counters),
        );
        map.insert(
            "expected_speeds".to_string(),
            rows_to_json(&self.expected_speeds),
        );
        map.insert("ped_areas".to_string(), rows_to_json(&self.ped_areas));
        map.insert("ped_inputs".to_string(), rows_to_json(&self.ped_inputs));
        map.insert(
            "zebra_crossings".to_string(),
            rows_to_json(&self.zebra_crossings),
        );
        map.insert("trunk_line".to_string(), optional_row_to_json(&self.trunk_line));
        map.insert("drone_routes".to_string(), rows_to_json(&self.drone_routes));
        map.insert("new_nmv".to_string(), self.new_nmv.to_json());
        map.insert("new_car_input".to_string(), self.new_car_input.to_json());
        map.insert(
            "new_capture_point".to_string(),
            self.new_capture_point.to_json(),
        );
        map.insert(
            "new_signal_timing".to_string(),
            self.new_signal_timing.to_json(),
        );
        map.insert("new_car_route".to_string(), self.new_car_route.to_json());
        map.insert("new_rsu".to_string(), self.new_rsu.to_json());
        map.insert("new_greenbelt".to_string(), self.new_greenbelt.to_json());
        map.insert("new_transect".to_string(), self.new_transect.to_json());
        map.insert(
            "new_queue_counter".to_string(),
            self.new_queue_counter.to_json(),
        );
        map.insert(
            "new_expected_speed".to_string(),
            self.new_expected_speed.to_json(),
        );
        map.insert("new_ped_area".to_string(), self.new_ped_area.to_json());
        map.insert("new_ped_input".to_string(), self.new_ped_input.to_json());
        map.insert("new_zebra".to_string(), self.new_zebra.to_json());
        map.insert(
            "new_trunk_line".to_string(),
            self.new_trunk_line.to_json(),
        );
        map.insert("new_drone_route".to_string(), self.new_drone_route.to_json());
        map.insert(
            "new_connector".to_string(),
            serde_json::Value::Array(
                self.new_connector
                    .iter()
                    .map(|item| serde_json::Value::String(item.clone()))
                    .collect(),
            ),
        );
        map.insert(
            "draft_dirty".to_string(),
            serde_json::Value::Bool(self.draft_dirty),
        );
        serde_json::Value::Object(map)
    }

    /// 从 JSON 解码会话快照；缺键 / 类型错 / `model.xml` 不是合法路网 XML ⇒ 中文 `Err`。
    ///
    /// 未知键忽略（前向兼容）。`draft_dirty` 之外不含 `NetworkEditModel` 的 `dirty`
    /// 标志：后者在 `from_text` 重建后恒为 `false`（T-940B 的 `dirty()` 语义待其自测覆盖）。
    fn from_json(value: &serde_json::Value) -> Result<Self, String> {
        let obj = value
            .as_object()
            .ok_or_else(|| "会话快照必须是 JSON 对象".to_string())?;
        Ok(Self {
            model: decode_model(obj)?,
            routes: decode_rows(obj, "", "routes")?,
            lanes: decode_rows(obj, "", "lanes")?,
            nodes: decode_rows(obj, "", "nodes")?,
            nmv: decode_rows(obj, "", "nmv")?,
            car_inputs: decode_rows(obj, "", "car_inputs")?,
            capture_points: decode_rows(obj, "", "capture_points")?,
            signal_timings: decode_rows(obj, "", "signal_timings")?,
            car_routes: decode_rows(obj, "", "car_routes")?,
            rsu: decode_optional_row(obj, "", "rsu")?,
            greenbelts: decode_rows(obj, "", "greenbelts")?,
            transects: decode_rows(obj, "", "transects")?,
            queue_counters: decode_rows(obj, "", "queue_counters")?,
            expected_speeds: decode_rows(obj, "", "expected_speeds")?,
            ped_areas: decode_rows(obj, "", "ped_areas")?,
            ped_inputs: decode_rows(obj, "", "ped_inputs")?,
            zebra_crossings: decode_rows(obj, "", "zebra_crossings")?,
            trunk_line: decode_optional_row(obj, "", "trunk_line")?,
            drone_routes: decode_rows(obj, "", "drone_routes")?,
            new_nmv: decode_row(obj, "", "new_nmv")?,
            new_car_input: decode_row(obj, "", "new_car_input")?,
            new_capture_point: decode_row(obj, "", "new_capture_point")?,
            new_signal_timing: decode_row(obj, "", "new_signal_timing")?,
            new_car_route: decode_row(obj, "", "new_car_route")?,
            new_rsu: decode_row(obj, "", "new_rsu")?,
            new_greenbelt: decode_row(obj, "", "new_greenbelt")?,
            new_transect: decode_row(obj, "", "new_transect")?,
            new_queue_counter: decode_row(obj, "", "new_queue_counter")?,
            new_expected_speed: decode_row(obj, "", "new_expected_speed")?,
            new_ped_area: decode_row(obj, "", "new_ped_area")?,
            new_ped_input: decode_row(obj, "", "new_ped_input")?,
            new_zebra: decode_row(obj, "", "new_zebra")?,
            new_trunk_line: decode_row(obj, "", "new_trunk_line")?,
            new_drone_route: decode_row(obj, "", "new_drone_route")?,
            new_connector: decode_connector(obj)?,
            draft_dirty: json_bool(obj, "", "draft_dirty")?,
        })
    }
}

/// 解码 `model` 段（`{"xml": ...}`）并重建 [`NetworkEditModel`]。
fn decode_model(
    obj: &serde_json::Map<String, serde_json::Value>,
) -> Result<NetworkEditModel, String> {
    let model_value = json_field(obj, "", "model")?;
    let model_obj = model_value
        .as_object()
        .ok_or_else(|| "会话快照字段 model 必须是 JSON 对象".to_string())?;
    let xml = json_str(model_obj, "model", "xml")?;
    NetworkEditModel::from_text(xml).map_err(|err| format!("会话快照字段 model.xml 不是合法路网 XML：{err}"))
}

/// 解码 `new_connector`（固定 4 个字符串：`fromEdge/fromLane/toEdge/toLane` 草稿）。
fn decode_connector(
    obj: &serde_json::Map<String, serde_json::Value>,
) -> Result<[String; 4], String> {
    let label = "new_connector";
    let array = json_field(obj, "", label)?
        .as_array()
        .ok_or_else(|| format!("会话快照字段 {label} 必须是数组"))?;
    if array.len() != 4 {
        return Err(format!(
            "会话快照字段 {label} 必须是 4 个字符串，实际 {} 个",
            array.len()
        ));
    }
    let mut out: [String; 4] = Default::default();
    for (index, item) in array.iter().enumerate() {
        out[index] = item
            .as_str()
            .ok_or_else(|| format!("会话快照字段 {label}[{index}] 必须是字符串"))?
            .to_string();
    }
    Ok(out)
}

/// 撤销历史上限（步）。
const MAX_UNDO_STEPS: usize = 100;

/// 解码会话 payload 中的快照数组（栈底 → 栈顶，与内存 `Vec` 同序）。
fn decode_snapshots(
    obj: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<Vec<EditorSnapshot>, String> {
    let array = json_field(obj, "", key)?
        .as_array()
        .ok_or_else(|| format!("会话文件字段 {key} 必须是数组"))?;
    array
        .iter()
        .enumerate()
        .map(|(index, item)| {
            EditorSnapshot::from_json(item).map_err(|err| format!("{key}[{index}]：{err}"))
        })
        .collect()
}

/// 解码会话 payload 并重建 [`EditorSession`]（ADR-19 恢复）；返回会话与撤销/重做步数。
///
/// 校验顺序：`path` → 快照段 → 栈深 → 路网文件指纹。任一失败都返回可直接展示的中文原因。
/// `model_dirty` 落到 `EditorSession::restored_dirty`（见 [`EditorSession::restored`]）。
fn decode_session_payload(
    payload: &serde_json::Value,
) -> Result<(EditorSession, usize, usize), String> {
    let obj = payload
        .as_object()
        .ok_or_else(|| "会话文件顶层必须是 JSON 对象".to_string())?;
    let path_text = json_str(obj, "", "path")?;
    if path_text.trim().is_empty() {
        return Err("会话文件字段 path 不能为空".to_string());
    }
    let path = PathBuf::from(path_text);
    let source_hash = json_str(obj, "", "source_hash")?.to_string();
    let model_dirty = json_bool(obj, "", "model_dirty")?;
    let baseline = EditorSnapshot::from_json(json_field(obj, "", "baseline")?)?;
    let current = EditorSnapshot::from_json(json_field(obj, "", "current")?)?;
    let undo_stack = decode_snapshots(obj, "undo")?;
    let redo_stack = decode_snapshots(obj, "redo")?;
    if undo_stack.len() > MAX_UNDO_STEPS || redo_stack.len() > MAX_UNDO_STEPS {
        return Err(format!(
            "会话文件的撤销/重做栈超出上限 {MAX_UNDO_STEPS}：撤销 {} / 重做 {}",
            undo_stack.len(),
            redo_stack.len()
        ));
    }
    // 路网文件缺失 / 不可读 / 当前字节与落盘时的指纹不同 ⇒ 会话作废。
    match crate::editor_persist::file_fingerprint(&path) {
        Ok(found) if found == source_hash => {}
        _ => return Err(format!("路网文件已变化或不可用: {path_text}")),
    }
    let (undo, redo) = (undo_stack.len(), redo_stack.len());
    Ok((
        EditorSession::restored(
            current,
            path,
            baseline,
            undo_stack,
            redo_stack,
            model_dirty,
        ),
        undo,
        redo,
    ))
}

/// 编辑器最近文件上限（条）。
const MAX_RECENT_EDITOR_FILES: usize = 8;

/// 保存前差异预览（`save_as_target=None` 表示覆盖当前路径）。
#[derive(Clone)]
struct SavePreview {
    lines: Vec<String>,
    save_as_target: Option<String>,
}

/// 未保存修改被丢弃前需要确认的动作。
#[derive(Debug, Clone, PartialEq, Eq)]
enum DiscardAction {
    Reload,
    Open(PathBuf),
}

struct EditorSession {
    model: NetworkEditModel,
    path: PathBuf,
    routes: Vec<RouteRow>,
    lanes: Vec<LaneRow>,
    nodes: Vec<NodeRow>,
    nmv: Vec<NmvRow>,
    new_nmv: NmvRow,
    car_inputs: Vec<CarInputRow>,
    new_car_input: CarInputRow,
    capture_points: Vec<CapturePointRow>,
    new_capture_point: CapturePointRow,
    signal_timings: Vec<SignalTimingRow>,
    new_signal_timing: SignalTimingRow,
    /// 信号配时 XML 导入/导出路径草稿（仅 UI 状态，不入撤销快照）。
    signal_timing_io_path: String,
    car_routes: Vec<CarRouteRow>,
    new_car_route: CarRouteRow,
    /// 主 RSU 草稿（`None` = 当前路网无 RSU）。
    rsu: Option<RsuRow>,
    new_rsu: RsuRow,
    /// 绿化带草稿。
    greenbelts: Vec<GreenbeltRow>,
    new_greenbelt: GreenbeltRow,
    /// 断面草稿。
    transects: Vec<TransectRow>,
    new_transect: TransectRow,
    /// 排队计数器草稿。
    queue_counters: Vec<QueueCounterRow>,
    new_queue_counter: QueueCounterRow,
    /// 期望速度草稿。
    expected_speeds: Vec<ExpectedSpeedRow>,
    new_expected_speed: ExpectedSpeedRow,
    /// 行人区草稿。
    ped_areas: Vec<PedAreaRow>,
    new_ped_area: PedAreaRow,
    /// 行人输入草稿。
    ped_inputs: Vec<PedInputRow>,
    new_ped_input: PedInputRow,
    /// 斑马线草稿。
    zebra_crossings: Vec<ZebraRow>,
    new_zebra: ZebraRow,
    /// 干线草稿（`None` = 当前路网无 `<trunkLine>`）。
    trunk_line: Option<TrunkLineRow>,
    new_trunk_line: TrunkLineRow,
    /// 无人机航线草稿。
    drone_routes: Vec<DroneRouteRow>,
    new_drone_route: DroneRouteRow,
    /// 车辆路径画布选线：UI 状态（不入撤销快照）。
    car_route_pick: bool,
    /// 画布选线活动父编号；`None` 为起点态，`Some` 为终点态。
    car_route_pick_parent: Option<i32>,
    /// 车辆路径标记画布编辑（拖拽移动 / 右键删除）：UI 状态（不入撤销快照）。
    car_route_marker_edit: bool,
    /// 画布右键新增 RSU：UI 状态（不入撤销快照）。
    canvas_rsu_add: bool,
    draft_dirty: bool,
    /// 恢复会话时从 payload 读入的「模型已修改未保存」标志（T-940B）。
    ///
    /// `NetworkEditModel::dirty()` 在 `from_text` 重建后恒为 `false` 且 `src/` 无 setter，
    /// 故模型侧脏语义由这一会话级字段承接，`dirty()` 取 `draft_dirty || model.dirty() || restored_dirty`。
    restored_dirty: bool,
    /// 当前选中的路段（几何编辑目标）。
    selected_route: Option<i32>,
    /// 是否启用画布控制点拖拽。
    geometry_edit: bool,
    /// 几何拖拽吸附到最近控制点（UI 状态，不入快照）。
    geometry_snap: bool,
    /// 几何区「选中路段」搜索文本（UI 状态，不入快照）。
    route_search: String,
    /// 最近一次保存/打开时的状态（差异对比基线）。
    baseline: EditorSnapshot,
    /// 撤销栈（栈顶最近）。
    undo_stack: Vec<EditorSnapshot>,
    /// 重做栈（栈顶最近）。
    redo_stack: Vec<EditorSnapshot>,
    /// 连接器新增表单（fromEdge/fromLane/toEdge/toLane 草稿）。
    new_connector: [String; 4],
    /// 选中的连接器（下标，指向 `model.connectors()`）。
    selected_connector: Option<usize>,
    /// 车道数「＋/－」走内侧（`laneNo = 1` 侧）还是外侧（尾部）；默认外侧。
    lane_mode_inner: bool,
}

impl EditorSession {
    fn open(path: &Path) -> Result<Self, String> {
        let model = NetworkEditModel::from_file(path)?;
        let routes: Vec<RouteRow> = model
            .routes()
            .iter()
            .map(|r| RouteRow {
                road_no: r.road_no,
                name: r.name.clone(),
                desp: r.desp.clone(),
                capacity: r.capacity.to_string(),
                width: r.width.to_string(),
                road_level: r.road_level.clone(),
                lane_num: r.lane_num.to_string(),
                length: r.length,
                geom: r.geom.clone(),
                geom_dirty: false,
            })
            .collect();
        let lanes: Vec<LaneRow> = model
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
            .collect();
        let nmv: Vec<NmvRow> = model
            .nmv_inputs()
            .iter()
            .map(NmvRow::from_edit)
            .collect();
        let car_inputs: Vec<CarInputRow> = model
            .car_inputs()
            .iter()
            .map(CarInputRow::from_edit)
            .collect();
        let capture_points: Vec<CapturePointRow> = model
            .capture_points()
            .iter()
            .map(CapturePointRow::from_edit)
            .collect();
        let signal_timings: Vec<SignalTimingRow> = model
            .signal_timings()
            .iter()
            .map(SignalTimingRow::from_edit)
            .collect();
        let car_routes: Vec<CarRouteRow> = model
            .car_routes()
            .iter()
            .enumerate()
            .map(|(index, parent)| {
                CarRouteRow::from_edit(
                    parent,
                    model.static_car_routes(index).unwrap_or(&[]),
                )
            })
            .collect();
        let nodes: Vec<NodeRow> = model.nodes().iter().map(NodeRow::from_edit).collect();
        let rsu = model.rsu().map(RsuRow::from_edit);
        let greenbelts: Vec<GreenbeltRow> = model
            .greenbelts()
            .iter()
            .map(GreenbeltRow::from_edit)
            .collect();
        let transects: Vec<TransectRow> = model
            .transects()
            .iter()
            .map(TransectRow::from_edit)
            .collect();
        let queue_counters: Vec<QueueCounterRow> = model
            .queue_counters()
            .iter()
            .map(QueueCounterRow::from_edit)
            .collect();
        let expected_speeds: Vec<ExpectedSpeedRow> = model
            .expected_speeds()
            .iter()
            .map(ExpectedSpeedRow::from_edit)
            .collect();
        let ped_areas: Vec<PedAreaRow> = model.ped_areas().iter().map(PedAreaRow::from_edit).collect();
        let ped_inputs: Vec<PedInputRow> = model
            .ped_inputs()
            .iter()
            .map(PedInputRow::from_edit)
            .collect();
        let zebra_crossings: Vec<ZebraRow> = model
            .zebra_crossings()
            .iter()
            .map(ZebraRow::from_edit)
            .collect();
        let trunk_line = model.trunk_line().map(TrunkLineRow::from_edit);
        let drone_routes: Vec<DroneRouteRow> = model
            .drone_routes()
            .iter()
            .map(DroneRouteRow::from_edit)
            .collect();
        let selected_route = model.routes().first().map(|r| r.road_no);
        let baseline = EditorSnapshot {
            model: model.clone(),
            routes: routes.clone(),
            lanes: lanes.clone(),
            nodes: nodes.clone(),
            nmv: nmv.clone(),
            car_inputs: car_inputs.clone(),
            capture_points: capture_points.clone(),
            signal_timings: signal_timings.clone(),
            car_routes: car_routes.clone(),
            rsu: rsu.clone(),
            greenbelts: greenbelts.clone(),
            transects: transects.clone(),
            queue_counters: queue_counters.clone(),
            expected_speeds: expected_speeds.clone(),
            ped_areas: ped_areas.clone(),
            ped_inputs: ped_inputs.clone(),
            zebra_crossings: zebra_crossings.clone(),
            trunk_line: trunk_line.clone(),
            drone_routes: drone_routes.clone(),
            new_nmv: NmvRow::empty(),
            new_car_input: CarInputRow::empty(),
            new_capture_point: CapturePointRow::empty(),
            new_signal_timing: SignalTimingRow::empty(),
            new_car_route: CarRouteRow::empty(),
            new_rsu: RsuRow::empty(),
            new_greenbelt: GreenbeltRow::empty(),
            new_transect: TransectRow::empty(),
            new_queue_counter: QueueCounterRow::empty(),
            new_expected_speed: ExpectedSpeedRow::empty(),
            new_ped_area: PedAreaRow::empty(),
            new_ped_input: PedInputRow::empty(),
            new_zebra: ZebraRow::empty(),
            new_trunk_line: TrunkLineRow::empty(),
            new_drone_route: DroneRouteRow::empty(),
            new_connector: ["1".into(), "1".into(), "1".into(), "1".into()],
            draft_dirty: false,
        };
        Ok(Self {
            model,
            path: path.to_path_buf(),
            routes,
            lanes,
            nodes,
            nmv,
            new_nmv: NmvRow::empty(),
            car_inputs,
            new_car_input: CarInputRow::empty(),
            capture_points,
            new_capture_point: CapturePointRow::empty(),
            signal_timings,
            new_signal_timing: SignalTimingRow::empty(),
            signal_timing_io_path: String::new(),
            car_routes,
            new_car_route: CarRouteRow::empty(),
            rsu,
            new_rsu: RsuRow::empty(),
            greenbelts,
            new_greenbelt: GreenbeltRow::empty(),
            transects,
            new_transect: TransectRow::empty(),
            queue_counters,
            new_queue_counter: QueueCounterRow::empty(),
            expected_speeds,
            new_expected_speed: ExpectedSpeedRow::empty(),
            ped_areas,
            new_ped_area: PedAreaRow::empty(),
            ped_inputs,
            new_ped_input: PedInputRow::empty(),
            zebra_crossings,
            new_zebra: ZebraRow::empty(),
            trunk_line,
            new_trunk_line: TrunkLineRow::empty(),
            drone_routes,
            new_drone_route: DroneRouteRow::empty(),
            car_route_pick: false,
            car_route_pick_parent: None,
            car_route_marker_edit: false,
            canvas_rsu_add: false,
            draft_dirty: false,
            restored_dirty: false,
            selected_route,
            geometry_edit: false,
            geometry_snap: true,
            route_search: String::new(),
            baseline,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            new_connector: ["1".into(), "1".into(), "1".into(), "1".into()],
            selected_connector: None,
            lane_mode_inner: false,
        })
    }

    /// 用持久化的快照重建会话（ADR-19 启动恢复）。
    ///
    /// `current` 提供模型/18 类行草稿/`new_*` 表单/`draft_dirty`；`path` 与 `baseline` 来自 payload；
    /// `undo`/`redo` 与内存 `Vec` 同序（栈底 → 栈顶）；`model_dirty` 落到 [`Self::restored_dirty`]。
    /// UI 状态字段一律取默认值（面板选中/搜索/画布选线开关不跨进程保留）。
    fn restored(
        current: EditorSnapshot,
        path: PathBuf,
        baseline: EditorSnapshot,
        undo_stack: Vec<EditorSnapshot>,
        redo_stack: Vec<EditorSnapshot>,
        model_dirty: bool,
    ) -> Self {
        let selected_route = current.model.routes().first().map(|route| route.road_no);
        Self {
            model: current.model,
            path,
            routes: current.routes,
            lanes: current.lanes,
            nodes: current.nodes,
            nmv: current.nmv,
            new_nmv: current.new_nmv,
            car_inputs: current.car_inputs,
            new_car_input: current.new_car_input,
            capture_points: current.capture_points,
            new_capture_point: current.new_capture_point,
            signal_timings: current.signal_timings,
            new_signal_timing: current.new_signal_timing,
            signal_timing_io_path: String::new(),
            car_routes: current.car_routes,
            new_car_route: current.new_car_route,
            rsu: current.rsu,
            new_rsu: current.new_rsu,
            greenbelts: current.greenbelts,
            new_greenbelt: current.new_greenbelt,
            transects: current.transects,
            new_transect: current.new_transect,
            queue_counters: current.queue_counters,
            new_queue_counter: current.new_queue_counter,
            expected_speeds: current.expected_speeds,
            new_expected_speed: current.new_expected_speed,
            ped_areas: current.ped_areas,
            new_ped_area: current.new_ped_area,
            ped_inputs: current.ped_inputs,
            new_ped_input: current.new_ped_input,
            zebra_crossings: current.zebra_crossings,
            new_zebra: current.new_zebra,
            trunk_line: current.trunk_line,
            new_trunk_line: current.new_trunk_line,
            drone_routes: current.drone_routes,
            new_drone_route: current.new_drone_route,
            car_route_pick: false,
            car_route_pick_parent: None,
            car_route_marker_edit: false,
            canvas_rsu_add: false,
            draft_dirty: current.draft_dirty,
            restored_dirty: model_dirty,
            selected_route,
            geometry_edit: false,
            geometry_snap: true,
            route_search: String::new(),
            baseline,
            undo_stack,
            redo_stack,
            new_connector: current.new_connector,
            selected_connector: None,
            lane_mode_inner: false,
        }
    }

    fn snapshot(&self) -> EditorSnapshot {
        EditorSnapshot {
            model: self.model.clone(),
            routes: self.routes.clone(),
            lanes: self.lanes.clone(),
            nodes: self.nodes.clone(),
            nmv: self.nmv.clone(),
            car_inputs: self.car_inputs.clone(),
            capture_points: self.capture_points.clone(),
            signal_timings: self.signal_timings.clone(),
            car_routes: self.car_routes.clone(),
            rsu: self.rsu.clone(),
            greenbelts: self.greenbelts.clone(),
            transects: self.transects.clone(),
            queue_counters: self.queue_counters.clone(),
            expected_speeds: self.expected_speeds.clone(),
            ped_areas: self.ped_areas.clone(),
            ped_inputs: self.ped_inputs.clone(),
            zebra_crossings: self.zebra_crossings.clone(),
            trunk_line: self.trunk_line.clone(),
            drone_routes: self.drone_routes.clone(),
            new_nmv: self.new_nmv.clone(),
            new_car_input: self.new_car_input.clone(),
            new_capture_point: self.new_capture_point.clone(),
            new_signal_timing: self.new_signal_timing.clone(),
            new_car_route: self.new_car_route.clone(),
            new_rsu: self.new_rsu.clone(),
            new_greenbelt: self.new_greenbelt.clone(),
            new_transect: self.new_transect.clone(),
            new_queue_counter: self.new_queue_counter.clone(),
            new_expected_speed: self.new_expected_speed.clone(),
            new_ped_area: self.new_ped_area.clone(),
            new_ped_input: self.new_ped_input.clone(),
            new_zebra: self.new_zebra.clone(),
            new_trunk_line: self.new_trunk_line.clone(),
            new_drone_route: self.new_drone_route.clone(),
            new_connector: self.new_connector.clone(),
            draft_dirty: self.draft_dirty,
        }
    }

    fn restore(&mut self, snapshot: EditorSnapshot) {
        self.model = snapshot.model;
        self.routes = snapshot.routes;
        self.lanes = snapshot.lanes;
        self.nodes = snapshot.nodes;
        self.nmv = snapshot.nmv;
        self.car_inputs = snapshot.car_inputs;
        self.capture_points = snapshot.capture_points;
        self.signal_timings = snapshot.signal_timings;
        self.car_routes = snapshot.car_routes;
        self.rsu = snapshot.rsu;
        self.greenbelts = snapshot.greenbelts;
        self.transects = snapshot.transects;
        self.queue_counters = snapshot.queue_counters;
        self.expected_speeds = snapshot.expected_speeds;
        self.ped_areas = snapshot.ped_areas;
        self.ped_inputs = snapshot.ped_inputs;
        self.zebra_crossings = snapshot.zebra_crossings;
        self.trunk_line = snapshot.trunk_line;
        self.drone_routes = snapshot.drone_routes;
        self.new_nmv = snapshot.new_nmv;
        self.new_car_input = snapshot.new_car_input;
        self.new_capture_point = snapshot.new_capture_point;
        self.new_signal_timing = snapshot.new_signal_timing;
        self.new_car_route = snapshot.new_car_route;
        self.new_rsu = snapshot.new_rsu;
        self.new_greenbelt = snapshot.new_greenbelt;
        self.new_transect = snapshot.new_transect;
        self.new_queue_counter = snapshot.new_queue_counter;
        self.new_expected_speed = snapshot.new_expected_speed;
        self.new_ped_area = snapshot.new_ped_area;
        self.new_ped_input = snapshot.new_ped_input;
        self.new_zebra = snapshot.new_zebra;
        self.new_trunk_line = snapshot.new_trunk_line;
        self.new_drone_route = snapshot.new_drone_route;
        self.new_connector = snapshot.new_connector;
        self.draft_dirty = snapshot.draft_dirty;
    }

    /// 压入一步撤销快照并清空重做栈；超过上限丢弃最旧一步。
    fn push_undo(&mut self, before: EditorSnapshot) {
        self.undo_stack.push(before);
        if self.undo_stack.len() > MAX_UNDO_STEPS {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    /// 保存/另存为成功后的新基线：清空撤销/重做历史。
    fn reset_history(&mut self) {
        self.baseline = self.snapshot();
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    fn undo(&mut self) -> bool {
        let Some(previous) = self.undo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        self.restore(previous);
        self.redo_stack.push(current);
        true
    }

    fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        self.restore(next);
        self.undo_stack.push(current);
        true
    }

    fn dirty(&self) -> bool {
        self.draft_dirty || self.model.dirty() || self.restored_dirty
    }

    /// 把路由/车道草稿全部应用到模型；任一字段解析失败则不写入任何模型改动
    /// （先在模型副本上应用，全部成功才替换，保证失败路径无副作用）。
    fn apply_drafts(&mut self) -> Result<(), String> {
        let mut model = self.model.clone();
        apply_drafts_to(&mut model, &self.routes, &self.lanes, &self.nodes)?;
        self.model = model;
        self.backfill_route_drafts();
        Ok(())
    }

    /// 从模型回填草稿的路段摘要（折线长/几何/车道数/宽度），供面板显示与应急线属性。
    fn backfill_route_drafts(&mut self) {
        for row in &mut self.routes {
            if let Some(updated) = self.model.routes().iter().find(|r| r.road_no == row.road_no)
            {
                row.length = updated.length;
                row.geom = updated.geom.clone();
                row.geom_dirty = false;
                row.lane_num = updated.lane_num.to_string();
                row.width = updated.width.to_string();
            }
        }
    }

    /// 按模式调整车道数：草稿与车道数调整在模型副本上一次成事，失败不留任何改动。
    ///
    /// 外侧裁减被普通连接器引用时按 T-911C 语义删除这些连接器并重排 `linkIndex`；
    /// 内侧模式按 T-911E 语义平移/删除普通连接器车道号（该路段存在 rd/ramp 引用时拒绝）。
    fn set_lane_num(&mut self, road_no: i32, new_lane_num: i32) -> Result<Vec<ConnectorKey>, String> {
        let mut model = self.model.clone();
        apply_drafts_to(&mut model, &self.routes, &self.lanes, &self.nodes)?;
        let mode = match (self.lane_mode_inner, new_lane_num >= self.lane_count(road_no)) {
            (false, true) => LaneChangeMode::OuterIncrease,
            (false, false) => LaneChangeMode::OuterDecrease,
            (true, true) => LaneChangeMode::InnerIncrease,
            (true, false) => LaneChangeMode::InnerDecrease,
        };
        let dropped = model.set_lane_num_mode(road_no, new_lane_num, mode)?;
        self.model = model;
        self.refresh_lane_drafts();
        Ok(dropped)
    }

    fn lane_count(&self, road_no: i32) -> i32 {
        self.model
            .lanes()
            .iter()
            .filter(|lane| lane.road_no == road_no)
            .count() as i32
    }

    /// 新增一条普通连接器（表单值来自 `new_connector`）。
    fn add_connector(&mut self) -> Result<(), String> {
        let mut model = self.model.clone();
        apply_drafts_to(&mut model, &self.routes, &self.lanes, &self.nodes)?;
        let fields = self.new_connector.clone();
        model.add_connector(
            parse_i32(&fields[0], "起点路段")?,
            parse_i32(&fields[1], "起点车道")?,
            parse_i32(&fields[2], "终点路段")?,
            parse_i32(&fields[3], "终点车道")?,
        )?;
        self.model = model;
        self.selected_connector = Some(self.model.connectors().len().saturating_sub(1));
        Ok(())
    }

    /// 删除选中的普通连接器（`linkIndex` 由模型重排）。
    fn remove_selected_connector(&mut self) -> Result<(), String> {
        let index = self
            .selected_connector
            .ok_or_else(|| "未选中连接器".to_string())?;
        let key = self
            .model
            .connectors()
            .get(index)
            .map(|conn| ConnectorKey {
                node_id: conn.node_id,
                from_edge: conn.from_edge,
                from_lane: conn.from_lane,
                to_edge: conn.to_edge,
                to_lane: conn.to_lane,
            })
            .ok_or_else(|| format!("连接器下标越界: {index}"))?;
        self.model.remove_connector(key)?;
        self.selected_connector = None;
        Ok(())
    }

    /// 重算全部普通连接器的 shape/length。
    fn rebuild_connectors(&mut self) -> Result<(), String> {
        let mut model = self.model.clone();
        apply_drafts_to(&mut model, &self.routes, &self.lanes, &self.nodes)?;
        model.rebuild_connectors()?;
        self.model = model;
        Ok(())
    }

    /// 从模型重建车道草稿与路段车道数/宽度（保留应急内存标志）。
    fn refresh_lane_drafts(&mut self) {
        let previous: Vec<(i32, i32, bool)> = self
            .lanes
            .iter()
            .map(|lane| (lane.road_no, lane.lane_no, lane.emergency))
            .collect();
        self.lanes = self
            .model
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
                emergency: previous
                    .iter()
                    .find(|(edge, lane, _)| *edge == l.road_no && *lane == l.lane_no)
                    .is_some_and(|(_, _, emergency)| *emergency),
            })
            .collect();
        for row in &mut self.routes {
            if let Some(updated) = self.model.routes().iter().find(|r| r.road_no == row.road_no)
            {
                row.lane_num = updated.lane_num.to_string();
                row.width = updated.width.to_string();
            }
        }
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

    /// 几何拖拽吸附：在全部路段控制点中取距离 `(x,y)` ≤ `tolerance`（米）的最近点，
    /// 排除当前路段被拖的第 `dragged_index` 个点自身；未开吸附/容差非法/无命中/非有限输入 ⇒ 原样返回。
    fn snap_geometry_point(
        &self,
        dragged_index: usize,
        x: f64,
        y: f64,
        tolerance: f64,
    ) -> [f64; 2] {
        if !self.geometry_snap
            || !(x.is_finite() && y.is_finite())
            || !(tolerance.is_finite() && tolerance > 0.0)
        {
            return [x, y];
        }
        let mut best: Option<(f64, [f64; 2])> = None;
        for row in &self.routes {
            let is_selected = Some(row.road_no) == self.selected_route;
            for (point_idx, p) in row.geom.iter().enumerate() {
                if is_selected && point_idx == dragged_index {
                    continue;
                }
                if !(p.x.is_finite() && p.y.is_finite()) {
                    continue;
                }
                let distance = ((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt();
                if distance > tolerance {
                    continue;
                }
                if best.is_none_or(|(best_d, _)| distance < best_d) {
                    best = Some((distance, [p.x, p.y]));
                }
            }
        }
        best.map(|(_, point)| point).unwrap_or([x, y])
    }

    fn selected_route_index(&self) -> Option<usize> {
        let road_no = self.selected_route?;
        self.routes.iter().position(|r| r.road_no == road_no)
    }

    /// 画布选线的有效活动父编号（模型里已不存在则视为起点态）。
    fn effective_car_route_pick_parent(&self) -> Option<i32> {
        self.car_route_pick_parent.filter(|no| {
            self.model
                .car_routes()
                .iter()
                .any(|route| route.car_route_no == *no)
        })
    }

    /// 唯一写入点：关闭/开启画布选线；从关闭切到开启时复位为起点态。
    fn set_car_route_pick(&mut self, enabled: bool) {
        if enabled && !self.car_route_pick {
            self.car_route_pick_parent = None;
        }
        self.car_route_pick = enabled;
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

    /// 当前草稿/模型相对最近一次保存基线的可读差异行；无差异返回空。
    fn diff_lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for cur in &self.routes {
            let Some(base) = self.baseline.routes.iter().find(|r| r.road_no == cur.road_no) else {
                out.push(format!("路段 {}: 新增", cur.road_no));
                continue;
            };
            for (label, old, new) in [
                ("名称", &base.name, &cur.name), ("描述", &base.desp, &cur.desp),
                ("通行能力", &base.capacity, &cur.capacity), ("宽度", &base.width, &cur.width),
                ("等级", &base.road_level, &cur.road_level),
                ("车道数", &base.lane_num, &cur.lane_num),
            ] {
                if old != new { out.push(format!("路段 {} {label}: {old:?} → {new:?}", cur.road_no)); }
            }
            if cur.geom != base.geom {
                out.push(format!("路段 {} 几何: {} 点（{:.2} m）→ {} 点（{:.2} m）",
                    cur.road_no, base.geom.len(), geom_polyline_len(&base.geom), cur.geom.len(), geom_polyline_len(&cur.geom)));
            } else if cur.geom_dirty {
                out.push(format!("路段 {} 几何: 控制点未变化（保存将规范化 geom/length 文本）", cur.road_no));
            }
        }
        for cur in &self.lanes {
            let Some(base) = self.baseline.lanes.iter().find(|l| l.road_no == cur.road_no && l.lane_no == cur.lane_no) else {
                out.push(format!("车道 {}/{}: 新增", cur.road_no, cur.lane_no));
                continue;
            };
            for (label, old, new) in [
                ("限速", &base.speed, &cur.speed), ("宽度", &base.width, &cur.width),
                ("允许", &base.allow, &cur.allow), ("限行", &base.disallow, &cur.disallow),
                ("左换道", &base.change_left, &cur.change_left), ("右换道", &base.change_right, &cur.change_right),
                ("节点", &base.node_id, &cur.node_id),
            ] {
                if old != new { out.push(format!("车道 {}/{} {label}: {old:?} → {new:?}", cur.road_no, cur.lane_no)); }
            }
            if cur.acceleration != base.acceleration {
                out.push(format!("车道 {}/{} 加速: {} → {}", cur.road_no, cur.lane_no, yn(base.acceleration), yn(cur.acceleration)));
            }
            if cur.emergency != base.emergency {
                out.push(format!("车道 {}/{} 应急: {} → {}", cur.road_no, cur.lane_no, yn(base.emergency), yn(cur.emergency)));
            }
        }
        for base in &self.baseline.lanes {
            if !self
                .lanes
                .iter()
                .any(|lane| lane.road_no == base.road_no && lane.lane_no == base.lane_no)
            {
                out.push(format!("车道 {}/{}: 删除", base.road_no, base.lane_no));
            }
        }
        // 连接器：按拓扑键对比基线模型（新增 / 删除 / 修改）。
        let base_conn = self.baseline.model.connectors();
        let cur_conn = self.model.connectors();
        for conn in cur_conn {
            let key = (conn.from_edge, conn.from_lane, conn.to_edge, conn.to_lane);
            match base_conn.iter().find(|c| {
                (c.from_edge, c.from_lane, c.to_edge, c.to_lane) == key
            }) {
                None => out.push(format!(
                    "连接器 新增 {}:{} → {}:{}（nodeId={} linkIndex={} length={:.2}）",
                    conn.from_edge, conn.from_lane, conn.to_edge, conn.to_lane,
                    conn.node_id, conn.link_index, conn.length
                )),
                Some(base) if base != conn => out.push(format!(
                    "连接器 修改 {}:{} → {}:{}: linkIndex {} → {}，length {:.2} → {:.2}，shape {} → {}",
                    conn.from_edge, conn.from_lane, conn.to_edge, conn.to_lane,
                    base.link_index, conn.link_index, base.length, conn.length,
                    shape_brief(&base.shape), shape_brief(&conn.shape)
                )),
                Some(_) => {}
            }
        }
        for base in base_conn {
            let key = (base.from_edge, base.from_lane, base.to_edge, base.to_lane);
            if !cur_conn.iter().any(|c| {
                (c.from_edge, c.from_lane, c.to_edge, c.to_lane) == key
            }) {
                out.push(format!(
                    "连接器 删除 {}:{} → {}:{}（nodeId={}）",
                    base.from_edge, base.from_lane, base.to_edge, base.to_lane, base.node_id
                ));
            }
        }
        // 节点坐标：只报 x/y/z 元数据变化（不涉及路段几何）。
        for cur in &self.nodes {
            let Some(base) = self.baseline.nodes.iter().find(|n| n.num == cur.num) else {
                out.push(format!("节点 {}: 新增", cur.num));
                continue;
            };
            for (axis, old, new) in [
                ("x", &base.x, &cur.x),
                ("y", &base.y, &cur.y),
                ("z", &base.z, &cur.z),
            ] {
                if old != new {
                    out.push(format!("节点 {} {axis}: {old} → {new}", cur.num));
                }
            }
        }
        // 应急车道勾选会直接改模型线属性；按基线模型逐条对比（即使应急标志已来回切换）。
        for cur in self.model.lanes() {
            let Some(base) = self.baseline.model.lanes().iter().find(|l| l.road_no == cur.road_no && l.lane_no == cur.lane_no) else { continue; };
            for (label, old, new) in [
                ("inputLeftLine", &base.input_left_line, &cur.input_left_line),
                ("inputRightLine", &base.input_right_line, &cur.input_right_line),
            ] {
                if old != new { out.push(format!("车道 {}/{} {label}: {old:?} → {new:?}", cur.road_no, cur.lane_no)); }
            }
        }
        // NMV 输入表增删改已即时落到模型；按索引对比基线。
        let base_nmv = self.baseline.model.nmv_inputs();
        let cur_nmv = self.model.nmv_inputs();
        for i in 0..base_nmv.len().max(cur_nmv.len()) {
            match (base_nmv.get(i), cur_nmv.get(i)) {
                (None, Some(n)) => out.push(format!("非机动车输入 新增 #{}: 路段{} 编号{} 名称{:?} 时间{}..{} 流量{}",
                    i + 1, n.road_no, n.fino, n.fi_name, n.start_time, n.end_time, n.volume)),
                (Some(o), None) => out.push(format!("非机动车输入 删除 #{}: 路段{} 编号{} 名称{:?}", i + 1, o.road_no, o.fino, o.fi_name)),
                (Some(o), Some(n)) if o != n => out.push(format!("非机动车输入 修改 #{}: {:?} → {:?}", i + 1, o, n)),
                _ => {}
            }
        }
        // 车辆输入 / 数据采集点 / 信号配时：同样按索引对比基线模型。
        let base_ci = self.baseline.model.car_inputs();
        let cur_ci = self.model.car_inputs();
        for i in 0..base_ci.len().max(cur_ci.len()) {
            match (base_ci.get(i), cur_ci.get(i)) {
                (None, Some(n)) => out.push(format!(
                    "车辆输入 新增 #{}: cino={} 路段{} 名称{:?} 时间{}..{} 流量{}",
                    i + 1, n.cino, n.road_no, n.ci_name, n.start_time, n.end_time, n.volume
                )),
                (Some(o), None) => out.push(format!(
                    "车辆输入 删除 #{}: cino={} 路段{} 名称{:?}",
                    i + 1, o.cino, o.road_no, o.ci_name
                )),
                (Some(o), Some(n)) if o != n => {
                    if (o.start_time, o.end_time) != (n.start_time, n.end_time) {
                        out.push(format!(
                            "车辆输入 #{} 时间: {}..{} → {}..{}",
                            i + 1, o.start_time, o.end_time, n.start_time, n.end_time
                        ));
                    }
                    if o.volume != n.volume {
                        out.push(format!("车辆输入 #{} 流量: {} → {}", i + 1, o.volume, n.volume));
                    }
                    let other_changed = o.cino != n.cino
                        || o.ci_name != n.ci_name
                        || o.road_no != n.road_no
                        || o.node_id != n.node_id
                        || o.big_car_ratio != n.big_car_ratio
                        || o.mid_car_ratio != n.mid_car_ratio
                        || o.small_car_ratio != n.small_car_ratio;
                    if other_changed {
                        out.push(format!(
                            "车辆输入 #{} 修改: {:?} → {:?}",
                            i + 1, o, n
                        ));
                    }
                }
                _ => {}
            }
        }
        let base_cp = self.baseline.model.capture_points();
        let cur_cp = self.model.capture_points();
        for i in 0..base_cp.len().max(cur_cp.len()) {
            match (base_cp.get(i), cur_cp.get(i)) {
                (None, Some(n)) => out.push(format!(
                    "采集点 新增 #{}: dcNo={} 名称{:?} 路段{}/车道{} 位置{}",
                    i + 1, n.dc_no, n.dc_name, n.road_no, n.lane_no, n.location
                )),
                (Some(o), None) => out.push(format!(
                    "采集点 删除 #{}: dcNo={} 名称{:?}",
                    i + 1, o.dc_no, o.dc_name
                )),
                (Some(o), Some(n)) if o != n => out.push(format!(
                    "采集点 修改 #{}: {:?} → {:?}",
                    i + 1, o, n
                )),
                _ => {}
            }
        }
        let base_st = self.baseline.model.signal_timings();
        let cur_st = self.model.signal_timings();
        for i in 0..base_st.len().max(cur_st.len()) {
            match (base_st.get(i), cur_st.get(i)) {
                (None, Some(n)) => out.push(format!(
                    "信号配时 新增 #{}: 节点{} 相位{} 名称{:?} 状态{:?} 时长{} 相位差{}",
                    i + 1, n.node_id, n.phase_no, n.phase_name, n.phase_state, n.phase_duration, n.offset
                )),
                (Some(o), None) => out.push(format!(
                    "信号配时 删除 #{}: 节点{} 相位{} 名称{:?}",
                    i + 1, o.node_id, o.phase_no, o.phase_name
                )),
                (Some(o), Some(n)) if o != n => {
                    let other_changed = o.node_id != n.node_id
                        || o.phase_no != n.phase_no
                        || o.phase_name != n.phase_name
                        || o.phase_state != n.phase_state
                        || o.ped_phase_state != n.ped_phase_state
                        || o.next_phase != n.next_phase
                        || o.phase_duration != n.phase_duration
                        || o.offset != n.offset;
                    if other_changed {
                        out.push(format!(
                            "信号配时 修改 #{}: {:?} → {:?}",
                            i + 1, o, n
                        ));
                    }
                }
                _ => {}
            }
        }
        // RSU：主 RSU 单条（新增 / 删除 / 修改）。
        match (self.baseline.model.rsu(), self.model.rsu()) {
            (None, Some(n)) => out.push(format!(
                "RSU 新增: 名称{:?} 编号{} 位置[{},{}] 半径{} 路段{} 启用{}",
                n.name, n.rsu_no, n.x, n.y, n.radius, n.road_no, n.enabled
            )),
            (Some(o), None) => out.push(format!(
                "RSU 删除: 名称{:?} 编号{}",
                o.name, o.rsu_no
            )),
            (Some(o), Some(n)) if o != n => out.push(format!("RSU 修改: {:?} → {:?}", o, n)),
            _ => {}
        }
        // 绿化带：按索引对比基线模型。
        let base_gb = self.baseline.model.greenbelts();
        let cur_gb = self.model.greenbelts();
        for i in 0..base_gb.len().max(cur_gb.len()) {
            match (base_gb.get(i), cur_gb.get(i)) {
                (None, Some(n)) => out.push(format!(
                    "绿化带 新增 #{}: num={} 宽度{} 点数{}",
                    i + 1,
                    n.num,
                    n.greenbelt_width,
                    n.geom.len()
                )),
                (Some(o), None) => out.push(format!("绿化带 删除 #{}: num={}", i + 1, o.num)),
                (Some(o), Some(n)) if o != n => out.push(format!(
                    "绿化带 修改 #{}: {:?} → {:?}",
                    i + 1, o, n
                )),
                _ => {}
            }
        }
        // 断面：按索引对比基线模型。
        let base_tr = self.baseline.model.transects();
        let cur_tr = self.model.transects();
        for i in 0..base_tr.len().max(cur_tr.len()) {
            match (base_tr.get(i), cur_tr.get(i)) {
                (None, Some(n)) => out.push(format!(
                    "断面 新增 #{}: 路段{} 编号{} 名称{:?} 位置{} 段索引{}",
                    i + 1,
                    n.road_no,
                    n.transect_no,
                    n.transect_name,
                    n.location,
                    n.section_index
                )),
                (Some(o), None) => out.push(format!(
                    "断面 删除 #{}: 路段{} 编号{}",
                    i + 1,
                    o.road_no,
                    o.transect_no
                )),
                (Some(o), Some(n)) if o != n => out.push(format!(
                    "断面 修改 #{}: {:?} → {:?}",
                    i + 1, o, n
                )),
                _ => {}
            }
        }
        // 排队计数器：按索引对比基线模型。
        let base_qc = self.baseline.model.queue_counters();
        let cur_qc = self.model.queue_counters();
        for i in 0..base_qc.len().max(cur_qc.len()) {
            match (base_qc.get(i), cur_qc.get(i)) {
                (None, Some(n)) => out.push(format!(
                    "排队计数器 新增 #{}: id={} 路段{} 编号{} 名称{:?} 位置{} 路口{}",
                    i + 1,
                    n.id,
                    n.road_no,
                    n.qc_no,
                    n.qc_name,
                    n.location,
                    n.node_id
                )),
                (Some(o), None) => out.push(format!(
                    "排队计数器 删除 #{}: id={} 路段{} 编号{}",
                    i + 1,
                    o.id,
                    o.road_no,
                    o.qc_no
                )),
                (Some(o), Some(n)) if o != n => out.push(format!(
                    "排队计数器 修改 #{}: {:?} → {:?}",
                    i + 1, o, n
                )),
                _ => {}
            }
        }
        // 期望速度：按 id 对齐（删非尾行不误报「修改」）。
        let base_es = self.baseline.model.expected_speeds();
        let cur_es = self.model.expected_speeds();
        for n in cur_es {
            match base_es.iter().find(|o| o.id == n.id) {
                None => out.push(format!(
                    "期望速度 新增 #{}: id={} 路段{}/车道{} 编号{} 名称{:?} 时间{}..{} 位置{}",
                    n.id,
                    n.id,
                    n.road_no,
                    n.lane_no,
                    n.es_no,
                    n.es_name,
                    n.start_time,
                    n.end_time,
                    n.location
                )),
                Some(o) if o != n => out.push(format!(
                    "期望速度 修改 #{}: {:?} → {:?}",
                    n.id, o, n
                )),
                _ => {}
            }
        }
        for o in base_es {
            if !cur_es.iter().any(|n| n.id == o.id) {
                out.push(format!(
                    "期望速度 删除 #{}: id={} 路段{}/车道{} 编号{}",
                    o.id, o.id, o.road_no, o.lane_no, o.es_no
                ));
            }
        }
        // 行人区：按索引对比基线模型。
        let base_pa = self.baseline.model.ped_areas();
        let cur_pa = self.model.ped_areas();
        for i in 0..base_pa.len().max(cur_pa.len()) {
            match (base_pa.get(i), cur_pa.get(i)) {
                (None, Some(n)) => out.push(format!(
                    "行人区 新增 #{}: id={} 边长{} 位置({},{})",
                    i + 1,
                    n.id,
                    n.length,
                    n.x,
                    n.y
                )),
                (Some(o), None) => out.push(format!("行人区 删除 #{}: id={}", i + 1, o.id)),
                (Some(o), Some(n)) if o != n => out.push(format!(
                    "行人区 修改 #{}: {:?} → {:?}",
                    i + 1, o, n
                )),
                _ => {}
            }
        }
        // 行人输入：按索引对比基线模型。
        let base_pi = self.baseline.model.ped_inputs();
        let cur_pi = self.model.ped_inputs();
        for i in 0..base_pi.len().max(cur_pi.len()) {
            match (base_pi.get(i), cur_pi.get(i)) {
                (None, Some(n)) => out.push(format!(
                    "行人输入 新增 #{}: 区域{} 路口{} 时间{}..{} 人次{}",
                    i + 1,
                    n.area_id,
                    n.node_id,
                    n.start_time,
                    n.end_time,
                    n.volume
                )),
                (Some(o), None) => out.push(format!(
                    "行人输入 删除 #{}: 区域{} 时间{}..{}",
                    i + 1,
                    o.area_id,
                    o.start_time,
                    o.end_time
                )),
                (Some(o), Some(n)) if o != n => out.push(format!(
                    "行人输入 修改 #{}: {:?} → {:?}",
                    i + 1, o, n
                )),
                _ => {}
            }
        }
        // 斑马线：按索引对比基线模型。
        let base_z = self.baseline.model.zebra_crossings();
        let cur_z = self.model.zebra_crossings();
        for i in 0..base_z.len().max(cur_z.len()) {
            match (base_z.get(i), cur_z.get(i)) {
                (None, Some(n)) => out.push(format!(
                    "斑马线 新增 #{}: id={} 路口{} 路段{} 连接区域{:?}",
                    i + 1,
                    n.id,
                    n.node_id,
                    n.road_no,
                    n.connected_areas
                )),
                (Some(o), None) => out.push(format!(
                    "斑马线 删除 #{}: id={} 路口{} 路段{}",
                    i + 1,
                    o.id,
                    o.node_id,
                    o.road_no
                )),
                (Some(o), Some(n)) if o != n => out.push(format!(
                    "斑马线 修改 #{}: {:?} → {:?}",
                    i + 1, o, n
                )),
                _ => {}
            }
        }
        // 干线：单条（新增 / 删除 / 修改）。
        match (self.baseline.model.trunk_line(), self.model.trunk_line()) {
            (None, Some(n)) => out.push(format!(
                "干线 新增: 编号{} 名称{:?} 最小路段{} 最大路段{} 最小里程桩{} 最大里程桩{}",
                n.trunk_no,
                n.trunk_name,
                n.min_edge_id,
                n.max_edge_id,
                n.min_edge_clo,
                n.max_edge_clo
            )),
            (Some(o), None) => out.push(format!(
                "干线 删除: 编号{} 名称{:?}",
                o.trunk_no, o.trunk_name
            )),
            (Some(o), Some(n)) if o != n => out.push(format!("干线 修改: {:?} → {:?}", o, n)),
            _ => {}
        }
        // 无人机航线：按索引对比基线模型。
        let base_dr = self.baseline.model.drone_routes();
        let cur_dr = self.model.drone_routes();
        for i in 0..base_dr.len().max(cur_dr.len()) {
            match (base_dr.get(i), cur_dr.get(i)) {
                (None, Some(n)) => out.push(format!(
                    "无人机航线 新增 #{}: dno={} 名称{:?} 时间{}..{} 起点{:?} 终点{:?} 速度{} 高度{}",
                    i + 1,
                    n.dno,
                    n.d_name,
                    n.start_time,
                    n.end_time,
                    n.start,
                    n.end,
                    n.speed,
                    n.height
                )),
                (Some(o), None) => out.push(format!(
                    "无人机航线 删除 #{}: dno={} 名称{:?}",
                    i + 1,
                    o.dno,
                    o.d_name
                )),
                (Some(o), Some(n)) if o != n => out.push(format!(
                    "无人机航线 修改 #{}: {:?} → {:?}",
                    i + 1, o, n
                )),
                _ => {}
            }
        }
        // 车辆路径父表与按父嵌套的静态路径子表：按编号匹配，避免删除父导致后续索引错位、误报子行修改。
        let base_cr = self.baseline.model.car_routes();
        let cur_cr = self.model.car_routes();
        for (b_idx, base) in base_cr.iter().enumerate() {
            match cur_cr
                .iter()
                .position(|route| route.car_route_no == base.car_route_no)
            {
                None => {
                    out.push(format!(
                        "车辆路径 删除 编号{}: 名称{:?}",
                        base.car_route_no, base.cr_name
                    ));
                    for base_child in self
                        .baseline
                        .model
                        .static_car_routes(b_idx)
                        .unwrap_or(&[])
                    {
                        out.push(format!(
                            "静态车辆路径 删除 父编号{} 编号{}: 名称{:?}",
                            base.car_route_no,
                            base_child.static_car_route_no,
                            base_child.scr_name
                        ));
                    }
                }
                Some(c_idx) => {
                    let cur = &cur_cr[c_idx];
                    if cur != base {
                        out.push(format!(
                            "车辆路径 修改 编号{}: {:?} → {:?}",
                            base.car_route_no, base, cur
                        ));
                    }
                    let base_children = self
                        .baseline
                        .model
                        .static_car_routes(b_idx)
                        .unwrap_or(&[]);
                    let cur_children = self.model.static_car_routes(c_idx).unwrap_or(&[]);
                    for base_child in base_children {
                        match cur_children.iter().find(|route| {
                            route.static_car_route_no == base_child.static_car_route_no
                        }) {
                            None => out.push(format!(
                                "静态车辆路径 删除 父编号{} 编号{}: 名称{:?}",
                                base.car_route_no,
                                base_child.static_car_route_no,
                                base_child.scr_name
                            )),
                            Some(cur_child) if cur_child != base_child => out.push(format!(
                                "静态车辆路径 修改 父编号{} 编号{}: {:?} → {:?}",
                                base.car_route_no,
                                base_child.static_car_route_no,
                                base_child,
                                cur_child
                            )),
                            _ => {}
                        }
                    }
                    for cur_child in cur_children {
                        if !base_children
                            .iter()
                            .any(|route| route.static_car_route_no == cur_child.static_car_route_no)
                        {
                            out.push(format!(
                                "静态车辆路径 新增 父编号{} 编号{}: 名称{:?} 目的路段{} 位置{} 流量{}",
                                base.car_route_no,
                                cur_child.static_car_route_no,
                                cur_child.scr_name,
                                cur_child.des_road_no,
                                cur_child.location,
                                cur_child.volume
                            ));
                        }
                    }
                }
            }
        }
        for (c_idx, cur) in cur_cr.iter().enumerate() {
            if base_cr
                .iter()
                .any(|base| base.car_route_no == cur.car_route_no)
            {
                continue;
            }
            out.push(format!(
                "车辆路径 新增 编号{}: 名称{:?} 路段{} 位置{}",
                cur.car_route_no, cur.cr_name, cur.road_no, cur.location
            ));
            for cur_child in self.model.static_car_routes(c_idx).unwrap_or(&[]) {
                out.push(format!(
                    "静态车辆路径 新增 父编号{} 编号{}: 名称{:?} 目的路段{} 位置{} 流量{}",
                    cur.car_route_no,
                    cur_child.static_car_route_no,
                    cur_child.scr_name,
                    cur_child.des_road_no,
                    cur_child.location,
                    cur_child.volume
                ));
            }
        }
        out
    }

    fn save(&mut self) -> Result<PathBuf, String> {
        self.apply_drafts()?;
        let path = self.path.clone();
        self.model.save_and_validate(&path)?;
        self.draft_dirty = false;
        self.restored_dirty = false;
        self.reset_history();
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
        self.restored_dirty = false;
        self.reset_history();
        Ok(path)
    }

    fn add_nmv(&mut self) -> Result<(), String> {
        let edit = self.new_nmv.parse()?;
        self.model.add_nmv_input(edit)?;
        self.nmv.push(self.new_nmv.clone());
        Ok(())
    }

    fn update_nmv(&mut self, index: usize) -> Result<(), String> {
        let edit = self
            .nmv
            .get(index)
            .ok_or_else(|| format!("非机动车输入索引越界: {index}"))?
            .parse()?;
        self.model.update_nmv_input(index, edit)
    }

    fn remove_nmv(&mut self, index: usize) -> Result<(), String> {
        self.model.remove_nmv_input(index)?;
        self.nmv.remove(index);
        Ok(())
    }

    fn add_car_input(&mut self) -> Result<(), String> {
        let edit = self.new_car_input.parse()?;
        self.model.add_car_input(edit)?;
        self.car_inputs.push(self.new_car_input.clone());
        Ok(())
    }

    fn update_car_input(&mut self, index: usize) -> Result<(), String> {
        let edit = self
            .car_inputs
            .get(index)
            .ok_or_else(|| format!("车辆输入索引越界: {index}"))?
            .parse()?;
        self.model.update_car_input(index, edit)
    }

    fn remove_car_input(&mut self, index: usize) -> Result<(), String> {
        self.model.remove_car_input(index)?;
        self.car_inputs.remove(index);
        Ok(())
    }

    fn add_capture_point(&mut self) -> Result<(), String> {
        let edit = self.new_capture_point.parse()?;
        self.model.add_capture_point(edit)?;
        self.capture_points.push(self.new_capture_point.clone());
        Ok(())
    }

    fn update_capture_point(&mut self, index: usize) -> Result<(), String> {
        let edit = self
            .capture_points
            .get(index)
            .ok_or_else(|| format!("采集点索引越界: {index}"))?
            .parse()?;
        self.model.update_capture_point(index, edit)
    }

    fn remove_capture_point(&mut self, index: usize) -> Result<(), String> {
        self.model.remove_capture_point(index)?;
        self.capture_points.remove(index);
        Ok(())
    }

    fn add_rsu(&mut self) -> Result<(), String> {
        let edit = self.new_rsu.parse()?;
        self.model.add_rsu(edit)?;
        self.rsu = Some(self.new_rsu.clone());
        Ok(())
    }

    fn update_rsu(&mut self) -> Result<(), String> {
        let edit = self
            .rsu
            .as_ref()
            .ok_or_else(|| "当前路网没有 RSU".to_string())?
            .parse()?;
        self.model.update_rsu(edit)
    }

    fn remove_rsu(&mut self) -> Result<(), String> {
        self.model.remove_rsu()?;
        self.rsu = None;
        Ok(())
    }

    fn add_greenbelt(&mut self) -> Result<(), String> {
        let edit = self.new_greenbelt.parse()?;
        self.model.add_greenbelt(edit)?;
        self.greenbelts.push(self.new_greenbelt.clone());
        Ok(())
    }

    fn update_greenbelt(&mut self, index: usize) -> Result<(), String> {
        let edit = self
            .greenbelts
            .get(index)
            .ok_or_else(|| format!("绿化带索引越界: {index}"))?
            .parse()?;
        self.model.update_greenbelt(index, edit)
    }

    fn remove_greenbelt(&mut self, index: usize) -> Result<(), String> {
        self.model.remove_greenbelt(index)?;
        self.greenbelts.remove(index);
        Ok(())
    }

    fn add_transect(&mut self) -> Result<(), String> {
        let edit = self.new_transect.parse()?;
        self.model.add_transect(edit)?;
        self.transects.push(self.new_transect.clone());
        Ok(())
    }

    fn update_transect(&mut self, index: usize) -> Result<(), String> {
        let edit = self
            .transects
            .get(index)
            .ok_or_else(|| format!("断面索引越界: {index}"))?
            .parse()?;
        self.model.update_transect(index, edit)
    }

    fn remove_transect(&mut self, index: usize) -> Result<(), String> {
        self.model.remove_transect(index)?;
        self.transects.remove(index);
        Ok(())
    }

    fn add_queue_counter(&mut self) -> Result<(), String> {
        let edit = self.new_queue_counter.parse()?;
        self.model.add_queue_counter(edit)?;
        self.queue_counters.push(self.new_queue_counter.clone());
        Ok(())
    }

    fn update_queue_counter(&mut self, index: usize) -> Result<(), String> {
        let edit = self
            .queue_counters
            .get(index)
            .ok_or_else(|| format!("排队计数器索引越界: {index}"))?
            .parse()?;
        self.model.update_queue_counter(index, edit)
    }

    fn remove_queue_counter(&mut self, index: usize) -> Result<(), String> {
        self.model.remove_queue_counter(index)?;
        self.queue_counters.remove(index);
        Ok(())
    }

    fn add_expected_speed(&mut self) -> Result<(), String> {
        let edit = self.new_expected_speed.parse()?;
        self.model.add_expected_speed(edit)?;
        self.expected_speeds.push(self.new_expected_speed.clone());
        Ok(())
    }

    fn update_expected_speed(&mut self, index: usize) -> Result<(), String> {
        let edit = self
            .expected_speeds
            .get(index)
            .ok_or_else(|| format!("期望速度索引越界: {index}"))?
            .parse()?;
        self.model.update_expected_speed(index, edit)
    }

    fn remove_expected_speed(&mut self, index: usize) -> Result<(), String> {
        self.model.remove_expected_speed(index)?;
        self.expected_speeds.remove(index);
        Ok(())
    }

    fn add_ped_area(&mut self) -> Result<(), String> {
        let edit = self.new_ped_area.parse()?;
        self.model.add_ped_area(edit)?;
        self.ped_areas.push(self.new_ped_area.clone());
        Ok(())
    }

    fn update_ped_area(&mut self, index: usize) -> Result<(), String> {
        let edit = self
            .ped_areas
            .get(index)
            .ok_or_else(|| format!("行人区索引越界: {index}"))?
            .parse()?;
        self.model.update_ped_area(index, edit)
    }

    fn remove_ped_area(&mut self, index: usize) -> Result<(), String> {
        self.model.remove_ped_area(index)?;
        self.ped_areas.remove(index);
        Ok(())
    }

    fn add_ped_input(&mut self) -> Result<(), String> {
        let edit = self.new_ped_input.parse()?;
        self.model.add_ped_input(edit)?;
        self.ped_inputs.push(self.new_ped_input.clone());
        Ok(())
    }

    fn update_ped_input(&mut self, index: usize) -> Result<(), String> {
        let edit = self
            .ped_inputs
            .get(index)
            .ok_or_else(|| format!("行人输入索引越界: {index}"))?
            .parse()?;
        self.model.update_ped_input(index, edit)
    }

    fn remove_ped_input(&mut self, index: usize) -> Result<(), String> {
        self.model.remove_ped_input(index)?;
        self.ped_inputs.remove(index);
        Ok(())
    }

    fn add_zebra_crossing(&mut self) -> Result<(), String> {
        let edit = self.new_zebra.parse()?;
        self.model.add_zebra_crossing(edit)?;
        self.zebra_crossings.push(self.new_zebra.clone());
        Ok(())
    }

    fn update_zebra_crossing(&mut self, index: usize) -> Result<(), String> {
        let edit = self
            .zebra_crossings
            .get(index)
            .ok_or_else(|| format!("斑马线索引越界: {index}"))?
            .parse()?;
        self.model.update_zebra_crossing(index, edit)
    }

    fn remove_zebra_crossing(&mut self, index: usize) -> Result<(), String> {
        self.model.remove_zebra_crossing(index)?;
        self.zebra_crossings.remove(index);
        Ok(())
    }

    /// 新增干线：模型追加到 `<root>` 子元素末尾，草稿同步为新行（表单原样保留）。
    fn add_trunk_line(&mut self) -> Result<(), String> {
        let edit = self.new_trunk_line.parse()?;
        self.model.add_trunk_line(edit)?;
        self.trunk_line = Some(self.new_trunk_line.clone());
        Ok(())
    }

    /// 更新干线：只改六个已知属性，草稿行即解析来源。
    fn update_trunk_line(&mut self) -> Result<(), String> {
        let edit = self
            .trunk_line
            .as_ref()
            .ok_or_else(|| "当前路网没有 trunkLine".to_string())?
            .parse()?;
        self.model.update_trunk_line(edit)
    }

    /// 删除干线；删除后按模型重读草稿（前面还有有效 `<trunkLine>` 时接任）。
    fn remove_trunk_line(&mut self) -> Result<(), String> {
        self.model.remove_trunk_line()?;
        self.trunk_line = self.model.trunk_line().map(TrunkLineRow::from_edit);
        Ok(())
    }

    fn add_drone_route(&mut self) -> Result<(), String> {
        let edit = self.new_drone_route.parse()?;
        self.model.add_drone_route(edit)?;
        self.drone_routes.push(self.new_drone_route.clone());
        Ok(())
    }

    fn update_drone_route(&mut self, index: usize) -> Result<(), String> {
        let edit = self
            .drone_routes
            .get(index)
            .ok_or_else(|| format!("无人机航线索引越界: {index}"))?
            .parse()?;
        self.model.update_drone_route(index, edit)
    }

    fn remove_drone_route(&mut self, index: usize) -> Result<(), String> {
        self.model.remove_drone_route(index)?;
        self.drone_routes.remove(index);
        Ok(())
    }

    fn add_signal_timing(&mut self) -> Result<(), String> {
        let edit = self.new_signal_timing.parse()?;
        self.model.add_signal_timing(edit)?;
        self.signal_timings.push(self.new_signal_timing.clone());
        Ok(())
    }

    fn update_signal_timing(&mut self, index: usize) -> Result<(), String> {
        let edit = self
            .signal_timings
            .get(index)
            .ok_or_else(|| format!("信号配时索引越界: {index}"))?
            .parse()?;
        self.model.update_signal_timing(index, edit)
    }

    fn remove_signal_timing(&mut self, index: usize) -> Result<(), String> {
        self.model.remove_signal_timing(index)?;
        self.signal_timings.remove(index);
        Ok(())
    }

    /// 从给定路径读取原版格式信号配时 XML（明文或 base64）并整体替换当前表；
    /// 失败不修改模型/草稿（核心 `NetworkEditModel::import_signal_timings_xml` 保证原子性）。
    fn import_signal_timing_xml_from_path(&mut self, path: &str) -> Result<usize, String> {
        let path = path.trim();
        if path.is_empty() {
            return Err("导入路径不能为空".into());
        }
        let text = std::fs::read_to_string(path)
            .map_err(|err| format!("读取配时 XML 失败 {path:?}: {err}"))?;
        let count = self.model.import_signal_timings_xml(&text)?;
        self.signal_timings = self
            .model
            .signal_timings()
            .iter()
            .map(SignalTimingRow::from_edit)
            .collect();
        Ok(count)
    }

    /// 把当前信号配时表导出为原版格式明文 XML 到给定路径；
    /// 空表/空路径/目标已存在（拒绝覆盖，防误覆盖路网或已有文件）/目标为当前路网路径均拒绝；
    /// 写入走同目录临时文件 + 重命名，失败清理临时文件且不碰目标。
    fn export_signal_timing_xml_to(&self, path: &str) -> Result<PathBuf, String> {
        let path = path.trim();
        if path.is_empty() {
            return Err("导出路径不能为空".into());
        }
        if self.model.signal_timings().is_empty() {
            return Err("当前没有可导出的信号配时".into());
        }
        let target = PathBuf::from(path);
        if target == self.path {
            return Err(format!("导出目标不能是当前路网文件：{}", target.display()));
        }
        if target.exists() {
            return Err(format!(
                "导出目标已存在，拒绝覆盖（请改用新路径）：{}",
                target.display()
            ));
        }
        let xml = self.model.export_signal_timing_xml();
        let file_name = target
            .file_name()
            .ok_or_else(|| format!("导出路径缺少文件名：{target:?}"))?;
        let mut tmp_name = file_name.to_os_string();
        tmp_name.push(".tmp");
        let tmp = match target.parent().filter(|p| !p.as_os_str().is_empty()) {
            Some(dir) => dir.join(tmp_name),
            None => PathBuf::from(tmp_name),
        };
        if let Err(err) = std::fs::write(&tmp, xml.as_bytes()) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("写入配时 XML 临时文件失败 {tmp:?}: {err}"));
        }
        if let Err(err) = std::fs::rename(&tmp, &target) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("写入配时 XML 失败 {target:?}: {err}"));
        }
        Ok(target)
    }

    // ---- 车辆路径（carRoutes / staticCarRoutes） ----

    fn add_car_route(&mut self) -> Result<(), String> {
        let edit = self.new_car_route.parse()?;
        self.model.add_car_route(edit.clone())?;
        self.car_routes.push(CarRouteRow::from_edit(&edit, &[]));
        Ok(())
    }

    fn update_car_route(&mut self, index: usize) -> Result<(), String> {
        let edit = self
            .car_routes
            .get(index)
            .ok_or_else(|| format!("车辆路径索引越界: {index}"))?
            .parse()?;
        let old_no = self
            .model
            .car_routes()
            .get(index)
            .ok_or_else(|| format!("车辆路径索引越界: {index}"))?
            .car_route_no;
        self.model.update_car_route(index, edit)?;
        let new_no = self.model.car_routes()[index].car_route_no;
        let row = &mut self.car_routes[index];
        row.car_route_no = new_no.to_string();
        if old_no != new_no {
            for static_route in &mut row.statics {
                static_route.car_route_no = new_no.to_string();
            }
            row.new_static.car_route_no = new_no.to_string();
            if self.car_route_pick_parent == Some(old_no) {
                self.car_route_pick_parent = Some(new_no);
            }
        }
        Ok(())
    }

    fn remove_car_route(&mut self, index: usize) -> Result<(), String> {
        let removed_no = self.model.car_routes().get(index).map(|route| route.car_route_no);
        self.model.remove_car_route(index)?;
        self.car_routes.remove(index);
        if removed_no.is_some() && self.car_route_pick_parent == removed_no {
            self.car_route_pick_parent = None;
        }
        Ok(())
    }

    fn add_static_car_route(&mut self, car_route_index: usize) -> Result<(), String> {
        let parent_no = self
            .model
            .car_routes()
            .get(car_route_index)
            .ok_or_else(|| format!("车辆路径索引越界: {car_route_index}"))?
            .car_route_no;
        let mut new_row = self
            .car_routes
            .get(car_route_index)
            .ok_or_else(|| format!("车辆路径索引越界: {car_route_index}"))?
            .new_static
            .clone();
        new_row.car_route_no = parent_no.to_string();
        let edit = new_row.parse()?;
        self.model
            .add_static_car_route(car_route_index, edit)?;
        self.car_routes[car_route_index].statics.push(new_row);
        Ok(())
    }

    fn update_static_car_route(
        &mut self,
        car_route_index: usize,
        static_index: usize,
    ) -> Result<(), String> {
        let edit = self
            .car_routes
            .get(car_route_index)
            .and_then(|row| row.statics.get(static_index))
            .ok_or_else(|| format!("静态路径索引越界: 父 {car_route_index} # {static_index}"))?
            .parse()?;
        self.model
            .update_static_car_route(car_route_index, static_index, edit)
    }

    fn remove_static_car_route(
        &mut self,
        car_route_index: usize,
        static_index: usize,
    ) -> Result<(), String> {
        self.model
            .remove_static_car_route(car_route_index, static_index)?;
        self.car_routes[car_route_index].statics.remove(static_index);
        Ok(())
    }
}

/// 把路由/车道草稿应用到给定模型；任一字段解析失败即返回错误（调用方负责用副本承接）。
fn apply_drafts_to(
    model: &mut NetworkEditModel,
    routes: &[RouteRow],
    lanes: &[LaneRow],
    nodes: &[NodeRow],
) -> Result<(), String> {
    for node in nodes {
        model.update_node_coords(
            node.num,
            parse_f64(&node.x, "节点 x")?,
            parse_f64(&node.y, "节点 y")?,
            parse_f64(&node.z, "节点 z")?,
        )?;
    }
    for row in routes {
        let update = RouteUpdate {
            name: Some(row.name.clone()),
            desp: Some(row.desp.clone()),
            capacity: Some(parse_i32(&row.capacity, "通行能力")?),
            width: Some(parse_f64(&row.width, "路段宽度")?),
            road_level: Some(row.road_level.clone()),
            geom: row.geom_dirty.then(|| row.geom.clone()),
            ..Default::default()
        };
        model.update_route(row.road_no, update)?;
    }
    for row in lanes {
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
        model.update_lane(row.road_no, row.lane_no, update)?;
    }
    Ok(())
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

/// 原版 `CarRouteService.drawCarRoute2` 的整数平均分配：`ratio=100/n`，前 n−1 条 ratio，末条取余。
fn redistribute_static_volumes(count: usize) -> Vec<i32> {
    if count == 0 {
        return Vec::new();
    }
    let ratio = 100 / count as i32;
    (0..count)
        .map(|i| {
            if i + 1 == count {
                100 - ratio * (count as i32 - 1)
            } else {
                ratio
            }
        })
        .collect()
}

/// 画布拾取：在 `StaticView` 所有路段的车道中心线上找距 `pointer` 最近且 ≤ `radius` 像素的点，
/// 返回 `(road_no, location)`。`location` 是**首条车道（`lane.no` 最小）中心线**上的弧长（与
/// [`draw_car_route_overlay`] / 原版按路段中心线重绘标记同源）：命中判定可落在任一车道，
/// 但里程投影到首条车道，避免多车道弯道下点击外侧车道得到 `location` 超过首条车道总长而标记消失。
/// 空/非有限/半径外/无有效首条车道返回 `None`。
pub fn pick_road_location(
    camera: &Camera,
    rect: egui::Rect,
    view: &StaticView,
    pointer: egui::Pos2,
    radius: f32,
) -> Option<(i32, f64)> {
    let mut best: Option<(f32, i32, f64)> = None;
    for road in &view.roads {
        let Some(primary) = road.lanes.iter().min_by_key(|lane| lane.no) else {
            continue;
        };
        let primary_points = &primary.centerline;
        if primary_points.len() < 2
            || !primary_points
                .iter()
                .all(|p| p[0].is_finite() && p[1].is_finite())
        {
            continue;
        }
        let mut hit_distance: Option<f32> = None;
        for lane in &road.lanes {
            let points = &lane.centerline;
            if points.len() < 2
                || !points
                    .iter()
                    .all(|p| p[0].is_finite() && p[1].is_finite())
            {
                continue;
            }
            for pair in points.windows(2) {
                let sa = camera.world_to_screen(pair[0], rect);
                let sb = camera.world_to_screen(pair[1], rect);
                let ab = sb - sa;
                let len2 = ab.length_sq();
                if len2.is_finite() && len2 > f32::EPSILON {
                    let t = ((pointer - sa).dot(ab) / len2).clamp(0.0, 1.0);
                    let distance = (sa + ab * t).distance(pointer);
                    if distance <= radius
                        && hit_distance.is_none_or(|best_distance| distance < best_distance)
                    {
                        hit_distance = Some(distance);
                    }
                }
            }
        }
        let Some(distance) = hit_distance else {
            continue;
        };
        let mut cumulative = 0.0;
        let mut primary_hit: Option<(f32, f64)> = None;
        for pair in primary_points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let world_len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            if !world_len.is_finite() {
                break;
            }
            let sa = camera.world_to_screen(a, rect);
            let sb = camera.world_to_screen(b, rect);
            let ab = sb - sa;
            let len2 = ab.length_sq();
            if len2.is_finite() && len2 > f32::EPSILON {
                let t = ((pointer - sa).dot(ab) / len2).clamp(0.0, 1.0);
                let nearest = sa + ab * t;
                let d = nearest.distance(pointer);
                if primary_hit.is_none_or(|(best_d, _)| d < best_d) {
                    primary_hit = Some((d, cumulative + world_len * t as f64));
                }
            }
            cumulative += world_len;
        }
        let Some((_, location)) = primary_hit else {
            continue;
        };
        if best
            .as_ref()
            .is_none_or(|(best_distance, _, _)| distance < *best_distance)
        {
            best = Some((distance, road.edge, location));
        }
    }
    best.map(|(_, road_no, location)| (road_no, location))
}

/// 画布上命中的车辆路径标记：父标记 `static_index=None`，静态路径标记 `static_index=Some(i)`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarRouteMarkerRef {
    /// `CanvasCarRouteState.car_routes` 的下标。
    pub parent_index: usize,
    /// 父标记为 `None`；静态路径标记为 `static_routes[parent_index]` 的下标。
    pub static_index: Option<usize>,
}

/// 在屏幕坐标 `pointer` 附近（`radius_px` 像素内）找最近的车辆路径标记；取最近者。
///
/// 标记世界点走与叠加层同源的 [`car_route_marker_world`]（路段首条车道中心线按弧长定位），
/// 再经 `camera.world_to_screen` 换算屏幕距离。距离相同取父标记（父是删除整条路径的操作）；
/// `radius_px` 非有限或 `<= 0` ⇒ `None`；无路段/无车道/里程越界/非有限的标记跳过。
pub fn pick_car_route_marker(
    camera: &Camera,
    rect: egui::Rect,
    view: &StaticView,
    state: &CanvasCarRouteState,
    pointer: egui::Pos2,
    radius_px: f32,
) -> Option<CarRouteMarkerRef> {
    if !radius_px.is_finite() || radius_px <= 0.0 {
        return None;
    }
    let mut best: Option<(f32, u8, CarRouteMarkerRef)> = None;
    let mut consider = |road_no: i32, location: f64, priority: u8, marker: CarRouteMarkerRef| {
        let Some((point, _, _)) = car_route_marker_world(view, road_no, location) else {
            return;
        };
        let distance = camera.world_to_screen(point, rect).distance(pointer);
        if !distance.is_finite() || distance > radius_px {
            return;
        }
        // 距离相同取父标记（priority 0 = 父、1 = 静态），全局比较——不是「同父内父优先」
        // （review-185 F2：跨父同距时静态不得压过后一个父标记）。
        if best.is_none_or(|(best_distance, best_priority, _)| {
            distance < best_distance || (distance == best_distance && priority < best_priority)
        }) {
            best = Some((distance, priority, marker));
        }
    };
    for (parent_index, parent) in state.car_routes.iter().enumerate() {
        consider(
            parent.road_no,
            parent.location,
            0,
            CarRouteMarkerRef {
                parent_index,
                static_index: None,
            },
        );
        for (static_index, static_route) in state
            .static_routes
            .get(parent_index)
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .enumerate()
        {
            consider(
                static_route.des_road_no,
                static_route.location,
                1,
                CarRouteMarkerRef {
                    parent_index,
                    static_index: Some(static_index),
                },
            );
        }
    }
    best.map(|(_, _, marker)| marker)
}

/// 折线弧长（逐段累加）；不足两点或任一点非有限 ⇒ `None`。
///
/// TD-245：画布标记的里程上界与渲染/拾取**必须用同一份数据**——渲染侧
/// [`car_route_marker_world`] 取首条车道中心线（`LaneView.centerline`，它按顶点法向做了
/// 车道横向偏移，`src/geom.rs::lane_vertex_frame`），**不是** `RouteEdit::geom`。多车道路段
/// 上两者长度不同（两车道各 3.5 m、10 m + 10 m 直角弯：编辑侧 20 m，首车道中心线约 21.8796 m），
/// 用 `geom` 当上界会拒绝合法末端或放行不可见点（review-187 F1 反例）。
fn polyline_len(points: &[[f64; 2]]) -> Option<f64> {
    if points.len() < 2
        || !points
            .iter()
            .all(|p| p[0].is_finite() && p[1].is_finite())
    {
        return None;
    }
    let mut total: f64 = 0.0;
    for pair in points.windows(2) {
        let seg = ((pair[1][0] - pair[0][0]).powi(2) + (pair[1][1] - pair[0][1]).powi(2)).sqrt();
        if !seg.is_finite() {
            return None;
        }
        total += seg;
    }
    (total.is_finite() && total > 0.0).then_some(total)
}

/// 路段上画布标记的里程上界 = **渲染/拾取用的首车道中心线折线长**（与
/// [`car_route_marker_world`] 同一份 `LaneView.centerline`）。
///
/// `None`：路段不存在、车道缺失或中心线退化——此时渲染侧同样画不出/拾不到该路段上的标记，
/// 调用方应放弃本次拖拽而不是猜一个上界。
pub fn marker_bound(view: &StaticView, road_no: i32) -> Option<f64> {
    let road = view.roads.iter().find(|road| road.edge == road_no)?;
    let lane = road.lanes.iter().min_by_key(|lane| lane.no)?;
    polyline_len(&lane.centerline)
}

/// 在路段首条车道中心线上按弧长 `location` 取世界点、切向单位向量与路段宽度；越界/缺失返回 `None`。
fn car_route_marker_world(
    view: &StaticView,
    road_no: i32,
    location: f64,
) -> Option<([f64; 2], [f64; 2], f64)> {
    if !location.is_finite() || location < 0.0 {
        return None;
    }
    let road = view.roads.iter().find(|road| road.edge == road_no)?;
    let lane = road.lanes.iter().min_by_key(|lane| lane.no)?;
    let points = &lane.centerline;
    let total = polyline_len(points)?;
    if location > total + 1e-6 {
        return None;
    }
    let target = location.min(total);
    let mut cumulative = 0.0;
    for (index, pair) in points.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        let seg = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        if seg <= 0.0 {
            continue;
        }
        let is_last = index + 2 == points.len();
        if target <= cumulative + seg || is_last {
            let t = ((target - cumulative) / seg).clamp(0.0, 1.0);
            let point = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let tangent = [(b[0] - a[0]) / seg, (b[1] - a[1]) / seg];
            return Some((point, tangent, road.width));
        }
        cumulative += seg;
    }
    None
}

fn draw_route_marker(
    painter: &egui::Painter,
    camera: &Camera,
    rect: egui::Rect,
    point: [f64; 2],
    tangent: [f64; 2],
    road_width: f64,
    color: egui::Color32,
    label: &str,
    active: bool,
) {
    let half_width = road_width.max(0.5) * 0.5;
    let normal = [-tangent[1], tangent[0]];
    let a = [
        point[0] - normal[0] * half_width,
        point[1] - normal[1] * half_width,
    ];
    let b = [
        point[0] + normal[0] * half_width,
        point[1] + normal[1] * half_width,
    ];
    let sa = camera.world_to_screen(a, rect);
    let sb = camera.world_to_screen(b, rect);
    let stroke_width = if active { 4.0 } else { 2.5 };
    painter.line_segment([sa, sb], egui::Stroke::new(stroke_width, color));
    let center = camera.world_to_screen(point, rect);
    painter.circle_filled(center, if active { 5.0 } else { 3.5 }, color);
    if active {
        painter.circle_stroke(
            center,
            7.0,
            egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 255, 255)),
        );
    }
    painter.text(
        center + egui::vec2(7.0, -7.0),
        egui::Align2::LEFT_BOTTOM,
        label,
        egui::FontId::proportional(11.0),
        color,
    );
}

/// 画布叠加层：绘制车辆路径起点（品红 `#C70B78`）与静态路径终点（蓝 `#0D5FC7`）。
///
/// 位置取路段首条车道中心线的弧长 `location`，短线沿路段宽度法向跨越；缺路段/车道/非有限/超里程
/// 计入 skipped。返回 `(drawn, skipped)`。空表/未启用不画任何图元（仍返回 0,0）。
pub fn draw_car_route_overlay(
    painter: &egui::Painter,
    camera: &Camera,
    rect: egui::Rect,
    view: &StaticView,
    state: &CanvasCarRouteState,
) -> (usize, usize) {
    if !state.picking && state.car_routes.is_empty() {
        return (0, 0);
    }
    let parent_color = egui::Color32::from_rgb(199, 11, 120);
    let static_color = egui::Color32::from_rgb(13, 95, 199);
    let mut drawn = 0;
    let mut skipped = 0;
    for (index, parent) in state.car_routes.iter().enumerate() {
        let active = state.active_parent == Some(parent.car_route_no);
        match car_route_marker_world(view, parent.road_no, parent.location) {
            Some((point, tangent, width)) => {
                draw_route_marker(
                    painter,
                    camera,
                    rect,
                    point,
                    tangent,
                    width,
                    parent_color,
                    &format!("CR{}", parent.car_route_no),
                    active,
                );
                drawn += 1;
            }
            None => skipped += 1,
        }
        for static_route in state
            .static_routes
            .get(index)
            .map(Vec::as_slice)
            .unwrap_or(&[])
        {
            match car_route_marker_world(view, static_route.des_road_no, static_route.location) {
                Some((point, tangent, width)) => {
                    draw_route_marker(
                        painter,
                        camera,
                        rect,
                        point,
                        tangent,
                        width,
                        static_color,
                        &format!(
                            "SR{}.{}",
                            parent.car_route_no, static_route.static_car_route_no
                        ),
                        false,
                    );
                    drawn += 1;
                }
                None => skipped += 1,
            }
        }
    }
    (drawn, skipped)
}

fn yn(value: bool) -> &'static str {
    if value { "是" } else { "否" }
}

/// 连接器 `shape` 的差异摘要（首点 → 末点）。
fn shape_brief(shape: &str) -> String {
    let mut points: Vec<&str> = shape.split(']').filter(|s| !s.trim().is_empty()).collect();
    points.retain(|s| s.contains('['));
    match (points.first(), points.last()) {
        (Some(first), Some(last)) if points.len() > 1 => format!(
            "{}…{}",
            first.trim_start_matches('[').trim(),
            last.trim_start_matches('[').trim()
        ),
        (Some(first), _) => first.trim().to_string(),
        _ => "（空）".to_string(),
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

/// 一次画布拖拽的会话状态：拖拽前快照 + 是否实际改动。
///
/// TD-244：几何拖拽与车辆路径标记拖拽原本各持一对同构字段（`*_snapshot` / `*_changed`），
/// 两套 `begin_*`/`end_*` 逐字复制；统一到这里后「开始/标脏/取快照并复位」只有一份实现。
/// `before` 为 `Some` 表示拖拽进行中（未 `begin` 就 `take` 返回 `None`，不会误压撤销）。
#[derive(Default)]
struct DragSession {
    before: Option<EditorSnapshot>,
    changed: bool,
}

impl DragSession {
    /// 开始一次拖拽：记录拖拽前快照（无会话时保持空闲）。
    fn begin(&mut self, session: &EditorSession) {
        self.before = Some(session.snapshot());
        self.changed = false;
    }

    /// 拖拽中确实改动过：只有进行中的会话才接受标脏。
    fn mark_changed(&mut self) {
        if self.before.is_some() {
            self.changed = true;
        }
    }

    /// 拖拽是否进行中。
    fn is_active(&self) -> bool {
        self.before.is_some()
    }

    /// 结束拖拽：实际改动过时返回拖拽前快照（供压一步撤销），并复位；未改动/未开始返回 `None`。
    fn take(&mut self) -> Option<EditorSnapshot> {
        let before = self.before.take();
        let changed = std::mem::take(&mut self.changed);
        if changed {
            before
        } else {
            None
        }
    }

    /// 丢弃拖拽状态（重载/恢复/复位等路径）。
    fn reset(&mut self) {
        *self = Self::default();
    }
}

/// 画布右键的动作优先级（TD-249）。
///
/// 优先级即语义：① 画布选线（右键创建起点/终点）② 标记删除 ③ 新增 RSU。
/// 判定收在 [`RoadEditor::canvas_right_click`]，`app.rs` 只按返回的动作执行拾取，
/// 不再自己拼「是否同源 / 哪个开关优先」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasRightClick {
    /// 编辑器不可见或没有可用的右键动作。
    None,
    /// 画布选线。
    PickCarRoute,
    /// 删除命中的车辆路径标记（未命中时不做后续动作）。
    RemoveMarker,
    /// 删除命中的车辆路径标记；未命中时继续尝试新增 RSU（两个开关同时开启）。
    RemoveMarkerThenAddRsu,
    /// 新增 RSU。
    AddRsu,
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
    /// 最近打开/另存为成功过的路网路径（最新在前、去重、上限 8）。
    recent: Vec<String>,
    /// 保存前差异预览窗状态。
    save_preview: Option<SavePreview>,
    /// 未保存修改丢弃前待确认的动作。
    pending_discard: Option<DiscardAction>,
    /// 画布几何拖拽会话（整次拖拽合并为一步撤销）。
    geometry_drag: DragSession,
    /// 车辆路径标记拖拽会话（整次拖拽合并为一步撤销）。
    car_route_drag: DragSession,
    /// 脏关闭确认状态（保存预览/丢弃确认之外的第三类模态确认，统一收在编辑器内）。
    close_intent: Option<EditorCloseIntent>,
    /// 操作历史（最新在前，上限 `HISTORY_LIMIT`；成功变更的命令记中文标签）。
    history: Vec<String>,
    /// 有待写盘的会话变更（ADR-19 防抖持久化）。
    persist_pending: bool,
    /// 待写变更首次被 `flush_persistence` 观察到的时刻（秒）；`None` 表示尚未起计时。
    persist_due_since: Option<f64>,
    /// 连续编辑期间「首次进入待写」的时刻（秒），用于 max-wait 上限：连续键入时
    /// `persist_due_since` 每帧被复位，若只靠防抖会永不落盘（review-184）。
    persist_first_pending: Option<f64>,
    /// 会话快照文件路径覆盖（测试注入用）；`None` ⇒ 走
    /// [`crate::editor_persist::session_path`]。
    session_file_override: Option<PathBuf>,
}

/// 操作历史上限。
const HISTORY_LIMIT: usize = 200;

/// 会话持久化防抖窗口（秒）：待写变更静置这么久后由 `flush_persistence` 写盘。
const PERSIST_DEBOUNCE_SECS: f64 = 0.5;

/// 会话持久化最长等待（秒）：连续编辑时每帧复位防抖计时，累计到这么久仍未静置
/// 也必须落盘一次（review-184：否则不停手就永不写盘，强杀会丢整段撤销栈）。
const PERSIST_MAX_WAIT_SECS: f64 = 2.0;

impl Default for RoadEditor {
    fn default() -> Self {
        Self {
            visible: false,
            session: None,
            save_as: String::new(),
            message: None,
            error: None,
            recent: Vec::new(),
            save_preview: None,
            pending_discard: None,
            geometry_drag: DragSession::default(),
            car_route_drag: DragSession::default(),
            close_intent: None,
            history: Vec::new(),
            persist_pending: false,
            persist_due_since: None,
            persist_first_pending: None,
            session_file_override: None,
        }
    }
}

impl RoadEditor {
    /// 操作历史（最新在前，上限 200 条）。
    pub fn history(&self) -> &[String] {
        &self.history
    }

    /// 清空操作历史（顶栏「历史记录 → 清空记录」）。
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    fn record_history(&mut self, label: &str) {
        self.history.insert(0, label.to_string());
        self.history.truncate(HISTORY_LIMIT);
    }

    /// 标记「会话有变更待写盘」：置待写标记并复位防抖计时（ADR-19 何时写）。
    /// `persist_first_pending` 保留：连续编辑时由 `flush_persistence` 记录首次待写时刻，
    /// 用于 [`PERSIST_MAX_WAIT_SECS`] 上限。
    fn mark_persist_pending(&mut self) {
        self.persist_pending = true;
        self.persist_due_since = None;
    }

    /// 清掉待写标记与防抖计时（写盘/删除成功、或刚恢复完成时）。
    fn clear_persist_pending(&mut self) {
        self.persist_pending = false;
        self.persist_due_since = None;
        self.persist_first_pending = None;
    }

    /// 是否有待写盘的会话变更（诊断/测试用）。
    #[cfg(test)]
    fn persist_pending(&self) -> bool {
        self.persist_pending
    }

    /// 会话快照文件的生效路径：优先用 [`Self::set_session_file`] 注入的显式路径，
    /// 否则回落到 `<配置目录>/editor_session.json`；取不到配置目录时为 `None`。
    fn session_file(&self) -> Option<PathBuf> {
        self.session_file_override
            .clone()
            .or_else(crate::editor_persist::session_path)
    }

    /// 把默认路径（[`Self::persist_default`] / [`Self::restore_default`] / Discard 退出删盘）
    /// 重定向到显式文件。
    ///
    /// 测试专用：默认路径取决于进程配置目录（`LIIKESIM_GUI_CONFIG_DIR` 等环境变量），
    /// 而 `std::env::set_var` 会污染同进程并行测试（Rust 2024 起为 `unsafe`）⇒ 用注入路径
    /// 验证「默认路径」这条真实路径的行为。
    #[cfg(test)]
    fn set_session_file(&mut self, file: &Path) {
        self.session_file_override = Some(file.to_path_buf());
    }

    /// 把当前会话序列化写入指定文件（ADR-19 payload）。
    ///
    /// payload 顶层键：`version` / `path` / `source_hash` / `model_dirty` / `baseline` / `current` /
    /// `undo` / `redo`。`source_hash` 是会话路网文件当前字节的 FNV-1a 64 hex：读不到文件、
    /// 栈深超 [`MAX_UNDO_STEPS`] 都返回中文 `Err`（不写半截文件）。
    pub fn persist_to(&self, file: &Path) -> Result<(), String> {
        let Some(session) = self.session.as_ref() else {
            return Err("尚未打开路网".into());
        };
        if session.undo_stack.len() > MAX_UNDO_STEPS || session.redo_stack.len() > MAX_UNDO_STEPS {
            return Err(format!(
                "撤销/重做栈超出上限 {MAX_UNDO_STEPS}：撤销 {} / 重做 {}",
                session.undo_stack.len(),
                session.redo_stack.len()
            ));
        }
        let source_hash = crate::editor_persist::file_fingerprint(&session.path)?;
        let mut payload = serde_json::Map::new();
        payload.insert(
            "version".to_string(),
            serde_json::Value::from(crate::editor_persist::SESSION_VERSION),
        );
        payload.insert(
            "path".to_string(),
            serde_json::Value::String(session.path.to_string_lossy().into_owned()),
        );
        payload.insert(
            "source_hash".to_string(),
            serde_json::Value::String(source_hash),
        );
        // `NetworkEditModel::dirty()` 在 `from_text` 重建后恒为 `false`（`src/` 无 setter）
        // ⇒ 模型侧脏语义必须单独落盘，恢复时回填 `EditorSession::restored_dirty`。
        payload.insert(
            "model_dirty".to_string(),
            serde_json::Value::Bool(session.model.dirty() || session.restored_dirty),
        );
        payload.insert("baseline".to_string(), session.baseline.to_json());
        payload.insert("current".to_string(), session.snapshot().to_json());
        payload.insert(
            "undo".to_string(),
            serde_json::Value::Array(session.undo_stack.iter().map(EditorSnapshot::to_json).collect()),
        );
        payload.insert(
            "redo".to_string(),
            serde_json::Value::Array(session.redo_stack.iter().map(EditorSnapshot::to_json).collect()),
        );
        crate::editor_persist::write_session(file, &serde_json::Value::Object(payload))
    }

    /// 从指定文件恢复会话（ADR-19 何时读）。
    ///
    /// 文件缺失 ⇒ [`RestoreOutcome::None`]；任何无效（损坏/版本不符/字段类型错/栈深超限/
    /// 路网文件缺失或被外部改动）⇒ 删除持久化文件并返回 [`RestoreOutcome::Discarded`]，
    /// 当前编辑器状态不变。成功时安装会话并把 `message` 设为恢复提示。
    pub fn restore_from(&mut self, file: &Path) -> RestoreOutcome {
        let payload = match crate::editor_persist::read_session(file) {
            Ok(Some(payload)) => payload,
            Ok(None) => return RestoreOutcome::None,
            Err(err) => return Self::discarded_with_cleanup(file, err),
        };
        match decode_session_payload(&payload) {
            Ok((session, undo, redo)) => {
                self.save_as = session.path.to_string_lossy().into_owned();
                self.session = Some(session);
                self.save_preview = None;
                self.pending_discard = None;
                self.geometry_drag.reset();
                self.car_route_drag.reset();
                self.close_intent = None;
                self.error = None;
                self.message = Some(format!(
                    "已恢复上次编辑会话（可撤销 {undo} 步 / 重做 {redo} 步）"
                ));
                self.clear_persist_pending();
                RestoreOutcome::Restored { undo, redo }
            }
            Err(reason) => Self::discarded_with_cleanup(file, reason),
        }
    }

    /// 丢弃持久化文件并把「删除失败」并入原因（review-184：`let _ =` 吞掉失败会让
    /// 被占位的文件每次启动都重复报「已丢弃」而用户无从得知）。
    fn discarded_with_cleanup(file: &Path, reason: String) -> RestoreOutcome {
        match crate::editor_persist::remove_session(file) {
            Ok(()) => RestoreOutcome::Discarded(reason),
            Err(err) => {
                RestoreOutcome::Discarded(format!("{reason}（清理持久化文件失败：{err}）"))
            }
        }
    }

    /// 默认路径持久化（ADR-19）：无会话 / 干净且双栈皆空 ⇒ 删除文件；否则写盘。
    ///
    /// 路径取 [`Self::session_file`]（默认 `editor_session.json`，测试可注入显式路径）；
    /// 取不到配置目录（`prefs::config_dir()` 为 `None`）⇒ `Err`。
    pub fn persist_default(&mut self) -> Result<(), String> {
        let Some(file) = self.session_file() else {
            return Err("无法确定配置目录，会话未持久化".into());
        };
        self.persist_default_to(&file)
    }

    /// 把默认路径版本的删除/写盘判据作用到给定文件（`persist_default` 的实现体）。
    fn persist_default_to(&mut self, file: &Path) -> Result<(), String> {
        let removable = match self.session.as_ref() {
            None => true,
            Some(_) => !self.dirty() && !self.can_undo() && !self.can_redo(),
        };
        let result = if removable {
            crate::editor_persist::remove_session(file)
        } else {
            self.persist_to(file)
        };
        if result.is_ok() {
            self.clear_persist_pending();
        }
        result
    }

    /// 默认路径恢复（无配置目录 ⇒ [`RestoreOutcome::None`]）。
    pub fn restore_default(&mut self) -> RestoreOutcome {
        match self.session_file() {
            Some(file) => self.restore_from(&file),
            None => RestoreOutcome::None,
        }
    }

    /// 防抖冲刷（app 每帧调用）：待写变更静置 ≥ [`PERSIST_DEBOUNCE_SECS`] 时写盘。
    ///
    /// 返回 `Some(..)` 表示本帧确实尝试过写盘（失败只记 `error`，绝不 panic）。
    pub fn flush_persistence(&mut self, now: f64) -> Option<Result<(), String>> {
        self.flush_persistence_at(now, None)
    }

    /// [`Self::flush_persistence`] 的实现：`file=None` 走默认路径，`Some` 用于测试注入显式路径。
    fn flush_persistence_at(
        &mut self,
        now: f64,
        file: Option<&Path>,
    ) -> Option<Result<(), String>> {
        if !self.persist_pending {
            self.persist_due_since = None;
            self.persist_first_pending = None;
            return None;
        }
        let first = *self.persist_first_pending.get_or_insert(now);
        let since = *self.persist_due_since.get_or_insert(now);
        let debounce_elapsed = now - since >= PERSIST_DEBOUNCE_SECS;
        let max_wait_elapsed = now - first >= PERSIST_MAX_WAIT_SECS;
        if !debounce_elapsed && !max_wait_elapsed {
            return None;
        }
        Some(self.flush_now(file))
    }

    /// [`Self::flush_persistence`] 的显式路径版本（测试用：不依赖进程配置目录）。
    #[cfg(test)]
    fn flush_persistence_with(&mut self, now: f64, file: &Path) -> Option<Result<(), String>> {
        self.flush_persistence_at(now, Some(file))
    }

    /// 立即冲刷（退出/关闭路径用）：有待写变更时强制写盘；失败只记 `error`。
    pub fn flush_persistence_now(&mut self) -> Option<Result<(), String>> {
        if !self.persist_pending {
            return None;
        }
        Some(self.flush_now(None))
    }

    /// 执行一次冲刷：`file=None` 走默认路径；失败只记 `error`（不 panic）并清待写标记，
    /// 避免每帧重试同一失败。
    fn flush_now(&mut self, file: Option<&Path>) -> Result<(), String> {
        let result = match file {
            Some(file) => self.persist_default_to(file),
            None => self.persist_default(),
        };
        match result {
            Ok(()) => Ok(()),
            Err(err) => {
                self.error = Some(format!("编辑会话保存失败：{err}"));
                self.clear_persist_pending();
                Err(err)
            }
        }
    }

    /// 打开路径作为当前编辑会话；失败时保留旧会话并记录错误。
    pub fn open_path(&mut self, path: &Path) -> Result<(), String> {
        match EditorSession::open(path) {
            Ok(session) => {
                self.save_as = session.path.to_string_lossy().into_owned();
                self.message = Some(format!("已载入 {}", session.path.display()));
                self.error = None;
                self.session = Some(session);
                self.save_preview = None;
                self.pending_discard = None;
                self.geometry_drag.reset();
                self.car_route_drag.reset();
                self.close_intent = None;
                self.record_recent(path);
                self.mark_persist_pending();
                Ok(())
            }
            Err(e) => {
                self.error = Some(e.clone());
                Err(e)
            }
        }
    }

    /// 记录最近编辑路径：去重、最新在前、上限 [`MAX_RECENT_EDITOR_FILES`] 条。
    fn record_recent(&mut self, path: &Path) {
        let text = path.display().to_string();
        if text.trim().is_empty() {
            return;
        }
        self.recent.retain(|item| item != &text);
        self.recent.insert(0, text);
        self.recent.truncate(MAX_RECENT_EDITOR_FILES);
    }

    /// 最近编辑过的路网路径（最新在前，最多 8 条）。
    pub fn recent_files(&self) -> &[String] {
        &self.recent
    }

    /// 用持久化的「最近编辑」列表播种（启动加载偏好时调用）：去空白/去重、保留传入顺序、上限 8。
    pub fn seed_recent(&mut self, items: &[String]) {
        let mut out: Vec<String> = Vec::new();
        for item in items {
            let trimmed = item.trim();
            if trimmed.is_empty() || out.iter().any(|existing| existing == trimmed) {
                continue;
            }
            out.push(trimmed.to_string());
            if out.len() >= MAX_RECENT_EDITOR_FILES {
                break;
            }
        }
        self.recent = out;
    }

    /// 打开一条最近文件（直接打开；UI 层在脏状态下会先弹确认）。
    pub fn open_recent(&mut self, path: &Path) -> Result<(), String> {
        self.open_path(path)
    }

    /// 是否有可撤销步骤。
    pub fn can_undo(&self) -> bool {
        self.session.as_ref().is_some_and(|s| !s.undo_stack.is_empty())
    }

    /// 是否有可重做步骤。
    pub fn can_redo(&self) -> bool {
        self.session.as_ref().is_some_and(|s| !s.redo_stack.is_empty())
    }

    /// 撤销一步；成功清错误并返回 `true`。
    pub fn undo(&mut self) -> bool {
        let undone = self.session.as_mut().is_some_and(EditorSession::undo);
        if undone {
            self.error = None;
            self.message = Some("已撤销一步编辑".into());
            self.save_preview = None;
            self.mark_persist_pending();
        }
        undone
    }

    /// 重做一步；成功清错误并返回 `true`。
    pub fn redo(&mut self) -> bool {
        let redone = self.session.as_mut().is_some_and(EditorSession::redo);
        if redone {
            self.error = None;
            self.message = Some("已重做一步编辑".into());
            self.save_preview = None;
            self.mark_persist_pending();
        }
        redone
    }

    /// 在编辑器会话上执行一次原子编辑：成功压入撤销快照并刷新提示，失败回滚快照并记录错误。
    fn transact<T>(
        &mut self,
        op: impl FnOnce(&mut EditorSession) -> Result<T, String>,
        message: impl FnOnce(&T) -> Option<String>,
    ) -> Result<T, String> {
        let Some(before) = self.session.as_ref().map(EditorSession::snapshot) else {
            return Err("尚未打开路网".into());
        };
        let result = op(self.session.as_mut().expect("checked above"));
        match result {
            Ok(value) => {
                self.session
                    .as_mut()
                    .expect("checked above")
                    .push_undo(before);
                self.error = None;
                if let Some(message) = message(&value) {
                    self.message = Some(message);
                }
                self.mark_persist_pending();
                Ok(value)
            }
            Err(err) => {
                self.session
                    .as_mut()
                    .expect("checked above")
                    .restore(before);
                self.error = Some(err.clone());
                Err(err)
            }
        }
    }

    /// 执行表格类增删改（NMV / 车辆输入 / 采集点 / 信号配时）并记录错误；
    /// 成功只标 `mutated`（由 UI 帧末合并为一步撤销）。
    fn apply_table_command(
        &mut self,
        op: impl FnOnce(&mut EditorSession) -> Result<(), String>,
    ) -> CommandOutcome {
        let result = self
            .session
            .as_mut()
            .map(op)
            .unwrap_or_else(|| Err("尚未打开路网".into()));
        match result {
            Ok(()) => {
                self.error = None;
                CommandOutcome {
                    mutated: true,
                    ..Default::default()
                }
            }
            Err(err) => {
                self.error = Some(err);
                CommandOutcome::default()
            }
        }
    }

    /// 执行一条 UI 命令并记录操作历史（仅成功变更的命令进入历史）。
    fn apply_command(&mut self, command: EditorCommand) -> CommandOutcome {
        let label = command.history_label();
        let undo_or_redo = matches!(command, EditorCommand::Undo | EditorCommand::Redo);
        let outcome = self.apply_command_inner(command);
        if outcome.mutated || (undo_or_redo && outcome.history_barrier) {
            self.record_history(label);
            self.mark_persist_pending();
        }
        outcome
    }

    /// 执行一条 UI 命令：把绘制层与撤销/消息/错误状态机分离，便于无窗口测试直接驱动。
    fn apply_command_inner(&mut self, command: EditorCommand) -> CommandOutcome {
        match command {
            EditorCommand::Undo => {
                if self.undo() {
                    CommandOutcome {
                        action: Some(RoadEditorAction::SyncLaneEmergency(
                            self.emergency_states(),
                        )),
                        history_barrier: true,
                        mutated: false,
                    }
                } else {
                    CommandOutcome::default()
                }
            }
            EditorCommand::Redo => {
                if self.redo() {
                    CommandOutcome {
                        action: Some(RoadEditorAction::SyncLaneEmergency(
                            self.emergency_states(),
                        )),
                        history_barrier: true,
                        mutated: false,
                    }
                } else {
                    CommandOutcome::default()
                }
            }
            EditorCommand::ChangeLaneNum { road_no, delta } => {
                let ok = self.change_lane_num(road_no, delta).is_ok();
                CommandOutcome {
                    history_barrier: ok,
                    mutated: ok,
                    ..Default::default()
                }
            }
            EditorCommand::SelectConnector(index) => {
                if let Some(session) = self.session.as_mut() {
                    session.selected_connector = Some(index);
                }
                CommandOutcome::default()
            }
            EditorCommand::AddConnector => {
                let ok = self
                    .transact(|s| s.add_connector(), |_| Some("已新增连接器".into()))
                    .is_ok();
                CommandOutcome {
                    history_barrier: ok,
                    mutated: ok,
                    ..Default::default()
                }
            }
            EditorCommand::RemoveConnector => {
                let ok = self
                    .transact(
                        |s| s.remove_selected_connector(),
                        |_| Some("已删除连接器（linkIndex 已重排）".into()),
                    )
                    .is_ok();
                CommandOutcome {
                    history_barrier: ok,
                    mutated: ok,
                    ..Default::default()
                }
            }
            EditorCommand::RebuildConnectors => {
                let ok = self
                    .transact(
                        |s| s.rebuild_connectors(),
                        |_| Some("已重建全部连接器 shape/length".into()),
                    )
                    .is_ok();
                CommandOutcome {
                    history_barrier: ok,
                    mutated: ok,
                    ..Default::default()
                }
            }
            EditorCommand::ToggleEmergency(index) => {
                let result = self
                    .session
                    .as_mut()
                    .map(|s| s.toggle_emergency(index))
                    .unwrap_or_else(|| Err("尚未打开路网".into()));
                match result {
                    Ok((edge, lane, emergency)) => {
                        self.error = None;
                        CommandOutcome {
                            action: Some(RoadEditorAction::SetLaneEmergency {
                                edge,
                                lane,
                                emergency,
                            }),
                            history_barrier: false,
                            mutated: true,
                        }
                    }
                    Err(err) => {
                        self.error = Some(err);
                        CommandOutcome::default()
                    }
                }
            }
            EditorCommand::AddNmv => self.apply_table_command(|s| s.add_nmv()),
            EditorCommand::UpdateNmv(index) => {
                self.apply_table_command(|s| s.update_nmv(index))
            }
            EditorCommand::RemoveNmv(index) => {
                self.apply_table_command(|s| s.remove_nmv(index))
            }
            EditorCommand::AddCarInput => self.apply_table_command(|s| s.add_car_input()),
            EditorCommand::UpdateCarInput(index) => {
                self.apply_table_command(|s| s.update_car_input(index))
            }
            EditorCommand::RemoveCarInput(index) => {
                self.apply_table_command(|s| s.remove_car_input(index))
            }
            EditorCommand::AddCapturePoint => self.apply_table_command(|s| s.add_capture_point()),
            EditorCommand::UpdateCapturePoint(index) => {
                self.apply_table_command(|s| s.update_capture_point(index))
            }
            EditorCommand::RemoveCapturePoint(index) => {
                self.apply_table_command(|s| s.remove_capture_point(index))
            }
            EditorCommand::AddRsu => self.apply_table_command(|s| s.add_rsu()),
            EditorCommand::UpdateRsu => self.apply_table_command(|s| s.update_rsu()),
            EditorCommand::RemoveRsu => self.apply_table_command(|s| s.remove_rsu()),
            EditorCommand::AddGreenbelt => self.apply_table_command(|s| s.add_greenbelt()),
            EditorCommand::UpdateGreenbelt(index) => {
                self.apply_table_command(|s| s.update_greenbelt(index))
            }
            EditorCommand::RemoveGreenbelt(index) => {
                self.apply_table_command(|s| s.remove_greenbelt(index))
            }
            EditorCommand::AddTransect => self.apply_table_command(|s| s.add_transect()),
            EditorCommand::UpdateTransect(index) => {
                self.apply_table_command(|s| s.update_transect(index))
            }
            EditorCommand::RemoveTransect(index) => {
                self.apply_table_command(|s| s.remove_transect(index))
            }
            EditorCommand::AddQueueCounter => self.apply_table_command(|s| s.add_queue_counter()),
            EditorCommand::UpdateQueueCounter(index) => {
                self.apply_table_command(|s| s.update_queue_counter(index))
            }
            EditorCommand::RemoveQueueCounter(index) => {
                self.apply_table_command(|s| s.remove_queue_counter(index))
            }
            EditorCommand::AddExpectedSpeed => self.apply_table_command(|s| s.add_expected_speed()),
            EditorCommand::UpdateExpectedSpeed(index) => {
                self.apply_table_command(|s| s.update_expected_speed(index))
            }
            EditorCommand::RemoveExpectedSpeed(index) => {
                self.apply_table_command(|s| s.remove_expected_speed(index))
            }
            EditorCommand::AddPedArea => self.apply_table_command(|s| s.add_ped_area()),
            EditorCommand::UpdatePedArea(index) => {
                self.apply_table_command(|s| s.update_ped_area(index))
            }
            EditorCommand::RemovePedArea(index) => {
                self.apply_table_command(|s| s.remove_ped_area(index))
            }
            EditorCommand::AddPedInput => self.apply_table_command(|s| s.add_ped_input()),
            EditorCommand::UpdatePedInput(index) => {
                self.apply_table_command(|s| s.update_ped_input(index))
            }
            EditorCommand::RemovePedInput(index) => {
                self.apply_table_command(|s| s.remove_ped_input(index))
            }
            EditorCommand::AddZebraCrossing => self.apply_table_command(|s| s.add_zebra_crossing()),
            EditorCommand::UpdateZebraCrossing(index) => {
                self.apply_table_command(|s| s.update_zebra_crossing(index))
            }
            EditorCommand::RemoveZebraCrossing(index) => {
                self.apply_table_command(|s| s.remove_zebra_crossing(index))
            }
            EditorCommand::AddTrunkLine => self.apply_table_command(|s| s.add_trunk_line()),
            EditorCommand::UpdateTrunkLine => self.apply_table_command(|s| s.update_trunk_line()),
            EditorCommand::RemoveTrunkLine => self.apply_table_command(|s| s.remove_trunk_line()),
            EditorCommand::AddDroneRoute => self.apply_table_command(|s| s.add_drone_route()),
            EditorCommand::UpdateDroneRoute(index) => {
                self.apply_table_command(|s| s.update_drone_route(index))
            }
            EditorCommand::RemoveDroneRoute(index) => {
                self.apply_table_command(|s| s.remove_drone_route(index))
            }
            EditorCommand::AddSignalTiming => self.apply_table_command(|s| s.add_signal_timing()),
            EditorCommand::UpdateSignalTiming(index) => {
                self.apply_table_command(|s| s.update_signal_timing(index))
            }
            EditorCommand::RemoveSignalTiming(index) => {
                self.apply_table_command(|s| s.remove_signal_timing(index))
            }
            EditorCommand::ImportSignalTimingXml(path) => {
                let ok = self
                    .transact(
                        |s| s.import_signal_timing_xml_from_path(&path),
                        |count| Some(format!("已导入信号配时 {count} 条")),
                    )
                    .is_ok();
                CommandOutcome {
                    history_barrier: ok,
                    mutated: ok,
                    ..Default::default()
                }
            }
            EditorCommand::ExportSignalTimingXml(path) => {
                let result = self
                    .session
                    .as_ref()
                    .map(|s| s.export_signal_timing_xml_to(&path))
                    .unwrap_or_else(|| Err("尚未打开路网".into()));
                match result {
                    Ok(target) => {
                        self.error = None;
                        self.message = Some(format!("已导出信号配时 XML: {}", target.display()));
                    }
                    Err(err) => {
                        self.error = Some(err);
                    }
                }
                CommandOutcome::default()
            }
            EditorCommand::AddCarRoute => self.apply_table_command(|s| s.add_car_route()),
            EditorCommand::UpdateCarRoute(index) => {
                self.apply_table_command(|s| s.update_car_route(index))
            }
            EditorCommand::RemoveCarRoute(index) => {
                self.apply_table_command(|s| s.remove_car_route(index))
            }
            EditorCommand::AddStaticCarRoute(parent) => {
                self.apply_table_command(|s| s.add_static_car_route(parent))
            }
            EditorCommand::UpdateStaticCarRoute(parent, index) => {
                self.apply_table_command(|s| s.update_static_car_route(parent, index))
            }
            EditorCommand::RemoveStaticCarRoute(parent, index) => {
                self.apply_table_command(|s| s.remove_static_car_route(parent, index))
            }
            EditorCommand::RequestSavePreview => {
                self.save_preview = Some(SavePreview {
                    lines: self.diff_lines(),
                    save_as_target: None,
                });
                self.message = None;
                self.error = None;
                CommandOutcome::default()
            }
            EditorCommand::RequestSaveAsPreview(target) => {
                if target.trim().is_empty() {
                    let _ = self.save_as_to(&target);
                } else {
                    self.save_preview = Some(SavePreview {
                        lines: self.diff_lines(),
                        save_as_target: Some(target),
                    });
                    self.message = None;
                    self.error = None;
                }
                CommandOutcome::default()
            }
            EditorCommand::ConfirmSavePreview => {
                let Some(preview) = self.save_preview.take() else {
                    return CommandOutcome::default();
                };
                let result = match preview.save_as_target.as_deref() {
                    Some(target) => self.save_as_to(target),
                    None => self.save(),
                };
                match result {
                    Ok(path) => {
                        self.geometry_drag.reset();
                        self.car_route_drag.reset();
                        CommandOutcome {
                            action: Some(RoadEditorAction::Reload(path)),
                            history_barrier: true,
                            mutated: true,
                        }
                    }
                    Err(_) => CommandOutcome::default(),
                }
            }
            EditorCommand::RequestReload => CommandOutcome {
                history_barrier: self.request_reload(),
                ..Default::default()
            },
            EditorCommand::RequestOpenRecent(path) => CommandOutcome {
                action: self
                    .request_open_recent(path)
                    .map(RoadEditorAction::Reload),
                ..Default::default()
            },
            EditorCommand::ConfirmDiscard => {
                let opened = match &self.pending_discard {
                    Some(DiscardAction::Open(path)) => Some(path.clone()),
                    _ => None,
                };
                if self.confirm_discard() {
                    self.geometry_drag.reset();
                    CommandOutcome {
                        action: opened.map(RoadEditorAction::Reload),
                        history_barrier: true,
                        mutated: false,
                    }
                } else {
                    CommandOutcome::default()
                }
            }
            EditorCommand::CancelDiscard => {
                self.cancel_discard();
                CommandOutcome::default()
            }
        }
    }

    /// 请求收起面板/退出窗口：干净时返回 `true`（可立即执行）；脏时记录待确认意图并返回 `false`。
    pub fn request_close(&mut self, intent: EditorCloseIntent) -> bool {
        if self.dirty() {
            self.close_intent = Some(intent);
            false
        } else {
            true
        }
    }

    /// 当前待确认关闭意图（诊断/测试用）。
    pub fn close_intent(&self) -> Option<EditorCloseIntent> {
        self.close_intent
    }

    /// 定案脏关闭确认：返回需要 `GuiApp` 执行的面板/窗口结果；保存失败时留在面板并返回 `None`。
    pub fn resolve_close(&mut self, choice: EditorCloseChoice) -> Option<EditorCloseOutcome> {
        let intent = self.close_intent?;
        match choice {
            EditorCloseChoice::Cancel => {
                self.close_intent = None;
                None
            }
            EditorCloseChoice::Save => match self.save() {
                Ok(path) => {
                    self.close_intent = None;
                    Some(match intent {
                        EditorCloseIntent::HidePanel => {
                            EditorCloseOutcome::HidePanel { reload: Some(path) }
                        }
                        EditorCloseIntent::ExitApp => EditorCloseOutcome::ExitApp,
                    })
                }
                Err(_) => {
                    self.close_intent = None; // 保存失败：错误留在面板，不关闭
                    None
                }
            },
            EditorCloseChoice::Discard => {
                self.close_intent = None;
                match intent {
                    EditorCloseIntent::HidePanel => {
                        // 放弃修改 ⇒ 回到「打开时的磁盘状态」：`reload` 重建会话（干净、双栈皆空）
                        // 并经 `open_path` 置待写标记，随后的落盘判据（干净且双栈空 ⇒ 删除）会把
                        // 旧快照文件清掉。
                        let _ = self.reload();
                        Some(EditorCloseOutcome::HidePanel { reload: None })
                    }
                    EditorCloseIntent::ExitApp => {
                        // ADR-19 失败处置：Discard 的语义是「丢弃未保存修改」⇒ 退出后不该再恢复
                        // 被放弃的内容。已落盘的旧快照必须删除（否则下次启动会恢复一个与磁盘
                        // 不一致的会话）；取不到配置目录时静默跳过。删除失败只记 `error`，
                        // 不 panic、不阻止退出。
                        self.clear_persist_pending();
                        if let Some(file) = self.session_file() {
                            if let Err(err) = crate::editor_persist::remove_session(&file) {
                                self.error = Some(format!("删除编辑会话快照失败：{err}"));
                            }
                        }
                        Some(EditorCloseOutcome::ExitApp)
                    }
                }
            }
        }
    }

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

    /// 当前差异行（相对最近一次保存/打开基线）；无会话/无改动为空。
    pub fn diff_lines(&self) -> Vec<String> {
        self.session.as_ref().map(EditorSession::diff_lines).unwrap_or_default()
    }

    /// 所有车道的应急内存标志（撤销/重做后供 `GuiApp` 同步 worker）。
    pub fn emergency_states(&self) -> Vec<(i32, i32, bool)> {
        self.session
            .as_ref()
            .map(|s| {
                s.lanes
                    .iter()
                    .map(|l| (l.road_no, l.lane_no, l.emergency))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 画布开始拖拽控制点时调用：记录拖拽前快照，整次拖拽合并为一步撤销。
    pub fn begin_geometry_drag(&mut self) {
        if let Some(session) = &self.session {
            self.geometry_drag.begin(session);
        }
    }

    /// 画布结束拖拽控制点时调用：若实际移动过则压入一步撤销。
    pub fn end_geometry_drag(&mut self) {
        let Some(before) = self.geometry_drag.take() else {
            return;
        };
        if let Some(session) = self.session.as_mut() {
            session.push_undo(before);
        }
        self.mark_persist_pending();
    }

    /// 开始一次车辆路径标记的画布拖拽：记录快照，整次拖拽合并为一步撤销（仿 [`Self::begin_geometry_drag`]）。
    pub fn begin_car_route_marker_drag(&mut self) {
        if let Some(session) = &self.session {
            self.car_route_drag.begin(session);
        }
    }

    /// 结束车辆路径标记拖拽：若实际移动过标记则压入一步撤销；复位拖拽状态。
    pub fn end_car_route_marker_drag(&mut self) {
        let Some(before) = self.car_route_drag.take() else {
            return;
        };
        if let Some(session) = self.session.as_mut() {
            session.push_undo(before);
        }
        self.mark_persist_pending();
    }

    /// 是否有画布拖拽正在进行（几何拖拽或车辆路径标记拖拽）。
    ///
    /// TD-244：两套拖拽互斥原本由 `app.rs` 用两个字段的 `is_none()` 约定维持；
    /// 统一收在这里后，调用方只需问「是否有拖拽」。
    pub fn canvas_drag_active(&self) -> bool {
        self.geometry_drag.is_active() || self.car_route_drag.is_active()
    }

    /// 画布右键删除标记：父标记删整条车辆路径（`RemoveCarRoute`），静态标记删该静态路径
    /// （`RemoveStaticCarRoute`）。
    ///
    /// 走 [`Self::apply_command`]（记操作历史、失败记 `error`）；成功时补压一步撤销
    /// （画布入口不在面板帧内，`apply_command` 自身只把表格类变更标为 `mutated`，
    /// 撤销由面板帧末合并 ⇒ 这里显式压栈保证「一次右键 = 一步撤销」）。返回是否删除成功。
    pub fn remove_car_route_marker(&mut self, marker: CarRouteMarkerRef) -> bool {
        let before = self.session.as_ref().map(EditorSession::snapshot);
        let command = match marker.static_index {
            None => EditorCommand::RemoveCarRoute(marker.parent_index),
            Some(static_index) => EditorCommand::RemoveStaticCarRoute(marker.parent_index, static_index),
        };
        let outcome = self.apply_command(command);
        if outcome.mutated {
            if let (Some(session), Some(before)) = (self.session.as_mut(), before) {
                session.push_undo(before);
            }
            self.mark_persist_pending();
        }
        outcome.mutated
    }

    /// 把车辆路径标记移到给定路段与里程：父标记只改 `roadNo`/`location`，静态标记只改
    /// `desRoadNo`/`location`，其它字段不动；同时同步会话里的草稿行。
    ///
    /// `max_location` 由调用方用 [`marker_bound`]（渲染/拾取同一份首车道中心线折线长）算出：
    /// 本函数只做「`location` 有限非负且不超过上界」的判定，**不再自己从模型猜上界**——
    /// `RouteEdit::geom` 是多车道路段中心线，与首车道中心线长度不同（review-187 F1 反例）。
    /// 无视图可算上界的调用方（例如纯模型测试）必须显式给出上界，不允许跳过校验。
    ///
    /// 不压撤销：拖拽过程中由 [`Self::end_car_route_marker_drag`] 把整次拖拽合并为一步；
    /// 未 [`Self::begin_car_route_marker_drag`] 就调用时自行压一步撤销（等价单步操作）。
    /// 校验失败（位置非法 / 超上界 / 索引越界）回滚整份会话快照并记 `error`。
    pub fn move_car_route_marker(
        &mut self,
        marker: CarRouteMarkerRef,
        road_no: i32,
        location: f64,
        max_location: f64,
    ) -> Result<(), String> {
        let Some(session) = self.session.as_mut() else {
            let err = "尚未打开路网".to_string();
            self.error = Some(err.clone());
            return Err(err);
        };
        let before = session.snapshot();
        let result = (|| -> Result<bool, String> {
            if !location.is_finite() || location < 0.0 {
                return Err(format!("画布标记位置非法: {location}"));
            }
            // TD-245：上界必须与渲染/拾取同源（首车道中心线折线长，容差 1e-6 与
            // `car_route_marker_world` 的 `location > total + 1e-6` 一致）。
            if location > max_location + 1e-6 {
                return Err(format!(
                    "画布标记位置超出路段 {road_no} 的里程上界 {max_location}: {location}"
                ));
            }
            match marker.static_index {
                None => {
                    let current = session
                        .model
                        .car_routes()
                        .get(marker.parent_index)
                        .cloned()
                        .ok_or_else(|| format!("车辆路径索引越界: {}", marker.parent_index))?;
                    // review-185 F1：值未变不得置脏/压撤销（拖回原位或垂直轻移不应污染撤销栈）。
                    if current.road_no == road_no && current.location == location {
                        return Ok(false);
                    }
                    let mut edit = current;
                    edit.road_no = road_no;
                    edit.location = location;
                    session.model.update_car_route(marker.parent_index, edit)?;
                    let row = session
                        .car_routes
                        .get_mut(marker.parent_index)
                        .ok_or_else(|| format!("车辆路径草稿行越界: {}", marker.parent_index))?;
                    row.road_no = road_no.to_string();
                    row.location = location.to_string();
                }
                Some(static_index) => {
                    let current = session
                        .model
                        .static_car_routes(marker.parent_index)
                        .and_then(|routes| routes.get(static_index))
                        .cloned()
                        .ok_or_else(|| {
                            format!(
                                "静态车辆路径索引越界: 父 {} 下第 {static_index} 条",
                                marker.parent_index
                            )
                        })?;
                    if current.des_road_no == road_no && current.location == location {
                        return Ok(false);
                    }
                    let mut edit = current;
                    edit.des_road_no = road_no;
                    edit.location = location;
                    session
                        .model
                        .update_static_car_route(marker.parent_index, static_index, edit)?;
                    let row = session
                        .car_routes
                        .get_mut(marker.parent_index)
                        .and_then(|parent| parent.statics.get_mut(static_index))
                        .ok_or_else(|| {
                            format!(
                                "静态车辆路径草稿行越界: 父 {} 下第 {static_index} 条",
                                marker.parent_index
                            )
                        })?;
                    row.des_road_no = road_no.to_string();
                    row.location = location.to_string();
                }
            }
            Ok(true)
        })();
        match result {
            Ok(true) => {
                session.draft_dirty = true;
                if self.car_route_drag.is_active() {
                    self.car_route_drag.mark_changed();
                } else {
                    session.push_undo(before);
                }
                self.error = None;
                self.mark_persist_pending();
                Ok(())
            }
            Ok(false) => {
                // 值未变：不改脏、不压撤销、不标待持久化（回滚掉快照等价，无需 restore）。
                self.error = None;
                Ok(())
            }
            Err(err) => {
                session.restore(before);
                self.error = Some(err.clone());
                Err(err)
            }
        }
    }

    /// 重新载入：脏状态下只记录待确认动作并返回 `false`；干净则直接重载返回 `true`。
    fn request_reload(&mut self) -> bool {
        if self.dirty() {
            self.pending_discard = Some(DiscardAction::Reload);
            return false;
        }
        self.message = None;
        self.reload().is_ok()
    }

    /// 点击最近文件：脏状态下只记录待确认动作并返回 `None`；否则打开并返回新路径。
    fn request_open_recent(&mut self, path: PathBuf) -> Option<PathBuf> {
        if self.dirty() {
            self.pending_discard = Some(DiscardAction::Open(path));
            return None;
        }
        match self.open_path(&path) {
            Ok(()) => Some(path),
            Err(_) => None,
        }
    }

    /// 确认丢弃未保存修改并执行待确认动作；成功返回 `true`。
    fn confirm_discard(&mut self) -> bool {
        let Some(action) = self.pending_discard.take() else {
            return false;
        };
        self.pending_discard = None;
        match action {
            DiscardAction::Reload => self.reload().is_ok(),
            DiscardAction::Open(path) => self.open_path(&path).is_ok(),
        }
    }

    /// 取消丢弃确认（保留草稿）。
    fn cancel_discard(&mut self) {
        self.pending_discard = None;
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
                self.record_recent(&path);
                self.save_preview = None;
                self.geometry_drag.reset();
                self.car_route_drag.reset();
                self.mark_persist_pending();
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
                self.record_recent(&path);
                self.save_preview = None;
                self.geometry_drag.reset();
                self.car_route_drag.reset();
                self.mark_persist_pending();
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

    /// 画布拖拽吸附：委托当前会话（无会话时原样返回）。
    pub fn snap_geometry_point(
        &self,
        dragged_index: usize,
        x: f64,
        y: f64,
        tolerance: f64,
    ) -> [f64; 2] {
        self.session
            .as_ref()
            .map(|s| s.snap_geometry_point(dragged_index, x, y, tolerance))
            .unwrap_or([x, y])
    }

    /// 画布拖拽：移动当前选中路段的第 `index` 个控制点到世界坐标 `(x, y)`。
    pub fn move_geometry_point(&mut self, index: usize, x: f64, y: f64) -> bool {
        let dragging = self.geometry_drag.is_active();
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        let before = (!dragging).then(|| session.snapshot());
        if session.move_geometry_point(index, x, y) {
            if let Some(before) = before {
                session.push_undo(before);
            } else {
                self.geometry_drag.mark_changed();
            }
            self.mark_persist_pending();
            true
        } else {
            false
        }
    }

    /// 在末尾控制点后延长插入一个新控制点（面板「＋」内部也用中间点规则）。
    pub fn extend_geometry_tail(&mut self) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let last = session
            .selected_route_index()
            .and_then(|i| session.routes[i].geom.len().checked_sub(1));
        if let Some(index) = last {
            let before = session.snapshot();
            session.insert_geometry_after(index);
            session.push_undo(before);
            self.mark_persist_pending();
        }
    }

    /// 删除当前选中路段的第 `index` 个控制点（至少保留 2 个点）。
    pub fn remove_geometry_point(&mut self, index: usize) -> Result<(), String> {
        self.transact(|s| s.remove_geometry_at(index), |_| None)
            .map(|_| ())
    }

    /// 开启/关闭车辆路径画布选线；从关闭切到开启时复位为起点态。
    pub fn set_car_route_picking(&mut self, enabled: bool) {
        if let Some(session) = self.session.as_mut() {
            session.set_car_route_pick(enabled);
        }
    }

    /// 车辆路径画布选线是否启用。
    pub fn car_route_picking_enabled(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.car_route_pick)
    }

    /// 开启/关闭车辆路径标记的画布编辑（拖拽移动 / 右键删除）；无会话时为空操作。
    pub fn set_car_route_marker_edit(&mut self, enabled: bool) {
        if let Some(session) = self.session.as_mut() {
            session.car_route_marker_edit = enabled;
        }
    }

    /// 车辆路径标记画布编辑是否启用（默认关闭）。
    pub fn car_route_marker_edit_enabled(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.car_route_marker_edit)
    }

    /// 开启/关闭画布右键新增 RSU；无会话时为空操作。
    pub fn set_canvas_rsu_add(&mut self, enabled: bool) {
        if let Some(session) = self.session.as_mut() {
            session.canvas_rsu_add = enabled;
        }
    }

    /// 画布右键新增 RSU 是否启用（默认关闭）。
    pub fn canvas_rsu_add_enabled(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.canvas_rsu_add)
    }

    /// 画布编辑准入：当前编辑会话是否就是这条正在查看的路网（TD-249）。
    ///
    /// 画布几何来自仿真视图、写入目标却是编辑器模型；两者必须同源，否则按同号路段
    /// 写入会静默得到错误里程。此前 `app.rs` 在五处各写一遍 `path() == Some(net_path)`，
    /// 新增画布工具时容易漏一处——现在只有一个判据。
    pub fn edits_net(&self, net_path: &Path) -> bool {
        self.path() == Some(net_path)
    }

    /// 画布右键的动作优先级（TD-249）：准入与优先级由编辑器单点判定。
    ///
    /// 顺序：画布选线 > 标记删除 > 新增 RSU；编辑器不可见时一律 `None`。
    /// 两个开关同时开启时返回 [`CanvasRightClick::RemoveMarkerThenAddRsu`]——「标记未命中 ⇒
    /// 回落新增 RSU」也是优先级的一部分，调用方不再自己查开关（review-187）。
    pub fn canvas_right_click(&self) -> CanvasRightClick {
        if !self.visible {
            return CanvasRightClick::None;
        }
        if self.car_route_picking_enabled() {
            return CanvasRightClick::PickCarRoute;
        }
        match (
            self.car_route_marker_edit_enabled(),
            self.canvas_rsu_add_enabled(),
        ) {
            (true, true) => CanvasRightClick::RemoveMarkerThenAddRsu,
            (true, false) => CanvasRightClick::RemoveMarker,
            (false, true) => CanvasRightClick::AddRsu,
            (false, false) => CanvasRightClick::None,
        }
    }

    /// 当前车辆路径画布状态（供画布叠加层与状态提示）。
    pub fn canvas_car_route_state(&self) -> Option<CanvasCarRouteState> {
        let session = self.session.as_ref()?;
        let car_routes = session.model.car_routes().to_vec();
        let static_routes = (0..car_routes.len())
            .map(|i| session.model.static_car_routes(i).unwrap_or(&[]).to_vec())
            .collect();
        Some(CanvasCarRouteState {
            car_routes,
            static_routes,
            picking: session.car_route_pick,
            active_parent: session.effective_car_route_pick_parent(),
        })
    }

    /// 双击复位车辆路径画布选线为起点态（不解锁复选框）。
    pub fn reset_car_route_pick_start(&mut self) {
        if let Some(session) = self.session.as_mut() {
            session.car_route_pick_parent = None;
            self.message = Some("车辆路径画布选线：已复位为起点模式".into());
            self.error = None;
        }
    }

    /// 右键未命中路段。
    pub fn canvas_pick_miss(&mut self) {
        self.error = Some("未命中路段：请在画布上右键点击路段中心线附近".into());
        self.message = None;
    }

    /// 画布右键新增主 RSU：在 `(x, y)` 新增主 RSU。
    ///
    /// `road_no` 优先用传入（调用方用 [`pick_road_location`] 的结果），`None` 时回落第一条路段；
    /// 名称固定 `RSU_1`、编号 1、半径 200、启用。走 [`EditorCommand::AddRsu`]（记历史）并压一步撤销。
    /// 拒绝：坐标非有限、无会话（「尚未打开路网」）、已存在主 RSU、无路段、`road_no` 不存在。
    pub fn canvas_add_rsu_at(&mut self, x: f64, y: f64, road_no: Option<i32>) -> Result<(), String> {
        if !x.is_finite() || !y.is_finite() {
            let err = "RSU 坐标必须为有限数".to_string();
            self.error = Some(err.clone());
            return Err(err);
        }
        let Some(session) = self.session.as_mut() else {
            let err = "尚未打开路网".to_string();
            self.error = Some(err.clone());
            return Err(err);
        };
        if session.model.rsu().is_some() {
            let err = "已存在主 RSU；请修改或先删除".to_string();
            self.error = Some(err.clone());
            return Err(err);
        }
        let road_no = match road_no {
            Some(no) => no,
            None => match session.model.routes().first() {
                Some(route) => route.road_no,
                None => {
                    let err = "当前路网没有路段".to_string();
                    self.error = Some(err.clone());
                    return Err(err);
                }
            },
        };
        if !session
            .model
            .routes()
            .iter()
            .any(|route| route.road_no == road_no)
        {
            let err = format!("RSU 引用不存在的路段: {road_no}");
            self.error = Some(err.clone());
            return Err(err);
        }
        let before = session.snapshot();
        session.new_rsu = RsuRow {
            name: "RSU_1".into(),
            rsu_no: "1".into(),
            x: x.to_string(),
            y: y.to_string(),
            radius: "200".into(),
            road_no: road_no.to_string(),
            enabled: true,
        };
        let outcome = self.apply_command(EditorCommand::AddRsu);
        if outcome.mutated {
            if let Some(session) = self.session.as_mut() {
                session.push_undo(before);
            }
            self.mark_persist_pending();
            Ok(())
        } else {
            if let Some(session) = self.session.as_mut() {
                session.restore(before);
            }
            Err(self
                .error
                .clone()
                .unwrap_or_else(|| format!("新增 RSU 失败（路段 {road_no}）")))
        }
    }

    /// 画布右键选线：起点态创建车辆路径，终点态给活动父追加静态路径。
    ///
    /// 语义照原版 `CarRouteService.drawCarRoute2`：起点建父（`nodeId` = 路段 `downNodeId`，
    /// 名称 `车辆路径{n}`）；终点给父追加静态（`nodeId` = 父 `nodeId`，名称 `静态车辆路径{n}`），
    /// 同父全部静态 `volume` 按文档顺序整数平均分配（`ratio=100/n`，前 n−1 条 ratio，末条取余）。
    /// `typeId ∈ {6,8,9}`（进口道/隧道/收费站）起点与终点均拒绝（原版起点分支漏 `return`，本实现修正）。
    /// 成功一次落一步撤销；任一失败回滚模型/草稿/`dirty`，活动父与撤销栈不变。
    pub fn canvas_pick_car_route(
        &mut self,
        road_no: i32,
        location: f64,
    ) -> Result<CarRoutePickOutcome, String> {
        let Some(session) = self.session.as_mut() else {
            let err = "尚未打开路网".to_string();
            self.error = Some(err.clone());
            return Err(err);
        };
        if !session.car_route_pick {
            let err = "车辆路径画布选线未启用".to_string();
            self.error = Some(err.clone());
            return Err(err);
        }
        if !location.is_finite() || location < 0.0 {
            let err = format!("画布点击位置非法: {location}");
            self.error = Some(err.clone());
            return Err(err);
        }
        let Some(route) = session
            .model
            .routes()
            .iter()
            .find(|route| route.road_no == road_no)
            .cloned()
        else {
            let err = format!("画布点击的路段不存在: {road_no}");
            self.error = Some(err.clone());
            return Err(err);
        };
        let parent_no = session.effective_car_route_pick_parent();
        session.car_route_pick_parent = parent_no;
        let endpoint_kind = if parent_no.is_some() { "终点" } else { "起点" };
        if matches!(route.type_id, 6 | 8 | 9) {
            let err = format!("请不要在进口道/隧道/收费站设置车辆路径{endpoint_kind}！");
            self.error = Some(err.clone());
            return Err(err);
        }
        let before = session.snapshot();
        let result = if let Some(parent_no) = parent_no {
            (|| -> Result<CarRoutePickOutcome, String> {
                let parent_model_idx = session
                    .model
                    .car_routes()
                    .iter()
                    .position(|parent| parent.car_route_no == parent_no)
                    .ok_or_else(|| format!("活动车辆路径不存在: {parent_no}"))?;
                let parent_draft_idx = parent_model_idx;
                if session.car_routes.get(parent_draft_idx).is_none() {
                    return Err(format!("车辆路径 {parent_no} 未同步到草稿表"));
                }
                let parent_edit = session.model.car_routes()[parent_model_idx].clone();
                let static_no = session
                    .model
                    .static_car_routes(parent_model_idx)
                    .unwrap_or(&[])
                    .iter()
                    .map(|route| route.static_car_route_no)
                    .max()
                    .unwrap_or(0)
                    .saturating_add(1);
                let edit = StaticCarRouteEdit {
                    static_car_route_no: static_no,
                    scr_name: format!("静态车辆路径{static_no}"),
                    car_route_no: parent_no,
                    des_road_no: road_no,
                    location,
                    volume: 100,
                    node_id: parent_edit.node_id,
                };
                session
                    .model
                    .add_static_car_route(parent_model_idx, edit.clone())?;
                session.car_routes[parent_draft_idx]
                    .statics
                    .push(StaticCarRouteRow::from_edit(&edit));
                let count = session
                    .model
                    .static_car_routes(parent_model_idx)
                    .unwrap_or(&[])
                    .len();
                let volumes = redistribute_static_volumes(count);
                for (i, volume) in volumes.into_iter().enumerate() {
                    let current = session
                        .model
                        .static_car_routes(parent_model_idx)
                        .and_then(|routes| routes.get(i))
                        .cloned()
                        .ok_or_else(|| format!("静态车辆路径索引越界: 父 {parent_no} 第 {i} 条"))?;
                    if current.volume != volume {
                        let mut updated = current;
                        updated.volume = volume;
                        session
                            .model
                            .update_static_car_route(parent_model_idx, i, updated)?;
                    }
                    let row = session.car_routes[parent_draft_idx]
                        .statics
                        .get_mut(i)
                        .ok_or_else(|| {
                            format!("静态车辆路径草稿行缺失: 父 {parent_no} 第 {i} 条")
                        })?;
                    row.volume = volume.to_string();
                }
                Ok(CarRoutePickOutcome::AddedStatic {
                    car_route_no: parent_no,
                    static_car_route_no: static_no,
                })
            })()
        } else {
            (|| -> Result<CarRoutePickOutcome, String> {
                let car_route_no = session
                    .model
                    .car_routes()
                    .iter()
                    .map(|route| route.car_route_no)
                    .max()
                    .unwrap_or(0)
                    .saturating_add(1);
                let edit = CarRouteEdit {
                    car_route_no,
                    cr_name: format!("车辆路径{car_route_no}"),
                    road_no,
                    location,
                    car_class: String::new(),
                    all_car_type: false,
                    node_id: route.down_node_id,
                };
                session.model.add_car_route(edit.clone())?;
                session
                    .car_routes
                    .push(CarRouteRow::from_edit(&edit, &[]));
                Ok(CarRoutePickOutcome::Started { car_route_no })
            })()
        };
        match result {
            Ok(outcome) => {
                match outcome {
                    CarRoutePickOutcome::Started { car_route_no } => {
                        session.car_route_pick_parent = Some(car_route_no);
                        self.message = Some(format!(
                            "画布选线：已创建车辆路径 {car_route_no}（路段 {road_no}，位置 {location:.2} m）"
                        ));
                    }
                    CarRoutePickOutcome::AddedStatic {
                        car_route_no,
                        static_car_route_no,
                    } => {
                        self.message = Some(format!(
                            "画布选线：车辆路径 {car_route_no} 新增静态路径 {static_car_route_no}（路段 {road_no}，位置 {location:.2} m），流量已平均分配"
                        ));
                    }
                }
                session.draft_dirty = true;
                session.push_undo(before);
                self.error = None;
                self.mark_persist_pending();
                Ok(outcome)
            }
            Err(err) => {
                session.restore(before);
                self.error = Some(err.clone());
                Err(err)
            }
        }
    }

    /// 外侧调整路段车道数（`delta` 为 +1 / −1，或面板直接给的绝对目标值）。
    /// 成功压入一步撤销；失败保留旧草稿并在 `error` 记录原因。
    pub fn change_lane_num(&mut self, road_no: i32, delta: i32) -> Result<(), String> {
        let current = self
            .session
            .as_ref()
            .map(|s| {
                s.model
                    .lanes()
                    .iter()
                    .filter(|lane| lane.road_no == road_no)
                    .count() as i32
            })
            .ok_or_else(|| "尚未打开路网".to_string())?;
        let target = current + delta;
        self.transact(
            |s| s.set_lane_num(road_no, target).map(|dropped| (current, target, dropped)),
            |(current, target, dropped)| {
                Some(if dropped.is_empty() {
                    format!("路段 {road_no} 车道数：{current} → {target}")
                } else {
                    format!(
                        "路段 {road_no} 车道数：{current} → {target}；同时删除 {} 条引用连接器",
                        dropped.len()
                    )
                })
            },
        )
        .map(|_| ())
    }

    /// 把单条命令的副作用并入当前 UI 帧的结果。
    fn merge_outcome(
        outcome: CommandOutcome,
        action: &mut Option<RoadEditorAction>,
        history_barrier: &mut bool,
        mutated: &mut bool,
    ) {
        if let Some(next) = outcome.action {
            *action = Some(next);
        }
        *history_barrier |= outcome.history_barrier;
        *mutated |= outcome.mutated;
    }

    /// 绘制面板；返回需由外层执行的动作。
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<RoadEditorAction> {
        let modal_open = self.save_preview.is_some() || self.pending_discard.is_some();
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
        let mut want_add_nmv = false;
        let mut recent_click: Option<PathBuf> = None;
        let mut nmv_action: Option<(usize, bool)> = None;
        let mut want_add_car_input = false;
        let mut car_input_action: Option<(usize, bool)> = None;
        let mut want_add_capture_point = false;
        let mut capture_point_action: Option<(usize, bool)> = None;
        let mut want_add_signal_timing = false;
        let mut signal_timing_action: Option<(usize, bool)> = None;
        let mut want_add_rsu = false;
        let mut want_update_rsu = false;
        let mut want_remove_rsu = false;
        let mut want_add_greenbelt = false;
        let mut greenbelt_action: Option<(usize, bool)> = None;
        let mut want_add_transect = false;
        let mut transect_action: Option<(usize, bool)> = None;
        let mut want_add_queue_counter = false;
        let mut queue_counter_action: Option<(usize, bool)> = None;
        let mut want_add_expected_speed = false;
        let mut expected_speed_action: Option<(usize, bool)> = None;
        let mut want_add_ped_area = false;
        let mut ped_area_action: Option<(usize, bool)> = None;
        let mut want_add_ped_input = false;
        let mut ped_input_action: Option<(usize, bool)> = None;
        let mut want_add_zebra = false;
        let mut zebra_action: Option<(usize, bool)> = None;
        let mut want_add_trunk_line = false;
        let mut want_update_trunk_line = false;
        let mut want_remove_trunk_line = false;
        let mut want_add_drone_route = false;
        let mut drone_route_action: Option<(usize, bool)> = None;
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
        let mut geometry_error: Option<String> = None;
        let can_undo = self.can_undo();
        let can_redo = self.can_redo();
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
            ui.add(egui::TextEdit::singleline(&mut self.save_as).desired_width(260.0));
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

        let before_ui = self.session.as_ref().map(EditorSession::snapshot);
        let mut mutated = false;
        let mut history_barrier = false;
        {
            let session = self.session.as_mut().expect("checked above");
            ui.separator();
            ui.label("路段（路由）");
            ui.small("路段宽度 = 该路段各车道宽度之和（保存时按车道同步）；车道数用「＋/－」外侧增减");
            ui.horizontal(|ui| {
                ui.checkbox(&mut session.lane_mode_inner, "内侧调整（laneNo 1 侧）");
                ui.small(if session.lane_mode_inner {
                    "＋/－ 在 laneNo 1 侧插入/删除，既有车道号与连接器车道号整体平移；该路段有 rd/ramp 引用时拒绝"
                } else {
                    "＋/－ 在尾部追加/裁减；裁减时删除引用被裁车道的普通连接器"
                });
            });
            egui::ScrollArea::vertical()
                .id_salt("road_editor_routes")
                .max_height(150.0)
                .show(ui, |ui| {
                    egui::Grid::new("road_editor_routes_grid")
                        .striped(true)
                        .show(ui, |ui| {
                            for h in ["路段号", "名称", "描述", "通行能力", "宽度", "等级", "车道数"] {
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
                                        mutated = true;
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
                    mutated = true;
                }
            }
            if let Some(i) = insert_after {
                session.insert_geometry_after(i);
                mutated = true;
            }
            if let Some(i) = remove_at {
                match session.remove_geometry_at(i) {
                    Ok(()) => mutated = true,
                    Err(e) => geometry_error = Some(e),
                }
            }

            ui.separator();
            ui.label("节点（x/y/z 元数据）");
            ui.small("只改 XML 坐标；不联动路段端点与连接器（原版节点徽标位置取路段端点平均）");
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
                                        mutated = true;
                                    }
                                }
                                ui.end_row();
                            }
                        });
                });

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
                                    mutated = true;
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
                        mutated = true;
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
                if ui.button("重建 shape/length").clicked() {
                    want_rebuild_connectors = true;
                }
            });

            ui.separator();
            ui.label("非机动车输入（NMV）");
            for (idx, row) in session.nmv.iter_mut().enumerate() {
                let mut remove = false;
                ui.horizontal(|ui| {
                    for (field_idx, (val, w)) in [
                        (&mut row.start_time, 40.0),
                        (&mut row.end_time, 40.0),
                        (&mut row.road_no, 32.0),
                        (&mut row.fino, 32.0),
                        (&mut row.fi_name, 90.0),
                        (&mut row.volume, 45.0),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if ui
                            .add(
                                egui::TextEdit::singleline(val)
                                    .id(egui::Id::unique(("road_editor_nmv", idx, field_idx)))
                                    .desired_width(w),
                            )
                            .changed()
                        {
                            draft_table_changed = true;
                        }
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
                for (field_idx, (val, w)) in [
                    (&mut session.new_nmv.start_time, 40.0),
                    (&mut session.new_nmv.end_time, 40.0),
                    (&mut session.new_nmv.road_no, 32.0),
                    (&mut session.new_nmv.fino, 32.0),
                    (&mut session.new_nmv.fi_name, 90.0),
                    (&mut session.new_nmv.volume, 45.0),
                ]
                .into_iter()
                .enumerate()
                {
                    if ui
                        .add(
                            egui::TextEdit::singleline(val)
                                .id(egui::Id::unique(("road_editor_nmv_new", field_idx)))
                                .desired_width(w),
                        )
                        .changed()
                    {
                        draft_table_changed = true;
                    }
                }
                if ui.button("新增").clicked() {
                    want_add_nmv = true;
                }
            });

            ui.separator();
            egui::CollapsingHeader::new("车辆输入（carInputs）")
                .id_salt("road_editor_car_inputs")
                .default_open(false)
                .show(ui, |ui| {
                    ui.small("字段：编号 cino / 名称 / 路段 / 节点 / 开始 / 结束 / 流量 / 大车% / 中型% / 小型%");
                    for (idx, row) in session.car_inputs.iter_mut().enumerate() {
                        let mut remove = false;
                        ui.horizontal(|ui| {
                            for (field_idx, (val, w)) in [
                                (&mut row.cino, 34.0),
                                (&mut row.ci_name, 80.0),
                                (&mut row.road_no, 30.0),
                                (&mut row.node_id, 30.0),
                                (&mut row.start_time, 40.0),
                                (&mut row.end_time, 40.0),
                                (&mut row.volume, 45.0),
                                (&mut row.big_car_ratio, 42.0),
                                (&mut row.mid_car_ratio, 42.0),
                                (&mut row.small_car_ratio, 42.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique((
                                                "road_editor_car_input",
                                                idx,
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
                                car_input_action = Some((idx, false));
                            }
                            if ui.button("删除").clicked() {
                                remove = true;
                            }
                        });
                        if remove {
                            car_input_action = Some((idx, true));
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.label("新增：");
                        let row = &mut session.new_car_input;
                        for (field_idx, (val, w)) in [
                            (&mut row.cino, 34.0),
                            (&mut row.ci_name, 80.0),
                            (&mut row.road_no, 30.0),
                            (&mut row.node_id, 30.0),
                            (&mut row.start_time, 40.0),
                            (&mut row.end_time, 40.0),
                            (&mut row.volume, 45.0),
                            (&mut row.big_car_ratio, 42.0),
                            (&mut row.mid_car_ratio, 42.0),
                            (&mut row.small_car_ratio, 42.0),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(val)
                                        .id(egui::Id::unique((
                                            "road_editor_car_input_new",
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
                            want_add_car_input = true;
                        }
                    });
                });

            egui::CollapsingHeader::new("数据采集点（dataCapturePoints）")
                .id_salt("road_editor_capture_points")
                .default_open(false)
                .show(ui, |ui| {
                    ui.small("字段：编号 dcNo / 名称 / 位置 / 节点 / 路段 / 车道");
                    for (idx, row) in session.capture_points.iter_mut().enumerate() {
                        let mut remove = false;
                        ui.horizontal(|ui| {
                            for (field_idx, (val, w)) in [
                                (&mut row.dc_no, 34.0),
                                (&mut row.dc_name, 110.0),
                                (&mut row.location, 55.0),
                                (&mut row.node_id, 34.0),
                                (&mut row.road_no, 34.0),
                                (&mut row.lane_no, 34.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique((
                                                "road_editor_capture",
                                                idx,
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
                                capture_point_action = Some((idx, false));
                            }
                            if ui.button("删除").clicked() {
                                remove = true;
                            }
                        });
                        if remove {
                            capture_point_action = Some((idx, true));
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.label("新增：");
                        let row = &mut session.new_capture_point;
                        for (field_idx, (val, w)) in [
                            (&mut row.dc_no, 34.0),
                            (&mut row.dc_name, 110.0),
                            (&mut row.location, 55.0),
                            (&mut row.node_id, 34.0),
                            (&mut row.road_no, 34.0),
                            (&mut row.lane_no, 34.0),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(val)
                                        .id(egui::Id::unique((
                                            "road_editor_capture_new",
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
                            want_add_capture_point = true;
                        }
                    });
                });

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

            egui::CollapsingHeader::new("绿化带（greenbelts）")
                .id_salt("road_editor_greenbelts")
                .default_open(false)
                .show(ui, |ui| {
                    ui.small("字段：编号 / 宽度 / 几何（[x,y,z;…]，至少 2 点；只改已知属性，未知 XML 保留）");
                    for (idx, row) in session.greenbelts.iter_mut().enumerate() {
                        let mut remove = false;
                        ui.horizontal_wrapped(|ui| {
                            for (field_idx, (val, w)) in [
                                (&mut row.num, 40.0),
                                (&mut row.width, 50.0),
                                (&mut row.geom, 280.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique((
                                                "road_editor_greenbelt",
                                                idx,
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
                                greenbelt_action = Some((idx, false));
                            }
                            if ui.button("删除").clicked() {
                                remove = true;
                            }
                        });
                        if remove {
                            greenbelt_action = Some((idx, true));
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("新增：");
                        let row = &mut session.new_greenbelt;
                        for (field_idx, (val, w)) in [
                            (&mut row.num, 40.0),
                            (&mut row.width, 50.0),
                            (&mut row.geom, 280.0),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(val)
                                        .id(egui::Id::unique((
                                            "road_editor_greenbelt_new",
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
                            want_add_greenbelt = true;
                        }
                    });
                });

            egui::CollapsingHeader::new("断面（transects）")
                .id_salt("road_editor_transects")
                .default_open(false)
                .show(ui, |ui| {
                    ui.small("字段：路段号 / 编号 / 名称 / 位置 / 坐标 / 段索引（只改已知属性，未知 XML 保留）");
                    for (idx, row) in session.transects.iter_mut().enumerate() {
                        let mut remove = false;
                        ui.horizontal_wrapped(|ui| {
                            for (field_idx, (val, w)) in [
                                (&mut row.road_no, 36.0),
                                (&mut row.transect_no, 36.0),
                                (&mut row.name, 90.0),
                                (&mut row.location, 50.0),
                                (&mut row.coordinates, 110.0),
                                (&mut row.section_index, 36.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique((
                                                "road_editor_transect",
                                                idx,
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
                                transect_action = Some((idx, false));
                            }
                            if ui.button("删除").clicked() {
                                remove = true;
                            }
                        });
                        if remove {
                            transect_action = Some((idx, true));
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("新增：");
                        let row = &mut session.new_transect;
                        for (field_idx, (val, w)) in [
                            (&mut row.road_no, 36.0),
                            (&mut row.transect_no, 36.0),
                            (&mut row.name, 90.0),
                            (&mut row.location, 50.0),
                            (&mut row.coordinates, 110.0),
                            (&mut row.section_index, 36.0),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(val)
                                        .id(egui::Id::unique((
                                            "road_editor_transect_new",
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
                            want_add_transect = true;
                        }
                    });
                });

            egui::CollapsingHeader::new("排队计数器（queueCounters）")
                .id_salt("road_editor_queue_counters")
                .default_open(false)
                .show(ui, |ui| {
                    ui.small("字段：ID / 路段号 / 编号 / 名称 / 位置 / 路口（只改已知属性，未知 XML 保留）");
                    for (idx, row) in session.queue_counters.iter_mut().enumerate() {
                        let mut remove = false;
                        ui.horizontal_wrapped(|ui| {
                            for (field_idx, (val, w)) in [
                                (&mut row.id, 36.0),
                                (&mut row.road_no, 36.0),
                                (&mut row.qc_no, 36.0),
                                (&mut row.name, 90.0),
                                (&mut row.location, 50.0),
                                (&mut row.node_id, 36.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique((
                                                "road_editor_queue_counter",
                                                idx,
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
                                queue_counter_action = Some((idx, false));
                            }
                            if ui.button("删除").clicked() {
                                remove = true;
                            }
                        });
                        if remove {
                            queue_counter_action = Some((idx, true));
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("新增：");
                        let row = &mut session.new_queue_counter;
                        for (field_idx, (val, w)) in [
                            (&mut row.id, 36.0),
                            (&mut row.road_no, 36.0),
                            (&mut row.qc_no, 36.0),
                            (&mut row.name, 90.0),
                            (&mut row.location, 50.0),
                            (&mut row.node_id, 36.0),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(val)
                                        .id(egui::Id::unique((
                                            "road_editor_queue_counter_new",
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
                            want_add_queue_counter = true;
                        }
                    });
                });

            egui::CollapsingHeader::new("期望速度（expectedSpeeds）")
                .id_salt("road_editor_expected_speeds")
                .default_open(false)
                .show(ui, |ui| {
                    ui.small("字段：ID / 起-止时间 / 路段 / 车道 / 编号 / 名称 / 位置 / 分布1-6 / 路口（只改已知属性，未知 XML 保留）");
                    let widths = [30.0, 34.0, 34.0, 30.0, 30.0, 30.0, 70.0, 40.0, 44.0, 44.0, 44.0, 44.0, 44.0, 44.0, 30.0];
                    for (idx, row) in session.expected_speeds.iter_mut().enumerate() {
                        let mut remove = false;
                        ui.horizontal_wrapped(|ui| {
                            let fields: [&mut String; 15] = [
                                &mut row.id,
                                &mut row.start_time,
                                &mut row.end_time,
                                &mut row.road_no,
                                &mut row.lane_no,
                                &mut row.es_no,
                                &mut row.name,
                                &mut row.location,
                                &mut row.d1,
                                &mut row.d2,
                                &mut row.d3,
                                &mut row.d4,
                                &mut row.d5,
                                &mut row.d6,
                                &mut row.node_id,
                            ];
                            for (field_idx, (val, w)) in fields.into_iter().zip(widths).enumerate() {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique((
                                                "road_editor_expected_speed",
                                                idx,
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
                                expected_speed_action = Some((idx, false));
                            }
                            if ui.button("删除").clicked() {
                                remove = true;
                            }
                        });
                        if remove {
                            expected_speed_action = Some((idx, true));
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("新增：");
                        let row = &mut session.new_expected_speed;
                        let fields: [&mut String; 15] = [
                            &mut row.id,
                            &mut row.start_time,
                            &mut row.end_time,
                            &mut row.road_no,
                            &mut row.lane_no,
                            &mut row.es_no,
                            &mut row.name,
                            &mut row.location,
                            &mut row.d1,
                            &mut row.d2,
                            &mut row.d3,
                            &mut row.d4,
                            &mut row.d5,
                            &mut row.d6,
                            &mut row.node_id,
                        ];
                        for (field_idx, (val, w)) in fields.into_iter().zip(widths).enumerate() {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(val)
                                        .id(egui::Id::unique((
                                            "road_editor_expected_speed_new",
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
                            want_add_expected_speed = true;
                        }
                    });
                });

            egui::CollapsingHeader::new("行人区（pedAreas）")
                .id_salt("road_editor_ped_areas")
                .default_open(false)
                .show(ui, |ui| {
                    ui.small("字段：编号 / 边长 / x / y（`<pedInfos>/<pedAreas>/<area>`，只改已知属性）");
                    for (idx, row) in session.ped_areas.iter_mut().enumerate() {
                        let mut remove = false;
                        ui.horizontal_wrapped(|ui| {
                            for (field_idx, (val, w)) in [
                                (&mut row.id, 40.0),
                                (&mut row.length, 60.0),
                                (&mut row.x, 70.0),
                                (&mut row.y, 70.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique((
                                                "road_editor_ped_area",
                                                idx,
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
                                ped_area_action = Some((idx, false));
                            }
                            if ui.button("删除").clicked() {
                                remove = true;
                            }
                        });
                        if remove {
                            ped_area_action = Some((idx, true));
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("新增：");
                        let row = &mut session.new_ped_area;
                        for (field_idx, (val, w)) in [
                            (&mut row.id, 40.0),
                            (&mut row.length, 60.0),
                            (&mut row.x, 70.0),
                            (&mut row.y, 70.0),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(val)
                                        .id(egui::Id::unique(("road_editor_ped_area_new", field_idx)))
                                        .desired_width(w),
                                )
                                .changed()
                            {
                                draft_table_changed = true;
                            }
                        }
                        if ui.button("新增").clicked() {
                            want_add_ped_area = true;
                        }
                    });
                });

            egui::CollapsingHeader::new("行人输入（pedInputs）")
                .id_salt("road_editor_ped_inputs")
                .default_open(false)
                .show(ui, |ui| {
                    ui.small("字段：行人区 / 路口 / 起始 / 结束 / 人次（`<pedInfos>/<pedInputs>/<pedInput>`）");
                    for (idx, row) in session.ped_inputs.iter_mut().enumerate() {
                        let mut remove = false;
                        ui.horizontal_wrapped(|ui| {
                            for (field_idx, (val, w)) in [
                                (&mut row.area_id, 40.0),
                                (&mut row.node_id, 40.0),
                                (&mut row.start_time, 50.0),
                                (&mut row.end_time, 50.0),
                                (&mut row.volume, 50.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique((
                                                "road_editor_ped_input",
                                                idx,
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
                                ped_input_action = Some((idx, false));
                            }
                            if ui.button("删除").clicked() {
                                remove = true;
                            }
                        });
                        if remove {
                            ped_input_action = Some((idx, true));
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("新增：");
                        let row = &mut session.new_ped_input;
                        for (field_idx, (val, w)) in [
                            (&mut row.area_id, 40.0),
                            (&mut row.node_id, 40.0),
                            (&mut row.start_time, 50.0),
                            (&mut row.end_time, 50.0),
                            (&mut row.volume, 50.0),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(val)
                                        .id(egui::Id::unique((
                                            "road_editor_ped_input_new",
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
                            want_add_ped_input = true;
                        }
                    });
                });

            egui::CollapsingHeader::new("斑马线（zebraCrossings）")
                .id_salt("road_editor_zebra_crossings")
                .default_open(false)
                .show(ui, |ui| {
                    ui.small("字段：编号 / 路口 / 路段 / 上行灯时长 / 下行灯时长 / 灯色 / 连接区域 / 区域1 / 区域2（空的可选属性写回移除）");
                    for (idx, row) in session.zebra_crossings.iter_mut().enumerate() {
                        let mut remove = false;
                        ui.horizontal_wrapped(|ui| {
                            for (field_idx, (val, w)) in [
                                (&mut row.id, 36.0),
                                (&mut row.node_id, 36.0),
                                (&mut row.road_no, 36.0),
                                (&mut row.upper, 90.0),
                                (&mut row.lower, 90.0),
                                (&mut row.light_color, 40.0),
                                (&mut row.connected_areas, 60.0),
                                (&mut row.area1_id, 36.0),
                                (&mut row.area2_id, 36.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique((
                                                "road_editor_zebra",
                                                idx,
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
                                zebra_action = Some((idx, false));
                            }
                            if ui.button("删除").clicked() {
                                remove = true;
                            }
                        });
                        if remove {
                            zebra_action = Some((idx, true));
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("新增：");
                        let row = &mut session.new_zebra;
                        for (field_idx, (val, w)) in [
                            (&mut row.id, 36.0),
                            (&mut row.node_id, 36.0),
                            (&mut row.road_no, 36.0),
                            (&mut row.upper, 90.0),
                            (&mut row.lower, 90.0),
                            (&mut row.light_color, 40.0),
                            (&mut row.connected_areas, 60.0),
                            (&mut row.area1_id, 36.0),
                            (&mut row.area2_id, 36.0),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(val)
                                        .id(egui::Id::unique(("road_editor_zebra_new", field_idx)))
                                        .desired_width(w),
                                )
                                .changed()
                            {
                                draft_table_changed = true;
                            }
                        }
                        if ui.button("新增").clicked() {
                            want_add_zebra = true;
                        }
                    });
                });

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

            egui::CollapsingHeader::new("无人机航线（droneRoutes）")
                .id_salt("road_editor_drone_routes")
                .default_open(false)
                .show(ui, |ui| {
                    ui.small("字段：开始 / 结束 / dno / 名称 / 起点坐标 / 终点坐标 / 速度 / 高度（只改已知属性，未知 XML 保留）");
                    for (idx, row) in session.drone_routes.iter_mut().enumerate() {
                        let mut remove = false;
                        ui.horizontal_wrapped(|ui| {
                            for (field_idx, (val, w)) in [
                                (&mut row.start_time, 40.0),
                                (&mut row.end_time, 40.0),
                                (&mut row.dno, 36.0),
                                (&mut row.d_name, 90.0),
                                (&mut row.start, 80.0),
                                (&mut row.end, 80.0),
                                (&mut row.speed, 50.0),
                                (&mut row.height, 50.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique((
                                                "road_editor_drone_route",
                                                idx,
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
                                drone_route_action = Some((idx, false));
                            }
                            if ui.button("删除").clicked() {
                                remove = true;
                            }
                        });
                        if remove {
                            drone_route_action = Some((idx, true));
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("新增：");
                        let row = &mut session.new_drone_route;
                        for (field_idx, (val, w)) in [
                            (&mut row.start_time, 40.0),
                            (&mut row.end_time, 40.0),
                            (&mut row.dno, 36.0),
                            (&mut row.d_name, 90.0),
                            (&mut row.start, 80.0),
                            (&mut row.end, 80.0),
                            (&mut row.speed, 50.0),
                            (&mut row.height, 50.0),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(val)
                                        .id(egui::Id::unique((
                                            "road_editor_drone_route_new",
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
                            want_add_drone_route = true;
                        }
                    });
                });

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
                    for (idx, row) in session.signal_timings.iter_mut().enumerate() {
                        let mut remove = false;
                        ui.horizontal_wrapped(|ui| {
                            for (field_idx, (val, w)) in [
                                (&mut row.node_id, 34.0),
                                (&mut row.phase_no, 34.0),
                                (&mut row.phase_name, 70.0),
                                (&mut row.phase_state, 60.0),
                                (&mut row.ped_phase_state, 50.0),
                                (&mut row.next_phase, 40.0),
                                (&mut row.phase_duration, 40.0),
                                (&mut row.offset, 40.0),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(val)
                                            .id(egui::Id::unique((
                                                "road_editor_signal_timing",
                                                idx,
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
                                signal_timing_action = Some((idx, false));
                            }
                            if ui.button("删除").clicked() {
                                remove = true;
                            }
                        });
                        if remove {
                            signal_timing_action = Some((idx, true));
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("新增：");
                        let row = &mut session.new_signal_timing;
                        for (field_idx, (val, w)) in [
                            (&mut row.node_id, 34.0),
                            (&mut row.phase_no, 34.0),
                            (&mut row.phase_name, 70.0),
                            (&mut row.phase_state, 60.0),
                            (&mut row.ped_phase_state, 50.0),
                            (&mut row.next_phase, 40.0),
                            (&mut row.phase_duration, 40.0),
                            (&mut row.offset, 40.0),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(val)
                                        .id(egui::Id::unique((
                                            "road_editor_signal_timing_new",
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
                            want_add_signal_timing = true;
                        }
                    });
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

        if draft_table_changed {
            if let Some(session) = self.session.as_mut() {
                session.draft_dirty = true;
            }
            mutated = true;
        }

        // 按钮动作在借用结束后统一经命令状态机执行。
        if let Some(e) = geometry_error {
            self.error = Some(e);
        }
        if want_undo {
            Self::merge_outcome(
                self.apply_command(EditorCommand::Undo),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_redo {
            Self::merge_outcome(
                self.apply_command(EditorCommand::Redo),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some((road_no, delta)) = lane_num_action {
            Self::merge_outcome(
                self.apply_command(EditorCommand::ChangeLaneNum { road_no, delta }),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some(index) = connector_select {
            let _ = self.apply_command(EditorCommand::SelectConnector(index));
        }
        if want_add_connector {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddConnector),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_remove_connector {
            Self::merge_outcome(
                self.apply_command(EditorCommand::RemoveConnector),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_rebuild_connectors {
            Self::merge_outcome(
                self.apply_command(EditorCommand::RebuildConnectors),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some(idx) = emergency_toggle {
            Self::merge_outcome(
                self.apply_command(EditorCommand::ToggleEmergency(idx)),
                &mut action,
                &mut history_barrier,
                &mut mutated,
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
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_nmv {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddNmv),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some((idx, remove)) = nmv_action {
            let command = if remove {
                EditorCommand::RemoveNmv(idx)
            } else {
                EditorCommand::UpdateNmv(idx)
            };
            Self::merge_outcome(
                self.apply_command(command),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_car_input {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddCarInput),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some((idx, remove)) = car_input_action {
            let command = if remove {
                EditorCommand::RemoveCarInput(idx)
            } else {
                EditorCommand::UpdateCarInput(idx)
            };
            Self::merge_outcome(
                self.apply_command(command),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_capture_point {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddCapturePoint),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some((idx, remove)) = capture_point_action {
            let command = if remove {
                EditorCommand::RemoveCapturePoint(idx)
            } else {
                EditorCommand::UpdateCapturePoint(idx)
            };
            Self::merge_outcome(
                self.apply_command(command),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_rsu {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddRsu),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_update_rsu {
            Self::merge_outcome(
                self.apply_command(EditorCommand::UpdateRsu),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_remove_rsu {
            Self::merge_outcome(
                self.apply_command(EditorCommand::RemoveRsu),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_greenbelt {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddGreenbelt),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some((idx, remove)) = greenbelt_action {
            let command = if remove {
                EditorCommand::RemoveGreenbelt(idx)
            } else {
                EditorCommand::UpdateGreenbelt(idx)
            };
            Self::merge_outcome(
                self.apply_command(command),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_transect {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddTransect),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some((idx, remove)) = transect_action {
            let command = if remove {
                EditorCommand::RemoveTransect(idx)
            } else {
                EditorCommand::UpdateTransect(idx)
            };
            Self::merge_outcome(
                self.apply_command(command),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_queue_counter {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddQueueCounter),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some((idx, remove)) = queue_counter_action {
            let command = if remove {
                EditorCommand::RemoveQueueCounter(idx)
            } else {
                EditorCommand::UpdateQueueCounter(idx)
            };
            Self::merge_outcome(
                self.apply_command(command),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_expected_speed {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddExpectedSpeed),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some((idx, remove)) = expected_speed_action {
            let command = if remove {
                EditorCommand::RemoveExpectedSpeed(idx)
            } else {
                EditorCommand::UpdateExpectedSpeed(idx)
            };
            Self::merge_outcome(
                self.apply_command(command),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_ped_area {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddPedArea),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some((idx, remove)) = ped_area_action {
            let command = if remove {
                EditorCommand::RemovePedArea(idx)
            } else {
                EditorCommand::UpdatePedArea(idx)
            };
            Self::merge_outcome(
                self.apply_command(command),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_ped_input {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddPedInput),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some((idx, remove)) = ped_input_action {
            let command = if remove {
                EditorCommand::RemovePedInput(idx)
            } else {
                EditorCommand::UpdatePedInput(idx)
            };
            Self::merge_outcome(
                self.apply_command(command),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_zebra {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddZebraCrossing),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some((idx, remove)) = zebra_action {
            let command = if remove {
                EditorCommand::RemoveZebraCrossing(idx)
            } else {
                EditorCommand::UpdateZebraCrossing(idx)
            };
            Self::merge_outcome(
                self.apply_command(command),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_trunk_line {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddTrunkLine),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_update_trunk_line {
            Self::merge_outcome(
                self.apply_command(EditorCommand::UpdateTrunkLine),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_remove_trunk_line {
            Self::merge_outcome(
                self.apply_command(EditorCommand::RemoveTrunkLine),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_drone_route {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddDroneRoute),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some((idx, remove)) = drone_route_action {
            let command = if remove {
                EditorCommand::RemoveDroneRoute(idx)
            } else {
                EditorCommand::UpdateDroneRoute(idx)
            };
            Self::merge_outcome(
                self.apply_command(command),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_signal_timing {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddSignalTiming),
                &mut action,
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some((idx, remove)) = signal_timing_action {
            let command = if remove {
                EditorCommand::RemoveSignalTiming(idx)
            } else {
                EditorCommand::UpdateSignalTiming(idx)
            };
            Self::merge_outcome(
                self.apply_command(command),
                &mut action,
                &mut history_barrier,
                &mut mutated,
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
                &mut history_barrier,
                &mut mutated,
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
                &mut history_barrier,
                &mut mutated,
            );
        }
        if want_add_car_route {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddCarRoute),
                &mut action,
                &mut history_barrier,
                &mut mutated,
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
                &mut history_barrier,
                &mut mutated,
            );
        }
        if let Some(parent) = want_add_static_car_route {
            Self::merge_outcome(
                self.apply_command(EditorCommand::AddStaticCarRoute(parent)),
                &mut action,
                &mut history_barrier,
                &mut mutated,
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
                &mut history_barrier,
                &mut mutated,
            );
        }

        // 保存前差异预览窗（模态意图：确认才写盘）。
        if let Some(preview) = self.save_preview.clone() {
            let (mut confirm, mut cancel) = (false, false);
            egui::Window::new("保存前差异对比").collapsible(false).resizable(false).show(ui.ctx(), |ui| {
                ui.label(if preview.save_as_target.is_some() { "另存为前确认以下差异：" } else { "保存前确认以下差异：" });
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
                    &mut history_barrier,
                    &mut mutated,
                );
            } else if cancel {
                self.save_preview = None;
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
                    &mut history_barrier,
                    &mut mutated,
                );
            } else if cancel {
                let _ = self.apply_command(EditorCommand::CancelDiscard);
            }
        }

        if mutated && !history_barrier {
            if let (Some(session), Some(before)) = (self.session.as_mut(), before_ui) {
                session.push_undo(before);
            }
            // 草稿表/复选框等帧末合并变更不经过 `apply_command` ⇒ 在这里补待写标记。
            self.mark_persist_pending();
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
    fn undo_redo_restores_geometry_drag_emergency_nmv_and_save_clears_history() {
        let p = temp_file_with("undo", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(!ed.can_undo() && !ed.undo());
        assert!(ed.move_geometry_point(1, 30.0, 40.0));
        assert_eq!(ed.session.as_ref().unwrap().routes[0].geom[1], RoutePoint { x: 30.0, y: 40.0, z: 0.0 });
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1);
        // 画布连续拖拽合并为一步撤销。
        ed.begin_geometry_drag();
        assert!(ed.move_geometry_point(1, 50.0, 0.0) && ed.move_geometry_point(1, 60.0, 0.0));
        ed.end_geometry_drag();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 2);
        // 应急切换与 NMV 新增：模拟 UI 帧末压快照。
        {
            let s = ed.session.as_mut().unwrap();
            let before = s.snapshot();
            s.lanes[1].emergency = true;
            assert_eq!(s.toggle_emergency(1).unwrap(), (1, 2, true));
            s.push_undo(before);
        }
        assert_eq!(ed.session.as_ref().unwrap().model.lanes()[0].input_right_line, "100.0,S,WHITE;");
        {
            let s = ed.session.as_mut().unwrap();
            s.new_nmv.fino = "3".into();
            let before = s.snapshot();
            s.add_nmv().unwrap();
            s.push_undo(before);
        }
        assert_eq!(ed.session.as_ref().unwrap().model.nmv_inputs().len(), 1);
        // 逐步撤销：NMV -> 应急 -> 拖拽 -> 首次移动。
        assert!(ed.undo());
        assert!(ed.session.as_ref().unwrap().model.nmv_inputs().is_empty());
        assert!(ed.undo());
        let s = ed.session.as_ref().unwrap();
        assert!(!s.lanes[1].emergency && s.model.lanes()[0].input_right_line.is_empty());
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().routes[0].geom[1].x, 30.0);
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().routes[0].geom[1].x, 100.0);
        assert!(!ed.can_undo());
        assert!(ed.redo() && ed.redo());
        assert_eq!(ed.session.as_ref().unwrap().routes[0].geom[1].x, 60.0);
        // 撤销后做新编辑：重做栈清空；保存成功：历史清空、基线刷新为无差异。
        assert!(ed.undo() && ed.move_geometry_point(1, 70.0, 0.0) && !ed.can_redo());
        assert_eq!(ed.save().unwrap(), p);
        assert!(!ed.can_undo() && !ed.can_redo() && ed.diff_lines().is_empty());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn diff_lines_reports_route_lane_geometry_emergency_and_nmv_changes() {
        let p = temp_file_with("diff", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(ed.diff_lines().is_empty());
        {
            let s = ed.session.as_mut().unwrap();
            s.routes[0].name = "B".into();
            s.lanes[0].speed = "30.0".into();
            s.lanes[2].emergency = true;
            s.toggle_emergency(2).unwrap();
            s.new_nmv.fino = "9".into();
            s.add_nmv().unwrap();
        }
        assert!(ed.move_geometry_point(1, 30.0, 40.0));
        let lines = ed.diff_lines();
        let joined = lines.join("\n");
        assert!(lines.iter().any(|l| l.contains("路段 1 名称") && l.contains("\"A\" → \"B\"")), "{joined}");
        assert!(lines.iter().any(|l| l.contains("车道 1/1 限速") && l.contains("\"20\" → \"30.0\"")), "{joined}");
        assert!(lines.iter().any(|l| l.contains("车道 1/3 应急: 否 → 是")), "{joined}");
        assert!(lines.iter().any(|l| l.contains("inputLeftLine")), "{joined}");
        assert!(lines.iter().any(|l| l.contains("非机动车输入 新增 #1") && l.contains("编号9")), "{joined}");
        assert!(lines.iter().any(|l| l.contains("路段 1 几何") && l.contains("100.00 m") && l.contains("50.00 m")), "{joined}");
        // 保存确认成功后基线刷新，差异清空。
        ed.save().unwrap();
        assert!(ed.diff_lines().is_empty());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn recent_files_dedupes_newest_first_caps_and_tracks_save_as() {
        let paths: Vec<PathBuf> = (0..10).map(|i| temp_file_with(&format!("recent{i}"), &mini_xml())).collect();
        let mut ed = RoadEditor::default();
        for p in &paths { ed.open_path(p).unwrap(); }
        assert_eq!(ed.recent_files().len(), 8);
        assert_eq!(ed.recent_files()[0], paths[9].display().to_string());
        assert_eq!(ed.recent_files()[7], paths[2].display().to_string());
        ed.open_path(&paths[5]).unwrap();
        assert_eq!(ed.recent_files()[0], paths[5].display().to_string());
        assert_eq!(ed.recent_files()[1], paths[9].display().to_string());
        assert_eq!(ed.recent_files().len(), 8);
        let target = temp_file("recent_save_as");
        let out = ed.save_as_to(target.to_str().unwrap()).unwrap();
        assert_eq!(ed.recent_files()[0], out.display().to_string());
        for p in &paths { let _ = std::fs::remove_file(p); }
        let _ = std::fs::remove_file(&target);
    }

    #[test]
    fn dirty_reload_and_open_recent_require_confirmation() {
        let p = temp_file("guard");
        let other = temp_file_with("guard_other", &mini_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_mut().unwrap();
            s.routes[0].name = "dirty".into();
            s.draft_dirty = true;
        }
        assert!(ed.dirty());
        assert!(!ed.request_reload());
        assert_eq!(ed.session.as_ref().unwrap().routes[0].name, "dirty");
        assert_eq!(ed.pending_discard, Some(DiscardAction::Reload));
        ed.cancel_discard();
        assert!(ed.pending_discard.is_none());
        assert_eq!(ed.session.as_ref().unwrap().routes[0].name, "dirty");
        assert!(ed.request_open_recent(other.clone()).is_none());
        assert_eq!(ed.pending_discard, Some(DiscardAction::Open(other.clone())));
        assert_eq!(ed.session.as_ref().unwrap().path, p);
        assert!(ed.confirm_discard());
        assert_eq!(ed.session.as_ref().unwrap().path, other);
        assert!(!ed.dirty());
        assert_eq!(ed.session.as_ref().unwrap().routes[0].name, "A");
        // 干净状态重新载入直接成功。
        assert!(ed.request_reload());
        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_file(other);
    }

    #[test]
    fn keyboard_shortcuts_drive_undo_redo_and_save_preview_headlessly() {
        let p = temp_file_with("shortcut", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(ed.move_geometry_point(1, 30.0, 40.0));
        let ctx = egui::Context::default();
        let run_shortcut = |ctx: &egui::Context, ed: &mut RoadEditor, key: egui::Key, modifiers: egui::Modifiers| {
            let mut raw = egui::RawInput::default();
            raw.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0)));
            raw.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
            let mut action = None;
            let _ = crate::run_ui_headless(&ctx, raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    if let Some(a) = ed.ui(ui) { action = Some(a); }
                });
            });
            action
        };
        // Ctrl+Z 撤销几何移动并发出应急同步动作；Ctrl+Y 重做。
        let action = run_shortcut(&ctx, &mut ed, egui::Key::Z, egui::Modifiers::COMMAND);
        assert_eq!(ed.session.as_ref().unwrap().routes[0].geom[1].x, 100.0);
        match action {
            Some(RoadEditorAction::SyncLaneEmergency(states)) => assert_eq!(states.len(), 3, "states={states:?}"),
            other => panic!("unexpected action: {other:?}"),
        }
        let _ = run_shortcut(&ctx, &mut ed, egui::Key::Y, egui::Modifiers::COMMAND);
        assert_eq!(ed.session.as_ref().unwrap().routes[0].geom[1].x, 30.0);
        // Ctrl+S 只打开差异预览，不直接写盘。
        let _ = run_shortcut(&ctx, &mut ed, egui::Key::S, egui::Modifiers::COMMAND);
        assert!(ed.save_preview.as_ref().expect("preview should open").lines.iter().any(|l| l.contains("路段 1 几何")));
        assert_eq!(NetworkEditModel::from_file(&p).unwrap().routes()[0].geom[1].x, 100.0, "Ctrl+S must not write before confirmation");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn lane_num_buttons_update_draft_undo_redo_and_diff() {
        let p = temp_file_with("lanenum", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert_eq!(ed.session.as_ref().unwrap().routes[0].lane_num, "3");
        ed.change_lane_num(1, 1).unwrap();
        let s = ed.session.as_ref().unwrap();
        assert_eq!(s.routes[0].lane_num, "4");
        assert_eq!(s.lanes.iter().filter(|l| l.road_no == 1).count(), 4);
        assert_eq!(s.routes[0].width, "14");
        assert!(ed.dirty());
        let lines = ed.diff_lines();
        assert!(
            lines.iter().any(|l| l.contains("路段 1 车道数") && l.contains("\"3\" → \"4\"")),
            "{lines:?}"
        );
        assert!(lines.iter().any(|l| l.contains("车道 1/4: 新增")), "{lines:?}");
        // 脏状态：重新载入被拦截。
        assert!(!ed.request_reload());
        ed.cancel_discard();
        // 撤销/重做恢复车道与车道数。
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().routes[0].lane_num, "3");
        assert_eq!(ed.session.as_ref().unwrap().lanes.len(), 3);
        assert!(ed.redo());
        assert_eq!(ed.session.as_ref().unwrap().routes[0].lane_num, "4");
        // 保存并回读：车道数、宽度和、默认车道属性落盘。
        ed.save().unwrap();
        let model = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(model.routes()[0].lane_num, 4);
        assert!((model.routes()[0].width - 14.0).abs() < 1e-9);
        assert_eq!(model.lanes().len(), 4);
        assert!((model.lanes()[3].width - 3.5).abs() < 1e-9);
        assert!(ed.diff_lines().is_empty());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn lane_num_decrease_reports_deletion_and_blocks_on_connector_reference() {
        let p = temp_file_with("lanenum_del", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.change_lane_num(1, -1).unwrap();
        let lines = ed.diff_lines();
        assert!(
            lines.iter().any(|l| l.contains("路段 1 车道数") && l.contains("\"3\" → \"2\"")),
            "{lines:?}"
        );
        assert!(lines.iter().any(|l| l.contains("车道 1/3: 删除")), "{lines:?}");
        assert!(ed.undo());
        let _ = std::fs::remove_file(p);

        // 尾部车道仍被普通 connector 引用：按 T-911D 语义删除该连接器并裁减。
        let xml = multi_lane_xml().replace(
            "<lanes>",
            "<connectors><connector nodeId=\"2\" fromEdge=\"1\" fromLane=\"3\" toEdge=\"2\" toLane=\"1\" length=\"1.0\" speed=\"30.0\" linkIndex=\"1\" shape=\"[0,0][0,0][0,0][0,0]\"/></connectors><lanes>",
        );
        let p2 = temp_file_with("lanenum_block", &xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p2).unwrap();
        assert_eq!(ed.session.as_ref().unwrap().model.connectors().len(), 1);
        ed.change_lane_num(1, -1).expect("普通连接器引用时删除连接器并裁减");
        let s = ed.session.as_ref().unwrap();
        assert_eq!(s.routes[0].lane_num, "2");
        assert_eq!(s.lanes.len(), 2);
        assert!(s.model.connectors().is_empty(), "引用被裁车道的普通连接器已删除");
        let lines = ed.diff_lines();
        assert!(lines.iter().any(|l| l.contains("连接器 删除")), "{lines:?}");
        assert!(ed.undo(), "整次裁减可撤销");
        let s = ed.session.as_ref().unwrap();
        assert_eq!(s.routes[0].lane_num, "3");
        assert_eq!(s.model.connectors().len(), 1, "撤销恢复被删连接器");
        let _ = std::fs::remove_file(p2);

        // rdConnector 引用被裁车道：仍阻断且草稿不变。
        let xml = multi_lane_xml().replace(
            "<lanes>",
            "<rdConnectors><rdConnector nodeId=\"2\" fromEdge=\"1\" fromLane=\"3\" toEdge=\"2\" toLane=\"1\" length=\"1.0\" speed=\"30.0\" linkIndex=\"1\" shape=\"[0,0][0,0][0,0][0,0]\"/></rdConnectors><lanes>",
        );
        let p3 = temp_file_with("lanenum_rd", &xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p3).unwrap();
        let err = ed.change_lane_num(1, -1).unwrap_err();
        assert!(err.contains("rdConnector"), "{err}");
        let s = ed.session.as_ref().unwrap();
        assert_eq!(s.routes[0].lane_num, "3");
        assert_eq!(s.lanes.len(), 3);
        assert!(ed.diff_lines().is_empty());
        let _ = std::fs::remove_file(p3);
    }

    #[test]
    fn node_table_edits_coords_with_undo_redo_diff_and_save() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><nodes><node num="1" tl="0" x="0.0" y="0.0" z="0.0" nodeName="N1"/><node num="2" tl="1" x="10.0" y="10.0" z="0.0" nodeName="N2"/></nodes><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="2" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p = temp_file_with("nodes", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_mut().unwrap();
            assert_eq!(s.nodes.len(), 2);
            assert_eq!(s.nodes[0].num, 1);
            assert_eq!(s.nodes[0].x, "0");
            s.nodes[0].x = "12.5".into();
            s.nodes[0].y = "-7.25".into();
            s.draft_dirty = true;
        }
        assert!(ed.dirty());
        let lines = ed.diff_lines();
        assert!(
            lines.iter().any(|l| l.contains("节点 1 x: 0 → 12.5")),
            "{lines:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("节点 1 y: 0 → -7.25")),
            "{lines:?}"
        );
        // 保存并回读：坐标落盘、主库可解析、未编辑节点与未知属性不变。
        ed.save().unwrap();
        let model = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(model.nodes()[0].x, 12.5);
        assert_eq!(model.nodes()[0].y, -7.25);
        assert_eq!(model.nodes()[1].x, 10.0);
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.contains("nodeName=\"N1\""), "{raw}");
        assert!(raw.contains("nodeName=\"N2\""), "{raw}");
        assert!(ed.diff_lines().is_empty());
        // 非数值输入阻断保存且不写盘。
        let before = std::fs::read(&p).unwrap();
        ed.session.as_mut().unwrap().nodes[1].z = "oops".into();
        assert!(ed.save().is_err());
        assert_eq!(std::fs::read(&p).unwrap(), before);
        assert!(ed.error.as_deref().unwrap().contains("不是数字"));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn node_edit_undo_redo_restores_coords() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><nodes><node num="1" tl="0" x="0.0" y="0.0" z="0.0"/></nodes><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p = temp_file_with("nodes_undo", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_mut().unwrap();
            let before = s.snapshot();
            s.nodes[0].x = "5".into();
            s.draft_dirty = true;
            s.push_undo(before);
        }
        assert_eq!(ed.session.as_ref().unwrap().nodes[0].x, "5");
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().nodes[0].x, "0");
        assert!(ed.redo());
        assert_eq!(ed.session.as_ref().unwrap().nodes[0].x, "5");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn connector_panel_add_remove_rebuild_with_undo_diff_and_save() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" laneNum="2" width="7.0" upNodeId="0" downNodeId="1" geom="[2612.13,1981.81,0;2821.36,1980.78,0]"/><route roadNo="2" laneNum="3" width="10.5" upNodeId="1" downNodeId="2" geom="[2841.68,1982.57,0;2954.22,1982.50,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" width="3.5" speed="30.0"/><lane roadsegId="1" laneNo="2" width="3.5" speed="30.0"/><lane roadsegId="2" laneNo="1" width="3.5" speed="30.0"/><lane roadsegId="2" laneNo="2" width="3.5" speed="30.0"/><lane roadsegId="2" laneNo="3" width="3.5" speed="30.0"/></lanes><connectors><connector nodeId="1" fromEdge="1" fromLane="1" toEdge="2" toLane="1" length="20.33" speed="30.0" linkIndex="2" shape="[2821.343,1977.28][2821.36,1980.78][2841.677,1977.32][2841.679,1980.82]"/></connectors></root>"#;
        let p = temp_file_with("conn_panel", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert_eq!(ed.session.as_ref().unwrap().model.connectors().len(), 1);

        // 新增：1:2 → 2:2，linkIndex = 同节点最大(2)+1 = 3。
        {
            let s = ed.session.as_mut().unwrap();
            s.new_connector = ["1".into(), "2".into(), "2".into(), "2".into()];
            let before = s.snapshot();
            s.add_connector().expect("新增连接器");
            s.push_undo(before);
        }
        let added = ed.session.as_ref().unwrap().model.connectors()[1].clone();
        assert_eq!((added.from_edge, added.from_lane), (1, 2));
        assert_eq!(added.link_index, 3, "同节点最大 +1");
        let lines = ed.diff_lines();
        assert!(lines.iter().any(|l| l.contains("连接器 新增 1:2 → 2:2")), "{lines:?}");
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().model.connectors().len(), 1);
        assert!(ed.redo());
        assert_eq!(ed.session.as_ref().unwrap().model.connectors().len(), 2);

        // 非法新增（跨节点 2:1 → 1:1）：报错、草稿不变。
        {
            let s = ed.session.as_mut().unwrap();
            s.new_connector = ["2".into(), "1".into(), "1".into(), "1".into()];
            assert!(s.add_connector().is_err());
        }
        assert_eq!(ed.session.as_ref().unwrap().model.connectors().len(), 2);

        // 重建：形状/长度重算后与草稿一致（差异里只剩「新增」那一行）。
        {
            let s = ed.session.as_mut().unwrap();
            s.rebuild_connectors().expect("重建");
        }
        let lines = ed.diff_lines();
        assert_eq!(lines.len(), 1, "重建不应产生额外差异: {lines:?}");
        assert!(lines[0].contains("连接器 新增 1:2 → 2:2"), "{lines:?}");

        // 删除选中（先选中第 2 条），linkIndex 重排。
        {
            let s = ed.session.as_mut().unwrap();
            s.selected_connector = Some(1);
            let before = s.snapshot();
            s.remove_selected_connector().expect("删除选中");
            s.push_undo(before);
        }
        let left = ed.session.as_ref().unwrap().model.connectors().to_vec();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].link_index, 1, "同节点 linkIndex 重排为 1..n");

        // 保存并回读。
        ed.save().expect("保存连接器草稿");
        let model = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(model.connectors().len(), 1);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn inner_lane_mode_buttons_shift_connector_lanes_and_undo() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" laneNum="2" width="7.0" upNodeId="0" downNodeId="1" geom="[2612.13,1981.81,0;2821.36,1980.78,0]"/><route roadNo="2" laneNum="3" width="10.5" upNodeId="1" downNodeId="2" geom="[2841.68,1982.57,0;2954.22,1982.50,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" width="3.5" speed="30.0"/><lane roadsegId="1" laneNo="2" width="3.5" speed="30.0"/><lane roadsegId="2" laneNo="1" width="3.5" speed="30.0"/><lane roadsegId="2" laneNo="2" width="3.5" speed="30.0"/><lane roadsegId="2" laneNo="3" width="3.5" speed="30.0" inputLeftLine="100.0,S,WHITE;"/></lanes><connectors><connector nodeId="1" fromEdge="1" fromLane="1" toEdge="2" toLane="1" length="20.33" speed="30.0" linkIndex="2" shape="[2821.343,1977.28][2821.36,1980.78][2841.677,1977.32][2841.679,1980.82]"/><connector nodeId="1" fromEdge="1" fromLane="2" toEdge="2" toLane="2" length="20.32" speed="30.0" linkIndex="3" shape="[2821.36,1980.78][2821.377,1984.28][2841.679,1980.82][2841.681,1984.32]"/></connectors></root>"#;
        let p = temp_file_with("lane_inner", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.session.as_mut().unwrap().lane_mode_inner = true;

        // 内侧增：2 号路段 3 → 4，连接器 toLane 全部 +1。
        ed.change_lane_num(2, 1).expect("内侧增");
        let s = ed.session.as_ref().unwrap();
        assert_eq!(s.routes[1].lane_num, "4");
        assert_eq!(s.routes[1].width, "14");
        let to_lanes: Vec<(i32, i32)> = s
            .model
            .connectors()
            .iter()
            .map(|c| (c.from_lane, c.to_lane))
            .collect();
        assert_eq!(to_lanes, vec![(1, 2), (2, 3)], "toLane 全部 +1");
        let lines = ed.diff_lines();
        assert!(lines.iter().any(|l| l.contains("路段 2 车道数")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("车道 2/4: 新增")), "{lines:?}");

        // 内侧减：4 → 3，删除 laneNo 1（含原 1 号车道内容），其余平移 -1。
        ed.change_lane_num(2, -1).expect("内侧减");
        let s = ed.session.as_ref().unwrap();
        assert_eq!(s.routes[1].lane_num, "3");
        assert_eq!(
            s.model
                .lanes()
                .iter()
                .find(|l| l.road_no == 2 && l.lane_no == 3)
                .unwrap()
                .input_left_line,
            "100.0,S,WHITE;",
            "原 3 号车道（带实线）经 +1/-1 平移后回到 3"
        );
        let to_lanes: Vec<i32> = s.model.connectors().iter().map(|c| c.to_lane).collect();
        assert_eq!(to_lanes, vec![1, 2], "toLane 全部 -1");

        // 撤销回到内侧增后的状态，再撤销回到初始。
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().routes[1].lane_num, "4");
        assert!(ed.undo());
        let s = ed.session.as_ref().unwrap();
        assert_eq!(s.routes[1].lane_num, "3");
        let to_lanes: Vec<i32> = s.model.connectors().iter().map(|c| c.to_lane).collect();
        assert_eq!(to_lanes, vec![1, 2], "撤销恢复连接器车道号");

        // 保存并回读。
        ed.save().expect("保存内侧调整");
        assert_eq!(
            NetworkEditModel::from_file(&p).unwrap().routes()[1].lane_num,
            3
        );
        let _ = std::fs::remove_file(p);
    }

    /// TD-238：NMV / 车辆输入 / 采集点 / 信号配时四张表的**未应用草稿**编辑必须标 `draft_dirty`
    /// 并触发关闭确认（与车辆路径表同一守卫）。
    ///
    /// 用显式 egui id 聚焦各表首个输入框并发送 `Event::Text`，验证 `.changed()` 路径本身。
    #[test]
    fn table_draft_edits_mark_dirty_and_guard_close() {
        let p = temp_file("table_draft_dirty");
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        for cmd in [
            EditorCommand::AddNmv,
            EditorCommand::AddCarInput,
            EditorCommand::AddCapturePoint,
            EditorCommand::AddSignalTiming,
            EditorCommand::AddRsu,
            EditorCommand::AddGreenbelt,
            EditorCommand::AddTransect,
            EditorCommand::AddQueueCounter,
            EditorCommand::AddExpectedSpeed,
            EditorCommand::AddPedArea,
            EditorCommand::AddPedInput,
            EditorCommand::AddZebraCrossing,
            EditorCommand::AddTrunkLine,
            EditorCommand::AddDroneRoute,
        ] {
            assert!(ed.apply_command(cmd).mutated, "新增应成功: {:?}", ed.error);
        }
        ed.save().expect("保存新增后的表");
        assert!(!ed.dirty(), "保存后必须干净");

        let ctx = egui::Context::default();
        // 测试环境无窗口：让折叠区内容始终可见（`CollapsingState::openness` 直接返回 1.0），
        // 否则默认折叠的车辆输入/采集点/信号配时表不创建输入框。
        ctx.memory_mut(|m| m.set_everything_is_visible(true));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 6000.0));

        let cases = [
            (egui::Id::unique(("road_editor_nmv", 0usize, 0usize)), "NMV"),
            (egui::Id::unique(("road_editor_nmv_new", 0usize)), "NMV 新增行"),
            (egui::Id::unique(("road_editor_car_input", 0usize, 0usize)), "车辆输入"),
            (egui::Id::unique(("road_editor_car_input_new", 0usize)), "车辆输入新增行"),
            (egui::Id::unique(("road_editor_capture", 0usize, 0usize)), "采集点"),
            (egui::Id::unique(("road_editor_capture_new", 0usize)), "采集点新增行"),
            (egui::Id::unique(("road_editor_signal_timing", 0usize, 0usize)), "信号配时"),
            (egui::Id::unique(("road_editor_signal_timing_new", 0usize)), "信号配时新增行"),
            (egui::Id::unique(("road_editor_rsu", 0usize, 0usize)), "RSU"),
            (egui::Id::unique(("road_editor_greenbelt", 0usize, 0usize)), "绿化带"),
            (egui::Id::unique(("road_editor_transect", 0usize, 0usize)), "断面"),
            (egui::Id::unique(("road_editor_queue_counter", 0usize, 0usize)), "排队计数器"),
            (egui::Id::unique(("road_editor_expected_speed", 0usize, 0usize)), "期望速度"),
            (egui::Id::unique(("road_editor_ped_area", 0usize, 0usize)), "行人区"),
            (egui::Id::unique(("road_editor_ped_input", 0usize, 0usize)), "行人输入"),
            (egui::Id::unique(("road_editor_ped_input_new", 0usize)), "行人输入新增表单"),
            (egui::Id::unique(("road_editor_zebra", 0usize, 0usize)), "斑马线"),
            (egui::Id::unique(("road_editor_trunk_line_new", 0usize)), "干线新增表单"),
            (egui::Id::unique(("road_editor_trunk_line", 0usize, 0usize)), "干线"),
            (egui::Id::unique(("road_editor_drone_route", 0usize, 0usize)), "无人机航线"),
            (egui::Id::unique(("road_editor_drone_route_new", 0usize)), "无人机航线新增表单"),
        ];
        for (id, label) in cases {
            // 干线两条用例互斥：既有行要 `session.trunk_line` 为 `Some`，新增表单要它为 `None`
            // （只有 `else` 分支渲染 `("road_editor_trunk_line_new", field_idx)`）。
            // `mini_xml()` 不含 `<trunkLine>`，但「新增应成功」循环已 `AddTrunkLine`，
            // 故新增表单用例先把干线删掉再保存（基线随之干净），否则该 Id 所在 `.changed()`
            // 分支不可达。每轮都经命令 + 保存摆状态，保持「编辑前干净、撤销栈为空」的前置。
            let want_absent = id == egui::Id::unique(("road_editor_trunk_line_new", 0usize));
            let has_trunk = ed.session.as_ref().unwrap().trunk_line.is_some();
            if want_absent && has_trunk {
                assert!(
                    ed.apply_command(EditorCommand::RemoveTrunkLine).mutated,
                    "{label}: 删除干线应成功: {:?}",
                    ed.error
                );
                ed.save().expect("保存删除干线后的表");
                assert!(
                    ed.session.as_ref().unwrap().trunk_line.is_none(),
                    "{label}: 删除后应无 trunkLine（新增表单才渲染）"
                );
            } else if !want_absent && !has_trunk {
                assert!(
                    ed.apply_command(EditorCommand::AddTrunkLine).mutated,
                    "{label}: 新增干线应成功: {:?}",
                    ed.error
                );
                ed.save().expect("保存新增干线后的表");
            }
            assert!(!ed.dirty(), "{label}: 编辑前应干净");
            assert!(
                ed.session.as_ref().unwrap().undo_stack.is_empty(),
                "{label}: 编辑前撤销栈应为空"
            );
            assert!(
                ed.request_close(EditorCloseIntent::HidePanel),
                "{label}: 干净时关闭应直接放行"
            );
            // 第 1 帧：渲染并聚焦目标输入框。
            let mut raw = egui::RawInput::default();
            raw.screen_rect = Some(screen);
            let _ = crate::run_ui_headless(&ctx, raw, |ui| {
                ctx.memory_mut(|m| m.request_focus(id));
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = ed.ui(ui);
                });
            });
            // 第 2 帧：发送文本输入（`.changed()` 触发标脏）。
            let mut raw = egui::RawInput::default();
            raw.screen_rect = Some(screen);
            raw.events.push(egui::Event::Text("7".to_string()));
            let _ = crate::run_ui_headless(&ctx, raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = ed.ui(ui);
                });
            });
            assert!(ed.dirty(), "{label}: 草稿输入后必须标脏");
            assert!(
                !ed.session.as_ref().unwrap().undo_stack.is_empty(),
                "{label}: 帧末应压入撤销快照"
            );
            assert!(
                !ed.request_close(EditorCloseIntent::HidePanel),
                "{label}: 脏草稿关闭必须要求确认"
            );
            assert!(ed.close_intent().is_some(), "{label}: 关闭意图已记录");
            // 撤销/重做：撤销回到干净、重做恢复脏。
            assert!(ed.undo(), "{label}: 撤销应成功");
            assert!(!ed.dirty(), "{label}: 撤销后应干净");
            assert!(ed.redo(), "{label}: 重做应成功");
            assert!(ed.dirty(), "{label}: 重做后应恢复脏");
            // Cancel：清意图但保留草稿与脏标记。
            assert!(
                ed.resolve_close(EditorCloseChoice::Cancel).is_none(),
                "{label}: 取消不应关闭"
            );
            assert!(ed.close_intent().is_none(), "{label}: 取消后意图清空");
            assert!(ed.dirty(), "{label}: 取消后草稿仍脏");
            // 再次请求关闭并放弃：重载回磁盘版本并清脏。
            assert!(!ed.request_close(EditorCloseIntent::HidePanel), "{label}: 仍脏需确认");
            assert!(
                matches!(
                    ed.resolve_close(EditorCloseChoice::Discard),
                    Some(EditorCloseOutcome::HidePanel { .. })
                ),
                "{label}: 放弃修改应返回 HidePanel"
            );
            assert!(!ed.dirty(), "{label}: 放弃后应干净");
        }

        // 新增表单草稿的撤销/重做必须恢复表单文本（EditorSnapshot 含 `new_*`）：
        // 否则撤销只回退 `draft_dirty` 而 `new_nmv` 文本仍留着改动。
        let before = ed.session.as_ref().unwrap().new_nmv.start_time.clone();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            ctx.memory_mut(|m| m.request_focus(egui::Id::unique(("road_editor_nmv_new", 0usize))));
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        raw.events.push(egui::Event::Text("9".to_string()));
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let typed = ed.session.as_ref().unwrap().new_nmv.start_time.clone();
        assert_ne!(typed, before, "新增表单草稿文本应被输入改变");
        assert!(ed.undo());
        assert_eq!(
            ed.session.as_ref().unwrap().new_nmv.start_time,
            before,
            "撤销必须恢复新增表单草稿文本"
        );
        assert!(ed.redo());
        assert_eq!(
            ed.session.as_ref().unwrap().new_nmv.start_time,
            typed,
            "重做必须恢复新增表单草稿文本"
        );
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn rsu_table_edits_with_undo_diff_and_save() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes><rsus><rsu roadNo="1" rsuNo="1" rsuName="RSU_1" location="[10,20]" radius="200" status="true" height="10.0"/></rsus></root>"#;
        let p = temp_file_with("rsu_edit", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(ed.session.as_ref().unwrap().rsu.is_some(), "打开时读入主 RSU");
        // 修改草稿 → 应用
        {
            let s = ed.session.as_mut().unwrap();
            let row = s.rsu.as_mut().unwrap();
            row.name = "RSU_改".into();
            row.x = "11.5".into();
            row.y = "-2".into();
            row.radius = "150".into();
            row.enabled = false;
            s.draft_dirty = true;
        }
        let before = ed.session.as_ref().unwrap().snapshot();
        let out = ed.apply_command(EditorCommand::UpdateRsu);
        assert!(out.mutated, "{:?}", ed.error);
        assert!(ed.error.is_none());
        ed.session.as_mut().unwrap().push_undo(before);
        let lines = ed.diff_lines();
        assert!(lines.iter().any(|l| l.contains("RSU 修改")), "{lines:?}");
        // 撤销/重做
        assert!(ed.undo());
        assert_eq!(
            ed.session.as_ref().unwrap().model.rsu().unwrap().name,
            "RSU_1"
        );
        assert!(ed.redo());
        assert_eq!(
            ed.session.as_ref().unwrap().model.rsu().unwrap().name,
            "RSU_改"
        );
        // 保存并回读：未知属性 height 保留
        ed.save().unwrap();
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.contains("rsuName=\"RSU_改\""), "{raw}");
        assert!(raw.contains("height=\"10.0\""), "{raw}");
        let model = NetworkEditModel::from_file(&p).unwrap();
        let rsu = model.rsu().unwrap();
        assert_eq!((rsu.x, rsu.y), (11.5, -2.0));
        assert!(!rsu.enabled);
        // 删除 → diff → 撤销
        let before_remove = ed.session.as_ref().unwrap().snapshot();
        let out = ed.apply_command(EditorCommand::RemoveRsu);
        assert!(out.mutated);
        ed.session.as_mut().unwrap().push_undo(before_remove);
        assert!(ed.session.as_ref().unwrap().model.rsu().is_none());
        assert!(ed.diff_lines().iter().any(|l| l.contains("RSU 删除")));
        assert!(ed.undo());
        assert!(ed.session.as_ref().unwrap().model.rsu().is_some());
        let _ = std::fs::remove_file(p);

        // 无 RSU 的路网：新增表单 → 新增 → diff → 重复新增拒绝 → 撤销
        let xml2 = xml.replace(
            "<rsus><rsu roadNo=\"1\" rsuNo=\"1\" rsuName=\"RSU_1\" location=\"[10,20]\" radius=\"200\" status=\"true\" height=\"10.0\"/></rsus>",
            "",
        );
        let p2 = temp_file_with("rsu_add", &xml2);
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        assert!(ed2.session.as_ref().unwrap().rsu.is_none());
        {
            let s = ed2.session.as_mut().unwrap();
            s.new_rsu.name = "RSU_新".into();
            s.new_rsu.x = "3".into();
            s.new_rsu.y = "4".into();
        }
        let before_add = ed2.session.as_ref().unwrap().snapshot();
        assert!(
            ed2.apply_command(EditorCommand::AddRsu).mutated,
            "{:?}",
            ed2.error
        );
        ed2.session.as_mut().unwrap().push_undo(before_add);
        let lines = ed2.diff_lines();
        assert!(lines.iter().any(|l| l.contains("RSU 新增")), "{lines:?}");
        assert!(
            !ed2.apply_command(EditorCommand::AddRsu).mutated,
            "重复新增应被拒绝"
        );
        assert!(ed2.error.as_deref().unwrap().contains("已存在主 RSU"));
        assert!(ed2.undo());
        assert!(ed2.session.as_ref().unwrap().rsu.is_none());
        let _ = std::fs::remove_file(p2);
    }

    #[test]
    fn rsu_new_form_draft_marks_dirty_and_undo_restores_text() {
        // 无 RSU 的路网：新增表单草稿标脏、关闭确认、撤销恢复表单文本。
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p = temp_file_with("rsu_new_draft", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(ed.session.as_ref().unwrap().rsu.is_none());
        let ctx = egui::Context::default();
        ctx.memory_mut(|m| m.set_everything_is_visible(true));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 6000.0));
        let id = egui::Id::unique(("road_editor_rsu_new", 0usize));
        let before = ed.session.as_ref().unwrap().new_rsu.name.clone();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            ctx.memory_mut(|m| m.request_focus(id));
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        raw.events.push(egui::Event::Text("X".to_string()));
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let typed = ed.session.as_ref().unwrap().new_rsu.name.clone();
        assert_ne!(typed, before, "新增表单草稿文本应被输入改变");
        assert!(ed.dirty(), "新增表单草稿编辑必须标脏");
        assert!(
            !ed.request_close(EditorCloseIntent::HidePanel),
            "脏草稿关闭需确认"
        );
        assert!(ed.undo(), "撤销应成功");
        assert_eq!(
            ed.session.as_ref().unwrap().new_rsu.name,
            before,
            "撤销恢复新增表单草稿"
        );
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn greenbelt_table_edits_with_undo_diff_and_save() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes><greenbelts><greenbelt num="1" geom="[0,0,0;10,0,0;10,5,0]" greenbeltWidth="3.5" keep="x"/><x a="1"/></greenbelts></root>"#;
        let p = temp_file_with("greenbelt_edit", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.greenbelts.len(), 1);
            assert_eq!(s.greenbelts[0].num, "1");
            assert_eq!(s.greenbelts[0].geom, "[0.0,0.0,0.0;10.0,0.0,0.0;10.0,5.0,0.0]");
        }
        // 修改草稿 → 应用（快照在编辑前：真实 UI 帧首取快照、帧末压栈）
        let before = ed.session.as_ref().unwrap().snapshot();
        {
            let s = ed.session.as_mut().unwrap();
            let row = &mut s.greenbelts[0];
            row.num = "2".into();
            row.width = "4".into();
            row.geom = "[0,0,0;20,0,0]".into();
            s.draft_dirty = true;
        }
        let out = ed.apply_command(EditorCommand::UpdateGreenbelt(0));
        assert!(out.mutated, "{:?}", ed.error);
        ed.session.as_mut().unwrap().push_undo(before);
        let lines = ed.diff_lines();
        assert!(lines.iter().any(|l| l.contains("绿化带 修改")), "{lines:?}");
        // 撤销/重做（模型与草稿行文本都必须恢复，否则再点「应用」会把旧草稿写回）
        assert!(ed.undo());
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.greenbelts()[0].num, 1);
            assert_eq!(s.greenbelts[0].num, "1", "撤销恢复草稿行编号");
            assert_eq!(
                s.greenbelts[0].geom,
                "[0.0,0.0,0.0;10.0,0.0,0.0;10.0,5.0,0.0]",
                "撤销恢复草稿行几何文本"
            );
        }
        assert!(ed.redo());
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.greenbelts()[0].num, 2);
            assert_eq!(s.greenbelts[0].num, "2", "重做恢复草稿行编号");
            assert_eq!(s.greenbelts[0].geom, "[0,0,0;20,0,0]");
        }
        // 保存并回读：未知属性 keep 与未知子节点 <x> 保留
        ed.save().unwrap();
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.contains(r#"num="2""#), "{raw}");
        assert!(raw.contains(r#"greenbeltWidth="4""#), "{raw}");
        assert!(raw.contains(r#"keep="x""#), "{raw}");
        assert!(raw.contains("<x a=\"1\"/>"), "{raw}");
        let model = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(model.greenbelts().len(), 1);
        assert_eq!(model.greenbelts()[0].num, 2);
        assert_eq!(model.greenbelts()[0].greenbelt_width, 4.0);
        // 删除 → diff → 撤销
        let before_remove = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.apply_command(EditorCommand::RemoveGreenbelt(0)).mutated);
        ed.session.as_mut().unwrap().push_undo(before_remove);
        assert!(ed.session.as_ref().unwrap().model.greenbelts().is_empty());
        assert!(ed.diff_lines().iter().any(|l| l.contains("绿化带 删除")));
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().model.greenbelts().len(), 1);
        let _ = std::fs::remove_file(p);

        // 无绿化带的路网：新增表单 → 新增 → diff → 重复 num 拒绝 → 撤销
        let xml2 = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p2 = temp_file_with("greenbelt_add", xml2);
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        assert!(ed2.session.as_ref().unwrap().greenbelts.is_empty());
        {
            let s = ed2.session.as_mut().unwrap();
            s.new_greenbelt.num = "7".into();
            s.new_greenbelt.width = "2.5".into();
            s.new_greenbelt.geom = "[0,0,0;5,0,0]".into();
        }
        let before_add = ed2.session.as_ref().unwrap().snapshot();
        assert!(
            ed2.apply_command(EditorCommand::AddGreenbelt).mutated,
            "{:?}",
            ed2.error
        );
        ed2.session.as_mut().unwrap().push_undo(before_add);
        let lines = ed2.diff_lines();
        assert!(lines.iter().any(|l| l.contains("绿化带 新增")), "{lines:?}");
        assert!(
            !ed2.apply_command(EditorCommand::AddGreenbelt).mutated,
            "重复 num 应被拒绝"
        );
        assert!(ed2.error.as_deref().unwrap().contains("重复"));
        assert!(ed2.undo());
        assert!(ed2.session.as_ref().unwrap().greenbelts.is_empty());
        let _ = std::fs::remove_file(p2);
    }

    #[test]
    fn greenbelt_new_form_draft_marks_dirty_and_undo_restores_text() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p = temp_file_with("greenbelt_new_draft", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let ctx = egui::Context::default();
        ctx.memory_mut(|m| m.set_everything_is_visible(true));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 6000.0));
        let id = egui::Id::unique(("road_editor_greenbelt_new", 0usize));
        let before = ed.session.as_ref().unwrap().new_greenbelt.num.clone();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            ctx.memory_mut(|m| m.request_focus(id));
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        raw.events.push(egui::Event::Text("9".to_string()));
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let typed = ed.session.as_ref().unwrap().new_greenbelt.num.clone();
        assert_ne!(typed, before, "新增表单草稿文本应被输入改变");
        assert!(ed.dirty(), "新增表单草稿编辑必须标脏");
        assert!(
            !ed.request_close(EditorCloseIntent::HidePanel),
            "脏草稿关闭需确认"
        );
        assert!(ed.undo(), "撤销应成功");
        assert_eq!(
            ed.session.as_ref().unwrap().new_greenbelt.num,
            before,
            "撤销恢复新增表单草稿"
        );
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn transect_table_edits_with_undo_diff_and_save() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes><transects><transect roadNo="1" transectNo="1" transectName="T1" location="30" coordinates="1,0;1,3" sectionIndex="2" keep="x"/><y b="2"/></transects></root>"#;
        let p = temp_file_with("transect_edit", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.transects.len(), 1);
            assert_eq!(s.transects[0].road_no, "1");
            assert_eq!(s.transects[0].transect_no, "1");
            assert_eq!(s.transects[0].name, "T1");
            assert_eq!(s.transects[0].coordinates, "1,0;1,3");
            assert_eq!(s.transects[0].section_index, "2");
        }
        // 修改草稿 → 应用（快照在编辑前）
        let before = ed.session.as_ref().unwrap().snapshot();
        {
            let s = ed.session.as_mut().unwrap();
            let row = &mut s.transects[0];
            row.transect_no = "2".into();
            row.name = "T2".into();
            row.location = "42.5".into();
            s.draft_dirty = true;
        }
        let out = ed.apply_command(EditorCommand::UpdateTransect(0));
        assert!(out.mutated, "{:?}", ed.error);
        ed.session.as_mut().unwrap().push_undo(before);
        let lines = ed.diff_lines();
        assert!(lines.iter().any(|l| l.contains("断面 修改")), "{lines:?}");
        // 撤销/重做（模型与草稿行文本都恢复）
        assert!(ed.undo());
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.transects()[0].transect_no, 1);
            assert_eq!(s.transects[0].transect_no, "1", "撤销恢复草稿行编号");
            assert_eq!(s.transects[0].name, "T1");
        }
        assert!(ed.redo());
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.transects()[0].transect_no, 2);
            assert_eq!(s.transects[0].name, "T2");
        }
        // 保存并回读：未知属性 keep 与未知子节点 <y> 保留
        ed.save().unwrap();
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.contains(r#"transectNo="2""#), "{raw}");
        assert!(raw.contains(r#"transectName="T2""#), "{raw}");
        assert!(raw.contains(r#"keep="x""#), "{raw}");
        assert!(raw.contains("<y b=\"2\"/>"), "{raw}");
        let model = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(model.transects().len(), 1);
        assert_eq!(model.transects()[0].transect_no, 2);
        assert_eq!(model.transects()[0].location, 42.5);
        // 删除 → diff → 撤销
        let before_remove = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.apply_command(EditorCommand::RemoveTransect(0)).mutated);
        ed.session.as_mut().unwrap().push_undo(before_remove);
        assert!(ed.session.as_ref().unwrap().model.transects().is_empty());
        assert!(ed.diff_lines().iter().any(|l| l.contains("断面 删除")));
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().model.transects().len(), 1);
        let _ = std::fs::remove_file(p);

        // 无断面路网：新增表单 → 新增 → diff → 重复编号拒绝 → 撤销
        let xml2 = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p2 = temp_file_with("transect_add", xml2);
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        assert!(ed2.session.as_ref().unwrap().transects.is_empty());
        {
            let s = ed2.session.as_mut().unwrap();
            s.new_transect.transect_no = "7".into();
            s.new_transect.name = "T7".into();
            s.new_transect.location = "15".into();
        }
        let before_add = ed2.session.as_ref().unwrap().snapshot();
        assert!(
            ed2.apply_command(EditorCommand::AddTransect).mutated,
            "{:?}",
            ed2.error
        );
        ed2.session.as_mut().unwrap().push_undo(before_add);
        let lines = ed2.diff_lines();
        assert!(lines.iter().any(|l| l.contains("断面 新增")), "{lines:?}");
        assert!(
            !ed2.apply_command(EditorCommand::AddTransect).mutated,
            "重复 transectNo 应被拒绝"
        );
        assert!(ed2.error.as_deref().unwrap().contains("重复"));
        assert!(ed2.undo());
        assert!(ed2.session.as_ref().unwrap().transects.is_empty());
        let _ = std::fs::remove_file(p2);
    }

    #[test]
    fn transect_new_form_draft_marks_dirty_and_undo_restores_text() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p = temp_file_with("transect_new_draft", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let ctx = egui::Context::default();
        ctx.memory_mut(|m| m.set_everything_is_visible(true));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 6000.0));
        let id = egui::Id::unique(("road_editor_transect_new", 0usize));
        let before = ed.session.as_ref().unwrap().new_transect.road_no.clone();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            ctx.memory_mut(|m| m.request_focus(id));
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        raw.events.push(egui::Event::Text("2".to_string()));
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let typed = ed.session.as_ref().unwrap().new_transect.road_no.clone();
        assert_ne!(typed, before, "新增表单草稿文本应被输入改变");
        assert!(ed.dirty(), "新增表单草稿编辑必须标脏");
        assert!(
            !ed.request_close(EditorCloseIntent::HidePanel),
            "脏草稿关闭需确认"
        );
        assert!(ed.undo(), "撤销应成功");
        assert_eq!(
            ed.session.as_ref().unwrap().new_transect.road_no,
            before,
            "撤销恢复新增表单草稿"
        );
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn queue_counter_table_edits_with_undo_diff_and_save() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes><queueCounters><queueCounter id="5" roadNo="1" qcNo="1" qcName="Q1" location="30" nodeId="7" keep="x"/><z c="3"/></queueCounters></root>"#;
        let p = temp_file_with("queue_edit", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.queue_counters.len(), 1);
            assert_eq!(s.queue_counters[0].id, "5");
            assert_eq!(s.queue_counters[0].qc_no, "1");
            assert_eq!(s.queue_counters[0].name, "Q1");
            assert_eq!(s.queue_counters[0].node_id, "7");
        }
        // 修改草稿 → 应用（快照在编辑前）
        let before = ed.session.as_ref().unwrap().snapshot();
        {
            let s = ed.session.as_mut().unwrap();
            let row = &mut s.queue_counters[0];
            row.id = "6".into();
            row.qc_no = "2".into();
            row.name = "Q2".into();
            row.location = "42.5".into();
            s.draft_dirty = true;
        }
        let out = ed.apply_command(EditorCommand::UpdateQueueCounter(0));
        assert!(out.mutated, "{:?}", ed.error);
        ed.session.as_mut().unwrap().push_undo(before);
        let lines = ed.diff_lines();
        assert!(lines.iter().any(|l| l.contains("排队计数器 修改")), "{lines:?}");
        // 撤销/重做（模型与草稿行文本都恢复）
        assert!(ed.undo());
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.queue_counters()[0].id, 5);
            assert_eq!(s.queue_counters[0].id, "5", "撤销恢复草稿行 ID");
            assert_eq!(s.queue_counters[0].qc_no, "1");
        }
        assert!(ed.redo());
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.queue_counters()[0].id, 6);
            assert_eq!(s.queue_counters[0].name, "Q2");
        }
        // 保存并回读：未知属性 keep 与未知子节点 <z> 保留
        ed.save().unwrap();
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.contains(r#"id="6""#), "{raw}");
        assert!(raw.contains(r#"qcNo="2""#), "{raw}");
        assert!(raw.contains(r#"qcName="Q2""#), "{raw}");
        assert!(raw.contains(r#"keep="x""#), "{raw}");
        assert!(raw.contains("<z c=\"3\"/>"), "{raw}");
        let model = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(model.queue_counters().len(), 1);
        let r = &model.queue_counters()[0];
        assert_eq!((r.id, r.qc_no, r.node_id), (6, 2, 7));
        assert_eq!(r.location, 42.5);
        // 删除 → diff → 撤销
        let before_remove = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.apply_command(EditorCommand::RemoveQueueCounter(0)).mutated);
        ed.session.as_mut().unwrap().push_undo(before_remove);
        assert!(ed.session.as_ref().unwrap().model.queue_counters().is_empty());
        assert!(ed.diff_lines().iter().any(|l| l.contains("排队计数器 删除")));
        assert_eq!(
            ed.session.as_ref().unwrap().queue_counters.len(),
            0,
            "删除成功必须从表格移除草稿行（否则幽灵行残留）"
        );
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().model.queue_counters().len(), 1);
        assert_eq!(
            ed.session.as_ref().unwrap().queue_counters.len(),
            1,
            "撤销恢复表格草稿行"
        );
        let _ = std::fs::remove_file(p);

        // 无排队计数器路网：新增表单 → 新增 → diff → 重复 ID 拒绝 → 撤销
        let xml2 = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p2 = temp_file_with("queue_add", xml2);
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        assert!(ed2.session.as_ref().unwrap().queue_counters.is_empty());
        {
            let s = ed2.session.as_mut().unwrap();
            s.new_queue_counter.id = "8".into();
            s.new_queue_counter.qc_no = "3".into();
            s.new_queue_counter.name = "Q8".into();
            s.new_queue_counter.location = "15".into();
        }
        let before_add = ed2.session.as_ref().unwrap().snapshot();
        assert!(
            ed2.apply_command(EditorCommand::AddQueueCounter).mutated,
            "{:?}",
            ed2.error
        );
        ed2.session.as_mut().unwrap().push_undo(before_add);
        let lines = ed2.diff_lines();
        assert!(lines.iter().any(|l| l.contains("排队计数器 新增")), "{lines:?}");
        assert_eq!(
            ed2.session.as_ref().unwrap().queue_counters.len(),
            1,
            "新增成功必须把草稿行加进表格（否则新增行不可见）"
        );
        assert!(
            !ed2.apply_command(EditorCommand::AddQueueCounter).mutated,
            "重复 id/qcNo 应被拒绝"
        );
        assert!(ed2.error.as_deref().unwrap().contains("重复"));
        assert!(ed2.undo());
        assert!(ed2.session.as_ref().unwrap().queue_counters.is_empty());
        let _ = std::fs::remove_file(p2);
    }

    #[test]
    fn queue_counter_new_form_draft_marks_dirty_and_undo_restores_text() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p = temp_file_with("queue_new_draft", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let ctx = egui::Context::default();
        ctx.memory_mut(|m| m.set_everything_is_visible(true));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 6000.0));
        let id = egui::Id::unique(("road_editor_queue_counter_new", 0usize));
        let before = ed.session.as_ref().unwrap().new_queue_counter.id.clone();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            ctx.memory_mut(|m| m.request_focus(id));
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        raw.events.push(egui::Event::Text("9".to_string()));
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let typed = ed.session.as_ref().unwrap().new_queue_counter.id.clone();
        assert_ne!(typed, before, "新增表单草稿文本应被输入改变");
        assert!(ed.dirty(), "新增表单草稿编辑必须标脏");
        assert!(
            !ed.request_close(EditorCloseIntent::HidePanel),
            "脏草稿关闭需确认"
        );
        assert!(ed.undo(), "撤销应成功");
        assert_eq!(
            ed.session.as_ref().unwrap().new_queue_counter.id,
            before,
            "撤销恢复新增表单草稿"
        );
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn expected_speed_table_edits_with_undo_diff_and_save() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes><expectedSpeeds><expectedSpeed id="5" startTime="0" endTime="60" roadNo="1" laneNo="1" esNo="1" esName="E1" location="30" esDistribution1="0.2" esDistribution2="0.2" esDistribution3="0.2" esDistribution4="0.2" esDistribution5="0.1" esDistribution6="0.1" nodeId="7" keep="x"/><w d="4"/></expectedSpeeds></root>"#;
        let p = temp_file_with("expected_edit", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.expected_speeds.len(), 1);
            assert_eq!(s.expected_speeds[0].id, "5");
            assert_eq!(s.expected_speeds[0].es_no, "1");
            assert_eq!(s.expected_speeds[0].name, "E1");
            assert_eq!(s.expected_speeds[0].d1, "0.2");
            assert_eq!(s.expected_speeds[0].d6, "0.1");
        }
        // 修改草稿 → 应用（快照在编辑前）
        let before = ed.session.as_ref().unwrap().snapshot();
        {
            let s = ed.session.as_mut().unwrap();
            let row = &mut s.expected_speeds[0];
            row.id = "6".into();
            row.es_no = "2".into();
            row.name = "E2".into();
            row.location = "42.5".into();
            row.d6 = "0.15".into();
            row.end_time = "90".into();
            s.draft_dirty = true;
        }
        let out = ed.apply_command(EditorCommand::UpdateExpectedSpeed(0));
        assert!(out.mutated, "{:?}", ed.error);
        ed.session.as_mut().unwrap().push_undo(before);
        let lines = ed.diff_lines();
        assert!(
            lines.iter().any(|l| l.contains("期望速度 新增 #6")),
            "改 id 后按 id 对齐应报新增: {lines:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("期望速度 删除 #5")),
            "改 id 后按 id 对齐应报删除: {lines:?}"
        );
        // 撤销/重做（模型与草稿行文本都恢复）
        assert!(ed.undo());
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.expected_speeds()[0].id, 5);
            assert_eq!(s.expected_speeds[0].id, "5", "撤销恢复草稿行 ID");
            assert_eq!(s.expected_speeds[0].d6, "0.1");
        }
        assert!(ed.redo());
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.expected_speeds()[0].id, 6);
            assert_eq!(s.expected_speeds[0].name, "E2");
        }
        // 保存并回读：未知属性 keep 与未知子节点 <w> 保留
        ed.save().unwrap();
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.contains(r#"id="6""#), "{raw}");
        assert!(raw.contains(r#"esNo="2""#), "{raw}");
        assert!(raw.contains(r#"esName="E2""#), "{raw}");
        assert!(raw.contains(r#"esDistribution6="0.15""#), "{raw}");
        assert!(raw.contains(r#"endTime="90""#), "{raw}");
        assert!(raw.contains(r#"keep="x""#), "{raw}");
        assert!(raw.contains("<w d=\"4\"/>"), "{raw}");
        let model = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(model.expected_speeds().len(), 1);
        let r = &model.expected_speeds()[0];
        assert_eq!((r.id, r.es_no, r.end_time, r.node_id), (6, 2, 90, 7));
        assert_eq!(r.location, 42.5);
        // 再新增一条（多行 diff 场景），删除第 0 条（id=6）时按 id 对齐应报「删除 #6」而非「修改」。
        {
            let s = ed.session.as_mut().unwrap();
            s.new_expected_speed.id = "9".into();
            s.new_expected_speed.es_no = "9".into();
            s.new_expected_speed.name = "E9".into();
            s.new_expected_speed.end_time = "30".into();
            s.new_expected_speed.location = "15".into();
        }
        assert!(
            ed.apply_command(EditorCommand::AddExpectedSpeed).mutated,
            "{:?}",
            ed.error
        );
        assert_eq!(ed.session.as_ref().unwrap().expected_speeds.len(), 2);
        let before_remove = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.apply_command(EditorCommand::RemoveExpectedSpeed(0)).mutated);
        ed.session.as_mut().unwrap().push_undo(before_remove);
        assert_eq!(ed.session.as_ref().unwrap().model.expected_speeds().len(), 1);
        assert_eq!(ed.session.as_ref().unwrap().expected_speeds.len(), 1);
        let lines = ed.diff_lines();
        assert!(
            lines.iter().any(|l| l.contains("期望速度 删除 #6")),
            "{lines:?}"
        );
        assert!(
            !lines.iter().any(|l| l.contains("期望速度 修改")),
            "按 id 对齐不应误报修改: {lines:?}"
        );
        assert!(!ed.apply_command(EditorCommand::RemoveExpectedSpeed(99)).mutated);
        assert!(ed.error.as_deref().unwrap().contains("越界"));
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().expected_speeds.len(), 2);
        let _ = std::fs::remove_file(p);

        // 无期望速度路网：新增表单 → 新增 → diff → 重复 ID 拒绝 → 撤销
        let xml2 = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p2 = temp_file_with("expected_add", xml2);
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        assert!(ed2.session.as_ref().unwrap().expected_speeds.is_empty());
        {
            let s = ed2.session.as_mut().unwrap();
            s.new_expected_speed.id = "8".into();
            s.new_expected_speed.es_no = "3".into();
            s.new_expected_speed.name = "E8".into();
            s.new_expected_speed.end_time = "30".into();
            s.new_expected_speed.location = "15".into();
        }
        let before_add = ed2.session.as_ref().unwrap().snapshot();
        assert!(
            ed2.apply_command(EditorCommand::AddExpectedSpeed).mutated,
            "{:?}",
            ed2.error
        );
        ed2.session.as_mut().unwrap().push_undo(before_add);
        let lines = ed2.diff_lines();
        assert!(lines.iter().any(|l| l.contains("期望速度 新增")), "{lines:?}");
        assert_eq!(ed2.session.as_ref().unwrap().expected_speeds.len(), 1);
        assert!(
            !ed2.apply_command(EditorCommand::AddExpectedSpeed).mutated,
            "重复 id/esNo 应被拒绝"
        );
        assert!(ed2.error.as_deref().unwrap().contains("重复"));
        assert!(ed2.undo());
        assert!(ed2.session.as_ref().unwrap().expected_speeds.is_empty());
        let _ = std::fs::remove_file(p2);
    }

    #[test]
    fn expected_speed_new_form_draft_marks_dirty_and_undo_restores_text() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p = temp_file_with("expected_new_draft", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let ctx = egui::Context::default();
        ctx.memory_mut(|m| m.set_everything_is_visible(true));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 6000.0));
        let id = egui::Id::unique(("road_editor_expected_speed_new", 0usize));
        let before = ed.session.as_ref().unwrap().new_expected_speed.id.clone();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            ctx.memory_mut(|m| m.request_focus(id));
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        raw.events.push(egui::Event::Text("9".to_string()));
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let typed = ed.session.as_ref().unwrap().new_expected_speed.id.clone();
        assert_ne!(typed, before, "新增表单草稿文本应被输入改变");
        assert!(ed.dirty(), "新增表单草稿编辑必须标脏");
        assert!(
            !ed.request_close(EditorCloseIntent::HidePanel),
            "脏草稿关闭需确认"
        );
        assert!(ed.undo(), "撤销应成功");
        assert_eq!(
            ed.session.as_ref().unwrap().new_expected_speed.id,
            before,
            "撤销恢复新增表单草稿"
        );
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn history_records_mutations_undo_redo_and_clears() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p = temp_file_with("history_menu", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(ed.history().is_empty());
        // 失败命令不记历史（含 5 个 update 的越界路径：返回 Err 不 panic）。
        for command in [
            EditorCommand::UpdateNmv(99),
            EditorCommand::UpdateCarInput(99),
            EditorCommand::UpdateCapturePoint(99),
            EditorCommand::UpdateSignalTiming(99),
            EditorCommand::UpdateCarRoute(99),
        ] {
            assert!(!ed.apply_command(command).mutated);
        }
        assert!(ed.history().is_empty(), "失败命令不记录历史");
        // transact 路径成功也记（改车道数：mutated+history_barrier 同时为真）。
        let out = ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 });
        assert!(out.mutated && out.history_barrier);
        assert_eq!(
            ed.history().first().map(String::as_str),
            Some("改车道数"),
            "transact 变更命令必须进历史"
        );
        // 成功变更记中文标签（最新在前）。
        let before = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.apply_command(EditorCommand::AddRsu).mutated, "{:?}", ed.error);
        ed.session.as_mut().unwrap().push_undo(before);
        assert_eq!(ed.history().first().map(String::as_str), Some("新增 RSU"));
        // 撤销/重做成功也记录（UI 经 apply_command 驱动）。
        assert!(ed.apply_command(EditorCommand::Undo).history_barrier);
        assert_eq!(ed.history().first().map(String::as_str), Some("撤销"));
        assert!(ed.apply_command(EditorCommand::Redo).history_barrier);
        assert_eq!(ed.history().first().map(String::as_str), Some("重做"));
        // 保存成功记「保存」；保存失败不记（失败不压撤销栈）。
        let _ = ed.apply_command(EditorCommand::RequestSavePreview);
        let out = ed.apply_command(EditorCommand::ConfirmSavePreview);
        assert!(out.mutated && out.history_barrier, "保存成功应记录");
        assert_eq!(ed.history().first().map(String::as_str), Some("保存"));
        ed.session.as_mut().unwrap().lanes[0].speed = "bad".into();
        ed.session.as_mut().unwrap().draft_dirty = true;
        let _ = ed.apply_command(EditorCommand::RequestSavePreview);
        let out = ed.apply_command(EditorCommand::ConfirmSavePreview);
        assert!(!out.mutated && !out.history_barrier, "保存失败不记历史");
        assert_eq!(
            ed.history().first().map(String::as_str),
            Some("保存"),
            "失败保存不应新增历史（仍为上次成功保存）"
        );
        // 清空记录。
        ed.clear_history();
        assert!(ed.history().is_empty());
        // 上限 200（最新在前）。
        for i in 0..(HISTORY_LIMIT + 5) {
            ed.record_history(&format!("x{i}"));
        }
        assert_eq!(ed.history().len(), HISTORY_LIMIT);
        assert_eq!(ed.history().first().map(String::as_str), Some("x204"));
        assert_eq!(ed.history().last().map(String::as_str), Some("x5"));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn route_search_matches_id_or_name() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="Alpha" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/><route roadNo="2" capacity="10" name="Beta" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,50,0;100,50,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p = temp_file_with("route_search", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let s = ed.session.as_ref().unwrap();
        let rows = &s.routes;
        assert_eq!(rows.len(), 2);
        assert!(route_matches_query(&rows[0], ""));
        assert!(route_matches_query(&rows[0], "  "), "空白匹配全部");
        assert!(route_matches_query(&rows[0], "1"), "编号子串");
        assert!(!route_matches_query(&rows[0], "2"), "编号不匹配");
        assert!(route_matches_query(&rows[0], "alpha"), "名称不区分大小写");
        assert!(route_matches_query(&rows[1], "  BETA "), "名称前后空白");
        assert!(!route_matches_query(&rows[0], "zzz"), "无命中");
        assert!(!route_matches_query(&rows[1], "zzz"));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn geometry_snap_to_nearest_point_and_toggle() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="Alpha" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/><route roadNo="2" capacity="10" name="Beta" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,50,0;100,50,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p = temp_file_with("geometry_snap", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_ref().unwrap();
            assert!(s.geometry_snap, "默认开启吸附");
            // 吸附其它路段的控制点（(0,50)）。
            assert_eq!(s.snap_geometry_point(0, 0.5, 50.4, 2.0), [0.0, 50.0]);
            // 容差外不变。
            assert_eq!(s.snap_geometry_point(0, 0.5, 50.4, 0.1), [0.5, 50.4]);
            // 距离 == 容差（2.0）仍吸附（≤ 判定）。
            assert_eq!(s.snap_geometry_point(0, 2.0, 50.0, 2.0), [0.0, 50.0]);
            // 吸附同路段其它控制点（拖动 index 1 靠近 (0,0)）。
            assert_eq!(s.snap_geometry_point(1, 0.2, 0.2, 2.0), [0.0, 0.0]);
            // 被拖点自身不算吸附目标（(0,0) 是 index 0 自身，最近其它点 (100,0) 超容差）。
            assert_eq!(s.snap_geometry_point(0, -0.2, -0.1, 2.0), [-0.2, -0.1]);
            // 非有限输入/非法容差不变。
            let nan = s.snap_geometry_point(0, f64::NAN, 0.0, 2.0);
            assert!(nan[0].is_nan() && nan[1] == 0.0, "非有限输入原样返回");
            assert_eq!(s.snap_geometry_point(0, 0.5, 50.4, 0.0), [0.5, 50.4]);
            assert_eq!(s.snap_geometry_point(0, 0.5, 50.4, f64::NAN), [0.5, 50.4]);
        }
        // 关闭吸附：不变。
        ed.session.as_mut().unwrap().geometry_snap = false;
        let s = ed.session.as_ref().unwrap();
        assert_eq!(s.snap_geometry_point(0, 0.5, 50.4, 2.0), [0.5, 50.4]);
        // RoadEditor 委托：有会话走会话逻辑；无会话原样返回。
        assert_eq!(ed.snap_geometry_point(0, 0.5, 50.4, 2.0), [0.5, 50.4]);
        ed.session.as_mut().unwrap().geometry_snap = true;
        assert_eq!(
            ed.snap_geometry_point(0, 0.5, 50.4, 2.0),
            [0.0, 50.0],
            "委托层应走吸附"
        );
        let empty = RoadEditor::default();
        assert_eq!(
            empty.snap_geometry_point(0, 1.0, 2.0, 5.0),
            [1.0, 2.0],
            "无会话原样返回"
        );
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn ped_area_and_input_table_edits_with_undo_diff_and_save() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes><pedInfos><pedAreas><area id="1" length="10" x="0" y="0" keep="x"/><area id="2" length="20" x="5" y="5"/></pedAreas><zebraCrossings><zebraCrossing id="9" nodeId="2" roadNo="1"/></zebraCrossings><pedInputs><pedInput areaId="1" nodeId="2" startTime="0" endTime="10" volume="5" keep="k"/></pedInputs></pedInfos></root>"#;
        let p = temp_file_with("ped_edit", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.ped_areas.len(), 2);
            assert_eq!(s.ped_inputs.len(), 1);
            assert_eq!(s.ped_areas[0].id, "1");
            assert_eq!(s.ped_inputs[0].area_id, "1");
            assert_eq!(s.ped_inputs[0].volume, "5");
        }
        // 修改行人区 → 应用（快照在编辑前）
        let before = ed.session.as_ref().unwrap().snapshot();
        {
            let s = ed.session.as_mut().unwrap();
            let row = &mut s.ped_areas[0];
            row.length = "12.5".into();
            row.x = "1".into();
            row.y = "2".into();
            s.draft_dirty = true;
        }
        assert!(
            ed.apply_command(EditorCommand::UpdatePedArea(0)).mutated,
            "{:?}",
            ed.error
        );
        ed.session.as_mut().unwrap().push_undo(before);
        assert!(ed.diff_lines().iter().any(|l| l.contains("行人区 修改")));
        assert!(ed.undo());
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.ped_areas()[0].length, 10.0);
            assert_eq!(s.ped_areas[0].length, "10", "撤销恢复草稿行");
        }
        assert!(ed.redo());
        // 修改行人输入 → 应用
        let before_input = ed.session.as_ref().unwrap().snapshot();
        {
            let s = ed.session.as_mut().unwrap();
            let row = &mut s.ped_inputs[0];
            row.area_id = "2".into();
            row.node_id = "3".into();
            row.end_time = "20".into();
            row.volume = "7".into();
            s.draft_dirty = true;
        }
        assert!(
            ed.apply_command(EditorCommand::UpdatePedInput(0)).mutated,
            "{:?}",
            ed.error
        );
        ed.session.as_mut().unwrap().push_undo(before_input);
        assert!(ed.diff_lines().iter().any(|l| l.contains("行人输入 修改")));
        // 保存并回读：未知属性/未知子节点保留
        ed.save().unwrap();
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.contains(r#"length="12.5""#), "{raw}");
        assert!(raw.contains(r#"keep="x""#), "{raw}");
        assert!(raw.contains(r#"volume="7""#), "{raw}");
        assert!(raw.contains(r#"keep="k""#), "{raw}");
        assert!(raw.contains("<zebraCrossing"), "{raw}");
        let model = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(model.ped_areas()[0].length, 12.5);
        assert_eq!(model.ped_inputs()[0].area_id, 2);
        assert_eq!(model.ped_inputs()[0].volume, 7);
        // 新增行人区/输入 → diff → 撤销
        {
            let s = ed.session.as_mut().unwrap();
            s.new_ped_area.id = "4".into();
            s.new_ped_area.length = "5".into();
            s.new_ped_input.area_id = "4".into();
            s.new_ped_input.end_time = "5".into();
            s.new_ped_input.volume = "1".into();
        }
        let before_add = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.apply_command(EditorCommand::AddPedArea).mutated, "{:?}", ed.error);
        assert!(ed.apply_command(EditorCommand::AddPedInput).mutated, "{:?}", ed.error);
        ed.session.as_mut().unwrap().push_undo(before_add);
        let lines = ed.diff_lines();
        assert!(lines.iter().any(|l| l.contains("行人区 新增")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("行人输入 新增")), "{lines:?}");
        assert_eq!(ed.session.as_ref().unwrap().ped_areas.len(), 3);
        assert_eq!(ed.session.as_ref().unwrap().ped_inputs.len(), 2);
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().ped_areas.len(), 2);
        assert_eq!(
            ed.session.as_ref().unwrap().ped_inputs.len(),
            1,
            "撤销恢复行人输入草稿数组"
        );
        // 删除行人区（id=1，无输入引用）→ 撤销
        let before_remove = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.apply_command(EditorCommand::RemovePedArea(0)).mutated);
        ed.session.as_mut().unwrap().push_undo(before_remove);
        assert!(ed.diff_lines().iter().any(|l| l.contains("行人区 删除")));
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().ped_areas.len(), 2);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn ped_area_new_form_draft_marks_dirty_and_undo_restores_text() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p = temp_file_with("ped_new_draft", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let ctx = egui::Context::default();
        ctx.memory_mut(|m| m.set_everything_is_visible(true));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 6000.0));
        let id = egui::Id::unique(("road_editor_ped_area_new", 0usize));
        let before = ed.session.as_ref().unwrap().new_ped_area.id.clone();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            ctx.memory_mut(|m| m.request_focus(id));
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        raw.events.push(egui::Event::Text("9".to_string()));
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let typed = ed.session.as_ref().unwrap().new_ped_area.id.clone();
        assert_ne!(typed, before, "新增表单草稿文本应被输入改变");
        assert!(ed.dirty(), "新增表单草稿编辑必须标脏");
        assert!(
            !ed.request_close(EditorCloseIntent::HidePanel),
            "脏草稿关闭需确认"
        );
        assert!(ed.undo(), "撤销应成功");
        assert_eq!(
            ed.session.as_ref().unwrap().new_ped_area.id,
            before,
            "撤销恢复新增表单草稿"
        );
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn zebra_crossing_table_edits_with_undo_diff_and_save() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes><pedInfos><pedAreas><area id="1" length="10" x="0" y="0"/><area id="2" length="20" x="5" y="5"/></pedAreas><zebraCrossings><zebraCrossing id="5" nodeId="7" roadNo="1" lightDurationsUpper="R:10,G:20" lightColor="3" connectedAreas="1,2" area1Id="1" area2Id="2" keep="x"/></zebraCrossings></pedInfos></root>"#;
        let p = temp_file_with("zebra_edit", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.zebra_crossings.len(), 1);
            assert_eq!(s.zebra_crossings[0].id, "5");
            assert_eq!(s.zebra_crossings[0].upper, "R:10,G:20");
            assert_eq!(s.zebra_crossings[0].connected_areas, "1,2");
        }
        // 修改草稿 → 应用（快照在编辑前）
        let before = ed.session.as_ref().unwrap().snapshot();
        {
            let s = ed.session.as_mut().unwrap();
            let row = &mut s.zebra_crossings[0];
            row.id = "6".into();
            row.upper = "R:12,G:22".into();
            row.light_color = String::new();
            row.connected_areas = "1".into();
            row.area2_id = "0".into();
            s.draft_dirty = true;
        }
        let out = ed.apply_command(EditorCommand::UpdateZebraCrossing(0));
        assert!(out.mutated, "{:?}", ed.error);
        ed.session.as_mut().unwrap().push_undo(before);
        let lines = ed.diff_lines();
        assert!(lines.iter().any(|l| l.contains("斑马线 修改")), "{lines:?}");
        // 撤销/重做（模型与草稿行文本都恢复）
        assert!(ed.undo());
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.zebra_crossings()[0].id, 5);
            assert_eq!(s.zebra_crossings[0].id, "5", "撤销恢复草稿行 ID");
            assert_eq!(s.zebra_crossings[0].upper, "R:10,G:20");
        }
        assert!(ed.redo());
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.zebra_crossings()[0].id, 6);
            assert_eq!(s.zebra_crossings[0].upper, "R:12,G:22");
        }
        // 保存并回读：未知属性 keep 保留；清空的 lightColor 属性被移除。
        ed.save().unwrap();
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.contains(r#"id="6""#), "{raw}");
        assert!(raw.contains(r#"lightDurationsUpper="R:12,G:22""#), "{raw}");
        assert!(raw.contains(r#"keep="x""#), "{raw}");
        assert!(!raw.contains(r#"lightColor="#), "清空可选属性应移除: {raw}");
        let model = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(model.zebra_crossings().len(), 1);
        let r = &model.zebra_crossings()[0];
        assert_eq!((r.id, r.node_id, r.road_no), (6, 7, 1));
        assert_eq!(r.light_durations_upper, "R:12,G:22");
        assert_eq!(r.light_color, "");
        assert_eq!(r.area2_id, 0);
        // 新增 → diff → 重复 id 拒绝 → 撤销
        {
            let s = ed.session.as_mut().unwrap();
            s.new_zebra.id = "8".into();
            s.new_zebra.node_id = "9".into();
            s.new_zebra.connected_areas = "1".into();
        }
        let before_add = ed.session.as_ref().unwrap().snapshot();
        assert!(
            ed.apply_command(EditorCommand::AddZebraCrossing).mutated,
            "{:?}",
            ed.error
        );
        ed.session.as_mut().unwrap().push_undo(before_add);
        let lines = ed.diff_lines();
        assert!(lines.iter().any(|l| l.contains("斑马线 新增")), "{lines:?}");
        assert_eq!(ed.session.as_ref().unwrap().zebra_crossings.len(), 2);
        assert!(
            !ed.apply_command(EditorCommand::AddZebraCrossing).mutated,
            "重复 id 应被拒绝"
        );
        assert!(ed.error.as_deref().unwrap().contains("重复"));
        // 撤销新增回到 1 条，再删除第 0 条 → diff 删除 → 撤销
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().zebra_crossings.len(), 1);
        let before_remove = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.apply_command(EditorCommand::RemoveZebraCrossing(0)).mutated);
        ed.session.as_mut().unwrap().push_undo(before_remove);
        assert_eq!(ed.session.as_ref().unwrap().zebra_crossings.len(), 0);
        assert!(ed.diff_lines().iter().any(|l| l.contains("斑马线 删除")));
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().zebra_crossings.len(), 1);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn zebra_new_form_draft_marks_dirty_and_undo_restores_text() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p = temp_file_with("zebra_new_draft", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let ctx = egui::Context::default();
        ctx.memory_mut(|m| m.set_everything_is_visible(true));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 6000.0));
        let id = egui::Id::unique(("road_editor_zebra_new", 0usize));
        let before = ed.session.as_ref().unwrap().new_zebra.id.clone();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            ctx.memory_mut(|m| m.request_focus(id));
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        raw.events.push(egui::Event::Text("9".to_string()));
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let typed = ed.session.as_ref().unwrap().new_zebra.id.clone();
        assert_ne!(typed, before, "新增表单草稿文本应被输入改变");
        assert!(ed.dirty(), "新增表单草稿编辑必须标脏");
        assert!(
            !ed.request_close(EditorCloseIntent::HidePanel),
            "脏草稿关闭需确认"
        );
        assert!(ed.undo(), "撤销应成功");
        assert_eq!(
            ed.session.as_ref().unwrap().new_zebra.id,
            before,
            "撤销恢复新增表单草稿"
        );
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn trunk_line_and_drone_routes_table_edits_with_undo_diff_and_save() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes><trunkLine trunkNo="1" trunkName="干线" minEdgeId="1" maxEdgeId="0" minEdgeClo="2" maxEdgeClo="0" keep="x"/><droneRoutes><droneRoute startTime="0" endTime="100" dno="1" dName="D1" start="1,2" end="3,4" speed="10" height="20" keep="x"/></droneRoutes></root>"#;
        let p = temp_file_with("trunk_drone_edit", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_ref().unwrap();
            let trunk = s.trunk_line.as_ref().expect("打开时读入 trunkLine");
            assert_eq!(trunk.trunk_no, "1");
            assert_eq!(trunk.trunk_name, "干线");
            assert_eq!(trunk.max_edge_clo, "0");
            assert_eq!(trunk.min_edge_clo, "2");
            assert_eq!(trunk.max_edge_id, "0");
            assert_eq!(trunk.min_edge_id, "1");
            assert_eq!(s.drone_routes.len(), 1);
            let route = &s.drone_routes[0];
            assert_eq!(route.start_time, "0");
            assert_eq!(route.end_time, "100");
            assert_eq!(route.dno, "1");
            assert_eq!(route.d_name, "D1");
            assert_eq!(route.start, "1,2");
            assert_eq!(route.end, "3,4");
            assert_eq!(route.speed, "10");
            assert_eq!(route.height, "20");
        }
        // 修改草稿 → 应用（快照在编辑前）
        let before_trunk = ed.session.as_ref().unwrap().snapshot();
        {
            let s = ed.session.as_mut().unwrap();
            let trunk = s.trunk_line.as_mut().unwrap();
            trunk.trunk_no = "2".into();
            trunk.trunk_name = "干线二".into();
            trunk.max_edge_clo = "5".into();
            s.draft_dirty = true;
        }
        let out = ed.apply_command(EditorCommand::UpdateTrunkLine);
        assert!(out.mutated, "{:?}", ed.error);
        ed.session.as_mut().unwrap().push_undo(before_trunk);
        let before_drone = ed.session.as_ref().unwrap().snapshot();
        {
            let s = ed.session.as_mut().unwrap();
            let route = &mut s.drone_routes[0];
            route.end_time = "200".into();
            route.d_name = "D1b".into();
            route.speed = "12.5".into();
            s.draft_dirty = true;
        }
        let out = ed.apply_command(EditorCommand::UpdateDroneRoute(0));
        assert!(out.mutated, "{:?}", ed.error);
        ed.session.as_mut().unwrap().push_undo(before_drone);
        let lines = ed.diff_lines();
        assert!(lines.iter().any(|l| l.contains("干线 修改")), "{lines:?}");
        assert!(
            lines.iter().any(|l| l.contains("无人机航线 修改")),
            "{lines:?}"
        );
        // 撤销两步回到原值（模型与草稿行文本都恢复）
        assert!(ed.undo(), "撤销无人机航线更新");
        assert!(ed.undo(), "撤销干线更新");
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.trunk_line().expect("trunkLine").trunk_no, 1);
            let trunk = s.trunk_line.as_ref().expect("草稿干线");
            assert_eq!(trunk.trunk_no, "1", "撤销恢复干线草稿编号");
            assert_eq!(trunk.trunk_name, "干线");
            assert_eq!(s.model.drone_routes()[0].d_name, "D1");
            assert_eq!(s.drone_routes[0].d_name, "D1", "撤销恢复航线草稿名称");
            assert_eq!(s.drone_routes[0].end_time, "100");
        }
        // 重做两次恢复编辑后的状态
        assert!(ed.redo());
        assert!(ed.redo());
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.trunk_line().expect("trunkLine").trunk_no, 2);
            assert_eq!(s.trunk_line.as_ref().unwrap().trunk_name, "干线二");
            assert_eq!(s.model.drone_routes()[0].d_name, "D1b");
            assert_eq!(s.drone_routes[0].end_time, "200");
        }
        // 保存并回读：未知属性 keep 保留。
        ed.save().unwrap();
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.contains(r#"trunkNo="2""#), "{raw}");
        assert!(raw.contains(r#"trunkName="干线二""#), "{raw}");
        assert!(raw.contains(r#"maxEdgeClo="5""#), "{raw}");
        assert!(raw.contains(r#"keep="x""#), "{raw}");
        assert!(raw.contains(r#"endTime="200""#), "{raw}");
        assert!(raw.contains(r#"dName="D1b""#), "{raw}");
        let model = NetworkEditModel::from_file(&p).unwrap();
        let trunk = model.trunk_line().expect("回读 trunkLine");
        assert_eq!(
            (
                trunk.trunk_no,
                trunk.trunk_name.as_str(),
                trunk.max_edge_clo,
                trunk.min_edge_clo,
                trunk.max_edge_id,
                trunk.min_edge_id,
            ),
            (2, "干线二", 5, 2, 0, 1)
        );
        let route = &model.drone_routes()[0];
        assert_eq!(
            (route.start_time, route.end_time, route.dno),
            (0, 200, 1)
        );
        assert_eq!(route.d_name, "D1b");
        assert_eq!(route.speed, 12.5);
        // 删除干线 → diff 删除 → 撤销恢复
        let before_remove = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.apply_command(EditorCommand::RemoveTrunkLine).mutated);
        ed.session.as_mut().unwrap().push_undo(before_remove);
        assert!(ed.session.as_ref().unwrap().trunk_line.is_none());
        assert!(
            ed.diff_lines().iter().any(|l| l.contains("干线 删除")),
            "{:?}",
            ed.diff_lines()
        );
        assert!(ed.undo());
        assert!(ed.session.as_ref().unwrap().trunk_line.is_some());
        // 新增无人机航线（未应用前也要能保存）→ diff 新增 → 重复 dno 拒绝 → 撤销
        {
            let s = ed.session.as_mut().unwrap();
            s.new_drone_route.dno = "2".into();
            s.new_drone_route.d_name = "D2".into();
        }
        let before_add = ed.session.as_ref().unwrap().snapshot();
        assert!(
            ed.apply_command(EditorCommand::AddDroneRoute).mutated,
            "{:?}",
            ed.error
        );
        ed.session.as_mut().unwrap().push_undo(before_add);
        assert_eq!(ed.session.as_ref().unwrap().drone_routes.len(), 2);
        assert!(
            ed.diff_lines()
                .iter()
                .any(|l| l.contains("无人机航线 新增")),
            "{:?}",
            ed.diff_lines()
        );
        {
            let s = ed.session.as_mut().unwrap();
            s.new_drone_route.dno = "1".into();
        }
        assert!(
            !ed.apply_command(EditorCommand::AddDroneRoute).mutated,
            "重复 dno 应被拒绝"
        );
        assert!(ed.error.as_deref().unwrap().contains("重复"));
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().drone_routes.len(), 1);
        // 删除无人机航线 → diff 删除 → 撤销
        let before_remove = ed.session.as_ref().unwrap().snapshot();
        assert!(ed
            .apply_command(EditorCommand::RemoveDroneRoute(0))
            .mutated);
        ed.session.as_mut().unwrap().push_undo(before_remove);
        assert!(ed.session.as_ref().unwrap().drone_routes.is_empty());
        assert!(ed
            .diff_lines()
            .iter()
            .any(|l| l.contains("无人机航线 删除")));
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().drone_routes.len(), 1);
        let _ = std::fs::remove_file(p);
    }

    /// `diff_lines()` 的「干线 新增」分支（`(None, Some(n))`）此前无任何断言。
    ///
    /// 场景：基线有 `trunkLine` → 删除 → 保存（新基线无干线）→ 用新增表单默认值
    /// `TrunkLineRow::empty()` 新增 → 差异必须是「干线 新增」且六字段与默认值一致；
    /// 保存回读的 `<trunkLine>` 六属性也必须是默认值，且同批保存不动 `<droneRoutes>`。
    #[test]
    fn trunk_line_diff_reports_add_after_remove() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes><trunkLine trunkNo="1" trunkName="干线" minEdgeId="1" maxEdgeId="0" minEdgeClo="2" maxEdgeClo="0"/><droneRoutes><droneRoute startTime="0" endTime="100" dno="1" dName="D1" start="1,2" end="3,4" speed="10" height="20" keep="x"/></droneRoutes></root>"#;
        let p = temp_file_with("trunk_add_after_remove", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        // 删除干线 → diff 报「干线 删除」；保存后基线无干线，差异清空。
        assert!(
            ed.apply_command(EditorCommand::RemoveTrunkLine).mutated,
            "{:?}",
            ed.error
        );
        let lines = ed.diff_lines();
        assert!(
            lines.iter().any(|l| l.contains("干线 删除")),
            "{lines:?}"
        );
        assert!(
            !lines.iter().any(|l| l.contains("干线 新增")),
            "删除时不应报新增: {lines:?}"
        );
        ed.save().expect("保存删除干线后的表");
        assert!(ed.session.as_ref().unwrap().trunk_line.is_none());
        assert!(
            ed.diff_lines().is_empty(),
            "保存后无差异: {:?}",
            ed.diff_lines()
        );
        // 新增（新增表单默认值 `TrunkLineRow::empty()`）→ diff 报「干线 新增」。
        let defaults = (
            "1".to_string(),
            "干线".to_string(),
            "0".to_string(),
            "0".to_string(),
            "0".to_string(),
            "0".to_string(),
        );
        let new_row = ed.session.as_ref().unwrap().new_trunk_line.clone();
        assert_eq!(
            (
                new_row.trunk_no.clone(),
                new_row.trunk_name.clone(),
                new_row.max_edge_clo.clone(),
                new_row.min_edge_clo.clone(),
                new_row.max_edge_id.clone(),
                new_row.min_edge_id.clone(),
            ),
            defaults,
            "新增表单默认值变了：断言需同步（diff 文案依赖这些默认值）"
        );
        assert!(
            ed.apply_command(EditorCommand::AddTrunkLine).mutated,
            "{:?}",
            ed.error
        );
        let lines = ed.diff_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("干线 新增: 编号1 名称\"干线\" 最小路段0 最大路段0 最小里程桩0 最大里程桩0")),
            "{lines:?}"
        );
        // 保存并回读：`<trunkLine>` 六属性等于默认值；`<droneRoutes>` 与未知属性 keep 保留。
        ed.save().expect("保存新增干线后的表");
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(raw.contains("<trunkLine"), "{raw}");
        assert!(raw.contains(r#"trunkNo="1""#), "{raw}");
        assert!(raw.contains(r#"trunkName="干线""#), "{raw}");
        assert!(raw.contains("<droneRoutes>"), "{raw}");
        assert!(raw.contains(r#"keep="x""#), "{raw}");
        let model = NetworkEditModel::from_file(&p).unwrap();
        let trunk = model.trunk_line().expect("回读 trunkLine");
        assert_eq!(
            (
                trunk.trunk_no,
                trunk.trunk_name.as_str(),
                trunk.max_edge_clo,
                trunk.min_edge_clo,
                trunk.max_edge_id,
                trunk.min_edge_id,
            ),
            (1, "干线", 0, 0, 0, 0),
            "回读的六属性必须是新增表单默认值"
        );
        assert_eq!(model.drone_routes().len(), 1, "droneRoutes 应原样保留");
        assert!(
            ed.diff_lines().is_empty(),
            "保存后无差异: {:?}",
            ed.diff_lines()
        );
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn drone_route_new_form_draft_marks_dirty_and_undo_restores_text() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        let p = temp_file_with("drone_new_draft", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let ctx = egui::Context::default();
        ctx.memory_mut(|m| m.set_everything_is_visible(true));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 6000.0));
        let id = egui::Id::unique(("road_editor_drone_route_new", 0usize));
        let before = ed.session.as_ref().unwrap().new_drone_route.start_time.clone();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            ctx.memory_mut(|m| m.request_focus(id));
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(screen);
        raw.events.push(egui::Event::Text("9".to_string()));
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        let typed = ed.session.as_ref().unwrap().new_drone_route.start_time.clone();
        assert_ne!(typed, before, "新增表单草稿文本应被输入改变");
        assert!(ed.dirty(), "新增表单草稿编辑必须标脏");
        assert!(
            !ed.request_close(EditorCloseIntent::HidePanel),
            "脏草稿关闭需确认"
        );
        assert!(ed.undo(), "撤销应成功");
        assert_eq!(
            ed.session.as_ref().unwrap().new_drone_route.start_time,
            before,
            "撤销恢复新增表单草稿"
        );
        let _ = std::fs::remove_file(p);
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
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = ed.ui(ui);
            });
        });
        assert!(ed.session.is_some());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn command_seam_handles_edit_undo_errors_and_save_preview() {
        let p = temp_file_with("cmd_seam", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();

        // 车道数编辑 + 撤销：命令自己压入撤销并返回历史屏障。
        let out = ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 });
        assert!(out.history_barrier);
        assert_eq!(ed.session.as_ref().unwrap().routes[0].lane_num, "4");
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1);

        // 非法命令：报错、草稿与撤销栈都不变。
        let before_lane = ed.session.as_ref().unwrap().routes[0].lane_num.clone();
        let before_undo = ed.session.as_ref().unwrap().undo_stack.len();
        let out = ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: -10 });
        assert!(!out.history_barrier && !out.mutated);
        assert_eq!(ed.session.as_ref().unwrap().routes[0].lane_num, before_lane);
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), before_undo);
        assert!(ed.error.is_some());

        let out = ed.apply_command(EditorCommand::Undo);
        assert!(out.history_barrier);
        assert!(matches!(out.action, Some(RoadEditorAction::SyncLaneEmergency(_))));
        assert_eq!(ed.session.as_ref().unwrap().routes[0].lane_num, "3");
        assert!(ed.error.is_none());

        // 保存预览 → 确认：只经命令写盘，成功后返回 Reload(path)。
        let _ = ed.apply_command(EditorCommand::RequestSavePreview);
        assert!(ed.save_preview.is_some());
        let out = ed.apply_command(EditorCommand::ConfirmSavePreview);
        assert!(out.history_barrier);
        assert!(matches!(out.action, Some(RoadEditorAction::Reload(ref path)) if *path == p));
        assert_eq!(NetworkEditModel::from_file(&p).unwrap().routes()[0].lane_num, 3);
        assert!(!ed.dirty());

        // 保存预览 → 确认失败：mutated=true 保留旧草稿，错误留在面板，磁盘不变。
        ed.session.as_mut().unwrap().lanes[0].speed = "not-a-number".into();
        ed.session.as_mut().unwrap().draft_dirty = true;
        let disk = std::fs::read(&p).unwrap();
        let _ = ed.apply_command(EditorCommand::RequestSavePreview);
        let out = ed.apply_command(EditorCommand::ConfirmSavePreview);
        assert!(!out.mutated && !out.history_barrier && out.action.is_none());
        assert!(ed.error.is_some() && ed.dirty());
        assert_eq!(std::fs::read(&p).unwrap(), disk);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn close_seam_handles_clean_cancel_save_discard_and_save_failure() {
        let p = temp_file_with("close_seam", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();

        // 干净：直接放行，不弹确认。
        assert!(ed.request_close(EditorCloseIntent::HidePanel));
        assert!(ed.close_intent().is_none());

        // 脏：收起/退出都进入待确认，取消只清意图。
        ed.session.as_mut().unwrap().routes[0].name = "dirty".into();
        ed.session.as_mut().unwrap().draft_dirty = true;
        assert!(!ed.request_close(EditorCloseIntent::HidePanel));
        assert_eq!(ed.close_intent(), Some(EditorCloseIntent::HidePanel));
        assert!(ed.resolve_close(EditorCloseChoice::Cancel).is_none());
        assert!(ed.close_intent().is_none() && ed.dirty());

        // 保存失败：留在面板，意图清除，错误保留，磁盘不变。
        ed.session.as_mut().unwrap().lanes[0].speed = "bad".into();
        let disk = std::fs::read(&p).unwrap();
        assert!(!ed.request_close(EditorCloseIntent::HidePanel));
        assert!(ed.resolve_close(EditorCloseChoice::Save).is_none());
        assert!(ed.close_intent().is_none() && ed.dirty());
        assert!(ed.error.is_some());
        assert_eq!(std::fs::read(&p).unwrap(), disk);

        // 保存成功：收起面板并返回需由外层 worker 重载的新路径。
        ed.session.as_mut().unwrap().lanes[0].speed = "20.0".into();
        assert!(!ed.request_close(EditorCloseIntent::HidePanel));
        match ed.resolve_close(EditorCloseChoice::Save) {
            Some(EditorCloseOutcome::HidePanel { reload }) => assert_eq!(reload, Some(p.clone())),
            other => panic!("unexpected outcome: {other:?}"),
        }
        assert!(!ed.dirty() && ed.close_intent().is_none());

        // 放弃修改：收起时内存草稿重载为磁盘版本；退出时不重载但放行。
        ed.session.as_mut().unwrap().routes[0].name = "dirty2".into();
        ed.session.as_mut().unwrap().draft_dirty = true;
        assert!(!ed.request_close(EditorCloseIntent::HidePanel));
        match ed.resolve_close(EditorCloseChoice::Discard) {
            Some(EditorCloseOutcome::HidePanel { reload }) => assert!(reload.is_none()),
            other => panic!("unexpected outcome: {other:?}"),
        }
        assert!(!ed.dirty());
        assert_eq!(ed.session.as_ref().unwrap().routes[0].name, "dirty");

        ed.session.as_mut().unwrap().routes[0].name = "dirty3".into();
        ed.session.as_mut().unwrap().draft_dirty = true;
        assert!(!ed.request_close(EditorCloseIntent::ExitApp));
        assert!(matches!(
            ed.resolve_close(EditorCloseChoice::Discard),
            Some(EditorCloseOutcome::ExitApp)
        ));
        assert!(ed.close_intent().is_none());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn car_input_capture_point_and_signal_timing_tables_roundtrip_with_undo_and_diff() {
        let p = temp_file("extra_tables");
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        // mini_xml 没有这三段：初始为空。
        {
            let s = ed.session.as_ref().unwrap();
            assert!(s.car_inputs.is_empty());
            assert!(s.capture_points.is_empty());
            assert!(s.signal_timings.is_empty());
        }
        // 通过命令状态机新增三类条目（与 UI 按钮同一路径）。
        let out = ed.apply_command(EditorCommand::AddCarInput);
        assert!(out.mutated, "新增车辆输入应成功: {:?}", ed.error);
        let out = ed.apply_command(EditorCommand::AddCapturePoint);
        assert!(out.mutated, "新增采集点应成功: {:?}", ed.error);
        let out = ed.apply_command(EditorCommand::AddSignalTiming);
        assert!(out.mutated, "新增配时应成功: {:?}", ed.error);
        // 修改并应用。
        ed.session.as_mut().unwrap().car_inputs[0].volume = "321".into();
        ed.session.as_mut().unwrap().car_inputs[0].cino = "5".into();
        assert!(ed.apply_command(EditorCommand::UpdateCarInput(0)).mutated);
        ed.session.as_mut().unwrap().capture_points[0].location = "25.5".into();
        assert!(ed.apply_command(EditorCommand::UpdateCapturePoint(0)).mutated);
        ed.session.as_mut().unwrap().signal_timings[0].phase_duration = "35".into();
        assert!(ed.apply_command(EditorCommand::UpdateSignalTiming(0)).mutated);
        // 非法值（结束早于开始）被拒且不改模型。
        ed.session.as_mut().unwrap().car_inputs[0].end_time = "-1".into();
        let before = ed.session.as_ref().unwrap().model.car_inputs()[0].clone();
        let out = ed.apply_command(EditorCommand::UpdateCarInput(0));
        assert!(!out.mutated);
        assert!(ed.error.is_some());
        assert_eq!(ed.session.as_ref().unwrap().model.car_inputs()[0], before);
        ed.session.as_mut().unwrap().car_inputs[0].end_time = "3600".into();

        // 差异行覆盖三类新增。
        let diff = ed.diff_lines();
        assert!(diff.iter().any(|l| l.contains("车辆输入 新增")), "{diff:?}");
        assert!(diff.iter().any(|l| l.contains("采集点 新增")), "{diff:?}");
        assert!(diff.iter().any(|l| l.contains("信号配时 新增")), "{diff:?}");

        // 保存写盘并读回。
        ed.save().unwrap();
        let saved = std::fs::read_to_string(&p).unwrap();
        assert!(saved.contains("<carInputs>") && saved.contains("volume=\"321\""), "{saved}");
        assert!(saved.contains("<dataCapturePoints>") && saved.contains("location=\"25.5\""), "{saved}");
        assert!(saved.contains("<signalTimings>") && saved.contains("phaseDuration=\"35\""), "{saved}");
        let loaded = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(loaded.car_inputs()[0].cino, 5);
        assert_eq!(loaded.capture_points()[0].location, 25.5);
        assert_eq!(loaded.signal_timings()[0].phase_duration, 35);

        // 保存后基线刷新：再改单个字段，差异行应精确到该字段。
        ed.session.as_mut().unwrap().car_inputs[0].volume = "400".into();
        assert!(ed.apply_command(EditorCommand::UpdateCarInput(0)).mutated);
        let diff = ed.diff_lines();
        assert!(diff.iter().any(|l| l.contains("车辆输入 #1 流量: 321 → 400")), "{diff:?}");
        assert!(!diff.iter().any(|l| l.contains("采集点")), "未改的表不应出现在差异里: {diff:?}");

        // 删除后撤销恢复（模型里重新出现）；撤销快照由 UI 帧末压栈，这里手工模拟。
        let before_remove = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.apply_command(EditorCommand::RemoveCarInput(0)).mutated);
        ed.session.as_mut().unwrap().push_undo(before_remove);
        assert!(ed.session.as_ref().unwrap().model.car_inputs().is_empty());
        assert!(ed.apply_command(EditorCommand::Undo).history_barrier);
        assert_eq!(ed.session.as_ref().unwrap().model.car_inputs().len(), 1);
        assert_eq!(ed.session.as_ref().unwrap().car_inputs.len(), 1);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn signal_timing_xml_import_export_commands_roundtrip_and_reject_without_side_effects() {
        let p = temp_file_with("signal_timing_io_base", &mini_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(ed.session.as_ref().unwrap().signal_timings.is_empty());

        let import_path = temp_file_with(
            "signal_timing_io_import",
            r#"<?xml version="1.0" encoding="UTF-8"?><root><signalTimings><signalTiming nodeId="2" phaseNo="1" phaseName="A&amp;B" phaseState="GGR" nxtPhaseState="2" phaseDuration="20" offset="1"/><signalTiming nodeId="2" phaseNo="2" phaseName="B" phaseState="GGG" pedPhaseState="r" nxtPhaseState="1" phaseDuration="30" offset="0"/></signalTimings></root>"#,
        );
        let doc_before = ed.session.as_ref().unwrap().model.doc().to_xml();

        // 导入失败（缺必填属性）不修改表/文档、不产生撤销步骤。
        let bad_import = temp_file_with(
            "signal_timing_io_bad",
            r#"<root><signalTimings><signalTiming nodeId="2" phaseNo="1" phaseName="x" phaseState="G" phaseDuration="5"/></signalTimings></root>"#,
        );
        let outcome = ed.apply_command(EditorCommand::ImportSignalTimingXml(
            bad_import.to_string_lossy().into_owned(),
        ));
        assert!(!outcome.history_barrier);
        assert!(ed.error.is_some());
        assert!(ed.session.as_ref().unwrap().signal_timings.is_empty());
        assert_eq!(ed.session.as_ref().unwrap().model.doc().to_xml(), doc_before);
        assert!(!ed.dirty());
        assert!(!ed.can_undo());

        // 导入成功：表/草稿更新、标脏、可撤销。
        let outcome = ed.apply_command(EditorCommand::ImportSignalTimingXml(
            import_path.to_string_lossy().into_owned(),
        ));
        assert!(outcome.history_barrier, "导入成功应压入撤销步骤: {:?}", ed.error);
        assert!(ed.error.is_none(), "{:?}", ed.error);
        assert!(ed
            .message
            .as_deref()
            .is_some_and(|m| m.contains("已导入信号配时 2 条")));
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.signal_timings().len(), 2);
            assert_eq!(s.signal_timings.len(), 2);
            assert_eq!(s.signal_timings[0].phase_name, "A&B");
            assert_eq!(s.signal_timings[0].node_id, "2");
            assert_eq!(s.signal_timings[1].ped_phase_state, "r");
        }
        assert!(ed.dirty());
        assert!(ed.can_undo());
        // 撤销恢复空表与旧文档
        assert!(ed.apply_command(EditorCommand::Undo).history_barrier);
        assert!(ed.session.as_ref().unwrap().signal_timings.is_empty());
        assert_eq!(ed.session.as_ref().unwrap().model.doc().to_xml(), doc_before);

        // 空表导出被拒绝
        let empty_export = temp_file_with("signal_timing_io_empty_export", "");
        let out = ed.apply_command(EditorCommand::ExportSignalTimingXml(
            empty_export.to_string_lossy().into_owned(),
        ));
        assert!(!out.history_barrier);
        assert!(ed
            .error
            .as_deref()
            .is_some_and(|e| e.contains("没有可导出")));

        // 重新导入后导出成功，且导出内容可被新编辑器导入往返
        assert!(ed
            .apply_command(EditorCommand::ImportSignalTimingXml(
                import_path.to_string_lossy().into_owned()
            ))
            .history_barrier);
        // 目标已存在（含当前路网文件）必须拒绝覆盖且不改磁盘
        let existing = temp_file_with("signal_timing_io_existing", "keep-me");
        let out = ed.apply_command(EditorCommand::ExportSignalTimingXml(
            existing.to_string_lossy().into_owned(),
        ));
        assert!(!out.history_barrier);
        assert!(ed
            .error
            .as_deref()
            .is_some_and(|e| e.contains("拒绝覆盖")));
        assert_eq!(std::fs::read_to_string(&existing).unwrap(), "keep-me");
        let out = ed.apply_command(EditorCommand::ExportSignalTimingXml(
            p.to_string_lossy().into_owned(),
        ));
        assert!(!out.history_barrier);
        assert!(ed.error.is_some());
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            mini_xml(),
            "导出不能覆盖当前路网文件"
        );

        let export_path = std::env::temp_dir().join(format!(
            "liikesim_road_editor_signal_export_{}_{}.xml",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(!export_path.exists());
        let export_str = export_path.to_string_lossy().into_owned();
        let outcome = ed.apply_command(EditorCommand::ExportSignalTimingXml(export_str.clone()));
        assert!(!outcome.history_barrier);
        assert!(ed.error.is_none(), "{:?}", ed.error);
        let exported = std::fs::read_to_string(&export_path).unwrap();
        assert!(
            exported.starts_with(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<root>\n  <signalTimings>\n"
            ),
            "{exported}"
        );
        assert!(exported.contains("phaseName=\"A&amp;B\""), "{exported}");
        assert!(exported.contains("phaseDuration=\"20\""), "{exported}");
        assert!(ed
            .message
            .as_deref()
            .is_some_and(|m| m.contains("已导出信号配时 XML")));

        let p2 = temp_file_with("signal_timing_io_base2", &mini_xml());
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        assert!(ed2
            .apply_command(EditorCommand::ImportSignalTimingXml(export_str))
            .history_barrier);
        assert_eq!(
            ed2.session.as_ref().unwrap().model.signal_timings(),
            ed.session.as_ref().unwrap().model.signal_timings()
        );

        for file in [
            p,
            import_path,
            bad_import,
            export_path,
            empty_export,
            existing,
            p2,
        ] {
            let _ = std::fs::remove_file(file);
        }
    }

    #[test]
    fn car_route_and_static_route_tables_roundtrip_with_undo_diff_and_save() {
        let p = temp_file_with("car_routes_base", &mini_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(ed.session.as_ref().unwrap().car_routes.is_empty());
        fn static_volume(ed: &RoadEditor) -> Option<i32> {
            ed.session
                .as_ref()?
                .model
                .static_car_routes(0)
                .and_then(|routes| routes.first())
                .map(|route| route.volume)
        }

        // 新增父车辆路径（默认 roadNo=1 在 mini_xml 存在）
        ed.session.as_mut().unwrap().new_car_route.cr_name = "路径A".into();
        ed.session.as_mut().unwrap().new_car_route.location = "12.5".into();
        let out = ed.apply_command(EditorCommand::AddCarRoute);
        assert!(out.mutated, "新增车辆路径应成功: {:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.car_routes.len(), 1);
            assert_eq!(s.model.car_routes().len(), 1);
            assert_eq!(s.model.car_routes()[0].cr_name, "路径A");
            assert_eq!(s.model.car_routes()[0].location, 12.5);
        }
        assert!(ed.dirty());
        // 模拟 UI 帧末压入撤销快照
        let snapshot = ed.session.as_ref().unwrap().snapshot();
        ed.session.as_mut().unwrap().push_undo(snapshot);

        // 失败路径：重复编号 / 路段不存在均拒绝，模型与草稿表不变。
        {
            let s = ed.session.as_mut().unwrap();
            s.new_car_route.car_route_no = "1".into();
            s.new_car_route.cr_name = "重复".into();
            s.new_car_route.road_no = "1".into();
        }
        let out = ed.apply_command(EditorCommand::AddCarRoute);
        assert!(!out.mutated && ed.error.is_some(), "重复 carRouteNo 应拒绝");
        assert_eq!(ed.session.as_ref().unwrap().model.car_routes().len(), 1);
        {
            let s = ed.session.as_mut().unwrap();
            s.new_car_route.car_route_no = "2".into();
            s.new_car_route.road_no = "99".into();
        }
        let out = ed.apply_command(EditorCommand::AddCarRoute);
        assert!(!out.mutated && ed.error.is_some(), "不存在路段应拒绝");
        assert_eq!(ed.session.as_ref().unwrap().model.car_routes().len(), 1);
        assert_eq!(ed.session.as_ref().unwrap().car_routes.len(), 1);

        // 新增静态子路径（car_route_no 自动取父编号 1）
        {
            let s = ed.session.as_mut().unwrap();
            s.car_routes[0].new_static.scr_name = "静态A".into();
            s.car_routes[0].new_static.des_road_no = "1".into();
            s.car_routes[0].new_static.volume = "100".into();
        }
        let out = ed.apply_command(EditorCommand::AddStaticCarRoute(0));
        assert!(out.mutated, "新增静态路径应成功: {:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.car_routes[0].statics.len(), 1);
            assert_eq!(s.model.static_car_routes(0).unwrap().len(), 1);
            assert_eq!(s.model.static_car_routes(0).unwrap()[0].scr_name, "静态A");
            assert_eq!(s.model.static_car_routes(0).unwrap()[0].car_route_no, 1);
        }
        let diff = ed.diff_lines();
        assert!(diff.iter().any(|l| l.contains("车辆路径 新增")), "{diff:?}");
        assert!(diff.iter().any(|l| l.contains("静态车辆路径 新增")), "{diff:?}");
        let snapshot = ed.session.as_ref().unwrap().snapshot();
        ed.session.as_mut().unwrap().push_undo(snapshot);

        // 更新父编号 1→5：草稿子行同步，静态子 carRouteNo 级联
        {
            let s = ed.session.as_mut().unwrap();
            s.car_routes[0].car_route_no = "5".into();
        }
        let out = ed.apply_command(EditorCommand::UpdateCarRoute(0));
        assert!(out.mutated, "更新车辆路径应成功: {:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.car_routes()[0].car_route_no, 5);
            assert_eq!(s.car_routes[0].statics[0].car_route_no, "5");
            assert_eq!(s.model.static_car_routes(0).unwrap()[0].car_route_no, 5);
        }
        let snapshot = ed.session.as_ref().unwrap().snapshot();
        ed.session.as_mut().unwrap().push_undo(snapshot);

        // 更新静态子流量；失败输入不改模型
        {
            let s = ed.session.as_mut().unwrap();
            s.car_routes[0].statics[0].volume = "60".into();
        }
        let out = ed.apply_command(EditorCommand::UpdateStaticCarRoute(0, 0));
        assert!(out.mutated, "更新静态路径应成功: {:?}", ed.error);
        assert_eq!(static_volume(&ed), Some(60));
        let snapshot = ed.session.as_ref().unwrap().snapshot();
        ed.session.as_mut().unwrap().push_undo(snapshot);
        {
            let s = ed.session.as_mut().unwrap();
            s.car_routes[0].statics[0].volume = "101".into();
        }
        let out = ed.apply_command(EditorCommand::UpdateStaticCarRoute(0, 0));
        assert!(out.mutated, "raw volume>100 应可编辑（保序语义）: {:?}", ed.error);
        assert_eq!(static_volume(&ed), Some(101));
        {
            let s = ed.session.as_mut().unwrap();
            s.car_routes[0].statics[0].volume = "60".into();
        }
        let out = ed.apply_command(EditorCommand::UpdateStaticCarRoute(0, 0));
        assert!(out.mutated, "恢复 volume=60 应成功: {:?}", ed.error);
        assert_eq!(static_volume(&ed), Some(60));
        {
            let s = ed.session.as_mut().unwrap();
            s.car_routes[0].statics[0].des_road_no = "99".into();
        }
        let out = ed.apply_command(EditorCommand::UpdateStaticCarRoute(0, 0));
        assert!(!out.mutated && ed.error.is_some(), "静态路径引用不存在路段应拒绝");
        {
            let s = ed.session.as_mut().unwrap();
            s.car_routes[0].statics[0].des_road_no = "1".into();
        }

        // 删除前保存并读回：持久化结构与未知 XML 保留
        ed.save().unwrap();
        let loaded = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(loaded.car_routes().len(), 1);
        assert_eq!(loaded.car_routes()[0].car_route_no, 5);
        assert_eq!(loaded.car_routes()[0].cr_name, "路径A");
        assert_eq!(loaded.static_car_routes(0).unwrap().len(), 1);
        assert_eq!(loaded.static_car_routes(0).unwrap()[0].volume, 60);
        let saved = std::fs::read_to_string(&p).unwrap();
        assert!(saved.contains("<carRoutes>") && saved.contains("carRouteNo=\"5\""), "{saved}");
        assert!(saved.contains("<staticCarRoutes") && saved.contains("carRouteNo=\"5\""), "{saved}");

        // 删除静态与父并撤销恢复
        let before_remove = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.apply_command(EditorCommand::RemoveStaticCarRoute(0, 0)).mutated);
        assert!(ed.session.as_ref().unwrap().model.static_car_routes(0).unwrap().is_empty());
        ed.session.as_mut().unwrap().push_undo(before_remove);
        assert!(ed.apply_command(EditorCommand::Undo).history_barrier);
        assert_eq!(ed.session.as_ref().unwrap().model.static_car_routes(0).unwrap().len(), 1);

        let before_parent_remove = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.apply_command(EditorCommand::RemoveCarRoute(0)).mutated);
        assert!(ed.session.as_ref().unwrap().model.car_routes().is_empty());
        ed.session.as_mut().unwrap().push_undo(before_parent_remove);
        assert!(ed.apply_command(EditorCommand::Undo).history_barrier);
        assert_eq!(ed.session.as_ref().unwrap().model.car_routes().len(), 1);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn car_route_ui_section_renders_headless_when_open() {
        let xml = mini_xml().replace(
            "</root>",
            r#"<carRoutes><carRoute carRouteNo="1" crName="路径A" roadNo="1" location="5" carClass="" allCarType="false" nodeId="0"><staticCarRoutes staticCarRouteNo="1" scrName="静态A" carRouteNo="1" desRoadNo="1" location="10" volume="100" nodeId="0"/></carRoute></carRoutes></root>"#,
        );
        let p = temp_file_with("car_route_ui", &xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.session.as_mut().unwrap().car_route_pick = true;
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        ));
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let id = ui.make_persistent_id("road_editor_car_routes");
                let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
                    ui.ctx(),
                    id,
                    false,
                );
                state.set_open(true);
                state.store(ui.ctx());
                let _ = ed.ui(ui);
            });
        });
        assert_eq!(ed.session.as_ref().unwrap().car_routes.len(), 1);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn car_route_diff_matches_by_number_and_does_not_shift_children_after_delete() {
        let xml = mini_xml().replace(
            "</root>",
            r#"<carRoutes>
              <carRoute carRouteNo="1" crName="路径1" roadNo="1" location="5" carClass="" allCarType="false" nodeId="0">
                <staticCarRoutes staticCarRouteNo="1" scrName="静态1" carRouteNo="1" desRoadNo="1" location="10" volume="100" nodeId="0"/>
              </carRoute>
              <carRoute carRouteNo="2" crName="路径2" roadNo="1" location="20" carClass="" allCarType="false" nodeId="0">
                <staticCarRoutes staticCarRouteNo="1" scrName="静态2" carRouteNo="2" desRoadNo="1" location="30" volume="100" nodeId="0"/>
              </carRoute>
            </carRoutes></root>"#,
        );
        let p = temp_file_with("car_route_diff", &xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let out = ed.apply_command(EditorCommand::RemoveCarRoute(0));
        assert!(out.mutated, "删除第一父应成功: {:?}", ed.error);
        let diff = ed.diff_lines();
        assert!(
            diff.iter().any(|l| l.contains("车辆路径 删除 编号1")),
            "{diff:?}"
        );
        assert!(
            diff.iter()
                .any(|l| l.contains("静态车辆路径 删除 父编号1 编号1")),
            "{diff:?}"
        );
        assert!(
            !diff.iter().any(|l| l.contains("车辆路径 修改")),
            "删父后剩余父不应被误报修改: {diff:?}"
        );
        assert!(
            !diff.iter().any(|l| l.contains("静态车辆路径 修改")),
            "删父后剩余子表不应被误报修改: {diff:?}"
        );
        let _ = std::fs::remove_file(p);
    }

    fn canvas_xml() -> String {
        r#"<?xml version="1.0" encoding="UTF-8"?><root><routes>
          <route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="10.0" roadLevel="1" typeId="10" upNodeId="0" downNodeId="11" geom="[0,0,0;100,0,0]"/>
          <route roadNo="2" capacity="10" name="B" desp="d" laneNum="1" length="100.0" width="10.0" roadLevel="1" typeId="10" upNodeId="11" downNodeId="22" geom="[100,0,0;200,0,0]"/>
          <route roadNo="3" capacity="10" name="C" desp="d" laneNum="1" length="100.0" width="10.0" roadLevel="1" typeId="6" upNodeId="22" downNodeId="33" geom="[0,100,0;100,100,0]"/>
        </routes><lanes>
          <lane roadsegId="1" laneNo="1" nodeId="11" speed="20.0" width="10.0" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/>
          <lane roadsegId="2" laneNo="1" nodeId="22" speed="20.0" width="10.0" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/>
          <lane roadsegId="3" laneNo="1" nodeId="33" speed="20.0" width="10.0" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/>
        </lanes></root>"#.to_string()
    }

    fn canvas_static_view() -> StaticView {
        use liikesim_rs::sim::view::{Bounds, LaneView, RoadView, VIEW_SCHEMA_VERSION};
        let lane = |line: Vec<[f64; 2]>| LaneView {
            no: 1,
            width: 10.0,
            speed: 20.0,
            acceleration: false,
            node_id: 0,
            centerline: line.clone(),
            left_edge: line.clone(),
            right_edge: line,
            solid_left: Vec::new(),
            solid_right: Vec::new(),
        };
        StaticView {
            schema_version: VIEW_SCHEMA_VERSION,
            dt: 0.1,
            end_time: 100.0,
            bounds: Bounds {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 200.0,
                max_y: 100.0,
            },
            roads: vec![
                RoadView {
                    edge: 1,
                    name: "A".into(),
                    length: 100.0,
                    width: 10.0,
                    speed_limit: 20.0,
                    lanes: vec![lane(vec![[0.0, 0.0], [100.0, 0.0]])],
                },
                RoadView {
                    edge: 2,
                    name: "B".into(),
                    length: 100.0,
                    width: 10.0,
                    speed_limit: 20.0,
                    lanes: vec![lane(vec![[100.0, 0.0], [200.0, 0.0]])],
                },
                RoadView {
                    edge: 3,
                    name: "C".into(),
                    length: 100.0,
                    width: 10.0,
                    speed_limit: 20.0,
                    lanes: vec![lane(vec![[0.0, 100.0], [100.0, 100.0]])],
                },
            ],
            connectors: Vec::new(),
            nodes: Vec::new(),
            signals: Vec::new(),
            rsu: None,
            vehicle_types: Vec::new(),
            capture_points: Vec::new(),
        }
    }

    #[test]
    fn pick_road_location_uses_nearest_lane_arc_length_and_radius() {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0));
        let camera = Camera {
            center_x: 50.0,
            center_y: 0.0,
            scale: 2.0,
        };
        let view = canvas_static_view();
        let at = |x: f64, y: f64| camera.world_to_screen([x, y], rect);
        let (road, location) =
            pick_road_location(&camera, rect, &view, at(25.0, 0.0), 12.0).expect("命中路段 1");
        assert_eq!(road, 1);
        assert!((location - 25.0).abs() < 1e-6, "location={location}");
        let (road, location) =
            pick_road_location(&camera, rect, &view, at(125.0, 0.0), 12.0).expect("命中路段 2");
        assert_eq!(road, 2);
        assert!((location - 25.0).abs() < 1e-6);
        assert!(pick_road_location(&camera, rect, &view, at(25.0, 10.0), 12.0).is_none());
        let (road, location) =
            pick_road_location(&camera, rect, &view, at(25.0, 10.0), 24.0).expect("24px 内命中");
        assert_eq!(road, 1);
        assert!((location - 25.0).abs() < 1e-6);
        assert!(pick_road_location(&camera, rect, &view, at(25.0, 30.0), 24.0).is_none());
        let empty = StaticView {
            roads: Vec::new(),
            ..canvas_static_view()
        };
        assert!(pick_road_location(&camera, rect, &empty, at(25.0, 0.0), 12.0).is_none());
    }

    #[test]
    fn pick_road_location_projects_outer_lane_hit_onto_primary_lane() {
        use liikesim_rs::sim::view::{LaneView, RoadView};
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0));
        let camera = Camera {
            center_x: 250.0,
            center_y: 80.0,
            scale: 2.0,
        };
        let lane = |no: i32, line: Vec<[f64; 2]>| LaneView {
            no,
            width: 10.0,
            speed: 20.0,
            acceleration: false,
            node_id: 0,
            centerline: line.clone(),
            left_edge: line.clone(),
            right_edge: line,
            solid_left: Vec::new(),
            solid_right: Vec::new(),
        };
        let mut view = canvas_static_view();
        view.roads.push(RoadView {
            edge: 4,
            name: "弯道".into(),
            length: 100.0,
            width: 10.0,
            speed_limit: 20.0,
            lanes: vec![
                lane(1, vec![[200.0, 0.0], [300.0, 0.0]]),
                // 外侧车道中心线长 > 首条车道总长，点击中点若按命中车道算 location=130 > 100。
                lane(2, vec![[200.0, 0.0], [250.0, 120.0], [300.0, 0.0]]),
            ],
        });
        let pointer = camera.world_to_screen([250.0, 120.0], rect);
        let (road, location) =
            pick_road_location(&camera, rect, &view, pointer, 12.0).expect("命中弯道外车道");
        assert_eq!(road, 4);
        assert!((location - 50.0).abs() < 1e-6, "location={location}");
        assert!(location <= 100.0);

        // 用该 location 画叠加层应实际绘制（不再因超过首条车道总长被 skipped）。
        let state = CanvasCarRouteState {
            car_routes: vec![CarRouteEdit {
                car_route_no: 1,
                cr_name: "路径".into(),
                road_no: 4,
                location,
                car_class: String::new(),
                all_car_type: false,
                node_id: 0,
            }],
            static_routes: vec![Vec::new()],
            picking: true,
            active_parent: None,
        };
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(rect);
        let mut stats = (0usize, 0usize);
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            let (_response, painter) = ui.allocate_painter(rect.size(), egui::Sense::hover());
            stats = draw_car_route_overlay(&painter, &camera, rect, &view, &state);
        });
        assert_eq!(stats, (1, 0), "多车道命中后 location 投影到首条车道应可绘制");
    }

    #[test]
    fn canvas_tool_toggles_default_off_and_are_ui_state_not_in_snapshot() {
        let p = temp_file_with("canvas_toggles", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        assert!(!ed.car_route_marker_edit_enabled(), "无会话默认关闭");
        assert!(!ed.canvas_rsu_add_enabled(), "无会话默认关闭");
        ed.open_path(&p).unwrap();
        assert!(!ed.car_route_marker_edit_enabled(), "新会话默认关闭标记编辑");
        assert!(!ed.canvas_rsu_add_enabled(), "新会话默认关闭画布新增 RSU");
        let before = ed.session.as_ref().unwrap().snapshot().to_json();
        ed.set_car_route_marker_edit(true);
        ed.set_canvas_rsu_add(true);
        assert!(ed.car_route_marker_edit_enabled());
        assert!(ed.canvas_rsu_add_enabled());
        let after = ed.session.as_ref().unwrap().snapshot().to_json();
        assert_eq!(before, after, "UI 开关不进撤销/持久化快照");
        // 三个画布开关彼此独立：关标记编辑不关画布选线与右键新增 RSU。
        ed.set_car_route_picking(true);
        ed.set_car_route_marker_edit(false);
        assert!(!ed.car_route_marker_edit_enabled());
        assert!(ed.car_route_picking_enabled());
        assert!(ed.canvas_rsu_add_enabled());
        // 无会话时置位是空操作（保持关闭、不 panic）。
        let mut empty = RoadEditor::default();
        empty.set_car_route_marker_edit(true);
        empty.set_canvas_rsu_add(true);
        assert!(!empty.car_route_marker_edit_enabled());
        assert!(!empty.canvas_rsu_add_enabled());
        // 持久化恢复（restored 构造）后两个开关回到默认关闭。
        ed.set_car_route_marker_edit(true);
        ed.set_canvas_rsu_add(true);
        let session_file = temp_file_with("canvas_toggles_session", "");
        ed.persist_to(&session_file).expect("写会话快照");
        let mut restored = RoadEditor::default();
        assert!(matches!(
            restored.restore_from(&session_file),
            RestoreOutcome::Restored { .. }
        ));
        assert!(
            !restored.car_route_marker_edit_enabled(),
            "恢复会话不保留标记编辑开关"
        );
        assert!(
            !restored.canvas_rsu_add_enabled(),
            "恢复会话不保留右键新增 RSU 开关"
        );
        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_file(session_file);
    }

    #[test]
    fn canvas_add_rsu_at_creates_rsu_with_defaults_and_rejects_duplicate() {
        let p = temp_file_with("canvas_add_rsu", &canvas_xml());
        let mut ed = RoadEditor::default();
        // 无会话：拒绝并记错误。
        assert!(ed.canvas_add_rsu_at(1.0, 2.0, Some(1)).is_err());
        assert!(ed.error.is_some());
        ed.open_path(&p).unwrap();
        // 坐标非有限：拒绝且不建 RSU。
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(ed.canvas_add_rsu_at(bad, 20.0, Some(1)).is_err());
            assert!(ed.canvas_add_rsu_at(10.0, bad, Some(1)).is_err());
        }
        assert!(
            ed.session.as_ref().unwrap().model.rsu().is_none(),
            "非法坐标不应创建 RSU"
        );
        // 路段不存在：拒绝且不建 RSU。
        assert!(ed.canvas_add_rsu_at(10.0, 20.0, Some(99)).is_err());
        assert!(
            ed.error.as_deref().is_some_and(|err| err.contains("99")),
            "错误应含路段号: {:?}",
            ed.error
        );
        assert!(ed.session.as_ref().unwrap().model.rsu().is_none());

        // 正常新增：默认名称/编号/半径/启用与传入坐标、路段。
        ed.canvas_add_rsu_at(10.0, 20.0, Some(1)).expect("新增主 RSU");
        let rsu = ed
            .session
            .as_ref()
            .unwrap()
            .model
            .rsu()
            .cloned()
            .expect("模型应有主 RSU");
        assert_eq!(rsu.name, "RSU_1");
        assert_eq!(rsu.rsu_no, 1);
        assert_eq!(rsu.x, 10.0);
        assert_eq!(rsu.y, 20.0);
        assert_eq!(rsu.radius, 200.0);
        assert_eq!(rsu.road_no, 1);
        assert!(rsu.enabled);
        assert!(
            ed.diff_lines().iter().any(|line| line.contains("RSU 新增")),
            "{:?}",
            ed.diff_lines()
        );
        // 已存在主 RSU：拒绝且不覆盖。
        let err = ed
            .canvas_add_rsu_at(15.0, 25.0, Some(1))
            .expect_err("已存在主 RSU 应拒绝");
        assert!(err.contains("已存在"), "错误应含「已存在」: {err}");
        let rsu = ed.session.as_ref().unwrap().model.rsu().cloned().unwrap();
        assert_eq!(rsu.x, 10.0, "重复拒绝不覆盖已有 RSU");
        assert_eq!(rsu.y, 20.0);
        // 撤销后 RSU 消失（模型与草稿行都回到无 RSU）。
        assert!(ed.undo(), "新增 RSU 应可一步撤销");
        assert!(ed.session.as_ref().unwrap().model.rsu().is_none());
        assert!(ed.session.as_ref().unwrap().rsu.is_none());
        // road_no=None：回落第一条路段。
        ed.canvas_add_rsu_at(1.0, 2.0, None)
            .expect("road_no=None 应回落第一条路段");
        let rsu = ed.session.as_ref().unwrap().model.rsu().cloned().unwrap();
        assert_eq!(rsu.road_no, 1, "回落第一条路段");
        assert_eq!(rsu.x, 1.0);
        assert_eq!(rsu.y, 2.0);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn pick_car_route_marker_hits_parent_and_static_with_nearest() {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0));
        let camera = Camera {
            center_x: 50.0,
            center_y: 0.0,
            scale: 2.0,
        };
        let view = canvas_static_view();
        let at = |x: f64, y: f64| camera.world_to_screen([x, y], rect);
        let parent_edit = |road_no: i32, location: f64| CarRouteEdit {
            car_route_no: 5,
            cr_name: "路径A".into(),
            road_no,
            location,
            car_class: String::new(),
            all_car_type: false,
            node_id: 0,
        };
        let static_edit = |des_road_no: i32, location: f64| StaticCarRouteEdit {
            static_car_route_no: 1,
            scr_name: "静态A".into(),
            car_route_no: 5,
            des_road_no,
            location,
            volume: 100,
            node_id: 0,
        };
        // 父标记：路段 1 里程 25 ⇒ 世界 (25,0)；静态标记：路段 2 里程 25 ⇒ 世界 (125,0)。
        let state = CanvasCarRouteState {
            car_routes: vec![parent_edit(1, 25.0)],
            static_routes: vec![vec![static_edit(2, 25.0)]],
            picking: false,
            active_parent: None,
        };
        assert_eq!(
            pick_car_route_marker(&camera, rect, &view, &state, at(25.0, 0.0), 12.0),
            Some(CarRouteMarkerRef {
                parent_index: 0,
                static_index: None,
            })
        );
        assert_eq!(
            pick_car_route_marker(&camera, rect, &view, &state, at(125.0, 0.0), 12.0),
            Some(CarRouteMarkerRef {
                parent_index: 0,
                static_index: Some(0),
            })
        );
        // 屏幕偏移 9 px：仍在 12 px 半径内；偏移 20 px：半径外（不命中）。
        assert_eq!(
            pick_car_route_marker(
                &camera,
                rect,
                &view,
                &state,
                at(25.0, 0.0) + egui::vec2(0.0, 9.0),
                12.0
            ),
            Some(CarRouteMarkerRef {
                parent_index: 0,
                static_index: None,
            })
        );
        assert!(
            pick_car_route_marker(&camera, rect, &view, &state, at(25.0, 10.0), 12.0).is_none(),
            "20 px 偏移超出 12 px 半径"
        );
        // 半径非法 ⇒ 恒不命中。
        for radius in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(
                pick_car_route_marker(&camera, rect, &view, &state, at(25.0, 0.0), radius)
                    .is_none(),
                "radius={radius} 应返回 None"
            );
        }
        // 静态更近 ⇒ 静态胜（父在里程 25、静态在里程 30，相差 10 px，指针落在静态上）。
        let nearer_static = CanvasCarRouteState {
            car_routes: vec![parent_edit(1, 25.0)],
            static_routes: vec![vec![static_edit(1, 30.0)]],
            picking: false,
            active_parent: None,
        };
        assert_eq!(
            pick_car_route_marker(&camera, rect, &view, &nearer_static, at(30.0, 0.0), 12.0),
            Some(CarRouteMarkerRef {
                parent_index: 0,
                static_index: Some(0),
            })
        );
        // 同点重合 ⇒ 父优先（父是删除整条路径的操作）。
        let coincident = CanvasCarRouteState {
            car_routes: vec![parent_edit(1, 25.0)],
            static_routes: vec![vec![static_edit(1, 25.0)]],
            picking: false,
            active_parent: None,
        };
        assert_eq!(
            pick_car_route_marker(&camera, rect, &view, &coincident, at(25.0, 0.0), 12.0),
            Some(CarRouteMarkerRef {
                parent_index: 0,
                static_index: None,
            })
        );
        // 跨父同距：父 1 与其同点静态；父 0 在别处 —— 全局「同距父优先」应选父 1（review-185 F2）。
        let cross_parent_tie = CanvasCarRouteState {
            car_routes: vec![parent_edit(1, 10.0), parent_edit(1, 25.0)],
            static_routes: vec![vec![static_edit(1, 25.0)], Vec::new()],
            picking: false,
            active_parent: None,
        };
        assert_eq!(
            pick_car_route_marker(&camera, rect, &view, &cross_parent_tie, at(25.0, 0.0), 12.0),
            Some(CarRouteMarkerRef {
                parent_index: 1,
                static_index: None,
            }),
            "同距父优先必须跨父生效"
        );
        // 非法标记（无此路段 / 非有限里程）跳过而不是 panic。
        let invalid = CanvasCarRouteState {
            car_routes: vec![parent_edit(99, 25.0), parent_edit(1, f64::NAN)],
            static_routes: vec![vec![static_edit(1, -1.0)], Vec::new()],
            picking: false,
            active_parent: None,
        };
        assert!(pick_car_route_marker(&camera, rect, &view, &invalid, at(25.0, 0.0), 12.0).is_none());
        // 空状态 + 空视图（函数不依赖会话）。
        let empty = StaticView {
            roads: Vec::new(),
            ..canvas_static_view()
        };
        assert!(
            pick_car_route_marker(&camera, rect, &empty, &coincident, at(25.0, 0.0), 12.0)
                .is_none()
        );
    }

    /// 车辆路径夹具：父 `carRouteNo=5` 起点在路段 1 里程 11，静态 `staticCarRouteNo=1` 终点在路段 1 里程 22。
    fn canvas_car_route_xml() -> String {
        canvas_xml().replace(
            "</root>",
            r#"<carRoutes>
              <carRoute carRouteNo="5" crName="路径A" roadNo="1" location="11" carClass="" allCarType="false" nodeId="0">
                <staticCarRoutes staticCarRouteNo="1" scrName="静态A" carRouteNo="5" desRoadNo="1" location="22" volume="100" nodeId="0"/>
              </carRoute>
            </carRoutes></root>"#,
        )
    }

    #[test]
    fn move_car_route_marker_updates_parent_and_static_with_single_undo() {
        let p = temp_file_with("car_route_marker_move", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let parent = CarRouteMarkerRef {
            parent_index: 0,
            static_index: None,
        };
        let static_marker = CarRouteMarkerRef {
            parent_index: 0,
            static_index: Some(0),
        };

        ed.begin_car_route_marker_drag();
        ed.move_car_route_marker(parent, 2, 33.5, 100.0)
            .expect("移动父标记");
        ed.move_car_route_marker(static_marker, 3, 44.5, 100.0)
            .expect("移动静态标记");
        ed.end_car_route_marker_drag();

        let s = ed.session.as_ref().unwrap();
        let model_parent = &s.model.car_routes()[0];
        assert_eq!(model_parent.road_no, 2, "父 roadNo 应更新");
        assert_eq!(model_parent.location, 33.5, "父 location 应更新");
        assert_eq!(model_parent.car_route_no, 5, "其余父字段不变");
        assert_eq!(model_parent.cr_name, "路径A", "其余父字段不变");
        let model_static = &s.model.static_car_routes(0).unwrap()[0];
        assert_eq!(model_static.des_road_no, 3, "静态 desRoadNo 应更新");
        assert_eq!(model_static.location, 44.5, "静态 location 应更新");
        assert_eq!(model_static.volume, 100, "其余静态字段不变");
        assert_eq!(model_static.car_route_no, 5, "其余静态字段不变");
        assert_eq!(s.car_routes[0].road_no, "2", "父草稿行同步");
        assert_eq!(s.car_routes[0].location, "33.5", "父草稿行同步");
        assert_eq!(s.car_routes[0].statics[0].des_road_no, "3", "静态草稿行同步");
        assert_eq!(s.car_routes[0].statics[0].location, "44.5", "静态草稿行同步");
        assert!(s.draft_dirty, "成功后置 draft_dirty");
        assert!(ed.persist_pending(), "成功后标待持久化");
        assert_eq!(s.undo_stack.len(), 1, "整次拖拽只压一步撤销");

        let diff = ed.diff_lines();
        assert!(
            diff.iter().any(|line| line.contains("车辆路径 修改")),
            "差异应含父路径修改: {diff:?}"
        );
        assert!(
            diff.iter().any(|line| line.contains("静态车辆路径 修改")),
            "差异应含静态路径修改: {diff:?}"
        );

        // 一步撤销同时回退父与静态。
        assert!(ed.undo(), "应可撤销一步");
        let s = ed.session.as_ref().unwrap();
        assert_eq!(s.model.car_routes()[0].road_no, 1);
        assert_eq!(s.model.car_routes()[0].location, 11.0);
        assert_eq!(s.model.static_car_routes(0).unwrap()[0].des_road_no, 1);
        assert_eq!(s.model.static_car_routes(0).unwrap()[0].location, 22.0);
        assert!(ed.diff_lines().is_empty(), "撤销后应回到基线无差异");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn move_car_route_marker_rejects_bad_input_without_mutation() {
        let p = temp_file_with("car_route_marker_bad", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        let parent = CarRouteMarkerRef {
            parent_index: 0,
            static_index: None,
        };
        let static_marker = CarRouteMarkerRef {
            parent_index: 0,
            static_index: Some(0),
        };
        // 路段不存在。
        assert!(ed.move_car_route_marker(parent, 99, 10.0, 100.0).is_err());
        assert!(
            ed.error.as_deref().is_some_and(|err| err.contains("路段")),
            "错误应说明路段不存在: {:?}",
            ed.error
        );
        // location 非有限 / 负数。
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0] {
            assert!(
                ed.move_car_route_marker(parent, 2, bad, 100.0).is_err(),
                "parent location={bad} 应拒绝"
            );
            assert!(
                ed.move_car_route_marker(static_marker, 2, bad, 100.0).is_err(),
                "static location={bad} 应拒绝"
            );
        }
        // 父索引越界 / 静态索引越界。
        assert!(ed
            .move_car_route_marker(
                CarRouteMarkerRef {
                    parent_index: 7,
                    static_index: None,
                },
                2,
                10.0,
                100.0,
            )
            .is_err());
        assert!(ed
            .move_car_route_marker(
                CarRouteMarkerRef {
                    parent_index: 0,
                    static_index: Some(3),
                },
                2,
                10.0,
                100.0,
            )
            .is_err());
        assert!(ed
            .move_car_route_marker(
                CarRouteMarkerRef {
                    parent_index: 9,
                    static_index: Some(0),
                },
                2,
                10.0,
                100.0,
            )
            .is_err());

        let after = ed.session.as_ref().unwrap().snapshot();
        assert_snapshot_equal(&before, &after, "拒绝后应回滚快照");
        assert!(
            ed.session.as_ref().unwrap().undo_stack.is_empty(),
            "失败不压撤销"
        );
        assert!(!ed.persist_pending(), "失败不标待持久化");
        assert!(ed.diff_lines().is_empty(), "失败不产生差异");
        // 无会话：begin/end 为空操作不 panic；move 返回 Err 并记错误。
        let mut empty = RoadEditor::default();
        empty.begin_car_route_marker_drag();
        assert!(empty.move_car_route_marker(parent, 1, 1.0, 100.0).is_err());
        assert!(empty.error.is_some());
        empty.end_car_route_marker_drag();
        assert!(!empty.can_undo(), "无会话不应压撤销");
        let _ = std::fs::remove_file(p);
    }

    /// TD-245：里程超过目标路段折线长 ⇒ 拒绝且不留副作用（否则标记不可见不可拾取）。
    #[test]
    fn move_car_route_marker_rejects_location_beyond_road_length() {
        let p = temp_file_with("car_route_marker_over", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let parent = CarRouteMarkerRef {
            parent_index: 0,
            static_index: None,
        };
        let before = ed.session.as_ref().unwrap().snapshot();
        // 路段 1 折线长 100.0：100.0001 超界。
        let err = ed
            .move_car_route_marker(parent, 1, 100.0001, 100.0)
            .expect_err("超里程必须拒绝");
        assert!(err.contains("里程上界"), "错误应说明上界: {err}");
        let after = ed.session.as_ref().unwrap().snapshot();
        assert_snapshot_equal(&before, &after, "拒绝后应回滚快照");
        assert!(
            ed.session.as_ref().unwrap().undo_stack.is_empty(),
            "失败不压撤销"
        );
        assert!(!ed.persist_pending(), "失败不标待持久化");
        // 边界包含：恰好等于折线长允许。
        ed.move_car_route_marker(parent, 1, 100.0, 100.0)
            .expect("等于上界应允许");
        assert_eq!(
            ed.session.as_ref().unwrap().model.car_routes()[0].location,
            100.0
        );
        let _ = std::fs::remove_file(p);
    }

    /// TD-249：画布准入单点判据 + 右键优先级（选线 > 标记删除 > 新增 RSU）。
    #[test]
    fn canvas_right_click_priority_and_net_admission() {
        let p = temp_file_with("canvas_right_click", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(ed.edits_net(&p), "同一文件应准入");
        assert!(!ed.edits_net(Path::new("other.xml")), "不同文件必须拒绝");
        ed.visible = true;
        assert_eq!(ed.canvas_right_click(), CanvasRightClick::None, "默认无动作");
        ed.set_canvas_rsu_add(true);
        assert_eq!(ed.canvas_right_click(), CanvasRightClick::AddRsu);
        ed.set_car_route_marker_edit(true);
        assert_eq!(
            ed.canvas_right_click(),
            CanvasRightClick::RemoveMarkerThenAddRsu,
            "两个开关同时开启：先删标记、未命中再新增 RSU"
        );
        ed.set_canvas_rsu_add(false);
        assert_eq!(ed.canvas_right_click(), CanvasRightClick::RemoveMarker);
        ed.set_canvas_rsu_add(true);
        ed.set_car_route_picking(true);
        assert_eq!(
            ed.canvas_right_click(),
            CanvasRightClick::PickCarRoute,
            "画布选线优先级最高"
        );
        ed.visible = false;
        assert_eq!(
            ed.canvas_right_click(),
            CanvasRightClick::None,
            "编辑器不可见时一律无动作"
        );
        let _ = std::fs::remove_file(p);
    }

    /// TD-244：两套拖拽会话互相独立，`canvas_drag_active` 反映「任一进行中」。
    #[test]
    fn canvas_drag_sessions_are_independent_and_active_flag_tracks_both() {
        let p = temp_file_with("canvas_drag_sessions", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(!ed.canvas_drag_active(), "初始无拖拽");
        ed.begin_geometry_drag();
        assert!(ed.canvas_drag_active());
        ed.begin_car_route_marker_drag();
        assert!(ed.canvas_drag_active());
        // 结束几何拖拽（未改动 ⇒ 不压撤销），标记拖拽仍在进行。
        ed.end_geometry_drag();
        assert!(ed.canvas_drag_active(), "标记拖拽仍进行中");
        assert!(!ed.can_undo(), "未改动的拖拽不得压撤销");
        ed.end_car_route_marker_drag();
        assert!(!ed.canvas_drag_active(), "两者都结束后复位");
        assert!(!ed.can_undo());
        let _ = std::fs::remove_file(p);
    }

    /// TD-245（review-187 F1）：上界取**渲染/拾取同一份首车道中心线**，不是 `RouteEdit::geom`。
    ///
    /// 反例（review-187 给出）：两车道各 3.5 m、geom 为 10 m + 10 m 直角弯时，`geom` 长 20 m，
    /// 但首车道中心线按顶点法向偏移后约 21.8796 m。用 `geom` 当上界会拒绝合法末端（或反向误放行）。
    #[test]
    fn move_car_route_marker_bound_follows_first_lane_centerline_not_geom() {
        use liikesim_rs::sim::view::{Bounds, LaneView, RoadView, VIEW_SCHEMA_VERSION};
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes>
          <route roadNo="1" capacity="10" name="A" desp="d" laneNum="2" length="20.0" width="7.0" roadLevel="1" typeId="10" upNodeId="0" downNodeId="11" geom="[0,0,0;10,0,0;10,10,0]"/>
        </routes><lanes>
          <lane roadsegId="1" laneNo="1" nodeId="11" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/>
          <lane roadsegId="1" laneNo="2" nodeId="11" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/>
        </lanes><carRoutes>
          <carRoute carRouteNo="5" crName="路径A" roadNo="1" location="5" carClass="" allCarType="false" nodeId="0"/>
        </carRoutes></root>"#;
        let p = temp_file_with("car_route_marker_centerline", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        // 首车道中心线 = geom 顶点沿法向偏移 -1.75（车道 1 在最左）。
        let centerline = vec![[0.0, -1.75], [10.0, -1.75], [11.75, 10.0]];
        let view = StaticView {
            schema_version: VIEW_SCHEMA_VERSION,
            dt: 0.1,
            end_time: 100.0,
            bounds: Bounds {
                min_x: 0.0,
                min_y: -10.0,
                max_x: 20.0,
                max_y: 20.0,
            },
            roads: vec![RoadView {
                edge: 1,
                name: "A".into(),
                length: 20.0,
                width: 7.0,
                speed_limit: 20.0,
                lanes: vec![LaneView {
                    no: 1,
                    width: 3.5,
                    speed: 20.0,
                    acceleration: false,
                    node_id: 0,
                    centerline: centerline.clone(),
                    left_edge: centerline.clone(),
                    right_edge: centerline,
                    solid_left: Vec::new(),
                    solid_right: Vec::new(),
                }],
            }],
            ..canvas_static_view()
        };
        let bound = marker_bound(&view, 1).expect("首车道中心线可算上界");
        assert!(
            (bound - 21.8796).abs() < 1e-3,
            "上界应为首车道中心线折线长 21.8796，实得 {bound}"
        );
        let parent = CarRouteMarkerRef {
            parent_index: 0,
            static_index: None,
        };
        // geom 长只有 20：21.0 在旧实现下会被拒；按中心线上界必须允许。
        ed.move_car_route_marker(parent, 1, 21.0, bound)
            .expect("首车道中心线上的 21.0 必须允许");
        let err = ed
            .move_car_route_marker(parent, 1, bound + 0.01, bound)
            .expect_err("超过中心线上界必须拒绝");
        assert!(err.contains("里程上界"), "{err}");
        let _ = std::fs::remove_file(p);
    }

    /// review-185 F1：移动到与原值相同的位置不得置脏、压撤销或标待持久化。
    #[test]
    fn move_car_route_marker_unchanged_value_is_noop() {
        let p = temp_file_with("car_route_marker_noop", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let s = ed.session.as_ref().unwrap();
        let parent_road = s.model.car_routes()[0].road_no;
        let parent_loc = s.model.car_routes()[0].location;
        let static_road = s.model.static_car_routes(0).unwrap()[0].des_road_no;
        let static_loc = s.model.static_car_routes(0).unwrap()[0].location;
        let parent = CarRouteMarkerRef {
            parent_index: 0,
            static_index: None,
        };
        let static_marker = CarRouteMarkerRef {
            parent_index: 0,
            static_index: Some(0),
        };
        // 拖拽路径：begin → 同值 move → end 不得产生撤销步/脏标记。
        ed.begin_car_route_marker_drag();
        ed.move_car_route_marker(parent, parent_road, parent_loc, 100.0)
            .expect("同值移动应成功");
        ed.move_car_route_marker(static_marker, static_road, static_loc, 100.0)
            .expect("同值移动应成功");
        ed.end_car_route_marker_drag();
        assert!(!ed.can_undo(), "同值拖拽不得压撤销");
        assert!(!ed.dirty(), "同值拖拽不得置脏");
        assert!(!ed.persist_pending(), "同值拖拽不得标待持久化");
        assert!(ed.diff_lines().is_empty(), "同值拖拽不得产生差异");
        // 非拖拽直调同值同样不得压撤销。
        ed.move_car_route_marker(parent, parent_road, parent_loc, 100.0)
            .expect("同值直调应成功");
        assert!(!ed.can_undo(), "同值直调不得压撤销");
        assert!(!ed.dirty());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn remove_car_route_marker_deletes_parent_or_static_with_undo() {
        let p = temp_file_with("car_route_marker_remove", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        // 静态标记：只删该静态路径，父保留；撤销恢复。
        assert!(ed.remove_car_route_marker(CarRouteMarkerRef {
            parent_index: 0,
            static_index: Some(0),
        }));
        let s = ed.session.as_ref().unwrap();
        assert_eq!(s.model.car_routes().len(), 1, "父路径保留");
        assert!(
            s.model.static_car_routes(0).unwrap().is_empty(),
            "静态路径应被删除"
        );
        assert!(s.car_routes[0].statics.is_empty(), "静态草稿行同步删除");
        assert!(ed
            .diff_lines()
            .iter()
            .any(|line| line.contains("静态车辆路径 删除")));
        assert!(ed.undo(), "静态删除应可撤销");
        assert_eq!(
            ed.session.as_ref().unwrap().model.static_car_routes(0).unwrap().len(),
            1
        );
        // 父标记：整条车辆路径（含静态）删除；撤销恢复。
        assert!(ed.remove_car_route_marker(CarRouteMarkerRef {
            parent_index: 0,
            static_index: None,
        }));
        let s = ed.session.as_ref().unwrap();
        assert!(s.model.car_routes().is_empty(), "父路径应被删除");
        assert!(s.car_routes.is_empty(), "父草稿行同步删除");
        assert!(ed
            .diff_lines()
            .iter()
            .any(|line| line.contains("车辆路径 删除")));
        assert!(ed.error.is_none());
        assert!(ed.undo(), "父删除应可撤销");
        let s = ed.session.as_ref().unwrap();
        assert_eq!(s.model.car_routes().len(), 1);
        assert_eq!(s.model.static_car_routes(0).unwrap().len(), 1);
        // 越界索引：返回 false、记 error、模型不变。
        let before = ed.session.as_ref().unwrap().snapshot();
        assert!(!ed.remove_car_route_marker(CarRouteMarkerRef {
            parent_index: 5,
            static_index: None,
        }));
        assert!(ed.error.is_some(), "越界父删除应记错误");
        assert!(!ed.remove_car_route_marker(CarRouteMarkerRef {
            parent_index: 0,
            static_index: Some(2),
        }));
        assert!(ed.error.is_some(), "越界静态删除应记错误");
        let after = ed.session.as_ref().unwrap().snapshot();
        assert_snapshot_equal(&before, &after, "越界删除不应改模型");
        // 未打开路网：返回 false 并记错误。
        let mut empty = RoadEditor::default();
        assert!(!empty.remove_car_route_marker(CarRouteMarkerRef {
            parent_index: 0,
            static_index: None,
        }));
        assert!(empty.error.is_some());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn car_route_canvas_pick_creates_parent_then_static_and_redistributes_volumes() {
        let p = temp_file_with("canvas_pick", &canvas_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(!ed.car_route_picking_enabled());
        assert_eq!(
            ed.canvas_pick_car_route(1, 12.5),
            Err("车辆路径画布选线未启用".to_string())
        );
        ed.session.as_mut().unwrap().car_route_pick = true;
        assert!(ed.car_route_picking_enabled());

        let out = ed.canvas_pick_car_route(1, 12.5).expect("起点创建父");
        assert_eq!(
            out,
            CarRoutePickOutcome::Started { car_route_no: 1 },
            "起点应创建编号 1"
        );
        {
            let s = ed.session.as_ref().unwrap();
            let parent = &s.model.car_routes()[0];
            assert_eq!(parent.car_route_no, 1);
            assert_eq!(parent.cr_name, "车辆路径1");
            assert_eq!(parent.road_no, 1);
            assert_eq!(parent.location, 12.5);
            assert_eq!(parent.node_id, 11, "nodeId 取路段 downNodeId");
            assert!(!parent.all_car_type);
            assert_eq!(parent.car_class, "");
            assert_eq!(s.car_routes.len(), 1);
            assert_eq!(s.car_routes[0].cr_name, "车辆路径1");
            assert_eq!(s.car_route_pick_parent, Some(1));
        }
        let undo_after_parent = ed.session.as_ref().unwrap().undo_stack.len();
        assert_eq!(undo_after_parent, 1);

        assert_eq!(
            ed.canvas_pick_car_route(2, 30.0).expect("新增静态 1"),
            CarRoutePickOutcome::AddedStatic {
                car_route_no: 1,
                static_car_route_no: 1
            }
        );
        {
            let s = ed.session.as_ref().unwrap();
            let statics = s.model.static_car_routes(0).unwrap();
            assert_eq!(statics.len(), 1);
            assert_eq!(statics[0].scr_name, "静态车辆路径1");
            assert_eq!(statics[0].des_road_no, 2);
            assert_eq!(statics[0].location, 30.0);
            assert_eq!(statics[0].volume, 100);
            assert_eq!(statics[0].node_id, 11);
            assert_eq!(s.car_routes[0].statics.len(), 1);
        }
        assert_eq!(
            ed.canvas_pick_car_route(2, 40.0).expect("新增静态 2"),
            CarRoutePickOutcome::AddedStatic {
                car_route_no: 1,
                static_car_route_no: 2
            }
        );
        {
            let s = ed.session.as_ref().unwrap();
            let statics = s.model.static_car_routes(0).unwrap();
            let volumes: Vec<i32> = statics.iter().map(|route| route.volume).collect();
            assert_eq!(volumes, vec![50, 50]);
            let draft: Vec<&str> = s.car_routes[0]
                .statics
                .iter()
                .map(|row| row.volume.as_str())
                .collect();
            assert_eq!(draft, vec!["50", "50"]);
        }
        assert_eq!(
            ed.canvas_pick_car_route(1, 5.0).expect("新增静态 3"),
            CarRoutePickOutcome::AddedStatic {
                car_route_no: 1,
                static_car_route_no: 3
            }
        );
        {
            let s = ed.session.as_ref().unwrap();
            let volumes: Vec<i32> = s
                .model
                .static_car_routes(0)
                .unwrap()
                .iter()
                .map(|route| route.volume)
                .collect();
            assert_eq!(volumes, vec![33, 33, 34], "原版整数平均分配");
        }
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 4);

        // 撤销一步：回到 2 条静态（50/50）且活动父保持；重做恢复 3 条（33/33/34）。
        let out = ed.apply_command(EditorCommand::Undo);
        assert!(out.history_barrier);
        {
            let s = ed.session.as_ref().unwrap();
            let statics = s.model.static_car_routes(0).unwrap();
            assert_eq!(statics.len(), 2);
            assert_eq!(
                statics.iter().map(|route| route.volume).collect::<Vec<_>>(),
                vec![50, 50]
            );
            assert_eq!(s.car_routes[0].statics.len(), 2);
            assert_eq!(s.car_route_pick_parent, Some(1));
        }
        let out = ed.apply_command(EditorCommand::Redo);
        assert!(out.history_barrier);
        assert_eq!(ed.session.as_ref().unwrap().model.static_car_routes(0).unwrap().len(), 3);

        // 保存后读回持久化。
        ed.save().unwrap();
        let loaded = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(loaded.car_routes().len(), 1);
        assert_eq!(loaded.car_routes()[0].car_route_no, 1);
        let statics = loaded.static_car_routes(0).unwrap();
        assert_eq!(statics.len(), 3);
        assert_eq!(statics.iter().map(|route| route.volume).collect::<Vec<_>>(), vec![33, 33, 34]);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn car_route_canvas_pick_rolls_back_when_redistribution_fails() {
        let xml = canvas_xml().replace(
            "</root>",
            r#"<carRoutes><carRoute carRouteNo="1" crName="旧路径" roadNo="1" location="1.0" carClass="" allCarType="false" nodeId="11"><staticCarRoutes staticCarRouteNo="1" scrName="旧静态" carRouteNo="2" desRoadNo="1" location="5.0" volume="100" nodeId="11"/></carRoute></carRoutes></root>"#,
        );
        let p = temp_file_with("canvas_rollback", &xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_mut().unwrap();
            s.car_route_pick = true;
            s.car_route_pick_parent = Some(1);
        }
        let before_xml = ed.session.as_ref().unwrap().model.doc().to_xml();
        let err = ed
            .canvas_pick_car_route(2, 30.0)
            .expect_err("旧静态 carRouteNo 不匹配父，重分配应失败并回滚");
        assert!(err.contains("静态车辆路径"), "{err}");
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.doc().to_xml(), before_xml, "失败后文档必须还原");
            let statics = s.model.static_car_routes(0).unwrap();
            assert_eq!(statics.len(), 1, "新增的静态路径必须回滚");
            assert_eq!(statics[0].scr_name, "旧静态");
            assert_eq!(statics[0].volume, 100);
            assert_eq!(s.car_routes[0].statics.len(), 1);
            assert_eq!(s.car_routes[0].statics[0].volume, "100");
            assert!(!s.dirty());
            assert!(s.undo_stack.is_empty());
            assert_eq!(s.car_route_pick_parent, Some(1));
        }
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn car_route_canvas_pick_rejects_typeid_bad_input_and_keeps_state() {
        let p = temp_file_with("canvas_reject", &canvas_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.session.as_mut().unwrap().car_route_pick = true;
        let before_xml = ed.session.as_ref().unwrap().model.doc().to_xml();

        let err = ed.canvas_pick_car_route(3, 10.0).expect_err("typeId=6 应拒绝起点");
        assert!(err.contains("起点"), "{err}");
        {
            let s = ed.session.as_ref().unwrap();
            assert!(s.model.car_routes().is_empty());
            assert_eq!(s.model.doc().to_xml(), before_xml);
            assert!(!s.dirty());
            assert!(s.undo_stack.is_empty());
            assert_eq!(s.car_route_pick_parent, None);
        }
        assert!(ed.error.is_some());
        assert!(ed.canvas_pick_car_route(99, 10.0).is_err());
        assert!(ed.canvas_pick_car_route(1, f64::NAN).is_err());
        assert!(ed.canvas_pick_car_route(1, -1.0).is_err());
        assert!(ed.session.as_ref().unwrap().model.car_routes().is_empty());

        // 有效起点后，终点点击 typeId=6 应拒绝且不动静态子表/撤销栈。
        ed.canvas_pick_car_route(1, 12.5).expect("起点");
        let after_start_xml = ed.session.as_ref().unwrap().model.doc().to_xml();
        let undo_len = ed.session.as_ref().unwrap().undo_stack.len();
        let err = ed.canvas_pick_car_route(3, 20.0).expect_err("typeId=6 应拒绝终点");
        assert!(err.contains("终点"), "{err}");
        {
            let s = ed.session.as_ref().unwrap();
            assert!(s.model.static_car_routes(0).unwrap().is_empty());
            assert_eq!(s.model.doc().to_xml(), after_start_xml);
            assert_eq!(s.undo_stack.len(), undo_len);
            assert_eq!(s.car_route_pick_parent, Some(1));
        }
        ed.canvas_pick_miss();
        assert!(ed.error.as_ref().is_some_and(|e| e.contains("未命中路段")));
        ed.reset_car_route_pick_start();
        assert_eq!(ed.session.as_ref().unwrap().car_route_pick_parent, None);
        assert!(ed.session.as_ref().unwrap().car_route_pick);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn car_route_pick_parent_tracks_table_renumber_delete_and_state() {
        let p = temp_file_with("canvas_parent_sync", &canvas_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.session.as_mut().unwrap().car_route_pick = true;
        ed.canvas_pick_car_route(1, 12.5).expect("起点");
        ed.canvas_pick_car_route(2, 20.0).expect("静态");
        {
            let s = ed.session.as_ref().unwrap();
            let state = ed.canvas_car_route_state().unwrap();
            assert!(state.picking);
            assert_eq!(state.active_parent, Some(1));
            assert_eq!(state.car_routes.len(), 1);
            assert_eq!(state.static_routes[0].len(), 1);
            assert_eq!(s.undo_stack.len(), 2);
        }

        // 表格改父编号 1→5：活动父跟随；新起点用 max+1=6。
        ed.session.as_mut().unwrap().car_routes[0].car_route_no = "5".into();
        let out = ed.apply_command(EditorCommand::UpdateCarRoute(0));
        assert!(out.mutated, "{:?}", ed.error);
        assert_eq!(ed.session.as_ref().unwrap().car_route_pick_parent, Some(5));
        assert_eq!(
            ed.canvas_car_route_state().unwrap().active_parent,
            Some(5)
        );
        ed.reset_car_route_pick_start();
        let out = ed.canvas_pick_car_route(2, 30.0).expect("新起点");
        assert_eq!(out, CarRoutePickOutcome::Started { car_route_no: 6 });

        // 删除活动父（索引 1 是 #6）：活动父清空为起点态。
        let out = ed.apply_command(EditorCommand::RemoveCarRoute(1));
        assert!(out.mutated, "{:?}", ed.error);
        assert_eq!(ed.session.as_ref().unwrap().car_route_pick_parent, None);
        assert_eq!(ed.canvas_car_route_state().unwrap().active_parent, None);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn car_route_overlay_draws_parent_static_and_counts_skips() {
        use liikesim_rs::network_edit::StaticCarRouteEdit;
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0));
        let camera = Camera {
            center_x: 50.0,
            center_y: 0.0,
            scale: 2.0,
        };
        let view = canvas_static_view();
        let state = CanvasCarRouteState {
            car_routes: vec![CarRouteEdit {
                car_route_no: 1,
                cr_name: "路径".into(),
                road_no: 1,
                location: 25.0,
                car_class: String::new(),
                all_car_type: false,
                node_id: 11,
            }],
            static_routes: vec![vec![
                StaticCarRouteEdit {
                    static_car_route_no: 1,
                    scr_name: "静态1".into(),
                    car_route_no: 1,
                    des_road_no: 2,
                    location: 50.0,
                    volume: 100,
                    node_id: 11,
                },
                StaticCarRouteEdit {
                    static_car_route_no: 2,
                    scr_name: "坏路段".into(),
                    car_route_no: 1,
                    des_road_no: 99,
                    location: 10.0,
                    volume: 0,
                    node_id: 11,
                },
            ]],
            picking: true,
            active_parent: Some(1),
        };
        let empty = CanvasCarRouteState {
            car_routes: Vec::new(),
            static_routes: Vec::new(),
            picking: false,
            active_parent: None,
        };
        let mut not_picking = state.clone();
        not_picking.picking = false;
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(rect);
        let mut stats = ((0usize, 0usize), (0usize, 0usize), (0usize, 0usize));
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            let (_response, painter) = ui.allocate_painter(rect.size(), egui::Sense::hover());
            stats.0 = draw_car_route_overlay(&painter, &camera, rect, &view, &state);
            stats.1 = draw_car_route_overlay(&painter, &camera, rect, &view, &empty);
            stats.2 = draw_car_route_overlay(&painter, &camera, rect, &view, &not_picking);
        });
        assert_eq!(stats.0, (2, 1), "父+静态绘制 2，缺路段跳过 1");
        assert_eq!(stats.1, (0, 0), "空表/未启用不画");
        assert_eq!(
            stats.2, (2, 1),
            "picking=false 但已有车辆路径时仍按模型绘制（spec A5 已裁定）"
        );
    }

    /// 会话快照 JSON 往返用的全表夹具（属性名逐个照 `src/network_edit.rs` 的 `read_*` 函数写）。
    ///
    /// 覆盖 18 类行草稿对应的全部 XML 段：routes / lanes / nodes / connectors /
    /// nonMotorizedVehicles / carInputs / dataCapturePoints / signalTimings /
    /// carRoutes(含 staticCarRoutes) / rsus / greenbelts / transects / queueCounters /
    /// expectedSpeeds / pedInfos(pedAreas+pedInputs+zebraCrossings) / trunkLine / droneRoutes。
    fn snapshot_all_tables_xml() -> String {
        r#"<?xml version="1.0" encoding="UTF-8"?><root>
  <routes><route roadNo="1" capacity="120" name="主路" desp="东向" laneNum="2" length="100.0" width="7.0" roadLevel="1" geom="[0,0,0;100,0,0]"/><route roadNo="2" capacity="80" name="辅路" desp="北向" laneNum="1" length="50.0" width="3.5" roadLevel="2" geom="[100,0,0;100,50,0]"/></routes>
  <lanes><lane roadsegId="1" laneNo="1" nodeId="2" speed="16.5" width="3.5" acceleration="true" allow="car" disallow="truck" changeLeft="yes" changeRight="no"/><lane roadsegId="1" laneNo="2" nodeId="2" speed="17.5" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/><lane roadsegId="2" laneNo="1" nodeId="3" speed="18.5" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes>
  <nodes><node num="1" x="0.0" y="0.0" z="0.0"/><node num="2" x="100.0" y="0.0" z="1.5"/><node num="3" x="100.0" y="50.0" z="0.0"/></nodes>
  <connectors><connector nodeId="2" fromEdge="1" fromLane="1" toEdge="2" toLane="1" linkIndex="0" speed="10.0" length="5.0" shape="[100,0;100,5]"/></connectors>
  <nonMotorizedVehicles><nonMotorizedVehInput startTime="0" endTime="3600" roadNo="1" fino="7" fiName="非机动车输入7" volume="42"/></nonMotorizedVehicles>
  <carInputs><carInput cino="5" ciName="车辆输入5" roadNo="2" nodeId="3" startTime="10.0" endTime="600.0" volume="88.0" bigCarRatio="10%" midCarRatio="30%" smallCarRatio="60%"/></carInputs>
  <dataCapturePoints><capturePoint dcNo="9" dcName="采集点9" location="12.5" nodeId="2" roadNo="1" laneNo="2"/></dataCapturePoints>
  <signalTimings><signalTiming nodeId="2" phaseNo="3" phaseName="相位3" phaseState="GGR" pedPhaseState="RRG" nxtPhaseState="1" phaseDuration="35" offset="7"/></signalTimings>
  <carRoutes><carRoute carRouteNo="4" crName="车辆路径4" roadNo="1" location="8.5" carClass="car" allCarType="true" nodeId="2"><staticCarRoutes staticCarRouteNo="6" scrName="静态6" carRouteNo="4" desRoadNo="2" location="40.5" volume="66" nodeId="3"/></carRoute></carRoutes>
  <rsus><rsu rsuName="RSU_9" location="[12.5,30.5]" radius="150.5" rsuNo="9" roadNo="2" status="false"/></rsus>
  <greenbelts><greenbelt num="3" geom="[0,0,0;20,0,0]" greenbeltWidth="3.25"/></greenbelts>
  <transects><transect roadNo="2" transectNo="4" transectName="断面4" location="22.5" coordinates="1,2;3,4" sectionIndex="1"/></transects>
  <queueCounters><queueCounter id="2" roadNo="1" qcNo="5" qcName="排队5" location="33.5" nodeId="2"/></queueCounters>
  <expectedSpeeds><expectedSpeed id="3" startTime="0" endTime="900" roadNo="1" laneNo="2" esNo="8" esName="期望8" location="44.5" esDistribution1="10" esDistribution2="20" esDistribution3="30" esDistribution4="40" esDistribution5="50" esDistribution6="60" nodeId="2"/></expectedSpeeds>
  <pedInfos><pedAreas><area id="2" length="12.5" x="1.5" y="-2.5"/></pedAreas><pedInputs><pedInput areaId="2" nodeId="3" startTime="100" endTime="200" volume="300"/></pedInputs><zebraCrossings><zebraCrossing id="5" nodeId="2" roadNo="1" lightDurationsUpper="10,20" lightDurationsLower="30,40" lightColor="R,G" connectedAreas="1,2" area1Id="2" area2Id="0"/></zebraCrossings></pedInfos>
  <trunkLine trunkNo="6" trunkName="干线6" maxEdgeClo="7" minEdgeClo="8" maxEdgeId="9" minEdgeId="10"/>
  <droneRoutes><droneRoute startTime="0" endTime="1200" dno="2" dName="无人机2" start="1,2" end="3,4" speed="12.5" height="55.5"/></droneRoutes>
</root>"#
            .to_string()
    }

    /// 把快照里每一类草稿行与每个 `new_*` 表单改成夹具默认值之外的取值。
    ///
    /// 目的：让「往返保真」断言对**每个字段**都有区分力——夹具里与 `*Row::empty()`
    /// 默认值巧合相同的字段（如 `"1"` / `"0"` / `false`）在这里被改成别的值。
    fn mutate_every_draft(snapshot: &mut EditorSnapshot) {
        snapshot.routes[0].name = "主路改".into();
        snapshot.routes[0].geom_dirty = true;
        snapshot.routes[0].geom = vec![
            RoutePoint {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            RoutePoint {
                x: 0.1 + 0.2,
                y: -3.5,
                z: 1.0,
            },
        ];
        // 1/3 与 0.1+0.2 都是最短往返无法用十进制短写表达的 f64：证明 JSON 数字编码不丢精度
        // （`format_geom` 与 `serde_json` 都走最短往返表示）。
        snapshot.routes[0].length = 1.0 / 3.0;
        snapshot.lanes[0].emergency = true;
        snapshot.lanes[0].speed = "19.25".into();
        snapshot.nodes[0].z = "-4.75".into();
        snapshot.nmv[0].volume = "43".into();
        snapshot.car_inputs[0].small_car_ratio = "59%".into();
        snapshot.capture_points[0].lane_no = "3".into();
        snapshot.signal_timings[0].offset = "11".into();
        snapshot.car_routes[0].statics[0].volume = "67".into();
        snapshot.car_routes[0].new_static.scr_name = "新增静态草稿".into();
        if let Some(rsu) = snapshot.rsu.as_mut() {
            rsu.enabled = true;
            rsu.radius = "151.25".into();
        }
        snapshot.greenbelts[0].geom = "[0,0,0;21,0,0]".into();
        snapshot.transects[0].section_index = "2".into();
        snapshot.queue_counters[0].name = "排队5改".into();
        snapshot.expected_speeds[0].d6 = "61".into();
        snapshot.ped_areas[0].y = "-3.75".into();
        snapshot.ped_inputs[0].volume = "301".into();
        snapshot.zebra_crossings[0].light_color = "R,Y".into();
        if let Some(trunk) = snapshot.trunk_line.as_mut() {
            trunk.trunk_name = "干线6改".into();
        }
        snapshot.drone_routes[0].height = "56.25".into();
        snapshot.new_nmv.fi_name = "新增非机动车草稿".into();
        snapshot.new_car_input.ci_name = "新增车辆输入草稿".into();
        snapshot.new_capture_point.dc_name = "新增采集点草稿".into();
        snapshot.new_signal_timing.phase_name = "新增相位草稿".into();
        snapshot.new_car_route.cr_name = "新增车辆路径草稿".into();
        snapshot.new_rsu.name = "新增RSU草稿".into();
        snapshot.new_greenbelt.geom = "[0,0,0;30,0,0]".into();
        snapshot.new_transect.name = "新增断面草稿".into();
        snapshot.new_queue_counter.name = "新增排队草稿".into();
        snapshot.new_expected_speed.name = "新增期望速度草稿".into();
        snapshot.new_ped_area.x = "9.5".into();
        snapshot.new_ped_input.volume = "77".into();
        snapshot.new_zebra.connected_areas = "3,4".into();
        snapshot.new_trunk_line.trunk_name = "新增干线草稿".into();
        snapshot.new_drone_route.d_name = "新增航线草稿".into();
        snapshot.new_connector = ["7".into(), "8".into(), "9".into(), "10".into()];
        snapshot.draft_dirty = true;
    }

    /// 逐字段比较两份快照。
    ///
    /// `EditorSnapshot` 不派生 `PartialEq`（`NetworkEditModel` 只有 `Clone`），模型侧改用
    /// `doc().to_xml()` 逐字节比 + `wrapped()`；其余 18 类行与 15 个 `new_*` 表单逐行比。
    fn assert_snapshot_equal(left: &EditorSnapshot, right: &EditorSnapshot, context: &str) {
        assert_eq!(
            left.model.doc().to_xml(),
            right.model.doc().to_xml(),
            "{context}：model XML 不一致"
        );
        assert_eq!(
            left.model.doc().wrapped(),
            right.model.doc().wrapped(),
            "{context}：包装不一致"
        );
        assert_eq!(left.routes, right.routes, "{context}：routes");
        assert_eq!(left.lanes, right.lanes, "{context}：lanes");
        assert_eq!(left.nodes, right.nodes, "{context}：nodes");
        assert_eq!(left.nmv, right.nmv, "{context}：nmv");
        assert_eq!(left.car_inputs, right.car_inputs, "{context}：car_inputs");
        assert_eq!(
            left.capture_points, right.capture_points,
            "{context}：capture_points"
        );
        assert_eq!(
            left.signal_timings, right.signal_timings,
            "{context}：signal_timings"
        );
        assert_eq!(left.car_routes, right.car_routes, "{context}：car_routes");
        assert_eq!(left.rsu, right.rsu, "{context}：rsu");
        assert_eq!(left.greenbelts, right.greenbelts, "{context}：greenbelts");
        assert_eq!(left.transects, right.transects, "{context}：transects");
        assert_eq!(
            left.queue_counters, right.queue_counters,
            "{context}：queue_counters"
        );
        assert_eq!(
            left.expected_speeds, right.expected_speeds,
            "{context}：expected_speeds"
        );
        assert_eq!(left.ped_areas, right.ped_areas, "{context}：ped_areas");
        assert_eq!(left.ped_inputs, right.ped_inputs, "{context}：ped_inputs");
        assert_eq!(
            left.zebra_crossings, right.zebra_crossings,
            "{context}：zebra_crossings"
        );
        assert_eq!(left.trunk_line, right.trunk_line, "{context}：trunk_line");
        assert_eq!(
            left.drone_routes, right.drone_routes,
            "{context}：drone_routes"
        );
        assert_eq!(left.new_nmv, right.new_nmv, "{context}：new_nmv");
        assert_eq!(
            left.new_car_input, right.new_car_input,
            "{context}：new_car_input"
        );
        assert_eq!(
            left.new_capture_point, right.new_capture_point,
            "{context}：new_capture_point"
        );
        assert_eq!(
            left.new_signal_timing, right.new_signal_timing,
            "{context}：new_signal_timing"
        );
        assert_eq!(
            left.new_car_route, right.new_car_route,
            "{context}：new_car_route"
        );
        assert_eq!(left.new_rsu, right.new_rsu, "{context}：new_rsu");
        assert_eq!(
            left.new_greenbelt, right.new_greenbelt,
            "{context}：new_greenbelt"
        );
        assert_eq!(left.new_transect, right.new_transect, "{context}：new_transect");
        assert_eq!(
            left.new_queue_counter, right.new_queue_counter,
            "{context}：new_queue_counter"
        );
        assert_eq!(
            left.new_expected_speed, right.new_expected_speed,
            "{context}：new_expected_speed"
        );
        assert_eq!(left.new_ped_area, right.new_ped_area, "{context}：new_ped_area");
        assert_eq!(
            left.new_ped_input, right.new_ped_input,
            "{context}：new_ped_input"
        );
        assert_eq!(left.new_zebra, right.new_zebra, "{context}：new_zebra");
        assert_eq!(
            left.new_trunk_line, right.new_trunk_line,
            "{context}：new_trunk_line"
        );
        assert_eq!(
            left.new_drone_route, right.new_drone_route,
            "{context}：new_drone_route"
        );
        assert_eq!(
            left.new_connector, right.new_connector,
            "{context}：new_connector"
        );
        assert_eq!(left.draft_dirty, right.draft_dirty, "{context}：draft_dirty");
    }

    /// ADR-19 / spec A2：快照 JSON 往返逐字段保真，且 `model` 的 base64/明文包装保持原样。
    #[test]
    fn editor_snapshot_json_roundtrip_is_lossless() {
        let plain = snapshot_all_tables_xml();
        let wrapped = crate::netfile::base64_encode(plain.as_bytes());
        for (tag, xml) in [("plain", plain), ("wrapped", wrapped)] {
            let p = temp_file_with(&format!("snapshot_json_{tag}"), &xml);
            let mut ed = RoadEditor::default();
            ed.open_path(&p).unwrap();
            let mut original = ed.session.as_ref().unwrap().snapshot();
            mutate_every_draft(&mut original);
            let json = original.to_json();
            // 顶层键集合固定为 36 个；键序：`serde_json` 未开 `preserve_order` ⇒ `Map` 是 `BTreeMap`
            // ⇒ 落盘键序恒为字典序（跨进程稳定 ⇒ diff 稳定）。
            let mut expected_keys = vec![
                "capture_points",
                "car_inputs",
                "car_routes",
                "draft_dirty",
                "drone_routes",
                "expected_speeds",
                "greenbelts",
                "lanes",
                "model",
                "new_capture_point",
                "new_car_input",
                "new_car_route",
                "new_connector",
                "new_drone_route",
                "new_expected_speed",
                "new_greenbelt",
                "new_nmv",
                "new_ped_area",
                "new_ped_input",
                "new_queue_counter",
                "new_rsu",
                "new_signal_timing",
                "new_transect",
                "new_trunk_line",
                "new_zebra",
                "nmv",
                "nodes",
                "ped_areas",
                "ped_inputs",
                "queue_counters",
                "routes",
                "rsu",
                "signal_timings",
                "transects",
                "trunk_line",
                "zebra_crossings",
            ];
            expected_keys.sort_unstable();
            // 实际键序必须等于排序后的键集合（= 字典序）。
            let actual_keys: Vec<&str> = json
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(actual_keys, expected_keys, "{tag}：顶层键集合/键序不符");
            let decoded = EditorSnapshot::from_json(&json).unwrap();
            assert_snapshot_equal(&original, &decoded, tag);
            // `model` 只存 `{"xml": NetworkDoc::encode()}`。
            let model = json.get("model").unwrap();
            assert_eq!(model.as_object().unwrap().len(), 1, "{tag}：model 只应有 xml");
            assert_eq!(
                model.get("xml").unwrap().as_str().unwrap(),
                original.model.doc().encode(),
                "{tag}：model.xml 应等于 encode()"
            );
            assert_eq!(
                decoded.model.doc().wrapped(),
                tag == "wrapped",
                "{tag}：base64/明文包装必须往返保真"
            );
            assert!(decoded.draft_dirty);
            assert_eq!(decoded.new_connector, ["7", "8", "9", "10"]);
            // f64 精度：1/3 与 0.1+0.2 走 JSON 数字与 `format_geom` 文本都必须逐位往返。
            assert_eq!(decoded.routes[0].length.to_bits(), (1.0f64 / 3.0).to_bits());
            assert_eq!(decoded.routes[0].geom[1].x.to_bits(), (0.1f64 + 0.2).to_bits());
            let _ = std::fs::remove_file(p);
        }
    }

    /// ADR-19 / spec A2：解码严格——缺键、类型错、`model.xml` 坏都报错且消息带键名。
    #[test]
    fn editor_snapshot_json_decode_rejects_malformed() {
        let p = temp_file_with("snapshot_json_bad", &snapshot_all_tables_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let good = ed.session.as_ref().unwrap().snapshot().to_json();
        assert!(EditorSnapshot::from_json(&good).is_ok());
        // `EditorSnapshot` 不派生 `Debug`（`NetworkEditModel` 无 `Debug`）⇒ 用 `err().expect`。
        let decode_err = |value: &serde_json::Value| {
            EditorSnapshot::from_json(value)
                .err()
                .expect("畸形快照必须报错")
        };

        let mut missing = good.clone();
        missing.as_object_mut().unwrap().remove("zebra_crossings");
        let err = decode_err(&missing);
        assert!(err.contains("zebra_crossings"), "缺键应点名：{err}");

        let mut wrong_type = good.clone();
        wrong_type["routes"] = serde_json::Value::String("oops".into());
        let err = decode_err(&wrong_type);
        assert!(err.contains("routes"), "类型错应点名：{err}");
        assert!(err.contains("数组"), "{err}");

        let mut wrong_field = good.clone();
        wrong_field["lanes"][0]["lane_no"] = serde_json::Value::String("1".into());
        let err = decode_err(&wrong_field);
        assert!(err.contains("lanes[0]") && err.contains("lane_no"), "{err}");

        let mut bad_xml = good.clone();
        bad_xml["model"]["xml"] = serde_json::Value::String("<root><routes>".into());
        let err = decode_err(&bad_xml);
        assert!(err.contains("model.xml"), "坏 XML 应点名：{err}");

        let mut bad_connector = good.clone();
        bad_connector["new_connector"] = serde_json::json!(["1", "2", "3"]);
        let err = decode_err(&bad_connector);
        assert!(err.contains("new_connector"), "{err}");

        // 非对象顶层。
        let err = decode_err(&serde_json::json!([]));
        assert!(err.contains("JSON 对象"), "{err}");

        // 未知键忽略（前向兼容）。
        let mut extra = good.clone();
        extra["future_field"] = serde_json::json!({"anything": [1, 2, 3]});
        assert!(EditorSnapshot::from_json(&extra).is_ok());
        let _ = std::fs::remove_file(p);
    }

    /// 会话文件往返用的临时目录（本票测试专用，避免任何测试写真实配置目录）。
    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "liikesim_road_editor_persist_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// ADR-19 / spec A3：整栈往返——路径、脏标记、差异行、行草稿、撤销/重做栈都保留，
    /// 且恢复后 undo/redo 逐步回放与原始编辑器一致。
    #[test]
    fn persist_and_restore_keeps_undo_redo_and_diff() {
        let net = temp_file_with("persist_roundtrip_net", &snapshot_all_tables_xml());
        let dir = temp_dir("roundtrip");
        let file = dir.join("editor_session.json");

        let mut ed = RoadEditor::default();
        ed.open_path(&net).unwrap();
        // 草稿标脏 + 两条命令（各压一步撤销）+ 撤销一步（产生一步重做）。
        {
            let s = ed.session.as_mut().unwrap();
            s.routes[0].name = "主路改".into();
            s.draft_dirty = true;
        }
        assert!(
            ed.apply_command(EditorCommand::ChangeLaneNum {
                road_no: 1,
                delta: 1
            })
            .mutated,
            "{:?}",
            ed.error
        );
        assert!(
            ed.apply_command(EditorCommand::ChangeLaneNum {
                road_no: 2,
                delta: 1
            })
            .mutated,
            "{:?}",
            ed.error
        );
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1);
        assert_eq!(ed.session.as_ref().unwrap().redo_stack.len(), 1);

        ed.persist_to(&file).unwrap();
        assert!(file.is_file(), "persist_to 应写出会话文件");

        let mut restored = RoadEditor::default();
        assert_eq!(
            restored.restore_from(&file),
            RestoreOutcome::Restored { undo: 1, redo: 1 }
        );
        assert_eq!(restored.path(), Some(net.as_path()));
        assert!(restored.dirty(), "脏状态必须随会话恢复");
        assert!(!restored.diff_lines().is_empty(), "差异行必须随会话恢复");
        assert_eq!(restored.session.as_ref().unwrap().routes[0].name, "主路改");
        assert!(restored.can_undo() && restored.can_redo());
        assert!(
            restored
                .message
                .as_deref()
                .is_some_and(|m| m.contains("已恢复上次编辑会话")),
            "{:?}",
            restored.message
        );
        assert!(restored.error.is_none(), "{:?}", restored.error);

        // 恢复后 undo / redo 与原始编辑器逐步一致（模型 XML 逐字节 + 差异行）。
        assert!(ed.undo() && restored.undo());
        assert_eq!(
            restored.session.as_ref().unwrap().model.doc().to_xml(),
            ed.session.as_ref().unwrap().model.doc().to_xml()
        );
        assert!(ed.redo() && restored.redo());
        assert_eq!(
            restored.session.as_ref().unwrap().model.doc().to_xml(),
            ed.session.as_ref().unwrap().model.doc().to_xml()
        );
        assert_eq!(restored.diff_lines(), ed.diff_lines());
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_file(net);
    }

    /// ADR-19 / spec A3：损坏 / 版本不符 / 快照畸形 / 栈超限 / 路网文件被外部改或删除
    /// ⇒ `Discarded(reason)` + 会话文件被删 + 编辑器不安装会话。
    #[test]
    fn restore_discards_corrupt_wrong_version_and_changed_file() {
        let net = temp_file_with("persist_discard_net", &snapshot_all_tables_xml());
        let dir = temp_dir("discard");
        let file = dir.join("editor_session.json");
        let mut ed = RoadEditor::default();
        ed.open_path(&net).unwrap();
        assert!(
            ed.apply_command(EditorCommand::ChangeLaneNum {
                road_no: 1,
                delta: 1
            })
            .mutated,
            "{:?}",
            ed.error
        );
        ed.persist_to(&file).unwrap();
        let good = std::fs::read_to_string(&file).unwrap();
        let mut fresh = RoadEditor::default();

        // ① 坏 JSON。
        std::fs::write(&file, "{not json").unwrap();
        match fresh.restore_from(&file) {
            RestoreOutcome::Discarded(reason) => assert!(reason.contains("JSON"), "{reason}"),
            other => panic!("坏 JSON 应 Discarded：{other:?}"),
        }
        assert!(fresh.path().is_none(), "丢弃后不得安装会话");
        assert!(!file.exists(), "丢弃必须删除会话文件");

        // ② 版本不符（字段齐全，只改 version）。
        let mut wrong_version: serde_json::Value = serde_json::from_str(&good).unwrap();
        wrong_version["version"] = serde_json::json!(2);
        std::fs::write(&file, serde_json::to_string(&wrong_version).unwrap()).unwrap();
        match fresh.restore_from(&file) {
            RestoreOutcome::Discarded(reason) => assert!(reason.contains('2'), "{reason}"),
            other => panic!("版本不符应 Discarded：{other:?}"),
        }
        assert!(!file.exists());

        // ③ 快照字段类型错（payload 合法、内层坏）。
        let mut bad_snapshot: serde_json::Value = serde_json::from_str(&good).unwrap();
        bad_snapshot["current"]["routes"] = serde_json::json!("oops");
        std::fs::write(&file, serde_json::to_string(&bad_snapshot).unwrap()).unwrap();
        match fresh.restore_from(&file) {
            RestoreOutcome::Discarded(reason) => assert!(reason.contains("routes"), "{reason}"),
            other => panic!("快照畸形应 Discarded：{other:?}"),
        }
        assert!(!file.exists());

        // ④ 撤销栈超上限。
        let mut too_deep: serde_json::Value = serde_json::from_str(&good).unwrap();
        let one = too_deep["undo"][0].clone();
        too_deep["undo"] = serde_json::Value::Array(vec![one; MAX_UNDO_STEPS + 1]);
        std::fs::write(&file, serde_json::to_string(&too_deep).unwrap()).unwrap();
        match fresh.restore_from(&file) {
            RestoreOutcome::Discarded(reason) => assert!(reason.contains("撤销"), "{reason}"),
            other => panic!("超上限应 Discarded：{other:?}"),
        }
        assert!(!file.exists());

        // ⑤ 路网文件被外部修改（payload 未变）。
        std::fs::write(&file, &good).unwrap();
        std::fs::write(&net, format!("{}<!-- 外部改动 -->", snapshot_all_tables_xml())).unwrap();
        let net_text = net.to_string_lossy().into_owned();
        match fresh.restore_from(&file) {
            RestoreOutcome::Discarded(reason) => {
                assert!(reason.contains("已变化或不可用"), "{reason}");
                assert!(reason.contains(&net_text), "{reason}");
            }
            other => panic!("路网被改应 Discarded：{other:?}"),
        }
        assert!(!file.exists());

        // ⑥ 路网文件被删除（同一份 payload，路径指向已不存在的文件）。
        let _ = std::fs::remove_file(&net);
        std::fs::write(&file, &good).unwrap();
        match fresh.restore_from(&file) {
            RestoreOutcome::Discarded(reason) => {
                assert!(reason.contains("已变化或不可用"), "{reason}")
            }
            other => panic!("路网缺失应 Discarded：{other:?}"),
        }
        assert!(!file.exists());
        assert!(fresh.path().is_none());
        assert!(fresh.error.is_none(), "丢弃只由调用方记 error");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// ADR-19 / spec A3：防抖 0.5 s 写盘、干净且双栈空则删除文件、缺失文件恢复静默。
    #[test]
    fn clean_empty_session_removes_persisted_file_and_debounce() {
        let net_a = temp_file_with("persist_debounce_a", &snapshot_all_tables_xml());
        let net_b = temp_file_with("persist_debounce_b", &snapshot_all_tables_xml());
        let dir = temp_dir("debounce");
        let file = dir.join("editor_session.json");
        let mut ed = RoadEditor::default();
        ed.open_path(&net_a).unwrap();
        assert!(
            ed.apply_command(EditorCommand::ChangeLaneNum {
                road_no: 1,
                delta: 1
            })
            .mutated,
            "{:?}",
            ed.error
        );

        // 用显式路径驱动同一段防抖逻辑（`flush_persistence` 内部走 `persist_default`，
        // 而默认路径取决于进程配置目录 ⇒ 测试里改走 `flush_with` 的路径参数化入口）。
        assert!(ed.persist_pending(), "成功变更应置待写标记");
        assert_eq!(ed.flush_persistence_with(1.0, &file), None, "首帧只起计时");
        assert_eq!(ed.flush_persistence_with(1.4, &file), None, "未满 0.5 s 不写盘");
        assert!(!file.exists(), "防抖期内不得写盘");
        let flushed = ed
            .flush_persistence_with(1.5, &file)
            .expect("到期应尝试写盘");
        assert!(flushed.is_ok(), "{flushed:?}");
        assert!(file.is_file(), "到期应写出会话文件");
        assert!(!ed.persist_pending(), "写盘成功应清待写标记");

        // 打开另一个文件：干净且双栈皆空 ⇒ persist_default 删除会话文件。
        ed.open_path(&net_b).unwrap();
        assert!(!ed.dirty() && !ed.can_undo() && !ed.can_redo());
        ed.persist_default_to(&file).unwrap();
        assert!(!file.exists(), "干净且双栈空应删除会话文件");

        // 缺失文件恢复静默返回 `None`（无错误、无会话）。
        let mut fresh = RoadEditor::default();
        assert_eq!(fresh.restore_from(&file), RestoreOutcome::None);
        assert!(fresh.path().is_none());
        assert!(fresh.error.is_none());

        // 干净草稿但撤销栈非空 ⇒ **不得**删除（否则重启后丢掉可撤销历史）。
        assert!(
            ed.apply_command(EditorCommand::ChangeLaneNum {
                road_no: 1,
                delta: 1
            })
            .mutated,
            "{:?}",
            ed.error
        );
        assert!(ed.can_undo(), "本用例要求撤销栈非空");
        // 把草稿/模型侧都清成干净，只留撤销栈：直接恢复会话到基线快照。
        {
            let s = ed.session.as_mut().unwrap();
            let baseline = s.baseline.clone();
            s.restore(baseline);
            assert!(!ed.dirty(), "本用例要求干净");
        }
        ed.persist_default_to(&file).unwrap();
        assert!(file.is_file(), "撤销栈非空时不得删除会话文件");
        let mut still = RoadEditor::default();
        assert_eq!(
            still.restore_from(&file),
            RestoreOutcome::Restored { undo: 1, redo: 0 }
        );
        assert!(still.can_undo(), "恢复后仍可撤销");

        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_file(net_a);
        let _ = std::fs::remove_file(net_b);
    }

    /// review-184：连续编辑时每帧复位防抖计时，但累计到 `PERSIST_MAX_WAIT_SECS`
    /// 必须落盘一次（否则不停手就永不写盘，强杀会丢整段撤销栈）。
    #[test]
    fn continuous_edits_flush_at_max_wait_deadline() {
        let net = temp_file_with("persist_maxwait_net", &snapshot_all_tables_xml());
        let dir = temp_dir("maxwait");
        let file = dir.join("editor_session.json");
        let mut ed = RoadEditor::default();
        ed.open_path(&net).unwrap();
        assert!(
            ed.apply_command(EditorCommand::ChangeLaneNum {
                road_no: 1,
                delta: 1
            })
            .mutated
        );
        assert_eq!(ed.flush_persistence_with(0.0, &file), None, "首次观察：起计时");
        // 连续编辑：每次变更复位防抖计时，但首次待写时刻保留。
        assert!(ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 }).mutated);
        assert_eq!(ed.flush_persistence_with(0.4, &file), None, "防抖未满且未到上限");
        assert!(ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 }).mutated);
        assert_eq!(ed.flush_persistence_with(1.0, &file), None, "仍持续编辑");
        assert!(ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 }).mutated);
        assert_eq!(ed.flush_persistence_with(1.9, &file), None, "1.9 < 2.0 未到上限");
        assert!(!file.exists(), "未到上限不得写盘");
        let flushed = ed
            .flush_persistence_with(2.0, &file)
            .expect("到达 max-wait 上限必须尝试写盘");
        assert!(flushed.is_ok(), "{flushed:?}");
        assert!(file.is_file(), "max-wait 到期应写出会话文件");
        assert!(!ed.persist_pending());
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_file(net);
    }

    /// review-184：丢弃持久化文件失败时不得静默吞掉——原因里必须带上清理失败信息。
    #[test]
    fn restore_reports_cleanup_failure_in_reason() {
        let dir = temp_dir("cleanup_fail");
        // 用同名目录占位：读取失败（Is a directory）且 remove_file 也删不掉。
        let file = dir.join("editor_session.json");
        std::fs::create_dir_all(&file).unwrap();
        let mut ed = RoadEditor::default();
        match ed.restore_from(&file) {
            RestoreOutcome::Discarded(reason) => {
                assert!(reason.contains("清理持久化文件失败"), "{reason}");
            }
            other => panic!("目录占位应 Discarded：{other:?}"),
        }
        assert!(ed.path().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// ADR-19 / spec A3：保存不丢撤销栈的持久化语义——保存后仍有可撤销步骤，
    /// 落盘再恢复后 `can_undo()` 仍为真且能回放。
    ///
    /// `save()` 本身按既有设计清空历史（`EditorSession::reset_history`，基线刷新为无差异），
    /// 故这里覆盖的是「保存 → 继续编辑（产生新撤销步）→ 落盘 → 恢复 → 仍可回放」这条真实路径。
    #[test]
    fn save_keeps_undo_history_restorable() {
        let net = temp_file_with("persist_save_net", &snapshot_all_tables_xml());
        let dir = temp_dir("save_roundtrip");
        let file = dir.join("editor_session.json");
        let mut ed = RoadEditor::default();
        ed.open_path(&net).unwrap();
        assert!(ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 }).mutated);
        let saved = ed.save().unwrap();
        assert_eq!(saved, net);
        assert!(!ed.can_undo(), "保存按既有设计清空历史");
        // 保存后继续编辑：产生一步撤销，差异行相对新基线非空。
        assert!(ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 }).mutated);
        assert!(ed.can_undo() && !ed.diff_lines().is_empty());
        let xml_before_undo = ed.session.as_ref().unwrap().model.doc().to_xml();

        ed.persist_to(&file).unwrap();
        let mut restored = RoadEditor::default();
        assert_eq!(
            restored.restore_from(&file),
            RestoreOutcome::Restored { undo: 1, redo: 0 }
        );
        assert!(restored.can_undo(), "保存后的会话仍可撤销");
        assert!(restored.undo(), "恢复出的撤销步骤可回放");
        assert_ne!(
            restored.session.as_ref().unwrap().model.doc().to_xml(),
            xml_before_undo
        );
        // 回放后与原始编辑器做同样操作的结果一致。
        assert!(ed.undo());
        assert_eq!(
            restored.session.as_ref().unwrap().model.doc().to_xml(),
            ed.session.as_ref().unwrap().model.doc().to_xml()
        );
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_file(net);
    }

    /// ADR-19 / T-940A §4.1 遗留点：`model_dirty` 顶层键收口——模型侧脏语义跨进程保留，
    /// `save()` 之后恢复为干净。
    ///
    /// 背景：`NetworkEditModel::dirty()` 在 `from_text` 重建后恒为 `false`，且 `src/` 无 setter
    /// ⇒ 恢复实现落在 `EditorSession::restored_dirty`（`dirty()` 取三者之或）。
    #[test]
    fn model_dirty_roundtrip_preserves_dirty_state() {
        let net = temp_file_with("persist_model_dirty_net", &snapshot_all_tables_xml());
        let dir = temp_dir("model_dirty");
        let file = dir.join("editor_session.json");
        let mut ed = RoadEditor::default();
        ed.open_path(&net).unwrap();
        // 只动模型（`update_route` 置 `model.dirty()`），草稿与草稿脏标记保持干净。
        {
            let s = ed.session.as_mut().unwrap();
            s.model
                .update_route(
                    1,
                    RouteUpdate {
                        name: Some("模型改名".into()),
                        ..Default::default()
                    },
                )
                .unwrap();
            assert!(s.model.dirty(), "update_route 应置模型脏标记");
            assert!(!s.draft_dirty, "本用例要求草稿侧干净");
        }
        assert!(ed.dirty(), "模型脏 ⇒ 会话脏");
        ed.persist_to(&file).unwrap();
        // payload 顶层必须带 `model_dirty`，且为真。
        let payload: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(payload["model_dirty"], serde_json::json!(true));

        let mut restored = RoadEditor::default();
        assert_eq!(
            restored.restore_from(&file),
            RestoreOutcome::Restored { undo: 0, redo: 0 }
        );
        assert!(restored.dirty(), "模型脏语义必须跨进程保留");
        assert!(!restored.session.as_ref().unwrap().draft_dirty);
        assert_eq!(
            restored.session.as_ref().unwrap().routes[0].name,
            "主路",
            "本用例只改模型，草稿仍是夹具原文"
        );
        assert!(
            restored
                .session
                .as_ref()
                .unwrap()
                .model
                .routes()
                .iter()
                .any(|r| r.name == "模型改名"),
            "模型改动本身随 XML 往返"
        );

        // 保存成功后恢复为干净。
        restored.save().unwrap();
        assert!(!restored.dirty(), "保存后不得再报脏");
        restored.persist_to(&file).unwrap();
        let payload: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(payload["model_dirty"], serde_json::json!(false));
        let mut again = RoadEditor::default();
        assert_eq!(
            again.restore_from(&file),
            RestoreOutcome::Restored { undo: 0, redo: 0 }
        );
        assert!(!again.dirty(), "保存后落盘的会话恢复出来必须是干净的");
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_file(net);
    }

    /// ADR-19 失败处置补漏：`resolve_close(Discard)` + `ExitApp` 必须删除已落盘的会话快照，
    /// 否则「放弃修改后退出」下次启动仍会恢复被放弃的内容。
    #[test]
    fn discard_on_exit_removes_persisted_session() {
        let net = temp_file_with("discard_exit_net", &snapshot_all_tables_xml());
        let dir = temp_dir("discard_exit");
        let file = dir.join("editor_session.json");
        let mut ed = RoadEditor::default();
        ed.set_session_file(&file);
        ed.open_path(&net).unwrap();
        assert!(
            ed.apply_command(EditorCommand::ChangeLaneNum {
                road_no: 1,
                delta: 1
            })
            .mutated,
            "{:?}",
            ed.error
        );
        assert!(ed.dirty(), "本用例要求会话脏");
        ed.persist_default().unwrap();
        assert!(file.is_file(), "前提：会话快照已落盘");

        // 脏 ⇒ 先记待确认意图，再由用户选择「放弃修改」。
        assert!(!ed.request_close(EditorCloseIntent::ExitApp), "脏关闭须先确认");
        assert_eq!(ed.close_intent(), Some(EditorCloseIntent::ExitApp));
        assert_eq!(
            ed.resolve_close(EditorCloseChoice::Discard),
            Some(EditorCloseOutcome::ExitApp)
        );
        assert!(!file.exists(), "Discard + ExitApp 必须删除已落盘的会话文件");
        assert!(!ed.persist_pending(), "删除后不得留待写标记（否则退出冲刷会重写快照）");
        assert!(ed.error.is_none(), "{:?}", ed.error);

        // 下次启动：没有可恢复会话。
        let mut fresh = RoadEditor::default();
        fresh.set_session_file(&file);
        assert_eq!(fresh.restore_default(), RestoreOutcome::None);
        assert!(fresh.path().is_none());
        assert!(!fresh.dirty());
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_file(net);
    }

    /// ADR-19 失败处置：`resolve_close(Discard)` + `HidePanel` 走 `reload()`（会话回到磁盘状态、
    /// 双栈皆空）⇒ 下一次落盘判据删除快照文件，不再留旧快照。
    #[test]
    fn discard_on_hide_panel_also_drops_persisted_session() {
        let net = temp_file_with("discard_hide_net", &snapshot_all_tables_xml());
        let dir = temp_dir("discard_hide");
        let file = dir.join("editor_session.json");
        let mut ed = RoadEditor::default();
        ed.set_session_file(&file);
        ed.open_path(&net).unwrap();
        assert!(
            ed.apply_command(EditorCommand::ChangeLaneNum {
                road_no: 1,
                delta: 1
            })
            .mutated,
            "{:?}",
            ed.error
        );
        ed.persist_default().unwrap();
        assert!(file.is_file(), "前提：会话快照已落盘");

        assert!(!ed.request_close(EditorCloseIntent::HidePanel), "脏关闭须先确认");
        assert_eq!(
            ed.resolve_close(EditorCloseChoice::Discard),
            Some(EditorCloseOutcome::HidePanel { reload: None })
        );
        // reload 已把会话重置为「打开时的磁盘状态」：干净、双栈皆空。
        assert!(!ed.dirty(), "放弃修改后会话必须干净");
        assert!(!ed.can_undo() && !ed.can_redo(), "放弃修改后双栈必须皆空");
        // 下一次落盘（app 帧末 flush / 退出冲刷）按删除判据处理。
        ed.persist_default().unwrap();
        assert!(!file.exists(), "干净且双栈空的会话不得保留旧快照文件");

        let mut fresh = RoadEditor::default();
        fresh.set_session_file(&file);
        assert_eq!(fresh.restore_default(), RestoreOutcome::None);
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_file(net);
    }

    /// ADR-19 / spec A3 的失败路径边界：无会话写盘、路网文件消失、payload 关键字段缺失或空、
    /// 无待写变更时冲刷为 no-op。
    #[test]
    fn persist_and_restore_reject_edges() {
        let dir = temp_dir("edges");
        let file = dir.join("editor_session.json");

        // 无会话 ⇒ `persist_to` 报错且不落盘。
        let mut empty = RoadEditor::default();
        let err = empty.persist_to(&file).unwrap_err();
        assert!(err.contains("尚未打开路网"), "{err}");
        assert!(!file.exists(), "无会话不得写出会话文件");
        // 无待写变更时两个冲刷入口都是 no-op（返回 None）。
        assert_eq!(empty.flush_persistence(1.0), None);
        assert_eq!(empty.flush_persistence_now(), None);

        // 路网文件在写盘前被删 ⇒ `persist_to` 报错且不落盘（`source_hash` 读不到）。
        let net = temp_file_with("persist_edges_net", &snapshot_all_tables_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&net).unwrap();
        assert!(
            ed.apply_command(EditorCommand::ChangeLaneNum {
                road_no: 1,
                delta: 1
            })
            .mutated,
            "{:?}",
            ed.error
        );
        let _ = std::fs::remove_file(&net);
        let err = ed.persist_to(&file).unwrap_err();
        assert!(err.contains("读取路网文件失败"), "{err}");
        assert!(!file.exists(), "指纹读不到时不得写出会话文件");

        // 合法 payload 改造：`path` 缺失 / 为空 ⇒ Discarded + 文件被删。
        let net2 = temp_file_with("persist_edges_net2", &snapshot_all_tables_xml());
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&net2).unwrap();
        assert!(
            ed2.apply_command(EditorCommand::ChangeLaneNum {
                road_no: 1,
                delta: 1
            })
            .mutated
        );
        ed2.persist_to(&file).unwrap();
        let good: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let mut fresh = RoadEditor::default();

        let mut no_path = good.clone();
        no_path.as_object_mut().unwrap().remove("path");
        std::fs::write(&file, serde_json::to_string(&no_path).unwrap()).unwrap();
        match fresh.restore_from(&file) {
            RestoreOutcome::Discarded(reason) => assert!(reason.contains("path"), "{reason}"),
            other => panic!("缺 path 应 Discarded：{other:?}"),
        }
        assert!(!file.exists());

        let mut blank_path = good.clone();
        blank_path["path"] = serde_json::json!("   ");
        std::fs::write(&file, serde_json::to_string(&blank_path).unwrap()).unwrap();
        match fresh.restore_from(&file) {
            RestoreOutcome::Discarded(reason) => assert!(reason.contains("path"), "{reason}"),
            other => panic!("空 path 应 Discarded：{other:?}"),
        }
        assert!(!file.exists());

        // `undo` 不是数组 ⇒ Discarded。
        let mut bad_undo = good.clone();
        bad_undo["undo"] = serde_json::json!("oops");
        std::fs::write(&file, serde_json::to_string(&bad_undo).unwrap()).unwrap();
        match fresh.restore_from(&file) {
            RestoreOutcome::Discarded(reason) => assert!(reason.contains("undo"), "{reason}"),
            other => panic!("undo 类型错应 Discarded：{other:?}"),
        }
        assert!(!file.exists());

        // 缺 `model_dirty` ⇒ Discarded（本票新增的顶层键是必需项）。
        let mut no_model_dirty = good.clone();
        no_model_dirty.as_object_mut().unwrap().remove("model_dirty");
        std::fs::write(&file, serde_json::to_string(&no_model_dirty).unwrap()).unwrap();
        match fresh.restore_from(&file) {
            RestoreOutcome::Discarded(reason) => {
                assert!(reason.contains("model_dirty"), "{reason}")
            }
            other => panic!("缺 model_dirty 应 Discarded：{other:?}"),
        }
        assert!(!file.exists());
        assert!(fresh.path().is_none());
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_file(net2);
    }
}
