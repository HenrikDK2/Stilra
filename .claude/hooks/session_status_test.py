"""Cases for the session-status hooks."""

import importlib.util
import json
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("ss", Path(__file__).with_name("session-status.py"))
ss = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ss)


class Cases(unittest.TestCase):
    def test_pre(self):
        self.assertIsNotNone(ss.pre({"tool_input": {"session_id": "a"}}))
        self.assertIsNotNone(ss.pre({"tool_input": {"kinds": ["user"], "limit": 100}}))
        self.assertIsNotNone(ss.pre({"tool_input": {"kinds": ["user"]}}))
        self.assertIsNone(ss.pre({"tool_input": {"kinds": ["user"], "limit": 20}}))

    def test_slim(self):
        raw = json.dumps({"data": [
            {"type": "assistant", "message": {"content": [{"type": "text", "text": "x" * 500}]}},
            {"type": "result", "result": "done"},
            {"id": "s1", "status_bucket": "working", "error": "boom"},
        ]})
        out = "\n".join(ss.slim(raw))
        self.assertIn("status_bucket=working", out)
        self.assertIn("last result: done", out)
        self.assertIn("error: boom", out)
        self.assertIn("x" * 300, out)
        self.assertNotIn("x" * 301, out)

    def test_post_unparseable_untouched(self):
        with self.assertRaises(ValueError):
            ss.slim("not json")


if __name__ == "__main__":
    unittest.main()
