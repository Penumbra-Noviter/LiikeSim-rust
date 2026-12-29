//! highM state-window observer for the 0.5.0 phase-1 four-state experiment.
//!
//! Emits one JSON line per 30 s window with RSU command/broadcast checks,
//! control-zone and merge-road vehicle-step speed sums, per-lane zone stats
//! (connector-phase samples excluded via `on_road_phase`), edge 3/4 flow,
//! longest lane queue, entry backlog, vehicle seconds and entry-wait seconds.
mod common;

use std::collections::BTreeMap;
use std::path::Path;

use common::{read_schedule, ScheduleRunner, DT};
use liikesim_rs::network::load_network;
use liikesim_rs::queue_stat::record_queue;
use liikesim_rs::sim::Simulator;
use serde_json::json;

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

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let [_, net, plan] = args.as_slice() else {
        return Err("usage: vsl_states highM.xml schedule.json".into());
    };
    let mut sim = Simulator::new(load_network(Path::new(net)).map_err(|e| e.to_string())?, DT);
    let mut runner = ScheduleRunner::new(read_schedule(Path::new(plan))?)?;
    let mut queue = Vec::new();
    for window in 1..=120 {
        let end = window * 300;
        let (mut zone, mut latched, mut cap, mut over, mut close) = (0_u64, 0_u64, 0_u64, 0_u64, 0_u64);
        let (mut merge, mut merge_sum, mut zone_sum) = (0_u64, 0_i64, 0_i64);
        let (mut waiting, mut vehicle_ticks, mut broadcasts) = (0_u64, 0_u64, 0_u64);
        let (mut pending_sum, mut pending_peak) = (0_u64, 0_u32);
        let (mut queue_max, mut queue_sum) = (0.0_f64, 0.0_f64);
        let mut lanes: BTreeMap<(i32, i32), LaneStat> = BTreeMap::new();
        for tick in end - 299..=end {
            runner.step_tick(&mut sim, tick, tick as f64 / 10.0)?;
            let status = sim.rsu_status();
            let limit = runner.command_kmh();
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
            let longest = queue.iter().map(|r| r.queue_length as f64).fold(0.0_f64, f64::max);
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
                "t": end / 10, "limit": runner.command_kmh(), "segment": runner.active_segment(),
                "broadcasts": broadcasts, "zone": zone, "zone_sum": zone_sum,
                "latched": latched, "cap": cap, "over": over, "close": close,
                "merge": merge, "merge_sum": merge_sum, "lanes": lane_rows,
                "flow": flows(3), "exits": flows(4), "entered": entered,
                "remaining": sim.vehicle_count(), "pending": sim.deferred_total(),
                "pending_peak": pending_peak,
                "pending_mean": rounded(pending_sum as f64 / 300.0),
                "waiting": waiting, "vehicle_ticks": vehicle_ticks,
                "queue_max_m": rounded(queue_max),
                "queue_mean_m": rounded(queue_sum / 300.0)
            })
        );
    }
    Ok(())
}
