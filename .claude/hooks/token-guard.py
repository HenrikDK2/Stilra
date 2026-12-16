"""Claude Code token-saving hook: Read, Grep, Agent and Bash PreToolUse, Read/Edit PostToolUse.

Every refusal is a one-time deny with a cheap alternative; the identical call repeated right
after passes. Per-session state lives in the temp dir. Any error allows the call (fail open).
Ideas adapted from nesaminua/claude-code-lsp-enforcement-kit (MIT, (c) its authors): refuse-once
big whole-file Read, unchanged re-read dedupe, prompt hints. Rust symbol lookup uses `just ctx`.
"""

import hashlib
import json
import os
import re
import sys
import tempfile
import time

BIG_LINES = 400
BIG_BYTES = 12_000
MAX_SCAN = 4_000_000
NOT_TEXT = re.compile(r"\.(png|jpe?g|gif|webp|bmp|ico|pdf|ipynb|svg)$", re.IGNORECASE)
IDENT = re.compile(r"^[A-Za-z_][A-Za-z0-9_:]{2,}$")
BROAD = re.compile(
    r"\b(explore|investigate|search (the )?(whole|entire)|entire (code ?base|repo)|whole (code ?base|repo)"
    r"|find all|look through|survey)\b",
    re.IGNORECASE,
)
PATHISH = re.compile(r"[\w.-]+/[\w./-]+|\b\w+\.(rs|md|py|nix|toml|sh|json)\b")
READ_CMD = re.compile(r"^\s*(cat|bat|less|more)\s+(?:-\w+\s+)*([^\s|;&<>]+)\s*$")
GIT_LOG = re.compile(r"^\s*git\s+log\b")
LOG_LIMIT = re.compile(
    r"\s-\d+|\s-n\s*\d+|--max-count|--oneline\s+-|\|\s*(head|tail|wc)\b|--since|--stat\s+-1"
)


def state_path(data):
    """State file per agent context (session, subagent, transcript); None when unidentifiable."""
    sid = data.get("session_id")
    if not sid:
        return None
    ident = "|".join(
        str(data.get(k) or "") for k in ("session_id", "agent_id", "transcript_path")
    )
    name = hashlib.sha1(ident.encode()).hexdigest()[:16]
    root = os.path.join(tempfile.gettempdir(), f"stilra-claude-{os.getuid()}")
    os.makedirs(root, mode=0o700, exist_ok=True)
    return os.path.join(root, name + ".json")


def load(path):
    try:
        with open(path) as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def save(path, state):
    tmp = f"{path}.{os.getpid()}"
    with open(tmp, "w") as f:
        json.dump(state, f)
    os.replace(tmp, path)


def stamp(path):
    st = os.stat(path)
    return f"{st.st_mtime_ns}:{st.st_size}"


def line_count(path):
    """Lines of a text file, or 0 when small, unreadable or too large to scan cheaply."""
    size = os.path.getsize(path)
    if size < BIG_BYTES or size > MAX_SCAN:
        return 0
    with open(path, "rb") as f:
        return f.read().count(b"\n") + 1


def find_hint(path):
    q = path
    if path.endswith(".rs"):
        return f"`just ctx outline {q}` then `just ctx show NAME` (or `just ctx find TERMS`), "
    if path.endswith(".md"):
        return f'`just section {q} "Heading"` (or `rg -n "^#" {q}`), '
    return f"`rg -n PATTERN {q}`, "


def abspath(data, raw):
    return os.path.normpath(os.path.join(data.get("cwd") or os.getcwd(), raw))


def refuse_once(state, key, forever=True):
    """True when this key is refused now; the repeat passes (and, if forever, every later call)."""
    once = state.setdefault("once", {})
    if once.get(key) == 2:
        return False
    if once.get(key):
        once[key] = 2 if forever else 0
        return False
    once[key] = 1
    return True


def is_instruction(path):
    """Required agent instructions are always readable."""
    norm = path.replace(os.sep, "/")
    return os.path.basename(norm) in ("AGENTS.md", "CLAUDE.md") or (
        "/docs/agents/" in norm and norm.endswith(".md")
    )


def check_read(data, state):
    ti = data.get("tool_input") or {}
    raw = str(ti.get("file_path") or "")
    if not raw or NOT_TEXT.search(raw):
        return None
    path = abspath(data, raw)
    if not os.path.isfile(path) or is_instruction(path):
        return None
    ranged = ti.get("offset") is not None or ti.get("limit") is not None
    key = json.dumps([path, ti.get("offset"), ti.get("limit")])
    if not ranged:
        lines = line_count(path)
        if lines > BIG_LINES and refuse_once(state, "big:" + path):
            return (
                f"BIG READ: {os.path.basename(path)} has {lines} lines. Find the part first: "
                f"{find_hint(raw)}then Read with offset/limit. Need the whole file: repeat the same Read once."
            )
    seen = state.setdefault("reads", {}).get(key)
    if (
        seen
        and seen["stamp"] == stamp(path)
        and refuse_once(state, "re:" + key, forever=False)
    ):
        return (
            f"REREAD: {os.path.basename(path)} (same range) was read at {seen['at']} and is unchanged; "
            "its content is already in your context. Need another part: Read with offset/limit. "
            "Need it again: repeat the same Read once."
        )
    return None


def record_read(data, state):
    ti = data.get("tool_input") or {}
    raw = str(ti.get("file_path") or "")
    if not raw:
        return
    path = abspath(data, raw)
    reads = state.setdefault("reads", {})
    if data.get("tool_name") != "Read":
        for k in [k for k in reads if json.loads(k)[0] == path]:
            del reads[k]
        return
    if os.path.isfile(path) and not is_instruction(path):
        key = json.dumps([path, ti.get("offset"), ti.get("limit")])
        reads[key] = {"stamp": stamp(path), "at": time.strftime("%H:%M:%S")}


def check_grep(data, state):
    ti = data.get("tool_input") or {}
    pat = str(ti.get("pattern") or "")
    narrowed = (
        ti.get("glob") or ti.get("type") or ti.get("path") or ti.get("head_limit")
    )
    if (
        IDENT.match(pat)
        and ti.get("output_mode") == "content"
        and not narrowed
        and refuse_once(state, "grep:" + pat)
    ):
        return (
            f"SYMBOL GREP: for a Rust definition or callers use `just ctx show {pat}` / `just ctx impact {pat}` "
            "(source plus callers, ranked, small). To grep anyway, add path/glob/head_limit or repeat the same call once."
        )
    return None


def check_agent(data, state):
    ti = data.get("tool_input") or {}
    prompt = str(ti.get("prompt") or "")
    if (
        BROAD.search(prompt)
        and not PATHISH.search(prompt)
        and refuse_once(state, "agent:" + prompt[:80])
    ):
        return (
            "BROAD AGENT PROMPT: name the files, crates or symbols to look at and the expected answer size; "
            "a subagent exploring blind rereads the tree. Cheap leads: `just layout WORD`, `just ctx find TERMS`. "
            "Prompt is intentional: repeat the same call once."
        )
    return None


def check_bash(data, state):
    cmd = str((data.get("tool_input") or {}).get("command") or "")
    m = READ_CMD.match(cmd)
    if m:
        path = abspath(data, m.group(2))
        if os.path.isfile(path) and not NOT_TEXT.search(path):
            lines = line_count(path)
            if lines > BIG_LINES and refuse_once(state, "bigcat:" + path):
                return (
                    f"BIG CAT: {m.group(2)} has {lines} lines. {find_hint(m.group(2))}"
                    f"or `sed -n 'A,Bp' {m.group(2)}`. Need it all: repeat the same command once."
                )
    if (
        GIT_LOG.match(cmd)
        and not LOG_LIMIT.search(cmd)
        and refuse_once(state, "gitlog")
    ):
        return "UNBOUNDED git log: add `-n 20 --oneline` or a path. Need all: repeat the same command once."
    return None


def main():
    data = json.load(sys.stdin)
    event = data.get("hook_event_name")
    tool = data.get("tool_name")
    path = state_path(data)
    if path is None:
        return 0  # no distinguishing id: fail open
    state = load(path)
    if event == "SessionStart":
        state = {}
        save(path, state)
        return 0
    if event == "PostToolUse":
        record_read(data, state)
        save(path, state)
        return 0
    checks = {
        "Read": check_read,
        "Grep": check_grep,
        "Agent": check_agent,
        "Task": check_agent,
        "Bash": check_bash,
    }
    check = checks.get(tool)
    reason = check(data, state) if check else None
    save(path, state)
    if reason:
        print(reason, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception:  # noqa: BLE001 - fail open
        sys.exit(0)
