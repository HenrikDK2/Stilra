"""A key-bound global shortcut re-recorded as a mouse button in the Manage editor."""

import queue
import subprocess
import threading
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shutil

SHORTCUTS = "org.freedesktop.portal.GlobalShortcuts"
APP = "org.stilra.JourneyCapture"
# One shortcut, search hidden: Allow 903-1027 x 525-557 (logical, 1.15 scale).
ALLOW = (1110, 622)
CLIENT = (250, 140)
BUTTONS = ((275, "BTN_SIDE", "Side Button"), (276, "BTN_EXTRA", "Extra Button"))
UNBOUND = 274  # BTN_MIDDLE: no shortcut, the client must still receive it.


def lines(stream):
    """Client stderr lines on a queue, so a missing line is a timeout, not a hang."""
    out = queue.Queue()
    threading.Thread(
        target=lambda: [out.put(row.decode().strip()) for row in stream], daemon=True
    ).start()

    return out


def drain(out, wanted, seconds=1.5):
    """Everything the client printed for `wanted` prefixes within `seconds`."""
    seen = []

    try:
        while True:
            row = out.get(timeout=seconds)

            if row.startswith(wanted):
                seen.append(row)
    except queue.Empty:
        return seen


def save_point(listing):
    """Physical centre of Save in the filtered Manage editor.

    One row, search hidden: Save 903-1027 x 497-529 logical. The card keeps its height for
    every row of the app while filtering; the search field and each row add 40 px to a
    vertically centred card, moving Save down by 20.
    """
    rows = min(sum(row.startswith(APP) for row in listing.splitlines()), 6)
    return round(965 * 1.15), round((513 + 20 * rows) * 1.15)


def stilra(desktop, *argv):
    return desktop.run("stilra", "shortcuts", *argv).decode()


def rerecord_as_buttons(desktop, bus):
    # Imported here: portal_cases imports this module's sibling.
    from portal_cases import next_overlay, signals

    desktop.step("bind a shortcut to a key, then re-record it as a mouse button in Manage")
    token = {"session_handle_token": ("s", bus.token("rerecord"))}
    session = bus.request("CreateSession", "a{sv}", (), token, SHORTCUTS)["session_handle"]
    options = {"description": ("s", "Rerecord probe"), "preferred_trigger": ("s", "CTRL+ALT+k")}

    with ThreadPoolExecutor(max_workers=1) as worker, next_overlay(desktop, "wm-share") as mapped:
        result = worker.submit(
            bus.request,
            "BindShortcuts",
            "oa(sa{sv})sa{sv}",
            (session, [("rerecord-probe", options)], ""),
            {},
            SHORTCUTS,
        )
        mapped()
        desktop.pointer(f"move {ALLOW[0]} {ALLOW[1]}", "button left down", "button left up")
        ((shortcut, properties),) = result.result()["shortcuts"]

    assert shortcut == "rerecord-probe"
    assert properties["trigger_description"][1] == "Ctrl+Alt+K", properties

    listing = stilra(desktop)
    row = next(row for row in listing.splitlines() if "rerecord-probe" in row)
    assert row.startswith(APP) and "CTRL+ALT+" in row.upper() and "Rerecord probe" in row, listing

    # A native Wayland window under the pointer reports what the compositor sends it.
    flow = Path(shutil.which("wm", path=desktop.env["PATH"])).parent / "examples/flow-client"
    client = subprocess.Popen(
        [flow, "1", "--app-id", "journey-pointer"], env=desktop.env, stderr=subprocess.PIPE
    )

    try:
        received = lines(client.stderr)
        desktop.mapped(rb"journey-pointer")
        desktop.pointer("move 250 140")
        drain(received, "motion", 1)

        def edit(filter_text, *steps):
            """Open the editor with the CLI, pick the one row `filter_text` finds, save."""
            with next_overlay(desktop, "wm-share") as mapped:
                desktop.run("stilra", "shortcuts", "manage", APP)
                mapped()

            desktop.key("Ctrl+f")
            desktop.text(filter_text)
            desktop.key("Return")

            for step in steps:
                step()

            save = save_point(stilra(desktop))

            with signals(bus, SHORTCUTS, "ShortcutsChanged") as changed:
                desktop.pointer(f"move {save[0]} {save[1]}", "button left down", "button left up")
                return changed()

        # wm refuses a button another shortcut holds: clear BTN_EXTRA off push-to-talk.
        desktop.step("clear the extra button from push-to-talk in the editor")
        edit("talk", lambda: desktop.key("BackSpace"))
        assert "push-to-talk\t(none)" in stilra(desktop), stilra(desktop)

        for code, name, title in BUTTONS:
            desktop.step(f"re-record the shortcut as {name} in the Manage editor")
            handle, ((identifier, changed_properties),) = edit(
                "probe",
                lambda: desktop.key("Return"),
                lambda code=code: desktop.pointer(f"button {code} down", f"button {code} up"),
            )

            assert (handle, identifier) == (session, shortcut)
            assert changed_properties["trigger_description"][1] == title, changed_properties
            assert name in stilra(desktop), name

            drain(received, "button", 0.2)
            desktop.pointer("move 250 140")

            with (
                signals(bus, SHORTCUTS, "Activated") as activated,
                signals(bus, SHORTCUTS, "Deactivated") as deactivated,
            ):
                desktop.pointer(f"button {code} down", f"button {code} up")

                for signal in (activated, deactivated):
                    handle, identifier, _, _ = signal()
                    assert (handle, identifier) == (session, shortcut)

            # The bound button is consumed like a key bind.
            assert drain(received, "button") == [], f"{name} reached the client under the pointer"

        desktop.pointer(f"button {UNBOUND} down", f"button {UNBOUND} up")
        assert drain(received, "button") == [f"button {UNBOUND}", f"button up {UNBOUND}"]
    finally:
        client.terminate()
        client.wait(timeout=10)
