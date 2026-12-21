//! LiikeSim-rs 的独立 GUI crate。
//!
//! 本 crate 只消费 `liikesim-rs` 的只读投影（`StaticView` / `FrameView`），
//! 不向主库引入 GUI 依赖，也不直接访问 `Simulator` 私有字段。
//! 驱动方式、seq 与 reset 语义见 `controller`；地图坐标变换见 `camera`。

pub mod app;
pub mod bench;
pub mod camera;
pub mod chart_export;
pub mod control;
pub mod control_panel;
pub mod controller;
pub mod events;
pub mod fonts;
pub mod inspect;
pub mod interp;
pub mod net_picker;
pub mod netfile;
pub mod plot;
pub mod prefs;
pub mod render;
pub mod results;
pub mod results_panel;
pub mod road_editor;
pub mod signals;
pub mod smoke;

/// 无头运行一帧 egui，并显式清空输出里的纹理增量。
///
/// 无渲染器消费 `FullOutput.textures_delta`；epaint 0.38.1 在 debug 构建下会在 Drop
/// 仍含未应用增量时 panic（`Dropped TexturesDelta with N unapplied deltas`），
/// 故按上游契约显式 `clear()`（`TexturesDelta::clear`）后再返回。
#[cfg(test)]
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

/// 解析默认路网路径：优先仓库 `runs/highM_decoded.xml` 的常见相对位置，
/// 最后回落到 `CARGO_MANIFEST_DIR/../runs/highM_decoded.xml`（源码态启动）。
///
/// 找不到时仍返回最后候选路径，由调用方给出明确的「读取路网失败」错误。
pub fn default_network_path() -> std::path::PathBuf {
    let candidates = [
        std::path::PathBuf::from("runs/highM_decoded.xml"),
        std::path::PathBuf::from("../runs/highM_decoded.xml"),
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../runs/highM_decoded.xml"),
    ];
    for path in &candidates {
        if path.is_file() {
            return path.clone();
        }
    }
    candidates[2].clone()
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
}