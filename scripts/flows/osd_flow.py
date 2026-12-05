"""osd flows: indicator popup, hardware key bindings and the power menu against a headless wm.

A fake Pulse server, a fake brightness directory and a fake logind on a private bus stand in
for the system. Synchronization: protocol trace lines, bus lines and process exit.
"""

import os
import re
import stat

from flow_session import BIN, line, scratch, session
from osd_fixture import (
    FONT_CONFIG,
    LOGIND,
    endpoint,
    logind,
    maybe_dump,
    osd,
    pulse,
)
from panel_audio_fixture import SET_SINK_MUTE, SET_SOURCE_MUTE
from panel_drawer_flow import click, hover

# Colors painted by osd (stilra-ui dark theme).
ACCENT = (245, 165, 36)

# Wait until the compositor has consumed the popup buffer before dumping pixels.
POPUP_READY = rb"<- wl_buffer@.*\.release"
FILL_PROBE = (100, 144)

# Power menu on a 640x480 output: the 320 px card is centered; rows are 52 px apart.
SIZE = ("--size", "640x480")
# The pointer injector maps coordinates onto this extent.
POINTER_SPACE = {"WM_BENCH_SIZE": "640x480"}
LAYER_ROOT = rb"get_layer_surface\(zwlr_layer_surface_v1@\d+, wl_surface@(\d+)"
KEYBOARD_ENTERED = rb"wl_keyboard.*enter"
RETURN_PRESSED = rb"wl_keyboard@\d+\.key, \(\d+, \d+, 28, 1\)"
POINTER_SEEN = rb"wl_pointer.*(enter|motion)"
ROW_CENTER_X = 320
FIRST_ROW_CENTER_Y = 140
ROW_STEP = 52

# evdev codes of the hardware keys wm binds by default.
VOLUME_UP, MUTE = "code115", "code113"
BRIGHTNESS_UP = "code225"
CAPS_LOCK = "code58"

LOGIND_ENV = LOGIND.encode()


def with_path(extra=None):
    """Session environment that finds `osd` the way a `spawn osd` binding does."""
    return {"PATH": f"{BIN}:{os.environ['PATH']}", **(extra or {})}


def osd_volume():
    """Volume keys change the sink volume; the popup shows the level and takes later commands."""
    with session(config=FONT_CONFIG) as s, endpoint(s) as listener:
        before = s.pixels()
        popup = osd(s, "volume-up", debug=True)

        with pulse(listener) as peer:
            # 50% + 5%.
            assert peer.volume_request() == 55 * 65536 // 100
            line(popup.stderr, POPUP_READY)
            frame = s.frame()
            assert frame.pixel(*FILL_PROBE) == ACCENT
            assert bytes(frame.data) != before
            maybe_dump(s, "osd-volume")

            # A second command reaches the running popup: same Pulse connection.
            assert osd(s, "volume-down").wait() == 0
            assert peer.volume_request() == 45 * 65536 // 100

            assert osd(s, "mute").wait() == 0
            assert peer.mute_request(SET_SINK_MUTE) is True

            assert osd(s, "mic-mute").wait() == 0
            assert peer.mute_request(SET_SOURCE_MUTE) is True
            maybe_dump(s, "osd-mic")


def osd_hide():
    """The popup hides itself: the process exits, the screen returns to the background."""
    env = {"WM_TEST_TIME_SCALE": "1000"}

    with session(config=FONT_CONFIG, env=env) as s, endpoint(s) as listener:
        before = s.pixels()
        popup = osd(s, "volume-up")

        with pulse(listener) as peer:
            peer.volume_request()
            assert popup.wait() == 0

        assert not (s.path / "osd.sock").exists()
        assert s.pixels() == before


def osd_keys():
    """The default wm key bindings start osd: volume up, then mute through the same popup."""
    with session(config=FONT_CONFIG, env=with_path()) as s, endpoint(s) as listener:
        s.send(VOLUME_UP)

        with pulse(listener) as peer:
            assert peer.volume_request() == 55 * 65536 // 100
            s.send(MUTE)
            assert peer.mute_request(SET_SINK_MUTE) is True


def osd_brightness():
    """Brightness goes through logind SetBrightness on the session; the popup shows the level."""
    with scratch("osd-backlight-") as root, logind() as (bus_env, call):
        device = root / "fake"
        device.mkdir()
        (device / "max_brightness").write_text("100\n")
        (device / "brightness").write_text("40\n")
        env = {**bus_env, "OSD_BACKLIGHT_ROOT": str(root)}

        with session(config=FONT_CONFIG, env=env) as s:
            popup = osd(s, "brightness-up", debug=True)
            call("SetBrightness", ['string "backlight"', 'string "fake"', "uint32 45"])
            line(popup.stderr, POPUP_READY)
            assert s.frame().pixel(*FILL_PROBE) != (0, 0, 0)
            maybe_dump(s, "osd-brightness")


def osd_caps_layout():
    """Caps Lock and layout name popups draw without a device."""
    with session(config=FONT_CONFIG) as s:
        popup = osd(s, "caps", "on", debug=True)
        line(popup.stderr, POPUP_READY)
        caps = s.frame()
        maybe_dump(s, "osd-caps")

        assert osd(s, "layout", "English (US)").wait() == 0
        line(popup.stderr, POPUP_READY)
        assert s.frame() != caps
        maybe_dump(s, "osd-layout")


def power_menu(s, env=None):
    """Start `osd power`, wait until it is drawn and holds keyboard focus."""
    menu = osd(s, "power", debug=True, env=env)
    root = re.search(LAYER_ROOT, line(menu.stderr, LAYER_ROOT)).group(1)
    commit = rb"wl_surface@" + root + rb"\.commit\(\)"
    line(menu.stderr, rb"\.ack_configure\(")
    line(menu.stderr, commit)
    line(menu.stderr, KEYBOARD_ENTERED)

    return menu, commit


def click_menu(s, menu, x, y):
    """Move onto the menu, wait until it saw the pointer, then click there."""
    hover(s, str(x), str(y))
    line(menu.stderr, POINTER_SEEN)
    click(s, str(x), str(y))


def row_y(index):
    return FIRST_ROW_CENTER_Y + index * ROW_STEP


def osd_power_confirm():
    """Power off asks first; confirming calls logind PowerOff."""
    with logind() as (bus_env, call), session(*SIZE, config=FONT_CONFIG, env=bus_env) as s:
        menu, commit = power_menu(s)
        maybe_dump(s, "power-list")

        for key in ["Down"] * 4 + ["Return"]:
            s.send(key)

        line(menu.stderr, RETURN_PRESSED)
        line(menu.stderr, commit)
        maybe_dump(s, "power-confirm")
        s.send("Right")
        s.send("Return")
        call("PowerOff", ["boolean true"])
        assert menu.wait() == 0


def osd_power_click():
    """A click on Suspend runs it without asking."""
    with logind() as (bus_env, call):
        env = {**bus_env, **POINTER_SPACE}

        with session(*SIZE, config=FONT_CONFIG, env=env) as s:
            menu, _ = power_menu(s)
            click_menu(s, menu, ROW_CENTER_X, row_y(2))
            call("Suspend", ["boolean true"])
            assert menu.wait() == 0


def closes_menu(close):
    """The menu covers the screen, `close(s, menu)` ends it with exit 0 and the screen returns."""
    with session(*SIZE, config=FONT_CONFIG, env=POINTER_SPACE) as s:
        before = bytes(s.frame().data)
        menu, _ = power_menu(s)
        assert bytes(s.frame().data) != before

        close(s, menu)
        assert menu.wait() == 0
        assert bytes(s.frame().data) == before


def osd_power_escape():
    """Escape closes the menu."""
    closes_menu(lambda s, menu: s.send("Escape"))


def osd_power_outside():
    """A click outside the card closes the menu."""
    closes_menu(lambda s, menu: click_menu(s, menu, 10, 10))


def osd_power_lock():
    """Lock starts the lock program."""
    with scratch("osd-lock-") as root:
        fifo = root / "locked"
        os.mkfifo(fifo)
        program = root / "lock"
        program.write_text(f"#!/bin/sh\necho locked > {fifo}\n")
        program.chmod(program.stat().st_mode | stat.S_IXUSR)

        with session(*SIZE, config=FONT_CONFIG) as s:
            menu, _ = power_menu(s, {"OSD_LOCK": str(program)})
            s.send("Return")

            with open(fifo) as locked:
                assert locked.readline() == "locked\n"

            assert menu.wait() == 0


def osd_caps_key():
    """Each Caps Lock press starts `osd caps` with the new state; the key is not swallowed."""
    with scratch("osd-caps-") as root:
        fifo = root / "arguments"
        os.mkfifo(fifo)
        program = root / "osd"
        program.write_text(f'#!/bin/sh\necho "$@" > {fifo}\n')
        program.chmod(program.stat().st_mode | stat.S_IXUSR)

        with session(env={"PATH": f"{root}:{os.environ['PATH']}"}) as s:
            for key, state in ((f"Caps+{CAPS_LOCK}", "off"), (CAPS_LOCK, "on")):
                s.send(key)

                with open(fifo) as arguments:
                    assert arguments.readline() == f"caps {state}\n"

            trace = s.finish()

        assert trace.count(["key_in", "58:1"]) == 2, trace


def osd_layout_key():
    """The layout shortcut opens the indicator with the new layout."""
    with scratch("osd-layout-") as root:
        fifo = root / "arguments"
        os.mkfifo(fifo)
        program = root / "osd"
        program.write_text(
            f'#!/bin/sh\necho "$@" > {fifo}\nWAYLAND_DEBUG=1 exec "{BIN / "osd"}" "$@"\n'
        )
        program.chmod(0o700)

        with session(
            config=FONT_CONFIG + "\nkeyboard-layouts = us,de\n",
            env={"PATH": f"{root}:{os.environ['PATH']}"},
        ) as s:
            s.send("Super+Shift+Space")

            with open(fifo) as arguments:
                assert arguments.readline() == "layout de\n"

            line(s.app_log("osd"), POPUP_READY)
            trace = s.finish()

        assert ["keyboard-layout", "1", "de"] in trace, trace


def osd_power_logout():
    """Log out asks first, then ends the compositor."""
    with session(*SIZE, config=FONT_CONFIG) as s:
        menu, commit = power_menu(s)

        for key in ["Down", "Return"]:
            s.send(key)

        line(menu.stderr, RETURN_PRESSED)
        line(menu.stderr, commit)
        s.send("Right")
        s.send("Return")
        assert menu.wait() == 0
        assert s.wm.wait() == 0


def named_flows():
    """Flow name -> flow, for `session-smoke`."""
    flows = (
        osd_volume,
        osd_hide,
        osd_keys,
        osd_brightness,
        osd_caps_layout,
        osd_caps_key,
        osd_layout_key,
        osd_power_confirm,
        osd_power_click,
        osd_power_escape,
        osd_power_outside,
        osd_power_lock,
        osd_power_logout,
    )

    return {flow.__name__.replace("_", "-"): flow for flow in flows}
