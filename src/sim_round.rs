//! 仿真回合（round）生命周期的唯一 owner：仿真内核 + 结果记账观察者。
//!
//! `SimRound` 同时拥有 `Simulator` 与 `ResultRecorder`，并唯一提供回合的四个生命周期动作
//! （步进并记账、复位、替换内核、导出结果）与两类访问口。两个宿主各持一个实例：服务端
//! [`crate::server_state::ServerState`] 与 GUI 的 `WorkerCore`；协议语义与锁作用域委托留在
//! 宿主，回合不变量只在本模块定义一次。
//!
//! # 不变量
//!
//! - **I1 每步恰好一次记账**：生产代码里每次 `sim.step()` 之后恰好一次
//!   `recorder.record_step(&sim)`；唯一生产调用点是 [`SimRound::step_and_record`]
//!   （`with_sim` 是公开作用域口，类型系统无法禁止闭包里直接 `step()`，故靠
//!   「生产调用点唯一」的结构守卫测试与评审强制）。
//! - **I2 复位同清**：`reset` 先复位内核并释放 sim 锁，再清空记账（轨迹表 + 队列表 + 统计），
//!   不存在只清一侧的路径。
//! - **I3 替换清账**：`replace_sim` 在持有 sim 守卫时换内核并取 recorder 锁清账（锁序
//!   sim → recorder）；调用方必须在调用前完成全部可失败步骤（解析/构造），失败路径因此
//!   零副作用。
//! - **I4 导出只读**：`export_results` 只锁 recorder，经
//!   `crate::result_api::show_simulation_result_output`（与 `dispatch("showSimulationResult", …)`
//!   同一 handler）落盘，不推进内核、不改记账。
//! - **I5 锁序与不可重入**：跨锁获取固定 **sim → recorder**；`with_sim` / `with_recorder` 各自只取
//!   一把锁；两者都**不可重入**（同线程已持该锁时再调用同名入口会自锁）。持 sim 守卫时嵌套
//!   `with_recorder` 读合法（sim → recorder），反向嵌套不合法。`reset` 两把锁不嵌套；
//!   `step_and_record` / `replace_sim` 持 sim 守卫时取 recorder 锁；不存在持 recorder 再取 sim
//!   的路径。仅测试直借 `sim_mut`/`recorder_mut` 不经锁、需 `&mut self`，生产段零调用。
//! - **宿主串行前提**：`reset`/`replace_sim` 与 `step_and_record` 按宿主调用串行设计——服务端
//!   `server::accept_loop` 一次只服务一个连接，GUI `WorkerCore` 由单个 worker 线程驱动。`reset`
//!   先释放 sim 锁再取 recorder 锁清账；若未来宿主允许并发复位与步进，必须先将两锁操作并入
//!   同一临界区（否则可能丢掉该步记账）。
//!
//! 两把锁留在 owner 内（不合并为单锁）：既有宿主签名与守卫语义保持逐字不变，且合并会把
//! 互相独立的只读记账/导出与内核操作串行化、并让合法的 sim → recorder 嵌套读自死锁。

use std::path::Path;
use std::sync::Mutex;

use crate::result::ResultRecorder;
use crate::sim::Simulator;

/// 仿真回合生命周期唯一 owner：内核 + 结果记账观察者。
///
/// 不变量见模块文档（I1–I5）：推进只能经 [`Self::step_and_record`]、复位只能经
/// [`Self::reset`]、替换内核经 [`Self::replace_sim`] 并清账、导出经 [`Self::export_results`]。
pub struct SimRound {
    /// 仿真内核（所有实体/legacy 命令的作用域访问都经 [`Self::with_sim`]）。
    sim: Mutex<Simulator>,
    /// 结果记账的只读观察者（每步无条件入账；入账动作只在 [`Self::step_and_record`]）。
    recorder: Mutex<ResultRecorder>,
}

impl SimRound {
    /// 构造一个空记账的回合：`sim` 是仿真内核，观察者取 `ResultRecorder::default()`。
    pub fn new(sim: Simulator) -> Self {
        SimRound {
            sim: Mutex::new(sim),
            recorder: Mutex::new(ResultRecorder::default()),
        }
    }

    /// 作用域访问仿真内核（实体族/legacy 读写的统一入口）。
    ///
    /// 守卫只在本方法内存在；持守卫期间嵌套 [`Self::with_recorder`] 读合法（锁序 sim → recorder）。
    /// **不可重入**：闭包内不得再调 `with_sim`（同线程会重复锁同一互斥量而自锁）。
    pub fn with_sim<R>(&self, f: impl FnOnce(&mut Simulator) -> R) -> R {
        let mut sim = self.sim.lock().unwrap();
        f(&mut sim)
    }

    /// 作用域访问结果记账器（结果族命令与 GUI 导出的统一入口）。
    ///
    /// **不可重入**：闭包内不得再调 `with_recorder`（同线程自锁）；也不得在持 recorder 守卫时
    /// 调 `with_sim`（违反锁序 sim → recorder）。
    pub fn with_recorder<R>(&self, f: impl FnOnce(&mut ResultRecorder) -> R) -> R {
        let mut recorder = self.recorder.lock().unwrap();
        f(&mut recorder)
    }

    /// 仅测试：直接借用仿真内核（需 `&mut self` ⇒ 独占，不取锁）；生产代码必须走 [`Self::with_sim`]。
    #[cfg(test)]
    fn sim_mut(&mut self) -> &mut Simulator {
        self.sim.get_mut().unwrap()
    }

    /// 仅测试：直接借用结果记账器（需 `&mut self` ⇒ 独占，不取锁）；生产代码必须走 [`Self::with_recorder`]。
    #[cfg(test)]
    fn recorder_mut(&mut self) -> &mut ResultRecorder {
        self.recorder.get_mut().unwrap()
    }

    /// 推进一步并记账：`sim.step()` 之后恰好一次 `record_step(&sim)`（I1）。
    ///
    /// 锁序 sim → recorder：持 sim 守卫时取 recorder 锁，读的是该步位移后的在网车状态。
    pub fn step_and_record(&self) {
        let mut sim = self.sim.lock().unwrap();
        sim.step();
        self.recorder.lock().unwrap().record_step(&sim);
    }

    /// 回合复位：清空内核并清空记账（I2）。
    ///
    /// 两把锁不嵌套持有：先取 sim 复位并释放，再取 recorder 清空。
    pub fn reset(&self) {
        self.with_sim(|sim| sim.reset());
        self.with_recorder(|rec| rec.clear());
    }

    /// 替换内核并清空记账（I3）。
    ///
    /// 调用方必须在调用前完成全部可失败步骤（解析/构造），失败时不得走到这里 ⇒ 失败路径
    /// 零副作用。持 sim 守卫期间取 recorder 锁清账（锁序 sim → recorder）。
    pub fn replace_sim(&self, new_sim: Simulator) {
        let mut sim = self.sim.lock().unwrap();
        *sim = new_sim;
        self.recorder.lock().unwrap().clear();
    }

    /// 导出当前记账（I4）：经 [`crate::result_api::show_simulation_result_output`] 走
    /// `showSimulationResult` 的同一 handler 写盘。
    ///
    /// 只锁 recorder；常量命令已注册 ⇒ 不存在「未认领」`None` 分支。
    pub fn export_results(&self, dir: &Path) -> String {
        self.with_recorder(|recorder| crate::result_api::show_simulation_result_output(recorder, dir))
    }

    /// 导出当前记账并返回真实回执（文件列表 + 失败原因），供 GUI 回执展示；
    /// 与 [`Self::export_results`] 走同一结果族落盘实现与同一把 recorder 锁。
    pub fn export_results_with_receipt(
        &self,
        dir: &Path,
    ) -> crate::result_api::ExportReceipt {
        self.with_recorder(|recorder| crate::result_api::export_results_with_receipt(recorder, dir))
    }

    /// 仅测试：宿主需要返回守卫类型以保持既有测试签名；生产代码不可用。
    #[cfg(test)]
    pub(crate) fn lock_sim(&self) -> std::sync::MutexGuard<'_, Simulator> {
        self.sim.lock().unwrap()
    }

    /// 仅测试：宿主需要返回守卫类型以保持既有测试签名；生产代码不可用。
    #[cfg(test)]
    pub(crate) fn lock_recorder(&self) -> std::sync::MutexGuard<'_, ResultRecorder> {
        self.recorder.lock().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::Arc;
    use std::thread;

    use crate::network::{Network, Road};
    use crate::result::{QueueRow, CRLF, QUEUE_HEADER, TRAJECTORY_HEADER};
    use crate::result_api::test_support::TempDir;
    use crate::result_api::SUCCESS_TEXT;
    use crate::sim::{Landing, Simulator, VehicleParams};

    /// 合成直线路网：一条沿 +x 的直线（`(0,0) → (100,0)`）、2 条 3.5 m 车道、`edge` 为路号。
    fn straight_net(edge: i32) -> Network {
        let mut net = Network::default();
        net.roads.insert(
            edge,
            Road {
                edge,
                length: 100.0,
                lane_num: 2,
                width: 7.0,
                points: vec![(0.0, 0.0), (100.0, 0.0)],
                lane_widths: vec![3.5, 3.5],
                lane_numbers: vec![1, 2],
                lanes: Vec::new(),
                speed_limit: 30.0,
                name: String::new(),
            },
        );
        net.edge_order = vec![edge];
        net
    }

    /// 在 `net` 上放一辆外部注入车（`id`），返回构造好的内核。
    fn sim_with_vehicle(net: Network, id: &str) -> Simulator {
        let mut sim = Simulator::new(net, 0.1);
        sim.insert_external_vehicle(id, &VehicleParams::default(), Landing::on_road(1, 1, 10.0));
        sim
    }

    /// 空路网 + 一辆外部注入车（缺路段 ⇒ 车不动但仍留在网内、每步可采样）。
    fn empty_net_with_vehicle(id: &str) -> Simulator {
        let mut sim = Simulator::new(Network::default(), 0.1);
        sim.insert_external_vehicle(id, &VehicleParams::default(), Landing::on_road(1, 1, 10.0));
        sim
    }

    /// 目录下的文件名（升序；目录不存在回空表）。
    fn dir_file_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = match std::fs::read_dir(dir) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                .filter(|e| e.path().is_file())
                .filter_map(|e| e.file_name().into_string().ok())
                .collect(),
            Err(_) => Vec::new(),
        };
        names.sort();
        names
    }

    /// 断言恰好一份以 `suffix` 结尾的文件并返回其名字（防止两份/零份被静默放过）。
    fn find_with_suffix<'a>(names: &'a [String], suffix: &str) -> &'a str {
        let hits: Vec<&String> = names.iter().filter(|n| n.ends_with(suffix)).collect();
        assert_eq!(hits.len(), 1, "应恰有一份 *{suffix}：{names:?}");
        hits[0].as_str()
    }

    /// 按行读文本文件（`\r\n` / `\n` 都由 `str::lines` 剥掉行尾）。
    fn read_lines(path: &Path) -> Vec<String> {
        std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("读不到 {}：{e}", path.display()))
            .lines()
            .map(str::to_string)
            .collect()
    }

    /// A1：一次 `step_and_record()` = 内核前进恰好一步 + 轨迹恰多一行（不是每批一次）。
    #[test]
    fn step_and_record_advances_sim_once_and_records_exactly_once() {
        let round = SimRound::new(empty_net_with_vehicle("v"));
        assert_eq!(round.with_sim(|s| s.current_time()), 0.0);
        assert!(round.with_recorder(|r| r.is_empty()));

        round.step_and_record();
        assert!(
            (round.with_sim(|s| s.current_time()) - 0.1).abs() < 1e-9,
            "一步后时刻应为 0.1"
        );
        assert_eq!(
            round.with_recorder(|r| r.trajectory_row_count()),
            1,
            "一步必须恰记一行"
        );
        assert_eq!(
            round.with_recorder(|r| r.queue_csv_text()),
            format!("{QUEUE_HEADER}{CRLF}"),
            "无信控车道 ⇒ 队列 CSV 只有表头"
        );

        round.step_and_record();
        round.step_and_record();
        assert!(
            (round.with_sim(|s| s.current_time()) - 0.3).abs() < 1e-9,
            "三步后时刻应为 0.3"
        );
        assert_eq!(
            round.with_recorder(|r| r.trajectory_row_count()),
            3,
            "每次 step_and_record 恰 +1 行（不是整批一次）"
        );
    }

    /// A1 失败路径：无车时推进仍推进时间，但不得凭空产生采样。
    #[test]
    fn step_and_record_without_vehicles_advances_time_and_records_nothing() {
        let round = SimRound::new(Simulator::new(Network::default(), 0.1));
        round.step_and_record();
        assert!((round.with_sim(|s| s.current_time()) - 0.1).abs() < 1e-9);
        assert_eq!(round.with_recorder(|r| r.trajectory_row_count()), 0);
        assert!(round.with_recorder(|r| r.is_empty()));
    }

    /// A2：`reset()` 同时清内核与记账（轨迹 + 队列 + 统计），重复 reset 幂等，再步进从零起算。
    #[test]
    fn reset_clears_sim_and_recorder_together_and_again_records_from_one() {
        let round = SimRound::new(empty_net_with_vehicle("old"));
        round.step_and_record();
        round.step_and_record();
        round.with_recorder(|r| {
            r.push_queue_row(QueueRow {
                sim_time: 0.2,
                edge_id: 1,
                lane_id: 1,
                queue_length: 0.5,
            })
        });
        assert_eq!(round.with_recorder(|r| r.trajectory_row_count()), 2);
        assert_eq!(round.with_recorder(|r| r.queue_row_count()), 1);

        round.reset();
        assert_eq!(round.with_sim(|s| s.current_time()), 0.0);
        assert_eq!(round.with_sim(|s| s.vehicle_count()), 0, "复位必须同时清内核");
        assert_eq!(round.with_recorder(|r| r.trajectory_row_count()), 0);
        assert_eq!(round.with_recorder(|r| r.queue_row_count()), 0);
        assert!(round.with_recorder(|r| r.is_empty()));

        // 重复 reset 幂等
        round.reset();
        assert_eq!(round.with_sim(|s| s.current_time()), 0.0);
        assert!(round.with_recorder(|r| r.is_empty()));

        // 再步进只出现新一局的数据（旧车/旧行不得残留）
        round.with_sim(|s| {
            s.insert_external_vehicle(
                "new",
                &VehicleParams::default(),
                Landing::on_road(1, 1, 10.0),
            )
        });
        round.step_and_record();
        assert_eq!(
            round.with_recorder(|r| r.trajectory_row_count()),
            1,
            "新一轮一步恰 1 行"
        );
        let rows = round.with_recorder(|r| r.trajectory_csv_text());
        assert!(rows.contains("0.1,new,"), "应只含新一轮车：{rows}");
        assert!(!rows.contains("old"), "上一局的车不得残留：{rows}");
    }

    /// A3：`replace_sim` 换内核并清记账；新内核上再步进恰记新内核的车。
    #[test]
    fn replace_sim_swaps_kernel_and_clears_recorder() {
        let round = SimRound::new(sim_with_vehicle(straight_net(1), "old"));
        round.step_and_record();
        round.step_and_record();
        assert_eq!(round.with_recorder(|r| r.trajectory_row_count()), 2);

        round.replace_sim(sim_with_vehicle(straight_net(2), "alt"));
        assert_eq!(round.with_sim(|s| s.current_time()), 0.0);
        assert_eq!(round.with_sim(|s| s.vehicle_count()), 1);
        let (has_alt, has_old) = round.with_sim(|s| {
            (
                s.net().roads.get(&2).map(|r| r.edge) == Some(2),
                s.net().roads.contains_key(&1),
            )
        });
        assert!(has_alt, "新内核的路网必须生效");
        assert!(!has_old, "旧内核的路网必须随旧内核一起被替换");
        assert!(round.with_recorder(|r| r.is_empty()));

        round.step_and_record();
        assert!((round.with_sim(|s| s.current_time()) - 0.1).abs() < 1e-9);
        assert_eq!(round.with_recorder(|r| r.trajectory_row_count()), 1);
        let rows = round.with_recorder(|r| r.trajectory_csv_text());
        assert!(rows.contains("0.1,alt,"), "应在新内核上记账：{rows}");
        assert!(!rows.contains("old"), "旧内核的记账必须清空：{rows}");
    }

    /// A4：`export_results(dir)` 经 `result_api::show_simulation_result_output`（同一
    /// `showSimulationResult` handler）落两份文件；只读。
    #[test]
    fn export_results_writes_files_from_current_recorder_through_result_api() {
        let dir = TempDir::new("sim-round-export");
        let round = SimRound::new(sim_with_vehicle(straight_net(1), "v"));
        round.step_and_record();
        round.step_and_record();
        round.step_and_record();
        let before_time = round.with_sim(|s| s.current_time());
        let before_rows = round.with_recorder(|r| r.trajectory_row_count());

        let out = round.export_results(dir.path());
        assert_eq!(out, SUCCESS_TEXT);
        assert_eq!(
            round.with_sim(|s| s.current_time()),
            before_time,
            "导出不得推进仿真"
        );
        assert_eq!(
            round.with_recorder(|r| r.trajectory_row_count()),
            before_rows,
            "导出不得改动记账"
        );

        let names = dir_file_names(dir.path());
        assert_eq!(names.len(), 2, "队列 + 轨迹两份文件：{names:?}");
        let queue = find_with_suffix(&names, "-simQueue.csv");
        let traj = find_with_suffix(&names, "-simTrajectory.csv");
        let traj_lines = read_lines(&dir.path().join(traj));
        assert_eq!(
            traj_lines.len(),
            1 + 3,
            "轨迹行数必须 = 表头 + 步数×车数：{traj_lines:?}"
        );
        assert_eq!(traj_lines[0], TRAJECTORY_HEADER);
        let mut prev_x = f64::NEG_INFINITY;
        for (row, step) in traj_lines[1..].iter().zip(1..=3) {
            let cols: Vec<&str> = row.split(',').collect();
            assert_eq!(cols.len(), 7, "轨迹每行 7 列：{row}");
            assert_eq!(cols[0], format!("{:.1}", step as f64 * 0.1), "时刻逐级递增");
            assert_eq!(cols[1], "v", "vehicleId 列");
            let x: f64 = cols[2].parse().expect("x 是数值文本");
            assert!(x > prev_x, "车沿 +x 前进 ⇒ x 严格递增：{row}");
            prev_x = x;
            assert_eq!((cols[4], cols[5]), ("0.0", "0.0"), "z 与 radian 为 0：{row}");
            assert_eq!(cols[6], "16.67", "默认车型初速 speed：{row}");
        }
        assert_eq!(
            read_lines(&dir.path().join(queue)),
            vec![QUEUE_HEADER.to_string()],
            "无信控车道 ⇒ 队列只有表头"
        );

        // reset 后再导出到新子目录：只出现队列文件（轨迹表空 ⇒ 按空数据语义不写），不含上一局数据
        round.reset();
        let sub = dir.path().join("after-reset");
        let out2 = round.export_results(&sub);
        assert_eq!(out2, SUCCESS_TEXT);
        let names2 = dir_file_names(&sub);
        assert_eq!(names2.len(), 1, "reset 后无轨迹行 ⇒ 只写队列文件：{names2:?}");
        let queue2 = find_with_suffix(&names2, "-simQueue.csv");
        assert_eq!(
            read_lines(&sub.join(queue2)),
            vec![QUEUE_HEADER.to_string()],
            "不得写出上一局的队列/轨迹数据"
        );
    }

    /// A4 失败路径：目标目录不可用（同名文件挡路）时仍回成功串、不改记账、不 panic。
    #[test]
    fn export_results_keeps_success_text_when_target_dir_is_unusable() {
        let dir = TempDir::new("sim-round-export-blocked");
        let blocked = dir.path().join("blocked");
        std::fs::write(&blocked, "not a directory").expect("占位文件");
        let round = SimRound::new(sim_with_vehicle(straight_net(1), "v"));
        round.step_and_record();

        let out = round.export_results(&blocked);
        assert_eq!(out, SUCCESS_TEXT, "写盘失败仍回成功串");
        assert_eq!(round.with_recorder(|r| r.trajectory_row_count()), 1);
        assert_eq!(round.with_recorder(|r| r.queue_row_count()), 0);
        assert!(dir_file_names(dir.path()).iter().any(|n| n == "blocked"));
    }

    /// 直接借用口：`sim_mut` / `recorder_mut` 取到内核与记账器本体（不经互斥锁）。
    #[test]
    fn sim_mut_and_recorder_mut_borrow_kernel_and_recorder_directly() {
        let mut round = SimRound::new(sim_with_vehicle(straight_net(1), "v"));
        assert_eq!(round.sim_mut().current_time(), 0.0);
        round.sim_mut().step();
        assert!((round.sim_mut().current_time() - 0.1).abs() < 1e-9);
        assert!(round.recorder_mut().is_empty());
        round.recorder_mut().push_queue_row(QueueRow {
            sim_time: 0.1,
            edge_id: 1,
            lane_id: 1,
            queue_length: 0.0,
        });
        assert_eq!(round.recorder_mut().queue_row_count(), 1);
    }

    /// 源码生产段：止于 `#[cfg(test)]` +（可选属性行）+ `mod tests` 行组。
    ///
    /// 属性行容忍 `#[path = "…"]` 这类夹层（`gui/src/controller.rs` 的测试模块就是
    /// `#[cfg(test)]` + `#[path = "controller/tests.rs"]` + `mod tests;`）。
    fn production_lines<'a>(file: &str, code: &'a str) -> Vec<(usize, &'a str)> {
        let lines: Vec<&str> = code.lines().collect();
        let mut cut = None;
        for i in 0..lines.len() {
            if lines[i].trim() != "#[cfg(test)]" {
                continue;
            }
            let mut j = i + 1;
            while j < lines.len() && lines[j].trim_start().starts_with("#[") {
                j += 1;
            }
            let next = lines.get(j).map(|l| l.trim_start()).unwrap_or("");
            if next.starts_with("mod tests") || next.starts_with("pub(crate) mod tests") {
                cut = Some(i);
                break;
            }
        }
        let cut = cut.unwrap_or_else(|| {
            panic!(
                "{file} 里找不到 `#[cfg(test)]` + `mod tests` 行对 ⇒ 生产段边界不明；\
                 拒绝静默扫整文件（测试段里的调用会造成假红）"
            )
        });
        lines[..cut].iter().enumerate().map(|(i, l)| (i + 1, *l)).collect()
    }

    /// A6：生产步进入口唯一 —— 除 `SimRound` 外，生产段不得出现 `.step()` / `record_step(`。
    ///
    /// 扫描面经 `src_scan::code_only` 掩掉注释与字符串（注释里提到入口名不算违规，也不会
    /// 被注释冒充命中）；边界取 `#[cfg(test)]` + `mod tests` 行对之前。
    ///
    /// 实际扫描清单（5 份）：`src/server_state.rs`、`src/legacy_api.rs`、`src/protocol.rs`、
    /// `gui/src/controller.rs`（GUI 回合宿主，`include_str!("../gui/src/controller.rs")`）、
    /// `src/sim_round.rs`（owner 自身：恰 1 处 `.step()` + 1 处 `record_step(`）。
    ///
    /// 有意不扫（无回合宿主或内核自身，不是槽位遗漏）：
    /// - `src/sim.rs` / `src/sim/**`：内核自身（`Simulator::step` 定义与内核单测）；
    /// - `src/bin/**`：诊断二进制直接持有裸 `Simulator`，不是回合宿主；
    /// - `gui/src/bench.rs`：GUI 基准工具直接持有裸 `Simulator` 计时，不是回合宿主；
    /// - `src/main.rs` / `src/lib.rs`：无回合宿主；
    /// - 其余 `src/*.rs`（各 `*_api` / 数据模块）：不是回合宿主；将来新增宿主须加进
    ///   `SCAN_TARGETS`，否则本守卫对新宿主静默放行。
    ///
    /// 可失败性：把 `ServerState::step_and_record` 改回手写 `sim.step()` /
    /// `recorder.record_step(...)`、删掉 `SimRound::step_and_record` 里的记账，或在
    /// `gui/src/controller.rs` 生产段直接 `sim.step()` / `record_step(...)` ⇒ 本测试红。
    /// A2：直借访问器仅测试私有——`sim_mut`/`recorder_mut` 为 `#[cfg(test)] fn`（非 pub），
    /// 生产段（`sim_round.rs` / GUI 回合宿主 / 服务端）零 `.sim_mut(` / `.recorder_mut(` 调用。
    #[test]
    fn direct_borrow_accessors_are_test_only() {
        let round_code = crate::src_scan::code_only(include_str!("sim_round.rs"));
        let round_lines = production_lines("sim_round.rs", &round_code);
        let prod_round: String = round_lines
            .iter()
            .map(|(_, line)| *line)
            .collect::<Vec<_>>()
            .join("\n");
        for name in ["sim_mut", "recorder_mut"] {
            let def = format!("fn {name}(");
            let idx = round_lines
                .iter()
                .position(|(_, line)| line.contains(&def))
                .unwrap_or_else(|| panic!("sim_round 生产段缺少 {name} 定义"));
            assert_eq!(
                round_lines[idx - 1].1.trim(),
                "#[cfg(test)]",
                "{name} 必须是 #[cfg(test)] 私有直借口"
            );
            assert!(
                !round_lines
                    .iter()
                    .any(|(_, line)| line.contains(&format!("pub fn {name}"))),
                "{name} 不得为 pub"
            );
            assert!(
                !prod_round.contains(&format!(".{name}(")),
                "sim_round 生产段不得调用 .{name}("
            );
        }
        for (file, raw) in [
            (
                "gui/src/controller.rs",
                include_str!("../gui/src/controller.rs"),
            ),
            ("server_state.rs", include_str!("server_state.rs")),
        ] {
            let code = crate::src_scan::code_only(raw);
            let lines = production_lines(file, &code);
            let prod: String = lines
                .iter()
                .map(|(_, line)| *line)
                .collect::<Vec<_>>()
                .join("\n");
            for name in ["sim_mut", "recorder_mut"] {
                assert!(
                    !prod.contains(&format!(".{name}(")),
                    "{file} 生产段不得调用 .{name}("
                );
            }
        }
    }

    #[test]
    fn production_step_calls_only_go_through_round_owner() {
        const SCAN_TARGETS: [(&str, &str); 5] = [
            ("server_state.rs", include_str!("server_state.rs")),
            ("legacy_api.rs", include_str!("legacy_api.rs")),
            ("protocol.rs", include_str!("protocol.rs")),
            ("gui/src/controller.rs", include_str!("../gui/src/controller.rs")),
            ("sim_round.rs", include_str!("sim_round.rs")),
        ];
        let mut violations: Vec<String> = Vec::new();
        let mut owner_counts = (0usize, 0usize);
        for (file, raw) in SCAN_TARGETS {
            let code = crate::src_scan::code_only(raw);
            let lines = production_lines(file, &code);
            let production: String = lines
                .iter()
                .map(|(_, l)| *l)
                .collect::<Vec<_>>()
                .join("\n");
            let steps = production.matches(".step()").count();
            let records = production.matches("record_step(").count();
            if file == "sim_round.rs" {
                owner_counts = (steps, records);
            } else if steps > 0 || records > 0 {
                violations.push(format!("{file}: .step()×{steps} / record_step(×{records}"));
            }
        }
        assert!(
            violations.is_empty(),
            "主库生产段出现 `SimRound` 之外的步进/记账调用点：{violations:?}"
        );
        assert_eq!(
            owner_counts,
            (1, 1),
            "SimRound 生产段必须恰含 1 处 `.step()` 与 1 处 `record_step(`（双记/漏记都会改这个数）"
        );
    }

    /// A7：`SimRound` 可跨线程共享；并发步进/记账与读/导出不死锁、不丢记账。
    #[test]
    fn concurrent_step_and_record_with_recorder_reads_does_not_deadlock() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<SimRound>();

        let dir = TempDir::new("sim-round-concurrent");
        let round = Arc::new(SimRound::new(empty_net_with_vehicle("v")));
        let steps = 200usize;

        let writer = {
            let round = Arc::clone(&round);
            thread::spawn(move || {
                for _ in 0..steps {
                    round.step_and_record();
                }
            })
        };
        let reader = {
            let round = Arc::clone(&round);
            let dir = dir.path().to_path_buf();
            thread::spawn(move || {
                let mut exports = 0usize;
                for i in 0..steps {
                    let rows = round.with_recorder(|r| r.trajectory_row_count());
                    // 嵌套读：持 sim 守卫时取 recorder（锁序 sim → recorder，必须合法）
                    let nested_rows = round.with_sim(|_sim| {
                        round.with_recorder(|r| r.trajectory_row_count())
                    });
                    assert!(nested_rows >= rows, "嵌套读不得读到倒退的行数");
                    if i % 50 == 0 {
                        assert_eq!(
                            round.export_results(&dir),
                            SUCCESS_TEXT,
                            "并发导出不得失败"
                        );
                        exports += 1;
                    }
                }
                exports
            })
        };

        writer.join().expect("写线程不得 panic / 死锁");
        let exports = reader.join().expect("读/导出线程不得 panic / 死锁");
        assert_eq!(exports, 4);
        let time = round.with_sim(|s| s.current_time());
        assert!(
            (time - 20.0).abs() < 1e-9,
            "N×dt = 200×0.1 应得 20.0，实得 {time}"
        );
        assert_eq!(
            round.with_recorder(|r| r.trajectory_row_count()),
            steps,
            "每步恰记一行（1 车）"
        );
    }
}
