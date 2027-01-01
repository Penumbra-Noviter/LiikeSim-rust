
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn portable_root_stays_next_to_gui() {
        let gui = Path::new("portable kit/bin/gui.exe");
        assert_eq!(runtime_root(gui), Path::new("portable kit/bin"));
        assert!(repo_root().join("benchmarks/vsl/sweep.py").is_file());
    }

    #[test]
    fn runtime_root_walks_build_script_out_layout() {
        let exe = Path::new("repo/gui/target/debug/build/liikesim-gui/abc123/out/liikesim_gui-abc123.exe");
        assert_eq!(runtime_root(exe), Path::new("repo"));
    }

    #[test]
    fn missing_python_is_reported_before_attempt() {
        assert!(preflight(Path::new("."), "missing-python-1165.exe")
            .unwrap_err().contains("Python"));
    }

    /// 测试辅助入口：被 `helper_launch` 以子进程方式调用时执行动作后退出；
    /// 正常 `cargo test` 运行时环境变量未设置，直接返回（作为普通通过用例）。
    #[test]
    fn helper_entry() {
        let Ok(action) = std::env::var("LIIKESIM_EXP_HELPER") else {
            return;
        };
        let dir = PathBuf::from(std::env::var("LIIKESIM_EXP_DIR").unwrap_or_default());
        match action.as_str() {
            "sweep_guard" => {
                // sweep.py --out 必须是一个尚未存在的目录；旧布局（attempt 根已有 plan.json）
                // 会命中 FileExistsError / WinError 183，这里用退出码 9 复现同一契约。
                if dir.exists() {
                    eprintln!("output already exists: {}", dir.display());
                    std::process::exit(9);
                }
                if fs::create_dir_all(&dir).is_err() {
                    std::process::exit(8);
                }
                let _ = fs::write(
                    dir.join("progress.jsonl"),
                    "{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"done\"}\n",
                );
            }
            "progress" => {
                let _ = fs::create_dir_all(&dir);
                let _ = fs::write(
                    dir.join("progress.jsonl"),
                    "{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"done\"}\n",
                );
            }
            "done" => {
                let _ = fs::create_dir_all(&dir);
                let _ = fs::write(
                    dir.join("progress.jsonl"),
                    "{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"done\"}\n",
                );
                let _ = fs::write(dir.join("analysis.json"), "{\"complete\":true}");
                let _ = fs::write(dir.join("dashboard.html"), "ok");
            }
            "incomplete" => {
                let _ = fs::create_dir_all(&dir);
                let _ = fs::write(dir.join("analysis.json"), "{\"complete\":false}");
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
                let _ = fs::create_dir_all(&dir);
                let _ = fs::write(dir.join("analysis.json"), "{\"complete\":true}");
            }
            _ => {}
        }
        std::process::exit(0);
    }

    fn helper_launch(
        dir: &Path,
        attempt: u64,
        sweep_action: &str,
        replay_action: &str,
        analyze_action: &str,
    ) -> ExperimentLaunch {
        let exe = std::env::current_exe().unwrap();
        let args = || {
            vec![
                "--exact".to_string(),
                "experiment::tests::helper_entry".to_string(),
                "--nocapture".to_string(),
            ]
        };
        let data_dir = dir.join("data");
        ExperimentLaunch {
            attempt,
            attempt_dir: dir.to_path_buf(),
            data_dir: data_dir.clone(),
            plan_json: "{}".to_string(),
            resume: false,
            sweep_program: exe.display().to_string(),
            sweep_args: args(),
            replay_program: exe.display().to_string(),
            replay_args: args(),
            analyze_program: exe.display().to_string(),
            analyze_args: args(),
            sweep_env: vec![
                ("LIIKESIM_EXP_HELPER".into(), sweep_action.into()),
                ("LIIKESIM_EXP_DIR".into(), data_dir.display().to_string()),
            ],
            replay_env: vec![
                ("LIIKESIM_EXP_HELPER".into(), replay_action.into()),
                ("LIIKESIM_EXP_DIR".into(), data_dir.display().to_string()),
            ],
            analyze_env: vec![
                ("LIIKESIM_EXP_HELPER".into(), analyze_action.into()),
                ("LIIKESIM_EXP_DIR".into(), data_dir.display().to_string()),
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
    fn scenario_plan_object_matches_catalog_row_fields() {
        // 场景目录行只由 `scenario::ScenarioRow` 投影；计划里的对象必须与目录原文逐字段一致，
        // 防止第二份裸 `Value` 读取再次出现。
        let catalog: Value = serde_json::from_str(crate::scenario::EMBEDDED_CATALOG).unwrap();
        let raw = catalog["scenarios"]
            .as_array()
            .unwrap()
            .iter()
            .find(|scene| scene["id"] == "train-base-d7-i7")
            .expect("内嵌目录必须含 train-base-d7-i7");
        let mut config = ExperimentConfig::default();
        config.scenario_id = "train-base-d7-i7".into();
        let plan = config.plan_json("exp").unwrap();
        assert_eq!(&plan["scenario"], raw, "场景计划必须与目录行逐字段一致");
    }

    #[test]
    fn scenario_and_current_map_plans() {
    let mut scenario = ExperimentConfig::default();
    scenario.scenario_id = "train-base-d7-i7".into();
    let plan = scenario.plan_json("e").unwrap();
    assert_eq!(plan["scenario"]["id"], "train-base-d7-i7");
    assert!(plan.get("demands").is_none() && plan.get("seeds").is_none());
    assert_eq!(scenario.task_count(), scenario.speeds.len());

    let path = repo_root().join("networks/multi_entry_exit_highway.xml");
    let mut current = ExperimentConfig::default();
    current.net_path = path.to_string_lossy().into_owned();
    current.demands = vec![75, 100, 125];
    assert!(current.validate().is_ok());
    let plan = current.plan_json("e").unwrap();
    assert_eq!(plan["net_path"], current.net_path);
    assert_eq!(plan["demands"], json!([75, 100, 125]));
    assert_eq!(current.task_count(), 3 * current.speeds.len() * current.seeds.len());
    assert!(plan.get("scenario").is_none());

    let mut duplicate = current.clone();
    duplicate.demands = vec![75, 75];
    assert!(duplicate.validate().is_err(), "需求倍率不得重复");
    duplicate.demands = vec![101];
    assert!(duplicate.validate().is_err(), "只能使用计划中的需求档位");
    let mut conflict = current.clone();
    conflict.scenario_id = "train-base-d7-i7".into();
    assert!(conflict.validate().is_err(), "场景与当前地图不能同时设置");
}

    /// 相对 `net_path` 必须在 GUI 当前目录解析成绝对路径写入计划：子进程切到仓库根后
    /// 仍读取 GUI 校验的同一份字节，不会命中仓库根下同名异内容的路网。
    #[test]
    fn current_map_relative_path_is_absolute_in_plan_and_matches_gui_validation() {
        let dir = std::env::temp_dir().join(format!("liikesim_relative_net_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let gui_cwd = dir.join("gui");
        let repo_cwd = dir.join("repo");
        std::fs::create_dir_all(&gui_cwd).unwrap();
        std::fs::create_dir_all(&repo_cwd).unwrap();
        let gui_bytes = b"<root><!-- gui validated --></root>";
        let repo_bytes = b"<root><!-- repo other --></root>";
        std::fs::write(gui_cwd.join("same.xml"), gui_bytes).unwrap();
        std::fs::write(repo_cwd.join("same.xml"), repo_bytes).unwrap();

        let mut config = ExperimentConfig::default();
        config.demands = vec![100];
        config.net_path = "same.xml".into();
        assert!(config.validate_in(&gui_cwd).is_ok());
        let plan = config.plan_json_in("exp", &gui_cwd).unwrap();
        let net = plan["net_path"].as_str().expect("计划必须带 net_path");
        assert!(
            Path::new(net).is_absolute(),
            "相对路径必须解析成绝对路径再入计划：{net}"
        );
        assert_eq!(std::fs::read(net).unwrap(), gui_bytes);
        assert_ne!(std::fs::read(repo_cwd.join("same.xml")).unwrap(), gui_bytes);

        let mut missing = config.clone();
        missing.net_path = "only-in-repo.xml".into();
        std::fs::write(repo_cwd.join("only-in-repo.xml"), repo_bytes).unwrap();
        assert!(
            missing.validate_in(&gui_cwd).is_err(),
            "GUI 目录没有的文件不得因仓库根存在同名文件而通过校验"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_task_count_plan_and_validation() {
        let config = ExperimentConfig::default();
        assert_eq!(config.task_count(), 54);
        config.validate().unwrap();
        let plan = config.plan_json("exp").unwrap();
        // 锚点必须是 plan_defaults.json 原始对象，而不是同一 to_json() 重建（否则字段缺失/改名的变异存活）。
        let raw: Value = serde_json::from_str(PLAN_DEFAULTS_JSON).unwrap();
        assert_eq!(plan["schema_version"], raw["schema_version"]);
        assert_eq!(plan["template"], raw["template"]);
        assert_eq!(plan["engine"], raw["engine"]);
        assert_eq!(plan["timing"], raw["timing"], "plan_json.timing 必须逐字段等于默认值文件原始对象");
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
    fn plan_defaults_parse_is_cached_and_typed() {
        let defaults = plan_defaults();
        assert_eq!(defaults.schema_version, 1);
        assert_eq!(defaults.engine, "rust");
        assert_eq!(defaults.demands, vec![75, 100, 125]);
        assert_eq!(defaults.speeds, vec![60, 70, 80, 90, 100, 108], "解析时排序（与旧 default_speeds 一致）");
        assert_eq!(
            defaults.seeds,
            vec!["default".to_string(), "7".to_string(), "17".to_string()]
        );
        assert_eq!(defaults.repeats, IntBound { min: 1, max: 20 });
        assert_eq!(defaults.client_seed, IntBound { min: 0, max: 4294967295 });
        assert_eq!(defaults.port_min, 1024);
        assert_eq!(defaults.timing.time_step, 0.1);
        assert_eq!(defaults.timing.max_sim_time, 3600);
        assert!(defaults.timing.fixed);
        assert!(std::ptr::eq(plan_defaults(), plan_defaults()), "OnceLock 只解析一次");
    }

    #[test]
    fn plan_defaults_parse_rejects_invalid_defaults() {
        let base: Value = serde_json::from_str(PLAN_DEFAULTS_JSON).unwrap();
        let check_err = |mutate: &dyn Fn(&mut Value), expected: &str| {
            let mut bad = base.clone();
            mutate(&mut bad);
            let err = PlanDefaults::parse(&bad.to_string()).expect_err(expected);
            assert!(err.contains(expected), "期望错误含 {expected:?}，实得 {err:?}");
        };
        assert!(PlanDefaults::parse("{").is_err(), "非法 JSON 必须报错");
        check_err(&|v| {
            v.as_object_mut().unwrap().remove("seeds");
        }, "plan_defaults.seeds");
        check_err(&|v| v["repeats"]["max"] = json!(0), "不能大于 max");
        check_err(&|v| v["speeds"] = json!([108, "fast"]), "必须是整数");
        check_err(&|v| v["seeds"] = json!([7]), "必须是字符串");
        check_err(&|v| v["port_min"] = json!(0), "port_min");
        check_err(&|v| v["engine"] = json!("go"), "必须出现在 engines");
        check_err(&|v| v["schema_version"] = json!(2), "schema_version");
        check_err(&|v| v["timing"]["time_step"] = json!(0), "time_step");
        check_err(&|v| v["timing"]["fixed"] = json!(false), "fixed");
        check_err(&|v| v["timing"]["preheat"] = json!(-1), "preheat");
        check_err(&|v| v["timing"]["extra"] = json!(1), "恰含字段");
        check_err(&|v| v["speeds"] = json!([108, 108]), "不得有重复项");
        check_err(&|v| v["engines"] = json!([]), "不能为空");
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
        let launch = helper_launch(&dir, 1, "progress", "progress", "done");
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
        let launch = helper_launch(&dir, 1, "progress", "progress", "nodash");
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
        let launch = helper_launch(&dir, 1, "fail", "progress", "done");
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
        let launch = helper_launch(&dir, 1, "progress", "progress", "fail");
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
        let launch = helper_launch(&dir, 1, "sleep", "progress", "done");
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
        let launch1 = helper_launch(&dir1, 1, "fail", "progress", "done");
        let mut panel = ExperimentPanel::default();
        panel.config.output_dir = tmp.display().to_string();
        panel.start_launch(launch1, None).unwrap();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Failed);
        assert!(dir1.join("plan.json").is_file());
        let dir2 = tmp.join("attempt-2");
        let launch2 = helper_launch(&dir2, 2, "progress", "progress", "done");
        panel.start_launch(launch2, None).unwrap();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Done);
        assert!(dir1.join("plan.json").is_file());
        assert!(dir2.join("plan.json").is_file());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn spawn_failure_sets_failed_diagnostic_and_allows_retry() {
        let tmp = scratch("exp-spawn-fail");
        let dir1 = tmp.join("attempt-1");
        let mut panel = ExperimentPanel::default();
        panel.config.output_dir = tmp.display().to_string();
        panel.spawn_failure = Some("模拟线程创建失败".into());
        let launch1 = helper_launch(&dir1, 1, "progress", "progress", "done");
        let err = panel.start_launch(launch1, None).unwrap_err();
        assert!(err.contains("模拟线程创建失败"), "{err}");
        assert_eq!(panel.state, ExperimentState::Failed);
        assert!(!panel.state.is_active(), "线程创建失败必须可重试，不得卡在 Queued");
        assert_eq!(panel.detail, "实验启动失败：模拟线程创建失败");
        assert_eq!(panel.last_error.as_deref(), Some("模拟线程创建失败"));
        assert!(panel.runner.is_none());
        assert!(!dir1.join("plan.json").exists(), "线程未启动不得写计划或产物");
        // 重试：新 attempt 正常启动并完成。
        let dir2 = tmp.join("attempt-2");
        let launch2 = helper_launch(&dir2, 2, "progress", "progress", "done");
        panel.start_launch(launch2, None).unwrap();
        assert_eq!(
            wait_terminal(&mut panel, Duration::from_secs(10)),
            ExperimentState::Done
        );
        assert!(panel.last_error.is_none());
        assert!(dir2.join("plan.json").is_file());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn channel_disconnect_before_terminal_reports_failure_and_unblocks_retry() {
        let mut panel = ExperimentPanel::default();
        // 排队态无事件即断连。
        let (cmd_tx1, _keep1) = mpsc::channel();
        let (tx1, rx1) = mpsc::channel();
        drop(tx1);
        panel.attempt = 5;
        panel.state = ExperimentState::Queued;
        panel.runner = Some(RunnerHandle {
            cmd_tx: cmd_tx1,
            event_rx: rx1,
            join: None,
        });
        panel.poll();
        assert_eq!(panel.state, ExperimentState::Failed);
        assert!(!panel.state.is_active(), "断连失败必须可重试");
        assert!(panel.runner.is_none());
        assert!(
            panel
                .last_error
                .as_deref()
                .is_some_and(|err| err.contains("通道在终态前断开")),
            "{:?}",
            panel.last_error
        );
        assert!(panel.detail.contains("断开"));

        // 已收到 Running 后、终态前断连。
        let (cmd_tx2, _keep2) = mpsc::channel();
        let (tx2, rx2) = mpsc::channel();
        tx2.send(ExperimentEvent {
            attempt: 6,
            state: ExperimentState::Running,
            progress: ExperimentProgress::default(),
            detail: "运行中".into(),
        })
        .unwrap();
        drop(tx2);
        panel.attempt = 6;
        panel.state = ExperimentState::Queued;
        panel.last_error = None;
        panel.detail.clear();
        panel.runner = Some(RunnerHandle {
            cmd_tx: cmd_tx2,
            event_rx: rx2,
            join: None,
        });
        panel.poll();
        assert_eq!(panel.state, ExperimentState::Failed);
        assert!(panel.detail.contains("断开"), "{}", panel.detail);
        assert!(panel.runner.is_none());
        assert!(!panel.state.is_active());

        let tmp = scratch("exp-disconnect-retry");
        let dir = tmp.join("attempt-7");
        panel
            .start_launch(helper_launch(&dir, 7, "progress", "progress", "done"), None)
            .unwrap();
        assert_eq!(
            wait_terminal(&mut panel, Duration::from_secs(10)),
            ExperimentState::Done
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn scenario_mode_allows_empty_interactive_seeds_and_omits_them_from_plan() {
        let mut scenario = ExperimentConfig::default();
        scenario.scenario_id = "train-base-d7-i7".into();
        scenario.seeds.clear();
        assert!(
            scenario.validate().is_ok(),
            "场景自带种子：清空表单交互种子仍应可启动"
        );
        let plan = scenario.plan_json("exp").unwrap();
        assert!(plan.get("scenario").is_some());
        assert!(plan.get("seeds").is_none(), "计划不得混入表单交互种子：{plan}");
        assert!(plan.get("demands").is_none());
        let launch = build_launch(&scenario, 1).expect("场景模式空交互种子应能构建启动计划");
        let built: Value = serde_json::from_str(&launch.plan_json).unwrap();
        assert!(built.get("seeds").is_none(), "{built}");

        // 场景模式下表单里残留的非默认交互种子也不影响启动（计划同样不写该字段）。
        scenario.seeds = vec!["not-a-form-seed".into()];
        assert!(scenario.validate().is_ok());
        assert!(scenario.plan_json("exp").unwrap().get("seeds").is_none());

        // 普通需求模式仍拒绝空种子。
        let mut demands = ExperimentConfig::default();
        demands.seeds.clear();
        let err = demands.validate().unwrap_err();
        assert!(err.contains("至少选择一个交互种子"), "{err}");
    }

    #[test]
    fn scenario_mode_ignores_form_demand_seed_and_switching_back_rejects_it() {
        let mut scenario = ExperimentConfig::default();
        scenario.scenario_id = "train-base-d7-i7".into();
        scenario.seeds.clear();
        let baseline = scenario.plan_json("exp").unwrap();
        assert_eq!(baseline["scenario"]["id"], "train-base-d7-i7");
        assert!(baseline.get("demand_seed").is_none(), "{baseline}");

        scenario.demand_seed.clear();
        assert!(
            scenario.validate().is_ok(),
            "场景模式不得校验不进入计划的需求种子"
        );
        assert_eq!(scenario.plan_json("exp").unwrap(), baseline, "空表单需求种子不改变场景计划");

        scenario.demand_seed = "not-a-seed".into();
        assert!(scenario.validate().is_ok(), "场景模式应忽略非法残留需求种子");
        assert_eq!(scenario.plan_json("exp").unwrap(), baseline, "非法残留也不改变场景计划");
        let launch = build_launch(&scenario, 1).expect("非法表单需求种子不得阻断场景启动");
        let built: Value = serde_json::from_str(&launch.plan_json).unwrap();
        assert!(built.get("demand_seed").is_none(), "{built}");

        let mut demands = scenario.clone();
        demands.scenario_id.clear();
        demands.seeds = vec!["default".into()];
        demands.demand_seed.clear();
        let err = demands.validate().unwrap_err();
        assert!(err.contains("需求种子须为"), "{err}");
        demands.demand_seed = "not-a-seed".into();
        assert!(demands.validate().is_err(), "普通需求模式仍拒绝非法需求种子");

        demands.demand_seed = "default".into();
        demands.validate().unwrap();
        let default_plan = demands.plan_json("exp").unwrap();
        assert_eq!(default_plan["demand_seed"], "default");
        demands.demand_seed = "0".into();
        demands.validate().unwrap();
        let zero_plan = demands.plan_json("exp").unwrap();
        assert_eq!(zero_plan["demand_seed"], "0");
        assert_ne!(default_plan, zero_plan, "合法 0 与 default 必须保留区别");
    }

    #[test]
    fn attaching_network_demand_copy_preserves_selected_demand_multipliers() {
        let mut panel = ExperimentPanel::default();
        panel.config.demands = vec![75, 100];
        let path = repo_root().join("networks/multi_entry_exit_highway.xml");
        panel.attach_network_path(path.clone());
        assert_eq!(panel.config.net_path, path.display().to_string());
        assert_eq!(panel.config.demands, vec![75, 100]);
        let launch = build_launch(&panel.config, 1).unwrap();
        let plan: Value = serde_json::from_str(&launch.plan_json).unwrap();
        assert_eq!(plan["demands"], json!([75, 100]));
        assert_eq!(plan["net_path"], path.display().to_string());

        panel.config.switch_scenario("train-base-d7-i7".into());
        let before = panel.config.clone();
        panel.attach_network_path(PathBuf::from("maps/ignored.xml"));
        assert_eq!(panel.config, before, "场景模式不得接收当前地图路径");
    }

    #[test]
    fn client_and_demand_seeds_are_validated_and_planned() {
        let mut config = ExperimentConfig::default();
        assert_eq!(config.plan_json("e").unwrap()["client_seed"], 42);
        assert_eq!(config.plan_json("e").unwrap()["demand_seed"], "default");
        assert!(crate::scenario::valid_seed("default"));
        assert!(crate::scenario::valid_seed("0"));
        assert!(crate::scenario::valid_seed("7"));
        assert!(crate::scenario::valid_seed("18446744073709551615"));
        for bad in ["", "00", "07", "-1", " 1", "1 ", "１", "+1",
                    "18446744073709551616", "default ", "Default"] {
            assert!(!crate::scenario::valid_seed(bad), "should reject {bad:?}");
            config.demand_seed = bad.to_string();
            assert!(config.validate().is_err(), "validate should reject {bad:?}");
        }
        config.demand_seed = "0".into();
        config.python_seed = 77;
        config.validate().unwrap();
        config.python_seed = -1;
        assert!(config.validate().is_err());
        config.python_seed = u32::MAX as i64 + 1;
        assert!(config.validate().is_err());
        config.python_seed = 77;
        let plan = config.plan_json("e").unwrap();
        assert_eq!(plan["client_seed"], 77);
        assert_eq!(plan["demand_seed"], "0");
    }

    #[test]
    fn attempt_number_skips_existing_directories_after_restart() {
        let tmp = scratch("exp-attempts");
        assert_eq!(next_attempt_number(&tmp, 0), 1);
        fs::create_dir_all(tmp.join("attempt-1")).unwrap();
        assert_eq!(next_attempt_number(&tmp, 0), 2);
        fs::create_dir_all(tmp.join("attempt-3")).unwrap();
        fs::write(tmp.join("attempt-4"), "file").unwrap();
        fs::create_dir_all(tmp.join("not-an-attempt")).unwrap();
        fs::create_dir_all(tmp.join("attempt-x")).unwrap();
        assert_eq!(next_attempt_number(&tmp, 0), 5);
        assert_eq!(next_attempt_number(&tmp, 9), 10);
        let mut panel = ExperimentPanel::default();
        panel.config.output_dir = tmp.display().to_string();
        assert_eq!(panel.planned_attempt(), 5);
        panel.next_attempt = 20;
        assert_eq!(panel.planned_attempt(), 21);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn build_launch_separates_plan_log_data_and_replay_phase() {
        let config = ExperimentConfig {
            demands: vec![100],
            speeds: vec![108],
            seeds: vec!["7".into()],
            python_seed: 77,
            demand_seed: "17".into(),
            output_dir: "runs/实验 目录".into(),
            ..ExperimentConfig::default()
        };
        let launch = build_launch(&config, 3).unwrap();
        assert!(launch.attempt_dir.ends_with("attempt-3"));
        assert_eq!(launch.data_dir, launch.attempt_dir.join("data"));
        let out_at = launch.sweep_args.iter().position(|a| a == "--out").unwrap();
        assert_eq!(launch.sweep_args[out_at + 1], launch.data_dir.display().to_string());
        let plan_at = launch.sweep_args.iter().position(|a| a == "--plan").unwrap();
        assert_eq!(
            launch.sweep_args[plan_at + 1],
            launch.attempt_dir.join("plan.json").display().to_string()
        );
        assert_eq!(launch.replay_args.last().map(String::as_str), Some("--replay"));
        assert!(launch.replay_args.iter().any(|a| a == &launch.data_dir.display().to_string()));
        assert_eq!(launch.analyze_args.last(), Some(&launch.data_dir.display().to_string()));
        assert!(!launch.analyze_args.iter().any(|a| a == "--replay"));
        let plan: Value = serde_json::from_str(&launch.plan_json).unwrap();
        assert_eq!(plan["client_seed"], 77);
        assert_eq!(plan["demand_seed"], "17");
        assert_eq!(plan["seeds"], json!(["7"]));
    }

    #[test]
    fn sweep_gets_a_fresh_data_dir_and_full_three_phase_flow_reaches_done() {
        let tmp = scratch("exp-sweep-guard");
        let dir = tmp.join("attempt-1");
        let launch = helper_launch(&dir, 1, "sweep_guard", "progress", "done");
        let data_dir = launch.data_dir.clone();
        let mut panel = ExperimentPanel::default();
        panel.start_launch(launch, None).unwrap();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Done);
        assert!(dir.join("plan.json").is_file());
        assert!(data_dir.join("analysis.json").is_file());
        assert_eq!(panel.result_path(), Some(data_dir.join("dashboard.html")));
        assert_eq!(panel.progress.done, 1);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn replay_failure_never_reaches_done_or_runs_analyze() {
        let tmp = scratch("exp-replay-fail");
        let dir = tmp.join("attempt-1");
        let launch = helper_launch(&dir, 1, "sweep_guard", "fail", "done");
        let data_dir = launch.data_dir.clone();
        let mut panel = ExperimentPanel::default();
        panel.start_launch(launch, None).unwrap();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Failed);
        assert!(panel.detail.contains("replay 退出码 3"), "{}", panel.detail);
        assert!(panel.result_path().is_none());
        assert!(!data_dir.join("analysis.json").exists());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn incomplete_analysis_is_not_done() {
        let tmp = scratch("exp-incomplete");
        let dir = tmp.join("attempt-1");
        let launch = helper_launch(&dir, 1, "sweep_guard", "progress", "incomplete");
        let mut panel = ExperimentPanel::default();
        panel.start_launch(launch, None).unwrap();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Failed);
        assert!(panel.detail.contains("complete"), "{}", panel.detail);
        assert!(panel.result_path().is_none());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cancel_during_replay_is_cancelled_without_analysis() {
        let tmp = scratch("exp-cancel-replay");
        let dir = tmp.join("attempt-1");
        let launch = helper_launch(&dir, 1, "sweep_guard", "sleep", "done");
        let data_dir = launch.data_dir.clone();
        let mut panel = ExperimentPanel::default();
        panel.start_launch(launch, None).unwrap();
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(5) {
            panel.poll();
            if panel.state == ExperimentState::Replaying {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(panel.state, ExperimentState::Replaying);
        panel.cancel();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Cancelled);
        assert!(!data_dir.join("analysis.json").exists());
        assert!(panel.result_path().is_none());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cancel_during_analyze_is_cancelled_without_result() {
        let tmp = scratch("exp-cancel-analyze");
        let dir = tmp.join("attempt-1");
        let launch = helper_launch(&dir, 1, "sweep_guard", "progress", "sleep");
        let data_dir = launch.data_dir.clone();
        let mut panel = ExperimentPanel::default();
        panel.start_launch(launch, None).unwrap();
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(5) {
            panel.poll();
            if panel.state == ExperimentState::Validating {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(panel.state, ExperimentState::Validating);
        panel.cancel();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Cancelled);
        assert!(!data_dir.join("analysis.json").exists());
        assert!(panel.result_path().is_none());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn existing_attempt_directory_is_never_overwritten() {
        let tmp = scratch("exp-existing");
        let dir = tmp.join("attempt-1");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("plan.json"), "original").unwrap();
        let launch = helper_launch(&dir, 1, "sweep_guard", "progress", "done");
        let mut panel = ExperimentPanel::default();
        panel.start_launch(launch, None).unwrap();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Failed);
        assert!(panel.detail.contains("拒绝覆盖"), "{}", panel.detail);
        assert_eq!(fs::read_to_string(dir.join("plan.json")).unwrap(), "original");
        assert!(!dir.join("data").exists());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cancel_marks_terminal_state_so_history_matches_live_state() {
        let tmp = scratch("exp-cancel-marker");
        let dir = tmp.join("attempt-1");
        let launch = helper_launch(&dir, 1, "sleep", "progress", "done");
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
        assert_eq!(
            wait_terminal(&mut panel, Duration::from_secs(10)),
            ExperimentState::Cancelled
        );
        assert!(
            dir.join("cancelled.marker").is_file(),
            "取消必须落终态标记，历史重扫才能与 live 状态一致"
        );
        // 历史重扫（worktree 外的只读路径）看到的是 Cancelled，而不是 progress.jsonl
        // 最后一条 running 推断出的「运行中」。
        let history = scan_attempts(&tmp);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].state, ExperimentState::Cancelled, "{history:?}");
        assert_eq!(history[0].detail, "已取消（保留现场；可继续或重试）");

        // 取消与暂停标记共存（两按钮 40 ms 同时可点窗口）⇒ 历史必须以取消为准。
        fs::write(dir.join("paused.marker"), "用户暂停
").unwrap();
        let history = scan_attempts(&tmp);
        assert_eq!(history[0].state, ExperimentState::Cancelled, "取消优先于暂停");
        let _ = fs::remove_file(dir.join("paused.marker"));

        // 续跑开始清除取消标记：完成后历史不得再显示 Cancelled。
        fs::create_dir_all(dir.join("data")).unwrap();
        fs::write(dir.join("data").join("manifest.json"), "{}").unwrap();
        let mut resumed = helper_launch(&dir, 1, "progress", "progress", "done");
        resumed.resume = true;
        let mut resume_panel = ExperimentPanel::default();
        resume_panel.state = ExperimentState::Cancelled;
        resume_panel.start_launch(resumed, None).unwrap();
        assert!(
            !dir.join("cancelled.marker").exists(),
            "续跑开始应清除取消标记"
        );
        assert_eq!(
            wait_terminal(&mut resume_panel, Duration::from_secs(10)),
            ExperimentState::Done
        );
        let history = scan_attempts(&tmp);
        assert_eq!(history[0].state, ExperimentState::Done, "{history:?}");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn pause_keeps_attempt_history_and_can_resume_same_attempt() {
        let tmp = scratch("exp-pause");
        let dir = tmp.join("attempt-1");
        let launch = helper_launch(&dir, 1, "sleep", "progress", "done");
        let data_dir = launch.data_dir.clone();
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
        panel.pause();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Paused);
        assert!(dir.join("plan.json").is_file());
        assert!(dir.join("paused.marker").is_file());
        let history = scan_attempts(&tmp);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].state, ExperimentState::Paused, "{history:?}");
        fs::create_dir_all(dir.join("data")).unwrap();
        fs::write(dir.join("data").join("manifest.json"), "{}").unwrap();

        fs::write(dir.join("paused.marker"), "leftover").unwrap();
        let mut resumed = helper_launch(&dir, 1, "progress", "progress", "done");
        resumed.resume = true;
        let mut resume_panel = ExperimentPanel::default();
        resume_panel.state = ExperimentState::Paused;
        resume_panel.start_launch(resumed, None).unwrap();
        assert!(!dir.join("paused.marker").exists(), "续跑开始应清除暂停标记");
        assert_eq!(wait_terminal(&mut resume_panel, Duration::from_secs(10)), ExperimentState::Done);
        assert_eq!(resume_panel.attempt, 1);
        assert!(resume_panel.result_path().is_some());
        assert!(data_dir.join("analysis.json").is_file());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn resume_launch_uses_existing_plan_and_resume_flags() {
        let tmp = scratch("exp-resume-plan");
        let dir = tmp.join("attempt-1");
        fs::create_dir_all(dir.join("data")).unwrap();
        let mut config = ExperimentConfig::default();
        config.output_dir = tmp.display().to_string();
        let plan = config.plan_json("gui-attempt-1").unwrap().to_string();
        fs::write(dir.join("plan.json"), &plan).unwrap();
        fs::write(dir.join("data").join("manifest.json"), "{}").unwrap();
        let launch = build_resume_launch(&config, 1).expect("同配置可续跑");
        assert!(launch.resume);
        assert_eq!(launch.attempt, 1);
        assert_eq!(launch.attempt_dir, dir);
        assert_eq!(launch.plan_json, plan);
        assert_eq!(launch.sweep_args.last().map(String::as_str), Some("--resume"));
        assert_eq!(launch.replay_args.last().map(String::as_str), Some("--resume"));
        assert_eq!(launch.analyze_args.last().map(String::as_str), Some("--resume"));
        config.demand_seed = "17".into();
        let error = build_resume_launch(&config, 1).unwrap_err();
        assert!(error.contains("不一致"), "{error}");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn plan_matches_normalizes_tolerant_scenario_row_shapes() {
        let expected = json!({
            "scenario": {
                "id": "s",
                "split": "train",
                "mainline_pct": [100, 100, 100],
                "ramp_pct": [100, 100, 100],
                "demand_seed": "default",
                "interaction_seed": "default"
            },
            "speeds": [108]
        });
        let mut existing = expected.clone();
        existing["scenario"] = json!({
            "id": "s",
            "split": "train",
            "mainline_pct": 100,
            "ramp_pct": 100
        });
        assert!(
            plan_matches(&existing, &expected),
            "标量百分比/缺省种子应规范化为同语义"
        );
        existing["scenario"]["ramp_pct"] = json!([125, 125, 125]);
        assert!(!plan_matches(&existing, &expected), "语义不同的场景仍必须拒绝");
        existing["scenario"] = json!({"id": "s", "split": "train", "mainline_pct": 100});
        assert!(!plan_matches(&existing, &expected), "缺 ramp_pct 不能规范化");
    }

    #[test]
    fn resume_accepts_old_plan_with_tolerant_scenario_shape() {
        let tmp = scratch("exp-resume-tolerant-scenario");
        let dir = tmp.join("attempt-1");
        fs::create_dir_all(dir.join("data")).unwrap();
        let mut config = ExperimentConfig::default();
        config.output_dir = tmp.display().to_string();
        config.scenario_id = "train-base-d7-i7".into();
        config.seeds.clear();
        let mut plan = config.plan_json("gui-attempt-1").unwrap();
        // 旧 GUI 可能把标量百分比原样嵌入 plan；规范化后与 canonical 行同语义。
        plan["scenario"]["mainline_pct"] = json!(100);
        fs::write(dir.join("plan.json"), serde_json::to_string_pretty(&plan).unwrap()).unwrap();
        fs::write(dir.join("data").join("manifest.json"), "{}").unwrap();
        let launch = build_resume_launch(&config, 1).expect("宽容场景形状应视为同配置");
        assert!(launch.resume);
        plan["scenario"]["mainline_pct"] = json!([125, 125, 125]);
        fs::write(dir.join("plan.json"), serde_json::to_string_pretty(&plan).unwrap()).unwrap();
        assert!(build_resume_launch(&config, 1).unwrap_err().contains("不一致"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn scan_attempts_reports_running_queued_and_replay_phases() {
        let tmp = scratch("exp-history-live");
        let write_file = |path: PathBuf, text: &str| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        // attempt-1：sweep 运行中（run running + t1 running，task.json 初始 validation.ok=false）。
        let running = tmp.join("attempt-1");
        write_file(running.join("plan.json"), "{}");
        write_file(running.join("data").join("manifest.json"), "{\"expected\":2}");
        write_file(
            running.join("data").join("progress.jsonl"),
            concat!(
                "{\"event\":\"run\",\"status\":\"running\",\"total\":2,\"present\":0,\"missing\":2}\n",
                "{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"queued\"}\n",
                "{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"running\"}\n"
            ),
        );
        write_file(
            running.join("data").join("t1").join("task.json"),
            "{\"status\":\"running\",\"validation\":{\"ok\":false,\"errors\":[]}}",
        );
        // attempt-2：排队中（仅有任务 queued，没有 run 状态）。
        let queued = tmp.join("attempt-2");
        write_file(queued.join("plan.json"), "{}");
        write_file(
            queued.join("data").join("progress.jsonl"),
            "{\"event\":\"task\",\"task_id\":\"t2\",\"status\":\"queued\"}\n",
        );
        write_file(
            queued.join("data").join("t2").join("task.json"),
            "{\"status\":\"queued\",\"validation\":{\"ok\":false,\"errors\":[]}}",
        );
        // attempt-3：已暂停，即使运行期进度仍停在 running 也显示已暂停且无失败原因。
        let paused = tmp.join("attempt-3");
        write_file(paused.join("plan.json"), "{}");
        write_file(paused.join("paused.marker"), "用户暂停\n");
        write_file(
            paused.join("data").join("progress.jsonl"),
            "{\"event\":\"run\",\"status\":\"running\",\"total\":2,\"present\":0,\"missing\":2}\n{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"running\"}\n",
        );
        write_file(
            paused.join("data").join("t1").join("task.json"),
            "{\"status\":\"running\",\"validation\":{\"ok\":false,\"errors\":[]}}",
        );
        // attempt-4/5：sweep 完成、分析未出（回放 / 逐窗校验阶段，不应判失败）。
        let replay = tmp.join("attempt-4");
        write_file(replay.join("plan.json"), "{}");
        write_file(replay.join("data").join("manifest.json"), "{\"expected\":1}");
        write_file(
            replay.join("data").join("progress.jsonl"),
            "{\"event\":\"run\",\"status\":\"running\",\"total\":1}\n{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"done\"}\n{\"event\":\"run\",\"status\":\"completed\",\"total\":1,\"present\":1,\"missing\":0}\n",
        );
        let validating = tmp.join("attempt-5");
        write_file(validating.join("plan.json"), "{}");
        write_file(validating.join("data").join("manifest.json"), "{\"expected\":1}");
        write_file(validating.join("data").join("replay").join("t1.jsonl"), "{}\n");
        write_file(
            validating.join("data").join("progress.jsonl"),
            "{\"event\":\"run\",\"status\":\"completed\",\"total\":1,\"present\":1,\"missing\":0}\n{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"done\"}\n",
        );
        // attempt-6：真实失败（含 validation 错误）仍保留原因。
        let failed = tmp.join("attempt-6");
        write_file(failed.join("plan.json"), "{}");
        write_file(failed.join("data").join("manifest.json"), "{\"expected\":1}");
        write_file(
            failed.join("data").join("progress.jsonl"),
            "{\"event\":\"run\",\"status\":\"failed\",\"total\":1,\"present\":0,\"missing\":1,\"detail\":\"t1: 校验失败\"}\n{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"failed\"}\n",
        );
        write_file(
            failed.join("data").join("t1").join("task.json"),
            "{\"status\":\"failed\",\"validation\":{\"ok\":false,\"errors\":[\"校验失败\"]}}",
        );

        let summaries = scan_attempts(&tmp);
        assert_eq!(summaries.len(), 6);
        assert_eq!(summaries[0].state, ExperimentState::Running, "{:?}", summaries[0]);
        assert!(summaries[0].failure.is_none(), "{:?}", summaries[0]);
        assert_eq!(summaries[0].progress.total, 2);
        assert_eq!(summaries[0].progress.done, 0);
        assert_eq!(summaries[1].state, ExperimentState::Queued, "{:?}", summaries[1]);
        assert!(summaries[1].failure.is_none(), "{:?}", summaries[1]);
        assert_eq!(summaries[2].state, ExperimentState::Paused, "{:?}", summaries[2]);
        assert!(summaries[2].failure.is_none(), "{:?}", summaries[2]);
        assert_eq!(summaries[3].state, ExperimentState::Replaying, "{:?}", summaries[3]);
        assert!(summaries[3].failure.is_none(), "{:?}", summaries[3]);
        assert_eq!(summaries[4].state, ExperimentState::Validating, "{:?}", summaries[4]);
        assert!(summaries[4].failure.is_none(), "{:?}", summaries[4]);
        assert_eq!(summaries[5].state, ExperimentState::Failed, "{:?}", summaries[5]);
        assert!(
            summaries[5].failure.as_deref().unwrap_or("").contains("校验失败"),
            "{:?}",
            summaries[5]
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    /// 无窗渲染实验面板若干帧并返回可见文本（首帧只做尺寸协商）。
    fn render_panel_text(panel: &mut ExperimentPanel) -> String {
        let ctx = eframe::egui::Context::default();
        let raw = eframe::egui::RawInput {
            screen_rect: Some(eframe::egui::Rect::from_min_size(
                eframe::egui::Pos2::ZERO,
                eframe::egui::vec2(1280.0, 830.0),
            )),
            ..Default::default()
        };
        let mut output = crate::run_ui_headless(&ctx, raw.clone(), |ui| {
            panel.window_ui(ui.ctx());
        });
        for _ in 0..2 {
            output = crate::run_ui_headless(&ctx, raw.clone(), |ui| {
                panel.window_ui(ui.ctx());
            });
        }
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }

    #[test]
    fn panel_renders_headlessly_with_running_history_row() {
        let tmp = scratch("exp-live-render");
        let attempt = tmp.join("attempt-1");
        fs::create_dir_all(attempt.join("data").join("t1")).unwrap();
        fs::write(attempt.join("plan.json"), "{}").unwrap();
        fs::write(
            attempt.join("data").join("progress.jsonl"),
            "{\"event\":\"run\",\"status\":\"running\",\"total\":2,\"present\":0,\"missing\":2}\n{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"running\"}\n",
        )
        .unwrap();
        fs::write(
            attempt.join("data").join("t1").join("task.json"),
            "{\"status\":\"running\",\"validation\":{\"ok\":false,\"errors\":[]}}",
        )
        .unwrap();
        let mut panel = ExperimentPanel::default();
        panel.config.output_dir = tmp.display().to_string();
        panel.visible = true;
        panel.refresh_history();
        assert_eq!(panel.history.len(), 1);
        assert_eq!(panel.history[0].state, ExperimentState::Running);
        let rendered = render_panel_text(&mut panel);
        assert!(
            rendered.contains("attempt 1 · 运行"),
            "运行期历史行应显示运行：{rendered}"
        );
        assert_eq!(panel.history[0].state, ExperimentState::Running);
        assert!(panel.history[0].failure.is_none());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn scenario_mode_disables_ignored_controls_and_switch_clears_current_map() {
        let mut config = ExperimentConfig::default();
        assert!(!config.scenario_mode());
        assert_eq!(
            config.mode_controls(),
            ModeControls { demands: true, seeds: true, demand_seed: true, current_map: true }
        );
        config.net_path = "maps/custom.xml".into();
        assert!(config.plan_json("exp").unwrap().get("net_path").is_some());

        config.switch_scenario("train-base-d7-i7".into());
        assert!(config.scenario_mode());
        assert_eq!(
            config.mode_controls(),
            ModeControls { demands: false, seeds: false, demand_seed: false, current_map: false }
        );
        assert!(config.net_path.is_empty(), "进入场景模式应清空当前地图");
        config.validate_in(Path::new(".")).expect("场景配置有效");
        let plan = config.plan_json("exp").unwrap();
        assert!(plan.get("scenario").is_some());
        assert!(plan.get("net_path").is_none() && plan.get("demand_seed").is_none());

        // 场景模式下若仍有残留当前地图，既有校验继续兜底拒绝。
        config.net_path = "maps/custom.xml".into();
        let err = config.validate_in(Path::new(".")).unwrap_err();
        assert!(err.contains("不能同时设置"), "{err}");
        config.net_path.clear();

        config.switch_scenario(String::new());
        assert!(!config.scenario_mode());
        assert_eq!(
            config.mode_controls(),
            ModeControls { demands: true, seeds: true, demand_seed: true, current_map: true }
        );
        config.validate_in(Path::new(".")).expect("切回 demands 模式后配置有效");
        assert!(config.plan_json("exp").unwrap().get("demands").is_some());
    }

    #[test]
    fn panel_renders_scenario_mode_notice_and_restores_controls() {
        let mut panel = ExperimentPanel::default();
        panel.visible = true;
        panel.config.net_path = "maps/custom.xml".into();
        panel.config.switch_scenario("train-base-d7-i7".into());
        assert!(panel.config.net_path.is_empty());
        let scenario_text = render_panel_text(&mut panel);
        assert!(
            scenario_text.contains("场景模式：需求倍率、交互种子与当前地图已禁用"),
            "场景模式应显示禁用说明：{scenario_text}"
        );
        assert!(scenario_text.contains("需求倍率") && scenario_text.contains("当前地图"));

        panel.config.switch_scenario(String::new());
        assert_eq!(
            panel.config.mode_controls(),
            ModeControls { demands: true, seeds: true, demand_seed: true, current_map: true }
        );
        let demands_text = render_panel_text(&mut panel);
        assert!(demands_text.contains("多场景模式与当前地图不能同时设置"));
        assert!(demands_text.contains("打开任意路网需求编辑"));
        assert!(!demands_text.contains("场景模式：需求倍率、交互种子与当前地图已禁用"));
    }

    #[test]
    fn scan_attempts_reports_history_states_and_failure_reasons() {
        let tmp = scratch("exp-history");
        let failed = tmp.join("attempt-1");
        fs::create_dir_all(failed.join("data").join("t1")).unwrap();
        fs::write(failed.join("plan.json"), "{}").unwrap();
        fs::write(failed.join("data").join("manifest.json"), "{\"expected\":2}").unwrap();
        fs::write(
            failed.join("data").join("progress.jsonl"),
            "{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"failed\",\"detail\":\"boom\"}\n",
        )
        .unwrap();
        fs::write(
            failed.join("data").join("t1").join("task.json"),
            "{\"status\":\"failed\",\"error\":\"训练异常\",\"validation\":{\"ok\":false,\"errors\":[\"校验失败\"]}}",
        )
        .unwrap();
        let done = tmp.join("attempt-2");
        fs::create_dir_all(done.join("data")).unwrap();
        fs::write(done.join("plan.json"), "{}").unwrap();
        fs::write(done.join("data").join("analysis.json"), "{\"complete\":true}").unwrap();
        fs::write(done.join("data").join("dashboard.html"), "ok").unwrap();
        fs::write(
            done.join("data").join("progress.jsonl"),
            "{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"done\"}\n",
        )
        .unwrap();
        let paused = tmp.join("attempt-3");
        fs::create_dir_all(paused.join("data")).unwrap();
        fs::write(paused.join("plan.json"), "{}").unwrap();
        fs::write(paused.join("paused.marker"), "用户暂停").unwrap();
        let summaries = scan_attempts(&tmp);
        assert_eq!(summaries.len(), 3);
        assert_eq!(summaries[0].state, ExperimentState::Failed);
        assert_eq!(summaries[0].progress.failed, 1);
        let failure = summaries[0].failure.clone().unwrap_or_default();
        assert!(failure.contains("训练异常"), "{failure}");
        assert_eq!(summaries[1].state, ExperimentState::Done);
        assert!(summaries[1].failure.is_none());
        assert_eq!(summaries[2].state, ExperimentState::Paused);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn continuous_acceptance_edit_config_run_compare_replay_export() {
        use crate::compare::{load_experiment, verification_checks, ComparePanel};
        use crate::replay::{load_replay_pair, load_replay_run, ReplayPanel};
        use crate::scenario::{
            catalog_to_json, load_catalog_file, load_network_demand, parse_catalog,
            save_catalog_file, ScenarioPanel,
        };
        use liikesim_rs::network_edit::NetworkEditModel;

        let tmp = scratch("exp-acceptance");
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();

        // 1. 同一份可写副本：编辑 -> 保存重开 -> 改值保留；原 canonical 文件不动。
        let editable = tmp.join("editable_highM.xml");
        let canonical = root.join("networks/highM.xml");
        let canonical_bytes = fs::read(&canonical).unwrap();
        fs::copy(&canonical, &editable).unwrap();
        let mut model = NetworkEditModel::from_file(&editable).expect("打开可写网络副本");
        let mut first = model.car_inputs()[0].clone();
        first.volume = 440.0;
        model.update_car_input(0, first).expect("编辑首条需求");
        model.save_and_validate(&editable).expect("校验并写回副本");
        let reopened_model = NetworkEditModel::from_file(&editable).expect("重开副本");
        assert_eq!(reopened_model.car_inputs()[0].volume, 440.0);
        assert_ne!(fs::read(&editable).unwrap(), canonical_bytes);
        assert_eq!(fs::read(&canonical).unwrap(), canonical_bytes, "原始 canonical 不得改写");
        let demand = load_network_demand(&editable).expect("按实际 carInput 读取合成需求");
        assert_eq!(demand.inputs.len(), 6);
        assert_eq!(demand.inputs[0].volume, 440.0);

        // 2. 场景目录与种子：可写副本保存重开，配置计划引用同场景。
        let catalog = parse_catalog(crate::scenario::EMBEDDED_CATALOG).expect("解析内嵌目录");
        let base_scenario = catalog.scenarios[0].clone();
        let mut edited_catalog = catalog;
        edited_catalog.scenarios[0].mainline_pct = [110, 100, 90];
        edited_catalog.scenarios[0].demand_seed = "17".to_string();
        edited_catalog.scenarios[0].interaction_seed = "23".to_string();
        let catalog_path = tmp.join("catalog.json");
        save_catalog_file(&catalog_path, &edited_catalog).expect("保存场景副本");
        assert_eq!(fs::read_to_string(&catalog_path).unwrap(), catalog_to_json(&edited_catalog));
        let mut scenario_panel = ScenarioPanel::default();
        assert!(scenario_panel.load_path(&catalog_path));
        assert!(scenario_panel.save_and_reopen());
        let reloaded_catalog = load_catalog_file(&catalog_path).expect("重开场景副本");
        assert_eq!(reloaded_catalog, edited_catalog);
        let scenario_id = base_scenario.id.clone();

        // 3. 实验配置：场景/种子与当前地图两个模式，各自计划来源一致。
        let mut config = ExperimentConfig::default();
        config.scenario_id = scenario_id.clone();
        config.output_dir = tmp.join("outputs").display().to_string();
        config.validate_in(&tmp).expect("场景配置有效");
        let plan = config.plan_json("gui-attempt-2").unwrap();
        assert_eq!(plan["scenario"]["id"], scenario_id.as_str());
        assert_eq!(plan["scenario"]["demand_seed"], base_scenario.demand_seed.as_str());
        assert_eq!(plan["scenario"]["interaction_seed"], base_scenario.interaction_seed.as_str());
        let mut demands_config = ExperimentConfig::default();
        demands_config.scenario_id = String::new();
        demands_config.demands = vec![100];
        demands_config.seeds = vec!["17".to_string()];
        demands_config.demand_seed = "23".to_string();
        demands_config.net_path = editable.display().to_string();
        demands_config.output_dir = tmp.join("outputs").display().to_string();
        demands_config.validate_in(&tmp).expect("当前地图 100% 有效");
        let map_plan = demands_config.plan_json_in("gui-attempt-3", &tmp).unwrap();
        assert!(map_plan["net_path"].as_str().unwrap().ends_with("editable_highM.xml"));
        assert_eq!(map_plan["seeds"][0], "17");
        assert_eq!(map_plan["demand_seed"], "23");

        // 4. 批量任务：失败历史保留 -> 新 attempt 暂停 -> 续跑完成；已完成任务不重复。
        let outputs = tmp.join("outputs");
        fs::create_dir_all(outputs.join("attempt-1/data/t1")).unwrap();
        fs::write(outputs.join("attempt-1/plan.json"), "{}").unwrap();
        fs::write(
            outputs.join("attempt-1/data/progress.jsonl"),
            "{\"event\":\"task\",\"task_id\":\"t1\",\"status\":\"failed\",\"detail\":\"boom\"}\n",
        )
        .unwrap();
        fs::write(
            outputs.join("attempt-1/data/t1/task.json"),
            "{\"status\":\"failed\",\"error\":\"历史失败\",\"validation\":{\"ok\":false,\"errors\":[\"校验失败\"]}}",
        )
        .unwrap();
        let attempt_dir = outputs.join("attempt-2");
        let mut launch = helper_launch(&attempt_dir, 2, "sleep", "progress", "done");
        launch.plan_json = plan.to_string();
        let data_dir = launch.data_dir.clone();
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
        panel.pause();
        assert_eq!(wait_terminal(&mut panel, Duration::from_secs(10)), ExperimentState::Paused);
        assert!(attempt_dir.join("plan.json").is_file());
        assert!(attempt_dir.join("paused.marker").is_file());
        fs::create_dir_all(&data_dir).unwrap();
        fs::write(data_dir.join("manifest.json"), "{}").unwrap();
        let resume_launch = build_resume_launch(&config, 2).expect("计划一致允许续跑");
        assert!(resume_launch.resume);
        assert_eq!(resume_launch.plan_json, plan.to_string());
        let mut drift = config.clone();
        drift.scenario_id = String::new();
        drift.demands = vec![100];
        drift.net_path = editable.display().to_string();
        assert!(build_resume_launch(&drift, 2).unwrap_err().contains("不一致"));
        let mut resume_panel = ExperimentPanel::default();
        resume_panel.state = ExperimentState::Paused;
        let mut resume_helper = helper_launch(&attempt_dir, 2, "progress", "progress", "done");
        resume_helper.resume = true;
        resume_helper.plan_json = plan.to_string();
        resume_panel.start_launch(resume_helper, None).unwrap();
        assert_eq!(wait_terminal(&mut resume_panel, Duration::from_secs(10)), ExperimentState::Done);
        assert_eq!(resume_panel.attempt, 2);
        assert_eq!(resume_panel.progress.done, 1, "已完成任务不重复计数");
        assert!(resume_panel.result_path().is_some());
        let history = scan_attempts(&outputs);
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].state, ExperimentState::Failed);
        assert!(history[0].failure.as_deref().unwrap_or("").contains("历史失败"));
        assert_eq!(history[1].state, ExperimentState::Done);

        // 5. 比较导出：来源反查、错配拒绝、切换实验不误写旧目录。
        let write_exp = |dir: &Path, value_b: f64, complete: bool| {
            fs::create_dir_all(dir).unwrap();
            let manifest = serde_json::json!({
                "schema_version": 1, "experiment_id": dir.file_name().unwrap().to_string_lossy(),
                "expected": 2, "hashes": {"exe": "abc"}, "plan": {"demands": [100], "speeds": [108, 60]}
            });
            let analysis = serde_json::json!({
                "schema_version": 1, "expected": 2, "present": 2, "missing": [], "invalid": [],
                "complete": complete, "windows_matched": 228
            });
            fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
            fs::write(dir.join("analysis.json"), analysis.to_string()).unwrap();
            let csv = format!(
                "scenario_id,demand_pct,seed,repeat,speed_kmh,exits\ns1,100,default,1,108,100\ns1,100,default,1,60,{value_b}\ns2,100,default,1,108,90\ns2,100,default,1,60,{}\n",
                value_b - 10.0
            );
            fs::write(dir.join("cases.csv"), csv).unwrap();
        };
        let exp_a = tmp.join("compare-a");
        let exp_b = tmp.join("compare-b");
        write_exp(&exp_a, 85.0, true);
        write_exp(&exp_b, 80.0, true);
        let mut compare_panel = ComparePanel::default();
        assert!(compare_panel.load_path(&exp_a));
        assert!(compare_panel.export_dir.contains("compare-a"));
        assert!(compare_panel.export());
        let report_a = fs::read_to_string(exp_a.join("comparison-report/comparison.md")).unwrap();
        assert!(report_a.contains("highM 实验 cases.csv") && report_a.contains("compare-a"));
        assert!(report_a.contains("95%"));
        let mut compare_b = ComparePanel::default();
        assert!(compare_b.load_path(&exp_b));
        assert_eq!(
            compare_b.export_dir,
            exp_b.join("comparison-report").display().to_string(),
            "切换实验后默认导出目录跟随新实验"
        );
        assert!(compare_b.export());
        assert!(exp_b.join("comparison-report/comparison.md").is_file());
        assert!(!exp_a.join("comparison-report").exists() || !exp_a.join("comparison-report").join("compare-b.md").exists());
        let exp_bad = tmp.join("compare-bad");
        write_exp(&exp_bad, 85.0, false);
        let bad_data = load_experiment(&exp_bad).unwrap();
        assert!(verification_checks(&bad_data).iter().any(|check| !check.passed));
        let dup_csv = fs::read_to_string(exp_bad.join("cases.csv")).unwrap();
        fs::write(exp_bad.join("cases.csv"), format!("{dup_csv}s1,100,default,1,60,84\n")).unwrap();
        let dup_data = load_experiment(&exp_bad).unwrap();
        assert!(verification_checks(&dup_data)
            .iter()
            .any(|check| check.name == "配对键唯一" && !check.passed));
        assert!(crate::compare::compute_comparisons(&dup_data, "exits", "108").is_empty());

        // 6. 回放：有轨迹双实验同步/缺帧；仅逐窗汇总路径明确可用分析范围。
        let net_xml = "<root><routes><route roadNo=\"1\" laneNum=\"1\" length=\"100\" width=\"3.5\" geom=\"[0,0;100,0]\"/></routes><lanes><lane roadsegId=\"1\" laneNo=\"1\" speed=\"30\" width=\"3.5\"/></lanes><nodes><node num=\"1\" x=\"0\" y=\"0\"/><node num=\"2\" x=\"100\" y=\"0\"/></nodes></root>";
        let make_run = |dir: &Path, ticks: &[i64]| {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("net.xml"), net_xml).unwrap();
            let record = serde_json::json!({
                "run_id": dir.file_name().unwrap().to_string_lossy(),
                "engine": "rust", "network_id": "fixture", "demand_id": "d_low",
                "arm_id": "fixed-108", "seed": "default", "limit_kmh": 108.0,
                "status": "valid", "repeat": "r1",
                "timing": {"tick_s": 0.1, "observation_start_tick": 2, "observation_end_tick": 4}
            });
            fs::write(dir.join("record.json"), record.to_string()).unwrap();
            let mut samples = String::new();
            for tick in ticks {
                let line = serde_json::json!({
                    "tick": tick, "t": *tick as f64 * 0.1,
                    "vehicles": {"v1": {"edge": 1, "lane": 1, "speed": 10.0, "position": 20.0, "is_transfer": false}}
                });
                samples.push_str(&line.to_string());
                samples.push('\n');
            }
            fs::write(dir.join("samples.jsonl"), samples).unwrap();
        };
        let replay_a = tmp.join("replay-a");
        let replay_b = tmp.join("replay-b");
        make_run(&replay_a, &[2, 3, 4]);
        make_run(&replay_b, &[2, 4]);
        let pair = load_replay_pair(&replay_a, &replay_b).expect("有轨迹归档可同步回放");
        assert!(pair.trajectory_ready());
        assert_eq!(pair.missing_ticks(crate::replay::Side::B, 2, 4), vec![3]);
        let mut replay_panel = ReplayPanel::default();
        assert!(replay_panel.load_paths(&replay_a, &replay_b));
        replay_panel.visible = true;
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0))),
            ..Default::default()
        };
        let _ = crate::run_ui_headless(&ctx, raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| replay_panel.window_ui(ui.ctx()));
        });
        let summary_only = tmp.join("replay-summary");
        fs::create_dir_all(summary_only.join("data")).unwrap();
        fs::write(summary_only.join("data/cases.csv"), "scenario_id\n").unwrap();
        fs::write(summary_only.join("data/analysis.json"), "{}").unwrap();
        let error = load_replay_run(&summary_only).unwrap_err();
        assert!(error.contains("逐窗") && error.contains("可用分析范围") && error.contains("不支持逐车回放"));
        let _ = fs::remove_dir_all(&tmp);
    }

    /// 仓库根：GUI crate 的上一级。
    fn repo() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf()
    }

    #[test]
    fn plan_emits_network_key_when_profile_is_set() {
        let root = repo();
        let mut config = ExperimentConfig::default();
        config.network_profile = "benchmarks/vsl/networks/multi_entry_exit.json".into();
        config.validate_in(&root).expect("profile 存在，应通过校验");
        let plan = config.plan_json_in("t-profile", &root).expect("计划可生成");
        assert!(plan.get("net_path").is_none(), "profile 模式不应写 net_path");
        let network = plan["network"].as_str().expect("计划应带 network 键");
        assert!(
            std::path::Path::new(network).is_absolute(),
            "network 应写绝对路径：{network}"
        );
        assert!(network.ends_with("multi_entry_exit.json"), "{network}");
    }

    #[test]
    fn profile_and_current_map_are_mutually_exclusive() {
        let root = repo();
        let mut config = ExperimentConfig::default();
        config.network_profile = "benchmarks/vsl/networks/multi_entry_exit.json".into();
        config.net_path = "networks/highM.xml".into();
        let err = config.validate_in(&root).err().expect("两者同设应被拒绝");
        assert!(err.contains("不能同时设置"), "{err}");
    }

    #[test]
    fn entering_scenario_mode_clears_profile() {
        let mut config = ExperimentConfig::default();
        config.network_profile = "benchmarks/vsl/networks/multi_entry_exit.json".into();
        config.switch_scenario("highM-7".into());
        assert!(
            config.network_profile.is_empty(),
            "进入场景模式应清空 profile，避免互斥把禁用控件锁死"
        );
    }
