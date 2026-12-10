"""Run the built `stilra-dev` tool (tools/dev). Temporary bridge until lint.py itself is ported."""

import json
from pathlib import Path
import subprocess
import tempfile

BINARY = Path(".target/debug/stilra-dev")


def build():
    subprocess.run(["cargo", "build", "--quiet", "--locked", "-p", "stilra-dev"], check=True)

    return BINARY


def run(*args):
    """Run a subcommand with inherited output; CalledProcessError on a non-zero exit."""
    subprocess.run([str(build()), *args], check=True)


def crate_references(quiet=False):
    """Run check-crates; return {included file: [crates reading it]}."""
    with tempfile.TemporaryDirectory() as directory:
        target = Path(directory) / "references.json"
        output = subprocess.DEVNULL if quiet else None
        subprocess.run(
            [str(build()), "check-crates", "--references", str(target)],
            check=True,
            stdout=output,
        )

        return json.loads(target.read_text())
