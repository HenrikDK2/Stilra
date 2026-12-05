"""Explicit sync (`wp_linux_drm_syncobj_v1`) flows: acquire waits, release points, errors.

The client creates timeline syncobjs on the first render node that supports them;
flows skip without one, and without /dev/udmabuf.
"""

import os
import subprocess as sp
from pathlib import Path

from dmabuf_flow import available, signal_fence, sw_sync, unsignaled_fence
from flow_session import HELPER, line, session
from kms_scanout_flow import counted, requests

KMS = ("--planes", "default", "--kms-fake", "default")
# wm and the client both open Vulkan, which refuses implicit layers.
VULKAN = {"VK_LOADER_LAYERS_DISABLE": "*"}
# The first udmabuf's buffer pixel (10, 10), and the replacement's one lit pixel there;
# a window shows it at (12, 12), fullscreen at (10, 10).
PATTERN = bytes((95, 10, 138))
LIT = bytes((23, 22, 21))


def start(s, mode, stdout=None):
    """The client after its first commit, or None (printing a skip)."""
    client = s.process([HELPER, "95", mode], stdin=sp.PIPE, stdout=stdout, stderr=sp.PIPE)

    if line(client.stderr, rb"^syncobj (commit|skip)").startswith(b"syncobj skip"):
        print(f"SKIP {mode}: no render node with timeline syncobjs", flush=True)
        assert client.wait() == 0
        return None

    return client


def send(client, key):
    client.stdin.write(key)
    client.stdin.flush()


def signal_first(s, client, before, after):
    """The first commit waits for its acquire point, then shows once the client signals it."""
    s.pixels((12, 12, before))
    send(client, b"s")
    line(client.stderr, b"syncobj frame")
    s.pixels((12, 12, after))


def replace(s, client, sample):
    """The replacement's acquire point signaled before its commit; the first buffer's
    release point signals once the replacement shows (the client blocks on it)."""
    send(client, b"r")
    line(client.stderr, b"syncobj replaced")
    line(client.stderr, b"syncobj released")
    s.pixels(sample)
    send(client, b"x")
    assert client.wait() == 0


def acquire_wait(renderer, env=None):
    if not available():
        return

    with session("--renderer", renderer, env=env) as s:
        client = start(s, "dma-syncobj-pixels")

        if client is None:
            s.finish()
            return

        signal_first(s, client, 95, PATTERN)
        replace(s, client, (12, 12, LIT))
        trace = s.finish()

    assert counted(trace, "syncobj-wait") == 1, trace


def syncobj_software():
    """Software renderer: an unsubmitted acquire point defers the commit."""
    acquire_wait("software")


def syncobj_vulkan():
    """Vulkan renderer: the same with a CPU-readable dma-buf."""
    if Path("/dev/dri/renderD128").exists():
        acquire_wait("vulkan", VULKAN)


def syncobj_gpu():
    """Vulkan samples device-image dma-bufs in place behind their acquire points."""
    if not Path("/dev/dri/renderD128").exists():
        return

    with session("--renderer", "vulkan", env=VULKAN) as s:
        client = start(s, "dma-syncobj-gpu")

        if client is None:
            s.finish()
            return

        signal_first(s, client, 95, bytes((255, 0, 0)))
        replace(s, client, (12, 12, bytes((0, 255, 0))))
        trace = s.finish()

    assert counted(trace, "syncobj-wait") == 1, trace
    assert counted(trace, "dmabuf-gpu-texture") == 2, trace


def syncobj_kms():
    """KMS fake plane: a fullscreen dma-buf behind an unsubmitted acquire point waits on
    the CPU, then goes to the primary plane without an IN_FENCE_FD."""
    if not available():
        return

    with session(*KMS) as s:
        client = start(s, "dma-syncobj-fullscreen")

        if client is None:
            s.finish()
            return

        send(client, b"s")
        line(client.stderr, b"syncobj frame")
        s.pixels((10, 10, PATTERN))
        replace(s, client, (10, 10, LIT))
        trace = s.finish()

    client = [planes["primary"] for source, planes in requests(trace) if source == "client"]
    assert client and all(plane["IN_FENCE_FD"] == "-1" for plane in client), requests(trace)
    assert counted(trace, "syncobj-wait") == 1, trace


def syncobj_kms_fence():
    """KMS fake plane: an acquire point with a pending fence latches at once and the
    request carries the fence as IN_FENCE_FD, so the kernel waits, not wm."""
    if not available():
        return

    path = sw_sync()

    if path is None:
        return

    with path.open("r+b", buffering=0) as timeline, session(*KMS) as s:
        fd = unsignaled_fence(timeline)

        try:
            client = start(s, "dma-syncobj-fence", stdout=fd)

            if client is None:
                s.finish()
                return

            # The frame callback arrives while the acquire fence is pending.
            line(client.stderr, b"syncobj frame")
            signal_fence(timeline)
        finally:
            os.close(fd)

        replace(s, client, (10, 10, LIT))
        trace = s.finish()

    client = [planes["primary"] for source, planes in requests(trace) if source == "client"]
    assert client[0]["IN_FENCE_FD"] != "-1", requests(trace)
    assert counted(trace, "dmabuf-scanout-latch"), trace
    assert not counted(trace, "syncobj-wait"), trace


def syncobj_errors():
    """Each misuse raises its protocol error on the named object."""
    if not available():
        return

    with session() as s:
        for case in (
            "exists",
            "timeline",
            "surface",
            "shm",
            "buffer",
            "acquire",
            "release",
            "conflict",
        ):
            p = s.process([HELPER, "95", f"dma-syncobj-err-{case}"], stderr=sp.PIPE)
            events = p.communicate()[1]
            assert p.returncode == 0, (case, events)

            if b"syncobj skip" in events:
                print("SKIP syncobj errors: no render node with timeline syncobjs", flush=True)
                break

        s.finish()


# Registered by session-smoke in this order.
FLOWS = (
    syncobj_software,
    syncobj_vulkan,
    syncobj_gpu,
    syncobj_kms,
    syncobj_kms_fence,
    syncobj_errors,
)
