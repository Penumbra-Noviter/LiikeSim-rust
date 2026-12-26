//! GUI 测试共享的源码词法掩码（`code_only`）。
//!
//! 与主库 `src/lib.rs::src_scan::code_only` 同口径：注释（`//` 行注释、可嵌套 `/* */`
//! 块注释）与字符串/字符字面量（含 `r#"…"#`、`b"…"`、`b'x'`）逐字节换成空格，
//! 保留 `\n`/`\r` 与字节偏移。GUI crate 无法引用主库的 `#[cfg(test)]` 私有模块，
//! 故在 GUI 侧保留一份并供 `controller` / `road_editor` 测试共用。
//! 已知边界：不展开宏，也不做语法分析。

pub(crate) fn mask_code_only(src: &str) -> String {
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
                mask_blank_range(&mut out, start, i);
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
                mask_blank_range(&mut out, start, i);
            }
            _ => {
                if let Some(end) = raw_string_end(bytes, i) {
                    mask_blank_range(&mut out, i, end);
                    i = end;
                } else if bytes[i] == b'"' {
                    let end = string_end(bytes, i);
                    mask_blank_range(&mut out, i, end);
                    i = end;
                } else if bytes[i] == b'\'' {
                    if let Some(end) = char_literal_end(bytes, i) {
                        mask_blank_range(&mut out, i, end);
                        i = end;
                    } else {
                        // 生命周期 / 标签（`'a` / `'static`）：不是字面量。
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
        }
    }
    String::from_utf8(out).expect("掩码只写 ASCII 空格与换行 ⇒ 结果仍是合法 UTF-8")
}

/// 把 `out[from..to]` 换成空格，保留 `\n` / `\r`（行结构与字节偏移都不变）。
fn mask_blank_range(out: &mut [u8], from: usize, to: usize) {
    let end = to.min(out.len());
    for b in &mut out[from..end] {
        if *b != b'\n' && *b != b'\r' {
            *b = b' ';
        }
    }
}

/// ASCII 标识符字符（多字节 UTF-8 字节 `>= 0x80` 也算：不可能与词法分隔符混淆）。
fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// 若 `i` 处是原始字符串起始（`r"…"` / `r#"…"#` / `br#"…"#` / `cr#"…"#`）返回结束偏移。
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

/// 普通字符串字面量的结束偏移（`\` 转义其后一个字节）。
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

/// `'` 处若是字符字面量（`'a'` / `'\n'` / `'\u{1F600}'`）返回结束偏移；生命周期返回 `None`。
fn char_literal_end(bytes: &[u8], i: usize) -> Option<usize> {
    let first = *bytes.get(i + 1)?;
    if first == b'\\' {
        let mut j = i + 1;
        let limit = (i + 16).min(bytes.len());
        while j < limit {
            match bytes[j] {
                b'\\' => j += 2,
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
    use super::mask_code_only;

    /// 源码门禁只扫代码：注释/字符串/原始字符串里的同形文本不得触发门禁，真代码保留。
    #[test]
    fn source_scan_gate_ignores_comments_and_string_literals() {
        let raw = concat!(
            "let keep = self.model; // self.model = x; .model.update_y(\n",
            "/* 嵌套 /* self.model = z; .model.remove_q( */ .model.add_w(\"n\") */ let c = '\\'';\n",
            "let s = \"self.model = q; .model.update_w(\";\n",
            "let r = r#\"self.model = raw; .model.remove_e(\"x\")\"#;\n",
        );
        let masked = mask_code_only(raw);
        assert_eq!(masked.len(), raw.len(), "掩码不得改变字节长度");
        assert_eq!(masked.lines().count(), raw.lines().count(), "行数必须不变");
        let compact: String = masked.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(!compact.contains("self.model="), "注释/字符串里的 self.model= 不得触发门禁；{compact}");
        assert!(!compact.contains(".model.update_"), "同形文本不得触发门禁；{compact}");
        assert!(!compact.contains(".model.remove_"), "原始字符串同样被掩掉；{compact}");
        assert!(!compact.contains(".model.add_"), "嵌套块注释同样被掩掉；{compact}");
        assert!(compact.contains("letkeep=self.model;"), "真代码必须保留（否则门禁恒绿）：{compact}");
    }
}
