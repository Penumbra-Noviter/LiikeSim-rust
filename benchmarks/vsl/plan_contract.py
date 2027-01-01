"""Single owner for VSL experiment plans, formal timing and seed grammar.

The GUI, ``sweep.py``, ``cross_engine.py`` and ``scenario_library.py`` all
produce or consume the same plan schema.  Keeping the schema, canonical seed
grammar, frozen formal timing and task expansion here prevents the runners
from accepting different plans or silently losing a seed on the way to Rust.
"""
from __future__ import annotations

import json
import math
import re
from itertools import product
from pathlib import Path

import task_record as tr

__all__ = [
    "PLAN_SCHEMA_VERSION",
    "TEMPLATE",
    "ENGINES",
    "SPEEDS",
    "integer_bounds",
    "HIGHM_VOLUMES",
    "SCENARIO_SPLITS",
    "SCENARIO_ID_RE",
    "default_timing",
    "timing_cli_args",
    "validate_timing",
    "validate_profile_timing",
    "repo_root",
    "load_network_profile",
    "trainer_cli_args",
    "seed_value",
    "demand_seed_value",
    "client_seed",
    "normalize_scenario",
    "scenario_volumes",
    "scenario_seed",
    "normalize_plan",
    "load_plan",
    "plan_tasks",
]

_DEFAULTS = json.loads(
    Path(__file__).with_name("plan_defaults.json").read_text(encoding="utf-8")
)
PLAN_SCHEMA_VERSION = _DEFAULTS["schema_version"]
TEMPLATE = _DEFAULTS["template"]
ENGINES = tuple(_DEFAULTS["engines"])
SPEEDS = tuple(_DEFAULTS["speeds"])
#: highM 六条 carInput 的基准容量，顺序 = 主线路段 1 的三个时段 + 匝道 5 的三个时段。
HIGHM_VOLUMES = (438, 1650, 438, 150, 500, 150)
SCENARIO_SPLITS = ("train", "validation", "test")
SCENARIO_ID_RE = re.compile(r"[A-Za-z0-9][A-Za-z0-9_-]{0,63}")
_CANONICAL_SEED_RE = re.compile(r"0|[1-9][0-9]{0,19}")


def _is_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def default_timing() -> dict:
    """Return the one frozen formal timing shared by plans and task records."""
    return dict(_DEFAULTS["timing"])


def integer_bounds(name: str) -> tuple[int, int]:
    """Return one inclusive integer bound declared in plan_defaults.json."""
    bound = _DEFAULTS[name]
    return int(bound["min"]), int(bound["max"])


def timing_cli_args(timing: dict | None = None) -> list[str]:
    """Return the frozen formal timing flags shared by training-client commands."""
    timing = default_timing() if timing is None else timing
    return [
        "--time_step", str(timing["time_step"]),
        "--max_sim_time", str(timing["max_sim_time"]),
        "--preheat", str(timing["preheat"]),
        "--ctr_period", str(timing["ctr_period"]),
        "--init_speed", str(timing["init_speed"]),
        "--throughput_edge", str(timing["throughput_edge"]),
    ]


def validate_timing(raw: object) -> dict:
    """Validate a plan timing object against the frozen schedule."""
    expected = default_timing()
    if not isinstance(raw, dict):
        raise ValueError("plan.timing must be an object")
    if set(raw) != set(expected):
        raise ValueError(f"plan.timing keys must be exactly {sorted(expected)}")
    for key, expected_value in expected.items():
        value = raw[key]
        if key == "fixed":
            if value is not True:
                raise ValueError("plan.timing.fixed must be true")
        elif isinstance(expected_value, float):
            if (
                isinstance(value, bool)
                or not isinstance(value, (int, float))
                or not math.isclose(float(value), expected_value, abs_tol=1e-9)
            ):
                raise ValueError(
                    f"plan.timing.{key} is fixed at {expected_value}; timing is read-only"
                )
        elif isinstance(value, bool) or value != expected_value:
            raise ValueError(
                f"plan.timing.{key} is fixed at {expected_value}; timing is read-only"
            )
    return expected


def validate_profile_timing(raw: object) -> dict:
    """校验路网 profile 的冻结时序：键集与正式时序相同，值随路网且不可被计划覆盖。"""
    expected = default_timing()
    if not isinstance(raw, dict):
        raise ValueError("network.timing must be an object")
    if set(raw) != set(expected):
        raise ValueError(f"network.timing keys must be exactly {sorted(expected)}")
    out: dict = {}
    for key, template in expected.items():
        value = raw[key]
        if key == "fixed":
            if value is not True:
                raise ValueError("network.timing.fixed must be true")
            out[key] = True
        elif isinstance(template, float):
            if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(float(value)):
                raise ValueError(f"network.timing.{key} must be a finite number")
            out[key] = float(value)
        elif isinstance(value, bool) or not isinstance(value, int) or value <= 0:
            raise ValueError(f"network.timing.{key} must be a positive integer")
        else:
            out[key] = value
    return out


def repo_root() -> Path:
    """仓库根；profile 与路网的相对路径都以它为基准。"""
    return Path(__file__).resolve().parents[2]


_PROFILE_ROLES = ("mainline", "ramp", "merge", "downstream")


def load_network_profile(path: Path) -> dict:
    """读取并校验路网口径 profile，返回归一化对象。

    校验失败直接抛 ValueError：路网指纹不符、拓扑角色未知、训练观测参数指向
    不存在的道路或车道，都会让富语义的观测口径失效而不报错，所以必须在装载期拒绝。
    """
    import hashlib

    data = json.loads(Path(path).read_text(encoding="utf-8"))
    if data.get("schema_version") != 1:
        raise ValueError("network profile schema_version must be 1")
    network_id = data.get("network_id")
    if not isinstance(network_id, str) or not network_id.strip():
        raise ValueError("network profile network_id must be a non-empty string")

    canonical = (repo_root() / str(data.get("canonical_path", ""))).resolve()
    if not canonical.is_file():
        raise ValueError(f"network profile canonical_path not found: {canonical}")
    raw_bytes = canonical.read_bytes()
    if len(raw_bytes) != data.get("bytes"):
        raise ValueError(f"network profile bytes mismatch: {len(raw_bytes)} != {data.get('bytes')}")
    if hashlib.sha256(raw_bytes).hexdigest() != data.get("sha256_file"):
        raise ValueError("network profile sha256_file mismatch")

    topology = data.get("topology")
    if not isinstance(topology, list) or not topology:
        raise ValueError("network profile topology must be a non-empty list")
    lanes_by_road: dict[int, int] = {}
    roles: set[str] = set()
    for item in topology:
        if not isinstance(item, dict):
            raise ValueError("network profile topology items must be objects")
        road, lanes, role = item.get("road"), item.get("lanes"), item.get("role")
        if not _is_int(road) or road <= 0 or not _is_int(lanes) or lanes <= 0:
            raise ValueError("network profile topology road/lanes must be positive integers")
        if role not in _PROFILE_ROLES:
            raise ValueError(f"network profile role must be one of {_PROFILE_ROLES}")
        if road in lanes_by_road:
            raise ValueError(f"network profile repeats road {road}")
        lanes_by_road[road] = lanes
        roles.add(role)
    if roles != set(_PROFILE_ROLES):
        raise ValueError(f"network profile topology must cover roles {_PROFILE_ROLES}")

    trainer = data.get("trainer")
    if not isinstance(trainer, dict):
        raise ValueError("network profile trainer must be an object")
    rsu_id = trainer.get("rsu_id")
    if not isinstance(rsu_id, str) or not rsu_id.strip():
        raise ValueError("network profile trainer.rsu_id must be a non-empty string")

    def _roads(key: str) -> list[int]:
        value = trainer.get(key)
        if not isinstance(value, list) or not value:
            raise ValueError(f"network profile trainer.{key} must be a non-empty list")
        if any(not _is_int(item) or item <= 0 for item in value):
            raise ValueError(f"network profile trainer.{key} values must be positive integers")
        return list(value)

    edges = _roads("edges")
    target = _roads("target")
    mainline_lanes = _roads("mainline_lanes")
    referenced = set(edges) | set(target)
    for key in ("ramp_edge", "ramp_extension_edge", "downstream_edge"):
        value = trainer.get(key)
        if not _is_int(value) or value <= 0:
            raise ValueError(f"network profile trainer.{key} must be a positive integer")
        referenced.add(value)
    missing = sorted(referenced - set(lanes_by_road))
    if missing:
        raise ValueError(f"network profile trainer references unknown roads: {missing}")

    extension_lane = trainer.get("ramp_extension_lane")
    if not _is_int(extension_lane) or extension_lane <= 0:
        raise ValueError("network profile trainer.ramp_extension_lane must be a positive integer")
    extension_road = int(trainer["ramp_extension_edge"])
    if extension_lane > lanes_by_road[extension_road]:
        raise ValueError(
            f"network profile ramp_extension_lane {extension_lane} exceeds road {extension_road} lanes"
        )
    widest_mainline = max(lanes_by_road[road] for road in edges)
    if max(mainline_lanes) > widest_mainline:
        raise ValueError("network profile mainline_lanes exceed the widest observed road")

    return {
        "network_id": network_id,
        "canonical_path": str(canonical.relative_to(repo_root())).replace("\\", "/"),
        "sha256_file": data["sha256_file"],
        "rsu_id": rsu_id,
        "edges": edges,
        "mainline_lanes": mainline_lanes,
        "target": target,
        "ramp_edge": int(trainer["ramp_edge"]),
        "ramp_extension_edge": extension_road,
        "ramp_extension_lane": extension_lane,
        "downstream_edge": int(trainer["downstream_edge"]),
        "timing": validate_profile_timing(data.get("timing")),
    }


def trainer_cli_args(profile: dict) -> list[str]:
    """把 profile 的路网观测口径展开成训练程序命令行参数。

    训练程序已参数化这些道路/车道编号；不显式传参就会退回 highM 默认值，
    在别的路网上表现为「通信观测道路不存在」。
    """
    return [
        "--rsu_id", profile["rsu_id"],
        "--edges", *[str(edge) for edge in profile["edges"]],
        "--mainline_lanes", *[str(lane) for lane in profile["mainline_lanes"]],
        "--target", *[str(edge) for edge in profile["target"]],
        "--ramp_edge", str(profile["ramp_edge"]),
        "--ramp_extension_edge", str(profile["ramp_extension_edge"]),
        "--ramp_extension_lane", str(profile["ramp_extension_lane"]),
        "--downstream_edge", str(profile["downstream_edge"]),
        "--throughput_edge", str(profile["timing"]["throughput_edge"]),
    ]


def seed_value(value: object, name: str) -> str:
    """Return a canonical ``default`` / decimal u64 seed string."""
    if value == "default":
        return "default"
    if (
        not isinstance(value, str)
        or _CANONICAL_SEED_RE.fullmatch(value) is None
        or int(value) >= 2**64
    ):
        raise ValueError(f"{name} must be 'default' or a canonical decimal u64 string")
    return value


def demand_seed_value(value: object, name: str) -> str:
    """Backward-compatible name for the canonical demand/interaction seed grammar."""
    return seed_value(value, name)


def client_seed(plan: dict) -> int:
    """Return the training-client PRNG seed from a plan (default 42)."""
    value = plan.get("client_seed", 42)
    low, high = integer_bounds("client_seed")
    if not _is_int(value) or not low <= value <= high:
        raise ValueError(f"plan.client_seed must be an integer in {low}..{high}")
    return value


def normalize_scenario(value: object) -> dict:
    """Validate and normalize one policy-independent scenario definition.

    场景的 pct 语义是「两条入口 × 三个时段」共 6 条 carInput。``network`` 可选，
    给出时是本仓相对路径（如 ``networks/multi_entry_exit_highway.xml``）；缺省时
    由调用方沿用 highM。
    """
    if not isinstance(value, dict):
        raise ValueError("plan.scenario must be an object")
    allowed = {"id", "split", "mainline_pct", "ramp_pct", "demand_seed", "interaction_seed", "network"}
    unknown = sorted(set(value) - allowed)
    if unknown:
        raise ValueError(f"plan.scenario has unknown keys: {', '.join(unknown)}")
    scenario_id = value.get("id")
    if not isinstance(scenario_id, str) or not SCENARIO_ID_RE.fullmatch(scenario_id):
        raise ValueError("plan.scenario.id must match [A-Za-z0-9][A-Za-z0-9_-]{0,63}")
    split = value.get("split")
    if split not in SCENARIO_SPLITS:
        raise ValueError(f"plan.scenario.split must be one of {SCENARIO_SPLITS}")
    network = value.get("network")
    if network is not None:
        if not isinstance(network, str) or not network.strip():
            raise ValueError("plan.scenario.network must be a non-empty string")
        network = network.strip()
        if network.startswith(("/", "\\")) or ".." in network.split("/"):
            raise ValueError("plan.scenario.network 须为仓库相对路径且不得含 ..")

    def pct_list(raw: object, name: str) -> list[int]:
        if _is_int(raw) and raw > 0:
            return [raw, raw, raw]
        if (
            isinstance(raw, (list, tuple))
            and len(raw) == 3
            and all(_is_int(v) and v > 0 for v in raw)
        ):
            return list(raw)
        raise ValueError(f"{name} must be a positive integer or a list of 3 positive integers")

    mainline = pct_list(value.get("mainline_pct"), "plan.scenario.mainline_pct")
    ramp = pct_list(value.get("ramp_pct"), "plan.scenario.ramp_pct")
    demand_seed = seed_value(
        value.get("demand_seed", "default"), "plan.scenario.demand_seed"
    )
    interaction_seed = seed_value(
        value.get("interaction_seed", "default"), "plan.scenario.interaction_seed"
    )
    return {
        "id": scenario_id,
        "split": split,
        "mainline_pct": mainline,
        "ramp_pct": ramp,
        "demand_seed": demand_seed,
        "interaction_seed": interaction_seed,
        "network": network,
    }


def scenario_volumes(scenario: dict, volumes: object = None) -> tuple[int, ...]:
    """Return effective carInput volumes after rounding for a scenario.

    ``volumes`` 是依据路网实际 carInput 顺序的基准卷值；缺省沿用 highM 六卷值。
    条数必须与场景 pct 总数（6）一致，不做 zip 静默截断。
    """
    scene = normalize_scenario(scenario)
    pcts = scene["mainline_pct"] + scene["ramp_pct"]
    base = HIGHM_VOLUMES if volumes is None else tuple(volumes)
    if len(base) != len(pcts):
        raise ValueError(
            f"场景模式要求路网恰有 {len(pcts)} 条 carInput（两条入口 × 三个时段），"
            f"实际 {len(base)} 条；请改用 net_path 加需求倍率"
        )
    return tuple((v * p + 50) // 100 for v, p in zip(base, pcts))


def scenario_seed(plan: dict) -> str:
    """Validate a scenario identifier before launch or manifest replay."""
    if isinstance(plan, dict) and "scenario" in plan:
        return normalize_scenario(plan["scenario"])["demand_seed"]
    return demand_seed_value(plan.get("demand_seed", "default"), "plan.demand_seed")


def normalize_plan(payload: object) -> dict:
    """Validate a raw plan object and return the one canonical plan shape."""
    if not isinstance(payload, dict):
        raise ValueError("plan must be a JSON object")
    if payload.get("schema_version") != PLAN_SCHEMA_VERSION:
        raise ValueError(f"plan schema_version must be {PLAN_SCHEMA_VERSION}")
    experiment_id = payload.get("experiment_id")
    if not isinstance(experiment_id, str) or not experiment_id.strip():
        raise ValueError("plan.experiment_id must be a non-empty string")
    if payload.get("template") != TEMPLATE:
        raise ValueError(f"only the {TEMPLATE} template is supported")
    engine = payload.get("engine")
    if engine not in ENGINES:
        raise ValueError("plan.engine must be java or rust")

    scenario = None
    network = payload.get("network")
    net_path = payload.get("net_path")
    profile_timing = None
    if network is not None:
        if not isinstance(network, str) or not network.strip():
            raise ValueError("plan.network must be a non-empty profile path")
        profile = load_network_profile(repo_root() / network.strip())
        derived = str((repo_root() / profile["canonical_path"]).resolve())
        if net_path is not None and net_path != derived:
            raise ValueError("plan.network and plan.net_path must not both be set")
        net_path = derived
        profile_timing = profile["timing"]
    if net_path is not None:
        if not isinstance(net_path, str) or not net_path.strip():
            raise ValueError("plan.net_path must be a non-empty string")
        net_path = net_path.strip()

    if "scenario" in payload:
        conflicts = [key for key in ("demands", "seeds", "demand_seed", "net_path", "network") if key in payload]
        if conflicts:
            raise ValueError(
                "plan with scenario must not set demands, seeds, demand_seed, net_path, or network"
            )
        if engine != "rust":
            raise ValueError("plan.scenario requires the rust engine")
        scenario = normalize_scenario(payload["scenario"])
        demands = seeds = None
        demand_seed = scenario["demand_seed"]
    else:
        demands = payload.get("demands")
        if (
            not isinstance(demands, list)
            or not demands
            or any(not _is_int(v) or v <= 0 for v in demands)
        ):
            raise ValueError("plan.demands must be a non-empty list of positive integers")
        if len(set(demands)) != len(demands):
            raise ValueError("plan.demands must not repeat")
        if net_path and any(pct not in _DEFAULTS["demands"] for pct in demands):
            raise ValueError(f"plan.net_path requires demands from {_DEFAULTS['demands']}")
        seeds = payload.get("seeds")
        if engine == "java":
            if seeds != ["uncontrolled"]:
                raise ValueError("java plan seeds must be ['uncontrolled']")
        elif not isinstance(seeds, list) or not seeds:
            raise ValueError("plan.seeds must be a non-empty list")
        else:
            normalized = []
            for seed in seeds:
                normalized.append(seed_value(seed, "plan.seeds entry"))
            if len(set(normalized)) != len(normalized):
                raise ValueError("plan.seeds must not repeat")
            seeds = normalized
        demand_seed = demand_seed_value(payload.get("demand_seed", "default"), "plan.demand_seed")

    speeds = payload.get("speeds")
    if (
        not isinstance(speeds, list)
        or not speeds
        or any(not _is_int(v) or v not in SPEEDS for v in speeds)
    ):
        raise ValueError(f"plan.speeds must be a non-empty subset of {SPEEDS}")
    if len(set(speeds)) != len(speeds):
        raise ValueError("plan.speeds must not repeat")
    repeats_low, repeats_high = integer_bounds("repeats")
    repeats = payload.get("repeats", 1)
    if not _is_int(repeats) or not repeats_low <= repeats <= repeats_high:
        raise ValueError(f"plan.repeats must be an integer in {repeats_low}..{repeats_high}")
    client = client_seed(payload)
    timing = profile_timing if profile_timing is not None else validate_timing(
        payload.get("timing", default_timing())
    )

    normalized = {
        "schema_version": PLAN_SCHEMA_VERSION,
        "experiment_id": experiment_id.strip(),
        "template": TEMPLATE,
        "engine": engine,
    }
    if scenario is not None:
        normalized["scenario"] = scenario
    else:
        normalized["demand_seed"] = demand_seed
        normalized["demands"] = list(demands)
        normalized["seeds"] = list(seeds)
    normalized["speeds"] = list(speeds)
    normalized["repeats"] = repeats
    normalized["client_seed"] = client
    normalized["timing"] = timing
    if network is not None:
        normalized["network"] = network.strip()
    if net_path is not None:
        normalized["net_path"] = net_path
    return normalized


def load_plan(path: str | Path) -> dict:
    """Read and validate a plan; timing is frozen to the standard schedule."""
    payload = json.loads(Path(path).read_text(encoding="utf-8-sig"))
    return normalize_plan(payload)


def plan_tasks(plan: dict, *, dir_style: str = "sweep") -> list[dict]:
    """Expand a plan into task descriptors (stable order)."""
    if dir_style not in ("sweep", "task_id"):
        raise ValueError("dir_style must be 'sweep' or 'task_id'")
    plan = normalize_plan(plan)
    tasks = []
    index = 0
    if "scenario" in plan:
        scene = plan["scenario"]
        for speed, repeat in product(plan["speeds"], range(1, plan["repeats"] + 1)):
            index += 1
            seed = scene["interaction_seed"]
            stem = f"sc{scene['id']}_s{seed}_v{speed}_r{repeat}"
            tasks.append({
                "index": index,
                "task_id": f"rust_{stem}",
                "dir": stem,
                "demand_pct": 100,
                "seed": seed,
                "speed_kmh": speed,
                "repeat": repeat,
                "demand_seed": scene["demand_seed"],
                "client_seed": plan["client_seed"],
                "scenario_id": scene["id"],
                "split": scene["split"],
                "mainline_pct": list(scene["mainline_pct"]),
                "ramp_pct": list(scene["ramp_pct"]),
                "net_file": f"sc{scene['id']}.xml",
            })
        return tasks
    for demand, seed, speed, repeat in product(
        plan["demands"], plan["seeds"], plan["speeds"], range(1, plan["repeats"] + 1)
    ):
        index += 1
        task_id = tr.task_id_for(plan["engine"], demand, seed, speed, repeat)
        scenario = plan.get("demand_seed", "default")
        suffix = "" if scenario == "default" else f"_ds{scenario}"
        dir_name = (
            task_id + suffix
            if dir_style == "task_id"
            else f"d{demand}_s{seed}_v{speed}_r{repeat}{suffix}"
        )
        tasks.append({
            "index": index,
            "demand_seed": scenario,
            "client_seed": plan["client_seed"],
            "task_id": task_id + suffix,
            "dir": dir_name,
            "demand_pct": demand,
            "seed": seed,
            "speed_kmh": speed,
            "repeat": repeat,
            **({"network": plan["network"]} if "network" in plan else {}),
        })
    return tasks
