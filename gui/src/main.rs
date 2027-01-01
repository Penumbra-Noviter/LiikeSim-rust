//! `liikesim-gui` 可执行入口：解析命令行后启动 eframe 窗口。
//!
//! 先校验路网可读再打开窗口；缺文件/参数错误非零退出而不 panic。

// release 切到 Windows GUI 子系统：双击或从资源管理器启动不再附带控制台黑窗。
// debug 构建保留 console 子系统，`cargo run` 时仍能直接看输出。stdout 在被管道捕获时
// 照常可用（打包的 `--help` 横幅校验、`--bench`/`--smoke` 诊断与 `gui_smoke_check.py`
// 都走管道）；PowerShell 的赋值捕获与 `>` 文件重定向取不到输出，别用它们读这个 exe。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

const USAGE: &str = "用法: liikesim-gui [--net <路网.xml>] [--dt 0.1] [--bench <N>] [--smoke-seconds <秒>] [--smoke-speed <倍率>] [--help]\n\
  --net <路网.xml>      路网 XML 路径（默认: runs/highM_decoded.xml → 随包 sample/m4_with_dcp.xml）\n\
  --dt <秒>             仿真步长（默认 0.1，必须为有限正数）\n\
  --bench <N>           无窗运行 N 步性能基准后退出（DTO 构建 + 无窗 egui 布局/细分；不打开窗口）\n\
  --smoke-seconds <秒>  打开窗口自动播放若干秒，打印 [smoke] 指标后自动退出（G0-3 决策门）\n\
  --smoke-speed <倍率>  窗口冒烟的播放速度倍率（默认 1.0，必须为有限正数）\n\
  --help                显示本用法\n";

/// 完整用法文本：首行版本横幅 + 原有参数表；`--help` 与参数错误提示共用。
fn usage_text() -> String {
    format!("liikesim-gui {}\n{USAGE}", liikesim_gui::version_banner())
}

/// 启动行（带版本横幅；保留原有路网/路段数/dt 字段）。
fn startup_line(net_path: &std::path::Path, roads: usize, dt: f64) -> String {
    format!(
        "liikesim-gui {}：打开路网 {}（{} 条路段，dt={dt}）",
        liikesim_gui::version_banner(),
        net_path.display(),
        roads
    )
}

/// `--bench` 标题行（带版本横幅；保留原有 net/dt 字段）。
fn bench_title(net_path: &std::path::Path, dt: f64) -> String {
    format!(
        "liikesim-gui {} --bench（net={}, dt={dt}）",
        liikesim_gui::version_banner(),
        net_path.display()
    )
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{}", usage_text());
        return ExitCode::SUCCESS;
    }
    let mut net_path = liikesim_gui::default_network_path();
    let mut dt = 0.1_f64;
    let mut bench_steps: Option<usize> = None;
    let mut smoke_seconds: Option<f64> = None;
    let mut smoke_speed = 1.0_f64;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--net" => {
                let Some(value) = args.get(i + 1) else {
                    eprintln!("--net 缺少参数值\n{}", usage_text());
                    return ExitCode::from(2);
                };
                net_path = std::path::PathBuf::from(value);
                i += 2;
            }
            "--dt" => {
                let Some(value) = args.get(i + 1) else {
                    eprintln!("--dt 缺少参数值\n{}", usage_text());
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
            "--bench" => {
                let Some(value) = args.get(i + 1) else {
                    eprintln!("--bench 缺少参数值\n{}", usage_text());
                    return ExitCode::from(2);
                };
                match value.parse::<usize>() {
                    Ok(v) if v >= 1 => bench_steps = Some(v),
                    _ => {
                        eprintln!("--bench 非法（需要 ≥ 1 的整数）: {value:?}");
                        return ExitCode::from(2);
                    }
                }
                i += 2;
            }
            "--smoke-seconds" => {
                let Some(value) = args.get(i + 1) else {
                    eprintln!("--smoke-seconds 缺少参数值\n{}", usage_text());
                    return ExitCode::from(2);
                };
                match value.parse::<f64>() {
                    Ok(v) if v.is_finite() && v > 0.0 => smoke_seconds = Some(v),
                    _ => {
                        eprintln!("--smoke-seconds 非法（需要有限正数）: {value:?}");
                        return ExitCode::from(2);
                    }
                }
                i += 2;
            }
            "--smoke-speed" => {
                let Some(value) = args.get(i + 1) else {
                    eprintln!("--smoke-speed 缺少参数值\n{}", usage_text());
                    return ExitCode::from(2);
                };
                match value.parse::<f64>() {
                    Ok(v) if v.is_finite() && v > 0.0 => smoke_speed = v,
                    _ => {
                        eprintln!("--smoke-speed 非法（需要有限正数）: {value:?}");
                        return ExitCode::from(2);
                    }
                }
                i += 2;
            }
            other => {
                eprintln!("未知参数: {other}\n{}", usage_text());
                return ExitCode::from(2);
            }
        }
    }
    if let Some(steps) = bench_steps {
        return match liikesim_gui::bench::run_bench(&net_path, dt, steps) {
            Ok(report) => {
                println!("{}", bench_title(&net_path, dt));
                println!("{}", liikesim_gui::bench::format_report(&report));
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("基准失败: {err}");
                ExitCode::FAILURE
            }
        };
    }
    match liikesim_rs::network::load_network(&net_path) {
        Ok(net) => {
            println!("{}", startup_line(&net_path, net.roads.len(), dt));
        }
        Err(err) => {
            eprintln!("读取路网失败: {err}");
            return ExitCode::FAILURE;
        }
    }
    let smoke = smoke_seconds.map(|seconds| liikesim_gui::smoke::SmokeConfig {
        seconds,
        speed: smoke_speed,
    });
    match liikesim_gui::app::run_native_with_smoke(net_path, dt, smoke) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("GUI 启动失败: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_text_starts_with_version_banner() {
        let text = usage_text();
        let first = text.lines().next().expect("用法文本应至少一行");
        assert_eq!(
            first,
            format!("liikesim-gui {}", liikesim_gui::version_banner())
        );
        assert!(text.contains("发行版 "), "用法首行须带发行号：{first}");
        assert!(text.contains(" / crate "), "用法首行须带 crate 号：{first}");
        assert!(text.contains(" / commit "), "用法首行须带提交号：{first}");
        assert!(text.contains("--bench"), "原有用法条目不得丢失：{text}");
    }

    #[test]
    fn startup_and_bench_lines_carry_version_banner() {
        let net = std::path::Path::new("sample/m4_with_dcp.xml");
        let banner = liikesim_gui::version_banner();
        let startup = startup_line(net, 3, 0.1);
        assert!(
            startup.starts_with(&format!("liikesim-gui {banner}：打开路网 sample/m4_with_dcp.xml")),
            "启动行须带版本横幅：{startup}"
        );
        assert!(startup.contains("3 条路段"), "{startup}");
        assert!(startup.contains("dt=0.1"), "{startup}");
        let bench = bench_title(net, 0.25);
        assert!(
            bench.starts_with(&format!(
                "liikesim-gui {banner} --bench（net=sample/m4_with_dcp.xml, dt=0.25）"
            )),
            "bench 标题须带版本横幅：{bench}"
        );
    }
}