"""Xwayland accelerates X11 clients when a render node exists (`xwayland-dri3`).

Xwayland started with `-shm` has no glamor and so no DRI3: every X11 GL client logs
"DRI3 error: Could not get DRI3 device" and renders in software. With a render node the
server must advertise DRI3; without one (cloud sandbox, headless) it stays on shm and the
window must still present correct pixels. The client reports the extension through a file.

`xwayland-glamor-fallback` forces the glamor path through a fake Xwayland that fails without
`-shm`: the compositor must restart it once on shm and still serve the first X11 client.
"""

import os
import sys
import time
from pathlib import Path

from visuals import config_edit, deadline

BLUE = (0, 0, 255)
FAKE = Path(__file__).with_name("xwayland_glamor_fake")
WARNING = ("app", "Xwayland with glamor failed to start; restarting with -shm", "the fallback")


def has_blue(frame):
    return any(
        frame.pixel(x, y) == BLUE
        for y in range(0, frame.height, 4)
        for x in range(0, frame.width, 4)
    )


def present(desktop, name):
    """Run the blue X11 client; return what it reports about DRI3."""
    script = Path(__file__).with_name("x11_dri3.py")
    fifo = desktop.home / f"{name}.fifo"
    result = desktop.home / f"{name}.result"
    os.mkfifo(fifo)
    rules = f"""
app journey-{name} {{
 workspace = 2
 start = {sys.executable} {script} journey-{name} {fifo} {result}
}}
"""

    with config_edit(desktop, lambda config: config + rules):
        with deadline("the X11 window did not present blue pixels on workspace 2"):
            desktop.until_frame(has_blue, trigger=lambda: desktop.key("Super+2"))

        with deadline("the X11 client never reported DRI3 support"):
            while not (result.exists() and result.read_text().endswith("\n")):
                time.sleep(0.1)

        got = result.read_text().strip()

        with open(fifo, "wb") as trigger:
            trigger.write(b"x")

    return got


def xwayland_dri3(desktop):
    node = Path("/dev/dri/renderD128").exists()
    desktop.step(f"Xwayland advertises DRI3 iff a render node exists (node: {node})")
    got = present(desktop, "x11-dri3")
    assert got == f"dri3={int(node)}", f"DRI3 {got}, render node present: {node}"


def xwayland_glamor_fallback(desktop):
    desktop.step(
        "a glamor Xwayland that fails to start is retried once on shm",
        rules=(WARNING,),
    )
    assert present(desktop, "x11-glamor-fallback") == "dri3=0"
    starts = (desktop.home / "xwayland-argv").read_text().splitlines()
    assert len(starts) == 2, starts
    assert "-shm" not in starts[0].split() and "-shm" in starts[1].split(), starts
