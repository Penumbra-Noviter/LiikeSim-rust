
    use super::*;
    use std::net::TcpListener;

    /// 测试辅助入口：被 `helper_launch` 以子进程方式调用时执行动作后退出；
    /// 正常 `cargo test` 运行时环境变量未设置，直接返回（作为普通通过用例）。
    #[test]
    fn helper_entry() {
        let Ok(action) = std::env::var("LIIKESIM_EXP_HELPER") else {
            return;
        };
        let dir = PathBuf::from(std::env::var("LIIKESIM_EXP_DIR").unwrap_or_default());
        match action.as_str() {
            "progress" => {
                let _ = fs::write(
                    dir.join("progress.jsonl"),
                    "{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"done\"}\n",
                );
            }
            "done" => {
                let _ = fs::write(
                    dir.join("progress.jsonl"),
                    "{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"done\"}\n",
                );
                let _ = fs::write(dir.join("analysis.json"), "{}");
                let _ = fs::write(dir.join("dashboard.html"), "ok");
            }
            "fail" => {
                println!("training failed");
                std::process::exit(3);
            }
            "sleep" => {
                thread::sleep(Duration::from_secs(30));
            }
            "nodash" => {
                let _ = fs::write(dir.join("analysis.json"), "{}");
            }
            _ => {}
        }
        std::process::exit(0);
    }

    fn helper_launch(dir: &Path, attempt: u64, sweep_action: &str, analyze_action: &str) -> ExperimentLaunch {
        let exe = std::env::current_exe().unwrap();
        let args = || {
            vec![
                "--exact".to_string(),
                "experiment::tests::helper_entry".to_string(),
                "--nocapture".to_string(),
            ]
        };
        ExperimentLaunch {
            attempt,
            attempt_dir: dir.to_path_buf(),
            plan_json: "{}".to_string(),
            sweep_program: exe.display().to_string(),
            sweep_args: args(),
            analyze_program: exe.display().to_string(),
            analyze_args: args(),
            sweep_env: vec![
                ("LIIKESIM_EXP_HELPER".into(), sweep_action.into()),
                ("LIIKESIM_EXP_DIR".into(), dir.display().to_string()),
            ],
            analyze_env: vec![
                ("LIIKESIM_EXP_HELPER".into(), analyze_action.into()),
                ("LIIKESIM_EXP_DIR".into(), dir.display().to_string()),
            ],
            cwd: dir.parent().unwrap_or_else(|| Path::new(".")).to_path_buf(),
            fallback_total: 2,
        }
    }

    fn wait_terminal(panel: &mut ExperimentPanel, limit: Duration) -> ExperimentState {
        let started = Instant::now();
        while started.elapsed() < limit {
            panel.poll();
            if panel.state.is_terminal() {
                return panel.state;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panel.state
    }

    #[test]
    fn config_task_count_plan_and_validation() {
        let config = ExperimentConfig::default();
        assert_eq!(config.task_count(), 54);
        config.validate().unwrap();
        let plan = config.plan_json("exp");
        assert_eq!(plan["engine"], "rust");
        assert_eq!(plan["timing"]["max_sim_time"], 3600);
        assert_eq!(plan["timing"]["fixed"], true);
        assert_eq!(plan["demands"], json!([75, 100, 125]));
        assert_eq!(plan["seeds"], json!(["default", "7", "17"]));
        let mut small = config.clone();
        small.demands = vec![100];
        small.speeds = vec![108];
        small.seeds = vec!["default".into()];
        small.repeats = 2;
        assert_eq!(small.task_count(), 2);
        let mut bad = config.clone();
        bad.demands.clear();
        assert!(bad.validate().is_err());
        let mut bad = config.clone();
        bad.speeds.push(61);
        assert!(bad.validate().is_err());
        let mut bad = config.clone();
        bad.port = 80;
        assert!(bad.validate().is_err());
        let mut bad = config.clone();
        bad.jobs = 0;
        assert!(bad.validate().is_err());
        let mut bad = config.clone();
        bad.repeats = 0;
        assert!(bad.validate().is_err());
        let mut bad = config.clone();
        bad.output_dir = "   ".into();
        assert!(bad.validate().is_err());
    }

    #[test]
    fn stale_events_do_not_pollute_new_task() {
        let mut panel = ExperimentPanel::default();
        panel.attempt = 2;
        panel.state = ExperimentState::Running;
        let stale = ExperimentEvent {
            attempt: 1,
            state: ExperimentState::Failed,
            progress: ExperimentProgress::default(),
            detail: "old".into(),
        };
        assert!(!panel.apply_event(stale));
        assert_eq!(panel.state, ExperimentState::Running);
        let fresh = ExperimentEvent {
            attempt: 2,
            state: ExperimentState::Done,
            progress: ExperimentProgress { total: 1, done: 1, ..Default::default() },
            detail: "ok".into(),
        };
        assert!(panel.apply_event(fresh));
        assert_eq!(panel.state, ExperimentState::Done);
    }

    #[test]
    fn port_in_use_detects_listener() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(port_in_use(port));
        drop(listener);
    }

    #[test]
    fn build_launch_uses_chinese_space_path_and_new_attempt_dir() {
        let config = ExperimentConfig {
            demands: vec![100],
            speeds: vec![108],
            seeds: vec!["default".into()],
            output_dir: "runs/实验 目录".into(),
            ..ExperimentConfig::default()
        };
        let launch = build_launch(&config, 3).unwrap();
        assert!(launch.attempt_dir.ends_with("attempt-3"));
        assert!(launch.attempt_dir.to_string_lossy().contains("实验 目录"));
        assert!(launch.sweep_args.contains(&"--plan".to_string()));
        assert!(launch.sweep_args.iter().any(|a| a.ends_with("plan.json")));
        assert!(launch.sweep_args[1].contains("benchmarks"));
        assert!(launch.sweep_args[1].ends_with("sweep.py"));
    }

    fn scratch(name: &str) -> PathBuf {
        let tmp = std::env::temp_dir().join(format!("liikesim-gui-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        tmp
    }

    #[test]
    fn runner_done_requires_analysis_and_dashboard_files() {
        let tmp = scratch("exp");
        let dir = tmp.join("attempt-1");
        let launch = helper_launch(&dir, 1, "progress", "done");
        let mut panel = ExperimentPanel::default();
        panel.start_launch(launch, None).unwrap();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Done);
        assert!(panel.result_path().is_some());
        assert_eq!(panel.progress.done, 1);
        assert_eq!(panel.progress.total, 2);
        assert_eq!(panel.progress.failed, 0);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn runner_missing_dashboard_is_not_done() {
        let tmp = scratch("exp-nodash");
        let dir = tmp.join("attempt-1");
        let launch = helper_launch(&dir, 1, "progress", "nodash");
        let mut panel = ExperimentPanel::default();
        panel.start_launch(launch, None).unwrap();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Failed);
        assert!(panel.detail.contains("缺少分析产物"));
        assert!(panel.result_path().is_none());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn runner_failed_keeps_log_and_reports_exit_code() {
        let tmp = scratch("exp-fail");
        let dir = tmp.join("attempt-1");
        let launch = helper_launch(&dir, 1, "fail", "done");
        let mut panel = ExperimentPanel::default();
        panel.start_launch(launch, None).unwrap();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Failed);
        assert!(panel.detail.contains("退出码 3"));
        assert!(dir.join("run.log").is_file());
        assert!(dir.join("plan.json").is_file());
        assert!(fs::read_to_string(dir.join("run.log")).unwrap().contains("training failed"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn runner_analyze_failure_is_not_done() {
        let tmp = scratch("exp-analyze-fail");
        let dir = tmp.join("attempt-1");
        let launch = helper_launch(&dir, 1, "progress", "fail");
        let mut panel = ExperimentPanel::default();
        panel.start_launch(launch, None).unwrap();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Failed);
        assert!(panel.detail.contains("analyze 退出码 3"));
        assert!(panel.result_path().is_none());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cancel_kills_child_and_reports_cancelled() {
        let tmp = scratch("exp-cancel");
        let dir = tmp.join("attempt-1");
        let launch = helper_launch(&dir, 1, "sleep", "done");
        let mut panel = ExperimentPanel::default();
        panel.start_launch(launch, None).unwrap();
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(5) {
            panel.poll();
            if panel.state == ExperimentState::Running {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(panel.state, ExperimentState::Running);
        panel.cancel();
        let cancelled_at = Instant::now();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Cancelled);
        assert!(cancelled_at.elapsed() < Duration::from_secs(8));
        assert!(panel.result_path().is_none());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn panel_renders_headlessly_with_config_and_empty_result() {
        let ctx = eframe::egui::Context::default();
        let raw = eframe::egui::RawInput {
            screen_rect: Some(eframe::egui::Rect::from_min_size(
                eframe::egui::Pos2::ZERO,
                eframe::egui::vec2(1280.0, 830.0),
            )),
            ..Default::default()
        };
        let mut panel = ExperimentPanel::default();
        panel.visible = true;
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            panel.window_ui(ui.ctx());
        });
        assert!(panel.visible);
        assert_eq!(panel.config.task_count(), 54);
        assert!(panel.result_path().is_none());
    }

    #[test]
    fn retry_uses_new_attempt_directory_and_keeps_old_attempt() {
        let tmp = scratch("exp-retry");
        let dir1 = tmp.join("attempt-1");
        let launch1 = helper_launch(&dir1, 1, "fail", "done");
        let mut panel = ExperimentPanel::default();
        panel.config.output_dir = tmp.display().to_string();
        panel.start_launch(launch1, None).unwrap();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Failed);
        assert!(dir1.join("plan.json").is_file());
        let dir2 = tmp.join("attempt-2");
        let launch2 = helper_launch(&dir2, 2, "progress", "done");
        panel.start_launch(launch2, None).unwrap();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Done);
        assert!(dir1.join("plan.json").is_file());
        assert!(dir2.join("plan.json").is_file());
        let _ = fs::remove_dir_all(&tmp);
    }
