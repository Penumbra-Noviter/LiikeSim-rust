    use super::channel::{AppContent, CHANNEL_ID, FrameType, MacFrame, ReceiverSelector};
    use super::*;
    use crate::network::{Network, RadioConfig};
    use crate::sim::test_support::*;
    use crate::sim::vsl::PhyVslState;
    use crate::sim::wireless::{DEFAULT_WIRELESS_SEED, vsl_frame_bits};
    use crate::sim::{Landing, SimConfig, Simulator, VehicleParams, DEFAULT_SIM_SEED};

    fn net_with_rsu() -> Network {
        let mut net = straight_net(1, 300.0, 1, 0.0);
        net.end_time = 60.0;
        net.rsu = Some(crate::network::Rsu {
            name: "RSU_X".to_string(),
            rsu_no: 1,
            x: 0.0,
            y: 0.0,
            radius: 1000.0,
            road_no: 1,
            enabled: true,
            radio: RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() },
        });
        net
    }

    fn sim_with(mode: WirelessMode, vehicles: &[(&str, bool)], seed: u64) -> Simulator {
        let mut cfg = SimConfig::default();
        cfg.wireless_mode = mode;
        cfg.wireless_seed = seed;
        cfg.seed = DEFAULT_SIM_SEED;
        let mut sim = Simulator::new_with_config(net_with_rsu(), 0.1, &cfg);
        for (id, load_obu) in vehicles {
            let mut params = VehicleParams::default();
            params.load_obu = *load_obu;
            params.obu_radio = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
            sim.insert_external_vehicle(id, &params, Landing::on_road(1, 1, 50.0));
        }
        sim
    }

    fn bsm_frame(sender: &str, seq: u32) -> MacFrame {
        let bsm = Bsm {
            sequence: 0,
            vehicle_id: sender.to_string(),
            generation_time: 1.0,
            receive_time: 1.0,
            x: 50.0,
            y: 0.0,
            speed_ms: 0.0,
            vx: 0.0,
            vy: 0.0,
            heading: 0.0,
            accel: 0.0,
        };
        let mut frame = MacFrame::new(FrameType::Data, sender, ReceiverSelector::Broadcast, 1872, seq);
        frame.payload = Some(std::sync::Arc::new(AppContent::Bsm(bsm)));
        frame
    }

    #[test]
    fn obu_bsm_ticks_reach_rsu_cache_in_arrival_order() {
        let mut sim = sim_with(WirelessMode::PhyMac, &[("v1", true)], DEFAULT_WIRELESS_SEED);
        let mut positions = Vec::new();
        for _ in 0..3 {
            sim.step();
            positions.push(sim.vehicle_sample("v1").expect("vehicle").x_y());
        }
        assert_eq!(sim.last_bsm_sequence(), 3, "3 个 0.1 s 拍各入缓存 1 条");
        assert_eq!(sim.first_available_bsm_sequence(), 1);
        let bsms = sim.bsms_after(0);
        assert_eq!(bsms.len(), 3);
        for (i, b) in bsms.iter().enumerate() {
            assert_eq!(b.sequence, i as u64 + 1, "按到达序自增序号");
            assert_eq!(b.vehicle_id, "v1");
            assert!((b.generation_time - 0.1 * (i as f64 + 1.0)).abs() < 1e-9, "生成时刻 = OBU 10 Hz 拍");
            assert!(b.receive_time > b.generation_time, "接收时刻晚于生成时刻（DIFS/退避 + 传输）");
            let (x, y) = positions[i];
            assert!((b.x - x).abs() < 1e-6 && (b.y - y).abs() < 1e-6, "BSM 坐标取本步车辆快照");
            assert!(b.speed_ms.is_finite() && b.heading.is_finite());
            // x/y/vx/vy 四个量均来自同一个 MacNode.state，速度和航向也都必须与快照完全一致。
            assert!((b.vx - b.speed_ms * b.heading.cos()).abs() < 1e-9, "BSM vx 与速度/航向一致");
            assert!((b.vy - b.speed_ms * b.heading.sin()).abs() < 1e-9, "BSM vy 与速度/航向一致");
        }
        let stats = sim.phy_mac_stats().expect("phy_mac");
        assert_eq!(stats.rx_delivered_rsu_bsm, 3);
        assert!(stats.enqueued >= 3);
        assert!(stats.tx_started >= 3);
        assert_eq!(stats.rx_delivered_obu_vsl, 0);
    }

    #[test]
    fn network_dedup_drops_repeated_source_sequence() {
        let mut sim = sim_with(WirelessMode::PhyMac, &[("v1", true)], DEFAULT_WIRELESS_SEED);
        sim.sync_wireless_mac_nodes();
        let frame = bsm_frame("v1", 5);
        sim.wireless_mac.handle_data_frame("RSU_1", &frame, 1.0);
        assert_eq!(sim.wireless_mac.app_actions.len(), 1, "首见 (src=seq=5) 接受");
        assert_eq!(sim.phy_mac_stats().expect("stats").rx_delivered_rsu_bsm, 1);
        sim.wireless_mac.handle_data_frame("RSU_1", &frame, 1.01);
        assert_eq!(sim.wireless_mac.app_actions.len(), 1, "重复 (src,seq) 必须被去重");
        assert_eq!(sim.phy_mac_stats().expect("stats").rx_delivered_rsu_bsm, 1);
        sim.wireless_mac.handle_data_frame("RSU_1", &bsm_frame("v1", 4), 1.02);
        assert_eq!(sim.wireless_mac.app_actions.len(), 1, "seq 不大于已见最大值也丢弃（>= 判据）");
        sim.wireless_mac.handle_data_frame("RSU_1", &bsm_frame("v1", 6), 1.03);
        assert_eq!(sim.wireless_mac.app_actions.len(), 2, "更大 seq 接受");
        assert_eq!(sim.phy_mac_stats().expect("stats").rx_delivered_rsu_bsm, 2);
        // 另一发送源独立计数（seenPackets 以 src 为键）。
        sim.wireless_mac.handle_data_frame("RSU_1", &bsm_frame("v2", 0), 1.04);
        assert_eq!(sim.wireless_mac.app_actions.len(), 3, "不同 src 的 seq=0 首见接受");
    }

    #[test]
    fn rsu_vsl_tick_enqueues_broadcast_with_m2b_frame_bits_and_accounts() {
        let mut sim = sim_with(WirelessMode::PhyMac, &[], DEFAULT_WIRELESS_SEED);
        sim.net.end_time = 0.0; // 不排周期事件，只测直接入队动作
        sim.vsl.vsl_zone_edges = vec![1];
        sim.sync_wireless_mac_nodes();
        // 无目标 ⇒ 不入队。
        sim.wireless_mac.emit_rsu_vsl("RSU_1", 0.5);
        assert!(sim.wireless_mac.nodes["RSU_1"].pending_data.is_empty());
        assert_eq!(sim.phy_mac_stats().expect("stats").enqueued, 0);
        // 有目标 + 有区 ⇒ 入队一帧 VSL 广播（帧长同 M2b `vsl_frame_bits`）。
        sim.vsl.rsu_speed_limit_kmh = Some(60.0);
        sim.sync_wireless_mac_nodes();
        sim.wireless_mac.emit_rsu_vsl("RSU_1", 0.5);
        let node = &sim.wireless_mac.nodes["RSU_1"];
        assert_eq!(node.pending_data.len(), 1);
        let frame = &node.pending_data[0];
        assert_eq!(frame.frame_type, FrameType::Data);
        assert_eq!(frame.receiver, ReceiverSelector::Broadcast);
        assert_eq!(frame.size_bits, vsl_frame_bits(60.0) as u32, "VSL 帧长 = (20+54+msgBytes)*8");
        assert!(matches!(frame.payload.as_deref(), Some(AppContent::Vsl { limit_kmh }) if *limit_kmh == 60.0));
        assert_eq!(sim.phy_mac_stats().expect("stats").enqueued, 1);
        sim.advance_wireless_mac_events(); // 排空 outbox（无周期事件）
        assert!(sim.vsl.rsu_has_broadcast);
        assert_eq!(sim.vsl.rsu_last_broadcast_kmh, Some(60.0));
        assert_eq!(sim.vsl.last_broadcast_time, 0.5, "记账时刻 = 入队时刻");
        // 有目标但无 VSL 区 ⇒ 不入队（`isVslEnabled`/空区早退）。
        let mut sim2 = sim_with(WirelessMode::PhyMac, &[], DEFAULT_WIRELESS_SEED);
        sim2.net.end_time = 0.0;
        sim2.vsl.rsu_speed_limit_kmh = Some(60.0);
        sim2.sync_wireless_mac_nodes();
        sim2.wireless_mac.emit_rsu_vsl("RSU_1", 0.2);
        assert!(sim2.wireless_mac.nodes["RSU_1"].pending_data.is_empty());
        assert!(!sim2.vsl.rsu_has_broadcast);
    }

    #[test]
    fn obu_vsl_delivery_applies_in_zone_and_clears_on_expiry_tick() {
        let mut sim = sim_with(WirelessMode::PhyMac, &[("v1", true)], DEFAULT_WIRELESS_SEED);
        // 不排周期事件（避免 OBU BSM 与 RSU VSL 同拍碰撞），手动走 RSU 入队 → MAC 发送 → OBU 交付。
        sim.net.end_time = 0.0;
        let type_id = sim.vehicles["v1"].params.type_id;
        sim.vsl.vsl_zone_edges = vec![1];
        sim.vsl.type_base_max_speed.insert(type_id, 30.0);
        sim.vsl.rsu_speed_limit_kmh = Some(60.0);
        sim.sync_wireless_mac_nodes();
        sim.wireless_mac.emit_rsu_vsl("RSU_1", 0.1);
        sim.wireless_mac.tick_mac("RSU_1", 0.1);
        sim.wireless_mac.advance_to(0.2, 0.0);
        sim.advance_wireless_mac_events(); // 排空应用动作（含 RsuBroadcast 记账 + DeliverVsl）
        let st = sim.vsl.phy_vsl.get("v1").expect("VSL applied");
        assert_eq!(st.current_vsl_limit_kmh, Some(60.0));
        assert!(st.active_vsl_source);
        assert!(sim.vsl_vehicle_state("v1").expect("live OBU").latched);
        assert_eq!(sim.vsl.type_max_speed.get(&type_id), Some(&(60.0 / 3.6)));
        assert_eq!(sim.phy_mac_stats().expect("stats").rx_delivered_obu_vsl, 1);
        assert!(sim.vsl.rsu_has_broadcast);
        assert_eq!(sim.vsl.rsu_last_broadcast_kmh, Some(60.0));
        assert_eq!(sim.vsl.last_broadcast_time, 0.1, "入队时刻记账");
        // 出区（清空控制区）→ 下一次 OBU 10 Hz 回调（emit_obu_bsm）触发 checkAndClearExpiredVsl。
        sim.vsl.vsl_zone_edges.clear();
        sim.sync_wireless_mac_nodes();
        assert!(sim.wireless_mac.bsm_snapshots["v1"].has_vsl_limit, "前置：快照带限速状态");
        sim.wireless_mac.emit_obu_bsm("v1", 0.2);
        sim.advance_wireless_mac_events();
        assert!(sim.vsl.phy_vsl.get("v1").is_none(), "出区后 10 Hz 回调清出逐车 VSL 状态");
        assert!(!sim.vsl_vehicle_state("v1").expect("live OBU").latched);
        assert_eq!(sim.vsl.type_max_speed.get(&type_id), Some(&30.0), "共享车型上限恢复 base");
        assert_eq!(sim.phy_mac_stats().expect("stats").rx_delivered_obu_vsl, 1, "清出不计新交付");
    }

    /// 复核 A：无目标不广播（原零交付探针的前提），显式目标才有下行；
    /// 交付统计与区内生效分开：区外收到计交付但不 latch，区内收到才生效。
    #[test]
    fn phy_mac_vsl_downlink_requires_target_and_separates_delivery_from_effect() {
        let run = |target: Option<f64>, zone_edges: Vec<i32>| {
            let mut sim =
                sim_with(WirelessMode::PhyMac, &[("v1", true)], DEFAULT_WIRELESS_SEED);
            sim.vsl.vsl_zone_edges = zone_edges;
            if let Some(kmh) = target {
                sim.set_rsu_speed_limit(kmh);
            }
            for _ in 0..30 {
                sim.step();
            }
            sim
        };

        let no_target = run(None, vec![1]);
        assert!(!no_target.rsu_status().has_broadcast, "无目标不入队/不记账广播");
        assert_eq!(
            no_target.phy_mac_stats().expect("stats").rx_delivered_obu_vsl,
            0,
            "无目标无 OBU VSL 交付"
        );
        assert!(!no_target.vsl_vehicle_state("v1").expect("live OBU").latched);

        let outside = run(Some(60.0), vec![2]);
        assert!(outside.rsu_status().has_broadcast, "有目标且有区即广播");
        assert!(
            outside.phy_mac_stats().expect("stats").rx_delivered_obu_vsl > 0,
            "车辆在区外仍可收到下行交付"
        );
        assert!(
            !outside.vsl_vehicle_state("v1").expect("live OBU").latched,
            "区外收到只计交付，不生效"
        );

        let inside = run(Some(60.0), vec![1]);
        assert!(inside.rsu_status().has_broadcast);
        assert!(inside.phy_mac_stats().expect("stats").rx_delivered_obu_vsl > 0);
        assert!(
            inside.vsl_vehicle_state("v1").expect("live OBU").latched,
            "区内收到并生效"
        );
    }

    #[test]
    fn phy_mac_prunes_phy_vsl_when_vehicle_no_longer_has_obu() {
        let mut sim = sim_with(WirelessMode::PhyMac, &[("v1", true)], DEFAULT_WIRELESS_SEED);
        sim.vsl.phy_vsl.insert(
            "v1".to_string(),
            PhyVslState { current_vsl_limit_kmh: Some(60.0), active_vsl_source: true },
        );
        sim.vehicles.get_mut("v1").expect("vehicle").params.load_obu = false;
        sim.sync_wireless_mac_nodes();
        assert!(sim.vsl.phy_vsl.is_empty(), "M3 同步时离网/无 OBU 车必须清出逐车 VSL 状态");
    }

    #[test]
    fn stats_are_none_outside_phy_mac_and_zero_for_empty_phy_mac() {
        for mode in [WirelessMode::Ideal, WirelessMode::Phy] {
            let mut cfg = SimConfig::default();
            cfg.wireless_mode = mode;
            let sim = Simulator::new_with_config(net_with_rsu(), 0.1, &cfg);
            assert!(sim.phy_mac_stats().is_none(), "{mode:?} 不暴露 phy_mac 统计");
        }
        let sim = sim_with(WirelessMode::PhyMac, &[], DEFAULT_WIRELESS_SEED);
        let s = sim.phy_mac_stats().expect("phy_mac Some");
        assert_eq!(
            s,
            PhyMacStats {
                enqueued: 0,
                dropped_retry_exhausted: 0,
                tx_started: 0,
                rx_busy: 0,
                rx_below_sensitivity: 0,
                rx_sir_fail: 0,
                rx_delivered_rsu_bsm: 0,
                rx_delivered_obu_vsl: 0,
                nav_updates: 0,
                defer_nav: 0,
                defer_busy: 0,
            },
            "空 phy_mac 统计全零"
        );
    }

    #[test]
    fn phy_mac_seed_replays_identically_and_never_moves_trajectory() {
        let run = |seed: u64| {
            let mut sim = sim_with(WirelessMode::PhyMac, &[("v1", true)], seed);
            // 前提（本测试成立所依赖的全部边界条件）：无 VSL 有效区且无目标限速 ⇒ 无线种子只改无线时序；
            // 若 VSL 可送达，无线种子会经 apply/clear 改车辆行为，不能断言轨迹相同。
            assert!(
                !sim.vsl.has_zone() && sim.vsl.rsu_speed_limit_kmh.is_none(),
                "本测试前提：VSL 不可送达，仅比较车流轨迹字段"
            );
            for _ in 0..4 {
                sim.step();
            }
            let (x, y) = sim.vehicle_sample("v1").expect("vehicle").x_y();
            (sim.phy_mac_stats().expect("stats"), sim.last_bsm_sequence(), sim.wireless_mac.rng, x, y)
        };
        let a = run(DEFAULT_WIRELESS_SEED);
        let b = run(DEFAULT_WIRELESS_SEED);
        assert_eq!(a, b, "同种子重放：统计/BSM 序号/RNG/轨迹逐项一致");
        let c = run(DEFAULT_WIRELESS_SEED + 1);
        assert_ne!(a.2, c.2, "LS_WIRELESS_SEED 改变独立无线 RNG 流");
        assert_eq!((a.3, a.4), (c.3, c.4), "LS_WIRELESS_SEED 不改变车辆轨迹");
    }

    #[test]
    fn bad_phy_rate_programmatic_network_still_transmits_bsm() {
        // 坏 phyRate 经程序化构造出来的 Network 进入 M3 之时，同步回落逻辑必须保证 MAC 都不会一直卡在 Transmitting。
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let mut sim = sim_with(WirelessMode::PhyMac, &[("v1", true)], DEFAULT_WIRELESS_SEED);
            sim.vehicles.get_mut("v1").expect("vehicle").params.obu_radio.phy_rate_bps = bad;
            for _ in 0..5 {
                sim.step();
            }
            let node = &sim.wireless_mac.nodes["v1"];
            let stats = sim.phy_mac_stats().expect("phy_mac");
            assert_eq!(
                node.state.radio.phy_rate_bps,
                RadioConfig::default().phy_rate_bps,
                "坏 phyRate {bad} 必须在同步时回落默认"
            );
            assert!(stats.enqueued >= 1, "phyRate {bad}：BSM 必须入队");
            assert!(stats.tx_started >= 1, "phyRate {bad}：MAC 必须真正发送（不得静默卡死）");
            assert!(stats.rx_delivered_rsu_bsm >= 1, "phyRate {bad}：RSU 必须收到 BSM");
            assert_ne!(
                node.mac_state,
                MacState::Transmitting,
                "phyRate {bad}：节点不得永久卡在 Transmitting"
            );
        }
    }

    #[test]
    fn defer_nav_and_tx_counters_visible_through_stats_accessor() {
        let mut sim = sim_with(WirelessMode::PhyMac, &[("v1", true)], DEFAULT_WIRELESS_SEED);
        sim.net.end_time = 0.0; // 只测直入队 + 手动 tick，不排周期事件（无 OBU BSM 抢信道）
        sim.sync_wireless_mac_nodes();
        sim.wireless_mac
            .nodes
            .get_mut("v1")
            .unwrap()
            .nav_table
            .insert(CHANNEL_ID.to_string(), 0.0005);
        assert!(sim.wireless_mac.enqueue_data_frame("v1", ReceiverSelector::Broadcast, 1872).is_some());
        sim.wireless_mac.tick_mac("v1", 0.0);
        sim.wireless_mac.advance_to(0.01, 60.0);
        let s = sim.phy_mac_stats().expect("stats");
        assert!(s.defer_nav > 0, "NAV 未到期导致的 DIFS/退避推迟计入 defer_nav");
        assert_eq!(s.defer_busy, 0);
        assert_eq!(s.enqueued, 1);
        assert_eq!(s.tx_started, 1, "广播帧一次发送");
        assert_eq!(s.nav_updates, 1, "RSU_1 可达 ⇒ 写一次 NAV");
        assert_eq!(s.rx_delivered_rsu_bsm, 0, "测试直入队帧无载荷 ⇒ 不交付应用层");
    }
