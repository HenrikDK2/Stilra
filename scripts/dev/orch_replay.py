"""Replay a content-free lead call ledger: lead turns and tokens before/after the orchestrator.

Input: the TSV of `origin/worker/p2-ledger` (`.agents/p2-data/lead-calls.tsv`): one row per
user message, model call (token counts) and tool use (tool name, first 44 bytes of a command).
A turn starts at a user row. Each turn is classed by the tools its calls used:

- `book`: only bookkeeping (notifications, watchdog re-arm, watch/git polling, journal, merge
  queue status, session lookups): the orchestrator does all of it without a model turn.
- `act`: bookkeeping plus a model-only action (send_message relay/reply, archive_session):
  kept, but coalesced into one digest turn per ACT_WINDOW per session, at DIGEST_CALLS calls.
- `work`: anything else (edits, reviews, dispatch briefs, owner dialogue): kept unchanged.

Plus one heartbeat turn (DIGEST_CALLS calls) per HEARTBEAT of session wall time. Conservative:
work turns keep their bookkeeping calls and their context size (the smaller context from
dropped notification payloads is not credited).
"""

import csv
from datetime import datetime
import re

ACT_WINDOW = 30 * 60
DIGEST_CALLS = 2
HEARTBEAT = 6 * 3600
TOKENS = ("input", "cache_read", "cache_write", "output")
REMOTE = "mcp__claude-code-remote__"
BOOK_TOOLS = {"ReadNotifications", "ToolSearch"} | {
    REMOTE + n for n in ("send_later", "get_session", "list_events", "list_sessions")
}
ACT_TOOLS = {REMOTE + "send_message", REMOTE + "archive_session"}
BOOK_BASH = re.compile(
    r"^(scripts/dev/(lead-event|watch\.py|merge)|git (fetch|rev-parse|status|ls-remote"
    r"|for-each-ref|cherry)\b|date\b|for b\b|tail\b|pgrep\b|printf\b|echo \$BASHPID"
    r"|cat \S*lead-handoff|cat /tmp/claude-0/-home|bash \S*land)"
)


def seconds(stamp):
    """Epoch seconds of an ISO-8601 UTC stamp."""
    return datetime.fromisoformat(stamp.replace("Z", "+00:00")).timestamp()


def tool_class(name):
    if name.startswith("Bash:"):
        command = re.sub(r"^cd /home/user/Stilra\s*(&&|;)\s*", "", name[5:].strip())

        return "book" if BOOK_BASH.match(command) else "work"

    if name in ACT_TOOLS:
        return "act"

    return "book" if name in BOOK_TOOLS else "work"


def load(path):
    """Turns: dicts with session, t (seconds), calls, tokens, cache_read, classes."""
    with open(path, encoding="utf-8", newline="") as f:
        rows = list(csv.DictReader(f, delimiter="\t"))

    turns, current = [], None

    for row in sorted(rows, key=lambda r: (r["session"], r["ts"])):
        if row["kind"] == "user" or current is None or current["session"] != row["session"]:
            current = {"session": row["session"], "t": seconds(row["ts"]), "calls": 0}
            current.update(tokens=0, cache_read=0, classes=set())
            turns.append(current)

        spent = sum(int(row[k] or 0) for k in TOKENS) if row["kind"] == "call" else 0

        if spent:
            current["calls"] += 1
            current["tokens"] += spent
            current["cache_read"] += int(row["cache_read"] or 0)
            current.setdefault("per_call", []).append([spent, set()])
        elif row["kind"] == "tool_use":
            current["classes"].add(tool_class(row["name"]))

            if current.get("per_call"):
                current["per_call"][-1][1].add(tool_class(row["name"]))

    return [t for t in turns if t["calls"]]


def kind(turn):
    classes = turn["classes"]

    if "work" in classes or not classes:
        return "work"

    return "act" if "act" in classes else "book"


def after(turns):
    """The turns the lead model still takes with the orchestrator."""
    kept, windows, spans = [], {}, {}

    for turn in turns:
        first, last = spans.get(turn["session"], (turn["t"], turn["t"]))
        spans[turn["session"]] = (min(first, turn["t"]), max(last, turn["t"]))
        k = kind(turn)

        if k == "work":
            # Inside a work turn, a call that only polled, journaled or re-armed is dropped too.
            spent = [(n, c) for n, c in turn.get("per_call", []) if c != {"book"}]
            kept.append({"calls": len(spent), "tokens": sum(n for n, _ in spent)})
        elif k == "act":
            key = (turn["session"], int(turn["t"] // ACT_WINDOW))
            per_call = turn["tokens"] / turn["calls"]
            windows.setdefault(key, []).append(per_call)

    for per_call in windows.values():
        mean = sum(per_call) / len(per_call)
        kept.append({"calls": DIGEST_CALLS, "tokens": mean * DIGEST_CALLS, "kind": "digest"})

    mean_call = sum(t["tokens"] for t in turns) / max(1, sum(t["calls"] for t in turns))

    for first, last in spans.values():
        beats = int((last - first) // HEARTBEAT)
        kept += [{"calls": DIGEST_CALLS, "tokens": mean_call * DIGEST_CALLS}] * beats

    return kept


def totals(turns):
    return len(turns), sum(t["calls"] for t in turns), int(sum(t["tokens"] for t in turns))


def report(turns):
    stamps = [t["t"] for t in turns]
    days = max(1e-9, (max(stamps) - min(stamps)) / 86400)
    kinds = {k: [t for t in turns if kind(t) == k] for k in ("work", "act", "book")}
    before, now = totals(turns), totals(after(turns))
    lines = [
        f"ledger: {days:.2f} days, turns by class "
        + ", ".join(
            f"{k} {len(v)} ({totals(v)[1]} calls, {totals(v)[2] / 1e6:.0f}M tok)"
            for k, v in kinds.items()
        )
    ]

    for label, (n, calls, tokens) in (("before", before), ("after", now)):
        lines.append(
            f"{label}: {n} turns, {calls} calls, {tokens / 1e6:.0f}M tokens; per day "
            f"{n / days:.0f} turns, {calls / days:.0f} calls, {tokens / days / 1e6:.0f}M tokens"
        )

    saved = [1 - a / b for a, b in zip(now, before)]
    lines.append(
        "avoided: "
        + ", ".join(
            f"{name} {share:.0%}" for name, share in zip(("turns", "calls", "tokens"), saved)
        )
    )

    return "\n".join(lines)
