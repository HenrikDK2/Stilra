#!/usr/bin/env python3
"""Tests for context-pack.py (run: python3 scripts/dev/test_context_pack.py)."""

import contextlib
import importlib.util
import io
from pathlib import Path
import unittest

SPEC = importlib.util.spec_from_file_location(
    "context_pack", Path(__file__).with_name("context-pack.py")
)
pack = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(pack)

RUST = """use std::io;
pub struct Clock {
impl Clock {
    pub(super) fn now(&self) -> u64 {
    fn private(&self) {}
pub(crate) unsafe fn raw() {}
"""


class PackTest(unittest.TestCase):
    def test_outline_keeps_public_items_and_impl_heads(self):
        rows = pack.outline(RUST, ".rs")
        self.assertEqual(
            rows,
            [
                "2: pub struct Clock",
                "3: impl Clock",
                "4: pub(super) fn now(&self) -> u64",
                "6: pub(crate) unsafe fn raw() {}",
            ],
        )
        self.assertEqual(
            pack.outline("def a():\n    def b():\nclass C:\n", ".py"),
            ["1: def a():", "3: class C:"],
        )

    def test_crate_of_finds_nearest_manifest(self):
        self.assertEqual(pack.crate_of("packages/wm/wm/src/testing/clock.rs"), "wm")
        self.assertIsNone(pack.crate_of("scripts/dev/read.py"))

    def test_bounded_truncates_with_notice(self):
        out = pack.bounded(["x" * 40] * 10, 100)
        self.assertEqual(len(out), 3)
        self.assertIn("8 more lines", out[-1])

    def test_main_on_repo_paths(self):
        buffer = io.StringIO()

        with contextlib.redirect_stdout(buffer):
            code = pack.main(["scripts/dev/token_model.py", "--symbol", "classify_command"])

        text = buffer.getvalue()
        self.assertEqual(code, 0)
        self.assertIn("def classify_command(command):", text)
        self.assertIn("journey selection", text)
        self.assertIn("classify_command:", text)
        self.assertLessEqual(len(text), 6144 + 100)

    def test_task_appends_ranked_pack_within_limit(self):
        buffer = io.StringIO()

        with contextlib.redirect_stdout(buffer):
            code = pack.main(["--task", "classify command token model", "--limit", "3000"])

        text = buffer.getvalue()
        self.assertEqual(code, 0)
        self.assertIn("## Ranked context (ctx pack)", text)
        self.assertIn("scripts/dev/token_model.py", text)
        self.assertLessEqual(len(text), 3000 + 100)

    def test_missing_path_is_an_error(self):
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(pack.main(["no/such/dir"]), 2)


if __name__ == "__main__":
    unittest.main()
