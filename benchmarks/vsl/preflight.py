"""Check local runtime dependencies before allocating an attempt.

Default (highM Rust fixed-speed) checks trainer, trainer Python, service, network,
observer and simulator directory.  ``--feature cross-engine`` additionally checks
the original JAR/JRE.  ``--feature ramp`` only checks the Rust research-kit path.
Every missing item reports the environment variable/CLI flag that configures it.
"""
from __future__ import annotations

import argparse
import os
import sys
from collections.abc import Mapping
from pathlib import Path
from typing import Any

import sweep

__all__ = ["dependency_report", "main"]

_FEATURES = ("highm", "cross-engine", "ramp", "all")


def _external(env: Mapping[str, str], key: str, sibling: Path, legacy: Path, root: Path) -> Path:
    override = env.get(key)
    if override:
        return Path(override)
    candidate = root.parent / sibling
    return candidate if candidate.exists() else legacy


def dependency_report(
    feature: str,
    *,
    defaults: Any,
    root: Path,
    env: Mapping[str, str] | None = None,
) -> tuple[list[str], list[str]]:
    """Return (missing required, optional notes) with configuration hints."""
    env = os.environ if env is None else env
    missing: list[str] = []
    optional: list[str] = []

    def check(label: str, path: Path, hint: str) -> None:
        if not path.is_file():
            missing.append(f"{label}：{path}（配置方式：{hint}）")

    if feature in ("highm", "cross-engine", "all"):
        check("仿真服务", Path(defaults.DEFAULT_EXE),
              "LIIKESIM_... 无此项环境变量，请使用随包 target/release/liikesim-rs.exe 或命令行 --exe")
        check("路网", Path(defaults.DEFAULT_NET),
              "随包 networks/highM.xml 或命令行 --net <路网>；目录移位后请保持相对布局")
        check("观察器", root / "target" / "release" / "examples" / "vsl_observe.exe",
              "使用随包观察器或重新构建 example vsl_observe")
        check("训练程序", Path(defaults.DEFAULT_TRAINER),
              "设置环境变量 LIIKESIM_TRAINER 或命令行 --trainer <main.py>")
        check("训练 Python", Path(defaults.DEFAULT_PYTHON),
              "设置环境变量 LIIKESIM_TRAINER_PYTHON 或命令行 --python <python.exe>")
        simulator_dir = Path(defaults.DEFAULT_SIMULATOR_DIR)
        if not (simulator_dir / "simapp-socket.jar").is_file():
            missing.append(
                f"仿真器目录（缺 simapp-socket.jar）：{simulator_dir}"
                "（配置方式：设置环境变量 LIIKESIM_SIMULATOR_DIR 或命令行 --simulator-dir <目录>）"
            )
    if feature in ("cross-engine", "all"):
        java = _external(env, "LIIKESIM_JAVA", Path("jre") / "bin" / "java.exe",
                         Path(r"D:\Desktop\ai-course\jre\bin\java.exe"), root)
        jar = _external(env, "LIIKESIM_JAR", Path("simapp-socket.jar"),
                        Path(r"D:\Desktop\ai-course\simapp-socket.jar"), root)
        check("Java 运行时", java,
              "设置环境变量 LIIKESIM_JAVA、JAVA_HOME/bin/java.exe 或命令行 --java <java.exe>")
        check("原版仿真 JAR", jar,
              "设置环境变量 LIIKESIM_JAR、命令行 --jar <simapp-socket.jar> 或 --simulator-dir <目录>")
    if feature in ("ramp", "all"):
        check("Rust 服务", Path(defaults.DEFAULT_EXE),
              "使用随包 target/release/liikesim-rs.exe")
        check("ramp_merging 路网", root / "networks" / "ramp_merging_into_the_road_network.xml",
              "保持随包 networks/ 目录完整，或使用命令行 --net")
    if feature == "highm":
        java = _external(env, "LIIKESIM_JAVA", Path("jre") / "bin" / "java.exe",
                         Path(r"D:\Desktop\ai-course\jre\bin\java.exe"), root)
        jar = _external(env, "LIIKESIM_JAR", Path("simapp-socket.jar"),
                        Path(r"D:\Desktop\ai-course\simapp-socket.jar"), root)
        if not java.is_file() or not jar.is_file():
            optional.append(
                "跨引擎对照可选依赖缺失（不影响 Rust highM 实验）："
                f"JRE={java}（LIIKESIM_JAVA）、JAR={jar}（LIIKESIM_JAR）"
            )
    return missing, optional


def main(argv: list[str] | None = None) -> int:
    """Report missing dependencies for the selected feature; nonzero when required missing."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--feature", choices=_FEATURES, default="highm",
                        help="依赖检查范围：highm（默认）/ cross-engine / ramp / all")
    args = parser.parse_args(argv)
    missing, optional = dependency_report(args.feature, defaults=sweep.smoke, root=sweep.ROOT)
    if missing:
        print("缺少以下依赖\n" + "\n".join(missing), file=sys.stderr)
    if optional:
        print("\n".join(optional), file=sys.stderr)
    return int(bool(missing))


if __name__ == "__main__":
    raise SystemExit(main())
