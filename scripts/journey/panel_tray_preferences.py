"""Reorder, hide and restore registered tray items on a managed panel."""

from contextlib import closing

from jeepney.io.blocking import open_dbus_connection

from dock_drag_fixture import panel_stopped, system_panel
from files_cases import click
from panel_tray import CYAN, GREEN, ITEM, MAGENTA, PROPERTIES, icon_position, register
from visuals import deadline


OVERFLOW = (255, 0, 50)


def tray_preferences(desktop):
    address = desktop.env["DBUS_SESSION_BUS_ADDRESS"]
    xdg = desktop.home / "tray-settings"
    source = xdg / "stilra/config.managed"
    overlay = source.with_name("config.local")
    source.parent.mkdir(parents=True)
    declared = 'panel {\n tray-hidden = ""\n tray-order = "journey-priority journey-offline"\n}\n'
    source.write_text(declared)
    overlay.write_text("panel {\n week = none\n}\n")
    priority = colored_item("journey-priority", CYAN)

    def ordered(first, second):
        return desktop.until_frame(
            lambda frame: (
                (a := icon_position(frame, first)) is not None
                and (b := icon_position(frame, second)) is not None
                and (a[1], a[0]) < (b[1], b[0])
            )
        )

    with (
        panel_stopped(desktop),
        closing(open_dbus_connection(address)) as app,
        closing(open_dbus_connection(address)) as preferred,
    ):
        with system_panel(desktop, source, xdg):
            desktop.step("reorder a preconfigured tray across an offline priority")
            register(app)
            register(preferred, properties=priority)
            frame = ordered(CYAN, MAGENTA)
            drag(desktop, icon_position(frame), icon_position(frame, CYAN))
            frame = ordered(MAGENTA, CYAN)
            reordered = 'tray-order = "journey-tray journey-offline journey-priority"'
            assert reordered in overlay.read_text()

            desktop.step("return keyboard focus to the clock after dismissing tray settings")

            with deadline("tray menu did not return keyboard focus to the clock"):
                frame = verify_clock_focus(desktop, frame)

            desktop.step("hide each third-party icon through the clock menu")
            toggle_tray_item(desktop, frame)
            frame = desktop.until_frame(
                lambda shot: icon_position(shot) is None and icon_position(shot, CYAN) is not None
            )
            toggle_tray_item(desktop, frame)
            desktop.until_frame(lambda shot: icon_position(shot, CYAN) is None)
            assert 'tray-hidden = "journey-tray journey-priority"' in overlay.read_text()

        with system_panel(desktop, source, xdg):
            desktop.step("restore both hidden items from the clock after panel restart")
            register(preferred, properties=priority)
            register(app)
            frame = desktop.until_frame(
                lambda shot: icon_position(shot) is None and icon_position(shot, CYAN) is None
            )
            toggle_tray_item(desktop, frame)
            frame = desktop.until_frame(lambda shot: icon_position(shot) is not None)
            toggle_tray_item(desktop, frame, last=True)
            ordered(MAGENTA, CYAN)
            assert 'tray-hidden = ""' in overlay.read_text()

            with closing(open_dbus_connection(address)) as extra:
                tray_overflow(desktop, extra, overlay)

    assert source.read_text() == declared and "week = none" in overlay.read_text()


def tray_overflow(desktop, connection, overlay):
    desktop.step("keep the overflow off the rail and reinsert an offline priority")

    for index in range(58):
        register(connection, f"{ITEM}/Fill{index}", colored_item(f"journey-fill-{index}", CYAN))

    register(connection, f"{ITEM}/Overflow", colored_item("journey-overflow", OVERFLOW))
    icon_fallback = {
        **colored_item("", GREEN),
        "IconName": ("s", "journey-offline"),
        "Title": ("s", "Journey offline"),
    }
    register(connection, f"{ITEM}/Offline", icon_fallback)
    grid = desktop.until_frame(lambda shot: icon_position(shot, GREEN) is not None)
    assert icon_position(grid, OVERFLOW) is None
    tray = icon_position(grid)
    offline = icon_position(grid, GREEN)
    assert tray[1] == offline[1] and tray[0] < offline[0]

    desktop.step("reorder adjacent items in the two-column tray")
    drag(desktop, offline, tray)
    grid = desktop.until_frame(lambda shot: icon_position(shot, GREEN) == tray)

    desktop.step("navigate the visibility menu across multiple pages")
    opened = open_tray_settings(desktop, grid)
    area = (90, grid.height - 230, 150, 195)
    desktop.until_frame(
        lambda shot: shot.crop(*area).max_difference(opened.crop(*area)) > 30,
        trigger=lambda: desktop.key("End", "Return"),
    )
    desktop.key("Home", "Down", "Return")
    desktop.until_frame(lambda shot: shot.crop(*area).max_difference(grid.crop(*area)) < 3)
    assert 'tray-hidden = "journey-fill-4"' in overlay.read_text()


def drag(desktop, source, target):
    desktop.pointer(
        f"move {source[0]} {source[1]}",
        "button left down",
        f"move {target[0]} {target[1]}",
        "button left up",
    )


def colored_item(id, color):
    return {
        **PROPERTIES,
        "Id": ("s", id),
        "Title": ("s", id),
        "IconPixmap": ("a(iiay)", [(16, 16, bytes((255, *color)) * 256)]),
    }


def toggle_tray_item(desktop, frame, *, last=False):
    open_tray_settings(desktop, frame)
    desktop.key("End" if last else "Home", "Return")


def open_tray_settings(desktop, frame, *, scale=lambda n: n, trigger=None):
    area = (scale(90), frame.height - scale(125), scale(150), scale(100))

    return desktop.until_frame(
        lambda shot: shot.crop(*area).max_difference(frame.crop(*area)) > 30,
        trigger=trigger or (lambda: click(desktop, scale(41), frame.height - scale(43), "right")),
    )


def verify_clock_focus(desktop, frame, *, scale=lambda n: n):
    y = frame.height - scale(43)
    focus_area = (scale(9), y - scale(19), scale(64), scale(39))
    menu_area = (scale(90), frame.height - scale(125), scale(150), scale(100))
    focus_color = bytes((247, 181, 74))

    # Focus the rail without opening a popup that restores the prior keyboard target.
    click(desktop, scale(4), y)
    desktop.until_frame(
        lambda shot: focus_color in shot.crop(*focus_area).data,
        trigger=lambda: desktop.key(*(["Tab"] * 32)),
    )
    opened = open_tray_settings(
        desktop, frame, scale=scale, trigger=lambda: desktop.key("Shift+F10")
    )

    return desktop.until_frame(
        lambda shot: (
            shot.crop(*menu_area).max_difference(opened.crop(*menu_area)) > 30
            and focus_color in shot.crop(*focus_area).data
        ),
        trigger=lambda: desktop.key("Escape"),
    )
