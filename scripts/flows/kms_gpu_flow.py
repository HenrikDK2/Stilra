"""Tiled GPU dma-bufs on KMS planes against the fake device (`--kms-fake`).

The client renders with Vulkan on the render node; flows skip when the device has
no single-plane tiled modifier.
"""

import os
import subprocess as sp

from dmabuf_flow import signal_fence, sw_sync, unsignaled_fence
from flow_session import HELPER, line, session
from kms_scanout_flow import counted, requests

GREEN = bytes((0, 255, 0))
BLUE = bytes((0, 0, 255))
# wm and the client both open Vulkan, which refuses implicit layers.
VULKAN = {"VK_LOADER_LAYERS_DISABLE": "*"}
# Window animations compose their surface; plane flows watch the planes alone.
STILL = "animations = off\n"


def start(s, mode, stdout=None):
    """The tiled client after its first frame, or None (printing a skip)."""
    client = s.process([HELPER, "95", mode], stdin=sp.PIPE, stdout=stdout, stderr=sp.PIPE)
    messages = []

    for message in client.stderr:
        messages.append(message)

        if message.startswith(b"tiled frame"):
            return client

        if message.startswith(b"tiled unsupported"):
            print("SKIP tiled dma-buf: no single-plane tiled modifier", flush=True)
            assert client.wait() == 0
            return None

    raise AssertionError(("tiled client exited early", messages))


def step(client, done):
    client.stdin.write(b"x")
    client.stdin.flush()
    line(client.stderr, done)


PLANES = ("--planes", "default,tiled", "--kms-fake", "default")
COMPOSED = ("--planes", "default,overlays=0,tiled", "--kms-fake", "default")


def kms_gpu_plane():
    """A fullscreen tiled dma-buf latches onto the primary plane at once, its pending
    fence passed as IN_FENCE_FD; windowed, it moves to an overlay plane and new buffers
    latch there too. No commit runs the Vulkan copier into surface pixels, and closing
    the window copies nothing."""
    path = sw_sync()
    timeline = path.open("r+b", buffering=0) if path else None
    fence = unsignaled_fence(timeline) if timeline else None
    mode = "dma-gpu-tiled-fence" if fence is not None else "dma-gpu-tiled"

    try:
        with session(*PLANES, env=VULKAN, config=STILL) as s:
            client = start(s, mode, stdout=fence)

            if client is None:
                return

            # The replacement's frame callback arrives while its fence is pending.
            step(client, b"tiled replaced")

            if timeline:
                signal_fence(timeline)

            s.pixels((10, 10, GREEN))
            step(client, b"tiled windowed")
            step(client, b"tiled next")
            client.stdin.write(b"x")
            client.stdin.flush()
            assert client.wait() == 0
            trace = s.finish()
    finally:
        if fence is not None:
            os.close(fence)
            timeline.close()

    sent = requests(trace)
    primary = [planes["primary"] for source, planes in sent if source == "client"]
    assert len(primary) >= 2, sent

    if fence is not None:
        assert primary[-1]["IN_FENCE_FD"] != "-1", sent

    overlay = [planes["overlay0"] for _, planes in sent if planes["overlay0"]["FB_ID"] != "0"]
    assert overlay, sent
    assert counted(trace, "dmabuf-scanout-latch") >= 3, trace

    # Only the small composed warm-up buffer is copied, before the first scanout.
    shown = (index for index, row in enumerate(trace) if row[:2] == ["kms", "primary=client"])
    first_client = next(shown)
    assert not counted(trace[first_client:], "dmabuf-import"), trace
    assert not counted(trace, "dmabuf-lease-import"), trace


def kms_gpu_compose():
    """Leaving the primary plane for composition (no overlay planes) imports the tiled
    buffer asynchronously with the Vulkan copier; the composed frame shows it, and later
    composed commits take the copier path."""
    with session(*COMPOSED, env=VULKAN, config=STILL) as s:
        client = start(s, "dma-gpu-tiled")

        if client is None:
            return

        step(client, b"tiled replaced")
        s.pixels((10, 10, GREEN))
        step(client, b"tiled windowed")
        # The dump waits for the lease import to land.
        s.pixels((160, 120, GREEN))
        step(client, b"tiled next")
        s.pixels((160, 120, BLUE))
        client.stdin.write(b"x")
        client.stdin.flush()
        assert client.wait() == 0
        trace = s.finish()

    sources = [source for source, _ in requests(trace)]
    assert "client" in sources and sources[-1] == "composed", sources
    assert counted(trace, "dmabuf-lease-import") == 1, trace
    assert counted(trace, "dmabuf-scanout-latch") >= 1, trace


def kms_gpu_compose_vulkan():
    """With the Vulkan renderer, a tiled buffer leaving the primary plane is sampled in
    place: no copier import, and the first composed frame already shows it."""
    with session(*COMPOSED, "--renderer", "vulkan", env=VULKAN, config=STILL) as s:
        client = start(s, "dma-gpu-tiled")

        if client is None:
            return

        step(client, b"tiled replaced")
        s.pixels((10, 10, GREEN))
        step(client, b"tiled windowed")
        s.pixels((160, 120, GREEN))
        step(client, b"tiled next")
        s.pixels((160, 120, BLUE))
        client.stdin.write(b"x")
        client.stdin.flush()
        assert client.wait() == 0
        trace = s.finish()

    sources = [source for source, _ in requests(trace)]
    # Vulkan frames stay in the renderer target: KMS requests show only the plane.
    assert "client" in sources, sources
    assert not counted(trace, "dmabuf-lease-import"), trace
    assert not counted(trace, "dmabuf-import"), trace
    assert counted(trace, "dmabuf-gpu-texture") >= 1, trace
