//! 原始路网 XML 文档模型（G4 路网编辑地基）。
//!
//! 与 [`crate::network::Network`]（只保留仿真所需字段）不同，本模块把 XML 整棵树按顺序保留：
//! 未知元素、未知属性、属性顺序、注释、文本与 CDATA 都不丢。G4 编辑器应在本模型上做字段级
//! 修改，再整体写回，从而避免「从仿真子集重建 XML」造成的数据损坏。
//!
//! - [`NetworkDoc::from_file`] / [`NetworkDoc::from_text`] 自动识别明文 XML 与 base64 包装
//!   （与原版 `XMLBinaryConverter` 的写盘格式一致），并记住来源是否包装，[`NetworkDoc::encode`]
//!   按原包装写回。
//! - [`NetworkDoc::save_to`] 先写同目录临时文件再原子替换目标，失败时清理临时文件。
//! - 根元素必须是 `<root>`（与原版路网文件一致），其余标签不解释，交给上层编辑器校验。

use std::io::Write;
use std::path::{Path, PathBuf};

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::network::base64_util;

/// 一个 XML 节点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmlNode {
    /// 元素节点。
    Element(XmlElement),
    /// 文本节点（已解码实体；元素间的纯缩进空白不保留）。
    Text(String),
    /// 注释节点。
    Comment(String),
    /// CDATA 节点。
    CData(String),
}

/// 一个 XML 元素：标签名、按原顺序保存的属性、子节点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlElement {
    /// 标签名（含命名空间前缀时原样保留）。
    pub name: String,
    /// 属性键值对，保持输入顺序。
    pub attrs: Vec<(String, String)>,
    /// 子节点，保持输入顺序。
    pub children: Vec<XmlNode>,
}

impl XmlElement {
    /// 新建空元素。
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            attrs: Vec::new(),
            children: Vec::new(),
        }
    }

    /// 读取属性值。
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    /// 设置属性：已存在则原位改值（保持属性顺序），否则追加到末尾。
    pub fn set_attr(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        let value = value.into();
        if let Some((_, existing)) = self.attrs.iter_mut().find(|(key, _)| *key == name) {
            *existing = value;
        } else {
            self.attrs.push((name, value));
        }
    }

    /// 删除属性，返回被删除的值。
    pub fn remove_attr(&mut self, name: &str) -> Option<String> {
        let index = self.attrs.iter().position(|(key, _)| key == name)?;
        Some(self.attrs.remove(index).1)
    }

    /// 深度优先（文档顺序）查找所有同名后代元素（含自身）。
    pub fn find_all(&self, tag: &str) -> Vec<&XmlElement> {
        let mut out = Vec::new();
        collect_refs(self, tag, &mut out);
        out
    }

    /// 深度优先（文档顺序）查找所有同名后代元素的可变引用（含自身）。
    pub fn find_all_mut(&mut self, tag: &str) -> Vec<&mut XmlElement> {
        let mut out = Vec::new();
        collect_muts(self, tag, &mut out);
        out
    }

    /// 深度优先查找第一个同名后代元素（含自身）。
    pub fn find_first(&self, tag: &str) -> Option<&XmlElement> {
        if self.name == tag {
            return Some(self);
        }
        self.children.iter().find_map(|node| match node {
            XmlNode::Element(child) => child.find_first(tag),
            _ => None,
        })
    }

    /// 深度优先查找第一个同名后代元素的可变引用（含自身）。
    pub fn find_first_mut(&mut self, tag: &str) -> Option<&mut XmlElement> {
        if self.name == tag {
            return Some(self);
        }
        self.children.iter_mut().find_map(|node| match node {
            XmlNode::Element(child) => child.find_first_mut(tag),
            _ => None,
        })
    }

    /// 直接子元素中查找第一个指定标签（不递归）。
    pub fn child(&self, tag: &str) -> Option<&XmlElement> {
        self.children.iter().find_map(|node| match node {
            XmlNode::Element(child) if child.name == tag => Some(child),
            _ => None,
        })
    }

    /// 直接子元素中查找第一个指定标签的可变引用（不递归）。
    pub fn child_mut(&mut self, tag: &str) -> Option<&mut XmlElement> {
        self.children.iter_mut().find_map(|node| match node {
            XmlNode::Element(child) if child.name == tag => Some(child),
            _ => None,
        })
    }
}

fn collect_refs<'a>(element: &'a XmlElement, tag: &str, out: &mut Vec<&'a XmlElement>) {
    if element.name == tag {
        out.push(element);
    }
    for node in &element.children {
        if let XmlNode::Element(child) = node {
            collect_refs(child, tag, out);
        }
    }
}

fn collect_muts<'a>(element: &'a mut XmlElement, tag: &str, out: &mut Vec<&'a mut XmlElement>) {
    if element.name == tag {
        out.push(element);
        return;
    }
    for node in &mut element.children {
        if let XmlNode::Element(child) = node {
            collect_muts(child, tag, out);
        }
    }
}

/// 原始路网 XML 文档。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkDoc {
    root: XmlElement,
    wrapped: bool,
}

impl NetworkDoc {
    /// 解析路网文本（自动识别 base64 包装与明文；根元素必须是 `<root>`）。
    pub fn from_text(text: &str) -> Result<Self, String> {
        let (xml, wrapped) = crate::network::decode_network_text(text)?;
        if xml.trim().is_empty() {
            return Err("路网 XML 为空".to_string());
        }
        let root = parse_document(&xml)?;
        if root.name != "root" {
            return Err(format!("路网 XML 根元素必须是 <root>，实际为 <{}>", root.name));
        }
        // 文本 / CDATA / 注释三类节点在编辑器里**没有修改入口**
        // （`NetworkEditModel` 只改表格字段）⇒ 它们含非法字符时若等到保存才拒，就是
        // 「能打开、永远存不了」的死锁。所以这三类在**读侧**就拒绝；属性值（可在表格里改）
        // 保留「读侧宽容 + 写侧拒绝」（见 `save_to` 的守卫）。
        if let Some(location) = illegal_non_editable_char_location(&root) {
            return Err(format!(
                "路网含 XML 1.0 不允许的字符（{location}）；该节点在编辑器内不可修改，请修复源文件后重新打开"
            ));
        }
        if let Some(location) = unrepresentable_comment_location(&root) {
            return Err(format!(
                "路网注释无法写回（{location}）；该节点在编辑器内不可修改，请修复源文件后重新打开"
            ));
        }
        Ok(Self { root, wrapped })
    }

    /// 读取路网文件（自动识别 base64 包装与明文）。
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read(path).map_err(|err| format!("读取路网文件失败 {path:?}: {err}"))?;
        let text = String::from_utf8(raw)
            .map_err(|err| format!("路网文件不是 UTF-8（{path:?}）: {err}"))?;
        Self::from_text(&text)
    }

    /// 根元素 `<root>`（只读）。
    pub fn root(&self) -> &XmlElement {
        &self.root
    }

    /// 根元素 `<root>`（可变，供编辑器做字段级修改）。
    pub fn root_mut(&mut self) -> &mut XmlElement {
        &mut self.root
    }

    /// 来源是否为 base64 包装格式。
    pub fn wrapped(&self) -> bool {
        self.wrapped
    }

    /// 顶层 section（`<root>` 的直接子元素）只读查找。
    pub fn section(&self, name: &str) -> Option<&XmlElement> {
        self.root.child(name)
    }

    /// 顶层 section 可变查找。
    pub fn section_mut(&mut self, name: &str) -> Option<&mut XmlElement> {
        self.root.child_mut(name)
    }

    /// 序列化为规范缩进 XML（UTF-8 声明 + 2 空格缩进）。
    pub fn to_xml(&self) -> String {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        write_element(&self.root, 0, &mut out);
        out
    }

    /// 按来源包装写回：base64 来源 ⇒ 单行 base64；明文来源 ⇒ UTF-8 XML。
    pub fn encode(&self) -> String {
        let xml = self.to_xml();
        if self.wrapped {
            base64_util::encode(xml.as_bytes())
        } else {
            xml
        }
    }

    /// 原子写回文件：先写同目录独占临时文件，再重命名替换目标；失败清理临时文件。
    ///
    /// 临时文件名带类型标签、进程号与序号并用 `create_new` 独占创建：不会截断或消耗
    /// 目标旁已存在的 `<文件名>.tmp` / `<文件名>.validate.tmp` 等同名相邻文件。
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if path.is_dir() {
            return Err(format!("写回目标不是文件: {path:?}"));
        }
        let tmp_path = self.write_encoded_to_temp(path, "save")?;
        if let Err(err) = std::fs::rename(&tmp_path, path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!("替换路网文件失败 {path:?}: {err}"));
        }
        Ok(())
    }

    /// 写出一份隔离临时副本（与正式写回同样的包装与合法性守卫），供上层只读校验；
    /// 返回临时文件路径，调用方负责校验后删除。
    pub(crate) fn save_temp_for_validation(&self, path: &Path) -> Result<PathBuf, String> {
        self.write_encoded_to_temp(path, "validate")
    }

    /// 校验整棵树的 XML 合法性后编码；写盘守卫在创建任何临时文件之前执行。
    fn encode_checked(&self) -> Result<String, String> {
        // 读侧宽容（能打开既有坏文件去修），但**不得把非法字符写出去**——
        // XML 1.0 里 C0 连字符引用都不合法，写出去的文件会被其它 XML 消费者拒收。
        // 放在临时文件创建之前：拒绝时磁盘一个字节都不动。
        if let Some(location) = illegal_xml_char_location(&self.root) {
            return Err(format!(
                "路网含 XML 1.0 不允许的字符（{location}）；请先修正该处再保存"
            ));
        }
        // 字符层之外再守结构面——元素/属性名须合 XML 1.0 `Name` 产生式，注释
        // 不得含 `--`/以 `-` 结尾，CDATA 不得含 `]]>`（拼出去就是不可解析的 XML）。
        if let Some(location) = illegal_xml_structure_location(&self.root) {
            return Err(format!(
                "路网含 XML 结构不合法内容（{location}）；请先修正该处再保存"
            ));
        }
        Ok(self.encode())
    }

    /// 把编码结果写入目标旁一个独占创建的新临时文件并返回其路径；失败清理该临时文件。
    fn write_encoded_to_temp(&self, path: &Path, tag: &str) -> Result<PathBuf, String> {
        let encoded = self.encode_checked()?;
        let (tmp_path, mut file) = create_temp_sibling(path, tag)?;
        if let Err(err) = file.write_all(encoded.as_bytes()) {
            drop(file);
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!("写入临时路网文件失败 {tmp_path:?}: {err}"));
        }
        Ok(tmp_path)
    }
}

/// 在 `path` 同目录以独占方式（`create_new`）创建临时文件，返回路径与写句柄。
///
/// 文件名形如 `<原文件名>.<tag>.<pid>.<序号>.tmp`：与调用方可能预置的
/// `<原文件名>.tmp` / `<原文件名>.validate.tmp` 不相交，且同名并发创建时后到者自动换序号。
pub(crate) fn create_temp_sibling(
    path: &Path,
    tag: &str,
) -> Result<(PathBuf, std::fs::File), String> {
    let file_name = path
        .file_name()
        .ok_or_else(|| format!("写回目标缺少文件名: {path:?}"))?;
    let parent = path.parent().filter(|dir| !dir.as_os_str().is_empty());
    for attempt in 0..1000u32 {
        let mut temp_name = file_name.to_os_string();
        temp_name.push(format!(".{tag}.{}.{}.tmp", std::process::id(), attempt));
        let candidate = match parent {
            Some(dir) => dir.join(&temp_name),
            None => PathBuf::from(&temp_name),
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(format!("创建临时路网文件失败 {candidate:?}: {err}")),
        }
    }
    Err(format!(
        "无法在 {path:?} 旁创建独占临时文件：同名序号已用尽"
    ))
}

fn parse_document(xml: &str) -> Result<XmlElement, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut stack: Vec<XmlElement> = Vec::new();
    let mut root: Option<XmlElement> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(start)) => {
                stack.push(element_from_start(&start)?);
            }
            Ok(Event::Empty(empty)) => {
                let element = element_from_start(&empty)?;
                attach_element(element, &mut stack, &mut root)?;
            }
            Ok(Event::End(end)) => {
                let name = String::from_utf8_lossy(end.name().as_ref()).to_string();
                let Some(element) = stack.pop() else {
                    return Err(format!("XML 结束标签 </{name}> 没有对应开始标签"));
                };
                if element.name != name {
                    return Err(format!(
                        "XML 标签不匹配：开始 <{}>，结束 </{name}>",
                        element.name
                    ));
                }
                attach_element(element, &mut stack, &mut root)?;
            }
            Ok(Event::Text(text)) => {
                if let Some(parent) = stack.last_mut() {
                    let decoded = text
                        .unescape()
                        .map_err(|err| format!("XML 文本实体解码失败: {err}"))?;
                    if !decoded.trim().is_empty() {
                        parent.children.push(XmlNode::Text(decoded.into_owned()));
                    }
                }
            }
            Ok(Event::CData(data)) => {
                if let Some(parent) = stack.last_mut() {
                    let text = String::from_utf8(data.as_ref().to_vec())
                        .map_err(|err| format!("XML CDATA 不是 UTF-8: {err}"))?;
                    parent.children.push(XmlNode::CData(text));
                }
            }
            Ok(Event::Comment(comment)) => {
                if let Some(parent) = stack.last_mut() {
                    let text = String::from_utf8_lossy(comment.as_ref()).to_string();
                    parent.children.push(XmlNode::Comment(text));
                }
            }
            Ok(Event::Decl(_)) | Ok(Event::PI(_)) | Ok(Event::DocType(_)) => {}
            Ok(Event::Eof) => break,
            Err(err) => return Err(format!("XML 解析错误: {err}")),
        }
        buf.clear();
    }

    if let Some(unclosed) = stack.last() {
        return Err(format!("XML 标签未闭合: <{}>", unclosed.name));
    }
    root.ok_or_else(|| "路网 XML 没有根元素".to_string())
}

fn element_from_start(start: &quick_xml::events::BytesStart<'_>) -> Result<XmlElement, String> {
    let name = String::from_utf8_lossy(start.name().as_ref()).to_string();
    let mut attrs = Vec::new();
    for attr in start.attributes() {
        let attr = attr.map_err(|err| format!("XML 属性解析失败 <{name}>: {err}"))?;
        let key = String::from_utf8_lossy(attr.key.as_ref()).to_string();
        let value = attr
            .unescape_value()
            .map_err(|err| format!("XML 属性值解码失败 <{name} {key}>: {err}"))?
            .into_owned();
        attrs.push((key, value));
    }
    Ok(XmlElement {
        name,
        attrs,
        children: Vec::new(),
    })
}

fn attach_element(
    element: XmlElement,
    stack: &mut Vec<XmlElement>,
    root: &mut Option<XmlElement>,
) -> Result<(), String> {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(XmlNode::Element(element));
        return Ok(());
    }
    if root.is_some() {
        return Err("路网 XML 存在多个根元素".to_string());
    }
    *root = Some(element);
    Ok(())
}

fn write_open_tag(element: &XmlElement, out: &mut String) {
    out.push('<');
    out.push_str(&element.name);
    for (key, value) in &element.attrs {
        out.push(' ');
        out.push_str(key);
        out.push_str("=\"");
        out.push_str(&escape_attr(value));
        out.push('"');
    }
    out.push('>');
}

fn write_inline(node: &XmlNode, out: &mut String) {
    match node {
        XmlNode::Element(element) => {
            write_open_tag(element, out);
            for child in &element.children {
                write_inline(child, out);
            }
            out.push_str("</");
            out.push_str(&element.name);
            out.push('>');
        }
        XmlNode::Text(text) => out.push_str(&escape_text(text)),
        XmlNode::Comment(text) => {
            out.push_str("<!--");
            out.push_str(text);
            out.push_str("-->");
        }
        XmlNode::CData(text) => {
            out.push_str("<![CDATA[");
            out.push_str(text);
            out.push_str("]]>");
        }
    }
}

fn write_element(element: &XmlElement, depth: usize, out: &mut String) {
    let indent = "  ".repeat(depth);
    if element.children.is_empty() {
        out.push_str(&indent);
        write_open_tag(element, out);
        out.truncate(out.len() - 1);
        out.push_str("/>\n");
        return;
    }
    let has_element = element
        .children
        .iter()
        .any(|node| matches!(node, XmlNode::Element(_)));
    let has_char_data = element
        .children
        .iter()
        .any(|node| matches!(node, XmlNode::Text(_) | XmlNode::CData(_)));
    // 纯文本/CDATA 或无元素混排内容：内联写出，不插入缩进空白（避免改变文本语义）。
    if !has_element || has_char_data {
        out.push_str(&indent);
        write_open_tag(element, out);
        for node in &element.children {
            write_inline(node, out);
        }
        out.push_str("</");
        out.push_str(&element.name);
        out.push_str(">\n");
        return;
    }
    out.push_str(&indent);
    write_open_tag(element, out);
    out.push('\n');
    for node in &element.children {
        match node {
            XmlNode::Element(child) => write_element(child, depth + 1, out),
            XmlNode::Comment(text) => {
                out.push_str(&"  ".repeat(depth + 1));
                out.push_str("<!--");
                out.push_str(text);
                out.push_str("-->\n");
            }
            XmlNode::Text(text) => {
                out.push_str(&"  ".repeat(depth + 1));
                out.push_str(&escape_text(text));
                out.push('\n');
            }
            XmlNode::CData(text) => {
                out.push_str(&"  ".repeat(depth + 1));
                out.push_str("<![CDATA[");
                out.push_str(text);
                out.push_str("]]>\n");
            }
        }
    }
    out.push_str(&indent);
    out.push_str("</");
    out.push_str(&element.name);
    out.push_str(">\n");
}

/// 字符是否落在 XML 1.0（第 5 版）的 `NameStartChar` 产生式内。
fn is_xml_name_start_char(ch: char) -> bool {
    let code = ch as u32;
    matches!(
        code,
        0x3A
            | 0x41..=0x5A
            | 0x5F
            | 0x61..=0x7A
            | 0xC0..=0xD6
            | 0xD8..=0xF6
            | 0xF8..=0x2FF
            | 0x370..=0x37D
            | 0x37F..=0x1FFF
            | 0x200C..=0x200D
            | 0x2070..=0x218F
            | 0x2C00..=0x2FEF
            | 0x3001..=0xD7FF
            | 0xF900..=0xFDCF
            | 0xFDF0..=0xFFFD
            | 0x10000..=0xEFFFF
    )
}

/// 字符是否落在 XML 1.0（第 5 版）的 `NameChar` 产生式内（`NameStartChar` + `-` `.` 数字等）。
fn is_xml_name_char(ch: char) -> bool {
    let code = ch as u32;
    is_xml_name_start_char(ch)
        || matches!(
            code,
            0x2D | 0x2E | 0x30..=0x39 | 0xB7 | 0x300..=0x36F | 0x203F..=0x2040
        )
}

/// 是否合法 XML 名称（`Name` 产生式：非空、首字符 `NameStartChar`、其余 `NameChar`）。
///
/// 写盘守卫用：元素名 / 属性名含空格、`<`、`=`、引号、数字开头等都会拼出
/// 不可解析的 XML。`char` 已排除代理区，无需另查。
fn is_legal_xml_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    is_xml_name_start_char(first) && chars.all(is_xml_name_char)
}

/// 在整棵子树里找第一处 **XML 结构不合法** 的位置（人读串），无则 `None`。
///
/// 与 [`illegal_xml_char_location`] 互补：那边管 `Char` 产生式（字符层面），这边管
/// 拼出去会产出不可解析 XML 的结构面：元素名/属性名不合 `Name` 产生式、
/// 注释含 `--` 或以 `-` 结尾、CDATA 含 `]]>`；以及同一元素内**属性名重复**（
/// XML 规范「唯一属性名」合规项：`attrs` 是公开 `Vec`，直接 `push` 可绕过
/// [`XmlElement::set_attr`] 的原位改值）。文本/属性值经 `escape_text`/`escape_attr`
/// 转义（`>` → `&gt;`）不会拼出 `]]>`，故不查。解析路径不可达这几支（quick-xml 先拒），
/// 仅经公开可变入口 `root_mut` 程序化注入时可达。
fn illegal_xml_structure_location(element: &XmlElement) -> Option<String> {
    if !is_legal_xml_name(&element.name) {
        return Some(format!("元素名 <{}> 不是合法 XML 名称", element.name));
    }
    let mut seen_attrs = std::collections::HashSet::new();
    for (name, _) in &element.attrs {
        if !is_legal_xml_name(name) {
            return Some(format!("<{}> 属性名 {name} 不是合法 XML 名称", element.name));
        }
        if !seen_attrs.insert(name.as_str()) {
            return Some(format!("<{}> 属性名 {name} 重复", element.name));
        }
    }
    for node in &element.children {
        match node {
            XmlNode::Element(child) => {
                if let Some(location) = illegal_xml_structure_location(child) {
                    return Some(location);
                }
            }
            XmlNode::Comment(text) => {
                if let Some(reason) = comment_structure_error(text) {
                    return Some(format!("<{}> {reason}", element.name));
                }
            }
            XmlNode::CData(text) => {
                if text.contains("]]>") {
                    return Some(format!("<{}> CDATA 含 `]]>`", element.name));
                }
            }
            XmlNode::Text(_) => {}
        }
    }
    None
}

/// 字符是否落在 XML 1.0 的 `Char` 产生式内：
/// `#x9 | #xA | #xD | [#x20-#xD7FF] | [#xE000-#xFFFD] | [#x10000-#x10FFFF]`。
///
/// Rust 的 `char` 已排除代理区，故只需排除 C0（TAB/LF/CR 除外）、`U+FFFE`、`U+FFFF`。
/// **这是全仓唯一的「XML 文本合法性」判据**（`network_edit::validate_xml_text` 与写盘守卫共用）。
pub(crate) fn is_legal_xml_char(ch: char) -> bool {
    let code = ch as u32;
    matches!(code, 0x09 | 0x0A | 0x0D)
        || (0x20..=0xD7FF).contains(&code)
        || (0xE000..=0xFFFD).contains(&code)
        || (0x10000..=0x10FFFF).contains(&code)
}

/// 文本中第一个 XML 1.0 不允许的字符（无则 `None`）。
pub(crate) fn first_illegal_xml_char(text: &str) -> Option<char> {
    text.chars().find(|ch| !is_legal_xml_char(*ch))
}

/// 在整棵子树里找第一处**不可编辑节点**（文本 / CDATA / 注释）里的非法字符位置。
///
/// 与 [`illegal_xml_char_location`] 的区别：只查这三类（编辑器无修改入口）⇒ 在**读侧**拒绝，
/// 避免「能打开、永远存不了」的死锁（review-250）。属性值/元素名不在此列（可在表格里改）。
fn illegal_non_editable_char_location(element: &XmlElement) -> Option<String> {
    for node in &element.children {
        let (label, text) = match node {
            XmlNode::Element(child) => {
                if let Some(location) = illegal_non_editable_char_location(child) {
                    return Some(location);
                }
                continue;
            }
            XmlNode::Text(text) => ("文本", text),
            XmlNode::CData(text) => ("CDATA", text),
            XmlNode::Comment(text) => ("注释", text),
        };
        if let Some(ch) = first_illegal_xml_char(text) {
            return Some(format!(
                "<{}> {label} 含 U+{:04X}",
                element.name,
                ch as u32
            ));
        }
    }
    None
}

/// 注释里不能出现的结构（XML 1.0：`--` 与结尾 `-`），返回人读原因。
///
/// 读侧（[`unrepresentable_comment_location`]）与写侧（[`illegal_xml_structure_location`]）
/// **共用这一份判据**——F1 的成因正是两侧判据不同步（写侧拒、读侧放行）。
fn comment_structure_error(text: &str) -> Option<&'static str> {
    if text.contains("--") {
        return Some("注释含 `--`");
    }
    if text.ends_with('-') {
        return Some("注释以 `-` 结尾");
    }
    None
}

/// 在整棵子树里找第一处**写不回去的注释**（含 `--` 或以 `-` 结尾）。
///
/// XML 1.0 不允许注释里出现 `--`、也不允许注释以 `-` 结尾，写侧守卫
/// （[`illegal_xml_structure_location`]）必然拒绝；而注释在编辑器里没有修改入口 ⇒
/// 读侧就拒，否则用户「能打开、怎么改都存不了」（F1，R3 性质见
/// `tests/network_doc_fixed_point.rs`）。
fn unrepresentable_comment_location(element: &XmlElement) -> Option<String> {
    for node in &element.children {
        match node {
            XmlNode::Element(child) => {
                if let Some(location) = unrepresentable_comment_location(child) {
                    return Some(location);
                }
            }
            XmlNode::Comment(text) => {
                if let Some(reason) = comment_structure_error(text) {
                    return Some(format!("<{}> {reason}", element.name));
                }
            }
            _ => {}
        }
    }
    None
}

/// 在整棵子树里找第一处非法字符的位置（人读串，含元素与属性/节点类别），无则 `None`。
///
/// 覆盖元素名、属性名、属性值、文本、CDATA 与注释——**渲染层不会转义这些字符**
/// （XML 1.0 里 C0 连字符引用都不允许），所以只能在写盘前拦。
fn illegal_xml_char_location(element: &XmlElement) -> Option<String> {
    if let Some(ch) = first_illegal_xml_char(&element.name) {
        return Some(format!("元素名 <{}> 含 U+{:04X}", element.name, ch as u32));
    }
    for (name, value) in &element.attrs {
        if let Some(ch) = first_illegal_xml_char(name) {
            return Some(format!("<{}> 属性名 {name} 含 U+{:04X}", element.name, ch as u32));
        }
        if let Some(ch) = first_illegal_xml_char(value) {
            return Some(format!(
                "<{}> 属性 {name} 含 U+{:04X}",
                element.name,
                ch as u32
            ));
        }
    }
    for node in &element.children {
        let (label, text) = match node {
            XmlNode::Element(child) => {
                if let Some(location) = illegal_xml_char_location(child) {
                    return Some(location);
                }
                continue;
            }
            XmlNode::Text(text) => ("文本", text),
            XmlNode::CData(text) => ("CDATA", text),
            XmlNode::Comment(text) => ("注释", text),
        };
        if let Some(ch) = first_illegal_xml_char(text) {
            return Some(format!(
                "<{}> {label} 含 U+{:04X}",
                element.name,
                ch as u32
            ));
        }
    }
    None
}

fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

pub(crate) fn escape_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 全库随包路网（含原版示例网）都满足「读入 → 写出 → 再读入」幂等。
    ///
    /// 这是编辑器保存路径的回归底线：`to_xml` 的输出必须能被 `from_text` 原样再吃下，
    /// 且第二次输出与第一次逐字节相同。base64 包装在 `from_text` 内解码，写出为明文 XML。
    #[test]
    fn shipped_networks_round_trip_is_idempotent() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("networks");
        let mut checked = 0usize;
        for entry in std::fs::read_dir(&dir).expect("networks/ 应存在") {
            let path = entry.expect("目录项可读").path();
            if path.extension().and_then(|e| e.to_str()) != Some("xml") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("路网可读");
            let doc =
                NetworkDoc::from_text(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let first = doc.to_xml();
            let again = NetworkDoc::from_text(&first)
                .unwrap_or_else(|e| panic!("{} 写出后二次读入失败: {e}", path.display()));
            assert_eq!(first, again.to_xml(), "{} round-trip 不幂等", path.display());
            assert!(
                first.contains("<route"),
                "{} 写出结果应为含路段表的明文 XML",
                path.display()
            );
            checked += 1;
        }
        assert!(checked >= 14, "networks/ 至少应有 14 张路网，实际 {checked}");
    }

    const SAMPLE: &str = r#"<root>
  <routes>
    <route roadNo="1" name="主路 &amp; 辅路" laneNum="2" length="100.5" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="30.0"/>
  </lanes>
  <unknownSection keep="yes" order="1">
    <!-- 保留的注释 -->
    <custom>值 &lt;x&gt;</custom>
    <![CDATA[raw <data> & more]]>
  </unknownSection>
</root>"#;

    /// 属性值里的 XML 1.0 非法字符（`&#1;` ⇒ U+0001）**能读进来**（读侧宽容，与「只有可编辑字段读侧宽容」的规则同口径），
    /// 但**不得写出去**——写盘前守卫拒绝并点名位置；目标文件一个字节都不动。
    #[test]
    fn save_refuses_document_whose_attribute_has_an_illegal_xml_char() {
        let doc = NetworkDoc::from_text(r#"<root><a name="x&#1;y"/></root>"#).expect("读侧宽容");
        assert_eq!(doc.root().find_first("a").unwrap().attr("name"), Some("x\u{1}y"));
        let dir = std::env::temp_dir().join(format!("liikesim_illegal_attr_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("net.xml");
        let err = doc.save_to(&path).expect_err("含非法字符必须拒绝写盘");
        assert!(err.contains("U+0001"), "错误串应点名码位: {err}");
        assert!(err.contains("<a>") && err.contains("name"), "错误串应点名元素与属性: {err}");
        assert!(!path.exists(), "拒绝时不得留下目标文件");
        assert!(
            !dir.join("net.xml.tmp").exists(),
            "拒绝时不得留下临时文件"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 文本 / CDATA / 注释里的非法字符同样被拦（写盘守卫覆盖整棵树，不只属性）。
    /// review-250：文本 / CDATA / 注释在编辑器里**没有修改入口** ⇒ 含非法字符时在**读侧**就拒
    /// （错误串点名元素与节点类别），避免「能打开、永远存不了」的死锁。
    #[test]
    fn parse_rejects_illegal_char_in_non_editable_nodes() {
        for (label, xml, kind) in [
            ("text", "<root><a>x&#2;y</a></root>", "文本"),
            ("cdata", "<root><a><![CDATA[x\u{3}y]]></a></root>", "CDATA"),
            ("comment", "<root><!--x\u{4}y--></root>", "注释"),
        ] {
            let err = NetworkDoc::from_text(xml)
                .expect_err(&format!("{label} 应被读侧拒绝"));
            assert!(err.contains("XML 1.0"), "{label} 错误串: {err}");
            assert!(
                err.contains(kind),
                "{label} 错误串应点名节点类别 {kind}: {err}"
            );
        }
    }

    /// 注释里的 `--` 与结尾 `-` 在 XML 1.0 里不合法 ⇒ 写侧守卫必拒；注释又没有修改入口，
    /// 所以必须在**读侧**就拒（F1：否则「能打开、怎么改都存不了」）。错误串点名元素。
    #[test]
    fn parse_rejects_comments_that_cannot_be_written_back() {
        for (label, xml, needle) in [
            ("double dash", "<root><!-- a -- b --></root>", "`--`"),
            ("ends with dash", "<root><!-- a ---></root>", "结尾"),
            ("nested", "<root><a><!-- x -- y --></a></root>", "<a>"),
        ] {
            let err = NetworkDoc::from_text(xml)
                .expect_err(&format!("{label} 应被读侧拒绝"));
            assert!(
                err.contains("注释") && err.contains(needle),
                "{label} 错误串应点名注释与原因 {needle}: {err}"
            );
        }
        // 正例：单个连字符、结尾是空格/文字的注释照常可读可存。
        for ok in [
            "<root><!-- a - b --></root>",
            "<root><!-- a - --></root>",
            "<root><!--tail--></root>",
        ] {
            let doc = NetworkDoc::from_text(ok).expect("合法注释必须可读");
            doc.encode();
        }
    }

    /// XML 1.0 `Char` 产生式边界：TAB/LF/CR 与合法上界（U+D7FF / U+FFFD / U+10FFFF / 非 BMP
    /// 如 U+1F600）放行；C0、U+FFFE、U+FFFF 拒绝。
    #[test]
    fn is_legal_xml_char_matches_the_xml_1_0_char_production() {
        for ch in [
            '\u{9}', '\u{A}', '\u{D}', '\u{20}', '\u{D7FF}', '\u{E000}', '\u{FFFD}', '\u{10000}',
            '\u{1F600}', '\u{10FFFF}',
        ] {
            assert!(is_legal_xml_char(ch), "应放行 U+{:04X}", ch as u32);
        }
        for ch in ['\u{0}', '\u{1}', '\u{8}', '\u{B}', '\u{C}', '\u{1F}', '\u{FFFE}', '\u{FFFF}'] {
            assert!(!is_legal_xml_char(ch), "应拒绝 U+{:04X}", ch as u32);
        }
    }

    /// 合法非 BMP 文本（如 😀 U+1F600）与合法控制字符 TAB/LF/CR 都能写盘并原样读回。
    #[test]
    fn save_allows_legal_control_chars_and_non_bmp_text() {
        let doc = NetworkDoc::from_text(
            r#"<root><a name="x&#9;y&#10;z&#13;w" note="笑脸😀"/></root>"#,
        )
        .expect("解析");
        let dir = std::env::temp_dir().join(format!("liikesim_legal_ctrl_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("net.xml");
        doc.save_to(&path).expect("合法控制字符与非 BMP 文本必须可写盘");
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("&#9;") && saved.contains("&#10;") && saved.contains("&#13;"), "{saved}");
        assert!(saved.contains("笑脸😀"), "{saved}");
        let reloaded = NetworkDoc::from_file(&path).expect("回读");
        assert_eq!(reloaded.root().find_first("a").unwrap().attr("note"), Some("笑脸😀"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// review-250 Nit：写盘守卫对元素名 / 属性名 / 程序化注入的注释也拦（解析路径不可达这些分支，
    /// 但 `root_mut` 是公开可变入口，能构造出来）。这里同时钉住 4 类位置文案。
    #[test]
    fn save_guard_covers_element_name_attr_name_and_injected_comment() {
        let dir = std::env::temp_dir().join(format!("liikesim_guard_branches_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("net.xml");

        let mut doc = NetworkDoc::from_text(r#"<root><a name="1"/></root>"#).expect("解析");
        doc.root_mut().children.push(XmlNode::Element(XmlElement {
            name: "bad\u{1}name".into(),
            attrs: Vec::new(),
            children: Vec::new(),
        }));
        let err = doc.save_to(&path).expect_err("元素名含非法字符必须拒绝");
        assert!(err.contains("元素名") && err.contains("U+0001"), "{err}");
        assert!(!path.exists());

        let mut doc = NetworkDoc::from_text(r#"<root><a name="1"/></root>"#).expect("解析");
        if let XmlNode::Element(a) = &mut doc.root_mut().children[0] {
            a.attrs.push(("bad\u{2}key".into(), "1".into()));
        }
        let err = doc.save_to(&path).expect_err("属性名含非法字符必须拒绝");
        assert!(err.contains("属性名") && err.contains("U+0002"), "{err}");

        let mut doc = NetworkDoc::from_text(r#"<root><a name="1"/></root>"#).expect("解析");
        doc.root_mut()
            .children
            .push(XmlNode::Comment("injected\u{3}".into()));
        let err = doc.save_to(&path).expect_err("程序化注入的注释含非法字符必须拒绝");
        assert!(err.contains("注释") && err.contains("U+0003"), "{err}");
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// XML 1.0 `Name` 产生式边界——合法名（含 `-`/`.`/数字在后位、CJK、非 BMP、
    /// 组合符 U+0300–U+036F、中点 U+00B7）放行；空名、数字开头、空格/`<`/`=`/引号/`/`、`-` 开头拒绝。
    #[test]
    fn is_legal_xml_name_matches_the_xml_1_0_name_production() {
        for name in ["root", "a-b.c", "_x:1", "路段", "𠀀", "x\u{B7}y", "n\u{300}m", ":x"] {
            assert!(is_legal_xml_name(name), "应放行 {name:?}");
        }
        for name in ["", "1abc", "a b", "a<b", "a=b", "a\"b", "a/b", "-a", ".a", "a\u{0}"] {
            assert!(!is_legal_xml_name(name), "应拒绝 {name:?}");
        }
    }

    /// 写盘守卫的结构面（元素/属性名 Name 产生式、注释 `--`/尾 `-`、CDATA `]]>`）——
    /// 解析路径下 quick-xml 先拒，这些分支仅经公开可变入口 `root_mut` 可达。拒绝时磁盘不动。
    #[test]
    fn save_guard_covers_xml_structural_violations() {
        let dir = std::env::temp_dir().join(format!("liikesim_struct_guard_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("net.xml");
        let fresh = || NetworkDoc::from_text(r#"<root><a name="1"/></root>"#).expect("解析");

        // ① 元素名含空格（`<`/`=` 同属 Name 产生式之外）
        let mut doc = fresh();
        doc.root_mut().children.push(XmlNode::Element(XmlElement::new("bad name")));
        let err = doc.save_to(&path).expect_err("元素名含空格必须拒绝");
        assert!(err.contains("元素名") && err.contains("bad name"), "{err}");
        assert!(!path.exists() && !dir.join("net.xml.tmp").exists());

        // ② 属性名含 `=`
        let mut doc = fresh();
        if let XmlNode::Element(a) = &mut doc.root_mut().children[0] {
            a.attrs.push(("bad=key".into(), "1".into()));
        }
        let err = doc.save_to(&path).expect_err("属性名含 = 必须拒绝");
        assert!(err.contains("属性名") && err.contains("bad=key"), "{err}");

        // ③ 注释含 `--`
        let mut doc = fresh();
        doc.root_mut().children.push(XmlNode::Comment("a -- b".into()));
        let err = doc.save_to(&path).expect_err("注释含 -- 必须拒绝");
        assert!(err.contains("注释") && err.contains("--"), "{err}");

        // ④ 注释以 `-` 结尾（<!-- x ---> 不可解析）
        let mut doc = fresh();
        doc.root_mut().children.push(XmlNode::Comment("tail-".into()));
        let err = doc.save_to(&path).expect_err("注释以 - 结尾必须拒绝");
        assert!(err.contains("注释") && err.contains("结尾"), "{err}");

        // ⑤ CDATA 含 `]]>`
        let mut doc = fresh();
        doc.root_mut().children.push(XmlNode::CData("x]]>y".into()));
        let err = doc.save_to(&path).expect_err("CDATA 含 ]]> 必须拒绝");
        assert!(err.contains("CDATA") && err.contains("]]>"), "{err}");
        assert!(!path.exists() && !dir.join("net.xml.tmp").exists());

        // 正例：合法名字与含单个 `-` 的注释照常写盘
        let mut doc = fresh();
        doc.root_mut().children.push(XmlNode::Element(XmlElement::new("ok-name.1")));
        doc.root_mut().children.push(XmlNode::Comment("a - b".into()));
        doc.save_to(&path).expect("合法结构必须可写盘");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 读侧 quick-xml 先拒重复属性（实测 0.37.5 报 `duplicated attribute`）⇒ 写盘守卫的
    /// 重复面只对 `root_mut` 程序化注入可达。这里钉住读侧口径，免得升级依赖后静默变成「能读」。
    #[test]
    fn from_text_rejects_duplicate_attributes_at_parse_time() {
        let err = NetworkDoc::from_text(r#"<root><a name="1" note="n" name="2"/></root>"#)
            .expect_err("重复属性必须读侧被拒");
        assert!(err.contains("属性解析失败") && err.contains("duplicated attribute"), "{err}");
    }

    /// 写盘守卫的重复属性名面——`attrs` 是公开 `Vec`，`push` 同名键能绕过 `set_attr`
    /// 的原位改值；写出去就是 WFC「唯一属性名」违规、回读时后值盖前值。不相邻的同名对也要抓
    /// （只比相邻会漏）。`set_attr` 对既有键原位改值不产重复，照常写盘。
    #[test]
    fn save_guard_rejects_duplicate_attribute_names() {
        let dir = std::env::temp_dir().join(format!("liikesim_dup_attr_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("net.xml");
        let fresh = || NetworkDoc::from_text(r#"<root><a name="1" note="n"/></root>"#).expect("解析");

        // 不相邻的同名属性对（name … name）
        let mut doc = fresh();
        if let XmlNode::Element(a) = &mut doc.root_mut().children[0] {
            a.attrs.push(("extra".into(), "x".into()));
            a.attrs.push(("name".into(), "2".into()));
        }
        let err = doc.save_to(&path).expect_err("重复属性名必须拒绝");
        assert!(err.contains("属性名") && err.contains("name") && err.contains("重复"), "{err}");
        assert!(!path.exists() && !dir.join("net.xml.tmp").exists());

        // 相邻的同名属性对同样拒绝
        let mut doc = fresh();
        if let XmlNode::Element(a) = &mut doc.root_mut().children[0] {
            a.attrs.push(("note".into(), "m".into()));
        }
        let err = doc.save_to(&path).expect_err("相邻重复属性名必须拒绝");
        assert!(err.contains("note") && err.contains("重复"), "{err}");

        // 嵌套子元素里的重复也要抓到，并点名子元素
        let mut doc = fresh();
        if let XmlNode::Element(a) = &mut doc.root_mut().children[0] {
            a.children.push(XmlNode::Element(XmlElement {
                name: "b".into(),
                attrs: vec![("k".into(), "1".into()), ("j".into(), "0".into()), ("k".into(), "2".into())],
                children: Vec::new(),
            }));
        }
        let err = doc.save_to(&path).expect_err("子元素的重复属性名必须拒绝");
        assert!(err.contains("<b>") && err.contains("k") && err.contains("重复"), "{err}");

        // 正例：set_attr 既有键原位改值不产重复；不同元素各有 name 不算重复
        let mut doc = fresh();
        if let XmlNode::Element(a) = &mut doc.root_mut().children[0] {
            a.set_attr("name", "9");
            a.children.push(XmlNode::Element(XmlElement {
                name: "b".into(),
                attrs: vec![("name".into(), "1".into())],
                children: Vec::new(),
            }));
        }
        doc.save_to(&path).expect("原位改值与跨元素同名属性必须可写盘");
        let saved = std::fs::read_to_string(&path).unwrap();
        assert_eq!(saved.matches("name=").count(), 2, "{saved}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 渲染层口径不变：`to_xml()` / `encode()` 仍无错返回（预览、GUI 快照、既有逐字节测试都靠它）；
    /// 「非法字符」只在**写盘**这一处拒绝，边界写清楚免得后来人以为渲染层也校验。
    #[test]
    fn rendering_stays_infallible_and_only_saving_refuses() {
        let doc = NetworkDoc::from_text(r#"<root><a name="x&#1;y"/></root>"#).expect("解析");
        assert!(doc.to_xml().contains("x\u{1}y"), "渲染层原样保留（非法字符由写盘守卫拦）");
        assert!(doc.encode().contains("x\u{1}y"));
    }

    #[test]
    fn roundtrip_preserves_unknown_elements_attrs_order_comments_and_text() {
        let doc = NetworkDoc::from_text(SAMPLE).expect("解析样本");
        assert!(!doc.wrapped());
        let route = doc
            .root()
            .find_first("route")
            .expect("找到 route");
        assert_eq!(route.attr("name"), Some("主路 & 辅路"));
        let keys: Vec<&str> = route.attrs.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["roadNo", "name", "laneNum", "length", "geom"]);

        let xml = doc.to_xml();
        let reparsed = NetworkDoc::from_text(&xml).expect("再解析");
        assert_eq!(doc, reparsed);
        let unknown = reparsed.section("unknownSection").expect("未知段保留");
        assert_eq!(unknown.attr("keep"), Some("yes"));
        assert!(matches!(&unknown.children[0], XmlNode::Comment(c) if c.contains("保留的注释")));
        assert!(matches!(&unknown.children[1], XmlNode::Element(e) if e.name == "custom"));
        assert!(unknown.children.iter().any(|n| matches!(n, XmlNode::CData(t) if t == "raw <data> & more")));
    }

    #[test]
    fn base64_input_is_decoded_and_reencoded_as_base64() {
        let plain = NetworkDoc::from_text(SAMPLE).expect("明文");
        let wrapped_text = base64_util::encode(SAMPLE.as_bytes());
        // 容忍换行/空白
        let with_breaks = format!("{}\n{}\n", &wrapped_text[..20], &wrapped_text[20..]);
        let doc = NetworkDoc::from_text(&with_breaks).expect("base64 包装");
        assert!(doc.wrapped());
        assert_eq!(doc.to_xml(), plain.to_xml());
        let encoded = doc.encode();
        assert!(!encoded.contains('<'));
        let decoded = NetworkDoc::from_text(&encoded).expect("再解码");
        assert_eq!(decoded, doc);
    }

    #[test]
    fn attr_and_find_helpers_edit_in_place() {
        let mut doc = NetworkDoc::from_text(SAMPLE).expect("解析");
        let lane = doc.root_mut().find_first_mut("lane").expect("lane");
        lane.set_attr("speed", "40.0");
        lane.set_attr("emergency", "true");
        assert_eq!(lane.attr("speed"), Some("40.0"));
        assert_eq!(lane.attr("emergency"), Some("true"));
        assert_eq!(lane.remove_attr("emergency"), Some("true".to_string()));
        assert_eq!(lane.remove_attr("missing"), None);

        let lanes = doc.section("lanes").expect("lanes");
        assert_eq!(lanes.find_all("lane").len(), 1);
        assert_eq!(doc.root().find_all("route").len(), 1);
        assert_eq!(doc.root().find_first("nope"), None);
    }

    #[test]
    fn malformed_documents_are_rejected() {
        assert!(NetworkDoc::from_text("").is_err());
        assert!(NetworkDoc::from_text("<root><routes></root>").is_err());
        assert!(NetworkDoc::from_text("<root><routes>").is_err());
        assert!(NetworkDoc::from_text("<root/><root/>").is_err());
        assert!(NetworkDoc::from_text("<notroot/>").is_err());
        assert!(NetworkDoc::from_text("%%%not-base64%%%").is_err());
    }

    #[test]
    fn save_to_roundtrips_and_leaves_no_tmp_file() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!("liikesim_network_doc_{}.xml", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let doc = NetworkDoc::from_text(SAMPLE).expect("解析");
        doc.save_to(&path).expect("写回");
        let loaded = NetworkDoc::from_file(&path).expect("读回");
        assert_eq!(loaded, doc);
        let tmp = dir.join(format!("liikesim_network_doc_{}.xml.tmp", std::process::id()));
        assert!(!tmp.exists());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn default_network_if_present_roundtrips_in_both_encodings() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("runs/highM_decoded.xml");
        if !path.is_file() {
            return;
        }
        let doc = NetworkDoc::from_file(&path).expect("读取默认路网文档");
        assert!(doc.section("routes").is_some());
        assert!(doc.section("lanes").is_some());
        let reparsed = NetworkDoc::from_text(&doc.to_xml()).expect("明文再解析");
        assert_eq!(reparsed, doc);
        // 强制按 base64 包装写回再读，确认包装路径也能保真往返。
        let wrapped = base64_util::encode(doc.to_xml().as_bytes());
        let decoded = NetworkDoc::from_text(&wrapped).expect("base64 再解析");
        assert!(decoded.wrapped());
        assert_eq!(decoded.root(), doc.root());
        let route_count = doc.root().find_all("route").len();
        let lane_count = doc.root().find_all("lane").len();
        assert!(route_count > 0 && lane_count > 0);
    }

    #[test]
    fn escapes_special_characters_in_text_and_attrs() {
        let mut root = XmlElement::new("root");
        let mut child = XmlElement::new("item");
        child.set_attr("v", "a\"b<c>&\n");
        child.children.push(XmlNode::Text("x < y & z".to_string()));
        root.children.push(XmlNode::Element(child));
        let doc = NetworkDoc { root, wrapped: false };
        let xml = doc.to_xml();
        let reparsed = NetworkDoc::from_text(&xml).expect("转义后应可解析");
        let item = reparsed.root().find_first("item").expect("item");
        assert_eq!(item.attr("v"), Some("a\"b<c>&\n"));
        let XmlNode::Text(text) = &item.children[0] else {
            panic!("text node");
        };
        assert_eq!(text, "x < y & z");
    }
}