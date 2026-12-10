#!/usr/bin/env python3
"""Content-free per-call ledger of agent sessions (Claude Code transcripts, Codex rollouts).

    scripts/dev/token_ledger.py ledger FILE...      one TSV row per event (no transcript text)
    scripts/dev/token_ledger.py summary FILE...     per-session metrics and cache breaks
    scripts/dev/token_ledger.py audit FILE...       ranked amplification sources
    scripts/dev/token_ledger.py replay FILE... --lever SPEC   counterfactual cost of a lever
    scripts/dev/token_ledger.py validate FILE...    check the replay assumptions on the ledger
    scripts/dev/token_ledger.py guards FILE...      information-loss signals (token_ledger_guard)

FILE is a Claude Code transcript (`~/.claude/projects/<slug>/<id>.jsonl`), a Codex rollout
(`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`), a ledger TSV written by `ledger`, or the
legacy lead ledger (`.agents/p2-data/lead-calls.tsv`: one `call` row per content block, usage on
the first block only). Rows carry sizes, token counts, tool names, a command class and a short
hash of the read path or command, never text.
"""

from dataclasses import dataclass, fields
from datetime import datetime
import hashlib
import json
import re
import sys

from token_model import DOC_PATHS, classify_command

# kind: call | tool_use | tool_result | user | notification | reminder | hook | compact
COLUMNS = (
    "session",
    "ts",
    "kind",
    "model",
    "input",
    "cache_read",
    "cache_write",
    "write_1h",
    "output",
    "reasoning",
    "name",
    "cls",
    "key",
    "bytes",
)
NOTICE = re.compile(r"^\s*<(task-notification|system-reminder|cross-session|child-session-event)")


@dataclass
class Row:
    session: str
    ts: float
    kind: str
    model: str = ""
    input: int = 0
    cache_read: int = 0
    cache_write: int = 0
    write_1h: int = 0
    output: int = 0
    reasoning: int = 0
    name: str = ""
    cls: str = ""
    key: str = ""
    bytes: int = 0

    @property
    def context(self):
        return self.input + self.cache_read + self.cache_write

    def tsv(self):
        values = [getattr(self, column) for column in COLUMNS]
        values[1] = datetime.fromtimestamp(self.ts).astimezone().isoformat(timespec="milliseconds")

        return "\t".join(str(value) for value in values)


def _lines(path):
    with open(path, encoding="utf-8") as handle:
        return handle.read().splitlines()


def stamp(text):
    if not text:
        return 0.0

    return datetime.fromisoformat(text.replace("Z", "+00:00")).timestamp()


def size(value):
    if value is None:
        return 0

    return len(value.encode()) if isinstance(value, str) else len(json.dumps(value).encode())


def digest(text):
    return hashlib.sha1(text.encode()).hexdigest()[:10] if text else ""


def tool_class(name, arguments):
    """Content-free class and path/command hash of a tool call."""
    arguments = arguments if isinstance(arguments, dict) else {}

    if name in ("Bash", "shell", "exec_command", "local_shell"):
        command = arguments.get("command") or arguments.get("cmd") or ""

        if isinstance(command, list) and len(command) == 3 and command[1] in ("-c", "-lc"):
            command = command[2]  # Codex wraps commands as [bash, -lc, script]

        command = " ".join(command) if isinstance(command, list) else str(command)

        return classify_command(command), digest(command)

    path = str(
        arguments.get("file_path") or arguments.get("path") or arguments.get("pattern") or ""
    )

    if name not in ("Read", "Grep", "Glob"):
        return "", digest(path)

    return ("docs" if DOC_PATHS.search(path) else "file reads"), digest(path)


def refused(text):
    head = text[:300] if isinstance(text, str) else json.dumps(text)[:300]

    return bool(re.search(r"(PreToolUse|PostToolUse|Stop hook)[^\n]{0,40}(error|Blocked)", head))


def parse_claude(path):
    """Claude Code transcript: one call row per message id; content blocks follow as events."""
    rows, seen, uses = [], set(), {}
    session = str(path).rsplit("/", 1)[-1].split(".")[0][:8]

    for line in _lines(path):
        if not line.strip():
            continue

        record = json.loads(line)
        kind, ts = record.get("type"), stamp(record.get("timestamp"))
        message = record.get("message") if isinstance(record.get("message"), dict) else {}
        content = message.get("content", [])
        content = content if isinstance(content, list) else [{"type": "text", "text": content}]

        if kind == "assistant":
            key = message.get("id") or record.get("uuid")

            if key not in seen:
                seen.add(key)
                usage = message.get("usage") or {}
                split = usage.get("cache_creation") or {}
                details = usage.get("output_tokens_details") or {}
                rows.append(
                    Row(
                        session,
                        ts,
                        "call",
                        message.get("model", ""),
                        usage.get("input_tokens", 0),
                        usage.get("cache_read_input_tokens", 0),
                        usage.get("cache_creation_input_tokens", 0),
                        split.get("ephemeral_1h_input_tokens", 0),
                        usage.get("output_tokens", 0),
                        details.get("thinking_tokens", 0),
                        "text",
                    )
                )

            call = next(r for r in reversed(rows) if r.kind == "call")

            for block in content:
                if block.get("type") == "tool_use":
                    name = block.get("name", "?")
                    cls, digest_ = tool_class(name, block.get("input"))
                    uses[block.get("id")] = (name, cls, digest_)
                    call.name = name if call.name == "text" else call.name
                    rows.append(
                        Row(
                            session,
                            ts,
                            "tool_use",
                            name=name,
                            cls=cls,
                            key=digest_,
                            bytes=size(block.get("input")),
                        )
                    )
                else:
                    call.bytes += size(block.get("text") or block.get("thinking"))
        elif kind == "user" and record.get("isCompactSummary"):
            rows.append(Row(session, ts, "compact", bytes=size(content)))
        elif kind == "user":
            for block in content:
                if block.get("type") == "tool_result":
                    name, cls, key = uses.get(block.get("tool_use_id"), ("?", "", ""))
                    body = block.get("content", "")
                    cls = "refusal" if refused(body) else cls
                    cls = "error" if cls != "refusal" and block.get("is_error") else cls
                    rows.append(
                        Row(
                            session,
                            ts,
                            "tool_result",
                            name=name,
                            cls=cls,
                            key=key,
                            bytes=size(body),
                        )
                    )
                else:
                    text = block.get("text", "") if isinstance(block.get("text"), str) else ""
                    what = "notification" if NOTICE.match(text) else "user"
                    rows.append(Row(session, ts, what, bytes=size(text)))
        elif kind == "attachment":
            attached = record.get("attachment") or {}
            kind_ = attached.get("type", "")
            what = "hook" if kind_.startswith("hook") else "reminder"
            what = "user" if kind_ == "queued_command" else what
            name = attached.get("hookName") or attached.get("hookEvent") or ""
            rendered = record.get("rendered") or attached.get("content") or attached.get("prompt")
            rows.append(Row(session, ts, what, name=name, cls=kind_, bytes=size(rendered)))
        elif kind == "system" and record.get("subtype") == "compact_boundary":
            rows.append(Row(session, ts, "compact"))

    return rows


def parse_tsv(path):
    """Ledger TSV from `ledger`, or the legacy lead ledger (usage on first block of a call)."""
    rows, queue = [], []
    lines = _lines(path)
    header = lines[0].split("\t")

    for line in lines[1:]:
        cells = dict(zip(header, line.split("\t")))
        number = {
            k: int(cells.get(k) or 0)
            for k in (
                "input",
                "cache_read",
                "cache_write",
                "output",
                "write_1h",
                "reasoning",
                "bytes",
            )
        }
        row = Row(
            cells["session"],
            stamp(cells["ts"]),
            cells["kind"],
            cells.get("model", ""),
            name=cells.get("name", ""),
            cls=cells.get("cls", ""),
            key=cells.get("key", ""),
            **number,
        )

        if "write_1h" not in header and row.kind == "call":
            if row.context + row.output == 0 and rows and row.model != "<synthetic>":
                call = next((r for r in reversed(rows) if r.kind == "call"), None)

                if call is not None:
                    call.bytes += row.bytes

                continue

            row.write_1h = row.cache_write  # main lead conversation: 1 h TTL

        if "write_1h" not in header and row.kind == "tool_use":
            name, _, command = row.name.partition(":")
            row.name, row.cls = name, classify_command(command) if command else ""
            row.key = digest(command)
            call = next((r for r in reversed(rows) if r.kind == "call"), None)

            if call is not None and call.name == "text":
                call.name = name

            queue.append(row)

        if "write_1h" not in header and row.kind == "tool_result":
            use = next((u for u in queue if u.name == row.name and u.session == row.session), None)

            if use is not None:
                queue.remove(use)
                row.cls, row.key = use.cls, use.key

        if row.kind == "call" and row.model == "<synthetic>":
            row.kind, row.cls = "reminder", "synthetic"

        rows.append(row)

    return rows


def load(path):
    path = str(path)

    if path.endswith((".tsv", ".txt")):
        return parse_tsv(path)

    with open(path, encoding="utf-8") as handle:
        first = handle.readline()

    if '"payload"' in first and any(
        k in first for k in ("session_meta", "turn_context", "event_msg")
    ):
        from token_ledger_codex import parse_codex

        return parse_codex(path)

    return parse_claude(path)


def identity(row):
    return (row.ts, row.kind, row.context, row.output, row.bytes, row.name)


def load_all(paths, raw=False):
    """Rows of all files; unless `raw`, rows repeated in another session are kept once.

    A resumed or continued Claude Code session copies its parent's history into its own file; the
    copy keeps timestamps and usage, so identical rows are one event. The smaller session keeps
    them (the original), the larger keeps only its own rows.
    """
    rows = []

    for path in paths:
        rows += load(path)

    if raw:
        return rows

    sessions = {}

    for row in rows:
        sessions.setdefault(row.session, []).append(row)

    seen, kept = {}, []

    for session in sorted(sessions, key=lambda s: len(sessions[s])):
        for row in sessions[session]:
            if seen.setdefault(identity(row), session) == session:
                kept.append(row)

    return sorted(kept, key=lambda r: (r.session, r.ts))


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv

    if not argv or argv[0] in ("-h", "--help"):
        print(__doc__)

        return 0

    command, rest = argv[0], argv[1:]

    if command == "ledger":
        print("\t".join(COLUMNS))

        for row in load_all(rest):
            print(row.tsv())

        return 0

    from token_ledger_audit import main as audit_main

    return audit_main(command, rest)


assert {f.name for f in fields(Row)} == set(COLUMNS)

if __name__ == "__main__":
    sys.exit(main())
