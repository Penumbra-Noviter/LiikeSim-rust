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
    /// 拖拽会话：成功只标该槽 changed，由 `end_drag` 用拖拽前快照压一步撤销。
    Drag(DragSlot),
}

/// 拖拽槽：与三个画布拖拽会话一一对应，三者相互独立、可同时进行。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum DragSlot {
    /// 几何控制点拖拽。
    Geometry,
    /// 车辆路径标记拖拽。
    CarRouteMarker,
    /// 节点联动拖拽。
    Node,
}

impl DragSlot {
    /// 拖拽槽在 `EditTransactions::drags` 中的下标。
    fn index(self) -> usize {
        match self {
            DragSlot::Geometry => 0,
            DragSlot::CarRouteMarker => 1,
            DragSlot::Node => 2,
        }
    }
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

    /// 无变更的 no-op 结果。
    pub(super) fn noop(value: T) -> Self {
        Self {
            value,
            changed: false,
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

/// 单槽拖拽会话状态：拖拽前快照 + 是否发生实际改动。
#[derive(Default)]
struct DragTxn {
    /// 拖拽前快照；`Some` 表示该槽拖拽进行中。
    before: Option<EditorSnapshot>,
    /// 本次拖拽是否发生过至少一次成功移动。
    changed: bool,
}

/// `RoadEditor` 上的编辑事务状态：当前 UI 帧的合并快照与三个拖拽槽。
#[derive(Default)]
pub(super) struct EditTransactions {
    frame: Option<FrameTxn>,
    drags: [DragTxn; 3],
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
                match timing {
                    TxnTiming::Immediate => {
                        self.push_undo_mark_pending(before);
                        if let Some(frame) = self.edits.frame.as_mut() {
                            frame.mutated = true;
                            frame.immediate_committed = true;
                        }
                    }
                    TxnTiming::Frame => {
                        self.mark_persist_pending();
                        if let Some(frame) = self.edits.frame.as_mut() {
                            frame.mutated = true;
                        }
                    }
                    TxnTiming::Drag(slot) => self.commit_drag_move(slot, before),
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

    /// 拖拽槽内一次成功移动的收口：活动槽只标 `changed` 并按槽标待写；
    /// 空闲槽等价于单步事务（Geometry/CarRouteMarker 压一步撤销+待写；Node 维持现状无操作）。
    fn commit_drag_move(&mut self, slot: DragSlot, call_before: EditorSnapshot) {
        let index = slot.index();
        if self.drag_active(slot) {
            self.edits.drags[index].changed = true;
            if !matches!(slot, DragSlot::Node) {
                self.mark_persist_pending();
            }
        } else if !matches!(slot, DragSlot::Node) {
            self.push_undo_mark_pending(call_before);
        }
    }

    /// 开始拖拽槽：拍拖拽前快照（无会话时保持空闲）。
    pub(super) fn begin_drag(&mut self, slot: DragSlot) {
        if let Some(session) = self.session.as_ref() {
            let drag = &mut self.edits.drags[slot.index()];
            drag.before = Some(session.snapshot());
            drag.changed = false;
        }
    }

    /// 结束拖拽槽：有实际改动时用拖拽前快照压一步撤销并标待写（重复调用幂等）。
    pub(super) fn end_drag(&mut self, slot: DragSlot) {
        let index = slot.index();
        let Some(before) = self.edits.drags[index].before.take() else {
            return;
        };
        let changed = std::mem::take(&mut self.edits.drags[index].changed);
        if changed {
            self.push_undo_mark_pending(before);
        }
    }

    /// 丢弃拖拽槽状态（不压撤销、不回滚）：精确对应现有各 reset 调用点。
    pub(super) fn reset_drag(&mut self, slot: DragSlot) {
        self.edits.drags[slot.index()] = DragTxn::default();
    }

    /// 丢弃三个拖拽槽状态（打开/保存/另存/确认保存成功）。
    pub(super) fn reset_drags(&mut self) {
        self.edits.drags = Default::default();
    }

    /// 拖拽槽是否进行中（`commit_drag_move` 的成功收口与测试/诊断共用）。
    pub(super) fn drag_active(&self, slot: DragSlot) -> bool {
        self.edits.drags[slot.index()].before.is_some()
    }
}
