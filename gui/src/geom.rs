//! GUI 折线几何的唯一实现：总长、弧长取点、点到折线距离。
//!
//! 渲染（`render`）、拾取（`inspect`）、回放（`replay`）与编辑器（`road_editor`）都需要
//! 对 `[[f64; 2]]` 折线做同一类算术。收敛前各模块各写一份，`NaN`/退化段/单点的处理
//! 与返回类型互不一致；本模块把三种**明确语义**固定下来，调用方按需要选择：
//!
//! - [`length_lossy`]：逐段累加，非有限段按 `0` 计（渲染/标注用的容错口径）；
//! - [`length_strict`]：不足两点或任一点非有限 ⇒ `None`（回放/拖拽上界用的严格口径）；
//! - [`point_at`]：沿弧长取点与切向；空/非有限 ⇒ `None`，越界夹到端点；
//! - [`distance_to`]：点到折线各线段的最小距离（拾取口径）。

/// 折线总长（米）：逐段累加，非有限段按 `0` 计。
///
/// 供渲染/标注这类「坏点只丢该段、其余照画」的调用方；需要整条折线有效时用
/// [`length_strict`]。
pub fn length_lossy(points: &[[f64; 2]]) -> f64 {
    points
        .windows(2)
        .map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            if !finite(a) || !finite(b) {
                0.0
            } else {
                (b[0] - a[0]).hypot(b[1] - a[1])
            }
        })
        .sum()
}

/// 折线总长（米）：不足两点或任一点非有限 ⇒ `None`。
///
/// 返回 `Some(0.0)`（全部段退化为零长）是可能的；需要正长度上界的调用方自行再判。
pub fn length_strict(points: &[[f64; 2]]) -> Option<f64> {
    if points.len() < 2 || !points.iter().all(|point| finite(*point)) {
        return None;
    }
    let mut total = 0.0;
    for pair in points.windows(2) {
        total += (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]);
    }
    total.is_finite().then_some(total)
}

/// 沿折线弧长 `dist` 取点，并返回该处切向（未归一化，供 `atan2`）。
///
/// - 空折线、`dist` 非有限或任一点非有限 ⇒ `None`；
/// - 单点/全零长折线 ⇒ 首点与切向 `(1, 0)`（与「无方向」的既有渲染口径一致）；
/// - `dist <= 0` 取首点，超过总长取末点。
pub fn point_at(points: &[[f64; 2]], dist: f64) -> Option<([f64; 2], [f64; 2])> {
    if points.is_empty() || !dist.is_finite() || !points.iter().all(|point| finite(*point)) {
        return None;
    }
    let first = points[0];
    if points.len() == 1 {
        return Some((first, [1.0, 0.0]));
    }
    let mut acc = 0.0;
    let last_index = points.len() - 2;
    let mut last_dir = [1.0, 0.0];
    let mut moved = false;
    for (index, pair) in points.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        let dir = [b[0] - a[0], b[1] - a[1]];
        let seg = dir[0].hypot(dir[1]);
        if seg <= 0.0 {
            continue;
        }
        moved = true;
        last_dir = dir;
        if dist <= acc + seg || index == last_index {
            let t = ((dist - acc) / seg).clamp(0.0, 1.0);
            return Some((
                [a[0] + dir[0] * t, a[1] + dir[1] * t],
                dir,
            ));
        }
        acc += seg;
    }
    if moved {
        Some((points[points.len() - 1], last_dir))
    } else {
        Some((first, [1.0, 0.0]))
    }
}

/// 点到折线（线段集合）的最小距离（世界坐标，米）。
///
/// 折线不足两点、指针坐标非有限或任一点非有限 ⇒ `None`。
pub fn distance_to(points: &[[f64; 2]], world: [f64; 2]) -> Option<f64> {
    if points.len() < 2
        || !finite(world)
        || !points.iter().all(|point| finite(*point))
    {
        return None;
    }
    let mut best = f64::INFINITY;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0.0 {
            (((world[0] - a[0]) * dx + (world[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (px, py) = (a[0] + dx * t, a[1] + dy * t);
        let d = (world[0] - px).hypot(world[1] - py);
        if d < best {
            best = d;
        }
    }
    best.is_finite().then_some(best)
}

fn finite(point: [f64; 2]) -> bool {
    point[0].is_finite() && point[1].is_finite()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line() -> Vec<[f64; 2]> {
        vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]]
    }

    #[test]
    fn length_follows_each_calling_convention() {
        assert_eq!(length_lossy(&line()), 200.0);
        assert_eq!(length_strict(&line()), Some(200.0));
        assert_eq!(length_strict(&[[0.0, 0.0]]), None, "不足两点严格口径无长度");
        assert_eq!(length_lossy(&[[0.0, 0.0]]), 0.0, "单点容错口径为 0");
        let bad = [[0.0, 0.0], [f64::NAN, 1.0], [2.0, 0.0]];
        assert_eq!(length_lossy(&bad), 0.0, "非有限段按 0 计");
        assert_eq!(length_strict(&bad), None, "严格口径整条拒绝");
    }

    #[test]
    fn point_at_interpolates_clamps_and_reports_tangent() {
        let (point, dir) = point_at(&line(), 50.0).expect("折线内点");
        assert_eq!(point, [50.0, 0.0]);
        assert_eq!(dir, [100.0, 0.0]);
        let (point, dir) = point_at(&line(), 150.0).expect("第二段");
        assert_eq!(point, [100.0, 50.0]);
        assert_eq!(dir, [0.0, 100.0]);
        assert_eq!(point_at(&line(), -5.0).unwrap().0, [0.0, 0.0]);
        assert_eq!(point_at(&line(), 999.0).unwrap().0, [100.0, 100.0]);
        assert_eq!(point_at(&[[7.0, 8.0]], 5.0), Some(([7.0, 8.0], [1.0, 0.0])));
        assert!(point_at(&[], 1.0).is_none());
        assert!(point_at(&line(), f64::NAN).is_none());
        assert!(point_at(&[[0.0, 0.0], [f64::NAN, 1.0]], 1.0).is_none());
    }

    #[test]
    fn distance_uses_segment_projection() {
        let distance = distance_to(&line(), [50.0, 10.0]).expect("距离");
        assert!((distance - 10.0).abs() < 1e-12);
        let distance = distance_to(&line(), [110.0, 50.0]).expect("距离");
        assert!((distance - 10.0).abs() < 1e-12);
        assert!(distance_to(&[[0.0, 0.0]], [0.0, 0.0]).is_none());
        assert!(distance_to(&line(), [f64::INFINITY, 0.0]).is_none());
    }
}
