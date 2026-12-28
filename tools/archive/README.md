# 历史诊断探针归档

本目录存放 2026-12-29 T-1175 从 `tools/` 顶层移出的 16 个一次性历史诊断探针。
它们保留在仓库中供历史复现与取证；**不属于日常工具、不再计入 `tools/` 顶层脚本登记数**。

- 通用口径与保留的日常工具见 [wiki/tools.md](../../wiki/tools.md)。
- 若需重新运行某个归档探针，请将其复制回 `tools/` 或把 `tools/` 加入 `PYTHONPATH`，
  以满足同目录公共模块（如 `_spawn.py`、`flow_compare.py`）的导入路径。
- 归档清单：`admit_gap.py`、`collect_episodes.py`、`conn_timeline.py`、`e2e_decomp.py`、
  `entry_context.py`、`entry_gate.py`、`entry_gate2.py`、`entry_report.py`、`entry_state.py`、
  `halt_breakdown.py`、`halt_positions.py`、`init_speed_map.py`、`orig_probe.py`、`verify.ps1`、
  `window_occupancy.py`、`zip_sustain_probe.py`。
