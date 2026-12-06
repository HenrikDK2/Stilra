"""Drive the StatusNotifier protocol through the panel on the private bus."""

from contextlib import closing

from jeepney import DBusAddress, HeaderFields, new_method_call, new_method_return
from jeepney.io.blocking import open_dbus_connection

from files_cases import click
from visuals import assert_opaque_menu, frost_backdrop


ITEM = "/StatusNotifierItem"
WATCHER = "org.kde.StatusNotifierWatcher"
MAGENTA = (255, 0, 255)
CYAN = (0, 170, 255)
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


def receive(connection, member):
    message = connection.receive(timeout=5)
    assert message.header.fields.get(HeaderFields.member) == member, message.header.fields

    return message


def icon_position(frame, color=MAGENTA):
    return next(
        (
            (x, y + 10)
            for y in range(100, frame.height)
            for x in (24, 41, 58)
            if frame.pixel(x, y) == color
        ),
        None,
    )


def register(connection, item=ITEM, properties=PROPERTIES):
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

    return ink(-62, -52), ink(-47, -38), ink(-28, -18)


def tray_layouts(desktop):
    address = desktop.env["DBUS_SESSION_BUS_ADDRESS"]
    stacked = (True, False, True)
    compact = (False, True, False)

    with closing(open_dbus_connection(address)) as app:
        desktop.step("see one column and a stacked clock after the fixture services leave")
        register(app)
        # The Pulse sink and notifications remain under the app icon.
        sparse = desktop.until_frame(
            lambda frame: (
                icon_position(frame) == (41, frame.height - 207) and clock_layout(frame) == stacked
            )
        )

        with closing(open_dbus_connection(address)) as extra:
            desktop.step("keep the stacked clock at seven items and hide a passive item")

            for index in range(5):
                color = CYAN if index == 3 else (0, 220, 100)
                register(
                    extra,
                    f"{ITEM}/Extra{index}",
                    {
                        **PROPERTIES,
                        "Id": ("s", f"journey-extra-{index}"),
                        "Status": ("s", "Passive" if index == 4 else "Active"),
                        "IconPixmap": ("a(iiay)", [(16, 16, bytes((255, *color)) * 256)]),
                    },
                )

            seven = desktop.until_frame(
                lambda frame: (
                    icon_position(frame, CYAN) is not None and clock_layout(frame) == stacked
                )
            )
            assert icon_position(seven, CYAN)[0] == 41

            desktop.step("switch to two columns and a one-line clock at eight items")

            with closing(open_dbus_connection(address)) as last:
                register(last, properties={**PROPERTIES, "Id": ("s", "journey-eighth")})
                desktop.until_frame(
                    lambda frame: (
                        clock_layout(frame) == compact
                        and (position := icon_position(frame, CYAN)) is not None
                        and position[0] != 41
                    )
                )

            desktop.step("restore the seven-item layout when the eighth item disconnects")
            desktop.until_frame(
                lambda frame: (
                    icon_position(frame, CYAN) == icon_position(seven, CYAN)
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


def tray(desktop):
    desktop.step("see an application register its tray icon")

    # The journey's installed desktop apps have no StatusNotifierItem service.
    # Use the same private-bus peer transport as the other service interactions.
    with (
        frost_backdrop(desktop),
        closing(open_dbus_connection(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as connection,
    ):
        register(connection)
        shown = desktop.until_frame(lambda frame: icon_position(frame) is not None)
        x, y = icon_position(shown)

        desktop.step("activate the tray item with a left click")
        click(desktop, x, y)
        activate = receive(connection, "Activate")
        assert all(coordinate > 0 for coordinate in activate.body)
        connection.send(new_method_return(activate))

        desktop.step("open and select a tray menu row with the pointer")
        click(desktop, x, y, "right")
        about = receive(connection, "AboutToShow")
        assert about.body == (0,)
        connection.send(new_method_return(about, "b", (False,)))
        layout = receive(connection, "GetLayout")
        assert layout.body[:2] == (0, 1)
        connection.send(new_method_return(layout, "u(ia{sv}av)", (1, (0, {}, [SUBMENU]))))
        area = (90, y - 10, 200, 20)
        opened = desktop.until_frame(
            lambda frame: frame.crop(*area).max_difference(shown.crop(*area)) > 30,
        )
        assert_opaque_menu(opened, shown, y)
        click(desktop, 140, y)

        about = receive(connection, "AboutToShow")
        assert about.body == (3,)
        connection.send(new_method_return(about, "b", (False,)))
        layout = receive(connection, "GetLayout")
        assert layout.body[:2] == (3, 1)
        connection.send(new_method_return(layout, "u(ia{sv}av)", (1, (3, {}, [ROW]))))
        child_x = 321
        probe = (child_x, y - 45, 1, 120)
        child = desktop.until_frame(
            lambda frame: frame.crop(*probe).max_difference(shown.crop(*probe)) > 30,
        )
        child_top = next(
            row
            for row in range(y - 45, y + 75)
            if child.pixel(child_x, row) != shown.pixel(child_x, row)
        )
        click(desktop, child_x + 5, child_top + 64)
        event = receive(connection, "Event")
        assert event.body[:2] == (7, "clicked")
        connection.send(new_method_return(event))

    desktop.step("remove the tray icon when its application exits")
    desktop.until_frame(lambda frame: icon_position(frame) is None)
