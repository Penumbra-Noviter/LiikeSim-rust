//! 非机动车族（NMV）的协议层：5 条命令（T-917D 起随运行时绑定切换成功/未绑定两条路径）。
//!
//! - 路网 `<nonMotorizedVehicles>` 为空 ⇒ `Simulator::nmv()` 为 `None` ⇒ 全部命令在完成
//!   外层参数校验后回 `请求失败：非机动车运行管理器尚未绑定`（原版 `NonMotorRuntimeRegistry`）。
//! - 路网含 NMV 输入 ⇒ 运行时已绑定：`getNonMotorIdList` 回 JSON 字符串数组，
//!   `getSingleNonMotorInfo` 回属性子集 JSON（4 位小数），三条写命令把外部增/移/删入队并回
//!   原版成功串（`添加非机动车成功` / `移动非机动车成功` / `移除非机动车成功`）。
//!
//! ## 5 条命令的校验顺序（不可换）
//!
//! - `getNonMotorIdList`：**零校验**（连参数都不读）；
//! - `getSingleNonMotorInfo`：nonMotorId → attributes 缺失 → 非列表 → 元素类型；
//! - `addNonMotorXY`：nonMotorId → nonMotorTypeId → x → y → z → angle；
//! - `moveSingleNonMotor`：nonMotorId → x → y → z → angle；
//! - `removeNonMotor`：nonMotorId。
//!
//! 全部通过后：未绑定时一律 `请求失败：非机动车运行管理器尚未绑定`；已绑定时再解析整数 id
//! 并按原版执行（解析失败 → `请求失败：非机动车ID必须是整数: {raw}`）。
//!
//! ## 三个**刻意不同**于行人族的点
//!
//! | 点 | 本模块 | 行人族 | 为什么不能共用 |
//! |---|---|---|---|
//! | `attributes` 形态串 | `attributes必须是列表`（`ClientRequest:1853-1862`，外层助手） | 行人族的形态串（`…不是列表类型`，Impl 内层） | 两个**不同层**的不同串，是两个原版函数 |
//! | 整数取值面 | `Number.intValue()`：**向零截断** + 饱和（`:1831-1840`） | `Integer.parseInt`：只收整值浮点 | `7.5` 在原版 NMV 是 `7`、在行人族是错 |
//! | 数值精度 | `double`（原版形参就是 `double`） | `float` 窄化（`finite_f32_param`） | 本轮票面明定「NMV 不窄化 f32」 |

use serde_json::Value;

use crate::command_table::{dispatch as command_dispatch, CommandHandler};
use crate::nmv_runtime::NmvInfo;
use crate::proto_util::{fail_with, java_double_text, java_int_value};
use crate::sim::Simulator;

/// 失败串的唯一前缀（`请求失败：`，全角冒号；与 `server.rs` 兜底及各族 `prefix::REQUEST` 同前缀）。
///
/// **T-801-09a 起改为 `pub use`**（原为 4 份逐字副本之一，TD-51 第二阶段收敛）：
/// 常量本体在 [`crate::proto_util::REQUEST`]，本模块只做再导出 ⇒ 调用点
/// `prefix::REQUEST` **一字未改**（本文件 7 处 `fail_with(prefix::REQUEST, ..)`）。
pub(crate) mod prefix {
    pub use crate::proto_util::REQUEST;

    /// **全族前缀表**：本族**没有族内前缀**（5 条命令的唯一失败出口是 [`REQUEST`] +
    /// 「尚未绑定」内层串，见 [`unbound`]）⇒ 表为空。协议层契约审计用它区分
    /// 「本族确实无族内前缀」与「忘了写表」（TD-214 / 批次 140）。
    ///
    /// **测试期常量**：协议层 `protocol.rs` 的契约审计（`Family::prefix_table`）在测试里
    /// 枚举本表；生产构建不编译它 ⇒ 用 `#[cfg(test)]`，不需要 `allow(dead_code)`。
    #[cfg(test)]
    pub(crate) const PREFIXES: &[(&str, &str)] = &[];
}

/// 未绑定时的内层串（`NonMotorRuntimeRegistry.java:29-35` 的 ISE 消息，逐字）。
const UNBOUND: &str = "非机动车运行管理器尚未绑定";

/// 渲染「尚未绑定」响应：`请求失败：` + 内层串；5 条命令的唯一出口
/// （拼接本身仍只经 `proto_util::fail_with`）。
fn unbound() -> String {
    fail_with(prefix::REQUEST, UNBOUND)
}

/// `getNonMotorIdList`：零参数校验；已绑定返回 Gson 风格 JSON 字符串数组，未绑定回 [`unbound`]。
fn get_non_motor_id_list(_params: &Value, sim: &Simulator) -> String {
    let Some(nmv) = sim.nmv() else {
        return unbound();
    };
    let ids: Vec<String> = nmv.id_list().into_iter().map(|id| id.to_string()).collect();
    serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_string())
}

/// 本族**命令表**：`命令名 → (效果, 处理函数)`，[`dispatch`] 的唯一分派来源（T-128G / T-130A）。
///
/// 2 条读命令取 `&Simulator`，3 条写命令取 `&mut Simulator`（入队外部增删移）。
pub(crate) const COMMANDS: &[(&str, CommandHandler)] = &[
    // 零校验：即使传 `{"x":"bad"}` 也必须回未绑定串，不得回参数错（票面 AC6）。
    ("getNonMotorIdList", CommandHandler::Read(get_non_motor_id_list)),
    ("getSingleNonMotorInfo", CommandHandler::Read(get_single_non_motor_info)),
    ("addNonMotorXY", CommandHandler::Write(add_non_motor_xy)),
    ("moveSingleNonMotor", CommandHandler::Write(move_single_non_motor)),
    ("removeNonMotor", CommandHandler::Write(remove_non_motor)),
];

/// 非机动车族协议入口：查 [`COMMANDS`] 表，命中则调该条 handler 返回 `Some(响应文本)`。
///
/// 不认领返回 `None`。保留与 `vehicle_api::dispatch` / `people_api::dispatch` 同签名。
pub fn dispatch(func: &str, params: &Value, _sim: &mut Simulator) -> Option<String> {
    command_dispatch(COMMANDS, func, params, _sim)
}

/// 已绑定运行时后按原版解析 `nonMotorId`（`Integer.parseInt`）。
fn parse_non_motor_id(raw: &str) -> Result<i32, String> {
    raw.parse::<i32>()
        .map_err(|_| fail_with(prefix::REQUEST, format!("非机动车ID必须是整数: {raw}")))
}

/// `String.valueOf(value)` 在本仓 JSON 值上的等价文本（Gson 数字按 double 文本）。
fn java_value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number
            .as_f64()
            .map(java_double_text)
            .unwrap_or_else(|| number.to_string()),
        other => other.to_string(),
    }
}

fn render_info(names: &[String], info: &NmvInfo) -> String {
    let mut result = serde_json::Map::new();
    for name in names {
        let value = match name.as_str() {
            "xCoordinate" => info.x,
            "yCoordinate" => info.y,
            "zCoordinate" => info.z,
            "angle" => info.angle,
            _ => continue,
        };
        result.insert(name.clone(), Value::from(value));
    }
    Value::Object(result).to_string()
}

/// `getSingleNonMotorInfo`（`ClientRequest` + `NonMotorValueRetrieval`）。
///
/// 外层形态校验 → 运行时绑定 → id 解析 → 存在性/属性白名单，全部错误统一加 `请求失败：`。
fn get_single_non_motor_info(params: &Value, sim: &Simulator) -> String {
    let raw_id = match request_id_text(params) {
        Ok(raw) => raw,
        Err(resp) => return resp,
    };
    let attributes = match list_value(params.get("attributes")) {
        Ok(items) => items,
        Err(inner) => return fail_with(prefix::REQUEST, inner),
    };
    if !attributes.iter().all(Value::is_string) {
        return fail_with(prefix::REQUEST, "attributes中包含非字符串类型");
    }
    let Some(nmv) = sim.nmv() else {
        return unbound();
    };
    let id = match parse_non_motor_id(&raw_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let names: Vec<String> = attributes
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    match nmv.get_info(id, &names) {
        Ok(info) => render_info(&names, &info),
        Err(inner) => fail_with(prefix::REQUEST, inner),
    }
}

/// `addNonMotorXY`：六参顺序 `nonMotorId → nonMotorTypeId → x → y → z → angle`。
fn add_non_motor_xy(params: &Value, sim: &mut Simulator) -> String {
    let raw_id = match request_id_text(params) {
        Ok(raw) => raw,
        Err(resp) => return resp,
    };
    let type_id = match int_value(first_present(params, "nonMotorTypeId", "non_motor_type_id")) {
        Ok(value) => value,
        Err(inner) => return fail_with(prefix::REQUEST, inner),
    };
    let x = match double_value(params.get("x"), "x") {
        Ok(value) => value,
        Err(inner) => return fail_with(prefix::REQUEST, inner),
    };
    let y = match double_value(params.get("y"), "y") {
        Ok(value) => value,
        Err(inner) => return fail_with(prefix::REQUEST, inner),
    };
    if let Err(inner) = double_value(params.get("z"), "z") {
        return fail_with(prefix::REQUEST, inner);
    }
    let angle = match double_value(params.get("angle"), "angle") {
        Ok(value) => value,
        Err(inner) => return fail_with(prefix::REQUEST, inner),
    };
    let Some(nmv) = sim.nmv_mut() else {
        return unbound();
    };
    let id = match parse_non_motor_id(&raw_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    match nmv.add_external(id, type_id, x, y, angle) {
        Ok(()) => "添加非机动车成功".to_string(),
        Err(inner) => fail_with(prefix::REQUEST, inner),
    }
}

/// `moveSingleNonMotor`：五参顺序 `nonMotorId → x → y → z → angle`（没有 `nonMotorTypeId`）。
fn move_single_non_motor(params: &Value, sim: &mut Simulator) -> String {
    let raw_id = match request_id_text(params) {
        Ok(raw) => raw,
        Err(resp) => return resp,
    };
    let x = match double_value(params.get("x"), "x") {
        Ok(value) => value,
        Err(inner) => return fail_with(prefix::REQUEST, inner),
    };
    let y = match double_value(params.get("y"), "y") {
        Ok(value) => value,
        Err(inner) => return fail_with(prefix::REQUEST, inner),
    };
    if let Err(inner) = double_value(params.get("z"), "z") {
        return fail_with(prefix::REQUEST, inner);
    }
    let angle = match double_value(params.get("angle"), "angle") {
        Ok(value) => value,
        Err(inner) => return fail_with(prefix::REQUEST, inner),
    };
    let Some(nmv) = sim.nmv_mut() else {
        return unbound();
    };
    let id = match parse_non_motor_id(&raw_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    match nmv.move_external(id, x, y, angle) {
        Ok(()) => "移动非机动车成功".to_string(),
        Err(inner) => fail_with(prefix::REQUEST, inner),
    }
}

/// `removeNonMotor`：只有 `nonMotorId`。
fn remove_non_motor(params: &Value, sim: &mut Simulator) -> String {
    let raw_id = match request_id_text(params) {
        Ok(raw) => raw,
        Err(resp) => return resp,
    };
    let Some(nmv) = sim.nmv_mut() else {
        return unbound();
    };
    let id = match parse_non_motor_id(&raw_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    match nmv.remove(id) {
        Ok(()) => "移除非机动车成功".to_string(),
        Err(inner) => fail_with(prefix::REQUEST, inner),
    }
}

// ---------------------------------------------------------------- 六个参数助手
// 语义逐条对应 `socket/ClientRequest.java:1808-1862`；**顺序语义**才是契约，返回值不是。

/// `firstPresent(p, primary, fallback)`（`:1808-1811`）：**主键为 null 才回落**别名。
///
/// `p.get(primary)` 在 Java 里对「缺键」与「显式 null」都返回 null ⇒ 两种形态都回落到
/// 蛇形别名（`non_motor_id` / `non_motor_type_id`）；主键给了非 null 值则别名**完全被忽略**。
fn first_present<'a>(params: &'a Value, primary: &str, fallback: &str) -> Option<&'a Value> {
    match params.get(primary) {
        Some(v) if !v.is_null() => Some(v),
        _ => params.get(fallback),
    }
}

/// `stringValue(v)`（`:1824-1829`）：只要「存在且非 null」就通过，**值不参与任何行为**
/// （原版拿到 `String` 后直接转 `Integer.parseInt`，而该值在本族同样只用于查 runtime）。
fn string_value(value: Option<&Value>) -> Result<(), &'static str> {
    match value {
        Some(v) if !v.is_null() => Ok(()),
        _ => Err("缺少字符串参数"),
    }
}

/// 「取 id → 类型校验 → 渲染前缀」的**唯一实现**（TD-83）：四条命令的 id 面收敛于此。
///
/// ## 收敛掉的四段逐字同形副本
///
/// `getSingleNonMotorInfo` / `addNonMotorXY` / `moveSingleNonMotor` / `removeNonMotor`
/// 原来各自写一遍这三行：
///
/// ```ignore
/// let id = first_present(params, "nonMotorId", "non_motor_id");
/// if let Err(inner) = string_value(id) {
///     return fail_with(prefix::REQUEST, inner);
/// }
/// ```
///
/// 四份副本的风险不是行数而是**分叉**：任一处漏 `请求失败：` 前缀、或把 `null` 拆成一
/// 独立分支走别的串，该命令就与其余三条不一致，而各命令的既有断言只钉自己那一串。
/// 第五条消费 id 的命令落地时也不必再抄第五遍。
/// `all_id_commands_share_one_missing_id_response` 把四条绑成一个断言。
///
/// ## 为什么返回 `Result<(), String>` 而不是 `Result<&Value, String>`
///
/// `id` 的值在本族**不参与任何行为**（见 [`string_value`]：原版取到 `String` 后只用于查一个
/// 恒未绑定的 runtime）。四个调用点都没有 `id` 的消费者 ⇒ 回 `&Value` 只会让每处多一个
/// 未使用绑定（`unused_variables` ⇒ 破 `^warning:` 门禁），且是对未来命令的**投机面**。
/// 收 `()` 是本族当下的真实契约：本函数只判「id 合法与否」。
///
/// ## 错误侧已是成品响应
///
/// `Err` 里装的是**渲染完毕**的整条响应（`fail_with(prefix::REQUEST, …)`），调用点
/// **不得**再包一层前缀 —— 那恰好是四段副本最容易写错的地方，现在只有这一个入口。
fn request_id_text(params: &Value) -> Result<String, String> {
    let value = first_present(params, "nonMotorId", "non_motor_id");
    string_value(value).map_err(|inner| fail_with(prefix::REQUEST, inner))?;
    Ok(java_value_text(value.expect("string_value 已判非空")))
}

/// `intValue(v)`（`:1831-1840`）：缺失 ⇒ `缺少整数参数`；`Number` ⇒ **向零截断 + 饱和**
/// （Java `intValue()`）；非数字 ⇒ 本仓自定串 `nonMotorTypeId不是数字类型`（D3 面，原版该输入
/// 抛 `NumberFormatException` ⇒ 关连接 ⇒ 协议面不可观测）。
///
/// ## 只保留参数层语义，数值核心已收归 [`proto_util::java_int_value`]（TD-82）
///
/// 本函数原含一份与 `proto_util` **逐行同形**的算术副本
/// （成因：T-602a 把 `proto_util` 定为只读 ⇒ 被迫复制，与 TD-64 同源）。
/// TD-82 把数值核心升格为 [`proto_util::java_int_value`] 后，本函数只剩**两件自己的事**：
///
/// 1. **缺失 / 显式 null ⇒ `缺少整数参数`**（原版该函数第一行就是 `if (value == null) throw`，
///    而实参是 `parameter.get(...)` ⇒ 缺键与显式 null 不可区分，必须同串）；
/// 2. **非 `Number` ⇒ 本仓自定串**（原版抛 `NumberFormatException` 逃出 ⇒ 关连接，无串可抄）。
///
/// 参数层语义**不得**下推到 `proto_util`：那两件事是 NMV 族的（串里带
/// `nonMotorTypeId`、缺参串是 `缺少整数参数` 而非 `请求失败：…`），与
/// `int_list` 的 `{key}中包含非数字类型` 不同族。收归的只有算术。
fn int_value(value: Option<&Value>) -> Result<i32, String> {
    let Some(v) = value.filter(|v| !v.is_null()) else {
        return Err("缺少整数参数".to_string());
    };
    match java_int_value(v) {
        Some(i) => Ok(i),
        // 非 `Number`（字符串 / 布尔 / 数组 / 对象）⇒ 原版 `ClassCastException`/NFE 的 D3 改写
        None => Err("nonMotorTypeId不是数字类型".to_string()),
    }
}

/// `doubleValue(v)`（`:1842-1851`）：缺失 ⇒ `缺少数值参数`；非数字/非有限 ⇒ `{key}不是数字类型`。
///
/// **不做 f32 窄化**：原版形参是 `double`（票面「高不确定实现点」#6），与行人族的
/// `proto_util::finite_f32_param` 刻意不同。
fn double_value(value: Option<&Value>, key: &str) -> Result<f64, String> {
    let Some(v) = value.filter(|v| !v.is_null()) else {
        return Err("缺少数值参数".to_string());
    };
    match v.as_f64() {
        Some(f) if f.is_finite() => Ok(f),
        _ => Err(format!("{key}不是数字类型")),
    }
}

/// `listValue(v)`（`:1853-1862`）：**缺失或显式 null** ⇒ `缺少attributes参数`；非列表 ⇒
/// `attributes必须是列表`。
///
/// ⚠ **null 即缺失**（W3 审核 F-01）：源码该函数**第一行**就是 `if (value == null) throw …`，
/// 而唯一调用点的实参是 `parameter.get("attributes")` —— Java `Map.get` 对**缺键**与
/// **显式 null** 都返回 `null` ⇒ 两形态不可区分，必须同串。故这里与同文件
/// `string_value` / `int_value` / `double_value` 三处**同形**：先 `.filter(|v| !v.is_null())`
/// 归一，再判形态。
///
/// ⚠ **与行人族刻意不同**：行人族的取属性是 Impl 内层、**没有 null 特判**（`instanceof List`
/// 对 null 为假）⇒ 它的 `attributes: null` 落的是**形态错**串，不是缺参数串。两串形态相近但是
/// **两个原版函数**的产物，票面「高不确定实现点」#2 明令不得抽公共 helper，也不得互相「对齐」。
fn list_value(value: Option<&Value>) -> Result<&Vec<Value>, &'static str> {
    let Some(v) = value.filter(|v| !v.is_null()) else {
        return Err("缺少attributes参数");
    };
    match v {
        Value::Array(items) => Ok(items),
        _ => Err("attributes必须是列表"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::Road;
    use crate::nmv_runtime::NmvInput;
    use serde_json::json;

    /// 造一个已绑定 NMV 运行时的仿真器：一条直路 + 0 流量输入（绑定但无自动生成）。
    fn bound_sim() -> Simulator {
        let mut net = crate::network::Network::default();
        net.roads.insert(
            1,
            Road {
                edge: 1,
                length: 100.0,
                lane_num: 1,
                width: 3.5,
                points: vec![(0.0, 0.0), (100.0, 0.0)],
                lane_widths: vec![3.5],
                lane_numbers: vec![1],
                lanes: Vec::new(),
                speed_limit: 30.0,
                name: String::new(),
            },
        );
        net.nmv_inputs = vec![NmvInput {
            start_time: 100,
            end_time: 100,
            road_no: 1,
            fino: 1,
            fi_name: "绑定占位".to_string(),
            volume: 0,
        }];
        Simulator::new(net, 0.1)
    }

    /// 发一条命令并取回响应（不被认领即 panic：本族 5 条必须全认领）。
    fn ask(func: &str, params: Value) -> String {
        let mut sim = crate::sim::Simulator::new(crate::network::Network::default(), 0.1);
        dispatch(func, &params, &mut sim).unwrap_or_else(|| panic!("{func} 必须被认领"))
    }

    /// 把**原始请求帧体**（socket 收到的那一行文本）送进本族入口，返回逐字响应。
    ///
    /// 为什么不复用 [`ask`]：`ask` 用 `json!` 宏直接造 `Value`，**跳过了文本→JSON 解码**；
    /// 而 F-01 的缺陷恰好在于「JSON `null` 解码成 `Value::Null` 之后落进哪条臂」。
    /// 本条助手从**字符串**起步，与 socket 侧的 `serde_json::from_str` 同路径。
    ///
    /// `server::dispatch` 是**私有**的（`src/server.rs:180`），故这里复刻它的解码两步：
    /// `clientRequestFunction` → 命令名、`clientRequestParameter` → 参数对象 ——
    /// 与该函数第 8 个 `.or_else` 钩子调 [`dispatch`] 时**完全一致**。
    fn socket_ask(frame: &str) -> String {
        let parsed: Value = serde_json::from_str(frame).expect("帧体必须是合法 JSON");
        let func = parsed["clientRequestFunction"].as_str().expect("必须给 clientRequestFunction");
        let mut sim = crate::sim::Simulator::new(crate::network::Network::default(), 0.1);
        dispatch(func, &parsed["clientRequestParameter"], &mut sim)
            .unwrap_or_else(|| panic!("{func} 必须被本族认领"))
    }

    /// 验收 AC1（`nmv_commands_are_all_claimed`）：5 条全部 `Some`，且**不含** `未实现`。
    ///
    /// `json!({})` 对需要参数的 4 条会回参数错 —— 本条只锁「被认领」这件事，
    /// 终态应答（带全参）由 `nmv_commands_always_report_unbound` 锁。
    /// 命令集合取自命令表 [`COMMANDS`]（T-128G 起唯一认领处）。
    /// 可失败性：漏接任一臂 ⇒ 走 `server::dispatch` 的 `请求失败：未实现 <func>` 兜底 ⇒ 红。
    #[test]
    fn nmv_commands_are_all_claimed() {
        assert_eq!(COMMANDS.len(), 5, "认领集合必须恰好 5 条");
        for func in COMMANDS.iter().map(|(name, _)| *name) {
            let resp = ask(func, json!({}));
            assert!(!resp.contains("未实现"), "{func} 必须被认领，实际 {resp:?}");
        }
    }

    /// 验收 AC1 第 2 条：本模块**只**认领那 5 条；其它族与未知命令一律 `None`。
    ///
    /// 可失败性：把行人族/障碍物族的命令名也认领 ⇒ 红（会让钩子链给出错响应）。
    #[test]
    fn dispatch_does_not_claim_other_families_or_unknown_commands() {
        let mut sim = crate::sim::Simulator::new(crate::network::Network::default(), 0.1);
        for func in [
            "getPeopleIdList",
            "addPeopleXY",
            "addObstacle",
            "getEdgeIdList",
            "getSimulationTime",
            "getNonMotorIdListX",
            "removeNonMotorX",
            "",
        ] {
            assert_eq!(dispatch(func, &json!({}), &mut sim), None, "{func} 不归本族");
        }
    }

    /// 验收 AC2：5 条命令各用**全参合法**输入 ⇒ 逐字 `请求失败：非机动车运行管理器尚未绑定`。
    /// 可失败性：为某条发明成功路径 ⇒ 红；拼成 `…未绑定`（少「尚」）⇒ 红。
    #[test]
    fn nmv_commands_always_report_unbound() {
        let legal = [
            ("getNonMotorIdList", json!({})),
            ("getSingleNonMotorInfo", json!({"nonMotorId": "1", "attributes": []})),
            (
                "addNonMotorXY",
                json!({"nonMotorId": "1", "nonMotorTypeId": 1, "x": 1.0, "y": 2.0, "z": 0.0, "angle": 0.0}),
            ),
            (
                "moveSingleNonMotor",
                json!({"nonMotorId": "1", "x": 1.0, "y": 2.0, "z": 0.0, "angle": 0.0}),
            ),
            ("removeNonMotor", json!({"nonMotorId": "1"})),
        ];
        for (func, params) in legal {
            assert_eq!(
                ask(func, params),
                "请求失败：非机动车运行管理器尚未绑定",
                "{func} 全参合法时的终态应答必须逐字如此"
            );
        }
    }

    /// 验收 AC3：`getSingleNonMotorInfo` 的**五级顺序**（每条只差一个参数）。
    ///
    /// 可失败性：变异 G（attributes 校验挪到 ISE 之后）⇒ ④ 变 ISE ⇒ 红；①② 顺序颠倒 ⇒ ① 红。
    #[test]
    fn nmv_get_single_validation_order() {
        // ① 缺 id（attributes 合法）⇒ 缺字符串
        assert_eq!(
            ask("getSingleNonMotorInfo", json!({"attributes": ["xCoordinate"]})),
            "请求失败：缺少字符串参数"
        );
        // ② 有 id 缺 attributes ⇒ 缺 attributes
        assert_eq!(
            ask("getSingleNonMotorInfo", json!({"nonMotorId": "1"})),
            "请求失败：缺少attributes参数"
        );
        // ③ attributes 非列表 ⇒ 必须是列表
        assert_eq!(
            ask("getSingleNonMotorInfo", json!({"nonMotorId": "1", "attributes": "x"})),
            "请求失败：attributes必须是列表"
        );
        // ④ 元素非字符串 ⇒ 元素类型错（**先于**未绑定）
        assert_eq!(
            ask("getSingleNonMotorInfo", json!({"nonMotorId": "1", "attributes": [1]})),
            "请求失败：attributes中包含非字符串类型"
        );
        // ⑤ 全部通过 ⇒ 未绑定
        assert_eq!(
            ask("getSingleNonMotorInfo", json!({"nonMotorId": "1", "attributes": []})),
            "请求失败：非机动车运行管理器尚未绑定"
        );
    }

    /// 验收 AC4：`addNonMotorXY` 的**六参顺序** + `intValue` 的截断面。
    ///
    /// 每组都「只缺该键」，故报出的键名直接证明顺序。
    /// 可失败性：`x` 提到 `nonMotorTypeId` 前 ⇒ 「缺 nonMotorTypeId」例变缺少数值 ⇒ 红；
    /// 改用 `int_param` ⇒ `7.5` 例变类型错 ⇒ 红。
    #[test]
    fn nmv_add_validation_order() {
        let legal = json!({"nonMotorId": "1", "nonMotorTypeId": 1, "x": 1.0, "y": 2.0, "z": 0.0, "angle": 0.0});
        // 六键逐个删除，报的是该键自己的错
        for (key, want) in [
            ("nonMotorId", "请求失败：缺少字符串参数"),
            ("nonMotorTypeId", "请求失败：缺少整数参数"),
            ("x", "请求失败：缺少数值参数"),
            ("y", "请求失败：缺少数值参数"),
            ("z", "请求失败：缺少数值参数"),
            ("angle", "请求失败：缺少数值参数"),
        ] {
            let mut p = legal.clone();
            p.as_object_mut().expect("对象").remove(key);
            assert_eq!(ask("addNonMotorXY", p), want, "缺 {key}");
        }
        // 顺序判别：同时缺 nonMotorTypeId 与 x ⇒ 报的是更靠前的 nonMotorTypeId
        assert_eq!(
            ask("addNonMotorXY", json!({"nonMotorId": "1", "y": 2.0})),
            "请求失败：缺少整数参数",
            "nonMotorTypeId 必须先于 x"
        );
        // 顺序判别：同时缺 x 与 y ⇒ 报 x（所以 x 在 y 前）
        assert_eq!(
            ask("addNonMotorXY", json!({"nonMotorId": "1", "nonMotorTypeId": 1, "z": 0.0})),
            "请求失败：缺少数值参数",
            "x 必须先于 y"
        );
        // `7.5` 被**截断接受**（Number.intValue()），继续走到未绑定
        let mut p = legal.clone();
        p["nonMotorTypeId"] = json!(7.5);
        assert_eq!(
            ask("addNonMotorXY", p),
            "请求失败：非机动车运行管理器尚未绑定",
            "7.5 必须被向零截断接受（int_param 会误判为类型错）"
        );
        // 非数字单参 ⇒ D3 自定串
        let mut p = legal.clone();
        p["x"] = json!("abc");
        assert_eq!(ask("addNonMotorXY", p), "请求失败：x不是数字类型", "非数字 x");
        let mut p = legal;
        p["nonMotorTypeId"] = json!("abc");
        assert_eq!(
            ask("addNonMotorXY", p),
            "请求失败：nonMotorTypeId不是数字类型",
            "非数字 nonMotorTypeId（D3 自定面）"
        );
    }

    /// 验收 AC4 邻接：`moveSingleNonMotor`（五参，无 `nonMotorTypeId`）与
    /// `removeNonMotor`（只有 id）的顺序面。
    ///
    /// 可失败性：给 `move` 加 `nonMotorTypeId` 校验 ⇒ 「缺 x」例变缺整数 ⇒ 红；
    /// 给 `remove` 加坐标校验 ⇒ 末条红。
    #[test]
    fn nmv_move_and_remove_validation_order() {
        let legal = json!({"nonMotorId": "1", "x": 1.0, "y": 2.0, "z": 0.0, "angle": 0.0});
        for (key, want) in [
            ("nonMotorId", "请求失败：缺少字符串参数"),
            ("x", "请求失败：缺少数值参数"),
            ("y", "请求失败：缺少数值参数"),
            ("z", "请求失败：缺少数值参数"),
            ("angle", "请求失败：缺少数值参数"),
        ] {
            let mut p = legal.clone();
            p.as_object_mut().expect("对象").remove(key);
            assert_eq!(ask("moveSingleNonMotor", p), want, "move 缺 {key}");
        }
        // 同时缺 nonMotorId 与 x ⇒ 报 nonMotorId（id 最前）
        assert_eq!(
            ask("moveSingleNonMotor", json!({"y": 2.0})),
            "请求失败：缺少字符串参数",
            "nonMotorId 必须先于坐标"
        );
        // remove 只读 id：多余的坏坐标不影响
        assert_eq!(
            ask("removeNonMotor", json!({"nonMotorId": "1", "x": "bad"})),
            "请求失败：非机动车运行管理器尚未绑定",
            "removeNonMotor 不校验坐标"
        );
        assert_eq!(ask("removeNonMotor", json!({})), "请求失败：缺少字符串参数", "remove 缺 id");
    }

    /// 验收 AC5：蛇形别名（`non_motor_id` / `non_motor_type_id`）—— 主键为 null **才**回落。
    ///
    /// 可失败性：不实现别名 ⇒ ①② 红；主键 null 不回落 ⇒ ③红；主键非 null 仍回落 ⇒ ④红；
    /// 一律放行（不判缺参数）⇒ ⑤红。
    #[test]
    fn nmv_snake_case_aliases() {
        // ① 只给别名 ⇒ 不报缺少字符串参数
        assert_eq!(
            ask("removeNonMotor", json!({"non_motor_id": "1"})),
            "请求失败：非机动车运行管理器尚未绑定",
            "non_motor_id 别名必须生效"
        );
        // ② 只给别名（整数）⇒ 不报缺少整数参数
        assert_eq!(
            ask(
                "addNonMotorXY",
                json!({"non_motor_id": "1", "non_motor_type_id": 1, "x": 1.0, "y": 2.0, "z": 0.0, "angle": 0.0})
            ),
            "请求失败：非机动车运行管理器尚未绑定",
            "non_motor_type_id 别名必须生效"
        );
        // ③ 主键显式 null + 给别名 ⇒ 回落（Java `p.get(k)` 对显式 null 也返回 null）
        assert_eq!(
            ask("removeNonMotor", json!({"nonMotorId": null, "non_motor_id": "1"})),
            "请求失败：非机动车运行管理器尚未绑定",
            "主键为 null 时必须回落别名"
        );
        // ④ 主键非 null 时别名被忽略：主键合法、别名缺失 ⇒ 仍走到未绑定（不看别名）
        assert_eq!(
            ask("removeNonMotor", json!({"nonMotorId": "1", "non_motor_id": null})),
            "请求失败：非机动车运行管理器尚未绑定",
            "主键非 null 时别名不参与"
        );
        // ⑤ 反向判别：主键缺失、别名也缺失 ⇒ 缺字符串（证明 ①③ 的成功来自别名而非"一律放行"）
        assert_eq!(
            ask("removeNonMotor", json!({"non_motor_idx": "1"})),
            "请求失败：缺少字符串参数",
            "既无主键也无可识别别名 ⇒ 必须报缺参数"
        );
    }

    /// 四条消费 `nonMotorId` 的命令在**同一坏 id**下必须回**同一串**（TD-83 的机制锁）。
    ///
    /// ## 为什么需要这条
    ///
    /// 本文件原有四段**逐字同形**的「取 id → 判字符串 → 拼前缀」块（`getSingleNonMotorInfo` /
    /// `addNonMotorXY` / `moveSingleNonMotor` / `removeNonMotor` 各一份，第五条命令落地时必然
    /// 再复制一段）。四份副本的问题是**行为可以悄悄分叉**：任一处漏掉 `请求失败：` 前缀、
    /// 或把 `null` 单独拆一支走别的串，该命令的回答就与其余三条不一致，而单条命令的既有断言
    /// 只钉自己那一串，**分叉本身没有断言**。本条把四条命令的 id 面绑成一个不可分的整体。
    ///
    /// ## 期望串的来源（源码事实，不由被测实现重算）
    ///
    /// `请求失败：缺少字符串参数`（逐字字面量）：
    /// - 内层 `缺少字符串参数` = `socket/ClientRequest.java:1824-1829` 的 `stringValue` 抛出的串；
    ///   其唯一入参来自 `:1808-1811` 的 `firstPresent`，而 Java `Map.get` 对**缺键**与
    ///   **显式 null** 都返回 `null` ⇒ 两形态在源码里不可区分，必须同串；
    /// - 前缀 `请求失败：` = D3 改写（`PROJECT_REFERENCE.md` §4 #22/#31）。
    ///
    /// ## 可失败性
    ///
    /// - 任一条命令的 id 块手写偏一格（漏前缀 / 换串）⇒ 该命令 ①② 红；
    /// - `string_value` 不再拒 `null`（把 null 当合法值放行）⇒ ② 红（落成未绑定串）；
    /// - `request_prefix` 不回落到 `non_motor_id`（回落链断）⇒ ④ 红。
    #[test]
    fn all_id_commands_share_one_missing_id_response() {
        /// 坏 id 的唯一期望回答（四条命令必须一致）。
        const EXPECT: &str = "请求失败：缺少字符串参数";
        /// 四条消费 `nonMotorId` 的命令（`getNonMotorIdList` 零校验，不在本集合）。
        const WITH_ID: [&str; 4] =
            ["getSingleNonMotorInfo", "addNonMotorXY", "moveSingleNonMotor", "removeNonMotor"];

        for func in WITH_ID {
            // ① 缺键
            assert_eq!(ask(func, json!({})), EXPECT, "{func} 缺 nonMotorId ⇒ 必须 {EXPECT:?}");
            // ② 显式 null（源码里与缺键不可区分 ⇒ 必须**同一个**串，不是"各自碰巧同串"）
            assert_eq!(
                ask(func, json!({"nonMotorId": null})),
                EXPECT,
                "{func} nonMotorId=null ⇒ 与缺键同串"
            );
            // ③ 主键与别名都为 null ⇒ 回落到底仍是「缺」
            assert_eq!(
                ask(func, json!({"nonMotorId": null, "non_motor_id": null})),
                EXPECT,
                "{func} 主键与别名都 null ⇒ 仍是 {EXPECT:?}"
            );
            // ④ 回落链仍通：只给别名 ⇒ id 面**通过**，改由该命令自己的下游参数错拦下
            //   （判据是"不是 id 那个串"，故不需要逐命令写下游串；四条命令的下游各不相同）
            let alias_only = ask(func, json!({"non_motor_id": "1"}));
            assert_ne!(
                alias_only, EXPECT,
                "{func} 只给 non_motor_id 时 id 面必须通过（回落链断了才会回 {EXPECT:?}）"
            );
            assert!(
                alias_only.starts_with("请求失败："),
                "{func} 仍必须是失败响应，实际 {alias_only:?}"
            );
        }
    }

    /// 验收 AC6：`getNonMotorIdList` **零参数校验** —— 坏参数也回未绑定串。
    /// 可失败性：顺手加参数校验（例如复用 `attributes` 的助手）⇒ 红。
    #[test]
    fn nmv_id_list_zero_param_validation() {
        assert_eq!(
            ask("getNonMotorIdList", json!({"x": "bad", "attributes": "x"})),
            "请求失败：非机动车运行管理器尚未绑定",
            "零校验：不读任何参数"
        );
        assert_eq!(ask("getNonMotorIdList", json!({"nonMotorId": 1})), "请求失败：非机动车运行管理器尚未绑定");
    }

    /// T-917D：已绑定路径覆盖 5 条命令成功/错误、JSON 形态与入队落地。
    #[test]
    fn nmv_bound_commands_success_and_error_paths() {
        let mut sim = bound_sim();
        let ask_bound = |sim: &mut Simulator, func: &str, params: Value| {
            dispatch(func, &params, sim).unwrap_or_else(|| panic!("{func} 必须被认领"))
        };

        // 绑定但空网：id 列表是 JSON 空数组，不再返回未绑定串。
        assert_eq!(ask_bound(&mut sim, "getNonMotorIdList", json!({})), "[]");

        // add → 入队（下一步落地）→ 成功串与重复错误。
        let add7 = json!({"nonMotorId": "7", "nonMotorTypeId": 2, "x": 10.5, "y": 20.25, "z": 0.0, "angle": 0.0});
        assert_eq!(
            ask_bound(&mut sim, "addNonMotorXY", add7.clone()),
            "添加非机动车成功"
        );
        assert_eq!(
            ask_bound(&mut sim, "getNonMotorIdList", json!({})),
            r#"["7"]"#,
            "add 命令时刻立即生效（原版 gateway 直调 applyAddNonMotorXY）"
        );
        assert_eq!(
            ask_bound(&mut sim, "addNonMotorXY", add7),
            "请求失败：非机动车 7 已存在，无法重复生成"
        );
        sim.step();
        assert_eq!(
            ask_bound(&mut sim, "getNonMotorIdList", json!({})),
            r#"["7"]"#
        );
        assert_eq!(sim.nmv().unwrap().agent_count(), 1);

        // getSingle：四属性 JSON、子集、空列表、未知属性、不存在、非整数 id。
        let all = ask_bound(
            &mut sim,
            "getSingleNonMotorInfo",
            json!({"nonMotorId": "7", "attributes": ["xCoordinate", "yCoordinate", "zCoordinate", "angle"]}),
        );
        let all: Value = serde_json::from_str(&all).unwrap_or_else(|e| panic!("必须是 JSON: {e}, 得到原文"));
        assert_eq!(all["xCoordinate"].as_f64(), Some(10.5));
        assert_eq!(all["yCoordinate"].as_f64(), Some(20.25));
        assert_eq!(all["zCoordinate"].as_f64(), Some(0.0));
        assert_eq!(all["angle"].as_f64(), Some(0.0));
        assert_eq!(
            ask_bound(
                &mut sim,
                "getSingleNonMotorInfo",
                json!({"nonMotorId": "7", "attributes": ["yCoordinate"]})
            ),
            r#"{"yCoordinate":20.25}"#,
            "只返回请求且已求值的属性，4 位小数 JSON"
        );
        assert_eq!(
            ask_bound(
                &mut sim,
                "getSingleNonMotorInfo",
                json!({"nonMotorId": "7", "attributes": []})
            ),
            "{}"
        );
        assert_eq!(
            ask_bound(
                &mut sim,
                "getSingleNonMotorInfo",
                json!({"nonMotorId": "7", "attributes": ["nope"]})
            ),
            "请求失败：未知非机动车参数请求: nope"
        );
        assert_eq!(
            ask_bound(
                &mut sim,
                "getSingleNonMotorInfo",
                json!({"nonMotorId": "9", "attributes": ["xCoordinate"]})
            ),
            "请求失败：非机动车 9 不在路网中"
        );
        assert_eq!(
            ask_bound(
                &mut sim,
                "getSingleNonMotorInfo",
                json!({"nonMotorId": "abc", "attributes": ["xCoordinate"]})
            ),
            "请求失败：非机动车ID必须是整数: abc"
        );

        // move → 入队落地，再查坐标/角度；错误串覆盖。
        assert_eq!(
            ask_bound(
                &mut sim,
                "moveSingleNonMotor",
                json!({"nonMotorId": "7", "x": 30.5, "y": 40.5, "z": 0.0, "angle": 90.0})
            ),
            "移动非机动车成功"
        );
        let moved_now = ask_bound(
            &mut sim,
            "getSingleNonMotorInfo",
            json!({"nonMotorId": "7", "attributes": ["xCoordinate", "yCoordinate", "angle"]}),
        );
        let moved_now: Value = serde_json::from_str(&moved_now).expect("JSON");
        assert_eq!(moved_now["xCoordinate"].as_f64(), Some(30.5), "move 立即生效");
        assert_eq!(moved_now["yCoordinate"].as_f64(), Some(40.5));
        assert_eq!(moved_now["angle"].as_f64(), Some(90.0));
        sim.step();
        let moved = ask_bound(
            &mut sim,
            "getSingleNonMotorInfo",
            json!({"nonMotorId": "7", "attributes": ["xCoordinate", "yCoordinate", "angle"]}),
        );
        let moved: Value = serde_json::from_str(&moved).expect("JSON");
        assert_eq!(moved["xCoordinate"].as_f64(), Some(30.5));
        assert_eq!(moved["yCoordinate"].as_f64(), Some(40.5));
        assert_eq!(moved["angle"].as_f64(), Some(90.0));
        assert_eq!(
            ask_bound(
                &mut sim,
                "moveSingleNonMotor",
                json!({"nonMotorId": "99", "x": 1.0, "y": 2.0, "z": 0.0, "angle": 0.0})
            ),
            "请求失败：非机动车 99 不在路网中"
        );
        assert_eq!(
            ask_bound(
                &mut sim,
                "moveSingleNonMotor",
                json!({"nonMotorId": "abc", "x": 1.0, "y": 2.0, "z": 0.0, "angle": 0.0})
            ),
            "请求失败：非机动车ID必须是整数: abc"
        );

        // remove → 入队落地清空；不存在与重复移除错误串。
        assert_eq!(
            ask_bound(&mut sim, "removeNonMotor", json!({"nonMotorId": "7"})),
            "移除非机动车成功"
        );
        assert_eq!(
            ask_bound(&mut sim, "getNonMotorIdList", json!({})),
            "[]",
            "remove 立即生效"
        );
        sim.step();
        assert_eq!(ask_bound(&mut sim, "getNonMotorIdList", json!({})), "[]");
        assert_eq!(
            ask_bound(&mut sim, "removeNonMotor", json!({"nonMotorId": "7"})),
            "请求失败：非机动车 7 不在路网中，无法移除"
        );
        assert_eq!(
            ask_bound(&mut sim, "removeNonMotor", json!({"nonMotorId": "abc"})),
            "请求失败：非机动车ID必须是整数: abc"
        );
    }

    // ---------------------------------------------------------------- 助手级（补命令级不可达的边界）

    /// 助手 `first_present`（`ClientRequest:1808-1811`）：**主键为 null 才回落**别名。
    ///
    /// 命令级 AC5 只覆盖「别名生效」这一侧；这里把**四种组合**逐一定死
    /// （缺主键 / 主键 null / 主键非 null / 两者都有）。
    /// 可失败性：写成「主键非 null 也回落」或「缺主键不回落」⇒ 对应断言红。
    #[test]
    fn first_present_falls_back_only_when_primary_null() {
        let p = json!({"a": "1", "b": "2"});
        assert_eq!(first_present(&p, "a", "b").and_then(Value::as_str), Some("1"), "主键非 null ⇒ 用主键");
        let p = json!({"a": null, "b": "2"});
        assert_eq!(first_present(&p, "a", "b").and_then(Value::as_str), Some("2"), "主键 null ⇒ 回落");
        let p = json!({"b": "2"});
        assert_eq!(first_present(&p, "a", "b").and_then(Value::as_str), Some("2"), "缺主键 ⇒ 回落");
        let p = json!({"a": "1"});
        assert!(first_present(&p, "a", "b").is_some(), "两者只给主键");
        assert!(first_present(&json!({}), "a", "b").is_none(), "两者都缺 ⇒ None");
        // 主键为**假值但非 null**（`false` / `0` / `""`）时**不得**回落 —— Java 判的是 `== null`
        let p = json!({"a": false, "b": "2"});
        assert_eq!(first_present(&p, "a", "b"), Some(&Value::Bool(false)), "false 非 null ⇒ 用主键");
    }

    /// 助手 `int_value`（`Number.intValue()`）：**向零截断 + i32 饱和**，不是 `parseInt` 面。
    ///
    /// 这是「NMV 用 `intValue`、行人族用 `Integer.parseInt`」这条源码事实的**判别点**。
    /// 可失败性：改用 `proto_util::int_param` ⇒ 第一组红；用 `round()` 而非 `trunc()`
    /// ⇒ `-7.9` 得 -8 ⇒ 红；不饱和 ⇒ `1e300` 例红。
    #[test]
    fn int_value_truncates_and_saturates_like_java() {
        // 向零截断（不是四舍五入，也不是向下取整）
        for (input, want) in [(7.5, 7), (-7.9, -7), (7.0, 7), (-0.9, 0)] {
            assert_eq!(int_value(Some(&json!(input))), Ok(want), "{input} 必须向零截断成 {want}");
        }
        // 整数字面量与 i64/i32 边界饱和
        assert_eq!(int_value(Some(&json!(7))), Ok(7), "整数");
        assert_eq!(int_value(Some(&json!(9999999999i64))), Ok(i32::MAX), "超 i32 ⇒ 饱和到 MAX");
        assert_eq!(int_value(Some(&json!(-9999999999i64))), Ok(i32::MIN), "超 i32 ⇒ 饱和到 MIN");
        assert_eq!(int_value(Some(&json!(1e300))), Ok(i32::MAX), "1e300 超界 ⇒ 饱和（不是类型错）");
        // 缺失 / null ⇒ 缺整数参数；非数字 ⇒ D3 自定串
        assert_eq!(int_value(None), Err("缺少整数参数".to_string()), "缺失");
        assert_eq!(int_value(Some(&json!(null))), Err("缺少整数参数".to_string()), "null 同缺失");
        assert_eq!(
            int_value(Some(&json!("abc"))),
            Err("nonMotorTypeId不是数字类型".to_string()),
            "非数字 ⇒ D3 自定串"
        );
    }

    /// 助手 `double_value` / `list_value` / `string_value` 的**形态串**面。
    ///
    /// 三个串各自不可互换（`缺少数值参数` / `缺少attributes参数` / `attributes必须是列表`）。
    /// 可失败性：把 `list_value` 的缺失串换成行人族的形态串 ⇒ 第二条红；
    /// 把 `double_value` 改用 `finite_f32_param`（拒 1e300）⇒ 第三条红。
    #[test]
    fn helper_shape_strings_are_distinct() {
        // double_value：缺失 / null ⇒ 缺少数值参数；非数字 ⇒ {key}不是数字类型
        assert_eq!(double_value(None, "x"), Err("缺少数值参数".to_string()), "缺失");
        assert_eq!(double_value(Some(&json!(null)), "z"), Err("缺少数值参数".to_string()), "null");
        assert_eq!(double_value(Some(&json!("1.5")), "y"), Err("y不是数字类型".to_string()), "字符串数字");
        // **不窄化 f32**：1e300 是有限 f64 ⇒ 必须接受（行人族的 finite_f32_param 会拒）
        assert_eq!(double_value(Some(&json!(1e300)), "x"), Ok(1e300), "NMV 数值不窄化 f32");
        assert_eq!(double_value(Some(&json!(-0.5)), "angle"), Ok(-0.5), "负数");

        // list_value：缺失 ⇒ 缺少attributes参数；非数组 ⇒ attributes必须是列表
        assert_eq!(list_value(None), Err("缺少attributes参数"), "缺失");
        // 显式 null ⇒ **同缺失**。旧断言写「外层已判存在」是错的：`list_value` 自己就是外层
        // （对应 `ClientRequest.listValue`），源码该函数**首行**就 null 判
        // （`ClientRequest.java:1853-1856`），而 `Map.get` 对缺键与显式 null 都返回 null。
        assert_eq!(
            list_value(Some(&json!(null))),
            Err("缺少attributes参数"),
            "显式 null 等同缺键（源码 listValue 首行 null 判）"
        );
        assert_eq!(list_value(Some(&json!("x"))), Err("attributes必须是列表"), "标量不是列表");
        assert_eq!(list_value(Some(&json!({"a": 1}))), Err("attributes必须是列表"), "对象不是列表");
        assert_eq!(list_value(Some(&json!([]))), Ok(&Vec::<Value>::new()), "空数组合法");

        // string_value：只判「存在且非 null」，值不参与行为
        assert_eq!(string_value(Some(&json!("1"))), Ok(()), "字符串");
        assert_eq!(string_value(Some(&json!(1))), Ok(()), "**数字也通过**（原版只判 null）");
        assert_eq!(string_value(Some(&json!(false))), Ok(()), "布尔也通过");
        assert_eq!(string_value(Some(&json!(null))), Err("缺少字符串参数"), "null ⇒ 缺参数");
        assert_eq!(string_value(None), Err("缺少字符串参数"), "缺失 ⇒ 缺参数");
    }

    /// 回归（W3 审核 **F-01**）：`attributes` 显式 JSON `null` 必须归入**缺失**分支。
    ///
    /// 源码事实：`socket/ClientRequest.java:1853-1856` 的 `listValue(Object)` **第一行**就是
    /// `if (value == null) throw new IllegalArgumentException("缺少attributes参数")`；而唯一调用点是
    /// `:256` 的 `ClientRequest.listValue(parameter.get("attributes"))` —— Java 的 `Map.get`
    /// 对**缺键**与**显式 null** 都返回 `null` ⇒ 两种形态在源码里**不可区分**，必须同串。
    ///
    /// 修前实测（基线 `80a5f47`，真 socket）：`attributes:null` 被 `Some(_)` 臂吃掉 ⇒
    /// `请求失败：attributes必须是列表`（错 —— `list_value` 自己就是外层，没有「外层已判存在」）。
    ///
    /// 可失败性：`list_value` 退回不过滤 null ⇒ ① 红（`Some(Value::Null)` 落 `Some(_)`）；
    /// 修复过头（把非 null 的非列表也归缺失）⇒ ③ 红。
    #[test]
    fn nmv_attributes_explicit_null_is_missing_at_socket_layer() {
        // ① 显式 null ⇒ 缺失串（F-01 主判据；帧体逐字照 socket 收到的那一行）
        let null_resp = socket_ask(
            r#"{"clientRequestFunction":"getSingleNonMotorInfo","clientRequestParameter":{"nonMotorId":"1","attributes":null}}"#,
        );
        assert_eq!(
            null_resp, "请求失败：缺少attributes参数",
            "显式 null 必须与缺键同串（源码 listValue 首行 null 判；Map.get 两者都回 null）"
        );

        // ② 缺键 ⇒ **同一个**串（判据是「不可区分」，不是「各自碰巧同串」）
        let missing = socket_ask(
            r#"{"clientRequestFunction":"getSingleNonMotorInfo","clientRequestParameter":{"nonMotorId":"1"}}"#,
        );
        assert_eq!(missing, null_resp, "缺键与显式 null 在源码里不可区分");

        // ③ 反向判别：非 null 的非列表仍是形态错 ⇒ 修复没有把「必须是列表」一并吞掉
        let not_list = socket_ask(
            r#"{"clientRequestFunction":"getSingleNonMotorInfo","clientRequestParameter":{"nonMotorId":"1","attributes":"x"}}"#,
        );
        assert_eq!(not_list, "请求失败：attributes必须是列表", "非 null 非列表不得被归入缺失分支");

        // ④ 空数组仍合法（越过形态校验，落到未绑定）⇒ 修复没破坏正路
        let empty = socket_ask(
            r#"{"clientRequestFunction":"getSingleNonMotorInfo","clientRequestParameter":{"nonMotorId":"1","attributes":[]}}"#,
        );
        assert_eq!(empty, "请求失败：非机动车运行管理器尚未绑定", "空数组仍是合法列表");
    }

    /// T-917D：已绑定路径的 add/move/remove 均先完成外层参数校验，再触及运行时。
    #[test]
    fn nmv_bound_write_commands_keep_outer_validation_before_id_parse() {
        let mut sim = bound_sim();
        // 缺少坐标时，即使 id 非整数也先报外层参数错（原版实参自左向右求值）。
        assert_eq!(
            dispatch(
                "addNonMotorXY",
                &json!({"nonMotorId": "abc", "nonMotorTypeId": 1, "x": 1.0}),
                &mut sim
            ),
            Some("请求失败：缺少数值参数".to_string())
        );
        assert_eq!(
            dispatch(
                "moveSingleNonMotor",
                &json!({"nonMotorId": "abc", "x": 1.0}),
                &mut sim
            ),
            Some("请求失败：缺少数值参数".to_string())
        );
        // 参数齐全后才解析 id。
        assert_eq!(
            dispatch("removeNonMotor", &json!({"nonMotorId": ""}), &mut sim),
            Some("请求失败：非机动车ID必须是整数: ".to_string())
        );
    }
}
