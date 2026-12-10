"""Run the built `stilra-dev` tool (tools/dev). Temporary bridge until lint.py itself is ported."""

import json
from pathlib import Path
import subprocess
import tempfile

BINARY = Path(".target/debug/stilra-dev")


_built = False


def build():
    global _built

    if not _built:
        subprocess.run(["cargo", "build", "--quiet", "--locked", "-p", "stilra-dev"], check=True)
        _built = True

    return BINARY


def metadata():
    return json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"]
        )
    )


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
