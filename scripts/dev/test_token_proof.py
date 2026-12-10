#!/usr/bin/env python3
"""Tests for token_model.py and token-proof.py (run: python3 scripts/dev/test_token_proof.py)."""

import contextlib
import importlib.util
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import token_model  # noqa: E402

SPEC = importlib.util.spec_from_file_location(
    "token_proof", Path(__file__).with_name("token-proof.py")
)
proof = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(proof)

STATS = """p2 stats PHB

    calls 284, span 84 min
    context mean 118K max 223K first 23K
    cache_read 33.20M cache_write 0.34M output 117K (thinking 40K)
    tool calls / result bytes:
      Bash: 271 calls, 384185 B results, 55039 B input
      ReadNotifications: 4 calls, 14113 B results, 8 B input
    refusal x3 (636 B): 'PreToolUse:Bash hook error: [command hook 3]: Blocked: hered'
    refusal x1 (354 B): 'PreToolUse:Bash hook error: [command hook 4]: Blocked: cat o'
    cache-read share by class (resident bytes scaled to measured context):
      tool results: 19.49M (58%)
      fixed prefix: 6.63M (20%)
"""
SHORT = """p2 stats TC
calls 135, span 146 min
context mean 145K max 209K first 23K
cache_read 19.33M cache_write 0.21M output 83K (thinking 31K)
refusals: output>8KiB x2 (865 B), cat x1,
  sleep x1, commit message
  x1
cache-read share: tool results 52%, fixed prefix 16%
"""


def call(uid, context, tool=None, model="claude-sonnet-5-5"):
    content = (
        [{"type": "tool_use", "id": f"t{uid}", **tool}]
        if tool
        else [{"type": "text", "text": "ok"}]
    )
    usage = {"cache_read_input_tokens": context, "output_tokens": 10}
    message = {"id": f"m{uid}", "model": model, "usage": usage, "content": content}

    return {"type": "assistant", "timestamp": "2026-12-10T00:00:00Z", "message": message}


def result(uid, text):
    block = {"type": "tool_result", "tool_use_id": f"t{uid}", "content": text}

    return {"type": "user", "message": {"content": [block]}}


class ModelTest(unittest.TestCase):
    def test_prices_reproduce_phase1_costs(self):
        usage = {
            "input_tokens": 2870,
            "output_tokens": 120794,
            "cache_read_input_tokens": 32982979,
            "cache_creation_input_tokens": 341005,
        }
        self.assertAlmostEqual(token_model.price("claude-opus-5-5", usage), 11.7536, delta=0.05)
        usage = {"output_tokens": 96741, "cache_read_input_tokens": 20274196}
        usage["cache_creation_input_tokens"] = 263577
        self.assertAlmostEqual(token_model.price("sonnet", usage), 4.0556, delta=0.03)

    def test_command_classes(self):
        self.assertEqual(token_model.classify_command("cat docs/workflow/worker.md"), "docs")
        self.assertEqual(
            token_model.classify_command("python3 scripts/dev/read.py a.rs:1-9"), "file reads"
        )
        self.assertEqual(
            token_model.classify_command("scripts/dev/dev cargo build 2>&1 | tail"),
            "command output",
        )
        self.assertEqual(token_model.classify_command("git push -u origin HEAD"), "command output")

    def test_jsonl_terms_activity_and_compaction(self):
        rows = [
            call(1, 20_000, {"name": "Bash", "input": {"command": "cat docs/workflow/worker.md"}}),
            result(1, "d" * 4000),
            call(2, 30_000, {"name": "Bash", "input": {"command": "cargo test"}}),
            result(2, "PreToolUse:Bash hook error: [command hook 4]: Blocked: output"),
            call(3, 150_000, {"name": "Read", "input": {"file_path": "/x/src/a.rs"}}),
            result(3, "r" * 4000),
            {"type": "system", "subtype": "compact_boundary"},
            call(4, 40_000),
        ]

        with tempfile.NamedTemporaryFile("w", suffix=".jsonl", delete=False) as handle:
            handle.write("\n".join(json.dumps(r) for r in rows))

        sample = token_model.parse_jsonl(handle.name)
        Path(handle.name).unlink()
        self.assertEqual((sample.calls, sample.first, sample.peak), (4, 20_000, 150_000))
        self.assertEqual((sample.refusals, sample.compactions), (1, 1))
        self.assertEqual(sample.resident["prefix"], 80_000)
        self.assertEqual(sample.resident["compaction floor"], 20_000)
        self.assertGreater(sample.resident["docs"], 0)
        self.assertEqual(sample.activity["bash:docs"], 20_000)
        self.assertEqual(sample.activity["Read"], 150_000)
        self.assertEqual(sample.activity["text"], 40_000)
        self.assertEqual(token_model.tier(sample.model), "sonnet")


class ProofTest(unittest.TestCase):
    def test_stats_text_full(self):
        [sample] = proof.text_samples(STATS, "x")
        self.assertEqual((sample.name, sample.model, sample.calls), ("PHB", "opus", 284))
        self.assertEqual((sample.first, sample.mean, sample.refusals), (23_000, 118_000, 4))
        self.assertAlmostEqual(sample.cost(), 11.7, delta=0.1)
        self.assertAlmostEqual(sample.resident["prefix"], 6.63e6)
        self.assertGreater(sample.resident["bash output"], 10 * sample.resident["messages"])

    def test_stats_text_short_forms(self):
        [sample] = proof.text_samples(SHORT, "x")
        self.assertEqual((sample.calls, sample.refusals), (135, 5))
        self.assertAlmostEqual(sample.resident["prefix"], 19.33e6 * 0.16)

    def test_several_reports_split(self):
        samples = proof.text_samples(
            STATS.replace("p2 stats PHB", "") + SHORT.replace("p2 stats TC", ""), "lead"
        )
        self.assertEqual([s.name for s in samples], ["lead#1", "lead#2"])

    def test_compare_verdict(self):
        cheap = STATS.replace("cache_read 33.20M", "cache_read 15.00M")

        with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as handle:
            handle.write(cheap)

        out = io.StringIO()

        with contextlib.redirect_stdout(out):
            passed = proof.main(["compare", f"PHB={handle.name}", "--gate", "PHB=green"])
            failed = proof.main(["compare", f"PHB={handle.name}"])

        Path(handle.name).unlink()
        self.assertEqual((passed, failed), (0, 1))
        self.assertIn("PASS", out.getvalue())

    def test_tasks_two_per_tier(self):
        tiers = [task[0] for task in proof.TASKS.values()]
        self.assertEqual(sorted(tiers), ["haiku"] * 2 + ["opus"] * 2 + ["sonnet"] * 2)


if __name__ == "__main__":
    unittest.main()
