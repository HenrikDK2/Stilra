"""X11 input hooks see mouse buttons pressed over Wayland-native windows (`xwayland-buttons`).

Discord and similar X11 clients record mouse buttons from XInput2 raw events on the root. With
a Wayland-native window focused Xwayland never got the button, so nothing was recorded.
"""

import sys
import time
from contextlib import ExitStack
from pathlib import Path

from visuals import config_edit, deadline
from window_tiling import FOOT, FOOT_MAP, client

LABEL = "journey-x11-buttons"
SIDE, EXTRA = 275, 276


def lines(log):
    return log.read_text().splitlines()


def click(desktop, button):
    desktop.pointer(f"button {button} down", "sleep 80", f"button {button} up", "sleep 80")


def hook_only(desktop):
    desktop.step("a window-less X11 hook starts Xwayland and sees buttons and keys")
    log = desktop.home / "x11-hook.log"
    script = Path(__file__).with_name("x11_buttons.py")
    rules = f"""
app {LABEL}-hook {{
 workspace = 2
 start = {sys.executable} {script} {LABEL} {log} bare
}}
"""

    with ExitStack() as stack:
        stack.enter_context(config_edit(desktop, lambda config: config + rules))
        desktop.key("Super+2")

        with deadline("the window-less X11 hook never became ready"):
            while not log.exists() or lines(log) != ["ready"]:
                time.sleep(0.1)

        client(stack, desktop, FOOT, FOOT_MAP)
        desktop.pointer("move 400 500", "sleep 100")
        click(desktop, "left")
        time.sleep(0.5)
        log.write_text("ready\n")
        click(desktop, SIDE)
        desktop.key("a")
        time.sleep(1)
        # Default `--xwayland-keys rules`: keys reach only windows with a rule, so a hook
        # without a window records buttons but no keys.
        assert lines(log) == ["ready", "raw press 8", "raw release 8"], lines(log)


def xwayland_buttons(desktop):
    hook_only(desktop)
    desktop.step("an X11 raw-event listener sees side buttons pressed over a native window")
    log = desktop.home / "x11-buttons.log"
    script = Path(__file__).with_name("x11_buttons.py")

    rules = f"""
app {LABEL} {{
 workspace = 2
 start = {sys.executable} {script} {LABEL} {log}
}}
"""

    with ExitStack() as stack:
        stack.enter_context(config_edit(desktop, lambda config: config + rules))
        desktop.key("Super+2")

        with deadline("the X11 listener never became ready"):
            while not log.exists() or lines(log) != ["ready"]:
                time.sleep(0.1)

        client(stack, desktop, FOOT, FOOT_MAP)
        desktop.pointer("move 400 500", "sleep 100")
        click(desktop, "left")
        time.sleep(0.5)
        log.write_text("ready\n")
        click(desktop, "left")
        click(desktop, "right")
        click(desktop, SIDE)
        click(desktop, EXTRA)
        click(desktop, "middle")
        time.sleep(1)
        # X buttons 8 and 9 for BTN_SIDE and BTN_EXTRA, 2 for the middle button. Raw only: the
        # listener's window is not under Xwayland's pointer, and left/right never go to it.
        want = ["ready"]

        for detail in (8, 9, 2):
            want += [f"raw press {detail}", f"raw release {detail}"]

        assert lines(log) == want, lines(log)
