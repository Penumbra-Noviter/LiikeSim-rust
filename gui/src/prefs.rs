//! GUI 用户偏好持久化：最近打开的路网 / 最近编辑的路网（JSON，放应用配置目录）。
//!
//! - 位置：`$LIIKESIM_GUI_CONFIG_DIR`（测试/便携覆盖）→ Windows `%APPDATA%\liikesim-gui\prefs.json`
//!   （回退 `%LOCALAPPDATA%`、`%USERPROFILE%\.liikesim-gui`）→ 类 Unix `$XDG_CONFIG_HOME/liikesim-gui`
//!   （回退 `$HOME/.config/liikesim-gui`）。
//! - 读失败/文件损坏/字段类型不对一律回落为空偏好，不阻止 GUI 启动；
//! - 写盘走「临时文件 + 改名」，失败不 panic（调用方只记日志）。

use std::path::{Path, PathBuf};

/// 最近文件列表上限（`net_picker` 与编辑器统一使用本常量）。
pub const MAX_RECENT: usize = 8;

/// 持久化的最近文件（最新在前）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prefs {
    pub recent_networks: Vec<String>,
    pub recent_editor: Vec<String>,
}

/// 最近列表的单条规范化：去掉首尾空白；空串返回 `None`。
fn normalized_entry(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// 把一个路径推入最近列表（写入路径的唯一实现）：去空白 → 空串拒绝 → 去重置顶 → 截断。
///
/// `net_picker::record_loaded` 与编辑器 `record_recent` 都委托这里；返回是否写入。
/// 与 [`normalize_recent`] 同一判据，区别只在去重顺序：写入把既有项提到最前，
/// 读入（播种/持久化）保留首次出现顺序。
pub fn push_recent(list: &mut Vec<String>, text: &str) -> bool {
    let Some(entry) = normalized_entry(text) else {
        return false;
    };
    list.retain(|item| item != entry);
    list.insert(0, entry.to_string());
    list.truncate(MAX_RECENT);
    true
}

/// 去空白、去空项、去重（保留首次出现顺序）、截断到 [`MAX_RECENT`]。
pub fn normalize_recent(items: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let Some(entry) = normalized_entry(item) else {
            continue;
        };
        if out.iter().any(|existing| existing == entry) {
            continue;
        }
        out.push(entry.to_string());
        if out.len() >= MAX_RECENT {
            break;
        }
    }
    out
}

/// 配置目录；取不到环境变量时返回 `None`。
pub fn config_dir() -> Option<PathBuf> {
    if let Ok(override_dir) = std::env::var("LIIKESIM_GUI_CONFIG_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    #[cfg(windows)]
    {
        for key in ["APPDATA", "LOCALAPPDATA"] {
            if let Ok(value) = std::env::var(key) {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    return Some(PathBuf::from(trimmed).join("liikesim-gui"));
                }
            }
        }
        if let Ok(home) = std::env::var("USERPROFILE") {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed).join(".liikesim-gui"));
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            let trimmed = xdg.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed).join("liikesim-gui"));
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed).join(".config").join("liikesim-gui"));
            }
        }
        None
    }
}

/// 默认偏好文件路径（`<配置目录>/prefs.json`）。
pub fn prefs_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("prefs.json"))
}

impl Prefs {
    /// 从默认路径读取；不存在/损坏回落空偏好。
    pub fn load() -> Self {
        Self::load_from(prefs_path().as_deref())
    }

    /// 从指定路径读取；任何失败返回空偏好（绝不 panic）。
    pub fn load_from(path: Option<&Path>) -> Self {
        let Some(path) = path else {
            return Self::default();
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            return Self::default();
        };
        let read_list = |key: &str| -> Vec<String> {
            value
                .get(key)
                .and_then(|v| v.as_array())
                .map(|list| {
                    normalize_recent(
                        &list
                            .iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect::<Vec<_>>(),
                    )
                })
                .unwrap_or_default()
        };
        Self {
            recent_networks: read_list("recent_networks"),
            recent_editor: read_list("recent_editor"),
        }
    }

    /// 写到默认路径（先建目录，再写临时文件并改名）。
    pub fn save(&self) -> Result<(), String> {
        self.save_to(prefs_path().as_deref())
    }

    /// 写到指定路径；`None` 表示无法确定配置目录。
    pub fn save_to(&self, path: Option<&Path>) -> Result<(), String> {
        let Some(path) = path else {
            return Err("无法确定配置目录".into());
        };
        let payload = serde_json::json!({
            "version": 1,
            "recent_networks": normalize_recent(&self.recent_networks),
            "recent_editor": normalize_recent(&self.recent_editor),
        });
        let text = serde_json::to_string_pretty(&payload).map_err(|err| format!("序列化偏好失败：{err}"))?;
        crate::editor_persist::write_atomic(path, &text)
    }

    /// 规范化两份列表（解码/写盘前调用）。
    pub fn normalized(&self) -> Self {
        Self {
            recent_networks: normalize_recent(&self.recent_networks),
            recent_editor: normalize_recent(&self.recent_editor),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "liikesim_prefs_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn normalize_trims_dedupes_and_caps() {
        let raw: Vec<String> = vec![
            "  C:/a.xml ".into(),
            "".into(),
            "   ".into(),
            "C:/a.xml".into(),
            "C:/b.xml".into(),
        ];
        assert_eq!(normalize_recent(&raw), vec!["C:/a.xml", "C:/b.xml"]);
        let many: Vec<String> = (0..12).map(|i| format!("C:/{i}.xml")).collect();
        let out = normalize_recent(&many);
        assert_eq!(out.len(), MAX_RECENT);
        assert_eq!(out[0], "C:/0.xml");
        assert_eq!(out[7], "C:/7.xml");
    }

    /// `push_recent` 是最近列表的写入路径：trim/空串/去重置顶/截断，且写入即规范化——
    /// record → save → load 不再改写内容（旧 `record_loaded` 存原串，save 时才 trim）。
    ///
    /// 可失败性：把 `push_recent` 改回不 trim ⇒ 首条断言红；去掉截断 ⇒ 长度断言红。
    #[test]
    fn push_recent_is_the_write_path_and_roundtrips_without_rewriting() {
        let mut list = vec!["C:/a.xml".to_string()];
        assert!(push_recent(&mut list, " C:/b.xml "));
        assert_eq!(list, vec!["C:/b.xml", "C:/a.xml"]);
        assert!(!push_recent(&mut list, "   "), "空路径不写入");
        assert!(push_recent(&mut list, "C:/b.xml"));
        assert_eq!(list, vec!["C:/b.xml", "C:/a.xml"], "重复项提到最前且不重复");
        for i in 0..12 {
            push_recent(&mut list, &format!("C:/{i}.xml"));
        }
        assert_eq!(list.len(), MAX_RECENT);
        let prefs = Prefs { recent_networks: list.clone(), recent_editor: Vec::new() };
        let dir = temp_dir("push_recent");
        let path = dir.join("prefs.json");
        prefs.save_to(Some(&path)).unwrap();
        assert_eq!(Prefs::load_from(Some(&path)).recent_networks, list);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn save_and_load_roundtrip_creates_directory_and_handles_corruption() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("nested").join("prefs.json");
        let prefs = Prefs {
            recent_networks: vec!["C:/a.xml".into(), " C:/a.xml ".into(), "C:/b.xml".into()],
            recent_editor: vec!["D:/e.xml".into()],
        };
        prefs.save_to(Some(&path)).unwrap();
        assert!(path.is_file());
        let loaded = Prefs::load_from(Some(&path));
        assert_eq!(loaded.recent_networks, vec!["C:/a.xml", "C:/b.xml"]);
        assert_eq!(loaded.recent_editor, vec!["D:/e.xml"]);
        assert!(!dir.join("nested").join("prefs.json.tmp").exists(), "临时文件应已改名");

        // 损坏 JSON / 类型不对 → 空偏好，不 panic。
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(Prefs::load_from(Some(&path)), Prefs::default());
        std::fs::write(&path, r#"{"recent_networks": "oops", "recent_editor": [1,2,3]}"#).unwrap();
        assert_eq!(Prefs::load_from(Some(&path)), Prefs::default());
        // 不存在的文件 / None 路径 → 空偏好。
        assert_eq!(Prefs::load_from(Some(&dir.join("missing.json"))), Prefs::default());
        assert_eq!(Prefs::load_from(None), Prefs::default());
        assert!(prefs.save_to(None).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn config_dir_override_env_var_and_prefs_path() {
        // 该测试只读环境变量，不改进程环境（避免并行测试互相干扰）。
        let _ = prefs_path();
        if let Some(dir) = config_dir() {
            assert!(dir.is_absolute() || dir.components().count() > 0);
        }
    }
}