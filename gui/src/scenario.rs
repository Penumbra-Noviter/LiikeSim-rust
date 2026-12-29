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

/// 种子语法：`default` 或规范十进制 u64 字符串（无前导零，`0` 合法）。
pub fn valid_seed(value: &str) -> bool {
    if value == "default" {
        return true;
    }
    if value.is_empty() || value.len() > 20 || value.starts_with('0') {
        return value == "0";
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
    if object.get("network").and_then(Value::as_str) != Some("highM") {
        return Err("场景目录 network 必须为 \"highM\"".to_string());
    }
    let scenes = object
        .get("scenarios")
        .and_then(Value::as_array)
        .ok_or_else(|| "场景目录缺少 scenarios 数组".to_string())?;
    if scenes.is_empty() {
        return Err("场景目录 scenarios 不能为空".to_string());
    }
    let mut rows = Vec::with_capacity(scenes.len());
    let scene_allowed = [
        "id",
        "split",
        "mainline_pct",
        "ramp_pct",
        "demand_seed",
        "interaction_seed",
    ];
    for (index, raw) in scenes.iter().enumerate() {
        let scene = raw
            .as_object()
            .ok_or_else(|| format!("场景 #{} 必须是对象", index + 1))?;
        for key in scene.keys() {
            if !scene_allowed.contains(&key.as_str()) {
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
        rows.push(ScenarioRow {
            id,
            split,
            mainline_pct,
            ramp_pct,
            demand_seed,
            interaction_seed,
        });
    }
    let catalog = ScenarioCatalog { scenarios: rows };
    validate_catalog(&catalog)?;
    Ok(catalog)
}

/// 序列化场景目录（规范 JSON，末尾换行；百分比固定三元数组）。
pub fn catalog_to_json(catalog: &ScenarioCatalog) -> String {
    let doc = json!({
        "schema_version": 1,
        "network": "highM",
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

/// 保存场景目录文件（临时文件 + rename；校验失败或写盘失败不覆盖原文件）。
pub fn save_catalog_file(path: &Path, catalog: &ScenarioCatalog) -> Result<(), String> {
    validate_catalog(catalog)?;
    let text = catalog_to_json(catalog);
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf);
    if let Some(parent) = &parent {
        if !parent.exists() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("创建目录 {} 失败：{error}", parent.display()))?;
        }
    }
    let file_name = path
        .file_name()
        .ok_or_else(|| format!("场景目录路径缺少文件名：{}", path.display()))?;
    let mut tmp_name = file_name.to_os_string();
    tmp_name.push(".tmp");
    let tmp = parent
        .map(|parent| parent.join(&tmp_name))
        .unwrap_or_else(|| PathBuf::from(&tmp_name));
    if let Err(error) = fs::write(&tmp, text.as_bytes()) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("写入临时文件 {} 失败：{error}", tmp.display()));
    }
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("替换场景目录 {} 失败：{error}", path.display()));
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    fn temp_catalog_path(tag: &str) -> PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir()
            .join(format!("liikesim_gui_scenario_{}_{}_{}", std::process::id(), tag, id))
            .join("catalog.json")
    }

    fn sample_catalog() -> ScenarioCatalog {
        ScenarioCatalog {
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
}
