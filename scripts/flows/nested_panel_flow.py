"""A nested wm inside a private headless wm starts its panel, which draws inside the nested window.

The session bus already has an `org.freedesktop.Notifications` owner, like a host desktop:
the panel must still start and draw, with notifications degraded.
"""

import os
import signal
import subprocess as sp
from pathlib import Path

from flow_session import BIN, line, scratch, session
from frame_pixels import Frame
from panel_drawer_flow import click
from pointer_flows import NESTED_FLOAT
from session_io import dump_frame, recorded_frames

FONT = Path(__file__).resolve().parents[2] / "libs/toolkit/font/tests/fixtures/NotoSans.ttf"
CONFIG = f"panel {{\n    font = {FONT}\n    mono = {FONT}\n}}\n"
NOTIFICATIONS = "org.freedesktop.Notifications"
# The host output and the nested window, centered on it.
HOST = (640, 480)
NESTED = (400, 360)
ORIGIN = ((HOST[0] - NESTED[0]) // 2, (HOST[1] - NESTED[1]) // 2)
# Second switcher pill in host pixels, left of its number.
PILL = (ORIGIN[0] + 8 + 16 + 6, ORIGIN[1] + 8 + 12 + 30 + 12)


def session_bus(s):
    """Starts the session bus the flow session points at; returns once it accepts clients."""
    address = s.env["DBUS_SESSION_BUS_ADDRESS"]
    config = s.env.get("DBUS_TEST_SESSION_CONFIG")
    broker = s.process(
        [
            "dbus-daemon",
            f"--config-file={config}" if config else "--session",
            "--nofork",
            "--print-address=1",
            f"--address={address}",
        ],
        stdout=sp.PIPE,
        stderr=sp.DEVNULL,
    )
    line(broker.stdout, b"unix:path=")


def take_notifications(s):
    """Another client owns the notification name before the nested wm starts."""
    monitor = s.process(
        [
            "dbus-monitor",
            f"type='signal',member='NameOwnerChanged',arg0='{NOTIFICATIONS}'",
        ],
        stdout=sp.PIPE,
    )
    line(monitor.stdout, b"NameAcquired")
    s.process(["dbus-test-tool", "black-hole", "--session", f"--name={NOTIFICATIONS}"])
    line(monitor.stdout, NOTIFICATIONS.encode())


def nested_panel():
    with scratch("wm-frames-") as frames_dir:
        # The injected pointer moves in the host output's coordinates.
        env = {"WM_TEST_ANIMATION_FRAMES": str(frames_dir), "WM_BENCH_SIZE": f"{HOST[0]}x{HOST[1]}"}
        size = f"{HOST[0]}x{HOST[1]}"

        with session("--size", size, env=env, config=NESTED_FLOAT) as s:
            session_bus(s)
            take_notifications(s)
            config = s.path / "nested-config/stilra/config"
            config.parent.mkdir(parents=True)
            config.write_text(CONFIG)
            frames = recorded_frames(frames_dir)
            nested_env = {
                "XDG_CONFIG_HOME": str(s.path / "nested-config"),
                "XDG_CACHE_HOME": str(s.path / "nested-cache"),
                "WM_TEST_COMPANIONS": None,
                "WM_TEST_ANIMATION_FRAMES": None,
            }
            nested = s.process(
                [
                    BIN / "wm",
                    "--backend",
                    "nested",
                    "--mod",
                    "alt",
                    "--socket",
                    "inner",
                    "--size",
                    f"{NESTED[0]}x{NESTED[1]}",
                ],
                env=nested_env,
                stdout=sp.PIPE,
                stderr=sp.PIPE,
            )
            assert nested.stdout.readline() == b"inner\n"

            # Each host frame is checked as it lands; a panel that never draws hangs the flow.
            for ppm in frames:
                last = Frame.parse(ppm)

                if rail_visible(last):
                    break

            # The nested panel's calendar popup and dashboard appear through the host.
            calendar = (ORIGIN[0] + 250, ORIGIN[1] + 200)
            dashboard = (ORIGIN[0] + 250, ORIGIN[1] + NESTED[1] - 40)

            for keys, spot in (("alt+n", calendar), ("Escape", calendar), ("alt+s", dashboard)):
                before = last.pixel(*spot)
                s.send(keys)

                for ppm in frames:
                    last = Frame.parse(ppm)

                    if last.pixel(*spot) != before:
                        break

            # A click on the second workspace pill, through the host pointer into the nested
            # wm, makes that pill the active (accent) one.
            before = last.pixel(*PILL)
            assert not is_accent(before)
            click(s, str(PILL[0] + 14), str(PILL[1]))

            for ppm in frames:
                if is_accent(Frame.parse(ppm).pixel(*PILL)):
                    break

            frames.close()

            # A panel that dies is reported with its exit status, then restarted.
            (panel,) = [pid for pid in children(nested.pid) if command(pid) == "panel"]
            os.kill(panel, signal.SIGKILL)
            line(nested.stderr, rb" msg=panel exited with signal: 9(?: \(SIGKILL\))?$")
            nested.send_signal(signal.SIGTERM)
            assert nested.wait() == 0
            s.finish()


def is_accent(pixel):
    """Amber fill of the active pill, with or without the hover tint."""
    red, green, blue = pixel

    return red > 200 and 140 < green < 200 and blue < 90


def rail_visible(frame):
    """The nested window shows, and its left edge holds the panel rail in another color."""
    window = frame.pixel(ORIGIN[0] + NESTED[0] // 2, ORIGIN[1] + NESTED[1] // 2)
    host = frame.pixel(4, 4)
    rail = frame.pixel(ORIGIN[0] + 44, ORIGIN[1] + NESTED[1] - 60)

    return window != host and rail not in (window, host)


def children(pid):
    """Process IDs of the direct children of `pid`'s main thread."""
    return [int(word) for word in Path(f"/proc/{pid}/task/{pid}/children").read_text().split()]


def command(pid):
    return Path(f"/proc/{pid}/comm").read_text().strip()


def scaled_panel(scale, integer_fallback=False):
    """A scaled host receives native pixels, including the panel's workspace labels."""
    host_config = NESTED_FLOAT + f"output {{\n    scale = {scale}\n}}\n"
    host_size = (960, 640)

    with scratch("wm-frames-") as directory:
        env = {"WM_TEST_ANIMATION_FRAMES": str(directory), "WM_BENCH_SIZE": "960x640"}

        if integer_fallback:
            env["WM_TEST_NO_FRACTIONAL_SCALE"] = "1"

        with session("--size", "960x640", env=env, config=host_config) as host:
            session_bus(host)
            config = host.path / "inner.config"
            config.write_text(CONFIG)
            dump = host.path / "inner.ppm"
            protocol = host.path / "host-protocol"
            frames = recorded_frames(directory)

            with protocol.open("wb") as log:
                child = host.process(
                    [
                        BIN / "wm",
                        "--backend",
                        "nested",
                        "--socket",
                        "inner",
                        "--size",
                        "400x220",
                        "--config",
                        config,
                        "--dump",
                        dump,
                    ],
                    env={
                        "WM_TEST_COMPANIONS": None,
                        "WM_TEST_ANIMATION_FRAMES": None,
                        "WM_TEST_NO_FRACTIONAL_SCALE": None,
                        "WAYLAND_DEBUG": "client",
                    },
                    stdout=sp.PIPE,
                    stderr=log,
                )

            assert child.stdout.readline() == b"inner\n"
            expected = (round(400 * scale), round(220 * scale))
            origin = tuple((outer - inner) // 2 for outer, inner in zip(host_size, expected))
            x, y = origin

            for ppm in frames:
                outer = Frame.parse(ppm)

                rail = outer.pixel(x + round(44 * scale), y + round(150 * scale))
                window = outer.pixel(x + round(100 * scale), y + round(150 * scale))

                if rail not in (window, outer.pixel(0, 0)):
                    break

            fd = os.pidfd_open(child.pid)

            try:
                inner = Frame.parse(dump_frame(fd, dump))
            finally:
                os.close(fd)

            assert (inner.width, inner.height) == expected
            # The first workspace number has antialiased edges against its accent fill.
            label = tuple(round(value * scale) for value in (38, 21, 12, 14))
            lx, ly, lw, lh = label
            stem = inner.crop(lx, ly, lw, lh)
            assert len(set(zip(stem.data[::3], stem.data[1::3], stem.data[2::3]))) > 2
            assert outer.crop(x + lx, y + ly, lw, lh) == stem

            pill_x = x + round((PILL[0] - ORIGIN[0]) * scale)
            pill_y = y + round((PILL[1] - ORIGIN[1]) * scale)
            assert not is_accent(outer.pixel(pill_x, pill_y))
            click(host, str(pill_x + round(14 * scale)), str(pill_y))

            for ppm in frames:
                if is_accent(Frame.parse(ppm).pixel(pill_x, pill_y)):
                    break

            frames.close()
            child.terminate()
            assert child.wait() == 0
            host.finish()

            wire = protocol.read_text()

            if integer_fallback:
                assert f".set_buffer_scale({scale})" in wire
            else:
                assert ".set_destination(400, 220)" in wire

            assert f", 0, {expected[0]}, {expected[1]}, {expected[0] * 4}, 1)" in wire
