//! 双侧 95% Student t 临界值的唯一实现（GUI 侧）。
//!
//! 表与插值口径**逐项对齐** `benchmarks/vsl/repeat_stats.py::_T975` / `t_critical`
//! （`trip_analysis` 与审计脚本都用它）；因此 GUI 对比报告的 95% CI 与 Python
//! 逐窗分析同表同值，而不是另一套只覆盖 15 个自由度的粗表。
//!
//! `benchmarks/experiments/analysis.py` 的正式判定用精确不完全 Beta 解；本表是
//! 实验工具链（`trip_analysis` / 审计脚本 / 三份冻结矩阵驱动）共享的插值近似：
//! 整数自由度上偏差 ≤ 3.5e-3（df < 120），`df >= 120` 统一取 1.960（与精确解在
//! 边界处最大差 ≈ 2e-2，随 df 增大收敛）。描述性对比报告沿用工具链同表。
//! 互校见 `tests/test_stats_contract.py`。

/// 双侧 95% t 临界值 `t_{0.975, df}`：表驱动 + 相邻点线性插值。
///
/// - `df <= 1`（含非有限）⇒ 表中 1 自由度值（调用方先用 `n >= 2` 保证有效）；
/// - `df >= 120` ⇒ 1.960；
/// - 其余按相邻表项线性插值。
pub fn t_critical_95(df: f64) -> f64 {
    const TABLE: [(u32, f64); 25] = [
        (1, 12.706),
        (2, 4.303),
        (3, 3.182),
        (4, 2.776),
        (5, 2.571),
        (6, 2.447),
        (7, 2.365),
        (8, 2.306),
        (9, 2.262),
        (10, 2.228),
        (11, 2.201),
        (12, 2.179),
        (13, 2.160),
        (14, 2.145),
        (15, 2.131),
        (16, 2.120),
        (17, 2.110),
        (18, 2.101),
        (19, 2.093),
        (20, 2.086),
        (25, 2.060),
        (30, 2.042),
        (40, 2.021),
        (60, 2.000),
        (120, 1.980),
    ];
    if !df.is_finite() || df <= 1.0 {
        return TABLE[0].1;
    }
    if df >= 120.0 {
        return 1.960;
    }
    for pair in TABLE.windows(2) {
        let (low, high) = (pair[0], pair[1]);
        let (low_df, high_df) = (f64::from(low.0), f64::from(high.0));
        if df >= low_df && df <= high_df {
            let frac = (df - low_df) / (high_df - low_df);
            return low.1 + frac * (high.1 - low.1);
        }
    }
    1.960
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 表项逐值锁定（期望值取自 `repeat_stats._T975`，不是被测实现重算）。
    #[test]
    fn table_points_match_the_shared_python_table() {
        for (df, expected) in [
            (1.0, 12.706),
            (2.0, 4.303),
            (5.0, 2.571),
            (10.0, 2.228),
            (11.0, 2.201),
            (16.0, 2.120),
            (18.0, 2.101),
            (20.0, 2.086),
            (25.0, 2.060),
            (30.0, 2.042),
            (40.0, 2.021),
            (60.0, 2.000),
            // 与 Python `t_critical` 同边界：`df >= 120` 直接取 1.960（表中 120 档只用于插值）。
            (120.0, 1.960),
        ] {
            assert!(
                (t_critical_95(df) - expected).abs() < 1e-12,
                "df={df} 应取表值 {expected}，实得 {}",
                t_critical_95(df)
            );
        }
    }

    #[test]
    fn interpolates_between_table_points_and_clamps_tails() {
        // df=12.5 在 12(2.179) 与 13(2.160) 之间线性插值。
        let mid = t_critical_95(12.5);
        assert!((mid - (2.179 + 0.5 * (2.160 - 2.179))).abs() < 1e-12);
        // 共享表含 40/60 档：df=60 直接取 2.000，不再从 30→120 粗插（旧表 2.02133）。
        assert!((t_critical_95(60.0) - 2.000).abs() < 1e-12);
        assert!((t_critical_95(35.0) - (2.042 + 0.5 * (2.021 - 2.042))).abs() < 1e-12);
        assert_eq!(t_critical_95(0.0), 12.706);
        assert_eq!(t_critical_95(f64::NAN), 12.706);
        // 与 Python 同序：非有限值先落 `df <= 1` 分支（不进入 `df >= 120`）。
        assert_eq!(t_critical_95(f64::INFINITY), 12.706);
        assert_eq!(t_critical_95(500.0), 1.960);
    }
}
