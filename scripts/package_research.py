"""Build both standard Windows distributions and the portable research kit."""
from __future__ import annotations

import argparse
import hashlib
import subprocess
import zipfile
from pathlib import Path

__all__ = ["baseline_files", "main", "research_files", "research_sources", "write_baselines"]
_ROOT = Path(__file__).resolve().parents[1]
_OBSERVER = Path("target/release/examples/vsl_observe.exe")


def research_files(root: Path) -> list[str]:
    """Repository-relative source files shipped in the research kit."""
    files = [
        "benchmarks/__init__.py",
        "networks/README.md",
        "networks/highM.xml",
        "networks/ramp_merging_into_the_road_network.xml",
        "networks/multi_entry_exit_highway.xml",
        "networks/consecutive_merge_diverge_highway.xml",
        "networks/bottleneck_lane_highway.xml",
        "networks/signalized_intersection.xml",
        "networks/signalized_intersection_high_demand.xml",
        "networks/signalized_intersection_asymmetric.xml",
        "networks/signal_corridor.xml",
        "networks/orig_two_lane_cross.xml",
        "networks/orig_three_lane_cross.xml",
        "networks/orig_three_lane_t.xml",
        "networks/orig_trunk_demo_a.xml",
        "networks/orig_trunk_demo_b.xml",
        "tools/import_orig_examples.py",
        "tools/net_import_model.py",
        "tools/osm_import.py",
        "tools/profile_wizard.py",
        "tools/sumo_net_import.py",
        "tools/_spawn.py",
        "tools/_proof_harness.py",
        "tools/e2e_restart_smoke.py",
        "tools/orig_socket_traj.py",
        "tools/make_port_variants.py",
        "tools/multi_io_validation.py",
        "tools/multi_io_validation_v6.py",
        "tools/consecutive_merge_diverge_validation.py",
        "tools/bottleneck_lane_validation.py",
        "tools/signal_intersection_validation.py",
        "tools/signal_intersection_v2_validation.py",
        "tools/signal_intersection_v3_validation.py",
        "tools/signal_intersection_v4_validation.py",
        "tools/signal_intersection_v5_validation.py",
        "tools/signal_corridor_validation.py",
        "tools/signal_corridor_validation_v7.py",
        "benchmarks/vsl/dashboard.html",
        "benchmarks/vsl/plan_defaults.json",
        "benchmarks/vsl/networks/multi_entry_exit.json",
        "benchmarks/vsl/networks/consecutive_merge_diverge.json",
        "benchmarks/vsl/scenarios/catalog.json",
        "benchmarks/vsl/scenarios/highM-7.json",
        "benchmarks/vsl/scenarios/highM-17.json",
        "benchmarks/vsl/scenarios/preregistered.json",
    ]
    files.extend(f"benchmarks/model_validation/ramp_cross_engine/preregistration{version}.json"
                 for version in ("", "_v2", "_v3", "_v4"))
    files.extend(
        f"benchmarks/model_validation/synthetic/{version}/{name}"
        for version in ("v1", "v2", "v3", "v4", "v5", "v6", "v7")
        for name in ("__init__.py", "check.py", "PLAN.md")
    )
    files.append("benchmarks/model_validation/synthetic/contract.py")
    files.extend(
        f"benchmarks/model_validation/synthetic/v1/profiles/{name}.json"
        for name in ("multi_entry_exit_highway", "consecutive_merge_diverge_highway",
                     "bottleneck_lane_highway", "signalized_intersection", "signal_corridor")
    )
    files.extend(f"benchmarks/model_validation/synthetic/{version}/profiles/signalized_intersection.json"
                 for version in ("v2", "v3", "v4", "v5"))
    files.append("benchmarks/model_validation/synthetic/v6/profiles/multi_entry_exit_highway.json")
    files.append("benchmarks/model_validation/synthetic/v7/profiles/signal_corridor.json")
    files.extend(f"benchmarks/model_validation/synthetic/matrix/{name}"
                 for name in ("__init__.py", "evidence.py", "run.py", "PLAN.md"))
    files.extend(f"benchmarks/experiments/{module}.py" for module in (
        "__init__", "analysis", "cli", "demand", "execution", "formal", "hidden_desktop",
        "metrics", "observer", "preregistration", "profile", "protocol", "report", "research",
        "sealed_matrix", "server", "smoke"))
    files.extend(f"benchmarks/vsl/{module}.py" for module in (
        "analyze", "compare_engines", "control_policy", "cross_engine", "plan_contract",
        "policy_runner", "preflight", "run_contract", "scenario_library", "sweep",
        "task_executor", "task_record"))
    files.extend(["wiki/gui-guide.md", "wiki/liikesim-architecture.svg"])
    files.extend(f"wiki/gui-guide/{path.name}"
                 for path in sorted((root / "wiki" / "gui-guide").glob("*.jpeg")))
    return sorted(files)


def research_sources(root: Path) -> dict[str, bytes]:
    """Kit payload copied unchanged from the repository, keyed by kit-relative name."""
    sources = {name: (root / name).read_bytes() for name in research_files(root)}
    sources["使用说明.md"] = (root / "scripts/research_usage.md").read_bytes()
    sources["后来者指南.md"] = (root / "HANDOFF.md").read_bytes()
    return sources


def baseline_files() -> list[str]:
    """Repository-relative local inputs that `tools/gate.py --full` reads and a fresh clone lacks.

    `g1` reads the network and `bands` reads the original-engine trajectory. `proto_smoke` and
    `corpora` read the tracked `networks/highM.xml`, so they need nothing from here. Everything else a
    clone misses is historical evidence that only `doc_sync` names, and `--skip-runs-refs` covers it.
    """
    return ["runs/highM_decoded.xml", "runs/orig_sock_highM/traj.csv"]


def write_baselines(root: Path, out: Path) -> Path:
    """Write the gate-input archive into ``out`` and verify it reads back; return the archive path.

    Refuses when an input is missing or tracked files have uncommitted changes, so the archive
    always names the commit whose gate run it reproduces. An existing archive is never overwritten.
    """
    missing = [name for name in baseline_files() if not (root / name).is_file()]
    if missing:
        raise FileNotFoundError(
            "缺少 gate 输入，无法生成基准包：\n" + "\n".join(missing)
            + "\n处置：解压上一个发行版的基准包，把其中的 runs/ 复制到仓库根。")
    git = ["git", "-C", str(root)]
    dirty = subprocess.run([*git, "status", "--porcelain", "--untracked-files=no"],
                           check=True, capture_output=True, text=True).stdout.strip()
    if dirty:
        raise RuntimeError("工作区的已跟踪文件有未提交改动：基准包须在干净提交上生成")
    version = (root / "VERSION").read_text(encoding="utf8").strip()
    commit = subprocess.run([*git, "rev-parse", "HEAD"], check=True, capture_output=True, text=True).stdout.strip()
    assets = {name: (root / name).read_bytes() for name in baseline_files()}
    assets["BUILD_INFO.txt"] = (
        "liikesim-rs 基准包\n"
        f"版本: {version}\n"
        f"git commit: {commit}（干净）\n"
        "内容: tools/gate.py --full --skip-runs-refs 读取的本地产物\n"
        "用法: 把本目录下的 runs/ 复制到仓库根\n"
    ).encode("utf8")
    assets["SHA256SUMS.txt"] = "".join(
        f"{hashlib.sha256(data).hexdigest()}  {name}\n" for name, data in sorted(assets.items())
    ).encode()
    prefix = f"liikesim-baselines-{version}"
    path = out / f"{prefix}.zip"
    out.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(path, "x", zipfile.ZIP_DEFLATED) as archive:
        for name, data in assets.items():
            archive.writestr(f"{prefix}/{name}", data)
    with zipfile.ZipFile(path) as archive:
        for name, data in assets.items():
            if archive.read(f"{prefix}/{name}") != data:
                raise ValueError(f"archive mismatch: {name}")
    return path


def _read_package(out: Path, version: str, product: str, names: list[str]) -> dict[str, bytes]:
    base = f"liikesim-{product}-{version}-win64"
    with zipfile.ZipFile(out / f"{base}.zip") as archive:
        return {name: archive.read(f"{base}/{name}") for name in names}


def main() -> None:
    """Build into an unused directory and verify the compressed payload."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--baselines", action="store_true",
                        help="只生成基准包：打包 tools/gate.py --full 读取的本地产物，须在干净提交上运行")
    args = parser.parse_args()
    out = args.out.resolve()
    if args.baselines:
        path = write_baselines(_ROOT, out)
        print(path, hashlib.sha256(path.read_bytes()).hexdigest())
        return
    out.mkdir(parents=True, exist_ok=False)
    version = (_ROOT / "VERSION").read_text(encoding="utf8").strip()
    for script in ("package_dist.ps1", "package_gui_dist.ps1"):
        subprocess.run(["pwsh", "-NoProfile", "-File", str(_ROOT / "scripts" / script),
                        "-OutputDirectory", str(out)], check=True, cwd=_ROOT)
    subprocess.run(["cargo", "build", "--release", "--locked", "--example", "vsl_observe"],
                   check=True, cwd=_ROOT)
    assets = _read_package(out, version, "gui", [
        "liikesim-gui.exe", "licenses/OFL.txt", "sample/m4_with_dcp.xml", "BUILD_INFO.txt"])
    server = _read_package(out, version, "rs", ["liikesim-rs.exe", "BUILD_INFO.txt"])
    assets["target/release/liikesim-rs.exe"] = server["liikesim-rs.exe"]
    assets["target/release/traj_diag.exe"] = (_ROOT / "target" / "release" / "traj_diag.exe").read_bytes()
    assets["server-build.txt"] = server["BUILD_INFO.txt"]
    assets.update(research_sources(_ROOT))
    assets[_OBSERVER.as_posix()] = (_ROOT / _OBSERVER).read_bytes()
    assets["SHA256SUMS.txt"] = "".join(
        f"{hashlib.sha256(data).hexdigest()}  {name}\n" for name, data in sorted(assets.items())
    ).encode()
    base = f"liikesim-research-{version}-win64"
    path = out / f"{base}.zip"
    with zipfile.ZipFile(path, "x", zipfile.ZIP_DEFLATED) as archive:
        for name, data in assets.items():
            archive.writestr(f"{base}/{name}", data)
    with zipfile.ZipFile(path) as archive:
        for name, data in assets.items():
            if archive.read(f"{base}/{name}") != data:
                raise ValueError(f"archive mismatch: {name}")
    print(path, hashlib.sha256(path.read_bytes()).hexdigest())


if __name__ == "__main__":
    main()
