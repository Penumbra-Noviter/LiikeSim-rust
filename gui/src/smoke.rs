//! 可复现窗口冒烟与性能指标（G0-3 决策门用）。
//!
//! 跟踪真实 UI 帧数、已接受的仿真帧数、最后仿真时刻与车辆数；到达时长后打印一行
//! `[smoke] ...` 摘要并请求关闭窗口。窗口帧率与内存由这里的计数 + 外部 WorkingSet 实测共同给出，
//! 不能用无窗 `--bench` 代替（`--bench` 只测 DTO 构建与仿真步进）。

use std::time::Instant;

/// 窗口冒烟配置。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmokeConfig {
    /// 冒烟持续秒数（真实墙钟，必须有限正数）。
    pub seconds: f64,
    /// 自动播放速度倍率（经 worker clamp 到合法范围）。
    pub speed: f64,
}

/// 一次窗口冒烟的运行时跟踪状态。
#[derive(Debug, Clone)]
pub struct SmokeTracker {
    config: SmokeConfig,
    started: Instant,
    frames: u64,
    accepted_frames: u64,
    sim_time: f64,
    vehicles: usize,
    finished: bool,
}

impl SmokeTracker {
    /// 以当前时刻创建跟踪器。
    pub fn new(config: SmokeConfig) -> Self {
        Self {
            config,
            started: Instant::now(),
            frames: 0,
            accepted_frames: 0,
            sim_time: 0.0,
            vehicles: 0,
            finished: false,
        }
    }

    /// 配置。
    pub fn config(&self) -> SmokeConfig {
        self.config
    }

    /// 已流逝秒数（真实墙钟）。
    pub fn elapsed_secs(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// 记录一帧 UI 与当前进度；返回 `true` 表示**本次调用刚好**到达时长，应打印摘要并关闭窗口。
    ///
    /// 用显式 `elapsed_secs` 便于单测；应用侧传 `elapsed_secs()`。
    pub fn record(
        &mut self,
        elapsed_secs: f64,
        accepted_frames: u64,
        sim_time: f64,
        vehicles: usize,
    ) -> bool {
        if self.finished {
            return false;
        }
        self.frames = self.frames.saturating_add(1);
        self.accepted_frames = accepted_frames;
        self.sim_time = sim_time;
        self.vehicles = vehicles;
        if elapsed_secs >= self.config.seconds {
            self.finished = true;
            return true;
        }
        false
    }

    /// 是否已到达冒烟时长（用于等待窗口关闭期间继续请求关闭）。
    pub fn finished(&self) -> bool {
        self.finished
    }

    /// 单行摘要（`[smoke]` 前缀，便于日志/脚本抽取）。
    pub fn summary(&self) -> String {
        let elapsed = self.elapsed_secs().max(f64::EPSILON);
        let avg_fps = self.frames as f64 / elapsed;
        format!(
            "[smoke] seconds={:.2} frames={} avg_fps={:.1} accepted_frames={} sim_time={:.1} vehicles={} speed={:.2}x",
            elapsed,
            self.frames,
            avg_fps,
            self.accepted_frames,
            self.sim_time,
            self.vehicles,
            self.config.speed
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_until_duration_then_stops_changing() {
        let mut tracker = SmokeTracker::new(SmokeConfig {
            seconds: 2.0,
            speed: 4.0,
        });
        assert!(!tracker.record(0.5, 3, 1.0, 10));
        assert!(!tracker.record(1.9, 9, 5.0, 12));
        assert!(tracker.record(2.0, 12, 8.0, 13));
        // 已完成后再记录不改变计数，也不再触发「刚好完成」信号。
        assert!(!tracker.record(2.5, 99, 99.0, 99));
        assert!(tracker.finished());
        let summary = tracker.summary();
        assert!(summary.starts_with("[smoke] seconds="), "{summary}");
        assert!(summary.contains("frames=3"), "{summary}");
        assert!(summary.contains("accepted_frames=12"), "{summary}");
        assert!(summary.contains("sim_time=8.0"), "{summary}");
        assert!(summary.contains("vehicles=13"), "{summary}");
        assert!(summary.contains("speed=4.00x"), "{summary}");
    }
}