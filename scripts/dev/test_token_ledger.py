#!/usr/bin/env python3
"""Tests for token_ledger*.py: both transcript formats, legacy ledger, replay, guards."""

import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import token_ledger  # noqa: E402
from token_ledger_guard import first_merge, session_guards  # noqa: E402
from token_ledger_replay import replay  # noqa: E402
from token_ledger_walk import fit_ratios, usd, walk  # noqa: E402

SECRET = "SECRET-CONTENT-must-not-leak"


def usage(read, write, out, thinking=0):
    return {
        "input_tokens": 2,
        "cache_read_input_tokens": read,
        "cache_creation_input_tokens": write,
        "output_tokens": out,
        "output_tokens_details": {"thinking_tokens": thinking},
        "cache_creation": {"ephemeral_1h_input_tokens": write, "ephemeral_5m_input_tokens": 0},
    }


def assistant(ts, mid, blocks, use):
    message = {"id": mid, "model": "claude-opus-5-5", "content": blocks, "usage": use}

    return {"type": "assistant", "timestamp": ts, "message": message}


def claude_lines():
    bash = {
        "type": "tool_use",
        "id": "t1",
        "name": "Bash",
        "input": {"command": f"cat AGENTS.md # {SECRET}"},
    }
    result = {"type": "tool_result", "tool_use_id": "t1", "content": SECRET * 100}
    refusal = {
        "type": "tool_result",
        "tool_use_id": "t2",
        "content": "PreToolUse:Bash hook error: Blocked: heredoc",
    }
    write = {"type": "tool_use", "id": "t2", "name": "Bash", "input": {"command": "cargo test"}}

    return [
        {"type": "user", "timestamp": "2026-12-10T08:00:00Z", "message": {"content": SECRET}},
        {
            "type": "attachment",
            "timestamp": "2026-12-10T08:00:00Z",
            "attachment": {"type": "instructions"},
            "rendered": [{"content": SECRET}],
        },
        assistant(
            "2026-12-10T08:00:01Z",
            "m1",
            [{"type": "thinking", "thinking": SECRET}],
            usage(0, 20000, 300, 100),
        ),
        assistant("2026-12-10T08:00:02Z", "m1", [bash], usage(0, 20000, 300, 100)),
        {"type": "user", "timestamp": "2026-12-10T08:00:03Z", "message": {"content": [result]}},
        assistant("2026-12-10T08:00:04Z", "m2", [write], usage(20002, 1200, 80)),
        {"type": "user", "timestamp": "2026-12-10T08:00:05Z", "message": {"content": [refusal]}},
        {
            "type": "user",
            "timestamp": "2026-12-10T08:30:00Z",
            "message": {
                "content": [
                    {"type": "text", "text": f"<task-notification>{SECRET}</task-notification>"}
                ]
            },
        },
        {
            "type": "attachment",
            "timestamp": "2026-12-10T08:30:00Z",
            "attachment": {"type": "hook_additional_context", "hookName": "Stop"},
            "rendered": [{"content": SECRET}],
        },
        assistant(
            "2026-12-10T08:30:01Z", "m3", [{"type": "text", "text": "done"}], usage(21202, 900, 40)
        ),
        assistant(
            "2026-12-10T10:00:00Z", "m4", [{"type": "text", "text": "late"}], usage(0, 22200, 10)
        ),
    ]


def codex_lines():
    call = {"command": ["bash", "-lc", f"sed -n 1,20p src/main.rs # {SECRET}"]}

    def tokens(total, inp, cached, out, reasoning):
        last = {
            "input_tokens": inp,
            "cached_input_tokens": cached,
            "output_tokens": out,
            "reasoning_output_tokens": reasoning,
            "total_tokens": inp + out,
        }
        info = {"total_token_usage": {"total_tokens": total}, "last_token_usage": last}

        return {"type": "event_msg", "payload": {"type": "token_count", "info": info}}

    rows = [
        {"type": "session_meta", "payload": {"id": "0199abcd-1234", "cwd": "/repo"}},
        {"type": "turn_context", "payload": {"model": "gpt-5-codex"}},
        {
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": "user",
                "content": [{"type": "input_text", "text": SECRET}],
            },
        },
        {
            "type": "response_item",
            "payload": {"type": "reasoning", "summary": [{"type": "summary_text", "text": "plan"}]},
        },
        {
            "type": "response_item",
            "payload": {
                "type": "function_call",
                "name": "shell",
                "arguments": json.dumps(call),
                "call_id": "c1",
            },
        },
        tokens(1050, 1000, 0, 50, 20),
        tokens(1050, 1000, 0, 50, 20),
        {
            "type": "response_item",
            "payload": {"type": "function_call_output", "call_id": "c1", "output": SECRET * 10},
        },
        {
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": "assistant",
                "content": [{"type": "output_text", "text": "ok"}],
            },
        },
        tokens(2400, 1300, 1000, 50, 0),
    ]

    for i, row in enumerate(rows):
        row["timestamp"] = f"2026-12-10T09:00:{i:02d}.000Z"

    return rows


class LedgerTest(unittest.TestCase):
    def write(self, name, lines):
        path = os.path.join(self.dir.name, name)

        with open(path, "w", encoding="utf-8") as handle:
            for line in lines:
                handle.write((line if isinstance(line, str) else json.dumps(line)) + "\n")

        return path

    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)

    def test_claude_one_call_per_message_and_content_free(self):
        rows = token_ledger.load(self.write("abcdef12-x.jsonl", claude_lines()))
        calls = [r for r in rows if r.kind == "call"]
        self.assertEqual(len(calls), 4)
        self.assertEqual(
            (calls[0].cache_write, calls[0].write_1h, calls[0].reasoning), (20000, 20000, 100)
        )
        self.assertEqual(calls[0].name, "Bash")
        use = next(r for r in rows if r.kind == "tool_use")
        self.assertEqual((use.cls, len(use.key)), ("docs", 10))
        kinds = [r.kind for r in rows]
        self.assertIn("notification", kinds)
        self.assertIn("hook", kinds)
        self.assertEqual([r.cls for r in rows if r.kind == "tool_result"], ["docs", "refusal"])
        text = "\n".join(r.tsv() for r in rows)
        self.assertNotIn("SECRET", text)
        self.assertNotIn("AGENTS", text)

    def test_claude_walk_triggers_and_breaks(self):
        calls = walk(token_ledger.load(self.write("abcdef12-x.jsonl", claude_lines())))["abcdef12"]
        self.assertEqual([c.cause for c in calls], ["session start", "", "", "ttl expiry"])
        self.assertEqual(calls[2].trigger, "notification")
        self.assertEqual(calls[1].turn, calls[0].turn)
        guards = session_guards(calls)
        self.assertEqual(guards["refusals"], 1)

    def test_codex_rollout(self):
        rows = token_ledger.load(
            self.write("rollout-2026-12-10T09-00-00-0199abcd.jsonl", codex_lines())
        )
        calls = [r for r in rows if r.kind == "call"]
        self.assertEqual(len(calls), 2)
        self.assertEqual((calls[0].input, calls[0].cache_read, calls[0].reasoning), (1000, 0, 20))
        self.assertEqual((calls[1].input, calls[1].cache_read), (300, 1000))
        self.assertEqual(calls[0].model, "gpt-5-codex")
        self.assertEqual(calls[0].name, "shell")
        self.assertEqual(calls[0].bytes, 4)
        self.assertEqual(calls[1].bytes, 2)
        kinds = [r.kind for r in rows]
        self.assertLess(kinds.index("call"), kinds.index("tool_use"))
        use = next(r for r in rows if r.kind == "tool_use")
        self.assertEqual(use.cls, "file reads")
        self.assertEqual(rows[0].session, "0199abcd")
        self.assertNotIn("SECRET", "\n".join(r.tsv() for r in rows))
        self.assertAlmostEqual(usd(calls[1]), (300 * 1.25 + 1000 * 0.125 + 50 * 10) / 1e6)

    def test_legacy_ledger_merges_blocks_and_dedupes_copies(self):
        header = "session\tts\tkind\tmodel\tinput\tcache_read\tcache_write\toutput\tname\tbytes"
        own = [
            "aaaa\t2026-12-09T08:00:00.000Z\tuser\t\t\t\t\t\t\t100",
            "aaaa\t2026-12-09T08:00:01.000Z\tcall\tclaude-opus-5-5\t2\t0\t50000\t200\ttext\t0",
            "aaaa\t2026-12-09T08:00:02.000Z\tcall\tclaude-opus-5-5\t0\t0\t0\t0\ttext\t40",
            "aaaa\t2026-12-09T08:00:02.000Z\ttool_use\t\t\t\t\t\tBash:cat AGENTS.md\t20",
            "aaaa\t2026-12-09T08:00:03.000Z\ttool_result\t\t\t\t\t\tBash\t9000",
            "aaaa\t2026-12-09T08:00:04.000Z\tcall\tclaude-opus-5-5\t2\t50000\t4000\t100\ttext\t10",
        ]
        copy = ["bbbbbbbb" + line[4:] for line in own]
        extra = (
            "bbbbbbbb\t2026-12-09T09:00:00.000Z\tcall\tclaude-opus-5-5\t2\t54000\t500\t10\ttext\t0"
        )
        path = self.write("lead-calls.tsv", [header] + own + copy + [extra])
        raw = [r for r in token_ledger.load_all([path], raw=True) if r.kind == "call"]
        self.assertEqual(len(raw), 5)
        self.assertEqual(raw[0].bytes, 40)
        self.assertEqual(raw[0].name, "Bash")
        rows = token_ledger.load_all([path])
        self.assertEqual(sum(r.cache_read for r in rows if r.kind == "call"), 104000)
        self.assertEqual({r.session for r in rows if r.cache_read == 50000}, {"aaaa"})
        result = next(r for r in rows if r.kind == "tool_result")
        self.assertEqual(result.cls, "docs")

    def test_ledger_round_trip(self):
        rows = token_ledger.load(self.write("abcdef12-x.jsonl", claude_lines()))
        path = self.write("ledger.tsv", ["\t".join(token_ledger.COLUMNS)] + [r.tsv() for r in rows])
        again = token_ledger.load(path)
        self.assertEqual(
            [(r.kind, r.context, r.bytes, r.cls) for r in again],
            [(r.kind, r.context, r.bytes, r.cls) for r in rows],
        )


class ReplayTest(unittest.TestCase):
    def sessions(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "abcdef12-x.jsonl")

            with open(path, "w", encoding="utf-8") as handle:
                handle.write("\n".join(json.dumps(line) for line in claude_lines()))

            return walk(token_ledger.load(path))

    def test_identity_and_levers(self):
        sessions = self.sessions()
        before, after, calls, kept = replay(sessions, [])
        self.assertAlmostEqual(before, after)
        self.assertEqual(calls, kept)
        _, shrunk, _, _ = replay(sessions, ["shrink:result:Bash=0"])
        self.assertLess(shrunk, before)
        _, unbroken, _, _ = replay(sessions, ["nobreak:ttl expiry"])
        self.assertLess(unbroken, before)
        _, cut, _, _ = replay(sessions, ["prefix:-1000"])
        self.assertLess(cut, before)
        _, _, _, kept = replay(sessions, ["drop-calls:text"])
        self.assertEqual(kept, 2)
        _, _, _, kept = replay(sessions, ["trim-turns:notification=0"])
        self.assertEqual(kept, 2)  # the notification turn holds m3 and m4
        _, rotated, _, _ = replay(sessions, ["rotate:1000000=5000"])
        self.assertAlmostEqual(rotated, before)
        _, rotated, _, _ = replay(sessions, ["rotate:21000=5000"])
        self.assertNotAlmostEqual(rotated, before)

    def test_fit_ratios_per_source(self):
        steps = [("result:A", 2000, 1000, 0)] * 5 + [("result:B", 3000, 1000, 0)] * 2
        ratios = fit_ratios(steps)
        self.assertEqual(ratios["result:A"], 2.0)
        self.assertNotIn("result:B", ratios)
        self.assertEqual(ratios["*"], 2.0)

    def test_first_merge(self):
        subjects = [
            "lead: 03:54 CPU merge FAILED (gate 913 s)",
            "lead: CPU MERGED abc",
            "lead: FK MERGED def",
            "lead: handoff 07:25 (HF failed gate, PFB3)",
            "lead: HF MERGED 123",
        ]
        merged, green = first_merge(subjects)
        self.assertEqual((merged, green), (["CPU", "FK", "HF"], 1))


if __name__ == "__main__":
    unittest.main()
