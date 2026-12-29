    use super::channel::{
        CHANNEL_ID, DIFS_SECS, FrameType, NodeState, ReceiverSelector, SIFS_SECS, SLOT_TIME_SECS,
    };
    use super::*;
    use crate::network::RadioConfig;
    use crate::sim::wireless::{DEFAULT_WIRELESS_SEED, SPEED_OF_LIGHT_MPS, WirelessMode};

    fn advance_until(
        c: &mut WirelessMacControl,
        mut predicate: impl FnMut(&WirelessMacControl) -> bool,
    ) -> bool {
        for _ in 0..1000 {
            if predicate(c) {
                return true;
            }
            let Some(next) = c.events.peek().map(|e| e.time.0) else {
                return predicate(c);
            };
            c.advance_to(next + 1e-12, 0.0);
        }
        false
    }

    #[test]
    fn data_retry_after_lost_ack_succeeds() {
        // 首次 DATA 的 ACK 因 A 暂时不可闻而丢失；超时重试后恢复 A 的接收，重试帧成功完成。
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, deaf_radio())),
                ("B", NodeKind::Obu, state(10.0, 0.0, strong_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 800);
        c.tick_mac("A", 0.0);
        let retry_waiting = advance_until(&mut c, |c| {
            c.nodes["A"].mac_state == MacState::DifsWait
                && c.nodes["A"]
                    .processing_frame
                    .as_ref()
                    .is_some_and(|pf| pf.retry_count == 1)
        });
        assert!(retry_waiting, "必须观察到首次 ACK 丢失后的重试等待态");
        assert_eq!(c.channel.counters.tx_started, 2, "首次 DATA + B 的 ACK 都已发送");
        c.update_node_state("A", state(0.0, 0.0, strong_radio()));
        c.advance_to(1.0, 0.0);
        let a = &c.nodes["A"];
        assert!(a.pending_data.is_empty(), "重试成功后队列清空");
        assert!(a.processing_frame.is_none(), "重试成功后无在途尝试");
        assert_eq!(a.mac_state, MacState::Idle, "ACK 到达后回到 IDLE");
        assert_eq!(
            a.last_delivery.as_ref().expect("ACK delivery").frame.frame_type,
            FrameType::Ack,
            "A 最终收到 ACK"
        );
        assert_eq!(c.channel.counters.mac_dropped_retry, 0, "不得重试耗尽");
        assert_eq!(c.channel.counters.tx_started, 4, "首次 DATA/ACK + 重试 DATA/ACK");
        assert_eq!(c.nodes["B"].rx_delivered, 2, "B 两次收到 DATA");
    }

    #[test]
    fn rts_retry_after_lost_cts_succeeds() {
        // >1500 bit 单播走 RTS/CTS；首次 RTS 因 B 暂时不可闻而没有 CTS，恢复后重试完成整条握手。
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, strong_radio())),
                ("B", NodeKind::Obu, state(10.0, 0.0, deaf_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 2000);
        c.tick_mac("A", 0.0);
        let retry_waiting = advance_until(&mut c, |c| {
            c.nodes["A"].mac_state == MacState::DifsWait
                && c.nodes["A"]
                    .processing_frame
                    .as_ref()
                    .is_some_and(|pf| pf.retry_count == 1)
        });
        assert!(retry_waiting, "必须观察到首次 RTS 超时后的重试等待态");
        assert_eq!(c.channel.counters.tx_started, 1, "只发出了首次 RTS（B 未收到 ⇒ 无 CTS）");
        c.update_node_state("B", state(10.0, 0.0, strong_radio()));
        c.advance_to(1.0, 0.0);
        let a = &c.nodes["A"];
        assert!(a.pending_data.is_empty(), "重试握手成功后队列清空");
        assert!(a.processing_frame.is_none());
        assert_eq!(a.mac_state, MacState::Idle);
        assert_eq!(
            a.last_delivery.as_ref().expect("ACK delivery").frame.frame_type,
            FrameType::Ack
        );
        assert_eq!(c.channel.counters.mac_dropped_retry, 0);
        assert_eq!(c.channel.counters.tx_started, 5, "两次 RTS + CTS + DATA + ACK");
        assert_eq!(c.nodes["B"].rx_delivered, 2, "B 收到重试 RTS 与 DATA");
    }


    fn strong_radio() -> RadioConfig {
        RadioConfig {
            tx_power_dbm: 100.0,
            sensitivity_dbm: -1000.0,
            min_sir_db: -1000.0,
            noise_floor_dbm: -100.0,
            phy_rate_bps: 6.0e6,
            interference_distance_m: 200.0,
        }
    }

    fn deaf_radio() -> RadioConfig {
        RadioConfig { tx_power_dbm: 100.0, sensitivity_dbm: 1000.0, ..strong_radio() }
    }

    fn state(x: f64, y: f64, radio: RadioConfig) -> NodeState {
        NodeState {
            x, y, vx: 0.0, vy: 0.0, radio,
            noise_floor_mw: super::channel::noise_floor_mw(radio.noise_floor_dbm),
        }
    }

    fn control_with(nodes: &[(&str, NodeKind, NodeState)], seed: u64) -> WirelessMacControl {
        let mut c = WirelessMacControl::new(WirelessMode::PhyMac, seed);
        let active: Vec<(String, NodeKind)> =
            nodes.iter().map(|(id, kind, _)| (id.to_string(), *kind)).collect();
        c.sync(&active, 0.0, 0.0);
        for (id, _, st) in nodes {
            c.update_node_state(id, *st);
        }
        c
    }

    fn enqueue(c: &mut WirelessMacControl, sender: &str, receiver: ReceiverSelector, size_bits: u32) -> u32 {
        c.enqueue_data_frame(sender, receiver, size_bits).expect("registered node")
    }

    fn two_nodes() -> WirelessMacControl {
        control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, strong_radio())),
                ("B", NodeKind::Obu, state(10.0, 0.0, strong_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        )
    }

    fn trace_times(c: &WirelessMacControl, node: &str, kind: EventKind) -> Vec<f64> {
        c.trace.iter().filter(|(_, id, k)| id == node && *k == kind).map(|(t, _, _)| *t).collect()
    }

    #[test]
    fn enqueue_assigns_sequence_and_tick_is_noop_when_empty_or_busy() {
        let mut c = control_with(&[("A", NodeKind::Obu, state(0.0, 0.0, strong_radio()))], 7);
        c.tick_mac("A", 0.0);
        assert_eq!(c.nodes["A"].mac_state, MacState::Idle);
        assert!(c.events.is_empty());
        assert_eq!(enqueue(&mut c, "A", ReceiverSelector::Broadcast, 1872), 0);
        assert_eq!(enqueue(&mut c, "A", ReceiverSelector::Broadcast, 1872), 1);
        assert_eq!(c.nodes["A"].sequence_counter, 2);
        assert_eq!(c.nodes["A"].pending_data.len(), 2);
        let first = c.nodes["A"].pending_data.front().expect("queued");
        assert_eq!(first.frame_type, FrameType::Data);
        assert_eq!(first.sender_id, "A");
        assert_eq!(first.size_bits, 1872);
        let expected = 1872.0 / 6.0e6 + SIFS_SECS + 896.0 / 6.0e6;
        assert!((first.duration - expected).abs() < 1e-15, "帧 duration 固定 6e6 口径");
        c.tick_mac("A", 0.0);
        assert_eq!(c.nodes["A"].mac_state, MacState::DifsWait);
        let events_after_first = c.events.len();
        c.tick_mac("A", 0.0);
        assert_eq!(c.events.len(), events_after_first, "非 IDLE 时 tick 不得重启退避");
        assert_eq!(c.nodes["A"].processing_frame.as_ref().expect("pf").current_cw, CW_MIN);
    }

    #[test]
    fn broadcast_transmits_after_difs_plus_backoff_then_returns_idle() {
        let mut c = two_nodes();
        enqueue(&mut c, "A", ReceiverSelector::Broadcast, 1872);
        c.tick_mac("A", 0.0);
        let counter = c
            .events
            .iter()
            .find_map(|e| match &e.event {
                Event::MacDifs { backoff_counter, .. } => Some(*backoff_counter),
                _ => None,
            })
            .expect("首个 MacDifs 事件带退避计数");
        c.advance_to(0.01, 0.0);
        let tx = trace_times(&c, "A", EventKind::TxStart);
        assert_eq!(tx.len(), 1, "一条广播只发一次");
        let expected_tx = DIFS_SECS + counter as f64 * SLOT_TIME_SECS;
        assert!((tx[0] - expected_tx).abs() < 1e-12, "发送时刻 = DIFS + counter*slot：{} vs {expected_tx}", tx[0]);
        let a = &c.nodes["A"];
        assert_eq!(a.mac_state, MacState::Idle);
        assert!(a.pending_data.is_empty());
        assert!(a.data_frame_in_progress.is_none());
        assert!(a.processing_frame.is_none());
        assert_eq!(c.channel.counters.tx_started, 1, "广播无 ACK ⇒ 只发 DATA");
        assert_eq!(c.nodes["B"].rx_delivered, 1);
        let d = c.nodes["B"].last_delivery.as_ref().expect("delivery");
        assert_eq!(d.frame.frame_type, FrameType::Data);
        assert_eq!(d.frame.receiver, ReceiverSelector::Broadcast);
        assert_eq!(d.frame.sequence, 0);
    }

    #[test]
    fn unicast_small_data_direct_and_ack_completes() {
        let mut c = two_nodes();
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 800);
        c.tick_mac("A", 0.0);
        c.advance_to(0.01, 0.0);
        assert_eq!(c.channel.counters.tx_started, 2, "≤1500 bit 单播：DATA + ACK，无 RTS/CTS");
        let a = &c.nodes["A"];
        assert_eq!(a.mac_state, MacState::Idle);
        assert!(a.pending_data.is_empty());
        assert!(a.data_frame_in_progress.is_none());
        assert!(a.processing_frame.is_none());
        assert_eq!(a.last_delivery.as_ref().expect("ACK").frame.frame_type, FrameType::Ack);
        assert_eq!(c.nodes["B"].last_delivery.as_ref().expect("DATA").frame.frame_type, FrameType::Data);
        assert_eq!(c.nodes["B"].mac_state, MacState::Idle);
    }

    #[test]
    fn unicast_large_data_uses_rts_cts_ack_handshake() {
        let mut c = two_nodes();
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 2000);
        c.tick_mac("A", 0.0);
        c.advance_to(0.01, 0.0);
        assert_eq!(c.channel.counters.tx_started, 4, ">1500 bit 单播：RTS + CTS + DATA + ACK");
        let a = &c.nodes["A"];
        assert_eq!(a.mac_state, MacState::Idle);
        assert!(a.pending_data.is_empty());
        assert!(a.data_frame_in_progress.is_none());
        assert!(a.processing_frame.is_none());
        assert_eq!(a.last_delivery.as_ref().expect("ACK").frame.frame_type, FrameType::Ack);
        assert_eq!(c.nodes["B"].last_delivery.as_ref().expect("DATA").frame.frame_type, FrameType::Data);
        assert_eq!(c.nodes["B"].mac_state, MacState::Idle);
        // A 收到 CTS 与 ACK 两帧；B 收到 RTS 与 DATA 两帧。
        assert_eq!(a.rx_delivered, 2);
        assert_eq!(c.nodes["B"].rx_delivered, 2);
    }

    #[test]
    fn rts_threshold_is_strictly_greater_than_1500_bits() {
        for (size_bits, expect_tx) in [(1500u32, 2u64), (1501u32, 4u64)] {
            let mut c = two_nodes();
            enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), size_bits);
            c.tick_mac("A", 0.0);
            c.advance_to(0.01, 0.0);
            assert_eq!(c.channel.counters.tx_started, expect_tx, "size_bits={size_bits}");
        }
    }

    #[test]
    fn nav_busy_delays_difs_and_backoff_starts_only_after_idle() {
        let mut c = control_with(&[("A", NodeKind::Obu, state(0.0, 0.0, strong_radio()))], 3);
        c.nodes.get_mut("A").unwrap().nav_table.insert(CHANNEL_ID.to_string(), 0.0005);
        assert!(!c.is_channel_idle("A", 0.0));
        assert!(c.is_channel_idle("A", 0.0005), "time >= nav 即空闲（>= 边界）");
        enqueue(&mut c, "A", ReceiverSelector::Broadcast, 1872);
        c.tick_mac("A", 0.0);
        let counter = c
            .events
            .iter()
            .find_map(|e| match &e.event {
                Event::MacDifs { backoff_counter, .. } => Some(*backoff_counter),
                _ => None,
            })
            .expect("Difs");
        c.advance_to(0.01, 0.0);
        let tx = trace_times(&c, "A", EventKind::TxStart);
        assert_eq!(tx.len(), 1);
        let lower = 0.0005 + DIFS_SECS + counter as f64 * SLOT_TIME_SECS - 1e-12;
        assert!(tx[0] >= lower, "NAV 未到期不得发送：{} < {lower}", tx[0]);
        assert!(tx[0] <= lower + SLOT_TIME_SECS + 1e-12, "NAV 到期后应尽快启动 DIFS：{}", tx[0]);
    }

    #[test]
    fn retry_exhaustion_drops_unicast_data_after_four_attempts() {
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, strong_radio())),
                ("B", NodeKind::Obu, state(500.0, 0.0, deaf_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 800);
        c.tick_mac("A", 0.0);
        c.advance_to(1.0, 1.0);
        assert_eq!(c.channel.counters.tx_started, 4, "初始 + 3 次重试后耗尽（DATA 上限 4）");
        assert_eq!(c.channel.counters.mac_dropped_retry, 1);
        let a = &c.nodes["A"];
        assert!(a.pending_data.is_empty(), "按 sequence 从 pending 移除");
        assert!(a.data_frame_in_progress.is_none());
        assert!(a.processing_frame.is_none());
        // 源码 `scheduleBackoff` 耗尽分支不重置 macState（MacLayer.java:205-211）。
        assert_eq!(a.mac_state, MacState::WaitAck);
        assert_eq!(c.nodes["B"].rx_delivered, 0);
    }

    #[test]
    fn rts_timeout_retries_and_drops_at_data_limit_source_quirk() {
        // 源码 tick 恒传 needRtsCts=false ⇒ RTS 重试也按 DATA 上限 4（MacLayer.java:71,377-382）。
        let mut c = control_with(
            &[
                ("A", NodeKind::Obu, state(0.0, 0.0, strong_radio())),
                ("B", NodeKind::Obu, state(500.0, 0.0, deaf_radio())),
            ],
            DEFAULT_WIRELESS_SEED,
        );
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 2000);
        c.tick_mac("A", 0.0);
        c.advance_to(1.0, 1.0);
        assert_eq!(c.channel.counters.tx_started, 4, "4 次 RTS 尝试后丢弃（DATA 上限 4，非 RTS 7）");
        assert_eq!(c.channel.counters.mac_dropped_retry, 1);
        let a = &c.nodes["A"];
        assert!(a.pending_data.is_empty());
        assert!(a.processing_frame.is_none());
        assert_eq!(a.mac_state, MacState::WaitCts, "源码耗尽分支不重置 macState");
    }

    #[test]
    fn ack_timeout_after_cts_switches_back_to_rts_without_retry_increment() {
        let mut c = two_nodes();
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 2000);
        c.tick_mac("A", 0.0);
        // 手工把 A 放到「CTS 已收到、DATA 已发、等 ACK」态（等价 MacLayer.java:175-194 之后）。
        let data = c.nodes["A"].data_frame_in_progress.clone().expect("data");
        {
            let a = c.nodes.get_mut("A").unwrap();
            a.mac_state = MacState::WaitAck;
            let pf = a.processing_frame.as_mut().expect("pf");
            pf.frame = data;
            pf.is_cts_received = true;
            pf.retry_count = 2;
        }
        c.mac_on_timeout("A", 0.001, true);
        let a = &c.nodes["A"];
        let pf = a.processing_frame.as_ref().expect("pf retained");
        assert_eq!(pf.frame.frame_type, FrameType::Rts, "ACK 超时切回 RTS（createRtsFrame）");
        assert_eq!(pf.retry_count, 2, "CTS 路径不增重试计数（源码 MacLayer.java:185-193）");
        assert!(!pf.is_cts_received);
        assert_eq!(a.mac_state, MacState::DifsWait, "scheduleBackoff 进入 DIFS_WAIT");
    }

    #[test]
    fn ack_is_scheduled_sifs_after_data_reception_end() {
        let mut c = two_nodes();
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 800);
        c.tick_mac("A", 0.0);
        c.advance_to(0.01, 0.0);
        let a_tx = trace_times(&c, "A", EventKind::TxStart)[0];
        let b_tx = trace_times(&c, "B", EventKind::TxStart)[0];
        let tx_time = 800.0 / 6.0e6;
        let prop = 10.0 / SPEED_OF_LIGHT_MPS;
        let expected_ack_tx = a_tx + tx_time + prop + SIFS_SECS;
        assert!(
            (b_tx - expected_ack_tx).abs() < 1e-12,
            "ACK 发送时刻 = DATA 接收结束 + SIFS：{b_tx} vs {expected_ack_tx}"
        );
    }

    #[test]
    fn broadcast_queue_chains_next_frame_after_first_tx_end() {
        let mut c = two_nodes();
        enqueue(&mut c, "A", ReceiverSelector::Broadcast, 1872);
        enqueue(&mut c, "A", ReceiverSelector::Broadcast, 1872);
        c.tick_mac("A", 0.0);
        c.advance_to(0.05, 0.0);
        assert_eq!(c.channel.counters.tx_started, 2, "两帧广播都发出（TxEnd 后 tick 续发）");
        let a = &c.nodes["A"];
        assert!(a.pending_data.is_empty());
        assert_eq!(a.mac_state, MacState::Idle);
        assert_eq!(c.nodes["B"].rx_delivered, 2);
        assert_eq!(c.nodes["B"].last_delivery.as_ref().expect("second").frame.sequence, 1);
    }

    #[test]
    fn second_unicast_frame_dropped_due_to_zero_ack_sequence_source_quirk() {
        // MacLayer.java:110 的 ACK 未设 sequence（恒 0）⇒ 仅 seq 0 的首帧能通过发送端 seq 匹配；
        // 第二帧 seq 1 的 ACK(seq 0) 被忽略 → 超时重试 4 次后丢弃（源码行为，M4 前须决策）。
        let mut c = two_nodes();
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 800);
        enqueue(&mut c, "A", ReceiverSelector::Unicast("B".to_string()), 800);
        c.tick_mac("A", 0.0);
        c.advance_to(1.0, 1.0);
        let a = &c.nodes["A"];
        assert!(a.pending_data.is_empty());
        assert!(a.processing_frame.is_none());
        assert_eq!(c.channel.counters.mac_dropped_retry, 1, "第二帧（seq 1）重试耗尽被丢弃");
        // 首帧 DATA + ACK = 2 次发送；第二帧 DATA 尝试 4 次（每次 B 都回 ACK seq 0）= 8 次 ⇒ 共 10 次。
        assert_eq!(c.channel.counters.tx_started, 10);
    }

    #[test]
    fn update_node_state_normalizes_bad_phy_rate_like_xml_fallback() {
        // 程序化构造绕过 XML 过滤的坏 phyRate 在 M3 节点状态入口回落默认 6e6；
        // 合法正有限值原样保留（与 RadioConfig::from_attrs 的坏值回落口径一致）。
        let default_rate = RadioConfig::default().phy_rate_bps;
        let mut c = control_with(
            &[("A", NodeKind::Obu, state(0.0, 0.0, RadioConfig { phy_rate_bps: 0.0, ..strong_radio() }))],
            7,
        );
        assert_eq!(c.nodes["A"].state.radio.phy_rate_bps, default_rate, "0.0 必须回落默认");
        for bad in [f64::NAN, -1.0, f64::INFINITY, f64::NEG_INFINITY] {
            c.update_node_state(
                "A",
                state(0.0, 0.0, RadioConfig { phy_rate_bps: bad, ..strong_radio() }),
            );
            assert_eq!(
                c.nodes["A"].state.radio.phy_rate_bps, default_rate,
                "坏 phyRate {bad} 必须回落默认"
            );
        }
        c.update_node_state(
            "A",
            state(0.0, 0.0, RadioConfig { phy_rate_bps: 5.0e6, ..strong_radio() }),
        );
        assert_eq!(c.nodes["A"].state.radio.phy_rate_bps, 5.0e6, "合法正值不得改写");
    }
