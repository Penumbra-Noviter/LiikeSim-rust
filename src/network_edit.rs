//! G4 路网编辑 DTO：从 [`NetworkDoc`] 读取可编辑的路段/车道/NMV 输入标量字段，
//! 校验后只修改目标 XML 元素的属性，再经 [`NetworkEditModel::save_to`] 原子写回。
//!
//! 设计边界：
//! - 不重建整份 XML，未知元素/属性/顺序/注释/文本/CDATA 全部保留（见 `network_doc`）；
//! - 标量字段 + 路段折线几何（`route.geom`，写回时同步 `length`）；`laneNum` 外侧增减与
//!   路宽同步在本层；节点元数据与连接器拓扑重建留给后续工单；
//! - NMV 输入仅编辑 `<nonMotorizedVehicles><nonMotorizedVehInput .../>`，不绑定仿真运行时。

use std::path::Path;

use crate::connector_geom;
use crate::network::load_network;
use crate::network_doc::{NetworkDoc, XmlElement, XmlNode};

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
}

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
}

/// 节点可编辑视图：只暴露 `<node x/y/z>` 三个坐标属性。
///
/// 语义边界（预研 §2，勿越界）：原版 `<node x/y/z>` 只是元数据——画布徽标位置取关联路段
/// 端点平均，仿真只消费 `num/tl/type`。本视图只提供 XML 坐标编辑，**不**联动路段端点几何、
/// 不重算 connector shape/length。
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

/// 路网编辑会话：DOM + 可编辑 DTO + 脏标记。
#[derive(Debug, Clone)]
pub struct NetworkEditModel {
    doc: NetworkDoc,
    routes: Vec<RouteEdit>,
    lanes: Vec<LaneEdit>,
    nodes: Vec<NodeEdit>,
    connectors: Vec<ConnectorEdit>,
    nmv_inputs: Vec<NmvInputEdit>,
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
        let routes = read_routes(&doc)?;
        let lanes = read_lanes(&doc)?;
        let nodes = read_nodes(&doc)?;
        let connectors = read_connectors(&doc)?;
        let nmv_inputs = read_nmv_inputs(&doc)?;
        Ok(Self {
            doc,
            routes,
            lanes,
            nodes,
            connectors,
            nmv_inputs,
            dirty: false,
        })
    }

    /// 底层只读文档（测试/序列化用）。
    pub fn doc(&self) -> &NetworkDoc {
        &self.doc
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
        self.dirty = true;
        Ok(())
    }

    /// 更新一条车道的标量字段；失败时文档与视图均不变。
    pub fn update_lane(
        &mut self,
        road_no: i32,
        lane_no: i32,
        update: LaneUpdate,
    ) -> Result<(), String> {
        if let Some(speed) = update.speed {
            if !speed.is_finite() || speed < 0.0 {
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
        self.apply_lane_change(road_no, new_lane_num, mode)
    }

    fn apply_lane_change(
        &mut self,
        road_no: i32,
        new_lane_num: i32,
        mode: LaneChangeMode,
    ) -> Result<(), String> {
        if new_lane_num < 1 {
            return Err(format!("路段 {road_no} laneNum 必须 >= 1: {new_lane_num}"));
        }
        self.routes
            .iter()
            .position(|route| route.road_no == road_no)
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
        let removed: Vec<i32> = match mode {
            LaneChangeMode::OuterIncrease if new_lane_num > current => Vec::new(),
            LaneChangeMode::OuterDecrease if new_lane_num < current => {
                ((new_lane_num + 1)..=current).rev().collect()
            }
            _ => {
                return Err(format!(
                    "路段 {road_no} 外侧调整方向与目标车道数不匹配: {current} -> {new_lane_num}"
                ))
            }
        };
        if !removed.is_empty() {
            for (section, tag) in [
                ("connectors", "connector"),
                ("rdConnectors", "rdConnector"),
                ("rampConnectors", "rampConnector"),
            ] {
                if let Some(referenced) =
                    connector_referencing_lanes(&self.doc, section, tag, road_no, &removed)
                {
                    return Err(format!(
                        "路段 {road_no} 无法裁减：{tag} 仍引用车道 {referenced}"
                    ));
                }
            }
        }
        let mut doc = self.doc.clone();
        let (up_node, down_node, first_direction) = {
            let route_el = doc
                .section("routes")
                .and_then(|section| {
                    section.children.iter().find_map(|node| match node {
                        XmlNode::Element(element)
                            if element.name == "route"
                                && element.attr("roadNo") == Some(road_no.to_string().as_str()) =>
                        {
                            Some(element)
                        }
                        _ => None,
                    })
                })
                .ok_or_else(|| format!("文档中找不到 <route roadNo=\"{road_no}\">"))?;
            let up = route_el.attr("upNodeId").unwrap_or("0").to_string();
            let down = route_el.attr("downNodeId").unwrap_or("0").to_string();
            let direction = doc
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
            (up, down, direction)
        };
        let mut new_width: f64 = self
            .lanes
            .iter()
            .filter(|lane| lane.road_no == road_no && !removed.contains(&lane.lane_no))
            .map(|lane| lane.width)
            .sum();
        if mode == LaneChangeMode::OuterIncrease {
            new_width += 3.5 * (new_lane_num - current) as f64;
        }
        validate_positive_finite(new_width, &format!("路段 {road_no} 宽度和"))?;
        {
            let section = doc
                .section_mut("lanes")
                .ok_or_else(|| "文档中缺少 <lanes> 段".to_string())?;
            if !removed.is_empty() {
                section.children.retain(|node| match node {
                    XmlNode::Element(element)
                        if element.name == "lane"
                            && element.attr("roadsegId") == Some(road_no.to_string().as_str()) =>
                    {
                        !element
                            .attr("laneNo")
                            .and_then(|value| value.parse::<i32>().ok())
                            .is_some_and(|lane_no| removed.contains(&lane_no))
                    }
                    _ => true,
                });
            }
            if mode == LaneChangeMode::OuterIncrease {
                let last = section.children.iter().rposition(|node| {
                    matches!(node, XmlNode::Element(element) if element.name == "lane" && element.attr("roadsegId") == Some(road_no.to_string().as_str()))
                });
                let insertion = last.map(|index| index + 1).unwrap_or(section.children.len());
                for lane_no in (current + 1)..=new_lane_num {
                    let lane = new_lane_element(road_no, lane_no, &up_node, &down_node, &first_direction);
                    section.children.insert(
                        insertion + (lane_no - current - 1) as usize,
                        XmlNode::Element(lane),
                    );
                }
            }
        }
        let route_element = find_route_element_mut(&mut doc, road_no)
            .ok_or_else(|| format!("文档中找不到 <route roadNo=\"{road_no}\">"))?;
        route_element.set_attr("laneNum", new_lane_num.to_string());
        route_element.set_attr("width", new_width.to_string());
        let routes = read_routes(&doc)?;
        let lanes = read_lanes(&doc)?;
        self.doc = doc;
        self.routes = routes;
        self.lanes = lanes;
        self.dirty = true;
        Ok(())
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
        let removed_lanes: Vec<i32> = ((new_lane_num + 1)..=current).collect();
        for (section, tag) in [
            ("rdConnectors", "rdConnector"),
            ("rampConnectors", "rampConnector"),
        ] {
            if let Some(referenced) =
                connector_referencing_lanes(&self.doc, section, tag, road_no, &removed_lanes)
            {
                return Err(format!(
                    "路段 {road_no} 无法裁减：{tag} 仍引用车道 {referenced}"
                ));
            }
        }
        let doomed: Vec<ConnectorKey> = self
            .connectors
            .iter()
            .filter(|conn| {
                (conn.from_edge == road_no && removed_lanes.contains(&conn.from_lane))
                    || (conn.to_edge == road_no && removed_lanes.contains(&conn.to_lane))
            })
            .map(conn_key)
            .collect();
        let backup = (
            self.doc.clone(),
            self.routes.clone(),
            self.lanes.clone(),
            self.connectors.clone(),
            self.dirty,
        );
        for key in &doomed {
            if let Err(err) = self.remove_connector(*key) {
                self.restore_backup(backup);
                return Err(err);
            }
        }
        if let Err(err) = self.set_lane_num(road_no, new_lane_num) {
            self.restore_backup(backup);
            return Err(err);
        }
        Ok(doomed)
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
    /// 外侧两模式复用 [`Self::set_lane_num_dropping_connectors`]；内侧两模式走
    /// [`Self::apply_inner_change`]。返回值是被删除的连接器键（内侧增/外侧增为空）。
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
            LaneChangeMode::InnerIncrease | LaneChangeMode::InnerDecrease => {
                self.apply_inner_change(road_no, new_lane_num, mode)
            }
        }
    }

    /// 内侧调整：新车道插在 `laneNo = 1` 一侧 / 从 `laneNo = 1` 侧删，既有车道号整体平移。
    ///
    /// 原版语义（`RouteEditController` 的 `innerIncrease` / `innerDecrease` 分支）：
    /// - 增：`deata = new - old`，既有车道号 `+deata`，同路普通连接器的 `fromLane`/`toLane` 同步 `+deata`；
    /// - 减：`deata = old - new`，删除 `laneNo 1..=deata`，引用这些车道的普通连接器删除，
    ///   其余车道号 `-deata`，其余连接器车道号同步 `-deata`。
    ///
    /// 本实现的两处明确偏离（都写在这里，避免被当成源码事实）：
    /// 1. 原版只处理普通连接器，不动 `rdConnector`/`rampConnector`；本实现在该路段**存在**
    ///    rd/ramp 引用时直接拒绝（不静默留下错位拓扑）；
    /// 2. 原版 `innerDecrease` 第 299 行取的是 `removes.get(i)`（应为 `removes2`）的 `toLane`，
    ///    是越界/错值风险；本实现按「用该连接器自己的 `toLane`」的意图实现。
    fn apply_inner_change(
        &mut self,
        road_no: i32,
        new_lane_num: i32,
        mode: LaneChangeMode,
    ) -> Result<Vec<ConnectorKey>, String> {
        if new_lane_num < 1 {
            return Err(format!("路段 {road_no} laneNum 必须 >= 1: {new_lane_num}"));
        }
        let route = self
            .routes
            .iter()
            .find(|route| route.road_no == road_no)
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
        let deata = new_lane_num - current;
        if deata == 0 {
            return Ok(Vec::new());
        }
        if (mode == LaneChangeMode::InnerIncrease && deata < 0)
            || (mode == LaneChangeMode::InnerDecrease && deata > 0)
        {
            return Err(format!(
                "路段 {road_no} 内侧调整方向与目标车道数不匹配: {current} -> {new_lane_num}"
            ));
        }
        let (up_node, down_node, first_direction) = (
            route.up_node_id.to_string(),
            route.down_node_id.to_string(),
            self.doc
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
                .unwrap_or_default(),
        );
        // rd/ramp 引用该路段即拒绝（见方法文档的两处偏离之一）。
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
                                || element.attr("toEdge").and_then(|v| v.parse::<i32>().ok())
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
        let removed_lanes: Vec<i32> = if deata < 0 {
            (1..=(-deata)).collect()
        } else {
            Vec::new()
        };
        let doomed: Vec<ConnectorKey> = self
            .connectors
            .iter()
            .filter(|conn| {
                (conn.from_edge == road_no && removed_lanes.contains(&conn.from_lane))
                    || (conn.to_edge == road_no && removed_lanes.contains(&conn.to_lane))
            })
            .map(conn_key)
            .collect();
        let backup = (
            self.doc.clone(),
            self.routes.clone(),
            self.lanes.clone(),
            self.connectors.clone(),
            self.dirty,
        );
        if let Err(err) = self.apply_inner_change_inner(
            road_no,
            new_lane_num,
            deata,
            &removed_lanes,
            &up_node,
            &down_node,
            &first_direction,
        ) {
            self.restore_backup(backup);
            return Err(err);
        }
        // 车道号平移后连接器 shape/length 随之变化：整表重建（与 GUI「重建」同语义）。
        if let Err(err) = self.rebuild_connectors() {
            self.restore_backup(backup);
            return Err(err);
        }
        Ok(doomed)
    }

    fn apply_inner_change_inner(
        &mut self,
        road_no: i32,
        new_lane_num: i32,
        deata: i32,
        removed_lanes: &[i32],
        up_node: &str,
        down_node: &str,
        first_direction: &str,
    ) -> Result<(), String> {
        let mut doc = self.doc.clone();
        {
            let section = doc
                .section_mut("lanes")
                .ok_or_else(|| "文档中缺少 <lanes> 段".to_string())?;
            let road = road_no.to_string();
            // 1) 删掉内侧多余车道。
            if !removed_lanes.is_empty() {
                section.children.retain(|node| match node {
                    XmlNode::Element(element)
                        if element.name == "lane" && element.attr("roadsegId") == Some(road.as_str()) =>
                    {
                        !element
                            .attr("laneNo")
                            .and_then(|v| v.parse::<i32>().ok())
                            .is_some_and(|lane_no| removed_lanes.contains(&lane_no))
                    }
                    _ => true,
                });
            }
            // 2) 既有车道号整体平移。
            for node in section.children.iter_mut() {
                let XmlNode::Element(element) = node else {
                    continue;
                };
                if element.name != "lane" || element.attr("roadsegId") != Some(road.as_str()) {
                    continue;
                }
                if let Some(lane_no) = element.attr("laneNo").and_then(|v| v.parse::<i32>().ok()) {
                    element.set_attr("laneNo", (lane_no + deata).to_string());
                }
            }
            // 3) 内侧插入新车道（laneNo 1..=deata），插在该路段车道块最前面。
            if deata > 0 {
                let insertion = section
                    .children
                    .iter()
                    .position(|node| {
                        matches!(node, XmlNode::Element(element) if element.name == "lane" && element.attr("roadsegId") == Some(road.as_str()))
                    })
                    .unwrap_or(section.children.len());
                for lane_no in 1..=deata {
                    let lane = new_lane_element(road_no, lane_no, up_node, down_node, first_direction);
                    section
                        .children
                        .insert(insertion + (lane_no - 1) as usize, XmlNode::Element(lane));
                }
            }
        }
        // 4) 普通连接器车道号平移（含删除被裁车道上的）。
        if let Some(section) = doc.section_mut("connectors") {
            let mut removed_any = false;
            section.children.retain(|node| match node {
                XmlNode::Element(element) if element.name == "connector" => {
                    let from_edge = element.attr("fromEdge").and_then(|v| v.parse::<i32>().ok());
                    let to_edge = element.attr("toEdge").and_then(|v| v.parse::<i32>().ok());
                    let from_lane = element.attr("fromLane").and_then(|v| v.parse::<i32>().ok());
                    let to_lane = element.attr("toLane").and_then(|v| v.parse::<i32>().ok());
                    let hit = (from_edge == Some(road_no)
                        && from_lane.is_some_and(|l| removed_lanes.contains(&l)))
                        || (to_edge == Some(road_no)
                            && to_lane.is_some_and(|l| removed_lanes.contains(&l)));
                    if hit {
                        removed_any = true;
                    }
                    !hit
                }
                _ => true,
            });
            let _ = removed_any;
            for node in section.children.iter_mut() {
                let XmlNode::Element(element) = node else {
                    continue;
                };
                if element.name != "connector" {
                    continue;
                }
                if element.attr("fromEdge").and_then(|v| v.parse::<i32>().ok()) == Some(road_no) {
                    if let Some(lane) = element.attr("fromLane").and_then(|v| v.parse::<i32>().ok()) {
                        element.set_attr("fromLane", (lane + deata).to_string());
                    }
                }
                if element.attr("toEdge").and_then(|v| v.parse::<i32>().ok()) == Some(road_no) {
                    if let Some(lane) = element.attr("toLane").and_then(|v| v.parse::<i32>().ok()) {
                        element.set_attr("toLane", (lane + deata).to_string());
                    }
                }
            }
        }
        let route_element = find_route_element_mut(&mut doc, road_no)
            .ok_or_else(|| format!("文档中找不到 <route roadNo=\"{road_no}\">"))?;
        route_element.set_attr("laneNum", new_lane_num.to_string());
        let routes = read_routes(&doc)?;
        let lanes = read_lanes(&doc)?;
        let connectors = read_connectors(&doc)?;
        let width: f64 = lanes
            .iter()
            .filter(|lane| lane.road_no == road_no)
            .map(|lane| lane.width)
            .sum();
        if width.is_finite() && width > 0.0 {
            if let Some(element) = find_route_element_mut(&mut doc, road_no) {
                element.set_attr("width", width.to_string());
            }
        }
        self.doc = doc;
        self.routes = read_routes(&self.doc)?;
        self.lanes = lanes;
        self.connectors = connectors;
        self.dirty = true;
        let _ = routes;
        Ok(())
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
        self.validate_nmv_input(&input)?;
        if !self
            .routes
            .iter()
            .any(|route| route.road_no == input.road_no)
        {
            return Err(format!("NMV 输入引用不存在的路段: {}", input.road_no));
        }
        let section = match self.doc.section_mut("nonMotorizedVehicles") {
            Some(section) => section,
            None => {
                let root = self.doc.root_mut();
                root.children
                    .push(XmlNode::Element(XmlElement::new("nonMotorizedVehicles")));
                self.doc
                    .section_mut("nonMotorizedVehicles")
                    .ok_or_else(|| "无法创建 nonMotorizedVehicles 段".to_string())?
            }
        };
        section.children.push(XmlNode::Element(nmv_element(&input)));
        self.nmv_inputs.push(input);
        self.dirty = true;
        Ok(())
    }

    /// 按索引更新一条非机动车输入；失败不修改文档/视图。
    pub fn update_nmv_input(&mut self, index: usize, input: NmvInputEdit) -> Result<(), String> {
        if index >= self.nmv_inputs.len() {
            return Err(format!("NMV 输入索引越界: {index}"));
        }
        self.validate_nmv_input(&input)?;
        if !self
            .routes
            .iter()
            .any(|route| route.road_no == input.road_no)
        {
            return Err(format!("NMV 输入引用不存在的路段: {}", input.road_no));
        }
        let element = self
            .doc
            .section_mut("nonMotorizedVehicles")
            .and_then(|section| {
                section.children.iter_mut().filter_map(|node| match node {
                    XmlNode::Element(element) if element.name == "nonMotorizedVehInput" => {
                        Some(element)
                    }
                    _ => None,
                })
                .nth(index)
            })
            .ok_or_else(|| format!("文档中找不到第 {index} 条 nonMotorizedVehInput"))?;
        apply_nmv_attrs(element, &input);
        self.nmv_inputs[index] = input;
        self.dirty = true;
        Ok(())
    }

    /// 按索引删除一条非机动车输入；删空后移除 `<nonMotorizedVehicles>` 空段以贴原版写侧。
    pub fn remove_nmv_input(&mut self, index: usize) -> Result<(), String> {
        if index >= self.nmv_inputs.len() {
            return Err(format!("NMV 输入索引越界: {index}"));
        }
        let mut seen = 0usize;
        let mut remove_section = false;
        if let Some(section) = self.doc.section_mut("nonMotorizedVehicles") {
            let mut target_pos = None;
            for (pos, node) in section.children.iter().enumerate() {
                if matches!(node, XmlNode::Element(element) if element.name == "nonMotorizedVehInput")
                {
                    if seen == index {
                        target_pos = Some(pos);
                        break;
                    }
                    seen += 1;
                }
            }
            let pos = target_pos.ok_or_else(|| {
                format!("文档中找不到第 {index} 条 nonMotorizedVehInput")
            })?;
            section.children.remove(pos);
            remove_section = !section
                .children
                .iter()
                .any(|node| matches!(node, XmlNode::Element(element) if element.name == "nonMotorizedVehInput"));
        }
        if remove_section {
            self.doc.root_mut().children.retain(|node| {
                !matches!(node, XmlNode::Element(element) if element.name == "nonMotorizedVehicles")
            });
        }
        self.nmv_inputs.remove(index);
        self.dirty = true;
        Ok(())
    }

    fn validate_nmv_input(&self, input: &NmvInputEdit) -> Result<(), String> {
        validate_xml_text(&input.fi_name, "NMV 名称")?;
        if input.start_time < 0 {
            return Err(format!("NMV startTime 不能为负: {}", input.start_time));
        }
        if input.end_time < input.start_time {
            return Err(format!(
                "NMV endTime({}) 不能早于 startTime({})",
                input.end_time, input.start_time
            ));
        }
        if input.fino <= 0 {
            return Err(format!("NMV fino 必须为正整数: {}", input.fino));
        }
        if input.volume < 0 {
            return Err(format!("NMV volume 不能为负: {}", input.volume));
        }
        if input.road_no <= 0 {
            return Err(format!("NMV roadNo 必须为正整数: {}", input.road_no));
        }
        Ok(())
    }

    /// 原子写回文件；成功清除脏标记。写回后调用方应再用 [`validate_saved_network`] 验证可被仿真解析。
    pub fn save_to(&mut self, path: &Path) -> Result<(), String> {
        self.doc.save_to(path)?;
        self.dirty = false;
        Ok(())
    }

    /// 写回前先落临时文件用主库解析器验证，验证通过才原子替换目标并清除脏标记；
    /// 验证/写回失败都不碰原目标文件。
    pub fn save_and_validate(&mut self, path: &Path) -> Result<(), String> {
        self.validate_connector_refs()?;
        let file_name = path
            .file_name()
            .ok_or_else(|| format!("写回目标缺少文件名: {path:?}"))?;
        let mut check_name = file_name.to_os_string();
        check_name.push(".validate.tmp");
        let check_path = match path.parent().filter(|p| !p.as_os_str().is_empty()) {
            Some(dir) => dir.join(check_name),
            None => Path::new(&check_name).to_path_buf(),
        };
        self.doc.save_to(&check_path)?;
        let validation = load_network(&check_path);
        let _ = std::fs::remove_file(&check_path);
        validation.map_err(|err| format!("路网校验失败（未覆盖目标文件）: {err}"))?;
        self.save_to(path)
    }
}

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
            length: optional_f64(element, "length")?.unwrap_or(0.0),
            up_node_id: optional_i32(element, "upNodeId")?.unwrap_or(0),
            down_node_id: optional_i32(element, "downNodeId")?.unwrap_or(0),
            geom: parse_geom_points(element)?,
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

fn read_nmv_inputs(doc: &NetworkDoc) -> Result<Vec<NmvInputEdit>, String> {
    let Some(section) = doc.section("nonMotorizedVehicles") else {
        return Ok(Vec::new());
    };
    let mut inputs = Vec::new();
    for node in &section.children {
        let XmlNode::Element(element) = node else {
            continue;
        };
        if element.name != "nonMotorizedVehInput" {
            continue;
        }
        inputs.push(NmvInputEdit {
            start_time: required_i32(element, "startTime")?,
            end_time: required_i32(element, "endTime")?,
            road_no: required_i32(element, "roadNo")?,
            fino: required_i32(element, "fino")?,
            fi_name: element.attr("fiName").unwrap_or_default().to_string(),
            volume: required_i32(element, "volume")?,
        });
    }
    Ok(inputs)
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

/// 解析 `<route geom="[x,y,z;x,y,z]">`（z 缺省按 0；非法坐标报错不静默改文档）。
fn parse_geom_points(element: &XmlElement) -> Result<Vec<RoutePoint>, String> {
    let Some(raw) = element.attr("geom") else {
        return Ok(Vec::new());
    };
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
                "<{}> geom 第 {} 个点格式错误: {part:?}",
                element.name,
                i + 1
            ));
        }
        let parse = |label: &str, text: &str| -> Result<f64, String> {
            let value = text.parse::<f64>().map_err(|_| {
                format!("<{}> geom 第 {} 个点 {label} 不是数值: {text:?}", element.name, i + 1)
            })?;
            if !value.is_finite() {
                return Err(format!(
                    "<{}> geom 第 {} 个点 {label} 不是有限数值: {text:?}",
                    element.name,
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

/// 折线二维总长（与 `Road.length` = `<route geom>` 几何长口径一致）。
fn geom_length(points: &[RoutePoint]) -> f64 {
    points
        .windows(2)
        .map(|pair| ((pair[1].x - pair[0].x).powi(2) + (pair[1].y - pair[0].y).powi(2)).sqrt())
        .sum()
}

/// 写回 `geom` 的规范文本（固定保留 z；Rust f64 最短往返形态与 Java 接近）。
fn format_geom(points: &[RoutePoint]) -> String {
    let text: Vec<String> = points
        .iter()
        .map(|p| format!("{:?},{:?},{:?}", p.x, p.y, p.z))
        .collect();
    format!("[{}]", text.join(";"))
}

fn validate_geom_points(points: &[RoutePoint], road_no: i32) -> Result<(), String> {
    if points.len() < 2 {
        return Err(format!("路段 {road_no} geom 至少需要 2 个控制点"));
    }
    for (i, p) in points.iter().enumerate() {
        if !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
            return Err(format!("路段 {road_no} geom 第 {} 个点含非有限坐标", i + 1));
        }
    }
    let length = geom_length(points);
    if !(length.is_finite() && length > 0.0) {
        return Err(format!("路段 {road_no} geom 总长度必须大于 0: {length}"));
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

fn nmv_element(input: &NmvInputEdit) -> XmlElement {
    let mut element = XmlElement::new("nonMotorizedVehInput");
    apply_nmv_attrs(&mut element, input);
    element
}

fn apply_nmv_attrs(element: &mut XmlElement, input: &NmvInputEdit) {
    element.set_attr("startTime", input.start_time.to_string());
    element.set_attr("endTime", input.end_time.to_string());
    element.set_attr("roadNo", input.road_no.to_string());
    element.set_attr("fino", input.fino.to_string());
    element.set_attr("fiName", input.fi_name.clone());
    element.set_attr("volume", input.volume.to_string());
}

fn validate_positive_finite(value: f64, label: &str) -> Result<(), String> {
    if !value.is_finite() || value <= 0.0 {
        return Err(format!("{label} 必须为有限正数: {value}"));
    }
    Ok(())
}

fn validate_xml_text(value: &str, label: &str) -> Result<(), String> {
    for ch in value.chars() {
        let code = ch as u32;
        let allowed_control = matches!(code, 0x09 | 0x0A | 0x0D);
        if code < 0x20 && !allowed_control || code == 0xFFFE || code == 0xFFFF {
            return Err(format!("{label} 含非法 XML 控制字符 U+{code:04X}"));
        }
    }
    Ok(())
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
}