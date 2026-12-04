"""Run three independent samples of every configuration; stream completed rows."""

import argparse
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
from desktop import measure
import desktop_resources  # Registers resource workloads.


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--quick", action="store_true")
    parser.add_argument("--only", nargs="+", metavar="SCENARIO", help="run only these scenarios")
    args = parser.parse_args()
    for row in measure(args.binary.resolve(), args.quick, args.only):
        print(json.dumps(row), flush=True)
