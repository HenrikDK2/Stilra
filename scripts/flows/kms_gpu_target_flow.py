"""Vulkan frames rendered into KMS scanout targets on the fake device (`--kms-fake`).

The fake device imports the exported swapchain images as framebuffers and checks the
requests; frame dumps read the image rendered last, so they show buffer-age damage.
"""

import subprocess as sp
import sys
import tempfile
from pathlib import Path

from flow_runner import run
from dmabuf_flow import available
from flow_session import BIN, HELPER, line, session
from gpu_flow import patches
from kms_scanout_flow import requests
from nested_flows import start_nested

ENV = {"WM_VK_RENDER_NODE": "0", "VK_LOADER_LAYERS_DISABLE": "*"}
KMS = ("--planes", "default", "--kms-fake")
LOST = b"gpu: device lost"


def patched_frames(s, trigger=None):
    """Frames after patches that each damage a small part of the output. With
    `trigger`, the device is lost before the third patch."""
    patch = patches(s)
    # A float keeps the fullscreen background from presenting directly.
    s.client(120, "float", "tool")
    frames = [s.frame()]

    for index, (x, y, value) in enumerate(((10, 10, 40), (200, 100, 90), (50, 180, 140))):
        if trigger and index == 2:
            trigger.touch()

        patch(x, y, 30, 20, value)

        if trigger and index == 2:
            line(s.wm.stderr, LOST)

        frames.append(s.frame())

    patch(20, 20, 10, 10, 200)
    frames.append(s.frame())

    return frames


def reference(*options):
    """The same frames composed in software."""
    with session(*KMS, "default", *options, env=ENV, config="") as s:
        frames = patched_frames(s)
        s.finish()

    return frames


def gpu_rows(rows):
    return [planes for source, planes in requests(rows) if source == "gpu"]


def assert_frames(frames, expected):
    for index, (a, b) in enumerate(zip(expected, frames, strict=True)):
        assert a.max_difference(b) <= 1, (index, a.max_difference(b))


def targets(hdr=False):
    """Each composed frame renders into one of three exported XR24 images, imported as
    framebuffers and shown on the primary plane behind the render fence; images rotate,
    and partial frames repaint what their image missed."""
    options = ("--hdr", "on") if hdr else ()
    fourcc = "XR30" if hdr else "XR24"
    expected = reference(*options)

    with session("--renderer", "vulkan", *KMS, "default", *options, env=ENV, config="") as s:
        frames = patched_frames(s)
        rows = s.finish()

    assert_frames(frames, expected)
    assert any(row[:3] == ["kms-gpu-targets", f"{fourcc}:0x0", "3"] for row in rows), rows

    shown = gpu_rows(rows)
    fbs = [planes["primary"]["FB_ID"] for planes in shown]
    assert len(fbs) >= 4, shown
    assert len(set(fbs)) == 3, fbs
    assert all(a != b for a, b in zip(fbs, fbs[1:])), fbs

    for planes in shown:
        primary = planes["primary"]
        assert primary["IN_FENCE_FD"] == "fence", primary
        assert (primary["SRC_W"], primary["CRTC_W"]) == (str(320 << 16), "320"), primary

    # Rotation changes only the framebuffer: no TEST_ONLY between two GPU requests.
    last = None

    for row in rows:
        if row[0] == "kms-test" and last == "primary=gpu":
            last = "tested"
        elif row[0] == "kms":
            assert (last, row[1]) != ("tested", "primary=gpu"), rows
            last = row[1]


def overlay():
    """The exported primary keeps its background under the client overlay."""
    if not available():
        return

    with session("--renderer", "vulkan", *KMS, "default", env=ENV, config="") as s:
        background = s.frame()
        client = s.process([HELPER, "95", "dma-pixels"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(client.stderr, b"dma frame")
        primary = s.frame()
        rows = s.finish()

    assert primary.max_difference(background) == 0
    assert any(planes["overlay0"]["FB_ID"] != "0" for planes in gpu_rows(rows)), rows


def nested_pq():
    """The private HDR host receives the nested compositor's tagged 10-bit buffer."""
    host = ("--planes", "default,overlays=0", "--kms-fake", "default", "--hdr", "on")

    with session(*host, env=ENV, config="") as s:
        s.client(95)
        expected = s.frame().pixel(160, 120)
        s.finish()

    with session(*host, env=ENV, config="") as s:
        child, _ = start_nested(s, line, BIN, HELPER, "--renderer", "vulkan", "--hdr", "on")
        frame = s.frame()
        assert frame.maxval == 1023
        assert max(abs(a - b) for a, b in zip(frame.pixel(160, 120), expected, strict=True)) <= 1
        assert child.poll() is None
        rows = s.finish()

    assert any(row[0] == "hdr-surface" for row in rows), rows


def missing_pq():
    """Without XR30, the fake primary uses the HDR dumb buffer."""
    expected = reference("--hdr", "on")
    args = ("--planes", "default,primary=XR24,tiled", "--kms-fake", "default", "--hdr", "on")

    with session("--renderer", "vulkan", *args, env=ENV, config="") as s:
        frames = patched_frames(s)
        rows = s.finish()

    assert_frames(frames, expected)
    assert not gpu_rows(rows)
    assert any(row[:2] == ["kms-gpu-targets", "off:"] for row in rows)


def lost():
    """A lost device drops the targets: composed frames go back to the dumb buffer
    with the same pixels."""
    expected = reference()

    with tempfile.TemporaryDirectory() as directory:
        trigger = Path(directory) / "lose"
        env = {**ENV, "WM_TEST_DEVICE_LOST": f"submit:{trigger}"}
        args = ("--renderer", "vulkan", "--gpu-retry", "0", *KMS, "default")

        with session(*args, env=env, config="") as s:
            frames = patched_frames(s, trigger)
            rows = s.finish()

    assert_frames(frames, expected)

    names = [row[0] for row in rows]
    after = names.index("gpu-device-lost")
    sources = [source for source, _ in requests(rows[after:])]
    assert gpu_rows(rows[:after]), rows
    assert sources and "gpu" not in sources, sources

    for _, planes in requests(rows[after:]):
        assert "FB_ID" not in planes["primary"], planes


def refused(spec, reason):
    """Targets the fake device refuses leave composed frames on the dumb buffer."""
    expected = reference()

    with session("--renderer", "vulkan", *KMS, spec, env=ENV, config="") as s:
        frames = patched_frames(s)
        rows = s.finish()

    assert_frames(frames, expected)
    assert [row for row in rows if row[:2] == ["kms-gpu-targets", "off:"]], rows
    assert reason in " ".join(" ".join(row) for row in rows if row[0] == "kms-gpu-targets")

    later = [source for source, _ in requests(rows)][-3:]
    assert later and "gpu" not in later, later


if __name__ == "__main__":
    flows = {
        "kms-gpu-targets": targets,
        "kms-gpu-pq": lambda: targets(hdr=True),
        "kms-gpu-nested-pq": nested_pq,
        "kms-gpu-no-pq": missing_pq,
        "kms-gpu-overlay": overlay,
        "kms-gpu-lost": lost,
        "kms-gpu-test-refused": lambda: refused("reject=primary:XR24", "TEST_ONLY"),
        "kms-gpu-import-refused": lambda: refused("noimport=XR24", "AddFB2"),
    }
    sys.exit(run(flows, sys.argv[2:]))
