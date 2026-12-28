"""Build both standard Windows distributions and the portable research kit."""
from __future__ import annotations

import argparse
import hashlib
import subprocess
import zipfile
from pathlib import Path

__all__ = ["main"]
_ROOT = Path(__file__).resolve().parents[1]


def _read_package(out: Path, version: str, product: str, names: list[str]) -> dict[str, bytes]:
    base = f"liikesim-{product}-{version}-win64"
    with zipfile.ZipFile(out / f"{base}.zip") as archive:
        return {name: archive.read(f"{base}/{name}") for name in names}


def main() -> None:
    """Build into an unused directory and verify the compressed payload."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", required=True, type=Path)
    out = parser.parse_args().out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    version = (_ROOT / "VERSION").read_text(encoding="utf8").strip()
    for script in ("package_dist.ps1", "package_gui_dist.ps1"):
        subprocess.run(["pwsh", "-NoProfile", "-File", str(_ROOT / "scripts" / script),
                        "-OutputDirectory", str(out)], check=True, cwd=_ROOT)
    assets = _read_package(out, version, "gui", [
        "liikesim-gui.exe", "licenses/OFL.txt", "sample/m4_with_dcp.xml", "BUILD_INFO.txt"])
    server = _read_package(out, version, "rs", ["liikesim-rs.exe", "BUILD_INFO.txt"])
    assets["target/release/liikesim-rs.exe"] = server["liikesim-rs.exe"]
    assets["server-build.txt"] = server["BUILD_INFO.txt"]
    assets["使用说明.md"] = (_ROOT / "scripts/research_usage.md").read_bytes()
    files = ["benchmarks/__init__.py", "networks/ramp_merging_into_the_road_network.xml",
             "tools/_spawn.py", "tools/orig_socket_traj.py", "tools/make_port_variants.py"]
    files.extend(f"benchmarks/model_validation/ramp_cross_engine/preregistration_v{i}.json"
                 for i in (2, 3, 4))
    files.extend(f"benchmarks/experiments/{module}.py" for module in (
        "__init__", "analysis", "demand", "execution", "metrics", "observer", "preregistration",
        "profile", "protocol", "report", "research", "server", "smoke"))
    assets.update({name: (_ROOT / name).read_bytes() for name in files})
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
