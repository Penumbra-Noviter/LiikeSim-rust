//! 中文字体打包（TD-226）：随二进制嵌入 OFL 子集字体，不再依赖系统字体目录。
//!
//! 字体资产 = `gui/assets/NotoSansSC-subset.ttf`（源 `NotoSansSC-VF.ttf`，Noto Sans SC，
//! SIL Open Font License 1.1，许可全文见 `gui/assets/OFL.txt`）：字符集 = 可打印 ASCII +
//! GUI 源码中全部非 ASCII 字符 + GB2312 一级常用汉字（3755 字）+ 常用中文标点符号，
//! 合计 3901 个字符 / 2,031,900 字节（源字体 17,773,244 字节）。子集生成脚本是一次性工具
//! （`.scratch/gui-g1-remaining/make_font_subset.py`，不入库、非运行时依赖）。
//!
//! 运行时注册为 Proportional / Monospace 的回退字体；系统字体回退仍保留在 `app.rs`
//! （仅当嵌入字体不可用时才走系统字体）。

use std::sync::Arc;

use eframe::egui::{Context, FontData, FontDefinitions, FontFamily};

/// 嵌入字体在 `FontDefinitions` 里的 key。
pub const EMBEDDED_FONT_NAME: &str = "embedded_noto_sans_sc";

/// 嵌入的 Noto Sans SC 子集（`include_bytes!`，随二进制发布）。
pub const EMBEDDED_CJK_FONT: &[u8] = include_bytes!("../assets/NotoSansSC-subset.ttf");

/// 把嵌入的中文字体注册为 Proportional / Monospace 的回退字体。
///
/// 返回是否已调用 `set_fonts`（egui 的 `set_fonts` 没有解析错误返回值；唯一可判失败是嵌入
/// 字节为空，构建期 `include_bytes!` 已保证非空。字形可用性由单测 `has_glyphs` 断言）。
pub fn install_embedded_cjk_font(ctx: &Context) -> bool {
    if EMBEDDED_CJK_FONT.is_empty() {
        return false;
    }
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        EMBEDDED_FONT_NAME.to_owned(),
        Arc::new(FontData::from_static(EMBEDDED_CJK_FONT)),
    );
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push(EMBEDDED_FONT_NAME.to_owned());
    }
    ctx.set_fonts(fonts);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{FontId, RawInput, Rect, pos2, vec2};

    #[test]
    fn embedded_font_asset_is_non_empty_and_plausibly_sized() {
        assert_eq!(EMBEDDED_FONT_NAME, "embedded_noto_sans_sc");
        assert!(
            EMBEDDED_CJK_FONT.len() > 100_000,
            "子集字体应含常用汉字（实测 {} 字节）",
            EMBEDDED_CJK_FONT.len()
        );
        // 字体文件魔数（TrueType：00 01 00 00 或 'true'；OpenType：'OTTO'）。
        assert!(
            EMBEDDED_CJK_FONT.starts_with(&[0, 1, 0, 0])
                || EMBEDDED_CJK_FONT.starts_with(b"OTTO")
                || EMBEDDED_CJK_FONT.starts_with(b"true"),
            "嵌入资产应为字体文件"
        );
    }

    #[test]
    fn installed_embedded_font_covers_ui_and_common_cjk_glyphs() {
        let ctx = Context::default();
        assert!(install_embedded_cjk_font(&ctx), "嵌入字体安装应成功");
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0))),
            ..Default::default()
        };
        // 跑一帧让 headless 上下文解析字体（字体在首次布局时载入）。
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            ui.label("检查器 信号灯 事件 实时曲线 打开路网");
        });
        let font_id = FontId::proportional(16.0);
        let ui_text = "检查器信号灯事件实时曲线打开路网平均速度车辆数选中";
        assert!(
            ctx.fonts_mut(|f| f.has_glyphs(&font_id, ui_text)),
            "嵌入字体必须覆盖界面中文字符"
        );
        let common = "京沪高速公路收费站应急车道";
        assert!(
            ctx.fonts_mut(|f| f.has_glyphs(&font_id, common)),
            "GB2312 一级常用字（路网/文件名）必须覆盖"
        );
        let panels_0_6 =
            "场景管理 双实验同步回放 对比分析与报告 复核结果 通过 未通过 缺帧 主线需求曲线 匝道需求曲线";
        assert!(
            ctx.fonts_mut(|f| f.has_glyphs(&font_id, panels_0_6)),
            "0.6.0 面板标签字符必须覆盖"
        );
        assert!(
            ctx.fonts_mut(|f| f.has_glyphs(&font_id, "ABC123 -_./:")),
            "ASCII 可打印字符必须覆盖"
        );
        let mono = FontId::monospace(14.0);
        assert!(
            ctx.fonts_mut(|f| f.has_glyphs(&mono, "离网 12.50s")),
            "等宽族同样挂载回退中文字体"
        );
        // 反例：私用区字符无字形（证明 has_glyphs 不是恒真）。
        assert!(
            !ctx.fonts_mut(|f| f.has_glyphs(&font_id, "\u{E000}")),
            "私用区字符不应被报告为有字形"
        );
    }
}