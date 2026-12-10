#!/usr/bin/env python3
"""Claude Code PreToolUse hook: reject shell heredocs that write files.

AGENTS.md Tokens: patches use the Edit tool, new files the Write tool.
A heredoc that only feeds a command's stdin (`python3 - <<EOF` printing a result,
`cat <<EOF | jq`) is fine; only heredocs whose command or Python body writes a file
are refused, and the refusal names the Edit/Write call to use instead.
"""

import ast
import json
import re
import sys

HEREDOC = re.compile(r"<<-?\s*(['\"]?)(\w+)\1")
NOT_A_FILE = r"(?!/dev/(?:null|stdout|stderr)\b|&)"
# cat/tee heredoc whose command line redirects into, or tees to, a file.
CAT_REDIRECT = re.compile(rf"\bcat\b[^|\n]*?>>?\s*{NOT_A_FILE}([^\s<|&;>]+)")
REDIRECT_AFTER = re.compile(rf"<<-?\s*['\"]?\w+['\"]?\s*>>?\s*{NOT_A_FILE}([^\s<|&;>]+)")
TEE = re.compile(rf"\btee\s+(?:-a\s+)?{NOT_A_FILE}([^\s<|&;>-][^\s<|&;>]*)")
# A Python body that writes a file: write_text/write_bytes or open(..., 'w'|'a'|'x'...).
PYTHON_FEED = re.compile(r"\bpython3?\s+(?:-\w+\s+)*-(?:\s|$)")
PYTHON_WRITE = re.compile(
    r"\.write_(?:text|bytes)\(|\bopen\([^)\n]*,\s*(?:mode\s*=\s*)?['\"][wax][bt+]*['\"]"
)

REPLACEMENT = (
    "Use Edit/Write (Codex: apply_patch) for the file; a script: Write it to "
    "the scratchpad and run `python3 -I /path/script.py`"
)
WRITE_MODE = re.compile(r"[wax]")


def writes_file(body: str) -> bool:
    """True when the Python body calls write_text/write_bytes or opens a file for writing.

    Parsed, so a string that merely mentions `open(p, 'w')` (a print, a commit message)
    is not a write; text that does not parse falls back to the pattern.
    """
    try:
        tree = ast.parse(body)
    except (SyntaxError, ValueError):
        return bool(PYTHON_WRITE.search(body))

    for node in ast.walk(tree):
        if not isinstance(node, ast.Call):
            continue

        name = (
            node.func.attr if isinstance(node.func, ast.Attribute) else getattr(node.func, "id", "")
        )

        if name in {"write_text", "write_bytes"}:
            return True

        if name == "open":
            modes = [a for a in node.args[1:2]] + [
                k.value for k in node.keywords if k.arg == "mode"
            ]

            if any(
                isinstance(m, ast.Constant)
                and isinstance(m.value, str)
                and WRITE_MODE.search(m.value)
                for m in modes
            ):
                return True

    return False


def untracked_scratch(path: str) -> bool:
    """Agent state and scratch files (`.target/...`, the scratchpad) are not code patches.

    Every worker writes `.target/worker/brief` first; refusing that wasted a call per session.
    """
    return ".." not in path.split("/") and (
        path.startswith((".target/", "./.target/")) or "/scratchpad/" in path
    )


def heredoc_body(command: str, start: int, tag: str) -> str:
    """Return the text of the heredoc that begins after command[start] up to its tag."""
    newline = command.find("\n", start)

    if newline < 0:
        return ""

    body = re.search(rf"^\s*{re.escape(tag)}\s*$", command[newline + 1 :], re.M)

    return command[newline + 1 :][: body.start()] if body else command[newline + 1 :]


def body_end(command: str, start: int, tag: str) -> int:
    """Offset where the heredoc that begins after command[start] ends."""
    newline = command.find("\n", start)

    if newline < 0:
        return start

    body = re.search(rf"^\s*{re.escape(tag)}\s*$", command[newline + 1 :], re.M)

    return newline + 1 + body.end() if body else len(command)


def violation(command: str) -> str | None:
    """Return a description of the file a heredoc in command writes, if any."""
    inside = -1  # end of the last heredoc body: a heredoc quoted in it is text

    for match in HEREDOC.finditer(command):
        if match.start() < inside:
            continue

        inside = body_end(command, match.end(), match.group(2))
        line_start = command.rfind("\n", 0, match.start()) + 1
        line_end = command.find("\n", match.end())
        line = command[line_start : line_end if line_end >= 0 else len(command)]

        for pattern in (CAT_REDIRECT, REDIRECT_AFTER, TEE):
            found = pattern.search(line)

            if found and not untracked_scratch(found.group(1)):
                return f"`{found.group(1)}`"

        if PYTHON_FEED.search(line) and writes_file(
            heredoc_body(command, match.end(), match.group(2))
        ):
            return "a file (Python body calls write_text/write_bytes/open(..., 'w'))"

    return None


def main() -> None:
    command = json.load(sys.stdin).get("tool_input", {}).get("command", "")
    target = violation(command)

    if target:
        print(
            f"Blocked: heredoc writes {target}. {REPLACEMENT}",
            file=sys.stderr,
        )
        sys.exit(2)


if __name__ == "__main__":
    main()
