//! 连接器重建的纯几何部分（G4 / T-911C）。
//!
//! 逐字复刻原版四处算法，只做数值搬运、不做「更合理」的改写：
//! - `PolylineUtils.getCornerPoints()`：把 route 折线按 `width/2` 横向偏移成 4 个端点边界点
//!   `[起首, 起次, 止首, 止次]`（顺序由叉积与末点 x 比较决定，与原版一致）；
//! - `Route.getLanePoint()`：按车道累计宽度比例在 4 个边界点之间插值，得到每条车道的 4 点序列
//!   （第 1 条 `[起首, 起中, 止首, 止中]`，第 k 条 `[上条起中, 本条起中, 上条止中, 本条止中]`）；
//! - `Connector.setPointsGeom()`：from 车道末两点 + to 车道首两点 ⇒ 4 点 `shape`；
//! - `ConnectorEventUtils.drawPath()`：按角度分直线 / 交点二次曲线 / 掉头二次曲线三支；
//! - `ConnectorUtils.getQuadCurveLength()`：二次 Bézier 的解析弧长；
//! - `Transformation.pointToString()`：`[x,y]×4`，最多 3 位小数、去分组。
//!
//! 与 `src/geom.rs` 无关：不参与车辆仿真推进。消费者有两个——编辑器保存链路（`network_edit`）
//! 与 NMV 车道站位插值（`nmv_path`，TD-232），后者使其随 NMV 运行时进入仿真路径
//! （默认路网无 NMV 输入，G1 轨迹不受影响）。
//!
//! **多段折线的已知简化**：原版 `getCornerPoints` 在折点处做接头偏移（`k2Points` /
//! `crossWidth` 那一大段），本实现取**首段与末段法向**（等价于把折点当直角直连），与票面
//! 「多段折线取首/末段法向」一致。默认路网全部路段是单段（2 个 geom 点），逐字一致；
//! 单段路已用 `runs/highM_decoded.xml` 的真实 connector 逐点对拍（见 `network_edit` 测试）。

use crate::network_edit::RoutePoint;

/// 一条车道的 4 点序列（对应原版 `getLanePoint()` 的 `ll[k]`；单段路恰 4 点）。
pub type LaneQuad = [RoutePoint; 4];

/// 原版把 route 宽度当 strokeWidth，横向偏移量取其一半。
fn half_width(route_width: f64) -> Option<f64> {
    let half = route_width / 2.0;
    (half.is_finite() && half > 0.0).then_some(half)
}

/// 折线方向对应的偏移分量：`tempX = half*sin(atan|slope|)`、`tempY = half*cos(atan|slope|)`。
///
/// `slope` 沿用原版定义 `-(dy/dx)`（不是真实斜率，而是原版用来推偏移角的量）。
fn offset_components(from: RoutePoint, to: RoutePoint, half: f64) -> Option<(f64, f64, f64)> {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    if !(dx.is_finite() && dy.is_finite()) || (dx == 0.0 && dy == 0.0) {
        return None;
    }
    let slope = -dy / dx;
    let angle = slope.abs().atan();
    Some((slope, half * angle.sin(), half * angle.cos()))
}

/// 原版 `getCornerPoints(Polyline)` 对单段折线的 4 点：`[起首, 起次, 止首, 止次]`。
///
/// 起点侧顺序由 `(to - from) × (起点候选 - from)` 的符号决定；终点侧顺序由
/// `末点 x < 倒数第二点 x` 决定。两处都照抄原版分支，不做对称化改写。
pub fn corner_points(geom: &[RoutePoint], route_width: f64) -> Option<[RoutePoint; 4]> {
    let half = half_width(route_width)?;
    if geom.len() < 2 {
        return None;
    }
    let (from, to) = (geom[0], geom[1]);
    let (slope, tx, ty) = offset_components(from, to, half)?;
    let (start_first, start_second) = if slope >= 0.0 {
        (
            RoutePoint { x: from.x - tx, y: from.y - ty, z: 0.0 },
            RoutePoint { x: from.x + tx, y: from.y + ty, z: 0.0 },
        )
    } else {
        (
            RoutePoint { x: from.x + tx, y: from.y - ty, z: 0.0 },
            RoutePoint { x: from.x - tx, y: from.y + ty, z: 0.0 },
        )
    };
    let cross = (to.x - from.x) * (start_first.y - from.y)
        - (to.y - from.y) * (start_first.x - from.x);
    let (start_first, start_second) = if cross <= 0.0 {
        (start_first, start_second)
    } else {
        (start_second, start_first)
    };

    let (last, prev) = (geom[geom.len() - 1], geom[geom.len() - 2]);
    let (end_slope, etx, ety) = offset_components(prev, last, half)?;
    let (end_in, end_out) = if end_slope >= 0.0 {
        (
            RoutePoint { x: last.x - etx, y: last.y - ety, z: 0.0 },
            RoutePoint { x: last.x + etx, y: last.y + ety, z: 0.0 },
        )
    } else {
        (
            RoutePoint { x: last.x + etx, y: last.y - ety, z: 0.0 },
            RoutePoint { x: last.x - etx, y: last.y + ety, z: 0.0 },
        )
    };
    let (end_first, end_second) = if last.x < prev.x {
        (end_out, end_in)
    } else {
        (end_in, end_out)
    };
    Some([start_first, start_second, end_first, end_second])
}

/// 线性插值（原版 `getPointInLine`）。
fn lerp(a: RoutePoint, b: RoutePoint, ratio: f64) -> RoutePoint {
    RoutePoint {
        x: a.x + ratio * (b.x - a.x),
        y: a.y + ratio * (b.y - a.y),
        z: 0.0,
    }
}

/// 一条车道的 4 点序列。
///
/// - `ratio_cur`：该车道末端累计宽度 / route 总宽（原版 `(temp += lane.width) / route.width`）；
/// - `ratio_prev`：上一条车道末端的同一比例（第 1 条车道传 `None`）。
///
/// 第 1 条车道 = `[起首, 起中, 止首, 止中]`；第 k 条 = `[上条起中, 本条起中, 上条止中, 本条止中]`
/// （原版 `ll` 的第 0 项与第 i 项两种构造）。
pub fn lane_quad(
    corners: &[RoutePoint; 4],
    ratio_cur: f64,
    ratio_prev: Option<f64>,
) -> Option<LaneQuad> {
    if !ratio_cur.is_finite() {
        return None;
    }
    let mid_start = lerp(corners[0], corners[1], ratio_cur);
    let mid_end = lerp(corners[2], corners[3], ratio_cur);
    Some(match ratio_prev {
        None => [corners[0], mid_start, corners[2], mid_end],
        Some(prev) => [
            lerp(corners[0], corners[1], prev),
            mid_start,
            lerp(corners[2], corners[3], prev),
            mid_end,
        ],
    })
}

/// 原版 `setPointsGeom()` 的 4 点 `shape`：from 末两点 + to 首两点。
pub fn shape_points(from_quad: &LaneQuad, to_quad: &LaneQuad) -> [RoutePoint; 4] {
    [from_quad[2], from_quad[3], to_quad[0], to_quad[1]]
}

/// 原版 `Transformation.pointToString`：`[x,y][x,y][x,y][x,y]`，最多 3 位小数。
pub fn shape_to_string(points: &[RoutePoint; 4]) -> String {
    let mut out = String::new();
    for p in points {
        out.push('[');
        out.push_str(&format_trimmed(p.x));
        out.push(',');
        out.push_str(&format_trimmed(p.y));
        out.push(']');
    }
    out
}

/// Java `NumberFormat.getInstance()`（最多 3 位小数、无分组）的近似：定点后去尾零。
fn format_trimmed(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let rounded = (value * 1000.0).round() / 1000.0;
    let mut text = format!("{:.3}", rounded);
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        text = "0".to_string();
    }
    text
}

/// `drawPath` 的三支分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathBranch {
    /// 夹角 `< 10°`：直线。
    Straight,
    /// 夹角 `> 175°`：掉头二次曲线（`calculateThirdPoint` 作控制点）。
    UTurn,
    /// 其余：两条外侧边界交点作控制点的二次曲线。
    Intersection,
}

/// 原版 `drawPath` 的数值部分：由 from/to 两条车道的 4 点序列算 `(分支, length)`。
///
/// `length` 已按原版 `Math.round(length * 100) / 100` 取 2 位小数。
/// 说明：原版 `drawPath` 还会用 `intersection2` 画第二条曲线边，但它**不参与** `length`
/// 计算（`length` 只取第一条曲线的弧长），因此这里只需第一条交点。
pub fn path_length(from_quad: &LaneQuad, to_quad: &LaneQuad) -> Option<(PathBranch, f64)> {
    let (ls0, ls2) = (from_quad[0], from_quad[2]);
    let (le0, le2) = (to_quad[0], to_quad[2]);
    let vector_start = (ls0.x - ls2.x, ls0.y - ls2.y);
    let vector_end = (le0.x - le2.x, le0.y - le2.y);
    let angle = vector_angle(vector_start, vector_end).abs();
    let (branch, raw) = if angle < 10.0 {
        (PathBranch::Straight, distance(ls2, le0))
    } else if angle > 175.0 {
        (PathBranch::UTurn, quad_curve_length(ls2, third_point(ls2, le0), le0))
    } else {
        let inter = intersection(ls0, ls2, le0, le2)?;
        (PathBranch::Intersection, quad_curve_length(ls2, inter, le0))
    };
    if !raw.is_finite() {
        return None;
    }
    Some((branch, (raw * 100.0).round() / 100.0))
}

fn distance(a: RoutePoint, b: RoutePoint) -> f64 {
    ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()
}

/// 原版 `vectorStart.angle(vectorEnd)`：两向量夹角（度，归一到 `[-180, 180]`）。
///
/// JavaFX `Point2D.angle` 的差值是 `atan2` 之差；归一化区间由实测锚定——默认路网 3:1→4:1
/// 那条 `from`/`to` 方向几乎相同，未归一化时差值为 `-359.99°`（会误入掉头支），
/// 归一到 `[-180, 180]` 后为 `0.01°`，与原版 XML 记录的 `30.07` 直线长度一致。
fn vector_angle(a: (f64, f64), b: (f64, f64)) -> f64 {
    let mut degrees = (a.1.atan2(a.0) - b.1.atan2(b.0)).to_degrees();
    while degrees > 180.0 {
        degrees -= 360.0;
    }
    while degrees <= -180.0 {
        degrees += 360.0;
    }
    degrees
}

/// 原版 `calculateThirdPoint`：以 A→B 为弦的等边三角形顶点。
fn third_point(a: RoutePoint, b: RoutePoint) -> RoutePoint {
    RoutePoint {
        x: (a.x + b.x) / 2.0 + 3f64.sqrt() * (a.y - b.y) / 2.0,
        y: (a.y + b.y) / 2.0 + 3f64.sqrt() * (b.x - a.x) / 2.0,
        z: 0.0,
    }
}

/// 原版 `getIntersection`：直线 ab 与 cd 的交点；平行/共线返回 `None`。
fn intersection(a: RoutePoint, b: RoutePoint, c: RoutePoint, d: RoutePoint) -> Option<RoutePoint> {
    let ab = (a.x - b.x, a.y - b.y);
    let cd = (c.x - d.x, c.y - d.y);
    let cross = |p: (f64, f64), q: (f64, f64)| p.0 * q.1 - p.1 * q.0;
    let denom = cross(ab, cd);
    if denom == 0.0 {
        return None;
    }
    let t = cross(cd, (c.x - a.x, c.y - a.y)) / denom;
    let point = RoutePoint { x: a.x - t * ab.0, y: a.y - t * ab.1, z: 0.0 };
    (point.x.is_finite() && point.y.is_finite()).then_some(point)
}

/// 原版 `ConnectorUtils.getQuadCurveLength`：二次 Bézier 的解析弧长。
fn quad_curve_length(start: RoutePoint, control: RoutePoint, end: RoutePoint) -> f64 {
    let ax = start.x - 2.0 * control.x + end.x;
    let ay = start.y - 2.0 * control.y + end.y;
    let bx = 2.0 * control.x - 2.0 * start.x;
    let by = 2.0 * control.y - 2.0 * start.y;
    let a = 4.0 * (ax * ax + ay * ay);
    let b = 4.0 * (ax * bx + ay * by);
    let c = bx * bx + by * by;
    let s_abc = 2.0 * (a + b + c).sqrt();
    let a_2 = a.sqrt();
    let a_32 = 2.0 * a * a_2;
    let c_2 = 2.0 * c.sqrt();
    let ba = b / a_2;
    (a_32 * s_abc + a_2 * b * (s_abc - c_2) + (4.0 * c * a - b * b)
        * ((2.0 * a_2 + ba + s_abc) / (ba + c_2)).ln())
        / (4.0 * a_32)
}
