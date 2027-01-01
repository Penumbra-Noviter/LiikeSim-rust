# networks —— canonical 主路网

本目录保存十四份路网文件（七份 canonical 主路网、五份原版 jar 示例网 `orig_*`、两份信号交叉口需求变体）和本索引。路网文件均为 base64 包装的 `.xml`。**不搬动、不替代既有 fixture**：`tools/golden/model_validation/`、`tools/golden/m4_datacapture/`、`src/network_edit/testdata/` 下的文件保持原路径与字节，现有测试和工具仍按原路径读取。

| 名称 | 文件 | 大小 | SHA256（文件字节） | 解码 XML SHA256 | 拓扑 | 来源/用途 |
|---|---|---|---|---|---|---|
| highM | `highM.xml` | 20864 B | `A71A9AB5114AA5A19154411CE92EA9366AFC242AE0903E581541E9E864FB24BD` | `54387869123E180B8E9EDB0B622B70991836505F0E701724F48CC778536A74D2` | 5 路段/11 车道/2 节点/4 信号/0 采集点/6 需求输入/1 RSU | 外部训练程序 `roadNet/ramp_merge_2_zadao_highM.xml` 原字节副本；G1/默认基准与 highM 场景源 |
| ramp_merging | `ramp_merging_into_the_road_network.xml` | 15732 B | `0FD3859A0BBDABD83477A4BA82B8CBBCBC98CAF4292B0D517BDB1BE652474BFF` | `c797a8832b0d7359343ca0eb07ae20c95270f814857ce1903989a3575b248c87` | 4 路段/11 车道/2 节点/4 信号/0 采集点/2 需求输入/1 RSU | 用户提供原文件；`model_validation` 场景 `ramp_merging`（fixture 副本在 `tools/golden/model_validation/`） |
| multi_entry_exit_highway | `multi_entry_exit_highway.xml` | 18792 B | `4b9714852fa889363a7ce08138445f96ee9a568f20ebb83cb4db4ed2446d48c7` | `308cc1ba78720e04f8d9e13b038d4269452f398368e794474d85391b232cddff` | 6 路段/12 车道/3 节点/6 信号/0 采集点/2 需求输入/1 RSU | 合成 canonical 样本（0.7.0 第一类多入口多出口高速）：road1 主线 + road5 入口匝道合流到 road2（lane3 加速车道），经 road3 分流到 road4 主线出口与 road6 出口匝道；静态路径 road1 70/30、road5 30/70 分配目的地；由 `tools/multi_io_validation.py --write-network` 生成 |
| consecutive_merge_diverge_highway | `consecutive_merge_diverge_highway.xml` | 28192 B | `d195c08d323af06773f8eb29253e7dbf15a4e3aeb74f0a46354b521430fbfa9c` | `4b4d42f4cae8a6fdb453cce314312346b6b7a2afd61cba81006dea76f51f56ce` | 9 路段/18 车道/4 节点/8 信号/0 采集点/3 需求输入/1 RSU | 合成 canonical 样本（0.7.0 第二类连续合流与分流）：road7、road8 两个入口匝道依次在 node1/node2 并入主线（road2 lane3、road3 lane4 加速车道），road9、road10 两个出口匝道依次在 node3/node4 分出；静态路径 road1 50/25/25、road7 30/35/35、road8 40/30/30 分配出口 6/9/10；由 `tools/consecutive_merge_diverge_validation.py --write-network` 生成 |
| bottleneck_lane_highway | `bottleneck_lane_highway.xml` | 10684 B | `a55f9ddbe6ec6ecb96142b6715c4683d74b1ca469fc20fea3635e2586ac70d3a` | `7a5d86e90eb095847a4c03e6b1e580bc3b30f81b6d3e40c05aace9ca8a79be56` | 3 路段/7 车道/2 节点/4 信号/0 采集点/1 需求输入/1 RSU | 合成 canonical 样本（0.7.0 第三类瓶颈车道缩减与临时封闭）：上游 road1（3 车道）在 node1 缩减为瓶颈 road2（2 车道；lane3 经渐变连接器并入 lane2），下游 road3（2 车道）为唯一出口；单入口 road1、单出口 road3、单静态路径 road1→road3 100%；验证臂 t=60 s `setLaneOpen` 关闭 road2 lane1、t=150 s 重开；由 `tools/bottleneck_lane_validation.py --write-network` 生成 |
| signalized_intersection | `signalized_intersection.xml` | 9284 B | `6c24daca337709bb2e90ef2eec6b2bce859cc43050ef675846e7f640b48039e3` | `13f80e23d2f92166778cac83b78e0a07b676add6315eda7edecab4ad54140895` | 4 路段/4 车道/1 节点/2 信号/0 采集点/2 需求输入/1 RSU | 合成 canonical 样本（0.7.0 第四类单个信号交叉口）：东西向 road1→node1→road2 与南北向 road3→node1→road4 两条冲突直行连接器（linkIndex 1/2），节点 `tl="1"` `type="signal"`，相位 1 `GR`（东西绿/南北红）与相位 2 `RG`（东西红/南北绿）各 20 s；双入口 road1/road3、双出口 road2/road4、静态路径各 100%；验证臂 t=60 s `setPhaseState(1, 1, "RR")`、t=150 s 恢复 `GR`；由 `tools/signal_intersection_validation.py --write-network` 生成 |
| signal_corridor | `signal_corridor.xml` | 15228 B | `f3311b64ded9afbfea3a05711dd74e3ca9dafd0c9a19f34ef826aa2b9ead0f72` | `8e4872e173012145ee5446270fa2be0d9ba46d4a468095616fb6280ce8cea7a5` | 7 路段/7 车道/2 节点/4 信号/0 采集点/3 需求输入/1 RSU | [多交叉口协调控制](../benchmarks/model_validation/SIGNAL_CORRIDOR_REPORT.md)（0.7.0 第五类）。干线 1→2→3 和支路 4→5、6→7。两路口各两相位，周期 40 s。由 `tools/signal_corridor_validation.py --write-network` 生成，10 s 偏移对照网仅在运行时生成 |
| orig_two_lane_cross | `orig_two_lane_cross.xml` | 21100 B | `abd601a88270ba029545970ba7b62598a505352a087b7773792ad00a72fd81e8` | `9f0e756551433298bba3768cded6c60fc77e0439963675c3b46b92353fae184b` | 8 路段/16 车道/1 节点/8 信号/0 采集点/4 需求输入/0 RSU | 原版示例「标准两车道十字路口」（jar `xml/typic2leansnode.xml`）；旧格式 geom 经 `tools/import_orig_examples.py` 转换 |
| orig_three_lane_cross | `orig_three_lane_cross.xml` | 24008 B | `abe8ea27147d7c4730148f54e75bc14a6027b886f7b6621c8aab73205de3d854` | `cfe67bed24242f8ac188fdb600896b2ddf89a1516022cb02d7f19ef11111e14c` | 8 路段/24 车道/1 节点/8 信号/0 采集点/4 需求输入/0 RSU | 原版示例「标准三车道十字路口」（jar `xml/typic3leansnode.xml`）；同上转换 |
| orig_three_lane_t | `orig_three_lane_t.xml` | 17484 B | `8d8f762c23078e2aa8ef8ff5a370772c8449f79d169921e4ab542df3fe51d758` | `a3d2d3f04d8651e44f888436657731cb06259623162445de80dd357bd334320d` | 6 路段/18 车道/1 节点/6 信号/0 采集点/3 需求输入/0 RSU | 原版示例「标准三车道 T 型路口」（jar `xml/typic3Tnode.xml`）；同上转换 |
| orig_trunk_demo_a | `orig_trunk_demo_a.xml` | 47424 B | `db7ea1d222f2bbe84d516d3b456e6bdb1d442c8655ed8d87d4200c4333822aca` | `23c6210ba77ae0b8229f102fd24e5d174f06fd679abac12ba9a757901ec22706` | 16 路段/48 车道/2 节点/8 信号/0 采集点/6 需求输入/0 RSU | 原版示例「示例干线一」（jar `xml/trunkdemo.xml`，含 1 段干线协调 `trunkLine`）；同上转换 |
| orig_trunk_demo_b | `orig_trunk_demo_b.xml` | 41804 B | `3b66178780f2c07ef0c57c4f1862d017d1204a35e58632d08adf6d83e7d6ad3d` | `82dd45c4b1d9e14fce390294d488b3bbe1027fe628e974ff570d06db94f31c70` | 12 路段/36 车道/2 节点/10 信号/0 采集点/5 需求输入/0 RSU | 原版示例「示例干线二」（jar `xml/trunk-demo-1.xml`，含 1 段干线协调）；原版本就是新格式，仅重包装 |

- 十四份文件都是 base64 包装的原始格式，`src/network.rs` / `network_doc` 自动识别；`highM.xml` 解码后与本机 `runs/highM_decoded.xml`（15646 B）字节相同。
- 验证：highM 的 7 项验收带与 G1 以 `PROJECT_REFERENCE.md` §2.2–§2.3 为准；`ramp_merging` 的 120 s 可复现记录见 `benchmarks/model_validation/REPORT.md`（无 7 项带，不声称准确度）；其跨引擎验证的[方案与预注册](../benchmarks/model_validation/RAMP_CROSS_ENGINE_PLAN.md)已冻结（ADR-35，v4 正式报告见 `benchmarks/model_validation/RAMP_CROSS_ENGINE_REPORT_V4.md`）。`multi_entry_exit_highway` 的加载/守恒/特有行为/控制响应/跨引擎核对见 `benchmarks/model_validation/MULTI_IO_REPORT.md`（合成样本、无 7 项带，不声称数值等价）。`consecutive_merge_diverge_highway` 的对应核对见 `benchmarks/model_validation/CONSECUTIVE_MERGE_DIVERGE_REPORT.md`（合成样本、无 7 项带，不声称数值等价）。`bottleneck_lane_highway` 的对应核对见 `benchmarks/model_validation/BOTTLENECK_LANE_REPORT.md`（合成样本、无 7 项带，不声称数值等价）。`signalized_intersection` 的对应核对见 `benchmarks/model_validation/SIGNAL_INTERSECTION_REPORT.md`（合成样本、无 7 项带，不声称数值等价）。
- 同族 highM 变体与其它测试路网仍留在既有 fixture 目录。

## 原版示例路网（jar 内 `xml/`）

原版 `simapp-1.0.2.jar` 的 `BOOT-INF/classes/xml/` 带五个示例网，由 `tools/import_orig_examples.py` 转成当前格式并包装入库（上表 `orig_*` 五行）。`ExampleLoadUtils.java:46-140` 是原版菜单「创建典型路口 / 入门案例」的加载入口。

原版示例有两代几何格式。`trunk-demo-1` 是新版（base64 包装、`geom="[x,y,z;x,y,z]"`），本实现直接可读；另外四份是旧版（明文、`geom="x1,y1,x2,y2"` 扁平 2D）。原版 `Route.getHeightList`（`Route.java:1053-1065`）与本实现 `parse_geom` 都按 `;` 分点，对扁平值只剩一个点，本实现据此判「折线点数不足 2」并丢弃路段。转换只针对 4 数字形态，把两个 2D 点还原成 `z=0` 的 3D 点；工具对其它数字个数直接报错，不在 6 数字（2×3D 还是 3×2D）上猜分组。

```powershell
# 重新提取与转换（需要原版 jar；写入前会打印逐张改写条数与拓扑统计）
python tools/import_orig_examples.py --jar <simapp-1.0.2.jar> --write
# 回归：校验入库副本已是当前格式且再转换无改动（不需要 jar）
python tools/import_orig_examples.py --check
```

边界：五张示例网都不带 RSU 与数据采集点，所以只做装载、可复现性与物理边界核对（`tools/model_validation.py` 的 `orig_*` 场景），没有 7 项验收带，也不进训练驱动（无匝道合流段，见下节五段约束）。两个干线示例各自带一段 `trunkLine`，是本仓唯一覆盖干线协调段的样本。

## 从 OSM / SUMO 导入路网

两个窄转换器把外部路网落到本格式，共用 `tools/net_import_model.py` 的渲染层（本格式的字面量只在那一个文件里出现一份）：

| 脚本 | 输入 | 分工 |
|---|---|---|
| `tools/osm_import.py` | OpenStreetMap `.osm` | 自己完成打断 way、补默认车道/限速、生成 OD 路由、按 `traffic_signals` 配两相位信号 |
| `tools/sumo_net_import.py` | SUMO `net.xml` | 吃 `netconvert` 的输出，边已在路口切好；不做 OD 推断，不转 `tlLogic` |

```powershell
# 高速互通样本（京藏高速 G6/G110）：12 路段 / 20 连接器 / 4 需求 / 4 路由
python tools/osm_import.py --osm tools/golden/osm/highway_interchange.osm `
    --out tmp/highway.xml --max-entries 4 --volume 300
# 城市双向样本：16 条 way 展开成 23 路段 / 36 连接器
python tools/osm_import.py --osm tools/golden/osm/urban_bidirectional.osm `
    --out tmp/urban.xml --max-entries 4 --volume 300
# 带信号的城市路口群（东单路口一带 primary × trunk）：19 路段 / 53 连接器 / 4 个受控路口共 8 相位
python tools/osm_import.py --osm tools/golden/osm/urban_signalized_junction.osm `
    --out tmp/junction.xml --max-entries 4 --volume 300
```

三条必须知道的规则：

1. **必须在共享节点处打断 way**。真实互通立交的匝道常接在主线 way 的中间节点上，而本格式的连接器只能接路段端点，不打断就一条连接器也生成不出来。`osm_import.py` 把「出现在两条以上 way 里的节点」当路口。
2. **必须生成 `<carRoutes>`**。本实现对不在 `edge_order` 主链上的路段按「连接器最小边号」前进（`src/sim/routing.rs` `route_for`），真实互通会走错岔：实测 3 车道主线的车全挤进排在连接器表第一位的单车道匝道，3 车道主线一辆没进。有 `carRoute` 时才走 `route_between` 的 BFS 最短路，所以转换器为每条入口声明一个可达最远的终点。
3. **双向用两条独立 `<route>` 表达**。`direction` 属性本实现不消费（`src/network.rs` 无引用），原版示例网用它表示四个方位。同一条 way 的正反向在路口**不互连**，否则车会掉头。

`maxspeed` 认 `50` 与 `50 mph` 两种写法（mph 按 1.609344 换算），未知单位回退类型默认值而不猜。路网每条路段都有入边时（纯环状取数，或 bbox 把网围成闭环）没有入口，转换器直接报错退出，不会产出 0 需求的路网。

**信号**：OSM 把 `traffic_signals` 画在**进口道**上（路口前十几米），所以一个四岔口常常有四个这样的节点。转换器只认距进口道下游端点 60 m 以内的信号（不设这个上限时，长路段沿途的信号会全塌到段尾那个路口上——实测一段 605 m 的 way 含 4 个信号、距段尾 213–605 m），再按行进方向把它算给该路段的下游端点路口，然后按进向夹角把连接器分成两轴、配两相位（各 20 s）。`phaseState` 的字符位 = `linkIndex - 1`（`src/sim/view.rs`），灯位号从 1 连续编到本路口连接器数。没有冲突 movement 的路口、以及斜交到配不出两个不冲突相位的路口都不配时；`--no-signals` 关掉这一段。

实测（同一份样本 `--max-entries 4 --volume 300`，`traj_diag` 300 s）：有信号全样本均速 7.77 m/s、45.0% 采样点速度 <0.5 m/s；`--no-signals` 为 20.73 m/s、0.0%。两版的车步数 117,955 vs 53,890。

边界：不转行人与自行车、不做车道级的 `lanes:forward`/`turn:lanes`；OSM 不带配时，导入给的是等分两相位的默认值，不是真实绿信比。SUMO 前端仍不转 `tlLogic`（相位串与本格式两字状态未对齐）。`--dcp` 给每条带需求的入口路段一个采集点、`--rsu` 在第一条入口路段中点放一台 RSU；两者默认关闭，所以默认转换产物没有观测设施。`--max-entries` 默认只给前两条入口配需求（真实路网入口常有几十条，全配会需求爆炸）。三份 golden 样本取自 OpenStreetMap（ODbL），坐标用局部等距圆柱投影成米，1 km 量级误差可忽略。

样本可按下列 Overpass 查询重取（XML 输出，`out body` 才会带节点标签，`out skel` 会把 `traffic_signals` 丢掉）：

```text
# urban_signalized_junction.osm（2027-01-01 取；东单路口一带）
[out:xml][timeout:90];
way["highway"~"^(trunk|primary|secondary)$"](around:260,39.906950,116.411900);
out body; >; out body qt;
```

地点以样本自带的 tag 为准：节点名是 `东单路口东/北/南/西`，两条主路是 `东长安街`（trunk）与 `东单北大街`/`崇文门内大街`（primary）。样本中心到东单路口约 560 m、到西单路口约 3.3 km。

## 训练口径 profile 与结构约束

`benchmarks/vsl/sweep.py` 用每张路网一份口径 profile 把训练程序的观测参数显式化。profile 放在 `benchmarks/vsl/networks/<id>.json`，schema 与校验在 `benchmarks/vsl/plan_contract.py` 的 `load_network_profile`；计划用 `"network": "benchmarks/vsl/networks/<id>.json"` 引用，`net_path` 由 profile 注入。profile 绑定路网的 `bytes` 与 `sha256_file`，改路网必须同步 profile，否则装载即拒。

手写 profile 容易漏字段，用 `tools/profile_wizard.py` 生成：四类角色用 `--topology "road:role:lanes[:accel=N]"` 描述，工具会核对道路与车道存在、四角色齐全、加速车道不落在主线车道、`ramp_edge ≠ downstream_edge`，写盘前再用 `load_network_profile` 自检。`--refresh <profile>` 重算指纹（网改了要同步时用），`--check <profile>` 只核对指纹不写盘。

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
