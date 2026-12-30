"""Sealed cell lifecycles, staged matrices and JSON manifests for experiment drivers.

The congestion flow/capacity drivers each carried the same attempt/seal/manifest
mechanics.  Their entry points are frozen by ``inputs.json`` file hashes, so
they cannot be rewritten in place; new experiment drivers should use this
module instead.  It owns the reusable lifecycle:

* :func:`sealed_cell` — multi-attempt cell with one retry (new drivers);
* :func:`sealed_single` — single-shot cell with resume/verify/interrupted
  handling (no silent rerun), used by the synthetic matrix;
* :func:`freeze_json` — create-once manifests;
* :func:`run_stage` — ordered concurrent stages.

Both seal formats (``sha256.txt`` written with or without a trailing newline)
are read through one verification path.
"""
from __future__ import annotations

import json
import time
from collections.abc import Callable, Iterable, Mapping
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any, TypeVar

from .execution import now_utc
from .profile import file_sha256

__all__ = ["freeze_json", "run_stage", "sealed_cell", "sealed_single"]

_MAX_ATTEMPTS = 2
_T = TypeVar("_T")
_R = TypeVar("_R")


def _read(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf8"))


def _write_new(path: Path, payload: Any) -> None:
    with path.open("x", encoding="utf8") as stream:
        json.dump(payload, stream, ensure_ascii=False, allow_nan=False, indent=2, sort_keys=True)
        stream.write("\n")


def _write_seal(seal_path: Path, data_path: Path) -> None:
    """Write the digest with a trailing newline (one seal dialect for all cells)."""
    seal_path.write_text((file_sha256(data_path) or "") + "\n", encoding="ascii")


def _read_seal(seal_path: Path) -> bytes:
    """Read the seal bytes and ignore a trailing newline (both seal dialects)."""
    return seal_path.read_bytes().strip()


def _seal_state(folder: Path, identity: Mapping[str, Any]) -> tuple[dict[str, Any] | None, str]:
    """Verify an existing sealed cell: ``ok`` / ``damaged`` / ``identity_mismatch``.

    Missing data or seal is ``missing`` (the caller decides between rerun and
    failure); a malformed digest and a mismatched identity are distinct states so
    evidence can report them without guessing.
    """
    data_path, seal_path = folder / "data.json", folder / "sha256.txt"
    if not seal_path.is_file():
        return None, "missing"
    # 封签存在但数据缺失/被篡改：损坏，不能当作「中断重跑」。
    if not data_path.is_file():
        return None, "damaged"
    digest = file_sha256(data_path)
    if not digest or digest.encode("ascii") != _read_seal(seal_path):
        return None, "damaged"
    record = _read(data_path)
    if record.get("identity") != dict(identity):
        return None, "identity_mismatch"
    return record, "ok"


def _interrupted_path(folder: Path, backup_root: Path) -> Path:
    backup = backup_root / f"{folder.name}.interrupted"
    suffix = 2
    while backup.exists():
        backup = backup_root / f"{folder.name}.interrupted-{suffix}"
        suffix += 1
    return backup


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
                _write_seal(seal_path, data_path)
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
        record, state = _seal_state(folder, expected_identity)
        _require(state != "missing", f"missing sealed record {folder.name}")
        _require(state != "damaged", f"damaged record {folder.name}")
        _require(state != "identity_mismatch", f"run identity {folder.name}")
        return record
    raise ValueError(f"no sealed cell {name}")


def sealed_single(
    folder: Path,
    identity: Mapping[str, Any],
    runner: Callable[[Path], Mapping[str, Any]],
    *,
    resume: bool = False,
    verify_only: bool = False,
    backup_root: Path | None = None,
) -> tuple[dict[str, Any] | None, str]:
    """Run or reuse one single-shot cell; return ``(record, state)``.

    This is the no-silent-rerun lifecycle used by the synthetic matrix: a failed
    attempt leaves ``failure.json`` and is never retried automatically.  States:
    ``ok`` / ``missing`` / ``failed`` / ``damaged`` / ``identity_mismatch``.

    ``resume`` reuses a sealed cell and moves an interrupted (unsealed) folder to
    ``backup_root/<name>.interrupted[-N]`` before rerunning.  ``verify_only``
    never writes or calls the runner.  Without ``resume`` an existing folder is
    rejected (no overwrite); an interrupted folder without ``backup_root`` also
    raises instead of guessing a backup location.
    """
    folder = Path(folder)
    expected_identity = dict(identity)
    data_path, seal_path, fail_path = folder / "data.json", folder / "sha256.txt", folder / "failure.json"
    if folder.exists():
        if not verify_only and not resume:
            raise ValueError(f"单元目录已存在，拒绝覆盖: {folder}")
        if fail_path.is_file():
            return None, "damaged" if seal_path.exists() else "failed"
        if seal_path.exists():
            record, state = _seal_state(folder, expected_identity)
            return record, state
        if verify_only:
            return None, "damaged"
        if backup_root is None:
            raise ValueError(f"未完成的单元目录已存在，拒绝覆盖: {folder}")
        folder.rename(_interrupted_path(folder, Path(backup_root)))
    if verify_only:
        return None, "missing"
    folder.mkdir(parents=True, exist_ok=False)
    try:
        payload = dict(runner(folder))
        if "identity" in payload:
            raise ValueError("runner payload must not define identity")
        record = {"identity": expected_identity, **payload}
        _write_new(data_path, record)
        _write_seal(seal_path, data_path)
        return record, "ok"
    except Exception as exc:  # noqa: BLE001 - 保留失败现场，禁止静默重跑
        _write_new(
            fail_path,
            {
                "identity": expected_identity,
                "error": f"{type(exc).__name__}: {exc}",
                "at": now_utc(),
            },
        )
        return None, "failed"
