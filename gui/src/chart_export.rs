//! G3 单图导出：零依赖自实现 SVG 与 PNG（`gui/Cargo.toml` 不新增依赖）。
//!
//! - SVG：矢量折线 + 标题/轴标签/图例；文本经 XML 转义，输出确定性（无时间戳/随机数）。
//! - PNG：RGB 画布上光栅化折线（无字体 ⇒ 不画文字），用 **stored deflate 块** 手写 zlib 流
//!   （PNG 必须 zlib 包装，但 stored block 不需压缩算法）；CRC32/Adler32 自实现。
//! - 口径与 `results::ChartData` 一致；非法尺寸（0 / 过大）返回 `Err`，不 panic。

use std::fs;
use std::path::{Path, PathBuf};

use crate::results::ChartData;

/// 默认导出尺寸（与结果面板单图一致）。
pub const DEFAULT_WIDTH: u32 = 800;
/// 默认导出高度。
pub const DEFAULT_HEIGHT: u32 = 480;
/// 允许的最大导出边长（防误传巨大值耗尽内存）。
pub const MAX_DIMENSION: u32 = 4096;

/// 图表导出格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartFormat {
    /// PNG（RGB 8-bit，stored deflate）。
    Png,
    /// SVG（文本）。
    Svg,
}

impl ChartFormat {
    /// 文件扩展名（不含点）。
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
        }
    }
}

/// 把图表渲染为 SVG 文本。
pub fn chart_to_svg(chart: &ChartData, width: u32, height: u32) -> String {
    let (w, h) = clamp_dims(width, height);
    let plot = PlotBox::new(w, h);
    let bounds = DataBounds::from_chart(chart);
    let mut out = String::new();
    out.push_str(&format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n"
    ));
    out.push_str(&format!(
        "<rect x=\"0\" y=\"0\" width=\"{w}\" height=\"{h}\" fill=\"#ffffff\"/>\n"
    ));
    out.push_str(&format!(
        "<text x=\"{}\" y=\"20\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"14\" fill=\"#222222\">{}</text>\n",
        w as f64 / 2.0,
        escape_xml(&chart.title)
    ));
    out.push_str(&format!(
        "<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#444444\" stroke-width=\"1\"/>\n",
        plot.left, plot.bottom, plot.right, plot.bottom
    ));
    out.push_str(&format!(
        "<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"#444444\" stroke-width=\"1\"/>\n",
        plot.left, plot.top, plot.left, plot.bottom
    ));
    out.push_str(&format!(
        "<text x=\"{:.2}\" y=\"{}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"12\" fill=\"#444444\">{}</text>\n",
        (plot.left + plot.right) / 2.0,
        h as f64 - 8.0,
        escape_xml(&chart.x_label)
    ));
    out.push_str(&format!(
        "<text x=\"14\" y=\"{:.2}\" text-anchor=\"middle\" transform=\"rotate(-90 14 {:.2})\" font-family=\"sans-serif\" font-size=\"12\" fill=\"#444444\">{}</text>\n",
        (plot.top + plot.bottom) / 2.0,
        (plot.top + plot.bottom) / 2.0,
        escape_xml(&chart.y_label)
    ));
    if bounds.empty {
        out.push_str(&format!(
            "<text x=\"{:.2}\" y=\"{:.2}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"12\" fill=\"#888888\">暂无数据</text>\n",
            (plot.left + plot.right) / 2.0,
            (plot.top + plot.bottom) / 2.0
        ));
    }
    for (index, series) in chart.series.iter().enumerate() {
        let color = crate::results::chart_series_color_hex(index);
        let mut path = String::new();
        let mut started = false;
        for point in &series.points {
            if !point[0].is_finite() || !point[1].is_finite() {
                continue;
            }
            let (Some(x), Some(y)) = (bounds.map_x(point[0], &plot), bounds.map_y(point[1], &plot))
            else {
                continue;
            };
            path.push_str(if started { " L" } else { "M" });
            path.push_str(&format!("{x:.2} {y:.2}"));
            started = true;
        }
        if started {
            out.push_str(&format!(
                "<path d=\"{path}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"2\"/>\n"
            ));
        }
        // 图例（每项一行，最多 12 项，避免画布溢出）
        if index < 12 {
            let ly = 38.0 + index as f64 * 14.0;
            out.push_str(&format!(
                "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"8\" height=\"8\" fill=\"{color}\"/>\n",
                plot.right - 120.0,
                ly - 7.0
            ));
            out.push_str(&format!(
                "<text x=\"{:.2}\" y=\"{:.2}\" font-family=\"sans-serif\" font-size=\"10\" fill=\"#333333\">{}</text>\n",
                plot.right - 108.0,
                ly,
                escape_xml(&series.name)
            ));
        }
    }
    out.push_str("</svg>\n");
    out
}

/// 把图表光栅化为 PNG 字节（RGB 8-bit，无交错）。
pub fn chart_to_png(chart: &ChartData, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let (w, h) = validate_dims(width, height)?;
    let plot = PlotBox::new(w, h);
    let bounds = DataBounds::from_chart(chart);
    let mut pixels = vec![255_u8; w as usize * h as usize * 3];
    draw_rect_outline(
        &mut pixels,
        w,
        h,
        (plot.left as i32, plot.top as i32),
        (plot.right as i32, plot.bottom as i32),
        [68, 68, 68],
    );
    for (index, series) in chart.series.iter().enumerate() {
        let color = crate::results::chart_series_color(index);
        let mut prev: Option<(f64, f64)> = None;
        for point in &series.points {
            if !point[0].is_finite() || !point[1].is_finite() {
                prev = None;
                continue;
            }
            let (Some(x), Some(y)) = (bounds.map_x(point[0], &plot), bounds.map_y(point[1], &plot))
            else {
                prev = None;
                continue;
            };
            if let Some((px, py)) = prev {
                draw_line(&mut pixels, w, h, px, py, x, y, color);
            }
            prev = Some((x, y));
        }
    }
    Ok(encode_png(&pixels, w, h))
}

/// 编码 RGB 像素为 PNG（filter 0 + stored deflate + IEND）。
pub fn encode_png(pixels: &[u8], width: u32, height: u32) -> Vec<u8> {
    let row_len = width as usize * 3 + 1;
    let mut raw = Vec::with_capacity(row_len * height as usize);
    for y in 0..height as usize {
        raw.push(0); // filter type 0
        let start = y * width as usize * 3;
        raw.extend_from_slice(&pixels[start..start + width as usize * 3]);
    }
    // zlib: CMF=0x78, FLG=0x01（check bits 合法），随后 stored deflate 块。
    let mut zlib = vec![0x78, 0x01];
    let mut offset = 0usize;
    if raw.is_empty() {
        zlib.extend_from_slice(&[0x01, 0x00, 0x00, 0xff, 0xff]);
    }
    while offset < raw.len() {
        let chunk_len = (raw.len() - offset).min(65_535);
        let final_block = offset + chunk_len == raw.len();
        zlib.push(u8::from(final_block));
        let len = chunk_len as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + chunk_len]);
        offset += chunk_len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = Vec::with_capacity(zlib.len() + 64);
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit, truecolor RGB, no interlace
    push_chunk(&mut out, b"IHDR", &ihdr);
    push_chunk(&mut out, b"IDAT", &zlib);
    push_chunk(&mut out, b"IEND", &[]);
    out
}

/// 写图表到文件：返回写入路径；尺寸非法或写失败返回错误（不 panic）。
pub fn write_chart(
    path: &Path,
    chart: &ChartData,
    format: ChartFormat,
) -> Result<PathBuf, String> {
    match format {
        ChartFormat::Svg => {
            let (w, h) = validate_dims(DEFAULT_WIDTH, DEFAULT_HEIGHT)?;
            fs::write(path, chart_to_svg(chart, w, h))
                .map_err(|e| format!("写入 SVG 失败 {}：{e}", path.display()))?;
        }
        ChartFormat::Png => {
            let bytes = chart_to_png(chart, DEFAULT_WIDTH, DEFAULT_HEIGHT)?;
            fs::write(path, bytes).map_err(|e| format!("写入 PNG 失败 {}：{e}", path.display()))?;
        }
    }
    Ok(path.to_path_buf())
}

fn validate_dims(width: u32, height: u32) -> Result<(u32, u32), String> {
    if width == 0 || height == 0 {
        return Err("导出尺寸必须大于 0".to_string());
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(format!("导出尺寸超过上限 {MAX_DIMENSION}"));
    }
    if width as u64 * height as u64 * 3 > 64 * 1024 * 1024 {
        return Err("导出像素缓冲超过 64 MiB 上限".to_string());
    }
    Ok((width, height))
}

fn clamp_dims(width: u32, height: u32) -> (u32, u32) {
    (
        width.clamp(1, MAX_DIMENSION),
        height.clamp(1, MAX_DIMENSION),
    )
}

fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

struct PlotBox {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

impl PlotBox {
    fn new(width: u32, height: u32) -> Self {
        let w = f64::from(width);
        let h = f64::from(height);
        let left = (w * 0.09).max(28.0).min(w * 0.4);
        let right = (w - (w * 0.04).max(10.0)).max(left + 1.0);
        let top = (h * 0.1).max(24.0).min(h * 0.4);
        let bottom = (h - (h * 0.1).max(24.0)).max(top + 1.0);
        Self {
            left,
            right,
            top,
            bottom,
        }
    }
}

#[derive(Clone, Copy)]
struct DataBounds {
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
    empty: bool,
}

impl DataBounds {
    fn from_chart(chart: &ChartData) -> Self {
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        let mut any = false;
        for series in &chart.series {
            for point in &series.points {
                if !point[0].is_finite() || !point[1].is_finite() {
                    continue;
                }
                any = true;
                min_x = min_x.min(point[0]);
                max_x = max_x.max(point[0]);
                min_y = min_y.min(point[1]);
                max_y = max_y.max(point[1]);
            }
        }
        if !any {
            return Self {
                min_x: 0.0,
                max_x: 1.0,
                min_y: 0.0,
                max_y: 1.0,
                empty: true,
            };
        }
        if (max_x - min_x).abs() < f64::EPSILON {
            min_x -= 1.0;
            max_x += 1.0;
        }
        if (max_y - min_y).abs() < f64::EPSILON {
            min_y -= 1.0;
            max_y += 1.0;
        }
        Self {
            min_x,
            max_x,
            min_y,
            max_y,
            empty: false,
        }
    }

    fn map_x(self, x: f64, plot: &PlotBox) -> Option<f64> {
        if self.empty {
            return None;
        }
        let t = (x - self.min_x) / (self.max_x - self.min_x);
        t.is_finite()
            .then(|| plot.left + t.clamp(0.0, 1.0) * (plot.right - plot.left))
    }

    fn map_y(self, y: f64, plot: &PlotBox) -> Option<f64> {
        if self.empty {
            return None;
        }
        let t = (y - self.min_y) / (self.max_y - self.min_y);
        t.is_finite()
            .then(|| plot.bottom - t.clamp(0.0, 1.0) * (plot.bottom - plot.top))
    }
}

fn put_pixel(pixels: &mut [u8], w: u32, h: u32, x: i32, y: i32, color: [u8; 3]) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let idx = (y as usize * w as usize + x as usize) * 3;
    pixels[idx..idx + 3].copy_from_slice(&color);
}

fn draw_rect_outline(
    pixels: &mut [u8],
    w: u32,
    h: u32,
    a: (i32, i32),
    b: (i32, i32),
    color: [u8; 3],
) {
    let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
    let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
    for x in x0..=x1 {
        put_pixel(pixels, w, h, x, y0, color);
        put_pixel(pixels, w, h, x, y1, color);
    }
    for y in y0..=y1 {
        put_pixel(pixels, w, h, x0, y, color);
        put_pixel(pixels, w, h, x1, y, color);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_line(
    pixels: &mut [u8],
    w: u32,
    h: u32,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    color: [u8; 3],
) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let steps = dx.abs().max(dy.abs()).ceil() as i32;
    if steps <= 0 {
        put_pixel(pixels, w, h, x0.round() as i32, y0.round() as i32, color);
        return;
    }
    for step in 0..=steps {
        let t = f64::from(step) / f64::from(steps);
        let x = x0 + dx * t;
        let y = y0 + dy * t;
        let xi = x.round() as i32;
        let yi = y.round() as i32;
        // 2×2 粗线（单像素在 800×480 缩放导出下过细）
        for ox in 0..2 {
            for oy in 0..2 {
                put_pixel(pixels, w, h, xi + ox, yi + oy, color);
            }
        }
    }
}

fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = crc32_update(0xffff_ffff, kind);
    crc = crc32_update(crc, data);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn crc32_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let mut a = 1_u32;
    let mut b = 0_u32;
    for &byte in bytes {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::results::ChartSeries;

    fn sample_chart() -> ChartData {
        ChartData {
            title: "断面流量 <测试> & \"A\"".to_string(),
            x_label: "时间 (s)".to_string(),
            y_label: "流量 (veh/h)".to_string(),
            series: vec![ChartSeries {
                name: "5号断面".to_string(),
                points: vec![[0.0, 0.0], [1.0, 3600.0], [2.0, 1800.0]],
            }],
        }
    }

    #[test]
    fn svg_contains_escaped_text_and_path() {
        let svg = chart_to_svg(&sample_chart(), 800, 480);
        assert!(svg.starts_with("<?xml"));
        assert!(svg.contains("viewBox=\"0 0 800 480\""));
        assert!(svg.contains("断面流量 &lt;测试&gt; &amp; &quot;A&quot;"));
        assert!(svg.contains("<path d=\"M"));
        assert!(svg.contains("5号断面"));
        assert!(svg.ends_with("</svg>\n"));
    }

    #[test]
    fn svg_colors_come_from_shared_palette() {
        let mut chart = sample_chart();
        chart.series.push(ChartSeries {
            name: "6号断面".to_string(),
            points: vec![[0.0, 0.0], [1.0, 1800.0], [2.0, 900.0]],
        });
        let svg = chart_to_svg(&chart, 800, 480);
        assert!(svg.contains("stroke=\"#1f77b4\""), "series 0 must use shared palette");
        assert!(svg.contains("stroke=\"#ff7f0e\""), "series 1 must use shared palette");
        assert!(svg.contains("fill=\"#1f77b4\""));
        assert!(svg.contains("fill=\"#ff7f0e\""));
    }

    #[test]
    fn svg_empty_chart_has_placeholder_and_no_path() {
        let chart = ChartData {
            title: "空".into(),
            x_label: "x".into(),
            y_label: "y".into(),
            series: Vec::new(),
        };
        let svg = chart_to_svg(&chart, 0, 99999);
        assert!(svg.contains("暂无数据"));
        assert!(!svg.contains("<path d="));
        // 尺寸被夹到合法范围
        assert!(svg.contains("width=\"1\""));
        assert!(svg.contains(&format!("height=\"{MAX_DIMENSION}\"")));
    }

    #[test]
    fn png_has_valid_signature_chunks_and_dimensions() {
        let png = chart_to_png(&sample_chart(), 320, 200).expect("png");
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        // IHDR
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 320);
        assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 200);
        assert_eq!(png[24..29], [8, 2, 0, 0, 0]);
        assert!(png.windows(4).any(|w| w == b"IDAT"));
        assert!(png.windows(4).any(|w| w == b"IEND"));
        // 解回 IDAT 的 stored deflate：能还原出全部 filter-0 扫描线
        let idat_pos = png.windows(4).position(|w| w == b"IDAT").unwrap();
        let idat_len =
            u32::from_be_bytes(png[idat_pos - 4..idat_pos].try_into().unwrap()) as usize;
        let zdata = &png[idat_pos + 4..idat_pos + 4 + idat_len];
        assert_eq!(&zdata[..2], &[0x78, 0x01]);
        let mut decoded = Vec::new();
        let mut p = 2;
        loop {
            let header = zdata[p];
            let len = u16::from_le_bytes([zdata[p + 1], zdata[p + 2]]) as usize;
            decoded.extend_from_slice(&zdata[p + 5..p + 5 + len]);
            p += 5 + len;
            if header & 1 == 1 {
                break;
            }
        }
        assert_eq!(decoded.len(), (320 * 3 + 1) * 200);
        assert!(decoded.chunks(320 * 3 + 1).all(|row| row[0] == 0));
    }

    #[test]
    fn png_pixels_differ_from_blank_when_series_present() {
        let png = chart_to_png(&sample_chart(), 120, 80).expect("png");
        let idat_pos = png.windows(4).position(|w| w == b"IDAT").unwrap();
        let idat_len =
            u32::from_be_bytes(png[idat_pos - 4..idat_pos].try_into().unwrap()) as usize;
        let zdata = &png[idat_pos + 4..idat_pos + 4 + idat_len];
        let len = u16::from_le_bytes([zdata[3], zdata[4]]) as usize;
        let raw = &zdata[7..7 + len];
        let blank = raw
            .chunks(120 * 3 + 1)
            .skip(1)
            .take(79)
            .all(|row| row[1..].iter().all(|&b| b == 255));
        assert!(!blank, "有曲线/坐标轴时画布应有非白像素");
    }

    #[test]
    fn invalid_dimensions_return_err() {
        assert!(chart_to_png(&sample_chart(), 0, 100).is_err());
        assert!(chart_to_png(&sample_chart(), MAX_DIMENSION + 1, 100).is_err());
    }

    #[test]
    fn write_chart_writes_svg_and_png() {
        let dir = std::env::temp_dir().join(format!(
            "liikesim-gui-chart-export-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let svg_path = dir.join("a.svg");
        let png_path = dir.join("a.png");
        write_chart(&svg_path, &sample_chart(), ChartFormat::Svg).unwrap();
        write_chart(&png_path, &sample_chart(), ChartFormat::Png).unwrap();
        assert!(fs::read_to_string(&svg_path).unwrap().contains("<svg"));
        assert_eq!(&fs::read(&png_path).unwrap()[..8], b"\x89PNG\r\n\x1a\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn crc_and_adler_match_known_vectors() {
        assert_eq!(crc32_update(0xffff_ffff, b"123456789") ^ 0xffff_ffff, 0xcbf4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
    }
}