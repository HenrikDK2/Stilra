#!/usr/bin/env python3
"""Token-flow statistics of one Claude Code session transcript (jsonl).

    scripts/dev/transcript-stats.py [--top N] FILE.jsonl

Transcripts live in `~/.claude/projects/<cwd-slug>/<session>.jsonl`. Prints, from the API
`usage` fields: calls, context per call (mean, max, 50K histogram), cache read/write/output
tokens, thinking vs text vs tool-input output, calls and result bytes per tool, the largest
tool results, hook refusals, reminder/attachment bytes, and gaps between calls (cache TTL
exposure). Bytes/3.7 approximates tokens where `usage` is absent.
"""

import argparse
import collections
from datetime import datetime
import json
import statistics
import sys


def stamp(text):
    return datetime.fromisoformat(text.replace("Z", "+00:00")).timestamp()


def size(value):
    return len(value) if isinstance(value, str) else len(json.dumps(value))


def blocks(message):
    content = message.get("content", [])

    return content if isinstance(content, list) else [{"type": "text", "text": content}]


def summarise(rows, top):
    calls, uses, results = [], {}, []
    usage_sum = collections.Counter()
    out = collections.Counter()
    tools = collections.Counter()
    tool_bytes = collections.Counter()
    refusals = collections.Counter()
    refusal_bytes = collections.Counter()
    reminders = collections.Counter()
    reminder_bytes = collections.Counter()
    seen = set()
    resident = collections.Counter()
    snapshots = []

    for row in rows:
        kind = row.get("type")
        message = row.get("message") if isinstance(row.get("message"), dict) else {}

        if kind == "attachment":
            attached = row.get("attachment", {}).get("type", "?")
            reminders[attached] += 1
            reminder_bytes[attached] += size(row.get("rendered", ""))
            resident["reminders"] += size(row.get("rendered", ""))

        if kind == "assistant":
            usage = message.get("usage") or {}
            key = message.get("id") or row.get("uuid")

            # One API call is logged as several rows (one per content block) with one id.
            if key not in seen:
                seen.add(key)
                names = ("input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens")
                context = sum(usage.get(name, 0) for name in names)
                calls.append((stamp(row["timestamp"]), context, usage.get("output_tokens", 0)))
                snapshots.append((context, dict(resident)))

                for name in ("cache_read_input_tokens", "cache_creation_input_tokens"):
                    usage_sum[name] += usage.get(name, 0)

                usage_sum["output_tokens"] += usage.get("output_tokens", 0)
                usage_sum["thinking_tokens"] += (usage.get("output_tokens_details") or {}).get(
                    "thinking_tokens", 0
                )

            for block in blocks(message):
                resident["assistant output"] += size(block.get("text", block.get("input", "")))

                if block.get("type") == "thinking":
                    out["thinking_chars"] += size(block.get("thinking", ""))
                elif block.get("type") == "text":
                    out["text_chars"] += size(block.get("text", ""))
                elif block.get("type") == "tool_use":
                    name = block.get("name", "?")
                    tools[name] += 1
                    out[f"input_chars:{name}"] += size(block.get("input", {}))
                    uses[block.get("id")] = (name, json.dumps(block.get("input", {}))[:100])

        if kind == "user":
            for block in blocks(message):
                if block.get("type") != "tool_result":
                    continue

                text = block.get("content", "")
                text = text if isinstance(text, str) else json.dumps(text)
                name, command = uses.get(block.get("tool_use_id"), ("?", ""))
                tool_bytes[name] += len(text)
                resident["tool results"] += len(text)
                results.append((len(text), name, command))

                for prefix in ("Blocked:", "Stop hook", "PreToolUse", "PostToolUse"):
                    if prefix in text[:200]:
                        refusals[text[:60]] += 1
                        refusal_bytes[text[:60]] += len(text)
                        break

    return {
        "calls": calls,
        "usage": usage_sum,
        "out": out,
        "tools": tools,
        "tool_bytes": tool_bytes,
        "results": sorted(results, reverse=True)[:top],
        "refusals": refusals,
        "refusal_bytes": refusal_bytes,
        "reminders": reminders,
        "reminder_bytes": reminder_bytes,
        "snapshots": snapshots,
    }


def report(stats):
    calls = stats["calls"]

    if not calls:
        print("no assistant calls")

        return

    contexts = [context for _, context, _ in calls]
    gaps = [b[0] - a[0] for a, b in zip(calls, calls[1:])]
    usage, out = stats["usage"], stats["out"]
    print(f"calls {len(calls)}, span {(calls[-1][0] - calls[0][0]) / 60:.0f} min")
    print(
        f"context mean {statistics.mean(contexts) / 1e3:.0f}K max {max(contexts) / 1e3:.0f}K "
        f"first {contexts[0] / 1e3:.0f}K"
    )
    buckets = collections.Counter(int(c // 50_000) * 50 for c in contexts)
    print("context histogram (K): " + ", ".join(f"{k}+:{v}" for k, v in sorted(buckets.items())))
    print(
        f"cache_read {usage['cache_read_input_tokens'] / 1e6:.2f}M "
        f"cache_write {usage['cache_creation_input_tokens'] / 1e6:.2f}M "
        f"output {usage['output_tokens'] / 1e3:.0f}K "
        f"(thinking {usage['thinking_tokens'] / 1e3:.0f}K)"
    )
    print(
        f"output chars: thinking {out['thinking_chars']}, text {out['text_chars']}, "
        f"tool inputs {sum(v for k, v in out.items() if k.startswith('input_chars'))}"
    )

    if gaps:
        print(
            f"gap s: median {statistics.median(gaps):.0f}, max {max(gaps):.0f}, "
            f">300s {sum(g > 300 for g in gaps)}, >3600s {sum(g > 3600 for g in gaps)}"
        )

    print("tool calls / result bytes:")

    for name, count in stats["tools"].most_common():
        print(
            f"  {name}: {count} calls, {stats['tool_bytes'][name]} B results, "
            f"{out[f'input_chars:{name}']} B input"
        )

    print("largest results:")

    for length, name, command in stats["results"]:
        print(f"  {length} B {name} {command}")

    for text, count in stats["refusals"].most_common(8):
        print(f"refusal x{count} ({stats['refusal_bytes'][text]} B): {text!r}")

    print("cache-read share by class (resident bytes scaled to measured context):")
    totals = collections.Counter()
    fixed = stats["snapshots"][0][0]

    for context, resident in stats["snapshots"]:
        scale = max(context - fixed, 0) / (sum(resident.values()) or 1)
        totals["fixed prefix"] += fixed

        for name, count in resident.items():
            totals[name] += count * scale

    whole = sum(totals.values()) or 1

    for name, tokens in totals.most_common():
        print(f"  {name}: {tokens / 1e6:.2f}M ({tokens / whole:.0%})")

    print(
        "attachments/reminders (count, bytes): "
        + ", ".join(
            f"{k} {v}/{stats['reminder_bytes'][k]}" for k, v in stats["reminders"].most_common(8)
        )
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("file")
    parser.add_argument("--top", type=int, default=10)
    args = parser.parse_args()

    with open(args.file, encoding="utf-8") as handle:
        rows = [json.loads(line) for line in handle if line.strip()]

    report(summarise(rows, args.top))


if __name__ == "__main__":
    sys.exit(main())
