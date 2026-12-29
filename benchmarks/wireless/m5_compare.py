"""M5a cross-engine wireless comparison: Java vs Rust ideal/phy/phy_mac (T-1177).

Runs the T-998 Java recorder on one network and compares pooled Java per-bin
acceptance/delay with deterministic Rust probe runs in each wireless mode.
This is a descriptive characterization: it validates input completeness
(non-empty attempts, no RSU cache truncation) and reports signed per-bin and
aggregate differences without fitting parameters or applying pass thresholds.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "benchmarks" / "wireless")]
import analysis  # noqa: E402
import experiment  # noqa: E402
import java_recorder  # noqa: E402
import variants  # noqa: E402

__all__ = ["M5_COMPARE_SCHEMA", "DEFAULT_MODES", "java_run_record", "main"]
M5_COMPARE_SCHEMA = 1
DEFAULT_MODES = ("ideal", "phy", "phy_mac")
_JAVA_META_KEYS = ("attempts", "received", "match_mismatch", "delay_over_0_1s",
                   "truncated_any", "wall_clock_s", "first_available_sequence",
                   "next_sequence", "net_encoded_sha256", "jar_sha256")


def _sha256(path: str | Path) -> str:
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def java_run_record(meta: dict) -> dict:
    """Select the stable per-run summary fields from ``java_recorder`` metadata."""
    return {key: meta[key] for key in _JAVA_META_KEYS}


def main(argv: list[str] | None = None) -> int:
    """CLI entry point; writes ``summary.json`` and prints a compact JSON summary."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True, help="decoded network XML")
    parser.add_argument("--out-dir", required=True)
    parser.add_argument("--end-time", type=float, default=300.0)
    parser.add_argument("--step", type=float, default=0.1)
    parser.add_argument("--repeats", type=int, default=3)
    parser.add_argument("--modes", default=",".join(DEFAULT_MODES))
    parser.add_argument("--probe-exe", default=str(experiment.DEFAULT_PROBE))
    parser.add_argument("--java", default=str(java_recorder.JAVA))
    parser.add_argument("--jar", default=str(java_recorder.JAR))
    parser.add_argument("--port", type=int, default=7000)
    parser.add_argument("--low-power", default="10.0")
    parser.add_argument("--base-power", default="23.0")
    parser.add_argument("--expected-obu", type=int, default=6)
    parser.add_argument("--expected-rsu", type=int, default=1)
    parser.add_argument("--skip-java", action="store_true")
    args = parser.parse_args(argv)
    if args.repeats < 1:
        raise ValueError("repeats must be >= 1")
    modes = [mode.strip() for mode in args.modes.split(",") if mode.strip()]
    if not modes or len(set(modes)) != len(modes):
        raise ValueError("modes must be a non-empty unique list")
    for mode in modes:
        if mode not in DEFAULT_MODES:
            raise ValueError(f"unsupported mode: {mode!r}")
    out = Path(args.out_dir)
    out.mkdir(parents=True, exist_ok=False)
    vmeta = variants.generate(args.base, out / "variants", low_power=args.low_power,
                              base_power=args.base_power, expected_obu=args.expected_obu,
                              expected_rsu=args.expected_rsu)
    base_xml = out / "variants" / vmeta["variants"]["base"]["decoded"]
    base_b64 = out / "variants" / vmeta["variants"]["base"]["encoded"]
    probe = Path(args.probe_exe)
    if not probe.is_file():
        raise FileNotFoundError(f"probe executable missing: {probe}")

    rust: dict[str, dict] = {}
    for mode in modes:
        rows, wall, stdout = experiment.run_probe(probe, base_xml, mode, args.end_time)
        (out / f"rust_{mode}.txt").write_text(stdout, encoding="utf-8")
        rust[mode] = {
            "bins": rows,
            "wall_clock_s": wall,
            "aggregate": analysis.aggregate_rows(rows),
        }

    java: dict = {"runs": [], "pooled": []}
    comparisons: dict[str, list[dict]] = {}
    if not args.skip_java:
        tables: list[list[dict]] = []
        for repeat in range(1, args.repeats + 1):
            run_dir = out / "java" / f"base_r{repeat}"
            meta = java_recorder.record_run(
                base_b64, base_xml, run_dir, end_time=args.end_time, step=args.step,
                port=args.port, java=args.java, jar=args.jar)
            if meta.get("truncated_any"):
                raise RuntimeError(f"RSU cache truncation in java run r{repeat}: {run_dir}")
            if not meta.get("attempts") or not meta.get("received"):
                raise RuntimeError(f"empty Java attempts/received in run r{repeat}: {meta!r}")
            tables.append(analysis.parse_probe_table(
                (run_dir / "bins.txt").read_text(encoding="utf-8")))
            java["runs"].append({**java_run_record(meta), "run_dir": str(run_dir)})
        java["pooled"] = analysis.merge_tables(tables)
        java["aggregate"] = analysis.aggregate_rows(java["pooled"])
        for mode in modes:
            comparisons[mode] = analysis.compare_tables(java["pooled"], rust[mode]["bins"])

    summary = {
        "schema": M5_COMPARE_SCHEMA,
        "parameters": {
            "net": str(Path(args.base).resolve()),
            "net_sha256": _sha256(args.base),
            "end_time": args.end_time,
            "step": args.step,
            "repeats": args.repeats,
            "bin_m": analysis.BIN_M,
            "modes": modes,
            "probe_exe": str(probe.resolve()),
            "probe_sha256": _sha256(probe),
            "jar": str(Path(args.jar).resolve()),
            "jar_sha256": _sha256(args.jar) if Path(args.jar).is_file() else None,
            "port": args.port,
        },
        "variants": vmeta,
        "java": java,
        "rust": rust,
        "comparisons_java_vs_rust": comparisons,
    }
    (out / "summary.json").write_text(
        json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({
        "java_aggregate": java.get("aggregate"),
        "rust_aggregates": {mode: rust[mode]["aggregate"] for mode in modes},
        "written": str(out / "summary.json"),
    }, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
