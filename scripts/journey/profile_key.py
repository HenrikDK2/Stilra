"""Profile key (Mod+Shift+F12): env off records 30 s, env on saves the whole session.

Notifications are read from the notification daemon's history over D-Bus. The mode follows
STILRA_PROFILE in the desktop environment: run the case alone (off) and with profile-session (on).
"""

from contextlib import closing
import json
import os
from pathlib import Path

import captures
import zipfile

from jeepney.io.blocking import open_dbus_connection

from notification_cases import HISTORY, NAME, call
from sharing import Bus
import vclock
from visuals import deadline

KEY = "Super+Shift+F12"
BANNER_GATE = 1 << 16


def bodies(bus):
    return [row[3] for row in call(bus, HISTORY, "Snapshot")[1]]


def wait_body(bus, prefix, seconds):
    with deadline(f"no notification starting {prefix!r}", seconds=seconds):
        while not any(body.startswith(prefix) for body in bodies(bus)):
            vclock.sleep(0.5)


def archives(desktop):
    return set(Path(desktop.env["HOME"]).glob("stilra-profile-*.zip"))


def no_banner(archive):
    """The profiler informs only by notification: no surface was ever gated by a banner.

    A banner (`state/lazy.rs` gate bit 16) makes every frame CPU-composed while it shows.
    """
    with zipfile.ZipFile(archive) as bundle:
        name = next(name for name in bundle.namelist() if name.endswith("wm.trace.json"))
        events = json.loads(bundle.read(name))["traceEvents"]

    gated = [
        event
        for event in events
        if event.get("name") == "surface-lazy-gate"
        and event.get("args", {}).get("arg1", 0) & BANNER_GATE
    ]
    assert not gated, f"profiling showed a banner: {gated[:3]}"

    # Banners are GPU overlays: no frame of a Vulkan session is CPU-composed and scaled.
    if os.environ.get(captures.RENDERER) != "software":
        scaled = [e for e in events if e.get("name") == "scale" and e.get("ph") == "X"]
        assert not scaled, f"CPU scale stage on a Vulkan session: {scaled[:3]}"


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
                vclock.sleep(0.5)

        expected = f"Profile saved: {sorted(fresh)[-1]}"
        assert expected in bodies(bus), bodies(bus)
        no_banner(sorted(fresh)[-1])

        if not session:
            desktop.step("press again within the window: early save, then recording stops")
            known = archives(desktop)
            desktop.key(KEY)
            vclock.sleep(2)
            desktop.key(KEY)

            with deadline("early save wrote no zip", seconds=60):
                while not archives(desktop) - known:
                    vclock.sleep(0.5)
