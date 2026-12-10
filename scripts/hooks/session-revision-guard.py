#!/usr/bin/env python3
"""Refuse cloud sessions whose source revision the remote cannot serve.

PreToolUse hook for mcp__claude-code-remote__create_session. A session clones
`source_revision` from the remote; a short, mistyped or unpushed SHA fails there
with ref_not_found after the session is already created. This checks first: a
40-hex SHA must exist locally and be contained in a remote-tracking branch after a
fetch; a branch or tag name must exist on the remote.
"""

import json
import re
import subprocess
import sys

FULL = re.compile(r"[0-9a-f]{40}")
ALIASES = {"", "sonnet", "opus", "haiku", "fable", "inherit", "default"}


def git(*args):
    result = subprocess.run(["git", *args], capture_output=True, text=True)

    return result.stdout.strip() if result.returncode == 0 else None


def refusal(revision):
    """Return why the remote cannot serve this revision, or None."""
    git("fetch", "-q", "origin")

    if FULL.fullmatch(revision):
        if git("cat-file", "-e", f"{revision}^{{commit}}") is None:
            return f"{revision} is not a commit here; it was mistyped or expanded by hand"

        if not git("branch", "-r", "--contains", revision):
            return f"{revision} is not pushed to any origin branch; push it first"

        return None

    if re.fullmatch(r"[0-9a-f]{4,39}", revision):
        full = git("rev-parse", "--verify", "-q", f"{revision}^{{commit}}")

        full = full or "(unknown)"

        return f"short SHA {revision} is refused by the clone; pass the full SHA {full}"

    if not git("ls-remote", "--exit-code", "origin", revision):
        return f"{revision} does not exist on origin"

    return None


def resolved_models():
    """Return the model IDs the lead resolved this session (handoff Base `- Models` line)."""
    root = git("rev-parse", "--show-toplevel") or "."

    try:
        with open(f"{root}/.agents/lead-handoff.md", encoding="utf-8") as handoff:
            lines = [line for line in handoff if line.startswith("- Models")]
    except OSError:
        return set()

    return set(re.findall(r"`([^`\s]+)`", " ".join(lines)))


def dispatch_problems(tool_input):
    """Return the worker-dispatch fields (lead.md Dispatch) a repository session lacks."""
    model = str(tool_input.get("model") or "")
    problems = []

    if not tool_input.get("outcome_branch"):
        problems.append("set outcome_branch (worker/<name>)")

    # Aliases resolve at creation time and hide which version runs; exact IDs do not.
    if model.split("[")[0] in ALIASES:
        problems.append(
            f"model {model or '(inherited)'} is not an exact ID such as claude-sonnet-…"
        )

    elif model not in resolved_models():
        problems.append(
            f"model {model} is not on the handoff Base `- Models` line; resolve each tier's"
            " exact latest ID once per session and record it there (lead.md Startup)"
        )

    # Owner rule: every session runs at medium effort, never higher or lower.
    if tool_input.get("effort") != "medium":
        problems.append('set effort "medium" (owner rule: only medium, never inherited)')

    if tool_input.get("permission_mode") != "auto":
        problems.append('set permission_mode "auto" (never inherit)')

    if "stilra-perf" not in (tool_input.get("tags") or []):
        problems.append('add tag "stilra-perf"')

    # The worker copies these items into .target/worker/brief, which arms its Stop hook.
    if not re.search(r"(?m)^\s*acceptance:", str(tool_input.get("prompt") or "")):
        problems.append("prompt needs an `acceptance:` key (lead.md Assignment format)")

    return problems


BRIEF_BYTES = 4000
# Phrases of rules that live in worker.md, start.py or hooks; pasting them repeats ~750 B.
BOILERPLATE = ("env dead", "attribution", "never just gate", "push wip", "co-authored")


def brief_notes(prompt):
    """Return advice for an oversized or boilerplate-carrying brief (allowed, not refused)."""
    notes = []
    size = len(prompt.encode("utf-8"))

    if size > BRIEF_BYTES:
        notes.append(f"brief is {size} B (> {BRIEF_BYTES})")

    if found := [phrase for phrase in BOILERPLATE if phrase in prompt.lower()]:
        notes.append("repeats shared rules: " + ", ".join(found))

    return notes


def deny(reason):
    output = {
        "hookEventName": "PreToolUse",
        "permissionDecision": "deny",
        "permissionDecisionReason": reason,
    }
    print(json.dumps({"hookSpecificOutput": output}))


def main():
    tool_input = json.load(sys.stdin).get("tool_input") or {}
    revision = tool_input.get("source_revision")

    if not revision:
        return

    if reason := refusal(revision.strip()):
        deny(reason + ". Use `git rev-parse origin/<branch>` output verbatim.")
    elif problems := dispatch_problems(tool_input):
        deny("Worker dispatch: " + "; ".join(problems) + ".")
    elif notes := brief_notes(str(tool_input.get("prompt") or "")):
        context = "Brief: " + "; ".join(notes) + ". Brief = YAML + task facts (lead.md)."
        output = {"hookEventName": "PreToolUse", "additionalContext": context}
        print(json.dumps({"hookSpecificOutput": output}))


if __name__ == "__main__":
    main()
