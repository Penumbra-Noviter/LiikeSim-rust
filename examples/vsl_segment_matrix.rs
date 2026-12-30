//! Segment-differentiated lane-speed-limit confirmation-matrix observer (0.5.0 phase 3 candidate 2).
//!
//! Usage: `vsl_segment_matrix <network.xml> <plan.json> <shared|segment> <edge:lane,...>`
//!
//! `shared` applies RSU targets through `try_rsu_set_speed_limit` at the standard
//! schedule ticks. `segment` never writes RSU/shared type caps; it applies the
//! same schedule limits to the named `(edge, lane)` targets through the existing
//! `setLaneSpeedLimit` protocol handler, leaving all other lanes at their XML
//! default. Output is 120 JSON window lines.

#[allow(dead_code)]
mod common;

use std::collections::BTreeMap;
use std::path::Path;

use common::{read_schedule, DT};
use liikesim_rs::lane_api;
use liikesim_rs::network::load_network;
use liikesim_rs::queue_stat::record_queue;
use liikesim_rs::sim::{try_rsu_set_speed_limit, Simulator};
use serde_json::{json, Value};

const WINDOW_COUNT: usize = 120;
const WINDOWS_PER_SECOND: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mechanism {
    Shared,
    Segment,
}

impl Mechanism {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "shared" => Ok(Self::Shared),
            "segment" => Ok(Self::Segment),
            other => Err(format!("unknown mechanism {other:?}; expected shared or segment")),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Segment => "segment",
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

fn apply_segment(
    sim: &mut Simulator,
    targets: &BTreeMap<(i32, i32), f64>,
    limit_kmh: f64,
) -> Result<u64, String> {
    let limit_ms = limit_kmh / 3.6;
    for &(edge, lane) in targets.keys() {
        let params = json!({"edgeId": edge, "laneId": lane, "speedLimit": limit_ms});
        match lane_api::dispatch("setLaneSpeedLimit", &params, sim).as_deref() {
            Some("设置车道限速成功") => {}
            other => {
                return Err(format!(
                    "setLaneSpeedLimit ({edge},{lane}) failed: {other:?}"
                ));
            }
        }
        let query = json!({
            "edgeId": edge, "laneId": lane, "attributes": ["speedLimit"]
        });
        let reply = lane_api::dispatch("getSingleLaneInfo", &query, sim)
            .ok_or_else(|| format!("getSingleLaneInfo ({edge},{lane}) not handled"))?;
        let parsed: Value = serde_json::from_str(&reply)
            .map_err(|error| format!("bad lane reply ({edge},{lane}): {error}"))?;
        let got = parsed
            .get("speedLimit")
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("missing speedLimit readback ({edge},{lane})"))?;
        if (got - limit_ms).abs() > 1e-3 {
            return Err(format!(
                "speedLimit readback mismatch ({edge},{lane}): got {got}, expected {limit_ms}"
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
    targets: &BTreeMap<(i32, i32), f64>,
    limit_kmh: f64,
    edge: i32,
    lane: i32,
    type_id: i32,
) -> Result<f64, String> {
    let type_cap = sim.type_max_speed(type_id).ok_or("missing type cap")?;
    Ok(match mechanism {
        Mechanism::Shared => type_cap * 3.6,
        Mechanism::Segment => {
            let lane_limit = if targets.contains_key(&(edge, lane)) {
                limit_kmh / 3.6
            } else {
                base_lane_speed(sim, edge, lane)
            };
            lane_limit.min(type_cap) * 3.6
        }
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
            "usage: vsl_segment_matrix <network.xml> <plan.json> <shared|segment> <edge:lane,...>"
                .into(),
        );
    };
    let mechanism = Mechanism::parse(mechanism_arg)?;
    let segments = read_schedule(Path::new(plan_arg))?;
    if (segments.last().map(|s| s.end_s).unwrap_or(0.0) - 3600.0).abs() > 1e-9 {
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

    let mut limit = segments
        .first()
        .ok_or("schedule must contain a segment")?
        .limit_kmh;
    let mut queue = Vec::new();

    for window in 1..=WINDOW_COUNT {
        let end = window * 300;
        let start = end - 299;
        let (mut zone, mut latched, mut cap, mut over, mut close) =
            (0_u64, 0_u64, 0_u64, 0_u64, 0_u64);
        let (mut target, mut target_sum, mut target_cap, mut target_over) = (0_u64, 0_i64, 0_u64, 0_u64);
        let (mut merge, mut merge_sum, mut zone_sum) = (0_u64, 0_i64, 0_i64);
        let (mut waiting, mut vehicle_ticks, mut broadcasts, mut segment_writes) =
            (0_u64, 0_u64, 0_u64, 0_u64);
        let (mut pending_sum, mut pending_peak) = (0_u64, 0_u32);
        let (mut queue_max, mut queue_sum) = (0.0_f64, 0.0_f64);
        let mut lanes: BTreeMap<(i32, i32), LaneStat> = BTreeMap::new();

        for tick in start..=end {
            let t = tick as f64 * DT;
            if tick == 1 {
                sim.step();
                match mechanism {
                    Mechanism::Shared => apply_rsu(&mut sim, limit)?,
                    Mechanism::Segment => {
                        segment_writes += apply_segment(&mut sim, &targets, limit)?;
                    }
                }
            } else {
                for segment in segments.iter().skip(1) {
                    if (t - (segment.start_s + DT)).abs() <= 1e-9 {
                        limit = segment.limit_kmh;
                        match mechanism {
                            Mechanism::Shared => apply_rsu(&mut sim, limit)?,
                            Mechanism::Segment => {
                                segment_writes += apply_segment(&mut sim, &targets, limit)?;
                            }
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
                Mechanism::Segment => {
                    if status.has_target {
                        return Err(format!("segment mechanism wrote RSU target at tick {tick}"));
                    }
                    if status.has_broadcast {
                        return Err(format!("segment mechanism broadcast at tick {tick}"));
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
                    &targets,
                    limit,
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
                    Mechanism::Segment => false,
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
                .map(|(road, p)| json!({"road": road, "entered": p.0}))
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
            "segment_writes": segment_writes,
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
        assert!(Mechanism::parse("segment").is_ok());
        assert!(Mechanism::parse("other").is_err());
    }
}
