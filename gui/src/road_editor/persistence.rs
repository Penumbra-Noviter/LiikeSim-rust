//! 编辑器会话持久化：快照 payload 编解码、落盘/恢复与防抖待写标记（T-1005 / TD-284）。
//!
//! 状态归属：本模块拥有 `persist_*`（编辑/持久化代号、防抖计时）与 payload 格式；
//! `save`/`save_as` 仍由主模块负责写模型并重置基线，历史栈/脏语义归 `history`。
use super::*;

/// 解码 `model` 段（`{"xml": ...}`）并重建 [`NetworkEditModel`]。
pub(super) fn decode_model(
    obj: &serde_json::Map<String, serde_json::Value>,
) -> Result<NetworkEditModel, String> {
    let model_value = json_field(obj, "", "model")?;
    let model_obj = model_value
        .as_object()
        .ok_or_else(|| "会话快照字段 model 必须是 JSON 对象".to_string())?;
    let xml = json_str(model_obj, "model", "xml")?;
    NetworkEditModel::from_text(xml).map_err(|err| format!("会话快照字段 model.xml 不是合法路网 XML：{err}"))
}

/// 解码 `new_connector`（固定 4 个字符串：`fromEdge/fromLane/toEdge/toLane` 草稿）。
pub(super) fn decode_connector(
    obj: &serde_json::Map<String, serde_json::Value>,
) -> Result<[String; 4], String> {
    let label = "new_connector";
    let array = json_field(obj, "", label)?
        .as_array()
        .ok_or_else(|| format!("会话快照字段 {label} 必须是数组"))?;
    if array.len() != 4 {
        return Err(format!(
            "会话快照字段 {label} 必须是 4 个字符串，实际 {} 个",
            array.len()
        ));
    }
    let mut out: [String; 4] = Default::default();
    for (index, item) in array.iter().enumerate() {
        out[index] = item
            .as_str()
            .ok_or_else(|| format!("会话快照字段 {label}[{index}] 必须是字符串"))?
            .to_string();
    }
    Ok(out)
}

/// 解码会话 payload 中的快照数组（栈底 → 栈顶，与内存 `Vec` 同序）。
fn decode_snapshots(
    obj: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<Vec<EditorSnapshot>, String> {
    let array = json_field(obj, "", key)?
        .as_array()
        .ok_or_else(|| format!("会话文件字段 {key} 必须是数组"))?;
    array
        .iter()
        .enumerate()
        .map(|(index, item)| {
            EditorSnapshot::from_json(item).map_err(|err| format!("{key}[{index}]：{err}"))
        })
        .collect()
}

/// 解码会话 payload 并重建 [`EditorSession`]（ADR-19 恢复）；返回会话与撤销/重做步数。
///
/// 校验顺序：`path` → 快照段 → 栈深 → 路网文件指纹。任一失败都返回可直接展示的中文原因。
/// `model_dirty` 落到 `EditorSession::restored_dirty`（见 [`EditorSession::restored`]）。
fn decode_session_payload(
    payload: &serde_json::Value,
) -> Result<(EditorSession, usize, usize), String> {
    let obj = payload
        .as_object()
        .ok_or_else(|| "会话文件顶层必须是 JSON 对象".to_string())?;
    let path_text = json_str(obj, "", "path")?;
    if path_text.trim().is_empty() {
        return Err("会话文件字段 path 不能为空".to_string());
    }
    let path = PathBuf::from(path_text);
    let source_hash = json_str(obj, "", "source_hash")?.to_string();
    let model_dirty = json_bool(obj, "", "model_dirty")?;
    let baseline = EditorSnapshot::from_json(json_field(obj, "", "baseline")?)?;
    let current = EditorSnapshot::from_json(json_field(obj, "", "current")?)?;
    let undo_stack = decode_snapshots(obj, "undo")?;
    let redo_stack = decode_snapshots(obj, "redo")?;
    if undo_stack.len() > MAX_UNDO_STEPS || redo_stack.len() > MAX_UNDO_STEPS {
        return Err(format!(
            "会话文件的撤销/重做栈超出上限 {MAX_UNDO_STEPS}：撤销 {} / 重做 {}",
            undo_stack.len(),
            redo_stack.len()
        ));
    }
    // 路网文件缺失 / 不可读 / 当前字节与落盘时的指纹不同 ⇒ 会话作废。
    match crate::editor_persist::file_fingerprint(&path) {
        Ok(found) if found == source_hash => {}
        _ => return Err(format!("路网文件已变化或不可用: {path_text}")),
    }
    let (undo, redo) = (undo_stack.len(), redo_stack.len());
    Ok((
        EditorSession::restored(
            current,
            path,
            source_hash,
            baseline,
            undo_stack,
            redo_stack,
            model_dirty,
        ),
        undo,
        redo,
    ))
}

impl EditorSession {
    /// 确认磁盘上的路网文件仍与当前会话所基于的版本一致；不一致或读不到时拒绝原地保存。
    pub(super) fn ensure_source_unchanged(&self) -> Result<(), String> {
        match crate::editor_persist::file_fingerprint(&self.path) {
            Ok(current) if current == self.source_hash => Ok(()),
            Ok(_) => Err(format!(
                "路网文件已被外部修改，已阻止覆盖新版：{}；请另存为新路径或重新载入",
                self.path.display()
            )),
            Err(err) => Err(format!(
                "无法确认路网文件是否被外部修改（{err}）；已阻止原地保存，请另存为新路径或重新载入"
            )),
        }
    }
}

impl RoadEditor {
    /// 标记「会话有变更待写盘」：推进编辑代号并复位防抖计时（ADR-19 何时写）。
    /// 是否待写由 [`Self::persist_pending`] 按代号差派生（TD-243）。
    /// `persist_first_pending` 保留：连续编辑时由 `flush_persistence` 记录首次待写时刻，
    /// 用于 [`PERSIST_MAX_WAIT_SECS`] 上限。
    pub(super) fn mark_persist_pending(&mut self) {
        self.edit_revision = self.edit_revision.wrapping_add(1);
        self.persist_due_since = None;
    }

    /// 清掉待写状态与防抖计时（写盘/删除成功、或刚恢复完成时）：持久化代号追上编辑代号。
    pub(super) fn clear_persist_pending(&mut self) {
        self.persisted_revision = self.edit_revision;
        self.persist_due_since = None;
        self.persist_first_pending = None;
    }

    /// 是否有待写盘的会话变更（诊断/测试用；也供冲刷入口判空）。
    pub(super) fn persist_pending(&self) -> bool {
        self.edit_revision != self.persisted_revision
    }

    /// 会话快照文件的生效路径：优先用 [`Self::set_session_file`] 注入的显式路径，
    /// 否则回落到 `<配置目录>/editor_session.json`；取不到配置目录时为 `None`。
    pub(super) fn session_file(&self) -> Option<PathBuf> {
        self.session_file_override
            .clone()
            .or_else(crate::editor_persist::session_path)
    }

    /// 把默认路径（[`Self::persist_default`] / [`Self::restore_default`] / Discard 退出删盘）
    /// 重定向到显式文件。
    ///
    /// 测试专用：默认路径取决于进程配置目录（`LIIKESIM_GUI_CONFIG_DIR` 等环境变量），
    /// 而 `std::env::set_var` 会污染同进程并行测试（Rust 2024 起为 `unsafe`）⇒ 用注入路径
    /// 验证「默认路径」这条真实路径的行为。
    #[cfg(test)]
    pub(super) fn set_session_file(&mut self, file: &Path) {
        self.session_file_override = Some(file.to_path_buf());
    }

    /// 把当前会话序列化写入指定文件（ADR-19 payload）。
    ///
    /// payload 顶层键：`version` / `path` / `source_hash` / `model_dirty` / `baseline` / `current` /
    /// `undo` / `redo`。`source_hash` 是当前会话所基于的路网文件版本指纹（FNV-1a 64 hex，
    /// 打开/保存/恢复时记录），不是写盘瞬间重读的磁盘指纹：磁盘文件在会话期间被外部修改时，
    /// 快照仍保留旧版本指纹，恢复与原地保存都会据它拒绝覆盖新版。栈深超 [`MAX_UNDO_STEPS`]
    /// 返回中文 `Err`（不写半截文件）。
    pub fn persist_to(&self, file: &Path) -> Result<(), String> {
        let Some(session) = self.session.as_ref() else {
            return Err("尚未打开路网".into());
        };
        if session.undo_stack.len() > MAX_UNDO_STEPS || session.redo_stack.len() > MAX_UNDO_STEPS {
            return Err(format!(
                "撤销/重做栈超出上限 {MAX_UNDO_STEPS}：撤销 {} / 重做 {}",
                session.undo_stack.len(),
                session.redo_stack.len()
            ));
        }
        let source_hash = session.source_hash.clone();
        let mut payload = serde_json::Map::new();
        payload.insert(
            "version".to_string(),
            serde_json::Value::from(crate::editor_persist::SESSION_VERSION),
        );
        payload.insert(
            "path".to_string(),
            serde_json::Value::String(session.path.to_string_lossy().into_owned()),
        );
        payload.insert(
            "source_hash".to_string(),
            serde_json::Value::String(source_hash),
        );
        // `NetworkEditModel::dirty()` 在 `from_text` 重建后恒为 `false`（`src/` 无 setter）
        // ⇒ 模型侧脏语义必须单独落盘，恢复时回填 `EditorSession::restored_dirty`。
        payload.insert(
            "model_dirty".to_string(),
            serde_json::Value::Bool(session.model.dirty() || session.restored_dirty),
        );
        payload.insert("baseline".to_string(), session.baseline.to_json());
        payload.insert("current".to_string(), session.snapshot().to_json());
        payload.insert(
            "undo".to_string(),
            serde_json::Value::Array(session.undo_stack.iter().map(EditorSnapshot::to_json).collect()),
        );
        payload.insert(
            "redo".to_string(),
            serde_json::Value::Array(session.redo_stack.iter().map(EditorSnapshot::to_json).collect()),
        );
        crate::editor_persist::write_session(file, &serde_json::Value::Object(payload))
    }

    /// 从指定文件恢复会话（ADR-19 何时读）。
    ///
    /// 文件缺失 ⇒ [`RestoreOutcome::None`]；任何无效（损坏/版本不符/字段类型错/栈深超限/
    /// 路网文件缺失或被外部改动）⇒ 删除持久化文件并返回 [`RestoreOutcome::Discarded`]，
    /// 当前编辑器状态不变。成功时安装会话并把 `message` 设为恢复提示。
    pub fn restore_from(&mut self, file: &Path) -> RestoreOutcome {
        let payload = match crate::editor_persist::read_session(file) {
            Ok(Some(payload)) => payload,
            Ok(None) => return RestoreOutcome::None,
            Err(err) => return Self::discarded_with_cleanup(file, err),
        };
        match decode_session_payload(&payload) {
            Ok((session, undo, redo)) => {
                self.save_as = session.path.to_string_lossy().into_owned();
                self.session = Some(session);
                self.save_preview = None;
                self.pending_discard = None;
                self.canvas_route_start = None;
                self.canvas_route_mode = false;
                self.reset_drag(DragSlot::Geometry);
                self.reset_drag(DragSlot::CarRouteMarker);
                self.close_intent = None;
                self.error = None;
                self.message = Some(format!(
                    "已恢复上次编辑会话（可撤销 {undo} 步 / 重做 {redo} 步）"
                ));
                self.clear_persist_pending();
                RestoreOutcome::Restored { undo, redo }
            }
            Err(reason) => Self::discarded_with_cleanup(file, reason),
        }
    }

    /// 丢弃持久化文件并把「删除失败」并入原因（review-184：`let _ =` 吞掉失败会让
    /// 被占位的文件每次启动都重复报「已丢弃」而用户无从得知）。
    pub(super) fn discarded_with_cleanup(file: &Path, reason: String) -> RestoreOutcome {
        match crate::editor_persist::remove_session(file) {
            Ok(()) => RestoreOutcome::Discarded(reason),
            Err(err) => {
                RestoreOutcome::Discarded(format!("{reason}（清理持久化文件失败：{err}）"))
            }
        }
    }

    /// 默认路径持久化（ADR-19）：无会话 / 干净且双栈皆空 ⇒ 删除文件；否则写盘。
    ///
    /// 路径取 [`Self::session_file`]（默认 `editor_session.json`，测试可注入显式路径）；
    /// 取不到配置目录（`prefs::config_dir()` 为 `None`）⇒ `Err`。
    pub fn persist_default(&mut self) -> Result<(), String> {
        let Some(file) = self.session_file() else {
            return Err("无法确定配置目录，会话未持久化".into());
        };
        self.persist_default_to(&file)
    }

    /// 把默认路径版本的删除/写盘判据作用到给定文件（`persist_default` 的实现体）。
    pub(super) fn persist_default_to(&mut self, file: &Path) -> Result<(), String> {
        let removable = match self.session.as_ref() {
            None => true,
            Some(_) => !self.dirty() && !self.can_undo() && !self.can_redo(),
        };
        let result = if removable {
            crate::editor_persist::remove_session(file)
        } else {
            self.persist_to(file)
        };
        if result.is_ok() {
            self.clear_persist_pending();
        }
        result
    }

    /// 默认路径恢复（无配置目录 ⇒ [`RestoreOutcome::None`]）。
    pub fn restore_default(&mut self) -> RestoreOutcome {
        match self.session_file() {
            Some(file) => self.restore_from(&file),
            None => RestoreOutcome::None,
        }
    }

    /// 防抖冲刷（app 每帧调用）：待写变更静置 ≥ [`PERSIST_DEBOUNCE_SECS`] 时写盘。
    ///
    /// 返回 `Some(..)` 表示本帧确实尝试过写盘（失败只记 `error`，绝不 panic）。
    pub fn flush_persistence(&mut self, now: f64) -> Option<Result<(), String>> {
        self.flush_persistence_at(now, None)
    }

    /// [`Self::flush_persistence`] 的实现：`file=None` 走默认路径，`Some` 用于测试注入显式路径。
    pub(super) fn flush_persistence_at(
        &mut self,
        now: f64,
        file: Option<&Path>,
    ) -> Option<Result<(), String>> {
        if !self.persist_pending() {
            self.persist_due_since = None;
            self.persist_first_pending = None;
            return None;
        }
        let first = *self.persist_first_pending.get_or_insert(now);
        let since = *self.persist_due_since.get_or_insert(now);
        let debounce_elapsed = now - since >= PERSIST_DEBOUNCE_SECS;
        let max_wait_elapsed = now - first >= PERSIST_MAX_WAIT_SECS;
        if !debounce_elapsed && !max_wait_elapsed {
            return None;
        }
        Some(self.flush_now(file))
    }

    /// [`Self::flush_persistence`] 的显式路径版本（测试用：不依赖进程配置目录）。
    #[cfg(test)]
    pub(super) fn flush_persistence_with(&mut self, now: f64, file: &Path) -> Option<Result<(), String>> {
        self.flush_persistence_at(now, Some(file))
    }

    /// 立即冲刷（退出/关闭路径用）：有待写变更时强制写盘；失败只记 `error`。
    pub fn flush_persistence_now(&mut self) -> Option<Result<(), String>> {
        if !self.persist_pending() {
            return None;
        }
        Some(self.flush_now(None))
    }

    /// 执行一次冲刷：`file=None` 走默认路径；失败只记 `error`（不 panic）并清待写标记，
    /// 避免每帧重试同一失败。
    pub(super) fn flush_now(&mut self, file: Option<&Path>) -> Result<(), String> {
        let result = match file {
            Some(file) => self.persist_default_to(file),
            None => self.persist_default(),
        };
        match result {
            Ok(()) => Ok(()),
            Err(err) => {
                self.error = Some(format!("编辑会话保存失败：{err}"));
                self.clear_persist_pending();
                Err(err)
            }
        }
    }
}
