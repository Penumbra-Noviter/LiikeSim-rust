//! NMV 完整复刻的纯几何与受力层（TD-232 / T-917A）。
//!
//! 逐项对应原版 `nmvsim`：
//! - `NVMDataInitUtils` + `RoadNetwork`：输入路段末两点直达段 → `rdConnector` 曲线段 →
//!   下一路段全长相接段；
//! - `NonVecRepulsionForce` / `SelfPropelledForce` / `wallForce` / `CurvedWallForce` / `Force`：
//!   多类型主体的自驱、跟随避让、接触衰减、并行阻挡与墙力；
//! - `SceneManager` 的路径靶点、段末推进与到点判定。

use std::collections::{BTreeMap, BTreeSet};

use crate::connector_geom::{self, LaneQuad};
use crate::network::{ConnKind, Network, Road};
use crate::network_edit::RoutePoint;
use crate::nmv_runtime::NmvInput;

pub(crate) const ROUTE_LATERAL_WIDTH: f64 = 3.0;
pub(crate) const DEFAULT_CURVE_RADIUS: f64 = 9.0;
pub(crate) const PERSON_RADIUS_X: f64 = 0.87;
pub(crate) const MAX_FORCE: f64 = 400.0;
pub(crate) const MAX_SPEED: f64 = 9.0;
pub(crate) const RELAX_TIME: f64 = 0.9;
pub(crate) const PERSON_MASS: f64 = 70.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Vec2 {
    pub x: f64,
    pub y: f64,
}

impl Vec2 {
    pub(crate) fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    pub(crate) fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
    pub(crate) fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
    pub(crate) fn mul(self, scalar: f64) -> Self {
        Self::new(self.x * scalar, self.y * scalar)
    }
    pub(crate) fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y
    }
    pub(crate) fn magnitude(self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
    pub(crate) fn distance(self, other: Self) -> f64 {
        self.sub(other).magnitude()
    }
    pub(crate) fn normalize(self) -> Self {
        let magnitude = self.magnitude();
        if magnitude == 0.0 {
            Self::new(0.0, 0.0)
        } else {
            Self::new(self.x / magnitude, self.y / magnitude)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PersonType {
    Young,
    Middle,
    Old,
}

impl PersonType {
    pub(crate) fn from_type_id(id: i32) -> Self {
        match id {
            2 => Self::Middle,
            3 => Self::Old,
            _ => Self::Young,
        }
    }

    pub(crate) fn type_id(self) -> i32 {
        match self {
            Self::Young => 1,
            Self::Middle => 2,
            Self::Old => 3,
        }
    }

    pub(crate) fn max_speed(self) -> f64 {
        match self {
            Self::Young => 6.8,
            Self::Middle => 6.3,
            Self::Old => 5.8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StraightRoad {
    pub vertices: [Vec2; 4],
}

impl StraightRoad {
    fn new(start: Vec2, end: Vec2, normal: Vec2, half_width: f64) -> Self {
        let offset = normal.mul(half_width);
        Self {
            vertices: [
                start.add(offset),
                end.add(offset),
                end.sub(offset),
                start.sub(offset),
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum SegmentKind {
    Straight { road: StraightRoad },
    Curve {
        center: Vec2,
        radius: f64,
        start_angle: f64,
        end_angle: f64,
        turn_direction: i32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Segment {
    pub kind: SegmentKind,
    pub start: Vec2,
    pub end: Vec2,
    pub width: f64,
    pub direction: Vec2,
    pub normal: Vec2,
    pub length: f64,
}

impl Segment {
    fn straight(start: Vec2, end: Vec2, width: f64) -> Self {
        let direction = end.sub(start).normalize();
        let normal = Vec2::new(-direction.y, direction.x);
        let road = StraightRoad::new(start, end, normal, width / 2.0);
        Self {
            kind: SegmentKind::Straight { road },
            start,
            end,
            width,
            direction,
            normal,
            length: start.distance(end),
        }
    }

    fn curve(
        center: Vec2,
        radius: f64,
        width: f64,
        start_angle: f64,
        end_angle: f64,
        turn_direction: i32,
    ) -> Self {
        let start = Vec2::new(
            center.x + radius * start_angle.cos(),
            center.y + radius * start_angle.sin(),
        );
        let end = Vec2::new(
            center.x + radius * end_angle.cos(),
            center.y + radius * end_angle.sin(),
        );
        let sweep = normalized_sweep(start_angle, end_angle, turn_direction);
        let end_radial = end.sub(center).normalize();
        let direction = if turn_direction == 1 {
            Vec2::new(end_radial.y, -end_radial.x).normalize()
        } else {
            Vec2::new(-end_radial.y, end_radial.x).normalize()
        };
        let normal = Vec2::new(-direction.y, direction.x);
        Self {
            kind: SegmentKind::Curve {
                center,
                radius,
                start_angle,
                end_angle,
                turn_direction,
            },
            start,
            end,
            width,
            direction,
            normal,
            length: sweep.abs() * radius,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct NmvRoadNetwork {
    segments: Vec<Segment>,
    routes: BTreeMap<i32, Vec<usize>>,
    default_route: Vec<usize>,
    network_length: f64,
}

impl NmvRoadNetwork {
    pub(crate) fn build(inputs: &[NmvInput], network: &Network) -> Self {
        let mut built = Self {
            segments: Vec::new(),
            routes: BTreeMap::new(),
            default_route: Vec::new(),
            network_length: 0.0,
        };
        for input in inputs {
            let Some(route_ids) = built.build_route(input, network) else {
                continue;
            };
            if built.default_route.is_empty() {
                built.default_route = route_ids.clone();
            }
            built.routes.insert(input.fino, route_ids);
        }
        built.network_length = built.segments.iter().map(|segment| segment.length).sum();
        built
    }

    fn build_route(&mut self, input: &NmvInput, network: &Network) -> Option<Vec<usize>> {
        let road = network.roads.get(&input.road_no)?;
        if road.points.len() < 2 {
            return None;
        }
        let (sx, sy) = road.points[road.points.len() - 2];
        let (ex, ey) = road.points[road.points.len() - 1];
        let start = Vec2::new(sx, sy);
        let first_end = Vec2::new(ex, ey);
        let initial_length = start.distance(first_end);
        if !(initial_length.is_finite() && initial_length > 0.0) {
            return None;
        }
        let route_width = road.width;
        let mut segment_ids = Vec::new();
        let first_id = self.segments.len();
        self.segments
            .push(Segment::straight(start, first_end, route_width));
        segment_ids.push(first_id);

        let mut current_road_no = input.road_no;
        let mut visited = BTreeSet::new();
        visited.insert(current_road_no);
        loop {
            let Some((next_no, next_len, radius, angle, turn_direction)) =
                next_connector_spec(current_road_no, route_width, network)
            else {
                break;
            };
            if !visited.insert(next_no) {
                break;
            }
            let current_end = self
                .segments
                .last()
                .map(|segment| segment.end)
                .unwrap_or(first_end);
            let current_dir = self
                .segments
                .last()
                .map(|segment| segment.direction)
                .unwrap_or(Vec2::new(1.0, 0.0));
            let mut current_start = current_end;
            if radius > 0.0 && angle != 0.0 && turn_direction != 0 {
                let right_normal = Vec2::new(current_dir.y, -current_dir.x);
                let rotation = if turn_direction == 1 {
                    -angle.to_radians()
                } else {
                    angle.to_radians()
                };
                let center_dir = if turn_direction == 1 {
                    right_normal
                } else {
                    right_normal.mul(-1.0)
                };
                let center = current_start.add(center_dir.mul(radius));
                let start_angle = (current_start.y - center.y).atan2(current_start.x - center.x);
                let end_angle = start_angle + rotation;
                let id = self.segments.len();
                let segment = Segment::curve(
                    center,
                    radius,
                    route_width,
                    start_angle,
                    end_angle,
                    turn_direction,
                );
                current_start = segment.end;
                self.segments.push(segment);
                segment_ids.push(id);
            }
            if next_len > 0.0 {
                let current_dir = self
                    .segments
                    .last()
                    .map(|segment| segment.direction)
                    .unwrap_or(current_dir);
                let end = current_start.add(current_dir.mul(next_len));
                let id = self.segments.len();
                self.segments
                    .push(Segment::straight(current_start, end, route_width));
                segment_ids.push(id);
            }
            current_road_no = next_no;
        }
        Some(segment_ids)
    }

    pub(crate) fn route(&self, fino: i32) -> Option<&[usize]> {
        self.routes.get(&fino).map(Vec::as_slice)
    }

    pub(crate) fn default_route(&self) -> &[usize] {
        &self.default_route
    }

    pub(crate) fn network_length(&self) -> f64 {
        self.network_length
    }

    pub(crate) fn segment(&self, id: usize) -> Option<&Segment> {
        self.segments.get(id)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct AgentPath {
    pub segment_ids: Vec<usize>,
    pub current_segment_index: usize,
    pub lateral_offset: f64,
    pub target_radius: f64,
    pub final_target: Vec2,
}

impl AgentPath {
    pub(crate) fn current_segment<'a>(&self, network: &'a NmvRoadNetwork) -> Option<&'a Segment> {
        let id = *self.segment_ids.get(self.current_segment_index)?;
        network.segment(id)
    }

    pub(crate) fn is_last_segment(&self) -> bool {
        self.current_segment_index + 1 >= self.segment_ids.len()
    }
}

/// 一次推进里对其它个体的只读快照（原版 `otherAgentsCache` 的当前值）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Neighbor {
    pub id: i32,
    pub position: Vec2,
    pub velocity: Vec2,
}

/// 与原版 `NonVec` 对应的内部物理状态；公开的四元组由运行时同步。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PhysicsState {
    pub kind: PersonType,
    pub position: Vec2,
    pub target: Vec2,
    pub temporary_target: Option<Vec2>,
    pub velocity: Vec2,
    pub desired_velocity: Vec2,
    pub direction: Vec2,
    pub front_influencer: Option<i32>,
    pub decay_factor_override: Option<f64>,
    pub contact_start_times: BTreeMap<i32, i64>,
}

impl PhysicsState {
    pub(crate) fn new(kind: PersonType, position: Vec2, target: Vec2) -> Self {
        Self {
            kind,
            position,
            target,
            temporary_target: None,
            velocity: Vec2::new(0.0, 0.0),
            desired_velocity: Vec2::new(0.0, 0.0),
            direction: Vec2::new(0.0, 0.0),
            front_influencer: None,
            decay_factor_override: None,
            contact_start_times: BTreeMap::new(),
        }
    }

    pub(crate) fn neighbor(&self, id: i32) -> Neighbor {
        Neighbor {
            id,
            position: self.position,
            velocity: self.velocity,
        }
    }
}

pub(crate) fn route_lateral_limit() -> f64 {
    route_lateral_limit_for(ROUTE_LATERAL_WIDTH)
}

pub(crate) fn route_lateral_limit_for(width: f64) -> f64 {
    (width / 2.0 - 0.9).max(0.2)
}

pub(crate) fn clamp_curve_radius(segment: &Segment, radius: f64) -> f64 {
    let limit = route_lateral_limit_for(segment.width);
    let min_radius = match segment.kind {
        SegmentKind::Curve { radius: r, .. } => r - limit,
        SegmentKind::Straight { .. } => 0.0,
    };
    let max_radius = match segment.kind {
        SegmentKind::Curve { radius: r, .. } => r + limit,
        SegmentKind::Straight { .. } => f64::INFINITY,
    };
    radius.clamp(min_radius, max_radius)
}

fn curve_lane_radius(segment: &Segment, path: &AgentPath) -> f64 {
    let base = match segment.kind {
        SegmentKind::Curve {
            radius,
            turn_direction,
            ..
        } => radius + turn_direction as f64 * path.lateral_offset,
        SegmentKind::Straight { .. } => path.target_radius,
    };
    clamp_curve_radius(segment, base)
}

pub(crate) fn advance_route_if_needed(
    network: &NmvRoadNetwork,
    path: &mut AgentPath,
    position: Vec2,
) {
    while let Some(segment) = path.current_segment(network) {
        if path.is_last_segment() || !is_near_segment_end(segment, position) {
            break;
        }
        path.current_segment_index += 1;
        if let Some(next) = path.current_segment(network) {
            if matches!(next.kind, SegmentKind::Curve { .. }) {
                path.target_radius = curve_lane_radius(next, path);
            }
        }
    }
}

pub(crate) fn is_near_segment_end(segment: &Segment, position: Vec2) -> bool {
    match segment.kind {
        SegmentKind::Straight { .. } => {
            let from_start = position.sub(segment.start);
            from_start.dot(segment.direction) >= segment.length - 5.0
        }
        SegmentKind::Curve { .. } => {
            curve_progress(segment, position) >= 0.97
                && position.distance(segment.end) <= 8.0
        }
    }
}

pub(crate) fn route_target(
    segment: &Segment,
    path: &AgentPath,
    position: Vec2,
) -> Vec2 {
    match segment.kind {
        SegmentKind::Straight { .. } => {
            let base = if path.is_last_segment() {
                path.final_target
            } else {
                segment.end
            };
            base.add(segment.normal.mul(path.lateral_offset))
        }
        SegmentKind::Curve {
            center,
            turn_direction,
            ..
        } => {
            let radius = clamp_curve_radius(segment, path.target_radius);
            let radial = position.sub(center).normalize();
            let tangent = if turn_direction == 1 {
                Vec2::new(radial.y, -radial.x).normalize()
            } else {
                Vec2::new(-radial.y, radial.x).normalize()
            };
            let current_radius = position.distance(center);
            let radial_error = radius - current_radius;
            let radial_correction = radial_error.clamp(-1.2, 1.2);
            position
                .add(tangent.mul(5.0))
                .add(radial.mul(radial_correction))
        }
    }
}

pub(crate) fn route_complete(
    network: &NmvRoadNetwork,
    path: &AgentPath,
    position: Vec2,
) -> bool {
    if !path.is_last_segment() {
        return false;
    }
    let Some(segment) = path.current_segment(network) else {
        return true;
    };
    match segment.kind {
        SegmentKind::Straight { .. } => {
            position.sub(segment.start).dot(segment.direction) >= segment.length - 0.9
        }
        SegmentKind::Curve { .. } => curve_progress(segment, position) >= 0.98,
    }
}

fn curve_progress(segment: &Segment, position: Vec2) -> f64 {
    let SegmentKind::Curve {
        center,
        start_angle,
        end_angle,
        turn_direction,
        ..
    } = segment.kind
    else {
        return 1.0;
    };
    let current_angle = (position.y - center.y).atan2(position.x - center.x);
    let sweep = normalized_sweep(start_angle, end_angle, turn_direction);
    if sweep.abs() < 1e-6 {
        return 1.0;
    }
    let traveled = curve_traveled_angle(start_angle, current_angle, sweep);
    (traveled / sweep).clamp(0.0, 1.0)
}

fn curve_traveled_angle(start_angle: f64, current_angle: f64, sweep: f64) -> f64 {
    let mut delta = current_angle - start_angle;
    if sweep > 0.0 {
        if delta < -std::f64::consts::PI {
            delta += std::f64::consts::TAU;
        }
        if delta < 0.0 {
            return 0.0;
        }
        delta.min(sweep)
    } else {
        if delta > std::f64::consts::PI {
            delta -= std::f64::consts::TAU;
        }
        if delta > 0.0 {
            return 0.0;
        }
        delta.max(sweep)
    }
}

pub(crate) fn normalized_sweep(start_angle: f64, end_angle: f64, turn_direction: i32) -> f64 {
    let mut sweep = end_angle - start_angle;
    if sweep.abs() > std::f64::consts::PI {
        sweep -= std::f64::consts::TAU * sweep.signum();
    }
    if turn_direction == 1 {
        -sweep.abs()
    } else {
        sweep.abs()
    }
}

/// 原版 `NonVecUtils.updataDirectionX/Y` + `calculateDesiredVelocity`。
pub(crate) fn update_direction(state: &mut PhysicsState) {
    let target = state.temporary_target.unwrap_or(state.target);
    let dist = state.position.distance(target);
    if dist > 0.001 {
        state.direction = target.sub(state.position).mul(1.0 / dist);
    } else {
        state.direction = Vec2::new(0.0, 0.0);
    }
    state.desired_velocity = state.direction.mul(state.kind.max_speed());
}

/// 原版 `Force.calculateForce`：自驱 + 避让/排斥 + 当前路段墙力。
pub(crate) fn calculate_force(
    state: &mut PhysicsState,
    neighbors: &[Neighbor],
    segment: &Segment,
    now_ms: i64,
) -> Vec2 {
    let desired = state.desired_velocity;
    let self_propelled = self_propelled_force(state, neighbors, desired);
    let repulsion = total_repulsion_force(state, neighbors, now_ms);
    let mut total = self_propelled.add(repulsion);
    match segment.kind {
        SegmentKind::Straight { road } => {
            total = total.add(straight_wall_force(state.position, &road));
        }
        SegmentKind::Curve {
            center, radius, ..
        } => {
            let dist_to_center = state.position.distance(center);
            let distance_to_wall = segment.width / 2.0 - (dist_to_center - radius).abs();
            if distance_to_wall < 0.8 {
                total = total.add(curved_wall_force(
                    state.position,
                    center,
                    radius,
                    segment.width / 2.0,
                ));
            }
        }
    }
    total
}

fn self_propelled_force(
    state: &mut PhysicsState,
    neighbors: &[Neighbor],
    desired_velocity: Vec2,
) -> Vec2 {
    let mut final_desired = desired_velocity;
    if let Some(front_id) = state.front_influencer {
        if let Some(front) = neighbors.iter().find(|neighbor| neighbor.id == front_id) {
            let prediction_point = state.position.add(state.velocity.mul(1.0));
            let dist = prediction_point.distance(front.position);
            // JavaFX `Arc.contains` 四角判定无可复现等价，按原版主触发面 `dist < 0.5` 处理。
            let fully_inside = false;
            if dist < 0.5 || fully_inside {
                let speed_diff = (state.velocity.magnitude() - front.velocity.magnitude()).abs();
                if speed_diff > 0.5 {
                    state.decay_factor_override = Some(0.0);
                    let mut dir = state.velocity.normalize();
                    if dir.magnitude() == 0.0 {
                        dir = Vec2::new(1.0, 0.0);
                    }
                    let to_front = front.position.sub(state.position);
                    let cross_product = dir.x * to_front.y - dir.y * to_front.x;
                    let (normal_x, normal_y) = if cross_product < 0.0 {
                        (dir.y, -dir.x)
                    } else {
                        (-dir.y, dir.x)
                    };
                    let target = front
                        .position
                        .add(dir.mul(1.8))
                        .add(Vec2::new(normal_x, normal_y).mul(1.0));
                    state.temporary_target = Some(target);
                    let to_target = target.sub(state.position);
                    if to_target.magnitude() > 1.0 {
                        final_desired = to_target
                            .normalize()
                            .mul(desired_velocity.magnitude());
                    }
                } else {
                    state.decay_factor_override = None;
                    state.temporary_target = None;
                }
            } else {
                state.decay_factor_override = None;
            }
        }
    }
    final_desired
        .sub(state.velocity)
        .mul(1.0 / RELAX_TIME)
        .mul(100.0)
}

fn in_visual_range(state: &PhysicsState, other: Neighbor) -> bool {
    let delta = other.position.sub(state.position);
    let dist_sq = delta.x * delta.x + delta.y * delta.y;
    if dist_sq > 100.0 || dist_sq < 0.1 {
        return false;
    }
    if state.direction.x.abs() < 0.001 && state.direction.y.abs() < 0.001 {
        return true;
    }
    let dist = dist_sq.sqrt();
    (state.direction.x * delta.x + state.direction.y * delta.y) / dist > 0.5
}

fn has_parallel_blocking(state: &PhysicsState, neighbors: &[Neighbor]) -> bool {
    let self_x = state.position.x;
    let front: Vec<&Neighbor> = neighbors
        .iter()
        .filter(|other| {
            other.id != -1
                && other.position.x > self_x
                && in_visual_range(state, **other)
        })
        .collect();
    for i in 0..front.len() {
        let x1 = front[i].position.x;
        for j in (i + 1)..front.len() {
            if (x1 - front[j].position.x).abs() <= 0.45 {
                return true;
            }
        }
    }
    false
}

fn total_repulsion_force(
    state: &mut PhysicsState,
    neighbors: &[Neighbor],
    now_ms: i64,
) -> Vec2 {
    let mut total = Vec2::new(0.0, 0.0);
    let parallel_blocking = has_parallel_blocking(state, neighbors);
    for other in neighbors {
        if in_visual_range(state, *other) {
            let contact_start = *state
                .contact_start_times
                .entry(other.id)
                .or_insert(now_ms);
            let elapsed = (now_ms - contact_start) as f64 / 1000.0;
            let mut time_decay_factor = (-elapsed / 1.5).exp();
            time_decay_factor = match state.decay_factor_override {
                Some(override_value) => time_decay_factor.max(override_value),
                None => time_decay_factor.max(1.0),
            };
            if parallel_blocking {
                time_decay_factor *= 0.3;
            }
            total = total.add(repulsion_force(state, *other).mul(time_decay_factor));
            state.front_influencer = Some(other.id);
            continue;
        }
        state.contact_start_times.remove(&other.id);
    }
    total
}

fn repulsion_force(state: &PhysicsState, other: Neighbor) -> Vec2 {
    let r_ba = state.position.sub(other.position);
    let mut dist = r_ba.magnitude();
    if dist < 0.1 {
        dist = 0.1;
    }
    let r_ab = other.position.sub(state.position);
    let lamda = 0.1;
    let mut factor = 1.0;
    if state.velocity.magnitude() > 0.01 {
        let cos_phi = r_ab.dot(state.velocity)
            / (r_ab.magnitude() * state.velocity.magnitude());
        factor = lamda + 0.5 * (1.0 - lamda) * (1.0 + cos_phi);
    }
    let force_magnitude = 500.0 * (((1.8 - dist) / 0.4).exp()) * factor;
    r_ba.mul(1.0 / dist).mul(force_magnitude)
}

fn straight_wall_force(position: Vec2, road: &StraightRoad) -> Vec2 {
    edge_repulsion(position, road.vertices[0], road.vertices[1])
        .add(edge_repulsion(position, road.vertices[3], road.vertices[2]))
}

fn edge_repulsion(position: Vec2, a: Vec2, b: Vec2) -> Vec2 {
    let edge = b.sub(a);
    let normal = Vec2::new(-edge.y, edge.x).normalize();
    let ap = position.sub(a);
    let signed_dist = ap.dot(normal);
    let mut dist = signed_dist.abs();
    if dist < 1e-6 {
        dist = 1e-6;
    }
    let magnitude = 140.0 * (-dist / 0.55).exp();
    let sign = if signed_dist > 0.0 {
        1.0
    } else if signed_dist < 0.0 {
        -1.0
    } else {
        0.0
    };
    normal.mul(sign * magnitude)
}

fn curved_wall_force(
    position: Vec2,
    center: Vec2,
    radius: f64,
    half_width: f64,
) -> Vec2 {
    let dist_to_center = position.distance(center);
    let delta = dist_to_center - radius;
    let distance_to_wall = half_width - delta.abs();
    if distance_to_wall > 0.8 {
        return Vec2::new(0.0, 0.0);
    }
    let direction_out = position.sub(center).normalize();
    let direction_in = direction_out.mul(-1.0);
    let force_direction = if delta > 0.0 {
        direction_in
    } else {
        direction_out
    };
    let magnitude = 320.0 * (-distance_to_wall / 0.5).exp();
    force_direction.mul(magnitude)
}

/// 原版 `NonVec.updateVelocity` + `SceneManager` 位置推进。
pub(crate) fn step_velocity_and_position(state: &mut PhysicsState, force: Vec2, dt: f64) {
    let capped = if force.magnitude() > MAX_FORCE {
        force.normalize().mul(MAX_FORCE)
    } else {
        force
    };
    let acceleration = capped.mul(1.0 / PERSON_MASS);
    let new_velocity = state.velocity.add(acceleration.mul(dt));
    state.velocity = if new_velocity.magnitude() > MAX_SPEED {
        new_velocity.normalize().mul(MAX_SPEED)
    } else {
        new_velocity
    };
    state.position = state.position.add(state.velocity.mul(dt));
    state.temporary_target = None;
}

fn next_connector_spec(
    current_road_no: i32,
    route_width: f64,
    network: &Network,
) -> Option<(i32, f64, f64, f64, i32)> {
    let connector = network
        .connectors
        .iter()
        .find(|connector| connector.kind == ConnKind::RdConnector && connector.from_edge == current_road_no)?;
    let current_road = network.roads.get(&current_road_no)?;
    let next_road = network.roads.get(&connector.to_edge)?;
    let current_point0 = current_road.points.get(current_road.points.len().checked_sub(2)?)?;
    let current_point1 = current_road.points.last()?;
    let (start_x, start_y) = *current_point0;
    let (end_x, end_y) = *current_point1;
    let (next_x, next_y) = *next_road.points.first()?;

    let curve = connector_curve(network, connector, current_road, next_road);
    let (mut radius, angle) = match curve {
        ConnectorCurve::Straight => (0.0, 0.0),
        ConnectorCurve::Curve {
            p0,
            p1,
            p2,
            ls3,
            le1,
        } => {
            let fitted = fit_quadratic_circle(p0, p1, p2).map(|(_, radius)| radius);
            let vector_start = Vec2::new(p0.x - ls3.x, p0.y - ls3.y);
            let vector_end = Vec2::new(p1.x - le1.x, p1.y - le1.y);
            let angle = vector_angle(vector_start, vector_end).abs();
            (fitted.unwrap_or(0.0), angle)
        }
    };
    let mut turn_direction = -1;
    let v = (end_x - start_x) * (next_y - start_y) - (end_y - start_y) * (next_x - start_x);
    if v > 0.0 {
        turn_direction = -1;
    } else if v < 0.0 {
        turn_direction = 1;
    }
    if radius < route_width / 2.0 + 0.18 {
        radius = route_width / 2.0 + 0.18;
    }
    Some((
        connector.to_edge,
        next_road.length,
        radius,
        angle,
        turn_direction,
    ))
}

enum ConnectorCurve {
    Straight,
    Curve {
        p0: Vec2,
        p1: Vec2,
        p2: Vec2,
        ls3: Vec2,
        le1: Vec2,
    },
}

fn connector_curve(
    network: &Network,
    connector: &crate::network::Connector,
    from_road: &Road,
    to_road: &Road,
) -> ConnectorCurve {
    let (Some(from_quad), Some(to_quad)) = (
        lane_quad_for(from_road, connector.from_lane),
        lane_quad_for(to_road, connector.to_lane),
    ) else {
        return ConnectorCurve::Straight;
    };
    let ls = from_quad;
    let le = to_quad;
    let _ = network;
    let vector_start = (ls[0].x - ls[2].x, ls[0].y - ls[2].y);
    let vector_end = (le[0].x - le[2].x, le[0].y - le[2].y);
    let angle = lite_vector_angle(vector_start, vector_end).abs();
    if angle < 10.0 {
        return ConnectorCurve::Straight;
    }
    let p0 = Vec2::new(ls[2].x, ls[2].y);
    let p2 = Vec2::new(le[0].x, le[0].y);
    let p1 = if angle > 175.0 {
        third_point(RoutePoint { x: ls[2].x, y: ls[2].y, z: 0.0 }, RoutePoint { x: le[0].x, y: le[0].y, z: 0.0 })
    } else {
        let Some(inter) = intersection(ls[0], ls[2], le[0], le[2]) else {
            return ConnectorCurve::Straight;
        };
        Vec2::new(inter.x, inter.y)
    };
    ConnectorCurve::Curve {
        p0,
        p1,
        p2,
        ls3: Vec2::new(ls[3].x, ls[3].y),
        le1: Vec2::new(le[1].x, le[1].y),
    }
}

fn lane_quad_for(road: &Road, lane_no: i32) -> Option<LaneQuad> {
    let route_width = road.width;
    if !(route_width.is_finite() && route_width > 0.0) {
        return None;
    }
    let mut widths: Vec<(i32, f64)> = if road.lanes.is_empty() {
        road.lane_numbers
            .iter()
            .copied()
            .zip(road.lane_widths.iter().copied())
            .collect()
    } else {
        road.lanes
            .iter()
            .map(|lane| (lane.no, lane.width))
            .collect()
    };
    if widths.is_empty() {
        widths.push((lane_no, route_width));
    }
    widths.sort_by_key(|(no, _)| *no);
    let mut cumulative = 0.0;
    let mut ratio_cur = None;
    let mut ratio_prev = None;
    for (index, (no, width)) in widths.iter().enumerate() {
        let before = cumulative;
        cumulative += width;
        if *no == lane_no {
            ratio_cur = Some(cumulative / route_width);
            ratio_prev = (index > 0).then_some(before / route_width);
            break;
        }
    }
    let ratio_cur = ratio_cur?;
    let geom: Vec<RoutePoint> = road
        .points
        .iter()
        .map(|(x, y)| RoutePoint { x: *x, y: *y, z: 0.0 })
        .collect();
    let corners = connector_geom::corner_points(&geom, route_width)?;
    connector_geom::lane_quad(&corners, ratio_cur, ratio_prev)
}

fn third_point(a: RoutePoint, b: RoutePoint) -> Vec2 {
    Vec2::new(
        (a.x + b.x) / 2.0 + 3f64.sqrt() * (a.y - b.y) / 2.0,
        (a.y + b.y) / 2.0 + 3f64.sqrt() * (b.x - a.x) / 2.0,
    )
}

fn intersection(a: RoutePoint, b: RoutePoint, c: RoutePoint, d: RoutePoint) -> Option<RoutePoint> {
    let ab = (a.x - b.x, a.y - b.y);
    let cd = (c.x - d.x, c.y - d.y);
    let cross = |p: (f64, f64), q: (f64, f64)| p.0 * q.1 - p.1 * q.0;
    let denom = cross(ab, cd);
    if denom == 0.0 {
        return None;
    }
    let t = cross(cd, (c.x - a.x, c.y - a.y)) / denom;
    let point = RoutePoint {
        x: a.x - t * ab.0,
        y: a.y - t * ab.1,
        z: 0.0,
    };
    (point.x.is_finite() && point.y.is_finite()).then_some(point)
}

fn lite_vector_angle(a: (f64, f64), b: (f64, f64)) -> f64 {
    let mut degrees = (a.1.atan2(a.0) - b.1.atan2(b.0)).to_degrees();
    while degrees > 180.0 {
        degrees -= 360.0;
    }
    while degrees <= -180.0 {
        degrees += 360.0;
    }
    degrees
}

fn vector_angle(a: Vec2, b: Vec2) -> f64 {
    lite_vector_angle((a.x, a.y), (b.x, b.y))
}

fn fit_quadratic_circle(p0: Vec2, p1: Vec2, p2: Vec2) -> Option<(Vec2, f64)> {
    let b = Vec2::new(
        0.25 * p0.x + 0.5 * p1.x + 0.25 * p2.x,
        0.25 * p0.y + 0.5 * p1.y + 0.25 * p2.y,
    );
    let x1 = p0.x;
    let y1 = p0.y;
    let x2 = b.x;
    let y2 = b.y;
    let x3 = p2.x;
    let y3 = p2.y;
    let d = 2.0 * (x1 * (y2 - y3) + x2 * (y3 - y1) + x3 * (y1 - y2));
    if d.abs() < 1e-9 {
        return None;
    }
    let s1 = x1 * x1 + y1 * y1;
    let s2 = x2 * x2 + y2 * y2;
    let s3 = x3 * x3 + y3 * y3;
    let ux = (s1 * (y2 - y3) + s2 * (y3 - y1) + s3 * (y1 - y2)) / d;
    let uy = (s1 * (x3 - x2) + s2 * (x1 - x3) + s3 * (x2 - x1)) / d;
    let radius = ((x1 - ux).powi(2) + (y1 - uy).powi(2)).sqrt();
    Some((Vec2::new(ux, uy), radius))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::{Connector, Road};
    use crate::nmv_runtime::NmvInput;

    fn road(edge: i32, from: (f64, f64), to: (f64, f64), width: f64) -> Road {
        Road {
            edge,
            length: ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt(),
            lane_num: 1,
            width,
            points: vec![from, to],
            lane_widths: vec![width],
            lane_numbers: vec![1],
            lanes: Vec::new(),
            speed_limit: 30.0,
            name: String::new(),
        }
    }

    fn connector(from: i32, to: i32) -> Connector {
        Connector {
            from_edge: from,
            from_lane: 1,
            to_edge: to,
            to_lane: 1,
            node_id: 1,
            speed: 10.0,
            length: 10.0,
            link_index: 1,
            kind: ConnKind::RdConnector,
        }
    }

    fn input(road_no: i32) -> NmvInput {
        NmvInput {
            start_time: 0,
            end_time: 10,
            road_no,
            fino: 1,
            fi_name: "输入".into(),
            volume: 1,
        }
    }

    #[test]
    fn builds_curve_and_next_straight_for_rd_connector() {
        let mut net = Network::default();
        net.roads.insert(1, road(1, (0.0, 0.0), (100.0, 0.0), 7.0));
        net.roads.insert(2, road(2, (100.0, 0.0), (100.0, 30.0), 7.0));
        net.connectors.push(connector(1, 2));
        let built = NmvRoadNetwork::build(&[input(1)], &net);
        let route = built.route(1).expect("route");
        assert_eq!(route.len(), 3, "直达段 + 曲线 + 下一路段");
        assert!(matches!(built.segment(route[0]).unwrap().kind, SegmentKind::Straight { .. }));
        assert!(matches!(built.segment(route[1]).unwrap().kind, SegmentKind::Curve { .. }));
        assert!(matches!(built.segment(route[2]).unwrap().kind, SegmentKind::Straight { .. }));
        assert!((built.segment(route[0]).unwrap().length - 100.0).abs() < 1e-9);
        assert!((built.segment(route[2]).unwrap().length - 30.0).abs() < 1e-9);
        assert!((built.network_length() - (100.0 + built.segment(route[1]).unwrap().length + 30.0)).abs() < 1e-9);
    }

    #[test]
    fn straight_rd_connector_skips_curve_without_panicking() {
        let mut net = Network::default();
        net.roads.insert(1, road(1, (0.0, 0.0), (100.0, 0.0), 7.0));
        net.roads.insert(2, road(2, (100.0, 0.0), (130.0, 0.0), 7.0));
        net.connectors.push(connector(1, 2));
        let built = NmvRoadNetwork::build(&[input(1)], &net);
        let route = built.route(1).unwrap();
        assert_eq!(route.len(), 2, "直线连接器只接下一路段，不产生零角曲线");
        assert!(matches!(built.segment(route[1]).unwrap().kind, SegmentKind::Straight { .. }));
    }

    #[test]
    fn route_target_tracks_lane_offset_and_curve_tangent() {
        let segment = Segment::straight(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), 3.0);
        let path = AgentPath {
            segment_ids: vec![0],
            current_segment_index: 0,
            lateral_offset: 0.6,
            target_radius: 9.0,
            final_target: Vec2::new(100.0, 0.6),
        };
        let target = route_target(&segment, &path, Vec2::new(50.0, 0.6));
        assert!((target.x - 100.0).abs() < 1e-9);
        assert!((target.y - 1.2).abs() < 1e-9, "终段 base=finalTarget 再叠 lateralOffset");

        let curve = Segment::curve(Vec2::new(100.0, -10.0), 10.0, 3.0, std::f64::consts::FRAC_PI_2, 0.0, 1);
        let curve_path = AgentPath {
            segment_ids: vec![0],
            current_segment_index: 0,
            lateral_offset: 0.0,
            target_radius: 10.0,
            final_target: Vec2::new(100.0, 0.0),
        };
        let p = Vec2::new(100.0, 0.0);
        let target = route_target(&curve, &curve_path, p);
        assert!(target.x > p.x + 4.9 && (target.y - p.y).abs() < 0.5, "turnDirection=1 顺时针切线向东");
    }

    #[test]
    fn forces_include_self_propulsion_repulsion_and_wall() {
        let segment = Segment::straight(Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), 7.0);
        let mut state = PhysicsState::new(PersonType::Young, Vec2::new(50.0, 0.0), Vec2::new(100.0, 0.0));
        state.direction = Vec2::new(1.0, 0.0);
        state.velocity = Vec2::new(5.4, 0.0);
        state.desired_velocity = Vec2::new(6.8, 0.0);
        let alone = calculate_force(&mut state, &[], &segment, 1000);
        assert!((alone.x - (6.8 - 5.4) / RELAX_TIME * 100.0).abs() < 1e-6);
        assert!(alone.y.abs() < 1e-6, "路中心两侧墙力抵消");

        let front = Neighbor { id: 2, position: Vec2::new(52.0, 0.0), velocity: Vec2::new(5.4, 0.0) };
        let state_mut = &mut state;
        let _ = calculate_force(state_mut, &[front], &segment, 1000);
        assert_eq!(state_mut.front_influencer, Some(2));
        assert!(state_mut.contact_start_times.contains_key(&2));
    }

    #[test]
    fn external_add_move_remove_queue_order_is_in_runtime_tests() {
        // 队列行为由 T-917B 运行时测试覆盖；本模块只锁路径与受力。
    }
}