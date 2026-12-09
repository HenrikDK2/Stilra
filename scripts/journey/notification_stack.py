"""Capture the popup stack (3 cards, "+N more", timer bars) and count idle daemon wakeups."""

import time
from contextlib import closing
from pathlib import Path

from captures import capture
from jeepney import MatchRule
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from notification_cases import HISTORY, LAYER, NAME, call, notify
from sharing import Bus
import vclock
from visuals import first_map

WINDOW = 4


def wakes(pid):
    """Context switches of `pid` so far: each wait that returned is one wakeup."""
    lines = (Path("/proc") / str(pid) / "status").read_text().splitlines()
    return sum(int(line.split(":")[1]) for line in lines if "ctxt_switches" in line)


def wakes_in_window(pid, wait=time.sleep):
    """Daemon wakeups over WINDOW seconds. Idle windows pass `vclock.sleep`; the timer-bar
    window stays real time, where 60 Hz frames cost less than paced virtual ones."""
    before = wakes(pid)
    wait(WINDOW)

    return wakes(pid) - before


def stack(desktop):
    address = desktop.env["DBUS_SESSION_BUS_ADDRESS"]
    pid = next(
        int(path.parent.name)
        for path in Path("/proc").glob("[0-9]*/comm")
        if path.read_text(errors="ignore").strip() == "stilra-notify"
    )

    with closing(Bus(address)) as owner, closing(open_dbus_connection(address)) as bus:
        owner.wait_owner(NAME)
        call(bus, message_bus, "AddMatch", "s", (MatchRule(interface=NAME).serialise(),))

        desktop.step("count daemon wakeups with no popups")
        quiet = wakes_in_window(pid, vclock.sleep)
        print(f"wakeups, no popups: {quiet} in {WINDOW} s")
        assert quiet <= 2, quiet

        desktop.step("stack five timed popups: three cards and +2 more with timer bars")
        started = time.monotonic_ns()
        items = [notify(bus, f"Message {n}", "body text", timeout=-1) for n in range(5)]
        first_map(desktop, LAYER, started)
        vclock.sleep(1)
        capture(desktop, "stack-three-and-more", crop=(1300, 0, 369, 460))

        desktop.step("count wakeups while timer bars run")
        ticking = wakes_in_window(pid)
        print(f"wakeups with timer bars: {ticking} in {WINDOW} s")
        # Bars step once per 60 Hz frame: callback, buffer release and dispatch, ~4 wakes each.
        assert ticking <= WINDOW * 60 * 5, ticking

        desktop.step("dismiss the newest card and let the overflow promote")
        call(bus, HISTORY, "Dismiss", "u", (items[-1],))
        vclock.sleep(1)
        capture(desktop, "stack-after-dismiss", crop=(1300, 0, 369, 460))

        desktop.step("count wakeups while the stack is hover-paused")
        desktop.pointer("move 1700 60")
        vclock.sleep(1)
        paused = wakes_in_window(pid, vclock.sleep)
        print(f"wakeups while hover-paused: {paused} in {WINDOW} s")
        assert paused <= 2, paused
        desktop.pointer("move 200 600")

        for item in items[:-1]:
            call(bus, HISTORY, "Dismiss", "u", (item,))

        vclock.sleep(1)
        gone = wakes_in_window(pid, vclock.sleep)
        print(f"wakeups after the last popup closed: {gone} in {WINDOW} s")
        assert gone <= 2, gone
