"""Service reply milestones for the private desktop memory runner."""

from contextlib import closing
import time

from jeepney import HeaderFields, MessageType, new_method_return
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from panel_cases import notify
from polkit_cases import AUTHORITY, LOGIN
from portal_cases import SHORTCUTS, register_app
from pulse_case import pulse
from sharing import Bus, start_audio_video, start_buses


def start_services(stack, root, env, binaries, child):
    start_buses(stack, root, env)
    authority = stack.enter_context(closing(open_dbus_connection(env["DBUS_SYSTEM_BUS_ADDRESS"])))

    for name in (LOGIN, AUTHORITY):
        assert authority.send_and_get_reply(message_bus.RequestName(name, 4)).body == (1,)

    start_audio_video(stack, env, child)
    pulse_events = stack.enter_context(pulse(env))
    peer = child(stack, [binaries / "examples/panel-fixtures", "nm", "battery"], env)
    assert sorted(peer.stdout.readline().strip() for _ in range(2)) == [
        b"ready nm",
        b"ready power",
    ]

    return authority, pulse_events, peer.stdout


def wait_for_authentication_agent(authority, expected):
    while True:
        message = authority.receive(timeout=10)

        if message.header.message_type != MessageType.method_call:
            continue

        member = message.header.fields.get(HeaderFields.member)

        if member == "GetSessionByPID":
            authority.send(new_method_return(message, "o", ("/session",)))
        elif member == "Get" and message.body == (LOGIN + ".Session", "Id"):
            authority.send(new_method_return(message, "v", (("s", "ram"),)))
        elif member == expected:
            authority.send(new_method_return(message))
            return time.monotonic_ns()


def watcher_times(pulse_events, bus_events, start):
    times = {}

    for events, pending in (
        (pulse_events, {"audio_snapshot"}),
        (bus_events, {"battery_snapshot", "network_snapshot", "nm_registered"}),
    ):
        for line in iter(events.readline, b""):
            name, _, stamp = line.decode().strip().partition(" ")

            if name in pending:
                times[f"{name}_ns"] = int(stamp) - start
                pending.remove(name)

                if not pending:
                    break

        assert not pending, pending

    return times


def log_time(path, *markers):
    for line in path.read_bytes().splitlines():
        if all(marker in line for marker in markers):
            return int(line.split(b"mono_ns=", 1)[1].split()[0])

    raise AssertionError((path, markers))


def capture_portal(env, capture):
    with closing(Bus(env["DBUS_SESSION_BUS_ADDRESS"])) as bus:
        register_app(bus)
        start = time.monotonic_ns()
        created = bus.request(
            "CreateSession", "a{sv}", (), {"session_handle_token": ("s", "ram")}, SHORTCUTS
        )
        assert created["session_handle"]
        return capture("portal-shortcuts", request_ns=time.monotonic_ns() - start)


def capture_notification(env, desktop, capture):
    with closing(open_dbus_connection(env["DBUS_SESSION_BUS_ADDRESS"])) as connection:
        start = time.monotonic_ns()
        assert notify(connection) > 0
        desktop.mapped(b'namespace="notifications"')
        return capture("notification", map_ns=time.monotonic_ns() - start)


def send_notifications(env, count):
    with closing(open_dbus_connection(env["DBUS_SESSION_BUS_ADDRESS"])) as connection:
        for _ in range(count):
            assert notify(connection) > 0
