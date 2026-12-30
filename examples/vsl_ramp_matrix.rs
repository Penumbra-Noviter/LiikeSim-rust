//! Ramp flow-control confirmation-matrix observer (0.5.0 phase 3 candidate 3).
//!
//! Usage: `vsl_ramp_matrix <network.xml> <plan.json> <shared|gate> <edge:lane,...>`
//!
//! `shared` applies RSU targets through `try_rsu_set_speed_limit` at the standard
//! schedule ticks. `gate` never writes RSU/shared type caps; it applies the gate
//! open/close schedule to the named ramp entrance lane(s) through the existing
//! `setLaneOpen` protocol handler and verifies `isOpen` readback. Output is 120 JSON
//! window lines.

#[allow(dead_code)]
mod common;

use std::collections::BTreeMap;
use std::path::Path;

use common::{read_schedule, Segment, DT};
use liikesim_rs::lane_api;
use liikesim_rs::network::load_network;
use liikesim_rs::queue_stat::record_queue;
use liikesim_rs::sim::{try_rsu_set_speed_limit, Simulator};
use serde_json::{json, Value};

const WINDOW_COUNT: usize = 120;
const WINDOWS_PER_SECOND: usize = 10;
const GATE_EDGE: i32 = 5;
const GATE_LANE: i32 = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mechanism {
    Shared,
    Gate,
}

impl Mechanism {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "shared" => Ok(Self::Shared),
            "gate" => Ok(Self::Gate),
            other => Err(format!("unknown mechanism {other:?}; expected shared or gate")),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Gate => "gate",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct GateSegment {
    start_s: f64,
    end_s: f64,
    is_open: bool,
}

enum Schedule {
    Shared(Vec<Segment>),
    Gate(Vec<GateSegment>),
}

impl Schedule {
    fn into_parts(self) -> (Mechanism, Self) {
        match self {
            Self::Shared(segments) => (Mechanism::Shared, Self::Shared(segments)),
            Self::Gate(segments) => (Mechanism::Gate, Self::Gate(segments)),
        }
    }

    fn starts_open(&self) -> bool {
        match self {
            Self::Shared(_) => true,
            Self::Gate(items) => items.first().is_some_and(|segment| segment.is_open),
        }
    }

    fn ends_at_horizon(&self) -> bool {
        match self {
            Self::Shared(items) => items.last().is_some_and(|s| (s.end_s - 3600.0).abs() <= 1e-9),
            Self::Gate(items) => items.last().is_some_and(|s| (s.end_s - 3600.0).abs() <= 1e-9),
        }
    }
}

#[derive(Default)]
struct LaneStat {
    count: u64,
    sum: i64,
    latched: u64,
    cap: u64,
    over: u64,
    close: u64,
}

fn rounded(value: f64) -> f64 {
    (value * 1e4).round() / 1e4
}

fn apply_rsu(sim: &mut Simulator, limit: f64) -> Result<(), String> {
    try_rsu_set_speed_limit(sim, "RSU_1", Some(limit)).map_err(|error| error.render())
}

fn parse_targets(sim: &Simulator, raw: &str) -> Result<BTreeMap<(i32, i32), f64>, String> {
    let mut targets = BTreeMap::new();
    if raw.trim().is_empty() {
        return Err("targets must not be empty".into());
    }
    for item in raw.split(',') {
        let (edge_raw, lane_raw) = item
            .split_once(':')
            .ok_or_else(|| format!("invalid target {item:?}; expected edge:lane"))?;
        let edge: i32 = edge_raw
            .parse()
            .map_err(|_| format!("invalid edge in target {item:?}"))?;
        let lane: i32 = lane_raw
            .parse()
            .map_err(|_| format!("invalid lane in target {item:?}"))?;
        let road = sim
            .net()
            .roads
            .get(&edge)
            .ok_or_else(|| format!("target edge {edge} missing"))?;
        let info = road
            .lane(lane)
            .ok_or_else(|| format!("target lane {lane} missing on edge {edge}"))?;
        if targets.insert((edge, lane), info.speed).is_some() {
            return Err(format!("duplicate target {edge}:{lane}"));
        }
    }
    Ok(targets)
}

fn gate_plan_from_value(value: &Value) -> Result<Vec<GateSegment>, String> {
    let items = match value {
        Value::Array(items) => items,
        Value::Object(object) => {
            if object
                .keys()
                .any(|key| !matches!(key.as_str(), "segments" | "schema_version" | "sample_dt"))
            {
                return Err("gate plan object has unknown keys".into());
            }
            object
                .get("segments")
                .and_then(Value::as_array)
                .ok_or("gate plan must be a list or an object with a segments list")?
        }
        _ => return Err("gate plan must be a list or an object with a segments list".into()),
    };
    if items.is_empty() {
        return Err("gate plan must contain at least one segment".into());
    }
    let mut segments = Vec::with_capacity(items.len());
    let mut expected_start = 0.0_f64;
    for (index, item) in items.iter().enumerate() {
        let object = item
            .as_object()
            .ok_or_else(|| format!("gate segment {index} must be an object"))?;
        let keys_valid = object.len() == 3
            && object.contains_key("start_s")
            && object.contains_key("end_s")
            && object.contains_key("is_open");
        if !keys_valid {
            return Err(format!(
                "gate segment {index} must have exactly start_s, end_s, is_open"
            ));
        }
        let start = object
            .get("start_s")
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("gate segment {index} start_s must be a number"))?;
        let end = object
            .get("end_s")
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("gate segment {index} end_s must be a number"))?;
        let is_open = object
            .get("is_open")
            .and_then(Value::as_bool)
            .ok_or_else(|| format!("gate segment {index} is_open must be a bool"))?;
        let on_grid = |value: f64| {
            let ticks = (value / DT).round();
            (ticks * DT - value).abs() <= 1e-9
        };
        if !start.is_finite()
            || !end.is_finite()
            || end <= start
            || start < 0.0
            || !on_grid(start)
            || !on_grid(end)
        {
            return Err(format!(
                "invalid gate segment {index}: start={start} end={end} open={is_open}"
            ));
        }
        if (start - expected_start).abs() > 1e-9 {
            return Err(format!(
                "gate segments must be contiguous from 0: expected start {expected_start}, got {start}"
            ));
        }
        expected_start = end;
        segments.push(GateSegment { start_s: start, end_s: end, is_open });
    }
    if !segments[0].is_open {
        return Err("gate plan must start open".into());
    }
    Ok(segments)
}

fn read_gate_plan(path: &Path) -> Result<Vec<GateSegment>, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("read gate plan: {e}"))?;
    let value: Value = serde_json::from_str(&raw).map_err(|e| format!("parse gate plan: {e}"))?;
    gate_plan_from_value(&value)
}

fn apply_gate(
    sim: &mut Simulator,
    targets: &BTreeMap<(i32, i32), f64>,
    is_open: bool,
) -> Result<u64, String> {
    let expected = i64::from(is_open);
    for &(edge, lane) in targets.keys() {
        let params = json!({"edgeId": edge, "laneId": lane, "isOpen": expected});
        match lane_api::dispatch("setLaneOpen", &params, sim).as_deref() {
            Some("设置车道开闭状态成功") => {}
            other => {
                return Err(format!("setLaneOpen ({edge},{lane},{is_open}) failed: {other:?}"));
            }
        }
        let query = json!({
            "edgeId": edge, "laneId": lane, "attributes": ["isOpen"]
        });
        let reply = lane_api::dispatch("getSingleLaneInfo", &query, sim)
            .ok_or_else(|| format!("getSingleLaneInfo ({edge},{lane}) not handled"))?;
        let parsed: Value = serde_json::from_str(&reply)
            .map_err(|error| format!("bad lane reply ({edge},{lane}): {error}"))?;
        let got = parsed
            .get("isOpen")
            .and_then(Value::as_i64)
            .ok_or_else(|| format!("missing isOpen readback ({edge},{lane})"))?;
        if got != expected {
            return Err(format!(
                "isOpen readback mismatch ({edge},{lane}): got {got}, expected {expected}"
            ));
        }
    }
    Ok(targets.len() as u64)
}

fn base_lane_speed(sim: &Simulator, edge: i32, lane: i32) -> f64 {
    sim.net()
        .roads
        .get(&edge)
        .and_then(|road| road.lane(lane))
        .map(|info| info.speed)
        .unwrap_or(30.0)
}

fn effective_cap_kmh(
    sim: &Simulator,
    mechanism: Mechanism,
    edge: i32,
    lane: i32,
    type_id: i32,
) -> Result<f64, String> {
    let type_cap = sim.type_max_speed(type_id).ok_or("missing type cap")?;
    Ok(match mechanism {
        Mechanism::Shared => type_cap * 3.6,
        Mechanism::Gate => base_lane_speed(sim, edge, lane).min(type_cap) * 3.6,
    })
}

fn shared_caps_are_base(sim: &Simulator, base_caps: &BTreeMap<i32, f64>) -> Result<bool, String> {
    for (type_id, base) in base_caps {
        let cap = sim
            .type_max_speed(*type_id)
            .ok_or_else(|| format!("missing type cap for type {type_id}"))?;
        if (cap - base).abs() > 1e-9 {
            return Ok(false);
        }
    }
    Ok(true)
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let [_, net_arg, plan_arg, mechanism_arg, targets_arg] = args.as_slice() else {
        return Err(
            "usage: vsl_ramp_matrix <network.xml> <plan.json> <shared|gate> <edge:lane,...>".into(),
        );
    };
    let mechanism = Mechanism::parse(mechanism_arg)?;
    let schedule = match mechanism {
        Mechanism::Shared => Schedule::Shared(read_schedule(Path::new(plan_arg))?),
        Mechanism::Gate => Schedule::Gate(read_gate_plan(Path::new(plan_arg))?),
    };
    let (mechanism_from_schedule, schedule) = schedule.into_parts();
    if mechanism_from_schedule != mechanism {
        return Err("schedule/mechanism mismatch".into());
    }
    if !schedule.ends_at_horizon() {
        return Err("schedule must end at 3600 seconds".into());
    }
    let net = load_network(Path::new(net_arg)).map_err(|error| format!("load network: {error}"))?;
    let base_caps: BTreeMap<i32, f64> = net
        .car_inputs
        .iter()
        .flat_map(|input| &input.vehicle_types)
        .map(|ty| (ty.id, ty.max_speed))
        .collect();
    let mut sim = Simulator::new(net, DT);
    if !sim.has_vsl_zone() {
        return Err("network has no VSL control zone".into());
    }
    let targets = parse_targets(&sim, targets_arg)?;
    if mechanism == Mechanism::Gate {
        if !targets.contains_key(&(GATE_EDGE, GATE_LANE)) {
            return Err(format!("gate mechanism requires target {GATE_EDGE}:{GATE_LANE}"));
        }
        if !schedule.starts_open() {
            return Err("gate plan must start open".into());
        }
    }

    let mut limit = match &schedule {
        Schedule::Shared(items) => items
            .first()
            .ok_or("schedule must contain at least one segment")?
            .limit_kmh,
        Schedule::Gate(_) => 108.0,
    };
    let mut gate_open = true;
    let mut queue = Vec::new();

    for window in 1..=WINDOW_COUNT {
        let end = window * 300;
        let start = end - 299;
        let (mut zone, mut latched, mut cap, mut over, mut close) =
            (0_u64, 0_u64, 0_u64, 0_u64, 0_u64);
        let (mut target, mut target_sum, mut target_cap, mut target_over) =
            (0_u64, 0_i64, 0_u64, 0_u64);
        let (mut merge, mut merge_sum, mut zone_sum) = (0_u64, 0_i64, 0_i64);
        let (mut waiting, mut vehicle_ticks, mut broadcasts, mut gate_writes) =
            (0_u64, 0_u64, 0_u64, 0_u64);
        let mut gate_closed_ticks = 0_u64;
        let (mut pending_sum, mut pending_peak) = (0_u64, 0_u32);
        let (mut queue_max, mut queue_sum) = (0.0_f64, 0.0_f64);
        let mut lanes: BTreeMap<(i32, i32), LaneStat> = BTreeMap::new();

        for tick in start..=end {
            let t = tick as f64 * DT;
            if tick == 1 {
                sim.step();
                match &schedule {
                    Schedule::Shared(_) => apply_rsu(&mut sim, limit)?,
                    Schedule::Gate(_) => {
                        gate_open = true;
                        gate_writes += apply_gate(&mut sim, &targets, gate_open)?;
                    }
                }
            } else {
                match &schedule {
                    Schedule::Shared(items) => {
                        for segment in items.iter().skip(1) {
                            if (t - (segment.start_s + DT)).abs() <= 1e-9 {
                                limit = segment.limit_kmh;
                                apply_rsu(&mut sim, limit)?;
                            }
                        }
                    }
                    Schedule::Gate(items) => {
                        for segment in items.iter().skip(1) {
                            if (t - (segment.start_s + DT)).abs() <= 1e-9 {
                                gate_open = segment.is_open;
                                gate_writes += apply_gate(&mut sim, &targets, gate_open)?;
                            }
                        }
                        if !gate_open {
                            gate_closed_ticks += 1;
                        }
                    }
                }
                sim.step();
            }
            let status = sim.rsu_status();
            match mechanism {
                Mechanism::Shared => {
                    if !status.has_target || (status.target_kmh - limit).abs() > 1e-9 {
                        return Err(format!("target mismatch at tick {tick}"));
                    }
                    if tick % WINDOWS_PER_SECOND == 0 {
                        if !status.has_broadcast
                            || (status.last_broadcast_kmh - limit).abs() > 1e-9
                            || (status.last_broadcast_time - tick as f64 * DT).abs() > 1e-5
                        {
                            return Err(format!("broadcast mismatch at tick {tick}"));
                        }
                        broadcasts += 1;
                    }
                }
                Mechanism::Gate => {
                    if status.has_target {
                        return Err(format!("gate mechanism wrote RSU target at tick {tick}"));
                    }
                    if status.has_broadcast {
                        return Err(format!("gate mechanism broadcast at tick {tick}"));
                    }
                    if sim.lane_open(GATE_EDGE, GATE_LANE) != gate_open {
                        return Err(format!("gate state mismatch at tick {tick}"));
                    }
                }
            }
            vehicle_ticks += sim.vehicle_count() as u64;
            let pending = sim.deferred_total();
            waiting += u64::from(pending);
            pending_sum += u64::from(pending);
            pending_peak = pending_peak.max(pending);
            queue.clear();
            record_queue(&mut queue, &sim, (tick as f64 * DT) as f32);
            let longest = queue
                .iter()
                .map(|row| row.queue_length as f64)
                .fold(0.0_f64, f64::max);
            queue_max = queue_max.max(longest);
            queue_sum += longest;

            for (id, state) in sim.vsl_vehicle_states() {
                let vehicle = &sim.vehicles()[&id];
                if !vehicle.speed.is_finite() || vehicle.speed < 0.0 {
                    return Err(format!("invalid speed at tick {tick}"));
                }
                if !state.on_road_phase {
                    continue;
                }
                let speed = (vehicle.speed * 1e6).round() as i64;
                let effective_kmh = effective_cap_kmh(
                    &sim,
                    mechanism,
                    vehicle.edge,
                    vehicle.lane,
                    vehicle.params.type_id,
                )?;
                let is_cap = (effective_kmh - limit).abs() < 1e-6;
                let is_over = vehicle.speed * 3.6 > limit + 1e-6;
                let is_close = state.leader_gap_m.is_some_and(|gap| gap < 10.0);
                if targets.contains_key(&(vehicle.edge, vehicle.lane)) {
                    target += 1;
                    target_sum += speed;
                    target_cap += u64::from(is_cap);
                    target_over += u64::from(is_over);
                }
                if vehicle.edge == 3 {
                    merge += 1;
                    merge_sum += speed;
                }
                if !state.in_control_zone {
                    continue;
                }
                zone += 1;
                zone_sum += speed;
                let latched_here = match mechanism {
                    Mechanism::Shared => state.latched,
                    Mechanism::Gate => false,
                };
                latched += u64::from(latched_here);
                cap += u64::from(is_cap);
                over += u64::from(is_over);
                close += u64::from(is_close);
                let entry = lanes.entry((vehicle.edge, vehicle.lane)).or_default();
                entry.count += 1;
                entry.sum += speed;
                entry.latched += u64::from(latched_here);
                entry.cap += u64::from(is_cap);
                entry.over += u64::from(is_over);
                entry.close += u64::from(is_close);
            }
        }
        let flows = |edge| {
            sim.time_exit_vehicle_travel_time(edge)
                .range(end as i64 - 299..=end as i64)
                .map(|(_, times)| times.len())
                .sum::<usize>()
        };
        let entered: u64 = sim.spawn_stats().per_road.values().map(|p| p.0).sum();
        let entered_road: Vec<_> = {
            let mut roads: Vec<_> = sim.spawn_stats().per_road.iter().collect();
            roads.sort_by_key(|(road, _)| **road);
            roads
                .into_iter()
                .map(|(road, p)| json!({"road": road, "entered": p.0, "blocked": p.1}))
                .collect()
        };
        let lane_rows: Vec<_> = lanes
            .iter()
            .map(|((edge, lane), stat)| {
                json!({
                    "edge": edge, "lane": lane, "count": stat.count, "sum": stat.sum,
                    "latched": stat.latched, "cap": stat.cap, "over": stat.over,
                    "close": stat.close
                })
            })
            .collect();
        let row = json!({
            "t": end / 10,
            "limit": limit,
            "mechanism": mechanism.name(),
            "rsu_target": sim.rsu_status().has_target,
            "broadcasts": broadcasts,
            "gate_writes": gate_writes,
            "gate_closed_ticks": gate_closed_ticks,
            "gate_open": sim.lane_open(GATE_EDGE, GATE_LANE),
            "shared_caps_base": shared_caps_are_base(&sim, &base_caps)?,
            "zone": zone, "zone_sum": zone_sum,
            "latched": latched, "cap": cap, "over": over, "close": close,
            "target": target, "target_sum": target_sum,
            "target_cap": target_cap, "target_over": target_over,
            "merge": merge, "merge_sum": merge_sum, "lanes": lane_rows,
            "flow": flows(3), "exits": flows(4), "entered": entered,
            "entered_road": entered_road, "remaining": sim.vehicle_count(),
            "pending": sim.deferred_total(), "pending_peak": pending_peak,
            "pending_mean": rounded(pending_sum as f64 / 300.0),
            "waiting": waiting, "vehicle_ticks": vehicle_ticks,
            "queue_max_m": rounded(queue_max),
            "queue_mean_m": rounded(queue_sum / 300.0)
        });
        println!("{row}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mechanism_parse_rejects_unknown() {
        assert!(Mechanism::parse("shared").is_ok());
        assert!(Mechanism::parse("gate").is_ok());
        assert!(Mechanism::parse("segment").is_err());
    }

    #[test]
    fn gate_plan_rejects_non_contiguous_and_closed_start() {
        let closed = json!({"segments": [
            {"start_s": 0.0, "end_s": 10.0, "is_open": false}
        ]});
        assert!(gate_plan_from_value(&closed).is_err());
        let gap = json!({"segments": [
            {"start_s": 0.0, "end_s": 10.0, "is_open": true},
            {"start_s": 11.0, "end_s": 20.0, "is_open": false}
        ]});
        assert!(gate_plan_from_value(&gap).is_err());
        let ok = json!({"segments": [
            {"start_s": 0.0, "end_s": 10.0, "is_open": true},
            {"start_s": 10.0, "end_s": 20.0, "is_open": false},
            {"start_s": 20.0, "end_s": 30.0, "is_open": true}
        ]});
        let parsed = gate_plan_from_value(&ok).unwrap();
        assert_eq!(parsed.len(), 3);
        assert!(!parsed[1].is_open);
    }
}
