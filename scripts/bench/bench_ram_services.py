"""Service reply milestones for the private desktop memory runner."""

import time

from jeepney import HeaderFields, MessageType, new_method_return


def wait_for_authentication_agent(authority, login, expected):
    while True:
        message = authority.receive(timeout=10)

        if message.header.message_type != MessageType.method_call:
            continue

        member = message.header.fields.get(HeaderFields.member)

        if member == "GetSessionByPID":
            authority.send(new_method_return(message, "o", ("/session",)))
        elif member == "Get" and message.body == (login + ".Session", "Id"):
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
