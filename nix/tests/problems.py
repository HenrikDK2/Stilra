"""Warnings and errors of the latest session, grouped by category.

The journey suite's problem summary. Usage: problems.py [--level LEVEL]
Log directory: $STILRA_LOG_DIR, else $XDG_STATE_HOME/stilra/logs, else ~/.local/state/stilra/logs.
"""

import os
import re
import sys
from pathlib import Path

FIELD = re.compile(r'(\w+)=("[^"]*"|\S*)')


def log_dir():
    if explicit := os.environ.get("STILRA_LOG_DIR"):
        return Path(explicit)

    state = os.environ.get("XDG_STATE_HOME") or f"{os.environ['HOME']}/.local/state"

    return Path(state) / "stilra/logs"


def rows(directory):
    found = []

    for path in sorted(directory.glob("*.log*")):
        if path.name.startswith("crash-") or not re.fullmatch(r".+\.log(\.[12])?", path.name):
            continue

        for row in path.read_text(errors="replace").splitlines():
            if row.startswith("wall="):
                found.append(row)

    # Newest first, as the session scan wants: wall, then mono_ns.

    def key(row):
        fields = dict(FIELD.findall(row.split(" msg=", 1)[0]))
        return float(fields["wall"]), int(fields.get("mono_ns", 0))

    return sorted(found, key=key, reverse=True)


def field(row, name):
    head = row.split(" msg=", 1)[0]
    match = re.search(rf'(?:^| ){name}=("[^"]*"|\S*)', head)

    return match.group(1).strip('"') if match else ""


def main(level=""):
    session = commit = renderer = ""
    outputs = {}
    groups = {}

    for row in rows(log_dir()):
        component, category = field(row, "component"), field(row, "category")

        if component == "wm" and category == "startup":
            session = session or field(row, "session")
            commit = commit or field(row, "commit")

            if row.endswith(" msg=starting"):
                break

        if component == "wm" and category == "renderer" and not renderer:
            renderer = field(row, "renderer")

        if component == "wm" and category == "output" and row.endswith(" msg=output ready"):
            outputs.setdefault(field(row, "name"), f"{field(row, 'width')}x{field(row, 'height')}")

        if field(row, "level") in ("Warn", "Error") and level in ("", field(row, "level").lower()):
            groups.setdefault(category, []).append(row)

    shown = ", ".join(f"{name} {size}" for name, size in outputs.items())
    print(
        f"Session {session or 'unknown'} | Build {commit or 'unknown'} | "
        f"Renderer {renderer or 'unknown'} | Outputs {shown or 'unknown'}"
    )

    for category, records in groups.items():
        print(f"\n[{category}]")
        print("\n".join(reversed(records)))


if __name__ == "__main__":
    main(sys.argv[2].lower() if sys.argv[1:2] == ["--level"] else "")
