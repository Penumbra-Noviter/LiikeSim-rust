# networks —— canonical 主路网

本目录保存七份 canonical 主路网、两份信号交叉口需求变体和本索引。路网文件均为 base64 包装的 `.xml`。**不搬动、不替代既有 fixture**：`tools/golden/model_validation/`、`tools/golden/m4_datacapture/`、`src/network_edit/testdata/` 下的文件保持原路径与字节，现有测试和工具仍按原路径读取。

| 名称 | 文件 | 大小 | SHA256（文件字节） | 解码 XML SHA256 | 拓扑 | 来源/用途 |
|---|---|---|---|---|---|---|
| highM | `highM.xml` | 20864 B | `A71A9AB5114AA5A19154411CE92EA9366AFC242AE0903E581541E9E864FB24BD` | `54387869123E180B8E9EDB0B622B70991836505F0E701724F48CC778536A74D2` | 5 路段/11 车道/2 节点/4 信号/0 采集点/6 需求输入/1 RSU | 外部训练程序 `roadNet/ramp_merge_2_zadao_highM.xml` 原字节副本；G1/默认基准与 highM 场景源 |
| ramp_merging | `ramp_merging_into_the_road_network.xml` | 15732 B | `0FD3859A0BBDABD83477A4BA82B8CBBCBC98CAF4292B0D517BDB1BE652474BFF` | `c797a8832b0d7359343ca0eb07ae20c95270f814857ce1903989a3575b248c87` | 4 路段/11 车道/2 节点/4 信号/0 采集点/2 需求输入/1 RSU | 用户提供原文件；`model_validation` 场景 `ramp_merging`（fixture 副本在 `tools/golden/model_validation/`） |
| multi_entry_exit_highway | `multi_entry_exit_highway.xml` | 18792 B | `4b9714852fa889363a7ce08138445f96ee9a568f20ebb83cb4db4ed2446d48c7` | `308cc1ba78720e04f8d9e13b038d4269452f398368e794474d85391b232cddff` | 6 路段/12 车道/3 节点/6 信号/0 采集点/2 需求输入/1 RSU | 合成 canonical 样本（0.7.0 第一类多入口多出口高速）：road1 主线 + road5 入口匝道合流到 road2（lane3 加速车道），经 road3 分流到 road4 主线出口与 road6 出口匝道；静态路径 road1 70/30、road5 30/70 分配目的地；由 `tools/multi_io_validation.py --write-network` 生成 |
| consecutive_merge_diverge_highway | `consecutive_merge_diverge_highway.xml` | 28192 B | `d195c08d323af06773f8eb29253e7dbf15a4e3aeb74f0a46354b521430fbfa9c` | `4b4d42f4cae8a6fdb453cce314312346b6b7a2afd61cba81006dea76f51f56ce` | 9 路段/18 车道/4 节点/8 信号/0 采集点/3 需求输入/1 RSU | 合成 canonical 样本（0.7.0 第二类连续合流与分流）：road7、road8 两个入口匝道依次在 node1/node2 并入主线（road2 lane3、road3 lane4 加速车道），road9、road10 两个出口匝道依次在 node3/node4 分出；静态路径 road1 50/25/25、road7 30/35/35、road8 40/30/30 分配出口 6/9/10；由 `tools/consecutive_merge_diverge_validation.py --write-network` 生成 |
| bottleneck_lane_highway | `bottleneck_lane_highway.xml` | 10684 B | `a55f9ddbe6ec6ecb96142b6715c4683d74b1ca469fc20fea3635e2586ac70d3a` | `7a5d86e90eb095847a4c03e6b1e580bc3b30f81b6d3e40c05aace9ca8a79be56` | 3 路段/7 车道/2 节点/4 信号/0 采集点/1 需求输入/1 RSU | 合成 canonical 样本（0.7.0 第三类瓶颈车道缩减与临时封闭）：上游 road1（3 车道）在 node1 缩减为瓶颈 road2（2 车道；lane3 经渐变连接器并入 lane2），下游 road3（2 车道）为唯一出口；单入口 road1、单出口 road3、单静态路径 road1→road3 100%；验证臂 t=60 s `setLaneOpen` 关闭 road2 lane1、t=150 s 重开；由 `tools/bottleneck_lane_validation.py --write-network` 生成 |
| signalized_intersection | `signalized_intersection.xml` | 9284 B | `6c24daca337709bb2e90ef2eec6b2bce859cc43050ef675846e7f640b48039e3` | `13f80e23d2f92166778cac83b78e0a07b676add6315eda7edecab4ad54140895` | 4 路段/4 车道/1 节点/2 信号/0 采集点/2 需求输入/1 RSU | 合成 canonical 样本（0.7.0 第四类单个信号交叉口）：东西向 road1→node1→road2 与南北向 road3→node1→road4 两条冲突直行连接器（linkIndex 1/2），节点 `tl="1"` `type="signal"`，相位 1 `GR`（东西绿/南北红）与相位 2 `RG`（东西红/南北绿）各 20 s；双入口 road1/road3、双出口 road2/road4、静态路径各 100%；验证臂 t=60 s `setPhaseState(1, 1, "RR")`、t=150 s 恢复 `GR`；由 `tools/signal_intersection_validation.py --write-network` 生成 |
| signal_corridor | `signal_corridor.xml` | 15228 B | `f3311b64ded9afbfea3a05711dd74e3ca9dafd0c9a19f34ef826aa2b9ead0f72` | `8e4872e173012145ee5446270fa2be0d9ba46d4a468095616fb6280ce8cea7a5` | 7 路段/7 车道/2 节点/4 信号/0 采集点/3 需求输入/1 RSU | [多交叉口协调控制](../benchmarks/model_validation/SIGNAL_CORRIDOR_REPORT.md)（0.7.0 第五类）。干线 1→2→3 和支路 4→5、6→7。两路口各两相位，周期 40 s。由 `tools/signal_corridor_validation.py --write-network` 生成，10 s 偏移对照网仅在运行时生成 |

- 七份文件都是 base64 包装的原始格式，`src/network.rs` / `network_doc` 自动识别；`highM.xml` 解码后与本机 `runs/highM_decoded.xml`（15646 B）字节相同。
- 验证：highM 的 7 项验收带与 G1 以 `PROJECT_REFERENCE.md` §2.2–§2.3 为准；`ramp_merging` 的 120 s 可复现记录见 `benchmarks/model_validation/REPORT.md`（无 7 项带，不声称准确度）；其跨引擎验证的[方案与预注册](../benchmarks/model_validation/RAMP_CROSS_ENGINE_PLAN.md)已冻结（ADR-35，v4 正式报告见 `benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V4.md`）。`multi_entry_exit_highway` 的加载/守恒/特有行为/控制响应/跨引擎核对见 `benchmarks/model_validation/MULTI_IO_REPORT.md`（合成样本、无 7 项带，不声称数值等价）。`consecutive_merge_diverge_highway` 的对应核对见 `benchmarks/model_validation/CONSECUTIVE_MERGE_DIVERGE_REPORT.md`（合成样本、无 7 项带，不声称数值等价）。`bottleneck_lane_highway` 的对应核对见 `benchmarks/model_validation/BOTTLENECK_LANE_REPORT.md`（合成样本、无 7 项带，不声称数值等价）。`signalized_intersection` 的对应核对见 `benchmarks/model_validation/SIGNAL_INTERSECTION_REPORT.md`（合成样本、无 7 项带，不声称数值等价）。
- 同族 highM 变体与其它测试路网仍留在既有 fixture 目录。

## 训练口径 profile 与结构约束

`benchmarks/vsl/sweep.py` 用每张路网一份口径 profile 把训练程序的观测参数显式化。profile 放在 `benchmarks/vsl/networks/<id>.json`，schema 与校验在 `benchmarks/vsl/plan_contract.py` 的 `load_network_profile`；计划用 `"network": "benchmarks/vsl/networks/<id>.json"` 引用，`net_path` 由 profile 注入。profile 绑定路网的 `bytes` 与 `sha256_file`，改路网必须同步 profile，否则装载即拒。

**训练程序只接受五段结构**（`common/arguments.py` 的区域校验）：主线入口、匝道入口、含加速车道的合流前主路、合流后道路、下游出口。四组观测道路必须互不重叠，且 `ramp_extension_edge ∈ edges`、`ramp_extension_lane ∉ mainline_lanes`、`ramp_edge ≠ downstream_edge`。不满足的路网在训练程序的 argparse 阶段直接退出，进不了 `sweep`。

| 路网 | 能否进训练驱动 | 说明 |
|---|---|---|
| `highM` | 能，默认路径 | 五段齐全，不需要 profile |
| `multi_entry_exit_highway` | 能 | `multi_entry_exit.json`：edges=1,2、target=3、ramp=5、downstream=4 |
| `consecutive_merge_diverge_highway` | 能 | `consecutive_merge_diverge.json`：只映射第一匝道 7 与出口 6；第二匝道 8、侧出口 9/10 只参与仿真，不进观测 |
| `ramp_merging_into_the_road_network` | 不能 | 只有 4 段，主线 1 与合流段 2 是同一条，映射不出互斥的 edges/target/ramp/downstream |
| `bottleneck_lane_highway` | 不能 | 3 段，没有匝道与合流段 |
| `signalized_intersection` / `signal_corridor` | 不能 | 信号交叉口拓扑，没有匝道与合流段 |

单匝道/单出口的 profile 只能观测一组区域；路网上其余入口与出口仍参与仿真与守恒，但不出现在训练奖励与观测里。

## 单信号交叉口需求变体

两份变体沿用 `signalized_intersection.xml` 的拓扑与信号配置，仅调整 road1 / road3 在 0–200 s 的输入量。文件及解码 XML 的指纹见各自预注册。

| 文件 | 输入量 | 预注册 |
|---|---|---|
| `signalized_intersection_high_demand.xml` | 45 / 45 | [v3](../benchmarks/model_validation/synthetic/v3/profiles/signalized_intersection.json) |
| `signalized_intersection_asymmetric.xml` | 60 / 30 | [v4](../benchmarks/model_validation/synthetic/v4/profiles/signalized_intersection.json) |
