// view 模块测试套件（从 `src/sim/view.rs` 整块搬出，批次 147 / T-147A / TD-224）。
//
// **这是文本片段，不是模块**：由 `src/sim/view.rs` 尾部的
// `#[cfg(test)] mod tests { include!("view/tests.rs"); }` 原样插入。为什么用 `include!` 而不是
// `#[path] mod tests;`：搬移行必须**逐字节相同**（缩进不变），否则 `git --color-moved=blocks`
// 认不出搬移、churn 段会把这 1.3k 行算成人写行并判 FAIL（照 `src/sim/tests.rs` 的同一约定）。
//
// `include_str!("…")` 之类结构锁的路径以**本文件所在目录**（`src/sim/view/`）为基准，
// 故 `view.rs` 写 `"../view.rs"`、`network.rs` 写 `"../../network.rs"`。

    use super::*;
    use crate::sim::test_support::*;
    use crate::sim::Simulator;
    use crate::network::VehicleType;

    /// 车道半宽（与 `geom::lane_half_width` 同一索引口径，测试侧独立重算 ——
    /// 直接用私有函数会让本断言变成「拿被测代码证明被测代码」）。
    fn half_width(road: &crate::network::Road, lane: i32) -> f64 {
        if road.lane_widths.is_empty() {
            return 0.0;
        }
        let idx = road.lane_numbers.iter().position(|&l| l == lane).unwrap_or(0);
        road.lane_widths[idx.min(road.lane_widths.len() - 1)] / 2.0
    }

    #[test]
    fn static_view_carries_the_schema_version_and_is_deterministic() {
        let net = highm_topology_net(true);
        let a = StaticView::from_network(&net, 0.1);
        let b = StaticView::from_network(&net, 0.1);
        assert_eq!(a.schema_version, VIEW_SCHEMA_VERSION);
        assert_eq!(a.dt, 0.1, "dt 由调用方传入，原样带出");
        assert_eq!(a, b, "同一路网两次构建必须逐字段相等（HashMap 迭代序不得泄漏）");
    }

    #[test]
    fn roads_lanes_connectors_nodes_are_sorted_by_their_contract_keys() {
        let net = highm_topology_net(true);
        let v = StaticView::from_network(&net, 0.1);
        let edges: Vec<i32> = v.roads.iter().map(|r| r.edge).collect();
        assert_eq!(edges, vec![1, 2, 3, 4, 5], "roads 按 edge 升序");
        for road in &v.roads {
            let nos: Vec<i32> = road.lanes.iter().map(|l| l.no).collect();
            let mut sorted = nos.clone();
            sorted.sort_unstable();
            assert_eq!(nos, sorted, "lanes 按 no 升序（edge {}）", road.edge);
        }
        let keys: Vec<(i32, i32, i32, i32)> = v
            .connectors
            .iter()
            .map(|c| (c.from_edge, c.from_lane, c.to_edge, c.to_lane))
            .collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        assert_eq!(keys, sorted, "connectors 按 (from_edge, from_lane, to_edge, to_lane) 升序");
        let nums: Vec<i32> = v.nodes.iter().map(|n| n.num).collect();
        assert_eq!(nums, vec![1, 2], "nodes 按 num 升序");
        assert_eq!(v.connectors.len(), 9, "highM 构型是 9 条连接器");
    }

    /// 弯曲连接器路网：上游沿 +x、下游沿 +y，末段与首段夹角 90° ⇒ `control` 必为 `Some`。
    ///
    /// **下游起点必须故意偏移**（`y = 50`）：`connector_endpoints` 里 `seg_normal(a, b)?` 对
    /// 零长弦返回 `None`，于是整条连接器退化为「无折线」——两条路首尾相接（`a == b`）时
    /// 根本走不到 Bezier 分支。既有全部夹具都是共线路（夹角 0°），本函数是**唯一**让
    /// `connector_curve` 的 `Some(ctrl)` 分支被执行到的入口。
    fn bent_connector_net() -> Network {
        let mut net = Network::default();
        let mut up = straight_road_t102(1, 300.0, 1);
        up.points = vec![(0.0, 0.0), (300.0, 0.0)];
        let mut down = straight_road_t102(2, 300.0, 1);
        down.points = vec![(300.0, 50.0), (300.0, 350.0)];
        net.roads.insert(1, up);
        net.roads.insert(2, down);
        net.edge_order = vec![1, 2];
        net.connectors.push(crate::network::Connector {
            from_edge: 1,
            from_lane: 1,
            to_edge: 2,
            to_lane: 1,
            node_id: 1,
            speed: 20.0,
            length: 50.0,
            link_index: 0,
            kind: ConnKind::Connection,
        });
        net
    }

    /// 曲面连接器必须真的被采成 11 点 Bezier 折线 —— 覆盖 `connector_curve` 的 `Some(ctrl)` 分支。
    ///
    /// 这条测试存在的理由：`bezier_point_at` 曾被改坏（两坐标各 `+1.0`）而全部测试仍绿，
    /// 因为夹具路网全共线、夹角恒 0° ⇒ `control` 恒 `None` ⇒ 取点公式从未被执行。
    #[test]
    fn curved_connector_is_sampled_as_an_eleven_point_bezier() {
        let net = bent_connector_net();
        let v = StaticView::from_network(&net, 0.1);
        assert_eq!(v.connectors.len(), 1);
        let c = &v.connectors[0];

        let ctrl = c.control.expect("90° 夹角必须给控制点（不是直线连接器）");
        assert!(ctrl[0].is_finite() && ctrl[1].is_finite(), "控制点有限");
        assert_eq!(c.path.len(), 11, "Bezier 连接器采 11 个点（含两端点）");

        let from = net.roads.get(&c.from_edge).expect("上游路段存在");
        let to = net.roads.get(&c.to_edge).expect("下游路段存在");
        let a = crate::geom::lane_point_at(from, c.from_lane, from.length).expect("上游末端点可算");
        let b = crate::geom::lane_point_at(to, c.to_lane, 0.0).expect("下游起点可算");
        let first = c.path.first().expect("折线非空");
        let last = c.path.last().expect("折线非空");
        assert!(
            (first[0] - a.0).abs() < 1e-9 && (first[1] - a.1).abs() < 1e-9,
            "Bezier 首点必须精确落在 t=0（与内核取的上游末端点逐位一致）：{first:?} vs {a:?}"
        );
        assert!(
            (last[0] - b.0).abs() < 1e-9 && (last[1] - b.1).abs() < 1e-9,
            "Bezier 末点必须精确落在 t=1（与内核取的下游起点逐位一致）：{last:?} vs {b:?}"
        );
        // 中段必须真的被曲线「拉偏」：直线连接器的中点会落在弦上，Bezier 不会。
        let mid = &c.path[5];
        let chord_mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let off = ((mid[0] - chord_mid.0).powi(2) + (mid[1] - chord_mid.1).powi(2)).sqrt();
        assert!(
            off > 1.0,
            "第 5 点必须偏离弦中点（否则说明取点公式退化成线性插值）：偏移 {off} m"
        );
    }

    #[test]
    fn connector_path_endpoints_match_the_kernel_lane_points() {
        let net = highm_topology_net(true);
        let v = StaticView::from_network(&net, 0.1);
        for c in &v.connectors {
            let from = net.roads.get(&c.from_edge).expect("上游路段存在");
            let to = net.roads.get(&c.to_edge).expect("下游路段存在");
            let a = crate::geom::lane_point_at(from, c.from_lane, from.length)
                .expect("上游末端点可算");
            let b = crate::geom::lane_point_at(to, c.to_lane, 0.0).expect("下游起点可算");
            let first = c.path.first().expect("折线非空");
            let last = c.path.last().expect("折线非空");
            assert!(
                (first[0] - a.0).abs() < 1e-9 && (first[1] - a.1).abs() < 1e-9,
                "首点必须与内核取的上游末端点逐位一致：{:?} vs {:?}",
                first,
                a
            );
            assert!(
                (last[0] - b.0).abs() < 1e-9 && (last[1] - b.1).abs() < 1e-9,
                "末点必须与内核取的下游起点逐位一致：{:?} vs {:?}",
                last,
                b
            );
            // 直线连接器 = 两点且无控制点；Bezier = 11 点且有控制点。
            match c.control {
                None => assert_eq!(c.path.len(), 2, "直线连接器只有两个端点"),
                Some(_) => assert_eq!(c.path.len(), 11, "Bezier 连接器采 11 个点（含两端点）"),
            }
        }
    }

    #[test]
    fn lane_edges_are_half_width_from_the_centerline() {
        let net = highm_topology_net(true);
        let v = StaticView::from_network(&net, 0.1);
        for road_view in &v.roads {
            let road = net.roads.get(&road_view.edge).expect("路段存在");
            for lane in &road_view.lanes {
                let half = half_width(road, lane.no);
                assert!(!lane.centerline.is_empty(), "中心线非空");
                assert_eq!(lane.centerline.len(), road.points.len(), "中心线顶点数与路段折线同长");
                assert_eq!(lane.left_edge.len(), lane.centerline.len(), "左边界顶点数一致");
                assert_eq!(lane.right_edge.len(), lane.centerline.len(), "右边界顶点数一致");
                for ((c, l), r) in lane
                    .centerline
                    .iter()
                    .zip(lane.left_edge.iter())
                    .zip(lane.right_edge.iter())
                {
                    let dl = ((l[0] - c[0]).powi(2) + (l[1] - c[1]).powi(2)).sqrt();
                    let dr = ((r[0] - c[0]).powi(2) + (r[1] - c[1]).powi(2)).sqrt();
                    assert!(
                        (dl - half).abs() < 1e-9,
                        "左边界到中心线的距离必须等于半宽：{dl} vs {half}"
                    );
                    assert!(
                        (dr - half).abs() < 1e-9,
                        "右边界到中心线的距离必须等于半宽：{dr} vs {half}"
                    );
                    // 左右对称：中点必须落回中心线。
                    //
                    // **必须取 `.abs()`**：少了它，判据是「中点 ≤ 中心线」单侧不等式，
                    // 两侧边界一起偏到负向仍然通过 —— 变异 `LaneSide::Right` 的 sign
                    // `1.0 → -1.0`（左右边界叠到同一侧）实测过：不带 `.abs()` 时 28/28 全绿。
                    assert!(
                        ((l[0] + r[0]) / 2.0 - c[0]).abs() < 1e-9,
                        "左右边界关于中心线对称（x）：中点 {} vs 中心线 {}",
                        (l[0] + r[0]) / 2.0,
                        c[0]
                    );
                    assert!(
                        ((l[1] + r[1]) / 2.0 - c[1]).abs() < 1e-9,
                        "左右边界关于中心线对称（y）：中点 {} vs 中心线 {}",
                        (l[1] + r[1]) / 2.0,
                        c[1]
                    );
                }
            }
        }
    }

    #[test]
    fn bounds_cover_every_centerline_point() {
        let net = highm_topology_net(true);
        let v = StaticView::from_network(&net, 0.1);
        let b = &v.bounds;
        assert!(b.min_x <= b.max_x && b.min_y <= b.max_y, "极值不自相矛盾");
        for road in &v.roads {
            for lane in &road.lanes {
                for p in &lane.centerline {
                    assert!(
                        p[0] >= b.min_x && p[0] <= b.max_x && p[1] >= b.min_y && p[1] <= b.max_y,
                        "中心线点 {p:?} 越出外包框 {b:?}"
                    );
                }
            }
        }
        assert!(b.max_x - b.min_x > 0.0, "非退化路网的外包框有正宽度");
    }

    #[test]
    fn signals_match_the_kernel_intersection_table() {
        let net = highm_topology_net(true);
        let v = StaticView::from_network(&net, 0.1);
        let table = crate::signal::IntersectionTable::build(&net);
        assert_eq!(v.signals.len(), 2, "highM 有两个信控节点");
        for s in &v.signals {
            let inter = table.intersection(s.node_id).expect("节点在表里");
            assert_eq!(s.cycle_time, inter.cycle_time(), "环总长与内核同值");
            assert_eq!(s.offset, inter.offset(), "偏移与内核同值");
            assert_eq!(s.phases.len(), inter.phases_in_order().count(), "相位条数与内核一致");
            for p in &s.phases {
                let kp = inter.phase(p.phase_no).expect("相位号在表里");
                assert_eq!(p.phase_name, kp.name);
                assert_eq!(p.phase_state, kp.state);
                assert_eq!(p.next_phase, kp.next);
                assert_eq!(p.duration, kp.duration);
            }
            // 相位号升序。
            let nos: Vec<i32> = s.phases.iter().map(|p| p.phase_no).collect();
            let mut sorted = nos.clone();
            sorted.sort_unstable();
            assert_eq!(nos, sorted, "phases 按 phase_no 升序");
        }
    }

    /// `has_vsl_zone` 的**唯一 owner** 是 `sim::vsl::has_vsl_zone`（内核方法 + 只读投影共用），
    /// 判据 = 存在带加速车道的路段。
    ///
    /// 夹具恒真陷阱（TD-222 / C4，T-147B）：旧版只拿 `highm_topology_net(true)`（无加速车道）
    /// 断言「投影 == 内核」——两侧恒 `false`，把任一侧改坏都看不出来。本测试用三夹具 + 字面
    /// `true`/`false` 钉死真/假两向：
    /// 1. 无加速车道 → 三者全 `false`（`highm_topology_net(true)` 本身不带 RSU ⇒ 投影 `rsu=None`，
    ///    旧版测试只走 `(None, None) => {}` 空分支、从未断言过 `has_vsl_zone`——这就是恒真空转；
    ///    「有 RSU 无加速」的假向由 `net_with_rsu_and_acceleration_lane()` 关掉 acceleration 取得）；
    /// 2. 有加速车道网（road 1 lane 1）→ 三者全 `true`；
    /// 3. 无 RSU 的加速车道网 → 判据只看加速车道，`sim.has_vsl_zone()` 仍 `true`、投影 `rsu=None`；
    /// 4. 加速车道落在有上游的路段（road 2 有 5→2 / 1→2 两个 connector）→ `vsl_upstream` 非空
    ///    与 `has_vsl_zone() == true` 同时成立：删掉旧 `|| !vsl_upstream.is_empty()` 子句不改真向语义。
    #[test]
    fn rsu_view_has_vsl_zone_matches_the_kernel_predicate() {
        // 组 1a：highm 裸网（无 RSU、无加速车道）⇒ 投影 rsu=None，两侧判据全 false。
        let net = highm_topology_net(true);
        assert!(net.rsu.is_none(), "夹具事实：highm_topology_net(true) 不带 RSU（旧测试因此空转）");
        let sim = Simulator::new(net.clone(), 0.1);
        let v = StaticView::from_network(&net, 0.1);
        assert!(v.rsu.is_none(), "无 RSU ⇒ 投影 rsu=None");
        assert_eq!(sim.has_vsl_zone(), false, "无加速车道 ⇒ 内核 false");
        assert_eq!(crate::sim::vsl::has_vsl_zone(&net), false, "无加速车道 ⇒ owner 纯函数 false");

        // 组 1b：有 RSU 但无加速车道（把夹具的 acceleration 关掉）⇒ 假向要真的打到投影字段上。
        let mut net = net_with_rsu_and_acceleration_lane();
        for road in net.roads.values_mut() {
            for lane in road.lanes.iter_mut() {
                lane.acceleration = false;
            }
        }
        let sim = Simulator::new(net.clone(), 0.1);
        let v = StaticView::from_network(&net, 0.1);
        let rsu = net.rsu.as_ref().expect("夹具前提：带 RSU");
        let view = v.rsu.as_ref().expect("投影与路网的 RSU 存在性必须一致");
        assert_eq!(view.name, rsu.name);
        assert_eq!(view.radius, rsu.radius);
        assert_eq!(view.enabled, rsu.enabled);
        assert_eq!(view.has_vsl_zone, false, "有 RSU 无加速车道 ⇒ 投影 false");
        assert_eq!(sim.has_vsl_zone(), false, "有 RSU 无加速车道 ⇒ 内核 false");
        assert_eq!(crate::sim::vsl::has_vsl_zone(&net), false, "有 RSU 无加速车道 ⇒ owner 纯函数 false");

        // 组 2：road 1 lane 1 acceleration=true ⇒ 真向。
        let net = net_with_rsu_and_acceleration_lane();
        let sim = Simulator::new(net.clone(), 0.1);
        let v = StaticView::from_network(&net, 0.1);
        let view = v.rsu.as_ref().expect("夹具前提：带 RSU");
        assert_eq!(view.has_vsl_zone, true, "有加速车道 ⇒ 投影 true");
        assert_eq!(sim.has_vsl_zone(), true, "有加速车道 ⇒ 内核 true");
        assert_eq!(crate::sim::vsl::has_vsl_zone(&net), true, "有加速车道 ⇒ owner 纯函数 true");

        // 组 3：无 RSU 的加速车道网 ⇒ 判据与 RSU 在不在无关。
        let mut net = net_with_rsu_and_acceleration_lane();
        net.rsu = None;
        let sim = Simulator::new(net.clone(), 0.1);
        let v = StaticView::from_network(&net, 0.1);
        assert!(v.rsu.is_none(), "无 RSU ⇒ 投影 rsu=None");
        assert_eq!(sim.has_vsl_zone(), true, "无 RSU 但有加速车道 ⇒ 内核仍 true");
        assert_eq!(crate::sim::vsl::has_vsl_zone(&net), true, "无 RSU 但有加速车道 ⇒ owner 仍 true");

        // 组 4：加速车道在 road 2（有 5→2 / 1→2 connector）⇒ vsl_upstream 非空且 has_vsl_zone=true。
        let mut net = net_with_rsu_and_acceleration_lane();
        if let Some(road) = net.roads.get_mut(&2) {
            if let Some(lane) = road.lanes.iter_mut().find(|l| l.no == 1) {
                lane.acceleration = true;
            }
        }
        let sim = Simulator::new(net.clone(), 0.1);
        let v = StaticView::from_network(&net, 0.1);
        let view = v.rsu.as_ref().expect("夹具前提：带 RSU");
        assert!(
            !sim.vsl.vsl_upstream.is_empty(),
            "夹具前提：加速车道在 road 2 ⇒ connector 5→2 / 1→2 写入 vsl_upstream"
        );
        assert_eq!(sim.has_vsl_zone(), true, "vsl_upstream 非空时 has_vsl_zone 仍 true");
        assert_eq!(crate::sim::vsl::has_vsl_zone(&net), true, "owner 判据与内核一致");
        assert_eq!(view.has_vsl_zone, true, "投影一致");
    }

    #[test]
    fn vehicle_types_are_deduplicated_and_sorted() {
        // **夹具必须带 ≥2 个车型且含重复 id**：`net_with_points` 只注入 1 个
        // `VehicleType::default()`，在长度 1 的 `Vec` 上 `dedup()` / `sort()` 都是空转，
        // 断言恒真 —— 把去重分支改成 `if false && …` 实测过：仍然全绿。
        let mut net = net_with_points(300.0, 2, &[]);
        let first = VehicleType::default(); // id = 3
        let mut bigger = VehicleType::default();
        bigger.id = 7;
        bigger.class_name = "大货车".to_string();
        bigger.max_speed = 22.22;
        bigger.length = 12.0;
        // 与 id = 3 重复，但字段不同：去重必须「首个胜出」，不能取到这一份。
        let mut duplicate = VehicleType::default();
        duplicate.max_speed = 11.11;
        duplicate.length = 99.0;
        net.car_inputs[0].vehicle_types = vec![bigger, first, duplicate];

        let v = StaticView::from_network(&net, 0.1);
        let ids: Vec<i32> = v.vehicle_types.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![3, 7], "车型 id 去重后按升序");

        let three = v.vehicle_types.iter().find(|t| t.id == 3).expect("3 号在表里");
        assert_eq!(
            three.max_speed, 33.33,
            "重复 id 必须首个胜出（不是后出现的那份）"
        );
        assert_eq!(three.class_name, "家用小轿车");
        let seven = v.vehicle_types.iter().find(|t| t.id == 7).expect("7 号在表里");
        assert_eq!(seven.class_name, "大货车");
        assert_eq!(seven.length, 12.0);
    }

    #[test]
    fn capture_points_are_sorted_and_empty_on_a_net_without_them() {
        let plain = net_with_points(300.0, 2, &[]);
        assert!(
            StaticView::from_network(&plain, 0.1).capture_points.is_empty(),
            "无采集点的路网 ⇒ 空表"
        );
        let with_points = net_with_points(300.0, 2, &[(30, 1, 1, 100.0), (10, 1, 2, 50.0)]);
        let v = StaticView::from_network(&with_points, 0.1);
        let ids: Vec<i32> = v.capture_points.iter().map(|p| p.id).collect();
        assert_eq!(ids, vec![10, 30], "capture_points 按 id 升序（不是插入序）");
        let p = v.capture_points.iter().find(|p| p.id == 30).expect("30 号在表里");
        assert_eq!(p.road_no, 1);
        assert_eq!(p.lane_no, 1);
        assert_eq!(p.location, 100.0);
    }

    #[test]
    fn view_static_is_a_pure_projection_of_the_simulator() {
        let net = highm_topology_net(true);
        let sim = Simulator::new(net.clone(), 0.1);
        let from_sim = sim.view_static();
        let from_net = StaticView::from_network(&net, 0.1);
        assert_eq!(from_sim, from_net, "view_static 必须等价于 from_network(&net, dt)");
        assert_eq!(from_sim.dt, sim.dt());
        assert_eq!(from_sim.end_time, net.end_time);
    }

    // ---- FrameView ----

    /// 给路网挂一个 RSU，并给路段 1 的 1 号车道打上 `acceleration` 标记 ——
    /// 后者是 VSL 控制区的**唯一**判据（`vsl_zone_edges`），用来让
    /// `has_vsl_zone` 断言真的走「为真」那一支（否则两边都是 `false`，断言形同虚设）。
    fn net_with_rsu_and_acceleration_lane() -> Network {
        let mut net = highm_topology_net(true);
        net.rsu = Some(crate::network::Rsu {
            name: "RSU_1".to_string(),
            rsu_no: 1,
            x: 0.0,
            y: 0.0,
            radius: 300.0,
            road_no: 1,
            enabled: true,
            radio: crate::network::RadioConfig::default(),
        });
        if let Some(road) = net.roads.get_mut(&1) {
            if let Some(lane) = road.lanes.iter_mut().find(|l| l.no == 1) {
                lane.acceleration = true;
            }
        }
        net
    }

    #[test]
    fn frame_header_fields_come_straight_from_the_kernel() {
        let net = highm_topology_net(true);
        let mut sim = Simulator::new(net, 0.1);
        for _ in 0..5 {
            sim.step();
        }
        let f = sim.view_frame(7);
        assert_eq!(f.schema_version, VIEW_SCHEMA_VERSION);
        assert_eq!(f.seq, 7, "seq 由调用方传入并原样带出（内核不持有帧计数器）");
        assert_eq!(f.sim_time, sim.current_time(), "sim_time = current_time()");
    }

    #[test]
    fn frame_vehicles_mirror_the_observer_seam_and_are_sorted_by_id() {
        let net = highm_topology_net(true);
        let mut sim = Simulator::new(net, 0.1);
        for (id, lane, pos) in [("v3", 1, 10.0), ("v1", 2, 20.0), ("v2", 3, 30.0)] {
            put_car(&mut sim, id, 1, lane, pos);
        }
        // 再加一辆**连接器相位**车：否则下面的 `conn` 断言只覆盖 `None` 一侧，
        // 把 `conn: v.conn.map(ConnRef::from)` 换成 `conn: None` 也不会红（变异实测发现）。
        // `edge`/`lane` 用**下游**（2/1）：内核在连接器相位就是这么置的，夹具必须自洽。
        put_car(&mut sim, "v4", 2, 1, -2.0);
        sim.test_vehicles_mut().get_mut("v4").expect("车在表里").conn =
            Some(Conn { from_edge: 1, from_lane: 1, to_edge: 2, to_lane: 1, len: 5.0 });
        let f = sim.view_frame(1);
        let samples = sim.vehicle_samples();
        assert_eq!(f.vehicles.len(), sim.vehicle_count());
        assert_eq!(f.vehicles.len(), samples.len());
        let ids: Vec<&str> = f.vehicles.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, vec!["v1", "v2", "v3", "v4"], "vehicles 按 id 字典序升序");
        for (fv, s) in f.vehicles.iter().zip(samples.iter()) {
            assert_eq!(fv.id, s.id, "两侧顺序必须逐项对应");
            let (x, y) = s.x_y();
            assert_eq!(fv.x, x, "x 必须与观察者 seam 逐位相等");
            assert_eq!(fv.y, y, "y 必须与观察者 seam 逐位相等");
            assert_eq!(fv.heading, s.heading_radian(), "heading 必须逐位相等");
            assert_eq!(fv.edge, s.vehicle.edge);
            assert_eq!(fv.lane, s.vehicle.lane);
            assert_eq!(fv.pos, s.vehicle.pos);
            assert_eq!(fv.speed, s.vehicle.speed);
            assert_eq!(fv.accel, s.vehicle.accel);
            assert_eq!(fv.type_id, s.vehicle.params.type_id);
            assert_eq!(fv.length, s.vehicle.params.length);
            assert_eq!(fv.width, s.vehicle.params.width);
            assert_eq!(
                fv.conn,
                s.vehicle.conn.map(ConnRef::from),
                "投影必须整体带出内核的 conn（两侧同用 From<Conn>，本断言只能抓「漏投影」；\
                 映射本身由下面两条硬编码字面量的测试守住）"
            );
        }
    }

    /// 回归（ADR-13 假阳性支）：`conn: None && pos < 0` **不是**连接器相位。
    ///
    /// `addVehicle` 的 `position` 不校验范围（`vehicle.rs` 的 `Vehicle::on_road_phase` 文档里有实测），
    /// 这类车在路段上。旧实现按 `pos < 0.0` 报 `on_connector = true` ⇒ 把路段车报成连接器车。
    #[test]
    fn frame_vehicle_with_negative_pos_but_no_conn_is_not_on_a_connector() {
        let net = highm_topology_net(true);
        let mut sim = Simulator::new(net, 0.1);
        put_car(&mut sim, "c1", 2, 1, -5.0);
        let f = sim.view_frame(1);
        let v = f.vehicles.iter().find(|v| v.id == "c1").expect("车在帧里");
        assert_eq!(v.pos, -5.0, "退化落位的负里程原样带出，不得夹到 0");
        assert!(
            v.conn.is_none(),
            "`conn: None` ⇒ 在路段车道上；负里程是未校验投放的退化落位，不是连接器相位"
        );
        assert!(v.x.is_finite() && v.y.is_finite(), "负里程坐标仍然有限");
    }

    /// 回归（ADR-13 假阴性支）：`conn: Some && pos == 0.0`（端点重合）**是**连接器相位。
    ///
    /// 旧实现按 `pos < 0.0` 报 `false`，与 `on_road_phase()` 的 `false` 叠加 ⇒ 两个谓词同时说
    /// 「不是连接器也不是路段」。端点重合由 `Landing::on_connector` 产生（TD-101 判定当前路网不可达，
    /// 换路网必须复核）—— 这里用测试夹具直接构造该状态。
    #[test]
    fn frame_vehicle_on_connector_endpoint_is_still_on_the_connector() {
        let net = highm_topology_net(true);
        let mut sim = Simulator::new(net, 0.1);
        put_car(&mut sim, "c1", 2, 1, 0.0);
        let conn = Conn { from_edge: 1, from_lane: 2, to_edge: 2, to_lane: 1, len: 5.0 };
        sim.test_vehicles_mut().get_mut("c1").expect("车在表里").conn = Some(conn);
        let f = sim.view_frame(1);
        let v = f.vehicles.iter().find(|v| v.id == "c1").expect("车在帧里");
        assert_eq!(v.pos, 0.0, "端点重合：里程恰为 0");
        assert_eq!(
            v.conn,
            Some(ConnRef { from_edge: 1, from_lane: 2, to_edge: 2, to_lane: 1 }),
            "身份必须原样带出四元组（`len` 不进 DTO，经 join 到 StaticView.connectors 取）"
        );
    }

    /// 回归（ADR-13 正向支）：真实连接器相位（`pos < 0` 且 `conn: Some`）的字段逐项正确。
    #[test]
    fn frame_vehicle_on_a_connector_keeps_a_negative_pos_and_its_identity() {
        let net = highm_topology_net(true);
        let mut sim = Simulator::new(net, 0.1);
        put_car(&mut sim, "c1", 2, 1, -3.5);
        let conn = Conn { from_edge: 1, from_lane: 2, to_edge: 2, to_lane: 1, len: 5.0 };
        sim.test_vehicles_mut().get_mut("c1").expect("车在表里").conn = Some(conn);
        let f = sim.view_frame(1);
        let v = f.vehicles.iter().find(|v| v.id == "c1").expect("车在帧里");
        assert_eq!(v.pos, -3.5, "连接器上的 pos 原样为负，不得夹到 0");
        assert_eq!(
            v.conn,
            Some(ConnRef { from_edge: 1, from_lane: 2, to_edge: 2, to_lane: 1 }),
            "相位由身份回答，不由 pos 的符号重推"
        );
        assert!(v.x.is_finite() && v.y.is_finite(), "连接器上坐标仍然有限");
    }

    #[test]
    fn frame_events_are_the_kernel_tick_increments() {
        let net = net_with_points(300.0, 2, &[]);
        let mut sim = Simulator::new(net, 0.1);
        // 刚建好、没步进：本步增量表为空。
        let f0 = sim.view_frame(0);
        assert!(f0.events.departed.is_empty(), "未步进 ⇒ 无驶入");
        assert!(f0.events.arrived.is_empty(), "未步进 ⇒ 无驶出");
        assert_eq!(f0.events.departed, sim.test_departed_tick());
        assert_eq!(f0.events.arrived, sim.test_arrived_tick());
        // 步进后仍必须与内核本步增量表逐元素相等（不是累计）。
        sim.step();
        let f1 = sim.view_frame(1);
        assert_eq!(f1.events.departed, sim.test_departed_tick());
        assert_eq!(f1.events.arrived, sim.test_arrived_tick());
    }

    #[test]
    fn frame_signals_report_the_current_light_per_link() {
        let net = highm_topology_net(true);
        let sim = Simulator::new(net, 0.1);
        let f = sim.view_frame(1);
        assert_eq!(f.signals.len(), 2, "两个信控节点");
        let ids: Vec<i32> = f.signals.iter().map(|s| s.node_id).collect();
        assert_eq!(ids, vec![1, 2], "signals 按 node_id 升序");
        for s in &f.signals {
            let inter = sim
                .test_signals()
                .intersection(s.node_id)
                .expect("节点在表里");
            assert_eq!(s.phase, inter.now_phase(), "phase = now_phase()");
            let cur = inter
                .phase(s.phase)
                .expect("夹具前提：highm 两节点都有相位环且当前相位在表内");
            assert_eq!(s.phase_duration, cur.duration, "phase_duration = phase(phase).duration");
            assert_eq!(s.next_phase, cur.next, "next_phase = phase(phase).next");
            assert_eq!(s.cycle_time, inter.cycle_time(), "cycle_time = 内核运行期 cycle_time()");
            assert_eq!(s.lights.len(), inter.now_lights().count(), "灯位数一致");
            for l in &s.lights {
                let expect = match inter.light_at(l.link_index).expect("灯位存在") {
                    crate::signal::Light::Red => "red",
                    crate::signal::Light::Yellow => "yellow",
                    crate::signal::Light::Green => "green",
                };
                assert_eq!(l.light, expect, "灯色映射与 light_at() 一致");
                assert!(
                    matches!(l.light.as_str(), "red" | "yellow" | "green"),
                    "灯色取值域严格为 red/yellow/green，实得 {}",
                    l.light
                );
            }
            // 灯位升序。
            let links: Vec<i32> = s.lights.iter().map(|l| l.link_index).collect();
            let mut sorted = links.clone();
            sorted.sort_unstable();
            assert_eq!(links, sorted, "lights 按 link_index 升序");
        }
    }

    /// `SignalStateView` 的**运行期**相位时钟（TD-223 / ADR-15）：帧侧看得到 `setPhaseDuration` 的
    /// 改写，静态侧（`StaticView.signals`，`&Network` 纯函数产物）看不到 —— 两层不再相同。
    #[test]
    fn signal_state_carries_the_runtime_phase_clock() {
        let net = highm_topology_net(true); // 两节点、各两相位（1↔2），duration 各 20 s
        let mut sim = Simulator::new(net.clone(), 0.1);
        let sv = StaticView::from_network(&net, 0.1);

        // 初始帧：node 1 与 node 2 都是 20 / 2 / 40，并与静态 SignalNodeView 一致。
        let f0 = sim.view_frame(0);
        assert_eq!(f0.signals.len(), 2);
        for s in &f0.signals {
            assert_eq!(s.phase, 1, "初始相位号");
            assert_eq!(s.phase_duration, 20, "初始相位时长（XML duration=20）");
            assert_eq!(s.next_phase, 2, "当前相位的下一相位号");
            assert_eq!(s.cycle_time, 40, "初始环总时长 = 20 + 20");
            let stat = sv
                .signals
                .iter()
                .find(|x| x.node_id == s.node_id)
                .expect("夹具前提：静态侧有同 id 节点");
            assert_eq!(stat.cycle_time, s.cycle_time, "初始时两层一致");
            let p = stat
                .phases
                .iter()
                .find(|p| p.phase_no == s.phase)
                .expect("夹具前提：静态相位表含当前相位");
            assert_eq!(p.duration, s.phase_duration, "初始时相位时长一致");
            assert_eq!(p.next_phase, s.next_phase, "初始时下一相位一致");
        }
        let lights0: Vec<Vec<LinkLightView>> =
            f0.signals.iter().map(|s| s.lights.clone()).collect();

        // 运行期改 node 1 的相位 1 时长为 30 ⇒ 环总时长 30 + 20 = 50。
        sim.protocol_signal_apply_duration(1, 1, 30)
            .expect("合法改时长（相位存在且 duration > 0）");
        let f1 = sim.view_frame(1);
        let n1 = f1.signals.iter().find(|s| s.node_id == 1).expect("node 1");
        assert_eq!(n1.phase, 1, "改时长不换相位");
        assert_eq!(n1.phase_duration, 30, "帧侧看到运行期新时长 30");
        assert_eq!(n1.next_phase, 2, "下一相位号不变");
        assert_eq!(n1.cycle_time, 50, "帧侧看到运行期新环长 50");
        let n2 = f1.signals.iter().find(|s| s.node_id == 2).expect("node 2");
        assert_eq!(
            (n2.phase_duration, n2.next_phase, n2.cycle_time),
            (20, 2, 40),
            "node 2 不受影响"
        );
        for (i, s) in f1.signals.iter().enumerate() {
            assert_eq!(s.lights, lights0[i], "phase/lights 不受改时长影响");
        }

        // 静态侧看不到改写：仍是 20 / 40 ⇒ 两层不再相同，运行期值只在帧侧可读。
        let stat1 = sv.signals.iter().find(|x| x.node_id == 1).expect("静态 node 1");
        let p1 = stat1.phases.iter().find(|p| p.phase_no == 1).expect("静态相位 1");
        assert_eq!(p1.duration, 20, "静态侧 duration 仍是 XML 原值");
        assert_eq!(stat1.cycle_time, 40, "静态侧 cycle_time 仍是 XML 纯函数值");
        assert_ne!(n1.cycle_time, stat1.cycle_time, "两层不再相同（这正是加字段的原因）");
    }

    #[test]
    fn frame_lane_overlays_carry_only_written_fields_as_none_or_some() {
        let net = highm_topology_net(true);
        let mut sim = Simulator::new(net, 0.1);
        assert!(
            sim.view_frame(0).lane_overlays.is_empty(),
            "没写过 ⇒ 空表（不是「全默认值」）"
        );
        sim.lanes.set_speed_limit(2, 3, 17.5);
        sim.lanes.set_open(1, 1, false);
        let f = sim.view_frame(1);
        assert_eq!(f.lane_overlays.len(), 2, "只输出被写过的 (edge, lane)");
        let keys: Vec<(i32, i32)> = f.lane_overlays.iter().map(|o| (o.edge, o.lane)).collect();
        assert_eq!(keys, vec![(1, 1), (2, 3)], "lane_overlays 按 (edge, lane) 升序");
        let a = &f.lane_overlays[0];
        assert_eq!(a.open, Some(false), "写入的开闭覆盖值原样带出");
        assert_eq!(a.speed_limit, None, "未写字段必须是 None（不得填默认值）");
        assert_eq!(a.banned_types, None);
        let b = &f.lane_overlays[1];
        assert_eq!(b.speed_limit, Some(17.5));
        assert_eq!(b.open, None);
    }

    #[test]
    fn frame_rsu_state_matches_the_kernel_rsu_status() {
        let net = net_with_rsu_and_acceleration_lane();
        let sim = Simulator::new(net, 0.1);
        let f = sim.view_frame(0);
        let v = f.rsu.as_ref().expect("路网有 RSU ⇒ 帧里必须是 Some");
        let s = sim.rsu_status();
        assert_eq!(v.has_target, s.has_target);
        assert_eq!(v.target_kmh, s.target_kmh);
        assert_eq!(v.has_broadcast, s.has_broadcast);
        assert_eq!(v.last_broadcast_kmh, s.last_broadcast_kmh);
        assert_eq!(v.last_broadcast_time, s.last_broadcast_time);
    }

    #[test]
    fn frame_rsu_state_is_none_without_an_rsu() {
        let net = highm_topology_net(true);
        let sim = Simulator::new(net, 0.1);
        assert!(sim.view_frame(0).rsu.is_none(), "无 RSU ⇒ 帧里为 None");
    }

    #[test]
    fn frame_dynamic_tables_are_empty_and_sorted_on_a_plain_net() {
        let net = net_with_points(300.0, 2, &[]);
        let mut sim = Simulator::new(net, 0.1);
        sim.step();
        let f = sim.view_frame(1);
        assert!(f.obstacles.is_empty(), "默认路网无落石");
        assert!(f.people.is_empty(), "默认路网无外部行人");
        assert!(f.detectors.is_empty(), "默认路网无采集点");
        assert!(f.nmv.is_empty(), "默认路网无 NMV 输入");
        assert!(f.lane_overlays.is_empty(), "默认路网无车道覆盖");
    }

    #[test]
    fn frame_obstacles_people_detectors_follow_their_tables() {
        let net = net_with_points(300.0, 2, &[(30, 1, 1, 100.0), (10, 1, 2, 50.0)]);
        let mut sim = Simulator::new(net, 0.1);
        sim.people.push_add(5, 1.0, 2.0);
        sim.people.process_pending();
        sim.place_rock([10.0, 20.0], 3.0);
        let f = sim.view_frame(0);

        assert_eq!(f.detectors.len(), 2, "采集点按定义带出");
        let d_ids: Vec<i32> = f.detectors.iter().map(|d| d.id).collect();
        assert_eq!(d_ids, vec![10, 30], "detectors 按 id 升序");

        assert_eq!(f.people.len(), 1, "一个外部行人");
        let p = &f.people[0];
        assert_eq!(p.id, 5);
        assert_eq!((p.x, p.y), (1.0, 2.0), "行人坐标原样带出");

        assert_eq!(f.obstacles.len(), 1, "一块落石");
        let o = &f.obstacles[0];
        assert_eq!(o.center, [10.0, 20.0], "落石中心原样带出");
        assert!(!o.id.is_empty(), "落石 id 非空（表按 id 取值）");
        assert_eq!(o.obstacle_type, "落石", "落石类型原样带出（源码字面量）");
        assert!(
            o.points.len() >= 3,
            "落石轮廓是多边形（≥3 顶点），实得 {}",
            o.points.len()
        );
        assert!(
            o.points.iter().all(|p| p[0].is_finite() && p[1].is_finite()),
            "落石轮廓顶点必须全部有限"
        );
    }

    #[test]
    fn frame_people_are_deduplicated_and_sorted_by_id() {
        let net = net_with_points(300.0, 2, &[]);
        let mut sim = Simulator::new(net, 0.1);
        for id in [9, 3, 3, 7] {
            sim.people.push_add(id, 0.0, 0.0);
        }
        sim.people.process_pending();
        let f = sim.view_frame(0);
        let ids: Vec<i32> = f.people.iter().map(|p| p.id).collect();
        assert_eq!(ids, vec![3, 7, 9], "people 按 id 升序且去重（重复 id 取首个）");
    }

    /// **落石导出的是「追加列表」，不是「按 id 的视图」**（TD-220 / 批次 146，理由见 ADR-14）。
    ///
    /// 可失败性：把导出改成 `dedup()` / 按 id 折叠 / 反转顺序 / 按 center 排序 ⇒ 本测试必红。
    #[test]
    fn frame_obstacles_are_the_append_list_not_a_by_id_view() {
        let net = net_with_points(300.0, 2, &[]);
        let mut sim = Simulator::new(net, 0.1);
        // 三块石头，坐标互不相同且**非单调**（x/y 都不随追加序递增）⇒ 追加序、逆序、去重、
        // 折叠成 1 条、以及「为确定性加个 sort_by(center)」四种实现都能被区分开。
        for (x, y) in [(70.0, 80.0), (10.0, 20.0), (130.0, 140.0)] {
            sim.place_rock([x, y], 3.0);
        }
        let f = sim.view_frame(0);
        assert_eq!(f.obstacles.len(), 3, "追加列表：三块石头必须都在投影里（折叠成 1 条即红）");
        let centers: Vec<[f64; 2]> = f.obstacles.iter().map(|o| o.center).collect();
        assert_eq!(
            centers,
            vec![[70.0, 80.0], [10.0, 20.0], [130.0, 140.0]],
            "顺序必须是追加顺序（重排 / 按坐标排序即红）"
        );
        let ids: Vec<&str> = f.obstacles.iter().map(|o| o.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![crate::obstacle::ROCK_ID; 3],
            "每块落石的 id 恒为 Rock_0 ⇒ id 不是键，不能用它去重"
        );
    }

    /// 批次 166 / ADR-16：`FrameView.nmv` 投影内核 `NmvRuntime::agents()`，按 `id` 升序，
    /// 逐字段等于内核值（含**度**口径的 `angle`、类型 id、外部控制标记）。
    ///
    /// 可失败性：漏投影 / 按插入序不排序 / angle 改成弧度 / 外部标记写反 / 类型 id 写死 ⇒ 必红。
    #[test]
    fn frame_nmv_projects_the_runtime_agents_sorted_by_id() {
        // 无 NMV 输入 ⇒ 运行时未绑定 ⇒ 空表（不是「没采集」）。
        let plain = net_with_points(300.0, 2, &[]);
        let sim = Simulator::new(plain, 0.1);
        assert!(sim.view_frame(0).nmv.is_empty(), "无 NMV 运行时 ⇒ nmv 为空表");

        let mut net = net_with_points(300.0, 2, &[]);
        net.nmv_inputs = vec![crate::nmv_runtime::NmvInput {
            start_time: 0,
            end_time: 1,
            road_no: 1,
            fino: 1,
            fi_name: "非机动车输入1".to_string(),
            volume: 1,
        }];
        let mut sim = Simulator::new(net, 0.1);
        assert!(sim.nmv().is_some(), "非空 NMV 输入表必须绑定运行时");
        assert!(sim.view_frame(0).nmv.is_empty(), "尚未生成个体时 nmv 为空表");

        // 首步生成 id=1 的自然个体；再乱序外部添加 id=9 / id=3（角度 45° / 90°）。
        sim.step();
        {
            let rt = sim.nmv_mut().expect("NMV 运行时已绑定");
            rt.add_external(9, 2, 12.5, -3.25, 45.0).expect("外部添加 id=9");
            rt.add_external(3, 3, -1.0, 2.0, 90.0).expect("外部添加 id=3");
        }
        let f = sim.view_frame(1);
        let ids: Vec<i32> = f.nmv.iter().map(|n| n.id).collect();
        assert_eq!(ids, vec![1, 3, 9], "nmv 按 id 升序（插入序为 1,9,3）");
        assert_eq!(f.nmv.len(), 3, "三个个体都在投影里");

        // 逐字段等于内核 NmvAgent（不重算几何，不四舍五入）。
        let rt = sim.nmv().expect("NMV 运行时已绑定");
        for view in &f.nmv {
            let kernel = rt
                .agents()
                .find(|a| a.id == view.id)
                .unwrap_or_else(|| panic!("投影里的 id {} 在内核不存在", view.id));
            assert_eq!(view.x, kernel.x, "x 逐字段相等（id {}）", view.id);
            assert_eq!(view.y, kernel.y, "y 逐字段相等（id {}）", view.id);
            assert_eq!(view.angle, kernel.angle, "angle 逐字段相等（度，id {}）", view.id);
            assert_eq!(view.speed, kernel.speed, "speed 逐字段相等（id {}）", view.id);
            assert_eq!(
                view.type_id, kernel.non_motor_type_id,
                "type_id 来自 non_motor_type_id（id {}）",
                view.id
            );
            assert_eq!(
                view.external_controlled, kernel.external_controlled,
                "external_controlled 逐字段相等（id {}）",
                view.id
            );
        }
        let by_id = |id: i32| f.nmv.iter().find(|n| n.id == id).expect("存在");
        // 正例锚点：外部 id=9 角度 45°（若误转弧度会变成 0.785…）且标记 external=true；
        // 自然生成的 id=1 标记 external=false。
        assert!((by_id(9).angle - 45.0).abs() < 1e-9, "angle 必须是度口径（45°）");
        assert_eq!(by_id(9).type_id, 2, "外部 id=9 类型 2");
        assert!(by_id(9).external_controlled, "外部注入个体 external_controlled=true");
        assert!(!by_id(1).external_controlled, "自然生成个体 external_controlled=false");
    }

    /// 批次 166 / ADR-16：抓帧不改变 NMV 运行时（不推进 RNG、不 step）。
    ///
    /// 反自欺：必须有帧含 NMV 个体、且个体位置随步真的变了（否则「两边都空/都不动」也能通过）。
    #[test]
    fn view_frame_with_nmv_is_read_only() {
        let mut net = net_with_points(300.0, 2, &[]);
        net.nmv_inputs = vec![crate::nmv_runtime::NmvInput {
            start_time: 0,
            end_time: 5,
            road_no: 1,
            fino: 1,
            fi_name: "非机动车输入1".to_string(),
            volume: 5,
        }];
        let mut watched = Simulator::new(net.clone(), 0.1);
        let mut control = Simulator::new(net, 0.1);
        let mut frames = Vec::new();
        for seq in 0..100u64 {
            watched.step();
            frames.push(watched.view_frame(seq));
            control.step();
        }
        assert!(
            frames.iter().any(|f| !f.nmv.is_empty()),
            "100 帧里必须至少有一帧含 NMV 个体（否则本测试无判别力）"
        );
        let first = frames.iter().find(|f| !f.nmv.is_empty()).expect("有 NMV 帧");
        let last = frames.iter().rev().find(|f| !f.nmv.is_empty()).expect("有 NMV 帧");
        assert!(
            first.nmv.iter().any(|a| last
                .nmv
                .iter()
                .any(|b| b.id == a.id && (b.x != a.x || b.y != a.y))),
            "同一 id 的位置必须随步推进变化（否则「两边都不动」也能通过）"
        );
        assert_eq!(
            watched.view_frame(100).nmv,
            control.view_frame(100).nmv,
            "每步抓帧与不抓帧的 NMV 终态必须逐字段相等"
        );
    }

    /// 批次 168 / ADR-17：`FrameView.detectors` 带当前秒（`time.round()`）的车辆数与平均速度，
    /// 逐字段等于内核 `num_at` / `avg_at`；无样本 `0 / None`；换秒后旧秒值不再出现。
    ///
    /// 可失败性：漏填 / 取错秒（用 `current_time()` 而非 `time`）/ `None` 填成 `-1.0` / 换秒不清旧值 ⇒ 必红。
    #[test]
    fn frame_detector_views_carry_the_current_second_values() {
        let net = net_with_points(300.0, 2, &[(30, 1, 1, 100.0), (10, 1, 2, 50.0)]);
        let mut sim = Simulator::new(net, 0.1);
        sim.set_test_time(3.0);
        // 第 3 秒：采集点 30 记录 2 辆车（速度 10 与 20 ⇒ 均值 15），采集点 10 无样本。
        sim.detector.sample(1, 1, 99.0, 101.0, 10.0, 3);
        sim.detector.sample(1, 1, 99.0, 101.0, 20.0, 3);
        let f = sim.view_frame(0);
        let ids: Vec<i32> = f.detectors.iter().map(|d| d.id).collect();
        assert_eq!(ids, vec![10, 30], "detectors 按 id 升序");
        let d30 = f.detectors.iter().find(|d| d.id == 30).expect("采集点 30");
        let p30 = sim.detector.point(30).expect("内核采集点 30");
        assert_eq!(d30.vehicle_num, 2, "当前秒车辆数");
        assert_eq!(d30.vehicle_num, p30.num_at(3), "逐字段等于内核 num_at");
        assert_eq!(d30.average_speed, Some(15.0), "当前秒按车等权均值 (10+20)/2");
        assert_eq!(d30.average_speed, p30.avg_at(3), "逐字段等于内核 avg_at");
        assert_eq!((d30.road_no, d30.lane_no), (1, 1));
        let d10 = f.detectors.iter().find(|d| d.id == 10).expect("采集点 10");
        assert_eq!(d10.vehicle_num, 0, "无样本秒车辆数 0");
        assert_eq!(d10.average_speed, None, "无样本秒均速为 None（不是 -1.0）");

        // `time_step != 0` 时仍取 `self.time` 的整秒桶，**不是** `current_time() = time + time_step`：
        // 5 步后 time_step=0.5、current_time()=3.5（round 得 4），若投影误用 current_time 会读到第 4 秒空桶。
        for _ in 0..5 {
            sim.step();
        }
        assert!(
            (sim.current_time() - 3.5).abs() < 1e-9,
            "前提：current_time()=3.5，实得 {}",
            sim.current_time()
        );
        let f_step = sim.view_frame(1);
        let d30_step = f_step.detectors.iter().find(|d| d.id == 30).expect("采集点 30");
        assert_eq!(d30_step.vehicle_num, 2, "time_step≠0 仍读第 3 秒桶（不是 current_time 的 3.5→4）");
        assert_eq!(d30_step.average_speed, Some(15.0), "time_step≠0 仍读第 3 秒均速");

        // 换到第 4 秒：旧秒值不再出现。
        sim.set_test_time(4.0);
        let f4 = sim.view_frame(1);
        let d30_4 = f4.detectors.iter().find(|d| d.id == 30).expect("采集点 30");
        assert_eq!(d30_4.vehicle_num, 0, "换秒后车辆数清零");
        assert_eq!(d30_4.average_speed, None, "换秒后无旧均速");

        // 第 4 秒记录单样本：均值=该样本速度。
        sim.detector.sample(1, 2, 49.0, 51.0, 7.5, 4);
        let f5 = sim.view_frame(2);
        let d10_5 = f5.detectors.iter().find(|d| d.id == 10).expect("采集点 10");
        assert_eq!(d10_5.vehicle_num, 1);
        assert_eq!(d10_5.average_speed, Some(7.5));
        let d30_5 = f5.detectors.iter().find(|d| d.id == 30).expect("采集点 30");
        assert_eq!(d30_5.vehicle_num, 0, "未在新秒记录的采集点仍为 0");
        assert_eq!(d30_5.average_speed, None);
    }

    // ---- 只读等价性（G1 的行为证据） ----

    /// 有真实交通的合成路网：一条 300 m 双车道路 + 需求源。
    ///
    /// `volume = 33` ⇒ λ = 33/11 = 3 辆/秒（`straight_net` 的 λ 口径），10 s 内落地约 30 辆
    /// —— 足够让「步进 → 换道 → 到达」整条链路跑起来，同时不至于把路挤死。
    fn traffic_net() -> Network {
        straight_net(1, 300.0, 2, 33.0)
    }

    /// **把两个 `Simulator` 的全部可观测状态压成一个可比较的字符串。**
    ///
    /// `SimStats` / `SpawnStats` 只派生 `Debug, Default, Clone`（没有 `PartialEq`），
    /// 所以这里走 `{:?}` 而不是 `==`：`Debug` 输出对同一份状态是逐字节确定的，
    /// 用作等价性判据足够强（任何计数器差 1 都会体现出来）。
    fn fingerprint(sim: &Simulator) -> String {
        let mut s = String::new();
        s.push_str(&format!("time={:?}\n", sim.current_time()));
        s.push_str(&format!("n={}\n", sim.vehicle_count()));
        s.push_str(&format!("stats={:?}\n", sim.stats()));
        s.push_str(&format!("spawn={:?}\n", sim.spawn_stats()));
        for sample in sim.vehicle_samples() {
            let (x, y) = sample.x_y();
            let v = sample.vehicle;
            s.push_str(&format!(
                "v {} {} {} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}\n",
                sample.id,
                v.edge,
                v.lane,
                v.pos,
                x,
                y,
                v.speed,
                v.accel,
                v.distance,
                v.route_edge,
                v.change.is_some(),
            ));
        }
        s
    }

    /// **本模块的核心只读证据**：抓帧不改变仿真。
    ///
    /// 同参数起两个 `Simulator`（`new` 完全确定性：种子、投放、动力学全部由 `net` + `dt`
    /// 决定），A 每步抓一帧、B 一步不抓，100 步后逐字段比较终态。
    ///
    /// 为什么这条比「G1 不变」更强：G1 只覆盖 `traj_diag` 这一条默认路径（它根本不调
    /// `view_frame`），而本测试直接证明「调用 `view_frame` 本身没有副作用」。
    ///
    /// 反自欺守卫（**这条测试自己必须能红**）：
    /// - 断言 A 抓到的帧**真的非空**（有车、有驶入事件）—— 否则「两边都空」也能通过；
    /// - 断言 A 的车辆位置在 100 步里**真的变了** —— 否则「静止不动」也能通过。
    #[test]
    fn view_frame_is_read_only_against_a_parallel_simulator() {
        let net = traffic_net();
        let mut watched = Simulator::new(net.clone(), 0.1);
        let mut control = Simulator::new(net, 0.1);

        let mut frames: Vec<FrameView> = Vec::with_capacity(100);
        for seq in 0..100u64 {
            watched.step();
            frames.push(watched.view_frame(seq));
            control.step();
        }

        // --- 反自欺守卫：这批帧必须是有内容的 ---
        assert!(
            frames.iter().any(|f| !f.vehicles.is_empty()),
            "100 帧里必须至少有一帧有车（否则本测试形同虚设）"
        );
        assert!(
            frames.iter().any(|f| !f.events.departed.is_empty()),
            "100 步里必须有驶入事件（否则投放链路没被覆盖）"
        );
        let first_nonempty = frames
            .iter()
            .find(|f| !f.vehicles.is_empty())
            .expect("已断言存在");
        let last = frames.last().expect("100 帧非空");
        let moved = first_nonempty
            .vehicles
            .iter()
            .any(|a| last.vehicles.iter().any(|b| b.id == a.id && b.x != a.x));
        assert!(moved, "车辆位置必须在 100 步里真的变化（否则『静止』也能通过）");

        // --- 等价性判据 ---
        assert_eq!(
            fingerprint(&watched),
            fingerprint(&control),
            "每步抓帧不得改变仿真的任何可观测状态"
        );
        assert_eq!(
            watched.vehicle_samples().len(),
            control.vehicle_samples().len(),
            "在网车辆数必须相同"
        );
    }

    /// `reset()` 之后「抓帧与否」仍然不影响仿真 —— 证明投影没有往内核里塞
    /// 「必须记得清理」的观察者状态。
    #[test]
    fn view_frame_is_read_only_across_a_reset() {
        let net = traffic_net();
        let mut watched = Simulator::new(net.clone(), 0.1);
        let mut control = Simulator::new(net.clone(), 0.1);

        // 先各自跑一段（watched 抓帧），把两边都推进到非初始态。
        for seq in 0..40u64 {
            watched.step();
            let _ = watched.view_frame(seq);
            control.step();
        }
        assert_eq!(fingerprint(&watched), fingerprint(&control), "reset 之前先确认等价");

        watched.reset();
        control.reset();
        assert_eq!(
            fingerprint(&watched),
            fingerprint(&control),
            "reset 之后两边必须回到同一个初始态"
        );
        assert_eq!(watched.current_time(), 0.0, "reset 把时钟归零");
        assert_eq!(watched.vehicle_count(), 0, "reset 清空在网车辆");

        // 再跑一段，继续验证抓帧无副作用。
        for seq in 0..40u64 {
            watched.step();
            let _ = watched.view_frame(seq);
            control.step();
        }
        assert_eq!(
            fingerprint(&watched),
            fingerprint(&control),
            "reset 后再抓帧仍不得改变仿真"
        );
    }

    /// 抓帧不改变仿真**轨迹**：A 抓帧、B 不抓，两边逐帧的车辆 id 序列完全相同。
    #[test]
    fn view_frame_does_not_perturb_the_vehicle_id_sequence() {
        let net = traffic_net();
        let mut watched = Simulator::new(net.clone(), 0.1);
        let mut control = Simulator::new(net, 0.1);
        for seq in 0..60u64 {
            watched.step();
            let f = watched.view_frame(seq);
            control.step();
            let ids_watched: Vec<&str> = f.vehicles.iter().map(|v| v.id.as_str()).collect();
            let mut ids_control: Vec<String> =
                control.vehicle_samples().iter().map(|s| s.id.to_string()).collect();
            ids_control.sort();
            assert_eq!(
                ids_watched, ids_control,
                "第 {seq} 步的在网车辆集合必须与对照仿真器完全一致"
            );
        }
    }

    // ---- 序列化契约 ----

    /// 两个视图都必须能 `to_string` → `from_str` 还原成**逐字段相等**的值。
    ///
    /// 这是「跨进程消费」的地基：GUI 拿到的 JSON 必须能还原成与内核侧同一份结构。
    #[test]
    fn static_view_and_frame_view_survive_a_json_round_trip() {
        let net = net_with_rsu_and_acceleration_lane();
        let static_view = StaticView::from_network(&net, 0.1);
        let json = serde_json::to_string(&static_view).expect("StaticView 可序列化");
        let back: StaticView = serde_json::from_str(&json).expect("StaticView 可反序列化");
        assert_eq!(back, static_view, "StaticView 往返必须逐字段相等");

        let mut sim = Simulator::new(net, 0.1);
        for _ in 0..20 {
            sim.step();
        }
        // 本夹具不投车 ⇒ 20 步后 `vehicles` 是空的，`conn` 的两种线格式都不会被往返
        // （Falsify 实测发现：`skip_serializing_if` / 字段改名都能让全套测试保持绿）。
        // 手动摆一辆连接器相位车 + 一辆路段车，并断言两种形态都在 JSON 里出现。
        put_car(&mut sim, "c1", 2, 1, -2.0);
        sim.test_vehicles_mut().get_mut("c1").expect("车在表里").conn =
            Some(Conn { from_edge: 1, from_lane: 1, to_edge: 2, to_lane: 1, len: 5.0 });
        put_car(&mut sim, "r1", 1, 1, 10.0);
        let frame = sim.view_frame(3);
        assert!(
            frame.vehicles.iter().any(|v| v.conn.is_some()),
            "往返夹具必须含一辆连接器相位车，否则 `conn: Some` 的线格式从未被测"
        );
        assert!(
            frame.vehicles.iter().any(|v| v.conn.is_none()),
            "往返夹具必须含一辆路段车，否则 `conn: None` 的线格式从未被测"
        );
        let json = serde_json::to_string(&frame).expect("FrameView 可序列化");
        assert!(
            json.contains(r#""conn":{"from_edge":1,"from_lane":1,"to_edge":2,"to_lane":1}"#),
            "连接器相位必须序列化成四元组对象，实得片段：{}",
            &json[..json.len().min(400)]
        );
        assert!(json.contains(r#""conn":null"#), "路段相位必须序列化成 null");
        let back: FrameView = serde_json::from_str(&json).expect("FrameView 可反序列化");
        assert_eq!(back, frame, "FrameView 往返必须逐字段相等");
    }

    /// **过期 schema 版本必须被拒**（`expect_view_schema_version`）。
    ///
    /// 这条机制是「抬版本保护消费者」的兑现点，而它自己此前**没有**任何测试
    /// （`deserialization_rejects_unknown_fields` 只测未知字段，且都用当前常量拼 JSON）。
    /// 批次 171 / ADR-18：`NodeView.position` 按原版 `NodeUI.showNo` 口径（相邻路段端点平均，
    /// rdConnector 引用的端点路段排除）；无命中/非有限 → `None`。
    ///
    /// 可失败性：改成读 XML `<node x/y>`（恒 0）、不排除 rdConnector（节点 2 会变 (466.67, 0)）、
    /// 用首点代替末点（节点 1 会变 (100, 0)）、把 rd 排除集改成无条件并集（节点 2 的 road4 也被排除
    /// ⇒ 变 None）⇒ 必红。
    #[test]
    fn node_views_carry_positions_from_route_endpoints_excluding_rd_connectors() {
        let xml = r#"<root>
          <routes>
            <route roadNo="1" laneNum="1" length="100" geom="[0,0,0;100,0,0]" upNodeId="0" downNodeId="1"/>
            <route roadNo="2" laneNum="1" length="100" geom="[200,0,0;300,0,0]" upNodeId="1" downNodeId="2"/>
            <route roadNo="3" laneNum="1" length="100" geom="[400,0,0;500,0,0]" upNodeId="2" downNodeId="0"/>
            <route roadNo="4" laneNum="1" length="100" geom="[600,0,0;700,0,0]" upNodeId="0" downNodeId="2"/>
          </routes>
          <nodes>
            <node num="1" tl="0" x="0.0" y="0.0" type="priority"/>
            <node num="2" tl="1" x="0.0" y="0.0" type="priority"/>
            <node num="9" tl="0" x="5.0" y="5.0" type="priority"/>
          </nodes>
          <rdConnectors>
            <rdConnector nodeId="2" fromEdge="2" fromLane="1" toEdge="3" toLane="1" length="10" speed="20" linkIndex="1"/>
            <rdConnector nodeId="2" fromEdge="4" fromLane="1" toEdge="2" toLane="1" length="10" speed="20" linkIndex="2"/>
          </rdConnectors>
        </root>"#;
        let net = crate::network::parse_network_text(xml).expect("路网可解析");
        assert_eq!(net.road_nodes.get(&2), Some(&(1, 2)), "road_nodes 解析 upNodeId/downNodeId");
        let v = StaticView::from_network(&net, 0.1);
        let pos = |num: i32| v.nodes.iter().find(|n| n.num == num).expect("节点存在").position;
        // 节点 1：road1 down 末点 (100,0) + road2 up 首点 (200,0) ⇒ (150,0)。
        assert_eq!(pos(1), Some([150.0, 0.0]));
        // 节点 2：road2 down 被 rdConnector(2→3) 排除、road3 up 被排除；rdConnector(4→2) 因原版
        // 冲突守卫不把 road4 加入排除集（无条件并集会排除它 ⇒ None）⇒ 只剩 road4 末点 (700,0)。
        assert_eq!(pos(2), Some([700.0, 0.0]), "rdConnector 端点路段排除 + 原版冲突守卫");
        // 节点 9：无相邻路段 ⇒ None（不回落 XML `<node x/y>` 的 (5,5)）。
        assert_eq!(pos(9), None, "无相邻路段 ⇒ None，不用 <node x/y>");
        // 非有限端点 ⇒ 平均非有限 ⇒ None。
        let mut bad = net.clone();
        bad.roads.get_mut(&1).expect("road1").points = vec![(0.0, 0.0), (f64::NAN, 0.0)];
        let v = StaticView::from_network(&bad, 0.1);
        let n1 = v.nodes.iter().find(|n| n.num == 1).expect("节点 1");
        assert_eq!(n1.position, None, "非有限端点 ⇒ None");
    }

    /// 这里用**字面量 1 / 2 / 3 / 4 / 5**（ADR-13 / ADR-15 / ADR-16 / ADR-17 / ADR-18 之前）构造旧帧，
    /// 不随 `VIEW_SCHEMA_VERSION` 漂移。
    #[test]
    fn deserialization_rejects_an_older_schema_version() {
        let good = format!(
            r#"{{"schema_version":{},"seq":0,"sim_time":0.0,"vehicles":[],
            "events":{{"departed":[],"arrived":[]}},"signals":[],"lane_overlays":[],
            "rsu":null,"obstacles":[],"people":[],"detectors":[],"nmv":[]}}"#,
            VIEW_SCHEMA_VERSION
        );
        serde_json::from_str::<FrameView>(&good).expect("当前版本必须可解析");
        for old in [1, 2, 3, 4, 5] {
            let older = good.replace(
                &format!(r#""schema_version":{VIEW_SCHEMA_VERSION}"#),
                &format!(r#""schema_version":{old}"#),
            );
            assert!(
                serde_json::from_str::<FrameView>(&older).is_err(),
                "旧版本 {old} 帧必须被拒，否则消费者会静默按旧语义解释新字段"
            );
        }
    }

    /// **未知字段必须被拒**（`deny_unknown_fields`）。
    ///
    /// 语义：消费者拿着旧 schema 的代码去解新内核发的帧时，宁可直接报错，
    /// 也不要静默丢掉不认识的字段然后按旧语义画出一幅错的图。
    #[test]
    fn deserialization_rejects_unknown_fields() {
        let good = format!(
            r#"{{"schema_version":{},"seq":0,"sim_time":0.0,"vehicles":[],
            "events":{{"departed":[],"arrived":[]}},"signals":[],"lane_overlays":[],
            "rsu":null,"obstacles":[],"people":[],"detectors":[],"nmv":[]}}"#,
            VIEW_SCHEMA_VERSION
        );
        // 阳性对照：不带多余字段时必须能解析（否则下面的「被拒」可能只是 JSON 本身写错了）。
        serde_json::from_str::<FrameView>(&good).expect("干净 JSON 必须可解析");

        let with_unknown = good.replace(r#""seq":0"#, r#""seq":0,"bogus":1"#);
        assert!(
            serde_json::from_str::<FrameView>(&with_unknown).is_err(),
            "顶层未知字段必须被拒"
        );

        let nested_unknown = good.replace(r#""departed":[]"#, r#""departed":[],"extra":[]"#);
        assert!(
            serde_json::from_str::<FrameView>(&nested_unknown).is_err(),
            "嵌套结构体里的未知字段同样必须被拒（deny_unknown_fields 逐层生效）"
        );

        // StaticView 同理。
        let net = highm_topology_net(true);
        let json = serde_json::to_string(&StaticView::from_network(&net, 0.1)).expect("可序列化");
        let version_key = format!(r#""schema_version":{VIEW_SCHEMA_VERSION}"#);
        let with_unknown = json.replace(&version_key, &format!("{version_key},\"bogus\":1"));
        assert!(
            serde_json::from_str::<StaticView>(&with_unknown).is_err(),
            "StaticView 的未知字段必须被拒"
        );
    }

    /// **数值可读性**：整数语义的字段在 JSON 里必须是整数，不能变成 `1.0`。
    ///
    /// 消费者可能用静态类型语言解析（`u32` / `u64` / `i32` 字段拿到 `1.0` 会直接失败）。
    /// 这条断言锁的是「字段类型选对了」，而不是某个具体实现细节。
    #[test]
    fn integer_typed_fields_serialize_without_a_decimal_point() {
        let net = highm_topology_net(true);
        let static_view = StaticView::from_network(&net, 0.1);
        let json = serde_json::to_string(&static_view).expect("可序列化");
        let version_key = format!(r#""schema_version":{VIEW_SCHEMA_VERSION}"#);
        assert!(
            json.contains(&version_key),
            "schema_version 必须序列化成整数 {VIEW_SCHEMA_VERSION}，实得 JSON 片段：{}",
            &json[..json.len().min(120)]
        );
        assert!(
            !json.contains(&format!(r#""schema_version":{VIEW_SCHEMA_VERSION}.0"#)),
            "schema_version 不得带小数点"
        );
        // 相位号 / 灯位号 / 车型 id 都是整数语义。
        assert!(json.contains(r#""phase_no":1"#), "phase_no 必须是整数");
        assert!(json.contains(r#""link_index":1"#), "link_index 必须是整数");

        let sim = Simulator::new(net, 0.1);
        let json = serde_json::to_string(&sim.view_frame(0)).expect("可序列化");
        assert!(json.contains(r#""seq":0"#), "seq 必须是整数 0");
        assert!(!json.contains(r#""seq":0.0"#), "seq 不得带小数点");
    }

    /// `deny_unknown_fields` 必须**真的挂在每个 DTO 上**，不是只挂在顶层。
    ///
    /// 直接扫源码：本模块里每个 `pub struct` 的 derive 上方都必须有该属性。
    /// 为什么要结构锁：漏挂一个嵌套 DTO 时，顶层测试仍然全绿（未知字段只在那一层被吞），
    /// 而这正是最危险的静默降级 —— 所以用源码扫描把「逐个挂上」变成机械判据。
    #[test]
    fn every_dto_declares_deny_unknown_fields() {
        let src = include_str!("../view.rs");
        // 先收成 `Vec` 再反向索引：`src.lines().take(i).rev()` 不行 —— `Take<Lines>` 既不是
        // `DoubleEndedIterator` 也不是 `ExactSizeIterator`（E0277/E0599）。
        let lines: Vec<&str> = src.lines().collect();
        let mut structs = 0usize;
        for (i, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if !trimmed.starts_with("pub struct ") {
                continue;
            }
            structs += 1;
            // 向前找最近的非空、非文档注释行：必须看到 deny_unknown_fields 在 derive 组里。
            //
            // **跳过判据必须排在 `contains` 之前**：反过来的话，窗口里任何一行文档注释只要
            // 提到 `deny_unknown_fields` 这四个字就会被当成「已挂属性」—— 本文件里就有这种
            // 写法（`VIEW_SCHEMA_VERSION` 附近的结构说明），漏挂也能通过。
            let mut found = false;
            for back in lines[..i].iter().rev().take(4) {
                let t = back.trim();
                if t.is_empty() || t.starts_with("///") || t.starts_with("//") {
                    continue;
                }
                if t.contains("deny_unknown_fields") {
                    found = true;
                    break;
                }
            }
            assert!(
                found,
                "第 {} 行的 `{}` 缺少 `#[serde(deny_unknown_fields)]`（必须紧邻 derive 组）",
                i + 1,
                trimmed
            );
        }
        assert!(structs >= 12, "至少应扫到 12 个 DTO，实得 {structs}");
    }

    // ============ TD-216 / 批次 142 + TD-221 / 批次 147：投影 DTO ↔ 源类型字段集绑定 ============

    /// 一条 DTO ↔ 源类型的字段集绑定声明（TD-216 / 批次 142；TD-221 / T-147D 扩到帧侧）。
    ///
    /// - `source_file`：源类型所在文件（相对仓库根；测试按本文件目录 `src/sim/view/` 用 `include_str!` 加载）；
    /// - `projected`：`(源字段, DTO 字段)` —— **同名也要显式写出**；
    /// - `nested`：`(源字段, 嵌套 DTO 字段)` —— 源字段的类型是另一个已绑定源类型、DTO 侧是对应的嵌套
    ///   DTO（`Vehicle.conn: Option<Conn>` → `VehicleFrame.conn: Option<ConnRef>`）；该 DTO 字段算已声明
    ///   来源，不再重复写进 `projected` / `derived`；
    /// - `ignored`：源类型有、DTO **有意不投影**（或由另一条绑定接管，如 `Vehicle.params` → `VehicleParams`
    ///   那条）的字段（不在这声明就红）；
    /// - `derived`：DTO 有、由投影**计算/访问器派生**（不直接取自源字段）的字段。
    ///
    /// 不变量（[`view_dto_field_sets_are_bound_to_network_sources`]）：
    /// - 每条绑定：`projected.src ∪ nested.src ∪ ignored == 源字段集`（重复 / 缺 / 多都红）；
    /// - 同一 `view` 的全部绑定：`projected.dto ∪ nested.dto ∪ derived` **跨绑定不相交**且并集 `== DTO 字段集`
    ///   （`VehicleFrame` 由 `Vehicle` + `VehicleParams` 两条绑定拼出全部 13 字段）。
    ///
    /// 本表是这些字段关系的**唯一 owner**（不要另抄字段清单）。`LinkLightView` 无结构体源
    /// （来自 `Intersection::now_lights()` 的 `(i32, Light)` 迭代项 + `Light` 枚举穷尽 `match`，无源字段可绑）。
    struct FieldBinding {
        source: &'static str,
        source_file: &'static str,
        view: &'static str,
        projected: &'static [(&'static str, &'static str)],
        nested: &'static [(&'static str, &'static str)],
        ignored: &'static [&'static str],
        derived: &'static [&'static str],
    }

    /// 18 条绑定 = 静态投影 8 条（`network.rs`）+ 帧侧 10 条（`Conn` / `Vehicle` / `VehicleParams` /
    /// `LaneState` / `RsuStatus` / `Intersection` / `Obstacle` / `Person` / `CapturePoint` / `NmvAgent`）。
    ///
    /// 静态 8 条：`SignalPhaseView` 的字段经 `signal::Phase` 中转（`signal.rs` 的 `build_one` 里
    /// `Phase { … }` 构造：`Phase.no/name/state/next/duration` 由 `network::SignalPhase` 的
    /// `phase_no/phase_name/phase_state/next_phase/duration` 构造）；本表按 `network::SignalPhase`
    /// 的字段名声明。
    const SOURCE_FIELD_BINDINGS: &[FieldBinding] = &[
        FieldBinding {
            source: "Road",
            source_file: "src/network.rs",
            view: "RoadView",
            projected: &[
                ("edge", "edge"),
                ("name", "name"),
                ("length", "length"),
                ("width", "width"),
                ("speed_limit", "speed_limit"),
                ("lanes", "lanes"),
            ],
            nested: &[],
            // 源有、视图有意不投影：车道号的冗余副本 / 路段折线点 / 逐车道宽度表 / 车道号表。
            ignored: &["lane_num", "points", "lane_widths", "lane_numbers"],
            derived: &[],
        },
        FieldBinding {
            source: "LaneInfo",
            source_file: "src/network.rs",
            view: "LaneView",
            projected: &[
                ("no", "no"),
                ("width", "width"),
                ("speed", "speed"),
                ("acceleration", "acceleration"),
                ("node_id", "node_id"),
                ("solid_left", "solid_left"),
                ("solid_right", "solid_right"),
            ],
            nested: &[],
            ignored: &[],
            // 几何投影（`view.rs` 生产段的 `lane_centerline` / `lane_edge_polyline`）。
            derived: &["centerline", "left_edge", "right_edge"],
        },
        FieldBinding {
            source: "Connector",
            source_file: "src/network.rs",
            view: "ConnectorView",
            projected: &[
                ("from_edge", "from_edge"),
                ("from_lane", "from_lane"),
                ("to_edge", "to_edge"),
                ("to_lane", "to_lane"),
                ("node_id", "node_id"),
                ("speed", "speed"),
                ("length", "length"),
                ("link_index", "link_index"),
                ("kind", "kind"),
            ],
            nested: &[],
            ignored: &[],
            // 曲线（`connector_curve`）。
            derived: &["path", "control"],
        },
        FieldBinding {
            source: "Node",
            source_file: "src/network.rs",
            view: "NodeView",
            projected: &[("num", "num"), ("tl", "tl"), ("node_type", "node_type")],
            nested: &[],
            ignored: &[],
            derived: &["position"],
        },
        FieldBinding {
            source: "Rsu",
            source_file: "src/network.rs",
            view: "RsuView",
            projected: &[
                ("name", "name"),
                ("radius", "radius"),
                ("road_no", "road_no"),
                ("enabled", "enabled"),
            ],
            nested: &[],
            // 源有、视图有意不投影：RSU 内部编号、几何位置与无线电参数（视图只用名字/覆盖半径/路段/开关）。
            ignored: &["rsu_no", "x", "y", "radio"],
            // 由 `vsl::has_vsl_zone` 唯一 owner 判据派生（`rsu_view` 生产段；T-147B）。
            derived: &["has_vsl_zone"],
        },
        FieldBinding {
            source: "VehicleType",
            source_file: "src/network.rs",
            view: "VehicleTypeView",
            projected: &[
                ("id", "id"),
                ("class_name", "class_name"),
                ("max_speed", "max_speed"),
                ("length", "length"),
                ("width", "width"),
            ],
            nested: &[],
            // 源有、视图有意不投影：除 id/class_name/max_speed/length/width 之外的 13 个字段
            // （加速度/速度/间距等动力学参数 + load_obu + 批次 224 / ADR-30 的 obu_radio）。
            ignored: &[
                "max_accel",
                "norm_accel",
                "max_decel",
                "norm_decel",
                "apparent_decel",
                "emergency_decel",
                "norm_speed",
                "desired_speed",
                "min_gap",
                "tau",
                "ratio",
                "load_obu",
                "obu_radio",
            ],
            derived: &[],
        },
        FieldBinding {
            source: "CapturePointSpec",
            source_file: "src/network.rs",
            view: "CapturePointView",
            projected: &[
                ("dc_no", "id"),
                ("dc_name", "name"),
                ("road_no", "road_no"),
                ("lane_no", "lane_no"),
                ("location", "location"),
            ],
            nested: &[],
            ignored: &["node_id"],
            derived: &[],
        },
        FieldBinding {
            source: "SignalPhase",
            source_file: "src/network.rs",
            view: "SignalPhaseView",
            projected: &[
                ("phase_no", "phase_no"),
                ("phase_name", "phase_name"),
                ("phase_state", "phase_state"),
                ("next_phase", "next_phase"),
                ("duration", "duration"),
            ],
            nested: &[],
            ignored: &["node_id", "offset"],
            derived: &[],
        },
        // ---------------- 帧侧（TD-221 / T-147D / C3） ----------------
        FieldBinding {
            source: "Conn",
            source_file: "src/sim/vehicle.rs",
            view: "ConnRef",
            projected: &[
                ("from_edge", "from_edge"),
                ("from_lane", "from_lane"),
                ("to_edge", "to_edge"),
                ("to_lane", "to_lane"),
            ],
            nested: &[],
            // 长度有意不投影（join `ConnectorView::length`，ADR-13）。
            ignored: &["len"],
            derived: &[],
        },
        FieldBinding {
            source: "Vehicle",
            source_file: "src/sim/vehicle.rs",
            view: "VehicleFrame",
            projected: &[
                ("id", "id"),
                ("edge", "edge"),
                ("lane", "lane"),
                ("pos", "pos"),
                ("speed", "speed"),
                ("accel", "accel"),
            ],
            // `conn: Option<Conn>` → `conn: Option<ConnRef>`（`Conn` 那条绑定管它内部字段）。
            nested: &[("conn", "conn")],
            ignored: &[
                "conn_t0",
                "last_speed",
                "distance",
                "edge_enter_time",
                "route",
                // 由下面 `VehicleParams → VehicleFrame` 那条绑定接管（不是丢弃）。
                "params",
                "change",
                "left_speed_gain",
                "left_space_gain",
                "right_speed_gain",
                "right_space_gain",
                "willing",
                "mandatory",
                "inject_next_speed",
                "final_target_lane",
                "route_map",
                "route_edge",
                "spawn_hold",
                "ped_stopped_frame_count",
                "frozen",
            ],
            // 几何走 `sim::observer::VehicleSample` 的 seam：`x_y()` / `heading_radian()`。
            derived: &["x", "y", "heading"],
        },
        FieldBinding {
            source: "VehicleParams",
            source_file: "src/sim/vehicle.rs",
            view: "VehicleFrame",
            projected: &[("type_id", "type_id"), ("length", "length"), ("width", "width")],
            nested: &[],
            // 动力学参数其余 12 个字段：帧侧不投影（只画车身与车型）；含批次 224 / ADR-30 的 radio。
            ignored: &[
                "max_speed",
                "norm_speed",
                "desired_speed",
                "max_accel",
                "norm_accel",
                "max_decel",
                "norm_decel",
                "emergency_decel",
                "min_gap",
                "tau",
                "load_obu",
                "obu_radio",
            ],
            derived: &[],
        },
        FieldBinding {
            source: "LaneState",
            source_file: "src/lane_state.rs",
            view: "LaneOverlayView",
            projected: &[
                ("speed_limit", "speed_limit"),
                ("open", "open"),
                ("banned_types", "banned_types"),
            ],
            nested: &[],
            // 应急车道是 GUI 路网编辑面板驱动的内部仿真闸门，不投影到只读视图（无消费者）。
            ignored: &["emergency"],
            // 覆盖层 map 的键 `(edge, lane)`。
            derived: &["edge", "lane"],
        },
        FieldBinding {
            source: "RsuStatus",
            source_file: "src/sim/vsl.rs",
            view: "RsuStateView",
            projected: &[
                ("has_target", "has_target"),
                ("target_kmh", "target_kmh"),
                ("has_broadcast", "has_broadcast"),
                ("last_broadcast_kmh", "last_broadcast_kmh"),
                ("last_broadcast_time", "last_broadcast_time"),
            ],
            nested: &[],
            ignored: &[],
            derived: &[],
        },
        FieldBinding {
            source: "Intersection",
            source_file: "src/signal.rs",
            view: "SignalStateView",
            projected: &[("id", "node_id")],
            nested: &[],
            // 11 个字段里除 `id` 外的全部私有状态都不直接投影。
            ignored: &[
                "phases",
                "phase_time",
                "now_to_next",
                "phase_light",
                "now_light",
                "cycle_time",
                "now_phase",
                "now_cycle_time",
                "offset",
                "link_indices",
            ],
            // 全部经 `Intersection` 只读访问器取运行期值（`now_phase()` / `phase(now)` /
            // `cycle_time()` / `now_lights()`，`Light` 枚举穷尽映射成字符串）。
            derived: &["phase", "phase_duration", "next_phase", "cycle_time", "lights"],
        },
        FieldBinding {
            source: "Obstacle",
            source_file: "src/obstacle.rs",
            view: "ObstacleView",
            projected: &[
                ("id", "id"),
                ("obstacle_type", "obstacle_type"),
                ("center", "center"),
                ("points", "points"),
            ],
            nested: &[],
            ignored: &[],
            derived: &[],
        },
        FieldBinding {
            source: "Person",
            source_file: "src/people.rs",
            view: "PersonView",
            projected: &[
                ("id", "id"),
                ("x", "x"),
                ("y", "y"),
                ("speed", "speed"),
                ("vx", "vx"),
                ("vy", "vy"),
            ],
            nested: &[],
            ignored: &["dvx", "dvy"],
            derived: &[],
        },
        FieldBinding {
            source: "CapturePoint",
            source_file: "src/detector.rs",
            view: "DetectorView",
            projected: &[],
            nested: &[],
            // 私有字段：`spec` 经 `road_no()` / `lane_no()` 访问器读；`id` 来自 `DetectorTable::id_list()` 键；
            // 两个统计表帧侧不投影。
            ignored: &["spec", "vehicle_num", "vehicle_average_speed"],
            derived: &["id", "road_no", "lane_no", "vehicle_num", "average_speed"],
        },
        FieldBinding {
            source: "NmvAgent",
            source_file: "src/nmv_runtime.rs",
            view: "NmvView",
            projected: &[
                ("id", "id"),
                ("non_motor_type_id", "type_id"),
                ("x", "x"),
                ("y", "y"),
                ("angle", "angle"),
                ("speed", "speed"),
                ("external_controlled", "external_controlled"),
            ],
            nested: &[],
            // 私有字段：`physics` 只供运行时推进；视图只投影公开姿态。
            ignored: &["physics"],
            derived: &[],
        },
    ];

    /// 按 `source_file` 加载源文件并扫出全部 `pub struct` 字段（`include_str!` 相对本文件目录 `src/sim/view/`）。
    fn source_structs(source_file: &str) -> Vec<(&'static str, Vec<&'static str>)> {
        let lines: Vec<&'static str> = match source_file {
            "src/network.rs" => include_str!("../../network.rs").lines().collect(),
            "src/sim/vehicle.rs" => include_str!("../vehicle.rs").lines().collect(),
            "src/lane_state.rs" => include_str!("../../lane_state.rs").lines().collect(),
            "src/sim/vsl.rs" => include_str!("../vsl.rs").lines().collect(),
            "src/signal.rs" => include_str!("../../signal.rs").lines().collect(),
            "src/obstacle.rs" => include_str!("../../obstacle.rs").lines().collect(),
            "src/people.rs" => include_str!("../../people.rs").lines().collect(),
            "src/detector.rs" => include_str!("../../detector.rs").lines().collect(),
            "src/nmv_runtime.rs" => include_str!("../../nmv_runtime.rs").lines().collect(),
            other => panic!("未知 source_file：{other}（在 source_structs 的 match 里补一行 include_str!）"),
        };
        struct_fields(&lines)
    }

    /// 从源码行里提取全部顶格 `pub struct <Name> { … }` 的**全部字段名**（`pub` 或私有）。
    ///
    /// TD-221 / T-147D：原 `pub_struct_fields` 只收 `    pub ` 前缀字段 ⇒ 对 `Obstacle`（4 个私有字段）
    /// 与 `CapturePoint`（3 个私有字段）恒扫出空集（绑定形同虚设）。现在字段行允许可选
    /// `pub` / `pub(crate)` / `pub(super)` 前缀；其余规则不变：列 0 的 `pub struct <Name> {` 起、列 0 的
    /// `}` 止；结构体内 4 空格缩进的 `<field>: <Type>,` 才算字段（`///`、`//`、`#[…]` 与更深缩进的行自然不匹配）。
    fn struct_fields<'a>(lines: &[&'a str]) -> Vec<(&'a str, Vec<&'a str>)> {
        let mut out: Vec<(&'a str, Vec<&'a str>)> = Vec::new();
        let mut cur: Option<(&'a str, Vec<&'a str>)> = None;
        for &line in lines {
            if let Some((name, fields)) = cur.as_mut() {
                if line == "}" {
                    out.push((*name, std::mem::take(fields)));
                    cur = None;
                    continue;
                }
                if !line.starts_with("    ") || line.starts_with("     ") {
                    continue;
                }
                let mut body = &line[4..];
                for prefix in ["pub(crate) ", "pub(super) ", "pub "] {
                    if let Some(rest) = body.strip_prefix(prefix) {
                        body = rest;
                        break;
                    }
                }
                let field = body.split(':').next().unwrap_or("");
                if !field.is_empty()
                    && field.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    && body[field.len()..].starts_with(':')
                {
                    fields.push(field);
                }
                continue;
            }
            if let Some(rest) = line.strip_prefix("pub struct ") {
                if rest.contains('{') {
                    let name = rest
                        .split(|c: char| c == ' ' || c == '{')
                        .next()
                        .unwrap_or("");
                    if !name.is_empty() {
                        cur = Some((name, Vec::new()));
                    }
                }
            }
        }
        out
    }

    /// **投影 DTO ↔ 源类型字段集绑定**（TD-216 / 批次 142 静态侧；TD-221 / T-147D 扩到帧侧全部 8 个源绑定 DTO）。
    ///
    /// 可失败性（各条独立可红，均已实测）：
    /// - 源类型加字段未声明处置 ⇒「源字段集不匹配 · missing」红（LaneState 加 `pub dummy` 变异）；
    /// - DTO 加字段未声明来源 ⇒「DTO 字段集不匹配 · missing」红（RsuStateView 加 `pub dummy` 变异）；
    /// - 多源聚合漏一个 DTO 字段 ⇒ 并集缺项红（VehicleParams 把 `width` 挪进 ignored 变异）；
    /// - 声明表漏/错一项 ⇒「extra」红；同一字段重复声明 ⇒ 重复守卫红。
    #[test]
    fn view_dto_field_sets_are_bound_to_network_sources() {
        let view_structs = struct_fields(&include_str!("../view.rs").lines().collect::<Vec<_>>());

        let find = |structs: &[(&str, Vec<&str>)], name: &str| -> Vec<String> {
            structs
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, fs)| fs.iter().map(|s| s.to_string()).collect())
                .unwrap_or_else(|| panic!("找不到 `pub struct {name} {{ … }}`（源或 DTO 是否被改名/删除？）"))
        };

        // ---- 1. 每条绑定的源侧：projected.src ∪ nested.src ∪ ignored == 源字段集 ----
        for b in SOURCE_FIELD_BINDINGS {
            let src_structs = source_structs(b.source_file);
            let src_fields = find(&src_structs, b.source);

            let mut src_seen: Vec<&str> = Vec::new();
            for &(s, _) in b.projected.iter().chain(b.nested.iter()) {
                assert!(
                    !src_seen.contains(&s),
                    "{} 绑定的源字段 {s} 在 projected / nested / ignored 里重复出现",
                    b.source
                );
                src_seen.push(s);
            }
            for &s in b.ignored {
                assert!(
                    !src_seen.contains(&s),
                    "{} 绑定的源字段 {s} 在 projected / nested / ignored 里重复出现",
                    b.source
                );
                src_seen.push(s);
            }
            let src_missing: Vec<&str> = src_fields
                .iter()
                .map(String::as_str)
                .filter(|f| !src_seen.contains(f))
                .collect();
            let src_extra: Vec<&str> = src_seen
                .iter()
                .copied()
                .filter(|s| !src_fields.iter().any(|f| f == s))
                .collect();
            assert!(
                src_missing.is_empty() && src_extra.is_empty(),
                "{}（{}）→ {} 的源字段集不匹配：源新增字段必须在 projected / nested / ignored 声明处置；\
                 missing(源有、表无)={src_missing:?}；extra(表有、源无)={src_extra:?}",
                b.source,
                b.source_file,
                b.view
            );
        }

        // ---- 2. DTO 侧按 `view` 聚合：同 view 全部绑定的三类并集 == DTO 字段集，且跨绑定不相交 ----
        let mut done_views: Vec<&str> = Vec::new();
        for b in SOURCE_FIELD_BINDINGS {
            if done_views.contains(&b.view) {
                continue;
            }
            done_views.push(b.view);
            let dto_fields = find(&view_structs, b.view);
            let group: Vec<&FieldBinding> =
                SOURCE_FIELD_BINDINGS.iter().filter(|x| x.view == b.view).collect();

            let mut dto_seen: Vec<&str> = Vec::new();
            for g in &group {
                for &(_, d) in g.projected.iter().chain(g.nested.iter()) {
                    assert!(
                        !dto_seen.contains(&d),
                        "{} 的 DTO 字段 {d} 被多条绑定（或同一绑定的多处置）重复声明（源 {}）",
                        b.view,
                        g.source
                    );
                    dto_seen.push(d);
                }
                for &d in g.derived {
                    assert!(
                        !dto_seen.contains(&d),
                        "{} 的 DTO 字段 {d} 被多条绑定（或同一绑定的多处置）重复声明（源 {}）",
                        b.view,
                        g.source
                    );
                    dto_seen.push(d);
                }
            }
            let dto_missing: Vec<&str> = dto_fields
                .iter()
                .map(String::as_str)
                .filter(|f| !dto_seen.contains(f))
                .collect();
            let dto_extra: Vec<&str> = dto_seen
                .iter()
                .copied()
                .filter(|d| !dto_fields.iter().any(|f| f == d))
                .collect();
            assert!(
                dto_missing.is_empty() && dto_extra.is_empty(),
                "{}（聚合 {} 条绑定）的 DTO 字段集不匹配：DTO 新增字段必须在 projected / nested / derived 声明来源；\
                 missing(DTO 有、表无)={dto_missing:?}；extra(表有、DTO 无)={dto_extra:?}",
                b.view,
                group.len()
            );
        }

        // ---- 3. 表自检：18 条绑定、17 个 DTO（VehicleFrame = Vehicle + VehicleParams 两条） ----
        assert_eq!(
            SOURCE_FIELD_BINDINGS.len(),
            18,
            "绑定应为 18 条（静态 8 + 帧侧 10：Conn / Vehicle / VehicleParams / LaneState / RsuStatus / \
             Intersection / Obstacle / Person / CapturePoint / NmvAgent）"
        );
        let mut views: Vec<&str> = SOURCE_FIELD_BINDINGS.iter().map(|b| b.view).collect();
        views.sort_unstable();
        views.dedup();
        assert_eq!(views.len(), 17, "去重后应为 17 个 DTO（仅 VehicleFrame 有两条绑定）");
        assert_eq!(done_views.len(), 17, "按 view 聚合的检查轮数应为 17");
    }

    /// 退化连接器（零长弦）：`connector_curve` 返回 `None` ⇒ 视图里 `path` 为空、`control` 为
    /// `None`（**不是**画一条假直线），其余字段照常带出。
    ///
    /// 夹具：上游 `[(0, 0), (300, 0)]`、下游 `[(300, 0), (300, 300)]` 单车道（单车道中心偏移
    /// 为 0）⇒ 上游车道末端 == 下游车道起点（弦长 0）⇒ `seg_normal` 返回 `None`。
    #[test]
    fn degenerate_connector_has_empty_path_and_no_control() {
        let mut net = Network::default();
        let mut up = straight_road_t102(1, 300.0, 1);
        up.points = vec![(0.0, 0.0), (300.0, 0.0)];
        let mut down = straight_road_t102(2, 300.0, 1);
        down.points = vec![(300.0, 0.0), (300.0, 300.0)];
        net.roads.insert(1, up);
        net.roads.insert(2, down);
        net.edge_order = vec![1, 2];
        net.connectors.push(crate::network::Connector {
            from_edge: 1,
            from_lane: 1,
            to_edge: 2,
            to_lane: 1,
            node_id: 7,
            speed: 12.5,
            length: 9.75,
            link_index: 3,
            kind: ConnKind::RdConnector,
        });

        // 前提：零长弦确实让上游 `connector_curve` 返回 `None`（否则本测试没测到退化分支）。
        assert!(
            crate::geom::connector_curve(&net, &net.connectors[0]).is_none(),
            "前提：零长弦使 connector_curve 返回 None"
        );

        let v = StaticView::from_network(&net, 0.1);
        assert_eq!(v.connectors.len(), 1);
        let c = &v.connectors[0];
        assert!(
            c.path.is_empty(),
            "退化时 path 为空表（不画假直线），实得 {:?}",
            c.path
        );
        assert!(c.control.is_none(), "退化时 control 为 None，实得 {:?}", c.control);
        // 其余字段照常带出（不是「整条连接器被丢掉」）。
        assert_eq!((c.from_edge, c.from_lane, c.to_edge, c.to_lane), (1, 1, 2, 1));
        assert_eq!(c.node_id, 7);
        assert_eq!(c.speed, 12.5);
        assert_eq!(c.length, 9.75);
        assert_eq!(c.link_index, 3);
        assert_eq!(c.kind, "rdConnector");
    }

    /// 空路网（退化输入）的 `bounds` 是全 0 框（不表示有效范围），`roads` / `connectors` 为空表；
    /// 阳性对照：非空夹具的 `bounds` 不是全 0（防「恒全 0」假绿）。
    #[test]
    fn empty_network_bounds_are_all_zero() {
        let empty = StaticView::from_network(&Network::default(), 0.1);
        assert_eq!(
            empty.bounds,
            Bounds {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 0.0,
                max_y: 0.0
            },
            "空路网 ⇒ 全 0 框（bounds_of 的 unwrap_or 兜底）"
        );
        assert!(empty.roads.is_empty(), "空路网没有 roads");
        assert!(empty.connectors.is_empty(), "空路网没有 connectors");

        let live = StaticView::from_network(&net_with_points(1000.0, 2, &[]), 0.1);
        assert!(!live.roads.is_empty(), "阳性对照必须是非空路网");
        assert_eq!(live.bounds.min_x, 0.0);
        assert_eq!(live.bounds.max_x, 1000.0, "直路几何顶点 x ∈ [0, 1000]");
        assert_ne!(
            live.bounds,
            Bounds {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 0.0,
                max_y: 0.0
            },
            "阳性对照：非空路网的 bounds 不应是全 0 框"
        );
    }

    /// `push_point` 对非有限点（NaN / ±inf）静默忽略：既不初始化累加器，也不污染/扩张已有框。
    #[test]
    fn push_point_ignores_non_finite_and_keeps_finite_box() {
        let mut acc: Option<Bounds> = None;
        push_point(&mut acc, f64::NAN, 0.0);
        assert!(acc.is_none(), "NaN 不触发初始化");
        push_point(&mut acc, 0.0, f64::INFINITY);
        assert!(acc.is_none(), "+inf 不触发初始化");
        push_point(&mut acc, f64::NEG_INFINITY, f64::NAN);
        assert!(acc.is_none(), "-inf / NaN 不触发初始化");

        push_point(&mut acc, 1.0, 2.0);
        assert_eq!(
            acc,
            Some(Bounds {
                min_x: 1.0,
                min_y: 2.0,
                max_x: 1.0,
                max_y: 2.0
            }),
            "首个有限点初始化框"
        );

        // 已初始化后，非有限点不改变框（一个 NaN 也不能把框污染成 NaN）。
        push_point(&mut acc, f64::NAN, 5.0);
        push_point(&mut acc, 5.0, f64::INFINITY);
        push_point(&mut acc, f64::NEG_INFINITY, f64::NEG_INFINITY);
        assert_eq!(
            acc,
            Some(Bounds {
                min_x: 1.0,
                min_y: 2.0,
                max_x: 1.0,
                max_y: 2.0
            }),
            "非有限点不扩张也不污染已有框"
        );

        push_point(&mut acc, -3.0, 10.0);
        assert_eq!(
            acc,
            Some(Bounds {
                min_x: -3.0,
                min_y: 2.0,
                max_x: 1.0,
                max_y: 10.0
            }),
            "(-3, 10) 扩张 min_x 与 max_y"
        );
        push_point(&mut acc, 5.0, 4.0);
        assert_eq!(
            acc,
            Some(Bounds {
                min_x: -3.0,
                min_y: 2.0,
                max_x: 5.0,
                max_y: 10.0
            }),
            "(5, 4) 再扩张到 (-3..5, 2..10)"
        );
    }
