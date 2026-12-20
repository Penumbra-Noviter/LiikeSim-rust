//! G4 路网编辑 DTO：从 [`NetworkDoc`] 读取可编辑的路段/车道/NMV 输入标量字段，
//! 校验后只修改目标 XML 元素的属性，再经 [`NetworkEditModel::save_to`] 原子写回。
//!
//! 设计边界：
//! - 不重建整份 XML，未知元素/属性/顺序/注释/文本/CDATA 全部保留（见 `network_doc`）；
//! - 不修改几何/拓扑字段（`geom`/`laneNum`/连接器），结构性拖拽留给后续批次；
//! - NMV 输入仅编辑 `<nonMotorizedVehicles><nonMotorizedVehInput .../>`，不绑定仿真运行时。

use std::path::Path;

use crate::network::load_network;
use crate::network_doc::{NetworkDoc, XmlElement, XmlNode};

/// 路段可编辑标量（`roadNo` 为稳定键，不在更新里改）。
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
    /// `length`（应急车道线属性 `{length},S,WHITE;` 的来源）。
    pub length: f64,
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
    nmv_inputs: Vec<NmvInputEdit>,
    dirty: bool,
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
        let nmv_inputs = read_nmv_inputs(&doc)?;
        Ok(Self {
            doc,
            routes,
            lanes,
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
        self.dirty = true;
        Ok(())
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