#!/usr/bin/env python
"""gate.py —— 一键门禁：把 `AGENTS.md` §4 的 8 条出口门收成 `--fast` / `--full` 两条命令。

**手抄的数字不是判据** ⇒ 硬常量全部写成本文件顶部常量、一个都不从文档读：否则文档漂移时判据跟着漂，
等于没判据。

`--fast`（提交前 ≈30 s）= build → warnings → tests → test_names → doc_sync；`--full`（收尾，并发默认 4 路）=
`--fast` 五段 + python → g1 → proto_smoke → corpora → bands → self_test → switches → deps → churn → api_surface。
**`--fast` 明确不含变更量核算**：`churn` 读 `git show -w --numstat HEAD`（**本票 commit**），而 `--fast`
是**提交前**跑的 —— 那时该 commit 还不存在，读到的是上一票的改动面，只会得到「看起来核算过」的假绿
（`AGENTS.md` §4 第 8 条末段要求的分工）。
`api_surface` 同理只在 `--full`（`scripts/api_surface_check.py` 比较 `HEAD^..HEAD` 的显式 `pub` 项，
拦「纯搬移」偷偷收窄公共 API）。

**并发**：`build`/`warnings` 先跑（一段 cargo build 同时产出两判据），
`tests` 串行跑（保留「build FAIL / tests FAIL ⇒ 后续段跳过」的早停语义），其余互不依赖的段
（g1 / proto_smoke / corpora / bands / self_test / switches / deps / churn / api_surface / doc_sync / test_names）
用线程池并发执行（`--jobs N`，默认 4；`--jobs 1` 回到串行）。各段临时文件互不重名，`proto_smoke`
在 gate 内固定用 7061/7062 端口（默认 7033/7036 会与语料 m4_dcp 的 7036 撞端口）；
**汇总顺序仍按 `SEGMENTS_FULL`**，逐段输出缓冲后按该顺序打印。

三值退出码：`0` 全 PASS；`1` 有 FAIL（逐段打印 Expected/Actual）；`2` **无法判定**（缺 `target/release`
产物、缺 `runs/highM_decoded.xml`、缺语料、git 不可用）。两值分不开「判过了且不合格」与「压根没判成」，
而后者是最危险的假绿（本仓知识库〈防漏项门禁的假绿比不设门禁更危险〉）；`1` 优先于 `2`（红已确定）。

`--self-test` 沿用同一套三值契约，但 `2` 有两种成因：①**无法判定**；②**样本过期**（`SELF_CASES` 的
`assumes` 声明值 ≠ 常量当前值 ⇒ 样本与常量对不上、判据根本没被对照）。后者独立成 `2` 是为了把
「常量变了」与「判据坏了」分开。

G1 轨迹（约 84 MB）与冒烟日志/结果目录全写**系统临时目录**、`finally` 删净；脚本**不写 `runs/`**
（基准数据目录，`AGENTS.md` §6）。注入点 `--expect-g1` / `--expect-g1-bytes` / `--root` / `--only`
只换输入、不改聚合语义；`--self-test` 用手写字面量锁住判据两侧，删掉任一判据体它立刻报红。

**`tests` 段的红日志**：`tests` 段**非 PASS**（FAIL 或无法判定）时，原始 `cargo test` 输出写到
`<仓库根>/.scratch/gate/cargo_test.log`（`--log-dir` 可改），并在结论 `detail` 里点名失败用例与
`panicked at` 位置。**PASS 不写、也不动已有文件** —— 重跑全绿不得覆盖上一次的红日志。目录不可建 /
不可写只提示、不改判据。落盘是诊断面：它不参与任何判定，也不能让脚本崩掉。

用法::

    python tools/gate.py --fast
    python tools/gate.py --full
    python tools/gate.py --full --only g1 --expect-g1 0000
    python tools/gate.py --fast --only tests --log-dir .scratch/gate
    python tools/gate.py --self-test
"""
from __future__ import annotations

import argparse
import difflib
import hashlib
import importlib.util
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import traceback
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, replace
from datetime import datetime
from pathlib import Path
from typing import Callable, Sequence

from _spawn import no_window

__all__ = [
    "CORPORA", "CORPUS_COUNT", "DEP_BASE_COMMIT", "G1_BYTES", "G1_SHA256", "HUMAN_LINE_MAX",
    "LS_SWITCH_COUNT", "PROTO_SMOKE_ASSERTS", "SELF_CASES", "SEGMENTS_EXTRA", "SEGMENTS_FAST",
    "SEGMENTS_FULL", "Verdict", "WARNING_MAX",
    "aggregate", "count_warnings", "failed_test_summary",
    "judge_api_surface", "judge_churn", "judge_deps", "judge_exit", "judge_g1", "judge_smoke",
    "judge_switches", "judge_tests", "judge_warnings", "main", "parse_numstat", "render",
]

# ---------------------------------------------------------------- 硬常量（写死，不读文档）

#: G1 默认轨迹：`traj_diag runs/highM_decoded.xml 3700 <csv>` 的产物指纹（SHA256 + 字节数双判据）。
#: 来源 `AGENTS.md` §4 第 7 条。当前值、字节数与历史坐标（含回退装置的旧值）以
#: `PROJECT_REFERENCE.md` §2.3 为唯一权威处；本常量是独立物理判据，由 `scripts/doc_sync.py --check`
#: 的「G1 副本一致性」段（G1a–G1d）与文档双端互校（脚本不读文档、文档不抄脚本；不一致时两端取值
#: 同时打印、由人裁定改哪端）。
G1_SHA256 = "447232A8E869E9EF03A76674C119223303E93D9254E70B9DE29FD424AB920EAB"
G1_BYTES = 89_437_420
G1_NET, G1_SECONDS = "runs/highM_decoded.xml", 3700

#: `proto_smoke` 与 `corpora` 段的路网：入库的 canonical 主路网，任何克隆都有。它与
#: `tools/proto_smoke.py` 的本机默认路网、与 CI 从 golden 派生的无检测器路网字节相同，所以门禁不依赖
#: 任何本机绝对路径；CI 可用 `--corpora-net` 覆盖。
SMOKE_NET = "networks/highM.xml"

#: `bands` 段的**带定义指纹**：`r5_accept.bands_fingerprint()` = 目标带边界 + 指标口径分配的内容哈希。
#: `band_selfcheck.py` 只防「原版自己出带」，防不住「为了让我们的配置通过而单侧放宽带」——
#: 那种情况下原版仍进带、门禁仍绿。指纹让任何带改动都必须同步改这里：合法重锚会同时更新两处；
#: 只为放水的改动会因指纹未同步而 FAIL。
#: 计算：`python -c "import sys;sys.path.insert(0,'tools');import r5_accept as r;print(r.bands_fingerprint())"`
BANDS_FINGERPRINT = "024c5c7c0b669faa66ebbbadc950d53d5e02e3800f3ca5bcf4b542318b605e93"

#: `^warning:` 上限 = **0**（现状实测 0）。上限职责是防回归：任何新增 warning 直接 FAIL；
#: 确需保留时在源码消除或用 `#[allow(..)]` 并说明理由，不放宽本常量。
WARNING_MAX = 0

#: 源码 `LS_*` 去重个数（§4 第 7 条；「零新增」是默认纪律，放开需用户批准并在 AGENTS.md 登记）。
#: 口径**复用 `scripts/doc_sync.py` 的 `SWITCH_RE`**（动态加载），不在本文件写第二份正则 ——
#: 两处分叉时「开关数」会出现两个数。
#: **`LS_*` 计数的唯一权威处 = `CODE_WIKI.md` §6 的 `env_switch_count` 机械标记**
#: （`doc_sync --write` 从源码去重重算 ⇒ 不会过期）。本常量的职责是**独立物理判据**：
#: 它不读文档，由 `scripts/doc_sync.py --check` 的「`LS_*` 副本一致性」段与标记互校
#: （源码去重 / 本常量 / §6 标记 三端同值；不一致时两端取值同时打印、由人裁定改哪端）。
#: 不能从文档读的理由：文档是本常量的互校对象，判据若从文档取值就失去独立的一端，文档漂移时判据
#: 跟着漂。⇒ 改开关后**两处都要同步**：跑 `doc_sync --write` 重算标记，再改本常量。
LS_SWITCH_COUNT = 36
#: 测试删改守卫 = `test_names` 段（`tools/test_name_diff.py` + `tools/test_name_baseline.json`）；
#: `judge_tests` 只判「测试实际跑起来且全绿」，不再维护会过期的 passed 数地板。
#: `proto_smoke.py` 断言项数 + 对拍语料份数（§4 第 6 条：不得带着少掉的断言通过；清单加一行 + 份数同步
#: 改，两者必须是同一份清单）。
PROTO_SMOKE_ASSERTS, CORPUS_COUNT = 211, 7
#: §4 第 8 条：人写逻辑行上限（**阻断**）。口径 = `git show -w --numstat`（忽略纯空白）扣除
#: 机械行（`MECHANICAL_ROOTS` 与 `MARKER_FILES` 标记块）后，各侧相加 ≤ 1000；> 即 FAIL。
#: 机械性搬移例外须人工在证据里贴 `git diff --color-moved=blocks <基线>`，门禁不解析 ANSI 染色。
HUMAN_LINE_MAX = 1000
#: §4 第 7 条「`Cargo.toml`/`Cargo.lock` 除本 crate 自身 version 外零 diff」的**批基线**（「零 diff」相对
#: 批基线而言）。换批时改这一行 —— 本脚本唯一的日期敏感常量。
#: 取值 = 本库初始提交。两侧只允许本 crate 自身的 `version` 行不同（`_mask_own_version` 遮蔽它），
#: 理由仍是零新增依赖：依赖集合与版本一个都不能动。
DEP_BASE_COMMIT = "0fb455f82ed77bbd62e350b2f0518bfe3cb1f49c"
DEP_FILES = ("Cargo.toml", "Cargo.lock")
#: `doc_sync --write` 派生的机械语料目录（§4 第 8 条：不进人写分母）；`MARKER_FILES` = 带标记块的文档，
#: 块**内**的重算行按机械计、块外叙述仍按人写计。
MECHANICAL_ROOTS, MARKER_FILES = ("tools/golden/", "wiki/test-list.md"), ("CODE_WIKI.md",)
#: 门禁与 CI 共用。M1 是命令目录，M3 是按命令组织的道路语料，其余走 M2。
_M1 = "tools/golden/m1_cmds"
_M3 = "tools/golden/m3_roads.json"
_DCP = "tools/golden/m4_datacapture/m4_dcp.json"
CORPORA: tuple[str, ...] = (
    _M1, "tools/golden/m2_signals.json", _M3, _DCP, "tools/golden/m4_datacapture/m4_empty.json",
    "tools/golden/m5_obstacles/m5_obstacles.json", "tools/golden/m6_people_nmv/m6_people_nmv.json")

SEGMENTS_FAST = ("build", "warnings", "tests", "test_names", "doc_sync")
SEGMENTS_EXTRA = ("python", "g1", "proto_smoke", "corpora", "bands", "self_test", "switches", "deps", "churn",
                  "api_surface")
SEGMENTS_FULL = SEGMENTS_FAST + SEGMENTS_EXTRA
PASS, FAIL, UNDETERMINED, PARTIAL = "PASS", "FAIL", "无法判定", "部分"

_WARNING_LINE = re.compile(r"^warning:", re.M)  # 与 §4 第 7 条 Select-String 同口径
_TEST_RESULT = re.compile(r"test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored")
#: ANSI CSI 转义序列（`CARGO_TERM_COLOR=always` 下 `cargo test/build` 会给 test result/warning
#: 行套颜色；CI 的 GitHub runner 设置了该环境变量，不剥离就会把 `test result:`/`warning:` 判丢）。
_ANSI_ESCAPE = re.compile(r"\x1b\[[0-9;?]*[ -/]*[@-~]")
#: 失败用例点名（`failed_test_summary`）：逐条用例行 `test <名> ... FAILED`（结尾 `failures:`
#: 名单按缩进解析，见函数体）；panic 位置取 `panicked at <位置>` 行（位置形如 `src/x.rs:12:5:`）。
_TEST_FAILED_LINE = re.compile(r"^test (\S+) \.\.\. FAILED\b")
_PANIC_SITE = re.compile(r"panicked at (\S+)")
#: `detail` 里最多点名的 panic 位置数（够定位即可，不让结论行被刷屏）。
_PANIC_SITES_MAX = 5
#: `tests` 段红日志的文件名（目录由 `--log-dir` 给，默认 `<仓库根>/.scratch/gate`）。
TEST_LOG_NAME = "cargo_test.log"
_SMOKE_PASS, _SMOKE_SUM = re.compile(r"通过 (\d+)/(\d+)"), re.compile(r"分节之和 (\d+) == 总 (\d+)：一致")
_NUMSTAT = re.compile(r"^(\d+|-)\t(\d+|-)\t(.+)$")
_MARKER_BEGIN, _MARKER_END = "<!-- doc_sync:begin", "<!-- doc_sync:end -->"
#: `deps` 段遮蔽本 crate 自身 version 行的三条字面量：本 crate 的 `name` 行、`version` 行、遮蔽占位。
_OWN_NAME_LINE = re.compile(r'name\s*=\s*"liikesim-rs"\s*$')
_VERSION_LINE = re.compile(r"version\s*=")
_OWN_VERSION_MASK = 'version = "<own>"'


@dataclass(frozen=True)
class Verdict:
    """一段门禁的结论：判成什么、期望什么、实际什么、不通过时怎么处置。"""

    name: str
    status: str
    expected: str
    actual: str
    detail: str = ""

    def line(self) -> str:
        """渲染成一行 `[状态] 段名 期望 … / 实际 …`。"""
        return f"[{self.status}] {self.name:<12} 期望 {self.expected} / 实际 {self.actual}"


def _v(name: str, ok: bool, expected: str, actual: str, detail: str = "") -> Verdict:
    """PASS / FAIL 两态结论的简写（`ok` 为假时 `detail` 说明怎么处置）。"""
    return Verdict(name, PASS if ok else FAIL, expected, actual, "" if ok else detail)

# ---------------------------------------------------------------- 判据（纯函数，自检覆盖）


def strip_ansi(output: str) -> str:
    """剥离 ANSI CSI 转义（保留文本），供解析 `cargo` 的彩色输出。"""
    return _ANSI_ESCAPE.sub("", output)


def count_warnings(output: str) -> int:
    """统计编译器输出里以 `warning:` 开头的行数（先剥离 ANSI 颜色，CI `CARGO_TERM_COLOR=always`）。"""
    return len(_WARNING_LINE.findall(strip_ansi(output)))


def judge_warnings(count: int) -> Verdict:
    """`count ≤ WARNING_MAX`（现 0）为 PASS；超过即有 warning 判 FAIL（可失败性三态之二）。"""
    return _v("warnings", count <= WARNING_MAX, f"^warning: ≤ {WARNING_MAX}", str(count),
              "警告上升：先查是不是新的真死代码，别先动上限（AGENTS.md §4 第 7 条）")


def failed_test_summary(output: str) -> str:
    """失败用例的点名摘要：`失败用例（N）：a, b；panic 位置：src/x.rs:1:2`；取不到任何失败痕迹返回空串。

    两种来源互为兜底（TD-262，批次 202 / T-960）：① 逐条用例行 `test <名> ... FAILED`；② 每个 target
    结尾的 `failures:` 缩进名单（逐条用例行被过滤掉时它仍在）。先剥 ANSI —— CI 的
    `CARGO_TERM_COLOR=always` 会给 `FAILED` 套色。`---- <名> stdout ----` 分隔行与 `failures:` 标题本身
    不是用例名：名单在第一条**非缩进**行处结束，stdout 块里缩进的 `left: 1` 之类不会被当成名。
    panic 位置另列（最多 `_PANIC_SITES_MAX` 个），只用于把人引到日志里的那一段。
    """
    names: list[str] = []
    panic_sites: list[str] = []
    in_list = False
    for raw in strip_ansi(output).splitlines():
        line = raw.rstrip()
        if line.strip() == "failures:":
            in_list = True
            continue
        if in_list:
            if not line.strip():
                continue
            if line.startswith(" "):
                names.append(line.strip())
                continue
            in_list = False
        m = _TEST_FAILED_LINE.match(line.strip())
        if m:
            names.append(m.group(1))
        p = _PANIC_SITE.search(line)
        if p:
            panic_sites.append(p.group(1).rstrip(":"))  # libtest 的位置带尾冒号（`src/x.rs:12:5:`）
    if not names and not panic_sites:
        return ""
    parts = []
    if names:
        unique = list(dict.fromkeys(names))
        parts.append(f"失败用例（{len(unique)}）：{', '.join(unique)}")
    if panic_sites:
        unique_sites = list(dict.fromkeys(panic_sites))
        parts.append(f"panic 位置：{', '.join(unique_sites[:_PANIC_SITES_MAX])}")
    return "；".join(parts)


def judge_tests(returncode: int, output: str) -> Verdict:
    """`exit 0`、全部 target `failed == 0`、累加 `passed > 0`、至少一行 `test result:` 才 PASS；找不到汇总行 ⇒ 无法判定。

    `cargo test` 会为每个 target 各打一行 `test result:`，`passed`/`failed`/`ignored` 按所有汇总行累加
    （只看第一行会让 bin target 的测试逃出门禁）。测试删改由 `test_names` 段守卫，不再维护
    passed 数地板（地板会过期成「防雪崩」假绿）；`passed == 0` 防「测试全被 `#[ignore]` 或整体
    cfg 掉」时 tests/test_names 两段同时静默通过（现存 1 条 doc-test ignored 不影响）。
    """
    passed = failed = ignored = 0
    saw_result = False
    for line in strip_ansi(output).splitlines():
        m = _TEST_RESULT.search(line)
        if m:
            saw_result = True
            passed += int(m.group(1))
            failed += int(m.group(2))
            ignored += int(m.group(3))
    expected = "exit 0 / failed 0 / passed > 0（至少一行 test result:）"
    actual = f"exit {returncode} / passed {passed} / failed {failed} / ignored {ignored}"
    if not saw_result:
        return Verdict("tests", UNDETERMINED, expected,
                       f"exit {returncode}，输出里找不到 `test result:` 行",
                       "测试没跑起来 ≠ 测试全绿（编译失败/参数错都落到这里）")
    shortfalls: list[str] = []
    if returncode != 0:
        shortfalls.append(f"exit {returncode} ≠ 0")
    if failed != 0:
        shortfalls.append(f"failed {failed} ≠ 0")
    if passed == 0:
        shortfalls.append("passed == 0")
    ok = not shortfalls
    summary = failed_test_summary(output)
    detail = f"不达标：{'；'.join(shortfalls)}。修复到全绿" if shortfalls else ""
    if summary:
        detail = f"{detail}。{summary}" if detail else summary
    return _v("tests", ok, expected, actual, detail)


def judge_exit(name: str, expected: str, returncode: int, output: str = "") -> Verdict:
    """命令 exit 0 为 PASS（`build` 段与各语料对拍用）。"""
    tail = "" if returncode == 0 else "：" + " ".join(
        ln.strip() for ln in output.splitlines() if ln.strip())[-160:]
    return _v(name, returncode == 0, expected, f"exit {returncode}{tail}",
              "照上方输出处置（漂移类问题见各工具自带的处置提示）")


def judge_bands_fp(actual: str | None, expect: str = BANDS_FINGERPRINT) -> Verdict:
    """`bands` 段的第二判据：带定义指纹必须等于常量（`expected` 可注入，供自检）。

    `actual is None` = 无法加载 `tools/r5_accept.py` ⇒ 无法判定（不是 PASS、也不是 FAIL）。
    """
    if actual is None:
        return Verdict("bands", UNDETERMINED, f"带定义指纹 == {expect[:12]}…",
                       "加载 tools/r5_accept.py 失败", "缺工具 ⇒ 无法判定")
    return _v("bands", actual == expect, f"带定义指纹 == {expect[:12]}…", f"{actual[:12]}…",
              "带定义被改而 gate.py 的 BANDS_FINGERPRINT 未同步：合法重锚要两处一起改；"
              "只是为了让我们的配置通过而放宽带 ⇒ 不允许（TD-148-③）")


def judge_g1(sha256: str, size: int, expect_sha: str, expect_bytes: int) -> Verdict:
    """SHA256 **与**字节数都等于期望值才 PASS（缺一不可）。

    字节数是独立的第二判据：只比哈希时「产物被截断却被重新算过」看不出来，只比字节数时任何等长改动都会
    漏；两者一起比才是 `AGENTS.md` §1 的「逐字节」口径。
    """
    return _v("g1", sha256.upper() == expect_sha.upper() and size == expect_bytes,
              f"{expect_sha.upper()} / {expect_bytes} B", f"{sha256.upper()} / {size} B",
              "默认轨迹变了：本批硬前提是 G1 逐字节冻结（CONSENSUS §1 第 1 条）")


def judge_smoke(returncode: int, output: str) -> Verdict:
    """exit 0 **且**总项数 == [`PROTO_SMOKE_ASSERTS`] 且 `分节之和 == 总` 一致。

    §4 第 6 条原文「不得带着少掉的断言通过」⇒ 只看 exit 0 不够，必须核对末尾自打印的两行。
    """
    hit = _SMOKE_PASS.search(output)
    if hit is None:
        return Verdict("proto_smoke", UNDETERMINED, f"exit 0 且 {PROTO_SMOKE_ASSERTS} 项通过",
                       f"exit {returncode}，输出里找不到 `通过 N/N` 汇总行",
                       "冒烟没跑起来 ≠ 冒烟全绿")
    passed, total = int(hit.group(1)), int(hit.group(2))
    consistent = _SMOKE_SUM.search(output) is not None
    detail = ""
    if returncode == 0 and not consistent:
        detail = "分节之和与总数不一致（有断言未分组）⇒ 不得通过"
    elif returncode == 0 and total != PROTO_SMOKE_ASSERTS:
        detail = (f"断言数 {total} ≠ {PROTO_SMOKE_ASSERTS}：不得悄悄删断言；确属新增则同步改 "
                  "AGENTS.md §4 第 6 条与本文件的 PROTO_SMOKE_ASSERTS")
    return _v("proto_smoke", returncode == 0 and passed == total == PROTO_SMOKE_ASSERTS and consistent,
              f"exit 0 / {PROTO_SMOKE_ASSERTS} 项通过 / 分节之和一致",
              f"exit {returncode} / 通过 {passed}/{total} / 分节之和一致={consistent}", detail)


def judge_switches(names: set[str]) -> Verdict:
    """去重后**恰好**等于 [`LS_SWITCH_COUNT`]（双向判：多了不许新增，少了要说明）。"""
    return _v("switches", len(names) == LS_SWITCH_COUNT, f"LS_* == {LS_SWITCH_COUNT}",
              f"{len(names)}" + (f"（{', '.join(sorted(names))}）" if names else ""),
              "增减开关都要先改 AGENTS.md §4 第 7 条并说明理由（本批共识：零新增）")


def judge_deps(diff_text: str | None, base: str) -> Verdict:
    """两侧各自遮蔽本 crate 自身 `version` 行后的 diff（[`_deps`]）为空才 PASS；`None`（文本没取到）⇒ 无法判定。

    `None` 绝不等于「没有 diff」—— 把「git 跑不起来」当成「零 diff」是本脚本最想防的假绿。
    """
    if diff_text is None:
        return Verdict("deps", UNDETERMINED, f"{base[:9]} 起 Cargo 除本 crate 自身 version 外零 diff",
                       "git 不可用或批基线不可解析", "git 跑不起来时不给结论")
    empty = not diff_text.strip()
    return _v("deps", empty, f"{base[:9]} 起 {' '.join(DEP_FILES)} 除本 crate 自身 version 外零 diff",
              "空" if empty else diff_text.strip().replace("\n", " "),
              "零新增依赖是本批硬门（Cargo.toml / Cargo.lock 除本 crate 自身 version 外零 diff）")


def judge_api_surface(returncode: int, output: str = "") -> Verdict:
    """`api_surface` 段（/retro #3）：`scripts/api_surface_check.py` 的三值退出码映射。

    `0` = 无未声明 public 项移除/收窄且纯搬移声明不矛盾；`1` = 有违规；`2` = **无法判定**
    （git 不可用 / 取不到 `HEAD^` / diff 失败）—— `2` 绝不折成 PASS。
    """
    expected = "exit 0（无未声明 public 项移除/收窄；纯搬移票面不矛盾）"
    tail = " ".join(ln.strip() for ln in output.splitlines() if ln.strip())[-220:]
    if returncode == 0:
        return _v("api_surface", True, expected, "exit 0")
    if returncode == 2:
        return Verdict("api_surface", UNDETERMINED, expected,
                       "exit 2" + (f"：{tail}" if tail else ""),
                       "git 不可用或取不到 HEAD^ ⇒ 无法判定 ≠ 通过")
    return _v("api_surface", False, expected, f"exit {returncode}" + (f"：{tail}" if tail else ""),
              "public 项被删除/收窄/改签名而未声明：改回签名（纯搬移只挪位置），"
              "或在该提交说明里加 `API-SURFACE: <name>` 一行声明")


def parse_numstat(text: str) -> list[tuple[int, int, str]]:
    """`git show --numstat --format=` 输出 → `[(新增, 删除, 路径)]`（二进制列 `-` 按 0 计）。"""
    rows: list[tuple[int, int, str]] = []
    for line in text.splitlines():
        m = _NUMSTAT.match(line)
        if m:
            rows.append((0 if m.group(1) == "-" else int(m.group(1)),
                         0 if m.group(2) == "-" else int(m.group(2)), m.group(3)))
    return rows


def judge_churn(added: int, deleted: int, mech_added: int, mech_deleted: int,
                binaries: Sequence[str] = ()) -> Verdict:
    """§4 第 8 条：人写逻辑行（各侧 `-w` 增删数 − 各侧机械行，夹到 ≥0）之和 ≤ [`HUMAN_LINE_MAX`] 才 PASS。

    `added`/`deleted` 已是 `git show -w --numstat` 的忽略纯空白口径；机械行按侧扣
    （`MECHANICAL_ROOTS` 与 `MARKER_FILES` 标记块内重算行）。纯搬移不再由门禁自动扣除：
    搬移例外须在证据里人工贴 `git diff --color-moved=blocks <基线>` 并按 §4 第 8 条申报。
    二进制文件按 0 计但必须在 `binaries` 具名列出。
    """
    # 单侧扣除不得把某侧压成负数（机械块整段重写时可能出现单侧倒挂）⇒ 夹到 0。
    human_added = max(added - mech_added, 0)
    human_deleted = max(deleted - mech_deleted, 0)
    human = human_added + human_deleted
    actual = (f"-w +{added}/−{deleted}，机械 +{mech_added}/−{mech_deleted} ⇒ "
              f"人写 +{human_added}/−{human_deleted} = {human}")
    if binaries:
        actual += f"；二进制（按 0 计）: {', '.join(binaries)}"  # §4 第 8 条：必须具名列出
    if human > HUMAN_LINE_MAX:
        return Verdict("churn", FAIL, f"人写逻辑行 ≤ {HUMAN_LINE_MAX}", actual,
                       f"人写 {human} > {HUMAN_LINE_MAX}：拆票；纯搬移须人工贴 "
                       f"`git diff --color-moved=blocks <基线>` 证据按 §4 第 8 条例外申报")
    return Verdict("churn", PASS, f"人写逻辑行 ≤ {HUMAN_LINE_MAX}", actual, "")


def aggregate(verdicts: Sequence[Verdict]) -> int:
    """折成三值退出码：有 FAIL ⇒ 1；否则有「无法判定」**或「部分」**⇒ 2；否则 0。

    **`部分` 必须折成 2，不能折成 0**（`td-cleanup` 修复轮 F-01）：`部分` 的定义是
    「该段没有完整判成」（例如某段只判了子判据、其余判据因缺输入没跑）。若让它落进 0，
    `--full` 就会在「某条判据从未执行」的情况下报 PASS 且 exit 0 ——
    这正是全局 `AGENTS.md` §4 第 7 条与知识库〈防漏项门禁的假绿比不设门禁更危险〉要防的形态。
    （注：当前无段产生 `部分`；`部分` 作为契约状态保留，折 2 不得冒充 0。）
    """
    if any(v.status == FAIL for v in verdicts):
        return 1
    return 2 if any(v.status in (UNDETERMINED, PARTIAL) for v in verdicts) else 0


def render(verdicts: Sequence[Verdict]) -> None:
    """打印逐段结论与汇总计数，并把 FAIL / 无法判定的 Expected/Actual 明细块展开。"""
    for v in verdicts:
        print(v.line() + (f"\n             ↳ {v.detail}" if v.detail else ""))
    counts = {s: sum(v.status == s for v in verdicts) for s in (PASS, FAIL, UNDETERMINED, PARTIAL)}
    print(f"== 汇总：{len(verdicts)} 段 = PASS {counts[PASS]} / FAIL {counts[FAIL]} / "
          f"无法判定 {counts[UNDETERMINED]} / 部分 {counts[PARTIAL]} ==")
    for v in verdicts:
        if v.status in (FAIL, UNDETERMINED):
            print(f"\n== [{v.status}] {v.name} ==\n   Expected: {v.expected}\n   Actual  : {v.actual}")
    print({0: "== 结论：PASS ==", 1: "== 结论：FAIL（按上方 Expected/Actual 处置）==",
           2: "== 结论：无法判定（有段压根没判成，绝不是 PASS）=="}[aggregate(verdicts)])

# ---------------------------------------------------------------- 执行层


#: 并发执行时每段自己的输出缓冲（线程局部）；`_emit` 有缓冲就暂存、无则直接打印。
_LOG = threading.local()


def _emit(line: str) -> None:
    """段内进度/verbose 输出：并发时进本线程缓冲，由主线程按段序打印（避免交错）。"""
    sink = getattr(_LOG, "sink", None)
    if sink is not None:
        sink.append(line)
    else:
        print(line, flush=True)


def _run(cmd: Sequence[str], cwd: Path, verbose: bool) -> tuple[int, str]:
    """执行命令，返回 `(exit code, stdout+stderr 合并文本)`；**不抛异常**、不 `check=`。

    **退出码本身就是被判的实际值**：抛异常会把「命令失败」变成「脚本崩了」—— 前者 FAIL、后者无法判定。

    **二进制不存在时必须返回 `(127, …)` 而不是抛**（`td-cleanup` 期末四轴 F-06）：
    未捕获的 `FileNotFoundError` 会让解释器以 **exit 1** 结束，与 `aggregate` 的「有 FAIL」同码，
    「git 不在 PATH」于是被伪装成「判过了且不合格」。而 `judge_deps(None, …)` 的「git 不可用 ⇒
    无法判定」分支正是靠 `_run` 能返回非零才可达（旧实现里那条分支**不可达**）。
    `127` 沿用 shell 的 command-not-found 约定，各 `judge_*` 会据此走 UNDETERMINED/FAIL。
    """
    if verbose:
        _emit(f"       $ {' '.join(cmd)}")
    try:
        proc = subprocess.run(list(cmd), cwd=str(cwd), stdout=subprocess.PIPE,
                              stderr=subprocess.STDOUT, text=True, encoding="utf-8",
                              errors="replace", **no_window())
    except OSError as exc:  # 二进制缺失 / cwd 不存在 / 权限不足
        return 127, f"无法执行 {cmd[0]!r}：{exc}"
    return proc.returncode, proc.stdout or ""


def _exe(root: Path, name: str) -> Path:
    """`target/release/<name>`（Windows 带 `.exe`）。"""
    return root / "target" / "release" / f"{name}{'.exe' if sys.platform == 'win32' else ''}"


def _build(root: Path, verbose: bool) -> dict[str, Verdict]:
    """`build` + `warnings` 两段：一次 `cargo build --release` 同时产出两者判据。"""
    rc, out = _run(["cargo", "build", "--release", "--locked"], root, verbose)
    return {"build": judge_exit("build", "exit 0（无 error）", rc, out),
            "warnings": judge_warnings(count_warnings(out))}


def _git_head(root: Path) -> str:
    """红日志文件头用的短 HEAD；取不到（非 git 仓库 / 无 git）就如实写「取不到」，不抛。"""
    rc, out = _run(["git", "rev-parse", "--short", "HEAD"], root, False)
    return out.strip() if rc == 0 and out.strip() else "（取不到 HEAD：非 git 仓库或 git 不可用）"


def _persist_test_log(root: Path, log_dir: Path, output: str, verdict: Verdict) -> Path | None:
    """`tests` 段非 PASS 时把原始 `cargo test` 输出写到 `log_dir/cargo_test.log`；返回路径，写不进去返回 `None`。

    **PASS 直接返回 `None`、不碰文件**：重跑全绿不得覆盖上一次的红日志（批次 201 的红日志正是这样丢的）。
    目录不可建 / 不可写一律吞掉返回 `None` —— 落盘是诊断面，不能反过来改门禁结论，更不能让脚本崩掉
    （`tests` 段在 `main` 的串行路径上、不经 `_run_segment` 兜底，抛出去就是 exit 1，与「有 FAIL」同码）。
    文件头写时间与 HEAD：防把上一次的红日志误读成本次的。
    """
    if verdict.status == PASS:
        return None
    try:
        log_dir.mkdir(parents=True, exist_ok=True)
        path = log_dir / TEST_LOG_NAME
        stamp = datetime.now().astimezone().strftime("%Y-%m-%d %H:%M:%S %z")
        path.write_text(f"# gate.py tests 段原始 cargo test 输出\n# 时间：{stamp}\n"
                        f"# HEAD：{_git_head(root)}\n# 结论：{verdict.line()}\n\n{output}\n",
                        encoding="utf-8")
    except OSError:
        return None
    return path


def _python_tests(root: Path, verbose: bool) -> Verdict:
    """`python` 段：unittest 自动发现 `tests/test_*.py`（TD-283；实验契约回归可阻断）。"""
    rc, out = _run([sys.executable, "-m", "unittest", "discover", "-s", "tests",
                    "-p", "test_*.py"], root, verbose)
    return judge_exit("python", "exit 0（tests/ 全部 unittest 自动发现）", rc, out)


def _test_names(root: Path, verbose: bool) -> Verdict:
    """`test_names` 段：相对基线缺失测试名（未申报缺失 = FAIL；跨平台/Windows 特有分列）。"""
    rc, out = _run([sys.executable, str(root / "tools" / "test_name_diff.py"),
                    "--root", str(root)], root, verbose)
    verdict = judge_exit("test_names", "exit 0（相对基线无未申报缺失测试名）", rc, out)
    if verdict.status != PASS:
        for line in out.splitlines():
            _emit(f"       {line}")
    return verdict


def _tests(root: Path, log_dir: Path, verbose: bool) -> Verdict:
    """`tests` 段：跑 `cargo test --release --locked`；判据不动，非 PASS 时落盘原始输出并把路径写进 `detail`。"""
    rc, out = _run(["cargo", "test", "--release", "--locked"], root, verbose)
    verdict = judge_tests(rc, out)
    if verdict.status == PASS:
        return verdict
    path = _persist_test_log(root, log_dir, out, verdict)
    note = (f"原始输出：{path}" if path
            else f"原始输出未能落盘到 {log_dir / TEST_LOG_NAME}（目录不可建或不可写）")
    return replace(verdict, detail=f"{verdict.detail}；{note}" if verdict.detail else note)


def _g1(root: Path, tmp: Path, verbose: bool, expect_sha: str, expect_bytes: int) -> Verdict:
    """`g1` 段：`traj_diag` 3700 s 写**系统临时目录**，比 SHA256 与字节数，`finally` 删产物。

    判据可失败：`--expect-g1` 传错哈希 ⇒ FAIL（本票可失败性三态之二）。
    """
    want = f"{expect_sha.upper()} / {expect_bytes} B"
    exe, net = _exe(root, "traj_diag"), root / G1_NET
    if not exe.exists():
        return Verdict("g1", UNDETERMINED, want, f"缺 {exe}",
                       "先 cargo build --release（缺产物 ⇒ 无法判定 ≠ FAIL）")
    if not net.exists():
        return Verdict("g1", UNDETERMINED, want, f"缺 {net}", "G1 输入路网是基准数据（§6 勿删）")
    out_csv = tmp / "g1.csv"
    try:
        rc, out = _run([str(exe), str(net), str(G1_SECONDS), str(out_csv)], root, verbose)
        if rc != 0 or not out_csv.exists():
            return Verdict("g1", UNDETERMINED, want, f"traj_diag exit {rc}，未产出 CSV",
                           out.strip()[-200:])
        digest, size = hashlib.sha256(), out_csv.stat().st_size
        with out_csv.open("rb") as fh:  # 分块读：84 MB 不整读进内存
            for chunk in iter(lambda: fh.read(1 << 20), b""):
                digest.update(chunk)
    finally:
        out_csv.unlink(missing_ok=True)
    return judge_g1(digest.hexdigest(), size, expect_sha, expect_bytes)


def _proto_smoke(root: Path, tmp: Path, verbose: bool) -> Verdict:
    """`proto_smoke` 段（日志与结果目录都指临时目录：不碰 `runs/`、不碰 `C:\\simfiles\\`）。

    **gate 内固定用 7061/7062 端口**（/retro #4，2026-12-18）：本段与 `corpora` 并发执行时，
    `proto_smoke` 的默认端口 7033/7036 会与 M4 语料 `m4_dcp` 的 7036 撞端口（服务起不来 ⇒ 假红）。
    7061/7062 在仓库内无其它消费者（语料端口 7034/7036/7037/7038/7039）。
    路网固定取仓库内的 `SMOKE_NET`，不沿用 `proto_smoke.py` 的本机默认。
    """
    exe = _exe(root, "liikesim-rs")
    if not exe.exists():
        return Verdict("proto_smoke", UNDETERMINED, f"exit 0 且 {PROTO_SMOKE_ASSERTS} 项通过",
                       f"缺 {exe}", "先 cargo build --release")
    net = root / SMOKE_NET
    if not net.exists():
        return Verdict("proto_smoke", UNDETERMINED, f"exit 0 且 {PROTO_SMOKE_ASSERTS} 项通过",
                       f"缺路网 {net}", "路网缺失 ⇒ 无法判定")
    return judge_smoke(*_run(
        [sys.executable, str(root / "tools" / "proto_smoke.py"), "--exe", str(exe),
         "--net", str(net),
         "--port", "7061", "--port-dcp", "7062",
         "--log", str(tmp / "proto_smoke.log"), "--result-dir", str(tmp / "simfiles")],
        root, verbose))


def _corpora(root: Path, tmp: Path, verbose: bool, clean_net: Path | None = None) -> Verdict:
    """七份语料全部 exit 0 才通过。无检测器语料的路网默认取仓库内 `SMOKE_NET`，`clean_net` 可覆盖。"""
    missing = [rel for rel in CORPORA if not (root / rel).exists()]
    if missing:
        return Verdict("corpora", UNDETERMINED, f"{CORPUS_COUNT} 份语料各 exit 0",
                       f"缺 {len(missing)} 份语料：{', '.join(missing)}",
                       "缺语料 ⇒ 无法判定（既不是 PASS 也不是 FAIL）")
    net = clean_net if clean_net is not None else root / SMOKE_NET
    if not net.exists():
        return Verdict("corpora", UNDETERMINED, f"{CORPUS_COUNT} 份语料各 exit 0",
                       f"缺路网 {net}", "路网缺失 ⇒ 无法判定")
    failed: list[str] = []
    for index, rel in enumerate(CORPORA, start=1):
        label = Path(rel).name
        if rel == _M1:
            script = "m1_parity_diff.py"
            options = ["--orig", str(root / rel), "--ours-out", str(tmp / "m1_ours"),
                       "--expect-checks", "177"]
        elif rel == _M3:
            script = "m3_parity_diff.py"
            options = ["--orig", str(root / rel), "--expect-checks", "232"]
        else:
            script = "m2_parity_diff.py"
            options = ["--golden", str(root / rel)]
        if rel != _DCP:
            options.extend(["--net", str(net)])
        cmd = [sys.executable, "-X", "utf8", str(root / "tools" / script),
               "--log", str(tmp / f"{Path(rel).stem}.log"), *options]
        rc, out = _run(cmd, root, verbose)
        _emit(f"       [{index}/{CORPUS_COUNT}] {label}: exit {rc}")
        if rc != 0:
            failed.append(f"{label}(exit {rc}: "
                          f"{' '.join(ln.strip() for ln in out.splitlines() if ln.strip())[-150:]})")
    return _v("corpora", not failed, f"{CORPUS_COUNT} 份语料各 exit 0",
              f"{CORPUS_COUNT - len(failed)}/{CORPUS_COUNT} 份 exit 0",
              "；".join(failed) + "：语料是第三方断言，改实现不改语料")


def _bands_fingerprint(root: Path) -> str | None:
    """动态加载 `tools/r5_accept.py` 并取其带定义指纹；加载失败返回 `None`（⇒ 无法判定）。"""
    path = root / "tools" / "r5_accept.py"
    if not path.exists():
        return None
    tools_dir = str(root / "tools")
    if tools_dir not in sys.path:  # `r5_accept` 顶层 `from flow_compare import …`
        sys.path.insert(0, tools_dir)
    spec = importlib.util.spec_from_file_location("_gate_r5_accept", path)
    if spec is None or spec.loader is None:
        return None
    module = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(module)
        return module.bands_fingerprint()
    except Exception:  # noqa: BLE001 —— 工具自身坏掉属「无法判定」，不是「判了且不合格」
        return None


def _bands(root: Path, verbose: bool) -> Verdict:
    """`bands` 段：**目标带与官方口径自洽 + 带定义未被偷偷放宽**。

    ① 自洽（TD-142，批次 68）：`PROJECT_REFERENCE.md` §2.1 的带「来自原版实测」。一旦某指标的
    **官方口径**变了而带不跟着重锚，就会出现「**原版自己都判 ✗**」的自相矛盾
    （实测发生过：`merge` 旧带 11.2–12.2，原版几何口径只有 11.183）。缺原版基准轨迹 ⇒ 无法判定。
    ② 防放宽（TD-148-③，批次 77）：带定义与口径分配的指纹必须等于 [`BANDS_FINGERPRINT`]。
    只有 ① 时，把带单侧放宽会让原版仍进带、门禁仍绿 —— 指纹堵这个缺口。
    """
    orig = root / "runs" / "orig_sock_highM" / "traj.csv"
    if not orig.exists():
        return Verdict("bands", UNDETERMINED, "原版轨迹在官方口径下每项进带（exit 0）",
                       f"缺 {orig.relative_to(root)}", "基准轨迹被删 ⇒ 无法判定")
    rc, out = _run([sys.executable, str(root / "tools" / "band_selfcheck.py"), "--orig", str(orig)],
                   root, verbose)
    bad = [ln.strip() for ln in out.splitlines() if ln.strip().startswith("[FAIL]")]
    if rc != 0:
        return _v("bands", False, "原版轨迹在官方口径下每项进带（exit 0）",
                  f"exit {rc}" + (f"：{' | '.join(bad)}" if bad else ""),
                  "带与口径不自洽：按 TD-142 重锚（半宽/偏移不变，中心改成原版新口径值），"
                  "不要为了让我们的配置通过而放宽带")
    fp = _bands_fingerprint(root)
    if fp != BANDS_FINGERPRINT:
        return judge_bands_fp(fp)
    return Verdict("bands", PASS,
                   f"原版每项进带（exit 0）且带指纹 == {BANDS_FINGERPRINT[:12]}…",
                   f"exit 0 / 7 项进带 / 指纹 {fp[:12]}…")


def _switches(root: Path) -> Verdict:
    """`switches` 段：源码 `LS_*` 去重计数（口径动态加载 `scripts/doc_sync.py` 的 `SWITCH_RE`）。"""
    path = root / "scripts" / "doc_sync.py"
    spec = importlib.util.spec_from_file_location("_gate_doc_sync", path) if path.exists() else None
    if spec is None or spec.loader is None or not (root / "src").is_dir():
        return Verdict("switches", UNDETERMINED, f"LS_* == {LS_SWITCH_COUNT}",
                       "缺 scripts/doc_sync.py 或 src/", "缺源码或工具 ⇒ 无法判定")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return judge_switches(module.DocSync(root).src_switches())


def _mask_own_version(path: str, lines: list[str]) -> list[str]:
    """把 `Cargo.toml` / `Cargo.lock` 里本 crate 自身的 `version` 行换成占位 [`_OWN_VERSION_MASK`]，返回新列表。

    候选块：`Cargo.toml` = 唯一的 `[package]` 表（表头行到下一行以 `[` 开头的行）；`Cargo.lock` = 每个
    `[[package]]` 块（块头到下一 `[[package]]`）。恰有一个候选块含 `name = "liikesim-rs"` 行、且块内
    恰有一行 `version =` 才遮蔽那一行。其他文件名或任一前提不成立 ⇒ 原样返回 `lines`：不遮蔽 ⇒ diff
    保持非空 ⇒ 门禁只会更严，不会假绿。
    """
    lines = list(lines)
    if path == "Cargo.toml":
        headers = [i for i, ln in enumerate(lines) if ln.strip() == "[package]"]
        if len(headers) != 1:
            return lines
        bounds = [(i, next((j for j in range(i + 1, len(lines)) if lines[j].strip().startswith("[")), len(lines)))
                  for i in headers]
    elif path == "Cargo.lock":
        headers = [i for i, ln in enumerate(lines) if ln.strip() == "[[package]]"]
        bounds = list(zip(headers, headers[1:] + [len(lines)]))
    else:
        return lines
    own = [(a, b) for a, b in bounds if any(_OWN_NAME_LINE.match(ln) for ln in lines[a + 1:b])]
    if len(own) != 1:
        return lines
    a, b = own[0]
    hits = [i for i in range(a + 1, b) if _VERSION_LINE.match(lines[i])]
    if len(hits) != 1:
        return lines
    lines[hits[0]] = _OWN_VERSION_MASK
    return lines


def _own_version_diff(path: str, base: str, head: str) -> str:
    """两侧各自 CRLF→LF、遮蔽本 crate 自身 `version` 行后的 `unified_diff` 文本；无差异为空串。"""
    old = _mask_own_version(path, base.replace("\r\n", "\n").split("\n"))
    new = _mask_own_version(path, head.replace("\r\n", "\n").split("\n"))
    return "\n".join(difflib.unified_diff(old, new, fromfile=f"a/{path}", tofile=f"b/{path}",
                                          n=0, lineterm=""))


def _deps(root: Path, verbose: bool) -> Verdict:
    """`deps` 段：[`DEP_FILES`] 每个文件相对批基线**除本 crate 自身 version 外零 diff**（零新增依赖）。

    基线侧取 `git show <批基线>:<file>`，工作区侧直接读文件，两侧经 [`_own_version_diff`] 比。
    批基线不可解析或基线里取不到任一文件 ⇒ `None` ⇒ 无法判定（与旧实现同向）；工作区读不到某文件
    ⇒ 该文件按非空 diff 判 FAIL（旧实现 `git diff` 会显示整文件删除，同向）。
    """
    if _run(["git", "rev-parse", "--verify", f"{DEP_BASE_COMMIT}^{{commit}}"],
            root, verbose)[0] != 0:
        return judge_deps(None, DEP_BASE_COMMIT)
    hunks: list[str] = []
    for rel in DEP_FILES:
        rc, base = _run(["git", "show", f"{DEP_BASE_COMMIT}:{rel}"], root, verbose)
        if rc != 0:
            return judge_deps(None, DEP_BASE_COMMIT)
        try:
            head = (root / rel).read_bytes().decode("utf-8", errors="replace")
        except OSError as exc:
            hunks.append(f"{rel}：工作区读不到（{exc}）")
            continue
        hunks.append(_own_version_diff(rel, base, head))
    return judge_deps("\n".join(hunks), DEP_BASE_COMMIT)


def _regions(text: str) -> str:
    """抽出文本里全部 `doc_sync` 标记块的正文（拼成一段）。"""
    out, pos = [], 0
    while (begin := text.find(_MARKER_BEGIN, pos)) != -1:
        if (end := text.find(_MARKER_END, begin)) == -1:
            break
        out.append(text[begin:end])
        pos = end + len(_MARKER_END)
    return "\n".join(out)


def _churn(root: Path, verbose: bool) -> Verdict:
    """`churn` 段：`git show -w --numstat --format= HEAD` + 机械行扣除 ⇒ [`judge_churn`]。

    机械行 = `tools/golden/` 与 `wiki/test-list.md`（`doc_sync --write` 派生）+ `CODE_WIKI.md`
    标记块内的重算行（`difflib.unified_diff` 只比标记块正文：块外叙述仍按人写计 —— 叙述是人写的，
    不该借机械通道逃出分母）。标记块两侧都取 `HEAD^`/`HEAD` git 对象，不读工作树；取不到任一侧
    或 `git show -w` 失败 ⇒ **无法判定**（不静默少扣机械行，方向更严/不会更松）。
    """
    rc_w, out_w = _run(["git", "show", "-w", "--numstat", "--format=", "HEAD"], root, verbose)
    if rc_w != 0:
        return Verdict("churn", UNDETERMINED, f"人写逻辑行 ≤ {HUMAN_LINE_MAX}",
                       "git show -w --numstat 失败（无法取忽略纯空白口径的总数）",
                       "git 不可用或 HEAD 取不到 ⇒ 无法判定")
    rows = parse_numstat(out_w)
    mech_added = sum(a for a, d, p in rows if any(p.startswith(x) for x in MECHANICAL_ROOTS))
    mech_deleted = sum(d for a, d, p in rows if any(p.startswith(x) for x in MECHANICAL_ROOTS))
    for rel in MARKER_FILES:
        rc_old, old = _run(["git", "show", f"HEAD^:{rel}"], root, verbose)
        # **两侧都必须取 git 对象**：numstat 量的是 `HEAD` vs `HEAD^`，若新侧读工作树，
        # 未提交的标记改写会被当成机械行扣掉（单向放松判据）。
        rc_new, new = _run(["git", "show", f"HEAD:{rel}"], root, verbose)
        if rc_old != 0 or rc_new != 0:
            return Verdict("churn", UNDETERMINED, f"人写逻辑行 ≤ {HUMAN_LINE_MAX}",
                           f"{rel} 的 HEAD/HEAD^ 版本取不到",
                           "机械行无法从同一对 git 对象里算出 ⇒ 判据不可信")
        delta = [ln for ln in difflib.unified_diff(
            _regions(old).splitlines(), _regions(new).splitlines(), n=0)
            if ln[:1] in "+-" and not ln.startswith(("+++", "---"))]
        # 标记块内的重算行**按两侧分别**计入机械：`test_list` 随 `src/*.rs` 行号整体位移
        # ⇒ 一次「删 N 加 N」，不拆侧会让两侧都虚高。
        mech_added += sum(1 for ln in delta if ln[:1] == "+")
        mech_deleted += sum(1 for ln in delta if ln[:1] == "-")
    return judge_churn(sum(r[0] for r in rows), sum(r[1] for r in rows),
                       mech_added, mech_deleted,
                       [p for a, d, p in rows if (a, d) == (0, 0)])

def _api_surface(root: Path, verbose: bool) -> Verdict:
    """`api_surface` 段（/retro #3）：`scripts/api_surface_check.py` 比较 `HEAD^..HEAD` 的 public 项。

    与 `churn` 同属「读 HEAD 这一票 commit」的段 ⇒ 只在 `--full` 里（`--fast` 是提交前跑的，
    那时 HEAD 还不是本票）。退出码三值直接映射（0 PASS / 1 FAIL / 2 无法判定）。
    """
    script = root / "scripts" / "api_surface_check.py"
    if not script.exists():
        return Verdict("api_surface", UNDETERMINED, "exit 0（无未声明 public 项移除/收窄）",
                       f"缺 {script.relative_to(root) if script.is_relative_to(root) else script}",
                       "缺守卫脚本 ⇒ 无法判定 ≠ 通过")
    rc, out = _run([sys.executable, str(script), "--root", str(root),
                    "--base", "HEAD^", "--head", "HEAD"], root, verbose)
    return judge_api_surface(rc, out)


# ---------------------------------------------------------------- 自检

#: 判据自检用例 `[(描述, 实跑结论, 手写期望状态, 可选 assumes)]`。期望值是**字面量**、不由实现反算，
#: 每条判据都成对出现（该红的 + 该绿的）：只有「会红」的样本时，一个恒返回 FAIL 的实现也能通过自检。
#:
#: **可选第 4 项 `assumes`**（`dict[常量名, 该样本按哪个值写的]`，TD-112）：常量与样本字面量是同一件
#: 事的两份副本 —— 维护者合法地调常量（如 `WARNING_MAX` 0→2）会让
#: 按旧值写的样本失败，而旧实现把这种失败一律报成「判据已不灵敏」，下一个人于是照着错诊断去改判据。
#: 声明 `assumes` 后，[`_self_check`] 能把「样本过期」（exit 2）与「判据失效」（exit 1）分开。
#:
#: **新增常量化判据时必须补 `assumes`**：漏声明 ⇒ 该常量下一次变更会退回误诊。
#: `assumes` 的值类型用 `float`（整数常量照写整数即可）。
#: 判据是「与**声明值**比」，不是与当前常量比（后者恒等 ⇒ 永不触发，票面〈可失败性说明〉第一条）。
def _judge_churn_binaries() -> Verdict:
    """二进制文件按 0 计但必须在 actual 里具名列出。"""
    got = judge_churn(0, 0, 0, 0, ["bin.dat"])
    ok = got.status == PASS and "二进制" in got.actual and "bin.dat" in got.actual
    return _v("churn_binaries", ok, "二进制按 0 计且具名列出", got.actual,
              "二进制列 `-` 必须具名列出（§4 第 8 条）")


#: TD-262 的样本：真实 `cargo test` 失败形态（逐条用例行 + 结尾 `failures:` 名单 + stdout 块里的缩进文本）。
_FAILED_OUTPUT = (
    "     Running unittests src/lib.rs (target/release/deps/liikesim_rs-abc)\n"
    "\n"
    "running 3 tests\n"
    "test a::ok ... ok\n"
    "test a::flaky ... FAILED\n"
    "test b::slow ... ok\n"
    "\n"
    "failures:\n"
    "\n"
    "---- a::flaky stdout ----\n"
    "thread 'a::flaky' panicked at src/a.rs:12:5:\n"
    "assertion `left == right` failed\n"
    "  left: 1\n"
    " right: 2\n"
    "note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\n"
    "\n"
    "failures:\n"
    "    a::flaky\n"
    "\n"
    "test result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n"
)
_OK_OUTPUT = (
    "     Running unittests src/lib.rs (target/release/deps/liikesim_rs-abc)\n"
    "test result: ok. 1155 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;\n"
    "     Running unittests src/main.rs (target/release/deps/liikesim_rs-def)\n"
    "test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;\n"
)


def _judge_tests_names() -> Verdict:
    """TD-262：`judge_tests` 的 detail 只在取得到失败痕迹时点名；全绿输出不点名。"""
    red = judge_tests(101, _FAILED_OUTPUT)
    green = judge_tests(0, _OK_OUTPUT)
    ok = (red.status == FAIL and "失败用例（1）：a::flaky" in red.detail
          and "panic 位置：src/a.rs:12:5" in red.detail
          and green.status == PASS and green.detail == "")
    return _v("tests_names", ok, "红样本 detail 点名用例 + panic 位置；全绿样本无 detail",
              f"red={red.status}（点名={'是' if '失败用例（1）：a::flaky' in red.detail else '否'}） / "
              f"green={green.status}（detail={'空' if not green.detail else '非空'}）",
              "红样本必须点名、全绿不得带 detail：任一不成立都是 detail 面的判据失效")


def _judge_persist_pass() -> Verdict:
    """TD-262：`_persist_test_log` 自身对 PASS 必须返回 `None` 且不建目录。

    `_tests` 在调用它之前就已对 PASS 提前返回 ⇒ 这层守卫只能由直接调用触达（变异实测：删掉它，仅靠
    `_tests` 的 glue 样本杀不死）。留着的意义是让函数自身的契约成立：将来任何调用点传 PASS 都不会写文件。
    """
    tmp = Path(tempfile.mkdtemp(prefix="liikesim-gate-selftest-"))
    try:
        log_dir = tmp / "gate"
        got = _persist_test_log(tmp, log_dir, "ignored", Verdict("tests", PASS, "", ""))
        ok = got is None and not log_dir.exists()
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    return _v("persist_pass", ok, "PASS ⇒ 返回 None 且不建目录", f"{got!r} / 目录存在={log_dir.exists()}",
              "`_persist_test_log` 收到 PASS 却写了文件 ⇒ 绿跑会覆盖上一次的红日志（批次 201 的原始事故）")


def _judge_tests_glue() -> Verdict:
    """TD-262：`_tests` 四态 —— 非 PASS 落盘且 detail 给路径 / PASS 不落盘 / 绿跑不覆盖旧红日志 /
    目录不可写不崩且 detail 注明。用假 `_run` 驱动（不跑 cargo），`finally` 还原并删临时目录。"""
    real_run = _run
    tmp = Path(tempfile.mkdtemp(prefix="liikesim-gate-selftest-"))
    state = {"fail": True}

    def fake_run(cmd: Sequence[str], cwd: Path, verbose: bool) -> tuple[int, str]:
        if cmd[0] == "git":
            return 128, "fatal: not a git repository"
        return (101, _FAILED_OUTPUT) if state["fail"] else (0, _OK_OUTPUT)

    try:
        globals()["_run"] = fake_run
        log_dir = tmp / "gate"
        red = _tests(tmp, log_dir, False)
        log = log_dir / TEST_LOG_NAME
        red_ok = (red.status == FAIL and log.exists()
                  and "a::flaky" in log.read_text(encoding="utf-8")
                  and str(log) in red.detail and "失败用例（1）：a::flaky" in red.detail)
        state["fail"] = False
        green = _tests(tmp, log_dir, False)
        green_ok = green.status == PASS and green.detail == ""
        survived = log.exists() and "a::flaky" in log.read_text(encoding="utf-8")
        state["fail"] = True
        blocker = tmp / "blocker"
        blocker.write_text("x", encoding="utf-8")
        unwritable = _tests(tmp, blocker / "gate", False)
        unwritable_ok = unwritable.status == FAIL and "未能落盘" in unwritable.detail
    except Exception as exc:  # noqa: BLE001 —— helper 自己炸了要折成判定的 FAIL，不能让自检以 traceback 收场
        globals()["_run"] = real_run
        shutil.rmtree(tmp, ignore_errors=True)
        return _v("tests_glue", False, "helper 不抛异常", f"helper 抛异常：{exc!r}",
                  "`_tests` / `_persist_test_log` 抛了不该抛的异常（落盘面不得让脚本崩掉）")
    finally:
        globals()["_run"] = real_run
        shutil.rmtree(tmp, ignore_errors=True)
    ok = red_ok and green_ok and survived and unwritable_ok
    return _v("tests_glue", ok, "红：落盘+detail 给路径 / 绿：不落盘 / 绿跑不覆盖旧红日志 / 不可写：不崩+注明",
              f"红={red_ok} / 绿={green_ok} / 旧红日志存活={survived} / 不可写={unwritable_ok}",
              "红日志四态任一不成立 ⇒ 要么红时拿不到输出，要么绿跑把红日志覆盖掉（批次 201 的原始事故）")


#: `deps` 段遮蔽样本：手写的最小 `Cargo.toml` / `Cargo.lock`（不经 git）。`_OLD` → `_NEW` 只动本 crate 的
#: `version` 行，其余样本按各自标签就地改动一处。
_DEP_TOML = (
    '[package]\nname = "liikesim-rs"\nversion = "0.1.0"\nedition = "2024"\n\n'
    "[dependencies]\nserde = \"1\"\nserde_json = \"1\"\n"
)
_DEP_LOCK = (
    "# This file is automatically @generated by Cargo.\nversion = 4\n\n"
    '[[package]]\nname = "itoa"\nversion = "1.0.19"\n\n'
    '[[package]]\nname = "liikesim-rs"\nversion = "0.1.0"\n'
    'dependencies = [\n "serde",\n "serde_json",\n]\n\n'
    '[[package]]\nname = "serde"\nversion = "1.0.230"\n'
)
_OLD, _NEW = 'version = "0.1.0"', 'version = "1.0.0"'
#: `[package]` 之后的另一个表里也有 `version =` 行（不属于本 crate）⇒ 表边界须把它排除在外。
_DEP_TOML_META = _DEP_TOML + '\n[package.metadata.build]\nversion = "9.9.9"\n'
#: `[package]` 里出现两行 `version`（非法清单）或锁里出现两个 `liikesim-rs` 块（itoa 块被改名）⇒ 必须不遮蔽。
_DEP_TOML_TWICE = _DEP_TOML.replace(_OLD, _OLD + "\n" + _OLD)
_DEP_LOCK_TWICE = _DEP_LOCK.replace('name = "itoa"\nversion = "1.0.19"',
                                    'name = "liikesim-rs"\nversion = "0.2.0"')
#: `Cargo.toml` 里出现两个 `[package]` 表（非法清单，只有后者是本 crate）⇒ 必须不遮蔽。
_DEP_TOML_TWO_PKG = '[package]\nname = "other"\nversion = "9.9.9"\n\n' + _DEP_TOML


def _judge_masked(path: str, old: str, new: str) -> Verdict:
    """`deps` 段遮蔽面的样本入口：与 `_deps` 同一条路径（[`_own_version_diff`] → [`judge_deps`]）。"""
    return judge_deps(_own_version_diff(path, old, new), DEP_BASE_COMMIT)


SELF_CASES = [
    ("warning 0 ≤ 0", judge_warnings(0), PASS, {"WARNING_MAX": 0}),
    ("warning 1 超限", judge_warnings(1), FAIL, {"WARNING_MAX": 0}),
    ("warning ANSI 彩色行仍计数（CI CARGO_TERM_COLOR=always）", judge_warnings(
        count_warnings("\x1b[33mwarning:\x1b[0m unused variable\n")),
     FAIL, {"WARNING_MAX": 0}),
    # ---- `tests` 段：只判「实际跑起来且全绿」，passed 数地板已退役（删改守卫在 `test_names` 段）----
    ("tests 全 target 全绿（passed 累加）", judge_tests(
        0, "     Running unittests src/lib.rs (target/release/deps/liikesim_rs-abc)\n"
           "test result: ok. 1155 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;\n"
           "     Running unittests src/main.rs (target/release/deps/liikesim_rs-def)\n"
           "test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;\n"),
     PASS),
    ("tests rc=0 但第二行有 failed 必须红（failed 全 target 累加）", judge_tests(
        0, "     Running unittests src/lib.rs (target/release/deps/liikesim_rs-abc)\n"
           "test result: ok. 1155 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;\n"
           "     Running unittests src/main.rs (target/release/deps/liikesim_rs-def)\n"
           "test result: ok. 6 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out;\n"),
     FAIL),
    ("tests 任一 target 红（rc=101）", judge_tests(
        101, "     Running unittests src/lib.rs (target/release/deps/liikesim_rs-abc)\n"
             "test result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out;\n"),
     FAIL),
    ("tests 少测试也 PASS（无 passed 地板；删改用 test_names 守卫）", judge_tests(
        0, "     Running unittests src/lib.rs (target/release/deps/liikesim_rs-abc)\n"
           "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;\n"),
     PASS),
    ("tests passed=0（全部被忽略或整体 cfg 掉）必须红", judge_tests(
        0, "     Running unittests src/lib.rs (target/release/deps/liikesim_rs-abc)\n"
           "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;\n"),
     FAIL),
    ("tests 有 doc-test ignored 且 passed>0 仍 PASS", judge_tests(
        0, "     Running unittests src/lib.rs (target/release/deps/liikesim_rs-abc)\n"
           "test result: ok. 1155 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;\n"
           "   Doc-tests liikesim_rs\n"
           "test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out;\n"),
     PASS),
    ("tests 全 target 输出形态（Windows 斜杠 + bin 0 + doc 0 + ANSI）", judge_tests(
        0, "\x1b[0m\x1b[1m\x1b[32m     Running\x1b[0m unittests src\\lib.rs (target\\release\\deps\\liikesim_rs-abc.exe)\n"
           "\x1b[32mtest result: ok. 1155 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.34s\x1b[0m\n"
           "     Running unittests src\\main.rs (target\\release\\deps\\liikesim_rs-def.exe)\n"
           "test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n"
           "   Doc-tests liikesim_rs\n"
           "test result: ok. 0 passed; 0 failed; 0 ignored; 1 measured; 0 filtered out; finished in 0.00s\n"),
     PASS),
    ("tests 无汇总行 ⇒ 无法判定", judge_tests(101, "error[E0308]: mismatched types"), UNDETERMINED),
    ("tests 有汇总行但无 Running 标题行仍按汇总判定", judge_tests(
        0, "test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;\n"), PASS),
    # ---- TD-262（批次 202 / T-960）：`tests` 段失败用例点名 + 红日志落盘（`failed_test_summary` 为纯函数）
    ("tests 失败用例点名：逐条 FAILED 行 + failures: 名单去重 + panic 位置",
     failed_test_summary(_FAILED_OUTPUT), "失败用例（1）：a::flaky；panic 位置：src/a.rs:12:5"),
    ("tests 失败用例点名：ANSI 彩色 FAILED 行仍取到（CI CARGO_TERM_COLOR=always）",
     failed_test_summary("\x1b[31mtest a::flaky ... FAILED\x1b[0m\n"), "失败用例（1）：a::flaky"),
    ("tests 失败用例点名：只有 failures: 名单（stdout 块里的缩进行不算用例名）",
     failed_test_summary("failures:\n\n---- a::flaky stdout ----\n"
                         "thread 'a::flaky' panicked at src/a.rs:12:5:\n"
                         "assertion `left == right` failed\n  left: 1\n right: 2\n\n"
                         "failures:\n    a::flaky\n    b::slow\n\n"
                         "test result: FAILED. 2 passed; 2 failed; 0 ignored;\n"),
     "失败用例（2）：a::flaky, b::slow；panic 位置：src/a.rs:12:5"),
    ("tests 失败用例点名：全绿输出取到空摘要", failed_test_summary(_OK_OUTPUT), ""),
    ("tests detail 只在有失败痕迹时点名（红样本点名、全绿不点名）", _judge_tests_names(), PASS),
    ("tests 段红日志：非 PASS 落盘 / PASS 不落盘 / 不覆盖旧红日志 / 不可写不崩", _judge_tests_glue(), PASS),
    ("tests 段红日志：`_persist_test_log` 自身对 PASS 返回 None 且不建目录", _judge_persist_pass(), PASS),
    ("exit 0", judge_exit("build", "x", 0, ""), PASS),
    ("exit 101", judge_exit("build", "x", 101, "error: could not compile"), FAIL),
    ("g1 一致（大小写不敏感）", judge_g1(G1_SHA256.lower(), G1_BYTES, G1_SHA256, G1_BYTES), PASS),
    ("g1 哈希错", judge_g1("00" * 32, G1_BYTES, G1_SHA256, G1_BYTES), FAIL),
    ("g1 字节数错", judge_g1(G1_SHA256, G1_BYTES + 1, G1_SHA256, G1_BYTES), FAIL),
    ("smoke 211 一致", judge_smoke(0, "通过 211/211\n分节之和 211 == 总 211：一致"), PASS,
     {"PROTO_SMOKE_ASSERTS": 211}),
    ("smoke 少一项", judge_smoke(0, "通过 210/210\n分节之和 210 == 总 210：一致"), FAIL,
     {"PROTO_SMOKE_ASSERTS": 211}),
    ("smoke 分节不一致", judge_smoke(0, "通过 211/211\n分节之和 209 == 总 211：不一致"), FAIL,
     {"PROTO_SMOKE_ASSERTS": 211}),
    ("smoke 无汇总行", judge_smoke(2, "环境失败"), UNDETERMINED),
    ("switches 36（恰等于）", judge_switches({f"LS_{i}" for i in range(36)}), PASS,
     {"LS_SWITCH_COUNT": 36}),
    ("switches 35（少一个）", judge_switches({f"LS_{i}" for i in range(35)}), FAIL,
     {"LS_SWITCH_COUNT": 36}),
    ("switches 37（多一个）", judge_switches({f"LS_{i}" for i in range(37)}), FAIL,
     {"LS_SWITCH_COUNT": 36}),
    ("bands 原版全进带", judge_exit("bands", "exit 0", 0, "全部进带：带的定义与官方口径自洽。"), PASS),
    ("bands 原版出带", judge_exit("bands", "exit 0", 1, "[FAIL] merge_speed_ms geo 原版 = 11.183"), FAIL),
    # TD-148-③：带定义指纹（防「原版仍进带、但带被单侧放宽」的假绿）
    ("bands 带指纹一致", judge_bands_fp("a" * 64, "a" * 64), PASS),
    ("bands 带指纹被改（放宽）必须红", judge_bands_fp("a" * 63 + "b", "a" * 64), FAIL),
    ("bands 取不到带指纹 ⇒ 无法判定", judge_bands_fp(None, "a" * 64), UNDETERMINED),
    ("deps 空 diff", judge_deps("", DEP_BASE_COMMIT), PASS),
    ("deps 有 diff", judge_deps("diff --git a/Cargo.toml", DEP_BASE_COMMIT), FAIL),
    ("deps git 不可用", judge_deps(None, DEP_BASE_COMMIT), UNDETERMINED),
    # ---- `deps` 段遮蔽面（纯函数、不经 git）：只遮蔽本 crate 自身 `version` 行，其余任何改动照旧判红
    ("deps 遮蔽：toml 只把 `[package]` 里的 version 行换成占位，其余行逐字保留",
     _mask_own_version("Cargo.toml", _DEP_TOML.split("\n")),
     _DEP_TOML.replace(_OLD, _OWN_VERSION_MASK).split("\n")),
    ("deps 遮蔽：lock 只把 liikesim-rs 块里的 version 行换成占位，依赖块不动",
     _mask_own_version("Cargo.lock", _DEP_LOCK.split("\n")),
     _DEP_LOCK.replace(_OLD, _OWN_VERSION_MASK).split("\n")),
    ("deps 只有本 crate version 变（toml）⇒ 遮蔽后零 diff", _judge_masked("Cargo.toml", _DEP_TOML, _DEP_TOML.replace(_OLD, _NEW)), PASS),
    ("deps 只有本 crate version 变（lock）⇒ 遮蔽后零 diff", _judge_masked("Cargo.lock", _DEP_LOCK, _DEP_LOCK.replace(_OLD, _NEW)), PASS),
    ("deps 工作区 CRLF / 基线 LF 且只有本 crate version 变 ⇒ 仍零 diff",
     _judge_masked("Cargo.lock", _DEP_LOCK, _DEP_LOCK.replace(_OLD, _NEW).replace("\n", "\r\n")), PASS),
    ("deps 基线 CRLF / 工作区 LF 且只有本 crate version 变 ⇒ 仍零 diff",
     _judge_masked("Cargo.lock", _DEP_LOCK.replace("\n", "\r\n"), _DEP_LOCK.replace(_OLD, _NEW)), PASS),
    ("deps 依赖版本变（lock 的 itoa）必须红",
     _judge_masked("Cargo.lock", _DEP_LOCK, _DEP_LOCK.replace('version = "1.0.19"', 'version = "1.0.20"')), FAIL),
    ("deps 根 [dependencies] 新增依赖（lock 未动）必须红",
     _judge_masked("Cargo.toml", _DEP_TOML, _DEP_TOML.replace('serde_json = "1"\n', 'serde_json = "1"\nanyhow = "1"\n')), FAIL),
    ("deps 本 crate 锁块的 dependencies 列表变必须红",
     _judge_masked("Cargo.lock", _DEP_LOCK, _DEP_LOCK.replace(' "serde_json",\n]', ' "serde_json",\n "anyhow",\n]')), FAIL),
    ("deps [package] 的 edition 变必须红",
     _judge_masked("Cargo.toml", _DEP_TOML, _DEP_TOML.replace('edition = "2024"', 'edition = "2027"')), FAIL),
    ("deps [package] 之后的表里另有 version = 行（不属本 crate）⇒ 不计入，只有本 crate version 变仍零 diff",
     _judge_masked("Cargo.toml", _DEP_TOML_META, _DEP_TOML_META.replace(_OLD, _NEW)), PASS),
    ("deps [package] 里有两行 version（非法清单）⇒ 不遮蔽，只有 version 变也红",
     _judge_masked("Cargo.toml", _DEP_TOML_TWICE, _DEP_TOML_TWICE.replace(_OLD + "\n" + _OLD, _NEW + "\n" + _OLD)),
     FAIL),
    ("deps 没有 [package] 表 ⇒ 不遮蔽，两侧只有 version 变也红",
     _judge_masked("Cargo.toml", _DEP_TOML.replace("[package]\n", ""),
                   _DEP_TOML.replace("[package]\n", "").replace(_OLD, _NEW)), FAIL),
    ("deps toml 有两个 [package] 表（非法清单）⇒ 不遮蔽，只有本 crate version 变也红",
     _judge_masked("Cargo.toml", _DEP_TOML_TWO_PKG, _DEP_TOML_TWO_PKG.replace(_OLD, _NEW)), FAIL),
    ("deps [package] 的 name 不是 liikesim-rs ⇒ 不遮蔽，两侧只有 version 变也红",
     _judge_masked("Cargo.toml", _DEP_TOML.replace('name = "liikesim-rs"', 'name = "other"'),
                   _DEP_TOML.replace('name = "liikesim-rs"', 'name = "other"').replace(_OLD, _NEW)), FAIL),
    ("deps 锁里有两个 liikesim-rs 块 ⇒ 两块都不遮蔽，第一块只有 version 变也红",
     _judge_masked("Cargo.lock", _DEP_LOCK_TWICE,
                   _DEP_LOCK_TWICE.replace('version = "0.2.0"', 'version = "0.3.0"')), FAIL),
    ("churn 1001 行超限", judge_churn(1001, 0, 0, 0), FAIL, {"HUMAN_LINE_MAX": 1000}),
    ("churn 恰 1000 行 PASS", judge_churn(1000, 0, 0, 0), PASS, {"HUMAN_LINE_MAX": 1000}),
    ("churn 机械行不进分母（1200−1200=0）", judge_churn(1200, 0, 1200, 0), PASS,
     {"HUMAN_LINE_MAX": 1000}),
    ("churn 两侧机械行各自扣除（216/168 − 169/168 ⇒ 人写 47）",
     judge_churn(216, 168, 169, 168), PASS, {"HUMAN_LINE_MAX": 1000}),
    ("churn 单侧扣除倒挂夹到 0", judge_churn(0, 5, 10, 0), PASS, {"HUMAN_LINE_MAX": 1000}),
    ("churn 二进制按 0 计但具名列出", _judge_churn_binaries(), PASS),
    # ---- /retro #3：api_surface 段的三值映射
    ("api_surface exit 0（无未声明 public 项移除）", judge_api_surface(0, "[OK] 未发现"), PASS),
    ("api_surface exit 1（public 项被收窄且未声明）",
     judge_api_surface(1, "[FAIL] 以下 public 项被删除 / 收窄 / 改签名"), FAIL),
    ("api_surface exit 2（取不到 HEAD^）⇒ 无法判定",
     judge_api_surface(2, "[无法判定] 取不到提交 HEAD^"), UNDETERMINED),
    ("numstat 二进制列按 0 计", parse_numstat("7\t0\tCODE_WIKI.md\n-\t-\tbin.dat\n"),
     [(7, 0, "CODE_WIKI.md"), (0, 0, "bin.dat")]),
    # `部分` 必须折 2：它是「该段没完整判成」（例：某段只判了子判据）。
    ("聚合 全 PASS / 含 FAIL / 含无法判定 / 部分必须折 2（不得冒充 0）",
     [aggregate([Verdict("a", s, "", "")]) for s in (PASS, FAIL, UNDETERMINED, PARTIAL)], [0, 1, 2, 2]),
    ("聚合 FAIL 优先于无法判定", aggregate([Verdict("a", UNDETERMINED, "", ""),
                                            Verdict("b", FAIL, "", "")]), 1),
]


def _self_check() -> int:
    """跑判据自检；返回 0 = 判据仍灵敏，1 = 有判据失效，2 = **样本过期**（样本与常量不一致）。

    三值契约（TD-112：`2` 的第二种成因）：

    | 码 | 含义 | 判据 |
    |---|---|---|
    | `0` | 全部样本与期望一致 ⇒ 判据仍灵敏 | — |
    | `1` | 某样本失败，且其 `assumes` 全部相符（或未声明）⇒ **判据失效** | 保留原文「判据已不灵敏」 |
    | `2` | 某样本失败，且 `assumes` 里某常量的**当前值 ≠ 声明值** ⇒ **样本过期** | 打印「样本过期：常量 X 已从 a 改为 b，请同步样本」并**显式说明不是判据失效** |

    **样本过期为什么是 2 而不是 0**：那一刻自检**根本没有验证任何判据** —— 样本按旧常量写、
    判据按新常量算，两侧根本没被对照过，属「没判成」⇒ 必须非零、不能冒充通过。但它也不是
    「判了且不合格」⇒ 用 1 会把维护者引去「修判据」，那正是 TD-112 要治的误诊
    （F-07 实测：合法地把 `WARNING_MAX` 收紧，自检却报「判据已不灵敏」）。
    两类**同现**时 `1` 优先（红已确定，与 [`aggregate`] 的优先级同构）。

    `assumes` 的键必须是本模块的顶层常量名：写成不存在的名字属**脚本 bug**（不是样本过期，
    也不是判据失效）⇒ 打 `[BROKEN]` 并返回 1，且用**独立**的汇总句，否则拼错名字会永远被判成
    「样本过期」而把真失效盖住。

    另锁三条**结构性**事实（不是判据，是脚本的存在理由）：`--fast` 段清单固定（含 `test_names`，不含
    `churn`）、`--full` = `--fast` + 追加段、语料常量份数与 [`CORPUS_COUNT`] 一致（§4 第 6 条「清单一处」）。
    """
    bad = 0
    broken = 0
    stale_cases = 0
    for case in SELF_CASES:
        label, got, want = case[0], case[1], case[2]
        assumes: dict[str, float] = case[3] if len(case) > 3 else {}
        if (got.status if isinstance(got, Verdict) else got) == want:
            continue
        unknown = sorted(name for name in assumes if name not in globals())
        if unknown:
            # 「自检脚本写错了」既不是样本过期也不是判据失效：必须自成一类，
            # 否则拼错常量名会永远被判成「样本过期」而把真失效盖住。
            print(f"[BROKEN] {label}: assumes 里写了不存在的常量名 {unknown}"
                  f"（拼错常量名 ≠ 样本过期，也不是判据失效）", file=sys.stderr)
            broken += 1
            continue
        # 与**声明值**比，不是与当前常量比（后者恒等 ⇒ 永不触发）。
        changed = [(name, was, globals()[name]) for name, was in assumes.items()
                   if globals()[name] != was]
        if changed:
            stale_cases += 1
            for name, was, now in changed:
                print(f"[STALE] {label}: 样本过期：常量 {name} 已从 {was} 改为 {now}，"
                      f"请同步样本字面量（**不是判据失效**）", file=sys.stderr)
            continue
        print(f"[FAIL] {label}: 实得 {got}，期望 {want}", file=sys.stderr)
        bad += 1
    if SEGMENTS_FAST != ("build", "warnings", "tests", "test_names", "doc_sync") \
            or set(SEGMENTS_FULL) != set(SEGMENTS_FAST) | set(SEGMENTS_EXTRA) \
            or len(set(CORPORA)) != CORPUS_COUNT or len(CORPORA) != CORPUS_COUNT \
            or "api_surface" not in SEGMENTS_EXTRA or "api_surface" in SEGMENTS_FAST \
            or "test_names" not in SEGMENTS_FAST or "churn" in SEGMENTS_FAST:
        print(f"[BROKEN] 段清单/语料常量被改动：--fast {SEGMENTS_FAST} / --full {SEGMENTS_FULL} / "
              f"语料 {len(CORPORA)} 份（api_surface 必须只在 --full、test_names 必须在 --fast）",
              file=sys.stderr)
        broken += 1
    if bad:
        print(f"自检失败 {bad} 项：判据已不灵敏，停止（不给出任何「通过」结论）", file=sys.stderr)
    if broken:
        print(f"自检脚本自身有错 {broken} 项：先修脚本，别去改判据（判据此刻一个都没判成）",
              file=sys.stderr)
    if bad or broken:
        return 1
    if stale_cases:
        print(f"自检未完成 {stale_cases} 项：样本过期（常量已变、样本字面量还是旧值）——"
              f"**不是判据失效**，判据本身没被验证过。请按上方 [STALE] 把样本字面量同步到"
              f"当前常量值后重跑；在此之前不给任何「通过」结论。", file=sys.stderr)
        return 2
    print(f"[OK] 自检通过：--fast {len(SEGMENTS_FAST)} 段 / --full {len(SEGMENTS_FULL)} 段 / "
          f"语料 {CORPUS_COUNT} 份 / 硬常量 G1 {G1_SHA256[:8]}… {G1_BYTES} B、warning ≤ "
          f"{WARNING_MAX}、LS_* {LS_SWITCH_COUNT}、冒烟 {PROTO_SMOKE_ASSERTS} 项")
    return 0

# ---------------------------------------------------------------- CLI


def _run_segment(name: str, fn: Callable[[], Verdict]) -> tuple[Verdict, list[str]]:
    """并发执行一段：返回 `(verdict, 本段缓冲输出)`；段自身抛异常折成「无法判定」。

    缓冲经线程局部 `_LOG.sink` 收集（`_emit`），主线程按 todo 顺序统一打印 ⇒ 不同段的输出
    不交错、汇总顺序保持稳定。异常折成 `无法判定` 而不是让主进程崩掉：崩掉会以 exit 1 结束，
    与「有 FAIL」同码（`_run` 注释里同一条理由），而「段自己炸了」属于没判成。
    """
    buf: list[str] = []
    _LOG.sink = buf
    try:
        verdict = fn()
    except Exception:  # noqa: BLE001 —— 段崩溃属「没判成」，不静默成 PASS
        buf.append(traceback.format_exc())
        verdict = Verdict(name, UNDETERMINED, "该段完整执行", "段执行抛异常（traceback 见上）",
                          "段崩溃 ⇒ 无法判定 ≠ 通过")
    finally:
        _LOG.sink = None
    return verdict, buf


def main(argv: list[str] | None = None) -> int:
    """CLI 入口。返回三值退出码（0 PASS / 1 FAIL / 2 无法判定）。"""
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--fast", action="store_true",
                      help="提交前：cargo build --release --locked + warning 计数 + "
                           "cargo test --release --locked（全 target）+ test_names + doc_sync --check；"
                           "全量另跑 python 段")
    mode.add_argument("--full", action="store_true",
                      help="收尾：--fast 全部 + G1 + proto_smoke + 7 份语料 + 带自检/指纹 + 判据自检 "
                           "+ 变更量核算（人写 ≤1000）+ public API 面守卫（独立段并发执行，--jobs 控制并发度）")
    ap.add_argument("--only", action="append", default=[], metavar="NAME",
                    help=f"只跑指定段（可重复，或逗号分隔 `--only g1,corpora`）；"
                         f"可选：{', '.join(SEGMENTS_FULL)}")
    ap.add_argument("--corpora-net", type=Path, help="覆盖无检测器语料的路网（CI）")
    ap.add_argument("--jobs", type=int, default=4,
                    help="并发执行的段数上限（默认 4；1 = 串行）。build/warnings 与 tests 总是先串行")
    ap.add_argument("--root", default=None, help="仓库根（默认取本脚本的上一级）")
    ap.add_argument("--skip-runs-refs", action="store_true",
                    help="CI 干净克隆：doc_sync 跳过 gitignored 的 runs/ 引用存在性校验")
    ap.add_argument("--expect-g1", default=G1_SHA256, help="覆盖 G1 期望哈希（可失败性实测）")
    ap.add_argument("--expect-g1-bytes", type=int, default=G1_BYTES,
                    help="覆盖 G1 期望字节数（可失败性实测）")
    ap.add_argument("--verbose", action="store_true", help="打印每条实际执行的命令")
    ap.add_argument("--log-dir", default=None, metavar="DIR",
                    help=f"显式指定时保留 corpora 日志。tests 段非 PASS 时原始 cargo test 输出的落盘目录"
                         f"（默认 <仓库根>/.scratch/gate，文件名 {TEST_LOG_NAME}）；"
                         f"PASS 不写；目录不可写只提示、不改判据")
    ap.add_argument("--self-test", action="store_true",
                    help="只跑判据自检（不碰被测仓库）；退出码 0 判据灵敏 / "
                         "1 判据失效 / 2 未判成（无法判定，或样本过期：样本的 assumes 声明值"
                         " ≠ 常量当前值 —— 那不是判据失效，同步样本字面量即可）")
    args = ap.parse_args(argv)

    if args.self_test:
        return _self_check()
    if not (args.fast or args.full):
        ap.error("必须给 --fast 或 --full（或 --self-test）")
    only = [part.strip() for item in args.only for part in item.split(",") if part.strip()]
    if unknown := [n for n in only if n not in SEGMENTS_FULL]:
        ap.error(f"未知段名 {unknown}；可选：{', '.join(SEGMENTS_FULL)}")
    if args.jobs < 1:
        ap.error("--jobs 必须 ≥ 1")

    root = Path(args.root).resolve() if args.root else Path(__file__).resolve().parent.parent
    log_dir = Path(args.log_dir) if args.log_dir else root / ".scratch" / "gate"
    todo = [n for n in (SEGMENTS_FULL if args.full else SEGMENTS_FAST)
            if not only or n in only]
    if not todo:
        ap.error(f"--only {only} 与所选模式无交集")
    tmp = Path(tempfile.mkdtemp(prefix="liikesim-gate-"))
    corpus_dir = log_dir.resolve() / "corpora" if args.log_dir else tmp
    doc_cmd = [sys.executable, str(root / "scripts" / "doc_sync.py"), "--check"]
    if args.skip_runs_refs:
        doc_cmd.append("--skip-runs-refs")
    # 段名 → 执行函数；`build` / `warnings` 共用一次 `cargo build`（见下方 `built`）。
    steps: dict[str, Callable[[], Verdict]] = {
        # **全部 target**（不加 `--lib`）：`src/main.rs` 的 `serve_args_*` 只在 bin target 里，
        # 加 `--lib` 会把它们静默排除在门禁之外（`td-cleanup` 修复轮实测：4 条从未被跑过）。
        # `tests` 实际走下方串行路径（早停语义）；这里保留同一定义，免得两处调用点各写一份。
        "tests": lambda: _tests(root, log_dir, args.verbose),
        "python": lambda: _python_tests(root, args.verbose),
        "doc_sync": lambda: judge_exit("doc_sync", "exit 0（机械标记与文件引用一致）", *_run(
            doc_cmd, root, args.verbose)),
        "g1": lambda: _g1(root, tmp, args.verbose, args.expect_g1, args.expect_g1_bytes),
        "proto_smoke": lambda: _proto_smoke(root, tmp, args.verbose),
        "corpora": lambda: _corpora(root, corpus_dir, args.verbose, args.corpora_net),
        "bands": lambda: _bands(root, args.verbose),
        # TD-148-②（批次 77）：`--self-test` 以前不在任何门禁段 ⇒ 它曾恒 exit 2 也无人察觉。
        # 自检本身很便宜（纯内存判据），挂进 `--full`；`--self-test` 模式不会跑到这里（早退），无递归。
        "self_test": lambda: judge_exit("self_test", "exit 0（判据自检灵敏）", *_run(
            [sys.executable, str(Path(__file__).resolve()), "--self-test"], root, args.verbose)),
        "switches": lambda: _switches(root),
        "deps": lambda: _deps(root, args.verbose),
        "churn": lambda: _churn(root, args.verbose),
        "api_surface": lambda: _api_surface(root, args.verbose),
        "test_names": lambda: _test_names(root, args.verbose)}

    print(f"gate.py：{'--full' if args.full else '--fast'} 共 {len(todo)} 段；仓库根 {root}"
          + (f"；并发 {args.jobs} 路（build/tests 串行，其余并发）" if args.jobs > 1 else ""))
    verdicts_by_name: dict[str, Verdict] = {}
    order: list[str] = []
    try:
        built: dict[str, Verdict] = {}
        if any(n in ("build", "warnings") for n in todo):
            built = _build(root, args.verbose)
        for name in [n for n in todo if n in ("build", "warnings")]:
            verdicts_by_name[name] = built[name]
            order.append(name)
        # 早停：build FAIL（warnings FAIL 不早停）⇒ 后面段没有信息量；tests FAIL ⇒ 同理。
        stopped = "build" in built and built["build"].status == FAIL
        if stopped:
            print("       （build 已 FAIL，后续段跳过 —— 结论已定）")
        if not stopped and "tests" in todo:
            verdicts_by_name["tests"] = _tests(root, log_dir, args.verbose)
            order.append("tests")
            if verdicts_by_name["tests"].status == FAIL:
                stopped = True
                print("       （tests 已 FAIL，后续段跳过 —— 结论已定）")
        if not stopped:
            rest = [n for n in todo if n not in verdicts_by_name]
            if args.jobs > 1 and len(rest) > 1:
                # 并发：每个段在独立线程里跑、输出进本线程缓冲，主线程按 todo 顺序打印 ⇒ 汇总顺序不变。
                with ThreadPoolExecutor(max_workers=min(args.jobs, len(rest))) as pool:
                    futures = [pool.submit(_run_segment, n, steps[n]) for n in rest]
                    collected = [f.result() for f in futures]
                for name, (verdict, buf) in zip(rest, collected):
                    for line in buf:
                        print(line, flush=True)
                    verdicts_by_name[name] = verdict
                    order.append(name)
            else:
                for name in rest:
                    verdicts_by_name[name] = steps[name]()
                    order.append(name)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)  # 84 MB CSV 与冒烟日志一并删净，绝不留仓库里
    verdicts = [verdicts_by_name[name] for name in order]
    render(verdicts)
    return aggregate(verdicts)


if __name__ == "__main__":
    sys.exit(main())
