//! 路网文件加密/解密（复刻原版「对路网文件进行加密、解密」对话框语义）。
//!
//! 原版 `RootController.java:464-512` + `utils/encryption/XMLBinaryConverter.java`：
//! - 加密：把 XML 按行读入、拼掉换行后做标准 Base64，写到同目录 `<名>-encrypt.xml`；
//! - 解密：把文件按行拼接后 Base64 解码，写到同目录 `<名>-decrypt.xml`。
//! 本模块不依赖平台对话框：路径由界面文本框输入，纯文件 IO + Base64，可 headless 测试。

use std::path::{Path, PathBuf};

use eframe::egui;

/// 对话框状态（挂在 `GuiApp` 上；关闭窗口保留输入）。
#[derive(Debug, Clone, Default)]
pub struct CipherDialog {
    pub open: bool,
    pub path_input: String,
    pub message: Option<String>,
    pub error: Option<String>,
}

impl CipherDialog {
    /// 打开对话框并预填当前路网路径（仅当输入为空时预填，别覆盖用户上次输入）。
    pub fn open_with_current(&mut self, current: &Path) {
        self.open = true;
        if self.path_input.trim().is_empty() {
            self.path_input = current.display().to_string();
        }
    }

    /// 执行「加密」按钮语义（纯逻辑，UI 与测试共用）。
    pub fn run_encrypt(&mut self) {
        self.message = None;
        self.error = None;
        let path = self.path_input.trim();
        if path.is_empty() {
            self.error = Some("请输入文件路径".into());
            return;
        }
        match encrypt_file(Path::new(path)) {
            Ok(out) => self.message = Some(format!("文件已加密至：{}", out.display())),
            Err(err) => self.error = Some(err),
        }
    }

    /// 执行「解密」按钮语义。
    pub fn run_decrypt(&mut self) {
        self.message = None;
        self.error = None;
        let path = self.path_input.trim();
        if path.is_empty() {
            self.error = Some("请输入文件路径".into());
            return;
        }
        match decrypt_file(Path::new(path)) {
            Ok(out) => self.message = Some(format!("文件已解密至：{}", out.display())),
            Err(err) => self.error = Some(err),
        }
    }
}

/// 画加密/解密对话框。
pub fn cipher_dialog_ui(ctx: &egui::Context, state: &mut CipherDialog) {
    if !state.open {
        return;
    }
    let mut close = false;
    egui::Window::new("对路网文件进行加密、解密")
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label("请输入文件路径：");
            ui.add(
                egui::TextEdit::singleline(&mut state.path_input)
                    .desired_width(460.0)
                    .hint_text("路网 .xml 文件路径"),
            );
            ui.small("加密：明文 XML → Base64 包装（同目录 <名>-encrypt.xml）；解密：Base64 包装 → 明文 XML（同目录 <名>-decrypt.xml）。");
            ui.horizontal(|ui| {
                if ui.button("加密").clicked() {
                    state.run_encrypt();
                }
                if ui.button("解密").clicked() {
                    state.run_decrypt();
                }
                if ui.button("关闭").clicked() {
                    close = true;
                }
            });
            if let Some(msg) = &state.message {
                ui.colored_label(egui::Color32::from_rgb(120, 220, 140), msg);
            }
            if let Some(err) = &state.error {
                ui.colored_label(egui::Color32::from_rgb(255, 110, 110), err);
            }
        });
    if close {
        state.open = false;
    }
}

/// 加密：明文 XML → Base64 文本；写出到 `<同目录>/<去 .xml 名>-encrypt.xml`。
pub fn encrypt_file(src: &Path) -> Result<PathBuf, String> {
    if !src.is_file() {
        return Err("文件不存在，请检查文件路径！".into());
    }
    let text = std::fs::read_to_string(src).map_err(|err| format!("读取文件失败：{err}"))?;
    let out = sibling_with_suffix(src, "-encrypt.xml");
    std::fs::write(&out, encrypt_text(&text)).map_err(|err| format!("写入失败：{err}"))?;
    Ok(out)
}

/// 解密：Base64 文本 → 明文 XML；写出到 `<同目录>/<去 .xml 名>-decrypt.xml`。
pub fn decrypt_file(src: &Path) -> Result<PathBuf, String> {
    if !src.is_file() {
        return Err("文件不存在，请检查文件路径！".into());
    }
    let text = std::fs::read_to_string(src).map_err(|err| format!("读取文件失败：{err}"))?;
    let xml = decrypt_text(&text).map_err(|_| "文件内容有误，请检查！".to_string())?;
    let out = sibling_with_suffix(src, "-decrypt.xml");
    std::fs::write(&out, xml).map_err(|err| format!("写入失败：{err}"))?;
    Ok(out)
}

/// 原版 `convertXmlToBinary` 语义：去换行后 Base64（UTF-8）。
pub fn encrypt_text(xml: &str) -> String {
    let compact: String = xml.lines().collect::<Vec<_>>().join("");
    base64_encode(compact.as_bytes())
}

/// 原版 `restoreBinaryToXml` 语义：去换行后 Base64 解码为 UTF-8 文本。
pub fn decrypt_text(b64: &str) -> Result<String, String> {
    let compact: String = b64.lines().collect::<Vec<_>>().join("");
    let bytes = base64_decode(&compact)?;
    String::from_utf8(bytes).map_err(|_| "不是有效的 UTF-8".to_string())
}

/// 原版输出命名：`file.getParent() + "/" + file.getName().replaceAll(".xml","") + suffix`。
/// 这里只去掉**末尾** `.xml`（大小写不敏感；原版是正则替换，去掉末尾已覆盖常规 `*.xml` 输入）。
pub fn sibling_with_suffix(src: &Path, suffix: &str) -> PathBuf {
    let name = src
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let stem = if name.len() >= 4 && name.to_ascii_lowercase().ends_with(".xml") {
        &name[..name.len() - 4]
    } else {
        name.as_str()
    };
    let out_name = format!("{stem}{suffix}");
    match src.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(out_name),
        _ => PathBuf::from(out_name),
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// 标准 Base64 编码（无换行，带 `=` 填充）。
pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64[((n >> 18) & 63) as usize] as char);
        out.push(B64[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { B64[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// 标准 Base64 解码；非法字符/长度/填充返回 `Err`。
pub fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let bytes = input.as_bytes();
    if bytes.len() % 4 != 0 {
        return Err("Base64 长度不是 4 的倍数".into());
    }
    let val = |c: u8| -> Result<u32, String> {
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
    for (i, chunk) in bytes.chunks(4).enumerate() {
        let last = i + 1 == bytes.len() / 4;
        let pad = chunk.iter().filter(|&&c| c == b'=').count();
        if pad > 2 || (pad > 0 && !last) {
            return Err("Base64 填充位置非法".into());
        }
        if let Some(pos) = chunk.iter().position(|&c| c == b'=') {
            if chunk[pos..].iter().any(|&c| c != b'=') {
                return Err("Base64 填充必须位于结尾".into());
            }
        }
        let v0 = val(chunk[0])?;
        let v1 = val(chunk[1])?;
        let v2 = if chunk[2] == b'=' { 0 } else { val(chunk[2])? };
        let v3 = if chunk[3] == b'=' { 0 } else { val(chunk[3])? };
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "liikesim_netfile_{tag}_{}_{}",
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
    fn base64_roundtrips_and_rejects_bad_input() {
        for (len, bytes) in [
            (0usize, vec![]),
            (1, vec![0x41]),
            (2, vec![0x41, 0x42]),
            (3, vec![0x41, 0x42, 0x43]),
            (4, vec![0, 255, 128, 7]),
            (10, b"hello world".to_vec()),
        ] {
            let enc = base64_encode(&bytes);
            assert_eq!(enc.len() % 4, 0, "len={len}");
            assert_eq!(base64_decode(&enc).unwrap(), bytes, "len={len}");
        }
        assert_eq!(base64_decode("AAAA").unwrap(), vec![0, 0, 0]);
        assert!(base64_decode("AAA").is_err(), "长度非 4 倍数必须拒绝");
        assert!(base64_decode("AA*A").is_err(), "非法字符必须拒绝");
        assert!(base64_decode("A===").is_err());
        assert!(base64_decode("AA=A").is_err());
    }

    #[test]
    fn encrypt_then_decrypt_roundtrip_matches_original_semantics() {
        let dir = temp_dir("roundtrip");
        let src = dir.join("net.xml");
        let xml = "<root>\n  <routes>\n    <route roadNo=\"1\"/>\n  </routes>\n</root>\n";
        std::fs::write(&src, xml).unwrap();

        let enc_path = encrypt_file(&src).unwrap();
        assert_eq!(enc_path, dir.join("net-encrypt.xml"));
        let enc_text = std::fs::read_to_string(&enc_path).unwrap();
        // 与原版一致：去换行 → 标准 Base64 → 单行无换行。
        assert!(!enc_text.contains('\n'), "输出应为单行 Base64");
        assert_eq!(
            base64_decode(&enc_text).unwrap(),
            xml.lines().collect::<Vec<_>>().join("").into_bytes(),
            "加密内容 = 去换行后的 XML 字节"
        );

        let dec_path = decrypt_file(&enc_path).unwrap();
        assert_eq!(dec_path, dir.join("net-encrypt-decrypt.xml"));
        let dec_text = std::fs::read_to_string(&dec_path).unwrap();
        assert_eq!(
            dec_text,
            xml.lines().collect::<Vec<_>>().join(""),
            "解密还原去换行明文（与原版写入内容一致）"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn encrypt_decrypt_report_errors_for_missing_or_corrupt_input() {
        let dir = temp_dir("errors");
        let missing = dir.join("nope.xml");
        assert!(encrypt_file(&missing).unwrap_err().contains("文件不存在"));
        assert!(decrypt_file(&missing).unwrap_err().contains("文件不存在"));
        let bad = dir.join("bad-encrypt.xml");
        std::fs::write(&bad, "这不是 Base64!!!").unwrap();
        assert_eq!(decrypt_file(&bad).unwrap_err(), "文件内容有误，请检查！");
        let non_utf8 = dir.join("nonutf8.xml");
        // 0xFF 单独不是合法 UTF-8：编码成 "/w==" 后解码应报内容有误。
        std::fs::write(&non_utf8, "/w==").unwrap();
        assert_eq!(decrypt_file(&non_utf8).unwrap_err(), "文件内容有误，请检查！");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sibling_naming_strips_trailing_xml_only() {
        assert_eq!(sibling_with_suffix(Path::new("a/b/net.xml"), "-encrypt.xml"), PathBuf::from("a/b/net-encrypt.xml"));
        assert_eq!(sibling_with_suffix(Path::new("net.XML"), "-decrypt.xml"), PathBuf::from("net-decrypt.xml"));
        assert_eq!(sibling_with_suffix(Path::new("a/b/net"), "-encrypt.xml"), PathBuf::from("a/b/net-encrypt.xml"));
    }

    #[test]
    fn dialog_encrypt_and_decrypt_buttons_flow() {
        let dir = temp_dir("dialog");
        let src = dir.join("net.xml");
        std::fs::write(&src, "<root><x/></root>").unwrap();
        let mut dlg = CipherDialog {
            open: true,
            path_input: src.display().to_string(),
            ..Default::default()
        };
        dlg.run_encrypt();
        assert!(dlg.error.is_none(), "{:?}", dlg.error);
        let msg = dlg.message.clone().unwrap();
        assert!(msg.contains("net-encrypt.xml"), "{msg}");
        let enc = dir.join("net-encrypt.xml");
        assert!(enc.is_file());
        dlg.path_input = enc.display().to_string();
        dlg.run_decrypt();
        assert!(dlg.error.is_none(), "{:?}", dlg.error);
        assert!(dir.join("net-encrypt-decrypt.xml").is_file());
        dlg.path_input = "   ".into();
        dlg.run_encrypt();
        assert!(dlg.error.is_some());
        let _ = std::fs::remove_dir_all(dir);
    }
}