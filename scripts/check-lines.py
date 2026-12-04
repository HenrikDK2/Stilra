#!/usr/bin/env python3
"""Fail if a tracked source file exceeds 300 lines.

Files listed in scripts/line-limit-exempt ("<lines> <path>") predate the rule:
they may not grow past the recorded size and must leave the list once split.
"""
import pathlib
import subprocess
import sys

LIMIT = 300
exempt = {}
for line in pathlib.Path("scripts/line-limit-exempt").read_text().splitlines():
    if line.strip() and not line.startswith("#"):
        size, path = line.split(maxsplit=1)
        exempt[path] = int(size)

files = subprocess.check_output(
    ["git", "ls-files", "--cached", "--others", "--exclude-standard",
     "crates", "scripts"], text=True).splitlines()
bad = []
for path in files:
    p = pathlib.Path(path)
    if not p.is_file() or path == "scripts/line-limit-exempt":
        continue
    if p.suffix not in (".rs", ".py", ".sh") and p.parent.name != "scripts":
        continue
    try:
        lines = len(p.read_text().splitlines())
    except UnicodeDecodeError:
        continue
    cap = exempt.get(path, LIMIT)
    if lines > cap:
        why = f"exempt at {cap}, may not grow" if path in exempt else f"limit {LIMIT}"
        bad.append(f"{path}: {lines} lines ({why}); split it by concern")
    elif path in exempt and lines <= LIMIT:
        bad.append(f"{path}: now {lines} lines; remove it from scripts/line-limit-exempt")
for path in exempt:
    if path not in files:
        bad.append(f"{path}: listed in scripts/line-limit-exempt but gone; remove the line")
if bad:
    sys.exit("line limit:\n  " + "\n  ".join(bad))
print(f"line limit ok ({len(files)} files, {len(exempt)} exempt)")
