//! 构建脚本：把发行号与 git 提交号注入编译期环境变量。
//!
//! 输入（由 `scripts/package_gui_dist.ps1` 在编译前设置，开发构建不设置）：
//! - `LIIKESIM_RELEASE_VERSION`：发行号，缺省/空白 → `dev`
//! - `LIIKESIM_GIT_COMMIT`：git 提交号，缺省/空白 → `unknown`
//!
//! 输出：`cargo:rustc-env=...` 同名变量（供 `gui/src/lib.rs` 的 `env!` 读出），
//! 以及 `*_INJECTED`（`1` = 来自环境变量，`0` = 取缺省值；仅供单测区分两者）。
//! 声明 `rerun-if-env-changed`，避免构建缓存沿用上一次注入的值。

fn main() {
    // 只监听这两个变量与自身源码：环境变量变化（含从有到无）必须重跑本脚本。
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=LIIKESIM_RELEASE_VERSION");
    println!("cargo:rerun-if-env-changed=LIIKESIM_GIT_COMMIT");

    let (release, release_injected) = injected_or("LIIKESIM_RELEASE_VERSION", "dev");
    let (commit, commit_injected) = injected_or("LIIKESIM_GIT_COMMIT", "unknown");
    println!("cargo:rustc-env=LIIKESIM_RELEASE_VERSION={release}");
    println!("cargo:rustc-env=LIIKESIM_GIT_COMMIT={commit}");
    println!("cargo:rustc-env=LIIKESIM_RELEASE_VERSION_INJECTED={}", u8::from(release_injected));
    println!("cargo:rustc-env=LIIKESIM_GIT_COMMIT_INJECTED={}", u8::from(commit_injected));
}

/// 读环境变量并规范化为单行值：返回（值，是否来自注入）。缺省、空白或含换行的
/// 注入值退回 `default`；被退回时第二项为 `false`。
///
/// `cargo:rustc-env` 一行一个值，多行注入会把后续内容解析成另起指令，故把换行视为无效输入。
fn injected_or(name: &str, default: &str) -> (String, bool) {
    match std::env::var(name) {
        Ok(raw) => {
            let value = raw.trim();
            if value.is_empty() || value.contains(['\n', '\r']) {
                (default.to_string(), false)
            } else {
                (value.to_string(), true)
            }
        }
        Err(_) => (default.to_string(), false),
    }
}
