"""KMS scanout requests against the fake device (`--planes default --kms-fake ...`)."""

import subprocess as sp
from pathlib import Path
from tempfile import TemporaryDirectory

from dmabuf_flow import available
from flow_session import BIN, HELPER, line, session
from kms_hdr_flow import edid


def requests(trace):
    """Each traced request as (primary source, {plane: {property: value}})."""
    result = []

    for row in trace:
        if row[0] != "kms":
            continue

        planes = {}

        for entry in row[2:]:
            name, props = entry.split(":", 1)
            planes[name.split("#")[0]] = dict(prop.split("=") for prop in props.split(","))

        result.append((row[1].split("=")[1], planes))

    return result


def rejections(trace):
    return [" ".join(row[1:]) for row in trace if row[0] == "kms-reject"]


def fullscreen_dma(s):
    """A fullscreen 320x240 XR24 dma-buf client that replaces its buffer once, then
    exits."""
    client = s.process([HELPER, "95", "dma-fullscreen"], stdin=sp.PIPE, stderr=sp.PIPE)
    line(client.stderr, b"dma frame")
    s.frame()
    client.stdin.write(b"r")
    client.stdin.flush()
    line(client.stderr, b"buffer released")
    line(client.stderr, b"dma replaced")
    s.frame()
    client.stdin.write(b"x")
    client.stdin.flush()
    assert client.wait() == 0
    s.client(61)


def kms_scanout():
    """A fullscreen dma-buf goes to the primary plane with full-size source and
    destination; its replacement gets a new framebuffer without a new TEST_ONLY; a tiled
    dma-buf goes to the overlay; closing the window returns the primary plane to the
    composed buffer and disables the overlay."""
    if not available():
        return

    with session("--planes", "default", "--kms-fake", "default") as s:
        fullscreen_dma(s)
        trace = s.finish()

    sent = requests(trace)
    client = [planes for source, planes in sent if source == "client"]
    assert len(client) >= 2, sent

    primary = client[0]["primary"]
    assert primary == {
        "FB_ID": primary["FB_ID"],
        "CRTC_ID": "7",
        "SRC_X": "0",
        "SRC_Y": "0",
        "SRC_W": str(320 << 16),
        "SRC_H": str(240 << 16),
        "CRTC_X": "0",
        "CRTC_Y": "0",
        "CRTC_W": "320",
        "CRTC_H": "240",
        "IN_FENCE_FD": "-1",
    }, client[0]
    assert client[0]["overlay0"] == {"FB_ID": "0", "CRTC_ID": "0", "IN_FENCE_FD": "-1"}
    assert client[0]["cursor"]["FB_ID"] == "1000", client[0]
    assert client[-1]["primary"]["FB_ID"] != primary["FB_ID"], client

    final = sent[-1]
    assert final[0] == "composed", final
    assert final[1]["primary"] == {"IN_FENCE_FD": "-1"}, final
    assert final[1]["overlay0"]["FB_ID"] == "0", final

    # One test for the first layout and one for the composed frame after the window
    # closed; the replacement buffer reused the tested layout.
    tests = [row for row in trace if row[0] == "kms-test"]
    assert len(tests) <= len(sent) - 1, (tests, sent)
    assert not rejections(trace), rejections(trace)

    with session("--planes", "default", "--kms-fake", "default") as s:
        client = s.process([HELPER, "95", "dma-pixels"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(client.stderr, b"dma frame")
        s.frame()
        client.kill()
        client.wait()
        trace = s.finish()

    shown = [planes["overlay0"] for _, planes in requests(trace)]
    overlay = [plane for plane in shown if plane["FB_ID"] != "0"]
    assert overlay, requests(trace)
    assert overlay[0]["CRTC_X"] == "2" and overlay[0]["CRTC_W"] == "316", overlay[0]
    assert overlay[0]["SRC_W"] == str(316 << 16), overlay[0]


def kms_reject():
    """A primary plane that refuses XR24 at TEST_ONLY, or a device that cannot import
    it, blacklists XR24 on that plane once; later buffers of that format compose without
    another test."""
    if not available():
        return

    for spec, reason in (("reject=primary:XR24", "test"), ("noimport=XR24", "import")):
        with session("--planes", "default", "--kms-fake", spec) as s:
            fullscreen_dma(s)
            trace = s.finish()

        assert rejections(trace) == ["primary XR24:0x0"], (reason, rejections(trace))
        assert all(source == "composed" for source, _ in requests(trace)), (reason, requests(trace))

        plans = [row[1] for row in trace if row[0] == "planes"]
        assert plans[-1] == "primary=compose", (reason, plans)


def kms_planes():
    """`--scanout auto --dry-run` models a saved plane list: IN_FORMATS modifiers per
    plane, overlays by zpos with underlays dropped, the cursor size cap, and modifiers
    without explicit layout refused."""
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        (root / "config").write_text("")
        (root / "edid").write_bytes(edid(False))
        (root / "properties").write_text("formats XR24\n")
        (root / "planes").write_text(
            "plane 31 primary zpos=2 fence XR24:0 XR24:200000000000001 AR24:0\n"
            "plane 41 overlay zpos=3 fence XR24:0 NV12:0\n"
            "plane 42 overlay zpos=5 AR24:0 AR24:ffffffffffffff\n"
            "plane 43 overlay zpos=0 XR24:0\n"
            "plane 51 cursor zpos=9 AR24:0\n"
            "cursor-size 256 256\n"
        )
        output = sp.check_output(
            [
                BIN / "wm",
                "--backend",
                "kms",
                "--dry-run",
                "--scanout",
                "auto",
                "--config",
                root / "config",
                "--kms-snapshot",
                root,
            ],
            text=True,
        ).splitlines()

    model = [row for row in output if row.startswith("scanout ")]
    assert model == [
        "scanout primary#31 fence max=5120x1440 XR24:0x0 XR24:0x200000000000001 AR24:0x0",
        "scanout overlay0#42 no-fence max=5120x1440 AR24:0x0",
        "scanout overlay1#41 fence max=5120x1440 XR24:0x0 NV12:0x0",
        "scanout cursor#51 no-fence max=256x256 AR24:0x0",
        "scanout refused overlay0 AR24:0xffffffffffffff",
    ], model
