"""Simulated Vulkan device loss: frames go on in software with the same pixels."""

import os
import socket
import subprocess as sp
import sys
import tempfile
from contextlib import contextmanager
from pathlib import Path

from capture_flow import Capture
from capture_window_flow import SharedWindow, WindowCapture
from flow_runner import run
from flow_session import HELPER, line, session

BASE_ENV = {"WM_VK_RENDER_NODE": "0", "VK_LOADER_LAYERS_DISABLE": "*"}


@contextmanager
def device_loss(point, env):
    """Provide an injection trigger and socket for renderer transitions."""
    with (
        tempfile.TemporaryDirectory() as directory,
        socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as events,
    ):
        trigger = Path(directory) / "lose"
        address = str(Path(directory) / "events")
        events.bind(address)
        fixture_env = {
            **env,
            "WM_TEST_DEVICE_LOST": f"{point}:{trigger}",
            "WM_TEST_DEVICE_LOST_EVENTS": address,
        }
        yield fixture_env, trigger, events


@contextmanager
def lost_session(renderer, point, *extra, env=None):
    """A session whose `point` fails once the returned trigger file exists."""
    with device_loss(point, {**BASE_ENV, **(env or {})}) as (env, trigger, events):
        with session("--renderer", renderer, *extra, env=env, config="") as s:
            yield s, trigger, events


def window_steps(s, trigger=None, events=None):
    """A window patched across the loss; returns frames and the capture."""
    window = SharedWindow(s, 60)
    capture = WindowCapture(s)
    frames = [s.frame()]

    capture.request()
    capture.frame()

    if trigger is not None:
        trigger.touch()

    capture.request()
    window.patch(280, 200, 30, 20, 30)

    if events is not None:
        assert events.recv(64) == b"gpu-device-lost"

    rects, pixels = capture.frame()
    assert pixels == bytes(window.image.data)
    frames.append(s.frame())

    # The loss repainted everything: later commits still show.
    capture.request()
    window.patch(250, 20, 30, 20, 200)
    rects, pixels = capture.frame()
    assert pixels == bytes(window.image.data)
    frames.append(s.frame())
    capture.stop()

    return frames, window


def loss(point):
    """Frames across a loss at `point` match a software session; window and output capture go on."""
    with lost_session("software", point) as (s, _, _):
        reference, _ = window_steps(s)
        s.finish()

    with lost_session("vulkan", point, "--gpu-retry", "0") as (s, trigger, events):
        frames, window = window_steps(s, trigger, events)

        # Output capture needs software composition: the fallback serves it.
        output = Capture(s)
        output.request()
        _, pixels = output.frame()
        assert pixels == s.pixels()
        output.stop()
        window.close()
        rows = s.finish()

    for index, (a, b) in enumerate(zip(reference, frames, strict=True)):
        assert a.max_difference(b) <= 1, (point, index, a.max_difference(b))

    assert [row for row in rows if row[0] == "gpu-device-lost"], rows
    assert not [row for row in rows if row[0] == "gpu-restored"], rows


def restore_frames(renderer, scenario):
    """Frames and trace of a session that loses Vulkan and gets it back (`retry`, `clients`)."""
    lose = renderer == "vulkan"
    env = {"WM_TEST_TIME_SCALE": "100", "WM_BENCH_COMPOSE": "1"}

    with lost_session(renderer, "submit", "--gpu-retry", "1:5", env=env) as (s, trigger, events):
        window = SharedWindow(s, 60)
        frames = [s.frame()]

        if lose:
            trigger.touch()

        window.patch(280, 200, 30, 20, 30)

        if lose:
            assert events.recv(64) == b"gpu-device-lost"

        if scenario == "clients":
            # Maps while software composes, then again once Vulkan is back.
            s.client(120, "float", "tool")

        if lose:
            assert events.recv(64) == b"gpu-restored"

        window.patch(270, 10, 30, 20, 200)
        frames.append(s.frame())

        if scenario == "clients":
            s.client(150, "float", "tool")
            frames.append(s.frame())

        window.close()

        return frames, s.finish()


def restored(scenario):
    """Vulkan returns after the backoff and composes again; frames match software."""
    reference, _ = restore_frames("software", scenario)
    frames, rows = restore_frames("vulkan", scenario)

    for index, (a, b) in enumerate(zip(reference, frames, strict=True)):
        assert a.max_difference(b) <= 1, (scenario, index, a.max_difference(b))

    names = [row[0] for row in rows]
    after = names.index("gpu-restored")
    assert names.count("gpu-device-lost") == 1, names
    assert "gpu-compose-ns" in names[after:], names


def dmabuf_loss(renderer, point):
    """Exercise a GPU dma-buf client and return its trace when tiled buffers are supported."""
    # Lavapipe composes, but the dma-buf copier opens the hardware render node.
    selection = "VK_LOADER_DRIVERS_SELECT"
    env = {selection: os.environ.get(selection, "*")}

    with lost_session(renderer, point, "--gpu-retry", "0", env=env) as (s, trigger, events):
        client = s.process([HELPER, "95", "dma-gpu-sampled"], stdin=sp.PIPE, stderr=sp.PIPE)

        if line(client.stderr, rb"^gpu (ready|skip)").startswith(b"gpu skip"):
            assert client.wait() == 0
            s.finish()
            return None

        # The client has presented a LINEAR buffer with the same pixels as
        # its first and last tiled buffers. Capture it before arming the loss.
        reference = s.frame((10, 10, bytes((18, 8, 8)))) if point == "import" else None
        trigger.touch()

        for index in range(3):
            if index:
                line(client.stderr, b"gpu ready")

            client.stdin.write(b"x")
            client.stdin.flush()
            line(client.stderr, b"gpu frame")

            if reference is not None and index == 0:
                assert events.recv(64) == b"gpu-device-lost"
                assert s.frame() == reference

        frame = s.frame()

        if reference is not None:
            assert frame == reference

        client.stdin.write(b"x")
        client.stdin.flush()
        assert client.wait() == 0

        return s.finish()


def dmabuf_import():
    """A failed import of a GPU dma-buf falls back to software; the client keeps showing."""
    if not Path("/dev/dri/renderD128").exists():
        return

    rows = dmabuf_loss("vulkan", "import")

    if rows is not None:
        assert any(row[0] == "gpu-device-lost" for row in rows), rows


def dmabuf_copy():
    """A copier on a lost device fails the copy and the compositor goes on."""
    if not Path("/dev/dri/renderD128").exists():
        return

    rows = dmabuf_loss("software", "copy")

    if rows is not None:
        assert any(row[0] == "dmabuf-copy-failed" for row in rows), rows


if __name__ == "__main__":
    flows = {f"lost-{point}": lambda point=point: loss(point) for point in ("submit", "fence")}
    flows["lost-retry"] = lambda: restored("retry")
    flows["lost-new-client"] = lambda: restored("clients")
    flows["lost-import"] = dmabuf_import
    flows["lost-copy"] = dmabuf_copy
    sys.exit(run(flows, sys.argv[2:]))
