//! 结果族（第 9 族）协议层入口 + 两份结果文件的落盘器（直接落盘输出为**全量行**：队列表表头 +
//! 每步每条信控车道一行，轨迹表为表头 + 每车每步一行，两份文件各自写成一个 CSV 文本文件）。
//!
//! # 源码依据（反编译源 `F:\rs\decompiled\com\nj\simapp\`）
//!
//! | 事实 | 出处 |
//! |---|---|
//! | 命令名 `showSimulationResult`，**无参数** | `socket/ClientRequest.java:213`（`case` 直接调无参函数） |
//! | 成功串 `显示仿真结果成功` | 同上 `:1513` |
//! | 失败串 `显示仿真结果失败` 只由内层抛异常产生 | 同上 `:1506` / `:1516`；内层消息 `仿真结果展示失败` 见 `Interface/Simulation/Impl/SetSimulation.java:214` |
//! | 落盘根目录 `C:\simfiles\`（硬编码静态字段） | `simulation/result/SimResultUtilsV3.java:870` |
//! | 文件名 `<millis>-simQueue.csv` / `<millis>-simTrajectory.csv` | 同上 `:616` / `:165`（各取一次 `System.currentTimeMillis()`） |
//! | 队列写盘失败只 `printStackTrace` 后继续 | 同上 `:218-221`（`catch (IOException e)`） |
//! | 轨迹写盘失败同样只 `printStackTrace` | 同上 `:188-190` |
//!
//! # 安全需求（`threat-model.md` §4）
//!
//! - **R1** 写盘失败仍回成功串：本模块的落盘函数只记 stderr、不改变返回值。
//! - **R2** 不 panic / 不泄漏句柄：落盘路径上**没有** `unwrap` / `expect`（有专门的检索断言），
//!   文件句柄全靠作用域释放（含每一条错误返回分支）。
//! - **R3** 写入路径恒定：落盘目录是**构造期值**（`server::ServerState` 持有并传入），
//!   协议参数对象整体忽略 ⇒ 客户端无法影响写入位置。
//!
//! # 与原版的已知差异（B 档裁决，`CONSENSUS.md` D2 / `spec.md` §6）
//!
//! 1. 队列文件是**文本 CSV**，原版是 HSSF/BIFF8 二进制（零新增依赖硬门 ⇒ 不写 OLE2）。
//! 2. 建目录统一用 `create_dir_all`；原版队列侧是 `mkdir()`（只建一级）、轨迹侧是 `mkdirs()`
//!    —— 超集行为，只影响「父目录也不存在」这种原版会失败的场景。
//! 3. 撞名去重（见 [`create_fresh_result_file`]）：原版靠 HSSF 写盘耗时天然避撞（实测两文件相差
//!    412 ms），本实现写盘是微秒级 ⇒ 同毫秒内重复调用必须显式让位，否则违反
//!    `spec.md` §4.6「每次调用必然生成新名字 ⇒ 永不覆盖」。

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::result::ResultRecorder;

/// 生产环境的落盘根目录（`SimResultUtilsV3.java:870` 的 `path` 静态字段，逐字）。
///
/// 它不是环境变量、也不是协议参数：`CONSENSUS.md` P1（命令即触发面、不设 `LS_*`）+
/// 威胁模型 R3（写入路径只由服务端决定）。注入入口是 `server::ServerState::new` 的构造期参数
/// （CLI 覆盖经 [`resolve_result_dir`] 解析后走同一注入点；测试亦从该参数注入临时目录）。
pub const DEFAULT_RESULT_DIR: &str = r"C:\simfiles\";

/// 解析本次进程的**结果文件落盘根**：CLI 覆盖优先，否则生产默认值（[`DEFAULT_RESULT_DIR`]）。
///
/// `None` ⇒ [`DEFAULT_RESULT_DIR`]（`spec.md` §4.6）。`Some(dir)` ⇒ 逐字采用 —— 给第三方断言工具
/// （`tools/proto_smoke.py`）的注入口：它得真读回落盘文件，而并发跑多个工具会互相看见对方的新文件
/// ⇒ 并发工具互见时假红。走 CLI 而非 `LS_*`：落盘根是**进程实例**属性，且 `LS_*` 的计数是硬门。
/// R3 不变 —— 本函数只在启动时调用一次，之后 `result_dir` 是 `ServerState` 的构造期字段，
/// 客户端参数碰不到。**落盘根概念的唯一 owner**：默认常量与本解析同在本文件（默认常量与解析的唯一的归属位置）。
pub fn resolve_result_dir(override_dir: Option<&Path>) -> PathBuf {
    match override_dir {
        Some(dir) => dir.to_path_buf(),
        None => PathBuf::from(DEFAULT_RESULT_DIR),
    }
}

/// 命令成功串（`socket/ClientRequest.java:1513`，逐字）。
///
/// 失败串 `显示仿真结果失败` **不物化**：它只在内层 `SetSimulation.showSimulationResult`
/// 抛异常时产生（`:1506`/`:1516`），而本实现的落盘错误一律吞掉（R1）⇒ 该分支不可达
/// （`spec.md` §4.1）。
pub const SUCCESS_TEXT: &str = "显示仿真结果成功";

/// 一次结果导出的真实回执：本次写成的文件与逐项失败原因。
///
/// `files` 只含本次由 [`create_fresh_result_file`] 原子创建并写成功的文件；`failures`
/// 收集各类文件创建/写入失败的原因（不改写 socket 的 R1 成功串）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportReceipt {
    /// 本次写成的结果文件路径（按 [`ALL_KINDS`] 顺序）。
    pub files: Vec<PathBuf>,
    /// 本次写盘失败的原因（按 [`ALL_KINDS`] 顺序）。
    pub failures: Vec<String>,
}

/// 一份结果文件的种类：决定**文件名后缀**、**内容来源**与**该不该写**。
///
/// 三个「逐个属性」都不再靠按变体分派（一个例外见 [`Self::write_to`]）：后缀 / 标签 /
/// 写盘策略统一登记在 [`SPECS`] 里 ⇒ **加第三类文件只改表**（表驱动策略）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResultFileKind {
    /// `<millis>-simQueue.csv`（`SimResultUtilsV3.java:616`）
    Queue,
    /// `<millis>-simTrajectory.csv`（`SimResultUtilsV3.java:165`）
    Trajectory,
}

/// 「这类文件该不该写」这条**策略**的取值（表驱动设计：策略回到种类自身，不再散在调用方）。
#[derive(Debug, Clone, Copy)]
enum WriteGate {
    /// 无条件写：空数据也产出只有表头的文件（队列，`spec.md` §4.6）。
    Always,
    /// 轨迹表非空才写：把「`clear()` 不清轨迹表 ⇒ 重启后写出上一局旧数据」的泄漏
    /// **结构性地**变成不可观测（表空 ⇒ 没有文件可写，`CONSENSUS.md` D7(a)）。
    OnceTrajectoryHasRows,
}

impl WriteGate {
    /// 在 `recorder` 当前状态下是否放行本种类。
    ///
    /// 刻意不用按变体分派：本文件有一条机械判据「按变体分派的表达式只留 1 处」
    /// （表驱动策略 / AC4），而这两个分支的差别恰好就是「命中 [`WriteGate::Always`] 直接放行，
    /// 否则看轨迹行数」。短路顺序不能反 —— `Always` 的种类不该去数行数。
    fn allows(self, recorder: &ResultRecorder) -> bool {
        matches!(self, WriteGate::Always) || recorder.trajectory_row_count() > 0
    }
}

/// 一类结果文件的**逐个属性**：种类、文件名后缀、stderr 提示名、写盘策略。
///
/// 表驱动（见 [`SPECS`]）是表驱动设计本身的核心：加第三类文件时，「后缀 / 标签 / 该不该写」
/// 三项**只在表里加一行**，取值处（[`ResultFileKind::suffix`] / [`ResultFileKind::label`] /
/// [`ResultFileKind::should_write`]）与调用方 [`show_simulation_result`] 都不必改。
struct ResultFileSpec {
    /// 本行对应的种类 —— 查表键，同时锁住「表里每一行都指向一个真实变体」。
    kind: ResultFileKind,
    /// 文件名后缀，逐字照抄反编译源（`SimResultUtilsV3.java:616` / `:165`）。
    suffix: &'static str,
    /// stderr 提示用的名字（原版只 `printStackTrace`，本实现多给一个可读标签）。
    label: &'static str,
    /// 该不该写本文件（策略**数据**，判定唯一实现点是 [`ResultFileKind::should_write`]）。
    gate: WriteGate,
}

/// 每个种类一行的静态属性表 —— 枚举变体的登记处（另一处是 [`ALL_KINDS`]）。
///
/// 两表靠 [`ResultFileSpec::kind`] 这个查表键对应，长度都写死 `2`：万一漏登记一行，
/// [`ResultFileKind::spec`] 的兜底会让它退化成「少写一份 / 后缀为空」而不是 panic
/// （威胁模型 R2：写盘路径不 panic）。
const SPECS: [ResultFileSpec; 2] = [
    ResultFileSpec {
        kind: ResultFileKind::Queue,
        suffix: "-simQueue.csv",
        label: "队列",
        gate: WriteGate::Always,
    },
    ResultFileSpec {
        kind: ResultFileKind::Trajectory,
        suffix: "-simTrajectory.csv",
        label: "轨迹",
        gate: WriteGate::OnceTrajectoryHasRows,
    },
];

/// 写盘顺序表：**定长数组**，首元素必须是 [`ResultFileKind::Queue`]、次元素是
/// [`ResultFileKind::Trajectory`]。
///
/// 顺序是用户可见契约（同一次调用先落队列文件、再落轨迹文件，`spec.md` §4.6），
/// 故刻意用数组而**不是**任何无序容器：`std::collections` 里的集合都会丢掉次序，
/// 那等于把这条契约变成实现细节，加第三类文件时顺序就不可控了。
const ALL_KINDS: [ResultFileKind; 2] = [ResultFileKind::Queue, ResultFileKind::Trajectory];

impl ResultFileKind {
    /// 本种类在 [`SPECS`] 里的那一行。
    ///
    /// 回 `Option` 而不是直接索引或 `unwrap()`：落盘路径上不许 panic（威胁模型 R2，
    /// 另有检索断言 `write_path_contains_no_panicking_error_handling` 兜底）。
    /// 「表覆盖每个变体」这个不变式由 [`ALL_KINDS`] / [`SPECS`] 的定长与测试共同维持。
    fn spec(self) -> Option<&'static ResultFileSpec> {
        SPECS.iter().find(|spec| spec.kind == self)
    }

    /// 文件名后缀（逐字照抄反编译源）。
    ///
    /// 查表不中时回 `""`（只有 [`SPECS`] 漏登记才会发生）：宁可写出一个名字怪异的产物，
    /// 也不在写盘路径上 panic。
    fn suffix(self) -> &'static str {
        self.spec().map_or("", |spec| spec.suffix)
    }

    /// 把本类文件的内容写进已打开的 `out`：队列表 = 表头 + 每步每条信控车道一行
    /// （`queue_csv_text`），轨迹表 = 表头 + 每车每步一行，**流式写出**
    /// （`ResultRecorder::write_trajectory_csv`，不预分配整表大字符串）。
    ///
    /// 这是**唯一**保留按变体分派的方法：两类的正文来源不同（`queue_csv_text` 返 String；
    /// 轨迹表走流式写），没法压成表里的静态数据（表驱动策略 / AC4）。
    fn write_to(self, recorder: &ResultRecorder, out: &mut File) -> std::io::Result<()> {
        match self {
            ResultFileKind::Queue => out.write_all(recorder.queue_csv_text().as_bytes()),
            ResultFileKind::Trajectory => recorder.write_trajectory_csv(out),
        }
    }

    /// stderr 提示用的名字（查表不中时回「未知」，理由同 [`Self::suffix`]）。
    fn label(self) -> &'static str {
        self.spec().map_or("未知", |spec| spec.label)
    }

    /// 本种类**该不该写**（表驱动策略 / AC1：这条策略的唯一实现点）。
    ///
    /// - 队列：**恒写**（空数据也产出只有表头的文件，`spec.md` §4.6）；
    /// - 轨迹：**没有任何采样时不建文件**（`CONSENSUS.md` D7(a)）。
    ///
    /// 判据来自 [`WriteGate`] 这条策略数据，故这里也没有针对具体种类的分支。
    /// 查表不中 ⇒ 不写：坏表时宁可少一份产物，也不写一份后缀为空的怪文件。
    fn should_write(&self, recorder: &ResultRecorder) -> bool {
        self.spec().is_some_and(|spec| spec.gate.allows(recorder))
    }
}

/// 本族命令处理函数的统一签名：`(参数对象, 结果记账器, 落盘根) -> 响应文本`。
pub(crate) type Handler = fn(&Value, &mut ResultRecorder, &Path) -> String;

/// `showSimulationResult` 的表内 handler：协议参数整体忽略，调 [`show_simulation_result`]。
fn show_simulation_result_handler(
    _params: &Value,
    recorder: &mut ResultRecorder,
    result_dir: &Path,
) -> String {
    show_simulation_result(recorder, result_dir)
}

/// 本族**命令表**：`命令名 → 处理函数`（第 9 族只含 1 条命令），[`dispatch`] 的唯一分派来源（单命令分派表）。
pub(crate) const COMMANDS: &[(&str, Handler)] = &[
    ("showSimulationResult", show_simulation_result_handler),
];

/// 结果族协议入口（第 9 族，只含 1 条命令）：查 [`COMMANDS`] 表，命中则调该条 handler。
///
/// 认领 `showSimulationResult` ⇒ `Some(成功串)`；其余命令一律 `None`
/// （交回 `server::dispatch` 的既有兜底串）。
///
/// `_params` 是**协议参数对象，整体忽略**：原版的 `case "showSimulationResult"` 直接调
/// 无参函数（`ClientRequest.java:213-214`），任何键（含 `path` / `dir`）都不参与落盘位置
/// —— 这是威胁模型 R3 的结构保证，不是「读了但不用」。
pub fn dispatch(
    func: &str,
    _params: &Value,
    recorder: &mut ResultRecorder,
    result_dir: &Path,
) -> Option<String> {
    let (_, handler) = COMMANDS.iter().find(|(name, _)| *name == func)?;
    Some(handler(_params, recorder, result_dir))
}

/// 命令本体：把各结果文件各落一份，然后回成功串。
///
/// **本函数不认识任何具体文件种类**（表驱动策略 / AC2）：写哪几份、按什么顺序，由
/// [`ALL_KINDS`] 的定长顺序给出；某一份该不该写，由种类自己的
/// [`ResultFileKind::should_write`] 给出 ⇒ 加第三类文件不必改这里。
///
/// 多次落盘**各自独立容错**（`spec.md` §4.7）：一份失败不影响另一份，也不用 `?` 串联
/// —— 任何 `?` 都会把错误漏出命令边界（那就是 R1 的违例形态）。
///
/// **空数据语义**（`spec.md` §4.6，本实现按此口径只恒写队列文件这一份）：队列**恒写**（可以只有表头），
/// 轨迹**没有任何采样时不建文件**。这不是「省一次 IO」，而是把「`clear()` 不清轨迹表
/// 导致重启后写出上一局旧数据」的泄漏**结构性地**变成不可观测：表为空 ⇒ 没有文件可写。
/// 该判据住在 [`WriteGate`]（种类自己的策略），不再是本函数里的一个 `if`。
///
/// 返回值恒为 [`SUCCESS_TEXT`]：这是 R1 的直接实现（写盘失败仍回成功串），
/// 也是「失败串不可达」的结构原因（本函数没有任何 early return 分支）。
fn show_simulation_result(recorder: &ResultRecorder, result_dir: &Path) -> String {
    let _ = export_results_internal(recorder, result_dir);
    SUCCESS_TEXT.to_string()
}

/// 导出当前记账并返回真实回执（GUI 回执来源）：一次遍历各类文件，成功入 `files`、
/// 失败入 `failures`；与 socket 写盘共用 [`write_result_file_result`]，不改 R1 协议语义。
pub fn export_results_with_receipt(
    recorder: &ResultRecorder,
    result_dir: &Path,
) -> ExportReceipt {
    export_results_internal(recorder, result_dir)
}

fn export_results_internal(recorder: &ResultRecorder, result_dir: &Path) -> ExportReceipt {
    write_results(recorder, |kind| {
        write_result_file_result(kind, recorder, result_dir, now_millis())
    })
}

/// 按 [`ALL_KINDS`] 顺序导出并逐项独立容错：失败只记 stderr 并写入回执 `failures`，
/// 不阻断其余文件，也不把错误漏出协议命令边界。
fn write_results(
    recorder: &ResultRecorder,
    mut write_one: impl FnMut(ResultFileKind) -> Result<PathBuf, String>,
) -> ExportReceipt {
    let mut receipt = ExportReceipt::default();
    for kind in ALL_KINDS {
        if !kind.should_write(recorder) {
            continue;
        }
        match write_one(kind) {
            Ok(path) => receipt.files.push(path),
            Err(err) => {
                eprintln!("[liikesim-rs] {err}");
                receipt.failures.push(err);
            }
        }
    }
    receipt
}

/// 常量命令 `showSimulationResult` 的无 `Option` 入口：与表内 handler 走同一 [`show_simulation_result`]。
///
/// 命令名是编译期常量且已注册，故不暴露「未认领」分支；`SimRound::export_results` 用此入口。
pub(crate) fn show_simulation_result_output(
    recorder: &mut ResultRecorder,
    result_dir: &Path,
) -> String {
    show_simulation_result(recorder, result_dir)
}

/// 把一份结果文件写到 `dir` 下；返回真实路径或失败原因（不 panic、不向上传播协议错误）。
///
/// 错误处理口径（R1/R2，`spec.md` §4.7）：
/// - 建目录 / 创建 / 写入失败 ⇒ 由调用方记 stderr（原版是 `e.printStackTrace()`）或写入
///   [`ExportReceipt::failures`]，不 panic。
/// - 文件名以 `create_new` 原子占位：已存在的同名结果文件只被跳过，绝不以截断方式打开；
///   并发写者撞到同一毫秒戳时由文件系统仲裁，各得独立文件。
fn write_result_file_result(
    kind: ResultFileKind,
    recorder: &ResultRecorder,
    dir: &Path,
    base_ms: u128,
) -> Result<PathBuf, String> {
    if let Err(e) = std::fs::create_dir_all(dir) {
        return Err(format!("结果目录不可用（{}）：{e}", dir.display()));
    }
    let (mut file, path) = create_fresh_result_file(dir, kind, base_ms)?;
    write_result_text(kind, recorder, &mut file)?;
    Ok(path)
}

/// 往已打开的结果文件写入本类全文；失败只返回错误串（由调用方记 stderr 并回 `None`）。
fn write_result_text(
    kind: ResultFileKind,
    recorder: &ResultRecorder,
    file: &mut File,
) -> Result<(), String> {
    kind.write_to(recorder, file)
        .map_err(|err| format!("写{}结果文件失败：{err}", kind.label()))
}

/// 从 `base_ms` 起按毫秒戳递增，以 `create_new` 原子创建一份新结果文件并返回句柄与路径。
///
/// 为什么必须原子占位：原版靠 HSSF 写盘的百毫秒级耗时天然错开同名（实测同一对文件相差
/// 412 ms，见 `evidence/orig_show_result_probe.json`）；本实现写盘是微秒级，不做占位就直接
/// 创建会在检查与创建之间被其它写者抢占或截断既有旧结果。文件名形态不变（仍 13 位毫秒戳 +
/// 后缀 ⇒ 客户端脚本的匹配规则不受影响），不引入随机源。`AlreadyExists`（同名文件或目录）
/// ⇔ 让到下一个毫秒戳，不设固定回落名；只有其它 IO 错误才立即失败。
fn create_fresh_result_file(
    dir: &Path,
    kind: ResultFileKind,
    base_ms: u128,
) -> Result<(File, PathBuf), String> {
    let mut bump: u128 = 0;
    loop {
        let stamp = base_ms
            .checked_add(bump)
            .ok_or_else(|| format!("{}结果文件名毫秒戳溢出", kind.label()))?;
        let path = dir.join(format!("{stamp}{}", kind.suffix()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((file, path)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => bump += 1,
            Err(err) => return Err(format!("创建{}结果文件失败：{err}", kind.label())),
        }
    }
}

/// 当前 Unix 毫秒时间戳（`System.currentTimeMillis()` 同义）。
///
/// **每份文件各取一次**（原版实测同一次调用两个文件名相差 412 ms ⇒ 两者允许不同，
/// `spec.md` §4.6）。系统时钟早于 Unix 纪元时回 0（`unwrap_or(0)` 不会 panic，
/// 也不产生 `?`/`unwrap` 这类违反 R2 的写法）。
fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[cfg(test)]
pub(crate) mod test_support {
    //! 测试专用的临时落盘目录。
    //!
    //! 存在的唯一理由：本批所有落盘断言都必须在**注入目录**里证伪，
    //! **绝不**往生产的 `C:\simfiles\` 写测试垃圾，也不新增 `tempfile` 依赖
    //! （零新增依赖硬门）。

    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};


    /// 进程内自增序号：多用例、多线程同时建目录也不会撞名。
    static SEQ: AtomicU64 = AtomicU64::new(0);

    /// 一次性临时目录：`new()` 建目录，`Drop` 递归删除。
    ///
    /// 放在 `%TEMP%` 下（`std::env::temp_dir()`），与本仓的 `runs/`、`C:\simfiles\` 都无关。
    pub(crate) struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        /// 建一个带 `tag` 前缀的临时目录（残留同名目录先删掉，保证用例起点干净）。
        pub(crate) fn new(tag: &str) -> Self {
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "liikesim-t801-03-{tag}-{}-{seq}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("建临时目录失败（%TEMP% 不可写？）");
            TempDir { path }
        }

        /// 目录路径（落盘目标）。
        pub(crate) fn path(&self) -> &Path {
            &self.path
        }

        /// 目录里**文件**的名字（升序）。目录本身不存在时回空表（写失败路径的观察口）。
        pub(crate) fn file_names(&self) -> Vec<String> {
            let mut names: Vec<String> = match std::fs::read_dir(&self.path) {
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
    }

    /// 清理失败时**必须**报到 stderr（不得静默吞掉）。
    ///
    /// 本仓禁止 `except: pass` 式静默吞错，Rust 的对应物就是 `let _ =`：子目录上千时
    /// `remove_dir_all` 会失败，旧写法把失败连路径一起丢掉 ⇒ `%TEMP%` 里悄悄累积
    /// `liikesim-t801-03-*` 残留（实测存量 19 个），而残留抬高「建占位目录」的耗时 ⇒
    /// 反过来**放大** [`create_failure_still_returns_success_and_writes_no_queue_file`]
    /// 撞上长调度的概率（这是本用例概率性的总根源）。
    ///
    /// 通道与生产段的 IO 失败一致：一行 stderr（含路径与 error），不 panic、不传播 ——
    /// `Drop` 里 panic 会在 unwind 中直接 abort。可失败注入见
    /// `temp_dir_drop_reports_cleanup_failure`。
    impl Drop for TempDir {
        fn drop(&mut self) {
            if let Err(e) = std::fs::remove_dir_all(&self.path) {
                eprintln!(
                    "[result_api-test] 临时目录清理失败（{}）：{e}",
                    self.path.display()
                );
            }
        }
    }

    /// 文件名是否形如 `<13 位毫秒戳><suffix>`（AC3 的命名形态判据）。
    ///
    /// 不用正则库（零新增依赖）：13 位 ASCII 数字 + 精确后缀，逐字节判即可。
    pub(crate) fn is_millis_name(name: &str, suffix: &str) -> bool {
        match name.strip_suffix(suffix) {
            Some(stem) => stem.len() == 13 && stem.bytes().all(|b| b.is_ascii_digit()),
            None => false,
        }
    }

}

#[cfg(test)]
mod tests {
    use super::test_support::{is_millis_name, TempDir};
    use super::*;
    use crate::result::{ResultRecorder, TrajectorySample, CRLF, QUEUE_HEADER, TRAJECTORY_HEADER};
    use serde_json::json;

    /// 测试专用：`write_result_file_result` 的 `Option` 包装（只在测试模块内，不进生产段扫描面）。
    fn write_result_file_from(
        kind: ResultFileKind,
        recorder: &ResultRecorder,
        dir: &Path,
        base_ms: u128,
    ) -> Option<PathBuf> {
        match write_result_file_result(kind, recorder, dir, base_ms) {
            Ok(path) => Some(path),
            Err(err) => {
                eprintln!("[liikesim-rs] {err}");
                None
            }
        }
    }

    /// 期望的成功串**字面量**（独立来源：`socket/ClientRequest.java:1513` 的 `\uXXXX` 串）。
    ///
    /// 刻意**不**在每个断言里引用 [`SUCCESS_TEXT`]：拿被测常量当期望值就是「改一个字两边
    /// 一起变」的恒真写法。本模块自己的突变实验①曾经都已实测过这一点 —— 早期版本用
    /// `assert_eq!(resp, SUCCESS_TEXT)`，把常量改成「成攻」后那条断言**照样绿**，
    /// 只有拿字面量比较的断言才红。故此处留一份字面量副本作为独立期望源。
    const WANT_SUCCESS: &str = "显示仿真结果成功";

    /// 调一次本族入口并返回（响应串, 目录里当前的文件名）。
    ///
    /// 文件清单复用 [`TempDir::file_names`]（测试侧唯一实现点），不在这里再抄一份 `read_dir`。
    fn call(rec: &mut ResultRecorder, dir: &TempDir, params: &Value) -> (String, Vec<String>) {
        let resp = dispatch("showSimulationResult", params, rec, dir.path())
            .expect("本族必须认领该命令");
        (resp, dir.file_names())
    }

    /// 放一条轨迹采样：自当前这版落盘实现起「无采样不建轨迹文件」（`spec.md` §4.6），
    /// 故凡是要断言「一次调用 2 个文件」的用例都必须先有采样，否则只有队列文件。
    fn seed_trajectory(rec: &mut ResultRecorder) {
        rec.push_trajectory(
            "1_11_1",
            TrajectorySample {
                sim_time: 11.0,
                x: 2615.0041627524874,
                y: 1980.045829831799,
                z: 0.0,
                radian: -0.004922772450190918,
                speed: 28.828125,
            },
        );
    }

    /// AC3：一次调用在目标目录**恰好新增 2 个文件**，名字形如
    /// `<13 位毫秒戳>-simQueue.csv` / `<13 位毫秒戳>-simTrajectory.csv`，且两文件非空；
    /// 写盘顺序仍是**队列在前、轨迹在后**。
    ///
    /// 期望值的独立来源：反编译源 `SimResultUtilsV3.java:616` / `:165` 的文件名拼法
    /// （`path + currentTimeMillis() + "-simQueue.csv"`），以及原版实测产物
    /// `1796470440285-simQueue.csv` / `1796470440697-simTrajectory.csv`。
    ///
    /// 可失败性：文件名不带时间戳（固定名）⇒ 命名形态断言红；只写一个文件 ⇒ 计数红；
    /// 写空文件 ⇒ 非空断言红；写盘顺序表反成 `[Trajectory, Queue]` ⇒ 末尾的位置断言红
    /// （实测 MUT5，`evidence/04.md`）。
    #[test]
    fn one_call_creates_exactly_two_correctly_named_non_empty_files() {
        let tmp = TempDir::new("ac3");
        let mut rec = ResultRecorder::default();
        seed_trajectory(&mut rec);
        let (resp, names) = call(&mut rec, &tmp, &json!({}));

        assert_eq!(resp, WANT_SUCCESS, "成功串必须逐字");
        assert_eq!(names.len(), 2, "一次调用必须新增恰好 2 个文件，实际 {names:?}");

        let (queue, traj): (Vec<&String>, Vec<&String>) =
            names.iter().partition(|n| n.ends_with("-simQueue.csv"));
        assert_eq!(queue.len(), 1, "必须恰好 1 个队列文件：{names:?}");
        assert_eq!(traj.len(), 1, "必须恰好 1 个轨迹文件：{names:?}");
        assert!(
            is_millis_name(queue[0], "-simQueue.csv"),
            "队列文件名必须是 13 位毫秒戳 + -simQueue.csv，实际 {queue:?}"
        );
        assert!(
            is_millis_name(traj[0], "-simTrajectory.csv"),
            "轨迹文件名必须是 13 位毫秒戳 + -simTrajectory.csv，实际 {traj:?}"
        );

        for name in [queue[0], traj[0]] {
            let len = std::fs::metadata(tmp.path().join(name)).expect("stat").len();
            assert!(len > 0, "{name} 不得是空文件");
        }

        // 写盘顺序（队列在前、轨迹在后）**没法从产物反推**：两个文件落在同一目录、后缀不同，
        // 只有毫秒戳的先后可能体现它，而同一毫秒内先后相等 ⇒ 只能直接锁顺序表（表驱动策略 / AC3）。
        // 只锁相对位置、不锁全长：将来加第三类文件时这条不会假红。
        let queue_pos = ALL_KINDS
            .iter()
            .position(|k| *k == ResultFileKind::Queue)
            .expect("ALL_KINDS 必须登记队列文件");
        let traj_pos = ALL_KINDS
            .iter()
            .position(|k| *k == ResultFileKind::Trajectory)
            .expect("ALL_KINDS 必须登记轨迹文件");
        assert!(
            queue_pos < traj_pos,
            "写盘顺序契约：队列必须在轨迹之前（实际位置队列 {queue_pos} / 轨迹 {traj_pos}）"
        );
    }

    /// AC4（字节级）：两份文件的**真实字节**等于「表头 + 数据行（若有）+ `0x0D 0x0A`」。
    ///
    /// 与 `result.rs` 的同名断言分工：那条锁字符串层（容器产出），这条锁**写盘层**
    /// （文件里到底落了什么字节）—— 中间任何一步（编码、换行转换、多写一行、
    /// 把 CRLF 换成 LF）都能被它抓到。轨迹侧的期望行是原版实测首行的**字面量**
    /// （`evidence/orig_show_result_probe.json` 的 `head_text[1]`），不是实现重算。
    ///
    /// 可失败性：写盘时用 `\n`（`writeln!` 在 Rust 里就是 `\n`）⇒ 字节断言红；
    /// 表头改一个字 ⇒ 红；文件末尾多一个空行 ⇒ 红；行里少一列 ⇒ 红。
    #[test]
    fn on_disk_bytes_are_header_plus_crlf_for_both_files() {
        let tmp = TempDir::new("ac4");
        let mut rec = ResultRecorder::default();
        seed_trajectory(&mut rec);
        let _ = call(&mut rec, &tmp, &json!({}));

        let mut want_queue = QUEUE_HEADER.as_bytes().to_vec();
        want_queue.extend_from_slice(&[0x0D, 0x0A]);
        let want_traj_text = concat!(
            "simTime,vehicleId,x,y,z,radian,speed\r\n",
            "11.0,1_11_1,2615.0041627524874,1980.045829831799,0.0,-0.004922772450190918,28.828125\r\n",
        );
        let want_traj = want_traj_text.as_bytes().to_vec();
        assert!(
            want_traj.starts_with(TRAJECTORY_HEADER.as_bytes()),
            "期望字节必须以逐字表头开头（防期望值写错后恒真）"
        );

        let queue_name = tmp
            .file_names()
            .into_iter()
            .find(|n| n.ends_with("-simQueue.csv"))
            .expect("必须写出队列文件");
        let traj_name = tmp
            .file_names()
            .into_iter()
            .find(|n| n.ends_with("-simTrajectory.csv"))
            .expect("必须写出轨迹文件");

        assert_eq!(
            std::fs::read(tmp.path().join(&queue_name)).expect("读队列文件"),
            want_queue,
            "队列文件字节必须恰好 == `{QUEUE_HEADER}` + CRLF"
        );
        assert_eq!(
            std::fs::read(tmp.path().join(&traj_name)).expect("读轨迹文件"),
            want_traj,
            "轨迹文件字节必须恰好 == 表头 + 实测首行 + CRLF"
        );
    }

    /// AC5：连续两次调用 ⇒ 累计 **4** 个文件、**4** 个名字互不相同，
    /// 且第一次的两个文件在第二次之后**字节不变**（不覆盖）。
    ///
    /// 可失败性：固定文件名（不取毫秒戳、也不让位）⇒ 累计仍 2 个 ⇒ 红；
    /// 第二次写到同一路径（覆盖）⇒ 文件名集合去重后 2 个 / 首次内容变化 ⇒ 红。
    #[test]
    fn two_calls_produce_four_distinct_names_and_never_overwrite() {
        let tmp = TempDir::new("ac5");
        let mut rec = ResultRecorder::default();
        seed_trajectory(&mut rec);

        let (r1, first) = call(&mut rec, &tmp, &json!({}));
        assert_eq!(r1, WANT_SUCCESS);
        assert_eq!(first.len(), 2);
        let first_bytes: Vec<Vec<u8>> = first
            .iter()
            .map(|n| std::fs::read(tmp.path().join(n)).expect("读首份文件"))
            .collect();

        let (r2, second) = call(&mut rec, &tmp, &json!({}));
        assert_eq!(r2, WANT_SUCCESS);

        assert_eq!(second.len(), 4, "两次调用必须累计 4 个文件，实际 {second:?}");
        let mut unique = second.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 4, "4 个文件名必须互不相同，实际 {second:?}");
        for name in &first {
            assert!(second.contains(name), "首份文件不得消失：{name}");
        }

        // 前一份**字节不变**（含尺寸）：覆盖写会让队列/轨迹文件的内容与原内容重合（表头相同），
        // 故这里同时锁「路径仍在」与「内容逐字节相同」——配合上面的 4 个不同名字，
        // 「同毫秒撞名后覆盖」这种实现会被名字去重计数直接判红。
        for (name, before) in first.iter().zip(first_bytes) {
            let after = std::fs::read(tmp.path().join(name)).expect("复读首份文件");
            assert_eq!(after, before, "第一次调用写下的 {name} 在第二次调用后字节必须不变");
        }
    }

    /// AC6（威胁模型 R3）：协议参数里塞任何路径键，写入位置都**不变**。
    ///
    /// 五个变体 = `spec.md` §4.1 的「参数对象整体忽略」：含 `path` 键、含 `dir` 键、
    /// `null`、数组、裸字符串。每次调用都必须在**构造期注入的目录**里新增 2 个文件，
    /// 且响应串逐字相同。
    ///
    /// 可失败性：从参数里读路径（`params.get("path")`）⇒ 文件落到别处、注入目录计数不增 ⇒ 红；
    /// 参数非法时报错/panic ⇒ 响应串断言红。
    #[test]
    fn client_params_never_change_where_files_land() {
        let tmp = TempDir::new("ac6");
        let mut rec = ResultRecorder::default();
        seed_trajectory(&mut rec);

        let variants = [
            json!({"path": "D:\\tmp"}),
            json!({"dir": ".."}),
            Value::Null,
            json!([]),
            json!("x"),
        ];
        for (i, params) in variants.iter().enumerate() {
            let (resp, names) = call(&mut rec, &tmp, params);
            assert_eq!(resp, WANT_SUCCESS, "参数 {params} 下的响应串必须与大成功串一致");
            assert_eq!(
                names.len(),
                2 * (i + 1),
                "第 {} 次调用后注入目录必须累计 {} 个文件（参数 {params} 不得改变落盘位置），实际 {names:?}",
                i + 1,
                2 * (i + 1)
            );
            for name in &names {
                assert!(
                    is_millis_name(name, "-simQueue.csv") || is_millis_name(name, "-simTrajectory.csv"),
                    "落盘文件名形态必须恒定，实际 {name}"
                );
            }
        }
    }

    /// AC7（威胁模型 R1/R2）：目标目录**不可用**时命令仍回成功串、不自增状态、
    /// 下一次（目录可用后）照常工作。
    ///
    /// 构造：把注入目录设成「父路径是一个普通文件」的非法路径（`blocker.txt/sub`）
    /// ⇒ `create_dir_all` 必然失败（Windows 上是 `NotADirectory`）。
    ///
    /// 断言四件事：
    /// 1. 两次调用**都**回逐字成功串（写失败不改变返回值）；
    /// 2. 没有 panic（能走到断言就说明没崩，进程也没退出）；
    /// 3. 上一次失败**没有留下**不可恢复的句柄/锁 —— 换成合法目录后第三次调用能正常写出 2 个文件；
    /// 4. 那个 blocker 文件本身不被破坏（没被当成目录用、也没被覆盖）。
    ///
    /// 可失败性：落盘错误用 `?`/`unwrap()` 往上传 ⇒ 本次测试 panic（红）；
    /// 失败后残留打开的句柄致后续写入失败 ⇒ 第 3 条红。
    #[test]
    fn unwritable_target_still_returns_success_and_recovers_afterwards() {
        let tmp = TempDir::new("ac7");
        let blocker = tmp.path().join("blocker.txt");
        std::fs::write(&blocker, b"not a directory").expect("写 blocker 文件");
        let bad_dir = blocker.join("sub");
        assert!(!bad_dir.exists(), "前提：非法目录此时不存在");

        let mut rec = ResultRecorder::default();
        seed_trajectory(&mut rec);
        let first = dispatch("showSimulationResult", &json!({}), &mut rec, &bad_dir)
            .expect("本族必须认领该命令");
        assert_eq!(first, WANT_SUCCESS, "写盘失败仍必须回成功串（R1）");
        let second = dispatch("showSimulationResult", &json!({}), &mut rec, &bad_dir)
            .expect("本族必须认领该命令");
        assert_eq!(second, WANT_SUCCESS, "第二次调用仍必须回同一成功串（无残留句柄/锁）");

        assert_eq!(
            std::fs::read(&blocker).expect("blocker 必须仍在"),
            b"not a directory",
            "作为父路径的普通文件不得被覆盖或改写"
        );
        assert!(!bad_dir.exists(), "非法目录不得被凭空创建");

        // 恢复：换成合法目录后照常写出（证明上面两次失败没有污染任何状态）
        let good = tmp.path().join("good");
        let third = dispatch("showSimulationResult", &json!({}), &mut rec, &good)
            .expect("本族必须认领该命令");
        assert_eq!(third, WANT_SUCCESS);
        assert_eq!(
            std::fs::read_dir(&good).expect("合法目录必须存在").count(),
            2,
            "失败之后换到合法目录必须仍能写出 2 个文件"
        );
    }

    /// 占满 t..=t+1000 的同类文件：旧内容逐字节不变，新产物落到下一个空闲毫秒戳且内容独立。
    #[test]
    fn occupied_t_to_t_plus_1000_never_overwrites_old_files() {
        let tmp = TempDir::new("occupied-1001");
        let base: u128 = 1_700_000_000_000;
        for bump in 0..=1000u128 {
            let name = format!("{}{}", base + bump, ResultFileKind::Queue.suffix());
            std::fs::write(tmp.path().join(name), format!("old-{bump}")).expect("预置占位文件");
        }
        let before = tmp.file_names();
        let rec = ResultRecorder::default();
        let path = write_result_file_from(ResultFileKind::Queue, &rec, tmp.path(), base)
            .expect("占满窗口后仍必须成功写出下一份结果文件");
        assert_eq!(
            path.file_name().and_then(|n| n.to_str()),
            Some(format!("{}-simQueue.csv", base + 1001).as_str()),
            "新产物必须让位到 t+1001，不得覆盖或回落固定名"
        );
        for bump in 0..=1000u128 {
            let name = format!("{}{}", base + bump, "-simQueue.csv");
            assert_eq!(
                std::fs::read_to_string(tmp.path().join(&name)).unwrap(),
                format!("old-{bump}"),
                "既有文件 {name} 的原字节不得变化"
            );
        }
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            rec.queue_csv_text(),
            "新产物内容必须来自本次调用"
        );
        assert_eq!(tmp.file_names().len(), before.len() + 1);
    }

    /// 并发多写者争用同一基准毫秒：各自独占不同文件，互不覆盖，旧内容不变。
    #[test]
    fn concurrent_writers_get_distinct_files_and_keep_old_contents() {
        use std::sync::{Arc, Barrier};
        let tmp = TempDir::new("concurrent-writers");
        let base: u128 = 1_700_000_000_000;
        for bump in 0..32u128 {
            std::fs::write(
                tmp.path()
                    .join(format!("{}{}", base + bump, "-simTrajectory.csv")),
                format!("sentinel-{bump}"),
            )
            .unwrap();
        }
        let dir = Arc::new(tmp.path().to_path_buf());
        let barrier = Arc::new(Barrier::new(8));
        let mut handles = Vec::new();
        for writer in 0..8u32 {
            let dir = Arc::clone(&dir);
            let barrier = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                let mut rec = ResultRecorder::default();
                seed_trajectory(&mut rec);
                rec.push_trajectory(
                    &format!("1_{writer}_1"),
                    TrajectorySample {
                        sim_time: 12.0 + writer as f32,
                        x: writer as f64,
                        y: 0.0,
                        z: 0.0,
                        radian: 0.0,
                        speed: 10.0 + writer as f32,
                    },
                );
                barrier.wait();
                let expected = rec.trajectory_csv_text();
                let path = write_result_file_from(ResultFileKind::Trajectory, &rec, &dir, base)
                    .expect("并发写者也必须成功写出独立产物");
                (path, expected)
            }));
        }
        let mut paths = Vec::new();
        for handle in handles {
            let (path, expected) = handle.join().expect("写者线程不得 panic");
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                expected,
                "产物内容必须属于本写者"
            );
            paths.push(path);
        }
        let mut names: Vec<String> = paths
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 8, "8 个并发写者必须各得独立文件名：{names:?}");
        for name in &names {
            assert!(is_millis_name(name, "-simTrajectory.csv"), "{name}");
            let stamp: u128 = name
                .strip_suffix("-simTrajectory.csv")
                .and_then(|stem| stem.parse().ok())
                .unwrap();
            assert!(stamp >= base + 32, "已占用窗口不得被分配：{name}");
        }
        for bump in 0..32u128 {
            let name = format!("{}{}", base + bump, "-simTrajectory.csv");
            assert_eq!(
                std::fs::read_to_string(tmp.path().join(&name)).unwrap(),
                format!("sentinel-{bump}"),
                "既有文件 {name} 的原字节不得变化"
            );
        }
    }

    /// 既有同名条目（含目录与被锁文件）由 `create_new` 跳过，绝不打开或截断；
    /// 写入失败分支单独经 [`write_result_text`] 注入验证（锁定句柄只挡写入，不挡占位）。
    #[cfg(windows)]
    #[test]
    fn write_result_text_reports_locked_handle_failure() {
        let tmp = TempDir::new("locked-write");
        let anchor = tmp.path().join("locked-anchor");
        let holder = File::create(&anchor).expect("建锚文件");
        holder
            .lock()
            .expect("File::lock 失败（std < 1.89 或平台不支持？）");
        let mut probe = File::create(&anchor).expect("锁定文件仍可打开（截断空文件）");
        let rec = ResultRecorder::default();
        let err = write_result_text(ResultFileKind::Queue, &rec, &mut probe)
            .expect_err("被锁区写入必须失败（锁没生效 ⇒ 本用例测不到写失败分支）");
        assert!(err.contains("写队列结果文件失败"), "{err}");
        assert!(
            write_result_file_from(ResultFileKind::Queue, &rec, tmp.path(), 1_700_000_000_000)
                .is_some(),
            "写失败分支不影响后续新的结果文件落盘"
        );
        assert!(
            std::fs::read_dir(tmp.path())
                .unwrap()
                .filter_map(|entry| entry.ok())
                .any(|entry| entry.file_name().to_string_lossy().ends_with("-simQueue.csv")),
            "后续落盘必须产出独立结果文件"
        );
    }

    /// 导出回执只列本次写成的文件：创建后写失败的残件与并发新增的无关 CSV 都不进
    /// `files`，失败原因进 `failures`；正常导出两份文件都有真实路径。
    #[test]
    fn export_receipt_lists_only_files_written_this_call_and_reports_write_failure() {
        let tmp = TempDir::new("receipt-partial");
        let mut rec = ResultRecorder::default();
        seed_trajectory(&mut rec);
        let base: u128 = 1_700_000_000_000;
        let unrelated = tmp.path().join("concurrent-unrelated.csv");
        std::fs::write(&unrelated, b"other-writer").unwrap();
        let receipt = write_results(&rec, |kind| match kind {
            ResultFileKind::Queue => {
                std::fs::write(tmp.path().join("concurrent-new.csv"), b"other").unwrap();
                write_result_file_result(kind, &rec, tmp.path(), base)
            }
            ResultFileKind::Trajectory => {
                // 模拟创建成功后写失败：残缺文件已落盘，但本次写入失败。
                let (_, _path) = create_fresh_result_file(tmp.path(), kind, base + 10)?;
                Err(format!("写{}结果文件失败：模拟磁盘错误", kind.label()))
            }
        });
        assert_eq!(receipt.files.len(), 1, "只列本次写成的文件：{:?}", receipt.files);
        assert!(receipt.files[0]
            .to_string_lossy()
            .ends_with("-simQueue.csv"));
        assert!(
            !receipt
                .files
                .iter()
                .any(|path| path.to_string_lossy().ends_with("-simTrajectory.csv")),
            "创建后写失败的文件不得进回执"
        );
        assert!(!receipt.files.contains(&unrelated));
        assert_eq!(
            receipt.failures,
            vec!["写轨迹结果文件失败：模拟磁盘错误".to_string()]
        );
        assert_eq!(
            std::fs::read(tmp.path().join("concurrent-new.csv")).unwrap(),
            b"other",
            "并发新增的无关 CSV 不被本次导出改动"
        );
        assert!(std::fs::read_dir(tmp.path())
            .unwrap()
            .filter_map(Result::ok)
            .any(|entry| entry
                .file_name()
                .to_string_lossy()
                .ends_with("-simTrajectory.csv")));

        let ok = export_results_with_receipt(&rec, tmp.path());
        assert_eq!(ok.files.len(), 2, "正常导出回执列队列+轨迹：{:?}", ok.files);
        assert!(ok.failures.is_empty());
        assert!(ok.files.iter().all(|path| path.is_file()));
    }

    /// 写盘失败时 socket 仍回逐字成功串（R1），回执报告失败且不列文件。
    #[test]
    fn export_receipt_reports_failure_while_socket_keeps_r1_success_text() {
        let tmp = TempDir::new("receipt-blocked");
        let blocker = tmp.path().join("blocker.txt");
        std::fs::write(&blocker, b"not a directory").unwrap();
        let bad_dir = blocker.join("sub");
        let mut rec = ResultRecorder::default();
        seed_trajectory(&mut rec);
        let receipt = export_results_with_receipt(&rec, &bad_dir);
        assert!(receipt.files.is_empty());
        assert_eq!(receipt.failures.len(), 2, "{:?}", receipt.failures);
        let resp = dispatch("showSimulationResult", &json!({}), &mut rec, &bad_dir)
            .expect("本族必须认领该命令");
        assert_eq!(resp, WANT_SUCCESS, "写盘失败仍必须回逐字成功串（R1）");
        assert_eq!(std::fs::read(&blocker).unwrap(), b"not a directory");
    }

    /// 写盘路径必须被扫描覆盖的生产函数（**完整函数名**，含 `(`）。
    ///
    /// 曾用 `prod.contains("fn write_result_file")` 会被 `write_result_file_result` 误满足；
    /// 且测试辅助函数插在生产函数之间时，`split("#[cfg(test)]")` 会把后面的函数切出扫描面。
    const WRITE_PATH_FUNCTIONS: [&str; 4] = [
        "write_result_file_result",
        "write_result_text",
        "create_fresh_result_file",
        "now_millis",
    ];

    /// 写盘路径扫描判据：按**完整函数名**确认生产段覆盖，再查会 panic 的 `.unwrap()` / `.expect(`。
    ///
    /// 输入是 `code_only` 掩码后的源码（注释与字符串已掩成空格 ⇒ 注释里提到 `.unwrap()` 不会假红，
    /// 注释里写 `#[cfg(test)]` 也不会把切分点提前）。返回空 `Err` 列表之外的违规描述。
    fn write_path_violations(code: &str) -> Result<(), Vec<String>> {
        let prod = code
            .split("#[cfg(test)]")
            .next()
            .expect("split 至少返回一段");
        let mut problems = Vec::new();
        for name in WRITE_PATH_FUNCTIONS {
            let needle = format!("fn {name}(");
            if !prod.contains(&needle) {
                problems.push(format!("生产段缺少完整函数 {needle}（扫描面被截断或函数已改名）"));
            }
        }
        for needle in [".unwrap()", ".expect("] {
            if let Some(offset) = prod.find(needle) {
                let line = prod[..offset].lines().count();
                problems.push(format!(
                    "落盘路径生产段第 {line} 行出现 {needle}（威胁模型 R2：IO 错误不得 panic）"
                ));
            }
        }
        if problems.is_empty() { Ok(()) } else { Err(problems) }
    }

    /// 变异装置：在掩码源码里找到**唯一** `fn <name>(`，把 `.unwrap()` 注入其函数体开头。
    ///
    /// 找不到函数定义、或同名出现多次时返回 `None` —— 测试据此显式失败，避免变异空跑假绿。
    fn mutate_function_with_unwrap(code: &str, name: &str) -> Option<String> {
        let needle = format!("fn {name}(");
        let start = code.find(&needle)?;
        if code[start + needle.len()..].contains(&needle) {
            return None;
        }
        let open = start + code[start..].find('{')?;
        let mut mutated = String::with_capacity(code.len() + 36);
        mutated.push_str(&code[..=open]);
        mutated.push_str(" let _probe = Some(1u8).unwrap();");
        mutated.push_str(&code[open + 1..]);
        Some(mutated)
    }

    /// AC7（评审项的机器佐证 / R2）：落盘路径上**不得**出现会 panic 的错误处理写法。
    ///
    /// 口径（刻意收窄，避免恒真）：只查 `#[cfg(test)]` 之前的**生产段**，且按**完整函数名**
    /// 确认四个落盘函数都在扫描面内（`fn write_result_file(` 不会误中 `write_result_file_result(`）；
    /// needle 取 `.unwrap()` / `.expect(` 这两个**会 panic** 的形态（`unwrap_or(...)` 不在范围内）。
    /// 扫描前先经 `src_scan::code_only` 掩掉注释与字符串。
    ///
    /// 可失败性由内置变异自证：逐个给四个生产函数注入 `.unwrap()` 必须报警，覆盖被截断也必须报警。
    #[test]
    fn write_path_contains_no_panicking_error_handling() {
        let code = crate::src_scan::code_only(include_str!("result_api.rs"));
        assert_eq!(
            write_path_violations(&code),
            Ok(()),
            "当前落盘路径必须零 panic 写法且完整函数名全覆盖"
        );

        // 变异自证：四个生产函数逐个注入 `.unwrap()` ⇒ 必须报警且不破坏函数名覆盖。
        for name in WRITE_PATH_FUNCTIONS {
            let mutated = mutate_function_with_unwrap(&code, name)
                .unwrap_or_else(|| panic!("变异装置失效：找不到唯一函数 {name}"));
            let problems = write_path_violations(&mutated)
                .expect_err("注入 .unwrap() 后扫描门禁必须报警");
            assert!(
                problems.iter().any(|p| p.contains(".unwrap()")),
                "{name} 变异报警缺少 .unwrap() 定位：{problems:?}"
            );
            assert!(
                !problems.iter().any(|p| p.contains("缺少完整函数")),
                "{name} 变异不得破坏函数名覆盖：{problems:?}"
            );
        }

        // 反例：测试标记提前（等价于旧版测试辅助函数卡在生产段中间）⇒ 覆盖检查必须点名缺失函数。
        let cut = format!("#[cfg(test)]\n{code}");
        let problems = write_path_violations(&cut).expect_err("测试标记提前必须让覆盖检查报警");
        assert_eq!(
            problems.iter().filter(|p| p.contains("缺少完整函数")).count(),
            WRITE_PATH_FUNCTIONS.len(),
            "四个完整函数名都必须被覆盖检查点名：{problems:?}"
        );
    }

    /// 清理失败场景的可失败注入（可复现验证的注入通道）：`TempDir::drop` 清理失败时**必须**往
    /// stderr 报一行（含路径与 error）。
    ///
    /// # 为什么必须换进程取证
    /// `eprintln!` 写的是**整个进程**的 stderr；libtest 在捕获态下把 stdout/stderr 都收进
    /// 测试输出（`--nocapture` 只改「是否即时转发」）⇒ 同进程内读不到自己刚写的那行
    /// （`set_output_capture` 是 unstable API，零新增依赖下不可用）。故用 `current_exe()`
    /// **自调用**、子串过滤只跑它自己：子进程带 `--nocapture` 时那行落到 OS 级 stderr ⇒
    /// 父进程 `Command::output()` 取证。
    ///
    /// # 注入手法（为什么确定）
    /// 把目录**换成同名普通文件**：`remove_dir_all(<普通文件>)` 在 Windows 上是
    /// `ERROR_DIRECTORY`、类 Unix 上是 `ENOTDIR`，**两平台都必然 `Err`**；既不依赖只读位
    /// （现代 std 会主动清 `FILE_ATTRIBUTE_READONLY`）也不依赖 ACL 语义。真实诱因「上千子目录
    /// 删到一半失败」只能做成**概率性**判据、且会真的往 `%TEMP%` 留残留 ⇒ 这里只注入
    /// **错误通道本身**：`if let Err(e)` 是同一个分支，通道与诱因无关。**前置自检**：先自己调
    /// 一次 `remove_dir_all` 断言确实 `Err` —— 平台行为若变，红点落在注入手法上，而不是被
    /// 误判成「drop 没打印」。
    ///
    /// 可失败性：删掉 `Drop` 里那段 `eprintln!`（或改回修前的 `let _ =`）⇒ 父进程断言红
    /// （实测原文见 `.scratch/td-cleanup/evidence/D09.md`）。
    #[test]
    fn temp_dir_drop_reports_cleanup_failure() {
        /// 子进程标记：父进程设它，子进程据此走注入分支（不再当父进程）。
        const CHILD_ENV: &str = "LIIKESIM_TEST_TEMPDIR_DROP_FAIL_CHILD";
        /// 那行 stderr 的期望前缀（父进程据此确认通道形态未漂移）。
        const REPORT_HEAD: &str = "[result_api-test] 临时目录清理失败（";

        if std::env::var(CHILD_ENV).is_ok() {
            // ── 子进程分支：注入一次 drop 失败，让那行 stderr 落到 OS 级 stderr。
            let tmp = TempDir::new("dropfail");
            let path = tmp.path().to_path_buf();
            std::fs::remove_dir_all(&path).expect("注入第一步：先清空目录");
            File::create(&path).expect("注入第二步：把目录换成同名普通文件");
            assert!(
                std::fs::remove_dir_all(&path).is_err(),
                "注入失效：`remove_dir_all(<普通文件>)` 居然成功 —— 平台行为变了？\
                 （此时本用例根本走不到 drop 的 Err 分支）"
            );
            drop(tmp); // ⇒ Drop 走 `if let Err(e)` ⇒ eprintln
            let _ = std::fs::remove_file(&path); // 手工收尾：别在 %TEMP% 留同名文件
            return;
        }

        // ── 父进程分支：自调用 + 取证。
        let exe = std::env::current_exe().expect("取测试二进制路径");
        let out = std::process::Command::new(&exe)
            .args(["temp_dir_drop_reports_cleanup_failure", "--nocapture", "--test-threads=1"])
            .env(CHILD_ENV, "1")
            .output()
            .expect("自调用测试二进制失败（子进程 spawn 被拦？）");
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "子进程必须绿（它只跑本用例的子进程分支）：{stderr}");
        let line = stderr.lines().find(|l| l.contains(REPORT_HEAD)).unwrap_or_else(|| {
            panic!("drop 失败必须往 stderr 报一行（含路径与 error），实际 stderr:\n{stderr}")
        });
        assert!(
            line.contains("liikesim-t801-03-dropfail"),
            "那行必须含被清理的**路径**（否则 `%TEMP%` 残留无从定位）：{line}"
        );
        let (_, detail) = line
            .split_once("）：")
            .unwrap_or_else(|| panic!("那行必须形如「…（<路径>）：<error>」，实际：{line}"));
        assert!(!detail.trim().is_empty(), "那行必须含 error 文本，实际：{line}");
        eprintln!("[result_api] TD-106 注入实测（子进程 stderr 原样）= {line}");
    }

    /// 本族认领集合**恰好 1 条**命令，其余命令一律 `None`（交回顶层兜底串）。
    ///
    /// 可失败性：把 `_ => None` 改成 `_ => Some(...)`（认领全部命令）⇒ 红；
    /// 把命令名写错一个字 ⇒ 第一条断言红。
    #[test]
    fn family_claims_exactly_show_simulation_result() {
        let tmp = TempDir::new("claim");
        let mut rec = ResultRecorder::default();
        seed_trajectory(&mut rec);
        assert!(dispatch("showSimulationResult", &json!({}), &mut rec, tmp.path()).is_some());
        for other in ["showSimulationResults", "ShowSimulationResult", "不存在的命令", ""] {
            assert!(
                dispatch(other, &json!({}), &mut rec, tmp.path()).is_none(),
                "{other:?} 不归结果族认领"
            );
        }
        // 认领集合测试本身**不得**触碰落盘：上面 4 个 None 调用没有写文件
        assert_eq!(tmp.file_names().len(), 2, "只有一次真实命令调用写出了 2 个文件");
    }

    /// AC6（空数据下队列恒写，轨迹无采样不建文件）：**没有轨迹采样时不建轨迹文件**，队列文件仍恒写。
    ///
    /// 这是「原版 `clear()` 不清 `carTrajectoryMap` 导致重启后写出上一局轨迹」这条泄漏
    /// （`CONSENSUS.md` D7(a)）在落盘层的**结构性**不可达：表空 ⇒ 没有文件可产出。
    ///
    /// 可失败性：恢复「无条件写两份」⇒ 文件数 2 ⇒ 红；连队列文件也跳过 ⇒ 队列断言红
    /// （`spec.md` §4.6 明确「队列恒产出文件」）。
    #[test]
    fn no_samples_means_no_trajectory_file_but_queue_is_always_written() {
        let tmp = TempDir::new("empty");
        let mut rec = ResultRecorder::default();
        let (resp, names) = call(&mut rec, &tmp, &json!({}));
        assert_eq!(resp, WANT_SUCCESS, "空数据仍必须回成功串");
        assert_eq!(names.len(), 1, "空数据只写队列文件，实际 {names:?}");
        assert!(names[0].ends_with("-simQueue.csv"), "唯一文件必须是队列文件：{names:?}");
        assert_eq!(
            std::fs::read(tmp.path().join(&names[0])).expect("读队列文件"),
            {
                let mut want = QUEUE_HEADER.as_bytes().to_vec();
                want.extend_from_slice(&[0x0D, 0x0A]);
                want
            },
            "空队列文件必须恰好是表头 + CRLF"
        );

        // 有采样之后才出现轨迹文件（证明上面的「不写」不是因为落盘路径坏了）
        seed_trajectory(&mut rec);
        let (_, names2) = call(&mut rec, &tmp, &json!({}));
        assert_eq!(names2.len(), 3, "第二次调用必须新增队列 + 轨迹两份，实际 {names2:?}");
    }

    /// 表驱动策略 / AC1：「该类文件**该不该写**」这条策略住在枚举自己身上，两个分界各一断言。
    ///
    /// 为什么单独一条：上面 `no_samples_...` 是从**落盘结果**（文件数）反推策略，
    /// 走的是 `dispatch` 全链；这条直接问策略本身 ⇒ 把「策略」与「写盘」解耦，
    /// 将来加第三类文件时新策略有直接的落点，不必再靠文件计数间接验证。
    ///
    /// 期望值的独立来源：`spec.md` §4.6「队列恒产出文件 / 无采样不建轨迹文件」+
    /// `CONSENSUS.md` D7(a)（`clear()` 不清 `carTrajectoryMap` ⇒ 空表不得产出文件）。
    /// 断言里**不**出现任何「按被测代码重算期望」的写法：分界由上面的规范原文给出。
    ///
    /// 可失败性：把 `should_write` 写成恒 `true` ⇒ 空轨迹那条红（正是修复前散在调用方
    /// 的那个 `if` 被删掉的形态）；写成恒 `false` ⇒ 队列那条红；把队列也挂上「看行数」
    /// ⇒ 第一条队列断言红。
    #[test]
    fn should_write_gates_queue_always_and_trajectory_by_rows() {
        let mut rec = ResultRecorder::default();
        assert_eq!(rec.trajectory_row_count(), 0, "前提：新建的记账器没有轨迹行");
        assert!(
            ResultFileKind::Queue.should_write(&rec),
            "队列必须恒写：空数据也要产出只有表头的文件（spec.md §4.6）"
        );
        assert!(
            !ResultFileKind::Trajectory.should_write(&rec),
            "空轨迹不得写轨迹文件（CONSENSUS.md D7(a)：上一局旧轨迹必须结构性不可观测）"
        );

        seed_trajectory(&mut rec);
        assert!(rec.trajectory_row_count() > 0, "前提：放一条采样后轨迹表非空");
        assert!(
            ResultFileKind::Trajectory.should_write(&rec),
            "有采样就必须写轨迹文件"
        );
        assert!(
            ResultFileKind::Queue.should_write(&rec),
            "队列恒写：不受轨迹行数影响"
        );
    }

    /// 撞名让位分支的**确定性**复现：注入基准毫秒 `base`，占用 `base` 与 `base+1`
    /// 后原子创建必须落到 `base+2`；再次创建落到 `base+3`；轨迹后缀命名空间独立。
    #[test]
    fn name_collision_bumps_the_millisecond_until_free() {
        let tmp = TempDir::new("bump");
        let base: u128 = 1_700_000_000_000; // 固定值 ⇒ 用例完全确定（不依赖当前时钟）
        for bump in 0..2u128 {
            std::fs::write(tmp.path().join(format!("{}{}", base + bump, "-simQueue.csv")), b"x")
                .expect("预置占位文件");
        }

        let (_first_file, first) = create_fresh_result_file(tmp.path(), ResultFileKind::Queue, base)
            .expect("原子占位应跳过已占用毫秒戳");
        assert_eq!(
            first.file_name().and_then(|n| n.to_str()),
            Some(format!("{}-simQueue.csv", base + 2).as_str()),
            "已占用的毫秒戳必须逐个让位（连续 2 个被占 ⇒ 取 base+2）"
        );

        let (_second_file, second) = create_fresh_result_file(tmp.path(), ResultFileKind::Queue, base)
            .expect("第二次原子占位应继续让位");
        assert_eq!(
            second.file_name().and_then(|n| n.to_str()),
            Some(format!("{}-simQueue.csv", base + 3).as_str()),
            "让位只看磁盘占用，与调用次数无关"
        );
        // 轨迹后缀不受队列占位影响（两种 kind 的命名空间独立）
        let (_traj_file, traj) =
            create_fresh_result_file(tmp.path(), ResultFileKind::Trajectory, base)
                .expect("轨迹命名空间独立");
        assert_eq!(
            traj.file_name().and_then(|n| n.to_str()),
            Some(format!("{}-simTrajectory.csv", base).as_str()),
            "轨迹文件不受队列文件占用影响"
        );
        // 预置的两个旧文件原字节仍在。
        for bump in 0..2u128 {
            let name = format!("{}{}", base + bump, "-simQueue.csv");
            assert_eq!(std::fs::read(tmp.path().join(&name)).unwrap(), b"x");
        }
    }

    /// 生产路径常量逐字（`SimResultUtilsV3.java:870`）。
    ///
    /// 可失败性：改成 `C:/simfiles/` 或加尾随空格 ⇒ 红。
    #[test]
    fn default_result_dir_is_the_hardcoded_windows_path() {
        assert_eq!(DEFAULT_RESULT_DIR, r"C:\simfiles\", "落盘根目录必须逐字照抄原版静态字段");
        assert_eq!(SUCCESS_TEXT, "显示仿真结果成功", "成功串必须逐字");
        assert!(!SUCCESS_TEXT.contains(CRLF), "响应串不得带换行（帧层契约）");
    }

    /// 落盘根的两路来源 —— 无覆盖取生产常量，有覆盖逐字采用（概念 owner 与默认常量同属本文件之中，解析函数本体
    /// `resolve_result_dir` 即为归属处）。期望值来自**独立**事实：`None` 支取 `spec.md` §4.6 的
    /// 路径字面量（**不**引用 `DEFAULT_RESULT_DIR`，用常量算期望会掩盖「常量本身被改」的变异）；
    /// `Some` 支取本测试自建的临时目录 —— 它不等于 `C:\simfiles\`，故忽略入参就必然红。
    ///
    /// 可失败性：`None` 支改成 `C:/simfiles/` ⇒ 红；`Some` 支忽略入参 ⇒ 红。
    #[test]
    fn resolve_result_dir_uses_override_or_production_default() {
        assert_eq!(
            resolve_result_dir(None),
            PathBuf::from(r"C:\simfiles\"),
            "无 CLI 覆盖时必须落生产常量（不传参的启动行为与今天完全一致）"
        );
        let tmp = TempDir::new("resolve_result_dir");
        assert_eq!(
            resolve_result_dir(Some(tmp.path())),
            tmp.path(),
            "CLI 覆盖必须逐字采用（第三方断言层的并发隔离靠这一支）"
        );
    }
}
