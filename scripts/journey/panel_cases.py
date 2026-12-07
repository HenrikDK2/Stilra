"""Use the panel on the private desktop and observe its service requests."""

import shutil
import subprocess
from contextlib import closing
from pathlib import Path

from jeepney import DBusAddress, HeaderFields, MatchRule, new_method_call
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection
from panel_tray import clock_layout, tray, tray_layouts

from dock_drag import dock_drag
from dock_launch import appimage_launch, dock_launch, keep_dock_app
from dock_previews import dock_previews
from files_cases import appearance, click
from files_fixture import APPIMAGE_RGB, fixture_appimages
from panel_resources import property_changed, watch_properties
from panel_sound import check_name_tip, check_track_title
from panel_sections import (
    DRAWER,
    WALLPAPER,
    calendar_feedback,
    check_button_feedback,
    click_status,
    cursor_capture,
    dashboard_controls,
    open_drawer,
    open_tray_section,
    status_point,
    tray_sections,
)
from portal_cases import register_app
from pointer_feedback import assert_cursor
from screenshot import live_chip
from shell_cases import changed, wallpaper_pixel
from sharing import MONITOR, Bus, Cast, consumer, start_cast, stream_format
from visuals import (
    assert_frost,
    assert_opaque_menu,
    config_edit,
    deadline,
    focus_outline,
    frost_backdrop,
    outline,
)


RAIL_DOCK = (3, 109, 70, 56)
CALENDAR = (100, 710, 420, 345)
RAIL_PIXELS = 83  # 72 logical px at the journey scale 1.15
NOTIFICATIONS = "org.freedesktop.Notifications"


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
    panel_frost(desktop)
    dock_launch(desktop)
    appimage_launch(desktop)
    dock_icons(desktop)
    dock_drag(desktop)

    with cursor_capture(desktop):
        tray(desktop)
        panel_interactions(desktop, desktop.audio)

    desktop.panel_peers.terminate()
    desktop.panel_peers.wait(timeout=5)
    tray_layouts(desktop)


def workspace_labels(desktop):
    desktop.step("see both workspace labels and switch by clicking their digits")
    centers = (28, 60)

    def labeled(frame, selected):
        for row, y in enumerate(centers):
            active = row == selected
            fill = frame.pixel(26, y)

            if (fill == (245, 165, 36)) != active:
                return False

            # Sample only the digit area, clear of the pill outline.
            ink = sum(
                max(frame.pixel(x, yy)) < 100 if active else min(frame.pixel(x, yy)) > 120
                for yy in range(y - 8, y + 9)
                for x in range(35, 48)
            )

            if ink < 8:
                return False

        return True

    with deadline("the rail clock did not show digits"):
        desktop.until_frame(lambda frame: any(clock_layout(frame)))

    with deadline("the active and empty workspace pills did not both show digits"):
        desktop.until_frame(lambda frame: labeled(frame, 0))

    def select(row):
        click(desktop, 41, centers[row])
        desktop.pointer("move 77 67")

    for selected in (1, 0):
        with deadline(f"clicking workspace {selected + 1}'s digit did not select its labeled pill"):
            desktop.until_frame(
                lambda frame: labeled(frame, selected),
                trigger=lambda: select(selected),
            )


def dock_icons(desktop):
    flow = Path(shutil.which("wm", path=desktop.env["PATH"])).parent / "examples/flow-client"
    image = fixture_appimages(desktop.home / "dock-appimages")
    # AppImage runtimes exec the bundled client with APPIMAGE pointing to the archive.
    launcher = ["/usr/bin/env", f"APPIMAGE={image}", flow]

    # No desktop entry or theme name exists for either synthetic app ID.
    # A row of flat source color rules out the letter badge.

    def has_icon(frame, rgb):
        run = bytes(rgb) * 12
        return any(run in frame.row(y)[: RAIL_PIXELS * 3] for y in range(frame.height))

    desktop.step("see the embedded icon of an unintegrated AppImage in the dock")

    with desktop.launch([*launcher, "proto-dock-appimage"], rb"journey-dock-appimage"):
        desktop.until_frame(lambda frame: has_icon(frame, APPIMAGE_RGB))

    desktop.step("see a window-supplied icon take priority over the AppImage icon")
    protocol_rgb = (230, 41, 165)

    with desktop.launch([*launcher, "proto-dock-icon"], rb"journey-dock-icon"):
        desktop.until_frame(lambda frame: has_icon(frame, protocol_rgb))

    desktop.until_frame(lambda frame: not has_icon(frame, protocol_rgb))


def panel_flush(desktop):
    desktop.step("see the square panel flush with the screen edge")
    frame = desktop.until_frame(lambda _: True)

    # The first and last rail columns, corners included, are panel glass, not wallpaper.
    for column in (0, RAIL_PIXELS - 1):
        for row in range(frame.height):
            assert frame.pixel(column, row) != WALLPAPER, (column, row)


def panel_frost(desktop):
    desktop.step("see frost soften the striped wallpaper across every rail column")

    with frost_backdrop(desktop, horizontal=True) as frame:
        for column in range(RAIL_PIXELS):
            levels = [frame.pixel(column, row)[0] for row in range(500, 530)]
            contrast = max(levels) - min(levels)
            assert contrast < 12, f"sharp wallpaper behind rail column {column}: {contrast}"

    wallpaper_pixel(desktop)


def window_after_panel(desktop):
    desktop.step("see the tiled window start right after the panel")
    frame = desktop.until_frame(lambda shot: shot.pixel(RAIL_PIXELS + 40, 540) != WALLPAPER)

    # No gap by default: the window touches the rail's exclusive zone.
    for column in range(RAIL_PIXELS, RAIL_PIXELS + 8):
        assert frame.pixel(column, 540) != WALLPAPER, column


def open_dock_menu(desktop):
    x, y = map(desktop.shot.px, (50, 126)) if desktop.shot else (50, 126)
    click(desktop, x, y, "right")


def panel_interactions(desktop, audio):
    panel_flush(desktop)
    desktop.step("see the dock menu cover a high-contrast backdrop")
    menu = (90, 112, 137, 65)

    with frost_backdrop(desktop) as backdrop:
        opened = desktop.until_frame(
            lambda frame: frame.crop(*menu).max_difference(backdrop.crop(*menu)) > 30,
            trigger=lambda: open_dock_menu(desktop),
        )
        assert_opaque_menu(opened, backdrop, 126)
        desktop.key("Escape")
        desktop.golden(menu, backdrop.crop(*menu), tolerance=2)

    wallpaper_pixel(desktop)
    desktop.step("launch Files from its dock menu and see its running indicator")
    dock = appearance(desktop, RAIL_DOCK)
    idle = appearance(desktop, menu)
    # Cross the tile edge without crossing the dock drag threshold.
    desktop.pointer("move 15 126")

    if not desktop.shot:
        assert_cursor(desktop, 15, 126, "default", "left_ptr")

    check_button_feedback(desktop, (18, 126), (15, 126), (18, 115, 8, 22))
    click(desktop, 50, 126, "right")
    changed(desktop, menu, idle)
    check_button_feedback(desktop, (120, 134), (88, 134))
    click(desktop, 120, 134)
    desktop.mapped(rb'app_id=Some\("files"\)')
    changed(desktop, RAIL_DOCK, dock)
    window_after_panel(desktop)

    desktop.step("see pointer feedback on the second workspace pill")
    check_button_feedback(desktop, (50, 67), (77, 67))
    workspace_labels(desktop)

    click(desktop, 650, 450)
    desktop.key("Ctrl+w")
    wallpaper_pixel(desktop)
    dock_previews(desktop)

    desktop.step("open and close the calendar")

    with frost_backdrop(desktop) as backdrop:
        calendar = backdrop.crop(*CALENDAR)
        check_button_feedback(desktop, (41, backdrop.height - 43), (77, backdrop.height - 43))

        def frosted_calendar(frame):
            try:
                assert_frost(frame, backdrop, (345, 734, 72, 12))
            except AssertionError:
                return False

            return True

        with deadline("the calendar did not frost its backdrop"):
            frame = desktop.until_frame(
                frosted_calendar, trigger=lambda: click(desktop, 41, backdrop.height - 43)
            )

        calendar_feedback(desktop, frame)

        desktop.key("Escape")
        desktop.golden(CALENDAR, calendar, tolerance=2)

    desktop.pointer("move 650 450")
    wallpaper = bytes(WALLPAPER) * (DRAWER[2] * DRAWER[3])

    with deadline("calendar and its hover tip did not clear"):
        closed = desktop.region(DRAWER, lambda crop: crop.data == wallpaper)

    dashboard_controls(desktop, closed, audio)
    desktop.golden(DRAWER, closed, tolerance=12)
    tray_sections(desktop, closed)

    with config_edit(desktop, focus_outline):
        rail_media(desktop)

    rail_keyboard_layout(desktop)
    desktop.golden(DRAWER, closed, tolerance=12)

    desktop.step("show a toast and open notification history")

    with closing(open_dbus_connection(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as connection:
        rule = MatchRule(interface=NOTIFICATIONS, member="NotificationClosed")
        connection.send_and_get_reply(message_bus.AddMatch(rule))

        with frost_backdrop(desktop) as backdrop:
            area = (1818, 31, 72, 12)
            notification = notify(connection)
            assert notification > 0
            desktop.mapped(rb'namespace="notifications"')
            frame = desktop.until_frame(
                lambda shot: shot.crop(*area).max_difference(backdrop.crop(*area)) > 20
            )
            assert_frost(frame, backdrop, area, limit=9)

        wallpaper_pixel(desktop)
        open_tray_section(desktop, 22, 140)
        desktop.key("Tab", "Tab", "Return")

        while True:
            message = connection.receive(timeout=5)

            if message.header.fields.get(HeaderFields.member) == "NotificationClosed":
                assert message.body[0] == notification
                break

        desktop.key("Escape")

    desktop.golden(DRAWER, closed, tolerance=12)
    sharing_indicator(desktop)
    keep_dock_app(desktop, RAIL_DOCK, open_drawer)


def rail_media(desktop):
    desktop.step("place the private MPRIS player's window on workspace 2")
    desktop.key("Super+2")

    with desktop.launch(
        ["foot", "-a", "journey-media-window"], rb'app_id=Some\("journey-media-window"\)'
    ):
        outline(desktop, "media window did not get focus on workspace 2")
        desktop.key("Super+1")
        desktop.region((960, 540, 16, 16), lambda shot: shot.pixel(0, 0) == WALLPAPER)
        desktop.step("open only the media card from the rail media button")
        media = status_point(43, 112)
        check_button_feedback(desktop, media, (77, media[1]))
        open_tray_section(desktop, 43, 112)
        desktop.step("reveal the full Media title by hover and keyboard focus")
        check_name_tip(desktop, (104, 846, 322, 68), (185, 944), (78, 944), ("Tab",))

        with closing(open_dbus_connection(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as connection:
            watch_properties(connection)
            check_button_feedback(desktop, status_point(329, 110), status_point(76, 110))
            click_status(desktop, 329, 110)
            assert property_changed(
                connection, "org.mpris.MediaPlayer2.Player", "PlaybackStatus"
            ) == ("s", "Paused")

            for x, track in ((299, "/track/3"), (359, "/track/0"), (359, "/track/1")):
                if track != "/track/1":
                    check_button_feedback(desktop, status_point(x, 110), status_point(76, 110))

                title = (174, 935, 130, 24)
                previous = appearance(desktop, title)
                click_status(desktop, x, 110)
                signature, metadata = property_changed(
                    connection, "org.mpris.MediaPlayer2.Player", "Metadata"
                )
                assert signature == "a{sv}" and metadata["mpris:trackid"] == ("o", track)
                check_track_title(desktop, title, previous, metadata["xesam:title"][1])

        desktop.step("focus the media window on another workspace from the media card")
        check_button_feedback(desktop, status_point(165, 110), status_point(76, 110))
        outline(
            desktop,
            "media card did not switch to workspace 2 and focus the media window",
            trigger=lambda: click_status(desktop, 165, 110),
        )

    desktop.key("Super+1")


def rail_keyboard_layout(desktop):
    desktop.step("switch keyboard layout from the rail")
    point = status_point(50, 112)
    area = (point[0] - 8, point[1] - 8, 16, 16)
    before = appearance(desktop, area)

    with config_edit(desktop, lambda config: config + "\nkeyboard-layouts = us,de\n"):
        changed(desktop, area, before)
        check_button_feedback(desktop, point, (77, point[1]))
        initial = appearance(desktop, area)
        desktop.until_frame(
            lambda frame: frame.crop(*area).max_difference(initial) > 20,
            trigger=lambda: click(desktop, *point),
        )


def sharing_indicator(desktop):
    desktop.step("show panel sharing indicator during a monitor share")
    rail = (3, 520, 70, 260)
    baseline = appearance(desktop, rail)
    border = (960, 0, 4, 4)
    unshared = appearance(desktop, border)

    with closing(Bus(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as bus:
        register_app(bus)
        cast = Cast(bus)

        try:
            ((node, props),) = start_cast(desktop, cast, MONITOR, None)["streams"]

            with consumer(desktop, cast, node, props) as lines:
                stream_format(lines)
                desktop.region(rail, live_chip)
                desktop.step("toggle capture privacy and restore the monitor sharing border")
                active = desktop.region(border, lambda area: area.pixel(0, 0) == (242, 85, 90))
                desktop.key("Super+Shift+p")
                desktop.golden(border, unshared)
                desktop.key("Super+Shift+p")
                desktop.golden(border, active)
        finally:
            cast.close()

        desktop.golden(rail, baseline, tolerance=2)
