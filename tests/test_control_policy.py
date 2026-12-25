"""Policy boundaries, replay and unified episode logging contracts (T-978)."""
from __future__ import annotations

import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmarks/vsl"))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import control_policy as cp  # noqa: E402
import policy_runner as pr  # noqa: E402


class _State:
    def __init__(self, value: float) -> None:
        self.value = value

    def tolist(self) -> list[float]:
        return [self.value]


class _FakeEnv:
    def __init__(self, observations: list[float | None]) -> None:
        self.observations = observations
        self.last_observation = {"mergeMeanSpeedMs": observations[0]}
        self.actions: list[int] = []
        self.index = 0

    def reset(self) -> _State:
        self.index = 0
        return _State(0.0)

    def step(self, action: int):
        self.actions.append(action)
        self.index += 1
        done = self.index >= len(self.observations) - 1
        value = self.observations[self.index] if self.index < len(self.observations) else None
        obs = {"mergeMeanSpeedMs": value}
        self.last_observation = obs
        info = {"action": action, "speed_limit_kmh": cp.SPEED_LADDER[action],
                "observation": obs, "reward": -1.0, "downstream_exit_count": 1,
                "stop_event_count": 0, "congestion_penalty": 0.0,
                "window_wall_seconds": 0.1}
        return _State(float(self.index)), -1.0, done, info


class TestControlPolicy(TestCase):
    def test_runner_default_timing_comes_from_plan_contract_owner(self) -> None:
        self.assertEqual(pr.DEFAULT_TIMING, pr.pc.default_timing())

    def test_policy_schema_and_action_mapping(self) -> None:
        self.assertEqual(cp.action_for(108.0), 5)
        self.assertEqual(cp.action_for(60.0), 0)
        fixed = cp.normalize_policy({"type": "fixed", "speed_kmh": 108})
        self.assertEqual(fixed, {"type": "fixed", "speed_kmh": 108.0})
        feedback = cp.normalize_policy({"type": "feedback", "low_ms": 14, "high_ms": 17})
        self.assertEqual(feedback["high_ms"], 17.0)
        bad = [None, [], {"type": "fixed"}, {"type": "fixed", "speed_kmh": 65},
               {"type": "fixed", "speed_kmh": True}, {"type": "feedback", "low_ms": 17, "high_ms": 14},
               {"type": "feedback", "low_ms": 0, "high_ms": 14},
               {"type": "feedback", "low_ms": 14, "high_ms": 17, "extra": 1},
               {"type": "other"}]
        for item in bad:
            with self.subTest(item=item), self.assertRaises(ValueError):
                cp.normalize_policy(item)

    def test_feedback_boundaries_hysteresis_and_clamping(self) -> None:
        policy = cp.normalize_policy({"type": "feedback", "low_ms": 14, "high_ms": 17})
        cases = [
            (108.0, None, 108.0), (108.0, 13.99, 100.0), (108.0, 14.0, 108.0),
            (108.0, 17.0, 108.0), (108.0, 17.01, 108.0), (100.0, 17.01, 108.0),
            (60.0, 13.0, 60.0), (100.0, 13.0, 90.0), (60.0, 18.0, 70.0),
            (108.0, float("nan"), 108.0),
        ]
        for current, merge, expected in cases:
            with self.subTest(current=current, merge=merge):
                action, next_kmh = cp.decide(policy, {"mergeMeanSpeedMs": merge}, current)
                self.assertEqual(next_kmh, expected)
                self.assertEqual(action, cp.action_for(expected))

    def test_run_episode_switches_actions_and_replay_matches(self) -> None:
        env = _FakeEnv([13.0, 18.0, 16.0, 12.0, 18.0, 16.0])
        policy = cp.normalize_policy({"type": "feedback", "low_ms": 14, "high_ms": 17})
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "windows.jsonl"
            with path.open("w", encoding="utf8") as handle:
                result = pr.run_episode(env, policy, log_handle=handle)
            self.assertEqual(env.actions, [4, 5, 5, 4, 5])
            self.assertEqual(result["summary"]["windows"], 5)
            records = [json.loads(line) for line in path.read_text(encoding="utf8").splitlines()]
            self.assertEqual(records[0]["event"], "reset")
            replay = pr.replay_log(path, policy)
            self.assertTrue(replay["ok"])
            self.assertEqual(replay["actions"], env.actions)
            records[-1]["action"] = 0
            path.write_text("\n".join(json.dumps(r) for r in records) + "\n", encoding="utf8")
            self.assertFalse(pr.replay_log(path, policy)["ok"])

    def test_fixed_compare_ignores_wall_clock_and_detects_changes(self) -> None:
        left = [{"event": "window", "reward": -1.0, "window_wall_seconds": 0.1,
                 "observation": {"mergeMeanSpeedMs": 12.0}},
                {"event": "window", "reward": -2.0, "window_wall_seconds": 0.2,
                 "observation": {"mergeMeanSpeedMs": 13.0}}]
        right = [{"event": "window", "reward": -1.0, "window_wall_seconds": 9.0,
                  "observation": {"mergeMeanSpeedMs": 12.0}},
                 {"event": "window", "reward": -2.0, "window_wall_seconds": 8.0,
                  "observation": {"mergeMeanSpeedMs": 13.0}}]
        self.assertTrue(pr.compare_records(left, right)["ok"])
        right[1]["reward"] = -2.5
        result = pr.compare_records(left, right)
        self.assertFalse(result["ok"])
        self.assertEqual(result["problems"][0]["keys"], ["reward"])
