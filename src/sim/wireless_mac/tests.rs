    use super::*;
    use crate::network::{Network, RadioConfig};
    use crate::sim::test_support::*;
    use crate::sim::wireless::DEFAULT_WIRELESS_SEED;
    use crate::sim::{Landing, SimConfig, Simulator, VehicleParams, DEFAULT_SIM_SEED};

    fn active(items: &[(&str, NodeKind)]) -> Vec<(String, NodeKind)> {
        items.iter().map(|(id, k)| (id.to_string(), *k)).collect()
    }

    fn control(seed: u64) -> WirelessMacControl {
        WirelessMacControl::new(WirelessMode::PhyMac, seed)
    }

    /// 直线路 300 m（λ=0 ⇒ 不自然投放，节点集静态可控）+ 可选 RSU + 外部摆车。
    fn mac_net(rsu: Option<(i32, bool)>) -> Network {
        let mut net = straight_net(1, 300.0, 1, 0.0);
        net.end_time = 60.0;
        net.rsu = rsu.map(|(rsu_no, enabled)| crate::network::Rsu {
            name: "RSU_X".to_string(),
            rsu_no,
            x: 0.0,
            y: 0.0,
            radius: 1000.0,
            road_no: 1,
            enabled,
            radio: RadioConfig::default(),
        });
        net
    }

    fn mac_sim(
        rsu: Option<(i32, bool)>,
        vehicles: &[(&str, bool)],
        wireless_seed: u64,
        traffic_seed: u64,
    ) -> Simulator {
        let mut cfg = SimConfig::default();
        cfg.wireless_mode = WirelessMode::PhyMac;
        cfg.wireless_seed = wireless_seed;
        cfg.seed = traffic_seed;
        let mut sim = Simulator::new_with_config(mac_net(rsu), 0.1, &cfg);
        for (id, load_obu) in vehicles {
            let mut params = VehicleParams::default();
            params.load_obu = *load_obu;
            params.obu_radio = RadioConfig { tx_power_dbm: 100.0, ..RadioConfig::default() };
            sim.insert_external_vehicle(id, &params, Landing::on_road(1, 1, 50.0));
        }
        sim
    }

    #[test]
    fn event_time_equality_matches_total_order() {
        // TD-292a / T-1023：EventTime 的 PartialEq 必须与手写 Ord（total_cmp）一致。
        assert_eq!(EventTime(f64::NAN), EventTime(f64::NAN), "NaN 按 total_cmp 自等");
        assert_ne!(EventTime(-0.0), EventTime(0.0), "total_cmp 区分 -0.0 与 +0.0");
        assert_eq!(EventTime(1.0).cmp(&EventTime(1.0)), Ordering::Equal);
        assert_eq!(EventTime(-0.0).cmp(&EventTime(0.0)), Ordering::Less);
        let mut times = [EventTime(0.0), EventTime(f64::NAN), EventTime(-0.0), EventTime(-1.0)];
        times.sort();
        assert_eq!(times[0], EventTime(-1.0));
        assert_eq!(times[1], EventTime(-0.0));
        assert_eq!(times[2], EventTime(0.0));
        assert_eq!(times[3], EventTime(f64::NAN));
    }

    #[test]
    fn advance_to_uses_strict_less_than_boundary() {
        let mut c = control(7);
        c.sync(&active(&[("v", NodeKind::Obu)]), 0.0, 100.0);
        // 首拍 BSM 在激活时刻 0.0；`event_time < deadline` 在 deadline=0.0 为假 ⇒ 不派发。
        c.advance_to(0.0, 100.0);
        assert_eq!(c.nodes["v"].bsm_requests.count, 0, "event_time == deadline 不得派发（严格 <）");
        assert!(c.trace.is_empty(), "deadline=0.0 不得派发任何事件");
        // deadline 略大于 0（最小正次正规数）：0.0 的 BSM 必须派发；macro tick 偏移 > 0 不派发。
        let tiny = f64::from_bits(1);
        c.advance_to(tiny, 100.0);
        let v = &c.nodes["v"];
        assert_eq!(v.bsm_requests.count, 1, "deadline 略大于 0 ⇒ 0.0 的 BSM 派发恰好一次");
        assert_eq!(v.bsm_requests.first_time, Some(0.0));
        assert_eq!(c.trace.len(), 1, "此时只有 0.0 的 BSM 满足严格 <（MAC 偏移 > tiny）");
        assert_eq!(c.trace[0].2, EventKind::ObuBsm);
    }

    #[test]
    fn same_instant_events_dispatch_in_insertion_order() {
        // 激活顺序即插入序（这里故意倒序传入 "b" → "a"）：同刻 0.0 的 BSM 拍按插入序派发。
        let mut c = control(11);
        c.sync(&active(&[("b", NodeKind::Obu), ("a", NodeKind::Obu)]), 0.0, 100.0);
        c.advance_to(0.0, 100.0);
        assert!(c.trace.is_empty());
        c.advance_to(0.01, 100.0);
        let same_instant_bsms: Vec<&str> = c
            .trace
            .iter()
            .filter(|(t, _, k)| *t == 0.0 && *k == EventKind::ObuBsm)
            .map(|(_, id, _)| id.as_str())
            .collect();
        assert_eq!(same_instant_bsms, vec!["b", "a"], "同刻事件按插入序派发（不是 id 序）");
        c.sync(&active(&[("b", NodeKind::Obu), ("a", NodeKind::Obu), ("c", NodeKind::Obu)]), 0.01, 100.0);
        let before = c.trace.len();
        c.advance_to(0.02, 100.0);
        let new_bsm: Vec<(&str, f64)> = c.trace[before..]
            .iter()
            .filter(|(_, _, k)| *k == EventKind::ObuBsm)
            .map(|(t, id, _)| (id.as_str(), *t))
            .collect();
        assert_eq!(new_bsm.len(), 1, "只有新节点 c 的 0.01 首拍");
        assert_eq!(new_bsm[0], ("c", 0.01));
    }

    #[test]
    fn application_and_mac_periodic_timers_match_java_schedule() {
        let mut c = control(DEFAULT_WIRELESS_SEED);
        c.sync(&active(&[("v", NodeKind::Obu)]), 0.3, 100.0);
        c.advance_to(0.65, 100.0);
        let v = &c.nodes["v"];
        // OBU 10 Hz：首拍 = 激活时刻 0.3 → 0.4 → 0.5 → 0.6；下一拍 0.7 未到。
        assert_eq!(v.bsm_requests.count, 4, "0.3 起每 0.1 s 一拍，<0.65 共 4 拍");
        assert_eq!(v.bsm_requests.first_time, Some(0.3), "首拍 = 激活时刻");
        assert!((v.bsm_requests.last_time.expect("last") - 0.6).abs() < 1e-12);
        assert_eq!(v.vsl_ticks.count, 0, "OBU 无 VSL 周期拍");
        let before = (v.bsm_requests.count, v.mac_ticks[0].count, v.mac_ticks[1].count);
        c.advance_to(0.65, 100.0);
        let v = &c.nodes["v"];
        assert_eq!(
            (v.bsm_requests.count, v.mac_ticks[0].count, v.mac_ticks[1].count),
            before,
            "同一 deadline 重复推进必须幂等"
        );

        // MAC tick：两条流、周期 0.01 s、首拍 ∈ [激活时刻, 激活时刻 + 0.005)。
        for stream in 0..2 {
            let r = &v.mac_ticks[stream];
            let first = r.first_time.expect("两条 MAC tick 流都必须有首拍");
            assert!(
                first >= 0.3 && first < 0.3 + MAC_TICK_OFFSET_SECS,
                "stream {stream} 首拍 {first} 须在 [0.3, 0.305)"
            );
            // 0.3 + off + k*0.01 < 0.65，off<0.005 ⇒ k ≤ 34 ⇒ 35 拍。
            assert_eq!(r.count, 35, "stream {stream}：0.01 s 周期，<0.65 共 35 拍");
            let expected_last = first + 34.0 * MAC_TICK_PERIOD_SECS;
            assert!(
                (r.last_time.expect("last") - expected_last).abs() < 1e-9,
                "stream {stream} 末拍 = 首拍 + 34×0.01（重复加法，实得 {:?}）",
                r.last_time
            );
        }
        assert_ne!(
            v.mac_ticks[0].first_time, v.mac_ticks[1].first_time,
            "两条流由独立无线 RNG 各抽一次偏移"
        );
    }

    #[test]
    fn rsu_vsl_periodic_ticks_continue_without_target_or_zone() {
        let mut c = control(DEFAULT_WIRELESS_SEED);
        c.sync(&active(&[("RSU_1", NodeKind::Rsu)]), 0.25, 100.0);
        c.advance_to(2.4, 100.0);
        let r = &c.nodes["RSU_1"];
        assert_eq!(r.vsl_ticks.count, 3, "0.25 / 1.25 / 2.25 共 3 拍");
        assert_eq!(r.vsl_ticks.first_time, Some(0.25), "首拍 = 激活时刻");
        assert!((r.vsl_ticks.last_time.expect("last") - 2.25).abs() < 1e-12);
        assert_eq!(r.bsm_requests.count, 0, "RSU 无 OBU 的 10 Hz BSM 拍");
        for stream in 0..2 {
            let t = r.mac_ticks[stream];
            assert!(t.count > 0, "RSU 也有两条 MAC tick 流（activate 被调两次）");
            let first = t.first_time.expect("first");
            assert!(first >= 0.25 && first < 0.25 + MAC_TICK_OFFSET_SECS);
        }
        assert_ne!(r.mac_ticks[0].first_time, r.mac_ticks[1].first_time);
        assert_eq!(c.vsl_tick_events, 3);
    }

    #[test]
    fn stepping_deadlines_matches_single_horizon_without_loss_or_duplicate() {
        let act = active(&[("v", NodeKind::Obu), ("RSU_2", NodeKind::Rsu)]);
        let mut single = control(99);
        single.sync(&act, 0.1, 60.0);
        single.advance_to(1.0, 60.0);
        let mut stepped = control(99);
        stepped.sync(&act, 0.1, 60.0);
        for k in 2..=10 {
            stepped.advance_to(k as f64 * 0.1, 60.0);
        }
        assert_eq!(stepped.trace, single.trace, "分步推进与单次推进的事件序列必须一致");
        assert_eq!(stepped.rng, single.rng);
        for id in ["v", "RSU_2"] {
            let (a, b) = (&stepped.nodes[id], &single.nodes[id]);
            assert_eq!(a.mac_ticks, b.mac_ticks, "{id} MAC tick 记录不一致");
            assert_eq!(a.bsm_requests, b.bsm_requests, "{id} BSM 拍记录不一致");
            assert_eq!(a.vsl_ticks, b.vsl_ticks, "{id} VSL 拍记录不一致");
        }
        assert_eq!(stepped.mac_tick_events, single.mac_tick_events);
        assert_eq!(stepped.bsm_request_events, single.bsm_request_events);
        assert_eq!(stepped.vsl_tick_events, single.vsl_tick_events);
    }

    #[test]
    fn independent_rng_seed_reproduces_sequence_and_moves_only_mac_offsets() {
        let act = active(&[("v", NodeKind::Obu), ("RSU_1", NodeKind::Rsu)]);
        let run = |seed: u64| {
            let mut c = control(seed);
            c.sync(&act, 0.0, 100.0);
            c.advance_to(0.3, 100.0);
            c
        };
        let x = run(DEFAULT_WIRELESS_SEED);
        let y = run(DEFAULT_WIRELESS_SEED);
        let z = run(DEFAULT_WIRELESS_SEED + 1);
        assert_eq!(x.trace, y.trace, "同种子重复构造必须逐位一致");
        assert_eq!(x.rng, y.rng);
        assert_ne!(x.rng, z.rng, "不同无线种子 ⇒ 不同 RNG 流");
        assert_ne!(x.rng, DEFAULT_WIRELESS_SEED, "抽样必须推进独立 RNG");
        for id in ["v", "RSU_1"] {
            assert_eq!(x.nodes[id].bsm_requests, z.nodes[id].bsm_requests);
            assert_eq!(x.nodes[id].vsl_ticks, z.nodes[id].vsl_ticks);
            assert_ne!(
                x.nodes[id].mac_ticks[0].first_time, z.nodes[id].mac_ticks[0].first_time,
                "{id} stream0 首拍应随无线种子变化"
            );
            assert_ne!(
                x.nodes[id].mac_ticks[1].first_time, z.nodes[id].mac_ticks[1].first_time,
                "{id} stream1 首拍应随无线种子变化"
            );
        }
    }

    #[test]
    fn periodic_streams_are_not_scheduled_when_start_reaches_end_time() {
        // `CommClock.schedulePeriodic:42-44`：`startTime >= endTime ⇒ return`。
        let mut c = control(5);
        c.sync(&active(&[("v", NodeKind::Obu)]), 10.0, 10.0);
        assert!(c.nodes.contains_key("v"), "节点照常注册");
        assert!(c.events.is_empty(), "now == end_time ⇒ 三条周期流都不排");
        c.advance_to(100.0, 10.0);
        assert!(c.trace.is_empty());
        assert_eq!(c.nodes["v"].bsm_requests.count, 0);

        // 临近 end_time：BSM 首拍 9.9999 仍排（<10），续拍 10.0999 >= 10 不排；
        // MAC 流仅当 now+offset < 10 才排。
        let mut c2 = control(5);
        c2.sync(&active(&[("v", NodeKind::Obu)]), 9.9999, 10.0);
        assert_eq!(c2.nodes["v"].bsm_requests.count, 0);
        c2.advance_to(100.0, 10.0);
        assert_eq!(c2.nodes["v"].bsm_requests.count, 1, "仅首拍 9.9999 一排；续拍越过 end_time");
        assert_eq!(c2.nodes["v"].bsm_requests.first_time, Some(9.9999));
        for stream in 0..2 {
            let r = c2.nodes["v"].mac_ticks[stream];
            if let Some(first) = r.first_time {
                assert!((9.9999..10.0).contains(&first), "排程首拍须 < end_time，实得 {first}");
                assert_eq!(r.count, 1, "续拍 first+0.01 >= 10 ⇒ 只一排");
            }
        }
    }

    #[test]
    fn removed_node_events_are_dropped_and_reregistration_is_a_new_generation() {
        let obu = active(&[("v", NodeKind::Obu)]);
        let mut c = control(3);
        c.sync(&obu, 0.0, 100.0);
        c.advance_to(0.05, 100.0);
        assert_eq!(c.nodes["v"].bsm_requests.count, 1, "前置：0.0 的 BSM 已派发");

        c.sync(&[], 0.05, 100.0);
        assert!(c.nodes.is_empty());
        let dropped_before = c.dropped_events;
        let trace_len = c.trace.len();
        c.advance_to(0.2, 100.0);
        assert!(c.dropped_events > dropped_before, "已排程事件必须被 alive 守卫丢弃");
        assert_eq!(c.trace.len(), trace_len, "死节点事件不得派发");

        c.sync(&obu, 0.2, 100.0);
        let before = c.trace.len();
        c.advance_to(0.45, 100.0);
        let node = &c.nodes["v"];
        assert_eq!(node.bsm_requests.first_time, Some(0.2), "新代次首拍 = 新激活时刻");
        assert_eq!(node.bsm_requests.count, 3, "只含新代次 0.2 / 0.3 / 0.4 三拍");
        let new_bsm_times: Vec<f64> = c.trace[before..]
            .iter()
            .filter(|(_, id, k)| id == "v" && *k == EventKind::ObuBsm)
            .map(|(t, _, _)| *t)
            .collect();
        assert_eq!(new_bsm_times.len(), 3);
        assert!(new_bsm_times.iter().all(|t| *t >= 0.2), "旧代次事件不得漏入：{new_bsm_times:?}");
    }

    #[test]
    fn phy_mac_registers_obu_vehicles_and_enabled_rsu_only() {
        let mut sim = mac_sim(
            Some((7, true)),
            &[("obu_b", true), ("obu_a", true), ("no_obu", false)],
            DEFAULT_WIRELESS_SEED,
            DEFAULT_SIM_SEED,
        );
        sim.step();
        let ids: Vec<&str> = sim.wireless_mac.nodes.keys().map(String::as_str).collect();
        assert_eq!(ids, vec!["RSU_7", "obu_a", "obu_b"], "OBU 车辆 + 启用 RSU；非 OBU 车不注册");
        assert_eq!(sim.wireless_mac.nodes["RSU_7"].kind, NodeKind::Rsu);
        assert_eq!(sim.wireless_mac.nodes["obu_a"].kind, NodeKind::Obu);
        let now = sim.current_time();
        for node in sim.wireless_mac.nodes.values() {
            assert!(
                (node.activate_time - now).abs() < 1e-12,
                "激活时刻 = current_time()（与 emit_bsms 的 now 同口径）"
            );
        }

        let mut disabled = mac_sim(
            Some((7, false)),
            &[("obu_a", true)],
            DEFAULT_WIRELESS_SEED,
            DEFAULT_SIM_SEED,
        );
        disabled.step();
        assert_eq!(
            disabled.wireless_mac.nodes.keys().cloned().collect::<Vec<_>>(),
            vec!["obu_a".to_string()],
            "RSU 停用不注册节点"
        );
        let mut no_rsu = mac_sim(None, &[("obu_a", true)], DEFAULT_WIRELESS_SEED, DEFAULT_SIM_SEED);
        no_rsu.step();
        assert_eq!(
            no_rsu.wireless_mac.nodes.keys().cloned().collect::<Vec<_>>(),
            vec!["obu_a".to_string()]
        );
    }

    #[test]
    fn first_step_timers_start_at_current_time_and_advance_to_current_plus_dt() {
        let mut sim = mac_sim(Some((1, true)), &[("v", true)], DEFAULT_WIRELESS_SEED, DEFAULT_SIM_SEED);
        sim.step();
        assert_eq!(sim.current_time(), 0.1);
        let now = sim.current_time();
        let v = &sim.wireless_mac.nodes["v"];
        let r = &sim.wireless_mac.nodes["RSU_1"];
        // deadline = current_time() + dt = 0.2：0.1 的首拍派发，0.2 的下一拍不满足严格 <。
        assert_eq!(v.bsm_requests.first_time, Some(now), "OBU 首拍 = 激活时刻");
        assert_eq!(v.bsm_requests.count, 1, "deadline=0.2 只派发 0.1 的首拍");
        assert_eq!(r.vsl_ticks.first_time, Some(now), "RSU 首拍 = 激活时刻");
        assert_eq!(r.vsl_ticks.count, 1);
        for stream in 0..2 {
            let t = &v.mac_ticks[stream];
            let first = t.first_time.expect("MAC tick 首拍");
            assert!(first >= now && first < now + MAC_TICK_OFFSET_SECS, "stream {stream} 首拍 {first}");
            // 0.1 + off + k*0.01 < 0.2（off<0.005）⇒ k=0..9 ⇒ 10 拍。
            assert_eq!(t.count, 10, "stream {stream}：deadline=0.2 共 10 拍");
        }
        assert_eq!(r.mac_ticks[0].count, 10);
        assert_eq!(r.mac_ticks[1].count, 10);

        // 第二步 deadline=0.3：再派发 0.2 的 BSM（0.30000000000000004 不满足 <0.3）。
        sim.step();
        let v = &sim.wireless_mac.nodes["v"];
        assert_eq!(v.bsm_requests.count, 2, "第二步派发 0.2 拍；下一拍浮点值 > 0.3 留待下一步");
        assert_eq!(sim.wireless_mac.bsm_request_events, 2);
        assert_eq!(sim.wireless_mac.vsl_tick_events, 1, "VSL 1 s 周期：0.1 之后下一拍 1.1 未到");
    }

    #[test]
    fn removed_vehicle_and_disabled_rsu_stop_new_events_and_drop_scheduled() {
        let mut sim = mac_sim(Some((1, true)), &[("v", true)], DEFAULT_WIRELESS_SEED, DEFAULT_SIM_SEED);
        sim.step();
        assert_eq!(sim.wireless_mac.bsm_request_events, 1);
        assert_eq!(sim.wireless_mac.vsl_tick_events, 1);
        let bsm_before = sim.wireless_mac.bsm_request_events;
        let vsl_before = sim.wireless_mac.vsl_tick_events;

        assert!(sim.remove_vehicle("v"));
        sim.step();
        sim.step();
        assert!(!sim.wireless_mac.nodes.contains_key("v"), "车辆移除 ⇒ 节点注销");
        assert_eq!(sim.wireless_mac.bsm_request_events, bsm_before, "移除后不得再产生 BSM 请求");
        assert!(sim.wireless_mac.dropped_events > 0, "已排程 MAC/BSM 事件按 alive 守卫丢弃");

        sim.test_net_mut().rsu.as_mut().expect("rsu").enabled = false;
        sim.step();
        sim.step();
        assert!(!sim.wireless_mac.nodes.contains_key("RSU_1"), "RSU 停用 ⇒ 节点注销");
        assert_eq!(sim.wireless_mac.vsl_tick_events, vsl_before, "RSU 停用后不得再产生 VSL 周期拍");
        assert!(sim.wireless_mac.nodes.is_empty());
    }

    #[test]
    fn reset_restores_initial_state_and_replay_matches_fresh_sim() {
        let run = |sim: &mut Simulator| {
            for _ in 0..3 {
                sim.step();
            }
        };
        let mut sim = mac_sim(Some((1, true)), &[("v", true)], DEFAULT_WIRELESS_SEED, DEFAULT_SIM_SEED);
        run(&mut sim);
        let trace1 = sim.wireless_mac.trace.clone();
        let rng1 = sim.wireless_mac.rng;
        let counts1 = (
            sim.wireless_mac.mac_tick_events,
            sim.wireless_mac.bsm_request_events,
            sim.wireless_mac.vsl_tick_events,
        );
        assert!(counts1.0 > 0 && counts1.1 > 0 && counts1.2 > 0);

        sim.reset();
        assert_eq!(sim.wireless_mode(), WirelessMode::PhyMac, "reset 保留 cfg 模式");
        assert!(sim.wireless_mac.nodes.is_empty(), "reset 清节点");
        assert!(sim.wireless_mac.events.is_empty(), "reset 清事件队列");
        assert_eq!(sim.wireless_mac.rng, DEFAULT_WIRELESS_SEED, "reset 复位独立 RNG");
        assert!(sim.wireless_mac.trace.is_empty());
        assert_eq!(
            (
                sim.wireless_mac.mac_tick_events,
                sim.wireless_mac.bsm_request_events,
                sim.wireless_mac.vsl_tick_events,
            ),
            (0, 0, 0)
        );

        sim.insert_external_vehicle("v", &VehicleParams::default(), Landing::on_road(1, 1, 50.0));
        run(&mut sim);
        assert_eq!(sim.wireless_mac.trace, trace1, "reset 后重放事件序列逐项一致");
        assert_eq!(sim.wireless_mac.rng, rng1);
        assert_eq!(
            (
                sim.wireless_mac.mac_tick_events,
                sim.wireless_mac.bsm_request_events,
                sim.wireless_mac.vsl_tick_events,
            ),
            counts1
        );
    }

    #[test]
    fn phy_mac_never_runs_ideal_circle_or_m2_single_rsu_paths() {
        let mut sim = mac_sim(Some((1, true)), &[("v", true)], DEFAULT_WIRELESS_SEED, DEFAULT_SIM_SEED);
        sim.set_rsu_speed_limit(60.0);
        for _ in 0..15 {
            sim.step();
        }
        // T-1013 起 BSM 只经 M3 事件时钟交付（非 Ideal 圆内直投）：无 VSL 区 ⇒ 不记账广播。
        assert!(!sim.vsl.bsms.is_empty(), "phy_mac BSM 由事件时钟交付入缓存");
        assert_eq!(sim.last_bsm_sequence() as usize, sim.vsl.bsms.len(), "序号按到达序分配");
        assert!(!sim.vsl.rsu_has_broadcast, "无 VSL 有效区 ⇒ M3 RSU 周期拍不入队/不记账");
        assert_eq!(sim.vsl.last_broadcast_time, 0.0);
        assert!(sim.vsl.vsl_latched.is_empty(), "update_vsl_switch 在 phy_mac 下必须早退");
        // M2 单 RSU 路径（wireless.rs）在 phy_mac 下不提交事件、不消费 RNG。
        assert_eq!(sim.wireless.pending_len(), 0);
        assert_eq!(sim.wireless.pending_vsl_len(), 0);
        assert_eq!(sim.wireless.rng_state(), DEFAULT_WIRELESS_SEED, "M2 无线 RNG 不得被 phy_mac 消费");
        assert!(!sim.wireless.is_phy(), "is_phy 只代表 Phy，不含 PhyMac");
        assert!(sim.wireless_mac.bsm_request_events > 0);
        assert!(sim.wireless_mac.vsl_tick_events > 0);
        assert!(sim.wireless_mac.mac_tick_events > 0);
    }

    #[test]
    fn phy_mac_wireless_seed_moves_wireless_timers_but_not_traffic() {
        let mut a = mac_sim(Some((1, true)), &[("v", true)], DEFAULT_WIRELESS_SEED, DEFAULT_SIM_SEED);
        let mut b = mac_sim(
            Some((1, true)),
            &[("v", true)],
            DEFAULT_WIRELESS_SEED + 1,
            DEFAULT_SIM_SEED,
        );
        // 前提（TD-291 / T-1022）：本场景无 VSL 有效区且无目标限速 ⇒ 无线种子只影响无线时序，
        // 不触发 apply/clear 改车流轨迹；下方只比较车流轨迹字段（edge/lane/pos/speed）。
        assert!(!a.vsl.has_zone() && a.vsl.rsu_speed_limit_kmh.is_none(), "本测试前提：VSL 不可送达");
        for _ in 0..10 {
            a.step();
            b.step();
        }
        let traj = |sim: &Simulator| -> Vec<(i32, i32, f64, f64)> {
            let mut rows: Vec<(String, i32, i32, f64, f64)> = sim
                .vehicles
                .iter()
                .map(|(id, v)| (id.clone(), v.edge, v.lane, v.pos, v.speed))
                .collect();
            rows.sort_by(|x, y| x.0.cmp(&y.0));
            rows.into_iter().map(|r| (r.1, r.2, r.3, r.4)).collect()
        };
        assert_eq!(traj(&a), traj(&b), "改无线种子不得移动车流轨迹");
        assert_eq!(a.rng, b.rng, "无线种子不得消费车流 RNG");
        assert_eq!(a.wireless.rng_state(), DEFAULT_WIRELESS_SEED, "M2 无线 RNG 不参与 phy_mac");
        assert_ne!(a.wireless_mac.rng, b.wireless_mac.rng, "不同无线种子 ⇒ 不同 M3 RNG 流");
        assert_ne!(
            a.wireless_mac.nodes["v"].mac_ticks[0].first_time,
            b.wireless_mac.nodes["v"].mac_ticks[0].first_time,
            "MAC tick 首拍偏移随无线种子变化"
        );
        assert_eq!(
            a.wireless_mac.nodes["v"].bsm_requests, b.wireless_mac.nodes["v"].bsm_requests,
            "应用定时不消费无线 RNG ⇒ 两种子下 BSM 拍记录一致"
        );

        let mut c = mac_sim(
            Some((1, true)),
            &[("v", true)],
            DEFAULT_WIRELESS_SEED,
            DEFAULT_SIM_SEED + 1,
        );
        for _ in 0..10 {
            c.step();
        }
        assert_eq!(c.wireless_mac.rng, a.wireless_mac.rng, "车流种子不得消费无线 RNG");
        assert_eq!(c.wireless_mac.trace, a.wireless_mac.trace, "车流种子不得改变无线事件序列");
    }

    #[test]
    fn empty_node_set_steps_are_harmless() {
        let mut sim = mac_sim(None, &[], DEFAULT_WIRELESS_SEED, DEFAULT_SIM_SEED);
        sim.step();
        sim.step();
        assert!(sim.wireless_mac.nodes.is_empty());
        assert!(sim.wireless_mac.events.is_empty());
        assert_eq!(sim.wireless_mac.mac_tick_events, 0);
        assert_eq!(sim.wireless_mac.bsm_request_events, 0);
        assert_eq!(sim.wireless_mac.vsl_tick_events, 0);
        assert_eq!(sim.wireless_mac.rng, DEFAULT_WIRELESS_SEED, "无节点 ⇒ 不消费无线 RNG");
    }

    #[test]
    fn production_source_has_no_unbounded_app_request_queue() {
        // TD-289 / T-1020；T-1024 拆分后扫描全部生产子模块（测试模块自身不在扫描面）。
        // 扫描前经 `src_scan::code_only` 掩掉注释/字符串（T-1029：注释里提到这两个名字不假红）；
        // 构造字符串避免本测试自己命中字面量（双保险）。
        let forbidden_field = ["app_", "requests"].concat();
        let forbidden_enum = ["App", "Request"].concat();
        for (name, raw) in [
            ("wireless_mac.rs", include_str!("../wireless_mac.rs")),
            ("mac.rs", include_str!("mac.rs")),
            ("app.rs", include_str!("app.rs")),
            ("channel.rs", include_str!("channel.rs")),
        ] {
            let src = crate::src_scan::code_only(raw);
            assert!(
                !src.contains(&forbidden_field),
                "{name} 不得保留无界请求队列字段 {forbidden_field}"
            );
            assert!(!src.contains(&forbidden_enum), "{name} 不得保留请求记录类型 {forbidden_enum}");
        }
    }
