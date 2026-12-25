from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks" / "vsl"))
import scenario_eval as se


def test_select_scenarios_filters_split_and_ids():
    catalog = {"scenarios": [
        {"id": "a", "split": "train"},
        {"id": "b", "split": "validation"},
    ]}
    assert [s["id"] for s in se.select_scenarios(catalog, "validation", None)] == ["b"]
    assert [s["id"] for s in se.select_scenarios(catalog, None, ["a"])] == ["a"]
    try:
        se.select_scenarios(catalog, None, ["missing"])
    except ValueError as exc:
        assert "unknown scenario" in str(exc)
    else:
        raise AssertionError("missing scenario id must fail")


def test_aggregate_ignores_missing_reward():
    rows = [
        {"policy": "fixed:108", "mean_reward": -6.0},
        {"policy": "fixed:108", "mean_reward": -8.0},
        {"policy": "fixed:108", "mean_reward": None},
        {"policy": "feedback:14:17", "mean_reward": -10.0},
    ]
    out = se.aggregate(rows)
    assert out["fixed:108"] == {"runs": 3, "mean_reward": -7.0, "min_reward": -8.0, "max_reward": -6.0}
    assert out["feedback:14:17"]["mean_reward"] == -10.0
