//! GUI 专用运行期控制操作（`RuntimeOp`）与执行结果。
//!
//! # 边界
//!
//! - GUI 不持有 `Simulator`：操作由 worker 线程在 [`crate::controller::WorkerCore`] 内执行，
//!   本模块只定义「操作是什么」与「怎么执行」，不涉及线程或窗口。
//! - **协议文本不在此复刻**：除 RSU（主库 `legacy_api` 需要 `ServerState`，见 [`RuntimeOp::SetRsuSpeedLimit`]）
//!   外，一律委托主库各族 `dispatch`，参数键/成功串/失败串都以主库为唯一权威。
//! - 成功判据：`message.ends_with("成功")`（主库全部协议成功串均以「成功」结尾）。

use liikesim_rs::sim::Simulator;

/// 一次运行期控制操作（GUI → worker）。
#[derive(Debug, Clone, PartialEq)]
pub enum RuntimeOp {
    /// `setCurrentPhaseId`：切换交叉口当前相位。
    SetPhase {
        /// 交叉口节点号（`trafficLightId`）。
        node_id: i32,
        /// 相位号（`phaseId`）。
        phase_no: i32,
    },
    /// `setPhaseState`：改相位灯色串（G/R/Y，长度须与灯位数一致）。
    SetPhaseState {
        /// 交叉口节点号。
        node_id: i32,
        /// 相位号。
        phase_no: i32,
        /// 灯色串（如 `GGG`）。
        state: String,
    },
    /// `setPhaseDuration`：改相位持续时间（秒，必须为正）。
    SetPhaseDuration {
        /// 交叉口节点号。
        node_id: i32,
        /// 相位号。
        phase_no: i32,
        /// 相位时长（秒）。
        duration: i32,
    },
    /// `setLaneSpeedLimit`：设车道限速覆盖值（m/s）。
    SetLaneSpeedLimit {
        /// 路段号（`edgeId`）。
        edge: i32,
        /// 车道号（`laneId`）。
        lane: i32,
        /// 限速值（`speedLimit`，m/s）。
        limit: f64,
    },
    /// `setLaneOpen`：开闭车道（`isOpen` 1=开 / 0=关）。
    SetLaneOpen {
        /// 路段号。
        edge: i32,
        /// 车道号。
        lane: i32,
        /// 是否开放。
        open: bool,
    },
    /// `setLaneVehicleTypeRestriction`：设置限行车型列表（空列表 = 不限行）。
    SetLaneVehicleTypeRestriction {
        /// 路段号。
        edge: i32,
        /// 车道号。
        lane: i32,
        /// 限行车型 id 列表。
        types: Vec<i32>,
    },
    /// 设置/清除应急车道（GUI 路网编辑面板；非 socket 命令，重启清空）。
    SetLaneEmergency {
        /// 路段号。
        edge: i32,
        /// 车道号。
        lane: i32,
        /// 是否应急车道。
        emergency: bool,
    },
    /// `setRsuSpeedLimit`：提交 RSU 目标限速（km/h）。主库 `legacy_api` 需要 `ServerState`，
    /// GUI 侧按 `legacy_api.rs` 同等校验顺序与逐字串实现，成功后调用 `Simulator::set_rsu_speed_limit`。
    SetRsuSpeedLimit {
        /// RSU 名称（`rsuId`）。
        rsu_id: String,
        /// 目标限速（km/h，必须有限且非负）。
        kmh: f64,
    },
    /// `addObstacle`：添加障碍物（当前主库仅实现 `落石`）。
    AddObstacle {
        /// 障碍物类型（`type`，`落石` / `塌方`）。
        kind: String,
        /// 尺寸（`size`）。
        size: f64,
        /// 中心 x。
        x: f64,
        /// 中心 y。
        y: f64,
    },
    /// `addPeopleXY`：添加行人（`peopleTypeId` 固定 1，`z`/`angle` 固定 0）。
    /// **入队 pending，下一仿真步才落地**。
    AddPerson {
        /// 行人 id（发送为字符串）。
        id: i32,
        /// x 坐标。
        x: f64,
        /// y 坐标。
        y: f64,
    },
    /// `moveSinglePeople`：移动已落地行人（下一仿真步生效）。
    MovePerson {
        /// 行人 id。
        id: i32,
        /// x 坐标。
        x: f64,
        /// y 坐标。
        y: f64,
        /// 朝向角（弧度）。
        angle: f64,
    },
    /// `removePeople`：移除已落地行人（下一仿真步生效）。
    RemovePerson {
        /// 行人 id。
        id: i32,
    },
}

/// 一次控制操作的结果（协议原文，不重写）。
#[derive(Debug, Clone, PartialEq)]
pub struct ControlOutcome {
    /// 是否成功（成功串以「成功」结尾）。
    pub ok: bool,
    /// 协议原文（成功串或失败串）。
    pub message: String,
}

impl RuntimeOp {
    /// 操作所属类别（日志/测试用中文短名）。
    pub fn family(&self) -> &'static str {
        match self {
            Self::SetPhase { .. } | Self::SetPhaseState { .. } | Self::SetPhaseDuration { .. } => "信号",
            Self::SetLaneSpeedLimit { .. }
            | Self::SetLaneOpen { .. }
            | Self::SetLaneEmergency { .. }
            | Self::SetLaneVehicleTypeRestriction { .. } => "车道",
            Self::SetRsuSpeedLimit { .. } => "RSU",
            Self::AddObstacle { .. } => "障碍物",
            Self::AddPerson { .. } | Self::MovePerson { .. } | Self::RemovePerson { .. } => "行人",
        }
    }

    /// 面向日志的可读描述。
    pub fn label(&self) -> String {
        match self {
            Self::SetPhase { node_id, phase_no } => {
                format!("切换相位：节点{node_id} → 相位{phase_no}")
            }
            Self::SetPhaseState {
                node_id,
                phase_no,
                state,
            } => format!("设置相位状态：节点{node_id} 相位{phase_no} → {state}"),
            Self::SetPhaseDuration {
                node_id,
                phase_no,
                duration,
            } => format!("设置相位时长：节点{node_id} 相位{phase_no} → {duration}s"),
            Self::SetLaneSpeedLimit { edge, lane, limit } => {
                format!("设置车道限速：路段{edge} 车道{lane} → {limit} m/s")
            }
            Self::SetLaneOpen { edge, lane, open } => {
                format!("{}车道：路段{edge} 车道{lane}", if *open { "开放" } else { "关闭" })
            }
            Self::SetLaneEmergency {
                edge,
                lane,
                emergency,
            } => format!(
                "{}应急车道：路段{edge} 车道{lane}",
                if *emergency { "设置" } else { "取消" }
            ),
            Self::SetLaneVehicleTypeRestriction { edge, lane, types } => {
                format!("设置车道限行：路段{edge} 车道{lane} → {types:?}")
            }
            Self::SetRsuSpeedLimit { rsu_id, kmh } => {
                format!("设置RSU目标限速：{rsu_id} → {kmh} km/h")
            }
            Self::AddObstacle { kind, size, x, y } => {
                format!("添加障碍物：{kind} 尺寸{size} @({x}, {y})")
            }
            Self::AddPerson { id, x, y } => format!("添加行人：id{id} @({x}, {y})"),
            Self::MovePerson { id, x, y, angle } => {
                format!("移动行人：id{id} → ({x}, {y}) 角度{angle}")
            }
            Self::RemovePerson { id } => format!("移除行人：id{id}"),
        }
    }
}

/// 协议原文 → 结果（成功串统一以「成功」结尾）。
pub fn outcome_from_protocol(message: String) -> ControlOutcome {
    let ok = message.ends_with("成功");
    ControlOutcome { ok, message }
}

fn dispatch_or_missing(
    func: &str,
    params: &serde_json::Value,
    sim: &mut Simulator,
    call: impl FnOnce(&str, &serde_json::Value, &mut Simulator) -> Option<String>,
) -> ControlOutcome {
    match call(func, params, sim) {
        Some(message) => outcome_from_protocol(message),
        None => ControlOutcome {
            ok: false,
            message: format!("请求失败：GUI 未接入命令 {func}"),
        },
    }
}

/// 在当前仿真上执行一条控制操作（协议参数在此装配，校验/文案交给主库）。
pub fn execute(sim: &mut Simulator, op: &RuntimeOp) -> ControlOutcome {
    use serde_json::json;
    match op {
        RuntimeOp::SetPhase { node_id, phase_no } => dispatch_or_missing(
            "setCurrentPhaseId",
            &json!({"trafficLightId": node_id, "phaseId": phase_no}),
            sim,
            liikesim_rs::signal_api::dispatch,
        ),
        RuntimeOp::SetPhaseState {
            node_id,
            phase_no,
            state,
        } => dispatch_or_missing(
            "setPhaseState",
            &json!({"trafficLightId": node_id, "phaseId": phase_no, "state": state}),
            sim,
            liikesim_rs::signal_api::dispatch,
        ),
        RuntimeOp::SetPhaseDuration {
            node_id,
            phase_no,
            duration,
        } => dispatch_or_missing(
            "setPhaseDuration",
            &json!({"trafficLightId": node_id, "phaseId": phase_no, "duration": duration}),
            sim,
            liikesim_rs::signal_api::dispatch,
        ),
        RuntimeOp::SetLaneSpeedLimit { edge, lane, limit } => dispatch_or_missing(
            "setLaneSpeedLimit",
            &json!({"edgeId": edge, "laneId": lane, "speedLimit": limit}),
            sim,
            liikesim_rs::lane_api::dispatch,
        ),
        RuntimeOp::SetLaneOpen { edge, lane, open } => dispatch_or_missing(
            "setLaneOpen",
            &json!({"edgeId": edge, "laneId": lane, "isOpen": if *open { 1 } else { 0 }}),
            sim,
            liikesim_rs::lane_api::dispatch,
        ),
        RuntimeOp::SetLaneEmergency {
            edge,
            lane,
            emergency,
        } => {
            sim.set_lane_emergency(*edge, *lane, *emergency);
            ControlOutcome {
                ok: true,
                message: if *emergency {
                    "设置应急车道成功".into()
                } else {
                    "取消应急车道成功".into()
                },
            }
        }
        RuntimeOp::SetLaneVehicleTypeRestriction { edge, lane, types } => dispatch_or_missing(
            "setLaneVehicleTypeRestriction",
            &json!({"edgeId": edge, "laneId": lane, "vehicleTypeRestriction": types}),
            sim,
            liikesim_rs::lane_api::dispatch,
        ),
        RuntimeOp::SetRsuSpeedLimit { rsu_id, kmh } => execute_rsu_speed_limit(sim, rsu_id, *kmh),
        RuntimeOp::AddObstacle { kind, size, x, y } => dispatch_or_missing(
            "addObstacle",
            &json!({"type": kind, "size": size, "x": x, "y": y}),
            sim,
            liikesim_rs::obstacle_api::dispatch,
        ),
        RuntimeOp::AddPerson { id, x, y } => dispatch_or_missing(
            "addPeopleXY",
            &json!({
                "peopleId": id.to_string(),
                "peopleTypeId": 1,
                "x": x,
                "y": y,
                "z": 0.0,
                "angle": 0.0
            }),
            sim,
            liikesim_rs::people_api::dispatch,
        ),
        RuntimeOp::MovePerson { id, x, y, angle } => dispatch_or_missing(
            "moveSinglePeople",
            &json!({
                "peopleId": id.to_string(),
                "x": x,
                "y": y,
                "z": 0.0,
                "angle": angle
            }),
            sim,
            liikesim_rs::people_api::dispatch,
        ),
        RuntimeOp::RemovePerson { id } => dispatch_or_missing(
            "removePeople",
            &json!({"peopleId": id.to_string()}),
            sim,
            liikesim_rs::people_api::dispatch,
        ),
    }
}

/// `setRsuSpeedLimit` 的族失败前缀（与主库 `legacy_api.rs` 逐字一致）。
const RSU_SET_SPEED_FAIL: &str = "设置RSU目标限速失败：";

fn rsu_fail(inner: impl AsRef<str>) -> ControlOutcome {
    ControlOutcome {
        ok: false,
        message: format!("{RSU_SET_SPEED_FAIL}{}", inner.as_ref()),
    }
}

/// 与主库 `legacy_api::set_rsu_speed_limit` 同序校验：kmh → RSU 活跃 → VSL 控制区 → 提交目标。
fn execute_rsu_speed_limit(sim: &mut Simulator, rsu_id: &str, kmh: f64) -> ControlOutcome {
    if !kmh.is_finite() || kmh < 0.0 {
        return rsu_fail("speedLimitKmh must be finite and non-negative");
    }
    let active = sim
        .net()
        .rsu
        .as_ref()
        .is_some_and(|rsu| rsu.enabled && rsu.name == rsu_id);
    if !active {
        return rsu_fail(format!("RSU does not exist or is inactive: {rsu_id}"));
    }
    if !sim.has_vsl_zone() {
        return rsu_fail(format!("RSU has no VSL control zone: {rsu_id}"));
    }
    sim.set_rsu_speed_limit(kmh);
    outcome_from_protocol("设置RSU目标限速成功".to_string())
}

#[cfg(test)]
pub(crate) mod test_support {
    //! 跨模块测试共用的手搓路网 fixture（仅 `cfg(test)` 编译）。

    use liikesim_rs::network::{
        ConnKind, Connector, LaneInfo, Network, Node, Road, Rsu, SignalPhase,
    };

    /// RSU 测试路网（等价主库 `legacy_api::tests::net_with_rsu_and_accel_lane`）：
    /// RSU_1 启用 + 路段 3 单车道；`acceleration` 决定是否有 VSL 控制区。
    pub(crate) fn rsu_net(acceleration: bool) -> Network {
        let mut net = Network::default();
        net.rsu = Some(Rsu {
            name: "RSU_1".to_string(),
            rsu_no: 1,
            x: 0.0,
            y: 0.0,
            radius: 1000.0,
            road_no: 3,
            enabled: true,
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
                    acceleration,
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

    /// 最小双车道路网（路段 1 × 车道 1/2），用于车道操作测试。
    pub(crate) fn lane_net() -> Network {
        let mut net = Network::default();
        let lanes: Vec<LaneInfo> = (1..=2)
            .map(|no| LaneInfo {
                no,
                width: 3.5,
                speed: 30.0,
                acceleration: false,
                solid_left: Vec::new(),
                solid_right: Vec::new(),
                node_id: 0,
            })
            .collect();
        net.roads.insert(
            1,
            Road {
                edge: 1,
                length: 100.0,
                lane_num: 2,
                width: 7.0,
                points: vec![(0.0, 0.0), (100.0, 0.0)],
                lane_widths: vec![3.5, 3.5],
                lane_numbers: vec![1, 2],
                lanes,
                speed_limit: 30.0,
                name: String::new(),
            },
        );
        net.edge_order = vec![1];
        net
    }

    /// 与主库 `signal_api::tests::signal_net` 同构的最小信号路网（2 个节点 × 2 相位）。
    pub(crate) fn signal_net() -> Network {
        let mut net = Network::default();
        for num in [1, 2] {
            net.nodes.insert(
                num,
                Node {
                    num,
                    tl: 0,
                    node_type: "priority".into(),
                },
            );
        }
        for edge in [1, 2, 3, 4] {
            net.roads.insert(
                edge,
                Road {
                    edge,
                    length: 300.0,
                    lane_num: 1,
                    width: 3.5,
                    points: vec![(0.0, 0.0), (300.0, 0.0)],
                    lane_widths: vec![3.5],
                    lane_numbers: vec![1],
                    lanes: Vec::new(),
                    speed_limit: 30.0,
                    name: String::new(),
                },
            );
        }
        for (node_id, from_edge, to_edge) in [(1, 1, 2), (2, 3, 4)] {
            for link in 1..=3 {
                net.connectors.push(Connector {
                    from_edge,
                    from_lane: 1,
                    to_edge,
                    to_lane: 1,
                    node_id,
                    speed: 30.0,
                    length: 20.0,
                    link_index: link,
                    kind: ConnKind::Connection,
                });
            }
        }
        net.signal_phases = vec![
            SignalPhase {
                node_id: 1,
                phase_no: 1,
                phase_name: "东西".into(),
                phase_state: "GGG".into(),
                next_phase: 2,
                duration: 20,
                offset: 0,
            },
            SignalPhase {
                node_id: 1,
                phase_no: 2,
                phase_name: "东西".into(),
                phase_state: "GGG".into(),
                next_phase: 1,
                duration: 20,
                offset: 0,
            },
            SignalPhase {
                node_id: 2,
                phase_no: 1,
                phase_name: "东西".into(),
                phase_state: "GGG".into(),
                next_phase: 2,
                duration: 20,
                offset: 0,
            },
            SignalPhase {
                node_id: 2,
                phase_no: 2,
                phase_name: "东西".into(),
                phase_state: "GGG".into(),
                next_phase: 1,
                duration: 20,
                offset: 0,
            },
        ];
        net.edge_order = vec![1, 2, 3, 4];
        net
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{lane_net, rsu_net, signal_net};
    use super::*;
    use liikesim_rs::network::Network;

    fn lane_sim() -> Simulator {
        Simulator::new(lane_net(), 0.1)
    }

    fn lane_overlay(
        view: &liikesim_rs::sim::view::FrameView,
        edge: i32,
        lane: i32,
    ) -> liikesim_rs::sim::view::LaneOverlayView {
        view.lane_overlays
            .iter()
            .find(|o| o.edge == edge && o.lane == lane)
            .expect("车道覆盖层存在")
            .clone()
    }

    #[test]
    fn lane_speed_limit_success_and_missing_edge_fail() {
        let mut sim = lane_sim();
        let ok = execute(
            &mut sim,
            &RuntimeOp::SetLaneSpeedLimit {
                edge: 1,
                lane: 2,
                limit: 22.5,
            },
        );
        assert!(ok.ok, "{ok:?}");
        assert_eq!(ok.message, "设置车道限速成功");
        let overlay = lane_overlay(&sim.view_frame(0), 1, 2);
        assert_eq!(overlay.speed_limit, Some(22.5));

        let bad = execute(
            &mut sim,
            &RuntimeOp::SetLaneSpeedLimit {
                edge: 99,
                lane: 1,
                limit: 10.0,
            },
        );
        assert!(!bad.ok);
        assert_eq!(bad.message, "设置车道限速失败：路段99不存在");
    }

    #[test]
    fn lane_open_success_maps_bool_to_is_open_flag_and_reflects_overlay() {
        let mut sim = lane_sim();
        let closed = execute(
            &mut sim,
            &RuntimeOp::SetLaneOpen {
                edge: 1,
                lane: 1,
                open: false,
            },
        );
        assert!(closed.ok, "{closed:?}");
        assert_eq!(closed.message, "设置车道开闭状态成功");
        assert_eq!(lane_overlay(&sim.view_frame(0), 1, 1).open, Some(false));

        let opened = execute(
            &mut sim,
            &RuntimeOp::SetLaneOpen {
                edge: 1,
                lane: 1,
                open: true,
            },
        );
        assert!(opened.ok);
        assert_eq!(lane_overlay(&sim.view_frame(0), 1, 1).open, Some(true));

        let missing_lane = execute(
            &mut sim,
            &RuntimeOp::SetLaneOpen {
                edge: 1,
                lane: 99,
                open: true,
            },
        );
        assert!(!missing_lane.ok);
        assert_eq!(missing_lane.message, "设置车道开闭状态失败：车道99不存在");
    }

    #[test]
    fn lane_restriction_success_and_missing_edge_fail() {
        let mut sim = lane_sim();
        let ok = execute(
            &mut sim,
            &RuntimeOp::SetLaneVehicleTypeRestriction {
                edge: 1,
                lane: 1,
                types: vec![1, 3],
            },
        );
        assert!(ok.ok, "{ok:?}");
        assert_eq!(ok.message, "设置车道限行类型成功");
        assert_eq!(
            lane_overlay(&sim.view_frame(0), 1, 1).banned_types,
            Some(vec![1, 3])
        );

        let bad = execute(
            &mut sim,
            &RuntimeOp::SetLaneVehicleTypeRestriction {
                edge: 99,
                lane: 1,
                types: vec![1],
            },
        );
        assert!(!bad.ok);
        assert_eq!(bad.message, "设置车道限行类型失败：路段99不存在");
    }

    #[test]
    fn lane_family_and_label_are_stable() {
        let speed = RuntimeOp::SetLaneSpeedLimit {
            edge: 1,
            lane: 2,
            limit: 10.0,
        };
        assert_eq!(speed.family(), "车道");
        assert!(speed.label().contains("路段1") && speed.label().contains("车道2"));
        let closed = RuntimeOp::SetLaneOpen {
            edge: 1,
            lane: 2,
            open: false,
        };
        assert!(closed.label().starts_with("关闭车道"));
        let restrict = RuntimeOp::SetLaneVehicleTypeRestriction {
            edge: 1,
            lane: 2,
            types: vec![2],
        };
        assert!(restrict.label().contains("[2]"));
    }

    fn sim() -> Simulator {
        Simulator::new(signal_net(), 0.1)
    }

    fn signal_phase(view: &liikesim_rs::sim::view::FrameView, node_id: i32) -> i32 {
        view.signals
            .iter()
            .find(|n| n.node_id == node_id)
            .expect("节点在帧里")
            .phase
    }
    #[test]
    fn set_phase_success_changes_phase_and_reports_protocol_text() {
        let mut sim = sim();
        assert_eq!(signal_phase(&sim.view_frame(0), 1), 1, "前置：初始相位 1");
        let outcome = execute(
            &mut sim,
            &RuntimeOp::SetPhase {
                node_id: 1,
                phase_no: 2,
            },
        );
        assert!(outcome.ok, "{outcome:?}");
        assert_eq!(outcome.message, "设置信号灯相位成功");
        assert_eq!(signal_phase(&sim.view_frame(0), 1), 2, "同 seq 投影即见新相位");
    }

    #[test]
    fn set_phase_unknown_intersection_reports_verbatim_no_colon() {
        let mut sim = sim();
        let outcome = execute(
            &mut sim,
            &RuntimeOp::SetPhase {
                node_id: 99,
                phase_no: 1,
            },
        );
        assert!(!outcome.ok);
        assert_eq!(outcome.message, "设置信号灯相位失败：交叉口99不存在");
    }

    #[test]
    fn set_phase_state_success_and_invalid_state_fail() {
        let mut sim = sim();
        let ok = execute(
            &mut sim,
            &RuntimeOp::SetPhaseState {
                node_id: 1,
                phase_no: 1,
                state: "RRR".to_string(),
            },
        );
        assert!(ok.ok, "{ok:?}");
        assert_eq!(ok.message, "设置信号灯相位状态成功");

        let bad = execute(
            &mut sim,
            &RuntimeOp::SetPhaseState {
                node_id: 1,
                phase_no: 1,
                state: "RR".to_string(),
            },
        );
        assert!(!bad.ok);
        assert_eq!(bad.message, "设置信号灯相位状态失败：相位状态长度不匹配");

        let missing = execute(
            &mut sim,
            &RuntimeOp::SetPhaseState {
                node_id: 99,
                phase_no: 1,
                state: "GGG".to_string(),
            },
        );
        assert!(!missing.ok);
        assert_eq!(missing.message, "设置信号灯相位状态失败：交叉口:99不存在");
    }

    #[test]
    fn set_phase_duration_success_and_non_positive_fail() {
        let mut sim = sim();
        let ok = execute(
            &mut sim,
            &RuntimeOp::SetPhaseDuration {
                node_id: 1,
                phase_no: 1,
                duration: 30,
            },
        );
        assert!(ok.ok, "{ok:?}");
        assert_eq!(ok.message, "设置信号灯相位持续时间成功");
        let phases = &sim.view_frame(0).signals;
        let node = phases.iter().find(|n| n.node_id == 1).expect("节点 1");
        assert_eq!(node.phase_duration, 30, "当前相位时长已改为 30");
        assert_eq!(node.cycle_time, 50, "周期 = 30 + 20");

        let bad = execute(
            &mut sim,
            &RuntimeOp::SetPhaseDuration {
                node_id: 1,
                phase_no: 1,
                duration: 0,
            },
        );
        assert!(!bad.ok);
        assert_eq!(
            bad.message,
            "设置信号灯相位持续时间失败：相位时间duration应该为正值"
        );
    }

    #[test]
    fn family_and_label_are_stable() {
        let op = RuntimeOp::SetPhase {
            node_id: 1,
            phase_no: 2,
        };
        assert_eq!(op.family(), "信号");
        assert!(op.label().contains("节点1") && op.label().contains("相位2"));
        let state = RuntimeOp::SetPhaseState {
            node_id: 1,
            phase_no: 2,
            state: "GGG".to_string(),
        };
        assert!(state.label().contains("GGG"));
        let dur = RuntimeOp::SetPhaseDuration {
            node_id: 1,
            phase_no: 2,
            duration: 15,
        };
        assert!(dur.label().contains("15s"));
    }

    #[test]
    fn outcome_derives_ok_from_success_suffix() {
        assert!(outcome_from_protocol("设置信号灯相位成功".to_string()).ok);
        assert!(!outcome_from_protocol("设置信号灯相位失败：x".to_string()).ok);
        assert!(!outcome_from_protocol("请求失败：未实现".to_string()).ok);
    }

    fn rsu_sim(acceleration: bool) -> Simulator {
        Simulator::new(rsu_net(acceleration), 0.1)
    }

    #[test]
    fn rsu_success_commits_target_and_reflects_frame_state() {
        let mut sim = rsu_sim(true);
        let ok = execute(
            &mut sim,
            &RuntimeOp::SetRsuSpeedLimit {
                rsu_id: "RSU_1".to_string(),
                kmh: 60.0,
            },
        );
        assert!(ok.ok, "{ok:?}");
        assert_eq!(ok.message, "设置RSU目标限速成功");
        let rsu = sim.view_frame(0).rsu.expect("RSU 状态");
        assert!(rsu.has_target);
        assert_eq!(rsu.target_kmh, 60.0);
        assert!(!rsu.has_broadcast, "提交只记目标，不立即广播");

        // 0 km/h 也是合法目标。
        let zero = execute(
            &mut sim,
            &RuntimeOp::SetRsuSpeedLimit {
                rsu_id: "RSU_1".to_string(),
                kmh: 0.0,
            },
        );
        assert!(zero.ok, "{zero:?}");
        let rsu = sim.view_frame(0).rsu.expect("RSU 状态");
        assert!(rsu.has_target);
        assert_eq!(rsu.target_kmh, 0.0);
    }

    #[test]
    fn rsu_error_strings_and_validation_order_follow_legacy_api() {
        let mut sim = rsu_sim(true);
        let inactive = execute(
            &mut sim,
            &RuntimeOp::SetRsuSpeedLimit {
                rsu_id: "RSU_9".to_string(),
                kmh: 30.0,
            },
        );
        assert!(!inactive.ok);
        assert_eq!(
            inactive.message,
            "设置RSU目标限速失败：RSU does not exist or is inactive: RSU_9"
        );

        for bad in [-1.0, f64::NAN, f64::INFINITY] {
            let out = execute(
                &mut sim,
                &RuntimeOp::SetRsuSpeedLimit {
                    rsu_id: "RSU_9".to_string(),
                    kmh: bad,
                },
            );
            assert!(!out.ok);
            assert_eq!(
                out.message,
                "设置RSU目标限速失败：speedLimitKmh must be finite and non-negative",
                "kmh={bad} 先于 RSU 存在性校验（与 legacy_api 同序）"
            );
        }

        let mut no_zone = rsu_sim(false);
        let out = execute(
            &mut no_zone,
            &RuntimeOp::SetRsuSpeedLimit {
                rsu_id: "RSU_1".to_string(),
                kmh: 30.0,
            },
        );
        assert!(!out.ok);
        assert_eq!(
            out.message,
            "设置RSU目标限速失败：RSU has no VSL control zone: RSU_1"
        );

        let mut disabled_net = rsu_net(true);
        if let Some(rsu) = disabled_net.rsu.as_mut() {
            rsu.enabled = false;
        }
        let mut disabled = Simulator::new(disabled_net, 0.1);
        let out = execute(
            &mut disabled,
            &RuntimeOp::SetRsuSpeedLimit {
                rsu_id: "RSU_1".to_string(),
                kmh: 30.0,
            },
        );
        assert!(!out.ok);
        assert_eq!(
            out.message,
            "设置RSU目标限速失败：RSU does not exist or is inactive: RSU_1",
            "enabled=false 视为不活跃"
        );
    }

    #[test]
    fn rsu_family_and_label_are_stable() {
        let op = RuntimeOp::SetRsuSpeedLimit {
            rsu_id: "RSU_1".to_string(),
            kmh: 45.0,
        };
        assert_eq!(op.family(), "RSU");
        assert!(op.label().contains("RSU_1") && op.label().contains("45"));
    }

    #[test]
    fn add_obstacle_rock_appends_blocks_in_order_with_shared_id() {
        let mut sim = Simulator::new(Network::default(), 0.1);
        let ok = execute(
            &mut sim,
            &RuntimeOp::AddObstacle {
                kind: "落石".to_string(),
                size: 5.0,
                x: 100.0,
                y: 200.0,
            },
        );
        assert!(ok.ok, "{ok:?}");
        assert_eq!(ok.message, "添加障碍物成功");
        let first = sim.view_frame(0).obstacles;
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].id, "Rock_0");
        assert_eq!(first[0].obstacle_type, "落石");
        assert_eq!(first[0].center, [100.0, 200.0]);
        assert!(!first[0].points.is_empty(), "落石轮廓顶点非空");

        let second = execute(
            &mut sim,
            &RuntimeOp::AddObstacle {
                kind: "落石".to_string(),
                size: 3.0,
                x: 10.0,
                y: 20.0,
            },
        );
        assert!(second.ok);
        let view = sim.view_frame(0).obstacles;
        assert_eq!(view.len(), 2, "追加而不覆盖");
        assert_eq!(view[0].center, [100.0, 200.0], "保持追加顺序");
        assert_eq!(view[1].center, [10.0, 20.0]);
        assert_eq!(view[0].id, view[1].id, "同 id 多块并存，不以 id 去重");
    }

    #[test]
    fn add_obstacle_failures_keep_table_and_report_protocol_text() {
        let mut sim = Simulator::new(Network::default(), 0.1);
        let collapse = execute(
            &mut sim,
            &RuntimeOp::AddObstacle {
                kind: "塌方".to_string(),
                size: 5.0,
                x: 0.0,
                y: 0.0,
            },
        );
        assert!(!collapse.ok);
        assert_eq!(collapse.message, "添加障碍物失败：塌方事件尚未实现");

        let unknown = execute(
            &mut sim,
            &RuntimeOp::AddObstacle {
                kind: "巨石".to_string(),
                size: 5.0,
                x: 0.0,
                y: 0.0,
            },
        );
        assert!(!unknown.ok);
        assert_eq!(unknown.message, "添加障碍物失败：未知的障碍物类型: 巨石");

        let nan = execute(
            &mut sim,
            &RuntimeOp::AddObstacle {
                kind: "落石".to_string(),
                size: f64::NAN,
                x: 0.0,
                y: 0.0,
            },
        );
        assert!(!nan.ok, "NaN 经 JSON 序列化为 null → 主库拒为参数错误");
        assert_eq!(nan.message, "请求失败：size不是数字类型");
        assert!(sim.view_frame(0).obstacles.is_empty(), "失败不落表");
    }

    #[test]
    fn obstacle_family_and_label_are_stable() {
        let op = RuntimeOp::AddObstacle {
            kind: "落石".to_string(),
            size: 5.0,
            x: 1.5,
            y: 2.5,
        };
        assert_eq!(op.family(), "障碍物");
        assert!(op.label().contains("落石") && op.label().contains("(1.5, 2.5)"));
    }

    fn people_sim() -> Simulator {
        Simulator::new(Network::default(), 0.1)
    }

    #[test]
    fn people_add_move_remove_are_pending_until_next_step() {
        let mut sim = people_sim();
        let add = execute(
            &mut sim,
            &RuntimeOp::AddPerson {
                id: 7,
                x: 10.0,
                y: 20.0,
            },
        );
        assert!(add.ok, "{add:?}");
        assert_eq!(add.message, "添加行人成功");
        assert!(sim.view_frame(0).people.is_empty(), "入队待落地：同帧不可见");
        // 未落地时移动/移除失败（查已落地表）。
        let early_move = execute(
            &mut sim,
            &RuntimeOp::MovePerson {
                id: 7,
                x: 30.0,
                y: 40.0,
                angle: 0.0,
            },
        );
        assert!(!early_move.ok);
        assert_eq!(early_move.message, "移动行人失败：行人 7 不在路网中");

        sim.step();
        let view = sim.view_frame(1);
        let person = view.people.iter().find(|p| p.id == 7).expect("行人已落地");
        assert_eq!((person.x, person.y), (10.0, 20.0));

        let mv = execute(
            &mut sim,
            &RuntimeOp::MovePerson {
                id: 7,
                x: 30.0,
                y: 40.0,
                angle: 90.0,
            },
        );
        assert!(mv.ok, "{mv:?}");
        assert_eq!(mv.message, "移动行人成功");
        let before_step = sim.view_frame(1).people[0].clone();
        assert_eq!((before_step.x, before_step.y), (10.0, 20.0), "移动也待下一步落地");
        sim.step();
        let moved = sim
            .view_frame(2)
            .people
            .into_iter()
            .find(|p| p.id == 7)
            .expect("移动后仍在");
        assert_eq!((moved.x, moved.y), (30.0, 40.0));
        assert!(moved.vx.abs() < 1e-6 && moved.vy > 0.0, "angle=90 度 ⇒ 速度朝 +y：{moved:?}");

        let rm = execute(&mut sim, &RuntimeOp::RemovePerson { id: 7 });
        assert!(rm.ok, "{rm:?}");
        assert_eq!(rm.message, "移除行人成功");
        assert_eq!(sim.view_frame(2).people.len(), 1, "移除待下一步落地");
        sim.step();
        assert!(sim.view_frame(3).people.is_empty(), "下一步后移除");
    }

    #[test]
    fn people_failure_strings_match_main_library() {
        let mut sim = people_sim();
        let mv = execute(
            &mut sim,
            &RuntimeOp::MovePerson {
                id: 99,
                x: 0.0,
                y: 0.0,
                angle: 0.0,
            },
        );
        assert!(!mv.ok);
        assert_eq!(mv.message, "移动行人失败：行人 99 不在路网中");

        let rm = execute(&mut sim, &RuntimeOp::RemovePerson { id: 99 });
        assert!(!rm.ok);
        assert_eq!(rm.message, "移除行人失败：行人 99 不在路网中，无法移除");

        // 落地后重复添加 → 族内「已存在」。
        let add = RuntimeOp::AddPerson {
            id: 5,
            x: 1.0,
            y: 2.0,
        };
        assert!(execute(&mut sim, &add).ok);
        sim.step();
        let dup = execute(&mut sim, &add);
        assert!(!dup.ok);
        assert_eq!(
            dup.message,
            "添加行人失败：行人 5 已存在，无法重复生成"
        );
    }

    #[test]
    fn people_family_and_label_are_stable() {
        let add = RuntimeOp::AddPerson {
            id: 1,
            x: 0.0,
            y: 0.0,
        };
        assert_eq!(add.family(), "行人");
        assert!(add.label().contains("id1"));
        let mv = RuntimeOp::MovePerson {
            id: 2,
            x: 1.0,
            y: 2.0,
            angle: 0.5,
        };
        assert!(mv.label().contains("id2") && mv.label().contains("角度0.5"));
        let rm = RuntimeOp::RemovePerson { id: 3 };
        assert!(rm.label().contains("id3"));
    }
}