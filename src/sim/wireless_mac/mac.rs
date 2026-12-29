//! M3 MAC 状态机（MAC 状态与事件时钟仍归 `wireless_mac.rs`）：DIFS/退避/超时/重试、RTS/CTS/ACK
//! 握手与接收分派。全部方法挂在 `WirelessMacControl` 上，状态与事件时钟仍在 `wireless_mac.rs`。

use super::channel::{CHANNEL_ID, DIFS_SECS, FrameType, MacFrame, ReceiverSelector, SIFS_SECS, SLOT_TIME_SECS};
use super::{
    CW_MAX, CW_MIN, Event, MIN_TIMEOUT_GUARD_SECS, MacState, ProcessingMacFrame,
    RESPONSE_FRAME_SIZE_BITS, RTS_CTS_THRESHOLD_BITS, TIMEOUT_GUARD_FRACTION, WirelessMacControl,
};

impl WirelessMacControl {
    /// 独立均匀整数 `[0, bound)`（`ThreadLocalRandom.nextInt(bound)` 的确定性同分布替身）。
    fn next_int(&mut self, bound: u32) -> u32 {
        if bound <= 1 {
            return 0;
        }
        let u = self.next_unit();
        ((u * bound as f64).floor() as u32).min(bound - 1)
    }

    /// 信道忙导致的 DIFS/退避推迟：NAV 未到期计 `defer_nav`，其余（载波/收发）计 `defer_busy`。
    fn note_defer(&mut self, nav_until: f64, time: f64) {
        if time < nav_until {
            self.channel.counters.defer_nav += 1;
        } else {
            self.channel.counters.defer_busy += 1;
        }
    }

    /// `MacLayer.createRtsFrame`（`MacLayer.java:49-54`）：160 bit、序号沿用 DATA 帧。
    fn create_rts_frame(owner_id: &str, data: &MacFrame) -> MacFrame {
        MacFrame::new(FrameType::Rts, owner_id, data.receiver.clone(), 160, data.sequence)
    }

    /// `MacLayer.tick`（`MacLayer.java:56-81`）：仅 `IDLE` 且队列非空时启动一次 DIFS/退避。
    pub(super) fn tick_mac(&mut self, node_id: &str, current_time: f64) {
        let Some(node) = self.nodes.get(node_id) else { return };
        if node.mac_state != MacState::Idle || node.pending_data.is_empty() {
            return;
        }
        let data = node.pending_data.front().cloned().expect("non-empty");
        let phy_rate = node.state.radio.phy_rate_bps;
        let is_unicast = matches!(data.receiver, ReceiverSelector::Unicast(_));
        if is_unicast && data.size_bits > RTS_CTS_THRESHOLD_BITS {
            let rts = Self::create_rts_frame(node_id, &data);
            let tx_time = rts.size_bits as f64 / phy_rate;
            let response_time = RESPONSE_FRAME_SIZE_BITS / phy_rate;
            let margin = MIN_TIMEOUT_GUARD_SECS.max(TIMEOUT_GUARD_FRACTION * tx_time);
            let timeout = tx_time + SIFS_SECS + response_time + margin;
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.data_frame_in_progress = Some(data);
                node.processing_frame = Some(ProcessingMacFrame::new(rts, timeout, 0.0, false, false));
            }
            self.schedule_backoff(node_id, current_time, true);
            return;
        }
        let tx_time = data.size_bits as f64 / phy_rate;
        let response_time = RESPONSE_FRAME_SIZE_BITS / phy_rate;
        let margin = MIN_TIMEOUT_GUARD_SECS.max(TIMEOUT_GUARD_FRACTION * tx_time);
        let timeout = tx_time + SIFS_SECS + response_time + margin;
        let is_broadcast = !is_unicast;
        if let Some(node) = self.nodes.get_mut(node_id) {
            let data_frame = node.pending_data.front().cloned().expect("non-empty");
            node.data_frame_in_progress = Some(data);
            node.processing_frame =
                Some(ProcessingMacFrame::new(data_frame, 0.0, timeout, is_broadcast, false));
        }
        self.schedule_backoff(node_id, current_time, true);
    }

    /// `MacLayer.scheduleBackoff`（`MacLayer.java:205-221`）：重试耗尽 ⇒ 按 sequence 丢帧并清引用
    /// （源码不重置 `macState`）；否则按 CW 公式抽退避计数并进入 DIFS 等待。
    fn schedule_backoff(&mut self, node_id: &str, start_time: f64, is_start: bool) {
        let Some((retry_count, limit, seq)) = self
            .nodes
            .get(node_id)
            .and_then(|n| n.processing_frame.as_ref())
            .map(|pf| (pf.retry_count, pf.retry_limit(), pf.frame.sequence))
        else {
            return;
        };
        if retry_count >= limit {
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.pending_data.retain(|f| f.sequence != seq);
                node.data_frame_in_progress = None;
                node.processing_frame = None;
            }
            self.channel.counters.mac_dropped_retry += 1;
            return;
        }
        let cw = if is_start {
            CW_MIN
        } else {
            let shift = retry_count.min(20);
            (((CW_MIN as u64 + 1) << shift).saturating_sub(1)).min(CW_MAX as u64) as u32
        };
        let counter = self.next_int(cw + 1);
        if let Some(node) = self.nodes.get_mut(node_id) {
            if let Some(pf) = node.processing_frame.as_mut() {
                pf.current_cw = cw;
            }
            node.mac_state = MacState::DifsWait;
        }
        self.wait_difs(node_id, start_time, counter, 0.0);
    }

    /// `MacLayer.waitDIFS`（`MacLayer.java:223-239`）：逐 slot 累计到 DIFS；信道忙则每 slot 重试且
    /// `slotTimesForDifs` 归零。
    pub(super) fn wait_difs(
        &mut self,
        node_id: &str,
        current_time: f64,
        backoff_counter: u32,
        slot_times_for_difs: f64,
    ) {
        let (idle, nav_until) = self.channel_idle_and_nav(node_id, current_time);
        if idle {
            if slot_times_for_difs < DIFS_SECS - SLOT_TIME_SECS {
                let next = current_time + SLOT_TIME_SECS;
                let event = Event::MacDifs {
                    backoff_counter,
                    slot_times_for_difs: slot_times_for_difs + SLOT_TIME_SECS,
                };
                self.schedule_at(node_id, event, next);
            } else if slot_times_for_difs < DIFS_SECS {
                let next = current_time + DIFS_SECS - slot_times_for_difs;
                let event = Event::MacDifs {
                    backoff_counter,
                    slot_times_for_difs: slot_times_for_difs + SLOT_TIME_SECS,
                };
                self.schedule_at(node_id, event, next);
            } else {
                if let Some(node) = self.nodes.get_mut(node_id) {
                    node.mac_state = MacState::Backoff;
                }
                self.countdown_backoff(node_id, current_time, backoff_counter);
            }
        } else {
            self.note_defer(nav_until, current_time);
            let next = current_time + SLOT_TIME_SECS;
            let event = Event::MacDifs { backoff_counter, slot_times_for_difs: 0.0 };
            self.schedule_at(node_id, event, next);
        }
    }

    /// `MacLayer.countdownBackoff`（`MacLayer.java:241-287`）：空闲才递减；计数为 0 时发帧，
    /// 广播立即出队并清引用，非广播安排超时任务；忙则回 `DIFS_WAIT` 保留计数。
    fn countdown_backoff(&mut self, node_id: &str, current_time: f64, backoff_counter: u32) {
        let (idle, nav_until) = self.channel_idle_and_nav(node_id, current_time);
        if idle {
            if backoff_counter > 0 {
                let next = current_time + SLOT_TIME_SECS;
                self.schedule_at(
                    node_id,
                    Event::MacBackoff { backoff_counter: backoff_counter - 1 },
                    next,
                );
            } else {
                let Some(pf) = self.nodes.get(node_id).and_then(|n| n.processing_frame.clone())
                else {
                    return;
                };
                if let Some(node) = self.nodes.get_mut(node_id) {
                    node.mac_state = MacState::Transmitting;
                }
                let sent = self.send_frame(node_id, current_time, pf.frame.clone());
                if !pf.is_data_broadcast {
                    if sent {
                        let timeout = current_time + pf.timeout_duration();
                        self.schedule_at(
                            node_id,
                            Event::MacTimeout { cts_path: false },
                            timeout,
                        );
                    }
                } else if let Some(node) = self.nodes.get_mut(node_id) {
                    if !node.pending_data.is_empty() {
                        node.pending_data.pop_front();
                    }
                    node.data_frame_in_progress = None;
                    node.processing_frame = None;
                }
            }
        } else {
            self.note_defer(nav_until, current_time);
            let next = current_time + SLOT_TIME_SECS;
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.mac_state = MacState::DifsWait;
            }
            let event = Event::MacDifs { backoff_counter, slot_times_for_difs: 0.0 };
            self.schedule_at(node_id, event, next);
        }
    }

    /// `countdownBackoff` 续拍回调（`MacLayer.java:245-251`）：`processingFrame == null ⇒ IDLE`。
    pub(super) fn mac_backoff_continue(&mut self, node_id: &str, time: f64, backoff_counter: u32) {
        let Some(node) = self.nodes.get(node_id) else { return };
        if node.processing_frame.is_none() {
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.mac_state = MacState::Idle;
            }
            return;
        }
        self.countdown_backoff(node_id, time, backoff_counter);
    }

    /// MAC 发送超时任务（`MacLayer.java:185-193` 的 CTS 路径 / `:262-273` 的 RTS、DATA 路径）。
    pub(super) fn mac_on_timeout(&mut self, node_id: &str, time: f64, cts_path: bool) {
        let Some(node) = self.nodes.get(node_id) else { return };
        let has_pf = node.processing_frame.is_some();
        if cts_path {
            if !has_pf {
                if let Some(node) = self.nodes.get_mut(node_id) {
                    node.mac_state = MacState::Idle;
                }
                return;
            }
            if node.mac_state == MacState::WaitAck {
                let data = node.data_frame_in_progress.clone();
                if let (Some(data), Some(node)) = (data, self.nodes.get_mut(node_id)) {
                    if let Some(pf) = node.processing_frame.as_mut() {
                        pf.is_cts_received = false;
                        pf.frame = Self::create_rts_frame(node_id, &data);
                    }
                }
                self.schedule_backoff(node_id, time, false);
            }
            return;
        }
        let Some(pf) = node.processing_frame.as_ref() else { return };
        let frame_type = pf.frame.frame_type;
        let state = node.mac_state;
        let retry = (frame_type == FrameType::Rts && state == MacState::WaitCts)
            || (frame_type == FrameType::Data && state == MacState::WaitAck);
        if retry {
            if let Some(node) = self.nodes.get_mut(node_id) {
                if let Some(pf) = node.processing_frame.as_mut() {
                    pf.retry_count += 1;
                }
            }
            self.schedule_backoff(node_id, time, false);
        }
    }

    /// SIFS 到点发 ACK/CTS（`MacLayer.java:112-117,148-153`）：先置 `TRANSMITTING` 再 `phy.send`。
    pub(super) fn mac_send_after_sifs(&mut self, node_id: &str, time: f64, frame: MacFrame) {
        if let Some(node) = self.nodes.get_mut(node_id) {
            node.mac_state = MacState::Transmitting;
        }
        self.send_frame(node_id, time, frame);
    }

    /// CTS 到达后 SIFS 到点发 DATA 并安排 ACK 超时（`MacLayer.java:175-194`）。
    pub(super) fn mac_send_data_after_cts(&mut self, node_id: &str, time: f64) {
        if let Some(node) = self.nodes.get_mut(node_id) {
            node.mac_state = MacState::Transmitting;
        }
        let Some(pf) = self.nodes.get(node_id).and_then(|n| n.processing_frame.clone()) else {
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.mac_state = MacState::Idle;
            }
            return;
        };
        let timeout = time + pf.data_timeout_duration;
        if self.send_frame(node_id, time, pf.frame.clone()) {
            self.schedule_at(node_id, Event::MacTimeout { cts_path: true }, timeout);
        }
    }

    /// `MacLayer.isChannelIdle`（`MacLayer.java:328-332`）：物理载波空闲 + 不在收发 + `time >= navTable`。
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn is_channel_idle(&mut self, node_id: &str, time: f64) -> bool {
        self.channel_idle_and_nav(node_id, time).0
    }

    /// 同 [`Self::is_channel_idle`]，同时返回节点 NAV 到期时刻（调用方已读节点表，避免重复查表）。
    fn channel_idle_and_nav(&mut self, node_id: &str, time: f64) -> (bool, f64) {
        let Some((receiving, transmitting, nav, state)) = self.nodes.get(node_id).map(|n| {
            (
                n.receiving.is_some(),
                n.is_transmitting,
                n.nav_table.get(CHANNEL_ID).copied().unwrap_or(0.0),
                n.state,
            )
        }) else {
            return (false, 0.0);
        };
        let phy_idle = self.is_physical_carrier_idle_state(node_id, state, time)
            && !receiving
            && !transmitting;
        (phy_idle && time >= nav, nav)
    }

    /// `MacLayer.onReceive`（`MacLayer.java:83-104`）：按帧类型分派。
    pub(super) fn mac_on_receive(&mut self, node_id: &str, frame: &MacFrame, processing_time: f64) {
        match frame.frame_type {
            FrameType::Data => self.handle_data_frame(node_id, frame, processing_time),
            FrameType::Ack => self.handle_ack_frame(node_id, frame, processing_time),
            FrameType::Rts => self.handle_rts_frame(node_id, frame, processing_time),
            FrameType::Cts => self.handle_cts_frame(node_id, frame, processing_time),
        }
    }

    /// `MacLayer.handleDataFrame`（`:106-123`）：单播 DATA ⇒ `SIFS_WAIT` 并 SIFS 后回 ACK；
    /// 网络层交付经 `channel::on_mac_receive` 的观察面。
    pub(super) fn handle_data_frame(&mut self, node_id: &str, frame: &MacFrame, processing_time: f64) {
        if !frame.receiver.receives(&frame.sender_id, node_id) {
            return;
        }
        if matches!(frame.receiver, ReceiverSelector::Unicast(_)) {
            // 源码 `new MacFrame(owner, Unicast(frame.getSender()), ACK, null, 160)` 未设 sequence
            // ⇒ ACK sequence = 0（`MacLayer.java:110`）；仅首帧（seq 0）能通过发送端 seq 匹配。
            let ack = MacFrame::new(
                FrameType::Ack,
                node_id,
                ReceiverSelector::Unicast(frame.sender_id.clone()),
                160,
                0,
            );
            let send_ack_time = processing_time + SIFS_SECS;
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.mac_state = MacState::SifsWait;
            }
            self.schedule_at(node_id, Event::MacSendAck { frame: ack }, send_ack_time);
        }
        // `MacLayer.handleDataFrame:119-121`：`frame.getPacket() != null ⇒ networkLayer.handleIncoming`。
        self.network_handle_incoming(node_id, frame, processing_time);
    }

    /// `MacLayer.handleAckFrame`（`:125-140`）。
    fn handle_ack_frame(&mut self, node_id: &str, frame: &MacFrame, processing_time: f64) {
        let Some(node) = self.nodes.get(node_id) else { return };
        let Some(data) = node.data_frame_in_progress.as_ref() else { return };
        if !(frame.receiver.receives(&frame.sender_id, node_id)
            && node.mac_state == MacState::WaitAck
            && data.sequence == frame.sequence)
        {
            return;
        }
        if node.processing_frame.is_none() {
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.mac_state = MacState::Idle;
            }
            return;
        }
        if let Some(node) = self.nodes.get_mut(node_id) {
            if !node.pending_data.is_empty() {
                node.pending_data.pop_front();
            }
            node.data_frame_in_progress = None;
            node.processing_frame = None;
            node.mac_state = MacState::Idle;
        }
        self.tick_mac(node_id, processing_time);
    }

    /// `MacLayer.handleRtsFrame`（`:142-155`）：IDLE 且是接收者 ⇒ `SIFS_WAIT` 并 SIFS 后回 CTS。
    fn handle_rts_frame(&mut self, node_id: &str, frame: &MacFrame, processing_time: f64) {
        let Some(node) = self.nodes.get(node_id) else { return };
        if !(frame.receiver.receives(&frame.sender_id, node_id) && node.mac_state == MacState::Idle) {
            return;
        }
        let cts = MacFrame::new(
            FrameType::Cts,
            node_id,
            ReceiverSelector::Unicast(frame.sender_id.clone()),
            160,
            frame.sequence,
        );
        let send_cts_time = processing_time + SIFS_SECS;
        if let Some(node) = self.nodes.get_mut(node_id) {
            node.mac_state = MacState::SifsWait;
        }
        self.schedule_at(node_id, Event::MacSendCts { frame: cts }, send_cts_time);
    }

    /// `MacLayer.handleCtsFrame`（`:157-196`）：切到 DATA、重置重试/CW、SIFS 后发 DATA 并安排 ACK 超时。
    fn handle_cts_frame(&mut self, node_id: &str, frame: &MacFrame, processing_time: f64) {
        let Some(node) = self.nodes.get(node_id) else { return };
        let Some(pf) = node.processing_frame.as_ref() else { return };
        if !(frame.sequence == pf.frame.sequence
            && frame.receiver.receives(&frame.sender_id, node_id)
            && node.mac_state == MacState::WaitCts)
        {
            return;
        }
        let Some(data) = node.data_frame_in_progress.clone() else {
            if let Some(node) = self.nodes.get_mut(node_id) {
                node.mac_state = MacState::Idle;
            }
            return;
        };
        let phy_rate = node.state.radio.phy_rate_bps;
        let tx_time = data.size_bits as f64 / phy_rate;
        let response_time = RESPONSE_FRAME_SIZE_BITS / phy_rate;
        let margin = MIN_TIMEOUT_GUARD_SECS.max(TIMEOUT_GUARD_FRACTION * tx_time);
        let timeout = tx_time + SIFS_SECS + response_time + margin;
        let send_data_time = processing_time + SIFS_SECS;
        if let Some(node) = self.nodes.get_mut(node_id) {
            if let Some(pf) = node.processing_frame.as_mut() {
                pf.frame = data;
                if !pf.is_cts_received {
                    pf.is_cts_received = true;
                    pf.retry_count = 0;
                    pf.current_cw = CW_MIN;
                }
                pf.data_timeout_duration = timeout;
            }
            node.mac_state = MacState::SifsWait;
        }
        self.schedule_at(node_id, Event::MacSendData, send_data_time);
    }

    /// `MacLayer.phyChangeState`（`:289-326`）：由 `channel.rs::on_tx_end` 在发送结束时回调。
    pub(super) fn mac_phy_change_state(&mut self, node_id: &str, frame: &MacFrame, current_time: f64) {
        if !self.nodes.contains_key(node_id) {
            return;
        }
        match frame.frame_type {
            FrameType::Rts => {
                if let Some(node) = self.nodes.get_mut(node_id) {
                    node.mac_state = MacState::WaitCts;
                }
            }
            FrameType::Data => {
                if !matches!(frame.receiver, ReceiverSelector::Unicast(_)) {
                    let should_pop = {
                        let node = &self.nodes[node_id];
                        node.data_frame_in_progress.is_some()
                            && node.pending_data.front().is_some_and(|front| {
                                node.data_frame_in_progress.as_ref().is_some_and(|d| front == d)
                            })
                    };
                    if let Some(node) = self.nodes.get_mut(node_id) {
                        node.mac_state = MacState::Idle;
                        if should_pop {
                            node.pending_data.pop_front();
                        }
                        node.data_frame_in_progress = None;
                        node.processing_frame = None;
                    }
                    self.tick_mac(node_id, current_time);
                } else if let Some(node) = self.nodes.get_mut(node_id) {
                    node.mac_state = MacState::WaitAck;
                }
            }
            FrameType::Ack | FrameType::Cts => {
                if let Some(node) = self.nodes.get_mut(node_id) {
                    node.mac_state = MacState::Idle;
                }
            }
        }
    }
}
