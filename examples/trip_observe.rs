//! Trip ledger and congestion observer (T-979).
//!
//! Runs a contiguous speed schedule over the Rust simulator and writes:
//! - `trips.jsonl`: one record per vehicle (entry/exit ticks, origin road,
//!   completed vs unfinished, in-network duration);
//! - `windows.jsonl`: 30 s windows with edge-4 exits/travel time, entered,
//!   remaining, vehicle seconds, pending vehicle seconds and queue length;
//! - `observer.json`: control-period aggregates (preheat, truncation, queue
//!   mean/p95/max, pending peak, vehicle seconds).
//!
//! ``vsl_trace`` is the 0.1 s per-vehicle VSL tool; this observer targets the
//! longer accounting run and does not record per-step VSL latch state.
//!
//! Usage: `trip_observe <net.xml> <schedule.json> <out_dir> [--preheat 180]
//!         [--max-s 3600] [--window 30] [--throughput-edge 4]`
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

use liikesim_rs::network::load_network;
use liikesim_rs::queue_stat::record_queue;
use liikesim_rs::sim::{Simulator, rsu_set_speed_limit};
use serde_json::json;

const DT: f64 = 0.1;

struct Segment {
    start_s: f64,
    end_s: f64,
    limit_kmh: f64,
}

struct TripState {
    entry_tick: usize,
    first_edge: i32,
    first_lane: i32,
    last_edge: i32,
    last_lane: i32,
    last_speed: f64,
    last_tick: usize,
}

fn read_schedule(path: &Path) -> Result<Vec<Segment>, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let value: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let items = value.as_array().or_else(|| value.get("segments").and_then(|v| v.as_array()))
        .ok_or("schedule must be a list or have segments")?;
    if items.is_empty() {
        return Err("empty schedule".into());
    }
    let mut segments = Vec::new();
    let mut expected = 0.0;
    let float = |item: &serde_json::Value, key: &str| -> Result<f64, String> {
        item.get(key).and_then(|v| v.as_f64()).ok_or_else(|| format!("segment.{key} missing"))
    };
    for item in items {
        let (start, end, limit) = (float(item, "start_s")?, float(item, "end_s")?,
                                   float(item, "limit_kmh")?);
        let grid = |v: f64| (v / DT - (v / DT).round()).abs() * DT <= 1e-9;
        if !start.is_finite() || !end.is_finite() || !limit.is_finite() || limit < 0.0
            || end <= start || start < 0.0 || !grid(start) || !grid(end)
            || (start - expected).abs() > 1e-9
        {
            return Err(format!("invalid/non-contiguous segment {start}..{end} @ {limit}"));
        }
        segments.push(Segment { start_s: start, end_s: end, limit_kmh: limit });
        expected = end;
    }
    Ok(segments)
}

fn p95(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let index = ((sorted.len() as f64 * 0.95).ceil() as usize).saturating_sub(1);
    sorted.get(index.min(sorted.len() - 1)).copied()
}

struct Window {
    start_s: f64,
    end_s: f64,
    entered: u32,
    vehicle_seconds: f64,
    pending_vehicle_seconds: f64,
    pending_peak: u32,
    queue: Vec<f64>,
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        return Err("usage: trip_observe <net> <schedule> <out_dir> [options]".into());
    }
    let mut preheat = 180.0_f64;
    let mut max_s = 3600.0_f64;
    let mut window_s = 30.0_f64;
    let mut edge = 4;
    let mut index = 4;
    while index < args.len() {
        if index + 1 >= args.len() {
            return Err(format!("missing value for option {}", args[index]));
        }
        let value = args[index + 1].clone();
        match args[index].as_str() {
            "--preheat" => preheat = value.parse().map_err(|_| "bad preheat")?,
            "--max-s" => max_s = value.parse().map_err(|_| "bad max-s")?,
            "--window" => window_s = value.parse().map_err(|_| "bad window")?,
            "--throughput-edge" => edge = value.parse().map_err(|_| "bad edge")?,
            other => return Err(format!("unknown option {other}")),
        }
        index += 2;
    }
    if preheat < DT || max_s <= preheat || max_s / DT > 200_000.0 {
        return Err("invalid preheat/max-s".into());
    }
    let window_ticks = (window_s / DT).round() as usize;
    let max_ticks = (max_s / DT).round() as usize;
    if window_ticks == 0 || (window_s / DT - window_ticks as f64).abs() > 1e-9
        || (preheat / DT - (preheat / DT).round()).abs() > 1e-9
        || max_ticks % window_ticks != 0
        || ((preheat / DT).round() as usize) % window_ticks != 0
    {
        return Err("preheat/max-s/window must align to DT and window ticks".into());
    }
    let out = Path::new(&args[3]);
    let segments = read_schedule(Path::new(&args[2]))?;
    if (segments.last().unwrap().end_s - max_s).abs() > 1e-9 {
        return Err("schedule end must equal --max-s".into());
    }
    std::fs::create_dir_all(out).map_err(|e| format!("create out: {e}"))?;
    for name in ["trips.jsonl", "windows.jsonl", "observer.json"] {
        if out.join(name).exists() {
            return Err(format!("refusing to overwrite {}", out.join(name).display()));
        }
    }
    let net = load_network(Path::new(&args[1])).map_err(|e| e.to_string())?;
    let mut sim = Simulator::new(net, DT);
    let mut active: HashMap<String, TripState> = HashMap::new();
    let mut trips: Vec<serde_json::Value> = Vec::new();
    let total_windows = max_ticks / window_ticks;
    let mut windows: Vec<serde_json::Value> = Vec::with_capacity(total_windows);
    let mut window = Window {
        start_s: 0.0, end_s: window_s, entered: 0, vehicle_seconds: 0.0,
        pending_vehicle_seconds: 0.0, pending_peak: 0, queue: Vec::with_capacity(window_ticks),
    };
    let mut queue = Vec::new();
    let mut active_segment = 0usize;
    let mut command = segments[0].limit_kmh;
    let mut control_queue: Vec<f64> = Vec::new();
    let mut control_vehicle_seconds = 0.0;
    let mut control_pending_seconds = 0.0;
    let mut control_pending_peak = 0u32;
    let mut trips_out = std::io::BufWriter::new(
        std::fs::File::create(out.join("trips.jsonl")).map_err(|e| e.to_string())?);
    let mut windows_out = std::io::BufWriter::new(
        std::fs::File::create(out.join("windows.jsonl")).map_err(|e| e.to_string())?);
    let set_limit = |sim: &mut Simulator, kmh: f64| -> Result<(), String> {
        let reply = rsu_set_speed_limit(sim, "RSU_1", Some(kmh));
        if reply == "设置RSU目标限速成功" { Ok(()) } else { Err(reply) }
    };
    for tick in 1..=max_ticks {
        let t = ((tick as f64) * DT * 1e6).round() / 1e6;
        if tick == 1 {
            sim.step();
            set_limit(&mut sim, command)?;
        } else {
            for (i, seg) in segments.iter().enumerate().skip(1) {
                if (t - (seg.start_s + DT)).abs() <= 1e-9 {
                    active_segment = i;
                    command = seg.limit_kmh;
                    set_limit(&mut sim, command)?;
                }
            }
            sim.step();
        }
        let current: Vec<(String, i32, i32, f64)> = sim.vehicles().iter()
            .map(|(id, v)| (id.clone(), v.edge, v.lane, v.speed)).collect();
        for (id, v_edge, v_lane, v_speed) in &current {
            if let Some(state) = active.get_mut(id) {
                state.last_edge = *v_edge;
                state.last_lane = *v_lane;
                state.last_speed = *v_speed;
                state.last_tick = tick;
            } else {
                active.insert(id.clone(), TripState {
                    entry_tick: tick, first_edge: *v_edge, first_lane: *v_lane,
                    last_edge: *v_edge, last_lane: *v_lane, last_speed: *v_speed,
                    last_tick: tick,
                });
                window.entered += 1;
            }
        }
        let present: std::collections::HashSet<&str> =
            current.iter().map(|(id, _, _, _)| id.as_str()).collect();
        let gone: Vec<String> = active.keys().filter(|id| !present.contains(id.as_str()))
            .cloned().collect();
        for id in gone {
            if let Some(state) = active.remove(&id) {
                trips.push(json!({
                    "vehicle_id": id,
                    "origin": if state.first_edge == 5
                        || (state.first_edge == 2 && state.first_lane == 3)
                        { "ramp" } else { "mainline" },
                    "first_edge": state.first_edge,
                    "entry_tick": state.entry_tick,
                    "entry_t_s": state.entry_tick as f64 * DT,
                    "exit_tick": tick,
                    "exit_t_s": t,
                    "completed": true,
                    "duration_s": (tick - state.entry_tick) as f64 * DT,
                    "last_edge": state.last_edge,
                    "last_lane": state.last_lane,
                    "last_speed_ms": state.last_speed,
                    "exited_throughput_edge": state.last_edge == edge,
                }));
            }
        }
        let count = sim.vehicles().len();
        window.vehicle_seconds += count as f64 * DT;
        let deferred = sim.deferred_total();
        window.pending_vehicle_seconds += deferred as f64 * DT;
        window.pending_peak = window.pending_peak.max(deferred);
        queue.clear();
        record_queue(&mut queue, &sim, t as f32);
        let longest = queue.iter().map(|r| r.queue_length as f64).fold(0.0, f64::max);
        window.queue.push(longest);
        if t > preheat + 1e-9 {
            control_vehicle_seconds += count as f64 * DT;
            control_pending_seconds += deferred as f64 * DT;
            control_pending_peak = control_pending_peak.max(deferred);
            control_queue.push(longest);
        }
        if tick % window_ticks == 0 {
            let end_tick = tick as i64;
            let times = sim.time_exit_vehicle_travel_time(edge);
            let mut exits = 0i64;
            let mut edge_s = 0.0f64;
            for (_, samples) in times.range((end_tick - window_ticks as i64 + 1)..=end_tick) {
                exits += samples.len() as i64;
                edge_s += samples.iter().sum::<f64>();
            }
            let queue_mean = if window.queue.is_empty() { None }
                else { Some(window.queue.iter().sum::<f64>() / window.queue.len() as f64) };
            let queue_p95 = p95(&window.queue);
            let queue_max = window.queue.iter().cloned().fold(None, |acc: Option<f64>, v| {
                Some(acc.map_or(v, |a| a.max(v)))
            });
            windows.push(json!({
                "start_s": window.start_s, "end_s": window.end_s,
                "exits": exits, "edge4_travel_time_sum_s": edge_s,
                "entered": window.entered, "remaining": count,
                "vehicle_seconds": window.vehicle_seconds,
                "pending_vehicle_seconds": window.pending_vehicle_seconds,
                "pending_peak": window.pending_peak,
                "queue_mean_m": queue_mean, "queue_p95_m": queue_p95,
                "queue_max_m": queue_max,
            }));
            writeln!(windows_out, "{}", windows.last().unwrap()).map_err(|e| e.to_string())?;
            window = Window {
                start_s: window.end_s, end_s: window.end_s + window_s, entered: 0,
                vehicle_seconds: 0.0, pending_vehicle_seconds: 0.0, pending_peak: 0,
                queue: Vec::with_capacity(window_ticks),
            };
        }
    }
    for (id, state) in active {
        trips.push(json!({
            "vehicle_id": id,
            "origin": if state.first_edge == 5 || (state.first_edge == 2 && state.first_lane == 3)
                { "ramp" } else { "mainline" },
            "first_edge": state.first_edge,
            "entry_tick": state.entry_tick,
            "entry_t_s": state.entry_tick as f64 * DT,
            "exit_tick": null,
            "exit_t_s": null,
            "completed": false,
            "duration_s": null,
            "last_edge": state.last_edge,
            "last_lane": state.last_lane,
            "last_speed_ms": state.last_speed,
            "exited_throughput_edge": false,
        }));
    }
    trips.sort_by(|a, b| {
        let ka = (a["entry_tick"].as_u64(), a["vehicle_id"].as_str());
        let kb = (b["entry_tick"].as_u64(), b["vehicle_id"].as_str());
        ka.cmp(&kb)
    });
    for trip in &trips {
        writeln!(trips_out, "{trip}").map_err(|e| e.to_string())?;
    }
    let queue_mean = if control_queue.is_empty() { None }
        else { Some(control_queue.iter().sum::<f64>() / control_queue.len() as f64) };
    let observer = json!({
        "schema_version": 1, "dt_s": DT, "preheat_s": preheat, "max_s": max_s,
        "window_s": window_s, "throughput_edge": edge, "active_segment": active_segment,
        "control_ticks": control_queue.len(),
        "vehicle_seconds_control": control_vehicle_seconds,
        "pending_vehicle_seconds": control_pending_seconds,
        "pending_peak": control_pending_peak,
        "queue_mean_m": queue_mean, "queue_p95_m": p95(&control_queue),
        "queue_max_m": control_queue.iter().cloned().fold(None, |acc: Option<f64>, v| {
            Some(acc.map_or(v, |a| a.max(v)))
        }),
    });
    std::fs::write(out.join("observer.json"),
                   serde_json::to_string_pretty(&observer).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(())
}
