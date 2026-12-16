"""Cases for the token-saving hook."""

import importlib.util
import os
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location(
    "token_guard", Path(__file__).with_name("token-guard.py")
)
tg = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tg)


class TokenGuardTests(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp()
        self.state = {}
        self.big = os.path.join(self.dir, "big.rs")
        with open(self.big, "w") as f:
            f.write("fn some_function_name() {}\n" * 600)
        self.small = os.path.join(self.dir, "small.rs")
        with open(self.small, "w") as f:
            f.write("fn x() {}\n")

    def read(self, path, **extra):
        return {
            "tool_name": "Read",
            "cwd": self.dir,
            "tool_input": {"file_path": path, **extra},
        }

    def test_big_read_refused_once(self):
        self.assertIn(
            "just ctx outline", tg.check_read(self.read(self.big), self.state)
        )
        self.assertIsNone(tg.check_read(self.read(self.big), self.state))
        self.assertIsNone(tg.check_read(self.read(self.big), self.state))

    def test_ranged_and_small_pass(self):
        self.assertIsNone(
            tg.check_read(self.read(self.big, offset=1, limit=50), self.state)
        )
        self.assertIsNone(tg.check_read(self.read(self.small), self.state))

    def test_markdown_hint_uses_section(self):
        md = os.path.join(self.dir, "a.md")
        with open(md, "w") as f:
            f.write("text\n" * 3000)
        self.assertIn("just section", tg.check_read(self.read(md), self.state))

    def test_reread_dedupe_and_invalidation(self):
        req = self.read(self.small)
        self.assertIsNone(tg.check_read(req, self.state))
        tg.record_read({**req, "hook_event_name": "PostToolUse"}, self.state)
        self.assertIn("REREAD", tg.check_read(req, self.state))
        self.assertIsNone(tg.check_read(req, self.state))
        tg.record_read({**req, "hook_event_name": "PostToolUse"}, self.state)
        tg.record_read({**req, "tool_name": "Edit"}, self.state)
        self.assertIsNone(tg.check_read(req, self.state))
        with open(self.small, "a") as f:
            f.write("// more\n")
        self.assertIsNone(tg.check_read(req, self.state))

    def test_grep(self):
        sym = {"tool_input": {"pattern": "RenderState", "output_mode": "content"}}
        self.assertIn("just ctx show RenderState", tg.check_grep(sym, self.state))
        self.assertIsNone(tg.check_grep(sym, self.state))
        for ti in (
            {"pattern": "a b", "output_mode": "content"},
            {"pattern": "RenderState", "output_mode": "content", "path": "libs"},
            {"pattern": "RenderStateX", "output_mode": "files_with_matches"},
        ):
            self.assertIsNone(tg.check_grep({"tool_input": ti}, self.state), ti)

    def test_agent(self):
        broad = {
            "tool_input": {
                "prompt": "Explore the codebase and find all uses of the renderer"
            }
        }
        self.assertIn("BROAD", tg.check_agent(broad, self.state))
        self.assertIsNone(tg.check_agent(broad, self.state))
        pathy = {"tool_input": {"prompt": "Explore packages/stilra-wm/main/src/render"}}
        self.assertIsNone(tg.check_agent(pathy, self.state))

    def test_bash(self):
        cat = {"cwd": self.dir, "tool_input": {"command": f"cat {self.big}"}}
        self.assertIn("BIG CAT", tg.check_bash(cat, self.state))
        self.assertIsNone(tg.check_bash(cat, self.state))
        for cmd in (
            "rg -n foo src",
            "git log -n 5",
            "git log --oneline | head",
            f"cat {self.small}",
        ):
            req = {"cwd": self.dir, "tool_input": {"command": cmd}}
            self.assertIsNone(tg.check_bash(req, self.state), cmd)
        log = {"tool_input": {"command": "git log"}}
        self.assertIn("git log", tg.check_bash(log, self.state))


if __name__ == "__main__":
    unittest.main()
