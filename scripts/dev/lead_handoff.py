"""Lead handoff upkeep in one call: append a line, commit, push.

    scripts/dev/lead-event [--section NAME] [--no-push] "line"

Appends `- line` at the end of `## NAME` (default Workers) in `.agents/lead-handoff.md`,
commits only that file and pushes the branch. Replaces the edit, commit and push round trips
after a dispatch, merge or worker state change. Prints one status line; warns when the handoff
exceeds the context budget (`check-context-budget.py`) so the lead prunes it in the same turn.
"""

import argparse
from importlib.machinery import SourceFileLoader
from pathlib import Path
import subprocess
import sys

TOP = subprocess.run(["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True)
ROOT = Path(TOP.stdout.strip() or Path(__file__).resolve().parents[2])
HANDOFF = ".agents/lead-handoff.md"


def git(*args, check=True):
    done = subprocess.run(["git", "--no-pager", *args], cwd=ROOT, capture_output=True, text=True)

    if check and done.returncode:
        sys.exit(f"git {' '.join(args[:2])} failed: {(done.stderr or done.stdout).strip()[-300:]}")

    return done.stdout.strip()


def insert(text, section, line):
    """Return text with `- line` appended to the end of `## section`."""
    lines = text.rstrip("\n").split("\n")
    heading = f"## {section}"

    if heading not in lines:
        sys.exit(f"no `{heading}` section in {HANDOFF}")

    start = lines.index(heading) + 1
    end = next((i for i in range(start, len(lines)) if lines[i].startswith("## ")), len(lines))

    while end > start and not lines[end - 1].strip():
        end -= 1

    lines.insert(end, f"- {line}")

    return "\n".join(lines) + "\n"


def budget_warnings():
    sys.dont_write_bytecode = True
    budget = SourceFileLoader("budget", str(ROOT / "scripts/checks/check-context-budget.py"))
    module = budget.load_module()

    return list(module.problems(ROOT))


def record(section, line, push=True):
    """Append, commit and push; return the commit's short sha."""
    path = ROOT / HANDOFF
    path.write_text(insert(path.read_text(encoding="utf-8"), section, line), encoding="utf-8")
    git("commit", "-q", "-m", f"lead: {line[:60]}", "--", HANDOFF)

    if push:
        git("push", "-q", "origin", "HEAD")

    return git("rev-parse", "--short", "HEAD")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("line")
    parser.add_argument("--section", default="Workers")
    parser.add_argument("--no-push", action="store_true")
    args = parser.parse_args(argv)

    sha = record(args.section, args.line, push=not args.no_push)
    print(f"handoff {sha}{'' if not args.no_push else ' (not pushed)'}")

    for problem in budget_warnings():
        print(f"WARN {problem}: prune now")


if __name__ == "__main__":
    main()
