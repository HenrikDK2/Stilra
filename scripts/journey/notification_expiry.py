"""Verify urgency-based popup expiry, client timeout limits and hover pause."""

import time
from contextlib import closing

from jeepney import MatchRule
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from notification_cases import HISTORY, LAYER, NAME, call, notify, signal
from notification_stack import stack
from sharing import Bus
import vclock
from visuals import config_edit, deadline, first_map

LOW, NORMAL, CRITICAL = 0, 1, 2
# Matches the notifications block written for this case in session_env.
LOW_MS, NORMAL_MS = 1500, 3000
POPUP = (1630, 20, 220, 100)


def urgent(level):
    return {"urgency": ("y", level)}


def closed_after(bus, identifier):
    started = time.monotonic()

    # Every close checked here is due within the normal timeout plus slack.
    with deadline(f"notification {identifier} did not close", NORMAL_MS // 1000 + 2):
        assert signal(bus, "NotificationClosed", identifier) == (identifier, 1)

    return time.monotonic() - started


def expiry(desktop):
    address = desktop.env["DBUS_SESSION_BUS_ADDRESS"]

    with closing(Bus(address)) as owner, closing(open_dbus_connection(address)) as bus:
        owner.wait_owner(NAME)
        call(bus, message_bus, "AddMatch", "s", (MatchRule(interface=NAME).serialise(),))
        desktop.step("expire popups by urgency with the server default timeout")
        started = time.monotonic_ns()
        low = notify(bus, "Low", "short", timeout=-1, hints=urgent(LOW))
        normal = notify(bus, "Normal", "longer", timeout=-1, hints=urgent(NORMAL))
        critical = notify(bus, "Critical", "stays", timeout=-1, hints=urgent(CRITICAL))

        with deadline("popup did not map"):
            first_map(desktop, LAYER, started)

        low_s = closed_after(bus, low)
        normal_s = closed_after(bus, normal)
        # The low popup closes first (signals arrive in expiry order).
        assert low_s < LOW_MS / 1000 + 2, low_s
        assert normal_s < NORMAL_MS / 1000 + 2, normal_s

        desktop.step("keep a critical popup until it is dismissed")
        vclock.sleep(NORMAL_MS / 1000 + 1)
        _, rows = call(bus, HISTORY, "Snapshot")
        assert any(row[0] == critical for row in rows)
        call(bus, HISTORY, "Dismiss", "u", (critical,))

        desktop.step("a client asking for no timeout cannot pin an ordinary popup")
        pinned = notify(bus, "Chatty", "timeout zero", timeout=0)
        assert closed_after(bus, pinned) < NORMAL_MS / 1000 + 2

        desktop.step("pause expiry while the pointer is over the stack, then resume")
        paused = notify(bus, "Hover", "pause", timeout=-1)
        first_map(desktop, LAYER, time.monotonic_ns() - 10**9)
        desktop.pointer("move 1700 60")

        try:
            with vclock.window(NORMAL_MS / 1000 + 2):
                bus.receive(timeout=NORMAL_MS / 1000 + 2)
        except TimeoutError:
            pass
        else:
            raise AssertionError("popup closed while the pointer was over it")

        resumed = time.monotonic()
        desktop.pointer("move 200 600")
        assert signal(bus, "NotificationClosed", paused) == (paused, 1)
        assert time.monotonic() - resumed < NORMAL_MS / 1000 + 2

    desktop.step("stack timed popups with bars and count idle daemon wakeups")
    long_lived = "timeout-normal = 60000\n visible-count = 3"

    with config_edit(desktop, lambda text: text.replace("timeout-normal = 3000", long_lived)):
        stack(desktop)
