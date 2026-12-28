"""Shared single-task execution lifecycle for VSL training-client experiments.

The sweep runner and ``cross_engine.run_task`` carried the same
queued→running→validating→done/failed sequence, command environment split,
case record and validation/effective persistence.  The sweep entry point is
pinned by archived input manifests, so it remains untouched for now;
``cross_engine`` and future adapters share this implementation instead.
"""
from __future__ import annotations

import json
import subprocess
import sys
import time
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT / "tools") not in sys.path:
    sys.path.insert(0, str(ROOT / "tools"))
from _proof_harness import clean_env
from _spawn import no_window

import run_contract as rc
import task_record as tr

__all__ = ["TaskLaunch", "execute_task"]

RequestCallback = Callable[[str, dict, Path, int | None, str | None], None]


@dataclass(frozen=True)
class TaskLaunch:
    """Engine-specific command launch details for one already-planned task."""

    server: list[str]
    client: list[str]
    server_env: Mapping[str, str]
    client_cwd: Path
    server_timeout: float
    client_timeout: float
    settle_secs: float
    case: Mapping[str, Any]


def execute_task(
    folder: Path,
    task: dict,
    record: dict,
    task_path: Path,
    launch: TaskLaunch,
    *,
    request: RequestCallback | None = None,
) -> dict:
    """Run one task with the shared status lifecycle; return the updated record.

    ``record`` must already be a queued task record with ``config.port``,
    ``config.speed_kmh``, ``config.client_seed`` and
    ``config.sim_seed_controlled``.  Failures and validation errors leave a
    failed task record and re-raise the original exception.
    """
    folder = Path(folder)
    task_path = Path(task_path)

    def publish(status: str, **kwargs: object) -> None:
        rc.write_task_status(task_path, record, status, **kwargs)
        if request is not None:
            request(status, task, folder, record.get("exit_code"), kwargs.get("error"))

    publish("queued")
    publish("running", started_at=tr.now_iso())
    base_env = clean_env()
    base_env.update(OMP_NUM_THREADS="1", MKL_NUM_THREADS="1", PYTHONUTF8="1")
    server_env = {**base_env, **dict(launch.server_env)}
    started = time.perf_counter()
    client_rc: int | None = None
    try:
        (folder / "case.json").write_text(
            json.dumps(dict(launch.case), ensure_ascii=False, indent=2), encoding="utf8"
        )
        with (folder / "client.log").open("wb") as clog:
            with rc.start_server(
                launch.server,
                cwd=folder,
                env=server_env,
                port=int(record["config"]["port"]),
                timeout=launch.server_timeout,
                settle_secs=launch.settle_secs,
                log_path=folder / "server.log",
            ):
                done = subprocess.run(
                    launch.client,
                    cwd=launch.client_cwd,
                    env=base_env,
                    stdout=clog,
                    stderr=subprocess.STDOUT,
                    timeout=launch.client_timeout,
                    **no_window(),
                )
                client_rc = done.returncode
        publish("validating")
        try:
            rc.validate_run_folder(
                folder,
                task["speed_kmh"],
                int(record["config"]["client_seed"]),
            )
        except Exception as exc:
            validation = {"ok": False, "errors": [str(exc)], "checked_at": tr.now_iso()}
            publish(
                "failed",
                exit_code=client_rc,
                error=f"validation: {exc}",
                validation=validation,
                ended_at=tr.now_iso(),
                wall_seconds=time.perf_counter() - started,
            )
            raise
        _, effective = rc.effective_summary(
            folder,
            sim_seed_controlled=record["config"]["sim_seed_controlled"],
        )
        publish(
            "done",
            exit_code=client_rc or 0,
            validation={"ok": True, "errors": [], "checked_at": tr.now_iso()},
            effective=effective,
            ended_at=tr.now_iso(),
            wall_seconds=time.perf_counter() - started,
        )
        return record
    except BaseException as exc:
        if record["status"] not in ("failed", "cancelled"):
            publish(
                "failed",
                exit_code=client_rc,
                error=repr(exc),
                ended_at=tr.now_iso(),
                validation={"ok": False, "errors": [repr(exc)], "checked_at": tr.now_iso()},
                wall_seconds=time.perf_counter() - started,
            )
        raise
