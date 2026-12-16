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

    def test_state_keyed_per_agent(self):
        base = {"session_id": "s1", "transcript_path": "/t/a.jsonl"}
        main = tg.state_path(base)
        sub1 = tg.state_path({**base, "agent_id": "a1"})
        sub2 = tg.state_path({**base, "agent_id": "a2"})
        self.assertEqual(main, tg.state_path(dict(base)))
        self.assertEqual(len({main, sub1, sub2}), 3)
        self.assertIsNone(tg.state_path({"tool_name": "Read"}))

    def test_two_agents_same_file(self):
        req = self.read(self.small)
        a, b = {}, {}
        tg.record_read({**req, "hook_event_name": "PostToolUse"}, a)
        self.assertIn("REREAD", tg.check_read(req, a))
        self.assertIsNone(tg.check_read(req, b))

    def test_new_agent_first_read_allowed(self):
        req = self.read(self.small)
        self.assertIsNone(tg.check_read(req, {}))

    def test_instructions_always_readable(self):
        docs = os.path.join(self.dir, "docs", "agents")
        os.makedirs(docs)
        paths = [os.path.join(docs, "WORKER.md")]
        for name in ("AGENTS.md", "CLAUDE.md"):
            paths.append(os.path.join(self.dir, name))
        for p in paths:
            with open(p, "w") as f:
                f.write("rule\n" * 3000)
            req = self.read(p)
            for _ in range(3):
                tg.record_read({**req, "hook_event_name": "PostToolUse"}, self.state)
                self.assertIsNone(tg.check_read(req, self.state), p)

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
