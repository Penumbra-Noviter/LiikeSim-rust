//! G4 路网编辑 DTO：从 [`NetworkDoc`] 读取可编辑的路段/车道/NMV 输入标量字段，
//! 校验后只修改目标 XML 元素的属性，再经 [`NetworkEditModel::save_to`] 原子写回。
//!
//! 设计边界：
//! - 不重建整份 XML，未知元素/属性/顺序/注释/文本/CDATA 全部保留（见 `network_doc`）；
//! - 标量字段 + 路段折线几何（`route.geom`，写回时同步 `length`）；`laneNum` 外侧增减与
//!   路宽同步在本层；节点元数据与连接器拓扑重建留给后续工单；
//! - NMV 输入仅编辑 `<nonMotorizedVehicles><nonMotorizedVehInput .../>`，不绑定仿真运行时。

use std::path::Path;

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
    /// `geom` 折线控制点（解析失败在 `from_doc` 报错；缺失/空为 `[]`）。
    pub geom: Vec<RoutePoint>,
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
    nmv_inputs: Vec<NmvInputEdit>,
    dirty: bool,
}

/// 车道数调整模式；外侧模式只增删尾部编号。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneChangeMode {
    /// 尾部追加；新车道号从旧最大号连续递增。
    OuterIncrease,
    /// 尾部裁减；只删除编号最大的车道，被拓扑引用时拒绝。
    OuterDecrease,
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
        let nmv_inputs = read_nmv_inputs(&doc)?;
        Ok(Self {
            doc,
            routes,
            lanes,
            nodes,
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

    /// 新增一条非机动车输入；校验失败不修改文档/视图。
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