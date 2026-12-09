"""Git half of the token guard: refuse git listings whose real output is large.

Instead of guessing from the command text, the guard runs the read-only git command
itself (capped at 8 KiB) and refuses only when the output really does not fit.
"""

import pathlib
import re
import shlex

from guard_common import OUTPUT_SINK, briefed, measured_output, small_enough

GIT_SEGMENT = re.compile(r"(?:^|[;&|(\n]|\bthen\b|\bdo\b)\s*git\s+([^;&|<>\n)]*)")
COMMIT_MESSAGE = re.compile(r"(?:-m|--message)(?:=|\s+)(?:\"(?:[^\"\\]|\\.)*\"|'[^']*')", re.S)
GLOBAL_WITH_VALUE = {"-C", "-c", "--git-dir", "--work-tree", "--namespace", "--config-env"}
# Flags that make `git branch` list every branch; a pattern or action word bounds it.
BRANCH_LIST_FLAGS = {"-a", "-r", "-v", "-vv", "-av", "-rv", "--all", "--remotes", "--verbose"}
# Options that bound `git log` by date, selection or a `A..B` range.
LOG_BOUND = re.compile(r"--since|--after|--grep|--author|-S|-G|-L|--|.*\.\..*")
# Options that run external programs or write files: never executed while measuring.
UNSAFE = ("--output", "--ext-diff", "--textconv", "--open-files-in-pager", "--exec")
BARE_LISTS = [
    (re.compile(r"(?:^|[;&|\n])\s*git\s+ls-files(?=\s*(?:[;&|\n>]|$))"), ["git", "ls-files"]),
    (re.compile(r"(?:^|[;&|\n])\s*rg\s+--files(?=\s*(?:[;&|\n>]|$))"), ["rg", "--files"]),
    (re.compile(r"(?:^|[;&|\n])\s*find\s+\.(?=\s*(?:[;&|\n>]|$))"), ["find", "."]),
]
LIST_ADVICE = {
    "git ls-files": "`git ls-files | rg PATTERN` or `git ls-files -- DIR`",
    "rg --files": "`rg --files -g 'GLOB'` or `rg --files DIR | head -50`",
    "find .": "`find DIR -name 'GLOB'` or `rg --files -g 'GLOB'`",
}


def without_messages(command: str) -> str:
    """Blank commit and tag messages so words inside them are not read as git commands."""
    return COMMIT_MESSAGE.sub("-m ''", command)


def parse(segment: str) -> tuple[pathlib.Path, list[str]] | None:
    """Return (git -C directory offset, [subcommand, args...]) of one git invocation."""
    try:
        words = shlex.split(segment, comments=True)
    except ValueError:
        return None

    directory = pathlib.Path(".")

    while words and words[0].startswith("-"):
        option = words.pop(0)

        if option in GLOBAL_WITH_VALUE:
            if not words:
                return None

            value = words.pop(0)

            if option == "-C":
                directory = directory / value

    return (directory, words) if words else None


def is_bounded(subcommand: str, args: list[str], directory: pathlib.Path) -> bool:
    """True when the command names paths, a count or a summary mode (no measuring needed)."""
    separator = args.index("--") if "--" in args else len(args)
    options = args[:separator]

    if args[separator + 1 :]:
        return True

    if subcommand == "log" and any(LOG_BOUND.fullmatch(w.partition("=")[0]) for w in options):
        return True

    summaries = {"--stat", "--name-only", "--name-status", "--shortstat", "--numstat"}

    return any(
        word.partition("=")[0] in summaries
        or re.fullmatch(r"-(?:n\d*|\d+)|--max-count(?:=\d+)?", word)
        or (not word.startswith("-") and (directory / word).exists())
        or (subcommand == "show" and re.match(r"[^-:\s][^:]*:.+", word))
        for word in options
    )


def advice(subcommand: str, args: list[str]) -> str:
    """Name the exact bounded replacement for a refused git command."""
    flags = [word for word in args if word.startswith("-") and word not in {"-p", "--patch"}]
    shown = shlex.join(["git", subcommand, *flags])

    if subcommand == "diff":
        return f"`{shown} --stat`, then `{shown} -- PATH` or `just review PATH`"

    if subcommand == "show":
        return f"`{shown} --stat REV`, then `git show REV:PATH` or `git show REV -- PATH`"

    if subcommand == "log":
        kept = [word for word in flags if word != "--oneline"]
        return f"`{shlex.join(['git', 'log', '--oneline', *kept])} -20` or `git log A..B`"

    if subcommand == "worktree":
        return "`git worktree list | rg NAME` or `git worktree list | head -20`"

    return "`git branch --list 'PATTERN*'` or `git branch --show-current`"


def commit_refusal(command: str, cwd: pathlib.Path) -> str | None:
    """Briefed workers commit named paths (`git commit -- <paths>`), never the whole index."""
    for match in GIT_SEGMENT.finditer(without_messages(command)):
        parsed = parse(match.group(1))

        if not parsed or parsed[1][0] != "commit":
            continue

        args = parsed[1][1:]
        paths = args[args.index("--") + 1 :] if "--" in args else []

        # Amends, empty report commits and merge conclusions (`--no-edit`) take no paths.
        if paths or {"--amend", "--allow-empty", "--no-edit"} & set(args) or not briefed(cwd):
            continue

        return "commit named paths: `git commit -m MSG -- <paths>` (worker.md)"

    return None


def refusal(command: str, cwd: pathlib.Path) -> str | None:
    """Return a block reason when a git or file listing in command really is too large."""
    command = without_messages(command)

    for match in GIT_SEGMENT.finditer(command):
        if OUTPUT_SINK.match(command, match.end()):
            continue

        parsed = parse(match.group(1))

        if not parsed:
            continue

        offset, (subcommand, *args) = parsed
        directory = cwd / offset
        argv = measurable(subcommand, args)

        if argv is None:
            continue

        if subcommand in {"diff", "show", "log"} and is_bounded(subcommand, args, directory):
            continue

        if small_enough(measured_output(["git", "-C", str(directory), *argv], cwd)):
            continue

        return (
            f"`git {subcommand}` prints over 8 KiB here. Allowed instead: "
            f"{advice(subcommand, args)}; or add `# allow-read` when the full output is needed"
        )

    for pattern, argv in BARE_LISTS:
        for match in pattern.finditer(command):
            if OUTPUT_SINK.match(command, match.end()) or small_enough(measured_output(argv, cwd)):
                continue

            name = " ".join(argv)

            return (
                f"`{name}` lists over 8 KiB here. Allowed instead: {LIST_ADVICE[name]}; "
                "or add `# allow-read` when the full list is needed"
            )

    return None


def measurable(subcommand: str, args: list[str]) -> list[str] | None:
    """Return the read-only argv to measure for a git command, or None to skip it."""
    if any(word.startswith(UNSAFE) for word in args):
        return None

    if subcommand in {"diff", "show"}:
        return ["--no-pager", subcommand, "--no-ext-diff", "--no-textconv", *args]

    if subcommand == "log":
        return ["--no-pager", "log", "--no-ext-diff", "--no-textconv", *args]

    if subcommand == "worktree" and args[:1] == ["list"]:
        return ["worktree", "list"]

    if subcommand == "branch" and all(arg in BRANCH_LIST_FLAGS for arg in args):
        return ["--no-pager", "branch", *args]

    return None
