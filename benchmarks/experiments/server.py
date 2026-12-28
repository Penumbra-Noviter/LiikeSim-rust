"""服务端进程生命周期：环境清理、端口变体 jar、Rust serve 与 Java jar 起停。"""
from __future__ import annotations
import os, socket, subprocess, sys, time, zipfile
from collections.abc import Mapping
from pathlib import Path
from typing import Any
_TOOLS = Path(__file__).resolve().parents[2] / "tools"
if str(_TOOLS) not in sys.path: sys.path.insert(0, str(_TOOLS))
from _spawn import no_window  # noqa: E402
import make_port_variants  # noqa: E402
from .profile import file_sha256  # noqa: E402
from .protocol import ProtocolError, is_start_success, start_simulation  # noqa: E402
__all__ = ["PortBusyError", "ServerError", "ServerProcess", "clean_env",
           "ensure_port_variant", "rust_env", "start_server", "start_with_retry"]
JAVA_ORIG_PORT = 7000
RUST_READY_TIMEOUT_S, JAVA_READY_TIMEOUT_S = 15.0, 90.0
RUST_SETTLE_S, JAVA_SETTLE_S, PORT_FREE_TIMEOUT_S = 0.2, 0.8, 10.0
class ServerError(RuntimeError):
    """服务端启动、停止、等待就绪或端口变体构建失败。"""
class PortBusyError(ServerError):
    """目标端口已被占用，拒绝启动。"""
def clean_env(extra: Mapping[str, str] | None = None) -> dict[str, str]:
    """从 os.environ 剔除全部 `LS_*` 后再叠加 extra。"""
    env = {k: v for k, v in os.environ.items() if not k.startswith("LS_")}
    if extra: env.update({str(k): str(v) for k, v in extra.items()})
    return env
def rust_env(seed: str | None = None, demand_seed: str = "default") -> dict[str, str]:
    """Rust 服务环境：仅设 LS_DEMAND_SEED；seed 非空且非 default 时追加 LS_SEED。"""
    env = clean_env({"LS_DEMAND_SEED": demand_seed})
    if seed not in (None, "", "default"): env["LS_SEED"] = str(seed)
    return env
def _sha256_file(path: Path) -> str:
    """流式计算文件 SHA-256（小写十六进制）。"""
    digest = file_sha256(path)
    if digest is None:
        raise ServerError(f"文件不存在: {path}")
    return digest
def ensure_port_variant(source_jar: Path, out_dir: Path, port: int) -> dict[str, Any]:
    """确保目标端口的 jar：7000 返回原 jar；否则构建/复用变体并 verify，返回指纹记录。

    返回的 ``path`` 与 ``source_jar``/``out_dir`` 均解析为绝对路径：Java 子进程的 CWD 是
    各 run 的临时 server_cwd，相对 jar 路径会 ``Unable to access jarfile``。
    """
    src = Path(source_jar).resolve()
    if not src.is_file(): raise ServerError(f"源 jar 不存在: {src}")
    src_sha = _sha256_file(src)
    if int(port) == JAVA_ORIG_PORT:
        return {"path": str(src), "port": JAVA_ORIG_PORT, "sha256": src_sha,
                "source_sha256": src_sha, "is_variant": False}
    out = Path(out_dir).resolve(); out.mkdir(parents=True, exist_ok=True)
    dst = out / f"simapp-socket-{int(port)}.jar"
    try:
        if not dst.is_file(): make_port_variants.build_variant(src, dst, int(port))
        make_port_variants.verify(src, dst, int(port))
    except (OSError, RuntimeError, ValueError, KeyError, zipfile.BadZipFile) as exc:
        raise ServerError(f"端口变体 {port} 构建/校验失败: {exc}") from exc
    return {"path": str(dst), "port": int(port), "sha256": _sha256_file(dst),
            "source_sha256": src_sha, "is_variant": True}
def _port_open(port: int) -> bool:
    """探测 127.0.0.1:port 是否接受 TCP 连接。"""
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.settimeout(0.5)
        return sock.connect_ex(("127.0.0.1", int(port))) == 0
def _wait_port(port: int, want_open: bool, timeout: float) -> bool:
    """等待端口达到期望开/关状态，超时返回最终状态是否匹配。"""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if _port_open(port) == want_open: return True
        time.sleep(0.1)
    return _port_open(port) == want_open
class ServerProcess:
    """服务端进程上下文管理器：进入即启动并等端口就绪，退出按 PID 树杀进程并等端口释放。"""
    def __init__(self, *, engine: str, port: int, cwd: Path, log_path: Path, cmd: list[str],
                 env: dict[str, str], ready_timeout_s: float, settle_s: float,
                 hidden_desktop: bool = False) -> None:
        """记录启动参数；实际启动发生在 `__enter__`。"""
        self.engine, self.port, self.cwd, self.log_path = engine, int(port), Path(cwd), Path(log_path)
        self.cmd, self.env = list(cmd), dict(env)
        self.ready_timeout_s, self.settle_s = float(ready_timeout_s), float(settle_s)
        self.hidden_desktop = bool(hidden_desktop)
        self.proc: Any = None
        self._log_fh: Any = None
        self.port_released, self.stop_error = True, ""
    def __enter__(self) -> "ServerProcess":
        """检查端口占用 → 启动（无窗；可选隐藏桌面）→ 等待端口就绪并 settle；失败时清理进程。"""
        if _port_open(self.port): raise PortBusyError(f"端口 {self.port} 已被占用，拒绝启动 {self.engine}")
        self.cwd.mkdir(parents=True, exist_ok=True); self.log_path.parent.mkdir(parents=True, exist_ok=True)
        try:
            if self.hidden_desktop:
                if self.engine != "java":
                    raise ServerError("hidden_desktop 仅支持 java 引擎")
                from .hidden_desktop import launch_hidden_desktop
                self.proc = launch_hidden_desktop(
                    self.cmd, cwd=str(self.cwd), env=self.env, log_path=str(self.log_path))
            else:
                self._log_fh = self.log_path.open("wb")
                self.proc = subprocess.Popen(self.cmd, cwd=str(self.cwd), stdout=self._log_fh,
                                             stderr=subprocess.STDOUT, env=self.env, **no_window())
            self.port_released = False
            self._wait_ready()
        except BaseException:
            self._stop(); raise
        return self
    def _wait_ready(self) -> None:
        """等待端口监听并 settle；进程提前退出或超时抛 ServerError。"""
        assert self.proc is not None
        deadline = time.monotonic() + self.ready_timeout_s
        while not _port_open(self.port):
            if self.proc.poll() is not None:
                raise ServerError(f"{self.engine} 服务提前退出 exit={self.proc.returncode}，日志 {self.log_path}")
            if time.monotonic() >= deadline:
                raise ServerError(f"{self.engine} 端口 {self.port} 在 {self.ready_timeout_s}s 内未就绪，日志 {self.log_path}")
            time.sleep(0.1)
        end = time.monotonic() + self.settle_s
        while time.monotonic() < end:
            if self.proc.poll() is not None:
                raise ServerError(f"{self.engine} 服务在 settle 期间退出 exit={self.proc.returncode}")
            time.sleep(0.05)
    def _stop(self) -> None:
        """按 PID 树杀进程、关日志句柄并等待端口释放；失败路径也尽力清理。"""
        proc = self.proc
        if proc is not None and proc.poll() is None:
            try:
                if os.name == "nt":
                    subprocess.run(["taskkill", "/F", "/T", "/PID", str(proc.pid)],
                                   capture_output=True, timeout=30, **no_window())
                else: proc.terminate()
                proc.wait(timeout=10)
            except (OSError, subprocess.TimeoutExpired) as exc:
                self.stop_error = f"{type(exc).__name__}: {exc}"
                try:
                    proc.kill(); proc.wait(timeout=5)
                except (OSError, subprocess.TimeoutExpired) as exc2:
                    self.stop_error += f"; kill 失败 {type(exc2).__name__}: {exc2}"
        if self._log_fh is not None:
            try: self._log_fh.close()
            finally: self._log_fh = None
        if proc is not None and hasattr(proc, "cleanup"):
            try: proc.cleanup()
            except OSError as exc: self.stop_error = (self.stop_error + "; " if self.stop_error else "") + f"cleanup: {exc}"
        if proc is not None and not self.port_released:
            self.port_released = _wait_port(self.port, False, PORT_FREE_TIMEOUT_S)
    def __exit__(self, exc_type: Any, exc: Any, tb: Any) -> bool:
        """退出时停服并校验停净；停服失败（stop_error/端口未释放）一律抛 ServerError。

        有活动异常时抛 `ServerError(...) from exc` 保留原异常为 `__cause__`，避免停服失败被静默吞掉。
        """
        self._stop()
        problems: list[str] = []
        if self.stop_error: problems.append(f"停服错误: {self.stop_error}")
        if not self.port_released: problems.append(f"端口 {self.port} 停止后仍被占用（>{PORT_FREE_TIMEOUT_S}s）")
        if problems:
            message = f"{self.engine} 服务未停净（{'；'.join(problems)}）"
            if exc is not None: raise ServerError(message) from exc
            raise ServerError(message)
        return False
    def is_running(self) -> bool:
        """进程是否仍在运行。"""
        return self.proc is not None and self.proc.poll() is None
def start_server(engine: str, *, port: int, cwd: Path, log_path: Path,
                 net_path: Path | None = None, time_step: float = 0.1,
                 exe: Path | None = None, jar: Path | None = None,
                 java: Path | None = None, seed: str | None = None,
                 hidden_desktop: bool = False) -> ServerProcess:
    """构造服务端上下文管理器：Rust serve 或 Java jar；cwd 必须为调用方临时目录。

    ``hidden_desktop``（仅 Java/Windows）把 JavaFX 窗口放到隔离桌面，避免前台弹窗。
    """
    cwd_path = Path(cwd)
    if cwd_path.resolve() == Path(__file__).resolve().parents[2].resolve():
        raise ServerError("服务进程 cwd 不得为仓库根（避免 communication_log/conf 污染）")
    if engine == "rust":
        if exe is None or net_path is None: raise ServerError("Rust 启动需要 exe 与 net_path")
        exe_p, net_p = Path(exe), Path(net_path)
        if not exe_p.is_file() or not net_p.is_file():
            raise ServerError(f"Rust 启动文件不存在: exe={exe_p} net={net_p}")
        if hidden_desktop: raise ServerError("hidden_desktop 仅支持 java 引擎")
        cmd = [str(exe_p), "serve", "--net", str(net_p), "--port", str(int(port)), "--dt", str(time_step)]
        return ServerProcess(engine="rust", port=port, cwd=cwd_path, log_path=log_path, cmd=cmd,
                             env=rust_env(seed), ready_timeout_s=RUST_READY_TIMEOUT_S, settle_s=RUST_SETTLE_S)
    if engine == "java":
        if jar is None or java is None: raise ServerError("Java 启动需要 jar 与 java")
        jar_p, java_p = Path(jar), Path(java)
        if not jar_p.is_file() or not java_p.is_file():
            raise ServerError(f"Java 启动文件不存在: jar={jar_p} java={java_p}")
        cmd = [str(java_p), "-Dfile.encoding=UTF-8", "-Djava.awt.headless=false", "-jar", str(jar_p)]
        if hidden_desktop and os.name != "nt":
            raise ServerError("hidden_desktop 仅支持 Windows")
        return ServerProcess(engine="java", port=port, cwd=cwd_path, log_path=log_path, cmd=cmd,
                             env=clean_env(), ready_timeout_s=JAVA_READY_TIMEOUT_S, settle_s=JAVA_SETTLE_S,
                             hidden_desktop=hidden_desktop)
    raise ServerError(f"未知引擎 {engine!r}（仅支持 rust / java）")
def start_with_retry(sim: Any, net_path: str | Path, time_step: float, *,
                     retry: bool, retry_delay_s: float = 1.5) -> dict[str, Any]:
    """发起 start：retry=True（Java）首败恰重试 1 次并留痕；仍失败抛 ProtocolError（带两次回复）。

    重试前等待 ``retry_delay_s`` 秒：新 JVM 首败后场景可能尚未就绪，立即重试仍返回
    ``开启仿真失败：null``（T-1145 并行 5 路实测 16/81 失败）；等待不改变重试次数上限。
    """
    replies: list[str] = []
    try: first = start_simulation(sim, net_path, time_step)
    except ProtocolError as exc:
        exc.details = {"attempts": 1, "first_failure": str(exc),
                       "replies": [f"<socket_closed>: {exc}"]}; raise
    replies.append(first)
    if is_start_success(first): return {"attempts": 1, "first_failure": None, "replies": replies}
    if not retry:
        raise ProtocolError(f"start 失败（不重试）: {first!r}",
                            details={"attempts": 1, "first_failure": first, "replies": replies})
    if retry_delay_s > 0:
        time.sleep(float(retry_delay_s))
    try: second = start_simulation(sim, net_path, time_step)
    except ProtocolError as exc:
        exc.details = {"attempts": 2, "first_failure": first,
                       "replies": replies + [f"<socket_closed>: {exc}"]}; raise
    replies.append(second)
    if is_start_success(second): return {"attempts": 2, "first_failure": first, "replies": replies}
    raise ProtocolError(f"start 重试后仍失败: 首次={first!r} 重试={second!r}",
                        details={"attempts": 2, "first_failure": first, "replies": replies})
