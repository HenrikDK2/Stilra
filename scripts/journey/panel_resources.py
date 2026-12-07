"""Observe panel readings and writes through kernel counters and private services."""

from contextlib import closing
from itertools import groupby
from pathlib import Path

from jeepney import DBusAddress, HeaderFields, MatchRule, new_method_call
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from directory_events import DirectoryEvents, OPEN
from visuals import deadline


def watch_properties(connection):
    rule = MatchRule(interface="org.freedesktop.DBus.Properties", member="PropertiesChanged")
    connection.send_and_get_reply(message_bus.AddMatch(rule))


def property_changed(connection, interface, name):
    while True:
        message = connection.receive(timeout=5)

        if message.header.fields.get(HeaderFields.member) == "PropertiesChanged":
            changed_interface, properties, _ = message.body

            if changed_interface == interface and name in properties:
                return properties[name]


def toggle_tray_service(desktop, name):
    nm = "org.freedesktop.NetworkManager"
    properties = {
        "Wi-Fi": (nm, "WirelessEnabled", ("b", True)),
        "Ethernet": (nm + ".Device", "ActiveConnection", ("o", "/")),
        "Bluetooth": ("org.bluez.Adapter1", "Powered", ("b", True)),
    }

    with closing(open_dbus_connection(desktop.env["DBUS_SYSTEM_BUS_ADDRESS"])) as connection:
        if name in properties:
            interface, key, expected = properties[name]
            watch_properties(connection)
            desktop.key("Tab", "Return")
            assert property_changed(connection, interface, key) == expected
            return

        assert name == "VPN"
        rule = MatchRule(interface="org.freedesktop.DBus.ObjectManager", member="InterfacesAdded")
        connection.send_and_get_reply(message_bus.AddMatch(rule))
        desktop.key("Tab", "Return")

        with deadline("the VPN switch did not activate its profile"):
            message = connection.receive(timeout=5)
            assert message.body[0] == "/active/vpn", message.body


def update_battery(desktop, state):
    endpoint = DBusAddress(
        "/org/freedesktop/UPower", "org.freedesktop.UPower", "org.stilra.Fixture.Power"
    )

    with closing(open_dbus_connection(desktop.env["DBUS_SYSTEM_BUS_ADDRESS"])) as connection:
        connection.send_and_get_reply(new_method_call(endpoint, "Update", "budxx", state))


def battery_states(desktop, rail_point):
    desktop.step("show measured battery estimates and power states in the tray")
    reading = (105, 881, 305, 46)
    x, y = rail_point
    plug = (x - 3, y - 5, 7, 11)

    states = (
        (True, 2, 72.0, 0, 0),
        (False, 1, 72.0, 0, 2100),
        (False, 5, 80.0, 0, 0),
        (False, 4, 100.0, 0, 0),
    )

    for state in states:
        previous = desktop.until_frame(lambda _: True).crop(*reading)
        update_battery(desktop, state)
        desktop.region(reading, lambda frame: frame.max_difference(previous) > 24)

        if not state[0]:
            with deadline("the battery rail glyph did not paint its external power plug"):
                desktop.region(
                    plug,
                    lambda frame: any(
                        min(frame.pixel(x, y)) > 200
                        for x in range(frame.width)
                        for y in range(frame.height)
                    ),
                )

    update_battery(desktop, (True, 2, 100.0, 6000, 0))


def counter(directory, name, contents):
    update = directory / (name + ".new")
    update.write_text(contents)
    update.replace(directory / name)


def cpu(directory, busy, idle):
    # Guest time is already counted in user time.
    counter(directory, "stat", f"cpu  {busy} 0 0 {idle} 0 0 0 0 {busy} 0\n")


def memory(directory, used):
    counter(directory, "meminfo", f"MemTotal: 10000 kB\nMemAvailable: {10000 - used * 100} kB\n")


def prepare(root, env):
    directory = root / "panel-proc"
    directory.mkdir()
    cpu(directory, 0, 100)
    memory(directory, 99)
    env["WM_TEST_PANEL_PROC"] = str(directory)


def ink_runs(frame, left=0, right=None):
    right = frame.width if right is None else right
    columns = range(left, right)

    def lit(x):
        return any(min(frame.pixel(x, y)) > 150 for y in range(frame.height))

    return [tuple(run) for is_lit, run in groupby(columns, lit) if is_lit]


def readings(frame):
    groups = []

    for run in ink_runs(frame):
        if not groups or run[0] - groups[-1][-1][-1] >= 11:
            groups.append([])

        groups[-1].append(run)

    return [
        (group[0][0], tuple(run for run in group if run[0] - group[0][0] >= 19)) for group in groups
    ]


def visible(desktop, area, digits, different=None, same_value=False):
    def matches(frame):
        groups = readings(frame)

        if tuple(len(runs) for _, runs in groups) != digits:
            return False

        # Compare complete same-scale numeral and percent masks, independent of x.
        if same_value or different:
            masks = masks_of(frame, groups)

            if same_value:
                return len(set(masks)) == 1

            return masks[1] != different[1] and masks[2] != different[2]

        return True

    return desktop.region(area, matches)


def masks_of(frame, groups):
    return [
        bytes(
            min(frame.pixel(x, y)) > 150
            for y in range(frame.height)
            for x in range(runs[0][0], runs[-1][-1] + 1)
        )
        for _, runs in groups
    ]


def exercise(desktop, header_y, approach, show):
    area = (104, header_y + 7, 250, 22)
    directory = Path(desktop.env["WM_TEST_PANEL_PROC"])

    with deadline("the dashboard did not render the requested CPU and RAM readings"):
        # A dashboard that starts reading only after the click will see the
        # same counters twice. Prime while closed, then open with new counters.
        with DirectoryEvents(directory, OPEN) as events:
            approach()
            names = events.names()
            assert next(names) == b"stat"
            assert next(names) == b"meminfo"
            cpu(directory, 9, 191)
            show()

        original = visible(desktop, area, (4, 2, 3))
        original_groups = readings(original)

        cpu(directory, 17, 283)
        memory(directory, 98)
        steady = visible(desktop, area, (4, 2, 3), different=masks_of(original, original_groups))
        assert [x for x, _ in readings(steady)] == [x for x, _ in original_groups]

        cpu(directory, 27, 373)
        wider_cpu = visible(desktop, area, (4, 3, 3))
        assert readings(wider_cpu)[2][0] > original_groups[2][0]

        memory(directory, 100)
        wider_ram = visible(desktop, area, (4, 3, 4))
        assert [x for x, _ in readings(wider_ram)] == [x for x, _ in readings(wider_cpu)]

        cpu(directory, 127, 373)
        visible(desktop, area, (4, 4, 4), same_value=True)
