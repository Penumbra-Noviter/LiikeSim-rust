use super::*;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use liikesim_rs::sim::{Landing, VehicleParams};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

const MINIMAL_XML: &str = r#"<root>
  <routes>
    <route roadNo="1" laneNum="1" length="100.0" width="3.5" geom="[0,0,0;100,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="1" laneNo="1" speed="30.0" width="3.5"/>
  </lanes>
</root>"#;

fn temp_network(tag: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!(
        "liikesim_gui_test_{}_{}_{}.xml",
        std::process::id(),
        tag,
        id
    ));
    std::fs::write(&path, MINIMAL_XML).expect("写临时路网");
    path
}

fn minimal_core(tag: &str) -> WorkerCore {
    let path = temp_network(tag);
    let net = load_network(&path).expect("解析临时路网");
    let _ = std::fs::remove_file(&path);
    WorkerCore::new_with_config(net, 0.1, &SimConfig::default())
}

fn signal_core() -> WorkerCore {
    WorkerCore::new_with_config(
        crate::control::test_support::signal_net(),
        0.1,
        &SimConfig::default(),
    )
}

fn lane_core() -> WorkerCore {
    WorkerCore::new_with_config(
        crate::control::test_support::lane_net(),
        0.1,
        &SimConfig::default(),
    )
}

fn rsu_core(acceleration: bool) -> WorkerCore {
    WorkerCore::new_with_config(
        crate::control::test_support::rsu_net(acceleration),
        0.1,
        &SimConfig::default(),
    )
}

fn obstacle_core() -> WorkerCore {
    WorkerCore::new_with_config(Network::default(), 0.1, &SimConfig::default())
}

fn recv_until<F>(handle: &WorkerHandle, mut pred: F, timeout: Duration) -> WorkerEvent
where
    F: FnMut(&WorkerEvent) -> bool,
{
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let event = handle.recv_timeout(left).expect("等待 worker 事件超时");
        if pred(&event) {
            return event;
        }
    }
}

#[test]
fn clamp_speed_clamps_and_recovers_from_non_finite() {
    assert_eq!(clamp_speed(f64::NAN), DEFAULT_SPEED);
    assert_eq!(clamp_speed(f64::INFINITY), DEFAULT_SPEED);
    assert_eq!(clamp_speed(0.0), MIN_SPEED);
    assert_eq!(clamp_speed(1000.0), MAX_SPEED);
    assert_eq!(clamp_speed(2.5), 2.5);
}

#[test]
fn high_speed_choices_and_steps_due_math() {
    assert_eq!(MAX_SPEED, 60.0, "速度上限扩到原版 60x");
    assert_eq!(clamp_speed(60.0), 60.0);
    assert_eq!(clamp_speed(1000.0), 60.0);
    assert_eq!(
        crate::app::SPEED_CHOICES,
        [0.5, 1.0, 2.0, 4.0, 8.0, 10.0, 20.0, 30.0, 60.0],
        "档位含原版 1–60x 与既有 0.5x"
    );
    assert!((step_interval_secs(1.0, 0.1) - 0.1).abs() < 1e-12);
    assert!((step_interval_secs(60.0, 0.1) - (0.1 / 60.0)).abs() < 1e-12);
    assert!((interval_for(60.0, 0.1).as_secs_f64() - (0.1 / 60.0)).abs() < 1e-6);
    assert_eq!(steps_due(0.0, 0.01, 64), 1, "刚到点补 1 步");
    assert_eq!(steps_due(0.025, 0.01, 64), 3, "2.5 个间隔 ⇒ 补 3 步");
    assert_eq!(steps_due(10.0, 0.01, 64), 64, "超上限 clamp 到 max");
    assert_eq!(steps_due(f64::NAN, 0.01, 64), 1, "NaN 回落 1 步");
    assert_eq!(steps_due(-1.0, 0.01, 64), 1, "负落后时长回落 1 步");
    assert_eq!(steps_due(1.0, 0.0, 64), 1, "0 间隔回落 1 步");
    assert_eq!(steps_due(1.0, 0.01, 0), 1, "max=0 回落 1 步");
}

#[test]
fn step_batch_steps_n_times_builds_one_frame_and_stops_at_end_time() {
    let path = temp_network("step_batch");
    let mut net = load_network(&path).expect("解析临时路网");
    let _ = std::fs::remove_file(&path);
    net.end_time = 0.0; // 不自动停
    let mut core = WorkerCore::new_with_config(net, 0.1, &SimConfig::default());
    core.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v1",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));
    assert!(core.step_batch(0).is_none(), "0 步不构建帧");
    let frame = core.step_batch(5).expect("5 步一帧");
    assert_eq!(frame.state.seq, 5, "seq 是物理步计数");
    assert_eq!(frame.view.seq, 5, "帧视图携带最终 seq");
    assert!((frame.state.sim_time - 0.5).abs() < 1e-9, "5 步 × 0.1 s");
    assert_eq!(
        core.with_recorder_for_test(|r| r.trajectory_row_count()),
        5,
        "每步仍记账一次（不是每帧一次）"
    );
    assert!(!frame.state.finished);

    // 到达 end_time 立即停：只推进到停止步，finished=true、playing=false。
    let path2 = temp_network("step_batch_end");
    let mut net2 = load_network(&path2).expect("解析临时路网");
    let _ = std::fs::remove_file(&path2);
    net2.end_time = 0.3;
    let mut core2 = WorkerCore::new_with_config(net2, 0.1, &SimConfig::default());
    core2.set_playing(true);
    let frame = core2.step_batch(10).expect("中途到达 end_time 仍返回最终帧");
    assert_eq!(frame.state.seq, 3, "0.3 s / 0.1 s = 3 步后停止");
    assert!(frame.state.finished);
    assert!(!frame.state.playing, "到达 end_time 自动暂停");
    assert!(core2.step_batch(1).is_none(), "finished 后不再推进");
}

#[test]
fn worker_high_speed_batches_steps_without_per_step_frames() {
    let path = temp_network("worker_high_speed");
    let handle = WorkerHandle::spawn(path.clone(), 0.1, Arc::new(|| {}));
    let _ = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Frame(_)),
        Duration::from_secs(5),
    );
    assert!(handle.send(SimCommand::SetSpeed(60.0)));
    assert!(handle.send(SimCommand::Play));
    // 60x × dt 0.1 = 600 步/秒；帧节流 ≈60 fps ⇒ 帧数远小于步数，且存在 seq 跨度 > 1 的帧。
    let start = Instant::now();
    let mut frames = 0usize;
    let mut max_seq = 0u64;
    let mut last_seq: Option<u64> = None;
    let mut saw_gap = false;
    while start.elapsed() < Duration::from_millis(600) {
        if let Ok(WorkerEvent::Frame(f)) = handle.recv_timeout(Duration::from_millis(30)) {
            frames += 1;
            max_seq = max_seq.max(f.state.seq);
            if last_seq.is_some_and(|last| f.state.seq > last + 1) {
                saw_gap = true;
            }
            last_seq = Some(f.state.seq);
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    assert!(
        max_seq >= 120,
        "60x 下 0.6 s 应至少推进 120 步（实得 seq={max_seq}）"
    );
    assert!(saw_gap, "应存在 seq 跨度 > 1 的帧（批量步进生效）");
    assert!(
        (frames as f64) / elapsed <= 80.0,
        "帧节流应把帧率压在 ~60 fps 内：{frames} 帧 / {elapsed:.2} s"
    );
    // Pause 后 Status 与显示帧的 seq 一致（节流丢帧不造成显示落后）。
    assert!(handle.send(SimCommand::Pause));
    let status = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Status(s) if !s.playing),
        Duration::from_secs(5),
    );
    let status_seq = match status {
        WorkerEvent::Status(s) => s.seq,
        _ => unreachable!(),
    };
    let frame = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Frame(f) if f.state.seq == status_seq),
        Duration::from_secs(5),
    );
    match frame {
        WorkerEvent::Frame(f) => assert_eq!(f.state.seq, status_seq),
        _ => unreachable!(),
    }
    drop(handle);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn reached_end_requires_positive_end_time() {
    assert!(!reached_end(100.0, 0.0));
    assert!(!reached_end(0.29, 0.3));
    assert!(reached_end(0.3, 0.3));
    assert!(reached_end(0.31, 0.3));
}

#[test]
fn initial_frame_is_seq_zero_and_steps_increment_seq_and_time() {
    let mut core = minimal_core("seq");
    let initial = core.build_frame();
    assert_eq!(initial.epoch, 0);
    assert_eq!(initial.state.seq, 0);
    assert_eq!(initial.view.schema_version, 7);
    assert_eq!(initial.state.sim_time, 0.0);

    let step1 = core.step_once().expect("第一步");
    assert_eq!(step1.state.seq, 1);
    assert_eq!(step1.view.seq, 1);
    assert_eq!(step1.state.epoch, 0);
    assert!((step1.state.sim_time - 0.1).abs() < 1e-9);
    assert!(step1.state.sim_time > initial.state.sim_time);

    let step2 = core.step_once().expect("第二步");
    assert_eq!(step2.state.seq, 2);
    assert_eq!(step2.view.seq, 2);
}

#[test]
fn build_frame_is_read_only_and_does_not_advance_seq_or_time() {
    let core = minimal_core("readonly");
    let before = core.state();
    let a = core.build_frame();
    let b = core.build_frame();
    let after = core.state();
    assert_eq!(before, after);
    assert_eq!(a.state, b.state);
    assert_eq!(a.view.seq, 0);
    assert_eq!(after.seq, 0);
    assert_eq!(after.sim_time, 0.0);
}

#[test]
fn reset_clears_seq_bumps_epoch_pauses_and_rebuilds_static() {
    let mut core = minimal_core("reset");
    assert_eq!(core.static_view().schema_version, 7);
    let _ = core.step_once();
    let _ = core.step_once();
    core.set_playing(true);
    assert!(core.playing());
    assert_eq!(core.seq(), 2);

    let (static_view, frame) = core.reset();
    assert_eq!(static_view.schema_version, 7);
    assert_eq!(frame.epoch, 1);
    assert_eq!(frame.state.epoch, 1);
    assert_eq!(frame.state.seq, 0);
    assert_eq!(frame.view.seq, 0);
    assert_eq!(frame.state.sim_time, 0.0);
    assert!(!frame.state.playing);
    assert!(!core.playing());
    assert_eq!(core.epoch(), 1);
    assert_eq!(core.seq(), 0);

    let next = core.step_once().expect("reset 后第一步");
    assert_eq!(next.epoch, 1);
    assert_eq!(next.state.seq, 1);
}

#[test]
fn reset_event_order_is_static_then_frame_with_new_epoch() {
    let mut core = minimal_core("reset_events");
    let _ = core.step_once();
    let (events, shutdown) = apply_command(&mut core, SimCommand::Reset);
    assert!(!shutdown);
    assert_eq!(events.len(), 2);
    match &events[0] {
        WorkerEvent::Static { epoch, view, origin } => {
            assert_eq!(*epoch, 1);
            assert_eq!(view.schema_version, 7);
            assert_eq!(*origin, StaticOrigin::Reset);
        }
        other => panic!("第一事件应为 Static，实际 {other:?}"),
    }
    match &events[1] {
        WorkerEvent::Frame(frame) => {
            assert_eq!(frame.epoch, 1);
            assert_eq!(frame.state.seq, 0);
            assert!(!frame.state.playing);
        }
        other => panic!("第二事件应为 Frame，实际 {other:?}"),
    }
}

#[test]
fn step_command_preserves_playing_state_and_advances_exactly_one() {
    let mut core = minimal_core("step_cmd");
    let _ = core.step_once();
    assert!(!core.playing());
    let (events, shutdown) = apply_command(&mut core, SimCommand::Step);
    assert!(!shutdown);
    assert!(!core.playing());
    assert_eq!(events.len(), 1);
    match &events[0] {
        WorkerEvent::Frame(frame) => {
            assert_eq!(frame.state.seq, 2);
            assert!(!frame.state.playing);
        }
        other => panic!("Step 应发 Frame，实际 {other:?}"),
    }
    assert_eq!(core.state().seq, 2);

    core.set_playing(true);
    let (events, _) = apply_command(&mut core, SimCommand::Step);
    assert!(core.playing());
    match &events[0] {
        WorkerEvent::Frame(frame) => {
            assert_eq!(frame.state.seq, 3);
            assert!(frame.state.playing);
        }
        other => panic!("播放态 Step 应发 Frame，实际 {other:?}"),
    }
}

#[test]
fn play_pause_and_set_speed_emit_status_with_clamped_speed() {
    let mut core = minimal_core("status");
    let (events, _) = apply_command(&mut core, SimCommand::Play);
    match &events[0] {
        WorkerEvent::Status(state) => assert!(state.playing),
        other => panic!("Play 应发 Status，实际 {other:?}"),
    }
    let (events, _) = apply_command(&mut core, SimCommand::SetSpeed(1000.0));
    match &events[0] {
        WorkerEvent::Status(state) => {
            assert_eq!(state.speed, MAX_SPEED);
            assert_eq!(state.speed, core.speed());
        }
        other => panic!("SetSpeed 应发 Status，实际 {other:?}"),
    }
    let (events, _) = apply_command(&mut core, SimCommand::Pause);
    match &events[0] {
        WorkerEvent::Status(state) => assert!(!state.playing),
        other => panic!("Pause 应发 Status，实际 {other:?}"),
    }
}

#[test]
fn finished_blocks_further_steps_until_reset() {
    let path = temp_network("finished");
    let mut net = load_network(&path).expect("解析临时路网");
    let _ = std::fs::remove_file(&path);
    net.end_time = 0.2;
    let mut core = WorkerCore::new_with_config(net, 0.1, &SimConfig::default());
    assert!(!core.state().finished);
    let first = core.step_once().expect("第一步");
    assert!(!first.state.finished);
    assert!(first.state.playing == false);
    core.set_playing(true);
    let second = core.step_once().expect("第二步");
    assert!(second.state.finished);
    assert!(!second.state.playing);
    assert!(!core.playing());
    assert_eq!(second.state.seq, 2);
    assert!(core.step_once().is_none());

    let (_, reset_frame) = core.reset();
    assert!(!reset_frame.state.finished);
    assert_eq!(reset_frame.state.seq, 0);
    assert!(core.step_once().is_some());
}

#[test]
fn play_after_finished_is_ignored() {
    let path = temp_network("finished_play");
    let mut net = load_network(&path).expect("解析临时路网");
    let _ = std::fs::remove_file(&path);
    net.end_time = 0.1;
    let mut core = WorkerCore::new_with_config(net, 0.1, &SimConfig::default());
    let _ = core.step_once().expect("到达 end_time");
    assert!(core.state().finished);
    core.set_playing(true);
    assert!(!core.playing());
}

#[test]
fn worker_thread_emits_initial_events_and_handles_step_and_reset() {
    let path = temp_network("worker");
    let handle = WorkerHandle::spawn(path.clone(), 0.1, Arc::new(|| {}));

    let ev = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Static { .. }),
        Duration::from_secs(5),
    );
    match ev {
        WorkerEvent::Static { epoch, view, origin } => {
            assert_eq!(epoch, 0);
            assert_eq!(view.schema_version, 7);
            assert_eq!(origin, StaticOrigin::Initial);
        }
        _ => unreachable!(),
    }
    let ev = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Frame(_)),
        Duration::from_secs(5),
    );
    match ev {
        WorkerEvent::Frame(frame) => {
            assert_eq!(frame.epoch, 0);
            assert_eq!(frame.state.seq, 0);
        }
        _ => unreachable!(),
    }

    assert!(handle.send(SimCommand::Step));
    let ev = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Frame(f) if f.state.seq == 1),
        Duration::from_secs(5),
    );
    match ev {
        WorkerEvent::Frame(frame) => {
            assert_eq!(frame.epoch, 0);
            assert_eq!(frame.state.seq, 1);
        }
        _ => unreachable!(),
    }

    assert!(handle.send(SimCommand::Reset));
    let ev = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Static { epoch, .. } if *epoch == 1),
        Duration::from_secs(5),
    );
    assert!(matches!(ev, WorkerEvent::Static { .. }));
    let ev = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Frame(f) if f.epoch == 1),
        Duration::from_secs(5),
    );
    match ev {
        WorkerEvent::Frame(frame) => {
            assert_eq!(frame.state.seq, 0);
            assert!(!frame.state.playing);
        }
        _ => unreachable!(),
    }
    drop(handle);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn worker_thread_reports_missing_network_as_error_event() {
    let path = std::env::temp_dir().join(format!(
        "liikesim_gui_missing_{}_{}.xml",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_file(&path);
    let handle = WorkerHandle::spawn(path, 0.1, Arc::new(|| {}));
    match handle.recv_timeout(Duration::from_secs(5)) {
        Ok(WorkerEvent::Error(message)) => assert!(!message.is_empty()),
        other => panic!("应收到 Error 事件，实际 {other:?}"),
    }
}

#[test]
fn worker_play_emits_frames_and_pause_stops_playback_state() {
    let path = temp_network("worker_play");
    let handle = WorkerHandle::spawn(path.clone(), 0.1, Arc::new(|| {}));
    let _ = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Frame(_)),
        Duration::from_secs(5),
    );
    assert!(handle.send(SimCommand::Play));
    let frame = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Frame(f) if f.state.seq >= 1),
        Duration::from_secs(5),
    );
    match frame {
        WorkerEvent::Frame(frame) => assert_eq!(frame.epoch, 0),
        _ => unreachable!(),
    }
    assert!(handle.send(SimCommand::Pause));
    let status = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Status(s) if !s.playing),
        Duration::from_secs(5),
    );
    match status {
        WorkerEvent::Status(state) => assert!(!state.playing),
        _ => unreachable!(),
    }
    drop(handle);
    let _ = std::fs::remove_file(&path);
}
const ALT_XML: &str = r#"<root>
  <routes>
    <route roadNo="7" laneNum="1" length="250.0" width="3.5" geom="[0,0,0;250,0,0]"/>
  </routes>
  <lanes>
    <lane roadsegId="7" laneNo="1" speed="22.0" width="3.5"/>
  </lanes>
</root>"#;

fn temp_network_with(tag: &str, xml: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!(
        "liikesim_gui_test_{}_{}_{}.xml",
        std::process::id(),
        tag,
        id
    ));
    std::fs::write(&path, xml).expect("写临时路网");
    path
}

#[test]
fn load_network_swaps_sim_and_bumps_epoch_atomically() {
    let mut core = minimal_core("load_ok");
    assert_eq!(core.static_view().roads[0].edge, 1);
    let _ = core.step_once();
    let _ = core.step_once();
    core.set_playing(true);
    core.set_speed(2.0);

    let alt = temp_network_with("alt", ALT_XML);
    let (events, shutdown) = apply_command(&mut core, SimCommand::LoadNetwork { request: 7, path: alt.clone() });
    assert!(!shutdown);
    assert_eq!(events.len(), 2, "成功 = Static + Frame 事件序列");
    match &events[0] {
        WorkerEvent::Static { epoch, view, origin } => {
            assert_eq!(*epoch, 1, "新 epoch");
            assert_eq!(view.roads.len(), 1);
            assert_eq!(view.roads[0].edge, 7, "静态视图来自新路网");
            assert!((view.roads[0].length - 250.0).abs() < 1e-9);
            assert_eq!(*origin, StaticOrigin::Load(7), "事件携带加载请求身份");
        }
        other => panic!("首事件应为 Static，实际 {other:?}"),
    }
    match &events[1] {
        WorkerEvent::Frame(frame) => {
            assert_eq!(frame.epoch, 1);
            assert_eq!(frame.state.epoch, 1);
            assert_eq!(frame.state.seq, 0, "seq 归零");
            assert_eq!(frame.view.seq, 0);
            assert_eq!(frame.state.sim_time, 0.0);
            assert!(!frame.state.playing, "切换后暂停");
            assert!(!frame.state.finished);
            assert!((frame.state.dt - 0.1).abs() < 1e-12, "沿用当前 dt");
            assert_eq!(frame.view.vehicles.len(), 0);
        }
        other => panic!("次事件应为 Frame，实际 {other:?}"),
    }
    assert_eq!(core.epoch(), 1);
    assert_eq!(core.seq(), 0);
    assert!(!core.playing());
    assert!((core.speed() - 2.0).abs() < 1e-12, "速度倍率保留");
    assert_eq!(core.static_view().roads[0].edge, 7);
    let _ = std::fs::remove_file(&alt);
}

#[test]
fn load_network_failure_keeps_sim_epoch_seq_and_still_steppable() {
    let mut core = minimal_core("load_fail");
    let _ = core.step_once();
    let _ = core.step_once();
    core.set_playing(true);
    let before = core.state();
    assert_eq!(before.seq, 2);
    assert!(before.playing);

    let missing = std::env::temp_dir().join(format!(
        "liikesim_gui_missing_load_{}_{}.xml",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_file(&missing);
    let (events, shutdown) = apply_command(&mut core, SimCommand::LoadNetwork { request: 9, path: missing });
    assert!(!shutdown);
    assert_eq!(events.len(), 1, "失败只回一个 LoadFailed，无 Static/Frame");
    match &events[0] {
        WorkerEvent::LoadFailed { request, message } => {
            assert_eq!(*request, 9);
            assert!(!message.is_empty());
        }
        other => panic!("失败应回 LoadFailed，实际 {other:?}"),
    }
    let after = core.state();
    assert_eq!(before, after, "失败必须保持仿真/epoch/seq/播放态全部不变");
    assert_eq!(core.static_view().roads[0].edge, 1, "仍为旧路网");
    let step = core.step_once().expect("失败后仍可继续单步");
    assert_eq!(step.epoch, 0);
    assert_eq!(step.state.seq, 3);
    assert!(step.state.playing, "播放态未被失败加载打断");
}

#[test]
fn worker_thread_load_network_emits_new_epoch_or_error_and_stays_usable() {
    let path = temp_network("worker_load");
    let alt = temp_network_with("worker_alt", ALT_XML);
    let handle = WorkerHandle::spawn(path.clone(), 0.1, Arc::new(|| {}));
    let _ = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Frame(f) if f.epoch == 0 && f.state.seq == 0),
        Duration::from_secs(5),
    );

    assert!(handle.send(SimCommand::LoadNetwork { request: 1, path: alt.clone() }));
    let ev = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Static { epoch, .. } if *epoch == 1),
        Duration::from_secs(5),
    );
    match ev {
        WorkerEvent::Static { epoch, view, origin } => {
            assert_eq!(epoch, 1);
            assert_eq!(view.roads[0].edge, 7);
            assert_eq!(origin, StaticOrigin::Load(1));
        }
        other => panic!("应为新 epoch 的 Static，实际 {other:?}"),
    }
    let ev = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Frame(f) if f.epoch == 1 && f.state.seq == 0),
        Duration::from_secs(5),
    );
    match ev {
        WorkerEvent::Frame(frame) => {
            assert!(!frame.state.playing);
            assert_eq!(frame.state.sim_time, 0.0);
        }
        other => panic!("应为新 epoch 的 Frame，实际 {other:?}"),
    }

    let missing = std::env::temp_dir().join(format!(
        "liikesim_gui_missing_load_{}_{}.xml",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_file(&missing);
    assert!(handle.send(SimCommand::LoadNetwork { request: 2, path: missing }));
    let ev = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::LoadFailed { .. }),
        Duration::from_secs(5),
    );
    assert!(matches!(ev, WorkerEvent::LoadFailed { request: 2, .. }));

    // 失败后 worker 仍可用：Step 在新 epoch=1 上继续，seq=1。
    assert!(handle.send(SimCommand::Step));
    let ev = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Frame(f) if f.epoch == 1 && f.state.seq == 1),
        Duration::from_secs(5),
    );
    assert!(matches!(ev, WorkerEvent::Frame(_)));
    drop(handle);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&alt);
}

#[test]
fn control_signal_success_emits_result_with_same_seq_refresh() {
    let mut core = signal_core();
    let _ = core.step_once();
    let before = core.state();
    assert_eq!(before.seq, 1);
    let op = RuntimeOp::SetPhase {
        node_id: 1,
        phase_no: 2,
    };
    let (events, shutdown) = apply_command(&mut core, SimCommand::Control(op.clone()));
    assert!(!shutdown);
    assert_eq!(events.len(), 1, "控制命令只回一条 ControlResult");
    match &events[0] {
        WorkerEvent::ControlResult {
            epoch,
            seq,
            op: ev_op,
            ok,
            message,
            refresh,
        } => {
            assert_eq!(*epoch, before.epoch);
            assert_eq!(*seq, before.seq, "控制不递增 seq");
            assert_eq!(ev_op, &op);
            assert!(*ok);
            assert_eq!(message, "设置信号灯相位成功");
            let frame = refresh.as_ref().expect("成功必须带同 seq 刷新帧");
            assert_eq!(frame.epoch, before.epoch);
            assert_eq!(frame.state, before, "不推进时间/不播/不改 finished");
            assert_eq!(frame.view.seq, before.seq);
            let node = frame
                .view
                .signals
                .iter()
                .find(|n| n.node_id == 1)
                .expect("节点 1");
            assert_eq!(node.phase, 2, "刷新帧已反映新相位");
        }
        other => panic!("应为 ControlResult，实际 {other:?}"),
    }
    let after = core.state();
    assert_eq!(before, after, "控制成功不改变 worker 状态");
    let next = core.step_once().expect("控制后仍可单步");
    assert_eq!(next.state.seq, 2, "下一步 seq 正常递增");
}

#[test]
fn control_signal_failure_has_no_refresh_and_keeps_state() {
    let mut core = signal_core();
    let before = core.state();
    let op = RuntimeOp::SetPhase {
        node_id: 99,
        phase_no: 1,
    };
    let (events, shutdown) = apply_command(&mut core, SimCommand::Control(op));
    assert!(!shutdown);
    assert_eq!(events.len(), 1);
    match &events[0] {
        WorkerEvent::ControlResult {
            seq,
            ok,
            message,
            refresh,
            ..
        } => {
            assert_eq!(*seq, 0);
            assert!(!ok);
            assert_eq!(message, "设置信号灯相位失败：交叉口99不存在");
            assert!(refresh.is_none(), "失败不产生刷新帧");
        }
        other => panic!("应为 ControlResult，实际 {other:?}"),
    }
    assert_eq!(core.state(), before, "失败不改任何状态");
}

#[test]
fn worker_thread_control_roundtrip_keeps_stepping() {
    let path = temp_network("worker_ctl");
    let handle = WorkerHandle::spawn(path.clone(), 0.1, Arc::new(|| {}));
    let _ = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Frame(f) if f.epoch == 0 && f.state.seq == 0),
        Duration::from_secs(5),
    );
    let op = RuntimeOp::SetPhaseDuration {
        node_id: 1,
        phase_no: 1,
        duration: 30,
    };
    assert!(handle.send(SimCommand::Control(op.clone())));
    let ev = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::ControlResult { .. }),
        Duration::from_secs(5),
    );
    match ev {
        WorkerEvent::ControlResult {
            epoch,
            seq,
            op: got,
            ok,
            refresh,
            ..
        } => {
            assert_eq!(epoch, 0);
            assert_eq!(seq, 0, "无信号路网：节点 1 不存在相位，协议失败");
            assert_eq!(got, op);
            assert!(!ok);
            assert!(refresh.is_none());
        }
        other => panic!("应为 ControlResult，实际 {other:?}"),
    }
    assert!(handle.send(SimCommand::Step));
    let ev = recv_until(
        &handle,
        |e| matches!(e, WorkerEvent::Frame(f) if f.epoch == 0 && f.state.seq == 1),
        Duration::from_secs(5),
    );
    assert!(matches!(ev, WorkerEvent::Frame(_)));
    drop(handle);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn control_lane_open_refreshes_frame_overlay_with_same_seq() {
    let mut core = lane_core();
    let before = core.state();
    let op = RuntimeOp::SetLaneOpen {
        edge: 1,
        lane: 2,
        open: false,
    };
    let (events, shutdown) = apply_command(&mut core, SimCommand::Control(op));
    assert!(!shutdown);
    assert_eq!(events.len(), 1);
    match &events[0] {
        WorkerEvent::ControlResult {
            seq,
            ok,
            message,
            refresh,
            ..
        } => {
            assert_eq!(*seq, before.seq);
            assert!(*ok, "{message}");
            assert_eq!(message, "设置车道开闭状态成功");
            let frame = refresh.as_ref().expect("成功带刷新帧");
            assert_eq!(frame.state.seq, before.seq);
            let overlay = frame
                .view
                .lane_overlays
                .iter()
                .find(|o| o.edge == 1 && o.lane == 2)
                .expect("覆盖层");
            assert_eq!(overlay.open, Some(false));
        }
        other => panic!("应为 ControlResult，实际 {other:?}"),
    }
    assert_eq!(core.state(), before);
}

#[test]
fn control_rsu_success_and_failure_events_carry_expected_refresh() {
    let mut core = rsu_core(true);
    let before = core.state();
    let (events, _) = apply_command(
        &mut core,
        SimCommand::Control(RuntimeOp::SetRsuSpeedLimit {
            rsu_id: "RSU_1".to_string(),
            kmh: 50.0,
        }),
    );
    assert_eq!(events.len(), 1);
    match &events[0] {
        WorkerEvent::ControlResult {
            ok,
            message,
            refresh,
            ..
        } => {
            assert!(*ok, "{message}");
            assert_eq!(message, "设置RSU目标限速成功");
            let frame = refresh.as_ref().expect("成功带刷新帧");
            assert_eq!(frame.state, before);
            let rsu = frame.view.rsu.as_ref().expect("帧带 RSU 状态");
            assert!(rsu.has_target);
            assert_eq!(rsu.target_kmh, 50.0);
        }
        other => panic!("应为 ControlResult，实际 {other:?}"),
    }

    let (events, _) = apply_command(
        &mut core,
        SimCommand::Control(RuntimeOp::SetRsuSpeedLimit {
            rsu_id: "RSU_9".to_string(),
            kmh: 50.0,
        }),
    );
    match &events[0] {
        WorkerEvent::ControlResult {
            ok,
            message,
            refresh,
            ..
        } => {
            assert!(!ok);
            assert_eq!(
                message,
                "设置RSU目标限速失败：RSU does not exist or is inactive: RSU_9"
            );
            assert!(refresh.is_none());
        }
        other => panic!("应为 ControlResult，实际 {other:?}"),
    }
    // 失败后已提交的目标不变。
    let after = core.state();
    assert_eq!(after, before);
    let frame = core.build_frame();
    assert_eq!(frame.view.rsu.as_ref().expect("RSU").target_kmh, 50.0);
}

#[test]
fn control_add_obstacle_refreshes_frame_with_new_block() {
    let mut core = obstacle_core();
    let before = core.state();
    let op = RuntimeOp::AddObstacle {
        kind: "落石".to_string(),
        size: 5.0,
        x: 100.0,
        y: 200.0,
    };
    let (events, shutdown) = apply_command(&mut core, SimCommand::Control(op));
    assert!(!shutdown);
    assert_eq!(events.len(), 1);
    match &events[0] {
        WorkerEvent::ControlResult {
            seq,
            ok,
            message,
            refresh,
            ..
        } => {
            assert_eq!(*seq, before.seq);
            assert!(*ok, "{message}");
            assert_eq!(message, "添加障碍物成功");
            let frame = refresh.as_ref().expect("成功带刷新帧");
            assert_eq!(frame.state, before);
            assert_eq!(frame.view.obstacles.len(), 1);
            assert_eq!(frame.view.obstacles[0].obstacle_type, "落石");
            assert_eq!(frame.view.obstacles[0].center, [100.0, 200.0]);
        }
        other => panic!("应为 ControlResult，实际 {other:?}"),
    }
    assert_eq!(core.state(), before, "不改 seq/time/playing");
}

#[test]
fn control_people_add_is_pending_and_visible_after_step() {
    let mut core = obstacle_core();
    let before = core.state();
    let op = RuntimeOp::AddPerson {
        id: 7,
        x: 10.0,
        y: 20.0,
    };
    let (events, shutdown) = apply_command(&mut core, SimCommand::Control(op));
    assert!(!shutdown);
    assert_eq!(events.len(), 1);
    match &events[0] {
        WorkerEvent::ControlResult {
            seq,
            ok,
            message,
            refresh,
            ..
        } => {
            assert_eq!(*seq, before.seq);
            assert!(*ok, "{message}");
            assert_eq!(message, "添加行人成功");
            let frame = refresh.as_ref().expect("成功带刷新帧");
            assert_eq!(frame.state, before);
            assert!(frame.view.people.is_empty(), "pending：同帧不可见");
        }
        other => panic!("应为 ControlResult，实际 {other:?}"),
    }
    assert_eq!(core.state(), before, "控制不推进仿真");

    let step = core.step_once().expect("单步落地 pending");
    assert_eq!(step.state.seq, before.seq + 1);
    let person = step
        .view
        .people
        .iter()
        .find(|p| p.id == 7)
        .expect("下一步后落地");
    assert_eq!((person.x, person.y), (10.0, 20.0));
}

#[test]
fn step_records_trajectory_and_clear_on_reset_and_load() {
    let mut core = minimal_core("record");
    core.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v1",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));
    let frame = core.step_once().expect("step");
    assert_eq!(frame.state.seq, 1);
    assert_eq!(core.with_recorder_for_test(|r| r.trajectory_row_count()), 1);
    assert!(core.with_recorder_for_test(|r| r.queue_csv_text()).starts_with("时间,路段编号,车道编号,排队长度\r\n"));

    let (static_view, reset_frame) = core.reset();
    assert_eq!(static_view.schema_version, reset_frame.view.schema_version);
    assert_eq!(reset_frame.state.seq, 0);
    assert!(core.with_recorder_for_test(|r| r.is_empty()), "reset 必须清空记账");

    core.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v2",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));
    core.step_once().expect("step");
    assert_eq!(core.with_recorder_for_test(|r| r.trajectory_row_count()), 1);
    let path = temp_network("record_load");
    let (_, loaded) = core.load_network(&path).expect("load");
    let _ = std::fs::remove_file(&path);
    assert_eq!(loaded.state.seq, 0);
    assert!(core.with_recorder_for_test(|r| r.is_empty()), "load_network 必须清空记账");
}

#[test]
fn export_results_uses_show_simulation_result_and_reports_new_files() {
    let mut core = minimal_core("export");
    core.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v1",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));
    core.step_once().expect("step1");
    core.step_once().expect("step2");
    let before = core.state();

    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "liikesim_gui_export_{}_{}",
        std::process::id(),
        id
    ));
    let _ = std::fs::remove_dir_all(&dir);

    let (events, shutdown) = apply_command(
        &mut core,
        SimCommand::ExportResults {
            dir: dir.clone(),
            epoch: before.epoch,
            seq: before.seq,
        },
    );
    assert!(!shutdown);
    assert_eq!(events.len(), 1);
    let WorkerEvent::ExportResult {
        epoch,
        seq,
        message,
        files,
        failures,
    } = &events[0]
    else {
        panic!("应为 ExportResult，实际 {:?}", events[0]);
    };
    assert_eq!(*epoch, before.epoch);
    assert_eq!(*seq, before.seq);
    assert_eq!(message, liikesim_rs::result_api::SUCCESS_TEXT);
    assert!(failures.is_empty(), "成功导出不得报告失败：{failures:?}");
    assert_eq!(core.state(), before, "导出不推进仿真/不改 seq/epoch");
    assert_eq!(files.len(), 2, "队列 + 轨迹：{files:?}");
    assert!(files.iter().any(|f| f.ends_with("-simQueue.csv")));
    assert!(files.iter().any(|f| f.ends_with("-simTrajectory.csv")));

    let queue_file = files
        .iter()
        .find(|f| f.ends_with("-simQueue.csv"))
        .expect("queue file");
    let traj_file = files
        .iter()
        .find(|f| f.ends_with("-simTrajectory.csv"))
        .expect("traj file");
    let queue_text = std::fs::read_to_string(queue_file).expect("读队列");
    let traj_text = std::fs::read_to_string(traj_file).expect("读轨迹");
    assert!(queue_text.starts_with("时间,路段编号,车道编号,排队长度\r\n"));
    assert_eq!(queue_text.lines().count(), 1, "无信控车道 ⇒ 仅表头");
    let traj_lines: Vec<_> = traj_text.lines().collect();
    assert_eq!(traj_lines[0], "simTime,vehicleId,x,y,z,radian,speed");
    assert_eq!(traj_lines.len(), 3, "表头 + 2 步 × 1 车");
    assert!(traj_lines.iter().skip(1).all(|l| l.split(',').nth(1) == Some("v1")));
    assert_eq!(queue_text, core.with_recorder_for_test(|r| r.queue_csv_text()), "队列文件与 record_step 记账逐字节同源");
    assert_eq!(traj_text, core.with_recorder_for_test(|r| r.trajectory_csv_text()), "轨迹文件与 record_step 记账逐字节同源");

    // 第二次导出只报新增的两个文件（旧文件不在 files 里）。
    let second = core.export_results(&dir, before.epoch, before.seq);
    let WorkerEvent::ExportResult { files: files2, .. } = second else {
        panic!("应为 ExportResult");
    };
    assert_eq!(files2.len(), 2);
    assert!(files2.iter().all(|f| !files.contains(f)));

    // 快照 epoch/seq 与 worker 当前不一致：拒绝导出、不写文件、提示刷新。
    let stale_dir = dir.join("stale");
    let stale = core.export_results(&stale_dir, before.epoch, before.seq + 1);
    let WorkerEvent::ExportResult { message, files, .. } = stale else {
        panic!("应为 ExportResult");
    };
    assert!(message.contains("结果快照已过期"), "{message}");
    assert!(files.is_empty());
    assert!(!stale_dir.exists(), "拒绝导出不应创建目录或文件");
    let stale_epoch = core.export_results(&stale_dir, before.epoch + 1, before.seq);
    let WorkerEvent::ExportResult { message, .. } = stale_epoch else {
        panic!("应为 ExportResult");
    };
    assert!(message.contains("结果快照已过期"), "{message}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_failure_reports_receipt_failures_while_message_keeps_r1_success() {
    let mut core = minimal_core("export_fail");
    core.with_sim_for_test(|sim| {
        sim.insert_external_vehicle(
            "v1",
            &VehicleParams::default(),
            Landing::on_road(1, 1, 10.0),
        )
    });
    core.step_once().expect("step");
    let before = core.state();
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let base = std::env::temp_dir().join(format!(
        "liikesim_gui_export_fail_{}_{}",
        std::process::id(),
        id
    ));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let blocker = base.join("blocker.txt");
    std::fs::write(&blocker, b"not a directory").unwrap();
    let bad_dir = blocker.join("sub");
    let event = core.export_results(&bad_dir, before.epoch, before.seq);
    let WorkerEvent::ExportResult {
        message,
        files,
        failures,
        ..
    } = event
    else {
        panic!("应为 ExportResult");
    };
    assert_eq!(message, liikesim_rs::result_api::SUCCESS_TEXT, "socket 协议仍遵循 R1 成功串");
    assert!(files.is_empty(), "写盘失败不得列任何文件：{files:?}");
    assert_eq!(failures.len(), 2, "队列+轨迹各报一条失败：{failures:?}");
    assert!(
        failures.iter().all(|err| err.contains("结果目录不可用")),
        "{failures:?}"
    );
    assert!(!bad_dir.exists());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn export_receipt_source_gate_ignores_comments_and_string_literals() {
    let raw = include_str!("../controller.rs");
    let code = crate::test_scan::mask_code_only(raw);
    assert!(
        code.contains("self.round.export_results_with_receipt(dir)"),
        "导出实现必须调用真实回执接口"
    );
    assert_eq!(
        code.matches("export_results_with_receipt").count(),
        1,
        "只有真实调用应计入；注释/字符串里再写方法名不得满足门禁"
    );
    assert!(!code.contains("result_file_names"));
    assert!(!code.contains(".difference(&before)"));

    // 反例：只剩注释/字符串提到方法名时必须判为未出现（旧门禁会被它满足）。
    let only_comment =
        "// self.round.export_results_with_receipt(dir);\nlet s = \"export_results_with_receipt\";\n";
    let masked = crate::test_scan::mask_code_only(only_comment);
    assert!(
        !masked.contains("export_results_with_receipt"),
        "注释/字符串不得满足源码门禁：{masked:?}"
    );
}

#[test]
fn export_results_receipt_lists_only_files_written_this_call() {
    let mut core = minimal_core("export_receipt");
    core.with_sim_for_test(|sim| {
        sim.insert_external_vehicle(
            "v1",
            &VehicleParams::default(),
            Landing::on_road(1, 1, 10.0),
        )
    });
    core.step_once().expect("step");
    let before = core.state();
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "liikesim_gui_export_receipt_{}_{}",
        std::process::id(),
        id
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // 预先存在的无关文件 + 旧残件（上次导出留下的轨迹文件）绝不能进本次回执。
    let unrelated = dir.join("unrelated.csv");
    std::fs::write(&unrelated, b"other-writer").unwrap();
    let residual = dir.join("1700000000000-simTrajectory.csv");
    std::fs::write(&residual, b"stale-residual").unwrap();

    // 导出期间另一个写者持续新增无关文件（异步新增），回执仍只列本次真实写成的文件。
    let writer_dir = dir.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_writer = Arc::clone(&stop);
    let writer = std::thread::spawn(move || {
        let mut n = 0u32;
        while !stop_writer.load(Ordering::Relaxed) && n < 200 {
            let _ = std::fs::write(writer_dir.join(format!("async-{n}.csv")), b"async-writer");
            n += 1;
        }
    });
    let event = core.export_results(&dir, before.epoch, before.seq);
    stop.store(true, Ordering::Relaxed);
    writer.join().expect("异步写者线程不得 panic");

    let WorkerEvent::ExportResult {
        epoch,
        seq,
        message,
        files,
        failures,
    } = event
    else {
        panic!("应为 ExportResult");
    };
    assert_eq!((epoch, seq), (before.epoch, before.seq));
    assert_eq!(message, liikesim_rs::result_api::SUCCESS_TEXT);
    assert!(failures.is_empty(), "成功导出不得报告失败：{failures:?}");
    assert_eq!(files.len(), 2, "只列本次真实写成的队列+轨迹：{files:?}");
    let queue_file = files
        .iter()
        .find(|f| f.ends_with("-simQueue.csv"))
        .expect("队列文件");
    let traj_file = files
        .iter()
        .find(|f| f.ends_with("-simTrajectory.csv"))
        .expect("轨迹文件");
    assert_ne!(queue_file, &residual.to_string_lossy().to_string());
    assert_eq!(
        std::fs::read_to_string(queue_file).unwrap(),
        core.with_recorder_for_test(|r| r.queue_csv_text()),
        "队列文件与本次记账同源"
    );
    assert_eq!(
        std::fs::read_to_string(traj_file).unwrap(),
        core.with_recorder_for_test(|r| r.trajectory_csv_text()),
        "轨迹文件与本次记账同源"
    );
    assert_eq!(std::fs::read(&unrelated).unwrap(), b"other-writer");
    assert_eq!(std::fs::read(&residual).unwrap(), b"stale-residual");
    assert!(
        files.iter().all(|f| !f.contains("unrelated.csv") && !f.contains("async-")),
        "无关文件与异步新增不得混入回执：{files:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_result_event_keeps_partial_receipt_and_reports_failures() {
    let receipt = liikesim_rs::result_api::ExportReceipt {
        files: vec![PathBuf::from(r"C:\out\111-simQueue.csv")],
        failures: vec!["写轨迹结果文件失败：模拟磁盘错误".to_string()],
    };
    let event = export_result_event(7, 11, receipt);
    let WorkerEvent::ExportResult {
        epoch,
        seq,
        message,
        files,
        failures,
    } = event
    else {
        panic!("应为 ExportResult");
    };
    assert_eq!((epoch, seq), (7, 11));
    assert_eq!(message, liikesim_rs::result_api::SUCCESS_TEXT);
    assert_eq!(files, vec![r"C:\out\111-simQueue.csv".to_string()]);
    assert_eq!(
        failures,
        vec!["写轨迹结果文件失败：模拟磁盘错误".to_string()]
    );
}

#[test]
fn refresh_results_returns_snapshot_without_advancing_simulation() {
    let mut core = minimal_core("refresh");
    core.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v1",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));
    core.step_once().expect("step");
    let before = core.state();
    let (events, shutdown) = apply_command(&mut core, SimCommand::RefreshResults);
    assert!(!shutdown);
    assert_eq!(events.len(), 1);
    let WorkerEvent::ResultSnapshot(snapshot) = &events[0] else {
        panic!("应为 ResultSnapshot，实际 {:?}", events[0]);
    };
    assert_eq!((snapshot.epoch, snapshot.seq), (before.epoch, before.seq));
    assert_eq!(snapshot.trajectory_rows, 1);
    assert_eq!(snapshot.vehicle_count, 1);
    assert_eq!(core.state(), before, "刷新结果不推进仿真");
}

#[test]
fn nmv_runtime_binds_only_when_inputs_nonempty_and_advances_with_steps() {
    let empty = minimal_core("nmv-empty");
    assert_eq!(empty.nmv_agent_count(), None, "空输入表不绑定");
    let xml = MINIMAL_XML.replace(
        "</root>",
        r#"<nonMotorizedVehicles><nonMotorizedVehInput startTime="0" endTime="2" roadNo="1" fino="1" fiName="n" volume="2"/></nonMotorizedVehicles></root>"#,
    );
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!("liikesim_gui_nmv_{}_{}.xml", std::process::id(), id));
    std::fs::write(&path, xml).expect("写临时路网");
    let net = load_network(&path).expect("解析");
    let _ = std::fs::remove_file(&path);
    let mut core = WorkerCore::new_with_config(net, 0.1, &SimConfig::default());
    assert!(core.nmv_agent_count().is_some(), "非空输入表绑定");
    assert_eq!(core.nmv_agent_count(), Some(0));
    core.step_once().expect("step");
    assert_eq!(core.nmv_agent_count(), Some(1), "首步生成 0s 个体");
    for _ in 0..10 {
        core.step_once().expect("step");
    }
    assert_eq!(core.nmv_agent_count(), Some(2), "t=1.1 生成第二个");
    let _ = core.reset();
    assert_eq!(core.nmv_agent_count(), Some(0), "复位清空个体并重新绑定");
}

// ============ 回合 owner 接入不变量（B1–B8）============

#[test]
fn advance_steps_records_one_row_per_step_through_shared_round_owner() {
    let mut core = minimal_core("b1_advance");
    core.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v1",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));
    assert_eq!(core.advance_steps(4), 4, "应实际推进 4 步");
    assert_eq!(core.seq(), 4);
    assert!((core.state().sim_time - 0.4).abs() < 1e-9, "4 × 0.1 s");
    assert_eq!(
        core.with_recorder_for_test(|r| r.trajectory_row_count()),
        4,
        "每步恰记一行（不是每批一行）"
    );
    assert_eq!(
        core.with_recorder_for_test(|r| r.queue_csv_text()),
        "时间,路段编号,车道编号,排队长度\r\n",
        "无信控车道 ⇒ 队列 CSV 仅表头"
    );

    let frame = core.step_once().expect("再单步");
    assert_eq!(frame.state.seq, 5);
    assert_eq!(core.seq(), 5);
    assert_eq!(core.with_recorder_for_test(|r| r.trajectory_row_count()), 5);
}

#[test]
fn reset_and_load_clear_round_recorder_through_shared_owner() {
    let mut core = minimal_core("b2_reset_load");
    core.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v1",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));
    let _ = core.step_once();
    let _ = core.step_once();
    assert_eq!(core.with_recorder_for_test(|r| r.trajectory_row_count()), 2, "步进 2 次已记账");
    core.set_playing(true);

    let (_, reset_frame) = core.reset();
    assert_eq!(core.seq(), 0, "reset 后 seq 归零");
    assert_eq!(core.epoch(), 1, "reset 后 epoch 加一");
    assert!(!core.playing(), "reset 后暂停");
    assert!(!core.state().finished, "reset 清 finished");
    assert_eq!(reset_frame.state.seq, 0);
    assert_eq!(core.state().sim_time, 0.0, "reset 后内核时钟归零");
    assert!(
        core.with_recorder_for_test(|r| r.is_empty()),
        "reset 必须经同一回合 owner 清空记账"
    );

    core.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v2",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));
    let _ = core.step_once().expect("reset 后单步");
    assert_eq!(core.with_recorder_for_test(|r| r.trajectory_row_count()), 1, "新一局只记 1 行");

    let alt = temp_network_with("b2_alt", ALT_XML);
    let (_, loaded) = core.load_network(&alt).expect("加载备用路网");
    let _ = std::fs::remove_file(&alt);
    assert_eq!(core.epoch(), 2, "load_network 成功 epoch 加一");
    assert_eq!(core.seq(), 0, "load_network 成功 seq 归零");
    assert_eq!(loaded.state.seq, 0);
    assert!(
        core.with_recorder_for_test(|r| r.is_empty()),
        "load_network 必须经同一回合 owner 清空记账"
    );
    assert_eq!(core.state().sim_time, 0.0);
    assert_eq!(core.static_view().roads[0].edge, 7, "新路网生效");
}

#[test]
fn load_network_failure_leaves_sim_recorder_epoch_and_seq_untouched() {
    let mut core = minimal_core("b3_load_fail");
    core.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v1",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));
    let _ = core.step_once();
    let _ = core.step_once();
    assert_eq!(core.with_recorder_for_test(|r| r.trajectory_row_count()), 2);
    let before = core.state();

    // 非法内容（非路网文本）：解析失败必须发生在 replace_sim 之前
    let bad = temp_network_with("b3_bad", "not-a-network-at-all");
    let err = core.load_network(&bad).expect_err("非法路网必须失败");
    let _ = std::fs::remove_file(&bad);
    assert!(!err.is_empty(), "失败消息非空");
    assert_eq!(
        core.state(),
        before,
        "失败必须保持 epoch/seq/playing/finished/sim_time 全不变"
    );
    assert_eq!(core.epoch(), before.epoch);
    assert_eq!(core.seq(), before.seq);
    assert_eq!(
        core.with_recorder_for_test(|r| r.trajectory_row_count()),
        2,
        "失败不得清空或改动 recorder"
    );
    assert_eq!(core.static_view().roads[0].edge, 1, "仍为旧路网");

    let next = core.step_once().expect("失败后仍可推进");
    assert_eq!(next.state.seq, before.seq + 1);
    assert_eq!(core.with_recorder_for_test(|r| r.trajectory_row_count()), 3, "仍按每步记账");
}

#[test]
fn finished_boundary_records_exactly_the_final_step() {
    let path = temp_network("b4_end");
    let mut net = load_network(&path).expect("解析临时路网");
    let _ = std::fs::remove_file(&path);
    net.end_time = 0.3;
    let mut core = WorkerCore::new_with_config(net, 0.1, &SimConfig::default());
    core.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v1",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));
    core.set_playing(true);

    assert_eq!(
        core.advance_steps(10),
        3,
        "0.3 s / 0.1 s = 3 步即停（不是 10 步）"
    );
    assert_eq!(core.seq(), 3, "seq = 实际推进步数");
    assert!(core.state().finished);
    assert!(!core.playing(), "到达 end_time 自动暂停");
    assert!((core.state().sim_time - 0.3).abs() < 1e-9);
    assert_eq!(
        core.with_recorder_for_test(|r| r.trajectory_row_count()),
        3,
        "边界步也记账（不是 2，也不是 10）"
    );

    assert_eq!(core.advance_steps(1), 0, "finished 后不再推进");
    assert_eq!(core.seq(), 3);
    assert_eq!(core.with_recorder_for_test(|r| r.trajectory_row_count()), 3, "不追加记账");

    let (_, reset_frame) = core.reset();
    assert!(!reset_frame.state.finished);
    assert!(!core.state().finished, "reset 后可再次推进");
    core.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v1",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));
    assert_eq!(core.advance_steps(1), 1);
    assert_eq!(core.seq(), 1);
    assert_eq!(core.with_recorder_for_test(|r| r.trajectory_row_count()), 1);
}

#[test]
fn zero_steps_records_nothing_and_builds_no_frame() {
    let path = temp_network("b5_zero");
    let mut net = load_network(&path).expect("解析临时路网");
    let _ = std::fs::remove_file(&path);
    net.end_time = 0.1;
    let mut core = WorkerCore::new_with_config(net, 0.1, &SimConfig::default());
    core.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v1",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));

    assert_eq!(core.advance_steps(0), 0, "0 步不推进");
    assert!(core.step_batch(0).is_none(), "0 步不构建帧");
    assert_eq!(core.seq(), 0);
    assert_eq!(core.state().sim_time, 0.0);
    assert!(core.with_recorder_for_test(|r| r.is_empty()), "0 步不记账");

    let _ = core.step_once().expect("1 步到达 end_time");
    assert!(core.state().finished);
    assert_eq!(core.with_recorder_for_test(|r| r.trajectory_row_count()), 1);
    let before = core.state();

    assert_eq!(core.advance_steps(0), 0);
    assert!(core.step_batch(0).is_none());
    assert_eq!(core.advance_steps(1), 0, "finished 后不推进");
    assert!(core.step_once().is_none(), "finished 后不构建帧");
    assert_eq!(core.state(), before, "零步 / finished 后状态不变");
    assert_eq!(core.with_recorder_for_test(|r| r.trajectory_row_count()), 1, "行数不变");
}

#[test]
fn export_after_reset_and_stale_guard_use_shared_round_owner() {
    let mut core = minimal_core("b6_export");
    core.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v1",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));
    let _ = core.step_once();
    let _ = core.step_once();
    let before = core.state();
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "liikesim_gui_b6_export_{}_{}",
        std::process::id(),
        id
    ));
    let _ = std::fs::remove_dir_all(&dir);

    let (events, _) = apply_command(
        &mut core,
        SimCommand::ExportResults {
            dir: dir.clone(),
            epoch: before.epoch,
            seq: before.seq,
        },
    );
    let WorkerEvent::ExportResult {
        epoch,
        seq,
        message,
        files,
        failures,
    } = &events[0]
    else {
        panic!("应为 ExportResult，实际 {:?}", events[0]);
    };
    assert_eq!((*epoch, *seq), (before.epoch, before.seq));
    assert_eq!(message, liikesim_rs::result_api::SUCCESS_TEXT);
    assert!(failures.is_empty());
    assert_eq!(files.len(), 2, "队列 + 轨迹：{files:?}");
    let traj = files
        .iter()
        .find(|f| f.ends_with("-simTrajectory.csv"))
        .expect("轨迹文件");
    let traj_text = std::fs::read_to_string(traj).expect("读轨迹");
    assert_eq!(traj_text.lines().count(), 3, "表头 + 2 步 × 1 车");

    // reset 后导出到新子目录：只写队列文件（轨迹表空按空数据语义不写），不含上一局数据
    let (_, reset_frame) = core.reset();
    let sub = dir.join("after-reset");
    let (events, _) = apply_command(
        &mut core,
        SimCommand::ExportResults {
            dir: sub.clone(),
            epoch: reset_frame.epoch,
            seq: reset_frame.state.seq,
        },
    );
    let WorkerEvent::ExportResult {
        epoch: e2,
        seq: s2,
        message: msg2,
        files: files2,
        failures: f2,
    } = &events[0]
    else {
        panic!("应为 ExportResult，实际 {:?}", events[0]);
    };
    assert_eq!((*e2, *s2), (reset_frame.epoch, 0));
    assert_eq!(msg2, liikesim_rs::result_api::SUCCESS_TEXT);
    assert!(f2.is_empty());
    assert_eq!(files2.len(), 1, "重置后只写队列文件：{files2:?}");
    assert!(files2[0].ends_with("-simQueue.csv"), "{files2:?}");
    let queue_text = std::fs::read_to_string(&files2[0]).expect("读队列");
    assert_eq!(queue_text, "时间,路段编号,车道编号,排队长度\r\n");

    // stale 守卫：epoch / seq 任一不符 ⇒ 拒绝导出、不建目录、不改状态
    let before_stale = core.state();
    let stale_dir = dir.join("stale");
    let stale_epoch = core.export_results(&stale_dir, before_stale.epoch + 1, before_stale.seq);
    let WorkerEvent::ExportResult { message, files, .. } = stale_epoch else {
        panic!("应为 ExportResult");
    };
    assert!(message.contains("结果快照已过期"), "{message}");
    assert!(files.is_empty());
    assert!(!stale_dir.exists(), "拒绝导出不应创建目录或文件");
    let stale_seq = core.export_results(&stale_dir, before_stale.epoch, before_stale.seq + 1);
    let WorkerEvent::ExportResult { message, files, .. } = stale_seq else {
        panic!("应为 ExportResult");
    };
    assert!(message.contains("结果快照已过期"), "{message}");
    assert!(files.is_empty());
    assert!(!stale_dir.exists(), "拒绝导出不应创建目录或文件");
    assert_eq!(core.state(), before_stale, "stale 拒绝不改状态");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn result_snapshot_and_control_do_not_record_or_advance() {
    let mut core = minimal_core("b7_snapshot");
    core.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v1",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));
    let _ = core.step_once();
    assert_eq!(core.with_recorder_for_test(|r| r.trajectory_row_count()), 1);
    let before = core.state();

    let (events, _) = apply_command(&mut core, SimCommand::RefreshResults);
    let WorkerEvent::ResultSnapshot(snapshot) = &events[0] else {
        panic!("应为 ResultSnapshot，实际 {:?}", events[0]);
    };
    assert_eq!((snapshot.epoch, snapshot.seq), (before.epoch, before.seq));
    assert_eq!(snapshot.trajectory_rows, 1, "等于当前记账行数");
    assert_eq!(snapshot.vehicle_count, 1, "等于在网车数");
    assert_eq!(core.state(), before, "快照只读");
    assert_eq!(core.with_recorder_for_test(|r| r.trajectory_row_count()), 1, "快照不记账");

    let (_, reset_frame) = core.reset();
    let (events, _) = apply_command(&mut core, SimCommand::RefreshResults);
    let WorkerEvent::ResultSnapshot(snapshot) = &events[0] else {
        panic!("应为 ResultSnapshot");
    };
    assert_eq!((snapshot.epoch, snapshot.seq), (reset_frame.epoch, 0));
    assert_eq!(snapshot.trajectory_rows, 0, "reset 后快照行数归零");
    assert_eq!(snapshot.vehicle_count, 0, "reset 后车数归零");

    // 控制成功 / 失败都不改 recorder 行数与 seq / epoch
    let mut ctl = minimal_core("b7_control");
    ctl.with_sim_for_test(|sim| sim.insert_external_vehicle(
        "v1",
        &VehicleParams::default(),
        Landing::on_road(1, 1, 10.0),
    ));
    let _ = ctl.step_once();
    let rows_before = ctl.with_recorder_for_test(|r| r.trajectory_row_count());
    assert_eq!(rows_before, 1);
    let before_ctl = ctl.state();
    let (events, _) = apply_command(
        &mut ctl,
        SimCommand::Control(RuntimeOp::AddObstacle {
            kind: "落石".to_string(),
            size: 5.0,
            x: 1.0,
            y: 2.0,
        }),
    );
    match &events[0] {
        WorkerEvent::ControlResult { ok, message, .. } => assert!(*ok, "{message}"),
        other => panic!("应为 ControlResult，实际 {other:?}"),
    }
    assert_eq!(
        ctl.with_recorder_for_test(|r| r.trajectory_row_count()),
        rows_before,
        "成功控制不记账"
    );
    assert_eq!((ctl.seq(), ctl.epoch()), (before_ctl.seq, before_ctl.epoch));

    let (events, _) = apply_command(
        &mut ctl,
        SimCommand::Control(RuntimeOp::SetRsuSpeedLimit {
            rsu_id: "RSU_9".to_string(),
            kmh: 50.0,
        }),
    );
    match &events[0] {
        WorkerEvent::ControlResult { ok, refresh, .. } => {
            assert!(!ok);
            assert!(refresh.is_none());
        }
        other => panic!("应为 ControlResult，实际 {other:?}"),
    }
    assert_eq!(
        ctl.with_recorder_for_test(|r| r.trajectory_row_count()),
        rows_before,
        "失败控制不记账"
    );
    assert_eq!((ctl.seq(), ctl.epoch()), (before_ctl.seq, before_ctl.epoch));
    assert_eq!(ctl.state(), before_ctl, "控制不改状态");
}

#[test]
fn paused_signal_timing_change_refreshes_snapshot_without_recording() {
    use crate::results::{cycle_charts, cycle_csv_texts};

    let mut core = signal_core();
    core.with_sim_for_test(|sim| {
        let mut params = VehicleParams::default();
        params.norm_speed = 0.0;
        params.desired_speed = 0.0;
        sim.insert_external_vehicle("v1", &params, Landing::on_road(1, 1, 50.0));
    });
    assert_eq!(core.advance_steps(20), 20, "推进到 2.0 s 后保持暂停");
    assert!(!core.state().playing, "初始为暂停态");
    let snapshot = |core: &mut WorkerCore| {
        let (events, _) = apply_command(core, SimCommand::RefreshResults);
        match events.into_iter().next() {
            Some(WorkerEvent::ResultSnapshot(s)) => s,
            other => panic!("应为 ResultSnapshot，实际 {other:?}"),
        }
    };
    let before = snapshot(&mut core);
    assert_eq!(before.sim_time, 2.0);
    assert_eq!(before.cycle_analytics.cycles.get(&1), Some(&40));
    assert_eq!(before.cycle_analytics.cycles.get(&3), Some(&40));
    assert_eq!(before.cycle_analytics.cycles.len(), 2, "只有带信号连接器的出发路段入表");
    assert_eq!(
        before.cycle_analytics.buckets(1, 1).expect("路段 1 应产周期桶").last().map(|b| b.end_time),
        Some(40)
    );
    let raw_snapshot = |core: &mut WorkerCore| {
        core.with_recorder_for_test(|r| {
            (
                r.trajectory_row_count(),
                r.queue_row_count(),
                r.stats().steps(),
                r.stats().stop_times().clone(),
                r.stats().exit_records(),
            )
        })
    };
    let raw_before = raw_snapshot(&mut core);

    let (events, _) = apply_command(
        &mut core,
        SimCommand::Control(RuntimeOp::SetPhaseDuration {
            node_id: 1,
            phase_no: 1,
            duration: 30,
        }),
    );
    match &events[0] {
        WorkerEvent::ControlResult { ok, message, refresh, .. } => {
            assert!(*ok, "{message}");
            assert!(refresh.is_some(), "成功控制应带同 seq 刷新帧");
        }
        other => panic!("应为 ControlResult，实际 {other:?}"),
    }
    let after_state = core.state();
    assert_eq!((after_state.seq, after_state.sim_time), (20, 2.0), "控制不推进");
    assert!(!after_state.playing, "保持暂停");

    let after = snapshot(&mut core);
    assert_eq!(after.sim_time, before.sim_time);
    assert_eq!(after.trajectory_rows, before.trajectory_rows);
    assert_eq!(after.queue_rows, before.queue_rows);
    assert_eq!(after.cycle_analytics.cycles.get(&1), Some(&50), "节点 1 周期立即变为 50");
    assert_eq!(after.cycle_analytics.cycles.get(&3), Some(&40), "未改路口保持 40");
    assert_eq!(after.cycle_analytics.cycles.len(), 2);
    let buckets = after.cycle_analytics.buckets(1, 1).expect("周期桶");
    assert_eq!(buckets.last().map(|b| b.end_time), Some(50));
    let charts = cycle_charts(&after, 1, 1);
    assert_eq!(charts.len(), 3);
    for chart in &charts {
        assert_eq!(
            chart.series[0].points.last().map(|p| p[0]),
            Some(50.0),
            "{} 图表周期末时刻应与快照一致",
            chart.title
        );
    }
    let (delay_csv, stop_csv) = cycle_csv_texts(&after, 1, 1).expect("周期 CSV");
    assert!(delay_csv.contains(",50s,"), "{delay_csv}");
    assert!(stop_csv.contains(",50s,"), "{stop_csv}");
    assert!(!delay_csv.contains(",40s,"), "{delay_csv}");
    assert!(!stop_csv.contains(",40s,"), "{stop_csv}");
    assert_eq!(raw_snapshot(&mut core), raw_before, "刷新派生表不新增样本");

    let (events, _) = apply_command(
        &mut core,
        SimCommand::Control(RuntimeOp::SetPhaseDuration {
            node_id: 1,
            phase_no: 1,
            duration: 0,
        }),
    );
    match &events[0] {
        WorkerEvent::ControlResult { ok, refresh, .. } => {
            assert!(!ok, "0 秒时长应失败");
            assert!(refresh.is_none());
        }
        other => panic!("应为 ControlResult，实际 {other:?}"),
    }
    let after_fail = snapshot(&mut core);
    assert_eq!(after_fail.cycle_analytics.cycles.get(&1), Some(&50), "失败保留旧表");
    assert_eq!(raw_snapshot(&mut core), raw_before, "失败控制也不记账");
}
#[test]
fn snapshot_carries_space_time_and_pending_series_and_reset_clears_them() {
    let mut core = minimal_core("timespace");
    let params = VehicleParams { norm_speed: 10.0, ..Default::default() };
    core.with_sim_for_test(|sim| {
        sim.insert_external_vehicle("v1", &params, Landing::on_road(1, 1, 20.0));
    });
    assert_eq!(core.advance_steps(15), 15);
    let WorkerEvent::ResultSnapshot(snapshot) = core.result_snapshot() else {
        panic!("应为 ResultSnapshot");
    };
    assert_eq!(snapshot.epoch, 0);
    assert_eq!(snapshot.seq, 15);
    let edge = snapshot
        .space_time
        .edges
        .iter()
        .find(|edge| edge.edge == 1)
        .expect("minimal 路网有路段 1");
    assert!(!edge.cells.is_empty(), "推进 1.5 s 应留下速度样本");
    assert!(edge.cells.iter().all(|cell| cell.time_bin == 0), "1.5 s 仍属时间格 0");
    assert!(edge.cells.iter().any(|cell| cell.sample_count >= 1));
    assert_eq!(
        snapshot.pending_series,
        vec![[0.0, 0.0], [1.0, 0.0]],
        "每整秒桶记录一次入口积压"
    );

    let (_, _) = core.reset();
    let WorkerEvent::ResultSnapshot(cleared) = core.result_snapshot() else {
        panic!("应为 ResultSnapshot");
    };
    assert_eq!(cleared.epoch, 1);
    assert_eq!(cleared.space_time.edges.len(), 1, "Reset 保留网络行带定义");
    assert!(cleared.space_time.edges.iter().all(|edge| edge.cells.is_empty()));
    assert!(cleared.pending_series.is_empty(), "Reset 清空入口积压历史");
}
