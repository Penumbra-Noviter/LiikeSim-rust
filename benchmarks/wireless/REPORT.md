# T-998 功率分离与距离分箱对拍（批次 225，2026-12-24）

- 输入/基线：`91bd0ed`；`runs/highM_decoded.xml` SHA256 `54387869123e180b8e9edb0b622b70991836505f0e701724f48cc778536a74d2`（15,646 B；base64 编码与训练程序 `roadNet/ramp_merge_2_zadao_highM.xml` 逐字节相同）；`simapp-socket.jar` SHA256 `5dbf6b7a53356fe65c0fcbe6d445ffe4d4067a2e36e4fa0632946e291d305d5d`。
- 预注册：`end_time=300 s`、`dt=0.1 s`、10 m 分箱；Java 每臂 3 次独立新进程运行；Rust `wireless_probe` 每模式/变体 1 次（确定性）。Java 需求随机源为未播种 `Math.random`，**无法跨臂固定同一车辆轨迹**；按独立重复比较分箱接受率（原始 attempts 数随每次运行波动）。
- 变体：`base`、`obu_tx10`（仅 6 个 `<obu txPower>` 23→10 dBm）、`rsu_tx10`（仅 1 个 `<rsu txPower>` 23→10 dBm）；生成时逐份断言只改目标属性。
- 复跑：`cargo build --release --example wireless_probe` 后 `python benchmarks/wireless/experiment.py --base runs/highM_decoded.xml --out-dir .scratch/b225/exp300 --end-time 300 --repeats 3 --probe-exe target/release/examples/wireless_probe.exe`。

## 判定性检查与单次运行

- **Rust Ideal**：三变体 `wireless_probe` 输出逐字节相同（收包集合的箱计数不变；Ideal 不读无线电属性）。
- **Rust PHY**：`base` 与 `rsu_tx10` 输出逐字节相同；`base` 与 `obu_tx10` 不同 ⇒ 上行接收只受 OBU 发射功率影响。
- Java 单次运行 attempts/received/接受率（每次全新 jar 进程）：

| 臂 | r1 | r2 | r3 | 合并 |
|---|---|---|---|---|
| base | 49620/6535/0.1317 | 58901/7582/0.1287 | 51595/6715/0.1301 | 160116/20832/0.1301 |
| obu_tx10 | 54384/2866/0.0527 | 52207/2688/0.0515 | 57247/2956/0.0516 | 163838/8510/0.0519 |
| rsu_tx10 | 46987/6185/0.1316 | 50672/6507/0.1284 | 57048/7418/0.1300 | 154707/20110/0.1300 |

- 过期/淘汰：三臂合并 `delay>0.1 s` 均为 0、`truncated_any` 均为 0；最大到达时延 14.02 / 7.66 / 13.94 ms（base/obu/rsu）。
- 到达时延合并均值：Java base 4.19 ms、obu 2.69 ms、rsu 4.13 ms；Rust PHY 全部 312–313 µs（传播+帧时长，不含 MAC 排队）。
- Java 每次运行 `match_mismatch` = received 的 5.8%–8.5%（BSM 载荷位置与上一采样步位置的 10 m 箱差异；Java 调度时刻浮点漂移导致约 3 m 的步偏移，仅作诊断）。

## Java/Rust PHY 分箱接受率（pooled）

| 距离(m) | Java base att/rec/rate | Java obu | Java rsu | Rust base | Rust obu | Rust rsu |
|---|---|---|---|---|---|---|
| 0–10 | 4171/3577/0.858 | 4378/3881/0.886 | 4066/3505/0.862 | 1.000 | 0.989 | 1.000 |
| 10–20 | 4432/3824/0.863 | 4659/3124/0.671 | 4331/3750/0.866 | 0.996 | 0.736 | 0.996 |
| 20–30 | 4288/3527/0.823 | 4400/1117/0.254 | 4090/3385/0.828 | 0.954 | 0.285 | 0.954 |
| 30–40 | 4266/3054/0.716 | 4440/317/0.071 | 4156/3011/0.724 | 0.835 | 0.073 | 0.835 |
| 40–50 | 4124/2357/0.572 | 4261/50/0.012 | 3987/2254/0.565 | 0.667 | 0.016 | 0.667 |
| 50–60 | 4200/1733/0.413 | 4311/14/0.003 | 4049/1600/0.395 | 0.481 | 0.003 | 0.481 |
| 60–80 | 8174/1805/0.221 | 8350/6/0.001 | 7888/1748/0.222 | 0.256 | 0.001 | 0.256 |
| 80–100 | 8187/641/0.078 | 8354/0/0.000 | 7890/591/0.075 | 0.089 | 0.000 | 0.089 |
| 100–150 | 20173/298/0.015 | 20565/1/0.000 | 19485/256/0.013 | 0.018 | 0.000 | 0.018 |
| 150–200 | 19964/15/0.001 | 20451/0/0.000 | 19355/10/0.001 | 0.002 | 0.000 | 0.002 |
| 200–420 | 78137/1/0.000 | 79669/0/0.000 | 75410/0/0.000 | 0.000 | 0.000 | 0.000 |

注：末行合并 200–420 m 的全部 10 m 细箱（`summary.json` 为全量 42 箱）；表中各臂行和与合并接受率一致。

## 结论（实测，不推断因果收益）

- 只降 OBU 功率：Java 合并接受率 0.1301→0.0519，10–20 m 起逐箱下降；Rust PHY 同方向下降（0.1603→0.0601），20–60 m 箱率与 Java 接近。
- 只降 RSU 功率：Java 合并接受率 0.1300（与 base 的 0.1301 同量级；三次运行 0.1284–0.1316），Rust PHY 与 base 逐字节相同 ⇒ RSU `txPower` 不参与上行 BSM 接收。
- Java 与 Rust 衰减形状一致；Rust 不含 MAC 排队/退避，接受率略高、时延 312 µs vs Java ~4 ms ⇒ 时延差不是传播公式差异。
- 边界：Java 轨迹不可固定（独立重复以分布对照）；`match_mismatch` 见上；0 分母记 `na`；原始 CSV/JSON 在 `.scratch/b225/exp300/`（本机，不入库）。
- 固化真实探针 fixture（T-1008 / TD-287）：`benchmarks/wireless/fixtures/highM_30s_ideal.txt` 与 `highM_30s_phy.txt` 为 `wireless_probe` 在 `runs/highM_decoded.xml` 上 30 s、0.1 s 步长的真实输出；`tests/test_wireless_bench.py` 对其做解析→规范化格式化往返断言，并检查公开 helper 均有 docstring。

## M3 `phy_mac` 实测（T-1014，批次 229，2026-12-25）

- 测量日期：2026-12-25；测量时 HEAD `6eda23b0ee0ae03d7f720f7c17368a64badb11ba`（批次 229 起点 `8395a71`；本批最终合并提交见 `TO-TICKETS.md` 批次 229 归档）。
- 输入：`runs/highM_decoded.xml`；`end_time=30 s`、`dt=0.1 s`、`bin_m=10`；`LS_WIRELESS_SEED` 默认值。命令（每模式先 `cargo build --release --locked --example wireless_probe`）：
  `$env:LS_WIRELESS_MODE='phy_mac'; target\release\examples\wireless_probe.exe runs\highM_decoded.xml 30.0`
- 口径：attempts = 每步在网且装 OBU 车辆（与 `phy` 同）；accepted = 该步进入 RSU BSM 缓存的记录数（按 BSM 自带坐标/生成时刻回箱）；延迟 = `receive_time − generation_time`（含 MAC DIFS/退避等待）；`# stats` 行来自 `Simulator::phy_mac_stats()`（字段口径见 `CODE_WIKI.md` / `src/sim/wireless_mac.rs::PhyMacStats`）。fixture = `benchmarks/wireless/fixtures/highM_30s_phy_mac.txt`（解析→规范化往返覆盖于 `tests/test_wireless_bench.py`）。

### ① highM 30 s：三模式同输入对照

| 模式 | attempts | accepted | accept_rate | mean_delay_us | wall_ms（3 次） |
|---|---:|---:|---:|---:|---|
| ideal | 2336 | 1148 | 0.491438 | 0.000 | 15.8 / 15.1 / 23.5 |
| phy（M2 基线） | 2336 | 324 | 0.138699 | 312.114 | 16.0 / 15.7 / 16.1 |
| **phy_mac（M3）** | 2336 | 302 | 0.129281 | 2835.894 | **175.1 / 177.1 / 176.2** |

- `phy_mac` 的 `# stats`：`enqueued=2336 dropped_retry_exhausted=0 tx_started=2336 rx_busy=3165 rx_below_sensitivity=6609 rx_sir_fail=11807 rx_delivered_rsu_bsm=302 rx_delivered_obu_vsl=0 nav_updates=16903 defer_nav=78108 defer_busy=1996`。该次 `wireless_probe` 未调用 `set_rsu_speed_limit` ⇒ VSL 目标为空，RSU 不发 VSL；`rx_delivered_obu_vsl=0` 不是下行能力证据（显式目标对照见 ④）。
- 读法（实测，不作因果/收益宣称）：`enqueued` 与 attempts 同数（每车每步一条 BSM）；302 条经 SIR 通过并按到达序入 RSU 缓存，接受率 0.129 低于 `phy` 的 0.139（MAC 退避/NAV/重叠干扰引入竞争与丢弃；`rx_busy`/`rx_sir_fail` 分别为 3165 / 11807）；平均时延 2.84 ms 含 DIFS/退避等待（`phy` 无 MAC 仅 0.312 ms）；墙钟约 176 ms vs 16 ms（事件时钟 + 共享信道 + MAC 状态机开销，30 s 仿真绝对耗时仍 <0.2 s）。`rx_sir_fail` 是包含 BSM 与 VSL 的混合计数，不能充当 VSL 丢包分母；`phy_mac` 与 `phy` **不逐包、不逐值对齐 Java**；本表只说明 Rust 内部模式差异。

### ② 密度梯度（构造合成直路 + 低速 OBU 车群；本机证据脚本 `.scratch/m3-kickoff-20261225/density_probe.py`）

构造：单直路 1000 m/2 车道（限速 30 m/s）、RSU 位于 `(30, 0)`、车辆类型 `maxSpeed=1.0 / normSpeed=0.5 / desiredSpeed=0.5 / loadOBU=true`、XML `carInput volume` 取 10/150/200/400/1600（30 s 窗口内 attempts = 31/333/484/704/824 ≈ 1/11/16/23/27 辆在网 OBU × ~30 步；**未能达到 40 辆档**——低速单路在 30 s 窗口的排队长/生成节律上限；档位仅作事件量/耗时梯度，不等同于精确 N=1/5/10/20/40）：

| volume | attempts（phy/phy_mac） | accepted phy | accepted phy_mac | accept_rate phy / phy_mac | wall_ms phy / phy_mac | phy_mac stats（enqueued / rx_sir_fail / nav_updates / defer_nav） |
|---:|---:|---:|---:|---|---|---|
| 10 | 31 / 31 | 28 | 29 | 0.9032 / 0.9355 | 8.8 / 10.0 | 31 / 2 / 31 / 0 |
| 150 | 333 / 333 | 325 | 323 | 0.9760 / 0.9700 | 9.4 / 17.5 | 333 / 10 / 639 / 1161 |
| 200 | 484 / 484 | 468 | 470 | 0.9669 / 0.9711 | 10.1 / 24.6 | 484 / 14 / 1256 / 6723 |
| 400 | 704 / 704 | 682 | 689 | 0.9688 / 0.9787 | 10.7 / 32.7 | 704 / 16 / 2116 / 10371 |
| 1600 | 824 / 824 | 804 | 797 | 0.9757 / 0.9672 | 10.8 / 33.8 | 824 / 27 / 2636 / 7171 |

- 读法：随车群档位上移，`phy_mac` 事件量（enqueued/tx）线性增长、墙钟约 10→34 ms；`rx_sir_fail` 2→27、`nav_updates` 31→2636、`defer_nav` 0→10371（NAV 推迟随密度上升，与共享信道竞争一致）；接受率在 0.935–0.979 间波动（该构造下车距近、RSU 位于起始段、无 RSU 下行 VSL 参与），**不宣称单调性或因果收益**。
- 与 `phy` 对照：同输入 attempts 完全一致；接受率同量级、两模式各有高低（差异来自 MAC 退避/NAV/SIR 干扰与随机流，样本量小不做显著性结论）；`phy_mac` 墙钟约为 `phy` 的 1.1–3.5×（事件时钟 + MAC 状态机）。

### ③ 边界与不复现声明

- 本报告所有数字为上述机器/上述 HEAD 的单次或 3 次实测；`LS_WIRELESS_SEED` 固定默认值。
- 不含 Java 在线对拍（M5）；不含路由/OLSR/编码（M4）；密度档为合成场景，不是验收判定器。
- **VSL 下行前提（2026-12-27 复核修订，T-1100）**：`rx_delivered_obu_vsl=0` 来自未提交限速目标的探针；目标缺失时 RSU 不入队广播，零交付是前提不满足，不能据此推断「VSL 广播很难成功」。`energyDetectionThreshold_dBm=0.0`、行驶 Doppler 封顶与重叠干扰仍是源码事实，但**不是零交付的已证因果**；highM 路网实际 RSU `txPower=23 dBm`（`25 dBm` 只是缺省值）。显式目标与无目标对照见 ④；原始无目标结果保留在上表与 fixture 中。

### ④ 显式目标与无目标 VSL 下行对照（2026-12-27，T-1100）

输入 `runs/highM_decoded.xml`、`dt=0.1 s`、默认无线种子、`LS_WIRELESS_MODE=phy_mac`；同一进程分别不设目标与在首步前 `set_rsu_speed_limit(60.0)`，每 30 s 对照一次公开统计与诊断读面：

| 累计时长 | 目标 | 广播记账（入队拍） | `rx_delivered_obu_vsl`（累计交付） | 公开诊断 `latched` 车步 | `rx_sir_fail`（混合计数） |
|---:|---|---:|---:|---:|---:|
| 30 s | 无 | 0 | 0 | 0 | 11,807 |
| 30 s | 60 km/h | 30 | 33 | 434 | 12,737 |
| 100 s | 无 | 0 | 0 | 0 | 118,054 |
| 100 s | 60 km/h | 100 | 275 | 3,668 | 148,565 |
| 300 s | 无 | 0 | 0 | 0 | 415,759 |
| 300 s | 60 km/h | 300 | 850 | 11,735 | 504,782 |

- 读法：无目标 ⇒ 无广播、无交付、无 latch；显式目标才产生下行。`rx_delivered_obu_vsl` 是累计交付次数（同一广播可被多车接收），`latched` 车步是一辆在网车在一个交通步被采样一次，二者不能换算成独立车辆数、成功率或限速服从率。交付 ≠ 生效：高保真模式下区外收到只计交付、不写区内 latch；实际控制效果还需看共享车型上限、跟驰约束与车辆速度响应。没有接收机会时相关比率记「不适用」。
- 证据：`T-1100` 实现与测试见 `DEV_LOG.md` 批次 271；默认路径（无 `LS_*`）G1 逐字节不变由收尾 `gate.py --full` 的 `g1` 段判定。

## M4 范围评估与 OLSR 控制帧上界实测（2026-12-29 / T-1176 / ADR-42）

**目的**：回答「原版无线 M4 的 OLSR/路由/编码是否需要在 Rust 复刻」。源码核对结论见 [ADR-42](../../reference/adr.md#adr-42) 与 [`research/wireless-gap-2026-12-24.md`](../../research/wireless-gap-2026-12-24.md)：单播/转发/MAP/ASN.1 编码在运行期零调用方；只有 OLSR 控制帧（每节点 HELLO 2 s、TC 1 s 且需双向邻居，0 字节载荷 ⇒ 160 bit 广播 DATA 帧）会共享信道。

**上界原型**（临时改动，已还原、未入库）：在每个 OBU/RSU 激活时按 `now + 2k` 排 HELLO、按 `now + k` 排 TC，一律入队 160 bit 广播帧（真实 TC 受双向邻居门控 ⇒ 本原型是帧量上界）；其余 M3 模型、默认无线种子、highM 输入与 `wireless_probe` 不变。用 `LS_WIRELESS_MODE=phy_mac target\release\examples\wireless_probe.exe runs\highM_decoded.xml <seconds>` 测量。

| 时长 | attempts | enqueued（基线 → 上界） | 接收 RSU BSM（基线 → 上界） | accept_rate（基线 / 上界） | 相对变化 |
|---:|---:|---:|---:|---|---:|
| 30 s | 2336 | 2336 → 2761（+18.2%） | 302 → 296 | 0.129281 / 0.126712 | −1.99% |
| 300 s | 53409 | 53527 → 62197（+16.2%） | 7267 → 7305 | 0.136063 / 0.136775 | +0.52% |

- 300 s 其它统计：`tx_started` 53409→62079、`rx_busy` 251606→284245、`rx_sir_fail` 415759→488934、`nav_updates` 645074→751515、`defer_nav` 4936353→6052186、`defer_busy` 147830→175300。`enqueued` 含原型新增的 OLSR 帧。
- 读法：两时长接收变化符号相反、幅度 ≤2%（30 s 少 6 条 / 300 s 多 38 条），且新增帧改变同一 RNG 流上的退避/衰落抽样位置；无系统性损失证据。真实 TC 更少 ⇒ 实际影响更小。不把上界当成 Java 逐包对照，正式跨引擎对照属于 M5a（T-1177）。

**同机 300 s Rust 三模式基线**（默认无线种子；`phy_mac` 墙钟 6.97 s，30 s 0.165 s，本机单次）：

| 模式 | attempts | 接收 RSU BSM | accept_rate | 平均到达时延 |
|---|---:|---:|---:|---:|
| ideal | 53409 | 27977 | 0.523826 | 0 µs |
| phy | 53409 | 8562 | 0.160310 | 312.11 µs |
| phy_mac | 53409 | 7267 | 0.136063 | 4249.29 µs |

- T-998 的 Java base 300 s 3 次合并为 0.1301 / 4.19 ms，仅作量级参照（独立重复、RNG 不可播种）；不据此宣称等价，M5a 另行对拍。

**边界与不改声明**：以上为同机单次/固定种子实测；不改默认 `ideal`、`LS_*`、`Cargo.*`；`phy_mac` 输出与 fixture 不变（原型还原后 `gate --full` 的 G1 与既有 fixture 仍绿）。M5b/M5c（观测/奖励验证、性能基线）见 T-1178/T-1179。

## M5a 跨引擎对拍（T-1177，2026-12-29）

预注册与口径见 [`M5_PREREGISTRATION.md`](M5_PREREGISTRATION.md)。工具 `m5_compare.py`（复用 `variants`/`analysis`/`java_recorder`/`experiment`）；运行目录 `runs/wireless_m5/m5a/`（本机）。

- 参数：`runs/highM_decoded.xml`（SHA-256 `54387869123e…a74d2`）、`end_time=300 s`、`dt=0.1 s`、`bin_m=10`；Java `simapp-socket.jar` SHA-256 `5dbf6b7a5335…05d5d` 独立进程 3 次（端口 7000），Rust `wireless_probe`（SHA-256 `0593cdeffe9e…6aaccd`）以默认无线种子各跑 1 次；无 cache 截断（`truncated_any=0`）、`delay>0.1 s`=0。
- 有效性：Java 3 次 attempts 53,577 / 54,836 / 48,748，received 6,991 / 7,124 / 6,297（`match_mismatch` 513 / 588 / 553，即 7.3% / 8.3% / 8.8%，与 T-998 的 0.1 s 调度漂移口径一致，仅作诊断）。Java 合并 attempts 157,161、received 20,412、accept_rate **0.129880**、mean_delay **4111.7 µs**。Rust attempts 53,409（确定性）。

| 模式 | attempts | received | accept_rate | mean_delay_us |
|---|---:|---:|---:|---:|
| Java 合并（n=3 独立运行） | 157161 | 20412 | 0.129880 | 4111.7 |
| Rust ideal | 53409 | 27977 | 0.523826 | 0.0 |
| Rust phy | 53409 | 8562 | 0.160310 | 312.1 |
| Rust phy_mac | 53409 | 7267 | 0.136063 | 4249.3 |

分箱接受率（Java 合并 vs Rust 三模式；完整 42 箱在 `runs/wireless_m5/m5a/summary.json`，`comparisons_java_vs_rust`）：

| 距离(m) | Java | Rust ideal | Rust phy | Rust phy_mac | phy_mac − Java (pp) |
|---|---:|---:|---:|---:|---:|
| 0–10 | 0.8668 | 1.0000 | 1.0000 | 0.8597 | −0.70 |
| 10–20 | 0.8621 | 1.0000 | 0.9956 | 0.8549 | −0.72 |
| 20–30 | 0.8062 | 1.0000 | 0.9536 | 0.8285 | +2.23 |
| 30–40 | 0.7211 | 1.0000 | 0.8355 | 0.6978 | −2.34 |
| 40–50 | 0.5726 | 1.0000 | 0.6671 | 0.5620 | −1.05 |
| 50–60 | 0.3881 | 1.0000 | 0.4807 | 0.3953 | +0.72 |
| 60–70 | 0.2739 | 1.0000 | 0.3195 | 0.2752 | +0.13 |
| 70–80 | 0.1711 | 1.0000 | 0.1933 | 0.1604 | −1.07 |
| 80–90 | 0.0975 | 1.0000 | 0.1113 | 0.1030 | +0.55 |
| 90–100 | 0.0604 | 1.0000 | 0.0661 | 0.0429 | −1.76 |
| 100–110 | 0.0323 | 1.0000 | 0.0453 | 0.0373 | +0.49 |
| 150–160 | 0.0018 | 1.0000 | 0.0031 | 0.0008 | −0.10 |
| 200–210 | 0.0003 | 0.0000 | 0.0007 | 0.0000 | −0.03 |

- 读法（描述性）：`phy_mac` 在 0–120 m 逐箱与 Java 的接受率差在 −2.34/+2.23 pp 内（多数 ≤1 pp），合并接受率 0.1361 对 0.1299（相对 +4.8%），平均到达时延 4.25 ms 对 4.11 ms（相差 0.14 ms）；`phy` 无 MAC 竞争在 20–70 m 系统偏高 4.6–14.8 pp，`ideal` 恒 1.0。Java 三次运行间逐 run 接受率 6,991/53,577=0.1305、7,124/54,836=0.1299、6,297/48,748=0.1292，无跨臂轨迹固定能力。
- 边界：只比分布/分箱与合并量，不做逐包相等或通过阈值判定；不据此调参；`phy_mac` 的匹配不证明 OLSR/路由或逐包时序等价（见 ADR-42 残余近似）。

## M5c 性能基线（T-1179，2026-12-29）

预注册与口径见 [`M5_PREREGISTRATION.md`](M5_PREREGISTRATION.md)。工具 `m5_perf.py`：`wireless_probe` 每格全新进程，输入 `runs/highM_decoded.xml`（SHA-256 `54387869123e…a74d2`），`wireless_probe` SHA-256 `0593cdeffe9e…6aaccd`，默认无线种子；`wall_clock_s` 为 `time.perf_counter` 墙钟，`peak_memory_bytes` 为 0.05 s 轮询（`psutil` 进程峰值工作集/RSS，短进程只采到近似值）。运行目录 `runs/wireless_m5/perf/`（本机）。测量期间同机有 M5a/M5b 的其余实验任务并发，墙钟含负载影响，**单次采样不作硬性能承诺**。

| 模式 | 时长(s) | 墙钟(s) | 峰值内存(MB) | attempts | accepted | accept_rate | mean_delay(µs) |
|---|---:|---:|---:|---:|---:|---:|---:|
| ideal | 30 | 0.069 | 3.18 | 2336 | 1148 | 0.491438 | 0.0 |
| ideal | 300 | 0.256 | 9.95 | 53409 | 27977 | 0.523826 | 0.0 |
| ideal | 600 | 0.711 | 14.74 | 110453 | 57953 | 0.524685 | 0.0 |
| ideal | 3600 | 12.002 | 34.48 | 1614682 | 903627 | 0.559632 | 0.0 |
| phy | 30 | 0.055 | 2.58 | 2336 | 324 | 0.138699 | 312.1 |
| phy | 300 | 0.257 | 8.60 | 53409 | 8562 | 0.160310 | 312.1 |
| phy | 600 | 0.458 | 11.45 | 110453 | 17858 | 0.161680 | 312.1 |
| phy | 3600 | 11.608 | 35.16 | 1614682 | 320457 | 0.198464 | 312.1 |
| phy_mac | 30 | 0.307 | 6.14 | 2336 | 302 | 0.129281 | 2835.9 |
| phy_mac | 300 | 12.262 | 8.73 | 53409 | 7267 | 0.136063 | 4249.3 |
| phy_mac | 600 | 25.931 | 11.60 | 110453 | 15270 | 0.138249 | 4242.8 |
| phy_mac | 3600 | **1256.952** | 62.98 | 1614682 | 247190 | 0.153089 | 8408.2 |

- `phy_mac` 3600 s `# stats`：`enqueued=1617151 dropped_retry_exhausted=0 tx_started=1614682 rx_busy=26224322 rx_below_sensitivity=16640273 rx_sir_fail=32263439 rx_delivered_rsu_bsm=247190 rx_delivered_obu_vsl=0 nav_updates=56964723 defer_nav=578610307 defer_busy=8992970`（`runs/wireless_m5/perf/summary.json`）。
- 读法：33 倍时长（600→3600 s）使 `attempts` 增 14.6 倍（平均在网车从 ~18 增至 ~45），`phy_mac` 墙钟从 25.9 s 增至 1257.0 s（约 48 倍），远高于 `ideal`/`phy` 的 ~12 s；事件/帧计算随节点数增长。`phy_mac` 接受率随时长从 0.138 到 0.153、时延到 8.4 ms 是密度变化下的输出变化，不是调参结论。
- **优化边界（按预注册）**：`phy_mac` 3600 s 单次墙钟 1257 s > 600 s ⇒ 记为全回合训练/评价的高成本模式；本批不改仿真语义、不做优化，另立优化票 T-1180（若后续需要全回合 `phy_mac` 训练/评价）。M5b 已运行的整回合 `phy_mac` 单元只作观测/奖励验证，不作为训练吞吐建议。

## M5b 观测/策略/奖励影响（T-1178，2026-12-29）

预注册见 [`M5_PREREGISTRATION.md`](M5_PREREGISTRATION.md)。工具 `m5_policy.py` 调用 `benchmarks/vsl/policy_runner.py --wireless-mode`（本轮新增该可选参数，默认 `None` 保持旧行为）；每单元独立服务进程与目录、端口 7310/7320 起递增。运行目录 `runs/wireless_m5/m5b_fixed/` 与 `runs/wireless_m5/m5b_feedback/`（本机）。

- 参数：canonical `networks/highM.xml`（SHA-256 `a71a9ab5114a…24bd`）；`ls_seed=7`、`ls_demand_seed=7`、`client_seed=42`；`liikesim-rs.exe` SHA-256 `454eaefdfa6a…d765`；formal timing（dt 0.1 s、预热 180 s、控制窗 30 s、end 3600 s、114 窗）；每模式独立服务进程，`config.json` 的 `wireless_mode` 与请求一致；全部 6 单元 `complete`、114 窗、`clip_fraction=0`。
- 指标口径：`missing_fraction` = 6 个 nullable 观测字段（`vslDensityVehPerKmLane`/`vslMeanSpeedMs`/`rampDensityVehPerKmLane`/`mergeDensityVehPerKmLane`/`mergeMeanSpeedMs`/`downstreamMeanSpeedMs`）窗口缺失数 ÷ (114×6)；与训练程序 `main.py` 同式。本批所有缺失均集中在 `downstreamMeanSpeedMs`。

### fixed 策略（恒 108 km/h；114 窗 action 全为 5）

| 模式 | receivedBsm 合计 | 缺失窗口（字段） | missing_fraction | reward_sum | 下游出口 | 停车事件 |
|---|---:|---|---:|---:|---:|---:|
| ideal | 887,674 | 0 | 0.000000 | −658.488 | 2903 | 359 |
| phy | 318,705 | 4（downstreamMeanSpeedMs） | 0.005848 | −658.488 | 2903 | 359 |
| phy_mac | 245,916 | 13（downstreamMeanSpeedMs） | 0.019006 | −658.488 | 2903 | 359 |

- 各模式 action 与 `speed_limit_kmh` 逐窗完全相同（0 分歧）；轨迹/出口/停车/奖励也完全相同。上行 BSM 观测确实改变（`receivedBsmCount` 每窗平均差 phy 4991、phy_mac 5629；`mergeMeanSpeedMs` 平均绝对差 0.314 / 0.233 m/s），但固定策略不读观测，且恒 108 km/h 限速不产生控制约束，故闭环结束状态无差。这与「观测变化不自动等于奖励变化」的预注册边界一致。

### feedback 策略（默认 14/17 m/s 滞回；114 窗 action 0/1/2/3/4/5 = 82/1/1/1/1/28，对应 60/70/80/90/100/108 km/h）

| 模式 | receivedBsm 合计 | 缺失窗口（字段） | missing_fraction | reward_sum | Δreward vs ideal | 下游出口（Δ） | 停车事件（Δ） |
|---|---:|---|---:|---:|---:|---:|---:|
| ideal | 1,007,635 | 0 | 0.000000 | −1228.058 | — | 2776 | 655 |
| phy | 354,148 | 3（downstreamMeanSpeedMs） | 0.004386 | −1081.251 | +146.808 | 2809（+33） | 579（−76） |
| phy_mac | 265,262 | 15（downstreamMeanSpeedMs） | 0.021930 | −1029.755 | +198.303 | 2834（+58） | 562（−93） |

- 三种模式的 `action` 与 `speed_limit_kmh` 逐窗也完全相同（`action_diff_windows=0`、`speed_limit_diff_windows=0`）。因此本回合的奖励/交通差异**不是策略动作分歧造成的**：在上行动作序列一致时，唯一随无线模式改变的交通输入是 RSU 下行 VSL 广播的送达/生效时机（`ideal` 按圆内直接生效，`phy`/`phy_mac` 经传播/灵敏度/SIR 与 MAC 竞争，`OBUAppLayer` 的 apply/clear 时机不同），它改变受控车辆的实际限速，进而改变轨迹与奖励。上行观测差（`mergeMeanSpeedMs` 平均绝对差 0.723 / 0.967 m/s；`receivedBsmCount` 每窗平均差 5732 / 6512）未触发不同的反馈档位切换。
- 边界：单场景/单种子（7/7）整回合描述；`reward_sum` 差只说明本设定下闭环差异，不归因于某一无线子机制（本批无开环/同动作进一步拆解），不据此调参、不宣称策略收益；`phy_mac` 整回合成本极高（M5c），不是训练吞吐推荐模式。

## T-1180 `phy_mac` 全回合性能优化复测（2026-12-29）

- 范围：只优化 `phy_mac` 热路径，不改变传播/信道/MAC/协议语义、确定性种子输出、默认 `ideal` 路径与 G1；未改 `Cargo.toml`/`Cargo.lock`。
- 主要改动（`src/sim/wireless.rs`、`src/sim/wireless_mac*.rs`）：
  1. `ShadowingCache` 节点名内化为整数 id + 固定 FNV 哈希（消除每次传播/噪声计算的字符串键分配）；
  2. `compute_noise_power`/`on_rx_end`/`update_all_nav`/`perform_send_frame` 拆分借用并直接遍历活跃传输/有序节点表，避免逐事件克隆 `Vec`、重复 `nodes` 查表与重复构造 `Arc`/`String`；
  3. `MacNode` 节点表改 FNV 哈希 + 有序 id 向量（广播/NAV 迭代顺序不变），事件 `node_id` 改 `Arc<str>`，`MacFrame.payload` 改 `Option<Arc<AppContent>>`；
  4. 事件队列 `BTreeMap<(time, order)>` 改 `BinaryHeap`（同 `(time, order)` 总序），活跃传输维护 `active_min_end` 跳过无到期清理扫描；
  5. 热路径小函数内联（gamma/gaussian/path_loss/doppler）、`PL(d0)` 常量缓存、节点同步时缓存 `noise_floor_mw`、载波侦听合并节点查表与 NAV 读取。
- 复测（`m5_perf.py`，`runs/wireless_m5/perf_opt/summary.json`；优化前后同一输入/默认种子）：

| 模式 | 时长(s) | 优化前墙钟(s) | 优化后墙钟(s) | 加速比 | 优化后峰值(MB) | 指标一致性 |
|---|---:|---:|---:|---:|---:|---|
| phy_mac | 30 | 0.307 | 0.104 | 2.94× | 5.6 | 全部相同 |
| phy_mac | 300 | 12.262 | 3.179 | 3.86× | 8.5 | 全部相同 |
| phy_mac | 600 | 25.931 | 6.856 | 3.78× | 11.3 | 全部相同 |
| phy_mac | 3600 | 1256.952 | **343.210** | 3.66× | 55.5 | 全部相同 |
| ideal | 3600 | 12.002 | 10.289 | 1.17× | 34.5 | 全部相同 |
| phy | 3600 | 11.608 | 9.641 | 1.20× | 34.9 | 全部相同 |

- 口径与限制：基线与优化后 12 格全部 `attempts/accepted/accept_rate/mean_delay/stats/bins` 完全一致；另在 30/300 s 比对 `wireless_probe` 标准输出逐行相同；300 s 同机 CPU 时间基线 `probe_head.exe` 三次 8.922/8.922/9.109 s、优化后约 3.07 s（≈2.9×）。优化前 M5c 墙钟有 M5b 并发负载（见上节），优化后 `perf_opt` 运行期间无并行构建，墙钟仅作同机量级对照、不作硬承诺。
- 边界复评：`phy_mac` 3600 s 343.210 s 已低于预注册 600 s 边界，但仍约为 `ideal`（10.3 s）的 33 倍、`phy`（9.6 s）的 36 倍，继续定位为高成本研究模式；T-1180 目标（评估并降低全回合成本）已完成。无进一步优化承诺；如后续需要训练吞吐，应另立票并以行为/确定性护栏验收。

