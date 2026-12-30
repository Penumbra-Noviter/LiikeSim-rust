//! 路网文件选择器模型 + 界面内对话框（TD-227）。
//!
//! 不引入 `rfd` 原生对话框：界面内 egui 窗口（路径输入 + 加载/取消 + 最近文件列表 + 错误提示）
//! 可 headless 单测、零平台依赖。加载动作 = 一条 `SimCommand::LoadNetwork { request, path }`，
//! 由 worker 侧原子切换（成功才抬 epoch / 清 seq / 暂停；失败保留旧仿真并回
//! `WorkerEvent::LoadFailed { request, message }`）。`request` 由 GUI 分配并随终态回带，
//! 用于把结果配对到具体那次加载（Reset 的 `Static` 不会被误认成加载成功）。

use std::path::{Path, PathBuf};

use eframe::egui;

/// 最近文件最多条数。
pub const MAX_RECENT_FILES: usize = 8;

/// 选择器状态（打开 / 输入 / 最近 / 错误）。
#[derive(Debug, Default, Clone, PartialEq)]
pub struct NetworkPicker {
    /// 对话框是否打开。
    pub open: bool,
    /// 路径输入框内容。
    pub path_input: String,
    /// 最近成功加载过的路径（最新在前，去重，最多 [`MAX_RECENT_FILES`] 条）。
    pub recent: Vec<String>,
    /// 最近一次错误（校验失败或 worker 加载失败；成功后清空）。
    pub last_error: Option<String>,
}

impl NetworkPicker {
    /// 打开对话框并预填当前路网路径（输入框为空时）；清掉旧错误。
    pub fn open_with_current(&mut self, current: &Path) {
        self.open = true;
        self.last_error = None;
        if self.path_input.trim().is_empty() {
            self.path_input = current.display().to_string();
        }
    }

    /// 关闭对话框（保留输入与最近列表）。
    pub fn close(&mut self) {
        self.open = false;
    }

    /// 当前输入框的候选路径（去空白；空串 → `None`）。
    pub fn candidate(&self) -> Option<PathBuf> {
        let trimmed = self.path_input.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(PathBuf::from(trimmed))
        }
    }

    /// 点击「加载」时的校验：空路径 / 路径不存在或不是文件 → 写入 `last_error` 并返回 `Err`
    /// （调用方不得发送命令）；通过 → 清错误并返回 `Ok(path)`。
    pub fn validate_candidate(&mut self) -> Result<PathBuf, String> {
        let Some(path) = self.candidate() else {
            let message = "请输入路网文件路径".to_string();
            self.last_error = Some(message.clone());
            return Err(message);
        };
        if !path.is_file() {
            let message = format!("路网文件不存在或不是文件: {}", path.display());
            self.last_error = Some(message.clone());
            return Err(message);
        }
        self.last_error = None;
        Ok(path)
    }

    /// 记录一次成功加载：去重、最新在前、最多 [`MAX_RECENT_FILES`] 条；空路径返回 `false`。
    pub fn record_loaded(&mut self, path: &Path) -> bool {
        let text = path.display().to_string();
        if text.trim().is_empty() {
            return false;
        }
        self.recent.retain(|item| item != &text);
        self.recent.insert(0, text);
        self.recent.truncate(MAX_RECENT_FILES);
        true
    }

    /// 记录 worker 返回的加载错误（对话框保持打开供用户修改路径）。
    pub fn report_error(&mut self, message: impl Into<String>) {
        self.last_error = Some(message.into());
    }
}

/// 对话框动作（界面 → 调用方）。
#[derive(Debug, Clone, PartialEq)]
pub enum PickerAction {
    /// 请求加载该路径（调用方发 `SimCommand::LoadNetwork { request, path }`）。
    Load(PathBuf),
    /// 取消 / 关闭（含点窗口右上角 ×）。
    Cancel,
}

/// 画界面内对话框；返回本帧用户触发的动作（`None` = 无动作 / 对话框未打开）。
pub fn network_picker_ui(ui: &mut egui::Ui, picker: &mut NetworkPicker) -> Option<PickerAction> {
    if !picker.open {
        return None;
    }
    let mut action = None;
    let mut open = picker.open;
    let ctx = ui.ctx().clone();
    egui::Window::new("打开路网")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(460.0)
        .show(&ctx, |ui| {
            ui.label("路网文件路径（XML）");
            ui.add(
                egui::TextEdit::singleline(&mut picker.path_input)
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                if ui.button("加载").clicked() {
                    if let Ok(path) = picker.validate_candidate() {
                        action = Some(PickerAction::Load(path));
                    }
                }
                if ui.button("取消").clicked() {
                    action = Some(PickerAction::Cancel);
                }
            });
            if let Some(error) = &picker.last_error {
                ui.colored_label(egui::Color32::from_rgb(255, 130, 120), error);
            }
            if !picker.recent.is_empty() {
                ui.separator();
                ui.label("最近打开（点击填入路径）");
                let recent = picker.recent.clone();
                for item in recent {
                    let selected = picker.path_input == item;
                    if ui.selectable_label(selected, &item).clicked() {
                        picker.path_input = item.clone();
                        picker.last_error = None;
                    }
                }
            }
        });
    if !open {
        action = Some(PickerAction::Cancel);
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Pos2, RawInput, Rect, vec2};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    fn temp_file(tag: &str) -> PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "liikesim_gui_picker_{}_{}_{}.xml",
            std::process::id(),
            tag,
            id
        ));
        std::fs::write(&path, "<root/>").expect("写临时文件");
        path
    }

    #[test]
    fn open_prefills_current_path_and_close_keeps_state() {
        let mut picker = NetworkPicker::default();
        picker.report_error("旧错误");
        picker.open_with_current(Path::new("C:/nets/a.xml"));
        assert!(picker.open);
        assert_eq!(picker.path_input, "C:/nets/a.xml");
        assert!(picker.last_error.is_none(), "打开时清旧错误");
        // 已有输入时不覆盖用户输入。
        picker.path_input = "D:/other.xml".to_string();
        picker.open_with_current(Path::new("C:/nets/a.xml"));
        assert_eq!(picker.path_input, "D:/other.xml");
        picker.close();
        assert!(!picker.open);
        assert_eq!(picker.path_input, "D:/other.xml", "关闭保留输入");
    }

    #[test]
    fn validate_candidate_rejects_empty_and_missing_and_accepts_existing_file() {
        let mut picker = NetworkPicker::default();
        assert_eq!(picker.candidate(), None);
        assert!(picker.validate_candidate().is_err());
        assert!(picker.last_error.as_deref().is_some_and(|e| e.contains("请输入")));

        picker.path_input = "   ".to_string();
        assert!(picker.validate_candidate().is_err(), "纯空白等同空路径");

        let missing = std::env::temp_dir().join(format!(
            "liikesim_gui_picker_missing_{}_{}.xml",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_file(&missing);
        picker.path_input = format!("  {}  ", missing.display());
        let error = picker.validate_candidate().expect_err("不存在的路径应拒绝");
        assert!(error.contains("不存在"), "错误串: {error}");
        assert!(picker.last_error.is_some());

        let file = temp_file("ok");
        picker.path_input = format!("  {}  ", file.display());
        let path = picker.validate_candidate().expect("存在的文件应通过");
        assert_eq!(path, file, "去空白后返回路径");
        assert!(picker.last_error.is_none(), "校验通过清错误");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn record_loaded_dedupes_puts_newest_first_and_caps_at_8() {
        let mut picker = NetworkPicker::default();
        assert!(!picker.record_loaded(Path::new("   ")), "空路径不接受");
        for i in 0..10 {
            assert!(picker.record_loaded(Path::new(&format!("C:/nets/{i}.xml"))));
        }
        assert_eq!(picker.recent.len(), MAX_RECENT_FILES);
        assert_eq!(picker.recent[0], "C:/nets/9.xml");
        assert_eq!(picker.recent[7], "C:/nets/2.xml", "最旧的 0/1 被挤出");
        // 重复加载已有项 → 提到最前、不增加条数。
        assert!(picker.record_loaded(Path::new("C:/nets/5.xml")));
        assert_eq!(picker.recent.len(), MAX_RECENT_FILES);
        assert_eq!(picker.recent[0], "C:/nets/5.xml");
        assert_eq!(
            picker.recent.iter().filter(|item| *item == "C:/nets/5.xml").count(),
            1,
            "去重：只保留一份"
        );
    }

    #[test]
    fn picker_ui_renders_open_dialog_and_recent_list_headlessly() {
        let ctx = eframe::egui::Context::default();
        let file = temp_file("ui");
        let mut picker = NetworkPicker::default();
        picker.open_with_current(&file);
        picker.record_loaded(&file);
        picker.report_error("示例错误");
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
            ..Default::default()
        };
        let _ = crate::run_ui_headless(&ctx, raw.clone(), |ui| {
            assert_eq!(network_picker_ui(ui, &mut picker), None);
        });
        // 未打开时不返回动作。
        let mut closed = NetworkPicker::default();
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            assert_eq!(network_picker_ui(ui, &mut closed), None);
        });
        let _ = std::fs::remove_file(&file);
    }
}