//! 声明式表族引擎（ADR-20）：每族的 XML 属性与 DTO 字段只声明一次。
//!
//! 每族的 XML 形态、属性表（名字 + 读口径 + 写回顺序）与读写两向 glue 全部由
//! `declare_table_family!` 的单份声明生成；引擎（本模块的 `read_root_last` / `read_sectioned` /
//! `row_element`）承担遍历、段定位、元素创建与属性写回，族声明绑定模型字段与语义校验器。
//!
//! `RootLastRow` 取根级末行，`SectionRow` 读取段内列表，`LastValidRow` 取段内末条有效行。
//! 形态约束读取结果类型，各表写入时独占借用文档与视图，统一提交。

use crate::network_doc::{NetworkDoc, XmlElement, XmlNode};

use super::{
    CarRouteEdit, NmvInputEdit, PedAreaEdit, PedInputEdit, RsuEdit, StaticCarRouteEdit,
    ZebraCrossingEdit, CarInputEdit, CapturePointEdit, SignalTimingEdit, optional_i32,
    remove_section_child, validate_signal_timing_fields, DroneRouteEdit, ExpectedSpeedEdit,
    LaneEdit, NetworkEditModel, QueueCounterEdit, RouteEdit, TrunkLineEdit,
    ensure_nested_section, ensure_section, nested_section, nested_section_mut, optional_f64,
    remove_nested_child_preserving_unknown, remove_section_child_preserving_unknown,
    GreenbeltEdit, TransectEdit, format_geom, parse_geom_points, required_i32,
    validate_geom_points_labeled, validate_xml_text,
};

/// 一条属性的读口径与写回格式（全仓唯一的描述处）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AttrKind {
    /// 必填整数：缺失或非整数 ⇒ `Err`（错误串由 `required_i32` 给出，含 `<tag>` 与属性名）。
    RequiredI32,
    /// 缺失读作 0，存在但不是合法 i32 时保留解析错误。
    OptionalI32,
    /// 容错整数，缺失或解析失败分别回落到 1 或 0。
    I32OrOne,
    I32OrZero,
    /// 容错浮点数，解析失败回落到 0。
    F64OrZero,
    /// location 中前两个可解析的数，不足两个时跳过该行。
    LocationXY,
    /// 缺失启用，显式值忽略大小写匹配 true。
    BoolOrTrue,
    /// 缺失关闭：只有显式值忽略大小写等于 `"true"` 才是 true（`allCarType` 口径）。
    BoolOrFalse,
    /// 可选数值：缺失 ⇒ `0.0`；非数值或非有限（`NaN`/`inf`）⇒ `Err`（`optional_f64`）。
    OptionalF64,
    /// 点列缺失读为空，写回时规范化为带 z 坐标的折线。
    Geom,
    /// 自由文本：缺失 ⇒ 空串；读入与写回都**原样**（不 trim、不规范化，转义在渲染层）。
    Text,
    /// 可选自由文本：读入原样；写回时 trim，trim 后为空则**移除属性**、否则写 trim 后的值
    /// （斑马线四个可选灯色/区域属性，`apply_zebra_crossing_attrs` 原有口径）。
    TrimmedText,
}

/// 一条属性声明：XML 属性名、DTO 字段及读写口径。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct AttrDecl {
    /// 同一个 XML 属性可以解到多个 DTO 字段。
    fields: &'static [&'static str],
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
    const ATTRS: &'static [AttrDecl];

    /// 普通行返回 Result 并传播坏属性错误，容错主行返回 Option 表示是否参与接任。
    type Parsed;

    /// 按声明解码单个同名元素。
    fn read_element(element: &XmlElement) -> Self::Parsed;

    /// 把本行写回既有元素：只改 `ATTRS` 声明的属性，未知属性与子节点原样保留。
    fn write_attrs(&self, element: &mut XmlElement);
}

impl<T: TableRow> super::EditXmlField for T {
    fn xml_attribute(field: &str) -> Option<&'static str> {
        Self::ATTRS
            .iter()
            .find(|decl| decl.fields.contains(&field))
            .map(|decl| decl.attr)
    }
}

/// 形态标记：`<root>` 直接子元素，同名多条时**最后一条**生效，序号 = 同名元素序号（0 基）。
///
/// 与 [`SectionRow`] 互斥，只由 `declare_table_family!` 的 `shape: root_last` 生成。
pub(super) trait RootLastRow: TableRow<Parsed = Result<Self, String>> {}

/// 段内主行独立于普通列表。坏行仍占同名序号，不参与主行选择。
pub(super) trait LastValidRow: TableRow<Parsed = Option<Self>> {
    const SECTION: &'static str;
    const ABSENT: &'static str;
    const DUPLICATE: &'static str;
}

/// 仅兼容旧表的末行清理规则。新表默认保留未知兄弟节点。
pub(super) enum SectionCleanup {
    Empty,
    LastRow,
}

/// 形态标记：段内行列表（顶层 `<root><段><行 .../>…</段></root>`，或嵌套
/// `<root><外层><段><行 .../>…</段></外层></root>`）；段缺失 ⇒ 空表。
///
/// 与 [`RootLastRow`] 互斥，只由 `declare_table_family!` 的 `shape: section("…")`
/// （顶层）或 `shape: section("…") under "外层"`（嵌套）生成。
pub(super) trait SectionRow: TableRow<Parsed = Result<Self, String>> {
    /// 行所在段名（顶层段名，或 `OUTER` 下的嵌套子段名，如 `"droneRoutes"` / `"pedAreas"`）。
    const SECTION: &'static str;
    /// 嵌套子段的外层段名（`<root><pedInfos><pedAreas>` ⇒ `Some("pedInfos")`）；顶层段为 `None`。
    const OUTER: Option<&'static str> = None;
    /// 何时连同段一起删除（仅顶层段；嵌套族的逐层清理规则固定为保留未知子节点）。
    const CLEANUP: SectionCleanup = SectionCleanup::Empty;
    /// 删除前检查（如被其他表引用的行不可删）：`(待删行, 本表所有行, 模型上下文)`。
    ///
    /// `SectionTable::remove` 在索引检查之后、改文档之前调用；返回 `Err` 时文档、视图、dirty 均不变。
    const REMOVE_GUARD: Option<fn(&Self, &[Self], &ValidateCtx<'_>) -> Result<(), String>> = None;
    /// 行视图的中文标签（如 `"车辆路径"`），供子行表拼父索引越界错误串；由宏的 `write:` 子句给出。
    const LABEL: &'static str = "";
}

/// 形态标记：作为父段内每个父行元素的直接子元素（`<段><父行><子行/></父行></段>`）。
///
/// 与 [`SectionRow`] 的「行在有序段内」不同：本族没有自己的顶层段，行列表与父行平行
/// （`Vec<Vec<T>>`），文档位置由「父同名序号 + 父元素内子同名序号」两级定位。
/// 只由 `declare_table_family!` 的 `shape: child_of(父族, 父字段)` 生成。
pub(super) trait ChildSectionRow: TableRow<Parsed = Result<Self, String>> {
    /// 父行类型（父段内的段级行）。
    type Parent: SectionRow;
    /// 子索引越界的错误前缀（如 `"静态车辆路径"`，格式 `…索引越界: 父 N 下第 M 条`）。
    const LABEL: &'static str;
    /// 按父行解码单个子元素（缺省回落父字段的族在这里覆写；默认等同于 `read_element`）。
    fn read_under(parent: &Self::Parent, element: &XmlElement) -> Result<Self, String>;
}

/// 校验器可读的模型上下文：本表之外的引用目标（路段 / 车道 / 行人区 / 行人输入）。
///
/// **按族声明所需上下文**（TD-255）：宏的 `ctx: […]` 子句决定填充哪些切片，未列出的留给
/// [`ValidateCtx::EMPTY`]（空切片）。切片与 `doc`/`rows`/`dirty` 是互斥字段，宏生成的 accessor
/// 在同一次字段拆分借用里一并借出；本族自己的切片不会出现在 `ctx` 里（同字段不能同时可变 + 共享借用，
/// 本族行数据经校验器的 `rows` 参数传入）。
#[derive(Clone, Copy)]
pub(super) struct ValidateCtx<'a> {
    /// 模型的路段视图（外键 `roadNo` 的合法集合）。
    pub(super) routes: &'a [RouteEdit],
    /// 模型的车道视图（外键 `roadNo` + `laneNo` 的合法集合）。
    pub(super) lanes: &'a [LaneEdit],
    /// 模型的行人区视图（`pedInput.areaId` / `zebraCrossing.area1Id/area2Id/connectedAreas` 的合法集合）。
    pub(super) ped_areas: &'a [PedAreaEdit],
    /// 模型的行人输入视图（`remove_ped_area` 的引用检查读取它）。
    pub(super) ped_inputs: &'a [PedInputEdit],
}

impl<'a> ValidateCtx<'a> {
    /// 空上下文：未在族声明 `ctx: […]` 里列出的切片一律为空。
    pub(super) const EMPTY: Self = Self {
        routes: &[],
        lanes: &[],
        ped_areas: &[],
        ped_inputs: &[],
    };
}

/// 段引用：顶层走 `doc.section`，声明了 `under` 的嵌套族走 `<outer>/<inner>`。
fn section_for<T: SectionRow>(doc: &NetworkDoc) -> Option<&XmlElement> {
    match T::OUTER {
        Some(outer) => nested_section(doc, outer, T::SECTION),
        None => doc.section(T::SECTION),
    }
}

fn section_mut_for<T: SectionRow>(doc: &mut NetworkDoc) -> Option<&mut XmlElement> {
    match T::OUTER {
        Some(outer) => nested_section_mut(doc, outer, T::SECTION),
        None => doc.section_mut(T::SECTION),
    }
}

fn ensure_section_for<T: SectionRow>(doc: &mut NetworkDoc) -> Result<&mut XmlElement, String> {
    match T::OUTER {
        Some(outer) => ensure_nested_section(doc, outer, T::SECTION),
        None => ensure_section(doc, T::SECTION),
    }
}

/// 删除段内第 `index` 条同名行：
/// - 顶层族按 `CLEANUP` 选择 `Empty`（保留未知子节点）或 `LastRow`（旧表规则）；
/// - 嵌套族逐层清理：删空内段移除内段，再删空外层移除外层；任一层还有未知子节点就保留
///   （与迁移前的 `remove_nested_child_preserving_unknown` 逐字一致）。
fn remove_section_child_for<T: SectionRow>(doc: &mut NetworkDoc, index: usize) -> bool {
    match (T::OUTER, T::CLEANUP) {
        (Some(outer), _) => {
            remove_nested_child_preserving_unknown(doc, outer, T::SECTION, T::TAG, index)
        }
        (None, SectionCleanup::Empty) => {
            remove_section_child_preserving_unknown(doc, T::SECTION, T::TAG, index)
        }
        (None, SectionCleanup::LastRow) => remove_section_child(doc, T::SECTION, T::TAG, index),
    }
}

/// 删除前检查：本族声明了 `remove_guard` 时先跑它，`Err` 直接返回（不动文档/视图/dirty）。
fn run_remove_guard<T: SectionRow>(rows: &[T], index: usize, ctx: &ValidateCtx<'_>) -> Result<(), String> {
    match T::REMOVE_GUARD {
        Some(guard) => guard(&rows[index], rows, ctx),
        None => Ok(()),
    }
}

/// 同名直接子元素的唯一遍历口径。序号用于行视图，物理位置用于修改与删除。
fn matching_children<'a>(
    parent: &'a XmlElement,
    tag: &'a str,
) -> impl Iterator<Item = (usize, &'a XmlElement)> {
    parent.children.iter().enumerate().filter_map(move |(pos, node)| {
        match node {
            XmlNode::Element(element) if element.name == tag => Some((pos, element)),
            _ => None,
        }
    })
}

/// 取同名子元素序号对应的物理位置，忽略文本、注释和其他标签。
pub(super) fn nth_child_element_position(parent: &XmlElement, tag: &str, index: usize) -> Option<usize> {
    matching_children(parent, tag).nth(index).map(|(pos, _)| pos)
}

/// 按同名子元素序号定位可变元素，定位期间不修改文档。
pub(super) fn nth_child_element_mut<'a>(
    parent: &'a mut XmlElement,
    tag: &str,
    index: usize,
) -> Option<&'a mut XmlElement> {
    let pos = nth_child_element_position(parent, tag, index)?;
    match &mut parent.children[pos] {
        XmlNode::Element(element) => Some(element),
        _ => unreachable!("matching_children 只返回元素位置"),
    }
}

/// 删除指定同名子元素，保留父元素与其他节点。
pub(super) fn remove_child_element(parent: &mut XmlElement, tag: &str, index: usize) -> bool {
    if let Some(pos) = nth_child_element_position(parent, tag, index) {
        parent.children.remove(pos);
        true
    } else {
        false
    }
}

fn missing<T: TableRow>(index: usize) -> String {
    format!("文档中找不到第 {index} 条 {}", T::TAG)
}

/// 根级末行与文档的单次可变借用。声明负责绑定模型字段和校验器。
pub(super) struct RootTable<'a, T> {
    doc: &'a mut NetworkDoc,
    current: &'a mut Option<T>,
    index: &'a mut usize,
    dirty: &'a mut bool,
    ctx: ValidateCtx<'a>,
    validate: fn(&T, &ValidateCtx<'_>) -> Result<(), String>,
}

impl<T: RootLastRow> RootTable<'_, T> {
    fn current_index(&self) -> Result<usize, String> {
        self.current.as_ref().map(|_| *self.index)
            .ok_or_else(|| format!("当前路网没有 {}", T::TAG))
    }

    /// 拒绝重复主行，校验通过才追加。
    pub(super) fn add(self, row: T) -> Result<(), String> {
        if self.current.is_some() {
            return Err(format!("已存在 {}；请修改或先删除", T::TAG));
        }
        (self.validate)(&row, &self.ctx)?;
        *self.index = matching_children(self.doc.root(), T::TAG).count();
        self.doc.root_mut().children.push(XmlNode::Element(row_element(&row)));
        *self.current = Some(row);
        *self.dirty = true;
        Ok(())
    }

    /// 只更新主行的已知属性。
    pub(super) fn update(self, row: T) -> Result<(), String> {
        let index = self.current_index()?;
        (self.validate)(&row, &self.ctx)?;
        let element = nth_child_element_mut(self.doc.root_mut(), T::TAG, index)
            .ok_or_else(|| missing::<T>(index))?;
        row.write_attrs(element);
        *self.current = Some(row);
        *self.dirty = true;
        Ok(())
    }

    /// TD-240：副本重读成功后才提交，前一行可接任。
    pub(super) fn remove(self) -> Result<(), String> {
        let index = self.current_index()?;
        let pos = nth_child_element_position(self.doc.root(), T::TAG, index)
            .ok_or_else(|| missing::<T>(index))?;
        let mut candidate = self.doc.clone();
        candidate.root_mut().children.remove(pos);
        let (main, ordinal) = read_root_last::<T>(&candidate)?;
        *self.doc = candidate;
        *self.current = main;
        *self.index = ordinal;
        *self.dirty = true;
        Ok(())
    }
}

/// TD-256：先按同名直接子元素编号，再筛有效行。物理位置不能传给按同名序号定位的写路径。
pub(super) fn read_last_valid<T: LastValidRow>(doc: &NetworkDoc) -> (Option<T>, usize) {
    let Some(section) = doc.section(T::SECTION) else {
        return (None, 0);
    };
    let mut main = (None, 0);
    for (ordinal, (_, element)) in matching_children(section, T::TAG).enumerate() {
        if let Some(row) = T::read_element(element) {
            main = (Some(row), ordinal);
        }
    }
    main
}

/// 段内主行。删除后的接任只筛选候选行，不会出现根级末行的重读错误。
pub(super) struct LastValidTable<'a, T> {
    doc: &'a mut NetworkDoc,
    current: &'a mut Option<T>,
    index: &'a mut usize,
    dirty: &'a mut bool,
    ctx: ValidateCtx<'a>,
    validate: fn(&T, &ValidateCtx<'_>) -> Result<(), String>,
}

impl<T: LastValidRow> LastValidTable<'_, T> {
    fn current_index(&self) -> Result<usize, String> {
        self.current.as_ref().map(|_| *self.index).ok_or_else(|| T::ABSENT.into())
    }

    /// 仅在没有有效主行时追加，已有的无效同名行也计入序号。
    pub(super) fn add(self, row: T) -> Result<(), String> {
        if self.current.is_some() {
            return Err(T::DUPLICATE.into());
        }
        (self.validate)(&row, &self.ctx)?;
        let section = ensure_section(self.doc, T::SECTION)?;
        *self.index = matching_children(section, T::TAG).count();
        section.children.push(XmlNode::Element(row_element(&row)));
        *self.current = Some(row);
        *self.dirty = true;
        Ok(())
    }

    /// 更新当前主行，保留未知属性和子节点。
    pub(super) fn update(self, row: T) -> Result<(), String> {
        let index = self.current_index()?;
        (self.validate)(&row, &self.ctx)?;
        let element = self.doc.section_mut(T::SECTION)
            .and_then(|section| nth_child_element_mut(section, T::TAG, index))
            .ok_or_else(|| missing::<T>(index))?;
        row.write_attrs(element);
        *self.current = Some(row);
        *self.dirty = true;
        Ok(())
    }

    /// 仅移除主行，保留含未知节点的段，并重新选择接任者。
    pub(super) fn remove(self) -> Result<(), String> {
        let index = self.current_index()?;
        if !remove_section_child_preserving_unknown(self.doc, T::SECTION, T::TAG, index) {
            return Err(missing::<T>(index));
        }
        (*self.current, *self.index) = read_last_valid::<T>(self.doc);
        *self.dirty = true;
        Ok(())
    }
}

/// 段内行列表。校验器收到整个表、待替换序号（新增时为空）与模型上下文。
pub(super) struct SectionTable<'a, T> {
    doc: &'a mut NetworkDoc,
    rows: &'a mut Vec<T>,
    dirty: &'a mut bool,
    label: &'static str,
    ctx: ValidateCtx<'a>,
    validate: fn(&T, &[T], Option<usize>, &ValidateCtx<'_>) -> Result<(), String>,
}

impl<T: SectionRow> SectionTable<'_, T> {
    fn check_index(&self, index: usize) -> Result<(), String> {
        if index >= self.rows.len() {
            return Err(format!("{}索引越界: {index}", self.label));
        }
        Ok(())
    }

    /// 校验通过后才创建缺失段。
    pub(super) fn add(self, row: T) -> Result<(), String> {
        (self.validate)(&row, self.rows, None, &self.ctx)?;
        let section = ensure_section_for::<T>(self.doc)?;
        section.children.push(XmlNode::Element(row_element(&row)));
        self.rows.push(row);
        *self.dirty = true;
        Ok(())
    }

    /// 先校验与定位，再同步写入 XML 和行视图。
    pub(super) fn update(self, index: usize, row: T) -> Result<(), String> {
        self.check_index(index)?;
        (self.validate)(&row, self.rows, Some(index), &self.ctx)?;
        let element = section_mut_for::<T>(self.doc)
            .and_then(|section| nth_child_element_mut(section, T::TAG, index))
            .ok_or_else(|| missing::<T>(index))?;
        row.write_attrs(element);
        self.rows[index] = row;
        *self.dirty = true;
        Ok(())
    }

    /// 索引检查 → 族声明的删除前检查（引用保护等）→ 按声明形态删除（含嵌套逐层清理）。
    ///
    /// 任一步失败都返回 `Err` 且不改文档、不改视图、不置脏。
    pub(super) fn remove(self, index: usize) -> Result<(), String> {
        self.check_index(index)?;
        run_remove_guard::<T>(self.rows, index, &self.ctx)?;
        if !remove_section_child_for::<T>(self.doc, index) {
            return Err(missing::<T>(index));
        }
        self.rows.remove(index);
        *self.dirty = true;
        Ok(())
    }
}

/// 定位第 `parent_index` 条父元素（父段内同名序号）；缺失时给出父行错误串。
fn child_parent_element_mut<'a, P: SectionRow>(
    doc: &'a mut NetworkDoc,
    parent_index: usize,
) -> Result<&'a mut XmlElement, String> {
    section_mut_for::<P>(doc)
        .and_then(|section| nth_child_element_mut(section, P::TAG, parent_index))
        .ok_or_else(|| missing::<P>(parent_index))
}

/// 父行下的子行列表：文档位置由父同名序号 + 父元素内子同名序号两级定位。
///
/// 校验器收到 `(待校验行, 父行列表, 父索引, 同父兄弟切片, 待替换子序号, 上下文)`；
/// 子行视图 `Vec<Vec<T>>` 与父行视图平行，借用与文档、父行视图、dirty 互斥。
pub(super) struct ChildSectionTable<'a, T: ChildSectionRow> {
    doc: &'a mut NetworkDoc,
    parents: &'a [T::Parent],
    rows: &'a mut Vec<Vec<T>>,
    parent_index: usize,
    dirty: &'a mut bool,
    ctx: ValidateCtx<'a>,
    validate: fn(&T, &[T::Parent], usize, &[T], Option<usize>, &ValidateCtx<'_>) -> Result<(), String>,
}

impl<T: ChildSectionRow> ChildSectionTable<'_, T> {
    fn check_parent_index(&self) -> Result<(), String> {
        if self.parent_index >= self.parents.len() {
            return Err(format!(
                "{}索引越界: {}",
                <T::Parent as SectionRow>::LABEL,
                self.parent_index
            ));
        }
        Ok(())
    }

    fn check_child_index(&self, index: usize) -> Result<(), String> {
        let len = self
            .rows
            .get(self.parent_index)
            .map_or(0, Vec::len);
        if index >= len {
            return Err(format!(
                "{}索引越界: 父 {} 下第 {index} 条",
                T::LABEL, self.parent_index
            ));
        }
        Ok(())
    }

    /// 父索引检查 → 校验 → 定位父元素并追加子元素 → 视图追加 → 标脏。
    pub(super) fn add(self, row: T) -> Result<(), String> {
        self.check_parent_index()?;
        let siblings = self.rows.get(self.parent_index).map_or(&[][..], Vec::as_slice);
        (self.validate)(
            &row,
            self.parents,
            self.parent_index,
            siblings,
            None,
            &self.ctx,
        )?;
        let parent = child_parent_element_mut::<T::Parent>(&mut *self.doc, self.parent_index)?;
        parent.children.push(XmlNode::Element(row_element(&row)));
        self.rows[self.parent_index].push(row);
        *self.dirty = true;
        Ok(())
    }

    /// 父/子索引检查 → 校验 → 两级定位 → 写回 → 视图替换 → 标脏。
    pub(super) fn update(self, index: usize, row: T) -> Result<(), String> {
        self.check_parent_index()?;
        self.check_child_index(index)?;
        let siblings = self.rows.get(self.parent_index).map_or(&[][..], Vec::as_slice);
        (self.validate)(
            &row,
            self.parents,
            self.parent_index,
            siblings,
            Some(index),
            &self.ctx,
        )?;
        {
            let parent = child_parent_element_mut::<T::Parent>(&mut *self.doc, self.parent_index)?;
            let element = nth_child_element_mut(parent, T::TAG, index)
                .ok_or_else(|| missing::<T>(index))?;
            row.write_attrs(element);
        }
        self.rows[self.parent_index][index] = row;
        *self.dirty = true;
        Ok(())
    }

    /// 父/子索引检查 → 两级定位 → 删除子元素 → 视图移除 → 标脏（不跑校验）。
    pub(super) fn remove(self, index: usize) -> Result<(), String> {
        self.check_parent_index()?;
        self.check_child_index(index)?;
        {
            let parent = child_parent_element_mut::<T::Parent>(&mut *self.doc, self.parent_index)?;
            if !remove_child_element(parent, T::TAG, index) {
                return Err(missing::<T>(index));
            }
        }
        self.rows[self.parent_index].remove(index);
        *self.dirty = true;
        Ok(())
    }
}

fn validate_trunk_line(trunk: &TrunkLineEdit, _ctx: &ValidateCtx<'_>) -> Result<(), String> {
    if trunk.trunk_no == 0 {
        return Err("干线 trunkNo 不能为 0".into());
    }
    validate_xml_text(&trunk.trunk_name, "干线名称")
}

/// TD-239 只适用于航线。新增检查所有字段，更新只检查变化项及其关联约束。
/// 旧行可能同时有多处错误，修好其中一处时不能让其余旧错误阻止提交。
fn validate_drone_route(
    route: &DroneRouteEdit,
    rows: &[DroneRouteEdit],
    index: Option<usize>,
    _ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    let previous = index.map(|i| &rows[i]);
    let start_changed = previous.is_none_or(|old| route.start_time != old.start_time);
    let end_changed = previous.is_none_or(|old| route.end_time != old.end_time);
    if start_changed && route.start_time < 0 {
        return Err(format!(
            "无人机航线 startTime 不能为负: {}",
            route.start_time
        ));
    }
    if (start_changed || end_changed) && route.end_time < route.start_time {
        return Err(format!(
            "无人机航线 endTime 不能早于 startTime: {} < {}",
            route.end_time, route.start_time
        ));
    }
    if previous.is_none_or(|old| route.dno != old.dno) {
        if route.dno <= 0 {
            return Err(format!("无人机航线 dno 必须为正整数: {}", route.dno));
        }
        if rows
            .iter()
            .enumerate()
            .any(|(i, other)| Some(i) != index && other.dno == route.dno)
        {
            return Err(format!("无人机航线编号 dno 重复: {}", route.dno));
        }
    }
    if previous.is_none_or(|old| route.speed != old.speed)
        && (!route.speed.is_finite() || route.speed < 0.0)
    {
        return Err(format!(
            "无人机航线 speed 必须为有限非负数: {}",
            route.speed
        ));
    }
    if previous.is_none_or(|old| route.height != old.height)
        && (!route.height.is_finite() || route.height < 0.0)
    {
        return Err(format!(
            "无人机航线 height 必须为有限非负数: {}",
            route.height
        ));
    }
    if previous.is_none_or(|old| route.d_name != old.d_name) {
        validate_xml_text(&route.d_name, "无人机航线名称")?;
    }
    if previous.is_none_or(|old| route.start != old.start) {
        validate_xml_text(&route.start, "无人机航线起点")?;
    }
    if previous.is_none_or(|old| route.end != old.end) {
        validate_xml_text(&route.end, "无人机航线终点")?;
    }
    Ok(())
}

fn validate_nmv_input(
    input: &NmvInputEdit,
    _rows: &[NmvInputEdit],
    _index: Option<usize>,
    ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    validate_xml_text(&input.fi_name, "NMV 名称")?;
    if input.start_time < 0 {
        return Err(format!("NMV startTime 不能为负: {}", input.start_time));
    }
    if input.end_time < input.start_time {
        return Err(format!(
            "NMV endTime({}) 不能早于 startTime({})",
            input.end_time, input.start_time
        ));
    }
    if input.fino <= 0 {
        return Err(format!("NMV fino 必须为正整数: {}", input.fino));
    }
    if input.volume < 0 {
        return Err(format!("NMV volume 不能为负: {}", input.volume));
    }
    if input.road_no <= 0 {
        return Err(format!("NMV roadNo 必须为正整数: {}", input.road_no));
    }
    if !ctx.routes.iter().any(|route| route.road_no == input.road_no) {
        return Err(format!("NMV 输入引用不存在的路段: {}", input.road_no));
    }
    Ok(())
}

fn validate_rsu(rsu: &RsuEdit, ctx: &ValidateCtx<'_>) -> Result<(), String> {
    validate_xml_text(&rsu.name, "RSU 名称")?;
    if rsu.name.trim().is_empty() {
        return Err("RSU 名称不能为空".into());
    }
    if rsu.rsu_no <= 0 {
        return Err(format!("RSU rsuNo 必须为正整数: {}", rsu.rsu_no));
    }
    if !rsu.x.is_finite() || !rsu.y.is_finite() {
        return Err(format!(
            "RSU location 必须为有限数: [{}, {}]",
            rsu.x, rsu.y
        ));
    }
    if !rsu.radius.is_finite() || rsu.radius <= 0.0 {
        return Err(format!("RSU radius 必须为有限正数: {}", rsu.radius));
    }
    if !ctx.routes.iter().any(|route| route.road_no == rsu.road_no) {
        return Err(format!("RSU 引用不存在的路段: {}", rsu.road_no));
    }
    Ok(())
}

fn validate_car_input(
    input: &CarInputEdit,
    rows: &[CarInputEdit],
    skip_index: Option<usize>,
    ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    validate_xml_text(&input.ci_name, "车辆输入名称")?;
    for (label, value) in [
        ("bigCarRatio", &input.big_car_ratio),
        ("midCarRatio", &input.mid_car_ratio),
        ("smallCarRatio", &input.small_car_ratio),
    ] {
        validate_xml_text(value, &format!("车辆输入 {label}"))?;
    }
    if input.cino <= 0 {
        return Err(format!("车辆输入 cino 必须为正整数: {}", input.cino));
    }
    if rows
        .iter()
        .enumerate()
        .any(|(i, other)| Some(i) != skip_index && other.cino == input.cino)
    {
        return Err(format!("车辆输入 cino 重复: {}", input.cino));
    }
    if !ctx.routes.iter().any(|route| route.road_no == input.road_no) {
        return Err(format!("车辆输入引用不存在的路段: {}", input.road_no));
    }
    if input.node_id < 0 {
        return Err(format!("车辆输入 nodeId 不能为负: {}", input.node_id));
    }
    if !input.start_time.is_finite() || input.start_time < 0.0 {
        return Err(format!(
            "车辆输入 startTime 必须为有限非负数: {}",
            input.start_time
        ));
    }
    if !input.end_time.is_finite() || input.end_time < input.start_time {
        return Err(format!(
            "车辆输入 endTime({}) 必须为有限数且不早于 startTime({})",
            input.end_time, input.start_time
        ));
    }
    if !input.volume.is_finite() || input.volume < 0.0 {
        return Err(format!("车辆输入 volume 必须为有限非负数: {}", input.volume));
    }
    Ok(())
}

fn validate_capture_point(
    point: &CapturePointEdit,
    rows: &[CapturePointEdit],
    skip_index: Option<usize>,
    ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    validate_xml_text(&point.dc_name, "采集点名称")?;
    if point.dc_no <= 0 {
        return Err(format!("采集点 dcNo 必须为正整数: {}", point.dc_no));
    }
    if rows
        .iter()
        .enumerate()
        .any(|(i, other)| Some(i) != skip_index && other.dc_no == point.dc_no)
    {
        return Err(format!("采集点编号 dcNo 重复: {}", point.dc_no));
    }
    if !ctx.routes.iter().any(|route| route.road_no == point.road_no) {
        return Err(format!("采集点引用不存在的路段: {}", point.road_no));
    }
    if !ctx.lanes
        .iter()
        .any(|lane| lane.road_no == point.road_no && lane.lane_no == point.lane_no)
    {
        return Err(format!(
            "采集点引用不存在的车道: {}/{}",
            point.road_no, point.lane_no
        ));
    }
    if point.node_id < 0 {
        return Err(format!("采集点 nodeId 不能为负: {}", point.node_id));
    }
    if !point.location.is_finite() || point.location < 0.0 {
        return Err(format!(
            "采集点 location 必须为有限非负数: {}",
            point.location
        ));
    }
    Ok(())
}

fn validate_signal_timing(
    timing: &SignalTimingEdit,
    rows: &[SignalTimingEdit],
    skip_index: Option<usize>,
    _ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    validate_signal_timing_fields(timing, rows, skip_index)
}

fn validate_greenbelt(
    greenbelt: &GreenbeltEdit,
    rows: &[GreenbeltEdit],
    skip_index: Option<usize>,
    _ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    if greenbelt.num <= 0 {
        return Err(format!("绿化带 num 必须为正整数: {}", greenbelt.num));
    }
    if rows
        .iter()
        .enumerate()
        .any(|(i, other)| Some(i) != skip_index && other.num == greenbelt.num)
    {
        return Err(format!("绿化带编号 num 重复: {}", greenbelt.num));
    }
    validate_geom_points_labeled(&greenbelt.geom, &format!("绿化带 {}", greenbelt.num))?;
    if !greenbelt.greenbelt_width.is_finite() || greenbelt.greenbelt_width <= 0.0 {
        return Err(format!(
            "绿化带 greenbeltWidth 必须为有限正数: {}",
            greenbelt.greenbelt_width
        ));
    }
    Ok(())
}

fn validate_transect(
    transect: &TransectEdit,
    rows: &[TransectEdit],
    skip_index: Option<usize>,
    ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    validate_xml_text(&transect.transect_name, "断面名称")?;
    validate_xml_text(&transect.coordinates, "断面坐标")?;
    if transect.transect_no <= 0 {
        return Err(format!("断面 transectNo 必须为正整数: {}", transect.transect_no));
    }
    if rows
        .iter()
        .enumerate()
        .any(|(i, other)| Some(i) != skip_index && other.transect_no == transect.transect_no)
    {
        return Err(format!("断面编号 transectNo 重复: {}", transect.transect_no));
    }
    if !ctx.routes.iter().any(|route| route.road_no == transect.road_no) {
        return Err(format!("断面引用不存在的路段: {}", transect.road_no));
    }
    if !transect.location.is_finite() || transect.location < 0.0 {
        return Err(format!("断面 location 必须为有限非负数: {}", transect.location));
    }
    if transect.section_index < 0 {
        return Err(format!("断面 sectionIndex 不能为负: {}", transect.section_index));
    }
    Ok(())
}

/// `queueCounter` 校验：**`lets-own` 语义** —— 更新时保留自身 `id` / `qcNo`（未改）即跳过
/// 对应重复检查，让既有重复行仍可编辑（读侧宽容，见 `queue_counter_reads_missing_section_defaults_and_rejects_bad_attrs`）。
///
/// 校验顺序与错误串与迁移前 `NetworkEditModel::validate_queue_counter` 逐字一致。
fn validate_queue_counter(
    counter: &QueueCounterEdit,
    rows: &[QueueCounterEdit],
    index: Option<usize>,
    ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    validate_xml_text(&counter.qc_name, "排队计数器名称")?;
    if counter.id <= 0 {
        return Err(format!("排队计数器 id 必须为正整数: {}", counter.id));
    }
    let keeps_own_id = index.is_some_and(|i| rows[i].id == counter.id);
    if !keeps_own_id
        && rows
            .iter()
            .enumerate()
            .any(|(i, other)| Some(i) != index && other.id == counter.id)
    {
        return Err(format!("排队计数器 id 重复: {}", counter.id));
    }
    if counter.qc_no <= 0 {
        return Err(format!("排队计数器 qcNo 必须为正整数: {}", counter.qc_no));
    }
    let keeps_own_qc_no = index.is_some_and(|i| rows[i].qc_no == counter.qc_no);
    if !keeps_own_qc_no
        && rows
            .iter()
            .enumerate()
            .any(|(i, other)| Some(i) != index && other.qc_no == counter.qc_no)
    {
        return Err(format!("排队计数器编号 qcNo 重复: {}", counter.qc_no));
    }
    if !ctx.routes.iter().any(|route| route.road_no == counter.road_no) {
        return Err(format!("排队计数器引用不存在的路段: {}", counter.road_no));
    }
    if !counter.location.is_finite() || counter.location < 0.0 {
        return Err(format!(
            "排队计数器 location 必须为有限非负数: {}",
            counter.location
        ));
    }
    if counter.node_id < 0 {
        return Err(format!("排队计数器 nodeId 不能为负: {}", counter.node_id));
    }
    Ok(())
}

/// `expectedSpeed` 校验：重复检查始终对「其他行」（`Some(i) != index`），**不豁免自身**
/// （与 [`validate_queue_counter`] 的 `lets-own` 相反；既有测试「保留重复 id 的更新必须报重复」锁定）。
///
/// 校验顺序与错误串与迁移前 `NetworkEditModel::validate_expected_speed` 逐字一致。
fn validate_expected_speed(
    speed: &ExpectedSpeedEdit,
    rows: &[ExpectedSpeedEdit],
    index: Option<usize>,
    ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    for (text, label) in [
        (&speed.es_name, "期望速度名称"),
        (&speed.es_distribution1, "期望速度分布1"),
        (&speed.es_distribution2, "期望速度分布2"),
        (&speed.es_distribution3, "期望速度分布3"),
        (&speed.es_distribution4, "期望速度分布4"),
        (&speed.es_distribution5, "期望速度分布5"),
        (&speed.es_distribution6, "期望速度分布6"),
    ] {
        validate_xml_text(text, label)?;
    }
    if speed.id <= 0 {
        return Err(format!("期望速度 id 必须为正整数: {}", speed.id));
    }
    if rows
        .iter()
        .enumerate()
        .any(|(i, other)| Some(i) != index && other.id == speed.id)
    {
        return Err(format!("期望速度 id 重复: {}", speed.id));
    }
    if speed.es_no <= 0 {
        return Err(format!("期望速度 esNo 必须为正整数: {}", speed.es_no));
    }
    if rows
        .iter()
        .enumerate()
        .any(|(i, other)| Some(i) != index && other.es_no == speed.es_no)
    {
        return Err(format!("期望速度编号 esNo 重复: {}", speed.es_no));
    }
    if !ctx.routes.iter().any(|route| route.road_no == speed.road_no) {
        return Err(format!("期望速度引用不存在的路段: {}", speed.road_no));
    }
    if !ctx
        .lanes
        .iter()
        .any(|lane| lane.road_no == speed.road_no && lane.lane_no == speed.lane_no)
    {
        return Err(format!(
            "期望速度引用不存在的车道: {}/{}",
            speed.road_no, speed.lane_no
        ));
    }
    if speed.node_id < 0 {
        return Err(format!("期望速度 nodeId 不能为负: {}", speed.node_id));
    }
    if speed.start_time < 0 {
        return Err(format!("期望速度 startTime 不能为负: {}", speed.start_time));
    }
    if speed.end_time < speed.start_time {
        return Err(format!(
            "期望速度 endTime 不能小于 startTime: {} < {}",
            speed.end_time, speed.start_time
        ));
    }
    if !speed.location.is_finite() || speed.location < 0.0 {
        return Err(format!("期望速度 location 必须为有限非负数: {}", speed.location));
    }
    Ok(())
}

/// `pedArea` 校验：id 正整数且唯一、`length` 有限正数、坐标有限。
///
/// 校验顺序与错误串与迁移前 `NetworkEditModel::validate_ped_area` 逐字一致。
fn validate_ped_area(
    area: &PedAreaEdit,
    rows: &[PedAreaEdit],
    skip_index: Option<usize>,
    _ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    if area.id <= 0 {
        return Err(format!("行人区 id 必须为正整数: {}", area.id));
    }
    if rows
        .iter()
        .enumerate()
        .any(|(i, other)| Some(i) != skip_index && other.id == area.id)
    {
        return Err(format!("行人区编号 id 重复: {}", area.id));
    }
    if !area.length.is_finite() || area.length <= 0.0 {
        return Err(format!("行人区 length 必须为有限正数: {}", area.length));
    }
    if !area.x.is_finite() || !area.y.is_finite() {
        return Err(format!("行人区坐标必须为有限数: ({}, {})", area.x, area.y));
    }
    Ok(())
}

/// 删除前检查（ADR-20 阶段 2 引擎扩展 ③）：仍被 `pedInputs` 引用的行人区不可删。
///
/// 引用计数与错误串与迁移前 `NetworkEditModel::remove_ped_area` 逐字一致；
/// 钩子在 `SectionTable::remove` 的索引检查之后、改文档之前运行。
fn guard_ped_area_removal(
    area: &PedAreaEdit,
    _rows: &[PedAreaEdit],
    ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    let refs = ctx
        .ped_inputs
        .iter()
        .filter(|input| input.area_id == area.id)
        .count();
    if refs > 0 {
        return Err(format!(
            "行人区 {} 仍被 {refs} 条行人输入引用，先删除/改绑行人输入",
            area.id
        ));
    }
    Ok(())
}

/// `pedInput` 校验：`areaId` 必须引用存在的行人区（读 `ctx.ped_areas`），其余字段范围。
///
/// 校验顺序与错误串与迁移前 `NetworkEditModel::validate_ped_input` 逐字一致。
fn validate_ped_input(
    input: &PedInputEdit,
    _rows: &[PedInputEdit],
    _index: Option<usize>,
    ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    if input.area_id <= 0 || !ctx.ped_areas.iter().any(|area| area.id == input.area_id) {
        return Err(format!("行人输入引用不存在的行人区: {}", input.area_id));
    }
    if input.node_id < 0 {
        return Err(format!("行人输入 nodeId 不能为负: {}", input.node_id));
    }
    if input.start_time < 0 {
        return Err(format!("行人输入 startTime 不能为负: {}", input.start_time));
    }
    if input.end_time < input.start_time {
        return Err(format!(
            "行人输入 endTime 不能小于 startTime: {} < {}",
            input.end_time, input.start_time
        ));
    }
    if input.volume < 0 {
        return Err(format!("行人输入 volume 不能为负: {}", input.volume));
    }
    Ok(())
}

/// `zebraCrossing` 校验：先四个文本属性的 XML 合法性，再 id/重复/nodeId/路段/角落区/
/// `connectedAreas` 整数列表（读 `ctx.routes` 与 `ctx.ped_areas`）。
///
/// 校验顺序与错误串与迁移前 `NetworkEditModel::validate_zebra_crossing` 逐字一致。
fn validate_zebra_crossing(
    crossing: &ZebraCrossingEdit,
    rows: &[ZebraCrossingEdit],
    skip_index: Option<usize>,
    ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    validate_xml_text(&crossing.light_durations_upper, "斑马线上行灯时长")?;
    validate_xml_text(&crossing.light_durations_lower, "斑马线下行灯时长")?;
    validate_xml_text(&crossing.light_color, "斑马线灯色")?;
    validate_xml_text(&crossing.connected_areas, "斑马线连接区域")?;
    if crossing.id <= 0 {
        return Err(format!("斑马线 id 必须为正整数: {}", crossing.id));
    }
    if rows
        .iter()
        .enumerate()
        .any(|(i, other)| Some(i) != skip_index && other.id == crossing.id)
    {
        return Err(format!("斑马线编号 id 重复: {}", crossing.id));
    }
    if crossing.node_id < 0 {
        return Err(format!("斑马线 nodeId 不能为负: {}", crossing.node_id));
    }
    if !ctx.routes.iter().any(|route| route.road_no == crossing.road_no) {
        return Err(format!("斑马线引用不存在的路段: {}", crossing.road_no));
    }
    for (area_id, label) in [
        (crossing.area1_id, "area1Id"),
        (crossing.area2_id, "area2Id"),
    ] {
        if area_id < 0 {
            return Err(format!("斑马线 {label} 不能为负: {area_id}"));
        }
        if area_id > 0 && !ctx.ped_areas.iter().any(|area| area.id == area_id) {
            return Err(format!("斑马线 {label} 引用不存在的行人区: {area_id}"));
        }
    }
    let areas = crossing.connected_areas.trim();
    if !areas.is_empty() {
        for part in areas.split(',') {
            let part = part.trim();
            let Ok(area_id) = part.parse::<i32>() else {
                return Err(format!(
                    "斑马线 connectedAreas 不是整数列表: {:?}",
                    crossing.connected_areas
                ));
            };
            if area_id <= 0 || !ctx.ped_areas.iter().any(|area| area.id == area_id) {
                return Err(format!("斑马线 connectedAreas 引用不存在的行人区: {area_id}"));
            }
        }
    }
    Ok(())
}

/// `carRoute` 校验：文本合法性 → 编号正整数与唯一 → 路段外键 → location/nodeId。
///
/// 校验顺序与错误串与迁移前 `NetworkEditModel::validate_car_route` 逐字一致。
fn validate_car_route(
    route: &CarRouteEdit,
    rows: &[CarRouteEdit],
    skip_index: Option<usize>,
    ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    validate_xml_text(&route.cr_name, "车辆路径名称")?;
    validate_xml_text(&route.car_class, "车辆类别")?;
    if route.car_route_no <= 0 {
        return Err(format!(
            "车辆路径 carRouteNo 必须为正整数: {}",
            route.car_route_no
        ));
    }
    if rows
        .iter()
        .enumerate()
        .any(|(i, other)| Some(i) != skip_index && other.car_route_no == route.car_route_no)
    {
        return Err(format!("车辆路径 carRouteNo 重复: {}", route.car_route_no));
    }
    if !ctx.routes.iter().any(|r| r.road_no == route.road_no) {
        return Err(format!("车辆路径引用不存在的路段: {}", route.road_no));
    }
    if !route.location.is_finite() || route.location < 0.0 {
        return Err(format!(
            "车辆路径 location 必须为有限非负数: {}",
            route.location
        ));
    }
    if route.node_id < 0 {
        return Err(format!("车辆路径 nodeId 不能为负: {}", route.node_id));
    }
    Ok(())
}

/// `staticCarRoutes` 校验：父存在 → 名称 → 编号正整数与同父唯一 → 编号等于父编号 →
/// 终点路段外键 → location/volume/nodeId。
///
/// 校验顺序与错误串与迁移前 `NetworkEditModel::validate_static_car_route` 逐字一致。
fn validate_static_car_route(
    route: &StaticCarRouteEdit,
    parents: &[CarRouteEdit],
    car_route_index: usize,
    siblings: &[StaticCarRouteEdit],
    skip_index: Option<usize>,
    ctx: &ValidateCtx<'_>,
) -> Result<(), String> {
    let parent = parents
        .get(car_route_index)
        .ok_or_else(|| format!("车辆路径索引越界: {car_route_index}"))?;
    validate_xml_text(&route.scr_name, "静态车辆路径名称")?;
    if route.static_car_route_no <= 0 {
        return Err(format!(
            "静态车辆路径 staticCarRouteNo 必须为正整数: {}",
            route.static_car_route_no
        ));
    }
    if siblings.iter().enumerate().any(|(i, other)| {
        Some(i) != skip_index && other.static_car_route_no == route.static_car_route_no
    }) {
        return Err(format!(
            "车辆路径 {} 下静态路径 staticCarRouteNo 重复: {}",
            parent.car_route_no, route.static_car_route_no
        ));
    }
    if route.car_route_no != parent.car_route_no {
        return Err(format!(
            "静态车辆路径 carRouteNo({}) 必须等于父车辆路径编号({})",
            route.car_route_no, parent.car_route_no
        ));
    }
    if !ctx.routes.iter().any(|r| r.road_no == route.des_road_no) {
        return Err(format!(
            "静态车辆路径引用不存在的路段: {}",
            route.des_road_no
        ));
    }
    if !route.location.is_finite() || route.location < 0.0 {
        return Err(format!(
            "静态车辆路径 location 必须为有限非负数: {}",
            route.location
        ));
    }
    if route.volume < 0 {
        return Err(format!(
            "静态车辆路径 volume 不能为负: {}",
            route.volume
        ));
    }
    if route.node_id < 0 {
        return Err(format!("静态车辆路径 nodeId 不能为负: {}", route.node_id));
    }
    Ok(())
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
    for (ordinal, (_, element)) in matching_children(doc.root(), T::TAG).enumerate() {
        main = Some(T::read_element(element)?);
        index = ordinal;
    }
    Ok((main, index))
}

/// 读 [`SectionRow`] 族：段内同名行按文档顺序读取；段缺失 ⇒ 空表。
///
/// 顶层族查 `<root><SECTION>`，`OUTER = Some(外层)` 的嵌套族查 `<root><外层><SECTION>`。
///
/// # Errors
/// 任一行读取失败即返回错误。
pub(super) fn read_sectioned<T: SectionRow>(doc: &NetworkDoc) -> Result<Vec<T>, String> {
    let Some(section) = section_for::<T>(doc) else {
        return Ok(Vec::new());
    };
    matching_children(section, T::TAG)
        .map(|(_, element)| T::read_element(element))
        .collect()
}

/// 读 [`ChildSectionRow`] 族：按父段内同名父元素序号遍历每个父元素的直接子 `TAG`；
/// 父段缺失 ⇒ 空表；子行列表与 `parents` 平行（父行提供缺省回落值）。
///
/// # Errors
/// 任一子行读取失败即返回错误。
pub(super) fn read_children<T: ChildSectionRow>(
    doc: &NetworkDoc,
    parents: &[T::Parent],
) -> Result<Vec<Vec<T>>, String> {
    let Some(section) = section_for::<T::Parent>(doc) else {
        return Ok(Vec::new());
    };
    let mut rows = Vec::new();
    for (ordinal, (_, parent_element)) in
        matching_children(section, <T::Parent as TableRow>::TAG).enumerate()
    {
        let parent = parents
            .get(ordinal)
            .ok_or_else(|| missing::<T::Parent>(ordinal))?;
        let children = matching_children(parent_element, <T as TableRow>::TAG)
            .map(|(_, element)| T::read_under(parent, element))
            .collect::<Result<Vec<_>, _>>()?;
        rows.push(children);
    }
    Ok(rows)
}

/// 为一行新建元素（属性按声明顺序写出，供 `add_*` 追加到文档）。
pub(super) fn row_element<T: TableRow>(row: &T) -> XmlElement {
    let mut element = XmlElement::new(T::TAG);
    row.write_attrs(&mut element);
    element
}

/// 只取前两个可解析分量，沿用编辑器对坏分量的容忍行为。
fn location_xy(raw: &str) -> Option<(f64, f64)> {
    let mut values = raw.trim().trim_start_matches('[').trim_end_matches(']')
        .split(',').filter_map(|v| v.trim().parse().ok());
    Some((values.next()?, values.next()?))
}

/// 单字段读取表达式：`kind` 决定走哪条既有 helper（口径与迁移前逐字一致）。
///
/// 宏体不写死任何属性名字面量，属性名一律经 `$attr` 传入。
macro_rules! read_field {
    ($element:expr, $attr:literal, I32OrOne) => {
        $element.attr($attr).and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(1)
    };
    ($element:expr, $attr:literal, I32OrZero) => {
        $element.attr($attr).and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(0)
    };
    ($element:expr, $attr:literal, F64OrZero) => {
        $element.attr($attr).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.0)
    };
    ($element:expr, $attr:literal, LocationXY) => {
        location_xy($element.attr($attr)?)?
    };
    ($element:expr, $attr:literal, BoolOrTrue) => {
        $element.attr($attr).is_none_or(|v| v.to_lowercase() == "true")
    };
    ($element:expr, $attr:literal, BoolOrFalse) => {
        $element.attr($attr).is_some_and(|v| v.eq_ignore_ascii_case("true"))
    };
    ($element:expr, $attr:literal, OptionalI32) => {
        optional_i32($element, $attr)?.unwrap_or(0)
    };
    ($element:expr, $attr:literal, Geom) => {
        parse_geom_points($element, $attr)?
    };
    ($element:expr, $attr:literal, RequiredI32) => {
        required_i32($element, $attr)?
    };
    ($element:expr, $attr:literal, OptionalF64) => {
        optional_f64($element, $attr)?.unwrap_or(0.0)
    };
    ($element:expr, $attr:literal, Text) => {
        $element.attr($attr).unwrap_or_default().to_string()
    };
    ($element:expr, $attr:literal, TrimmedText) => {
        $element.attr($attr).unwrap_or_default().to_string()
    };
}

/// 单字段写回：`kind` 决定写回格式（整数/数值走 `to_string`，文本原样克隆）。
///
/// 宏体不写死任何属性名字面量，属性名一律经 `$attr` 传入。
macro_rules! write_field {
    ($element:expr, $attr:literal, LocationXY, $x:expr, $y:expr) => {
        $element.set_attr($attr, format!("[{},{}]", $x, $y))
    };
    ($element:expr, $attr:literal, Geom, $value:expr) => {
        $element.set_attr($attr, format_geom(&$value))
    };
    ($element:expr, $attr:literal, Text, $value:expr) => {
        $element.set_attr($attr, $value.clone())
    };
    ($element:expr, $attr:literal, TrimmedText, $value:expr) => {{
        let trimmed = $value.trim();
        if trimmed.is_empty() {
            $element.remove_attr($attr);
        } else {
            $element.set_attr($attr, trimmed.to_string());
        }
    }};
    // 数值和布尔值只在读侧区分容错策略。
    ($element:expr, $attr:literal, $scalar:ident, $value:expr) => {
        $element.set_attr($attr, $value.to_string())
    };
}

/// 一个表族只声明一次：生成 `TableRow` 的 `ATTRS` + 读/写两向 glue，并按形态生成标记 impl。
///
/// 可选的 `write` 子句绑定模型字段和校验器，省略时只生成行编解码与形态标记；
/// 与 `write:` 同组的 `ctx: [字段…]` 声明该校验器（及删除前钩子）需要哪些模型上下文切片
/// （其余切片为空，见 [`ValidateCtx`]）。
/// 语法：`declare_table_family!(行类型 { tag: "标签", shape: root_last | section("段名") [under "外层"] | child_of(父族, 父字段) [parent_default: 字段: "属性" <- 父字段,], [cleanup: …,] [remove_guard: 函数,] [write: 访问器(字段, "标签") => 校验器, ctx: [字段…],] attrs: [字段: "属性" => 口径, …] });`
/// —— 声明顺序即写回顺序，字段名与属性名的对应只在这里出现一次；
/// `section_last_valid` 另绑定候选行判据，支持以 `x + y` 表示单属性对应两个字段。
macro_rules! declare_table_family {
    (
        $row:ty {
            tag: $tag:literal,
            shape: section_last_valid($section:literal, $eligible:ident),
            errors: ($absent:literal, $duplicate:literal),
            write: $access:ident($current:ident, $index:ident) => $validate:ident,
            ctx: [$($ctx_field:ident),* $(,)?],
            attrs: [ $( $field:ident $(+ $second:ident)? : $attr:literal => $kind:ident ),+ $(,)? ]
        }
    ) => {
        impl TableRow for $row {
            type Parsed = Option<Self>;
            declare_table_family!(@attrs $tag, $($field $(+ $second)? : $attr => $kind),+);

            fn read_element(element: &XmlElement) -> Option<Self> {
                $(
                    let $field = read_field!(element, $attr, $kind);
                    $(let ($field, $second) = $field;)?
                )+
                let row = Self { $($field, $($second,)?)+ };
                $eligible(&row).then_some(row)
            }
        }
        impl LastValidRow for $row {
            const SECTION: &'static str = $section;
            const ABSENT: &'static str = $absent;
            const DUPLICATE: &'static str = $duplicate;
        }
        impl NetworkEditModel {
            /// 借用段内主行及其文档。
            pub(super) fn $access(&mut self) -> LastValidTable<'_, $row> {
                LastValidTable {
                    doc: &mut self.doc,
                    current: &mut self.$current,
                    index: &mut self.$index,
                    dirty: &mut self.dirty,
                    ctx: ValidateCtx { $( $ctx_field: &self.$ctx_field, )* ..ValidateCtx::EMPTY },
                    validate: $validate,
                }
            }
        }
    };
    (
        $row:ty {
            tag: $tag:literal,
            shape: root_last,
            $(
                write: $access:ident($current:ident, $index:ident) => $validate:ident,
                ctx: [$($ctx_field:ident),* $(,)?],
            )?
            attrs: [ $( $field:ident : $attr:literal => $kind:ident ),* $(,)? ]
        }
    ) => {
        declare_table_family!(@row $row {
            tag: $tag,
            attrs: [ $( $field : $attr => $kind ),* ]
        });
        impl RootLastRow for $row {}
        $(
            impl NetworkEditModel {
                /// 借用根级主行及其同名序号。
                pub(super) fn $access(&mut self) -> RootTable<'_, $row> {
                    RootTable {
                        doc: &mut self.doc,
                        current: &mut self.$current,
                        index: &mut self.$index,
                        dirty: &mut self.dirty,
                        ctx: ValidateCtx { $( $ctx_field: &self.$ctx_field, )* ..ValidateCtx::EMPTY },
                        validate: $validate,
                    }
                }
            }
        )?
    };
    (
        $row:ty {
            tag: $tag:literal,
            shape: section($section:literal) $(under $outer:literal)?,
            $(cleanup: $cleanup:ident,)?
            $(remove_guard: $guard:ident,)?
            $(
                write: $access:ident($rows:ident, $label:literal) => $validate:ident,
                ctx: [$($ctx_field:ident),* $(,)?],
            )?
            $(read_order: [$($order:ident),+ $(,)?],)?
            attrs: [ $( $field:ident : $attr:literal => $kind:ident ),* $(,)? ]
        }
    ) => {
        declare_table_family!(@row $row {
            tag: $tag,
            $(read_order: [$($order),+],)?
            attrs: [ $( $field : $attr => $kind ),* ]
        });
        impl SectionRow for $row {
            const SECTION: &'static str = $section;
            const OUTER: Option<&'static str> = declare_table_family!(@outer $($outer)?);
            $(const CLEANUP: SectionCleanup = SectionCleanup::$cleanup;)?
            $(const REMOVE_GUARD: Option<fn(&Self, &[Self], &ValidateCtx<'_>) -> Result<(), String>> = Some($guard);)?
            $(const LABEL: &'static str = $label;)?
        }
        $(
            impl NetworkEditModel {
                /// 借用段内行列表及其文档。
                pub(super) fn $access(&mut self) -> SectionTable<'_, $row> {
                    SectionTable {
                        doc: &mut self.doc,
                        rows: &mut self.$rows,
                        dirty: &mut self.dirty,
                        label: $label,
                        ctx: ValidateCtx { $( $ctx_field: &self.$ctx_field, )* ..ValidateCtx::EMPTY },
                        validate: $validate,
                    }
                }
            }
        )?
    };
    (
        $row:ty {
            tag: $tag:literal,
            shape: child_of($parent:ty, $parents_field:ident),
            $(parent_default: $default_field:ident: $default_attr:literal <- $parent_field:ident,)?
            write: $access:ident($rows:ident, $label:literal) => $validate:ident,
            ctx: [$($ctx_field:ident),* $(,)?],
            attrs: [ $( $field:ident : $attr:literal => $kind:ident ),* $(,)? ]
        }
    ) => {
        declare_table_family!(@row $row {
            tag: $tag,
            attrs: [ $( $field : $attr => $kind ),* ]
        });
        impl ChildSectionRow for $row {
            type Parent = $parent;
            const LABEL: &'static str = $label;
            fn read_under(parent: &Self::Parent, element: &XmlElement) -> Result<Self, String> {
                let mut row = Self::read_element(element)?;
                $(
                    if element.attr($default_attr).is_none() {
                        row.$default_field = parent.$parent_field;
                    }
                )?
                Ok(row)
            }
        }
        impl NetworkEditModel {
            /// 借用指定父行下的子行列表及其父行视图。
            pub(super) fn $access(&mut self, parent_index: usize) -> ChildSectionTable<'_, $row> {
                ChildSectionTable {
                    doc: &mut self.doc,
                    parents: &self.$parents_field,
                    rows: &mut self.$rows,
                    parent_index,
                    dirty: &mut self.dirty,
                    ctx: ValidateCtx { $( $ctx_field: &self.$ctx_field, )* ..ValidateCtx::EMPTY },
                    validate: $validate,
                }
            }
        }
    };
    // 内部臂：`under` 子句缺省 ⇒ 顶层段（`OUTER = None`）。
    (@outer) => { None };
    (@outer $outer:literal) => { Some($outer) };
    // 内部臂：只展开 `TableRow`（形态 impl 由上面的公开臂按 `shape` 追加）。
    (
        @row $row:ty {
            tag: $tag:literal,
            $(read_order: [$($order:ident),+],)?
            attrs: [ $( $field:ident : $attr:literal => $kind:ident ),* $(,)? ]
        }
    ) => {
        impl TableRow for $row {
            type Parsed = Result<Self, String>;
            declare_table_family!(@attrs $tag, $($field: $attr => $kind),*);

            fn read_element(element: &XmlElement) -> Result<Self, String> {
                declare_table_family!(@read element, [$($($order),+)?], $($field: $attr => $kind),*)
            }
        }
    };
    (@attrs $tag:literal, $($field:ident $(+ $second:ident)? : $attr:literal => $kind:ident),*) => {
        const TAG: &'static str = $tag;
        const ATTRS: &'static [AttrDecl] = &[
            $( AttrDecl {
                fields: &[stringify!($field), $(stringify!($second),)?],
                attr: $attr,
                kind: AttrKind::$kind,
            }, )*
        ];

        fn write_attrs(&self, element: &mut XmlElement) {
            $( write_field!(element, $attr, $kind, self.$field $(, self.$second)?); )*
        }
    };
    (@read $element:ident, [], $($field:ident: $attr:literal => $kind:ident),*) => {
        Ok(Self { $( $field: read_field!($element, $attr, $kind), )* })
    };
    // 仅在读取和写回顺序不同时延迟解析。遗漏字段会留下闭包，重复字段会调用已解析的值，
    // 两种错误都无法通过类型检查。
    (@read $element:ident, [$($order:ident),+], $($field:ident: $attr:literal => $kind:ident),*) => {{
        $(let $field = || -> Result<_, String> { Ok(read_field!($element, $attr, $kind)) };)*
        $(let $order = $order()?;)+
        Ok(Self { $($field),* })
    }};
}

// 保持读侧的原有排除条件，写侧由 validate_rsu 单独拒绝非有限数及纯空白名称。
fn rsu_eligible(row: &RsuEdit) -> bool {
    !(row.radius <= 0.0 || row.name.is_empty())
}

declare_table_family! {
    RsuEdit {
        tag: "rsu",
        shape: section_last_valid("rsus", rsu_eligible),
        errors: ("当前路网没有 RSU", "已存在主 RSU；请修改或先删除"),
        write: rsu_table(rsu, rsu_index) => validate_rsu,
        ctx: [routes],
        attrs: [
            name: "rsuName" => Text,
            rsu_no: "rsuNo" => I32OrOne,
            x + y: "location" => LocationXY,
            radius: "radius" => F64OrZero,
            road_no: "roadNo" => I32OrZero,
            enabled: "status" => BoolOrTrue,
        ]
    }
}

declare_table_family! {
    NmvInputEdit {
        tag: "nonMotorizedVehInput",
        shape: section("nonMotorizedVehicles"),
        cleanup: LastRow,
        write: nmv_table(nmv_inputs, "NMV 输入") => validate_nmv_input,
        ctx: [routes],
        attrs: [
            start_time: "startTime" => RequiredI32,
            end_time: "endTime" => RequiredI32,
            road_no: "roadNo" => RequiredI32,
            fino: "fino" => RequiredI32,
            fi_name: "fiName" => Text,
            volume: "volume" => RequiredI32,
        ]
    }
}

declare_table_family! {
    CarInputEdit {
        tag: "carInput",
        shape: section("carInputs"),
        cleanup: LastRow,
        write: car_input_table(car_inputs, "车辆输入") => validate_car_input,
        ctx: [routes],
        // 旧实现优先报告 cino、roadNo、nodeId 的错误，写回则以 startTime 开头。
        read_order: [cino, ci_name, road_no, node_id, start_time, end_time, volume,
                     big_car_ratio, mid_car_ratio, small_car_ratio],
        attrs: [
            start_time: "startTime" => OptionalF64,
            end_time: "endTime" => OptionalF64,
            road_no: "roadNo" => OptionalI32,
            cino: "cino" => OptionalI32,
            ci_name: "ciName" => Text,
            volume: "volume" => OptionalF64,
            node_id: "nodeId" => OptionalI32,
            big_car_ratio: "bigCarRatio" => Text,
            mid_car_ratio: "midCarRatio" => Text,
            small_car_ratio: "smallCarRatio" => Text,
        ]
    }
}

declare_table_family! {
    CapturePointEdit {
        tag: "capturePoint",
        shape: section("dataCapturePoints"),
        cleanup: LastRow,
        write: capture_point_table(capture_points, "采集点") => validate_capture_point,
        ctx: [routes, lanes],
        attrs: [
            dc_no: "dcNo" => OptionalI32,
            dc_name: "dcName" => Text,
            location: "location" => OptionalF64,
            node_id: "nodeId" => OptionalI32,
            road_no: "roadNo" => OptionalI32,
            lane_no: "laneNo" => OptionalI32,
        ]
    }
}

declare_table_family! {
    SignalTimingEdit {
        tag: "signalTiming",
        shape: section("signalTimings"),
        cleanup: LastRow,
        write: signal_timing_table(signal_timings, "信号配时") => validate_signal_timing,
        ctx: [],
        attrs: [
            node_id: "nodeId" => OptionalI32,
            phase_no: "phaseNo" => OptionalI32,
            phase_name: "phaseName" => Text,
            phase_state: "phaseState" => Text,
            ped_phase_state: "pedPhaseState" => Text,
            next_phase: "nxtPhaseState" => OptionalI32,
            phase_duration: "phaseDuration" => OptionalI32,
            offset: "offset" => OptionalI32,
        ]
    }
}

// ---- 试点两族：形态、写入口、校验与属性的单份声明 ----

declare_table_family! {
    TrunkLineEdit {
        tag: "trunkLine",
        shape: root_last,
        write: trunk_table(trunk_line, trunk_line_index) => validate_trunk_line,
        ctx: [],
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
        write: drone_table(drone_routes, "无人机航线") => validate_drone_route,
        ctx: [],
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

declare_table_family! {
    GreenbeltEdit {
        tag: "greenbelt",
        shape: section("greenbelts"),
        write: greenbelt_table(greenbelts, "绿化带") => validate_greenbelt,
        ctx: [],
        attrs: [
            num: "num" => RequiredI32,
            geom: "geom" => Geom,
            greenbelt_width: "greenbeltWidth" => OptionalF64,
        ]
    }
}

declare_table_family! {
    TransectEdit {
        tag: "transect",
        shape: section("transects"),
        write: transect_table(transects, "断面") => validate_transect,
        ctx: [routes],
        attrs: [
            road_no: "roadNo" => RequiredI32,
            transect_no: "transectNo" => RequiredI32,
            transect_name: "transectName" => Text,
            location: "location" => OptionalF64,
            coordinates: "coordinates" => Text,
            section_index: "sectionIndex" => RequiredI32,
        ]
    }
}

// ---- 批次 191（T-949C）：`queueCounter` 与 `expectedSpeed` 两族 ----
// 两族的校验策略刻意不同（`queueCounter` lets-own、`expectedSpeed` 不豁免自身），
// 声明层只绑定校验器，策略留在各自的校验函数里。

declare_table_family! {
    QueueCounterEdit {
        tag: "queueCounter",
        shape: section("queueCounters"),
        write: queue_table(queue_counters, "排队计数器") => validate_queue_counter,
        ctx: [routes],
        attrs: [
            id: "id" => RequiredI32,
            road_no: "roadNo" => RequiredI32,
            qc_no: "qcNo" => RequiredI32,
            qc_name: "qcName" => Text,
            location: "location" => OptionalF64,
            node_id: "nodeId" => RequiredI32,
        ]
    }
}

declare_table_family! {
    ExpectedSpeedEdit {
        tag: "expectedSpeed",
        shape: section("expectedSpeeds"),
        write: expected_speed_table(expected_speeds, "期望速度") => validate_expected_speed,
        ctx: [routes, lanes],
        attrs: [
            id: "id" => RequiredI32,
            start_time: "startTime" => RequiredI32,
            end_time: "endTime" => RequiredI32,
            road_no: "roadNo" => RequiredI32,
            lane_no: "laneNo" => RequiredI32,
            es_no: "esNo" => RequiredI32,
            es_name: "esName" => Text,
            location: "location" => OptionalF64,
            es_distribution1: "esDistribution1" => Text,
            es_distribution2: "esDistribution2" => Text,
            es_distribution3: "esDistribution3" => Text,
            es_distribution4: "esDistribution4" => Text,
            es_distribution5: "esDistribution5" => Text,
            es_distribution6: "esDistribution6" => Text,
            node_id: "nodeId" => RequiredI32,
        ]
    }
}

// ---- 批次 195（T-949G）：`pedInfos/*` 嵌套三族 ----
// 形态：`<root><pedInfos><pedAreas|pedInputs|zebraCrossings><行/>…</…></pedInfos></root>`；
// `under "pedInfos"` 声明嵌套外层。校验上下文按族声明：
//   `pedAreas` 的校验器不读 ctx，仅删除钩子读 `ped_inputs`（引用保护）；
//   `pedInputs` 读 `ped_areas`（areaId 外键）；`zebraCrossings` 读 `routes` + `ped_areas`。

declare_table_family! {
    PedAreaEdit {
        tag: "area",
        shape: section("pedAreas") under "pedInfos",
        remove_guard: guard_ped_area_removal,
        write: ped_area_table(ped_areas, "行人区") => validate_ped_area,
        ctx: [ped_inputs],
        attrs: [
            id: "id" => RequiredI32,
            length: "length" => OptionalF64,
            x: "x" => OptionalF64,
            y: "y" => OptionalF64,
        ]
    }
}

declare_table_family! {
    PedInputEdit {
        tag: "pedInput",
        shape: section("pedInputs") under "pedInfos",
        write: ped_input_table(ped_inputs, "行人输入") => validate_ped_input,
        ctx: [ped_areas],
        attrs: [
            area_id: "areaId" => RequiredI32,
            node_id: "nodeId" => OptionalI32,
            start_time: "startTime" => RequiredI32,
            end_time: "endTime" => RequiredI32,
            volume: "volume" => RequiredI32,
        ]
    }
}

declare_table_family! {
    ZebraCrossingEdit {
        tag: "zebraCrossing",
        shape: section("zebraCrossings") under "pedInfos",
        write: zebra_crossing_table(zebra_crossings, "斑马线") => validate_zebra_crossing,
        ctx: [routes, ped_areas],
        attrs: [
            id: "id" => RequiredI32,
            node_id: "nodeId" => OptionalI32,
            road_no: "roadNo" => OptionalI32,
            light_durations_upper: "lightDurationsUpper" => TrimmedText,
            light_durations_lower: "lightDurationsLower" => TrimmedText,
            light_color: "lightColor" => TrimmedText,
            connected_areas: "connectedAreas" => TrimmedText,
            area1_id: "area1Id" => OptionalI32,
            area2_id: "area2Id" => OptionalI32,
        ]
    }
}

// ---- 批次 196（T-949I）：`carRoutes` / `staticCarRoutes` 父子级联两族 ----
// 父族是顶层段；子族挂在每个父元素下（`shape: child_of`），`carRouteNo` 缺省时回落父
// `car_route_no`（`parent_default`），父编号变更级联在模型层 `update_car_route` 里完成。
// 原版依据：`CarRouteService.java#readCarRoute`。与原版读取的刻意差异：子行 `volume` 原样保留
// （不按同父累计截断到 100%），避免无编辑写回时改写真实路网里的原始数值
// （`example_net_zl.decoded.xml` 存在 178/185/182/187 等 raw 值）。

declare_table_family! {
    CarRouteEdit {
        tag: "carRoute",
        shape: section("carRoutes"),
        write: car_route_table(car_routes, "车辆路径") => validate_car_route,
        ctx: [routes],
        attrs: [
            car_route_no: "carRouteNo" => OptionalI32,
            cr_name: "crName" => Text,
            road_no: "roadNo" => OptionalI32,
            location: "location" => OptionalF64,
            car_class: "carClass" => Text,
            all_car_type: "allCarType" => BoolOrFalse,
            node_id: "nodeId" => OptionalI32,
        ]
    }
}

declare_table_family! {
    StaticCarRouteEdit {
        tag: "staticCarRoutes",
        shape: child_of(CarRouteEdit, car_routes),
        parent_default: car_route_no: "carRouteNo" <- car_route_no,
        write: static_car_route_table(static_car_routes, "静态车辆路径") => validate_static_car_route,
        ctx: [routes],
        attrs: [
            static_car_route_no: "staticCarRouteNo" => OptionalI32,
            scr_name: "scrName" => Text,
            car_route_no: "carRouteNo" => OptionalI32,
            des_road_no: "desRoadNo" => OptionalI32,
            location: "location" => OptionalF64,
            volume: "volume" => OptionalI32,
            node_id: "nodeId" => OptionalI32,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_attribute_resolves_shared_fields_and_rejects_unknown_names() {
        use crate::network_edit::EditXmlField;

        assert_eq!(RsuEdit::xml_attribute("x"), Some("location"));
        assert_eq!(RsuEdit::xml_attribute("y"), Some("location"));
        assert_eq!(RsuEdit::xml_attribute("enabled"), Some("status"));
        assert_eq!(RsuEdit::xml_attribute("location"), None);
        assert_eq!(RsuEdit::xml_attribute("X"), None);
        assert_eq!(RsuEdit::xml_attribute(""), None);
        assert_eq!(StaticCarRouteEdit::xml_attribute("car_route_no"), Some("carRouteNo"));
        assert_eq!(CarRouteEdit::xml_attribute("static_car_route_no"), None);
    }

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

    /// ⑨ `ValidateCtx` 真的被传进 `SectionTable` 的校验器（不是空上下文）。
    ///
    /// 合成族校验器按 `ctx.routes` 检查外键：若引擎构造表时传了空 `routes`，
    /// 合法行 `no = 1` 也会被拒 ⇒ 本测试红。
    #[test]
    fn section_table_passes_model_context_to_validator() {
        fn validate_probe_line(line: &ProbeLine, rows: &[ProbeLine], index: Option<usize>, ctx: &ValidateCtx<'_>) -> Result<(), String> {
            if !ctx.routes.iter().any(|route| route.road_no == line.no) {
                return Err(format!("probeLine 引用不存在的路段: {}", line.no));
            }
            if rows.iter().enumerate().any(|(i, other)| Some(i) != index && other.no == line.no) {
                return Err(format!("probeLine 编号重复: {}", line.no));
            }
            Ok(())
        }
        fn table<'a>(model: &'a mut NetworkEditModel, rows: &'a mut Vec<ProbeLine>, dirty: &'a mut bool) -> SectionTable<'a, ProbeLine> {
            SectionTable {
                doc: &mut model.doc,
                rows,
                dirty,
                label: "探针",
                ctx: ValidateCtx { routes: &model.routes, lanes: &model.lanes, ..ValidateCtx::EMPTY },
                validate: validate_probe_line,
            }
        }
        let mut model = NetworkEditModel::from_text(
            r#"<root><routes><route roadNo="1" laneNum="1" geom="[0,0;1,0]"/></routes></root>"#,
        )
        .expect("解析");
        let mut rows: Vec<ProbeLine> = Vec::new();
        let mut dirty = false;
        let err = table(&mut model, &mut rows, &mut dirty)
            .add(ProbeLine { no: 99 })
            .expect_err("引用不存在路段应被拒");
        assert!(err.contains("引用不存在的路段"), "{err}");
        assert!(!dirty && rows.is_empty(), "校验失败不得标脏/改视图");
        table(&mut model, &mut rows, &mut dirty)
            .add(ProbeLine { no: 1 })
            .expect("引用存在路段应通过");
        assert!(dirty, "校验通过必须标脏");
        assert_eq!(rows, [ProbeLine { no: 1 }]);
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
