//! liikesim-rs 库入口：路网解析 + 仿真内核 + socket 兼容层

mod attr_query;
mod command_table;
pub mod connector_geom;
pub mod detector;
pub mod detector_api;
pub mod geom;
mod halt;
pub mod java_number;
pub mod lane_api;
pub mod lane_state;
pub mod legacy_api;
pub mod network;
pub mod network_doc;
pub mod network_edit;
pub mod nmv_api;
mod nmv_path;
pub mod nmv_runtime;
pub mod obstacle;
pub mod obstacle_api;
pub mod people;
pub mod people_api;
pub mod proto_util;
pub mod prof;
pub mod protocol;
pub mod queue_stat;
pub mod result;
pub mod result_api;
pub mod result_stats;
pub mod road_api;
pub mod server;
pub mod server_state;
pub mod signal;
pub mod signal_api;
pub mod sim;
pub mod sim_round;
pub mod vehicle_api;
mod vehicle_attrs;

/// 源码扫描测试的**注释/字符串掩码**（`#[cfg(test)]` 专用；不扩公共 API，不参与生产构建）。
///
/// 为什么需要：本仓多道架构护栏用 `include_str!` 自扫生产源码。若把注释/字符串原文一起计入，
/// 改写注释就可能**假红**（注释里写到扫描 needle），正向 `.contains` 还会**假绿**
/// （注释里提到调用名就算命中）。掩码按 Rust 词法把注释（以及需要时的字符串/字符字面量）
/// 逐字节换成空格 —— **字节偏移、行号与行尾（CRLF/LF）全部不变**，切片与行号判据照旧成立，
/// 扫描器只看到真正的代码。
///
/// 已知边界：只覆盖本仓会出现的词法形态（行注释、可嵌套块注释、普通/字节/原始字符串、
/// 字符字面量与生命周期）；不展开宏，也不做语法分析。
#[cfg(test)]
mod src_scan {
    /// 把注释（`//` 行注释与可嵌套 `/* … */` 块注释）换成空格；字符串/字符字面量**原样保留**。
    ///
    /// 用于「需要读字符串字面量内容」的扫描器（例如失败串前缀守卫）：注释不再干扰，
    /// 字面量文本照旧可读。
    pub(crate) fn mask_comments(src: &str) -> String {
        mask(src, false)
    }

    /// 把注释**与**字符串/字符字面量（含 `r#"…"#`、`b"…"`、`b'…'`）全换成空格 ⇒ 只剩代码。
    ///
    /// 用于「代码里必须/不得出现某 needle」的判据：注释和字符串里的同形文本既不会造成
    /// 假红（违规计数虚增），也不会造成假绿（正向 `.contains` 被注释冒充）。
    pub(crate) fn code_only(src: &str) -> String {
        mask(src, true)
    }

    /// 掩码主循环：`mask_literals` 为真时连字符串/字符字面量一起掩。
    fn mask(src: &str, mask_literals: bool) -> String {
        let bytes = src.as_bytes();
        let mut out = bytes.to_vec();
        let mut i = 0usize;
        while i < bytes.len() {
            match bytes[i] {
                b'/' if bytes.get(i + 1) == Some(&b'/') => {
                    let start = i;
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                    blank(&mut out, start, i);
                }
                b'/' if bytes.get(i + 1) == Some(&b'*') => {
                    let start = i;
                    i += 2;
                    let mut depth = 1usize;
                    while i < bytes.len() && depth > 0 {
                        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                            depth += 1;
                            i += 2;
                        } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                            depth -= 1;
                            i += 2;
                        } else {
                            i += 1;
                        }
                    }
                    blank(&mut out, start, i);
                }
                _ => {
                    if let Some(end) = raw_string_end(bytes, i) {
                        if mask_literals {
                            blank(&mut out, i, end);
                        }
                        i = end;
                    } else if bytes[i] == b'"' {
                        let end = string_end(bytes, i);
                        if mask_literals {
                            blank(&mut out, i, end);
                        }
                        i = end;
                    } else if bytes[i] == b'\'' {
                        if let Some(end) = char_literal_end(bytes, i) {
                            if mask_literals {
                                blank(&mut out, i, end);
                            }
                            i = end;
                        } else {
                            // 生命周期 / 标签（`'a` / `'static` / `'outer:`）：不是字面量。
                            i += 1;
                        }
                    } else {
                        i += 1;
                    }
                }
            }
        }
        String::from_utf8(out)
            .expect("掩码只写 ASCII 空格与换行 ⇒ 结果仍是合法 UTF-8")
    }

    /// 把 `out[from..to]` 换成空格，保留 `\n` / `\r`（行结构与字节偏移都不变）。
    fn blank(out: &mut [u8], from: usize, to: usize) {
        let end = to.min(out.len());
        for b in &mut out[from..end] {
            if *b != b'\n' && *b != b'\r' {
                *b = b' ';
            }
        }
    }

    /// ASCII 标识符字符（多字节 UTF-8 的字节 `>= 0x80` 也算：它不可能与词法分隔符混淆）。
    fn is_ident(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
    }

    /// 若 `i` 处是原始字符串起始（`r"…"` / `r#"…"#` / `br#"…"#` / `cr#"…"#`），返回其结束偏移。
    ///
    /// `r#ident`（原始标识符）与普通标识符（`read` 等）返回 `None`：判据是 `r` 后零个或多个
    /// `#` 紧接 `"`，且 `i` 在标识符边界上。
    fn raw_string_end(bytes: &[u8], i: usize) -> Option<usize> {
        if i > 0 && is_ident(bytes[i - 1]) {
            return None;
        }
        let r_pos = if bytes[i] == b'r' && !is_ident(bytes.get(i + 1).copied().unwrap_or(b' ')) {
            i
        } else if matches!(bytes[i], b'b' | b'c') && bytes.get(i + 1) == Some(&b'r') {
            i + 1
        } else {
            return None;
        };
        let mut j = r_pos + 1;
        let mut hashes = 0usize;
        while bytes.get(j) == Some(&b'#') {
            hashes += 1;
            j += 1;
        }
        if bytes.get(j) != Some(&b'"') {
            return None;
        }
        let mut k = j + 1;
        while k < bytes.len() {
            let closed = bytes[k] == b'"'
                && bytes
                    .get(k + 1..k + 1 + hashes)
                    .is_some_and(|tail| tail.iter().all(|b| *b == b'#'));
            if closed {
                return Some(k + 1 + hashes);
            }
            k += 1;
        }
        Some(bytes.len())
    }

    /// 普通字符串字面量的结束偏移（`\` 转义其后一个字节，故 `\"` 不闭合）。
    fn string_end(bytes: &[u8], i: usize) -> usize {
        let mut j = i + 1;
        while j < bytes.len() {
            match bytes[j] {
                b'\\' => j += 2,
                b'"' => return j + 1,
                _ => j += 1,
            }
        }
        bytes.len()
    }

    /// `'` 处若是**字符字面量**（`'a'` / `'\n'` / `'\u{1F600}'` / `'"'`）返回其结束偏移；
    /// 若只是生命周期或标签则返回 `None`。
    fn char_literal_end(bytes: &[u8], i: usize) -> Option<usize> {
        let first = *bytes.get(i + 1)?;
        if first == b'\\' {
            let mut j = i + 1;
            let limit = (i + 16).min(bytes.len());
            while j < limit {
                match bytes[j] {
                    b'\\' => j += 2, // 跳过转义符与其后一字节：`\'` 不闭合
                    b'\'' => return Some(j + 1),
                    b'\n' => return None,
                    _ => j += 1,
                }
            }
            return None;
        }
        if first == b'\'' {
            return None;
        }
        let quote = i + 1 + utf8_width(first);
        (bytes.get(quote) == Some(&b'\'')).then_some(quote + 1)
    }

    /// 由 UTF-8 首字节取字符宽度（用于跳过 `'中'` 这类多字节字符字面量）。
    fn utf8_width(lead: u8) -> usize {
        match lead {
            0xF0..=0xF7 => 4,
            0xE0..=0xEF => 3,
            0xC0..=0xDF => 2,
            _ => 1,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{code_only, mask_comments};

        /// 掩码不得改字节长度与行结构；注释内容被抹掉，字符串里的 `//` 不是注释。
        #[test]
        fn mask_comments_blanks_comments_but_keeps_strings_and_offsets() {
            let src = concat!(
                "let a = \"http://x\"; // .or_else(\n",
                "/* 嵌套 /* 块 */ 注释 */ let b = 1;\n",
                "let c = '\\''; let d = '\"';\n",
            );
            let masked = mask_comments(src);
            assert_eq!(masked.len(), src.len(), "掩码不得改变字节长度（切片/行号判据依赖它）");
            assert_eq!(masked.lines().count(), src.lines().count(), "行数必须不变");
            assert!(
                masked.contains("let a = \"http://x\";"),
                "字符串里的 // 不是注释：{masked:?}"
            );
            assert!(masked.contains("let b = 1;"), "块注释之后的代码必须保留：{masked:?}");
            assert!(!masked.contains("or_else"), "行注释内容必须被掩掉：{masked:?}");
            assert!(!masked.contains("嵌套"), "块注释内容必须被掩掉：{masked:?}");
            assert!(
                masked.contains("let c = '\\''; let d = '\"';"),
                "字符字面量（含转义与 `'\"'`）必须原样保留：{masked:?}"
            );
        }

        /// `code_only` 把注释、普通串、原始串、字符字面量一起掩掉，但真代码里的 needle 照旧命中。
        #[test]
        fn code_only_blanks_comments_and_every_string_literal_form() {
            let src = concat!(
                "let a = \"needle\"; // needle\n",
                "let b = r#\"needle \"x\"\"#;\n",
                "let c = b'x';\n",
                "let keep = needle();\n",
            );
            let code = code_only(src);
            assert_eq!(code.len(), src.len(), "掩码不得改变字节长度");
            assert!(
                code.contains("let keep = needle();"),
                "真代码里的 needle 必须保留（否则判据恒绿）：{code:?}"
            );
            assert_eq!(
                code.matches("needle").count(),
                1,
                "注释 / 普通串 / 原始串里的 needle 都不得计入：{code:?}"
            );
        }

        /// 边界：CRLF 行尾、文件尾无换行的行注释、未闭合块注释都不得让掩码越界或漏掩。
        #[test]
        fn mask_handles_crlf_and_unterminated_comments_at_eof() {
            let crlf = "let a = 1; // .or_else(\r\nlet b = 2;\r\n";
            let masked = mask_comments(crlf);
            assert_eq!(masked.len(), crlf.len(), "CRLF 掩码不得改字节长度");
            assert_eq!(masked.matches("\r\n").count(), 2, "CRLF 行尾必须原样保留：{masked:?}");
            assert!(!masked.contains("or_else"), "CRLF 行注释必须被掩掉：{masked:?}");
            assert!(masked.contains("let b = 2;"));

            let eof = "let a = 1; // needle";
            let masked_eof = mask_comments(eof);
            assert_eq!(masked_eof.len(), eof.len());
            assert!(masked_eof.starts_with("let a = 1; "), "代码部分必须保留：{masked_eof:?}");
            assert!(!masked_eof.contains("needle"), "文件尾无换行的行注释必须掩掉：{masked_eof:?}");

            let open = "let a = 1; /* needle";
            let code = code_only(open);
            assert_eq!(code.len(), open.len());
            assert!(code.starts_with("let a = 1; "), "代码部分必须保留：{code:?}");
            assert!(!code.contains("needle"), "未闭合块注释掩到 EOF（不越界、不 panic）：{code:?}");
        }
    }
}
