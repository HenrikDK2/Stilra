"""Fixed refresh key-to-flip workload and stage attribution."""

from bisect import bisect_left
import json
import os
import subprocess as sp
import sys
import time
from unittest.mock import patch

from bench_session import WARMUP, receive, session
from desktop_core import events
from desktop_zero_copy import FULLSCREEN_ENV, GPU_ENV, fixed_flips


def game_fixed_input(count, load=True, damage="full", mapped=False, gpu=False):
    """Split each virtual key response at the queue, client and fake scanout boundaries."""
    environment = dict(
        FULLSCREEN_ENV,
        WM_BENCH_KMS_FAKE="clock",
        WM_BENCH_BUFFER="gpu-game" if gpu else "shm",
        WM_BENCH_DAMAGE=damage,
        WM_BENCH_SHM_MAPPED=str(int(mapped)),
    )

    if gpu:
        environment.update(GPU_ENV)

    with patch.dict(os.environ, environment), session(trace=count + WARMUP) as s:
        if load:
            s.workers()

        client = s.process([s.bench, "surface", "key-frames", "fullscreen"], stdout=sp.PIPE)
        receive(client, "shown")
        presses = []
        commits = []
        receipts = []
        callbacks = []
        feedback = []
        render_done = []

        for _ in s.trials(count):
            presses.append(s.send("a"))
            stamps = dict(receive(client).split() for _ in range(2))
            receipts.append(int(stamps["received"]))
            commits.append(int(stamps["commit"]))
            marker, stamp, *presented = receive(client).split()

            if marker != "callback":
                raise ValueError(f"expected frame callback, got {marker}")

            callbacks.append(int(stamp))

            if gpu:
                flip, sequence, direct, done = map(int, presented)

                if not direct:
                    raise ValueError("GPU game did not present directly")

                if not done:
                    raise ValueError("GPU completion fence has no signal timestamp at feedback")

                render_done.append(done)
                feedback.append((flip, sequence))

            receive(client, "shown")

        end = time.monotonic_ns()
        trace = list(events(s))

    presses = presses[WARMUP:]
    flips = fixed_flips(trace, presses + [end])

    if gpu and [flip for flip, _ in feedback[WARMUP:]] != flips:
        raise ValueError("presentation feedback differs from fake KMS flips")

    if s.capture is not None:
        stamps = zip(commits[WARMUP:], flips, callbacks[WARMUP:], strict=True)
        rows = [
            {"commit_ns": commit, "flip_ns": flip, "callback_received_ns": callback}
            for commit, flip, callback in stamps
        ]

        if gpu:
            for row, done in zip(rows, render_done[WARMUP:], strict=True):
                row["gpu_done_ns"] = done

        path = s.capture.directory / "game-callback-delivery.json"
        path.write_text(json.dumps({"client_pid": client.pid, "samples": rows}) + "\n")

    period = 1_000_000_000 // 120
    missed = [
        (commit, flip - (flip - key - 1) // period * period)
        for key, commit, flip in zip(presses, commits[WARMUP:], flips)
        if flip - key > period
    ]
    ready = [(commit, grid) for commit, grid in missed if commit < grid]
    timers = [(int(arg), t) for t, name, arg in trace if name == "kms-repaint-deadline"]
    deadlines = [deadline for deadline, _ in timers]
    prepared = [t for t, name, _ in trace if name == "kms-ready"]
    armed = sum(
        bisect_left(deadlines, commit) < bisect_left(deadlines, grid) for commit, grid in ready
    )
    early_commits = sum(grid - commit > 1_000_000 for commit, grid in ready)
    print(
        f"missed next refresh {len(missed)}/{count}, "
        f"client commit after first missed vblank {len(missed) - len(ready)}, "
        f"timer targeting missed vblank {armed}, "
        f"commit over 1 ms before missed vblank {early_commits}",
        file=sys.stderr,
    )

    if prepared:
        available = sum(
            bisect_left(prepared, commit) < bisect_left(prepared, grid) for commit, grid in ready
        )
        print(f"wm ready at first missed vblank {available}/{len(missed)}", file=sys.stderr)

    for commit, grid in ready:
        index = bisect_left(deadlines, commit)

        if index < len(timers) and timers[index][0] < grid:
            deadline, dispatched = timers[index]
            print(
                f"missed repaint timer dispatched {(dispatched - deadline) / 1e6:.3f} ms after "
                f"deadline, {(grid - dispatched) / 1e6:.3f} ms before vblank",
                file=sys.stderr,
            )

    def matching(event, argument=None):
        stamps = [
            t
            for t, name, arg in trace
            if name == event and (argument is None or arg == argument) and presses[0] <= t < end
        ]

        if len(stamps) != len(presses) or any(
            not a <= t < b for t, a, b in zip(stamps, presses, presses[1:] + [end])
        ):
            raise ValueError(f"unmatched {event} in key response")

        return stamps

    traced = any(name == "kms-latch" for _, name, _ in trace)
    forwarding = (
        [("queued", matching("keyboard-queued", "30")), ("flush", matching("keyboard-flush"))]
        if traced
        else []
    )
    scanout = (
        [("ready", matching("kms-ready")), ("latch", matching("kms-latch"))]
        if traced
        else [("frame", matching("frame"))]
    )
    commit_stage = ("commit", commits[WARMUP:])
    stages = [
        ("virtual key", presses),
        ("dispatch", matching("key_in", "30:1")),
        *forwarding,
        ("received", receipts[WARMUP:]),
        commit_stage,
        *scanout,
        ("flip", flips),
    ]
    suffix = (
        (" (cell)" if damage == "cell" else "")
        + (" (GPU DMA-BUF)" if gpu else "")
        + (" (mapped SHM)" if mapped else "")
        + (" (CPU load)" if load else "")
    )

    def elapsed(a, b, target):
        # Kernel flip timestamps discard sub-microsecond precision.
        if target == "flip" and -1000 < b - a < 0:
            return 0

        if b < a:
            raise ValueError(f"{target} precedes its input by {a - b} ns")

        return b - a

    result = {
        f"Fixed game {source}->{target}{suffix}": [
            elapsed(a, b, target) for a, b in zip(begin, finish)
        ]
        for (source, begin), (target, finish) in [
            *zip(stages, stages[1:]),
            *([(commit_stage, scanout[-1])] if traced else []),
            *([(commit_stage, stages[-1])] if gpu else []),
            (stages[0], stages[-1]),
            (stages[-1], ("callback", callbacks[WARMUP:])),
        ]
    }

    if gpu:
        result[f"Fixed game render done->flip{suffix}"] = [
            elapsed(done, flip, "flip")
            for done, flip in zip(render_done[WARMUP:], flips, strict=True)
        ]
        result[f"Fixed game flip interval{suffix}"] = [
            after[0] - before[0] for before, after in zip(feedback[WARMUP - 1 :], feedback[WARMUP:])
        ]

    return result
