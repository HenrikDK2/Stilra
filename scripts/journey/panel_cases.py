"""Use the panel on the private desktop and observe its service requests."""

from concurrent.futures import ThreadPoolExecutor
from contextlib import closing

from jeepney import DBusAddress, HeaderFields, MatchRule, new_method_call
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from directory_events import MODIFY, DirectoryEvents
from files_cases import appearance, click
from pulse_case import pulse
from shell_cases import changed, wallpaper_pixel
from sharing import Bus, Cast, click as click_logical


RAIL_DOCK = (12, 118, 70, 56)
RAIL_WORKSPACES = (12, 12, 70, 90)
CALENDAR = (100, 710, 420, 345)
DRAWER = (105, 520, 365, 550)
NOTIFICATIONS = "org.freedesktop.Notifications"
PROPERTIES = "org.freedesktop.DBus.Properties"


def notify(connection):
    endpoint = DBusAddress("/org/freedesktop/Notifications", NOTIFICATIONS, NOTIFICATIONS)
    return connection.send_and_get_reply(
        new_method_call(
            endpoint,
            "Notify",
            "susssasa{sv}i",
            ("Journey", 0, "", "Journey reminder", "Read the journey notification", [], {}, 0),
        )
    ).body[0]


def desktop_panel(desktop):
    with pulse(desktop) as events:
        panel_interactions(desktop, events)


def panel_interactions(desktop, audio):
    desktop.step("launch Files from dock and see its running indicator")
    dock = appearance(desktop, RAIL_DOCK)
    click(desktop, 50, 135)
    desktop.mapped(rb'app_id=Some\("files"\)')
    changed(desktop, RAIL_DOCK, dock)

    desktop.step("switch workspaces from the rail")
    workspaces = appearance(desktop, RAIL_WORKSPACES)
    click(desktop, 50, 76)
    changed(desktop, RAIL_WORKSPACES, workspaces)
    click(desktop, 50, 35)
    desktop.golden(RAIL_WORKSPACES, workspaces, tolerance=12)
    click(desktop, 650, 450)
    desktop.key("Ctrl+w")
    wallpaper_pixel(desktop)

    desktop.step("open and close the calendar")
    calendar = appearance(desktop, CALENDAR)
    desktop.key("Super+n")
    changed(desktop, CALENDAR, calendar)
    desktop.key("Escape")
    desktop.golden(CALENDAR, calendar, tolerance=2)

    closed = appearance(desktop, DRAWER)
    dashboard_controls(desktop, closed, audio)
    desktop.golden(DRAWER, closed, tolerance=12)

    desktop.step("show a toast and open notification history")
    with closing(open_dbus_connection(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as connection:
        rule = MatchRule(interface=NOTIFICATIONS, member="NotificationClosed")
        connection.send_and_get_reply(message_bus.AddMatch(rule))
        notification = notify(connection)
        assert notification > 0
        desktop.mapped(rb'namespace="notifications"')
        desktop.key("Super+s")
        history = changed(desktop, DRAWER, closed)
        click(desktop, 280, 1026)
        changed(desktop, DRAWER, history)
        click(desktop, 270, 1031)
        while True:
            message = connection.receive(timeout=5)
            if message.header.fields.get(HeaderFields.member) == "NotificationClosed":
                assert message.body[0] == notification
                break
        desktop.key("Escape", "Escape")

    desktop.golden(DRAWER, closed, tolerance=12)
    sharing_indicator(desktop)


def dashboard_controls(desktop, closed, audio):
    desktop.step("show battery and change dashboard volume and brightness")
    desktop.key("Super+s")
    changed(desktop, DRAWER, closed)
    # The dashboard is bottom anchored. Its rows are measured in logical
    # pixels and compositor frames and pointer events use physical pixels.
    bottom = 1080 / 1.15 - 8
    top = bottom - (14 + 40 + 2 * 48 + 3 * 60 + 68 + 48 + 14)
    header = (153, round((top + 14) * 1.15), 60, 32)
    desktop.region(
        header,
        lambda shot: (
            shot.max_difference(
                closed.crop(header[0] - DRAWER[0], header[1] - DRAWER[1], *header[2:])
            )
            > 25
        ),
    )
    click_logical(desktop, 300, top + 74)
    assert audio.readline().startswith(b"volume ")
    level = desktop.home / "backlight/panel/brightness"
    original = level.read_text()
    with DirectoryEvents(level.parent, MODIFY) as events:
        click_logical(desktop, 320, top + 122)
        next(name for name in events.names() if name == b"brightness")
    assert level.read_text() != original

    desktop.step("toggle network and Bluetooth from the dashboard")
    with closing(open_dbus_connection(desktop.env["DBUS_SYSTEM_BUS_ADDRESS"])) as connection:
        watch_properties(connection)
        click_logical(desktop, 134, top + 176)
        assert property_changed(
            connection, "org.freedesktop.NetworkManager", "WirelessEnabled"
        ) == (
            "b",
            False,
        )
        click_logical(desktop, 285, top + 236)
        assert property_changed(connection, "org.bluez.Adapter1", "Powered") == ("b", False)

    desktop.step("play or pause the private MPRIS player")
    with closing(open_dbus_connection(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as connection:
        watch_properties(connection)
        click_logical(desktop, 346, bottom - 100)
        assert property_changed(connection, "org.mpris.MediaPlayer2.Player", "PlaybackStatus") == (
            "s",
            "Paused",
        )
    desktop.key("Escape")


def watch_properties(connection):
    rule = MatchRule(interface=PROPERTIES, member="PropertiesChanged")
    connection.send_and_get_reply(message_bus.AddMatch(rule))


def property_changed(connection, interface, name):
    while True:
        message = connection.receive(timeout=5)
        if message.header.fields.get(HeaderFields.member) == "PropertiesChanged":
            changed_interface, properties, _ = message.body
            if changed_interface == interface and name in properties:
                return properties[name]


def sharing_indicator(desktop):
    desktop.step("show panel sharing indicator during a monitor share")
    rail = (12, 520, 70, 260)
    baseline = appearance(desktop, rail)
    with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as bus:
        (interfaces,) = bus.call("Introspect", "", (), "org.freedesktop.DBus.Introspectable")
        if '<interface name="org.freedesktop.portal.ScreenCast">' not in interfaces:
            print("XFAIL panel sharing: private portal frontend omitted ScreenCast", flush=True)
            return
        bus.call(
            "Register", "sa{sv}", ("org.stilra.Journey", {}), "org.freedesktop.host.portal.Registry"
        )
        cast = Cast(bus)
        try:
            selections = {"types": ("u", 1), "multiple": ("b", False), "cursor_mode": ("u", 2)}
            bus.request("SelectSources", "oa{sv}", (cast.session,), selections)
            with ThreadPoolExecutor(max_workers=1) as worker:
                pending = worker.submit(bus.request, "Start", "osa{sv}", (cast.session, ""), {})
                desktop.mapped(rb'namespace="wm-share"')
                click_logical(desktop, 550, 385)
                click_logical(desktop, 535, 820)
                click_logical(desktop, 1310, 820)
                assert pending.result()["streams"]
            changed(desktop, rail, baseline)
        finally:
            cast.close()
        desktop.golden(rail, baseline, tolerance=2)
