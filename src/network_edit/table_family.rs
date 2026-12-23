//! 声明式表族引擎（ADR-20 阶段 1 试点）：**一个族只声明一次**。
//!
//! 每族的 XML 形态、属性表（名字 + 读口径 + 写回顺序）与读写两向 glue 全部由
//! `declare_table_family!` 的单份声明生成；引擎（本模块的 `read_root_last` / `read_sectioned` /
//! `row_element`）承担遍历、段定位、元素创建与属性写回，族间差异只存在于声明里。
//!
//! 形态在**类型层**分流：`RootLastRow`（`<root>` 直接子元素，多条取最后一条）与
//! `SectionRow`（顶层段内行列表）是两个标记 trait，引擎函数按 trait 取参 ⇒
//! 「Section 族的行用 `read_root_last` 读」这种错配是**编译错误**，不是静默空表。
//!
//! 阶段 1 只迁移**读路径**：`add/update/remove` 的校验语义仍在 `network_edit` 里（阶段 2 才动）。
//! 本模块是 `network_edit` 的私有子模块，不新增任何 `pub` 项。

use crate::network_doc::{NetworkDoc, XmlElement, XmlNode};

use super::{DroneRouteEdit, TrunkLineEdit, optional_f64, required_i32};

/// 一条属性的读口径与写回格式（全仓唯一的描述处）。
///
/// 阶段 1 只迁移读路径：`read_element` / `write_attrs` 由声明直接生成，声明表本身
/// （`TableRow::ATTRS`）此刻只被 schema 钉死测试读取；阶段 2 的写路径与校验会消费它。
/// 因此本族三处声明面对非测试构建显式放行 `dead_code`（不是死代码，是「先立 seam、后接线」）。
///
/// 退役条件：阶段 3 把 `ATTRS` 接进 GUI 行编解码/快照枚举后删除本 attribute，届时 `^warning:` 必须仍为 0。
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AttrKind {
    /// 必填整数：缺失或非整数 ⇒ `Err`（错误串由 `required_i32` 给出，含 `<tag>` 与属性名）。
    RequiredI32,
    /// 可选数值：缺失 ⇒ `0.0`；非数值或非有限（`NaN`/`inf`）⇒ `Err`（`optional_f64`）。
    OptionalF64,
    /// 自由文本：缺失 ⇒ 空串；读入与写回都**原样**（不 trim、不规范化，转义在渲染层）。
    Text,
}

/// 一条属性声明：XML 属性名 + 读口径/写回格式。
///
/// 退役条件：阶段 3 把 `ATTRS` 接进 GUI 行编解码/快照枚举后删除本 attribute，届时 `^warning:` 必须仍为 0。
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct AttrDecl {
    /// XML 属性名（写回时用的字面量，也是读取时的键）。
    pub(super) attr: &'static str,
    /// 读口径与写回格式。
    pub(super) kind: AttrKind,
}

/// 一个表族行的读写契约（由 `declare_table_family!` 从单份声明生成，不在别处手写）。
pub(super) trait TableRow: Sized {
    /// 行元素标签名（`<tag .../>`）。
    const TAG: &'static str;
    /// 属性声明序列：**声明顺序 = 写回顺序**，也是读口径的唯一来源。
    ///
    /// 退役条件：阶段 3 把 `ATTRS` 接进 GUI 行编解码/快照枚举后删除本 attribute，届时 `^warning:` 必须仍为 0。
    #[cfg_attr(not(test), allow(dead_code))]
    const ATTRS: &'static [AttrDecl];

    /// 从行元素读出一行；每个属性的口径由 `ATTRS` 里对应的 `kind` 决定。
    ///
    /// # Errors
    /// 必填整数缺失/非法、可选数值非法或非有限时返回错误串（含 `<tag>` 与属性名）。
    fn read_element(element: &XmlElement) -> Result<Self, String>;

    /// 把本行写回既有元素：只改 `ATTRS` 声明的属性，未知属性与子节点原样保留。
    fn write_attrs(&self, element: &mut XmlElement);
}

/// 形态标记：`<root>` 直接子元素，同名多条时**最后一条**生效，序号 = 同名元素序号（0 基）。
///
/// 与 [`SectionRow`] 互斥，只由 `declare_table_family!` 的 `shape: root_last` 生成。
pub(super) trait RootLastRow: TableRow {}

/// 形态标记：顶层段内行列表（`<root><段><行 .../>…</段></root>`）；段缺失 ⇒ 空表。
///
/// 与 [`RootLastRow`] 互斥，只由 `declare_table_family!` 的 `shape: section("…")` 生成。
pub(super) trait SectionRow: TableRow {
    /// 行所在顶层段名（如 `"droneRoutes"`）。
    const SECTION: &'static str;
}

/// 读 [`RootLastRow`] 族：`<root>` 直接子元素中的同名元素取**最后一条**。
///
/// 返回 `(最后一条的视图, 该条在同名元素里的序号（0 基）)`；无同名元素 ⇒ `(None, 0)`。
///
/// # Errors
/// 任一同名元素读取失败即返回错误（不静默跳过坏行，与迁移前的 `read_trunk_line` 一致）。
pub(super) fn read_root_last<T: RootLastRow>(doc: &NetworkDoc) -> Result<(Option<T>, usize), String> {
    let mut main = None;
    let mut index = 0usize;
    let mut ordinal = 0usize;
    for node in &doc.root().children {
        let XmlNode::Element(element) = node else {
            continue;
        };
        if element.name != T::TAG {
            continue;
        }
        main = Some(T::read_element(element)?);
        index = ordinal;
        ordinal += 1;
    }
    Ok((main, index))
}

/// 读 [`SectionRow`] 族：段内同名行按文档顺序读取；段缺失 ⇒ 空表。
///
/// # Errors
/// 任一行读取失败即返回错误。
pub(super) fn read_sectioned<T: SectionRow>(doc: &NetworkDoc) -> Result<Vec<T>, String> {
    let Some(section) = doc.section(T::SECTION) else {
        return Ok(Vec::new());
    };
    let mut rows = Vec::new();
    for node in &section.children {
        let XmlNode::Element(element) = node else {
            continue;
        };
        if element.name != T::TAG {
            continue;
        }
        rows.push(T::read_element(element)?);
    }
    Ok(rows)
}

/// 为一行新建元素（属性按声明顺序写出，供 `add_*` 追加到文档）。
pub(super) fn row_element<T: TableRow>(row: &T) -> XmlElement {
    let mut element = XmlElement::new(T::TAG);
    row.write_attrs(&mut element);
    element
}

/// 单字段读取表达式：`kind` 决定走哪条既有 helper（口径与迁移前逐字一致）。
///
/// 宏体不写死任何属性名字面量，属性名一律经 `$attr` 传入。
macro_rules! read_field {
    ($element:expr, $attr:literal, RequiredI32) => {
        required_i32($element, $attr)?
    };
    ($element:expr, $attr:literal, OptionalF64) => {
        optional_f64($element, $attr)?.unwrap_or(0.0)
    };
    ($element:expr, $attr:literal, Text) => {
        $element.attr($attr).unwrap_or_default().to_string()
    };
}

/// 单字段写回：`kind` 决定写回格式（整数/数值走 `to_string`，文本原样克隆）。
///
/// 宏体不写死任何属性名字面量，属性名一律经 `$attr` 传入。
macro_rules! write_field {
    ($element:expr, $attr:literal, RequiredI32, $value:expr) => {
        $element.set_attr($attr, $value.to_string())
    };
    ($element:expr, $attr:literal, OptionalF64, $value:expr) => {
        $element.set_attr($attr, $value.to_string())
    };
    ($element:expr, $attr:literal, Text, $value:expr) => {
        $element.set_attr($attr, $value.clone())
    };
}

/// 一个表族只声明一次：生成 `TableRow` 的 `ATTRS` + 读/写两向 glue，并按形态生成标记 impl。
///
/// 语法：`declare_table_family!(行类型 { tag: "标签", shape: root_last | section("段名"), attrs: [字段: "属性" => 口径, …] });`
/// —— 声明顺序即写回顺序，字段名与属性名的对应只在这里出现一次；
/// `shape` 决定生成 `impl RootLastRow`（无 `SECTION`）还是 `impl SectionRow`（带 `SECTION`）。
macro_rules! declare_table_family {
    (
        $row:ty {
            tag: $tag:literal,
            shape: root_last,
            attrs: [ $( $field:ident : $attr:literal => $kind:ident ),* $(,)? ]
        }
    ) => {
        declare_table_family!(@row $row {
            tag: $tag,
            attrs: [ $( $field : $attr => $kind ),* ]
        });
        impl RootLastRow for $row {}
    };
    (
        $row:ty {
            tag: $tag:literal,
            shape: section($section:literal),
            attrs: [ $( $field:ident : $attr:literal => $kind:ident ),* $(,)? ]
        }
    ) => {
        declare_table_family!(@row $row {
            tag: $tag,
            attrs: [ $( $field : $attr => $kind ),* ]
        });
        impl SectionRow for $row {
            const SECTION: &'static str = $section;
        }
    };
    // 内部臂：只展开 `TableRow`（形态 impl 由上面的公开臂按 `shape` 追加）。
    (
        @row $row:ty {
            tag: $tag:literal,
            attrs: [ $( $field:ident : $attr:literal => $kind:ident ),* $(,)? ]
        }
    ) => {
        impl TableRow for $row {
            const TAG: &'static str = $tag;
            const ATTRS: &'static [AttrDecl] = &[
                $( AttrDecl { attr: $attr, kind: AttrKind::$kind }, )*
            ];

            fn read_element(element: &XmlElement) -> Result<Self, String> {
                Ok(Self {
                    $( $field: read_field!(element, $attr, $kind), )*
                })
            }

            fn write_attrs(&self, element: &mut XmlElement) {
                $( write_field!(element, $attr, $kind, self.$field); )*
            }
        }
    };
}

// ---- 阶段 1 试点两族：读路径的单份声明 ----

declare_table_family! {
    TrunkLineEdit {
        tag: "trunkLine",
        shape: root_last,
        attrs: [
            trunk_no: "trunkNo" => RequiredI32,
            trunk_name: "trunkName" => Text,
            max_edge_clo: "maxEdgeClo" => RequiredI32,
            min_edge_clo: "minEdgeClo" => RequiredI32,
            max_edge_id: "maxEdgeId" => RequiredI32,
            min_edge_id: "minEdgeId" => RequiredI32,
        ]
    }
}

declare_table_family! {
    DroneRouteEdit {
        tag: "droneRoute",
        shape: section("droneRoutes"),
        attrs: [
            start_time: "startTime" => RequiredI32,
            end_time: "endTime" => RequiredI32,
            dno: "dno" => RequiredI32,
            d_name: "dName" => Text,
            start: "start" => Text,
            end: "end" => Text,
            speed: "speed" => OptionalF64,
            height: "height" => OptionalF64,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 合成族（`RootLast` 形态）：三属性覆盖三种 `AttrKind`。
    #[derive(Debug, Clone, PartialEq)]
    struct ProbeRow {
        id: i32,
        label: String,
        ratio: f64,
    }

    declare_table_family! {
        ProbeRow {
            tag: "probeRow",
            shape: root_last,
            attrs: [
                id: "id" => RequiredI32,
                label: "label" => Text,
                ratio: "ratio" => OptionalF64,
            ]
        }
    }

    /// 合成族（`Section` 形态）。
    #[derive(Debug, Clone, PartialEq)]
    struct ProbeLine {
        no: i32,
    }

    declare_table_family! {
        ProbeLine {
            tag: "probeLine",
            shape: section("probeLines"),
            attrs: [
                no: "no" => RequiredI32,
            ]
        }
    }

    /// ① 必填 i32 缺失/非整数 ⇒ `Err`，串里点名 `<tag>` 与属性名。
    #[test]
    fn required_i32_missing_or_bad_is_reported_with_tag_and_attr() {
        let doc = NetworkDoc::from_text(r#"<root><probeRow label="a" ratio="1.5"/></root>"#)
            .expect("解析");
        let err = read_root_last::<ProbeRow>(&doc).expect_err("缺 id 应报错");
        assert!(err.contains("<probeRow>"), "错误串应点名标签: {err}");
        assert!(err.contains("id"), "错误串应点名属性: {err}");
        let doc = NetworkDoc::from_text(r#"<root><probeRow id="x" label="a"/></root>"#)
            .expect("解析");
        let err = read_root_last::<ProbeRow>(&doc).expect_err("非整数 id 应报错");
        assert!(err.contains("<probeRow>"), "错误串应点名标签: {err}");
        assert!(err.contains("id"), "错误串应点名属性: {err}");
    }

    /// ② 可选 f64 缺失 ⇒ `0.0`。
    #[test]
    fn optional_f64_missing_defaults_to_zero() {
        let doc =
            NetworkDoc::from_text(r#"<root><probeRow id="7" label="x"/></root>"#).expect("解析");
        let (row, index) = read_root_last::<ProbeRow>(&doc).expect("可读");
        let row = row.expect("有一条");
        assert_eq!((row.ratio, index), (0.0, 0));
    }

    /// ③ 可选 f64 非有限（`NaN`/`inf`/`-inf`）⇒ `Err`（不静默读成数值）。
    #[test]
    fn optional_f64_non_finite_is_rejected() {
        for bad in ["NaN", "inf", "-inf"] {
            let text = format!(r#"<root><probeRow id="1" ratio="{bad}"/></root>"#);
            let doc = NetworkDoc::from_text(&text).expect("解析");
            let err = read_root_last::<ProbeRow>(&doc).expect_err("非有限数值应拒绝");
            assert!(err.contains("ratio"), "错误串应点名属性: {err}");
        }
    }

    /// ④ 文本缺失 ⇒ 空串。
    #[test]
    fn text_missing_defaults_to_empty_string() {
        let doc = NetworkDoc::from_text(r#"<root><probeRow id="1"/></root>"#).expect("解析");
        let (row, _) = read_root_last::<ProbeRow>(&doc).expect("可读");
        assert_eq!(row.expect("有一条").label, "");
    }

    /// ⑤ 新建元素：写回顺序 = 声明顺序。
    #[test]
    fn row_element_writes_attrs_in_declaration_order() {
        let element = row_element(&ProbeRow {
            id: 3,
            label: "L".into(),
            ratio: 2.5,
        });
        assert_eq!(element.name, "probeRow");
        assert_eq!(
            element.attrs,
            [
                ("id".to_string(), "3".to_string()),
                ("label".to_string(), "L".to_string()),
                ("ratio".to_string(), "2.5".to_string()),
            ]
        );
    }

    /// ⑥ 对既有元素原位改值：不改变文档内属性顺序，未知属性与子节点保留。
    #[test]
    fn write_attrs_updates_in_place_and_keeps_document_order() {
        let mut doc = NetworkDoc::from_text(
            r#"<root><probeRow ratio="9" keep="x" id="1" label="old"><z a="1"/></probeRow></root>"#,
        )
        .expect("解析");
        let row = ProbeRow {
            id: 5,
            label: "new".into(),
            ratio: 1.25,
        };
        let element = doc
            .root_mut()
            .children
            .iter_mut()
            .find_map(|node| match node {
                XmlNode::Element(element) if element.name == "probeRow" => Some(element),
                _ => None,
            })
            .expect("找到行元素");
        row.write_attrs(element);
        assert_eq!(
            doc.to_xml(),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <probeRow ratio="1.25" keep="x" id="5" label="new">
    <z a="1"/>
  </probeRow>
</root>
"#
        );
    }

    /// ⑧ `Text` 口径**不 trim**：读入保留首尾空格，写回也原样（不规范化）。
    ///
    /// 守护点：`read_field!` 的 `Text` 臂一旦顺手 `.trim()`，读入即丢空格、回写永久改写磁盘字节。
    #[test]
    fn text_kind_preserves_surrounding_whitespace_on_read_and_write() {
        let mut doc = NetworkDoc::from_text(r#"<root><probeRow id="1" label="  AB  "/></root>"#)
            .expect("解析");
        let (row, _) = read_root_last::<ProbeRow>(&doc).expect("可读");
        let row = row.expect("有一条");
        assert_eq!(row.label, "  AB  ", "读入不得 trim 首尾空格");
        let element = doc
            .root_mut()
            .children
            .iter_mut()
            .find_map(|node| match node {
                XmlNode::Element(element) if element.name == "probeRow" => Some(element),
                _ => None,
            })
            .expect("找到行元素");
        row.write_attrs(element);
        assert_eq!(
            doc.to_xml(),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<root>
  <probeRow id="1" label="  AB  " ratio="0"/>
</root>
"#,
            "写回不得 trim / 规范化文本属性（`ratio` 缺失读成 0.0 后按声明顺序追加）"
        );
    }

    /// ⑦ `RootLast` 取最后一条并给出序号；`Section` 段缺失 ⇒ 空表、段内只取同名行。
    ///
    /// 形态错配不再是「不 panic 的约定」，而是编译错误：`read_root_last` 只收 `RootLastRow`、
    /// `read_sectioned` 只收 `SectionRow`（见 `network_edit::tests::table_family_declarations_pin_attr_schema`
    /// 的编译期见证）。
    #[test]
    fn root_last_takes_last_row_and_section_missing_is_empty() {
        let doc =
            NetworkDoc::from_text(r#"<root><probeRow id="1"/><probeRow id="2"/><probeRow id="3"/></root>"#)
                .expect("解析");
        let (row, index) = read_root_last::<ProbeRow>(&doc).expect("可读");
        assert_eq!((row.expect("有一条").id, index), (3, 2));
        let doc = NetworkDoc::from_text("<root><routes/></root>").expect("解析");
        assert!(read_sectioned::<ProbeLine>(&doc).expect("可读").is_empty());
        let doc = NetworkDoc::from_text(
            r#"<root><probeLines><probeLine no="1"/><other/><probeLine no="2"/></probeLines></root>"#,
        )
        .expect("解析");
        let nos: Vec<i32> = read_sectioned::<ProbeLine>(&doc)
            .expect("可读")
            .iter()
            .map(|line| line.no)
            .collect();
        assert_eq!(nos, [1, 2]);
    }
}
