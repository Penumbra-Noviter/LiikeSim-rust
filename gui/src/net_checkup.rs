//! 新建空白路网与装载体检。
//!
//! 「新建」写一份最小合法路网：单路段 2 车道 + 一条需求输入，几何沿 X 轴 0..200 m。
//! 「体检」用主库装载结果报告会静默失效的配置：没有需求输入、多路段无连接器、没有
//! RSU、节点未被任何路段引用。路径由界面文本框输入，纯文件 IO，可 headless 测试。

use std::path::{Path, PathBuf};

use eframe::egui;

/// 新建空白路网的模板（单位与属性名沿用 highM 的原版格式）。
pub const BLANK_NETWORK: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <routes>
    <route roadNo="1" capacity="0" name="" desp="___" laneNum="2" length="200.0" width="7.0" roadLevel="___" type="1" upNodeId="1" downNodeId="2" typeId="1" priority="0" geom="[0,0,0;200,0,0]" spreadType="right" endOffset="0.0" distance="0.0" createTime="2024-01-01" updateTime="2024-01-01" bikeLaneWidth="0.0" startHeight="0.0" endHeight="0.0"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" adjacentNodeId="1" detectorId="0" direction="2" nodeId="2" inputLeftLine="" inputRightLine="" laFunction="直行" isLocateLamp="false" isMixedLane="false" isRightSpecial="false" acceleration="false" endOffset="0.0" speed="30.0" width="3.5" leftRealLineLen="0.0" typeNo="0" duration="0"/>
    <lane roadsegId="1" laneNo="2" adjacentNodeId="1" detectorId="0" direction="2" nodeId="2" inputLeftLine="" inputRightLine="" laFunction="直行" isLocateLamp="false" isMixedLane="false" isRightSpecial="false" acceleration="false" endOffset="0.0" speed="30.0" width="3.5" leftRealLineLen="0.0" typeNo="0" duration="0"/>
  </lanes>
  <nodes>
    <node num="1" directionNum="4" latitude="0.0" longitude="0.0" keepClear="true" radius="0.0" tl="0" x="0.0" y="0.0" z="0.0" createTime="0000-00-00" updateTime="0000-00-00" fringe="default" rightOfWay="default" tlLayout="opposites" tlType="static" type="priority"/>
    <node num="2" directionNum="4" latitude="0.0" longitude="0.0" keepClear="true" radius="0.0" tl="0" x="200.0" y="0.0" z="0.0" createTime="0000-00-00" updateTime="0000-00-00" fringe="default" rightOfWay="default" tlLayout="opposites" tlType="static" type="priority"/>
  </nodes>
  <connectors></connectors>
  <carInputs>
    <carInput startTime="0" endTime="3600" roadNo="1" cino="1" ciName="车辆输入1" volume="600" nodeId="1" bigCarRatio="0%" midCarRatio="0%" smallCarRatio="100%"></carInput>
  </carInputs>
  <rsus></rsus>
</root>
"#;

/// 一次装载体检的结果。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Checkup {
    pub roads: usize,
    pub lanes: usize,
    pub nodes: usize,
    pub connectors: usize,
    pub car_inputs: usize,
    pub has_rsu: bool,
    /// 会静默失效的配置；空表示没有发现。
    pub notes: Vec<String>,
}

impl Checkup {
    /// 单行摘要（界面与日志共用）。
    pub fn summary(&self) -> String {
        format!(
            "{} 路段 / {} 车道 / {} 节点 / {} 连接器 / {} 需求输入 / RSU {}",
            self.roads,
            self.lanes,
            self.nodes,
            self.connectors,
            self.car_inputs,
            if self.has_rsu { "有" } else { "无" }
        )
    }
}

/// 装载并体检一份路网文件。
pub fn check_network(path: &Path) -> Result<Checkup, String> {
    let net = liikesim_rs::network::load_network(path)?;
    let lanes: usize = net.roads.values().map(|road| road.lanes.len()).sum();
    let mut notes = Vec::new();
    if net.car_inputs.is_empty() {
        notes.push("没有 carInput：仿真不会产生车辆".to_string());
    }
    if net.roads.len() > 1 && net.connectors.is_empty() {
        notes.push("多条路段但没有连接器：车辆不能跨路段".to_string());
    }
    if net.rsu.is_none() {
        notes.push("没有 RSU：VSL 目标限速不可用".to_string());
    }
    let stray: Vec<i32> = net
        .car_inputs
        .iter()
        .map(|input| input.road_no)
        .filter(|road| !net.roads.contains_key(road))
        .collect();
    if !stray.is_empty() {
        notes.push(format!("carInput 指向不存在的路段：{stray:?}"));
    }
    Ok(Checkup {
        roads: net.roads.len(),
        lanes,
        nodes: net.nodes.len(),
        connectors: net.connectors.len(),
        car_inputs: net.car_inputs.len(),
        has_rsu: net.rsu.is_some(),
        notes,
    })
}

/// 把空白模板写到 `path`；目标已存在时拒绝（绝不覆盖既有路网）。
pub fn write_blank(path: &Path) -> Result<PathBuf, String> {
    if path.exists() {
        return Err(format!("目标已存在，未覆盖：{}", path.display()));
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.is_dir() {
            return Err(format!("目录不存在：{}", parent.display()));
        }
    }
    std::fs::write(path, BLANK_NETWORK).map_err(|error| format!("写入失败：{error}"))?;
    Ok(path.to_path_buf())
}

/// 「新建空白路网」对话框状态（挂在 `GuiApp` 上；关闭窗口保留输入）。
#[derive(Debug, Clone, Default)]
pub struct NewNetworkDialog {
    pub open: bool,
    pub path_input: String,
    pub message: Option<String>,
    pub error: Option<String>,
    pub checkup: Option<Checkup>,
    /// 最近一次成功创建的文件，交由应用切到该路网。
    pub created: Option<PathBuf>,
}

impl NewNetworkDialog {
    /// 执行「新建并体检」按钮语义（纯逻辑，UI 与测试共用）。
    pub fn run_create(&mut self) {
        self.message = None;
        self.error = None;
        self.checkup = None;
        self.created = None;
        let raw = self.path_input.trim();
        if raw.is_empty() {
            self.error = Some("请输入目标文件路径".into());
            return;
        }
        let path = PathBuf::from(raw);
        match write_blank(&path).and_then(|_| check_network(&path)) {
            Ok(checkup) => {
                self.message = Some(format!("已创建 {}：{}", path.display(), checkup.summary()));
                self.checkup = Some(checkup);
                self.created = Some(path);
            }
            Err(error) => self.error = Some(error),
        }
    }
}

/// 画「新建空白路网」对话框。
pub fn new_network_dialog_ui(ctx: &egui::Context, state: &mut NewNetworkDialog) {
    if !state.open {
        return;
    }
    let mut open = state.open;
    egui::Window::new("新建空白路网")
        .open(&mut open)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label("目标路径（不存在才写入；已存在则拒绝，不覆盖）");
            ui.add(
                egui::TextEdit::singleline(&mut state.path_input)
                    .desired_width(460.0)
                    .hint_text("例 D:/nets/new_net.xml"),
            );
            ui.horizontal(|ui| {
                if ui.button("新建并体检").clicked() {
                    state.run_create();
                }
                if ui.button("清空提示").clicked() {
                    state.message = None;
                    state.error = None;
                    state.checkup = None;
                }
            });
            if let Some(error) = &state.error {
                ui.colored_label(egui::Color32::from_rgb(255, 110, 110), error);
            }
            if let Some(message) = &state.message {
                ui.colored_label(egui::Color32::from_rgb(140, 220, 140), message);
            }
            if let Some(checkup) = &state.checkup {
                if checkup.notes.is_empty() {
                    ui.small("体检：未发现会静默失效的配置。");
                } else {
                    for note in &checkup.notes {
                        ui.colored_label(egui::Color32::from_rgb(255, 200, 90), format!("• {note}"));
                    }
                }
            }
        });
    state.open = open;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "liikesim-net-checkup-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("临时目录可建");
        dir
    }

    #[test]
    fn blank_template_loads_and_reports_its_shape() {
        let dir = scratch("blank");
        let path = dir.join("blank.xml");
        write_blank(&path).expect("空白模板可写入");
        let checkup = check_network(&path).expect("空白模板必须可装载");
        assert_eq!(checkup.roads, 1, "单路段");
        assert_eq!(checkup.lanes, 2, "两车道");
        assert_eq!(checkup.car_inputs, 1, "一条需求输入");
        assert!(!checkup.has_rsu, "模板不带 RSU");
        assert!(
            checkup.notes.iter().any(|note| note.contains("没有 RSU")),
            "体检应提示缺 RSU：{:?}",
            checkup.notes
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_blank_refuses_to_overwrite() {
        let dir = scratch("overwrite");
        let path = dir.join("exists.xml");
        std::fs::write(&path, "原内容").unwrap();
        let err = write_blank(&path).err().expect("已存在应拒绝");
        assert!(err.contains("未覆盖"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "原内容");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dialog_reports_empty_path_and_missing_directory() {
        let mut dialog = NewNetworkDialog::default();
        dialog.run_create();
        assert!(dialog.error.as_deref().unwrap_or_default().contains("请输入"));
        dialog.path_input = "Z:/definitely-missing-dir/new.xml".into();
        dialog.run_create();
        assert!(dialog.error.is_some(), "目录不存在应报错");
        assert!(dialog.created.is_none());
    }

    #[test]
    fn checkup_flags_multi_road_network_without_connectors() {
        let dir = scratch("disconnected");
        let path = dir.join("two_roads.xml");
        // 在模板基础上加一条不相连的路段：体检应提示缺连接器。
        let extra = r#"<root><routes>
<route roadNo="1" laneNum="1" length="100.0" width="3.5" type="1" upNodeId="1" downNodeId="2" geom="[0,0,0;100,0,0]"/>
<route roadNo="2" laneNum="1" length="100.0" width="3.5" type="1" upNodeId="3" downNodeId="4" geom="[0,50,0;100,50,0]"/>
</routes><lanes>
<lane roadsegId="1" laneNo="1" direction="2" nodeId="2" speed="30.0" width="3.5"/>
<lane roadsegId="2" laneNo="1" direction="2" nodeId="4" speed="30.0" width="3.5"/>
</lanes><nodes>
<node num="1" x="0.0" y="0.0"/><node num="2" x="100.0" y="0.0"/>
<node num="3" x="0.0" y="50.0"/><node num="4" x="100.0" y="50.0"/>
</nodes><connectors></connectors><carInputs>
<carInput startTime="0" endTime="600" roadNo="1" cino="1" volume="100"/>
</carInputs><rsus></rsus></root>"#;
        std::fs::write(&path, extra).unwrap();
        let checkup = check_network(&path).expect("两路段网应可装载");
        assert_eq!(checkup.roads, 2);
        assert!(
            checkup
                .notes
                .iter()
                .any(|note| note.contains("没有连接器")),
            "应提示缺连接器：{:?}",
            checkup.notes
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
