//! 无窗性能基准：`--bench <N>`。
//!
//! 两段实测：
//! 1. `Simulator::view_frame(seq)` 的 DTO 构建耗时与 DTO JSON 体积（无窗、不依赖 GPU）；
//! 2. 无窗 egui 布局 + tessellation：用真实 [`GuiApp`] 整个面板树跑 `Context::run_ui` 并
//!    `tessellate`，记录每帧 UI 耗时与形状/顶点规模（批次 158 / T-914A）。
//!
//! 注意：两段都测不到 GPU 上屏耗时与真实窗口帧率（后者由 `--smoke-seconds` + `tools/gui_smoke_check.py`）。

use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui;

use liikesim_rs::network::load_network;
use liikesim_rs::sim::Simulator;

/// 基准结果（`--bench` 文本输出的数据源）。
#[derive(Debug, Clone, PartialEq)]
pub struct BenchReport {
    /// 基准推进的仿真步数（帧数）。
    pub steps: usize,
    /// 静态视图 JSON 字节数（`serde_json::to_vec`）。
    pub static_json_bytes: usize,
    /// 帧 JSON 字节数最小值。
    pub frame_json_min: usize,
    /// 帧 JSON 字节数最大值。
    pub frame_json_max: usize,
    /// 帧 JSON 字节数平均值。
    pub frame_json_mean: f64,
    /// 最后一步帧 JSON 字节数。
    pub frame_json_last: usize,
    /// `view_frame` 耗时 p50（微秒）。
    pub view_us_p50: f64,
    /// `view_frame` 耗时 p95（微秒）。
    pub view_us_p95: f64,
    /// `view_frame` 耗时 p99（微秒）。
    pub view_us_p99: f64,
    /// `view_frame` 耗时最大值（微秒）。
    pub view_us_max: f64,
    /// `view_frame` 耗时平均值（微秒）。
    pub view_us_mean: f64,
    /// 在网车辆数最小值。
    pub vehicles_min: usize,
    /// 在网车辆数最大值。
    pub vehicles_max: usize,
    /// 在网车辆数平均值。
    pub vehicles_mean: f64,
    /// 总墙钟耗时（毫秒，含 `step` + `view_frame` + JSON 序列化）。
    pub total_wall_ms: f64,
    /// 每秒推进的仿真步数（steps / wall）。
    pub steps_per_sec: f64,
    /// 无窗 UI 布局计时帧数（`steps` 上限 60）。
    pub ui_frames: usize,
    /// 单帧 UI（完整面板布局 + tessellate）耗时 p50（微秒）。
    pub ui_us_p50: f64,
    /// 单帧 UI 耗时 p95（微秒）。
    pub ui_us_p95: f64,
    /// 单帧 UI 耗时 p99（微秒）。
    pub ui_us_p99: f64,
    /// 单帧 UI 耗时最大值（微秒）。
    pub ui_us_max: f64,
    /// 单帧 UI 耗时平均值（微秒）。
    pub ui_us_mean: f64,
    /// 每帧生成的 `ClippedShape` 数平均值。
    pub ui_shapes_mean: f64,
    /// 每帧 tessellate 后的网格顶点数平均值。
    pub ui_vertices_mean: f64,
}

/// 最近秩百分位（`p ∈ [0, 100]`；输入须已升序且非空）。
pub fn percentile_sorted(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let clamped = if p.is_finite() { p.clamp(0.0, 100.0) } else { 0.0 };
    let rank = (clamped / 100.0 * (sorted.len() - 1) as f64).round() as usize;
    sorted[rank.min(sorted.len() - 1)]
}

/// 运行无窗基准：推进 `steps` 步，每步 `step()` 后调用 `view_frame(seq)` 并序列化。
///
/// `steps` 须 ≥ 1；加载路网失败或序列化失败返回 `Err(String)`。
pub fn run_bench(net_path: &Path, dt: f64, steps: usize) -> Result<BenchReport, String> {
    if steps == 0 {
        return Err("--bench 步数必须 ≥ 1".to_string());
    }
    let started = Instant::now();
    let net = load_network(net_path)?;
    let mut sim = Simulator::new(net, dt);
    let static_bytes = serde_json::to_vec(&sim.view_static())
        .map_err(|err| format!("静态视图序列化失败: {err}"))?
        .len();

    let mut view_us = Vec::with_capacity(steps);
    let mut frame_json_min = usize::MAX;
    let mut frame_json_max = 0usize;
    let mut frame_json_sum = 0usize;
    let mut frame_json_last = 0usize;
    let mut vehicles_min = usize::MAX;
    let mut vehicles_max = 0usize;
    let mut vehicles_sum = 0usize;

    for seq in 1..=steps {
        sim.step();
        let t0 = Instant::now();
        let frame = sim.view_frame(seq as u64);
        let elapsed_us = t0.elapsed().as_nanos() as f64 / 1000.0;
        view_us.push(elapsed_us);

        let json_len = serde_json::to_vec(&frame)
            .map_err(|err| format!("帧视图序列化失败: {err}"))?
            .len();
        frame_json_min = frame_json_min.min(json_len);
        frame_json_max = frame_json_max.max(json_len);
        frame_json_sum += json_len;
        frame_json_last = json_len;

        let vehicle_count = frame.vehicles.len();
        vehicles_min = vehicles_min.min(vehicle_count);
        vehicles_max = vehicles_max.max(vehicle_count);
        vehicles_sum += vehicle_count;
    }

    let total_wall_ms = started.elapsed().as_secs_f64() * 1000.0;
    let view_us_mean = view_us.iter().sum::<f64>() / view_us.len() as f64;
    let mut sorted_us = view_us;
    sorted_us.sort_by(|a, b| a.total_cmp(b));
    let view_us_max = *sorted_us.last().unwrap_or(&0.0);
    let vehicles_mean = vehicles_sum as f64 / steps as f64;
    let steps_per_sec = if total_wall_ms > 0.0 {
        steps as f64 / (total_wall_ms / 1000.0)
    } else {
        0.0
    };

    // 第二段：无窗 egui 布局 + tessellation（真实 GuiApp 全界面）。
    let ui_frames = steps.min(60);
    let ctx = egui::Context::default();
    let mut app = crate::app::GuiApp::new_headless(&ctx, net_path.to_path_buf(), dt);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
    let raw_input = || egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    // 预热：让 worker 的 Static/Frame 事件到达并完成首帧字体/布局缓存。
    for _ in 0..5 {
        let mut output = ctx.run_ui(raw_input(), |ui| app.bench_frame(ui));
        output.textures_delta.clear();
        let _ = ctx.tessellate(output.shapes, output.pixels_per_point);
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut ui_us = Vec::with_capacity(ui_frames);
    let mut ui_shapes_sum = 0usize;
    let mut ui_vertices_sum = 0usize;
    for _ in 0..ui_frames {
        let t0 = Instant::now();
        let mut output = ctx.run_ui(raw_input(), |ui| app.bench_frame(ui));
        output.textures_delta.clear();
        ui_shapes_sum += output.shapes.len();
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        let mut vertices = 0usize;
        for primitive in &primitives {
            if let egui::epaint::Primitive::Mesh(mesh) = &primitive.primitive {
                vertices += mesh.vertices.len();
            }
        }
        ui_vertices_sum += vertices;
        ui_us.push(t0.elapsed().as_nanos() as f64 / 1000.0);
    }
    let ui_us_mean = ui_us.iter().sum::<f64>() / ui_us.len() as f64;
    let mut sorted_ui_us = ui_us;
    sorted_ui_us.sort_by(|a, b| a.total_cmp(b));
    let ui_us_max = *sorted_ui_us.last().unwrap_or(&0.0);

    Ok(BenchReport {
        steps,
        static_json_bytes: static_bytes,
        frame_json_min,
        frame_json_max,
        frame_json_mean: frame_json_sum as f64 / steps as f64,
        frame_json_last,
        view_us_p50: percentile_sorted(&sorted_us, 50.0),
        view_us_p95: percentile_sorted(&sorted_us, 95.0),
        view_us_p99: percentile_sorted(&sorted_us, 99.0),
        view_us_max,
        view_us_mean,
        vehicles_min,
        vehicles_max,
        vehicles_mean,
        total_wall_ms,
        steps_per_sec,
        ui_frames,
        ui_us_p50: percentile_sorted(&sorted_ui_us, 50.0),
        ui_us_p95: percentile_sorted(&sorted_ui_us, 95.0),
        ui_us_p99: percentile_sorted(&sorted_ui_us, 99.0),
        ui_us_max,
        ui_us_mean,
        ui_shapes_mean: ui_shapes_sum as f64 / ui_frames as f64,
        ui_vertices_mean: ui_vertices_sum as f64 / ui_frames as f64,
    })
}

/// 格式化为多行文本（供 CLI 打印与证据落盘）。
pub fn format_report(report: &BenchReport) -> String {
    format!(
        "steps={}\n\
         static_view_json_bytes={}\n\
         frame_view_json_bytes min={} mean={:.1} max={} last={}\n\
         view_frame_us p50={:.2} p95={:.2} p99={:.2} max={:.2} mean={:.2}\n\
         vehicle_count min={} max={} mean={:.2}\n\
         total_wall_ms={:.2} steps_per_sec={:.1}\n\
         ui_egui_us p50={:.2} p95={:.2} p99={:.2} max={:.2} mean={:.2} frames={}\n\
         ui_egui_shapes_mean={:.1} ui_egui_vertices_mean={:.1}",
        report.steps,
        report.static_json_bytes,
        report.frame_json_min,
        report.frame_json_mean,
        report.frame_json_max,
        report.frame_json_last,
        report.view_us_p50,
        report.view_us_p95,
        report.view_us_p99,
        report.view_us_max,
        report.view_us_mean,
        report.vehicles_min,
        report.vehicles_max,
        report.vehicles_mean,
        report.total_wall_ms,
        report.steps_per_sec,
        report.ui_us_p50,
        report.ui_us_p95,
        report.ui_us_p99,
        report.ui_us_max,
        report.ui_us_mean,
        report.ui_frames,
        report.ui_shapes_mean,
        report.ui_vertices_mean,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_sorted_matches_nearest_rank() {
        let values: Vec<f64> = (1..=100).map(|v| v as f64).collect();
        assert_eq!(percentile_sorted(&values, 50.0), 51.0);
        assert_eq!(percentile_sorted(&values, 95.0), 95.0);
        assert_eq!(percentile_sorted(&values, 99.0), 99.0);
        assert_eq!(percentile_sorted(&values, 100.0), 100.0);
        assert_eq!(percentile_sorted(&values, 0.0), 1.0);
        assert_eq!(percentile_sorted(&[], 50.0), 0.0);
        assert_eq!(percentile_sorted(&[1.0, 2.0, 3.0], f64::NAN), 1.0);
        assert_eq!(percentile_sorted(&[1.0, 2.0, 3.0], 200.0), 3.0);
    }

    #[test]
    fn run_bench_rejects_zero_steps() {
        assert!(run_bench(Path::new("does-not-exist.xml"), 0.1, 0).is_err());
    }

    #[test]
    fn run_bench_on_minimal_network_produces_finite_stats() {
        let path = std::env::temp_dir().join(format!(
            "liikesim_gui_bench_test_{}.xml",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" length="100.0" width="3.5" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="30.0" width="3.5"/>
  </lanes>
</root>"#,
        )
        .expect("写临时路网");
        let result = run_bench(&path, 0.1, 5);
        let _ = std::fs::remove_file(&path);
        let report = result.expect("基准应成功");
        assert_eq!(report.steps, 5);
        assert!(report.static_json_bytes > 0);
        assert!(report.frame_json_min > 0);
        assert!(report.frame_json_max >= report.frame_json_min);
        assert!(report.frame_json_last >= report.frame_json_min);
        assert!(report.view_us_mean >= 0.0);
        assert!(report.view_us_max >= report.view_us_p99);
        assert!(report.view_us_p99 >= report.view_us_p95);
        assert!(report.view_us_p95 >= report.view_us_p50);
        assert!(report.total_wall_ms > 0.0);
        assert!(report.steps_per_sec.is_finite());
        assert!(report.vehicles_mean >= report.vehicles_min as f64);
        assert!(report.vehicles_mean <= report.vehicles_max as f64);
        assert_eq!(report.ui_frames, 5);
        assert!(report.ui_us_mean >= 0.0);
        assert!(report.ui_us_max >= report.ui_us_p99);
        assert!(report.ui_us_p99 >= report.ui_us_p95);
        assert!(report.ui_us_p95 >= report.ui_us_p50);
        assert!(report.ui_shapes_mean > 0.0);
        assert!(report.ui_vertices_mean > 0.0);
        let text = format_report(&report);
        assert!(text.contains("view_frame_us"));
        assert!(text.contains("vehicle_count"));
        assert!(text.contains("ui_egui_us"));
        assert!(text.contains("ui_egui_shapes_mean"));
    }
}