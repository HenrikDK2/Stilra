"""Full-frame comparisons against software, including committed partial damage."""

import subprocess as sp
from flow_session import HELPER, line, session
from flow_runner import run
from session_io import dump_frame
import sys


def snapshots(renderer, scenario):
    env = {"WM_VK_RENDER_NODE": "0"}
    config = None

    if scenario == "effects":
        config = "app tool {\n opacity = 50%\n blur = 12\n frost = 10%\n}\n"

    with session("--renderer", renderer, env=env, config=config) as s:
        frames = []

        if scenario == "tiles":
            s.client(31)
            s.client(95)
            frames.append(s.pixels())
            s.send("Super+Right")
            frames.append(s.pixels())
            assert frames[0] != frames[1], "focus did not change"
        elif scenario == "effects":
            s.client(95)
            frames.append(s.pixels())
            tool = s.client(120, "float", "tool")
            frames.append(s.pixels())
            s.send("Alt+F4")
            assert tool.wait() == 0
            frames.append(s.pixels())
            assert frames[0] == frames[2] and frames[0] != frames[1]
        elif scenario == "direct":
            client = s.process([HELPER, "95", "fullscreen-initial"], stderr=sp.PIPE)
            line(client.stderr, b"entered")
            frames.append(s.pixels())
            s.send("2")
            line(client.stderr, rb"^configure 316x236 fullscreen=false$")
            frames.append(s.pixels((4, 4, 95)))
        elif scenario == "popup":
            client = s.client(95, "popup")
            s.send("Escape")
            line(client.stderr, b"menu entered")
            frames.append(s.pixels((14, 14, 200)))
            s.send("a", "Escape")
            line(client.stderr, b"dismissed")
            frames.append(s.pixels((14, 14, 95)))
        else:
            client = s.client(95, "sub")

            for event in (
                b"cached",
                b"applied",
                b"alpha update opaque",
                b"alpha update translucent",
                b"alpha update dot",
                b"alpha update moved",
            ):
                s.send("Escape")
                line(client.stderr, event)
                frames.append(s.pixels())

        rows = s.finish()

        if scenario == "direct":
            paths = [row[1] for row in rows if row[0] == "present"]
            assert paths == ["path=compose", "path=direct", "path=compose"], (renderer, paths)

        return frames


def compare(scenario):
    reference = snapshots("software", scenario)
    actual = snapshots("vulkan", scenario)

    for index, (a, b) in enumerate(zip(reference, actual, strict=True)):
        if a != b:
            for offset, (expected, value) in enumerate(zip(a, b, strict=True)):
                assert abs(expected - value) <= 1, (scenario, index, offset, expected, value)


def hdr():
    frames = []

    for renderer in ("software", "vulkan"):
        with session("--renderer", renderer, "--hdr", "on", env={"WM_VK_RENDER_NODE": "0"}) as s:
            s.client(95)
            image = dump_frame(s.fd, s.path / "frame")
            assert image.startswith(b"P6\n320 240\n1023\n")
            frames.append(image)
            s.finish()

    assert frames[0] == frames[1]


def feedback():
    with session("--renderer", "vulkan", env={"WM_VK_RENDER_NODE": "0"}) as s:
        client = s.process([HELPER, "75", "presentation"], stderr=sp.PIPE)
        _, output = client.communicate()
        assert client.returncode == 0, output
        presented = [row.split()[1] for row in output.splitlines() if row.startswith(b"presented ")]
        discarded = [row.split()[1] for row in output.splitlines() if row.startswith(b"discarded ")]
        assert presented == [b"1", b"2", b"3", b"5"], output
        assert discarded == [b"4", b"6", b"7"], output
        s.finish()


def auto_without_device():
    with session("--renderer", "auto", env={"WM_VK_RENDER_NODE": "/no-render-device"}) as s:
        s.client(95)
        s.pixels((16, 16, 95))
        s.finish()


if __name__ == "__main__":
    scenarios = ("tiles", "popup", "subsurface", "effects", "direct")
    flows = {name: lambda name=name: compare(name) for name in scenarios}
    flows.update(hdr=hdr, auto=auto_without_device, feedback=feedback)
    sys.exit(run(flows, sys.argv[2:]))
