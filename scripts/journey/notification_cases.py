"""Verify notification delivery, expiry and missed history on the private bus."""

import subprocess
import time
import wave
from contextlib import closing

from directory_events import CREATE, DirectoryEvents
from greeter_cases import child
from jeepney import DBusAddress, HeaderFields, MatchRule, new_method_call
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from panel_sections import open_tray_section
from notification_toast import native_action
from pointer_feedback import allow_cursor_capture
from sharing import Bus
from visuals import config_edit, deadline, first_map, wm_event


NAME = "org.freedesktop.Notifications"
PUBLIC = DBusAddress("/org/freedesktop/Notifications", NAME, NAME)
HISTORY = DBusAddress("/org/stilra/Notifications", NAME, "org.stilra.Notifications")
TOAST = (1630, 20, 220, 100)
LAYER = rb'namespace="notifications"'


def call(bus, address, method, signature=None, values=()):
    return bus.send_and_get_reply(new_method_call(address, method, signature, values)).body


def notify(bus, title, body, *, replaces=0, timeout=0, actions=(), hints=None):
    return call(
        bus,
        PUBLIC,
        "Notify",
        "susssasa{sv}i",
        ("Journey", replaces, "", title, body, list(actions), hints or {}, timeout),
    )[0]


def snapshot(bus):
    dnd, rows = call(bus, HISTORY, "Snapshot")
    return dnd, {row[0]: row[2:5] for row in rows}


def signal(bus, member, identifier):
    while True:
        message = bus.receive(timeout=5)

        if (
            message.header.fields.get(HeaderFields.member) == member
            and message.body[0] == identifier
        ):
            return message.body


def open_history(desktop):
    with deadline("notification history did not open"):
        return open_tray_section(desktop, 50, 140)


def playback(desktop, bus):
    with deadline("eligible notification did not reach the private PulseAudio sink", seconds=8):
        with DirectoryEvents(desktop.home, CREATE) as events:
            socket = desktop.home / "pulse-notifications"
            child(
                desktop.stack,
                [
                    "pulseaudio",
                    "-n",
                    "--daemonize=no",
                    "--use-pid-file=no",
                    "--exit-idle-time=-1",
                    "-L",
                    f"module-native-protocol-unix socket={socket} auth-anonymous=1",
                    "-L",
                    "module-null-sink sink_name=notification_journey",
                ],
                desktop.env,
            )
            next(name for name in events.names() if name == b"pulse-notifications")

        recording = child(
            desktop.stack,
            [
                "parec",
                "--device=notification_journey.monitor",
                "--raw",
                "--format=s16le",
                "--rate=16000",
                "--channels=1",
                # The default 2 s capture buffer would delay every read below by 2 s.
                "--latency-msec=20",
            ],
            desktop.env,
        )
        assert recording.stdout.read(4096) == bytes(4096)
        destination = desktop.home / "notification.wav"

        with wave.open(str(destination), "wb") as audio:
            audio.setparams((1, 2, 16000, 0, "NONE", "not compressed"))
            audio.writeframes((b"\x00\x20" * 20 + b"\x00\xe0" * 20) * 400)

        sound = {"sound-file": ("s", str(destination))}
        call(bus, HISTORY, "SetDnd", "b", (True,))
        missed = notify(bus, "Suppressed sound", "Do Not Disturb", hints=sound)
        # 256 ms of silence; an eligible sound reaches the sink within one 128 ms read.
        assert recording.stdout.read(8192) == bytes(8192)
        call(bus, HISTORY, "SetDnd", "b", (False,))
        assert recording.stdout.read(4096) == bytes(4096)
        call(bus, HISTORY, "Dismiss", "u", (missed,))

        played = notify(
            bus,
            "Audible notification",
            "Local audio sample",
            hints=sound,
        )

        while samples := recording.stdout.read(4096):
            if any(samples):
                break
        else:
            raise AssertionError("private audio capture ended before receiving samples")

        call(bus, HISTORY, "Dismiss", "u", (played,))


def exclusions(desktop, bus):
    desktop.step("reload an app exclusion and preserve other apps")
    entry = {"desktop-entry": ("s", "org.example.Excluded.desktop")}
    call(bus, HISTORY, "SetDnd", "b", (True,))
    original = notify(bus, "Original app", "Before reload", hints=entry)
    change = MatchRule(interface="org.stilra.Notifications", member="Changed")
    bus.send_and_get_reply(message_bus.AddMatch(change))

    with (
        bus.filter(change) as events,
        config_edit(
            desktop,
            lambda config: config.replace(
                "notifications {\n", "notifications {\n    exclude = org.example.Excluded\n", 1
            ),
        ),
    ):
        bus.recv_until_filtered(events, timeout=5)
        replacement = notify(bus, "Excluded replacement", "Private", replaces=original, hints=entry)
        other = notify(bus, "Other app", "Still recorded")
        assert replacement != original
        assert snapshot(bus) == (True, {other: ("Other app", "Still recorded", True)})
        call(bus, HISTORY, "Dismiss", "u", (other,))

    bus.send_and_get_reply(message_bus.RemoveMatch(change))
    call(bus, HISTORY, "SetDnd", "b", (False,))


def actions_at_integer_scales(desktop):
    address = desktop.env["DBUS_SESSION_BUS_ADDRESS"]

    with closing(Bus(address)) as owner, closing(open_dbus_connection(address)) as bus:
        owner.wait_owner(NAME)

        for scale in (1, 2):
            desktop.step(f"exercise native action feedback and keyboard at {scale}×")

            with config_edit(
                desktop,
                lambda text: allow_cursor_capture(text.replace("scale = 1.15", f"scale = {scale}")),
            ):
                area = (1920 - 350 * scale, 0, 350 * scale, 200 * scale)
                idle = desktop.until_frame(lambda frame: frame.pixel(1700, 40) == (34, 96, 142))
                started = time.monotonic_ns()
                item = notify(bus, "Ready", "Open the file", actions=("default", "Open"))
                first_map(desktop, LAYER, started)
                backdrop = idle.crop(*area)
                probe = (1920 - 252 * scale, 50 * scale)
                frame = desktop.until_frame(lambda frame: frame.pixel(*probe) != idle.pixel(*probe))
                native_action(desktop, backdrop, frame, scale)
                assert signal(bus, "ActionInvoked", item) == (item, "default")
                assert signal(bus, "NotificationClosed", item) == (item, 2)
                desktop.golden(area, backdrop, tolerance=2)


def duplicate(desktop):
    """A second stilra-notify exits cleanly and leaves the session's daemon serving."""
    address = desktop.env["DBUS_SESSION_BUS_ADDRESS"]

    with closing(Bus(address)) as owner, closing(open_dbus_connection(address)) as bus:
        owner.wait_owner(NAME)
        before = notify(bus, "Before duplicate", "first daemon")

        second = subprocess.Popen(
            ["stilra-notify"],
            env=desktop.env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )

        try:
            output, errors = second.communicate(timeout=20)
        except subprocess.TimeoutExpired:
            second.kill()
            raise AssertionError("duplicate stilra-notify kept running") from None

        assert second.returncode == 0, f"duplicate stilra-notify exited {second.returncode}"
        assert "address in use" not in errors + output, errors
        assert "stilra-notify already running" in errors + output, errors
        assert notify(bus, "After duplicate", "same daemon") > before
        assert snapshot(bus)[1].keys() >= {before}


def exercise(desktop):
    address = desktop.env["DBUS_SESSION_BUS_ADDRESS"]

    with closing(Bus(address)) as owner, closing(open_dbus_connection(address)) as bus:
        owner.wait_owner(NAME)

        if desktop.env.get("JOURNEY_NOTIFICATION_RENDERER") == "mako":
            with deadline("the managed mako client did not connect"):
                wm_event(desktop, rb'exe="[^"]+/mako" msg=client connected', 0)

        call(bus, message_bus, "AddMatch", "s", (MatchRule(interface=NAME).serialise(),))
        desktop.step("see an ordinary notification expire while history is closed")
        idle = desktop.until_frame(lambda frame: frame.pixel(1700, 40) == (34, 96, 142)).crop(
            *TOAST
        )
        started = time.monotonic_ns()
        identifier = notify(bus, "Ordinary message", "Retained body after expiry", timeout=1000)

        with deadline("ordinary notification did not map"):
            first_map(desktop, LAYER, started)
            desktop.region(TOAST, lambda crop: crop.max_difference(idle) > 20)

        assert signal(bus, "NotificationClosed", identifier) == (identifier, 1)
        desktop.golden(TOAST, idle, tolerance=2)
        assert snapshot(bus) == (
            False,
            {identifier: ("Ordinary message", "Retained body after expiry", False)},
        )

        desktop.step("open notification history and mark the expired message read")
        open_history(desktop)
        changes = MatchRule(interface="org.stilra.Notifications", member="Changed")

        with bus.filter(changes) as events:
            bus.send_and_get_reply(message_bus.AddMatch(changes))
            desktop.key("Tab", "Tab", "Return")
            bus.recv_until_filtered(events, timeout=5)

        bus.send_and_get_reply(message_bus.RemoveMatch(changes))
        assert snapshot(bus) == (False, {})
        desktop.key("Escape")

        desktop.step("return the rail bell to no-unread after toast and tray interaction")
        bell = (30, 895, 50, 50)
        # Park the pointer off the rail and wait for the closing history popup.
        desktop.pointer("move 900 500")
        # The bell's hover disc is gone once its edge matches the rail.
        clean = desktop.region(
            bell,
            lambda crop: all(crop.pixel(*dot) == crop.pixel(0, 0) for dot in ((20, 10), (45, 25))),
        )

        for via in ("toast", "tray"):
            item = notify(bus, "Handled message", "Interact", actions=("default", "Open"))
            desktop.region(TOAST, lambda crop: crop.max_difference(idle) > 20)
            desktop.region(bell, lambda crop: crop.max_difference(clean) > 20)

            if via == "toast":
                desktop.pointer("move 1760 40", "button left down", "button left up")
            else:
                open_history(desktop)
                desktop.key("Tab", "Tab", "Return")

            assert signal(bus, "NotificationClosed", item) == (item, 2)

            if via == "tray":
                desktop.key("Escape")

            desktop.pointer("move 900 500")

            with deadline(f"rail bell kept its unread badge after {via} interaction"):
                desktop.region(bell, lambda crop: crop.max_difference(clean) <= 5)

            call(bus, HISTORY, "Dismiss", "u", (item,))

        desktop.step("hold active delivery and coalesce missed notifications in Do Not Disturb")
        active = notify(bus, "Active before Do Not Disturb", "Sticky")
        desktop.region(TOAST, lambda crop: crop.max_difference(idle) > 20)
        call(bus, HISTORY, "SetDnd", "b", (True,))
        desktop.golden(TOAST, idle, tolerance=2)
        call(bus, HISTORY, "Dismiss", "u", (active,))

        first = notify(bus, "Missed first", "Original body")
        second = notify(bus, "Missed second", "Other body")
        assert notify(bus, "Updated first", "New body", replaces=first) == first
        expected = {
            first: ("Updated first", "New body", True),
            second: ("Missed second", "Other body", True),
        }
        assert snapshot(bus) == (True, expected)
        desktop.golden(TOAST, idle, tolerance=2)
        open_history(desktop)
        desktop.key("Escape")

        desktop.step("restore both missed notifications when Panel reconnects")

        with config_edit(desktop, lambda text: "panel = off\n" + text):
            with deadline("Panel did not close"):
                desktop.until_frame(lambda frame: frame.pixel(15, 940) == frame.pixel(90, 940))

            assert snapshot(bus) == (True, expected)
            started = time.monotonic_ns()

        with deadline("Panel did not map after re-enabling"):
            first_map(desktop, rb'namespace="panel"', started)

        open_history(desktop)
        desktop.key("Escape")

        desktop.step("resume delivery without replay and receive a new notify-send toast")
        call(bus, HISTORY, "SetDnd", "b", (False,))
        assert snapshot(bus) == (False, expected)
        desktop.golden(TOAST, idle, tolerance=2)
        started = time.monotonic_ns()
        new = int(
            desktop.run(
                "notify-send",
                "--print-id",
                "--expire-time=0",
                "New arrival",
                "After Do Not Disturb",
            )
        )

        with deadline("notify-send did not display a toast"):
            first_map(desktop, LAYER, started)
            desktop.region(TOAST, lambda crop: crop.max_difference(idle) > 20)

        assert snapshot(bus)[1][new][:2] == ("New arrival", "After Do Not Disturb")
        call(bus, HISTORY, "Dismiss", "u", (new,))
        desktop.golden(TOAST, idle, tolerance=2)
        call(bus, PUBLIC, "CloseNotification", "u", (first,))
        assert signal(bus, "NotificationClosed", first) == (first, 3)

        for identifier in expected:
            call(bus, HISTORY, "Dismiss", "u", (identifier,))

        assert snapshot(bus) == (False, {})

        desktop.step("send and dismiss a sticky toast while Panel is absent")

        with config_edit(desktop, lambda text: "panel = off\n" + text):
            with deadline("Panel did not close for standalone notification"):
                desktop.until_frame(lambda frame: frame.pixel(15, 940) == frame.pixel(90, 940))

            started = time.monotonic_ns()
            standalone = notify(
                bus, "Standalone toast", "Panel is stopped", actions=("default", "Open")
            )

            with deadline("notification did not display without Panel"):
                first_map(desktop, LAYER, started)
                frame = desktop.until_frame(
                    lambda shot: shot.crop(*TOAST).max_difference(idle) > 20
                )

            with (
                bus.filter(MatchRule(interface=NAME, member="ActionInvoked")) as actions,
                bus.filter(MatchRule(interface=NAME, member="NotificationClosed")) as closes,
            ):
                if desktop.env.get("JOURNEY_NOTIFICATION_RENDERER") == "mako":
                    desktop.pointer("move 1760 40", "button left down", "button left up")
                else:
                    with deadline("native toast action did not respond to pointer and keyboard"):
                        native_action(desktop, idle, frame)

                assert bus.recv_until_filtered(actions, timeout=5).body == (standalone, "default")
                assert bus.recv_until_filtered(closes, timeout=5).body == (standalone, 2)

        call(bus, HISTORY, "Dismiss", "u", (standalone,))
        desktop.step("play a local notification sound through a private audio server")
        playback(desktop, bus)
        exclusions(desktop, bus)
