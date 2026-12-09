#!/usr/bin/env python3
"""Claude Code PreToolUse hook: reject shell heredocs that write files.

AGENTS.md Tokens: patches use the Edit tool, new files the Write tool.
A heredoc that only feeds a command's stdin (`python3 - <<EOF` printing a result,
`cat <<EOF | jq`) is fine; only heredocs whose command or Python body writes a file
are refused, and the refusal names the Edit/Write call to use instead.
"""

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
    "Use Edit(file_path, old_string, new_string) for changes after a ranged Read "
    "(offset/limit) of the target lines, or Write(file_path, content) for new files; "
    "Codex uses apply_patch. To run a script, Write it under the scratchpad directory "
    "and call `python3 -I SCRIPT`"
)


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


def violation(command: str) -> str | None:
    """Return a description of the file a heredoc in command writes, if any."""
    for match in HEREDOC.finditer(command):
        line_start = command.rfind("\n", 0, match.start()) + 1
        line_end = command.find("\n", match.end())
        line = command[line_start : line_end if line_end >= 0 else len(command)]

        for pattern in (CAT_REDIRECT, REDIRECT_AFTER, TEE):
            found = pattern.search(line)

            if found and not untracked_scratch(found.group(1)):
                return f"`{found.group(1)}`"

        if PYTHON_FEED.search(line) and PYTHON_WRITE.search(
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
