"""Sealed multi-attempt cells and staged matrices for frozen experiment drivers.

The congestion flow/capacity drivers each carried the same attempt/seal/manifest
mechanics.  Their entry points are frozen by ``inputs.json`` file hashes, so
they cannot be rewritten in place; new experiment drivers should use this
module instead.  It owns only the reusable lifecycle: sealed attempt reuse and
one-retry, JSON manifests, and ordered concurrent stages.
"""
from __future__ import annotations

import json
import time
from collections.abc import Callable, Iterable, Mapping
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any, TypeVar

from .profile import file_sha256

__all__ = ["freeze_json", "run_stage", "sealed_cell"]

_MAX_ATTEMPTS = 2
_T = TypeVar("_T")
_R = TypeVar("_R")


def _read(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf8"))


def _write_new(path: Path, payload: Any) -> None:
    with path.open("x", encoding="utf8") as stream:
        json.dump(payload, stream, ensure_ascii=False, allow_nan=False, indent=2)


def _require(ok: bool, reason: str) -> None:
    if not ok:
        raise ValueError(reason)


def freeze_json(path: Path, value: Any, *, check: bool) -> None:
    """Create a JSON manifest once, or verify an existing one in check mode."""
    path = Path(path)
    if not check and not path.exists():
        _write_new(path, value)
    _require(path.is_file(), f"missing {path.name}")
    _require(_read(path) == value, f"{path.name} mismatch")


def run_stage(
    jobs: Iterable[_T],
    worker: Callable[[_T], _R],
    *,
    workers: int,
    unchanged: Callable[[], None] | None = None,
) -> list[_R]:
    """Run jobs concurrently in order, then optionally assert inputs stayed put."""
    with ThreadPoolExecutor(max_workers=workers) as pool:
        rows = list(pool.map(worker, list(jobs)))
    if unchanged is not None:
        unchanged()
    return rows


def sealed_cell(
    out: Path,
    name: str,
    identity: Mapping[str, Any],
    runner: Callable[[Path], Mapping[str, Any]],
    *,
    check: bool = False,
) -> dict[str, Any]:
    """Run or reuse one attempt-sealed cell; return the verified saved record.

    ``runner(folder)`` returns the payload stored beside ``identity`` and
    ``seconds`` in ``data.json``.  A failed attempt leaves ``failure.json`` and
    a fresh invocation uses the second attempt directory (one retry).  Check
    mode never calls the runner and rejects missing or damaged seals.
    """
    out = Path(out)
    expected_identity = dict(identity)
    for attempt in range(1, _MAX_ATTEMPTS + 1):
        folder = out / f"{name}-{attempt}"
        data_path, seal_path = folder / "data.json", folder / "sha256.txt"
        if not check and not folder.exists():
            folder.mkdir()
            started = time.monotonic()
            try:
                payload = dict(runner(folder))
                if "identity" in payload or "seconds" in payload:
                    raise ValueError("runner payload must not define identity or seconds")
                record = {
                    "identity": expected_identity,
                    "seconds": time.monotonic() - started,
                    **payload,
                }
                _write_new(data_path, record)
                seal_path.write_text(file_sha256(data_path) or "", encoding="ascii")
            except Exception as exc:
                _write_new(
                    folder / "failure.json",
                    {"error": repr(exc), "details": getattr(exc, "details", None)},
                )
                if attempt == _MAX_ATTEMPTS:
                    raise
                continue
        if not seal_path.exists() and attempt == 1 and folder.exists():
            continue
        _require(
            data_path.is_file() and seal_path.is_file(),
            f"missing sealed record {folder.name}",
        )
        digest = file_sha256(data_path)
        _require(
            bool(digest) and digest == seal_path.read_text(encoding="ascii"),
            f"damaged record {folder.name}",
        )
        record = _read(data_path)
        _require(record.get("identity") == expected_identity, f"run identity {folder.name}")
        return record
    raise ValueError(f"no sealed cell {name}")
