//! 仿真内核诊断：加载路网、步进 N 步，打印车辆数与时间。
//!
//! 用法：`cargo run --release --bin sim_diag -- <路网文件>`
//! 退出码：0 = 步进并打印成功；1 = 路网读取/解析失败；2 = 命令行用法错误。

mod common;

use std::fmt::Write as _;
use std::path::Path;

use liikesim_rs::sim::Simulator;

const USAGE: &str = "\
用法: sim_diag <路网文件路径>
示例: cargo run --release --bin sim_diag -- networks/highM.xml
退出码: 0=成功, 1=路网读取/解析失败, 2=命令行用法错误";

/// 加载路网、步进 500 步并生成车辆数曲线文本；读取、解析失败或解析出空路网都给可读中文错误（绝不 panic）。
fn run(path: &Path) -> Result<String, String> {
    let net = common::load_non_empty_network(path)?;
    let mut sim = Simulator::new(net, 0.1);
    let mut out = String::new();
    let _ = writeln!(out, "car_inputs = {}", sim.net().car_inputs.len());
    for ci in &sim.net().car_inputs {
        let _ = writeln!(
            out,
            "  road {} vol {} [{}, {}]",
            ci.road_no, ci.volume, ci.start_time, ci.end_time
        );
    }
    for step in 1..=500 {
        sim.step();
        if step % 50 == 0 {
            let _ = writeln!(out, "t={:.1}  vehicles={}", sim.time(), sim.vehicle_count());
        }
    }
    let _ = writeln!(
        out,
        "final t={:.1} vehicles={}",
        sim.time(),
        sim.vehicle_count()
    );
    Ok(out)
}

fn main() {
    std::process::exit(common::run_cli(std::env::args().skip(1), USAGE, run));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_network_steps_and_prints_vehicle_curve() {
        let out = run(Path::new("networks/highM.xml")).expect("仓库内 highM.xml 应能解析");
        assert!(out.contains("car_inputs = 6"), "{out}");
        assert!(out.contains("t=5.0  vehicles=2"), "{out}");
        assert!(out.contains("final t=50.0 vehicles=24"), "{out}");
        assert_eq!(common::run_cli(["networks/highM.xml"], USAGE, run), 0);
    }
}
