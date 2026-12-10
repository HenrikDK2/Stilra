#!/usr/bin/env python3
"""Digest hook for claude-code-remote tool results: kept fields, fail-open, size bounds.

python3 scripts/hooks/test-result-digest.py   (also registered in scripts/dev/test-lead-tools.py)

Fixtures are synthetic and copy only the recorded result shapes (no transcript data).
"""

import json
import pathlib
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from result_digest_fixtures import FIXTURES, KEPT, wrapped  # noqa: E402

HOOKS = pathlib.Path(__file__).resolve().parent


def run(tool, response, root=None):
    """Return (exit code, digest text or None, stdout) for a hook run on a temp copy."""
    root = root or pathlib.Path(tempfile.mkdtemp())
    script = root / "scripts/hooks/result-digest.py"
    script.parent.mkdir(parents=True, exist_ok=True)
    script.write_text((HOOKS / "result-digest.py").read_text())
    event = {
        "hook_event_name": "PostToolUse",
        "tool_name": f"mcp__claude-code-remote__{tool}",
        "tool_input": {},
        "tool_response": response,
    }
    done = subprocess.run(
        [sys.executable, str(script)],
        input=json.dumps(event),
        text=True,
        capture_output=True,
        cwd=root,
    )
    text = (
        json.loads(done.stdout)["hookSpecificOutput"]["updatedMCPToolOutput"][0]["text"]
        if done.stdout.strip()
        else None
    )

    return done.returncode, text, done.stdout


class DigestTest(unittest.TestCase):
    def test_each_tool_keeps_fields_and_shrinks(self):
        for tool, response in FIXTURES.items():
            with self.subTest(tool=tool):
                code, text, _ = run(tool, response)
                self.assertEqual(code, 0)
                self.assertIsNotNone(text, tool)

                for kept in KEPT[tool]:
                    self.assertIn(kept, text)

                self.assertLess(len(text), sum(len(b["text"]) for b in response) / 2)

    def test_raw_saved_and_path_last(self):
        root = pathlib.Path(tempfile.mkdtemp())
        _, text, _ = run("list_events", FIXTURES["list_events"], root)
        path = text.splitlines()[-1].removeprefix("raw: ")

        self.assertRegex(path, r"^\.target/lead/tool-results/list_events-\d{8}T\d{6}\.\d{3}\.json$")
        self.assertEqual(json.loads((root / path).read_text()), FIXTURES["list_events"])

    def test_size_bounds(self):
        _, text, _ = run("get_session", FIXTURES["get_session"])
        body = text.split("\n")[1]

        self.assertLessEqual(
            len(body.encode()), 420
        )  # 300 B target + long synthetic optional fields

        _, text, _ = run("list_events", FIXTURES["list_events"])

        for line in text.splitlines():
            if line.startswith("  result: "):
                self.assertLessEqual(len(line) - len("  result: "), 600)

        self.assertNotIn("process_metric", text)
        self.assertNotIn("begun_message_ids", text)

    def test_fail_open(self):
        cases = [
            ("get_session", [{"type": "text", "text": '{"ccr": {"id": "session_x", '}]),
            ("get_session", [{"type": "text", "text": "Error: session not found"}]),
            ("get_session", [{"type": "image", "data": "AAAA"}]),
            (
                "list_events",
                [
                    {
                        "type": "text",
                        "text": wrapped(
                            {"ccr": {"data": [{"created_at": "x", "assistant": {"t": "y" * 3000}}]}}
                        ),
                    }
                ],
            ),
            ("list_sessions", "not json at all " * 100),
            ("send_message", FIXTURES["get_session"]),
            ("get_session", [{"type": "text", "text": json.dumps({"id": "session_tiny"})}]),
        ]

        for tool, response in cases:
            with self.subTest(tool=tool, response=str(response)[:40]):
                code, text, stdout = run(tool, response)
                self.assertEqual((code, stdout), (0, ""))

    def test_break_check_detects_dropped_field(self):
        """A digest without a kept field must fail the kept-field check."""
        _, text, _ = run("get_session", FIXTURES["get_session"])
        broken = text.replace("status_detail=", "dropped=").replace(
            "XY ready at abc123, pushed", ""
        )

        self.assertTrue(any(kept not in broken for kept in KEPT["get_session"]))


if __name__ == "__main__":
    unittest.main()
