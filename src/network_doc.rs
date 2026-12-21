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

use std::path::Path;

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
        let trimmed = text.trim_start_matches('\u{feff}').trim();
        if trimmed.is_empty() {
            return Err("路网 XML 为空".to_string());
        }
        let (xml, wrapped) = if trimmed.starts_with('<') {
            (trimmed.to_string(), false)
        } else {
            let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
            let bytes = base64_util::decode(&compact)
                .map_err(|err| format!("路网 base64 解码失败: {err}"))?;
            let xml = String::from_utf8(bytes)
                .map_err(|err| format!("路网 base64 解码后不是 UTF-8: {err}"))?;
            (xml, true)
        };
        let root = parse_document(&xml)?;
        if root.name != "root" {
            return Err(format!("路网 XML 根元素必须是 <root>，实际为 <{}>", root.name));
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

    /// 原子写回文件：先写同目录临时文件，再重命名替换目标；失败清理临时文件。
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if path.is_dir() {
            return Err(format!("写回目标不是文件: {path:?}"));
        }
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
        let file_name = path
            .file_name()
            .ok_or_else(|| format!("写回目标缺少文件名: {path:?}"))?;
        let mut tmp_name = file_name.to_os_string();
        tmp_name.push(".tmp");
        let tmp_path = match parent {
            Some(dir) => dir.join(tmp_name),
            None => Path::new(&tmp_name).to_path_buf(),
        };
        let encoded = self.encode();
        if let Err(err) = std::fs::write(&tmp_path, encoded.as_bytes()) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!("写入临时路网文件失败 {tmp_path:?}: {err}"));
        }
        if let Err(err) = std::fs::rename(&tmp_path, path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!("替换路网文件失败 {path:?}: {err}"));
        }
        Ok(())
    }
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