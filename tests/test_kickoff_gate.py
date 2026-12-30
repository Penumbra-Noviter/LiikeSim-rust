"""Kickoff 流程门禁（scripts/kickoff_gate.py）的行为契约。"""
from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts" / "kickoff_gate.py"
sys.path.insert(0, str(ROOT / "scripts"))

import kickoff_gate as kg  # noqa: E402

__all__ = []


def _tickets(*rows: str) -> str:
    body = "\n".join(rows)
    return (
        "## 活跃工单\n\n"
        "| 编号 | 标题 | 状态 | 来源 | 归属方向 |\n"
        "|---|---|---|---|---|\n"
        f"{body}\n"
    )


class TestKickoffGate(unittest.TestCase):
    def test_active_ticket_ids_only_count_in_progress_rows(self) -> None:
        text = _tickets(
            "| T-9001 | 暂停 | ⏸ 留作后续 | x | y |",
            "| T-9002 | 录入 | 📝 已录入 | x | y |",
            "| T-9003 | 进行 | 🔄 进行中 | x | y |",
            "| T-9004 | 完成 | ✅ 已完成 | x | y |",
        )
        self.assertEqual(kg.active_ticket_ids(text), ["T-9003"])
        # 其他节里的 🔄 不算（只认「## 活跃工单」）。
        text = text + "\n## 已完成归档\n\n| T-9005 | z | 🔄 | x | y |\n"
        self.assertEqual(kg.active_ticket_ids(text), ["T-9003"])

    def test_decide_requires_ticket_for_code_paths_only(self) -> None:
        active = _tickets("| T-9003 | 进行 | 🔄 进行中 | x | y |")
        paused = _tickets("| T-9001 | 暂停 | ⏸ 留作后续 | x | y |")
        self.assertTrue(kg.decide(["src/network.rs"], active)[0])
        self.assertFalse(kg.decide(["src/network.rs"], paused)[0])
        self.assertTrue(kg.decide(["README.md", "wiki/modules.md"], paused)[0])
        self.assertFalse(kg.decide(["gui/src/app.rs", "README.md"], paused)[0])
        # 路径分隔符归一（Windows 反斜杠）。
        self.assertFalse(kg.decide(["src\\network.rs"], paused)[0])

    def test_cli_paths_mode_and_skip_escape_hatch(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "TO-TICKETS.md").write_text(
                _tickets("| T-9001 | 暂停 | ⏸ 留作后续 | x | y |"), encoding="utf-8"
            )
            base = [sys.executable, str(SCRIPT), "--root", str(root), "--paths", "src/a.rs"]
            denied = subprocess.run(base, capture_output=True, text=True, check=False)
            self.assertEqual(denied.returncode, 1, denied.stderr)
            self.assertIn("拒绝提交", denied.stderr)

            env = dict(os.environ)
            env[kg.SKIP_ENV] = "1"
            skipped = subprocess.run(base, capture_output=True, text=True, check=False, env=env)
            self.assertEqual(skipped.returncode, 0, skipped.stderr)
            self.assertIn("显式跳过", skipped.stderr)

            (root / "TO-TICKETS.md").write_text(
                _tickets("| T-9003 | 进行 | 🔄 进行中 | x | y |"), encoding="utf-8"
            )
            allowed = subprocess.run(base, capture_output=True, text=True, check=False)
            self.assertEqual(allowed.returncode, 0, allowed.stderr)
            self.assertIn("T-9003", allowed.stdout)

    def test_self_test_contract_passes(self) -> None:
        proc = subprocess.run(
            [sys.executable, str(SCRIPT), "--self-test"], capture_output=True, text=True, check=False
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertIn("全部通过", proc.stdout)


if __name__ == "__main__":
    unittest.main()
