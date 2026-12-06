"""Drive the StatusNotifier protocol through the panel on the private bus."""

from contextlib import closing

from jeepney import DBusAddress, HeaderFields, new_method_call, new_method_return
from jeepney.io.blocking import open_dbus_connection

from files_cases import click


ITEM = "/StatusNotifierItem"
WATCHER = "org.kde.StatusNotifierWatcher"
MAGENTA = (255, 0, 255)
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


def icon_y(frame):
    return next((y for y in range(frame.height) if frame.pixel(24, y) == MAGENTA), None)


def tray(desktop):
    desktop.step("see an application register its tray icon")

    # The journey's installed desktop apps have no StatusNotifierItem service.
    # Use the same private-bus peer transport as the other service interactions.
    with closing(open_dbus_connection(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as connection:
        watcher = DBusAddress("/StatusNotifierWatcher", WATCHER, WATCHER)
        reply = connection.send_and_get_reply(
            new_method_call(watcher, "RegisterStatusNotifierItem", "s", (ITEM,)), timeout=5
        )
        assert reply.body == (), reply.body
        properties = receive(connection, "GetAll")
        connection.send(new_method_return(properties, "a{sv}", (PROPERTIES,)))
        shown = desktop.until_frame(lambda frame: icon_y(frame) is not None)
        y = icon_y(shown) + 10

        desktop.step("activate the tray item with a left click")
        click(desktop, 24, y)
        activate = receive(connection, "Activate")
        assert all(coordinate > 0 for coordinate in activate.body)
        connection.send(new_method_return(activate))

        desktop.step("open and select a tray menu row with the pointer")
        click(desktop, 24, y, "right")
        about = receive(connection, "AboutToShow")
        assert about.body == (0,)
        connection.send(new_method_return(about, "b", (False,)))
        layout = receive(connection, "GetLayout")
        assert layout.body[:2] == (0, 1)
        connection.send(new_method_return(layout, "u(ia{sv}av)", (1, (0, {}, [SUBMENU]))))
        desktop.region(
            (90, y - 10, 200, 20),
            lambda crop: crop.max_difference(shown.crop(90, y - 10, 200, 20)) > 30,
        )
        click(desktop, 140, y)

        about = receive(connection, "AboutToShow")
        assert about.body == (3,)
        connection.send(new_method_return(about, "b", (False,)))
        layout = receive(connection, "GetLayout")
        assert layout.body[:2] == (3, 1)
        connection.send(new_method_return(layout, "u(ia{sv}av)", (1, (3, {}, [ROW]))))
        desktop.region(
            (90, y + 22, 200, 8),
            lambda crop: crop.max_difference(shown.crop(90, y + 22, 200, 8)) > 30,
        )
        click(desktop, 140, y + 16)
        event = receive(connection, "Event")
        assert event.body[:2] == (7, "clicked")
        connection.send(new_method_return(event))

    desktop.step("remove the tray icon when its application exits")
    desktop.until_frame(lambda frame: icon_y(frame) is None)
