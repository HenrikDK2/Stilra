"""Zero-copy bench rows: udmabuf import, output write and fullscreen game latency.

Each workload runs on one renderer (`WM_BENCH_RENDERER`) and one client buffer kind
(`WM_BENCH_BUFFER`); `scripts/bench/bench-zero-copy` loops over both.
"""

import os
import subprocess as sp
from unittest.mock import patch

from bench_session import WARMUP, receive, session
from desktop_core import events, frames

# A translucent shadow makes the fullscreen frame non-opaque, which forces composition.
COMPOSE_ENV = {"WM_BENCH_SHADOW": "1"}
FULLSCREEN_ENV = {"WM_BENCH_CONTENT": "video", "WM_BENCH_DAMAGE": "full"}
KMS_ENV = {"WM_BENCH_KMS_FAKE": "1"}
# GPU clients open Vulkan, which requires implicit layers off (stilra-sys loader).
GPU_ENV = {"VK_LOADER_LAYERS_DISABLE": "*"}


def fullscreen_frames(count, compose, buffer, kms=False, syncobj=False, load=False):
    """Commit-to-frame latency, compose time and present path of a fullscreen video client.

    `compose` forces the composition path; otherwise the opaque output-sized buffer is
    eligible for direct present. `buffer` is `shm`, `udmabuf` or `gpu` (tiled device
    images, the game path). `kms` adds plane scanout against the fake KMS device.
    `syncobj` commits with explicit sync points (dma-buf kinds only).
    """
    environment = dict(FULLSCREEN_ENV, WM_BENCH_BUFFER=buffer)

    if buffer == "gpu":
        environment.update(GPU_ENV)

    if compose:
        environment.update(COMPOSE_ENV)

    if kms:
        environment.update(KMS_ENV)

    if syncobj:
        environment["WM_BENCH_SYNCOBJ"] = "1"

    with patch.dict(os.environ, environment), session(trace=count + WARMUP) as s:
        if load:
            s.workers()

        client = s.process([s.bench, "surface", "commits", "fullscreen"], stdout=sp.PIPE)
        starts = []

        while len(starts) < count + WARMUP + 1:
            line = receive(client)

            if line.startswith("commit "):
                starts.append(int(line.split()[1]))

        trace = list(events(s))

    paths = [arg for _, name, arg in trace if name == "present"]
    compose_ns = [int(arg) for _, name, arg in trace if name == "compose-ns"]
    gpu_compose_ns = [int(arg) for _, name, arg in trace if name == "gpu-compose-ns"]

    return {
        "latency": frames(trace, starts[:-1], end=starts[-1]),
        "compose_ns": compose_ns[-count:],
        "gpu_compose_ns": gpu_compose_ns[-count:],
        "paths": paths,
    }


def game_latency(count, direct, buffer="shm", kms=False, syncobj=False, load=False):
    """Game row: fullscreen opaque client commit -> present, direct or composed."""
    result = fullscreen_frames(
        count, compose=not direct, buffer=buffer, kms=kms, syncobj=syncobj, load=load
    )
    expected = "path=direct" if direct else "path=compose"

    # The wallpaper presents directly before the client maps; the game path is the last one.
    if result["paths"][-1:] != [expected]:
        raise ValueError(f"expected {expected} last, saw {result['paths']}")

    name = "Game commit->present (CPU load)" if load else "Game commit->present"

    return {name: result["latency"]}


def output_write(count, buffer="shm"):
    """Output-write row: full-output composition, which writes every pixel of the output."""
    result = fullscreen_frames(count, compose=True, buffer=buffer)
    rows = {"Output write (compose)": result["compose_ns"]}

    # Vulkan frames also count GPU execution until the fence wakes the loop.
    if result["gpu_compose_ns"]:
        rows["Output write (to fence)"] = result["gpu_compose_ns"]

    return rows
