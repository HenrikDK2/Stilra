"""Exercise session shell surfaces from the private desktop."""

import shlex
import shutil
import subprocess
from contextlib import ExitStack, contextmanager

from session_io import log_lines


EDGE = (1600, 130, 24, 24)
CENTER = (760, 340, 400, 360)
INDICATOR = (780, 850, 360, 170)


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
    # unix_chkpwd's NUL-terminated password interface, without PAM or a host account.
    helper = desktop.home / "check-journey-password"
    helper.write_text(
        "#!/usr/bin/env python3\nimport sys\nsys.exit(sys.stdin.buffer.read() != b'journey\\0')\n"
    )
    helper.chmod(0o700)

    def unlock(baseline):
        desktop.text("journey")
        desktop.key("Return")
        desktop.golden(CENTER, baseline, tolerance=2)

    marker = desktop.home / "lock-drawn"
    marker.touch()
    script = (
        f"LOCK_HELPER={shlex.quote(str(helper))} exec {installed(desktop, 'lock')} "
        f">> {shlex.quote(str(marker))}\n"
    )

    with shim(desktop, "lock", script), ExitStack() as stack:
        drawn = (line for line in log_lines(marker, stack) if line == b"drawn\n")
        wallpaper_pixel(desktop)
        baseline = desktop.until_frame(lambda _: True).crop(*CENTER)
        desktop.step("lock with Super+L and unlock with password")
        lock_path = desktop.home / "bin/lock"

        with configuration(desktop, f"\nkeybinds {{\n Mod+L = spawn {lock_path}\n}}\n"):
            desktop.key("Super+l")
            next(drawn)
            changed(desktop, CENTER, baseline, 55)
            unlock(baseline)

        desktop.step("idle lock and unlock")

        try:
            with configuration(desktop, "\nidle {\n dim = off\n lock = 1s\n screen-off = off\n}\n"):
                next(drawn)
                changed(desktop, CENTER, baseline, 55)

            unlock(baseline)
        finally:
            helper.unlink()


def osd(desktop):
    from pulse_case import pulse

    wallpaper_pixel(desktop)
    base = desktop.until_frame(lambda _: True)
    desktop.step("volume key changes volume and shows the indicator")

    with pulse(desktop.env) as events:
        desktop.key("code115")
        assert events.readline() == b"volume 36044\n"
        changed(desktop, INDICATOR, base.crop(*INDICATOR))
        desktop.golden(INDICATOR, base.crop(*INDICATOR), tolerance=2)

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

    with shim(desktop, "osd", script), configuration(desktop, bindings):
        desktop.key("code225")
        changed(desktop, INDICATOR, base.crop(*INDICATOR))
        desktop.golden(INDICATOR, base.crop(*INDICATOR), tolerance=2)

        desktop.step("open and cancel power menu")
        desktop.key("Super+Escape")
        changed(desktop, CENTER, base.crop(*CENTER))
        desktop.key("Escape")
        desktop.golden(CENTER, base.crop(*CENTER), tolerance=2)


def calibrate(desktop):
    desktop.step("open calibration and advance to peak clipping")
    baseline = wallpaper_pixel(desktop)
    rect = (320, 450, 32, 32)
    before = desktop.until_frame(lambda _: True).crop(*rect)
    config = desktop.home / "calibration"
    config.write_text("output {\n scale = 1.15\n}\n")
    argv = ["wm-calibrate", "--config", config]

    with subprocess.Popen(argv, env=desktop.env) as process:
        try:
            paper = changed(desktop, rect, before)
            desktop.key("Return")
            changed(desktop, rect, paper)
            desktop.step("cancel calibration without saving")
            desktop.key("Escape")
            assert process.wait(timeout=10) == 0
        finally:
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=10)

    desktop.golden(EDGE, baseline, tolerance=2)
    assert config.read_text() == "output {\n scale = 1.15\n}\n"
