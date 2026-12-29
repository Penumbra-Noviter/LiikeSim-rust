//! M3 应用层交付与 `Simulator` 接线：
//! BSM/VSL 入队、网络层去重交付、`Simulator::sync_wireless_mac_nodes` /
//! `advance_wireless_mac_events` / `phy_mac_stats`。

use std::collections::BTreeMap;

use super::channel::{AppContent, FrameType, MacFrame, NodeState, ReceiverSelector, noise_floor_mw};
use super::super::wireless::{BSM_FRAME_BITS, vsl_frame_bits};
use super::{AppAction, BsmSnapshot, NodeKind, PhyMacStats, WirelessMacControl};
use crate::sim::{Bsm, Simulator};

impl WirelessMacControl {
    /// `MacLayer.enqueueDataFrame`（`MacLayer.java:41-47`）：分配节点序号、构造 DATA 帧并追加到队列。
    /// 仅测试驱动（生产直接调 `enqueue_app_frame`），故保留过渡 `allow`。
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn enqueue_data_frame(
        &mut self,
        node_id: &str,
        receiver: ReceiverSelector,
        size_bits: u32,
    ) -> Option<u32> {
        self.enqueue_app_frame(node_id, receiver, size_bits, None)
    }

    /// `NetworkLayer.broadcastPacket → MacLayer.enqueueDataFrame`：分配节点序号、构造 DATA 帧、
    /// 附应用载荷并入队；`enqueued` 计数 +1。
    fn enqueue_app_frame(
        &mut self,
        node_id: &str,
        receiver: ReceiverSelector,
        size_bits: u32,
        payload: Option<AppContent>,
    ) -> Option<u32> {
        let node = self.nodes.get_mut(node_id)?;
        let seq = node.sequence_counter;
        node.sequence_counter = node.sequence_counter.wrapping_add(1);
        let mut frame = MacFrame::new(FrameType::Data, node_id, receiver, size_bits, seq);
        frame.payload = payload.map(std::sync::Arc::new);
        node.pending_data.push_back(frame);
        self.channel.counters.enqueued += 1;
        Some(seq)
    }

    /// OBU 10 Hz 回调：先 `checkAndClearExpiredVsl`（出区且持限速时记一次清出动作），再
    /// `BSMMessage.sendBSMMessage` 入队广播帧（1872 bit = `BSM_FRAME_BITS`；负载字段取本步快照）。
    pub(super) fn emit_obu_bsm(&mut self, node_id: &str, time: f64) {
        let Some(snap) = self.bsm_snapshots.get(node_id).cloned() else { return };
        let Some(state) = self.nodes.get(node_id).map(|node| node.state) else { return };
        if !snap.in_vsl_zone && snap.has_vsl_limit {
            self.app_actions.push(AppAction::CheckClearVsl { vehicle_id: node_id.to_string() });
        }
        let bsm = Bsm {
            sequence: 0,
            vehicle_id: node_id.to_string(),
            generation_time: time,
            receive_time: time,
            x: state.x,
            y: state.y,
            speed_ms: snap.speed_ms,
            vx: state.vx,
            vy: state.vy,
            heading: snap.heading,
            accel: snap.accel,
        };
        self.enqueue_app_frame(
            node_id,
            ReceiverSelector::Broadcast,
            BSM_FRAME_BITS as u32,
            Some(AppContent::Bsm(bsm)),
        );
    }

    /// RSU 1 Hz 回调（`RSUAppLayer.updateAndBroadcastVsl:122-131`）：目标限速存在且 VSL 有效区
    /// 非空才入队一帧广播（帧长 = `vsl_frame_bits(target)`）；同时记录入队记账动作。
    pub(super) fn emit_rsu_vsl(&mut self, node_id: &str, time: f64) {
        if self.nodes.get(node_id).map(|n| n.kind) != Some(NodeKind::Rsu) {
            return;
        }
        let Some(target_kmh) = self.rsu_target_kmh else { return };
        if !self.rsu_vsl_zone_present {
            return;
        }
        let bits = vsl_frame_bits(target_kmh) as u32;
        if self
            .enqueue_app_frame(
                node_id,
                ReceiverSelector::Broadcast,
                bits,
                Some(AppContent::Vsl { limit_kmh: target_kmh }),
            )
            .is_some()
        {
            self.app_actions.push(AppAction::RsuBroadcast { time, kmh: target_kmh });
        }
    }

    /// `NetworkLayer.handleIncoming`（`NetworkLayer.java:82-106`）：`seenPackets` 以 `(src, seq)`
    /// 去重（`src` 不存在首见接收；已有且 `max >= seq` 丢弃）；通过后按节点类别交付应用层。
    pub(super) fn network_handle_incoming(&mut self, node_id: &str, frame: &MacFrame, time: f64) {
        let Some(node) = self.nodes.get_mut(node_id) else { return };
        if node.seen_packets.get(&frame.sender_id).is_some_and(|&max| max >= frame.sequence) {
            return;
        }
        node.seen_packets.insert(frame.sender_id.clone(), frame.sequence);
        let kind = node.kind;
        let Some(payload) = frame.payload.as_deref() else { return };
        match (kind, payload) {
            (NodeKind::Rsu, AppContent::Bsm(bsm)) => {
                let mut bsm = bsm.clone();
                bsm.receive_time = time;
                self.channel.counters.rx_delivered_rsu_bsm += 1;
                self.app_actions.push(AppAction::DeliverBsm(bsm));
            }
            (NodeKind::Obu, AppContent::Vsl { limit_kmh }) => {
                self.channel.counters.rx_delivered_obu_vsl += 1;
                self.app_actions.push(AppAction::DeliverVsl {
                    vehicle_id: node_id.to_string(),
                    limit_kmh: *limit_kmh,
                });
            }
            _ => {}
        }
    }
}

impl Simulator {
    /// 每交通步同步无线节点集（`NodeV2XRegistry.syncFromDirector:26-70`）：
    /// 在网且 `params.load_obu` 的车辆（按 id 字典序）→ OBU 节点；启用的 RSU → RSU 节点
    /// （id = `RSU_<rsuNo>`，追加在 OBU 之后，与 Java 的 OBU 遍历 → RSU 遍历同序）。
    pub(in crate::sim) fn sync_wireless_mac_nodes(&mut self) {
        let mut active: Vec<(String, NodeKind)> = self
            .vehicles
            .iter()
            .filter(|(_, v)| v.params.load_obu)
            .map(|(id, _)| (id.clone(), NodeKind::Obu))
            .collect();
        active.sort_by(|a, b| a.0.cmp(&b.0));
        if let Some(rsu) = self.net.rsu.as_ref().filter(|r| r.enabled) {
            active.push((format!("RSU_{}", rsu.rsu_no), NodeKind::Rsu));
        }
        // 位置/速度/无线电快照：OBU 取当前车辆样本（`x_y`/`heading_radian`/`speed`），
        // RSU 静止（vx = vy = 0，`Node.java:10-11` 默认 0）。节点先 sync（注销/新代次）再写状态。
        let mut states: Vec<(String, NodeState)> = Vec::with_capacity(active.len());
        for (id, kind) in &active {
            match kind {
                NodeKind::Obu => {
                    let Some(sample) = self.vehicle_sample(id) else { continue };
                    let (x, y) = sample.x_y();
                    let heading = sample.heading_radian();
                    let speed = sample.vehicle.speed;
                    let obu_radio = sample.vehicle.params.obu_radio;
                    states.push((
                        id.clone(),
                        NodeState {
                            x,
                            y,
                            vx: speed * heading.cos(),
                            vy: speed * heading.sin(),
                            radio: obu_radio,
                            noise_floor_mw: noise_floor_mw(obu_radio.noise_floor_dbm),
                        },
                    ));
                }
                NodeKind::Rsu => {
                    let Some(rsu) = self.net.rsu.as_ref().filter(|r| r.enabled) else { continue };
                    states.push((
                        id.clone(),
                        NodeState {
                            x: rsu.x,
                            y: rsu.y,
                            vx: 0.0,
                            vy: 0.0,
                            radio: rsu.radio,
                            noise_floor_mw: noise_floor_mw(rsu.radio.noise_floor_dbm),
                        },
                    ));
                }
            }
        }
        let now = self.current_time();
        let end_time = self.net.end_time;
        self.wireless_mac.sync(&active, now, end_time);
        for (id, state) in states {
            self.wireless_mac.update_node_state(&id, state);
        }
        // 每步重建 OBU 应用快照（BSM 负载 / 区位置 / 限速状态）与 RSU 广播参数；
        // 车流观测在步初固定，步内事件循环只读快照。
        let mut snapshots: BTreeMap<String, BsmSnapshot> = BTreeMap::new();
        for (id, kind) in &active {
            if *kind != NodeKind::Obu {
                continue;
            }
            let (zone, has_limit) = match self.vehicles.get(id) {
                Some(v) => (
                    self.in_vsl_zone(v.edge, v.pos),
                    self.vsl.has_phy_vsl_limit(id),
                ),
                None => continue,
            };
            let Some(sample) = self.vehicle_sample(id) else { continue };
            let heading = sample.heading_radian();
            let speed = sample.vehicle.speed;
            snapshots.insert(
                id.clone(),
                BsmSnapshot {
                    speed_ms: speed,
                    heading,
                    accel: sample.vehicle.accel,
                    in_vsl_zone: zone,
                    has_vsl_limit: has_limit,
                },
            );
        }
        self.wireless_mac.bsm_snapshots = snapshots;
        self.wireless_mac.rsu_target_kmh = self.vsl.rsu_speed_limit_kmh;
        self.wireless_mac.rsu_vsl_zone_present = self.vsl.has_zone();
        // 车辆退出（离网或不再装 OBU）⇒ 丢弃逐车 VSL 状态；共享车型上限不主动 clear（原版 deactivate）。
        let vehicles = &self.vehicles;
        self.vsl.retain_phy_vsl(|id| vehicles.get(id).is_some_and(|v| v.params.load_obu));
    }

    /// 推进 `phy_mac` 事件时钟到本步 deadline（`current_time() + dt`，与 `flush_wireless` 同口径）。
    /// 事件循环产生的应用层动作在排空后按入队顺序执行（到达序 = 事件派发序）。
    pub(in crate::sim) fn advance_wireless_mac_events(&mut self) {
        let deadline = self.current_time() + self.dt;
        let end_time = self.net.end_time;
        self.wireless_mac.advance_to(deadline, end_time);
        let actions = std::mem::take(&mut self.wireless_mac.app_actions);
        for action in actions {
            match action {
                AppAction::DeliverBsm(bsm) => self.deliver_bsm(bsm),
                AppAction::DeliverVsl { vehicle_id, limit_kmh } => {
                    self.deliver_vsl_message(&vehicle_id, limit_kmh);
                }
                AppAction::CheckClearVsl { vehicle_id } => {
                    self.check_and_clear_expired_vsl(&vehicle_id);
                }
                AppAction::RsuBroadcast { time, kmh } => {
                    self.vsl.record_broadcast(time, kmh);
                }
            }
        }
    }

    /// `phy_mac` 只读统计面（`None` = 非 `phy_mac` 模式；读取不改变任何输出）。
    pub fn phy_mac_stats(&self) -> Option<PhyMacStats> {
        self.wireless_mac.stats()
    }
}
