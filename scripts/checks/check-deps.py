#!/usr/bin/env python3
"""Fail if a workspace crate depends directly on a non-allowed crate.

Policy (docs/decisions/0001-dependency-policy.md): direct dependencies are
workspace crates or wayland-rs crates (name starts with "wayland-").
"""

import argparse
import json
from pathlib import Path
import subprocess
import sys

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--crate-graph", action="store_true", help="also check component boundaries")
args = parser.parse_args()
metadata = subprocess.check_output(
    ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"]
)
meta = json.loads(metadata)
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

if args.crate_graph:
    script = Path(__file__).with_name("check-crates.py")
    sys.exit(
        subprocess.run([sys.executable, script, "--metadata-stdin"], input=metadata).returncode
    )
