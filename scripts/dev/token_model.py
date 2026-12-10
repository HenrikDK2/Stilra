"""Token cost model of one Claude Code session, shared by `token_ledger.py`.

Cost = sum over API calls of (context read from cache x read price) + new tokens x write price +
output x output price. A session is reduced to a `Sample`: calls, first/mean context, usage
totals and two decompositions of the cache reads:

- `resident`: what the re-read context is made of (prefix, docs read, file reads, command output,
  messages, MCP results, images, reminders, own output, refusals, compaction floor). Bytes kept
  in context are scaled to the measured context of each call, as `transcript-stats.py` does.
- `activity`: what each call did (the tool family of its first tool use); a call's whole
  context read is charged to it, so a removed call saves its share here.

Input is a transcript (`~/.claude/projects/<slug>/<session>.jsonl`) or the text printed by
`transcript-stats.py` (worker "p2 stats" commit bodies), which only carries the coarse classes.
"""

import collections
from dataclasses import dataclass, field
from datetime import datetime
import json
import re

# USD per million tokens: input, output, cache read, cache write (1 h TTL). Opus and Sonnet
# reproduce get_session cost_usd of all Phase 1 sessions within 2 %; Haiku is the published
# ratio, unverified (Phase 1 Haiku costs did not fit any price vector). Fable is assumed equal to
# Opus, unverified; without the entry Fable sessions were priced as Sonnet.
PRICES = {
    "opus": (4.0, 20.0, 0.20, 8.0),
    "sonnet": (2.0, 10.0, 0.10, 4.0),
    "haiku": (1.0, 5.0, 0.10, 2.0),
    "fable": (4.0, 20.0, 0.20, 8.0),
}
BYTES_PER_TOKEN = 3.7  # prose; tool results fit 2.0-3.0 (token_ledger.py validate)

# Heads of command segments (split at ; & | ( and newlines, wrappers stripped).
READ_VERBS = re.compile(
    r"(cat|sed|head|tail|grep|rg|find|ls|wc|tree|awk|cut|less|sort|"
    r"(python3 )?scripts/dev/(read|explore|outline|section|show)(\.py)?|"
    r"just (outline|review)|git (show|log|diff|ls-tree|blame|grep))\b"
)
WRAPPERS = re.compile(r"^(\s*(cd \S+|timeout \d+|scripts/dev/dev|env( \w+=\S+)*|time|\w+=\S+)\s+)*")
DOC_PATHS = re.compile(r"(docs/|AGENTS\.md|CLAUDE\.md|\.agents/|README)")
REFUSAL = re.compile(r"(PreToolUse|PostToolUse|Stop hook)[^\n]{0,40}(error|Blocked)|^Blocked:")
TERMS = (
    "prefix",
    "docs",
    "file reads",
    "command output",
    "messages",
    "mcp",
    "subagent",
    "images",
    "reminders",
    "own output",
    "refusals",
    "compaction floor",
    "other",
)


@dataclass
class Sample:
    name: str
    model: str = "?"
    calls: int = 0
    first: int = 0
    mean: int = 0
    peak: int = 0
    usage: dict = field(default_factory=collections.Counter)
    resident: dict = field(default_factory=collections.Counter)
    activity: dict = field(default_factory=collections.Counter)
    refusals: int = 0
    compactions: int = 0
    cost_usd: float | None = None

    def cost(self):
        """Measured cost when known, else usage priced by tier."""
        if self.cost_usd is not None:
            return self.cost_usd

        return price(self.model, self.usage)


def tier(model):
    for name in PRICES:
        if name in (model or ""):
            return name

    return "sonnet"


def price(model, usage):
    inp, out, read, write = PRICES[tier(model)]
    return (
        usage.get("input_tokens", 0) * inp
        + usage.get("output_tokens", 0) * out
        + usage.get("cache_read_input_tokens", 0) * read
        + usage.get("cache_creation_input_tokens", 0) * write
    ) / 1e6


def classify_command(command):
    """Bucket a Bash command line by its segment heads: any non-read head means command output."""
    heads = [WRAPPERS.sub("", part).strip() for part in re.split(r"[;&|()\n]+", command)]
    heads = [head for head in heads if head and not head.startswith(("echo", "#", "mkdir"))]

    if re.search(r"tail --pid|\.target/logs|\.log\b", command):
        return "command output"

    if heads and all(READ_VERBS.match(head) for head in heads):
        return "docs" if DOC_PATHS.search(command) else "file reads"

    return "command output"


def classify_result(name, call_input, text):
    if REFUSAL.search(text[:300]):
        return "refusals"

    if name == "Bash":
        return classify_command(call_input.get("command", ""))

    if name in ("Read", "Grep", "Glob"):
        path = str(call_input.get("file_path") or call_input.get("path") or "")

        if path.endswith((".png", ".jpg", ".jpeg", ".webp")):
            return "images"

        return "docs" if DOC_PATHS.search(path) else "file reads"

    if name == "ReadNotifications" or name.endswith("send_message"):
        return "messages"

    if name.startswith("mcp__"):
        return "mcp"

    if name == "Agent":
        return "subagent"

    return "other"


def activity_of(name, call_input):
    if name == "Bash":
        return "bash:" + classify_command(call_input.get("command", ""))

    return name.removeprefix("mcp__claude-code-remote__")


def _size(value):
    return len(value) if isinstance(value, str) else len(json.dumps(value))


def _blocks(message):
    content = message.get("content", [])
    return content if isinstance(content, list) else [{"type": "text", "text": content}]


def _stamp(text):
    return datetime.fromisoformat(text.replace("Z", "+00:00")).timestamp()


class _Walker:
    """Accumulates resident bytes per term and charges each call's context to the terms."""

    def __init__(self, sample):
        self.sample = sample
        self.held = collections.Counter()
        self.floor = None
        self.acts = {}
        self.uses = {}
        self.contexts = []
        self.drop = False

    def call(self, row, message):
        """One API call is logged as several rows (one per content block) sharing one id."""
        usage = message.get("usage") or {}
        key = message.get("id") or row.get("uuid")

        if key not in self.acts:
            names = ("input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens")
            context = sum(usage.get(name, 0) for name in names)

            if self.contexts and self.contexts[-1] > 100_000 and context < 0.6 * self.contexts[-1]:
                self.drop = True

            if self.floor is None or self.drop:
                self.compact(context)

            self.contexts.append(context)
            self.acts[key] = [context, "text"]
            self.charge(context)
            self.sample.model = message.get("model", self.sample.model)

            for name in ("input_tokens", "output_tokens") + names[1:]:
                self.sample.usage[name] += usage.get(name, 0)

        tool = next((b for b in _blocks(message) if b.get("type") == "tool_use"), None)

        if tool and self.acts[key][1] == "text":
            self.acts[key][1] = activity_of(tool.get("name", "?"), tool.get("input", {}))

    def compact(self, context):
        if self.floor is not None:
            self.sample.compactions += 1
            self.held.clear()

        self.floor = context
        self.drop = False

    def charge(self, context):
        prefix = self.contexts[0]
        self.sample.resident["prefix"] += prefix
        self.sample.resident["compaction floor"] += max(self.floor - prefix, 0)
        scale = max(context - self.floor, 0) / (sum(self.held.values()) or 1)

        for term, held in self.held.items():
            self.sample.resident[term] += held * scale

    def output(self, message):
        for block in _blocks(message):
            self.held["own output"] += _size(block.get("text", block.get("input", "")))

            if block.get("type") == "tool_use":
                self.uses[block.get("id")] = (block.get("name", "?"), block.get("input", {}))

    def user(self, row, message):
        if row.get("isCompactSummary"):
            self.drop = True

            return

        for block in _blocks(message):
            if block.get("type") != "tool_result":
                text = block.get("text", "")
                self.held["messages"] += len(text) if isinstance(text, str) else 0
                continue

            text = block.get("content", "")
            text = text if isinstance(text, str) else json.dumps(text)
            name, call_input = self.uses.get(block.get("tool_use_id"), ("?", {}))
            term = classify_result(name, call_input, text)
            self.held[term] += len(text)
            self.sample.refusals += term == "refusals"

    def attachment(self, row):
        attached = row.get("attachment", {})
        term = "messages" if attached.get("type") == "queued_command" else "reminders"
        self.held[term] += _size(row.get("rendered", "") or attached.get("prompt", ""))


def parse_jsonl(path, name=None):
    sample = Sample(name or str(path).rsplit("/", 1)[-1])
    walker = _Walker(sample)

    with open(path, encoding="utf-8") as handle:
        for line in handle:
            if not line.strip():
                continue

            row = json.loads(line)
            kind = row.get("type")
            message = row.get("message") if isinstance(row.get("message"), dict) else {}

            if kind == "assistant":
                walker.call(row, message)
                walker.output(message)
            elif kind == "user":
                walker.user(row, message)
            elif kind == "attachment":
                walker.attachment(row)
            elif kind == "system" and row.get("subtype") == "compact_boundary":
                walker.drop = True

    for context, act in walker.acts.values():
        sample.activity[act] += context

    contexts = walker.contexts
    sample.calls = len(contexts)

    if contexts:
        sample.first, sample.peak = contexts[0], max(contexts)
        sample.mean = sum(contexts) // len(contexts)

    return sample
