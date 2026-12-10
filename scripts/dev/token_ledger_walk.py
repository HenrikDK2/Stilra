"""Call structure of a ledger: calls with the events they first see, turns, cache breaks, prices.

A call's context (input + cache read + cache write) is everything resident: the fixed prefix (or
the compaction summary) plus every event since. Events between two calls are what the second
call sees first; it writes them to the cache unless the cache broke.
"""

from dataclasses import dataclass, field
import re
import statistics

# USD per million tokens: input, output, cache read. Cache writes cost input x 2 (1 h TTL) or
# x 1.25 (5 min TTL); OpenAI has no write charge and bills cached input at the read price.
# Opus/Sonnet reproduce get_session cost_usd of Phase 1 within 2 % (token_model.py); Fable is
# assumed equal to Opus and Haiku/GPT are list prices, all three unverified.
PRICES = {
    "opus": (4.0, 20.0, 0.20),
    "fable": (4.0, 20.0, 0.20),
    "sonnet": (2.0, 10.0, 0.10),
    "haiku": (1.0, 5.0, 0.10),
    "gpt": (1.25, 10.0, 0.125),
}
WRITE_1H, WRITE_5M = 2.0, 1.25
BYTES_PER_TOKEN = 3.7
BREAK_SHARE = 0.5
COMPACT_DROP = 0.6
MCP = "mcp__claude-code-remote__"


def family(model):
    for name in PRICES:
        if name in (model or ""):
            return name

    return "gpt" if re.search(r"gpt|codex|o\d", model or "") else "sonnet"


def short(name):
    return (name or "?").removeprefix(MCP)


def label(row):
    """Resident source of an event (what it is, not what it says)."""
    if row.kind == "tool_result":
        if row.cls == "refusal":
            return "refusal:" + short(row.name)

        detail = f":{row.cls}" if row.cls and row.name in ("Bash", "shell", "exec_command") else ""

        return f"result:{short(row.name)}{detail}"

    if row.kind == "tool_use":
        return "input:" + short(row.name)

    if row.kind == "call":
        return "own text"

    if row.kind in ("reminder", "hook"):
        return f"{row.kind}:{row.name or row.cls or '?'}"

    return {"user": "user message", "notification": "notification"}.get(row.kind, row.kind)


@dataclass
class Call:
    row: object
    events: list = field(default_factory=list)
    index: int = 0
    gap: float = 0.0
    latency: float = 0.0
    compacted: bool = False
    cause: str = ""
    trigger: str = ""
    turn: int = 0

    @property
    def context(self):
        return self.row.context


def usd(row, read=None, write=None, output=None):
    """Cost of one call; keyword overrides let the replay price changed usage."""
    inp, out, rd = PRICES[family(row.model)]
    read = row.cache_read if read is None else read
    write = row.cache_write if write is None else write
    output = row.output if output is None else output
    share_1h = row.write_1h / row.cache_write if row.cache_write else 1.0
    write_price = inp * (WRITE_1H * share_1h + WRITE_5M * (1 - share_1h))

    if family(row.model) == "gpt":
        write_price = inp

    return (row.input * inp + output * out + read * rd + write * write_price) / 1e6


def ttl(row):
    return 3600 if row.write_1h or family(row.model) == "gpt" else 300


def walk(rows):
    """Session id -> list of Call; events before the first call belong to it."""
    sessions = {}

    for row in rows:
        sessions.setdefault(row.session, []).append(row)

    return {session: _calls(items) for session, items in sessions.items()}


def _calls(rows):
    calls, pending, last_ts, turn = [], [], None, 0

    for row in rows:
        if row.kind != "call":
            pending.append(row)
            last_ts = row.ts
            continue

        call = Call(row, pending, len(calls))
        prev = calls[-1] if calls else None
        call.latency = max(row.ts - last_ts, 0) if last_ts else 0
        call.compacted = any(e.kind == "compact" for e in pending)

        if prev:
            call.gap = row.ts - prev.row.ts
            dropped = prev.context > 100_000 and call.context < COMPACT_DROP * prev.context
            call.compacted |= dropped

        call.cause = _cause(call, prev)
        starts = [e for e in pending if e.kind in ("user", "notification", "hook")]

        if not prev or starts or call.compacted:
            turn += 1
            call.trigger = _trigger(starts, row)
        else:
            call.trigger = prev.trigger

        call.turn = turn
        calls.append(call)
        pending = [row] if row.bytes else []
        last_ts = row.ts

    return calls


def _cause(call, prev):
    row = call.row
    uncached = row.context - row.cache_read

    if not prev:
        return "session start"

    if row.context < 10_000 or uncached < BREAK_SHARE * row.context:
        return ""

    if call.compacted:
        return "compaction"

    if call.gap > ttl(row):
        return "ttl expiry"

    if family(prev.row.model) != family(row.model) or prev.row.model != row.model:
        return "model switch"

    return "prefix change"


def _trigger(starts, row):
    if any(e.kind == "notification" for e in starts) or row.name == "ReadNotifications":
        return "notification"

    if any(e.kind == "user" and e.bytes for e in starts):
        return "user message"

    if starts:
        return "hook:" + (starts[0].name or starts[0].cls or "?")

    return "continuation"


def isolated_steps(calls):
    """(source, bytes, measured new tokens, ts) of steps whose only new content is one result.

    New tokens at call j = cache write + input of j minus the output of call j-1 (its text,
    thinking and tool input, written at j as well).
    """
    steps = []

    for prev, call in zip(calls, calls[1:]):
        results = [e for e in call.events if e.kind == "tool_result"]
        others = [e for e in call.events if e.kind not in ("tool_result", "tool_use", "call")]

        if call.cause or call.compacted or others or len(results) != 1 or results[0].bytes < 1000:
            continue

        measured = call.row.cache_write + call.row.input - prev.row.output

        if measured > 0:
            steps.append((label(results[0]), results[0].bytes, measured, call.row.ts))

    return steps


def fit_ratios(steps):
    """Bytes/token per source (>= 5 steps), '*' for other results; prose sources keep 3.7."""
    by_source = {}

    for source, size, measured, _ in steps:
        by_source.setdefault(source, []).append(size / measured)

    ratios = {s: statistics.median(v) for s, v in by_source.items() if len(v) >= 5}
    every = [size / measured for _, size, measured, _ in steps]
    ratios["*"] = statistics.median(every) if len(every) >= 5 else BYTES_PER_TOKEN

    return ratios


def tokens_of(event, ratios, size=None):
    """Tokens of an event (or of `size` bytes of it) under fitted ratios."""
    size = event.bytes if size is None else size
    source = label(event)
    default = ratios.get("*", BYTES_PER_TOKEN) if source.startswith("result:") else BYTES_PER_TOKEN

    return size / ratios.get(source, default)
