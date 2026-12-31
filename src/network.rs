//! 路网解析：读取 LiikeSim 路网 XML（可能为 base64 包装），
//! 抽取道路/车道/连接器/车辆输入/RSU 到内部模型。
//!
//! 与 Python 侧 `rsu_collector.load_network/load_roads/RsuArea` 对齐。

use std::collections::HashMap;
use std::path::Path;

use quick_xml::events::Event;
use quick_xml::Reader;

use crate::nmv_runtime::NmvInput;

/// 单条车道的属性（对应 XML `<lane>`）。
///
/// 车道编号 **1 = 最左**，数字越大越靠右（`LaneDto`：`leftLaneId = laneNo - 1`、
/// `rightLaneId = laneNo + 1`）。
#[derive(Debug, Clone)]
pub struct LaneInfo {
    pub no: i32,
    pub width: f64,
    pub speed: f64,
    /// 加速车道（`acceleration="true"`）：LC2013 会强制换出（docs/03 §4）
    pub acceleration: bool,
    /// 左侧实线禁换区间 [start, end)（对应 `inputLeftLine`）
    pub solid_left: Vec<(f64, f64)>,
    /// 右侧实线禁换区间（对应 `inputRightLine`）
    pub solid_right: Vec<(f64, f64)>,
    /// 所属**信控节点编号**（`<lane nodeId="…">`）：`0` = 无节点。
    ///
    /// 队列结果只覆盖 `node_id != 0` 的车道（源码事实：
    /// `VehicleStatistics.vehicleCountStatistics` 的 `if (laneDto.getLane().getNodeId() != 0)`，
    /// `simulation/car/statistics/VehicleStatistics.java:388`）。缺属性 / 坏值 / 兜底合成路径 ⇒ `0`。
    ///
    /// **为什么是字段而不是 `Network` 上的侧表**：侧表靠运行期 `insert` 维护，将来新增
    /// 第三条车道构造路径时忘了写**不会**编译失败，只会在队列表里静默少行；做成字段后漏写即编译失败。
    ///
    /// **不进协议面**：`getAllLanesInfo` 的 7 属性白名单里没有 `nodeId`
    /// （见 `crate::lane_api::lane_attr_value`，未知键一律报错）⇒ 本字段只在进程内消费。
    pub node_id: i32,
}

impl LaneInfo {
    /// 该位置能否向左（laneNo - 1）换道：实线区间内禁止。
    /// 依据 `LaneDto.isLeftLaneChangeAllowed`（docs/03 §4：`type == "solid"` 拦截）。
    pub fn can_change_left(&self, pos: f64) -> bool {
        solid_covering(&self.solid_left, pos)
    }

    /// 该位置能否向右（laneNo + 1）换道。
    pub fn can_change_right(&self, pos: f64) -> bool {
        solid_covering(&self.solid_right, pos)
    }
}

/// `pos` 是否落在实线区间里（落在实线里 → 禁止换道 → 返回 false）。
fn solid_covering(segments: &[(f64, f64)], pos: f64) -> bool {
    !segments.iter().any(|&(s, e)| pos >= s && pos < e)
}

/// `pos` 是否落在路段 `[0, length]` 上（区间两端闭）。
///
/// 源码依据 `LaneDto.isLeftLaneChangeAllowed:117-119` / `isRightLaneChangeAllowed`
/// 的第一道边界：位置不是路段里程时两个方向都判「禁止换道」——`pos < 0` 是车还在连接器
/// 相位（原版 `isTransfer`），`pos > length` 是已越过路段末端。
///
/// 非有限值（`NaN`）按「不在路段内」处理：位置不可信时不放行换道。
///
/// **`NaN` 保守性在默认路径上不生效**：该谓词只由 `sim::lane_change_allowance` 调用，
/// 而调用点只在 `road_length = Some(..)` 时传上界，上界又只在 `LS_LC_LINE_BOUND=1`
/// 打开时传入。默认构建（开关关）一路传 `None`，位置边界整条判定被跳过 ⇒
/// 「`NaN` 判不在路段内」这个保守分支在默认下**不参与任何判定**。
/// 该行为已实测判负、维持默认关，登记为已知差异：见 `PROJECT_REFERENCE.md` §4 #20
/// 与 `CODE_WIKI.md` §6.3 的 `LS_LC_LINE_BOUND` 条目。
pub fn pos_within_road(pos: f64, length: f64) -> bool {
    pos >= 0.0 && pos <= length
}

/// 解析 `inputLeftLine`/`inputRightLine`（形如 `"100.0,S,WHITE;"`，可多段）。
///
/// 语义对齐 `LaneDto.extractLaneLines`：段起点取上一段终点，首段起点为 0；
/// 只有 `S`（solid）记入禁换区间，`D`（dotted）忽略。
fn parse_line_segments(raw: &str) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut start = 0.0;
    let mut parts: Vec<&str> = raw.split(';').filter(|s| !s.trim().is_empty()).collect();
    parts.sort_by(|a, b| {
        let ka = a.split(',').next().and_then(|x| x.trim().parse::<f64>().ok()).unwrap_or(0.0);
        let kb = b.split(',').next().and_then(|x| x.trim().parse::<f64>().ok()).unwrap_or(0.0);
        ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal)
    });
    for part in parts {
        let fields: Vec<&str> = part.split(',').collect();
        let end = fields.first().and_then(|x| x.trim().parse::<f64>().ok()).unwrap_or(start);
        let kind = fields.get(1).copied().unwrap_or("").trim();
        if kind == "S" && end > start {
            out.push((start, end));
        }
        start = end;
    }
    out
}

/// 一条路（edge）的几何与属性。
#[derive(Debug, Clone)]
pub struct Road {
    pub edge: i32,
    pub length: f64,
    pub lane_num: usize,
    pub width: f64,
    /// 折线几何点 (x, y)
    pub points: Vec<(f64, f64)>,
    /// 每车道宽度
    pub lane_widths: Vec<f64>,
    /// 车道编号（从 XML 取，通常 1..=lane_num）
    pub lane_numbers: Vec<i32>,
    /// 每条车道的完整属性（按 lane_no 升序）
    pub lanes: Vec<LaneInfo>,
    /// 自由流速度（从 lanes/lane speed 取，常规 30.0 m/s）
    pub speed_limit: f64,
    /// 路线名（XML `<route name="...">` 属性值，缺属性 ⇒ 空串）。
    ///
    /// 源码依据：`RdSection.java:49` 的 `this.name = route.getName()` —— 原版把路网
    /// `<route name>` 存进路段对象，`EdgeValueRetrieval.java:179-182` 的 `case "name"`
    /// 原样返回它。本路网五个 `<route name="">` 全为空，缺属性 ⇒ 空串，
    /// 非空 `name` 的透传由合成 XML 测试独立锁定。
    ///
    /// 取值为属性字节的 UTF-8 解码结果，与其它属性同口径：本解析器**不做 XML 实体反转义**，
    /// 故 `&amp;` 之类会原样保留。
    pub name: String,
}

impl Road {
    /// 按车道编号取车道属性。
    pub fn lane(&self, no: i32) -> Option<&LaneInfo> {
        self.lanes.iter().find(|l| l.no == no)
    }
}

/// 连接器类别：决定它是否参与信号判定。
///
/// 逆向事实（`VehicleDto:302` / `:419`）：原版只在连接器 `type == "Connection"` 时找停车线，
/// `<rdConnector>`（`RdConnection`）一律跳过。本枚举把这个区别落到类型上，
/// 避免下游靠 `to_edge`/`length` 之类间接特征猜类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConnKind {
    /// `<connector>`：交叉口内部连接，带灯位号，参与信号判定
    Connection,
    /// `<rdConnector>`：路段间衔接，带灯位号但**不参与**信号判定
    RdConnector,
}

/// 车道连接（connector）：fromEdge:fromLane -> toEdge:toLane
#[derive(Debug, Clone)]
pub struct Connector {
    pub from_edge: i32,
    pub from_lane: i32,
    pub to_edge: i32,
    pub to_lane: i32,
    pub node_id: i32,
    pub speed: f64,
    /// 连接器长度（原版车辆在连接器上按 transfer 状态推进，长度参与间距计算）
    pub length: f64,
    /// 信号灯位号（XML `linkIndex`，1 基；缺省/坏值 = 0，语义为「无灯位」）。
    ///
    /// **不参与任何排序键**（R3）：`sim.rs` 的 zipper 排序按「到合流点剩余距离 + id」，
    /// 加本字段只为让信号层能按 `(node_id, link_index)` 反查灯色。
    pub link_index: i32,
    /// 连接器类别（见 [`ConnKind`]）；同样**不参与排序键**。
    pub kind: ConnKind,
}

/// 车辆输入（需求源）：某条路按时间分段输入车辆。
/// 逆向事实（F:\rs docs/03 §2）：λ = volume / (endTime - startTime + 1) 辆/秒。
#[derive(Debug, Clone)]
pub struct CarInput {
    pub road_no: i32,
    pub start_time: f64,
    pub end_time: f64,
    /// 时段总量（辆/时段），不是 veh/h
    pub volume: f64,
    pub cino: i32,
    /// 该时段生效的车型（含动力学参数），对应 <vehicleProperty>
    pub vehicle_types: Vec<VehicleType>,
}

/// `carInput` 时间跨度的**装载期数值卫生**上界（秒，约 11.6 天）。
///
/// 不是仿真时长上限（`PROJECT_REFERENCE.md` §2.0.1：不做 `simTime` 截断）：`build_demand`
/// 按秒做泊松分桶，跨度直接变成装载期的循环次数；非有限或超大跨度会让装载挂死。
/// 超界的 `<carInput>` 按装载期数值卫生拒绝并入 `[net-warn]` 诊断，不改变合法输入。
const MAX_CAR_INPUT_SPAN_S: f64 = 1.0e6;

/// `carInput` 时间坐标绝对值的装载期卫生上界（秒）。
///
/// 1e15 以内 f64 的整数精确，`start_time.round() as i64 + i` 不会饱和/溢出桶键。
const MAX_CAR_INPUT_TIME_ABS_S: f64 = 1.0e15;

/// `<route laneNum>` 的装载期数值卫生上界（与编辑器新增路段的 `MAX_NEW_ROUTE_LANES` 同值）。
///
/// 防损坏/恶意 XML 用巨大 `laneNum` 触发巨量分配；负数/0/非整数同样不合格
/// （旧写法 `attr_i32(..) as usize` 会把 `-1` 变成 `usize::MAX` 并在道路回填处 capacity overflow）。
pub(crate) const MAX_ROUTE_LANES: i32 = 1024;

/// 无线节点无线电参数（Java `OBUType` / RSU XML 属性 → `NodeV2X` 构造实参）。
///
/// 源码锚：`OBU.java:24` / `RSU.java:33` 把 `phyRate` / `txPower` / `sensitivityr` /
/// `minSIR` / `noiseFloor` / `interferenceDistance` 传给 `NodeOBU` / `NodeRSU` → `PhyLayer`
/// （`PhyLayer.java:45-53` 构造器）。缺省值取 JAR `BOOT-INF/classes/config.properties` 的
/// `NodeV2X.*` 默认（25.0 / -92.0 / 10.0 / -100.0 / 6e6 / 200.0）。
///
/// XML 缺属性、非数字或非有限值（`NaN`/`inf`）一律回落默认；`phyRate` 还必须为正（非正会让
/// 发送时延变 +∞/负值，与「坏值回落」契约冲突）。沿用本文件 `attr_*` 的「坏值回落、不阻断
/// 加载」纪律（原版 `parseDouble` 抛异常由 XML 工具层吞掉，见 §4 #50）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadioConfig {
    /// 发射功率（dBm，XML `txPower`；OBU/RSU 缺省 25.0）。
    pub tx_power_dbm: f64,
    /// 接收灵敏度（dBm，XML `sensitivityr`——原版属性名缺 `i` 的拼写，照抄）。
    pub sensitivity_dbm: f64,
    /// 最小 SIR 门限（dB，XML `minSIR`）。
    pub min_sir_db: f64,
    /// 噪声底（dBm，XML `noiseFloor`）。
    pub noise_floor_dbm: f64,
    /// 物理层速率（bps，XML `phyRate`；发送时延 = 帧 bit 数 / 本值）。
    pub phy_rate_bps: f64,
    /// 干扰距离（m，XML `interferenceDistance`；M2a 不用、M3 干扰面用）。
    pub interference_distance_m: f64,
}

impl Default for RadioConfig {
    fn default() -> Self {
        Self {
            tx_power_dbm: 25.0,
            sensitivity_dbm: -92.0,
            min_sir_db: 10.0,
            noise_floor_dbm: -100.0,
            phy_rate_bps: 6.0e6,
            interference_distance_m: 200.0,
        }
    }
}

impl RadioConfig {
    /// 从 XML 属性解析（缺省/坏值回落 `default` 对应字段；只接受有限浮点；`phyRate` 须 > 0）。
    fn from_attrs(attrs: &[(Vec<u8>, Vec<u8>)], default: RadioConfig) -> Self {
        let num = |name: &str, fallback: f64| {
            attr_f64(attrs, name)
                .filter(|v| v.is_finite())
                .unwrap_or(fallback)
        };
        Self {
            tx_power_dbm: num("txPower", default.tx_power_dbm),
            sensitivity_dbm: num("sensitivityr", default.sensitivity_dbm),
            min_sir_db: num("minSIR", default.min_sir_db),
            noise_floor_dbm: num("noiseFloor", default.noise_floor_dbm),
            phy_rate_bps: attr_f64(attrs, "phyRate")
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(default.phy_rate_bps),
            interference_distance_m: num(
                "interferenceDistance",
                default.interference_distance_m,
            ),
        }
    }
}

/// 车型动力学参数（来自 <carInput><vehicleProperties><vehicleProperty>）。
/// 逆向事实（F:\rs docs/03 §8）：默认 car 长 4/6/10、宽 1.8/2.0/2.5、最高 40/25/20。
#[derive(Debug, Clone)]
pub struct VehicleType {
    pub id: i32,
    pub class_name: String,
    pub max_accel: f64,
    /// 舒适加速度（XML normAccel，Krauss 自由流加速用）
    pub norm_accel: f64,
    pub max_decel: f64,
    /// 舒适减速度（XML normDecel，Krauss 安全速度的 b 参数）
    pub norm_decel: f64,
    pub apparent_decel: f64,
    pub emergency_decel: f64,
    pub max_speed: f64,
    pub norm_speed: f64,
    pub desired_speed: f64,
    pub length: f64,
    pub width: f64,
    pub min_gap: f64,
    pub tau: f64,
    /// 抽样权重（ratio 百分比）
    pub ratio: f64,
    pub load_obu: bool,
    /// 该车型 OBU 的无线电参数（XML 嵌套 `<obu>` 属性；缺省 `RadioConfig::default()`）。
    pub obu_radio: RadioConfig,
}

impl Default for VehicleType {
    fn default() -> Self {
        // 取路网 XML 里家用小轿车的真实值（docs/04 §3.5）
        Self {
            id: 3,
            class_name: "家用小轿车".to_string(),
            max_accel: 7.0,
            norm_accel: 1.47,
            max_decel: 9.0,
            norm_decel: 1.47,
            apparent_decel: 9.0,
            emergency_decel: 8.0,
            max_speed: 33.33,
            norm_speed: 16.67,
            desired_speed: 13.9,
            length: 5.0,
            width: 1.8,
            min_gap: 2.5,
            tau: 2.0,
            ratio: 100.0,
            load_obu: true,
            obu_radio: RadioConfig::default(),
        }
    }
}

/// 静态路径（<staticCarRoutes>）：起点路段 → 终点路段，volume 为百分比。
#[derive(Debug, Clone)]
pub struct StaticRoute {
    pub car_route_no: i32,
    pub from_road_no: i32,
    pub from_location: f64,
    pub des_road_no: i32,
    pub des_location: f64,
    pub volume: f64,
}

/// 交叉口节点（<node>），tl=1 表示有信号控制。
#[derive(Debug, Clone)]
pub struct Node {
    pub num: i32,
    pub tl: i32,
    pub node_type: String,
}

/// 信号相位（<signalTiming>）。
#[derive(Debug, Clone)]
pub struct SignalPhase {
    pub node_id: i32,
    pub phase_no: i32,
    pub phase_name: String,
    pub phase_state: String,
    pub next_phase: i32,
    /// 相位时长（秒）。原版 `SignalTiming.getPhaseDuration()` 是 `int`，故收为 `i32`；
    /// 非整数/缺失的 XML 值回落 0（解析路径见 `handle_element` 的 `"signalTiming"` 分支）。
    pub duration: i32,
    /// 相位偏移（秒，XML `offset`）。建表时取该节点最小相位号的值。
    pub offset: i32,
}

/// RSU 节点（只保留主 RSU，训练只用一个）
#[derive(Debug, Clone)]
pub struct Rsu {
    pub name: String,
    pub rsu_no: i32,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub road_no: i32,
    pub enabled: bool,
    /// RSU 侧无线电参数（XML `<rsu>` 的 `txPower` 等；缺省 `RadioConfig::default()`）。
    /// M2a 只用接收侧 `sensitivity_dbm`/`min_sir_db`/`noise_floor_dbm`；`tx_power_dbm` 给下行用。
    pub radio: RadioConfig,
}

/// 采集点**定义**（路网 XML `<capturePoint>` 一条）。
///
/// 只承载「路网布了哪些采集点」这些静态字段，**不含任何统计状态**
/// （逐秒 `vehicleNum` / `vehicleAverageSpeed` 归 `crate::detector::CapturePoint`）：
/// 本结构是 `Network` 的一部分，而 `Network` 是纯数据、要 `Clone`、被多处共享读
/// （`spec.md` §8.1）。把统计状态塞进来会让同一份路网在不同 `Simulator` 实例间串味。
///
/// 字段与源码实体一一对应（`F:\rs\decompiled\com\nj\simapp\simulation\car\entity\DataCapturePoint.java`）：
/// - `dc_no` ← `DataCapturePoint.dcNo`（`:11`，构造器 `:63` 第 1 参）
/// - `dc_name` ← `DataCapturePoint.dcName`（`:12`）
/// - `location` ← `DataCapturePoint.location`（`:13`，`Double`）
/// - `node_id` ← `DataCapturePoint.nodeId`（`:14`）
/// - `road_no` ← `DataCapturePoint.roadNo`（`:15`）
/// - `lane_no` ← `DataCapturePoint.laneNo`（`:16`）
///
/// 属性名逐字取自 `…/menu/datacapture/DataCapturePointService.readDataCapturePoints`
/// （`DataCapturePointService.java:312-324` 的六个 `attributeValue(...)`）；
/// 写回侧同名属性见 `createDataCapturePoints`（`:326-339`）。
#[derive(Debug, Clone, Default)]
pub struct CapturePointSpec {
    /// 采集点编号（`dcNo`），采集点表的按 id 索引键。
    pub dc_no: i32,
    /// 采集点名称（`dcName`，自由文本，可为空串）。
    pub dc_name: String,
    /// 采集点在车道上的纵向位置 [m]（`location`），半开区间判定的比较对象
    /// （`UpdateVehicleLocation.java:439`）。原版是 `Double`，**不做 f32 收窄**。
    pub location: f64,
    /// 所属节点编号（`nodeId`），不参与采样判定。
    pub node_id: i32,
    /// 所属路段编号（`roadNo`），采集点表按 `(road_no, lane_no)` 分桶的第一个键。
    pub road_no: i32,
    /// 所属车道编号（`laneNo`），同上分桶的第二个键。
    pub lane_no: i32,
}

/// 完整路网模型
#[derive(Debug, Clone, Default)]
pub struct Network {
    pub roads: HashMap<i32, Road>,
    pub connectors: Vec<Connector>,
    pub car_inputs: Vec<CarInput>,
    pub static_routes: Vec<StaticRoute>,
    /// 起点路段 → 文档顺序**第一条** `<carRoute>` 的 `carRouteNo`。
    ///
    /// 原版 `Init.initEdgeDto:105` 只把 `route.getCarRoutes().get(0)` 绑定到 `EdgeDto`，
    /// 同路段后续 `<carRoute>` 不参与仿真选路；因此 `static_routes` 需要按该父编号分组，
    /// 否则「第一条父路径无静态子路径、第二条有」时会错选第二条（原版为空表 ⇒ 回落随机邻边）。
    pub first_car_route_by_road: HashMap<i32, i32>,
    /// `<nonMotorizedVehicles><nonMotorizedVehInput>` 输入表（GUI NMV 运行时绑定用；
    /// 默认路网无该段 ⇒ 空 vec，主库仿真/G1 默认路径不受影响）。
    pub nmv_inputs: Vec<NmvInput>,
    pub nodes: HashMap<i32, Node>,
    pub signal_phases: Vec<SignalPhase>,
    pub rsu: Option<Rsu>,
    /// 采集点**定义**（`<dataCapturePoints>` 下的 `<capturePoint>`，顺序即 XML 顺序）。
    ///
    /// 默认路网无该段 ⇒ 空 vec；消费方只有 `crate::detector::DetectorTable::rebuild`。
    /// 表恒空 ⇒ 采样链路走 `is_empty()` 快路径 ⇒ 默认轨迹逐字节不变（G1 护栏）。
    pub capture_points: Vec<CapturePointSpec>,
    /// 主链（供简化路由用；真实路由以 static_routes 为准）
    pub edge_order: Vec<i32>,
    /// 路段 → `(upNodeId, downNodeId)`（`<route upNodeId/downNodeId>`，缺省/坏值 0）。
    ///
    /// 只供 `StaticView::from_network` 按原版 `NodeUI.showNo` 口径计算路口编号位置
    /// （ADR-18）；不参与仿真/G1 默认路径。
    pub road_nodes: HashMap<i32, (i32, i32)>,
    /// 仿真结束时刻 = 所有 carInput.endTime 最大值（docs/03 §1）
    pub end_time: f64,
}

/// 解析路网 XML（自动识别 base64 包装）。path 指向 .xml 文件。
///
/// 只做**读文件**这一件事，之后整段文本交给 [`parse_network_text`]：
/// 文本侧的 BOM 剥离 / base64 或明文嗅探 / 解析全部收在那个函数里，这样不依赖磁盘的调用方
/// （测试、未来的内存路网源）可以直接喂字符串。
pub fn load_network(path: &Path) -> Result<Network, String> {
    let raw = std::fs::read(path).map_err(|e| format!("读取路网失败 {path:?}: {e}"))?;
    let text = String::from_utf8_lossy(&raw).to_string();
    parse_network_text(&text)
}

/// 解析**路网文本**（不是文件）：剔除 BOM → 嗅探 base64/明文 → 调 `parse_xml`。
///
/// 从 `load_network` 里抽出的字符串级 seam（C8）。
///
/// **为什么单独存在**：此前唯一入口是 `load_network(&Path)`，而 `parse_xml` 私有 ⇒ 外部
/// 测试要么读 `runs/` 下的本地产物（CI 没有），要么用 `NET_REAL_XML` 环境变量门控跳过。
/// 抽出本函数后，路网解析有两个适配器——文件与字符串——都落到同一段 `parse_xml` 上；
/// 测试可以直接喂 `&str`，不必先写一个临时文件。
///
/// **跨模块采用**：`geom.rs` / `queue_stat.rs` / `signal.rs`
/// 与 `sim/tests.rs` 的真实路网桩改读文件文本后走本函数；`signal.rs` 另有一条**不依赖
/// 磁盘**的内联 XML 测试走本函数（`signal_table_builds_from_an_inline_network_text_string`）。
/// 注意：真实路网桩仍按 env 门控——真值只在磁盘上（`runs/` 不入库），换入口不改变这一点。
///
/// **不读盘、不读环境变量**；`String::from_utf8_lossy` 的替换字符语义仍留在
/// `load_network`（那是**字节→文本**这一层的，不是本函数的事）。非致命诊断与
/// `load_network` 同路（`parse_xml` 写 stderr），故行为与旧实现逐字一致。
pub(crate) fn parse_network_text(text: &str) -> Result<Network, String> {
    let (xml, _wrapped) = decode_network_text(text)?;
    parse_xml(&xml)
}

/// 路网文本解码：剔除 BOM → 嗅探 base64/明文 → base64 宽松解码（容忍内部空白）。
///
/// 返回 `(解码后的 XML 文本, 来源是否 base64 包装)`。`NetworkDoc::from_text` 与
/// [`parse_network_text`] 共用本函数 ⇒ 「路网文件可能是 base64 包装」这一兼容性判断只有一份
/// 实现，编辑器与仿真入口不会对「带换行的 base64 包装」给出不同结果。
pub(crate) fn decode_network_text(text: &str) -> Result<(String, bool), String> {
    let trimmed = text.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Ok((String::new(), false));
    }
    if trimmed.starts_with('<') {
        return Ok((trimmed.to_string(), false));
    }
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64_util::decode(&compact)?;
    let xml = String::from_utf8(bytes)
        .map_err(|e| format!("路网 base64 解码后不是 UTF-8: {e}"))?;
    Ok((xml, true))
}

/// 路网文件 Base64 编解码（不引入依赖）。
///
/// **唯一实现**：仿真入口（[`parse_network_text`]）、编辑器（`network_doc`）与 GUI 的
/// 「加密/解密」对话框都走本模块；GUI 侧不再保留第二份 Base64 表。
pub mod base64_util {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    /// 宽松解码：逐字符读到第一个 `=` 为止，忽略 `=` 之后的内容；不要求长度是 4 的倍数。
    ///
    /// 用于**读取路网文件**：兼容未填充/带尾部空白的既有包装；非法字符即报错
    /// （调用方先剔除空白，见 [`super::decode_network_text`]）。
    pub fn decode(input: &str) -> Result<Vec<u8>, String> {
        decode_with(input, false)
    }

    /// 严格解码（GUI 加密/解密对话框语义，T-918D 的源码事实）：长度必须是 4 的倍数、
    /// 填充只允许出现在结尾且最多两个。
    pub fn decode_strict(input: &str) -> Result<Vec<u8>, String> {
        decode_with(input, true)
    }

    fn decode_with(input: &str, strict: bool) -> Result<Vec<u8>, String> {
        if strict {
            return decode_strict_inner(input);
        }
        let mut out = Vec::with_capacity(input.len() * 3 / 4);
        let mut buf: u32 = 0;
        let mut bits = 0u32;
        for ch in input.bytes() {
            if ch == b'=' {
                break;
            }
            let val = TABLE.iter().position(|&c| c == ch).ok_or("非法 base64 字符")? as u32;
            buf = (buf << 6) | val;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((buf >> bits) as u8);
            }
        }
        Ok(out)
    }

    fn decode_strict_inner(input: &str) -> Result<Vec<u8>, String> {
        let bytes = input.as_bytes();
        if bytes.len() % 4 != 0 {
            return Err("Base64 长度不是 4 的倍数".into());
        }
        let value = |c: u8| -> Result<u32, String> {
            match c {
                b'A'..=b'Z' => Ok((c - b'A') as u32),
                b'a'..=b'z' => Ok((c - b'a' + 26) as u32),
                b'0'..=b'9' => Ok((c - b'0' + 52) as u32),
                b'+' => Ok(62),
                b'/' => Ok(63),
                _ => Err(format!("非法 Base64 字符: {:?}", c as char)),
            }
        };
        let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
        for (index, chunk) in bytes.chunks(4).enumerate() {
            let last = index + 1 == bytes.len() / 4;
            let pad = chunk.iter().filter(|&&c| c == b'=').count();
            if pad > 2 || (pad > 0 && !last) {
                return Err("Base64 填充位置非法".into());
            }
            if let Some(pos) = chunk.iter().position(|&c| c == b'=') {
                if chunk[pos..].iter().any(|&c| c != b'=') {
                    return Err("Base64 填充必须位于结尾".into());
                }
            }
            let v0 = value(chunk[0])?;
            let v1 = value(chunk[1])?;
            let v2 = if chunk[2] == b'=' { 0 } else { value(chunk[2])? };
            let v3 = if chunk[3] == b'=' { 0 } else { value(chunk[3])? };
            let n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
            out.push(((n >> 16) & 0xFF) as u8);
            if pad < 2 {
                out.push(((n >> 8) & 0xFF) as u8);
            }
            if pad < 1 {
                out.push((n & 0xFF) as u8);
            }
        }
        Ok(out)
    }

    /// 标准 base64 编码（带 `=` 填充，不插入换行）。
    pub fn encode(input: &[u8]) -> String {
        let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
        for chunk in input.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
            let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
            let triple = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
            if chunk.len() > 1 {
                out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(TABLE[(triple & 0x3f) as usize] as char);
            } else {
                out.push('=');
            }
        }
        out
    }
}

fn attr_val(attrs: &[(Vec<u8>, Vec<u8>)], name: &str) -> Option<String> {
    attrs.iter().find(|(k, _)| k == name.as_bytes())
        .map(|(_, v)| String::from_utf8_lossy(v).to_string())
}

fn attr_f64(attrs: &[(Vec<u8>, Vec<u8>)], name: &str) -> Option<f64> {
    attr_val(attrs, name).and_then(|s| s.parse().ok())
}

fn attr_i32(attrs: &[(Vec<u8>, Vec<u8>)], name: &str) -> Option<i32> {
    attr_val(attrs, name).and_then(|s| s.parse().ok())
}

fn attr_bool(attrs: &[(Vec<u8>, Vec<u8>)], name: &str) -> Option<bool> {
    attr_val(attrs, name).map(|s| s.to_lowercase() == "true")
}

/// `carInput` 时间窗口的**装载期数值卫生**判据：`None` = 可入网，否则返回违规原因。
///
/// 拒绝的只是会让逐秒泊松分桶挂死或桶键溢出的输入：非有限时间、时间跨度超
/// `MAX_CAR_INPUT_SPAN_S`、时间坐标超 `MAX_CAR_INPUT_TIME_ABS_S`。既有准入
/// `endTime >= startTime` 并入本判据（顺序保留：`end < start` 的措辞与源码事实一致）。
pub(crate) fn car_input_time_reject_reason(start: f64, end: f64) -> Option<String> {
    if !start.is_finite() || !end.is_finite() {
        return Some(format!("时间非有限（startTime={start}, endTime={end}）"));
    }
    if end < start {
        return Some(format!("endTime={end} 早于 startTime={start}"));
    }
    let span = end - start + 1.0;
    if !(span <= MAX_CAR_INPUT_SPAN_S) {
        return Some(format!(
            "时间跨度 {span} 秒超过装载期卫生上限 {MAX_CAR_INPUT_SPAN_S} 秒"
        ));
    }
    if start.abs() > MAX_CAR_INPUT_TIME_ABS_S || end.abs() > MAX_CAR_INPUT_TIME_ABS_S {
        return Some(format!(
            "时间坐标超出装载期卫生上界 ±{MAX_CAR_INPUT_TIME_ABS_S} 秒"
        ));
    }
    None
}

/// 被拒 `<route>` 的一行 `[net-warn]` 诊断（列出全部未满足的准入条件；可准入 ⇒ `None`）。
///
/// 准入条件与 `handle_route` 的 `if` 一一对应：`roadNo > 0`、`length > 0`、
/// `laneNum ∈ 1..=MAX_ROUTE_LANES`、`geom` 折线点数 ≥ 2。诊断非致命（路网照常加载）。
fn rejected_route_diag(
    attrs: &[(Vec<u8>, Vec<u8>)],
    edge: i32,
    attr_length: f64,
    lane_num: usize,
    geom_points: usize,
) -> Option<String> {
    let mut reasons: Vec<String> = Vec::new();
    if edge <= 0 {
        reasons.push(match attr_val(attrs, "roadNo") {
            Some(raw) => format!("roadNo=\"{raw}\" 非正整数"),
            None => "roadNo 缺失".to_string(),
        });
    }
    if !(attr_length > 0.0) {
        reasons.push(match attr_val(attrs, "length") {
            Some(raw) => format!("length=\"{raw}\" 非正或非数值"),
            None => "length 缺失".to_string(),
        });
    }
    if lane_num == 0 {
        reasons.push(match attr_val(attrs, "laneNum") {
            Some(raw) => format!("laneNum=\"{raw}\" 必须是 1..={MAX_ROUTE_LANES} 的整数"),
            None => format!("laneNum 缺失（必须是 1..={MAX_ROUTE_LANES} 的整数）"),
        });
    }
    if geom_points < 2 {
        reasons.push(format!("geom 折线点数 {geom_points} 不足 2"));
    }
    if reasons.is_empty() {
        return None;
    }
    Some(format!(
        "[net-warn] route[{edge}] 未入网：{}（路网解析继续；该路段的连接器/需求引用不会生效）",
        reasons.join("；")
    ))
}

/// `<route laneNum>` → 合法车道数；非整数 / 非正 / 超 `MAX_ROUTE_LANES` ⇒ `0`（拒收）。
fn route_lane_num(attrs: &[(Vec<u8>, Vec<u8>)]) -> usize {
    match attr_i32(attrs, "laneNum") {
        Some(n) if (1..=MAX_ROUTE_LANES).contains(&n) => n as usize,
        _ => 0,
    }
}

/// 一条 `<carInput>` 的拒收原因（`None` = 入网）；所有违规项一起列出。
fn car_input_reject_reason(road_no: i32, start: f64, end: f64, volume: f64) -> Option<String> {
    let mut reasons: Vec<String> = Vec::new();
    if road_no <= 0 {
        reasons.push("roadNo 缺失或非正整数".to_string());
    }
    if let Some(reason) = car_input_time_reject_reason(start, end) {
        reasons.push(reason);
    }
    if !volume.is_finite() {
        reasons.push(format!("volume={volume} 非有限"));
    }
    if reasons.is_empty() {
        None
    } else {
        Some(reasons.join("；"))
    }
}

/// 一条 `<capturePoint>` 的**坏属性**诊断行（五个数值属性全好 ⇒ `None`）。
///
/// 属性名照 `DataCapturePointService.java:315-320`（`dcName` 是自由文本、不解析 ⇒ 不会失败，
/// 故只核对另外五个数值属性）；「缺失」与「非法」都算失败——原版两者都抛
/// `NumberFormatException`，落到 XML 工具层的 `try/catch`（`XMLUtils.java:503-507`）⇒ 整网加载失败。
/// 本实现改为**静默回落默认值 + 打这一行诊断**，是**标定项**而非源码事实
/// （`PROJECT_REFERENCE.md` §4 #50，`AGENTS.md` §3.1 要求的「代码注释 + §4」双向登记）。
fn capture_point_attr_diag(index: usize, attrs: &[(Vec<u8>, Vec<u8>)]) -> Option<String> {
    // (属性名, 是否按整数解析)。判定复用 `attr_i32` / `attr_f64` 的同一套解析口径，
    // 避免「诊断说坏了、回落判定却说没坏」两套说法。
    const NUM_ATTRS: [(&str, bool); 5] = [
        ("dcNo", true),
        ("location", false),
        ("nodeId", true),
        ("roadNo", true),
        ("laneNo", true),
    ];
    let mut bad: Vec<String> = Vec::new();
    for (name, is_int) in NUM_ATTRS {
        let parsed = if is_int {
            attr_i32(attrs, name).is_some()
        } else {
            attr_f64(attrs, name).is_some()
        };
        if parsed {
            continue;
        }
        bad.push(match attr_val(attrs, name) {
            None => format!("{name} 缺失"),
            Some(raw) => format!("{name}=\"{raw}\" 非法"),
        });
    }
    if bad.is_empty() {
        return None;
    }
    Some(format!(
        "[net-warn] capturePoint[{index}] 属性解析失败已静默回落默认值：{}（标定项，见 PROJECT_REFERENCE.md §4 #50；非致命，加载结果照旧）",
        bad.join("、")
    ))
}

/// XML 解析期的**唯一可变状态**。
///
/// 解析循环只持有 builder，标签处理各自成为私有方法；
/// 相比逐个透传临时变量的写法，所有字段的初始值、读取顺序与回填时机
/// 逐字保持原逻辑。
struct NetworkBuilder<'a> {
    net: Network,
    diag: &'a mut dyn std::io::Write,
    /// 车道速度临时记录：roadsegId -> lane speeds（取 max 作为该路自由流）
    lane_speeds: HashMap<i32, Vec<f64>>,
    /// 车道宽度临时
    lane_widths: HashMap<i32, Vec<f64>>,
    lane_nums: HashMap<i32, Vec<i32>>,
    /// 车道完整属性（含加速车道标记与实线区间）
    lane_infos: HashMap<i32, Vec<LaneInfo>>,
    /// 连接器 XML `length` 属性值（连接器元组 -> 属性值）：属性值只作
    /// 后置 pass `resolve_connector_lengths` 的**退化回落值**，不再直接当 `Connector.length`。
    conn_attr_lengths: HashMap<(i32, i32, i32, i32), f64>,
    in_routes: bool,
    in_lanes: bool,
    current_car_route: Option<(i32, i32, f64)>,
    /// 当前 `<carInput>` 是否被接受（被拒输入的嵌套车型不得挂到上一条输入上）。
    car_input_accepting: bool,
    /// 已见 `<carInput>` 条数（诊断序号，0 起，与 `capturePoint[<序号>]` 同口径）。
    car_input_seen: usize,
}

impl<'a> NetworkBuilder<'a> {
    fn new(diag: &'a mut dyn std::io::Write) -> Self {
        Self {
            net: Network::default(),
            diag,
            lane_speeds: HashMap::new(),
            lane_widths: HashMap::new(),
            lane_nums: HashMap::new(),
            lane_infos: HashMap::new(),
            conn_attr_lengths: HashMap::new(),
            in_routes: false,
            in_lanes: false,
            current_car_route: None,
            car_input_accepting: false,
            car_input_seen: 0,
        }
    }

    /// 处理一个元素（Start 或 Empty 共用）：解析标签与属性后按类别交给专用方法。
    fn handle_element(&mut self, e: &quick_xml::events::BytesStart<'_>) -> Result<(), String> {
        let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
        // 属性迭代器的任何 `Err`（语法错误：未加引号/缺 `=`/缺值；或重复属性）都让整次解析
        // fail-fast（威胁模型 Tampering：静默丢弃 ⇒ 缺路段/错拓扑却返回 `Ok`）。
        // `collect::<Result<Vec<_>, _>>()` 在首个 `Err` 短路；错误串只含**元素标签 + quick-xml
        // 原始错误摘要**（位置/原因），不回显 XML 原文或属性值负载。
        let attrs: Vec<(Vec<u8>, Vec<u8>)> = e
            .attributes()
            .map(|a| a.map(|a| (a.key.as_ref().to_vec(), a.value.as_ref().to_vec())))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|attr_err| format!("[net] 属性解析失败 {name}: {attr_err}"))?;
        match name.as_str() {
            "routes" => self.in_routes = true,
            "lanes" => self.in_lanes = true,
            "route" if self.in_routes => self.handle_route(&attrs),
            "lane" if self.in_lanes => self.handle_lane(&attrs),
            "connector" | "rdConnector" => self.handle_connector(&name, &attrs),
            "carInput" => self.handle_car_input(&attrs),
            "nonMotorizedVehInput" => self.handle_nmv_input(&attrs),
            "vehicleProperty" => self.handle_vehicle_property(&attrs),
            "obu" => self.handle_obu(&attrs),
            "staticCarRoutes" => self.handle_static_car_route(&attrs),
            "carRoute" => self.handle_car_route(&attrs),
            "node" => self.handle_node(&attrs),
            "signalTiming" => self.handle_signal_timing(&attrs),
            "rsu" => self.handle_rsu(&attrs),
            "capturePoint" => self.handle_capture_point(&attrs),
            _ => {}
        }
        Ok(())
    }

    fn handle_end(&mut self, name: &str) {
        match name {
            "routes" => self.in_routes = false,
            "lanes" => self.in_lanes = false,
            "carInput" => self.car_input_accepting = false,
            _ => {}
        }
    }

    /// `<nonMotorizedVehInput startTime endTime roadNo fino fiName volume>`；
    /// 缺省/坏值回落 0/空串（不阻断路网加载）。
    fn handle_nmv_input(&mut self, attrs: &[(Vec<u8>, Vec<u8>)]) {
        self.net.nmv_inputs.push(NmvInput {
            start_time: attr_i32(attrs, "startTime").unwrap_or(0),
            end_time: attr_i32(attrs, "endTime").unwrap_or(0),
            road_no: attr_i32(attrs, "roadNo").unwrap_or(0),
            fino: attr_i32(attrs, "fino").unwrap_or(0),
            fi_name: attr_val(attrs, "fiName").unwrap_or_default(),
            volume: attr_i32(attrs, "volume").unwrap_or(0),
        });
    }

    fn handle_route(&mut self, attrs: &[(Vec<u8>, Vec<u8>)]) {
        let edge = attr_i32(attrs, "roadNo").unwrap_or(0);
        // 属性 `length` **只作准入门槛**（「这条 `<route>` 是否是有效路段声明」的
        // XML 完整性判据，与里程口径无关）；动力学用的 `Road.length` 取几何长。
        let attr_length = attr_f64(attrs, "length").unwrap_or(0.0);
        let lane_num = route_lane_num(attrs);
        let width = attr_f64(attrs, "width").unwrap_or(lane_num as f64 * 3.5);
        let points = attr_val(attrs, "geom").map(|g| parse_geom(&g)).unwrap_or_default();
        // 几何折线长必须**在构造 `Road` 之前**算好（`length` 是它的字段）：
        // 不接受「先按属性值构造、再回填」（会让 `Road.length` 存在瞬时错误值）。
        let geom_len = crate::geom::lane_polyline_len(&points);
        if edge > 0 && attr_length > 0.0 && lane_num > 0 && points.len() >= 2 {
            // `Road.length` = `<route geom>` 几何折线长，对齐原版 `Road.java:86-105`
            // （`calculateSegmentProperties`）末行 `:104` `this.length = totalLength`
            // （逐段 `p1.distance(p2)` 累加）。
            let length = if geom_len > 0.0 && geom_len.is_finite() {
                geom_len
            } else {
                // 退化守卫：几何长 0 / 非有限 ⇒ 回落属性值 + 非致命诊断。
                // 不静默留 0（下游 `road.length − pos`、`pos.clamp(0.0, road.length)`、
                // zipper 的余量全假定正长度），也不把几何长塞进准入（那会让已声明的
                // 路段从网里消失 ⇒ 协议面误报「路段不存在」，比回落更糟）。不新增 `LS_*`。
                let _ = writeln!(
                    self.diag,
                    "[net-warn] route[{edge}] <route geom> 几何折线长为 {geom_len}（非正或非有限），\
                     Road.length 回落 XML length 属性 {attr_length}（非致命，路段仍入网）"
                );
                attr_length
            };
            self.net.roads.insert(edge, Road {
                edge, length, lane_num, width, points,
                lane_widths: Vec::new(), lane_numbers: Vec::new(),
                lanes: Vec::new(),
                speed_limit: 30.0,
                name: attr_val(attrs, "name").unwrap_or_default(),
            });
            self.net.road_nodes.insert(
                edge,
                (
                    attr_i32(attrs, "upNodeId").unwrap_or(0),
                    attr_i32(attrs, "downNodeId").unwrap_or(0),
                ),
            );
        } else if let Some(line) =
            rejected_route_diag(attrs, edge, attr_length, lane_num, points.len())
        {
            let _ = writeln!(self.diag, "{line}");
        }
    }

    fn handle_lane(&mut self, attrs: &[(Vec<u8>, Vec<u8>)]) {
        let seg = attr_i32(attrs, "roadsegId").unwrap_or(0);
        let lane = attr_i32(attrs, "laneNo").unwrap_or(0);
        let speed = attr_f64(attrs, "speed").unwrap_or(30.0);
        let w = attr_f64(attrs, "width").unwrap_or(3.5);
        self.lane_speeds.entry(seg).or_default().push(speed);
        self.lane_widths.entry(seg).or_default().push(w);
        self.lane_nums.entry(seg).or_default().push(lane);
        self.lane_infos.entry(seg).or_default().push(LaneInfo {
            no: lane,
            width: w,
            speed,
            acceleration: attr_bool(attrs, "acceleration").unwrap_or(false),
            solid_left: attr_val(attrs, "inputLeftLine")
                .map(|s| parse_line_segments(&s)).unwrap_or_default(),
            solid_right: attr_val(attrs, "inputRightLine")
                .map(|s| parse_line_segments(&s)).unwrap_or_default(),
            // `<lane nodeId>`：所属信控节点编号（坏值/缺属性 ⇒ 0，见 [`LaneInfo::node_id`]）。
            node_id: attr_i32(attrs, "nodeId").unwrap_or(0),
        });
    }

    fn handle_connector(&mut self, name: &str, attrs: &[(Vec<u8>, Vec<u8>)]) {
        let from_edge = attr_i32(attrs, "fromEdge").unwrap_or(0);
        let from_lane = attr_i32(attrs, "fromLane").unwrap_or(0);
        let to_edge = attr_i32(attrs, "toEdge").unwrap_or(0);
        let to_lane = attr_i32(attrs, "toLane").unwrap_or(0);
        let node = attr_i32(attrs, "nodeId").unwrap_or(0);
        let speed = attr_f64(attrs, "speed").unwrap_or(30.0);
        // XML `length` 属性**不再是** `Connector.length` 的最终取值。
        // 原版 `Connection`（构造函数 `:75-97`）忽略该属性；`Connection.length` 是运行时
        // 从路段端点几何现算的（`extractPath()` `:132` 的 `fromEnd.distance(toStart)`）。
        // 这里只把属性值存进 `attr_length` 作占位 + 退化回落值；真正的几何长由后置 pass
        // `resolve_connector_lengths`（依赖两条路的几何已回填）覆盖。
        let attr_length = attr_f64(attrs, "length").unwrap_or(0.0);
        // `linkIndex` 缺省或非整数 ⇒ 0（= 无灯位），信号层对 `<= 0` 一律不解析灯色。
        let link_index = attr_i32(attrs, "linkIndex").unwrap_or(0);
        let kind = if name == "rdConnector" { ConnKind::RdConnector } else { ConnKind::Connection };
        if from_edge > 0 {
            self.net.connectors.push(Connector {
                from_edge, from_lane, to_edge, to_lane, node_id: node, speed,
                // 占位：`from_edge > 0` 的准入不变；pass 之后被几何长覆盖（测试 1 锁）。
                length: attr_length,
                link_index, kind,
            });
            // 记下属性值供后置 pass 的退化回落（连接器元组唯一，重复覆盖同值无害）。
            self.conn_attr_lengths.insert(
                (from_edge, from_lane, to_edge, to_lane), attr_length,
            );
        }
    }

    fn handle_car_input(&mut self, attrs: &[(Vec<u8>, Vec<u8>)]) {
        let index = self.car_input_seen;
        self.car_input_seen += 1;
        let road_no = attr_i32(attrs, "roadNo").unwrap_or(0);
        let start = attr_f64(attrs, "startTime").unwrap_or(0.0);
        let end = attr_f64(attrs, "endTime").unwrap_or(0.0);
        let volume = attr_f64(attrs, "volume").unwrap_or(0.0);
        if let Some(reason) = car_input_reject_reason(road_no, start, end, volume) {
            self.car_input_accepting = false;
            let _ = writeln!(
                self.diag,
                "[net-warn] carInput[{index}] 未生效：{reason}（装载期数值卫生；不入需求源）"
            );
            return;
        }
        self.car_input_accepting = true;
        self.net.car_inputs.push(CarInput {
            road_no, start_time: start, end_time: end, volume,
            cino: attr_i32(attrs, "cino").unwrap_or(0),
            vehicle_types: Vec::new(),
        });
    }

    fn handle_vehicle_property(&mut self, attrs: &[(Vec<u8>, Vec<u8>)]) {
        // 归属最近的 carInput（XML 里 vehicleProperty 嵌在 carInput 内）；
        // 被拒的 carInput 的车型不挂到上一条输入上。
        if !self.car_input_accepting {
            return;
        }
        let vt = VehicleType {
            id: attr_i32(attrs, "id").unwrap_or(3),
            class_name: attr_val(attrs, "className").unwrap_or_default(),
            max_accel: attr_f64(attrs, "maxAccel").unwrap_or(7.0),
            norm_accel: attr_f64(attrs, "normAccel").unwrap_or(1.47),
            max_decel: attr_f64(attrs, "maxDecel").unwrap_or(9.0),
            norm_decel: attr_f64(attrs, "normDecel").unwrap_or(1.47),
            apparent_decel: attr_f64(attrs, "apparentDecel").unwrap_or(9.0),
            emergency_decel: attr_f64(attrs, "emergencyDecel").unwrap_or(8.0),
            max_speed: attr_f64(attrs, "maxSpeed").unwrap_or(33.33),
            norm_speed: attr_f64(attrs, "normSpeed").unwrap_or(16.67),
            desired_speed: attr_f64(attrs, "desiredSpeed").unwrap_or(13.9),
            length: attr_f64(attrs, "length").unwrap_or(5.0),
            width: attr_f64(attrs, "width").unwrap_or(1.8),
            min_gap: attr_f64(attrs, "minGap").unwrap_or(2.5),
            tau: attr_f64(attrs, "tau").unwrap_or(2.0),
            ratio: attr_val(attrs, "ratio")
                .and_then(|s| s.trim_end_matches('%').parse().ok()).unwrap_or(100.0),
            load_obu: attr_bool(attrs, "loadOBU").unwrap_or(true),
            // 嵌套 `<obu>` 子元素随后到达，由 `handle_obu` 覆写无线电参数。
            obu_radio: RadioConfig::default(),
        };
        if let Some(ci) = self.net.car_inputs.last_mut() {
            ci.vehicle_types.push(vt);
        }
    }

    /// `<obu>` 嵌套在 `<vehicleProperty>` 内：把无线电属性写入最近推入的车型。
    ///
    /// 归属口径：原版 `OBU` 由 `OBUType` 按车型属性构造（`OBU.java:19-25`），同一
    /// `<vehicleProperty>` 下的 `<obu>` 即该车型的 OBU 配置。未知位置（无前序车型）忽略。
    fn handle_obu(&mut self, attrs: &[(Vec<u8>, Vec<u8>)]) {
        if !self.car_input_accepting {
            return;
        }
        if let Some(vt) = self
            .net
            .car_inputs
            .last_mut()
            .and_then(|ci| ci.vehicle_types.last_mut())
        {
            vt.obu_radio = RadioConfig::from_attrs(attrs, RadioConfig::default());
        }
    }

    fn handle_static_car_route(&mut self, attrs: &[(Vec<u8>, Vec<u8>)]) {
        let des_road = attr_i32(attrs, "desRoadNo").unwrap_or(0);
        let volume = attr_f64(attrs, "volume").unwrap_or(0.0);
        let des_loc = attr_f64(attrs, "location").unwrap_or(0.0);
        if des_road > 0 {
            let (cr_no, from_road, from_loc) = self.current_car_route.unwrap_or((0, 0, 0.0));
            self.net.static_routes.push(StaticRoute {
                car_route_no: attr_i32(attrs, "carRouteNo").unwrap_or(cr_no),
                from_road_no: from_road,
                from_location: from_loc,
                des_road_no: des_road,
                des_location: des_loc,
                volume,
            });
        }
    }

    fn handle_car_route(&mut self, attrs: &[(Vec<u8>, Vec<u8>)]) {
        let road_no = attr_i32(attrs, "roadNo").unwrap_or(0);
        let loc = attr_f64(attrs, "location").unwrap_or(0.0);
        let cr_no = attr_i32(attrs, "carRouteNo").unwrap_or(0);
        if road_no > 0 {
            self.current_car_route = Some((cr_no, road_no, loc));
            self.net.first_car_route_by_road.entry(road_no).or_insert(cr_no);
        }
    }

    fn handle_node(&mut self, attrs: &[(Vec<u8>, Vec<u8>)]) {
        let num = attr_i32(attrs, "num").unwrap_or(0);
        if num > 0 {
            self.net.nodes.insert(num, Node {
                num,
                tl: attr_i32(attrs, "tl").unwrap_or(0),
                node_type: attr_val(attrs, "type").unwrap_or_default(),
            });
        }
    }

    fn handle_signal_timing(&mut self, attrs: &[(Vec<u8>, Vec<u8>)]) {
        let node_id = attr_i32(attrs, "nodeId").unwrap_or(0);
        let phase_no = attr_i32(attrs, "phaseNo").unwrap_or(0);
        // `phaseDuration` 在原版是 `int`：用 `attr_i32` 而非 `attr_f64`，
        // 非整数 XML 值（如 `"20.5"`）按坏类型回落 0，不静默截断成 20。
        let duration = attr_i32(attrs, "phaseDuration").unwrap_or(0);
        if node_id > 0 && phase_no > 0 {
            self.net.signal_phases.push(SignalPhase {
                node_id,
                phase_no,
                phase_name: attr_val(attrs, "phaseName").unwrap_or_default(),
                phase_state: attr_val(attrs, "phaseState").unwrap_or_default(),
                next_phase: attr_i32(attrs, "nxtPhaseState").unwrap_or(0),
                duration,
                offset: attr_i32(attrs, "offset").unwrap_or(0),
            });
        }
    }

    fn handle_rsu(&mut self, attrs: &[(Vec<u8>, Vec<u8>)]) {
        let name = attr_val(attrs, "rsuName").unwrap_or_default();
        let loc = attr_val(attrs, "location").unwrap_or_default();
        let xy: Vec<f64> = loc.trim().trim_start_matches('[').trim_end_matches(']')
            .split(',').filter_map(|v| v.trim().parse().ok()).collect();
        let radius = attr_f64(attrs, "radius").unwrap_or(0.0);
        let enabled = attr_bool(attrs, "status").unwrap_or(true);
        let road_no = attr_i32(attrs, "roadNo").unwrap_or(0);
        if xy.len() >= 2 && radius > 0.0 && !name.is_empty() {
            self.net.rsu = Some(Rsu {
                name,
                rsu_no: attr_i32(attrs, "rsuNo").unwrap_or(1),
                x: xy[0], y: xy[1], radius, road_no, enabled,
                radio: RadioConfig::from_attrs(attrs, RadioConfig::default()),
            });
        }
    }

    fn handle_capture_point(&mut self, attrs: &[(Vec<u8>, Vec<u8>)]) {
        // 六个属性名逐字照 `DataCapturePointService.java:315-320`。坏值（非数字
        // `location`、缺 `dcNo`、`dcNo` 溢出 `i32`）按本文件既有的 `attr_*` 纪律回落
        // 默认值、不 panic ——原版这里是裸 `Integer.parseInt` / `Double.parseDouble`，
        // 会抛 `NumberFormatException`；本实现不复刻「解析期异常」（票面 AC2 明确要求回落）。
        // 无「值必须为正」过滤：原版 `readDataCapturePoints` 无条件 `add`（`:322`），
        // 所以坏属性的点也照旧入表。
        //
        // **标定项（偏离源码，已登记 `PROJECT_REFERENCE.md` §4 #50）**：原版的异常会落到
        // XML 工具层的 `try/catch`（`XMLUtils.java:503-507`）⇒ 打印堆栈 + 弹
        // 「路网文件为空或者内容有误！」+ **整网加载失败**；本实现只回落该字段。
        // 不改为整网失败是**用户裁决**（改回去会毁掉路网容错）。下面那行诊断是
        // **非致命**的：只写诊断流，加载成败 / `capture_points` 内容 / 返回的错误面都不变。
        let index = self.net.capture_points.len();
        self.net.capture_points.push(CapturePointSpec {
            dc_no: attr_i32(attrs, "dcNo").unwrap_or(0),
            dc_name: attr_val(attrs, "dcName").unwrap_or_default(),
            location: attr_f64(attrs, "location").unwrap_or(0.0),
            node_id: attr_i32(attrs, "nodeId").unwrap_or(0),
            road_no: attr_i32(attrs, "roadNo").unwrap_or(0),
            lane_no: attr_i32(attrs, "laneNo").unwrap_or(0),
        });
        if let Some(line) = capture_point_attr_diag(index, attrs) {
            let _ = writeln!(self.diag, "{line}");
        }
    }

    /// 收尾：道路回填 → 连接器长度后置 pass → 主链推导 → end_time（顺序不可换）。
    fn finish(self) -> Network {
        let NetworkBuilder {
            mut net,
            diag,
            lane_speeds,
            lane_widths,
            lane_nums,
            mut lane_infos,
            conn_attr_lengths,
            ..
        } = self;

        // 回填车道信息
        for (edge, road) in net.roads.iter_mut() {
            if let Some(sp) = lane_speeds.get(edge) {
                road.speed_limit = sp.iter().cloned().fold(0.0_f64, f64::max);
            }
            if let Some(w) = lane_widths.get(edge) {
                road.lane_widths = if w.len() == road.lane_num { w.clone() } else { vec![3.5; road.lane_num] };
            }
            if let Some(n) = lane_nums.get(edge) {
                road.lane_numbers = if n.len() == road.lane_num { n.clone() } else { (1..=road.lane_num as i32).collect() };
            } else {
                road.lane_numbers = (1..=road.lane_num as i32).collect();
            }
            if let Some(mut infos) = lane_infos.remove(edge) {
                infos.sort_by_key(|l| l.no);
                if infos.len() == road.lane_num {
                    road.lanes = infos;
                }
            }
            if road.lanes.is_empty() {
                road.lanes = road.lane_numbers.iter().zip(road.lane_widths.iter())
                    .map(|(&no, &w)| LaneInfo {
                        no, width: w, speed: road.speed_limit,
                        acceleration: false, solid_left: Vec::new(), solid_right: Vec::new(),
                        // 兜底合成路径没有 `<lane>` 元素可读 ⇒ 节点编号 0（不产队列行）。
                        node_id: 0,
                    })
                    .collect();
            }
        }

        // 连接器长度后置 pass —— 把 `Connector.length` 从 XML 属性占位值回填成
        // 路段端点几何长。必须在道路回填循环**之后**（依赖车道宽/车道号/`length` 已回填，否则
        // 端点反解读到空车道宽 ⇒ 全部回落属性值）、`infer_edge_order` **之前**。
        resolve_connector_lengths(&mut net, diag, &conn_attr_lengths);

        // edge_order：主路链（沿 connector/rdConnector 推导）。
        net.edge_order = infer_edge_order(&net);

        // 仿真结束时刻 = 所有 carInput.endTime 最大值（docs/03 §1 Init.initEndTime）
        net.end_time = net.car_inputs.iter().map(|c| c.end_time).fold(0.0_f64, f64::max);

        net
    }
}

fn parse_geom(s: &str) -> Vec<(f64, f64)> {
    s.trim().trim_start_matches('[').trim_end_matches(']')
        .split(';')
        .filter(|p| !p.trim().is_empty())
        .map(|p| {
            let parts: Vec<f64> = p.split(',').filter_map(|v| v.trim().parse().ok()).collect();
            if parts.len() >= 2 { (parts[0], parts[1]) } else { (0.0, 0.0) }
        })
        .collect()
}

/// 解析路网 XML 文本，非致命诊断写 stderr。
fn parse_xml(xml: &str) -> Result<Network, String> {
    parse_xml_with_diag(xml, &mut std::io::stderr())
}

/// 后置 pass：把每条连接器的 `length` 从「XML 属性占位值」回填成**路段端点几何长**。
///
/// 源码依据 `Connection.extractPath()`（`Connection.java:132`，近直分支）：原版
/// `Connection.length` 既不用 XML `length` 属性、也不用 `<shape>` 折线，而是从
/// **上游车道末端 → 下游车道起点**的几何现算（`fromEnd.distance(toStart)`）。
///
/// **为何必须是后置 pass**：连接器 XML 可能早于它引用的路出现 ⇒ 就地算不出端点；
/// 必须等 `parse_xml_with_diag` 的道路回填循环（车道宽/车道号/`length` 都已回填）之后
/// 才能反解两端点。调用点在回填循环之后、`infer_edge_order` 之前。
///
/// **退化守卫（三禁止）**：几何长不可解 / 非正 / 非有限 ⇒ **回落 XML
/// `length` 属性**（不是 0）+ 一行 `[net-warn]` 诊断点名连接器与回落值；连接器**仍入网**
/// （不丢）。诊断走生产同一条 `diag` 通道（与坏采集点/退化 `<route>` 共用）。
///
/// `attr_lengths` 是解析分支存的「XML `length` 属性值」（连接器元组 → 属性值），供回落用；
/// 表里没有（合成路网手搓的连接器）按 0 回落。**不解析 `<shape>`**（原版不用它算长度）。
fn resolve_connector_lengths(
    net: &mut Network,
    diag: &mut dyn std::io::Write,
    attr_lengths: &HashMap<(i32, i32, i32, i32), f64>,
) {
    // 两阶段（避开「读 `net.roads` + 写 `net.connectors`」的双借）：先只读算出每条连接器的
    // 端点几何长（失败记 None），再一次性写回。原版是逐条现算，但几何是纯函数 ⇒ 结果与
    // 顺序无关，两阶段等价且不 panic。
    let computed: Vec<Option<f64>> = net.connectors.iter()
        .map(|conn| crate::geom::connector_endpoint_len(net, conn))
        .collect();

    for (conn, geo) in net.connectors.iter_mut().zip(computed) {
        let key = (conn.from_edge, conn.from_lane, conn.to_edge, conn.to_lane);
        let attr_len = *attr_lengths.get(&key).unwrap_or(&0.0);
        match geo {
            Some(geo_len) if geo_len.is_finite() && geo_len > 0.0 => {
                conn.length = geo_len;
            }
            _ => {
                // 退化守卫：端点不可解 / 走廊退化 ⇒ 回落 XML 属性值（非致命，不丢连接器）。
                // 不静默留 0（下游 `pos.clamp(0.0, conn.length)`、transfer 推进、zipper 余量
                // 都假定正长度）；不新增 `LS_*`。
                let _ = writeln!(
                    diag,
                    "[net-warn] connector {}/{} -> {}/{} 端点几何长不可解（走廊退化或引用的边/车道不存在），\
                     Connector.length 回落 XML length 属性 {attr_len}（非致命，连接器仍入网）",
                    conn.from_edge, conn.from_lane, conn.to_edge, conn.to_lane
                );
                conn.length = attr_len;
            }
        }
    }
}

/// 同 [`parse_xml`]，但把**非致命诊断**写进 `diag` 而不固定为 stderr。
///
/// 生产路径（[`load_network`] 与上面的 [`parse_xml`]）传 [`std::io::stderr`]；测试传
/// `Vec<u8>` 以便断言诊断文本——**诊断的产出与写出是同一条代码路径**，不是两份实现。
fn parse_xml_with_diag(xml: &str, diag: &mut dyn std::io::Write) -> Result<Network, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut builder = NetworkBuilder::new(diag);

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => builder.handle_element(&e)?,
            Ok(Event::End(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                builder.handle_end(&name);
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML 解析错误: {e}")),
            _ => {}
        }
        buf.clear();
    }

    Ok(builder.finish())
}

/// 通过 connector/rdConnector 推导主链：从主路输入出发沿连接走。
/// 真实拓扑：1→2（node1，与 5 合流）、2→3（node2，rdConnector）、3→4（出口）。
/// 主链 = 1→2→3→4；匝道 5 不在链上（作为独立输入源）。
fn infer_edge_order(net: &Network) -> Vec<i32> {
    let mut order = Vec::new();
    let inputs: Vec<i32> = {
        let mut v: Vec<i32> = net.car_inputs.iter().map(|c| c.road_no).collect();
        v.sort();
        v.dedup();
        v
    };
    let start = *inputs.iter().min().unwrap_or(&1);
    order.push(start);
    for _ in 0..30 {
        let nexts: Vec<i32> = net.connectors.iter()
            .filter(|c| c.from_edge == *order.last().unwrap())
            .map(|c| c.to_edge)
            .collect();
        if nexts.is_empty() {
            break;
        }
        let mut nexts = nexts;
        nexts.sort();
        nexts.dedup();
        let n = *nexts.first().unwrap();
        if n == 0 || order.contains(&n) {
            break;
        }
        order.push(n);
    }
    order
}

/// 测试侧**唯一**的 [`CapturePointSpec`] 构造路径（`spec.md` §8.7：下游一律手搓结构，
/// 不重跑解析）。
///
/// 收敛前夹具把同一个六字段形状在 `detector` / `detector_api` / `server` / `sim` 各写
/// 一遍（共八处；加字段要改九处，且夹具与生产同形 ⇒ 改名会漏）。
/// 生产解析那处**不调用本函数**（票 21 AC2）：那六行各自绑一个 `attr_*` 结果，
/// 「属性缺失 / 坏值 ⇒ 字段**各自独立**回落」的解析纪律必须在原地可见。
/// 字段走 [`Default`] 再逐个赋值 ⇒ 将来加字段连本函数都不用改。
/// `dc_name` 取 `cp{dc_no}`、`node_id` 取 `1`：沿用收敛前夹具的字面值（`sim` 两处曾用
/// `"A"` / `"B"`，但 `dc_name` 不参与采样判定，也没有任何断言读它）。
#[cfg(test)]
pub(crate) fn capture_point(
    dc_no: i32,
    road_no: i32,
    lane_no: i32,
    location: f64,
) -> CapturePointSpec {
    let mut point = CapturePointSpec::default();
    point.dc_no = dc_no;
    point.dc_name = format!("cp{dc_no}");
    point.location = location;
    point.node_id = 1;
    point.road_no = road_no;
    point.lane_no = lane_no;
    point
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"PD94bWwgdmVyc2lvbj0iMS4wIiBlbmNvZGluZz0iVVRGLTgiPz48cm9vdD4gIDxyb3V0ZXM+ICAgIDxyb3V0ZSByb2FkTm89IjEiIGNhcGFjaXR5PSIwIiBsYW5lTnVtPSIyIiBsZW5ndGg9IjIwOS4yNCIgd2lkdGg9IjcuMCIgdHlwZT0iMSIgdXBOb2RlSWQ9IjAiIGRvd25Ob2RlSWQ9IjEiIGdlb209IlsyNjEyLjEzLDE5ODEuODEsMDsyODIxLjM2LDE5ODAuNzgsMF0iLz4gICAgPHJvdXRlIHJvYWRObz0iMiIgY2FwYWNpdHk9IjAiIGxhbmVOdW09IjMiIGxlbmd0aD0iMTEyLjU0IiB3aWR0aD0iMTAuNSIgdHlwZT0iMSIgdXBOb2RlSWQ9IjEiIGRvd25Ob2RlSWQ9IjIiIGdlb209IlsyODQxLjY4LDE5ODIuNTcsMDsyOTU0LjIyLDE5ODIuNTAsMF0iLz4gIDwvcm91dGVzPiAgPGxhbmVzPiAgICA8bGFuZSByb2Fkc2VnSWQ9IjEiIGxhbmVObz0iMSIgc3BlZWQ9IjMwLjAiIHdpZHRoPSIzLjUiLz4gICAgPGxhbmUgcm9hZHNlZ0lkPSIxIiBsYW5lTm89IjIiIHNwZWVkPSIzMC4wIiB3aWR0aD0iMy41Ii8+ICA8L2xhbmVzPjwvcm9vdD4="#;

    /// base64 包装的**字符串**直喂 [`parse_network_text`]（不写临时文件）。
    /// `SAMPLE` 是本模块里唯一保留的真 base64 样本。
    ///
    /// 断言 `SAMPLE` 解出的路段、车道与长度值（期望值由 XML 属性/几何独立手算）；
    /// 没有断言时 `SAMPLE` 与断言性名字都只是摆设。C8 的字符串缝
    /// 让「base64 直喂」可以不碰磁盘地测。
    #[test]
    fn decodes_base64_and_parses_roads() {
        let net = parse_network_text(SAMPLE).expect("base64 字符串应能解析");
        assert_eq!(net.roads.len(), 2, "SAMPLE 有两条 <route>（roadNo 1 / 2）");
        // `Road.length` 是 `<route geom>` 的几何折线长，不是 XML `length` 属性。
        // 期望值由 SAMPLE 解码出的 geom 顶点**独立手算**（不读实现返回值）。
        let len_1 = (2821.36_f64 - 2612.13).hypot(1980.78 - 1981.81);
        let len_2 = (2954.22_f64 - 2841.68).hypot(1982.50 - 1982.57);
        assert!((net.roads[&1].length - len_1).abs() < 1e-9, "路段 1 长度 = geom 折线长");
        assert!((net.roads[&2].length - len_2).abs() < 1e-9, "路段 2 长度 = geom 折线长");
        assert_eq!(net.roads[&1].lane_num, 2, "路段 1 两条车道");
        assert_eq!(net.roads[&2].lane_num, 3, "路段 2 三条车道");
        let lane = net.roads[&1].lane(1).expect("路段 1 的车道 1 必须存在");
        assert_eq!(lane.speed, 30.0, "车道限速来自 <lane speed> 属性");
        assert_eq!(lane.width, 3.5, "车道宽来自 <lane width> 属性");
    }

    /// C8：**base64 字符串**直喂 [`parse_network_text`]，且两侧空白被 `trim` 掉。
    ///
    /// 与 `decodes_base64_and_parses_roads` 分开的理由：那条测「base64 能解出正确路网」，
    /// 这条测「嗅探分支**不需要**输入以 `<` 开头、且首尾空白会被剥掉」——
    /// 旧实现这两个事实都藏在 `load_network` 里，没有人独立断言过。
    #[test]
    fn parse_network_text_accepts_a_base64_string_with_surrounding_whitespace() {
        let padded = format!("  \n {SAMPLE}\n\t ");
        let net = parse_network_text(&padded).expect("带首尾空白的 base64 字符串应能解析");
        assert_eq!(net.roads.len(), 2, "trim() 后仍解出两条路段");
        assert_eq!(net.roads[&2].lane_num, 3, "路段 2 三条车道随字符串一起解出");
        // 非法 base64 字符必须走 Err（不是 panic、不是空网）
        let err = parse_network_text("not-base64!!!").expect_err("非法 base64 必须报错");
        assert!(err.contains("非法 base64 字符"), "错误串应点名字符问题，实际：{err}");
    }

    /// 带内部换行的 base64 包装：仿真入口（`parse_network_text`）与编辑器入口
    /// （`NetworkDoc::from_text`）必须给出同一结果。收敛前两者只有编辑器剥内部空白，
    /// 同一文件会「能打开、跑不了」。
    #[test]
    fn wrapped_base64_with_internal_line_breaks_decodes_for_loader_and_document() {
        let wrapped = SAMPLE
            .as_bytes()
            .chunks(40)
            .map(|chunk| std::str::from_utf8(chunk).unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        let net = parse_network_text(&wrapped).expect("带换行的 base64 包装应能解析");
        assert_eq!(net.roads.len(), 2, "换行不得改变解码结果");
        let doc = crate::network_doc::NetworkDoc::from_text(&wrapped)
            .expect("编辑器入口也应接受带换行的 base64 包装");
        assert!(doc.wrapped(), "来源包装必须保留，写回仍用 base64");
    }

    /// 两种解码策略的边界：严格（GUI 加密/解密对话框）拒绝未填充与尾部杂字符；
    /// 宽松（路网读取）兼容未填充并在第一个 `=` 处停止。
    #[test]
    fn base64_strict_and_lenient_policies_differ_on_padding_and_trailing_bytes() {
        assert!(base64_util::decode_strict("AAA").is_err(), "严格解码要求长度为 4 的倍数");
        assert_eq!(base64_util::decode("AAA").unwrap(), vec![0, 0], "宽松解码接受未填充输入");
        assert!(base64_util::decode_strict("AA=A").is_err(), "严格解码拒绝中途填充");
        assert_eq!(base64_util::decode("AA=A").unwrap(), vec![0], "宽松解码在第一个 = 处停止");
        assert_eq!(base64_util::decode_strict("AAAA").unwrap(), vec![0, 0, 0]);
        assert!(base64_util::decode_strict("AA*A").is_err(), "严格解码拒绝非字母表字符");
        assert!(base64_util::decode("AA*A").is_err(), "宽松解码同样拒绝非字母表字符");
    }

    /// C8：**明文 XML 字符串**直喂 [`parse_network_text`]，不写临时文件。
    ///
    /// 顺带锁住 BOM 与「`<` 之前有空白」两条嗅探分支：两者在旧实现里都只在
    /// `load_network` 内被测，现在字符串入口与文件入口共用同一段代码。
    #[test]
    fn parse_network_text_accepts_a_plain_xml_string_without_a_file() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" length="100.0" width="3.5" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="30.0" width="3.5"/>
  </lanes>
</root>"#;
        let net = parse_network_text(xml).expect("明文 XML 字符串应能解析");
        assert_eq!(net.roads.len(), 1, "一条 <route>");
        assert_eq!(net.roads[&1].length, 100.0);
        assert_eq!(net.roads[&1].lane_num, 1);

        let with_bom = format!("\u{feff}{xml}");
        let bom_net = parse_network_text(&with_bom).expect("带 BOM 的明文同样应能解析");
        assert_eq!(bom_net.roads.len(), 1, "BOM 被剥掉，不是把 '<' 挤到非首字符");

        let with_leading_blanks = format!("  \n\t{xml}");
        let blank_net = parse_network_text(&with_leading_blanks).expect("开头有空白同样应能解析");
        assert_eq!(blank_net.roads.len(), 1, "trim_start 后才嗅探 '<'");
    }

    /// ADR-30：`<obu>` 与 `<rsu>` 的无线电属性进入 `RadioConfig`；缺省/坏值回落默认。
    ///
    /// 判据是 JAR `config.properties` 的 `NodeV2X.*` 默认值（25.0/-92.0/10.0/-100.0/6e6/200.0），
    /// 不是拿实现默认反抄；`sensitivityr` 保留原版缺 `i` 的拼写。
    #[test]
    fn radio_attrs_from_obu_and_rsu_with_defaults_and_bad_value_fallback() {
        let xml = r#"<root>
  <carInputs>
    <carInput startTime="0" endTime="10" roadNo="1" cino="1" ciName="a" volume="1" nodeId="1">
      <vehicleProperties>
        <vehicleProperty id="3" className="c" ratio="100.0%" loadOBU="true">
          <obu obuSequence="OBU1" brand="B" radius="500" status="true" phyRate="5000000.0" txPower="10.0" sensitivityr="-93.0" minSIR="12.0" noiseFloor="-101.0" interferenceDistance="180.0"/>
        </vehicleProperty>
      </vehicleProperties>
    </carInput>
    <carInput startTime="0" endTime="10" roadNo="1" cino="2" ciName="b" volume="1" nodeId="1">
      <vehicleProperties>
        <vehicleProperty id="4" className="d" ratio="100.0%" loadOBU="true">
          <obu txPower="5.0"/>
        </vehicleProperty>
      </vehicleProperties>
    </carInput>
    <carInput startTime="0" endTime="10" roadNo="1" cino="3" ciName="c" volume="1" nodeId="1">
      <vehicleProperties>
        <vehicleProperty id="5" className="e" ratio="100.0%" loadOBU="true">
          <obu txPower="NaN" sensitivityr="abc"/>
        </vehicleProperty>
      </vehicleProperties>
    </carInput>
  </carInputs>
  <rsus>
    <rsu roadNo="3" rsuNo="1" rsuName="RSU_1" location="[2996.5,1982.5]" radius="200" status="true" height="10.0" phyRate="6000000.0" txPower="23.0" sensitivityr="-91.0" minSIR="9.0" noiseFloor="-99.0" interferenceDistance="150.0"/>
  </rsus>
</root>"#;
        let net = parse_network_text(xml).expect("无线电属性 XML 应能解析");
        let full = net.car_inputs[0].vehicle_types[0].obu_radio;
        assert_eq!(
            full,
            RadioConfig {
                tx_power_dbm: 10.0,
                sensitivity_dbm: -93.0,
                min_sir_db: 12.0,
                noise_floor_dbm: -101.0,
                phy_rate_bps: 5.0e6,
                interference_distance_m: 180.0,
            }
        );
        let partial = net.car_inputs[1].vehicle_types[0].obu_radio;
        assert_eq!(partial.tx_power_dbm, 5.0, "只写 txPower 时其余字段回落默认");
        assert_eq!(partial.sensitivity_dbm, -92.0);
        assert_eq!(partial.min_sir_db, 10.0);
        assert_eq!(partial.noise_floor_dbm, -100.0);
        assert_eq!(partial.phy_rate_bps, 6.0e6);
        assert_eq!(partial.interference_distance_m, 200.0);
        let bad = net.car_inputs[2].vehicle_types[0].obu_radio;
        assert_eq!(bad, RadioConfig::default(), "NaN/非数字坏值一律回落默认");
        let rsu = net.rsu.expect("RSU 必须解析");
        assert_eq!(
            rsu.radio,
            RadioConfig {
                tx_power_dbm: 23.0,
                sensitivity_dbm: -91.0,
                min_sir_db: 9.0,
                noise_floor_dbm: -99.0,
                phy_rate_bps: 6.0e6,
                interference_distance_m: 150.0,
            }
        );
    }

    /// `phyRate` 非正（0 / 负）或非有限必须回落默认 6e6（与其他坏值同口径），
    /// 否则 PHY 时延 = 1872 / phyRate 变 +∞ 或负值 ⇒ 到达事件永不交付/时间倒流。
    #[test]
    fn radio_attrs_reject_non_positive_or_non_finite_phy_rate() {
        let xml = r#"<root><carInputs>
  <carInput startTime="0" endTime="10" roadNo="1" cino="1" ciName="a" volume="1" nodeId="1">
    <vehicleProperties><vehicleProperty id="3" className="c" ratio="100.0%" loadOBU="true">
      <obu phyRate="0" txPower="10.0"/>
    </vehicleProperty></vehicleProperties>
  </carInput>
  <carInput startTime="0" endTime="10" roadNo="1" cino="2" ciName="b" volume="1" nodeId="1">
    <vehicleProperties><vehicleProperty id="4" className="d" ratio="100.0%" loadOBU="true">
      <obu phyRate="-6000000.0"/>
    </vehicleProperty></vehicleProperties>
  </carInput>
  <carInput startTime="0" endTime="10" roadNo="1" cino="3" ciName="c" volume="1" nodeId="1">
    <vehicleProperties><vehicleProperty id="5" className="e" ratio="100.0%" loadOBU="true">
      <obu phyRate="inf" minSIR="inf"/>
    </vehicleProperty></vehicleProperties>
  </carInput>
</carInputs></root>"#;
        let net = parse_network_text(xml).expect("XML 应能解析");
        assert_eq!(
            net.car_inputs[0].vehicle_types[0].obu_radio.phy_rate_bps,
            6.0e6,
            "phyRate=0 回落默认 6e6"
        );
        assert_eq!(
            net.car_inputs[0].vehicle_types[0].obu_radio.tx_power_dbm,
            10.0,
            "同元素的好属性仍生效"
        );
        assert_eq!(
            net.car_inputs[1].vehicle_types[0].obu_radio.phy_rate_bps,
            6.0e6,
            "负 phyRate 回落默认"
        );
        let third = net.car_inputs[2].vehicle_types[0].obu_radio;
        assert_eq!(third.phy_rate_bps, 6.0e6, "inf phyRate 回落默认");
        assert_eq!(third.min_sir_db, 10.0, "inf minSIR 回落默认");
    }

    /// `<route name="...">` 的 `name` 属性必须被保留到 [`Road::name`]（原版
    /// `RdSection.name = route.getName()`）。
    ///
    /// 本路网五个 `<route name="">` 恰好全为空串，所以只测本路网无法区分
    /// 「解析并保留」与「恒空串」——这条用**带非空 name 的合成 XML** 才能区分。
    /// 期望值 `"主路A"` / `"主路B"` 是 XML 字面量原文，非实现重算。
    #[test]
    fn route_name_attribute_is_preserved_per_road() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="2" length="100.0" width="7.0" name="主路A" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" laneNum="1" length="50.0" width="3.5" name="主路B" geom="[100,0,0;150,0,0]"/>
  </routes>
</root>"#;
        let net = parse_xml(xml).expect("合成 XML 应能解析");
        assert_eq!(net.roads.len(), 2, "两条 <route> 都该入表");
        assert_eq!(net.roads[&1].name, "主路A", "roadNo=1 的 <route name>");
        assert_eq!(net.roads[&2].name, "主路B", "roadNo=2 的 <route name>");
    }

    /// 缺 `name` 属性的 `<route>` ⇒ [`Road::name`] 回落空串（不 panic、不串相邻路段的值）。
    ///
    /// 本路网是 `<route name="">` 显式空串，与「属性缺失」两条路径都该得到 `""`。
    #[test]
    fn route_name_defaults_to_empty_when_attribute_absent() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" length="100.0" width="3.5" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" laneNum="1" length="50.0" width="3.5" name="" geom="[100,0,0;150,0,0]"/>
  </routes>
</root>"#;
        let net = parse_xml(xml).expect("合成 XML 应能解析");
        assert_eq!(net.roads[&1].name, "", "缺 name 属性 ⇒ 空串");
        assert_eq!(net.roads[&2].name, "", "name=\"\" 原样空串");
    }

    // ---------------- 位置边界（`pos` 是否落在路段 `[0, length]` 上） ----------------
    //
    // 期望值直接取自源码谓词（`LaneDto.isLeftLaneChangeAllowed:117-119` 的第一道边界）：
    // 位置为负（车还在连接器里）或越过路段末端 → 两个方向都判「禁止换道」。
    // 断言只看布尔结果，不重算实现表达式。

    /// 区间两端闭、外侧开：`pos < 0` 与 `pos > length` 判越界，`0` 与 `length` 放行。
    #[test]
    fn pos_within_road_covers_closed_interval_boundaries() {
        for (pos, expect) in [
            (-0.1, false),  // 负里程：车在连接器相位（`pos<0`），源码判禁换
            (0.0, true),    // 路段起点，闭区间
            (300.0, true),  // 路段终点，闭区间
            (300.1, false), // 越过路段末端，源码判禁换
        ] {
            assert_eq!(pos_within_road(pos, 300.0), expect, "pos={pos}");
        }
    }

    /// 非有限位置（`NaN`）按「不在路段内」处理：位置不可信时不放行换道（保守方向）。
    #[test]
    fn pos_within_road_treats_nan_as_outside() {
        assert!(!pos_within_road(f64::NAN, 300.0));
    }

    // ---------------- 信号族前置事实 ----------------
    //
    // 三条事实的来源各不相同，测试也分开写，避免「合成 fixture 冒充真实分布」：
    // 1. 标签名 → 类别、`linkIndex` 属性 → 灯位号：合成最小 XML（只验证解析路径本身）。
    // 2. 本路网真实连接器/配时：**逐字**取自 `runs/highM_decoded.xml` 的
    //    `<connectors>` / `<rdConnectors>` / `<signalTimings>` 三段（属性顺序、数值一字不改），
    //    故断言里的 `(nodeId, linkIndex)` 集合是**抄自数据文件的事实**，不是实现表达式的复算。
    // 3. 真实文件整盘解析：`NET_REAL_XML=<路网.xml>` 时执行（与 `geom.rs` 的
    //    `GEOM_REAL_NET` 同构，非仿真开关故不用 `LS_` 前缀），防止第 2 条被「我们截取时的想象」污染。

    /// 本路网三段原文（`runs/highM_decoded.xml` 逐字摘录，未改任何属性）。
    const HIGHM_SIGNAL_FACTS: &str = r#"<root>
  <connectors>
    <connector nodeId="2" num="0" contpos="0.0" fromEdge="3" fromLane="1" indirect="false" keepClear="false" length="30.07" isLeft="false" leftlength="0.0" pass="false" speed="30.0" toEdge="4" toLane="1" uncontrolled="false" visibility="0.0" linkIndex="1" shape="[3080.562,1977.18][3080.561,1980.68][3110.63,1977.08][3110.63,1980.58]"/>
    <connector nodeId="2" num="0" contpos="0.0" fromEdge="3" fromLane="2" indirect="false" keepClear="false" length="30.07" isLeft="false" leftlength="0.0" pass="false" speed="30.0" toEdge="4" toLane="2" uncontrolled="false" visibility="0.0" linkIndex="2" shape="[3080.561,1980.68][3080.559,1984.18][3110.63,1980.58][3110.63,1984.08]"/>
    <connector nodeId="2" num="0" contpos="0.0" fromEdge="3" fromLane="3" indirect="false" keepClear="false" length="30.29" isLeft="false" leftlength="0.0" pass="false" speed="30.0" toEdge="4" toLane="2" uncontrolled="false" visibility="0.0" linkIndex="3" shape="[3080.559,1984.18][3080.558,1987.68][3110.63,1980.58][3110.63,1984.08]"/>
    <connector nodeId="1" num="0" contpos="0.0" fromEdge="5" fromLane="1" indirect="false" keepClear="false" length="40.27" isLeft="false" leftlength="0.0" pass="false" speed="30.0" toEdge="2" toLane="3" uncontrolled="false" visibility="0.0" linkIndex="1" shape="[2802.617,1992.756][2804.063,1995.944][2841.681,1984.32][2841.683,1987.82]"/>
    <connector nodeId="1" num="0" contpos="0.0" fromEdge="1" fromLane="1" indirect="false" keepClear="false" length="20.33" isLeft="false" leftlength="0.0" pass="false" speed="30.0" toEdge="2" toLane="1" uncontrolled="false" visibility="0.0" linkIndex="2" shape="[2821.343,1977.28][2821.36,1980.78][2841.677,1977.32][2841.679,1980.82]"/>
    <connector nodeId="1" num="0" contpos="0.0" fromEdge="1" fromLane="2" indirect="false" keepClear="false" length="20.32" isLeft="false" leftlength="0.0" pass="false" speed="30.0" toEdge="2" toLane="2" uncontrolled="false" visibility="0.0" linkIndex="3" shape="[2821.36,1980.78][2821.377,1984.28][2841.679,1980.82][2841.681,1984.32]"/>
  </connectors>
  <rdConnectors>
    <rdConnector nodeId="2" fromEdge="2" fromLane="1" length="14.01" speed="30.0" toEdge="3" toLane="1" linkIndex="1" shape="[2954.217,1977.25][2954.219,1980.75][2968.222,1977.14][2968.221,1980.64]"/>
    <rdConnector nodeId="2" fromEdge="2" fromLane="2" length="14.0" speed="30.0" toEdge="3" toLane="2" linkIndex="2" shape="[2954.219,1980.75][2954.221,1984.25][2968.221,1980.64][2968.219,1984.14]"/>
    <rdConnector nodeId="2" fromEdge="2" fromLane="3" length="14.0" speed="30.0" toEdge="3" toLane="3" linkIndex="3" shape="[2954.221,1984.25][2954.223,1987.75][2968.219,1984.14][2968.218,1987.64]"/>
  </rdConnectors>
  <signalTimings>
    <signalTiming nodeId="1" phaseNo="1" phaseName="东西" phaseState="GGG" pedPhaseState="" nxtPhaseState="2" phaseDuration="20" offset="0"/>
    <signalTiming nodeId="1" phaseNo="2" phaseName="东西" phaseState="GGG" pedPhaseState="" nxtPhaseState="1" phaseDuration="20" offset="0"/>
    <signalTiming nodeId="2" phaseNo="1" phaseName="东西" phaseState="GGG" pedPhaseState="" nxtPhaseState="2" phaseDuration="20" offset="0"/>
    <signalTiming nodeId="2" phaseNo="2" phaseName="东西" phaseState="GGG" pedPhaseState="" nxtPhaseState="1" phaseDuration="20" offset="0"/>
  </signalTimings>
</root>"#;

    /// 标签名决定类别、`linkIndex` 属性决定灯位号：两条信息必须同时落下且互不串味。
    ///
    /// 期望值来自测试内 XML 字面量（`linkIndex="2"` / `linkIndex="3"`），不重算实现表达式。
    #[test]
    fn parse_connector_records_link_index_and_kind() {
        let xml = r#"<root>
  <connectors>
    <connector nodeId="7" num="0" fromEdge="1" fromLane="1" toEdge="2" toLane="1" length="20.5" speed="30.0" linkIndex="2"/>
  </connectors>
  <rdConnectors>
    <rdConnector nodeId="8" fromEdge="2" fromLane="1" toEdge="3" toLane="1" length="14.0" speed="30.0" linkIndex="3"/>
  </rdConnectors>
</root>"#;
        let net = parse_xml(xml).expect("合成 XML 应能解析");
        assert_eq!(net.connectors.len(), 2, "两个连接器都该入表：{:?}", net.connectors);

        let c = net.connectors.iter().find(|c| c.from_edge == 1).expect("普通连接器");
        assert_eq!(c.node_id, 7);
        assert_eq!(c.link_index, 2, "<connector linkIndex=\"2\"> 的灯位号");
        assert_eq!(c.kind, ConnKind::Connection, "<connector> ⇒ ConnKind::Connection");

        let r = net.connectors.iter().find(|c| c.from_edge == 2).expect("匝道连接器");
        assert_eq!(r.node_id, 8);
        assert_eq!(r.link_index, 3, "<rdConnector linkIndex=\"3\"> 的灯位号");
        assert_eq!(r.kind, ConnKind::RdConnector, "<rdConnector> ⇒ ConnKind::RdConnector");
    }

    /// 本路网事实：6 条 `Connection` 的 `(node_id, link_index)` 是上面 `<connectors>` 段
    /// 逐条读出的六个坐标；3 条 `RdConnector`（`from_edge=2 → to_edge=3`）自成一类。
    #[test]
    fn highm_connectors_expose_link_index_and_kind() {
        let net = parse_xml(HIGHM_SIGNAL_FACTS).expect("本路网三段原文应能解析");

        let mut connections: Vec<(i32, i32)> = net.connectors.iter()
            .filter(|c| c.kind == ConnKind::Connection)
            .map(|c| (c.node_id, c.link_index))
            .collect();
        connections.sort_unstable();
        // 期望值 = 逐字抄自 `<connectors>` 段的六个 (nodeId, linkIndex) 属性对
        assert_eq!(
            connections,
            vec![(1, 1), (1, 2), (1, 3), (2, 1), (2, 2), (2, 3)],
            "<connectors> 六条的 (nodeId, linkIndex)"
        );

        let rd: Vec<&Connector> = net.connectors.iter()
            .filter(|c| c.kind == ConnKind::RdConnector)
            .collect();
        assert_eq!(rd.len(), 3, "<rdConnectors> 三条");
        for c in &rd {
            assert_eq!((c.from_edge, c.to_edge), (2, 3), "匝道连接器 2→3：{c:?}");
        }
        let mut rd_links: Vec<i32> = rd.iter().map(|c| c.link_index).collect();
        rd_links.sort_unstable();
        assert_eq!(rd_links, vec![1, 2, 3], "<rdConnector> 的 linkIndex 1..3");
        assert_eq!(net.connectors.len(), 9, "6 + 3 全部入表");
    }

    /// 4 条 `<signalTiming>` 的配时：`offset` 全 0、`phaseDuration` 全 20 且是**整数**。
    ///
    /// `20` 是 `i32` 而非 `20.0`：`let d: i32 = p.duration` 由类型系统强制，
    /// 值则取自 `<signalTiming phaseDuration="20">` 字面量。
    #[test]
    fn signal_phase_records_offset_and_int_duration() {
        let net = parse_xml(HIGHM_SIGNAL_FACTS).expect("本路网三段原文应能解析");
        assert_eq!(net.signal_phases.len(), 4, "<signalTimings> 四条");
        for p in &net.signal_phases {
            let duration: i32 = p.duration;
            assert_eq!(duration, 20, "phaseDuration=\"20\" → 20 秒，相位 {p:?}");
            assert_eq!(p.offset, 0, "offset=\"0\" → 0，相位 {p:?}");
            assert_eq!(p.phase_state, "GGG");
        }
        let mut keys: Vec<(i32, i32)> = net.signal_phases.iter()
            .map(|p| (p.node_id, p.phase_no)).collect();
        keys.sort_unstable();
        assert_eq!(keys, vec![(1, 1), (1, 2), (2, 1), (2, 2)]);
    }

    /// 证伪：缺 `linkIndex` / 值不可转整数 / 配时字段坏值 ⇒ 回落默认值，不 panic、不误判类别。
    ///
    /// 默认值的语义是「无灯位」（`link_index = 0`），由信号层对 `<= 0` 一律不解析灯色兜住。
    #[test]
    fn connector_and_signal_timing_fall_back_on_missing_or_malformed_values() {
        let xml = r#"<root>
  <connectors>
    <connector nodeId="1" fromEdge="1" fromLane="1" toEdge="2" toLane="1" length="10.0" speed="30.0"/>
    <connector nodeId="1" fromEdge="2" fromLane="1" toEdge="2" toLane="1" length="10.0" speed="30.0" linkIndex="abc"/>
    <connector nodeId="1" fromEdge="3" fromLane="1" toEdge="2" toLane="1" length="10.0" speed="30.0" linkIndex="-4"/>
    <rdConnector nodeId="1" fromEdge="4" fromLane="1" toEdge="2" toLane="1" length="10.0" speed="30.0"/>
  </connectors>
  <signalTimings>
    <signalTiming nodeId="1" phaseNo="1" phaseState="GGG" nxtPhaseState="2" phaseDuration="20.5"/>
    <signalTiming nodeId="1" phaseNo="2" phaseState="GGG" nxtPhaseState="1" phaseDuration="7" offset="3"/>
  </signalTimings>
</root>"#;
        let net = parse_xml(xml).expect("坏值不应导致解析失败");
        assert_eq!(net.connectors.len(), 4);

        let by_edge = |e: i32| net.connectors.iter().find(|c| c.from_edge == e).expect("该边有连接器");
        assert_eq!(by_edge(1).link_index, 0, "缺 linkIndex ⇒ 0（无灯位）");
        assert_eq!(by_edge(1).kind, ConnKind::Connection);
        assert_eq!(by_edge(2).link_index, 0, "linkIndex=\"abc\" ⇒ 0");
        assert_eq!(by_edge(3).link_index, -4, "非正灯位号原样保留，交由信号层按 <=0 忽略");
        assert_eq!(by_edge(4).link_index, 0, "<rdConnector> 缺 linkIndex ⇒ 0");
        assert_eq!(by_edge(4).kind, ConnKind::RdConnector);

        let p1 = net.signal_phases.iter().find(|p| p.phase_no == 1).expect("相位 1");
        assert_eq!(p1.duration, 0, "phaseDuration=\"20.5\" 非整数 ⇒ 回落 0");
        assert_eq!(p1.offset, 0, "缺 offset ⇒ 0");
        let p2 = net.signal_phases.iter().find(|p| p.phase_no == 2).expect("相位 2");
        assert_eq!(p2.duration, 7);
        assert_eq!(p2.offset, 3);
    }

    /// 验收 1（AC1）：内联 3 点 XML ⇒ 3 条 [`CapturePointSpec`] 的**六个字段逐项相等**。
    ///
    /// 期望值**逐字抄自 XML 属性字面量**（不是实现表达式的复算）；
    /// 第三条故意写成 `<capturePoint …></capturePoint>`（非自闭合）以同时覆盖
    /// `Event::Start` 与 `Event::Empty` 两条 arm —— 两者共用一个 match 分支。
    /// 属性名出处：`DataCapturePointService.java:315-320`。
    #[test]
    fn capture_point_specs_are_parsed_field_by_field() {
        let xml = r#"<root>
  <dataCapturePoints>
    <capturePoint roadNo="1" laneNo="1" dcNo="7" dcName="采集点7" location="50.0" nodeId="3"/>
    <capturePoint roadNo="1" laneNo="1" dcNo="8" dcName="采集点8" location="150.5" nodeId="3"/>
    <capturePoint roadNo="1" laneNo="2" dcNo="9" dcName="采集点9" location="100.0" nodeId="4"></capturePoint>
  </dataCapturePoints>
</root>"#;
        let net = parse_xml(xml).expect("合成 XML 应能解析");
        assert_eq!(net.capture_points.len(), 3, "三条 <capturePoint> 都该入表");

        // 六字段逐项核对：漏读 nodeId、把 laneNo 读成 dcNo 都会在此变红。
        let expect: [(i32, &str, f64, i32, i32, i32); 3] = [
            (7, "采集点7", 50.0, 3, 1, 1),
            (8, "采集点8", 150.5, 3, 1, 1),
            (9, "采集点9", 100.0, 4, 1, 2),
        ];
        for (spec, (dc_no, dc_name, location, node_id, road_no, lane_no)) in
            net.capture_points.iter().zip(expect)
        {
            assert_eq!(spec.dc_no, dc_no, "dcNo（自闭合与显式闭合各一条）");
            assert_eq!(spec.dc_name, dc_name, "dcName 逐字（含 UTF-8）");
            assert_eq!(spec.location, location, "location");
            assert_eq!(spec.node_id, node_id, "nodeId");
            assert_eq!(spec.road_no, road_no, "roadNo");
            assert_eq!(spec.lane_no, lane_no, "laneNo（不是 dcNo）");
        }
    }

    /// 验收 2（AC2，前半）：无 `<dataCapturePoints>` 段的 XML ⇒ `capture_points` 为空。
    ///
    /// 默认路网就是这一支（G1 护栏：表恒空 ⇒ `sample()` 立即返回）。
    #[test]
    fn absent_data_capture_points_section_leaves_capture_points_empty() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" length="100.0" width="3.5" geom="[0,0,0;100,0,0]"/>
  </routes>
</root>"#;
        let net = parse_xml(xml).expect("无采集点段应能照常解析");
        assert_eq!(net.roads.len(), 1, "前置：路网本身正常");
        assert!(net.capture_points.is_empty(), "无 <dataCapturePoints> ⇒ 空 vec");
    }

    /// 验收 2（AC2，后半）：缺 `dcNo` / `location="abc"` ⇒ 该条按既有 `attr_*` 纪律
    /// **回落默认值、不 panic**，且不影响其它条。
    ///
    /// 默认值是票面写死的 `0` / `0.0`（不是「跳过该条」）：原版
    /// `DataCapturePointService.readDataCapturePoints` 无条件 `add`（`:322`）⇒ 坏属性的点
    /// 照样进表，本实现只在取值上回落。
    ///
    /// 同时锁定**非致命诊断**（`PROJECT_REFERENCE.md` §4 #50）：每条有坏属性的采集点产出
    /// **一行** `[net-warn] capturePoint[<序号>] …`，点名缺失/非法的属性；属性全好的采集点
    /// 零输出。诊断流由 `parse_xml_with_diag` 注入 ⇒ 断言的是**生产同一条代码路径**。
    #[test]
    fn malformed_capture_point_attributes_fall_back_without_panic() {
        let xml = r#"<root>
  <dataCapturePoints>
    <capturePoint roadNo="2" laneNo="1" dcName="缺编号" location="10.0" nodeId="5"/>
    <capturePoint roadNo="2" laneNo="1" dcNo="11" dcName="坏位置" location="abc" nodeId="5"/>
    <capturePoint roadNo="2" laneNo="1" dcNo="12" dcName="全坏" location="NaN-ish" nodeId="x"/>
  </dataCapturePoints>
</root>"#;
        let mut diag_buf: Vec<u8> = Vec::new();
        let net = parse_xml_with_diag(xml, &mut diag_buf).expect("坏属性不得导致解析失败");
        assert_eq!(net.capture_points.len(), 3, "坏属性的点仍入表（原版无条件 add）");

        assert_eq!(net.capture_points[0].dc_no, 0, "缺 dcNo ⇒ 0");
        assert_eq!(net.capture_points[0].location, 10.0, "同条其它字段不受影响");
        assert_eq!(net.capture_points[0].dc_name, "缺编号");

        assert_eq!(net.capture_points[1].dc_no, 11, "坏 location 不影响 dcNo");
        assert_eq!(net.capture_points[1].location, 0.0, "location=\"abc\" ⇒ 0.0");

        assert_eq!(net.capture_points[2].dc_no, 12, "nodeId 坏值不影响 dcNo");
        assert_eq!(net.capture_points[2].location, 0.0, "location 非数字 ⇒ 0.0");
        assert_eq!(net.capture_points[2].node_id, 0, "nodeId=\"x\" ⇒ 0");

        // ---- 非致命诊断（§4 #50）：一行一条采集点、点名坏属性、不误报好属性 ----
        let diag = String::from_utf8(diag_buf).expect("诊断行是 UTF-8");
        let lines: Vec<&str> = diag.lines().collect();
        assert_eq!(lines.len(), 3, "三条采集点各一行诊断，实得：{diag:?}");
        let has = |i: usize, needle: &str| {
            assert!(lines[i].contains(needle), "lines[{i}] 缺 {needle:?}：{:?}", lines[i]);
        };
        let lacks = |i: usize, needle: &str| {
            assert!(!lines[i].contains(needle), "lines[{i}] 误报 {needle:?}：{:?}", lines[i]);
        };
        has(0, "[net-warn] capturePoint[0] "); // 统一前缀 + 采集点序号（0 起的 XML 序）
        has(0, "dcNo 缺失");
        lacks(0, "location"); // 该条其它属性是好的
        lacks(0, "nodeId");
        has(1, "[net-warn] capturePoint[1] ");
        has(1, "location=\"abc\" 非法"); // 坏值要带原文
        lacks(1, "dcNo"); // dcNo=11 是好的
        has(2, "[net-warn] capturePoint[2] ");
        has(2, "location=\"NaN-ish\" 非法"); // 同一行多个坏属性都要点名
        has(2, "nodeId=\"x\" 非法");

        // 反向：属性全好 ⇒ **零**诊断（否则等于每次加载都刷屏）。
        let mut clean: Vec<u8> = Vec::new();
        parse_xml_with_diag(r#"<root><dataCapturePoints><capturePoint roadNo="1" laneNo="1" dcNo="1" dcName="ok" location="10.0" nodeId="1"/></dataCapturePoints></root>"#, &mut clean)
            .expect("正常属性应能解析");
        assert!(
            clean.is_empty(),
            "六个属性全好 ⇒ 不得有诊断，实得：{:?}",
            String::from_utf8_lossy(&clean)
        );
    }

    /// 验收 8（AC8）：`id_list()` **升序**，且**两种 XML 插入序**（`17` 先 / `5` 先）
    /// 解析出的两份表 ⇒ `id_list()` **逐字相同**。
    ///
    /// 这是 IC2c 的单元级判据：本实现裁定升序（`CONSENSUS.md` §2.3 (b′)、
    /// 与 `road_api` 的 `getEdgeIdList` 同一处分），**不依赖 HashMap 桶序**。
    #[test]
    fn capture_point_id_list_is_ascending_and_independent_of_xml_order() {
        let xml_17_first = r#"<root>
  <dataCapturePoints>
    <capturePoint roadNo="1" laneNo="1" dcNo="17" dcName="a" location="10.0" nodeId="1"/>
    <capturePoint roadNo="1" laneNo="1" dcNo="5" dcName="b" location="20.0" nodeId="1"/>
  </dataCapturePoints>
</root>"#;
        let xml_5_first = r#"<root>
  <dataCapturePoints>
    <capturePoint roadNo="1" laneNo="1" dcNo="5" dcName="b" location="20.0" nodeId="1"/>
    <capturePoint roadNo="1" laneNo="1" dcNo="17" dcName="a" location="10.0" nodeId="1"/>
  </dataCapturePoints>
</root>"#;

        let ids = |xml: &str| {
            let net = parse_xml(xml).expect("合成 XML 应能解析");
            let mut table = crate::detector::DetectorTable::default();
            table.rebuild(&net);
            table.id_list()
        };

        assert_eq!(ids(xml_17_first), vec![5, 17], "id_list() 升序（不是插入序）");
        assert_eq!(ids(xml_5_first), vec![5, 17], "id_list() 升序");
        assert_eq!(
            ids(xml_17_first),
            ids(xml_5_first),
            "两种插入序必须给出逐字相同的 id 列表"
        );
    }

    /// 真实文件整盘解析（**默认跳过**）：`NET_REAL_XML=<路网.xml>` 时执行。
    /// 上面那条用的是我们摘录的片段，这条用原始 base64 包装文件走完整 `load_network` 路径，
    /// 保证「片段摘录」没有替真实数据说话。
    #[test]
    fn real_network_connector_signal_facts_match_sample() {
        let Ok(path) = std::env::var("NET_REAL_XML") else { return };
        let text = std::fs::read_to_string(&path).expect("读路网文件");
        let net = parse_network_text(&text).expect("路网可解析");

        let connections: Vec<(i32, i32)> = {
            let mut v: Vec<(i32, i32)> = net.connectors.iter()
                .filter(|c| c.kind == ConnKind::Connection)
                .map(|c| (c.node_id, c.link_index))
                .collect();
            v.sort_unstable();
            v
        };
        assert_eq!(connections, vec![(1, 1), (1, 2), (1, 3), (2, 1), (2, 2), (2, 3)]);

        let rd: Vec<&Connector> = net.connectors.iter()
            .filter(|c| c.kind == ConnKind::RdConnector)
            .collect();
        assert_eq!(rd.len(), 3, "真实路网 3 条 rdConnector");
        assert!(rd.iter().all(|c| (c.from_edge, c.to_edge) == (2, 3)));

        assert_eq!(net.signal_phases.len(), 4);
        assert!(net.signal_phases.iter().all(|p| p.duration == 20 && p.offset == 0));
        eprintln!(
            "[network] 真实路网信号前置事实：{} Connection + {} RdConnector，{} 条配时",
            connections.len(), rd.len(), net.signal_phases.len()
        );
    }

    // ---------------- 车道所属节点编号（`<lane nodeId>`） ----------------
    //
    // 队列结果只覆盖 `node_id != 0` 的车道（源码事实 `VehicleStatistics.java:388`）。
    // 期望值全部是 XML **属性字面量**，不是实现重算。
    // 节点号是 `LaneInfo` 的字段（不再是 `Network` 上的侧表）⇒ 下列断言一律读字段，
    // 「有没有写进车道」与「值对不对」是同一次读取，不再有两套口径。

    /// `<lane nodeId="…">` 的三类取值：正常 / 显式 0 / 坏值；缺属性 ⇒ 0；无该车道 ⇒ 无车道可读。
    ///
    /// 可失败性：不解析该属性（恒 0）⇒ 第 1 条断言红；坏值走 `unwrap` ⇒ 本用例 panic ⇒ 红；
    /// 把「车道号」当键（错位一行）⇒ 各条断言交叉红。
    #[test]
    fn node_id_is_parsed_from_the_lane_attribute() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="2" length="100.0" width="7.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" laneNum="1" length="50.0" width="3.5" geom="[100,0,0;150,0,0]"/>
    <route roadNo="3" laneNum="1" length="50.0" width="3.5" geom="[150,0,0;200,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" nodeId="3" speed="30.0" width="3.5"/>
    <lane roadsegId="1" laneNo="2" nodeId="0" speed="30.0" width="3.5"/>
    <lane roadsegId="2" laneNo="1" nodeId="x" speed="30.0" width="3.5"/>
    <lane roadsegId="3" laneNo="1" speed="30.0" width="3.5"/>
  </lanes>
</root>"#;
        let net = parse_xml(xml).expect("合成 XML 应能解析");
        assert_eq!(net.roads[&1].lane(1).expect("车道 1").node_id, 3, "nodeId=\"3\" 必须原样保留");
        assert_eq!(net.roads[&1].lane(2).expect("车道 2").node_id, 0, "显式 nodeId=\"0\" ⇒ 0");
        assert_eq!(net.roads[&2].lane(1).expect("车道 1").node_id, 0, "坏值 nodeId=\"x\" ⇒ 0（不 panic）");
        assert_eq!(net.roads[&3].lane(1).expect("车道 1").node_id, 0, "缺 nodeId 属性 ⇒ 0");
        assert!(net.roads[&1].lane(9).is_none(), "不存在的车道读不到字段（旧侧表缺键兜底 0 的等价形态）");
    }

    /// 解析**完备性**（字段口径）：凡来自 `<lane>` 元素的车道，都必须
    /// 以 `(路段, 车道, 节点号)` 三元组原样出现在 `road.lanes` 里 —— 这条断言是「构造路径漏写
    /// 节点号 ⇒ 队列文件静默少行」的守卫。
    ///
    /// 加字段把「整条漏写」变成了编译错误（字段化的收益）；本用例补的是编译期管不到的另一半：
    /// 字段**写了但写错位置/写错值**（抄了别的属性、或构造路径给错兜底值）。
    ///
    /// 可失败性：`"lane"` 臂不解析 `nodeId`（恒 0）⇒ ①的三元组集合少值 ⇒ 红；
    /// 属性名抄错（例如读 `laneNo`）⇒ ①交叉红；值写错（`...unwrap_or(1)`）⇒ ①③红。
    #[test]
    fn every_parsed_lane_has_a_node_id() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="2" length="100.0" width="7.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" laneNum="3" length="50.0" width="10.5" geom="[100,0,0;150,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" nodeId="3" speed="30.0" width="3.5"/>
    <lane roadsegId="1" laneNo="2" nodeId="0" speed="30.0" width="3.5"/>
    <lane roadsegId="2" laneNo="1" nodeId="2" speed="30.0" width="3.5"/>
    <lane roadsegId="2" laneNo="2" speed="30.0" width="3.5"/>
    <lane roadsegId="2" laneNo="3" nodeId="2" speed="30.0" width="3.5"/>
  </lanes>
</root>"#;
        let net = parse_xml(xml).expect("合成 XML 应能解析");

        // ① 三元组集合 == XML 里 5 个 `<lane>` 的 (roadsegId, laneNo, nodeId) 字面量
        //    （含缺 nodeId 属性的那条 ⇒ 0）
        let mut triples: Vec<(i32, i32, i32)> = net
            .roads
            .iter()
            .flat_map(|(edge, road)| road.lanes.iter().map(move |l| (*edge, l.no, l.node_id)))
            .collect();
        triples.sort_unstable();
        assert_eq!(
            triples,
            vec![(1, 1, 3), (1, 2, 0), (2, 1, 2), (2, 2, 0), (2, 3, 2)],
            "每条 `<lane>` 元素都必须在车道表里留下它的节点号"
        );

        // ② 反查：解析进 `road.lanes` 的车道一条都不能少（覆盖两处构造点的回路）
        let mut parsed = 0usize;
        for road in net.roads.values() {
            for lane in &road.lanes {
                // 字段存在性已由编译器保证 ⇒ 这里守的是「这条车道确实走了 `<lane>` 路径」：
                // 兜底合成路径的节点号恒 0，而本 XML 有 3 条非 0 ⇒ 真走兜底会在此红。
                let _ = lane.node_id;
                parsed += 1;
            }
        }
        assert_eq!(parsed, 5, "前提：两路共 5 条车道（road1×2 + road2×3）");

        // ③ 值也逐条对（缺 nodeId 属性那条必须是 0，不是「随便一个数」）
        assert_eq!(net.roads[&1].lane(1).expect("车道").node_id, 3);
        assert_eq!(net.roads[&1].lane(2).expect("车道").node_id, 0);
        assert_eq!(net.roads[&2].lane(2).expect("车道").node_id, 0, "缺 nodeId 属性 ⇒ 0");
        assert_eq!(net.roads[&2].lane(3).expect("车道").node_id, 2);
    }

    /// AC8：**无 `<lane>` 元素**的兜底构造路径 ⇒ 全 0（队列文件只有表头）。
    ///
    /// 本路网走的是「有 `<lane>`」的主路径，故必须用合成 XML 覆盖兜底路径
    /// （`parse_xml` 回填段的 `road.lanes.is_empty()` 分支）。
    ///
    /// **前提事实（实测）**：无 `<lane>` 时 `lane_widths` 也为空，
    /// 兜底分支的 `lane_numbers.zip(lane_widths)` 因此长度 0 ⇒ `road.lanes` 仍为空表。
    /// ⇒ 兜底路径「全 0」的表现形态是「每条车道号都读不到车道对象」，与旧侧表「缺键」同形。
    ///
    /// 可失败性：兜底路径凭空给出节点号（例如按路号猜）⇒ 红。
    #[test]
    fn node_id_is_zero_without_lane_elements() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="2" length="100.0" width="7.0" geom="[0,0,0;100,0,0]"/>
  </routes>
</root>"#;
        let net = parse_xml(xml).expect("合成 XML 应能解析");
        assert_eq!(net.roads[&1].lane_numbers, vec![1, 2], "前提：兜底路径造出了 2 条车道");
        for lane in [1, 2] {
            assert!(
                net.roads[&1].lane(lane).is_none(),
                "无 <lane> 元素 ⇒ 车道 {lane} 没有车道对象可携带节点号"
            );
            assert_eq!(
                net.roads[&1].lane(lane).map_or(0, |l| l.node_id),
                0,
                "无 <lane> 元素 ⇒ 车道 {lane} 的节点编号必须为 0"
            );
        }
    }

    /// 兜底合成分支**真的产出车道**时的节点号：全 0。
    ///
    /// 触发条件是「有 `<lane>` 元素但条数 ≠ `<route laneNum>`」：`road.lane_widths` 被重填成
    /// `[3.5; lane_num]`、`lane_numbers` 被重填成 `1..=lane_num`，而 `lane_infos` 因条数不符被
    /// **整批丢弃** ⇒ 走 `road.lanes.is_empty()` 的合成分支。
    ///
    /// **这是字段化唯一的可观测行为差异**（见证据文件的「已知差异」）：旧侧表在这种畸形输入下
    /// 仍保留已解析的 `nodeId`（键是真实 `laneNo`），字段化后车道对象整批重建 ⇒ 节点号归 0。
    /// 本实现假定的输入契约是「`<lane>` 条数 == `laneNum`」（原始工具产出即如此；真实路网与
    /// 5 份语料全部满足，G1 逐字节同哈希为证），故差异只落在畸形路网上。
    /// 此用例把它**钉成显式契约**，防静默漂移。
    ///
    /// 可失败性：兜底分支凭空给节点号（`node_id: 1`）⇒ 第 2 条断言红；
    /// 把被丢弃的 infos 重新接回来（恢复旧侧表语义）⇒ 第 3 条「不携带」断言红 ——
    /// 该差异一旦消失必须同步改本用例。
    #[test]
    fn fallback_lanes_do_not_carry_parsed_node_ids() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="3" length="100.0" width="10.5" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" nodeId="5" speed="30.0" width="3.5"/>
    <lane roadsegId="1" laneNo="2" nodeId="5" speed="30.0" width="3.5"/>
  </lanes>
</root>"#;
        let net = parse_xml(xml).expect("合成 XML 应能解析");
        let road = &net.roads[&1];
        // 前提：`laneNum=3` 但只有 2 条 `<lane>` ⇒ 走合成分支
        assert_eq!(road.lanes.len(), 3, "前提：合成分支产出 laneNum 条车道");
        assert_eq!(
            road.lanes.iter().map(|l| l.no).collect::<Vec<_>>(),
            vec![1, 2, 3],
            "前提：合成分支按车道号顺序建表"
        );
        assert!(
            road.lanes.iter().all(|l| l.node_id == 0),
            "合成分支没有 `<lane>` 可信 ⇒ 节点号一律 0"
        );
        assert_eq!(
            road.lane(1).expect("车道 1").node_id,
            0,
            "已知差异：旧侧表在这种畸形输入下会保留 nodeId=5，字段化后归 0（差异显式钉住）"
        );
    }

    /// 真实路网（**默认跳过**，设 `NET_REAL_NET=<路网.xml>` 时执行）：本路网 11 条车道里    /// **恰好 9 条** `node_id != 0`，集合逐条等于票面 AC1 的清单，且 `(4,1)`/`(4,2)` 为 0
    /// —— 这两条不产队列行的**唯一理由**就是节点编号为 0。
    ///
    /// 期望值是 `runs/highM_decoded.xml` 的 `<lane nodeId>` 属性**逐字摘录**
    /// （road1=1、road2=2、road3=2、road4=0、road5=1），不是实现重算。
    #[test]
    fn real_network_lane_node_id_set_matches_the_ticket() {
        let Ok(path) = std::env::var("NET_REAL_NET") else { return };
        let text = std::fs::read_to_string(&path).expect("读路网文件");
        let net = parse_network_text(&text).expect("路网可解析");
        let all: Vec<(i32, i32)> = net
            .roads
            .iter()
            .flat_map(|(edge, road)| road.lanes.iter().map(move |l| (*edge, l.no)))
            .collect();
        let mut signalized: Vec<(i32, i32)> = net
            .roads
            .iter()
            .flat_map(|(edge, road)| {
                road.lanes.iter().filter(|l| l.node_id != 0).map(move |l| (*edge, l.no))
            })
            .collect();
        signalized.sort_unstable();
        assert_eq!(
            signalized,
            vec![(1, 1), (1, 2), (2, 1), (2, 2), (2, 3), (3, 1), (3, 2), (3, 3), (5, 1)],
            "本路网恰 9 条信控车道（road1×2 + road2×3 + road3×3 + road5×1）"
        );
        assert_eq!(all.len(), 11, "路网共 11 条车道（含 road4 两条）");
        assert_eq!(net.roads[&4].lane(1).expect("车道").node_id, 0, "road4 lane1 的 nodeId=0 ⇒ 不产队列行");
        assert_eq!(net.roads[&4].lane(2).expect("车道").node_id, 0, "road4 lane2 的 nodeId=0 ⇒ 不产队列行");
        assert_eq!(net.roads[&1].lane(1).expect("车道").node_id, 1);
        assert_eq!(net.roads[&2].lane(3).expect("车道").node_id, 2);
        assert_eq!(net.roads[&5].lane(1).expect("车道").node_id, 1);
    }

    // ---------------- 道路长度口径（`Road.length` = `<route geom>` 几何折线长） ----------------
    //
    // 源码依据 `simulation/car/sprite/Road.java:86-105`（`calculateSegmentProperties`）：
    // 原版构造路网时逐段 `p1.distance(p2)` 累加，末行 `this.length = totalLength`（`:104`）
    // ⇒ 原版 `Road.length` 是**几何值**，与 XML 的 `length` 属性无关。
    //
    // **真护栏落点在本解析层**（`parse_xml` / `parse_xml_with_diag`）：`lane_api` 的
    // `highm_lane_net` 是手搓 `Road` 字面量、绕过 parser ⇒ 把口径改回属性值它仍然绿，
    // 不能当护栏（spec §4-D3）。下面三条断言里的期望值全部由 `<route geom>` 顶点
    // **独立手算**（`hypot`），不读实现返回值。

    /// A1：本路网 road1 / road5 的 `<route>` 原文逐字摘录（`runs/highM_decoded.xml`）。
    ///
    /// 属性 `length` 与 `geom` 一字不改；几何长由 `geom` 手算：
    /// - road1：`hypot(2821.36-2612.13, 1980.78-1981.81)` = `209.232535…`（属性 `209.24`，差 `0.007465`）
    /// - road5：`hypot(2803.34-2666.74, 1994.35-2056.33)` = `150.0036013…`（属性 `150.0`，**几何更大**）
    ///
    /// 可失败性：把 `length` 退回属性值 ⇒ 第 1/4 条红；累加时只取首尾直线距离 ⇒ road5 的
    /// `+0.0036` 方向断言仍绿但 road1 差 > 1e-6 ⇒ 红（本路网是单段直线，故主要靠数值锁）；
    /// 把位移做成「属性 − 几何」的负号 ⇒ road5 的方向断言红。
    #[test]
    fn parsed_road_length_is_the_geom_polyline_length() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="2" length="209.24" width="7.0" geom="[2612.13,1981.81,0;2821.36,1980.78,0]"/>
    <route roadNo="5" laneNum="1" length="150.0" width="3.5" geom="[2666.74,2056.33,0;2803.34,1994.35,0]"/>
  </routes>
</root>"#;
        let net = parse_xml(xml).expect("本路网两条 <route> 原文应能解析");
        assert_eq!(net.roads.len(), 2, "两条 <route> 都该入表");

        // road1：几何长 209.232535，属性 209.24（旧口径），差 0.007465 m
        let road1 = &net.roads[&1];
        assert!(
            (road1.length - 209.232535).abs() < 1e-6,
            "road1 的 Road.length 必须是 <route geom> 折线长 209.232535，实际 {}",
            road1.length
        );
        assert!(
            (road1.length - 209.24).abs() > 1e-3,
            "road1 的 Road.length 不得等于 XML 属性 209.24（旧口径），实际 {}",
            road1.length
        );
        // F4 量级断言：口径位移是**毫米级**。出现米级（≥ 1 m）⇒ 改错地方。
        let d1 = (209.24_f64 - road1.length).abs();
        assert!(
            (d1 - 0.007465).abs() < 1e-4,
            "road1 口径位移必须在毫米级 0.007465 m（±1e-4），实际 {d1}"
        );

        // road5：几何长比属性值**大** 0.0036013 m（方向断言，防符号反）
        let road5 = &net.roads[&5];
        assert!(
            (road5.length - 150.0036013).abs() < 1e-4,
            "road5 的 Road.length 必须是折线长 150.0036013，实际 {}",
            road5.length
        );
        assert!(
            road5.length > 150.0,
            "road5 的几何长必须**大于**属性值 150.0（得到 149.996… ⇒ 符号反了），实际 {}",
            road5.length
        );
        let d5 = road5.length - 150.0;
        assert!(
            (d5 - 0.0036013).abs() < 1e-4,
            "road5 口径位移必须是 +0.0036013 m（±1e-4），实际 {d5}"
        );
    }

    /// A3 / F1：退化几何（两点重合 ⇒ 几何长 `0.0`）⇒ **回落属性值** + `[net-warn]` 诊断。
    ///
    /// 三条禁止：① 静默留 `0.0`（下游 `road.length − pos`、`pos.clamp(0, length)`、zipper
    /// 的余量全假定正长度）；② 丢路段（协议面会误报「路段不存在」，比回落更糟）；
    /// ③ 走别的输出通道（诊断必须与坏采集点共用 `parse_xml_with_diag` 的生产路径）。
    ///
    /// 可失败性：把回落值写成 `0.0` ⇒ 第 1 条断言红；不产诊断 ⇒ 第 3 条红；
    /// 把几何长塞进准入门槛 ⇒ 第 1 条（路段仍在表里）红。
    #[test]
    fn zero_length_geometry_falls_back_to_attribute_length_with_warning() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" length="100.0" width="3.5" geom="[0,0,0;0,0,0]"/>
    <route roadNo="2" laneNum="1" length="80.0" width="3.5" geom="[10,10,0;40,50,0]"/>
  </routes>
</root>"#;
        let mut diag_buf: Vec<u8> = Vec::new();
        let net = parse_xml_with_diag(xml, &mut diag_buf).expect("退化几何不得导致解析失败");

        // ① 退化路段仍入网，长度回落属性值（不是 0.0）
        let road = net.roads.get(&1).expect("退化几何的路段仍必须入网（不得丢路段）");
        assert_eq!(
            road.length, 100.0,
            "几何长 0 ⇒ 回落 XML length 属性 100.0（不得静默 0）"
        );
        // ② 同批正常路段不受影响：`(10,10)→(40,50)` = 50 m，属性写 80.0 ⇒ 取的是几何长
        assert!(
            (net.roads[&2].length - 50.0).abs() < 1e-12,
            "正常路段仍取几何长（(10,10)→(40,50) = 50 m），实际 {}",
            net.roads[&2].length
        );

        // ③ 非静默：恰好一行可辨识诊断，点名路段号与回落值
        let diag = String::from_utf8(diag_buf).expect("诊断行是 UTF-8");
        let lines: Vec<&str> = diag.lines().collect();
        assert_eq!(lines.len(), 1, "只有退化那条产诊断，实得：{diag:?}");
        assert!(
            lines[0].starts_with("[net-warn] route[1] "),
            "前缀必须可辨识（不得与坏采集点的 `capturePoint[…]` 串味）：{:?}",
            lines[0]
        );
        assert!(
            lines[0].contains("100"),
            "诊断要点名回落到的属性值 100：{:?}",
            lines[0]
        );
    }

    /// A3 / F2：`points.len() < 2`（单点 / 缺 `geom`）⇒ 路段**不入网**，解析不报错不 panic。
    ///
    /// 准入门槛语义**不变**：属性 `length > 0` 与 `points.len() >= 2` 仍是入网条件
    /// （spec §4-D2：门槛是「XML 路段声明完整性判据」，与里程口径无关）。
    ///
    /// 可失败性：把 `points.len() >= 2` 从准入 `if` 里删掉 ⇒ 前两条断言红；
    /// 把几何长塞进准入 ⇒ 与 `zero_length_geometry_…` 的第 1 条断言交叉红。
    #[test]
    fn route_without_polyline_geometry_is_not_admitted() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" length="100.0" width="3.5" geom="[5,5,0]"/>
    <route roadNo="2" laneNum="1" length="100.0" width="3.5"/>
    <route roadNo="3" laneNum="1" length="100.0" width="3.5" geom="[0,0,0;30,40,0]"/>
  </routes>
</root>"#;
        let net = parse_xml(xml).expect("缺几何不得导致解析失败");
        assert!(!net.roads.contains_key(&1), "单点 geom ⇒ 不构成折线 ⇒ 路段不入网");
        assert!(!net.roads.contains_key(&2), "缺 geom 属性 ⇒ 路段不入网");
        let road = net.roads.get(&3).expect("合法路段仍入网（前提）");
        assert!(
            (road.length - 50.0).abs() < 1e-12,
            "合法路段的几何长按 30-40 折线算 = 50.0（属性写 100.0，证明取的是几何长），实际 {}",
            road.length
        );
    }

    // ---------------- 连接器长度口径（`Connector.length` = 路段端点几何长） ----------------
    //
    // 源码依据 `Connection.extractPath()`（`Connection.java:132`，近直分支）：原版
    // `Connection.length` 既不是 XML `length` 属性、也不是 `<shape>` 折线，而是运行时从
    // **上游车道末端 → 下游车道起点**的几何现算（`fromEnd.distance(toStart)`）。

    /// 测试 1 + 2（合并）：连接器 `length="100.0"` 属性，但两端路段几何使端点直线距离 = 50.0
    /// ⇒ `conn.length` 必须是 50.0、**不等于** 100.0；且给一条**故意错误**的 `<shape>` 折线
    /// （长度 ≠ 50）⇒ 长度仍是端点直线 50.0（证明来自路段端点、`<shape>` 是死字段）。
    ///
    /// 期望值**独立手算**：road1 沿 +x 到 (30,0)，road2 沿 +y 从 (30,50) 起；
    /// 上游末端 = (30,0)、下游起点 = (30,50)（两路都 1 车道 ⇒ 中心偏移 0）⇒ `hypot(0,50)` = 50。
    ///
    /// 可失败性：把 `conn.length` 改回 XML 属性值 ⇒ 第 1 条红（=100）；走 `<shape>` ⇒ 第 2 条红。
    #[test]
    fn parsed_connector_length_is_endpoint_geometry_not_attribute() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" length="30.0" width="3.5" geom="[0,0,0;30,0,0]"/>
    <route roadNo="2" laneNum="1" length="40.0" width="3.5" geom="[30,50,0;70,50,0]"/>
  </routes>
  <connectors>
    <connector nodeId="1" fromEdge="1" fromLane="1" toEdge="2" toLane="1" length="100.0"
               speed="30.0" linkIndex="1"
               shape="[30,0][29,1][31,49][30,50]"/>
  </connectors>
</root>"#;
        let net = parse_xml(xml).expect("合成路网应可解析");
        assert_eq!(net.connectors.len(), 1, "一条连接器应入网");
        let conn = &net.connectors[0];
        assert!(
            (conn.length - 50.0).abs() < 1e-9,
            "连接器长度必须是端点直线几何长 50.0，实际 {}",
            conn.length
        );
        assert!(
            (conn.length - 100.0).abs() > 1.0,
            "连接器长度不得等于 XML 属性 100.0（旧口径），实际 {}",
            conn.length
        );
        // 故意给出错误 <shape> 折线（原版 Connection 里 <shape> 是死字段）⇒ 长度仍取端点直线 50。
        // 上面第 1 条断言（= 50.0）已证明长度来自端点几何；若实现改成解析 <shape>，
        // 本路网 shape 折线长 ≈ 50.03 ≠ 精确 50.0，第 1 条的 1e-9 容差会变红。
    }

    /// 测试 3：连接器引用**不存在的下游边** ⇒ 几何不可解 ⇒ `conn.length` 回落 XML `length`
    /// 属性（**不是 0**）+ 恰好一行 `[net-warn]` 诊断点名连接器与回落值；连接器**仍入网**。
    ///
    /// 可失败性：回落成 0 ⇒ 第 1 条红；不产诊断 ⇒ 第 3 条红；丢连接器 ⇒ 前置 `expect` 红。
    #[test]
    fn degenerate_connector_endpoints_fall_back_to_attribute_with_warning() {
        let xml = r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" length="30.0" width="3.5" geom="[0,0,0;30,0,0]"/>
  </routes>
  <connectors>
    <connector nodeId="1" fromEdge="1" fromLane="1" toEdge="99" toLane="1" length="77.5"
               speed="30.0" linkIndex="1"/>
  </connectors>
</root>"#;
        let mut diag_buf: Vec<u8> = Vec::new();
        let net = parse_xml_with_diag(xml, &mut diag_buf).expect("退化连接器不得导致解析失败");

        assert_eq!(net.connectors.len(), 1, "退化连接器仍必须入网（不得丢连接器）");
        let conn = &net.connectors[0];
        assert_eq!(
            conn.length, 77.5,
            "端点不可解 ⇒ 回落 XML length 属性 77.5（不得静默 0），实际 {}",
            conn.length
        );

        let diag = String::from_utf8(diag_buf).expect("诊断行是 UTF-8");
        let lines: Vec<&str> = diag.lines().collect();
        assert_eq!(lines.len(), 1, "只有退化那条产诊断，实得：{diag:?}");
        assert!(
            lines[0].starts_with("[net-warn] connector "),
            "前缀必须可辨识（不得与坏采集点/退化 <route> 串味）：{:?}",
            lines[0]
        );
        assert!(
            lines[0].contains("77.5"),
            "诊断要点名回落到的属性值 77.5：{:?}",
            lines[0]
        );
    }

    /// 测试 5：真实路网（**默认跳过**，`NET_REAL_NET=<路网.xml>` 时执行）9 条连接器的长度口径与
    /// **分支归属**：只有 `5→2(1/3)` 走 Bezier（端点夹角 24.37°），其余 8 条走直线且长度与直线口径
    /// **逐位相同**（`5→2` 由 39.226024 → 39.525771）。
    #[test]
    fn real_network_connector_lengths_are_geometric() {
        let Ok(path) = std::env::var("NET_REAL_NET") else { return };
        let xml = std::fs::read_to_string(&path).expect("路网 XML 可读（属性值对照源）");
        let net = parse_network_text(&xml).expect("路网可解析");
        assert_eq!(net.connectors.len(), 9, "本路网恰 9 条连接器（6 connector + 3 rdConnector）");

        eprintln!("[td119-a] from->to(lane) | 属性值 | 长度 | 差 | 夹角° | 分支");
        let (mut bezier, mut turnaround) = (0usize, 0usize);
        let mut differing = 0usize;
        for c in &net.connectors {
            let attr_len = attr_length_from_xml(&xml, c);
            let (chord, angle) = connector_chord_and_angle(&net, c);
            let diff = (c.length - attr_len).abs();
            if diff > 1e-3 { differing += 1; }
            let branch = if angle < 10.0 {
                "直线(<10°)"
            } else if angle > 175.0 {
                turnaround += 1;
                "Bezier(>175°)"
            } else {
                bezier += 1;
                "Bezier(10~175°)"
            };
            eprintln!("[td119-a] {}->{}({}/{}) attr={:.4} len={:.17} diff={:.4} ang={:.2}° {}",
                      c.from_edge, c.to_edge, c.from_lane, c.to_lane,
                      attr_len, c.length, diff, angle, branch);
            if angle < 10.0 {
                assert_eq!(c.length, chord, "直线分支的长度必须逐位等于端点弦长（D3 取舍的可执行契约）");
            } else {
                assert!(c.length > chord, "Bezier 弧长必须长于弦 {chord}，实际 {}", c.length);
            }
        }
        eprintln!("[td119-a] 9 条中 Bezier 分支 {bezier} 条 / >175° 分支 {turnaround} 条；长度≠属性值(>1e-3)：{differing} 条");
        assert_eq!((bezier, turnaround), (1, 0), "本路网恰好 1 条走 10~175° Bezier、0 条走掉头分支");
        assert!(differing >= 1, "本路网至少一条连接器长度≠属性值（证明口径切到几何）");

        // 锚值 ①：`5→2(1/3)` = 原版口径（Bezier），夹角 24.37°。
        let c52 = find_conn(&net, (5, 1), (2, 3));
        let (_, ang52) = connector_chord_and_angle(&net, c52);
        assert!((c52.length - 39.525771).abs() < 1e-6,
                "5→2 长度须为 39.525771±1e-6，实际 {}", c52.length);
        assert!((ang52 - 24.37).abs() < 0.01, "5→2 端点夹角须为 24.37°±0.01，实际 {ang52}");

        // 锚值 ②：其余 8 条与直线口径（17 位实测值）**逐位相同**。
        let expected: [((i32, i32), (i32, i32), f64); 8] = [
            ((3, 1), (4, 1), 30.06892006908995185),
            ((3, 2), (4, 2), 30.07016627822350330),
            ((3, 3), (4, 2), 30.28596783052767449),
            ((1, 1), (2, 1), 20.32647713086817731),
            ((1, 2), (2, 2), 20.31142461151525680),
            ((2, 1), (3, 1), 14.00385525420199251),
            ((2, 2), (3, 2), 14.00043213618779525),
            ((2, 3), (3, 3), 13.99700901822353494),
        ];
        for (from, to, want) in expected {
            let c = find_conn(&net, from, to);
            assert_eq!(c.length, want, "{from:?}→{to:?} 必须与改前逐位相同");
            let (_, ang) = connector_chord_and_angle(&net, c);
            assert!(ang < 1.0, "{from:?}→{to:?} 夹角须 <1.0°（走直线分支），实际 {ang}");
        }
    }

    /// 按 `(from_edge, from_lane) → (to_edge, to_lane)` 取连接器（不依赖 `net.connectors` 的顺序）。
    fn find_conn<'a>(
        net: &'a Network,
        from: (i32, i32),
        to: (i32, i32),
    ) -> &'a crate::network::Connector {
        net.connectors
            .iter()
            .find(|c| {
                (c.from_edge, c.from_lane, c.to_edge, c.to_lane)
                    == (from.0, from.1, to.0, to.1)
            })
            .expect("该连接器存在于本路网")
    }

    /// 从路网 XML 文本里反查某条连接器的 XML `length` 属性值（真实路网测试专用）。
    fn attr_length_from_xml(xml: &str, conn: &Connector) -> f64 {
        for tag in ["connector", "rdConnector"] {
            let open = format!("<{tag} ");
            let mut rest = xml;
            while let Some(pos) = rest.find(&open) {
                let after = &rest[pos..];
                let end = after.find("/>").map(|e| e + 2).unwrap_or(after.len());
                let elem = &after[..end];
                let pairs = attr_pairs(elem);
                let get = |name: &str| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
                let key = (
                    get("fromEdge").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0),
                    get("fromLane").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0),
                    get("toEdge").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0),
                    get("toLane").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0),
                );
                if key == (conn.from_edge, conn.from_lane, conn.to_edge, conn.to_lane) {
                    return get("length").and_then(|v| v.parse::<f64>().ok()).unwrap_or(f64::NAN);
                }
                rest = &rest[pos + open.len()..];
            }
        }
        f64::NAN
    }

    /// 把一个 XML 起始元素文本解析成 `(k, v)` 对（轻量，仅供测试反查）。
    fn attr_pairs(elem: &str) -> Vec<(String, String)> {
        let mut pairs = Vec::new();
        let mut rest = elem.trim_start_matches(|c: char| c != ' ');
        while let Some(eq) = rest.find("=\"") {
            let key = rest[..eq].rsplit(' ').next().unwrap_or("").to_string();
            let after_eq = &rest[eq + 2..];
            let Some(close) = after_eq.find('"') else { break };
            pairs.push((key, after_eq[..close].to_string()));
            rest = &after_eq[close + 1..];
        }
        pairs
    }

    /// 真实路网单条连接器的「端点弦长 + 原版口径端点夹角（度）」。
    ///
    /// 弦长走生产路径同款算术（`geom::seg_normal(lane_point_at(上游末端), lane_point_at(下游起点))`）
    /// ⇒「直线分支的长度必须逐位等于弦长」这条断言是**位级**判据（D3 取舍的可执行契约）。
    ///
    /// 夹角口径 = `Connection.java:120-126`：上游车道**末段**方向 与 下游车道**首段**方向 的夹角
    /// （`acos` 归一化点积，值域 `[0,180]`）。方向直接用**路段原始顶点**算（横向偏移是沿段法向的
    /// 整体平移 ⇒ 不改变方向），不经过生产的 `geom::lane_vertex_at` ⇒ 独立第二套算法。
    ///
    /// 可失败性：换回旧口径（**弦方向** vs 上游**路段**末段方向）⇒ `5→2` 得 12.22°
    /// 而非 24.37° ⇒ `real_network_connector_lengths_are_geometric` 的 `24.37 ± 0.01` 立刻红。
    fn connector_chord_and_angle(net: &Network, conn: &Connector) -> (f64, f64) {
        let Some(from) = net.roads.get(&conn.from_edge) else { return (f64::NAN, f64::NAN) };
        let Some(to) = net.roads.get(&conn.to_edge) else { return (f64::NAN, f64::NAN) };
        let Some(a) = crate::geom::lane_point_at(from, conn.from_lane, from.length) else {
            return (f64::NAN, f64::NAN);
        };
        let Some(b) = crate::geom::lane_point_at(to, conn.to_lane, 0.0) else {
            return (f64::NAN, f64::NAN);
        };
        let chord = crate::geom::seg_normal(a, b).map_or(f64::NAN, |(len, _, _)| len);
        let (n, m) = (from.points.len(), to.points.len());
        if n < 2 || m < 2 {
            return (chord, f64::NAN);
        }
        let ((fsx, fsy), (fex, fey)) = (from.points[n - 2], from.points[n - 1]);
        let ((tsx, tsy), (tex, tey)) = (to.points[0], to.points[1]);
        let (ux, uy) = (fex - fsx, fey - fsy);
        let (vx, vy) = (tex - tsx, tey - tsy);
        let denom = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        let val = ((ux * vx + uy * vy) / denom).clamp(-1.0, 1.0);
        (chord, val.acos().to_degrees())
    }

    // ---------------- 属性解析错误 fail-fast ----------------
    // 契约：Start/Empty 共用 `handle_element`，首个属性 `Err`（语法/重复）立即整体失败；
    // 错误串含元素标签 + quick-xml 原始原因，不含 XML 原文/属性负载。断言只锚定语义子串。

    /// 畸形属性必须整体 `Err`：点名 `tag`、含 `reason`，且不回显 `forbidden` 负载片段。
    fn assert_attr_failure(xml: &str, tag: &str, reason: &str, forbidden: &[&str]) {
        let err = parse_xml_with_diag(xml, &mut Vec::<u8>::new()).expect_err("畸形属性必须整体失败");
        assert!(err.contains(tag), "错误串必须点名元素标签 {tag:?}，实得：{err:?}");
        assert!(err.contains(reason), "错误串必须含原因 {reason:?}，实得：{err:?}");
        for payload in forbidden {
            assert!(!err.contains(payload), "错误串不得含 XML 负载 {payload:?}，实得：{err:?}");
        }
    }

    /// 合成 Start 元素（显式 `</route>`）未加引号属性 ⇒ 整体 `Err`。
    #[test]
    fn malformed_attribute_in_start_element_fails_fast_with_tag_and_reason() {
        let xml = r#"<root><routes><route roadNo="1" laneNum=2 length="100.0" width="3.5" geom="[0,0,0;100,0,0]"></route></routes></root>"#;
        assert_attr_failure(xml, "route", "must be enclosed in", &["100,0,0"]);
    }

    /// 合成 Empty 元素（自闭合）未加引号属性 ⇒ 整体 `Err`（与 Start 同规）。
    #[test]
    fn malformed_attribute_in_empty_element_fails_fast_with_tag_and_reason() {
        let xml = r#"<root><routes><route roadNo="1" laneNum=2 length="100.0" width="3.5" geom="[0,0,0;100,0,0]"/></routes></root>"#;
        assert_attr_failure(xml, "route", "must be enclosed in", &["100,0,0"]);
    }

    /// 未闭合引号在 quick-xml 的 XML 结构层就被判 `UnclosedTag`（不进属性迭代器），
    /// 既有「结构错误上抛」不动 ⇒ 仍 `Err` 且不回显负载。
    #[test]
    fn unclosed_quote_tag_is_still_rejected_as_structural_error() {
        let xml = r#"<root><routes><route roadNo="1" laneNum="2" length="100.0" width="3.5" geom="[0,0,0;100,0,0]/></routes></root>"#;
        let err = parse_xml(xml).expect_err("未闭合引号必须使解析失败");
        assert!(!err.contains("100,0,0"), "错误串不得回显 XML 负载，实得：{err:?}");
    }

    /// 重复属性（Start 与 Empty 各一例）⇒ 整体 `Err`。
    #[test]
    fn duplicate_attribute_fails_fast_for_start_and_empty_elements() {
        let start = r#"<root><routes><route roadNo="1" roadNo="2" laneNum="1" length="100.0" width="3.5" geom="[0,0,0;100,0,0]"></route></routes></root>"#;
        let empty = r#"<root><routes><route roadNo="1" laneNum="1" laneNum="2" length="100.0" width="3.5" geom="[0,0,0;100,0,0]"/></routes></root>"#;
        assert_attr_failure(start, "route", "duplicated attribute", &["100,0,0"]);
        assert_attr_failure(empty, "route", "duplicated attribute", &["100,0,0"]);
    }

    /// `load_network`（生产加载入口）把属性错误上抛为 `Err`（临时普通 XML，不依赖 `.scratch/`）。
    #[test]
    fn load_network_fails_fast_on_malformed_attribute_in_plain_xml_file() {
        let path = std::env::temp_dir().join(format!("liikesim_t105a_attr_{}.xml", std::process::id()));
        let xml = r#"<root><routes><route roadNo="1" laneNum=1 length="100.0" width="3.5" geom="[0,0,0;100,0,0]"></route></routes></root>"#;
        std::fs::write(&path, xml).expect("临时路网文件可写");
        let result = load_network(&path);
        let _ = std::fs::remove_file(&path);
        let err = result.expect_err("畸形属性 XML 必须使 load_network 整体失败");
        assert!(err.contains("route") && err.contains("must be enclosed in"), "实得：{err:?}");
    }

    /// 真实路网 `<route roadNo="1">` 原文（`runs/highM_decoded.xml` 逐字摘录，未改任何属性）。
    const HIGHM_ROUTE_FACTS: &str = r#"<route roadNo="1" capacity="0" name="" desp="___" laneNum="2" length="209.24" width="7.0" roadLevel="___" type="1" upNodeId="0" downNodeId="1" typeId="10" priority="0" geom="[2612.13,1981.81,0;2821.36,1980.78,0]" spreadType="right" endOffset="0.0" distance="0.0" createTime="2023-05-11" updateTime="2023-05-11" bikeLaneWidth="0.0" startHeight="0.0" endHeight="0.0"/>"#;

    /// 真实路网第一条 `<connector>` 原文（与 `HIGHM_SIGNAL_FACTS` 同源，逐字摘录）。
    const HIGHM_CONNECTOR_FACTS: &str = r#"<connector nodeId="2" num="0" contpos="0.0" fromEdge="3" fromLane="1" indirect="false" keepClear="false" length="30.07" isLeft="false" leftlength="0.0" pass="false" speed="30.0" toEdge="4" toLane="1" uncontrolled="false" visibility="0.0" linkIndex="1" shape="[3080.562,1977.18][3080.561,1980.68][3110.63,1977.08][3110.63,1980.58]"/>"#;

    /// 用真实格式片段拼一个最小但格式原样的根文档（`<routes>` + `<connectors>`）。
    fn highm_attr_sample(route: &str, connector: &str) -> String {
        format!("<root><routes>{route}</routes><connectors>{connector}</connectors></root>")
    }

    /// AC3 基线：真实格式片段解析 `Ok`、路段/连接器非空、抽样字段可读。
    #[test]
    fn highm_route_and_connector_fragments_parse_and_extract_sampled_fields() {
        let xml = highm_attr_sample(HIGHM_ROUTE_FACTS, HIGHM_CONNECTOR_FACTS);
        let net = parse_xml_with_diag(&xml, &mut Vec::<u8>::new()).expect("真实格式基线必须可解析");
        assert_eq!((net.roads.len(), net.connectors.len()), (1, 1), "路段/连接器均非空");
        let road = net.roads.get(&1).expect("roadNo=\"1\" 必须入网");
        assert_eq!((road.lane_num, road.name.as_str()), (2, ""), "laneNum=\"2\" / name=\"\" 原样");
        assert_eq!(road.lane_numbers, vec![1, 2], "无 <lane> 元素 ⇒ 车道号按 1..=laneNum 合成");
        // 手算：hypot(2821.36-2612.13, 1980.78-1981.81) = 209.232535…
        assert!((road.length - 209.232535).abs() < 1e-6, "路段长度取 geom 几何长，实际 {}", road.length);
        let c = &net.connectors[0];
        assert_eq!((c.node_id, c.from_edge, c.from_lane, c.to_edge, c.to_lane, c.link_index),
                   (2, 3, 1, 4, 1, 1), "连接器抽样字段逐字来自 HIGHM_CONNECTOR_FACTS");
    }

    /// AC3 注入 ①：真实 `<route>` 的 `laneNum` 未加引号 / `roadNo` 重复 ⇒ 整体 `Err` 且点名 `route`。
    #[test]
    fn highm_route_unquoted_lane_num_and_duplicate_road_no_fail_fast() {
        let unquoted = HIGHM_ROUTE_FACTS.replacen("laneNum=\"2\"", "laneNum=2", 1);
        assert_ne!(unquoted, HIGHM_ROUTE_FACTS, "注入必须命中真实片段");
        let xml = highm_attr_sample(&unquoted, HIGHM_CONNECTOR_FACTS);
        assert_attr_failure(&xml, "route", "must be enclosed in", &["2612.13", "geom="]);

        let dup = HIGHM_ROUTE_FACTS.replacen("roadNo=\"1\"", "roadNo=\"1\" roadNo=\"1\"", 1);
        assert_ne!(dup, HIGHM_ROUTE_FACTS, "注入必须命中真实片段");
        let xml = highm_attr_sample(&dup, HIGHM_CONNECTOR_FACTS);
        assert_attr_failure(&xml, "route", "duplicated attribute", &["2612.13", "geom="]);
    }

    /// AC3 注入 ②：真实 `<connector>` 的 `toEdge` 未加引号 / 重复 ⇒ 整体 `Err` 且点名 `connector`。
    #[test]
    fn highm_connector_unquoted_to_edge_and_duplicate_to_edge_fail_fast() {
        let unquoted = HIGHM_CONNECTOR_FACTS.replacen("toEdge=\"4\"", "toEdge=4", 1);
        assert_ne!(unquoted, HIGHM_CONNECTOR_FACTS, "注入必须命中真实片段");
        let xml = highm_attr_sample(HIGHM_ROUTE_FACTS, &unquoted);
        assert_attr_failure(&xml, "connector", "must be enclosed in", &["3080.562", "shape="]);

        let dup = HIGHM_CONNECTOR_FACTS.replacen("toEdge=\"4\"", "toEdge=\"4\" toEdge=\"4\"", 1);
        assert_ne!(dup, HIGHM_CONNECTOR_FACTS, "注入必须命中真实片段");
        let xml = highm_attr_sample(HIGHM_ROUTE_FACTS, &dup);
        assert_attr_failure(&xml, "connector", "duplicated attribute", &["3080.562", "shape="]);
    }

    /// AC4 回归：坏数值属性（非数字/缺属性/溢出）仍 `Ok` 并回落，不被 fail-fast 误伤。
    #[test]
    fn bad_numeric_route_attributes_still_fall_back_after_fail_fast() {
        let xml = r#"<root><routes>
    <route roadNo="1" laneNum="abc" length="100.0" width="3.5" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" laneNum="1" length="oops" width="3.5" geom="[100,0,0;150,0,0]"/>
    <route roadNo="3" laneNum="1" length="50.0" width="3.5" geom="[150,0,0;200,0,0]"/>
  </routes></root>"#;
        let net = parse_xml(xml).expect("坏数值属性不得触发 fail-fast（必须仍返回 Ok）");
        assert!(!net.roads.contains_key(&1), "laneNum=\"abc\" ⇒ 0 ⇒ 不满足准入，路段不入网");
        assert!(!net.roads.contains_key(&2), "length=\"oops\" ⇒ 0.0 ⇒ 不满足准入，路段不入网");
        let road3 = net.roads.get(&3).expect("合法路段仍入网");
        assert!((road3.length - 50.0).abs() < 1e-12, "合法路段几何长 50.0，实际 {}", road3.length);
    }

    /// T-1286：`carInput` 非有限 / 超大时间窗口属**装载期数值卫生**（不是仿真时长上限）：
    /// 拒收该条并入 `[net-warn]` 诊断，其嵌套 `vehicleProperty` 不得挂到上一条输入上；
    /// 合法输入照常入网。
    #[test]
    fn car_input_non_finite_or_oversized_time_is_rejected_with_warning() {
        let xml = r#"<root>
  <routes><route roadNo="1" laneNum="1" length="100.0" geom="[0,0,0;100,0,0]"/></routes>
  <carInputs>
    <carInput roadNo="1" startTime="0" endTime="10" volume="1">
      <vehicleProperties><vehicleProperty id="3" className="ok"><obu txPower="11.0"/></vehicleProperty></vehicleProperties>
    </carInput>
    <carInput roadNo="1" startTime="0" endTime="inf" volume="1">
      <vehicleProperties><vehicleProperty id="7" className="inf"><obu txPower="99.0"/></vehicleProperty></vehicleProperties>
    </carInput>
    <carInput roadNo="1" startTime="0" endTime="1e11" volume="1"/>
    <carInput roadNo="1" startTime="NaN" endTime="10" volume="1"/>
    <carInput roadNo="1" startTime="0" endTime="10" volume="inf"/>
    <carInput roadNo="1" startTime="-1e16" endTime="-1e16" volume="1"/>
    <carInput roadNo="1" startTime="20" endTime="10" volume="1"/>
    <carInput roadNo="0" startTime="0" endTime="10" volume="1"/>
  </carInputs>
</root>"#;
        let mut diag_buf: Vec<u8> = Vec::new();
        let net = parse_xml_with_diag(xml, &mut diag_buf).expect("坏 carInput 不得导致解析失败");
        assert_eq!(net.car_inputs.len(), 1, "只有第一条合法输入入网");
        let ci = &net.car_inputs[0];
        assert_eq!((ci.road_no, ci.start_time, ci.end_time, ci.volume), (1, 0.0, 10.0, 1.0));
        assert_eq!(ci.vehicle_types.len(), 1, "被拒 carInput 的 vehicleProperty 不得挂到上一条输入");
        assert_eq!(ci.vehicle_types[0].id, 3);
        assert_eq!(
            ci.vehicle_types[0].obu_radio.tx_power_dbm, 11.0,
            "被拒 carInput 内嵌 <obu> 不得覆写上一条已接受车型的无线电参数"
        );
        let diag = String::from_utf8(diag_buf).expect("诊断是 UTF-8");
        let lines: Vec<&str> = diag.lines().collect();
        assert_eq!(lines.len(), 7, "七条被拒输入各一行诊断，实得：{diag:?}");
        for (i, line) in lines.iter().enumerate() {
            assert!(
                line.starts_with(&format!("[net-warn] carInput[{}] 未生效：", i + 1)),
                "诊断前缀与序号：{line}"
            );
            assert!(line.contains("装载期数值卫生"), "{line}");
        }
        assert!(lines[0].contains("时间非有限") && lines[0].contains("endTime=inf"), "{}", lines[0]);
        assert!(lines[1].contains("时间跨度") && lines[1].contains("100000000001"), "{}", lines[1]);
        assert!(lines[2].contains("时间非有限") && lines[2].contains("startTime=NaN"), "{}", lines[2]);
        assert!(lines[3].contains("volume=inf 非有限"), "{}", lines[3]);
        assert!(lines[4].contains("时间坐标超出"), "{}", lines[4]);
        assert!(lines[5].contains("早于"), "{}", lines[5]);
        assert!(lines[6].contains("roadNo"), "{}", lines[6]);

        // 合法输入零诊断（不误报）。
        let mut clean: Vec<u8> = Vec::new();
        parse_xml_with_diag(
            r#"<root><carInputs><carInput roadNo="1" startTime="0" endTime="10" volume="1"/></carInputs></root>"#,
            &mut clean,
        )
        .expect("合法 carInput 应能解析");
        assert!(clean.is_empty(), "合法 carInput 不得产诊断：{:?}", String::from_utf8_lossy(&clean));
    }

    /// T-1287：`<route laneNum="-1">` 不得把负数 `as usize` 成 `usize::MAX` 并在回填处
    /// capacity overflow；非整数 / 非正 / 超界 `laneNum` 一律拒收（路段不入网，解析不 panic）。
    #[test]
    fn route_negative_or_out_of_range_lane_num_is_rejected_without_panic() {
        let over = MAX_ROUTE_LANES + 1;
        let xml = format!(
            r#"<root><routes>
    <route roadNo="1" laneNum="-1" length="100.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" laneNum="abc" length="100.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="3" laneNum="0" length="100.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="4" laneNum="{over}" length="100.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="5" laneNum="2147483647" length="100.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="6" laneNum="2" length="100.0" geom="[0,0,0;100,0,0]"/>
  </routes></root>"#
        );
        let net = parse_xml(&xml).expect("非法 laneNum 不得导致 panic/解析失败");
        for edge in 1..=5 {
            assert!(!net.roads.contains_key(&edge), "路段 {edge} 不得入网");
        }
        let road = net.roads.get(&6).expect("合法 laneNum=2 仍入网");
        assert_eq!((road.lane_num, road.lane_numbers.clone()), (2, vec![1, 2]));
    }

    /// T-1288：被拒的 `<route>` 不再完全静默：每条约一行 `[net-warn] route[...] 未入网：`，
    /// 逐项列出未满足的准入条件；可准入的 `<route>` 零诊断。
    #[test]
    fn rejected_routes_emit_net_warn_with_reasons() {
        let over = MAX_ROUTE_LANES + 1;
        let xml = format!(
            r#"<root><routes>
    <route roadNo="1" laneNum="-1" length="100.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="2" laneNum="abc" length="100.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="3" laneNum="1" length="0.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="4" laneNum="1" length="100.0" geom="[0,0,0]"/>
    <route roadNo="0" laneNum="1" length="100.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="6" laneNum="{over}" length="100.0" geom="[0,0,0;100,0,0]"/>
    <route roadNo="7" laneNum="1" length="100.0" geom="[0,0,0;100,0,0]"/>
  </routes></root>"#
        );
        let mut diag_buf: Vec<u8> = Vec::new();
        let net = parse_xml_with_diag(&xml, &mut diag_buf).expect("被拒 route 不得导致解析失败");
        assert_eq!(net.roads.len(), 1, "只有合法路段 7 入网");
        assert!(net.roads.contains_key(&7));
        let diag = String::from_utf8(diag_buf).expect("诊断是 UTF-8");
        let lines: Vec<&str> = diag.lines().collect();
        assert_eq!(lines.len(), 6, "六条被拒 route 各一行诊断，实得：{diag:?}");
        let expect_edge = ["1", "2", "3", "4", "0", "6"];
        for (i, line) in lines.iter().enumerate() {
            assert!(
                line.starts_with(&format!("[net-warn] route[{}] 未入网：", expect_edge[i])),
                "{line}"
            );
            assert!(line.contains("路网解析继续"), "{line}");
        }
        assert!(lines[0].contains("laneNum=\"-1\" 必须是 1..=1024"), "{}", lines[0]);
        assert!(lines[1].contains("laneNum=\"abc\" 必须是 1..=1024"), "{}", lines[1]);
        assert!(lines[2].contains("length=\"0.0\" 非正"), "{}", lines[2]);
        assert!(lines[3].contains("geom 折线点数 1 不足 2"), "{}", lines[3]);
        assert!(lines[4].contains("roadNo=\"0\" 非正整数"), "{}", lines[4]);
        assert!(lines[5].contains(&format!("laneNum=\"{over}\"")), "{}", lines[5]);

        let mut clean: Vec<u8> = Vec::new();
        parse_xml_with_diag(
            r#"<root><routes><route roadNo="7" laneNum="1" length="100.0" geom="[0,0,0;100,0,0]"/></routes></root>"#,
            &mut clean,
        )
        .expect("合法 route 应能解析");
        assert!(clean.is_empty(), "合法 route 不得产诊断：{:?}", String::from_utf8_lossy(&clean));
    }
}

