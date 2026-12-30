//! 非机动车（NMV）运行时：复刻原版 `nmvsim` 的生成计划、跨路段路径、多类型个体与
//! Social Force 跟驰/避让/墙力模型。
//!
//! 绑定链与 `SceneManager` 对应：`RootLayout.allNMVInputs` 非空 → `NmvRuntime::bind`；
//! 空表返回 `None`（原版 `NonMotorRuntimeRegistry` 未绑定）。更新顺序逐项对齐
//! `SceneManager.update`：先落地外部命令队列（remove → add → move），再加仿真时钟、
//! 更新在网个体、最后生成本步到期个体。
//!
//! 原版随机性（`Math.random`）与接触衰减墙钟在本仓收敛为固定种子 SplitMix64 与仿真时钟
//! 毫秒，保持可复现；其余公式/参数/错误串按反编译源逐项移植。

use crate::network::Network;
use crate::nmv_path::{
    self, AgentPath, Neighbor, NmvRoadNetwork, PersonType, PhysicsState, Vec2, DEFAULT_CURVE_RADIUS,
};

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
    /// 非机动车类型（1=Young / 2=Middle / 3=Old）。
    pub non_motor_type_id: i32,
    /// 当前 x。
    pub x: f64,
    /// 当前 y。
    pub y: f64,
    /// 朝向角（度，取速度方向 `atan2`；速度为零为 0）。
    pub angle: f64,
    /// 速度（m/s）。
    pub speed: f64,
    /// 是否外部控制（`addNonMotorXY` 加入的个体，不随路径推进）。
    pub external_controlled: bool,
    pub(crate) physics: PhysicsState,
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

/// 四属性的「名字 ↔ 取值」单一声明（白名单校验与协议层投影共用）。
///
/// 此前运行时按 `match` 校验四属性、协议层 `render_info` 又各写一份 `match`
/// （未知键 `_ => continue` 静默丢键）：新增/改名一个属性时校验放过、响应少一列，
/// 仍是成功串。现在两处都只读这张表，表外的键在运行时就被拒绝。
pub const NMV_INFO_ATTRS: [(&str, fn(&NmvInfo) -> f64); 4] = [
    ("xCoordinate", |info| info.x),
    ("yCoordinate", |info| info.y),
    ("zCoordinate", |info| info.z),
    ("angle", |info| info.angle),
];

impl NmvInfo {
    /// 按属性名投影（未知属性返回 `None`，由调用方决定报错）。
    pub fn project(&self, name: &str) -> Option<f64> {
        NMV_INFO_ATTRS
            .iter()
            .find(|(attr, _)| *attr == name)
            .map(|(_, project)| project(self))
    }
}

#[derive(Debug, Clone)]
struct Flow {
    fino: i32,
    schedule: Vec<f64>,
    spawn_index: usize,
}

#[derive(Debug, Clone)]
struct Entry {
    agent: NmvAgent,
    path: AgentPath,
}

#[derive(Debug, Clone, Copy)]
struct PendingAdd {
    id: i32,
    type_id: i32,
    x: f64,
    y: f64,
    angle: f64,
}

const DEFAULT_SEED: u64 = 0x4E4D_565F_3230_3236;

/// 绑定后的 NMV 运行时（`None` 表示未绑定）。
#[derive(Debug, Clone)]
pub struct NmvRuntime {
    flows: Vec<Flow>,
    entries: Vec<Entry>,
    road_network: NmvRoadNetwork,
    next_id: i32,
    sim_time: f64,
    rng_state: u64,
}

impl NmvRuntime {
    /// 尝试绑定：输入表为空 ⇒ `None`（原版空表不绑定）。
    pub fn bind(inputs: &[NmvInput], network: &Network) -> Option<Self> {
        Self::bind_with_seed(inputs, network, DEFAULT_SEED)
    }

    pub(crate) fn bind_with_seed(
        inputs: &[NmvInput],
        network: &Network,
        seed: u64,
    ) -> Option<Self> {
        if inputs.is_empty() {
            return None;
        }
        let flows = inputs
            .iter()
            .map(|input| Flow {
                fino: input.fino,
                schedule: rebuild_schedule(input.start_time, input.end_time, input.volume),
                spawn_index: 0,
            })
            .collect();
        Some(Self {
            flows,
            entries: Vec::new(),
            road_network: NmvRoadNetwork::build(inputs, network),
            next_id: 1,
            sim_time: 0.0,
            rng_state: seed,
        })
    }

    /// 当前仿真时间（秒）。
    pub fn sim_time(&self) -> f64 {
        self.sim_time
    }

    /// 当前在网个体数。
    pub fn agent_count(&self) -> usize {
        self.entries.len()
    }

    /// 全部在网个体（原版 `agents` 列表的插入顺序）。
    pub fn agents(&self) -> impl Iterator<Item = &NmvAgent> {
        self.entries.iter().map(|entry| &entry.agent)
    }

    /// 全部在网个体 id（原版 `agents` 列表的插入顺序，与 `getNonMotorIdList` 一致）。
    pub fn id_list(&self) -> Vec<i32> {
        self.entries.iter().map(|entry| entry.agent.id).collect()
    }

    /// 每条输入的生成时刻表（`(fino, schedule)`）。
    pub fn schedules(&self) -> Vec<(i32, Vec<f64>)> {
        self.flows
            .iter()
            .map(|flow| (flow.fino, flow.schedule.clone()))
            .collect()
    }

    /// 推进 `dt` 秒：更新在网个体 → 生成到期个体（`SceneManager.update` 同序）。
    pub fn update(&mut self, dt: f64) {
        if !dt.is_finite() {
            return;
        }
        self.sim_time += dt;
        self.update_agents(dt);
        self.spawn_due();
    }

    fn apply_add(&mut self, add: PendingAdd) {
        let kind = PersonType::from_type_id(add.type_id);
        let start = Vec2::new(add.x, add.y);
        let distance = self.road_network.network_length().max(20.0);
        let angle_rad = add.angle.to_radians();
        let target = start.add(Vec2::new(angle_rad.cos(), angle_rad.sin()).mul(distance));
        let mut physics = PhysicsState::new(kind, start, target);
        apply_pose(&mut physics, add.x, add.y, add.angle);
        let default_route = self.road_network.default_route().to_vec();
        let path = AgentPath {
            current_segment_index: default_route.len().saturating_sub(1),
            segment_ids: default_route,
            lateral_offset: 0.0,
            target_radius: DEFAULT_CURVE_RADIUS,
            final_target: target,
        };
        let mut agent = NmvAgent {
            id: add.id,
            non_motor_type_id: kind.type_id(),
            x: add.x,
            y: add.y,
            angle: 0.0,
            speed: 0.0,
            external_controlled: true,
            physics,
        };
        sync_public(&mut agent);
        if add.id >= self.next_id {
            self.next_id = add.id.saturating_add(1);
        }
        self.entries.push(Entry { agent, path });
    }

    fn update_agents(&mut self, dt: f64) {
        let now_ms = (self.sim_time * 1000.0) as i64;
        let mut to_remove = Vec::new();
        let count = self.entries.len();
        for index in 0..count {
            if self.entries[index].agent.external_controlled {
                continue;
            }
            let position = self.entries[index].agent.physics.position;
            nmv_path::advance_route_if_needed(
                &self.road_network,
                &mut self.entries[index].path,
                position,
            );
            let Some(segment) = self.entries[index].path.current_segment(&self.road_network).copied()
            else {
                to_remove.push(self.entries[index].agent.id);
                continue;
            };
            let route_target = nmv_path::route_target(&segment, &self.entries[index].path, position);
            let is_last = self.entries[index].path.is_last_segment();
            if is_last {
                let final_target = self.entries[index].path.final_target;
                self.entries[index].agent.physics.target = final_target;
            }
            self.entries[index].agent.physics.temporary_target = Some(route_target);
            if !has_reached_target(&self.entries[index].agent.physics) {
                nmv_path::update_direction(&mut self.entries[index].agent.physics);
                let neighbors: Vec<Neighbor> = self
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != index)
                    .map(|(_, entry)| entry.agent.physics.neighbor(entry.agent.id))
                    .collect();
                let force = nmv_path::calculate_force(
                    &mut self.entries[index].agent.physics,
                    &neighbors,
                    &segment,
                    now_ms,
                );
                nmv_path::step_velocity_and_position(
                    &mut self.entries[index].agent.physics,
                    force,
                    dt,
                );
                sync_public(&mut self.entries[index].agent);
            }
            let new_position = self.entries[index].agent.physics.position;
            if nmv_path::route_complete(&self.road_network, &self.entries[index].path, new_position)
            {
                to_remove.push(self.entries[index].agent.id);
            }
        }
        if !to_remove.is_empty() {
            self.entries.retain(|entry| !to_remove.contains(&entry.agent.id));
            for entry in &mut self.entries {
                for id in &to_remove {
                    entry.agent.physics.contact_start_times.remove(id);
                    if entry.agent.physics.front_influencer == Some(*id) {
                        entry.agent.physics.front_influencer = None;
                    }
                }
            }
        }
    }

    fn spawn_due(&mut self) {
        let flow_count = self.flows.len();
        for index in 0..flow_count {
            loop {
                let Some(&at) = self.flows[index].schedule.get(self.flows[index].spawn_index) else {
                    break;
                };
                if self.sim_time < at {
                    break;
                }
                self.flows[index].spawn_index += 1;
                let fino = self.flows[index].fino;
                self.spawn_agent(fino);
            }
        }
    }

    fn spawn_agent(&mut self, fino: i32) {
        let Some(segment_ids) = self.road_network.route(fino).map(|ids| ids.to_vec()) else {
            return;
        };
        if segment_ids.is_empty() {
            return;
        }
        let Some(first_segment) = self.road_network.segment(segment_ids[0]).copied() else {
            return;
        };
        let Some(final_segment) = self
            .road_network
            .segment(*segment_ids.last().unwrap_or(&segment_ids[0]))
            .copied()
        else {
            return;
        };
        let half_width = nmv_path::route_lateral_limit();
        let left = first_segment
            .start
            .sub(first_segment.normal.mul(half_width));
        let right = first_segment
            .start
            .add(first_segment.normal.mul(half_width));
        let t = 0.25 + self.next_random() * 0.5;
        let initial_position = left.add(right.sub(left).mul(t));
        let mut lateral_offset = initial_position
            .sub(first_segment.start)
            .dot(first_segment.normal);
        if lateral_offset > half_width {
            lateral_offset = half_width;
        }
        if lateral_offset < -half_width {
            lateral_offset = -half_width;
        }
        let final_target = final_segment
            .end
            .add(final_segment.normal.mul(lateral_offset));
        let random_value = self.next_random();
        let kind = if random_value < 0.5 {
            PersonType::Young
        } else if random_value < 0.8 {
            PersonType::Middle
        } else {
            PersonType::Old
        };
        let id = self.alloc_id();
        let mut physics = PhysicsState::new(kind, initial_position, final_target);
        physics.velocity = first_segment.direction.mul(5.4);
        let mut agent = NmvAgent {
            id,
            non_motor_type_id: kind.type_id(),
            x: initial_position.x,
            y: initial_position.y,
            angle: 0.0,
            speed: 0.0,
            external_controlled: false,
            physics,
        };
        sync_public(&mut agent);
        let path = AgentPath {
            segment_ids,
            current_segment_index: 0,
            lateral_offset,
            target_radius: DEFAULT_CURVE_RADIUS + lateral_offset,
            final_target,
        };
        self.entries.push(Entry { agent, path });
    }

    fn alloc_id(&mut self) -> i32 {
        while self.entries.iter().any(|entry| entry.agent.id == self.next_id) {
            self.next_id = self.next_id.saturating_add(1);
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    fn next_random(&mut self) -> f64 {
        self.rng_state = self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / ((1u64 << 53) as f64)
    }

    /// 外部添加（`addNonMotorXY`）：立即加入场景（原版 gateway 直调 `applyAddNonMotorXY`）。
    pub fn add_external(
        &mut self,
        id: i32,
        non_motor_type_id: i32,
        x: f64,
        y: f64,
        angle: f64,
    ) -> Result<(), String> {
        if self.entries.iter().any(|entry| entry.agent.id == id) {
            return Err(format!("非机动车 {id} 已存在，无法重复生成"));
        }
        self.apply_add(PendingAdd {
            id,
            type_id: non_motor_type_id,
            x,
            y,
            angle,
        });
        Ok(())
    }

    /// 外部移动（`moveSingleNonMotor`）：立即改姿态。
    pub fn move_external(&mut self, id: i32, x: f64, y: f64, angle: f64) -> Result<(), String> {
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.agent.id == id) else {
            return Err(format!("非机动车 {id} 不在路网中"));
        };
        apply_pose(&mut entry.agent.physics, x, y, angle);
        sync_public(&mut entry.agent);
        Ok(())
    }

    /// 移除个体（`removeNonMotor`）：立即移除。
    pub fn remove(&mut self, id: i32) -> Result<(), String> {
        let Some(index) = self.entries.iter().position(|entry| entry.agent.id == id) else {
            return Err(format!("非机动车 {id} 不在路网中，无法移除"));
        };
        self.entries.remove(index);
        Ok(())
    }

    /// 查询单一个体四属性白名单（`getSingleNonMotorInfo`）。
    pub fn get_info(&self, id: i32, attributes: &[String]) -> Result<NmvInfo, String> {
        let Some(entry) = self.entries.iter().find(|entry| entry.agent.id == id) else {
            return Err(format!("非机动车 {id} 不在路网中"));
        };
        let velocity = entry.agent.physics.velocity;
        let angle = if velocity.x == 0.0 && velocity.y == 0.0 {
            0.0
        } else {
            velocity.y.atan2(velocity.x).to_degrees()
        };
        let info = NmvInfo {
            x: round4(entry.agent.physics.position.x),
            y: round4(entry.agent.physics.position.y),
            z: 0.0,
            angle: round4(angle),
        };
        // 白名单与取值共用 `NMV_INFO_ATTRS`：表外的键在这里就报错（协议层不再各写一份 match）。
        for attr in attributes {
            if info.project(attr).is_none() {
                return Err(format!("未知非机动车参数请求: {attr}"));
            }
        }
        Ok(info)
    }

    /// 重置：清空个体、复位时钟与随机种子（`SceneManager.resetSimulation` 同构）。
    pub fn reset(&mut self, inputs: &[NmvInput], network: &Network) {
        if let Some(fresh) = Self::bind_with_seed(inputs, network, DEFAULT_SEED) {
            *self = fresh;
        }
    }
}

fn apply_pose(physics: &mut PhysicsState, x: f64, y: f64, angle: f64) {
    let mut speed = physics.velocity.magnitude();
    if speed <= 1e-4 {
        speed = if physics.kind.max_speed() > 0.0 {
            physics.kind.max_speed()
        } else {
            5.4
        };
    }
    let angle_rad = angle.to_radians();
    physics.velocity = Vec2::new(angle_rad.cos(), angle_rad.sin()).mul(speed);
    physics.position = Vec2::new(x, y);
}

fn sync_public(agent: &mut NmvAgent) {
    agent.x = agent.physics.position.x;
    agent.y = agent.physics.position.y;
    agent.speed = agent.physics.velocity.magnitude();
    agent.angle = if agent.physics.velocity.x == 0.0 && agent.physics.velocity.y == 0.0 {
        0.0
    } else {
        agent
            .physics
            .velocity
            .y
            .atan2(agent.physics.velocity.x)
            .to_degrees()
    };
    agent.non_motor_type_id = agent.physics.kind.type_id();
}

fn has_reached_target(physics: &PhysicsState) -> bool {
    physics.position.distance(physics.target) <= nmv_path::PERSON_RADIUS_X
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
    use crate::network::{parse_network_text, ConnKind, Connector, Road};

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
    fn update_spawns_with_type_distribution_terminal_and_determinism() {
        let net = net_with_nmv(Vec::new());
        let mut a = NmvRuntime::bind(&[input(30, 0, 29)], &net).unwrap();
        let mut b = NmvRuntime::bind(&[input(30, 0, 29)], &net).unwrap();
        a.update(1.0);
        b.update(1.0);
        assert!(!a.id_list().is_empty(), "0 秒与 1 秒前到期个体应已生成");
        let first = a.agents().next().unwrap();
        assert!((first.x - 0.0).abs() < 10.0, "首步只受力移动小量");
        assert!(first.non_motor_type_id >= 1 && first.non_motor_type_id <= 3);
        for _ in 0..40 {
            a.update(0.1);
            b.update(0.1);
        }
        let ids = a.id_list();
        assert!(ids.len() >= 3, "0..29 秒应生成多辆，实际 {:?}", ids);
        let types: std::collections::BTreeSet<i32> =
            a.agents().map(|agent| agent.non_motor_type_id).collect();
        assert!(types.len() >= 2, "多类型分布应出现至少两种，实际 {:?}", types);
        assert!(a
            .agents()
            .all(|agent| agent.x.is_finite() && agent.y.is_finite() && agent.angle.is_finite()));
        assert_eq!(
            a.agents()
                .map(|x| (x.id, x.x, x.y, x.angle, x.non_motor_type_id))
                .collect::<Vec<_>>(),
            b.agents()
                .map(|x| (x.id, x.x, x.y, x.angle, x.non_motor_type_id))
                .collect::<Vec<_>>()
        );
        assert!((a.sim_time() - 5.0).abs() < 1e-9);
    }

    #[test]
    fn cross_road_path_advances_curve_and_reaches_end() {
        let mut net = net_with_nmv(Vec::new());
        net.roads.insert(
            2,
            Road {
                edge: 2,
                length: 30.0,
                lane_num: 1,
                width: 3.5,
                points: vec![(100.0, 0.0), (100.0, 30.0)],
                lane_widths: vec![3.5],
                lane_numbers: vec![1],
                lanes: Vec::new(),
                speed_limit: 30.0,
                name: String::new(),
            },
        );
        net.connectors.push(Connector {
            from_edge: 1,
            from_lane: 1,
            to_edge: 2,
            to_lane: 1,
            node_id: 1,
            speed: 10.0,
            length: 10.0,
            link_index: 1,
            kind: ConnKind::RdConnector,
        });
        let mut rt = NmvRuntime::bind(&[input(1, 0, 0)], &net).unwrap();
        rt.update(0.1);
        let mut saw_y_motion = false;
        let mut saw_last_straight = false;
        for _ in 0..300 {
            if rt.agent_count() == 0 {
                break;
            }
            rt.update(0.1);
            if let Some(agent) = rt.agents().next() {
                if agent.y > 1.0 {
                    saw_y_motion = true;
                }
                if agent.y > 10.0 && agent.x > 95.0 {
                    saw_last_straight = true;
                }
            }
        }
        assert!(saw_y_motion, "应进入连接器曲线向北转");
        assert!(saw_last_straight, "应驶入下一路段直段");
        assert_eq!(rt.agent_count(), 0, "到达终点后移除");
    }

    /// 四属性投影表逐项映射（值互不相同，防止两个键对调或落回默认分支）。
    ///
    /// 可失败性：把 `NMV_INFO_ATTRS` 里任意两项的闭包对调，或把 `project` 改成固定返回
    /// 某个字段 ⇒ 期望值不匹配 ⇒ 红。
    #[test]
    fn info_projection_table_covers_every_attribute() {
        let info = NmvInfo { x: 1.0, y: 2.0, z: 0.5, angle: 4.0 };
        assert_eq!(info.project("xCoordinate"), Some(1.0));
        assert_eq!(info.project("yCoordinate"), Some(2.0));
        assert_eq!(info.project("zCoordinate"), Some(0.5));
        assert_eq!(info.project("angle"), Some(4.0));
        assert_eq!(info.project("bad"), None);
        let mut names: Vec<&str> = NMV_INFO_ATTRS.iter().map(|(name, _)| *name).collect();
        names.sort_unstable();
        let unique = names.len();
        names.dedup();
        assert_eq!(names.len(), unique, "属性名不得重复");
        assert_eq!(unique, 4, "白名单恰为四属性");
    }

    #[test]
    fn external_commands_apply_immediately_and_match_socket_contract() {
        let net = net_with_nmv(Vec::new());
        let mut rt = NmvRuntime::bind(&[input(1, 0, 0)], &net).unwrap();
        rt.update(0.1);
        let auto_id = rt.id_list()[0];
        rt.add_external(7, 2, 12.34567, -1.23456, 45.0).unwrap();
        assert!(rt.add_external(7, 1, 0.0, 0.0, 0.0).unwrap_err().contains("已存在"));
        assert_eq!(rt.id_list(), vec![auto_id, 7], "add 立即落地");
        let attrs = vec![
            "xCoordinate".to_string(),
            "yCoordinate".to_string(),
            "zCoordinate".to_string(),
            "angle".to_string(),
        ];
        let info = rt.get_info(7, &attrs).unwrap();
        assert_eq!(
            info,
            NmvInfo { x: 12.3457, y: -1.2346, z: 0.0, angle: 45.0 }
        );
        assert_eq!(rt.get_info(7, &["bad".into()]).unwrap_err(), "未知非机动车参数请求: bad");
        assert_eq!(rt.get_info(99, &attrs).unwrap_err(), "非机动车 99 不在路网中");
        assert_eq!(
            rt.move_external(99, 0.0, 0.0, 0.0).unwrap_err(),
            "非机动车 99 不在路网中"
        );
        rt.move_external(7, 1.0, 2.0, 90.0).unwrap();
        assert_eq!(rt.get_info(7, &attrs).unwrap().y, 2.0, "move 立即落地");
        rt.remove(7).unwrap();
        assert!(!rt.id_list().contains(&7), "remove 立即落地");
        assert_eq!(
            rt.remove(99).unwrap_err(),
            "非机动车 99 不在路网中，无法移除"
        );
        rt.remove(7).unwrap_err();
        rt.add_external(7, 1, 0.0, 0.0, 0.0).unwrap();
        assert!(rt.id_list().contains(&7));
        assert!(rt.id_list().contains(&auto_id));
    }

    #[test]
    fn reset_restores_time_agents_and_rng() {
        let net = net_with_nmv(Vec::new());
        let inputs = vec![input(10, 0, 9)];
        let mut rt = NmvRuntime::bind(&inputs, &net).unwrap();
        for _ in 0..20 {
            rt.update(0.1);
        }
        assert!(rt.agent_count() > 0);
        rt.reset(&inputs, &net);
        assert_eq!(rt.sim_time(), 0.0);
        assert_eq!(rt.agent_count(), 0);
        let mut again = NmvRuntime::bind(&inputs, &net).unwrap();
        rt.update(1.0);
        again.update(1.0);
        assert_eq!(
            rt.agents().map(|a| (a.id, a.x, a.y, a.non_motor_type_id)).collect::<Vec<_>>(),
            again.agents().map(|a| (a.id, a.x, a.y, a.non_motor_type_id)).collect::<Vec<_>>()
        );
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