#!/usr/bin/env python3
"""Fail if a workspace crate depends directly on a non-allowed crate.

Policy (docs/decisions/0001-dependency-policy.md): direct dependencies are
workspace crates or wayland-rs crates (name starts with "wayland-").
"""

import json
import subprocess
import sys

meta = json.loads(
    subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"])
)
members = {p["name"] for p in meta["packages"]}
bad = [
    f"{p['name']} -> {d['name']}"
    for p in meta["packages"]
    for d in p["dependencies"]
    if d["name"] not in members and not d["name"].startswith("wayland-")
]
if bad:
    sys.exit("disallowed direct dependencies:\n  " + "\n  ".join(bad))
print(f"dependency policy ok ({len(members)} workspace crates)")
