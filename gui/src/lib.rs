//! LiikeSim-rs 的独立 GUI crate。
//!
//! 本 crate 只消费 `liikesim-rs` 的只读投影（`StaticView` / `FrameView`），
//! 不向主库引入 GUI 依赖，也不直接访问 `Simulator` 私有字段。
//! 驱动方式、seq 与 reset 语义见 `controller`；地图坐标变换见 `camera`。

pub mod app;
pub mod bench;
pub mod camera;
pub mod canvas_interaction;
pub mod chart_export;
pub mod compare;
pub mod control;
pub mod control_panel;
pub mod controller;
pub mod data_list;
pub mod editor_persist;
pub mod events;
pub mod experiment;
pub mod fonts;
pub mod geom;
pub mod help;
pub mod inspect;
pub mod interp;
pub mod net_checkup;
pub mod net_picker;
pub mod netfile;
pub mod plot;
pub mod prefs;
pub mod render;
pub mod replay;
pub mod results;
pub mod scenario;
pub mod results_panel;
pub mod road_editor;
pub mod signals;
pub mod smoke;
pub mod stats;
pub mod timespace;
pub mod viewer_session;

#[cfg(test)]
pub(crate) mod test_scan;

/// 无头运行一帧 egui，并显式清空输出里的纹理增量。
///
/// 无渲染器消费 `FullOutput.textures_delta`；epaint 0.38.1 在 debug 构建下会在 Drop
/// 仍含未应用增量时 panic（`Dropped TexturesDelta with N unapplied deltas`），
/// 故按上游契约显式 `clear()`（`TexturesDelta::clear`）后再返回。
pub(crate) fn run_ui_headless(
    ctx: &eframe::egui::Context,
    raw: eframe::egui::RawInput,
    run_ui: impl FnMut(&mut eframe::egui::Ui),
) -> eframe::egui::FullOutput {
    let mut output = ctx.run_ui(raw, run_ui);
    output.textures_delta.clear();
    output
}

/// 返回 GUI crate 的版本号（用于状态栏与 `--help`）。
pub fn crate_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// 返回 GUI 发行号：发布打包时由 `scripts/package_gui_dist.ps1` 经
/// `LIIKESIM_RELEASE_VERSION` 注入；开发构建未注入时由 `gui/build.rs` 填 `dev`。
pub fn release_version() -> &'static str {
    env!("LIIKESIM_RELEASE_VERSION")
}

/// 返回构建时注入的 git 提交号；开发构建未注入时由 `gui/build.rs` 填 `unknown`。
pub fn git_commit() -> &'static str {
    env!("LIIKESIM_GIT_COMMIT")
}

/// 返回单行版本横幅：`发行版 <release> / crate <crate> / commit <commit>`。
///
/// `--help`、启动行与 `--bench` 标题共用本横幅（见 `gui/src/main.rs`）。
pub fn version_banner() -> String {
    format!(
        "发行版 {} / crate {} / commit {}",
        release_version(),
        crate_version(),
        git_commit()
    )
}

/// 默认路网候选列表：先仓库开发态路径，再发布包随包样例回落（可执行文件同目录
/// `sample/m4_with_dcp.xml` 与 CWD 相对 `sample/m4_with_dcp.xml`）。
fn network_path_candidates(
    manifest_dir: &std::path::Path,
    exe_dir: Option<&std::path::Path>,
) -> Vec<std::path::PathBuf> {
    let mut candidates = vec![
        std::path::PathBuf::from("runs/highM_decoded.xml"),
        std::path::PathBuf::from("../runs/highM_decoded.xml"),
    ];
    if let Some(dir) = exe_dir {
        candidates.push(dir.join("sample").join("m4_with_dcp.xml"));
    }
    candidates.push(std::path::PathBuf::from("sample/m4_with_dcp.xml"));
    candidates.push(manifest_dir.join("../runs/highM_decoded.xml"));
    candidates
}

/// 在候选列表中选第一个存在的路径；都不存在时返回最后一项（源码态候选，供报错提示）。
fn pick_existing_network_path(
    candidates: &[std::path::PathBuf],
    exists: impl Fn(&std::path::Path) -> bool,
) -> std::path::PathBuf {
    for path in candidates {
        if exists(path) {
            return path.clone();
        }
    }
    candidates[candidates.len() - 1].clone()
}

/// 解析默认路网路径：优先仓库 `runs/highM_decoded.xml` 的常见相对位置，
/// 其次回落可执行文件同目录 `sample/m4_with_dcp.xml`（发布包随包样例），
/// 最后回落到运行时工作区的默认路网（源码态启动）。
///
/// 找不到时仍返回源码态候选路径，由调用方给出明确的「读取路网失败」错误。
pub fn default_network_path() -> std::path::PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(std::path::Path::to_path_buf));
    let candidates = network_path_candidates(
        &experiment::repo_root().join("gui"),
        exe_dir.as_deref(),
    );
    pick_existing_network_path(&candidates, |path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_run_ui_clears_texture_deltas_before_output_drops() {
        // 回归守卫：真实 egui 首帧会产生字体纹理增量；若丢弃输出前未清空，
        // debug 构建下 epaint 的 Drop 断言会 panic（批次 163 修复的 18 条失败根因）。
        let ctx = eframe::egui::Context::default();
        let output = run_ui_headless(
            &ctx,
            eframe::egui::RawInput::default(),
            |ui| {
                ui.label("纹理增量清理检查");
            },
        );
        assert!(output.textures_delta.is_empty());
    }

    #[test]
    fn default_network_candidates_include_packaged_sample_fallback() {
        let manifest = std::path::Path::new("C:/repo/gui");
        let exe_dir = std::path::Path::new("C:/dist/liikesim-gui-0.1.0-win64");
        let candidates = network_path_candidates(manifest, Some(exe_dir));
        assert_eq!(candidates[0], std::path::PathBuf::from("runs/highM_decoded.xml"));
        assert_eq!(candidates[1], std::path::PathBuf::from("../runs/highM_decoded.xml"));
        let packaged_sample = exe_dir.join("sample").join("m4_with_dcp.xml");
        assert_eq!(candidates[2], packaged_sample);
        assert_eq!(candidates[3], std::path::PathBuf::from("sample/m4_with_dcp.xml"));
        assert_eq!(candidates[4], manifest.join("../runs/highM_decoded.xml"));
        // 发布包场景（仓库 runs/ 不存在）：exe 同目录 sample 先于编译期仓库路径被选中。
        let selected =
            pick_existing_network_path(&candidates, |path| path == packaged_sample.as_path());
        assert_eq!(selected, packaged_sample);
        // 全部不存在时回落到最后一项（源码态候选），保留既有报错语义。
        let none = pick_existing_network_path(&candidates, |_| false);
        assert_eq!(none, candidates[4]);
    }

    #[test]
    fn version_banner_contains_release_crate_and_commit_fields() {
        let banner = version_banner();
        assert_eq!(
            banner,
            format!(
                "发行版 {} / crate {} / commit {}",
                release_version(),
                crate_version(),
                git_commit()
            ),
            "横幅格式须与 `发行版 <release> / crate <crate> / commit <commit>` 一致"
        );
        assert!(banner.contains("发行版 "));
        assert!(banner.contains(" / crate "));
        assert!(banner.contains(" / commit "));
        assert!(banner.contains(crate_version()));
        assert!(!release_version().is_empty());
        assert!(!git_commit().is_empty());
        assert!(!banner.contains('\n'), "单行横幅不得含换行：{banner}");
    }

    /// 本次构建的发行号是否由构建脚本从环境变量注入。
    fn release_version_injected() -> bool {
        env!("LIIKESIM_RELEASE_VERSION_INJECTED") == "1"
    }

    /// 本次构建的提交号是否由构建脚本从环境变量注入。
    fn commit_injected() -> bool {
        env!("LIIKESIM_GIT_COMMIT_INJECTED") == "1"
    }

    #[test]
    fn unset_injection_defaults_to_dev_release_and_unknown_commit() {
        if !release_version_injected() {
            assert_eq!(
                release_version(),
                "dev",
                "未注入发行号时必须显示 dev（不得用 crate 号冒充）"
            );
            assert_ne!(release_version(), crate_version());
        }
        if !commit_injected() {
            assert_eq!(git_commit(), "unknown", "未注入提交号时必须显示 unknown");
        }
        assert!(!release_version().is_empty());
        assert!(!git_commit().is_empty());
    }
}
