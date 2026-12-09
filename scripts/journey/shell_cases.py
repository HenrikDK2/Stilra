"""Exercise session shell surfaces from the private desktop."""

import os
import re
import shlex
import shutil
import signal
import subprocess
import time
from contextlib import ExitStack, closing, contextmanager

from apps import application
from input_devices import EV_KEY, KEY_A, Fake
from lock_policy import check_fingerprint, check_password_cursor, helper_lifetime, lock_command
from pointer_feedback import allow_cursor_capture, check_power_menu_feedback
from session_io import log_lines
from visuals import TIMEOUT_SCALE, deadline, first_map, wm_event


EDGE = (1600, 130, 24, 24)
CENTER = (760, 340, 400, 360)
LOCK_ANSWER = (780, 560, 360, 48)
INDICATOR = (780, 850, 360, 170)
SIMULATED_DEVICE_LOSS = "Vulkan device lost: simulated VK_ERROR_DEVICE_LOST"
KEY_CAPS_LOCK, KEY_ENTER = 58, 28


def idle_lock_pid(desktop, offset):
    """Pid of the lock the compositor itself starts (never a PATH shim), from its own log.

    Its stdout is not a journey pipe, so the lock screen is judged by what it paints.
    """
    consumed = 0

    with ExitStack() as stack, deadline("idle lock did not start", 10):
        for row in log_lines(desktop.log.with_name("lock.log"), stack):
            consumed += len(row)

            if consumed > offset and (match := re.search(rb"pid=(\d+) .*msg=starting", row)):
                return int(match[1])


def wallpaper_pixel(desktop):
    return desktop.region(EDGE, lambda area: area.pixel(0, 0) == (34, 96, 142))


def changed(desktop, rect, before, minimum=20):
    return desktop.region(rect, lambda area: area.max_difference(before) > minimum)


@contextmanager
def shim(desktop, name, script):
    path = desktop.home / "bin" / name

    with path.open("x") as stream:
        stream.write("#!/bin/sh\n" + script)

    path.chmod(0o700)

    try:
        yield
    finally:
        path.unlink()


def installed(desktop, name):
    path = shutil.which(name, path=desktop.env["PATH"])
    assert path

    return shlex.quote(path)


@contextmanager
def configuration(desktop, extra):
    config = desktop.home / "config/stilra/config"
    original = config.read_text()

    with ExitStack() as stack:
        offset = desktop.log.stat().st_size
        rows = log_lines(desktop.log, stack)

        def replace(contents):
            nonlocal offset
            temporary = config.with_suffix(".journey")
            temporary.write_text(contents)
            temporary.replace(config)

            for row in rows:
                offset -= len(row)

                if offset < 0 and b"configuration reload finished" in row:
                    assert b'result="ok"' in row, row
                    return

        replace(original + extra)

        try:
            yield
        finally:
            replace(original)


def lock(desktop):
    def unlock(baseline, device_loss=None):
        empty_answer = desktop.until_frame(lambda _: True).crop(*LOCK_ANSWER)

        if device_loss is None:
            desktop.step("show a masked character on the fractional-scale lock screen")
        else:
            desktop.step(
                "show a masked character after Vulkan device loss",
                [
                    (
                        "renderer",
                        SIMULATED_DEVICE_LOSS,
                        "The test injects one failed Vulkan submit",
                    ),
                ],
            )
            device_loss.touch()

        desktop.text("j")
        first_answer = changed(desktop, LOCK_ANSWER, empty_answer, 35)

        if device_loss is not None:
            message = f"msg={SIMULATED_DEVICE_LOSS}\n".encode()
            next(row for row in log_lines(desktop.log, stack) if row.endswith(message))

        desktop.text("o")
        changed(desktop, LOCK_ANSWER, first_answer, 35)
        check_password_cursor(desktop, protocol)
        desktop.key("Ctrl+a")
        desktop.text("journey")
        desktop.key("Return")
        desktop.golden(CENTER, baseline, tolerance=2)

    marker = desktop.home / "lock-drawn"
    marker.touch()
    protocol = desktop.home / "lock-protocol"
    binary = installed(desktop, "lock")
    script, helper = lock_command(desktop, binary, marker, protocol)

    with shim(desktop, "lock", script), ExitStack() as stack:
        lines = log_lines(marker, stack)
        drawn = (line for line in lines if line == b"drawn\n")

        if not desktop.shot:
            wallpaper_pixel(desktop)

        before = desktop.until_frame(lambda _: True)
        baseline = before.crop(*CENTER)
        desktop.step("lock with Super+L and unlock with password")
        lock_path = desktop.home / "bin/lock"

        with configuration(desktop, f"\nkeybinds {{\n Mod+L = spawn {lock_path}\n}}\n"):
            desktop.key("Super+l")
            next(drawn)

            if desktop.shot:
                frame = desktop.shot.changed(desktop, before, CENTER)
                desktop.shot.save(frame, (650, 240, 620, 630))
                return

            changed(desktop, CENTER, baseline, 55)

        check_fingerprint(desktop, lines, CENTER, baseline)
        helper_lifetime(desktop, binary, helper, baseline, CENTER)

        desktop.step("idle lock and unlock")

        lock_log = desktop.log.with_name("lock.log")
        offset = lock_log.stat().st_size if lock_log.exists() else 0

        try:
            with configuration(desktop, "\nidle {\n dim = off\n lock = 1s\n screen-off = off\n}\n"):
                idle_client = idle_lock_pid(desktop, offset)
                changed(desktop, CENTER, baseline, 55)

            # Only the PATH shim records the protocol; a lock client that dies leaves the
            # session locked, so the shim client takes it over for the password flow.
            os.kill(idle_client, signal.SIGKILL)

            with subprocess.Popen([lock_path], env=desktop.env) as taker:
                next(drawn)
                device_loss = (
                    desktop.home / "lose-vulkan" if "WM_TEST_DEVICE_LOST" in desktop.env else None
                )
                unlock(baseline, device_loss)
                assert taker.wait(timeout=10 * TIMEOUT_SCALE) == 0
        finally:
            helper.unlink()


def caps_typing(desktop):
    desktop.step("toggle Caps Lock on and off while typing in foot")
    started = time.monotonic_ns()
    argv = ["foot", "-a", "caps-typing", "sh", "-c", 'IFS= read -r line; [ "$line" = "Aa" ]']

    with application(desktop, argv) as foot, closing(Fake(desktop.home / "keyboard")) as keyboard:
        first_map(desktop, rb'app_id=Some\("caps-typing"\)', started)
        keys = (KEY_CAPS_LOCK, KEY_A, KEY_CAPS_LOCK, KEY_A, KEY_ENTER)
        keyboard.send(
            time.monotonic_ns() // 1000,
            *((EV_KEY, key, value) for key in keys for value in (1, 0)),
        )
        assert foot.wait(timeout=4 * TIMEOUT_SCALE) == 0, "Caps Lock did not change typed case"


def osd(desktop):
    from pulse_case import pulse

    if desktop.shot and desktop.shot.state.startswith("microphone"):
        from microphone_case import microphone_shot

        return microphone_shot(desktop)

    if not desktop.shot:
        wallpaper_pixel(desktop)
        log_offset = desktop.log.stat().st_size

    base = desktop.until_frame(lambda _: True)

    if not desktop.shot:
        caps_typing(desktop)
        wallpaper_pixel(desktop)

    desktop.step("volume key changes volume and shows the indicator")

    with pulse(desktop.env) as events:
        started = time.monotonic_ns()
        desktop.key("code115")
        assert events.readline() == b"volume 36044\n"

        if desktop.shot:
            frame = desktop.shot.changed(desktop, base, INDICATOR)
            desktop.shot.save(frame, INDICATOR)
            wm_event(desktop, rb'exe="[^"]*/osd" msg=client disconnected', started)
            return

        changed(desktop, INDICATOR, base.crop(*INDICATOR))
        wm_event(desktop, rb"category=launch command=.*osd.*volume-up.*msg=exit status: 0", started)

        with desktop.log.open("rb") as log:
            log.seek(log_offset)
            rows = log.readlines()

        maps = [row for row in rows if b'namespace="osd"' in row and b"msg=first map" in row]
        osd_log = desktop.log.with_name("osd.log").read_bytes()
        caps = [row for row in osd_log.splitlines() if b'args=["caps",' in row]
        assert not caps and len(maps) == 1, f"Caps Lock opened a desktop OSD: {caps or maps}"
        desktop.golden(INDICATOR, base.crop(*INDICATOR), tolerance=2)

    from microphone_case import microphone

    microphone(desktop)

    desktop.step("brightness key shows indicator")
    root = desktop.env["WM_PANEL_BACKLIGHT_ROOT"]
    script = f'OSD_BACKLIGHT_ROOT={shlex.quote(root)} exec {installed(desktop, "osd")} "$@"\n'
    osd_path = desktop.home / "bin/osd"
    bindings = (
        "\nkeybinds {\n"
        f" XF86MonBrightnessUp = spawn {osd_path} brightness-up\n"
        f" Mod+Escape = spawn {osd_path} power\n"
        "}\n"
    )

    with shim(desktop, "osd", script), configuration(desktop, allow_cursor_capture(bindings)):
        desktop.key("code225")
        changed(desktop, INDICATOR, base.crop(*INDICATOR))
        desktop.golden(INDICATOR, base.crop(*INDICATOR), tolerance=2)

        desktop.step("open and cancel power menu")
        desktop.key("Super+Escape")
        changed(desktop, CENTER, base.crop(*CENTER))
        check_power_menu_feedback(desktop)
        desktop.key("Escape")
        desktop.golden(CENTER, base.crop(*CENTER), tolerance=2)
