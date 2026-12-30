"""95% t 临界值契约：冻结驱动、共享表与正式分析三层互校（只读）。

GUI 对比报告的 t 临界值归 ``gui/src/stats.rs``（表值逐项抄自
``benchmarks/vsl/repeat_stats.py``）；这里的读侧断言把三份**冻结/共享**实现钉在一起：

* ``repeat_stats._T975`` 是共享表；
* ``per_vehicle_vsl`` / ``segment_vsl`` / ``ramp_control`` / ``demand_structure`` 四份
  已归档驱动各自内联同一张表（文件被运行期 ``inputs.json`` 哈希冻结，不能改）；
* ``benchmarks.experiments.analysis._t_critical_95`` 是正式判定的精确解。

本测试不改任何驱动，只读源码文本与纯函数输出。
"""
from __future__ import annotations

import ast
import sys
from pathlib import Path
from unittest import TestCase

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benchmarks"))
sys.path.insert(0, str(ROOT / "benchmarks" / "vsl"))

import repeat_stats as rs  # noqa: E402
from benchmarks.experiments import analysis  # noqa: E402

__all__ = []

DRIVERS = (
    ROOT / "benchmarks/vsl/per_vehicle_vsl/run.py",
    ROOT / "benchmarks/vsl/segment_vsl/run.py",
    ROOT / "benchmarks/vsl/ramp_control/run.py",
    ROOT / "benchmarks/vsl/demand_structure/run.py",
)


def _table_from(path: Path) -> dict[int, float]:
    """读取模块级 ``_T975`` 字面量（不 import 被冻结的驱动）。"""
    tree = ast.parse(path.read_text(encoding="utf-8"))
    for node in tree.body:
        if isinstance(node, ast.Assign) and any(
            isinstance(target, ast.Name) and target.id == "_T975"
            for target in node.targets
        ):
            return ast.literal_eval(node.value)
    raise AssertionError(f"{path} 缺少模块级 _T975")


class StatsContractTest(TestCase):
    def test_frozen_drivers_share_the_same_base_table(self) -> None:
        # 四份冻结驱动的内联表只覆盖 1..20/25/30（df>30 的统一兜底也是旧口径）；
        # 共享表是它的超集，重叠项必须逐值相同。GUI 用共享表（含 40/60/120 档）。
        for path in DRIVERS:
            with self.subTest(path=path.name):
                driver = _table_from(path)
                self.assertTrue(
                    driver.items() <= rs._T975.items(),
                    f"{path} 的重叠表项与共享表漂移",
                )

    def test_shared_table_tracks_the_exact_solver_within_documented_bounds(self) -> None:
        # 共享表是工具链的插值近似（GUI 与三份冻结驱动同表），不是精确解：
        # 整数自由度 df<120 上偏差 ≤ 3.5e-3；df>=120 统一 1.960，边界处最大 ≈ 2e-2。
        for df in range(1, 120):
            with self.subTest(df=df):
                self.assertLessEqual(
                    abs(rs.t_critical(float(df)) - analysis._t_critical_95(float(df))),
                    3.5e-3,
                    f"df={df} 表值与精确解偏差超限",
                )
        for df in (120, 121, 150, 240):
            with self.subTest(df=df):
                self.assertLessEqual(
                    abs(rs.t_critical(float(df)) - analysis._t_critical_95(float(df))),
                    2.0e-2,
                    f"df={df} 表值与精确解偏差超限",
                )

    def test_table_boundaries_match_the_documented_values(self) -> None:
        for df, expected in ((1, 12.706), (5, 2.571), (10, 2.228), (30, 2.042), (120, 1.960)):
            with self.subTest(df=df):
                self.assertEqual(rs.t_critical(float(df)), expected)
                self.assertLessEqual(
                    abs(rs.t_critical(float(df)) - analysis._t_critical_95(float(df))),
                    2.0e-2,
                )
