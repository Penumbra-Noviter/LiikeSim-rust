//! 形式化检查：`NetworkDoc` 的「读写不动点」性质（有限文法穷举，非随机抽样）。
//!
//! 模块承诺（`src/network_doc.rs` 模块文档 + ADR-21/TD-250 读侧分层）：编辑器在整棵树上做
//! 字段级修改后**整体写回**，以避免「从仿真子集重建 XML」的数据损坏；读侧宽容只能给**可编辑
//! 字段**，不可编辑节点（文本/注释/CDATA）里的坏内容必须在读侧就拒，否则就是
//! 「能打开、永远存不了」的死锁。
//!
//! 本检查把该承诺写成三条可执行性质，对 `<root>` 下由有限文法生成的全部文档（元素/属性/
//! 文本/注释/CDATA/命名空间/实体/嵌套 + base64 包装）逐一验证，判据只经公开 API：
//!
//! - **R1 结构不动点**：`from_text(t)` 成功 ⇒ `t2 = d1.encode()` 再读成功且 `d2 == d1`。
//! - **R2 字节不动点**：`t3 = d2.encode()` 与 `t2` 逐字节相等（第二次保存不再改动）。
//! - **R3 接受即可保存**：`from_text(t)` 成功且不含「可编辑属性里被刻意宽容的 C0 控制字符」
//!   ⇒ `save_to` 成功。被接受的输入若保存失败 = 死锁。
//!
//! 当前状态：R1/R2 全绿（2548 例生成文档 + 30 例对抗样例）；**R3 在对抗样例上红**，
//! 见 `savability_adversarial_is_red_on_known_finding`（`#[ignore]`，不进默认 `cargo test`
//! 门禁）。该失败即 F1：注释含 `--` 的路网读侧接受、写侧永远拒绝，编辑器无法修复。
//!
//! 边界（诚实声明）：验证的是**有限文法内的全部组合**，不是全部 XML；R3 的 C0 豁免是模块
//! 自己的既有取舍（属性值可在表格里改），不是本检查放宽的；`from_text` 拒绝的输入不在范围。
//!
//! 跑法（默认两态都跑）：
//! `cargo test --release --test network_doc_fixed_point -- --include-ignored --nocapture`

use liikesim_rs::network_doc::NetworkDoc;

static TMP_SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 读侧是否接受（`None` = 拒绝，不在任何性质的范围）。
fn read(text: &str) -> Option<NetworkDoc> {
    NetworkDoc::from_text(text).ok()
}

/// R1 + R2：读侧拒绝返回 `None`；通过返回空串。
fn check_stability(text: &str) -> Option<String> {
    let d1 = read(text)?;
    let t2 = d1.encode();
    let d2 = match NetworkDoc::from_text(&t2) {
        Ok(doc) => doc,
        Err(err) => {
            return Some(format!(
                "R1 失败：读侧接受，写回产物再读失败（{err}）\n输入={text:?}\n写回={t2:?}"
            ))
        }
    };
    if d2 != d1 {
        return Some(format!(
            "R1 失败：写回再读与首次解析不同\n输入={text:?}\n写回={t2:?}\n首次根={:?}\n再读根={:?}",
            d1.root(),
            d2.root()
        ));
    }
    let t3 = d2.encode();
    if t3 != t2 {
        return Some(format!(
            "R2 失败：第二次保存与第一次不同\n输入={text:?}\n第一次={t2:?}\n第二次={t3:?}"
        ));
    }
    Some(String::new())
}

/// 输入是否含「可编辑属性被刻意宽容」的 C0 控制字符（XML 1.0 只允许 `\t\n\r`）。
fn has_tolerated_control(text: &str) -> bool {
    text.chars().any(|c| (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r'))
}

/// R3：读侧拒绝或落在 C0 豁免类 ⇒ `None`；通过返回空串。
fn check_savable(text: &str) -> Option<String> {
    if has_tolerated_control(text) {
        return None;
    }
    read(text)?;
    let unique = format!(
        "liikesim-fp-{}-{}.xml",
        std::process::id(),
        TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let path = std::env::temp_dir().join(unique);
    let result = read(text).expect("已判读侧接受").save_to(&path);
    let _ = std::fs::remove_file(&path);
    match result {
        Ok(()) => Some(String::new()),
        Err(err) => Some(format!(
            "R3 失败：读侧接受，但无法保存（{err}）\n输入={text:?}"
        )),
    }
}

/// 对一组输入跑指定性质，返回 `(读侧接受数, 总数, 失败列表)`。
fn run_group(
    label: &str,
    cases: &[(String, String)],
    property: fn(&str) -> Option<String>,
) -> (usize, usize, Vec<String>) {
    let mut accepted = 0usize;
    let mut failures = Vec::new();
    for (why, text) in cases {
        if let Some(outcome) = property(text) {
            accepted += 1;
            if !outcome.is_empty() {
                failures.push(format!("[{label} / {why}] {outcome}"));
            }
        }
    }
    (accepted, cases.len(), failures)
}

fn assert_group(
    label: &str,
    cases: &[(String, String)],
    property: fn(&str) -> Option<String>,
    min_accept_percent: usize,
) {
    let (accepted, total, failures) = run_group(label, cases, property);
    eprintln!(
        "[fixed-point] {label}: {total} 例，读侧接受 {accepted} 例，失败 {} 例",
        failures.len()
    );
    // 覆盖下限：读侧若把样例全拒掉，检查会「静默通过」——那证明不了任何事。
    assert!(
        accepted * 100 >= total * min_accept_percent,
        "{label} 的读侧接受率过低（{accepted}/{total}）：检查等于没跑，文法或读侧行为已漂移"
    );
    assert!(
        failures.is_empty(),
        "{label} 破坏性质（{} / {total} 例）：\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// 顶层可拼进 `<root>` 的片段：元素、属性、文本、注释、CDATA、命名空间、实体、嵌套。
const ITEMS: &[&str] = &[
    "<a/>",
    "<a></a>",
    "<a x=\"1\"/>",
    "<a x=\"1\" y=\"2\"/>",
    "<a y=\"2\" x=\"1\"/>",
    "<a x=\"&lt;&amp;&gt;\"/>",
    "<a x='single'/>",
    "<a x=\"&#10;\"/>",
    "<a x=\"\"/>",
    "<a x=\"1\">t</a>",
    "<a>&amp;</a>",
    "<a>x</a>",
    "<a> x </a>",
    "<a><b/></a>",
    "<a><b>x</b></a>",
    "<a><b><c/></b></a>",
    "<a><!--c-->t</a>",
    "<a>t<!--c--></a>",
    "<a><!--c--></a>",
    "<a><![CDATA[x]]></a>",
    "<a>t<![CDATA[u]]>v</a>",
    "<a>t<!--c-->u</a>",
    "<ns:a x=\"1\"/>",
    "text",
    "  ",
    "a > b",
    "<!--c-->",
    "<!-- c -->",
    "<![CDATA[x]]>",
    "<![CDATA[]]>",
];

fn generated_documents() -> Vec<(String, String)> {
    let mut cases: Vec<(String, String)> = vec![
        ("empty".to_string(), "<root></root>".to_string()),
        ("self-closing root".to_string(), "<root/>".to_string()),
        ("root attrs".to_string(), "<root z=\"9\" a=\"1\"></root>".to_string()),
    ];
    for item in ITEMS {
        cases.push((format!("single {item}"), format!("<root>{item}</root>")));
    }
    for (i, first) in ITEMS.iter().enumerate() {
        for second in ITEMS.iter().skip(i) {
            cases.push((
                format!("pair {first} + {second}"),
                format!("<root>{first}\n  {second}</root>"),
            ));
        }
    }
    // 三段混排：缩进与紧邻两种形态（覆盖「空白文本节点被丢弃」的归一化路径）
    for first in ITEMS.iter().take(12) {
        for second in ITEMS.iter().skip(8).take(12) {
            for third in ITEMS.iter().skip(16) {
                cases.push((
                    format!("triple {first} + {second} + {third}"),
                    format!("<root>\n{first}\n{second}{third}\n</root>"),
                ));
            }
        }
    }
    for item in ITEMS {
        cases.push((
            format!("root attrs + {item}"),
            format!("<root z=\"9\" a=\"1\">{item}</root>"),
        ));
    }
    // base64 包装来源：写回必须仍是包装，且再读结构相同、可保存
    for inner in [
        "<root></root>",
        "<root><a x=\"1\"/></root>",
        "<root>text</root>",
        "<root><a><b/></a></root>",
    ] {
        let wrapped = liikesim_rs::network::base64_util::encode(inner.as_bytes());
        cases.push((format!("wrapped {inner}"), wrapped));
    }
    cases
}

/// 对抗样例：结构性非法内容、重复属性、字符引用、CRLF、XML 声明/DOCTYPE/PI、命名空间。
fn adversarial_cases() -> Vec<(String, String)> {
    [
        ("comment trailing dash", "<root><!-- a - --></root>"),
        ("comment double dash", "<root><!-- a -- b --></root>"),
        ("comment ends with dash", "<root><!-- a ---></root>"),
        ("cdata end inside", "<root><![CDATA[a]]]]><![CDATA[>b]]></root>"),
        ("duplicate attribute", "<root><a x=\"1\" x=\"2\"/></root>"),
        ("attr with newline", "<root><a x=\"line1&#10;line2\"/></root>"),
        ("attr with tab", "<root><a x=\"a&#9;b\"/></root>"),
        ("attr with cr", "<root><a x=\"a&#13;b\"/></root>"),
        ("text with crlf", "<root>line1\r\nline2</root>"),
        ("text numeric ref", "<root>&#65;&#x42;</root>"),
        ("text double-encoded", "<root>&amp;amp;</root>"),
        ("name with dots", "<root><a.b-c_d/></root>"),
        ("namespace decl", "<root xmlns:n=\"urn:x\"><n:a/></root>"),
        ("processing instruction", "<root><?pi data?></root>"),
        ("doctype", "<!DOCTYPE root><root/>"),
        ("xml decl", "<?xml version=\"1.0\"?><root/>"),
        ("trailing comment", "<root/><!-- tail -->"),
        ("cdata with amp", "<root><![CDATA[&<>]]></root>"),
        ("nested mixed", "<root><a>x<b>y</b>z</a></root>"),
        ("whitespace-only text", "<root>   </root>"),
        ("leading whitespace", "  \n<root/>"),
        ("bom", "\u{feff}<root/>"),
        ("empty root with newline", "<root>\n\n</root>"),
        ("attr value with quote entity", "<root><a x=\"&quot;q&quot;\"/></root>"),
        ("attr value with apostrophe", "<root><a x=\"it's\"/></root>"),
        ("text with gt", "<root>a &gt; b</root>"),
        ("cdata then element", "<root><![CDATA[x]]><a/></root>"),
        ("comment then text", "<root><!--c-->t</root>"),
        ("deep nesting", "<root><a><b><c><d/></c></b></a></root>"),
        ("element then cdata", "<root><a/><![CDATA[x]]></root>"),
        ("comment only", "<root><!--only--></root>"),
    ]
    .into_iter()
    .map(|(label, text)| (label.to_string(), text.to_string()))
    .collect()
}

#[test]
fn generated_documents_keep_the_read_write_fixed_point() {
    assert_group("generated", &generated_documents(), check_stability, 80);
}

#[test]
fn generated_documents_are_always_savable() {
    assert_group("generated", &generated_documents(), check_savable, 80);
}

#[test]
fn adversarial_documents_keep_the_read_write_fixed_point() {
    assert_group("adversarial", &adversarial_cases(), check_stability, 10);
}

/// **已知发现 F1（`#[ignore]`：不进默认 `cargo test` 门禁）**：
/// 注释含 `--`（或结尾 `-`）的路网读侧接受、写侧永远拒绝。注释在编辑器里没有修改入口
/// ⇒ 用户能打开、怎么改都存不了 —— 正是 ADR-21 / TD-250「读侧分层」要消灭的死锁，
/// 结构面守卫（TD-254 / `ff3c02a`）只加在写侧，没有配对的读侧拒绝。
///
/// 跑：`cargo test --release --test network_doc_fixed_point -- --ignored --nocapture`
#[test]
#[ignore = "已知发现 F1：注释含 `--` 读侧接受、写侧拒绝（能打开永远存不了）"]
fn savability_adversarial_is_red_on_known_finding() {
    assert_group("adversarial", &adversarial_cases(), check_savable, 10);
}
