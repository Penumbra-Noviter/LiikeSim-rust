//! highM demand-structure observer for the 0.5.0 phase-2 experiment.
//!
//! Runs a fixed 30 s-window plan or the existing 14/17 m/s hysteresis
//! feedback rule (180 s preheat, first control window fixed at 108 km/h) and
//! emits the same 30 s window fields as `vsl_states` plus cumulative per-road
//! entry counts from `spawn_stats`.
#[allow(dead_code)]
mod common;

use std::collections::BTreeMap;
use std::path::Path;

use common::{ScheduleRunner, Segment, DT};
use liikesim_rs::network::load_network;
use liikesim_rs::queue_stat::record_queue;
use liikesim_rs::sim::{try_rsu_set_speed_limit, Simulator};
use serde_json::{json, Value};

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

struct Feedback {
    preheat_s: f64,
    low_ms: f64,
    high_ms: f64,
    ladder: Vec<f64>,
    level: usize,
}

enum Mode {
    Schedule(ScheduleRunner),
    Feedback(Feedback),
}

fn parse_plan(path: &Path) -> Result<(Mode, f64), String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("read plan: {e}"))?;
    let value: Value = serde_json::from_str(&raw).map_err(|e| format!("parse plan: {e}"))?;
    let object = value.as_object().ok_or("plan must be a JSON object")?;
    let mode = object
        .get("mode")
        .and_then(Value::as_str)
        .ok_or("plan.mode must be a string")?;
    match mode {
        "schedule" => {
            if object.len() != 2 || !object.contains_key("segments") {
                return Err("schedule plan must have exactly mode and segments".into());
            }
            let items = object
                .get("segments")
                .and_then(Value::as_array)
                .ok_or("schedule.segments must be a list")?;
            if items.is_empty() {
                return Err("schedule must contain at least one segment".into());
            }
            let mut segments = Vec::with_capacity(items.len());
            let mut expected_start = 0.0_f64;
            for (index, item) in items.iter().enumerate() {
                let segment = item
                    .as_object()
                    .ok_or_else(|| format!("segment {index} must be an object"))?;
                if segment.len() != 3
                    || !segment.contains_key("start_s")
                    || !segment.contains_key("end_s")
                    || !segment.contains_key("limit_kmh")
                {
                    return Err(format!(
                        "segment {index} must have exactly start_s, end_s, limit_kmh"
                    ));
                }
                let number = |key: &str| -> Result<f64, String> {
                    segment
                        .get(key)
                        .and_then(Value::as_f64)
                        .ok_or_else(|| format!("segment.{key} must be a number"))
                };
                let start = number("start_s")?;
                let end = number("end_s")?;
                let limit = number("limit_kmh")?;
                let on_grid =
                    |value: f64| (value / DT).round().mul_add(DT, -value).abs() <= 1e-9;
                if !start.is_finite()
                    || !end.is_finite()
                    || !limit.is_finite()
                    || limit < 0.0
                    || end <= start
                    || start < 0.0
                    || !on_grid(start)
                    || !on_grid(end)
                {
                    return Err(format!(
                        "invalid segment {index}: start={start} end={end} limit={limit}"
                    ));
                }
                if (start - expected_start).abs() > 1e-9 {
                    return Err(format!(
                        "segments must be contiguous from 0: expected {expected_start}, got {start}"
                    ));
                }
                expected_start = end;
                segments.push(Segment {
                    start_s: start,
                    end_s: end,
                    limit_kmh: limit,
                });
            }
            if (expected_start - 3600.0).abs() > 1e-9 {
                return Err(format!("schedule must end at 3600, got {expected_start}"));
            }
            Ok((Mode::Schedule(ScheduleRunner::new(segments)?), 0.0))
        }
        "feedback" => {
            if object.len() != 6
                || !object.contains_key("preheat_s")
                || !object.contains_key("low_ms")
                || !object.contains_key("high_ms")
                || !object.contains_key("ladder_kmh")
                || !object.contains_key("initial_kmh")
            {
                return Err(
                    "feedback plan must have exactly mode, preheat_s, low_ms, high_ms, \
                     ladder_kmh, initial_kmh"
                        .into(),
                );
            }
            let number = |key: &str| -> Result<f64, String> {
                object
                    .get(key)
                    .and_then(Value::as_f64)
                    .ok_or_else(|| format!("feedback.{key} must be a number"))
            };
            let preheat_s = number("preheat_s")?;
            let low_ms = number("low_ms")?;
            let high_ms = number("high_ms")?;
            let initial_kmh = number("initial_kmh")?;
            if !preheat_s.is_finite()
                || preheat_s <= 0.0
                || preheat_s >= 3600.0
                || (preheat_s / DT - (preheat_s / DT).round()).abs() > 1e-9
                || !(low_ms > 0.0 && high_ms > low_ms && low_ms.is_finite() && high_ms.is_finite())
            {
                return Err("invalid feedback thresholds/preheat".into());
            }
            let ladder: Vec<f64> = object
                .get("ladder_kmh")
                .and_then(Value::as_array)
                .ok_or("feedback.ladder_kmh must be a list")?
                .iter()
                .map(|item| item.as_f64().ok_or("ladder entry must be a number".into()))
                .collect::<Result<_, String>>()?;
            if ladder.len() < 2
                || ladder.iter().any(|v| !v.is_finite() || *v < 0.0)
                || ladder.windows(2).any(|pair| pair[1] <= pair[0])
            {
                return Err("feedback.ladder_kmh must be strictly increasing non-negative".into());
            }
            let level = ladder
                .iter()
                .position(|v| *v == initial_kmh)
                .ok_or("initial_kmh must be in ladder_kmh")?;
            Ok((
                Mode::Feedback(Feedback {
                    preheat_s,
                    low_ms,
                    high_ms,
                    ladder,
                    level,
                }),
                108.0,
            ))
        }
        other => Err(format!("unknown plan.mode {other}")),
    }
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let [_, net, plan] = args.as_slice() else {
        return Err("usage: vsl_demand highM.xml plan.json".into());
    };
    let (mut mode, _) = parse_plan(Path::new(plan))?;
    let mut limit: f64 = match &mode {
        Mode::Schedule(runner) => runner.command_kmh(),
        Mode::Feedback(feedback) => feedback.ladder[feedback.level],
    };
    let mut sim = Simulator::new(load_network(Path::new(net)).map_err(|e| e.to_string())?, DT);
    let mut queue = Vec::new();
    for window in 1..=120 {
        let end = window * 300;
        let start = end - 299;
        let (mut zone, mut latched, mut cap, mut over, mut close) =
            (0_u64, 0_u64, 0_u64, 0_u64, 0_u64);
        let (mut merge, mut merge_sum, mut zone_sum) = (0_u64, 0_i64, 0_i64);
        let (mut waiting, mut vehicle_ticks, mut broadcasts) = (0_u64, 0_u64, 0_u64);
        let (mut pending_sum, mut pending_peak) = (0_u64, 0_u32);
        let (mut queue_max, mut queue_sum) = (0.0_f64, 0.0_f64);
        let mut lanes: BTreeMap<(i32, i32), LaneStat> = BTreeMap::new();
        for tick in start..=end {
            match &mut mode {
                Mode::Schedule(runner) => {
                    runner.step_tick(&mut sim, tick, tick as f64 / 10.0)?;
                    limit = runner.command_kmh();
                }
                Mode::Feedback(_) => {
                    if tick == 1 {
                        sim.step();
                        try_rsu_set_speed_limit(&mut sim, "RSU_1", Some(limit))
                            .map_err(|e| e.render())?;
                    } else {
                        if (tick - 1) % 300 == 0 {
                            try_rsu_set_speed_limit(&mut sim, "RSU_1", Some(limit))
                                .map_err(|e| e.render())?;
                        }
                        sim.step();
                    }
                }
            }
            let status = sim.rsu_status();
            if !status.has_target || status.target_kmh != limit {
                return Err(format!("target mismatch at {tick}"));
            }
            if tick % 10 == 0 {
                if !status.has_broadcast
                    || status.last_broadcast_kmh != limit
                    || (status.last_broadcast_time - tick as f64 / 10.0).abs() > 1e-5
                {
                    return Err(format!("broadcast mismatch at {tick}"));
                }
                broadcasts += 1;
            }
            vehicle_ticks += sim.vehicle_count() as u64;
            let pending = sim.deferred_total();
            waiting += u64::from(pending);
            pending_sum += u64::from(pending);
            pending_peak = pending_peak.max(pending);
            queue.clear();
            record_queue(&mut queue, &sim, (tick as f64 / 10.0) as f32);
            let longest = queue
                .iter()
                .map(|r| r.queue_length as f64)
                .fold(0.0_f64, f64::max);
            queue_max = queue_max.max(longest);
            queue_sum += longest;
            for (id, state) in sim.vsl_vehicle_states() {
                let v = &sim.vehicles()[&id];
                if !v.speed.is_finite() || v.speed < 0.0 {
                    return Err(format!("invalid speed at {tick}"));
                }
                if !state.on_road_phase {
                    continue;
                }
                let speed = (v.speed * 1e6).round() as i64;
                if v.edge == 3 {
                    merge += 1;
                    merge_sum += speed;
                }
                if state.in_control_zone {
                    zone += 1;
                    zone_sum += speed;
                    latched += u64::from(state.latched);
                    let shared = sim.type_max_speed(v.params.type_id).ok_or("missing type cap")?;
                    let is_cap = (shared * 3.6 - limit).abs() < 1e-6;
                    cap += u64::from(is_cap);
                    let is_over = v.speed * 3.6 > limit + 1e-6;
                    over += u64::from(is_over);
                    let is_close = state.leader_gap_m.is_some_and(|g| g < 10.0);
                    close += u64::from(is_close);
                    let entry = lanes.entry((v.edge, v.lane)).or_default();
                    entry.count += 1;
                    entry.sum += speed;
                    entry.latched += u64::from(state.latched);
                    entry.cap += u64::from(is_cap);
                    entry.over += u64::from(is_over);
                    entry.close += u64::from(is_close);
                }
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
            .map(|((edge, lane), s)| {
                json!({
                    "edge": edge, "lane": lane, "count": s.count, "sum": s.sum,
                    "latched": s.latched, "cap": s.cap, "over": s.over, "close": s.close
                })
            })
            .collect();
        println!(
            "{}",
            json!({
                "t": end / 10, "limit": limit, "broadcasts": broadcasts,
                "zone": zone, "zone_sum": zone_sum,
                "latched": latched, "cap": cap, "over": over, "close": close,
                "merge": merge, "merge_sum": merge_sum, "lanes": lane_rows,
                "flow": flows(3), "exits": flows(4), "entered": entered,
                "entered_road": entered_road, "remaining": sim.vehicle_count(),
                "pending": sim.deferred_total(), "pending_peak": pending_peak,
                "pending_mean": rounded(pending_sum as f64 / 300.0),
                "waiting": waiting, "vehicle_ticks": vehicle_ticks,
                "queue_max_m": rounded(queue_max),
                "queue_mean_m": rounded(queue_sum / 300.0)
            })
        );
        if let Mode::Feedback(feedback) = &mut mode {
            let t = end as f64 / 10.0;
            if t >= feedback.preheat_s + DT * 300.0 && t < 3600.0 {
                if merge > 0 {
                    let mean = merge_sum as f64 / (1e6 * merge as f64);
                    if mean < feedback.low_ms {
                        feedback.level = feedback.level.saturating_sub(1);
                    } else if mean > feedback.high_ms {
                        feedback.level = (feedback.level + 1).min(feedback.ladder.len() - 1);
                    }
                }
                limit = feedback.ladder[feedback.level];
            }
        }
    }
    Ok(())
}
