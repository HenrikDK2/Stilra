"""Measure a held drag against the fake KMS clock without frame readback."""

import os
import subprocess
import time
from collections import defaultdict
from contextlib import contextmanager
from pathlib import Path

from visuals import outline


REFRESH_NS = 1_000_000_000 // 120
MOTION_NS = REFRESH_NS // 4
MOTIONS = 288
OUTPUT_PIXELS = 5120 * 1440


@contextmanager
def pointer_input(desktop):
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

        try:
            yield send
        finally:
            pointer.stdin.close()
            assert pointer.wait(timeout=5) == 0


@contextmanager
def held_drag(desktop, button, start, *, modifier=True):
    with pointer_input(desktop) as send:
        x, y = start

        if modifier:
            send(f"drag {button} {x} {y}")
        else:
            send(f"move {x} {y}")
            send(f"button {button} down")

        try:
            yield send
        finally:
            send(f"button {button} up")


@contextmanager
def pause_recording(desktop):
    pause = Path(desktop.env["WM_TEST_ANIMATION_FRAMES_PAUSE"])
    pause.touch()

    try:
        yield
    finally:
        pause.unlink()


def pointer_drag(desktop, button, start, positions, changes, *, cursor=()):
    timings = []

    with held_drag(desktop, button, start) as send:
        if cursor:
            from pointer_feedback import assert_cursor

            assert_cursor(desktop, *start, *cursor)

        for x, y in positions:
            sent = send(f"move {x} {y}")
            outline(desktop, f"{button} drag did not update window geometry", changes)
            timings.append((time.monotonic_ns() - sent) / 1e6)

    return timings


def sample_scheduler(tasks, samples):
    for task in tasks.iterdir():
        before = time.monotonic_ns()

        try:
            _, wait, slices = map(int, (task / "schedstat").read_bytes().split())
        except (OSError, ValueError):
            continue

        samples[task.name].append((before, time.monotonic_ns(), wait, slices))


def drag_cadence(desktop, send, center):
    timer = os.timerfd_create(time.CLOCK_MONOTONIC)
    x, y = center
    pid = desktop.compositor_pid
    tasks = Path(f"/proc/{pid}/task")
    samples = defaultdict(list)

    try:
        # Model a 480 Hz input source. Sample after the grab reaches steady speed.
        started = time.monotonic_ns()
        sample_scheduler(tasks, samples)
        os.timerfd_settime_ns(timer, initial=MOTION_NS, interval=MOTION_NS)
        motion = 0

        while motion < MOTIONS:
            motion += int.from_bytes(os.read(timer, 8), "little")
            sample_scheduler(tasks, samples)
            phase = motion % 96
            offset = 48 - abs(phase - 48)
            send(f"move {x + offset * 4 + motion // 6} {y + motion % 8}")

        end = time.monotonic_ns()
        sample_scheduler(tasks, samples)
        return (started + 12 * REFRESH_NS, end - REFRESH_NS), samples
    finally:
        os.close(timer)


def percentile(samples, rank):
    return sorted(samples)[(len(samples) * rank + 99) // 100 - 1]


def starvation_windows(samples):
    for (before, _, old_wait, old_slices), (_, after, wait, slices) in zip(samples, samples[1:]):
        elapsed = wait - old_wait

        # A single dispatch bounds the end of one contiguous run-queue wait.
        # Count only deadlines inside the part of that wait guaranteed by both reads.
        if slices == old_slices + 1 and elapsed > REFRESH_NS and after - elapsed < before:
            yield after - elapsed, before


def attribute_gaps(presents, start, end, samples):
    # Mesa software rendering can leave the compositor waiting on a worker.
    windows = [window for thread in samples.values() for window in starvation_windows(thread)]
    host_starved = 0
    gaps = []

    for left, right in zip(presents, presents[1:]):
        if right < start or left >= end:
            continue

        gap = right - left
        periods = (gap + REFRESH_NS // 2) // REFRESH_NS
        credited = 0

        for offset in range(1, periods):
            # The fake clock reports microsecond timestamps. Round the gap to
            # grid intervals and keep their timestamps on the nanosecond grid.
            deadline = left + offset * REFRESH_NS

            # A missed vblank counts once, even if several threads were starved.
            if start <= deadline < end and any(lo <= deadline < hi for lo, hi in windows):
                credited += 1

        host_starved += credited

        if start <= left and right < end:
            gaps.append(gap - credited * REFRESH_NS)

    return host_starved, gaps


def check_drag_cadence(desktop):
    start, end = desktop.drag_interval
    trace = Path(desktop.env["WM_TEST_KMS_TRACE"]).read_text().splitlines()
    keys = ("compose-ns", "gpu-compose-ns", "gpu-damage-px", "present_kernel_ns")
    series = {key: [] for key in keys}
    all_presents = []

    for row in trace:
        timestamp, key, value = row.split(maxsplit=2)

        if key == "present_kernel_ns":
            timestamp = value
            all_presents.append(int(value))

        if key in series and start <= int(timestamp) < end:
            series[key].append(int(value))

    submit, fence, damage, presents = series.values()
    gaps = [right - left for left, right in zip(presents, presents[1:])]
    host_starved, adjusted_gaps = attribute_gaps(all_presents, start, end, desktop.drag_schedstat)
    expected = (end - start) // REFRESH_NS
    assert submit and fence and damage and gaps, "missing drag trace samples"
    print(
        f"Vulkan drag {len(presents)}/{expected} vblanks, {host_starved} host starved, "
        f"submit p50/p99 {percentile(submit, 50) / 1e6:.3f}/{percentile(submit, 99) / 1e6:.3f} ms, "
        f"fence p50/p99 {percentile(fence, 50) / 1e6:.3f}/{percentile(fence, 99) / 1e6:.3f} ms, "
        f"flip gap p50/p99 {percentile(gaps, 50) / 1e6:.3f}/{percentile(gaps, 99) / 1e6:.3f} ms, "
        f"median damage {percentile(damage, 50)} px",
        flush=True,
    )
    assert percentile(damage, 50) < OUTPUT_PIXELS // 2, "stale targets spread full-output damage"
    assert len(presents) >= (expected - host_starved) * 0.95, "drag missed more than 5% of vblanks"
    assert len(fence) >= len(presents) - 1, "missing drag fence samples"
    assert percentile(submit, 95) < 6_000_000
    assert percentile(fence, 95) < 6_000_000
    assert percentile(adjusted_gaps, 95) < REFRESH_NS * 1.5
