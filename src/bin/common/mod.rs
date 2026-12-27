//! 诊断二进制共用的命令行解析、退出码分派与路网加载。
//!
//! `parse_diag` 与 `sim_diag` 各自 `mod common;` 引入同一份模块，只保留本二进制的
//! `USAGE` 文本与业务输出。

use std::path::{Path, PathBuf};

use liikesim_rs::network::{Network, load_network};

/// 命令行解析结果。
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Cli {
    /// 打印用法并成功退出（`-h` / `--help`）。
    Help,
    /// 待加载的路网文件路径。
    Run(PathBuf),
}

/// 解析命令行参数（不含 argv[0]）：只接受单个路网路径；`-h` / `--help` 单独出现时打印用法。
pub(crate) fn parse_args<I, S>(args: I) -> Result<Cli, String>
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

/// 加载路网并拒绝空路网：读取、解析失败或解析出零路段都转成可读中文错误（绝不 panic）。
pub(crate) fn load_non_empty_network(path: &Path) -> Result<Network, String> {
    let net =
        load_network(path).map_err(|e| format!("路网加载失败（{}）: {e}", path.display()))?;
    if net.roads.is_empty() {
        return Err(format!("路网为空（{}）：未解析到任何路段", path.display()));
    }
    Ok(net)
}

/// 命令行主流程：解析参数并调用业务渲染 `render`，按 0/1/2 退出码契约打印输出并返回退出码。
///
/// 退出码：0 = 成功或打印用法；1 = `render` 返回可读错误；2 = 命令行用法错误。
pub(crate) fn run_cli<I, S, F>(args: I, usage: &str, render: F) -> i32
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
    F: FnOnce(&Path) -> Result<String, String>,
{
    match parse_args(args) {
        Ok(Cli::Help) => {
            println!("{usage}");
            0
        }
        Ok(Cli::Run(path)) => match render(&path) {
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
            eprintln!("{usage}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_USAGE: &str = "用法: common_test <路网文件路径>";

    /// 编译共享 CLI 契约用的最小渲染器：加载成功只返回路段数。
    fn render(path: &Path) -> Result<String, String> {
        load_non_empty_network(path).map(|net| format!("roads={}", net.roads.len()))
    }

    fn run_cli_with<I, S>(args: I) -> i32
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        run_cli(args, TEST_USAGE, render)
    }

    #[test]
    fn no_args_reports_missing_path_with_exit_2() {
        let err = parse_args::<[&str; 0], &str>([]).unwrap_err();
        assert!(err.contains("缺少"), "{err}");
        assert_eq!(run_cli_with(std::iter::empty::<&str>()), 2);
    }

    #[test]
    fn unknown_flag_is_rejected_with_exit_2() {
        let err = parse_args(["--bogus"]).unwrap_err();
        assert!(err.contains("非法参数"), "{err}");
        assert_eq!(run_cli_with(["--bogus"]), 2);
    }

    #[test]
    fn extra_positional_arg_is_rejected_with_exit_2() {
        let err = parse_args(["a.xml", "b.xml"]).unwrap_err();
        assert!(err.contains("参数过多"), "{err}");
        assert_eq!(run_cli_with(["a.xml", "b.xml"]), 2);
    }

    #[test]
    fn help_flag_prints_usage_and_succeeds() {
        assert_eq!(parse_args(["--help"]), Ok(Cli::Help));
        assert_eq!(parse_args(["-h"]), Ok(Cli::Help));
        assert_eq!(run_cli_with(["--help"]), 0);
    }

    #[test]
    fn empty_arg_is_rejected_with_exit_2() {
        let err = parse_args([""]).unwrap_err();
        assert!(err.contains("为空"), "{err}");
        assert_eq!(run_cli_with([""]), 2);
    }

    #[test]
    fn single_positional_takes_the_path_verbatim() {
        let got = parse_args(["some/dir/other.xml"]).unwrap();
        assert_eq!(got, Cli::Run(PathBuf::from("some/dir/other.xml")));
    }

    #[test]
    fn missing_file_reports_readable_error_with_exit_1() {
        let missing = "networks/__no_such_network__.xml";
        let err = load_non_empty_network(Path::new(missing)).unwrap_err();
        assert!(err.contains("路网加载失败"), "{err}");
        assert_eq!(run_cli_with([missing]), 1);
    }

    fn temp_probe_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "liikesim_common_diag_{tag}_{}.xml",
            std::process::id()
        ))
    }

    #[test]
    fn unparsable_file_reports_error_instead_of_panicking() {
        let tmp = temp_probe_path("bad");
        std::fs::write(&tmp, "这不是合法路网").expect("写临时文件");
        let err = load_non_empty_network(&tmp).unwrap_err();
        assert!(err.contains("路网加载失败"), "{err}");
        assert_eq!(run_cli_with([tmp.to_str().unwrap()]), 1);
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn empty_or_whitespace_only_file_is_rejected_with_exit_1() {
        for (tag, content) in [("empty", ""), ("blank", "  \r\n\t")] {
            let tmp = temp_probe_path(tag);
            std::fs::write(&tmp, content).expect("写临时文件");
            let err = load_non_empty_network(&tmp).unwrap_err();
            assert!(err.contains("路网为空"), "{err}");
            assert_eq!(run_cli_with([tmp.to_str().unwrap()]), 1);
            let _ = std::fs::remove_file(&tmp);
        }
    }
}
