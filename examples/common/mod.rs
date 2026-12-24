//! Shared schedule contract and stepping harness for VSL observation examples.
//!
//! The same strict schema is validated by Python producers before writing a run;
//! both Rust examples parse the JSON independently and apply RSU targets through
//! the typed `try_rsu_set_speed_limit` seam.
use std::path::Path;

use liikesim_rs::sim::{try_rsu_set_speed_limit, Simulator};
use serde_json::Value;

/// Base simulation step and schedule grid (seconds).
pub const DT: f64 = 0.1;
const DEFAULT_RSU_ID: &str = "RSU_1";

/// One contiguous schedule segment.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub start_s: f64,
    pub end_s: f64,
    pub limit_kmh: f64,
}

fn number(item: &Value, key: &str) -> Result<f64, String> {
    item.get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("segment.{key} must be a number"))
}

fn parse_segment(item: &Value, index: usize, expected_start: f64) -> Result<Segment, String> {
    let object = item.as_object().ok_or_else(|| format!("segment {index} must be an object"))?;
    if object.len() != 3
        || !object.contains_key("start_s")
        || !object.contains_key("end_s")
        || !object.contains_key("limit_kmh")
    {
        return Err(format!(
            "segment {index} must have exactly start_s, end_s, limit_kmh"
        ));
    }
    let start = number(item, "start_s")?;
    let end = number(item, "end_s")?;
    let limit = number(item, "limit_kmh")?;
    let on_grid = |value: f64| {
        let ticks = (value / DT).round();
        (ticks * DT - value).abs() <= 1e-9
    };
    if !start.is_finite() || !end.is_finite() || !limit.is_finite() || limit < 0.0
        || end <= start || start < 0.0 || !on_grid(start) || !on_grid(end)
    {
        return Err(format!("invalid segment {index}: start={start} end={end} limit={limit}"));
    }
    if (start - expected_start).abs() > 1e-9 {
        return Err(format!(
            "segments must be contiguous from 0: expected start {expected_start}, got {start}"
        ));
    }
    Ok(Segment { start_s: start, end_s: end, limit_kmh: limit })
}

/// Read and strictly validate a schedule JSON file.
pub fn read_schedule(path: &Path) -> Result<Vec<Segment>, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("read schedule: {e}"))?;
    let value: Value = serde_json::from_str(&raw).map_err(|e| format!("parse schedule: {e}"))?;
    let items = match &value {
        Value::Array(items) => items,
        Value::Object(object) => {
            if object.keys().any(|key| !matches!(key.as_str(), "segments" | "schema_version" | "sample_dt")) {
                return Err("schedule object has unknown keys".into());
            }
            object
                .get("segments")
                .and_then(Value::as_array)
                .ok_or("schedule must be a list or an object with a segments list")?
        }
        _ => return Err("schedule must be a list or an object with a segments list".into()),
    };
    if items.is_empty() {
        return Err("schedule must contain at least one segment".into());
    }
    let mut segments = Vec::with_capacity(items.len());
    let mut expected_start = 0.0;
    for (index, item) in items.iter().enumerate() {
        let segment = parse_segment(item, index, expected_start)?;
        expected_start = segment.end_s;
        segments.push(segment);
    }
    Ok(segments)
}

/// Apply one RSU target through the typed VSL command seam.
pub fn apply_rsu_limit(sim: &mut Simulator, kmh: f64) -> Result<(), String> {
    try_rsu_set_speed_limit(sim, DEFAULT_RSU_ID, Some(kmh)).map_err(|error| error.render())
}

/// Schedule stepping state shared by the observer examples.
pub struct ScheduleRunner {
    segments: Vec<Segment>,
    active_segment: usize,
    command_kmh: f64,
}

impl ScheduleRunner {
    pub fn new(segments: Vec<Segment>) -> Result<Self, String> {
        let command_kmh = segments
            .first()
            .ok_or("schedule must contain at least one segment")?
            .limit_kmh;
        Ok(Self { segments, active_segment: 0, command_kmh })
    }

    pub fn active_segment(&self) -> usize {
        self.active_segment
    }

    /// Used by `vsl_trace`; `trip_observe` compiles the same module without naming it.
    #[allow(dead_code)]
    pub fn command_kmh(&self) -> f64 {
        self.command_kmh
    }

    /// Advance one simulation step, applying segment changes at the same tick as
    /// the original observer examples (`tick == 1` applies after the first step).
    pub fn step_tick(&mut self, sim: &mut Simulator, tick: usize, t: f64) -> Result<(), String> {
        if tick == 1 {
            sim.step();
            return apply_rsu_limit(sim, self.command_kmh);
        }
        for (index, segment) in self.segments.iter().enumerate().skip(1) {
            if (t - (segment.start_s + DT)).abs() <= 1e-9 {
                self.active_segment = index;
                self.command_kmh = segment.limit_kmh;
                apply_rsu_limit(sim, self.command_kmh)?;
            }
        }
        sim.step();
        Ok(())
    }
}
