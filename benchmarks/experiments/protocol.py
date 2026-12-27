"""直连 socket 协议封装：复用 tools/orig_socket_traj.py::SocketSim，统一解析与错误处理。"""
from __future__ import annotations
import json, math, sys
from collections.abc import Sequence
from pathlib import Path
from typing import Any
_TOOLS = Path(__file__).resolve().parents[2] / "tools"
if str(_TOOLS) not in sys.path: sys.path.insert(0, str(_TOOLS))
from orig_socket_traj import SocketSim  # noqa: E402
__all__ = [
    "ProtocolError", "SocketClosedError", "connect", "get_all_vehicles",
    "get_edge_exit_lists", "get_edge_ids", "get_simulation_time",
    "get_single_edge_info", "is_start_success", "set_rsu_speed_limit",
    "start_simulation", "step",
]
START_OK, STEP_OK, LIMIT_OK = "开启仿真成功", "仿真步进成功", "设置RSU目标限速成功"
class ProtocolError(RuntimeError):
    """协议响应不符合预期、字段解析失败或 start 失败。"""
    def __init__(self, message: str, *, details: dict[str, Any] | None = None) -> None:
        """保存错误消息与可选结构化细节（如原始回复/replies）。"""
        super().__init__(message); self.details: dict[str, Any] = details or {}
class SocketClosedError(ProtocolError):
    """底层 socket 断开或连接失败（保留原异常信息）。"""
def _call(sim: Any, function: str, params: dict[str, Any] | None = None) -> str:
    """发一条协议请求；socket 断连/OSError 统一包装为 SocketClosedError。"""
    try: return sim.call(function, params or {})
    except (ConnectionError, OSError) as exc:
        raise SocketClosedError(f"{function} 期间 socket 断开: {exc}") from exc
def connect(port: int, host: str = "127.0.0.1", timeout: float = 120.0) -> SocketSim:
    """连接服务端并返回 SocketSim；连接失败抛 SocketClosedError。"""
    try: return SocketSim(host=host, port=int(port), timeout=timeout)
    except (ConnectionError, OSError) as exc:
        raise SocketClosedError(f"连接 {host}:{port} 失败: {exc}") from exc
def start_simulation(sim: Any, net_path: str | Path, time_step: float) -> str:
    """发送 start（精确三键 roadNetworkXmlFilePath/signalTimingXmlFilePath/timeStep）；返回原始回复。"""
    return _call(sim, "start", {"roadNetworkXmlFilePath": str(net_path),
                                "signalTimingXmlFilePath": "", "timeStep": float(time_step)})
def is_start_success(reply: str) -> bool:
    """判断 start 回复是否表示成功（包含「开启仿真成功」）。"""
    return START_OK in (reply or "")
def step(sim: Any) -> None:
    """推进一个仿真步；回复不含「仿真步进成功」抛 ProtocolError。"""
    reply = _call(sim, "simulationStep")
    if STEP_OK not in (reply or ""):
        raise ProtocolError(f"simulationStep 未成功: {reply!r}", details={"reply": reply})
def get_simulation_time(sim: Any) -> float:
    """读取仿真时间（浮点文本）；解析失败或非有限值抛 ProtocolError。"""
    reply = _call(sim, "getSimulationTime")
    try: value = float((reply or "").strip())
    except ValueError as exc:
        raise ProtocolError(f"getSimulationTime 无法解析: {reply!r}", details={"reply": reply}) from exc
    if not math.isfinite(value):
        raise ProtocolError(f"getSimulationTime 非有限值: {reply!r}", details={"reply": reply})
    return value
def set_rsu_speed_limit(sim: Any, rsu_id: str, limit_kmh: float) -> str:
    """设置 RSU 目标限速；回复不含「设置RSU目标限速成功」抛 ProtocolError。"""
    reply = _call(sim, "setRsuSpeedLimit", {"rsuId": rsu_id, "speedLimitKmh": float(limit_kmh)})
    if LIMIT_OK not in (reply or ""):
        raise ProtocolError(f"setRsuSpeedLimit 未成功: {reply!r}", details={"reply": reply})
    return reply
def get_edge_ids(sim: Any) -> tuple[int, ...]:
    """解析 getEdgeIdList 的 Java List 文本（如 `[1, 2, 3, 4]`）；空元组 = 重置哨兵。"""
    reply = _call(sim, "getEdgeIdList")
    try: data = json.loads((reply or "").strip())
    except ValueError as exc:
        raise ProtocolError(f"getEdgeIdList 无法解析: {reply!r}", details={"reply": reply}) from exc
    if not isinstance(data, list) or any(isinstance(x, bool) or not isinstance(x, int) for x in data):
        raise ProtocolError(f"getEdgeIdList 结构非法: {reply!r}", details={"reply": reply})
    return tuple(data)
def _json_dict(reply: str, function: str) -> dict[str, Any]:
    """把回复解析为 JSON 对象；解析失败或非对象抛 ProtocolError。"""
    try: data = json.loads((reply or "").strip())
    except ValueError as exc:
        raise ProtocolError(f"{function} 返回非 JSON: {reply!r}", details={"reply": reply}) from exc
    if not isinstance(data, dict):
        raise ProtocolError(f"{function} 返回非对象: {reply!r}", details={"reply": reply})
    return data
def get_all_vehicles(sim: Any, attributes: Sequence[str]) -> dict[str, dict[str, Any]]:
    """读取全部在线车辆信息：`{vehicleId: {attr: value}}`（无车为 `{}`）。"""
    reply = _call(sim, "getAllVehiclesInfo", {"attributes": list(attributes)})
    data = _json_dict(reply, "getAllVehiclesInfo")
    if any(not isinstance(v, dict) for v in data.values()):
        raise ProtocolError(f"getAllVehiclesInfo 车辆值非对象: {reply[:200]!r}")
    return data
def get_single_edge_info(sim: Any, edge_id: int, attributes: Sequence[str]) -> dict[str, Any]:
    """读取单路段属性对象。"""
    reply = _call(sim, "getSingleEdgeInfo", {"edgeId": int(edge_id), "attributes": list(attributes)})
    return _json_dict(reply, "getSingleEdgeInfo")
def get_edge_exit_lists(sim: Any, edges: Sequence[int]) -> dict[int, dict[str, list[float]]]:
    """逐边查询 timeExitVehicleTravelTimeList，校验为 `{时间桶字符串: [有限数值, ...]}`。"""
    out: dict[int, dict[str, list[float]]] = {}
    for edge in edges:
        info = get_single_edge_info(sim, edge, ["timeExitVehicleTravelTimeList"])
        series = info.get("timeExitVehicleTravelTimeList")
        if not isinstance(series, dict):
            raise ProtocolError(f"路段 {edge} 缺少 timeExitVehicleTravelTimeList 或非对象: {info!r}")
        buckets: dict[str, list[float]] = {}
        for key, values in series.items():
            if not isinstance(key, str) or not isinstance(values, list):
                raise ProtocolError(f"路段 {edge} 时间桶 {key!r} 结构非法")
            nums: list[float] = []
            for item in values:
                if (isinstance(item, bool) or not isinstance(item, (int, float))
                        or not math.isfinite(float(item))):
                    raise ProtocolError(f"路段 {edge} 时间桶 {key!r} 含非有限数值: {item!r}")
                nums.append(float(item))
            buckets[key] = nums
        out[int(edge)] = buckets
    return out
