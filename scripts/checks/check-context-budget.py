"""Cap the instructions every agent session must read, so they cannot silently grow."""

from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
BUDGETS = {
    "worker": (4300, ["AGENTS.md", "docs/workflow/worker.md"]),
    "lead": (7500, ["AGENTS.md", "docs/workflow/lead.md"]),
}
HANDOFF = ".agents/lead-handoff.md"
HANDOFF_LINES = 80
HANDOFF_BYTES = 12000
HANDOFF_LINE_BYTES = 600


def problems(root=ROOT):
    for role, (limit, files) in BUDGETS.items():
        size = sum((root / name).stat().st_size for name in files)

        if size > limit:
            yield f"{role} mandatory chain {size} B > {limit} B ({', '.join(files)})"

    handoff = root / HANDOFF

    if handoff.exists():
        text = handoff.read_text(encoding="utf-8")
        lines = text.splitlines()
        size = len(text.encode("utf-8"))
        longest = max((len(line.encode("utf-8")) for line in lines), default=0)

        if len(lines) > HANDOFF_LINES:
            yield f"{HANDOFF}: {len(lines)} lines > {HANDOFF_LINES}"

        if size > HANDOFF_BYTES:
            yield f"{HANDOFF}: {size} B > {HANDOFF_BYTES} B (history belongs in git log)"

        if longest > HANDOFF_LINE_BYTES:
            yield f"{HANDOFF}: line of {longest} B > {HANDOFF_LINE_BYTES} B; split or cut"


def main():
    found = list(problems())

    for problem in found:
        print(f"context-budget: {problem}", file=sys.stderr)

    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
