"""Shim: `lint` lives in the stilra-dev binary (tools/dev); scripts/dev calls it until part B."""

import os
import sys

COMMAND = ["cargo", "run", "-q", "--locked", "-p", "stilra-dev", "--", "lint"]

os.execvp("cargo", [*COMMAND, *sys.argv[1:]])
