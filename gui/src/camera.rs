//! 世界坐标（米，y 轴向上）↔ 屏幕坐标（像素，y 轴向下）的 2D 相机。
//!
//! 相机只保存 `center`（世界坐标）与 `scale`（像素/米），屏幕矩形由调用方传入，
//! 因此同一相机可在任意画布尺寸下工作；所有退化输入都保证输出有限值（不产生 NaN/除零）。

use eframe::egui::{Pos2, Rect, Vec2};

use liikesim_rs::sim::view::Bounds;

/// 缩放下限（像素/米）。
pub const MIN_SCALE: f64 = 1e-4;
/// 缩放上限（像素/米）。
pub const MAX_SCALE: f64 = 1e4;
/// 退化 bounds / 退化画布时使用的默认缩放（像素/米）。
pub const DEFAULT_SCALE: f64 = 0.1;

/// 2D 相机：`center` 为屏幕中心的 world 坐标，`scale` 为像素/米。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// 世界坐标中心 x（米）。
    pub center_x: f64,
    /// 世界坐标中心 y（米）。
    pub center_y: f64,
    /// 缩放（像素/米）。
    pub scale: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center_x: 0.0,
            center_y: 0.0,
            scale: DEFAULT_SCALE,
        }
    }
}

fn finite_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() { value } else { fallback }
}

impl Camera {
    /// 让 `bounds` 完整落入 `rect`（四周留 `padding` 像素）并居中。
    ///
    /// 退化输入：
    /// - `bounds` 含非有限值、零宽高或全 0（空路网）⇒ 中心取有限中点（否则 0），缩放回落默认值；
    /// - `rect` 宽高非正或 `padding` 过大 ⇒ 可用像素保底 1，仍不产生 NaN/Inf。
    pub fn fit(&mut self, bounds: &Bounds, rect: Rect, padding: f32) {
        let min_x = finite_or(bounds.min_x, 0.0);
        let max_x = finite_or(bounds.max_x, min_x);
        let min_y = finite_or(bounds.min_y, 0.0);
        let max_y = finite_or(bounds.max_y, min_y);
        self.center_x = finite_or((min_x + max_x) * 0.5, 0.0);
        self.center_y = finite_or((min_y + max_y) * 0.5, 0.0);

        let width = (max_x - min_x).abs();
        let height = (max_y - min_y).abs();
        let pad = if padding.is_finite() { padding.max(0.0) as f64 } else { 0.0 };
        let usable_w = ((rect.width() as f64) - 2.0 * pad).max(1.0);
        let usable_h = ((rect.height() as f64) - 2.0 * pad).max(1.0);
        let eps = 1e-9;
        let mut scale = f64::INFINITY;
        if width > eps {
            scale = scale.min(usable_w / width);
        }
        if height > eps {
            scale = scale.min(usable_h / height);
        }
        self.scale = if scale.is_finite() {
            scale.clamp(MIN_SCALE, MAX_SCALE)
        } else {
            DEFAULT_SCALE
        };
    }

    /// 世界坐标 → 屏幕坐标（y 翻转）。
    pub fn world_to_screen(&self, world: [f64; 2], rect: Rect) -> Pos2 {
        let scale = self.effective_scale();
        let cx = finite_or(self.center_x, 0.0);
        let cy = finite_or(self.center_y, 0.0);
        let center = rect.center();
        let dx = finite_or((world[0] - cx) * scale, 0.0) as f32;
        let dy = finite_or(-(world[1] - cy) * scale, 0.0) as f32;
        Pos2::new(center.x + dx, center.y + dy)
    }

    /// 屏幕坐标 → 世界坐标（[`Self::world_to_screen`] 的逆变换）。
    pub fn screen_to_world(&self, screen: Pos2, rect: Rect) -> [f64; 2] {
        let scale = self.effective_scale();
        let cx = finite_or(self.center_x, 0.0);
        let cy = finite_or(self.center_y, 0.0);
        let center = rect.center();
        let sx = finite_or(screen.x as f64, center.x as f64);
        let sy = finite_or(screen.y as f64, center.y as f64);
        [
            cx + (sx - center.x as f64) / scale,
            cy - (sy - center.y as f64) / scale,
        ]
    }

    /// 按屏幕像素位移平移相机（内容跟随指针移动）。
    pub fn pan_by_screen_delta(&mut self, delta: Vec2) {
        let scale = self.effective_scale();
        let dx = finite_or(delta.x as f64, 0.0);
        let dy = finite_or(delta.y as f64, 0.0);
        self.center_x = finite_or(self.center_x - dx / scale, self.center_x);
        self.center_y = finite_or(self.center_y + dy / scale, self.center_y);
    }

    /// 以屏幕点 `anchor` 为锚点缩放：锚点下的世界坐标保持不动。
    ///
    /// `factor > 1` 放大；非有限/非正 `factor` 忽略。
    pub fn zoom_at(&mut self, anchor: Pos2, rect: Rect, factor: f64) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let world = self.screen_to_world(anchor, rect);
        let new_scale = (self.effective_scale() * factor).clamp(MIN_SCALE, MAX_SCALE);
        self.scale = new_scale;
        let center = rect.center();
        let ax = finite_or(anchor.x as f64, center.x as f64);
        let ay = finite_or(anchor.y as f64, center.y as f64);
        self.center_x = world[0] - (ax - center.x as f64) / new_scale;
        self.center_y = world[1] + (ay - center.y as f64) / new_scale;
    }

    /// 当前有效缩放（非法值回落默认值，避免除零/NaN）。
    pub fn effective_scale(&self) -> f64 {
        if self.scale.is_finite() && self.scale >= MIN_SCALE {
            self.scale.clamp(MIN_SCALE, MAX_SCALE)
        } else {
            DEFAULT_SCALE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    fn rect() -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))
    }

    fn bounds(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Bounds {
        Bounds {
            min_x,
            min_y,
            max_x,
            max_y,
        }
    }

    #[test]
    fn fit_maps_bounds_inside_rect_with_padding() {
        let mut cam = Camera::default();
        let b = bounds(0.0, 0.0, 200.0, 100.0);
        cam.fit(&b, rect(), 20.0);
        assert_eq!(cam.center_x, 100.0);
        assert_eq!(cam.center_y, 50.0);
        assert!(cam.scale > 0.0);
        for corner in [[0.0, 0.0], [200.0, 0.0], [0.0, 100.0], [200.0, 100.0]] {
            let p = cam.world_to_screen(corner, rect());
            assert!(p.x >= 19.9 && p.x <= 780.1, "x={} 应在 padding 内", p.x);
            assert!(p.y >= 19.9 && p.y <= 580.1, "y={} 应在 padding 内", p.y);
        }
        // y 轴翻转：世界 y=0（底）在屏幕下方，y=100（顶）在屏幕上方。
        let bottom = cam.world_to_screen([100.0, 0.0], rect());
        let top = cam.world_to_screen([100.0, 100.0], rect());
        assert!(bottom.y > top.y);
    }

    #[test]
    fn world_screen_roundtrip() {
        let mut cam = Camera::default();
        cam.fit(&bounds(-50.0, 10.0, 150.0, 110.0), rect(), 10.0);
        for world in [[-50.0, 10.0], [150.0, 110.0], [33.3, 77.7], [0.0, 0.0]] {
            let screen = cam.world_to_screen(world, rect());
            let back = cam.screen_to_world(screen, rect());
            assert!((back[0] - world[0]).abs() < 1e-3, "x {world:?} -> {back:?}");
            assert!((back[1] - world[1]).abs() < 1e-3, "y {world:?} -> {back:?}");
        }
    }

    #[test]
    fn degenerate_bounds_and_rect_never_produce_nan() {
        let mut cam = Camera::default();
        for b in [
            bounds(0.0, 0.0, 0.0, 0.0),
            bounds(5.0, 5.0, 5.0, 5.0),
            bounds(f64::NAN, 0.0, f64::INFINITY, 10.0),
        ] {
            cam.fit(&b, rect(), 10.0);
            assert!(cam.center_x.is_finite() && cam.center_y.is_finite());
            assert!(cam.scale.is_finite() && cam.scale > 0.0);
            let p = cam.world_to_screen([0.0, 0.0], rect());
            assert!(p.x.is_finite() && p.y.is_finite());
            let w = cam.screen_to_world(pos2(10.0, 20.0), rect());
            assert!(w[0].is_finite() && w[1].is_finite());
            let p = cam.world_to_screen([0.0, 0.0], Rect::from_min_size(pos2(0.0, 0.0), vec2(0.0, 0.0)));
            assert!(p.x.is_finite() && p.y.is_finite());
        }
        // 相机自身被污染时也不产生 NaN。
        let bad = Camera {
            center_x: f64::NAN,
            center_y: f64::INFINITY,
            scale: 0.0,
        };
        let p = bad.world_to_screen([1.0, 2.0], rect());
        assert!(p.x.is_finite() && p.y.is_finite());
        let w = bad.screen_to_world(pos2(1.0, 2.0), rect());
        assert!(w[0].is_finite() && w[1].is_finite());
    }

    #[test]
    fn pan_moves_content_with_screen_delta() {
        let mut cam = Camera {
            center_x: 10.0,
            center_y: 20.0,
            scale: 2.0,
        };
        let before = cam.world_to_screen([10.0, 20.0], rect());
        cam.pan_by_screen_delta(vec2(40.0, -30.0));
        let after = cam.world_to_screen([10.0, 20.0], rect());
        assert!((after.x - before.x - 40.0).abs() < 1e-3, "dx={}", after.x - before.x);
        assert!((after.y - before.y + 30.0).abs() < 1e-3, "dy={}", after.y - before.y);
    }

    #[test]
    fn zoom_at_keeps_anchor_world_point_fixed_and_clamps() {
        let mut cam = Camera::default();
        cam.fit(&bounds(0.0, 0.0, 100.0, 100.0), rect(), 0.0);
        let anchor = pos2(250.0, 180.0);
        let world_before = cam.screen_to_world(anchor, rect());
        cam.zoom_at(anchor, rect(), 2.0);
        let world_after = cam.screen_to_world(anchor, rect());
        assert!((world_after[0] - world_before[0]).abs() < 1e-6);
        assert!((world_after[1] - world_before[1]).abs() < 1e-6);
        let screen_after = cam.world_to_screen(world_before, rect());
        assert!((screen_after.x - anchor.x).abs() < 1e-3);
        assert!((screen_after.y - anchor.y).abs() < 1e-3);

        cam.zoom_at(anchor, rect(), 1e12);
        assert!(cam.scale <= MAX_SCALE + 1e-9);
        cam.zoom_at(anchor, rect(), 1e-12);
        assert!(cam.scale >= MIN_SCALE - 1e-12);
        let scale_before = cam.scale;
        cam.zoom_at(anchor, rect(), f64::NAN);
        cam.zoom_at(anchor, rect(), -1.0);
        assert_eq!(cam.scale, scale_before);
    }
}