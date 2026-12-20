//! 非机动车（NMV）运行时：GUI 输入表驱动的生成计划、推进与查询（T-908D）。
//!
//! 原版绑定链（`SimulationScene.java:73-79`）：
//! `RootLayout.allNMVInputs` 非空 → `NonMotorizedVehService.initData()` →
//! `SceneManager.generateSpawnSchedule()` → `bindRuntime(...)`；空表**不绑定**。
//! 本模块对齐其中的输入表语义与调度公式，物理/避让模型按确定性简化（直线单车道路段
//! 以 5.4 m/s 匀速推进，到达终点移除），用于 GUI 路网输入表的可视化与查询。
//!
//! socket 面保持现状：`nmv_api` 的 5 条命令仍走「尚未绑定」退化契约（known-differences #38），
//! 不随 GUI 绑定改变；本运行时只由 GUI worker 消费。

use std::collections::BTreeMap;

use crate::network::Network;

/// 非机动车输入（XML `<nonMotorizedVehInput>` 六属性）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NmvInput {
    /// 开始时刻（秒）。
    pub start_time: i32,
    /// 结束时刻（秒）。
    pub end_time: i32,
    /// 路段号（`roadNo`，不是车道号）。
    pub road_no: i32,
    /// 编号（`fino`）。
    pub fino: i32,
    /// 名称（`fiName`）。
    pub fi_name: String,
    /// 流量/生成数量（`volume`）。
    pub volume: i32,
}

/// 一个 NMV 个体。
#[derive(Debug, Clone, PartialEq)]
pub struct NmvAgent {
    /// 个体 id（整数，字符串化后与查询 id 比较）。
    pub id: i32,
    /// 非机动车类型（1=Young / 2=Middle / 3=Old，简化后自动生成固定 1）。
    pub non_motor_type_id: i32,
    /// 当前 x。
    pub x: f64,
    /// 当前 y。
    pub y: f64,
    /// 朝向角（度）。
    pub angle: f64,
    /// 速度（m/s）。
    pub speed: f64,
    /// 是否外部控制（`addNonMotorXY` 加入的个体，不随路径推进）。
    pub external_controlled: bool,
}

/// 单条查询结果（`getSingleNonMotorInfo` 的四属性白名单）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NmvInfo {
    /// `xCoordinate`（保留 4 位）。
    pub x: f64,
    /// `yCoordinate`（保留 4 位）。
    pub y: f64,
    /// `zCoordinate` 恒 0。
    pub z: f64,
    /// `angle`（保留 4 位）。
    pub angle: f64,
}

#[derive(Debug, Clone)]
struct Flow {
    fino: i32,
    schedule: Vec<f64>,
    spawn_index: usize,
    sx: f64,
    sy: f64,
    dx: f64,
    dy: f64,
    length: f64,
}

/// 绑定后的 NMV 运行时（`None` 表示未绑定）。
#[derive(Debug, Clone)]
pub struct NmvRuntime {
    flows: Vec<Flow>,
    agents: BTreeMap<i32, NmvAgent>,
    /// 自动生成个体 → `(起点x, 起点y, 方向x, 方向y, 路段长)`。
    routes: BTreeMap<i32, (f64, f64, f64, f64, f64)>,
    /// 自动生成个体的下一个候选 id（原版 `NonVec.nextId` 从 1 起）。
    next_id: i32,
    sim_time: f64,
}

impl NmvRuntime {
    /// 尝试绑定：输入表为空 ⇒ `None`（原版空表不绑定）。
    ///
    /// 每条输入生成一份 `RouteFlowConfig` 等价物；路段不存在或缺少两点几何的输入
    /// 仍计入绑定（输入表非空），但不会生成个体（稳健降级，不 panic）。
    pub fn bind(inputs: &[NmvInput], network: &Network) -> Option<Self> {
        if inputs.is_empty() {
            return None;
        }
        let flows = inputs
            .iter()
            .filter_map(|input| {
                let road = network.roads.get(&input.road_no)?;
                if road.points.len() < 2 {
                    return None;
                }
                let (sx, sy) = road.points[road.points.len() - 2];
                let (ex, ey) = road.points[road.points.len() - 1];
                let length = ((ex - sx).powi(2) + (ey - sy).powi(2)).sqrt();
                if !(length.is_finite() && length > 0.0) {
                    return None;
                }
                Some(Flow {
                    fino: input.fino,
                    schedule: rebuild_schedule(input.start_time, input.end_time, input.volume),
                    spawn_index: 0,
                    sx,
                    sy,
                    dx: (ex - sx) / length,
                    dy: (ey - sy) / length,
                    length,
                })
            })
            .collect();
        Some(Self {
            flows,
            agents: BTreeMap::new(),
            routes: BTreeMap::new(),
            next_id: 1,
            sim_time: 0.0,
        })
    }

    /// 当前仿真时间（秒）。
    pub fn sim_time(&self) -> f64 {
        self.sim_time
    }

    /// 当前在网个体数。
    pub fn agent_count(&self) -> usize {
        self.agents.len()
    }

    /// 全部在网个体（按 id 升序）。
    pub fn agents(&self) -> impl Iterator<Item = &NmvAgent> {
        self.agents.values()
    }

    /// 全部在网个体 id（按 id 升序）。
    pub fn id_list(&self) -> Vec<i32> {
        self.agents.keys().copied().collect()
    }

    /// 每条输入的生成时刻表（`(fino, schedule)`；仅含成功解析出路段几何的输入）。
    pub fn schedules(&self) -> Vec<(i32, Vec<f64>)> {
        self.flows
            .iter()
            .map(|flow| (flow.fino, flow.schedule.clone()))
            .collect()
    }

    /// 推进 `dt` 秒：先移动已有自动个体（到达终点移除），再生成所有 `<= sim_time`
    /// 的到期个体（与原版 `SceneManager.update` 次序一致）。
    pub fn update(&mut self, dt: f64) {
        if !(dt.is_finite() && dt > 0.0) {
            return;
        }
        self.sim_time += dt;
        let mut finished = Vec::new();
        for (id, agent) in self.agents.iter_mut() {
            if agent.external_controlled {
                continue;
            }
            if let Some(&(sx, sy, dx, dy, length)) = self.routes.get(id) {
                agent.x += dx * agent.speed * dt;
                agent.y += dy * agent.speed * dt;
                let traveled = (agent.x - sx) * dx + (agent.y - sy) * dy;
                if traveled >= length {
                    finished.push(*id);
                }
            }
        }
        for id in finished {
            self.agents.remove(&id);
            self.routes.remove(&id);
        }
        self.spawn_due();
    }

    fn spawn_due(&mut self) {
        let now = self.sim_time;
        let mut due: Vec<(f64, f64, f64, f64, f64)> = Vec::new();
        for flow in &mut self.flows {
            while flow.spawn_index < flow.schedule.len()
                && now >= flow.schedule[flow.spawn_index]
            {
                flow.spawn_index += 1;
                due.push((flow.sx, flow.sy, flow.dx, flow.dy, flow.length));
            }
        }
        for (sx, sy, dx, dy, length) in due {
            let id = self.alloc_id();
            self.routes.insert(id, (sx, sy, dx, dy, length));
            self.agents.insert(
                id,
                NmvAgent {
                    id,
                    non_motor_type_id: 1,
                    x: sx,
                    y: sy,
                    angle: dy.atan2(dx).to_degrees(),
                    speed: 5.4,
                    external_controlled: false,
                },
            );
        }
    }

    fn alloc_id(&mut self) -> i32 {
        while self.agents.contains_key(&self.next_id) {
            self.next_id = self.next_id.saturating_add(1);
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// 外部添加（`addNonMotorXY`）：id 已存在时报错，原版串一致。
    pub fn add_external(
        &mut self,
        id: i32,
        non_motor_type_id: i32,
        x: f64,
        y: f64,
        angle: f64,
    ) -> Result<(), String> {
        if self.agents.contains_key(&id) {
            return Err(format!("非机动车 {id} 已存在，无法重复生成"));
        }
        self.agents.insert(
            id,
            NmvAgent {
                id,
                non_motor_type_id,
                x,
                y,
                angle,
                speed: 5.4,
                external_controlled: true,
            },
        );
        if id >= self.next_id {
            self.next_id = id.saturating_add(1);
        }
        Ok(())
    }

    /// 外部移动（`moveSingleNonMotor`）：id 不存在报错。
    pub fn move_external(&mut self, id: i32, x: f64, y: f64, angle: f64) -> Result<(), String> {
        let Some(agent) = self.agents.get_mut(&id) else {
            return Err(format!("非机动车 {id} 不在路网中"));
        };
        agent.x = x;
        agent.y = y;
        agent.angle = angle;
        Ok(())
    }

    /// 移除个体（`removeNonMotor`）：id 不存在报错。
    pub fn remove(&mut self, id: i32) -> Result<(), String> {
        if self.agents.remove(&id).is_none() {
            return Err(format!("非机动车 {id} 不在路网中，无法移除"));
        }
        Ok(())
    }

    /// 查询单一个体四属性白名单（`getSingleNonMotorInfo`）。
    pub fn get_info(&self, id: i32, attributes: &[String]) -> Result<NmvInfo, String> {
        let Some(agent) = self.agents.get(&id) else {
            return Err(format!("非机动车 {id} 不在路网中"));
        };
        let mut info = NmvInfo {
            x: round4(agent.x),
            y: round4(agent.y),
            z: 0.0,
            angle: round4(agent.angle),
        };
        for attr in attributes {
            match attr.as_str() {
                "xCoordinate" => info.x = round4(agent.x),
                "yCoordinate" => info.y = round4(agent.y),
                "zCoordinate" => info.z = 0.0,
                "angle" => info.angle = round4(agent.angle),
                other => return Err(format!("未知非机动车参数请求: {other}")),
            }
        }
        Ok(info)
    }

    /// 重置：清空个体、重建生成计划与时钟（与 `SceneManager.resetSimulation` 同构）。
    pub fn reset(&mut self, inputs: &[NmvInput], network: &Network) {
        if let Some(fresh) = Self::bind(inputs, network) {
            *self = fresh;
        }
    }
}

fn round4(value: f64) -> f64 {
    (value * 10000.0).round() / 10000.0
}

/// 原版 `RouteFlowConfig.rebuildSchedule` 的逐行复刻。
fn rebuild_schedule(start_time: i32, end_time: i32, vehicle_count: i32) -> Vec<f64> {
    if vehicle_count <= 0 {
        return Vec::new();
    }
    let total_time = (end_time - start_time).max(0) as f64;
    if vehicle_count == 1 || total_time <= 0.0 {
        return vec![start_time as f64];
    }
    (0..vehicle_count)
        .map(|i| start_time as f64 + total_time / vehicle_count as f64 * i as f64)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::{parse_network_text, Road};

    fn net_with_nmv(inputs: Vec<NmvInput>) -> Network {
        let road = Road {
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
        };
        let mut net = Network::default();
        net.roads.insert(1, road);
        net.nmv_inputs = inputs;
        net
    }

    fn input(volume: i32, start: i32, end: i32) -> NmvInput {
        NmvInput {
            start_time: start,
            end_time: end,
            road_no: 1,
            fino: 1,
            fi_name: "非机动车输入1".into(),
            volume,
        }
    }

    #[test]
    fn empty_inputs_do_not_bind() {
        let net = net_with_nmv(Vec::new());
        assert!(NmvRuntime::bind(&[], &net).is_none());
    }

    #[test]
    fn schedule_matches_original_formula_and_edge_cases() {
        let net = net_with_nmv(Vec::new());
        let rt = NmvRuntime::bind(&[input(4, 0, 8)], &net).unwrap();
        assert_eq!(rt.schedules(), vec![(1, vec![0.0, 2.0, 4.0, 6.0])]);
        let rt = NmvRuntime::bind(&[input(1, 5, 9)], &net).unwrap();
        assert_eq!(rt.schedules(), vec![(1, vec![5.0])]);
        let rt = NmvRuntime::bind(&[input(0, 0, 8)], &net).unwrap();
        assert_eq!(rt.schedules(), vec![(1, Vec::new())]);
        let rt = NmvRuntime::bind(&[input(3, 8, 8)], &net).unwrap();
        assert_eq!(rt.schedules(), vec![(1, vec![8.0])]);
        let rt = NmvRuntime::bind(&[input(-5, 0, 8)], &net).unwrap();
        assert_eq!(rt.schedules(), vec![(1, Vec::new())]);
    }

    #[test]
    fn update_spawns_by_schedule_moves_and_is_deterministic() {
        let net = net_with_nmv(Vec::new());
        let mut a = NmvRuntime::bind(&[input(4, 0, 8)], &net).unwrap();
        let mut b = NmvRuntime::bind(&[input(4, 0, 8)], &net).unwrap();
        a.update(1.0);
        b.update(1.0);
        assert_eq!(a.id_list(), vec![1]);
        let first = a.agents().next().unwrap();
        assert!((first.x - 0.0).abs() < 1e-9, "生成当步尚未移动");
        assert_eq!(a.id_list(), b.id_list());
        for _ in 0..20 {
            a.update(0.1);
            b.update(0.1);
        }
        assert_eq!(a.id_list(), vec![1, 2]);
        let xs: Vec<f64> = a.agents().map(|x| x.x).collect();
        assert!((xs[0] - 10.8).abs() < 1e-9, "agent1: 20×0.54 m");
        assert!((xs[1] - 5.4).abs() < 1e-9, "agent2: 10×0.54 m");
        assert_eq!(
            a.agents()
                .map(|x| (x.id, x.x, x.y, x.angle))
                .collect::<Vec<_>>(),
            b.agents()
                .map(|x| (x.id, x.x, x.y, x.angle))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn external_add_move_query_remove_and_errors() {
        let net = net_with_nmv(Vec::new());
        let mut rt = NmvRuntime::bind(&[input(1, 0, 0)], &net).unwrap();
        rt.add_external(7, 2, 12.34567, -1.23456, 45.0).unwrap();
        assert_eq!(rt.id_list(), vec![7]);
        assert!(rt.add_external(7, 1, 0.0, 0.0, 0.0).unwrap_err().contains("已存在"));
        let attrs = vec![
            "xCoordinate".to_string(),
            "yCoordinate".to_string(),
            "zCoordinate".to_string(),
            "angle".to_string(),
        ];
        let info = rt.get_info(7, &attrs).unwrap();
        assert_eq!(info, NmvInfo { x: 12.3457, y: -1.2346, z: 0.0, angle: 45.0 });
        let err = rt.get_info(7, &["bad".into()]).unwrap_err();
        assert_eq!(err, "未知非机动车参数请求: bad");
        assert_eq!(rt.get_info(99, &attrs).unwrap_err(), "非机动车 99 不在路网中");
        rt.move_external(7, 1.0, 2.0, 90.0).unwrap();
        assert_eq!(rt.get_info(7, &attrs).unwrap().y, 2.0);
        assert_eq!(rt.move_external(99, 0.0, 0.0, 0.0).unwrap_err(), "非机动车 99 不在路网中");
        rt.remove(7).unwrap();
        assert_eq!(
            rt.remove(7).unwrap_err(),
            "非机动车 7 不在路网中，无法移除"
        );
        assert!(rt.id_list().is_empty());
    }

    #[test]
    fn xml_parser_reads_nmv_inputs_section() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><root><routes><route roadNo="1" capacity="0" name="" desp="d" laneNum="1" length="100.0" width="3.5" roadLevel="1" geom="[0,0,0;100,0,0]"/></routes><nonMotorizedVehicles><nonMotorizedVehInput startTime="10" endTime="20" roadNo="1" fino="2" fiName="输入2" volume="3"/></nonMotorizedVehicles></root>"#;
        let net = parse_network_text(xml).unwrap();
        assert_eq!(
            net.nmv_inputs,
            vec![NmvInput {
                start_time: 10,
                end_time: 20,
                road_no: 1,
                fino: 2,
                fi_name: "输入2".into(),
                volume: 3
            }]
        );
        assert!(NmvRuntime::bind(&net.nmv_inputs, &net).is_some());
    }
}