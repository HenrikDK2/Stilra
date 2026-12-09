"""Profile key (Mod+Shift+F12): env off records 30 s, env on saves the whole session.

Notifications are read from the notification daemon's history over D-Bus. The mode follows
STILRA_PROFILE in the desktop environment: run the case alone (off) and with profile-session (on).
"""

from contextlib import closing
from pathlib import Path
import time

from jeepney.io.blocking import open_dbus_connection

from notification_cases import HISTORY, NAME, call
from sharing import Bus
from visuals import deadline

KEY = "Super+Shift+F12"


def bodies(bus):
    return [row[3] for row in call(bus, HISTORY, "Snapshot")[1]]


def wait_body(bus, prefix, seconds):
    with deadline(f"no notification starting {prefix!r}", seconds=seconds):
        while not any(body.startswith(prefix) for body in bodies(bus)):
            time.sleep(0.5)


def archives(desktop):
    return set(Path(desktop.env["HOME"]).glob("stilra-profile-*.zip"))


def verify(desktop):
    session = desktop.env.get("STILRA_PROFILE") == "1"
    address = desktop.env["DBUS_SESSION_BUS_ADDRESS"]

    with closing(Bus(address)) as owner, closing(open_dbus_connection(address)) as bus:
        owner.wait_owner(NAME)
        known = archives(desktop)

        if session:
            desktop.step("press the profile key: whole-session save")
            desktop.key(KEY)
        else:
            desktop.step("press the profile key: record 30 s, notify at start")
            desktop.key(KEY)
            wait_body(bus, "Profiling for 30 s", 10)

        wait_body(bus, "Profile saved: ", 90 if not session else 60)

        with deadline("no profile zip written", seconds=30):
            while not (fresh := archives(desktop) - known):
                time.sleep(0.5)

        expected = f"Profile saved: {sorted(fresh)[-1]}"
        assert expected in bodies(bus), bodies(bus)

        if not session:
            desktop.step("press again within the window: early save, then recording stops")
            known = archives(desktop)
            desktop.key(KEY)
            time.sleep(2)
            desktop.key(KEY)

            with deadline("early save wrote no zip", seconds=60):
                while not archives(desktop) - known:
                    time.sleep(0.5)
