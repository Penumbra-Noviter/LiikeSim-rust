//! 编辑器历史与脏语义：撤销/重做栈、历史记录与基于基线的 `restored_dirty`（T-1005 / TD-284）。
//!
//! 状态归属：本模块拥有 undo/redo 栈与其 push/reset 规则、历史标签列表（上限 200）以及
//! `EditorSession::dirty` 的会话级脏判定；保存/恢复后的基线由主模块与 `persistence` 驱动。
use super::*;

impl EditorSession {
    /// 压入一步撤销快照并清空重做栈；超过上限丢弃最旧一步。
    pub(super) fn push_undo(&mut self, before: EditorSnapshot) {
        self.undo_stack.push(before);
        if self.undo_stack.len() > MAX_UNDO_STEPS {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    /// 保存/另存为成功后的新基线：清空撤销/重做历史。
    pub(super) fn reset_history(&mut self) {
        self.baseline = self.snapshot();
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    pub(super) fn undo(&mut self) -> bool {
        let Some(previous) = self.undo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        self.restore(previous);
        self.redo_stack.push(current);
        // 恢复后的快照 model 由 XML 重建（dirty() 恒 false），必须按当前内容相对基线的
        // 实际差异补回脏语义（TD-279）；不能假设栈底=基线（MAX_UNDO_STEPS 会截断旧快照）。
        self.restored_dirty = !self.matches_baseline();
        true
    }

    pub(super) fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        self.restore(next);
        self.undo_stack.push(current);
        // 同样按内容相对基线判断（重做目标也可能与基线相等，不能无条件标脏）。
        self.restored_dirty = !self.matches_baseline();
        true
    }

    pub(super) fn dirty(&self) -> bool {
        self.draft_dirty || self.model.dirty() || self.restored_dirty
    }

}

impl RoadEditor {
    /// 操作历史（最新在前，上限 200 条）。
    pub fn history(&self) -> &[String] {
        &self.history
    }

    /// 清空操作历史（顶栏「历史记录 → 清空记录」）。
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    pub(super) fn record_history(&mut self, label: &str) {
        self.history.insert(0, label.to_string());
        self.history.truncate(HISTORY_LIMIT);
    }

    /// 成功变更后的统一收口：压入一步撤销快照并标待写（TD-261）。
    ///
    /// 这两步原先在 6 处成对手写；「压了撤销却忘标待写」是其中最容易漏的一半
    /// （漏标 ⇒ 变更后不落盘，直到下一次变更或退出冲刷）。绑成一个调用点后成对写法只剩这一份。
    /// `before` 为 `None`（调用方无会话可拍快照）时只标待写、不压撤销——与原先两步各自的行为一致。
    pub(super) fn push_undo_mark_pending(&mut self, before: impl Into<Option<EditorSnapshot>>) {
        if let (Some(session), Some(before)) = (self.session.as_mut(), before.into()) {
            session.push_undo(before);
        }
        self.mark_persist_pending();
    }

    /// 是否有可撤销步骤。
    pub fn can_undo(&self) -> bool {
        self.session.as_ref().is_some_and(|s| !s.undo_stack.is_empty())
    }

    /// 是否有可重做步骤。
    pub fn can_redo(&self) -> bool {
        self.session.as_ref().is_some_and(|s| !s.redo_stack.is_empty())
    }

    /// 撤销一步；成功清错误并返回 `true`。
    pub fn undo(&mut self) -> bool {
        let undone = self.session.as_mut().is_some_and(EditorSession::undo);
        if undone {
            self.error = None;
            self.message = Some("已撤销一步编辑".into());
            self.save_preview = None;
            self.mark_persist_pending();
        }
        undone
    }

    /// 重做一步；成功清错误并返回 `true`。
    pub fn redo(&mut self) -> bool {
        let redone = self.session.as_mut().is_some_and(EditorSession::redo);
        if redone {
            self.error = None;
            self.message = Some("已重做一步编辑".into());
            self.save_preview = None;
            self.mark_persist_pending();
        }
        redone
    }
}
