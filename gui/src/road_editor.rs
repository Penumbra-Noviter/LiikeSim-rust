//! 路网编辑面板（G4 / T-908C）：在 GUI 内编辑 `NetworkEditModel` 的三张表。
//!
//! 设计要点：
//! - 路由/车道表以字符串草稿编辑，点「保存」时一次性解析并写回模型；任何一格非法都会
//!   阻断保存且不改磁盘（`save_and_validate` 先写临时文件再 `load_network` 校验）。
//! - NMV 输入表的增删改直接落到模型（操作本身即校验），保存时与路由/车道一起写盘。
//! - 保存成功后返回 [`RoadEditorAction::Reload`]，由 `GuiApp` 发 `LoadNetwork` 重载，
//!   不假设运行中 worker 已自动感知磁盘变化。保存/另存为前既有表格行草稿必须已应用到模型；
//!   否则明确失败并保留草稿（T-999 / TD-278），不再静默写回旧值。
//! - 会话持久化（ADR-19）：`persist_to`/`restore_from` 走显式路径，`persist_default`/
//!   `restore_default` 走 `editor_session::session_path()`；`flush_persistence` 由 `GuiApp`
//!   每帧防抖调用，退出路径 `flush_persistence_now` 强制写盘。
//!
//! ## 状态归属与一致性（T-1005 / TD-284）
//!
//! - **本文件**：表族宏生成的草稿/命令、`EditorSession::snapshot/restore/matches_baseline`、
//!   保存/打开/关闭状态机（`save`/`save_as` 写模型并调用 `reset_history` 刷新基线）。
//! - `history`：撤销/重做栈与**历史/脏语义**（`EditorSession::undo/redo/dirty`、历史标签）。
//!   `undo`/`redo` 只从快照恢复，并把 `restored_dirty` 设为当前内容相对 `baseline` 的实际差异。
//! - `persistence`：会话 payload 编解码、`persist_*` 编辑/持久化代号、防抖冲刷与恢复。
//!   保存成功后由本文件清脏并重置历史；恢复时由本模块校验路径/指纹/栈深并重建会话。
//! - `txn`：编辑事务 seam（`EditTransactions`、`RoadEditor::run_edit`、帧末合并、拖拽槽与
//!   撤销/待写/历史/错误收口时机）；各写入入口只声明事务时机与可选标签/文案。
//! - `ui`：面板与关闭确认窗渲染；只读状态/提交命令，不直接改历史栈或持久化 payload。
//!
//! **四条一致性约束**（回归：TD-278/TD-279 对应测试）：
//! ① 保存/另存成功 = 写模型 + `reset_history()`（新 baseline + 清双栈）+ 清 `draft_dirty`/`restored_dirty`；
//! ② 恢复 = 校验 payload + 重建模型、baseline/current/双栈与 `restored_dirty`；
//! ③ 撤销/重做后脏语义按内容与 baseline 比较，**不**按栈深度推断（`MAX_UNDO_STEPS` 会截断旧快照）；
//! ④ 存在未应用表格行草稿时 `save`/`save_as` 明确失败、保留草稿与磁盘（「保存并继续」不关闭）。

use std::path::{Path, PathBuf};

use eframe::egui;
use liikesim_rs::network_edit::{
    CapturePointEdit, CarInputEdit, CarRouteEdit, ConnectorKey, DeletePolicy, DroneRouteEdit,
    ExpectedSpeedEdit, GreenbeltEdit, LaneChangeMode, LaneUpdate, NetworkEditModel, NmvInputEdit,
    NodeEdit, PedAreaEdit, PedInputEdit, QueueCounterEdit, RouteChangeReport, RouteCreateInput,
    RoutePoint, RouteUpdate, RsuEdit, SignalTimingEdit, StaticCarRouteEdit, TransectEdit,
    TrunkLineEdit, ZebraCrossingEdit, format_geom, parse_geom_text,
};

use crate::camera::Camera;

mod history;
mod persistence;
mod txn;
mod ui;
use self::persistence::{decode_connector, decode_model};
use self::txn::{DragSlot, Edit, EditTransactions, TxnTiming};
use liikesim_rs::signal::Light;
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

// `EditorCommand` 枚举（含表族增/改/删变体）由下方 `snapshot_families!` 按族声明生成（ADR-20 阶段 4）。

impl EditorCommand {
    /// 操作历史标签（顶栏「历史记录」显示用）。
    fn history_label(&self) -> &'static str {
        match self {
            EditorCommand::Undo => "撤销",
            EditorCommand::Redo => "重做",
            EditorCommand::ChangeLaneNum { .. } => "改车道数",
            EditorCommand::AddRoute => "新增路段",
            EditorCommand::RequestRemoveRoute(_) => "删除路段",
            EditorCommand::ConfirmRemoveRoute(_) => "级联删除路段",
            EditorCommand::SelectConnector(_) => "选择连接器",
            EditorCommand::AddConnector => "新增连接器",
            EditorCommand::RemoveConnector => "删除连接器",
            EditorCommand::RebuildConnectors => "重建连接器",
            EditorCommand::GenerateNodeConnectors => "生成节点缺失连接器",
            EditorCommand::ToggleEmergency(_) => "切换应急车道",
            EditorCommand::ImportSignalTimingXml(_) => "导入信号配时 XML",
            EditorCommand::ExportSignalTimingXml(_) => "导出信号配时 XML",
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
            _ => self.table_history_label(),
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
    /// 操作历史与待写标记已由编辑事务 seam 记过（`apply_command` 不再重复记）。
    history_recorded: bool,
}

/// 新增路段表单（UI 草稿；解析后交给 `NetworkEditModel::add_route`）。
#[derive(Clone, Debug, PartialEq)]
struct RouteCreateForm {
    road_no: String,
    name: String,
    desp: String,
    capacity: String,
    road_level: String,
    type_id: String,
    up_node_id: String,
    down_node_id: String,
    lane_num: String,
    lane_widths: String,
    lane_speed: String,
    geom: String,
}

impl Default for RouteCreateForm {
    fn default() -> Self {
        Self {
            road_no: String::new(),
            name: String::new(),
            desp: String::new(),
            capacity: "0".into(),
            road_level: String::new(),
            type_id: "1".into(),
            up_node_id: "0".into(),
            down_node_id: "0".into(),
            lane_num: "1".into(),
            lane_widths: String::new(),
            lane_speed: "30.0".into(),
            geom: "[0,0,0;100,0,0]".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct RouteRow {
    road_no: i32,
    name: String,
    desp: String,
    capacity: String,
    width: String,
    road_level: String,
    type_id: String,
    up_node_id: String,
    down_node_id: String,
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
    direction: String,
    la_function: String,
    emergency: bool,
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

/// 行草稿 ⇄ JSON 对象的统一接口（由 [`row_json!`] 为 19 类行生成实现）。
///
/// 生产消费者是 [`RoadEditor::persist_to`] / [`RoadEditor::restore_from`]。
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

/// 19 类行草稿的逐字段 JSON 编解码生成器（只在本文件内使用）。
///
/// 用法：`row_json!(RouteRow { "road_no": road_no: i32, "geom": geom: geom });`
/// `kind` 取值：`str`（字符串）/ `i32` / `f64` / `bool` / `geom`
/// （`Vec<RoutePoint>` ⇄ `format_geom` / `parse_geom_text` 文本）/
/// `statics`（嵌套 `Vec<StaticCarRouteRow>` 数组）/ `static_row`（嵌套单行）。
///
/// 草稿表族由 `draft_row!` 生成字段和调用。独立手写行仍需同步维护字段与 JSON 键。
macro_rules! row_json {
    ($row:ident { $($key:tt : $field:ident : $kind:tt),+ $(,)? }) => {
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
    // 带括号的是 draft_row! 的解析器名。仅布尔开关以 JSON 布尔值保存，
    // 其他草稿（包括尚未通过校验的几何）使用原始字符串。
    (@enc $v:expr, (bool)) => { row_json!(@enc $v, bool) };
    (@enc $v:expr, ($parser:ident)) => { row_json!(@enc $v, str) };
    (@dec $obj:expr, $row:expr, $key:expr, (bool)) => { row_json!(@dec $obj, $row, $key, bool) };
    (@dec $obj:expr, $row:expr, $key:expr, ($parser:ident)) => { row_json!(@dec $obj, $row, $key, str) };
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
    "type_id": type_id: str,
    "up_node_id": up_node_id: str,
    "down_node_id": down_node_id: str,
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
    "direction": direction: str,
    "la_function": la_function: str,
    "emergency": emergency: bool,
});

/// ADR-20：字段名就是 v1 会话键，`=>` 指定不同名的 DTO 字段。
/// 声明顺序决定 JSON 缺键和应用时解析的首错。未应用的草稿始终保留原文。
/// `parent` 为子行新增表单提供父号；`children` 只保存在草稿里，不参与父 DTO 解析。
macro_rules! draft_row {
    ($row:ident($edit:ident) $(parent $parent:ident)?
        $(children $items:ident, $new:ident: $child:ident($child_edit:ident) by $key:ident)?
        { $( $field:ident $(=> $dto:ident)? : $parse:ident $(($label:literal))? = $default:expr, )+ }
    ) => {
        #[derive(Clone, Debug, PartialEq)]
        struct $row {
            $( $field: draft_row!(@type $parse), )+
            $(
                $items: Vec<$child>,
                $new: $child,
            )?
        }

        impl $row {
            /// 用同一份别名声明核对主库属性。嵌套容器由子行单独核对。
            #[cfg(test)]
            fn xml_fields() -> Vec<(&'static str, Option<&'static str>)> {
                use liikesim_rs::network_edit::EditXmlField;
                vec![$(
                    (stringify!($field), $edit::xml_attribute(draft_row!(@name $field $(=> $dto)?))),
                )+]
            }

            fn from_edit(edit: &$edit $(, $items: &[$child_edit])?) -> Self {
                let $edit { $( $($dto:)? $field, )+ } = edit;
                Self {
                    $( $field: draft_row!(@read $field, $parse), )+
                    $(
                        $items: $items.iter().map($child::from_edit).collect(),
                        $new: $child::empty(edit.$key),
                    )?
                }
            }

            fn empty($($parent: i32)?) -> Self {
                Self {
                    $( $field: $default.into(), )+
                    $(
                        $items: Vec::new(),
                        $new: $child::empty(1),
                    )?
                }
            }

            fn parse(&self) -> Result<$edit, String> {
                $( let $field = draft_row!(@parse self.$field, $parse $(, $label)?); )+
                Ok($edit { $( $($dto:)? $field, )+ })
            }

            /// 按模型 DTO 前后差分把**实际变化**的字段写回草稿（新值按草稿存储格式），
            /// 未变化字段保留草稿原文（含未应用编辑与原始数字文本）。
            fn patch_changed(&mut self, before: &$edit, after: &$edit) {
                $( draft_row!(@patch self, before, after, $field $(=> $dto)?, $parse); )+
            }
        }

        row_json!($row {
            $( (stringify!($field)): $field: ($parse), )+
            $(
                (stringify!($items)): $items: statics,
                (stringify!($new)): $new: static_row,
            )?
        });
    };
    (@name $field:ident => $dto:ident) => { stringify!($dto) };
    (@name $field:ident) => { stringify!($field) };
    (@type bool) => { bool };
    (@type $other:ident) => { String };
    (@read $value:expr, bool) => { *$value };
    (@read $value:expr, parse_geom_text) => { format_geom($value) };
    (@read $value:expr, $other:ident) => { $value.to_string() };
    (@parse $value:expr, bool) => { $value };
    (@parse $value:expr, text) => { $value.clone() };
    (@parse $value:expr, $parse:ident, $label:literal) => { $parse(&$value, $label)? };
    (@patch $self:ident, $before:ident, $after:ident, $field:ident => $dto:ident, $parse:ident) => {
        if $before.$dto != $after.$dto {
            $self.$field = draft_row!(@read &$after.$dto, $parse);
        }
    };
    (@patch $self:ident, $before:ident, $after:ident, $field:ident, $parse:ident) => {
        if $before.$field != $after.$field {
            $self.$field = draft_row!(@read &$after.$field, $parse);
        }
    };
}

row_json!(NodeRow {
    "num": num: i32,
    "x": x: str,
    "y": y: str,
    "z": z: str,
});

draft_row! {
    StaticCarRouteRow(StaticCarRouteEdit) parent car_route_no {
        static_car_route_no: parse_i32("静态路径编号") = "1",
        scr_name: text = "静态车辆路径",
        car_route_no: parse_i32("车辆路径编号") = car_route_no.to_string(),
        des_road_no: parse_i32("目的路段号") = "1",
        location: parse_f64("目的地位置") = "0",
        volume: parse_i32("相对流量") = "100",
        node_id: parse_i32("节点号") = "0",
    }
}

/// 表族 UI 区外壳（`[ui <style> ...]` 的样式分发）。
/// `collapse` = 折叠区 + 字段提示 + `horizontal_wrapped` 行；`plain` = 分隔线 + 标题 + `horizontal` 行；
/// `body` = 仅表体（调用方自己画折叠区、提示与扩展行）。
macro_rules! family_ui_section {
    (collapse $title:literal $salt:literal $small:literal, $ui:ident, |$b:ident| $body:block) => {
        egui::CollapsingHeader::new($title)
            .id_salt($salt)
            .default_open(false)
            .show($ui, |$b| {
                $b.small($small);
                $body
            });
    };
    (plain $title:literal $salt:literal $small:literal, $ui:ident, |$b:ident| $body:block) => {{
        $ui.separator();
        $ui.label($title);
        let $b = $ui;
        $body
    }};
    (body $title:literal $salt:literal $small:literal, $ui:ident, |$b:ident| $body:block) => {{
        let $b = $ui;
        $body
    }};
}

/// 表族 UI 行容器（`plain` 用 `horizontal`，其余用 `horizontal_wrapped`，与手写版一致）。
macro_rules! family_ui_row {
    (plain, $ui:ident, |$b:ident| $body:block) => {
        $ui.horizontal(|$b| $body);
    };
    (collapse, $ui:ident, |$b:ident| $body:block) => {
        $ui.horizontal_wrapped(|$b| $body);
    };
    (body, $ui:ident, |$b:ident| $body:block) => {
        $ui.horizontal_wrapped(|$b| $body);
    };
}

/// 每个顶层表族在这里同时声明表容器、对应的新增表单和行字段。
/// 声明顺序锁定 v1 解码首错：先查全部表，再查全部表单。子行由父行保存。
/// `[diff ...]` 子句声明 `diff_lines` 的逐族文案（`index` 索引对齐 / `id` 按键对齐 /
/// `single` 单值 / `custom` 手写钩子），生成的 `table_diff_lines` 按声明顺序输出（T-949R）。
/// 子句头紧跟模板里使用的绑定名（`index`: `i o n`；`id`: 键字段 `o n`；`single`: `o n`）：
/// 模板表达式在调用点解析，循环变量须由声明侧命名（宏卫生）。
macro_rules! snapshot_families {
    ($(
        $table:ident, $form:ident: $container:ident $row:ident($edit:ident)
        $([ children $($children:tt)+ ])?
        [ model $dm_acc:ident $(children $dm_child_acc:ident)? ]
        $([ diff index $di_acc:ident $di_i:ident $di_o:ident $di_n:ident
            $di_add:literal ($($di_add_arg:expr),+) $di_rem:literal ($($di_rem_arg:expr),+)
            $di_mod:literal ($($di_mod_arg:expr),+) ])?
        $([ diff id $dj_acc:ident $dj_key:ident $dj_o:ident $dj_n:ident
            $dj_add:literal ($($dj_add_arg:expr),+) $dj_rem:literal ($($dj_rem_arg:expr),+)
            $dj_mod:literal ($($dj_mod_arg:expr),+) ])?
        $([ diff single $ds_acc:ident $ds_o:ident $ds_n:ident
            $ds_add:literal ($($ds_add_arg:expr),+) $ds_rem:literal ($($ds_rem_arg:expr),+)
            $ds_mod:literal ($($ds_mod_arg:expr),+) ])?
        $([ diff custom $dc_fn:ident ])?
        $([ cmd list $l_add:ident $l_upd:ident $l_rem:ident $l_label:literal
            $l_oa:ident $l_ou:ident $l_or:ident
            $l_ma:ident $l_mu:ident $l_mr:ident ])?
        $([ cmd single $s_add:ident $s_upd:ident $s_rem:ident $s_label:literal
            $s_oa:ident $s_ou:ident $s_or:ident $s_absent:literal ])?
        $([ cmd manual $m_add:ident $m_upd:ident $m_rem:ident $m_label:literal
            $m_oa:ident $m_ou:ident $m_or:ident ])?
        $([ ui $u_style:ident $u_title:literal $u_salt:literal $u_small:literal $u_prefix:literal
            $u_fn:ident $u_action:ident $u_want:ident
            $u_cmd_add:ident $u_cmd_upd:ident $u_cmd_rem:ident
            $( $u_field:ident : $u_width:literal ),+ ])?
        { $($fields:tt)+ }
    )+) => {
        $( draft_row! { $row($edit) $(children $($children)+)? { $($fields)+ } } )+

        /// 表族键：与下方 `snapshot_families!` 声明同源生成的类型化族名，调用方传给网关的
        /// 族集合在编译期受检（拼错不存在的族名无法通过编译）。
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[allow(non_camel_case_types)]
        enum TableFamily {
            $($table,)+
        }

        impl TableFamily {
            /// 测试用：全部族键（声明顺序）。
            #[cfg(test)]
            const ALL: &'static [TableFamily] = &[ $(TableFamily::$table,)+ ];

            /// 测试用：族键对应的声明名。
            #[cfg(test)]
            fn name(self) -> &'static str {
                match self {
                    $( TableFamily::$table => stringify!($table), )+
                }
            }

            /// 声明名 → 族键（仅用于内部 `changed.families` 清单转换；名字由宏生成故恒有匹配）。
            fn from_name(name: &str) -> Option<TableFamily> {
                match name {
                    $( stringify!($table) => Some(TableFamily::$table), )+
                    _ => None,
                }
            }
        }

        // T-956：由 `[ui ...]` 字段表生成只读清单（族名 → 字段名 + 宽度，按声明顺序），
        // 供测试逐项 pin 全部 12 个带 UI 的表族；漏字段/改宽/改序（批次 198 M-Q2a）必红。
        // 无 `[ui]` 的族（`car_routes` / `rsu` / `trunk_line`）不产条目。
        #[cfg(test)]
        const TABLE_UI_FIELD_SPECS: &[(&str, &[(&str, f32)])] = &[
            $(
                $(
                    (
                        stringify!($table),
                        {
                            const FIELDS: &[(&str, f32)] =
                                &[ $( (stringify!($u_field), $u_width) ),+ ];
                            FIELDS
                        },
                    ),
                )?
            )+
        ];

        /// 编辑器 UI 产生的状态机命令（与绘制分离，可在无窗口测试中直接驱动）。
        /// 表族变体（增/改/删）由 `snapshot_families!` 的 `[cmd ...]` 声明生成（ADR-20 阶段 4）。
        #[derive(Debug, Clone, PartialEq, Eq)]
        enum EditorCommand {
            Undo,
            Redo,
            ChangeLaneNum { road_no: i32, delta: i32 },
            AddRoute,
            RequestRemoveRoute(i32),
            ConfirmRemoveRoute(i32),
            SelectConnector(usize),
            AddConnector,
            RemoveConnector,
            RebuildConnectors,
            GenerateNodeConnectors,
            ToggleEmergency(usize),
            $(
                $(
                    $l_add,
                    $l_upd(usize),
                    $l_rem(usize),
                )?
                $(
                    $s_add,
                    $s_upd,
                    $s_rem,
                )?
                $(
                    $m_add,
                    $m_upd(usize),
                    $m_rem(usize),
                )?
            )+
            ImportSignalTimingXml(String),
            ExportSignalTimingXml(String),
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
            /// 表族命令的历史标签（`[cmd ...]` 声明生成；与改前逐字一致）。
            fn table_history_label(&self) -> &'static str {
                match self {
                    $(
                        $(
                            EditorCommand::$l_add => concat!("新增", $l_label),
                            EditorCommand::$l_upd(_) => concat!("修改", $l_label),
                            EditorCommand::$l_rem(_) => concat!("删除", $l_label),
                        )?
                        $(
                            EditorCommand::$s_add => concat!("新增", $s_label),
                            EditorCommand::$s_upd => concat!("修改", $s_label),
                            EditorCommand::$s_rem => concat!("删除", $s_label),
                        )?
                        $(
                            EditorCommand::$m_add => concat!("新增", $m_label),
                            EditorCommand::$m_upd(_) => concat!("修改", $m_label),
                            EditorCommand::$m_rem(_) => concat!("删除", $m_label),
                        )?
                    )+
                    _ => unreachable!("表族命令的历史标签由 snapshot_families! 声明生成"),
                }
            }
        }

        /// 表族 UI 区产生的动作标志（`[ui ...]` 声明生成；`want_add_*` / `*_action`）。
        #[derive(Default)]
        struct TableUiFlags {
            $(
                $(
                    $u_action: Option<(usize, bool)>,
                    $u_want: bool,
                )?
            )+
        }

        impl RoadEditor {
            /// 表族命令分派：命中返回 `Some`（走 `apply_table_command`，语义与改前逐族臂一致）；
            /// 未命中返回 `None` 交给 `apply_command_inner` 的特殊命令分支。
            fn apply_table_family_command(
                &mut self,
                command: &EditorCommand,
                label: &'static str,
            ) -> Option<CommandOutcome> {
                Some(match command {
                    $(
                        $(
                            EditorCommand::$l_add => self.apply_table_command(label, |s| s.$l_oa()),
                            EditorCommand::$l_upd(index) => {
                                self.apply_table_command(label, |s| s.$l_ou(*index))
                            }
                            EditorCommand::$l_rem(index) => {
                                self.apply_table_command(label, |s| s.$l_or(*index))
                            }
                        )?
                        $(
                            EditorCommand::$s_add => self.apply_table_command(label, |s| s.$s_oa()),
                            EditorCommand::$s_upd => self.apply_table_command(label, |s| s.$s_ou()),
                            EditorCommand::$s_rem => self.apply_table_command(label, |s| s.$s_or()),
                        )?
                        $(
                            EditorCommand::$m_add => self.apply_table_command(label, |s| s.$m_oa()),
                            EditorCommand::$m_upd(index) => {
                                self.apply_table_command(label, |s| s.$m_ou(*index))
                            }
                            EditorCommand::$m_rem(index) => {
                                self.apply_table_command(label, |s| s.$m_or(*index))
                            }
                        )?
                    )+
                    _ => return None,
                })
            }

            /// 表族 UI 动作分发（`[ui ...]` 声明生成）：新增 / 修改 / 删除三类按钮与状态机命令一一对应。
            fn apply_table_ui_flags(
                &mut self,
                flags: TableUiFlags,
                action: &mut Option<RoadEditorAction>,
            ) {
                $(
                    $(
                        if flags.$u_want {
                            Self::merge_outcome(
                                self.apply_command(EditorCommand::$u_cmd_add),
                                action,
                            );
                        }
                        if let Some((idx, remove)) = flags.$u_action {
                            let command = if remove {
                                EditorCommand::$u_cmd_rem(idx)
                            } else {
                                EditorCommand::$u_cmd_upd(idx)
                            };
                            Self::merge_outcome(
                                self.apply_command(command),
                                action,
                            );
                        }
                    )?
                )+
            }
        }

        impl EditorSession {
            $(
                $(
                    fn $l_oa(&mut self) -> Result<(), String> {
                        let edit = self.$form.parse()?;
                        self.commit_model(CommitPolicy::DirectRows, |m| {
                            m.$l_ma(edit)
                        })?;
                        self.$table.push(self.$form.clone());
                        Ok(())
                    }

                    fn $l_ou(&mut self, index: usize) -> Result<(), String> {
                        let edit = self
                            .$table
                            .get(index)
                            .ok_or_else(|| format!("{}索引越界: {index}", $l_label))?
                            .parse()?;
                        self.commit_model(CommitPolicy::DirectRows, |m| {
                            m.$l_mu(index, edit)
                        })
                        .map(|_| ())
                    }

                    fn $l_or(&mut self, index: usize) -> Result<(), String> {
                        self.commit_model(CommitPolicy::DirectRows, |m| {
                            m.$l_mr(index)
                        })?;
                        self.$table.remove(index);
                        Ok(())
                    }
                )?
                $(
                    fn $s_oa(&mut self) -> Result<(), String> {
                        let edit = self.$form.parse()?;
                        self.commit_model(CommitPolicy::DirectRows, |m| {
                            m.$s_oa(edit)
                        })?;
                        self.$table = Some(self.$form.clone());
                        Ok(())
                    }

                    fn $s_ou(&mut self) -> Result<(), String> {
                        let edit = self
                            .$table
                            .as_ref()
                            .ok_or_else(|| $s_absent.to_string())?
                            .parse()?;
                        self.commit_model(CommitPolicy::DirectRows, |m| {
                            m.$s_ou(edit)
                        })
                        .map(|_| ())
                    }
                )?
                $(
                    /// 表族 UI 区（`[ui ...]` 声明生成；标题/提示/字段宽度/egui id 与手写版逐字一致）。
                    fn $u_fn(
                        &mut self,
                        ui: &mut egui::Ui,
                        flags: &mut TableUiFlags,
                        draft_table_changed: &mut bool,
                    ) {
                        family_ui_section!($u_style $u_title $u_salt $u_small, ui, |sui| {
                            for (idx, row) in self.$table.iter_mut().enumerate() {
                                let mut remove = false;
                                family_ui_row!($u_style, sui, |ui| {
                                    for (field_idx, (val, w)) in [
                                        $( (&mut row.$u_field, $u_width), )+
                                    ]
                                    .into_iter()
                                    .enumerate()
                                    {
                                        if ui
                                            .add(
                                                egui::TextEdit::singleline(val)
                                                    .id(egui::Id::unique((
                                                        $u_prefix,
                                                        idx,
                                                        field_idx,
                                                    )))
                                                    .desired_width(w),
                                            )
                                            .changed()
                                        {
                                            *draft_table_changed = true;
                                        }
                                    }
                                    if ui.button("应用").clicked() {
                                        flags.$u_action = Some((idx, false));
                                    }
                                    if ui.button("删除").clicked() {
                                        remove = true;
                                    }
                                });
                                if remove {
                                    flags.$u_action = Some((idx, true));
                                }
                            }
                            family_ui_row!($u_style, sui, |ui| {
                                ui.label("新增：");
                                let row = &mut self.$form;
                                for (field_idx, (val, w)) in [
                                    $( (&mut row.$u_field, $u_width), )+
                                ]
                                .into_iter()
                                .enumerate()
                                {
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(val)
                                                .id(egui::Id::unique((
                                                    concat!($u_prefix, "_new"),
                                                    field_idx,
                                                )))
                                                .desired_width(w),
                                        )
                                        .changed()
                                    {
                                        *draft_table_changed = true;
                                    }
                                }
                                if ui.button("新增").clicked() {
                                    flags.$u_want = true;
                                }
                            });
                        });
                    }
                )?
            )+

            /// 表族增删改差异行（`[diff ...]` 声明生成；输出顺序 = 声明顺序，T-949R）。
            fn table_diff_lines(&self, out: &mut Vec<String>) {
                $(
                    $(
                        {
                            let base = self.baseline.model.$di_acc();
                            let cur = self.model.$di_acc();
                            for $di_i in 0..base.len().max(cur.len()) {
                                match (base.get($di_i), cur.get($di_i)) {
                                    (None, Some($di_n)) => out.push(format!($di_add $(, $di_add_arg)*)),
                                    (Some($di_o), None) => out.push(format!($di_rem $(, $di_rem_arg)*)),
                                    (Some($di_o), Some($di_n)) if $di_o != $di_n => {
                                        out.push(format!($di_mod $(, $di_mod_arg)*))
                                    }
                                    _ => {}
                                }
                            }
                        }
                    )?
                    $(
                        {
                            let base = self.baseline.model.$dj_acc();
                            let cur = self.model.$dj_acc();
                            for $dj_n in cur {
                                match base.iter().find(|base_row| base_row.$dj_key == $dj_n.$dj_key) {
                                    None => out.push(format!($dj_add $(, $dj_add_arg)*)),
                                    Some($dj_o) if $dj_o != $dj_n => {
                                        out.push(format!($dj_mod $(, $dj_mod_arg)*))
                                    }
                                    _ => {}
                                }
                            }
                            for $dj_o in base {
                                if !cur.iter().any(|cur_row| cur_row.$dj_key == $dj_o.$dj_key) {
                                    out.push(format!($dj_rem $(, $dj_rem_arg)*));
                                }
                            }
                        }
                    )?
                    $(
                        {
                            match (self.baseline.model.$ds_acc(), self.model.$ds_acc()) {
                                (None, Some($ds_n)) => out.push(format!($ds_add $(, $ds_add_arg)*)),
                                (Some($ds_o), None) => out.push(format!($ds_rem $(, $ds_rem_arg)*)),
                                (Some($ds_o), Some($ds_n)) if $ds_o != $ds_n => {
                                    out.push(format!($ds_mod $(, $ds_mod_arg)*))
                                }
                                _ => {}
                            }
                        }
                    )?
                    $(
                        self.$dc_fn(out);
                    )?
                )+
            }
        }

        /// 撤销、重做、保存前差异和持久化共用。表单原文也参与撤销（TD-238）。
        #[derive(Clone)]
        struct EditorSnapshot {
            model: NetworkEditModel,
            routes: Vec<RouteRow>,
            lanes: Vec<LaneRow>,
            nodes: Vec<NodeRow>,
            $( $table: $container<$row>, )+
            $( $form: $row, )+
            new_connector: [String; 4],
            draft_dirty: bool,
        }

        impl EditorSnapshot {
            /// 保留模型 XML 的原始包装。serde_json 默认按字典序输出键。
            fn to_json(&self) -> serde_json::Value {
                let mut map = serde_json::Map::new();
                map.insert("model".into(), serde_json::json!({ "xml": self.model.doc().encode() }));
                map.insert("routes".into(), rows_to_json(&self.routes));
                map.insert("lanes".into(), rows_to_json(&self.lanes));
                map.insert("nodes".into(), rows_to_json(&self.nodes));
                $(
                    map.insert(stringify!($table).into(), snapshot_families!(@encode $container, &self.$table));
                    map.insert(stringify!($form).into(), self.$form.to_json());
                )+
                map.insert("new_connector".into(), serde_json::json!(self.new_connector));
                map.insert("draft_dirty".into(), self.draft_dirty.into());
                serde_json::Value::Object(map)
            }

            /// 缺键、错型和坏 XML 报错，未知键忽略。模型脏标志由会话层单独保存。
            fn from_json(value: &serde_json::Value) -> Result<Self, String> {
                let obj = value
                    .as_object()
                    .ok_or_else(|| "会话快照必须是 JSON 对象".to_string())?;
                Ok(Self {
                    model: decode_model(obj)?,
                    routes: decode_rows(obj, "", "routes")?,
                    lanes: decode_rows(obj, "", "lanes")?,
                    nodes: decode_rows(obj, "", "nodes")?,
                    $( $table: snapshot_families!(@decode $container, obj, stringify!($table))?, )+
                    $( $form: decode_row(obj, "", stringify!($form))?, )+
                    new_connector: decode_connector(obj)?,
                    draft_dirty: json_bool(obj, "", "draft_dirty")?,
                })
            }
        }

        /// 编辑会话：模型 + 表族草稿行/新增表单（`[model ...]` 声明生成）+ UI/历史状态。
        struct EditorSession {
            model: NetworkEditModel,
            path: PathBuf,
            /// 当前模型所基于的路网文件指纹（打开/保存/恢复时采集）；原地保存与恢复均按它识别外部修改。
            source_hash: String,
            routes: Vec<RouteRow>,
            lanes: Vec<LaneRow>,
            nodes: Vec<NodeRow>,
            // 15 个顶层表族草稿与新增表单（声明顺序）；`Option<Row>` 族（`rsu` / `trunk_line`）
            // 的 `None` 表示当前路网没有该条。
            $( $table: $container<$row>, )+
            $( $form: $row, )+
            /// 信号配时 XML 导入/导出路径草稿（仅 UI 状态，不入撤销快照）。
            signal_timing_io_path: String,
            /// 车辆路径画布选线：UI 状态（不入撤销快照）。
            car_route_pick: bool,
            /// 画布选线活动父编号；`None` 为起点态，`Some` 为终点态。
            car_route_pick_parent: Option<i32>,
            /// 车辆路径标记画布编辑（拖拽移动 / 右键删除）：UI 状态（不入撤销快照）。
            car_route_marker_edit: bool,
            /// 画布右键新增 RSU：UI 状态（不入撤销快照）。
            canvas_rsu_add: bool,
            /// 画布拖拽节点联动：UI 状态（不入撤销快照）。
            node_edit: bool,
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
                let source_hash = crate::editor_persist::file_fingerprint(path)?;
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
                        type_id: r.type_id.to_string(),
                        up_node_id: r.up_node_id.to_string(),
                        down_node_id: r.down_node_id.to_string(),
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
                        direction: l.direction.clone(),
                        la_function: l.la_function.clone(),
                        emergency: false,
                    })
                    .collect();
                let nodes: Vec<NodeRow> = model.nodes().iter().map(NodeRow::from_edit).collect();
                $(
                    let $table = snapshot_families!(
                        @from_model $container, $row, model, $dm_acc $(children $dm_child_acc)?
                    );
                )+
                let selected_route = model.routes().first().map(|r| r.road_no);
                let baseline = EditorSnapshot {
                    model: model.clone(),
                    routes: routes.clone(),
                    lanes: lanes.clone(),
                    nodes: nodes.clone(),
                    $( $table: $table.clone(), $form: $row::empty(), )+
                    new_connector: ["1".into(), "1".into(), "1".into(), "1".into()],
                    draft_dirty: false,
                };
                Ok(Self {
                    model,
                    path: path.to_path_buf(),
                    source_hash,
                    routes,
                    lanes,
                    nodes,
                    $( $table, $form: $row::empty(), )+
                    signal_timing_io_path: String::new(),
                    car_route_pick: false,
                    car_route_pick_parent: None,
                    car_route_marker_edit: false,
                    canvas_rsu_add: false,
                    node_edit: false,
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
            /// `current` 提供模型、18 类顶层行与 1 类嵌套行草稿、`new_*` 表单和 `draft_dirty`。
            /// `path` 与 `baseline` 来自 payload；
            /// `undo`/`redo` 与内存 `Vec` 同序（栈底 → 栈顶）；`model_dirty` 落到 [`Self::restored_dirty`]。
            /// UI 状态字段一律取默认值（面板选中/搜索/画布选线开关不跨进程保留）。
            fn restored(
                current: EditorSnapshot,
                path: PathBuf,
                source_hash: String,
                baseline: EditorSnapshot,
                undo_stack: Vec<EditorSnapshot>,
                redo_stack: Vec<EditorSnapshot>,
                model_dirty: bool,
            ) -> Self {
                let selected_route = current.model.routes().first().map(|route| route.road_no);
                Self {
                    model: current.model,
                    path,
                    source_hash,
                    routes: current.routes,
                    lanes: current.lanes,
                    nodes: current.nodes,
                    $( $table: current.$table, $form: current.$form, )+
                    signal_timing_io_path: String::new(),
                    car_route_pick: false,
                    car_route_pick_parent: None,
                    car_route_marker_edit: false,
                    canvas_rsu_add: false,
                    node_edit: false,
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
                    $( $table: self.$table.clone(), $form: self.$form.clone(), )+
                    new_connector: self.new_connector.clone(),
                    draft_dirty: self.draft_dirty,
                }
            }

            fn restore(&mut self, snapshot: EditorSnapshot) {
                self.model = snapshot.model;
                self.routes = snapshot.routes;
                self.lanes = snapshot.lanes;
                self.nodes = snapshot.nodes;
                $( self.$table = snapshot.$table; self.$form = snapshot.$form; )+
                self.new_connector = snapshot.new_connector;
                self.draft_dirty = snapshot.draft_dirty;
            }

            /// 从当前模型重建列出的表族草稿（无条件；未列出的族原样保留，含其中的未应用编辑）。
            fn refresh_family_drafts(&mut self, families: &[TableFamily]) {
                let model = self.model.clone();
                $(
                    if families.contains(&TableFamily::$table) {
                        self.$table = snapshot_families!(
                            @from_model $container, $row, model, $dm_acc
                            $(children $dm_child_acc)?
                        );
                    }
                )+
            }

            /// 两个模型之间 DTO 实际变化的表族键（声明顺序）。
            fn changed_families(
                &self,
                before: &NetworkEditModel,
                after: &NetworkEditModel,
            ) -> Vec<&'static str> {
                let mut changed = Vec::new();
                $(
                    if snapshot_families!(
                        @changed $container, before, after, $dm_acc $(children $dm_child_acc)?
                    ) {
                        changed.push(stringify!($table));
                    }
                )+
                changed
            }

            /// 指定表族中尚未应用到当前模型的草稿名（声明顺序）。
            fn pending_changed_families(&self, families: &[&'static str]) -> Vec<&'static str> {
                let mut dirty = Vec::new();
                $(
                    if families.contains(&stringify!($table))
                        && !snapshot_families!(
                            @matches $container, self, $table, $dm_acc
                            $(children $dm_child_acc $($children)+)?
                        )
                    {
                        dirty.push(stringify!($table));
                    }
                )+
                dirty
            }

            /// `DirectRows` 提交成功后按模型前后 DTO 差分对账草稿行：只处理模型实际变化的
            /// 表族；逐行跳过已与模型一致的行（保留其原文），其余行只回写模型实际变化的字段。
            /// 新增尾行由调用方 push、删除由调用方按索引 remove（长度减少时本方法跳过该族）。
            fn reconcile_changed_rows(
                &mut self,
                before: &NetworkEditModel,
                changed: &[&'static str],
            ) {
                $(
                    snapshot_families!(
                        @reconcile $container, self, before, changed, $table, $dm_acc
                        $(children $dm_child_acc $($children)+)?
                    );
                )+
            }

            /// 尚未应用到模型的既有表格行/嵌套行草稿（新表单不算：其默认值非空）。
            fn unapplied_table_drafts(&self) -> Vec<&'static str> {
                let mut dirty = Vec::new();
                $(
                    if !snapshot_families!(
                        @matches $container, self, $table, $dm_acc
                        $(children $dm_child_acc $($children)+)?
                    ) {
                        dirty.push(stringify!($table));
                    }
                )+
                dirty
            }

            /// 保存/另存为前保证表格草稿已应用；否则明确阻止并保留草稿（TD-278）。
            fn ensure_table_drafts_applied(&self) -> Result<(), String> {
                let dirty = self.unapplied_table_drafts();
                if dirty.is_empty() {
                    Ok(())
                } else {
                    Err(format!(
                        "存在未应用的表格草稿（{}）；请先点击行内「应用」或撤销后再保存",
                        dirty.join("、")
                    ))
                }
            }

            /// 会话内容是否与最近保存/打开基线一致（不比较 `draft_dirty` 标记本身）。
            /// 供撤销/重做后判断脏语义：历史栈可能因 `MAX_UNDO_STEPS` 截断，不能靠栈深度推断。
            fn matches_baseline(&self) -> bool {
                if self.model.doc().encode() != self.baseline.model.doc().encode()
                    || self.routes != self.baseline.routes
                    || self.lanes != self.baseline.lanes
                    || self.nodes != self.baseline.nodes
                    || self.new_connector != self.baseline.new_connector
                {
                    return false;
                }
                $(
                    if self.$table != self.baseline.$table
                        || self.$form != self.baseline.$form
                    {
                        return false;
                    }
                )+
                true
            }
        }
    };
    (@matches Vec, $self:ident, $table:ident, $dm_acc:ident children $dm_child_acc:ident $items:ident, $new:ident: $child:ident($child_edit:ident) by $key:ident) => {{
        let current = $self.model.$dm_acc();
        $self.$table.len() == current.len()
            && $self.$table.iter().zip(current.iter()).enumerate().all(|(index, (draft, model))| {
                draft.parse().map_or(false, |parsed| &parsed == model)
                    && draft.$items.len() == $self.model.$dm_child_acc(index).unwrap_or(&[]).len()
                    && draft.$items.iter().zip($self.model.$dm_child_acc(index).unwrap_or(&[])).all(
                        |(child, child_model)| {
                            child.parse().map_or(false, |parsed| &parsed == child_model)
                        },
                    )
            })
    }};
    (@matches Vec, $self:ident, $table:ident, $dm_acc:ident) => {{
        let current = $self.model.$dm_acc();
        $self.$table.len() == current.len()
            && $self.$table.iter().zip(current.iter()).all(|(draft, model)| {
                draft.parse().map_or(false, |parsed| &parsed == model)
            })
    }};
    (@matches Option, $self:ident, $table:ident, $dm_acc:ident) => {{
        match (&$self.$table, $self.model.$dm_acc()) {
            (None, None) => true,
            (Some(draft), Some(model)) => {
                draft.parse().map_or(false, |parsed| &parsed == model)
            }
            _ => false,
        }
    }};
    (@changed Vec, $before:ident, $after:ident, $acc:ident children $child_acc:ident) => {{
        $before.$acc() != $after.$acc()
            || (0..$before.$acc().len().max($after.$acc().len())).any(|index| {
                $before.$child_acc(index).unwrap_or(&[])
                    != $after.$child_acc(index).unwrap_or(&[])
            })
    }};
    (@changed Vec, $before:ident, $after:ident, $acc:ident) => {{
        $before.$acc() != $after.$acc()
    }};
    (@changed Option, $before:ident, $after:ident, $acc:ident) => {{
        $before.$acc() != $after.$acc()
    }};
    (@reconcile Vec, $self:ident, $before:ident, $changed:ident, $table:ident, $acc:ident) => {{
        if $changed.contains(&stringify!($table)) {
            let old_rows = $before.$acc();
            let new_rows = $self.model.$acc();
            if new_rows.len() >= old_rows.len() {
                for (draft, (old, new)) in $self.$table.iter_mut().zip(old_rows.iter().zip(new_rows.iter())) {
                    let already = draft.parse().is_ok_and(|parsed| &parsed == new);
                    if !already {
                        draft.patch_changed(old, new);
                    }
                }
            }
        }
    }};
    (@reconcile Option, $self:ident, $before:ident, $changed:ident, $table:ident, $acc:ident) => {{
        if $changed.contains(&stringify!($table)) {
            if let (Some(old), Some(new), Some(draft)) =
                ($before.$acc(), $self.model.$acc(), $self.$table.as_mut())
            {
                let already = draft.parse().is_ok_and(|parsed| &parsed == new);
                if !already {
                    draft.patch_changed(old, new);
                }
            }
        }
    }};
    (@reconcile Vec, $self:ident, $before:ident, $changed:ident, $table:ident, $acc:ident children $child_acc:ident $items:ident, $new:ident: $child:ident($child_edit:ident) by $key:ident) => {{
        if $changed.contains(&stringify!($table)) {
            let old_parents = $before.$acc();
            let new_parents = $self.model.$acc();
            if new_parents.len() >= old_parents.len() {
                for (index, (draft, (old_parent, new_parent))) in
                    $self.$table.iter_mut().zip(old_parents.iter().zip(new_parents.iter())).enumerate()
                {
                    let already = draft.parse().is_ok_and(|parsed| &parsed == new_parent);
                    if !already {
                        draft.patch_changed(old_parent, new_parent);
                    }
                    let old_children = $before.$child_acc(index).unwrap_or(&[]);
                    let new_children = $self.model.$child_acc(index).unwrap_or(&[]);
                    if new_children.len() >= old_children.len() {
                        for (child, (old_child, new_child)) in
                            draft.$items.iter_mut().zip(old_children.iter().zip(new_children.iter()))
                        {
                            let child_already = child.parse().is_ok_and(|parsed| &parsed == new_child);
                            if !child_already {
                                child.patch_changed(old_child, new_child);
                            }
                        }
                    }
                }
            }
        }
    }};
    (@encode Vec, $value:expr) => { rows_to_json($value) };
    (@encode Option, $value:expr) => { optional_row_to_json($value) };
    (@decode Vec, $obj:expr, $key:expr) => { decode_rows($obj, "", $key) };
    (@from_model Vec, $row:ident, $model:ident, $acc:ident) => {
        $model.$acc().iter().map($row::from_edit).collect::<Vec<$row>>()
    };
    (@from_model Option, $row:ident, $model:ident, $acc:ident) => {
        $model.$acc().map($row::from_edit)
    };
    (@from_model Vec, $row:ident, $model:ident, $acc:ident children $child_acc:ident) => {
        $model.$acc().iter().enumerate().map(|(index, parent)| {
            $row::from_edit(parent, $model.$child_acc(index).unwrap_or(&[]))
        }).collect::<Vec<$row>>()
    };
    (@decode Option, $obj:expr, $key:expr) => { decode_optional_row($obj, "", $key) };
}

snapshot_families! {
    nmv, new_nmv: Vec NmvRow(NmvInputEdit)
        [model nmv_inputs]
        [diff index nmv_inputs i o n
            "非机动车输入 新增 #{}: 路段{} 编号{} 名称{:?} 时间{}..{} 流量{}" (i + 1, n.road_no, n.fino, n.fi_name, n.start_time, n.end_time, n.volume)
            "非机动车输入 删除 #{}: 路段{} 编号{} 名称{:?}" (i + 1, o.road_no, o.fino, o.fi_name)
            "非机动车输入 修改 #{}: {:?} → {:?}" (i + 1, o, n)]
        [cmd list AddNmv UpdateNmv RemoveNmv "非机动车输入"
            add_nmv update_nmv remove_nmv
            add_nmv_input update_nmv_input remove_nmv_input]
        [ui plain "非机动车输入（NMV）" "" "" "road_editor_nmv"
            ui_nmv nmv_action want_add_nmv AddNmv UpdateNmv RemoveNmv
            start_time:40.0, end_time:40.0, road_no:32.0, fino:32.0, fi_name:90.0, volume:45.0]
    {
        start_time: parse_i32("开始时间") = "0",
        end_time: parse_i32("结束时间") = "3600",
        road_no: parse_i32("路段号") = "1",
        fino: parse_i32("编号") = "1",
        fi_name: text = "非机动车输入1",
        volume: parse_i32("流量") = "100",
    }
    car_inputs, new_car_input: Vec CarInputRow(CarInputEdit)
        [model car_inputs]
        [diff custom car_input_diff_lines]
        [cmd list AddCarInput UpdateCarInput RemoveCarInput "车辆输入"
            add_car_input update_car_input remove_car_input
            add_car_input update_car_input remove_car_input]
        [ui collapse "车辆输入（carInputs）" "road_editor_car_inputs"
            "字段：编号 cino / 名称 / 路段 / 节点 / 开始 / 结束 / 流量 / 大车% / 中型% / 小型%" "road_editor_car_input"
            ui_car_inputs car_input_action want_add_car_input AddCarInput UpdateCarInput RemoveCarInput
            cino:34.0, ci_name:80.0, road_no:30.0, node_id:30.0, start_time:40.0, end_time:40.0,
            volume:45.0, big_car_ratio:42.0, mid_car_ratio:42.0, small_car_ratio:42.0]
    {
        cino: parse_i32("车辆输入编号") = "1",
        ci_name: text = "车辆输入1",
        road_no: parse_i32("路段号") = "1",
        node_id: parse_i32("节点号") = "0",
        start_time: parse_f64("开始时间") = "0",
        end_time: parse_f64("结束时间") = "3600",
        volume: parse_f64("流量") = "100",
        big_car_ratio: text = "0%",
        mid_car_ratio: text = "0%",
        small_car_ratio: text = "100%",
    }
    capture_points, new_capture_point: Vec CapturePointRow(CapturePointEdit)
        [model capture_points]
        [diff index capture_points i o n
            "采集点 新增 #{}: dcNo={} 名称{:?} 路段{}/车道{} 位置{}" (i + 1, n.dc_no, n.dc_name, n.road_no, n.lane_no, n.location)
            "采集点 删除 #{}: dcNo={} 名称{:?}" (i + 1, o.dc_no, o.dc_name)
            "采集点 修改 #{}: {:?} → {:?}" (i + 1, o, n)]
        [cmd list AddCapturePoint UpdateCapturePoint RemoveCapturePoint "采集点"
            add_capture_point update_capture_point remove_capture_point
            add_capture_point update_capture_point remove_capture_point]
        [ui collapse "数据采集点（dataCapturePoints）" "road_editor_capture_points"
            "字段：编号 dcNo / 名称 / 位置 / 节点 / 路段 / 车道" "road_editor_capture"
            ui_capture_points capture_point_action want_add_capture_point AddCapturePoint UpdateCapturePoint RemoveCapturePoint
            dc_no:34.0, dc_name:110.0, location:55.0, node_id:34.0, road_no:34.0, lane_no:34.0]
    {
        dc_no: parse_i32("采集点编号") = "1",
        dc_name: text = "采集点1",
        location: parse_f64("位置") = "0",
        node_id: parse_i32("节点号") = "0",
        road_no: parse_i32("路段号") = "1",
        lane_no: parse_i32("车道号") = "1",
    }
    signal_timings, new_signal_timing: Vec SignalTimingRow(SignalTimingEdit)
        [model signal_timings]
        [diff index signal_timings i o n
            "信号配时 新增 #{}: 节点{} 相位{} 名称{:?} 状态{:?} 时长{} 相位差{}" (i + 1, n.node_id, n.phase_no, n.phase_name, n.phase_state, n.phase_duration, n.offset)
            "信号配时 删除 #{}: 节点{} 相位{} 名称{:?}" (i + 1, o.node_id, o.phase_no, o.phase_name)
            "信号配时 修改 #{}: {:?} → {:?}" (i + 1, o, n)]
        [cmd list AddSignalTiming UpdateSignalTiming RemoveSignalTiming "信号配时"
            add_signal_timing update_signal_timing remove_signal_timing
            add_signal_timing update_signal_timing remove_signal_timing]
        [ui body "信号配时（signalTimings）" "road_editor_signal_timings"
            "字段：节点 / 相位 / 名称 / 状态 / 行人状态 / 下一相位 / 时长 / 相位差（只改静态 XML，不改运行期信号）" "road_editor_signal_timing"
            ui_signal_timing_rows signal_timing_action want_add_signal_timing AddSignalTiming UpdateSignalTiming RemoveSignalTiming
            node_id:34.0, phase_no:34.0, phase_name:70.0, phase_state:60.0, ped_phase_state:50.0,
            next_phase:40.0, phase_duration:40.0, offset:40.0]
    {
        node_id: parse_i32("节点号") = "1",
        phase_no: parse_i32("相位号") = "1",
        phase_name: text = "相位1",
        phase_state: text = "GGG",
        ped_phase_state: text = "",
        next_phase: parse_i32("下一相位") = "1",
        phase_duration: parse_i32("相位时长") = "20",
        offset: parse_i32("相位差") = "0",
    }
    car_routes, new_car_route: Vec CarRouteRow(CarRouteEdit)
        [children statics, new_static: StaticCarRouteRow(StaticCarRouteEdit) by car_route_no]
        [model car_routes children static_car_routes]
        [cmd manual AddCarRoute UpdateCarRoute RemoveCarRoute "车辆路径"
            add_car_route update_car_route remove_car_route]
    {
        car_route_no: parse_i32("车辆路径编号") = "1",
        cr_name: text = "车辆路径",
        road_no: parse_i32("起点路段号") = "1",
        location: parse_f64("起点位置") = "0",
        car_class: text = "",
        all_car_type: bool = false,
        node_id: parse_i32("节点号") = "0",
    }
    rsu, new_rsu: Option RsuRow(RsuEdit)
        [model rsu]
        [diff single rsu o n
            "RSU 新增: 名称{:?} 编号{} 位置[{},{}] 半径{} 路段{} 启用{}" (n.name, n.rsu_no, n.x, n.y, n.radius, n.road_no, n.enabled)
            "RSU 删除: 名称{:?} 编号{}" (o.name, o.rsu_no)
            "RSU 修改: {:?} → {:?}" (o, n)]
        [cmd single AddRsu UpdateRsu RemoveRsu " RSU"
            add_rsu update_rsu remove_rsu "当前路网没有 RSU"]
    {
        name: text = "RSU_1",
        rsu_no: parse_i32("RSU 编号") = "1",
        x: parse_f64("RSU x") = "0",
        y: parse_f64("RSU y") = "0",
        radius: parse_f64("RSU 半径") = "200",
        road_no: parse_i32("RSU 路段号") = "1",
        enabled: bool = true,
    }
    greenbelts, new_greenbelt: Vec GreenbeltRow(GreenbeltEdit)
        [model greenbelts]
        [diff index greenbelts i o n
            "绿化带 新增 #{}: num={} 宽度{} 点数{}" (i + 1, n.num, n.greenbelt_width, n.geom.len())
            "绿化带 删除 #{}: num={}" (i + 1, o.num)
            "绿化带 修改 #{}: {:?} → {:?}" (i + 1, o, n)]
        [cmd list AddGreenbelt UpdateGreenbelt RemoveGreenbelt "绿化带"
            add_greenbelt update_greenbelt remove_greenbelt
            add_greenbelt update_greenbelt remove_greenbelt]
        [ui collapse "绿化带（greenbelts）" "road_editor_greenbelts"
            "字段：编号 / 宽度 / 几何（[x,y,z;…]，至少 2 点；只改已知属性，未知 XML 保留）" "road_editor_greenbelt"
            ui_greenbelts greenbelt_action want_add_greenbelt AddGreenbelt UpdateGreenbelt RemoveGreenbelt
            num:40.0, width:50.0, geom:280.0]
    {
        num: parse_i32("绿化带编号") = "1",
        width => greenbelt_width: parse_f64("绿化带宽度") = "3.5",
        geom: parse_geom_text("绿化带") = "[0,0,0;10,0,0]",
    }
    transects, new_transect: Vec TransectRow(TransectEdit)
        [model transects]
        [diff index transects i o n
            "断面 新增 #{}: 路段{} 编号{} 名称{:?} 位置{} 段索引{}" (i + 1, n.road_no, n.transect_no, n.transect_name, n.location, n.section_index)
            "断面 删除 #{}: 路段{} 编号{}" (i + 1, o.road_no, o.transect_no)
            "断面 修改 #{}: {:?} → {:?}" (i + 1, o, n)]
        [cmd list AddTransect UpdateTransect RemoveTransect "断面"
            add_transect update_transect remove_transect
            add_transect update_transect remove_transect]
        [ui collapse "断面（transects）" "road_editor_transects"
            "字段：路段号 / 编号 / 名称 / 位置 / 坐标 / 段索引（只改已知属性，未知 XML 保留）" "road_editor_transect"
            ui_transects transect_action want_add_transect AddTransect UpdateTransect RemoveTransect
            road_no:36.0, transect_no:36.0, name:90.0, location:50.0, coordinates:110.0, section_index:36.0]
    {
        road_no: parse_i32("断面路段号") = "1",
        transect_no: parse_i32("断面编号") = "1",
        name => transect_name: text = "",
        location: parse_f64("断面位置") = "0",
        coordinates: text = "",
        section_index: parse_i32("断面段索引") = "0",
    }
    queue_counters, new_queue_counter: Vec QueueCounterRow(QueueCounterEdit)
        [model queue_counters]
        [diff index queue_counters i o n
            "排队计数器 新增 #{}: id={} 路段{} 编号{} 名称{:?} 位置{} 路口{}" (i + 1, n.id, n.road_no, n.qc_no, n.qc_name, n.location, n.node_id)
            "排队计数器 删除 #{}: id={} 路段{} 编号{}" (i + 1, o.id, o.road_no, o.qc_no)
            "排队计数器 修改 #{}: {:?} → {:?}" (i + 1, o, n)]
        [cmd list AddQueueCounter UpdateQueueCounter RemoveQueueCounter "排队计数器"
            add_queue_counter update_queue_counter remove_queue_counter
            add_queue_counter update_queue_counter remove_queue_counter]
        [ui collapse "排队计数器（queueCounters）" "road_editor_queue_counters"
            "字段：ID / 路段号 / 编号 / 名称 / 位置 / 路口（只改已知属性，未知 XML 保留）" "road_editor_queue_counter"
            ui_queue_counters queue_counter_action want_add_queue_counter AddQueueCounter UpdateQueueCounter RemoveQueueCounter
            id:36.0, road_no:36.0, qc_no:36.0, name:90.0, location:50.0, node_id:36.0]
    {
        id: parse_i32("排队计数器 ID") = "1",
        road_no: parse_i32("排队计数器路段号") = "1",
        qc_no: parse_i32("排队计数器编号") = "1",
        name => qc_name: text = "",
        location: parse_f64("排队计数器位置") = "0",
        node_id: parse_i32("排队计数器路口") = "0",
    }
    expected_speeds, new_expected_speed: Vec ExpectedSpeedRow(ExpectedSpeedEdit)
        [model expected_speeds]
        [diff id expected_speeds id o n
            "期望速度 新增 #{}: id={} 路段{}/车道{} 编号{} 名称{:?} 时间{}..{} 位置{}" (n.id, n.id, n.road_no, n.lane_no, n.es_no, n.es_name, n.start_time, n.end_time, n.location)
            "期望速度 删除 #{}: id={} 路段{}/车道{} 编号{}" (o.id, o.id, o.road_no, o.lane_no, o.es_no)
            "期望速度 修改 #{}: {:?} → {:?}" (n.id, o, n)]
        [cmd list AddExpectedSpeed UpdateExpectedSpeed RemoveExpectedSpeed "期望速度"
            add_expected_speed update_expected_speed remove_expected_speed
            add_expected_speed update_expected_speed remove_expected_speed]
        [ui collapse "期望速度（expectedSpeeds）" "road_editor_expected_speeds"
            "字段：ID / 起-止时间 / 路段 / 车道 / 编号 / 名称 / 位置 / 分布1-6 / 路口（只改已知属性，未知 XML 保留）" "road_editor_expected_speed"
            ui_expected_speeds expected_speed_action want_add_expected_speed AddExpectedSpeed UpdateExpectedSpeed RemoveExpectedSpeed
            id:30.0, start_time:34.0, end_time:34.0, road_no:30.0, lane_no:30.0, es_no:30.0, name:70.0, location:40.0,
            d1:44.0, d2:44.0, d3:44.0, d4:44.0, d5:44.0, d6:44.0, node_id:30.0]
    {
        id: parse_i32("期望速度 ID") = "1",
        start_time: parse_i32("期望速度起始时间") = "0",
        end_time: parse_i32("期望速度结束时间") = "0",
        road_no: parse_i32("期望速度路段号") = "1",
        lane_no: parse_i32("期望速度车道号") = "1",
        es_no: parse_i32("期望速度编号") = "1",
        name => es_name: text = "",
        location: parse_f64("期望速度位置") = "0",
        d1 => es_distribution1: text = "",
        d2 => es_distribution2: text = "",
        d3 => es_distribution3: text = "",
        d4 => es_distribution4: text = "",
        d5 => es_distribution5: text = "",
        d6 => es_distribution6: text = "",
        node_id: parse_i32("期望速度路口") = "0",
    }
    ped_areas, new_ped_area: Vec PedAreaRow(PedAreaEdit)
        [model ped_areas]
        [diff index ped_areas i o n
            "行人区 新增 #{}: id={} 边长{} 位置({},{})" (i + 1, n.id, n.length, n.x, n.y)
            "行人区 删除 #{}: id={}" (i + 1, o.id)
            "行人区 修改 #{}: {:?} → {:?}" (i + 1, o, n)]
        [cmd list AddPedArea UpdatePedArea RemovePedArea "行人区"
            add_ped_area update_ped_area remove_ped_area
            add_ped_area update_ped_area remove_ped_area]
        [ui collapse "行人区（pedAreas）" "road_editor_ped_areas"
            "字段：编号 / 边长 / x / y（`<pedInfos>/<pedAreas>/<area>`，只改已知属性）" "road_editor_ped_area"
            ui_ped_areas ped_area_action want_add_ped_area AddPedArea UpdatePedArea RemovePedArea
            id:40.0, length:60.0, x:70.0, y:70.0]
    {
        id: parse_i32("行人区编号") = "1",
        length: parse_f64("行人区边长") = "10",
        x: parse_f64("行人区 x") = "0",
        y: parse_f64("行人区 y") = "0",
    }
    ped_inputs, new_ped_input: Vec PedInputRow(PedInputEdit)
        [model ped_inputs]
        [diff index ped_inputs i o n
            "行人输入 新增 #{}: 区域{} 路口{} 时间{}..{} 人次{}" (i + 1, n.area_id, n.node_id, n.start_time, n.end_time, n.volume)
            "行人输入 删除 #{}: 区域{} 时间{}..{}" (i + 1, o.area_id, o.start_time, o.end_time)
            "行人输入 修改 #{}: {:?} → {:?}" (i + 1, o, n)]
        [cmd list AddPedInput UpdatePedInput RemovePedInput "行人输入"
            add_ped_input update_ped_input remove_ped_input
            add_ped_input update_ped_input remove_ped_input]
        [ui collapse "行人输入（pedInputs）" "road_editor_ped_inputs"
            "字段：行人区 / 路口 / 起始 / 结束 / 人次（`<pedInfos>/<pedInputs>/<pedInput>`）" "road_editor_ped_input"
            ui_ped_inputs ped_input_action want_add_ped_input AddPedInput UpdatePedInput RemovePedInput
            area_id:40.0, node_id:40.0, start_time:50.0, end_time:50.0, volume:50.0]
    {
        area_id: parse_i32("行人输入行人区") = "1",
        node_id: parse_i32("行人输入路口") = "0",
        start_time: parse_i32("行人输入起始时间") = "0",
        end_time: parse_i32("行人输入结束时间") = "0",
        volume: parse_i32("行人输入人次") = "0",
    }
    zebra_crossings, new_zebra: Vec ZebraRow(ZebraCrossingEdit)
        [model zebra_crossings]
        [diff index zebra_crossings i o n
            "斑马线 新增 #{}: id={} 路口{} 路段{} 连接区域{:?}" (i + 1, n.id, n.node_id, n.road_no, n.connected_areas)
            "斑马线 删除 #{}: id={} 路口{} 路段{}" (i + 1, o.id, o.node_id, o.road_no)
            "斑马线 修改 #{}: {:?} → {:?}" (i + 1, o, n)]
        [cmd list AddZebraCrossing UpdateZebraCrossing RemoveZebraCrossing "斑马线"
            add_zebra_crossing update_zebra_crossing remove_zebra_crossing
            add_zebra_crossing update_zebra_crossing remove_zebra_crossing]
        [ui collapse "斑马线（zebraCrossings）" "road_editor_zebra_crossings"
            "字段：编号 / 路口 / 路段 / 上行灯时长 / 下行灯时长 / 灯色 / 连接区域 / 区域1 / 区域2（空的可选属性写回移除）" "road_editor_zebra"
            ui_zebra zebra_action want_add_zebra AddZebraCrossing UpdateZebraCrossing RemoveZebraCrossing
            id:36.0, node_id:36.0, road_no:36.0, upper:90.0, lower:90.0, light_color:40.0,
            connected_areas:60.0, area1_id:36.0, area2_id:36.0]
    {
        id: parse_i32("斑马线编号") = "1",
        node_id: parse_i32("斑马线路口") = "0",
        road_no: parse_i32("斑马线路段") = "1",
        upper => light_durations_upper: text = "",
        lower => light_durations_lower: text = "",
        light_color: text = "",
        connected_areas: text = "",
        area1_id: parse_i32("斑马线区域1") = "0",
        area2_id: parse_i32("斑马线区域2") = "0",
    }
    trunk_line, new_trunk_line: Option TrunkLineRow(TrunkLineEdit)
        [model trunk_line]
        [diff single trunk_line o n
            "干线 新增: 编号{} 名称{:?} 最小路段{} 最大路段{} 最小里程桩{} 最大里程桩{}" (n.trunk_no, n.trunk_name, n.min_edge_id, n.max_edge_id, n.min_edge_clo, n.max_edge_clo)
            "干线 删除: 编号{} 名称{:?}" (o.trunk_no, o.trunk_name)
            "干线 修改: {:?} → {:?}" (o, n)]
        [cmd single AddTrunkLine UpdateTrunkLine RemoveTrunkLine "干线"
            add_trunk_line update_trunk_line remove_trunk_line "当前路网没有 trunkLine"]
    {
        trunk_no: parse_i32("干线编号") = "1",
        trunk_name: text = "干线",
        max_edge_clo: parse_i32("干线最大里程桩") = "0",
        min_edge_clo: parse_i32("干线最小里程桩") = "0",
        max_edge_id: parse_i32("干线最大路段号") = "0",
        min_edge_id: parse_i32("干线最小路段号") = "0",
    }
    drone_routes, new_drone_route: Vec DroneRouteRow(DroneRouteEdit)
        [model drone_routes]
        [diff index drone_routes i o n
            "无人机航线 新增 #{}: dno={} 名称{:?} 时间{}..{} 起点{:?} 终点{:?} 速度{} 高度{}" (i + 1, n.dno, n.d_name, n.start_time, n.end_time, n.start, n.end, n.speed, n.height)
            "无人机航线 删除 #{}: dno={} 名称{:?}" (i + 1, o.dno, o.d_name)
            "无人机航线 修改 #{}: {:?} → {:?}" (i + 1, o, n)]
        [cmd list AddDroneRoute UpdateDroneRoute RemoveDroneRoute "无人机航线"
            add_drone_route update_drone_route remove_drone_route
            add_drone_route update_drone_route remove_drone_route]
        [ui collapse "无人机航线（droneRoutes）" "road_editor_drone_routes"
            "字段：开始 / 结束 / dno / 名称 / 起点坐标 / 终点坐标 / 速度 / 高度（只改已知属性，未知 XML 保留）" "road_editor_drone_route"
            ui_drone_routes drone_route_action want_add_drone_route AddDroneRoute UpdateDroneRoute RemoveDroneRoute
            start_time:40.0, end_time:40.0, dno:36.0, d_name:90.0, start:80.0, end:80.0, speed:50.0, height:50.0]
    {
        start_time: parse_i32("航线开始时间") = "0",
        end_time: parse_i32("航线结束时间") = "3600",
        dno: parse_i32("无人机编号") = "1",
        d_name: text = "",
        start: text = "",
        end: text = "",
        speed: parse_f64("航线速度") = "0",
        height: parse_f64("航线高度") = "0",
    }
}


/// 撤销历史上限（步）。
const MAX_UNDO_STEPS: usize = 100;


/// 编辑器最近文件上限（条）。

/// 保存按规范 XML 全量重写时的固定说明（面板与保存预览共用，单一来源）。
pub const SAVE_CANONICAL_REWRITE_NOTICE: &str = "说明：保存按规范 XML 全量重写（重新缩进/换行）；未编辑字段的数值文本可能归一化（如 7.0→7）并补空默认属性，仿真语义仅随上方所列变更改变。";

/// 保存前差异预览（`save_as_target=None` 表示覆盖当前路径）。
#[derive(Clone)]
struct SavePreview {
    lines: Vec<String>,
    save_as_target: Option<String>,
    notice: String,
}

/// 两个路径是否指向同一文件。存在的一方用 `canonicalize` 归一（大小写、相对路径、软链），
/// 不存在或不可解析时退回字面比较。
fn same_file_path(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(left), Ok(right)) => left == right,
        _ => a == b,
    }
}

/// 未保存修改被丢弃前需要确认的动作。
#[derive(Debug, Clone, PartialEq, Eq)]
enum DiscardAction {
    Reload,
    Open(PathBuf),
}

/// 网关一次模型提交的策略：把「写前应用手写草稿」与「写后刷新派生草稿」绑定成原子选项。
///
/// 单一枚举经 `commit_model` 内的穷举 `match` 同时拆出四轴（写前应用 / 写前守卫 /
/// 写后刷新 / 行级差分对账），调用方拼不出「不应用手写草稿却按拓扑刷新」这类会静默
/// 丢草稿的组合，也无法把「模型改了表族草稿行却忘记对账」漏掉：直写表族的策略必须
/// 选 [`CommitPolicy::DirectRows`]，由网关按模型前后 DTO 差分统一回写变化字段。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommitPolicy {
    /// 保存前应用：先把 routes/lanes/nodes 草稿填进模型副本，成功后回填路段摘要。
    SaveBackfill,
    /// 车道数调整：先应用手写草稿，成功后重建车道草稿（保留应急内存标志）。
    ApplyLanes,
    /// 连接器新增/重建：先应用手写草稿；成功后**不刷新任何草稿**（连接器不入草稿表）。
    ApplyNone,
    /// 直接改写且不触碰任何草稿表：不应用手写草稿、不做行级对账、不刷新草稿。
    /// 用于模型改动字段不在任何草稿表行内的写入点（连接器删除/生成、应急线属性）。
    DirectNoDraft,
    /// 直接改写表族行：不应用手写草稿；成功后由网关按模型前后 DTO 差分把**实际变化**
    /// 的字段回写到对应草稿行（未变化字段保留草稿原文）。调用方只负责新增/删除行的
    /// push/remove 索引对齐，不再手工镜像级联字段。
    DirectRows,
    /// 拓扑增删/节点联动：先应用手写草稿；成功后重建 routes/nodes/lanes 草稿与模型实际
    /// 变化的表族；受影响族存在未应用草稿则整体拒绝。
    Topology,
    /// 显式整表替换/单值删除：不应用手写草稿；成功后**无条件**从模型重建列出的表族草稿
    /// （不依赖模型前后差分：DTO 相等也覆盖未应用草稿），未列出的族原样保留。
    /// 族键取自 `TableFamily` 枚举（与表族声明同源），拼错族名无法编译。
    DirectOverwrite(&'static [TableFamily]),
}

/// 写前守卫：哪些未应用草稿会阻止提交。
enum CommitGuard {
    /// 不做 pending 检查。
    None,
    /// 模型实际变化的表族有未应用草稿则整体拒绝。
    ChangedFamilies,
}

/// 写后刷新：成功后如何重建派生草稿。
enum DraftRefresh {
    None,
    Lanes,
    RouteBackfill,
    /// 无条件重建列出的表族。
    Families(&'static [TableFamily]),
    /// 重建 routes/nodes/lanes 草稿 + 模型实际变化的表族。
    Topology,
}

/// 模型前后差分得到的受影响表（表族按声明顺序）。
///
/// 刷新/守卫决策由网关按 [`CommitPolicy`] 完成；`routes`/`lanes`/`nodes` 标志与
/// [`Committed::changed`] 仅测试断言读取。
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ChangedTables {
    routes: bool,
    lanes: bool,
    nodes: bool,
    /// 15 个表族中模型 DTO 实际变化的族键（按声明顺序）。
    families: Vec<&'static str>,
}

/// 网关提交结果：闭包业务返回值 + 受影响表。
struct Committed<T> {
    value: T,
    /// 仅测试断言读取（守卫与刷新已由网关按策略完成）。
    #[cfg_attr(not(test), allow(dead_code))]
    changed: ChangedTables,
}

impl EditorSession {
    /// 所有模型写入的唯一入口。
    ///
    /// 顺序固定：按 [`CommitPolicy`] 的穷举表拆出四轴（写前手写草稿应用 / 写前 pending 守卫 /
    /// 写后派生草稿刷新 / 行级差分对账）→ 在模型副本上执行 `op` → 旧模型与副本差分得到
    /// [`ChangedTables`] → 守卫命中即整体拒绝 → 成功才提交副本；`DirectRows` 先按模型前后
    /// 差分对账草稿行字段（仅模型实际变化的族/字段），再按策略刷新派生草稿。`op`、草稿解析、
    /// 差分或守卫任一失败时模型/草稿/撤销状态均不变。
    fn commit_model<T>(
        &mut self,
        policy: CommitPolicy,
        op: impl FnOnce(&mut NetworkEditModel) -> Result<T, String>,
    ) -> Result<Committed<T>, String> {
        // 穷举匹配：新增策略必须同时表态写前应用/守卫/刷新/行级对账，不会漏守卫或拼出丢草稿组合。
        let (apply_drafts, guard, refresh, reconcile) = match policy {
            CommitPolicy::SaveBackfill => {
                (true, CommitGuard::None, DraftRefresh::RouteBackfill, false)
            }
            CommitPolicy::ApplyLanes => (true, CommitGuard::None, DraftRefresh::Lanes, false),
            CommitPolicy::ApplyNone => (true, CommitGuard::None, DraftRefresh::None, false),
            CommitPolicy::DirectNoDraft => (false, CommitGuard::None, DraftRefresh::None, false),
            CommitPolicy::DirectRows => (false, CommitGuard::None, DraftRefresh::None, true),
            CommitPolicy::Topology => (true, CommitGuard::ChangedFamilies, DraftRefresh::Topology, false),
            CommitPolicy::DirectOverwrite(families) => {
                (false, CommitGuard::None, DraftRefresh::Families(families), false)
            }
        };
        let mut next = self.model.clone();
        if apply_drafts {
            apply_drafts_to(&mut next, &self.routes, &self.lanes, &self.nodes)?;
        }
        let value = op(&mut next)?;
        let changed = ChangedTables {
            routes: self.model.routes() != next.routes(),
            lanes: self.model.lanes() != next.lanes(),
            nodes: self.model.nodes() != next.nodes(),
            families: self.changed_families(&self.model, &next),
        };
        match guard {
            CommitGuard::None => {}
            CommitGuard::ChangedFamilies => {
                let pending = self.pending_changed_families(&changed.families);
                if !pending.is_empty() {
                    return Err(format!(
                        "存在未应用的表格草稿（{}）；请先点击行内「应用」或撤销后再执行该操作",
                        pending.join("、")
                    ));
                }
            }
        }
        let old_model = std::mem::replace(&mut self.model, next);
        if reconcile {
            self.reconcile_changed_rows(&old_model, &changed.families);
        }
        match refresh {
            DraftRefresh::None => {}
            DraftRefresh::Lanes => self.refresh_lane_drafts(),
            DraftRefresh::RouteBackfill => self.backfill_route_drafts(),
            DraftRefresh::Families(families) => self.refresh_family_drafts(families),
            DraftRefresh::Topology => {
                let families: Vec<TableFamily> = changed
                    .families
                    .iter()
                    .filter_map(|name| TableFamily::from_name(name))
                    .collect();
                self.refresh_topology_drafts(&families);
            }
        }
        Ok(Committed { value, changed })
    }

    /// 把路由/车道/节点草稿全部应用到模型并回填路段摘要；失败不留任何模型改动。
    fn apply_drafts(&mut self) -> Result<(), String> {
        self.commit_model(CommitPolicy::SaveBackfill, |_| Ok(()))
            .map(|_| ())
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
        let mode = match (self.lane_mode_inner, new_lane_num >= self.lane_count(road_no)) {
            (false, true) => LaneChangeMode::OuterIncrease,
            (false, false) => LaneChangeMode::OuterDecrease,
            (true, true) => LaneChangeMode::InnerIncrease,
            (true, false) => LaneChangeMode::InnerDecrease,
        };
        self.commit_model(CommitPolicy::ApplyLanes, |m| {
            m.set_lane_num_mode(road_no, new_lane_num, mode)
        })
        .map(|committed| committed.value)
    }

    fn lane_count(&self, road_no: i32) -> i32 {
        self.model
            .lanes()
            .iter()
            .filter(|lane| lane.road_no == road_no)
            .count() as i32
    }

    /// 新增一条普通连接器（表单值来自 `new_connector`），成功后选中最末连接器。
    fn add_connector(&mut self) -> Result<(), String> {
        let fields = self.new_connector.clone();
        self.commit_model(CommitPolicy::ApplyNone, |m| {
            m.add_connector(
                parse_i32(&fields[0], "起点路段")?,
                parse_i32(&fields[1], "起点车道")?,
                parse_i32(&fields[2], "终点路段")?,
                parse_i32(&fields[3], "终点车道")?,
            )
        })?;
        self.selected_connector = Some(self.model.connectors().len().saturating_sub(1));
        Ok(())
    }

    /// 删除选中的普通连接器（`linkIndex` 由模型重排）；失败不留任何模型改动。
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
        self.commit_model(CommitPolicy::DirectNoDraft, |m| {
            m.remove_connector(key)
        })?;
        self.selected_connector = None;
        Ok(())
    }

    /// 重算全部普通连接器的 shape/length。
    fn rebuild_connectors(&mut self) -> Result<(), String> {
        self.commit_model(CommitPolicy::ApplyNone, |m| m.rebuild_connectors())
            .map(|_| ())
    }

    /// 为选中连接器的 `nodeId` 生成缺失的普通连接器（经网关，失败不留改动）。
    fn generate_node_connectors(&mut self) -> Result<(i32, usize), String> {
        let index = self
            .selected_connector
            .ok_or("未选中连接器（用其 nodeId 生成）")?;
        let node_id = self
            .model
            .connectors()
            .get(index)
            .ok_or("连接器下标越界")?
            .node_id;
        self.commit_model(CommitPolicy::DirectNoDraft, |m| {
            let added = m.generate_node_connectors(node_id)?;
            if added == 0 {
                return Err(format!("节点 {node_id} 没有缺失的普通连接器"));
            }
            Ok((node_id, added))
        })
        .map(|committed| committed.value)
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
                direction: l.direction.clone(),
                la_function: l.la_function.clone(),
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

    /// 从模型重建路段/节点草稿并刷新车道草稿；仅重建本次模型差分中变化的表族。
    fn refresh_topology_drafts(&mut self, families: &[TableFamily]) {
        self.routes = self
            .model
            .routes()
            .iter()
            .map(|r| RouteRow {
                road_no: r.road_no,
                name: r.name.clone(),
                desp: r.desp.clone(),
                capacity: r.capacity.to_string(),
                width: r.width.to_string(),
                road_level: r.road_level.clone(),
                type_id: r.type_id.to_string(),
                up_node_id: r.up_node_id.to_string(),
                down_node_id: r.down_node_id.to_string(),
                lane_num: r.lane_num.to_string(),
                length: r.length,
                geom: r.geom.clone(),
                geom_dirty: false,
            })
            .collect();
        self.nodes = self.model.nodes().iter().map(NodeRow::from_edit).collect();
        self.refresh_lane_drafts();
        self.refresh_family_drafts(families);
        if self
            .selected_route
            .is_none_or(|road_no| !self.model.routes().iter().any(|r| r.road_no == road_no))
        {
            self.selected_route = self.model.routes().first().map(|r| r.road_no);
        }
    }

    /// 在已应用草稿的模型副本上新增路段，成功后刷新拓扑草稿。
    fn add_route(&mut self, input: RouteCreateInput) -> Result<RouteChangeReport, String> {
        self.commit_model(CommitPolicy::Topology, |m| m.add_route(input))
            .map(|committed| committed.value)
    }

    /// 在已应用草稿的模型副本上删除路段，成功后刷新拓扑草稿。
    fn remove_route(
        &mut self,
        road_no: i32,
        policy: DeletePolicy,
    ) -> Result<RouteChangeReport, String> {
        self.commit_model(CommitPolicy::Topology, |m| {
            m.remove_route(road_no, policy)
        })
        .map(|committed| committed.value)
    }

    /// 在已应用草稿的模型副本上联动节点，成功后刷新拓扑草稿。
    fn move_node_linked(
        &mut self,
        num: i32,
        dx: f64,
        dy: f64,
    ) -> Result<RouteChangeReport, String> {
        self.commit_model(CommitPolicy::Topology, |m| {
            m.move_node_linked(num, dx, dy)
        })
        .map(|committed| committed.value)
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
        // 多次 update_lane 同入一次副本提交：中途失败整体不落盘。
        self.commit_model(CommitPolicy::DirectNoDraft, |m| {
            if emergency {
                m.update_lane(
                    road_no,
                    lane_no,
                    LaneUpdate {
                        input_left_line: Some(line.clone()),
                        input_right_line: Some(line.clone()),
                        ..Default::default()
                    },
                )?;
                if let Some(prev_no) = prev {
                    m.update_lane(
                        road_no,
                        prev_no,
                        LaneUpdate {
                            input_right_line: Some(line.clone()),
                            ..Default::default()
                        },
                    )?;
                }
                if let Some(next_no) = next {
                    m.update_lane(
                        road_no,
                        next_no,
                        LaneUpdate {
                            input_left_line: Some(line.clone()),
                            ..Default::default()
                        },
                    )?;
                }
            } else {
                m.update_lane(
                    road_no,
                    lane_no,
                    LaneUpdate {
                        input_left_line: Some(String::new()),
                        input_right_line: Some(String::new()),
                        ..Default::default()
                    },
                )?;
            }
            Ok(())
        })?;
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
    /// 车辆输入差异的修改分支拆成「时间 / 流量 / 其它」三类子行（`[diff custom]` 手写钩子，T-949R）。
    fn car_input_diff_lines(&self, out: &mut Vec<String>) {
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
    }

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
                ("类型", &base.type_id, &cur.type_id),
                ("上游节点", &base.up_node_id, &cur.up_node_id),
                ("下游节点", &base.down_node_id, &cur.down_node_id),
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
                ("方向", &base.direction, &cur.direction),
                ("laFunction", &base.la_function, &cur.la_function),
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
        // 表族增删改差异行由 `[diff ...]` 声明生成（顺序 = 声明顺序）；车辆路径父子表仍手写。
        self.table_diff_lines(&mut out);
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
        self.ensure_source_unchanged()?;
        self.ensure_table_drafts_applied()?;
        self.apply_drafts()?;
        let path = self.path.clone();
        self.model.save_and_validate(&path)?;
        self.commit_saved(path)
    }

    fn save_as(&mut self, target: &str) -> Result<PathBuf, String> {
        let target = target.trim();
        if target.is_empty() {
            return Err("另存为路径不能为空".into());
        }
        // 「另存为」不是覆盖当前文件的通道：目标与当前路径相同时，`save()` 的外部修改守卫
        // 被整条绕过（而被拦时的提示正是「请另存为新路径」），实际把外部新版直接盖掉。
        if same_file_path(Path::new(target), &self.path) {
            return Err("另存为目标与当前打开的文件相同：请换新路径，或直接点保存".into());
        }
        self.ensure_table_drafts_applied()?;
        self.apply_drafts()?;
        let path = PathBuf::from(target);
        self.model.save_and_validate(&path)?;
        self.path = path.clone();
        self.commit_saved(path)
    }

    /// 保存成功后的会话收口（`save` / `save_as` 共用）：刷新源文件指纹、清脏标记、清撤销栈。
    ///
    /// 这两条保存路径此前各自重复这段序列；新增一个「保存成功后必须清」的状态时漏一处
    /// 就会出现两条路行为不一致。
    fn commit_saved(&mut self, path: PathBuf) -> Result<PathBuf, String> {
        self.source_hash = crate::editor_persist::file_fingerprint(&path)?;
        self.draft_dirty = false;
        self.restored_dirty = false;
        self.reset_history();
        Ok(path)
    }

    fn remove_rsu(&mut self) -> Result<(), String> {
        self.commit_model(CommitPolicy::DirectOverwrite(&[TableFamily::rsu]), |m| {
            m.remove_rsu()
        })
        .map(|_| ())
    }

    /// 删除干线；删除后按模型重建草稿（前面还有有效 `<trunkLine>` 时接任）。
    fn remove_trunk_line(&mut self) -> Result<(), String> {
        self.commit_model(CommitPolicy::DirectOverwrite(&[TableFamily::trunk_line]), |m| {
            m.remove_trunk_line()
        })
        .map(|_| ())
    }

    /// 从给定路径读取原版格式信号配时 XML（明文或 base64）并整体替换当前表；
    /// 失败不修改模型/草稿（走网关副本提交，显式替换覆盖本族未应用草稿）。
    fn import_signal_timing_xml_from_path(&mut self, path: &str) -> Result<usize, String> {
        let path = path.trim();
        if path.is_empty() {
            return Err("导入路径不能为空".into());
        }
        let text = std::fs::read_to_string(path)
            .map_err(|err| format!("读取配时 XML 失败 {path:?}: {err}"))?;
        self.commit_model(CommitPolicy::DirectOverwrite(&[TableFamily::signal_timings]), |m| {
            m.import_signal_timings_xml(&text)
        })
        .map(|committed| committed.value)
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

    /// 把车辆路径标记移到给定路段与里程：父标记只改 `roadNo`/`location`，
    /// 静态标记只改 `desRoadNo`/`location`，同时同步草稿行的这两个字段（其它字段与原文不动）。
    /// 值未变返回 `Ok(false)`；越界等错误返回 `Err` 且不改模型/草稿。
    fn update_car_route_marker(
        &mut self,
        marker: CarRouteMarkerRef,
        road_no: i32,
        location: f64,
    ) -> Result<bool, String> {
        match marker.static_index {
            None => {
                let current = self
                    .model
                    .car_routes()
                    .get(marker.parent_index)
                    .cloned()
                    .ok_or_else(|| format!("车辆路径索引越界: {}", marker.parent_index))?;
                if current.road_no == road_no && current.location == location {
                    return Ok(false);
                }
                if self.car_routes.get(marker.parent_index).is_none() {
                    return Err(format!("车辆路径草稿行越界: {}", marker.parent_index));
                }
                let mut edit = current;
                edit.road_no = road_no;
                edit.location = location;
                self.commit_model(CommitPolicy::DirectRows, |m| {
                    m.update_car_route(marker.parent_index, edit)
                })?;
                Ok(true)
            }
            Some(static_index) => {
                let current = self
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
                if self
                    .car_routes
                    .get(marker.parent_index)
                    .and_then(|parent| parent.statics.get(static_index))
                    .is_none()
                {
                    return Err(format!(
                        "静态车辆路径草稿行越界: 父 {} 下第 {static_index} 条",
                        marker.parent_index
                    ));
                }
                let mut edit = current;
                edit.des_road_no = road_no;
                edit.location = location;
                self.commit_model(CommitPolicy::DirectRows, |m| {
                    m.update_static_car_route(marker.parent_index, static_index, edit)
                })?;
                Ok(true)
            }
        }
    }

    /// 画布选线的一次落点：`parent_no = None` 新建车辆路径起点，`Some(父编号)` 在该父下追加
    /// 静态路径并按 [`redistribute_static_volumes`] 重分配同父全部静态路径的 `volume`。
    ///
    /// 模型写入经网关一次提交；成功后同步草稿行（保留其它行原文与未应用编辑）。
    /// `down_node_id` 是新父路径的 `nodeId`（新建起点分支使用）。
    fn pick_car_route_endpoint(
        &mut self,
        parent_no: Option<i32>,
        road_no: i32,
        location: f64,
        down_node_id: i32,
    ) -> Result<CarRoutePickOutcome, String> {
        match parent_no {
            Some(parent_no) => {
                let parent_model_idx = self
                    .model
                    .car_routes()
                    .iter()
                    .position(|parent| parent.car_route_no == parent_no)
                    .ok_or_else(|| format!("活动车辆路径不存在: {parent_no}"))?;
                if self.car_routes.get(parent_model_idx).is_none() {
                    return Err(format!("车辆路径 {parent_no} 未同步到草稿表"));
                }
                let parent_edit = self.model.car_routes()[parent_model_idx].clone();
                let static_no = self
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
                self.commit_model(CommitPolicy::DirectRows, |m| {
                    m.add_static_car_route(parent_model_idx, edit.clone())?;
                    let count = m.static_car_routes(parent_model_idx).unwrap_or(&[]).len();
                    let volumes = redistribute_static_volumes(count);
                    for (i, volume) in volumes.iter().enumerate() {
                        let current = m
                            .static_car_routes(parent_model_idx)
                            .and_then(|routes| routes.get(i))
                            .cloned()
                            .ok_or_else(|| {
                                format!("静态车辆路径索引越界: 父 {parent_no} 第 {i} 条")
                            })?;
                        if current.volume != *volume {
                            let mut updated = current;
                            updated.volume = *volume;
                            m.update_static_car_route(parent_model_idx, i, updated)?;
                        }
                    }
                    Ok(())
                })?;
                // 网关已按模型差分回写既有子行的变化字段；新追加子行以模型新行为准（含重分配后的 volume）。
                let new_row = self
                    .model
                    .static_car_routes(parent_model_idx)
                    .and_then(|routes| routes.last())
                    .cloned()
                    .ok_or_else(|| format!("静态车辆路径草稿行缺失: 父 {parent_no} 新子行"))?;
                self.car_routes[parent_model_idx]
                    .statics
                    .push(StaticCarRouteRow::from_edit(&new_row));
                Ok(CarRoutePickOutcome::AddedStatic {
                    car_route_no: parent_no,
                    static_car_route_no: static_no,
                })
            }
            None => {
                let car_route_no = self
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
                    node_id: down_node_id,
                };
                self.commit_model(CommitPolicy::DirectRows, |m| {
                    m.add_car_route(edit.clone())
                })?;
                self.car_routes.push(CarRouteRow::from_edit(&edit, &[]));
                Ok(CarRoutePickOutcome::Started { car_route_no })
            }
        }
    }

    fn add_car_route(&mut self) -> Result<(), String> {
        let edit = self.new_car_route.parse()?;
        self.commit_model(CommitPolicy::DirectRows, |m| {
            m.add_car_route(edit.clone())
        })?;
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
        let new_no = edit.car_route_no;
        self.commit_model(CommitPolicy::DirectRows, |m| {
            m.update_car_route(index, edit)
        })?;
        let row = &mut self.car_routes[index];
        row.car_route_no = new_no.to_string();
        if old_no != new_no {
            // 静态子行的 car_route_no 级联与父行其它字段由网关按模型差分统一回写；
            // 这里只跟随草稿表单与画布选线状态（非表族草稿字段）。
            row.new_static.car_route_no = new_no.to_string();
            if self.car_route_pick_parent == Some(old_no) {
                self.car_route_pick_parent = Some(new_no);
            }
        }
        Ok(())
    }

    fn remove_car_route(&mut self, index: usize) -> Result<(), String> {
        let removed_no = self.model.car_routes().get(index).map(|route| route.car_route_no);
        self.commit_model(CommitPolicy::DirectRows, |m| {
            m.remove_car_route(index)
        })?;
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
        self.commit_model(CommitPolicy::DirectRows, |m| {
            m.add_static_car_route(car_route_index, edit)
        })?;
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
        self.commit_model(CommitPolicy::DirectRows, |m| {
            m.update_static_car_route(car_route_index, static_index, edit)
        })
        .map(|_| ())
    }

    fn remove_static_car_route(
        &mut self,
        car_route_index: usize,
        static_index: usize,
    ) -> Result<(), String> {
        self.commit_model(CommitPolicy::DirectRows, |m| {
            m.remove_static_car_route(car_route_index, static_index)
        })?;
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
            type_id: Some(parse_i32(&row.type_id, "路段 typeId")?),
            up_node_id: Some(parse_i32(&row.up_node_id, "上游节点")?),
            down_node_id: Some(parse_i32(&row.down_node_id, "下游节点")?),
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
            direction: Some(row.direction.clone()),
            la_function: Some(row.la_function.clone()),
            ..Default::default()
        };
        model.update_lane(row.road_no, row.lane_no, update)?;
    }
    Ok(())
}

fn remove_route_message(road_no: i32, report: &RouteChangeReport) -> String {
    let mut message = format!("已删除路段 {road_no}");
    if !report.cascaded.is_empty() {
        message.push_str("；级联: ");
        message.push_str(&report.cascaded.join("、"));
    }
    if !report.warnings.is_empty() {
        message.push_str("；");
        message.push_str(&report.warnings.join("；"));
    }
    message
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

/// 画布拾取节点：返回距 `pointer` 最近且在 `radius` 像素内的节点号。
pub fn pick_node(
    camera: &Camera,
    rect: egui::Rect,
    nodes: &[(i32, [f64; 2])],
    pointer: egui::Pos2,
    radius: f32,
) -> Option<i32> {
    let mut best: Option<(i32, f32)> = None;
    for (num, position) in nodes {
        if !(position[0].is_finite() && position[1].is_finite()) {
            continue;
        }
        let screen = camera.world_to_screen(*position, rect);
        let distance = screen.distance(pointer);
        if distance <= radius && best.is_none_or(|(_, best_d)| distance < best_d) {
            best = Some((*num, distance));
        }
    }
    best.map(|(num, _)| num)
}

/// 画布框选：返回屏幕矩形（按下点到当前点）内的节点号，按升序。
pub fn pick_nodes_in_rect(
    camera: &Camera,
    rect: egui::Rect,
    nodes: &[(i32, [f64; 2])],
    from: egui::Pos2,
    to: egui::Pos2,
) -> Vec<i32> {
    let min = egui::pos2(from.x.min(to.x), from.y.min(to.y));
    let max = egui::pos2(from.x.max(to.x), from.y.max(to.y));
    let mut out: Vec<i32> = nodes
        .iter()
        .filter_map(|(num, position)| {
            if !(position[0].is_finite() && position[1].is_finite()) {
                return None;
            }
            let screen = camera.world_to_screen(*position, rect);
            (screen.x >= min.x && screen.x <= max.x && screen.y >= min.y && screen.y <= max.y)
                .then_some(*num)
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// 画布叠加节点圆点与编号（节点拖拽联动时使用草稿坐标）。
pub fn draw_node_overlay(
    painter: &egui::Painter,
    camera: &Camera,
    rect: egui::Rect,
    nodes: &[(i32, [f64; 2])],
    active: Option<i32>,
) {
    for (num, position) in nodes {
        if !(position[0].is_finite() && position[1].is_finite()) {
            continue;
        }
        let center = camera.world_to_screen(*position, rect);
        let is_active = active == Some(*num);
        let radius = if is_active { 8.0 } else { 6.0 };
        let fill = if is_active {
            egui::Color32::from_rgb(120, 220, 255)
        } else {
            egui::Color32::from_rgb(24, 26, 31)
        };
        painter.circle_filled(center, radius, fill);
        painter.circle_stroke(
            center,
            radius,
            egui::Stroke::new(1.5, egui::Color32::from_rgb(160, 230, 255)),
        );
        painter.text(
            center + egui::vec2(9.0, -9.0),
            egui::Align2::LEFT_BOTTOM,
            format!("{num}"),
            egui::FontId::proportional(12.0),
            egui::Color32::from_rgb(160, 230, 255),
        );
    }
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
    crate::geom::length_strict(points).filter(|total| *total > 0.0)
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

/// 画布右键的动作优先级（TD-249）。
///
/// 优先级即语义：① 画布新增路段 ② 画布选线（右键创建起点/终点）③ 标记删除 ④ 新增 RSU。
/// 判定收在 [`RoadEditor::canvas_right_click`]，`canvas_interaction.rs` 只按返回的动作执行拾取，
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
    /// 画布两点新增路段。
    AddRoute,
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
    /// 编辑事务 seam：UI 帧合并状态与三个拖拽槽。
    edits: EditTransactions,
    /// 新增路段表单（UI 草稿）。
    new_route: RouteCreateForm,
    /// 待确认的级联删除路段（road_no, 阻断原因）。
    pending_route_delete: Option<(i32, String)>,
    /// 画布新增路段的起点，第二次右键完成两点折线。
    canvas_route_start: Option<[f64; 2]>,
    canvas_route_mode: bool,
    /// 脏关闭确认状态（保存预览/丢弃确认之外的第三类模态确认，统一收在编辑器内）。
    close_intent: Option<EditorCloseIntent>,
    /// 操作历史（最新在前，上限 `HISTORY_LIMIT`；成功变更的命令记中文标签）。
    history: Vec<String>,
    /// 会话编辑代号：每次 `mark_persist_pending` 自增（ADR-19 防抖持久化）。
    /// 「有待写盘的会话变更」由 `edit_revision != persisted_revision` 派生，
    /// 不再维护独立的布尔标记位（TD-243：去掉第二份真相）。
    edit_revision: u64,
    /// 最近一次清待写（写盘/删除/恢复成功）时的编辑代号。
    persisted_revision: u64,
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
            edits: EditTransactions::default(),
            new_route: RouteCreateForm::default(),
            pending_route_delete: None,
            canvas_route_start: None,
            canvas_route_mode: false,
            close_intent: None,
            history: Vec::new(),
            edit_revision: 0,
            persisted_revision: 0,
            persist_due_since: None,
            persist_first_pending: None,
            session_file_override: None,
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
                self.reset_ui_after_install();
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

    /// 安装新会话后统一复位编辑器 UI 瞬态（`open_path` 与启动恢复共用）。
    ///
    /// 此前恢复路径 [`RoadEditor::restore_from`] 手工复位一份更短的清单：新增
    /// `pending_route_delete` / `new_route` / `DragSlot::Node` 后两处已经漂移
    /// （恢复后会留下陈旧确认窗或拖拽槽）。现在只有一个清单。
    pub(super) fn reset_ui_after_install(&mut self) {
        self.save_preview = None;
        self.pending_discard = None;
        self.pending_route_delete = None;
        self.canvas_route_start = None;
        self.canvas_route_mode = false;
        self.reset_drags();
        self.new_route = RouteCreateForm::default();
        if let Some(session) = self.session.as_ref() {
            self.new_route.road_no = session.model.next_route_no().to_string();
        }
        self.close_intent = None;
    }

    /// 记录最近编辑路径：策略归 [`crate::prefs::push_recent`]。
    fn record_recent(&mut self, path: &Path) {
        crate::prefs::push_recent(&mut self.recent, &path.display().to_string());
    }

    /// 最近编辑过的路网路径（最新在前，最多 8 条）。
    pub fn recent_files(&self) -> &[String] {
        &self.recent
    }

    /// 用持久化的「最近编辑」列表播种（启动加载偏好时调用）：判据归 [`crate::prefs::normalize_recent`]。
    pub fn seed_recent(&mut self, items: &[String]) {
        self.recent = crate::prefs::normalize_recent(items);
    }

    /// 打开一条最近文件（直接打开；UI 层在脏状态下会先弹确认）。
    pub fn open_recent(&mut self, path: &Path) -> Result<(), String> {
        self.open_path(path)
    }


    /// 在编辑器会话上执行一次原子编辑（立即撤销时机、不记历史）：薄壳委托 [`Self::run_edit`]。
    /// 唯一生产调用方是 `remove_geometry_point`；保留作薄兼容壳以免调用点与测试扩散。
    fn transact<T>(
        &mut self,
        op: impl FnOnce(&mut EditorSession) -> Result<T, String>,
        message: impl FnOnce(&T) -> Option<String>,
    ) -> Result<T, String> {
        self.run_edit(
            TxnTiming::Immediate,
            None,
            |session| op(session).map(Edit::changed),
            message,
        )
        .map(|committed| committed.value)
    }

    /// 执行表格类增删改（NMV / 车辆输入 / 采集点 / 信号配时 / 车辆路径静态子行）并记录错误；
    /// 成功由 `run_edit(Frame)` 记历史/标待写并返回 `mutated`（UI 帧末合并为一步撤销）。
    fn apply_table_command(
        &mut self,
        label: &'static str,
        op: impl FnOnce(&mut EditorSession) -> Result<(), String>,
    ) -> CommandOutcome {
        let had_session = self.session.is_some();
        match self.run_edit(
            TxnTiming::Frame,
            Some(label),
            |session| op(session).map(Edit::changed),
            |_| None,
        ) {
            Ok(committed) => CommandOutcome {
                mutated: committed.changed,
                history_recorded: committed.changed,
                ..Default::default()
            },
            Err(err) => {
                if !had_session {
                    self.error = Some(err);
                }
                CommandOutcome::default()
            }
        }
    }

    /// 执行一条 UI 命令并记录操作历史（仅成功变更的命令进入历史）。
    ///
    /// 已由编辑事务 seam 记过历史/待写的命令（`history_recorded`）不重复记；生命周期命令
    /// （撤销/重做/保存等）保留原有判定。命令 outcome 同时计入当前 UI 帧的合并状态。
    fn apply_command(&mut self, command: EditorCommand) -> CommandOutcome {
        let label = command.history_label();
        let undo_or_redo = matches!(command, EditorCommand::Undo | EditorCommand::Redo);
        let outcome = self.apply_command_inner(command);
        if !outcome.history_recorded && (outcome.mutated || (undo_or_redo && outcome.history_barrier))
        {
            self.record_history(label);
            self.mark_persist_pending();
        }
        self.note_command_outcome(outcome.mutated, outcome.history_barrier);
        outcome
    }

    /// 立即事务回执 → 命令 outcome（`mutated = changed`，`history_barrier = immediate && changed`）。
    fn immediate_outcome<T>(result: &Result<txn::Committed<T>, String>) -> CommandOutcome {
        match result {
            Ok(committed) => CommandOutcome {
                mutated: committed.changed,
                history_barrier: committed.changed && committed.immediate,
                history_recorded: committed.changed,
                ..Default::default()
            },
            Err(_) => CommandOutcome::default(),
        }
    }

    /// 执行一条 UI 命令：把绘制层与撤销/消息/错误状态机分离，便于无窗口测试直接驱动。
    fn apply_command_inner(&mut self, command: EditorCommand) -> CommandOutcome {
        let label = command.history_label();
        if let Some(outcome) = self.apply_table_family_command(&command, label) {
            return outcome;
        }
        match command {
            EditorCommand::Undo => {
                if self.undo() {
                    CommandOutcome {
                        action: Some(RoadEditorAction::SyncLaneEmergency(
                            self.emergency_states(),
                        )),
                        history_barrier: true,
                        mutated: false,
                        history_recorded: false,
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
                        history_recorded: false,
                    }
                } else {
                    CommandOutcome::default()
                }
            }
            EditorCommand::ChangeLaneNum { road_no, delta } => {
                match self.change_lane_num_txn(road_no, delta, Some(label)) {
                    Ok(changed) => CommandOutcome {
                        history_barrier: changed,
                        mutated: changed,
                        history_recorded: changed,
                        ..Default::default()
                    },
                    Err(_) => CommandOutcome::default(),
                }
            }
            EditorCommand::AddRoute => {
                let input = match self.parse_new_route() {
                    Ok(input) => input,
                    Err(err) => {
                        self.error = Some(err);
                        return CommandOutcome::default();
                    }
                };
                let road_no = input.road_no;
                let result = self.run_edit(
                    TxnTiming::Immediate,
                    Some(label),
                    |s| s.add_route(input).map(Edit::changed),
                    |report| {
                        let mut msg = format!("已新增路段 {road_no}");
                        if !report.warnings.is_empty() {
                            msg.push_str("；");
                            msg.push_str(&report.warnings.join("；"));
                        }
                        Some(msg)
                    },
                );
                let outcome = Self::immediate_outcome(&result);
                if result.is_ok() {
                    self.new_route = RouteCreateForm::default();
                    if let Some(session) = self.session.as_ref() {
                        self.new_route.road_no = session.model.next_route_no().to_string();
                    }
                }
                outcome
            }
            EditorCommand::RequestRemoveRoute(road_no) => {
                let result = self.run_edit(
                    TxnTiming::Immediate,
                    Some(label),
                    |s| {
                        s.remove_route(road_no, DeletePolicy::BlockOnDependents)
                            .map(Edit::changed)
                    },
                    |report| Some(remove_route_message(road_no, report)),
                );
                let outcome = Self::immediate_outcome(&result);
                match result {
                    Ok(_) => {
                        self.pending_route_delete = None;
                    }
                    Err(err) => {
                        if err.contains("仍被引用") {
                            self.pending_route_delete = Some((road_no, err));
                        } else {
                            self.pending_route_delete = None;
                        }
                    }
                }
                outcome
            }
            EditorCommand::ConfirmRemoveRoute(road_no) => {
                let result = self.run_edit(
                    TxnTiming::Immediate,
                    Some(label),
                    |s| s.remove_route(road_no, DeletePolicy::Cascade).map(Edit::changed),
                    |report| Some(remove_route_message(road_no, report)),
                );
                self.pending_route_delete = None;
                Self::immediate_outcome(&result)
            }
            EditorCommand::SelectConnector(index) => {
                if let Some(session) = self.session.as_mut() {
                    session.selected_connector = Some(index);
                }
                CommandOutcome::default()
            }
            EditorCommand::AddConnector => {
                let result = self.run_edit(
                    TxnTiming::Immediate,
                    Some(label),
                    |s| s.add_connector().map(Edit::changed),
                    |_| Some("已新增连接器".into()),
                );
                Self::immediate_outcome(&result)
            }
            EditorCommand::RemoveConnector => {
                let result = self.run_edit(
                    TxnTiming::Immediate,
                    Some(label),
                    |s| s.remove_selected_connector().map(Edit::changed),
                    |_| Some("已删除连接器（linkIndex 已重排）".into()),
                );
                Self::immediate_outcome(&result)
            }
            EditorCommand::RebuildConnectors => {
                let result = self.run_edit(
                    TxnTiming::Immediate,
                    Some(label),
                    |s| s.rebuild_connectors().map(Edit::changed),
                    |_| Some("已重建全部连接器 shape/length".into()),
                );
                Self::immediate_outcome(&result)
            }
            EditorCommand::GenerateNodeConnectors => {
                let result = self.run_edit(
                    TxnTiming::Immediate,
                    Some(label),
                    |s| s.generate_node_connectors().map(Edit::changed),
                    |(node_id, added)| Some(format!("已为节点 {node_id} 生成 {added} 条连接器")),
                );
                Self::immediate_outcome(&result)
            }
            EditorCommand::ToggleEmergency(index) => {
                if self.session.is_none() {
                    self.error = Some("尚未打开路网".into());
                    return CommandOutcome::default();
                }
                let result = self.run_edit(
                    TxnTiming::Frame,
                    Some(label),
                    |s| s.toggle_emergency(index).map(Edit::changed),
                    |_| None,
                );
                match result {
                    Ok(committed) => {
                        let (edge, lane, emergency) = committed.value;
                        CommandOutcome {
                            action: Some(RoadEditorAction::SetLaneEmergency {
                                edge,
                                lane,
                                emergency,
                            }),
                            history_barrier: false,
                            mutated: committed.changed,
                            history_recorded: committed.changed,
                        }
                    }
                    Err(_) => CommandOutcome::default(),
                }
            }
            EditorCommand::ImportSignalTimingXml(path) => {
                let result = self.run_edit(
                    TxnTiming::Immediate,
                    Some(label),
                    |s| s.import_signal_timing_xml_from_path(&path).map(Edit::changed),
                    |count| Some(format!("已导入信号配时 {count} 条")),
                );
                Self::immediate_outcome(&result)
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
            EditorCommand::AddStaticCarRoute(parent) => {
                self.apply_table_command(label, |s| s.add_static_car_route(parent))
            }
            EditorCommand::UpdateStaticCarRoute(parent, index) => {
                self.apply_table_command(label, |s| s.update_static_car_route(parent, index))
            }
            EditorCommand::RemoveStaticCarRoute(parent, index) => {
                self.apply_table_command(label, |s| s.remove_static_car_route(parent, index))
            }
            EditorCommand::RequestSavePreview => {
                self.save_preview = Some(SavePreview {
                    lines: self.diff_lines(),
                    save_as_target: None,
                    notice: SAVE_CANONICAL_REWRITE_NOTICE.to_string(),
                });
                self.message = None;
                self.error = None;
                CommandOutcome::default()
            }
            EditorCommand::RequestSaveAsPreview(target) => {
                if target.trim().is_empty() {
                    let _ = self.save_as_to(&target);
                } else if self
                    .session
                    .as_ref()
                    .is_some_and(|session| same_file_path(Path::new(target.trim()), &session.path))
                {
                    // 打开文件时「另存为」框会预填当前路径：不改字段直接点，必须先在这里
                    // 拒绝，而不是先弹一个「目标已存在，确认后将被覆盖」再反悔。
                    self.error =
                        Some("另存为目标与当前打开的文件相同：请换新路径，或直接点保存".to_string());
                    self.message = None;
                } else {
                    // 既存目标要在确认框里点名：另存为是「写一份新文件」，覆盖既有文件
                    // 必须是用户看得见的选择。
                    let exists = Path::new(target.trim()).exists();
                    let notice = if exists {
                        format!("{SAVE_CANONICAL_REWRITE_NOTICE} 目标文件已存在，确认后将被覆盖。")
                    } else {
                        SAVE_CANONICAL_REWRITE_NOTICE.to_string()
                    };
                    self.save_preview = Some(SavePreview {
                        lines: self.diff_lines(),
                        save_as_target: Some(target),
                        notice,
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
                // 预览是请求瞬间冻结的差异，而预览窗不是真模态：表格单元格、车道按钮与画布
                // 拖拽在它开着时仍可操作。确认前重算一次，内容变了就不写盘——否则落盘里会有
                // 一处从未出现在任何差异中的改动，而另存为时这是唯一一次核对新文件的机会。
                let current = self.diff_lines();
                if current != preview.lines {
                    self.save_preview = Some(SavePreview {
                        lines: current,
                        ..preview
                    });
                    self.error = Some(
                        "预览打开后编辑内容又发生变化：已按当前状态刷新差异，请重新核对后确认"
                            .to_string(),
                    );
                    return CommandOutcome::default();
                }
                let result = match preview.save_as_target.as_deref() {
                    Some(target) => self.save_as_to(target),
                    None => self.save(),
                };
                match result {
                    Ok(path) => CommandOutcome {
                        action: Some(RoadEditorAction::Reload(path)),
                        history_barrier: true,
                        mutated: true,
                        history_recorded: false,
                    },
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
                    self.reset_drag(DragSlot::Geometry);
                    CommandOutcome {
                        action: opened.map(RoadEditorAction::Reload),
                        history_barrier: true,
                        mutated: false,
                        history_recorded: false,
                    }
                } else {
                    CommandOutcome::default()
                }
            }
            EditorCommand::CancelDiscard => {
                self.cancel_discard();
                CommandOutcome::default()
            }
            _ => unreachable!("表族命令应由 apply_table_family_command 分派"),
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
                        // 旧快照文件清掉。重载失败时保留可恢复草稿并显式报错，不得宣告放弃成功。
                        let source = self.session.as_ref().map(|s| s.path.clone());
                        match self.reload() {
                            Ok(()) => Some(EditorCloseOutcome::HidePanel { reload: None }),
                            Err(err) => {
                                self.error = Some(match source {
                                    Some(path) => format!(
                                        "放弃修改失败：无法重新载入 {}：{err}",
                                        path.display()
                                    ),
                                    None => format!("放弃修改失败：{err}"),
                                });
                                None
                            }
                        }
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

    /// 解析新增路段表单（不修改模型）。
    fn parse_new_route(&self) -> Result<RouteCreateInput, String> {
        let form = &self.new_route;
        let lane_widths = if form.lane_widths.trim().is_empty() {
            Vec::new()
        } else {
            form.lane_widths
                .split(',')
                .map(|part| parse_f64(part.trim(), "新增路段车道宽度"))
                .collect::<Result<Vec<_>, _>>()?
        };
        Ok(RouteCreateInput {
            road_no: parse_i32(&form.road_no, "新增路段编号")?,
            capacity: parse_i32(&form.capacity, "新增路段通行能力")?,
            name: form.name.clone(),
            desp: form.desp.clone(),
            road_level: form.road_level.clone(),
            type_id: parse_i32(&form.type_id, "新增路段 typeId")?,
            up_node_id: parse_i32(&form.up_node_id, "新增路段上游节点")?,
            down_node_id: parse_i32(&form.down_node_id, "新增路段下游节点")?,
            lane_num: parse_i32(&form.lane_num, "新增路段车道数")?,
            lane_widths,
            lane_speed: parse_f64(&form.lane_speed, "新增路段车道速度")?,
            geom: parse_geom_text(&form.geom, "新增路段 geom")?,
        })
    }

    /// 节点拖拽联动开关（仅画布拖拽触发；表格编辑不联动）。
    pub fn node_edit_enabled(&self) -> bool {
        self.session.as_ref().is_some_and(|session| session.node_edit)
    }

    /// 节点草稿坐标（用于画布拾取与叠加绘制）。
    pub fn node_draft_positions(&self) -> Vec<(i32, [f64; 2])> {
        self.session
            .as_ref()
            .map(|session| {
                session
                    .nodes
                    .iter()
                    .filter_map(|node| {
                        Some((
                            node.num,
                            [parse_f64(&node.x, "节点 x").ok()?, parse_f64(&node.y, "节点 y").ok()?],
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 开始节点拖拽：整次拖拽合并为一步撤销。
    pub fn begin_node_drag(&mut self) {
        self.begin_drag(DragSlot::Node);
    }

    /// 结束节点拖拽：实际移动过则压入一步撤销。
    pub fn end_node_drag(&mut self) {
        self.end_drag(DragSlot::Node);
    }

    /// 批量拖拽节点（同一世界增量）；任一失败整批回滚并记录错误。
    pub fn move_nodes_linked(&mut self, nodes: &[(i32, f64, f64)]) -> Result<(), String> {
        let had_session = self.session.is_some();
        let result = self
            .run_edit(
                TxnTiming::Drag(DragSlot::Node),
                None,
                |session| {
                    for &(num, dx, dy) in nodes {
                        session.move_node_linked(num, dx, dy)?;
                    }
                    session.draft_dirty = true;
                    Ok(Edit::changed(()))
                },
                |_| None,
            );
        match result {
            Ok(_) => Ok(()),
            Err(err) => {
                if !had_session {
                    self.error = Some(err.clone());
                }
                Err(err)
            }
        }
    }

    /// 拖拽中按世界坐标增量联动节点；失败恢复快照并记录错误。
    pub fn move_node_linked(&mut self, num: i32, dx: f64, dy: f64) -> Result<(), String> {
        let had_session = self.session.is_some();
        let result = self
            .run_edit(
                TxnTiming::Drag(DragSlot::Node),
                None,
                |session| {
                    session.move_node_linked(num, dx, dy)?;
                    session.draft_dirty = true;
                    Ok(Edit::changed(()))
                },
                |_| None,
            );
        match result {
            Ok(_) => Ok(()),
            Err(err) => {
                if !had_session {
                    self.error = Some(err.clone());
                }
                Err(err)
            }
        }
    }

    /// 画布开始拖拽控制点时调用：记录拖拽前快照，整次拖拽合并为一步撤销。
    pub fn begin_geometry_drag(&mut self) {
        self.begin_drag(DragSlot::Geometry);
    }

    /// 画布结束拖拽控制点时调用：若实际移动过则压入一步撤销。
    pub fn end_geometry_drag(&mut self) {
        self.end_drag(DragSlot::Geometry);
    }

    /// 开始一次车辆路径标记的画布拖拽：记录快照，整次拖拽合并为一步撤销（仿 [`Self::begin_geometry_drag`]）。
    pub fn begin_car_route_marker_drag(&mut self) {
        self.begin_drag(DragSlot::CarRouteMarker);
    }

    /// 结束车辆路径标记拖拽：若实际移动过标记则压入一步撤销；复位拖拽状态。
    pub fn end_car_route_marker_drag(&mut self) {
        self.end_drag(DragSlot::CarRouteMarker);
    }

    /// 画布右键删除标记：父标记删整条车辆路径（`RemoveCarRoute`），静态标记删该静态路径
    /// （`RemoveStaticCarRoute`）。
    ///
    /// 经 [`Self::run_edit`]（立即时机 + 历史标签）：成功记历史、压一步撤销并标待写；
    /// 失败回滚快照并记 `error`。返回是否删除成功。
    pub fn remove_car_route_marker(&mut self, marker: CarRouteMarkerRef) -> bool {
        let label = match marker.static_index {
            None => EditorCommand::RemoveCarRoute(marker.parent_index).history_label(),
            Some(static_index) => {
                EditorCommand::RemoveStaticCarRoute(marker.parent_index, static_index).history_label()
            }
        };
        let had_session = self.session.is_some();
        let result = self.run_edit(
            TxnTiming::Immediate,
            Some(label),
            |session| match marker.static_index {
                None => session.remove_car_route(marker.parent_index).map(Edit::changed),
                Some(static_index) => session
                    .remove_static_car_route(marker.parent_index, static_index)
                    .map(Edit::changed),
            },
            |_| None,
        );
        match result {
            Ok(committed) => committed.changed,
            Err(err) => {
                if !had_session {
                    self.error = Some(err);
                }
                false
            }
        }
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
        if self.session.is_none() {
            let err = "尚未打开路网".to_string();
            self.error = Some(err.clone());
            return Err(err);
        }
        let result = self.run_edit(
            TxnTiming::Drag(DragSlot::CarRouteMarker),
            None,
            |session| {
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
                if session.update_car_route_marker(marker, road_no, location)? {
                    session.draft_dirty = true;
                    Ok(Edit::changed(()))
                } else {
                    Ok(Edit::noop(()))
                }
            },
            |_| None,
        );
        match result {
            Ok(committed) => {
                if !committed.changed {
                    // 现状保留：同值 no-op 清 error（与 seam no-op 无副作用契约并存，入口显式保留）。
                    self.error = None;
                }
                Ok(())
            }
            Err(err) => Err(err),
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
                self.finish_save(&path, format!("已保存并校验 {}", path.display()));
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
                self.finish_save(&path, format!("已另存为并校验 {}", path.display()));
                Ok(path)
            }
            Err(e) => {
                self.error = Some(e.clone());
                Err(e)
            }
        }
    }

    /// 保存/另存为成功后的统一收口（消息、最近列表、预览、拖拽槽、防抖落盘）。
    ///
    /// `ConfirmSavePreview` 此前还在调用 `save()` 后**再**清一次拖拽槽；收成单点后
    /// 保存成功要清的 UI 瞬态只有这一处。
    fn finish_save(&mut self, path: &Path, message: String) {
        self.message = Some(message);
        self.error = None;
        self.record_recent(path);
        self.save_preview = None;
        self.reset_drags();
        self.mark_persist_pending();
    }

    /// 从会话路径重新载入（丢弃草稿）。
    pub fn reload(&mut self) -> Result<(), String> {
        let Some(path) = self.session.as_ref().map(|s| s.path.clone()) else {
            return Err("尚未打开路网".into());
        };
        self.open_path(&path)
    }

    /// 当前编辑路段，不复制几何草稿。
    pub(crate) fn selected_edge(&self) -> Option<i32> {
        self.session.as_ref()?.selected_route
    }

    /// 仅同步已有路段的选择，保留草稿与撤销栈。
    pub(crate) fn select_edge(&mut self, edge: i32) {
        if let Some(session) = &mut self.session {
            if session.routes.iter().any(|row| row.road_no == edge) {
                session.selected_route = Some(edge);
            }
        }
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
        self.run_edit(
            TxnTiming::Drag(DragSlot::Geometry),
            None,
            |session| {
                Ok(if session.move_geometry_point(index, x, y) {
                    Edit::changed(true)
                } else {
                    Edit::noop(false)
                })
            },
            |_| None,
        )
        .is_ok_and(|committed| committed.value)
    }

    /// 在末尾控制点后延长插入一个新控制点（面板「＋」内部也用中间点规则）。
    pub fn extend_geometry_tail(&mut self) {
        let _ = self.run_edit(
            TxnTiming::Immediate,
            None,
            |session| {
                let Some(index) = session
                    .selected_route_index()
                    .and_then(|i| session.routes[i].geom.len().checked_sub(1))
                else {
                    return Ok(Edit::noop(()));
                };
                session.insert_geometry_after(index);
                Ok(Edit::changed(()))
            },
            |_| None,
        );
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

    /// 测试夹具：设置「地图拖拽节点」开关（正式界面由面板复选框改写会话字段）。
    #[cfg(test)]
    pub(crate) fn set_node_edit_for_test(&mut self, enabled: bool) {
        if let Some(s) = self.session.as_mut() { s.node_edit = enabled; }
    }

    /// 测试夹具：设置「地图拖拽控制点」开关（正式界面由面板复选框改写会话字段）。
    #[cfg(test)]
    pub(crate) fn set_geometry_edit_for_test(&mut self, enabled: bool) {
        if let Some(s) = self.session.as_mut() { s.geometry_edit = enabled; }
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
    /// 顺序：画布新增路段 > 画布选线 > 标记删除 > 新增 RSU；编辑器不可见时一律 `None`。
    /// 两个开关同时开启时返回 [`CanvasRightClick::RemoveMarkerThenAddRsu`]——「标记未命中 ⇒
    /// 回落新增 RSU」也是优先级的一部分，调用方不再自己查开关（review-187）。
    pub fn canvas_right_click(&self) -> CanvasRightClick {
        if !self.visible {
            return CanvasRightClick::None;
        }
        if self.canvas_route_add_enabled() {
            return CanvasRightClick::AddRoute;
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

    /// 画布新增路段的一次落点。第一次记录起点，第二次以两点折线提交新增。
    pub fn canvas_add_route_point(&mut self, x: f64, y: f64) -> Result<Option<i32>, String> {
        if self.session.is_none() {
            let err = "尚未打开路网".to_string();
            self.error = Some(err.clone());
            return Err(err);
        }
        if !self.canvas_route_mode {
            let err = "画布新增路段未启用".to_string();
            self.error = Some(err.clone());
            return Err(err);
        }
        if !x.is_finite() || !y.is_finite() {
            let err = "画布路段坐标必须为有限数".to_string();
            self.error = Some(err.clone());
            return Err(err);
        }
        if let Some([sx, sy]) = self.canvas_route_start.take() {
            let mut input = self.parse_new_route()?;
            let road_no = self
                .session
                .as_ref()
                .ok_or_else(|| "尚未打开路网".to_string())?
                .model
                .next_route_no();
            input.road_no = road_no;
            input.geom = vec![RoutePoint { x: sx, y: sy, z: 0.0 }, RoutePoint { x, y, z: 0.0 }];
            let result = self.run_edit(
                TxnTiming::Immediate,
                Some("新增路段"),
                |s| s.add_route(input).map(Edit::changed),
                |report| {
                    let mut msg = format!("画布新增路段 {road_no}");
                    if !report.warnings.is_empty() {
                        msg.push_str("；");
                        msg.push_str(&report.warnings.join("；"));
                    }
                    Some(msg)
                },
            );
            if result.is_ok() {
                self.new_route.road_no = self
                    .session
                    .as_ref()
                    .map(|s| s.model.next_route_no().to_string())
                    .unwrap_or_default();
                return Ok(Some(road_no));
            }
            return Err(self.error.clone().unwrap_or_else(|| "新增路段失败".into()));
        }
        self.canvas_route_start = Some([x, y]);
        self.message = Some("画布新增路段：已记录起点，请右键点击终点".into());
        Ok(None)
    }

    /// 开启/关闭画布两点新增路段；无会话时为空操作。关闭时丢弃未完成的起点。
    pub fn set_canvas_route_add(&mut self, enabled: bool) {
        self.canvas_route_start = None;
        if self.session.is_none() {
            self.canvas_route_mode = false;
            return;
        }
        self.canvas_route_mode = enabled;
        self.message = enabled.then(|| "画布新增路段：右键点击起点，再右键点击终点".to_string());
    }

    /// 画布两点新增路段是否启用（默认关闭）。
    pub fn canvas_route_add_enabled(&self) -> bool {
        self.session.is_some() && self.canvas_route_mode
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

    /// 画布交互异源拒绝：编辑中的路网与当前查看路网不同，记录错误并拒绝写入。
    ///
    /// `picking` 为真用画布选线文案，否则用其它画布交互（标记删除 / 新增 RSU）文案；
    /// 两条错误串与拒绝判据 `edits_net` 同处一处，调用方不再自己拼文案。
    pub fn canvas_reject_foreign_net(&mut self, picking: bool) {
        self.error = Some(
            if picking {
                "编辑中的路网与当前查看路网不同，无法画布选线；请先保存/另存为并重新载入"
            } else {
                "编辑中的路网与当前查看路网不同，无法画布交互；请先保存/另存为并重新载入"
            }
            .into(),
        );
    }

    /// 画布右键新增主 RSU：在 `(x, y)` 新增主 RSU。
    ///
    /// `road_no` 优先用传入（调用方用 [`pick_road_location`] 的结果），`None` 时回落第一条路段；
    /// 名称固定 `RSU_1`、编号 1、半径 200、启用。前置校验在事务外（只设 `error`）；`new_rsu`
    /// 赋值与 `add_rsu` 经 [`Self::run_edit`]（Immediate、历史标签取 [`EditorCommand::AddRsu`]
    /// 的 `history_label()`）执行：成功记历史「新增 RSU」、压一步撤销并标待写；失败回滚快照
    /// （含旧表单）并记 `error`。
    /// 拒绝：坐标非有限、无会话（「尚未打开路网」）、已存在主 RSU、无路段、`road_no` 不存在。
    pub fn canvas_add_rsu_at(&mut self, x: f64, y: f64, road_no: Option<i32>) -> Result<(), String> {
        if !x.is_finite() || !y.is_finite() {
            let err = "RSU 坐标必须为有限数".to_string();
            self.error = Some(err.clone());
            return Err(err);
        }
        let road_no = {
            let Some(session) = self.session.as_ref() else {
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
            road_no
        };
        let label = EditorCommand::AddRsu.history_label();
        self.run_edit(
            TxnTiming::Immediate,
            Some(label),
            |session| {
                session.new_rsu = RsuRow {
                    name: "RSU_1".into(),
                    rsu_no: "1".into(),
                    x: x.to_string(),
                    y: y.to_string(),
                    radius: "200".into(),
                    road_no: road_no.to_string(),
                    enabled: true,
                };
                session.add_rsu().map(Edit::changed)
            },
            |_| None,
        )
        .map(|_| ())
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
        let (parent_no, route) = {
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
            (parent_no, route)
        };
        let result = self.run_edit(
            TxnTiming::Immediate,
            None,
            |session| {
                session
                    .pick_car_route_endpoint(parent_no, road_no, location, route.down_node_id)
                    .map(|outcome| {
                        session.draft_dirty = true;
                        Edit::changed(outcome)
                    })
            },
            |outcome| match outcome {
                CarRoutePickOutcome::Started { car_route_no } => Some(format!(
                    "画布选线：已创建车辆路径 {car_route_no}（路段 {road_no}，位置 {location:.2} m）"
                )),
                CarRoutePickOutcome::AddedStatic {
                    car_route_no,
                    static_car_route_no,
                } => Some(format!(
                    "画布选线：车辆路径 {car_route_no} 新增静态路径 {static_car_route_no}（路段 {road_no}，位置 {location:.2} m），流量已平均分配"
                )),
            },
        );
        match result {
            Ok(committed) => {
                if let CarRoutePickOutcome::Started { car_route_no } = &committed.value {
                    if let Some(session) = self.session.as_mut() {
                        session.car_route_pick_parent = Some(*car_route_no);
                    }
                }
                Ok(committed.value)
            }
            Err(err) => Err(err),
        }
    }

    /// 外侧调整路段车道数（`delta` 为 +1 / −1，或面板直接给的绝对目标值）。
    /// 成功压入一步撤销；失败保留旧草稿并在 `error` 记录原因。
    pub fn change_lane_num(&mut self, road_no: i32, delta: i32) -> Result<(), String> {
        self.change_lane_num_txn(road_no, delta, None).map(|_| ())
    }

    /// 车道数调整事务体：`label` 为 `Some` 时记历史（命令路径），`None` 不记（直调）。
    fn change_lane_num_txn(
        &mut self,
        road_no: i32,
        delta: i32,
        label: Option<&'static str>,
    ) -> Result<bool, String> {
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
        self.run_edit(
            TxnTiming::Immediate,
            label,
            |s| {
                s.set_lane_num(road_no, target)
                    .map(|dropped| Edit::changed((current, target, dropped)))
            },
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
        .map(|committed| committed.changed)
    }

    /// 把单条命令的动作出口并入当前 UI 帧的结果（帧变更标志由编辑事务 seam 记录）。
    fn merge_outcome(outcome: CommandOutcome, action: &mut Option<RoadEditorAction>) {
        if let Some(next) = outcome.action {
            *action = Some(next);
        }
    }

}

/// 单个 `phaseState` 字符 → 灯色（GUI 灯头着色入口；映射唯一 owner 是 [`liikesim_rs::signal::light_of_char`]）。
///
/// `link_index <= 0`、越界或未识别字符 → `None`。
pub(crate) fn phase_state_light_kind(state: &str, link_index: i32) -> Option<Light> {
    if link_index <= 0 {
        return None;
    }
    let ch = state.chars().nth((link_index - 1) as usize)?;
    liikesim_rs::signal::light_of_char(ch)
}

/// 单个 `phaseState` 字符 → 灯头颜色名（派生只读；显示名唯一 owner 是 [`Light::display_name`]）。
///
/// `'G'`/`'Y'`/`'R'` → `"green"`/`"yellow"`/`"red"`；`link_index <= 0`、越界或未识别字符 → `None`
/// （调用方按 `"off"` 展示）。
pub(crate) fn phase_state_light(state: &str, link_index: i32) -> Option<&'static str> {
    phase_state_light_kind(state, link_index).map(Light::display_name)
}

/// PhaseState 灯头只读预览：按同节点 connector 的 `linkIndex` 升序取 `phaseState` 对应字符。
///
/// 非正灯位号、越界灯位跳过（循环内显式 `checked_sub` + `try_from` 守卫，不依赖上游过滤）；
/// 串内未识别字符（非 `G`/`Y`/`R`）按既有展示口径记为 `"off"`。
fn phase_state_preview(
    model: &liikesim_rs::network_edit::NetworkEditModel,
    timing: &SignalTimingRow,
) -> Vec<(i32, &'static str)> {
    let Ok(node_id) = timing.node_id.trim().parse::<i32>() else {
        return Vec::new();
    };
    let mut links: Vec<i32> = model
        .connectors()
        .iter()
        .filter(|conn| conn.node_id == node_id)
        .map(|conn| conn.link_index)
        .collect();
    links.sort_unstable();
    links.dedup();
    let chars: Vec<char> = timing.phase_state.chars().collect();
    let mut out = Vec::new();
    for link in links {
        // 显式守卫：非正/转换失败/越界都在本函数内跳过，不依赖上游 `link_index > 0` 过滤。
        let Some(index) = link
            .checked_sub(1)
            .and_then(|value| usize::try_from(value).ok())
        else {
            continue;
        };
        if chars.get(index).is_none() {
            continue;
        }
        let color = phase_state_light(&timing.phase_state, link).unwrap_or("off");
        out.push((link, color));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 跨 crate 契约：v1 草稿键经 DTO 字段反查 XML 名，逐项核对，避免互换字段仍然通过。
    #[test]
    fn draft_fields_match_xml_attributes() {
        use liikesim_rs::network_edit::EditXmlField;

        macro_rules! check {
            ($row:ident { $($key:ident => $attr:literal,)+ }) => {
                assert_eq!(
                    $row::xml_fields(),
                    [$( (stringify!($key), Some($attr)), )+],
                    stringify!($row),
                );
            };
        }
        check!(StaticCarRouteRow {
            static_car_route_no => "staticCarRouteNo", scr_name => "scrName", car_route_no => "carRouteNo",
            des_road_no => "desRoadNo", location => "location", volume => "volume",
            node_id => "nodeId",
        });
        check!(NmvRow {
            start_time => "startTime", end_time => "endTime", road_no => "roadNo",
            fino => "fino", fi_name => "fiName", volume => "volume",
        });
        check!(CarInputRow {
            cino => "cino", ci_name => "ciName", road_no => "roadNo",
            node_id => "nodeId", start_time => "startTime", end_time => "endTime",
            volume => "volume", big_car_ratio => "bigCarRatio", mid_car_ratio => "midCarRatio",
            small_car_ratio => "smallCarRatio",
        });
        check!(CapturePointRow {
            dc_no => "dcNo", dc_name => "dcName", location => "location",
            node_id => "nodeId", road_no => "roadNo", lane_no => "laneNo",
        });
        check!(SignalTimingRow {
            node_id => "nodeId", phase_no => "phaseNo", phase_name => "phaseName",
            phase_state => "phaseState", ped_phase_state => "pedPhaseState", next_phase => "nxtPhaseState",
            phase_duration => "phaseDuration", offset => "offset",
        });
        check!(CarRouteRow {
            car_route_no => "carRouteNo", cr_name => "crName", road_no => "roadNo",
            location => "location", car_class => "carClass", all_car_type => "allCarType",
            node_id => "nodeId",
        });
        check!(RsuRow {
            name => "rsuName", rsu_no => "rsuNo", x => "location",
            y => "location", radius => "radius", road_no => "roadNo",
            enabled => "status",
        });
        check!(GreenbeltRow {
            num => "num", width => "greenbeltWidth", geom => "geom",
        });
        check!(TransectRow {
            road_no => "roadNo", transect_no => "transectNo", name => "transectName",
            location => "location", coordinates => "coordinates", section_index => "sectionIndex",
        });
        check!(QueueCounterRow {
            id => "id", road_no => "roadNo", qc_no => "qcNo",
            name => "qcName", location => "location", node_id => "nodeId",
        });
        check!(ExpectedSpeedRow {
            id => "id", start_time => "startTime", end_time => "endTime",
            road_no => "roadNo", lane_no => "laneNo", es_no => "esNo",
            name => "esName", location => "location", d1 => "esDistribution1",
            d2 => "esDistribution2", d3 => "esDistribution3", d4 => "esDistribution4",
            d5 => "esDistribution5", d6 => "esDistribution6", node_id => "nodeId",
        });
        check!(PedAreaRow {
            id => "id", length => "length", x => "x",
            y => "y",
        });
        check!(PedInputRow {
            area_id => "areaId", node_id => "nodeId", start_time => "startTime",
            end_time => "endTime", volume => "volume",
        });
        check!(ZebraRow {
            id => "id", node_id => "nodeId", road_no => "roadNo",
            upper => "lightDurationsUpper", lower => "lightDurationsLower", light_color => "lightColor",
            connected_areas => "connectedAreas", area1_id => "area1Id", area2_id => "area2Id",
        });
        check!(TrunkLineRow {
            trunk_no => "trunkNo", trunk_name => "trunkName", max_edge_clo => "maxEdgeClo",
            min_edge_clo => "minEdgeClo", max_edge_id => "maxEdgeId", min_edge_id => "minEdgeId",
        });
        check!(DroneRouteRow {
            start_time => "startTime", end_time => "endTime", dno => "dno",
            d_name => "dName", start => "start", end => "end",
            speed => "speed", height => "height",
        });
        assert_eq!(GreenbeltEdit::xml_attribute("width"), None);
        assert_eq!(GreenbeltEdit::xml_attribute("greenbelt_width"), Some("greenbeltWidth"));
        assert_eq!(CarRouteEdit::xml_attribute("statics"), None);
        assert_eq!(CarRouteEdit::xml_attribute("new_static"), None);
    }

    // 302528a 旧会话 baseline.new_*，独立锁定 v1 键、值类型、空串和默认文本。
    macro_rules! check_default {
        ($row:ident, $expected:tt) => {{
            let row = $row::empty();
            let json = serde_json::json!($expected);
            assert_eq!(row.to_json(), json);
            assert_eq!($row::from_json(&json).unwrap(), row);
            assert_eq!($row::from_edit(&row.parse().unwrap()), row);
            assert_eq!(
                $row::from_json(&serde_json::Value::Null).unwrap_err(),
                format!("会话快照行 {} 必须是 JSON 对象", stringify!($row))
            );
            for key in json.as_object().unwrap().keys() {
                let mut missing = json.clone();
                missing.as_object_mut().unwrap().remove(key);
                assert_eq!(
                    $row::from_json(&missing).unwrap_err(),
                    format!("会话快照缺少字段 {}.{key}", stringify!($row))
                );
            }
        }};
    }

    #[test]
    fn draft_defaults_match_v1_input_and_pedestrian_forms() {
        check_default!(NmvRow, {"end_time":"3600","fi_name":"非机动车输入1","fino":"1","road_no":"1","start_time":"0","volume":"100"});
        check_default!(CarInputRow, {"big_car_ratio":"0%","ci_name":"车辆输入1","cino":"1","end_time":"3600","mid_car_ratio":"0%","node_id":"0","road_no":"1","small_car_ratio":"100%","start_time":"0","volume":"100"});
        check_default!(CapturePointRow, {"dc_name":"采集点1","dc_no":"1","lane_no":"1","location":"0","node_id":"0","road_no":"1"});
        check_default!(ZebraRow, {"area1_id":"0","area2_id":"0","connected_areas":"","id":"1","light_color":"","lower":"","node_id":"0","road_no":"1","upper":""});
        check_default!(PedAreaRow, {"id":"1","length":"10","x":"0","y":"0"});
        check_default!(PedInputRow, {"area_id":"1","end_time":"0","node_id":"0","start_time":"0","volume":"0"});
        check_default!(ExpectedSpeedRow, {"d1":"","d2":"","d3":"","d4":"","d5":"","d6":"","end_time":"0","es_no":"1","id":"1","lane_no":"1","location":"0","name":"","node_id":"0","road_no":"1","start_time":"0"});
        check_default!(QueueCounterRow, {"id":"1","location":"0","name":"","node_id":"0","qc_no":"1","road_no":"1"});
    }

    #[test]
    fn draft_defaults_match_v1_speed_signal_and_rsu_forms() {
        check_default!(TransectRow, {"coordinates":"","location":"0","name":"","road_no":"1","section_index":"0","transect_no":"1"});
        check_default!(DroneRouteRow, {"d_name":"","dno":"1","end":"","end_time":"3600","height":"0","speed":"0","start":"","start_time":"0"});
        check_default!(TrunkLineRow, {"max_edge_clo":"0","max_edge_id":"0","min_edge_clo":"0","min_edge_id":"0","trunk_name":"干线","trunk_no":"1"});
        check_default!(SignalTimingRow, {"next_phase":"1","node_id":"1","offset":"0","ped_phase_state":"","phase_duration":"20","phase_name":"相位1","phase_no":"1","phase_state":"GGG"});
        check_default!(RsuRow, {"enabled":true,"name":"RSU_1","radius":"200","road_no":"1","rsu_no":"1","x":"0","y":"0"});
        let mut json = RsuRow::empty().to_json();
        json["enabled"] = "true".into();
        assert!(RsuRow::from_json(&json).unwrap_err().contains("RsuRow.enabled"));
        json["enabled"] = false.into();
        assert!(!RsuRow::from_json(&json).unwrap().parse().unwrap().enabled);
    }

    #[test]
    fn greenbelt_draft_formats_only_on_model_read() {
        let mut row = GreenbeltRow::empty();
        assert_eq!(row.to_json(), serde_json::json!({"geom":"[0,0,0;10,0,0]","num":"1","width":"3.5"}));
        let edit = row.parse().unwrap();
        assert_eq!(edit.greenbelt_width, 3.5);
        assert_eq!(GreenbeltRow::from_edit(&edit).geom, "[0.0,0.0,0.0;10.0,0.0,0.0]");
        row.geom = "  [半截".into();
        assert_eq!(GreenbeltRow::from_json(&row.to_json()).unwrap(), row);
        assert!(row.parse().unwrap_err().contains("绿化带"));
    }

    #[test]
    fn car_route_draft_preserves_nested_parent_and_raw_child_text() {
        let mut parent = CarRouteRow::empty();
        assert_eq!(parent.to_json(), serde_json::json!({"all_car_type":false,"car_class":"","car_route_no":"1","cr_name":"车辆路径","location":"0","new_static":{"car_route_no":"1","des_road_no":"1","location":"0","node_id":"0","scr_name":"静态车辆路径","static_car_route_no":"1","volume":"100"},"node_id":"0","road_no":"1","statics":[]}));
        parent.car_route_no = "42".into();
        parent.all_car_type = true;
        let edit = parent.parse().unwrap();
        let child = StaticCarRouteRow::empty(42);
        let child_edit = child.parse().unwrap();
        assert_eq!(child_edit.car_route_no, 42);
        let mut row = CarRouteRow::from_edit(&edit, &[child_edit]);
        assert_eq!(row.statics, [child.clone()]);
        assert_eq!(row.new_static, child);
        assert!(row.all_car_type);
        row.new_static.car_route_no = "草稿".into();
        row.statics[0].location = " NaN ".into();
        assert_eq!(row.parse().unwrap(), edit);
        assert_eq!(row.statics[0].parse().unwrap_err(), "目的地位置必须是有限数");
        let mut json = row.to_json();
        json["unknown"] = true.into();
        assert_eq!(CarRouteRow::from_json(&json).unwrap(), row);
        json["statics"][0].as_object_mut().unwrap().remove("volume");
        assert!(CarRouteRow::from_json(&json).unwrap_err().contains("StaticCarRouteRow.volume"));
    }

    #[test]
    fn draft_fields_distinguish_invalid_text_from_malformed_json() {
        let mut json = CarInputRow::empty().to_json();
        json["unknown"] = true.into();
        json["start_time"] = " NaN ".into();
        json["volume"] = "abc".into();
        let row = CarInputRow::from_json(&json).unwrap();
        assert_eq!(row.start_time, " NaN ");
        assert_eq!(row.parse().unwrap_err(), "开始时间必须是有限数");
        json["road_no"] = 3.into();
        json.as_object_mut().unwrap().remove("cino");
        assert_eq!(CarInputRow::from_json(&json).unwrap_err(), "会话快照缺少字段 CarInputRow.cino");
        json["cino"] = "1".into();
        assert_eq!(CarInputRow::from_json(&json).unwrap_err(), "会话快照字段 CarInputRow.road_no 必须是字符串");

        let mut speed = ExpectedSpeedRow::empty();
        speed.d1 = " 甲 ".into();
        speed.d6 = "乙".into();
        speed.name = "名称".into();
        let edit = speed.parse().unwrap();
        assert_eq!(edit.es_distribution1, " 甲 ");
        assert_eq!(edit.es_distribution6, "乙");
        assert_eq!(edit.es_name, "名称");
        assert_eq!(ExpectedSpeedRow::from_edit(&edit), speed);

        let mut zebra = ZebraRow::empty();
        zebra.upper = "上".into();
        zebra.lower = "下".into();
        let edit = zebra.parse().unwrap();
        assert_eq!(edit.light_durations_upper, "上");
        assert_eq!(edit.light_durations_lower, "下");
        assert_eq!(ZebraRow::from_edit(&edit), zebra);
        zebra.id = " 1.5 ".into();
        zebra.node_id.clear();
        assert_eq!(zebra.parse().unwrap_err(), r#"斑马线编号不是整数：" 1.5 ""#);
    }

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
        ed.clear_persist_pending();
        assert!(ed.remove_geometry_point(1).is_ok());
        assert!(
            ed.persist_pending(),
            "TD-261：经 `transact` 的成功变更必须标待写（否则删除控制点后不会落盘）"
        );
        assert_eq!(ed.geometry_draft().unwrap().1.len(), 2);
        ed.clear_persist_pending();
        let err = ed.remove_geometry_point(0).unwrap_err();
        assert!(err.contains("至少需要保留 2 个"), "{err}");
        assert!(!ed.persist_pending(), "失败的变更不标待写");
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
    fn save_preview_and_panel_state_canonical_xml_rewrite_notice() {
        let p = temp_file_with("canonical-notice", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let ctx = egui::Context::default();
        let render = |ed: &mut RoadEditor| -> String {
            let mut last = None;
            for _ in 0..3 {
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 800.0),
                    )),
                    ..Default::default()
                };
                let output = crate::run_ui_headless(&ctx, raw, |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = ed.ui(ui);
                    });
                });
                last = Some(output);
            }
            last.unwrap()
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("")
        };

        let panel_text = render(&mut ed);
        assert!(
            panel_text.contains("保存按规范 XML 全量重写"),
            "面板应常驻保存口径说明：{panel_text}"
        );
        let _ = ed.apply_command(EditorCommand::RequestSavePreview);
        let preview = ed.save_preview.as_ref().expect("preview");
        assert_eq!(preview.notice, SAVE_CANONICAL_REWRITE_NOTICE);
        assert!(preview.notice.contains("归一化") && preview.notice.contains("空默认属性"));
        let preview_text = render(&mut ed);
        assert!(
            preview_text.contains("保存前确认以下差异")
                && preview_text.contains("保存按规范 XML 全量重写"),
            "保存预览应显示口径说明：{preview_text}"
        );
        let _ = std::fs::remove_file(p);
    }

    /// 预览窗不是真模态：表格、车道按钮与画布拖拽在它开着时仍可操作。确认时必须重算差异，
    /// 内容变了就不写盘，否则落盘里有从未出现在任何差异中的改动。
    ///
    /// 可失败性：删掉 `current != preview.lines` 分支 ⇒ 第一次确认直接写盘 ⇒ 三条断言红。
    #[test]
    fn confirm_save_preview_refuses_when_content_changed_after_preview() {
        let p = temp_file_with("preview_stale", &multi_lane_xml());
        let before = std::fs::read(&p).unwrap();
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.session.as_mut().unwrap().routes[0].desp = "草稿甲".into();
        let _ = ed.apply_command(EditorCommand::RequestSavePreview);
        let preview_lines = ed.save_preview.as_ref().expect("预览已打开").lines.clone();
        // 预览开着时再改一处：真实 GUI 里这里对应表格单元格编辑或画布拖拽。
        ed.session.as_mut().unwrap().routes[0].type_id = "7".into();
        let out = ed.apply_command(EditorCommand::ConfirmSavePreview);
        assert!(!out.mutated, "内容变化后不得写盘");
        assert_eq!(std::fs::read(&p).unwrap(), before, "磁盘未被修改");
        let refreshed = ed.save_preview.as_ref().expect("预览应刷新并保留");
        assert_ne!(refreshed.lines, preview_lines, "刷新后的差异应包含新改动");
        assert!(refreshed.lines.iter().any(|line| line.contains("路段 1 类型")));
        assert!(
            ed.error.as_deref().unwrap_or_default().contains("重新核对"),
            "应提示重新核对：{:?}",
            ed.error
        );
        // 重新确认即按刷新后的内容写盘。
        let out = ed.apply_command(EditorCommand::ConfirmSavePreview);
        assert!(out.mutated, "第二次确认应写盘");
        let saved = std::fs::read_to_string(&p).unwrap();
        assert!(saved.contains("typeId=\"7\""));
        let _ = std::fs::remove_file(p);
    }

    /// 另存为到当前文件必须拒绝：那正是「保存被外部修改拦下」时提示的出路，允许同路径
    /// 会让守卫整条失效。既存目标要在预览里点名并披露覆盖。
    ///
    /// 可失败性：删掉 `same_file_path` 分支 ⇒ 同路径另存为成功、磁盘被改写 ⇒ 断言红。
    /// 路径归一那一条用 `sub/../file`：`Path` 的 `Eq` 按分量比较，`.` 会被归一而 `..` 不会，
    /// 因此只有 `canonicalize` 能识别成同一文件（用 `./file` 写等于没测）。
    #[test]
    fn save_as_refuses_current_path_and_discloses_existing_target() {
        let dir = std::env::temp_dir().join(format!(
            "liikesim_save_as_guard_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let current = dir.join("net.xml");
        std::fs::write(&current, multi_lane_xml()).unwrap();
        let before = std::fs::read(&current).unwrap();
        let mut ed = RoadEditor::default();
        ed.open_path(&current).unwrap();
        ed.session.as_mut().unwrap().routes[0].desp = "草稿乙".into();
        let same = current.to_string_lossy().into_owned();
        let error = ed.save_as_to(&same).expect_err("不得另存为到当前文件");
        assert!(error.contains("相同"), "错误串应说明路径相同：{error}");
        // 同一文件经 `sub/..` 绕回来的写法必须同样被识别。
        let roundabout = dir.join("sub").join("..").join("net.xml");
        let error = ed
            .save_as_to(&roundabout.to_string_lossy())
            .expect_err("同一文件的另一种写法也应拒绝");
        assert!(error.contains("相同"), "错误串应说明路径相同：{error}");
        assert_eq!(std::fs::read(&current).unwrap(), before, "磁盘未被改写");

        let existing = dir.join("existing.xml");
        std::fs::write(&existing, multi_lane_xml()).unwrap();
        let _ = ed.apply_command(EditorCommand::RequestSaveAsPreview(
            existing.to_string_lossy().into_owned(),
        ));
        let preview = ed.save_preview.as_ref().expect("预览已打开");
        assert!(preview.save_as_target.is_some());
        assert!(
            preview.notice.contains("已存在"),
            "既存目标必须在预览里披露：{}",
            preview.notice
        );

        let fresh = dir.join("fresh.xml");
        ed.save_preview = None;
        let _ = ed.apply_command(EditorCommand::RequestSaveAsPreview(
            fresh.to_string_lossy().into_owned(),
        ));
        let preview = ed.save_preview.as_ref().expect("预览已打开");
        assert!(
            !preview.notice.contains("已存在"),
            "新目标不应提示覆盖：{}",
            preview.notice
        );
        ed.save_preview = None;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_preview_covers_route_type_nodes_lane_direction_and_la_function() {
        fn assert_field_saved(
            tag: &str,
            diff_label: &str,
            expected_diff_fragment: &str,
            attr_fragment: &str,
            mutate: impl Fn(&mut EditorSession),
            verify_model: impl Fn(&NetworkEditModel),
        ) {
            let p = temp_file_with(tag, &multi_lane_xml());
            let before = std::fs::read(&p).unwrap();
            let mut ed = RoadEditor::default();
            ed.open_path(&p).unwrap();
            assert!(ed.diff_lines().is_empty(), "{tag}: 未改动不得有虚假差异");
            mutate(ed.session.as_mut().expect("session"));
            let lines = ed.diff_lines();
            assert!(
                lines.iter().any(|l| l.contains(diff_label) && l.contains(expected_diff_fragment)),
                "{tag}: diff 缺字段行：{lines:?}"
            );
            assert_eq!(std::fs::read(&p).unwrap(), before, "{tag}: 改草稿不得立即写盘");
            let _ = ed.apply_command(EditorCommand::RequestSavePreview);
            assert_eq!(
                ed.save_preview.as_ref().expect("preview").lines,
                lines,
                "{tag}: 保存预览必须与 diff 同源"
            );
            // 取消保存：清掉预览，不写盘且保留草稿差异。
            assert_eq!(std::fs::read(&p).unwrap(), before, "确认前不得写盘");
            ed.save_preview = None;
            assert_eq!(std::fs::read(&p).unwrap(), before, "{tag}: 取消保存不改磁盘");
            assert!(
                ed.diff_lines().iter().any(|l| l.contains(diff_label)),
                "{tag}: 取消保存后草稿仍保留"
            );
            let _ = ed.apply_command(EditorCommand::RequestSavePreview);
            let out = ed.apply_command(EditorCommand::ConfirmSavePreview);
            assert!(out.mutated, "{tag}: 确认保存应成功");
            let saved = std::fs::read_to_string(&p).unwrap();
            assert!(saved.contains(attr_fragment), "{tag}: 落盘缺少 {attr_fragment}：{saved}");
            let model = NetworkEditModel::from_file(&p).unwrap();
            verify_model(&model);
            assert!(ed.diff_lines().is_empty(), "{tag}: 保存后基线应刷新");
            let _ = std::fs::remove_file(p);
        }

        assert_field_saved(
            "preview_type",
            "路段 1 类型",
            "\"0\" → \"7\"",
            "typeId=\"7\"",
            |s| s.routes[0].type_id = "7".into(),
            |m| assert_eq!(m.routes()[0].type_id, 7),
        );
        assert_field_saved(
            "preview_up",
            "路段 1 上游节点",
            "\"0\" → \"11\"",
            "upNodeId=\"11\"",
            |s| s.routes[0].up_node_id = "11".into(),
            |m| assert_eq!(m.routes()[0].up_node_id, 11),
        );
        assert_field_saved(
            "preview_down",
            "路段 1 下游节点",
            "\"0\" → \"22\"",
            "downNodeId=\"22\"",
            |s| s.routes[0].down_node_id = "22".into(),
            |m| assert_eq!(m.routes()[0].down_node_id, 22),
        );
        assert_field_saved(
            "preview_direction",
            "车道 1/1 方向",
            "\"2\" → \"left\"",
            "direction=\"left\"",
            |s| s.lanes[0].direction = "left".into(),
            |m| assert_eq!(m.lanes()[0].direction, "left"),
        );
        assert_field_saved(
            "preview_la",
            "车道 1/1 laFunction",
            "\"\" → \"直行\"",
            "laFunction=\"直行\"",
            |s| s.lanes[0].la_function = "直行".into(),
            |m| assert_eq!(m.lanes()[0].la_function, "直行"),
        );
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

    /// `seed_recent` 与 `prefs::normalize_recent` 同一判据（trim/去重/上限），不再各写一份。
    ///
    /// 可失败性：把 `seed_recent` 改回不 trim 的旧循环 ⇒ 首条断言红。
    #[test]
    fn seed_recent_matches_the_shared_normalizer() {
        let items: Vec<String> = vec![
            " C:/a.xml ".into(),
            "".into(),
            "C:/a.xml".into(),
            "C:/b.xml".into(),
        ];
        let mut ed = RoadEditor::default();
        ed.seed_recent(&items);
        assert_eq!(ed.recent_files(), crate::prefs::normalize_recent(&items));
        assert_eq!(ed.recent_files()[0], "C:/a.xml");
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

    /// TD-278：未点行内「应用」的表格草稿不得在保存/保存并继续时静默丢失。
    /// 保存必须明确失败并把草稿、脏标志与磁盘原样保留；应用后才写出新值。
    #[test]
    fn save_blocks_unapplied_table_draft_and_close_preserves_it() {
        let p = temp_file_with("table_draft_save", &snapshot_all_tables_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let disk = std::fs::read(&p).unwrap();
        ed.session.as_mut().unwrap().car_inputs[0].volume = "400".into();
        ed.session.as_mut().unwrap().draft_dirty = true;

        assert!(!ed.request_close(EditorCloseIntent::HidePanel));
        assert!(
            ed.resolve_close(EditorCloseChoice::Save).is_none(),
            "未应用草稿必须阻止保存并继续关闭"
        );
        assert!(ed.dirty(), "失败后草稿仍脏");
        assert_eq!(ed.session.as_ref().unwrap().car_inputs[0].volume, "400");
        assert!(ed.error.as_deref().unwrap().contains("未应用"), "{:?}", ed.error);
        assert_eq!(std::fs::read(&p).unwrap(), disk, "失败不得改磁盘");

        assert!(ed.save().is_err(), "直接保存同样必须阻止");
        assert_eq!(std::fs::read(&p).unwrap(), disk);
        assert!(ed.apply_command(EditorCommand::UpdateCarInput(0)).mutated);
        ed.save().expect("应用后保存成功");
        let loaded = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(loaded.car_inputs()[0].volume, 400.0);
        let _ = std::fs::remove_file(p);

        // 嵌套子行（静态车辆路径）的未应用草稿同样被拦截。
        let p2 = temp_file_with("nested_table_draft_save", &snapshot_all_tables_xml());
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        ed2.session.as_mut().unwrap().car_routes[0].statics[0].volume = "99".into();
        assert!(ed2.save().is_err(), "嵌套子行未应用也必须阻止保存");
        assert!(ed2.error.as_deref().unwrap().contains("car_routes"), "{:?}", ed2.error);
        let _ = std::fs::remove_file(p2);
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

    /// T-949O 验收：无窗口测试可驱动全部族命令（增/改/删，含单值族与车辆路径父子）。
    /// 生成的分派臂若与声明脱节（例如改/删调用对调），本测试会逐族报错。
    #[test]
    fn every_family_command_is_driveable_without_window() {
        type RowCount = fn(&EditorSession) -> usize;
        let run = |xml: &str,
                   cases: Vec<(&str, EditorCommand, EditorCommand, EditorCommand, RowCount)>| {
            for (label, add, update, remove, count) in cases {
                let p = temp_file_with("family_cmd", xml);
                let mut ed = RoadEditor::default();
                ed.open_path(&p).unwrap();
                assert!(
                    ed.apply_command(add).mutated,
                    "{label}: 新增命令应成功: {:?}",
                    ed.error
                );
                assert_eq!(count(ed.session.as_ref().unwrap()), 1, "{label}: 新增后应有一行");
                assert!(
                    ed.apply_command(update).mutated,
                    "{label}: 修改命令应成功: {:?}",
                    ed.error
                );
                assert_eq!(
                    count(ed.session.as_ref().unwrap()),
                    1,
                    "{label}: 修改后仍只有一行"
                );
                assert!(
                    ed.apply_command(remove).mutated,
                    "{label}: 删除命令应成功: {:?}",
                    ed.error
                );
                assert_eq!(count(ed.session.as_ref().unwrap()), 0, "{label}: 删除后应为空");
                let _ = std::fs::remove_file(p);
            }
        };
        let xml = mini_xml();
        run(
            &xml,
            vec![
                ("非机动车输入", EditorCommand::AddNmv, EditorCommand::UpdateNmv(0), EditorCommand::RemoveNmv(0), |s| s.nmv.len()),
                ("车辆输入", EditorCommand::AddCarInput, EditorCommand::UpdateCarInput(0), EditorCommand::RemoveCarInput(0), |s| s.car_inputs.len()),
                ("采集点", EditorCommand::AddCapturePoint, EditorCommand::UpdateCapturePoint(0), EditorCommand::RemoveCapturePoint(0), |s| s.capture_points.len()),
                ("信号配时", EditorCommand::AddSignalTiming, EditorCommand::UpdateSignalTiming(0), EditorCommand::RemoveSignalTiming(0), |s| s.signal_timings.len()),
                ("RSU", EditorCommand::AddRsu, EditorCommand::UpdateRsu, EditorCommand::RemoveRsu, |s| usize::from(s.rsu.is_some())),
                ("绿化带", EditorCommand::AddGreenbelt, EditorCommand::UpdateGreenbelt(0), EditorCommand::RemoveGreenbelt(0), |s| s.greenbelts.len()),
                ("断面", EditorCommand::AddTransect, EditorCommand::UpdateTransect(0), EditorCommand::RemoveTransect(0), |s| s.transects.len()),
                ("排队计数器", EditorCommand::AddQueueCounter, EditorCommand::UpdateQueueCounter(0), EditorCommand::RemoveQueueCounter(0), |s| s.queue_counters.len()),
                ("期望速度", EditorCommand::AddExpectedSpeed, EditorCommand::UpdateExpectedSpeed(0), EditorCommand::RemoveExpectedSpeed(0), |s| s.expected_speeds.len()),
                ("行人区", EditorCommand::AddPedArea, EditorCommand::UpdatePedArea(0), EditorCommand::RemovePedArea(0), |s| s.ped_areas.len()),
                ("干线", EditorCommand::AddTrunkLine, EditorCommand::UpdateTrunkLine, EditorCommand::RemoveTrunkLine, |s| usize::from(s.trunk_line.is_some())),
                ("无人机航线", EditorCommand::AddDroneRoute, EditorCommand::UpdateDroneRoute(0), EditorCommand::RemoveDroneRoute(0), |s| s.drone_routes.len()),
            ],
        );
        // 行人输入/斑马线默认引用已存在的行人区 1。
        let area_xml = xml.replace(
            "</lanes></root>",
            r#"</lanes><pedInfos><pedAreas><area id="1" length="10" x="0" y="0"/></pedAreas></pedInfos></root>"#,
        );
        run(
            &area_xml,
            vec![
                ("行人输入", EditorCommand::AddPedInput, EditorCommand::UpdatePedInput(0), EditorCommand::RemovePedInput(0), |s| s.ped_inputs.len()),
                ("斑马线", EditorCommand::AddZebraCrossing, EditorCommand::UpdateZebraCrossing(0), EditorCommand::RemoveZebraCrossing(0), |s| s.zebra_crossings.len()),
            ],
        );
        // 车辆路径父行 + 静态子行命令（手写特例，不随声明生成）。
        let p = temp_file_with("family_cmd_car_route", &xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(ed.apply_command(EditorCommand::AddCarRoute).mutated, "{:?}", ed.error);
        assert_eq!(ed.session.as_ref().unwrap().car_routes.len(), 1);
        assert!(ed.apply_command(EditorCommand::UpdateCarRoute(0)).mutated, "{:?}", ed.error);
        assert!(ed.apply_command(EditorCommand::AddStaticCarRoute(0)).mutated, "{:?}", ed.error);
        assert_eq!(ed.session.as_ref().unwrap().car_routes[0].statics.len(), 1);
        assert!(ed.apply_command(EditorCommand::UpdateStaticCarRoute(0, 0)).mutated, "{:?}", ed.error);
        assert!(ed.apply_command(EditorCommand::RemoveStaticCarRoute(0, 0)).mutated, "{:?}", ed.error);
        assert!(ed.session.as_ref().unwrap().car_routes[0].statics.is_empty());
        assert!(ed.apply_command(EditorCommand::RemoveCarRoute(0)).mutated, "{:?}", ed.error);
        assert!(ed.session.as_ref().unwrap().car_routes.is_empty());
        let _ = std::fs::remove_file(p);
    }

    /// T-949Q1 验收：生成的分发表把 `[ui ...]` 族的动作标志映射为增/改/删命令（漏分发/交错即报错）。
    #[test]
    fn table_ui_flags_dispatch_every_generated_family() {
        type Count = fn(&EditorSession) -> usize;
        let cases: Vec<(
            &str,
            fn(bool) -> TableUiFlags,
            fn(usize, bool) -> TableUiFlags,
            Count,
        )> = vec![
            (
                "非机动车输入",
                |add| TableUiFlags { want_add_nmv: add, ..Default::default() },
                |idx, remove| TableUiFlags { nmv_action: Some((idx, remove)), ..Default::default() },
                |s| s.nmv.len(),
            ),
            (
                "车辆输入",
                |add| TableUiFlags { want_add_car_input: add, ..Default::default() },
                |idx, remove| TableUiFlags { car_input_action: Some((idx, remove)), ..Default::default() },
                |s| s.car_inputs.len(),
            ),
            (
                "采集点",
                |add| TableUiFlags { want_add_capture_point: add, ..Default::default() },
                |idx, remove| TableUiFlags { capture_point_action: Some((idx, remove)), ..Default::default() },
                |s| s.capture_points.len(),
            ),
            (
                "绿化带",
                |add| TableUiFlags { want_add_greenbelt: add, ..Default::default() },
                |idx, remove| TableUiFlags { greenbelt_action: Some((idx, remove)), ..Default::default() },
                |s| s.greenbelts.len(),
            ),
            (
                "断面",
                |add| TableUiFlags { want_add_transect: add, ..Default::default() },
                |idx, remove| TableUiFlags { transect_action: Some((idx, remove)), ..Default::default() },
                |s| s.transects.len(),
            ),
            (
                "排队计数器",
                |add| TableUiFlags { want_add_queue_counter: add, ..Default::default() },
                |idx, remove| TableUiFlags { queue_counter_action: Some((idx, remove)), ..Default::default() },
                |s| s.queue_counters.len(),
            ),
            (
                "期望速度",
                |add| TableUiFlags { want_add_expected_speed: add, ..Default::default() },
                |idx, remove| TableUiFlags { expected_speed_action: Some((idx, remove)), ..Default::default() },
                |s| s.expected_speeds.len(),
            ),
            (
                "行人区",
                |add| TableUiFlags { want_add_ped_area: add, ..Default::default() },
                |idx, remove| TableUiFlags { ped_area_action: Some((idx, remove)), ..Default::default() },
                |s| s.ped_areas.len(),
            ),
            (
                "行人输入",
                |add| TableUiFlags { want_add_ped_input: add, ..Default::default() },
                |idx, remove| TableUiFlags { ped_input_action: Some((idx, remove)), ..Default::default() },
                |s| s.ped_inputs.len(),
            ),
            (
                "斑马线",
                |add| TableUiFlags { want_add_zebra: add, ..Default::default() },
                |idx, remove| TableUiFlags { zebra_action: Some((idx, remove)), ..Default::default() },
                |s| s.zebra_crossings.len(),
            ),
            (
                "无人机航线",
                |add| TableUiFlags { want_add_drone_route: add, ..Default::default() },
                |idx, remove| TableUiFlags { drone_route_action: Some((idx, remove)), ..Default::default() },
                |s| s.drone_routes.len(),
            ),
            (
                "信号配时",
                |add| TableUiFlags { want_add_signal_timing: add, ..Default::default() },
                |idx, remove| TableUiFlags { signal_timing_action: Some((idx, remove)), ..Default::default() },
                |s| s.signal_timings.len(),
            ),
        ];
        let xml = mini_xml().replace(
            "</lanes></root>",
            r#"</lanes><pedInfos><pedAreas><area id="1" length="10" x="0" y="0"/></pedAreas></pedInfos></root>"#,
        );
        for (label, add_flag, action_flag, count) in cases {
            let p = temp_file_with("table_ui_flags", &xml);
            let mut ed = RoadEditor::default();
            ed.open_path(&p).unwrap();
            // area_xml 已含行人区 1，新增表单改用编号 2 避免重复。
            ed.session.as_mut().unwrap().new_ped_area.id = "2".into();
            let dispatch = |ed: &mut RoadEditor, flags: TableUiFlags| -> bool {
                let mut action = None;
                let before = ed.edit_revision;
                ed.apply_table_ui_flags(flags, &mut action);
                ed.edit_revision != before
            };
            let initial = count(ed.session.as_ref().unwrap());
            assert!(dispatch(&mut ed, add_flag(true)), "{label}: 新增标志应命中分发");
            assert_eq!(count(ed.session.as_ref().unwrap()), initial + 1, "{label}: 新增后应多一行");
            assert!(dispatch(&mut ed, action_flag(initial, false)), "{label}: 修改标志应命中分发");
            assert_eq!(count(ed.session.as_ref().unwrap()), initial + 1, "{label}: 修改后行数不变");
            assert!(dispatch(&mut ed, action_flag(initial, true)), "{label}: 删除标志应命中分发");
            assert_eq!(count(ed.session.as_ref().unwrap()), initial, "{label}: 删除后恢复原行数");
            let _ = std::fs::remove_file(p);
        }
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
    fn new_form_draft_marks_dirty_and_undo_restores_text_for_every_generated_family() {
        // 无表族条目的最小路网：8 个顶层新增表单（含 Option 族 rsu）共用同一套行为——
        // 输入草稿 → 标脏 → 关闭需确认 → 撤销恢复原文本。逐族 pin：egui 焦点 id、输入事件文本、字段访问器。
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;
        type Field = fn(&EditorSession) -> String;
        let cases: [(&str, &str, &str, Field); 8] = [
            ("rsu", "road_editor_rsu_new", "X", |s| s.new_rsu.name.clone()),
            ("greenbelt", "road_editor_greenbelt_new", "9", |s| s.new_greenbelt.num.clone()),
            ("transect", "road_editor_transect_new", "2", |s| s.new_transect.road_no.clone()),
            ("queue_counter", "road_editor_queue_counter_new", "9", |s| s.new_queue_counter.id.clone()),
            ("expected_speed", "road_editor_expected_speed_new", "9", |s| s.new_expected_speed.id.clone()),
            ("ped_area", "road_editor_ped_area_new", "9", |s| s.new_ped_area.id.clone()),
            ("zebra", "road_editor_zebra_new", "9", |s| s.new_zebra.id.clone()),
            ("drone_route", "road_editor_drone_route_new", "9", |s| s.new_drone_route.start_time.clone()),
        ];
        for (name, egui_key, text, field) in cases {
            let p = temp_file_with(&format!("{name}_new_draft"), xml);
            let mut ed = RoadEditor::default();
            ed.open_path(&p).unwrap();
            if name == "rsu" {
                assert!(ed.session.as_ref().unwrap().rsu.is_none(), "{name}: 无 RSU 路网");
            }
            let ctx = egui::Context::default();
            ctx.memory_mut(|m| m.set_everything_is_visible(true));
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 6000.0));
            let id = egui::Id::unique((egui_key, 0usize));
            let before = field(ed.session.as_ref().unwrap());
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
            raw.events.push(egui::Event::Text(text.to_string()));
            let _ = crate::run_ui_headless(&ctx, raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = ed.ui(ui);
                });
            });
            let typed = field(ed.session.as_ref().unwrap());
            assert_ne!(typed, before, "{name}: 新增表单草稿文本应被输入改变");
            assert!(ed.dirty(), "{name}: 新增表单草稿编辑必须标脏");
            assert!(
                !ed.request_close(EditorCloseIntent::HidePanel),
                "{name}: 脏草稿关闭需确认"
            );
            assert!(ed.undo(), "{name}: 撤销应成功");
            assert_eq!(
                field(ed.session.as_ref().unwrap()),
                before,
                "{name}: 撤销恢复新增表单草稿"
            );
            let _ = std::fs::remove_file(p);
        }
    }

    /// list 族 roundtrip 参数化用例：共享驱动 + 每例闭包承载族特有断言（T-949T2）。
    struct ListFamilyRoundtripCase {
        name: &'static str,
        edit_fixture: &'static str,
        add_fixture: &'static str,
        diff_mod: &'static str,
        diff_rem: &'static str,
        diff_add: &'static str,
        check_loaded: fn(&EditorSession),
        edit_row: fn(&mut EditorSession),
        apply_update: fn(&mut RoadEditor) -> bool,
        assert_undo: fn(&EditorSession),
        assert_redo: fn(&EditorSession),
        saved_contains: &'static [&'static str],
        saved_not_contains: Option<&'static str>,
        assert_model: fn(&NetworkEditModel),
        apply_remove: fn(&mut RoadEditor) -> bool,
        assert_after_remove: fn(&EditorSession),
        assert_after_undo_remove: fn(&EditorSession),
        assert_before_add: fn(&EditorSession),
        edit_new_row: fn(&mut EditorSession),
        apply_add: fn(&mut RoadEditor) -> bool,
        assert_after_add: fn(&EditorSession),
        assert_after_add_undo: fn(&EditorSession),
    }

    const LIST_ROUNDTRIP_EMPTY_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes></root>"#;

    #[test]
    fn list_family_table_edits_roundtrip_with_undo_diff_and_save() {
        // 4 条 list 族 roundtrip 测试收敛为同一驱动：改→diff 修改→撤销/重做→保存回读（未知属性/未知子节点）→
        // 删除→diff 删除→撤销→新增→diff 新增→重复拒绝→撤销。族特有断言全部由每例闭包承载。
        let greenbelt_edit_xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes><greenbelts><greenbelt num="1" geom="[0,0,0;10,0,0;10,5,0]" greenbeltWidth="3.5" keep="x"/><x a="1"/></greenbelts></root>"#;
        let transect_edit_xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes><transects><transect roadNo="1" transectNo="1" transectName="T1" location="30" coordinates="1,0;1,3" sectionIndex="2" keep="x"/><y b="2"/></transects></root>"#;
        let queue_edit_xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes><queueCounters><queueCounter id="5" roadNo="1" qcNo="1" qcName="Q1" location="30" nodeId="7" keep="x"/><z c="3"/></queueCounters></root>"#;
        let zebra_edit_xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="10" name="A" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" nodeId="1" speed="20.0" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes><pedInfos><pedAreas><area id="1" length="10" x="0" y="0"/><area id="2" length="20" x="5" y="5"/></pedAreas><zebraCrossings><zebraCrossing id="5" nodeId="7" roadNo="1" lightDurationsUpper="R:10,G:20" lightColor="3" connectedAreas="1,2" area1Id="1" area2Id="2" keep="x"/></zebraCrossings></pedInfos></root>"#;
        let cases: [ListFamilyRoundtripCase; 4] = [
            ListFamilyRoundtripCase {
                name: "greenbelt",
                edit_fixture: greenbelt_edit_xml,
                add_fixture: LIST_ROUNDTRIP_EMPTY_XML,
                diff_mod: "绿化带 修改",
                diff_rem: "绿化带 删除",
                diff_add: "绿化带 新增",
                check_loaded: |s| {
                    assert_eq!(s.greenbelts.len(), 1);
                    assert_eq!(s.greenbelts[0].num, "1");
                    assert_eq!(s.greenbelts[0].geom, "[0.0,0.0,0.0;10.0,0.0,0.0;10.0,5.0,0.0]");
                },
                edit_row: |s| {
                    let row = &mut s.greenbelts[0];
                    row.num = "2".into();
                    row.width = "4".into();
                    row.geom = "[0,0,0;20,0,0]".into();
                    s.draft_dirty = true;
                },
                apply_update: |ed| ed.apply_command(EditorCommand::UpdateGreenbelt(0)).mutated,
                assert_undo: |s| {
                    assert_eq!(s.model.greenbelts()[0].num, 1);
                    assert_eq!(s.greenbelts[0].num, "1", "撤销恢复草稿行编号");
                    assert_eq!(
                        s.greenbelts[0].geom,
                        "[0.0,0.0,0.0;10.0,0.0,0.0;10.0,5.0,0.0]",
                        "撤销恢复草稿行几何文本"
                    );
                },
                assert_redo: |s| {
                    assert_eq!(s.model.greenbelts()[0].num, 2);
                    assert_eq!(s.greenbelts[0].num, "2", "重做恢复草稿行编号");
                    assert_eq!(s.greenbelts[0].geom, "[0,0,0;20,0,0]");
                },
                saved_contains: &[
                    r#"num="2""#,
                    r#"greenbeltWidth="4""#,
                    r#"keep="x""#,
                    r#"<x a="1"/>"#,
                ],
                saved_not_contains: None,
                assert_model: |m| {
                    assert_eq!(m.greenbelts().len(), 1);
                    assert_eq!(m.greenbelts()[0].num, 2);
                    assert_eq!(m.greenbelts()[0].greenbelt_width, 4.0);
                },
                apply_remove: |ed| ed.apply_command(EditorCommand::RemoveGreenbelt(0)).mutated,
                assert_after_remove: |s| assert!(s.model.greenbelts().is_empty()),
                assert_after_undo_remove: |s| assert_eq!(s.model.greenbelts().len(), 1),
                assert_before_add: |s| assert!(s.greenbelts.is_empty()),
                edit_new_row: |s| {
                    s.new_greenbelt.num = "7".into();
                    s.new_greenbelt.width = "2.5".into();
                    s.new_greenbelt.geom = "[0,0,0;5,0,0]".into();
                },
                apply_add: |ed| ed.apply_command(EditorCommand::AddGreenbelt).mutated,
                assert_after_add: |_s| {},
                assert_after_add_undo: |s| assert!(s.greenbelts.is_empty()),
            },
            ListFamilyRoundtripCase {
                name: "transect",
                edit_fixture: transect_edit_xml,
                add_fixture: LIST_ROUNDTRIP_EMPTY_XML,
                diff_mod: "断面 修改",
                diff_rem: "断面 删除",
                diff_add: "断面 新增",
                check_loaded: |s| {
                    assert_eq!(s.transects.len(), 1);
                    assert_eq!(s.transects[0].road_no, "1");
                    assert_eq!(s.transects[0].transect_no, "1");
                    assert_eq!(s.transects[0].name, "T1");
                    assert_eq!(s.transects[0].coordinates, "1,0;1,3");
                    assert_eq!(s.transects[0].section_index, "2");
                },
                edit_row: |s| {
                    let row = &mut s.transects[0];
                    row.transect_no = "2".into();
                    row.name = "T2".into();
                    row.location = "42.5".into();
                    s.draft_dirty = true;
                },
                apply_update: |ed| ed.apply_command(EditorCommand::UpdateTransect(0)).mutated,
                assert_undo: |s| {
                    assert_eq!(s.model.transects()[0].transect_no, 1);
                    assert_eq!(s.transects[0].transect_no, "1", "撤销恢复草稿行编号");
                    assert_eq!(s.transects[0].name, "T1");
                },
                assert_redo: |s| {
                    assert_eq!(s.model.transects()[0].transect_no, 2);
                    assert_eq!(s.transects[0].name, "T2");
                },
                saved_contains: &[
                    r#"transectNo="2""#,
                    r#"transectName="T2""#,
                    r#"keep="x""#,
                    r#"<y b="2"/>"#,
                ],
                saved_not_contains: None,
                assert_model: |m| {
                    assert_eq!(m.transects().len(), 1);
                    assert_eq!(m.transects()[0].transect_no, 2);
                    assert_eq!(m.transects()[0].location, 42.5);
                },
                apply_remove: |ed| ed.apply_command(EditorCommand::RemoveTransect(0)).mutated,
                assert_after_remove: |s| assert!(s.model.transects().is_empty()),
                assert_after_undo_remove: |s| assert_eq!(s.model.transects().len(), 1),
                assert_before_add: |s| assert!(s.transects.is_empty()),
                edit_new_row: |s| {
                    s.new_transect.transect_no = "7".into();
                    s.new_transect.name = "T7".into();
                    s.new_transect.location = "15".into();
                },
                apply_add: |ed| ed.apply_command(EditorCommand::AddTransect).mutated,
                assert_after_add: |_s| {},
                assert_after_add_undo: |s| assert!(s.transects.is_empty()),
            },
            ListFamilyRoundtripCase {
                name: "queue_counter",
                edit_fixture: queue_edit_xml,
                add_fixture: LIST_ROUNDTRIP_EMPTY_XML,
                diff_mod: "排队计数器 修改",
                diff_rem: "排队计数器 删除",
                diff_add: "排队计数器 新增",
                check_loaded: |s| {
                    assert_eq!(s.queue_counters.len(), 1);
                    assert_eq!(s.queue_counters[0].id, "5");
                    assert_eq!(s.queue_counters[0].qc_no, "1");
                    assert_eq!(s.queue_counters[0].name, "Q1");
                    assert_eq!(s.queue_counters[0].node_id, "7");
                },
                edit_row: |s| {
                    let row = &mut s.queue_counters[0];
                    row.id = "6".into();
                    row.qc_no = "2".into();
                    row.name = "Q2".into();
                    row.location = "42.5".into();
                    s.draft_dirty = true;
                },
                apply_update: |ed| ed.apply_command(EditorCommand::UpdateQueueCounter(0)).mutated,
                assert_undo: |s| {
                    assert_eq!(s.model.queue_counters()[0].id, 5);
                    assert_eq!(s.queue_counters[0].id, "5", "撤销恢复草稿行 ID");
                    assert_eq!(s.queue_counters[0].qc_no, "1");
                },
                assert_redo: |s| {
                    assert_eq!(s.model.queue_counters()[0].id, 6);
                    assert_eq!(s.queue_counters[0].name, "Q2");
                },
                saved_contains: &[
                    r#"id="6""#,
                    r#"qcNo="2""#,
                    r#"qcName="Q2""#,
                    r#"keep="x""#,
                    r#"<z c="3"/>"#,
                ],
                saved_not_contains: None,
                assert_model: |m| {
                    assert_eq!(m.queue_counters().len(), 1);
                    let r = &m.queue_counters()[0];
                    assert_eq!((r.id, r.qc_no, r.node_id), (6, 2, 7));
                    assert_eq!(r.location, 42.5);
                },
                apply_remove: |ed| ed.apply_command(EditorCommand::RemoveQueueCounter(0)).mutated,
                assert_after_remove: |s| {
                    assert!(s.model.queue_counters().is_empty());
                    assert_eq!(
                        s.queue_counters.len(),
                        0,
                        "删除成功必须从表格移除草稿行（否则幽灵行残留）"
                    );
                },
                assert_after_undo_remove: |s| {
                    assert_eq!(s.model.queue_counters().len(), 1);
                    assert_eq!(s.queue_counters.len(), 1, "撤销恢复表格草稿行");
                },
                assert_before_add: |s| assert!(s.queue_counters.is_empty()),
                edit_new_row: |s| {
                    s.new_queue_counter.id = "8".into();
                    s.new_queue_counter.qc_no = "3".into();
                    s.new_queue_counter.name = "Q8".into();
                    s.new_queue_counter.location = "15".into();
                },
                apply_add: |ed| ed.apply_command(EditorCommand::AddQueueCounter).mutated,
                assert_after_add: |s| {
                    assert_eq!(
                        s.queue_counters.len(),
                        1,
                        "新增成功必须把草稿行加进表格（否则新增行不可见）"
                    );
                },
                assert_after_add_undo: |s| assert!(s.queue_counters.is_empty()),
            },
            ListFamilyRoundtripCase {
                name: "zebra_crossing",
                edit_fixture: zebra_edit_xml,
                add_fixture: zebra_edit_xml,
                diff_mod: "斑马线 修改",
                diff_rem: "斑马线 删除",
                diff_add: "斑马线 新增",
                check_loaded: |s| {
                    assert_eq!(s.zebra_crossings.len(), 1);
                    assert_eq!(s.zebra_crossings[0].id, "5");
                    assert_eq!(s.zebra_crossings[0].upper, "R:10,G:20");
                    assert_eq!(s.zebra_crossings[0].connected_areas, "1,2");
                },
                edit_row: |s| {
                    let row = &mut s.zebra_crossings[0];
                    row.id = "6".into();
                    row.upper = "R:12,G:22".into();
                    row.light_color = String::new();
                    row.connected_areas = "1".into();
                    row.area2_id = "0".into();
                    s.draft_dirty = true;
                },
                apply_update: |ed| ed.apply_command(EditorCommand::UpdateZebraCrossing(0)).mutated,
                assert_undo: |s| {
                    assert_eq!(s.model.zebra_crossings()[0].id, 5);
                    assert_eq!(s.zebra_crossings[0].id, "5", "撤销恢复草稿行 ID");
                    assert_eq!(s.zebra_crossings[0].upper, "R:10,G:20");
                },
                assert_redo: |s| {
                    assert_eq!(s.model.zebra_crossings()[0].id, 6);
                    assert_eq!(s.zebra_crossings[0].upper, "R:12,G:22");
                },
                saved_contains: &[
                    r#"id="6""#,
                    r#"lightDurationsUpper="R:12,G:22""#,
                    r#"keep="x""#,
                ],
                saved_not_contains: Some(r#"lightColor="#),
                assert_model: |m| {
                    assert_eq!(m.zebra_crossings().len(), 1);
                    let r = &m.zebra_crossings()[0];
                    assert_eq!((r.id, r.node_id, r.road_no), (6, 7, 1));
                    assert_eq!(r.light_durations_upper, "R:12,G:22");
                    assert_eq!(r.light_color, "");
                    assert_eq!(r.area2_id, 0);
                },
                apply_remove: |ed| ed.apply_command(EditorCommand::RemoveZebraCrossing(0)).mutated,
                assert_after_remove: |s| assert_eq!(s.zebra_crossings.len(), 0),
                assert_after_undo_remove: |s| assert_eq!(s.zebra_crossings.len(), 1),
                assert_before_add: |s| assert_eq!(s.zebra_crossings.len(), 1),
                edit_new_row: |s| {
                    s.new_zebra.id = "8".into();
                    s.new_zebra.node_id = "9".into();
                    s.new_zebra.connected_areas = "1".into();
                },
                apply_add: |ed| ed.apply_command(EditorCommand::AddZebraCrossing).mutated,
                assert_after_add: |s| assert_eq!(s.zebra_crossings.len(), 2),
                assert_after_add_undo: |s| assert_eq!(s.zebra_crossings.len(), 1),
            },
        ];
        for case in cases {
            let name = case.name;
            // ── 修改 → diff 修改 → 撤销/重做 → 保存并回读（未知属性 keep 与未知子节点保留）──
            let p = temp_file_with(&format!("{name}_edit"), case.edit_fixture);
            let mut ed = RoadEditor::default();
            ed.open_path(&p).unwrap();
            (case.check_loaded)(ed.session.as_ref().unwrap());
            let before = ed.session.as_ref().unwrap().snapshot();
            (case.edit_row)(ed.session.as_mut().unwrap());
            assert!(
                (case.apply_update)(&mut ed),
                "{name}: 修改应用失败: {:?}",
                ed.error
            );
            ed.session.as_mut().unwrap().push_undo(before);
            let lines = ed.diff_lines();
            assert!(
                lines.iter().any(|l| l.contains(case.diff_mod)),
                "{name}: {lines:?}"
            );
            assert!(ed.undo(), "{name}: 撤销应成功");
            (case.assert_undo)(ed.session.as_ref().unwrap());
            assert!(ed.redo(), "{name}: 重做应成功");
            (case.assert_redo)(ed.session.as_ref().unwrap());
            ed.save().unwrap();
            let raw = std::fs::read_to_string(&p).unwrap();
            for needle in case.saved_contains {
                assert!(raw.contains(needle), "{name}: 保存回写缺少 {needle}: {raw}");
            }
            if let Some(needle) = case.saved_not_contains {
                assert!(
                    !raw.contains(needle),
                    "{name}: 保存回写应移除 {needle}: {raw}"
                );
            }
            let model = NetworkEditModel::from_file(&p).unwrap();
            (case.assert_model)(&model);
            // ── 删除 → diff 删除 → 撤销 ──
            let before_remove = ed.session.as_ref().unwrap().snapshot();
            assert!(
                (case.apply_remove)(&mut ed),
                "{name}: 删除失败: {:?}",
                ed.error
            );
            ed.session.as_mut().unwrap().push_undo(before_remove);
            (case.assert_after_remove)(ed.session.as_ref().unwrap());
            assert!(
                ed.diff_lines().iter().any(|l| l.contains(case.diff_rem)),
                "{name}: 缺少删除差异行"
            );
            assert!(ed.undo(), "{name}: 删除撤销应成功");
            (case.assert_after_undo_remove)(ed.session.as_ref().unwrap());
            let _ = std::fs::remove_file(p);
            // ── 新增 → diff 新增 → 重复拒绝 → 撤销 ──
            let p2 = temp_file_with(&format!("{name}_add"), case.add_fixture);
            let mut ed2 = RoadEditor::default();
            ed2.open_path(&p2).unwrap();
            (case.assert_before_add)(ed2.session.as_ref().unwrap());
            (case.edit_new_row)(ed2.session.as_mut().unwrap());
            let before_add = ed2.session.as_ref().unwrap().snapshot();
            assert!(
                (case.apply_add)(&mut ed2),
                "{name}: 新增失败: {:?}",
                ed2.error
            );
            ed2.session.as_mut().unwrap().push_undo(before_add);
            let lines = ed2.diff_lines();
            assert!(
                lines.iter().any(|l| l.contains(case.diff_add)),
                "{name}: {lines:?}"
            );
            (case.assert_after_add)(ed2.session.as_ref().unwrap());
            assert!(!(case.apply_add)(&mut ed2), "{name}: 重复应被拒绝");
            assert!(
                ed2.error.as_deref().unwrap().contains("重复"),
                "{name}: 重复错误应说明原因: {:?}",
                ed2.error
            );
            assert!(ed2.undo(), "{name}: 新增撤销应成功");
            (case.assert_after_add_undo)(ed2.session.as_ref().unwrap());
            let _ = std::fs::remove_file(p2);
        }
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
        assert!(!ed.canvas_route_add_enabled(), "无会话默认关闭画布新增路段");
        ed.open_path(&p).unwrap();
        assert!(!ed.car_route_marker_edit_enabled(), "新会话默认关闭标记编辑");
        assert!(!ed.canvas_rsu_add_enabled(), "新会话默认关闭画布新增 RSU");
        assert!(!ed.canvas_route_add_enabled(), "新会话默认关闭画布新增路段");
        let before = ed.session.as_ref().unwrap().snapshot().to_json();
        ed.set_car_route_marker_edit(true);
        ed.set_canvas_rsu_add(true);
        ed.set_canvas_route_add(true);
        assert!(ed.car_route_marker_edit_enabled());
        assert!(ed.canvas_rsu_add_enabled());
        assert!(ed.canvas_route_add_enabled());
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
        empty.set_canvas_route_add(true);
        assert!(!empty.car_route_marker_edit_enabled());
        assert!(!empty.canvas_rsu_add_enabled());
        assert!(!empty.canvas_route_add_enabled());
        // 持久化恢复（restored 构造）后各开关回到默认关闭。
        ed.set_car_route_marker_edit(true);
        ed.set_canvas_rsu_add(true);
        ed.set_canvas_route_add(true);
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
        assert!(
            !restored.canvas_route_add_enabled(),
            "恢复会话不保留画布新增路段开关"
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
            "画布选线优先于标记删除与新增 RSU"
        );
        ed.set_car_route_marker_edit(true);
        ed.set_canvas_rsu_add(true);
        ed.set_canvas_route_add(true);
        assert_eq!(
            ed.canvas_right_click(),
            CanvasRightClick::AddRoute,
            "画布新增路段优先级最高"
        );
        ed.set_canvas_route_add(false);
        assert_eq!(
            ed.canvas_right_click(),
            CanvasRightClick::PickCarRoute,
            "关闭画布新增路段后回到画布选线"
        );
        ed.visible = false;
        assert_eq!(
            ed.canvas_right_click(),
            CanvasRightClick::None,
            "编辑器不可见时一律无动作"
        );
        let _ = std::fs::remove_file(p);
    }

    /// TD-244：拖拽会话互相独立（一个结束不复位另一个），未改动不压撤销。
    #[test]
    fn canvas_drag_sessions_are_independent_until_ended() {
        let p = temp_file_with("canvas_drag_sessions", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(
            !ed.drag_active(DragSlot::Geometry) && !ed.drag_active(DragSlot::CarRouteMarker),
            "初始无拖拽"
        );
        ed.begin_geometry_drag();
        ed.begin_car_route_marker_drag();
        assert!(ed.drag_active(DragSlot::Geometry) && ed.drag_active(DragSlot::CarRouteMarker));
        // 结束几何拖拽（未改动 ⇒ 不压撤销），标记拖拽仍在进行。
        ed.end_geometry_drag();
        assert!(!ed.drag_active(DragSlot::Geometry));
        assert!(ed.drag_active(DragSlot::CarRouteMarker), "标记拖拽仍进行中");
        assert!(!ed.can_undo(), "未改动的拖拽不得压撤销");
        ed.end_car_route_marker_drag();
        assert!(!ed.drag_active(DragSlot::CarRouteMarker), "两者都结束后复位");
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
    /// 覆盖 18 类顶层行与 1 类嵌套行草稿对应的全部 XML 段：routes / lanes / nodes / connectors /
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
    /// `doc().to_xml()` 逐字节比 + `wrapped()`；18 类顶层行、1 类嵌套行与 15 个表族新增表单逐行比。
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

    // 302528a 以 snapshot_all_tables_xml、两次车道数编辑、撤销及 mutate_every_draft
    // 保存的旧文件。仅替换本机路径并压缩空白，保留路网字节指纹。
    fn legacy_session() -> serde_json::Value {
        serde_json::from_str(include_str!("road_editor/tests/session_v1.json")).unwrap()
    }

    /// TD-279：恢复会话后 redo 必须重新标脏，并跨再次持久化/恢复保持；undo 回基线恢复干净。
    #[test]
    fn restored_session_redo_marks_dirty_and_roundtrips_dirty() {
        let net = temp_file_with("restore_redo", &snapshot_all_tables_xml());
        let dir = temp_dir("restore_redo");
        let file = dir.join("editor_session.json");
        let mut ed = RoadEditor::default();
        ed.open_path(&net).unwrap();
        let lane_count = |editor: &RoadEditor| {
            editor
                .session
                .as_ref()
                .unwrap()
                .lanes
                .iter()
                .filter(|lane| lane.road_no == 1)
                .count()
        };
        let initial_lanes = lane_count(&ed);
        assert!(ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 }).mutated);
        let changed_lanes = lane_count(&ed);
        assert_eq!(changed_lanes, initial_lanes + 1);
        assert!(ed.undo());
        assert_eq!(lane_count(&ed), initial_lanes);
        assert!(!ed.dirty(), "撤销回基线应干净");
        ed.persist_to(&file).unwrap();

        let mut restored = RoadEditor::default();
        assert!(matches!(
            restored.restore_from(&file),
            RestoreOutcome::Restored { .. }
        ));
        assert!(!restored.dirty());
        assert!(restored.redo());
        assert_eq!(lane_count(&restored), changed_lanes);
        assert!(restored.dirty(), "恢复会话后重做必须重新标脏");
        assert!(!restored.diff_lines().is_empty(), "重做后的车道差异可见");
        assert!(!restored.request_close(EditorCloseIntent::HidePanel));
        assert!(restored.resolve_close(EditorCloseChoice::Cancel).is_none());
        assert!(restored.dirty() && restored.session.as_ref().unwrap().undo_stack.len() == 1);

        restored.persist_to(&file).unwrap();
        let mut again = RoadEditor::default();
        assert!(matches!(
            again.restore_from(&file),
            RestoreOutcome::Restored { .. }
        ));
        assert!(again.dirty(), "重做后的脏状态应能跨持久化恢复");
        assert!(again.undo());
        assert_eq!(lane_count(&again), initial_lanes);
        assert!(!again.dirty(), "撤销回基线应重新变干净");
        let _ = std::fs::remove_file(net);
    }

    /// TD-279 复核：历史栈因上限截断（栈底快照已丢）时，撤销到栈空仍可能偏离基线；
    /// 脏语义必须按内容与基线的实际差异判断，不能靠栈深度。
    #[test]
    fn restored_undo_past_truncated_history_stays_dirty() {
        let net = temp_file_with("restore_undo_truncated", &snapshot_all_tables_xml());
        let dir = temp_dir("restore_undo_truncated");
        let file = dir.join("editor_session.json");
        let mut ed = RoadEditor::default();
        ed.open_path(&net).unwrap();
        let initial = ed
            .session
            .as_ref()
            .unwrap()
            .lanes
            .iter()
            .filter(|lane| lane.road_no == 1)
            .count();
        for _ in 0..2 {
            assert!(ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 }).mutated);
        }
        ed.persist_to(&file).unwrap();
        let mut restored = RoadEditor::default();
        assert!(matches!(
            restored.restore_from(&file),
            RestoreOutcome::Restored { undo: 2, redo: 0 }
        ));
        // 模拟 MAX_UNDO_STEPS：最旧的基线快照被丢弃，只剩中间态快照。
        restored.session.as_mut().unwrap().undo_stack.remove(0);
        assert!(restored.undo());
        assert_eq!(
            restored
                .session
                .as_ref()
                .unwrap()
                .lanes
                .iter()
                .filter(|lane| lane.road_no == 1)
                .count(),
            initial + 1,
            "截断后撤销不回基线"
        );
        assert!(
            restored.dirty(),
            "偏离基线必须保持脏（旧实现按 undo_stack 空判干净）"
        );
        let _ = std::fs::remove_file(net);
    }

    /// 启动恢复与 `open_path` 共用同一份 UI 瞬态复位清单。
    ///
    /// 旧实现给恢复路径手工写了更短的一份（漏 `pending_route_delete` / `new_route`），
    /// 本测试锁住「恢复后与打开后状态一致」，防止再漂移。
    #[test]
    fn restore_resets_every_ui_transient_shared_with_open_path() {
        let net = temp_file_with("restore_ui", &snapshot_all_tables_xml());
        let dir = temp_dir("restore_ui");
        let file = dir.join("editor_session.json");
        let mut old = legacy_session();
        old["path"] = net.to_string_lossy().into_owned().into();
        std::fs::write(&file, old.to_string()).unwrap();

        let mut ed = RoadEditor::default();
        ed.open_path(&net).expect("先装一个会话以开启拖拽槽");
        ed.begin_geometry_drag();
        ed.begin_car_route_marker_drag();
        ed.begin_node_drag();
        assert!(ed.drag_active(DragSlot::Geometry));
        assert!(ed.drag_active(DragSlot::CarRouteMarker));
        assert!(ed.drag_active(DragSlot::Node));
        ed.pending_route_delete = Some((1, "阻断原因".into()));
        ed.pending_discard = Some(DiscardAction::Reload);
        ed.close_intent = Some(EditorCloseIntent::HidePanel);
        ed.canvas_route_mode = true;
        ed.canvas_route_start = Some([0.0, 0.0]);
        ed.new_route.road_no = "999".into();

        assert!(matches!(ed.restore_from(&file), RestoreOutcome::Restored { .. }));
        assert!(ed.pending_route_delete.is_none(), "恢复须清级联删除确认");
        assert!(ed.pending_discard.is_none());
        assert!(ed.close_intent.is_none());
        assert!(!ed.canvas_route_mode);
        assert!(ed.canvas_route_start.is_none());
        assert!(!ed.drag_active(DragSlot::Geometry), "恢复须清几何拖拽槽");
        assert!(!ed.drag_active(DragSlot::CarRouteMarker), "恢复须清车路径标记槽");
        assert!(!ed.drag_active(DragSlot::Node), "恢复须清节点拖拽槽");
        assert_ne!(ed.new_route.road_no, "999", "新增路段表单需按新会话重建");
        assert_eq!(
            ed.new_route.road_no,
            ed.session.as_ref().unwrap().model.next_route_no().to_string()
        );
        let _ = std::fs::remove_file(net);
    }

    #[test]
    fn restore_v1_session_preserves_stack_and_replays_removals() {
        let net = temp_file_with("legacy", &snapshot_all_tables_xml());
        let dir = temp_dir("legacy");
        let file = dir.join("editor_session.json");
        let mut old = legacy_session();
        old["path"] = net.to_string_lossy().into_owned().into();
        std::fs::write(&file, old.to_string()).unwrap();
        let mut ed = RoadEditor::default();
        assert_eq!(ed.restore_from(&file), RestoreOutcome::Restored { undo: 1, redo: 1 });
        let session = ed.session.as_ref().unwrap();
        assert_eq!(session.baseline.car_routes[0].statics[0].volume, "66");
        assert_eq!(session.car_routes[0].statics[0].volume, "67");
        assert_eq!(session.car_routes[0].new_static.scr_name, "新增静态草稿");
        assert_eq!(session.new_drone_route.d_name, "新增航线草稿");
        ed.persist_to(&file).unwrap();
        assert_eq!(crate::editor_persist::read_session(&file).unwrap().unwrap(), old);
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().snapshot().to_json(), old["undo"][0]);
        assert!(ed.redo() && ed.redo());
        assert_eq!(ed.session.as_ref().unwrap().snapshot().to_json(), old["redo"][0]);
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().snapshot().to_json(), old["current"]);

        // 旧快照里 offset 和新增子行名还只是草稿，应用后才出现在模型差异中。
        let frame = ed.session.as_ref().unwrap().snapshot();
        let session = ed.session.as_mut().unwrap();
        session.car_inputs[0].small_car_ratio = "60%".into();
        session.car_inputs[0].end_time = "620".into();
        session.car_inputs[0].ci_name = "恢复后编辑".into();
        session.car_routes[0].new_static.des_road_no = "2".into();
        for command in [
            EditorCommand::UpdateSignalTiming(0),
            EditorCommand::UpdateCarInput(0),
            EditorCommand::AddStaticCarRoute(0),
        ] {
            let result = ed.apply_command(command);
            assert!(result.mutated && !result.history_barrier, "{:?}", ed.error);
        }
        ed.session.as_mut().unwrap().push_undo(frame);
        let lines = ed.diff_lines();
        for expected in [
            "信号配时 修改 #1:",
            "车辆输入 #1 时间: 10..600 → 10..620",
            "车辆输入 #1 修改:",
            "静态车辆路径 新增 父编号4 编号1:",
        ] {
            assert!(lines.iter().any(|line| line.starts_with(expected)), "{expected}");
        }
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().snapshot().to_json(), old["current"]);

        for (command, prefix) in [
            (EditorCommand::RemoveNmv(0), "非机动车输入 删除 #1: 路段1 编号7"),
            (EditorCommand::RemoveCarInput(0), "车辆输入 删除 #1: cino=5"),
            (EditorCommand::RemoveCapturePoint(0), "采集点 删除 #1: dcNo=9"),
            (EditorCommand::RemovePedInput(0), "行人输入 删除 #1: 区域2"),
            (EditorCommand::RemoveSignalTiming(0), "信号配时 删除 #1: 节点2 相位3"),
        ] {
            let before = ed.diff_lines();
            assert!(!before.iter().any(|line| line.starts_with(prefix)));
            // 表格命令只返回变更标记，无窗口测试模拟 ui() 帧末压入撤销栈。
            let frame = ed.session.as_ref().unwrap().snapshot();
            let outcome = ed.apply_command(command);
            assert!(outcome.mutated && !outcome.history_barrier, "{:?}", ed.error);
            ed.session.as_mut().unwrap().push_undo(frame);
            let after = ed.diff_lines();
            assert!(after.iter().any(|line| line.starts_with(prefix)), "{prefix}");
            assert!(ed.undo());
            assert_eq!(ed.diff_lines(), before);
            assert!(ed.redo());
            assert_eq!(ed.diff_lines(), after);
        }
        std::fs::remove_file(net).unwrap();
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn v1_snapshot_distinguishes_missing_optional_and_invalid_draft_fields() {
        let mut json = legacy_session()["current"].take();
        json["rsu"] = serde_json::Value::Null;
        json["trunk_line"] = serde_json::Value::Null;
        json["new_nmv"]["fino"] = " 非整数 ".into();
        json["extra"] = true.into();
        let snapshot = EditorSnapshot::from_json(&json).unwrap();
        assert!(snapshot.rsu.is_none() && snapshot.trunk_line.is_none());
        assert_eq!(snapshot.new_nmv.fino, " 非整数 ");
        assert!(snapshot.new_nmv.parse().is_err());
        json["new_nmv"]["fino"] = 42.into();
        json.as_object_mut().unwrap().remove("rsu");
        json.as_object_mut().unwrap().remove("trunk_line");
        assert_eq!(EditorSnapshot::from_json(&json).err().unwrap(), "会话快照缺少字段 rsu");
        json["rsu"] = serde_json::Value::Null;
        assert_eq!(EditorSnapshot::from_json(&json).err().unwrap(), "会话快照缺少字段 trunk_line");
        json["trunk_line"] = serde_json::Value::Null;
        assert!(EditorSnapshot::from_json(&json).err().unwrap().contains("NmvRow.fino"));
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

    /// TD-243：待写状态由编辑代号差派生（mark 自增 / clear 追平 / 清后再 mark 重新待写），
    /// 不再有独立的 `persist_pending: bool` 第二份真相。
    #[test]
    fn persist_pending_is_derived_from_edit_revision_counter() {
        let mut ed = RoadEditor::default();
        assert_eq!(ed.edit_revision, 0);
        assert_eq!(ed.persisted_revision, 0);
        assert!(!ed.persist_pending(), "新建编辑器不得有待写变更");

        ed.mark_persist_pending();
        assert!(ed.persist_pending());
        assert_eq!(ed.edit_revision, 1);
        assert_eq!(ed.persisted_revision, 0);

        ed.mark_persist_pending();
        assert_eq!(ed.edit_revision, 2, "连续标记每次推进代号");
        assert_eq!(ed.edit_revision - ed.persisted_revision, 2, "待写跨度可计数两次变更");

        ed.clear_persist_pending();
        assert!(!ed.persist_pending(), "清待写后代号追平");
        assert_eq!(ed.persisted_revision, ed.edit_revision);
        assert_eq!(ed.persist_due_since, None);
        assert_eq!(ed.persist_first_pending, None);

        ed.mark_persist_pending();
        assert!(ed.persist_pending(), "清后再标必须重新待写");
        assert_eq!(ed.edit_revision, 3);

        ed.clear_persist_pending();
        assert!(!ed.persist_pending());
        assert_eq!(ed.persisted_revision, 3, "clear 幂等：代号不再前进");
    }

    /// TD-261：成功变更的收口「压撤销 + 标待写」是一个调用点——两件事必须同时成立；
    /// 调用方拍不到快照（`None`）时仍要标待写、不压撤销。
    #[test]
    fn push_undo_mark_pending_pushes_undo_and_marks_together() {
        let p = temp_file_with("push_undo_mark", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let undo_before = ed.session.as_ref().unwrap().undo_stack.len();

        let before = ed.session.as_ref().unwrap().snapshot();
        ed.push_undo_mark_pending(before);
        assert!(ed.persist_pending(), "压撤销必须同时标待写");
        assert_eq!(
            ed.session.as_ref().unwrap().undo_stack.len(),
            undo_before + 1,
            "有快照必须压一步撤销"
        );

        ed.clear_persist_pending();
        ed.push_undo_mark_pending(None::<EditorSnapshot>);
        assert!(ed.persist_pending(), "无快照时仍标待写");
        assert_eq!(
            ed.session.as_ref().unwrap().undo_stack.len(),
            undo_before + 1,
            "无快照不压撤销"
        );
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

    #[test]
    fn discard_hide_panel_reload_failure_keeps_dirty_draft_and_reports_error() {
        let net = temp_file_with("discard_fail_net", &multi_lane_xml());
        let dir = temp_dir("discard_fail");
        let file = dir.join("editor_session.json");
        let mut ed = RoadEditor::default();
        ed.set_session_file(&file);
        ed.open_path(&net).unwrap();
        {
            let s = ed.session.as_mut().unwrap();
            s.routes[0].name = "未保存草稿".into();
            s.draft_dirty = true;
        }
        ed.persist_default().unwrap();
        let draft_diff = ed.diff_lines();
        assert!(!draft_diff.is_empty());
        let moved = net.with_extension("moved");
        std::fs::rename(&net, &moved).unwrap();

        assert!(!ed.request_close(EditorCloseIntent::HidePanel));
        assert!(
            ed.resolve_close(EditorCloseChoice::Discard).is_none(),
            "重载失败不得宣告放弃成功"
        );
        assert!(ed.close_intent().is_none());
        let err = ed.error.as_deref().expect("必须显式提示失败");
        assert!(
            err.contains("放弃修改失败") && err.contains("重新载入"),
            "{err}"
        );
        assert!(ed.dirty(), "失败后保留可恢复草稿");
        assert_eq!(ed.session.as_ref().unwrap().routes[0].name, "未保存草稿");
        assert_eq!(ed.diff_lines(), draft_diff, "完整保留未保存差异");
        assert!(file.is_file(), "失败时不得删除已落盘的会话快照");

        // 源文件恢复后正常放弃：回到磁盘基线、清理旧快照，重开不恢复旧草稿。
        std::fs::rename(&moved, &net).unwrap();
        assert!(!ed.request_close(EditorCloseIntent::HidePanel));
        assert_eq!(
            ed.resolve_close(EditorCloseChoice::Discard),
            Some(EditorCloseOutcome::HidePanel { reload: None })
        );
        assert!(!ed.dirty());
        assert_eq!(ed.session.as_ref().unwrap().routes[0].name, "A");
        assert!(ed.diff_lines().is_empty());
        ed.persist_default().unwrap();
        assert!(!file.exists(), "正常放弃后旧会话快照被清理");
        let mut fresh = RoadEditor::default();
        fresh.set_session_file(&file);
        assert_eq!(fresh.restore_default(), RestoreOutcome::None);
        fresh.open_path(&net).unwrap();
        assert_eq!(fresh.session.as_ref().unwrap().routes[0].name, "A");
        assert!(fresh.diff_lines().is_empty());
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

        // 路网文件在写盘前被删 ⇒ `persist_to` 仍写出快照（`source_hash` 是打开时记录的版本，
        // 不再在写盘瞬间重读磁盘），但恢复时因路网缺失被丢弃。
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
        ed.persist_to(&file).unwrap();
        assert!(file.is_file(), "快照仍可落盘，恢复时再按磁盘状态校验");
        let mut missing = RoadEditor::default();
        match missing.restore_from(&file) {
            RestoreOutcome::Discarded(reason) => {
                assert!(reason.contains("已变化或不可用"), "{reason}")
            }
            other => panic!("路网缺失应 Discarded：{other:?}"),
        }
        assert!(!file.exists());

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

    /// 外部修改发生在会话快照之前：快照必须仍记录打开时的路网指纹，
    /// 恢复不得吞并新版，原地保存拒绝覆盖，草稿可另存到新路径。
    #[test]
    fn external_edit_before_snapshot_blocks_restore_and_in_place_save() {
        let original = snapshot_all_tables_xml();
        let external = format!("{original}<!-- 快照前外部修改 -->");
        let net = temp_file_with("external_before_snapshot", &original);
        let dir = temp_dir("external_before_snapshot");
        let file = dir.join("editor_session.json");

        let mut ed = RoadEditor::default();
        ed.open_path(&net).unwrap();
        assert!(ed
            .apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 })
            .mutated);
        std::fs::write(&net, &external).unwrap();
        ed.persist_to(&file).unwrap();

        let mut fresh = RoadEditor::default();
        match fresh.restore_from(&file) {
            RestoreOutcome::Discarded(reason) => {
                assert!(reason.contains("已变化或不可用"), "{reason}");
            }
            other => panic!("快照前的外部修改不得被旧快照吞并：{other:?}"),
        }
        assert!(fresh.path().is_none(), "冲突恢复不得安装会话");
        assert!(!file.exists(), "冲突会话文件必须清理");

        let err = ed.save().unwrap_err();
        assert!(err.contains("外部"), "{err}");
        assert_eq!(
            std::fs::read_to_string(&net).unwrap(),
            external,
            "原地保存不得覆盖外部新版"
        );
        assert!(ed.dirty(), "保存被拒后草稿必须保留");
        assert!(ed.can_undo(), "保存被拒后撤销历史必须保留");

        let draft = dir.join("draft.xml");
        ed.save_as_to(draft.to_str().unwrap()).unwrap();
        assert_eq!(
            std::fs::read_to_string(&net).unwrap(),
            external,
            "另存不得触碰原路网"
        );
        assert!(draft.is_file(), "草稿必须能另存为新文件");
        assert_ne!(std::fs::read(&draft).unwrap(), external.as_bytes());
        // 另存成功后会话基于新文件，再改再保存不再误报冲突。
        assert!(ed
            .apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 })
            .mutated);
        assert_eq!(ed.save().unwrap(), draft);
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_file(net);
    }

    /// 外部修改发生在会话快照之后：恢复拒绝；已恢复与原编辑器都不得原地覆盖新版；
    /// 草稿仍可另存。
    #[test]
    fn external_edit_after_snapshot_blocks_restore_and_in_place_save() {
        let original = snapshot_all_tables_xml();
        let external = format!("{original}<!-- 快照后外部修改 -->");
        let net = temp_file_with("external_after_snapshot", &original);
        let dir = temp_dir("external_after_snapshot");
        let file = dir.join("editor_session.json");

        let mut ed = RoadEditor::default();
        ed.open_path(&net).unwrap();
        assert!(ed
            .apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 })
            .mutated);
        ed.persist_to(&file).unwrap();

        let mut restored = RoadEditor::default();
        assert!(matches!(
            restored.restore_from(&file),
            RestoreOutcome::Restored { .. }
        ));
        std::fs::write(&net, &external).unwrap();

        let mut after = RoadEditor::default();
        match after.restore_from(&file) {
            RestoreOutcome::Discarded(reason) => {
                assert!(reason.contains("已变化或不可用"), "{reason}");
            }
            other => panic!("快照后的外部修改必须拒绝恢复：{other:?}"),
        }
        assert!(after.path().is_none());

        for editor in [&mut ed, &mut restored] {
            let err = editor.save().unwrap_err();
            assert!(err.contains("外部"), "{err}");
            assert_eq!(
                std::fs::read_to_string(&net).unwrap(),
                external,
                "原地保存不得覆盖外部新版"
            );
            assert!(editor.dirty(), "保存被拒后草稿必须保留");
        }
        let draft = dir.join("restored_draft.xml");
        restored.save_as_to(draft.to_str().unwrap()).unwrap();
        assert_eq!(std::fs::read_to_string(&net).unwrap(), external);
        assert!(draft.is_file());
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_file(net);
    }

    /// T-956（批次 198 Q1 变异补漏）：`snapshot_families!` 的 `[ui ...]` 字段表生成
    /// `TABLE_UI_FIELD_SPECS`，与手写期望逐族、逐字段（名 + 宽 + 顺序）相等。
    /// 覆盖 12 个带 UI 的表族、共 86 个字段；无 `[ui]` 的族不得出现。
    #[test]
    fn generated_table_ui_field_specs_pin_exact_fields_widths_and_order() {
        let expected: &[(&str, &[(&str, f32)])] = &[
            ("nmv", &[("start_time", 40.0), ("end_time", 40.0), ("road_no", 32.0), ("fino", 32.0), ("fi_name", 90.0), ("volume", 45.0)]),
            ("car_inputs", &[("cino", 34.0), ("ci_name", 80.0), ("road_no", 30.0), ("node_id", 30.0), ("start_time", 40.0), ("end_time", 40.0), ("volume", 45.0), ("big_car_ratio", 42.0), ("mid_car_ratio", 42.0), ("small_car_ratio", 42.0)]),
            ("capture_points", &[("dc_no", 34.0), ("dc_name", 110.0), ("location", 55.0), ("node_id", 34.0), ("road_no", 34.0), ("lane_no", 34.0)]),
            ("signal_timings", &[("node_id", 34.0), ("phase_no", 34.0), ("phase_name", 70.0), ("phase_state", 60.0), ("ped_phase_state", 50.0), ("next_phase", 40.0), ("phase_duration", 40.0), ("offset", 40.0)]),
            ("greenbelts", &[("num", 40.0), ("width", 50.0), ("geom", 280.0)]),
            ("transects", &[("road_no", 36.0), ("transect_no", 36.0), ("name", 90.0), ("location", 50.0), ("coordinates", 110.0), ("section_index", 36.0)]),
            ("queue_counters", &[("id", 36.0), ("road_no", 36.0), ("qc_no", 36.0), ("name", 90.0), ("location", 50.0), ("node_id", 36.0)]),
            ("expected_speeds", &[("id", 30.0), ("start_time", 34.0), ("end_time", 34.0), ("road_no", 30.0), ("lane_no", 30.0), ("es_no", 30.0), ("name", 70.0), ("location", 40.0), ("d1", 44.0), ("d2", 44.0), ("d3", 44.0), ("d4", 44.0), ("d5", 44.0), ("d6", 44.0), ("node_id", 30.0)]),
            ("ped_areas", &[("id", 40.0), ("length", 60.0), ("x", 70.0), ("y", 70.0)]),
            ("ped_inputs", &[("area_id", 40.0), ("node_id", 40.0), ("start_time", 50.0), ("end_time", 50.0), ("volume", 50.0)]),
            ("zebra_crossings", &[("id", 36.0), ("node_id", 36.0), ("road_no", 36.0), ("upper", 90.0), ("lower", 90.0), ("light_color", 40.0), ("connected_areas", 60.0), ("area1_id", 36.0), ("area2_id", 36.0)]),
            ("drone_routes", &[("start_time", 40.0), ("end_time", 40.0), ("dno", 36.0), ("d_name", 90.0), ("start", 80.0), ("end", 80.0), ("speed", 50.0), ("height", 50.0)]),
        ];
        assert_eq!(TABLE_UI_FIELD_SPECS, expected, "生成的 [ui] 字段表与手写期望必须逐项相等");
        assert_eq!(TABLE_UI_FIELD_SPECS.len(), 12, "带 [ui] 的表族数");
        let total: usize = TABLE_UI_FIELD_SPECS.iter().map(|(_, fields)| fields.len()).sum();
        assert_eq!(total, 86, "带 [ui] 的表族字段总数");
        for absent in ["car_routes", "rsu", "trunk_line"] {
            assert!(
                TABLE_UI_FIELD_SPECS.iter().all(|(name, _)| *name != absent),
                "{absent} 没有 [ui] 声明，不得出现在清单里"
            );
        }
    }

    /// T-949R：`[diff ...]` 声明生成的 `table_diff_lines` 与改前手写版逐字一致。
    ///
    /// 夹具 = `snapshot_all_tables_xml()`；逐族 pin 确切文案：修改（10 个 index 族 + `car_inputs`
    /// 三条子行 + 按 id 对齐的 `expected_speeds` + 单值 `rsu`/`trunk_line`）、删除与新增（全部 14 族 + 单值 2 族）。
    #[test]
    fn generated_table_diff_lines_pin_exact_text() {
        let xml = snapshot_all_tables_xml();
        let p = temp_file_with("table_diff_pin", &xml);

        // —— 修改：改草稿行 0 → Update → 改后的 DTO Debug 打印整行须与模板逐字一致。
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        macro_rules! pin_mod_index {
            ($mutate:expr, $cmd:expr, $acc:ident, $prefix:literal) => {{
                let old = ed.session.as_ref().unwrap().model.$acc()[0].clone();
                ($mutate)(ed.session.as_mut().unwrap());
                assert!(ed.apply_command($cmd).mutated, "{:?}", ed.error);
                let new = ed.session.as_ref().unwrap().model.$acc()[0].clone();
                let want = format!(concat!($prefix, " 修改 #{}: {:?} → {:?}"), 1, old, new);
                let lines = ed.diff_lines();
                assert!(lines.contains(&want), "缺少确切差异行 {want:?}\n实际: {lines:?}");
            }};
        }
        pin_mod_index!(|s: &mut EditorSession| s.nmv[0].volume = "43".into(), EditorCommand::UpdateNmv(0), nmv_inputs, "非机动车输入");
        pin_mod_index!(|s: &mut EditorSession| s.capture_points[0].lane_no = "1".into(), EditorCommand::UpdateCapturePoint(0), capture_points, "采集点");
        pin_mod_index!(|s: &mut EditorSession| s.signal_timings[0].offset = "11".into(), EditorCommand::UpdateSignalTiming(0), signal_timings, "信号配时");
        pin_mod_index!(|s: &mut EditorSession| s.greenbelts[0].geom = "[0,0,0;21,0,0]".into(), EditorCommand::UpdateGreenbelt(0), greenbelts, "绿化带");
        pin_mod_index!(|s: &mut EditorSession| s.transects[0].section_index = "2".into(), EditorCommand::UpdateTransect(0), transects, "断面");
        pin_mod_index!(|s: &mut EditorSession| s.queue_counters[0].name = "排队5改".into(), EditorCommand::UpdateQueueCounter(0), queue_counters, "排队计数器");
        pin_mod_index!(|s: &mut EditorSession| s.ped_areas[0].y = "-3.75".into(), EditorCommand::UpdatePedArea(0), ped_areas, "行人区");
        pin_mod_index!(|s: &mut EditorSession| s.ped_inputs[0].volume = "301".into(), EditorCommand::UpdatePedInput(0), ped_inputs, "行人输入");
        pin_mod_index!(|s: &mut EditorSession| {
            s.zebra_crossings[0].light_color = "R,Y".into();
            s.zebra_crossings[0].connected_areas = "2".into();
        }, EditorCommand::UpdateZebraCrossing(0), zebra_crossings, "斑马线");
        pin_mod_index!(|s: &mut EditorSession| s.drone_routes[0].height = "56.25".into(), EditorCommand::UpdateDroneRoute(0), drone_routes, "无人机航线");

        // 车辆输入（`[diff custom]` 手写钩子）：修改拆成「时间 / 流量 / 其它」三条子行。
        let old = ed.session.as_ref().unwrap().model.car_inputs()[0].clone();
        {
            let s = ed.session.as_mut().unwrap();
            s.car_inputs[0].start_time = "20".into();
            s.car_inputs[0].volume = "99".into();
            s.car_inputs[0].ci_name = "车辆输入5改".into();
        }
        assert!(ed.apply_command(EditorCommand::UpdateCarInput(0)).mutated, "{:?}", ed.error);
        let new = ed.session.as_ref().unwrap().model.car_inputs()[0].clone();
        let lines = ed.diff_lines();
        for want in [
            "车辆输入 #1 时间: 10..600 → 20..600".to_string(),
            "车辆输入 #1 流量: 88 → 99".to_string(),
            format!("车辆输入 #1 修改: {old:?} → {new:?}"),
        ] {
            assert!(lines.contains(&want), "缺少确切差异行 {want:?}\n实际: {lines:?}");
        }

        // 期望速度（按 id 对齐）：行号取 `id` 字段而不是下标 1。
        let old = ed.session.as_ref().unwrap().model.expected_speeds()[0].clone();
        ed.session.as_mut().unwrap().expected_speeds[0].d6 = "61".into();
        assert!(ed.apply_command(EditorCommand::UpdateExpectedSpeed(0)).mutated, "{:?}", ed.error);
        let new = ed.session.as_ref().unwrap().model.expected_speeds()[0].clone();
        let want = format!("期望速度 修改 #{}: {:?} → {:?}", new.id, old, new);
        assert!(ed.diff_lines().contains(&want), "{:?}", ed.diff_lines());

        // 单值族：RSU / 干线。
        let old = ed.session.as_ref().unwrap().model.rsu().unwrap().clone();
        {
            let row = ed.session.as_mut().unwrap().rsu.as_mut().unwrap();
            row.name = "RSU_9改".into();
            row.radius = "151".into();
        }
        assert!(ed.apply_command(EditorCommand::UpdateRsu).mutated, "{:?}", ed.error);
        let new = ed.session.as_ref().unwrap().model.rsu().unwrap().clone();
        let want = format!("RSU 修改: {old:?} → {new:?}");
        assert!(ed.diff_lines().contains(&want), "{:?}", ed.diff_lines());

        let old = ed.session.as_ref().unwrap().model.trunk_line().unwrap().clone();
        ed.session.as_mut().unwrap().trunk_line.as_mut().unwrap().trunk_name = "干线6改".into();
        assert!(ed.apply_command(EditorCommand::UpdateTrunkLine).mutated, "{:?}", ed.error);
        let new = ed.session.as_ref().unwrap().model.trunk_line().unwrap().clone();
        let want = format!("干线 修改: {old:?} → {new:?}");
        assert!(ed.diff_lines().contains(&want), "{:?}", ed.diff_lines());

        // —— 删除：同一会话里逐族删行 0（行人区须先删引用它的行人输入）→ 断言确切「删除」整行。
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        macro_rules! pin_rem {
            ($cmd:expr, $want:literal) => {{
                assert!(ed.apply_command($cmd).mutated, "{:?}", ed.error);
                let lines = ed.diff_lines();
                assert!(lines.iter().any(|line| line == $want), "缺少确切差异行 {:?}\n实际: {lines:?}", $want);
            }};
        }
        pin_rem!(EditorCommand::RemoveNmv(0), "非机动车输入 删除 #1: 路段1 编号7 名称\"非机动车输入7\"");
        pin_rem!(EditorCommand::RemoveCarInput(0), "车辆输入 删除 #1: cino=5 路段2 名称\"车辆输入5\"");
        pin_rem!(EditorCommand::RemoveCapturePoint(0), "采集点 删除 #1: dcNo=9 名称\"采集点9\"");
        pin_rem!(EditorCommand::RemoveSignalTiming(0), "信号配时 删除 #1: 节点2 相位3 名称\"相位3\"");
        pin_rem!(EditorCommand::RemoveRsu, "RSU 删除: 名称\"RSU_9\" 编号9");
        pin_rem!(EditorCommand::RemoveGreenbelt(0), "绿化带 删除 #1: num=3");
        pin_rem!(EditorCommand::RemoveTransect(0), "断面 删除 #1: 路段2 编号4");
        pin_rem!(EditorCommand::RemoveQueueCounter(0), "排队计数器 删除 #1: id=2 路段1 编号5");
        pin_rem!(EditorCommand::RemoveExpectedSpeed(0), "期望速度 删除 #3: id=3 路段1/车道2 编号8");
        pin_rem!(EditorCommand::RemovePedInput(0), "行人输入 删除 #1: 区域2 时间100..200");
        pin_rem!(EditorCommand::RemovePedArea(0), "行人区 删除 #1: id=2");
        pin_rem!(EditorCommand::RemoveZebraCrossing(0), "斑马线 删除 #1: id=5 路口2 路段1");
        pin_rem!(EditorCommand::RemoveTrunkLine, "干线 删除: 编号6 名称\"干线6\"");
        pin_rem!(EditorCommand::RemoveDroneRoute(0), "无人机航线 删除 #1: dno=2 名称\"无人机2\"");

        // —— 新增：同一会话里逐族用默认新增表单加一行 → 断言确切「新增」整行。
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        macro_rules! pin_add {
            ($cmd:expr, $want:literal) => {{
                assert!(ed.apply_command($cmd).mutated, "{:?}", ed.error);
                let lines = ed.diff_lines();
                assert!(lines.iter().any(|line| line == $want), "缺少确切差异行 {:?}\n实际: {lines:?}", $want);
            }};
        }
        pin_add!(EditorCommand::AddNmv, "非机动车输入 新增 #2: 路段1 编号1 名称\"非机动车输入1\" 时间0..3600 流量100");
        pin_add!(EditorCommand::AddCarInput, "车辆输入 新增 #2: cino=1 路段1 名称\"车辆输入1\" 时间0..3600 流量100");
        pin_add!(EditorCommand::AddCapturePoint, "采集点 新增 #2: dcNo=1 名称\"采集点1\" 路段1/车道1 位置0");
        pin_add!(EditorCommand::AddSignalTiming, "信号配时 新增 #2: 节点1 相位1 名称\"相位1\" 状态\"GGG\" 时长20 相位差0");
        pin_add!(EditorCommand::AddGreenbelt, "绿化带 新增 #2: num=1 宽度3.5 点数2");
        pin_add!(EditorCommand::AddTransect, "断面 新增 #2: 路段1 编号1 名称\"\" 位置0 段索引0");
        pin_add!(EditorCommand::AddQueueCounter, "排队计数器 新增 #2: id=1 路段1 编号1 名称\"\" 位置0 路口0");
        pin_add!(EditorCommand::AddExpectedSpeed, "期望速度 新增 #1: id=1 路段1/车道1 编号1 名称\"\" 时间0..0 位置0");
        pin_add!(EditorCommand::AddPedArea, "行人区 新增 #2: id=1 边长10 位置(0,0)");
        ed.session.as_mut().unwrap().new_ped_input.area_id = "2".into();
        pin_add!(EditorCommand::AddPedInput, "行人输入 新增 #2: 区域2 路口0 时间0..0 人次0");
        ed.session.as_mut().unwrap().new_zebra.connected_areas = "1".into();
        pin_add!(EditorCommand::AddZebraCrossing, "斑马线 新增 #2: id=1 路口0 路段1 连接区域\"1\"");
        pin_add!(EditorCommand::AddDroneRoute, "无人机航线 新增 #2: dno=1 名称\"\" 时间0..3600 起点\"\" 终点\"\" 速度0 高度0");

        // 单值族新增：去掉 `<rsus>` / `<trunkLine>` 的新会话上用默认新增表单。
        let no_rsu = xml.replace(
            r#"<rsus><rsu rsuName="RSU_9" location="[12.5,30.5]" radius="150.5" rsuNo="9" roadNo="2" status="false"/></rsus>"#,
            "",
        );
        let p2 = temp_file_with("table_diff_pin_no_rsu", &no_rsu);
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        assert!(ed2.apply_command(EditorCommand::AddRsu).mutated, "{:?}", ed2.error);
        let lines = ed2.diff_lines();
        assert!(
            lines.iter().any(|line| line == "RSU 新增: 名称\"RSU_1\" 编号1 位置[0,0] 半径200 路段1 启用true"),
            "{lines:?}"
        );

        let no_trunk = xml.replace(
            r#"<trunkLine trunkNo="6" trunkName="干线6" maxEdgeClo="7" minEdgeClo="8" maxEdgeId="9" minEdgeId="10"/>"#,
            "",
        );
        let p3 = temp_file_with("table_diff_pin_no_trunk", &no_trunk);
        let mut ed3 = RoadEditor::default();
        ed3.open_path(&p3).unwrap();
        assert!(ed3.apply_command(EditorCommand::AddTrunkLine).mutated, "{:?}", ed3.error);
        let lines = ed3.diff_lines();
        assert!(
            lines.iter().any(|line| line == "干线 新增: 编号1 名称\"干线\" 最小路段0 最大路段0 最小里程桩0 最大里程桩0"),
            "{lines:?}"
        );

        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_file(p2);
        let _ = std::fs::remove_file(p3);
    }

    #[test]
    fn add_route_command_updates_model_and_undo_redo() {
        let p = temp_file_with("add_route", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.new_route.road_no = "2".into();
        ed.new_route.name = "新路".into();
        ed.new_route.lane_num = "2".into();
        ed.new_route.geom = "[200,0,0;250,0,0]".into();
        let outcome = ed.apply_command(EditorCommand::AddRoute);
        assert!(outcome.mutated, "{:?}", ed.error);
        let session = ed.session.as_ref().unwrap();
        let added = session.model.routes().iter().find(|r| r.road_no == 2).unwrap();
        assert_eq!(added.width, 7.0);
        assert_eq!(added.lane_num, 2);
        assert_eq!(session.lanes.iter().filter(|l| l.road_no == 2).count(), 2);
        assert_eq!(ed.new_route.road_no, "3");
        assert!(ed.undo());
        assert!(ed.session.as_ref().unwrap().model.routes().iter().all(|r| r.road_no != 2));
        assert!(ed.redo());
        assert!(ed.session.as_ref().unwrap().model.routes().iter().any(|r| r.road_no == 2));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn delete_route_requires_confirmation_when_referenced_and_cascade_undoes() {
        let xml = multi_lane_xml().replace(
            "</root>",
            r#"<connectors><connector nodeId="2" fromEdge="1" fromLane="1" toEdge="1" toLane="2" length="1.0" speed="30.0" linkIndex="1" shape="[0,0][0,0][0,0][0,0]"/></connectors><carRoutes><carRoute carRouteNo="1" crName="p" roadNo="1" location="0" carClass="" allCarType="false" nodeId="2"><staticCarRoutes staticCarRouteNo="1" scrName="s" carRouteNo="1" desRoadNo="1" location="0" volume="100" nodeId="2"/></carRoute></carRoutes><carInputs><carInput startTime="0" endTime="10" roadNo="1" cino="1" ciName="ci" volume="1" nodeId="2" bigCarRatio="0%" midCarRatio="0%" smallCarRatio="100%"/></carInputs></root>"#,
        );
        let p = temp_file_with("delete_route", &xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let blocked = ed.apply_command(EditorCommand::RequestRemoveRoute(1));
        assert!(!blocked.mutated);
        assert!(ed.pending_route_delete.is_some(), "{:?}", ed.error);
        assert!(ed.session.as_ref().unwrap().model.routes().iter().any(|r| r.road_no == 1));
        let cascaded = ed.apply_command(EditorCommand::ConfirmRemoveRoute(1));
        assert!(cascaded.mutated, "{:?}", ed.error);
        assert!(ed.pending_route_delete.is_none());
        assert!(ed.session.as_ref().unwrap().model.routes().is_empty());
        assert!(ed.session.as_ref().unwrap().model.connectors().is_empty());
        assert!(ed.session.as_ref().unwrap().car_routes.is_empty(), "car_routes 草稿应随级联清空");
        assert!(ed.session.as_ref().unwrap().car_inputs.is_empty(), "car_inputs 草稿应随级联清空");
        assert!(ed.session.as_ref().unwrap().unapplied_table_drafts().is_empty(), "级联后草稿必须与模型一致，保存不得被阻断");
        assert!(ed.undo());
        assert!(ed.session.as_ref().unwrap().model.routes().iter().any(|r| r.road_no == 1));
        assert_eq!(ed.session.as_ref().unwrap().model.connectors().len(), 1);
        assert_eq!(ed.session.as_ref().unwrap().car_routes.len(), 1);
        assert_eq!(ed.session.as_ref().unwrap().car_inputs.len(), 1);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn node_drag_updates_endpoints_as_one_undo_step() {
        let xml = multi_lane_xml()
            .replace(
                r#"<route roadNo="1" capacity="10""#,
                r#"<route roadNo="1" upNodeId="1" downNodeId="2" capacity="10""#,
            )
            .replace(
                "</root>",
                r#"<nodes><node num="1" x="0" y="0" z="3"/><node num="2" x="100" y="0" z="4"/></nodes></root>"#,
            );
        let p = temp_file_with("node_drag", &xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.session.as_mut().unwrap().node_edit = true;
        ed.begin_node_drag();
        ed.move_node_linked(2, 5.0, -2.0).unwrap();
        ed.move_node_linked(2, 1.0, 0.0).unwrap();
        ed.end_node_drag();
        let route = ed.session.as_ref().unwrap().model.routes()[0].clone();
        assert_eq!((route.geom[1].x, route.geom[1].y), (106.0, -2.0));
        let node = ed.session.as_ref().unwrap().model.nodes()[1].clone();
        assert_eq!((node.x, node.y, node.z), (106.0, -2.0, 4.0));
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().model.routes()[0].geom[1].x, 100.0);
        assert_eq!(ed.session.as_ref().unwrap().model.nodes()[1].x, 100.0);
        assert!(ed.redo());
        assert_eq!(ed.session.as_ref().unwrap().model.routes()[0].geom[1].x, 106.0);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn pick_node_prefers_nearest_within_radius() {
        let camera = Camera::default();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let nodes = [(1, [0.0, 0.0]), (2, [100.0, 0.0])];
        let pointer = camera.world_to_screen([100.0, 0.0], rect);
        assert_eq!(pick_node(&camera, rect, &nodes, pointer, 12.0), Some(2));
        assert_eq!(pick_node(&camera, rect, &nodes, pointer + egui::vec2(100.0, 0.0), 12.0), None);
    }

    #[test]
    fn pick_nodes_in_rect_selects_only_inside_and_sorts() {
        let camera = Camera::default();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let nodes = [(3, [100.0, 0.0]), (1, [0.0, 0.0]), (2, [300.0, 200.0])];
        let s1 = camera.world_to_screen([0.0, 0.0], rect);
        let s2 = camera.world_to_screen([100.0, 0.0], rect);
        let from = egui::pos2(s1.x.min(s2.x) - 1.0, s1.y.min(s2.y) - 1.0);
        let to = egui::pos2(s1.x.max(s2.x) + 1.0, s1.y.max(s2.y) + 1.0);
        assert_eq!(pick_nodes_in_rect(&camera, rect, &nodes, from, to), vec![1, 3]);
        assert!(pick_nodes_in_rect(&camera, rect, &nodes, from, from).is_empty());
        assert!(pick_nodes_in_rect(&camera, rect, &[(9, [f64::NAN, 0.0])], from, to).is_empty());
    }

    #[test]
    fn add_route_bad_form_does_not_mutate_or_push_undo() {
        let p = temp_file_with("add_route_bad", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.new_route.road_no = "x".into();
        let outcome = ed.apply_command(EditorCommand::AddRoute);
        assert!(!outcome.mutated);
        assert!(ed.error.is_some());
        assert_eq!(ed.session.as_ref().unwrap().model.routes().len(), 1);
        assert!(!ed.can_undo());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn add_route_save_reload_roundtrip_through_editor() {
        let input = include_str!("../../src/network_edit/testdata/highm_decoded.xml");
        let p = temp_file_with("add_route_roundtrip", input);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.new_route.road_no = "6".into();
        ed.new_route.name = "roundtrip".into();
        ed.new_route.lane_num = "1".into();
        ed.new_route.geom = "[200,0,0;250,0,0]".into();
        assert!(ed.apply_command(EditorCommand::AddRoute).mutated, "{:?}", ed.error);
        let _ = ed.apply_command(EditorCommand::RequestSavePreview);
        let outcome = ed.apply_command(EditorCommand::ConfirmSavePreview);
        assert!(matches!(outcome.action, Some(RoadEditorAction::Reload(_))), "{:?}", ed.error);
        ed.open_path(&p).unwrap();
        assert!(ed.session.as_ref().unwrap().model.routes().iter().any(|r| r.road_no == 6));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn phase_state_preview_maps_sorted_link_index_to_lights() {
        let xml = r#"<root><connectors>
            <connector nodeId="2" fromEdge="1" fromLane="1" toEdge="2" toLane="1" linkIndex="2" length="1" shape="[0,0][0,0][0,0][0,0]"/>
            <connector nodeId="2" fromEdge="2" fromLane="1" toEdge="3" toLane="1" linkIndex="1" length="1" shape="[0,0][0,0][0,0][0,0]"/>
        </connectors></root>"#;
        let model = NetworkEditModel::from_text(xml).expect("connectors fixture");
        let mut timing = SignalTimingRow {
            node_id: "2".into(),
            phase_no: "1".into(),
            phase_name: "p".into(),
            phase_state: "GR".into(),
            ped_phase_state: String::new(),
            next_phase: "1".into(),
            phase_duration: "10".into(),
            offset: "0".into(),
        };
        assert_eq!(phase_state_preview(&model, &timing), vec![(1, "green"), (2, "red")]);
        timing.phase_state = "Gx".into();
        assert_eq!(phase_state_preview(&model, &timing), vec![(1, "green"), (2, "off")]);
    }

    /// 越界/非正 `linkIndex` 在 preview 内显式跳过（不依赖上游过滤不变量），合法灯位口径不变。
    #[test]
    fn phase_state_preview_skips_nonpositive_links_with_explicit_guard() {
        let xml = r#"<root><connectors>
            <connector nodeId="2" fromEdge="1" fromLane="1" toEdge="2" toLane="1" linkIndex="0" length="1" shape="[0,0][0,0][0,0][0,0]"/>
            <connector nodeId="2" fromEdge="1" fromLane="1" toEdge="2" toLane="1" linkIndex="-1" length="1" shape="[0,0][0,0][0,0][0,0]"/>
            <connector nodeId="2" fromEdge="1" fromLane="1" toEdge="2" toLane="1" linkIndex="2" length="1" shape="[0,0][0,0][0,0][0,0]"/>
            <connector nodeId="2" fromEdge="2" fromLane="1" toEdge="3" toLane="1" linkIndex="1" length="1" shape="[0,0][0,0][0,0][0,0]"/>
        </connectors></root>"#;
        let model = NetworkEditModel::from_text(xml).expect("connectors fixture");
        let timing = SignalTimingRow {
            node_id: "2".into(),
            phase_no: "1".into(),
            phase_name: "p".into(),
            phase_state: "GR".into(),
            ped_phase_state: String::new(),
            next_phase: "1".into(),
            phase_duration: "10".into(),
            offset: "0".into(),
        };
        assert_eq!(
            phase_state_preview(&model, &timing),
            vec![(1, "green"), (2, "red")],
            "0/-1 灯位跳过；合法灯位排序/颜色不变"
        );
    }

    #[test]
    fn gui_phase_state_light_matches_signal_mapping() {
        use liikesim_rs::signal::{Light, light_of_char};

        let state = "GYRxz";
        for (idx, ch) in state.chars().enumerate() {
            let link = idx as i32 + 1;
            assert_eq!(
                phase_state_light_kind(state, link),
                light_of_char(ch),
                "kind 必须来自 signal::light_of_char（link {link} ch {ch:?}）"
            );
            assert_eq!(
                phase_state_light(state, link),
                light_of_char(ch).map(Light::display_name),
                "显示名必须来自 Light::display_name（link {link} ch {ch:?}）"
            );
        }
        assert_eq!(phase_state_light("GYR", 1), Some("green"));
        assert_eq!(phase_state_light("GYR", 2), Some("yellow"));
        assert_eq!(phase_state_light("GYR", 3), Some("red"));
        assert_eq!(phase_state_light("GyR", 2), None, "小写 y 非法");
        assert_eq!(
            phase_state_light("RGY", 1),
            Some("red"),
            "首字符 R 映射 red（防固定颜色）"
        );
        for bad_link in [0, -1, -7, i32::MIN] {
            assert_eq!(phase_state_light("GYR", bad_link), None, "link {bad_link}");
            assert_eq!(phase_state_light_kind("GYR", bad_link), None, "link {bad_link}");
        }
        for out_of_range in [4, 9, 100, i32::MAX] {
            assert_eq!(phase_state_light("GYR", out_of_range), None, "越界 {out_of_range}");
            assert_eq!(
                phase_state_light_kind("GYR", out_of_range),
                None,
                "越界 {out_of_range}"
            );
        }
        assert_eq!(phase_state_light("", 1), None, "空串无字符");
        assert_eq!(phase_state_light_kind("", 1), None, "空串无字符");
        assert_eq!(phase_state_light("绿", 1), None, "宽字符按字符位且未识别 → None");
        assert_eq!(phase_state_light_kind("绿", 1), None, "宽字符按字符位且未识别");
        assert_eq!(phase_state_light("x", 1), None, "非法字符 → None（展示按 off）");
        assert_eq!(phase_state_light_kind("x", 1), None);
    }

    /// 五族引用路段 1 的夹具：carRoutes(含静态子行)/carInputs/nmv/transects/capturePoints
    /// 各有一条引用路段 1；其余表族（rsu/trunkLine/droneRoutes/signalTimings）不引用路段 1。
    fn cascade_five_families_xml() -> String {
        r#"<?xml version="1.0" encoding="UTF-8"?><root>
  <routes><route roadNo="1" upNodeId="1" downNodeId="2" capacity="120" name="主路" desp="东向" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/><route roadNo="2" upNodeId="2" downNodeId="3" capacity="80" name="辅路" desp="北向" laneNum="1" length="50.0" width="3.5" roadLevel="2" geom="[100,0,0;100,50,0]"/></routes>
  <lanes><lane roadsegId="1" laneNo="1" nodeId="2" speed="16.5" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/><lane roadsegId="2" laneNo="1" nodeId="3" speed="18.5" width="3.5" acceleration="false" allow="" disallow="" changeLeft="" changeRight=""/></lanes>
  <nodes><node num="1" x="0.0" y="0.0" z="0.0"/><node num="2" x="100.0" y="0.0" z="0.0"/><node num="3" x="100.0" y="50.0" z="0.0"/></nodes>
  <connectors><connector nodeId="2" fromEdge="1" fromLane="1" toEdge="2" toLane="1" linkIndex="1" speed="10.0" length="5.0" shape="[100,0;100,5]"/></connectors>
  <nonMotorizedVehicles><nonMotorizedVehInput startTime="0" endTime="3600" roadNo="1" fino="7" fiName="非机动车输入7" volume="42"/></nonMotorizedVehicles>
  <carInputs><carInput cino="5" ciName="车辆输入5" roadNo="1" nodeId="2" startTime="10.0" endTime="600.0" volume="88.0" bigCarRatio="10%" midCarRatio="30%" smallCarRatio="60%"/></carInputs>
  <dataCapturePoints><capturePoint dcNo="9" dcName="采集点9" location="12.5" nodeId="2" roadNo="1" laneNo="1"/></dataCapturePoints>
  <signalTimings><signalTiming nodeId="2" phaseNo="3" phaseName="相位3" phaseState="GGR" pedPhaseState="RRG" nxtPhaseState="1" phaseDuration="35" offset="7"/></signalTimings>
  <carRoutes><carRoute carRouteNo="4" crName="车辆路径4" roadNo="1" location="8.5" carClass="car" allCarType="true" nodeId="2"><staticCarRoutes staticCarRouteNo="6" scrName="静态6" carRouteNo="4" desRoadNo="1" location="40.5" volume="66" nodeId="3"/></carRoute></carRoutes>
  <transects><transect roadNo="1" transectNo="4" transectName="断面4" location="22.5" coordinates="1,2;3,4" sectionIndex="1"/></transects>
  <rsus><rsu rsuName="RSU_9" location="[112.5,30.5]" radius="150.5" rsuNo="9" roadNo="2" status="false"/></rsus>
  <trunkLine trunkNo="6" trunkName="干线6" maxEdgeClo="7" minEdgeClo="8" maxEdgeId="9" minEdgeId="10"/>
  <droneRoutes><droneRoute startTime="0" endTime="1200" dno="2" dName="无人机2" start="1,2" end="3,4" speed="12.5" height="55.5"/></droneRoutes>
</root>"#
            .to_string()
    }

    /// 非测试区源码（`#[cfg(test)] mod tests` 之前；统一成 LF 后截取），供源码扫描门禁使用。
    fn production_source() -> String {
        let source = include_str!("road_editor.rs").replace("\r\n", "\n");
        let marker = "#[cfg(test)]\nmod tests {";
        let end = source.find(marker).expect("测试模块标记");
        source[..end].to_string()
    }

    /// 把源码掩掉注释/字面量后去掉全部空白（跨行调用也能被字符串扫描命中；门禁与自测共用）。
    fn compact_code(src: &str) -> String {
        crate::test_scan::mask_code_only(src)
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect()
    }

    /// 去掉全部空白后的**代码**（非测试区源码）；源码扫描门禁只看真正的代码，
    /// 注释/字符串里的同形文本既不会假红也不会假绿。
    fn compact_production_source() -> String {
        compact_code(&production_source())
    }

    /// JSON 对象排序键列表（v1 形状断言共用：payload 顶层键与 `current` 快照键）。
    fn sorted_json_keys(value: &serde_json::Value) -> Vec<String> {
        let mut keys: Vec<String> = value
            .as_object()
            .expect("v1 载荷必须是 JSON 对象")
            .keys()
            .cloned()
            .collect();
        keys.sort();
        keys
    }

    #[test]
    fn commit_model_reports_exact_changed_tables() {
        let p = temp_file_with("gateway_diff", &cascade_five_families_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let s = ed.session.as_mut().unwrap();
        let committed = s
            .commit_model(CommitPolicy::Topology, |m| {
                m.remove_route(1, DeletePolicy::Cascade)
            })
            .expect("级联删路段");
        assert_eq!(
            committed.changed.families,
            vec!["nmv", "car_inputs", "capture_points", "car_routes", "transects"],
            "只报告模型 DTO 实际变化的表族，按声明顺序"
        );
        assert!(committed.changed.routes && committed.changed.lanes);
        assert!(!committed.changed.nodes, "删路段不改节点");
        assert!(s.unapplied_table_drafts().is_empty());
        assert!(s.model.car_inputs().is_empty() && s.car_inputs.is_empty());

        // 连接器新增不改变任何表族（连接器不在 18 张草稿表内）。
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" laneNum="2" width="7.0" upNodeId="0" downNodeId="1" geom="[2612.13,1981.81,0;2821.36,1980.78,0]"/><route roadNo="2" laneNum="3" width="10.5" upNodeId="1" downNodeId="2" geom="[2841.68,1982.57,0;2954.22,1982.50,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" width="3.5" speed="30.0"/><lane roadsegId="1" laneNo="2" width="3.5" speed="30.0"/><lane roadsegId="2" laneNo="1" width="3.5" speed="30.0"/><lane roadsegId="2" laneNo="2" width="3.5" speed="30.0"/><lane roadsegId="2" laneNo="3" width="3.5" speed="30.0"/></lanes><connectors><connector nodeId="1" fromEdge="1" fromLane="1" toEdge="2" toLane="1" length="20.33" speed="30.0" linkIndex="2" shape="[2821.343,1977.28][2821.36,1980.78][2841.677,1977.32][2841.679,1980.82]"/></connectors></root>"#;
        let p2 = temp_file_with("gateway_diff_addconn", xml);
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        let s2 = ed2.session.as_mut().unwrap();
        let added = s2
            .commit_model(CommitPolicy::ApplyNone, |m| m.add_connector(1, 2, 2, 2))
            .expect("新增连接器");
        assert!(added.changed.families.is_empty());
        assert_eq!(s2.model.connectors().len(), 2);

        // 简单节点联动不改变任何表族。
        let xml = multi_lane_xml()
            .replace(
                r#"<route roadNo="1" capacity="10""#,
                r#"<route roadNo="1" upNodeId="1" downNodeId="2" capacity="10""#,
            )
            .replace(
                "</root>",
                r#"<nodes><node num="1" x="0" y="0" z="3"/><node num="2" x="100" y="0" z="4"/></nodes></root>"#,
            );
        let p3 = temp_file_with("gateway_diff_nodedrag", &xml);
        let mut ed3 = RoadEditor::default();
        ed3.open_path(&p3).unwrap();
        let s3 = ed3.session.as_mut().unwrap();
        let moved = s3
            .commit_model(CommitPolicy::Topology, |m| {
                m.move_node_linked(2, 5.0, -2.0)
            })
            .expect("联动节点");
        assert!(moved.changed.families.is_empty(), "简单节点拖动不改变任何表族");
        assert!(moved.changed.routes && moved.changed.nodes && !moved.changed.lanes);

        // 信号配时导入只影响 signal_timings。
        let p4 = temp_file_with("gateway_diff_signal", &mini_xml());
        let mut ed4 = RoadEditor::default();
        ed4.open_path(&p4).unwrap();
        let s4 = ed4.session.as_mut().unwrap();
        let text = r#"<root><signalTimings><signalTiming nodeId="2" phaseNo="1" phaseName="A" phaseState="GGR" nxtPhaseState="2" phaseDuration="20" offset="1"/><signalTiming nodeId="2" phaseNo="2" phaseName="B" phaseState="GGG" pedPhaseState="r" nxtPhaseState="1" phaseDuration="30" offset="0"/></signalTimings></root>"#;
        let imported = s4
            .commit_model(CommitPolicy::DirectOverwrite(&[TableFamily::signal_timings]), |m| {
                m.import_signal_timings_xml(text)
            })
            .expect("导入配时");
        assert_eq!(imported.value, 2);
        assert_eq!(imported.changed.families, vec!["signal_timings"]);
        assert_eq!(s4.signal_timings.len(), 2);
        assert!(s4.unapplied_table_drafts().is_empty());

        for file in [p, p2, p3, p4] {
            let _ = std::fs::remove_file(file);
        }
    }

    #[test]
    fn table_family_all_matches_declaration_order() {
        let names: Vec<&'static str> = TableFamily::ALL.iter().map(|family| family.name()).collect();
        assert_eq!(
            names,
            vec![
                "nmv",
                "car_inputs",
                "capture_points",
                "signal_timings",
                "car_routes",
                "rsu",
                "greenbelts",
                "transects",
                "queue_counters",
                "expected_speeds",
                "ped_areas",
                "ped_inputs",
                "zebra_crossings",
                "trunk_line",
                "drone_routes",
            ],
            "TableFamily 与 snapshot_families! 的 15 族声明同源且顺序一致"
        );
    }

    #[test]
    fn typed_family_refresh_rebuilds_only_listed_family_and_keeps_pending_raw_text() {
        let p = temp_file_with("typed_family_refresh", &cascade_five_families_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_mut().unwrap();
            s.car_inputs[0].volume = "pending-car-input".into();
            s.signal_timings[0].offset = "99".into();
            assert_eq!(
                s.unapplied_table_drafts(),
                vec!["car_inputs", "signal_timings"]
            );
            // 调用方给网关的族集合已类型化：只重建列出的 signal_timings，其他族 pending 原文保留。
            s.refresh_family_drafts(&[TableFamily::signal_timings]);
            assert_eq!(s.signal_timings[0].offset, "7", "列出的族按模型重建");
            assert_eq!(s.model.signal_timings()[0].offset, 7);
            assert_eq!(
                s.car_inputs[0].volume, "pending-car-input",
                "未列出的族草稿原文原样保留"
            );
            assert_eq!(s.unapplied_table_drafts(), vec!["car_inputs"]);
            // 空族集合不改任何草稿。
            s.signal_timings[0].offset = "88".into();
            s.refresh_family_drafts(&[]);
            assert_eq!(s.signal_timings[0].offset, "88");
            assert_eq!(s.car_inputs[0].volume, "pending-car-input");
        }
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn direct_rows_reconcile_patches_only_changed_fields_and_preserves_raw_text() {
        let p = temp_file_with("direct_rows_patch", &cascade_five_families_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_mut().unwrap();
            s.car_routes[0].car_route_no = "7".into();
            s.car_routes[0].location = "9.50".into();
            s.car_routes[0].statics[0].volume = "0100".into();
            s.car_routes[0].statics[0].scr_name = "保持".into();
            s.car_route_pick_parent = Some(4);
        }
        assert!(ed.apply_command(EditorCommand::UpdateCarRoute(0)).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.car_routes()[0].car_route_no, 7);
            assert_eq!(s.model.car_routes()[0].location, 9.5);
            let child_model = &s.model.static_car_routes(0).unwrap()[0];
            assert_eq!(child_model.car_route_no, 7, "模型已级联子行父编号");
            assert_eq!(child_model.volume, 66);

            let parent = &s.car_routes[0];
            assert_eq!(parent.car_route_no, "7");
            assert_eq!(parent.location, "9.50", "来源行原文保留（parse==新模型，整行跳过）");
            let child = &parent.statics[0];
            assert_eq!(child.car_route_no, "7", "级联字段由网关差分回写");
            assert_eq!(child.volume, "0100", "模型未变字段原文保留（pending 不被吞）");
            assert_eq!(child.scr_name, "保持");
            assert_eq!(parent.new_static.car_route_no, "7");
            assert_eq!(s.car_route_pick_parent, Some(7));
            assert_eq!(
                s.unapplied_table_drafts(),
                vec!["car_routes"],
                "兄弟行 pending 字段仍在"
            );
        }
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn update_car_route_cascade_mirrors_children_without_manual_loop() {
        let xml = cascade_five_families_xml().replace(
            r#"<staticCarRoutes staticCarRouteNo="6" scrName="静态6" carRouteNo="4" desRoadNo="1" location="40.5" volume="66" nodeId="3"/>"#,
            r#"<staticCarRoutes staticCarRouteNo="6" scrName="静态6" carRouteNo="4" desRoadNo="1" location="40.5" volume="66" nodeId="3"/><staticCarRoutes staticCarRouteNo="8" scrName="静态8" carRouteNo="4" desRoadNo="2" location="20.0" volume="34" nodeId="4"/>"#,
        );
        // 父编号变更：两条静态子行都由网关级联回写，pending 其它字段保留。
        let p = temp_file_with("cascade_children", &xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_mut().unwrap();
            s.car_routes[0].car_route_no = "7".into();
            s.car_routes[0].statics[1].scr_name = "子行保持".into();
            s.car_route_pick_parent = Some(4);
        }
        assert!(ed.apply_command(EditorCommand::UpdateCarRoute(0)).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            for (i, child) in s.model.static_car_routes(0).unwrap().iter().enumerate() {
                assert_eq!(child.car_route_no, 7, "模型子行 {i} 父编号级联");
                assert_eq!(s.car_routes[0].statics[i].car_route_no, "7", "草稿子行 {i} 父编号");
            }
            assert_eq!(s.car_routes[0].statics[1].scr_name, "子行保持");
            assert_eq!(s.car_routes[0].new_static.car_route_no, "7");
            assert_eq!(s.car_route_pick_parent, Some(7));
        }
        // 编号不变：子行号与 pick_parent 不跟随、不触碰子行原文。
        let p2 = temp_file_with("cascade_no_renumber", &xml);
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        {
            let s = ed2.session.as_mut().unwrap();
            s.car_routes[0].location = "11.50".into();
            s.car_routes[0].statics[0].scr_name = "保持0".into();
            s.car_route_pick_parent = Some(4);
        }
        assert!(ed2.apply_command(EditorCommand::UpdateCarRoute(0)).mutated, "{:?}", ed2.error);
        {
            let s = ed2.session.as_ref().unwrap();
            assert_eq!(s.model.car_routes()[0].car_route_no, 4);
            assert_eq!(s.model.car_routes()[0].location, 11.5);
            for (i, child) in s.car_routes[0].statics.iter().enumerate() {
                assert_eq!(child.car_route_no, "4", "未改编号子行 {i} 保持原号");
            }
            assert_eq!(s.car_routes[0].statics[0].scr_name, "保持0");
            assert_eq!(s.car_route_pick_parent, Some(4));
        }
        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_file(p2);
    }

    #[test]
    fn direct_rows_reconcile_bounds_append_and_remove_alignment() {
        // 列表族追加（表单原文）→ 删除首行（剩余行按索引对齐，pending 原文随行移动）。
        let p = temp_file_with("direct_rows_align", &cascade_five_families_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_mut().unwrap();
            s.new_nmv.fino = "3".into();
            s.new_nmv.fi_name = "新增非机动车".into();
        }
        assert!(ed.apply_command(EditorCommand::AddNmv).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.nmv.len(), 2);
            assert_eq!(s.model.nmv_inputs().len(), 2);
            assert!(s.unapplied_table_drafts().is_empty(), "追加行 parse==模型");
            assert_eq!(s.nmv[1].fi_name, "新增非机动车");
        }
        {
            let s = ed.session.as_mut().unwrap();
            s.nmv[1].fi_name = "保留行".into();
        }
        assert!(ed.apply_command(EditorCommand::RemoveNmv(0)).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.nmv.len(), 1);
            assert_eq!(s.model.nmv_inputs().len(), 1);
            assert_eq!(s.nmv[0].fi_name, "保留行", "删除后剩余草稿与模型行对齐");
            assert_eq!(s.model.nmv_inputs()[0].fino, 3);
            assert_eq!(s.unapplied_table_drafts(), vec!["nmv"]);
        }

        // 静态子行追加后删除首条：剩余子行与模型索引对齐。
        let p2 = temp_file_with("direct_static_align", &cascade_five_families_xml());
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        assert!(ed2.apply_command(EditorCommand::AddStaticCarRoute(0)).mutated, "{:?}", ed2.error);
        {
            let s = ed2.session.as_ref().unwrap();
            assert_eq!(s.model.static_car_routes(0).unwrap().len(), 2);
            assert_eq!(s.car_routes[0].statics.len(), 2);
            assert!(s.unapplied_table_drafts().is_empty(), "追加静态子行 parse==模型");
        }
        assert!(ed2.apply_command(EditorCommand::RemoveStaticCarRoute(0, 0)).mutated, "{:?}", ed2.error);
        {
            let s = ed2.session.as_ref().unwrap();
            assert_eq!(s.model.static_car_routes(0).unwrap().len(), 1);
            assert_eq!(s.car_routes[0].statics.len(), 1);
            assert_eq!(
                s.car_routes[0].statics[0].parse().unwrap(),
                s.model.static_car_routes(0).unwrap()[0],
                "删除后剩余静态子行与模型对齐"
            );
            assert!(s.unapplied_table_drafts().is_empty());
        }

        // pick 追加静态：模型 volume 变化的既有子行被差分回写，新行与模型一致。
        let p3 = temp_file_with("pick_changed_volume", &cascade_five_families_xml());
        let mut ed3 = RoadEditor::default();
        ed3.open_path(&p3).unwrap();
        let outcome = ed3
            .session
            .as_mut()
            .unwrap()
            .pick_car_route_endpoint(Some(4), 2, 5.0, 3)
            .expect("追加静态路径");
        assert_eq!(
            outcome,
            CarRoutePickOutcome::AddedStatic {
                car_route_no: 4,
                static_car_route_no: 7
            }
        );
        {
            let s = ed3.session.as_ref().unwrap();
            let volumes: Vec<i32> = s
                .model
                .static_car_routes(0)
                .unwrap()
                .iter()
                .map(|r| r.volume)
                .collect();
            assert_eq!(volumes, vec![50, 50], "模型重分配 [50,50]（原 66→50）");
            assert_eq!(s.car_routes[0].statics.len(), 2);
            assert_eq!(s.car_routes[0].statics[0].volume, "50", "变化字段由网关差分回写");
            assert_eq!(s.car_routes[0].statics[1].volume, "50", "新行取自模型新行");
            assert!(s.unapplied_table_drafts().is_empty());
        }

        // D1：模型重分配后既有兄弟行 volume 与旧模型相同（旧 50 → 新 50）时，pending 原值保留。
        let d1_xml = cascade_five_families_xml().replace(r#"volume="66""#, r#"volume="50""#);
        let p4 = temp_file_with("pick_d1_pending", &d1_xml);
        let mut ed4 = RoadEditor::default();
        ed4.open_path(&p4).unwrap();
        {
            let s = ed4.session.as_mut().unwrap();
            s.car_routes[0].statics[0].volume = "999".into();
        }
        let outcome = ed4
            .session
            .as_mut()
            .unwrap()
            .pick_car_route_endpoint(Some(4), 2, 5.0, 3)
            .expect("追加静态路径（pending 兄弟行）");
        assert_eq!(
            outcome,
            CarRoutePickOutcome::AddedStatic {
                car_route_no: 4,
                static_car_route_no: 7
            }
        );
        {
            let s = ed4.session.as_ref().unwrap();
            let volumes: Vec<i32> = s
                .model
                .static_car_routes(0)
                .unwrap()
                .iter()
                .map(|r| r.volume)
                .collect();
            assert_eq!(volumes, vec![50, 50]);
            assert_eq!(
                s.car_routes[0].statics[0].volume, "999",
                "D1：模型值未变的 pending volume 原文保留"
            );
            assert_eq!(s.car_routes[0].statics[1].volume, "50");
            assert_eq!(s.unapplied_table_drafts(), vec!["car_routes"]);
        }
        for file in [p, p2, p3, p4] {
            let _ = std::fs::remove_file(file);
        }
    }

    #[test]
    fn direct_no_draft_policy_preserves_existing_connector_and_emergency_behavior() {
        let p = temp_file_with("direct_no_draft", &cascade_five_families_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_mut().unwrap();
            s.car_inputs[0].volume = "777".into();
            assert!(s.toggle_emergency(0).is_ok(), "应急线写入经 DirectNoDraft");
            assert_eq!(s.car_inputs[0].volume, "777", "无草稿副作用：pending 表族草稿原地保留");
            assert_eq!(s.unapplied_table_drafts(), vec!["car_inputs"]);
            assert_eq!(
                s.generate_node_connectors().unwrap_err(),
                "未选中连接器（用其 nodeId 生成）"
            );
            s.selected_connector = Some(0);
            assert!(s.remove_selected_connector().is_ok());
            assert_eq!(s.model.connectors().len(), 0);
            assert_eq!(s.car_inputs[0].volume, "777", "连接器写入不触碰表族草稿");
            assert_eq!(s.unapplied_table_drafts(), vec!["car_inputs"]);
        }
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn delete_route_cascade_refreshes_all_five_family_drafts_and_save_succeeds() {
        let p = temp_file_with("cascade_five", &cascade_five_families_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let outcome = ed.apply_command(EditorCommand::ConfirmRemoveRoute(1));
        assert!(outcome.mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert!(s.nmv.is_empty() && s.car_inputs.is_empty() && s.capture_points.is_empty());
            assert!(s.car_routes.is_empty() && s.transects.is_empty());
            assert!(s.unapplied_table_drafts().is_empty(), "级联后五族草稿必须与模型一致");
            assert!(s.model.routes().iter().all(|r| r.road_no != 1));
            assert!(s.model.car_routes().is_empty());
        }
        assert!(ed.undo(), "撤销恢复模型与五族草稿");
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!((s.nmv.len(), s.car_inputs.len(), s.capture_points.len()), (1, 1, 1));
            assert_eq!((s.transects.len(), s.car_routes.len()), (1, 1));
            assert_eq!(s.car_routes[0].statics.len(), 1);
            assert!(s.model.routes().iter().any(|r| r.road_no == 1));
            assert!(s.unapplied_table_drafts().is_empty(), "撤销后草稿仍干净");
        }
        assert!(ed.redo());
        assert!(ed.session.as_ref().unwrap().unapplied_table_drafts().is_empty());
        assert!(ed.session.as_ref().unwrap().car_routes.is_empty());
        ed.save().expect("级联清理后保存不得被未应用草稿阻断");
        let saved = NetworkEditModel::from_file(&p).unwrap();
        assert!(saved.routes().iter().all(|r| r.road_no != 1));
        assert!(saved.car_routes().is_empty() && saved.car_inputs().is_empty());
        assert!(saved.nmv_inputs().is_empty() && saved.transects().is_empty());
        assert!(saved.capture_points().is_empty(), "重读文件无残留引用");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn topology_op_refuses_when_changed_family_has_unapplied_draft() {
        let p = temp_file_with("refuse_pending", &cascade_five_families_xml());
        let disk = std::fs::read(&p).unwrap();
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let before = {
            let s = ed.session.as_mut().unwrap();
            s.car_inputs[0].volume = "400".into();
            s.snapshot().to_json()
        };
        let outcome = ed.apply_command(EditorCommand::ConfirmRemoveRoute(1));
        assert!(!outcome.mutated, "受影响族有未应用草稿时必须拒绝级联删除");
        let err = ed.error.clone().unwrap_or_default();
        assert!(err.contains("未应用") && err.contains("car_inputs"), "{err}");
        assert!(!err.contains("nmv"), "只列受影响且 pending 的族: {err}");
        {
            let s = ed.session.as_ref().unwrap();
            assert!(s.model.routes().iter().any(|r| r.road_no == 1), "模型必须保持原样");
            assert_eq!(s.car_inputs[0].volume, "400", "pending 文本保留");
            assert_eq!(s.snapshot().to_json(), before, "模型/草稿/撤销状态全等");
        }
        assert!(!ed.can_undo(), "失败操作不压撤销栈");
        assert_eq!(std::fs::read(&p).unwrap(), disk, "失败不改磁盘");

        // 直接调网关：Topology 的 pending 守卫在写前拒绝（不依赖拓扑行重建）。
        {
            let s = ed.session.as_mut().unwrap();
            let err = match s.commit_model(CommitPolicy::Topology, |m| {
                m.remove_car_input(0)
            }) {
                Ok(_) => panic!("受影响族 pending 必须拒绝"),
                Err(err) => err,
            };
            assert!(err.contains("car_inputs"), "{err}");
            assert_eq!(s.snapshot().to_json(), before);
        }

        // 应用该族草稿后级联成功且保存不被阻断。
        assert!(ed.apply_command(EditorCommand::UpdateCarInput(0)).mutated, "{:?}", ed.error);
        assert!(ed.apply_command(EditorCommand::ConfirmRemoveRoute(1)).mutated, "{:?}", ed.error);
        assert!(ed.session.as_ref().unwrap().unapplied_table_drafts().is_empty());
        ed.save().expect("应用后级联成功并保存");
        let saved = NetworkEditModel::from_file(&p).unwrap();
        assert!(saved.routes().iter().all(|r| r.road_no != 1));
        let _ = std::fs::remove_file(p);

        // transects pending 同样拒绝。
        let p2 = temp_file_with("refuse_pending_transect", &cascade_five_families_xml());
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        ed2.session.as_mut().unwrap().transects[0].section_index = "9".into();
        let before2 = ed2.session.as_ref().unwrap().snapshot().to_json();
        let outcome = ed2.apply_command(EditorCommand::ConfirmRemoveRoute(1));
        assert!(!outcome.mutated);
        let err = ed2.error.clone().unwrap_or_default();
        assert!(err.contains("未应用") && err.contains("transects"), "{err}");
        assert_eq!(ed2.session.as_ref().unwrap().snapshot().to_json(), before2);
        let _ = std::fs::remove_file(p2);
    }

    #[test]
    fn topology_op_preserves_pending_drafts_in_unchanged_families() {
        let p = temp_file_with("preserve_pending", &cascade_five_families_xml());
        let disk = std::fs::read(&p).unwrap();
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.session.as_mut().unwrap().drone_routes[0].d_name = "改".into();
        ed.new_route.road_no = "3".into();
        ed.new_route.name = "新路".into();
        ed.new_route.lane_num = "1".into();
        ed.new_route.geom = "[200,0,0;250,0,0]".into();
        assert!(ed.apply_command(EditorCommand::AddRoute).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.drone_routes[0].d_name, "改", "未受影响族 pending 保留");
            assert_eq!(s.unapplied_table_drafts(), vec!["drone_routes"]);
        }
        // 简单节点联动同样不触碰未受影响族。
        ed.session.as_mut().unwrap().node_edit = true;
        ed.move_node_linked(2, 5.0, -2.0).unwrap();
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.drone_routes[0].d_name, "改");
            assert_eq!(s.unapplied_table_drafts(), vec!["drone_routes"]);
        }
        // 保存仍按原规则阻断并列出该族；盘字节不变。
        let err = ed.save().unwrap_err();
        assert_eq!(
            err,
            "存在未应用的表格草稿（drone_routes）；请先点击行内「应用」或撤销后再保存"
        );
        assert_eq!(std::fs::read(&p).unwrap(), disk);
        // 应用该族后保存成功并写入新值。
        assert!(ed.apply_command(EditorCommand::UpdateDroneRoute(0)).mutated, "{:?}", ed.error);
        ed.save().expect("应用 pending 族后保存成功");
        let saved = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(saved.drone_routes()[0].d_name, "改");
        assert!(saved.routes().iter().any(|r| r.road_no == 3));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn failed_model_op_leaves_session_identical_and_no_partial_refresh() {
        // ① 草稿解析失败（Auto）：返回原错误串，模型/草稿/撤销全等。
        let p = temp_file_with("fail_atomic_auto", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.new_route.road_no = "2".into();
        ed.new_route.name = "n".into();
        ed.new_route.lane_num = "1".into();
        ed.new_route.geom = "[200,0,0;250,0,0]".into();
        let before = {
            let s = ed.session.as_mut().unwrap();
            s.routes[0].capacity = "x".into();
            s.snapshot().to_json()
        };
        let outcome = ed.apply_command(EditorCommand::AddRoute);
        assert!(!outcome.mutated);
        let err = ed.error.clone().unwrap_or_default();
        assert!(err.contains("通行能力"), "{err}");
        assert_eq!(ed.session.as_ref().unwrap().snapshot().to_json(), before);
        assert!(!ed.can_undo());

        // ② 模型内层 Err（重复路段号）同样零副作用。
        let p2 = temp_file_with("fail_atomic_inner", &multi_lane_xml());
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        ed2.new_route.road_no = "1".into();
        ed2.new_route.name = "dup".into();
        ed2.new_route.lane_num = "1".into();
        ed2.new_route.geom = "[200,0,0;250,0,0]".into();
        let before2 = ed2.session.as_ref().unwrap().snapshot().to_json();
        let outcome = ed2.apply_command(EditorCommand::AddRoute);
        assert!(!outcome.mutated, "重复路段号必须拒绝");
        assert!(ed2.error.as_deref().is_some_and(|e| e.contains("路段编号重复")), "{:?}", ed2.error);
        assert_eq!(ed2.session.as_ref().unwrap().snapshot().to_json(), before2);
        assert!(!ed2.can_undo());

        // ③ `remove_selected_connector` 直接调用（不经 transact）错误后会话不变。
        let p3 = temp_file_with("fail_atomic_conn", &mini_xml());
        let mut ed3 = RoadEditor::default();
        ed3.open_path(&p3).unwrap();
        let before3 = ed3.session.as_ref().unwrap().snapshot().to_json();
        {
            let s = ed3.session.as_mut().unwrap();
            assert_eq!(s.remove_selected_connector().unwrap_err(), "未选中连接器");
            s.selected_connector = Some(9);
            assert_eq!(s.remove_selected_connector().unwrap_err(), "连接器下标越界: 9");
            assert_eq!(s.snapshot().to_json(), before3);
        }
        for file in [p, p2, p3] {
            let _ = std::fs::remove_file(file);
        }
    }

    #[test]
    fn explicit_replace_ops_overwrite_pending_family_drafts() {
        let p = temp_file_with("overwrite_pending", &cascade_five_families_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_mut().unwrap();
            s.rsu.as_mut().unwrap().name = "RSU改".into();
            s.trunk_line.as_mut().unwrap().trunk_name = "干线改".into();
            s.signal_timings[0].offset = "99".into();
            s.drone_routes[0].d_name = "改".into();
            assert_eq!(
                s.unapplied_table_drafts(),
                vec!["signal_timings", "rsu", "trunk_line", "drone_routes"]
            );
        }
        // RSU 删除是显式单值删除：覆盖本族 pending。
        assert!(ed.apply_command(EditorCommand::RemoveRsu).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert!(s.rsu.is_none() && s.model.rsu().is_none());
            assert_eq!(
                s.unapplied_table_drafts(),
                vec!["signal_timings", "trunk_line", "drone_routes"]
            );
        }
        // 干线删除同样覆盖本族 pending（无剩余干线则草稿为 None）。
        assert!(ed.apply_command(EditorCommand::RemoveTrunkLine).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert!(s.trunk_line.is_none() && s.model.trunk_line().is_none());
            assert_eq!(s.unapplied_table_drafts(), vec!["signal_timings", "drone_routes"]);
        }
        // 配时导入是显式整表替换：覆盖本族 pending，其它族 pending 不动。
        let import_path = temp_file_with(
            "overwrite_signal",
            r#"<root><signalTimings><signalTiming nodeId="2" phaseNo="1" phaseName="N" phaseState="G" nxtPhaseState="1" phaseDuration="10" offset="5"/></signalTimings></root>"#,
        );
        let outcome = ed.apply_command(EditorCommand::ImportSignalTimingXml(
            import_path.to_string_lossy().into_owned(),
        ));
        assert!(outcome.history_barrier, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.signal_timings().len(), 1);
            assert_eq!(s.signal_timings.len(), 1);
            assert_eq!(s.signal_timings[0].offset, "5");
            assert_eq!(s.unapplied_table_drafts(), vec!["drone_routes"]);
            assert_eq!(s.drone_routes[0].d_name, "改", "其它族 pending 不动");
        }
        let _ = std::fs::remove_file(import_path);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn lane_num_change_preserves_emergency_and_refreshes_through_gateway() {
        let p = temp_file_with("lane_gateway", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.session.as_mut().unwrap().lanes[1].emergency = true;
        assert!(ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 }).mutated);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.routes[0].lane_num, "4");
            assert_eq!(s.lanes.iter().filter(|l| l.road_no == 1).count(), 4);
            let emergency: Vec<(i32, bool)> =
                s.lanes.iter().map(|l| (l.lane_no, l.emergency)).collect();
            assert_eq!(emergency, vec![(1, false), (2, true), (3, false), (4, false)]);
            for l in s.model.lanes() {
                let row = s
                    .lanes
                    .iter()
                    .find(|r| r.road_no == l.road_no && r.lane_no == l.lane_no)
                    .expect("车道草稿缺行");
                assert_eq!(
                    (row.speed.as_str(), row.width.as_str()),
                    (l.speed.to_string().as_str(), l.width.to_string().as_str()),
                    "车道草稿必须与模型一致"
                );
            }
        }
        // 失败：rdConnector 引用被裁车道，直接调 set_lane_num（不经 transact）也零副作用。
        let xml = multi_lane_xml().replace(
            "<lanes>",
            "<rdConnectors><rdConnector nodeId=\"2\" fromEdge=\"1\" fromLane=\"3\" toEdge=\"2\" toLane=\"1\" length=\"1.0\" speed=\"30.0\" linkIndex=\"1\" shape=\"[0,0][0,0][0,0][0,0]\"/></rdConnectors><lanes>",
        );
        let p2 = temp_file_with("lane_gateway_fail", &xml);
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        let s2 = ed2.session.as_mut().unwrap();
        s2.lanes[1].emergency = true;
        let before = s2.snapshot().to_json();
        let err = s2.set_lane_num(1, 2).unwrap_err();
        assert!(err.contains("rdConnector"), "{err}");
        assert_eq!(s2.snapshot().to_json(), before);
        assert_eq!(s2.routes[0].lane_num, "3");
        for file in [p, p2] {
            let _ = std::fs::remove_file(file);
        }
    }

    #[test]
    fn toggle_emergency_writes_lines_and_is_atomic_through_gateway() {
        // 成功路径：线属性与旧行为逐字节一致，撤销/重做后内存标志正常。
        let p = temp_file_with("toggle_gateway", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_mut().unwrap();
            let before = s.snapshot();
            s.lanes[1].emergency = true;
            assert_eq!(s.toggle_emergency(1).unwrap(), (1, 2, true));
            s.push_undo(before);
        }
        let xml = ed.session.as_ref().unwrap().model.doc().to_xml();
        assert_eq!(xml.matches("inputLeftLine=\"100.0,S,WHITE;\"").count(), 2);
        assert_eq!(xml.matches("inputRightLine=\"100.0,S,WHITE;\"").count(), 2);
        assert!(ed.undo());
        {
            let s = ed.session.as_ref().unwrap();
            assert!(!s.lanes[1].emergency);
            assert!(s.model.lanes().iter().all(|l| l.input_left_line.is_empty() && l.input_right_line.is_empty()));
        }
        assert!(ed.redo());
        assert!(ed.session.as_ref().unwrap().lanes[1].emergency);
        assert_eq!(
            ed.session.as_ref().unwrap().model.lanes()[1].input_left_line,
            "100.0,S,WHITE;"
        );

        // 失败路径：第二步 update_lane 失败时整体不提交（无部分线条写入）。
        let p2 = temp_file_with("toggle_gateway_fail", &multi_lane_xml());
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        let s2 = ed2.session.as_mut().unwrap();
        s2.lanes[1].emergency = true;
        s2.lanes[2].lane_no = 99;
        let before = s2.snapshot().to_json();
        let err = s2.toggle_emergency(1).unwrap_err();
        assert!(err.contains("车道不存在: 1/99"), "{err}");
        assert_eq!(s2.snapshot().to_json(), before);
        for lane in s2.model.lanes() {
            assert!(
                lane.input_left_line.is_empty() && lane.input_right_line.is_empty(),
                "失败不得留下部分线条"
            );
        }
        for file in [p, p2] {
            let _ = std::fs::remove_file(file);
        }
    }

    #[test]
    fn remove_connector_rebuild_and_generate_node_connectors_keep_errors_and_undo() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" laneNum="2" width="7.0" upNodeId="0" downNodeId="1" geom="[2612.13,1981.81,0;2821.36,1980.78,0]"/><route roadNo="2" laneNum="3" width="10.5" upNodeId="1" downNodeId="2" geom="[2841.68,1982.57,0;2954.22,1982.50,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" width="3.5" speed="30.0"/><lane roadsegId="1" laneNo="2" width="3.5" speed="30.0"/><lane roadsegId="2" laneNo="1" width="3.5" speed="30.0"/><lane roadsegId="2" laneNo="2" width="3.5" speed="30.0"/><lane roadsegId="2" laneNo="3" width="3.5" speed="30.0"/></lanes><connectors><connector nodeId="1" fromEdge="1" fromLane="1" toEdge="2" toLane="1" length="20.33" speed="30.0" linkIndex="2" shape="[2821.343,1977.28][2821.36,1980.78][2841.677,1977.32][2841.679,1980.82]"/></connectors></root>"#;
        let p = temp_file_with("gen_conn", xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert_eq!(
            ed.session.as_mut().unwrap().generate_node_connectors().unwrap_err(),
            "未选中连接器（用其 nodeId 生成）"
        );
        {
            let s = ed.session.as_mut().unwrap();
            s.selected_connector = Some(99);
            assert_eq!(s.generate_node_connectors().unwrap_err(), "连接器下标越界");
            s.selected_connector = Some(0);
        }
        // 命令层：节点 1 补齐 5 条（2 条入车道 × 3 条出车道 − 已有 1 条），一步撤销。
        let outcome = ed.apply_command(EditorCommand::GenerateNodeConnectors);
        assert!(outcome.mutated, "{:?}", ed.error);
        assert!(ed
            .message
            .as_deref()
            .is_some_and(|m| m.contains("已为节点 1 生成 5 条连接器")));
        assert_eq!(ed.session.as_ref().unwrap().model.connectors().len(), 6);
        // 再生成：无缺失则报错串原样且不改撤销栈。
        let undo_len = ed.session.as_ref().unwrap().undo_stack.len();
        {
            let s = ed.session.as_mut().unwrap();
            s.selected_connector = Some(0);
            assert_eq!(
                s.generate_node_connectors().unwrap_err(),
                "节点 1 没有缺失的普通连接器"
            );
        }
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), undo_len);
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().model.connectors().len(), 1);
        // 删除选中连接器：清空选中并重排 linkIndex；可撤销。
        {
            let s = ed.session.as_mut().unwrap();
            s.selected_connector = Some(0);
            let before = s.snapshot();
            s.remove_selected_connector().expect("删除选中连接器");
            assert!(s.selected_connector.is_none());
            s.push_undo(before);
        }
        assert!(ed.session.as_ref().unwrap().model.connectors().is_empty());
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().model.connectors().len(), 1);
        assert!(
            !compact_production_source().contains("s.model.generate_node_connectors("),
            "GenerateNodeConnectors 必须经 EditorSession 网关方法"
        );
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn gateway_keeps_v1_session_shape_and_restore() {
        let net = temp_file_with("gateway_v1", &cascade_five_families_xml());
        let dir = temp_dir("gateway_v1");
        let file = dir.join("editor_session.json");
        let mut ed = RoadEditor::default();
        ed.open_path(&net).unwrap();
        ed.persist_to(&file).unwrap();
        let before_payload = crate::editor_persist::read_session(&file).unwrap().unwrap();
        let legacy = legacy_session();
        assert_eq!(
            sorted_json_keys(&before_payload),
            sorted_json_keys(&legacy),
            "v1 payload 顶层键形不变"
        );
        assert_eq!(
            sorted_json_keys(&before_payload["current"]),
            sorted_json_keys(&legacy["current"]),
            "快照键集合不变"
        );

        // 恢复会话上执行级联删除：仍保持 clean、可保存、可撤销/重做。
        let mut restored = RoadEditor::default();
        assert!(matches!(
            restored.restore_from(&file),
            RestoreOutcome::Restored { .. }
        ));
        let outcome = restored.apply_command(EditorCommand::ConfirmRemoveRoute(1));
        assert!(outcome.mutated, "{:?}", restored.error);
        assert!(restored.session.as_ref().unwrap().unapplied_table_drafts().is_empty());
        assert!(restored.session.as_ref().unwrap().model.routes().iter().all(|r| r.road_no != 1));
        assert!(restored.undo());
        assert!(restored.session.as_ref().unwrap().unapplied_table_drafts().is_empty());
        assert!(restored.session.as_ref().unwrap().model.routes().iter().any(|r| r.road_no == 1));
        assert!(restored.redo());
        restored.save().expect("恢复态级联后仍可保存");
        let saved = NetworkEditModel::from_file(&net).unwrap();
        assert!(saved.routes().iter().all(|r| r.road_no != 1));
        let file2 = dir.join("editor_session2.json");
        restored.persist_to(&file2).unwrap();
        let after_payload = crate::editor_persist::read_session(&file2).unwrap().unwrap();
        assert_eq!(sorted_json_keys(&after_payload), sorted_json_keys(&before_payload));
        assert_eq!(
            sorted_json_keys(&after_payload["current"]),
            sorted_json_keys(&before_payload["current"])
        );
        let _ = std::fs::remove_file(net);
        let _ = std::fs::remove_file(file);
        let _ = std::fs::remove_file(file2);
        let _ = std::fs::remove_dir(dir);
    }

    #[test]
    fn car_route_marker_and_canvas_pick_go_through_gateway_with_unchanged_behavior() {
        // 模型写调用不再出现在 RoadEditor 直写面（`session.model.<写方法>`）。
        let compact = compact_production_source();
        for pattern in [
            "session.model.update_car_route(",
            "session.model.update_static_car_route(",
            "session.model.add_car_route(",
            "session.model.add_static_car_route(",
            "s.model.generate_node_connectors(",
        ] {
            assert!(!compact.contains(pattern), "模型写必须经网关: {pattern}");
        }

        let p = temp_file_with("marker_gateway", &cascade_five_families_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        // 标记移动走会话方法：父标记只改 roadNo/location，同族其它行 pending 原文保留。
        ed.session.as_mut().unwrap().car_routes[0].statics[0].scr_name = "改".into();
        ed.move_car_route_marker(
            CarRouteMarkerRef { parent_index: 0, static_index: None },
            2,
            10.0,
            100.0,
        )
        .expect("父标记移动");
        {
            let s = ed.session.as_ref().unwrap();
            let parent = &s.model.car_routes()[0];
            assert_eq!((parent.road_no, parent.location), (2, 10.0));
            assert_eq!(s.car_routes[0].road_no, "2");
            assert_eq!(s.car_routes[0].location, "10");
            assert_eq!(s.car_routes[0].statics[0].scr_name, "改", "同族 pending 原文保留");
            assert_eq!(s.unapplied_table_drafts(), vec!["car_routes"]);
        }
        // 无变化 noop：不压撤销。
        let undos = ed.session.as_ref().unwrap().undo_stack.len();
        ed.move_car_route_marker(
            CarRouteMarkerRef { parent_index: 0, static_index: None },
            2,
            10.0,
            100.0,
        )
        .expect("无变化 noop");
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), undos);

        // 画布选线起点态：新建车辆路径，既有行 pending 原文保留。
        {
            let s = ed.session.as_mut().unwrap();
            s.car_route_pick = true;
            s.car_route_pick_parent = None;
        }
        let outcome = ed.canvas_pick_car_route(2, 5.0).expect("画布选线新建父");
        assert_eq!(outcome, CarRoutePickOutcome::Started { car_route_no: 5 });
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.car_routes().len(), 2);
            assert_eq!(s.car_routes.len(), 2);
            assert_eq!(s.car_routes[0].statics[0].scr_name, "改");
        }
        // 再落一点（终点态）：在父 5 下追加静态路径并平均分配 volume。
        let outcome = ed.canvas_pick_car_route(1, 3.0).expect("画布选线追加静态");
        assert_eq!(
            outcome,
            CarRoutePickOutcome::AddedStatic { car_route_no: 5, static_car_route_no: 1 }
        );
        {
            let s = ed.session.as_ref().unwrap();
            let statics = s.model.static_car_routes(1).unwrap();
            assert_eq!(statics.len(), 1);
            assert_eq!(statics[0].volume, 100);
            assert_eq!(s.car_routes[1].statics.len(), 1);
            assert_eq!(s.car_routes[1].statics[0].volume, "100");
        }
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn every_model_mutating_command_keeps_table_drafts_consistent() {
        // 源码门禁：非测试区模型写入只在网关（`self.model =` 仅 restore；网关经
        // `std::mem::replace(&mut self.model, …)` 原子提交），无 `.model.<写方法>` 直调。
        let compact = compact_production_source();
        assert_eq!(
            compact.matches("self.model=").count(),
            1,
            "模型赋值只允许 restore；网关经 mem::replace 原子提交"
        );
        for pattern in [
            ".model.add_",
            ".model.update_",
            ".model.remove_",
            ".model.set_lane_num",
            ".model.move_node_linked",
            ".model.rebuild_connectors",
            ".model.generate_node_connectors",
            ".model.import_signal",
            ".model.apply_",
            ".model.$l_ma(",
            ".model.$l_mu(",
            ".model.$l_mr(",
            ".model.$s_oa(",
            ".model.$s_ou(",
        ] {
            assert!(!compact.contains(pattern), "模型写必须经网关: {pattern}");
        }

        // 命令矩阵：干净会话上每条模型变更命令后表族草稿必须仍与模型一致。
        let p = temp_file_with("cmd_matrix", &snapshot_all_tables_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let import = temp_file_with(
            "cmd_matrix_signal",
            r#"<root><signalTimings><signalTiming nodeId="2" phaseNo="9" phaseName="M" phaseState="G" nxtPhaseState="1" phaseDuration="10" offset="0"/></signalTimings></root>"#,
        );
        let import_path = import.to_string_lossy().into_owned();
        {
            let s = ed.session.as_mut().unwrap();
            s.new_car_route.car_route_no = "8".into();
            s.new_car_route.cr_name = "矩阵新增".into();
            s.new_ped_input.area_id = "2".into();
        }
        ed.new_route.road_no = "3".into();
        ed.new_route.name = "矩阵路段".into();
        ed.new_route.lane_num = "1".into();
        ed.new_route.geom = "[200,0,0;250,0,0]".into();
        let commands: Vec<(EditorCommand, &str)> = vec![
            (EditorCommand::AddNmv, "AddNmv"),
            (EditorCommand::UpdateNmv(1), "UpdateNmv"),
            (EditorCommand::RemoveNmv(1), "RemoveNmv"),
            (EditorCommand::AddCarInput, "AddCarInput"),
            (EditorCommand::UpdateCarInput(1), "UpdateCarInput"),
            (EditorCommand::RemoveCarInput(1), "RemoveCarInput"),
            (EditorCommand::AddCapturePoint, "AddCapturePoint"),
            (EditorCommand::UpdateCapturePoint(1), "UpdateCapturePoint"),
            (EditorCommand::RemoveCapturePoint(1), "RemoveCapturePoint"),
            (EditorCommand::AddSignalTiming, "AddSignalTiming"),
            (EditorCommand::UpdateSignalTiming(1), "UpdateSignalTiming"),
            (EditorCommand::RemoveSignalTiming(1), "RemoveSignalTiming"),
            (EditorCommand::AddGreenbelt, "AddGreenbelt"),
            (EditorCommand::UpdateGreenbelt(1), "UpdateGreenbelt"),
            (EditorCommand::RemoveGreenbelt(1), "RemoveGreenbelt"),
            (EditorCommand::AddTransect, "AddTransect"),
            (EditorCommand::UpdateTransect(1), "UpdateTransect"),
            (EditorCommand::RemoveTransect(1), "RemoveTransect"),
            (EditorCommand::AddQueueCounter, "AddQueueCounter"),
            (EditorCommand::UpdateQueueCounter(1), "UpdateQueueCounter"),
            (EditorCommand::RemoveQueueCounter(1), "RemoveQueueCounter"),
            (EditorCommand::AddExpectedSpeed, "AddExpectedSpeed"),
            (EditorCommand::UpdateExpectedSpeed(1), "UpdateExpectedSpeed"),
            (EditorCommand::RemoveExpectedSpeed(1), "RemoveExpectedSpeed"),
            (EditorCommand::AddPedArea, "AddPedArea"),
            (EditorCommand::UpdatePedArea(1), "UpdatePedArea"),
            (EditorCommand::RemovePedArea(1), "RemovePedArea"),
            (EditorCommand::AddPedInput, "AddPedInput"),
            (EditorCommand::UpdatePedInput(1), "UpdatePedInput"),
            (EditorCommand::RemovePedInput(1), "RemovePedInput"),
            (EditorCommand::AddZebraCrossing, "AddZebraCrossing"),
            (EditorCommand::UpdateZebraCrossing(1), "UpdateZebraCrossing"),
            (EditorCommand::RemoveZebraCrossing(1), "RemoveZebraCrossing"),
            (EditorCommand::AddDroneRoute, "AddDroneRoute"),
            (EditorCommand::UpdateDroneRoute(1), "UpdateDroneRoute"),
            (EditorCommand::RemoveDroneRoute(1), "RemoveDroneRoute"),
            (EditorCommand::AddCarRoute, "AddCarRoute"),
            (EditorCommand::UpdateCarRoute(1), "UpdateCarRoute"),
            (EditorCommand::RemoveCarRoute(1), "RemoveCarRoute"),
            (EditorCommand::AddStaticCarRoute(0), "AddStaticCarRoute"),
            (EditorCommand::UpdateStaticCarRoute(0, 1), "UpdateStaticCarRoute"),
            (EditorCommand::RemoveStaticCarRoute(0, 1), "RemoveStaticCarRoute"),
            (EditorCommand::UpdateRsu, "UpdateRsu"),
            (EditorCommand::RemoveRsu, "RemoveRsu"),
            (EditorCommand::AddRsu, "AddRsu"),
            (EditorCommand::UpdateTrunkLine, "UpdateTrunkLine"),
            (EditorCommand::RemoveTrunkLine, "RemoveTrunkLine"),
            (EditorCommand::AddTrunkLine, "AddTrunkLine"),
            (EditorCommand::ImportSignalTimingXml(import_path), "ImportSignalTimingXml"),
            (EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 }, "ChangeLaneNum"),
            (EditorCommand::ToggleEmergency(0), "ToggleEmergency"),
            (EditorCommand::AddRoute, "AddRoute"),
            (EditorCommand::ConfirmRemoveRoute(3), "ConfirmRemoveRoute"),
        ];
        for (command, label) in commands {
            let outcome = ed.apply_command(command);
            assert!(outcome.mutated, "{label}: {:?}", ed.error);
            assert_eq!(
                ed.session.as_ref().unwrap().unapplied_table_drafts(),
                Vec::<&'static str>::new(),
                "{label} 后草稿必须与模型一致"
            );
        }
        ed.save().expect("矩阵执行后保存成功");

        // 连接器四命令（含 GenerateNodeConnectors）同样保持干净。
        let conn_xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" laneNum="2" width="7.0" upNodeId="0" downNodeId="1" geom="[2612.13,1981.81,0;2821.36,1980.78,0]"/><route roadNo="2" laneNum="2" width="7.0" upNodeId="1" downNodeId="2" geom="[2841.68,1982.57,0;2954.22,1982.50,0]"/></routes><lanes><lane roadsegId="1" laneNo="1" width="3.5" speed="30.0"/><lane roadsegId="1" laneNo="2" width="3.5" speed="30.0"/><lane roadsegId="2" laneNo="1" width="3.5" speed="30.0"/><lane roadsegId="2" laneNo="2" width="3.5" speed="30.0"/></lanes><connectors><connector nodeId="1" fromEdge="1" fromLane="1" toEdge="2" toLane="1" length="20.33" speed="30.0" linkIndex="1" shape="[2821.343,1977.28][2821.36,1980.78][2841.677,1977.32][2841.679,1980.82]"/></connectors></root>"#;
        let p2 = temp_file_with("cmd_matrix_conn", conn_xml);
        let mut ed2 = RoadEditor::default();
        ed2.open_path(&p2).unwrap();
        ed2.session.as_mut().unwrap().new_connector = ["1".into(), "2".into(), "2".into(), "2".into()];
        for (command, label) in [
            (EditorCommand::AddConnector, "AddConnector"),
            (EditorCommand::RebuildConnectors, "RebuildConnectors"),
        ] {
            let outcome = ed2.apply_command(command);
            assert!(outcome.mutated, "{label}: {:?}", ed2.error);
            assert!(ed2.session.as_ref().unwrap().unapplied_table_drafts().is_empty());
        }
        {
            let s = ed2.session.as_mut().unwrap();
            s.selected_connector = Some(0);
        }
        assert!(ed2.apply_command(EditorCommand::GenerateNodeConnectors).mutated, "{:?}", ed2.error);
        assert!(ed2.apply_command(EditorCommand::RemoveConnector).mutated, "{:?}", ed2.error);
        assert!(ed2.session.as_ref().unwrap().unapplied_table_drafts().is_empty());
        for file in [p, p2, import] {
            let _ = std::fs::remove_file(file);
        }
    }

    #[test]
    fn manual_car_route_commands_preserve_pending_sibling_rows() {
        let p = temp_file_with("b2_car_routes", &snapshot_all_tables_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_mut().unwrap();
            s.new_car_route.car_route_no = "5".into();
            s.new_car_route.cr_name = "第二路径".into();
            s.add_car_route().expect("新增第二父");
            s.car_routes[1].cr_name = "pending-sibling".into();
            assert_eq!(s.unapplied_table_drafts(), vec!["car_routes"]);
        }
        // 对第 0 行改位置 + 父编号重命名（静态子行级联与 pick_parent 跟随）。
        {
            let s = ed.session.as_mut().unwrap();
            s.car_routes[0].location = "9.5".into();
            s.car_routes[0].car_route_no = "7".into();
            s.car_route_pick_parent = Some(4);
        }
        assert!(ed.apply_command(EditorCommand::UpdateCarRoute(0)).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.car_routes()[0].car_route_no, 7);
            assert_eq!(s.model.car_routes()[0].location, 9.5);
            assert_eq!(s.model.static_car_routes(0).unwrap()[0].car_route_no, 7);
            assert_eq!(s.car_routes[0].statics[0].car_route_no, "7");
            assert_eq!(s.car_route_pick_parent, Some(7));
            assert_eq!(s.car_routes[1].cr_name, "pending-sibling", "兄弟行 pending 原文保留");
            assert_eq!(s.unapplied_table_drafts(), vec!["car_routes"]);
        }
        // AddStaticCarRoute / AddCarRoute / RemoveStaticCarRoute 均不触碰兄弟行 pending。
        assert!(ed.apply_command(EditorCommand::AddStaticCarRoute(0)).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_mut().unwrap();
            s.new_car_route.car_route_no = "8".into();
            s.new_car_route.cr_name = "第三路径".into();
        }
        assert!(ed.apply_command(EditorCommand::AddCarRoute).mutated, "{:?}", ed.error);
        assert!(ed.apply_command(EditorCommand::RemoveStaticCarRoute(0, 0)).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.car_routes.len(), 3);
            assert_eq!(s.car_routes[1].cr_name, "pending-sibling");
            assert_eq!(s.unapplied_table_drafts(), vec!["car_routes"]);
        }
        // 保存仍按原规则阻断；应用后成功。
        let err = ed.save().unwrap_err();
        assert_eq!(err, "存在未应用的表格草稿（car_routes）；请先点击行内「应用」或撤销后再保存");
        assert!(ed.apply_command(EditorCommand::UpdateCarRoute(1)).mutated, "{:?}", ed.error);
        assert!(ed.session.as_ref().unwrap().unapplied_table_drafts().is_empty());
        ed.save().expect("应用 pending 行后保存成功");
        let saved = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(saved.car_routes().len(), 3);
        assert_eq!(saved.car_routes()[1].cr_name, "pending-sibling");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn family_command_single_value_overwrite_and_raw_text() {
        let p = temp_file_with("b3_single", &mini_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let start = ed.session.as_ref().unwrap().snapshot();
        // 无 RSU 时 UpdateRsu 报错串原样、无变更。
        let outcome = ed.apply_command(EditorCommand::UpdateRsu);
        assert!(!outcome.mutated);
        assert_eq!(ed.error.as_deref(), Some("当前路网没有 RSU"));
        // AddRsu：表单原文保留在草稿行（数字不规范化）。
        {
            let s = ed.session.as_mut().unwrap();
            s.new_rsu.name = "RSU_A".into();
            s.new_rsu.rsu_no = "3".into();
            s.new_rsu.radius = "3.50".into();
            s.new_rsu.x = "12.5".into();
            s.new_rsu.y = "6.25".into();
        }
        assert!(ed.apply_command(EditorCommand::AddRsu).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.rsu.as_ref().unwrap().radius, "3.50", "表单原文保留");
            assert_eq!(s.model.rsu().unwrap().radius, 3.5);
            assert!(s.unapplied_table_drafts().is_empty());
        }
        // UpdateRsu：行原文保留（改 x 为 "7.50"），模型取值生效。
        ed.session.as_mut().unwrap().rsu.as_mut().unwrap().x = "7.50".into();
        assert!(ed.apply_command(EditorCommand::UpdateRsu).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.rsu.as_ref().unwrap().x, "7.50");
            assert_eq!(s.model.rsu().unwrap().x, 7.5);
            assert!(s.unapplied_table_drafts().is_empty());
        }
        let lines = ed.diff_lines();
        assert!(lines.iter().any(|l| l.contains("RSU 新增: 名称\"RSU_A\"")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("位置[7.5,6.25]")), "{lines:?}");
        // 撤销/重做恢复草稿原文。
        ed.session.as_mut().unwrap().push_undo(start);
        assert!(ed.undo());
        {
            let s = ed.session.as_ref().unwrap();
            assert!(s.rsu.is_none() && s.model.rsu().is_none());
        }
        assert!(ed.redo());
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.rsu.as_ref().unwrap().name, "RSU_A");
            assert_eq!(s.rsu.as_ref().unwrap().x, "7.50");
            assert!(s.unapplied_table_drafts().is_empty());
        }
        // 单值族干线：无干线时 Update 报错原串，新增/删除走 None 语义。
        let outcome = ed.apply_command(EditorCommand::UpdateTrunkLine);
        assert!(!outcome.mutated);
        assert_eq!(ed.error.as_deref(), Some("当前路网没有 trunkLine"));
        assert!(ed.apply_command(EditorCommand::AddTrunkLine).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.trunk_line().unwrap().trunk_name, "干线");
            assert!(s.trunk_line.is_some());
            assert!(s.unapplied_table_drafts().is_empty());
        }
        assert!(ed.apply_command(EditorCommand::RemoveTrunkLine).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert!(s.trunk_line.is_none() && s.model.trunk_line().is_none());
        }
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn restored_session_after_topology_ops_stays_consistent() {
        // (a) v1 样本恢复：所有 15 族均带 pending，非表族操作成功后 pending 集合不变。
        let net = temp_file_with("b4_legacy", &snapshot_all_tables_xml());
        let dir = temp_dir("b4_legacy");
        let file = dir.join("editor_session.json");
        let mut legacy = legacy_session();
        legacy["path"] = net.to_string_lossy().into_owned().into();
        std::fs::write(&file, legacy.to_string()).unwrap();
        let mut ed = RoadEditor::default();
        assert_eq!(ed.restore_from(&file), RestoreOutcome::Restored { undo: 1, redo: 1 });
        let pending_before = ed.session.as_ref().unwrap().unapplied_table_drafts();
        assert!(pending_before.contains(&"car_routes"), "{pending_before:?}");
        let before = ed.session.as_ref().unwrap().snapshot().to_json();
        let outcome = ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 });
        assert!(outcome.mutated, "{:?}", ed.error);
        assert_eq!(
            ed.session.as_ref().unwrap().unapplied_table_drafts(),
            pending_before,
            "非表族操作保留既有 pending 集合"
        );
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().snapshot().to_json(), before);
        assert_eq!(ed.session.as_ref().unwrap().unapplied_table_drafts(), pending_before);
        let err = ed.save().unwrap_err();
        assert_eq!(
            err,
            format!(
                "存在未应用的表格草稿（{}）；请先点击行内「应用」或撤销后再保存",
                pending_before.join("、")
            )
        );
        let file2 = dir.join("editor_session2.json");
        ed.persist_to(&file2).unwrap();
        let payload = crate::editor_persist::read_session(&file2).unwrap().unwrap();
        assert_eq!(sorted_json_keys(&payload), sorted_json_keys(&legacy));
        assert_eq!(
            sorted_json_keys(&payload["current"]),
            sorted_json_keys(&legacy["current"])
        );
        let _ = std::fs::remove_file(net);
        let _ = std::fs::remove_file(file);
        let _ = std::fs::remove_file(file2);
        let _ = std::fs::remove_dir(dir);

        // (b) 恢复态带受影响族 pending：级联拒绝 → 应用后级联成功并保存。
        let net2 = temp_file_with("b4_pending", &cascade_five_families_xml());
        let dir2 = temp_dir("b4_pending");
        let file3 = dir2.join("editor_session.json");
        {
            let mut ed2 = RoadEditor::default();
            ed2.open_path(&net2).unwrap();
            ed2.session.as_mut().unwrap().car_inputs[0].volume = "400".into();
            ed2.persist_to(&file3).unwrap();
        }
        let mut restored = RoadEditor::default();
        assert!(matches!(
            restored.restore_from(&file3),
            RestoreOutcome::Restored { .. }
        ));
        let before3 = restored.session.as_ref().unwrap().snapshot().to_json();
        let outcome = restored.apply_command(EditorCommand::ConfirmRemoveRoute(1));
        assert!(!outcome.mutated);
        assert!(restored
            .error
            .as_deref()
            .is_some_and(|e| e.contains("未应用") && e.contains("car_inputs")), "{:?}", restored.error);
        assert_eq!(restored.session.as_ref().unwrap().snapshot().to_json(), before3);
        assert!(restored.apply_command(EditorCommand::UpdateCarInput(0)).mutated, "{:?}", restored.error);
        assert!(restored.apply_command(EditorCommand::ConfirmRemoveRoute(1)).mutated, "{:?}", restored.error);
        assert!(restored.session.as_ref().unwrap().unapplied_table_drafts().is_empty());
        restored.save().expect("恢复态应用 pending 后级联并保存");
        let saved = NetworkEditModel::from_file(&net2).unwrap();
        assert!(saved.routes().iter().all(|r| r.road_no != 1));
        assert!(saved.car_inputs().is_empty());
        let file4 = dir2.join("editor_session2.json");
        restored.persist_to(&file4).unwrap();
        let payload = crate::editor_persist::read_session(&file4).unwrap().unwrap();
        let legacy_for_keys = legacy_session();
        assert_eq!(sorted_json_keys(&payload), sorted_json_keys(&legacy_for_keys));
        assert_eq!(
            sorted_json_keys(&payload["current"]),
            sorted_json_keys(&legacy_for_keys["current"])
        );
        let _ = std::fs::remove_file(net2);
        let _ = std::fs::remove_file(file3);
        let _ = std::fs::remove_file(file4);
        let _ = std::fs::remove_dir(dir2);
    }

    /// 等值显式整表替换必须无条件重建目标表族草稿（不依赖模型前后差分）。
    #[test]
    fn import_signal_timing_equal_value_overwrites_pending_draft_and_saves() {
        const EQUAL_SIGNAL_XML: &str = r#"<root><signalTimings><signalTiming nodeId="2" phaseNo="3" phaseName="相位3" phaseState="GGR" pedPhaseState="RRG" nxtPhaseState="1" phaseDuration="35" offset="7"/></signalTimings></root>"#;
        // 前提验证：与夹具等值的导入不改变模型 DTO（差分不含 signal_timings），仍要重建草稿。
        let p_probe = temp_file_with("equal_signal_probe", &cascade_five_families_xml());
        let mut probe = RoadEditor::default();
        probe.open_path(&p_probe).unwrap();
        let committed = probe
            .session
            .as_mut()
            .unwrap()
            .commit_model(CommitPolicy::DirectOverwrite(&[TableFamily::signal_timings]), |m| {
                m.import_signal_timings_xml(EQUAL_SIGNAL_XML)
            })
            .expect("等值导入");
        assert_eq!(committed.value, 1);
        assert_eq!(
            committed.changed.families,
            Vec::<&'static str>::new(),
            "等值导入不改变模型 DTO（旧实现只看差分就不会刷新草稿）"
        );
        assert_eq!(probe.session.as_ref().unwrap().signal_timings[0].offset, "7");

        // 回归：pending 草稿 + 等值导入 ⇒ 草稿重置为模型值，保存不再被阻断。
        let p = temp_file_with("equal_signal_pending", &cascade_five_families_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.session.as_mut().unwrap().signal_timings[0].offset = "99".into();
        assert_eq!(
            ed.session.as_ref().unwrap().unapplied_table_drafts(),
            vec!["signal_timings"]
        );
        let equal_import = temp_file_with("equal_signal_xml", EQUAL_SIGNAL_XML);
        let outcome = ed.apply_command(EditorCommand::ImportSignalTimingXml(
            equal_import.to_string_lossy().into_owned(),
        ));
        assert!(outcome.history_barrier, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.signal_timings.len(), 1);
            assert_eq!(
                s.signal_timings[0].offset, "7",
                "等值显式替换必须重置该族 pending 草稿"
            );
            assert!(s.unapplied_table_drafts().is_empty());
        }
        ed.save().expect("等值替换重建草稿后保存成功");
        let saved = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(saved.signal_timings()[0].offset, 7);
        let _ = std::fs::remove_file(equal_import);
        let _ = std::fs::remove_file(p_probe);
        let _ = std::fs::remove_file(p);
    }

    /// 单值显式删除的接任语义（D6）：删除主 RSU / 主干线后前一条有效行接任，
    /// 草稿被无条件重建为接任行（覆盖 pending，而非旧 GUI 的清空 None）。
    #[test]
    fn remove_rsu_and_trunk_line_takeover_overwrites_pending_draft() {
        let xml = cascade_five_families_xml()
            .replace(
                r#"<rsus><rsu rsuName="RSU_9" location="[112.5,30.5]" radius="150.5" rsuNo="9" roadNo="2" status="false"/></rsus>"#,
                r#"<rsus><rsu rsuName="RSU_A" location="[10.0,20.0]" radius="100.0" rsuNo="1" roadNo="1" status="true"/><rsu rsuName="RSU_B" location="[30.0,40.0]" radius="120.0" rsuNo="2" roadNo="1" status="false"/><rsu rsuName="RSU_B" location="[30.0,40.0]" radius="120.0" rsuNo="2" roadNo="1" status="false"/></rsus>"#,
            )
            .replace(
                r#"<trunkLine trunkNo="6" trunkName="干线6" maxEdgeClo="7" minEdgeClo="8" maxEdgeId="9" minEdgeId="10"/>"#,
                r#"<trunkLine trunkNo="1" trunkName="干线前" maxEdgeClo="1" minEdgeClo="1" maxEdgeId="2" minEdgeId="2"/><trunkLine trunkNo="2" trunkName="干线后" maxEdgeClo="1" minEdgeClo="1" maxEdgeId="2" minEdgeId="2"/>"#,
            );
        let p = temp_file_with("takeover_overwrite", &xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.rsu.as_ref().unwrap().name, "RSU_B");
            assert_eq!(s.trunk_line.as_ref().unwrap().trunk_name, "干线后");
        }
        {
            let s = ed.session.as_mut().unwrap();
            s.rsu.as_mut().unwrap().name = "pending".into();
            s.trunk_line.as_mut().unwrap().trunk_name = "pending".into();
        }
        assert_eq!(
            ed.session.as_ref().unwrap().unapplied_table_drafts(),
            vec!["rsu", "trunk_line"]
        );
        // 末两条 RSU 等值：删主 RSU 后前一条有效行接任，前后 DTO 相等（差分不命中）仍重建草稿。
        assert!(ed.apply_command(EditorCommand::RemoveRsu).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(
                s.rsu.as_ref().unwrap().name, "RSU_B",
                "接任的前一条有效 RSU 进入草稿（非旧 GUI 的清空 None），pending 被覆盖"
            );
            assert_eq!(s.model.rsu().unwrap().name, "RSU_B");
            assert_eq!(s.unapplied_table_drafts(), vec!["trunk_line"]);
        }
        // 两条干线：删主干线后前一条接任并重建草稿（覆盖 pending）。
        assert!(ed.apply_command(EditorCommand::RemoveTrunkLine).mutated, "{:?}", ed.error);
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.trunk_line.as_ref().unwrap().trunk_name, "干线前");
            assert_eq!(s.model.trunk_line().unwrap().trunk_name, "干线前");
            assert!(s.unapplied_table_drafts().is_empty(), "两个显式替换族草稿均已重建");
        }
        ed.save().expect("接任重建草稿后保存成功");
        let saved = NetworkEditModel::from_file(&p).unwrap();
        assert_eq!(saved.rsu().unwrap().name, "RSU_B");
        assert_eq!(saved.trunk_line().unwrap().trunk_name, "干线前");
        let raw = std::fs::read_to_string(&p).unwrap();
        assert_eq!(raw.matches("<rsu ").count(), 2, "删掉最后一条有效 rsu，剩 A/B 两条");
        assert_eq!(raw.matches("<trunkLine ").count(), 1);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn edit_txn_matrix_ui_and_table_commands_lock_undo_history_persist_dirty() {
        let p = temp_file_with("txn_matrix_ui", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();

        // Immediate 成功（ChangeLaneNum）：立即 1 步撤销、历史、待写、脏。
        let before = ed.session.as_ref().unwrap().snapshot();
        let out = ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 });
        assert!(out.mutated && out.history_barrier);
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1);
        assert_eq!(ed.history().first().map(String::as_str), Some("改车道数"));
        assert!(ed.persist_pending() && ed.dirty());
        assert!(ed.undo());
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "Immediate 撤销回调用前");
        assert!(!ed.dirty());

        // Immediate 失败（非法 delta）：栈/历史/待写代号/快照不变，error 原串。
        let snapshot = ed.session.as_ref().unwrap().snapshot();
        let history = ed.history().to_vec();
        let revision = ed.edit_revision;
        let out = ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: -10 });
        assert!(!out.mutated && !out.history_barrier);
        assert_eq!(ed.error.as_deref(), Some("路段 1 laneNum 必须 >= 1: -7"));
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 0);
        assert_eq!(ed.history(), history.as_slice());
        assert_eq!(ed.edit_revision, revision);
        assert_snapshot_equal(&snapshot, &ed.session.as_ref().unwrap().snapshot(), "Immediate 失败不动快照");
        let _ = std::fs::remove_file(p);

        // Frame 成功（AddRsu）：帧末合并 1 步；失败（无 RSU 时 UpdateRsu）回滚且不 flush。
        let p = temp_file_with("txn_matrix_table", &mini_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        ed.begin_frame();
        let out = ed.apply_command(EditorCommand::AddRsu);
        assert!(out.mutated && !out.history_barrier, "{:?}", ed.error);
        assert!(!ed.can_undo(), "Frame 事务帧末前不压撤销");
        assert_eq!(ed.history().first().map(String::as_str), Some("新增 RSU"));
        assert!(ed.persist_pending());
        ed.end_frame();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1);
        assert!(ed.dirty());
        assert!(ed.undo());
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "Frame 撤销回帧首");
        assert!(!ed.dirty());

        ed.clear_persist_pending();
        let revision = ed.edit_revision;
        let history_len = ed.history().len();
        ed.begin_frame();
        let out = ed.apply_command(EditorCommand::UpdateRsu);
        assert!(!out.mutated && !out.history_barrier);
        assert_eq!(ed.error.as_deref(), Some("当前路网没有 RSU"));
        ed.end_frame();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 0);
        assert_eq!(ed.history().len(), history_len, "失败不记历史");
        assert_eq!(ed.edit_revision, revision, "失败不推进待写代号");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn frame_end_coalesces_multiple_table_commands_into_one_undo_step() {
        let p = temp_file_with("txn_coalesce", &mini_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        ed.begin_frame();
        assert!(ed.apply_command(EditorCommand::AddRsu).mutated, "{:?}", ed.error);
        ed.session.as_mut().unwrap().rsu.as_mut().unwrap().name = "RSU_改".into();
        assert!(ed.apply_command(EditorCommand::UpdateRsu).mutated, "{:?}", ed.error);
        assert!(!ed.can_undo(), "帧末前不压撤销");
        ed.end_frame();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "同帧多条表命令合并为一步");
        assert!(ed.persist_pending());
        assert_eq!(
            ed.history().iter().map(String::as_str).collect::<Vec<_>>(),
            vec!["修改 RSU", "新增 RSU"]
        );
        assert!(ed.undo());
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "撤销回到帧首");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn frame_end_skips_extra_step_after_immediate_command() {
        let p = temp_file_with("txn_barrier", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.begin_frame();
        let out = ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 });
        assert!(out.mutated && out.history_barrier);
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1);
        ed.end_frame();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "帧末不额外补压");
        let _ = std::fs::remove_file(p);

        // 保留现状：同帧先 Frame 后 Immediate 仍只 1 步；Frame 变更不单独成步。
        let p = temp_file_with("txn_mixed_frame", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.begin_frame();
        assert!(ed.apply_command(EditorCommand::AddRsu).mutated, "{:?}", ed.error);
        assert!(ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 }).mutated);
        ed.end_frame();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "混合帧只保留 Immediate 一步");
        assert_eq!(
            ed.history().iter().map(String::as_str).collect::<Vec<_>>(),
            vec!["改车道数", "新增 RSU"]
        );
        assert!(ed.undo());
        let s = ed.session.as_ref().unwrap();
        assert_eq!(s.routes[0].lane_num, "3", "撤销回退 ChangeLaneNum");
        assert!(s.model.rsu().is_some(), "屏障抑制帧末补压，Frame 变更不单独成步");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn frame_table_command_failure_is_rolled_back_and_does_not_flush() {
        let p = temp_file_with("txn_frame_fail", &mini_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        let revision = ed.edit_revision;
        ed.begin_frame();
        let out = ed.apply_command(EditorCommand::UpdateNmv(99));
        assert!(!out.mutated && !out.history_barrier);
        assert_eq!(ed.error.as_deref(), Some("非机动车输入索引越界: 99"));
        ed.end_frame();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 0);
        assert!(ed.history().is_empty());
        assert_eq!(ed.edit_revision, revision);
        assert!(!ed.persist_pending());
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "失败表命令回滚快照");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn end_frame_twice_is_idempotent_and_does_not_push_extra_undo() {
        let p = temp_file_with("txn_end_twice", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        ed.begin_frame();
        {
            let s = ed.session.as_mut().unwrap();
            s.routes[0].name = "帧内草稿".into();
            s.draft_dirty = true;
        }
        ed.note_frame_mutation();
        ed.end_frame();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1);
        assert!(ed.persist_pending());
        let revision = ed.edit_revision;
        let history_len = ed.history().len();
        ed.end_frame();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "重复 end_frame 不补压");
        assert_eq!(ed.edit_revision, revision, "重复 end_frame 不推进待写代号");
        assert_eq!(ed.history().len(), history_len);

        // 重入 begin_frame：保留首个未 flush 帧快照，不丢待合并变更。
        ed.begin_frame();
        {
            let s = ed.session.as_mut().unwrap();
            s.routes[0].name = "重入帧".into();
            s.draft_dirty = true;
        }
        ed.note_frame_mutation();
        ed.begin_frame();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "重复 begin_frame 不立即 flush");
        ed.end_frame();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 2, "重入帧只合并为一步");
        assert!(ed.undo());
        assert_eq!(
            ed.session.as_ref().unwrap().routes[0].name,
            "帧内草稿",
            "撤销回到首个 begin_frame 的快照（含首帧结果）"
        );
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn frame_timed_command_without_frame_marks_history_persist_without_undo() {
        let p = temp_file_with("txn_frame_headless", &mini_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        let out = ed.apply_command(EditorCommand::AddRsu);
        assert!(out.mutated && !out.history_barrier);
        assert_eq!(ed.history().first().map(String::as_str), Some("新增 RSU"));
        assert!(ed.persist_pending());
        assert!(!ed.can_undo(), "无 UI 帧时不压撤销");
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 0);
        // 手工帧末模拟：补压后仍可撤销回帧前。
        ed.session.as_mut().unwrap().push_undo(before);
        assert!(ed.undo());
        assert!(ed.session.as_ref().unwrap().model.rsu().is_none());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn history_labels_and_error_strings_are_identical_after_txn_seam() {
        let p = temp_file_with("txn_labels", &mini_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 }).mutated);
        assert_eq!(ed.message.as_deref(), Some("路段 1 车道数：1 → 2"));
        ed.begin_frame();
        assert!(ed.apply_command(EditorCommand::AddRsu).mutated, "{:?}", ed.error);
        ed.end_frame();
        ed.begin_frame();
        assert!(ed.apply_command(EditorCommand::RemoveRsu).mutated, "{:?}", ed.error);
        ed.end_frame();
        assert!(ed.apply_command(EditorCommand::Undo).history_barrier);
        assert_eq!(ed.message.as_deref(), Some("已撤销一步编辑"));
        assert!(ed.apply_command(EditorCommand::Redo).history_barrier);
        assert_eq!(ed.message.as_deref(), Some("已重做一步编辑"));
        let _ = ed.apply_command(EditorCommand::RequestSavePreview);
        assert!(ed.apply_command(EditorCommand::ConfirmSavePreview).mutated);
        assert_eq!(
            ed.history().iter().map(String::as_str).collect::<Vec<_>>(),
            vec!["保存", "重做", "撤销", "删除 RSU", "新增 RSU", "改车道数"]
        );
        let _ = std::fs::remove_file(p);

        // 错误串逐字：表族越界 / 立即失败 / 缺条目 / 无会话。
        let p = temp_file_with("txn_errors", &mini_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(!ed.apply_command(EditorCommand::UpdateNmv(99)).mutated);
        assert_eq!(ed.error.as_deref(), Some("非机动车输入索引越界: 99"));
        assert!(!ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: -2 }).mutated);
        assert_eq!(ed.error.as_deref(), Some("路段 1 laneNum 必须 >= 1: -1"));
        assert!(!ed.apply_command(EditorCommand::UpdateRsu).mutated);
        assert_eq!(ed.error.as_deref(), Some("当前路网没有 RSU"));
        let _ = std::fs::remove_file(p);
        let mut empty = RoadEditor::default();
        assert!(!empty.apply_command(EditorCommand::AddRsu).mutated);
        assert_eq!(empty.error.as_deref(), Some("尚未打开路网"));
        assert!(!empty.apply_command(EditorCommand::ToggleEmergency(0)).mutated);
        assert_eq!(empty.error.as_deref(), Some("尚未打开路网"));
    }

    #[test]
    fn txn_success_marks_persist_and_failure_noop_do_not() {
        let p = temp_file_with("txn_persist", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        assert!(!ed.persist_pending());
        assert!(ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 }).mutated);
        assert!(ed.persist_pending());
        ed.clear_persist_pending();
        let revision = ed.edit_revision;
        assert!(!ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: -10 }).mutated);
        assert_eq!(ed.edit_revision, revision);
        assert!(!ed.persist_pending());
        ed.begin_frame();
        assert!(ed.apply_command(EditorCommand::AddRsu).mutated, "{:?}", ed.error);
        assert!(ed.persist_pending());
        ed.end_frame();
        assert!(ed.persist_pending());
        // 撤销成功标待写；清待写后空栈撤销不推进代号。
        ed.clear_persist_pending();
        assert!(ed.apply_command(EditorCommand::Undo).history_barrier);
        assert!(ed.persist_pending());
        while ed.undo() {
            ed.clear_persist_pending();
        }
        let revision = ed.edit_revision;
        assert!(!ed.undo(), "空栈撤销返回 false");
        assert_eq!(ed.edit_revision, revision);
        assert!(!ed.persist_pending());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn failed_transaction_restores_full_session_snapshot() {
        let p = temp_file_with("txn_rollback", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        ed.message = Some("原消息".into());
        let before = ed.session.as_ref().unwrap().snapshot();
        let revision = ed.edit_revision;
        let result = ed.run_edit(
            TxnTiming::Immediate,
            Some("不应记入历史"),
            |s| {
                s.routes[0].name = "中途改动".into();
                s.lanes[0].speed = "99".into();
                s.new_nmv.fino = "7".into();
                s.new_connector[0] = "9".into();
                s.draft_dirty = true;
                Err::<Edit<usize>, String>("boom".into())
            },
            |_: &usize| Some("不应覆盖".into()),
        );
        match result {
            Err(err) => assert_eq!(err, "boom"),
            Ok(_) => panic!("失败事务不应返回 Ok"),
        }
        assert_eq!(ed.error.as_deref(), Some("boom"));
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "失败回滚所有快照字段");
        assert!(ed.session.as_ref().unwrap().undo_stack.is_empty());
        assert!(ed.session.as_ref().unwrap().redo_stack.is_empty());
        assert!(ed.history().is_empty());
        assert_eq!(ed.edit_revision, revision);
        assert!(!ed.persist_pending());
        assert_eq!(ed.message.as_deref(), Some("原消息"), "失败不动 message");
        assert!(!ed.dirty());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn noop_transaction_leaves_session_undo_history_persist_and_message_untouched() {
        let p = temp_file_with("txn_noop", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        ed.message = Some("原消息".into());
        let before = ed.session.as_ref().unwrap().snapshot();
        let revision = ed.edit_revision;
        let out = ed
            .run_edit(
                TxnTiming::Immediate,
                Some("不应记入历史"),
                |_| Ok::<Edit<usize>, String>(Edit { value: 9, changed: false }),
                |_: &usize| Some("不应覆盖".into()),
            )
            .unwrap_or_else(|err| panic!("noop 不应失败: {err}"));
        assert_eq!(out.value, 9);
        assert!(!out.changed && out.immediate);
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "noop 不动快照");
        assert!(ed.session.as_ref().unwrap().undo_stack.is_empty());
        assert!(ed.history().is_empty());
        assert_eq!(ed.edit_revision, revision);
        assert!(!ed.persist_pending());
        assert_eq!(ed.message.as_deref(), Some("原消息"));
        assert!(ed.error.is_none());
        let _ = std::fs::remove_file(p);
    }

    /// 节点联动夹具：路段 1 端点挂节点 1/2（geom[0]=(0,0)、geom[1]=(100,0)）。
    fn txn_node_xml() -> String {
        multi_lane_xml()
            .replace(
                r#"<route roadNo="1" capacity="10""#,
                r#"<route roadNo="1" upNodeId="1" downNodeId="2" capacity="10""#,
            )
            .replace(
                "</root>",
                r#"<nodes><node num="1" x="0" y="0" z="3"/><node num="2" x="100" y="0" z="4"/></nodes></root>"#,
            )
    }

    #[test]
    fn edit_txn_matrix_ui_table_canvas_and_drag_lock_step_label_rollback_persist_dirty() {
        // UI 立即命令 + 表族（帧内）+ 几何拖拽（同编辑器顺序执行，段间撤销回段前）。
        let p = temp_file_with("txn_b1_multi", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let initial = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.apply_command(EditorCommand::ChangeLaneNum { road_no: 1, delta: 1 }).mutated);
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1);
        assert_eq!(ed.history().first().map(String::as_str), Some("改车道数"));
        assert!(ed.persist_pending() && ed.dirty());
        assert!(ed.undo());
        assert_snapshot_equal(&initial, &ed.session.as_ref().unwrap().snapshot(), "UI 立即撤销");

        ed.clear_persist_pending();
        let initial = ed.session.as_ref().unwrap().snapshot();
        ed.begin_frame();
        assert!(ed.apply_command(EditorCommand::AddRsu).mutated, "{:?}", ed.error);
        assert!(!ed.can_undo(), "Frame 事务帧末前不压撤销");
        ed.end_frame();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "表族命令帧末合并 1 步");
        assert_eq!(ed.history().first().map(String::as_str), Some("新增 RSU"));
        assert!(ed.persist_pending() && ed.dirty());
        assert!(ed.undo());
        assert_snapshot_equal(&initial, &ed.session.as_ref().unwrap().snapshot(), "表族帧撤销");

        ed.clear_persist_pending();
        let initial = ed.session.as_ref().unwrap().snapshot();
        let history_len = ed.history().len();
        ed.begin_geometry_drag();
        assert!(ed.move_geometry_point(1, 30.0, 40.0) && ed.move_geometry_point(1, 50.0, 60.0));
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 0, "拖拽中不压撤销");
        ed.end_geometry_drag();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "拖拽 end 提交 1 步");
        assert_eq!(ed.history().len(), history_len, "拖拽不记历史");
        assert!(ed.persist_pending() && ed.dirty());
        assert!(ed.undo());
        assert_snapshot_equal(&initial, &ed.session.as_ref().unwrap().snapshot(), "几何拖拽撤销");
        let _ = std::fs::remove_file(p);

        // 画布单击（add_rsu）+ 标记拖拽（同编辑器顺序执行）。
        let p = temp_file_with("txn_b1_canvas", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let initial = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.canvas_add_rsu_at(10.0, 20.0, Some(1)).is_ok());
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "画布单击立即 1 步");
        assert_eq!(ed.history().first().map(String::as_str), Some("新增 RSU"));
        assert!(ed.persist_pending() && ed.dirty());
        assert!(ed.undo());
        assert_snapshot_equal(&initial, &ed.session.as_ref().unwrap().snapshot(), "画布单击撤销");

        ed.clear_persist_pending();
        let initial = ed.session.as_ref().unwrap().snapshot();
        let parent = CarRouteMarkerRef { parent_index: 0, static_index: None };
        ed.begin_car_route_marker_drag();
        assert!(ed.move_car_route_marker(parent, 2, 33.5, 100.0).is_ok());
        assert!(ed.move_car_route_marker(parent, 2, 44.5, 100.0).is_ok());
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 0, "标记拖拽中不压撤销");
        ed.end_car_route_marker_drag();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "标记拖拽 end 提交 1 步");
        assert!(ed.persist_pending() && ed.dirty());
        assert!(ed.undo());
        assert_snapshot_equal(&initial, &ed.session.as_ref().unwrap().snapshot(), "标记拖拽撤销");
        let _ = std::fs::remove_file(p);

        // 节点拖拽。
        let p = temp_file_with("txn_b1_node", &txn_node_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let initial = ed.session.as_ref().unwrap().snapshot();
        ed.begin_node_drag();
        assert!(ed.move_node_linked(2, 5.0, -2.0).is_ok());
        assert!(ed.move_node_linked(2, 1.0, 0.0).is_ok());
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 0, "节点拖拽中不压撤销");
        ed.end_node_drag();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "节点拖拽 end 提交 1 步");
        assert!(ed.persist_pending() && ed.dirty());
        assert!(ed.history().is_empty(), "节点拖拽不记历史");
        assert!(ed.undo());
        assert_snapshot_equal(&initial, &ed.session.as_ref().unwrap().snapshot(), "节点拖拽撤销");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn canvas_click_failure_restores_snapshot_keeps_undo_history_and_error() {
        // canvas_add_rsu_at 失败族。
        let mut ed = RoadEditor::default();
        assert_eq!(ed.canvas_add_rsu_at(0.0, 0.0, Some(1)).unwrap_err(), "尚未打开路网");
        assert_eq!(ed.error.as_deref(), Some("尚未打开路网"));

        let p = temp_file_with("txn_b2_rsu", &canvas_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        let err = ed.canvas_add_rsu_at(f64::NAN, 0.0, Some(1)).unwrap_err();
        assert_eq!(err, "RSU 坐标必须为有限数");
        assert_eq!(ed.error.as_deref(), Some(err.as_str()));
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "非有限坐标");
        let err = ed.canvas_add_rsu_at(1.0, 2.0, Some(99)).unwrap_err();
        assert_eq!(err, "RSU 引用不存在的路段: 99");
        assert_eq!(ed.error.as_deref(), Some(err.as_str()));
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "road_no 不存在");
        assert!(ed.session.as_ref().unwrap().undo_stack.is_empty());
        assert!(ed.history().is_empty());
        assert!(!ed.persist_pending());
        let _ = std::fs::remove_file(&p);

        // 已存在主 RSU。
        let xml = canvas_xml().replace(
            "</root>",
            r#"<rsus><rsu roadNo="1" rsuNo="1" rsuName="RSU_1" location="[10,20]" radius="200" status="true"/></rsus></root>"#,
        );
        let p = temp_file_with("txn_b2_rsu_exists", &xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        let err = ed.canvas_add_rsu_at(1.0, 2.0, Some(1)).unwrap_err();
        assert_eq!(err, "已存在主 RSU；请修改或先删除");
        assert_eq!(ed.error.as_deref(), Some(err.as_str()));
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "已有主 RSU");
        assert!(ed.session.as_ref().unwrap().undo_stack.is_empty());
        assert!(ed.history().is_empty());
        assert!(!ed.persist_pending());
        let _ = std::fs::remove_file(&p);

        // 当前路网没有路段（先删掉唯一路段再调 None）。
        let p = temp_file_with("txn_b2_rsu_noroad", &mini_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(ed.apply_command(EditorCommand::RequestRemoveRoute(1)).mutated, "{:?}", ed.error);
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        let undo_len = ed.session.as_ref().unwrap().undo_stack.len();
        let history_len = ed.history().len();
        let err = ed.canvas_add_rsu_at(1.0, 2.0, None).unwrap_err();
        assert_eq!(err, "当前路网没有路段");
        assert_eq!(ed.error.as_deref(), Some(err.as_str()));
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "无路段");
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), undo_len);
        assert_eq!(ed.history().len(), history_len);
        assert!(!ed.persist_pending());
        let _ = std::fs::remove_file(&p);

        // canvas_pick_car_route 失败族。
        let p = temp_file_with("txn_b2_pick", &canvas_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        let err = ed.canvas_pick_car_route(1, 12.5).unwrap_err();
        assert_eq!(err, "车辆路径画布选线未启用");
        assert_eq!(ed.error.as_deref(), Some(err.as_str()));
        ed.session.as_mut().unwrap().car_route_pick = true;
        for (road_no, location, expected) in [
            (1, f64::NAN, "画布点击位置非法: NaN".to_string()),
            (1, -1.0, "画布点击位置非法: -1".to_string()),
            (99, 10.0, "画布点击的路段不存在: 99".to_string()),
            (3, 10.0, "请不要在进口道/隧道/收费站设置车辆路径起点！".to_string()),
        ] {
            let err = ed.canvas_pick_car_route(road_no, location).unwrap_err();
            assert_eq!(err, expected, "road_no={road_no} location={location}");
            assert_eq!(ed.error.as_deref(), Some(err.as_str()));
            assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), &expected);
            assert!(ed.session.as_ref().unwrap().undo_stack.is_empty());
            assert!(ed.history().is_empty());
            assert!(!ed.persist_pending());
        }
        let _ = std::fs::remove_file(&p);

        // pick 中途（重分配静态流量）失败：回滚母状态/静态子表，undo/history/persist/dirty 不变。
        let xml = canvas_xml().replace(
            "</root>",
            r#"<carRoutes><carRoute carRouteNo="1" crName="旧路径" roadNo="1" location="1.0" carClass="" allCarType="false" nodeId="11"><staticCarRoutes staticCarRouteNo="1" scrName="旧静态" carRouteNo="2" desRoadNo="1" location="5.0" volume="100" nodeId="11"/></carRoute></carRoutes></root>"#,
        );
        let p = temp_file_with("txn_b2_pick_rollback", &xml);
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        {
            let s = ed.session.as_mut().unwrap();
            s.car_route_pick = true;
            s.car_route_pick_parent = Some(1);
        }
        let before = ed.session.as_ref().unwrap().snapshot();
        let err = ed.canvas_pick_car_route(2, 30.0).expect_err("重分配失败应回滚");
        assert!(err.contains("静态车辆路径"), "{err}");
        assert_eq!(ed.error.as_deref(), Some(err.as_str()));
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "pick 回滚");
        assert!(ed.session.as_ref().unwrap().undo_stack.is_empty());
        assert!(ed.history().is_empty());
        assert!(!ed.persist_pending() && !ed.dirty());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn drag_slots_begin_move_end_and_reset_keep_one_undo_step_and_zero_for_noop() {
        // 几何槽。
        let p = temp_file_with("txn_b3_geom", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        assert!(!ed.drag_active(DragSlot::Geometry));
        ed.begin_drag(DragSlot::Geometry);
        assert!(ed.drag_active(DragSlot::Geometry));
        assert!(!ed.can_undo(), "begin 不压撤销");
        assert!(ed.move_geometry_point(1, 30.0, 40.0) && ed.move_geometry_point(1, 50.0, 60.0));
        assert!(!ed.can_undo(), "拖拽中多次 move 仍 0 步");
        assert!(ed.persist_pending(), "Geometry 每次成功移动标待写");
        ed.end_drag(DragSlot::Geometry);
        assert!(!ed.drag_active(DragSlot::Geometry));
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "end 提交恰 1 步");
        ed.end_drag(DragSlot::Geometry);
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "重复 end 无额外步");
        assert!(ed.history().is_empty(), "拖拽不记历史");
        assert!(ed.undo());
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "撤销回拖拽前");
        ed.clear_persist_pending();
        ed.begin_drag(DragSlot::Geometry);
        ed.end_drag(DragSlot::Geometry);
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 0, "无改动拖拽 0 步");
        assert!(!ed.persist_pending());
        ed.begin_drag(DragSlot::Geometry);
        assert!(ed.move_geometry_point(1, 70.0, 80.0));
        ed.reset_drag(DragSlot::Geometry);
        assert!(!ed.drag_active(DragSlot::Geometry));
        ed.end_drag(DragSlot::Geometry);
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 0, "reset 后 end 不压撤销");
        ed.begin_drag(DragSlot::Geometry);
        ed.begin_drag(DragSlot::CarRouteMarker);
        ed.begin_drag(DragSlot::Node);
        ed.reset_drag(DragSlot::Geometry);
        assert!(!ed.drag_active(DragSlot::Geometry));
        assert!(ed.drag_active(DragSlot::CarRouteMarker) && ed.drag_active(DragSlot::Node));
        ed.reset_drags();
        assert!(!ed.drag_active(DragSlot::Geometry)
            && !ed.drag_active(DragSlot::CarRouteMarker)
            && !ed.drag_active(DragSlot::Node));
        let _ = std::fs::remove_file(p);

        // 标记槽。
        let p = temp_file_with("txn_b3_marker", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        let parent = CarRouteMarkerRef { parent_index: 0, static_index: None };
        ed.begin_drag(DragSlot::CarRouteMarker);
        assert!(ed.move_car_route_marker(parent, 2, 33.5, 100.0).is_ok());
        assert!(ed.move_car_route_marker(parent, 2, 44.5, 100.0).is_ok());
        assert!(!ed.can_undo(), "标记拖拽中 0 步");
        assert!(ed.persist_pending(), "CarRouteMarker 每次成功移动标待写");
        ed.end_drag(DragSlot::CarRouteMarker);
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1);
        assert!(ed.history().is_empty());
        assert!(ed.undo());
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "标记撤销");
        ed.clear_persist_pending();
        ed.begin_drag(DragSlot::CarRouteMarker);
        ed.end_drag(DragSlot::CarRouteMarker);
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 0, "标记无改动 0 步");
        assert!(!ed.persist_pending());
        let _ = std::fs::remove_file(p);

        // 节点槽：拖拽中不标待写，end 时才标。
        let p = temp_file_with("txn_b3_node", &txn_node_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        ed.begin_drag(DragSlot::Node);
        assert!(ed.move_node_linked(2, 5.0, -2.0).is_ok());
        assert!(ed.move_node_linked(2, 1.0, 0.0).is_ok());
        assert!(!ed.can_undo(), "节点拖拽中 0 步");
        assert!(!ed.persist_pending(), "Node 拖拽中不标待写（现状）");
        assert!(ed.dirty());
        ed.end_drag(DragSlot::Node);
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1);
        assert!(ed.history().is_empty());
        assert!(ed.persist_pending());
        assert!(ed.undo());
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "节点撤销");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn standalone_move_geometry_and_marker_push_one_step_while_node_move_preserves_current_behavior() {
        let p = temp_file_with("txn_b4_geom", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        assert!(ed.move_geometry_point(1, 30.0, 40.0));
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "几何单步 1 步");
        assert!(ed.persist_pending());
        assert!(ed.history().is_empty());
        assert!(ed.undo());
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "几何单步撤销");
        let _ = std::fs::remove_file(p);

        let p = temp_file_with("txn_b4_marker", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        let parent = CarRouteMarkerRef { parent_index: 0, static_index: None };
        assert!(ed.move_car_route_marker(parent, 2, 33.5, 100.0).is_ok());
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "标记单步 1 步");
        assert!(ed.persist_pending());
        assert!(ed.history().is_empty());
        assert!(ed.undo());
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "标记单步撤销");
        ed.error = Some("旧错误".into());
        assert!(ed.move_car_route_marker(parent, 1, 11.0, 100.0).is_ok());
        assert!(ed.error.is_none(), "同值 no-op 清 error（现状保留）");
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 0, "同值 no-op 不压撤销");
        let _ = std::fs::remove_file(p);

        // 已知不对称（现状保留）：Node 未 begin 时 move 不压撤销、不标待写。
        let p = temp_file_with("txn_b4_node", &txn_node_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        assert!(ed.move_node_linked(2, 5.0, -2.0).is_ok());
        assert!(ed.move_nodes_linked(&[(2, 1.0, 0.0)]).is_ok());
        assert!(!ed.can_undo(), "Node 未 begin 不压撤销（现状）");
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 0);
        assert!(!ed.persist_pending(), "Node 未 begin 不标待写（现状）");
        assert!(ed.dirty());
        ed.end_node_drag();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 0, "未 begin 的 end 无操作");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn drag_move_failure_restores_per_move_snapshot_and_records_error() {
        let p = temp_file_with("txn_b5_marker", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let parent = CarRouteMarkerRef { parent_index: 0, static_index: None };
        ed.begin_car_route_marker_drag();
        assert!(ed.move_car_route_marker(parent, 2, 33.5, 100.0).is_ok());
        let err = ed.move_car_route_marker(parent, 2, -1.0, 100.0).unwrap_err();
        assert_eq!(err, "画布标记位置非法: -1");
        assert_eq!(ed.error.as_deref(), Some(err.as_str()));
        {
            let s = ed.session.as_ref().unwrap();
            let row = &s.model.car_routes()[0];
            assert_eq!((row.road_no, row.location), (2, 33.5), "失败回滚到调前，第一次结果保留");
            assert!(s.undo_stack.is_empty(), "未 end 不压撤销");
        }
        assert!(ed.persist_pending(), "第一次成功移动已标待写");
        ed.end_car_route_marker_drag();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1);
        assert!(ed.undo());
        assert_eq!(ed.session.as_ref().unwrap().model.car_routes()[0].location, 11.0);
        let _ = std::fs::remove_file(p);

        // 节点批量拖拽中途失败：整批回滚到调用前并记录错误。
        let p = temp_file_with("txn_b5_nodes", &txn_node_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.clear_persist_pending();
        let before = ed.session.as_ref().unwrap().snapshot();
        ed.begin_node_drag();
        let err = ed.move_nodes_linked(&[(2, 5.0, -2.0), (999, 1.0, 0.0)]).unwrap_err();
        assert_eq!(err, "节点不存在: 999");
        assert_eq!(ed.error.as_deref(), Some(err.as_str()));
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "批次失败整批回滚");
        assert!(!ed.persist_pending());
        ed.end_node_drag();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 0, "失败拖拽 0 步");
        assert!(ed.history().is_empty());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn canvas_pick_and_drags_do_not_record_history_while_marker_delete_and_add_rsu_do() {
        let p = temp_file_with("txn_b7_canvas", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(ed.history().is_empty());
        // 画布选线：起点/终点都不记历史。
        ed.session.as_mut().unwrap().car_route_pick = true;
        ed.canvas_pick_car_route(1, 12.5).expect("起点");
        ed.canvas_pick_car_route(2, 20.0).expect("终点");
        assert!(ed.history().is_empty(), "canvas_pick_car_route 不记历史");
        // 几何点增删 / 拖拽不记历史。
        ed.extend_geometry_tail();
        ed.remove_geometry_point(2).expect("删末点");
        ed.begin_geometry_drag();
        assert!(ed.move_geometry_point(1, 30.0, 40.0));
        ed.end_geometry_drag();
        assert!(ed.history().is_empty(), "几何点入口与拖拽不记历史");
        // 删除标记记历史（静态 / 父）。
        assert!(ed.remove_car_route_marker(CarRouteMarkerRef {
            parent_index: 0,
            static_index: Some(0),
        }));
        assert_eq!(ed.history().first().map(String::as_str), Some("删除静态车辆路径"));
        assert!(ed.remove_car_route_marker(CarRouteMarkerRef {
            parent_index: 0,
            static_index: None,
        }));
        assert_eq!(ed.history().first().map(String::as_str), Some("删除车辆路径"));
        let _ = std::fs::remove_file(p);

        // canvas_add_rsu_at 记「新增 RSU」。
        let p = temp_file_with("txn_b7_rsu", &mini_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        assert!(ed.canvas_add_rsu_at(10.0, 20.0, Some(1)).is_ok());
        assert_eq!(ed.history().first().map(String::as_str), Some("新增 RSU"));
        let _ = std::fs::remove_file(p);

        // 节点拖拽不记历史。
        let p = temp_file_with("txn_b7_node", &txn_node_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.begin_node_drag();
        assert!(ed.move_node_linked(2, 5.0, -2.0).is_ok());
        ed.end_node_drag();
        assert!(ed.history().is_empty(), "节点拖拽不记历史");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn undo_redo_after_canvas_and_drag_transactions_restores_state_and_dirty() {
        let p = temp_file_with("txn_b8_undo", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        let initial = ed.session.as_ref().unwrap().snapshot();
        assert!(!ed.dirty());
        // 三类事务：画布单击（立即）+ 几何单步 + 标记拖拽（end 提交）。
        assert!(ed.canvas_add_rsu_at(10.0, 20.0, Some(1)).is_ok());
        assert!(ed.move_geometry_point(1, 30.0, 40.0));
        let parent = CarRouteMarkerRef { parent_index: 0, static_index: None };
        ed.begin_car_route_marker_drag();
        assert!(ed.move_car_route_marker(parent, 2, 33.5, 100.0).is_ok());
        ed.end_car_route_marker_drag();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 3);
        assert!(ed.persist_pending() && ed.dirty());
        // 连续 undo：每步恢复状态与 dirty；history 记「撤销」。
        assert!(ed.apply_command(EditorCommand::Undo).history_barrier);
        assert_eq!(ed.session.as_ref().unwrap().model.car_routes()[0].location, 11.0);
        assert!(ed.dirty(), "仍有 rsu 与几何改动");
        assert_eq!(ed.history().first().map(String::as_str), Some("撤销"));
        assert!(ed.apply_command(EditorCommand::Undo).history_barrier);
        assert_eq!(ed.session.as_ref().unwrap().routes[0].geom[1].x, 100.0);
        assert!(ed.dirty(), "仍有 rsu 改动");
        assert_eq!(ed.history().first().map(String::as_str), Some("撤销"));
        assert!(ed.apply_command(EditorCommand::Undo).history_barrier);
        assert_snapshot_equal(&initial, &ed.session.as_ref().unwrap().snapshot(), "三步撤销回初始");
        assert!(!ed.dirty(), "撤销回基线必须干净（含 restored_dirty 口径）");
        assert!(ed.persist_pending(), "撤销成功标待写");
        // redo 三步回顶；每次标签「重做」。
        for _ in 0..3 {
            assert!(ed.apply_command(EditorCommand::Redo).history_barrier);
            assert_eq!(ed.history().first().map(String::as_str), Some("重做"));
        }
        assert!(ed.dirty() && ed.persist_pending());
        {
            let s = ed.session.as_ref().unwrap();
            assert_eq!(s.model.car_routes()[0].location, 33.5);
            assert!(s.model.rsu().is_some());
            assert_eq!(s.routes[0].geom[1].x, 30.0);
        }
        // 再 undo 到空；空栈 undo 返回 false 且不标待写/不记历史。
        for _ in 0..3 {
            assert!(ed.apply_command(EditorCommand::Undo).history_barrier);
        }
        ed.clear_persist_pending();
        let history_len = ed.history().len();
        let out = ed.apply_command(EditorCommand::Undo);
        assert!(!out.history_barrier && !out.mutated);
        assert_eq!(ed.history().len(), history_len, "空栈 undo 不记历史");
        assert!(!ed.persist_pending(), "空栈 undo 不标待写");
        let _ = std::fs::remove_file(p);
    }

    /// C4 评审 F1(a)：`run_edit` 成功统一清 `error` 的 accepted delta 锁定（旧手写几何路径不清）。
    #[test]
    fn geometry_move_and_extend_success_clear_prior_error_through_seam() {
        let p = temp_file_with("review_geom_error", &multi_lane_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.error = Some("旧错误".into());
        assert!(ed.move_geometry_point(1, 30.0, 40.0));
        assert!(ed.error.is_none(), "几何点移动成功经 seam 清 error（accepted delta）");
        ed.error = Some("旧错误".into());
        ed.extend_geometry_tail();
        assert!(ed.error.is_none(), "extend_geometry_tail 成功经 seam 清 error（accepted delta）");
        let _ = std::fs::remove_file(p);
    }

    /// C4 评审 F1(b)：UI 帧打开期间画布单击入口（Immediate 时机）受立即屏障保护，帧末不补压第二步。
    #[test]
    fn canvas_entry_inside_open_frame_commits_one_step_and_one_history_label() {
        let p = temp_file_with("review_canvas_frame", &canvas_car_route_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.begin_frame();
        assert!(ed.canvas_add_rsu_at(10.0, 20.0, Some(1)).is_ok());
        ed.end_frame();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 1, "立即屏障：帧末不再补压第二步");
        assert_eq!(
            ed.history().iter().map(String::as_str).collect::<Vec<_>>(),
            vec!["新增 RSU"]
        );

        ed.begin_frame();
        assert!(ed.remove_car_route_marker(CarRouteMarkerRef {
            parent_index: 0,
            static_index: Some(0),
        }));
        ed.end_frame();
        assert_eq!(ed.session.as_ref().unwrap().undo_stack.len(), 2, "第二次帧内画布入口仍只加一步");
        assert_eq!(
            ed.history().iter().map(String::as_str).collect::<Vec<_>>(),
            vec!["删除静态车辆路径", "新增 RSU"]
        );
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn canvas_add_route_saves_undoes_and_rolls_back_failures() {
        let p = temp_file_with("canvas_add_route", &mini_xml());
        let mut ed = RoadEditor::default();
        ed.open_path(&p).unwrap();
        ed.visible = true;
        ed.set_canvas_route_add(true);
        assert_eq!(ed.canvas_right_click(), CanvasRightClick::AddRoute);
        assert_eq!(ed.canvas_add_route_point(100.0, 20.0).unwrap(), None);
        let before = ed.session.as_ref().unwrap().snapshot();
        assert_eq!(ed.canvas_add_route_point(160.0, 20.0).unwrap(), Some(2));
        assert_eq!(ed.session.as_ref().unwrap().model.routes().len(), 2);
        assert!(ed.undo());
        assert_snapshot_equal(&before, &ed.session.as_ref().unwrap().snapshot(), "新增后保存快照");
        assert!(ed.redo());
        assert_eq!(ed.session.as_ref().unwrap().model.routes().len(), 2);
        ed.save().expect("新增路段应保存");
        let saved = NetworkEditModel::from_file(&p).expect("保存后可重载");
        assert!(saved.routes().iter().any(|r| r.road_no == 2 && r.geom.len() == 2));

        let failed_before = ed.session.as_ref().unwrap().snapshot();
        let err = ed.canvas_add_route_point(f64::NAN, 0.0).unwrap_err();
        assert_eq!(err, "画布路段坐标必须为有限数");
        assert_snapshot_equal(
            &failed_before,
            &ed.session.as_ref().unwrap().snapshot(),
            "失败回滚快照",
        );
        let _ = std::fs::remove_file(p);
    }
}
