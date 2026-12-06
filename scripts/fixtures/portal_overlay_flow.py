"""Real wm-portal overlays on a private bus: PickColor loupe and GlobalShortcuts approval.

`examples/portal-frontend` stands in for xdg-desktop-portal and prints one line per
answer or signal. Overlay repaints are awaited through the overlay's own
`wl_buffer.release` events; keys and pointer events come from `wm-bench`.
"""

import subprocess as sp
from contextlib import contextmanager

from flow_session import BIN, line
from picker_flow import released

SESSION = "/org/freedesktop/portal/desktop/session/1_1/flow"
# Theme `danger` token: the conflict note of the approval dialog.
DANGER = bytes.fromhex("ff6b5e")
LOUPE = 110


@contextmanager
def frontend(s):
    """The stand-in portal frontend; `ask(command, pattern)` sends and waits for a line."""
    p = s.process(
        [BIN / "examples/portal-frontend"], stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.DEVNULL
    )
    line(p.stdout, rb"ready")

    def send(command):
        p.stdin.write(f"{command}\n".encode())
        p.stdin.flush()

    def expect(pattern):
        return line(p.stdout, pattern).decode().split()

    p.send = send
    p.expect = expect

    yield p


def request_picker(s, screenshot=False, index=0):
    """Ask the real portal to open its picker."""
    if not hasattr(s, "picker_frontend"):
        s.picker_frontend = s.stack.enter_context(frontend(s))

    portal = s.picker_frontend

    if screenshot:
        portal.send("screenshot")
    else:
        target = f"{SESSION}{index} org.example.Picker"

        for command in ["create", "select"]:
            portal.send(f"{command} {target}")
            assert portal.expect(rb"^session ") == ["session", "0"]

        portal.send(f"share {target}")


def open_picker(s, screenshot=False):
    """Request the picker and wait for its first frame."""
    request_picker(s, screenshot=screenshot)
    released(s)
