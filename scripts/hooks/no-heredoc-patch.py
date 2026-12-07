#!/usr/bin/env python3
"""Claude Code PreToolUse hook: reject shell heredocs that rewrite files.

AGENTS.md Tokens: patches use the Edit tool, new files the Write tool.
"""

import json
import re
import sys

# A heredoc fed to cat/tee that redirects into a file, or an inline Python script that writes files.
CAT_TO_FILE = re.compile(r"\b(?:cat|tee)\b[^|\n]*?(?:>|\btee\s+)\s*[\w./-]+[^\n]*<<")
PYTHON_WRITER = re.compile(
    r"python3?\s+(?:-I\s+)?-\s*<<.*?(?:write_text|write_bytes|open\([^)]*['\"][wa])",
    re.S,
)

command = json.load(sys.stdin).get("tool_input", {}).get("command", "")

if CAT_TO_FILE.search(command) or PYTHON_WRITER.search(command):
    print(
        "Blocked: heredoc file rewrite. Use Edit(file_path, old_string, new_string) for "
        "changes after a ranged Read (offset/limit) of the target lines, or Write(file_path, "
        "content) for new files; Codex uses apply_patch "
        "(AGENTS.md Tokens).",
        file=sys.stderr,
    )
    sys.exit(2)
