"""Wallpaper crossfade frame-time workload, parsed from the client's protocol log."""

import os
import re
import signal
import subprocess as sp

import bench_session as bench
from bench_session import CLOCK, WARMUP, receive, session
from desktop_core import scenario

SLIDE_COUNT = 2
SLIDE_SEED_BASE = 29
OVERALL_DEADLINE_NS = 120_000_000_000
TIMESTAMP_PATTERN = r"\[\s*([\d.]+)\]"
FRAME_REQUEST_PATTERN = r"\.frame\((?:new id )?wl_callback[#@](\d+)"


def write_slides(s, folder):
    """Create the slide images the wallpaper client cycles through."""
    folder.mkdir()

    for index in range(SLIDE_COUNT):
        image = folder / f"{index}.ppm"

        if os.environ.get("WM_BENCH_WALLPAPER") != "synthetic-solid":
            seed = str(SLIDE_SEED_BASE + index)
            sp.run([s.bench, "wallpaper", bench.SIZE, seed, image], check=True)
            continue

        image.write_bytes(b"P6\n1 1\n255\n" + bytes([index * 140, 50, 80]))


def transition_frame_samples(client, count):
    """Microseconds from each frame callback `done` to the following commit."""
    samples = []
    callback = None
    start = None
    deadline = CLOCK() + OVERALL_DEADLINE_NS

    while len(samples) < count:
        remaining = (deadline - CLOCK()) / 1e9

        if remaining <= 0:
            raise TimeoutError("wallpaper transition did not produce enough frames")

        line = receive(client, timeout=min(remaining, bench.TIMEOUT))
        match = re.match(TIMESTAMP_PATTERN, line)

        if not match:
            continue

        stamp = float(match[1])
        request = re.search(FRAME_REQUEST_PATTERN, line)

        if request:
            callback = request[1]

        if callback and re.search(rf"wl_callback[#@]{callback}\.done", line):
            start = stamp

        if start is not None and ".commit()" in line:
            samples.append(round((stamp - start) * 1e6))
            start = None

    return samples


@scenario
def wallpaper(n):
    with session(wallpaper=False) as s:
        folder = s.path / "slides"
        write_slides(s, folder)
        client = s.process(
            [
                "env",
                "WAYLAND_DEBUG=client",
                s.bench.with_name("wallpaper"),
                "-i",
                folder,
                "--order",
                "sorted",
                "--interval",
                "10ms",
                "--duration",
                "60s",
                "--transition",
                "fade",
            ],
            stderr=sp.STDOUT,
            stdout=sp.PIPE,
        )
        samples = transition_frame_samples(client, n + WARMUP)
        client.send_signal(signal.SIGTERM)
        client.wait(timeout=bench.TIMEOUT)
        s.finish()

    return {"Wallpaper transition frame": samples[WARMUP:]}
