//! 服务端共享状态外壳：结果文件落盘目录 + 仿真回合 owner（`SimRound`）。
//!
//! 本模块只持有共享状态与构造期注入，不承载协议语义（语义在 `protocol.rs` /
//! `legacy_api.rs` 与各 `*_api.rs`，传输在 `server.rs`）。仿真回合的生命周期
//! （内核步进 + 每步记账、复位、替换内核、导出）唯一由 `crate::sim_round::SimRound`
//! 持有；本模块的每个入口只做锁作用域委托，测试 guard 出口同样委托给 owner ⇒
//! 本模块不再有第二份回合生命周期实现。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::result::ResultRecorder;
use crate::sim::Simulator;
use crate::sim_round::SimRound;

/// 服务端共享状态（`Arc` 只为跨连接共享，语义上是**单实例**）。
pub(crate) type SharedState = Arc<ServerState>;

/// 服务端状态：**仿真回合 owner（`SimRound`：内核 + 记账观察者）+ 结果文件落盘目录**，
/// 全部由构造期决定。
///
/// 为什么记账不放进仿真器（`spec.md` §4.2 / §8.1）：`src/sim.rs` 全批零 diff 是本批 G1 的
/// **结构性**护栏 —— 诊断导出路径（`traj_diag`）根本不构造回合 owner，记账字段连存在都
/// 谈不上，比「靠一个 `Option::None` 关掉」更不容易随重构漂移；`Simulator::new` 的既有调用点
/// 也一个都不动。
///
/// `result_dir` 是构造期值：生产是 [`result_api::DEFAULT_RESULT_DIR`]，测试注入临时目录。
/// 它**不是**环境变量、**不是**协议参数 ⇒ 客户端参数里的任何路径键都不生效（威胁模型 R3：
/// 写入路径只由服务端决定）。它不属于回合生命周期（不随复位/替换内核变化）⇒ 留在本结构。
pub struct ServerState {
    /// 仿真回合 owner：内核 + 结果记账观察者（生命周期动作全在 `SimRound`）。
    round: SimRound,
    /// 结果文件落盘目录（构造期决定，见类型文档）。
    result_dir: PathBuf,
}

impl ServerState {
    /// 构造服务端状态：`sim` 是仿真内核，`result_dir` 是结果文件落盘目录。
    ///
    /// 记账观察者随回合 owner 一起构造（`spec.md` §4.2「由服务端在构造期持有并开启」）；
    /// `start` / `simulationRestart` 只清空它的内容、不重建它（委托 [`SimRound::reset`]）。
    pub fn new(sim: Simulator, result_dir: impl Into<PathBuf>) -> Self {
        ServerState {
            round: SimRound::new(sim),
            result_dir: result_dir.into(),
        }
    }

    /// 作用域访问仿真内核（所有实体族/legacy 读写的统一入口）。
    ///
    /// 锁守卫只在 `SimRound::with_sim` 内存在，调用方拿不到 `MutexGuard`，无法带着锁跨层再取
    /// recorder 锁 ⇒ 跨锁顺序由回合 owner 集中持有。
    pub(crate) fn with_sim<R>(&self, f: impl FnOnce(&mut Simulator) -> R) -> R {
        self.round.with_sim(f)
    }

    /// 作用域访问结果记账器（结果族命令的统一入口）。
    pub(crate) fn with_recorder<R>(&self, f: impl FnOnce(&mut ResultRecorder) -> R) -> R {
        self.round.with_recorder(f)
    }

    /// 结果族命令的唯一入口：查 [`crate::result_api::dispatch`] 的命令表，命中后只锁 recorder；
    /// 落盘目录是构造期注入的宿主属性，不暴露给协议层。
    pub(crate) fn dispatch_result(&self, func: &str, params: &serde_json::Value) -> Option<String> {
        self.with_recorder(|recorder| {
            crate::result_api::dispatch(func, params, recorder, &self.result_dir)
        })
    }

    /// 回合复位：委托 [`SimRound::reset`]（`start` / `simulationRestart` 共用入口）。
    pub(crate) fn reset_round(&self) {
        self.round.reset();
    }

    /// 推进一步并记账：委托 [`SimRound::step_and_record`]（`simulationStep` 入口）。
    pub(crate) fn step_and_record(&self) {
        self.round.step_and_record();
    }

    /// 仅测试：夹具需要持有守卫跨断言断言内部字段；生产代码不可用。
    #[cfg(test)]
    pub(crate) fn test_sim(&self) -> std::sync::MutexGuard<'_, Simulator> {
        self.round.lock_sim()
    }

    /// 仅测试：夹具直接检查记账器内容；生产代码不可用。
    #[cfg(test)]
    pub(crate) fn test_recorder(&self) -> std::sync::MutexGuard<'_, ResultRecorder> {
        self.round.lock_recorder()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::Network;
    use crate::result::TrajectorySample;
    use crate::sim::{Landing, VehicleParams};

    /// 空路网上放一辆外部注入车（`record_step` 仍会为它每步留一行采样）。
    fn state_with_one_vehicle() -> ServerState {
        let state = ServerState::new(Simulator::new(Network::default(), 0.1), "tmp");
        state.with_sim(|sim| {
            sim.insert_external_vehicle(
                "v",
                &VehicleParams::default(),
                Landing::on_road(1, 1, 10.0),
            )
        });
        state
    }

    #[test]
    fn reset_round_clears_sim_and_recorder() {
        let state = ServerState::new(Simulator::new(Network::default(), 0.1), "tmp");
        state.with_sim(|sim| sim.step());
        assert!(state.with_sim(|sim| sim.current_time()) > 0.0);
        state.with_recorder(|r| {
            r.push_trajectory(
                "v1",
                TrajectorySample {
                    sim_time: 0.1,
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    radian: 0.0,
                    speed: 0.0,
                },
            )
        });
        assert_eq!(state.with_recorder(|r| r.trajectory_row_count()), 1);

        state.reset_round();
        assert_eq!(state.with_sim(|sim| sim.current_time()), 0.0);
        assert_eq!(state.with_recorder(|r| r.trajectory_row_count()), 0);
    }

    #[test]
    fn step_and_record_advances_sim_once() {
        let state = ServerState::new(Simulator::new(Network::default(), 0.1), "tmp");
        state.step_and_record();
        let t = state.with_sim(|sim| sim.current_time());
        assert!((t - 0.1).abs() < 1e-9, "一步后时刻应为 0.1，实得 {t}");
    }

    /// A5：`ServerState` 的访问器与回合动作作用于同一个回合 owner（委托不得另存一份状态）。
    ///
    /// 判据三处：`step_and_record` 同时推进 sim 与记账；`with_sim` 里直接 `step` 只推进不记账
    /// （「步进入口唯一」的结构前提）；`with_sim` 闭包内嵌套 `with_recorder` 读合法不死锁；
    /// `reset_round` 同时清两侧。结果族落盘目录由 [`Self::dispatch_result`] 的行为测试覆盖。
    #[test]
    fn server_state_accessors_and_round_share_one_owner() {
        let state = state_with_one_vehicle();

        state.step_and_record();
        assert!((state.with_sim(|sim| sim.current_time()) - 0.1).abs() < 1e-9);
        assert_eq!(state.with_recorder(|r| r.trajectory_row_count()), 1);

        // with_sim 里直接 step 只推进一步、不自动记账（证明记账只在 step_and_record/SimRound）
        state.with_sim(|sim| sim.step());
        assert!((state.with_sim(|sim| sim.current_time()) - 0.2).abs() < 1e-9);
        assert_eq!(
            state.with_recorder(|r| r.trajectory_row_count()),
            1,
            "绕过回合 owner 的裸 step 不得记账"
        );

        // 嵌套读：持 sim 守卫时取 recorder（锁序 sim → recorder）必须成功
        let (time, rows) = state.with_sim(|sim| {
            let t = sim.current_time();
            (t, state.with_recorder(|r| r.trajectory_row_count()))
        });
        assert!((time - 0.2).abs() < 1e-9);
        assert_eq!(rows, 1);

        state.reset_round();
        assert_eq!(state.with_sim(|sim| sim.current_time()), 0.0);
        assert_eq!(state.with_sim(|sim| sim.vehicle_count()), 0);
        assert_eq!(state.with_recorder(|r| r.trajectory_row_count()), 0);
        assert!(state.with_recorder(|r| r.is_empty()));
    }

    /// 结果族唯一出口：`dispatch_result` 命中命令表、按构造期注入的目录落盘，未认领返回 `None`。
    #[test]
    fn dispatch_result_claims_result_family_and_uses_constructed_dir() {
        let dir = std::env::temp_dir().join(format!(
            "liikesim_server_state_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let state = ServerState::new(Simulator::new(Network::default(), 0.1), &dir);
        state.step_and_record();
        let response = state
            .dispatch_result("showSimulationResult", &serde_json::json!({}))
            .expect("结果命令必须由 ServerState 认领");
        assert_eq!(response, crate::result_api::SUCCESS_TEXT);
        let files = std::fs::read_dir(&dir).expect("结果目录必须按构造期注入路径创建");
        assert!(files.count() > 0, "至少写出一份结果文件");
        assert_eq!(
            state.dispatch_result("noSuchResultCommand", &serde_json::json!({})),
            None,
            "未认领命令必须返回 None（交回协议层兜底）"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
