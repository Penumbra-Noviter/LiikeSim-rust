//! 帧间平滑：以最近两帧的位移外推当前帧与下一帧之间的位置（纯逻辑 + 时钟）。
//!
//! 语义（SPEC §3 已定前提）：
//! - 帧按 `seq` 严格递增到达（高倍速批量步进下可跳号：seq 跨度 > 1），显示帧间隔 ≈
//!   `max(dt / speed, 16 ms)`（worker 帧节流上限 ≈60 fps）；
//! - 相邻两帧之间用 `cur + (cur - prev) * alpha` 外推，`alpha = elapsed / interval` clamp 到 `[0, 1]`：
//!   `alpha = 0` 恰为当前帧原值；`alpha = 1` 为按上一帧间位移预测的下一帧位置。下一帧到达时
//!   `cur` 变成新帧、`prev` 变成旧 `cur`、`alpha` 归 0 → 画面无缝衔接；
//! - 暂停（`playing == false`）、`interval <= 0`、`elapsed` 非有限、`seq` 非递增 → 直接用当前帧
//!   原值，不做外推（不把停住的画面继续往前推）；epoch 转换由 epoch 唯一 owner 调
//!   [`FrameInterpolator::reset`] 清空，本类型自身不持有 epoch 游标；
//! - 角度走最短弧；仅两帧都存在的车辆外推；新车 / 非有限字段取 `cur` 原值。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use liikesim_rs::sim::view::{FrameView, VehicleFrame};

use crate::controller::{FrameEnvelope, MIN_FRAME_INTERVAL_SECS};

/// 播放态下的外推系数：`playing == false` / `interval == 0` / 非有限 → `0`；
/// 否则 `elapsed / interval` clamp 到 `[0, 1]`。
pub fn interpolation_alpha(playing: bool, elapsed: Duration, interval: Duration) -> f64 {
    if !playing || interval.is_zero() {
        return 0.0;
    }
    let alpha = elapsed.as_secs_f64() / interval.as_secs_f64();
    if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// 由播放倍率与仿真步长估算相邻**显示帧**间隔（秒）：`max(dt / speed, 16 ms)`（worker 帧节流下限），
/// 上限 60 s 防 panic/离谱外推。高倍速下 `dt/speed` 小于帧节流间隔时，按 16 ms 算 `alpha` 才不会提前饱和。
pub fn frame_interval(speed: f64, dt: f64) -> Duration {
    let speed = if speed.is_finite() && speed > 0.0 {
        speed
    } else {
        1.0
    };
    let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.1 };
    Duration::from_secs_f64((dt / speed).clamp(MIN_FRAME_INTERVAL_SECS, 60.0))
}

/// 把角度规约到 `(-π, π]`。
fn wrap_angle(angle: f64) -> f64 {
    let wrapped = (angle + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
        - std::f64::consts::PI;
    if wrapped == -std::f64::consts::PI {
        std::f64::consts::PI
    } else {
        wrapped
    }
}

/// 以 `prev → cur` 的位移从 `cur` 向外推 `alpha`（`0` = `cur` 原值，`1` = 再走一个帧间位移）。
///
/// `alpha` 非有限或 ≤ 0 返回 `cur.vehicles` 原样；`> 1` 按 1 clamp。
/// 只对两帧都在（同 `id`）且字段全有限的车辆外推，其余原样克隆 `cur`。
pub fn interpolate_vehicles(prev: &FrameView, cur: &FrameView, alpha: f64) -> Vec<VehicleFrame> {
    let alpha = if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if alpha <= 0.0 {
        return cur.vehicles.clone();
    }
    let prev_by_id: HashMap<&str, &VehicleFrame> = prev
        .vehicles
        .iter()
        .map(|vehicle| (vehicle.id.as_str(), vehicle))
        .collect();
    cur.vehicles
        .iter()
        .map(|vehicle| {
            let Some(previous) = prev_by_id.get(vehicle.id.as_str()) else {
                return vehicle.clone();
            };
            let finite = [
                previous.x,
                previous.y,
                previous.heading,
                vehicle.x,
                vehicle.y,
                vehicle.heading,
            ]
            .iter()
            .all(|value| value.is_finite());
            if !finite {
                return vehicle.clone();
            }
            let mut out = vehicle.clone();
            out.x = vehicle.x + (vehicle.x - previous.x) * alpha;
            out.y = vehicle.y + (vehicle.y - previous.y) * alpha;
            // 角度：从当前航向沿「prev→cur 的最短弧增量」继续外推。
            let step = wrap_angle(vehicle.heading - previous.heading);
            out.heading = wrap_angle(vehicle.heading + step * alpha);
            out
        })
        .collect()
}

/// 帧间平滑器：记住最近两帧被接受的帧与到达时刻（只读引用，不碰 `Simulator`）。
#[derive(Debug, Default)]
pub struct FrameInterpolator {
    prev: Option<Arc<FrameView>>,
    cur: Option<Arc<FrameView>>,
    cur_seq: Option<u64>,
    received_at: Option<Instant>,
}

impl FrameInterpolator {
    /// 记录一帧**被接受**的帧。`seq` 严格递增时把旧当前帧提升为 `prev`；
    /// 非递增 / 首帧 / `reset()` 后首帧 → `prev = None`（暂停态与重置后不做外推）。
    ///
    /// 高倍速批量步进下 `seq` 跨度可 > 1（seq 是物理步计数、帧是节流后的显示帧）；相邻显示帧之间
    /// 仍可外推，只是每帧位移覆盖多步。
    pub fn on_frame(&mut self, frame: &FrameEnvelope, now: Instant) {
        let advancing = self.cur_seq.is_some_and(|last| frame.state.seq > last);
        self.prev = if advancing { self.cur.clone() } else { None };
        self.cur_seq = Some(frame.state.seq);
        self.cur = Some(frame.view.clone());
        self.received_at = Some(now);
    }

    /// 清空全部帧状态（epoch 转换时由 owner 调用）；之后 [`FrameInterpolator::vehicles_at`] 返回 `None`。
    pub fn reset(&mut self) {
        self.prev = None;
        self.cur = None;
        self.cur_seq = None;
        self.received_at = None;
    }

    /// 当前应绘制的车辆列表：无帧 → `None`；暂停 / 无前帧 / 非递增 / 到达时刻缺失 → 当前帧原值；
    /// 播放态 → 以最近两帧位移外推。
    pub fn vehicles_at(
        &self,
        now: Instant,
        playing: bool,
        interval: Duration,
    ) -> Option<Vec<VehicleFrame>> {
        let cur = self.cur.as_ref()?;
        let Some(prev) = self.prev.as_ref().filter(|_| playing) else {
            return Some(cur.vehicles.clone());
        };
        if prev.schema_version != cur.schema_version {
            return Some(cur.vehicles.clone());
        }
        let Some(received_at) = self.received_at else {
            return Some(cur.vehicles.clone());
        };
        let elapsed = now.saturating_duration_since(received_at);
        let alpha = interpolation_alpha(playing, elapsed, interval);
        Some(interpolate_vehicles(prev, cur, alpha))
    }

    /// 是否有可用于外推的前帧（诊断用）。
    pub fn has_previous(&self) -> bool {
        self.prev.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use liikesim_rs::sim::view::{
        FrameEvents, FrameView, SignalStateView, VIEW_SCHEMA_VERSION,
    };
    use std::f64::consts::PI;

    use crate::controller::WorkerState;

    fn vehicle(id: &str, x: f64, y: f64, heading: f64) -> VehicleFrame {
        VehicleFrame {
            id: id.to_string(),
            x,
            y,
            heading,
            speed: 0.0,
            accel: 0.0,
            length: 4.0,
            width: 2.0,
            type_id: 1,
            edge: 1,
            lane: 1,
            pos: 0.0,
            conn: None,
        }
    }

    fn frame(seq: u64, vehicles: Vec<VehicleFrame>) -> FrameView {
        FrameView {
            schema_version: VIEW_SCHEMA_VERSION,
            seq,
            sim_time: seq as f64 * 0.1,
            vehicles,
            events: FrameEvents {
                departed: Vec::new(),
                arrived: Vec::new(),
            },
            signals: Vec::<SignalStateView>::new(),
            lane_overlays: Vec::new(),
            rsu: None,
            obstacles: Vec::new(),
            people: Vec::new(),
            detectors: Vec::new(),
            nmv: Vec::new(),
        }
    }

    fn envelope(epoch: u64, seq: u64, x: f64) -> FrameEnvelope {
        let view = frame(seq, vec![vehicle("v1", x, 0.0, 0.0)]);
        FrameEnvelope {
            epoch,
            build_us: 0,
            state: WorkerState {
                epoch,
                seq,
                playing: true,
                speed: 1.0,
                sim_time: view.sim_time,
                vehicle_count: 1,
                dt: 0.1,
                end_time: 100.0,
                finished: false,
            },
            view: Arc::new(view),
        }
    }

    #[test]
    fn interpolate_at_zero_is_exact_current_and_one_is_a_full_step() {
        let prev = frame(
            0,
            vec![vehicle("v1", 0.0, 0.0, 0.0), vehicle("gone", 1.0, 1.0, 0.0)],
        );
        let cur = frame(
            1,
            vec![vehicle("v1", 10.0, 4.0, 0.0), vehicle("new", 50.0, 50.0, 1.0)],
        );
        assert_eq!(
            interpolate_vehicles(&prev, &cur, 0.0),
            cur.vehicles,
            "alpha=0 恰为当前帧原值"
        );
        let mid = interpolate_vehicles(&prev, &cur, 0.5);
        assert_eq!(mid.len(), 2, "只保留当前帧车辆（gone 不复活）");
        assert!((mid[0].x - 15.0).abs() < 1e-12);
        assert!((mid[0].y - 6.0).abs() < 1e-12);
        assert_eq!(mid[1].x, 50.0, "新车不外推");
        assert_eq!(mid[1].y, 50.0);
        let full = interpolate_vehicles(&prev, &cur, 1.0);
        assert!((full[0].x - 20.0).abs() < 1e-12);
        assert!((full[0].y - 8.0).abs() < 1e-12);
        // alpha > 1 clamp 到 1；NaN / 负数 → 0。
        let clamped = interpolate_vehicles(&prev, &cur, 9.0);
        assert!((clamped[0].x - 20.0).abs() < 1e-12);
        assert_eq!(interpolate_vehicles(&prev, &cur, f64::NAN), cur.vehicles);
        assert_eq!(interpolate_vehicles(&prev, &cur, -1.0), cur.vehicles);
    }

    #[test]
    fn heading_extrapolates_along_the_shortest_arc_across_pi() {
        let prev = frame(0, vec![vehicle("v1", 0.0, 0.0, PI - 0.1)]);
        let cur = frame(1, vec![vehicle("v1", 1.0, 0.0, -PI + 0.1)]);
        let mid = interpolate_vehicles(&prev, &cur, 0.5);
        // cur = -π+0.1，prev→cur 的最短弧增量为 +0.2，外推一半 (+0.1) ⇒ -π+0.2（不是绕远的那一侧）。
        let expected = -PI + 0.2;
        assert!(
            (mid[0].heading - expected).abs() < 1e-9,
            "跨 ±π 走最短弧，期望 {expected}，实际 {}",
            mid[0].heading
        );
        let quarter = interpolate_vehicles(&prev, &cur, 0.25);
        let from_cur = wrap_angle(quarter[0].heading - (-PI + 0.1));
        assert!((from_cur - 0.05).abs() < 1e-9, "1/4 处增量为 0.05 弧度");
        // 同航向保持不变。
        let same_prev = frame(0, vec![vehicle("v1", 0.0, 0.0, 0.7)]);
        let same_cur = frame(1, vec![vehicle("v1", 2.0, 0.0, 0.7)]);
        let out = interpolate_vehicles(&same_prev, &same_cur, 0.5);
        assert!((out[0].heading - 0.7).abs() < 1e-12);
    }

    #[test]
    fn non_finite_fields_snap_to_current_values() {
        let prev = frame(0, vec![vehicle("v1", f64::NAN, 0.0, 0.0)]);
        let cur = frame(1, vec![vehicle("v1", 10.0, 5.0, 0.2)]);
        let out = interpolate_vehicles(&prev, &cur, 0.5);
        assert_eq!(out[0], cur.vehicles[0], "前帧非有限 ⇒ 当前帧原值");
        let prev = frame(0, vec![vehicle("v1", 0.0, 0.0, 0.0)]);
        let cur = frame(1, vec![vehicle("v1", f64::INFINITY, 5.0, 0.2)]);
        let out = interpolate_vehicles(&prev, &cur, 0.5);
        assert!(out[0].x.is_infinite());
        assert_eq!(out[0].y, 5.0, "当前帧原值，不引入 NaN");
    }

    #[test]
    fn alpha_and_interval_guards() {
        let interval = Duration::from_millis(100);
        assert_eq!(interpolation_alpha(false, Duration::from_millis(50), interval), 0.0);
        assert_eq!(interpolation_alpha(true, Duration::from_millis(50), Duration::ZERO), 0.0);
        assert_eq!(interpolation_alpha(true, Duration::from_millis(50), interval), 0.5);
        assert_eq!(interpolation_alpha(true, Duration::from_millis(150), interval), 1.0);
        assert_eq!(interpolation_alpha(true, Duration::ZERO, interval), 0.0);

        assert_eq!(frame_interval(4.0, 0.1), Duration::from_millis(25));
        assert_eq!(frame_interval(1.0, 0.1), Duration::from_millis(100));
        assert_eq!(frame_interval(0.0, 0.1), Duration::from_millis(100), "非法倍率回落 1.0");
        assert_eq!(frame_interval(f64::NAN, 0.1), Duration::from_millis(100));
        assert_eq!(frame_interval(1.0, f64::NAN), Duration::from_millis(100), "非法 dt 回落 0.1");
        assert_eq!(frame_interval(1e6, 0.1), Duration::from_millis(16), "下限 = 帧节流 16 ms");
        assert_eq!(frame_interval(60.0, 0.1), Duration::from_millis(16), "60x 帧间隔 = 16 ms");
        assert_eq!(frame_interval(1e-9, 1.0), Duration::from_secs(60), "上限 60 s");
    }

    #[test]
    fn interpolator_extrapolates_on_increasing_seq_and_resets_on_reset() {
        let t0 = Instant::now();
        let interval = Duration::from_millis(100);
        let mut interp = FrameInterpolator::default();
        assert!(interp.vehicles_at(t0, true, interval).is_none(), "无帧");

        interp.on_frame(&envelope(0, 0, 0.0), t0);
        assert!(!interp.has_previous(), "首帧无前帧");
        let v = interp.vehicles_at(t0, true, interval).expect("有帧");
        assert_eq!(v[0].x, 0.0);

        // 下一帧到达（seq=1）：prev=seq0(x=0)，cur=seq1(x=10)；到达瞬间 alpha=0 → 当前帧原值。
        let t1 = t0 + interval;
        interp.on_frame(&envelope(0, 1, 10.0), t1);
        assert!(interp.has_previous());
        let v = interp.vehicles_at(t1, true, interval).expect("有帧");
        assert!((v[0].x - 10.0).abs() < 1e-12);
        // 过半个帧间隔（播放态）：10 + (10-0)*0.5 = 15。
        let v = interp.vehicles_at(t1 + interval / 2, true, interval).expect("有帧");
        assert!((v[0].x - 15.0).abs() < 1e-12);
        // 暂停：直接当前帧原值（不外推）。
        let v = interp.vehicles_at(t1 + interval / 2, false, interval).expect("有帧");
        assert!((v[0].x - 10.0).abs() < 1e-12);
        // 超出帧间隔：alpha clamp 到 1 → 20。
        let v = interp.vehicles_at(t1 + interval * 5, true, interval).expect("有帧");
        assert!((v[0].x - 20.0).abs() < 1e-12);

        // 跳号（seq 1 → 3，批量步进常态）：同 epoch 且 seq 递增 ⇒ 仍可外推。
        let t2 = t1 + interval;
        interp.on_frame(&envelope(0, 3, 99.0), t2);
        assert!(interp.has_previous(), "seq 递增（可跳号）保留前帧");
        let v = interp.vehicles_at(t2 + interval / 2, true, interval).expect("有帧");
        assert!(
            (v[0].x - (99.0 + (99.0 - 10.0) * 0.5)).abs() < 1e-9,
            "半间隔外推按 prev→cur 位移：实得 {}",
            v[0].x
        );

        // seq 非递增（重复/回退）：prev 清空，不外推。
        interp.on_frame(&envelope(0, 3, 77.0), t2 + interval);
        assert!(!interp.has_previous(), "seq 非递增清前帧");
        let v = interp.vehicles_at(t2 + interval * 2, true, interval).expect("有帧");
        assert!((v[0].x - 77.0).abs() < 1e-12);

        // reset（epoch 转换）：清掉 prev/cur/seq/到达时刻，此后无帧可画。
        interp.reset();
        assert!(!interp.has_previous(), "reset 清前帧");
        assert!(
            interp.vehicles_at(t2 + interval * 3, true, interval).is_none(),
            "reset 后无当前帧"
        );
        // reset 后的首帧（即使 seq 更小）也不会把 reset 前的帧当 prev。
        interp.on_frame(&envelope(1, 0, 5.0), t2 + interval * 3);
        assert!(!interp.has_previous(), "reset 后首帧无前帧");
        let v = interp.vehicles_at(t2 + interval * 3, true, interval).expect("有帧");
        assert!((v[0].x - 5.0).abs() < 1e-12);
    }
}
