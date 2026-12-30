from __future__ import annotations

import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from benchmarks.experiments.sealed_matrix import (
    freeze_json,
    run_stage,
    sealed_cell,
    sealed_single,
)


class SealedMatrixTest(unittest.TestCase):
    def test_freeze_json_creates_once_and_rejects_mismatch(self) -> None:
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "inputs.json"
            freeze_json(path, {"a": 1}, check=False)
            freeze_json(path, {"a": 1}, check=True)
            with self.assertRaisesRegex(ValueError, "mismatch"):
                freeze_json(path, {"a": 2}, check=True)
            missing = Path(tmp) / "missing.json"
            with self.assertRaisesRegex(ValueError, "missing"):
                freeze_json(missing, {"a": 1}, check=True)
            self.assertFalse(missing.exists())

    def test_sealed_cell_runs_once_seals_and_reuses(self) -> None:
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            calls: list[Path] = []

            def runner(folder: Path) -> dict:
                calls.append(folder)
                return {"value": 42}

            identity = {"name": "cell", "port": 7100}
            first = sealed_cell(out, "cell", identity, runner)
            self.assertEqual(calls, [out / "cell-1"])
            self.assertEqual(first["identity"], identity)
            self.assertEqual(first["value"], 42)
            self.assertGreaterEqual(first["seconds"], 0.0)
            saved = json.loads((out / "cell-1" / "data.json").read_text(encoding="utf8"))
            self.assertEqual(saved, first)

            again = sealed_cell(out, "cell", identity, runner, check=True)
            self.assertEqual(again, first)
            self.assertEqual(len(calls), 1)

    def test_sealed_cell_retries_once_after_failure(self) -> None:
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            calls: list[Path] = []

            def runner(folder: Path) -> dict:
                calls.append(folder)
                if len(calls) == 1:
                    raise ValueError("first failed")
                return {"value": 7}

            record = sealed_cell(out, "cell", {"name": "cell"}, runner)
            self.assertEqual(calls, [out / "cell-1", out / "cell-2"])
            self.assertEqual(record["value"], 7)
            self.assertFalse((out / "cell-1" / "sha256.txt").exists())
            failure = json.loads((out / "cell-1" / "failure.json").read_text(encoding="utf8"))
            self.assertIn("first failed", failure["error"])
            self.assertEqual(sealed_cell(out, "cell", {"name": "cell"}, runner, check=True), record)

    def test_sealed_cell_rejects_tampering_and_identity_change(self) -> None:
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            record = sealed_cell(out, "cell", {"name": "cell"}, lambda folder: {"value": 1})
            self.assertEqual(record["value"], 1)
            with self.assertRaisesRegex(ValueError, "run identity"):
                sealed_cell(out, "cell", {"name": "other"}, lambda folder: {"value": 1}, check=True)
            (out / "cell-1" / "data.json").write_text(
                json.dumps(dict(record, value=2)), encoding="utf8"
            )
            with self.assertRaisesRegex(ValueError, "damaged record"):
                sealed_cell(out, "cell", {"name": "cell"}, lambda folder: {"value": 1}, check=True)
            missing = out / "missing"
            with self.assertRaisesRegex(ValueError, "missing sealed record"):
                sealed_cell(missing, "cell", {"name": "cell"}, lambda folder: {"value": 1}, check=True)

    def test_sealed_cell_resumes_second_attempt_after_partial_first(self) -> None:
        with TemporaryDirectory() as tmp:
            out = Path(tmp)
            (out / "cell-1").mkdir()
            calls: list[Path] = []

            def runner(folder: Path) -> dict:
                calls.append(folder)
                return {"value": 3}

            record = sealed_cell(out, "cell", {"name": "cell"}, runner)
            self.assertEqual(calls, [out / "cell-2"])
            self.assertEqual(record["value"], 3)

    def test_run_stage_preserves_order_and_checks_unchanged(self) -> None:
        checked: list[str] = []
        rows = run_stage(
            [3, 1, 2],
            lambda value: value * 10,
            workers=2,
            unchanged=lambda: checked.append("verified"),
        )
        self.assertEqual(rows, [30, 10, 20])
        self.assertEqual(checked, ["verified"])

    def test_sealed_single_runs_once_and_reuses_without_retry(self) -> None:
        with TemporaryDirectory() as tmp:
            cell = Path(tmp) / "cell"
            calls: list[Path] = []

            def runner(folder: Path) -> dict:
                calls.append(folder)
                return {"value": 5}

            record, state = sealed_single(cell, {"k": 1}, runner)
            self.assertEqual((state, record["value"]), ("ok", 5))
            self.assertEqual(calls, [cell])
            self.assertTrue((cell / "sha256.txt").read_bytes().endswith(b"\n"))
            record, state = sealed_single(
                cell, {"k": 1}, runner, resume=True
            )
            self.assertEqual((state, record["value"]), ("ok", 5))
            self.assertEqual(calls, [cell], "已封签单元不得重跑")
            with self.assertRaisesRegex(ValueError, "拒绝覆盖"):
                sealed_single(cell, {"k": 1}, runner)
            _, state = sealed_single(cell, {"k": 2}, runner, verify_only=True)
            self.assertEqual(state, "identity_mismatch")

    def test_sealed_single_failure_is_never_rerun_and_verify_modes(self) -> None:
        with TemporaryDirectory() as tmp:
            cell = Path(tmp) / "cell"
            calls: list[Path] = []

            def runner(folder: Path) -> dict:
                calls.append(folder)
                raise RuntimeError("boom")

            record, state = sealed_single(cell, {}, runner)
            self.assertIsNone(record)
            self.assertEqual(state, "failed")
            failure = json.loads((cell / "failure.json").read_text(encoding="utf8"))
            self.assertIn("boom", failure["error"])
            self.assertIn("at", failure)
            _, state = sealed_single(cell, {}, runner, resume=True)
            self.assertEqual(state, "failed")
            self.assertEqual(calls, [cell], "失败的单元不得自动重跑")
            self.assertEqual(sealed_single(Path(tmp) / "missing", {}, runner, verify_only=True)[1], "missing")

    def test_sealed_single_resume_moves_interrupted_cell(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            cell = root / "cell"
            cell.mkdir()
            (cell / "data.json").write_bytes(b"partial")
            calls: list[Path] = []

            def runner(folder: Path) -> dict:
                calls.append(folder)
                return {"value": 1}

            _, state = sealed_single(cell, {}, runner, verify_only=True)
            self.assertEqual(state, "damaged")
            self.assertEqual(calls, [])
            record, state = sealed_single(cell, {}, runner, resume=True, backup_root=root)
            self.assertEqual((state, record["value"]), ("ok", 1))
            self.assertEqual((root / "cell.interrupted" / "data.json").read_bytes(), b"partial")
            self.assertEqual(calls, [cell])
            unbacked = root / "unbacked"
            unbacked.mkdir()
            (unbacked / "data.json").write_bytes(b"partial")
            with self.assertRaisesRegex(ValueError, "未完成"):
                sealed_single(unbacked, {}, runner, resume=True)


if __name__ == "__main__":
    unittest.main()
