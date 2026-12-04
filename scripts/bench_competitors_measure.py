"""Measure one compositor inside the sandbox: frames, idle cost, memory and key latency."""

from contextlib import ExitStack
from dataclasses import asdict, dataclass
import os
from pathlib import Path
import subprocess as sp
import time

from bench_competitors_proc import CLOCK, counters, line, pss, quantiles
from bench_competitors_setup import (
    CASE_KWIN,
    compositor_args,
    select_sway_renderer,
    wait_for_socket,
)

RELEASE = Path(__file__).resolve().parents[1] / "target/release"
WALLPAPER_SEED = "29"
WARMUP_COMMITS = 10
MEASURED_COMMITS = 121
IDLE_WINDOW_SECONDS = 1
SETTLE_SECONDS = 0.3
KEY_SAMPLES = 100
FULLSCREEN_KEY = "Super+f\n"
GRAPHICS_FDINFO_PREFIXES = ("drm-driver:", "drm-engine-gfx:")


@dataclass
class Measurement:
    """Everything one worker run reports, in the order of the JSON row.

    CPU values are milliseconds per second, wakeups are voluntary switches per second.
    """

    graphics: list
    startup: float
    latency: list
    hz: float
    peak_rss_kib: int
    cpu: float
    idle: float
    wake: float
    empty: int
    mapped: int
    mapped_wake: float
    key: list | None


class ProcessGroup:
    """Spawns processes that are killed when the enclosing ExitStack unwinds."""

    def __init__(self, stack):
        self.stack = stack

    def spawn(self, command, **kwargs):
        process = sp.Popen(command, **kwargs)

        def stop():
            if process.poll() is None:
                process.kill()

            process.wait()

        self.stack.callback(stop)

        return process


def commit_timestamp(surface):
    """Wait for the next commit line of the surface client and return its timestamp."""
    return int(line(surface, "commit ").split()[1])


def start_wallpaper(processes, env, log, root, size):
    """Paint a seeded photo wallpaper and wait until its buffer is attached."""
    image = root / "desktop.ppm"
    sp.run([RELEASE / "wm-bench", "wallpaper", size, WALLPAPER_SEED, image], check=True, stderr=log)
    wallpaper = processes.spawn(
        [RELEASE / "wallpaper", "-i", image],
        env=dict(env, WAYLAND_DEBUG="client"),
        stdout=log,
        stderr=sp.PIPE,
        text=True,
    )

    for message in wallpaper.stderr:
        if ".attach(wl_buffer" in message:
            return

    raise RuntimeError("wallpaper exited before attaching its buffer")


def measure_commit_pacing(surface, server_pid):
    """Return (frame rate, CPU ms per second, commit interval p50/p99 in ms)."""
    for _ in range(WARMUP_COMMITS):
        commit_timestamp(surface)

    cpu_before = counters(server_pid).cpu_ns
    stamps = [commit_timestamp(surface) for _ in range(MEASURED_COMMITS)]
    cpu_after = counters(server_pid).cpu_ns
    duration = stamps[-1] - stamps[0]
    intervals_ms = [(later - earlier) / 1e6 for earlier, later in zip(stamps, stamps[1:])]
    frame_rate = (MEASURED_COMMITS - 1) * 1e9 / duration
    cpu_ms_per_second = (cpu_after - cpu_before) * 1000 / duration

    return frame_rate, cpu_ms_per_second, quantiles(intervals_ms)


def measure_wakeups_and_cpu(server_pid):
    """Return (CPU ms per second, voluntary switches per second) over an idle window."""
    before = counters(server_pid)
    start = CLOCK()
    time.sleep(IDLE_WINDOW_SECONDS)
    after = counters(server_pid)
    elapsed = CLOCK() - start
    cpu = (after.cpu_ns - before.cpu_ns) * 1000 / elapsed
    wakeups = (after.voluntary_switches - before.voluntary_switches) * 1e9 / elapsed

    return cpu, wakeups


def measure_mapped_wakeups(server_pid):
    before = counters(server_pid).voluntary_switches
    start = CLOCK()
    time.sleep(IDLE_WINDOW_SECONDS)
    after = counters(server_pid).voluntary_switches

    return (after - before) * 1e9 / (CLOCK() - start)


def measure_key_latency(keyboard, static):
    """Round-trip latency in ms for key events typed into the keyboard client."""
    latencies = []

    for _ in range(KEY_SAMPLES):
        keyboard.stdin.write("a\n")
        keyboard.stdin.flush()
        sent = int(keyboard.stdout.readline())
        received = int(line(static, "key ").split()[1])
        latencies.append((received - sent) / 1e6)

    return latencies


def toggle_fullscreen(keyboard, has_keyboard):
    """Send the fullscreen shortcut through the private keyboard and wait for its ack."""
    if not has_keyboard:
        raise RuntimeError("fullscreen measurement requires the private keyboard")

    keyboard.stdin.write(FULLSCREEN_KEY)
    keyboard.stdin.flush()
    keyboard.stdout.readline()


def peak_rss_kib(server_pid):
    """Peak resident set size (VmHWM) of the compositor in KiB."""
    status = Path(f"/proc/{server_pid}/status").read_text().splitlines()
    return next(int(row.split()[1]) for row in status if row.startswith("VmHWM:"))


def graphics_counters(server_pid):
    """KWin's DRM fdinfo lines identifying the driver and graphics engine usage."""
    lines = []

    for descriptor in Path(f"/proc/{server_pid}/fdinfo").iterdir():
        for text in descriptor.read_text().splitlines():
            if text.startswith(GRAPHICS_FDINFO_PREFIXES):
                lines.append(text)

    return sorted(set(lines))


def measure(case, size, exe, root, fullscreen=False):
    """Start `case`, drive the benchmark clients and return the measurements."""
    args = compositor_args(case, size, exe, root)
    select_sway_renderer(case)

    with ExitStack() as stack:
        processes = ProcessGroup(stack)
        log = stack.enter_context((root / "log").open("w"))
        start = CLOCK()
        server = processes.spawn(args, stdout=log, stderr=log)
        socket_name = wait_for_socket(server, root)
        env = dict(os.environ, WAYLAND_DISPLAY=socket_name, WM_BENCH_SIZE=size)

        def client(*client_args, **kwargs):
            command = [RELEASE / "wm-bench", *client_args]
            return processes.spawn(
                command, env=env, stdout=sp.PIPE, stderr=log, text=True, **kwargs
            )

        start_wallpaper(processes, env, log, root, size)
        keyboard = client("stream", stdin=sp.PIPE)
        has_keyboard = keyboard.stdout.readline().strip() == "ready"
        surface = client("surface", "commits")
        commit_timestamp(surface)
        first_commit = commit_timestamp(surface)
        startup = (first_commit - start) / 1e6

        if fullscreen:
            toggle_fullscreen(keyboard, has_keyboard)

        frame_rate, commit_cpu, latency = measure_commit_pacing(surface, server.pid)
        surface.kill()
        surface.wait()
        time.sleep(SETTLE_SECONDS)
        empty = pss(server.pid)
        idle_cpu, idle_wakeups = measure_wakeups_and_cpu(server.pid)
        static = client("surface", "ready-keys")
        line(static, "shown")
        mapped_wakeups = measure_mapped_wakeups(server.pid)
        mapped = pss(server.pid)
        keys = measure_key_latency(keyboard, static) if has_keyboard else []
        graphics = graphics_counters(server.pid) if case == CASE_KWIN else []
        return asdict(
            Measurement(
                graphics=graphics,
                startup=startup,
                latency=latency,
                hz=frame_rate,
                peak_rss_kib=peak_rss_kib(server.pid),
                cpu=commit_cpu,
                idle=idle_cpu,
                wake=idle_wakeups,
                empty=empty,
                mapped=mapped,
                mapped_wake=mapped_wakeups,
                key=quantiles(keys) if keys else None,
            )
        )
