//! Replay the highM fixed-speed schedule. Output one JSON record per control window.
//! Only the runner decides whether the socket run and this replay agree.
use liikesim_rs::network::load_network;
use liikesim_rs::queue_stat::record_queue;
use liikesim_rs::sim::{Simulator, rsu_set_speed_limit};
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;

const WARM: usize = 1800;
const PERIOD: usize = 300;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        return Err("usage: vsl_observe highM.xml speed_kmh".into());
    }
    let target: u32 = args[2].parse().map_err(|_| "invalid speed")?;
    if !matches!(target, 60 | 70 | 80 | 90 | 100 | 108) {
        return Err("unknown speed".into());
    }
    let mut sim = Simulator::new(load_network(Path::new(&args[1]))?, 0.1);
    let mut starts: HashMap<String, usize> = HashMap::new();
    let mut queue = Vec::new();
    let mut q = Vec::with_capacity(PERIOD);
    let mut trips = Vec::new();
    let mut pending = 0_u64;
    let mut peak = 0;
    let mut entered = 0;
    let mut initial = 0;
    for tick in 1..=36000 {
        if tick == 1 || (tick > WARM && (tick - WARM - 1) % PERIOD == 0) {
            let speed = if tick == 1 { 108 } else { target };
            let msg = rsu_set_speed_limit(&mut sim, "RSU_1", Some(speed.into()));
            if msg != "设置RSU目标限速成功" {
                return Err(msg);
            }
        }
        sim.step();
        let cars = sim.vehicles();
        starts.retain(|id, start| {
            let present = cars.contains_key(id);
            if !present && tick > WARM {
                trips.push(tick - *start);
            }
            present
        });
        for id in cars.keys() {
            if !starts.contains_key(id) {
                starts.insert(id.clone(), tick);
                entered += 1;
            }
        }
        if tick <= WARM {
            initial = cars.len();
            entered = 0;
            continue;
        }
        queue.clear();
        record_queue(&mut queue, &sim, sim.current_time() as f32);
        let longest = queue
            .iter()
            .map(|r| r.queue_length as u32)
            .max()
            .ok_or("no queue lanes")?;
        q.push(longest);
        pending += u64::from(sim.deferred_total());
        peak = peak.max(sim.deferred_total());
        if tick % PERIOD != 0 {
            continue;
        }
        let end = tick as i64;
        let times = sim.time_exit_vehicle_travel_time(4);
        let mut count = 0;
        let mut sum = 0.0;
        for (_, samples) in times.range((end - PERIOD as i64 + 1)..=end) {
            count += samples.len();
            sum += samples.iter().sum::<f64>();
        }
        if count != trips.len() || initial + entered != count + cars.len() {
            return Err(format!("exit mass balance at tick {tick}"));
        }
        println!(
            "{}",
            json!({
                "end":tick / 10, "count":count, "edge_s":sum,
                "trip_ticks":trips.iter().sum::<usize>(), "entered":entered, "remaining":cars.len(),
                "pending_sum":pending, "pending_peak":peak, "pending_end":sim.deferred_total(),
                "lane_max_m":q
            })
        );
        initial = cars.len();
        entered = 0;
        trips.clear();
        q.clear();
        peak = 0;
        pending = 0;
    }
    Ok(())
}
