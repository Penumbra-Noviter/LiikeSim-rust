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
use std::path::Path;

use liikesim_rs::network::load_network;
use liikesim_rs::sim::{Simulator, rsu_set_speed_limit};
use serde_json::json;

const DT: f64 = 0.1;

struct Segment {
    start_s: f64,
    end_s: f64,
    limit_kmh: f64,
}

fn read_schedule(path: &Path) -> Result<Vec<Segment>, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("read schedule: {e}"))?;
    let value: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("parse schedule: {e}"))?;
    let items = value
        .as_array()
        .or_else(|| value.get("segments").and_then(|v| v.as_array()))
        .ok_or("schedule must be a list or an object with a segments list")?;
    if items.is_empty() {
        return Err("schedule must contain at least one segment".into());
    }
    let mut segments = Vec::with_capacity(items.len());
    let mut expected_start = 0.0_f64;
    let float = |item: &serde_json::Value, key: &str| -> Result<f64, String> {
        item.get(key).and_then(|v| v.as_f64()).ok_or_else(|| format!("segment.{key} must be a number"))
    };
    for item in items {
        let start = float(item, "start_s")?;
        let end = float(item, "end_s")?;
        let limit = float(item, "limit_kmh")?;
        if !start.is_finite() || !end.is_finite() || !limit.is_finite()
            || limit < 0.0 || end <= start || (start / DT - (start / DT).round()).abs() * DT > 1e-9
            || (end / DT - (end / DT).round()).abs() * DT > 1e-9 || start < 0.0
        {
            return Err(format!("invalid segment start={start} end={end} limit={limit}"));
        }
        if (start - expected_start).abs() > 1e-9 {
            return Err(format!(
                "segments must be contiguous from 0: expected start {expected_start}, got {start}"
            ));
        }
        segments.push(Segment { start_s: start, end_s: end, limit_kmh: limit });
        expected_start = end;
    }
    Ok(segments)
}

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
    let mut ids: Vec<&str> = sim.vehicles().keys().map(String::as_str).collect();
    ids.sort_unstable();
    let mut vehicles = Vec::with_capacity(ids.len());
    for id in ids {
        let vehicle = sim.vehicles().get(id).ok_or("vehicle vanished")?;
        let (in_zone, latched, on_road, leader_gap_m) =
            sim.vsl_vehicle_state(id).ok_or("vehicle state missing")?;
        vehicles.push(json!({
            "id": id,
            "edge": vehicle.edge,
            "lane": vehicle.lane,
            "position": vehicle.pos,
            "speed_ms": vehicle.speed,
            "type_id": vehicle.params.type_id,
            "in_zone": in_zone,
            "latched": latched,
            "on_road_phase": on_road,
            "leader_gap_m": leader_gap_m,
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

    let mut active_segment = 0usize;
    let mut command_kmh = segments[0].limit_kmh;
    let set_limit = |sim: &mut Simulator, kmh: f64| -> Result<(), String> {
        let reply = rsu_set_speed_limit(sim, "RSU_1", Some(kmh));
        if reply == "设置RSU目标限速成功" { Ok(()) } else { Err(reply) }
    };
    for step in 1..=total_steps {
        let t = ((step as f64) * DT * 1e6).round() / 1e6;
        if step == 1 {
            sim.step();
            set_limit(&mut sim, command_kmh)?;
        } else {
            for (index, segment) in segments.iter().enumerate().skip(1) {
                if (t - (segment.start_s + DT)).abs() <= 1e-9 {
                    active_segment = index;
                    command_kmh = segment.limit_kmh;
                    set_limit(&mut sim, command_kmh)?;
                }
            }
            sim.step();
        }
        if step % sample_every == 0 {
            write_sample(&mut out, &sim, t, active_segment, command_kmh)?;
        }
    }
    out.flush().map_err(|e| format!("flush: {e}"))?;
    Ok(())
}
