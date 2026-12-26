"""T-1109 本地 GUI 验证入口回归。"""
from __future__ import annotations

import sys
from pathlib import Path
from unittest import TestCase
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import local_verify as lv  # noqa: E402

__all__ = []


class TestLocalVerify(TestCase):
    def test_build_commands_both_crates_and_gui_debug(self) -> None:
        root = Path("C:/repo")
        commands = lv.build_commands(root)
        self.assertEqual(len(commands), 2)
        self.assertEqual(commands[0], ["cargo", "test", "--release", "--locked"])
        self.assertTrue(commands[1][:3] == ["cargo", "test", "--manifest-path"])
        self.assertTrue(commands[1][3].endswith("gui/Cargo.toml") or
                        commands[1][3].endswith("gui\\Cargo.toml"))
        debug = lv.build_commands(root, gui_debug=True)
        self.assertEqual(len(debug), 3)
        self.assertEqual(debug[2], ["cargo", "test", "--manifest-path",
                                   commands[1][3], "--locked"])
        only_gui = lv.build_commands(root, include_root=False)
        self.assertEqual(only_gui, commands[1:])
        only_root = lv.build_commands(root, include_gui=False)
        self.assertEqual(only_root, commands[:1])

    def test_run_commands_reports_codes_and_runner_seam(self) -> None:
        seen: list[list[str]] = []

        def fake_runner(command, root):
            seen.append(list(command))
            return 0 if "ok" in command else 1

        results = lv.run_commands([["cargo", "ok"], ["cargo", "bad"]], Path("."),
                                  runner=fake_runner)
        self.assertEqual(seen, [["cargo", "ok"], ["cargo", "bad"]])
        self.assertEqual([code for _cmd, code in results], [0, 1])

    def test_main_exit_codes(self) -> None:
        with patch.object(lv, "run_commands", return_value=[(["cargo"], 0)]):
            self.assertEqual(lv.main(["--root", ".", "--no-gui"]), 0)
        with patch.object(lv, "run_commands", return_value=[(["cargo"], 1)]):
            self.assertEqual(lv.main(["--root", ".", "--no-root"]), 1)
        self.assertEqual(lv.main(["--no-root", "--no-gui"]), 2)
        self.assertEqual(lv.main(["--root", ".", "--list"]), 0)
