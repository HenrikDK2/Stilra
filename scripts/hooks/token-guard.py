#!/usr/bin/env python3
"""Claude Code and Codex PreToolUse hook for avoidable Bash calls.

AGENTS.md Tokens: no whole-file reads of long files, no sleep or poll loops.
A command containing `# allow-read` skips the read checks (when the whole
file is really needed).
"""

import json
from itertools import islice
import pathlib
import re
import shlex
import sys

# Files longer than this are read in parts (`just outline`, `just show`, `sed -n`).
LONG_FILE_LINES = 150
OUTPUT_BYTES = 8 * 1024

# Reading two or more whole source files in one command floods the context.
SOURCE_SUFFIXES = {".rs", ".py", ".md", ".toml", ".xml", ".nix"}

SLEEP = re.compile(r"(?:^|[;&|(]\s*|\bdo\s+)sleep\s+\d")
UNTIL_LOOP = re.compile(r"\buntil\b.*\bdo\b")
PID_POLL = re.compile(r"(?:^|[;&|\n])\s*while\s+(?:!\s+)?(?:pgrep\b|kill\s+-0\b)")
READ_SEGMENT = re.compile(r"(?:^|[;&|\n]|\bthen\b|\bdo\b)\s*(cat|head|tail)\s+([^;&|\n]*)")
BROAD_LIST = re.compile(
    r"(?:^|[;&|\n])\s*(?:rg\s+--files|git\s+ls-files|find\s+\.)(?=\s*(?:[;&|\n>]|$))"
)
# A file listing piped into a filter is bounded by the pattern.
LIST_FILTER = re.compile(r"\s*\|\s*(?:rg|grep|wc)\b")
OUTPUT_SINK = re.compile(r"\s*(?:\|\s*(?:head|tail)(?:\s|$)|(?:[12]?>)?>(?!&))")
GIT_SEGMENT = re.compile(r"(?:^|[;&|(\n]|\bthen\b|\bdo\b)\s*git\s+([^;&|<>\n)]*)")
# Prefixes that only change how a command runs: CPU pinning, dev shell, env, timeout.
WRAPPER = re.compile(
    r"((?:^|[;&|(\n])\s*)"
    r"(?:(?:taskset\s+-c\s+\S+|nix\s+develop(?:\s+\S+)?\s+-c|env(?:\s+\w+=\S+)*|timeout\s+\S+)\s+)+"
)
SHELL_BODY = re.compile(r"\b(?:ba)?sh\s+-c\s+(['\"])(.*?)\1", re.S)
COMMIT_MESSAGE = re.compile(r"(?:-m|--message)(?:=|\s+)(?:\"(?:[^\"\\]|\\.)*\"|'[^']*')", re.S)
# Flags that make `git branch` list every branch; a pattern or action word bounds it.
BRANCH_LIST_FLAGS = {"-a", "-r", "-v", "-vv", "-av", "-rv", "--all", "--remotes", "--verbose"}
# Options that bound `git log` by count, range, date or selection (a `..` range counts).
LOG_BOUND = re.compile(
    r"-\d+|-n\d*|--max-count|--since|--after|--grep|--author|-S|-G|-L|--|.*\.\..*"
)
GIT_SUMMARIES = {"--stat", "--name-only", "--name-status", "--shortstat", "--numstat"}


def unwrapped(command: str) -> str:
    """Expose the command behind wrappers so the checks see what actually runs.

    AGENTS.md has agents prefix heavy commands with `taskset`, and Codex workers wrap
    whole pipelines in `bash -c '...'`. Neither hides a read or a git listing from
    the guard: wrappers are stripped and `-c` bodies are appended as extra lines.
    """
    command = WRAPPER.sub(lambda match: match.group(1), command)
    bodies = [body for _, body in SHELL_BODY.findall(command)]

    return "\n".join([command, *(WRAPPER.sub(lambda match: match.group(1), b) for b in bodies)])


def without_messages(command: str) -> str:
    """Blank commit and tag messages so words inside them are not read as git commands."""
    return COMMIT_MESSAGE.sub("-m ''", command)


def block(reason: str) -> None:
    print(f"Blocked: {reason} (AGENTS.md Tokens).", file=sys.stderr)
    sys.exit(2)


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


def broad_git_read(command: str, cwd: pathlib.Path) -> str | None:
    for segment in GIT_SEGMENT.findall(command):
        try:
            words = shlex.split(segment, comments=True)
        except ValueError:
            continue

        git_cwd = cwd

        # Git accepts global options before the subcommand.
        while words and words[0].startswith("-"):
            option = words.pop(0)

            if option in {"-C", "-c", "--git-dir", "--work-tree", "--namespace", "--config-env"}:
                if not words:
                    break

                value = words.pop(0)

                if option == "-C":
                    git_cwd = git_cwd / value

        if not words or words[0] not in {"diff", "log", "show"}:
            continue

        subcommand, *args = words
        separator = args.index("--") if "--" in args else len(args)
        options = args[:separator]

        if subcommand == "log" and not any(
            word.startswith(("--patch", "--unified"))
            or re.fullmatch(r"-[a-zA-Z]*[pu][a-zA-Z]*", word)
            for word in options
        ):
            continue

        if args[separator + 1 :] or any(
            word.partition("=")[0] in GIT_SUMMARIES
            or re.fullmatch(r"-(?:n\d*|\d+)|--max-count(?:=\d+)?", word)
            or (not word.startswith("-") and (git_cwd / word).exists())
            or (subcommand == "show" and re.match(r"[^-:\s][^:]*:.+", word))
            for word in options
        ):
            continue

        return f"git {subcommand}"

    return None


def broad_git_listing(command: str) -> str | None:
    """Name a git command that lists every branch, worktree or commit without a bound."""
    for match in GIT_SEGMENT.finditer(command):
        if OUTPUT_SINK.match(command, match.end()) or LIST_FILTER.match(command, match.end()):
            continue

        try:
            words = shlex.split(match.group(1), comments=True)
        except ValueError:
            continue

        while len(words) > 1 and words[0] in {"-C", "-c"}:
            words = words[2:]

        if not words:
            continue

        subcommand, *args = words

        if subcommand == "worktree" and args[:1] == ["list"]:
            return "git worktree list"

        if subcommand == "branch" and all(arg in BRANCH_LIST_FLAGS for arg in args):
            return "git branch"

        options = [arg.partition("=")[0] for arg in args]

        if subcommand == "log" and not any(LOG_BOUND.fullmatch(option) for option in options):
            return "git log"

    return None


def main() -> None:
    event = json.load(sys.stdin)
    command = unwrapped(event.get("tool_input", {}).get("command", ""))
    cwd = pathlib.Path(event.get("cwd") or ".")

    if SLEEP.search(command) or UNTIL_LOOP.search(command) or PID_POLL.search(command):
        block(
            "sleep or polling loop. A run_in_background job notifies you when it exits; "
            "end the turn or read code until then instead of waiting"
        )

    if "# allow-read" in command:
        return

    git_command = without_messages(command)
    git_read = broad_git_read(git_command, cwd)

    if git_read:
        block(
            f"unbounded `{git_read}`. Use `just review [paths...]`, pass a path or limit, "
            "or add `# allow-read` when the full output is needed"
        )

    git_listing = broad_git_listing(git_command)

    if git_listing:
        block(
            f"unbounded `{git_listing}` (hundreds of rows). Use `git branch --list 'pattern*'`, "
            "`git worktree list | rg name`, `git log -N` or a `A..B` range, "
            "or add `# allow-read` when the full list is needed"
        )

    targets = read_targets(command, cwd)
    long_files = [
        p for p, mode, _ in targets if mode in {"cat", "long head"} and exceeds_line_limit(p)
    ]
    whole_sources = [p for p, mode, _ in targets if mode == "cat" and p.suffix in SOURCE_SUFFIXES]

    if sum(size for _, _, size in targets) > OUTPUT_BYTES or any(
        not (OUTPUT_SINK.match(command, match.end()) or LIST_FILTER.match(command, match.end()))
        for match in BROAD_LIST.finditer(command)
    ):
        block(
            "likely output over 8 KiB. Use `just read <file> A B`, `just outline <file>`, "
            "`just section <doc> <heading>`, `| tail -c 8192` or `rg -m 5 PATTERN FILE`. "
            "Add `# allow-read` for full output"
        )

    if long_files:
        block(
            f"whole read of {long_files[0].name} (over {LONG_FILE_LINES} lines). Use "
            "`just outline`, `just show <file> <name>`, `just section <doc> <heading>` "
            "or `just read <file> A B`; add `# allow-read` when the whole file is needed"
        )

    if len(whole_sources) >= 2:
        block(
            "cat of several source files at once. Read the parts you need with "
            "`just show <file> <name>` or `just read <file> A B`. "
            "Add `# allow-read` for full output"
        )


if __name__ == "__main__":
    main()
