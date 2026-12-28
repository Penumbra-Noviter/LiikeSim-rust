"""Check the same local defaults as the highM sweep before allocating an attempt."""
from __future__ import annotations

import sys

import sweep

__all__ = ["main"]


def main() -> int:
    """Report all missing dependencies to the desktop launcher."""
    defaults = sweep.smoke
    required = {
        "训练程序": defaults.DEFAULT_TRAINER,
        "训练 Python": defaults.DEFAULT_PYTHON,
        "仿真服务": defaults.DEFAULT_EXE,
        "路网": defaults.DEFAULT_NET,
        "观察器": sweep.ROOT / "target/release/examples/vsl_observe.exe",
    }
    missing = [f"{name} {path}" for name, path in required.items() if not path.is_file()]
    simulator_dir = defaults.DEFAULT_SIMULATOR_DIR
    if not (simulator_dir / "simapp-socket.jar").is_file():
        missing.append(f"仿真器目录（缺 simapp-socket.jar） {simulator_dir}")
    if missing:
        print("缺少以下依赖\n" + "\n".join(missing), file=sys.stderr)
    return int(bool(missing))


if __name__ == "__main__":
    raise SystemExit(main())
