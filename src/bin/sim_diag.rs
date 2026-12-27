//! 仿真内核诊断：加载路网、步进 N 步，打印车辆数与时间。
//!
//! 用法：`cargo run --release --bin sim_diag -- <路网文件>`
//! 退出码：0 = 步进并打印成功；1 = 路网读取/解析失败；2 = 命令行用法错误。

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use liikesim_rs::network::load_network;
use liikesim_rs::sim::Simulator;

const USAGE: &str = "\
用法: sim_diag <路网文件路径>
示例: cargo run --release --bin sim_diag -- networks/highM.xml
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

/// 加载路网、步进 500 步并生成车辆数曲线文本；读取、解析失败或解析出空路网都给可读中文错误（绝不 panic）。
fn run(path: &Path) -> Result<String, String> {
    let net =
        load_network(path).map_err(|e| format!("路网加载失败（{}）: {e}", path.display()))?;
    if net.roads.is_empty() {
        return Err(format!(
            "路网为空（{}）：未解析到任何路段",
            path.display()
        ));
    }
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
            "liikesim_sim_diag_{tag}_{}.xml",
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
    fn repo_network_steps_and_prints_vehicle_curve() {
        let out = run(Path::new("networks/highM.xml")).expect("仓库内 highM.xml 应能解析");
        assert!(out.contains("car_inputs = 6"), "{out}");
        assert!(out.contains("t=5.0  vehicles=2"), "{out}");
        assert!(out.contains("final t=50.0 vehicles=24"), "{out}");
        assert_eq!(run_cli(["networks/highM.xml"]), 0);
    }
}
