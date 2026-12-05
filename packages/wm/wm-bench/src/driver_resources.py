"""Startup, idle and active resource measurement of the compositor."""

import os
import re
import subprocess as sp
import time

from bench_session import WORKERS, descendants, receive, session, stats, window

STARTUP_SAMPLES = 20
IDLE_WINDOW_SECONDS = 30
ACTIVE_FRAMES = "512 frames"
ACTIVE_TIMEOUT_SECONDS = 12
FRAME_REQUEST_PATTERN = r"\.frame\(new id wl_callback[#@](\d+)"


def wait_for_first_presentation(client):
    """Block until the terminal client receives its first frame-callback `done`."""
    callback = None

    while True:
        message = receive(client)
        requested = re.search(FRAME_REQUEST_PATTERN, message)

        if requested and callback is None:
            callback = requested[1]

        if callback and re.search(rf"wl_callback[#@]{callback}\.done", message):
            return


def resources():
    """Startup times, idle and active counter windows, and artifact sizes."""
    starts = []

    for _ in range(STARTUP_SAMPLES):
        with session() as s:
            starts.append(s.startup_ns)
            s.finish()

    with session() as s:
        # No anchor or resize: wait for foot to receive its first presentation callback.
        client = s.process(
            ["env", "WAYLAND_DEBUG=client", s.path / "terminal"],
            stdout=sp.PIPE,
            stderr=sp.STDOUT,
        )
        wait_for_first_presentation(client)
        foot = client.pid
        groups = {
            "wm": [s.wm.pid],
            f"foot+child ({foot})": [foot, *descendants(foot)],
            "bench clients": [s.keyboard.pid, os.getpid()],
        }
        s.mark("measured")
        idle = window(groups, lambda: time.sleep(IDLE_WINDOW_SECONDS))
        s.mark("client-start")
        workers = s.workers()
        load = s.surface(True, progress=True)
        groups["bench clients"] += [p.pid for p in [load, *workers]]

        def animate():
            load.stdin.write(b"start\n")
            receive(load, ACTIVE_FRAMES, timeout=ACTIVE_TIMEOUT_SECONDS)

        s.mark("measured")
        active = window(groups, animate)
        s.finish()
        artifact_sizes = {
            name: s.bench.with_name(name).stat().st_size for name in ("wm", "wm-bench")
        }
        return dict(
            startup_ns=stats(starts),
            first_start_ns=starts[0],
            idle=idle,
            active=active,
            clock_ticks_per_second=os.sysconf("SC_CLK_TCK"),
            workers=WORKERS,
            animated_surfaces=1,
            artifact_bytes=artifact_sizes,
        )
