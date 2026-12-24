//! 无线收包距离分箱探针（批次 224 / ADR-30 的 T-996 运行时证据面）。
//!
//! 用法：`wireless_probe <路网.xml> <end_time>`（模式由 `LS_WIRELESS_MODE` 决定：`ideal`/`phy`/`phy_mac`）。
//!
//! 口径：
//! - **attempts** = 每步在网车辆数（每车每 0.1 s 广播一条 BSM；PHY 模式按 `load_obu` 过滤发送者，
//!   Ideal 不判 `load_obu`——与内核 `emit_bsms` 的现行口径一致，此处不另造第二口径）；
//! - **accepted** = 该步进入 RSU BSM 缓存的记录数（`bsms_after(cursor)` 增量），按
//!   `(vehicle_id, generation_time)` 对回发送时的距离分箱；对不上（跨步到达）时按 BSM 自带坐标分箱；
//! - **延迟** = `receive_time - generation_time`（秒），只对 accepted 求均值；
//! - 分箱宽度 10 m：`[bin*10, bin*10+10)`。
//!
//! 这是运行时对照面（D/R 两侧距离分箱形状可直读），不是验收判定器；对拍脚本（T-998）另行组织。

use std::collections::HashMap;
use std::path::Path;

use liikesim_rs::network::load_network;
use liikesim_rs::sim::{Simulator, WirelessMode};

const BIN_M: f64 = 10.0;
const DT: f64 = 0.1;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("用法: wireless_probe <路网.xml> <end_time>");
        std::process::exit(2);
    }
    let net_path = Path::new(&args[1]);
    let end_time: f64 = match args[2].parse::<f64>() {
        Ok(v) if v.is_finite() && v > 0.0 => v,
        _ => {
            eprintln!("end_time 必须是正有限数，收到 {:?}", args[2]);
            std::process::exit(2);
        }
    };
    let net = match load_network(net_path) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("读取路网失败：{e}");
            std::process::exit(2);
        }
    };
    let (rsu_name, rsu_x, rsu_y) = match &net.rsu {
        Some(r) if r.enabled => (r.name.clone(), r.x, r.y),
        _ => {
            eprintln!("路网没有启用的 RSU，wireless_probe 不适用");
            std::process::exit(2);
        }
    };
    let mut sim = Simulator::new(net, DT);
    let mode = sim.wireless_mode();
    let mode_str = mode.as_str();
    let is_phy = mode == WirelessMode::Phy;
    let is_mac = mode == WirelessMode::PhyMac;
    let steps = (end_time / DT).round() as u64;
    let mut cursor = 0u64;
    let mut attempts: Vec<u64> = Vec::new();
    let mut accepted: Vec<u64> = Vec::new();
    let mut delay_sum: Vec<f64> = Vec::new();
    // 本步发送事件索引：发送车 id + 生成时刻 bits → 距离分箱（每步清空，内存 O(在网车)）。
    let mut attempt_bin: HashMap<(String, u64), usize> = HashMap::new();

    for _ in 0..steps {
        sim.step();
        attempt_bin.clear();
        let now_bits = sim.current_time().to_bits();
        for sample in sim.vehicle_samples_from_step_ids() {
            // PHY/PhyMac 只统计装 OBU 的发送者（`load_obu`）；Ideal 原实现不判 `load_obu`，按全车计。
            if (is_phy || is_mac) && !sample.vehicle.params.load_obu {
                continue;
            }
            let (x, y) = sample.x_y();
            let d = (x - rsu_x).hypot(y - rsu_y);
            let bin = (d / BIN_M).floor().max(0.0) as usize;
            grow(&mut attempts, bin, 0u64);
            attempts[bin] += 1;
            attempt_bin.insert((sample.id.to_string(), now_bits), bin);
        }
        let mut fresh: Vec<(usize, f64)> = Vec::new();
        for b in sim.bsms_after(cursor) {
            cursor = b.sequence;
            let bin = match attempt_bin.get(&(b.vehicle_id.clone(), b.generation_time.to_bits())) {
                Some(&bin) => bin,
                None => {
                    let d = (b.x - rsu_x).hypot(b.y - rsu_y);
                    (d / BIN_M).floor().max(0.0) as usize
                }
            };
            fresh.push((bin, b.receive_time - b.generation_time));
        }
        for (bin, delay) in fresh {
            grow(&mut accepted, bin, 0u64);
            grow(&mut delay_sum, bin, 0.0f64);
            accepted[bin] += 1;
            delay_sum[bin] += delay;
        }
    }

    println!(
        "# mode={mode_str} rsu={rsu_name} end_time={end_time} dt={DT} bin_m={BIN_M}"
    );
    println!("bin_start_m bin_end_m attempts accepted accept_rate mean_delay_us");
    let max_bin = attempts.len().max(accepted.len());
    for bin in 0..max_bin {
        let a = attempts.get(bin).copied().unwrap_or(0);
        let k = accepted.get(bin).copied().unwrap_or(0);
        if a == 0 && k == 0 {
            continue;
        }
        let rate = if a > 0 {
            format!("{:.6}", k as f64 / a as f64)
        } else {
            "na".to_string()
        };
        let delay = if k > 0 {
            format!("{:.3}", delay_sum[bin] / k as f64 * 1.0e6)
        } else {
            "na".to_string()
        };
        let start = bin as f64 * BIN_M;
        println!(
            "{start:.0} {:.0} {a} {k} {rate} {delay}",
            start + BIN_M
        );
    }
    if is_mac {
        let s = sim.phy_mac_stats().expect("phy_mac 模式必有统计面");
        println!(
            "# stats enqueued={} dropped_retry_exhausted={} tx_started={} rx_busy={} \
rx_below_sensitivity={} rx_sir_fail={} rx_delivered_rsu_bsm={} rx_delivered_obu_vsl={} \
nav_updates={} defer_nav={} defer_busy={}",
            s.enqueued,
            s.dropped_retry_exhausted,
            s.tx_started,
            s.rx_busy,
            s.rx_below_sensitivity,
            s.rx_sir_fail,
            s.rx_delivered_rsu_bsm,
            s.rx_delivered_obu_vsl,
            s.nav_updates,
            s.defer_nav,
            s.defer_busy
        );
    }
}

fn grow<T: Clone>(v: &mut Vec<T>, bin: usize, fill: T) {
    if v.len() <= bin {
        v.resize(bin + 1, fill);
    }
}
