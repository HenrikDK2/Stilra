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
from pointer_flows import NESTED_FLOAT
from session_io import recorded_frames

FONT = Path(__file__).resolve().parents[2] / "libs/font/tests/fixtures/NotoSans.ttf"
CONFIG = f"panel {{\n    font = {FONT}\n    mono = {FONT}\n}}\n"
NOTIFICATIONS = "org.freedesktop.Notifications"
# The host output and the nested window, centered on it.
HOST = (640, 480)
NESTED = (400, 360)
ORIGIN = ((HOST[0] - NESTED[0]) // 2, (HOST[1] - NESTED[1]) // 2)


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
        env = {"WM_TEST_ANIMATION_FRAMES": str(frames_dir)}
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

            frames.close()

            # A panel that dies is reported with its exit status, then restarted.
            (panel,) = [pid for pid in children(nested.pid) if command(pid) == "panel"]
            os.kill(panel, signal.SIGKILL)
            line(nested.stderr, rb"^panel exited with signal: 9")
            nested.send_signal(signal.SIGTERM)
            assert nested.wait() == 0
            s.finish()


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
