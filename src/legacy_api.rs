//! Legacy socket 命令族（11 条回合/时钟/RSU/车辆快照命令）的协议语义实现。
//!
//! 传输（accept loop / 行时限 / 写帧）留在 `server.rs`；本模块只做参数解析、
//! 状态操作与响应文本装配，经 `legacy_api::dispatch` 由 `protocol::Family::Legacy` 调用。

use serde_json::Value;

use crate::proto_util::fail_with;
use crate::server_state::ServerState;
use crate::vehicle_api;

// ---------------------------------------------------------------- 失败串

/// 本族失败前缀的唯一组织点，正文由 [`fail_with`] 拼接。
///
/// 前缀文本是**契约文本**：`proto_smoke.py` 的 211 项断言会逐字节对齐实际输出，
/// 改动任何一个字都是行为差异。前缀集中在 `mod prefix`，文本与原闭包/内联字面量
/// **一字未改**。
pub(crate) mod prefix {
    /// **参数解析失败**的前缀（`请求失败：`，全角冒号；不带族前缀）。
    ///
    /// 常量本体在 [`crate::proto_util::REQUEST`]，本行只做再导出（与
    /// `people_api` / `obstacle_api` / `detector_api` / `nmv_api` 同处置）。
    pub use crate::proto_util::REQUEST;

    /// `setRsuSpeedLimit` 的族内失败前缀 —— **文本 owner 在主库 seam**
    /// （[`crate::sim::RSU_SET_SPEED_FAIL_PREFIX`]），本行只做再导出，
    /// 避免 GUI 适配器与协议适配器各存一份。生产路径已不再直接使用它（seam 自带前缀），
    /// 保留给协议层的族前缀契约审计（[`PREFIXES`] / `protocol.rs` 中央清单）。
    #[cfg(test)]
    pub const RSU_SET_SPEED: &str = crate::sim::RSU_SET_SPEED_FAIL_PREFIX;

    /// **全族前缀表**：`(名字, 文本)`。协议层 `protocol.rs` 的契约审计从这里枚举
    /// 新增前缀必须同时登记到此表与协议层中央契约清单。
    /// 表内**只放族内前缀**，不含 `REQUEST`（共享前缀由协议层单独断言一次）。
    ///
    /// **测试期常量**：协议层 `protocol.rs` 的契约审计（`Family::prefix_table`）在测试里
    /// 枚举本表；生产构建不编译它 ⇒ 用 `#[cfg(test)]`，不需要 `allow(dead_code)`。
    #[cfg(test)]
    pub(crate) const PREFIXES: &[(&str, &str)] = &[("RSU_SET_SPEED", RSU_SET_SPEED)];
}

/// 本族命令处理函数的统一签名：`(参数对象, 服务端共享状态) -> 响应文本`。
pub(crate) type Handler = fn(&Value, &ServerState) -> String;

/// `start`：重置并回「开启仿真成功」。
///
/// 同一臂必须**同时**清空结果记账（spec §4.2「清零」）：上一局的轨迹不得出现在这一局的
/// 结果文件里（原版 clear() 不清 carTrajectoryMap 的泄漏不复刻，CONSENSUS D7(a)）。
fn start(_params: &Value, state: &ServerState) -> String {
    state.reset_round();
    "开启仿真成功".to_string()
}

/// `simulationStep`：推进一步并记录该步采样，回「仿真步进成功」。
///
/// 每步**无条件**记账（`CONSENSUS.md` D3b / `spec.md` §4.2）：采样点在本步 `step()` 返回之后
/// （原版顺序：`vehicleCalculate` → 统计 → 轨迹）。记账是**只读观察**：
/// `ResultRecorder::record_step` 只读 `&Simulator`，不写仿真器任何字段
/// （`src/sim.rs` 全批零 diff）。锁序（sim → recorder）与「每步恰好一次记账」唯一由
/// `crate::sim_round::SimRound::step_and_record` 持有；本函数只做参数与响应文本装配
/// （`state.step_and_record()` 委托回 owner）。
fn simulation_step(_params: &Value, state: &ServerState) -> String {
    state.step_and_record();
    "仿真步进成功".to_string()
}

/// `simulationRestart`：重置并回「重启仿真成功」。
///
/// 与 `start` 是**两个不同的处理函数**，各自清账（M5 修复轮 M2 的教训：只接一条命令的缺陷
/// 会被另一条的绿灯掩盖 ⇒ 两条都要有自己的断言）。
fn simulation_restart(_params: &Value, state: &ServerState) -> String {
    state.reset_round();
    "重启仿真成功".to_string()
}

/// `getSimulationTime`：返回 time + timeStep，保留 4 位小数（逆向事实，docs/02 §1.5）。
fn get_simulation_time(_params: &Value, state: &ServerState) -> String {
    let t = state.with_sim(|sim| sim.current_time());
    format!("{t:.4}")
}

/// `getSimulationSpeed`：返回 simulationSpeedChange/60（逆向事实，docs/02 §1.5）；
/// 1 倍速 = 1/60 = 0.0166667（Python 端再用它 × time_step 作 sleep）。
fn get_simulation_speed(_params: &Value, _state: &ServerState) -> String {
    "0.016666666666666666".to_string()
}

/// `setRsuSpeedLimit`：协议保真（源码 `ClientRequest.java:298-321` +
/// `CommunicationInterface.java:27-37` + `RSUAppLayer.java:104-112`）：
/// 成功串 `设置RSU目标限速成功`；失败串 `设置RSU目标限速失败：{原因}`，原因三条：
/// `RSU does not exist or is inactive: {id}` / `speedLimitKmh must be finite and non-negative`
/// / `RSU has no VSL control zone: {id}`。**提交只记目标**，广播记账在 1 s 相位。
fn set_rsu_speed_limit(params: &Value, state: &ServerState) -> String {
    let rsu_id = params.get("rsuId").and_then(|v| v.as_str()).unwrap_or("");
    let kmh = params.get("speedLimitKmh").and_then(|v| v.as_f64());
    // 校验顺序、活跃判定与四条文案由主库 seam 唯一拥有；本函数只做参数取用与锁内适配。
    state.with_sim(|sim| crate::sim::rsu_set_speed_limit(sim, rsu_id, kmh))
}

/// `getVehicleCount`：当前活动车辆数。
fn get_vehicle_count(_params: &Value, state: &ServerState) -> String {
    let c = state.with_sim(|sim| sim.vehicle_count());
    format!("{c}")
}

/// `getVehicleIdList`：当前活动车辆 id 的 JSON 数组文本。
fn get_vehicle_id_list(_params: &Value, state: &ServerState) -> String {
    state.with_sim(|sim| {
        let ids = sim.protocol_vehicle_ids();
        serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_string())
    })
}

/// 本族**命令表**：`命令名 → 处理函数`（11 条回合/时钟/RSU/车辆快照命令），
/// [`dispatch`] 的唯一分派来源。
pub(crate) const COMMANDS: &[(&str, Handler)] = &[
    ("start", start),
    ("simulationStep", simulation_step),
    ("simulationRestart", simulation_restart),
    ("getSimulationTime", get_simulation_time),
    ("getSimulationSpeed", get_simulation_speed),
    ("setRsuSpeedLimit", set_rsu_speed_limit),
    ("getRsuReceivedBsms", handle_get_bsms),
    ("getAllVehiclesInfo", handle_get_all_vehicles),
    ("getVehicleCount", get_vehicle_count),
    ("getVehicleIdList", get_vehicle_id_list),
    ("getSingleVehicleInfo", handle_get_single_vehicle),
];

/// 认领 11 条 legacy 命令并返回响应文本；不认领返回 `None`（查 [`COMMANDS`] 表）。
pub fn dispatch(func: &str, params: &Value, state: &ServerState) -> Option<String> {
    let (_, handler) = COMMANDS.iter().find(|(name, _)| *name == func)?;
    Some(handler(params, state))
}

/// getRsuReceivedBsms：返回符合 Python 端契约的 dict。
/// 需要的字段：rsuId, lastEventTimeSeconds, firstAvailableSequence, nextSequence,
/// truncated, messages[list of {sequence,vehicleId,generationTimeSeconds,receiveTimeSeconds,x,y,
/// vxMs,vyMs,speedMs,headingRad,accelerationMs2}],
/// hasTargetSpeedLimit, targetSpeedLimitKmh, hasBroadcast, lastBroadcastSpeedLimitKmh, lastBroadcastTimeSeconds
///
/// **协议保真（源码 `CommunicationInterface.java:31-37` +
/// `RSUAppLayer.java:67-102` + `ReceivedBsmRecord.java:14,41-56`）**：
/// - `rsuId` 未知/停用 ⇒ 原版错误串 `RSU does not exist or is inactive: {id}`；
/// - `afterSequence` 数值越界时，原版 `ClientRequest` 在游标错误前加「获取RSU接收记录失败：」；
///   非数字沿用本实现的无前缀错误。
/// - `afterSequence` 数值转换与 Java `Number.longValue()` 同口径（`ClientRequest.java:276`）：
///   JSON 数字经 Gson 解析为 `Double` 后**向零截断**，再交 `RSUAppLayer.java:68` 判界
///   （在线双端实测：`-0.5`/`0`/`0.5` → 0 合法；`-1.5` → −1 越界；`末号+0.5` → 末号合法；
///   `末号+1` → 越界）⇒ 有限浮点先截为整数，再查 `0..=last_bsm_sequence`；
/// - `attributes` 缺失/null/空列表 ⇒ 全字段；非列表 ⇒ `attributes不是列表类型`；
///   成员非字符串 ⇒ `attributes中包含非字符串类型`；未知属性 ⇒ `未知BSM属性：{a}`；
/// - `firstAvailableSequence` / `truncated` 按缓存头算（不再恒 1 / 恒 false）。
/// BSM 的 11 项属性：名字与取值函数同一张表。
///
/// 原版属性集是 `ReceivedBsmRecord.java:14` 的 11 个字段；白名单与消息投影
/// 共用本表 ⇒ 加字段不会出现「校验通过但投影忘写、客户端静默缺键」。
const BSM_FIELDS: [(&str, fn(&crate::sim::Bsm) -> Value); 11] = [
    ("sequence", |b| Value::from(b.sequence)),
    ("vehicleId", |b| Value::from(b.vehicle_id.clone())),
    ("generationTimeSeconds", |b| Value::from(b.generation_time)),
    ("receiveTimeSeconds", |b| Value::from(b.receive_time)),
    ("x", |b| Value::from(b.x)),
    ("y", |b| Value::from(b.y)),
    ("vxMs", |b| Value::from(b.vx)),
    ("vyMs", |b| Value::from(b.vy)),
    ("speedMs", |b| Value::from(b.speed_ms)),
    ("headingRad", |b| Value::from(b.heading)),
    ("accelerationMs2", |b| Value::from(b.accel)),
];

fn handle_get_bsms(params: &serde_json::Value, state: &ServerState) -> String {
    const OUT_OF_RANGE: &str =
        "获取RSU接收记录失败：Invalid BSM cursor; reset afterSequence to 0 for a new simulation";
    let rsu_id = params.get("rsuId").and_then(|v| v.as_str()).unwrap_or("RSU_1").to_string();
    state.with_sim(|sim| {
    if !sim.protocol_rsu_active(&rsu_id) {
        return format!("RSU does not exist or is inactive: {rsu_id}");
    }
    let after = match params.get("afterSequence") {
        None => 0u64,
        Some(v) => match v.as_i64() {
            Some(n) if n >= 0 => n as u64,
            Some(_) => return OUT_OF_RANGE.to_string(),
            None => match v.as_u64() {
                Some(n) => n,
                None => match v.as_f64() {
                    // Java `Number.longValue()`：浮点向零截断（`-0.5`→0 合法、`-1.5`→−1 越界），
                    // 截断后由下面的 `after > last_bsm_sequence()` 判上界。
                    Some(f) if f.is_finite() => {
                        let truncated = f as i64;
                        if truncated < 0 {
                            return OUT_OF_RANGE.to_string();
                        }
                        truncated as u64
                    }
                    _ => {
                        return "Invalid BSM cursor; reset afterSequence to 0 for a new simulation"
                            .to_string();
                    }
                },
            },
        },
    };
    if after > sim.last_bsm_sequence() {
        return OUT_OF_RANGE.to_string();
    }
    let attributes: Vec<String> = match params.get("attributes") {
        None | Some(Value::Null) => Vec::new(),
        Some(v) => match v.as_array() {
            None => return "attributes不是列表类型".to_string(),
            Some(arr) => {
                let mut out = Vec::with_capacity(arr.len());
                for item in arr {
                    let Some(name) = item.as_str() else {
                        return "attributes中包含非字符串类型".to_string();
                    };
                    if !BSM_FIELDS.iter().any(|(field, _)| *field == name) {
                        return format!("未知BSM属性：{name}");
                    }
                    out.push(name.to_string());
                }
                out
            }
        },
    };
    let wants = |field: &str| attributes.is_empty() || attributes.iter().any(|a| a == field);

    let first_available = sim.first_available_bsm_sequence();
    let mut msgs: Vec<serde_json::Value> = Vec::new();
    let mut last_seq = after;
    for b in sim.bsms_after(after) {
        let mut m = serde_json::Map::new();
        for (field, value_of) in BSM_FIELDS {
            if wants(field) {
                m.insert(field.into(), value_of(b));
            }
        }
        last_seq = b.sequence;
        msgs.push(serde_json::Value::Object(m));
    }
    // nextSequence == 最后一条的 sequence（Python 端强校验）；无新消息时保持 cursor
    let next_seq = last_seq;
    let rsu = sim.rsu_status();

    let mut out = serde_json::Map::new();
    out.insert("rsuId".into(), rsu_id.into());
    out.insert("lastEventTimeSeconds".into(), sim.protocol_last_event_time().into());
    out.insert("firstAvailableSequence".into(), first_available.into());
    out.insert("nextSequence".into(), next_seq.into());
    // truncated = 请求起点之前的记录已被缓存淘汰（原版 `afterSequence < firstSequence - 1`）
    out.insert("truncated".into(), (after + 1 < first_available).into());
    out.insert("messages".into(), serde_json::Value::Array(msgs));
    out.insert("hasTargetSpeedLimit".into(), rsu.has_target.into());
    if rsu.has_target {
        out.insert("targetSpeedLimitKmh".into(), rsu.target_kmh.into());
    }
    out.insert("hasBroadcast".into(), rsu.has_broadcast.into());
    if rsu.has_broadcast {
        out.insert("lastBroadcastSpeedLimitKmh".into(), rsu.last_broadcast_kmh.into());
        out.insert("lastBroadcastTimeSeconds".into(), rsu.last_broadcast_time.into());
    }
    serde_json::to_string(&serde_json::Value::Object(out)).unwrap_or_else(|_| "{}".to_string())
    })
}

/// getAllVehiclesInfo：返回 {vehicleId: {attributes...}} dict
///
/// 属性装配走 `vehicle_api::vehicle_attrs`（22 属性唯一实现）；`attributes` 为空 = 全量、
/// 未知键静默忽略（既有命令口径，属 Q-A 的 B 半，不改）。
fn handle_get_all_vehicles(params: &serde_json::Value, state: &ServerState) -> String {
    let attributes: Vec<String> = params.get("attributes")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();

    state.with_sim(|sim| {
        let mut out = serde_json::Map::new();
        for (id, v) in sim.protocol_vehicles() {
            let m = vehicle_api::vehicle_attrs(&sim, v, &attributes, vehicle_api::AttrMode::Legacy)
                .unwrap_or_default();
            out.insert(id.clone(), serde_json::Value::Object(m));
        }
        serde_json::to_string(&serde_json::Value::Object(out)).unwrap_or_else(|_| "{}".to_string())
    })
}

/// getSingleVehicleInfo：返回单辆车 dict
///
/// 属性装配走 `vehicle_api::vehicle_attrs`（22 属性唯一实现，与
/// `getAllVehiclesInfo` / `getMultipleVehiclesInfo` 同一份）；未知键静默忽略、
/// `attributes` 为空 = 全量（既有命令口径）。「车不存在」的旧串保持原样（B 半不改）。
fn handle_get_single_vehicle(params: &serde_json::Value, state: &ServerState) -> String {
    let vid = params.get("vehicleId").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let attributes: Vec<String> = params.get("attributes")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();

    state.with_sim(|sim| {
        let Some(v) = sim.protocol_vehicle(&vid) else {
            return fail_with(prefix::REQUEST, "车辆不存在");
        };
        let m = vehicle_api::vehicle_attrs(&sim, v, &attributes, vehicle_api::AttrMode::Legacy)
            .unwrap_or_default();
        serde_json::to_string(&serde_json::Value::Object(m)).unwrap_or_else(|_| "{}".to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::{LaneInfo, Network, Road, Rsu};
    use crate::result_api::test_support::TempDir;
    use crate::sim::{Bsm, Landing, SimConfig, Simulator, VehicleParams, WirelessMode};

    fn net_with_rsu_and_accel_lane() -> Network {
        let mut net = Network::default();
        net.rsu = Some(Rsu {
            name: "RSU_1".to_string(),
            rsu_no: 1,
            x: 0.0,
            y: 0.0,
            radius: 1000.0,
            road_no: 3,
            enabled: true,
            radio: crate::network::RadioConfig::default(),
        });
        net.roads.insert(
            3,
            Road {
                edge: 3,
                length: 100.0,
                lane_num: 1,
                width: 3.5,
                points: vec![(0.0, 0.0), (100.0, 0.0)],
                lane_widths: vec![3.5],
                lane_numbers: vec![1],
                lanes: vec![LaneInfo {
                    no: 1,
                    width: 3.5,
                    speed: 30.0,
                    acceleration: true,
                    solid_left: Vec::new(),
                    solid_right: Vec::new(),
                    node_id: 0,
                }],
                speed_limit: 30.0,
                name: String::new(),
            },
        );
        net.edge_order = vec![3];
        net
    }

    fn state_and_dir(net: Network) -> (std::sync::Arc<ServerState>, TempDir) {
        let tmp = TempDir::new("legacy");
        let state = std::sync::Arc::new(ServerState::new(Simulator::new(net, 0.1), tmp.path()));
        (state, tmp)
    }

    fn ask(state: &ServerState, func: &str, params: &str) -> Option<String> {
        let req = format!(r#"{{"clientRequestFunction":"{func}","clientRequestParameter":{params}}}"#);
        let v: Value = serde_json::from_str(&req).expect("valid test json");
        dispatch(
            v["clientRequestFunction"].as_str().unwrap(),
            &v["clientRequestParameter"],
            state,
        )
    }

    #[test]
    fn simulation_speed_and_time_texts_are_locked() {
        let (state, _tmp) = state_and_dir(Network::default());
        assert_eq!(
            ask(&state, "getSimulationSpeed", "{}").as_deref(),
            Some("0.016666666666666666"),
            "getSimulationSpeed 逐字契约（Python 端 sleep 依赖）"
        );
        assert_eq!(
            ask(&state, "getSimulationTime", "{}").as_deref(),
            Some("0.0000"),
            "初始仿真时刻 4 位文本"
        );
    }

    #[test]
    fn get_single_vehicle_info_missing_vehicle_returns_legacy_error() {
        let (state, _tmp) = state_and_dir(Network::default());
        assert_eq!(
            ask(&state, "getSingleVehicleInfo", r#"{"vehicleId":"nope"}"#).as_deref(),
            Some("请求失败：车辆不存在"),
            "getSingleVehicleInfo 缺失车的旧串"
        );
    }

    #[test]
    fn set_rsu_speed_limit_success_submits_target() {
        let (state, _tmp) = state_and_dir(net_with_rsu_and_accel_lane());
        assert_eq!(
            ask(&state, "setRsuSpeedLimit", r#"{"rsuId":"RSU_1","speedLimitKmh":60}"#).as_deref(),
            Some("设置RSU目标限速成功"),
            "合法提交必须返回成功串"
        );
        let status = state.test_sim().rsu_status();
        assert!(status.has_target, "提交后 hasTargetSpeedLimit 必须为真");
        assert_eq!(status.target_kmh, 60.0, "提交只记目标值");
        assert!(!status.has_broadcast, "广播记账必须留到 1 s 相位（TD-152）");
    }

    #[test]
    fn get_rsu_received_bsms_projects_messages_attributes_and_status() {
        let (state, _tmp) = state_and_dir(net_with_rsu_and_accel_lane());
        {
            let mut sim = state.test_sim();
            sim.seed_bsms([Bsm {
                sequence: 1,
                vehicle_id: "v1".to_string(),
                generation_time: 0.1,
                receive_time: 0.2,
                x: 1.5,
                y: 2.5,
                speed_ms: 3.0,
                vx: 4.0,
                vy: 5.0,
                heading: 6.0,
                accel: 7.0,
            }]);
            sim.set_rsu_speed_limit(45.0);
            for _ in 0..10 {
                sim.step();
            }
        }
        let resp = ask(
            &state,
            "getRsuReceivedBsms",
            r#"{"rsuId":"RSU_1","afterSequence":0,"attributes":["sequence","vehicleId","vxMs"]}"#,
        )
        .expect("legacy 认领");
        let v: Value = serde_json::from_str(&resp).expect("合法 JSON");
        assert_eq!(v["firstAvailableSequence"], 1);
        assert_eq!(v["nextSequence"], 1);
        assert_eq!(v["truncated"], false);
        assert_eq!(v["hasTargetSpeedLimit"], true);
        assert_eq!(v["targetSpeedLimitKmh"], 45.0);
        assert_eq!(v["hasBroadcast"], true);
        assert_eq!(v["lastBroadcastSpeedLimitKmh"], 45.0);
        let msg = &v["messages"][0];
        let obj = msg.as_object().expect("消息对象");
        assert_eq!(obj.len(), 3, "attributes 子集只投影请求的 3 个键：{obj:?}");
        assert_eq!(obj["sequence"], 1);
        assert_eq!(obj["vehicleId"], "v1");
        assert_eq!(obj["vxMs"], 4.0);

        let all = ask(&state, "getRsuReceivedBsms", r#"{"rsuId":"RSU_1","afterSequence":0}"#)
            .expect("legacy 认领");
        let all_v: Value = serde_json::from_str(&all).expect("合法 JSON");
        let all_obj = all_v["messages"][0].as_object().expect("全量消息对象");
        assert_eq!(all_obj.len(), 11, "全量投影恰好 11 项属性：{all_obj:?}");
        assert_eq!(all_obj["generationTimeSeconds"], 0.1);
        assert_eq!(all_obj["headingRad"], 6.0);
        assert_eq!(all_obj["accelerationMs2"], 7.0);
    }

    /// `afterSequence` 是**排他游标**（原版 `ReceivedBsmRecord.sequence > afterSequence`）。
    ///
    /// 回归背景：把 `bsms_after` 的比较从 `>` 改成 `>=` 后
    /// **全部既有测试仍绿** —— 既有 BSM 测试只放 1 条消息、且只从 `afterSequence=0` 读，
    /// 游标的「排他」语义从未被任何断言碰到。本测试用 3 条消息 + 三个游标位置把语义钉死：
    /// 把 `>` 改成 `>=` ⇒ 第一条断言（只应剩 1 条）变红；把 `nextSequence` 的
    /// 「无新消息时保持 cursor」改掉 ⇒ 第二条断言变红。
    #[test]
    fn bsm_cursor_is_exclusive_and_next_sequence_holds_when_no_new_messages() {
        let (state, _tmp) = state_and_dir(net_with_rsu_and_accel_lane());
        {
            let mut sim = state.test_sim();
            sim.seed_bsms((1..=3u64).map(|seq| Bsm {
                sequence: seq,
                vehicle_id: format!("v{seq}"),
                generation_time: seq as f64 / 10.0,
                receive_time: seq as f64 / 10.0,
                x: seq as f64,
                y: 0.0,
                speed_ms: 10.0,
                vx: 10.0,
                vy: 0.0,
                heading: 0.0,
                accel: 0.0,
            }));
        }

        // 游标 = 2 ⇒ 只应返回第 3 条（排他：不含 2）。
        let mid = ask(&state, "getRsuReceivedBsms", r#"{"rsuId":"RSU_1","afterSequence":2}"#)
            .expect("legacy 认领");
        let mid_v: Value = serde_json::from_str(&mid).expect("合法 JSON");
        let seqs: Vec<u64> = mid_v["messages"]
            .as_array()
            .expect("messages 是列表")
            .iter()
            .map(|m| m["sequence"].as_u64().expect("sequence 是整数"))
            .collect();
        assert_eq!(seqs, vec![3], "afterSequence 必须排他：只返回严格大于游标的记录");
        assert_eq!(mid_v["nextSequence"], 3, "有消息时 nextSequence = 最后一条的 sequence");

        // 游标 = 3（已读到末尾）⇒ 无新消息，nextSequence 保持 cursor。
        let end = ask(&state, "getRsuReceivedBsms", r#"{"rsuId":"RSU_1","afterSequence":3}"#)
            .expect("legacy 认领");
        let end_v: Value = serde_json::from_str(&end).expect("合法 JSON");
        assert_eq!(end_v["messages"].as_array().map(|a| a.len()), Some(0), "末尾之后无消息");
        assert_eq!(end_v["nextSequence"], 3, "无新消息时 nextSequence 保持请求游标");
    }

    fn bsm(seq: u64) -> Bsm {
        Bsm {
            sequence: seq,
            vehicle_id: format!("v{seq}"),
            generation_time: seq as f64 / 10.0,
            receive_time: seq as f64 / 10.0,
            x: seq as f64,
            y: 0.0,
            speed_ms: 10.0,
            vx: 10.0,
            vy: 0.0,
            heading: 0.0,
            accel: 0.0,
        }
    }

    fn bsm_response(state: &ServerState, after: u64) -> Value {
        let resp = ask(
            state,
            "getRsuReceivedBsms",
            &format!(r#"{{"rsuId":"RSU_1","afterSequence":{after}}}"#),
        )
        .expect("legacy 认领");
        serde_json::from_str(&resp).expect("合法 JSON")
    }

    /// BSM `attributes`：缺失/null/空列表返回全字段，显式列表只投影指定字段，
    /// 非字符串成员与未知属性按原版报错（逐成员顺序）。兼容键集合照抄
    /// `ReceivedBsmRecord.checkAttributes/toMap`（11 字段；null 视为全字段，列表成员必须为字符串）。
    #[test]
    fn bsm_attribute_selection_matches_original_null_and_validation() {
        let (state, _tmp) = state_and_dir(net_with_rsu_and_accel_lane());
        {
            let mut sim = state.test_sim();
            sim.seed_bsms([bsm(1)]);
        }
        let call = |params: Value| {
            ask(&state, "getRsuReceivedBsms", &params.to_string()).expect("legacy 认领")
        };
        for params in [
            serde_json::json!({"rsuId":"RSU_1","afterSequence":0}),
            serde_json::json!({"rsuId":"RSU_1","afterSequence":0,"attributes":null}),
            serde_json::json!({"rsuId":"RSU_1","afterSequence":0,"attributes":[]}),
        ] {
            let v: Value = serde_json::from_str(&call(params.clone())).expect("合法 JSON");
            let obj = v["messages"][0].as_object().expect("消息对象");
            assert_eq!(obj.len(), 11, "缺失/null/空列表必须返回全字段：{params} → {obj:?}");
            assert_eq!(obj["sequence"], 1);
            assert_eq!(obj["vehicleId"], "v1");
        }
        let selected: Value = serde_json::from_str(&call(serde_json::json!({
            "rsuId":"RSU_1","afterSequence":0,"attributes":["vehicleId","sequence"]
        })))
        .expect("合法 JSON");
        let obj = selected["messages"][0].as_object().expect("消息对象");
        assert_eq!(obj.len(), 2, "显式列表只投影指定字段：{obj:?}");
        assert_eq!(obj["vehicleId"], "v1");
        assert_eq!(obj["sequence"], 1);
        assert!(obj.get("x").is_none());

        for (attrs, want) in [
            (serde_json::json!([42]), "attributes中包含非字符串类型"),
            (serde_json::json!(["sequence", 42]), "attributes中包含非字符串类型"),
            (serde_json::json!(["sequence", null]), "attributes中包含非字符串类型"),
            (serde_json::json!(["nope"]), "未知BSM属性：nope"),
            (serde_json::json!(["sequence", "nope"]), "未知BSM属性：nope"),
            (serde_json::json!("sequence"), "attributes不是列表类型"),
            (serde_json::json!(42), "attributes不是列表类型"),
        ] {
            let resp = call(serde_json::json!({
                "rsuId":"RSU_1","afterSequence":0,"attributes":attrs
            }));
            assert_eq!(resp, want, "attributes={attrs}");
        }
        // 逐成员顺序：未知先于非字符串 / 非字符串先于未知。
        assert_eq!(
            call(serde_json::json!({"rsuId":"RSU_1","afterSequence":0,"attributes":["nope",42]})),
            "未知BSM属性：nope"
        );
        assert_eq!(
            call(serde_json::json!({"rsuId":"RSU_1","afterSequence":0,"attributes":[42,"nope"]})),
            "attributes中包含非字符串类型"
        );
    }

    /// 最近通信事件时刻：phy_mac 与交通时钟分离；无事件为 0.0，已有事件取事件时钟，
    /// 重启后事件时钟清回 0.0。
    #[test]
    fn bsm_last_event_time_uses_comm_clock_not_traffic_clock() {
        let mut cfg = SimConfig::default();
        cfg.wireless_mode = WirelessMode::PhyMac;
        let mut net = net_with_rsu_and_accel_lane();
        net.end_time = 60.0;
        let mut sim = Simulator::new_with_config(net, 0.1, &cfg);
        let mut params = VehicleParams::default();
        params.load_obu = true;
        sim.insert_external_vehicle("v1", &params, Landing::on_road(3, 1, 10.0));
        let tmp = TempDir::new("legacy_comm_clock");
        let state = std::sync::Arc::new(ServerState::new(sim, tmp.path()));

        // 无事件：交通时刻已推进，但通信事件时钟仍为初始 0.0。
        state.test_sim().set_test_time(5.0);
        let idle = bsm_response(&state, 0);
        assert_eq!(idle["lastEventTimeSeconds"], 0.0, "无事件时不得回交通时钟");
        assert_eq!(ask(&state, "getSimulationTime", "{}").as_deref(), Some("5.0000"));

        // 重启清事件时钟并重新跑出事件：已有事件时取最近事件时刻，与交通时钟错开。
        state.reset_round();
        for _ in 0..30 {
            state.step_and_record();
        }
        let response = bsm_response(&state, 0);
        let last_event = response["lastEventTimeSeconds"].as_f64().expect("数值");
        let traffic_time = state.test_sim().current_time();
        assert!(last_event > 0.0, "跑过事件后事件时钟必须前进：{last_event}");
        assert!(
            last_event > traffic_time,
            "事件时钟按 current_time+dt 窗口推进，必须与交通时钟分离：event={last_event} traffic={traffic_time}"
        );
        assert_eq!(
            last_event,
            state.test_sim().protocol_last_event_time(),
            "响应字段与通信事件时钟同源"
        );

        // 重启后事件时钟回到 0.0；即使交通时刻又被手动推进也不回退成交通时钟。
        state.reset_round();
        state.test_sim().set_test_time(7.0);
        let restarted = bsm_response(&state, 0);
        assert_eq!(restarted["lastEventTimeSeconds"], 0.0, "重启必须清零通信事件时钟");
    }

    /// 游标校验：负值 / 超过末序号返回原版游标错误；0、末序号、已淘汰区间按契约处理。
    #[test]
    fn bsm_cursor_rejects_negative_and_past_last_and_accepts_evicted_range() {
        let (state, _tmp) = state_and_dir(net_with_rsu_and_accel_lane());
        {
            let mut sim = state.test_sim();
            sim.seed_bsms((5..=10u64).map(bsm));
            sim.set_bsm_seq_cursor(10, 5);
        }
        let cursor_error = "获取RSU接收记录失败：Invalid BSM cursor; reset afterSequence to 0 for a new simulation";
        for bad in ["-1", "-2", "-1.5"] {
            let resp = ask(
                &state,
                "getRsuReceivedBsms",
                &format!(r#"{{"rsuId":"RSU_1","afterSequence":{bad}}}"#),
            )
            .expect("legacy 认领");
            assert_eq!(resp, cursor_error, "afterSequence={bad}");
        }
        let past = ask(
            &state,
            "getRsuReceivedBsms",
            r#"{"rsuId":"RSU_1","afterSequence":11}"#,
        )
        .expect("legacy 认领");
        assert_eq!(past, cursor_error);
        let non_number = ask(
            &state,
            "getRsuReceivedBsms",
            r#"{"rsuId":"RSU_1","afterSequence":"1"}"#,
        )
        .expect("legacy 认领");
        assert_eq!(non_number, "Invalid BSM cursor; reset afterSequence to 0 for a new simulation");

        let start = bsm_response(&state, 0);
        assert_eq!(start["firstAvailableSequence"], 5);
        assert_eq!(start["nextSequence"], 10);
        assert_eq!(start["truncated"], true);
        let start_seqs: Vec<u64> = start["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["sequence"].as_u64().unwrap())
            .collect();
        assert_eq!(start_seqs, vec![5, 6, 7, 8, 9, 10]);

        let evicted = bsm_response(&state, 2);
        assert_eq!(evicted["truncated"], true, "已淘汰区间内的起点仍返回可用记录并标截断");
        assert_eq!(evicted["nextSequence"], 10);
        assert_eq!(evicted["messages"].as_array().unwrap().len(), 6);

        let last = bsm_response(&state, 10);
        assert!(last["messages"].as_array().unwrap().is_empty());
        assert_eq!(last["nextSequence"], 10);
        assert_eq!(last["truncated"], false);
    }

    /// 小数游标双端样本：原版在线（`lastSequence=65`）实测 `-0.5`/`0`/`0.5` 经 Gson 解析为
    /// `Double` 后 `longValue()` 向零截断为 0 且合法（返回全部 65 条）；`-1.5` 截为 −1 越界；
    /// `末号+0.5` 截为末号合法（空批次）；`末号+1` 越界。本实现按同一转换政策锁住六组样本。
    #[test]
    fn bsm_cursor_fractional_samples_follow_java_longvalue_truncation() {
        let (state, _tmp) = state_and_dir(net_with_rsu_and_accel_lane());
        {
            let mut sim = state.test_sim();
            sim.seed_bsms((5..=10u64).map(bsm));
            sim.set_bsm_seq_cursor(10, 5);
        }
        let cursor_error = "获取RSU接收记录失败：Invalid BSM cursor; reset afterSequence to 0 for a new simulation";
        let ask_cursor = |cursor: &str| {
            ask(
                &state,
                "getRsuReceivedBsms",
                &format!(r#"{{"rsuId":"RSU_1","afterSequence":{cursor}}}"#),
            )
            .expect("legacy 认领")
        };
        for bad in ["-1.5", "-1"] {
            assert_eq!(
                ask_cursor(bad),
                cursor_error,
                "afterSequence={bad} 向零截断后为负，必须越界报错"
            );
        }
        let zero = bsm_response(&state, 0);
        for accepted_zero in ["-0.5", "0", "0.5"] {
            let got = ask_cursor(accepted_zero);
            let parsed: Value = serde_json::from_str(&got).expect("合法游标返回 JSON");
            assert_eq!(
                parsed, zero,
                "afterSequence={accepted_zero} 应向零截断为 0（与 0 样本同结果）"
            );
            assert_eq!(parsed["messages"].as_array().expect("messages").len(), 6);
            assert_eq!(parsed["truncated"], true);
        }
        let last = bsm_response(&state, 10);
        for accepted_last in ["10", "10.5"] {
            let got = ask_cursor(accepted_last);
            let parsed: Value = serde_json::from_str(&got).expect("合法游标返回 JSON");
            assert_eq!(parsed, last, "afterSequence={accepted_last} 应截断为末号 10");
            assert!(parsed["messages"].as_array().expect("messages").is_empty());
            assert_eq!(parsed["nextSequence"], 10);
        }
        for bad in ["11", "11.0"] {
            assert_eq!(
                ask_cursor(bad),
                cursor_error,
                "afterSequence={bad} 超过末号必须报错"
            );
        }

        state.test_sim().seed_bsms((1..=65).map(bsm));
        for (cursor, count) in [("-0.5", 65), ("0", 65), ("0.5", 65), ("65.5", 0)] {
            let batch: Value = serde_json::from_str(&ask_cursor(cursor)).expect("合法游标返回 JSON");
            assert_eq!(batch["messages"].as_array().unwrap().len(), count);
            assert_eq!(batch["nextSequence"], 65);
            assert_eq!(batch["truncated"], false);
        }
    }

    /// 1999 / 2000 / 2001 条未读都在单次响应里全部返回，游标到最新；
    /// 缓存淘汰区间按 `firstAvailableSequence`/`truncated` 报告且不重放旧数据。
    #[test]
    fn bsm_response_returns_all_unread_batches_and_handles_eviction() {
        let (state, _tmp) = state_and_dir(net_with_rsu_and_accel_lane());
        for count in [1999u64, 2000, 2001] {
            {
                let mut sim = state.test_sim();
                sim.seed_bsms((1..=count).map(bsm));
            }
            let v = bsm_response(&state, 0);
            let msgs = v["messages"].as_array().expect("messages 是列表");
            assert_eq!(msgs.len() as u64, count, "单次必须返回全部 {count} 条未读");
            assert_eq!(msgs.last().unwrap()["sequence"], count);
            assert_eq!(v["nextSequence"], count, "游标必须推进到最新序号");
            assert_eq!(v["firstAvailableSequence"], 1);
            assert_eq!(v["truncated"], false);

            let again = bsm_response(&state, count);
            assert!(again["messages"].as_array().expect("messages 是列表").is_empty());
            assert_eq!(again["nextSequence"], count, "无新消息时游标不前进也不重放");
        }

        {
            let mut sim = state.test_sim();
            sim.seed_bsms((5..=10u64).map(bsm));
            sim.set_bsm_seq_cursor(10, 5);
        }
        let evicted = bsm_response(&state, 0);
        let seqs: Vec<u64> = evicted["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["sequence"].as_u64().unwrap())
            .collect();
        assert_eq!(seqs, vec![5, 6, 7, 8, 9, 10], "淘汰后只返回仍可用的全部未读");
        assert_eq!(evicted["firstAvailableSequence"], 5);
        assert_eq!(evicted["nextSequence"], 10);
        assert_eq!(evicted["truncated"], true, "请求起点早于淘汰区间必须报告 truncated");
        let from_edge = bsm_response(&state, 4);
        assert_eq!(from_edge["truncated"], false, "after=4=first-1 不算截断");
        let at_end = bsm_response(&state, 10);
        assert!(at_end["messages"].as_array().unwrap().is_empty());
        assert_eq!(at_end["nextSequence"], 10);
    }
}
