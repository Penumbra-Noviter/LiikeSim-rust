"""Regression tests for the documentation gates (`doc_sync` / `doc_standards_check`)."""
from __future__ import annotations

from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

from scripts import doc_sync, doc_standards_check
from scripts.doc_sync import DocSync

__all__ = []


class TestWiki(TestCase):
    """Exercise marker boundaries using a small repository."""

    def test_consistency_guards(self) -> None:
        """A disabled check must break the self-test, even when other checks still fail."""
        self.assertEqual(doc_sync.main(["--self-test"]), 0)
        for name in ("check_g1_consistency", "check_ls_consistency"):
            with self.subTest(name=name), patch.object(DocSync, name, return_value=([], "")):
                with redirect_stderr(StringIO()) as diagnostic:
                    self.assertEqual(doc_sync.main(["--self-test"]), 1)
                self.assertIn("[FAIL]", diagnostic.getvalue())

    def test_check_requires_self_test(self) -> None:
        """A self-test failure blocks an otherwise clean check."""
        with patch.object(doc_sync, "_self_test", return_value=1), patch.object(DocSync, "check", return_value=[]):
            self.assertEqual(doc_sync.main(["--check"]), 1)

    def test_grouped_locations(self) -> None:
        """Marker is a per-file count summary + name digest; names are printed on demand."""
        with TemporaryDirectory() as temp:
            root = Path(temp)
            src = root / "src"
            src.mkdir()
            sync = DocSync(root)
            self.assertIn("当前没有测试", sync.render("test_list"))
            sample = "#[test]\nfn same() {}\n"
            (src / "a.rs").write_text(sample + "#[test]\nasync fn other() {}", encoding="utf8")
            (src / "b.rs").write_text("\n" + sample, encoding="utf8")
            listing = sync.render("test_list")
            self.assertIn("摘要：按源文件列出 `#[test]` 计数", listing)
            self.assertIn("| `src/a.rs` | 2 |", listing)
            self.assertIn("| `src/b.rs` | 1 |", listing)
            self.assertIn("| **合计** | **3** |", listing)
            self.assertIn("共 **3** 个测试", listing)
            self.assertIn("清单指纹", listing)
            # 逐测试名只在 --inventory 明细里，不进入持久标记
            self.assertNotIn("- `same`", listing)
            inventory = sync.render_inventory()
            self.assertIn("#### `src/a.rs`\n\n- `same`\n- `other`", inventory)
            self.assertIn("#### `src/b.rs`\n\n- `same`", inventory)
            self.assertIn("共 **3** 个测试", inventory)
            # 注释/空行移动行号不应改变摘要或明细
            (src / "a.rs").write_text(
                "// shifted\n" + sample + "#[test]\nasync fn other() {}", encoding="utf8")
            self.assertEqual(sync.render("test_list"), listing)
            self.assertEqual(sync.render_inventory(), inventory)
            # 测试声明顺序变化（集合不变）不漂移
            (src / "a.rs").write_text(
                "#[test]\nasync fn other() {}\n#[test]\nfn same() {}", encoding="utf8")
            self.assertEqual(sync.render("test_list"), listing)

    def test_inventory_cli(self) -> None:
        """--inventory prints the detailed names on demand and writes nothing."""
        with TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "src").mkdir()
            (root / "src/a.rs").write_text("#[test]\nfn demo() {}\n", encoding="utf8")
            with redirect_stdout(StringIO()) as out:
                self.assertEqual(doc_sync.main(["--inventory", "--root", str(root)]), 0)
            self.assertIn("#### `src/a.rs`\n\n- `demo`", out.getvalue())
            self.assertFalse((root / "wiki").exists())

    def test_test_list_marker_catches_name_changes(self) -> None:
        """Renaming/adding/removing tests changes the marker or digest and is caught by check()."""
        with TemporaryDirectory() as temp:
            root = Path(temp)
            src = root / "src"
            src.mkdir()
            (root / "wiki").mkdir()
            marker = "<!-- doc_sync:begin {0} -->\n<!-- doc_sync:end -->\n"
            (root / "CODE_WIKI.md").write_text(
                "".join(marker.format(n) for n in ("src_size", "env_switch_count", "tools_count")),
                encoding="utf8")
            (root / "wiki/test-list.md").write_text(marker.format("test_list"), encoding="utf8")
            source = src / "a.rs"
            source.write_text("#[test]\nfn same() {}\n", encoding="utf8")
            sync = DocSync(root)
            sync.write()
            problems = sync.check()
            self.assertFalse(any(p.startswith("标记 `test_list` 漂移") for p in problems))
            for change, kind in (
                ("#[test]\nfn renamed() {}\n", "rename"),
                ("#[test]\nfn same() {}\n#[test]\nfn extra() {}\n", "add"),
                ("#[test]\nfn other() {}\n", "remove"),
                ("#[test]\nfn same() {}\n#[test]\nfn same() {}\n", "duplicate"),
                ("#[test]\nfn same() {}\n#[test]\nfn moved() {}\n", "move-in"),
            ):
                source.write_text(change, encoding="utf8")
                problems = sync.check()
                self.assertTrue(
                    any(p.startswith("标记 `test_list` 漂移") for p in problems),
                    f"{kind} change must drift the test_list marker: {problems}",
                )
                sync.write()
                self.assertFalse(
                    any(p.startswith("标记 `test_list` 漂移") for p in sync.check())
                )
            # 真正的跨文件移动（a.rs → b.rs）：同数量、同名、不同路径也须漂移
            source.write_text("#[test]\nfn same() {}\n", encoding="utf8")
            sync.write()
            source.write_text("", encoding="utf8")
            (src / "b.rs").write_text("#[test]\nfn same() {}\n", encoding="utf8")
            problems = sync.check()
            self.assertTrue(
                any(p.startswith("标记 `test_list` 漂移") for p in problems),
                f"cross-file move must drift the test_list marker: {problems}",
            )
            sync.write()
            self.assertFalse(any(p.startswith("标记 `test_list` 漂移") for p in sync.check()))

    def test_tool_sources(self) -> None:
        """Count shared names once, ignore generated blocks and unrelated volumes."""
        with TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "wiki").mkdir()
            generated = "<!-- doc_sync:begin tools_count -->tools/fake.py<!-- doc_sync:end -->"
            (root / "CODE_WIKI.md").write_text("tools/a.py " + generated, encoding="utf8")
            volume = root / "wiki/tools.md"
            (root / "wiki/other.md").write_text("tools/other.py", encoding="utf8")
            sync = DocSync(root)
            self.assertIn("缺少文档 wiki/tools.md", sync.check_refs())
            volume.write_text(generated + " tools/a.py tools/b.ps1", encoding="utf8")
            self.assertEqual(sync.documented_tools(), {"a.py", "b.ps1"})
            self.assertNotIn("缺少文档 wiki/tools.md", sync.check_refs())

    def test_docs_discovers_devlog_volumes(self) -> None:
        """DOCS lists active docs only; devlog/*.md is discovered by directory scan (sorted, no recursion)."""
        self.assertFalse([d for d in doc_sync.DOCS if d.startswith("devlog/")])
        with TemporaryDirectory() as temp:
            root = Path(temp)
            sync = DocSync(root)
            # 无 devlog/ 目录（干净克隆 / 临时夹具）：docs() 仅 DOCS，不报错
            self.assertEqual(sync.docs(), doc_sync.DOCS)
            self.assertFalse([p for p in sync.check_refs() if "devlog/" in p])
            # 有 devlog/*.md：按文件名排序自动纳入，其悬空引用被 check_refs 报出
            (root / "devlog").mkdir()
            (root / "devlog/new.md").write_text("见 `src/missing.rs`\n", encoding="utf8")
            (root / "devlog/alpha.md").write_text("x\n", encoding="utf8")
            (root / "devlog/nested").mkdir()
            (root / "devlog/nested/deep.md").write_text("x\n", encoding="utf8")
            self.assertEqual(
                sync.docs(),
                doc_sync.DOCS + ("devlog/alpha.md", "devlog/new.md"),
            )
            refs = sync.check_refs()
            self.assertIn("devlog/new.md: 引用不存在 `src/missing.rs`", refs)
            self.assertFalse([p for p in refs if "nested/deep.md" in p])

    def test_docs_scan_still_reports_missing_active_doc(self) -> None:
        """Directory scan does not mask an absent active document."""
        with TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "devlog").mkdir()
            (root / "devlog/2026-12-volume.md").write_text("x\n", encoding="utf8")
            for doc in doc_sync.DOCS:
                if doc == "wiki/tools.md":
                    continue
                path = root / doc
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("x\n", encoding="utf8")
            self.assertEqual(DocSync(root).check_refs(), ["缺少文档 wiki/tools.md"])

    def test_docs_coverage_guard_removed(self) -> None:
        """The retired DOCS-registration guard is gone: devlog volumes are auto-discovered instead."""
        self.assertFalse(hasattr(DocSync, "check_docs_coverage"))

    def test_skip_private_docs_flag_removed(self) -> None:
        """The retired compat switch is gone: argparse rejects it (exit 2) and DocSync has no such option."""
        with redirect_stderr(StringIO()) as usage:
            with self.assertRaises(SystemExit) as exited:
                doc_sync.main(["--check", "--skip-private-docs"])
        self.assertEqual(exited.exception.code, 2)
        self.assertIn("unrecognized arguments: --skip-private-docs", usage.getvalue())
        with self.assertRaises(TypeError):
            DocSync(Path("."), skip_private_docs=True)

    def test_print_comment_baseline_flag_removed(self) -> None:
        """The retired comment-hygiene flag is gone: argparse rejects it (exit 2)."""
        with redirect_stderr(StringIO()) as usage:
            with self.assertRaises(SystemExit) as exited:
                doc_sync.main(["--check", "--print-comment-baseline"])
        self.assertEqual(exited.exception.code, 2)
        self.assertIn("unrecognized arguments: --print-comment-baseline", usage.getvalue())

    def test_comment_hygiene_check_removed(self) -> None:
        """The retired comment hygiene segment no longer exists on DocSync."""
        self.assertFalse(hasattr(DocSync, "check_comment_hygiene"))

    def test_missing_docs_reported_without_compat_skip(self) -> None:
        """Every missing DOCS entry is reported by refs/G1 checks; symbol refs in AGENTS.md are checked."""
        with TemporaryDirectory() as temp:
            root = Path(temp)
            sync = DocSync(root)
            refs = sync.check_refs()
            for doc in ("AGENTS.md", "DEV_LOG.md", "TO-TICKETS.md", "TECH_DEBT.md"):
                self.assertIn(f"缺少文档 {doc}", refs)
            g1_problems, _summary = sync.check_g1_consistency()
            self.assertTrue(any("无法读取 AGENTS.md" in p for p in g1_problems), g1_problems)
            (root / "src").mkdir()
            (root / "src/lib.rs").write_text("fn real_symbol() {}\n", encoding="utf8")
            (root / "AGENTS.md").write_text("见 `src/lib.rs::ghost_symbol`\n", encoding="utf8")
            symbol_problems = sync.check_symbol_refs()
            self.assertTrue(
                any("AGENTS.md" in p and "ghost_symbol" in p for p in symbol_problems),
                symbol_problems,
            )

    def test_skip_runs_refs_still_opt_in(self) -> None:
        """runs/ refs are checked by default; --skip-runs-refs stays the only explicit skip."""
        with TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "A.md").write_text("见 `runs/missing.csv`\n", encoding="utf8")
            with patch.object(doc_sync, "DOCS", ("A.md",)):
                self.assertIn(
                    "A.md: 引用不存在 `runs/missing.csv`", DocSync(root).check_refs()
                )
                self.assertEqual(DocSync(root, skip_runs_refs=True).check_refs(), [])

    def test_text_hygiene_reports_bad_chars_and_positions(self) -> None:
        """Control chars and U+FFFD are reported with line/col; clean text passes; >5 hits roll up."""
        with TemporaryDirectory() as temp:
            root = Path(temp)
            doc = root / "A.md"
            with patch.object(doc_sync, "DOCS", ("A.md",)):
                sync = DocSync(root)
                doc.write_text("ok\tline\r\nnext\n", encoding="utf8")
                self.assertEqual(sync.check_text_hygiene(), [])
                doc.write_text("a\x0bb\nc\x08d\n", encoding="utf8")
                self.assertEqual(
                    sync.check_text_hygiene(),
                    [
                        "A.md:1:2: 含非法字符 U+000B（疑似被 shell 转义吞字/乱码）",
                        "A.md:2:2: 含非法字符 U+0008（疑似被 shell 转义吞字/乱码）",
                    ],
                )
                doc.write_text("\ufffd\n" + "\x01" * 7, encoding="utf8")
                problems = sync.check_text_hygiene()
                self.assertEqual(problems[0], "A.md:1:1: 含非法字符 U+FFFD（疑似被 shell 转义吞字/乱码）")
                self.assertEqual(len(problems), 6, problems)
                self.assertEqual(problems[-1], "A.md: 另有 3 处非法字符（同类）（共 8 处）")

    def test_public_scan_helpers_do_not_cache_across_calls(self) -> None:
        """Direct calls to src_files/tests/src_switches/doc_switches must not serve stale text."""
        with TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "src").mkdir()
            (root / "wiki").mkdir()
            rs = root / "src" / "a.rs"
            wiki = root / "CODE_WIKI.md"

            rs.write_text("// LS_AAA\n#[test]\nfn same() {}\n", encoding="utf8")
            sync = DocSync(root)
            self.assertEqual(sync.src_files(), [("src/a.rs", 3)])
            rs.write_text(
                "// LS_BBB\n#[test]\nfn renamed() {}\n#[test]\nfn extra() {}\n", encoding="utf8")
            self.assertEqual(sync.src_files(), [("src/a.rs", 5)])

            sync = DocSync(root)
            self.assertEqual(sync.tests(), [("renamed", "src/a.rs:2"), ("extra", "src/a.rs:4")])
            rs.write_text("// LS_BBB\n#[test]\nfn only() {}\n", encoding="utf8")
            self.assertEqual(sync.tests(), [("only", "src/a.rs:2")])

            sync = DocSync(root)
            self.assertEqual(sync.src_switches(), {"LS_BBB"})
            rs.write_text("// LS_CCC\n#[test]\nfn only() {}\n", encoding="utf8")
            self.assertEqual(sync.src_switches(), {"LS_CCC"})

            wiki.write_text("LS_AAA\n", encoding="utf8")
            sync = DocSync(root)
            self.assertEqual(sync.doc_switches(), {"LS_AAA"})
            wiki.write_text("LS_DDD\n", encoding="utf8")
            self.assertEqual(sync.doc_switches(), {"LS_DDD"})

    def test_standards_reports_missing_path_ref(self) -> None:
        """Path-form .md refs must exist: the retired template exemption no longer masks a missing file."""
        with TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "A.md").write_text("x", encoding="utf8")
            (root / "docs").mkdir()
            (root / "docs/exists.md").write_text("x", encoding="utf8")
            table = (
                "## 一、文档清单与单一事实来源分配\n\n"
                "| 文档 | 角色 | 唯一来源 |\n|---|---|---|\n"
                "| `A.md` | fixture | 本文件 |\n\n"
                "## 四、机械门禁\n"
            )
            standards = root / "DOCUMENTATION_STANDARDS.md"
            standards.write_text(table + "\n见 `docs/exists.md`\n", encoding="utf8")
            existing = doc_standards_check.check_standards(root)
            self.assertFalse(any("总表引用不存在的文档" in v for v in existing), existing)
            # 曾由 _KNOWN_EXTERNAL 豁免的路径；不存在时也必须报违规
            standards.write_text(
                table + "\n见 `docs/documentation-standards.md`\n", encoding="utf8"
            )
            missing = doc_standards_check.check_standards(root)
            self.assertTrue(
                any("总表引用不存在的文档: docs/documentation-standards.md" in v for v in missing),
                missing,
            )

    def test_gate_cli_rejects_skip_private_docs(self) -> None:
        """gate.py no longer defines --skip-private-docs: argparse rejects the unknown flag (exit 2)."""
        repo = Path(__file__).resolve().parent.parent
        proc = subprocess.run(
            [sys.executable, str(repo / "tools/gate.py"), "--skip-private-docs"],
            cwd=repo, capture_output=True, text=True, encoding="utf-8", errors="replace",
        )
        self.assertEqual(proc.returncode, 2)
        self.assertIn("unrecognized arguments: --skip-private-docs", proc.stderr)
