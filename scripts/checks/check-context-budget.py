"""Cap the instructions every agent session must read, so they cannot silently grow."""

from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
BUDGETS = {
    "worker": (5000, ["AGENTS.md", "docs/workflow/worker.md"]),
    "lead": (7000, ["AGENTS.md", "docs/workflow/lead.md"]),
}
HANDOFF = ".agents/lead-handoff.md"
HANDOFF_LINES = 80


def problems(root=ROOT):
    for role, (limit, files) in BUDGETS.items():
        size = sum((root / name).stat().st_size for name in files)

        if size > limit:
            yield f"{role} mandatory chain {size} B > {limit} B ({', '.join(files)})"

    handoff = root / HANDOFF

    if handoff.exists():
        lines = len(handoff.read_text(encoding="utf-8").splitlines())

        if lines > HANDOFF_LINES:
            yield f"{HANDOFF}: {lines} lines > {HANDOFF_LINES}"


def main():
    found = list(problems())

    for problem in found:
        print(f"context-budget: {problem}", file=sys.stderr)

    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
