"""Pointer-only comparison for the private multiwindow workload."""

import itertools
import os
import subprocess as sp
import sys
import time


def targets(frame, snapshot, firefox_ids):
    rectangles = {}
    for raw in frame.read_text().splitlines():
        row = raw.split()
        if row[0] == "window":
            rectangles[int(row[1])] = list(map(int, row[3:7]))
    chosen = {}
    for ident, app in snapshot["visible"].items():
        if app in firefox_ids:
            app = "firefox"
        if app in ("firefox", "foot") and app not in chosen:
            x, y, w, h = rectangles[ident]
            # The image viewer can cover the centre of a tile.
            chosen[app] = (ident, x + 4 * w // 5, y + h // 2)
    return chosen["firefox"], chosen["foot"]


def move(pointer, target, offset=0):
    _, x, y = target
    print("move", x + offset, y, file=pointer.stdin, flush=True)
    return int(pointer.stdout.readline())


def motion(pointer, first, second, emit):
    ticks = []
    start = time.monotonic()
    for i in range(600):
        deadline = start + i / 60
        time.sleep(max(0, deadline - time.monotonic()))
        dest = second if (i // 6) % 2 == 0 else first
        ticks.append(move(pointer, dest, i % 6 - 3))
    time.sleep(max(0, start + 10 - time.monotonic()))
    gaps = sorted((r - l) / 1e6 for l, r in itertools.pairwise(ticks))
    emit(
        moves=len(ticks),
        span_s=(ticks[-1] - ticks[0]) / 1e9,
        gap_p95_ms=gaps[569],
        gap_max_ms=gaps[-1],
    )


def run(frame, scene, wait, phase, emit, firefox_ids):
    os.environ["WM_BENCH_SIZE"] = "1920x1080"
    with sp.Popen(
        ["wm-bench", "pointer"], stdin=sp.PIPE, stdout=sp.PIPE, text=True, bufsize=1
    ) as pointer:
        if pointer.stdout.readline().strip() != "ready":
            raise RuntimeError("virtual pointer unavailable")
        first, second = targets(frame, scene(), firefox_ids)
        emit(firefox=first, foot=second)

        def prime(target):
            move(pointer, target)
            wait(lambda s: s["focus"] == target[0])
            time.sleep(0.8)

        prime(second)
        prime(first)
        phase("idle", lambda: time.sleep(10))
        for label, a, b in [
            ("firefox", first, first),
            ("cross", first, second),
            ("foot", second, second),
            ("reverse", second, first),
        ]:
            prime(a)
            print("BEGIN", label, file=sys.stderr, flush=True)
            phase(label, lambda a=a, b=b: motion(pointer, a, b, emit))
            print("END", label, file=sys.stderr, flush=True)
            if scene()["focus"] != a[0]:
                raise RuntimeError("unexpected final focus")
            time.sleep(1)
