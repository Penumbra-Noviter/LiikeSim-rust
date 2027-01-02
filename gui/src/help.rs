//! 顶栏「帮助」菜单：定位随包文档并用系统默认程序打开。
//!
//! 发行包里手册与使用说明放在程序同目录：`wiki/gui-guide.md` 与 `使用说明.md`。
//! 源码树里回落到仓库路径（`wiki/gui-guide.md`、`scripts/gui_dist_usage.md`）。
//! 找不到时返回带候选清单的错误，由状态栏显示；不猜路径，也不静默。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// 帮助菜单能打开的文档。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpDocument {
    Manual,
    Usage,
}

impl HelpDocument {
    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "图形版手册",
            Self::Usage => "使用说明",
        }
    }

    /// 包内路径（相对程序所在目录）。
    fn packaged_path(self) -> &'static str {
        match self {
            Self::Manual => "wiki/gui-guide.md",
            Self::Usage => "使用说明.md",
        }
    }

    /// 源码树路径（相对仓库根）。
    fn repo_path(self) -> &'static str {
        match self {
            Self::Manual => "wiki/gui-guide.md",
            Self::Usage => "scripts/gui_dist_usage.md",
        }
    }

    /// 候选路径：程序目录优先，源码树次之。
    pub fn candidates(self, exe_dir: Option<&Path>, repo_root: &Path) -> Vec<PathBuf> {
        let mut candidates = Vec::new();
        if let Some(dir) = exe_dir {
            candidates.push(dir.join(self.packaged_path()));
        }
        candidates.push(repo_root.join(self.repo_path()));
        candidates
    }
}

/// 选第一个存在的候选；都不存在返回 `None`。
pub fn pick_existing(candidates: &[PathBuf], exists: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    candidates.iter().find(|path| exists(path)).cloned()
}

/// 解析文档路径；失败时错误里列出查过的位置。
pub fn resolve(
    document: HelpDocument,
    exe_dir: Option<&Path>,
    repo_root: &Path,
) -> Result<PathBuf, String> {
    let candidates = document.candidates(exe_dir, repo_root);
    pick_existing(&candidates, |path| path.is_file()).ok_or_else(|| {
        let searched = candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join("；");
        format!("未找到{}，已查找：{searched}", document.label())
    })
}

/// 用系统默认程序打开文件。Windows 走 `cmd /C start`，隐藏控制台窗口。
pub fn open_with_system(path: &Path) -> Result<(), String> {
    let error = |err: std::io::Error| format!("无法启动默认程序打开 {}：{err}", path.display());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(error)?;
    }
    #[cfg(not(windows))]
    {
        Command::new("xdg-open")
            .arg(path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(error)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("gui 的上一级是仓库根")
            .to_path_buf()
    }

    #[test]
    fn packaged_documents_take_precedence_over_repo_copies() {
        let exe = Path::new("C:/dist/liikesim-gui-1.0.0-win64");
        let repo = Path::new("C:/repo");
        let manual = HelpDocument::Manual.candidates(Some(exe), repo);
        assert_eq!(manual.first().unwrap(), &exe.join("wiki/gui-guide.md"));
        assert_eq!(manual.last().unwrap(), &repo.join("wiki/gui-guide.md"));
        let usage = HelpDocument::Usage.candidates(Some(exe), repo);
        assert_eq!(usage.first().unwrap(), &exe.join("使用说明.md"));
        assert_eq!(usage.last().unwrap(), &repo.join("scripts/gui_dist_usage.md"));
    }

    #[test]
    fn resolve_returns_none_when_every_candidate_is_missing() {
        let candidates = HelpDocument::Manual.candidates(Some(Path::new("C:/missing")), Path::new("C:/also-missing"));
        assert!(pick_existing(&candidates, |_| false).is_none());
    }

    #[test]
    fn source_checkout_exposes_manual_and_usage_to_the_menu() {
        let root = repo_root();
        let manual = resolve(HelpDocument::Manual, None, &root).expect("仓库内应有手册");
        assert!(manual.ends_with("wiki/gui-guide.md"));
        let usage = resolve(HelpDocument::Usage, None, &root).expect("仓库内应有 GUI 使用说明");
        assert!(usage.ends_with("scripts/gui_dist_usage.md"));
    }

    #[test]
    fn missing_document_error_lists_the_searched_paths() {
        let error = resolve(HelpDocument::Manual, Some(Path::new("C:/missing")), Path::new("C:/repo"))
            .unwrap_err();
        assert!(error.contains("图形版手册"));
        assert!(error.contains("wiki/gui-guide.md"));
        assert!(error.contains("C:/repo"));
    }
}
