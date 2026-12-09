"""Run Clippy on the crates this branch affects; the whole workspace when it cannot tell."""

import subprocess
import sys

from scope import affected_set


def main():
    crates = affected_set()

    if crates is not None and not crates:
        print("clippy: no affected crates")
        return 0

    scope = (
        ["--workspace"]
        if crates is None
        else [argument for name in sorted(crates) for argument in ("-p", name)]
    )
    command = ["cargo", "clippy", "--quiet", "--locked", "--profile", "flow", *scope]

    return subprocess.run([*command, "--all-targets", "--", "-D", "warnings"]).returncode


if __name__ == "__main__":
    sys.exit(main())
