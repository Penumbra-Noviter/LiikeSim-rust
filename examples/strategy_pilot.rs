//! Window observations for benchmarks/vsl/strategy_pilot. One process per paired arm.
use liikesim_rs::network::load_network;
use liikesim_rs::sim::{Simulator, try_rsu_set_speed_limit};
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 4 {
        return Err(
            "usage: strategy_pilot <net> <highM|ramp_merging> <108|90|feedback|floor90>".into(),
        );
    }
    let (warmup, windows, merge, outlet) = match args[2].as_str() {
        "highM" => (1800, 114, 3, 4),
        "ramp_merging" => (1, 8, 2, 3),
        _ => return Err("unknown network".into()),
    };
    let ladder = [60, 70, 80, 90, 100, 108];
    let (mut level, floor): (usize, Option<usize>) = match args[3].as_str() {
        "90" => (3, None),
        "108" => (5, None),
        "feedback" => (5, Some(0)),
        "floor90" => (5, Some(3)),
        _ => return Err("unknown arm".into()),
    };
    let network = load_network(Path::new(&args[1])).map_err(|e| e.to_string())?;
    let mut sim = Simulator::new(network, 0.1);
    let mut entries = HashMap::new();
    let mut start = 0;
    let mut total_exits = 0;
    // Window zero keeps entry times for trips spanning the warmup boundary.
    for w in 0..=windows {
        let end = warmup + 300 * w;
        let kmh = if w == 0 { 108 } else { ladder[level] };
        if w > 0 {
            try_rsu_set_speed_limit(&mut sim, "RSU_1", Some(kmh as f64)).map_err(|e| e.render())?;
        }
        let (mut vehicle_ticks, mut waiting_ticks, mut trip_ticks) = (0, 0, 0);
        let (mut speed_sum, mut merge_sum, mut merge_n) = (0_i64, 0_i64, 0);
        let mut departures = 0;
        for tick in start + 1..=end {
            sim.step();
            if tick == 1 && warmup > 1 {
                try_rsu_set_speed_limit(&mut sim, "RSU_1", Some(108.0)).map_err(|e| e.render())?;
            }
            let vehicles = sim.vehicles();
            vehicle_ticks += vehicles.len();
            waiting_ticks += sim.deferred_total();
            entries.retain(|id, entered| {
                if vehicles.contains_key(id) {
                    return true;
                }
                departures += 1;
                trip_ticks += tick - *entered;
                false
            });
            for (id, v) in vehicles {
                if !entries.contains_key(id) {
                    entries.insert(id.clone(), tick);
                }
                if !v.speed.is_finite() || v.speed < 0.0 {
                    return Err(format!("invalid speed at tick {tick}"));
                }
                let speed = (v.speed * 1e6).round() as i64;
                speed_sum += speed;
                if v.edge == merge && v.conn.is_none() {
                    merge_sum += speed;
                    merge_n += 1;
                }
            }
        }
        let exits: usize = sim
            .time_exit_vehicle_travel_time(outlet)
            .range(start + 1..=end)
            .map(|(_, times)| times.len())
            .sum();
        total_exits += exits;
        let spawned: u64 = sim.spawn_stats().per_road.values().map(|pair| pair.0).sum();
        if exits != departures || spawned != (total_exits + sim.vehicle_count()) as u64 {
            return Err(format!("vehicle ledger mismatch at {end}"));
        }
        let mean = (merge_n > 0).then(|| merge_sum as f64 / (1e6 * merge_n as f64));
        println!(
            "{}",
            json!({
                "tick": end, "kmh": kmh, "merge_ms": mean, "vehicle_ticks": vehicle_ticks,
                "waiting_ticks": waiting_ticks, "trip_ticks": trip_ticks, "speed_sum_um_s": speed_sum,
                "exits": exits, "entered_total": spawned, "remaining": sim.vehicle_count(),
                "pending": sim.deferred_total()
            })
        );
        if let (true, Some(min_level)) = (w > 0, floor) {
            match mean {
                Some(speed) if speed < 14.0 => level = level.saturating_sub(1).max(min_level),
                Some(speed) if speed > 17.0 => level = (level + 1).min(ladder.len() - 1),
                _ => {}
            }
        }
        start = end;
    }
    Ok(())
}
