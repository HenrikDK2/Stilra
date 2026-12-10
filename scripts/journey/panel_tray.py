"""Drive the StatusNotifier protocol through the panel on the private bus."""

import os
from contextlib import closing, nullcontext

from jeepney import DBusAddress, HeaderFields, MatchRule, new_method_call, new_method_return
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

from files_cases import click
from panel_sections import check_button_feedback
from pointer_feedback import assert_cursor
from visuals import config_edit, deadline, frost_backdrop, opaque_menu


ITEM = "/StatusNotifierItem"
WATCHER = "org.kde.StatusNotifierWatcher"
MAGENTA = (255, 0, 255)
CYAN = (0, 170, 255)
GREEN = (0, 220, 100)
PROPERTIES = {
    "Id": ("s", "journey-tray"),
    "Title": ("s", "Journey tray"),
    "Status": ("s", "Active"),
    "IconPixmap": ("a(iiay)", [(16, 16, bytes((255, 255, 0, 255)) * 256)]),
    "Menu": ("o", "/Menu"),
}
SUBMENU = (
    "(ia{sv}av)",
    (3, {"label": ("s", "Journey submenu"), "children-display": ("s", "submenu")}, []),
)
ROW = ("(ia{sv}av)", (7, {"label": ("s", "Open journey item")}, []))
DISABLED = ("(ia{sv}av)", (8, {"label": ("s", "Unavailable"), "enabled": ("b", False)}, []))


def receive(connection, member):
    message = connection.receive(timeout=5)
    assert message.header.fields.get(HeaderFields.member) == member, message.header.fields

    return message


def icon_position(frame, color=MAGENTA, scale=lambda pixels: pixels):
    return next(
        (
            (x, y + scale(10))
            for y in range(scale(100), frame.height)
            for x in map(scale, (24, 41, 58))
            if frame.pixel(x, y) == color
        ),
        None,
    )


def watcher_alive(connection):
    """Whether a running process owns the watcher name on the bus."""
    reply = connection.send_and_get_reply(message_bus.NameHasOwner(WATCHER), timeout=5)

    if not reply.body[0]:
        return False

    owner = DBusAddress("/org/freedesktop/DBus", "org.freedesktop.DBus", "org.freedesktop.DBus")
    pid = connection.send_and_get_reply(
        new_method_call(owner, "GetConnectionUnixProcessID", "s", (WATCHER,)), timeout=5
    ).body[0]

    try:
        os.close(os.pidfd_open(pid))
    except ProcessLookupError:
        return False

    return True


def await_watcher(connection):
    """Wait until the panel took over the watcher name from a predecessor still on the bus.

    A restarted panel maps before its tray service owns the name: the bus may still list the
    dead predecessor, and the new panel claims the name only after it sees that owner leave.
    """
    if watcher_alive(connection):
        return

    rule = MatchRule(
        type="signal",
        interface="org.freedesktop.DBus",
        member="NameOwnerChanged",
        sender="org.freedesktop.DBus",
    )
    rule.add_arg_condition(0, WATCHER)
    connection.send_and_get_reply(message_bus.AddMatch(rule), timeout=5)

    try:
        with deadline("the panel did not own the StatusNotifierWatcher name", seconds=8):
            while not watcher_alive(connection):
                connection.receive(timeout=8)
    finally:
        connection.send_and_get_reply(message_bus.RemoveMatch(rule), timeout=5)


def register(connection, item=ITEM, properties=PROPERTIES):
    await_watcher(connection)
    watcher = DBusAddress("/StatusNotifierWatcher", WATCHER, WATCHER)
    reply = connection.send_and_get_reply(
        new_method_call(watcher, "RegisterStatusNotifierItem", "s", (item,)), timeout=5
    )
    assert reply.body == (), reply.body
    request = receive(connection, "GetAll")
    connection.send(new_method_return(request, "a{sv}", (properties,)))


def clock_layout(frame):
    # Read the clock's bright glyph pixels around the centers of its three possible lines.
    def ink(first, last):
        return any(
            min(frame.pixel(x, frame.height + y)) > 130
            for y in range(first, last)
            for x in range(20, 63)
        )

    top, middle, bottom = ink(-62, -52), ink(-44, -40), ink(-28, -18)

    # Round digit bottoms (0, 6, 8, 9) reach into the stacked gap, so the gap window only
    # identifies the single-line clock; the layout then depended on the wall-clock hour.
    return top, middle and not (top or bottom), bottom


def assert_rail_rhythm(frame):
    # Identical artwork isolates layout pitch from differences in glyph bounds.
    colors = (MAGENTA, CYAN, GREEN)
    starts = [
        row
        for row in range(frame.height - 360, frame.height - 100)
        if frame.pixel(41, row) in colors and frame.pixel(41, row - 1) not in colors
    ]
    assert len(starts) == 3, starts
    pitches = [bottom - top for top, bottom in zip(starts, starts[1:])]
    # A 24 px cell plus a 4 px gap has a 32.2 px pitch at scale 1.15.
    assert all(32 <= pitch <= 33 for pitch in pitches), pitches

    for row in starts:
        columns = [x for x in range(83) if frame.pixel(x, row + 10) in colors]
        assert abs(columns[0] + columns[-1] - 82) <= 1, columns

    ink = []

    # End between the hour and minute lines, even when a minute glyph has ink at -40.
    for row in range(frame.height - 110, frame.height - 45):
        backdrop = frame.pixel(10, row)[0]

        if any(min(frame.pixel(x, row)) > backdrop + 12 for x in range(24, 59)):
            if not ink or ink[-1][-1] != row - 1:
                ink.append([])

            ink[-1].append(row)

    assert len(ink) == 3, ink
    chevron, divider, hour = ink
    above = divider[0] - chevron[-1] - 1
    below = hour[0] - divider[-1] - 1
    # The hour's first covered row varies by digit and fractional pixel rounding.
    assert abs(above - below) <= 3, (above, below)


def tray_layouts(desktop):
    from panel_tray_preferences import tray_preferences

    address = desktop.env["DBUS_SESSION_BUS_ADDRESS"]
    stacked = (True, False, True)
    compact = (False, True, False)

    with closing(open_dbus_connection(address)) as app:
        desktop.step("see one column and a stacked clock after the fixture services leave")
        register(app)

        # Own deadline: without one a stall here inherits the whole remaining case budget.
        with deadline("one tray icon column with a stacked clock did not appear", 10):
            sparse = desktop.until_frame(
                lambda frame: icon_position(frame) is not None and clock_layout(frame) == stacked
            )

        with closing(open_dbus_connection(address)) as extra:
            desktop.step("keep the stacked clock at five items and hide a passive item")

            for index in range(3):
                color = CYAN if index == 1 else GREEN
                register(
                    extra,
                    f"{ITEM}/Extra{index}",
                    {
                        **PROPERTIES,
                        "Id": ("s", f"journey-extra-{index}"),
                        "Status": ("s", "Passive" if index == 2 else "Active"),
                        "IconPixmap": ("a(iiay)", [(16, 16, bytes((255, *color)) * 256)]),
                    },
                )

            five = desktop.until_frame(
                lambda frame: (
                    icon_position(frame, CYAN) is not None and clock_layout(frame) == stacked
                )
            )
            assert icon_position(five, CYAN)[0] == 41
            desktop.step("see equal tray gaps and a centered divider on the stacked rail")
            assert_rail_rhythm(five)

            desktop.step("switch to two columns and a one-line clock at six items")

            with closing(open_dbus_connection(address)) as last:
                register(last, properties={**PROPERTIES, "Id": ("s", "journey-sixth")})
                desktop.until_frame(
                    lambda frame: (
                        clock_layout(frame) == compact
                        and (position := icon_position(frame, CYAN)) is not None
                        and position[0] != 41
                    )
                )

            desktop.step("restore the five-item layout when the sixth item disconnects")
            desktop.until_frame(
                lambda frame: (
                    icon_position(frame, CYAN) == icon_position(five, CYAN)
                    and clock_layout(frame) == stacked
                )
            )

        desktop.step("restore the single column when the extra items disconnect")
        restored = desktop.until_frame(
            lambda frame: (
                icon_position(frame) == icon_position(sparse) and clock_layout(frame) == stacked
            )
        )
        desktop.step("show the date tooltip over the stacked clock")
        region = (90, restored.height - 100, 145, 95)
        background = restored.crop(*region)
        desktop.until_frame(
            lambda frame: frame.crop(*region).max_difference(background) > 30,
            trigger=lambda: desktop.pointer(f"move 41 {restored.height - 43}"),
        )

        with config_edit(
            desktop,
            lambda text: text.replace(
                "dock = files", 'dock = files\n tray-order = "journey-priority journey-offline"'
            ),
        ):
            desktop.step("insert a preconfigured tray item above an earlier registration")

            with closing(open_dbus_connection(address)) as priority:
                register(
                    priority,
                    properties={
                        **PROPERTIES,
                        "Id": ("s", "journey-priority"),
                        "IconPixmap": ("a(iiay)", [(16, 16, bytes((255, *CYAN)) * 256)]),
                    },
                )
                desktop.until_frame(
                    lambda frame: (
                        (first := icon_position(frame, CYAN)) is not None
                        and (second := icon_position(frame)) is not None
                        and first[1] < second[1]
                    )
                )

    tray_preferences(desktop)


def tray(desktop):
    desktop.step("see an application register its tray icon")

    # The journey's installed desktop apps have no StatusNotifierItem service.
    # Use the same private-bus peer transport as the other service interactions.
    with (
        nullcontext() if desktop.shot else frost_backdrop(desktop) as backdrop,
        closing(open_dbus_connection(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as connection,
    ):
        register(connection)
        scale = desktop.shot.px if desktop.shot else lambda pixels: pixels
        shown = desktop.until_frame(lambda frame: icon_position(frame, scale=scale) is not None)
        x, y = icon_position(shown, scale=scale)

        desktop.step("activate the tray item with a left click")
        check_button_feedback(desktop, (x, y), (77, y), (x - 16, y - 11, 6, 22))
        click(desktop, x, y)
        activate = receive(connection, "Activate")
        assert all(coordinate > 0 for coordinate in activate.body)
        connection.send(new_method_return(activate))

        desktop.step("send secondary activation and scroll to the app")
        click(desktop, x, y, "middle")
        connection.send(new_method_return(receive(connection, "SecondaryActivate")))
        desktop.pointer("scroll down")
        scroll = receive(connection, "Scroll")
        assert scroll.body[0] != 0 and scroll.body[1] == "vertical"
        connection.send(new_method_return(scroll))

        desktop.step("open and select a tray menu row with the pointer")
        click(desktop, x, y, "right")
        about = receive(connection, "AboutToShow")
        assert about.body == (0,)
        connection.send(new_method_return(about, "b", (False,)))
        layout = receive(connection, "GetLayout")
        assert layout.body[:2] == (0, 1)
        connection.send(new_method_return(layout, "u(ia{sv}av)", (1, (0, {}, [SUBMENU]))))

        if desktop.shot:
            top = max(0, y - scale(210))
            area = (scale(90), top, scale(270), shown.height - top)
            frame = desktop.until_frame(
                lambda frame: frame.crop(*area).max_difference(shown.crop(*area)) > 30
            )
            desktop.shot.save(
                frame, (scale(83), top, scale(282), frame.height - top), physical=True
            )
            return

        with deadline("tray menu did not cover both stripes with opaque padding"):
            desktop.until_frame(lambda frame: opaque_menu(frame, backdrop, y))

        # The menu anchors to the tile's top edge, above the first row.
        row_y = y + 20
        check_button_feedback(desktop, (140, row_y), (88, row_y))
        # Resting on the submenu row opens its page with no click.

        about = receive(connection, "AboutToShow")
        assert about.body == (3,)
        connection.send(new_method_return(about, "b", (False,)))
        layout = receive(connection, "GetLayout")
        assert layout.body[:2] == (3, 1)
        connection.send(new_method_return(layout, "u(ia{sv}av)", (1, (3, {}, [ROW, DISABLED]))))
        child_x = 321
        # The submenu aligns its Back row with the parent row. The action is
        # one 32-logical-pixel row lower at 1.15 scale.
        child_y = row_y + 37
        probe = (child_x, child_y - 4, 8, 8)
        desktop.until_frame(
            lambda frame: frame.crop(*probe).max_difference(shown.crop(*probe)) > 30,
        )
        disabled = child_x + 5, child_y + 37
        desktop.pointer(f"move {disabled[0]} {disabled[1]}")
        assert_cursor(desktop, *disabled, "default", "left_ptr")
        click(desktop, *disabled)
        check_button_feedback(desktop, (child_x + 5, child_y), disabled)
        click(desktop, child_x + 5, child_y)
        event = receive(connection, "Event")
        assert event.body[:2] == (7, "clicked")
        connection.send(new_method_return(event))

    desktop.step("remove the tray icon when its application exits")
    desktop.until_frame(lambda frame: icon_position(frame) is None)
