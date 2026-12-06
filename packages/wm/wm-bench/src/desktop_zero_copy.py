"""Zero-copy bench rows: udmabuf import, output write and fullscreen game latency.

Each workload runs on one renderer (`WM_BENCH_RENDERER`) and one client buffer kind
(`WM_BENCH_BUFFER`); `scripts/bench/bench-zero-copy` loops over both.
"""

from bisect import bisect_left
import os
import subprocess as sp
import sys
import time
from unittest.mock import patch

from bench_session import WARMUP, receive, resource_observer, session
from desktop_core import events, frames

# A translucent shadow makes the fullscreen frame non-opaque, which forces composition.
COMPOSE_ENV = {"WM_BENCH_SHADOW": "1"}
FULLSCREEN_ENV = {"WM_BENCH_CONTENT": "video", "WM_BENCH_DAMAGE": "full"}
KMS_ENV = {"WM_BENCH_KMS_FAKE": "1"}
# GPU clients open Vulkan, which requires implicit layers off (stilra-sys loader).
GPU_ENV = {"VK_LOADER_LAYERS_DISABLE": "*"}


def fixed_flips(trace, starts):
    """Match one simulated flip to each span between consecutive timestamps."""
    modes = {arg for _, event, arg in trace if event == "kms-vrr"}
    paths = [arg for _, event, arg in trace if event == "present" and arg.startswith("path=")]

    if modes != {"0"} or paths[-1:] != ["path=direct"]:
        raise ValueError(f"expected fixed-refresh direct presentation, saw {modes} and {paths}")

    completions = (int(arg) for _, event, arg in trace if event == "present_kernel_ns")
    flips = [stamp for stamp in completions if starts[0] <= stamp < starts[-1]]

    if len(flips) != len(starts) - 1 or any(
        not begin <= stamp < limit for begin, stamp, limit in zip(starts, flips, starts[1:])
    ):
        raise ValueError("expected one fixed-refresh flip per measured span")

    return flips


def fixed_frames(trace, starts):
    """Split each fake flip interval at the client's commit stamp."""
    starts = starts[WARMUP - 1 :]
    flips = fixed_flips(trace, starts)
    intervals = [b - a for a, b in zip(flips, flips[1:])]
    prepare = [begin - stamp for begin, stamp in zip(starts[1:-1], flips)]
    # Fake DRM reports timestamps in whole microseconds.
    period = 1_000_000 // 120 * 1000
    missed = [stamp for stamp, cost in zip(flips, intervals) if cost > period + 1000]
    late = sum(cost >= period + 1000 for cost in prepare)
    deadlines = [int(arg) for _, event, arg in trace if event == "kms-repaint-deadline"]
    armed = sum(
        bisect_left(deadlines, start) < bisect_left(deadlines, start + period) for start in missed
    )
    fps = len(intervals) * 1_000_000_000 / sum(intervals)
    print(
        f"{fps:.2f} fps, missed first vblank: {len(missed)}/{len(intervals)}, "
        f"commit already late: {late}, repaint timer armed for missed vblank: {armed}",
        file=sys.stderr,
    )

    return {
        "flip": [stamp - begin for stamp, begin in zip(flips[1:], starts[1:])],
        "interval": intervals,
        "prepare": prepare,
    }


def fullscreen_frames(count, compose, buffer, kms=False, syncobj=False, load=False, mapped=False):
    """Commit-to-frame latency, compose time and present path of a fullscreen video client.

    `compose` forces the composition path; otherwise the opaque output-sized buffer is
    eligible for direct present. `buffer` is `shm`, `udmabuf` or `gpu` (tiled device
    images, the game path). `kms` adds plane scanout against the fake KMS device.
    `syncobj` commits with explicit sync points (dma-buf kinds only).
    """
    environment = dict(FULLSCREEN_ENV, WM_BENCH_BUFFER=buffer, WM_BENCH_SHM_MAPPED=str(int(mapped)))

    if buffer == "gpu":
        environment.update(GPU_ENV)

    if compose:
        environment.update(COMPOSE_ENV)

    if kms:
        environment.update(KMS_ENV)

        if kms == "clock":
            environment["WM_BENCH_KMS_FAKE"] = "clock"

    if syncobj:
        environment["WM_BENCH_SYNCOBJ"] = "1"

    with patch.dict(os.environ, environment), session(trace=count + WARMUP) as s:
        if load:
            s.workers()

        client = s.process([s.bench, "surface", "commits", "fullscreen"], stdout=sp.PIPE)
        starts = []
        s.mark("warmup")

        while len(starts) < count + WARMUP + 1:
            line = receive(client)

            if line.startswith("commit "):
                starts.append(int(line.split()[1]))

                if len(starts) == WARMUP + 1:
                    s.mark("measured")

        trace = list(events(s))

    if kms == "clock":
        return fixed_frames(trace, starts)

    paths = [arg for _, name, arg in trace if name == "present"]
    compose_ns = [int(arg) for _, name, arg in trace if name == "compose-ns"]
    gpu_compose_ns = [int(arg) for _, name, arg in trace if name == "gpu-compose-ns"]

    return {
        "latency": frames(trace, starts[:-1], end=starts[-1]),
        "compose_ns": compose_ns[-count:],
        "gpu_compose_ns": gpu_compose_ns[-count:],
        "paths": paths,
    }


def game_latency(count, direct, buffer="shm", kms=False, syncobj=False, load=False, mapped=False):
    """Game row: fullscreen opaque client commit -> present, direct or composed."""
    result = fullscreen_frames(
        count, compose=not direct, buffer=buffer, kms=kms, syncobj=syncobj, load=load, mapped=mapped
    )

    if kms == "clock":
        suffix = (" (mapped SHM)" if mapped else "") + (" (CPU load)" if load else "")
        return {
            "Fixed game commit->flip" + suffix: result["flip"],
            "Fixed game flip interval" + suffix: result["interval"],
            "Fixed game previous flip->client commit" + suffix: result["prepare"],
        }

    expected = "path=direct" if direct else "path=compose"

    # The wallpaper presents directly before the client maps; the game path is the last one.
    if result["paths"][-1:] != [expected]:
        raise ValueError(f"expected {expected} last, saw {result['paths']}")

    name = "Game commit->present (CPU load)" if load else "Game commit->present"

    return {name: result["latency"]}


def game_fixed_input(count, load=True, damage="full", mapped=False):
    """Split each virtual key response at the queue, client and fake scanout boundaries."""
    environment = dict(
        FULLSCREEN_ENV,
        WM_BENCH_KMS_FAKE="clock",
        WM_BENCH_BUFFER="shm",
        WM_BENCH_DAMAGE=damage,
        WM_BENCH_SHM_MAPPED=str(int(mapped)),
    )

    with patch.dict(os.environ, environment), session(trace=count + WARMUP) as s:
        if load:
            s.workers()

        client = s.process([s.bench, "surface", "key-frames", "fullscreen"], stdout=sp.PIPE)
        receive(client, "shown")
        presses = []
        commits = []
        receipts = []
        callbacks = []

        for _ in s.trials(count):
            presses.append(s.send("a"))
            stamps = dict(receive(client).split() for _ in range(2))
            receipts.append(int(stamps["received"]))
            commits.append(int(stamps["commit"]))
            marker, stamp = receive(client).split()

            if marker != "callback":
                raise ValueError(f"expected frame callback, got {marker}")

            callbacks.append(int(stamp))
            receive(client, "shown")

        end = time.monotonic_ns()
        trace = list(events(s))

    presses = presses[WARMUP:]
    flips = fixed_flips(trace, presses + [end])
    period = 1_000_000_000 // 120
    missed = [
        (commit, flip - (flip - key - 1) // period * period)
        for key, commit, flip in zip(presses, commits[WARMUP:], flips)
        if flip - key > period
    ]
    ready = [(commit, grid) for commit, grid in missed if commit < grid]
    deadlines = [int(arg) for _, event, arg in trace if event == "kms-repaint-deadline"]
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

    return {
        f"Fixed game {source}->{target}{suffix}": [
            elapsed(a, b, target) for a, b in zip(begin, finish)
        ]
        for (source, begin), (target, finish) in [
            *zip(stages, stages[1:]),
            *([(commit_stage, scanout[-1])] if traced else []),
            (stages[0], stages[-1]),
            (stages[-1], ("callback", callbacks[WARMUP:])),
        ]
    }


def output_write(count, buffer="shm"):
    """Output-write row: full-output composition, which writes every pixel of the output."""
    result = fullscreen_frames(count, compose=True, buffer=buffer)
    rows = {"Output write (compose)": result["compose_ns"]}

    # Vulkan frames also count GPU execution until the fence wakes the loop.
    if result["gpu_compose_ns"]:
        rows["Output write (to fence)"] = result["gpu_compose_ns"]

    return rows


def gpu_steps(count, damage, reimport=False, plane=None):
    """Step device buffers through a private headless compositor."""
    environment = dict(
        GPU_ENV,
        WM_BENCH_BUFFER="gpu",
        WM_BENCH_CONTENT="video",
        WM_BENCH_DAMAGE=damage,
    )

    if reimport:
        environment["WM_BENCH_GPU_REIMPORT"] = "1"

    if plane:
        environment["WM_BENCH_PLANES"] = "default,tiled"

    with patch.dict(os.environ, environment), session(trace=count + WARMUP, wallpaper=False) as s:
        if plane == "overlay":
            for _ in range(2):
                neighbour = s.process(
                    [s.bench, "surface", "ready-keys"],
                    env=dict(s.env, WM_BENCH_BUFFER="shm"),
                    stdout=sp.PIPE,
                )
                receive(neighbour, "shown")

        args = [s.bench, "surface", "step"]

        if plane == "primary":
            args.append("tearing")

        client = s.process(args, stdin=sp.PIPE, stdout=sp.PIPE)
        receive(client, "shown")
        samples = []
        starts = []

        for step in s.trials(count):
            if step == WARMUP and (observer := resource_observer.get()):
                observer(s.wm.pid, "start")

            starts.append(time.monotonic_ns())
            client.stdin.write(b"next\n")
            receive(client, "shown")
            samples.append(time.monotonic_ns() - starts[-1])

        trace = list(events(s))

    imports = [(stamp, arg) for stamp, name, arg in trace if name == "dmabuf-gpu-texture"]
    measured = [(name, arg) for stamp, name, arg in trace if stamp >= starts[WARMUP]]
    failed = {"dmabuf-gpu-texture-failed", "dmabuf-import", "dmabuf-copy-failed"}

    if any(name in failed for _, name, _ in trace) or not imports:
        raise ValueError(f"GPU sampling path missing or fell back; imports={len(imports)}")

    if not plane:
        if sum(stamp >= starts[WARMUP] for stamp, _ in imports) != (count if reimport else 0):
            raise ValueError("unexpected number of new GPU textures in measured steps")

        fences = [int(arg) for name, arg in measured if name == "gpu-compose-ns"]

        if len(fences) != count:
            raise ValueError(f"expected {count} GPU fences, saw {len(fences)}")

        return samples[WARMUP:], fences

    plans = [arg for _, name, arg in trace if name == "planes"]
    planner = [int(arg) for name, arg in measured if name == "planes-ns"]
    prefix = "primary=scanout:" if plane == "primary" else "overlays=0:"
    expected = prefix + imports[-1][1]

    if not plans or expected not in plans[-1].split() or len(planner) != count:
        raise ValueError(
            f"expected {count} planner samples and {expected}, saw {len(planner)} and {plans}"
        )

    return planner, []
