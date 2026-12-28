"""Portable Rust smoke archives. Verification never launches archived programs."""
from __future__ import annotations

import argparse
import json
import shutil
import sys
from pathlib import Path

from .execution import DEFAULT_EXE
from .metrics import compute_run_metrics
from .observer import load_run_record
from .preregistration import load_preregistration
from .profile import canonical_sha256, file_sha256
from .smoke import run_smoke

__all__ = ["main"]

_ROOT = Path(__file__).resolve().parents[2]
_ENGINE = "liikesim-rs.exe"
_PROFILES = ("v2", "v3", "v4")


def _snapshot(source: Path, out: Path) -> Path:
    digest = file_sha256(source)
    if not digest:
        raise FileNotFoundError(source)
    out.mkdir(parents=True, exist_ok=False)
    target = out / _ENGINE
    shutil.copy(source, target)
    if file_sha256(target) != digest:
        raise ValueError("engine changed during copy")
    return target


def _summarize(out: Path, strict: bool) -> dict:
    data = out / "data"
    manifest = json.loads((data / "manifest.json").read_text(encoding="utf8"))
    version = manifest["profile_name"]
    if (version not in _PROFILES or manifest["mode"] != "smoke"
            or manifest["formal_matrix"] is not False or manifest["status"] != "valid"):
        raise ValueError("expected a successful research smoke")
    profile, plan, _ = load_preregistration(version, _ROOT)
    if (canonical_sha256(plan) != manifest["preregistration_sha256"]
            or canonical_sha256(manifest["inputs"]) != manifest["inputs_sha256"]):
        raise ValueError("input mismatch")
    task, = manifest["tasks"]
    attempt, = task["attempts"]
    folder = (data / attempt["dir"]).resolve()
    if not folder.is_relative_to(data.resolve() / "runs"):
        raise ValueError("invalid run path")
    record = load_run_record(folder)
    digest = manifest["inputs"]["exe"]["sha256"]
    if not digest or record.engine_sha256 != digest or record.status != "valid":
        raise ValueError("invalid run identity")
    if strict and file_sha256(out / _ENGINE) != digest:
        raise ValueError("archived engine mismatch")
    spec = next(d for d in profile.demands if d["id"] == record.demand_id)
    metrics = compute_run_metrics(record, profile, demand_spec=spec)
    files = [data / name for name in ("manifest.json", "report.json", "report.md", "metrics_by_run.csv")]
    files += [folder / "record.json", folder / "samples.jsonl"]
    return {"format": 1, "profile": version, "engine": digest,
            "files": {p.name: file_sha256(p) for p in files}, "result": metrics}


def _offline_v2(out: Path) -> None:
    from benchmarks.vsl.dynamic_response.v2 import run as v2
    base = v2.base
    prereg = v2.load_preregistration()
    inputs = json.loads((out / "inputs.json").read_text(encoding="utf8"))
    tasks = base.plan_tasks(prereg, 7310, 7000)
    results = base._analyze(out, prereg, inputs, tasks, base._windows(prereg))
    base._check_analysis(out, *results)
    if not results[-1]["gates_ok"]:
        raise ValueError("invalid sample matrix")
    print("OFFLINE samples only, binaries unchecked:", results[-1]["verdict"])


def main(argv: list[str] | None = None) -> int:
    """Create a fresh archive or verify stored observations without simulation."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("run", "check", "recompute", "v2-offline"))
    parser.add_argument("output", type=Path)
    parser.add_argument("--profile", choices=_PROFILES, default="v4")
    parser.add_argument("--port", type=int, default=7200)
    parser.add_argument("--exe", type=Path, default=_ROOT / DEFAULT_EXE)
    args = parser.parse_args(argv)
    out = args.output.resolve()
    summary = out / "archive.json"
    try:
        if args.mode == "v2-offline":
            _offline_v2(out)
            return 0
        if args.mode == "run":
            if not 1 <= args.port <= 65535:
                raise ValueError("invalid port")
            profile, plan, path = load_preregistration(args.profile, _ROOT)
            engine = _snapshot(args.exe, out)
            rc = run_smoke(out_dir=out / "data", profile=profile, preregistration=plan,
                           preregistration_path=path, profile_name=args.profile,
                           repo_root=_ROOT, exe=engine, port=args.port)
            if rc:
                return rc
            result = _summarize(out, True)
            if not all(result["files"].values()):
                raise ValueError("missing outputs")
            with summary.open("x", encoding="utf8") as handle:
                json.dump(result, handle, ensure_ascii=False, allow_nan=False, indent=2)
        else:
            saved = json.loads(summary.read_text(encoding="utf8"))
            result = _summarize(out, args.mode == "check")
            if canonical_sha256(saved) != canonical_sha256(result):
                raise ValueError("archive mismatch")
        print("OFFLINE engine unchecked" if args.mode == "recompute" else "ENGINE VERIFIED",
              result["profile"], "smoke only")
        return 0
    except (ValueError, OSError, LookupError, TypeError, AttributeError, StopIteration) as exc:
        print(f"research: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
