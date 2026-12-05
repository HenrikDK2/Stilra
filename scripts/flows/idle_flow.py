"""Idle notification, idle inhibit, the built-in idle policy and output power."""

import os
import stat
import subprocess as sp

from jeepney import DBusAddress, MessageType, new_method_call
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from flow_session import HELPER, line, scratch, session
from picker_flow import bus, picker_session
from screencopy_flow import Screencopy

# 1000x: a 5000 ms client timeout is 5 ms; a 60 s stage is 60 ms.
IDLE_ENV = {"WM_TEST_IDLE": None, "WM_TEST_TIME_SCALE": "1000"}
NO_STAGES = "idle {\n dim = off\n lock = off\n screen-off = off\n}\n"
BACKGROUND = bytes([21, 24, 30])
DIMMED = bytes([8, 9, 11])
BLACK = bytes([0, 0, 0])


def start(s, *args):
    return s.process([HELPER, *args], stderr=sp.PIPE)


def notifier(s, timeout_ms, *options):
    """An idle notification client, ready to be notified."""
    client = start(s, "proto-idle-notify", str(timeout_ms), *options)
    line(client.stderr, b"idle ready")

    return client


def order(rows, *kinds):
    """Positions of the first trace row of each kind, a kind being the leading words of a row."""
    positions = []

    for kind in kinds:
        words = kind.split()
        found = [i for i, row in enumerate(rows) if row[: len(words)] == words]
        assert found, (kind, rows)
        positions.append(found[0])

    return positions


def idle_notify():
    with session(env=IDLE_ENV, config=NO_STAGES) as s:
        client = notifier(s, 5000)
        line(client.stderr, b"idle idled")
        s.send("z")
        line(client.stderr, b"idle resumed")
        rows = s.finish()

    idled, resumed = order(rows, "idle notify 5000 idled", "idle notify 5000 resumed")
    assert idled < resumed, rows


def idle_inhibit():
    with session(env=IDLE_ENV, config=NO_STAGES) as s:
        inhibitor = start(s, "proto-idle-inhibit")
        line(inhibitor.stderr, b"idle inhibiting")

        # Idle that respects inhibitors waits for the surface; input idle does not.
        respecting = notifier(s, 5000)
        input_idle = notifier(s, 20000, "input")
        line(input_idle.stderr, b"idle idled")

        inhibitor.kill()
        inhibitor.wait()
        line(respecting.stderr, b"idle idled")
        rows = s.finish()

    idled = [row[2] for row in rows if row[:2] == ["idle", "notify"] and row[3] == "idled"]
    assert idled == ["20000", "5000"], idled


def idle_dim(start_session=session):
    config = "idle {\n dim = 60s\n lock = off\n screen-off = off\n}\n"

    with start_session(env=IDLE_ENV, config=config) as s:
        clock = notifier(s, 61000, "input")
        line(clock.stderr, b"idle idled")
        s.frame((10, 10, DIMMED))
        s.finish()


def idle_policy():
    config = "idle {\n dim = 60s\n lock = 90s\n screen-off = 120s\n}\n"

    with scratch() as tools:
        fifo = tools / "lock-fifo"
        os.mkfifo(fifo)
        program = tools / "lock"
        program.write_text('#!/bin/sh\necho locked > "$LOCK_FIFO"\n')
        program.chmod(program.stat().st_mode | stat.S_IXUSR)
        env = dict(IDLE_ENV, LOCK_FIFO=str(fifo), PATH=f"{tools}:{os.environ['PATH']}")

        with session(env=env, config=config) as s:
            power = start(s, "proto-output-power", "watch")
            line(power.stderr, b"power off")

            # The lock program ran before the screen went off.
            with open(fifo) as locked:
                assert locked.readline() == "locked\n"

            s.frame((10, 10, BLACK), (160, 120, BLACK))
            s.send("z")
            line(power.stderr, b"power on")
            rows = s.finish()

    stages = order(
        rows, "idle dim", "idle lock", "idle screen-off", "output-power off", "idle resume"
    )
    assert stages == sorted(stages), rows


def idle_battery():
    # On battery every timeout halves: the 100 s screen-off comes before 75 s of input idle.
    config = "idle {\n dim = off\n lock = off\n screen-off = 100s\n on-battery = 50%\n}\n"
    env = dict(IDLE_ENV, WM_TEST_ON_BATTERY="1")

    with session(env=env, config=config) as s:
        s.send("z")
        clock = notifier(s, 75000, "input")
        line(clock.stderr, b"idle idled")
        rows = s.finish()

    screen_off, idled = order(rows, "idle screen-off", "idle notify 75000 idled")
    assert screen_off < idled, rows


def output_power(start_session=session):
    with start_session("--outputs", "2") as s:
        first = start(s, "proto-output-power", "off")
        line(first.stderr, b"power off")
        s.frame((10, 10, BLACK), (160, 120, BLACK), (330, 10, BACKGROUND))

        capture = Screencopy(s, "screencopy-shm", size="320 240")
        capture.request()
        _, pixels = capture.frame()
        assert pixels[:3] == BACKGROUND, pixels[:3]
        capture.stop()

        second = start(s, "proto-output-power", "on")
        line(second.stderr, b"power on")
        line(first.stderr, b"power on")
        s.frame((10, 10, BACKGROUND))
        rows = s.finish()

    off, on = order(rows, "output-power off", "output-power on")
    assert off < on, rows


def screensaver_inhibit():
    name = "org.freedesktop.ScreenSaver"
    endpoint = DBusAddress("/ScreenSaver", bus_name=name, interface=name)

    with bus() as address, open_dbus_connection(address) as owner:
        # Install the match before wm starts so RequestName cannot race the test.
        rule = f"type='signal',member='NameOwnerChanged',arg0='{name}'"
        owner.send_and_get_reply(message_bus.AddMatch(rule))
        env = dict(IDLE_ENV, DBUS_SESSION_BUS_ADDRESS=address)

        with session(env=env, config=NO_STAGES) as s:
            assert owner.receive(timeout=2).body[0] == name
            call = new_method_call(endpoint, "Inhibit", "ss", ("test", "watching video"))
            (cookie,) = owner.send_and_get_reply(call).body
            release = new_method_call(endpoint, "UnInhibit", "u", (cookie,))

            with open_dbus_connection(address) as other:
                reply = other.send_and_get_reply(release)
                assert reply.header.message_type == MessageType.error

            respecting = notifier(s, 5000)
            input_idle = notifier(s, 20000, "input")
            line(input_idle.stderr, b"idle idled")
            owner.send_and_get_reply(release)
            line(respecting.stderr, b"idle idled")
            rows = s.finish()

    idled = [row[2] for row in rows if row[:2] == ["idle", "notify"] and row[3] == "idled"]
    assert idled == ["20000", "5000"], idled


def screensaver_disconnect():
    name = "org.freedesktop.ScreenSaver"
    endpoint = DBusAddress("/ScreenSaver", bus_name=name, interface=name)

    with bus() as address, open_dbus_connection(address) as observer:
        rule = f"type='signal',member='NameOwnerChanged',arg0='{name}'"
        observer.send_and_get_reply(message_bus.AddMatch(rule))
        env = dict(IDLE_ENV, DBUS_SESSION_BUS_ADDRESS=address)

        with session(env=env, config=NO_STAGES) as s:
            assert observer.receive(timeout=2).body[0] == name

            with open_dbus_connection(address) as owner:
                inhibit = new_method_call(endpoint, "Inhibit", "ss", ("test", "watching video"))
                reply = owner.send_and_get_reply(inhibit)
                assert reply.header.message_type == MessageType.method_return, reply
                respecting = notifier(s, 5000)
                input_idle = notifier(s, 20000, "input")
                line(input_idle.stderr, b"idle idled")

            line(respecting.stderr, b"idle idled")
            rows = s.finish()

    idled = [row[2] for row in rows if row[:2] == ["idle", "notify"] and row[3] == "idled"]
    assert idled == ["20000", "5000"], idled


def portal_idle_inhibit():
    name = "org.freedesktop.impl.portal.desktop.wm"
    endpoint = DBusAddress(
        "/org/freedesktop/portal/desktop",
        bus_name=name,
        interface="org.freedesktop.impl.portal.Inhibit",
    )
    handle = "/org/freedesktop/portal/desktop/request/test/watch"
    request = DBusAddress(handle, bus_name=name, interface="org.freedesktop.impl.portal.Request")

    with bus() as address, open_dbus_connection(address) as frontend:
        assert frontend.send_and_get_reply(
            message_bus.RequestName("org.freedesktop.portal.Desktop", 4)
        ).body == (1,)

        env = dict(IDLE_ENV, DBUS_SESSION_BUS_ADDRESS=address)

        with picker_session(config=NO_STAGES, env=env) as s:
            inhibit = new_method_call(
                endpoint, "Inhibit", "ossua{sv}", (handle, "test.app", "", 8, {})
            )
            reply = frontend.send_and_get_reply(inhibit)
            assert reply.header.message_type == MessageType.method_return, reply

            respecting = notifier(s, 5000)
            input_idle = notifier(s, 20000, "input")
            line(input_idle.stderr, b"idle idled")
            reply = frontend.send_and_get_reply(new_method_call(request, "Close"))
            assert reply.header.message_type == MessageType.method_return, reply
            line(respecting.stderr, b"idle idled")
            rows = s.finish()

    idled = [row[2] for row in rows if row[:2] == ["idle", "notify"] and row[3] == "idled"]
    assert idled == ["20000", "5000"], idled
