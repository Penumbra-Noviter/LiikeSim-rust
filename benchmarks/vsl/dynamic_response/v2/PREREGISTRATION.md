# highM 动态限速响应跨引擎对照 v2

**与 [v1](../PREREGISTRATION.md) 相同的设计、观测口径、门禁与判定规则，仅将每臂 Java 独立重复从 3 提高到 9。** v1 的 `conflict` 结论保留为历史记录（见 [v1 报告](../REPORT.md)）；v2 另出全新目录、独立运行与报告，不覆盖 v1 产物。

## 修订依据（已查看 v1 结果，如实披露）

v1 的冲突集中在 90 km/h 段：Java W3（90 km/h）与 fixed108 的差 D90=+0.83 km/h，Welch 95% 区间 [−7.30, +8.96]，跨重复 SD 3.71 / 2.42 km/h，n=3/臂的精确置换检验最小双侧 p=0.10，无法分辨 5 km/h 量级的效应；Rust 三个交互种子的 D90 全为负、R90 全为正。按 v1 观测到的 Java 组内 SD（中位约 3.3，取保守 σ=3.5 km/h），n=9/臂时效应差标准误约 1.65 km/h，检出 5 km/h 方向的单侧把握约 0.92、3 km/h 约 0.57。若 Java 90 段真实效应接近 0，任何样本量都不能改变符号；此处只提高分辨率，不改判据、不重选窗口、不调参。

## 设计（除下述外逐字段沿用 v1）

- **路网/需求/时序/采样**：`networks/highM.xml` 原样 100% 需求；0.1 s 步长、首步激活设 108 km/h、600 s（6000 步）、每 1 s 采样 t=1..600；五个分析窗 W0–W4（左开右闭，每窗 120 s）。
- **两臂**：`fixed108` 全程 108；`dyn` 108→60→108→90→108（每段 120 s）。
- **重复**：每臂 Java r1–r9（独立 JVM/目录/端口、仿真随机源不可控、不与 Rust 配对）；Rust default/7/17（`LS_SEED`，`LS_DEMAND_SEED=default`）。共 2 臂 ×（9+3）= 24 格。
- **Java 启动方式（v2 新增说明）**：原版 Java 通过 `benchmarks/experiments/hidden_desktop.py` 在隔离的 Windows 隐藏桌面启动（`CreateDesktopW` + `CreateProcessW(lpDesktop)`），避免前台窗口打扰；jar 字节、JVM 参数（`-Dfile.encoding=UTF-8 -Djava.awt.headless=false -jar`）、端口 7000、每格新 JVM/工作目录与 v1 相同，协议与仿真类不变。首次 `start` 可失败一次，1.5 s 后恰重试一次并记录；重试后仍失败即判该格无效。
- **观测与判据**：控制区、均速/超限比/目标广播/出口辅助口径、门禁 G1–G4、效应 D60/D90/R60/R90 与 `invalid/conflict/supported/partial` 判定全部与 v1 相同（见 [v1 预注册](../PREREGISTRATION.md) 与 [机器预注册](preregistration.json)）。

## 执行与复核

全新目录（本机计划 `runs/dynamic_response_v2/`），运行前写入 `inputs.json`（含 v1 基础驱动、`server.py`、`hidden_desktop.py` 指纹）：

```powershell
cargo build --release --locked --bin liikesim-rs
python benchmarks/vsl/dynamic_response/v2/run.py runs/dynamic_response_v2 --jobs 3
python benchmarks/vsl/dynamic_response/v2/run.py runs/dynamic_response_v2 --check
```

`--check` 只读复算指纹、逐格样本、门禁、CSV 与判定。v1 的原始目录与预注册文件不改；失败格保留证据，仅允许同输入在新目录整矩阵或单格复跑并披露。
