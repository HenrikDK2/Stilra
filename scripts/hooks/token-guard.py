#!/usr/bin/env python3
"""Claude Code PreToolUse hook: reject Bash commands that waste context tokens.

AGENTS.md Tokens: no whole-file reads of long files, no sleep or poll loops.
A command containing `# allow-read` skips the read checks (when the whole
file is really needed).
"""

import json
import pathlib
import re
import shlex
import sys

# Files longer than this are read in parts (`just outline`, `just show`, `sed -n`).
LONG_FILE_LINES = 150

# Reading two or more whole source files in one command floods the context.
SOURCE_SUFFIXES = {".rs", ".py", ".md", ".toml", ".xml", ".nix"}

SLEEP = re.compile(r"(?:^|[;&|(]\s*|\bdo\s+)sleep\s+\d")
UNTIL_LOOP = re.compile(r"\buntil\b.*\bdo\b")
READ_SEGMENT = re.compile(r"(?:^|[;&|]|\bthen\b|\bdo\b)\s*(cat|head)\s+([^;&|]*)")
GIT_SEGMENT = re.compile(r"(?:^|[;&|(\n]|\bthen\b|\bdo\b)\s*git\s+([^;&|<>\n)]*)")
GIT_SUMMARIES = {"--stat", "--name-only", "--name-status", "--shortstat", "--numstat"}


def block(reason: str) -> None:
    print(f"Blocked: {reason} (AGENTS.md Tokens).", file=sys.stderr)
    sys.exit(2)


def line_count(path: pathlib.Path) -> int:
    try:
        with path.open("rb") as file:
            return sum(1 for _ in file)
    except OSError:
        return 0


def read_targets(command: str, cwd: pathlib.Path) -> list[tuple[pathlib.Path, bool]]:
    """Files fed whole to `cat`, or to `head` asking for more than the limit.

    Each entry is (path, whole), where `whole` is false for `head -N` reads.
    """
    targets = []

    for tool, rest in READ_SEGMENT.findall(command):
        try:
            words = shlex.split(rest)
        except ValueError:
            continue

        head_lines = 10

        for index, word in enumerate(words):
            if tool == "head" and word in ("-n", "-c") and index + 1 < len(words):
                head_lines = int(words[index + 1]) if words[index + 1].isdigit() else head_lines
            elif tool == "head" and re.fullmatch(r"-n?\d+", word):
                head_lines = int(word.lstrip("-n"))

        if tool == "head" and head_lines <= LONG_FILE_LINES:
            continue

        for word in words:
            if word.startswith("-") or word.isdigit():
                continue

            path = (cwd / word).expanduser()

            if path.is_file():
                targets.append((path, tool == "cat"))

    return targets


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


def main() -> None:
    event = json.load(sys.stdin)
    command = event.get("tool_input", {}).get("command", "")
    cwd = pathlib.Path(event.get("cwd") or ".")

    if SLEEP.search(command) or UNTIL_LOOP.search(command):
        block(
            "sleep or until-loop. Start long jobs with run_in_background and wait for "
            "the completion notification; no polling"
        )

    if "# allow-read" in command:
        return

    git_read = broad_git_read(command, cwd)

    if git_read:
        block(
            f"unbounded `{git_read}`. Use `just review [paths...]`, pass a path or limit, "
            "or add `# allow-read` when the full output is needed"
        )

    targets = read_targets(command, cwd)
    long_files = [p for p, _ in targets if line_count(p) > LONG_FILE_LINES]
    whole_sources = [p for p, whole in targets if whole and p.suffix in SOURCE_SUFFIXES]

    if long_files:
        block(
            f"whole read of {long_files[0].name} (over {LONG_FILE_LINES} lines). Use "
            "`just outline`, `just show <file> <name>`, `just section <doc> <heading>` "
            "or `sed -n 'A,Bp'`; add `# allow-read` only when the whole file is needed"
        )

    if len(whole_sources) >= 2:
        block(
            "cat of several source files at once. Read the parts you need with "
            "`just show` or `sed -n`, one file per call"
        )


if __name__ == "__main__":
    main()
