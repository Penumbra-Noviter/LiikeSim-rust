//! Per-vehicle VSL diagnostic trace (T-977).
//!
//! Runs a deterministic highM schedule over the Rust simulator and emits one
//! JSON line per sample with RSU command/broadcast status plus per-vehicle
//! zone membership, latch (apply) state, road phase, speed and leader gap.
//! This is an observation tool: it caches no product state and uses the same
//! `Simulator` dynamics and seed environment as the socket server.
//!
//! Usage:
//! `vsl_trace <net.xml> <schedule.json> <out.jsonl> [--sample-dt 0.1]`
mod common;

use std::collections::HashMap;
use std::path::Path;

use common::{read_schedule, ScheduleRunner, DT};
use liikesim_rs::network::load_network;
use liikesim_rs::sim::{Simulator, VslVehicleState};
use serde_json::json;

fn parse_args() -> Result<(std::path::PathBuf, std::path::PathBuf, std::path::PathBuf, f64), String> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 || args.len() > 6 {
        return Err(
            "usage: vsl_trace <net.xml> <schedule.json> <out.jsonl> [--sample-dt 0.1]".into(),
        );
    }
    let mut sample_dt = DT;
    let mut index = 4;
    while index < args.len() {
        if args[index] != "--sample-dt" || index + 1 >= args.len() {
            return Err("unknown argument; expected --sample-dt <seconds>".into());
        }
        sample_dt = args[index + 1]
            .parse::<f64>()
            .map_err(|_| "invalid sample-dt".to_string())?;
        index += 2;
    }
    if !sample_dt.is_finite() || sample_dt < DT {
        return Err("sample-dt must be a finite number >= 0.1".into());
    }
    let every = (sample_dt / DT).round();
    if (every * DT - sample_dt).abs() > 1e-9 {
        return Err("sample-dt must be a multiple of 0.1s".into());
    }
    Ok((
        Path::new(&args[1]).to_path_buf(),
        Path::new(&args[2]).to_path_buf(),
        Path::new(&args[3]).to_path_buf(),
        sample_dt,
    ))
}

fn write_sample(
    out: &mut impl std::io::Write,
    sim: &Simulator,
    t: f64,
    active_segment: usize,
    command_kmh: f64,
) -> Result<(), String> {
    let status = sim.rsu_status();
    let states: HashMap<String, VslVehicleState> =
        sim.vsl_vehicle_states().into_iter().collect();
    let mut ids: Vec<&str> = sim.vehicles().keys().map(String::as_str).collect();
    ids.sort_unstable();
    let mut vehicles = Vec::with_capacity(ids.len());
    for id in ids {
        let vehicle = sim.vehicles().get(id).ok_or("vehicle vanished")?;
        let state = states.get(id).ok_or("vehicle state missing")?;
        vehicles.push(json!({
            "id": id,
            "edge": vehicle.edge,
            "lane": vehicle.lane,
            "position": vehicle.pos,
            "speed_ms": vehicle.speed,
            "type_id": vehicle.params.type_id,
            "in_zone": state.in_control_zone,
            "latched": state.latched,
            "on_road_phase": state.on_road_phase,
            "leader_gap_m": state.leader_gap_m,
            "type_cap_ms": sim.type_max_speed(vehicle.params.type_id),
        }));
    }
    let record = json!({
        "type": "sample",
        "t_s": t,
        "segment": active_segment,
        "command_kmh": command_kmh,
        "rsu": {
            "has_target": status.has_target,
            "target_kmh": status.target_kmh,
            "has_broadcast": status.has_broadcast,
            "last_broadcast_kmh": status.last_broadcast_kmh,
            "last_broadcast_time": status.last_broadcast_time,
        },
        "vehicles": vehicles,
    });
    writeln!(out, "{record}").map_err(|e| format!("write sample: {e}"))
}

fn main() -> Result<(), String> {
    let (net_path, schedule_path, out_path, sample_dt) = parse_args()?;
    if out_path.exists() {
        return Err(format!("refusing to overwrite {out_path:?}"));
    }
    let segments = read_schedule(&schedule_path)?;
    let end_s = segments.last().map(|s| s.end_s).unwrap_or(0.0);
    let total_steps = (end_s / DT).round() as usize;
    let sample_every = (sample_dt / DT).round() as usize;
    let net = load_network(&net_path).map_err(|e| format!("load network: {e}"))?;
    let road2_length_m = net.roads.get(&2).map(|road| road.length);
    let mut sim = Simulator::new(net, DT);
    let meta = json!({
        "type": "meta", "schema_version": 1, "net": net_path.to_string_lossy(),
        "dt_s": DT, "sample_dt_s": sample_dt, "end_s": end_s, "road2_length_m": road2_length_m,
        "segments": segments.iter().map(|s| json!({
            "start_s": s.start_s, "end_s": s.end_s, "limit_kmh": s.limit_kmh
        })).collect::<Vec<_>>(),
    });
    let file = std::fs::File::create(&out_path).map_err(|e| format!("create out: {e}"))?;
    let mut out = std::io::BufWriter::new(file);
    use std::io::Write;
    writeln!(out, "{meta}").map_err(|e| format!("write meta: {e}"))?;

    let mut runner = ScheduleRunner::new(segments.clone())?;
    for step in 1..=total_steps {
        let t = ((step as f64) * DT * 1e6).round() / 1e6;
        runner.step_tick(&mut sim, step, t)?;
        if step % sample_every == 0 {
            write_sample(&mut out, &sim, t, runner.active_segment(), runner.command_kmh())?;
        }
    }
    out.flush().map_err(|e| format!("flush: {e}"))?;
    Ok(())
}
