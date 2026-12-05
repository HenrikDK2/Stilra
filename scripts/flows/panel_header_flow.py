"""Dashboard session actions against a headless compositor."""

from shutil import which

from flow_session import BIN, line, scratch
from panel_dashboard_geometry import CONTENT_WIDTH, CONTENT_X, HEADER_HEIGHT, Dashboard
from panel_fixture import started
from panel_geometry import chevron_center

HEIGHT = 360
SIZE = f"448x{HEIGHT}"


def fixture_path(root):
    (root / "dbus-daemon").symlink_to(which("dbus-daemon"))

    return {"PATH": str(root)}


def open_header(fixture, *buttons):
    fixture.rail_ready(chevron_center(HEIGHT))
    fixture.key("Super+s")
    fixture.until(lambda frame: all(fixture.has_icon(frame, button) for button in buttons))


def header_actions():
    layout = Dashboard(HEIGHT, toggles=2, sliders=1, header=True, media=False)
    right = CONTENT_X + CONTENT_WIDTH
    center_y = layout.top + layout.header_y + HEADER_HEIGHT // 2

    return (right - 56, center_y), (right - 16, center_y)


def panel_dashboard_actions():
    """Both actions fit in the header and Power opens the real menu."""
    with scratch("panel-actions-") as root:
        lock = root / "lock"
        lock.write_text("#!/bin/sh\nexit 0\n")
        lock.chmod(0o700)
        osd = root / "osd"
        osd.write_text(
            f'#!/bin/sh\nWAYLAND_DEBUG=1 "{BIN / "osd"}" "$@" && echo "power menu closed" >&2\n'
        )
        osd.chmod(0o700)
        env = fixture_path(root)

        with started("notify", size=SIZE, extra_env=env) as fixture:
            fixture.event(rb"^notify sent")
            lock_button, power_button = header_actions()
            open_header(fixture, lock_button, power_button)
            fixture.pointer.click(power_button)
            power_log = fixture.current.app_log("osd")
            line(power_log, rb"get_layer_surface.*power")
            line(power_log, rb"wl_keyboard.*enter")
            fixture.key("Escape")
            line(power_log, rb"^power menu closed$")


def panel_dashboard_without_power():
    """With only the lock helper, the lock button takes the rightmost slot."""
    with scratch("panel-lock-") as root:
        lock = root / "lock"
        lock.write_text("#!/bin/sh\necho 'lock helper started' >&2\n")
        lock.chmod(0o700)
        env = fixture_path(root)

        with started("notify", size=SIZE, extra_env=env) as fixture:
            fixture.event(rb"^notify sent")
            fixture.panel.wait(rb"\.session_actions, \(1, 0\)")
            former_lock, lock_button = header_actions()
            open_header(fixture, lock_button)
            assert not fixture.has_icon(fixture.frame(), former_lock)
            fixture.pointer.click(lock_button)
            line(fixture.current.app_log("lock"), rb"^lock helper started$")
