#!/usr/bin/env python3
"""Summarize a Paseo assignment timeline locally; read individual entries on demand."""

import json
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

from agent_cleanup_state import RECORD, git, paseo, related


def compact(value, limit=200):
    return " ".join(str(value).split())[:limit]


def sample(numbers):
    selected = numbers if len(numbers) <= 6 else [*numbers[:3], "…", *numbers[-3:]]
    return ", ".join(map(str, selected))


def summarize(items):
    tools = Counter()
    gates, failures, handoffs = [], [], []
    messages = []

    for index, event in enumerate(items, 1):
        name = event.get("name", "")

        if event["type"] == "assistant_message":
            message = event.get("text", "").strip()

            if message:
                messages.append((index, message))

        if event["type"] != "tool_call" or name == "task_notification":
            continue

        tools[name] += 1
        command = (event.get("detail") or {}).get("command", "")

        if re.search(r"\bjust\s+(journey|lint|check|test)\b(?!-)", command):
            gates.append(index)

        if event.get("status") == "failed" or event.get("error"):
            failures.append(index)

        if re.search(r"\bjust\s+handoff-(ready|review)\b", command):
            handoffs.append(index)

    print(f"{len(items)} entries; {tools.total()} tool calls; top tools: {tools.most_common(4)}")

    for label, numbers in (
        ("commands mentioning verification", gates),
        ("reported tool failures", failures),
        ("handoff commands", handoffs),
    ):
        print(f"{label}: {len(numbers)}" + (f" (entries {sample(numbers)})" if numbers else ""))

    if messages:
        index, message = messages[-1]
        print(f"Final message [{index}] {compact(message)}")
        flags = re.compile(
            r"\b(missing|unverified|unmeasured|unreachable|couldn.t|didn.t|hasn.t|"
            r"timed out|not tested)\b",
            re.I,
        )
        caveats = [line for line in message.splitlines() if flags.search(line)]

        for line in caveats[-3:]:
            print(f"Review lead [{index}] {compact(line, 160)}")


def main(branch, agent_id=None, entry=None):
    record = json.loads(git("cat-file", "blob", RECORD + branch))
    rows = related(paseo("ls", "--global", "--all"), Path(record["path"]), record["workspace"])

    if agent_id:
        rows = [row for row in rows if row["id"] == agent_id]

    if not rows:
        raise ValueError("no matching session in assignment inventory")

    print(f"{branch} {record['sha']}")

    for row in rows:
        print(f"{row['id']}  {compact(row.get('title') or row.get('name') or '', 80)}")
        timeline = paseo("logs", row["id"])
        items = timeline["items"]

        if timeline.get("agentId") != row["id"] or not items:
            raise ValueError("transcript unavailable")

        if entry is None:
            summarize(items)
            continue

        index = int(entry)

        if not 1 <= index <= len(items):
            raise ValueError(f"entry must be between 1 and {len(items)}")

        event = items[index - 1]
        detail = event.get("detail") or {}
        print(f"[{index}] {event['type']} {event.get('name', '')} {event.get('status', '')}")

        if event["type"] != "reasoning":
            print(
                compact(
                    event.get("text") or detail.get("command") or detail.get("label") or "", 500
                )
            )

            if event.get("error"):
                print(compact(event["error"]))


if __name__ == "__main__":
    try:
        main(*sys.argv[1:])
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        sys.exit(f"Session digest: {error}")
