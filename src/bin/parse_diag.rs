//! 解析诊断：加载真实路网并打印解析结果。
//!
//! 用法：`cargo run --release --bin parse_diag -- <路网文件>`
//! 退出码：0 = 解析并打印成功；1 = 路网读取/解析失败；2 = 命令行用法错误。

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use liikesim_rs::network::{Network, load_network};

const USAGE: &str = "\
用法: parse_diag <路网文件路径>
示例: cargo run --release --bin parse_diag -- networks/highM.xml
退出码: 0=成功, 1=路网读取/解析失败, 2=命令行用法错误";

/// 命令行解析结果。
#[derive(Debug, PartialEq, Eq)]
enum Cli {
    /// 打印用法并成功退出（`-h` / `--help`）。
    Help,
    /// 待加载的路网文件路径。
    Run(PathBuf),
}

/// 解析命令行参数（不含 argv[0]）：只接受单个路网路径；`-h` / `--help` 单独出现时打印用法。
fn parse_args<I, S>(args: I) -> Result<Cli, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut it = args.into_iter().map(|a| a.as_ref().to_string());
    let first = match it.next() {
        Some(a) => a,
        None => return Err("缺少路网文件参数".to_string()),
    };
    if it.next().is_some() {
        return Err("参数过多：只接受一个路网文件路径".to_string());
    }
    if first == "-h" || first == "--help" {
        return Ok(Cli::Help);
    }
    if first.starts_with('-') {
        return Err(format!("非法参数: {first}"));
    }
    if first.is_empty() {
        return Err("路网文件路径为空".to_string());
    }
    Ok(Cli::Run(PathBuf::from(first)))
}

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
    let net =
        load_network(path).map_err(|e| format!("路网加载失败（{}）: {e}", path.display()))?;
    if net.roads.is_empty() {
        return Err(format!(
            "路网为空（{}）：未解析到任何路段",
            path.display()
        ));
    }
    Ok(summarize(&net))
}

/// 命令行主流程：返回进程退出码。
fn run_cli<I, S>(args: I) -> i32
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    match parse_args(args) {
        Ok(Cli::Help) => {
            println!("{USAGE}");
            0
        }
        Ok(Cli::Run(path)) => match run(&path) {
            Ok(text) => {
                print!("{text}");
                0
            }
            Err(msg) => {
                eprintln!("错误: {msg}");
                1
            }
        },
        Err(msg) => {
            eprintln!("错误: {msg}");
            eprintln!("{USAGE}");
            2
        }
    }
}

fn main() {
    std::process::exit(run_cli(std::env::args().skip(1)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_args_reports_missing_path_with_exit_2() {
        let err = parse_args::<[&str; 0], &str>([]).unwrap_err();
        assert!(err.contains("缺少"), "{err}");
        assert_eq!(run_cli(std::iter::empty::<&str>()), 2);
    }

    #[test]
    fn unknown_flag_is_rejected_with_exit_2() {
        let err = parse_args(["--bogus"]).unwrap_err();
        assert!(err.contains("非法参数"), "{err}");
        assert_eq!(run_cli(["--bogus"]), 2);
    }

    #[test]
    fn extra_positional_arg_is_rejected_with_exit_2() {
        let err = parse_args(["a.xml", "b.xml"]).unwrap_err();
        assert!(err.contains("参数过多"), "{err}");
        assert_eq!(run_cli(["a.xml", "b.xml"]), 2);
    }

    #[test]
    fn help_flag_prints_usage_and_succeeds() {
        assert_eq!(parse_args(["--help"]), Ok(Cli::Help));
        assert_eq!(parse_args(["-h"]), Ok(Cli::Help));
        assert_eq!(run_cli(["--help"]), 0);
    }

    #[test]
    fn empty_arg_is_rejected_with_exit_2() {
        let err = parse_args([""]).unwrap_err();
        assert!(err.contains("为空"), "{err}");
        assert_eq!(run_cli([""]), 2);
    }

    #[test]
    fn single_positional_takes_the_path_verbatim() {
        let got = parse_args(["some/dir/other.xml"]).unwrap();
        assert_eq!(got, Cli::Run(PathBuf::from("some/dir/other.xml")));
    }

    #[test]
    fn missing_file_reports_readable_error_with_exit_1() {
        let missing = "networks/__no_such_network__.xml";
        let err = run(Path::new(missing)).unwrap_err();
        assert!(err.contains("路网加载失败"), "{err}");
        assert_eq!(run_cli([missing]), 1);
    }

    fn temp_probe_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "liikesim_parse_diag_{tag}_{}.xml",
            std::process::id()
        ))
    }

    #[test]
    fn unparsable_file_reports_error_instead_of_panicking() {
        let tmp = temp_probe_path("bad");
        std::fs::write(&tmp, "这不是合法路网").expect("写临时文件");
        let err = run(&tmp).unwrap_err();
        assert!(err.contains("路网加载失败"), "{err}");
        assert_eq!(run_cli([tmp.to_str().unwrap()]), 1);
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn empty_or_whitespace_only_file_is_rejected_with_exit_1() {
        for (tag, content) in [("empty", ""), ("blank", "  \r\n\t")] {
            let tmp = temp_probe_path(tag);
            std::fs::write(&tmp, content).expect("写临时文件");
            let err = run(&tmp).unwrap_err();
            assert!(err.contains("路网为空"), "{err}");
            assert_eq!(run_cli([tmp.to_str().unwrap()]), 1);
            let _ = std::fs::remove_file(&tmp);
        }
    }

    #[test]
    fn repo_network_parses_and_summarizes() {
        let out = run(Path::new("networks/highM.xml")).expect("仓库内 highM.xml 应能解析");
        assert!(out.contains("路网解析成功"), "{out}");
        assert!(out.contains("  roads    : 5"), "{out}");
        assert!(out.contains("  connectors: 9"), "{out}");
        assert!(out.contains("  car inputs: 6"), "{out}");
        assert!(out.contains("  rsu: RSU_1"), "{out}");
        assert_eq!(run_cli(["networks/highM.xml"]), 0);
    }
}
