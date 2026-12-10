#!/usr/bin/env python3
"""Claude Code and Codex PreToolUse hook for avoidable Bash calls.

AGENTS.md Tokens: no whole-file reads of long files, no sleep or poll loops.
A command containing `# allow-read` skips the read checks (when the whole
file is really needed). Every refusal names the exact allowed command.
"""

import json
from itertools import islice
import pathlib
import re
import shlex
import sys

from guard_common import OUTPUT_BYTES, OUTPUT_SINK, block
import guard_git

# Files longer than this are read in parts (`just outline`, `just show`, `sed -n`).
LONG_FILE_LINES = 150

# Reading two or more whole source files in one command floods the context.
SOURCE_SUFFIXES = {".rs", ".py", ".md", ".toml", ".xml", ".nix"}

# A short pause before a status check is fine; waiting longer or in a loop is polling.
MAX_PAUSE_SECONDS = 5
SLEEP = re.compile(r"(?:^|[;&|(]\s*|\bdo\s+)sleep\s+(\d+(?:\.\d+)?)")
LOOP = re.compile(r"\b(?:while|until|for)\b.*\bdo\b|\bwhile\s+(?:true|:)", re.S)
PID_POLL = re.compile(r"(?:^|[;&|\n])\s*while\s+(?:!\s+)?(?:pgrep\b|kill\s+-0\b)")
READ_SEGMENT = re.compile(r"(?:^|[;&|\n]|\bthen\b|\bdo\b)\s*(cat|head|tail)\s+([^;&|\n]*)")
# Prefixes that only change how a command runs: CPU pinning, dev shell, env, timeout.
WRAPPER = re.compile(
    r"((?:^|[;&|(\n])\s*)"
    r"(?:(?:taskset\s+-c\s+\S+|nix\s+develop(?:\s+\S+)?\s+-c|env(?:\s+\w+=\S+)*|timeout\s+\S+)\s+)+"
)
SHELL_BODY = re.compile(r"\b(?:ba)?sh\s+-c\s+(['\"])(.*?)\1", re.S)


def unwrapped(command: str) -> str:
    """Expose the command behind wrappers so the checks see what actually runs.

    AGENTS.md has agents prefix heavy commands with `taskset`, and Codex workers wrap
    whole pipelines in `bash -c '...'`. Neither hides a read or a git listing from
    the guard: wrappers are stripped and `-c` bodies are appended as extra lines.
    """
    command = WRAPPER.sub(lambda match: match.group(1), command)
    bodies = [body for _, body in SHELL_BODY.findall(command)]

    return "\n".join([command, *(WRAPPER.sub(lambda match: match.group(1), b) for b in bodies)])


RAW_NIX_CARGO = re.compile(
    r"(?:^|[;&|(\n])\s*(?:\w+=\S+\s+)*nix\s+develop(?:\s+\S+)?\s+-c\s+(?:\S+\s+)*?cargo\b"
)
LOUD_CARGO = re.compile(
    r"(?:^|[;&|(\n])\s*(?:scripts/dev/dev\s+)?cargo\s+(?:\+\S+\s+)?"
    r"(test|build|clippy|flow-test|flow-build)\b([^;&|\n]*)"
)


# Multi-line quoted text (commit messages) is prose, not commands.
QUOTED_PROSE = re.compile(r"'[^']*\n[^']*'|\"[^\"]*\n[^\"]*\"")
HEREDOC_BODY = re.compile(r"<<-?\s*(['\"]?)(\w+)\1([^\n]*\n).*?^\s*\2\s*$", re.S | re.M)


def without_prose(command: str) -> str:
    """Drop heredoc bodies, commit messages and multi-line quotes: text, not commands."""
    command = HEREDOC_BODY.sub(lambda match: match.group(3), command)

    return QUOTED_PROSE.sub('""', guard_git.without_messages(command))


def loud_cargo(command: str) -> str | None:
    """Return a refusal for cargo invocations that print a full build log into the context."""
    command = QUOTED_PROSE.sub('""', command)

    if RAW_NIX_CARGO.search(command):
        return (
            "raw `nix develop -c cargo` costs ~3 s per call and prints the whole log. Allowed "
            "instead: `scripts/dev/dev cargo ... --quiet`, `just test-crates -p CRATE` or "
            "`scripts/dev/run NAME -- CMD` (log in .target/logs, 40-line digest)"
        )

    for match in LOUD_CARGO.finditer(command):
        subcommand, rest = match.groups()

        if re.search(r"(?:^|\s)(?:--quiet|-q)\b", rest) or ">" in rest:
            continue

        if OUTPUT_SINK.match(command, match.end()):
            continue

        return (
            f"`cargo {subcommand}` without --quiet floods the context with build output. Allowed "
            f"instead: `just test-crates -p CRATE` (tests), `cargo {subcommand} --quiet ...`, "
            "`scripts/dev/run NAME -- CMD` (full log in .target/logs, 40-line digest) or "
            "redirect to a file"
        )

    return None


def exceeds_line_limit(path: pathlib.Path) -> bool:
    try:
        with path.open("rb") as file:
            return sum(1 for _ in islice(file, LONG_FILE_LINES + 1)) > LONG_FILE_LINES
    except OSError:
        return False


def read_targets(command: str, cwd: pathlib.Path) -> list[tuple[pathlib.Path, str, int]]:
    """Return each direct file read, read mode, and estimated bytes."""
    targets = []

    for match in READ_SEGMENT.finditer(command):
        tool, rest = match.groups()

        if ">" in rest or OUTPUT_SINK.match(command, match.end()):
            continue

        try:
            words = shlex.split(rest)
        except ValueError:
            continue

        line_limit, byte_limit = 10, None

        for index, word in enumerate(words):
            if tool == "cat":
                break

            if word in ("-n", "-c") and index + 1 < len(words) and words[index + 1].isdigit():
                if word == "-n":
                    line_limit = int(words[index + 1])
                else:
                    byte_limit = int(words[index + 1])
            elif re.fullmatch(r"-[nc]?\d+", word):
                if word.startswith("-c"):
                    byte_limit = int(word[2:])
                else:
                    line_limit = int(word.lstrip("-n"))

        for word in words:
            if word.startswith("-") or word.isdigit():
                continue

            path = cwd / pathlib.Path(word).expanduser()

            if not path.is_file():
                continue

            try:
                size = path.stat().st_size

                if tool != "cat":
                    if byte_limit is not None:
                        size = min(size, byte_limit)
                    elif size > OUTPUT_BYTES:
                        size = line_read_size(path, size, line_limit, tool)

                mode = tool

                if tool == "head" and byte_limit is None and line_limit > LONG_FILE_LINES:
                    mode = "long head"

                targets.append((path, mode, size))
            except OSError:
                continue

    return targets


def line_read_size(path: pathlib.Path, size: int, limit: int, tool: str) -> int:
    """Inspect only the first or last budget-sized chunk."""
    with path.open("rb") as file:
        if tool == "tail":
            file.seek(max(0, size - OUTPUT_BYTES - 1))

        lines = file.read(OUTPUT_BYTES + 1).splitlines(keepends=True)

    if limit == 0:
        return 0

    selected = lines[:limit] if tool == "head" else lines[-limit:]

    return sum(map(len, selected))


def polling(command: str) -> bool:
    """True for a wait loop or a pause longer than a quick status check needs."""
    pauses = [float(seconds) for seconds in SLEEP.findall(command)]

    if PID_POLL.search(command) or (pauses and LOOP.search(command)):
        return True

    return sum(pauses) > MAX_PAUSE_SECONDS or bool(re.search(r"\buntil\b.*\bdo\b", command))


def show(path: pathlib.Path, cwd: pathlib.Path) -> str:
    try:
        return str(path.relative_to(cwd))
    except ValueError:
        return str(path)


# Handoff and event helpers take free text; backticks or $( in double quotes run in the shell.
TEXT_TOOL = re.compile(r"\b(?:lead-event|lead_handoff\.py)\b[^\n]*?\"(?:[^\"\\]|\\.)*(?:`|\$\()")


def shell_text_refusal(command: str) -> str | None:
    """Refuse free text with backticks in double quotes: the shell would evaluate it."""
    if TEXT_TOOL.search(command):
        return (
            "backticks or $( in a double-quoted argument are shell-evaluated before the tool "
            "sees them. Allowed instead: single quotes (`lead-event 'text with `code`'`), or "
            "drop the backticks"
        )

    return None


def poll_advice(command: str) -> str:
    """Refusal for a wait loop or long sleep, naming the wait that fits what is awaited."""
    if re.search(r"\bkill\s+-0\b|\bpgrep\b|\bpid\b", command, re.I):
        return (
            "polling loop on a process. Allowed instead: `timeout 590 tail --pid=PID -f /dev/null` "
            "(Bash timeout 600000) waits for it in the foreground; or run the job with "
            "run_in_background: true and end the turn"
        )

    return (
        "sleep over 5 s or a polling loop. Allowed instead: run the command with "
        "run_in_background: true and end the turn (its exit wakes you; workers: "
        "`echo $$ > .target/worker/waiting` first), `timeout 590 tail --pid=PID -f /dev/null` "
        "for a known PID, or `sleep ≤5; cat FILE` for one status check"
    )


def main() -> None:
    event = json.load(sys.stdin)
    raw = event.get("tool_input", {}).get("command", "")
    command = unwrapped(raw)
    cwd = pathlib.Path(event.get("cwd") or ".")

    if reason := shell_text_refusal(raw):
        block(reason)

    if polling(without_prose(command)):
        block(poll_advice(without_prose(command)))

    reason = loud_cargo(raw if RAW_NIX_CARGO.search(raw) else command)

    if reason:
        block(reason)

    if reason := guard_git.commit_refusal(raw, cwd):
        block(reason)

    if "# allow-read" in command:
        return

    reason = guard_git.refusal(command, cwd)

    if reason:
        block(reason)

    targets = read_targets(command, cwd)
    long_files = [
        p for p, mode, _ in targets if mode in {"cat", "long head"} and exceeds_line_limit(p)
    ]
    whole_sources = [p for p, mode, _ in targets if mode == "cat" and p.suffix in SOURCE_SUFFIXES]
    total = sum(size for _, _, size in targets)

    if total > OUTPUT_BYTES and targets:
        name = show(max(targets, key=lambda target: target[2])[0], cwd)
        block(
            f"output over 8 KiB ({total // 1024} KiB from {len(targets)} file read(s)). Allowed "
            f"instead: `python3 scripts/dev/read.py {name}:1-120 OTHER:10-80` (several ranges, one "
            f"call), `scripts/dev/explore.py PATTERN PATHS` (hits with context), "
            f"`just outline {name}` or `tail -c 8192 {name}`; "
            "add `# allow-read` for full output"
        )

    if long_files:
        name = show(long_files[0], cwd)
        block(
            f"whole read of {name} (over {LONG_FILE_LINES} lines). Allowed instead: "
            f"`python3 scripts/dev/read.py {name}:1-120` (several FILE:START-END per call), "
            f"`scripts/dev/explore.py PATTERN {name}`, `just outline {name}`, "
            f"`just show {name} NAME` or `just section {name} HEADING` for Markdown; "
            "add `# allow-read` when the whole file is needed"
        )

    if len(whole_sources) >= 2:
        names = " ".join(show(path, cwd) for path in whole_sources[:2])
        block(
            f"cat of several source files at once ({names}). Allowed instead: one "
            "call with `python3 scripts/dev/read.py FILE:1-120 FILE2:1-120` (8 KiB total), "
            "`scripts/dev/explore.py PATTERN PATHS` or `just show FILE NAME`; "
            "add `# allow-read` for full output"
        )


if __name__ == "__main__":
    main()
