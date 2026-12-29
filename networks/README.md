# networks —— canonical 主路网

本目录只保存四份 canonical 主路网原文件（base64 包装的原始 `.xml`）与本索引；**不搬动、不替代既有 fixture**：`tools/golden/model_validation/`、`tools/golden/m4_datacapture/`、`src/network_edit/testdata/` 下的文件保持原路径与字节，现有测试和工具仍按原路径读取。

| 名称 | 文件 | 大小 | SHA256（文件字节） | 解码 XML SHA256 | 拓扑 | 来源/用途 |
|---|---|---|---|---|---|---|
| highM | `highM.xml` | 20864 B | `A71A9AB5114AA5A19154411CE92EA9366AFC242AE0903E581541E9E864FB24BD` | `54387869123E180B8E9EDB0B622B70991836505F0E701724F48CC778536A74D2` | 5 路段/11 车道/2 节点/4 信号/0 采集点/6 需求输入/1 RSU | 外部训练程序 `roadNet/ramp_merge_2_zadao_highM.xml` 原字节副本；G1/默认基准与 highM 场景源 |
| ramp_merging | `ramp_merging_into_the_road_network.xml` | 15732 B | `0FD3859A0BBDABD83477A4BA82B8CBBCBC98CAF4292B0D517BDB1BE652474BFF` | `c797a8832b0d7359343ca0eb07ae20c95270f814857ce1903989a3575b248c87` | 4 路段/11 车道/2 节点/4 信号/0 采集点/2 需求输入/1 RSU | 用户提供原文件；`model_validation` 场景 `ramp_merging`（fixture 副本在 `tools/golden/model_validation/`） |
| multi_entry_exit_highway | `multi_entry_exit_highway.xml` | 18792 B | `4b9714852fa889363a7ce08138445f96ee9a568f20ebb83cb4db4ed2446d48c7` | `308cc1ba78720e04f8d9e13b038d4269452f398368e794474d85391b232cddff` | 6 路段/12 车道/3 节点/6 信号/0 采集点/2 需求输入/1 RSU | 合成 canonical 样本（0.7.0 第一类多入口多出口高速）：road1 主线 + road5 入口匝道合流到 road2（lane3 加速车道），经 road3 分流到 road4 主线出口与 road6 出口匝道；静态路径 road1 70/30、road5 30/70 分配目的地；由 `tools/multi_io_validation.py --write-network` 生成 |
| consecutive_merge_diverge_highway | `consecutive_merge_diverge_highway.xml` | 28192 B | `d195c08d323af06773f8eb29253e7dbf15a4e3aeb74f0a46354b521430fbfa9c` | `4b4d42f4cae8a6fdb453cce314312346b6b7a2afd61cba81006dea76f51f56ce` | 9 路段/18 车道/4 节点/8 信号/0 采集点/3 需求输入/1 RSU | 合成 canonical 样本（0.7.0 第二类连续合流与分流）：road7、road8 两个入口匝道依次在 node1/node2 并入主线（road2 lane3、road3 lane4 加速车道），road9、road10 两个出口匝道依次在 node3/node4 分出；静态路径 road1 50/25/25、road7 30/35/35、road8 40/30/30 分配出口 6/9/10；由 `tools/consecutive_merge_diverge_validation.py --write-network` 生成 |

- 四文件都是 base64 包装的原始格式，`src/network.rs` / `network_doc` 自动识别；`highM.xml` 解码后与本机 `runs/highM_decoded.xml`（15646 B）字节相同。
- 验证：highM 的 7 项验收带与 G1 以 `PROJECT_REFERENCE.md` §2.2–§2.3 为准；`ramp_merging` 的 120 s 可复现记录见 `benchmarks/model_validation/REPORT.md`（无 7 项带，不声称准确度）；其跨引擎验证的[方案与预注册](../benchmarks/model_validation/RAMP_CROSS_ENGINE_PLAN.md)已冻结（ADR-35，v4 正式报告见 `benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V4.md`）。`multi_entry_exit_highway` 的加载/守恒/特有行为/控制响应/跨引擎核对见 `benchmarks/model_validation/MULTI_IO_REPORT.md`（合成样本、无 7 项带，不声称数值等价）。`consecutive_merge_diverge_highway` 的对应核对见 `benchmarks/model_validation/CONSECUTIVE_MERGE_DIVERGE_REPORT.md`（合成样本、无 7 项带，不声称数值等价）。
- 同族 highM 变体与其它测试路网仍留在既有 fixture 目录；本目录只保留上述四份 canonical 主路网与索引，不扩展、不搬移。
