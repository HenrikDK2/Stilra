#!/usr/bin/env python3
"""Fast check (no Nix) that every audited file still matches its pinned hash."""

import hashlib
import re
import sys
from pathlib import Path

TABLE = "nix/lib/audited-hashes.nix"
ENTRY = re.compile(r'^\s*"([^"]+)"\s*=\s*"([0-9a-f]{64})";', re.MULTILINE)


def problems(root):
    root = Path(root)
    pinned = ENTRY.findall((root / TABLE).read_text())
    if not pinned:
        return [
            f'{TABLE} audited-hash: no pinned entries found. Fix: list `"path" = "sha256";` lines.'
        ]
    found = []
    for path, expected in pinned:
        file = root / path
        if not file.is_file():
            found.append(
                f"{path} audited-hash: file is missing. Fix: remove or move its entry in {TABLE}."
            )
            continue
        actual = hashlib.sha256(file.read_bytes()).hexdigest()
        if actual != expected:
            found.append(
                f"{path} audited-hash: sha256 is {actual}, expected {expected}. "
                f"Fix: review the change to {path}, then re-pin its hash in {TABLE}."
            )
    return found


def main():
    found = problems(Path(__file__).resolve().parents[2])
    print("\n".join(found))
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
