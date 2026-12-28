//! highM control authority probe. Keep all 10 Hz phases of the shared type cap.
mod common;
use common::{DT, ScheduleRunner, read_schedule};
use liikesim_rs::{network::load_network, sim::Simulator};
use serde_json::json;
use std::path::Path;

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let [_, net, plan] = args.as_slice() else {
        return Err("usage: vsl_congestion highM.xml schedule.json".into());
    };
    let mut sim = Simulator::new(load_network(Path::new(net)).map_err(|e| e.to_string())?, DT);
    let mut runner = ScheduleRunner::new(read_schedule(Path::new(plan))?)?;
    for window in 1..=120 {
        let end = window * 300;
        let (mut zone, mut latched, mut cap, mut over, mut close) = (0, 0, 0, 0, 0);
        let (mut merge, mut merge_sum, mut zone_sum) = (0, 0_i64, 0_i64);
        let (mut waiting, mut vehicle_ticks, mut broadcasts) = (0, 0, 0);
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
            vehicle_ticks += sim.vehicle_count();
            waiting += sim.deferred_total();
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
                    latched += i32::from(state.latched);
                    let shared = sim.type_max_speed(v.params.type_id).ok_or("missing type cap")?;
                    cap += i32::from((shared * 3.6 - limit).abs() < 1e-6);
                    over += i32::from(v.speed * 3.6 > limit + 1e-6);
                    close += i32::from(state.leader_gap_m.is_some_and(|g| g < 10.0));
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
        println!(
            "{}",
            json!({
                "t":end/10, "limit":runner.command_kmh(), "segment":runner.active_segment(),
                "broadcasts":broadcasts, "zone":zone,"zone_sum":zone_sum, "latched":latched,
                "cap":cap,"over":over,"close":close,"merge":merge,"merge_sum":merge_sum,
                "flow":flows(3),"exits":flows(4),"entered":entered,"remaining":sim.vehicle_count(),
                "pending":sim.deferred_total(),"waiting":waiting,"vehicle_ticks":vehicle_ticks
            })
        );
    }
    Ok(())
}
