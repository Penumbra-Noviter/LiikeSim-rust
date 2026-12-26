//! 编辑事务 seam：快照 / 应用 / 失败回滚 / 撤销与待写收口时机 / 历史标签 / 帧末合并。
//!
//! 写入入口只声明事务时机（[`TxnTiming`]）、可选历史标签、业务闭包与提示文案；
//! 快照、失败回滚、撤销压栈、待写标记、历史记录、错误与提示的清理由 [`RoadEditor::run_edit`]
//! 单点收口。帧末合并状态由 [`EditTransactions`] 持有：`begin_frame` 拍帧首快照，
//! `note_frame_mutation` 与命令 outcome 累积变更，`end_frame` 在无立即提交屏障时补压一步撤销
//! 并清空帧态（重复调用幂等）。

use super::*;

/// 一笔编辑事务的撤销收口时机（由入口选，收口逻辑只有一份）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum TxnTiming {
    /// 成功即压一步撤销（立即命令 / 非拖拽单步移动）。
    Immediate,
    /// 成功只记入当前 UI 帧，由 `end_frame` 用帧首快照合并压一步撤销。
    Frame,
}

/// 事务的业务结果：`changed = false` 表示 no-op（不压撤销/不标待写/不记历史/不改提示）。
pub(super) struct Edit<T> {
    /// 业务返回值。
    pub(super) value: T,
    /// 是否产生实际变更。
    pub(super) changed: bool,
}

impl<T> Edit<T> {
    /// 有实际变更的成功结果。
    pub(super) fn changed(value: T) -> Self {
        Self {
            value,
            changed: true,
        }
    }
}

/// 事务回执：供命令层映射 `CommandOutcome`（`mutated = changed`，
/// `history_barrier` 取 `immediate && changed`）。
pub(super) struct Committed<T> {
    /// 业务返回值。
    pub(super) value: T,
    /// 是否产生实际变更。
    pub(super) changed: bool,
    /// 本次事务是否为立即撤销时机。
    pub(super) immediate: bool,
}

/// 帧内待合并事务状态（仅 `begin_frame` 创建，`end_frame` 取走后清空）。
struct FrameTxn {
    /// 帧首快照（帧末补压撤销用）。
    before: EditorSnapshot,
    /// 本帧是否发生过实际变更（直接草稿编辑或成功事务/命令）。
    mutated: bool,
    /// 本帧是否已有立即提交命令（等价旧 `history_barrier`：帧末不再补压）。
    immediate_committed: bool,
}

/// `RoadEditor` 上的编辑事务状态：当前 UI 帧的合并快照与变更累积。
#[derive(Default)]
pub(super) struct EditTransactions {
    frame: Option<FrameTxn>,
}

impl RoadEditor {
    /// 唯一写事务入口。
    ///
    /// 成功且 `changed`：清 `error` → 按 `label` 记历史 → 按 `timing` 收口撤销/待写 →
    /// 可选覆盖 `message`。失败：`EditorSession::restore` 回滚到调用前快照、
    /// `error = Some(err)`、返回 `Err(err)`（不动撤销/历史/待写/消息/帧态）。
    /// no-op：原样返回、无任何副作用。
    pub(super) fn run_edit<T>(
        &mut self,
        timing: TxnTiming,
        label: Option<&'static str>,
        op: impl FnOnce(&mut EditorSession) -> Result<Edit<T>, String>,
        message: impl FnOnce(&T) -> Option<String>,
    ) -> Result<Committed<T>, String> {
        let Some(before) = self.session.as_ref().map(EditorSession::snapshot) else {
            return Err("尚未打开路网".into());
        };
        let immediate = matches!(timing, TxnTiming::Immediate);
        match op(self.session.as_mut().expect("checked above")) {
            Ok(Edit {
                value,
                changed: false,
            }) => Ok(Committed {
                value,
                changed: false,
                immediate,
            }),
            Ok(Edit {
                value,
                changed: true,
            }) => {
                self.error = None;
                if let Some(label) = label {
                    self.record_history(label);
                }
                if immediate {
                    self.push_undo_mark_pending(before);
                    if let Some(frame) = self.edits.frame.as_mut() {
                        frame.mutated = true;
                        frame.immediate_committed = true;
                    }
                } else {
                    self.mark_persist_pending();
                    if let Some(frame) = self.edits.frame.as_mut() {
                        frame.mutated = true;
                    }
                }
                if let Some(text) = message(&value) {
                    self.message = Some(text);
                }
                Ok(Committed {
                    value,
                    changed: true,
                    immediate,
                })
            }
            Err(err) => {
                self.session
                    .as_mut()
                    .expect("checked above")
                    .restore(before);
                self.error = Some(err.clone());
                Err(err)
            }
        }
    }

    /// 开启一个 UI 帧的事务边界：快照当前会话；已在帧中时保留首个未 flush 的帧状态。
    pub(super) fn begin_frame(&mut self) {
        if self.edits.frame.is_some() {
            return;
        }
        if let Some(session) = self.session.as_ref() {
            self.edits.frame = Some(FrameTxn {
                before: session.snapshot(),
                mutated: false,
                immediate_committed: false,
            });
        }
    }

    /// 标记本帧有直接改草稿字段的变更（egui 控件，不经命令）。
    pub(super) fn note_frame_mutation(&mut self) {
        if let Some(frame) = self.edits.frame.as_mut() {
            frame.mutated = true;
        }
    }

    /// 把非事务命令（撤销/重做/保存等）的 `CommandOutcome` 计入当前帧。
    pub(super) fn note_command_outcome(&mut self, mutated: bool, history_barrier: bool) {
        if let Some(frame) = self.edits.frame.as_mut() {
            frame.mutated |= mutated;
            frame.immediate_committed |= history_barrier;
        }
    }

    /// 结束当前 UI 帧：有变更且无立即提交屏障 ⇒ 用帧首快照 `push_undo_mark_pending`；清帧态（幂等）。
    pub(super) fn end_frame(&mut self) {
        let Some(frame) = self.edits.frame.take() else {
            return;
        };
        if frame.mutated && !frame.immediate_committed {
            self.push_undo_mark_pending(frame.before);
        }
    }
}
