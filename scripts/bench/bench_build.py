"""Build the release binaries once and snapshot them for a benchmark report."""

from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess as sp

from bench_deadline import phase
from bench_paths import BENCH_PROFILE, PROFILE_ARGS

SNAPSHOT_BINARIES = ("wm", "wm-bench", "wallpaper")
FLOW_CLIENT = "examples/flow-client"
PORTAL_FRONTEND = "examples/portal-frontend"
WALLPAPER_KERNELS = "examples/wallpaper-kernels"
MPRIS_EVENTS = "examples/mpris-events"
COMPONENT_CLIENTS = {
    "editor_frames": "screenshot",
    "calibrate_frames": "wm-calibrate",
    "osd_frames": "osd",
    "lock_frames": "lock",
}
HASHED_BINARIES = (*SNAPSHOT_BINARIES, FLOW_CLIENT)
STARTUP_BINARIES = (
    "files",
    "wm-calibrate",
    "osd",
    "panel",
    "screenshot",
    "stilra-session",
    "stilra-seek",
    "stilra-greeter",
    "wm-portal",
    "stilra-polkit",
    "lock",
    "stilra-notify",
)
COMPANIONS = {
    "capture": ("wm-portal", "screenshot"),
    "churn": ("files",),
    "energy-idle": (
        "files",
        "panel",
        "stilra-notify",
        "lock",
        "osd",
        "screenshot",
        "stilra-greeter",
        "stilra-polkit",
        "wm-portal",
    ),
    "files": ("files",),
    "panel": ("panel",),
    "idle": ("panel", "wm-portal", "stilra-polkit", "stilra-session", "osd"),
    "startup": STARTUP_BINARIES,
}


def command(*args):
    """Run a command and return its stripped standard output."""
    return sp.check_output(args, text=True).strip()


def cargo_target_directory():
    """Return the workspace cargo target directory."""
    metadata = json.loads(command("cargo", "metadata", "--format-version", "1", "--no-deps"))
    return Path(metadata["target_directory"])


def snapshot_argument(parser):
    parser.add_argument(
        "--release-dir",
        type=Path,
        metavar="DIR",
        help="reuse a completed release build containing wm, wm-bench, wallpaper and flow-client",
    )


def git_revision():
    """Return the HEAD revision, marked when the tree has uncommitted changes."""
    if revision := os.environ.get("WM_BENCH_REVISION"):
        return revision

    try:
        revision = command("git", "rev-parse", "--verify", "--quiet", "HEAD")

        if command("git", "status", "--porcelain"):
            revision += " (uncommitted)"
    except FileNotFoundError:
        revision = "unknown"
    except sp.CalledProcessError:
        revision = "uncommitted"

    return revision


@dataclass
class Snapshot:
    """Copies of the release binaries, immune to rebuilds during the run."""

    directory: Path
    prebuilt: bool

    @property
    def wm_bench(self):
        return self.directory / "wm-bench"

    def revision(self):
        revision = git_revision()
        return f"{revision} (harness; prebuilt binaries)" if self.prebuilt else revision

    def binary_hashes(self):
        """Map each measured binary to its SHA-256 digest."""
        companions = dict.fromkeys(name for binaries in COMPANIONS.values() for name in binaries)

        return {
            name: binary_hash(self.directory / name)
            for name in (
                *HASHED_BINARIES,
                *companions,
                WALLPAPER_KERNELS,
                MPRIS_EVENTS,
                PORTAL_FRONTEND,
                *COMPONENT_CLIENTS.values(),
            )
            if (self.directory / name).is_file()
        }


def binary_hash(path):
    with path.open("rb") as binary:
        return hashlib.file_digest(binary, "sha256").hexdigest()


def build_release(input_trace, examples):
    sp.run(
        [
            "cargo",
            "build",
            "--locked",
            *PROFILE_ARGS,
            "--workspace",
            "--bins",
            *(["--features", "wm/input-trace"] if input_trace else []),
            "--example",
            "flow-client",
            *(["--example", "portal-frontend"] if PORTAL_FRONTEND in examples else []),
        ],
        check=True,
    )

    if WALLPAPER_KERNELS in examples:
        sp.run(
            [
                "cargo",
                "build",
                "--locked",
                *PROFILE_ARGS,
                "-p",
                "stilra-image",
                "--features",
                "slideshow",
                "--example",
                "wallpaper-kernels",
            ],
            check=True,
        )

    if MPRIS_EVENTS in examples:
        sp.run(
            [
                "cargo",
                "build",
                "--locked",
                *PROFILE_ARGS,
                "-p",
                "stilra-mpris",
                "--example",
                "mpris-events",
            ],
            check=True,
        )

    return cargo_target_directory() / BENCH_PROFILE


def build_snapshot(out, *, input_trace=False, release=None, area=None, only=None):
    """Build or reuse a release, then copy its binaries below `out/release`."""
    snapshot = Snapshot(out / "release", prebuilt=release is not None)
    examples = (PORTAL_FRONTEND,) if area == "capture" else ()
    clients = ()

    if area == "components":
        component_examples = (
            ("wallpaper_kernels", WALLPAPER_KERNELS),
            ("mpris_events", MPRIS_EVENTS),
        )
        examples = tuple(
            executable for name, executable in component_examples if not only or name in only
        )
        clients = tuple(
            executable for name, executable in COMPONENT_CLIENTS.items() if not only or name in only
        )

    if release is None:
        with phase("build"):
            release = build_release(input_trace, examples)

    snapshot.directory.mkdir()
    (snapshot.directory / "examples").mkdir()

    binaries = (*HASHED_BINARIES, *COMPANIONS.get(area, ()))

    for name in (*binaries, *examples, *clients):
        source = release / name

        if not source.is_file() or not os.access(source, os.X_OK):
            raise SystemExit(f"missing executable: {source}")

        shutil.copy2(source, snapshot.directory / name)

    return snapshot
