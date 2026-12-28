from __future__ import annotations

import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from benchmarks.experiments.sealed_matrix import freeze_json, run_stage, sealed_cell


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


if __name__ == "__main__":
    unittest.main()
