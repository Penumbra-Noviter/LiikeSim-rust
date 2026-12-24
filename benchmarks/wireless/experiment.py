"""Run T-998 power-separation matrix: Rust Ideal/PHY probes plus Java runs."""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "benchmarks" / "wireless")]
from _proof_harness import clean_env  # noqa: E402
from _spawn import no_window  # noqa: E402
import analysis  # noqa: E402
import java_recorder  # noqa: E402
import variants  # noqa: E402

DEFAULT_PROBE = ROOT / "target" / "release" / "examples" / (
    "wireless_probe.exe" if os.name == "nt" else "wireless_probe")
__all__ = ["run_probe", "main"]


def run_probe(exe: str | Path, xml: str | Path, mode: str, end_time: float,
              timeout: float = 600.0) -> tuple[list[dict], float, str]:
    """Run ``wireless_probe`` in ``mode`` and return (parsed_rows, wall_seconds, raw_stdout)."""
    env = clean_env()
    env["LS_WIRELESS_MODE"] = mode
    t0 = time.perf_counter()
    cp = subprocess.run([str(exe), str(xml), str(end_time)], capture_output=True, text=True,
                        env=env, timeout=timeout, **no_window())
    wall = time.perf_counter() - t0
    if cp.returncode != 0:
        raise RuntimeError(f"wireless_probe failed ({cp.returncode}): {cp.stderr[-500:]}")
    return analysis.parse_probe_table(cp.stdout), wall, cp.stdout


def main(argv: list[str] | None = None) -> int:
    """CLI entry point: run the full power-separation matrix and write ``summary.json``."""
    ap = argparse.ArgumentParser(description="Run OBU/RSU power-separation benchmark")
    ap.add_argument("--base", required=True)
    ap.add_argument("--out-dir", required=True)
    ap.add_argument("--end-time", type=float, default=300.0)
    ap.add_argument("--step", type=float, default=0.1)
    ap.add_argument("--repeats", type=int, default=2)
    ap.add_argument("--probe-exe", default=str(DEFAULT_PROBE))
    ap.add_argument("--java", default=str(java_recorder.JAVA))
    ap.add_argument("--jar", default=str(java_recorder.JAR))
    ap.add_argument("--port", type=int, default=7000)
    ap.add_argument("--low-power", default="10.0")
    ap.add_argument("--base-power", default="23.0")
    ap.add_argument("--expected-obu", type=int, default=6)
    ap.add_argument("--expected-rsu", type=int, default=1)
    ap.add_argument("--skip-java", action="store_true")
    args = ap.parse_args(argv)
    if args.repeats < 1:
        raise ValueError("repeats must be >= 1")
    out = Path(args.out_dir)
    out.mkdir(parents=True, exist_ok=True)
    vmeta = variants.generate(args.base, out / "variants", low_power=args.low_power,
                              base_power=args.base_power, expected_obu=args.expected_obu,
                              expected_rsu=args.expected_rsu)
    names = list(vmeta["variants"])
    probe = Path(args.probe_exe)
    if not probe.is_file():
        raise FileNotFoundError(f"probe executable missing: {probe}")
    rust: dict[str, dict] = {"ideal": {}, "phy": {}}
    raw: dict[str, dict] = {"ideal": {}, "phy": {}}
    for mode in ("ideal", "phy"):
        for name in names:
            rows, wall, stdout = run_probe(probe, out / "variants" / f"{name}.xml", mode, args.end_time)
            (out / f"rust_{mode}_{name}.txt").write_text(stdout, encoding="utf-8")
            rust[mode][name] = {"bins": rows, "wall_clock_s": wall}
            raw[mode][name] = stdout
    ideal_base = rust["ideal"]["base"]["bins"]
    ideal_unchanged = all(analysis.tables_equal(ideal_base, rust["ideal"][n]["bins"])
                          and raw["ideal"][n] == raw["ideal"]["base"] for n in names)
    java: dict[str, dict] = {}
    comparisons: dict[str, list[dict]] = {}
    comparisons_arms: dict[str, list[dict]] = {}
    if not args.skip_java:
        for name in names:
            runs, tables = [], []
            for r in range(1, args.repeats + 1):
                run_dir = out / "java" / f"{name}_r{r}"
                meta = java_recorder.record_run(
                    out / "variants" / f"{name}.b64", out / "variants" / f"{name}.xml", run_dir,
                    end_time=args.end_time, step=args.step, port=args.port, java=args.java, jar=args.jar)
                tables.append(analysis.parse_probe_table((run_dir / "bins.txt").read_text(encoding="utf-8")))
                runs.append({k: meta[k] for k in (
                    "attempts", "received", "match_mismatch", "delay_over_0_1s", "truncated_any",
                    "wall_clock_s", "first_available_sequence", "next_sequence",
                    "net_encoded_sha256", "jar_sha256")})
            pooled = analysis.merge_tables(tables)
            java[name] = {"runs": runs, "pooled": pooled}
            comparisons[name] = analysis.compare_tables(pooled, rust["phy"][name]["bins"])
        for name in names:
            if name != "base":
                comparisons_arms[name] = analysis.compare_tables(java["base"]["pooled"], java[name]["pooled"])
    summary = {"schema": 1,
               "parameters": {"end_time": args.end_time, "step": args.step, "repeats": args.repeats,
                              "bin_m": analysis.BIN_M, "low_power": args.low_power,
                              "base_power": args.base_power},
               "variants": vmeta, "rust": rust, "ideal_unchanged": ideal_unchanged, "java": java,
               "comparisons_java_vs_rust_phy": comparisons, "comparisons_java_arms": comparisons_arms}
    (out / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"ideal_unchanged": ideal_unchanged,
                      "rust_ideal_walls": {n: round(rust["ideal"][n]["wall_clock_s"], 3) for n in names},
                      "rust_phy_walls": {n: round(rust["phy"][n]["wall_clock_s"], 3) for n in names},
                      "java_variants": list(java)}, ensure_ascii=False, indent=2))
    return 0 if ideal_unchanged else 1


if __name__ == "__main__":
    raise SystemExit(main())
