//! 解析诊断：加载真实路网并打印解析结果。
//!
//! 用法：`cargo run --release --bin parse_diag -- <路网文件>`
//! 退出码：0 = 解析并打印成功；1 = 路网读取/解析失败；2 = 命令行用法错误。

mod common;

use std::fmt::Write as _;
use std::path::Path;

use liikesim_rs::network::Network;

const USAGE: &str = "\
用法: parse_diag <路网文件路径>
示例: cargo run --release --bin parse_diag -- networks/highM.xml
退出码: 0=成功, 1=路网读取/解析失败, 2=命令行用法错误";

/// 把路网解析结果格式化成诊断摘要文本。
fn summarize(net: &Network) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "路网解析成功！");
    let _ = writeln!(out, "  roads    : {}", net.roads.len());
    for (edge, road) in &net.roads {
        let _ = writeln!(
            out,
            "    road {edge}: len={:.2} lanes={} speed={:.2} points={}",
            road.length,
            road.lane_num,
            road.speed_limit,
            road.points.len()
        );
    }
    let _ = writeln!(out, "  connectors: {}", net.connectors.len());
    for c in &net.connectors {
        let _ = writeln!(
            out,
            "    {}:{} -> {}:{} (node {})",
            c.from_edge, c.from_lane, c.to_edge, c.to_lane, c.node_id
        );
    }
    let _ = writeln!(out, "  car inputs: {}", net.car_inputs.len());
    for ci in &net.car_inputs {
        let _ = writeln!(
            out,
            "    road {}: [{:.0}, {:.0}] vol={:.0} veh/h",
            ci.road_no, ci.start_time, ci.end_time, ci.volume
        );
    }
    let _ = writeln!(out, "  edge_order: {:?}", net.edge_order);
    if let Some(rsu) = &net.rsu {
        let _ = writeln!(
            out,
            "  rsu: {} @ ({:.2}, {:.2}) r={:.1} road={}",
            rsu.name, rsu.x, rsu.y, rsu.radius, rsu.road_no
        );
    } else {
        let _ = writeln!(out, "  rsu: None");
    }
    out
}

/// 加载路网并生成摘要；读取、解析失败或解析出空路网都转成可读中文错误（绝不 panic）。
fn run(path: &Path) -> Result<String, String> {
    let net = common::load_non_empty_network(path)?;
    Ok(summarize(&net))
}

fn main() {
    std::process::exit(common::run_cli(std::env::args().skip(1), USAGE, run));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_network_parses_and_summarizes() {
        let out = run(Path::new("networks/highM.xml")).expect("仓库内 highM.xml 应能解析");
        assert!(out.contains("路网解析成功"), "{out}");
        assert!(out.contains("  roads    : 5"), "{out}");
        assert!(out.contains("  connectors: 9"), "{out}");
        assert!(out.contains("  car inputs: 6"), "{out}");
        assert!(out.contains("  rsu: RSU_1"), "{out}");
        assert_eq!(common::run_cli(["networks/highM.xml"], USAGE, run), 0);
    }
}
