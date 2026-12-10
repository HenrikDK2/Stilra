#!/usr/bin/env python3
"""Tests for scripts/dev/ctx (run: python3 scripts/dev/test_ctx.py). Throwaway git repos only."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import ctx_bench  # noqa: E402
import ctx_cmds  # noqa: E402
import ctx_history  # noqa: E402
import ctx_impact  # noqa: E402
import ctx_index  # noqa: E402
import ctx_pack  # noqa: E402
import ctx_rust  # noqa: E402
from ctx_terms import query_terms, tokens_of  # noqa: E402

CARGO = '[package]\nname = "{name}"\n[dependencies]\n{deps}\n'
CLOCK = """//! Virtual clock.
use std::time::Duration;

const LIMIT: u32 = 4;
static TABLE: [u8; 2] = [1, 2];

/// Virtual now, as the compositor reads it.
pub fn virtual_now() -> u64 {
    let s = r#"{ not a brace "#;
    let c = '{';
    0
}

pub struct Clock<'a> {
    name: &'a str,
}

impl<'a> std::fmt::Debug for Clock<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        Ok(())
    }
}

impl Clock<'_> {
    pub const fn rearm_timer(&self, dt: Duration) -> bool {
        virtual_now() > 0
    }
}

extern "C" {
    fn clock_gettime(clock: i32) -> i32;
}

#[cfg(test)]
mod tests {
    #[test]
    fn rearm_works() {
        super::virtual_now();
    }
}
"""
USER = "pub fn tick() -> u64 {\n    clock::virtual_now()\n}\n"


def run(root, *args):
    subprocess.run(args, cwd=root, check=True, capture_output=True)


def write(root, path, text):
    target = Path(root) / path
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(text)


def make_repo(root):
    run(root, "git", "init", "-q", "-b", "main")
    run(root, "git", "config", "user.email", "t@example.invalid")
    run(root, "git", "config", "user.name", "t")
    (Path(root) / ".gitignore").write_text("/.target/\n")
    write(root, "libs/clock/Cargo.toml", CARGO.format(name="clock", deps=""))
    write(root, "libs/clock/src/lib.rs", CLOCK)
    write(
        root,
        "apps/user/Cargo.toml",
        CARGO.format(name="user", deps='clock = { path = "../../libs/clock" }'),
    )
    write(root, "apps/user/src/main.rs", USER)
    write(
        root,
        "scripts/tool.py",
        '"""Tool."""\n\n\ndef parse_window_state(text):\n'
        '    """Parse a window state."""\n    return text\n',
    )
    write(root, "notes/guide.md", "# Guide\n\n## Window state\nHow window state persists.\n")
    run(root, "git", "add", "-A")
    run(root, "git", "commit", "-qm", "clock: virtual clock and user")


def bump(path):
    """Edit PATH and move its mtime so a same-second rewrite is still detected."""
    info = os.stat(path)
    os.utime(path, ns=(info.st_atime_ns, info.st_mtime_ns + 2_000_000_000))


class LexerTest(unittest.TestCase):
    def test_items_spans_and_kinds(self):
        items = {(i.parent, i.name): i for i in ctx_rust.items(CLOCK)}
        self.assertEqual(items[("", "LIMIT")].kind, "const")
        self.assertEqual(items[("", "TABLE")].sig, "static TABLE: [u8; 2]")
        now = items[("", "virtual_now")]
        self.assertEqual((now.start, now.line, now.end), (7, 8, 12))
        self.assertEqual(now.doc, "Virtual now, as the compositor reads it.")
        self.assertEqual(
            items[("Clock", "rearm_timer")].sig,
            "pub const fn rearm_timer(&self, dt: Duration) -> bool",
        )
        self.assertIn(("Clock", "fmt"), items)
        self.assertIn(("", "clock_gettime"), items)
        self.assertTrue(items[("tests", "rearm_works")].test)
        self.assertFalse(now.test)

    def test_terms_split_identifiers(self):
        self.assertEqual(query_terms("WindowStates: the window_state fix"), ["window", "state"])


class IndexTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        make_repo(self.root)

    def tearDown(self):
        self.tmp.cleanup()

    def test_stale_index_sees_edits_new_and_deleted_files(self):
        view = ctx_index.ensure(self.root).view
        self.assertEqual(view.find_symbol("brand_new_symbol"), [])
        lib = self.root / "libs/clock/src/lib.rs"
        lib.write_text(CLOCK + "\npub fn brand_new_symbol() {}\n")
        bump(lib)
        index = ctx_index.ensure(self.root)
        self.assertEqual(index.stats["parsed"], 1)
        self.assertEqual(len(index.view.find_symbol("brand_new_symbol")), 1)
        text = ctx_cmds.find(index.view, "brand new symbol")[0]
        self.assertIn("brand_new_symbol", text)
        write(self.root, "apps/user/src/extra.rs", "pub fn untracked_helper() {}\n")
        self.assertEqual(len(ctx_index.ensure(self.root).view.find_symbol("untracked_helper")), 1)
        (self.root / "apps/user/src/extra.rs").unlink()
        index = ctx_index.ensure(self.root)
        self.assertEqual(index.view.find_symbol("untracked_helper"), [])
        self.assertEqual(index.stats["removed"], 1)

    def test_warm_index_reparses_nothing(self):
        ctx_index.ensure(self.root)
        self.assertEqual(
            ctx_index.ensure(self.root).stats,
            {"parsed": 0, "changed": 0, "rehashed": 0, "removed": 0},
        )

    def test_queries(self):
        view = ctx_index.ensure(self.root).view
        history = ctx_history.ensure(self.root)
        text, files, _ = ctx_cmds.find(view, "rearm timer", history)
        self.assertEqual(files[0][0], "libs/clock/src/lib.rs")
        self.assertIn("rearm_timer", text)
        shown, code = ctx_cmds.show(view, "Clock::rearm_timer")
        self.assertEqual(code, 0)
        self.assertIn("libs/clock/src/lib.rs:25-27", shown)
        self.assertIn("uses:", shown)
        self.assertIn("virtual_now", shown)
        outline = ctx_cmds.outline(view, "clock")[0]
        self.assertIn("pub fn virtual_now() -> u64", outline)
        self.assertNotIn("rearm_works", outline)
        impact = ctx_impact.impact(view, "virtual_now", history)[0]
        self.assertIn("apps/user/src/main.rs:2 tick", impact)
        self.assertIn("tests (1 items in 1 files)", impact)
        self.assertIn("test-crates -p clock -p user", impact)
        packed, chosen = ctx_pack.pack(view, "window state", 120, history)
        self.assertLessEqual(tokens_of(packed), 140)
        self.assertTrue({"scripts/tool.py", "notes/guide.md"} & {u["path"] for u in chosen})

    def test_incremental_history_and_bench(self):
        ctx_history.ensure(self.root)
        write(self.root, "apps/user/src/main.rs", USER + "\npub fn rearm_timer_twice() {}\n")
        write(self.root, "libs/clock/src/lib.rs", CLOCK + "\n// timer twice\n")
        run(self.root, "git", "commit", "-qam", "user: rearm timer twice")
        history = ctx_history.ensure(self.root)
        self.assertEqual(history.count["apps/user/src/main.rs"], 2)
        self.assertGreater(
            dict(history.neighbours("apps/user/src/main.rs"))["libs/clock/src/lib.rs"], 0.9
        )
        cases = ctx_bench.build_cases(self.root, "main", 5)
        self.assertEqual([c["subject"] for c in cases], ["user: rearm timer twice"])
        self.assertEqual(cases[0]["truth"], {"apps/user/src/main.rs", "libs/clock/src/lib.rs"})
        rows = ctx_bench.score(cases, ctx_bench.DEFAULTS)
        self.assertEqual(rows[0]["files"], 1.0)


class RepoTest(unittest.TestCase):
    def test_one_file_edit_rebuild_under_two_seconds(self):
        root = HERE.parents[1]
        ctx_index.ensure(root)

        with tempfile.NamedTemporaryFile("w", suffix=".py", dir=HERE, prefix="ctx_probe_") as probe:
            probe.write("def ctx_probe_symbol():\n    pass\n")
            probe.flush()
            started = time.perf_counter()
            index = ctx_index.ensure(root)
            elapsed = time.perf_counter() - started
            self.assertTrue(index.view.find_symbol("ctx_probe_symbol"))

        self.assertLess(elapsed, 2.0)
        ctx_index.ensure(root)

    def test_cli_find_runs(self):
        command = [sys.executable, str(HERE / "ctx"), "find", "token", "ledger"]
        result = subprocess.run(command, capture_output=True, text=True, check=False)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("scripts/dev/token_ledger.py", result.stdout)


if __name__ == "__main__":
    unittest.main()
