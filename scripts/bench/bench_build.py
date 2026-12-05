"""Build the release binaries once and snapshot them for a benchmark report."""

from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import shutil
import subprocess as sp

SNAPSHOT_BINARIES = ("wm", "wm-bench", "wallpaper")
FLOW_CLIENT = "examples/flow-client"
HASHED_BINARIES = (*SNAPSHOT_BINARIES, FLOW_CLIENT)


def command(*args):
    """Run a command and return its stripped standard output."""
    return sp.check_output(args, text=True).strip()


def cargo_target_directory():
    """Return the workspace cargo target directory."""
    metadata = json.loads(command("cargo", "metadata", "--format-version", "1", "--no-deps"))
    return Path(metadata["target_directory"])


def git_revision():
    """Return the HEAD revision, marked when the tree has uncommitted changes."""
    try:
        revision = command("git", "rev-parse", "--verify", "--quiet", "HEAD")

        if command("git", "status", "--porcelain"):
            revision += " (uncommitted)"
    except sp.CalledProcessError:
        revision = "uncommitted"

    return revision


@dataclass
class Snapshot:
    """Copies of the release binaries, immune to rebuilds during the run."""

    directory: Path

    @property
    def wm_bench(self):
        return self.directory / "wm-bench"

    def binary_hashes(self):
        """Map each measured binary to its SHA-256 digest."""
        return {
            name: hashlib.sha256((self.directory / name).read_bytes()).hexdigest()
            for name in HASHED_BINARIES
        }


def build_snapshot(out, *, input_trace=False):
    """Build the workspace in release mode and copy the binaries below `out/release`."""
    sp.run(
        [
            "cargo",
            "build",
            "--locked",
            "--release",
            "--workspace",
            "--bins",
            *(["--features", "wm/input-trace"] if input_trace else []),
            "--example",
            "flow-client",
        ],
        check=True,
    )
    release = cargo_target_directory() / "release"
    snapshot = Snapshot(out / "release")
    snapshot.directory.mkdir()

    for name in SNAPSHOT_BINARIES:
        shutil.copy2(release / name, snapshot.directory / name)

    (snapshot.directory / "examples").mkdir()
    shutil.copy2(release / FLOW_CLIENT, snapshot.directory / FLOW_CLIENT)

    return snapshot
