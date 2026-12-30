//! 路网编辑器会话持久化（ADR-19）：当前会话 + 撤销/重做栈 + 基线快照落到应用配置目录。
//!
//! - 位置：`<配置目录>/editor_session.json`，与 [`crate::prefs`] 的 `prefs.json` 同目录
//!   （`$LIIKESIM_GUI_CONFIG_DIR` 可覆盖，平台回落链见 [`crate::prefs::config_dir`]）。
//! - 读失败 / JSON 损坏 / 顶层非对象 / `version` 不受支持一律返回中文 `Err`，由调用方决定
//!   丢弃并删除文件；绝不 panic。
//! - 写盘走「临时文件 + 改名」原子替换（同 `Prefs::save_to`），失败清理临时文件。

use std::path::{Path, PathBuf};

/// 会话文件格式版本（不兼容变更时必须递增，旧版本文件按「丢弃」处理）。
pub const SESSION_VERSION: u32 = 1;

/// 会话文件名（放在 [`crate::prefs::config_dir`] 下，与 `prefs.json` 并列）。
pub const PERSIST_FILE_NAME: &str = "editor_session.json";

/// FNV-1a 64 位偏移基（标准参数）。
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a 64 位质数（标准参数）。
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// 默认会话文件路径（`<配置目录>/editor_session.json`）；取不到配置目录时为 `None`。
pub fn session_path() -> Option<PathBuf> {
    crate::prefs::config_dir().map(|dir| dir.join(PERSIST_FILE_NAME))
}

/// 计算 FNV-1a 64 位哈希并格式化为小写 16 位十六进制。
///
/// 用 FNV 而不是 `std` 的 `DefaultHasher`：后者是随机种子的 SipHash，跨进程不稳定，
/// 不能用来比对「磁盘文件是否被外部改过」。
pub fn fnv1a64_hex(bytes: &[u8]) -> String {
    let mut hash = FNV_OFFSET_BASIS;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}")
}

/// 文件内容指纹（FNV-1a 64 hex）；读不到文件时返回中文 `Err`。
pub fn file_fingerprint(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|err| format!("读取路网文件失败 {path:?}：{err}"))?;
    Ok(fnv1a64_hex(&bytes))
}

/// 读取会话 JSON：不存在 ⇒ `Ok(None)`；读失败 / 非 JSON 对象 / 版本不符 ⇒ 中文 `Err`。
///
/// 只做「文件层」校验（能解析成 JSON 对象、`version` 是受支持的数字），字段级校验交给
/// 上层解码（[`crate::road_editor`] 的快照编解码），失败时同样丢弃文件。
pub fn read_session(path: &Path) -> Result<Option<serde_json::Value>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("读取会话文件失败 {path:?}：{err}")),
    };
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|err| format!("会话文件不是合法 JSON {path:?}：{err}"))?;
    if !value.is_object() {
        return Err(format!("会话文件顶层必须是 JSON 对象 {path:?}"));
    }
    let version = value
        .get("version")
        .ok_or_else(|| format!("会话文件缺少 version 字段 {path:?}"))?;
    match version.as_u64() {
        Some(found) if found == u64::from(SESSION_VERSION) => Ok(Some(value)),
        Some(found) => Err(format!(
            "会话文件版本不支持 {path:?}：实际 {found}，期望 {SESSION_VERSION}"
        )),
        None => Err(format!(
            "会话文件 version 不是非负整数 {path:?}：{version}"
        )),
    }
}

/// 原子写入文本文件：建父目录 → 写同目录 `<文件名>.tmp` → 改名替换；任一失败清理临时文件。
///
/// GUI 的三处持久化（偏好 `prefs`、编辑会话 `editor_persist`、场景目录 `scenario`）此前
/// 各写一份 tmp+rename；失败清理、临时命名与错误文案已经分叉（例如偏好写失败会留下 `.tmp`，
/// 另两处会清理）。本函数是唯一实现，调用方只负责序列化与业务提示。
pub fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)
            .map_err(|err| format!("创建目录 {dir:?} 失败：{err}"))?;
    }
    let tmp = tmp_path(path);
    if let Err(err) = std::fs::write(&tmp, text.as_bytes()) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("写入临时文件 {tmp:?} 失败：{err}"));
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("替换 {path:?} 失败：{err}"));
    }
    Ok(())
}

/// 原子写入会话 JSON（序列化后委托 [`write_atomic`]）。
pub fn write_session(path: &Path, value: &serde_json::Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|err| format!("序列化会话 JSON 失败：{err}"))?;
    write_atomic(path, &text)
}

/// 删除会话文件；不存在视为成功（幂等）。
pub fn remove_session(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("删除会话文件失败 {path:?}：{err}")),
    }
}

/// 临时文件路径（与目标同目录、同文件名加 `.tmp` 后缀，避免跨卷改名失败）。
fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    match path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        Some(dir) => dir.join(name),
        None => PathBuf::from(name),
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "liikesim_editor_persist_{tag}_{}_{}",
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
    fn session_path_uses_config_dir() {
        // 与 `prefs::config_dir_override_env_var_and_prefs_path` 同口径：只读环境变量、不改进程环境
        // （进程级 env 会被并行测试看到），改验证「配置目录 + 固定文件名」这条等价契约。
        match (crate::prefs::config_dir(), session_path()) {
            (Some(dir), Some(path)) => {
                assert_eq!(path, dir.join(PERSIST_FILE_NAME));
                assert!(
                    path.to_string_lossy().ends_with("editor_session.json"),
                    "{path:?}"
                );
            }
            (None, None) => {}
            (dir, path) => panic!("配置目录与 session_path 不一致：{dir:?} / {path:?}"),
        }
    }

    #[test]
    fn fnv1a64_known_vectors() {
        assert_eq!(fnv1a64_hex(b""), "cbf29ce484222325");
        assert_eq!(fnv1a64_hex(b"a"), "af63dc4c8601ec8c");
        assert_eq!(fnv1a64_hex(b"foobar"), "85944171f73967e8");
        // 内容变化 ⇒ 哈希变化；输出恒为小写 16 位十六进制。
        assert_ne!(fnv1a64_hex(b"a"), fnv1a64_hex(b"b"));
        assert_ne!(fnv1a64_hex(b"foobar"), fnv1a64_hex(b"foobar "));
        assert_eq!(fnv1a64_hex(b"abc").len(), 16);
        assert!(fnv1a64_hex(b"abc").chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    }

    #[test]
    fn write_read_remove_roundtrip_and_atomic() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("nested").join(PERSIST_FILE_NAME);
        let value = serde_json::json!({
            "version": SESSION_VERSION,
            "path": "C:/a.xml",
            "undo": [1, 2],
        });
        write_session(&path, &value).unwrap();
        assert!(path.is_file(), "应自动建父目录并写盘");
        assert_eq!(read_session(&path).unwrap(), Some(value.clone()));
        assert!(
            !path.with_file_name(format!("{PERSIST_FILE_NAME}.tmp")).exists(),
            "临时文件应已改名，不留残留"
        );
        // 文件指纹：同内容稳定、随内容变化、缺失路径报错。
        let first = file_fingerprint(&path).unwrap();
        assert_eq!(first, file_fingerprint(&path).unwrap());
        assert_eq!(first, fnv1a64_hex(&std::fs::read(&path).unwrap()));
        write_session(&path, &serde_json::json!({"version": SESSION_VERSION})).unwrap();
        assert_ne!(first, file_fingerprint(&path).unwrap());
        // 删除：存在 ⇒ 删掉；再删（不存在）⇒ Ok(())。
        remove_session(&path).unwrap();
        assert_eq!(read_session(&path).unwrap(), None);
        remove_session(&path).unwrap();
        assert!(file_fingerprint(&path).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `write_atomic` 是 GUI 三处持久化的唯一实现：成功不留 `.tmp`，失败也清理临时文件
    /// （旧 `prefs` 实现在写失败后会留下 `.tmp`——本测试锁住统一口径）。
    #[test]
    fn write_atomic_leaves_no_tmp_file_on_success_or_failure() {
        let dir = temp_dir("atomic");
        let path = dir.join("nested").join("data.json");
        write_atomic(&path, "{\"a\":1}").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"a\":1}");
        assert!(!dir.join("nested").join("data.json.tmp").exists(), "成功不留 .tmp");

        // 建目录失败（父级是文件）：此时临时文件尚未创建。
        let blocker = dir.join("blocker");
        std::fs::write(&blocker, "x").unwrap();
        let bad = blocker.join("data.json");
        let err = write_atomic(&bad, "{}").unwrap_err();
        assert!(err.contains("创建目录"), "{err}");
        assert!(!blocker.join("data.json.tmp").exists());

        // 真实的 rename 失败：目标路径是已存在目录 ⇒ 临时文件已写成，必须被清理。
        // （可失败性：删掉 rename 分支的 `remove_file(&tmp)` ⇒ 本断言红。）
        let occupied = dir.join("occupied");
        std::fs::create_dir_all(&occupied).unwrap();
        let err = write_atomic(&occupied, "{}").unwrap_err();
        assert!(err.contains("替换"), "{err}");
        assert!(
            !dir.join("occupied.tmp").exists(),
            "rename 失败后必须清理临时文件"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn read_rejects_corrupt_and_wrong_version() {
        let dir = temp_dir("corrupt");
        let path = dir.join(PERSIST_FILE_NAME);
        std::fs::write(&path, "{not json").unwrap();
        let err = read_session(&path).unwrap_err();
        assert!(err.contains("JSON"), "{err}");
        std::fs::write(&path, "[]").unwrap();
        let err = read_session(&path).unwrap_err();
        assert!(err.contains("对象"), "{err}");
        std::fs::write(&path, r#"{"version":2}"#).unwrap();
        let err = read_session(&path).unwrap_err();
        assert!(err.contains("2"), "错误应说明实际版本：{err}");
        std::fs::write(&path, r#"{"path":"C:/a.xml"}"#).unwrap();
        let err = read_session(&path).unwrap_err();
        assert!(err.contains("version"), "{err}");
        // 不存在的文件 ⇒ Ok(None)（不是错误）。
        assert_eq!(read_session(&dir.join("missing.json")).unwrap(), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
