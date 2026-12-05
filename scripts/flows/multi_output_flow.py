"""Two headless outputs side by side (`--outputs 2`, 320x240 each): windows
on each output, workspace per output, pointer crossing, moving windows across."""

import re
import signal
import subprocess as sp

from flow_session import BIN, HELPER, line, scratch, session
from panel_app_flow import config as panel_config
from policy_flow import Client, deliver

FOCUS = bytes([68, 164, 218])
BG = bytes([21, 24, 30])

# Interior points of the left (WM-1) and right (WM-2) output.
LEFT = (160, 120)
RIGHT = (480, 120)


def pointer(s, *args):
    """One pointer command; returns after wm handled it."""
    sp.run([BIN / "wm-bench", "pointer", *map(str, args)], env=s.env, stdout=sp.DEVNULL, check=True)


def gray(level):
    return bytes([level] * 3)


def outputs_windows():
    """A window opens on the output under the pointer; the other output keeps its own."""
    with session("--outputs", "2") as s:
        s.client(31)
        s.frame((*LEFT, 31), (*RIGHT, BG), (0, 0, FOCUS))

        # Crossing onto the right output focuses it; new windows open there.
        pointer(s, "move", *RIGHT)
        s.client(63)
        s.frame((*LEFT, 31), (*RIGHT, 63), (320, 0, FOCUS))
        trace = s.finish()

    left = ["output", "WM-1", "canvas", "0,0", "320x240", "logical", "0,0", "scale", "1"]
    right = ["output", "WM-2", "canvas", "320,0", "320x240", "logical", "320,0", "scale", "1"]
    assert left in trace, trace
    assert right in trace, trace
    assert ["output-focus", "WM-2"] in trace, trace


def outputs_workspaces():
    """Each output shows its own workspace; switching to one shown elsewhere focuses that output."""
    with session("--outputs", "2") as s:
        s.client(31)
        pointer(s, "move", *RIGHT)
        s.client(63)

        # Workspace 3 replaces workspace 2 on the focused right output only.
        s.send("Super+3")
        s.frame((*LEFT, 31), (*RIGHT, BG))

        # Workspace 1 is on the left output: focus moves there, nothing is hidden.
        s.send("Super+1")
        s.frame((*LEFT, 31), (*RIGHT, BG), (0, 0, FOCUS))

        # Workspace 2 is shown nowhere now: it replaces workspace 1 on the focused left output.
        s.send("Super+2")
        s.frame((*LEFT, 63), (*RIGHT, BG))
        s.finish()


def outputs_move_window():
    """Swapping past the last window moves it to the neighbour output and follows it."""
    with session("--outputs", "2") as s:
        s.client(31)
        pointer(s, "move", *RIGHT)
        s.client(63)

        s.send("Super+Shift+Left")
        s.frame((80, 120, 63), (240, 120, 31), (*RIGHT, BG), (0, 0, FOCUS))

        # The first swap stays on the output; the second crosses back.
        s.send("Super+Shift+Right")
        s.frame((80, 120, 31), (240, 120, 63), (*RIGHT, BG), (160, 0, FOCUS))
        s.send("Super+Shift+Right")
        s.frame((*LEFT, 31), (*RIGHT, 63), (320, 0, FOCUS))
        s.finish()


def outputs_hotplug():
    """Turning an output off keeps its windows on their workspace; turning it on again shows one."""
    with session("--outputs", "2", config="") as s:
        s.client(31)
        pointer(s, "move", *RIGHT)
        s.client(63)
        config = s.path / "config/stilra/config"
        capture = Client(s, "policy-ext", env={"WM_TEST_CAPTURE_OUTPUT": "1"})
        deliver(capture)

        config.write_text("output WM-2 {\n position = -320,0\n}\n")
        line(s.wm.stderr, b"config ok$")
        capture.send("p")
        observed = capture.expect("session 0 stopped|synced")
        assert observed.strip() == b"session 0 stopped", observed
        capture.exit()
        s.frame((*LEFT, 63), (*RIGHT, 31))
        capture = Client(s, "policy-ext", env={"WM_TEST_CAPTURE_OUTPUT": "1"})
        deliver(capture)

        config.write_text("output WM-2 {\n enabled = no\n}\n")
        line(s.wm.stderr, b"config ok$")
        capture.send("p")
        observed = capture.expect("session 0 stopped|synced")
        assert observed.strip() == b"session 0 stopped", observed
        capture.exit()
        frame = s.frame((*LEFT, 31))
        assert frame.width == 320, frame

        # Workspace 2 left with WM-2 and is reachable on WM-1.
        s.send("Super+2")
        s.frame((*LEFT, 63))

        # Back on: WM-2 shows the lowest workspace no output shows.
        config.write_text("")
        line(s.wm.stderr, b"config ok$")
        s.frame((*LEFT, 63), (*RIGHT, 31))
        trace = s.finish()

    assert ["output-removed", "WM-2"] in trace, trace
    assert ["output-added", "WM-2"] in trace, trace


def outputs_panel():
    """Each rail enters its own output and the panel gets both workspace groups."""
    with session("--outputs", "2") as s:
        config = s.path / "panel-config"
        config.write_text(panel_config("2367ba"))
        panel = s.process(
            [BIN / "panel", "--config", config],
            env={"WAYLAND_DEBUG": "client"},
            stderr=sp.PIPE,
        )
        groups = rb"ext_workspace_manager_v1@\d+\.workspace_group"
        line(panel.stderr, groups)
        line(panel.stderr, groups)
        enter = rb"wl_surface@(\d+)\.enter, \(wl_output@(\d+)\)"
        first = re.search(enter, line(panel.stderr, enter)).groups()
        second = re.search(enter, line(panel.stderr, enter)).groups()
        assert first[0] != second[0] and first[1] != second[1], (first, second)
        s.finish()


def outputs_surface_leave():
    """Unplugging an output sends leave for the same object a surface entered."""
    with session("--outputs", "2", config="") as s:
        client = s.process(
            [BIN / "wallpaper", "-m", "solid", "-c", "#010203"],
            env={"WAYLAND_DEBUG": "client"},
            stderr=sp.PIPE,
        )
        name = rb'wl_output@(\d+)\.name, \(Some\("WM-2"\)\)'
        output = re.search(name, line(client.stderr, name)).group(1)
        enter = rb"wl_surface@(\d+)\.enter, \(wl_output@" + output + rb"\)"
        surface = re.search(enter, line(client.stderr, enter)).group(1)
        (s.path / "config/stilra/config").write_text("output WM-2 {\n enabled = no\n}\n")
        line(client.stderr, rb"wl_surface@" + surface + rb"\.leave, \(wl_output@" + output + rb"\)")
        s.finish()


def outputs_kms_layout():
    """Dry run assigns compatible CRTCs and uses configured modes and positions."""
    with scratch() as root:
        (root / "connectors").write_text(
            "DP-1 3 1920x1080@60 1280x720@120\nHDMI-A-1 1 800x600@60\n"
        )
        config = root / "config"
        config.write_text(
            "output DP-1 {\n mode = 1280x720@120\n position = 800,20\n transform = 90\n}\n"
            "output HDMI-A-1 {\n position = 0,0\n}\n"
        )
        plan = sp.check_output(
            [
                BIN / "wm",
                "--backend",
                "kms",
                "--dry-run",
                "--kms-snapshot",
                root,
                "--config",
                config,
            ],
            text=True,
        )
        assert "DP-1 1280x720@120.000 crtc-index=1 canvas 800,0 logical 800,20" in plan, plan
        assert "HDMI-A-1 800x600@60.000 crtc-index=0 canvas 0,0 logical 0,0" in plan, plan
        assert "DP-1 transform=90 composition rotation" in plan, plan


def outputs_mixed_hdr():
    """HDR applies to the named head and leaves the other head's SDR codes intact."""
    with session("--outputs", "2", config="output WM-2 {\n hdr = yes\n}\n") as s:
        s.client(128)
        pointer(s, "move", *RIGHT)
        s.client(128)
        frame = s.frame((*LEFT, 514))
        red, green, blue = frame.pixel(*RIGHT)
        assert frame.maxval == 1023 and red == green == blue and red != 514, frame

        (s.path / "config/stilra/config").write_text("")
        line(s.wm.stderr, b"config ok$")
        assert s.frame((*LEFT, 128), (*RIGHT, 128)).maxval == 255
        s.finish()


def outputs_nested():
    """Nested outputs show in two separate host windows and both get their first buffer."""
    with session() as host:
        config = host.path / "inner-config"
        config.write_text("output WM-2 {\n hdr = yes\n}\n")
        inner = host.process(
            [
                BIN / "wm",
                "--backend",
                "nested",
                "--socket",
                "inner",
                "--outputs",
                "2",
                "--size",
                "160x120",
                "--config",
                config,
            ],
            env={"WAYLAND_DEBUG": "client"},
            stdout=sp.PIPE,
            stderr=sp.PIPE,
        )
        assert inner.stdout.readline() == b"inner\n"
        line(inner.stderr, rb'\.set_title\(Some\("WM-1"\)\)')
        line(inner.stderr, rb'\.set_title\(Some\("WM-2"\)\)')
        line(inner.stderr, rb"wl_shm_pool@\d+\.create_buffer\(.* 1\)")
        first = re.search(rb"wl_surface@(\d+)\.attach", line(inner.stderr, rb"\.attach")).group(1)
        line(inner.stderr, rb"wl_shm_pool@\d+\.create_buffer\(.* 808669784\)")
        line(inner.stderr, rb"\.set_image_description\(")
        attach = rb"wl_surface@(\d+)\.attach"
        second = re.search(
            attach, line(inner.stderr, rb"wl_surface@(?!" + first + rb"\.)\d+\.attach")
        ).group(1)

        # A toplevel maps on the focused SDR head. Only that host window gets a buffer.
        client = host.process([HELPER, "150"], env={"WAYLAND_DISPLAY": "inner"}, stderr=sp.PIPE)
        next_surface = re.search(attach, line(inner.stderr, attach)).group(1)
        assert next_surface == first, (first, second, next_surface)
        line(client.stderr, b"frame done")
        inner.send_signal(signal.SIGUSR2)
        assert inner.wait() == 0
        host.finish()


MULTI_OUTPUT_FLOWS = (
    outputs_windows,
    outputs_workspaces,
    outputs_move_window,
    outputs_hotplug,
    outputs_panel,
    outputs_surface_leave,
    outputs_kms_layout,
    outputs_mixed_hdr,
    outputs_nested,
)
