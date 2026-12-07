#!/usr/bin/env python3
"""Summarize a Paseo assignment timeline locally; read individual entries on demand."""

import json
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

from agent_cleanup_state import RECORD, git, paseo, related, worktrees

ENTRY_LIMIT = 6000


def compact(value, limit=200):
    return " ".join(str(value).split())[:limit]


def sample(numbers):
    selected = numbers if len(numbers) <= 6 else [*numbers[:3], "…", *numbers[-3:]]
    return ", ".join(map(str, selected))


GAPS = re.compile(
    r"\b(not (?:covered|tested|verified|run|measured)|no (?:journey|test)\b|"
    r"missing|unverified|unmeasured|unreachable|couldn.t|didn.t|hasn.t|"
    r"still pending|timed out|remains? open)\b",
    re.I,
)


def review_leads(items):
    """Keep distinct reported limitations with their most recent transcript reference."""
    leads = {}

    for index, event in enumerate(items, 1):
        if event["type"] != "assistant_message":
            continue

        for line in event.get("text", "").splitlines():
            match = GAPS.search(line)

            if match:
                # Preserve the match even when it comes late in a long paragraph.
                start = max(0, match.start() - 35)
                excerpt = compact(line[start:], 190)
                leads.pop(excerpt, None)
                leads[excerpt] = index

    return list(leads.items())


def show_leads(items, limit=None):
    leads = review_leads(items)

    if limit and len(leads) > limit:
        print(f"{len(leads)} historical leads; showing earliest and latest. Use 'leads' for all.")
        leads = [leads[0], *leads[-(limit - 1) :]]

    for line, index in leads:
        print(f"Review lead [{index}] {line}")


def failure_cause(error):
    """Group failures so repeated guard blocks point at an instruction gap."""
    text = error.get("content", "") if isinstance(error, dict) else str(error or "")
    hook = re.search(r"hooks/([\w-]+)\.py.*?Blocked: ([^.]+)", text, re.S)

    if hook:
        return f"{hook[1]}: {hook[2]}"

    return compact(re.sub(r"</?tool_use_error>", "", text))[:60] or "command exit"


def summarize(items):
    tools = Counter()
    gates, failures, handoffs = [], [], []
    causes = Counter()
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
            causes[failure_cause(event.get("error"))] += 1

        if re.search(r"\bjust\s+handoff-(ready|review)\b", command):
            handoffs.append(index)

    print(f"{len(items)} entries; {tools.total()} tool calls; top tools: {tools.most_common(4)}")

    for label, numbers in (
        ("commands mentioning verification", gates),
        ("reported tool failures", failures),
        ("handoff commands", handoffs),
    ):
        print(f"{label}: {len(numbers)}" + (f" (entries {sample(numbers)})" if numbers else ""))

    if causes:
        print(f"failure causes: {causes.most_common(4)}")

    if messages:
        index, message = messages[-1]
        print(f"Final message [{index}] {compact(message)}")

    show_leads(items, limit=4)


def assignment(branch):
    """The handoff record, or the branch's live worktree when no handoff registered."""
    if git("for-each-ref", "--format=%(objectname)", RECORD + branch):
        return json.loads(git("cat-file", "blob", RECORD + branch))

    target = "refs/heads/" + branch
    paths = [path for path, entry in worktrees().items() if entry.get("branch") == target]

    if not paths:
        raise ValueError(f"no handoff record or worktree for {branch}")

    return {"path": str(paths[0]), "workspace": None, "sha": git("rev-parse", target)}


def main(branch, agent_id=None, entry=None):
    record = assignment(branch)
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

        if entry == "leads":
            show_leads(items)
            continue

        index = int(entry)

        if not 1 <= index <= len(items):
            raise ValueError(f"entry must be between 1 and {len(items)}")

        event = items[index - 1]
        detail = event.get("detail") or {}
        print(f"[{index}] {event['type']} {event.get('name', '')} {event.get('status', '')}")

        if event["type"] != "reasoning":
            # One requested entry prints in full (bounded) so its findings need no raw-log reread.
            body = event.get("text") or detail.get("command") or detail.get("label") or ""
            print(str(body)[:ENTRY_LIMIT])

            if event.get("error"):
                print(compact(event["error"], 400))


if __name__ == "__main__":
    try:
        main(*sys.argv[1:])
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        sys.exit(f"Session digest: {error}")
