//! 0.6.0 实验平台·场景管理：highM 场景目录的主线/匝道需求曲线查看、编辑、保存重开与流量核对。
//!
//! 数据契约与 `benchmarks/vsl/plan_contract.py` / `scenario_library.py` 的 `catalog.json`
//! 一致：每个场景含 `id`、`split`、主线/匝道三段需求百分比（对应 highM 三段 0–900、900–2700、
//! 2700–3610 s）、`demand_seed` 与 `interaction_seed`。分段有效流量按 `(volume×pct+50)//100`
//! 计算（基准量 `HIGHM_VOLUMES` = 438/1650/438 主线、150/500/150 匝道）。保存写回同一目录
//! 并重读核对；校验拒绝非法 id/split/百分比/种子、重复 id 与重复有效输入（分段流量+两种子）。
//!
//! 只读/写用户指定的场景目录 JSON，不触碰主库、默认路网、`LS_*` 或 G1。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};
use liikesim_rs::network_edit::{CarInputEdit, NetworkEditModel};
use serde_json::{Value, json};

/// highM 三段 carInput 的基准量（与 `plan_contract.HIGHM_VOLUMES` 同源：主线 438/1650/438，
/// 匝道 150/500/150）。界面只按此基线缩放并核对，不修改基准路网。
pub const MAINLINE_BASE_VOLUMES: [i64; 3] = [438, 1650, 438];
/// 匝道三段基准量。
pub const RAMP_BASE_VOLUMES: [i64; 3] = [150, 500, 150];
/// 三段 carInput 的 `(startTime, endTime)`（秒，与 highM 原网一致）。
pub const SEGMENTS: [(i64, i64); 3] = [(0, 900), (900, 2700), (2700, 3610)];
/// 场景允许的 split 集合。
pub const SPLITS: [&str; 3] = ["train", "validation", "test"];
/// 内嵌于 GUI 的场景目录（工作区 canonical 文件；磁盘文件缺失时的回落）。
pub const EMBEDDED_CATALOG: &str = include_str!("../../benchmarks/vsl/scenarios/catalog.json");
/// 需求曲线图的纵轴上限（百分比；数值框可输入更大值，图中夹紧到上限）。
pub const PCT_CHART_MAX: f32 = 300.0;

/// 单个 highM 场景。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenarioRow {
    pub id: String,
    pub split: String,
    pub mainline_pct: [i64; 3],
    pub ramp_pct: [i64; 3],
    pub demand_seed: String,
    pub interaction_seed: String,
}

impl ScenarioRow {
    /// 新建场景的默认值（新 id 由调用方给唯一值）。
    pub fn new_default(id: String) -> Self {
        Self {
            id,
            split: "train".to_string(),
            mainline_pct: [100, 100, 100],
            ramp_pct: [100, 100, 100],
            demand_seed: "default".to_string(),
            interaction_seed: "default".to_string(),
        }
    }

    /// 主线三段有效流量（`(volume×pct+50)//100`）。
    pub fn mainline_volumes(&self) -> [i128; 3] {
        [
            scaled_volume(MAINLINE_BASE_VOLUMES[0], self.mainline_pct[0]),
            scaled_volume(MAINLINE_BASE_VOLUMES[1], self.mainline_pct[1]),
            scaled_volume(MAINLINE_BASE_VOLUMES[2], self.mainline_pct[2]),
        ]
    }

    /// 匝道三段有效流量。
    pub fn ramp_volumes(&self) -> [i128; 3] {
        [
            scaled_volume(RAMP_BASE_VOLUMES[0], self.ramp_pct[0]),
            scaled_volume(RAMP_BASE_VOLUMES[1], self.ramp_pct[1]),
            scaled_volume(RAMP_BASE_VOLUMES[2], self.ramp_pct[2]),
        ]
    }

    /// 六段有效流量的规范顺序（主线三段 + 匝道三段，与 `plan_contract.scenario_volumes` 一致）。
    pub fn volumes(&self) -> [i128; 6] {
        let m = self.mainline_volumes();
        let r = self.ramp_volumes();
        [m[0], m[1], m[2], r[0], r[1], r[2]]
    }

    pub fn mainline_total(&self) -> i128 {
        self.mainline_volumes().iter().sum()
    }

    pub fn ramp_total(&self) -> i128 {
        self.ramp_volumes().iter().sum()
    }

    /// 目录 JSON 中的规范写法（百分比固定为正整数三元数组）。
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "split": self.split,
            "mainline_pct": self.mainline_pct,
            "ramp_pct": self.ramp_pct,
            "demand_seed": self.demand_seed,
            "interaction_seed": self.interaction_seed,
        })
    }
}

/// 一份已验证的场景目录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenarioCatalog {
    /// 场景所属的路网：本仓相对路径（如 `networks/highM.xml`）或纯标识符（`highM`）。
    ///
    /// 数值编辑的基线仍按 highM 六卷值展示，因此非 highM 目录在面板上为只读；
    /// 需要改其它网的需求请走实验面板的 `net_path` 路径。
    pub network: String,
    pub scenarios: Vec<ScenarioRow>,
}

/// 缩放公式：与 `plan_contract.scaled_volume` 相同的 `(volume × pct + 50) // 100`。
pub fn scaled_volume(base_volume: i64, pct: i64) -> i128 {
    (i128::from(base_volume) * i128::from(pct) + 50) / 100
}

/// 指定段的 carInput λ：`volume / (end - start + 1)`（辆/秒），与实验契约同口径。
pub fn segment_lambda(volume: i128, segment: usize) -> f64 {
    let (start, end) = SEGMENTS[segment];
    volume as f64 / (end - start + 1) as f64
}

/// 场景 id 语法：`[A-Za-z0-9][A-Za-z0-9_-]{0,63}`（与 `SCENARIO_ID_RE` 一致）。
pub fn valid_scenario_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 || !bytes[0].is_ascii_alphanumeric() {
        return false;
    }
    bytes
        .iter()
        .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-')
}

/// 种子语法（ADR-23）：`"default"` 或规范十进制 u64 字符串（无前导零，`"0"` 合法且与 default 有别）。
///
/// 需求种子与交互种子共用这一份校验；场景目录与实验配置不再各写一套。
pub fn valid_seed(value: &str) -> bool {
    if value == "default" || value == "0" {
        return true;
    }
    if value.is_empty() || value.len() > 20 || value.starts_with('0') {
        return false;
    }
    value.bytes().all(|byte| byte.is_ascii_digit()) && value.parse::<u64>().is_ok()
}

fn path_int(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|v| i64::try_from(v).ok()))
}

fn parse_pcts(value: &Value, context: &str) -> Result<[i64; 3], String> {
    if let Some(single) = path_int(value) {
        if single > 0 {
            return Ok([single, single, single]);
        }
        return Err(format!("{context} 必须是正整数或长度 3 的正整数数组"));
    }
    if let Some(list) = value.as_array() {
        if list.len() == 3 {
            let mut out = [0i64; 3];
            for (index, item) in list.iter().enumerate() {
                let Some(value) = path_int(item) else {
                    return Err(format!("{context} 第 {} 段不是正整数", index + 1));
                };
                if value <= 0 {
                    return Err(format!("{context} 第 {} 段必须为正整数", index + 1));
                }
                out[index] = value;
            }
            return Ok(out);
        }
    }
    Err(format!(
        "{context} 必须是正整数或长度 3 的正整数数组"
    ))
}

fn parse_seed_field(
    object: &serde_json::Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<String, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok("default".to_string()),
        Some(Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(format!("{context} 的 {key} 必须是字符串")),
    }
}

/// 校验单个场景（不含目录级唯一性检查）。
pub fn validate_scenario(row: &ScenarioRow) -> Result<(), String> {
    if !valid_scenario_id(&row.id) {
        return Err(format!(
            "场景 id 非法：{:?}（须匹配 [A-Za-z0-9][A-Za-z0-9_-]{{0,63}}）",
            row.id
        ));
    }
    if !SPLITS.contains(&row.split.as_str()) {
        return Err(format!(
            "场景 {} 的 split 非法：{:?}（可选 train/validation/test）",
            row.id, row.split
        ));
    }
    for (name, pcts) in [
        ("主线", row.mainline_pct),
        ("匝道", row.ramp_pct),
    ] {
        for (index, pct) in pcts.iter().enumerate() {
            if *pct <= 0 {
                return Err(format!(
                    "场景 {} 的{name}第 {} 段百分比必须为正整数（实际 {pct}）",
                    row.id,
                    index + 1
                ));
            }
        }
    }
    if !valid_seed(&row.demand_seed) {
        return Err(format!(
            "场景 {} 的 demand_seed 非法：{:?}（须为 default 或规范十进制 u64）",
            row.id, row.demand_seed
        ));
    }
    if !valid_seed(&row.interaction_seed) {
        return Err(format!(
            "场景 {} 的 interaction_seed 非法：{:?}（须为 default 或规范十进制 u64）",
            row.id, row.interaction_seed
        ));
    }
    Ok(())
}

/// 校验整个目录：场景非空、逐场景合法、id 唯一、有效输入（六段流量 + 两种子）唯一。
pub fn validate_catalog(catalog: &ScenarioCatalog) -> Result<(), String> {
    if catalog.network.trim().is_empty() {
        return Err("场景目录 network 不能为空".to_string());
    }
    if catalog.scenarios.is_empty() {
        return Err("场景目录至少需要一个场景".to_string());
    }
    let mut ids: BTreeMap<&str, &str> = BTreeMap::new();
    let mut signatures: BTreeMap<([i128; 6], &str, &str), (&str, &str)> = BTreeMap::new();
    for row in &catalog.scenarios {
        validate_scenario(row)?;
        if let Some(previous_split) = ids.insert(row.id.as_str(), row.split.as_str()) {
            return Err(format!(
                "场景 id 重复：{}（split {previous_split} 与 {}）",
                row.id, row.split
            ));
        }
        let signature = (row.volumes(), row.demand_seed.as_str(), row.interaction_seed.as_str());
        if let Some((prev_split, prev_id)) = signatures.insert(
            signature,
            (row.split.as_str(), row.id.as_str()),
        ) {
            return Err(format!(
                "重复的有效输入：{prev_split}/{prev_id} 与 {}/{} 的分段流量与两种子完全一致",
                row.split, row.id
            ));
        }
    }
    Ok(())
}

/// 解析场景目录 JSON 文本（严格键集，与 `scenario_library.validate_catalog` 一致）。
pub fn parse_catalog(text: &str) -> Result<ScenarioCatalog, String> {
    let root: Value =
        serde_json::from_str(text).map_err(|error| format!("场景目录 JSON 解析失败：{error}"))?;
    let object = root
        .as_object()
        .ok_or_else(|| "场景目录必须是 JSON 对象".to_string())?;
    let allowed = ["schema_version", "network", "scenarios"];
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("场景目录含未知字段：{key}"));
        }
    }
    match object.get("schema_version").and_then(path_int) {
        Some(1) => {}
        _ => return Err("场景目录 schema_version 必须为 1".to_string()),
    }
    let network = object
        .get("network")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "场景目录 network 必须为非空字符串".to_string())?
        .to_string();
    if network.starts_with('/') || network.starts_with('\\') || network.split('/').any(|seg| seg == "..") {
        return Err("场景目录 network 须为仓库相对路径且不得含 ..".to_string());
    }
    let scenes = object
        .get("scenarios")
        .and_then(Value::as_array)
        .ok_or_else(|| "场景目录缺少 scenarios 数组".to_string())?;
    if scenes.is_empty() {
        return Err("场景目录 scenarios 不能为空".to_string());
    }
    let mut rows = Vec::with_capacity(scenes.len());
    for (index, raw) in scenes.iter().enumerate() {
        rows.push(parse_scenario_row(raw, index)?);
    }
    let catalog = ScenarioCatalog { network, scenarios: rows };
    validate_catalog(&catalog)?;
    Ok(catalog)
}

/// 场景行允许的字段（`parse_scenario_row` 与目录解析共用）。
const SCENE_ALLOWED: [&str; 6] = [
    "id",
    "split",
    "mainline_pct",
    "ramp_pct",
    "demand_seed",
    "interaction_seed",
];

/// 解析一条场景行：读侧宽容（百分比可写单个正整数、种子可省略/null）。
///
/// 目录解析与「旧 plan 的场景行规范化」共用本函数，保证两处接受同一形态。
fn parse_scenario_row(raw: &Value, index: usize) -> Result<ScenarioRow, String> {
    let scene = raw
        .as_object()
        .ok_or_else(|| format!("场景 #{} 必须是对象", index + 1))?;
    for key in scene.keys() {
        if !SCENE_ALLOWED.contains(&key.as_str()) {
            return Err(format!("场景 #{} 含未知字段：{key}", index + 1));
        }
    }
    let id = scene
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("场景 #{} 缺少字符串 id", index + 1))?
        .to_string();
    let split = scene
        .get("split")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("场景 {id} 缺少字符串 split"))?
        .to_string();
    let mainline_pct = parse_pcts(
        scene
            .get("mainline_pct")
            .ok_or_else(|| format!("场景 {id} 缺少 mainline_pct"))?,
        &format!("场景 {id} mainline_pct"),
    )?;
    let ramp_pct = parse_pcts(
        scene
            .get("ramp_pct")
            .ok_or_else(|| format!("场景 {id} 缺少 ramp_pct"))?,
        &format!("场景 {id} ramp_pct"),
    )?;
    let demand_seed = parse_seed_field(scene, "demand_seed", &format!("场景 {id}"))?;
    let interaction_seed = parse_seed_field(scene, "interaction_seed", &format!("场景 {id}"))?;
    Ok(ScenarioRow {
        id,
        split,
        mainline_pct,
        ramp_pct,
        demand_seed,
        interaction_seed,
    })
}

/// 把一条场景行规范化为 [`ScenarioRow`]（供续跑时比较旧 plan 的 `scenario` 原文）。
///
/// 接受与目录解析相同的读侧宽容形态（标量百分比、缺省/空种子），再做行级校验。
pub fn normalize_scenario_row(value: &Value) -> Result<ScenarioRow, String> {
    let row = parse_scenario_row(value, 0)?;
    validate_scenario(&row)?;
    Ok(row)
}

/// 序列化场景目录（规范 JSON，末尾换行；百分比固定三元数组）。
pub fn catalog_to_json(catalog: &ScenarioCatalog) -> String {
    let doc = json!({
        "schema_version": 1,
        "network": catalog.network,
        "scenarios": catalog.scenarios.iter().map(ScenarioRow::to_json).collect::<Vec<_>>(),
    });
    format!(
        "{}\n",
        serde_json::to_string_pretty(&doc).expect("场景目录 JSON 序列化不可失败")
    )
}

/// 读取并校验场景目录文件。
pub fn load_catalog_file(path: &Path) -> Result<ScenarioCatalog, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("读取场景目录 {} 失败：{error}", path.display()))?;
    parse_catalog(&text)
}

/// 当前场景目录的唯一读取入口：磁盘 canonical 文件存在则严格校验读取，缺失时回落到
/// [`EMBEDDED_CATALOG`]。磁盘文件存在但非法时返回错误，不静默改用内嵌副本。
pub fn load_catalog_or_embedded() -> Result<ScenarioCatalog, String> {
    let path = default_catalog_path();
    if path.is_file() {
        load_catalog_file(&path)
    } else {
        parse_catalog(EMBEDDED_CATALOG)
    }
}

/// 保存场景目录文件（原子写；校验失败或写盘失败不覆盖原文件）。
pub fn save_catalog_file(path: &Path, catalog: &ScenarioCatalog) -> Result<(), String> {
    validate_catalog(catalog)?;
    let text = catalog_to_json(catalog);
    path.file_name()
        .ok_or_else(|| format!("场景目录路径缺少文件名：{}", path.display()))?;
    crate::editor_persist::write_atomic(path, &text)
}

/// 工作区 canonical 场景目录路径（磁盘存在时实验面板优先读取它，便于场景管理保存后生效）。
pub fn default_catalog_path() -> PathBuf {
    crate::experiment::repo_root()
        .join("benchmarks")
        .join("vsl")
        .join("scenarios")
        .join("catalog.json")
}

fn x_from_time(time_s: f32, rect: Rect) -> f32 {
    let total = SEGMENTS[2].1 as f32;
    let frac = (time_s / total).clamp(0.0, 1.0);
    rect.left() + rect.width() * frac
}

fn pct_from_chart_y(y: f32, rect: Rect) -> i64 {
    if rect.height() <= 0.0 {
        return 1;
    }
    let t = ((rect.bottom() - y) / rect.height()).clamp(0.0, 1.0);
    ((t * PCT_CHART_MAX).round() as i64).clamp(1, PCT_CHART_MAX as i64)
}

fn segment_from_chart_x(x: f32, rect: Rect) -> usize {
    if rect.width() <= 0.0 {
        return 0;
    }
    let total = SEGMENTS[2].1 as f32;
    let time = ((x - rect.left()) / rect.width()).clamp(0.0, 1.0) * total;
    if time < SEGMENTS[0].1 as f32 {
        0
    } else if time < SEGMENTS[1].1 as f32 {
        1
    } else {
        2
    }
}

fn unique_new_id(catalog: &ScenarioCatalog, base: &str) -> String {
    for index in 0..10_000 {
        let candidate = if index == 0 {
            base.to_string()
        } else {
            format!("{base}-{index}")
        };
        if !catalog.scenarios.iter().any(|row| row.id == candidate) {
            return candidate;
        }
    }
    base.to_string()
}

/// 双实验回放之外的场景管理浮窗状态。
#[derive(Debug, Clone)]
pub struct ScenarioPanel {
    pub visible: bool,
    pub path: String,
    catalog: Option<ScenarioCatalog>,
    selected: usize,
    error: Option<String>,
    message: Option<String>,
}

impl Default for ScenarioPanel {
    fn default() -> Self {
        Self {
            visible: false,
            // 留空，首次打开时解析为 `default_catalog_path()`（按 `repo_root` 定位，
            // 与实验任务面板读取的磁盘目录同一来源，不依赖启动 CWD）。
            path: String::new(),
            catalog: None,
            selected: 0,
            error: None,
            message: None,
        }
    }
}

impl ScenarioPanel {
    /// 从指定路径读取并校验场景目录。
    pub fn load_path(&mut self, path: &Path) -> bool {
        self.path = path.display().to_string();
        match load_catalog_file(path) {
            Ok(catalog) => {
                self.catalog = Some(catalog);
                self.selected = self.selected.min(self.catalog.as_ref().unwrap().scenarios.len() - 1);
                self.error = None;
                self.message = Some(format!("已加载 {} 个场景：{}", self.catalog.as_ref().unwrap().scenarios.len(), path.display()));
                true
            }
            Err(error) => {
                self.catalog = None;
                self.error = Some(error);
                self.message = None;
                false
            }
        }
    }

    /// 载入内嵌场景目录（磁盘文件不可用时的回落）。
    pub fn load_embedded(&mut self) -> bool {
        match parse_catalog(EMBEDDED_CATALOG) {
            Ok(catalog) => {
                self.selected = 0;
                self.catalog = Some(catalog);
                self.error = None;
                self.message = Some("已载入内嵌场景目录".to_string());
                true
            }
            Err(error) => {
                self.catalog = None;
                self.error = Some(error);
                false
            }
        }
    }

    /// 保存当前目录到路径并重新读取核对（场景/百分比/流量一致才报成功）。
    pub fn save_and_reopen(&mut self) -> bool {
        let Some(catalog) = self.catalog.as_ref() else {
            self.error = Some("尚未加载场景目录".to_string());
            return false;
        };
        let path_text = self.path.trim();
        if path_text.is_empty() {
            self.error = Some("请填写场景目录保存路径".to_string());
            return false;
        }
        let path = PathBuf::from(path_text);
        if let Err(error) = save_catalog_file(&path, catalog) {
            self.error = Some(error);
            self.message = None;
            return false;
        }
        match load_catalog_file(&path) {
            Ok(reloaded) => {
                if &reloaded != catalog {
                    self.error = Some("重开核对失败：保存后读回的目录与内存不一致".to_string());
                    self.message = None;
                    return false;
                }
                self.selected = self.selected.min(reloaded.scenarios.len() - 1);
                let selected = &reloaded.scenarios[self.selected];
                let mainline = selected.mainline_volumes();
                let ramp = selected.ramp_volumes();
                self.message = Some(format!(
                    "已保存并重开核对：{} 个场景；当前 {} 主线分段 {}（合计 {} 辆）、匝道分段 {}（合计 {} 辆）；分段合计与总量一致",
                    reloaded.scenarios.len(),
                    selected.id,
                    summarize_segment_volumes(&mainline),
                    selected.mainline_total(),
                    summarize_segment_volumes(&ramp),
                    selected.ramp_total(),
                ));
                self.catalog = Some(reloaded);
                self.error = None;
                true
            }
            Err(error) => {
                self.error = Some(format!("重开核对失败：{error}"));
                self.message = None;
                false
            }
        }
    }

    /// 浮窗渲染入口；由 `GuiApp::ui_content` 每帧调用。
    pub fn window_ui(&mut self, ctx: &egui::Context) {
        if !self.visible {
            return;
        }
        if self.catalog.is_none() && self.error.is_none() && self.message.is_none() {
            if self.path.trim().is_empty() {
                self.path = default_catalog_path().display().to_string();
            }
            let path = PathBuf::from(self.path.trim());
            if path.is_file() {
                self.load_path(&path);
            } else {
                self.load_embedded();
                self.message = Some(format!(
                    "未找到磁盘场景目录 {}，已载入内嵌版本；保存并重开核对将写入该路径",
                    path.display()
                ));
            }
        }
        let mut open = self.visible;
        egui::Window::new("场景管理")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([980.0, 760.0])
            .show(ctx, |ui| self.ui(ui));
        self.visible = open;
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        let mut load_clicked = false;
        let mut embedded_clicked = false;
        let mut save_clicked = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("场景目录");
            ui.add(
                egui::TextEdit::singleline(&mut self.path)
                    .desired_width(420.0)
                    .hint_text("catalog.json 路径"),
            );
            if ui.button("加载").clicked() {
                load_clicked = true;
            }
            if ui.button("载入内嵌").clicked() {
                embedded_clicked = true;
            }
            if ui.button("保存并重开核对").clicked() {
                save_clicked = true;
            }
        });
        if load_clicked {
            let path = PathBuf::from(self.path.trim());
            self.load_path(&path);
        }
        if let Some(catalog) = &self.catalog {
            if catalog.network != "highM" {
                ui.colored_label(
                    egui::Color32::from_rgb(255, 200, 90),
                    format!(
                        "目录网：{}。画布基线固定按 highM 六卷值展示，非 highM 网的绝对流量仅作参考；\
                         需要按实际基线编辑请用实验面板的「当前地图」路径。",
                        catalog.network
                    ),
                );
            }
        }
        if embedded_clicked {
            self.load_embedded();
        }
        if save_clicked {
            self.save_and_reopen();
        }
        if let Some(error) = &self.error {
            ui.colored_label(Color32::from_rgb(255, 110, 110), error);
        }
        if let Some(message) = &self.message {
            ui.colored_label(Color32::from_rgb(130, 210, 140), message);
        }
        ui.small("实验任务面板的「场景」下拉优先读取此磁盘目录；保存并重开核对后即可在实验任务中选用");
        let Some(catalog) = self.catalog.as_mut() else {
            ui.label("请加载场景目录文件（或点击「载入内嵌」）。");
            return;
        };
        ui.separator();
        let scenario_count = catalog.scenarios.len();
        if self.selected >= scenario_count {
            self.selected = scenario_count.saturating_sub(1);
        }
        let mut add_clicked = false;
        let mut delete_clicked = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("场景");
            egui::ComboBox::from_id_salt("scenario_panel_select")
                .selected_text(
                    catalog
                        .scenarios
                        .get(self.selected)
                        .map(|row| format!("{} [{}]", row.id, row.split))
                        .unwrap_or_else(|| "—".to_string()),
                )
                .show_ui(ui, |ui| {
                    for (index, row) in catalog.scenarios.iter().enumerate() {
                        ui.selectable_value(
                            &mut self.selected,
                            index,
                            format!("{} [{}]", row.id, row.split),
                        );
                    }
                });
            if ui.button("新增场景").clicked() {
                add_clicked = true;
            }
            if ui.button("删除当前").clicked() {
                delete_clicked = true;
            }
            ui.small("场景数（保存前校验重复有效输入）");
        });
        if add_clicked {
            let id = unique_new_id(catalog, "new-scenario");
            catalog.scenarios.push(ScenarioRow::new_default(id));
            self.selected = catalog.scenarios.len() - 1;
            self.message = Some("已新增场景，请编辑后保存核对".to_string());
        }
        if delete_clicked {
            if catalog.scenarios.len() <= 1 {
                self.error = Some("场景目录至少保留一个场景".to_string());
            } else {
                catalog.scenarios.remove(self.selected);
                self.selected = self.selected.min(catalog.scenarios.len() - 1);
                self.message = Some("已删除场景，保存后生效".to_string());
            }
        }
        ui.separator();
        let Some(row) = catalog.scenarios.get_mut(self.selected) else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.label("场景 id");
            ui.add(egui::TextEdit::singleline(&mut row.id).desired_width(190.0));
            ui.label("split");
            egui::ComboBox::from_id_salt("scenario_panel_split")
                .selected_text(row.split.clone())
                .show_ui(ui, |ui| {
                    for split in SPLITS {
                        ui.selectable_value(&mut row.split, split.to_string(), split);
                    }
                });
            ui.label("需求种子");
            ui.add(egui::TextEdit::singleline(&mut row.demand_seed).desired_width(90.0));
            ui.label("交互种子");
            ui.add(egui::TextEdit::singleline(&mut row.interaction_seed).desired_width(90.0));
        });
        ui.add_space(4.0);
        demand_curve_ui(
            ui,
            "主线需求曲线（highM 路段 1；三段 0–900 / 900–2700 / 2700–3610 s）",
            &mut row.mainline_pct,
            &MAINLINE_BASE_VOLUMES,
        );
        demand_curve_ui(
            ui,
            "匝道需求曲线（highM 路段 5）",
            &mut row.ramp_pct,
            &RAMP_BASE_VOLUMES,
        );
        ui.separator();
        let mainline_volumes = row.mainline_volumes();
        let ramp_volumes = row.ramp_volumes();
        ui.label(format!(
            "核对 · 主线分段 {} = {} 辆（基准总量 {} 辆）；匝道分段 {} = {} 辆（基准总量 {} 辆）；合计 {} 辆",
            summarize_segment_volumes(&mainline_volumes),
            row.mainline_total(),
            MAINLINE_BASE_VOLUMES.iter().sum::<i64>(),
            summarize_segment_volumes(&ramp_volumes),
            row.ramp_total(),
            RAMP_BASE_VOLUMES.iter().sum::<i64>(),
            row.mainline_total() + row.ramp_total(),
        ));
        let validation = {
            let snapshot = catalog.clone();
            validate_catalog(&snapshot)
        };
        match validation {
            Ok(()) => {
                ui.colored_label(
                    Color32::from_rgb(130, 210, 140),
                    format!("目录校验通过：{scenario_count} 个场景，id 与有效输入均唯一"),
                );
            }
            Err(error) => {
                ui.colored_label(Color32::from_rgb(255, 110, 110), format!("目录校验未通过：{error}"));
            }
        }
    }
}

fn summarize_segment_volumes(volumes: &[i128; 3]) -> String {
    format!("{} + {} + {}", volumes[0], volumes[1], volumes[2])
}

fn demand_curve_ui(
    ui: &mut egui::Ui,
    title: &str,
    pcts: &mut [i64; 3],
    base: &[i64; 3],
) {
    ui.strong(title);
    ui.small("拖动画布内曲线按纵轴百分比修改；或使用下方数值框。纵轴 0–300%，分段边界 900/2700/3610 s。");
    let width = ui.available_width().max(240.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 150.0), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, Color32::from_rgb(22, 24, 29));
    let plot = Rect::from_min_max(
        pos2(rect.left() + 42.0, rect.top() + 8.0),
        pos2(rect.right() - 10.0, rect.bottom() - 18.0),
    );
    if plot.width() <= 1.0 || plot.height() <= 1.0 {
        return;
    }
    let y_of = |pct: i64| -> f32 {
        let t = (pct as f32 / PCT_CHART_MAX).clamp(0.0, 1.0);
        plot.bottom() - plot.height() * t
    };
    for step in 0..=6 {
        let pct = step * 50;
        let y = y_of(pct);
        painter.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 18)),
        );
        painter.text(
            pos2(plot.left() - 4.0, y),
            Align2::RIGHT_CENTER,
            format!("{pct}%"),
            FontId::proportional(10.0),
            Color32::from_gray(170),
        );
    }
    for (index, (start, end)) in SEGMENTS.iter().enumerate() {
        let x0 = x_from_time(*start as f32, plot);
        let x1 = x_from_time(*end as f32, plot);
        let y = y_of(pcts[index]);
        let color = if index % 2 == 0 {
            Color32::from_rgb(84, 170, 255)
        } else {
            Color32::from_rgb(255, 150, 70)
        };
        painter.rect_filled(
            Rect::from_min_max(pos2(x0, y), pos2(x1, plot.bottom())),
            0.0,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26),
        );
        painter.line_segment(
            [pos2(x0, y), pos2(x1, y)],
            Stroke::new(2.0, color),
        );
        let handle = pos2((x0 + x1) * 0.5, y);
        painter.circle_filled(handle, 5.0, color);
        painter.circle_stroke(handle, 5.0, Stroke::new(1.0, Color32::from_gray(235)));
        painter.text(
            pos2((x0 + x1) * 0.5, y - 8.0),
            Align2::CENTER_BOTTOM,
            format!("{}% → {} 辆", pcts[index], scaled_volume(base[index], pcts[index])),
            FontId::proportional(11.0),
            Color32::from_gray(220),
        );
        painter.text(
            pos2((x0 + x1) * 0.5, plot.bottom() + 3.0),
            Align2::CENTER_TOP,
            format!("{start}–{end} s"),
            FontId::proportional(10.0),
            Color32::from_gray(170),
        );
    }
    if response.is_pointer_button_down_on() || response.dragged() {
        if let Some(pos) = response.interact_pointer_pos() {
            if plot.contains(pos) {
                let segment = segment_from_chart_x(pos.x, plot);
                let pct = pct_from_chart_y(pos.y, plot);
                pcts[segment] = pct;
            }
        }
    }
    ui.horizontal_wrapped(|ui| {
        for index in 0..3 {
            let (start, end) = SEGMENTS[index];
            ui.label(format!("段{} {start}–{end}s", index + 1));
            ui.add(
                egui::DragValue::new(&mut pcts[index])
                    .range(1..=1_000_000)
                    .speed(1.0)
                    .suffix("%"),
            );
            let volume = scaled_volume(base[index], pcts[index]);
            ui.small(format!(
                "基准 {} 辆 · 有效 {} 辆 · λ {:.3} 辆/s（约 {:.0} 辆/h）",
                base[index],
                volume,
                segment_lambda(volume, index),
                segment_lambda(volume, index) * 3600.0
            ));
            if index < 2 {
                ui.separator();
            }
        }
    });
}

/// 合成/任意路网的 `<carInput>` 需求视图（按实际 carInput 逐段，不套 highM 主线/匝道三段）。
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkDemandInput {
    pub index: usize,
    pub cino: i32,
    pub ci_name: String,
    pub road_no: i32,
    pub start_time: f64,
    pub end_time: f64,
    pub base_volume: f64,
    pub volume: f64,
}

/// 派生路网副本保存并重开核对的结果。
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkDemandSaved {
    pub path: PathBuf,
    pub sha256: String,
    pub total_volume: f64,
    pub inputs: Vec<NetworkDemandInput>,
}

/// 任意可解析路网的需求编辑模型（id=行序号；原文件只读，派生副本另存）。
#[derive(Debug, Clone)]
pub struct NetworkDemandModel {
    pub source_path: PathBuf,
    pub source_sha256: String,
    model: NetworkEditModel,
    invalid_uniform_input: Option<usize>,
    pub inputs: Vec<NetworkDemandInput>,
    /// 本会话上一次成功写出的派生副本。只有它可以被再次覆盖：其余已存在路径一律拒绝，
    /// 否则把输出填成 `networks/` 或预注册路网就会静默替换冻结资产。
    last_saved: Option<PathBuf>,
}

pub(crate) fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for index in 0..16 {
            w[index] = u32::from_be_bytes([
                chunk[index * 4],
                chunk[index * 4 + 1],
                chunk[index * 4 + 2],
                chunk[index * 4 + 3],
            ]);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7)
                ^ w[index - 15].rotate_right(18)
                ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17)
                ^ w[index - 2].rotate_right(19)
                ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[index])
                .wrapping_add(w[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    h.iter().map(|value| format!("{value:08x}")).collect()
}

fn validate_demand_topology(model: &NetworkEditModel) -> Result<(), String> {
    let roads: std::collections::BTreeSet<i32> = model.routes().iter().map(|r| r.road_no).collect();
    let inputs = model.car_inputs();
    if inputs.is_empty() {
        return Err("不支持的拓扑：路网没有 <carInput> 需求输入，无法按入口分段编辑".to_string());
    }
    let mut cinos = std::collections::BTreeSet::new();
    for (index, input) in inputs.iter().enumerate() {
        if !cinos.insert(input.cino) {
            return Err(format!("不支持的拓扑：第 {} 条 carInput 的 cino={} 重复", index + 1, input.cino));
        }
        if !roads.contains(&input.road_no) {
            return Err(format!(
                "不支持的拓扑：第 {} 条 carInput 指向不存在的入口路段 roadNo={}",
                index + 1,
                input.road_no
            ));
        }
        if !(input.start_time.is_finite() && input.end_time.is_finite())
            || input.start_time < 0.0
            || input.end_time < input.start_time
        {
            return Err(format!("不支持的拓扑：第 {} 条 carInput 的时段非法", index + 1));
        }
        if !input.volume.is_finite() || input.volume < 0.0 {
            return Err(format!("不支持的拓扑：第 {} 条 carInput 的 volume 非法", index + 1));
        }
    }
    Ok(())
}

/// 读取任意路网文件（base64 或明文）并提取实际 `carInput` 分段需求。
pub fn load_network_demand(path: &Path) -> Result<NetworkDemandModel, String> {
    let bytes = fs::read(path).map_err(|error| format!("读取路网 {} 失败：{error}", path.display()))?;
    let source_sha256 = sha256_hex(&bytes);
    let text = std::str::from_utf8(&bytes).map_err(|err| format!("路网不是 UTF-8：{err}"))?;
    let model = NetworkEditModel::from_text(text)?;
    validate_demand_topology(&model)?;
    // 普通编辑允许小数，并把缺失流量读作零。统一缩放须保留载入时的属性校验结果。
    let invalid_uniform_input = model.doc().root().find_all("carInput").iter().position(|row| {
        !row.attr("volume").is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
    });
    let inputs = model
        .car_inputs()
        .iter()
        .enumerate()
        .map(|(index, input)| NetworkDemandInput {
            index,
            cino: input.cino,
            ci_name: input.ci_name.clone(),
            road_no: input.road_no,
            start_time: input.start_time,
            end_time: input.end_time,
            base_volume: input.volume,
            volume: input.volume,
        })
        .collect();
    Ok(NetworkDemandModel {
        source_path: path.to_path_buf(),
        source_sha256,
        model,
        invalid_uniform_input,
        inputs,
        last_saved: None,
    })
}

impl NetworkDemandModel {
    pub fn total_volume(&self) -> f64 {
        self.inputs.iter().map(|row| row.volume).sum()
    }

    pub fn base_total_volume(&self) -> f64 {
        self.inputs.iter().map(|row| row.base_volume).sum()
    }

    pub fn percent(&self, index: usize) -> Option<f64> {
        let row = self.inputs.get(index)?;
        (row.base_volume > 0.0).then_some(row.volume / row.base_volume * 100.0)
    }

    pub fn set_volume(&mut self, index: usize, volume: f64) -> Result<(), String> {
        if !volume.is_finite() || volume < 0.0 {
            return Err("车辆流量须为非负有限数".to_string());
        }
        let row = self
            .inputs
            .get_mut(index)
            .ok_or_else(|| format!("carInput 索引越界：{index}"))?;
        let mut current: CarInputEdit = self
            .model
            .car_inputs()
            .get(index)
            .cloned()
            .ok_or_else(|| format!("carInput 索引越界：{index}"))?;
        current.volume = volume;
        self.model.update_car_input(index, current)?;
        row.volume = volume;
        Ok(())
    }

    /// 按基准量百分比缩放：`(volume×pct+50)//100`（与场景目录和高M契约同口径）。
    pub fn set_percent(&mut self, index: usize, pct: f64) -> Result<(), String> {
        if !pct.is_finite() || pct <= 0.0 {
            return Err("百分比须为正有限数".to_string());
        }
        let base = self
            .inputs
            .get(index)
            .map(|row| row.base_volume)
            .ok_or_else(|| format!("carInput 索引越界：{index}"))?;
        let volume = ((base * pct + 50.0) / 100.0).floor().max(0.0);
        self.set_volume(index, volume)
    }

    /// 从载入时的整数流量逐条四舍五入。任一条失败时保留全部编辑。
    pub fn set_uniform_percent(&mut self, pct: i32) -> Result<(), String> {
        if !crate::experiment::demand_percentages().contains(&pct) {
            return Err(format!("不支持的需求倍率 {pct}%"));
        }
        if let Some(index) = self.invalid_uniform_input {
            return Err(format!("第 {} 条 carInput 缺少非负整数 volume", index + 1));
        }
        let mut candidate = self.clone();
        // 编辑器用 f64 存储流量，超过此界限无法逐辆精确表示。
        const MAX_EXACT: i64 = (1 << f64::MANTISSA_DIGITS) - 1;
        for (index, row) in self.inputs.iter().enumerate() {
            let base = row.base_volume;
            if !(0.0..=MAX_EXACT as f64).contains(&base) || base.fract() != 0.0 {
                return Err(format!("第 {} 条 carInput 基准流量须为可精确表示的非负整数", index + 1));
            }
            let volume = scaled_volume(base as i64, i64::from(pct));
            if volume > i128::from(MAX_EXACT) {
                return Err(format!("第 {} 条 carInput 缩放后流量超出精确整数范围", index + 1));
            }
            candidate.set_volume(index, volume as f64)?;
        }
        *self = candidate;
        Ok(())
    }

    fn sync_model(&mut self) -> Result<(), String> {
        for (index, row) in self.inputs.iter().enumerate() {
            let mut current = self
                .model
                .car_inputs()
                .get(index)
                .cloned()
                .ok_or_else(|| format!("carInput 索引越界：{index}"))?;
            if (current.volume - row.volume).abs() > 0.0 {
                current.volume = row.volume;
                self.model.update_car_input(index, current)?;
            }
        }
        Ok(())
    }

    /// 写出派生副本（不覆盖源文件与预注册资产），重开逐入口核对时段/流量/总量与文件指纹。
    pub fn save_derived(&mut self, out_path: &Path) -> Result<NetworkDemandSaved, String> {
        let source_abs = fs::canonicalize(&self.source_path).unwrap_or_else(|_| self.source_path.clone());
        let target_abs = if out_path.exists() {
            fs::canonicalize(out_path).unwrap_or_else(|_| out_path.to_path_buf())
        } else {
            let parent = out_path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            let parent_abs = fs::canonicalize(&parent).unwrap_or(parent);
            parent_abs.join(out_path.file_name().unwrap_or_default())
        };
        if source_abs == target_abs {
            return Err("署名派生副本不得覆盖原始路网或预注册资产，请另选输出路径".to_string());
        }
        // 提示写「不覆盖原始资产」、错误串写「不得覆盖预注册资产」，但此前的实现只比当前源
        // 文件：把输出填成 networks/ 下的冻结路网会被静默原子替换，重开核对只比内存与落盘
        // 照样通过。只允许覆盖本会话自己刚写出的那份副本，其它既存目标一律拒绝。
        if out_path.exists() {
            let previous = self
                .last_saved
                .as_ref()
                .and_then(|path| fs::canonicalize(path).ok());
            if previous.as_deref() != Some(target_abs.as_path()) {
                return Err(format!(
                    "目标文件已存在：{}。派生副本只覆盖本会话刚保存的副本，不得覆盖其它路网或预注册资产；请换新路径，或先删除确认不再需要",
                    out_path.display()
                ));
            }
        }
        self.sync_model()?;
        self.model.save_and_validate(out_path)?;
        // 落盘成功即登记：后续重开核对若失败，用户修正输入后重试同一路径不应被
        // 「目标已存在」挡住——那份文件正是本程序刚写出的。
        self.last_saved = Some(out_path.to_path_buf());
        let saved_bytes = fs::read(out_path)
            .map_err(|error| format!("读取已保存路网 {} 失败：{error}", out_path.display()))?;
        let sha256 = sha256_hex(&saved_bytes);
        let reopened = load_network_demand(out_path)?;
        if reopened.inputs.len() != self.inputs.len() {
            return Err("重开核对失败：carInput 数量与内存不一致".to_string());
        }
        for (want, got) in self.inputs.iter().zip(&reopened.inputs) {
            if want.road_no != got.road_no
                || want.cino != got.cino
                || (want.start_time - got.start_time).abs() > 1e-9
                || (want.end_time - got.end_time).abs() > 1e-9
                || (want.volume - got.volume).abs() > 1e-9
            {
                return Err(format!(
                    "重开核对失败：road{} 时段/流量不一致（期望 {}-{} s/{}, 实际 {}-{} s/{}）",
                    want.road_no, want.start_time, want.end_time, want.volume,
                    got.start_time, got.end_time, got.volume
                ));
            }
        }
        let total_volume = self.total_volume();
        if (total_volume - reopened.total_volume()).abs() > 1e-9 {
            return Err("重开核对失败：总量与内存不一致".to_string());
        }
        Ok(NetworkDemandSaved {
            path: out_path.to_path_buf(),
            sha256,
            total_volume,
            inputs: reopened.inputs,
        })
    }
}

/// 合成/任意路网需求编辑浮窗（按实际 carInput 映射；与 highM 场景目录分离并保留原资产）。
#[derive(Debug, Clone)]
pub struct NetworkDemandPanel {
    pub visible: bool,
    pub source_path: String,
    pub output_path: String,
    model: Option<NetworkDemandModel>,
    saved: Option<NetworkDemandSaved>,
    apply_to_experiment: bool,
    handoff_path: Option<PathBuf>,
    error: Option<String>,
    message: Option<String>,
}

impl Default for NetworkDemandPanel {
    fn default() -> Self {
        Self {
            visible: false,
            source_path: String::new(),
            output_path: String::new(),
            model: None,
            saved: None,
            apply_to_experiment: false,
            handoff_path: None,
            error: None,
            message: None,
        }
    }
}

impl NetworkDemandPanel {
    pub fn load_path(&mut self, path: &Path) -> bool {
        self.source_path = path.display().to_string();
        match load_network_demand(path) {
            Ok(model) => {
                self.message = Some(format!(
                    "已加载 {} 条 carInput，总流量 {:.0} 辆；原始指纹 {}",
                    model.inputs.len(),
                    model.total_volume(),
                    model.source_sha256
                ));
                self.model = Some(model);
                self.saved = None;
                self.handoff_path = None;
                self.error = None;
                true
            }
            Err(error) => {
                self.model = None;
                self.saved = None;
                self.handoff_path = None;
                self.error = Some(error);
                self.message = None;
                false
            }
        }
    }

    pub fn save_derived(&mut self) -> bool {
        let handoff = self.apply_to_experiment;
        let Some(model) = self.model.as_mut() else {
            self.error = Some("尚未加载网络文件".to_string());
            return false;
        };
        let path = self.output_path.trim();
        if path.is_empty() {
            self.error = Some("请填写派生副本输出路径".to_string());
            return false;
        }
        match model.save_derived(Path::new(path)) {
            Ok(saved) => {
                let mut message = format!(
                    "已保存派生副本并重开核对：{} 条 carInput，总流量 {:.0} 辆，文件 SHA256={}",
                    saved.inputs.len(), saved.total_volume, saved.sha256
                );
                if handoff {
                    message.push_str("（实验任务会按需求倍率统一缩放每条 carInput）");
                }
                self.message = Some(message);
                if handoff {
                    self.handoff_path = Some(PathBuf::from(path));
                    self.apply_to_experiment = false;
                }
                self.saved = Some(saved);
                self.error = None;
                true
            }
            Err(error) => {
                self.error = Some(error);
                self.message = None;
                false
            }
        }
    }

    /// 从实验面板打开编辑器，并把下一次成功保存回传给实验面板。
    pub fn open_for_experiment(&mut self) {
        self.apply_to_experiment = true;
        self.visible = true;
    }

    /// 取出实验面板请求的最新派生路网路径。
    pub fn take_experiment_path(&mut self) -> Option<PathBuf> {
        self.handoff_path.take()
    }

    pub fn window_ui(&mut self, ctx: &egui::Context) {
        if !self.visible {
            // 工具栏按钮可以把 visible 直接置 false，不经过下面的窗口关闭分支；
            // 不可见的面板不许保留「本次保存回传实验」的意图。
            self.apply_to_experiment = false;
            return;
        }
        let mut open = self.visible;
        egui::Window::new("合成路网需求")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([980.0, 700.0])
            .show(ctx, |ui| self.ui(ui));
        self.visible = open;
        if !open {
            self.apply_to_experiment = false;
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        let mut load_clicked = false;
        let mut save_clicked = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("路网文件");
            ui.add(
                egui::TextEdit::singleline(&mut self.source_path)
                    .desired_width(420.0)
                    .hint_text("canonical/派生路网 xml（按实际 carInput 分段）"),
            );
            if ui.button("加载").clicked() {
                load_clicked = true;
            }
            ui.label("派生副本输出");
            ui.add(
                egui::TextEdit::singleline(&mut self.output_path)
                    .desired_width(300.0)
                    .hint_text("新文件路径（不覆盖原始资产）"),
            );
            if ui.button("保存派生副本并重开核对").clicked() {
                save_clicked = true;
            }
        });
        if load_clicked {
            let path = PathBuf::from(self.source_path.trim());
            self.load_path(&path);
        }
        if save_clicked {
            self.save_derived();
        }
        if let Some(error) = &self.error {
            ui.colored_label(Color32::from_rgb(255, 110, 110), error);
        }
        if let Some(message) = &self.message {
            ui.colored_label(Color32::from_rgb(130, 210, 140), message);
        }
        ui.small("按实际 <carInput> 逐段编辑（多入口高速 2 条、非对称信号路口 2 条、highM 6 条均可）；highM 场景目录与三段曲线语义仍由「场景管理」保留");
        ui.small("保存后，实验以副本流量为新基准。若要直接使用副本中的流量，实验倍率只选 100%。");
        let Some(model) = self.model.as_mut() else {
            ui.label("请加载路网 XML（或 base64 包装 XML）。不支持的拓扑会显示明确错误。");
            return;
        };
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label("按载入时的基准流量统一重算全部时段");
            for &pct in crate::experiment::demand_percentages() {
                if ui.button(format!("{pct}%")).clicked() {
                    self.error = model.set_uniform_percent(pct).err();
                }
            }
        });
        let mut edits: Vec<(usize, f64)> = Vec::new();
        let mut percent_edits: Vec<(usize, f64)> = Vec::new();
        egui::Grid::new("network_demand_grid")
            .num_columns(7)
            .striped(true)
            .show(ui, |ui| {
                for header in ["#", "入口 roadNo", "cino/名称", "时段 s", "基准流量", "流量", "百分比"] {
                    ui.strong(header);
                }
                ui.end_row();
                for row in &model.inputs {
                    ui.label((row.index + 1).to_string());
                    ui.label(row.road_no.to_string());
                    ui.label(format!("{} / {}", row.cino, row.ci_name));
                    ui.label(format!("{:.0}–{:.0}", row.start_time, row.end_time));
                    ui.label(format!("{:.0}", row.base_volume));
                    let mut volume = row.volume;
                    if ui
                        .add(egui::DragValue::new(&mut volume)
                            .range(0.0..=1_000_000.0)
                            .clamp_existing_to_range(false)
                            .speed(1.0))
                        .changed()
                    {
                        edits.push((row.index, volume));
                    }
                    let mut pct = model.percent(row.index).unwrap_or(100.0);
                    if ui
                        .add(egui::DragValue::new(&mut pct)
                            .range(1.0..=1_000_000.0)
                            .clamp_existing_to_range(false)
                            .speed(1.0)
                            .suffix("%"))
                        .changed()
                    {
                        percent_edits.push((row.index, pct));
                    }
                    ui.end_row();
                }
            });
        for (index, volume) in edits {
            if let Err(error) = model.set_volume(index, volume) {
                self.error = Some(error.clone());
                ui.colored_label(Color32::from_rgb(255, 110, 110), error);
            }
        }
        for (index, pct) in percent_edits {
            if let Err(error) = model.set_percent(index, pct) {
                self.error = Some(error.clone());
                ui.colored_label(Color32::from_rgb(255, 110, 110), error);
            }
        }
        ui.label(format!(
            "总量核对：{} 条 carInput，基准总量 {:.0} 辆，当前总量 {:.0} 辆；原始文件 SHA256={}",
            model.inputs.len(),
            model.base_total_volume(),
            model.total_volume(),
            model.source_sha256
        ));
        if let Some(saved) = &self.saved {
            ui.label(format!(
                "最近保存：{} · 文件 SHA256={} · 总量 {:.0} 辆",
                saved.path.display(), saved.sha256, saved.total_volume
            ));
        }
        let _ = ui;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    /// ADR-23 种子语法的边界表：`default` 与 `"0"` 合法，前导零/超长/非 ASCII 数字一律拒绝。
    ///
    /// 可失败性：删掉 `"0"` 的早退分支 ⇒ `"0"` 被前导零规则拒绝 ⇒ 红；把 `len > 20` 改成
    /// `>= 20` ⇒ `u64::MAX` 被拒 ⇒ 红。
    #[test]
    fn valid_seed_boundary_table_is_the_single_syntax() {
        for good in ["default", "0", "7", "18446744073709551615"] {
            assert!(valid_seed(good), "应接受 {good:?}");
        }
        for bad in [
            "",
            "00",
            "01",
            "07",
            "-1",
            " 0",
            "0 ",
            "+0",
            "１",
            "18446744073709551616",
            "184467440737095516150",
            "default ",
            "Default",
        ] {
            assert!(!valid_seed(bad), "应拒绝 {bad:?}");
        }
    }

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    fn temp_catalog_path(tag: &str) -> PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir()
            .join(format!("liikesim_gui_scenario_{}_{}_{}", std::process::id(), tag, id))
            .join("catalog.json")
    }

    fn sample_catalog() -> ScenarioCatalog {
        ScenarioCatalog {
            network: "highM".into(),
            scenarios: vec![
                ScenarioRow {
                    id: "base".into(),
                    split: "train".into(),
                    mainline_pct: [100, 100, 100],
                    ramp_pct: [100, 100, 100],
                    demand_seed: "7".into(),
                    interaction_seed: "7".into(),
                },
                ScenarioRow {
                    id: "peak".into(),
                    split: "validation".into(),
                    mainline_pct: [75, 100, 125],
                    ramp_pct: [100, 75, 125],
                    demand_seed: "17".into(),
                    interaction_seed: "default".into(),
                },
            ],
        }
    }

    #[test]
    fn embedded_catalog_parses_and_base_scenario_matches_plan_contract() {
        let catalog = parse_catalog(EMBEDDED_CATALOG).expect("内嵌场景目录可解析");
        assert_eq!(catalog.scenarios.len(), 17);
        let base = catalog
            .scenarios
            .iter()
            .find(|row| row.id == "train-base-d7-i7")
            .expect("基准场景存在");
        assert_eq!(base.volumes(), [438, 1650, 438, 150, 500, 150]);
        assert_eq!((base.mainline_total(), base.ramp_total()), (2526, 800));
    }

    #[test]
    fn scaling_matches_plan_contract_rounding_and_scalar_normalizes() {
        assert_eq!(scaled_volume(438, 125), 548);
        assert_eq!(scaled_volume(1650, 75), 1238);
        assert_eq!(scaled_volume(150, 100), 150);
        assert_eq!(scaled_volume(500, 75), 375);
        let catalog = parse_catalog(
            r#"{"schema_version":1,"network":"highM","scenarios":[
                {"id":"s1","split":"train","mainline_pct":125,"ramp_pct":[75,100,125]}
            ]}"#,
        )
        .expect("标量百分比按三段展开");
        let row = &catalog.scenarios[0];
        assert_eq!(row.mainline_pct, [125, 125, 125]);
        assert_eq!(row.ramp_pct, [75, 100, 125]);
        assert_eq!((row.demand_seed.as_str(), row.interaction_seed.as_str()), ("default", "default"));
        assert!((segment_lambda(501, 1) - 501.0 / 1801.0).abs() < 1e-12);
    }

    #[test]
    fn normalize_scenario_row_reuses_catalog_read_tolerance() {
        let row = normalize_scenario_row(&json!({
            "id": "train-base-d7-i7",
            "split": "train",
            "mainline_pct": 100,
            "ramp_pct": [75, 100, 125]
        }))
        .expect("标量百分比 + 缺省种子可规范化");
        assert_eq!(row.mainline_pct, [100, 100, 100]);
        assert_eq!(row.ramp_pct, [75, 100, 125]);
        assert_eq!(
            (row.demand_seed.as_str(), row.interaction_seed.as_str()),
            ("default", "default")
        );
        assert_eq!(row.to_json()["mainline_pct"], json!([100, 100, 100]));
        assert!(
            normalize_scenario_row(&json!({"id": "train-base-d7-i7", "split": "train"})).is_err(),
            "缺 ramp_pct 必须拒绝"
        );
    }

    #[test]
    fn validation_rejects_bad_fields_duplicate_ids_and_duplicate_inputs() {
        let mut bad_id = sample_catalog();
        bad_id.scenarios[0].id = "-bad".into();
        assert!(validate_catalog(&bad_id).unwrap_err().contains("场景 id 非法"));

        let mut bad_seed = sample_catalog();
        bad_seed.scenarios[0].demand_seed = "07".into();
        assert!(validate_catalog(&bad_seed).unwrap_err().contains("demand_seed 非法"));

        let mut bad_pct = sample_catalog();
        bad_pct.scenarios[0].ramp_pct[1] = 0;
        assert!(validate_catalog(&bad_pct).unwrap_err().contains("必须为正整数"));

        let mut duplicate_id = sample_catalog();
        duplicate_id.scenarios[1].id = "base".into();
        assert!(validate_catalog(&duplicate_id).unwrap_err().contains("场景 id 重复"));

        let mut duplicate_input = sample_catalog();
        duplicate_input.scenarios[1].mainline_pct = [100, 100, 100];
        duplicate_input.scenarios[1].ramp_pct = [100, 100, 100];
        duplicate_input.scenarios[1].demand_seed = "7".into();
        duplicate_input.scenarios[1].interaction_seed = "7".into();
        let error = validate_catalog(&duplicate_input).unwrap_err();
        assert!(error.contains("重复的有效输入"), "{error}");
    }

    #[test]
    fn save_and_reload_preserves_edited_curves_and_totals() {
        let path = temp_catalog_path("save");
        let catalog = sample_catalog();
        save_catalog_file(&path, &catalog).expect("保存成功");
        let mut loaded = load_catalog_file(&path).expect("重新载入成功");
        assert_eq!(loaded, catalog);
        loaded.scenarios[0].mainline_pct = [90, 110, 150];
        loaded.scenarios[0].ramp_pct = [80, 120, 81];
        loaded.scenarios[0].interaction_seed = "0".into();
        save_catalog_file(&path, &loaded).expect("编辑后保存成功");
        let reopened = load_catalog_file(&path).expect("二次重开成功");
        assert_eq!(reopened, loaded);
        let row = &reopened.scenarios[0];
        assert_eq!(row.mainline_volumes(), [394, 1815, 657]);
        assert_eq!(row.ramp_volumes(), [120, 600, 122]);
        assert_eq!(row.mainline_total(), 394 + 1815 + 657);
        assert_eq!(row.ramp_total(), 120 + 600 + 122);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn invalid_catalog_is_not_written() {
        let path = temp_catalog_path("invalid");
        let mut catalog = sample_catalog();
        catalog.scenarios[1].split = "unknown".into();
        assert!(save_catalog_file(&path, &catalog).is_err());
        assert!(!path.exists(), "校验失败不得写盘");
    }

    #[test]
    fn chart_axis_helpers_map_pointer_to_segment_and_pct() {
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 300.0));
        assert_eq!(segment_from_chart_x(10.0, rect), 0);
        assert_eq!(segment_from_chart_x(120.0, rect), 1);
        assert_eq!(segment_from_chart_x(350.0, rect), 2);
        assert_eq!(pct_from_chart_y(rect.top(), rect), PCT_CHART_MAX as i64);
        assert_eq!(pct_from_chart_y(rect.bottom(), rect), 1);
        let mid = rect.center().y;
        assert_eq!(pct_from_chart_y(mid, rect), (PCT_CHART_MAX as i64 / 2));
    }

    #[test]
    fn panel_saves_reopens_and_reports_flow_check() {
        let path = temp_catalog_path("panel");
        save_catalog_file(&path, &sample_catalog()).expect("写初始目录");
        let mut panel = ScenarioPanel::default();
        assert!(panel.load_path(&path));
        {
            let catalog = panel.catalog.as_mut().unwrap();
            catalog.scenarios[0].mainline_pct[0] = 110;
        }
        assert!(panel.save_and_reopen());
        let message = panel.message.clone().unwrap_or_default();
        assert!(message.contains("重开核对") && message.contains("主线分段"), "{message}");
        let reopened = load_catalog_file(&path).unwrap();
        assert_eq!(reopened, *panel.catalog.as_ref().unwrap());
        assert_eq!(reopened.scenarios[0].mainline_pct[0], 110);
        assert_eq!(reopened.scenarios[0].mainline_volumes()[0], 482);
        let mut fresh = ScenarioPanel::default();
        assert!(fresh.load_path(&path));
        assert_eq!(fresh.catalog.as_ref().unwrap(), &reopened);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn scenario_window_renders_headlessly() {
        let path = temp_catalog_path("ui");
        save_catalog_file(&path, &sample_catalog()).expect("写初始目录");
        let mut panel = ScenarioPanel::default();
        assert!(panel.load_path(&path));
        panel.visible = true;
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 900.0))),
            ..Default::default()
        };
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| panel.window_ui(ui.ctx()));
        });
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn network_demand_sha256_matches_known_vectors_and_canonical_file() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let path = root.join("networks/multi_entry_exit_highway.xml");
        let bytes = fs::read(&path).expect("canonical network");
        assert_eq!(
            sha256_hex(&bytes),
            "4b9714852fa889363a7ce08138445f96ee9a568f20ebb83cb4db4ed2446d48c7"
        );
    }

    #[test]
    fn synthetic_network_demand_maps_carinputs_and_roundtrips_derived_copy() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let multi = root.join("networks/multi_entry_exit_highway.xml");
        let original_bytes = fs::read(&multi).unwrap();
        let mut model = load_network_demand(&multi).expect("读取多入口高速 carInput");
        assert_eq!(model.inputs.len(), 2);
        assert_eq!(model.inputs[0].road_no, 1);
        assert_eq!(model.inputs[0].start_time, 0.0);
        assert_eq!(model.inputs[0].end_time, 300.0);
        assert_eq!(model.inputs[0].volume, 180.0);
        assert_eq!(model.inputs[1].road_no, 5);
        assert_eq!(model.inputs[1].volume, 90.0);
        model.set_percent(0, 150.0).unwrap();
        assert_eq!(model.inputs[0].volume, 270.0);
        model.set_volume(1, 45.0).unwrap();
        assert_eq!(model.total_volume(), 315.0);
        assert_eq!(model.base_total_volume(), 270.0);
        let tmp = std::env::temp_dir().join(format!(
            "liikesim_gui_demand_{}_{}.xml",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::SeqCst)
        ));
        let saved = model.save_derived(&tmp).expect("保存派生副本");
        assert_eq!(saved.sha256, sha256_hex(&fs::read(&tmp).unwrap()));
        assert_eq!(saved.total_volume, 315.0);
        assert_eq!(saved.inputs[0].volume, 270.0);
        assert_eq!(saved.inputs[1].volume, 45.0);
        assert_eq!(fs::read(&multi).unwrap(), original_bytes, "原路网不得被改写");
        let reopened = load_network_demand(&tmp).expect("派生副本可重新加载");
        assert_eq!(reopened.inputs.len(), 2);
        assert_eq!(reopened.inputs[0].volume, 270.0);
        assert_eq!(reopened.inputs[1].volume, 45.0);
        let loaded = liikesim_rs::network::load_network(&tmp).expect("仿真核可加载派生副本");
        assert_eq!(loaded.car_inputs.len(), 2);
        assert_eq!(loaded.car_inputs[0].volume, 270.0);
        assert_eq!(loaded.car_inputs[1].volume, 45.0);
        assert!(model.save_derived(&multi).is_err(), "拒绝覆盖原始路网");

        let asymmetric = root.join("networks/signalized_intersection_asymmetric.xml");
        let mut signal = load_network_demand(&asymmetric).expect("读取非对称信号路口 carInput");
        assert_eq!(signal.inputs.len(), 2);
        assert_eq!(
            signal.inputs.iter().map(|row| row.volume).collect::<Vec<_>>(),
            vec![60.0, 30.0]
        );
        assert!(signal.inputs.iter().all(|row| row.start_time == 0.0 && row.end_time == 200.0));
        signal.set_percent(0, 50.0).unwrap();
        assert_eq!(signal.inputs[0].volume, 30.0);
        let out2 = std::env::temp_dir().join(format!(
            "liikesim_gui_demand_sig_{}_{}.xml",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::SeqCst)
        ));
        let saved2 = signal.save_derived(&out2).expect("保存信号路口派生副本");
        assert_eq!(saved2.total_volume, 60.0);
        let _ = fs::remove_file(&tmp);
        let _ = fs::remove_file(&out2);
    }

    /// 派生副本只能覆盖本会话刚写出的那份；其它已存在路网（尤其 `networks/` 下的冻结资产）
    /// 必须拒绝且不被改写。提示与错误串早就声称「不覆盖原始/预注册资产」，实现此前只比源文件。
    ///
    /// 可失败性：删掉「目标已存在」分支 ⇒ `save_derived(&other)` 成功 ⇒ 两条断言红。
    #[test]
    fn derived_copy_refuses_overwriting_files_it_did_not_write() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let multi = root.join("networks/multi_entry_exit_highway.xml");
        let mut model = load_network_demand(&multi).expect("读取多入口高速 carInput");
        let dir = std::env::temp_dir().join(format!(
            "liikesim_gui_demand_guard_{}_{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(dir.join("sub")).unwrap();
        let tmp = dir.join("derived.xml");
        model.save_derived(&tmp).expect("首次写出派生副本");
        model.save_derived(&tmp).expect("覆盖本会话刚写出的副本应放行");
        // 同一文件经 `sub/..` 绕回来的写法同样视为本会话产物：`Path` 的 `Eq` 不会归一 `..`，
        // 只有 `canonicalize` 能识别。
        let roundabout = dir.join("sub").join("..").join("derived.xml");
        model
            .save_derived(&roundabout)
            .expect("同一文件的另一种写法应放行");

        // 用临时副本扮演「另一份已存在路网」：测试不得把仓库里的冻结资产放在可写路径上，
        // 否则守卫一旦被变异掉，变异实验就会真的改写 `networks/`。
        let other = std::env::temp_dir().join(format!(
            "liikesim_gui_demand_existing_{}_{}.xml",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::SeqCst)
        ));
        fs::copy(
            root.join("networks/consecutive_merge_diverge_highway.xml"),
            &other,
        )
        .expect("复制既存路网副本");
        let before = fs::read(&other).unwrap();
        model.set_volume(0, 1.0).unwrap();
        let error = model
            .save_derived(&other)
            .expect_err("不得覆盖非本会话写出的既存路网");
        assert!(error.contains("已存在"), "错误串应说明目标已存在：{error}");
        assert_eq!(fs::read(&other).unwrap(), before, "既存路网未被改写");
        let _ = fs::remove_file(&other);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn uniform_percent_scales_each_carinput_and_preserves_total_conservation() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let multi = root.join("networks/multi_entry_exit_highway.xml");
        let mut model = load_network_demand(&multi).expect("读取多入口高速 carInput");
        let original = model.inputs.clone();
        model.set_volume(0, 1.0).unwrap();
        model.set_uniform_percent(125).unwrap();
        assert_eq!(model.total_volume(), 338.0);
        let tmp = std::env::temp_dir().join(format!(
            "liikesim_gui_uniform_{}_{}.xml",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::SeqCst)
        ));
        let saved = model.save_derived(&tmp).unwrap();
        assert_eq!(saved.total_volume, 338.0);
        assert_eq!(saved.inputs[0].volume, 225.0);
        assert_eq!(saved.inputs[1].volume, 113.0);
        fs::remove_file(tmp).unwrap();
        model.set_uniform_percent(100).unwrap();
        assert_eq!(model.inputs, original);
        assert_eq!(model.total_volume(), 270.0);

        let mut highm = load_network_demand(&root.join("networks/highM.xml")).unwrap();
        highm.set_uniform_percent(75).unwrap();
        assert_eq!(
            highm.inputs.iter().map(|row| row.volume).collect::<Vec<_>>(),
            [329.0, 1238.0, 329.0, 113.0, 375.0, 113.0]
        );
        assert_eq!(highm.total_volume(), 2497.0, "先加总再舍入会得到 2495");
    }

    #[test]
    fn uniform_percent_rejects_invalid_inputs_without_partial_updates() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut model = load_network_demand(&root.join("networks/multi_entry_exit_highway.xml")).unwrap();
        model.set_volume(0, 7.0).unwrap();
        assert!(model.set_uniform_percent(0).is_err());
        assert!(model.set_uniform_percent(101).is_err());
        model.inputs[1].base_volume = 1.5;
        let before = model.inputs.clone();
        assert!(model.set_uniform_percent(75).is_err());
        assert_eq!(model.inputs, before);
    }

    #[test]
    fn uniform_percent_requires_explicit_integer_volume_in_source() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let net = root.join("networks/multi_entry_exit_highway.xml");
        let xml = NetworkEditModel::from_file(&net).unwrap().doc().to_xml();
        let tmp = std::env::temp_dir().join(format!(
            "liikesim_volume_{}_{}.xml", std::process::id(), NEXT_ID.fetch_add(1, Ordering::SeqCst)
        ));
        for replacement in ["", "volume=\"90.5\"", "volume=\"9e1\""] {
            let bad = xml.replace("volume=\"90\"", replacement);
            assert_ne!(bad, xml);
            fs::write(&tmp, bad).unwrap();
            let mut model = load_network_demand(&tmp).unwrap();
            model.set_volume(0, 7.0).unwrap();
            let before = model.inputs.clone();
            assert!(model.set_uniform_percent(125).is_err(), "{replacement}");
            assert_eq!(model.inputs, before);
        }
        fs::remove_file(tmp).unwrap();
    }

    #[test]
    fn rendering_preserves_large_uniform_volumes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut panel = NetworkDemandPanel::default();
        assert!(panel.load_path(&root.join("networks/multi_entry_exit_highway.xml")));
        let model = panel.model.as_mut().unwrap();
        model.inputs[0].base_volume = 900_000.0;
        model.set_uniform_percent(125).unwrap();
        assert_eq!(model.inputs[0].volume, 1_125_000.0);
        let _ = crate::run_ui_headless(&egui::Context::default(), egui::RawInput::default(), |ui| {
            panel.ui(ui);
        });
        assert_eq!(panel.model.unwrap().inputs[0].volume, 1_125_000.0);
    }

    #[test]
    fn network_demand_rejects_unsupported_topology_and_renders_panel() {
        let tmp = std::env::temp_dir().join(format!(
            "liikesim_gui_demand_bad_{}_{}.xml",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::SeqCst)
        ));
        fs::write(
            &tmp,
            "<root><routes><route roadNo=\"1\" laneNum=\"1\" length=\"100\" width=\"3.5\" geom=\"[0,0;100,0]\"/></routes><lanes><lane roadsegId=\"1\" laneNo=\"1\" speed=\"30\" width=\"3.5\"/></lanes><nodes><node num=\"1\" x=\"0\" y=\"0\"/><node num=\"2\" x=\"100\" y=\"0\"/></nodes></root>",
        )
        .unwrap();
        let mut panel = NetworkDemandPanel::default();
        assert!(!panel.load_path(&tmp));
        assert!(panel.error.as_deref().unwrap_or("").contains("不支持的拓扑"));

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let multi = root.join("networks/multi_entry_exit_highway.xml");
        assert!(panel.load_path(&multi));
        let derived = std::env::temp_dir().join(format!(
            "liikesim_gui_demand_handoff_{}_{}.xml",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::SeqCst)
        ));
        panel.output_path = derived.display().to_string();
        panel.open_for_experiment();
        assert!(panel.save_derived());
        assert_eq!(panel.take_experiment_path(), Some(derived.clone()));
        assert!(panel.take_experiment_path().is_none());
        panel.visible = true;
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 900.0))),
            ..Default::default()
        };
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| panel.window_ui(ui.ctx()));
        });
        let _ = fs::remove_file(&tmp);
        let _ = fs::remove_file(&derived);
    }

    #[test]
    fn save_message_claims_scaling_only_from_experiment_entry() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut panel = NetworkDemandPanel::default();
        assert!(panel.load_path(&root.join("networks/multi_entry_exit_highway.xml")));

        let standalone = std::env::temp_dir().join(format!(
            "liikesim_gui_demand_standalone_{}_{}.xml",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::SeqCst)
        ));
        panel.output_path = standalone.display().to_string();
        assert!(panel.save_derived());
        let message = panel.message.clone().expect("保存成功消息");
        assert!(message.contains("已保存派生副本并重开核对"), "{message}");
        assert!(
            !message.contains("实验任务会按需求倍率"),
            "非实验入口保存不该声称实验会缩放：{message}"
        );
        assert!(
            panel.take_experiment_path().is_none(),
            "非实验入口不产生回传路径"
        );

        let from_experiment = std::env::temp_dir().join(format!(
            "liikesim_gui_demand_experiment_{}_{}.xml",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::SeqCst)
        ));
        panel.output_path = from_experiment.display().to_string();
        panel.open_for_experiment();
        assert!(panel.save_derived());
        let message = panel.message.clone().expect("保存成功消息");
        assert!(
            message.contains("实验任务会按需求倍率统一缩放每条 carInput"),
            "{message}"
        );
        assert_eq!(panel.take_experiment_path(), Some(from_experiment.clone()));

        let _ = fs::remove_file(standalone);
        let _ = fs::remove_file(from_experiment);
    }

    /// 工具栏把 `visible` 直接置 false 时不经过窗口关闭分支；
    /// 隐藏后再从工具栏打开保存，不得再声称实验会缩放，也不得回传实验当前地图。
    ///
    /// 可失败性：删掉 `window_ui` 不可见早退里的复位 ⇒ 缩放句与回传路径都出现 ⇒ 两条断言红。
    #[test]
    fn hidden_panel_drops_experiment_entry_intent() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut panel = NetworkDemandPanel::default();
        assert!(panel.load_path(&root.join("networks/multi_entry_exit_highway.xml")));
        panel.open_for_experiment();
        panel.visible = false;
        panel.window_ui(&egui::Context::default());

        panel.visible = true;
        let out = std::env::temp_dir().join(format!(
            "liikesim_gui_demand_hidden_{}_{}.xml",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::SeqCst)
        ));
        panel.output_path = out.display().to_string();
        assert!(panel.save_derived());
        let message = panel.message.clone().expect("保存成功消息");
        assert!(
            !message.contains("实验任务会按需求倍率"),
            "隐藏后的保存不该声称实验会缩放：{message}"
        );
        assert!(
            panel.take_experiment_path().is_none(),
            "隐藏后的面板不得回传实验地图"
        );
        let _ = fs::remove_file(out);
    }

    #[test]
    fn default_panel_resolves_catalog_from_repo_root_not_cwd() {
        let default_path = default_catalog_path();
        assert!(
            default_path.ends_with("benchmarks/vsl/scenarios/catalog.json"),
            "{}",
            default_path.display()
        );
        let mut panel = ScenarioPanel::default();
        assert!(panel.path.is_empty(), "默认路径留空，首次打开时解析");
        panel.visible = true;
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 900.0))),
            ..Default::default()
        };
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| panel.window_ui(ui.ctx()));
        });
        assert_eq!(panel.path, default_path.display().to_string());
        let catalog = panel.catalog.as_ref().expect("首次打开应载入目录");
        if default_path.is_file() {
            assert_eq!(catalog.scenarios.len(), 17);
            let message = panel.message.clone().unwrap_or_default();
            assert!(message.contains("已加载"), "{message}");
        } else {
            assert_eq!(catalog.scenarios.len(), 17);
            let message = panel.message.clone().unwrap_or_default();
            assert!(message.contains("内嵌") && message.contains("保存"), "{message}");
        }
    }

    /// 非 highM 目录可读可写：`network` 原值回写，不被重写成 `"highM"`。
    #[test]
    fn non_highm_catalog_keeps_its_network_on_round_trip() {
        let text = r#"{"schema_version":1,"network":"networks/orig_trunk_demo_a.xml","scenarios":[{"id":"a","split":"train","mainline_pct":100,"ramp_pct":100,"demand_seed":"default","interaction_seed":"default"}]}"#;
        let catalog = parse_catalog(text).expect("非 highM 目录应可解析");
        assert_eq!(catalog.network, "networks/orig_trunk_demo_a.xml");
        let again = parse_catalog(&catalog_to_json(&catalog)).expect("回写结果应可再读");
        assert_eq!(again.network, catalog.network);
        assert_eq!(again.scenarios[0].mainline_pct, [100, 100, 100]);
    }

    /// 空 `network` 与含 `..` 的路径在解析期拒绝。
    #[test]
    fn catalog_rejects_blank_or_escaping_network() {
        for bad in ["", "../networks/highM.xml", "/abs/highM.xml"] {
            let text = format!(
                r#"{{"schema_version":1,"network":"{bad}","scenarios":[{{"id":"a","split":"train","mainline_pct":100,"ramp_pct":100,"demand_seed":"default","interaction_seed":"default"}}]}}"#
            );
            assert!(parse_catalog(&text).is_err(), "{bad:?} 应被拒绝");
        }
    }
}
