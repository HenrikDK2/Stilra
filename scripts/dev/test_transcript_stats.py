"""Test transcript-stats.py multi-file table mode on synthetic transcripts."""

import contextlib
import importlib.util
import io
import json
import pathlib
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    "transcript_stats", pathlib.Path(__file__).with_name("transcript-stats.py")
)
STATS = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(STATS)


def session(model, reads, refusal=False):
    """Two calls: a Bash call whose result is large (or a hook refusal), then a final call."""
    usage = {"input_tokens": 10, "output_tokens": 100, "cache_read_input_tokens": reads}
    usage["cache_creation_input_tokens"] = 1000
    result = "Blocked: heredoc writes a file" if refusal else "x" * 3700
    base = {"type": "assistant", "timestamp": "2026-12-10T00:00:00Z"}
    use = {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "ls"}}
    block = {"type": "tool_result", "tool_use_id": "t1", "content": result}
    answer = {"type": "user", "message": {"content": [block]}}

    return [
        {**base, "message": {"id": "a", "model": model, "usage": usage, "content": [use]}},
        answer,
        {**base, "message": {"id": "b", "model": model, "usage": usage, "content": []}},
    ]


def write(folder, name, lines):
    text = "\n".join(json.dumps(row) for row in lines)
    pathlib.Path(folder, f"{name}.jsonl").write_text(text)


class TableTest(unittest.TestCase):
    def run_cli(self, *args):
        out = io.StringIO()

        with contextlib.redirect_stdout(out):
            STATS.main(list(args))

        return out.getvalue()

    def test_directory_prints_row_per_session_and_tier_summary(self):
        with tempfile.TemporaryDirectory() as folder:
            write(folder, "s1", session("claude-sonnet-5-5", 100_000))
            write(folder, "s2", session("claude-opus-5-5", 100_000, True))

            text = self.run_cli(folder)

        rows = {line.split()[0]: line for line in text.splitlines() if line.startswith("s")}
        self.assertIn("sonnet", rows["s1"])
        self.assertIn("Bash:1K", rows["s1"])
        self.assertEqual(rows["s1"].split()[3], "2")
        self.assertIn("n/a", rows["s2"])
        self.assertEqual(rows["s2"].split()[5], "1")
        self.assertIn("  opus: n=1 cost n/a", text)
        self.assertIn("  sonnet: n=1 cost 0.03", text)

    def test_price_option_costs_other_tiers(self):
        with tempfile.TemporaryDirectory() as folder:
            lines = session("claude-opus-5-5", 1_000_000)

            write(folder, "a", lines)
            write(folder, "b", lines)

            text = self.run_cli("--price", "opus=0,0,1,0", folder)

        self.assertIn("  opus: n=2 cost 4.00 median 2.00", text)


if __name__ == "__main__":
    unittest.main()
