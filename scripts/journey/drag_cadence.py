"""Measure a held drag against the fake KMS clock without frame readback."""

import os
import subprocess
import time
from contextlib import contextmanager
from pathlib import Path

from visuals import outline


REFRESH_NS = 1_000_000_000 // 120
MOTION_NS = REFRESH_NS // 4
MOTIONS = 288
OUTPUT_PIXELS = 5120 * 1440


@contextmanager
def held_drag(desktop, button, start):
    with subprocess.Popen(
        ["wm-bench", "pointer"],
        env=desktop.env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    ) as pointer:
        assert pointer.stdout.readline().strip() == "ready"

        def send(command):
            pointer.stdin.write(command + "\n")
            pointer.stdin.flush()

            return int(pointer.stdout.readline())

        x, y = start
        send(f"drag {button} {x} {y}")

        try:
            yield send
        finally:
            send(f"button {button} up")
            pointer.stdin.close()
            assert pointer.wait(timeout=5) == 0


@contextmanager
def pause_recording(desktop):
    pause = Path(desktop.env["WM_TEST_ANIMATION_FRAMES_PAUSE"])
    pause.touch()

    try:
        yield
    finally:
        pause.unlink()


def pointer_drag(desktop, button, start, positions, changes):
    timings = []

    with held_drag(desktop, button, start) as send:
        for x, y in positions:
            sent = send(f"move {x} {y}")
            outline(desktop, f"{button} drag did not update window geometry", changes)
            timings.append((time.monotonic_ns() - sent) / 1e6)

    return timings


def drag_cadence(send, center):
    timer = os.timerfd_create(time.CLOCK_MONOTONIC)
    x, y = center

    try:
        # Model a 480 Hz input source. Sample after the grab reaches steady speed.
        started = time.monotonic_ns()
        os.timerfd_settime_ns(timer, initial=MOTION_NS, interval=MOTION_NS)
        motion = 0

        while motion < MOTIONS:
            motion += int.from_bytes(os.read(timer, 8), "little")
            phase = motion % 96
            offset = 48 - abs(phase - 48)
            send(f"move {x + offset * 4 + motion // 6} {y + motion % 8}")

        return started + 12 * REFRESH_NS, time.monotonic_ns() - REFRESH_NS
    finally:
        os.close(timer)


def percentile(samples, rank):
    return sorted(samples)[(len(samples) * rank + 99) // 100 - 1]


def check_drag_cadence(desktop):
    start, end = desktop.drag_interval
    trace = Path(desktop.env["WM_TEST_KMS_TRACE"]).read_text().splitlines()
    keys = ("compose-ns", "gpu-compose-ns", "gpu-damage-px", "present_kernel_ns")
    series = {key: [] for key in keys}

    for row in trace:
        timestamp, key, value = row.split(maxsplit=2)

        if key == "present_kernel_ns":
            timestamp = value

        if key in series and start <= int(timestamp) < end:
            series[key].append(int(value))

    submit, fence, damage, presents = series.values()
    gaps = [right - left for left, right in zip(presents, presents[1:])]
    expected = (end - start) // REFRESH_NS
    assert submit and fence and damage and gaps, "missing drag trace samples"
    print(
        f"Vulkan drag {len(presents)}/{expected} vblanks, "
        f"submit p50/p99 {percentile(submit, 50) / 1e6:.3f}/{percentile(submit, 99) / 1e6:.3f} ms, "
        f"fence p50/p99 {percentile(fence, 50) / 1e6:.3f}/{percentile(fence, 99) / 1e6:.3f} ms, "
        f"flip gap p50/p99 {percentile(gaps, 50) / 1e6:.3f}/{percentile(gaps, 99) / 1e6:.3f} ms, "
        f"median damage {percentile(damage, 50)} px",
        flush=True,
    )
    assert percentile(damage, 50) < OUTPUT_PIXELS // 2, "stale targets spread full-output damage"
    assert len(presents) >= expected * 0.95, "drag missed more than 5% of vblanks"
    assert len(fence) >= len(presents) - 1, "missing drag fence samples"
    assert percentile(submit, 95) < 6_000_000
    assert percentile(fence, 95) < 6_000_000
    assert percentile(gaps, 95) < REFRESH_NS * 1.5
