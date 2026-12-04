"""Full-frame comparisons against software, including committed partial damage."""

from flow_session import line, session
from flow_runner import run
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
        s.finish()
        return frames


def compare(scenario):
    reference = snapshots("software", scenario)
    actual = snapshots("vulkan", scenario)
    for index, (a, b) in enumerate(zip(reference, actual, strict=True)):
        if a != b:
            for offset, (expected, value) in enumerate(zip(a, b, strict=True)):
                assert abs(expected - value) <= 1, (scenario, index, offset, expected, value)


if __name__ == "__main__":
    scenarios = ("tiles", "popup", "subsurface", "effects")
    flows = {name: lambda name=name: compare(name) for name in scenarios}
    sys.exit(run(flows, sys.argv[2:]))
