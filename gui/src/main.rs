//! `liikesim-gui` 可执行入口（T-901 骨架：先提供 `--help` 与路网参数校验）。
//!
//! 后续 T-903 会在此启动 eframe 窗口；本票只验证独立 crate 可构建、
//! 能读取默认路网，并在缺文件/参数错误时非零退出而不 panic。

use std::process::ExitCode;

const USAGE: &str = "用法: liikesim-gui [--net <路网.xml>] [--dt 0.1] [--help]\n\
  --net <路网.xml>  路网 XML 路径（默认: 仓库 runs/highM_decoded.xml）\n\
  --dt <秒>         仿真步长（默认 0.1，必须为有限正数）\n\
  --help            显示本用法\n";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let mut net_path = liikesim_gui::default_network_path();
    let mut dt = 0.1_f64;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--net" => {
                let Some(value) = args.get(i + 1) else {
                    eprintln!("--net 缺少参数值\n{USAGE}");
                    return ExitCode::from(2);
                };
                net_path = std::path::PathBuf::from(value);
                i += 2;
            }
            "--dt" => {
                let Some(value) = args.get(i + 1) else {
                    eprintln!("--dt 缺少参数值\n{USAGE}");
                    return ExitCode::from(2);
                };
                match value.parse::<f64>() {
                    Ok(v) if v.is_finite() && v > 0.0 => dt = v,
                    _ => {
                        eprintln!("--dt 非法（需要有限正数）: {value:?}");
                        return ExitCode::from(2);
                    }
                }
                i += 2;
            }
            other => {
                eprintln!("未知参数: {other}\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    match liikesim_rs::network::load_network(&net_path) {
        Ok(net) => {
            println!(
                "liikesim-gui {}：已读取路网 {}（{} 条路段，dt={dt}）",
                liikesim_gui::crate_version(),
                net_path.display(),
                net.roads.len()
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("读取路网失败: {err}");
            ExitCode::FAILURE
        }
    }
}