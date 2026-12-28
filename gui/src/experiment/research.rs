use super::*;

pub(super) struct Panel {
    selected: bool,
    version: &'static str,
    directory: String,
    port: u16,
    job: Option<JoinHandle<Result<String, String>>>,
    message: String,
}

/// Research kit (no `.git`) opens the ramp_merging panel first; a dev workspace keeps highM.
fn default_ramp_panel(root: &Path) -> bool {
    !root.join(".git").exists() || !root.join("benchmarks/vsl/sweep.py").is_file()
}

impl Default for Panel {
    fn default() -> Self {
        let root = repo_root();
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("LiikeSim/experiments");
        Self {
            selected: default_ramp_panel(&root),
            version: "v4",
            directory: base
                .join(format!("attempt-{}", next_attempt_number(&base, 0)))
                .display()
                .to_string(),
            port: 7200,
            job: None,
            message: String::new(),
        }
    }
}

fn describe(doc: &Value) -> Result<String, String> {
    let metrics = &doc["result"]["metrics"];
    let count = metrics["vehicle_exit_count"]["value"].as_u64();
    let seconds = metrics["mean_network_edge_travel_time_s"]["value"].as_f64();
    match (doc["profile"].as_str(), count, seconds) {
        (Some(version), Some(n), Some(s))
            if doc["format"] == 1 && metrics["vehicle_conservation"]["value"] == true =>
        {
            Ok(format!(
                "ramp_merging {version} · 出口 {n} 辆 · 平均行程时间 {s:.2} 秒 · 车辆守恒"
            ))
        }
        _ => Err("归档缺少有效指标或车辆不守恒".into()),
    }
}

fn run(root: &Path, mode: &str, out: &Path, version: &str, port: u16) -> Result<String, String> {
    if !out.is_absolute() {
        return Err("请输入归档目录的绝对路径".into());
    }
    if !root.join("benchmarks/experiments/research.py").is_file() {
        return Err("缺少研究工具，请使用研究包或设置 LIIKESIM_EXPERIMENT_ROOT".into());
    }
    let python = std::env::var_os("LIIKESIM_GUI_PYTHON").unwrap_or_else(|| "python".into());
    let mut cmd = Command::new(python);
    hide_window(&mut cmd);
    cmd.current_dir(root)
        .args([
            "-E",
            "-s",
            "-B",
            "-X",
            "utf8",
            "-m",
            "benchmarks.experiments.research",
            mode,
        ])
        .arg(out);
    if mode == "run" {
        if out.exists() {
            return Err("新实验需要未使用的目录".into());
        }
        if port_in_use(port) {
            return Err(format!("端口 {port} 已占用"));
        }
        cmd.args(["--profile", version, "--port", &port.to_string()]);
    }
    let result = cmd
        .output()
        .map_err(|e| format!("无法启动 Python，请检查 LIIKESIM_GUI_PYTHON。{e}"))?;
    if !result.status.success() {
        return Err(format!(
            "实验失败 {} {}",
            result.status,
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    let bytes = fs::read(out.join("archive.json")).map_err(|e| e.to_string())?;
    let doc = serde_json::from_slice(&bytes).map_err(|e| format!("归档解析失败 {e}"))?;
    let label = if mode == "recompute" {
        "离线复算一致，未校验程序"
    } else {
        "归档与程序校验通过"
    };
    Ok(format!(
        "{label}\n{}\n{}",
        describe(&doc)?,
        out.join("data/report.md").display()
    ))
}

impl Panel {
    pub(super) fn show(&mut self, ui: &mut egui::Ui, busy: bool) -> bool {
        if self.job.as_ref().is_some_and(|j| j.is_finished()) {
            self.message = self
                .job
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("实验线程异常结束".into()))
                .unwrap_or_else(|e| format!("失败 · {e}"));
        }
        if self.job.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        ui.add_enabled_ui(!busy && self.job.is_none(), |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.selected, true, "ramp_merging 研究包");
                ui.selectable_value(&mut self.selected, false, "highM 实验");
            });
        });
        if !self.selected {
            return false;
        }
        ui.separator();
        ui.label("Rust 快速验证 · 低需求 · 固定 108 km/h · 默认种子");
        ui.label("单次运行不判定跨引擎一致性。报告中的矩阵结论 invalid 属预期。");
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            ui.horizontal(|ui| {
                ui.label("路网配置");
                for version in ["v4", "v3", "v2"] {
                    ui.selectable_value(&mut self.version, version, version);
                }
                ui.label("端口");
                ui.add(egui::DragValue::new(&mut self.port).range(1..=65535));
            });
            ui.label("归档目录 · 新建使用空闲路径，复核时粘贴已有目录");
            if ui.text_edit_singleline(&mut self.directory).changed() {
                self.message.clear();
            }
            ui.horizontal(|ui| {
                for (mode, title) in [
                    ("run", "新建并运行"),
                    ("check", "读取并严格校验"),
                    ("recompute", "离线复算"),
                ] {
                    if ui.button(title).clicked() {
                        let out = PathBuf::from(self.directory.trim());
                        let (version, port) = (self.version, self.port);
                        match thread::Builder::new()
                            .spawn(move || run(&repo_root(), mode, &out, version, port))
                        {
                            Ok(job) => {
                                self.job = Some(job);
                                self.message = "处理中…".into();
                                ui.ctx().request_repaint();
                            }
                            Err(e) => self.message = e.to_string(),
                        }
                    }
                }
            });
        });
        ui.label(&self.message);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_requires_conservation_and_measurements() {
        let mut doc = json!({"format":1,"profile":"v4","result":{"metrics":{
            "vehicle_exit_count":{"value":89}, "mean_network_edge_travel_time_s":{"value":14.0},
            "vehicle_conservation":{"value":true}
        }}});
        assert!(describe(&doc).unwrap().contains("89"));
        doc["result"]["metrics"]["vehicle_conservation"]["value"] = json!(false);
        assert!(describe(&doc).is_err());
        assert!(describe(&Value::Null).is_err());
    }

    #[test]
    fn default_panel_prefers_ramp_in_research_kit() {
        assert!(!default_ramp_panel(&repo_root()));
        let kit = std::env::temp_dir().join(format!("liikesim-kit-default-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&kit);
        std::fs::create_dir_all(kit.join("benchmarks/vsl")).unwrap();
        std::fs::write(kit.join("benchmarks/vsl/sweep.py"), "").unwrap();
        assert!(default_ramp_panel(&kit));
        let _ = std::fs::remove_dir_all(&kit);
    }

    #[test]
    fn rejects_relative_archive_before_spawn() {        assert!(
            run(Path::new("."), "run", Path::new("data"), "v4", 7200)
                .unwrap_err()
                .contains("绝对路径")
        );
    }

    #[test]
    fn research_assets_and_optional_packaged_workflow() {
        let Some(root) = std::env::var_os("LIIKESIM_TEST_RESEARCH_KIT") else {
            let root = repo_root();
            assert!(root.join("benchmarks/experiments/research.py").is_file());
            assert!(root.join("networks/ramp_merging_into_the_road_network.xml").is_file());
            return;
        };
        let root = PathBuf::from(root);
        let out = std::env::temp_dir().join(format!("LiikeSim 实验 记录-{}-{}",
            std::process::id(), std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        for mode in ["run", "check", "recompute"] {
            let result = run(&root, mode, &out, "v4", 7247).unwrap();
            assert!(result.contains("车辆守恒"));
        }
        assert!(run(&root, "run", &out, "v4", 7247).is_err());
    }
}
