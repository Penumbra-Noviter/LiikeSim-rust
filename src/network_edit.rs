//! G4 路网编辑 DTO：从 [`NetworkDoc`] 读取可编辑的路段/车道/NMV 输入/车辆输入/采集点/
//! 信号配时标量字段，校验后只修改目标 XML 元素的属性，再经 [`NetworkEditModel::save_to`]
//! 原子写回。
//!
//! 设计边界：
//! - 不重建整份 XML，未知元素/属性/顺序/注释/文本/CDATA 全部保留（见 `network_doc`）；
//! - 标量字段 + 路段折线几何（`route.geom`，写回时同步 `length`）；`laneNum` 外侧增减与
//!   路宽同步在本层；拓扑编辑（`add_route` / `remove_route` / `move_node_linked`）在本层，
//!   连接器几何重建仍归 `connector_geom`；
//! - NMV 输入仅编辑 `<nonMotorizedVehicles><nonMotorizedVehInput .../>`，不绑定仿真运行时；
//! - 车辆输入只编辑 `<carInput>` 自身十个属性，嵌套 `<vehicleProperties>` 原样保留；
//! - 采集点编辑 `<dataCapturePoints><capturePoint .../>` 六属性；
//! - 信号配时编辑 `<signalTimings><signalTiming .../>` 八属性（不改运行期信号状态）。

use std::path::Path;

use crate::connector_geom;
use crate::network::{MAX_ROUTE_LANES as MAX_NEW_ROUTE_LANES, load_network};
use crate::network_doc::{NetworkDoc, XmlElement, XmlNode, escape_attr};

use table_family::{nth_child_element_mut, nth_child_element_position, remove_child_element};

mod table_family;

/// 从表族编辑 DTO 的 Rust 字段名查询对应的 XML 属性，不暴露内部读写接口。
pub trait EditXmlField {
    /// 返回该字段对应的属性名。字段名区分大小写，未知字段返回 `None`。
    /// 多个字段可以共享同一属性，例如 `RsuEdit` 的 `x` 和 `y` 均对应 `location`。
    fn xml_attribute(field: &str) -> Option<&'static str>;
}

/// 路段几何折线控制点（`route.geom` 的一个 `x,y,z` 顶点）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RoutePoint {
    /// 世界坐标 x。
    pub x: f64,
    /// 世界坐标 y。
    pub y: f64,
    /// 世界坐标 z（GUI 只改 x/y 时原样保留）。
    pub z: f64,
}

/// 路段可编辑字段（`roadNo` 为稳定键，不在更新里改）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RouteUpdate {
    /// `name` 属性。
    pub name: Option<String>,
    /// `desp` 属性。
    pub desp: Option<String>,
    /// `capacity` 属性（非负整数）。
    pub capacity: Option<i32>,
    /// `width` 属性（有限正数）。
    pub width: Option<f64>,
    /// `roadLevel` 属性。
    pub road_level: Option<String>,
    /// `geom` 折线控制点（至少 2 点、有限且总长 > 0；写回时同步 `length` 属性）。
    pub geom: Option<Vec<RoutePoint>>,
    /// `typeId`（非负整数；原版路段类型，GUI 只读下拉之外允许编辑）。
    pub type_id: Option<i32>,
    /// `upNodeId`（非负整数；0 表示不衔接）。
    pub up_node_id: Option<i32>,
    /// `downNodeId`（非负整数；0 表示不衔接）。
    pub down_node_id: Option<i32>,
}

/// 新增路段输入：编号由调用方指定（GUI 默认 `max(roadNo)+1`），模型只校验唯一性与字段。
///
/// 新路段不自动创建连接器或 `<node>`；`width` 恒由 `lane_widths` 求和，不接受外部 `width`。
#[derive(Debug, Clone, PartialEq)]
pub struct RouteCreateInput {
    /// `roadNo`（正整数且当前模型中唯一）。
    pub road_no: i32,
    /// `capacity`（非负整数）。
    pub capacity: i32,
    /// `name`。
    pub name: String,
    /// `desp`。
    pub desp: String,
    /// `roadLevel`。
    pub road_level: String,
    /// `typeId`（`type` 固定写默认值 `1`）。
    pub type_id: i32,
    /// `upNodeId`（不要求存在于 `<nodes>`；0 表示不衔接）。
    pub up_node_id: i32,
    /// `downNodeId`（不要求存在于 `<nodes>`；0 表示不衔接）。
    pub down_node_id: i32,
    /// 车道数（`laneNo` 为 `1..=lane_num`）。
    pub lane_num: i32,
    /// 每条车道宽度；空表示全部取默认 `3.5`，非空时长度必须等于 `lane_num`。
    pub lane_widths: Vec<f64>,
    /// 新车道默认速度（有限正数，原版 `Lane` 默认 `30.0`）。
    pub lane_speed: f64,
    /// 折线控制点（至少 2 点、有限、总长 > 0）。
    pub geom: Vec<RoutePoint>,
}

impl Default for RouteCreateInput {
    fn default() -> Self {
        Self {
            road_no: 0,
            capacity: 0,
            name: String::new(),
            desp: String::new(),
            road_level: String::new(),
            type_id: 1,
            up_node_id: 0,
            down_node_id: 0,
            lane_num: 1,
            lane_widths: Vec::new(),
            lane_speed: 30.0,
            geom: Vec::new(),
        }
    }
}

/// 删除路段的引用处置策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeletePolicy {
    /// 任一引用面存在引用即拒绝，不改模型。
    BlockOnDependents,
    /// 显式级联删除连接器（普通/rd/ramp）、车路径（父+静态）、车输入、NMV、断面、采集点；
    /// RSU/排队计数器/期望速度/斑马线仍阻断。
    Cascade,
}

/// 路段拓扑变更报告：成功时返回的级联清单与不自动执行的提示。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RouteChangeReport {
    /// 级联删除的引用面计数摘要（`add_route` / `move_node_linked` 为空）。
    pub cascaded: Vec<String>,
    /// 需要用户手动处理的提示（如 `trunkLine` 范围未自动同步）。
    pub warnings: Vec<String>,
}

/// 一个引用面的删除方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RouteRefKind {
    /// 连接器族：删除时先收集受影响节点、清本族行，再按节点重排编号。
    Connector,
    /// `carRoutes` 父级与挂在它下面的 `staticCarRoutes`（同一删除函数成对处理）。
    CarRoutes,
    /// 带 `roadNo` 的普通行；`outer` 是嵌套外层段（如 `pedInfos` 下的 `zebraCrossings`）。
    AttrRows,
}

/// 路段引用面的单一声明。
struct RouteRefSurface {
    /// XML 段名（嵌套族为内层段，如 `zebraCrossings`）。
    section: &'static str,
    /// 行标签（同时是报告里的标签文本）。
    tag: &'static str,
    /// 嵌套族的外层段（`zebraCrossings` 在 `pedInfos` 下）；顶层族为 `None`。
    outer: Option<&'static str>,
    kind: RouteRefKind,
    /// 硬引用：级联策略下仍拒绝删除。
    hard: bool,
}

/// 路段引用面清单（唯一声明处）。
///
/// 三处曾各自手写这份清单——`BlockOnDependents` 的拒绝报告、`Cascade` 的删除循环、
/// 硬引用判定；新增一个引用族（表族声明里的 `ctx: [routes]` 已有 10 个）时只能靠人
/// 记得三处同步，漏一处就会出现「报告不报、删除留孤儿行」或反之。
/// `remove_route` 与两个计数口都只读这张表；顺序即报告文案顺序。
///
/// 与 `network_edit/table_family.rs` 的 `ctx: [routes]` 声明保持同集合：
/// 测试 `route_reference_surfaces_cover_every_route_ctx_family` 锁住这条等式。
const ROUTE_REF_SURFACES: &[RouteRefSurface] = &[
    RouteRefSurface { section: "connectors", tag: "connector", outer: None, kind: RouteRefKind::Connector, hard: false },
    RouteRefSurface { section: "rdConnectors", tag: "rdConnector", outer: None, kind: RouteRefKind::Connector, hard: false },
    RouteRefSurface { section: "rampConnectors", tag: "rampConnector", outer: None, kind: RouteRefKind::Connector, hard: false },
    RouteRefSurface { section: "carRoutes", tag: "carRoute", outer: None, kind: RouteRefKind::CarRoutes, hard: false },
    RouteRefSurface { section: "carInputs", tag: "carInput", outer: None, kind: RouteRefKind::AttrRows, hard: false },
    RouteRefSurface { section: "nonMotorizedVehicles", tag: "nonMotorizedVehInput", outer: None, kind: RouteRefKind::AttrRows, hard: false },
    RouteRefSurface { section: "transects", tag: "transect", outer: None, kind: RouteRefKind::AttrRows, hard: false },
    RouteRefSurface { section: "dataCapturePoints", tag: "capturePoint", outer: None, kind: RouteRefKind::AttrRows, hard: false },
    RouteRefSurface { section: "rsus", tag: "rsu", outer: None, kind: RouteRefKind::AttrRows, hard: true },
    RouteRefSurface { section: "queueCounters", tag: "queueCounter", outer: None, kind: RouteRefKind::AttrRows, hard: true },
    RouteRefSurface { section: "expectedSpeeds", tag: "expectedSpeed", outer: None, kind: RouteRefKind::AttrRows, hard: true },
    RouteRefSurface { section: "zebraCrossings", tag: "zebraCrossing", outer: Some("pedInfos"), kind: RouteRefKind::AttrRows, hard: true },
];

/// 车道可编辑标量（`(roadsegId, laneNo)` 为稳定键）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaneUpdate {
    /// `speed` 属性（有限非负数）。
    pub speed: Option<f64>,
    /// `width` 属性（有限正数）。
    pub width: Option<f64>,
    /// `acceleration` 属性（布尔写 `true`/`false`）。
    pub acceleration: Option<bool>,
    /// `allow` 属性（允许车型文本，原样写回）。
    pub allow: Option<String>,
    /// `disallow` 属性（禁行车型文本，原样写回）。
    pub disallow: Option<String>,
    /// `changeLeft` 属性。
    pub change_left: Option<String>,
    /// `changeRight` 属性。
    pub change_right: Option<String>,
    /// `nodeId` 属性（非负整数）。
    pub node_id: Option<i32>,
    /// `inputLeftLine` 原样字符串（应急车道线属性由 GUI 组装）。
    pub input_left_line: Option<String>,
    /// `inputRightLine` 原样字符串。
    pub input_right_line: Option<String>,
    /// `direction` 原样文本（原版可为 `"2"`/`"left"` 等；缺失按 `"2"` 读）。
    pub direction: Option<String>,
    /// `laFunction`（车道功能文本，原样写回）。
    pub la_function: Option<String>,
}

/// 路段编辑视图。
#[derive(Debug, Clone, PartialEq)]
pub struct RouteEdit {
    /// `roadNo`。
    pub road_no: i32,
    /// `capacity`。
    pub capacity: i32,
    /// `name`。
    pub name: String,
    /// `desp`。
    pub desp: String,
    /// `laneNum`。
    pub lane_num: i32,
    /// `width`。
    pub width: f64,
    /// `roadLevel`。
    pub road_level: String,
    /// `typeId`（路段类型；只读。车辆路径画布选线据此拒绝进口道/隧道/收费站 6/8/9）。
    pub type_id: i32,
    /// `length`（应急车道线属性 `{length},S,WHITE;` 的来源；编辑几何后由折线重算）。
    pub length: f64,
    /// `upNodeId`（连接器 `nodeId` 取自下游路段的 `upNodeId`）。
    pub up_node_id: i32,
    /// `downNodeId`（连接器 `nodeId` 取自上游路段的 `downNodeId`）。
    pub down_node_id: i32,
    /// `geom` 折线控制点（解析失败在 `from_doc` 报错；缺失/空为 `[]`）。
    pub geom: Vec<RoutePoint>,
}

/// 普通 `<connector>` 编辑视图（拓扑键：`node_id/from_edge/from_lane/to_edge/to_lane`）。
///
/// 只覆盖普通连接器：`<rdConnector>` / `<rampConnector>` 在本层只读保留，不重建。
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectorEdit {
    /// `nodeId`。
    pub node_id: i32,
    /// `fromEdge`。
    pub from_edge: i32,
    /// `fromLane`。
    pub from_lane: i32,
    /// `toEdge`。
    pub to_edge: i32,
    /// `toLane`。
    pub to_lane: i32,
    /// `linkIndex`。
    pub link_index: i32,
    /// `speed`。
    pub speed: f64,
    /// `length`。
    pub length: f64,
    /// `shape`（原样文本；重建时按几何重算）。
    pub shape: String,
}

/// 连接器拓扑键（`remove_connector` / 重排用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectorKey {
    /// `nodeId`。
    pub node_id: i32,
    /// `fromEdge`。
    pub from_edge: i32,
    /// `fromLane`。
    pub from_lane: i32,
    /// `toEdge`。
    pub to_edge: i32,
    /// `toLane`。
    pub to_lane: i32,
}

/// 车道编辑视图。
#[derive(Debug, Clone, PartialEq)]
pub struct LaneEdit {
    /// `roadsegId`（所属路段号）。
    pub road_no: i32,
    /// `laneNo`。
    pub lane_no: i32,
    /// `speed`。
    pub speed: f64,
    /// `width`。
    pub width: f64,
    /// `acceleration`。
    pub acceleration: bool,
    /// `allow`。
    pub allow: String,
    /// `disallow`。
    pub disallow: String,
    /// `changeLeft`。
    pub change_left: String,
    /// `changeRight`。
    pub change_right: String,
    /// `nodeId`。
    pub node_id: i32,
    /// `inputLeftLine` 原样文本。
    pub input_left_line: String,
    /// `inputRightLine` 原样文本。
    pub input_right_line: String,
    /// `direction` 原样文本（缺失按 `"2"` 读）。
    pub direction: String,
    /// `laFunction`（缺失按空串读）。
    pub la_function: String,
}

/// 节点可编辑视图：只暴露 `<node x/y/z>` 三个坐标属性。
///
/// 语义边界（预研 §2，勿越界）：原版 `<node x/y/z>` 只是元数据——画布徽标位置取关联路段
/// 端点平均，仿真只消费 `num/tl/type`。`update_node_coords` 只改 XML 坐标、不联动端点；
/// 画布拖拽走 [`NetworkEditModel::move_node_linked`]，由它显式平移关联路段端点并重算长度。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NodeEdit {
    /// `num`（稳定键）。
    pub num: i32,
    /// `x`（缺失按 `0.0` 读，更新时补写属性）。
    pub x: f64,
    /// `y`。
    pub y: f64,
    /// `z`。
    pub z: f64,
}

/// 非机动车输入视图（XML 六属性）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NmvInputEdit {
    /// `startTime`。
    pub start_time: i32,
    /// `endTime`。
    pub end_time: i32,
    /// `roadNo`（路段号，不是车道号）。
    pub road_no: i32,
    /// `fino`（编号）。
    pub fino: i32,
    /// `fiName`（名称）。
    pub fi_name: String,
    /// `volume`（流量）。
    pub volume: i32,
}

/// 车辆输入（`<carInput>`）编辑视图：只覆盖 `<carInput>` 自身的十个属性；
/// 嵌套 `<vehicleProperties>`（每车输入一组车型动力学参数）原样保留，不在此层编辑。
#[derive(Debug, Clone, PartialEq)]
pub struct CarInputEdit {
    /// `cino`（车辆输入编号，正整数且唯一）。
    pub cino: i32,
    /// `ciName`（名称，自由文本）。
    pub ci_name: String,
    /// `roadNo`（入口路段号，必须存在）。
    pub road_no: i32,
    /// `nodeId`（非负整数）。
    pub node_id: i32,
    /// `startTime`（秒，有限非负数）。
    pub start_time: f64,
    /// `endTime`（秒，有限且不早于 `startTime`；全路网最大者决定 `end_time`）。
    pub end_time: f64,
    /// `volume`（时段总量，辆/时段，有限非负数）。
    pub volume: f64,
    /// `bigCarRatio` 原样文本（如 `"0%"`）。
    pub big_car_ratio: String,
    /// `midCarRatio` 原样文本。
    pub mid_car_ratio: String,
    /// `smallCarRatio` 原样文本。
    pub small_car_ratio: String,
}

/// 数据采集点（`<dataCapturePoints><capturePoint>`）编辑视图（六属性，字段名照 XML）。
#[derive(Debug, Clone, PartialEq)]
pub struct CapturePointEdit {
    /// `dcNo`（采集点编号，正整数且唯一）。
    pub dc_no: i32,
    /// `dcName`（名称，自由文本）。
    pub dc_name: String,
    /// `location`（沿车道里程，米，有限非负数）。
    pub location: f64,
    /// `nodeId`（非负整数）。
    pub node_id: i32,
    /// `roadNo`（必须存在）。
    pub road_no: i32,
    /// `laneNo`（该路段上必须存在）。
    pub lane_no: i32,
}

/// 信号配时（`<signalTimings><signalTiming>`）编辑视图（八属性，字段名照 XML）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignalTimingEdit {
    /// `nodeId`（信控节点号，正整数）。
    pub node_id: i32,
    /// `phaseNo`（相位号，正整数；(nodeId, phaseNo) 唯一）。
    pub phase_no: i32,
    /// `phaseName`。
    pub phase_name: String,
    /// `phaseState`（如 `"GGG"`）。
    pub phase_state: String,
    /// `pedPhaseState`（原样保留，可空）。
    pub ped_phase_state: String,
    /// `nxtPhaseState`（下一相位号，非负整数）。
    pub next_phase: i32,
    /// `phaseDuration`（秒，非负整数）。
    pub phase_duration: i32,
    /// `offset`（秒，非负整数）。
    pub offset: i32,
}

/// 车辆路径（`<carRoutes><carRoute>`）编辑视图（七属性，字段名照 XML）。
///
/// 原版依据：`CarRouteService.java#createCarRoutes/readCarRoute`。
#[derive(Debug, Clone, PartialEq)]
pub struct CarRouteEdit {
    /// `carRouteNo`（车辆路径编号，正整数且全局唯一）。
    pub car_route_no: i32,
    /// `crName`。
    pub cr_name: String,
    /// `roadNo`（起点路段，必须存在）。
    pub road_no: i32,
    /// `location`（沿起点路段里程，米，有限非负数）。
    pub location: f64,
    /// `carClass`（车辆类别文本，原样保留）。
    pub car_class: String,
    /// `allCarType`（布尔，XML 写 `true`/`false`）。
    pub all_car_type: bool,
    /// `nodeId`（非负整数）。
    pub node_id: i32,
}

/// 静态车辆路径（`<carRoute>/<staticCarRoutes>`）编辑视图（七属性）。
#[derive(Debug, Clone, PartialEq)]
pub struct StaticCarRouteEdit {
    /// `staticCarRouteNo`（同一父 `carRoute` 内正整数且唯一）。
    pub static_car_route_no: i32,
    /// `scrName`。
    pub scr_name: String,
    /// `carRouteNo`（必须等于父车辆路径编号）。
    pub car_route_no: i32,
    /// `desRoadNo`（目的路段，必须存在）。
    pub des_road_no: i32,
    /// `location`（沿目的路段里程，米，有限非负数）。
    pub location: f64,
    /// `volume`（相对流量整数；校验只用非负下界，真实样例可 >100。原版 GUI 读取时按同父
    /// 累计截断到 100%，本保序编辑器不截断、写回原值；同父合计不等于 100 由 GUI 提示）。
    pub volume: i32,
    /// `nodeId`（非负整数）。
    pub node_id: i32,
}

/// RSU 静态配置（`<rsus><rsu>`）编辑视图（七字段，坐标取自 `location="[x,y]"`）。
///
/// 编辑器选择最后一条可用记录，保留其余 `<rsu>` 和未知属性。读取时跳过坐标不足两个数、
/// 名称为空或半径不大于 0 的记录——判据与仿真加载（`network.rs` 的 `handle_rsu`）相同，
/// `NaN` 半径两边都跳过。更新或新增时要求坐标有限、半径为有限正数。
#[derive(Debug, Clone, PartialEq)]
pub struct RsuEdit {
    /// `rsuName`（非空文本）。
    pub name: String,
    /// `rsuNo`（正整数）。
    pub rsu_no: i32,
    /// `location` 的 x 分量（有限数）。
    pub x: f64,
    /// `location` 的 y 分量（有限数）。
    pub y: f64,
    /// `radius`（覆盖半径，有限正数）。
    pub radius: f64,
    /// `roadNo`（所属路段，必须存在）。
    pub road_no: i32,
    /// `status`（`true`/`false`，XML 写 `status="true"`/`"false"`）。
    pub enabled: bool,
}

/// 绿化带（`<greenbelts><greenbelt>`）编辑视图（三属性，字段名照 XML）。
///
/// 原版依据：`XMLUtils.java:199-206`（写 `num`/`geom`/`greenbeltWidth`）、
/// `GreenbeltService.java:101-107`（读侧 `Integer.parseInt(num)` / `geom` 原串 / `Double.parseDouble`）。
#[derive(Debug, Clone, PartialEq)]
pub struct GreenbeltEdit {
    /// `num`（正整数且唯一）。
    pub num: i32,
    /// `geom` 折线控制点（至少 2 点、有限且二维总长 > 0；写回规范文本 `[x,y,z;…]`）。
    pub geom: Vec<RoutePoint>,
    /// `greenbeltWidth`（米，有限正数）。
    pub greenbelt_width: f64,
}

/// 断面（`<transects><transect>`）编辑视图（六属性，字段名照 XML）。
///
/// 原版依据：`TransectService.java:234-245`（读）、`:247-266`（写 `roadNo`/`transectNo`/`transectName`/
/// `location`/`coordinates`/`sectionIndex`）。
#[derive(Debug, Clone, PartialEq)]
pub struct TransectEdit {
    /// `roadNo`（引用存在的路段）。
    pub road_no: i32,
    /// `transectNo`（正整数且唯一）。
    pub transect_no: i32,
    /// `transectName`（原串，可为空）。
    pub transect_name: String,
    /// `location`（沿路段位置，有限非负数）。
    pub location: f64,
    /// `coordinates`（原串，可为空）。
    pub coordinates: String,
    /// `sectionIndex`（段索引，非负整数）。
    pub section_index: i32,
}

/// 排队计数器（`<queueCounters><queueCounter>`）编辑视图（六属性，字段名照 XML）。
///
/// 原版依据：`QueueCounterService.java` 的 `readQueueCounters`/`createQueueCounters`
/// （`id`/`roadNo`/`qcNo`/`qcName`/`location`/`nodeId`；写侧原版误用 `allExpectedSpeeds` 判空，本实现不复刻）。
#[derive(Debug, Clone, PartialEq)]
pub struct QueueCounterEdit {
    /// `id`（主键，正整数且唯一）。
    pub id: i32,
    /// `roadNo`（引用存在的路段）。
    pub road_no: i32,
    /// `qcNo`（编号，正整数且唯一）。
    pub qc_no: i32,
    /// `qcName`（原串，可为空）。
    pub qc_name: String,
    /// `location`（沿路段位置，有限非负数）。
    pub location: f64,
    /// `nodeId`（路口节点号，非负整数）。
    pub node_id: i32,
}

/// 期望速度（`<expectedSpeeds><expectedSpeed>`）编辑视图（15 属性，字段名照 XML）。
///
/// 原版依据：`ExpectedSpeedService.java` 的 `readExSpeeds`/`createExSpeeds`
/// （`id/startTime/endTime/roadNo/laneNo/esNo/esName/location/esDistribution1..6/nodeId`）。
#[derive(Debug, Clone, PartialEq)]
pub struct ExpectedSpeedEdit {
    /// `id`（主键，正整数且唯一）。
    pub id: i32,
    /// `startTime`（生效起始秒，非负）。
    pub start_time: i32,
    /// `endTime`（生效结束秒，>= start_time）。
    pub end_time: i32,
    /// `roadNo`（引用存在的路段）。
    pub road_no: i32,
    /// `laneNo`（引用存在的车道）。
    pub lane_no: i32,
    /// `esNo`（编号，正整数且唯一）。
    pub es_no: i32,
    /// `esName`（原串，可为空）。
    pub es_name: String,
    /// `location`（沿路段位置，有限非负数）。
    pub location: f64,
    /// `esDistribution1`（原串，可为空）。
    pub es_distribution1: String,
    /// `esDistribution2`（原串，可为空）。
    pub es_distribution2: String,
    /// `esDistribution3`（原串，可为空）。
    pub es_distribution3: String,
    /// `esDistribution4`（原串，可为空）。
    pub es_distribution4: String,
    /// `esDistribution5`（原串，可为空）。
    pub es_distribution5: String,
    /// `esDistribution6`（原串，可为空）。
    pub es_distribution6: String,
    /// `nodeId`（路口节点号，非负整数）。
    pub node_id: i32,
}

/// 行人区（`<pedInfos>/<pedAreas>/<area>`）编辑视图（四属性，字段名照 XML）。
///
/// 原版依据：`PedestrianInputService.java:130-140`（写 `id/length/x/y`）、`:225-240`（读）。
#[derive(Debug, Clone, PartialEq)]
pub struct PedAreaEdit {
    /// `id`（正整数且唯一）。
    pub id: i32,
    /// `length`（边长，有限正数）。
    pub length: f64,
    /// `x`（世界坐标，有限数）。
    pub x: f64,
    /// `y`（世界坐标，有限数）。
    pub y: f64,
}

/// 行人输入（`<pedInfos>/<pedInputs>/<pedInput>`）编辑视图（五属性，字段名照 XML）。
///
/// 原版依据：`PedestrianInputService.java:192-201`（写 `areaId/nodeId/startTime/endTime/volume`）、
/// `:314-325`（读：nodeId 空/null 按 0）。
#[derive(Debug, Clone, PartialEq)]
pub struct PedInputEdit {
    /// `areaId`（引用存在的行人区）。
    pub area_id: i32,
    /// `nodeId`（路口节点号，非负整数；原版空按 0）。
    pub node_id: i32,
    /// `startTime`（起始秒，非负整数）。
    pub start_time: i32,
    /// `endTime`（结束秒，>= startTime）。
    pub end_time: i32,
    /// `volume`（人次，非负整数）。
    pub volume: i32,
}

/// 斑马线（`<pedInfos>/<zebraCrossings>/<zebraCrossing>`）编辑视图（九属性，字段名照 XML）。
///
/// 原版依据：`PedestrianInputService.java:140-190`（写 `id/nodeId/roadNo/lightDurationsUpper/
/// lightDurationsLower/lightColor/connectedAreas/area1Id/area2Id`）、`:245-310`（读；nodeId/roadNo/
/// area1Id/area2Id 缺省 0）。
#[derive(Debug, Clone, PartialEq)]
pub struct ZebraCrossingEdit {
    /// `id`（正整数且唯一）。
    pub id: i32,
    /// `nodeId`（路口节点号，非负整数）。
    pub node_id: i32,
    /// `roadNo`（引用存在的路段）。
    pub road_no: i32,
    /// `lightDurationsUpper`（原串，可为空；空时写回移除属性）。
    pub light_durations_upper: String,
    /// `lightDurationsLower`（原串，可为空；空时写回移除属性）。
    pub light_durations_lower: String,
    /// `lightColor`（原串，可为空；空时写回移除属性）。
    pub light_color: String,
    /// `connectedAreas`（逗号分隔行人区 id；空时写回移除属性）。
    pub connected_areas: String,
    /// `area1Id`（非负整数；非 0 时必须引用存在行人区）。
    pub area1_id: i32,
    /// `area2Id`（非负整数；非 0 时必须引用存在行人区）。
    pub area2_id: i32,
}

/// 干线（`<root>` 直接子元素 `<trunkLine>`，全局单条）编辑视图（六属性，字段名照 XML）。
///
/// 原版依据：`TrunkLineService.readTrunkLine(Element)`（读）与 `createTrunkInfo`（写，`trunkNo != 0`
/// 才写属性）；多条 `<trunkLine>` 时后者覆盖前者，本视图暴露最后一条、其余原样保留。
#[derive(Debug, Clone, PartialEq)]
pub struct TrunkLineEdit {
    /// `trunkNo`（非 0；原版写侧 `trunkNo != 0` 才写）。
    pub trunk_no: i32,
    /// `trunkName`（缺省空串）。
    pub trunk_name: String,
    /// `maxEdgeClo`（无范围约束，默认路网 `0` 合法）。
    pub max_edge_clo: i32,
    /// `minEdgeClo`。
    pub min_edge_clo: i32,
    /// `maxEdgeId`。
    pub max_edge_id: i32,
    /// `minEdgeId`。
    pub min_edge_id: i32,
}

/// 无人机航线（`<droneRoutes><droneRoute>`）编辑视图（八属性，字段名照 XML）。
///
/// 原版依据：`DroneRouteService.readDroneRoutes`（读）与 `createDroneRoutes`（写）。
#[derive(Debug, Clone, PartialEq)]
pub struct DroneRouteEdit {
    /// `startTime`（非负整数）。
    pub start_time: i32,
    /// `endTime`（>= `startTime`）。
    pub end_time: i32,
    /// `dno`（无人机编号，正整数且唯一）。
    pub dno: i32,
    /// `dName`（缺省空串）。
    pub d_name: String,
    /// `start`（起点坐标串，缺省空串）。
    pub start: String,
    /// `end`（终点坐标串，缺省空串）。
    pub end: String,
    /// `speed`（缺省 0.0；有限非负数）。
    pub speed: f64,
    /// `height`（缺省 0.0；有限非负数）。
    pub height: f64,
}

/// 路网编辑会话：DOM + 可编辑 DTO + 脏标记。
#[derive(Debug, Clone)]
pub struct NetworkEditModel {
    doc: NetworkDoc,
    routes: Vec<RouteEdit>,
    lanes: Vec<LaneEdit>,
    nodes: Vec<NodeEdit>,
    connectors: Vec<ConnectorEdit>,
    nmv_inputs: Vec<NmvInputEdit>,
    car_inputs: Vec<CarInputEdit>,
    capture_points: Vec<CapturePointEdit>,
    signal_timings: Vec<SignalTimingEdit>,
    car_routes: Vec<CarRouteEdit>,
    /// 与 `car_routes` 平行的嵌套静态路径视图（每个父的 `<staticCarRoutes>` 文档顺序）。
    static_car_routes: Vec<Vec<StaticCarRouteEdit>>,
    /// 主 RSU（文档中最后一条**有效** `<rsu>`，与 `Network::handle_rsu` 的后者覆盖前者一致；无则 `None`）。
    rsu: Option<RsuEdit>,
    /// `rsu` 在 `<rsus>` 直接子元素 `<rsu>` 中的序号（`rsu` 为 `None` 时无意义）。
    rsu_index: usize,
    /// 绿化带视图（`<greenbelts><greenbelt>` 文档顺序）。
    greenbelts: Vec<GreenbeltEdit>,
    /// 断面视图（`<transects><transect>` 文档顺序）。
    transects: Vec<TransectEdit>,
    /// 排队计数器视图（`<queueCounters><queueCounter>` 文档顺序）。
    queue_counters: Vec<QueueCounterEdit>,
    /// 期望速度视图（`<expectedSpeeds><expectedSpeed>` 文档顺序）。
    expected_speeds: Vec<ExpectedSpeedEdit>,
    /// 行人区视图（`<pedInfos>/<pedAreas>/<area>` 文档顺序）。
    ped_areas: Vec<PedAreaEdit>,
    /// 行人输入视图（`<pedInfos>/<pedInputs>/<pedInput>` 文档顺序）。
    ped_inputs: Vec<PedInputEdit>,
    /// 斑马线视图（`<pedInfos>/<zebraCrossings>/<zebraCrossing>` 文档顺序）。
    zebra_crossings: Vec<ZebraCrossingEdit>,
    /// 干线（`<root>` 直接子元素中最后一条 `<trunkLine>`；无则 `None`）。
    trunk_line: Option<TrunkLineEdit>,
    /// `trunk_line` 在 `<root>` 直接子元素 `<trunkLine>` 中的序号（`trunk_line` 为 `None` 时无意义）。
    trunk_line_index: usize,
    /// 无人机航线视图（`<droneRoutes><droneRoute>` 文档顺序）。
    drone_routes: Vec<DroneRouteEdit>,
    dirty: bool,
}

/// 车道数调整模式（原版 `RouteEditController` 四个复选框）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneChangeMode {
    /// 尾部追加；新车道号从旧最大号连续递增。
    OuterIncrease,
    /// 尾部裁减；只删除编号最大的车道。
    OuterDecrease,
    /// 内侧（laneNo 1 侧）插入；既有车道号与连接器车道号整体 +deata。
    InnerIncrease,
    /// 内侧（laneNo 1 侧）裁减；被删车道上的普通连接器一并删除，其余车道号整体 -deata。
    InnerDecrease,
}

/// 统一车道数引擎对普通连接器的处置策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LaneConnectorPolicy {
    /// 被裁车道仍被任意 connector/rdConnector/rampConnector 引用即拒绝。
    BlockAny,
    /// 删除引用被裁车道的普通连接器并重排 `linkIndex`；rd/ramp 引用仍按场景阻断。
    DropOrdinary,
}

impl NetworkEditModel {
    /// 从文本解析并构建编辑模型（自动识别 base64/明文，根必须 `<root>`）。
    pub fn from_text(text: &str) -> Result<Self, String> {
        let doc = NetworkDoc::from_text(text)?;
        Self::from_doc(doc)
    }

    /// 从文件读取并构建编辑模型。
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let doc = NetworkDoc::from_file(path)?;
        Self::from_doc(doc)
    }

    /// 从已有文档构建编辑模型；字段缺失/非法时返回错误（不静默改写文档）。
    pub fn from_doc(doc: NetworkDoc) -> Result<Self, String> {
        reject_duplicate_sections(&doc)?;
        let routes = read_routes(&doc)?;
        let lanes = read_lanes(&doc)?;
        let nodes = read_nodes(&doc)?;
        let connectors = read_connectors(&doc)?;
        let nmv_inputs = table_family::read_sectioned::<NmvInputEdit>(&doc)?;
        let car_inputs = table_family::read_sectioned::<CarInputEdit>(&doc)?;
        let capture_points = table_family::read_sectioned::<CapturePointEdit>(&doc)?;
        let signal_timings = table_family::read_sectioned::<SignalTimingEdit>(&doc)?;
        let car_routes = table_family::read_sectioned::<CarRouteEdit>(&doc)?;
        let static_car_routes =
            table_family::read_children::<StaticCarRouteEdit>(&doc, &car_routes)?;
        let (rsu, rsu_index) = table_family::read_last_valid::<RsuEdit>(&doc);
        let greenbelts = table_family::read_sectioned::<GreenbeltEdit>(&doc)?;
        let transects = table_family::read_sectioned::<TransectEdit>(&doc)?;
        let queue_counters = table_family::read_sectioned::<QueueCounterEdit>(&doc)?;
        let expected_speeds = table_family::read_sectioned::<ExpectedSpeedEdit>(&doc)?;
        let ped_areas = table_family::read_sectioned::<PedAreaEdit>(&doc)?;
        let ped_inputs = table_family::read_sectioned::<PedInputEdit>(&doc)?;
        let zebra_crossings = table_family::read_sectioned::<ZebraCrossingEdit>(&doc)?;
        let (trunk_line, trunk_line_index) =
            table_family::read_root_last::<TrunkLineEdit>(&doc)?;
        let drone_routes = table_family::read_sectioned::<DroneRouteEdit>(&doc)?;
        Ok(Self {
            doc,
            routes,
            lanes,
            nodes,
            connectors,
            nmv_inputs,
            car_inputs,
            capture_points,
            signal_timings,
            car_routes,
            static_car_routes,
            rsu,
            rsu_index,
            greenbelts,
            transects,
            queue_counters,
            expected_speeds,
            ped_areas,
            ped_inputs,
            zebra_crossings,
            trunk_line,
            trunk_line_index,
            drone_routes,
            dirty: false,
        })
    }

    /// 底层只读文档（测试/序列化用）。
    pub fn doc(&self) -> &NetworkDoc {
        &self.doc
    }

    /// 底层文档可变引用：**仅供测试**构造「能进入模型、但删除后重读会失败」的不可达状态，
    /// 用来钉死「失败不改模型」不变量。
    #[cfg(test)]
    pub(crate) fn doc_mut(&mut self) -> &mut NetworkDoc {
        &mut self.doc
    }

    /// 路段视图。
    pub fn routes(&self) -> &[RouteEdit] {
        &self.routes
    }

    /// 车道视图。
    pub fn lanes(&self) -> &[LaneEdit] {
        &self.lanes
    }

    /// 非机动车输入视图。
    pub fn nmv_inputs(&self) -> &[NmvInputEdit] {
        &self.nmv_inputs
    }

    /// 车辆输入视图（`<carInputs>` 文档顺序）。
    pub fn car_inputs(&self) -> &[CarInputEdit] {
        &self.car_inputs
    }

    /// 数据采集点视图（`<dataCapturePoints>` 文档顺序）。
    pub fn capture_points(&self) -> &[CapturePointEdit] {
        &self.capture_points
    }

    /// 信号配时视图（`<signalTimings>` 文档顺序）。
    pub fn signal_timings(&self) -> &[SignalTimingEdit] {
        &self.signal_timings
    }

    /// 车辆路径视图（`<carRoutes><carRoute>` 文档顺序）。
    pub fn car_routes(&self) -> &[CarRouteEdit] {
        &self.car_routes
    }

    /// 指定父车辆路径下的静态车辆路径视图（`<staticCarRoutes>` 文档顺序）。
    pub fn static_car_routes(&self, car_route_index: usize) -> Option<&[StaticCarRouteEdit]> {
        self.static_car_routes
            .get(car_route_index)
            .map(Vec::as_slice)
    }

    /// 主 RSU 视图（`<rsus>` 下最后一条可用记录，筛选规则见 [`RsuEdit`]；无则 `None`）。
    pub fn rsu(&self) -> Option<&RsuEdit> {
        self.rsu.as_ref()
    }

    /// 绿化带视图（`<greenbelts><greenbelt>` 文档顺序）。
    pub fn greenbelts(&self) -> &[GreenbeltEdit] {
        &self.greenbelts
    }

    /// 断面视图（`<transects><transect>` 文档顺序）。
    pub fn transects(&self) -> &[TransectEdit] {
        &self.transects
    }

    /// 排队计数器视图（`<queueCounters><queueCounter>` 文档顺序）。
    pub fn queue_counters(&self) -> &[QueueCounterEdit] {
        &self.queue_counters
    }

    /// 期望速度视图（`<expectedSpeeds><expectedSpeed>` 文档顺序）。
    pub fn expected_speeds(&self) -> &[ExpectedSpeedEdit] {
        &self.expected_speeds
    }

    /// 行人区视图（`<pedInfos>/<pedAreas>/<area>` 文档顺序）。
    pub fn ped_areas(&self) -> &[PedAreaEdit] {
        &self.ped_areas
    }

    /// 行人输入视图（`<pedInfos>/<pedInputs>/<pedInput>` 文档顺序）。
    pub fn ped_inputs(&self) -> &[PedInputEdit] {
        &self.ped_inputs
    }

    /// 斑马线视图（`<pedInfos>/<zebraCrossings>/<zebraCrossing>` 文档顺序）。
    pub fn zebra_crossings(&self) -> &[ZebraCrossingEdit] {
        &self.zebra_crossings
    }

    /// 干线视图（`<root>` 直接子元素中最后一条 `<trunkLine>`；无则 `None`）。
    pub fn trunk_line(&self) -> Option<&TrunkLineEdit> {
        self.trunk_line.as_ref()
    }

    /// 无人机航线视图（`<droneRoutes><droneRoute>` 文档顺序）。
    pub fn drone_routes(&self) -> &[DroneRouteEdit] {
        &self.drone_routes
    }

    /// 导出当前信号配时为原版独立配时 XML 文本（明文 UTF-8）。
    ///
    /// 格式依据：`SignalTimingService.createSignalTiming`（`<root><signalTimings><signalTiming .../>`）
    /// 与 `XMLUtils.createTimingXML`（UTF-8 + XML 声明；导出端不做 base64 包装）。
    /// 属性顺序：`nodeId phaseNo phaseName phaseState pedPhaseState nxtPhaseState phaseDuration offset`。
    /// 空表导出 `<root><signalTimings/></root>`（不改动模型）。
    pub fn export_signal_timing_xml(&self) -> String {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<root>\n");
        if self.signal_timings.is_empty() {
            out.push_str("  <signalTimings/>\n</root>\n");
            return out;
        }
        out.push_str("  <signalTimings>\n");
        for timing in &self.signal_timings {
            let element = table_family::row_element(timing);
            out.push_str("    <");
            out.push_str(&element.name);
            for (key, value) in &element.attrs {
                out.push(' ');
                out.push_str(key);
                out.push_str("=\"");
                out.push_str(&escape_attr(value));
                out.push('"');
            }
            out.push_str("/>\n");
        }
        out.push_str("  </signalTimings>\n</root>\n");
        out
    }

    /// 从独立配时 XML（明文或 base64 包装，或含 `<signalTimings>` 的整份路网 XML）原子导入信号配时表。
    ///
    /// 语义照原版 `XMLUtils.readGreenWave` + `SignalTimingService.readSignalTimings`：
    /// - `<root>` 下 `<signalTimings>` 的每个 `<signalTiming>` 子元素；
    /// - `nodeId/phaseNo/phaseName/phaseState/nxtPhaseState/phaseDuration` 必填；
    ///   `pedPhaseState` 缺省 `""`、`offset` 缺省 0（原版 null → "" / 0）；
    /// - 成功时整体替换 `<signalTimings>` 段（只动该段，文档其它段与未知内容保留），
    ///   表按文件顺序整体替换，`dirty = true`，返回导入条数；
    /// - 任何解析/校验失败（含空段、缺属性、非法值、重复 `(nodeId, phaseNo)`、非 `signalTiming`
    ///   子元素、坏 base64）返回 `Err`，且文档、信号配时表与 `dirty` 均保持不变。
    pub fn import_signal_timings_xml(&mut self, text: &str) -> Result<usize, String> {
        let imported_doc = NetworkDoc::from_text(text)?;
        let timings = parse_imported_signal_timings(&imported_doc)?;
        for (index, timing) in timings.iter().enumerate() {
            validate_signal_timing_fields(timing, &timings, Some(index))?;
        }
        let children: Vec<XmlNode> = timings
            .iter()
            .map(|timing| XmlNode::Element(table_family::row_element(timing)))
            .collect();
        let count = timings.len();
        // 全部校验通过后才动文档与内存表：失败路径不会执行到这里（原子性）。
        let section = ensure_section(&mut self.doc, "signalTimings")?;
        section.children = children;
        self.signal_timings = timings;
        self.dirty = true;
        Ok(count)
    }

    /// 节点视图（文档顺序；`num` 必须唯一，重复时 `from_doc` 已报错）。
    pub fn nodes(&self) -> &[NodeEdit] {
        &self.nodes
    }

    /// 普通 `<connector>` 视图（`<connectors>` 段内文档顺序）。
    pub fn connectors(&self) -> &[ConnectorEdit] {
        &self.connectors
    }

    /// 是否有未保存修改。
    pub fn dirty(&self) -> bool {
        self.dirty
    }

    /// 更新一个路段的标量字段；失败时文档与视图均不变。
    pub fn update_route(&mut self, road_no: i32, update: RouteUpdate) -> Result<(), String> {
        if let Some(name) = &update.name {
            validate_xml_text(name, "路段名称")?;
        }
        if let Some(desp) = &update.desp {
            validate_xml_text(desp, "路段描述")?;
        }
        if let Some(road_level) = &update.road_level {
            validate_xml_text(road_level, "道路等级")?;
        }
        if let Some(capacity) = update.capacity {
            if capacity < 0 {
                return Err(format!("路段 {road_no} capacity 不能为负: {capacity}"));
            }
        }
        if let Some(width) = update.width {
            validate_positive_finite(width, &format!("路段 {road_no} width"))?;
        }
        if let Some(points) = &update.geom {
            validate_geom_points(points, road_no)?;
        }
        if let Some(type_id) = update.type_id {
            if type_id < 0 {
                return Err(format!("路段 {road_no} typeId 不能为负: {type_id}"));
            }
        }
        if let Some(up_node_id) = update.up_node_id {
            if up_node_id < 0 {
                return Err(format!("路段 {road_no} upNodeId 不能为负: {up_node_id}"));
            }
        }
        if let Some(down_node_id) = update.down_node_id {
            if down_node_id < 0 {
                return Err(format!("路段 {road_no} downNodeId 不能为负: {down_node_id}"));
            }
        }
        let index = self
            .routes
            .iter()
            .position(|route| route.road_no == road_no)
            .ok_or_else(|| format!("路段不存在: {road_no}"))?;
        let element = find_route_element_mut(&mut self.doc, road_no)
            .ok_or_else(|| format!("文档中找不到 <route roadNo=\"{road_no}\">"))?;
        if let Some(name) = &update.name {
            element.set_attr("name", name.clone());
        }
        if let Some(desp) = &update.desp {
            element.set_attr("desp", desp.clone());
        }
        if let Some(capacity) = update.capacity {
            element.set_attr("capacity", capacity.to_string());
        }
        if let Some(width) = update.width {
            element.set_attr("width", width.to_string());
        }
        if let Some(road_level) = &update.road_level {
            element.set_attr("roadLevel", road_level.clone());
        }
        if let Some(points) = &update.geom {
            let length = geom_length(points);
            element.set_attr("geom", format_geom(points));
            element.set_attr("length", format!("{length:?}"));
        }
        if let Some(type_id) = update.type_id {
            element.set_attr("typeId", type_id.to_string());
        }
        if let Some(up_node_id) = update.up_node_id {
            element.set_attr("upNodeId", up_node_id.to_string());
        }
        if let Some(down_node_id) = update.down_node_id {
            element.set_attr("downNodeId", down_node_id.to_string());
        }
        let route = &mut self.routes[index];
        if let Some(name) = update.name {
            route.name = name;
        }
        if let Some(desp) = update.desp {
            route.desp = desp;
        }
        if let Some(capacity) = update.capacity {
            route.capacity = capacity;
        }
        if let Some(width) = update.width {
            route.width = width;
        }
        if let Some(road_level) = update.road_level {
            route.road_level = road_level;
        }
        if let Some(points) = update.geom {
            route.length = geom_length(&points);
            route.geom = points;
        }
        if let Some(type_id) = update.type_id {
            route.type_id = type_id;
        }
        if let Some(up_node_id) = update.up_node_id {
            route.up_node_id = up_node_id;
        }
        if let Some(down_node_id) = update.down_node_id {
            route.down_node_id = down_node_id;
        }
        self.dirty = true;
        Ok(())
    }

    /// GUI 新增路段的默认编号：当前最大 `roadNo` + 1（无路段时为 1）。
    pub fn next_route_no(&self) -> i32 {
        self.routes
            .iter()
            .map(|route| route.road_no)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    /// 新增路段及其车道；不自动创建连接器/节点，`width` 由车道宽度求和。
    ///
    /// 失败时文档、视图与 `dirty` 均不变；成功时返回报告（`trunkLine` 范围只提示不改）。
    pub fn add_route(&mut self, input: RouteCreateInput) -> Result<RouteChangeReport, String> {
        if input.road_no <= 0 {
            return Err(format!("新增路段 roadNo 必须为正整数: {}", input.road_no));
        }
        if self.routes.iter().any(|route| route.road_no == input.road_no) {
            return Err(format!("路段编号重复: {}", input.road_no));
        }
        if input.capacity < 0 {
            return Err(format!("路段 {} capacity 不能为负: {}", input.road_no, input.capacity));
        }
        if input.type_id < 0 {
            return Err(format!("路段 {} typeId 不能为负: {}", input.road_no, input.type_id));
        }
        if input.up_node_id < 0 || input.down_node_id < 0 {
            return Err(format!(
                "路段 {} 的 upNodeId/downNodeId 不能为负: {}/{}",
                input.road_no, input.up_node_id, input.down_node_id
            ));
        }
        validate_xml_text(&input.name, "路段名称")?;
        validate_xml_text(&input.desp, "路段描述")?;
        validate_xml_text(&input.road_level, "道路等级")?;
        validate_geom_points(&input.geom, input.road_no)?;
        if input.lane_num <= 0 || input.lane_num > MAX_NEW_ROUTE_LANES {
            return Err(format!(
                "路段 {} laneNum 必须在 1..={MAX_NEW_ROUTE_LANES}: {}",
                input.road_no, input.lane_num
            ));
        }
        validate_positive_finite(input.lane_speed, &format!("路段 {} 车道速度", input.road_no))?;
        let lane_widths = if input.lane_widths.is_empty() {
            vec![3.5; input.lane_num as usize]
        } else {
            if input.lane_widths.len() != input.lane_num as usize {
                return Err(format!(
                    "路段 {} lane_widths 数量 {} 与 laneNum {} 不一致",
                    input.road_no, input.lane_widths.len(), input.lane_num
                ));
            }
            input.lane_widths.clone()
        };
        let mut width = 0.0;
        for (index, lane_width) in lane_widths.iter().enumerate() {
            validate_positive_finite(*lane_width, &format!("路段 {} 车道 {} width", input.road_no, index + 1))?;
            width += *lane_width;
        }
        validate_positive_finite(width, &format!("路段 {} width", input.road_no))?;
        let length = geom_length(&input.geom);
        let mut doc = self.doc.clone();
        let mut route = XmlElement::new("route");
        for (name, value) in [
            ("roadNo", input.road_no.to_string()),
            ("capacity", input.capacity.to_string()),
            ("name", input.name.clone()),
            ("desp", input.desp.clone()),
            ("laneNum", input.lane_num.to_string()),
            ("length", format!("{length:?}")),
            ("width", format!("{width:?}")),
            ("roadLevel", input.road_level.clone()),
            ("type", "1".to_string()),
            ("upNodeId", input.up_node_id.to_string()),
            ("downNodeId", input.down_node_id.to_string()),
            ("typeId", input.type_id.to_string()),
            ("geom", format_geom(&input.geom)),
        ] {
            route.set_attr(name, value);
        }
        ensure_section(&mut doc, "routes")?.children.push(XmlNode::Element(route));
        let lanes_section = ensure_section(&mut doc, "lanes")?;
        for (index, lane_width) in lane_widths.iter().enumerate() {
            let mut lane = new_lane_element(
                input.road_no,
                index as i32 + 1,
                &input.up_node_id.to_string(),
                &input.down_node_id.to_string(),
                "2",
            );
            lane.set_attr("width", format!("{lane_width:?}"));
            lane.set_attr("speed", format!("{:?}", input.lane_speed));
            lane.set_attr("laFunction", "直行");
            lanes_section.children.push(XmlNode::Element(lane));
        }
        let mut next = Self::from_doc(doc)?;
        next.dirty = true;
        let mut report = RouteChangeReport::default();
        if self.trunk_line.is_some() {
            report.warnings.push(format!(
                "trunkLine 的 minEdgeId/maxEdgeId 未自动调整（新增路段 {}），请按需手动更新",
                input.road_no
            ));
        }
        *self = next;
        Ok(report)
    }

    /// 删除路段；`BlockOnDependents` 默认要求所有引用面为空，`Cascade` 只级联可安全删除的引用。
    ///
    /// 失败时文档、视图与 `dirty` 均不变；`trunkLine` 范围只提示不改。
    pub fn remove_route(
        &mut self,
        road_no: i32,
        policy: DeletePolicy,
    ) -> Result<RouteChangeReport, String> {
        if !self.routes.iter().any(|route| route.road_no == road_no) {
            return Err(format!("路段不存在: {road_no}"));
        }
        let hard = self.route_hard_references(road_no);
        let mut refs = self.route_cascade_reference_counts(road_no);
        refs.extend(hard.iter().cloned());
        if policy == DeletePolicy::BlockOnDependents {
            if !refs.is_empty() {
                return Err(format!("路段 {road_no} 仍被引用，已拒绝删除: {}", refs.join("、")));
            }
        } else if !hard.is_empty() {
            return Err(format!(
                "路段 {road_no} 存在不可级联引用，已拒绝删除: {}",
                hard.join("、")
            ));
        }
        let mut doc = self.doc.clone();
        let mut cascaded = Vec::new();
        if policy == DeletePolicy::Cascade {
            let connectors: Vec<&RouteRefSurface> = ROUTE_REF_SURFACES
                .iter()
                .filter(|s| s.kind == RouteRefKind::Connector)
                .collect();
            let mut affected_nodes = Vec::new();
            for surface in &connectors {
                for node_id in
                    collect_connector_reference_nodes(&doc, surface.section, surface.tag, road_no)
                {
                    if !affected_nodes.contains(&node_id) {
                        affected_nodes.push(node_id);
                    }
                }
            }
            for surface in &connectors {
                let n = remove_connector_references(&mut doc, surface.section, surface.tag, road_no);
                if n > 0 {
                    cascaded.push(format!("{}: {n}", surface.tag));
                }
            }
            for surface in &connectors {
                reindex_connector_nodes(&mut doc, surface.section, surface.tag, &affected_nodes);
            }
            let (parents, statics) = remove_car_route_references(&mut doc, road_no);
            if parents > 0 {
                cascaded.push(format!("carRoute: {parents}"));
            }
            if statics > 0 {
                cascaded.push(format!("staticCarRoutes: {statics}"));
            }
            for surface in ROUTE_REF_SURFACES
                .iter()
                .filter(|s| s.kind == RouteRefKind::AttrRows && !s.hard)
            {
                let n =
                    remove_road_attr_rows(&mut doc, surface.section, surface.tag, "roadNo", road_no);
                if n > 0 {
                    cascaded.push(format!("{}: {n}", surface.tag));
                }
            }
        }
        let lanes = remove_route_and_lanes(&mut doc, road_no)?;
        let mut next = Self::from_doc(doc)?;
        next.dirty = true;
        let mut report = RouteChangeReport { cascaded, warnings: Vec::new() };
        if lanes > 0 {
            report.cascaded.push(format!("lane: {lanes}"));
        }
        if self.trunk_line.is_some() {
            report.warnings.push(format!(
                "trunkLine 的 minEdgeId/maxEdgeId 未自动调整（删除路段 {road_no}），请按需手动更新"
            ));
        }
        *self = next;
        Ok(report)
    }

    /// 节点拖拽联动：节点 `x/y` 平移 `(dx, dy)`，同 `upNodeId` 路段首点、同 `downNodeId` 路段末点跟随，
    /// 并重算这些路段 `length`；`z` 不跟随，节点必须存在于 `<nodes>`，失败原子。
    pub fn move_node_linked(
        &mut self,
        num: i32,
        dx: f64,
        dy: f64,
    ) -> Result<RouteChangeReport, String> {
        if num <= 0 {
            return Err(format!("节点 num 必须为正整数（0 是路段不衔接哨兵）: {num}"));
        }
        if !dx.is_finite() || !dy.is_finite() {
            return Err(format!("节点 {num} 拖拽位移必须为有限数: dx={dx}, dy={dy}"));
        }
        let node = self
            .nodes
            .iter()
            .find(|node| node.num == num)
            .ok_or_else(|| format!("节点不存在: {num}"))?;
        if !node.x.is_finite() || !node.y.is_finite() {
            return Err(format!("节点 {num} 坐标非有限: x={}, y={}", node.x, node.y));
        }
        if dx == 0.0 && dy == 0.0 {
            return Ok(RouteChangeReport::default());
        }
        if !(node.x + dx).is_finite() || !(node.y + dy).is_finite() {
            return Err(format!("节点 {num} 平移后坐标非有限"));
        }
        let mut updates = Vec::new();
        for route in &self.routes {
            if route.up_node_id != num && route.down_node_id != num {
                continue;
            }
            if route.geom.len() < 2 {
                return Err(format!("路段 {} 几何点数不足，无法联动节点 {num}", route.road_no));
            }
            let mut geom = route.geom.clone();
            let last = geom.len() - 1;
            if route.up_node_id == num {
                geom[0].x += dx;
                geom[0].y += dy;
            }
            if route.down_node_id == num {
                geom[last].x += dx;
                geom[last].y += dy;
            }
            validate_geom_points_labeled(&geom, &format!("路段 {} 联动节点 {num} 后 geom", route.road_no))?;
            let length = geom_length(&geom);
            if !length.is_finite() || length <= 0.0 {
                return Err(format!("路段 {} 联动节点 {num} 后 length 退化: {length}", route.road_no));
            }
            updates.push((route.road_no, geom, length));
        }
        let mut doc = self.doc.clone();
        let node_element = find_node_element_mut(&mut doc, num)
            .ok_or_else(|| format!("文档中找不到节点 <node num=\"{num}\">"))?;
        node_element.set_attr("x", format!("{:?}", node.x + dx));
        node_element.set_attr("y", format!("{:?}", node.y + dy));
        for (road_no, geom, length) in updates {
            let route = find_route_element_mut(&mut doc, road_no)
                .ok_or_else(|| format!("文档中找不到 <route roadNo=\"{road_no}\">"))?;
            route.set_attr("geom", format_geom(&geom));
            route.set_attr("length", format!("{length:?}"));
        }
        let mut next = Self::from_doc(doc)?;
        next.dirty = true;
        *self = next;
        Ok(RouteChangeReport::default())
    }

    fn route_cascade_reference_counts(&self, road_no: i32) -> Vec<String> {
        self.route_reference_labels(road_no, false)
    }

    fn route_hard_references(&self, road_no: i32) -> Vec<String> {
        self.route_reference_labels(road_no, true)
    }

    /// 路段引用面的统一计数（`hard` 选硬引用或可级联引用）。
    ///
    /// 顺序 = [`ROUTE_REF_SURFACES`] 声明顺序，即删除拒绝与级联报告里的文案顺序；
    /// `carRoutes` 一族同时产出父级与 `staticCarRoutes` 两个标签。
    fn route_reference_labels(&self, road_no: i32, hard: bool) -> Vec<String> {
        let mut refs = Vec::new();
        for surface in ROUTE_REF_SURFACES.iter().filter(|s| s.hard == hard) {
            let (primary, secondary) = self.count_route_reference(surface, road_no);
            if primary > 0 {
                refs.push(format!("{}: {primary}", surface.tag));
            }
            if secondary > 0 {
                refs.push(format!("staticCarRoutes: {secondary}"));
            }
        }
        refs
    }

    /// 一个引用面的计数：`(本级, staticCarRoutes 附属)`。
    fn count_route_reference(&self, surface: &RouteRefSurface, road_no: i32) -> (usize, usize) {
        match surface.kind {
            RouteRefKind::Connector => (
                count_connector_references(&self.doc, surface.section, surface.tag, road_no),
                0,
            ),
            RouteRefKind::CarRoutes => count_car_route_references(&self.doc, road_no),
            RouteRefKind::AttrRows => {
                let count = match surface.outer {
                    Some(outer) => count_nested_road_attr_rows(
                        &self.doc,
                        outer,
                        surface.section,
                        surface.tag,
                        "roadNo",
                        road_no,
                    ),
                    None => {
                        count_road_attr_rows(&self.doc, surface.section, surface.tag, "roadNo", road_no)
                    }
                };
                (count, 0)
            }
        }
    }

    /// 更新一条车道的标量字段；失败时文档与视图均不变。
    pub fn update_lane(
        &mut self,
        road_no: i32,
        lane_no: i32,
        update: LaneUpdate,
    ) -> Result<(), String> {
        if let Some(speed) = update.speed {
            if !is_finite_non_negative(speed) {
                return Err(format!(
                    "车道 {road_no}/{lane_no} speed 必须为有限非负数: {speed}"
                ));
            }
        }
        if let Some(width) = update.width {
            validate_positive_finite(width, &format!("车道 {road_no}/{lane_no} width"))?;
        }
        if let Some(node_id) = update.node_id {
            if node_id < 0 {
                return Err(format!(
                    "车道 {road_no}/{lane_no} nodeId 不能为负: {node_id}"
                ));
            }
        }
        for (label, value) in [
            ("allow", &update.allow),
            ("disallow", &update.disallow),
            ("changeLeft", &update.change_left),
            ("changeRight", &update.change_right),
            ("inputLeftLine", &update.input_left_line),
            ("inputRightLine", &update.input_right_line),
            ("direction", &update.direction),
            ("laFunction", &update.la_function),
        ] {
            if let Some(value) = value {
                validate_xml_text(value, &format!("车道 {road_no}/{lane_no} {label}"))?;
            }
        }
        let index = self
            .lanes
            .iter()
            .position(|lane| lane.road_no == road_no && lane.lane_no == lane_no)
            .ok_or_else(|| format!("车道不存在: {road_no}/{lane_no}"))?;
        let synced_route_width = match update.width {
            Some(width) => {
                let sum: f64 = self
                    .lanes
                    .iter()
                    .filter(|lane| lane.road_no == road_no)
                    .map(|lane| {
                        if lane.lane_no == lane_no {
                            width
                        } else {
                            lane.width
                        }
                    })
                    .sum();
                validate_positive_finite(sum, &format!("路段 {road_no} 宽度和"))?;
                if !self.routes.iter().any(|route| route.road_no == road_no) {
                    return Err(format!("路段不存在: {road_no}"));
                }
                Some(sum)
            }
            None => None,
        };
        let element = find_lane_element_mut(&mut self.doc, road_no, lane_no).ok_or_else(|| {
            format!("文档中找不到 <lane roadsegId=\"{road_no}\" laneNo=\"{lane_no}\">")
        })?;
        if let Some(speed) = update.speed {
            element.set_attr("speed", speed.to_string());
        }
        if let Some(width) = update.width {
            element.set_attr("width", width.to_string());
        }
        if let Some(acceleration) = update.acceleration {
            element.set_attr("acceleration", acceleration.to_string());
        }
        if let Some(allow) = &update.allow {
            element.set_attr("allow", allow.clone());
        }
        if let Some(disallow) = &update.disallow {
            element.set_attr("disallow", disallow.clone());
        }
        if let Some(change_left) = &update.change_left {
            element.set_attr("changeLeft", change_left.clone());
        }
        if let Some(change_right) = &update.change_right {
            element.set_attr("changeRight", change_right.clone());
        }
        if let Some(node_id) = update.node_id {
            element.set_attr("nodeId", node_id.to_string());
        }
        if let Some(input_left_line) = &update.input_left_line {
            element.set_attr("inputLeftLine", input_left_line.clone());
        }
        if let Some(input_right_line) = &update.input_right_line {
            element.set_attr("inputRightLine", input_right_line.clone());
        }
        if let Some(direction) = &update.direction {
            element.set_attr("direction", direction.clone());
        }
        if let Some(la_function) = &update.la_function {
            element.set_attr("laFunction", la_function.clone());
        }
        let lane = &mut self.lanes[index];
        if let Some(speed) = update.speed {
            lane.speed = speed;
        }
        if let Some(width) = update.width {
            lane.width = width;
        }
        if let Some(acceleration) = update.acceleration {
            lane.acceleration = acceleration;
        }
        if let Some(allow) = update.allow {
            lane.allow = allow;
        }
        if let Some(disallow) = update.disallow {
            lane.disallow = disallow;
        }
        if let Some(change_left) = update.change_left {
            lane.change_left = change_left;
        }
        if let Some(change_right) = update.change_right {
            lane.change_right = change_right;
        }
        if let Some(node_id) = update.node_id {
            lane.node_id = node_id;
        }
        if let Some(input_left_line) = update.input_left_line {
            lane.input_left_line = input_left_line;
        }
        if let Some(input_right_line) = update.input_right_line {
            lane.input_right_line = input_right_line;
        }
        if let Some(direction) = update.direction {
            lane.direction = direction;
        }
        if let Some(la_function) = update.la_function {
            lane.la_function = la_function;
        }
        if let Some(width) = synced_route_width {
            if let Some(element) = find_route_element_mut(&mut self.doc, road_no) {
                element.set_attr("width", width.to_string());
            }
            if let Some(route) = self.routes.iter_mut().find(|route| route.road_no == road_no) {
                route.width = width;
            }
        }
        self.dirty = true;
        Ok(())
    }

    /// 设置路段车道数（外侧增减）：先在文档副本上构造，拓扑引用校验与回读全部通过后才替换。
    /// 只允许删除尾部车道；仍被任意 connector/rdConnector/rampConnector 引用时拒绝且无副作用。
    pub fn set_lane_num(&mut self, road_no: i32, new_lane_num: i32) -> Result<(), String> {
        let current = self
            .lanes
            .iter()
            .filter(|lane| lane.road_no == road_no)
            .count() as i32;
        if current == new_lane_num {
            return Ok(());
        }
        let mode = if new_lane_num > current {
            LaneChangeMode::OuterIncrease
        } else {
            LaneChangeMode::OuterDecrease
        };
        self.apply_lane_change(road_no, new_lane_num, mode, LaneConnectorPolicy::BlockAny)
            .map(|_| ())
    }

    /// 统一的车道数变更引擎：外侧/内侧 × 增/减 共用同一套校验、文档构建、宽度和与提交路径。
    ///
    /// `policy` 只约束普通连接器：
    /// - [`LaneConnectorPolicy::BlockAny`]：任何 connector/rd/ramp 引用被裁车道都拒绝（严格外侧）；
    /// - [`LaneConnectorPolicy::DropOrdinary`]：删除引用被裁车道的普通连接器并重排 `linkIndex`，
    ///   外侧只阻断 rd/ramp 对被裁车道的引用，内侧仍按既有偏离阻断该路段上的任意 rd/ramp 引用。
    ///
    /// 内侧语义（保留在统一引擎中，便于与外侧共用同一提交路径）：增时既有车道号与同路普通
    /// 连接器车道号整体 `+delta`；减时先删 `laneNo 1..=-delta` 及引用它们的普通连接器，再整体平移。
    /// 两处对源码事实的明确偏离：① 该路段存在 rd/ramp 引用时内侧调整直接拒绝（不静默留下错位拓扑）；
    /// ② 原版 `innerDecrease` 取 `removes.get(i)` 的 `toLane` 有越界/错值风险，本实现用连接器自己的 `toLane`。
    fn apply_lane_change(
        &mut self,
        road_no: i32,
        new_lane_num: i32,
        mode: LaneChangeMode,
        policy: LaneConnectorPolicy,
    ) -> Result<Vec<ConnectorKey>, String> {
        if new_lane_num < 1 {
            return Err(format!("路段 {road_no} laneNum 必须 >= 1: {new_lane_num}"));
        }
        let route = self
            .routes
            .iter()
            .find(|route| route.road_no == road_no)
            .cloned()
            .ok_or_else(|| format!("路段不存在: {road_no}"))?;
        let mut lane_numbers: Vec<i32> = self
            .lanes
            .iter()
            .filter(|lane| lane.road_no == road_no)
            .map(|lane| lane.lane_no)
            .collect();
        lane_numbers.sort_unstable();
        let expected: Vec<i32> = (1..=lane_numbers.len() as i32).collect();
        if lane_numbers != expected {
            return Err(format!(
                "路段 {road_no} 现有 laneNo 必须从 1 连续，实际为 {lane_numbers:?}"
            ));
        }
        let current = lane_numbers.len() as i32;
        let delta = new_lane_num - current;
        if delta == 0 {
            return Ok(Vec::new());
        }
        let inner = matches!(
            mode,
            LaneChangeMode::InnerIncrease | LaneChangeMode::InnerDecrease
        );
        let increase = matches!(
            mode,
            LaneChangeMode::OuterIncrease | LaneChangeMode::InnerIncrease
        );
        if increase != (delta > 0) {
            return Err(format!(
                "路段 {road_no} {}调整方向与目标车道数不匹配: {current} -> {new_lane_num}",
                if inner { "内侧" } else { "外侧" }
            ));
        }
        let removed: Vec<i32> = match (inner, delta) {
            (false, d) if d < 0 => ((new_lane_num + 1)..=current).rev().collect(),
            (true, d) if d < 0 => (1..=(-d)).collect(),
            _ => Vec::new(),
        };
        if inner {
            // 偏离源码事实的既有保护：内侧调整会平移该路段全部车道号，rd/ramp 引用同样会错位。
            for (section, tag) in [
                ("rdConnectors", "rdConnector"),
                ("rampConnectors", "rampConnector"),
            ] {
                let touches = self
                    .doc
                    .section(section)
                    .map(|sec| {
                        sec.children.iter().any(|node| match node {
                            XmlNode::Element(element) if element.name == tag => {
                                element.attr("fromEdge").and_then(|v| v.parse::<i32>().ok())
                                    == Some(road_no)
                                    || element
                                        .attr("toEdge")
                                        .and_then(|v| v.parse::<i32>().ok())
                                        == Some(road_no)
                            }
                            _ => false,
                        })
                    })
                    .unwrap_or(false);
                if touches {
                    return Err(format!(
                        "路段 {road_no} 存在 {tag} 引用，内侧调整会留下错位拓扑，已拒绝"
                    ));
                }
            }
        } else if !removed.is_empty() {
            let sections: &[(&str, &str)] = match policy {
                LaneConnectorPolicy::BlockAny => &[
                    ("connectors", "connector"),
                    ("rdConnectors", "rdConnector"),
                    ("rampConnectors", "rampConnector"),
                ],
                LaneConnectorPolicy::DropOrdinary => &[
                    ("rdConnectors", "rdConnector"),
                    ("rampConnectors", "rampConnector"),
                ],
            };
            for (section, tag) in sections {
                if let Some(referenced) =
                    connector_referencing_lanes(&self.doc, section, tag, road_no, &removed)
                {
                    return Err(format!(
                        "路段 {road_no} 无法裁减：{tag} 仍引用车道 {referenced}"
                    ));
                }
            }
        }
        let doomed: Vec<ConnectorKey> = if policy == LaneConnectorPolicy::DropOrdinary {
            self.connectors
                .iter()
                .filter(|conn| {
                    (conn.from_edge == road_no && removed.contains(&conn.from_lane))
                        || (conn.to_edge == road_no && removed.contains(&conn.to_lane))
                })
                .map(conn_key)
                .collect()
        } else {
            Vec::new()
        };
        let up_node = route.up_node_id.to_string();
        let down_node = route.down_node_id.to_string();
        let first_direction = self
            .doc
            .section("lanes")
            .and_then(|section| {
                section.children.iter().find_map(|node| match node {
                    XmlNode::Element(element)
                        if element.name == "lane"
                            && element.attr("roadsegId") == Some(road_no.to_string().as_str()) =>
                    {
                        Some(element.attr("direction").unwrap_or("").to_string())
                    }
                    _ => None,
                })
            })
            .unwrap_or_default();
        let mut new_width: f64 = self
            .lanes
            .iter()
            .filter(|lane| lane.road_no == road_no && !removed.contains(&lane.lane_no))
            .map(|lane| lane.width)
            .sum();
        if delta > 0 {
            new_width += 3.5 * delta as f64;
        }
        validate_positive_finite(new_width, &format!("路段 {road_no} 宽度和"))?;
        let backup = inner.then(|| {
            (
                self.doc.clone(),
                self.routes.clone(),
                self.lanes.clone(),
                self.connectors.clone(),
                self.dirty,
            )
        });
        let mut doc = self.doc.clone();
        {
            let section = doc
                .section_mut("lanes")
                .ok_or_else(|| "文档中缺少 <lanes> 段".to_string())?;
            let road = road_no.to_string();
            if !removed.is_empty() {
                section.children.retain(|node| match node {
                    XmlNode::Element(element)
                        if element.name == "lane" && element.attr("roadsegId") == Some(road.as_str()) =>
                    {
                        !element
                            .attr("laneNo")
                            .and_then(|value| value.parse::<i32>().ok())
                            .is_some_and(|lane_no| removed.contains(&lane_no))
                    }
                    _ => true,
                });
            }
            if inner && delta != 0 {
                for node in section.children.iter_mut() {
                    let XmlNode::Element(element) = node else {
                        continue;
                    };
                    if element.name != "lane" || element.attr("roadsegId") != Some(road.as_str()) {
                        continue;
                    }
                    if let Some(lane_no) =
                        element.attr("laneNo").and_then(|v| v.parse::<i32>().ok())
                    {
                        element.set_attr("laneNo", (lane_no + delta).to_string());
                    }
                }
            }
            if delta > 0 {
                if inner {
                    let insertion = section
                        .children
                        .iter()
                        .position(|node| {
                            matches!(node, XmlNode::Element(element) if element.name == "lane" && element.attr("roadsegId") == Some(road.as_str()))
                        })
                        .unwrap_or(section.children.len());
                    for lane_no in 1..=delta {
                        let lane =
                            new_lane_element(road_no, lane_no, &up_node, &down_node, &first_direction);
                        section.children.insert(
                            insertion + (lane_no - 1) as usize,
                            XmlNode::Element(lane),
                        );
                    }
                } else {
                    let last = section.children.iter().rposition(|node| {
                        matches!(node, XmlNode::Element(element) if element.name == "lane" && element.attr("roadsegId") == Some(road.as_str()))
                    });
                    let insertion = last.map(|index| index + 1).unwrap_or(section.children.len());
                    for lane_no in (current + 1)..=new_lane_num {
                        let lane =
                            new_lane_element(road_no, lane_no, &up_node, &down_node, &first_direction);
                        section.children.insert(
                            insertion + (lane_no - current - 1) as usize,
                            XmlNode::Element(lane),
                        );
                    }
                }
            }
        }
        if policy == LaneConnectorPolicy::DropOrdinary {
            if let Some(section) = doc.section_mut("connectors") {
                let mut affected_nodes: Vec<i32> = Vec::new();
                section.children.retain(|node| match node {
                    XmlNode::Element(element) if element.name == "connector" => {
                        let from_edge = element.attr("fromEdge").and_then(|v| v.parse::<i32>().ok());
                        let to_edge = element.attr("toEdge").and_then(|v| v.parse::<i32>().ok());
                        let from_lane = element.attr("fromLane").and_then(|v| v.parse::<i32>().ok());
                        let to_lane = element.attr("toLane").and_then(|v| v.parse::<i32>().ok());
                        let hit = (from_edge == Some(road_no)
                            && from_lane.is_some_and(|l| removed.contains(&l)))
                            || (to_edge == Some(road_no)
                                && to_lane.is_some_and(|l| removed.contains(&l)));
                        if hit {
                            if let Some(node_id) =
                                element.attr("nodeId").and_then(|v| v.parse::<i32>().ok())
                            {
                                if !affected_nodes.contains(&node_id) {
                                    affected_nodes.push(node_id);
                                }
                            }
                        }
                        !hit
                    }
                    _ => true,
                });
                if inner && delta != 0 {
                    for node in section.children.iter_mut() {
                        let XmlNode::Element(element) = node else {
                            continue;
                        };
                        if element.name != "connector" {
                            continue;
                        }
                        if element.attr("fromEdge").and_then(|v| v.parse::<i32>().ok())
                            == Some(road_no)
                        {
                            if let Some(lane) =
                                element.attr("fromLane").and_then(|v| v.parse::<i32>().ok())
                            {
                                element.set_attr("fromLane", (lane + delta).to_string());
                            }
                        }
                        if element.attr("toEdge").and_then(|v| v.parse::<i32>().ok())
                            == Some(road_no)
                        {
                            if let Some(lane) =
                                element.attr("toLane").and_then(|v| v.parse::<i32>().ok())
                            {
                                element.set_attr("toLane", (lane + delta).to_string());
                            }
                        }
                    }
                }
                if !affected_nodes.is_empty() {
                    let mut counts: Vec<(i32, i32)> = Vec::new();
                    for node in section.children.iter_mut() {
                        let XmlNode::Element(element) = node else {
                            continue;
                        };
                        if element.name != "connector" {
                            continue;
                        }
                        let Some(node_id) =
                            element.attr("nodeId").and_then(|v| v.parse::<i32>().ok())
                        else {
                            continue;
                        };
                        if !affected_nodes.contains(&node_id) {
                            continue;
                        }
                        let count = match counts.iter_mut().find(|(id, _)| *id == node_id) {
                            Some((_, count)) => count,
                            None => {
                                counts.push((node_id, 0));
                                &mut counts.last_mut().expect("just pushed").1
                            }
                        };
                        *count += 1;
                        element.set_attr("linkIndex", count.to_string());
                    }
                }
            }
        }
        let route_element = find_route_element_mut(&mut doc, road_no)
            .ok_or_else(|| format!("文档中找不到 <route roadNo=\"{road_no}\">"))?;
        route_element.set_attr("laneNum", new_lane_num.to_string());
        route_element.set_attr("width", new_width.to_string());
        let routes = read_routes(&doc)?;
        let lanes = read_lanes(&doc)?;
        let connectors = read_connectors(&doc)?;
        self.doc = doc;
        self.routes = routes;
        self.lanes = lanes;
        self.connectors = connectors;
        self.dirty = true;
        if inner {
            // 车道号平移后普通连接器 shape/length 随之变化：整表重建，失败回滚到变更前。
            if let Err(err) = self.rebuild_connectors() {
                if let Some(backup) = backup {
                    self.restore_backup(backup);
                }
                return Err(err);
            }
        }
        Ok(doomed)
    }

    /// 更新一个节点的 `x/y/z` 三个属性（只改这三个属性，其余属性与顺序不动）。
    ///
    /// 语义边界：节点坐标是元数据（见 [`NodeEdit`]），本方法不改路段几何、不重算连接器。
    pub fn update_node_coords(&mut self, num: i32, x: f64, y: f64, z: f64) -> Result<(), String> {
        for (label, value) in [("x", x), ("y", y), ("z", z)] {
            if !value.is_finite() {
                return Err(format!("节点 {num} 坐标 {label} 必须为有限数: {value}"));
            }
        }
        let index = self
            .nodes
            .iter()
            .position(|node| node.num == num)
            .ok_or_else(|| format!("节点不存在: {num}"))?;
        let element = find_node_element_mut(&mut self.doc, num)
            .ok_or_else(|| format!("文档中找不到 <node num=\"{num}\">"))?;
        element.set_attr("x", x.to_string());
        element.set_attr("y", y.to_string());
        element.set_attr("z", z.to_string());
        let node = &mut self.nodes[index];
        node.x = x;
        node.y = y;
        node.z = z;
        self.dirty = true;
        Ok(())
    }

    /// 计算一条连接器的 `(shape, length)`，不修改任何状态。
    ///
    /// 校验：两端路段与车道存在、`from_edge != to_edge`、两路段由同一节点衔接
    /// （`fromRoute.downNodeId == toRoute.upNodeId && != 0`，与原版 `NodeEditController` 一致）。
    pub fn connector_shape_length(
        &self,
        from_edge: i32,
        from_lane: i32,
        to_edge: i32,
        to_lane: i32,
    ) -> Result<(String, f64), String> {
        let (from_quad, _) = self.lane_quad_for(from_edge, from_lane)?;
        let (to_quad, _) = self.lane_quad_for(to_edge, to_lane)?;
        if from_edge == to_edge {
            return Err(format!("连接器不能自连同一路段: {from_edge}"));
        }
        let from_route = self
            .routes
            .iter()
            .find(|route| route.road_no == from_edge)
            .ok_or_else(|| format!("路段不存在: {from_edge}"))?;
        let to_route = self
            .routes
            .iter()
            .find(|route| route.road_no == to_edge)
            .ok_or_else(|| format!("路段不存在: {to_edge}"))?;
        if from_route.down_node_id == 0 || from_route.down_node_id != to_route.up_node_id {
            return Err(format!(
                "路段 {from_edge} 与 {to_edge} 未由同一节点衔接（downNodeId={} upNodeId={}）",
                from_route.down_node_id, to_route.up_node_id
            ));
        }
        let shape = connector_geom::shape_points(&from_quad, &to_quad);
        let (_, length) = connector_geom::path_length(&from_quad, &to_quad)
            .ok_or_else(|| "连接器几何退化，无法计算 shape/length".to_string())?;
        Ok((connector_geom::shape_to_string(&shape), length))
    }

    /// 某路段某车道的 4 点序列与累计宽度比。
    fn lane_quad_for(
        &self,
        road_no: i32,
        lane_no: i32,
    ) -> Result<(connector_geom::LaneQuad, f64), String> {
        let route = self
            .routes
            .iter()
            .find(|route| route.road_no == road_no)
            .ok_or_else(|| format!("路段不存在: {road_no}"))?;
        if route.geom.len() < 2 {
            return Err(format!("路段 {road_no} 缺少几何（geom 至少 2 点）"));
        }
        if !(route.width.is_finite() && route.width > 0.0) {
            return Err(format!("路段 {road_no} width 必须为正数: {}", route.width));
        }
        let mut widths: Vec<(i32, f64)> = self
            .lanes
            .iter()
            .filter(|lane| lane.road_no == road_no)
            .map(|lane| (lane.lane_no, lane.width))
            .collect();
        widths.sort_by_key(|(no, _)| *no);
        let mut cumulative = 0.0;
        let mut ratio_cur = None;
        let mut ratio_prev = None;
        for (index, (no, width)) in widths.iter().enumerate() {
            let before = cumulative;
            cumulative += width;
            if *no == lane_no {
                ratio_cur = Some(cumulative / route.width);
                ratio_prev = (index > 0).then_some(before / route.width);
                break;
            }
        }
        let ratio_cur = ratio_cur.ok_or_else(|| format!("路段 {road_no} 没有车道 {lane_no}"))?;
        let corners = connector_geom::corner_points(&route.geom, route.width)
            .ok_or_else(|| format!("路段 {road_no} 几何退化，无法求边界点"))?;
        let quad = connector_geom::lane_quad(&corners, ratio_cur, ratio_prev)
            .ok_or_else(|| format!("路段 {road_no} 车道 {lane_no} 比例非法"))?;
        Ok((quad, ratio_cur))
    }

    /// 新增一条普通 `<connector>`：形状/长度由几何重算，`linkIndex` 取同节点最大 +1。
    pub fn add_connector(
        &mut self,
        from_edge: i32,
        from_lane: i32,
        to_edge: i32,
        to_lane: i32,
    ) -> Result<(), String> {
        let (shape, length) =
            self.connector_shape_length(from_edge, from_lane, to_edge, to_lane)?;
        let node_id = self
            .routes
            .iter()
            .find(|route| route.road_no == from_edge)
            .map(|route| route.down_node_id)
            .ok_or_else(|| format!("路段不存在: {from_edge}"))?;
        let key = ConnectorKey {
            node_id,
            from_edge,
            from_lane,
            to_edge,
            to_lane,
        };
        if self.connectors.iter().any(|conn| conn_key(conn) == key) {
            return Err(format!(
                "连接器已存在: {from_edge}:{from_lane} → {to_edge}:{to_lane}"
            ));
        }
        let link_index = self
            .connectors
            .iter()
            .filter(|conn| conn.node_id == node_id)
            .map(|conn| conn.link_index)
            .max()
            .unwrap_or(0)
            + 1;
        let mut element = XmlElement::new("connector");
        for (name, value) in [
            ("nodeId", node_id.to_string()),
            ("num", "0".to_string()),
            ("contpos", "0.0".to_string()),
            ("fromEdge", from_edge.to_string()),
            ("fromLane", from_lane.to_string()),
            ("indirect", "false".to_string()),
            ("keepClear", "false".to_string()),
            ("length", length.to_string()),
            ("isLeft", "false".to_string()),
            ("leftlength", "0.0".to_string()),
            ("pass", "false".to_string()),
            ("speed", "30.0".to_string()),
            ("toEdge", to_edge.to_string()),
            ("toLane", to_lane.to_string()),
            ("uncontrolled", "false".to_string()),
            ("visibility", "0.0".to_string()),
            ("linkIndex", link_index.to_string()),
            ("shape", shape.clone()),
        ] {
            element.set_attr(name, value);
        }
        for name in ["allow", "changeLeft", "changeRight", "disallow", "type"] {
            element.set_attr(name, "");
        }
        self.connector_section_mut()?
            .children
            .push(XmlNode::Element(element));
        self.connectors.push(ConnectorEdit {
            node_id,
            from_edge,
            from_lane,
            to_edge,
            to_lane,
            link_index,
            speed: 30.0,
            length,
            shape,
        });
        self.dirty = true;
        Ok(())
    }

    /// 一键为节点生成缺失的普通连接器：入路段全部车道 → 出路段全部车道。
    ///
    /// 有序、原子：先克隆模型试算，任一公式失败则原模型不变；已存在的连接器跳过。
    /// 不生成自连（同一路段）；`rdConnector`/`rampConnector` 不参与。返回新增条数。
    pub fn generate_node_connectors(&mut self, node_id: i32) -> Result<usize, String> {
        if node_id <= 0 {
            return Err(format!("节点号必须为正整数: {node_id}"));
        }
        let incoming: Vec<i32> = self
            .routes
            .iter()
            .filter(|route| route.down_node_id == node_id)
            .map(|route| route.road_no)
            .collect();
        let outgoing: Vec<i32> = self
            .routes
            .iter()
            .filter(|route| route.up_node_id == node_id)
            .map(|route| route.road_no)
            .collect();
        if incoming.is_empty() || outgoing.is_empty() {
            return Err(format!(
                "节点 {node_id} 缺少入路段或出路段（入={} 出={}）",
                incoming.len(),
                outgoing.len()
            ));
        }
        let mut candidates: Vec<(i32, i32, i32, i32)> = Vec::new();
        for &from_edge in &incoming {
            let mut from_lanes: Vec<i32> = self
                .lanes
                .iter()
                .filter(|lane| lane.road_no == from_edge)
                .map(|lane| lane.lane_no)
                .collect();
            from_lanes.sort_unstable();
            from_lanes.dedup();
            for &from_lane in &from_lanes {
                for &to_edge in &outgoing {
                    if to_edge == from_edge {
                        continue;
                    }
                    let mut to_lanes: Vec<i32> = self
                        .lanes
                        .iter()
                        .filter(|lane| lane.road_no == to_edge)
                        .map(|lane| lane.lane_no)
                        .collect();
                    to_lanes.sort_unstable();
                    to_lanes.dedup();
                    for &to_lane in &to_lanes {
                        candidates.push((from_edge, from_lane, to_edge, to_lane));
                    }
                }
            }
        }
        candidates.sort_unstable();
        candidates.dedup();
        let mut trial = self.clone();
        let mut added = 0usize;
        for (from_edge, from_lane, to_edge, to_lane) in candidates {
            let exists = trial.connectors.iter().any(|conn| {
                conn.node_id == node_id
                    && conn.from_edge == from_edge
                    && conn.from_lane == from_lane
                    && conn.to_edge == to_edge
                    && conn.to_lane == to_lane
            });
            if exists {
                continue;
            }
            trial.add_connector(from_edge, from_lane, to_edge, to_lane)?;
            added += 1;
        }
        if added > 0 {
            *self = trial;
        }
        Ok(added)
    }

    /// 删除一条普通 `<connector>`，并把同节点剩余连接器的 `linkIndex` 重排为 `1..n`。
    pub fn remove_connector(&mut self, key: ConnectorKey) -> Result<(), String> {
        let index = self
            .connectors
            .iter()
            .position(|conn| conn_key(conn) == key)
            .ok_or_else(|| {
                format!(
                    "连接器不存在: {}:{} → {}:{}",
                    key.from_edge, key.from_lane, key.to_edge, key.to_lane
                )
            })?;
        let mut doc = self.doc.clone();
        let section = doc
            .section_mut("connectors")
            .ok_or_else(|| "文档中缺少 <connectors> 段".to_string())?;
        let mut seen = 0usize;
        let mut target = None;
        for (pos, node) in section.children.iter().enumerate() {
            let XmlNode::Element(element) = node else {
                continue;
            };
            if element.name != "connector" {
                continue;
            }
            if seen == index {
                target = Some(pos);
                break;
            }
            seen += 1;
        }
        let pos = target.ok_or_else(|| "文档中找不到目标 <connector>".to_string())?;
        section.children.remove(pos);
        // 同节点普通连接器按文档顺序重排 linkIndex。
        let mut order = 0;
        for node in section.children.iter_mut() {
            let XmlNode::Element(element) = node else {
                continue;
            };
            if element.name != "connector" {
                continue;
            }
            if element.attr("nodeId").and_then(|v| v.parse::<i32>().ok()) == Some(key.node_id) {
                order += 1;
                element.set_attr("linkIndex", order.to_string());
            }
        }
        self.connectors = read_connectors(&doc)?;
        self.doc = doc;
        self.dirty = true;
        Ok(())
    }

    /// 重算全部普通连接器的 `shape` / `length`（先在内存算完全部，任一条失败则整体不落地）。
    pub fn rebuild_connectors(&mut self) -> Result<(), String> {
        let mut computed = Vec::with_capacity(self.connectors.len());
        for conn in &self.connectors {
            let (shape, length) = self.connector_shape_length(
                conn.from_edge,
                conn.from_lane,
                conn.to_edge,
                conn.to_lane,
            )?;
            computed.push((shape, length));
        }
        let mut doc = self.doc.clone();
        if let Some(section) = doc.section_mut("connectors") {
            let mut index = 0usize;
            for node in section.children.iter_mut() {
                let XmlNode::Element(element) = node else {
                    continue;
                };
                if element.name != "connector" {
                    continue;
                }
                let (shape, length) = &computed[index];
                element.set_attr("shape", shape.clone());
                element.set_attr("length", length.to_string());
                index += 1;
            }
        }
        for (conn, (shape, length)) in self.connectors.iter_mut().zip(computed) {
            conn.shape = shape;
            conn.length = length;
        }
        self.doc = doc;
        self.dirty = true;
        Ok(())
    }

    /// 外侧调整车道数，并删除引用被裁车道的**普通**连接器（`<rdConnector>`/`<rampConnector>`
    /// 引用时仍阻断）。返回被删除的连接器键；失败时文档与视图逐字节不变。
    pub fn set_lane_num_dropping_connectors(
        &mut self,
        road_no: i32,
        new_lane_num: i32,
    ) -> Result<Vec<ConnectorKey>, String> {
        let current = self
            .lanes
            .iter()
            .filter(|lane| lane.road_no == road_no)
            .count() as i32;
        if new_lane_num >= current || new_lane_num < 1 {
            // 追加或非法数量：交给 set_lane_num 给出统一错误/成功语义。
            self.set_lane_num(road_no, new_lane_num)?;
            return Ok(Vec::new());
        }
        self.apply_lane_change(
            road_no,
            new_lane_num,
            LaneChangeMode::OuterDecrease,
            LaneConnectorPolicy::DropOrdinary,
        )
    }

    fn restore_backup(
        &mut self,
        backup: (
            NetworkDoc,
            Vec<RouteEdit>,
            Vec<LaneEdit>,
            Vec<ConnectorEdit>,
            bool,
        ),
    ) {
        self.doc = backup.0;
        self.routes = backup.1;
        self.lanes = backup.2;
        self.connectors = backup.3;
        self.dirty = backup.4;
    }

    /// 按模式调整路段车道数（原版四个复选框的等价入口）。
    ///
    /// 外侧两模式走 [`Self::set_lane_num_dropping_connectors`]（保留其按目标数确定方向的历史
    /// 语义）；内侧两模式同样走统一引擎 [`Self::apply_lane_change`]，但保留「存在 rd/ramp 引用
    /// 即拒绝」的保护。返回值是被删除的普通连接器键（增车道为空）。
    pub fn set_lane_num_mode(
        &mut self,
        road_no: i32,
        new_lane_num: i32,
        mode: LaneChangeMode,
    ) -> Result<Vec<ConnectorKey>, String> {
        match mode {
            LaneChangeMode::OuterIncrease | LaneChangeMode::OuterDecrease => {
                self.set_lane_num_dropping_connectors(road_no, new_lane_num)
            }
            LaneChangeMode::InnerIncrease | LaneChangeMode::InnerDecrease => self
                .apply_lane_change(
                    road_no,
                    new_lane_num,
                    mode,
                    LaneConnectorPolicy::DropOrdinary,
                ),
        }
    }

    /// 保存前校验：普通连接器的两端路段与车道号必须存在且不超过各自 `laneNum`。
    pub fn validate_connector_refs(&self) -> Result<(), String> {
        for conn in &self.connectors {
            for (edge, lane, side) in [
                (conn.from_edge, conn.from_lane, "from"),
                (conn.to_edge, conn.to_lane, "to"),
            ] {
                let route = self
                    .routes
                    .iter()
                    .find(|route| route.road_no == edge)
                    .ok_or_else(|| format!("连接器 {side} 引用不存在的路段 {edge}"))?;
                if lane < 1 || lane > route.lane_num {
                    return Err(format!(
                        "连接器 {side} 车道越界：路段 {edge} laneNo={lane}，laneNum={}",
                        route.lane_num
                    ));
                }
            }
        }
        Ok(())
    }

    fn connector_section_mut(&mut self) -> Result<&mut XmlElement, String> {
        if self.doc.section("connectors").is_none() {
            self.doc
                .root_mut()
                .children
                .push(XmlNode::Element(XmlElement::new("connectors")));
        }
        self.doc
            .section_mut("connectors")
            .ok_or_else(|| "无法创建 <connectors> 段".to_string())
    }

    /// 新增一条非机动车输入；校验失败不修改文档/视图。
    pub fn add_nmv_input(&mut self, input: NmvInputEdit) -> Result<(), String> {
        self.nmv_table().add(input)
    }

    /// 按索引更新一条非机动车输入；失败不修改文档/视图。
    pub fn update_nmv_input(&mut self, index: usize, input: NmvInputEdit) -> Result<(), String> {
        self.nmv_table().update(index, input)
    }

    /// 按索引删除一条非机动车输入；删除末行时移除整个 `<nonMotorizedVehicles>` 段（含未知子节点）。
    pub fn remove_nmv_input(&mut self, index: usize) -> Result<(), String> {
        self.nmv_table().remove(index)
    }

    // ---- 车辆输入 / 数据采集点 / 信号配时（三张新增编辑表） ----

    /// 新增一条车辆输入（写到 `<carInputs>` 末尾；段不存在则创建）。
    pub fn add_car_input(&mut self, input: CarInputEdit) -> Result<(), String> {
        self.car_input_table().add(input)
    }

    /// 按索引更新车辆输入（`<carInput>` 在 `<carInputs>` 内的顺序）；嵌套 `<vehicleProperties>` 保留。
    pub fn update_car_input(&mut self, index: usize, input: CarInputEdit) -> Result<(), String> {
        self.car_input_table().update(index, input)
    }

    /// 按索引删除车辆输入；删除末行时移除整个 `<carInputs>` 段（含未知子节点）。
    pub fn remove_car_input(&mut self, index: usize) -> Result<(), String> {
        self.car_input_table().remove(index)
    }

    /// 新增一个数据采集点（写到 `<dataCapturePoints>` 末尾；段不存在则创建）。
    pub fn add_capture_point(&mut self, point: CapturePointEdit) -> Result<(), String> {
        self.capture_point_table().add(point)
    }

    /// 按索引更新数据采集点。
    pub fn update_capture_point(&mut self, index: usize, point: CapturePointEdit) -> Result<(), String> {
        self.capture_point_table().update(index, point)
    }

    /// 按索引删除数据采集点；删除末行时移除整个 `<dataCapturePoints>` 段（含未知子节点）。
    pub fn remove_capture_point(&mut self, index: usize) -> Result<(), String> {
        self.capture_point_table().remove(index)
    }

    /// 新增一条信号配时（写到 `<signalTimings>` 末尾；段不存在则创建）。
    pub fn add_signal_timing(&mut self, timing: SignalTimingEdit) -> Result<(), String> {
        self.signal_timing_table().add(timing)
    }

    /// 按索引更新信号配时。
    pub fn update_signal_timing(&mut self, index: usize, timing: SignalTimingEdit) -> Result<(), String> {
        self.signal_timing_table().update(index, timing)
    }

    /// 按索引删除信号配时；删除末行时移除整个 `<signalTimings>` 段（含未知子节点）。
    pub fn remove_signal_timing(&mut self, index: usize) -> Result<(), String> {
        self.signal_timing_table().remove(index)
    }

    // ---- 车辆路径（carRoutes / staticCarRoutes） ----

    /// 新增一条车辆路径（写到 `<carRoutes>` 末尾；段不存在则创建）。
    pub fn add_car_route(&mut self, route: CarRouteEdit) -> Result<(), String> {
        self.car_route_table().add(route)?;
        self.static_car_routes.push(Vec::new());
        Ok(())
    }

    /// 按索引更新车辆路径父属性（不动其子 `<staticCarRoutes>`；父编号变化时级联更新子 `carRouteNo`）。
    pub fn update_car_route(&mut self, index: usize, route: CarRouteEdit) -> Result<(), String> {
        let Some(old_no) = self.car_routes.get(index).map(|route| route.car_route_no) else {
            return Err(format!("车辆路径索引越界: {index}"));
        };
        let new_no = route.car_route_no;
        self.car_route_table().update(index, route)?;
        if new_no != old_no {
            self.cascade_car_route_no(index, new_no);
        }
        Ok(())
    }

    /// 父编号变更后把直接子 `<staticCarRoutes>` 的 `carRouteNo` 与内存子行同步到新编号。
    fn cascade_car_route_no(&mut self, index: usize, new_no: i32) {
        if let Some(parent) = self
            .doc
            .section_mut("carRoutes")
            .and_then(|section| nth_child_element_mut(section, "carRoute", index))
        {
            for node in &mut parent.children {
                if let XmlNode::Element(child) = node {
                    if child.name == "staticCarRoutes" {
                        child.set_attr("carRouteNo", new_no.to_string());
                    }
                }
            }
        }
        if let Some(static_routes) = self.static_car_routes.get_mut(index) {
            for static_route in static_routes {
                static_route.car_route_no = new_no;
            }
        }
    }

    /// 按索引删除车辆路径（连同其子静态路径）；删空后移除空 `<carRoutes>` 段（保留段内未知子元素）。
    pub fn remove_car_route(&mut self, index: usize) -> Result<(), String> {
        self.car_route_table().remove(index)?;
        if index < self.static_car_routes.len() {
            self.static_car_routes.remove(index);
        }
        Ok(())
    }

    /// 在指定父车辆路径下新增一条静态路径（写到父元素末尾；不创建父）。
    pub fn add_static_car_route(
        &mut self,
        car_route_index: usize,
        static_route: StaticCarRouteEdit,
    ) -> Result<(), String> {
        self.static_car_route_table(car_route_index).add(static_route)
    }

    /// 更新父车辆路径下第 `static_index` 条静态路径（只改已知属性）。
    pub fn update_static_car_route(
        &mut self,
        car_route_index: usize,
        static_index: usize,
        static_route: StaticCarRouteEdit,
    ) -> Result<(), String> {
        self.static_car_route_table(car_route_index)
            .update(static_index, static_route)
    }

    /// 删除父车辆路径下第 `static_index` 条静态路径（不删除父元素）。
    pub fn remove_static_car_route(
        &mut self,
        car_route_index: usize,
        static_index: usize,
    ) -> Result<(), String> {
        self.static_car_route_table(car_route_index).remove(static_index)
    }

    /// 新增主 RSU（写到 `<rsus>` 末尾；段不存在则创建；仅当当前无主 RSU 时允许）。
    pub fn add_rsu(&mut self, rsu: RsuEdit) -> Result<(), String> {
        self.rsu_table().add(rsu)
    }

    /// 更新主 RSU（只改已知属性，未知属性/子元素原样保留）。
    pub fn update_rsu(&mut self, rsu: RsuEdit) -> Result<(), String> {
        self.rsu_table().update(rsu)
    }

    /// 删除主 RSU（`<rsus>` 下最后一条有效 `<rsu>`）；删空且无未知子节点后移除 `<rsus>` 段。
    ///
    /// 删除后按文档重读主 RSU（若前面还有有效 `<rsu>`，它会成为新的主 RSU，与 `Network` 一致）。
    pub fn remove_rsu(&mut self) -> Result<(), String> {
        self.rsu_table().remove()
    }

    /// 新增绿化带（写到 `<greenbelts>` 末尾；段不存在则创建）。
    pub fn add_greenbelt(&mut self, greenbelt: GreenbeltEdit) -> Result<(), String> {
        self.greenbelt_table().add(greenbelt)
    }

    /// 按索引更新绿化带（只改 `num`/`geom`/`greenbeltWidth`，未知属性/子元素原样保留）。
    pub fn update_greenbelt(&mut self, index: usize, greenbelt: GreenbeltEdit) -> Result<(), String> {
        self.greenbelt_table().update(index, greenbelt)
    }

    /// 按索引删除绿化带；段内无剩余 `<greenbelt>` 且无未知子节点时移除 `<greenbelts>` 段。
    pub fn remove_greenbelt(&mut self, index: usize) -> Result<(), String> {
        self.greenbelt_table().remove(index)
    }

    /// 新增断面（写到 `<transects>` 末尾；段不存在则创建）。
    pub fn add_transect(&mut self, transect: TransectEdit) -> Result<(), String> {
        self.transect_table().add(transect)
    }

    /// 按索引更新断面（只改六个已知属性，未知属性/子元素原样保留）。
    pub fn update_transect(&mut self, index: usize, transect: TransectEdit) -> Result<(), String> {
        self.transect_table().update(index, transect)
    }

    /// 按索引删除断面；段内无剩余 `<transect>` 且无未知子节点时移除 `<transects>` 段。
    pub fn remove_transect(&mut self, index: usize) -> Result<(), String> {
        self.transect_table().remove(index)
    }

    /// 新增排队计数器（写到 `<queueCounters>` 末尾；段不存在则创建）。
    pub fn add_queue_counter(&mut self, counter: QueueCounterEdit) -> Result<(), String> {
        self.queue_table().add(counter)
    }

    /// 按索引更新排队计数器（只改六个已知属性，未知属性/子元素原样保留）。
    pub fn update_queue_counter(&mut self, index: usize, counter: QueueCounterEdit) -> Result<(), String> {
        self.queue_table().update(index, counter)
    }

    /// 按索引删除排队计数器；段内无剩余 `<queueCounter>` 且无未知子节点时移除 `<queueCounters>` 段。
    pub fn remove_queue_counter(&mut self, index: usize) -> Result<(), String> {
        self.queue_table().remove(index)
    }

    /// 新增期望速度（写到 `<expectedSpeeds>` 末尾；段不存在则创建）。
    pub fn add_expected_speed(&mut self, speed: ExpectedSpeedEdit) -> Result<(), String> {
        self.expected_speed_table().add(speed)
    }

    /// 按索引更新期望速度（只改 15 个已知属性，未知属性/子元素原样保留）。
    pub fn update_expected_speed(&mut self, index: usize, speed: ExpectedSpeedEdit) -> Result<(), String> {
        self.expected_speed_table().update(index, speed)
    }

    /// 按索引删除期望速度；段内无剩余 `<expectedSpeed>` 且无未知子节点时移除 `<expectedSpeeds>` 段。
    pub fn remove_expected_speed(&mut self, index: usize) -> Result<(), String> {
        self.expected_speed_table().remove(index)
    }

    /// 新增行人区（写到 `<pedInfos>/<pedAreas>` 末尾；嵌套段不存在则创建）。
    pub fn add_ped_area(&mut self, area: PedAreaEdit) -> Result<(), String> {
        self.ped_area_table().add(area)
    }

    /// 按索引更新行人区（只改四个已知属性，未知属性/子元素原样保留）。
    pub fn update_ped_area(&mut self, index: usize, area: PedAreaEdit) -> Result<(), String> {
        self.ped_area_table().update(index, area)
    }

    /// 按索引删除行人区；被行人输入引用时拒绝（先删除/改绑引用方，`remove_guard` 在改文档前检查）。
    /// 删空子段移除 `<pedAreas>`，删空 `<pedInfos>` 移除该段（未知子节点保留）。
    pub fn remove_ped_area(&mut self, index: usize) -> Result<(), String> {
        self.ped_area_table().remove(index)
    }

    /// 新增行人输入（写到 `<pedInfos>/<pedInputs>` 末尾；嵌套段不存在则创建）。
    pub fn add_ped_input(&mut self, input: PedInputEdit) -> Result<(), String> {
        self.ped_input_table().add(input)
    }

    /// 按索引更新行人输入（只改五个已知属性，未知属性/子元素原样保留）。
    pub fn update_ped_input(&mut self, index: usize, input: PedInputEdit) -> Result<(), String> {
        self.ped_input_table().update(index, input)
    }

    /// 按索引删除行人输入；删空子段移除 `<pedInputs>`，删空 `<pedInfos>` 移除该段（未知子节点保留）。
    pub fn remove_ped_input(&mut self, index: usize) -> Result<(), String> {
        self.ped_input_table().remove(index)
    }

    /// 新增斑马线（写到 `<pedInfos>/<zebraCrossings>` 末尾；嵌套段不存在则创建）。
    pub fn add_zebra_crossing(&mut self, crossing: ZebraCrossingEdit) -> Result<(), String> {
        self.zebra_crossing_table().add(crossing)
    }

    /// 按索引更新斑马线（只改九个已知属性；空的可选字符串移除对应属性）。
    pub fn update_zebra_crossing(&mut self, index: usize, crossing: ZebraCrossingEdit) -> Result<(), String> {
        self.zebra_crossing_table().update(index, crossing)
    }

    /// 按索引删除斑马线；删空子段/空 `<pedInfos>` 按层移除（未知子节点保留）。
    pub fn remove_zebra_crossing(&mut self, index: usize) -> Result<(), String> {
        self.zebra_crossing_table().remove(index)
    }

    /// 新增干线（写到 `<root>` 直接子元素末尾；已存在主 `trunkLine` 时拒绝）。
    ///
    /// 原版 `TrunkLineService` 的 `rootEle.add(trunkEle)` 语义；成功后 `trunk_line_index` 指向新条。
    pub fn add_trunk_line(&mut self, trunk: TrunkLineEdit) -> Result<(), String> {
        self.trunk_table().add(trunk)
    }

    /// 更新干线（只改六个已知属性，未知属性/子节点原样保留；不存在时拒绝）。
    pub fn update_trunk_line(&mut self, trunk: TrunkLineEdit) -> Result<(), String> {
        self.trunk_table().update(trunk)
    }

    /// 删除主 `trunkLine`（按文档重读，前面还有则接任；删后无 `trunkLine` 返回 `None`）。
    ///
    /// 先在文档副本上删除并重读，成功后才整体替换 `self.doc`——重读失败时
    /// 文档、`trunk_line`、`trunk_line_index` 与 `dirty` 全部保持调用前状态（失败不改模型）。
    pub fn remove_trunk_line(&mut self) -> Result<(), String> {
        self.trunk_table().remove()
    }

    /// 新增无人机航线（写到 `<droneRoutes>` 末尾；段不存在则创建）。
    pub fn add_drone_route(&mut self, route: DroneRouteEdit) -> Result<(), String> {
        self.drone_table().add(route)
    }

    /// 按索引更新无人机航线（只改八个已知属性，未知属性/子元素原样保留）。
    pub fn update_drone_route(&mut self, index: usize, route: DroneRouteEdit) -> Result<(), String> {
        self.drone_table().update(index, route)
    }

    /// 按索引删除无人机航线；段内无剩余 `<droneRoute>` 且无未知子节点时移除 `<droneRoutes>` 段。
    pub fn remove_drone_route(&mut self, index: usize) -> Result<(), String> {
        self.drone_table().remove(index)
    }

    /// 原子写回文件；成功清除脏标记。写回后调用方应再用 [`validate_saved_network`] 验证可被仿真解析。
    pub fn save_to(&mut self, path: &Path) -> Result<(), String> {
        self.doc.save_to(path)?;
        self.dirty = false;
        Ok(())
    }

    /// 写回前先落隔离临时文件用主库解析器验证，验证通过才原子替换目标并清除脏标记；
    /// 验证/写回失败都不碰原目标文件，也不碰目标旁既有同名相邻文件。
    pub fn save_and_validate(&mut self, path: &Path) -> Result<(), String> {
        self.validate_connector_refs()?;
        let check_path = self.doc.save_temp_for_validation(path)?;
        let validation = load_network(&check_path);
        let _ = std::fs::remove_file(&check_path);
        validation.map_err(|err| format!("路网校验失败（未覆盖目标文件）: {err}"))?;
        self.save_to(path)
    }
}

/// 编辑器认识的顶层表段名（与各 `read_*` 的查找键一一对应）。
///
/// 不含 `trunkLine`：它是单元素表，`table_family::read_root_last` 按设计支持多条并取最后一条
/// （删除后前一条接任），多副本不构成索引错位。
const EDIT_TABLE_SECTIONS: &[&str] = &[
    "routes",
    "lanes",
    "connectors",
    "nodes",
    <NmvInputEdit as table_family::SectionRow>::SECTION,
    <CarInputEdit as table_family::SectionRow>::SECTION,
    <CapturePointEdit as table_family::SectionRow>::SECTION,
    <SignalTimingEdit as table_family::SectionRow>::SECTION,
    <CarRouteEdit as table_family::SectionRow>::SECTION,
    <RsuEdit as table_family::LastValidRow>::SECTION,
    <GreenbeltEdit as table_family::SectionRow>::SECTION,
    <TransectEdit as table_family::SectionRow>::SECTION,
    "queueCounters",
    "expectedSpeeds",
    "pedInfos",
    <DroneRouteEdit as table_family::SectionRow>::SECTION,
];

/// 已知表段在 `<root>` 下只允许一个副本。
///
/// 读侧一律按「第一个同名段」取值，写侧的索引/删除也按同一假设；出现多副本时模型与文档的
/// 索引语义会永久错位（删首段后次段成孤儿行）。真实路网全部是单副本，故把多副本判为非法并
/// 明确报错，而不是猜一种合并语义。未知段名不受影响。
///
/// 嵌套表（`<pedInfos>` 下的 `pedAreas`/`pedInputs`/`zebraCrossings`）同理：`nested_section_mut`
/// 取首个同名子段，多副本会造成同一类孤儿行，故在唯一的 `<pedInfos>` 内也做一次检测
/// （review-187 F3）。
fn reject_duplicate_sections(doc: &NetworkDoc) -> Result<(), String> {
    for name in EDIT_TABLE_SECTIONS {
        let count = doc
            .root()
            .children
            .iter()
            .filter(|node| matches!(node, XmlNode::Element(element) if element.name == *name))
            .count();
        if count > 1 {
            return Err(format!(
                "路网中存在 {count} 个 <{name}> 段；同名表段只允许一个副本（请合并后重试）"
            ));
        }
    }
    if let Some(ped_infos) = doc.section("pedInfos") {
        for name in PED_NESTED_SECTIONS {
            let count = ped_infos
                .children
                .iter()
                .filter(|node| matches!(node, XmlNode::Element(element) if element.name == *name))
                .count();
            if count > 1 {
                return Err(format!(
                    "路网 <pedInfos> 中存在 {count} 个 <{name}> 段；同名表段只允许一个副本（请合并后重试）"
                ));
            }
        }
    }
    Ok(())
}

/// `<pedInfos>` 下的嵌套表段名（从三族声明的 `SECTION` 取，与 `nested_section_mut` 的查找键一一对应）。
const PED_NESTED_SECTIONS: &[&str] = &[
    <PedAreaEdit as table_family::SectionRow>::SECTION,
    <PedInputEdit as table_family::SectionRow>::SECTION,
    <ZebraCrossingEdit as table_family::SectionRow>::SECTION,
];

fn read_routes(doc: &NetworkDoc) -> Result<Vec<RouteEdit>, String> {
    let Some(section) = doc.section("routes") else {
        return Ok(Vec::new());
    };
    let mut routes = Vec::new();
    for node in &section.children {
        let XmlNode::Element(element) = node else {
            continue;
        };
        if element.name != "route" {
            continue;
        }
        let road_no = required_i32(element, "roadNo")?;
        routes.push(RouteEdit {
            road_no,
            capacity: optional_i32(element, "capacity")?.unwrap_or(0),
            name: element.attr("name").unwrap_or_default().to_string(),
            desp: element.attr("desp").unwrap_or_default().to_string(),
            lane_num: optional_i32(element, "laneNum")?.unwrap_or(0),
            width: optional_f64(element, "width")?.unwrap_or(0.0),
            road_level: element.attr("roadLevel").unwrap_or_default().to_string(),
            type_id: optional_i32(element, "typeId")?.unwrap_or(0),
            length: optional_f64(element, "length")?.unwrap_or(0.0),
            up_node_id: optional_i32(element, "upNodeId")?.unwrap_or(0),
            down_node_id: optional_i32(element, "downNodeId")?.unwrap_or(0),
            geom: parse_geom_points(element, "geom")?,
        });
    }
    Ok(routes)
}

fn read_lanes(doc: &NetworkDoc) -> Result<Vec<LaneEdit>, String> {
    let Some(section) = doc.section("lanes") else {
        return Ok(Vec::new());
    };
    let mut lanes = Vec::new();
    for node in &section.children {
        let XmlNode::Element(element) = node else {
            continue;
        };
        if element.name != "lane" {
            continue;
        }
        lanes.push(LaneEdit {
            road_no: required_i32(element, "roadsegId")?,
            lane_no: required_i32(element, "laneNo")?,
            speed: optional_f64(element, "speed")?.unwrap_or(30.0),
            width: optional_f64(element, "width")?.unwrap_or(3.5),
            acceleration: element
                .attr("acceleration")
                .map(|value| value.eq_ignore_ascii_case("true"))
                .unwrap_or(false),
            allow: element.attr("allow").unwrap_or_default().to_string(),
            disallow: element.attr("disallow").unwrap_or_default().to_string(),
            change_left: element.attr("changeLeft").unwrap_or_default().to_string(),
            change_right: element.attr("changeRight").unwrap_or_default().to_string(),
            node_id: optional_i32(element, "nodeId")?.unwrap_or(0),
            input_left_line: element.attr("inputLeftLine").unwrap_or_default().to_string(),
            input_right_line: element.attr("inputRightLine").unwrap_or_default().to_string(),
            direction: element.attr("direction").unwrap_or("2").to_string(),
            la_function: element.attr("laFunction").unwrap_or_default().to_string(),
        });
    }
    Ok(lanes)
}

/// 读取 `<nodes><node num x y z .../>`（缺失 `x/y/z` 按 `0.0`；`num` 重复报错不静默取首项）。
/// 读取 `<connectors><connector …/>`（只读普通连接器；`rdConnector`/`rampConnector` 不在此段）。
fn read_connectors(doc: &NetworkDoc) -> Result<Vec<ConnectorEdit>, String> {
    let Some(section) = doc.section("connectors") else {
        return Ok(Vec::new());
    };
    let mut connectors = Vec::new();
    for node in &section.children {
        let XmlNode::Element(element) = node else {
            continue;
        };
        if element.name != "connector" {
            continue;
        }
        connectors.push(ConnectorEdit {
            node_id: optional_i32(element, "nodeId")?.unwrap_or(0),
            from_edge: required_i32(element, "fromEdge")?,
            from_lane: required_i32(element, "fromLane")?,
            to_edge: required_i32(element, "toEdge")?,
            to_lane: required_i32(element, "toLane")?,
            link_index: optional_i32(element, "linkIndex")?.unwrap_or(0),
            speed: optional_f64(element, "speed")?.unwrap_or(30.0),
            length: optional_f64(element, "length")?.unwrap_or(0.0),
            shape: element.attr("shape").unwrap_or_default().to_string(),
        });
    }
    Ok(connectors)
}

fn conn_key(conn: &ConnectorEdit) -> ConnectorKey {
    ConnectorKey {
        node_id: conn.node_id,
        from_edge: conn.from_edge,
        from_lane: conn.from_lane,
        to_edge: conn.to_edge,
        to_lane: conn.to_lane,
    }
}

fn read_nodes(doc: &NetworkDoc) -> Result<Vec<NodeEdit>, String> {
    let Some(section) = doc.section("nodes") else {
        return Ok(Vec::new());
    };
    let mut nodes = Vec::new();
    for node in &section.children {
        let XmlNode::Element(element) = node else {
            continue;
        };
        if element.name != "node" {
            continue;
        }
        let num = required_i32(element, "num")?;
        if nodes.iter().any(|existing: &NodeEdit| existing.num == num) {
            return Err(format!("<nodes> 中节点 num 重复: {num}"));
        }
        nodes.push(NodeEdit {
            num,
            x: optional_f64(element, "x")?.unwrap_or(0.0),
            y: optional_f64(element, "y")?.unwrap_or(0.0),
            z: optional_f64(element, "z")?.unwrap_or(0.0),
        });
    }
    Ok(nodes)
}

fn find_node_element_mut(doc: &mut NetworkDoc, num: i32) -> Option<&mut XmlElement> {
    let section = doc.section_mut("nodes")?;
    section.children.iter_mut().find_map(|node| match node {
        XmlNode::Element(element)
            if element.name == "node"
                && element.attr("num").and_then(|v| v.parse::<i32>().ok()) == Some(num) =>
        {
            Some(element)
        }
        _ => None,
    })
}

/// 严格解析「独立配时 XML」里的信号配时表：先全部读取并校验字段/重复键，不做任何文档改动。
///
/// 路网内嵌的配时缺席按 0/空读取。独立导入的 6 个必填属性缺一即拒绝，
/// 对应原版 `SignalTimingService.readSignalTimings` 对必填属性的直接 `Integer.parseInt`/取值。
fn parse_imported_signal_timings(doc: &NetworkDoc) -> Result<Vec<SignalTimingEdit>, String> {
    let section = doc
        .section("signalTimings")
        .ok_or_else(|| "配时 XML 缺少 <signalTimings> 段".to_string())?;
    let mut timings = Vec::new();
    for node in &section.children {
        match node {
            XmlNode::Element(element) => {
                if element.name != "signalTiming" {
                    return Err(format!(
                        "<signalTimings> 含非 signalTiming 子元素 <{}>",
                        element.name
                    ));
                }
                timings.push(SignalTimingEdit {
                    node_id: required_i32(element, "nodeId")?,
                    phase_no: required_i32(element, "phaseNo")?,
                    phase_name: required_attr(element, "phaseName")?,
                    phase_state: required_attr(element, "phaseState")?,
                    ped_phase_state: element.attr("pedPhaseState").unwrap_or_default().to_string(),
                    next_phase: required_i32(element, "nxtPhaseState")?,
                    phase_duration: required_i32(element, "phaseDuration")?,
                    offset: optional_i32(element, "offset")?.unwrap_or(0),
                });
            }
            XmlNode::Comment(_) => {}
            XmlNode::Text(text) => {
                return Err(format!("<signalTimings> 含意外文本: {text:?}"));
            }
            XmlNode::CData(_) => {
                return Err("<signalTimings> 含意外 CDATA".to_string());
            }
        }
    }
    if timings.is_empty() {
        return Err("<signalTimings> 中没有 signalTiming 条目".to_string());
    }
    Ok(timings)
}

fn required_attr(element: &XmlElement, name: &str) -> Result<String, String> {
    element
        .attr(name)
        .map(str::to_string)
        .ok_or_else(|| format!("<{}> 缺少属性 {name}", element.name))
}

fn validate_signal_timing_fields(
    timing: &SignalTimingEdit,
    timings: &[SignalTimingEdit],
    skip_index: Option<usize>,
) -> Result<(), String> {
    validate_xml_text(&timing.phase_name, "相位名称")?;
    validate_xml_text(&timing.phase_state, "相位状态")?;
    validate_xml_text(&timing.ped_phase_state, "行人相位状态")?;
    if timing.node_id <= 0 {
        return Err(format!("信号配时 nodeId 必须为正整数: {}", timing.node_id));
    }
    if timing.phase_no <= 0 {
        return Err(format!("信号配时 phaseNo 必须为正整数: {}", timing.phase_no));
    }
    if timings.iter().enumerate().any(|(i, other)| {
        Some(i) != skip_index
            && other.node_id == timing.node_id
            && other.phase_no == timing.phase_no
    }) {
        return Err(format!(
            "信号配时 (nodeId={}, phaseNo={}) 重复",
            timing.node_id, timing.phase_no
        ));
    }
    if timing.next_phase < 0 {
        return Err(format!("信号配时 nxtPhaseState 不能为负: {}", timing.next_phase));
    }
    if timing.phase_duration < 0 {
        return Err(format!("信号配时 phaseDuration 不能为负: {}", timing.phase_duration));
    }
    if timing.offset < 0 {
        return Err(format!("信号配时 offset 不能为负: {}", timing.offset));
    }
    Ok(())
}

fn required_i32(element: &XmlElement, name: &str) -> Result<i32, String> {
    let value = element
        .attr(name)
        .ok_or_else(|| format!("<{}> 缺少属性 {name}", element.name))?;
    value
        .parse::<i32>()
        .map_err(|_| format!("<{}> 属性 {name} 不是整数: {value:?}", element.name))
}

fn optional_i32(element: &XmlElement, name: &str) -> Result<Option<i32>, String> {
    match element.attr(name) {
        None => Ok(None),
        Some(value) => value
            .parse::<i32>()
            .map(Some)
            .map_err(|_| format!("<{}> 属性 {name} 不是整数: {value:?}", element.name)),
    }
}

fn optional_f64(element: &XmlElement, name: &str) -> Result<Option<f64>, String> {
    match element.attr(name) {
        None => Ok(None),
        Some(value) => {
            let parsed = value
                .parse::<f64>()
                .map_err(|_| format!("<{}> 属性 {name} 不是数值: {value:?}", element.name))?;
            if !parsed.is_finite() {
                return Err(format!("<{}> 属性 {name} 不是有限数值: {value:?}", element.name));
            }
            Ok(Some(parsed))
        }
    }
}

/// 解析 `geom` 属性文本（`[x,y,z;x,y,z]`，z 缺省按 0；非法坐标报错不静默改文档）。
///
/// `label` 用于错误文案（如 `"<route>"` / `"绿化带 1"`）；空串返回空点列。
pub fn parse_geom_text(raw: &str, label: &str) -> Result<Vec<RoutePoint>, String> {
    let inner = raw.trim().trim_start_matches('[').trim_end_matches(']');
    let mut points = Vec::new();
    for (i, part) in inner.split(';').enumerate() {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let vals: Vec<&str> = part.split(',').map(str::trim).collect();
        if vals.len() < 2 {
            return Err(format!(
                "{label} geom 第 {} 个点格式错误: {part:?}",
                i + 1
            ));
        }
        let parse = |axis: &str, text: &str| -> Result<f64, String> {
            let value = text
                .parse::<f64>()
                .map_err(|_| format!("{label} geom 第 {} 个点 {axis} 不是数值: {text:?}", i + 1))?;
            if !value.is_finite() {
                return Err(format!(
                    "{label} geom 第 {} 个点 {axis} 不是有限数值: {text:?}",
                    i + 1
                ));
            }
            Ok(value)
        };
        let x = parse("x", vals[0])?;
        let y = parse("y", vals[1])?;
        let z = if vals.len() >= 3 { parse("z", vals[2])? } else { 0.0 };
        points.push(RoutePoint { x, y, z });
    }
    Ok(points)
}

/// 解析路段或绿化带的点列属性（z 缺省按 0；非法坐标报错不静默改文档）。
fn parse_geom_points(element: &XmlElement, attr: &str) -> Result<Vec<RoutePoint>, String> {
    let Some(raw) = element.attr(attr) else {
        return Ok(Vec::new());
    };
    parse_geom_text(&raw, &format!("<{}>", element.name))
}

/// 折线二维总长（与 `Road.length` = `<route geom>` 几何长口径一致）。
fn geom_length(points: &[RoutePoint]) -> f64 {
    points
        .windows(2)
        .map(|pair| ((pair[1].x - pair[0].x).powi(2) + (pair[1].y - pair[0].y).powi(2)).sqrt())
        .sum()
}

/// 写回 `geom` 的规范文本（固定保留 z；Rust f64 最短往返形态与 Java 接近）。
pub fn format_geom(points: &[RoutePoint]) -> String {
    let text: Vec<String> = points
        .iter()
        .map(|p| format!("{:?},{:?},{:?}", p.x, p.y, p.z))
        .collect();
    format!("[{}]", text.join(";"))
}

fn validate_geom_points(points: &[RoutePoint], road_no: i32) -> Result<(), String> {
    validate_geom_points_labeled(points, &format!("路段 {road_no}"))
}

/// 折线几何校验：至少 2 点、坐标有限、二维总长 > 0；`label` 用于错误文案。
fn validate_geom_points_labeled(points: &[RoutePoint], label: &str) -> Result<(), String> {
    if points.len() < 2 {
        return Err(format!("{label} geom 至少需要 2 个控制点"));
    }
    for (i, p) in points.iter().enumerate() {
        if !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
            return Err(format!("{label} geom 第 {} 个点含非有限坐标", i + 1));
        }
    }
    let length = geom_length(points);
    if !(length.is_finite() && length > 0.0) {
        return Err(format!("{label} geom 总长度必须大于 0: {length}"));
    }
    Ok(())
}

fn find_route_element_mut(doc: &mut NetworkDoc, road_no: i32) -> Option<&mut XmlElement> {
    let section = doc.section_mut("routes")?;
    section.children.iter_mut().find_map(|node| match node {
        XmlNode::Element(element)
            if element.name == "route"
                && element.attr("roadNo").and_then(|v| v.parse::<i32>().ok()) == Some(road_no) =>
        {
            Some(element)
        }
        _ => None,
    })
}

fn find_lane_element_mut(
    doc: &mut NetworkDoc,
    road_no: i32,
    lane_no: i32,
) -> Option<&mut XmlElement> {
    let section = doc.section_mut("lanes")?;
    section.children.iter_mut().find_map(|node| match node {
        XmlNode::Element(element)
            if element.name == "lane"
                && element
                    .attr("roadsegId")
                    .and_then(|v| v.parse::<i32>().ok())
                    == Some(road_no)
                && element.attr("laneNo").and_then(|v| v.parse::<i32>().ok())
                    == Some(lane_no) =>
        {
            Some(element)
        }
        _ => None,
    })
}

fn attr_i32(element: &XmlElement, name: &str) -> Option<i32> {
    element.attr(name).and_then(|value| value.parse::<i32>().ok())
}

fn count_road_attr_rows(doc: &NetworkDoc, section: &str, tag: &str, attr: &str, value: i32) -> usize {
    let Some(section) = doc.section(section) else {
        return 0;
    };
    section
        .children
        .iter()
        .filter(|node| match node {
            XmlNode::Element(element) => element.name == tag && attr_i32(element, attr) == Some(value),
            _ => false,
        })
        .count()
}

fn count_nested_road_attr_rows(
    doc: &NetworkDoc,
    outer: &str,
    inner: &str,
    tag: &str,
    attr: &str,
    value: i32,
) -> usize {
    let Some(inner) = doc.section(outer).and_then(|section| section.child(inner)) else {
        return 0;
    };
    inner
        .children
        .iter()
        .filter(|node| match node {
            XmlNode::Element(element) => element.name == tag && attr_i32(element, attr) == Some(value),
            _ => false,
        })
        .count()
}

fn remove_road_attr_rows(
    doc: &mut NetworkDoc,
    section_name: &str,
    tag: &str,
    attr: &str,
    value: i32,
) -> usize {
    let mut removed = 0;
    if let Some(section) = doc.section_mut(section_name) {
        section.children.retain(|node| match node {
            XmlNode::Element(element) if element.name == tag && attr_i32(element, attr) == Some(value) => {
                removed += 1;
                false
            }
            _ => true,
        });
    }
    if removed > 0 {
        remove_section_if_empty(doc, section_name);
    }
    removed
}

fn count_connector_references(doc: &NetworkDoc, section: &str, tag: &str, road_no: i32) -> usize {
    let Some(section) = doc.section(section) else {
        return 0;
    };
    section
        .children
        .iter()
        .filter(|node| match node {
            XmlNode::Element(element) if element.name == tag => {
                attr_i32(element, "fromEdge") == Some(road_no)
                    || attr_i32(element, "toEdge") == Some(road_no)
            }
            _ => false,
        })
        .count()
}

fn remove_connector_references(
    doc: &mut NetworkDoc,
    section_name: &str,
    tag: &str,
    road_no: i32,
) -> usize {
    let mut removed = 0;
    if let Some(section) = doc.section_mut(section_name) {
        section.children.retain(|node| match node {
            XmlNode::Element(element)
                if element.name == tag
                    && (attr_i32(element, "fromEdge") == Some(road_no)
                        || attr_i32(element, "toEdge") == Some(road_no)) =>
            {
                removed += 1;
                false
            }
            _ => true,
        });
    }
    if removed > 0 {
        remove_section_if_empty(doc, section_name);
    }
    removed
}

fn collect_connector_reference_nodes(
    doc: &NetworkDoc,
    section: &str,
    tag: &str,
    road_no: i32,
) -> Vec<i32> {
    let Some(section) = doc.section(section) else {
        return Vec::new();
    };
    let mut nodes = Vec::new();
    for node in &section.children {
        let XmlNode::Element(element) = node else {
            continue;
        };
        if element.name == tag
            && (attr_i32(element, "fromEdge") == Some(road_no)
                || attr_i32(element, "toEdge") == Some(road_no))
        {
            if let Some(node_id) = attr_i32(element, "nodeId") {
                nodes.push(node_id);
            }
        }
    }
    nodes
}

fn reindex_connector_nodes(
    doc: &mut NetworkDoc,
    section_name: &str,
    tag: &str,
    nodes: &[i32],
) {
    if nodes.is_empty() {
        return;
    }
    let Some(section) = doc.section_mut(section_name) else {
        return;
    };
    let mut counts = vec![0_i32; nodes.len()];
    for node in &mut section.children {
        let XmlNode::Element(element) = node else {
            continue;
        };
        if element.name != tag {
            continue;
        }
        let Some(node_id) = attr_i32(element, "nodeId") else {
            continue;
        };
        if let Some(position) = nodes.iter().position(|value| *value == node_id) {
            counts[position] += 1;
            element.set_attr("linkIndex", counts[position].to_string());
        }
    }
}

fn count_car_route_references(doc: &NetworkDoc, road_no: i32) -> (usize, usize) {
    let Some(section) = doc.section("carRoutes") else {
        return (0, 0);
    };
    let mut parents = 0;
    let mut statics = 0;
    for node in &section.children {
        let XmlNode::Element(element) = node else {
            continue;
        };
        if element.name != "carRoute" {
            continue;
        }
        if attr_i32(element, "roadNo") == Some(road_no) {
            parents += 1;
        } else {
            for child in &element.children {
                if let XmlNode::Element(child) = child {
                    if child.name == "staticCarRoutes"
                        && attr_i32(child, "desRoadNo") == Some(road_no)
                    {
                        statics += 1;
                    }
                }
            }
        }
    }
    (parents, statics)
}

fn remove_car_route_references(doc: &mut NetworkDoc, road_no: i32) -> (usize, usize) {
    let Some(section) = doc.section_mut("carRoutes") else {
        return (0, 0);
    };
    let mut parents = 0;
    let mut statics = 0;
    let mut index = 0;
    while index < section.children.len() {
        let remove_parent = match &mut section.children[index] {
            XmlNode::Element(element) if element.name == "carRoute" => {
                if attr_i32(element, "roadNo") == Some(road_no) {
                    parents += 1;
                    true
                } else {
                    let mut child_index = 0;
                    while child_index < element.children.len() {
                        let remove_child = match &element.children[child_index] {
                            XmlNode::Element(child) => {
                                child.name == "staticCarRoutes"
                                    && attr_i32(child, "desRoadNo") == Some(road_no)
                            }
                            _ => false,
                        };
                        if remove_child {
                            element.children.remove(child_index);
                            statics += 1;
                        } else {
                            child_index += 1;
                        }
                    }
                    false
                }
            }
            _ => false,
        };
        if remove_parent {
            section.children.remove(index);
        } else {
            index += 1;
        }
    }
    let parents_and_statics = (parents, statics);
    if parents > 0 || statics > 0 {
        remove_section_if_empty(doc, "carRoutes");
    }
    parents_and_statics
}

fn remove_section_if_empty(doc: &mut NetworkDoc, name: &str) {
    let empty = doc
        .section(name)
        .map(|section| section.children.is_empty())
        .unwrap_or(false);
    if empty {
        remove_first_section(doc, name);
    }
}

fn remove_route_and_lanes(doc: &mut NetworkDoc, road_no: i32) -> Result<usize, String> {
    let removed_route = {
        let section = doc
            .section_mut("routes")
            .ok_or_else(|| format!("文档缺少 <routes> 段，无法删除路段 {road_no}"))?;
        let position = section.children.iter().position(|node| match node {
            XmlNode::Element(element) if element.name == "route" => {
                attr_i32(element, "roadNo") == Some(road_no)
            }
            _ => false,
        });
        let Some(position) = position else {
            return Err(format!("文档中找不到 <route roadNo=\"{road_no}\">"));
        };
        section.children.remove(position);
        true
    };
    if removed_route {
        remove_section_if_empty(doc, "routes");
    }
    let mut removed_lanes = 0;
    if let Some(section) = doc.section_mut("lanes") {
        section.children.retain(|node| match node {
            XmlNode::Element(element) if element.name == "lane" && attr_i32(element, "roadsegId") == Some(road_no) => {
                removed_lanes += 1;
                false
            }
            _ => true,
        });
    }
    if removed_lanes > 0 {
        remove_section_if_empty(doc, "lanes");
    }
    Ok(removed_lanes)
}

/// 返回第一条引用了 `road_no` 上 `lane_nos` 的拓扑元素摘要（`<section>/<tag>`）。
fn connector_referencing_lanes(
    doc: &NetworkDoc,
    section_name: &str,
    tag: &str,
    road_no: i32,
    lane_nos: &[i32],
) -> Option<String> {
    let section = doc.section(section_name)?;
    for node in &section.children {
        let XmlNode::Element(element) = node else {
            continue;
        };
        if element.name != tag {
            continue;
        }
        for (edge_attr, lane_attr) in [("fromEdge", "fromLane"), ("toEdge", "toLane")] {
            let edge = element.attr(edge_attr).and_then(|v| v.parse::<i32>().ok());
            let lane = element.attr(lane_attr).and_then(|v| v.parse::<i32>().ok());
            if edge == Some(road_no) {
                if let Some(lane) = lane {
                    if lane_nos.contains(&lane) {
                        return Some(format!(
                            "<{tag}> {edge_attr}={road_no} {lane_attr}={lane}"
                        ));
                    }
                }
            }
        }
    }
    None
}

/// 构造一条新车道元素（属性集与顺序对齐原版 `XMLUtils.createXML`；字符串字段写空串）。
fn new_lane_element(
    road_no: i32,
    lane_no: i32,
    adjacent_node_id: &str,
    node_id: &str,
    direction: &str,
) -> XmlElement {
    let mut element = XmlElement::new("lane");
    for (name, value) in [
        ("roadsegId", road_no.to_string()),
        ("laneNo", lane_no.to_string()),
        ("adjacentNodeId", adjacent_node_id.to_string()),
        ("nodeId", node_id.to_string()),
        ("direction", direction.to_string()),
        ("width", "3.5".to_string()),
        ("speed", "30.0".to_string()),
        ("acceleration", "false".to_string()),
        ("endOffset", "0.0".to_string()),
        ("detectorId", "0".to_string()),
        ("leftRealLineLen", "0.0".to_string()),
        ("typeNo", "0".to_string()),
        ("duration", "0".to_string()),
        ("isLocateLamp", "false".to_string()),
        ("isMixedLane", "false".to_string()),
        ("isRightSpecial", "false".to_string()),
    ] {
        element.set_attr(name, value);
    }
    for name in [
        "allow",
        "disallow",
        "changeLeft",
        "changeRight",
        "inputLeftLine",
        "inputRightLine",
        "adjacentNodeName",
        "roadsegName",
        "geom",
        "laFunction",
        "shape",
        "type",
    ] {
        element.set_attr(name, "");
    }
    element
}

/// 取顶层 section，不存在则在 `<root>` 末尾创建。
fn ensure_section<'a>(doc: &'a mut NetworkDoc, name: &str) -> Result<&'a mut XmlElement, String> {
    if doc.section(name).is_none() {
        doc.root_mut()
            .children
            .push(XmlNode::Element(XmlElement::new(name)));
    }
    doc.section_mut(name)
        .ok_or_else(|| format!("无法创建 <{name}> 段"))
}

/// 删除根下第一个名为 `section_name` 的段（只删一个；同名后续段保留）。
fn remove_first_section(doc: &mut NetworkDoc, section_name: &str) {
    let pos = doc.root_mut().children.iter().position(|node| {
        matches!(node, XmlNode::Element(element) if element.name == section_name)
    });
    if let Some(pos) = pos {
        doc.root_mut().children.remove(pos);
    }
}

/// 与 [`remove_section_child`] 相同地删除顶层 section 内第 `index` 个 `tag` 子元素，
/// 但只在段内**完全无子节点**（元素/注释/文本/CDATA 皆无）时移除该段——段内仍有未知子元素时
/// 保留该段，避免误删未知 XML；同名后续 `<section>` 不受影响。
fn remove_section_child_preserving_unknown(
    doc: &mut NetworkDoc,
    section_name: &str,
    tag: &str,
    index: usize,
) -> bool {
    let mut removed = false;
    let mut remove_section = false;
    if let Some(section) = doc.section_mut(section_name) {
        removed = remove_child_element(section, tag, index);
        remove_section = removed && section.children.is_empty();
    }
    if remove_section {
        remove_first_section(doc, section_name);
    }
    removed
}

/// 在顶层 section 内删除第 `index` 个 `tag` 子元素；删空（该 tag 已无剩余）后移除该空段。
/// 返回是否删除成功。
fn remove_section_child(doc: &mut NetworkDoc, section_name: &str, tag: &str, index: usize) -> bool {
    let mut removed = false;
    let mut remove_section = false;
    if let Some(section) = doc.section_mut(section_name) {
        if let Some(pos) = nth_child_element_position(section, tag, index) {
            section.children.remove(pos);
            removed = true;
            remove_section = !section
                .children
                .iter()
                .any(|node| matches!(node, XmlNode::Element(element) if element.name == tag));
        }
    }
    if remove_section {
        remove_first_section(doc, section_name);
    }
    removed
}

/// 嵌套段 `<outer>/<inner>` 的不可变引用（`outer` 或 `inner` 不存在 ⇒ `None`）。
fn nested_section<'a>(doc: &'a NetworkDoc, outer: &str, inner: &str) -> Option<&'a XmlElement> {
    let outer_element = doc.section(outer)?;
    outer_element.children.iter().find_map(|node| match node {
        XmlNode::Element(element) if element.name == inner => Some(element),
        _ => None,
    })
}

/// 嵌套段 `<outer>/<inner>` 的可变引用。
fn nested_section_mut<'a>(
    doc: &'a mut NetworkDoc,
    outer: &str,
    inner: &str,
) -> Option<&'a mut XmlElement> {
    let outer_element = doc.section_mut(outer)?;
    outer_element.children.iter_mut().find_map(|node| match node {
        XmlNode::Element(element) if element.name == inner => Some(element),
        _ => None,
    })
}

/// 确保 `<outer>/<inner>` 存在（`outer` 或 `inner` 缺失时按层创建）。
fn ensure_nested_section<'a>(
    doc: &'a mut NetworkDoc,
    outer: &str,
    inner: &str,
) -> Result<&'a mut XmlElement, String> {
    let outer_element = ensure_section(doc, outer)?;
    if !outer_element
        .children
        .iter()
        .any(|node| matches!(node, XmlNode::Element(element) if element.name == inner))
    {
        outer_element
            .children
            .push(XmlNode::Element(XmlElement::new(inner)));
    }
    outer_element
        .children
        .iter_mut()
        .find_map(|node| match node {
            XmlNode::Element(element) if element.name == inner => Some(element),
            _ => None,
        })
        .ok_or_else(|| format!("无法创建 <{outer}>/<{inner}> 段"))
}

/// 在嵌套段 `<outer>/<inner>` 内删除第 `index` 个 `tag` 子元素；删空子段移除 `<inner>`，
/// 再删空 `<outer>` 时移除外层段（未知子节点/属性保留）。返回是否删除成功。
fn remove_nested_child_preserving_unknown(
    doc: &mut NetworkDoc,
    outer: &str,
    inner: &str,
    tag: &str,
    index: usize,
) -> bool {
    let mut removed = false;
    let mut remove_inner = false;
    let mut remove_outer = false;
    if let Some(outer_element) = doc.section_mut(outer) {
        if let Some(inner_pos) = outer_element.children.iter().position(
            |node| matches!(node, XmlNode::Element(element) if element.name == inner),
        ) {
            if let XmlNode::Element(inner_element) = &mut outer_element.children[inner_pos] {
                if let Some(pos) = nth_child_element_position(inner_element, tag, index) {
                    inner_element.children.remove(pos);
                    removed = true;
                    remove_inner = inner_element.children.is_empty();
                }
            }
            if remove_inner {
                outer_element.children.remove(inner_pos);
                remove_outer = outer_element.children.is_empty();
            }
        }
    }
    if remove_outer {
        remove_first_section(doc, outer);
    }
    removed
}

/// 有限非负判据的唯一 owner：`is_finite()` 且**符号位不为负**。
///
/// `-0.0` 过 `value < 0.0` 为假（旧判据放行），却经 `to_string()` 渲染成 `-0` —— 与输入
/// `-0.0` 字节不同（review-949a F5）。原版 `DroneRouteService` / `ExpectedSpeedService` /
/// `QueueCounterService` 对 speed / height / location 没有任何负值校验（`Float.parseFloat` 直收）
/// ⇒ 本判据是本实现的写侧加固，不是源码事实。
pub(crate) fn is_finite_non_negative(value: f64) -> bool {
    value.is_finite() && !value.is_sign_negative()
}

fn validate_positive_finite(value: f64, label: &str) -> Result<(), String> {
    if !value.is_finite() || value <= 0.0 {
        return Err(format!("{label} 必须为有限正数: {value}"));
    }
    Ok(())
}

/// 校验用户输入的文本不含 XML 1.0 不允许的字符（判据与写盘守卫**同一个**：
/// `network_doc::first_illegal_xml_char`）。
fn validate_xml_text(value: &str, label: &str) -> Result<(), String> {
    match crate::network_doc::first_illegal_xml_char(value) {
        None => Ok(()),
        Some(ch) => Err(format!("{label} 含非法 XML 控制字符 U+{:04X}", ch as u32)),
    }
}

/// 写盘后用主库解析器验证文件可读（可单独用于 GUI 的保存后检查）。
pub fn validate_saved_network(path: &Path) -> Result<(), String> {
    load_network(path).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<root>
  <routes>
    <route roadNo="1" capacity="1000" name="主路" desp="desc" laneNum="2" length="100.0" width="12.0" roadLevel="高速" geom="[0,0,0;100,0,0]" unknownKeep="yes"/>
    <route roadNo="2" capacity="800" name="辅路" desp="" laneNum="1" length="80.0" width="7.0" roadLevel="一级" geom="[100,0,0;180,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="30.0" width="3.5" acceleration="false" allow="1,2" disallow="3" changeLeft="1" changeRight="1" nodeId="10" extra="keep"/>
    <lane roadsegId="1" laneNo="2" speed="30.0" width="3.5" acceleration="true" allow="" disallow="" changeLeft="1" changeRight="1" nodeId="10"/>
  </lanes>
  <nonMotorizedVehicles>
    <nonMotorizedVehInput startTime="0" endTime="100" roadNo="1" fino="1" fiName="非机动车A" volume="50" extra="keep"/>
  </nonMotorizedVehicles>
  <unknownSection><x a="1"/></unknownSection>
</root>"#;

    fn model() -> NetworkEditModel {
        NetworkEditModel::from_text(SAMPLE).expect("解析样本")
    }

    #[test]
    fn reads_routes_lanes_and_nmv_views() {
        let model = model();
        assert!(!model.dirty());
        assert_eq!(model.routes().len(), 2);
        assert_eq!(model.routes()[0].road_no, 1);
        assert_eq!(model.routes()[0].capacity, 1000);
        assert_eq!(model.routes()[0].road_level, "高速");
        assert_eq!(model.lanes().len(), 2);
        assert_eq!(model.lanes()[0].node_id, 10);
        assert!(!model.lanes()[0].acceleration);
        assert!(model.lanes()[1].acceleration);
        assert_eq!(model.nmv_inputs().len(), 1);
        assert_eq!(model.nmv_inputs()[0].fi_name, "非机动车A");
    }

    #[test]
    fn reads_route_type_id_with_default_zero() {
        let xml = r#"<root><routes>
          <route roadNo="1" length="100.0" geom="[0,0,0;100,0,0]" typeId="10"/>
          <route roadNo="2" length="100.0" geom="[0,0,0;100,0,0]"/>
          <route roadNo="3" length="100.0" geom="[0,0,0;100,0,0]" typeId="6"/>
        </routes></root>"#;
        let model = NetworkEditModel::from_text(xml).expect("解析 typeId");
        assert_eq!(model.routes()[0].type_id, 10);
        assert_eq!(model.routes()[1].type_id, 0);
        assert_eq!(model.routes()[2].type_id, 6);
        // 只读字段不进入 RouteUpdate：更新其它属性后 typeId 原样保留。
        let mut model = model;
        model
            .update_route(
                1,
                RouteUpdate {
                    name: Some("改名".into()),
                    ..Default::default()
                },
            )
            .expect("更新路段");
        let out = model.doc().to_xml();
        assert!(out.contains(r#"typeId="10""#), "{out}");
        assert!(out.contains(r#"typeId="6""#), "{out}");
    }

    #[test]
    fn updates_only_target_attrs_and_preserves_unknowns() {
        let mut model = model();
        model
            .update_route(
                1,
                RouteUpdate {
                    name: Some("新主路".to_string()),
                    width: Some(14.5),
                    ..Default::default()
                },
            )
            .expect("更新路段");
        model
            .update_lane(
                1,
                1,
                LaneUpdate {
                    speed: Some(40.0),
                    acceleration: Some(true),
                    allow: Some("1,2,3".to_string()),
                    ..Default::default()
                },
            )
            .expect("更新车道");
        assert!(model.dirty());

        let route = model.doc().section("routes").unwrap().child("route").unwrap();
        assert_eq!(route.attr("name"), Some("新主路"));
        assert_eq!(route.attr("width"), Some("14.5"));
        assert_eq!(route.attr("unknownKeep"), Some("yes"));
        // 属性顺序保持（name 原在 capacity 后；width 原位；unknownKeep 仍在末尾）
        let keys: Vec<&str> = route.attrs.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys.last(), Some(&"unknownKeep"));
        assert_eq!(route.attr("capacity"), Some("1000"));

        let lane = model.doc().section("lanes").unwrap().child("lane").unwrap();
        assert_eq!(lane.attr("speed"), Some("40"));
        assert_eq!(lane.attr("acceleration"), Some("true"));
        assert_eq!(lane.attr("extra"), Some("keep"));

        assert!(model.doc().section("unknownSection").is_some());
        let reparsed = NetworkEditModel::from_text(&model.doc().to_xml()).expect("再解析");
        assert_eq!(reparsed.routes(), model.routes());
        assert_eq!(reparsed.lanes(), model.lanes());
    }

    #[test]
    fn invalid_updates_leave_doc_and_dirty_unchanged() {
        let mut model = model();
        let before = model.doc().clone();
        assert!(model
            .update_route(
                1,
                RouteUpdate {
                    width: Some(f64::NAN),
                    ..Default::default()
                }
            )
            .is_err());
        assert!(model
            .update_route(
                1,
                RouteUpdate {
                    capacity: Some(-1),
                    ..Default::default()
                }
            )
            .is_err());
        assert!(model
            .update_lane(
                1,
                1,
                LaneUpdate {
                    speed: Some(-0.1),
                    ..Default::default()
                }
            )
            .is_err());
        assert!(model
            .update_lane(
                99,
                1,
                LaneUpdate {
                    speed: Some(10.0),
                    ..Default::default()
                }
            )
            .is_err());
        assert!(model
            .update_route(
                1,
                RouteUpdate {
                    name: Some("bad\u{0}name".to_string()),
                    ..Default::default()
                }
            )
            .is_err());
        assert_eq!(model.doc(), &before);
        assert!(!model.dirty());
    }

    /// `-0.0` 能穿透旧的「有限非负」判据（`-0.0 < 0.0` 为假），回写渲染成 `-0`。
    /// 统一判据 [`is_finite_non_negative`]（`is_finite() && !is_sign_negative()`）把它拒掉；
    /// `+0.0` 仍放行；NaN / inf 语义不变。覆盖 11 个「有限非负」判据点 + `carInput.endTime`。
    #[test]
    fn negative_zero_is_rejected_by_finite_non_negative_validators() {
        assert!(is_finite_non_negative(0.0));
        assert!(is_finite_non_negative(12.5));
        assert!(!is_finite_non_negative(-0.0));
        assert!(!is_finite_non_negative(-0.1));
        assert!(!is_finite_non_negative(f64::NAN));
        assert!(!is_finite_non_negative(f64::INFINITY));

        // ① 车道 speed（`update_lane`）
        let mut model = model();
        let err = model
            .update_lane(1, 1, LaneUpdate { speed: Some(-0.0), ..Default::default() })
            .unwrap_err();
        assert!(err.contains("speed") && err.contains("必须为有限非负数"), "{err}");
        model
            .update_lane(1, 1, LaneUpdate { speed: Some(0.0), ..Default::default() })
            .expect("+0.0 放行");

        // ② 无人机航线 speed / height
        let mut model = NetworkEditModel::from_text(
            r#"<root><droneRoutes><droneRoute startTime="2" endTime="3" dno="1" speed="1" height="2"/></droneRoutes></root>"#,
        )
        .expect("解析");
        let before = model.drone_routes()[0].clone();
        for (field, bad) in [
            ("speed", DroneRouteEdit { speed: -0.0, ..before.clone() }),
            ("height", DroneRouteEdit { height: -0.0, ..before.clone() }),
        ] {
            let err = model.update_drone_route(0, bad).unwrap_err();
            assert!(err.contains(field) && err.contains("必须为有限非负数"), "{err}");
        }
        model
            .update_drone_route(0, DroneRouteEdit { speed: 0.0, height: 0.0, ..before })
            .expect("+0.0 放行");

        // ③ 车辆输入 startTime / endTime / volume；采集点 location
        let mut model = extra_model();
        let before = model.car_inputs()[0].clone();
        for (field, bad) in [
            ("startTime", CarInputEdit { start_time: -0.0, ..before.clone() }),
            ("volume", CarInputEdit { volume: -0.0, ..before.clone() }),
            (
                "endTime",
                CarInputEdit { start_time: 0.0, end_time: -0.0, ..before.clone() },
            ),
        ] {
            let err = model.update_car_input(0, bad).unwrap_err();
            assert!(err.contains(field) && err.contains("必须为有限"), "{err}");
        }
        let before = model.capture_points()[0].clone();
        let err = model
            .update_capture_point(0, CapturePointEdit { location: -0.0, ..before.clone() })
            .unwrap_err();
        assert!(err.contains("location") && err.contains("必须为有限非负数"), "{err}");
        model
            .update_capture_point(0, CapturePointEdit { location: 0.0, ..before })
            .expect("+0.0 放行");

        // ④ 排队计数器 / 期望速度 / 断面 / 车辆路径 / 静态车辆路径 location
        let mut model = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes>
  <lanes><lane roadsegId="1" laneNo="1" speed="20" width="3.5"/></lanes>
  <queueCounters><queueCounter id="5" roadNo="1" qcNo="1" qcName="Q1" location="30" nodeId="7"/></queueCounters>
  <expectedSpeeds><expectedSpeed id="5" startTime="0" endTime="60" roadNo="1" laneNo="1" esNo="1" esName="E1" location="30" nodeId="7"/></expectedSpeeds>
  <transects><transect roadNo="1" transectNo="1" transectName="T1" location="10" coordinates="" sectionIndex="0"/></transects>
</root>"#,
        )
        .expect("解析");
        let before = model.queue_counters()[0].clone();
        let err = model
            .update_queue_counter(0, QueueCounterEdit { location: -0.0, ..before.clone() })
            .unwrap_err();
        assert!(err.contains("location") && err.contains("必须为有限非负数"), "{err}");
        model
            .update_queue_counter(0, QueueCounterEdit { location: 0.0, ..before })
            .expect("+0.0 放行");
        let before = model.expected_speeds()[0].clone();
        let err = model
            .update_expected_speed(0, ExpectedSpeedEdit { location: -0.0, ..before.clone() })
            .unwrap_err();
        assert!(err.contains("location") && err.contains("必须为有限非负数"), "{err}");
        model
            .update_expected_speed(0, ExpectedSpeedEdit { location: 0.0, ..before })
            .expect("+0.0 放行");
        let before = model.transects()[0].clone();
        let err = model
            .update_transect(0, TransectEdit { location: -0.0, ..before.clone() })
            .unwrap_err();
        assert!(err.contains("location") && err.contains("必须为有限非负数"), "{err}");
        model
            .update_transect(0, TransectEdit { location: 0.0, ..before })
            .expect("+0.0 放行");

        // ⑤ 车辆路径 / 静态车辆路径 location（`car_route_model` 夹具）
        let mut model = car_route_model();
        let before = model.car_routes()[0].clone();
        let err = model
            .update_car_route(0, CarRouteEdit { location: -0.0, ..before.clone() })
            .unwrap_err();
        assert!(err.contains("location") && err.contains("必须为有限非负数"), "{err}");
        model
            .update_car_route(0, CarRouteEdit { location: 0.0, ..before })
            .expect("+0.0 放行");
        let before = model.static_car_routes(0).unwrap()[0].clone();
        let err = model
            .update_static_car_route(0, 0, StaticCarRouteEdit { location: -0.0, ..before.clone() })
            .unwrap_err();
        assert!(err.contains("location") && err.contains("必须为有限非负数"), "{err}");
        model
            .update_static_car_route(0, 0, StaticCarRouteEdit { location: 0.0, ..before })
            .expect("+0.0 放行");
    }

    #[test]
    fn nmv_add_update_remove_roundtrip_and_empty_section_removal() {
        let mut model = model();
        let second = NmvInputEdit {
            start_time: 10,
            end_time: 200,
            road_no: 2,
            fino: 2,
            fi_name: "非机动车B".to_string(),
            volume: 80,
        };
        model.add_nmv_input(second.clone()).expect("新增");
        assert_eq!(model.nmv_inputs().len(), 2);
        let section = model.doc().section("nonMotorizedVehicles").unwrap();
        let second_el = section
            .children
            .iter()
            .filter_map(|node| match node {
                XmlNode::Element(element) if element.name == "nonMotorizedVehInput" => {
                    Some(element)
                }
                _ => None,
            })
            .nth(1)
            .unwrap();
        assert_eq!(second_el.attr("fino"), Some("2"));
        assert_eq!(second_el.attr("fiName"), Some("非机动车B"));

        let updated = NmvInputEdit {
            volume: 99,
            ..second
        };
        model.update_nmv_input(1, updated).expect("更新");
        assert_eq!(model.nmv_inputs()[1].volume, 99);
        // 未知属性保留
        let first_el = model
            .doc()
            .section("nonMotorizedVehicles")
            .unwrap()
            .child("nonMotorizedVehInput")
            .unwrap();
        assert_eq!(first_el.attr("extra"), Some("keep"));

        model.remove_nmv_input(0).expect("删除第一条");
        assert_eq!(model.nmv_inputs().len(), 1);
        model.remove_nmv_input(0).expect("删除最后一条");
        assert!(model.nmv_inputs().is_empty());
        assert!(model.doc().section("nonMotorizedVehicles").is_none());
    }

    #[test]
    fn nmv_validation_rejects_bad_values_without_mutation() {
        let mut model = model();
        let before = model.doc().clone();
        let base = NmvInputEdit {
            start_time: 10,
            end_time: 20,
            road_no: 1,
            fino: 3,
            fi_name: "ok".to_string(),
            volume: 10,
        };
        let mut bad = base.clone();
        bad.end_time = 5;
        assert!(model.add_nmv_input(bad).is_err());
        let mut bad = base.clone();
        bad.road_no = 99;
        assert!(model.add_nmv_input(bad).is_err());
        let mut bad = base.clone();
        bad.fino = 0;
        assert!(model.add_nmv_input(bad).is_err());
        let mut bad = base.clone();
        bad.volume = -1;
        assert!(model.add_nmv_input(bad).is_err());
        assert_eq!(model.doc(), &before);
        assert!(!model.dirty());
    }

    #[test]
    fn route_geometry_update_rewrites_geom_and_length_only() {
        let mut model = model();
        let before_attr = model.doc().section("routes").unwrap().child("route").unwrap().attr("geom").unwrap().to_string();
        // 标量更新不得顺手改写 geom 的原始文本形态
        model
            .update_route(
                1,
                RouteUpdate {
                    name: Some("只改名字".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        let el = model.doc().section("routes").unwrap().child("route").unwrap();
        assert_eq!(el.attr("geom"), Some(before_attr.as_str()));
        assert_eq!(el.attr("length"), Some("100.0"));

        // 几何更新：保留 z、写回 geom 与折线长（三点点：50+30=80）
        let points = vec![
            RoutePoint { x: 0.0, y: 0.0, z: 1.5 },
            RoutePoint { x: 30.0, y: 40.0, z: 2.5 },
            RoutePoint { x: 60.0, y: 40.0, z: 3.5 },
        ];
        model
            .update_route(
                1,
                RouteUpdate {
                    geom: Some(points.clone()),
                    ..Default::default()
                },
            )
            .unwrap();
        let el = model.doc().section("routes").unwrap().child("route").unwrap();
        assert_eq!(el.attr("geom"), Some("[0.0,0.0,1.5;30.0,40.0,2.5;60.0,40.0,3.5]"));
        assert_eq!(el.attr("length"), Some("80.0"));
        assert_eq!(el.attr("unknownKeep"), Some("yes"));
        assert_eq!(model.routes()[0].geom, points);
        assert_eq!(model.routes()[0].length, 80.0);
        assert_eq!(model.lanes()[0].speed, 30.0, "其它字段不受影响");

        // 保存后主库解析：Road.length = 折线长 80，点列一致
        let out = std::env::temp_dir().join(format!(
            "liikesim_network_edit_geom_{}.xml",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&out);
        model.save_and_validate(&out).expect("几何保存并验证");
        let net = load_network(&out).expect("主库读回");
        let road = net.roads.get(&1).expect("路段 1 入网");
        assert_eq!(road.points, vec![(0.0, 0.0), (30.0, 40.0), (60.0, 40.0)]);
        assert!((road.length - 80.0).abs() < 1e-9);
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn invalid_route_geometry_is_rejected_without_mutation() {
        let mut model = model();
        let before = model.doc().clone();
        let bad_cases = vec![
            vec![RoutePoint { x: 0.0, y: 0.0, z: 0.0 }],
            vec![
                RoutePoint { x: 0.0, y: 0.0, z: 0.0 },
                RoutePoint { x: f64::NAN, y: 1.0, z: 0.0 },
            ],
            vec![
                RoutePoint { x: 0.0, y: 0.0, z: 0.0 },
                RoutePoint { x: f64::INFINITY, y: 1.0, z: 0.0 },
            ],
            vec![
                RoutePoint { x: 5.0, y: 5.0, z: 0.0 },
                RoutePoint { x: 5.0, y: 5.0, z: 0.0 },
            ],
        ];
        for points in bad_cases {
            let err = model
                .update_route(
                    1,
                    RouteUpdate {
                        geom: Some(points),
                        ..Default::default()
                    },
                )
                .unwrap_err();
            assert!(err.contains("geom"), "错误应点名 geom: {err}");
        }
        assert_eq!(model.doc(), &before);
        assert!(!model.dirty());
    }

    #[test]
    fn malformed_geom_attribute_is_reported_when_reading_doc() {
        let bad = SAMPLE.replace("geom=\"[0,0,0;100,0,0]\"", "geom=\"[0,0,0;oops,1,0]\"");
        let err = NetworkEditModel::from_text(&bad).unwrap_err();
        assert!(err.contains("geom") && err.contains("不是数值"), "{err}");
        let short = SAMPLE.replace("geom=\"[0,0,0;100,0,0]\"", "geom=\"[0,0,0;5]\"");
        let err = NetworkEditModel::from_text(&short).unwrap_err();
        assert!(err.contains("格式错误"), "{err}");
    }

    #[test]
    fn lane_num_outer_increase_appends_complete_default_lanes() {
        let with_nodes = SAMPLE
            .replace(
                r#"roadLevel="高速" geom="[0,0,0;100,0,0]" unknownKeep="yes"/>"#,
                r#"roadLevel="高速" upNodeId="7" downNodeId="8" geom="[0,0,0;100,0,0]" unknownKeep="yes"/>"#,
            )
            .replace(
                r#"<lane roadsegId="1" laneNo="1" speed="30.0""#,
                r#"<lane roadsegId="1" laneNo="1" direction="left" speed="30.0""#,
            );
        let mut model = NetworkEditModel::from_text(&with_nodes).expect("解析样本");
        model.set_lane_num(1, 4).expect("追加到 4 车道");
        assert!(model.dirty());
        let route = model
            .doc()
            .section("routes")
            .unwrap()
            .child("route")
            .unwrap();
        assert_eq!(route.attr("laneNum"), Some("4"));
        assert_eq!(route.attr("width"), Some("14"));
        assert_eq!(route.attr("unknownKeep"), Some("yes"));
        let lanes: Vec<&XmlElement> = model
            .doc()
            .section("lanes")
            .unwrap()
            .children
            .iter()
            .filter_map(|node| match node {
                XmlNode::Element(element) if element.name == "lane" => Some(element),
                _ => None,
            })
            .collect();
        assert_eq!(lanes.len(), 4);
        // 前两条原样保留（含未知属性），新车道追加在末尾。
        assert_eq!(lanes[0].attr("extra"), Some("keep"));
        assert_eq!(lanes[2].attr("laneNo"), Some("3"));
        assert_eq!(lanes[3].attr("laneNo"), Some("4"));
        for (name, value) in [
            ("roadsegId", "1"),
            ("width", "3.5"),
            ("speed", "30.0"),
            ("acceleration", "false"),
            ("endOffset", "0.0"),
            ("detectorId", "0"),
            ("leftRealLineLen", "0.0"),
            ("typeNo", "0"),
            ("duration", "0"),
            ("isLocateLamp", "false"),
            ("isMixedLane", "false"),
            ("isRightSpecial", "false"),
            ("allow", ""),
            ("disallow", ""),
            ("changeLeft", ""),
            ("changeRight", ""),
            ("adjacentNodeName", ""),
            ("roadsegName", ""),
            ("geom", ""),
            ("laFunction", ""),
            ("shape", ""),
            ("type", ""),
        ] {
            assert_eq!(lanes[3].attr(name), Some(value), "新车道属性 {name}");
        }
        assert_eq!(lanes[3].attr("adjacentNodeId"), Some("7"), "继承 route.upNodeId");
        assert_eq!(lanes[3].attr("nodeId"), Some("8"), "继承 route.downNodeId");
        // 新车道与首车道同方向。
        assert_eq!(lanes[3].attr("direction"), Some("left"));

        let out = std::env::temp_dir().join(format!(
            "liikesim_network_edit_lanes_{}.xml",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&out);
        model.save_and_validate(&out).expect("保存并验证");
        let net = load_network(&out).expect("主库读回");
        let road = net.roads.get(&1).expect("路段 1");
        assert_eq!(road.lane_num, 4);
        assert_eq!(road.lane_widths.len(), 4);
        assert!((road.lane_widths[2] - 3.5).abs() < 1e-9);
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn lane_num_outer_decrease_trims_tail_and_restores() {
        let mut model = NetworkEditModel::from_text(
            &SAMPLE.replace(
                r#"laneNum="2""#,
                r#"laneNum="3""#,
            )
            .replace(
                r#"<lane roadsegId="1" laneNo="2" speed="30.0" width="3.5" acceleration="true" allow="" disallow="" changeLeft="1" changeRight="1" nodeId="10"/>"#,
                r#"<lane roadsegId="1" laneNo="2" speed="30.0" width="3.5" acceleration="true" allow="" disallow="" changeLeft="1" changeRight="1" nodeId="10"/><lane roadsegId="1" laneNo="3" speed="25.0" width="4.0" acceleration="false" allow="" disallow="" changeLeft="" changeRight="" nodeId="10" extra3="keep"/>"#,
            ),
        )
        .expect("三车道样本");
        assert_eq!(model.routes()[0].lane_num, 3);
        model.set_lane_num(1, 2).expect("裁减到 2");
        let route = model
            .doc()
            .section("routes")
            .unwrap()
            .child("route")
            .unwrap();
        assert_eq!(route.attr("laneNum"), Some("2"));
        assert_eq!(route.attr("width"), Some("7"));
        assert_eq!(model.lanes().len(), 2, "尾部车道被删、其余保留");
        assert_eq!(
            model
                .lanes()
                .iter()
                .filter(|lane| lane.road_no == 1)
                .count(),
            2
        );
        assert!(model.lanes().iter().all(|lane| lane.lane_no != 3 || lane.road_no != 1));
        // 追加回 3：新车道是默认值，不再是原来的 4.0 宽车道。
        model.set_lane_num(1, 3).expect("追加回 3");
        let lane3 = model
            .lanes()
            .iter()
            .find(|lane| lane.road_no == 1 && lane.lane_no == 3)
            .expect("新车道 3");
        assert!((lane3.width - 3.5).abs() < 1e-9);
        assert!((lane3.speed - 30.0).abs() < 1e-9);
        assert_eq!(
            model
                .doc()
                .section("routes")
                .unwrap()
                .child("route")
                .unwrap()
                .attr("width"),
            Some("10.5")
        );
    }

    #[test]
    fn lane_num_decrease_is_blocked_by_any_connector_kind() {
        let base = SAMPLE.replace(
            r#"  <nonMotorizedVehicles>"#,
            r#"  <connectors>
    <connector nodeId="10" fromEdge="1" fromLane="2" toEdge="2" toLane="1" length="1.0" speed="30.0" linkIndex="1" shape="[0,0][0,0][0,0][0,0]"/>
  </connectors>
  <nonMotorizedVehicles>"#,
        );
        let mut model = NetworkEditModel::from_text(&base).expect("解析样本");
        let before = model.doc().clone();
        let err = model.set_lane_num(1, 1).unwrap_err();
        assert!(err.contains("connector") && err.contains("2"), "{err}");
        assert_eq!(model.doc(), &before);
        assert!(!model.dirty());

        // rdConnector / rampConnector 同样阻断。
        for (section, tag) in [
            ("rdConnectors", "rdConnector"),
            ("rampConnectors", "rampConnector"),
        ] {
            let xml = SAMPLE.replace(
                r#"  <nonMotorizedVehicles>"#,
                &format!(
                    "  <{section}>\n    <{tag} nodeId=\"10\" fromEdge=\"1\" fromLane=\"2\" toEdge=\"2\" toLane=\"1\" length=\"1.0\" speed=\"30.0\" linkIndex=\"1\" shape=\"[0,0][0,0][0,0][0,0]\"/>\n  </{section}>\n  <nonMotorizedVehicles>"
                ),
            );
            let mut model = NetworkEditModel::from_text(&xml).expect("解析样本");
            let before = model.doc().clone();
            let err = model.set_lane_num(1, 1).unwrap_err();
            assert!(err.contains(tag), "{tag}: {err}");
            assert_eq!(model.doc(), &before);
            assert!(!model.dirty());
        }

        // 目标车道数非法、路段不存在：都拒绝且无副作用。
        let mut model = NetworkEditModel::from_text(&base).expect("解析样本");
        let before = model.doc().clone();
        assert!(model.set_lane_num(1, 0).is_err());
        assert!(model.set_lane_num(99, 3).is_err());
        assert_eq!(model.doc(), &before);
        assert!(!model.dirty());
    }

    #[test]
    fn lane_width_update_syncs_route_width_to_lane_sum() {
        let mut model = model();
        model
            .update_lane(
                1,
                2,
                LaneUpdate {
                    width: Some(4.5),
                    ..Default::default()
                },
            )
            .expect("改车道宽度");
        assert_eq!(
            model
                .doc()
                .section("routes")
                .unwrap()
                .child("route")
                .unwrap()
                .attr("width"),
            Some("8"),
            "3.5 + 4.5"
        );
        assert!((model.routes()[0].width - 8.0).abs() < 1e-9);
        // 不存在的车道：拒绝且不影响任何路段宽度。
        assert!(model
            .update_lane(
                2,
                1,
                LaneUpdate {
                    width: Some(9.0),
                    ..Default::default()
                },
            )
            .is_err());
        assert!((model.routes()[0].width - 8.0).abs() < 1e-9);
    }

    #[test]
    fn node_coords_update_touches_only_xyz_and_preserves_everything_else() {
        let xml = SAMPLE.replace(
            "  <routes>",
            r#"  <nodes>
    <node num="1" directionNum="4" tl="0" x="0.0" y="0.0" z="0.0" nodeName="N1" unknownNode="keep"/>
    <node num="2" directionNum="4" tl="1" nodeName="N2"/>
  </nodes>
  <routes>"#,
        );
        let mut model = NetworkEditModel::from_text(&xml).expect("解析含节点样本");
        assert_eq!(model.nodes().len(), 2);
        assert_eq!(model.nodes()[0], NodeEdit { num: 1, x: 0.0, y: 0.0, z: 0.0 });
        // 缺 x/y/z 的节点按 0.0 读取。
        assert_eq!(model.nodes()[1], NodeEdit { num: 2, x: 0.0, y: 0.0, z: 0.0 });

        model.update_node_coords(1, 12.5, -7.25, 3.0).expect("改节点 1 坐标");
        assert!(model.dirty());
        let nodes = model.doc().section("nodes").unwrap();
        let first = nodes.child("node").unwrap();
        assert_eq!(first.attr("x"), Some("12.5"));
        assert_eq!(first.attr("y"), Some("-7.25"));
        assert_eq!(first.attr("z"), Some("3"));
        // 其它属性与未知属性、属性顺序保持。
        assert_eq!(first.attr("unknownNode"), Some("keep"));
        assert_eq!(first.attr("nodeName"), Some("N1"));
        assert_eq!(first.attr("tl"), Some("0"));
        let keys: Vec<&str> = first.attrs.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys.first(), Some(&"num"));
        assert_eq!(keys.last(), Some(&"unknownNode"));
        // 未编辑的节点逐字节不变。
        let second = model
            .doc()
            .section("nodes")
            .unwrap()
            .children
            .iter()
            .filter_map(|n| match n {
                XmlNode::Element(e) if e.name == "node" => Some(e),
                _ => None,
            })
            .nth(1)
            .unwrap();
        assert_eq!(second.attr("x"), None, "未编辑节点不补写 x");
        assert_eq!(second.attr("nodeName"), Some("N2"));
        // 主库解析：节点数不变、type/tl 不受坐标影响。
        let out = std::env::temp_dir().join(format!(
            "liikesim_network_edit_node_{}.xml",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&out);
        model.save_and_validate(&out).expect("保存并验证");
        let net = load_network(&out).expect("主库读回");
        assert_eq!(net.nodes.len(), 2);
        let reloaded = NetworkEditModel::from_file(&out).expect("读回编辑模型");
        assert_eq!(reloaded.nodes()[0].x, 12.5);
        assert_eq!(reloaded.nodes()[0].y, -7.25);
        assert_eq!(reloaded.nodes()[0].z, 3.0);
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn node_coords_reject_unknown_node_and_non_finite_without_mutation() {
        let xml = SAMPLE.replace(
            "  <routes>",
            r#"  <nodes>
    <node num="1" tl="0" x="0.0" y="0.0" z="0.0"/>
  </nodes>
  <routes>"#,
        );
        let mut model = NetworkEditModel::from_text(&xml).expect("解析含节点样本");
        let before = model.doc().clone();
        for (x, y, z) in [
            (f64::NAN, 0.0, 0.0),
            (0.0, f64::INFINITY, 0.0),
            (0.0, 0.0, f64::NEG_INFINITY),
        ] {
            let err = model.update_node_coords(1, x, y, z).unwrap_err();
            assert!(err.contains("有限数"), "{err}");
        }
        let err = model.update_node_coords(99, 1.0, 2.0, 3.0).unwrap_err();
        assert!(err.contains("节点不存在"), "{err}");
        assert_eq!(model.doc(), &before);
        assert!(!model.dirty());
    }

    #[test]
    fn duplicate_node_num_is_rejected_when_reading() {
        let xml = SAMPLE.replace(
            "  <routes>",
            r#"  <nodes>
    <node num="1" tl="0" x="0.0" y="0.0" z="0.0"/>
    <node num="1" tl="1" x="1.0" y="1.0" z="1.0"/>
  </nodes>
  <routes>"#,
        );
        let err = NetworkEditModel::from_text(&xml).unwrap_err();
        assert!(err.contains("num 重复"), "{err}");
    }

    /// 真实路网（`runs/highM_decoded.xml`）5 条路段 / 11 条车道 / 6 条普通连接器的内联夹具。
    ///
    /// 只取几何相关字段，属性顺序与原文件一致；`shape`/`length` 是原版工具产出的真值。
    const HIGHM_GEOM_FIXTURE: &str = r#"<root>
  <routes>
    <route roadNo="1" laneNum="2" width="7.0" upNodeId="0" downNodeId="1" geom="[2612.13,1981.81,0;2821.36,1980.78,0]"/>
    <route roadNo="2" laneNum="3" width="10.5" upNodeId="1" downNodeId="2" geom="[2841.68,1982.57,0;2954.22,1982.50,0]"/>
    <route roadNo="3" laneNum="3" width="10.5" upNodeId="1" downNodeId="2" geom="[2968.22,1982.39,0;3080.56,1982.43,0]"/>
    <route roadNo="4" laneNum="2" width="7.0" upNodeId="2" downNodeId="0" geom="[3110.63,1980.58,0;3410.63,1980.58,0]"/>
    <route roadNo="5" laneNum="1" width="3.5" upNodeId="0" downNodeId="1" geom="[2666.74,2056.33,0;2803.34,1994.35,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" width="3.5" speed="30.0"/>
    <lane roadsegId="1" laneNo="2" width="3.5" speed="30.0"/>
    <lane roadsegId="2" laneNo="1" width="3.5" speed="30.0"/>
    <lane roadsegId="2" laneNo="2" width="3.5" speed="30.0"/>
    <lane roadsegId="2" laneNo="3" width="3.5" speed="30.0" inputLeftLine="100.0,S,WHITE;"/>
    <lane roadsegId="3" laneNo="1" width="3.5" speed="30.0"/>
    <lane roadsegId="3" laneNo="2" width="3.5" speed="30.0"/>
    <lane roadsegId="3" laneNo="3" width="3.5" speed="30.0"/>
    <lane roadsegId="4" laneNo="1" width="3.5" speed="30.0"/>
    <lane roadsegId="4" laneNo="2" width="3.5" speed="30.0"/>
    <lane roadsegId="5" laneNo="1" width="3.5" speed="30.0"/>
  </lanes>
  <connectors>
    <connector nodeId="2" fromEdge="3" fromLane="1" toEdge="4" toLane="1" length="30.07" speed="30.0" linkIndex="1" shape="[3080.562,1977.18][3080.561,1980.68][3110.63,1977.08][3110.63,1980.58]"/>
    <connector nodeId="2" fromEdge="3" fromLane="2" toEdge="4" toLane="2" length="30.07" speed="30.0" linkIndex="2" shape="[3080.561,1980.68][3080.559,1984.18][3110.63,1980.58][3110.63,1984.08]"/>
    <connector nodeId="2" fromEdge="3" fromLane="3" toEdge="4" toLane="2" length="30.29" speed="30.0" linkIndex="3" shape="[3080.559,1984.18][3080.558,1987.68][3110.63,1980.58][3110.63,1984.08]"/>
    <connector nodeId="1" fromEdge="5" fromLane="1" toEdge="2" toLane="3" length="40.27" speed="30.0" linkIndex="1" shape="[2802.617,1992.756][2804.063,1995.944][2841.681,1984.32][2841.683,1987.82]"/>
    <connector nodeId="1" fromEdge="1" fromLane="1" toEdge="2" toLane="1" length="20.33" speed="30.0" linkIndex="2" shape="[2821.343,1977.28][2821.36,1980.78][2841.677,1977.32][2841.679,1980.82]"/>
    <connector nodeId="1" fromEdge="1" fromLane="2" toEdge="2" toLane="2" length="20.32" speed="30.0" linkIndex="3" shape="[2821.36,1980.78][2821.377,1984.28][2841.679,1980.82][2841.681,1984.32]"/>
  </connectors>
</root>"#;

    fn parse_shape(text: &str) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        for part in text.split('[').skip(1) {
            let inner = part.split(']').next().unwrap_or("");
            let mut nums = inner.split(',').filter_map(|v| v.trim().parse::<f64>().ok());
            if let (Some(x), Some(y)) = (nums.next(), nums.next()) {
                out.push((x, y));
            }
        }
        out
    }

    #[test]
    fn connector_shape_and_length_match_original_highm_fixture() {
        let model = NetworkEditModel::from_text(HIGHM_GEOM_FIXTURE).expect("解析真实几何夹具");
        assert_eq!(model.connectors().len(), 6, "夹具 6 条普通 connector");
        for conn in model.connectors() {
            let (shape, length) = model
                .connector_shape_length(
                    conn.from_edge,
                    conn.from_lane,
                    conn.to_edge,
                    conn.to_lane,
                )
                .unwrap_or_else(|e| {
                    panic!(
                        "{}:{} → {}:{} 计算失败: {e}",
                        conn.from_edge, conn.from_lane, conn.to_edge, conn.to_lane
                    )
                });
            let expected = parse_shape(&conn.shape);
            let actual = parse_shape(&shape);
            assert_eq!(actual.len(), 4, "shape 必须是 4 点: {shape}");
            for (i, (exp, act)) in expected.iter().zip(actual.iter()).enumerate() {
                assert!(
                    (exp.0 - act.0).abs() <= 0.01 && (exp.1 - act.1).abs() <= 0.01,
                    "{}:{}→{}:{} 第 {} 点 {act:?} ≠ 原版 {exp:?}",
                    conn.from_edge, conn.from_lane, conn.to_edge, conn.to_lane, i + 1
                );
            }
            assert!(
                (conn.length - length).abs() <= 0.01,
                "{}:{}→{}:{} length {length} ≠ 原版 {}",
                conn.from_edge, conn.from_lane, conn.to_edge, conn.to_lane, conn.length
            );
        }
    }

    #[test]
    fn connector_uturn_branch_uses_quadratic_curve() {
        // 掉头：两条路段首尾相接但方向相反（angle > 175°）。
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" width="3.5" upNodeId="0" downNodeId="1" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" laneNum="1" width="3.5" upNodeId="1" downNodeId="0" geom="[100,0,0;0,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" width="3.5" speed="30.0"/>
    <lane roadsegId="2" laneNo="1" width="3.5" speed="30.0"/>
  </lanes>
  <connectors/>
</root>"#;
        let model = NetworkEditModel::from_text(xml).expect("解析掉头路网");
        let from_quad = model.lane_quad_for(1, 1).expect("from quad").0;
        let to_quad = model.lane_quad_for(2, 1).expect("to quad").0;
        let (branch, length) =
            connector_geom::path_length(&from_quad, &to_quad).expect("掉头长度");
        assert_eq!(branch, connector_geom::PathBranch::UTurn, "反向应走二次曲线支");
        assert!(length.is_finite() && length > 0.0, "length={length}");
        // 退化输入：零长路段报错不 panic。
        let degenerate = NetworkEditModel::from_text(
            &xml.replace("[0,0,0;100,0,0]", "[5,5,0;5,5,0]"),
        )
        .expect("解析退化路网");
        assert!(degenerate.connector_shape_length(1, 1, 2, 1).is_err());
    }

    #[test]
    fn add_remove_and_rebuild_connectors() {
        let mut model = NetworkEditModel::from_text(HIGHM_GEOM_FIXTURE).expect("解析夹具");
        // 4:1 → 2:1 不存在（节点 2 的 downNodeId=0）⇒ 拒绝且无副作用。
        let before = model.doc().clone();
        assert!(model.add_connector(4, 1, 2, 1).is_err());
        assert_eq!(model.doc(), &before);

        // 合法新增：3:2 → 4:1（同节点 2）。
        model.add_connector(3, 2, 4, 1).expect("新增连接器");
        assert_eq!(model.connectors().len(), 7);
        let added = model.connectors().last().unwrap().clone();
        assert_eq!(added.node_id, 2);
        assert_eq!(added.link_index, 4, "同节点最大 linkIndex(3) + 1");
        assert_eq!(parse_shape(&added.shape).len(), 4);
        assert!(model.dirty());

        // 保存并回读：主库能解析，shape 非空。
        let out = std::env::temp_dir().join(format!(
            "liikesim_network_edit_conn_{}.xml",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&out);
        model.save_and_validate(&out).expect("保存连接器路网");
        let net = load_network(&out).expect("主库读回");
        assert_eq!(net.connectors.len(), 7);
        let _ = std::fs::remove_file(&out);

        // 删除并重排 linkIndex：删掉 3:1 → 4:1（linkIndex 1），同节点 2 剩余重排 1..n。
        model
            .remove_connector(ConnectorKey {
                node_id: 2,
                from_edge: 3,
                from_lane: 1,
                to_edge: 4,
                to_lane: 1,
            })
            .expect("删除连接器");
        assert_eq!(model.connectors().len(), 6);
        let node2: Vec<i32> = model
            .connectors()
            .iter()
            .filter(|c| c.node_id == 2)
            .map(|c| c.link_index)
            .collect();
        assert_eq!(node2, vec![1, 2, 3], "同节点 linkIndex 重排为 1..n");
        // rdConnector 段不存在也不应被创建。
        assert!(model.doc().section("rdConnectors").is_none());

        // 重建：幂等（二次重建 DOM 文本相同）。
        model.rebuild_connectors().expect("重建");
        let once = model.doc().to_xml();
        model.rebuild_connectors().expect("二次重建");
        assert_eq!(model.doc().to_xml(), once, "重建应幂等");
    }

    #[test]
    fn rebuild_connectors_updates_shape_after_geometry_change() {
        let mut model = NetworkEditModel::from_text(HIGHM_GEOM_FIXTURE).expect("解析夹具");
        model.rebuild_connectors().expect("基线重建");
        let original_shape = model
            .connectors()
            .iter()
            .find(|c| c.from_edge == 1 && c.from_lane == 1)
            .map(|c| c.shape.clone())
            .unwrap();
        // 拉长路段 1 的末端 50 m：连接器 1:1 → 2:1 的形状必须变化。
        model
            .update_route(
                1,
                RouteUpdate {
                    geom: Some(vec![
                        RoutePoint { x: 2612.13, y: 1981.81, z: 0.0 },
                        RoutePoint { x: 2871.36, y: 1980.78, z: 0.0 },
                    ]),
                    ..Default::default()
                },
            )
            .expect("改几何");
        model.rebuild_connectors().expect("重建");
        let new_shape = model
            .connectors()
            .iter()
            .find(|c| c.from_edge == 1 && c.from_lane == 1)
            .map(|c| c.shape.clone())
            .unwrap();
        assert_ne!(new_shape, original_shape, "几何变化后 shape 必须重算");
        let x: f64 = parse_shape(&new_shape)[0].0;
        assert!((x - 2871.34).abs() < 0.05, "新 shape 起点应随路段末端移动: {new_shape}");
    }

    #[test]
    fn connector_ref_validation_rejects_out_of_range_lane() {
        let xml = HIGHM_GEOM_FIXTURE.replace(
            r#"<connector nodeId="2" fromEdge="3" fromLane="1" toEdge="4" toLane="1""#,
            r#"<connector nodeId="2" fromEdge="3" fromLane="9" toEdge="4" toLane="1""#,
        );
        let model = NetworkEditModel::from_text(&xml).expect("解析夹具");
        let err = model.validate_connector_refs().unwrap_err();
        assert!(err.contains("越界"), "{err}");
    }

    #[test]
    fn lane_decrease_drops_referencing_connectors_but_blocks_on_rd_ramp() {
        let mut model = NetworkEditModel::from_text(HIGHM_GEOM_FIXTURE).expect("解析夹具");
        // 3:1→4:1、3:2→4:2、3:3→4:2 引用路段 3 的 1/2/3 号车道；裁到 1 车道 ⇒ 删掉引用
        // 2、3 号车道的那两条，保留 3:1→4:1。
        let dropped = model
            .set_lane_num_dropping_connectors(3, 1)
            .expect("裁减并删连接器");
        assert_eq!(dropped.len(), 2, "被删连接器: {dropped:?}");
        assert!(dropped.iter().all(|k| k.from_edge == 3 && k.from_lane > 1));
        assert_eq!(model.connectors().len(), 4, "剩 3:1→4:1 与 1:*/2、5:1→2:3");
        assert!(model
            .connectors()
            .iter()
            .all(|c| !(c.from_edge == 3 && c.from_lane > 1)));
        let route3 = model.routes().iter().find(|r| r.road_no == 3).unwrap();
        assert_eq!(route3.lane_num, 1);
        model.validate_connector_refs().expect("删除后引用合法");
        assert!(model.dirty());

        // rdConnector 引用被裁车道 ⇒ 阻断且整票无副作用。
        let xml = HIGHM_GEOM_FIXTURE.replace(
            "  <connectors>",
            r#"  <rdConnectors><rdConnector nodeId="2" fromEdge="3" fromLane="3" toEdge="4" toLane="1" length="1.0" speed="30.0" linkIndex="1" shape="[0,0][0,0][0,0][0,0]"/></rdConnectors>
  <connectors>"#,
        );
        let mut blocked = NetworkEditModel::from_text(&xml).expect("解析含 rdConnector 夹具");
        let before = blocked.doc().clone();
        let err = blocked.set_lane_num_dropping_connectors(3, 2).unwrap_err();
        assert!(err.contains("rdConnector"), "{err}");
        assert_eq!(blocked.doc(), &before);
        assert!(!blocked.dirty());

        // rampConnector 同理。
        let xml = HIGHM_GEOM_FIXTURE.replace(
            "  <connectors>",
            r#"  <rampConnectors><rampConnector nodeId="2" fromEdge="3" fromLane="3" toEdge="4" toLane="1" length="1.0" speed="30.0" linkIndex="1" shape="[0,0][0,0][0,0][0,0]"/></rampConnectors>
  <connectors>"#,
        );
        let mut blocked = NetworkEditModel::from_text(&xml).expect("解析含 rampConnector 夹具");
        assert!(blocked
            .set_lane_num_dropping_connectors(3, 2)
            .unwrap_err()
            .contains("rampConnector"));
    }

    #[test]
    fn inner_lane_modes_remap_connector_lane_numbers() {
        let mut model = NetworkEditModel::from_text(HIGHM_GEOM_FIXTURE).expect("解析夹具");
        // 内侧增：2 号路段 3 → 4，既有车道号整体 +1，连接器车道号同步。
        model
            .set_lane_num_mode(2, 4, LaneChangeMode::InnerIncrease)
            .expect("内侧增");
        assert_eq!(model.routes().iter().find(|r| r.road_no == 2).unwrap().lane_num, 4);
        let lanes2: Vec<(i32, String)> = model
            .lanes()
            .iter()
            .filter(|l| l.road_no == 2)
            .map(|l| (l.lane_no, l.input_left_line.clone()))
            .collect();
        assert_eq!(
            lanes2,
            vec![
                (1, String::new()),
                (2, String::new()),
                (3, String::new()),
                (4, "100.0,S,WHITE;".to_string()),
            ],
            "原 3 号车道（带实线属性）平移到 4，新车道无实线"
        );
        let lane_of = |from_lane: i32| -> i32 {
            model
                .connectors()
                .iter()
                .find(|c| c.from_edge == 1 && c.from_lane == from_lane)
                .map(|c| c.to_lane)
                .unwrap()
        };
        assert_eq!(lane_of(1), 2, "1:1→2:1 平移到 2:2");
        assert_eq!(lane_of(2), 3, "1:2→2:2 平移到 2:3");
        let five = model
            .connectors()
            .iter()
            .find(|c| c.from_edge == 5)
            .expect("5:1→2:3 仍在");
        assert_eq!(five.to_lane, 4, "5:1→2:3 平移到 2:4");
        model.validate_connector_refs().expect("内侧增后引用合法");

        // 内侧减：4 → 2（删 laneNo 1..=2），引用被删车道的连接器删除，其余车道号 -2。
        let dropped = model
            .set_lane_num_mode(2, 2, LaneChangeMode::InnerDecrease)
            .expect("内侧减");
        assert_eq!(dropped.len(), 1, "只删引用 1/2 号车道的那条: {dropped:?}");
        assert_eq!(dropped[0].to_lane, 2, "1:1→2:2 被删");
        let lanes2: Vec<i32> = model
            .lanes()
            .iter()
            .filter(|l| l.road_no == 2)
            .map(|l| l.lane_no)
            .collect();
        assert_eq!(lanes2, vec![1, 2], "剩余车道重新编号为 1..2");
        let five = model
            .connectors()
            .iter()
            .find(|c| c.from_edge == 5)
            .expect("5:1 连接器仍在");
        assert_eq!(five.to_lane, 2, "2:4 平移到 2:2");
        assert_eq!(
            model
                .lanes()
                .iter()
                .find(|l| l.road_no == 2 && l.lane_no == 2)
                .unwrap()
                .input_left_line,
            "100.0,S,WHITE;",
            "实线属性随车道平移保留"
        );
        model.validate_connector_refs().expect("内侧减后引用合法");

        // 保存并回读：主库可解析。
        let out = std::env::temp_dir().join(format!(
            "liikesim_network_edit_inner_{}.xml",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&out);
        model.save_and_validate(&out).expect("保存内侧调整结果");
        assert!(load_network(&out).is_ok());
        let _ = std::fs::remove_file(&out);

        // 方向不匹配 / 路段不存在 / 存在 rdConnector 引用 ⇒ 拒绝且无副作用。
        let mut model = NetworkEditModel::from_text(HIGHM_GEOM_FIXTURE).expect("解析夹具");
        let before = model.doc().clone();
        assert!(model
            .set_lane_num_mode(2, 4, LaneChangeMode::InnerDecrease)
            .is_err());
        assert!(model
            .set_lane_num_mode(99, 4, LaneChangeMode::InnerIncrease)
            .is_err());
        let xml = HIGHM_GEOM_FIXTURE.replace(
            "  <connectors>",
            r#"  <rdConnectors><rdConnector nodeId="2" fromEdge="2" fromLane="1" toEdge="3" toLane="1" length="1.0" speed="30.0" linkIndex="1" shape="[0,0][0,0][0,0][0,0]"/></rdConnectors>
  <connectors>"#,
        );
        let mut blocked = NetworkEditModel::from_text(&xml).expect("解析含 rdConnector 夹具");
        let blocked_before = blocked.doc().clone();
        let err = blocked
            .set_lane_num_mode(2, 4, LaneChangeMode::InnerIncrease)
            .unwrap_err();
        assert!(err.contains("rdConnector"), "{err}");
        assert_eq!(blocked.doc(), &blocked_before);
        assert_eq!(model.doc(), &before);
        assert!(!model.dirty());
    }

    #[test]
    fn unified_lane_engine_reindexes_inner_connectors_and_updates_width() {
        let mut model = NetworkEditModel::from_text(HIGHM_GEOM_FIXTURE).expect("解析夹具");
        let dropped = model
            .set_lane_num_mode(2, 1, LaneChangeMode::InnerDecrease)
            .expect("内侧减到 1 车道");
        assert_eq!(dropped.len(), 2, "被删连接器: {dropped:?}");
        let route2 = model.routes().iter().find(|r| r.road_no == 2).unwrap();
        assert_eq!(route2.lane_num, 1);
        assert!((route2.width - 3.5).abs() < 1e-9, "宽度和随剩余车道同步");
        let node1: Vec<_> = model
            .connectors()
            .iter()
            .filter(|c| c.node_id == 1)
            .collect();
        assert_eq!(node1.len(), 1);
        assert_eq!(node1[0].from_edge, 5);
        assert_eq!(node1[0].to_edge, 2);
        assert_eq!(node1[0].to_lane, 1, "原 2:3 平移到 2:1");
        assert_eq!(
            node1[0].link_index, 1,
            "删除普通连接器后同节点 linkIndex 统一重排 1..n"
        );
        model.validate_connector_refs().expect("删除后引用合法");
    }

    #[test]
    fn default_network_if_present_loads_edits_and_saves() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("runs/highM_decoded.xml");
        if !path.is_file() {
            return;
        }
        let mut model = NetworkEditModel::from_file(&path).expect("读取默路网编辑模型");
        assert!(!model.routes().is_empty());
        assert!(!model.lanes().is_empty());
        let lane = model.lanes()[0].clone();
        model
            .update_lane(
                lane.road_no,
                lane.lane_no,
                LaneUpdate {
                    speed: Some(lane.speed + 1.0),
                    ..Default::default()
                },
            )
            .expect("修改第一条车道速度");
        let out = std::env::temp_dir().join(format!(
            "liikesim_network_edit_default_{}.xml",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&out);
        model.save_and_validate(&out).expect("保存并验证");
        let loaded = NetworkEditModel::from_file(&out).expect("读回");
        assert_eq!(loaded.lanes()[0].speed, lane.speed + 1.0);
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn save_and_validate_writes_file_under_original_wrapping() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!("liikesim_network_edit_{}.xml", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut model = model();
        model
            .update_route(
                1,
                RouteUpdate {
                    name: Some("保存测试".to_string()),
                    ..Default::default()
                },
            )
            .expect("更新");
        model.save_and_validate(&path).expect("写回并验证");
        assert!(!model.dirty());
        let raw = std::fs::read_to_string(&path).expect("读文件");
        assert!(raw.starts_with('<'));
        let loaded = NetworkEditModel::from_file(&path).expect("读回模型");
        assert_eq!(loaded.routes()[0].name, "保存测试");

        // base64 包装来源：写回仍是 base64
        let wrapped_text = crate::network::base64_util::encode(SAMPLE.as_bytes());
        let mut wrapped = NetworkEditModel::from_text(&wrapped_text).expect("base64 模型");
        let path2 = dir.join(format!("liikesim_network_edit_b64_{}.xml", std::process::id()));
        let _ = std::fs::remove_file(&path2);
        wrapped.save_to(&path2).expect("写回 base64");
        let raw2 = std::fs::read_to_string(&path2).expect("读文件2");
        assert!(!raw2.trim_start().starts_with('<'));
        let again = NetworkEditModel::from_file(&path2).expect("读回 base64");
        assert!(again.doc().wrapped());
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&path2);
    }

    const EXTRA_SAMPLE: &str = r#"<root>
  <routes>
    <route roadNo="1" capacity="1000" name="主路" desp="" laneNum="2" length="100.0" width="7.0" roadLevel="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="30.0" width="3.5" nodeId="10"/>
    <lane roadsegId="1" laneNo="2" speed="30.0" width="3.5" nodeId="10"/>
  </lanes>
  <carInputs>
    <carInput startTime="0" endTime="900" roadNo="1" cino="1" ciName="车辆输入1" volume="438" nodeId="1" bigCarRatio="0%" midCarRatio="0%" smallCarRatio="100%" extra="keep"><vehicleProperties><vehicleProperty id="3" className="家用小轿车" ratio="100.0%" loadOBU="true"/></vehicleProperties></carInput>
  </carInputs>
  <signalTimings>
    <signalTiming nodeId="10" phaseNo="1" phaseName="东西" phaseState="GGG" pedPhaseState="" nxtPhaseState="2" phaseDuration="20" offset="0"/>
    <signalTiming nodeId="10" phaseNo="2" phaseName="南北" phaseState="rGG" pedPhaseState="r" nxtPhaseState="1" phaseDuration="30" offset="2"/>
  </signalTimings>
  <dataCapturePoints>
    <capturePoint roadNo="1" laneNo="1" dcNo="7" dcName="测试采集点7" location="50.0" nodeId="1"/>
  </dataCapturePoints>
</root>"#;

    fn extra_model() -> NetworkEditModel {
        NetworkEditModel::from_text(EXTRA_SAMPLE).expect("解析扩展样本")
    }

    /// 更新、删除首行、删除末行快照。末行删除连同未知兄弟一起删段。
    #[test]
    fn legacy_sections_preserve_edit_and_last_row_xml_bytes() {
        const EXPECTED: [&str; 3] = [
            r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="20" width="3.5"/>
  </lanes>
  <carInputs>
    <x/>
    <carInput cino="1" roadNo="1" extra="v" startTime="0" endTime="0" ciName="A&amp;B" volume="0" nodeId="0" bigCarRatio="" midCarRatio="" smallCarRatio=" 50% ">
      <vehicleProperties/>
    </carInput>
  </carInputs>
  <dataCapturePoints>
    <capturePoint dcNo="1" roadNo="1" laneNo="1" dcName="测点" location="0" nodeId="0"/>
    <x/>
  </dataCapturePoints>
  <signalTimings>
    <x/>
    <signalTiming nodeId="1" phaseNo="1" phaseName="P" phaseState="" pedPhaseState="" nxtPhaseState="0" phaseDuration="0" offset="0"/>
  </signalTimings>
</root>
"#,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="20" width="3.5"/>
  </lanes>
  <carInputs>
    <x/>
    <carInput startTime="0" endTime="0" roadNo="1" cino="2" ciName="A&amp;B" volume="0" nodeId="0" bigCarRatio="" midCarRatio="" smallCarRatio=" 50% "/>
  </carInputs>
  <dataCapturePoints>
    <x/>
    <capturePoint dcNo="2" dcName="测点" location="0" nodeId="0" roadNo="1" laneNo="1"/>
  </dataCapturePoints>
  <signalTimings>
    <x/>
    <signalTiming nodeId="1" phaseNo="2" phaseName="P" phaseState="" pedPhaseState="" nxtPhaseState="0" phaseDuration="0" offset="0"/>
  </signalTimings>
</root>
"#,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="20" width="3.5"/>
  </lanes>
</root>
"#,
        ];
        fn check(m: &NetworkEditModel, index: usize) {
            assert!(m.dirty());
            let xml = m.doc().to_xml();
            assert_eq!(xml, EXPECTED[index]);
            let reopened = NetworkEditModel::from_text(&xml).unwrap();
            assert_eq!(reopened.car_inputs(), m.car_inputs());
            assert_eq!(reopened.capture_points(), m.capture_points());
            assert_eq!(reopened.signal_timings(), m.signal_timings());
        }

        let xml = concat!(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes>"#,
            r#"<lanes><lane roadsegId="1" laneNo="1" speed="20" width="3.5"/></lanes>"#,
            r#"<carInputs><x/><carInput cino="1" roadNo="1" extra="v"><vehicleProperties/></carInput></carInputs>"#,
            r#"<dataCapturePoints><capturePoint dcNo="1" roadNo="1" laneNo="1"/><x/></dataCapturePoints>"#,
            r#"<signalTimings><x/><signalTiming nodeId="1" phaseNo="1"/></signalTimings></root>"#,
        );
        let mut m = NetworkEditModel::from_text(xml).unwrap();
        let mut c = m.car_inputs()[0].clone();
        let mut p = m.capture_points()[0].clone();
        let mut s = m.signal_timings()[0].clone();
        c.ci_name = "A&B".into();
        c.small_car_ratio = " 50% ".into();
        p.dc_name = "测点".into();
        s.phase_name = "P".into();
        m.update_car_input(0, c.clone()).unwrap();
        m.update_capture_point(0, p.clone()).unwrap();
        m.update_signal_timing(0, s.clone()).unwrap();
        check(&m, 0);
        c.cino = 2;
        p.dc_no = 2;
        s.phase_no = 2;
        m.add_car_input(c.clone()).unwrap();
        m.add_capture_point(p.clone()).unwrap();
        m.add_signal_timing(s.clone()).unwrap();
        m.remove_car_input(0).unwrap();
        m.remove_capture_point(0).unwrap();
        m.remove_signal_timing(0).unwrap();
        check(&m, 1);
        m.remove_car_input(0).unwrap();
        m.remove_capture_point(0).unwrap();
        m.remove_signal_timing(0).unwrap();
        check(&m, 2);
    }

    /// 车辆输入的数值首错顺序与写回顺序不同，缺失合法，非法值不可吞掉。
    #[test]
    fn car_input_reports_first_invalid_field_in_read_order() {
        let names = ["cino", "roadNo", "nodeId", "startTime", "endTime", "volume"];
        for (i, first) in names.iter().enumerate() {
            let attrs = names[i..].iter()
                .map(|key| format!(r#"{key}="x""#))
                .collect::<Vec<_>>()
                .join(" ");
            let xml = format!("<root><carInputs><carInput {attrs}/></carInputs></root>");
            let err = NetworkEditModel::from_text(&xml).err().expect("应拒绝非法数值");
            let kind = if i < 3 { "整数" } else { "数值" };
            assert_eq!(err, format!(r#"<carInput> 属性 {first} 不是{kind}: "x""#));
        }
    }

    #[test]
    fn reads_car_input_capture_point_and_signal_timing_views() {
        let model = extra_model();
        assert!(!model.dirty());
        assert_eq!(model.car_inputs().len(), 1);
        let ci = &model.car_inputs()[0];
        assert_eq!((ci.cino, ci.ci_name.as_str(), ci.road_no), (1, "车辆输入1", 1));
        assert_eq!((ci.start_time, ci.end_time, ci.volume), (0.0, 900.0, 438.0));
        assert_eq!(ci.small_car_ratio, "100%");
        assert_eq!(model.capture_points().len(), 1);
        assert_eq!(model.capture_points()[0].dc_no, 7);
        assert_eq!(model.capture_points()[0].location, 50.0);
        assert_eq!(model.signal_timings().len(), 2);
        assert_eq!(model.signal_timings()[1].phase_duration, 30);
        assert_eq!(model.signal_timings()[1].next_phase, 1);
        assert_eq!(model.signal_timings()[1].ped_phase_state, "r");
    }

    #[test]
    fn updates_new_tables_preserving_nested_vehicle_properties_and_unknown_attrs() {
        let mut model = extra_model();
        let mut ci = model.car_inputs()[0].clone();
        ci.volume = 600.0;
        ci.end_time = 1200.0;
        model.update_car_input(0, ci).expect("更新车辆输入");
        let mut cp = model.capture_points()[0].clone();
        cp.location = 80.0;
        cp.dc_name = "改名".to_string();
        model.update_capture_point(0, cp).expect("更新采集点");
        let mut st = model.signal_timings()[0].clone();
        st.phase_duration = 25;
        st.offset = 3;
        model.update_signal_timing(0, st).expect("更新配时");
        assert!(model.dirty());
        let xml = model.doc().to_xml();
        assert!(xml.contains("volume=\"600\""), "{xml}");
        assert!(xml.contains("endTime=\"1200\""), "{xml}");
        assert!(xml.contains("<vehicleProperty") && xml.contains("extra=\"keep\""), "嵌套车型与未知属性必须保留: {xml}");
        assert!(xml.contains("location=\"80\"") && xml.contains("dcName=\"改名\""), "{xml}");
        assert!(xml.contains("phaseDuration=\"25\"") && xml.contains("offset=\"3\""), "{xml}");
    }

    #[test]
    fn adds_and_removes_new_tables_creating_and_dropping_sections() {
        let mut model = model(); // SAMPLE 没有 carInputs / dataCapturePoints / signalTimings
        assert!(model.car_inputs().is_empty());
        assert!(model.doc().section("carInputs").is_none());

        model
            .add_car_input(CarInputEdit {
                cino: 2,
                ci_name: "新增输入".to_string(),
                road_no: 2,
                node_id: 1,
                start_time: 0.0,
                end_time: 300.0,
                volume: 120.0,
                big_car_ratio: "0%".to_string(),
                mid_car_ratio: "0%".to_string(),
                small_car_ratio: "100%".to_string(),
            })
            .expect("新增车辆输入");
        model
            .add_capture_point(CapturePointEdit {
                dc_no: 9,
                dc_name: "采集9".to_string(),
                location: 30.0,
                node_id: 0,
                road_no: 1,
                lane_no: 2,
            })
            .expect("新增采集点");
        model
            .add_signal_timing(SignalTimingEdit {
                node_id: 10,
                phase_no: 1,
                phase_name: "东西".to_string(),
                phase_state: "GGG".to_string(),
                ped_phase_state: String::new(),
                next_phase: 1,
                phase_duration: 15,
                offset: 0,
            })
            .expect("新增配时");
        let xml = model.doc().to_xml();
        assert!(xml.contains("<carInputs>") && xml.contains("cino=\"2\""), "{xml}");
        assert!(xml.contains("<dataCapturePoints>") && xml.contains("dcNo=\"9\""), "{xml}");
        assert!(xml.contains("<signalTimings>") && xml.contains("phaseDuration=\"15\""), "{xml}");

        let reopened = NetworkEditModel::from_text(&xml).unwrap();
        assert_eq!(reopened.car_inputs(), model.car_inputs());
        assert_eq!(reopened.capture_points(), model.capture_points());
        assert_eq!(reopened.signal_timings(), model.signal_timings());

        model.remove_car_input(0).expect("删除车辆输入");
        model.remove_capture_point(0).expect("删除采集点");
        model.remove_signal_timing(0).expect("删除配时");
        let xml = model.doc().to_xml();
        assert!(!xml.contains("carInputs"), "删空后应移除空段: {xml}");
        assert!(!xml.contains("dataCapturePoints"), "{xml}");
        assert!(!xml.contains("signalTimings"), "{xml}");
        assert!(model.car_inputs().is_empty() && model.capture_points().is_empty() && model.signal_timings().is_empty());
    }

    #[test]
    fn rejects_invalid_values_for_new_tables_without_side_effects() {
        let mut model = extra_model();
        let before = model.doc().to_xml();
        // 车辆输入：重复 cino / end < start / 不存在路段
        let base = model.car_inputs()[0].clone();
        assert_eq!(model.add_car_input(base.clone()).unwrap_err(), "车辆输入 cino 重复: 1");
        let mut bad_time = base.clone();
        bad_time.cino = 5;
        bad_time.end_time = 100.0;
        bad_time.start_time = 200.0;
        assert_eq!(
            model.add_car_input(bad_time).unwrap_err(),
            "车辆输入 endTime(100) 必须为有限数且不早于 startTime(200)"
        );
        let mut bad_road = base.clone();
        bad_road.cino = 6;
        bad_road.road_no = 99;
        assert_eq!(model.add_car_input(bad_road).unwrap_err(), "车辆输入引用不存在的路段: 99");
        // 采集点：重复 dcNo / 不存在车道 / 负位置
        let cp = model.capture_points()[0].clone();
        assert_eq!(model.add_capture_point(cp.clone()).unwrap_err(), "采集点编号 dcNo 重复: 7");
        let mut bad_lane = cp.clone();
        bad_lane.dc_no = 8;
        bad_lane.lane_no = 9;
        assert_eq!(model.add_capture_point(bad_lane).unwrap_err(), "采集点引用不存在的车道: 1/9");
        let mut bad_loc = cp.clone();
        bad_loc.dc_no = 9;
        bad_loc.location = -1.0;
        assert_eq!(model.add_capture_point(bad_loc).unwrap_err(), "采集点 location 必须为有限非负数: -1");
        // 信号配时：重复 (nodeId, phaseNo) / 负时长
        let st = model.signal_timings()[0].clone();
        assert_eq!(model.add_signal_timing(st.clone()).unwrap_err(), "信号配时 (nodeId=10, phaseNo=1) 重复");
        let mut bad_dur = st.clone();
        bad_dur.phase_no = 3;
        bad_dur.phase_duration = -5;
        assert_eq!(model.add_signal_timing(bad_dur).unwrap_err(), "信号配时 phaseDuration 不能为负: -5");
        assert!(!model.dirty());
        // 失败路径无副作用
        assert_eq!(model.doc().to_xml(), before);
        assert_eq!(model.car_inputs().len(), 1);
        assert_eq!(model.capture_points().len(), 1);
        assert_eq!(model.signal_timings().len(), 2);
    }

    #[test]
    fn saved_new_tables_roundtrip_and_load_network_sees_car_input() {
        let mut model = extra_model();
        let mut ci = model.car_inputs()[0].clone();
        ci.volume = 777.0;
        model.update_car_input(0, ci).expect("更新");
        let dir = std::env::temp_dir();
        let path = dir.join(format!("liikesim_network_edit_extra_{}.xml", std::process::id()));
        let _ = std::fs::remove_file(&path);
        model.save_and_validate(&path).expect("写回并验证");
        let net = crate::network::load_network(&path).expect("主库解析写回文件");
        assert_eq!(net.car_inputs.len(), 1);
        assert_eq!(net.car_inputs[0].volume, 777.0);
        assert_eq!(net.end_time, 900.0);
        assert_eq!(net.signal_phases.len(), 2);
        assert_eq!(net.capture_points.len(), 1);
        let loaded = NetworkEditModel::from_file(&path).expect("读回模型");
        assert_eq!(loaded.car_inputs()[0].volume, 777.0);
        assert_eq!(loaded.signal_timings().len(), 2);
        assert_eq!(loaded.capture_points()[0].dc_no, 7);
        let _ = std::fs::remove_file(&path);
    }

    /// 真实原版独立配时样例（来源 `F:\rs\_work\roadnet_decoded\example_timing_zl.decoded.xml`；
    /// 无 `pedPhaseState` 属性、8 条信号配时）。
    const REAL_TIMING_XML: &str =
        include_str!("../tools/golden/timing_xml/example_timing_zl.xml");

    #[test]
    fn imports_real_original_timing_xml_and_round_trips() {
        let mut source = model();
        assert!(source.signal_timings().is_empty());
        assert_eq!(
            source.export_signal_timing_xml(),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<root>\n  <signalTimings/>\n</root>\n"
        );
        let count = source
            .import_signal_timings_xml(REAL_TIMING_XML)
            .expect("导入真实原版配时样例");
        assert_eq!(count, 8);
        assert!(source.dirty(), "成功导入应标脏");
        let timings = source.signal_timings();
        assert_eq!(timings.len(), 8);
        let expected_names = ["1", "2", "3", "4", "5", "6", "7", "8"];
        let expected_states = [
            "GGGRRRRRRRRRRRGGGRRRRRRRRRRR",
            "YYYRRRRRRRRRRRYYYRRRRRRRRRRR",
            "RRRGGGGGRRRRRRRRRGGGGGRRRRRR",
            "RRRYYYYYRRRRRRRRRYYYYYRRRRRR",
            "RRRRRRRGGGGRRRRRRRRRRGGGGRRR",
            "RRRRRRRYYYYRRRRRRRRRRYYYYRRR",
            "RRRRRRRRRRRGGGRRRRRRRRRRRGGG",
            "RRRRRRRRRRRYYYRRRRRRRRRRRYYY",
        ];
        let expected_durations = [24, 4, 24, 4, 24, 4, 24, 4];
        let expected_next = [2, 3, 4, 5, 6, 7, 8, 1];
        for (index, timing) in timings.iter().enumerate() {
            assert_eq!(timing.node_id, 1);
            assert_eq!(timing.phase_no, index as i32 + 1);
            assert_eq!(timing.phase_name, expected_names[index]);
            assert_eq!(timing.phase_state, expected_states[index]);
            assert_eq!(timing.ped_phase_state, "", "样例缺 pedPhaseState 时应回落空串");
            assert_eq!(timing.next_phase, expected_next[index]);
            assert_eq!(timing.phase_duration, expected_durations[index]);
            assert_eq!(timing.offset, 0);
        }
        assert_eq!(source.doc().to_xml().matches("<signalTiming ").count(), 8);
        let embedded = NetworkEditModel::from_text(&source.doc().to_xml()).unwrap();
        assert_eq!(embedded.signal_timings(), timings);

        // 导出→再导入：语义往返一致
        let exported = source.export_signal_timing_xml();
        assert!(exported.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<root>\n"));
        assert!(exported.contains("  <signalTimings>\n    <signalTiming "));
        assert!(exported.contains("pedPhaseState=\"\""));
        let mut target = model();
        let imported = target
            .import_signal_timings_xml(&exported)
            .expect("导入导出结果");
        assert_eq!(imported, 8);
        assert_eq!(target.signal_timings(), source.signal_timings());
    }

    #[test]
    fn signal_timing_xml_escapes_and_round_trips_special_characters() {
        let mut source = model();
        let input = r#"<root><signalTimings><signalTiming nodeId="3" phaseNo="2" phaseName="A &amp; B &lt;&quot;X&quot;&gt; &apos;q&apos;" phaseState="G&amp;R" nxtPhaseState="1" phaseDuration="7"/></signalTimings></root>"#;
        assert_eq!(source.import_signal_timings_xml(input).expect("导入转义样例"), 1);
        let embedded = NetworkEditModel::from_text(&source.doc().to_xml()).unwrap();
        assert_eq!(embedded.signal_timings(), source.signal_timings());
        let timing = &source.signal_timings()[0];
        assert_eq!(timing.phase_name, "A & B <\"X\"> 'q'");
        assert_eq!(timing.phase_state, "G&R");
        assert_eq!(timing.ped_phase_state, "");
        assert_eq!(timing.offset, 0);
        let exported = source.export_signal_timing_xml();
        // 双引号属性里的单引号无需转义；其余四字符用 XML 实体（与 network_doc::escape_attr 同源）。
        assert!(
            exported.contains(
                "phaseName=\"A &amp; B &lt;&quot;X&quot;&gt; 'q'\""
            ),
            "{exported}"
        );
        assert!(exported.contains("phaseState=\"G&amp;R\""), "{exported}");
        assert!(exported.contains("pedPhaseState=\"\"") && exported.contains("offset=\"0\""));
        let mut again = model();
        again.import_signal_timings_xml(&exported).expect("往返导入");
        assert_eq!(again.signal_timings(), source.signal_timings());

        // XML 属性值规范化：裸换行/制表符必须写成字符引用，否则原版解析后会被折成空格。
        let whitespace_input = r#"<root><signalTimings><signalTiming nodeId="4" phaseNo="1" phaseName="A&#10;B" phaseState="G&#9;R" nxtPhaseState="2" phaseDuration="10"/></signalTimings></root>"#;
        assert_eq!(
            source
                .import_signal_timings_xml(whitespace_input)
                .expect("导入含换行/制表的属性"),
            1
        );
        assert_eq!(source.signal_timings()[0].phase_name, "A\nB");
        assert_eq!(source.signal_timings()[0].phase_state, "G\tR");
        let ws_exported = source.export_signal_timing_xml();
        assert!(
            ws_exported.contains("phaseName=\"A&#10;B\""),
            "{ws_exported}"
        );
        assert!(
            ws_exported.contains("phaseState=\"G&#9;R\""),
            "{ws_exported}"
        );
        assert!(!ws_exported.contains("phaseName=\"A\nB\""), "{ws_exported}");
        let mut ws_again = model();
        ws_again
            .import_signal_timings_xml(&ws_exported)
            .expect("换行/制表属性往返导入");
        assert_eq!(ws_again.signal_timings(), source.signal_timings());
    }

    #[test]
    fn signal_timing_xml_import_accepts_base64_and_full_network_and_preserves_other_sections() {
        let mut source = extra_model();
        let timings_before = source.signal_timings().to_vec();
        assert_eq!(timings_before.len(), 2);
        // 整份路网 XML（含其它段）只读取 <signalTimings>，替换表并保留其它段。
        let count = source
            .import_signal_timings_xml(EXTRA_SAMPLE)
            .expect("整份路网 XML 导入配时");
        assert_eq!(count, 2);
        assert_eq!(source.signal_timings(), timings_before.as_slice());
        let xml = source.doc().to_xml();
        assert!(xml.contains("<carInputs>") && xml.contains("<dataCapturePoints>"), "{xml}");
        assert!(xml.contains("<routes>") && xml.contains("<lanes>"), "{xml}");

        let wrapped = crate::network::base64_util::encode(REAL_TIMING_XML.as_bytes());
        let mut from_b64 = model();
        assert_eq!(
            from_b64
                .import_signal_timings_xml(&wrapped)
                .expect("base64 包装配时 XML 导入"),
            8
        );
        assert_eq!(from_b64.signal_timings()[0].phase_state, "GGGRRRRRRRRRRRGGGRRRRRRRRRRR");
        assert_eq!(from_b64.signal_timings().len(), 8);

        // 用含未知段的文档确认导入只替换 <signalTimings> 段。
        let with_unknown = r#"<root><unknownSection keep="yes"><x/></unknownSection><signalTimings><signalTiming nodeId="9" phaseNo="1" phaseName="old" phaseState="G" pedPhaseState="" nxtPhaseState="1" phaseDuration="5" offset="0"/></signalTimings><routes/></root>"#;
        let mut doc_model = NetworkEditModel::from_text(with_unknown).expect("解析含未知段文档");
        assert_eq!(
            doc_model
                .import_signal_timings_xml(REAL_TIMING_XML)
                .expect("导入替换配时段"),
            8
        );
        let out = doc_model.doc().to_xml();
        assert!(out.contains("<unknownSection keep=\"yes\">"), "{out}");
        assert!(!out.contains("phaseName=\"old\""), "{out}");
    }

    #[test]
    fn signal_timing_xml_import_rejects_invalid_inputs_without_side_effects() {
        let mut model = extra_model();
        let before_xml = model.doc().to_xml();
        let before_timings = model.signal_timings().to_vec();
        assert_eq!(before_timings[0].node_id, 10);
        assert_eq!(before_timings[0].phase_no, 1);
        let before_dirty = model.dirty();
        let valid_row = r#"<signalTiming nodeId="1" phaseNo="1" phaseName="a" phaseState="G" nxtPhaseState="2" phaseDuration="10" offset="0"/>"#;
        let invalid_cases: Vec<(&str, String)> = vec![
            (
                "缺 nxtPhaseState",
                r#"<root><signalTimings><signalTiming nodeId="1" phaseNo="1" phaseName="a" phaseState="G" phaseDuration="10"/></signalTimings></root>"#.to_string(),
            ),
            (
                "缺 phaseName",
                r#"<root><signalTimings><signalTiming nodeId="1" phaseNo="1" phaseState="G" nxtPhaseState="2" phaseDuration="10"/></signalTimings></root>"#.to_string(),
            ),
            (
                "缺 phaseDuration",
                r#"<root><signalTimings><signalTiming nodeId="1" phaseNo="1" phaseName="a" phaseState="G" nxtPhaseState="2"/></signalTimings></root>"#.to_string(),
            ),
            (
                "非整数 phaseDuration",
                r#"<root><signalTimings><signalTiming nodeId="1" phaseNo="1" phaseName="a" phaseState="G" nxtPhaseState="2" phaseDuration="abc"/></signalTimings></root>"#.to_string(),
            ),
            (
                "重复 (nodeId, phaseNo)",
                format!(
                    "<root><signalTimings>{valid_row}{valid_row}</signalTimings></root>"
                ),
            ),
            (
                "负 phaseDuration",
                r#"<root><signalTimings><signalTiming nodeId="1" phaseNo="1" phaseName="a" phaseState="G" nxtPhaseState="2" phaseDuration="-1"/></signalTimings></root>"#.to_string(),
            ),
            (
                "负 offset",
                r#"<root><signalTimings><signalTiming nodeId="1" phaseNo="1" phaseName="a" phaseState="G" nxtPhaseState="2" phaseDuration="1" offset="-2"/></signalTimings></root>"#.to_string(),
            ),
            (
                "nodeId 为 0",
                r#"<root><signalTimings><signalTiming nodeId="0" phaseNo="1" phaseName="a" phaseState="G" nxtPhaseState="2" phaseDuration="1"/></signalTimings></root>"#.to_string(),
            ),
            (
                "非 signalTiming 子元素",
                "<root><signalTimings><foo/></signalTimings></root>".to_string(),
            ),
            (
                "信号配时段为空",
                "<root><signalTimings/></root>".to_string(),
            ),
            (
                "缺 signalTimings 段",
                "<root><routes/></root>".to_string(),
            ),
            (
                "坏 base64",
                "%%%not-base64%%%".to_string(),
            ),
            (
                "根不是 root",
                "<notroot/>".to_string(),
            ),
            (
                "XML 未闭合",
                "<root><signalTimings>".to_string(),
            ),
            (
                "signalTimings 内意外文本",
                format!("<root><signalTimings>oops{valid_row}</signalTimings></root>"),
            ),
        ];
        for (label, input) in invalid_cases {
            assert!(
                model.import_signal_timings_xml(&input).is_err(),
                "{label} 应被拒绝"
            );
            assert_eq!(model.doc().to_xml(), before_xml, "{label} 不得改文档");
            assert_eq!(
                model.signal_timings(),
                before_timings.as_slice(),
                "{label} 不得改信号配时表"
            );
            assert_eq!(model.dirty(), before_dirty, "{label} 不得改 dirty");
        }
    }

    const CAR_ROUTE_SAMPLE: &str = r#"<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="30.0" width="3.5" nodeId="1"/>
    <lane roadsegId="2" laneNo="1" speed="30.0" width="3.5" nodeId="2"/>
    <lane roadsegId="3" laneNo="1" speed="30.0" width="3.5" nodeId="0"/>
  </lanes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="路径1" roadNo="1" location="7.25" carClass="小客车" allCarType="false" nodeId="1" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态1" carRouteNo="1" desRoadNo="3" location="70.5" volume="60" nodeId="1" extra="keep"/>
      <staticCarRoutes staticCarRouteNo="2" scrName="静态2" carRouteNo="1" desRoadNo="2" location="20.0" volume="40" nodeId="0"/>
      <unknownCarRouteChild keep="yes"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
    </carRoute>
  </carRoutes>
  <unknownSection><x/></unknownSection>
</root>"#;

    fn car_route_model() -> NetworkEditModel {
        NetworkEditModel::from_text(CAR_ROUTE_SAMPLE).expect("解析车辆路径样本")
    }

    /// 真实 `example_net_zl.decoded.xml` 的 4 父×3 静态片段（raw volume 合计 244/258/248/250）。
    const CAR_ROUTE_REAL_SAMPLE: &str = r#"<root>
  <routes>
    <route roadNo="1" length="300.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" length="300.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="3" length="300.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="4" length="300.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="5" length="300.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="6" length="300.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="7" length="300.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="8" length="300.0" geom="[0,0,0;100,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="车辆路径1" roadNo="5" location="623.5180180413395" carClass="" allCarType="false" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态车辆路径1" carRouteNo="1" desRoadNo="4" location="70.73667746005187" volume="32" nodeId="0"/>
      <staticCarRoutes staticCarRouteNo="2" scrName="静态车辆路径2" carRouteNo="1" desRoadNo="2" location="73.79226399020172" volume="178" nodeId="0"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态车辆路径3" carRouteNo="1" desRoadNo="8" location="80.88417087019116" volume="34" nodeId="0"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="车辆路径2" roadNo="3" location="628.6121394787634" carClass="" allCarType="false" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态车辆路径1" carRouteNo="2" desRoadNo="2" location="52.57299613233954" volume="37" nodeId="0"/>
      <staticCarRoutes staticCarRouteNo="2" scrName="静态车辆路径2" carRouteNo="2" desRoadNo="8" location="65.6941775268615" volume="185" nodeId="0"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态车辆路径3" carRouteNo="2" desRoadNo="6" location="46.68365188901499" volume="36" nodeId="0"/>
    </carRoute>
    <carRoute carRouteNo="3" crName="车辆路径3" roadNo="1" location="671.1503473490453" carClass="" allCarType="false" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态车辆路径1" carRouteNo="3" desRoadNo="8" location="52.023183517865164" volume="26" nodeId="0"/>
      <staticCarRoutes staticCarRouteNo="2" scrName="静态车辆路径2" carRouteNo="3" desRoadNo="6" location="78.55232372774891" volume="182" nodeId="0"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态车辆路径3" carRouteNo="3" desRoadNo="4" location="50.989716236153534" volume="40" nodeId="0"/>
    </carRoute>
    <carRoute carRouteNo="4" crName="车辆路径4" roadNo="7" location="524.9403256127512" carClass="" allCarType="false" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态车辆路径1" carRouteNo="4" desRoadNo="4" location="129.70829854354545" volume="187" nodeId="0"/>
      <staticCarRoutes staticCarRouteNo="2" scrName="静态车辆路径2" carRouteNo="4" desRoadNo="2" location="122.85334792712774" volume="34" nodeId="0"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态车辆路径3" carRouteNo="4" desRoadNo="6" location="159.9251628866555" volume="29" nodeId="0"/>
    </carRoute>
  </carRoutes>
</root>"#;

    #[test]
    fn real_four_parent_sample_with_raw_volume_over_100_stays_editable() {
        let mut model =
            NetworkEditModel::from_text(CAR_ROUTE_REAL_SAMPLE).expect("解析真实 4 父×3 静态片段");
        assert_eq!(model.car_routes().len(), 4);
        let volumes: Vec<Vec<i32>> = (0..4)
            .map(|i| {
                model
                    .static_car_routes(i)
                    .expect("每个父都有静态路径")
                    .iter()
                    .map(|route| route.volume)
                    .collect()
            })
            .collect();
        assert_eq!(
            volumes,
            vec![
                vec![32, 178, 34],
                vec![37, 185, 36],
                vec![26, 182, 40],
                vec![187, 34, 29]
            ]
        );
        // 原版读取按同父累计截断到 100%；本编辑器原样保留 raw 值，且仍可编辑其它字段。
        let mut updated = model.static_car_routes(0).unwrap()[1].clone();
        updated.scr_name = "只改名称".into();
        model
            .update_static_car_route(0, 1, updated)
            .expect("raw volume>100 的静态路径仍可编辑");
        assert_eq!(model.static_car_routes(0).unwrap()[1].volume, 178);
        assert!(model.doc().to_xml().contains("volume=\"178\""));
        let reparsed =
            NetworkEditModel::from_text(&model.doc().to_xml()).expect("往返解析");
        assert_eq!(reparsed.car_routes(), model.car_routes());
        for i in 0..4 {
            assert_eq!(reparsed.static_car_routes(i), model.static_car_routes(i));
        }
    }

    fn assert_car_route_state(
        model: &NetworkEditModel,
        doc_xml: &str,
        parents: &[CarRouteEdit],
        statics: &[Vec<StaticCarRouteEdit>],
        dirty: bool,
        label: &str,
    ) {
        assert_eq!(model.doc().to_xml(), doc_xml, "{label} 不得改文档");
        assert_eq!(model.car_routes(), parents, "{label} 不得改车辆路径表");
        let got_statics: Vec<Vec<StaticCarRouteEdit>> = (0..parents.len())
            .map(|i| model.static_car_routes(i).unwrap_or(&[]).to_vec())
            .collect();
        assert_eq!(got_statics, statics, "{label} 不得改静态路径表");
        assert_eq!(model.dirty(), dirty, "{label} 不得改 dirty");
    }

    #[test]
    fn reads_car_routes_and_static_car_routes_and_preserves_unknowns_on_update() {
        let mut model = car_route_model();
        assert!(!model.dirty());
        assert_eq!(model.car_routes().len(), 2);
        let parent = &model.car_routes()[0];
        assert_eq!(parent.car_route_no, 1);
        assert_eq!(parent.cr_name, "路径1");
        assert_eq!(parent.road_no, 1);
        assert_eq!(parent.location, 7.25);
        assert_eq!(parent.car_class, "小客车");
        assert!(!parent.all_car_type);
        assert_eq!(parent.node_id, 1);
        assert!(model.car_routes()[1].all_car_type);
        let statics = model.static_car_routes(0).expect("父 0 的静态路径");
        assert_eq!(statics.len(), 2);
        assert_eq!(statics[0].static_car_route_no, 1);
        assert_eq!(statics[0].scr_name, "静态1");
        assert_eq!(statics[0].car_route_no, 1);
        assert_eq!(statics[0].des_road_no, 3);
        assert_eq!(statics[0].location, 70.5);
        assert_eq!(statics[0].volume, 60);
        assert_eq!(statics[0].node_id, 1);
        assert_eq!(statics[1].volume, 40);
        assert_eq!(model.static_car_routes(1).expect("父 1 的静态路径").len(), 1);
        assert_eq!(model.static_car_routes(2), None);

        // 更新父属性：只改已知属性，未知属性/未知子元素/静态子元素保持。
        let mut updated_parent = model.car_routes()[0].clone();
        updated_parent.cr_name = "路径1改".into();
        updated_parent.road_no = 2;
        updated_parent.location = 8.5;
        updated_parent.car_class = "货车".into();
        updated_parent.all_car_type = true;
        updated_parent.node_id = 3;
        model.update_car_route(0, updated_parent.clone()).expect("更新父");
        let xml = model.doc().to_xml();
        assert!(xml.contains("crName=\"路径1改\""), "{xml}");
        assert!(xml.contains("extraKeep=\"yes\""), "未知属性必须保留: {xml}");
        assert!(xml.contains("<unknownCarRouteChild keep=\"yes\"/>"), "未知子元素必须保留: {xml}");
        assert!(xml.contains("<staticCarRoutes staticCarRouteNo=\"1\""), "{xml}");
        assert!(xml.contains("extra=\"keep\""), "{xml}");
        assert_eq!(model.car_routes()[0], updated_parent);

        // 更新静态属性：保留其未知属性与兄弟未知子元素。
        let mut updated_static = model.static_car_routes(0).unwrap()[0].clone();
        updated_static.scr_name = "静态1改".into();
        updated_static.des_road_no = 1;
        updated_static.location = 12.5;
        updated_static.volume = 70;
        updated_static.node_id = 0;
        model
            .update_static_car_route(0, 0, updated_static.clone())
            .expect("更新静态");
        let xml = model.doc().to_xml();
        assert!(xml.contains("scrName=\"静态1改\""), "{xml}");
        assert!(xml.contains("volume=\"70\""), "{xml}");
        assert!(xml.contains("extra=\"keep\""), "静态未知属性保留: {xml}");
        assert!(xml.contains("<unknownCarRouteChild keep=\"yes\"/>"), "{xml}");
        assert_eq!(model.static_car_routes(0).unwrap()[0], updated_static);
        assert!(model.dirty());

        // 往返再解析一致
        let reparsed = NetworkEditModel::from_text(&xml).expect("往返解析");
        assert_eq!(reparsed.car_routes(), model.car_routes());
        assert_eq!(reparsed.static_car_routes(0), model.static_car_routes(0));
        assert_eq!(reparsed.static_car_routes(1), model.static_car_routes(1));
    }

    #[test]
    fn car_route_crud_roundtrip_cascades_parent_number_and_preserves_unknown_section() {
        let mut model = car_route_model();
        // 新增父与静态子
        model
            .add_car_route(CarRouteEdit {
                car_route_no: 3,
                cr_name: "新路径".into(),
                road_no: 3,
                location: 1.0,
                car_class: "".into(),
                all_car_type: false,
                node_id: 0,
            })
            .expect("新增父");
        assert_eq!(model.car_routes().len(), 3);
        assert!(model.static_car_routes(2).unwrap().is_empty());
        model
            .add_static_car_route(
                2,
                StaticCarRouteEdit {
                    static_car_route_no: 1,
                    scr_name: "新静态".into(),
                    car_route_no: 3,
                    des_road_no: 2,
                    location: 5.0,
                    volume: 100,
                    node_id: 0,
                },
            )
            .expect("新增静态");
        assert_eq!(model.static_car_routes(2).unwrap().len(), 1);

        // 父编号变更级联到子 XML 与内存 DTO
        let mut renamed = model.car_routes()[2].clone();
        renamed.car_route_no = 9;
        model.update_car_route(2, renamed).expect("改父编号");
        let xml = model.doc().to_xml();
        assert!(xml.contains("carRouteNo=\"9\""), "{xml}");
        assert!(
            xml.contains("<staticCarRoutes staticCarRouteNo=\"1\" scrName=\"新静态\" carRouteNo=\"9\""),
            "{xml}"
        );
        assert_eq!(model.static_car_routes(2).unwrap()[0].car_route_no, 9);
        // 旧编号 3 已释放，可新建
        model
            .add_car_route(CarRouteEdit {
                car_route_no: 3,
                cr_name: "复用编号".into(),
                road_no: 1,
                location: 0.0,
                car_class: "".into(),
                all_car_type: false,
                node_id: 0,
            })
            .expect("旧编号释放后可新增");
        model
            .add_static_car_route(
                3,
                StaticCarRouteEdit {
                    static_car_route_no: 1,
                    scr_name: "静态3".into(),
                    car_route_no: 3,
                    des_road_no: 2,
                    location: 8.0,
                    volume: 100,
                    node_id: 0,
                },
            )
            .expect("复用父新增静态");

        // 删除静态子与父：只删 parent9（索引 2）
        model.remove_static_car_route(2, 0).expect("删除静态");
        assert!(model.static_car_routes(2).unwrap().is_empty());
        model.remove_car_route(2).expect("删除父");
        assert_eq!(model.car_routes().len(), 3);

        // 保存后 load_network 能看到静态路径；再解析模型一致
        let dir = std::env::temp_dir();
        let out = dir.join(format!("liikesim_car_route_save_{}.xml", std::process::id()));
        let _ = std::fs::remove_file(&out);
        model.save_and_validate(&out).expect("保存并通过主库解析");
        let net = crate::network::load_network(&out).expect("主库解析写回");
        assert_eq!(net.static_routes.len(), 4);
        assert!(net.static_routes.iter().any(|r| r.car_route_no == 3));
        assert!(!net.static_routes.iter().any(|r| r.car_route_no == 9));
        let reloaded = NetworkEditModel::from_file(&out).expect("读回");
        assert_eq!(reloaded.car_routes(), model.car_routes());
        assert_eq!(reloaded.static_car_routes(0), model.static_car_routes(0));
        let _ = std::fs::remove_file(&out);

        // 段内还有未知子元素时删除全部 carRoute 保留该段与未知内容
        let with_unknown =
            CAR_ROUTE_SAMPLE.replace("</carRoutes>", "    <keepMe keep=\"yes\"/>\n  </carRoutes>");
        let mut m2 = NetworkEditModel::from_text(&with_unknown).expect("解析含未知子元素");
        assert_eq!(m2.car_routes().len(), 2);
        m2.remove_car_route(0).expect("删除父 0");
        m2.remove_car_route(0).expect("删除父 1");
        assert!(m2.car_routes().is_empty());
        let xml = m2.doc().to_xml();
        assert!(xml.contains("<keepMe keep=\"yes\"/>"), "未知子元素段必须保留: {xml}");
        assert!(xml.contains("<carRoutes>"), "有未知子元素的空段应保留: {xml}");
    }

    #[test]
    fn invalid_car_route_and_static_route_updates_leave_state_unchanged() {
        let mut model = car_route_model();
        let before_doc = model.doc().to_xml();
        let before_parents = model.car_routes().to_vec();
        let before_statics: Vec<Vec<StaticCarRouteEdit>> = (0..before_parents.len())
            .map(|i| model.static_car_routes(i).unwrap_or(&[]).to_vec())
            .collect();
        let before_dirty = model.dirty();

        let cases: Vec<(&str, Box<dyn FnOnce(&mut NetworkEditModel) -> Result<(), String>>)> = vec![
            (
                "重复 carRouteNo",
                Box::new(|m: &mut NetworkEditModel| {
                    let mut p = m.car_routes()[0].clone();
                    p.car_route_no = 2;
                    m.update_car_route(0, p)
                }),
            ),
            (
                "carRouteNo 为 0",
                Box::new(|m: &mut NetworkEditModel| {
                    m.add_car_route(CarRouteEdit {
                        car_route_no: 0,
                        cr_name: "x".into(),
                        road_no: 1,
                        location: 0.0,
                        car_class: "".into(),
                        all_car_type: false,
                        node_id: 0,
                    })
                }),
            ),
            (
                "引用不存在路段",
                Box::new(|m: &mut NetworkEditModel| {
                    let mut p = m.car_routes()[0].clone();
                    p.road_no = 9;
                    m.update_car_route(0, p)
                }),
            ),
            (
                "location 非有限/负",
                Box::new(|m: &mut NetworkEditModel| {
                    let mut p = m.car_routes()[0].clone();
                    p.location = f64::NAN;
                    m.update_car_route(0, p)
                }),
            ),
            (
                "nodeId 为负",
                Box::new(|m: &mut NetworkEditModel| {
                    let mut p = m.car_routes()[0].clone();
                    p.node_id = -1;
                    m.update_car_route(0, p)
                }),
            ),
            (
                "名称含控制字符",
                Box::new(|m: &mut NetworkEditModel| {
                    let mut p = m.car_routes()[0].clone();
                    p.cr_name = "坏\u{0001}".into();
                    m.update_car_route(0, p)
                }),
            ),
            (
                "同父 staticCarRouteNo 重复",
                Box::new(|m: &mut NetworkEditModel| {
                    let mut s = m.static_car_routes(0).unwrap()[0].clone();
                    s.static_car_route_no = 2;
                    m.update_static_car_route(0, 0, s)
                }),
            ),
            (
                "static.carRouteNo 不等于父",
                Box::new(|m: &mut NetworkEditModel| {
                    let mut s = m.static_car_routes(0).unwrap()[0].clone();
                    s.car_route_no = 2;
                    m.update_static_car_route(0, 0, s)
                }),
            ),
            (
                "静态路径 desRoadNo 不存在",
                Box::new(|m: &mut NetworkEditModel| {
                    let mut s = m.static_car_routes(0).unwrap()[0].clone();
                    s.des_road_no = 9;
                    m.update_static_car_route(0, 0, s)
                }),
            ),
            (
                "静态路径 volume 为负",
                Box::new(|m: &mut NetworkEditModel| {
                    let mut s = m.static_car_routes(0).unwrap()[0].clone();
                    s.volume = -1;
                    m.update_static_car_route(0, 0, s)
                }),
            ),
            (
                "静态路径 location 为负",
                Box::new(|m: &mut NetworkEditModel| {
                    let mut s = m.static_car_routes(0).unwrap()[0].clone();
                    s.location = -0.5;
                    m.update_static_car_route(0, 0, s)
                }),
            ),
            (
                "父索引越界",
                Box::new(|m: &mut NetworkEditModel| m.remove_car_route(2)),
            ),
            (
                "静态索引越界",
                Box::new(|m: &mut NetworkEditModel| m.remove_static_car_route(0, 2)),
            ),
        ];
        for (label, op) in cases {
            assert!(op(&mut model).is_err(), "{label} 应被拒绝");
            assert_car_route_state(
                &model,
                &before_doc,
                &before_parents,
                &before_statics,
                before_dirty,
                label,
            );
        }
    }

    #[test]
    fn default_network_car_routes_if_present_load_and_save_roundtrip() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("runs/highM_decoded.xml");
        if !path.is_file() {
            return;
        }
        let mut model = NetworkEditModel::from_file(&path).expect("读取默认路网车辆路径");
        assert_eq!(model.car_routes().len(), 2);
        assert_eq!(model.car_routes()[0].car_route_no, 1);
        assert_eq!(model.car_routes()[0].road_no, 1);
        assert_eq!(model.car_routes()[1].car_route_no, 2);
        assert_eq!(model.car_routes()[1].road_no, 5);
        assert_eq!(model.static_car_routes(0).unwrap().len(), 1);
        assert_eq!(model.static_car_routes(0).unwrap()[0].des_road_no, 4);
        assert_eq!(model.static_car_routes(0).unwrap()[0].volume, 100);
        assert_eq!(model.static_car_routes(1).unwrap().len(), 1);

        model
            .add_static_car_route(
                0,
                StaticCarRouteEdit {
                    static_car_route_no: 2,
                    scr_name: "新增静态".into(),
                    car_route_no: 1,
                    des_road_no: 2,
                    location: 12.0,
                    volume: 0,
                    node_id: 1,
                },
            )
            .expect("默认路网新增静态路径");
        let out = std::env::temp_dir().join(format!(
            "liikesim_network_edit_car_routes_default_{}.xml",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&out);
        model.save_and_validate(&out).expect("保存并验证默认路网");
        let net = crate::network::load_network(&out).expect("主库解析");
        assert_eq!(net.static_routes.len(), 3);
        let reloaded = NetworkEditModel::from_file(&out).expect("读回");
        assert_eq!(reloaded.car_routes(), model.car_routes());
        assert_eq!(reloaded.static_car_routes(0), model.static_car_routes(0));
        let _ = std::fs::remove_file(&out);
    }

    /// 同名表段多副本在**解析期**拒绝（不再容忍 + 只删首个空段）。
    /// 相关旧用例名：`removing_last_car_route_keeps_later_duplicate_car_routes_section`。
    /// 保留本用例是为了钉死「多副本不再静默进入模型」——它替代旧的删除路径守卫。
    #[test]
    fn duplicate_car_routes_section_is_rejected_at_parse_time() {
        let xml = r#"<root>
  <routes><route roadNo="1" length="100.0" geom="[0,0,0;100,0,0]"/></routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="第一段" roadNo="1" location="0" carClass="" allCarType="false" nodeId="0"/>
  </carRoutes>
  <carRoutes>
    <carRoute carRouteNo="2" crName="第二段保留" roadNo="1" location="0" carClass="" allCarType="false" nodeId="0"/>
  </carRoutes>
</root>"#;
        let err = NetworkEditModel::from_text(xml).expect_err("重复 carRoutes 段应拒绝");
        assert!(err.contains("carRoutes"), "错误串应点名段名: {err}");
        assert!(err.contains('2'), "错误串应给出副本数: {err}");
    }

    /// `carRoutes` / `staticCarRoutes` 逐字节 golden：保存出的 XML 必须逐字节相同。
    ///
    /// 期望串来自 `.scratch/b196/old_raw.txt`（逐字节基线，不重采、不改期望值），
    /// 二十一个场景：a 原样往返（缺省 carRouteNo 回落父值但读不改写）/ b 更新第二父 /
    /// c 更新首父保留未知属性与未知子 / d 父编号级联 / e 追加父 / f 无段新增父 /
    /// g 删首父 / h 删完父移除段 / i 删完父但段内未知子保留段 / j 更新首静态 /
    /// k 静态缺省编号更新时补写 / l 第二父追加静态 / m 未知子后追加静态 /
    /// n 删首静态 / o 删唯一静态 / p 空文档新增父与静态 / q 父编号不变不补子属性 /
    /// r 混排更新第二父 / s 混排更新第二静态 / t 混排删第二静态 / u 未知子后新增父。
    /// 比对含末尾换行。
    #[test]
    fn table_family_car_routes_preserve_saved_xml_bytes() {
        const A_CAR_ROUNDTRIP: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="路径1" roadNo="1" location="7.25" carClass="小客车" allCarType="false" nodeId="1" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态1" carRouteNo="1" desRoadNo="3" location="70.5" volume="60" nodeId="1" extra="keep"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态2" desRoadNo="2" location="20.0" volume="40" nodeId="0"/>
      <unknownCarRouteChild keep="yes"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
    </carRoute>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const B_PARENT_UPDATE_SECOND: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="路径1" roadNo="1" location="7.25" carClass="小客车" allCarType="false" nodeId="1" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态1" carRouteNo="1" desRoadNo="3" location="70.5" volume="60" nodeId="1" extra="keep"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态2" desRoadNo="2" location="20.0" volume="40" nodeId="0"/>
      <unknownCarRouteChild keep="yes"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2改" roadNo="3" location="12.25" carClass="货车" allCarType="false" nodeId="2">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
    </carRoute>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const C_PARENT_UPDATE_FIRST_KEEP_UNKNOWN: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="路径1改" roadNo="2" location="8.5" carClass="小客车改" allCarType="true" nodeId="3" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态1" carRouteNo="1" desRoadNo="3" location="70.5" volume="60" nodeId="1" extra="keep"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态2" desRoadNo="2" location="20.0" volume="40" nodeId="0"/>
      <unknownCarRouteChild keep="yes"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
    </carRoute>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const D_PARENT_RENUMBER_CASCADE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="9" crName="路径1" roadNo="1" location="7.25" carClass="小客车" allCarType="false" nodeId="1" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态1" carRouteNo="9" desRoadNo="3" location="70.5" volume="60" nodeId="1" extra="keep"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态2" desRoadNo="2" location="20.0" volume="40" nodeId="0" carRouteNo="9"/>
      <unknownCarRouteChild keep="yes"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
    </carRoute>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const E_PARENT_ADD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="路径1" roadNo="1" location="7.25" carClass="小客车" allCarType="false" nodeId="1" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态1" carRouteNo="1" desRoadNo="3" location="70.5" volume="60" nodeId="1" extra="keep"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态2" desRoadNo="2" location="20.0" volume="40" nodeId="0"/>
      <unknownCarRouteChild keep="yes"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
    </carRoute>
    <carRoute carRouteNo="3" crName="新路径" roadNo="3" location="1" carClass="" allCarType="true" nodeId="0"/>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const F_PARENT_ADD_BARE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="首路径" roadNo="1" location="0" carClass="" allCarType="false" nodeId="0"/>
  </carRoutes>
</root>
"#;
        const G_PARENT_REMOVE_FIRST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
    </carRoute>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const H_PARENT_REMOVE_LAST_SECTION_REMOVED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const I_PARENT_REMOVE_LAST_UNKNOWN_KEEPS_SECTION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <keepMe keep="yes"/>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const J_STATIC_UPDATE_FIRST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="路径1" roadNo="1" location="7.25" carClass="小客车" allCarType="false" nodeId="1" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态1改" carRouteNo="1" desRoadNo="2" location="71.25" volume="61" nodeId="2" extra="keep"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态2" desRoadNo="2" location="20.0" volume="40" nodeId="0"/>
      <unknownCarRouteChild keep="yes"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
    </carRoute>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const K_STATIC_UPDATE_MISSING_PARENT_NO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="路径1" roadNo="1" location="7.25" carClass="小客车" allCarType="false" nodeId="1" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态1" carRouteNo="1" desRoadNo="3" location="70.5" volume="60" nodeId="1" extra="keep"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态2改" desRoadNo="2" location="20.5" volume="41" nodeId="0" carRouteNo="1"/>
      <unknownCarRouteChild keep="yes"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
    </carRoute>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const L_STATIC_ADD_SECOND_PARENT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="路径1" roadNo="1" location="7.25" carClass="小客车" allCarType="false" nodeId="1" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态1" carRouteNo="1" desRoadNo="3" location="70.5" volume="60" nodeId="1" extra="keep"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态2" desRoadNo="2" location="20.0" volume="40" nodeId="0"/>
      <unknownCarRouteChild keep="yes"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
      <staticCarRoutes staticCarRouteNo="2" scrName="新静态" carRouteNo="2" desRoadNo="3" location="5.5" volume="7" nodeId="1"/>
    </carRoute>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const M_STATIC_ADD_AFTER_UNKNOWN: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="路径1" roadNo="1" location="7.25" carClass="小客车" allCarType="false" nodeId="1" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态1" carRouteNo="1" desRoadNo="3" location="70.5" volume="60" nodeId="1" extra="keep"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态2" desRoadNo="2" location="20.0" volume="40" nodeId="0"/>
      <unknownCarRouteChild keep="yes"/>
      <staticCarRoutes staticCarRouteNo="4" scrName="尾静态" carRouteNo="1" desRoadNo="1" location="6.5" volume="7" nodeId="1"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
    </carRoute>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const N_STATIC_REMOVE_FIRST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="路径1" roadNo="1" location="7.25" carClass="小客车" allCarType="false" nodeId="1" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="3" scrName="静态2" desRoadNo="2" location="20.0" volume="40" nodeId="0"/>
      <unknownCarRouteChild keep="yes"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
    </carRoute>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const O_STATIC_REMOVE_LAST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="路径1" roadNo="1" location="7.25" carClass="小客车" allCarType="false" nodeId="1" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态1" carRouteNo="1" desRoadNo="3" location="70.5" volume="60" nodeId="1" extra="keep"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态2" desRoadNo="2" location="20.0" volume="40" nodeId="0"/>
      <unknownCarRouteChild keep="yes"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0"/>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const P_STATIC_ADD_FRESH: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="首路径" roadNo="1" location="0" carClass="" allCarType="false" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="首静态" carRouteNo="1" desRoadNo="2" location="1.5" volume="2" nodeId="0"/>
    </carRoute>
  </carRoutes>
</root>
"#;
        const Q_PARENT_SAME_NUMBER_NO_ATTR_FILL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="路径1" roadNo="1" location="7.25" carClass="小客车" allCarType="true" nodeId="1" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态1" carRouteNo="1" desRoadNo="3" location="70.5" volume="60" nodeId="1" extra="keep"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态2" desRoadNo="2" location="20.0" volume="40" nodeId="0"/>
      <unknownCarRouteChild keep="yes"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
    </carRoute>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const R_MIXED_PARENT_UPDATE_SECOND: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <keepBefore/>
    <!-- 段内注释 -->
    <carRoute carRouteNo="1" crName="混合1" roadNo="1" location="1.5" carClass="" allCarType="FALSE" nodeId="0">
      <unknownFirst/>
      <staticCarRoutes staticCarRouteNo="1" scrName="混静1" carRouteNo="1" desRoadNo="2" location="2.5" volume="3" nodeId="0"/>
      <!-- 父内注释 -->
      <staticCarRoutes staticCarRouteNo="2" scrName="混静2" carRouteNo="1" desRoadNo="3" location="4.5" volume="6" nodeId="0"/>
      <unknownLast/>
    </carRoute>
    <keepBetween/>
    <carRoute carRouteNo="2" crName="混合2改" roadNo="3" location="2.75" carClass="类" allCarType="true" nodeId="1">
      <staticCarRoutes staticCarRouteNo="1" scrName="混静3" carRouteNo="2" desRoadNo="1" location="3.5" volume="7" nodeId="1"/>
    </carRoute>
    <keepAfter/>
  </carRoutes>
</root>
"#;
        const S_MIXED_STATIC_UPDATE_SECOND: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <keepBefore/>
    <!-- 段内注释 -->
    <carRoute carRouteNo="1" crName="混合1" roadNo="1" location="1.5" carClass="" allCarType="FALSE" nodeId="0">
      <unknownFirst/>
      <staticCarRoutes staticCarRouteNo="1" scrName="混静1" carRouteNo="1" desRoadNo="2" location="2.5" volume="3" nodeId="0"/>
      <!-- 父内注释 -->
      <staticCarRoutes staticCarRouteNo="2" scrName="混静2改" carRouteNo="1" desRoadNo="2" location="4.75" volume="8" nodeId="1"/>
      <unknownLast/>
    </carRoute>
    <keepBetween/>
    <carRoute carRouteNo="2" crName="混合2" roadNo="2" location="2.5" carClass="" allCarType="TRUE" nodeId="1">
      <staticCarRoutes staticCarRouteNo="1" scrName="混静3" carRouteNo="2" desRoadNo="1" location="3.5" volume="7" nodeId="1"/>
    </carRoute>
    <keepAfter/>
  </carRoutes>
</root>
"#;
        const T_MIXED_STATIC_REMOVE_SECOND: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <keepBefore/>
    <!-- 段内注释 -->
    <carRoute carRouteNo="1" crName="混合1" roadNo="1" location="1.5" carClass="" allCarType="FALSE" nodeId="0">
      <unknownFirst/>
      <staticCarRoutes staticCarRouteNo="1" scrName="混静1" carRouteNo="1" desRoadNo="2" location="2.5" volume="3" nodeId="0"/>
      <!-- 父内注释 -->
      <unknownLast/>
    </carRoute>
    <keepBetween/>
    <carRoute carRouteNo="2" crName="混合2" roadNo="2" location="2.5" carClass="" allCarType="TRUE" nodeId="1">
      <staticCarRoutes staticCarRouteNo="1" scrName="混静3" carRouteNo="2" desRoadNo="1" location="3.5" volume="7" nodeId="1"/>
    </carRoute>
    <keepAfter/>
  </carRoutes>
</root>
"#;
        const U_PARENT_ADD_AFTER_UNKNOWN: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="路径1" roadNo="1" location="7.25" carClass="小客车" allCarType="false" nodeId="1" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态1" carRouteNo="1" desRoadNo="3" location="70.5" volume="60" nodeId="1" extra="keep"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态2" desRoadNo="2" location="20.0" volume="40" nodeId="0"/>
      <unknownCarRouteChild keep="yes"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
    </carRoute>
    <keepMe keep="yes"/>
    <carRoute carRouteNo="3" crName="未知后新增" roadNo="3" location="2" carClass="" allCarType="false" nodeId="0"/>
  </carRoutes>
  <unknownSection>
    <x/>
  </unknownSection>
</root>
"#;
        const FIXTURE: &str = r#"<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <carRoute carRouteNo="1" crName="路径1" roadNo="1" location="7.25" carClass="小客车" allCarType="false" nodeId="1" extraKeep="yes">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态1" carRouteNo="1" desRoadNo="3" location="70.5" volume="60" nodeId="1" extra="keep"/>
      <staticCarRoutes staticCarRouteNo="3" scrName="静态2" desRoadNo="2" location="20.0" volume="40" nodeId="0"/>
      <unknownCarRouteChild keep="yes"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="路径2" roadNo="2" location="10.0" carClass="" allCarType="true" nodeId="0">
      <staticCarRoutes staticCarRouteNo="1" scrName="静态3" carRouteNo="2" desRoadNo="1" location="30.0" volume="100" nodeId="2"/>
    </carRoute>
  </carRoutes>
  <unknownSection><x/></unknownSection>
</root>"#;
        const BARE: &str = r#"<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
</root>"#;
        const MIXED: &str = r#"<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[100,0,0;200,0,0]"/>
    <route roadNo="3" capacity="0" name="" desp="" laneNum="1" length="100.0" width="3.5" roadLevel="" geom="[200,0,0;300,0,0]"/>
  </routes>
  <carRoutes>
    <keepBefore/>
    <!-- 段内注释 -->
    <carRoute carRouteNo="1" crName="混合1" roadNo="1" location="1.5" carClass="" allCarType="FALSE" nodeId="0">
      <unknownFirst/>
      <staticCarRoutes staticCarRouteNo="1" scrName="混静1" carRouteNo="1" desRoadNo="2" location="2.5" volume="3" nodeId="0"/>
      <!-- 父内注释 -->
      <staticCarRoutes staticCarRouteNo="2" scrName="混静2" carRouteNo="1" desRoadNo="3" location="4.5" volume="6" nodeId="0"/>
      <unknownLast/>
    </carRoute>
    <keepBetween/>
    <carRoute carRouteNo="2" crName="混合2" roadNo="2" location="2.5" carClass="" allCarType="TRUE" nodeId="1">
      <staticCarRoutes staticCarRouteNo="1" scrName="混静3" carRouteNo="2" desRoadNo="1" location="3.5" volume="7" nodeId="1"/>
    </carRoute>
    <keepAfter/>
  </carRoutes>
</root>"#;
        fn parent(
            car_route_no: i32,
            cr_name: &str,
            road_no: i32,
            location: f64,
            car_class: &str,
            all_car_type: bool,
            node_id: i32,
        ) -> CarRouteEdit {
            CarRouteEdit {
                car_route_no,
                cr_name: cr_name.into(),
                road_no,
                location,
                car_class: car_class.into(),
                all_car_type,
                node_id,
            }
        }
        fn stat(
            static_car_route_no: i32,
            scr_name: &str,
            car_route_no: i32,
            des_road_no: i32,
            location: f64,
            volume: i32,
            node_id: i32,
        ) -> StaticCarRouteEdit {
            StaticCarRouteEdit {
                static_car_route_no,
                scr_name: scr_name.into(),
                car_route_no,
                des_road_no,
                location,
                volume,
                node_id,
            }
        }
        let fixture = || NetworkEditModel::from_text(FIXTURE).expect("解析 FIXTURE");

        // a 原样往返（含缺省 carRouteNo 回落父值：读取不改写 XML）。
        assert_eq!(fixture().doc().to_xml(), A_CAR_ROUNDTRIP, "场景 a");
        // b 更新第二父全部已知属性（不触发编号级联）。
        let mut model = fixture();
        model.update_car_route(1, parent(2, "路径2改", 3, 12.25, "货车", false, 2)).expect("更新第二父");
        assert_eq!(model.doc().to_xml(), B_PARENT_UPDATE_SECOND, "场景 b");
        // c 更新首父非编号属性：未知属性/未知子/缺省 carRouteNo 的子属性都不得改写。
        let mut model = fixture();
        model.update_car_route(0, parent(1, "路径1改", 2, 8.5, "小客车改", true, 3)).expect("更新首父");
        assert_eq!(model.doc().to_xml(), C_PARENT_UPDATE_FIRST_KEEP_UNKNOWN, "场景 c");
        // d 父编号级联：1 → 9（两条直接子都改 carRouteNo，含原本缺省的那条）。
        let mut model = fixture();
        model.update_car_route(0, parent(9, "路径1", 1, 7.25, "小客车", false, 1)).expect("父编号级联");
        assert_eq!(model.doc().to_xml(), D_PARENT_RENUMBER_CASCADE, "场景 d");
        // e 追加父。
        let mut model = fixture();
        model.add_car_route(parent(3, "新路径", 3, 1.0, "", true, 0)).expect("追加父");
        assert_eq!(model.doc().to_xml(), E_PARENT_ADD, "场景 e");
        // f 无段文档新增父（新建 <carRoutes>）。
        let mut model = NetworkEditModel::from_text(BARE).expect("解析 BARE");
        model.add_car_route(parent(1, "首路径", 1, 0.0, "", false, 0)).expect("新建父");
        assert_eq!(model.doc().to_xml(), F_PARENT_ADD_BARE, "场景 f");
        // g 删首父：后父接任首行，静态子随父保留。
        let mut model = fixture();
        model.remove_car_route(0).expect("删除首父");
        assert_eq!(model.doc().to_xml(), G_PARENT_REMOVE_FIRST, "场景 g");
        // h 删完父且段内无未知子：整段移除。
        let mut model = fixture();
        model.remove_car_route(0).expect("删父 0");
        model.remove_car_route(0).expect("删父 1");
        assert_eq!(model.doc().to_xml(), H_PARENT_REMOVE_LAST_SECTION_REMOVED, "场景 h");
        // i 删完父但段内有未知子：段保留并带未知子。
        let with_unknown =
            FIXTURE.replace("</carRoutes>", "    <keepMe keep=\"yes\"/>\n  </carRoutes>");
        let mut model = NetworkEditModel::from_text(&with_unknown).expect("解析含未知子");
        model.remove_car_route(0).expect("删父 0");
        model.remove_car_route(0).expect("删父 1");
        assert_eq!(model.doc().to_xml(), I_PARENT_REMOVE_LAST_UNKNOWN_KEEPS_SECTION, "场景 i");
        // j 更新首父首条静态（未知属性保留）。
        let mut model = fixture();
        model.update_static_car_route(0, 0, stat(1, "静态1改", 1, 2, 71.25, 61, 2)).expect("更新首静态");
        assert_eq!(model.doc().to_xml(), J_STATIC_UPDATE_FIRST, "场景 j");
        // k 更新原本缺省 carRouteNo 的静态：DTO 为父编号，更新写回按声明顺序补出属性。
        let mut model = fixture();
        model.update_static_car_route(0, 1, stat(3, "静态2改", 1, 2, 20.5, 41, 0)).expect("更新缺省静态");
        assert_eq!(model.doc().to_xml(), K_STATIC_UPDATE_MISSING_PARENT_NO, "场景 k");
        // l 第二父追加静态。
        let mut model = fixture();
        model.add_static_car_route(1, stat(2, "新静态", 2, 3, 5.5, 7, 1)).expect("第二父追加静态");
        assert_eq!(model.doc().to_xml(), L_STATIC_ADD_SECOND_PARENT, "场景 l");
        // m 首父追加静态：写在已有未知子之后。
        let mut model = fixture();
        model.add_static_car_route(0, stat(4, "尾静态", 1, 1, 6.5, 7, 1)).expect("未知子后追加静态");
        assert_eq!(model.doc().to_xml(), M_STATIC_ADD_AFTER_UNKNOWN, "场景 m");
        // n 删首父首条静态：同父第二条与未知子保留在原序。
        let mut model = fixture();
        model.remove_static_car_route(0, 0).expect("删首静态");
        assert_eq!(model.doc().to_xml(), N_STATIC_REMOVE_FIRST, "场景 n");
        // o 删第二父唯一静态。
        let mut model = fixture();
        model.remove_static_car_route(1, 0).expect("删唯一静态");
        assert_eq!(model.doc().to_xml(), O_STATIC_REMOVE_LAST, "场景 o");
        // p 空文档新增父再新增静态。
        let mut model = NetworkEditModel::from_text(BARE).expect("解析 BARE");
        model.add_car_route(parent(1, "首路径", 1, 0.0, "", false, 0)).expect("新建父");
        model.add_static_car_route(0, stat(1, "首静态", 1, 2, 1.5, 2, 0)).expect("新建静态");
        assert_eq!(model.doc().to_xml(), P_STATIC_ADD_FRESH, "场景 p");
        // q 父编号不变但改其它属性：缺省 carRouteNo 的子属性不得被补写。
        let mut model = fixture();
        model.update_car_route(0, parent(1, "路径1", 1, 7.25, "小客车", true, 1)).expect("编号不变更新");
        assert_eq!(model.doc().to_xml(), Q_PARENT_SAME_NUMBER_NO_ATTR_FILL, "场景 q");
        // r 混排父子按同名序号更新第二父（前后未知元素/注释保留）。
        let mut model = NetworkEditModel::from_text(MIXED).expect("解析 MIXED");
        model.update_car_route(1, parent(2, "混合2改", 3, 2.75, "类", true, 1)).expect("混排更新第二父");
        assert_eq!(model.doc().to_xml(), R_MIXED_PARENT_UPDATE_SECOND, "场景 r");
        // s 混排首父按同名序号更新第二条静态（未知子/注释夹在中间）。
        let mut model = NetworkEditModel::from_text(MIXED).expect("解析 MIXED");
        model.update_static_car_route(0, 1, stat(2, "混静2改", 1, 2, 4.75, 8, 1)).expect("混排更新第二静态");
        assert_eq!(model.doc().to_xml(), S_MIXED_STATIC_UPDATE_SECOND, "场景 s");
        // t 混排首父按同名序号删第二条静态。
        let mut model = NetworkEditModel::from_text(MIXED).expect("解析 MIXED");
        model.remove_static_car_route(0, 1).expect("混排删第二静态");
        assert_eq!(model.doc().to_xml(), T_MIXED_STATIC_REMOVE_SECOND, "场景 t");
        // u 段带未知子时新增父（追加在未知子之后）。
        let mut model = NetworkEditModel::from_text(&with_unknown).expect("解析含未知子");
        model.add_car_route(parent(3, "未知后新增", 3, 2.0, "", false, 0)).expect("未知子后新增父");
        assert_eq!(model.doc().to_xml(), U_PARENT_ADD_AFTER_UNKNOWN, "场景 u");
    }
/// 缺省 `carRouteNo` 的静态行读取回落父编号、读不改写 XML；更新时才按声明顺序补写属性。
    /// 同时钉死 `allCarType` 大小写不敏感、缺失/非 true 为 false。
    #[test]
    fn car_route_missing_static_number_and_allcar_type_parse_and_update_writes_it() {
        let xml = r#"<root><routes><route roadNo="1" length="100.0" geom="[0,0,0;100,0,0]"/><route roadNo="2" length="100.0" geom="[100,0,0;200,0,0]"/></routes><carRoutes><carRoute carRouteNo="7" crName="A" roadNo="1" location="1.5" carClass="小客车" allCarType="TrUe" nodeId="0" keep="p"><staticCarRoutes staticCarRouteNo="1" scrName="S1" desRoadNo="2" location="1.0" volume="5" nodeId="0" keep="c"/></carRoute><carRoute carRouteNo="8" crName="B" roadNo="1" location="0.0" carClass="" allCarType="yes" nodeId="0"/><carRoute carRouteNo="9" crName="C" roadNo="1" location="0.0" carClass="" nodeId="0"/></carRoutes></root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析夹具");
        assert_eq!(model.car_routes().iter().map(|r| r.all_car_type).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!(model.static_car_routes(0).expect("子表")[0].car_route_no, 7);
        assert!(!model.doc().to_xml().contains("scrName=\"S1\" carRouteNo"), "读取不得补写缺失属性");
        model
            .update_static_car_route(0, 0, StaticCarRouteEdit {
                static_car_route_no: 1, scr_name: "S1改".into(), car_route_no: 7, des_road_no: 2,
                location: 1.25, volume: 9, node_id: 1,
            })
            .expect("更新缺省静态");
        let updated = model.doc().to_xml();
        assert!(
            updated.contains(r#"<staticCarRoutes staticCarRouteNo="1" scrName="S1改" desRoadNo="2" location="1.25" volume="9" nodeId="1" keep="c" carRouteNo="7"/>"#),
            "缺失属性应追加在末尾且保留未知属性: {updated}"
        );
        let reread = NetworkEditModel::from_text(&updated).expect("重读");
        assert_eq!(reread.car_routes(), model.car_routes());
        assert_eq!(reread.static_car_routes(0), model.static_car_routes(0));
    }

    /// 父编号不变不补子属性；父编号变化级联改直接子 `carRouteNo`（XML 与视图同步），
    /// 不动兄弟父及其子与未知节点。
    #[test]
    fn car_route_parent_renumber_cascade_and_same_number_keeps_missing_attr() {
        let xml = r#"<root><routes><route roadNo="1" length="100.0" geom="[0,0,0;100,0,0]"/><route roadNo="2" length="100.0" geom="[100,0,0;200,0,0]"/></routes><carRoutes><carRoute carRouteNo="1" crName="A" roadNo="1" location="0.0" carClass="" allCarType="false" nodeId="0" keep="p"><staticCarRoutes staticCarRouteNo="1" scrName="S1" desRoadNo="2" location="0.0" volume="1" nodeId="0" keep="c"/><staticCarRoutes staticCarRouteNo="2" scrName="S2" carRouteNo="1" desRoadNo="2" location="0.0" volume="1" nodeId="0"/><unknown/></carRoute><carRoute carRouteNo="2" crName="B" roadNo="1" location="0.0" carClass="" allCarType="false" nodeId="0"><staticCarRoutes staticCarRouteNo="1" scrName="S3" carRouteNo="2" desRoadNo="2" location="0.0" volume="1" nodeId="0"/></carRoute></carRoutes></root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析");
        let row = |car_route_no| CarRouteEdit {
            car_route_no, cr_name: "A2".into(), road_no: 1, location: 0.0,
            car_class: String::new(), all_car_type: false, node_id: 0,
        };
        model.update_car_route(0, row(1)).expect("编号不变更新");
        let same = model.doc().to_xml();
        assert!(
            same.contains(r#"<staticCarRoutes staticCarRouteNo="1" scrName="S1" desRoadNo="2" location="0.0" volume="1" nodeId="0" keep="c"/>"#),
            "编号不变不得补写子属性: {same}"
        );
        model.update_car_route(0, row(5)).expect("编号级联");
        let changed = model.doc().to_xml();
        assert!(changed.contains(r#"<staticCarRoutes staticCarRouteNo="1" scrName="S1" desRoadNo="2" location="0.0" volume="1" nodeId="0" keep="c" carRouteNo="5"/>"#), "缺省子属性应补新编号: {changed}");
        assert!(changed.contains(r#"<staticCarRoutes staticCarRouteNo="2" scrName="S2" carRouteNo="5" desRoadNo="2" location="0.0" volume="1" nodeId="0"/>"#), "已有子属性应原位改值: {changed}");
        assert!(changed.contains(r#"<staticCarRoutes staticCarRouteNo="1" scrName="S3" carRouteNo="2" desRoadNo="2" location="0.0" volume="1" nodeId="0"/>"#), "兄弟父的子不得级联: {changed}");
        assert!(changed.contains("<unknown/>") && changed.contains("keep=\"p\""), "未知项保留");
        assert_eq!(model.static_car_routes(0).unwrap().iter().map(|s| s.car_route_no).collect::<Vec<_>>(), [5, 5]);
        assert_eq!(model.static_car_routes(1).unwrap()[0].car_route_no, 2);
        let reread = NetworkEditModel::from_text(&changed).expect("重读");
        assert_eq!(reread.car_routes(), model.car_routes());
        assert_eq!(reread.static_car_routes(0), model.static_car_routes(0));
        assert_eq!(reread.static_car_routes(1), model.static_car_routes(1));
    }

    /// 父子两级索引越界与文档缺失错误串逐字核对；所有失败都不改文档/视图/dirty。
    #[test]
    fn car_route_bounds_and_missing_document_errors_return_exact_strings_without_side_effects() {
        let xml = r#"<root><routes><route roadNo="1" length="100.0" geom="[0,0,0;100,0,0]"/><route roadNo="2" length="100.0" geom="[100,0,0;200,0,0]"/></routes><carRoutes><carRoute carRouteNo="1" crName="A" roadNo="1" location="0.0" carClass="" allCarType="false" nodeId="0"><staticCarRoutes staticCarRouteNo="1" scrName="S1" carRouteNo="1" desRoadNo="2" location="0.0" volume="1" nodeId="0"/></carRoute><carRoute carRouteNo="2" crName="B" roadNo="1" location="0.0" carClass="" allCarType="false" nodeId="0"><staticCarRoutes staticCarRouteNo="1" scrName="S2" carRouteNo="2" desRoadNo="2" location="0.0" volume="1" nodeId="0"/></carRoute></carRoutes></root>"#;
        let row = |no| CarRouteEdit {
            car_route_no: no, cr_name: "X".into(), road_no: 1, location: 0.0,
            car_class: String::new(), all_car_type: false, node_id: 0,
        };
        let child = |parent_no| StaticCarRouteEdit {
            static_car_route_no: 1, scr_name: "SX".into(), car_route_no: parent_no,
            des_road_no: 2, location: 0.0, volume: 1, node_id: 0,
        };
        let mut model = NetworkEditModel::from_text(xml).expect("解析");
        let before_doc = model.doc().to_xml();
        let before_parents = model.car_routes().to_vec();
        let before_statics: Vec<Vec<StaticCarRouteEdit>> = (0..before_parents.len())
            .map(|i| model.static_car_routes(i).unwrap_or(&[]).to_vec()).collect();
        assert_eq!(model.update_car_route(2, row(3)).unwrap_err(), "车辆路径索引越界: 2");
        assert_eq!(model.remove_car_route(2).unwrap_err(), "车辆路径索引越界: 2");
        assert_eq!(model.add_static_car_route(2, child(1)).unwrap_err(), "车辆路径索引越界: 2");
        assert_eq!(model.update_static_car_route(1, 1, child(2)).unwrap_err(), "静态车辆路径索引越界: 父 1 下第 1 条");
        assert_eq!(model.remove_static_car_route(1, 1).unwrap_err(), "静态车辆路径索引越界: 父 1 下第 1 条");
        assert_eq!(model.doc().to_xml(), before_doc, "越界失败不得改文档");
        assert_eq!(model.car_routes(), before_parents.as_slice());
        for (i, expected) in before_statics.iter().enumerate() {
            assert_eq!(model.static_car_routes(i), Some(expected.as_slice()));
        }
        assert!(!model.dirty(), "越界失败不得置脏");

        // 注入：父段改名 ⇒ 视图仍有行但文档找不到父段。
        let mut model = NetworkEditModel::from_text(xml).expect("解析");
        for node in &mut model.doc_mut().root_mut().children {
            if let XmlNode::Element(element) = node {
                if element.name == "carRoutes" { element.name = "renamedRoutes".to_string(); }
            }
        }
        let missing_parent_doc = model.doc().to_xml();
        assert_eq!(model.update_car_route(0, row(1)).unwrap_err(), "文档中找不到第 0 条 carRoute");
        assert_eq!(model.remove_car_route(0).unwrap_err(), "文档中找不到第 0 条 carRoute");
        let mut fresh = child(1);
        fresh.static_car_route_no = 9;
        assert_eq!(model.add_static_car_route(0, fresh).unwrap_err(), "文档中找不到第 0 条 carRoute");
        assert_eq!(model.update_static_car_route(0, 0, child(1)).unwrap_err(), "文档中找不到第 0 条 carRoute");
        assert_eq!(model.remove_static_car_route(0, 0).unwrap_err(), "文档中找不到第 0 条 carRoute");
        assert_eq!(model.doc().to_xml(), missing_parent_doc);
        assert_eq!(model.car_routes().len(), 2);
        assert!(!model.dirty());

        // 注入：父元素下第二条子元素改名 ⇒ 子行视图有 2 条但文档只有 1 条。
        let mut model = NetworkEditModel::from_text(r#"<root><routes><route roadNo="1" length="100.0" geom="[0,0,0;100,0,0]"/><route roadNo="2" length="100.0" geom="[100,0,0;200,0,0]"/></routes><carRoutes><carRoute carRouteNo="1" crName="A" roadNo="1" location="0.0" carClass="" allCarType="false" nodeId="0"><staticCarRoutes staticCarRouteNo="1" scrName="S1" carRouteNo="1" desRoadNo="2" location="0.0" volume="1" nodeId="0"/><staticCarRoutes staticCarRouteNo="2" scrName="S2" carRouteNo="1" desRoadNo="2" location="0.0" volume="1" nodeId="0"/></carRoute></carRoutes></root>"#).expect("解析两条静态");
        {
            let root = model.doc_mut().root_mut();
            let section = root.children.iter_mut().find_map(|n| match n {
                XmlNode::Element(e) if e.name == "carRoutes" => Some(e), _ => None,
            }).expect("carRoutes");
            let parent = section.children.iter_mut().find_map(|n| match n {
                XmlNode::Element(e) if e.name == "carRoute" => Some(e), _ => None,
            }).expect("carRoute");
            let mut seen = 0;
            for node in &mut parent.children {
                if let XmlNode::Element(e) = node {
                    if e.name == "staticCarRoutes" {
                        seen += 1;
                        if seen == 2 { e.name = "renamedStatic".to_string(); }
                    }
                }
            }
        }
        let missing_child_doc = model.doc().to_xml();
        let row2 = StaticCarRouteEdit {
            static_car_route_no: 2, scr_name: "S2改".into(), car_route_no: 1,
            des_road_no: 2, location: 0.0, volume: 1, node_id: 0,
        };
        assert_eq!(model.update_static_car_route(0, 1, row2).unwrap_err(), "文档中找不到第 1 条 staticCarRoutes");
        assert_eq!(model.remove_static_car_route(0, 1).unwrap_err(), "文档中找不到第 1 条 staticCarRoutes");
        assert_eq!(model.doc().to_xml(), missing_child_doc);
        assert_eq!(model.static_car_routes(0).expect("子表").len(), 2);
        assert!(!model.dirty());
    }

    /// 校验器首错顺序逐字核对（失败零副作用）；删父同步删子视图且连带删静态；
    /// 删静态不跑校验（历史坏行仍可删）。
    #[test]
    fn car_route_validator_first_error_order_and_parent_remove_syncs_view() {
        let xml = r#"<root><routes><route roadNo="1" length="100.0" geom="[0,0,0;100,0,0]"/><route roadNo="2" length="100.0" geom="[100,0,0;200,0,0]"/></routes><carRoutes><carRoute carRouteNo="1" crName="A" roadNo="1" location="0.0" carClass="" allCarType="false" nodeId="0"><staticCarRoutes staticCarRouteNo="1" scrName="SA1" carRouteNo="1" desRoadNo="2" location="0.0" volume="1" nodeId="0"/><staticCarRoutes staticCarRouteNo="2" scrName="SA2" carRouteNo="1" desRoadNo="2" location="0.0" volume="2" nodeId="0"/></carRoute><carRoute carRouteNo="2" crName="B" roadNo="1" location="0.0" carClass="" allCarType="false" nodeId="0"><staticCarRoutes staticCarRouteNo="1" scrName="SB" carRouteNo="2" desRoadNo="2" location="0.0" volume="3" nodeId="0"/></carRoute></carRoutes></root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析");
        let healthy_doc = model.doc().to_xml();
        let healthy_parents = model.car_routes().to_vec();
        let healthy_statics: Vec<Vec<StaticCarRouteEdit>> = (0..2)
            .map(|i| model.static_car_routes(i).unwrap_or(&[]).to_vec()).collect();
        let p = |no: i32, name: &str, road: i32, loc: f64, class: &str, node: i32| CarRouteEdit {
            car_route_no: no, cr_name: name.into(), road_no: road, location: loc,
            car_class: class.into(), all_car_type: false, node_id: node,
        };
        let parent_cases = [
            (p(0, "坏\u{1}", 9, f64::NAN, "坏\u{2}", -1), "车辆路径名称 含非法 XML 控制字符 U+0001"),
            (p(0, "ok", 9, f64::NAN, "坏\u{2}", -1), "车辆类别 含非法 XML 控制字符 U+0002"),
            (p(0, "ok", 9, f64::NAN, "", -1), "车辆路径 carRouteNo 必须为正整数: 0"),
            (p(2, "ok", 9, f64::NAN, "", -1), "车辆路径 carRouteNo 重复: 2"),
            (p(7, "ok", 9, f64::NAN, "", -1), "车辆路径引用不存在的路段: 9"),
            (p(7, "ok", 1, f64::NAN, "", -1), "车辆路径 location 必须为有限非负数: NaN"),
            (p(7, "ok", 1, 0.0, "", -1), "车辆路径 nodeId 不能为负: -1"),
        ];
        for (row, expected) in parent_cases {
            assert_eq!(model.update_car_route(0, row).unwrap_err(), expected);
        }
        let s = |no: i32, name: &str, parent_no: i32, des: i32, loc: f64, vol: i32, node: i32| StaticCarRouteEdit {
            static_car_route_no: no, scr_name: name.into(), car_route_no: parent_no,
            des_road_no: des, location: loc, volume: vol, node_id: node,
        };
        let static_cases = [
            (s(0, "坏\u{1}", 9, 9, f64::NAN, -1, -1), "静态车辆路径名称 含非法 XML 控制字符 U+0001"),
            (s(0, "ok", 9, 9, f64::NAN, -1, -1), "静态车辆路径 staticCarRouteNo 必须为正整数: 0"),
            (s(2, "ok", 9, 9, f64::NAN, -1, -1), "车辆路径 1 下静态路径 staticCarRouteNo 重复: 2"),
            (s(5, "ok", 5, 9, f64::NAN, -1, -1), "静态车辆路径 carRouteNo(5) 必须等于父车辆路径编号(1)"),
            (s(5, "ok", 1, 9, f64::NAN, -1, -1), "静态车辆路径引用不存在的路段: 9"),
            (s(5, "ok", 1, 2, f64::NAN, -1, -1), "静态车辆路径 location 必须为有限非负数: NaN"),
            (s(5, "ok", 1, 2, 0.0, -1, -1), "静态车辆路径 volume 不能为负: -1"),
            (s(5, "ok", 1, 2, 0.0, 1, -1), "静态车辆路径 nodeId 不能为负: -1"),
        ];
        for (row, expected) in static_cases {
            assert_eq!(model.update_static_car_route(0, 0, row).unwrap_err(), expected);
        }
        assert_eq!(model.doc().to_xml(), healthy_doc, "校验失败不得改文档");
        assert_eq!(model.car_routes(), healthy_parents.as_slice());
        for (i, expected) in healthy_statics.iter().enumerate() {
            assert_eq!(model.static_car_routes(i), Some(expected.as_slice()));
        }
        assert!(!model.dirty(), "校验失败不得置脏");

        // 删父 0：其两条静态视图同步移除，父 1 的静态成为新的子表 0。
        model.remove_car_route(0).expect("删父 0");
        assert_eq!(model.car_routes().iter().map(|r| r.car_route_no).collect::<Vec<_>>(), [2]);
        assert_eq!(model.static_car_routes(0).unwrap().iter().map(|r| r.scr_name.as_str()).collect::<Vec<_>>(), ["SB"]);
        assert!(model.static_car_routes(1).is_none());
        let after_remove = model.doc().to_xml();
        assert!(!after_remove.contains("SA1") && after_remove.contains("SB"), "{after_remove}");

        // 历史坏行（volume=-1）：读取允许，更新被校验拒绝，但删除不跑校验、可删。
        let mut bad = NetworkEditModel::from_text(r#"<root><routes><route roadNo="1" length="100.0" geom="[0,0,0;100,0,0]"/><route roadNo="2" length="100.0" geom="[100,0,0;200,0,0]"/></routes><carRoutes><carRoute carRouteNo="1" crName="A" roadNo="1" location="0.0" carClass="" allCarType="false" nodeId="0"><staticCarRoutes staticCarRouteNo="1" scrName="Good" carRouteNo="1" desRoadNo="2" location="0.0" volume="1" nodeId="0"/><staticCarRoutes staticCarRouteNo="2" scrName="Bad" carRouteNo="1" desRoadNo="2" location="0.0" volume="-1" nodeId="0"/></carRoute></carRoutes></root>"#).expect("坏行读取允许");
        assert_eq!(bad.static_car_routes(0).unwrap()[1].volume, -1);
        assert_eq!(
            bad.update_static_car_route(0, 1, bad.static_car_routes(0).unwrap()[1].clone()).unwrap_err(),
            "静态车辆路径 volume 不能为负: -1"
        );
        bad.remove_static_car_route(0, 1).expect("删静态不跑校验");
        let cleaned = bad.doc().to_xml();
        assert!(cleaned.contains("Good") && !cleaned.contains("Bad"), "{cleaned}");
        assert!(bad.car_routes().len() == 1 && bad.static_car_routes(0).unwrap().len() == 1);
        assert_eq!(NetworkEditModel::from_text(&cleaned).expect("重读").static_car_routes(0).unwrap().len(), 1);
    }

    /// 更新、删末行、再新增，两个段的未知子节点处理不同。
    #[test]
    fn rsu_and_nmv_saved_xml_matches_pre_migration_bytes() {
        const EXPECTED: [&str; 3] = [
            r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;10,0,0]"/>
  </routes>
  <rsus>
    <rsu rsuName="A&amp;B" roadNo="1" location="[1,2]" radius="3" keep="k" rsuNo="1" status="false"/>
    <x/>
  </rsus>
  <nonMotorizedVehicles>
    <x/>
    <nonMotorizedVehInput startTime="1" endTime="8" roadNo="1" fino="2" volume="5" keep="v" fiName=" 骑行 "/>
  </nonMotorizedVehicles>
</root>
"#,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;10,0,0]"/>
  </routes>
  <rsus>
    <x/>
  </rsus>
</root>
"#,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;10,0,0]"/>
  </routes>
  <rsus>
    <x/>
    <rsu rsuName="A&amp;B" rsuNo="1" location="[1,2]" radius="3" roadNo="1" status="false"/>
  </rsus>
  <nonMotorizedVehicles>
    <nonMotorizedVehInput startTime="1" endTime="8" roadNo="1" fino="2" fiName=" 骑行 " volume="5"/>
  </nonMotorizedVehicles>
</root>
"#,
        ];
        fn check(m: &NetworkEditModel, index: usize) {
            let saved = m.doc().to_xml();
            assert_eq!(saved, EXPECTED[index]);
            let reopened = NetworkEditModel::from_text(&saved).unwrap();
            assert_eq!(reopened.rsu(), m.rsu());
            assert_eq!(reopened.nmv_inputs(), m.nmv_inputs());
        }

        let xml = concat!(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;10,0,0]"/></routes>"#,
            r#"<rsus><rsu rsuName="A" roadNo="1" location="[1,2]" radius="3" keep="k"/><x/></rsus>"#,
            r#"<nonMotorizedVehicles><x/><nonMotorizedVehInput startTime="1" endTime="8" roadNo="1" fino="2" volume="5" keep="v"/></nonMotorizedVehicles></root>"#,
        );
        let mut m = NetworkEditModel::from_text(xml).unwrap();
        let mut r = m.rsu().unwrap().clone();
        let mut n = m.nmv_inputs()[0].clone();
        r.name = "A&B".into();
        r.enabled = false;
        n.fi_name = " 骑行 ".into();
        m.update_rsu(r.clone()).unwrap();
        m.update_nmv_input(0, n.clone()).unwrap();
        check(&m, 0);
        m.remove_rsu().unwrap();
        m.remove_nmv_input(0).unwrap();
        check(&m, 1);
        m.add_rsu(r.clone()).unwrap();
        m.add_nmv_input(n.clone()).unwrap();
        check(&m, 2);
    }

    #[test]
    fn rsu_add_after_invalid_row_counts_only_same_named_elements() {
        let xml = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;10,0,0]"/></routes><rsus><x/><rsu rsuName="bad" location="[1]" radius="3"/></rsus></root>"#;
        let mut m = NetworkEditModel::from_text(xml).unwrap();
        let original = m.doc().to_xml();
        assert!(m.rsu().is_none());
        let row = RsuEdit {
            name: "new".into(), rsu_no: 1, x: 1.0, y: 2.0, radius: 3.0, road_no: 1, enabled: true,
        };
        m.add_rsu(row.clone()).unwrap();
        assert_eq!(m.rsu(), Some(&row));
        m.remove_rsu().unwrap();
        assert!(m.rsu().is_none());
        assert_eq!(m.doc().to_xml(), original);
    }

    #[test]
    fn nmv_update_checks_route_after_fields_and_preserves_both_views_on_failure() {
        let mut m = model();
        let before = m.doc().to_xml();
        let rows = m.nmv_inputs().to_vec();
        let mut bad = rows[0].clone();
        bad.road_no = 99;
        assert_eq!(m.update_nmv_input(0, bad.clone()).unwrap_err(), "NMV 输入引用不存在的路段: 99");
        bad.start_time = -1;
        assert_eq!(m.update_nmv_input(0, bad.clone()).unwrap_err(), "NMV startTime 不能为负: -1");
        assert_eq!(m.update_nmv_input(1, bad).unwrap_err(), "NMV 输入索引越界: 1");
        assert_eq!(m.nmv_inputs(), rows);
        assert_eq!(m.doc().to_xml(), before);
        assert!(!m.dirty());
    }

    #[test]
    fn rsu_view_update_add_remove_and_unknown_attrs_are_preserved() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" capacity="1000" name="主路" desp="" laneNum="1" length="100.0" width="12.0" roadLevel="一级" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes><lane roadsegId="1" laneNo="1" speed="30.0" width="3.5"/></lanes>
  <rsus>
    <rsu roadNo="1" rsuNo="1" rsuName="RSU_1" location="[10.5,20.25]" radius="200" status="true" height="10.0" phyRate="6000000.0"/>
  </rsus>
</root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析");
        let rsu = model.rsu().expect("读到主 RSU").clone();
        assert_eq!(
            rsu,
            RsuEdit {
                name: "RSU_1".into(),
                rsu_no: 1,
                x: 10.5,
                y: 20.25,
                radius: 200.0,
                road_no: 1,
                enabled: true,
            }
        );
        assert!(!model.dirty());
        // 更新：坐标/半径/状态/名称/编号/路段；未知属性 height/phyRate 保留。
        model
            .update_rsu(RsuEdit {
                name: "RSU_新".into(),
                rsu_no: 2,
                x: -5.0,
                y: 7.5,
                radius: 150.0,
                road_no: 1,
                enabled: false,
            })
            .expect("更新");
        assert!(model.dirty());
        assert_eq!(model.rsu().unwrap().name, "RSU_新");
        let out = model.doc().to_xml();
        assert!(out.contains(r#"rsuName="RSU_新""#), "{out}");
        assert!(out.contains(r#"rsuNo="2""#));
        assert!(out.contains(r#"location="[-5,7.5]""#), "{out}");
        assert!(out.contains(r#"radius="150""#));
        assert!(out.contains(r#"status="false""#));
        assert!(out.contains(r#"height="10.0""#), "未知属性保留: {out}");
        assert!(out.contains(r#"phyRate="6000000.0""#));
        // 校验失败不改模型
        assert!(model
            .update_rsu(RsuEdit {
                name: " ".into(),
                ..model.rsu().unwrap().clone()
            })
            .is_err());
        assert!(model
            .update_rsu(RsuEdit {
                radius: 0.0,
                ..model.rsu().unwrap().clone()
            })
            .is_err());
        assert!(model
            .update_rsu(RsuEdit {
                road_no: 99,
                ..model.rsu().unwrap().clone()
            })
            .is_err());
        assert!(model
            .update_rsu(RsuEdit {
                x: f64::NAN,
                ..model.rsu().unwrap().clone()
            })
            .is_err());
        assert_eq!(model.rsu().unwrap().name, "RSU_新");
        // 删除：段内无其他 rsu ⇒ <rsus> 段移除
        model.remove_rsu().expect("删除");
        assert!(model.rsu().is_none());
        assert!(!model.doc().to_xml().contains("<rsus>"));
        assert!(model.remove_rsu().is_err());
        // 新增：段重建
        model
            .add_rsu(RsuEdit {
                name: "RSU_A".into(),
                rsu_no: 1,
                x: 1.0,
                y: 2.0,
                radius: 100.0,
                road_no: 1,
                enabled: true,
            })
            .expect("新增");
        let out = model.doc().to_xml();
        assert!(out.contains("<rsus>"), "{out}");
        assert!(out.contains(r#"rsuName="RSU_A""#));
        assert!(out.contains(r#"location="[1,2]""#));
        // 重复新增拒绝
        assert!(model
            .add_rsu(RsuEdit {
                name: "RSU_B".into(),
                rsu_no: 1,
                x: 0.0,
                y: 0.0,
                radius: 50.0,
                road_no: 1,
                enabled: true,
            })
            .is_err());
        // 主库解析器能读到更新后的 RSU（写盘 + load_network 校验）
        let dir = std::env::temp_dir().join(format!("liikesim_rsu_edit_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rsu.xml");
        model.save_and_validate(&path).expect("保存并校验");
        let net = load_network(&path).expect("主库解析");
        let loaded = net.rsu.expect("主库读到 RSU");
        assert_eq!(loaded.name, "RSU_A");
        assert_eq!((loaded.x, loaded.y), (1.0, 2.0));
        assert_eq!(loaded.radius, 100.0);
        assert_eq!(loaded.road_no, 1);
        assert!(loaded.enabled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rsu_reads_absent_and_falls_back_like_the_network_parser() {
        let mut model = NetworkEditModel::from_text("<root><routes/></root>").expect("无 RSU");
        assert!(model.rsu().is_none());
        assert!(model
            .update_rsu(RsuEdit {
                name: "R".into(),
                rsu_no: 1,
                x: 0.0,
                y: 0.0,
                radius: 10.0,
                road_no: 1,
                enabled: true,
            })
            .is_err());
        // 坏/缺属性不阻断打开（与 Network::handle_rsu 一致，不报错）。
        // location="[1]" 不足两个数 ⇒ 无效 ⇒ 无主 RSU。
        let model = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><rsus><rsu rsuName="R" rsuNo="1" location="[1]" radius="10" roadNo="1"/></rsus></root>"#,
        )
        .expect("坏 RSU 不阻断打开");
        assert!(model.rsu().is_none(), "location 不足两个数按无效 RSU 忽略");
        // `[1,abc,2]`：filter_map 后 [1,2] ⇒ (1,2)（与 handle_rsu 同口径）。
        let model = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><rsus><rsu rsuName="R" rsuNo="x" location="[1,abc,2]" radius="10" roadNo="abc" status="yes"/></rsus></root>"#,
        )
        .expect("坏可选属性回落");
        let rsu = model.rsu().expect("有效 RSU（radius>0 且名字非空）");
        assert_eq!((rsu.x, rsu.y), (1.0, 2.0), "filter_map 跳过坏分量");
        assert_eq!(rsu.rsu_no, 1, "rsuNo 坏值回落 1");
        assert_eq!(rsu.road_no, 0, "roadNo 坏值回落 0");
        assert!(!rsu.enabled, "status 非 true ⇒ false");
        // 缺 status 默认启用；缺 rsuNo 默认 1。
        let model = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><rsus><rsu rsuName="R" location="[3,4]" radius="50" roadNo="1"/></rsus></root>"#,
        )
        .expect("缺省属性");
        let rsu = model.rsu().expect("有效 RSU");
        assert_eq!(rsu.rsu_no, 1);
        assert!(rsu.enabled, "缺 status 默认启用");
    }

    /// 读侧排除条件与仿真加载（`Network::handle_rsu`）同口径。
    /// 同一份文本两边各读一次，断言「编辑器取到主 RSU」与「仿真加载到 RSU」结论一致。
    #[test]
    fn rsu_read_eligibility_matches_simulation_loader() {
        let dir = std::env::temp_dir().join(format!("liikesim_rsu_parity_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rsu_parity.xml");
        for radius in ["200", "0", "-1", "NaN", "abc", "inf"] {
            let xml = format!(
                r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><rsus><rsu rsuName="R" rsuNo="1" location="[1,2]" radius="{radius}" roadNo="1"/></rsus></root>"#
            );
            let model = NetworkEditModel::from_text(&xml).expect("坏 RSU 不阻断打开");
            std::fs::write(&path, &xml).unwrap();
            let net = load_network(&path).expect("坏 RSU 不阻断仿真加载");
            assert_eq!(
                model.rsu().is_some(),
                net.rsu.is_some(),
                "radius={radius}：编辑器与仿真对同一份文本的结论不一致"
            );
        }
        // 有效行在前、NaN 行在后：两边都取前面那条有效行。
        let xml = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><rsus><rsu rsuName="good" rsuNo="1" location="[1,2]" radius="200" roadNo="1"/><rsu rsuName="bad" rsuNo="2" location="[3,4]" radius="NaN" roadNo="1"/></rsus></root>"#;
        let model = NetworkEditModel::from_text(xml).expect("NaN 行不阻断打开");
        std::fs::write(&path, xml).unwrap();
        let net = load_network(&path).expect("NaN 行不阻断仿真加载");
        assert_eq!(model.rsu().map(|r| r.name.as_str()), Some("good"));
        assert_eq!(net.rsu.map(|r| r.name), Some("good".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 未知兄弟不占序号，坏 RSU 占序号但不能接任。
    #[test]
    fn rsu_mixed_children_update_targets_last_valid_even_before_invalid_tail() {
        let xml = concat!(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;10,0,0]"/></routes>"#,
            r#"<rsus><x/><rsu rsuName="first" location="[1,2]" radius="1"/><rsu/>"#,
            r#"<rsu rsuName="main" location="[3,4]" radius="2" roadNo="1" keep="yes"><child/></rsu>"#,
            r#"<rsu rsuName="bad"/></rsus></root>"#,
        );
        let mut m = NetworkEditModel::from_text(xml).unwrap();
        let mut row = m.rsu().unwrap().clone();
        assert_eq!(row.name, "main");
        row.name = "changed".into();
        m.update_rsu(row.clone()).unwrap();
        let saved = m.doc().to_xml();
        assert!(!saved.contains(r#"rsuName="main""#), "{saved}");
        assert!(saved.contains(r#"<rsu rsuName="bad"/>"#));
        assert!(saved.contains(r#"keep="yes""#) && saved.contains("<child/>"));
        assert_eq!(NetworkEditModel::from_text(&saved).unwrap().rsu(), Some(&row));
        m.remove_rsu().unwrap();
        assert_eq!(m.rsu().unwrap().name, "first");
        m.remove_rsu().unwrap();
        assert!(m.rsu().is_none());
        let saved = m.doc().to_xml();
        assert!(saved.contains("<x/>") && saved.contains("<rsu/>"));
        assert!(saved.contains(r#"<rsu rsuName="bad"/>"#));
    }

    #[test]
    fn rsu_mixed_children_remove_and_readd_preserve_non_rows() {
        for sibling in ["<x/>", "<!--before-->", "<x><rsu/></x>"] {
            let xml = format!(r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;10,0,0]"/></routes><rsus>{sibling}<rsu rsuName="A" location="[1,2]" radius="3" roadNo="1"/></rsus></root>"#);
            let mut m = NetworkEditModel::from_text(&xml).unwrap();
            let mut row = m.rsu().unwrap().clone();
            m.remove_rsu().unwrap();
            assert!(m.dirty() && m.rsu().is_none());
            let empty = m.doc().to_xml();
            m.add_rsu(row.clone()).unwrap();
            row.name = "B".into();
            m.update_rsu(row.clone()).unwrap();
            assert_eq!(NetworkEditModel::from_text(&m.doc().to_xml()).unwrap().rsu(), Some(&row));
            m.remove_rsu().unwrap();
            assert_eq!(m.doc().to_xml(), empty);
        }
    }

    #[test]
    fn rsu_multiple_elements_edit_last_valid_and_preserve_unknown_children() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <rsus>
    <rsu rsuName="RSU_1" rsuNo="1" location="[1,1]" radius="100" roadNo="1" status="true"/>
    <rsu rsuName="RSU_2" rsuNo="2" location="[2,2]" radius="200" roadNo="1" status="true" keep="x"/>
    <x a="1"/>
  </rsus>
</root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析");
        // 与 Network::handle_rsu 一致：后者覆盖前者 ⇒ 主 RSU = RSU_2（第二条有效）。
        assert_eq!(model.rsu().unwrap().name, "RSU_2");
        model
            .update_rsu(RsuEdit {
                name: "RSU_2改".into(),
                ..model.rsu().unwrap().clone()
            })
            .expect("更新主 RSU");
        let out = model.doc().to_xml();
        assert!(out.contains(r#"rsuName="RSU_1""#), "第一条 RSU 原样保留: {out}");
        assert!(out.contains(r#"rsuName="RSU_2改""#), "{out}");
        assert!(out.contains(r#"keep="x""#), "未知属性保留: {out}");
        // 删除主 RSU（RSU_2）：前面的有效 RSU_1 成为新的主 RSU（与 Network 重读一致）。
        model.remove_rsu().expect("删除主 RSU");
        assert_eq!(model.rsu().expect("仍有 RSU_1").name, "RSU_1");
        let out = model.doc().to_xml();
        assert!(!out.contains("RSU_2"), "{out}");
        // 删除 RSU_1：段内仍有未知子节点 `<x>` ⇒ 保留 `<rsus>` 段与 `<x>`。
        model.remove_rsu().expect("删除 RSU_1");
        assert!(model.rsu().is_none());
        let out = model.doc().to_xml();
        assert!(out.contains("<x a=\"1\"/>"), "未知子节点不得被连带删除: {out}");
        assert!(out.contains("<rsus>"), "段内有未知子节点时保留段: {out}");
    }

    /// 依次更新/删除非首行、保留未知节点、创建/清空两段。
    #[test]
    fn transect_and_greenbelt_preserve_saved_xml_bytes() {
        const EXPECTED: [&str; 5] = [
            r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <greenbelts>
    <greenbelt num="1"/>
    <x/>
    <greenbelt keep="a" num="2" geom="[0.0,0.0,0.0;2.0,-2.5,4.0]" greenbeltWidth="1.25">
      <child/>
    </greenbelt>
  </greenbelts>
  <transects>
    <transect roadNo="1" transectNo="1" sectionIndex="0"/>
    <y/>
    <transect keep="b" roadNo="1" transectNo="2" sectionIndex="3" transectName="A&amp;B" location="4.5" coordinates=" 1,2;3,4 "/>
  </transects>
</root>
"#,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <greenbelts>
    <greenbelt num="1"/>
    <x/>
  </greenbelts>
  <transects>
    <transect roadNo="1" transectNo="1" sectionIndex="0"/>
    <y/>
  </transects>
</root>
"#,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <greenbelts>
    <x/>
  </greenbelts>
  <transects>
    <y/>
  </transects>
</root>
"#,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <greenbelts>
    <greenbelt num="2" geom="[0.0,0.0,0.0;2.0,-2.5,4.0]" greenbeltWidth="1.25"/>
  </greenbelts>
  <transects>
    <transect roadNo="1" transectNo="2" transectName="A&amp;B" location="4.5" coordinates=" 1,2;3,4 " sectionIndex="3"/>
  </transects>
</root>
"#,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
</root>
"#,
        ];
        fn check(model: &NetworkEditModel, index: usize) {
            assert!(model.dirty());
            let xml = model.doc().to_xml();
            assert_eq!(xml, EXPECTED[index]);
            let reopened = NetworkEditModel::from_text(&xml).unwrap();
            assert_eq!(reopened.greenbelts(), model.greenbelts());
            assert_eq!(reopened.transects(), model.transects());
        }
        let xml = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><greenbelts><greenbelt num="1"/><x/><greenbelt keep="a" num="2" geom="[0,0,0;2,3,4]" greenbeltWidth="3"><child/></greenbelt></greenbelts><transects><transect roadNo="1" transectNo="1" sectionIndex="0"/><y/><transect keep="b" roadNo="1" transectNo="2" sectionIndex="3"/></transects></root>"#;
        let mut model = NetworkEditModel::from_text(xml).unwrap();
        let mut g = model.greenbelts()[1].clone();
        let mut t = model.transects()[1].clone();
        g.geom[1].y = -2.5;
        g.greenbelt_width = 1.25;
        t.transect_name = "A&B".into();
        t.coordinates = " 1,2;3,4 ".into();
        t.location = 4.5;
        model.update_greenbelt(1, g.clone()).unwrap();
        model.update_transect(1, t.clone()).unwrap();
        check(&model, 0);
        model.remove_greenbelt(1).unwrap();
        model.remove_transect(1).unwrap();
        check(&model, 1);
        model.remove_greenbelt(0).unwrap();
        model.remove_transect(0).unwrap();
        check(&model, 2);
        let mut model = NetworkEditModel::from_text(r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes></root>"#).unwrap();
        model.add_greenbelt(g).unwrap();
        model.add_transect(t).unwrap();
        check(&model, 3);
        model.remove_greenbelt(0).unwrap();
        model.remove_transect(0).unwrap();
        check(&model, 4);
    }

    #[test]
    fn greenbelt_view_update_add_remove_and_validation() {
        let xml = r#"<root>
  <routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes>
  <greenbelts>
    <greenbelt num="1" geom="[0,0,0;10,0,0;10,5,0]" greenbeltWidth="3.5" keep="x"/>
    <x a="1"/>
  </greenbelts>
</root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析");
        let gb = model.greenbelts();
        assert_eq!(gb.len(), 1);
        assert_eq!(gb[0].num, 1);
        assert_eq!(gb[0].greenbelt_width, 3.5);
        assert_eq!(gb[0].geom.len(), 3);
        assert!(!model.dirty());
        // 更新：只改已知属性，未知属性 keep 与未知子节点 <x> 保留。
        model
            .update_greenbelt(
                0,
                GreenbeltEdit {
                    num: 2,
                    geom: vec![
                        RoutePoint { x: 0.0, y: 0.0, z: 0.0 },
                        RoutePoint { x: 20.0, y: 5.0, z: 0.0 },
                    ],
                    greenbelt_width: 4.0,
                },
            )
            .expect("更新");
        assert!(model.dirty(), "更新成功必须标脏");
        let out = model.doc().to_xml();
        assert!(out.contains(r#"num="2""#), "{out}");
        assert!(out.contains(r#"greenbeltWidth="4""#), "{out}");
        assert!(out.contains(r#"keep="x""#), "未知属性保留: {out}");
        assert!(out.contains("<x a=\"1\"/>"), "未知子节点保留: {out}");
        assert!(
            out.contains("geom=\"[0.0,0.0,0.0;20.0,5.0,0.0]\""),
            "geom 规范文本: {out}"
        );
        // 校验失败不改模型
        let before = model.greenbelts()[0].clone();
        for bad in [
            GreenbeltEdit {
                num: 0,
                ..before.clone()
            },
            GreenbeltEdit {
                greenbelt_width: 0.0,
                ..before.clone()
            },
            GreenbeltEdit {
                greenbelt_width: f64::NAN,
                ..before.clone()
            },
            GreenbeltEdit {
                geom: vec![RoutePoint { x: 0.0, y: 0.0, z: 0.0 }],
                ..before.clone()
            },
            GreenbeltEdit {
                geom: vec![
                    RoutePoint { x: 0.0, y: 0.0, z: 0.0 },
                    RoutePoint { x: 0.0, y: 0.0, z: 0.0 },
                ],
                ..before.clone()
            },
        ] {
            assert!(model.update_greenbelt(0, bad).is_err());
        }
        assert_eq!(model.greenbelts()[0], before, "校验失败不改模型");
        // 同 num 自更新（只改宽度/几何）必须成功（skip_index 自匹配不算重复）。
        model
            .update_greenbelt(
                0,
                GreenbeltEdit {
                    greenbelt_width: 5.0,
                    ..before.clone()
                },
            )
            .expect("同 num 更新宽度应成功");
        assert_eq!(model.greenbelts()[0].greenbelt_width, 5.0);
        assert_eq!(model.greenbelts()[0].num, 2);
        // 改成与另一条重复的 num 拒绝：先新增 num=3，再把第 0 条改成 3。
        model
            .add_greenbelt(GreenbeltEdit {
                num: 3,
                geom: before.geom.clone(),
                greenbelt_width: 1.5,
            })
            .expect("新增");
        assert!(model
            .update_greenbelt(
                0,
                GreenbeltEdit {
                    num: 3,
                    ..before.clone()
                },
            )
            .is_err());
        // 越界 update/remove 报错。
        assert!(model.update_greenbelt(99, before.clone()).is_err());
        assert!(model.remove_greenbelt(99).is_err());
        // 新增重复 num 拒绝。
        assert!(model
            .add_greenbelt(GreenbeltEdit {
                num: 2,
                geom: before.geom.clone(),
                greenbelt_width: 1.0,
            })
            .is_err());
        // 新增唯一 num。
        let len_before = model.greenbelts().len();
        model
            .add_greenbelt(GreenbeltEdit {
                num: 4,
                geom: before.geom.clone(),
                greenbelt_width: 1.0,
            })
            .expect("新增");
        assert_eq!(model.greenbelts().len(), len_before + 1);
        // 删掉 num=4（新增的）后回到 2 条（num=2 与 num=3）。
        model.remove_greenbelt(len_before).expect("删除新增");
        assert_eq!(model.greenbelts().len(), len_before);
        // 删除第 0 条：未知子节点保留段。
        model.remove_greenbelt(0).expect("删除");
        assert_eq!(model.greenbelts().len(), 1);
        assert_eq!(model.greenbelts()[0].num, 3);
        let out = model.doc().to_xml();
        assert!(out.contains("<x a=\"1\"/>"), "{out}");
        // 删除最后一条后段内仍有未知子节点 ⇒ 保留段。
        model.remove_greenbelt(0).expect("删除");
        assert!(model.greenbelts().is_empty());
        assert!(model.doc().to_xml().contains("<greenbelts>"));
        // 写盘 + 回读。
        let dir = std::env::temp_dir().join(format!("liikesim_greenbelt_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("greenbelt.xml");
        model
            .add_greenbelt(GreenbeltEdit {
                num: 5,
                geom: vec![
                    RoutePoint { x: 0.0, y: 0.0, z: 0.0 },
                    RoutePoint { x: 30.0, y: 0.0, z: 0.0 },
                ],
                greenbelt_width: 2.5,
            })
            .expect("新增");
        model.save_and_validate(&path).expect("保存并校验");
        let reloaded = NetworkEditModel::from_file(&path).expect("回读");
        assert_eq!(reloaded.greenbelts().len(), 1);
        assert_eq!(reloaded.greenbelts()[0].num, 5);
        assert_eq!(reloaded.greenbelts()[0].greenbelt_width, 2.5);
        assert_eq!(reloaded.greenbelts()[0].geom.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn greenbelt_reads_missing_section_and_rejects_bad_attrs() {
        let model = NetworkEditModel::from_text("<root><routes/></root>").expect("无绿化带");
        assert!(model.greenbelts().is_empty());
        let bad_geom = NetworkEditModel::from_text(
            r#"<root><greenbelts><greenbelt num="1" geom="[0,0;1]" greenbeltWidth="2"/></greenbelts></root>"#,
        );
        assert!(bad_geom.is_err(), "坏 geom 拒绝");
        let bad_num = NetworkEditModel::from_text(
            r#"<root><greenbelts><greenbelt num="x" geom="[0,0;1,0]" greenbeltWidth="2"/></greenbelts></root>"#,
        );
        assert!(bad_num.is_err(), "坏 num 拒绝");
        // greenbeltWidth 缺省按 0（原版 Double.parseDouble 缺属性会抛，这里读取宽松、写时校验）。
        let default_width = NetworkEditModel::from_text(
            r#"<root><greenbelts><greenbelt num="1" geom="[0,0;1,0]"/></greenbelts></root>"#,
        )
        .expect("缺省宽度");
        assert_eq!(default_width.greenbelts()[0].greenbelt_width, 0.0);
        // 最后一条且段内无未知子节点：删除后整段移除。
        let mut single = NetworkEditModel::from_text(
            r#"<root><greenbelts><greenbelt num="1" geom="[0,0;1,0]" greenbeltWidth="2"/></greenbelts></root>"#,
        )
        .expect("单条");
        single.remove_greenbelt(0).expect("删除");
        assert!(
            !single.doc().to_xml().contains("<greenbelts>"),
            "空段且无未知子节点应移除: {}",
            single.doc().to_xml()
        );
    }

    #[test]
    fn transect_view_update_add_remove_and_validation() {
        let xml = r#"<root>
  <routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes>
  <transects>
    <transect roadNo="1" transectNo="1" transectName="T1" location="30" coordinates="1,0;1,3" sectionIndex="2" keep="x"/>
    <y b="2"/>
  </transects>
</root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析");
        let t = model.transects();
        assert_eq!(t.len(), 1);
        assert_eq!(
            (t[0].road_no, t[0].transect_no, t[0].section_index),
            (1, 1, 2)
        );
        assert_eq!(t[0].transect_name, "T1");
        assert_eq!(t[0].location, 30.0);
        assert_eq!(t[0].coordinates, "1,0;1,3");
        assert!(!model.dirty());
        // 更新（同编号改位置）：未知属性 keep 与未知子节点 <y> 保留。
        model
            .update_transect(
                0,
                TransectEdit {
                    location: 42.5,
                    transect_name: "T1b".into(),
                    coordinates: "2,0;2,5".into(),
                    ..t[0].clone()
                },
            )
            .expect("更新");
        assert!(model.dirty(), "更新成功必须标脏");
        let out = model.doc().to_xml();
        assert!(out.contains(r#"transectName="T1b""#), "{out}");
        assert!(out.contains(r#"location="42.5""#), "{out}");
        assert!(out.contains(r#"coordinates="2,0;2,5""#), "coordinates 写入: {out}");
        assert!(out.contains(r#"sectionIndex="2""#), "{out}");
        assert!(out.contains(r#"keep="x""#), "未知属性保留: {out}");
        assert!(out.contains("<y b=\"2\"/>"), "未知子节点保留: {out}");
        // 校验失败不改模型。
        let before = model.transects()[0].clone();
        for bad in [
            TransectEdit { transect_no: 0, ..before.clone() },
            TransectEdit { road_no: 99, ..before.clone() },
            TransectEdit { location: -1.0, ..before.clone() },
            TransectEdit { location: f64::NAN, ..before.clone() },
            TransectEdit { section_index: -1, ..before.clone() },
            TransectEdit { transect_name: "T\u{1}".into(), ..before.clone() },
            TransectEdit { coordinates: "1,0\u{2}".into(), ..before.clone() },
        ] {
            assert!(model.update_transect(0, bad).is_err());
        }
        assert_eq!(model.transects()[0], before, "校验失败不改模型");
        // 越界 update/remove 报错。
        assert!(model.update_transect(99, before.clone()).is_err());
        assert!(model.remove_transect(99).is_err());
        // 新增：重复编号拒绝；唯一编号成功（段存在则追加）。
        assert!(model
            .add_transect(TransectEdit { transect_no: 1, ..before.clone() })
            .is_err());
        model
            .add_transect(TransectEdit {
                transect_no: 3,
                location: 10.0,
                ..before.clone()
            })
            .expect("新增");
        assert_eq!(model.transects().len(), 2);
        // 改成与另一条重复的编号拒绝。
        assert!(model
            .update_transect(0, TransectEdit { transect_no: 3, ..before.clone() })
            .is_err());
        // 删除第 0 条：未知子节点保留段。
        model.remove_transect(0).expect("删除");
        assert_eq!(model.transects().len(), 1);
        assert_eq!(model.transects()[0].transect_no, 3);
        assert!(model.doc().to_xml().contains("<y b=\"2\"/>"));
        // 写盘 + 回读。
        let dir = std::env::temp_dir().join(format!("liikesim_transect_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("transect.xml");
        model.save_and_validate(&path).expect("保存并校验");
        let reloaded = NetworkEditModel::from_file(&path).expect("回读");
        assert_eq!(reloaded.transects().len(), 1);
        assert_eq!(reloaded.transects()[0].transect_no, 3);
        assert_eq!(reloaded.transects()[0].transect_name, "T1b");
        assert_eq!(reloaded.transects()[0].location, 10.0);
        assert_eq!(reloaded.transects()[0].coordinates, "2,0;2,5");
        assert_eq!(reloaded.transects()[0].section_index, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn transect_reads_missing_section_defaults_and_rejects_bad_attrs() {
        let model = NetworkEditModel::from_text("<root><routes/></root>").expect("无断面");
        assert!(model.transects().is_empty());
        // 缺省：location=0、name/coordinates 空串。
        let model = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0;1,0]"/></routes><transects><transect roadNo="1" transectNo="2" sectionIndex="0"/></transects></root>"#,
        )
        .expect("缺省属性");
        assert_eq!(model.transects()[0].location, 0.0);
        assert_eq!(model.transects()[0].transect_name, "");
        assert_eq!(model.transects()[0].coordinates, "");
        // 必填整数缺失/非法 ⇒ Err。
        for bad in [
            r#"<root><transects><transect transectNo="1" sectionIndex="0"/></transects></root>"#,
            r#"<root><transects><transect roadNo="1" transectNo="x" sectionIndex="0"/></transects></root>"#,
            r#"<root><transects><transect roadNo="1" transectNo="1"/></transects></root>"#,
            r#"<root><transects><transect roadNo="1" transectNo="1" location="abc" sectionIndex="0"/></transects></root>"#,
        ] {
            assert!(
                NetworkEditModel::from_text(bad).is_err(),
                "坏断面属性应拒绝: {bad}"
            );
        }
        // 单条且段内无未知子节点：删除后整段移除。
        let mut single = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0;1,0]"/></routes><transects><transect roadNo="1" transectNo="1" sectionIndex="0"/></transects></root>"#,
        )
        .expect("单条");
        single.remove_transect(0).expect("删除");
        assert!(
            !single.doc().to_xml().contains("<transects>"),
            "空段且无未知子节点应移除: {}",
            single.doc().to_xml()
        );
    }

    #[test]
    fn queue_counter_view_update_add_remove_and_validation() {
        let xml = r#"<root>
  <routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes>
  <queueCounters>
    <queueCounter id="5" roadNo="1" qcNo="1" qcName="Q1" location="30" nodeId="7" keep="x"/>
    <z c="3"/>
  </queueCounters>
</root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析");
        let q = model.queue_counters();
        assert_eq!(q.len(), 1);
        assert_eq!((q[0].id, q[0].road_no, q[0].qc_no, q[0].node_id), (5, 1, 1, 7));
        assert_eq!(q[0].qc_name, "Q1");
        assert_eq!(q[0].location, 30.0);
        assert!(!model.dirty());
        // 更新：只改已知属性，未知属性 keep 与未知子节点 <z> 保留。
        model
            .update_queue_counter(
                0,
                QueueCounterEdit {
                    qc_name: "Q1b".into(),
                    location: 42.5,
                    qc_no: 2,
                    node_id: 9,
                    ..q[0].clone()
                },
            )
            .expect("更新");
        assert!(model.dirty(), "更新成功必须标脏");
        let out = model.doc().to_xml();
        assert!(out.contains(r#"qcName="Q1b""#), "{out}");
        assert!(out.contains(r#"location="42.5""#), "{out}");
        assert!(out.contains(r#"qcNo="2""#), "{out}");
        assert!(out.contains(r#"nodeId="9""#), "{out}");
        assert!(out.contains(r#"keep="x""#), "未知属性保留: {out}");
        assert!(out.contains("<z c=\"3\"/>"), "未知子节点保留: {out}");
        // 校验失败不改模型。
        let before = model.queue_counters()[0].clone();
        for bad in [
            QueueCounterEdit { id: 0, ..before.clone() },
            QueueCounterEdit { qc_no: 0, ..before.clone() },
            QueueCounterEdit { road_no: 99, ..before.clone() },
            QueueCounterEdit { location: -1.0, ..before.clone() },
            QueueCounterEdit { location: f64::NAN, ..before.clone() },
            QueueCounterEdit { node_id: -1, ..before.clone() },
            QueueCounterEdit { qc_name: "Q\u{1}".into(), ..before.clone() },
        ] {
            assert!(model.update_queue_counter(0, bad).is_err());
        }
        assert_eq!(model.queue_counters()[0], before, "校验失败不改模型");
        // 越界 update/remove 报错。
        assert!(model.update_queue_counter(99, before.clone()).is_err());
        assert!(model.remove_queue_counter(99).is_err());
        // 新增：重复 id / 重复 qcNo 拒绝；唯一 id+qcNo 成功。
        assert!(model
            .add_queue_counter(QueueCounterEdit { qc_no: 9, ..before.clone() })
            .is_err());
        assert!(model
            .add_queue_counter(QueueCounterEdit { id: 6, ..before.clone() })
            .is_err());
        model
            .add_queue_counter(QueueCounterEdit {
                id: 6,
                qc_no: 9,
                qc_name: "Q9".into(),
                location: 10.0,
                ..before.clone()
            })
            .expect("新增");
        assert_eq!(model.queue_counters().len(), 2);
        assert!(model.dirty(), "新增成功必须标脏");
        // 改成与另一条重复的 id / qcNo 拒绝。
        assert!(model
            .update_queue_counter(0, QueueCounterEdit { id: 6, ..before.clone() })
            .is_err());
        assert!(model
            .update_queue_counter(0, QueueCounterEdit { qc_no: 9, ..before.clone() })
            .is_err());
        // 删除第 0 条：未知子节点保留段。
        model.remove_queue_counter(0).expect("删除");
        assert_eq!(model.queue_counters().len(), 1);
        assert_eq!(model.queue_counters()[0].id, 6);
        assert!(model.dirty(), "删除成功必须标脏");
        assert!(model.doc().to_xml().contains("<z c=\"3\"/>"));
        // 写盘 + 回读。
        let dir = std::env::temp_dir().join(format!("liikesim_queue_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("queue.xml");
        model.save_and_validate(&path).expect("保存并校验");
        let reloaded = NetworkEditModel::from_file(&path).expect("回读");
        assert_eq!(reloaded.queue_counters().len(), 1);
        let r = &reloaded.queue_counters()[0];
        assert_eq!((r.id, r.qc_no, r.node_id), (6, 9, 9));
        assert_eq!(r.qc_name, "Q9");
        assert_eq!(r.location, 10.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn queue_counter_reads_missing_section_defaults_and_rejects_bad_attrs() {
        let model = NetworkEditModel::from_text("<root><routes/></root>").expect("无排队计数器");
        assert!(model.queue_counters().is_empty());
        // 缺省：location=0、qcName 空串。
        let model = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0;1,0]"/></routes><queueCounters><queueCounter id="1" roadNo="1" qcNo="1" nodeId="2"/></queueCounters></root>"#,
        )
        .expect("缺省属性");
        assert_eq!(model.queue_counters()[0].location, 0.0);
        assert_eq!(model.queue_counters()[0].qc_name, "");
        // 必填整数缺失/非法 ⇒ Err。
        for bad in [
            r#"<root><queueCounters><queueCounter roadNo="1" qcNo="1" nodeId="2"/></queueCounters></root>"#,
            r#"<root><queueCounters><queueCounter id="1" roadNo="1" qcNo="1"/></queueCounters></root>"#,
            r#"<root><queueCounters><queueCounter id="x" roadNo="1" qcNo="1" nodeId="2"/></queueCounters></root>"#,
            r#"<root><queueCounters><queueCounter id="1" roadNo="1" qcNo="1" nodeId="2" location="abc"/></queueCounters></root>"#,
        ] {
            assert!(
                NetworkEditModel::from_text(bad).is_err(),
                "坏排队计数器属性应拒绝: {bad}"
            );
        }
        // 单条且段内无未知子节点：删除后整段移除。
        let mut single = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0;1,0]"/></routes><queueCounters><queueCounter id="1" roadNo="1" qcNo="1" nodeId="2"/></queueCounters></root>"#,
        )
        .expect("单条");
        single.remove_queue_counter(0).expect("删除");
        assert!(
            !single.doc().to_xml().contains("<queueCounters>"),
            "空段且无未知子节点应移除: {}",
            single.doc().to_xml()
        );
        // 读侧宽容（允许重复 id）：两条同 id 时仍可编辑（保留自身 id 不算重复）。
        let mut dup = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0;1,0]"/></routes><queueCounters><queueCounter id="5" roadNo="1" qcNo="1" nodeId="2"/><queueCounter id="5" roadNo="1" qcNo="2" nodeId="2"/></queueCounters></root>"#,
        )
        .expect("重复 id 读取宽容");
        let first = dup.queue_counters()[0].clone();
        dup.update_queue_counter(0, QueueCounterEdit { qc_name: "Q".into(), ..first })
            .expect("同 id 记录只改名称应成功");
        assert_eq!(dup.queue_counters()[0].qc_name, "Q");
    }

    #[test]
    fn expected_speed_view_update_add_remove_and_validation() {
        let xml = r#"<root>
  <routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/><route roadNo="2" laneNum="1" geom="[0,0,0;100,0,0]"/></routes>
  <lanes><lane roadsegId="1" laneNo="1" speed="20" width="3.5"/><lane roadsegId="2" laneNo="1" speed="20" width="3.5"/></lanes>
  <expectedSpeeds>
    <expectedSpeed id="5" startTime="0" endTime="60" roadNo="1" laneNo="1" esNo="1" esName="E1" location="30"
      esDistribution1="0.2" esDistribution2="0.2" esDistribution3="0.2" esDistribution4="0.2" esDistribution5="0.1"
      esDistribution6="0.1" nodeId="7" keep="x"/>
    <w d="4"/>
  </expectedSpeeds>
</root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析");
        let e = model.expected_speeds();
        assert_eq!(e.len(), 1);
        assert_eq!((e[0].id, e[0].start_time, e[0].end_time), (5, 0, 60));
        assert_eq!((e[0].road_no, e[0].lane_no, e[0].es_no, e[0].node_id), (1, 1, 1, 7));
        assert_eq!(e[0].es_name, "E1");
        assert_eq!(e[0].location, 30.0);
        assert_eq!(e[0].es_distribution1, "0.2");
        assert_eq!(e[0].es_distribution6, "0.1");
        assert!(!model.dirty());
        // 更新：改名称/位置/分布6/结束时间，未知属性 keep 与未知子节点 <w> 保留。
        model
            .update_expected_speed(
                0,
                ExpectedSpeedEdit {
                    es_name: "E1b".into(),
                    location: 42.5,
                    es_distribution6: "0.15".into(),
                    es_distribution1: "0.3".into(),
                    es_distribution5: "0.05".into(),
                    end_time: 90,
                    start_time: 10,
                    road_no: 2,
                    lane_no: 1,
                    node_id: 8,
                    ..e[0].clone()
                },
            )
            .expect("更新");
        assert!(model.dirty(), "更新成功必须标脏");
        let out = model.doc().to_xml();
        assert!(out.contains(r#"esName="E1b""#), "{out}");
        assert!(out.contains(r#"location="42.5""#), "{out}");
        assert!(out.contains(r#"esDistribution1="0.3""#), "{out}");
        assert!(out.contains(r#"esDistribution5="0.05""#), "{out}");
        assert!(out.contains(r#"esDistribution6="0.15""#), "{out}");
        assert!(out.contains(r#"endTime="90""#), "{out}");
        assert!(out.contains(r#"startTime="10""#), "{out}");
        assert!(out.contains(r#"roadNo="2""#), "{out}");
        assert!(out.contains(r#"laneNo="1""#), "{out}");
        assert!(out.contains(r#"nodeId="8""#), "{out}");
        assert!(out.contains(r#"keep="x""#), "未知属性保留: {out}");
        assert!(out.contains("<w d=\"4\"/>"), "未知子节点保留: {out}");
        // 校验失败不改模型。
        let before = model.expected_speeds()[0].clone();
        for bad in [
            ExpectedSpeedEdit { id: 0, ..before.clone() },
            ExpectedSpeedEdit { es_no: 0, ..before.clone() },
            ExpectedSpeedEdit { road_no: 99, ..before.clone() },
            ExpectedSpeedEdit { lane_no: 99, ..before.clone() },
            ExpectedSpeedEdit { node_id: -1, ..before.clone() },
            ExpectedSpeedEdit { start_time: -1, ..before.clone() },
            ExpectedSpeedEdit { end_time: 10, start_time: 20, ..before.clone() },
            ExpectedSpeedEdit { location: -1.0, ..before.clone() },
            ExpectedSpeedEdit { location: f64::NAN, ..before.clone() },
            ExpectedSpeedEdit { es_name: "E\u{1}".into(), ..before.clone() },
            ExpectedSpeedEdit { es_distribution2: "0\u{2}".into(), ..before.clone() },
        ] {
            assert!(model.update_expected_speed(0, bad).is_err());
        }
        assert_eq!(model.expected_speeds()[0], before, "校验失败不改模型");
        // 越界 update/remove 报错。
        assert!(model.update_expected_speed(99, before.clone()).is_err());
        assert!(model.remove_expected_speed(99).is_err());
        // 新增：重复 id / 重复 esNo 拒绝；唯一 id+esNo 成功。
        assert!(model
            .add_expected_speed(ExpectedSpeedEdit { es_no: 9, ..before.clone() })
            .is_err());
        assert!(model
            .add_expected_speed(ExpectedSpeedEdit { id: 6, ..before.clone() })
            .is_err());
        model
            .add_expected_speed(ExpectedSpeedEdit {
                id: 6,
                es_no: 9,
                es_name: "E9".into(),
                location: 10.0,
                ..before.clone()
            })
            .expect("新增");
        assert_eq!(model.expected_speeds().len(), 2);
        assert!(model.dirty(), "新增成功必须标脏");
        // 改成与另一条重复的 id / esNo 拒绝。
        assert!(model
            .update_expected_speed(0, ExpectedSpeedEdit { id: 6, ..before.clone() })
            .is_err());
        assert!(model
            .update_expected_speed(0, ExpectedSpeedEdit { es_no: 9, ..before.clone() })
            .is_err());
        // 删除第 0 条：未知子节点保留段。
        model.remove_expected_speed(0).expect("删除");
        assert_eq!(model.expected_speeds().len(), 1);
        assert_eq!(model.expected_speeds()[0].id, 6);
        assert!(model.dirty(), "删除成功必须标脏");
        assert!(model.doc().to_xml().contains("<w d=\"4\"/>"));
        // 写盘 + 回读。
        let dir = std::env::temp_dir().join(format!("liikesim_expected_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("expected.xml");
        model.save_and_validate(&path).expect("保存并校验");
        let reloaded = NetworkEditModel::from_file(&path).expect("回读");
        assert_eq!(reloaded.expected_speeds().len(), 1);
        let r = &reloaded.expected_speeds()[0];
        assert_eq!((r.id, r.es_no, r.end_time, r.node_id), (6, 9, 90, 8));
        assert_eq!((r.road_no, r.lane_no, r.start_time), (2, 1, 10));
        assert_eq!(r.es_name, "E9");
        assert_eq!(r.location, 10.0);
        assert_eq!(r.es_distribution1, "0.3");
        assert_eq!(r.es_distribution5, "0.05");
        assert_eq!(r.es_distribution6, "0.15");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expected_speed_reads_missing_section_defaults_and_rejects_bad_attrs() {
        let model = NetworkEditModel::from_text("<root><routes/></root>").expect("无期望速度");
        assert!(model.expected_speeds().is_empty());
        // 缺省：location=0、esName/分布空串。
        let model = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0;1,0]"/></routes><lanes><lane roadsegId="1" laneNo="1"/></lanes><expectedSpeeds><expectedSpeed id="1" startTime="0" endTime="10" roadNo="1" laneNo="1" esNo="1" nodeId="2"/></expectedSpeeds></root>"#,
        )
        .expect("缺省属性");
        let e = &model.expected_speeds()[0];
        assert_eq!(e.location, 0.0);
        assert_eq!(e.es_name, "");
        assert_eq!(e.es_distribution1, "");
        assert_eq!(e.es_distribution6, "");
        // 必填整数缺失/非法 ⇒ Err。
        for bad in [
            r#"<root><expectedSpeeds><expectedSpeed startTime="0" endTime="10" roadNo="1" laneNo="1" esNo="1" nodeId="2"/></expectedSpeeds></root>"#,
            r#"<root><expectedSpeeds><expectedSpeed id="1" startTime="0" endTime="10" roadNo="1" laneNo="1" esNo="1"/></expectedSpeeds></root>"#,
            r#"<root><expectedSpeeds><expectedSpeed id="1" startTime="x" endTime="10" roadNo="1" laneNo="1" esNo="1" nodeId="2"/></expectedSpeeds></root>"#,
            r#"<root><expectedSpeeds><expectedSpeed id="1" startTime="0" endTime="10" roadNo="1" laneNo="1" esNo="1" nodeId="2" location="abc"/></expectedSpeeds></root>"#,
        ] {
            assert!(
                NetworkEditModel::from_text(bad).is_err(),
                "坏期望速度属性应拒绝: {bad}"
            );
        }
        // 单条且段内无未知子节点：删除后整段移除。
        let mut single = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0;1,0]"/></routes><lanes><lane roadsegId="1" laneNo="1"/></lanes><expectedSpeeds><expectedSpeed id="1" startTime="0" endTime="10" roadNo="1" laneNo="1" esNo="1" nodeId="2"/></expectedSpeeds></root>"#,
        )
        .expect("单条");
        single.remove_expected_speed(0).expect("删除");
        assert!(
            !single.doc().to_xml().contains("<expectedSpeeds>"),
            "空段且无未知子节点应移除: {}",
            single.doc().to_xml()
        );
        // 读侧宽容（重复 id）：但写路径 A3 唯一性不豁免（保留重复 id 更新应报错）。
        let mut dup = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0;1,0]"/></routes><lanes><lane roadsegId="1" laneNo="1"/></lanes><expectedSpeeds><expectedSpeed id="5" startTime="0" endTime="10" roadNo="1" laneNo="1" esNo="1" nodeId="0"/><expectedSpeed id="5" startTime="0" endTime="10" roadNo="1" laneNo="1" esNo="2" nodeId="0"/></expectedSpeeds></root>"#,
        )
        .expect("重复 id 读取宽容");
        let first = dup.expected_speeds()[0].clone();
        assert!(
            dup.update_expected_speed(0, ExpectedSpeedEdit { es_name: "X".into(), ..first })
                .is_err(),
            "保留重复 id 的更新必须报重复"
        );
        // 删除第一条后，剩余记录的未知属性保留。
        let mut two = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0;1,0]"/></routes><lanes><lane roadsegId="1" laneNo="1"/></lanes><expectedSpeeds><expectedSpeed id="1" startTime="0" endTime="10" roadNo="1" laneNo="1" esNo="1" nodeId="0" keep="a"/><expectedSpeed id="2" startTime="0" endTime="10" roadNo="1" laneNo="1" esNo="2" nodeId="0" keep="b"/></expectedSpeeds></root>"#,
        )
        .expect("两条");
        two.remove_expected_speed(0).expect("删除第一条");
        let out = two.doc().to_xml();
        assert!(out.contains(r#"keep="b""#), "剩余记录未知属性保留: {out}");
        assert!(!out.contains(r#"keep="a""#), "{out}");
    }

    /// 删除非首行（排队计数器）：段内 2 行删第 2 行，视图 / 文档 / 重读都只剩第 1 行。
    ///
    /// 守护点：删除若恒取 index 0（Falsify 盲区），这里会删错行。
    #[test]
    fn queue_counter_remove_second_row_keeps_first_and_unknown_children() {
        let xml = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><queueCounters><queueCounter id="1" roadNo="1" qcNo="1" qcName="Q1" location="10" nodeId="1"/><queueCounter id="2" roadNo="1" qcNo="2" qcName="Q2" location="20" nodeId="2" keep="b"/><z c="3"/></queueCounters></root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析两条");
        assert_eq!(model.queue_counters().len(), 2);
        model.remove_queue_counter(1).expect("删除第 2 行");
        let rows = model.queue_counters();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].id, rows[0].qc_no), (1, 1), "只剩第 1 行");
        let out = model.doc().to_xml();
        assert!(out.contains(r#"id="1""#), "第 1 行保留: {out}");
        assert!(!out.contains(r#"id="2""#), "第 2 行已删: {out}");
        assert!(!out.contains(r#"keep="b""#), "被删行的未知属性随之移除: {out}");
        assert!(out.contains(r#"<z c="3"/>"#), "未知子节点保留: {out}");
        let reloaded = NetworkEditModel::from_text(&out).expect("重读");
        assert_eq!(reloaded.queue_counters(), rows);
    }

    /// 删除非首行（期望速度）：段内 2 行删第 2 行，视图 / 文档 / 重读都只剩第 1 行。
    #[test]
    fn expected_speed_remove_second_row_keeps_first_and_unknown_children() {
        let xml = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" speed="20" width="3.5"/></lanes><expectedSpeeds><expectedSpeed id="1" startTime="0" endTime="10" roadNo="1" laneNo="1" esNo="1" esName="E1" location="10" esDistribution1="0.1" esDistribution2="0.1" esDistribution3="0.1" esDistribution4="0.1" esDistribution5="0.1" esDistribution6="0.1" nodeId="1"/><expectedSpeed id="2" startTime="0" endTime="20" roadNo="1" laneNo="1" esNo="2" esName="E2" location="20" esDistribution1="0.2" esDistribution2="0.2" esDistribution3="0.2" esDistribution4="0.2" esDistribution5="0.2" esDistribution6="0.2" nodeId="2" keep="b"/><w d="4"/></expectedSpeeds></root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析两条");
        assert_eq!(model.expected_speeds().len(), 2);
        model.remove_expected_speed(1).expect("删除第 2 行");
        let rows = model.expected_speeds();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].id, rows[0].es_no), (1, 1), "只剩第 1 行");
        let out = model.doc().to_xml();
        assert!(out.contains(r#"id="1""#), "第 1 行保留: {out}");
        assert!(!out.contains(r#"id="2""#), "第 2 行已删: {out}");
        assert!(!out.contains(r#"keep="b""#), "被删行的未知属性随之移除: {out}");
        assert!(out.contains(r#"<w d="4"/>"#), "未知子节点保留: {out}");
        let reloaded = NetworkEditModel::from_text(&out).expect("重读");
        assert_eq!(reloaded.expected_speeds(), rows);
    }

    /// add 侧也走模型上下文校验：引用不存在的路段/车道被拒，且不标脏、不改模型。
    ///
    /// 既有两族测试只覆盖 update 侧的路段/车道引用检查；这里钉住 add 侧的校验上下文
    /// 真的拿到了 `routes` / `lanes`（防「引擎传空上下文」的静默退化）。
    #[test]
    fn queue_and_expected_speed_add_validate_against_model_context() {
        let queue_xml = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><queueCounters><queueCounter id="1" roadNo="1" qcNo="1" qcName="Q1" location="10" nodeId="1"/></queueCounters></root>"#;
        let mut model = NetworkEditModel::from_text(queue_xml).expect("解析排队计数器");
        let base = model.queue_counters()[0].clone();
        let before = model.doc().to_xml();
        let err = model
            .add_queue_counter(QueueCounterEdit {
                id: 2,
                qc_no: 2,
                road_no: 99,
                ..base.clone()
            })
            .expect_err("add 引用不存在的路段必须被拒");
        assert!(err.contains("引用不存在的路段"), "错误串保留原关键字: {err}");
        assert!(!model.dirty(), "校验失败不得标脏");
        assert_eq!(model.doc().to_xml(), before, "校验失败不得改文档");
        assert_eq!(model.queue_counters().len(), 1, "校验失败不得改视图");

        let speed_xml = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" speed="20" width="3.5"/></lanes><expectedSpeeds><expectedSpeed id="1" startTime="0" endTime="10" roadNo="1" laneNo="1" esNo="1" esName="E1" location="10" esDistribution1="0.1" esDistribution2="0.1" esDistribution3="0.1" esDistribution4="0.1" esDistribution5="0.1" esDistribution6="0.1" nodeId="1"/></expectedSpeeds></root>"#;
        let mut model = NetworkEditModel::from_text(speed_xml).expect("解析期望速度");
        let base = model.expected_speeds()[0].clone();
        let before = model.doc().to_xml();
        let err = model
            .add_expected_speed(ExpectedSpeedEdit {
                id: 2,
                es_no: 2,
                lane_no: 99,
                ..base.clone()
            })
            .expect_err("add 引用不存在的车道必须被拒");
        assert!(err.contains("引用不存在的车道"), "错误串保留原关键字: {err}");
        assert!(!model.dirty(), "校验失败不得标脏");
        assert_eq!(model.doc().to_xml(), before, "校验失败不得改文档");
        assert_eq!(model.expected_speeds().len(), 1, "校验失败不得改视图");
    }

    #[test]
    fn ped_area_and_input_view_update_add_remove_and_validation() {
        let xml = r#"<root>
  <pedInfos>
    <pedAreas>
      <area id="1" length="10" x="0" y="0" keep="x"/>
      <area id="2" length="20" x="5" y="5"/>
    </pedAreas>
    <zebraCrossings><zebraCrossing id="9" nodeId="2" roadNo="1" lightColor="1" connectedAreas="1,2" area1Id="1" area2Id="2"/></zebraCrossings>
    <pedInputs>
      <pedInput areaId="1" nodeId="2" startTime="0" endTime="10" volume="5" keep="k"/>
    </pedInputs>
  </pedInfos>
</root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析");
        assert_eq!(model.ped_areas().len(), 2);
        assert_eq!(model.ped_inputs().len(), 1);
        assert_eq!(model.ped_areas()[0].length, 10.0);
        assert_eq!(
            (model.ped_inputs()[0].area_id, model.ped_inputs()[0].node_id),
            (1, 2)
        );
        assert_eq!(model.ped_inputs()[0].volume, 5);
        assert!(!model.dirty());
        // 更新行人区（保留未知属性 keep 与未知 <zebraCrossings>）。
        model
            .update_ped_area(
                0,
                PedAreaEdit {
                    length: 12.5,
                    x: 1.0,
                    y: 2.0,
                    ..model.ped_areas()[0].clone()
                },
            )
            .expect("更新行人区");
        assert!(model.dirty(), "更新成功必须标脏");
        let out = model.doc().to_xml();
        assert!(out.contains(r#"length="12.5""#), "{out}");
        assert!(out.contains(r#"x="1""#), "{out}");
        assert!(out.contains(r#"keep="x""#), "{out}");
        assert!(out.contains("<zebraCrossing"), "{out}");
        // 更新行人输入（改 areaId/nodeId/endTime/volume，保留未知属性 keep）。
        model
            .update_ped_input(
                0,
                PedInputEdit {
                    area_id: 2,
                    node_id: 3,
                    end_time: 20,
                    volume: 7,
                    ..model.ped_inputs()[0].clone()
                },
            )
            .expect("更新行人输入");
        let out = model.doc().to_xml();
        assert!(out.contains(r#"areaId="2""#), "{out}");
        assert!(out.contains(r#"nodeId="3""#), "{out}");
        assert!(out.contains(r#"endTime="20""#), "{out}");
        assert!(out.contains(r#"volume="7""#), "{out}");
        assert!(out.contains(r#"keep="k""#), "{out}");
        // 校验失败不改模型。
        let area_before = model.ped_areas()[0].clone();
        for bad in [
            PedAreaEdit { id: 0, ..area_before.clone() },
            PedAreaEdit { id: 2, ..area_before.clone() },
            PedAreaEdit { length: 0.0, ..area_before.clone() },
            PedAreaEdit { length: f64::NAN, ..area_before.clone() },
            PedAreaEdit { x: f64::INFINITY, ..area_before.clone() },
        ] {
            assert!(model.update_ped_area(0, bad).is_err());
        }
        assert_eq!(model.ped_areas()[0], area_before, "校验失败不改模型");
        let input_before = model.ped_inputs()[0].clone();
        for bad in [
            PedInputEdit { area_id: 99, ..input_before.clone() },
            PedInputEdit { area_id: 0, ..input_before.clone() },
            PedInputEdit { node_id: -1, ..input_before.clone() },
            PedInputEdit { start_time: -1, ..input_before.clone() },
            PedInputEdit { end_time: 1, start_time: 2, ..input_before.clone() },
            PedInputEdit { volume: -1, ..input_before.clone() },
        ] {
            assert!(model.update_ped_input(0, bad).is_err());
        }
        assert_eq!(model.ped_inputs()[0], input_before, "校验失败不改模型");
        // 越界 Err。
        assert!(model.update_ped_area(99, area_before.clone()).is_err());
        assert!(model.remove_ped_area(99).is_err());
        assert!(model.update_ped_input(99, input_before.clone()).is_err());
        assert!(model.remove_ped_input(99).is_err());
        // 新增：重复 id 拒绝；唯一 id 成功。
        assert!(model
            .add_ped_area(PedAreaEdit { id: 2, length: 1.0, x: 0.0, y: 0.0 })
            .is_err());
        model
            .add_ped_area(PedAreaEdit {
                id: 4,
                length: 5.0,
                x: 3.0,
                y: 4.0,
            })
            .expect("新增行人区");
        model
            .add_ped_input(PedInputEdit {
                area_id: 4,
                node_id: 0,
                start_time: 0,
                end_time: 5,
                volume: 1,
            })
            .expect("新增行人输入");
        assert_eq!(model.ped_areas().len(), 3);
        assert_eq!(model.ped_inputs().len(), 2);
        assert!(model.dirty());
        // 删除一条行人区（id=1，无输入引用；未知子节点保留 <pedInfos>）。
        model.remove_ped_area(0).expect("删除行人区");
        assert_eq!(model.ped_areas().len(), 2);
        assert!(model.doc().to_xml().contains("<zebraCrossing"));
        // 被行人输入引用的行人区（id=2，input[0].area_id=2）删除必须拒绝且不改模型。
        let before_reject = model.ped_areas().to_vec();
        let err = model.remove_ped_area(1).expect_err("被引用行人区应拒绝删除");
        assert!(err.contains("引用"), "{err}");
        assert_eq!(model.ped_areas(), before_reject);
        // 写盘 + 回读。
        let dir = std::env::temp_dir().join(format!("liikesim_ped_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ped.xml");
        model.save_and_validate(&path).expect("保存并校验");
        let reloaded = NetworkEditModel::from_file(&path).expect("回读");
        assert_eq!(reloaded.ped_areas().len(), 2);
        assert_eq!(reloaded.ped_inputs().len(), 2);
        assert_eq!(reloaded.ped_areas()[0].id, 2);
        assert_eq!(reloaded.ped_inputs()[0].area_id, 2);
        assert_eq!(reloaded.ped_inputs()[0].volume, 7);
        assert_eq!(reloaded.ped_inputs()[1].area_id, 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ped_infos_missing_sections_defaults_and_empty_removal() {
        let model = NetworkEditModel::from_text("<root><routes/></root>").expect("无 pedInfos");
        assert!(model.ped_areas().is_empty());
        assert!(model.ped_inputs().is_empty());
        // 缺省：area length/x/y 缺省 0；pedInput nodeId 缺省 0。
        let model = NetworkEditModel::from_text(
            r#"<root><pedInfos><pedAreas><area id="1"/></pedAreas><pedInputs><pedInput areaId="1" startTime="0" endTime="5" volume="2"/></pedInputs></pedInfos></root>"#,
        )
        .expect("缺省属性");
        assert_eq!(
            (model.ped_areas()[0].length, model.ped_areas()[0].x, model.ped_areas()[0].y),
            (0.0, 0.0, 0.0)
        );
        assert_eq!(model.ped_inputs()[0].node_id, 0);
        // 必填整数缺失/非法 ⇒ Err。
        for bad in [
            r#"<root><pedInfos><pedAreas><area length="1" x="0" y="0"/></pedAreas></pedInfos></root>"#,
            r#"<root><pedInfos><pedInputs><pedInput nodeId="1" startTime="0" endTime="5" volume="2"/></pedInputs></pedInfos></root>"#,
            r#"<root><pedInfos><pedInputs><pedInput areaId="1" startTime="0" endTime="5"/></pedInputs></pedInfos></root>"#,
            r#"<root><pedInfos><pedAreas><area id="1" length="abc"/></pedAreas></pedInfos></root>"#,
        ] {
            assert!(
                NetworkEditModel::from_text(bad).is_err(),
                "坏 pedInfos 属性应拒绝: {bad}"
            );
        }
        // 仅含 pedAreas 的模型：删空后 <pedInfos> 整段移除。
        let mut only_areas = NetworkEditModel::from_text(
            r#"<root><routes/><pedInfos><pedAreas><area id="1" length="1" x="0" y="0"/></pedAreas></pedInfos></root>"#,
        )
        .expect("仅 pedAreas");
        only_areas.remove_ped_area(0).expect("删除");
        let out = only_areas.doc().to_xml();
        assert!(!out.contains("<pedInfos>"), "删空应移除外层段: {out}");
        // 仅含 pedInputs 的模型：删空后 <pedInfos> 整段移除。
        let mut only_inputs = NetworkEditModel::from_text(
            r#"<root><routes/><pedInfos><pedAreas><area id="1" length="1" x="0" y="0"/></pedAreas><pedInputs><pedInput areaId="1" startTime="0" endTime="5" volume="2"/></pedInputs></pedInfos></root>"#,
        )
        .expect("仅 pedInputs");
        only_inputs.remove_ped_input(0).expect("删 input");
        assert!(only_inputs.doc().to_xml().contains("<pedInfos>"), "还有 pedAreas 保留外层");
        only_inputs.remove_ped_area(0).expect("删 area");
        let out = only_inputs.doc().to_xml();
        assert!(!out.contains("<pedInfos>"), "删空应移除外层段: {out}");
        // 失败不改 dirty（干净模型）。
        let mut clean = NetworkEditModel::from_text("<root><routes/></root>").expect("空");
        assert!(clean
            .add_ped_area(PedAreaEdit {
                id: 0,
                length: 1.0,
                x: 0.0,
                y: 0.0,
            })
            .is_err());
        assert!(!clean.dirty(), "校验失败不得标脏");
        // <pedAreas> 内未知子节点保留：删最后一条 area 后子段与未知子节点仍在。
        let mut nested_unknown = NetworkEditModel::from_text(
            r#"<root><routes/><pedInfos><pedAreas><area id="1" length="1" x="0" y="0"/><foo a="1"/></pedAreas></pedInfos></root>"#,
        )
        .expect("嵌套未知子节点");
        nested_unknown.remove_ped_area(0).expect("删除 area");
        let out = nested_unknown.doc().to_xml();
        assert!(
            out.contains("<pedAreas>") && out.contains("<foo a=\"1\"/>"),
            "子段有未知子节点时不得整段删除: {out}"
        );
    }

    #[test]
    fn zebra_crossing_view_update_add_remove_and_validation() {
        let xml = r#"<root>
  <routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes>
  <pedInfos>
    <pedAreas><area id="1" length="10" x="0" y="0"/><area id="2" length="20" x="5" y="5"/></pedAreas>
    <zebraCrossings>
      <zebraCrossing id="5" nodeId="7" roadNo="1" lightDurationsUpper="R:10,G:20" lightDurationsLower="r:5,g:15" lightColor="3" connectedAreas="1,2" area1Id="1" area2Id="2" keep="x"/>
      <zz a="1"/>
    </zebraCrossings>
  </pedInfos>
</root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析");
        let z = model.zebra_crossings().to_vec();
        assert_eq!(z.len(), 1);
        assert_eq!((z[0].id, z[0].node_id, z[0].road_no), (5, 7, 1));
        assert_eq!(z[0].light_durations_upper, "R:10,G:20");
        assert_eq!(z[0].light_durations_lower, "r:5,g:15");
        assert_eq!(z[0].light_color, "3");
        assert_eq!(z[0].connected_areas, "1,2");
        assert_eq!((z[0].area1_id, z[0].area2_id), (1, 2));
        assert!(!model.dirty());
        // 非空 lower/lightColor 与 nodeId 写回。
        model
            .update_zebra_crossing(
                0,
                ZebraCrossingEdit {
                    light_durations_lower: "r:6,g:16".into(),
                    light_color: "4".into(),
                    node_id: 8,
                    ..z[0].clone()
                },
            )
            .expect("更新非空灯色/下行时长");
        let out = model.doc().to_xml();
        assert!(out.contains(r#"lightDurationsLower="r:6,g:16""#), "{out}");
        assert!(out.contains(r#"lightColor="4""#), "{out}");
        assert!(out.contains(r#"nodeId="8""#), "{out}");
        let mid = model.zebra_crossings()[0].clone();
        // 更新：改灯时长/清空 lightColor（写回移除属性）/改 area2，未知属性 keep 与未知子节点 <zz> 保留。
        model
            .update_zebra_crossing(
                0,
                ZebraCrossingEdit {
                    light_durations_upper: "R:12,G:22".into(),
                    light_color: String::new(),
                    area2_id: 0,
                    connected_areas: "1".into(),
                    ..mid.clone()
                },
            )
            .expect("更新");
        assert!(model.dirty(), "更新成功必须标脏");
        let out = model.doc().to_xml();
        assert!(out.contains(r#"lightDurationsUpper="R:12,G:22""#), "{out}");
        assert!(!out.contains(r#"lightColor="#), "清空 lightColor 应移除属性: {out}");
        assert!(out.contains(r#"connectedAreas="1""#), "{out}");
        assert!(out.contains(r#"area2Id="0""#), "{out}");
        assert!(out.contains(r#"keep="x""#), "未知属性保留: {out}");
        assert!(out.contains("<zz a=\"1\"/>"), "未知子节点保留: {out}");
        // 校验失败不改模型（视图与文档 XML 都不变）。
        let before = model.zebra_crossings()[0].clone();
        let doc_before = model.doc().to_xml();
        for bad in [
            ZebraCrossingEdit { id: 0, ..before.clone() },
            ZebraCrossingEdit { node_id: -1, ..before.clone() },
            ZebraCrossingEdit { road_no: 99, ..before.clone() },
            ZebraCrossingEdit { area1_id: 99, ..before.clone() },
            ZebraCrossingEdit { area1_id: -1, ..before.clone() },
            ZebraCrossingEdit { connected_areas: "1,x".into(), ..before.clone() },
            ZebraCrossingEdit { connected_areas: "1,99".into(), ..before.clone() },
            ZebraCrossingEdit { connected_areas: "0".into(), ..before.clone() },
            ZebraCrossingEdit { light_color: "3\u{1}".into(), ..before.clone() },
        ] {
            assert!(model.update_zebra_crossing(0, bad).is_err());
        }
        assert_eq!(model.zebra_crossings()[0], before, "校验失败不改模型");
        assert_eq!(model.doc().to_xml(), doc_before, "校验失败不改文档 XML");
        // 越界 Err。
        assert!(model.update_zebra_crossing(99, before.clone()).is_err());
        assert!(model.remove_zebra_crossing(99).is_err());
        // 新增：重复 id 拒绝；唯一 id 成功。
        assert!(model
            .add_zebra_crossing(ZebraCrossingEdit { id: 5, ..before.clone() })
            .is_err());
        model
            .add_zebra_crossing(ZebraCrossingEdit {
                id: 6,
                node_id: 8,
                ..before.clone()
            })
            .expect("新增");
        assert_eq!(model.zebra_crossings().len(), 2);
        assert!(model.dirty());
        // 删除第 0 条：未知子节点保留 <zebraCrossings>。
        model.remove_zebra_crossing(0).expect("删除");
        assert_eq!(model.zebra_crossings().len(), 1);
        assert_eq!(model.zebra_crossings()[0].id, 6);
        assert!(model.doc().to_xml().contains("<zz a=\"1\"/>"));
        // 写盘 + 回读。
        let dir = std::env::temp_dir().join(format!("liikesim_zebra_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("zebra.xml");
        model.save_and_validate(&path).expect("保存并校验");
        let reloaded = NetworkEditModel::from_file(&path).expect("回读");
        assert_eq!(reloaded.zebra_crossings().len(), 1);
        let r = &reloaded.zebra_crossings()[0];
        assert_eq!((r.id, r.node_id, r.road_no), (6, 8, 1));
        assert_eq!(r.light_durations_upper, "R:12,G:22");
        assert_eq!(r.light_durations_lower, "r:6,g:16");
        assert_eq!(r.area2_id, 0);
        assert_eq!(r.connected_areas, "1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn zebra_crossing_reads_missing_section_defaults_and_rejects_bad_attrs() {
        let model = NetworkEditModel::from_text("<root><routes/></root>").expect("无斑马线");
        assert!(model.zebra_crossings().is_empty());
        // 缺省：nodeId/roadNo/area1Id/area2Id=0、字符串空。
        let model = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0;1,0]"/></routes><pedInfos><zebraCrossings><zebraCrossing id="1"/></zebraCrossings></pedInfos></root>"#,
        )
        .expect("缺省属性");
        let z = &model.zebra_crossings()[0];
        assert_eq!((z.node_id, z.road_no, z.area1_id, z.area2_id), (0, 0, 0, 0));
        assert_eq!(z.light_durations_upper, "");
        assert_eq!(z.connected_areas, "");
        // 必填 id 缺失/非法 ⇒ Err。
        for bad in [
            r#"<root><pedInfos><zebraCrossings><zebraCrossing nodeId="1"/></zebraCrossings></pedInfos></root>"#,
            r#"<root><pedInfos><zebraCrossings><zebraCrossing id="x"/></zebraCrossings></pedInfos></root>"#,
            r#"<root><pedInfos><zebraCrossings><zebraCrossing id="1" nodeId="x"/></zebraCrossings></pedInfos></root>"#,
        ] {
            assert!(
                NetworkEditModel::from_text(bad).is_err(),
                "坏斑马线属性应拒绝: {bad}"
            );
        }
        // 单条且段内无未知子节点：删除后 <pedInfos> 整段移除。
        let mut single = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0;1,0]"/></routes><pedInfos><zebraCrossings><zebraCrossing id="1"/></zebraCrossings></pedInfos></root>"#,
        )
        .expect("单条");
        single.remove_zebra_crossing(0).expect("删除");
        let out = single.doc().to_xml();
        assert!(!out.contains("<pedInfos>"), "删空应移除外层段: {out}");
        // 无 <pedInfos> 时新增斑马线自动按层创建 <pedInfos>/<zebraCrossings>；空白可选字符串写回移除属性。
        let mut fresh = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0;1,0]"/></routes></root>"#,
        )
        .expect("无 pedInfos");
        fresh
            .add_zebra_crossing(ZebraCrossingEdit {
                id: 1,
                node_id: 0,
                road_no: 1,
                light_durations_upper: "  ".into(),
                light_durations_lower: String::new(),
                light_color: String::new(),
                connected_areas: "  ".into(),
                area1_id: 0,
                area2_id: 0,
            })
            .expect("新增斑马线");
        let out = fresh.doc().to_xml();
        assert!(out.contains("<pedInfos>") && out.contains("<zebraCrossings>"), "{out}");
        assert!(!out.contains("lightDurationsUpper="), "空白字符串不应写出属性: {out}");
        assert!(!out.contains("connectedAreas="), "空白字符串不应写出属性: {out}");
    }

    #[test]
    fn trunk_line_view_update_add_remove_and_validation() {
        let xml = r#"<root>
  <routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes>
  <trunkLine trunkNo="1" trunkName="干线" minEdgeId="1" maxEdgeId="0" minEdgeClo="2" maxEdgeClo="0" keep="x"><z a="1"/></trunkLine>
</root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析");
        let trunk = model.trunk_line().expect("读 trunkLine").clone();
        assert_eq!(
            (
                trunk.trunk_no,
                trunk.trunk_name.as_str(),
                trunk.max_edge_clo,
                trunk.min_edge_clo,
                trunk.max_edge_id,
                trunk.min_edge_id,
            ),
            (1, "干线", 0, 2, 0, 1)
        );
        assert!(!model.dirty());
        // 校验失败不改模型、不置 dirty。
        for bad in [
            TrunkLineEdit { trunk_no: 0, ..trunk.clone() },
            TrunkLineEdit { trunk_name: "A\u{1}".into(), ..trunk.clone() },
        ] {
            assert!(model.update_trunk_line(bad).is_err());
        }
        assert!(!model.dirty(), "校验失败不得置 dirty");
        assert_eq!(model.trunk_line(), Some(&trunk), "校验失败不改模型");
        // 更新：未知属性 keep 保留，dirty 置位。
        let updated = TrunkLineEdit {
            trunk_no: 2,
            trunk_name: "干线2".into(),
            max_edge_clo: 5,
            min_edge_clo: 6,
            max_edge_id: 7,
            min_edge_id: 8,
        };
        model.update_trunk_line(updated.clone()).expect("更新");
        assert!(model.dirty(), "更新成功必须标脏");
        assert_eq!(model.trunk_line(), Some(&updated));
        let out = model.doc().to_xml();
        assert!(out.contains(r#"trunkNo="2""#), "{out}");
        assert!(out.contains(r#"trunkName="干线2""#), "{out}");
        assert!(out.contains(r#"maxEdgeClo="5""#), "{out}");
        assert!(out.contains(r#"minEdgeClo="6""#), "{out}");
        assert!(out.contains(r#"maxEdgeId="7""#), "{out}");
        assert!(out.contains(r#"minEdgeId="8""#), "{out}");
        assert!(out.contains(r#"keep="x""#), "未知属性保留: {out}");
        assert!(out.contains("<z a=\"1\"/>"), "未知子元素保留: {out}");
        // 已存在再 add ⇒ Err。
        assert!(model
            .add_trunk_line(TrunkLineEdit { trunk_no: 3, ..trunk.clone() })
            .is_err());
        // remove 后清空；再 update/remove ⇒ Err。
        model.remove_trunk_line().expect("删除");
        assert!(model.trunk_line().is_none());
        assert!(!model.doc().to_xml().contains("<trunkLine"), "元素应删除");
        assert!(model.update_trunk_line(trunk.clone()).is_err());
        assert!(model.remove_trunk_line().is_err());
        // 空文档 add：挂到 <root> 直接子元素末尾，保存并回读一致。
        let mut fresh = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes></root>"#,
        )
        .expect("无 trunkLine");
        assert!(fresh.trunk_line().is_none());
        let added = TrunkLineEdit {
            trunk_no: 9,
            trunk_name: "新干线".into(),
            max_edge_clo: 1,
            min_edge_clo: 2,
            max_edge_id: 3,
            min_edge_id: 4,
        };
        fresh.add_trunk_line(added.clone()).expect("新增");
        assert!(fresh.dirty(), "新增成功必须标脏");
        assert_eq!(fresh.trunk_line(), Some(&added));
        assert!(
            matches!(
                fresh.doc().root().children.last(),
                Some(XmlNode::Element(element)) if element.name == "trunkLine"
            ),
            "新增 trunkLine 应挂到 <root> 子元素末尾: {}",
            fresh.doc().to_xml()
        );
        let dir = std::env::temp_dir().join(format!("liikesim_trunk_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("trunk.xml");
        fresh.save_and_validate(&path).expect("保存并校验");
        let reloaded = NetworkEditModel::from_file(&path).expect("回读");
        assert_eq!(reloaded.trunk_line(), Some(&added));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trunk_line_reads_missing_and_rejects_bad_attrs() {
        let model = NetworkEditModel::from_text("<root><routes/></root>").expect("无 trunkLine");
        assert!(model.trunk_line().is_none());
        // trunkName 缺省空串。
        let model = NetworkEditModel::from_text(
            r#"<root><trunkLine trunkNo="1" minEdgeId="1" maxEdgeId="0" minEdgeClo="2" maxEdgeClo="0"/></root>"#,
        )
        .expect("缺省 trunkName");
        assert_eq!(model.trunk_line().expect("trunkLine").trunk_name, "");
        // 缺失/非法 int 属性 ⇒ Err。
        for bad in [
            r#"<root><trunkLine trunkNo="1" minEdgeId="1" maxEdgeId="0" minEdgeClo="2"/></root>"#,
            r#"<root><trunkLine trunkNo="1" minEdgeId="x" maxEdgeId="0" minEdgeClo="2" maxEdgeClo="0"/></root>"#,
            r#"<root><trunkLine minEdgeId="1" maxEdgeId="0" minEdgeClo="2" maxEdgeClo="0"/></root>"#,
        ] {
            assert!(
                NetworkEditModel::from_text(bad).is_err(),
                "坏 trunkLine 属性应拒绝: {bad}"
            );
        }
        // 多条 <trunkLine>：最后一条生效；删除后前一条接任。
        let mut model = NetworkEditModel::from_text(
            r#"<root>
  <trunkLine trunkNo="1" trunkName="A" minEdgeId="1" maxEdgeId="2" minEdgeClo="3" maxEdgeClo="4"/>
  <trunkLine trunkNo="2" trunkName="B" minEdgeId="5" maxEdgeId="6" minEdgeClo="7" maxEdgeClo="8"/>
</root>"#,
        )
        .expect("多条");
        assert_eq!(model.trunk_line().expect("trunkLine").trunk_no, 2);
        model.remove_trunk_line().expect("删除最后一条");
        assert_eq!(model.trunk_line().expect("前一条接任").trunk_no, 1);
        model.remove_trunk_line().expect("删除前一条");
        assert!(model.trunk_line().is_none());
    }

    /// 重读失败时文档、模型与 dirty 全部保持调用前状态（不可达分支，用 doc_mut 注入）。
    #[test]
    fn remove_trunk_line_keeps_document_when_reread_fails() {
        let xml = r#"<root>
  <trunkLine trunkNo="1" trunkName="A" minEdgeId="1" maxEdgeId="2" minEdgeClo="3" maxEdgeClo="4"/>
  <trunkLine trunkNo="2" trunkName="B" minEdgeId="5" maxEdgeId="6" minEdgeClo="7" maxEdgeClo="8"/>
</root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("两条合法干线");
        assert_eq!(model.trunk_line().expect("最后一条").trunk_no, 2);
        // 注入：把前一条的 maxEdgeClo 删掉 ⇒ 删除末条后重读第 0 条失败。
        {
            let root = model.doc_mut().root_mut();
            let first = root
                .children
                .iter_mut()
                .find_map(|node| match node {
                    XmlNode::Element(element) if element.name == "trunkLine" => Some(element),
                    _ => None,
                })
                .expect("第一条 trunkLine");
            first.remove_attr("maxEdgeClo");
        }
        let before_xml = model.doc().to_xml();
        let before_trunk = model.trunk_line().cloned();
        assert!(
            model.remove_trunk_line().is_err(),
            "重读失败必须返回 Err（不可达分支由本用例钉住）"
        );
        assert_eq!(model.doc().to_xml(), before_xml, "失败不得改文档");
        assert_eq!(model.trunk_line(), before_trunk.as_ref(), "失败不得改模型视图");
        assert!(!model.dirty(), "失败不得置 dirty");
    }

    /// 已知表段同名多副本 ⇒ 解析期拒绝并点名段名；未知段名重复不受影响。
    #[test]
    fn duplicate_known_table_sections_are_rejected() {
        let err = NetworkEditModel::from_text(
            r#"<root><routes/><droneRoutes/><droneRoutes><droneRoute startTime="1" endTime="2" dno="1"/></droneRoutes></root>"#,
        )
        .expect_err("两个 droneRoutes 段应拒绝");
        assert!(err.contains("droneRoutes"), "错误串应点名段名: {err}");
        assert!(err.contains('2'), "错误串应给出副本数: {err}");
        // 嵌套表段（`<pedInfos>` 下）多副本同样拒绝（review-187 F3）。
        let err = NetworkEditModel::from_text(
            r#"<root><pedInfos><pedAreas/><pedAreas><area id="1"/></pedAreas></pedInfos></root>"#,
        )
        .expect_err("两个 pedAreas 段应拒绝");
        assert!(err.contains("pedAreas"), "错误串应点名嵌套段名: {err}");
        // 未知段名重复仍可解析（不误伤未知 XML）。
        NetworkEditModel::from_text(
            r#"<root><routes/><unknownThing/><unknownThing/></root>"#,
        )
        .expect("未知段名重复不应拒绝");
        // 单个表段仍正常。
        NetworkEditModel::from_text(
            r#"<root><droneRoutes><droneRoute startTime="1" endTime="2" dno="1"/></droneRoutes></root>"#,
        )
        .expect("单副本正常");
    }

    /// `droneRoute` 的编辑死锁——只校验用户改动的字段；既有非法字段不阻断，新错误拒绝。
    ///
    /// 覆盖 review-187 F2：一行同时有两个既有错误（`endTime < startTime` + 重复 `dno`）时，
    /// 修好其中一个也必须放行（旧的「错误串相同才放行」判据在此会死锁）。
    #[test]
    fn update_drone_route_validates_only_changed_fields() {
        let xml = r#"<root><droneRoutes>
  <droneRoute startTime="100" endTime="50" dno="1" dName="A"/>
  <droneRoute startTime="0" endTime="10" dno="1" dName="B"/>
  <droneRoute startTime="0" endTime="10" dno="2" dName="C"/>
</droneRoutes></root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("读侧宽容：既有非法行可读入");
        // 行 0 同时有两个既有错误（end<start、dno 与行 1 重复）；只改名字必须放行。
        let mut row0 = model.drone_routes()[0].clone();
        row0.d_name = "A2".into();
        model.update_drone_route(0, row0).expect("既有错误不得阻断编辑");
        assert_eq!(model.drone_routes()[0].d_name, "A2");
        // 只修掉其中一个既有错误（endTime 50→100）也必须放行（另一个错误仍在）。
        let mut fixed_one = model.drone_routes()[0].clone();
        fixed_one.end_time = 100;
        model
            .update_drone_route(0, fixed_one)
            .expect("修好一个既有错误不得被另一个既有错误阻断");
        assert_eq!(model.drone_routes()[0].end_time, 100);
        // 把 dno 改成另一个已占用的编号 ⇒ 新引入重复 ⇒ 拒绝且不改模型。
        let mut dup = model.drone_routes()[1].clone();
        dup.dno = 2;
        let err = model
            .update_drone_route(1, dup)
            .expect_err("新引入的重复编号必须拒绝");
        assert!(err.contains("dno 重复"), "{err}");
        assert_eq!(model.drone_routes()[1].dno, 1);
        // 改成唯一编号 ⇒ 放行。
        let mut unique = model.drone_routes()[1].clone();
        unique.dno = 7;
        model.update_drone_route(1, unique).expect("改成唯一编号应放行");
        // 把 endTime 改到 startTime 之前 ⇒ 新错误 ⇒ 拒绝。
        let mut broken = model.drone_routes()[1].clone();
        broken.end_time = 0;
        broken.start_time = 10;
        let err = model
            .update_drone_route(1, broken)
            .expect_err("新错误必须拒绝");
        assert!(err.contains("endTime"), "{err}");
        assert_eq!(model.drone_routes()[1].end_time, 10);
    }

    #[test]
    fn drone_routes_view_update_add_remove_and_validation() {
        let xml = r#"<root>
  <routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes>
  <droneRoutes>
    <droneRoute startTime="0" endTime="100" dno="1" dName="D1" start="1,2" end="3,4" speed="10" height="20" keep="x"/>
    <y b="2"/>
  </droneRoutes>
</root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析");
        let r = model.drone_routes();
        assert_eq!(r.len(), 1);
        assert_eq!(
            (
                r[0].start_time,
                r[0].end_time,
                r[0].dno,
                r[0].d_name.as_str(),
                r[0].start.as_str(),
                r[0].end.as_str(),
                r[0].speed,
                r[0].height,
            ),
            (0, 100, 1, "D1", "1,2", "3,4", 10.0, 20.0)
        );
        assert!(!model.dirty());
        let before = r[0].clone();
        // 校验失败不改模型、不置 dirty。
        for bad in [
            DroneRouteEdit { start_time: -1, ..before.clone() },
            DroneRouteEdit { end_time: -1, ..before.clone() },
            DroneRouteEdit { dno: 0, ..before.clone() },
            DroneRouteEdit { dno: -3, ..before.clone() },
            DroneRouteEdit { speed: f64::NAN, ..before.clone() },
            DroneRouteEdit { speed: -1.0, ..before.clone() },
            DroneRouteEdit { height: -1.0, ..before.clone() },
            DroneRouteEdit { height: f64::INFINITY, ..before.clone() },
            DroneRouteEdit { d_name: "D\u{1}".into(), ..before.clone() },
            DroneRouteEdit { start: "1,\u{2}".into(), ..before.clone() },
            DroneRouteEdit { end: "3,4\u{3}".into(), ..before.clone() },
        ] {
            assert!(model.update_drone_route(0, bad).is_err());
        }
        assert!(!model.dirty(), "校验失败不得置 dirty");
        assert_eq!(model.drone_routes()[0], before, "校验失败不改模型");
        // 更新：未知属性 keep 与未知子节点 <y> 保留，dirty 置位。
        let updated = DroneRouteEdit {
            start_time: 5,
            end_time: 50,
            dno: 1,
            d_name: "D1b".into(),
            start: "5,6".into(),
            end: "7,8".into(),
            speed: 12.5,
            height: 30.0,
        };
        model.update_drone_route(0, updated.clone()).expect("更新");
        assert!(model.dirty(), "更新成功必须标脏");
        let out = model.doc().to_xml();
        assert!(out.contains(r#"startTime="5""#), "{out}");
        assert!(out.contains(r#"endTime="50""#), "{out}");
        assert!(out.contains(r#"dName="D1b""#), "{out}");
        assert!(out.contains(r#"start="5,6""#), "{out}");
        assert!(out.contains(r#"end="7,8""#), "{out}");
        assert!(out.contains(r#"speed="12.5""#), "{out}");
        assert!(out.contains(r#"height="30""#), "{out}");
        assert!(out.contains(r#"keep="x""#), "未知属性保留: {out}");
        assert!(out.contains("<y b=\"2\"/>"), "未知子节点保留: {out}");
        // 越界 update/remove 报错。
        assert!(model.update_drone_route(99, before.clone()).is_err());
        assert!(model.remove_drone_route(99).is_err());
        // 新增：重复 dno 拒绝；唯一 dno 成功。
        assert!(model.add_drone_route(before.clone()).is_err(), "dno 重复应拒绝");
        let added = DroneRouteEdit { dno: 2, d_name: "D2".into(), ..updated.clone() };
        model.add_drone_route(added.clone()).expect("新增");
        assert_eq!(model.drone_routes().len(), 2);
        // 改成与另一条重复的 dno 拒绝。
        assert!(model
            .update_drone_route(0, DroneRouteEdit { dno: 2, ..updated.clone() })
            .is_err());
        // 删除第 0 条：未知子节点保留段。
        model.remove_drone_route(0).expect("删除");
        assert_eq!(model.drone_routes(), &[added.clone()]);
        let out = model.doc().to_xml();
        assert!(out.contains("<droneRoutes>"), "未知子节点应保留段: {out}");
        assert!(out.contains("<y b=\"2\"/>"), "未知子节点保留: {out}");
        // 保存 + 回读一致。
        let dir = std::env::temp_dir().join(format!("liikesim_drone_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("drone.xml");
        model.save_and_validate(&path).expect("保存并校验");
        let reloaded = NetworkEditModel::from_file(&path).expect("回读");
        assert_eq!(reloaded.drone_routes(), &[added]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drone_routes_reads_missing_section_defaults_and_rejects_bad_attrs() {
        let model = NetworkEditModel::from_text("<root><routes/></root>").expect("无 droneRoutes");
        assert!(model.drone_routes().is_empty());
        // 缺省：speed/height=0.0，dName/start/end 空串。
        let model = NetworkEditModel::from_text(
            r#"<root><droneRoutes><droneRoute startTime="1" endTime="2" dno="3"/></droneRoutes></root>"#,
        )
        .expect("缺省属性");
        let r = &model.drone_routes()[0];
        assert_eq!((r.speed, r.height), (0.0, 0.0));
        assert_eq!((r.d_name.as_str(), r.start.as_str(), r.end.as_str()), ("", "", ""));
        // 必填整数缺失/非法、数值非法 ⇒ Err。
        for bad in [
            r#"<root><droneRoutes><droneRoute endTime="2" dno="3"/></droneRoutes></root>"#,
            r#"<root><droneRoutes><droneRoute startTime="1" dno="3"/></droneRoutes></root>"#,
            r#"<root><droneRoutes><droneRoute startTime="1" endTime="2"/></droneRoutes></root>"#,
            r#"<root><droneRoutes><droneRoute startTime="x" endTime="2" dno="3"/></droneRoutes></root>"#,
            r#"<root><droneRoutes><droneRoute startTime="1" endTime="2" dno="3" speed="abc"/></droneRoutes></root>"#,
            r#"<root><droneRoutes><droneRoute startTime="1" endTime="2" dno="3" height="NaN"/></droneRoutes></root>"#,
        ] {
            assert!(
                NetworkEditModel::from_text(bad).is_err(),
                "坏 droneRoute 属性应拒绝: {bad}"
            );
        }
        // 单条且段内无未知子节点：删除后 <droneRoutes> 段整段移除。
        let mut single = NetworkEditModel::from_text(
            r#"<root><droneRoutes><droneRoute startTime="1" endTime="2" dno="3"/></droneRoutes></root>"#,
        )
        .expect("单条");
        single.remove_drone_route(0).expect("删除");
        assert!(
            !single.doc().to_xml().contains("droneRoutes"),
            "空段且无未知子节点应移除: {}",
            single.doc().to_xml()
        );
        // 段不存在时新增：创建 <droneRoutes> 并追加 <droneRoute>。
        let mut fresh =
            NetworkEditModel::from_text("<root><routes/></root>").expect("无 droneRoutes");
        let route = DroneRouteEdit {
            start_time: 0,
            end_time: 60,
            dno: 7,
            d_name: "D7".into(),
            start: "0,0".into(),
            end: "9,9".into(),
            speed: 8.0,
            height: 15.0,
        };
        fresh.add_drone_route(route.clone()).expect("新增");
        assert!(fresh.dirty(), "新增成功必须标脏");
        assert_eq!(fresh.drone_routes(), &[route.clone()]);
        let out = fresh.doc().to_xml();
        assert!(
            out.contains("<droneRoutes>") && out.contains(r#"dno="7""#),
            "缺段应创建段: {out}"
        );
        assert!(
            matches!(
                fresh.doc().root().children.last(),
                Some(XmlNode::Element(element)) if element.name == "droneRoutes"
            ),
            "新建段应挂到 <root> 子元素末尾: {out}"
        );
        let reloaded = NetworkEditModel::from_text(&out).expect("回读");
        assert_eq!(reloaded.drone_routes(), &[route]);
    }

    /// 用户路径：既有坏值**读得进**（读侧宽容），修好之后才能保存；
    /// 保存被拒时目标文件与临时文件都不留。
    #[test]
    fn save_refuses_preexisting_illegal_char_until_the_field_is_fixed() {
        let xml = r#"<root><trunkLine trunkNo="1" trunkName="A&#1;B" maxEdgeClo="0" minEdgeClo="0" maxEdgeId="0" minEdgeId="0"/></root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("读侧宽容：坏值应能读进来");
        assert_eq!(
            model.trunk_line().expect("有 trunkLine").trunk_name,
            "A\u{1}B"
        );
        let dir = std::env::temp_dir().join(format!("liikesim_td250_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("net.xml");
        let err = model
            .save_and_validate(&path)
            .expect_err("含非法字符必须拒绝保存");
        assert!(err.contains("XML 1.0"), "{err}");
        assert!(
            err.contains("<trunkLine>") && err.contains("trunkName"),
            "{err}"
        );
        assert!(!path.exists(), "拒绝时不得留下目标文件");
        assert!(
            !dir.join("net.xml.validate.tmp").exists(),
            "拒绝时不得留下校验临时文件"
        );
        // 修好该字段后即可保存（写侧校验要求新值合法）。
        let fixed = TrunkLineEdit {
            trunk_name: "AB".into(),
            ..model.trunk_line().expect("有 trunkLine").clone()
        };
        model.update_trunk_line(fixed).expect("改成合法值");
        model.save_and_validate(&path).expect("修好后必须能保存");
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 保存/校验不得消耗预先存在的同名相邻文件（`a.xml.tmp` / `a.xml.validate.tmp`）：
    /// 成功、校验失败与写回失败三条路径的哨兵字节都必须原样保留，且不留本轮临时文件。
    #[test]
    fn save_and_validate_preserves_preexisting_sibling_tmp_files() {
        let dir = std::env::temp_dir().join(format!("liikesim_td318_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.xml");
        let tmp = dir.join("a.xml.tmp");
        let validate = dir.join("a.xml.validate.tmp");
        std::fs::write(&tmp, b"sentinel-tmp").unwrap();
        std::fs::write(&validate, b"sentinel-validate").unwrap();

        // 成功：目标写出并可回读，两份哨兵字节不变。
        let mut saved = model();
        saved
            .update_route(
                1,
                RouteUpdate {
                    name: Some("成功保存".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        saved.save_and_validate(&path).unwrap();
        assert_eq!(std::fs::read(&tmp).unwrap(), b"sentinel-tmp");
        assert_eq!(std::fs::read(&validate).unwrap(), b"sentinel-validate");
        let loaded = NetworkEditModel::from_file(&path).unwrap();
        assert_eq!(loaded.routes()[0].name, "成功保存");

        // 校验失败（连接器引用不存在的路段）：目标字节不变，哨兵不变，不留本轮临时文件。
        let before = std::fs::read(&path).unwrap();
        let mut bad = model();
        bad.connectors.push(ConnectorEdit {
            node_id: 1,
            from_edge: 99,
            from_lane: 1,
            to_edge: 1,
            to_lane: 1,
            link_index: 0,
            speed: 10.0,
            length: 5.0,
            shape: String::new(),
        });
        let err = bad.save_and_validate(&path).unwrap_err();
        assert!(err.contains("连接器"), "{err}");
        assert_eq!(std::fs::read(&path).unwrap(), before, "失败时目标文件不变");
        assert_eq!(std::fs::read(&tmp).unwrap(), b"sentinel-tmp");
        assert_eq!(std::fs::read(&validate).unwrap(), b"sentinel-validate");

        // 写回目标失败（目标被同名目录占住）：目标目录与两份哨兵字节不变，不留本轮临时文件。
        let blocked = dir.join("blocked");
        std::fs::create_dir_all(&blocked).unwrap();
        let blocked_tmp = dir.join("blocked.tmp");
        let blocked_validate = dir.join("blocked.validate.tmp");
        std::fs::write(&blocked_tmp, b"blocked-tmp").unwrap();
        std::fs::write(&blocked_validate, b"blocked-validate").unwrap();
        let mut ok = model();
        ok.update_route(
            1,
            RouteUpdate {
                name: Some("写回失败".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let err = ok.save_and_validate(&blocked).unwrap_err();
        assert!(err.contains("写回目标"), "{err}");
        assert_eq!(std::fs::read(&blocked_tmp).unwrap(), b"blocked-tmp");
        assert_eq!(
            std::fs::read(&blocked_validate).unwrap(),
            b"blocked-validate"
        );
        assert!(blocked.is_dir(), "目标目录不得被替换");

        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec![
                "a.xml",
                "a.xml.tmp",
                "a.xml.validate.tmp",
                "blocked",
                "blocked.tmp",
                "blocked.validate.tmp",
            ],
            "不得残留本轮临时文件或改动哨兵"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 编译期检查每族的形态，运行期核对属性名、顺序与读写口径。
    #[test]
    fn table_family_declarations_pin_attr_schema() {
        use super::table_family::{AttrDecl, AttrKind, ChildSectionRow, RootLastRow, SectionRow, TableRow};
        fn assert_root_last<T: RootLastRow>() {}
        fn assert_section<T: SectionRow>() {}
        fn assert_child<T: ChildSectionRow<Parent = CarRouteEdit>>() {}
        fn assert_last_valid<T: super::table_family::LastValidRow>() {}
        assert_last_valid::<RsuEdit>();
        assert_section::<NmvInputEdit>();
        assert_root_last::<TrunkLineEdit>();
        assert_section::<DroneRouteEdit>();
        assert_section::<QueueCounterEdit>();
        assert_section::<ExpectedSpeedEdit>();
        assert_section::<GreenbeltEdit>();
        assert_section::<TransectEdit>();
        assert_section::<CarInputEdit>();
        assert_section::<CapturePointEdit>();
        assert_section::<SignalTimingEdit>();
        assert_section::<PedAreaEdit>();
        assert_section::<PedInputEdit>();
        assert_section::<ZebraCrossingEdit>();
        assert_section::<CarRouteEdit>();
        assert_child::<StaticCarRouteEdit>();

        fn schema(attrs: &'static [AttrDecl]) -> Vec<(&'static str, AttrKind)> {
            attrs.iter().map(|decl| (decl.attr, decl.kind)).collect()
        }
        use AttrKind::{OptionalF64, OptionalI32, Text};
        assert_eq!(
            schema(RsuEdit::ATTRS),
            [
                ("rsuName", Text), ("rsuNo", AttrKind::I32OrOne),
                ("location", AttrKind::LocationXY), ("radius", AttrKind::F64OrZero),
                ("roadNo", AttrKind::I32OrZero), ("status", AttrKind::BoolOrTrue),
            ]
        );
        assert_eq!(
            schema(NmvInputEdit::ATTRS),
            [
                ("startTime", AttrKind::RequiredI32), ("endTime", AttrKind::RequiredI32),
                ("roadNo", AttrKind::RequiredI32), ("fino", AttrKind::RequiredI32),
                ("fiName", Text), ("volume", AttrKind::RequiredI32),
            ]
        );
        assert_eq!(
            schema(CarInputEdit::ATTRS),
            [
                ("startTime", OptionalF64), ("endTime", OptionalF64), ("roadNo", OptionalI32),
                ("cino", OptionalI32), ("ciName", Text), ("volume", OptionalF64),
                ("nodeId", OptionalI32), ("bigCarRatio", Text), ("midCarRatio", Text),
                ("smallCarRatio", Text),
            ]
        );
        assert_eq!(
            schema(CapturePointEdit::ATTRS),
            [
                ("dcNo", OptionalI32), ("dcName", Text), ("location", OptionalF64),
                ("nodeId", OptionalI32), ("roadNo", OptionalI32), ("laneNo", OptionalI32),
            ]
        );
        assert_eq!(
            schema(SignalTimingEdit::ATTRS),
            [
                ("nodeId", OptionalI32), ("phaseNo", OptionalI32), ("phaseName", Text),
                ("phaseState", Text), ("pedPhaseState", Text), ("nxtPhaseState", OptionalI32),
                ("phaseDuration", OptionalI32), ("offset", OptionalI32),
            ]
        );
        assert_eq!(
            schema(GreenbeltEdit::ATTRS),
            [
                ("num", AttrKind::RequiredI32),
                ("geom", AttrKind::Geom),
                ("greenbeltWidth", AttrKind::OptionalF64),
            ]
        );
        assert_eq!(
            schema(TransectEdit::ATTRS),
            [
                ("roadNo", AttrKind::RequiredI32),
                ("transectNo", AttrKind::RequiredI32),
                ("transectName", AttrKind::Text),
                ("location", AttrKind::OptionalF64),
                ("coordinates", AttrKind::Text),
                ("sectionIndex", AttrKind::RequiredI32),
            ]
        );
        assert_eq!(
            schema(TrunkLineEdit::ATTRS),
            [
                ("trunkNo", AttrKind::RequiredI32),
                ("trunkName", AttrKind::Text),
                ("maxEdgeClo", AttrKind::RequiredI32),
                ("minEdgeClo", AttrKind::RequiredI32),
                ("maxEdgeId", AttrKind::RequiredI32),
                ("minEdgeId", AttrKind::RequiredI32),
            ]
        );
        assert_eq!(
            schema(DroneRouteEdit::ATTRS),
            [
                ("startTime", AttrKind::RequiredI32),
                ("endTime", AttrKind::RequiredI32),
                ("dno", AttrKind::RequiredI32),
                ("dName", AttrKind::Text),
                ("start", AttrKind::Text),
                ("end", AttrKind::Text),
                ("speed", AttrKind::OptionalF64),
                ("height", AttrKind::OptionalF64),
            ]
        );
        assert_eq!(
            schema(QueueCounterEdit::ATTRS),
            [
                ("id", AttrKind::RequiredI32),
                ("roadNo", AttrKind::RequiredI32),
                ("qcNo", AttrKind::RequiredI32),
                ("qcName", AttrKind::Text),
                ("location", AttrKind::OptionalF64),
                ("nodeId", AttrKind::RequiredI32),
            ]
        );
        assert_eq!(
            schema(ExpectedSpeedEdit::ATTRS),
            [
                ("id", AttrKind::RequiredI32),
                ("startTime", AttrKind::RequiredI32),
                ("endTime", AttrKind::RequiredI32),
                ("roadNo", AttrKind::RequiredI32),
                ("laneNo", AttrKind::RequiredI32),
                ("esNo", AttrKind::RequiredI32),
                ("esName", AttrKind::Text),
                ("location", AttrKind::OptionalF64),
                ("esDistribution1", AttrKind::Text),
                ("esDistribution2", AttrKind::Text),
                ("esDistribution3", AttrKind::Text),
                ("esDistribution4", AttrKind::Text),
                ("esDistribution5", AttrKind::Text),
                ("esDistribution6", AttrKind::Text),
                ("nodeId", AttrKind::RequiredI32),
            ]
        );
        assert_eq!(
            schema(ExpectedSpeedEdit::ATTRS),
            [
                ("id", AttrKind::RequiredI32),
                ("startTime", AttrKind::RequiredI32),
                ("endTime", AttrKind::RequiredI32),
                ("roadNo", AttrKind::RequiredI32),
                ("laneNo", AttrKind::RequiredI32),
                ("esNo", AttrKind::RequiredI32),
                ("esName", AttrKind::Text),
                ("location", AttrKind::OptionalF64),
                ("esDistribution1", AttrKind::Text),
                ("esDistribution2", AttrKind::Text),
                ("esDistribution3", AttrKind::Text),
                ("esDistribution4", AttrKind::Text),
                ("esDistribution5", AttrKind::Text),
                ("esDistribution6", AttrKind::Text),
                ("nodeId", AttrKind::RequiredI32),
            ]
        );
        // `pedInfos/*` 嵌套三族的属性名、顺序与口径（含 TrimmedText）。
        assert_eq!(
            schema(PedAreaEdit::ATTRS),
            [
                ("id", AttrKind::RequiredI32),
                ("length", OptionalF64),
                ("x", OptionalF64),
                ("y", OptionalF64),
            ]
        );
        assert_eq!(
            schema(PedInputEdit::ATTRS),
            [
                ("areaId", AttrKind::RequiredI32),
                ("nodeId", OptionalI32),
                ("startTime", AttrKind::RequiredI32),
                ("endTime", AttrKind::RequiredI32),
                ("volume", AttrKind::RequiredI32),
            ]
        );
        assert_eq!(
            schema(ZebraCrossingEdit::ATTRS),
            [
                ("id", AttrKind::RequiredI32),
                ("nodeId", OptionalI32),
                ("roadNo", OptionalI32),
                ("lightDurationsUpper", AttrKind::TrimmedText),
                ("lightDurationsLower", AttrKind::TrimmedText),
                ("lightColor", AttrKind::TrimmedText),
                ("connectedAreas", AttrKind::TrimmedText),
                ("area1Id", OptionalI32),
                ("area2Id", OptionalI32),
            ]
        );
        // `carRoutes` / `staticCarRoutes` 父子两族属性名、顺序与口径（含 BoolOrFalse）。
        assert_eq!(
            schema(CarRouteEdit::ATTRS),
            [
                ("carRouteNo", OptionalI32), ("crName", Text), ("roadNo", OptionalI32),
                ("location", OptionalF64), ("carClass", Text),
                ("allCarType", AttrKind::BoolOrFalse), ("nodeId", OptionalI32),
            ]
        );
        assert_eq!(
            schema(StaticCarRouteEdit::ATTRS),
            [
                ("staticCarRouteNo", OptionalI32), ("scrName", Text), ("carRouteNo", OptionalI32),
                ("desRoadNo", OptionalI32), ("location", OptionalF64),
                ("volume", OptionalI32), ("nodeId", OptionalI32),
            ]
        );
        assert_eq!(TrunkLineEdit::TAG, "trunkLine");
        assert_eq!(DroneRouteEdit::TAG, "droneRoute");
        assert_eq!(DroneRouteEdit::SECTION, "droneRoutes");
        assert_eq!(QueueCounterEdit::TAG, "queueCounter");
        assert_eq!(QueueCounterEdit::SECTION, "queueCounters");
        assert_eq!(ExpectedSpeedEdit::TAG, "expectedSpeed");
        assert_eq!(ExpectedSpeedEdit::SECTION, "expectedSpeeds");
        // 嵌套三族的标签/段名/外层段名 + 删除前钩子声明面。
        assert_eq!(PedAreaEdit::TAG, "area");
        assert_eq!(PedAreaEdit::SECTION, "pedAreas");
        assert_eq!(PedAreaEdit::OUTER, Some("pedInfos"));
        assert_eq!(PedInputEdit::TAG, "pedInput");
        assert_eq!(PedInputEdit::SECTION, "pedInputs");
        assert_eq!(PedInputEdit::OUTER, Some("pedInfos"));
        assert_eq!(ZebraCrossingEdit::TAG, "zebraCrossing");
        assert_eq!(ZebraCrossingEdit::SECTION, "zebraCrossings");
        assert_eq!(ZebraCrossingEdit::OUTER, Some("pedInfos"));
        assert_eq!(DroneRouteEdit::OUTER, None, "顶层族 OUTER 缺省 None");
        assert!(PedAreaEdit::REMOVE_GUARD.is_some(), "pedAreas 声明了删除前引用检查");
        assert!(PedInputEdit::REMOVE_GUARD.is_none());
        assert!(ZebraCrossingEdit::REMOVE_GUARD.is_none());
        // 父子两族的标签/段名/中文标签与父类型关系。
        assert_eq!(CarRouteEdit::TAG, "carRoute");
        assert_eq!(CarRouteEdit::SECTION, "carRoutes");
        assert_eq!(CarRouteEdit::OUTER, None);
        assert_eq!(CarRouteEdit::LABEL, "车辆路径");
        assert_eq!(StaticCarRouteEdit::TAG, "staticCarRoutes");
        assert_eq!(<StaticCarRouteEdit as ChildSectionRow>::LABEL, "静态车辆路径");
    }

    /// 表族读路径逐字节 golden：保存出的 XML 必须完全相同。
    ///
    /// 期望串来自 `.scratch/td246-stage1-20261223/golden/capture_pre_migration.txt`
    /// （逐字节基线，不重采、不改期望值），七个场景与 spec §4 第 1 条一一对应：
    /// a 原样往返 / b update_trunk / c add_trunk / d update_drone / e add_drone /
    /// f 新建段 / g 删 drone。比对含末尾换行。
    #[test]
    fn table_family_pilot_preserves_saved_xml_bytes() {
        const FIXTURE: &str = r#"<root>
  <routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes>
  <trunkLine trunkNo="1" trunkName="干线" maxEdgeClo="4" minEdgeClo="3" maxEdgeId="2" minEdgeId="1" keep="x"><z a="1"/></trunkLine>
  <droneRoutes>
    <droneRoute startTime="0" endTime="100" dno="1" dName="D1" start="1,2" end="3,4" speed="10" height="20" keep="x"/>
    <y b="2"/>
  </droneRoutes>
</root>"#;
        const BARE: &str = r#"<root>
  <routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes>
</root>"#;
        const A_ROUNDTRIP: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <trunkLine trunkNo="1" trunkName="干线" maxEdgeClo="4" minEdgeClo="3" maxEdgeId="2" minEdgeId="1" keep="x">
    <z a="1"/>
  </trunkLine>
  <droneRoutes>
    <droneRoute startTime="0" endTime="100" dno="1" dName="D1" start="1,2" end="3,4" speed="10" height="20" keep="x"/>
    <y b="2"/>
  </droneRoutes>
</root>
"#;
        const B_UPDATE_TRUNK: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <trunkLine trunkNo="2" trunkName="干线2" maxEdgeClo="5" minEdgeClo="6" maxEdgeId="7" minEdgeId="8" keep="x">
    <z a="1"/>
  </trunkLine>
  <droneRoutes>
    <droneRoute startTime="0" endTime="100" dno="1" dName="D1" start="1,2" end="3,4" speed="10" height="20" keep="x"/>
    <y b="2"/>
  </droneRoutes>
</root>
"#;
        const C_ADD_TRUNK: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <trunkLine trunkNo="9" trunkName="新干线" maxEdgeClo="1" minEdgeClo="2" maxEdgeId="3" minEdgeId="4"/>
</root>
"#;
        const D_UPDATE_DRONE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <trunkLine trunkNo="1" trunkName="干线" maxEdgeClo="4" minEdgeClo="3" maxEdgeId="2" minEdgeId="1" keep="x">
    <z a="1"/>
  </trunkLine>
  <droneRoutes>
    <droneRoute startTime="5" endTime="50" dno="1" dName="D1b" start="5,6" end="7,8" speed="12.5" height="30" keep="x"/>
    <y b="2"/>
  </droneRoutes>
</root>
"#;
        const E_ADD_DRONE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <trunkLine trunkNo="1" trunkName="干线" maxEdgeClo="4" minEdgeClo="3" maxEdgeId="2" minEdgeId="1" keep="x">
    <z a="1"/>
  </trunkLine>
  <droneRoutes>
    <droneRoute startTime="5" endTime="50" dno="1" dName="D1b" start="5,6" end="7,8" speed="12.5" height="30" keep="x"/>
    <y b="2"/>
    <droneRoute startTime="0" endTime="60" dno="2" dName="D2" start="0,0" end="9,9" speed="8" height="15"/>
  </droneRoutes>
</root>
"#;
        const F_ADD_DRONE_FRESH_SECTION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <droneRoutes>
    <droneRoute startTime="0" endTime="60" dno="7" dName="D7" start="0,0" end="9,9" speed="8" height="15"/>
  </droneRoutes>
</root>
"#;
        const G_REMOVE_DRONE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <trunkLine trunkNo="1" trunkName="干线" maxEdgeClo="4" minEdgeClo="3" maxEdgeId="2" minEdgeId="1" keep="x">
    <z a="1"/>
  </trunkLine>
  <droneRoutes>
    <y b="2"/>
  </droneRoutes>
</root>
"#;
        let updated_trunk = || TrunkLineEdit {
            trunk_no: 2,
            trunk_name: "干线2".into(),
            max_edge_clo: 5,
            min_edge_clo: 6,
            max_edge_id: 7,
            min_edge_id: 8,
        };
        let updated_drone = || DroneRouteEdit {
            start_time: 5,
            end_time: 50,
            dno: 1,
            d_name: "D1b".into(),
            start: "5,6".into(),
            end: "7,8".into(),
            speed: 12.5,
            height: 30.0,
        };
        // a 原样往返。
        let model = NetworkEditModel::from_text(FIXTURE).expect("解析夹具");
        assert_eq!(model.doc().to_xml(), A_ROUNDTRIP, "场景 a 原样往返");
        // b 更新干线：属性原位改值，未知属性 keep 与子节点 <z> 保留。
        let mut model = NetworkEditModel::from_text(FIXTURE).expect("解析夹具");
        model.update_trunk_line(updated_trunk()).expect("更新干线");
        assert_eq!(model.doc().to_xml(), B_UPDATE_TRUNK, "场景 b update_trunk");
        // c 新增干线（BARE 起点）：属性按声明顺序写出。
        let mut model = NetworkEditModel::from_text(BARE).expect("解析 BARE");
        model
            .add_trunk_line(TrunkLineEdit {
                trunk_no: 9,
                trunk_name: "新干线".into(),
                max_edge_clo: 1,
                min_edge_clo: 2,
                max_edge_id: 3,
                min_edge_id: 4,
            })
            .expect("新增干线");
        assert_eq!(model.doc().to_xml(), C_ADD_TRUNK, "场景 c add_trunk");
        // d 更新航线。
        let mut model = NetworkEditModel::from_text(FIXTURE).expect("解析夹具");
        model.update_drone_route(0, updated_drone()).expect("更新航线");
        assert_eq!(
            model.doc().to_xml(),
            D_UPDATE_DRONE,
            "场景 d update_drone"
        );
        // e 在 d 之后追加一条航线。
        let mut model = NetworkEditModel::from_text(FIXTURE).expect("解析夹具");
        model.update_drone_route(0, updated_drone()).expect("更新航线");
        model
            .add_drone_route(DroneRouteEdit {
                start_time: 0,
                end_time: 60,
                dno: 2,
                d_name: "D2".into(),
                start: "0,0".into(),
                end: "9,9".into(),
                speed: 8.0,
                height: 15.0,
            })
            .expect("新增航线");
        assert_eq!(model.doc().to_xml(), E_ADD_DRONE, "场景 e add_drone");
        // f 段缺失时新增航线：新建 <droneRoutes> 段。
        let mut model = NetworkEditModel::from_text(BARE).expect("解析 BARE");
        model
            .add_drone_route(DroneRouteEdit {
                start_time: 0,
                end_time: 60,
                dno: 7,
                d_name: "D7".into(),
                start: "0,0".into(),
                end: "9,9".into(),
                speed: 8.0,
                height: 15.0,
            })
            .expect("新建段");
        assert_eq!(
            model.doc().to_xml(),
            F_ADD_DRONE_FRESH_SECTION,
            "场景 f 新建段"
        );
        // g 删除航线：未知子节点 <y> 保留，段整体保留。
        let mut model = NetworkEditModel::from_text(FIXTURE).expect("解析夹具");
        model.remove_drone_route(0).expect("删除航线");
        assert_eq!(model.doc().to_xml(), G_REMOVE_DRONE, "场景 g remove_drone");
    }

    /// `queueCounter` / `expectedSpeed` 两族逐字节 golden：保存出的 XML 必须逐字节相同。
    ///
    /// 期望串来自 `.scratch/b191-20261223/golden/capture_pre_migration.txt`
    /// （逐字节基线，不重采、不改期望值），十二个场景与 spec §4 第 1 条一一对应：
    /// 排队计数器 a 原样往返 / b update / c add / d remove / e 新建段 / f 删空段；
    /// 期望速度 g 原样往返 / h update / i add / j remove / k 新建段 / l 删空段。比对含末尾换行。
    #[test]
    fn table_family_extended_pilot_preserves_saved_xml_bytes() {
        const Q_FIXTURE: &str = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><queueCounters><queueCounter id="5" roadNo="1" qcNo="1" qcName="Q1" location="30" nodeId="7" keep="x"/><z c="3"/></queueCounters></root>"#;
        const Q_SINGLE: &str = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><queueCounters><queueCounter id="1" roadNo="1" qcNo="1" qcName="Q" location="0" nodeId="0"/></queueCounters></root>"#;
        const BARE_Q: &str = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes></root>"#;
        const E_FIXTURE: &str = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" speed="20" width="3.5"/></lanes><expectedSpeeds><expectedSpeed id="5" startTime="0" endTime="60" roadNo="1" laneNo="1" esNo="1" esName="E1" location="30" esDistribution1="0.2" esDistribution2="0.2" esDistribution3="0.2" esDistribution4="0.2" esDistribution5="0.1" esDistribution6="0.1" nodeId="7" keep="x"/><w d="4"/></expectedSpeeds></root>"#;
        const E_SINGLE: &str = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" speed="20" width="3.5"/></lanes><expectedSpeeds><expectedSpeed id="1" startTime="0" endTime="10" roadNo="1" laneNo="1" esNo="1" esName="E" location="0" esDistribution1="0" esDistribution2="0" esDistribution3="0" esDistribution4="0" esDistribution5="0" esDistribution6="0" nodeId="0"/></expectedSpeeds></root>"#;
        const BARE_E: &str = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" speed="20" width="3.5"/></lanes></root>"#;
        const A_Q_ROUNDTRIP: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <queueCounters>
    <queueCounter id="5" roadNo="1" qcNo="1" qcName="Q1" location="30" nodeId="7" keep="x"/>
    <z c="3"/>
  </queueCounters>
</root>
"#;
        const B_Q_UPDATE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <queueCounters>
    <queueCounter id="5" roadNo="1" qcNo="2" qcName="Q1b" location="42.5" nodeId="9" keep="x"/>
    <z c="3"/>
  </queueCounters>
</root>
"#;
        const C_Q_ADD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <queueCounters>
    <queueCounter id="5" roadNo="1" qcNo="2" qcName="Q1b" location="42.5" nodeId="9" keep="x"/>
    <z c="3"/>
    <queueCounter id="6" roadNo="1" qcNo="9" qcName="Q9" location="10" nodeId="9"/>
  </queueCounters>
</root>
"#;
        const D_Q_REMOVE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <queueCounters>
    <z c="3"/>
  </queueCounters>
</root>
"#;
        const E_Q_ADD_FRESH_SECTION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <queueCounters>
    <queueCounter id="1" roadNo="1" qcNo="1" qcName="Q" location="0" nodeId="0"/>
  </queueCounters>
</root>
"#;
        const F_Q_REMOVE_LAST_SECTION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
</root>
"#;
        const G_E_ROUNDTRIP: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="20" width="3.5"/>
  </lanes>
  <expectedSpeeds>
    <expectedSpeed id="5" startTime="0" endTime="60" roadNo="1" laneNo="1" esNo="1" esName="E1" location="30" esDistribution1="0.2" esDistribution2="0.2" esDistribution3="0.2" esDistribution4="0.2" esDistribution5="0.1" esDistribution6="0.1" nodeId="7" keep="x"/>
    <w d="4"/>
  </expectedSpeeds>
</root>
"#;
        const H_E_UPDATE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="20" width="3.5"/>
  </lanes>
  <expectedSpeeds>
    <expectedSpeed id="5" startTime="10" endTime="90" roadNo="1" laneNo="1" esNo="1" esName="E1b" location="42.5" esDistribution1="0.3" esDistribution2="0.2" esDistribution3="0.2" esDistribution4="0.2" esDistribution5="0.05" esDistribution6="0.15" nodeId="8" keep="x"/>
    <w d="4"/>
  </expectedSpeeds>
</root>
"#;
        const I_E_ADD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="20" width="3.5"/>
  </lanes>
  <expectedSpeeds>
    <expectedSpeed id="5" startTime="10" endTime="90" roadNo="1" laneNo="1" esNo="1" esName="E1b" location="42.5" esDistribution1="0.3" esDistribution2="0.2" esDistribution3="0.2" esDistribution4="0.2" esDistribution5="0.05" esDistribution6="0.15" nodeId="8" keep="x"/>
    <w d="4"/>
    <expectedSpeed id="6" startTime="0" endTime="60" roadNo="1" laneNo="1" esNo="9" esName="E9" location="10" esDistribution1="0.1" esDistribution2="0.1" esDistribution3="0.2" esDistribution4="0.2" esDistribution5="0.2" esDistribution6="0.2" nodeId="0"/>
  </expectedSpeeds>
</root>
"#;
        const J_E_REMOVE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="20" width="3.5"/>
  </lanes>
  <expectedSpeeds>
    <w d="4"/>
  </expectedSpeeds>
</root>
"#;
        const K_E_ADD_FRESH_SECTION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="20" width="3.5"/>
  </lanes>
  <expectedSpeeds>
    <expectedSpeed id="1" startTime="0" endTime="10" roadNo="1" laneNo="1" esNo="1" esName="E" location="0" esDistribution1="0" esDistribution2="0" esDistribution3="0" esDistribution4="0" esDistribution5="0" esDistribution6="0" nodeId="0"/>
  </expectedSpeeds>
</root>
"#;
        const L_E_REMOVE_LAST_SECTION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="20" width="3.5"/>
  </lanes>
</root>
"#;
        let updated_queue_counter = || QueueCounterEdit { id: 5, road_no: 1, qc_no: 2, qc_name: "Q1b".into(), location: 42.5, node_id: 9 };
        let updated_expected_speed = || ExpectedSpeedEdit {
            id: 5, start_time: 10, end_time: 90, road_no: 1, lane_no: 1, es_no: 1, es_name: "E1b".into(),
            location: 42.5, es_distribution1: "0.3".into(), es_distribution2: "0.2".into(),
            es_distribution3: "0.2".into(), es_distribution4: "0.2".into(), es_distribution5: "0.05".into(),
            es_distribution6: "0.15".into(), node_id: 8,
        };
        // a 原样往返。
        let model = NetworkEditModel::from_text(Q_FIXTURE).expect("解析排队计数器夹具");
        assert_eq!(model.doc().to_xml(), A_Q_ROUNDTRIP, "场景 a q_roundtrip");
        // b 更新排队计数器：属性原位改值，未知属性 keep 与子节点 <z> 保留。
        let mut model = NetworkEditModel::from_text(Q_FIXTURE).expect("解析排队计数器夹具");
        model.update_queue_counter(0, updated_queue_counter()).expect("更新排队计数器");
        assert_eq!(model.doc().to_xml(), B_Q_UPDATE, "场景 b q_update");
        // c 在 b 之后追加一条：属性按声明顺序写出。
        let mut model = NetworkEditModel::from_text(Q_FIXTURE).expect("解析排队计数器夹具");
        model.update_queue_counter(0, updated_queue_counter()).expect("更新排队计数器");
        model
            .add_queue_counter(QueueCounterEdit { id: 6, qc_no: 9, qc_name: "Q9".into(), location: 10.0, ..updated_queue_counter() })
            .expect("新增排队计数器");
        assert_eq!(model.doc().to_xml(), C_Q_ADD, "场景 c q_add");
        // d 删除唯一条：未知子节点 <z> 保留，段整体保留。
        let mut model = NetworkEditModel::from_text(Q_FIXTURE).expect("解析排队计数器夹具");
        model.remove_queue_counter(0).expect("删除排队计数器");
        assert_eq!(model.doc().to_xml(), D_Q_REMOVE, "场景 d q_remove");
        // e 段缺失时新增：新建 <queueCounters> 段。
        let mut model = NetworkEditModel::from_text(BARE_Q).expect("解析 BARE_Q");
        model
            .add_queue_counter(QueueCounterEdit { id: 1, road_no: 1, qc_no: 1, qc_name: "Q".into(), location: 0.0, node_id: 0 })
            .expect("新建排队计数器段");
        assert_eq!(model.doc().to_xml(), E_Q_ADD_FRESH_SECTION, "场景 e q_add_fresh_section");
        // f 删除唯一一条且段内无未知子节点：整段移除。
        let mut model = NetworkEditModel::from_text(Q_SINGLE).expect("解析 Q_SINGLE");
        model.remove_queue_counter(0).expect("删除最后一条排队计数器");
        assert_eq!(model.doc().to_xml(), F_Q_REMOVE_LAST_SECTION, "场景 f q_remove_last_section");
        // g 期望速度原样往返。
        let model = NetworkEditModel::from_text(E_FIXTURE).expect("解析期望速度夹具");
        assert_eq!(model.doc().to_xml(), G_E_ROUNDTRIP, "场景 g e_roundtrip");
        // h 更新期望速度。
        let mut model = NetworkEditModel::from_text(E_FIXTURE).expect("解析期望速度夹具");
        model.update_expected_speed(0, updated_expected_speed()).expect("更新期望速度");
        assert_eq!(model.doc().to_xml(), H_E_UPDATE, "场景 h e_update");
        // i 在 h 之后追加一条。
        let mut model = NetworkEditModel::from_text(E_FIXTURE).expect("解析期望速度夹具");
        model.update_expected_speed(0, updated_expected_speed()).expect("更新期望速度");
        model
            .add_expected_speed(ExpectedSpeedEdit {
                id: 6, start_time: 0, end_time: 60, es_no: 9, es_name: "E9".into(), location: 10.0,
                es_distribution1: "0.1".into(), es_distribution2: "0.1".into(), es_distribution5: "0.2".into(),
                es_distribution6: "0.2".into(), node_id: 0, ..updated_expected_speed()
            })
            .expect("新增期望速度");
        assert_eq!(model.doc().to_xml(), I_E_ADD, "场景 i e_add");
        // j 删除唯一条：未知子节点 <w> 保留，段整体保留。
        let mut model = NetworkEditModel::from_text(E_FIXTURE).expect("解析期望速度夹具");
        model.remove_expected_speed(0).expect("删除期望速度");
        assert_eq!(model.doc().to_xml(), J_E_REMOVE, "场景 j e_remove");
        // k 段缺失时新增：新建 <expectedSpeeds> 段。
        let mut model = NetworkEditModel::from_text(BARE_E).expect("解析 BARE_E");
        model
            .add_expected_speed(ExpectedSpeedEdit {
                id: 1, start_time: 0, end_time: 10, es_name: "E".into(), location: 0.0,
                es_distribution1: "0".into(), es_distribution2: "0".into(), es_distribution3: "0".into(),
                es_distribution4: "0".into(), es_distribution5: "0".into(), es_distribution6: "0".into(),
                node_id: 0, ..updated_expected_speed()
            })
            .expect("新建期望速度段");
        assert_eq!(model.doc().to_xml(), K_E_ADD_FRESH_SECTION, "场景 k e_add_fresh_section");
        // l 删除唯一一条且段内无未知子节点：整段移除。
        let mut model = NetworkEditModel::from_text(E_SINGLE).expect("解析 E_SINGLE");
        model.remove_expected_speed(0).expect("删除最后一条期望速度");
        assert_eq!(model.doc().to_xml(), L_E_REMOVE_LAST_SECTION, "场景 l e_remove_last_section");
    }

    #[test]
    fn drone_route_mixed_children_follow_matching_ordinals() {
        let xml = r#"<root><droneRoutes><!--keep--><x><droneRoute/></x>
            <droneRoute startTime="0" endTime="3" dno="1"/>
            <![CDATA[keep]]><droneRoute startTime="1" endTime="2" dno="2" ext="y"><z/></droneRoute>
        </droneRoutes></root>"#;
        let mut model = NetworkEditModel::from_text(xml).unwrap();
        let mut second = model.drone_routes()[1].clone();
        second.d_name = "edited".into();
        model.update_drone_route(1, second.clone()).unwrap();
        let mut without_second = model.clone();
        without_second.remove_drone_route(1).unwrap();
        let first = &model.drone_routes()[..1];
        assert_eq!(without_second.drone_routes(), first);
        let reread = NetworkEditModel::from_text(&without_second.doc().to_xml()).unwrap();
        assert_eq!(reread.drone_routes(), first);

        model.remove_drone_route(0).unwrap();
        let saved = model.doc().to_xml();
        assert!(saved.contains("ext=\"y\"") && saved.contains("<z></z>"));
        let loaded = NetworkEditModel::from_text(&saved).unwrap();
        assert_eq!(loaded.drone_routes(), &[second]);
        model.remove_drone_route(0).unwrap();
        let saved = model.doc().to_xml();
        assert!(saved.contains("<!--keep-->") && saved.contains("<![CDATA[keep]]>"));
        assert!(saved.contains("<droneRoute></droneRoute>")); // nested, never counted
    }

    #[test]
    fn drone_route_writes_fail_before_mutating_document_or_view() {
        let mut model = NetworkEditModel::from_text(
            r#"<root><droneRoutes><droneRoute startTime="2" endTime="3" dno="1"/></droneRoutes></root>"#,
        ).unwrap();
        let rows = model.drone_routes().to_vec();
        let before = model.doc().to_xml();
        let row = rows[0].clone();
        for (field, invalid) in [
            ("startTime", DroneRouteEdit { start_time: -1, ..row.clone() }),
            ("endTime", DroneRouteEdit { start_time: 4, ..row.clone() }),
            ("endTime", DroneRouteEdit { end_time: 1, ..row.clone() }),
            ("dno", DroneRouteEdit { dno: 0, ..row.clone() }),
            ("speed", DroneRouteEdit { speed: f64::NAN, ..row.clone() }),
            ("height", DroneRouteEdit { height: f64::INFINITY, ..row.clone() }),
            ("名称", DroneRouteEdit { d_name: "\0".into(), ..row.clone() }),
            ("起点", DroneRouteEdit { start: "\0".into(), ..row.clone() }),
            ("终点", DroneRouteEdit { end: "\0".into(), ..row.clone() }),
        ] {
            let error = model.update_drone_route(0, invalid).unwrap_err();
            assert!(error.contains(field), "expected {field}, got {error}");
        }
        assert!(model.add_drone_route(row.clone()).unwrap_err().contains("重复"));
        assert_eq!(model.doc().to_xml(), before);
        assert_eq!(model.drone_routes(), rows);
        assert!(!model.dirty());

        // 模拟 XML 与视图失配，既有 dirty 也必须保留。
        model.doc.root_mut().children.clear();
        model.dirty = true;
        let missing = "文档中找不到第 0 条 droneRoute";
        assert_eq!(model.update_drone_route(0, row).unwrap_err(), missing);
        assert_eq!(model.remove_drone_route(0).unwrap_err(), missing);
        assert!(model.doc.root().children.is_empty());
        assert_eq!(model.drone_routes(), rows);
        assert!(model.dirty());
    }

    /// ADR-20 的**可重跑**证据：真实路网 `highM` 的保存产物必须与冻结基线逐字节相同。
    ///
    /// `testdata/highm_decoded.xml` 是 `runs/highM_decoded.xml` 的冻结副本（单行 15,646 B）；
    /// `testdata/highm_saved_baseline.xml` 是 `from_file` → `save_to` 产物的冻结副本
    /// （107 行 / 15,753 B / SHA256 `7CDFF854…`）。两者都**原样复制、不重采、不改期望值**，
    /// 用 `include_str!` 纳入 ⇒ 本用例 hermetic，不读 `runs/`、不依赖外部路径。
    ///
    /// 行尾说明：本仓 `core.autocrlf=true` ⇒ 入库 LF 的文件在 Windows 检出为 CRLF，而 `include_str!`
    /// 原样纳入文件字节。故两侧先归一化 CRLF → LF 再逐字节比较（比的仍是同一份 XML 内容、
    /// 属性顺序与末尾换行；检出策略不同不会假红，期望值本身未被放宽）。
    #[test]
    fn highm_saved_xml_matches_frozen_pre_migration_baseline() {
        const INPUT: &str = include_str!("network_edit/testdata/highm_decoded.xml");
        const BASELINE: &str = include_str!("network_edit/testdata/highm_saved_baseline.xml");
        fn normalize_newlines(text: &str) -> String {
            text.replace("\r\n", "\n")
        }
        let input = normalize_newlines(INPUT);
        let baseline = normalize_newlines(BASELINE);
        assert_eq!(input.len(), 15_646, "冻结输入应为 runs/highM_decoded.xml 的副本");
        assert_eq!(
            baseline.len(),
            15_753,
            "冻结基线应为迁移前保存产物的副本（15,753 B）"
        );

        let mut model = NetworkEditModel::from_text(&input).expect("解析 highM 路网");
        let trunk = model.trunk_line().expect("highM 有 1 条 <trunkLine>").clone();
        // 真实路网的属性**文档顺序**（`minEdgeId/maxEdgeId/minEdgeClo/maxEdgeClo`）与声明顺序不同，
        // 所以下面的「同值回写后字节不变」同时钉住「原位改值、不按声明顺序重排/不重建元素」。
        assert_eq!(
            (
                trunk.trunk_no,
                trunk.trunk_name.as_str(),
                trunk.max_edge_clo,
                trunk.min_edge_clo,
                trunk.max_edge_id,
                trunk.min_edge_id,
            ),
            (1, "干线", 0, 2, 0, 1),
            "highM 的 <trunkLine> 六属性应读成这些值"
        );
        assert!(
            model.drone_routes().is_empty(),
            "highM 无 <droneRoutes>，段缺失 ⇒ 空表"
        );
        assert_eq!(
            model.doc().to_xml(),
            baseline,
            "highM 保存产物应与迁移前基线逐字节相同"
        );
        model
            .update_trunk_line(trunk)
            .expect("同值更新 highM 干线");
        assert_eq!(
            model.doc().to_xml(),
            baseline,
            "同值回写后字节仍应与基线相同（原位改值、不改文档内属性顺序、不丢未知属性）"
        );

        let dir = std::env::temp_dir().join(format!("liikesim_highm_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        let path = dir.join("highm_saved.xml");
        model.save_to(&path).expect("写回临时文件");
        let on_disk = std::fs::read(&path).expect("读回保存产物");
        assert_eq!(on_disk.len(), 15_753, "落盘字节数应 = 迁移前保存产物");
        assert_eq!(
            String::from_utf8(on_disk).expect("保存产物应为 UTF-8"),
            baseline,
            "落盘内容应与冻结基线逐字节相同"
        );
        validate_saved_network(&path).expect("原始落盘产物应可被主库解析器读取");
        // 在真实路网上新增、更新、保存并重读，再删掉新增段恢复冻结字节。
        let route = DroneRouteEdit {
            start_time: 2, end_time: 3, dno: 5, d_name: "A".into(),
            start: "1,2".into(), end: "3,4".into(), speed: 1.0, height: 2.0,
        };
        model.add_drone_route(route.clone()).unwrap();
        model.update_drone_route(0, DroneRouteEdit { speed: 4.5, ..route }).unwrap();
        model.save_to(&path).unwrap();
        let expected = baseline.replace("</root>", concat!(
            "  <droneRoutes>\n",
            r#"    <droneRoute startTime="2" endTime="3" dno="5" dName="A" start="1,2" end="3,4" speed="4.5" height="2"/>"#,
            "\n  </droneRoutes>\n</root>",
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
        validate_saved_network(&path).expect("新增段落盘后可被主库解析器读取");
        let mut reopened = NetworkEditModel::from_file(&path).unwrap();
        assert_eq!(reopened.doc().to_xml(), expected);
        reopened.remove_drone_route(0).unwrap();
        assert_eq!(reopened.doc().to_xml(), baseline);
        reopened.save_to(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), baseline);
        validate_saved_network(&path).expect("删除段落盘后可被主库解析器读取");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `pedInfos/*` 嵌套三族逐字节 golden：保存出的 XML 必须逐字节相同。
    ///
    /// 期望串来自 `.scratch/b195/golden/capture_pre_migration.txt`
    /// （逐字节基线，不重采、不改期望值），十八个场景与 spec §4 第 1 条一一对应：
    /// pedAreas a 原样往返 / b 更新第 2 行 / c 追加 / d 改绑后删首行 / e 外层有未知兄弟 / f 两层删空；
    /// pedInputs g 更新第 2 行 / h 追加 / i 删第 2 行 / j 两层删空；
    /// zebraCrossings k 文本 trim 与空串移除属性 / l 空路网新增（空白文本不写属性）/ m 追加后删首行 / n 两层删空；
    /// 另加 o 未知子节点保留段 / p 混排子节点更新 / q 混排子节点删除 / r 空路网新增（新建 pedInfos/pedAreas）。
    /// 比对含末尾换行。
    #[test]
    fn table_family_nested_families_preserve_saved_xml_bytes() {
        const A_PED_ROUNDTRIP: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <pedInfos>
    <pedAreas>
      <area id="1" length="10" x="0" y="0" keep="x"/>
      <area id="2" length="20" x="5" y="5"/>
      <z note="unknown"/>
    </pedAreas>
    <pedInputs>
      <pedInput areaId="1" nodeId="2" startTime="0" endTime="10" volume="5" keep="k"/>
      <pedInput areaId="2" nodeId="0" startTime="1" endTime="20" volume="3"/>
    </pedInputs>
    <zebraCrossings>
      <zebraCrossing id="5" nodeId="7" roadNo="1" lightDurationsUpper="R:10,G:20" lightDurationsLower="r:5,g:15" lightColor="3" connectedAreas="1,2" area1Id="1" area2Id="2" keep="x"/>
      <zz a="1"/>
    </zebraCrossings>
  </pedInfos>
</root>
"#;
        const B_PED_AREA_UPDATE_SECOND: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <pedInfos>
    <pedAreas>
      <area id="1" length="10" x="0" y="0" keep="x"/>
      <area id="2" length="22.5" x="6" y="7"/>
      <z note="unknown"/>
    </pedAreas>
    <pedInputs>
      <pedInput areaId="1" nodeId="2" startTime="0" endTime="10" volume="5" keep="k"/>
      <pedInput areaId="2" nodeId="0" startTime="1" endTime="20" volume="3"/>
    </pedInputs>
    <zebraCrossings>
      <zebraCrossing id="5" nodeId="7" roadNo="1" lightDurationsUpper="R:10,G:20" lightDurationsLower="r:5,g:15" lightColor="3" connectedAreas="1,2" area1Id="1" area2Id="2" keep="x"/>
      <zz a="1"/>
    </zebraCrossings>
  </pedInfos>
</root>
"#;
        const C_PED_AREA_ADD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <pedInfos>
    <pedAreas>
      <area id="1" length="10" x="0" y="0" keep="x"/>
      <area id="2" length="20" x="5" y="5"/>
      <z note="unknown"/>
      <area id="4" length="5" x="3" y="4"/>
    </pedAreas>
    <pedInputs>
      <pedInput areaId="1" nodeId="2" startTime="0" endTime="10" volume="5" keep="k"/>
      <pedInput areaId="2" nodeId="0" startTime="1" endTime="20" volume="3"/>
    </pedInputs>
    <zebraCrossings>
      <zebraCrossing id="5" nodeId="7" roadNo="1" lightDurationsUpper="R:10,G:20" lightDurationsLower="r:5,g:15" lightColor="3" connectedAreas="1,2" area1Id="1" area2Id="2" keep="x"/>
      <zz a="1"/>
    </zebraCrossings>
  </pedInfos>
</root>
"#;
        const D_PED_AREA_REMOVE_AFTER_REBIND: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <pedInfos>
    <pedAreas>
      <area id="2" length="20" x="5" y="5"/>
      <z note="unknown"/>
    </pedAreas>
    <pedInputs>
      <pedInput areaId="2" nodeId="2" startTime="0" endTime="10" volume="5" keep="k"/>
      <pedInput areaId="2" nodeId="0" startTime="1" endTime="20" volume="3"/>
    </pedInputs>
    <zebraCrossings>
      <zebraCrossing id="5" nodeId="7" roadNo="1" lightDurationsUpper="R:10,G:20" lightDurationsLower="r:5,g:15" lightColor="3" connectedAreas="1,2" area1Id="1" area2Id="2" keep="x"/>
      <zz a="1"/>
    </zebraCrossings>
  </pedInfos>
</root>
"#;
        const E_PED_AREA_REMOVE_OUTER_SIBLING_KEPT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <pedInfos>
    <extra/>
  </pedInfos>
</root>
"#;
        const F_PED_AREA_REMOVE_LAST_SECTION_REMOVED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root/>
"#;
        const G_PED_INPUT_UPDATE_SECOND: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <pedInfos>
    <pedAreas>
      <area id="1" length="10" x="0" y="0" keep="x"/>
      <area id="2" length="20" x="5" y="5"/>
      <z note="unknown"/>
    </pedAreas>
    <pedInputs>
      <pedInput areaId="1" nodeId="2" startTime="0" endTime="10" volume="5" keep="k"/>
      <pedInput areaId="2" nodeId="3" startTime="2" endTime="30" volume="8"/>
    </pedInputs>
    <zebraCrossings>
      <zebraCrossing id="5" nodeId="7" roadNo="1" lightDurationsUpper="R:10,G:20" lightDurationsLower="r:5,g:15" lightColor="3" connectedAreas="1,2" area1Id="1" area2Id="2" keep="x"/>
      <zz a="1"/>
    </zebraCrossings>
  </pedInfos>
</root>
"#;
        const H_PED_INPUT_ADD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <pedInfos>
    <pedAreas>
      <area id="1" length="10" x="0" y="0" keep="x"/>
      <area id="2" length="20" x="5" y="5"/>
      <z note="unknown"/>
    </pedAreas>
    <pedInputs>
      <pedInput areaId="1" nodeId="2" startTime="0" endTime="10" volume="5" keep="k"/>
      <pedInput areaId="2" nodeId="0" startTime="1" endTime="20" volume="3"/>
      <pedInput areaId="2" nodeId="1" startTime="5" endTime="15" volume="6"/>
    </pedInputs>
    <zebraCrossings>
      <zebraCrossing id="5" nodeId="7" roadNo="1" lightDurationsUpper="R:10,G:20" lightDurationsLower="r:5,g:15" lightColor="3" connectedAreas="1,2" area1Id="1" area2Id="2" keep="x"/>
      <zz a="1"/>
    </zebraCrossings>
  </pedInfos>
</root>
"#;
        const I_PED_INPUT_REMOVE_SECOND: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <pedInfos>
    <pedAreas>
      <area id="1" length="10" x="0" y="0" keep="x"/>
      <area id="2" length="20" x="5" y="5"/>
      <z note="unknown"/>
    </pedAreas>
    <pedInputs>
      <pedInput areaId="1" nodeId="2" startTime="0" endTime="10" volume="5" keep="k"/>
    </pedInputs>
    <zebraCrossings>
      <zebraCrossing id="5" nodeId="7" roadNo="1" lightDurationsUpper="R:10,G:20" lightDurationsLower="r:5,g:15" lightColor="3" connectedAreas="1,2" area1Id="1" area2Id="2" keep="x"/>
      <zz a="1"/>
    </zebraCrossings>
  </pedInfos>
</root>
"#;
        const J_PED_INPUT_REMOVE_LAST_SECTION_REMOVED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root/>
"#;
        const K_ZEBRA_UPDATE_TRIM_CLEAR: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <pedInfos>
    <pedAreas>
      <area id="1" length="10" x="0" y="0" keep="x"/>
      <area id="2" length="20" x="5" y="5"/>
      <z note="unknown"/>
    </pedAreas>
    <pedInputs>
      <pedInput areaId="1" nodeId="2" startTime="0" endTime="10" volume="5" keep="k"/>
      <pedInput areaId="2" nodeId="0" startTime="1" endTime="20" volume="3"/>
    </pedInputs>
    <zebraCrossings>
      <zebraCrossing id="5" nodeId="8" roadNo="1" lightDurationsUpper="R:12,G:22" connectedAreas="1, 2" area1Id="1" area2Id="2" keep="x"/>
      <zz a="1"/>
    </zebraCrossings>
  </pedInfos>
</root>
"#;
        const L_ZEBRA_ADD_BLANK_TEXTS_FRESH: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <pedInfos>
    <zebraCrossings>
      <zebraCrossing id="1" nodeId="0" roadNo="1" area1Id="0" area2Id="0"/>
    </zebraCrossings>
  </pedInfos>
</root>
"#;
        const M_ZEBRA_ADD_THEN_REMOVE_FIRST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <pedInfos>
    <pedAreas>
      <area id="1" length="10" x="0" y="0" keep="x"/>
      <area id="2" length="20" x="5" y="5"/>
      <z note="unknown"/>
    </pedAreas>
    <pedInputs>
      <pedInput areaId="1" nodeId="2" startTime="0" endTime="10" volume="5" keep="k"/>
      <pedInput areaId="2" nodeId="0" startTime="1" endTime="20" volume="3"/>
    </pedInputs>
    <zebraCrossings>
      <zz a="1"/>
      <zebraCrossing id="6" nodeId="0" roadNo="1" lightDurationsUpper="U:1" lightColor="2" connectedAreas="1,2" area1Id="1" area2Id="2"/>
    </zebraCrossings>
  </pedInfos>
</root>
"#;
        const N_ZEBRA_REMOVE_LAST_SECTION_REMOVED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root/>
"#;
        const O_PED_AREA_UNKNOWN_CHILD_KEEPS_SECTION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <pedInfos>
    <pedAreas>
      <foo bar="1"/>
    </pedAreas>
  </pedInfos>
</root>
"#;
        const P_PED_INPUT_MIXED_UPDATE_SECOND: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <pedInfos>
    <!--c-->
    <pedAreas><x><area id="9"></area></x><!--k--><area id="1" length="10" x="0" y="0"></area><![CDATA[z]]><area id="2" length="20" x="5" y="5"></area><tail></tail></pedAreas>
    <alien/>
    <pedInputs>
      <x>
        <pedInput areaId="9"/>
      </x>
      <pedInput areaId="1" startTime="0" endTime="5" volume="1"/>
      <pedInput areaId="1" startTime="2" endTime="8" volume="3" nodeId="4"/>
    </pedInputs>
    <zebraCrossings>
      <x>
        <zebraCrossing id="9"/>
      </x>
      <zebraCrossing id="5" nodeId="7" roadNo="1"/>
      <zebraCrossing id="6"/>
    </zebraCrossings>
  </pedInfos>
</root>
"#;
        const Q_PED_INPUT_MIXED_REMOVE_SECOND: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <pedInfos>
    <!--c-->
    <pedAreas><x><area id="9"></area></x><!--k--><area id="1" length="10" x="0" y="0"></area><![CDATA[z]]><area id="2" length="20" x="5" y="5"></area><tail></tail></pedAreas>
    <alien/>
    <pedInputs>
      <x>
        <pedInput areaId="9"/>
      </x>
      <pedInput areaId="1" startTime="0" endTime="5" volume="1"/>
    </pedInputs>
    <zebraCrossings>
      <x>
        <zebraCrossing id="9"/>
      </x>
      <zebraCrossing id="5" nodeId="7" roadNo="1"/>
      <zebraCrossing id="6"/>
    </zebraCrossings>
  </pedInfos>
</root>
"#;
        const R_PED_AREA_ADD_FRESH_PEDINFOS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <pedInfos>
    <pedAreas>
      <area id="1" length="10" x="0" y="0"/>
    </pedAreas>
  </pedInfos>
</root>
"#;
        const FIXTURE: &str = r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/>
  </routes>
  <pedInfos>
    <pedAreas>
      <area id="1" length="10" x="0" y="0" keep="x"/>
      <area id="2" length="20" x="5" y="5"/>
      <z note="unknown"/>
    </pedAreas>
    <pedInputs>
      <pedInput areaId="1" nodeId="2" startTime="0" endTime="10" volume="5" keep="k"/>
      <pedInput areaId="2" nodeId="0" startTime="1" endTime="20" volume="3"/>
    </pedInputs>
    <zebraCrossings>
      <zebraCrossing id="5" nodeId="7" roadNo="1" lightDurationsUpper="R:10,G:20" lightDurationsLower="r:5,g:15" lightColor="3" connectedAreas="1,2" area1Id="1" area2Id="2" keep="x"/>
      <zz a="1"/>
    </zebraCrossings>
  </pedInfos>
</root>"#;
        const BARE: &str = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes></root>"#;
        const MIXED: &str = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><pedInfos><!--c--><pedAreas><x><area id="9"/></x><!--k--><area id="1" length="10" x="0" y="0"/><![CDATA[z]]><area id="2" length="20" x="5" y="5"/><tail/></pedAreas><alien/><pedInputs><x><pedInput areaId="9"/></x><pedInput areaId="1" startTime="0" endTime="5" volume="1"/><pedInput areaId="1" startTime="1" endTime="6" volume="2"/></pedInputs><zebraCrossings><x><zebraCrossing id="9"/></x><zebraCrossing id="5" nodeId="7" roadNo="1"/><zebraCrossing id="6"/></zebraCrossings></pedInfos></root>"#;
        let area = |id: i32, length: f64, x: f64, y: f64| PedAreaEdit { id, length, x, y };
        let input = |area_id: i32, node_id: i32, start_time: i32, end_time: i32, volume: i32| PedInputEdit {
            area_id,
            node_id,
            start_time,
            end_time,
            volume,
        };
        let zebra = |id: i32,
                     node_id: i32,
                     road_no: i32,
                     upper: &str,
                     lower: &str,
                     color: &str,
                     connected: &str,
                     area1: i32,
                     area2: i32| ZebraCrossingEdit {
            id,
            node_id,
            road_no,
            light_durations_upper: upper.into(),
            light_durations_lower: lower.into(),
            light_color: color.into(),
            connected_areas: connected.into(),
            area1_id: area1,
            area2_id: area2,
        };
        let fixture = || NetworkEditModel::from_text(FIXTURE).expect("解析夹具");

        // a 原样往返。
        assert_eq!(fixture().doc().to_xml(), A_PED_ROUNDTRIP, "场景 a ped_roundtrip");
        // b 更新第 2 行行人区：属性原位改值，未知属性 keep 与未知子节点 <z> 保留。
        let mut model = fixture();
        model.update_ped_area(1, area(2, 22.5, 6.0, 7.0)).expect("更新第二行行人区");
        assert_eq!(model.doc().to_xml(), B_PED_AREA_UPDATE_SECOND, "场景 b update_ped_area(1)");
        // c 追加行人区：写到内层末尾（<z> 之后）。
        let mut model = fixture();
        model.add_ped_area(area(4, 5.0, 3.0, 4.0)).expect("追加行人区");
        assert_eq!(model.doc().to_xml(), C_PED_AREA_ADD, "场景 c add_ped_area");
        // d 先改绑输入 0 到区域 2，再删被引用的首行行人区。
        let mut model = fixture();
        model.update_ped_input(0, input(2, 2, 0, 10, 5)).expect("改绑行人输入");
        model.remove_ped_area(0).expect("删除首行行人区");
        assert_eq!(model.doc().to_xml(), D_PED_AREA_REMOVE_AFTER_REBIND, "场景 d remove_ped_area(0)");
        // e 删空 pedAreas，但 pedInfos 有未知兄弟 <extra>：只移除 pedAreas。
        let mut model = NetworkEditModel::from_text(
            r#"<root><pedInfos><pedAreas><area id="1" length="10" x="0" y="0"/></pedAreas><extra/></pedInfos></root>"#,
        ).expect("解析 e");
        model.remove_ped_area(0).expect("删空 pedAreas");
        assert_eq!(model.doc().to_xml(), E_PED_AREA_REMOVE_OUTER_SIBLING_KEPT, "场景 e");
        // f 删空 pedAreas 与 pedInfos：两层都移除。
        let mut model = NetworkEditModel::from_text(
            r#"<root><pedInfos><pedAreas><area id="1" length="10" x="0" y="0"/></pedAreas></pedInfos></root>"#,
        ).expect("解析 f");
        model.remove_ped_area(0).expect("删除最后一条行人区");
        assert_eq!(model.doc().to_xml(), F_PED_AREA_REMOVE_LAST_SECTION_REMOVED, "场景 f");
        // g 更新第 2 行行人输入。
        let mut model = fixture();
        model.update_ped_input(1, input(2, 3, 2, 30, 8)).expect("更新第二行行人输入");
        assert_eq!(model.doc().to_xml(), G_PED_INPUT_UPDATE_SECOND, "场景 g update_ped_input(1)");
        // h 追加行人输入。
        let mut model = fixture();
        model.add_ped_input(input(2, 1, 5, 15, 6)).expect("追加行人输入");
        assert_eq!(model.doc().to_xml(), H_PED_INPUT_ADD, "场景 h add_ped_input");
        // i 删除第 2 行行人输入。
        let mut model = fixture();
        model.remove_ped_input(1).expect("删除第二行行人输入");
        assert_eq!(model.doc().to_xml(), I_PED_INPUT_REMOVE_SECOND, "场景 i remove_ped_input(1)");
        // j 删空 pedInputs 且外层空：两层都移除。
        let mut model = NetworkEditModel::from_text(
            r#"<root><pedInfos><pedInputs><pedInput areaId="1" startTime="0" endTime="5" volume="1"/></pedInputs></pedInfos></root>"#,
        ).expect("解析 j");
        model.remove_ped_input(0).expect("删除最后一条行人输入");
        assert_eq!(model.doc().to_xml(), J_PED_INPUT_REMOVE_LAST_SECTION_REMOVED, "场景 j");
        // k 更新斑马线：文本属性 trim / 空白串移除属性。
        let mut model = fixture();
        model
            .update_zebra_crossing(0, zebra(5, 8, 1, " R:12,G:22 ", "   ", "", " 1, 2 ", 1, 2))
            .expect("更新斑马线");
        assert_eq!(model.doc().to_xml(), K_ZEBRA_UPDATE_TRIM_CLEAR, "场景 k update_zebra_crossing(0)");
        // l 空路网新增斑马线：空白文本不写属性，新建 pedInfos/zebraCrossings。
        let mut model = NetworkEditModel::from_text(BARE).expect("解析 BARE");
        model
            .add_zebra_crossing(zebra(1, 0, 1, "", " ", "", "", 0, 0))
            .expect("新增斑马线");
        assert_eq!(model.doc().to_xml(), L_ZEBRA_ADD_BLANK_TEXTS_FRESH, "场景 l add_zebra_crossing");
        // m 追加斑马线后删除首条。
        let mut model = fixture();
        model
            .add_zebra_crossing(zebra(6, 0, 1, "U:1", "", "2", "1,2", 1, 2))
            .expect("追加斑马线");
        model.remove_zebra_crossing(0).expect("删除首条斑马线");
        assert_eq!(model.doc().to_xml(), M_ZEBRA_ADD_THEN_REMOVE_FIRST, "场景 m");
        // n 删空 zebraCrossings 且外层空：两层都移除。
        let mut model = NetworkEditModel::from_text(
            r#"<root><pedInfos><zebraCrossings><zebraCrossing id="1" nodeId="0" roadNo="1"/></zebraCrossings></pedInfos></root>"#,
        ).expect("解析 n");
        model.remove_zebra_crossing(0).expect("删除最后一条斑马线");
        assert_eq!(model.doc().to_xml(), N_ZEBRA_REMOVE_LAST_SECTION_REMOVED, "场景 n");
        // o pedAreas 内还有未知子节点：删行后段保留。
        let mut model = NetworkEditModel::from_text(
            r#"<root><pedInfos><pedAreas><area id="1" length="10" x="0" y="0"/><foo bar="1"/></pedAreas></pedInfos></root>"#,
        ).expect("解析 o");
        model.remove_ped_area(0).expect("删除唯一行人区");
        assert_eq!(model.doc().to_xml(), O_PED_AREA_UNKNOWN_CHILD_KEEPS_SECTION, "场景 o");
        // p 混排子节点：更新第 2 条行人输入（同名行序号按直接子元素计）。
        let mut model = NetworkEditModel::from_text(MIXED).expect("解析 MIXED");
        model.update_ped_input(1, input(1, 4, 2, 8, 3)).expect("更新混排文档中的第 2 条行人输入");
        assert_eq!(model.doc().to_xml(), P_PED_INPUT_MIXED_UPDATE_SECOND, "场景 p");
        // q 混排子节点：删除第 2 条行人输入。
        let mut model = NetworkEditModel::from_text(MIXED).expect("解析 MIXED");
        model.remove_ped_input(1).expect("删除混排文档中的第 2 条行人输入");
        assert_eq!(model.doc().to_xml(), Q_PED_INPUT_MIXED_REMOVE_SECOND, "场景 q");
        // r 空路网新增行人区：新建 pedInfos/pedAreas。
        let mut model = NetworkEditModel::from_text(BARE).expect("解析 BARE");
        model.add_ped_area(area(1, 10.0, 0.0, 0.0)).expect("新建行人区");
        assert_eq!(model.doc().to_xml(), R_PED_AREA_ADD_FRESH_PEDINFOS, "场景 r");
    }

    /// 引用保护（首个证伪场景）：仍被 `pedInputs` 引用的行人区不可删；拒绝时文档/视图/dirty 全不变。
    ///
    /// 同时覆盖：索引越界先于引用检查、已脏模型上拒绝不恢复 dirty、改绑/删引用后可删、保存重读一致。
    #[test]
    fn ped_area_removal_guard_blocks_referenced_area_without_side_effects() {
        let xml = r#"<root><pedInfos><pedAreas><area id="1" length="10" x="0" y="0"/><area id="2" length="20" x="5" y="5"/><area id="3" length="30" x="1" y="1"/></pedAreas><pedInputs><pedInput areaId="1" startTime="0" endTime="5" volume="1"/><pedInput areaId="1" nodeId="1" startTime="1" endTime="6" volume="2"/><pedInput areaId="2" startTime="0" endTime="5" volume="1"/></pedInputs></pedInfos></root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析夹具");
        let before_doc = model.doc().to_xml();
        let before_areas = model.ped_areas().to_vec();
        let before_inputs = model.ped_inputs().to_vec();

        // 索引越界先于引用检查。
        assert_eq!(model.remove_ped_area(9).unwrap_err(), "行人区索引越界: 9");
        // 被 2 条行人输入引用 ⇒ 拒绝；文档、视图、dirty 均不变。
        assert_eq!(
            model.remove_ped_area(0).unwrap_err(),
            "行人区 1 仍被 2 条行人输入引用，先删除/改绑行人输入"
        );
        assert_eq!(model.doc().to_xml(), before_doc, "拒绝时文档必须不变");
        assert_eq!(model.ped_areas(), before_areas.as_slice(), "拒绝时行人区视图必须不变");
        assert_eq!(model.ped_inputs(), before_inputs.as_slice(), "拒绝时行人输入视图必须不变");
        assert!(!model.dirty(), "拒绝时不得置脏");

        // 已脏模型上拒绝：dirty 保持 true，文档停在上一次成功修改后的状态。
        model
            .update_ped_area(2, PedAreaEdit { id: 3, length: 31.0, x: 1.0, y: 1.0 })
            .expect("更新未被引用的区");
        let dirty_doc = model.doc().to_xml();
        assert_eq!(
            model.remove_ped_area(0).unwrap_err(),
            "行人区 1 仍被 2 条行人输入引用，先删除/改绑行人输入"
        );
        assert_eq!(model.doc().to_xml(), dirty_doc);
        assert!(model.dirty(), "拒绝不得清掉既有 dirty");

        // 未被引用的区可删。
        model.remove_ped_area(2).expect("删除未被引用的行人区");
        assert_eq!(model.ped_areas().iter().map(|a| a.id).collect::<Vec<_>>(), [1, 2]);
        // 改绑一条输入到 2、删掉另一条后，id 1 方可删。
        model
            .update_ped_input(
                0,
                PedInputEdit { area_id: 2, node_id: 0, start_time: 0, end_time: 5, volume: 1 },
            )
            .expect("改绑行人输入");
        assert_eq!(
            model.remove_ped_area(0).unwrap_err(),
            "行人区 1 仍被 1 条行人输入引用，先删除/改绑行人输入"
        );
        model.remove_ped_input(1).expect("删除最后一条引用 id 1 的行人输入");
        model.remove_ped_area(0).expect("引用解除后可删");
        assert_eq!(model.ped_areas().iter().map(|a| a.id).collect::<Vec<_>>(), [2]);
        let saved = model.doc().to_xml();
        let reread = NetworkEditModel::from_text(&saved).expect("保存产物可重读");
        assert_eq!(reread.ped_areas(), model.ped_areas());
        assert_eq!(reread.ped_inputs(), model.ped_inputs());
    }

    /// 嵌套段逐层清理 + 未知子节点保留（未知子节点存在就不删该层段）。
    #[test]
    fn nested_sections_keep_unknown_children_and_cleanup_layer_by_layer() {
        // 内层有未知子节点：删行后 <pedAreas> 保留。
        let mut model = NetworkEditModel::from_text(
            r#"<root><pedInfos><pedAreas><area id="1" length="10" x="0" y="0"/><foo bar="1"/></pedAreas></pedInfos></root>"#,
        )
        .expect("解析");
        model.remove_ped_area(0).expect("删除唯一行人区");
        assert!(model.ped_areas().is_empty());
        let xml = model.doc().to_xml();
        assert!(xml.contains("<pedAreas>") && xml.contains("<foo bar=\"1\"/>"), "{xml}");
        assert!(NetworkEditModel::from_text(&xml).expect("重读").ped_areas().is_empty());

        // 外层有未知兄弟：内层空后被移除，外层保留。
        let mut model = NetworkEditModel::from_text(
            r#"<root><pedInfos><pedAreas><area id="1" length="10" x="0" y="0"/></pedAreas><extra/></pedInfos></root>"#,
        )
        .expect("解析");
        model.remove_ped_area(0).expect("删除唯一行人区");
        let xml = model.doc().to_xml();
        assert!(
            !xml.contains("pedAreas") && xml.contains("<pedInfos>") && xml.contains("<extra/>"),
            "{xml}"
        );

        // pedInputs 内未知子节点保留。
        let mut model = NetworkEditModel::from_text(
            r#"<root><pedInfos><pedInputs><pedInput areaId="1" startTime="0" endTime="5" volume="1"/><keep/></pedInputs></pedInfos></root>"#,
        )
        .expect("解析");
        model.remove_ped_input(0).expect("删除唯一行人输入");
        let xml = model.doc().to_xml();
        assert!(
            xml.contains("<pedInputs>") && xml.contains("<keep/>") && !xml.contains("<pedInput "),
            "{xml}"
        );

        // zebraCrossings 内无未知子节点且外层空：两层都移除。
        let mut model = NetworkEditModel::from_text(
            r#"<root><routes/><pedInfos><zebraCrossings><zebraCrossing id="1" nodeId="0" roadNo="1"/></zebraCrossings></pedInfos></root>"#,
        )
        .expect("解析");
        model.remove_zebra_crossing(0).expect("删除唯一斑马线");
        let xml = model.doc().to_xml();
        assert!(!xml.contains("zebraCrossings") && !xml.contains("pedInfos"), "{xml}");

        // 新增总是写到内层末尾（未知子节点之后）。
        let mut model = NetworkEditModel::from_text(
            r#"<root><pedInfos><pedAreas><foo/></pedAreas></pedInfos></root>"#,
        )
        .expect("解析");
        model
            .add_ped_area(PedAreaEdit { id: 1, length: 10.0, x: 0.0, y: 0.0 })
            .expect("追加行人区");
        let xml = model.doc().to_xml();
        let foo = xml.find("<foo/>").expect("未知子节点保留");
        let area = xml.find("<area id=\"1\"").expect("新行已写入");
        assert!(foo < area, "新增行应写到内层末尾: {xml}");
    }

    /// 删除非首行：三族各删第 2 条（index 1），视图/文档/重读一致。
    #[test]
    fn nested_families_remove_non_first_row_updates_view_doc_and_reread() {
        let mut model = NetworkEditModel::from_text(
            r#"<root><pedInfos><pedAreas><area id="1" length="10" x="0" y="0"/><area id="2" length="20" x="5" y="5"/></pedAreas><pedInputs><pedInput areaId="1" startTime="0" endTime="5" volume="1"/><pedInput areaId="1" startTime="1" endTime="6" volume="2"/></pedInputs><zebraCrossings><zebraCrossing id="5" nodeId="7" roadNo="1"/><zebraCrossing id="6" nodeId="0" roadNo="1"/></zebraCrossings></pedInfos></root>"#,
        )
        .expect("解析");
        model.remove_ped_area(1).expect("删除第 2 条行人区");
        assert_eq!(model.ped_areas().iter().map(|a| a.id).collect::<Vec<_>>(), [1]);
        let xml = model.doc().to_xml();
        assert!(xml.contains("<area id=\"1\"") && !xml.contains("<area id=\"2\""), "{xml}");
        model.remove_ped_input(1).expect("删除第 2 条行人输入");
        assert_eq!(model.ped_inputs().len(), 1);
        assert_eq!(model.ped_inputs()[0].volume, 1);
        assert!(!model.doc().to_xml().contains("volume=\"2\""), "{}", model.doc().to_xml());
        model.remove_zebra_crossing(1).expect("删除第 2 条斑马线");
        assert_eq!(model.zebra_crossings().iter().map(|z| z.id).collect::<Vec<_>>(), [5]);
        assert!(!model.doc().to_xml().contains("<zebraCrossing id=\"6\""), "{}", model.doc().to_xml());
        let reread = NetworkEditModel::from_text(&model.doc().to_xml()).expect("重读");
        assert_eq!(reread.ped_areas(), model.ped_areas());
        assert_eq!(reread.ped_inputs(), model.ped_inputs());
        assert_eq!(reread.zebra_crossings(), model.zebra_crossings());
        assert_eq!(
            (model.ped_areas().len(), model.ped_inputs().len(), model.zebra_crossings().len()),
            (1, 1, 1)
        );
    }

    /// 同名行序号 ≠ 物理子位置：混入注释/CDATA/其他标签/嵌套同名标签时，index 仍按同名直接子元素计。
    #[test]
    fn nested_families_index_same_name_ordinal_not_physical_position() {
        let xml = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><pedInfos><pedAreas><!--c--><x><area id="9"/></x><!--k--><area id="1" length="10" x="0" y="0"/><![CDATA[z]]><area id="2" length="20" x="5" y="5"/><tail/></pedAreas><alien/><pedInputs><x><pedInput areaId="9"/></x><pedInput areaId="1" startTime="0" endTime="5" volume="1"/><pedInput areaId="1" startTime="1" endTime="6" volume="2"/></pedInputs><zebraCrossings><x><zebraCrossing id="9"/></x><zebraCrossing id="5" nodeId="7" roadNo="1"/><zebraCrossing id="6"/></zebraCrossings></pedInfos></root>"#;
        let mut model = NetworkEditModel::from_text(xml).expect("解析混排夹具");
        assert_eq!(model.ped_areas().iter().map(|a| a.id).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(model.ped_inputs().len(), 2);
        assert_eq!(model.zebra_crossings().iter().map(|z| z.id).collect::<Vec<_>>(), [5, 6]);

        // 更新 index 1 命中第 2 个直接子 <area>（id=2），嵌套的 <area id="9"/> 不被计入也不被改写。
        model
            .update_ped_area(1, PedAreaEdit { id: 2, length: 22.0, x: 1.0, y: 2.0 })
            .expect("更新第 2 条行人区");
        let updated = model.doc().to_xml();
        assert!(updated.contains("<area id=\"2\" length=\"22\" x=\"1\" y=\"2\"></area>"), "{updated}");
        assert!(updated.contains("<area id=\"1\" length=\"10\" x=\"0\" y=\"0\"></area>"), "{updated}");
        assert!(updated.contains("<x><area id=\"9\"></area></x>"), "嵌套同名标签不得被改写/计入: {updated}");

        // 更新 index 1 命中第 2 个直接子 <pedInput>（属性按声明顺序追加 nodeId 到末尾）。
        model
            .update_ped_input(
                1,
                PedInputEdit { area_id: 1, node_id: 4, start_time: 2, end_time: 8, volume: 3 },
            )
            .expect("更新第 2 条行人输入");
        assert!(
            model
                .doc()
                .to_xml()
                .contains("<pedInput areaId=\"1\" startTime=\"2\" endTime=\"8\" volume=\"3\" nodeId=\"4\"/>"),
            "{}",
            model.doc().to_xml()
        );

        // 更新 index 1 命中第 2 个直接子 <zebraCrossing>（id=6，空属性元素按声明顺序写回）。
        model
            .update_zebra_crossing(
                1,
                ZebraCrossingEdit {
                    id: 6,
                    node_id: 3,
                    road_no: 1,
                    light_durations_upper: "U".into(),
                    light_durations_lower: String::new(),
                    light_color: String::new(),
                    connected_areas: String::new(),
                    area1_id: 1,
                    area2_id: 0,
                },
            )
            .expect("更新第 2 条斑马线");
        assert!(
            model
                .doc()
                .to_xml()
                .contains("<zebraCrossing id=\"6\" nodeId=\"3\" roadNo=\"1\" lightDurationsUpper=\"U\" area1Id=\"1\" area2Id=\"0\"/>"),
            "{}",
            model.doc().to_xml()
        );

        // 删除 index 1（第 2 个直接子 <pedInput>）：只剩首行，未知节点与嵌套同名标签全部保留。
        model.remove_ped_input(1).expect("删除第 2 条行人输入");
        assert_eq!(model.ped_inputs().len(), 1);
        let removed = model.doc().to_xml();
        assert!(removed.contains("<pedInput areaId=\"9\"/>") && removed.contains("<x>"), "{removed}");
        assert!(
            removed.contains("<!--c-->")
                && removed.contains("<!--k-->")
                && removed.contains("<![CDATA[z]]>")
                && removed.contains("<tail></tail>")
                && removed.contains("<alien/>"),
            "{removed}"
        );

        // 再删 index 0（唯一的直接子 <pedInput>）：嵌套的 <pedInput areaId="9"/> 仍在 ⇒ 内层不空 ⇒ 段保留。
        model.remove_ped_input(0).expect("删除最后一条直接子行人输入");
        assert!(model.ped_inputs().is_empty());
        let cleared = model.doc().to_xml();
        assert!(cleared.contains("<pedInput areaId=\"9\"/>"), "嵌套同名节点不得被删: {cleared}");
        assert!(cleared.contains("<pedInputs>"), "嵌套同名节点让内层不空 ⇒ 段保留: {cleared}");
        let reread = NetworkEditModel::from_text(&cleared).expect("重读");
        assert!(reread.ped_inputs().is_empty());
    }

    /// add 路径的上下文校验：`pedInputs` 读 `ped_areas`、`zebraCrossings` 读 `routes + ped_areas`；
    /// 失败时 doc/视图/dirty 全不变；首错顺序保持不变。
    #[test]
    fn nested_families_add_validation_uses_declared_context() {
        let fixture = r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0,0;100,0,0]"/></routes><pedInfos><pedAreas><area id="1" length="10" x="0" y="0"/></pedAreas><pedInputs/><zebraCrossings/></pedInfos></root>"#;
        let mut model = NetworkEditModel::from_text(fixture).expect("解析");
        let before = model.doc().to_xml();

        // pedInputs：areaId 引用检查首错先于 nodeId 范围检查。
        assert_eq!(
            model
                .add_ped_input(PedInputEdit {
                    area_id: 99,
                    node_id: -1,
                    start_time: 0,
                    end_time: 5,
                    volume: 1,
                })
                .unwrap_err(),
            "行人输入引用不存在的行人区: 99"
        );
        assert_eq!(
            model
                .add_ped_input(PedInputEdit {
                    area_id: 0,
                    node_id: 0,
                    start_time: 0,
                    end_time: 5,
                    volume: 1,
                })
                .unwrap_err(),
            "行人输入引用不存在的行人区: 0"
        );

        let bad_zebra = |id: i32,
                         node_id: i32,
                         road_no: i32,
                         upper: &str,
                         connected: &str,
                         a1: i32,
                         a2: i32| ZebraCrossingEdit {
            id,
            node_id,
            road_no,
            light_durations_upper: upper.into(),
            light_durations_lower: String::new(),
            light_color: String::new(),
            connected_areas: connected.into(),
            area1_id: a1,
            area2_id: a2,
        };
        // 首错顺序：四个文本的 XML 检查 → id → 路段 → area1/area2 → connectedAreas。
        assert_eq!(
            model
                .add_zebra_crossing(bad_zebra(0, -1, 99, "\u{1}", "1,x", 99, 99))
                .unwrap_err(),
            "斑马线上行灯时长 含非法 XML 控制字符 U+0001"
        );
        assert_eq!(
            model.add_zebra_crossing(bad_zebra(0, 7, 1, "", "", 0, 0)).unwrap_err(),
            "斑马线 id 必须为正整数: 0"
        );
        assert_eq!(
            model.add_zebra_crossing(bad_zebra(5, 7, 99, "", "", 0, 0)).unwrap_err(),
            "斑马线引用不存在的路段: 99"
        );
        assert_eq!(
            model.add_zebra_crossing(bad_zebra(5, 7, 1, "", "", 99, 0)).unwrap_err(),
            "斑马线 area1Id 引用不存在的行人区: 99"
        );
        assert_eq!(
            model.add_zebra_crossing(bad_zebra(5, 7, 1, "", "", 1, 99)).unwrap_err(),
            "斑马线 area2Id 引用不存在的行人区: 99"
        );
        assert_eq!(
            model.add_zebra_crossing(bad_zebra(5, 7, 1, "", "1,x", 1, 0)).unwrap_err(),
            "斑马线 connectedAreas 不是整数列表: \"1,x\""
        );
        assert_eq!(
            model.add_zebra_crossing(bad_zebra(5, 7, 1, "", "1,99", 1, 0)).unwrap_err(),
            "斑马线 connectedAreas 引用不存在的行人区: 99"
        );

        assert_eq!(model.doc().to_xml(), before, "全部失败后文档必须不变");
        assert!(model.ped_inputs().is_empty() && model.zebra_crossings().is_empty());
        assert!(!model.dirty());

        // 上下文正路：引用存在的行人区与路段通过。
        model
            .add_ped_input(PedInputEdit {
                area_id: 1,
                node_id: 0,
                start_time: 0,
                end_time: 5,
                volume: 1,
            })
            .expect("合法行人输入");
        model.add_zebra_crossing(bad_zebra(5, 7, 1, "", " 1 ", 1, 0)).expect("合法斑马线");
        assert!(model.dirty());
        assert_eq!(model.ped_inputs().len(), 1);
        assert_eq!(model.zebra_crossings().len(), 1);
        let reread = NetworkEditModel::from_text(&model.doc().to_xml()).expect("重读");
        assert_eq!(reread.ped_inputs(), model.ped_inputs());
        // add 写盘时文本属性已 trim（` 1 ` → `1`），重读所得为 trim 后的值。
        assert_eq!(reread.zebra_crossings().len(), 1);
        assert_eq!(reread.zebra_crossings()[0].id, 5);
        assert_eq!(reread.zebra_crossings()[0].connected_areas, "1");
    }

    fn topology_xml() -> String {
        SAMPLE
            .replace(
                r#"roadNo="1" capacity="1000""#,
                r#"roadNo="1" upNodeId="10" downNodeId="20" capacity="1000""#,
            )
            .replace(
                r#"roadNo="2" capacity="800""#,
                r#"roadNo="2" upNodeId="20" downNodeId="0" capacity="800""#,
            )
            .replace(
                "</lanes>",
                r#"<lane roadsegId="2" laneNo="1" speed="30.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="1" changeRight="1" nodeId="20"/></lanes>"#,
            )
            .replace(
                "</root>",
                r#"  <nodes>
    <node num="10" x="0" y="0" z="3"/>
    <node num="20" x="100" y="0" z="5"/>
  </nodes>
  <connectors>
    <connector nodeId="20" fromEdge="1" fromLane="1" toEdge="2" toLane="1" length="1.0" speed="30.0" linkIndex="1" shape="[0,0][0,0][0,0][0,0]"/>
    <connector nodeId="20" fromEdge="2" fromLane="1" toEdge="2" toLane="1" length="1.0" speed="30.0" linkIndex="2" shape="[0,0][0,0][0,0][0,0]"/>
  </connectors>
  <rdConnectors>
    <rdConnector nodeId="20" fromEdge="1" fromLane="1" toEdge="2" toLane="1" length="1.0" speed="30.0" linkIndex="1" shape="[0,0][0,0][0,0][0,0]"/>
  </rdConnectors>
  <rampConnectors>
    <rampConnector nodeId="20" fromEdge="1" fromLane="1" toEdge="2" toLane="1" length="1.0" speed="30.0" linkIndex="1" shape="[0,0][0,0][0,0][0,0]"/>
  </rampConnectors>
  <carRoutes>
    <carRoute carRouteNo="1" crName="p1" roadNo="1" location="0" carClass="" allCarType="false" nodeId="10">
      <staticCarRoutes staticCarRouteNo="1" scrName="s1" carRouteNo="1" desRoadNo="2" location="0" volume="100" nodeId="20"/>
    </carRoute>
    <carRoute carRouteNo="2" crName="p2" roadNo="2" location="0" carClass="" allCarType="false" nodeId="20">
      <staticCarRoutes staticCarRouteNo="1" scrName="s2" carRouteNo="2" desRoadNo="1" location="0" volume="100" nodeId="10"/>
    </carRoute>
  </carRoutes>
  <carInputs>
    <carInput startTime="0" endTime="100" roadNo="1" cino="1" ciName="ci" volume="1" nodeId="10" bigCarRatio="0%" midCarRatio="0%" smallCarRatio="100%"/>
  </carInputs>
  <transects>
    <transect roadNo="1" transectNo="1" transectName="t" location="10" coordinates="0,0" sectionIndex="1"/>
  </transects>
  <dataCapturePoints>
    <capturePoint dcNo="1" dcName="dc" location="10" nodeId="10" roadNo="1" laneNo="1"/>
  </dataCapturePoints>
  <trunkLine trunkNo="1" trunkName="干线" minEdgeId="1" maxEdgeId="2" minEdgeClo="0" maxEdgeClo="0"/>
</root>"#,
            )
    }

    fn create_input(road_no: i32) -> RouteCreateInput {
        RouteCreateInput {
            road_no,
            capacity: 0,
            name: "新路".into(),
            desp: "d".into(),
            road_level: "一级".into(),
            type_id: 7,
            up_node_id: 0,
            down_node_id: 0,
            lane_num: 2,
            lane_widths: Vec::new(),
            lane_speed: 30.0,
            geom: vec![
                RoutePoint { x: 200.0, y: 0.0, z: 0.0 },
                RoutePoint { x: 250.0, y: 0.0, z: 0.0 },
            ],
        }
    }

    #[test]
    fn add_route_recomputes_width_and_writes_lanes() {
        let mut model = model();
        assert_eq!(model.next_route_no(), 3);
        let mut input = create_input(3);
        input.up_node_id = 10;
        input.down_node_id = 7;
        let report = model.add_route(input).expect("新增路段");
        assert!(model.dirty());
        assert!(report.warnings.is_empty());
        let route = model.routes().iter().find(|route| route.road_no == 3).unwrap();
        assert_eq!(route.width, 7.0);
        assert_eq!(route.length, 50.0);
        assert_eq!(route.lane_num, 2);
        assert_eq!(route.type_id, 7);
        let route_el = model.doc().section("routes").unwrap().child("route").unwrap();
        assert_eq!(route_el.attr("roadNo"), Some("1"));
        let new_route = model.doc().section("routes").unwrap().find_all("route").into_iter().find(|e| e.attr("roadNo") == Some("3")).unwrap();
        assert_eq!(new_route.attr("type"), Some("1"));
        assert_eq!(new_route.attr("typeId"), Some("7"));
        let lanes: Vec<_> = model.lanes().iter().filter(|lane| lane.road_no == 3).collect();
        assert_eq!(lanes.len(), 2);
        assert_eq!(lanes[0].width, 3.5);
        assert_eq!(lanes[0].node_id, 7);
        let lane_el = model.doc().section("lanes").unwrap().find_all("lane").into_iter().find(|e| e.attr("roadsegId") == Some("3")).unwrap();
        assert_eq!(lane_el.attr("direction"), Some("2"));
        assert_eq!(lane_el.attr("adjacentNodeId"), Some("10"));
        assert_eq!(lane_el.attr("nodeId"), Some("7"));
        assert_eq!(lane_el.attr("laFunction"), Some("直行"));
        let reread = NetworkEditModel::from_text(&model.doc().to_xml()).expect("重读");
        assert_eq!(reread.routes().iter().find(|r| r.road_no == 3).unwrap().width, 7.0);
    }

    #[test]
    fn add_route_is_atomic_and_validates_inputs() {
        let mut model = model();
        let before = model.doc().clone();
        let mut bad = create_input(3);
        bad.road_no = 1;
        assert!(model.add_route(bad).is_err());
        let mut bad = create_input(3);
        bad.lane_num = 0;
        assert!(model.add_route(bad).is_err());
        let mut bad = create_input(3);
        bad.lane_widths = vec![3.5];
        assert!(model.add_route(bad).is_err());
        let mut bad = create_input(3);
        bad.geom = vec![RoutePoint { x: 0.0, y: 0.0, z: 0.0 }];
        assert!(model.add_route(bad).is_err());
        let mut bad = create_input(3);
        bad.name = "\u{1}".into();
        assert!(model.add_route(bad).is_err());
        let mut bad = create_input(3);
        bad.lane_speed = 0.0;
        assert!(model.add_route(bad).is_err());
        let mut bad = create_input(3);
        bad.lane_num = MAX_NEW_ROUTE_LANES + 1;
        assert!(model.add_route(bad).is_err());
        assert_eq!(model.doc(), &before);
        assert!(!model.dirty());
        let mut custom = create_input(3);
        custom.lane_widths = vec![4.0, 5.0];
        model.add_route(custom).expect("自定义宽度");
        assert_eq!(model.routes().iter().find(|r| r.road_no == 3).unwrap().width, 9.0);
    }

    #[test]
    fn add_route_saves_and_validates_on_highm_fixture() {
        let input = include_str!("network_edit/testdata/highm_decoded.xml");
        let mut model = NetworkEditModel::from_text(input).expect("解析 highm");
        let report = model.add_route(create_input(6)).expect("新增路段");
        assert!(report.warnings.iter().any(|w| w.contains("trunkLine")));
        let dir = std::env::temp_dir().join(format!("liikesim_t1047_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("临时目录");
        let out = dir.join("added.xml");
        let _ = std::fs::remove_file(&out);
        model.save_and_validate(&out).expect("保存并通过 load_network");
        let loaded = NetworkEditModel::from_file(&out).expect("重读");
        assert_eq!(loaded.routes().iter().find(|r| r.road_no == 6).unwrap().width, 7.0);
        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_dir(&dir);
    }

    /// 引用面清单与表族声明必须同集合（tag + section + outer 三元组）。
    ///
    /// 按 `declare_table_family!` 调用切块解析（不依赖换行/缩进，单行声明也认），
    /// 逐项比对 `ROUTE_REF_SURFACES` 的 section/outer——只比 tag 抓不到 section 拼错
    /// 或 `outer` 漏写（那会让级联删除成空操作）。`staticCarRoutes` 由 `carRoute`
    /// 一族成对处理，故在表侧不出行、在声明侧登记为豁免。
    #[test]
    fn route_reference_surfaces_cover_every_route_ctx_family() {
        fn field_quoted<'a>(chunk: &'a str, field: &str) -> Option<&'a str> {
            let start = chunk.find(field)? + field.len();
            let rest = chunk[start..].trim_start();
            let rest = rest.strip_prefix('"')?;
            Some(&rest[..rest.find('"')?])
        }
        let source = include_str!("network_edit/table_family.rs");
        let mut declared: Vec<(String, Option<String>, Option<String>)> = Vec::new();
        for chunk in source.split("declare_table_family!").skip(1) {
            let Some(tag) = field_quoted(chunk, "tag:") else { continue };
            let Some(ctx_at) = chunk.find("ctx:") else { continue };
            let ctx_rest = &chunk[ctx_at + 4..];
            let Some(open) = ctx_rest.find('[') else { continue };
            let Some(close) = ctx_rest[open..].find(']').map(|i| i + open) else { continue };
            let ctx = &ctx_rest[open + 1..close];
            if !ctx.split(',').any(|item| item.trim() == "routes") {
                continue;
            }
            let (section, outer) = if let Some(section) = field_quoted(chunk, "section_last_valid(") {
                (Some(section.to_string()), None)
            } else if let Some(section) = field_quoted(chunk, "section(") {
                let after = &chunk[chunk.find("section(").unwrap()..];
                let outer = after
                    .find(" under ")
                    .and_then(|i| field_quoted(&after[i..], " under "))
                    .map(str::to_string);
                (Some(section.to_string()), outer)
            } else {
                (None, None)
            };
            declared.push((tag.to_string(), section, outer));
        }
        let mut surfaces: Vec<(String, Option<String>, Option<String>)> = ROUTE_REF_SURFACES
            .iter()
            .filter(|surface| surface.kind != RouteRefKind::Connector)
            .map(|surface| {
                (
                    surface.tag.to_string(),
                    Some(surface.section.to_string()),
                    surface.outer.map(str::to_string),
                )
            })
            .collect();
        // `staticCarRoutes`：声明侧有、表侧由 `carRoute` 成对覆盖。
        let mut declared_tags: Vec<String> =
            declared.iter().map(|(tag, _, _)| tag.clone()).collect();
        declared_tags.retain(|tag| tag != "staticCarRoutes");
        declared_tags.sort();
        let mut surface_tags: Vec<String> =
            surfaces.iter().map(|(tag, _, _)| tag.clone()).collect();
        surface_tags.sort();
        assert_eq!(surface_tags, declared_tags, "ROUTE_REF_SURFACES 与 ctx: [routes] 家族不同集合");

        // 三元组逐项一致（section/outer 写错会让拒绝报告与级联删除落空）。
        surfaces.sort();
        declared.sort();
        for surface in &surfaces {
            let Some(declaration) = declared.iter().find(|(tag, _, _)| tag == &surface.0) else {
                panic!("{} 在表族声明里找不到", surface.0);
            };
            assert_eq!(surface, declaration, "{} 的 section/outer 与表族声明不一致", surface.0);
        }
    }

    #[test]
    fn remove_route_blocks_and_cascades_documented_surfaces() {
        let mut model = NetworkEditModel::from_text(&topology_xml()).expect("解析拓扑夹具");
        let before = model.doc().clone();
        let err = model.remove_route(1, DeletePolicy::BlockOnDependents).unwrap_err();
        assert!(err.contains("connector") && err.contains("carRoute"), "{err}");
        assert_eq!(model.doc(), &before);
        assert!(!model.dirty());

        let report = model.remove_route(1, DeletePolicy::Cascade).expect("级联删除");
        assert!(model.dirty());
        assert!(report.warnings.iter().any(|w| w.contains("trunkLine")));
        assert!(!model.routes().iter().any(|r| r.road_no == 1));
        assert!(model.routes().iter().any(|r| r.road_no == 2));
        assert!(!model.lanes().iter().any(|l| l.road_no == 1));
        assert_eq!(model.connectors().len(), 1, "只保留不引用路段 1 的连接器");
        assert_eq!(model.connectors()[0].link_index, 1, "级联后同节点 linkIndex 重排");
        assert!(report.cascaded.iter().any(|line| line == "staticCarRoutes: 1"));
        assert!(model.car_routes().iter().all(|r| r.car_route_no != 1));
        assert_eq!(model.car_routes().len(), 1);
        assert!(model.static_car_routes(0).expect("幸存父路径").is_empty(), "幸存父路径的静态子项应被级联删除");
        assert!(model.car_inputs().is_empty());
        assert!(model.nmv_inputs().is_empty());
        assert!(model.transects().is_empty());
        assert!(model.capture_points().is_empty());
        assert!(model.doc().section("rdConnectors").is_none());
        assert!(model.doc().section("rampConnectors").is_none());
        assert!(model.doc().section("unknownSection").is_some());
        let reread = NetworkEditModel::from_text(&model.doc().to_xml()).expect("重读");
        assert_eq!(reread.routes().len(), 1);
        assert!(reread.car_routes().is_empty() || reread.car_routes()[0].car_route_no == 2);
    }

    #[test]
    fn remove_route_keeps_hard_references_blocked_under_cascade() {
        let snippets = [
            ("rsu", r#"<rsus><rsu rsuNo="1" rsuName="RSU_1" location="[0,0]" radius="10" roadNo="1" status="true"/></rsus>"#),
            ("queueCounter", r#"<queueCounters><queueCounter id="1" roadNo="1" qcNo="1" qcName="q" location="0" nodeId="1"/></queueCounters>"#),
            ("expectedSpeed", r#"<expectedSpeeds><expectedSpeed id="1" startTime="0" endTime="10" roadNo="1" laneNo="1" esNo="1" esName="e" location="0" esDistribution1="" esDistribution2="" esDistribution3="" esDistribution4="" esDistribution5="" esDistribution6="" nodeId="1"/></expectedSpeeds>"#),
            ("zebraCrossing", r#"<pedInfos><zebraCrossings><zebraCrossing id="1" nodeId="1" roadNo="1" lightDurationsUpper="" lightDurationsLower="" lightColor="" connectedAreas="" area1Id="0" area2Id="0"/></zebraCrossings></pedInfos>"#),
        ];
        for (label, snippet) in snippets {
            let xml = SAMPLE.replace("</root>", &format!("{snippet}</root>"));
            let mut model = NetworkEditModel::from_text(&xml).expect("解析硬引用夹具");
            let before = model.doc().clone();
            let err = model.remove_route(1, DeletePolicy::Cascade).unwrap_err();
            assert!(err.contains(label), "{label}: {err}");
            assert_eq!(model.doc(), &before, "{label} 失败后文档不变");
            assert!(!model.dirty());
        }
    }

    #[test]
    fn remove_route_without_references_removes_route_and_lanes() {
        let mut model = model();
        model.remove_route(2, DeletePolicy::BlockOnDependents).expect("无引用删除");
        assert!(!model.routes().iter().any(|r| r.road_no == 2));
        assert!(model.routes().iter().any(|r| r.road_no == 1));
        assert!(model.dirty());
        assert!(model.remove_route(99, DeletePolicy::BlockOnDependents).is_err());
    }

    #[test]
    fn remove_route_cascade_saves_and_validates_on_highm_fixture() {
        let input = include_str!("network_edit/testdata/highm_decoded.xml");
        let mut model = NetworkEditModel::from_text(input).expect("解析 highm");
        let report = model.remove_route(5, DeletePolicy::Cascade).expect("级联删除路段 5");
        assert!(report.cascaded.iter().any(|line| line.starts_with("carRoute:")));
        assert!(model.routes().iter().all(|route| route.road_no != 5));
        let dir = std::env::temp_dir().join(format!("liikesim_t1047_del_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("临时目录");
        let out = dir.join("removed.xml");
        let _ = std::fs::remove_file(&out);
        model.save_and_validate(&out).expect("删除后保存并通过 load_network");
        let loaded = NetworkEditModel::from_file(&out).expect("重读");
        assert!(loaded.routes().iter().all(|route| route.road_no != 5));
        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn route_and_lane_extra_fields_update_atomically() {
        let mut model = model();
        model
            .update_route(
                1,
                RouteUpdate {
                    type_id: Some(7),
                    up_node_id: Some(3),
                    down_node_id: Some(4),
                    ..Default::default()
                },
            )
            .expect("更新路段 typeId/节点");
        model
            .update_lane(
                1,
                1,
                LaneUpdate {
                    direction: Some("left".into()),
                    la_function: Some("直行".into()),
                    ..Default::default()
                },
            )
            .expect("更新车道 direction/laFunction");
        let route = model.routes().iter().find(|r| r.road_no == 1).unwrap();
        assert_eq!((route.type_id, route.up_node_id, route.down_node_id), (7, 3, 4));
        let lane = model.lanes().iter().find(|l| l.road_no == 1 && l.lane_no == 1).unwrap();
        assert_eq!((lane.direction.as_str(), lane.la_function.as_str()), ("left", "直行"));
        let route_el = model.doc().section("routes").unwrap().child("route").unwrap();
        assert_eq!(route_el.attr("typeId"), Some("7"));
        assert_eq!(route_el.attr("upNodeId"), Some("3"));
        assert_eq!(route_el.attr("downNodeId"), Some("4"));
        let lane_el = model.doc().section("lanes").unwrap().child("lane").unwrap();
        assert_eq!(lane_el.attr("direction"), Some("left"));
        assert_eq!(lane_el.attr("laFunction"), Some("直行"));
        let reread = NetworkEditModel::from_text(&model.doc().to_xml()).expect("重读");
        assert_eq!(reread.routes()[0].type_id, 7);
        assert_eq!(reread.lanes()[0].direction, "left");
        let before = model.doc().clone();
        assert!(model.update_route(1, RouteUpdate { up_node_id: Some(-1), ..Default::default() }).is_err());
        assert!(model.update_lane(1, 1, LaneUpdate { direction: Some("\u{1}".into()), ..Default::default() }).is_err());
        assert_eq!(model.doc(), &before);
    }

    #[test]
    fn move_node_linked_updates_endpoints_and_rejects_degenerate() {
        let mut model = NetworkEditModel::from_text(&topology_xml()).expect("解析拓扑夹具");
        model.move_node_linked(20, 5.0, -2.0).expect("联动");
        assert!(model.dirty());
        let node20 = model.nodes().iter().find(|n| n.num == 20).unwrap();
        assert_eq!((node20.x, node20.y, node20.z), (105.0, -2.0, 5.0));
        let route1 = model.routes().iter().find(|r| r.road_no == 1).unwrap();
        assert_eq!((route1.geom[1].x, route1.geom[1].y, route1.geom[1].z), (105.0, -2.0, 0.0));
        let route2 = model.routes().iter().find(|r| r.road_no == 2).unwrap();
        assert_eq!((route2.geom[0].x, route2.geom[0].y), (105.0, -2.0));
        assert!((route1.length - ((105.0_f64).powi(2) + 2.0_f64.powi(2)).sqrt()).abs() < 1e-9);
        let expected_route2 = ((180.0_f64 - 105.0).powi(2) + 2.0_f64.powi(2)).sqrt();
        assert!((route2.length - expected_route2).abs() < 1e-9, "route2 length 应重算");
        let before = model.doc().clone();
        assert!(model.move_node_linked(0, 1.0, 1.0).is_err());
        assert!(model.move_node_linked(999, 1.0, 1.0).is_err());
        assert!(model.move_node_linked(20, f64::NAN, 0.0).is_err());
        assert_eq!(model.doc(), &before);

        let mut generated = NetworkEditModel::from_text(&topology_xml()).expect("生成夹具");
        generated
            .remove_connector(ConnectorKey {
                node_id: 20,
                from_edge: 1,
                from_lane: 1,
                to_edge: 2,
                to_lane: 1,
            })
            .expect("删除既有连接器");
        assert_eq!(generated.generate_node_connectors(20).expect("批量生成"), 2);
        assert!(generated.connectors().iter().any(|conn| {
            conn.node_id == 20
                && conn.from_edge == 1
                && conn.to_edge == 2
                && conn.from_lane == 1
                && conn.to_lane == 1
        }));
        assert_eq!(generated.generate_node_connectors(20).expect("幂等"), 0);
        let before = generated.doc().clone();
        assert!(generated.generate_node_connectors(999).is_err());
        assert!(generated.generate_node_connectors(0).is_err());
        assert_eq!(generated.doc(), &before);

        let bad_xml = topology_xml().replace("geom=\"[100,0,0;180,0,0]\"", "geom=\"[100,0,0]\"");
        let mut bad = NetworkEditModel::from_text(&bad_xml).expect("解析退化夹具");
        let bad_before = bad.doc().clone();
        assert!(bad.move_node_linked(20, 1.0, 0.0).is_err());
        assert_eq!(bad.doc(), &bad_before);
        assert!(!bad.dirty());
    }
}
