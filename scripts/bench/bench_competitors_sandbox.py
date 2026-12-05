"""Run one competitor measurement in a bubblewrap sandbox with private namespaces."""

import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile

from bench_competitors_measure import RELEASE
from bench_competitors_proc import binary
from bench_competitors_setup import CASE_HYPRLAND, CASE_KWIN, CASE_WM, RENDER_NODE, SWAY_CASES

SCRIPTS = Path(__file__).resolve().parent
ENTRY_SCRIPT = SCRIPTS / "bench-competitors"
WORKER_TIMEOUT_SECONDS = 40
SYSTEM_PATHS = ("/run/opengl-driver", "/run/current-system/sw", "/bin/sh")
KWIN_SYSTEM_BINARY = Path("/run/current-system/sw/bin/kwin_wayland")
RENDERER_LOG_MARKERS = ("gl renderer", "vulkan device:", "pixman renderer", "direct scan-out")
MAX_RENDERER_LOG_LINES = 10
ERROR_TAIL_CHARS = 2500
SESSION_BUS_CONFIG = (
    "<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen>"
    '<policy context="default"><allow send_destination="*"/><allow own="*"/>'
    '<allow receive_sender="*"/></policy></busconfig>'
)
EXTERNAL_COMPOSITORS = {CASE_KWIN: "kwin_wayland", CASE_HYPRLAND: "Hyprland"}
RENDER_NODE_CASES = (*SWAY_CASES[1:], CASE_KWIN, CASE_HYPRLAND)
SWAY_DISABLE_SCANOUT = "WLR_SCENE_DISABLE_DIRECT_SCANOUT"


def worker_files():
    """Entry script and modules the worker imports; the sandbox binds only these."""
    return [
        ENTRY_SCRIPT,
        SCRIPTS / "bench_paths.py",
        SCRIPTS / "bench_stats.py",
        SCRIPTS.parent / "lib/bench_slot.py",
        *sorted(SCRIPTS.glob("bench_competitors_*.py")),
    ]


def compositor_executable(case):
    if case == CASE_WM:
        return str(RELEASE / "wm")

    if case == CASE_KWIN and KWIN_SYSTEM_BINARY.exists():
        return str(KWIN_SYSTEM_BINARY.resolve())

    return binary(EXTERNAL_COMPOSITORS.get(case, "sway"))


def sandbox_command(case, tmp):
    """Bind only required system files. Hide host buses, home, X sockets and devices."""
    command = [
        binary("bwrap"),
        "--unshare-all",
        "--die-with-parent",
        "--new-session",
        "--ro-bind",
        "/nix/store",
        "/nix/store",
        "--ro-bind",
        "/etc",
        "/etc",
        "--ro-bind",
        "/sys",
        "/sys",
        "--dev",
        "/dev",
        "--proc",
        "/proc",
        "--tmpfs",
        "/tmp",
        "--bind",
        tmp,
        tmp,
        "--ro-bind",
        RELEASE,
        RELEASE,
    ]

    for path in (*worker_files(), *SYSTEM_PATHS):
        command += ["--ro-bind", path, path]

    if case in RENDER_NODE_CASES:
        command += ["--dev-bind", RENDER_NODE, RENDER_NODE]

    return command


def sandbox_environment(tmp):
    environment = dict(
        PATH=os.environ["PATH"],
        HOME=tmp,
        XDG_RUNTIME_DIR=tmp,
        HOST_MOUNT_NS=os.readlink("/proc/self/ns/mnt"),
        QT_QPA_PLATFORM="offscreen",
        LANG="C",
        XDG_CONFIG_HOME=tmp,
        # wm alone: no wm-portal process skews the comparison.
        WM_PORTAL="",
        WM_TEST_COMPANIONS="off",
        WM_TEST_SHARE_DIRECT="allow",
    )

    if os.environ.get(SWAY_DISABLE_SCANOUT) == "1":
        environment[SWAY_DISABLE_SCANOUT] = "1"

    return environment


def renderer_log_lines(log):
    matches = [
        text
        for text in log.splitlines()
        if any(mark in text.lower() for mark in RENDERER_LOG_MARKERS)
    ]
    return matches[:MAX_RENDERER_LOG_LINES]


def run(case, size, fullscreen=False):
    """Run the worker for `case` in the sandbox and return its result row."""
    exe = compositor_executable(case)

    with tempfile.TemporaryDirectory(prefix="wc-") as tmp:
        root = Path(tmp)
        bus = root / "bus.conf"
        bus.write_text(SESSION_BUS_CONFIG)
        python = str(Path(sys.executable).resolve())
        command = sandbox_command(case, tmp)
        command += [
            binary("dbus-run-session"),
            f"--config-file={bus}",
            "--",
            python,
            ENTRY_SCRIPT,
            "--worker",
            case,
            size,
            exe,
            tmp,
            str(int(fullscreen)),
        ]
        completed = sp.run(
            command,
            env=sandbox_environment(tmp),
            stdin=sp.DEVNULL,
            stdout=sp.PIPE,
            stderr=sp.PIPE,
            text=True,
            timeout=WORKER_TIMEOUT_SECONDS,
        )
        log_path = root / "log"
        log = log_path.read_text(errors="replace") if log_path.exists() else ""

        if completed.returncode:
            raise RuntimeError((log + completed.stderr)[-ERROR_TAIL_CHARS:])

        row = json.loads(completed.stdout)
        row["renderer_log"] = renderer_log_lines(log)
        row["content_hashes"] = sorted({s for s in log.splitlines() if s.startswith("content ")})
        return row
