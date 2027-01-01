//! Replay a fixed-speed schedule on one network. Output one JSON record per control window.
//! Only the runner decides whether the socket run and this replay agree.
//!
//! Defaults reproduce the highM formal timing (180 s preheat, 30 s windows, 3600 s horizon,
//! `RSU_1`, exit edge 4). Overrides exist for other networks and frozen per-network timings;
//! the window selector and the mass-balance check keep the same semantics.
use liikesim_rs::network::load_network;
use liikesim_rs::queue_stat::record_queue;
use liikesim_rs::sim::{try_rsu_set_speed_limit, Simulator};
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;

const USAGE: &str = "usage: vsl_observe <net.xml> <speed_kmh> [--rsu-id ID] [--exit-edge N] \
[--warm TICKS] [--period TICKS] [--ticks N]";

/// 观察器参数。默认值与 highM 正式时序逐字段相同，改默认会破既有 114 窗对拍。
struct Opts {
    net: String,
    speed: u32,
    rsu_id: String,
    exit_edge: i32,
    warm: usize,
    period: usize,
    ticks: usize,
}

fn take_value(argv: &[String], index: usize, name: &str) -> Result<String, String> {
    argv.get(index + 1)
        .cloned()
        .ok_or_else(|| format!("{name} 缺少参数值\n{USAGE}"))
}

fn parse_args(argv: &[String]) -> Result<Opts, String> {
    let mut opts = Opts {
        net: String::new(),
        speed: 0,
        rsu_id: "RSU_1".to_string(),
        exit_edge: 4,
        warm: 1800,
        period: 300,
        ticks: 36000,
    };
    let mut positional: Vec<String> = Vec::new();
    let mut i = 0;
    while i < argv.len() {
        match argv[i].as_str() {
            "--rsu-id" => {
                opts.rsu_id = take_value(argv, i, "--rsu-id")?;
                i += 2;
            }
            "--exit-edge" => {
                opts.exit_edge = take_value(argv, i, "--exit-edge")?
                    .parse()
                    .map_err(|_| "--exit-edge 须为正整数".to_string())?;
                i += 2;
            }
            "--warm" => {
                opts.warm = take_value(argv, i, "--warm")?
                    .parse()
                    .map_err(|_| "--warm 须为正整数（tick 数）".to_string())?;
                i += 2;
            }
            "--period" => {
                opts.period = take_value(argv, i, "--period")?
                    .parse()
                    .map_err(|_| "--period 须为正整数（tick 数）".to_string())?;
                i += 2;
            }
            "--ticks" => {
                opts.ticks = take_value(argv, i, "--ticks")?
                    .parse()
                    .map_err(|_| "--ticks 须为正整数（tick 数）".to_string())?;
                i += 2;
            }
            other if other.starts_with("--") => return Err(format!("未知参数 {other}\n{USAGE}")),
            other => {
                positional.push(other.to_string());
                i += 1;
            }
        }
    }
    if positional.len() != 2 {
        return Err(USAGE.to_string());
    }
    opts.net = positional[0].clone();
    opts.speed = positional[1].parse().map_err(|_| "invalid speed".to_string())?;
    Ok(opts)
}

fn validate(opts: &Opts) -> Result<(), String> {
    if !matches!(opts.speed, 60 | 70 | 80 | 90 | 100 | 108) {
        return Err("unknown speed".into());
    }
    if opts.rsu_id.trim().is_empty() {
        return Err("--rsu-id 不能为空".into());
    }
    if opts.exit_edge <= 0 {
        return Err("--exit-edge 须为正整数".into());
    }
    if opts.warm == 0 || opts.period == 0 {
        return Err("--warm 与 --period 须为正整数".into());
    }
    if opts.ticks <= opts.warm {
        return Err("--ticks 必须大于 --warm".into());
    }
    if opts.ticks % opts.period != 0 {
        return Err("--ticks 必须是 --period 的整数倍（否则末尾出半个窗口）".into());
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let opts = parse_args(&argv)?;
    validate(&opts)?;
    let target = opts.speed;
    let mut sim = Simulator::new(load_network(Path::new(&opts.net))?, 0.1);
    let mut starts: HashMap<String, usize> = HashMap::new();
    let mut queue = Vec::new();
    let mut q = Vec::with_capacity(opts.period);
    let mut trips = Vec::new();
    let mut pending = 0_u64;
    let mut peak = 0;
    let mut entered = 0;
    let mut initial = 0;
    for tick in 1..=opts.ticks {
        if tick == 1 || (tick > opts.warm && (tick - opts.warm - 1) % opts.period == 0) {
            let speed = if tick == 1 { 108 } else { target };
            try_rsu_set_speed_limit(&mut sim, &opts.rsu_id, Some(speed.into()))
                .map_err(|error| error.render())?;
        }
        sim.step();
        let cars = sim.vehicles();
        starts.retain(|id, start| {
            let present = cars.contains_key(id);
            if !present && tick > opts.warm {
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
        if tick <= opts.warm {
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
        if tick % opts.period != 0 {
            continue;
        }
        let end = tick as i64;
        let times = sim.time_exit_vehicle_travel_time(opts.exit_edge);
        let mut count = 0;
        let mut sum = 0.0;
        for (_, samples) in times.range((end - opts.period as i64 + 1)..=end) {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn defaults_match_the_highm_formal_timing() {
        let opts = parse_args(&argv(&["net.xml", "108"])).expect("默认参数应可解析");
        assert_eq!((opts.warm, opts.period, opts.ticks), (1800, 300, 36000));
        assert_eq!((opts.rsu_id.as_str(), opts.exit_edge), ("RSU_1", 4));
        validate(&opts).expect("默认参数应通过校验");
    }

    #[test]
    fn overrides_are_parsed_and_accepted() {
        let opts = parse_args(&argv(&[
            "net.xml", "60", "--rsu-id", "RSU_2", "--exit-edge", "6", "--warm", "600",
            "--period", "300", "--ticks", "30000",
        ]))
        .expect("非默认参数应可解析");
        assert_eq!((opts.rsu_id.as_str(), opts.exit_edge), ("RSU_2", 6));
        assert_eq!((opts.warm, opts.period, opts.ticks), (600, 300, 30000));
        validate(&opts).expect("非默认参数应通过校验");
    }

    #[test]
    fn rejects_unknown_options_and_partial_windows() {
        assert!(parse_args(&argv(&["net.xml", "108", "--bogus"])).is_err());
        assert!(parse_args(&argv(&["net.xml"])).is_err(), "缺 speed 应拒绝");
        let partial = parse_args(&argv(&["net.xml", "108", "--ticks", "30100"])).unwrap();
        assert!(validate(&partial).is_err(), "ticks 非 period 整数倍应拒绝");
        let over = parse_args(&argv(&["net.xml", "108", "--warm", "36000"])).unwrap();
        assert!(validate(&over).is_err(), "warm 不小于 ticks 应拒绝");
        let bad_edge = parse_args(&argv(&["net.xml", "108", "--exit-edge", "0"])).unwrap();
        assert!(validate(&bad_edge).is_err());
    }
}
