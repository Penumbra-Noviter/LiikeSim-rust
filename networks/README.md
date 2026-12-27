# networks —— canonical 主路网

本目录只保存两份 canonical 主路网原文件（base64 包装的原始 `.xml`）与本索引；**不搬动、不替代既有 fixture**：`tools/golden/model_validation/`、`tools/golden/m4_datacapture/`、`src/network_edit/testdata/` 下的文件保持原路径与字节，现有测试和工具仍按原路径读取。

| 名称 | 文件 | 大小 | SHA256（文件字节） | 解码 XML SHA256 | 拓扑 | 来源/用途 |
|---|---|---|---|---|---|---|
| highM | `highM.xml` | 20864 B | `A71A9AB5114AA5A19154411CE92EA9366AFC242AE0903E581541E9E864FB24BD` | `54387869123E180B8E9EDB0B622B70991836505F0E701724F48CC778536A74D2` | 5 路段/11 车道/2 节点/4 信号/0 采集点/6 需求输入/1 RSU | 外部训练程序 `roadNet/ramp_merge_2_zadao_highM.xml` 原字节副本；G1/默认基准与 highM 场景源 |
| ramp_merging | `ramp_merging_into_the_road_network.xml` | 15732 B | `0FD3859A0BBDABD83477A4BA82B8CBBCBC98CAF4292B0D517BDB1BE652474BFF` | `c797a8832b0d7359343ca0eb07ae20c95270f814857ce1903989a3575b248c87` | 4 路段/11 车道/2 节点/4 信号/0 采集点/2 需求输入/1 RSU | 用户提供原文件；`model_validation` 场景 `ramp_merging`（fixture 副本在 `tools/golden/model_validation/`） |

- 两文件都是 base64 包装的原始格式，`src/network.rs` / `network_doc` 自动识别；`highM.xml` 解码后与本机 `runs/highM_decoded.xml`（15646 B）字节相同。
- 验证：highM 的 7 项验收带与 G1 以 `PROJECT_REFERENCE.md` §2.2–§2.3 为准；`ramp_merging` 的 120 s 可复现记录见 `benchmarks/model_validation/REPORT.md`（无 7 项带，不声称准确度）；其跨引擎验证的[方案与预注册](../benchmarks/model_validation/RAMP_CROSS_ENGINE_PLAN.md)已冻结（ADR-35，尚未运行正式矩阵）。
- 同族 highM 变体与其它测试路网仍留在既有 fixture 目录；本目录只保留上述两份 canonical 主路网与索引，不扩展、不搬移。
