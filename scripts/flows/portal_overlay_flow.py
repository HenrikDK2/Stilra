"""Real wm-portal overlays on a private bus: PickColor loupe and GlobalShortcuts approval.

`examples/portal-frontend` stands in for xdg-desktop-portal and prints one line per
answer or signal. Overlay repaints are awaited through the overlay's own
`wl_buffer.release` events; keys and pointer events come from `wm-bench`.
"""

import subprocess as sp
from contextlib import contextmanager

from flow_session import BIN, line
from picker_flow import (
    SIZE,
    first_release_of_new_buffer,
    frame,
    picker_session,
    pixel,
    pointer,
    released,
)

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


def changed(before, after, left, top, width, height):
    """Pixels of the rectangle that differ between two frames."""
    return sum(
        pixel(before, x, y) != pixel(after, x, y)
        for x in range(left, min(left + width, SIZE[0]))
        for y in range(top, min(top + height, SIZE[1]))
    )


def loupe_shown(s, before, cursor):
    """Wait for the repaint that puts the loupe next to `cursor`; returns that frame."""
    while True:
        released(s)
        shown = frame(s)

        if changed(before, shown, cursor[0] + 22, cursor[1] + 22, LOUPE, LOUPE) > 50:
            return shown


def portal_pick_color():
    """Loupe paints the pixels, follows the pointer, a click answers its pixel, Esc cancels."""
    with picker_session() as s:
        s.client(200)
        before = frame(s)

        with frontend(s) as portal:
            portal.send("pickcolor")
            first_release_of_new_buffer(s)

            first = (100, 100)
            pointer(s, f"move {first[0]} {first[1]}")
            line(s.portal_log, rb"<- wl_pointer@\d+\.enter")
            shown = loupe_shown(s, before, first)

            # The loupe leaves its first place when the pointer moves.
            second = (400, 300)
            pointer(s, f"move {second[0]} {second[1]}")

            while changed(before, shown, first[0] + 22, first[1] + 22, LOUPE, LOUPE) > 0:
                released(s)
                shown = frame(s)

            assert changed(before, shown, second[0] + 22, second[1] + 22, LOUPE, LOUPE) > 50

            # The click answers the pixel under the hotspot.
            expected = pixel(before, *second)
            pointer(s, "button left down", "button left up")
            red, green, blue = (int(word) for word in portal.expect(rb"^color ")[1:])
            assert (red, green, blue) == expected, ((red, green, blue), expected)

            # Esc cancels a second pick.
            portal.send("pickcolor")
            first_release_of_new_buffer(s)
            s.send("Escape")
            assert portal.expect(rb"^response ")[1] == "1"

        s.finish()


def open_dialog(s, portal, shortcuts):
    """BindShortcuts for `shortcuts` (`id|description|trigger` words); the dialog's first paint."""
    portal.send(f"session {SESSION}")
    assert portal.expect(rb"^session ")[1] == "0"
    portal.send(f"bind {SESSION} {shortcuts}")
    first_release_of_new_buffer(s)


def portal_picker_preselection():
    """A prior output beats the default window for the same app after confirmation."""
    with picker_session(env={"WM_TEST_PORTAL_STREAMS": "1"}) as s:
        s.client(120, "tile", "org.example.Window")

        with frontend(s) as portal:
            for index, app in enumerate(["org.example.A", "org.example.B", "org.example.A"]):
                handle = f"{SESSION}{index}"

                for command in ["create", "select"]:
                    portal.send(f"{command} {handle} {app}")
                    assert portal.expect(rb"^session ") == ["session", "0"]

                portal.send(f"share {handle} {app}")
                line(s.portal_log, rb'-> zwlr_layer_shell_v1@\d+\.get_layer_surface.*"wm-share"')
                released(s)

                if index == 0:
                    s.send("Ctrl+1")

                s.send("Return")
                actual = portal.expect(rb"^shared ")
                assert actual == ["shared", "2" if index == 1 else "1"], actual

        s.finish()


def portal_shortcuts_allow():
    """Allow binds the proposed triggers; the combo then reaches the app."""
    with picker_session() as s:
        before = frame(s)

        with frontend(s) as portal:
            open_dialog(s, portal, "toggle|Toggle_overlay|CTRL+ALT+k loose|Loose|")
            shown = frame(s, "shortcuts-dialog")
            assert pixel(shown, 4, 4) != pixel(before, 4, 4), "scrim missing"
            assert DANGER not in shown.data, "no conflict to show"

            # Rows start focused: Tab goes to Deny, Tab to Allow.
            s.send("Tab", "Tab", "Return")
            bound = portal.expect(rb"^bound")
            assert bound[1:] == ["toggle=Ctrl+Alt+K", "loose="], bound

            s.send("Ctrl+Alt+k")
            assert portal.expect(rb"^signal Activated")[2] == "id=toggle"
            assert portal.expect(rb"^signal Deactivated")[2] == "id=toggle"

        s.finish()


def portal_shortcuts_deny():
    """Esc denies: response 1, and the proposed combo stays with the focused app."""
    with picker_session() as s:
        with frontend(s) as portal:
            open_dialog(s, portal, "toggle|Toggle_overlay|CTRL+ALT+k")
            s.send("Escape")
            assert portal.expect(rb"^response ")[1] == "1"

            s.send("Ctrl+Alt+k")

        s.finish()


def portal_shortcuts_edit():
    """A wm-owned trigger shows as conflict; pressing keys edits it; Allow binds the edit."""
    with picker_session() as s:
        with frontend(s) as portal:
            # Super+Return is a wm key bind: wm refuses it.
            open_dialog(s, portal, "toggle|Toggle_overlay|LOGO+Return")
            conflict = frame(s, "shortcuts-conflict")

            while DANGER not in conflict.data:
                released(s)
                conflict = frame(s)

            # Enter edits the focused row; the next key press is the trigger.
            s.send("Return", "Ctrl+Shift+j")
            cleared = frame(s)

            while DANGER in cleared.data:
                released(s)
                cleared = frame(s, "shortcuts-edited")

            s.send("Tab", "Tab", "Return")
            bound = portal.expect(rb"^bound")
            assert bound[1:] == ["toggle=Ctrl+Shift+J"], bound

            s.send("Ctrl+Shift+j")
            assert portal.expect(rb"^signal Activated")[2] == "id=toggle"

        s.finish()


def portal_shortcuts_manage():
    """Scroll and search shortcuts, rebind two, and clear one from the app."""
    with picker_session(size=(640, 640)) as s:
        with frontend(s) as portal:
            shortcuts = " ".join(
                f"item{index}|Action{index}|CTRL+ALT+{index}" for index in range(8)
            )
            open_dialog(s, portal, shortcuts)
            s.send("Tab", "Tab", "Return")
            assert len(portal.expect(rb"^bound")) == 9

            portal.send("manage")
            portal.expect(rb"^managed")
            first_release_of_new_buffer(s)
            pointer(s, "move 300 230")
            line(s.portal_log, rb"<- wl_pointer@\d+\.enter")
            pointer(s, "scroll down 1")
            released(s)
            s.send("Return", "Ctrl+Shift+j")
            s.send("Ctrl+f", "7", "Return", "Return", "Ctrl+Shift+k")
            s.send("Ctrl+f", "BackSpace", "0", "Return", "BackSpace")
            s.send("Tab", "Tab", "Return")

            for changed in ("item0=", "item1=Ctrl+Shift+J", "item7=Ctrl+Shift+K"):
                assert portal.expect(rb"^signal ShortcutsChanged")[2] == changed

            s.send("Ctrl+Shift+k")
            assert portal.expect(rb"^signal Activated")[2] == "id=item7"

        s.finish()


def portal_integer_scale():
    """Overlay uses wl_surface's preferred scale when fractional scaling is absent."""
    config = "output {\n scale = 1.25\n}\n"

    with picker_session(config=config, env={"WM_TEST_PORTAL_INTEGER_SCALE": "1"}) as s:
        with frontend(s) as portal:
            portal.send("pickcolor")
            line(s.portal_log, rb"<- wl_surface@\d+\.preferred_buffer_scale, \(2\)")
            line(s.portal_log, rb"-> wl_surface@\d+\.set_buffer_scale\(2\)")
            released(s)
            s.send("Escape")
            assert portal.expect(rb"^response ")[1] == "1"

        s.finish()
