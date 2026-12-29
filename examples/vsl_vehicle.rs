//! ADR-43 highM 单回合开发对照，粘性共享臂只跳过出区时的车型上限恢复，
//! 控制区限定共享臂保持共享表机制不变、只让区外车辆回退车型基础上限。
//!
//! 五臂从起点施加各自动作，统计 (preheat, end] 内的在网与待入车秒及路段 4 出口。
//! 沿用旧样本步后控制区判据（含连接器）。上限覆盖仅表示表值命中，跟驰仍可超限。
//!
//! 用法：`vsl_vehicle <network.xml> <end_seconds> [preheat_seconds]`

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use liikesim_rs::network::{Network, load_network};
use liikesim_rs::sim::{SimConfig, Simulator, WirelessMode, try_rsu_set_speed_limit};
use serde_json::{Value, json};

const DT: f64 = 0.1;
const LIMIT_KMH: f64 = 60.0;
const DEFAULT_PREHEAT_S: f64 = 180.0;

#[derive(Clone, Copy)]
enum Arm {
    Fixed108,
    SharedVsl,
    StickySharedVsl,
    VehicleVsl,
    ZoneBoundedSharedVsl,
}

impl Arm {
    fn target(self) -> f64 {
        match self {
            Self::Fixed108 => 108.0,
            _ => LIMIT_KMH,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Fixed108 => "fixed108",
            Self::SharedVsl => "shared_vsl",
            Self::StickySharedVsl => "sticky_shared_vsl",
            Self::VehicleVsl => "vehicle_vsl",
            Self::ZoneBoundedSharedVsl => "zone_bounded_shared_vsl",
        }
    }
}

#[derive(Default)]
struct ArmMetrics {
    name: &'static str,
    vehicle_ticks: u64,
    pending_ticks: u64,
    outside_shared_60_samples: u64,
    outside_effective_60_samples: u64,
    first_shared_cap_tick: Option<usize>,
    shared_restore_count: u64,
    zone_speed_sum_ms: f64,
    zone_samples: u64,
    active_speed_sum_ms: f64,
    active_samples: u64,
    effective_speed_sum_ms: f64,
    effective_samples: u64,
    effective_over_limit_samples: u64,
    effective_free_proxy_samples: u64,
    effective_follow_proxy_samples: u64,
    latched_without_effective_samples: u64,
    type_cap_sum_kmh: f64,
    request_count: u64,
    requested_vehicle_count: usize,
    apply_count: u64,
    clear_count: u64,
    exits: u64,
    exits_total: u64,
    initial_vehicles: usize,
    entered_before: u64,
    entered: u64,
    remaining_vehicles: usize,
    pending_end: u32,
    shared_caps_unchanged: Option<bool>,
}

impl ArmMetrics {
    fn finish(self, target: f64) -> Value {
        let cost_s = (self.vehicle_ticks + self.pending_ticks) as f64 / 10.0;
        let outside = self.vehicle_ticks - self.zone_samples;
        let zone_speed_mean_ms =
            (self.zone_samples > 0).then_some(self.zone_speed_sum_ms / self.zone_samples as f64);
        let active_speed_mean_ms = (self.active_samples > 0)
            .then_some(self.active_speed_sum_ms / self.active_samples as f64);
        let active_fraction = (self.zone_samples > 0)
            .then_some(self.active_samples as f64 / self.zone_samples as f64);
        let effective_speed_mean_ms = (self.effective_samples > 0)
            .then_some(self.effective_speed_sum_ms / self.effective_samples as f64);
        let effective_fraction = (self.zone_samples > 0)
            .then_some(self.effective_samples as f64 / self.zone_samples as f64);
        let effective_over_limit_fraction = (self.effective_samples > 0)
            .then_some(self.effective_over_limit_samples as f64 / self.effective_samples as f64);
        let type_cap_mean_kmh =
            (self.zone_samples > 0).then(|| self.type_cap_sum_kmh / self.zone_samples as f64);
        json!({
            "arm": self.name,
            "target_kmh": target,
            "cost_s": cost_s,
            "vehicle_seconds": self.vehicle_ticks as f64 / 10.0,
            "entry_waiting_vehicle_seconds": self.pending_ticks as f64 / 10.0,
            "zone_vehicle_seconds": self.zone_samples as f64 / 10.0,
            "outside_vehicle_seconds": outside as f64 / 10.0,
            "outside_shared_60_samples": self.outside_shared_60_samples,
            "outside_shared_60_fraction": (outside > 0).then(|| self.outside_shared_60_samples as f64 / outside as f64),
            "outside_effective_60_samples": self.outside_effective_60_samples,
            "outside_effective_60_fraction": (outside > 0).then(|| self.outside_effective_60_samples as f64 / outside as f64),
            "first_shared_cap_tick": self.first_shared_cap_tick,
            "shared_restore_count": self.shared_restore_count,
            "exits_edge4": self.exits,
            "exits_edge4_total": self.exits_total,
            "initial_vehicles": self.initial_vehicles,
            "entered_control": self.entered - self.entered_before,
            "entered": self.entered,
            "remaining_vehicles": self.remaining_vehicles,
            "pending_end": self.pending_end,
            "zone_speed_mean_ms": zone_speed_mean_ms,
            "zone_samples": self.zone_samples,
            "effective_samples": self.effective_samples,
            "active_speed_mean_ms": active_speed_mean_ms,
            "active_fraction": active_fraction,
            "effective_speed_mean_ms": effective_speed_mean_ms,
            "effective_fraction": effective_fraction,
            "effective_over_limit_fraction": effective_over_limit_fraction,
            "effective_free_proxy_samples": self.effective_free_proxy_samples,
            "effective_follow_proxy_samples": self.effective_follow_proxy_samples,
            "latched_without_effective_samples": self.latched_without_effective_samples,
            "type_cap_mean_kmh": type_cap_mean_kmh,
            "request_count": self.request_count,
            "requested_vehicle_count": self.requested_vehicle_count,
            "apply_count": self.apply_count,
            "clear_count": self.clear_count,
            "shared_caps_unchanged": self.shared_caps_unchanged,
        })
    }
}

fn parse_args() -> Result<(std::path::PathBuf, f64, f64), String> {
    let args: Vec<String> = std::env::args().collect();
    if !(3..=4).contains(&args.len()) {
        return Err("usage: vsl_vehicle <network.xml> <end_seconds> [preheat_seconds]".into());
    }
    let end_s = args[2]
        .parse::<f64>()
        .map_err(|_| "end_seconds must be a finite number".to_string())?;
    let preheat_s = args
        .get(3)
        .map(|value| value.parse::<f64>())
        .transpose()
        .map_err(|_| "preheat_seconds must be a finite number".to_string())?
        .unwrap_or(DEFAULT_PREHEAT_S);
    if !end_s.is_finite()
        || end_s <= 0.0
        || !preheat_s.is_finite()
        || preheat_s < 0.0
        || preheat_s >= end_s
    {
        return Err("require finite end_seconds > preheat_seconds >= 0".into());
    }
    if [end_s, preheat_s].iter().any(|s| (s * 10.0).fract() != 0.0) || end_s > 20_000.0 {
        return Err("times must be aligned to 0.1 s with end <= 20000 s".into());
    }
    Ok((Path::new(&args[1]).to_path_buf(), end_s, preheat_s))
}

fn entered(sim: &Simulator) -> u64 {
    sim.spawn_stats()
        .per_road
        .values()
        .map(|entry| entry.0)
        .sum()
}

fn run_arm(net: &Network, arm: Arm, end_s: f64, preheat_s: f64) -> Result<Value, String> {
    let mut sim = Simulator::new_with_config(net.clone(), DT, &SimConfig::default());
    if sim.wireless_mode() != WirelessMode::Ideal {
        return Err(format!(
            "research sample requires ideal, got {:?}",
            sim.wireless_mode()
        ));
    }
    if !sim.has_vsl_zone() {
        return Err("network has no VSL control zone".into());
    }
    let target = arm.target();
    if !matches!(arm, Arm::VehicleVsl) {
        try_rsu_set_speed_limit(&mut sim, "RSU_1", Some(target))
            .map_err(|error| format!("set shared VSL: {error:?}"))?;
    }
    if matches!(arm, Arm::StickySharedVsl) {
        sim.enable_research_sticky_shared_vsl()
            .map_err(|error| format!("set sticky shared VSL: {error:?}"))?;
    }
    if matches!(arm, Arm::ZoneBoundedSharedVsl) {
        sim.enable_research_zone_bounded_shared_vsl()
            .map_err(|error| format!("set zone-bounded shared VSL: {error:?}"))?;
    }

    let total_steps = (end_s / DT).round() as usize;
    let preheat_ticks = (preheat_s / DT).round() as usize;
    let mut metrics = ArmMetrics {
        name: arm.name(),
        ..ArmMetrics::default()
    };
    let mut requested = BTreeSet::new();
    let mut previous_active = BTreeSet::new();
    let base_caps: BTreeMap<_, _> = net
        .car_inputs
        .iter()
        .flat_map(|input| &input.vehicle_types)
        .map(|ty| (ty.id, ty.max_speed))
        .collect();
    let mut shared_caps = base_caps.clone();

    for step in 1..=total_steps {
        if matches!(arm, Arm::VehicleVsl) {
            for (id, state) in sim.vsl_vehicle_states() {
                if !state.in_control_zone || requested.contains(&id) {
                    continue;
                }
                sim.try_set_research_vehicle_vsl_limit(&id, Some(target))
                    .map_err(|error| format!("set vehicle VSL for {id}: {error:?}"))?;
                requested.insert(id);
                metrics.request_count += 1;
            }
        }

        sim.step();
        if step % 10 == 0 && !matches!(arm, Arm::VehicleVsl) {
            let status = sim.rsu_status();
            if !status.has_broadcast
                || status.last_broadcast_kmh != target
                || status.last_broadcast_time != sim.current_time()
            {
                return Err(format!("{} broadcast mismatch at {step}", arm.name()));
            }
        }
        // 同步清出又有新车进区时，车型表在动力学读取前已重写，只统计步末可见的恢复。
        for (&ty, prior) in &mut shared_caps {
            let cap = sim.type_max_speed(ty).ok_or("missing shared cap")?;
            if matches!(arm, Arm::VehicleVsl) && cap != *prior {
                return Err(format!("vehicle arm changed type {ty} at tick {step}"));
            }
            if cap == target / 3.6 {
                metrics.first_shared_cap_tick.get_or_insert(step);
            } else if *prior == target / 3.6 && step > preheat_ticks {
                metrics.shared_restore_count += 1;
            }
            *prior = cap;
        }
        let exits = sim
            .time_exit_vehicle_travel_time(4)
            .get(&(step as i64))
            .map_or(0, |v| v.len() as u64);
        metrics.exits_total += exits;
        if entered(&sim) != metrics.exits_total + sim.vehicle_count() as u64 {
            return Err(format!("{} edge 4 ledger mismatch at {step}", arm.name()));
        }
        if step == preheat_ticks {
            metrics.initial_vehicles = sim.vehicle_count();
            metrics.entered_before = entered(&sim);
            previous_active = sim
                .vsl_vehicle_states()
                .into_iter()
                .filter_map(|(id, state)| (state.in_control_zone && state.latched).then_some(id))
                .collect();
        }
        if step <= preheat_ticks {
            continue;
        }
        metrics.exits += exits;

        let mut active_ids = BTreeSet::new();
        for (id, state) in sim.vsl_vehicle_states() {
            let vehicle = &sim.vehicles()[&id];
            let cap_kmh = shared_caps[&vehicle.params.type_id] * 3.6;
            if !state.in_control_zone {
                let table_is_target = (cap_kmh - LIMIT_KMH).abs() < 1e-6;
                metrics.outside_shared_60_samples += u64::from(table_is_target);
                let effective_outside = match arm {
                    Arm::VehicleVsl => sim
                        .research_vehicle_vsl_limit(&id)
                        .is_some_and(|kmh| (kmh - target).abs() < 1e-6),
                    Arm::ZoneBoundedSharedVsl => {
                        let base_kmh = base_caps[&vehicle.params.type_id] * 3.6;
                        (base_kmh - target).abs() < 1e-6
                    }
                    _ => table_is_target,
                };
                metrics.outside_effective_60_samples += u64::from(effective_outside);
                continue;
            }
            metrics.zone_samples += 1;
            metrics.zone_speed_sum_ms += vehicle.speed;
            metrics.type_cap_sum_kmh += cap_kmh;
            let effective = match arm {
                Arm::VehicleVsl => sim
                    .research_vehicle_vsl_limit(&id)
                    .is_some_and(|kmh| (kmh - target).abs() < 1e-6),
                _ => (cap_kmh - target).abs() < 1e-6,
            };
            if effective {
                metrics.effective_samples += 1;
                metrics.effective_speed_sum_ms += vehicle.speed;
                if vehicle.speed * 3.6 > target + 1e-6 {
                    metrics.effective_over_limit_samples += 1;
                }
                if state.leader_gap_m.is_none() {
                    metrics.effective_free_proxy_samples += 1;
                } else {
                    metrics.effective_follow_proxy_samples += 1;
                }
            }
            if state.latched {
                active_ids.insert(id.clone());
                metrics.active_samples += 1;
                metrics.active_speed_sum_ms += vehicle.speed;
                if !effective {
                    metrics.latched_without_effective_samples += 1;
                }
            }
        }
        metrics.apply_count += active_ids.difference(&previous_active).count() as u64;
        metrics.clear_count += previous_active.difference(&active_ids).count() as u64;
        previous_active = active_ids;
        metrics.vehicle_ticks += sim.vehicle_count() as u64;
        metrics.pending_ticks += u64::from(sim.deferred_total());
    }

    metrics.requested_vehicle_count = requested.len();
    metrics.entered = entered(&sim);
    metrics.remaining_vehicles = sim.vehicle_count();
    metrics.pending_end = sim.deferred_total();
    metrics.shared_caps_unchanged = matches!(arm, Arm::VehicleVsl).then_some(true);
    Ok(metrics.finish(target))
}

fn number(row: &Value, key: &str) -> f64 {
    row[key].as_f64().unwrap_or(f64::NAN)
}

fn diff_row(base: &Value, arm: &Value) -> Value {
    let base_cost = number(base, "cost_s");
    let arm_cost = number(arm, "cost_s");
    let base_exits = base["exits_edge4"].as_u64().unwrap_or(0);
    let arm_exits = arm["exits_edge4"].as_u64().unwrap_or(0);
    let exit_loss_pct = (base_exits > 0)
        .then_some(100.0 * (base_exits as f64 - arm_exits as f64) / base_exits as f64);
    json!({
        "against": base["arm"],
        "cost_delta_s": arm_cost - base_cost,
        "zone_vehicle_delta_s": number(arm, "zone_vehicle_seconds") - number(base, "zone_vehicle_seconds"),
        "outside_vehicle_delta_s": number(arm, "outside_vehicle_seconds") - number(base, "outside_vehicle_seconds"),
        "waiting_delta_s": number(arm, "entry_waiting_vehicle_seconds") - number(base, "entry_waiting_vehicle_seconds"),
        "cost_delta_pct": (base_cost != 0.0).then_some(100.0 * (arm_cost - base_cost) / base_cost),
        "exit_delta": arm_exits as i64 - base_exits as i64,
        "exit_loss_pct": exit_loss_pct,
        "zone_speed_delta_ms": number(arm, "zone_speed_mean_ms") - number(base, "zone_speed_mean_ms"),
        "active_fraction_delta": number(arm, "active_fraction") - number(base, "active_fraction"),
        "effective_fraction_delta": number(arm, "effective_fraction") - number(base, "effective_fraction"),
        "effective_speed_delta_ms": number(arm, "effective_speed_mean_ms") - number(base, "effective_speed_mean_ms"),
        "latched_without_effective_delta": arm["latched_without_effective_samples"].as_u64().unwrap_or(0) as i64
            - base["latched_without_effective_samples"].as_u64().unwrap_or(0) as i64,
    })
}

fn compare(net_path: &Path, end_s: f64, preheat_s: f64) -> Result<Value, String> {
    let net = load_network(net_path).map_err(|error| format!("load network: {error}"))?;
    let fixed = run_arm(&net, Arm::Fixed108, end_s, preheat_s)?;
    let shared = run_arm(&net, Arm::SharedVsl, end_s, preheat_s)?;
    let vehicle = run_arm(&net, Arm::VehicleVsl, end_s, preheat_s)?;
    let sticky = run_arm(&net, Arm::StickySharedVsl, end_s, preheat_s)?;
    let zone = run_arm(&net, Arm::ZoneBoundedSharedVsl, end_s, preheat_s)?;
    let arrivals = |row: &Value| number(row, "entered") + number(row, "pending_end");
    if [&shared, &vehicle, &sticky, &zone]
        .iter()
        .any(|row| arrivals(row) != arrivals(&fixed))
    {
        return Err("unmatched cumulative demand".into());
    }
    if sticky["first_shared_cap_tick"] != shared["first_shared_cap_tick"]
        || sticky["shared_restore_count"] != 0
    {
        return Err("sticky control failed first-apply or persistence check".into());
    }
    if zone["first_shared_cap_tick"] != shared["first_shared_cap_tick"]
        || number(&zone, "outside_effective_60_samples") > 0.0
    {
        return Err("zone-bounded shared control failed first-apply or outside check".into());
    }
    let informative = shared["shared_restore_count"] != 0
        && number(&vehicle, "effective_samples") > 0.0
        && number(&sticky, "effective_samples") > 0.0;
    let zone_contrast = shared["shared_restore_count"] != 0
        && number(&zone, "effective_samples") > 0.0
        && number(&shared, "outside_effective_60_samples") > 0.0
        && number(&zone, "outside_effective_60_samples") == 0.0;
    let diagnosis = json!({
        "shared_latched_without_effective_samples": shared["latched_without_effective_samples"],
        "shared_effective_fraction": shared["effective_fraction"],
        "vehicle_effective_fraction": vehicle["effective_fraction"],
        "sticky_shared_effective_fraction": sticky["effective_fraction"],
        "zone_bounded_shared_effective_fraction": zone["effective_fraction"],
        "effective_fraction_delta_vehicle_minus_shared":
            number(&vehicle, "effective_fraction") - number(&shared, "effective_fraction"),
        "shared_effective_over_limit_fraction": shared["effective_over_limit_fraction"],
        "vehicle_effective_over_limit_fraction": vehicle["effective_over_limit_fraction"],
        "shared_outside_effective_60_fraction": shared["outside_effective_60_fraction"],
        "vehicle_outside_effective_60_fraction": vehicle["outside_effective_60_fraction"],
        "zone_bounded_shared_outside_shared_60_fraction": zone["outside_shared_60_fraction"],
        "zone_bounded_shared_outside_effective_60_fraction": zone["outside_effective_60_fraction"],
        "restore_contrast_observed": informative,
        "zone_scope_contrast_observed": zone_contrast,
        "cost_gap_vehicle_minus_shared_s": number(&vehicle, "cost_s") - number(&shared, "cost_s"),
        "cost_change_restricting_read_to_zone_s": number(&zone, "cost_s") - number(&shared, "cost_s"),
        "cost_gap_vehicle_minus_zone_bounded_s": number(&vehicle, "cost_s") - number(&zone, "cost_s"),
        "cost_change_suppressing_restore_s": number(&sticky, "cost_s") - number(&shared, "cost_s"),
        "residual_vehicle_minus_sticky_s": number(&vehicle, "cost_s") - number(&sticky, "cost_s")
    });
    Ok(json!({
            "type": "research_vehicle_vsl_dev_compare",
            "schema_version": 4,
            "network": net_path,
            "wireless_mode": "ideal",
            "end_s": end_s,
            "preheat_s": preheat_s,
            "limit_kmh": LIMIT_KMH,
            "control_from_s": 0,
            "dt_s": DT,
            "formal_matrix": false,
            "arms": [fixed, shared, vehicle, sticky, zone],
            "diagnosis": diagnosis,
            "diffs": {
                "shared_vsl_vs_fixed108": diff_row(&fixed, &shared),
                "vehicle_vsl_vs_fixed108": diff_row(&fixed, &vehicle),
                "vehicle_vsl_vs_shared_vsl": diff_row(&shared, &vehicle),
                "sticky_shared_vsl_vs_fixed108": diff_row(&fixed, &sticky),
                "sticky_shared_vsl_vs_shared_vsl": diff_row(&shared, &sticky),
                "vehicle_vsl_vs_sticky_shared_vsl": diff_row(&sticky, &vehicle),
                "zone_bounded_shared_vsl_vs_fixed108": diff_row(&fixed, &zone),
                "zone_bounded_shared_vsl_vs_shared_vsl": diff_row(&shared, &zone),
                "vehicle_vsl_vs_zone_bounded_shared_vsl": diff_row(&zone, &vehicle),
            },
    }))
}

fn main() -> Result<(), String> {
    let (net_path, end_s, preheat_s) = parse_args()?;
    println!("{}", compare(&net_path, end_s, preheat_s)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_window_cannot_support_restore_diagnosis() {
        let report = compare(Path::new("networks/highM.xml"), 0.1, 0.0).unwrap();
        assert_eq!(report["diagnosis"]["restore_contrast_observed"], false);
        assert_eq!(report["diagnosis"]["zone_scope_contrast_observed"], false);
        assert!(report["diffs"]["sticky_shared_vsl_vs_shared_vsl"]["exit_loss_pct"].is_null());
        assert!(report["arms"][3]["effective_fraction"].is_null());
        assert!(report["arms"][4]["effective_fraction"].is_null());
    }

    #[test]
    fn highm_sticky_contrast_uses_window_exits_and_a_real_108_target() {
        let report = compare(Path::new("networks/highM.xml"), 90.0, 60.0).unwrap();
        assert_eq!(report["formal_matrix"], false);
        assert_eq!(report["diagnosis"]["restore_contrast_observed"], true);
        assert_eq!(report["diagnosis"]["zone_scope_contrast_observed"], true);
        assert_eq!(report["schema_version"], 4);
        let arms = report["arms"].as_array().unwrap();
        assert_eq!(arms.len(), 5);
        assert_eq!(arms[0]["target_kmh"], 108.0);
        assert!(number(&arms[0], "effective_samples") > 0.0);
        assert_eq!(arms[3]["effective_fraction"], 1.0);
        assert_eq!(arms[3]["outside_shared_60_fraction"], 1.0);
        assert_eq!(arms[4]["arm"], "zone_bounded_shared_vsl");
        assert!(number(&arms[4], "effective_samples") > 0.0);
        assert_eq!(arms[4]["outside_effective_60_fraction"], 0.0);
        assert_eq!(arms[4]["first_shared_cap_tick"], arms[1]["first_shared_cap_tick"]);
        for arm in arms {
            assert!(number(arm, "exits_edge4_total") > number(arm, "exits_edge4"));
            assert_eq!(
                number(arm, "initial_vehicles") + number(arm, "entered_control"),
                number(arm, "exits_edge4") + number(arm, "remaining_vehicles")
            );
        }
    }
}
